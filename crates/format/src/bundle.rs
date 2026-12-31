//! Bundling: a copy of a recording with its sidecar's files in it, for a single-file share. The
//! hand-written file and each generator file's first line go in the annotation bundle record, and
//! each generator file's other lines in annotation parts that stand alone, in the order the
//! hand-written file includes them (ANNOTATIONS.md, "Bundling"). Where the file's parts all follow
//! its data, as a bundle's do, the records before them stay where they are and the footer is
//! written again, with any auxiliary records just before the tail dropped; otherwise, or where an
//! auxiliary record lies anywhere else, the copy is written again through a `Recutter`.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

pub use crate::compress::bundle_payload;
use crate::compress::{Holds, Slot, compress};
use crate::decode::Footer;
use crate::error::{DecodeError, corrupt};
use crate::header::{ChannelKind, Preamble, Trailer};
use crate::index::{Table, TableWriter};
use crate::parts::PartRow;
use crate::record::{self, Kind, Rewrite};
use crate::recut::{RecutError, Recutter};
use crate::writer::{Bundle, Bundling, Threads, WriteOptions, place_dues, write_part_frame};

/// What bundling a file changes.
#[derive(Debug)]
pub enum Tail {
    /// Keep the file's first `keep` bytes, then append `tail`.
    Append { keep: u64, tail: Vec<u8> },
    /// The file's parts lie among its data, as a writer's are, and its annotation records stay
    /// where they are, so the file is written again: through a `Recutter` given these files as
    /// its `sidecar`.
    Recut(BTreeMap<String, String>),
}

/// What bundling `annotations` changes. `record` is the file's footer record, framing included,
/// which `footer` parsed; `fetch` reads the file's bytes, for the parts table where it has one.
/// The annotations a bundle placed before are replaced: the copy starts its tail where they
/// started.
pub fn bundled_tail<E: From<DecodeError>>(
    record: &[u8],
    footer: &Footer,
    annotations: BTreeMap<String, String>,
    level: i32,
    fetch: impl FnMut(u64, u32) -> Result<Vec<u8>, E>,
) -> Result<Tail, E> {
    let threads = Threads::usual();
    let passed = |_, _| Ok(());
    bundled_tail_on(record, footer, annotations, level, threads, fetch, passed)
}

/// `bundled_tail`'s bytes, the parts of its annotations compressed on `threads`. `passed` is told how
/// many of those parts are done, and of how many, from none on; its error ends it.
pub fn bundled_tail_on<E: From<DecodeError>>(
    record: &[u8],
    footer: &Footer,
    annotations: BTreeMap<String, String>,
    level: i32,
    threads: Threads,
    mut fetch: impl FnMut(u64, u32) -> Result<Vec<u8>, E>,
    passed: impl FnMut(usize, usize) -> Result<(), E>,
) -> Result<Tail, E> {
    let keep = kept_of(footer, &mut fetch)?;
    let payload = match record::next(record, record.len()) {
        record::Next::Record { kind, payload, len }
            if kind == Kind::Footer as u8 && len == record.len() =>
        {
            payload
        }
        _ => return Err(corrupt("the footer record is not whole").into()),
    };
    let not_its = || corrupt("the footer record is not the one its footer was parsed from");
    let u32_at = |at: usize| {
        payload
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
    };
    let (Some(header_len), Some(index_len)) = (u32_at(0), u32_at(4)) else {
        return Err(not_its().into());
    };
    let top = record::FOOTER_HEAD_LEN + header_len;
    let strips = top + index_len;
    // The top index past the bundle's place and the parts table: each channel's tables.
    let parts_len = footer.parts.as_ref().map_or(0, |t| {
        2 + t.levels.last().map_or(0, Vec::len) * crate::index::Entry::SIZE
    });
    let channels = top + 12 + parts_len;
    if payload.len() < strips || channels > strips {
        return Err(not_its().into());
    }
    let Some(keep) = keep else {
        return Ok(Tail::Recut(annotations));
    };
    let timebase = footer.header.timebase;
    let Bundling::Files { files, parts } =
        Bundling::of(Some(Bundle::Files(annotations)), &[], false, timebase)
            .map_err(|e| corrupt(e.to_string()))?
    else {
        unreachable!("files given give files")
    };
    let mut tail = Vec::new();
    let table = write_parts(&mut tail, keep, parts, (level, threads), passed)?;
    let at = keep + tail.len() as u64;
    let bundle = bundle_payload(&files, level)?;
    record::write(&mut tail, Kind::Bundle, &[&bundle]);
    let place = (at, (keep + tail.len() as u64 - at) as u32);
    let mut header = footer.header.clone();
    header.annotation_parts = (table.count() > 0).then_some(table.count());
    header.auxiliary = None;
    let json = serde_json::to_vec(&header).expect("a header always serialises");
    let mut index = Vec::with_capacity(index_len + 2 + 16 * crate::index::Entry::SIZE);
    index.extend_from_slice(&place.0.to_le_bytes());
    index.extend_from_slice(&place.1.to_le_bytes());
    if let Some((depth, entries)) = table.top() {
        index.push(depth);
        index.push(entries.len() as u8);
        for e in &entries {
            e.write(&mut index);
        }
    }
    index.extend_from_slice(&payload[channels..strips]);
    let new = record::footer_bytes(&json, &index, &payload[strips..])
        .map_err(|e| corrupt(e.to_string()))?;
    let Trailer { major, minor, .. } = footer.trailer;
    record::write_footer(&mut tail, keep, &new, Preamble { major, minor });
    Ok(Tail::Append { keep, tail })
}

/// How much of `footer`'s file a copy with other annotations starts with; None where the parts of
/// those it has lie among the data, so the file has to be written again. An error where this version
/// can't write its footer again whole.
fn kept_of<E: From<DecodeError>>(
    footer: &Footer,
    fetch: &mut impl FnMut(u64, u32) -> Result<Vec<u8>, E>,
) -> Result<Option<u64>, E> {
    // The footer is written again from what this version reads; a later minor version's fields
    // would be lost while the file still claimed them.
    if let Some(why) = Rewrite::of_minor(footer.trailer.minor, "bundling") {
        return Err(corrupt(why.to_string()).into());
    }
    // Of a channel of another kind, the footer holds only what every kind has.
    if let Some((channel, kind)) = footer.header.channels.iter().find_map(|c| match &c.data {
        ChannelKind::Other { kind } => Some((c.name.clone(), kind.clone())),
        _ => None,
    }) {
        let why = Rewrite::Kind {
            channel,
            kind,
            doing: "bundling",
        };
        return Err(corrupt(why.to_string()).into());
    }
    let later = footer.placed_from_128(&mut *fetch)?;
    if let Some(why) = later
        .iter()
        .find_map(|&(_, kind, _)| Rewrite::of_kind(kind, "bundling"))
    {
        return Err(corrupt(why.to_string()).into());
    }
    let mut keep = footer
        .bundle
        .map_or(footer.trailer.footer_offset, |(at, _)| at);
    if footer.parts.is_some() {
        let rows = footer.part_rows(fetch)?;
        let first = rows
            .iter()
            .map(|r| r.offset - (record::PAYLOAD_AT + 4) as u64)
            .min()
            .unwrap_or(keep);
        // A part before the last of the data's index pages lies among the data.
        let data_end = footer
            .channels
            .iter()
            .flat_map(|c| {
                c.blocks
                    .iter()
                    .chain(c.levels.iter().map(|(_, t)| t))
                    .chain(c.list.iter())
            })
            .flat_map(|t| t.levels.last().into_iter().flatten())
            .map(|e| e.offset + u64::from(e.length))
            .max()
            .unwrap_or(0);
        if first < data_end {
            return Ok(None);
        }
        keep = keep.min(first);
    }
    // Every record from 128 up left is an auxiliary one, which a copy holds none of. Those that
    // lie together just before the tail, as a decode record does, go with it; one anywhere else
    // means the file is written again.
    for &(at, _, len) in later.iter().rev() {
        if at.checked_add(len) == Some(keep) {
            keep = at;
        }
    }
    if later.iter().any(|&(at, _, _)| at < keep) {
        return Ok(None);
    }
    Ok(Some(keep))
}

/// `parts` and the pages of their table, appended to `tail`, which starts at `keep`. The table has its
/// top left.
fn write_parts<E: From<DecodeError>>(
    tail: &mut Vec<u8>,
    keep: u64,
    parts: Vec<(Vec<u8>, (i64, i64))>,
    (level, threads): (i32, Threads),
    mut passed: impl FnMut(usize, usize) -> Result<(), E>,
) -> Result<TableWriter<PartRow>, E> {
    let mut table: TableWriter<PartRow> = TableWriter::new(0, Table::Parts, false);
    let (all, mut parts) = (parts.len(), parts.into_iter());
    let mut elsewhere = VecDeque::new();
    passed(0, all)?;
    for done in 1..=all {
        while elsewhere.len() < threads.most_elsewhere()
            && let Some((raw, span)) = parts.next()
        {
            let length = raw.len() as u32;
            let slot = Slot::spawn(level, Holds::Other, move || Arc::new(raw));
            elsewhere.push_back((slot, length, span));
        }
        let row = match elsewhere.pop_front() {
            Some((slot, length, span)) => {
                (slot.frame()).map(|frame| write_part_frame(tail, keep, length, span, frame))
            }
            None => {
                let (raw, span) = parts.next().expect("one is left for each not done");
                compress(&raw, level)
                    .map(|frame| write_part_frame(tail, keep, raw.len() as u32, span, &frame))
            }
        };
        let due = table.push(row.map_err(|e| DecodeError::Zstd(e.to_string()))?);
        place_dues(&mut table, due, tail, keep);
        passed(done, all)?;
    }
    loop {
        let due = table.finish_next(0);
        if due.is_none() {
            break;
        }
        place_dues(&mut table, due, tail, keep);
    }
    Ok(table)
}

/// `file` written again through a `Recutter` with `annotations` (file name to text) in place of
/// its own: its blocks cut to the usual size, its content the same.
pub fn recut_with(
    file: &[u8],
    annotations: BTreeMap<String, String>,
    level: i32,
) -> Result<Vec<u8>, RecutError> {
    let mut r = Recutter::new(WriteOptions {
        level,
        ..WriteOptions::default()
    });
    r.sidecar(annotations);
    r.feed(file)?;
    let mut out = r.take_output();
    out.extend(r.finish()?.tail);
    Ok(out)
}

/// `file` with `annotations` (file name to text) bundled in it, replacing any already there.
/// `footer` is `file`'s.
pub fn bundle(
    file: &[u8],
    footer: &Footer,
    annotations: BTreeMap<String, String>,
    level: i32,
) -> Result<Vec<u8>, RecutError> {
    let at = footer.trailer.footer_offset as usize;
    let len = footer.trailer.footer_len as usize;
    let record = file
        .get(at..at + len)
        .ok_or_else(|| corrupt("the footer lies past the file's end"))?;
    let tail = bundled_tail(
        record,
        footer,
        annotations,
        level,
        crate::decode::from_memory(file),
    )?;
    Ok(match tail {
        Tail::Append { keep, tail } => {
            let mut out = Vec::with_capacity(keep as usize + tail.len());
            out.extend_from_slice(&file[..keep as usize]);
            out.extend_from_slice(&tail);
            out
        }
        Tail::Recut(annotations) => recut_with(file, annotations, level)?,
    })
}
