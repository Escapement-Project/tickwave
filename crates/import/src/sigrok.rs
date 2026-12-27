//! sigrok session files (`.sr`, srzip versions 1 and 2), read as libsigrok reads them
//! (`src/session_file.c`, `src/session_driver.c`) and as its srzip output writes them
//! (`src/output/srzip.c`).
//!
//! A zip archive: `version`, an INI `metadata` member with `[global]` and `[device 1]`, the logic
//! stream as `<capturefile>` or chunks `<capturefile>-1`, `-2`, ..., and each analog channel as
//! `analog-1-<index>` or chunks `analog-1-<index>-1`, .... Every stream is read whole on its own;
//! logic and analog chunks need not hold the same samples. A logic sample is `unitsize` bytes,
//! probe N in bit N-1 counting from the first byte's least significant bit. Analog values are f32
//! in the writer's byte order, which the file does not record; this reader takes little-endian.
//!
//! The archive is held in memory, read through once when opened to check every member, and
//! decompressed again by each channel's iterator.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;

use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Digital, Edges, Ratio, Recording, Samples, Source, SourceFormat,
};
use ini::{Ini, ParseOption};
use rc_zip::parse::{Archive, Method};

use crate::input::Input;
use crate::zipped::{self, Unzipping};

/// A recording read from a source, and what the reader left out of it.
pub struct Import {
    pub recording: Recording,
    pub skipped: Vec<Skipped>,
}

/// A channel or signal the reader left out, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub name: String,
    pub reason: String,
}

impl fmt::Display for Skipped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "left out {}: {}", self.name, self.reason)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("not a readable zip archive: {0}")]
    Zip(#[from] rc_zip::error::Error),
    #[error("member `{member}`: {source}")]
    Member { member: String, source: io::Error },
    #[error("{0}")]
    Invalid(String),
}

fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}

const VALIDATED: &str = "member checked when the file was opened";

/// Samples decoded at a time by an analog channel's iterator.
const BLOCK: usize = 1 << 16;

/// Logic stream bytes a digital channel's iterator reads at a time.
const CHUNK: usize = 1 << 12;

/// The most a `version` or `metadata` member decompresses to.
const SMALL: u64 = 1 << 20;

/// Reads a session file.
pub fn read(path: &Path) -> Result<Import, Error> {
    let bytes = std::fs::read(path)?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    read_bytes(bytes, &name)
}

/// Reads a session file held in memory. `file_name` goes into the recording's source.
pub fn read_bytes(bytes: impl Into<Arc<[u8]>>, file_name: &str) -> Result<Import, Error> {
    read_with(bytes.into(), file_name, Scan::for_unit)
}

/// `read_bytes`, the logic stream scanned as `scan` picks for its unitsize.
fn read_with(data: Arc<[u8]>, file_name: &str, scan: fn(usize) -> Scan) -> Result<Import, Error> {
    let session = Session::read_with(data, file_name, scan)?;
    Ok(Import {
        recording: session.recording(),
        skipped: session.skipped,
    })
}

/// Whether `zip` holds what every session does.
pub(crate) fn is_session(zip: &rc_zip::parse::Archive) -> bool {
    let holds = |name| zip.entries().any(|e| e.name == name);
    holds("version") && holds("metadata")
}

/// A session file read through and checked once. It holds the archive, which every channel of
/// every recording it gives decompresses again.
pub struct Session {
    data: Arc<[u8]>,
    timebase: Ratio,
    length: i64,
    digital: Vec<Probe>,
    analog: Vec<(String, Arc<Stream>)>,
    source: Source,
    skipped: Vec<Skipped>,
}

/// A logic channel: one bit of each sample.
struct Probe {
    name: String,
    bit: usize,
    first: bool,
    changes: u64,
    /// Its edges, where the scan could hold them; else each read finds them in the stream again.
    held: Option<Arc<[u8]>>,
    unit: usize,
    samples: u64,
    stream: Arc<Stream>,
}

impl Session {
    /// Reads a session file held in memory. `file_name` goes into the recording's source.
    pub fn read(bytes: impl Into<Arc<[u8]>>, file_name: &str) -> Result<Self, Error> {
        Self::read_with(bytes.into(), file_name, Scan::for_unit)
    }

    fn read_with(data: Arc<[u8]>, file_name: &str, scan: fn(usize) -> Scan) -> Result<Self, Error> {
        let archive = zipped::directory(&data)?;
        let entries: Vec<_> = archive.entries().cloned().collect();
        consistent(&data, &archive, &entries)?;

        let mut members = HashMap::new();
        for (index, entry) in entries.iter().enumerate() {
            members.insert(entry.name.clone(), index);
        }
        let input: Arc<dyn Input> = Arc::new(Arc::clone(&data));
        let archive = Members {
            input: &input,
            entries: &entries,
        };
        let mut used = HashSet::new();

        let version = small_member(&archive, &members, "version")?;
        used.insert("version".to_owned());
        let version = String::from_utf8_lossy(&version);
        if !matches!(version.trim(), "1" | "2") {
            return Err(invalid(format!(
                "session file version {:?}: libsigrok reads versions 1 and 2",
                version.trim()
            )));
        }

        let metadata = small_member(&archive, &members, "metadata")?;
        used.insert("metadata".to_owned());
        let metadata = String::from_utf8(metadata)
            .map_err(|_| invalid("metadata is not UTF-8, which libsigrok's GKeyFile requires"))?;
        let meta = Metadata::parse(&metadata)?;

        let rate = meta
            .samplerate
            .ok_or_else(|| invalid("metadata has no samplerate"))?;
        let timebase = Ratio::integer(rate).ok_or_else(|| invalid("a samplerate of 0 Hz"))?;
        let logic_stream = match &meta.logic {
            Some(logic) => {
                let indices = stream_members(&members, &logic.capturefile)?;
                let mut scan = LogicScan::new(logic, scan(logic.unitsize));
                let stream =
                    check_stream(&archive, &indices, logic.unitsize, |bytes| scan.feed(bytes))?;
                used.extend(stream.names.iter().cloned());
                Some((stream, scan))
            }
            None => None,
        };
        let mut analog = Vec::new();
        for channel in &meta.analog {
            let base = format!("analog-1-{}", channel.index);
            let indices = stream_members(&members, &base)?;
            let stream = check_stream(&archive, &indices, 4, |_| {})?;
            used.extend(stream.names.iter().cloned());
            analog.push(stream);
        }

        let mut extra = meta.extra;
        let mut unread: Vec<_> = members
            .keys()
            .filter(|name| !used.contains(*name))
            .cloned()
            .collect();
        unread.sort();
        for name in unread {
            let size = entries[members[&name]].uncompressed_size;
            extra.insert(format!("member {name}"), format!("{size} bytes, not read"));
        }

        let mut digital = Vec::new();
        let mut voltages = Vec::new();
        let mut skipped = Vec::new();
        let mut length = 0i64;
        if let (Some(logic), Some((stream, scan))) = (&meta.logic, logic_stream) {
            let samples = stream.bytes / logic.unitsize as u64;
            length = length.max(ticks(samples)?);
            let stream = Arc::new(stream);
            for part in scan.finish() {
                match part {
                    Part::Named {
                        bit,
                        first,
                        changes,
                        held,
                        ..
                    } => digital.push(Probe {
                        name: logic.names[&(bit as u32 + 1)].clone(),
                        bit,
                        first,
                        changes,
                        held: held.map(Arc::from),
                        unit: logic.unitsize,
                        samples,
                        stream: Arc::clone(&stream),
                    }),
                    Part::Unnamed {
                        from,
                        to,
                        set,
                        clear,
                    } => {
                        if let Some(s) = unnamed(from, to, set, clear, logic.total as usize) {
                            skipped.push(s);
                        }
                    }
                }
            }
        }
        for (channel, stream) in meta.analog.into_iter().zip(analog) {
            let Some(name) = channel.name else {
                skipped.push(Skipped {
                    name: format!("analog{}", channel.index),
                    reason: format!(
                        "no analog{} key, so libsigrok treats it as disabled",
                        channel.index
                    ),
                });
                continue;
            };
            length = length.max(ticks(stream.bytes / 4)?);
            voltages.push((name, Arc::new(stream)));
        }

        Ok(Self {
            timebase,
            // n samples cover ticks 0..n. A capture with none still covers tick 0, where nothing
            // is known.
            length: length.max(1),
            digital,
            analog: voltages,
            source: Source {
                files: vec![file_name.to_owned()],
                extra,
                ..Source::new(SourceFormat::SigrokSr, timebase)
            },
            skipped,
            data,
        })
    }

    /// What it leaves out, and why.
    pub fn skipped(&self) -> &[Skipped] {
        &self.skipped
    }

    /// Every channel it holds.
    pub fn recording(&self) -> Recording {
        let channel = |name: &str, data| Channel {
            name: name.to_owned(),
            source_name: name.to_owned(),
            source: 0,
            data,
            shaping: Default::default(),
        };
        let digital = self.digital.iter().map(|p| {
            let edges: Edges = match &p.held {
                Some(bytes) => Box::new(Held {
                    bytes: Arc::clone(bytes),
                    at: 0,
                    tick: 0,
                }),
                None => Box::new(BitEdges {
                    reader: StreamReader::new(&self.data, &p.stream),
                    unit: p.unit as u64,
                    mask: 1 << (p.bit % 8),
                    level: p.first,
                    tick: 0,
                    remaining: p.samples,
                    left: p.stream.bytes,
                    buf: vec![0; (CHUNK as u64).min(p.stream.bytes) as usize],
                    at: 0,
                    len: 0,
                    next: (p.bit / 8) as u64,
                    #[cfg(test)]
                    per_sample: PER_SAMPLE.get(),
                }),
            };
            let data = ChannelData::Digital(Digital {
                initial: p.first,
                end: p.samples as i64,
                gaps: Vec::new(),
                count: p.changes,
                edges,
            });
            channel(&p.name, data)
        });
        let analog = self.analog.iter().map(|(name, stream)| {
            let count = stream.bytes / 4;
            let samples = Values {
                reader: StreamReader::new(&self.data, stream),
                remaining: count,
                buf: vec![0; BLOCK * 4],
                pos: 0,
                len: 0,
            };
            let data = ChannelData::Analog(Analog {
                // srzip records no unit, and libsigrok labels every analog channel volts.
                unit: String::new(),
                first: 0,
                phase: None,
                period: Ratio::ONE,
                count,
                breaks: Vec::new(),
                significant: None,
                samples: Samples::F32(Box::new(samples)),
                lost_before: 0,
                lost_after: 0,
            });
            channel(name, data)
        });
        Recording {
            timebase: self.timebase,
            length: self.length,
            channels: digital.chain(analog).collect(),
            derived: Vec::new(),
            sources: vec![self.source.clone()],
        }
    }
}

/// What a span of bits no probe names reports: a disabled probe always, a bit past the probes
/// only where it is set.
fn unnamed(from: usize, to: usize, set: bool, clear: bool, total: usize) -> Option<Skipped> {
    let bits = if set && clear {
        "toggles"
    } else if set {
        "is always 1"
    } else {
        "is always 0"
    };
    match (from < total, to - from) {
        (true, 1) => Some(Skipped {
            name: format!("probe{}", from + 1),
            reason: format!(
                "no probe{} key, so libsigrok treats it as disabled; its bit {bits}",
                from + 1
            ),
        }),
        (true, _) => {
            let some = if set && clear {
                "some are set and some clear".to_owned()
            } else {
                format!("they are always {}", u8::from(set))
            };
            Some(Skipped {
                name: format!("probe{} to probe{to}", from + 1),
                reason: format!(
                    "no probe{} to probe{to} keys, so libsigrok treats them as disabled; {some}",
                    from + 1
                ),
            })
        }
        (false, 1) => set.then(|| Skipped {
            name: format!("bit {from}"),
            reason: format!(
                "beyond the {total} probes the metadata declares, but it {}",
                if clear { "toggles" } else { "is set" }
            ),
        }),
        (false, _) => set.then(|| Skipped {
            name: format!("bits {from} to {}", to - 1),
            reason: format!("beyond the {total} probes the metadata declares, but some are set"),
        }),
    }
}

fn ticks(samples: u64) -> Result<i64, Error> {
    i64::try_from(samples).map_err(|_| invalid(format!("{samples} samples is too many")))
}

/// The archive's members, unzipped through rc-zip from the session file held in `input`.
struct Members<'a> {
    input: &'a Arc<dyn Input>,
    entries: &'a [rc_zip::Entry],
}

impl Members<'_> {
    fn unzip(&self, index: usize) -> Unzipping {
        Unzipping::new(Arc::clone(self.input), &self.entries[index])
    }
}

/// Refuses an archive that another reader could read otherwise, as the zip crate's
/// `validate_header_consistency` did: repeated names, a member without its local header or
/// whose local header names it otherwise, members that overlap each other or the directory, and
/// local headers the directory leaves out.
fn consistent(data: &[u8], archive: &Archive, entries: &[rc_zip::Entry]) -> Result<(), Error> {
    let header = |what: &str| invalid(format!("not a readable zip archive: {what}"));
    let mut names = HashSet::new();
    if !entries.iter().all(|e| names.insert(&e.name)) {
        return Err(header("two members share a name"));
    }
    let mut ranges = Vec::with_capacity(entries.len());
    let utf8 = archive.encoding() == rc_zip::encoding::Encoding::Utf8;
    for entry in entries {
        let start = zipped::data_start(&data, entry)?;
        let at = entry.header_offset as usize;
        let length = u16::from_le_bytes([data[at + 26], data[at + 27]]) as usize;
        let local = data.get(at + 30..at + 30 + length);
        // A name in another encoding is compared as the directory's bytes only where it is ASCII.
        let comparable = utf8 || entry.name.is_ascii();
        if comparable && local != Some(entry.name.as_bytes()) {
            return Err(header("a member's local header names it otherwise"));
        }
        let end = (start.checked_add(entry.compressed_size))
            .ok_or_else(|| header("a member's data runs past the end"))?;
        ranges.push(entry.header_offset..end);
    }
    ranges.sort_unstable_by_key(|r| (r.start, r.end));
    let directory = zipped::directory_start(data, archive);
    if ranges.iter().any(|r| r.end > directory) || ranges.windows(2).any(|w| w[0].end > w[1].start)
    {
        return Err(header("members overlap"));
    }
    let mut from = 0;
    for range in ranges.iter().chain([&(directory..directory)]) {
        if range.start > from
            && zipped::holds_local_header(&data[from as usize..range.start as usize])
        {
            return Err(header(
                "it holds a local file header its directory leaves out",
            ));
        }
        from = from.max(range.end);
    }
    Ok(())
}

fn small_member(
    archive: &Members,
    members: &HashMap<String, usize>,
    name: &str,
) -> Result<Vec<u8>, Error> {
    let index = *members
        .get(name)
        .ok_or_else(|| invalid(format!("no `{name}` member: not a sigrok session file")))?;
    let file = archive.unzip(index);
    let stated = archive.entries[index].uncompressed_size.min(SMALL + 1);
    let mut bytes = Vec::with_capacity(stated as usize);
    // Deflate can make a few bytes many: what it holds is read only as far as the bound.
    file.take(SMALL + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| Error::Member {
            member: name.to_owned(),
            source,
        })?;
    if bytes.len() as u64 > SMALL {
        return Err(invalid(format!(
            "member `{name}` is more than {SMALL} bytes"
        )));
    }
    Ok(bytes)
}

/// The members holding one stream, in order: `base` alone, or `base-1`, `base-2`, ... up to the
/// first missing number. libsigrok stops at that gap and never reads past it, so a chunk beyond
/// one is refused rather than dropped.
fn stream_members(members: &HashMap<String, usize>, base: &str) -> Result<Vec<usize>, Error> {
    let chunk_number = |name: &str| -> Option<u64> {
        let digits = name.strip_prefix(base)?.strip_prefix('-')?;
        (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            .then(|| digits.parse().ok())
            .flatten()
    };
    let chunks = members
        .keys()
        .filter(|name| chunk_number(name).is_some())
        .count();
    if let Some(&index) = members.get(base) {
        if chunks > 0 {
            return Err(invalid(format!(
                "both `{base}` and chunks `{base}-N`: libsigrok reads only `{base}`"
            )));
        }
        return Ok(vec![index]);
    }
    let mut indices = Vec::new();
    while let Some(&index) = members.get(&format!("{base}-{}", indices.len() + 1)) {
        indices.push(index);
    }
    if indices.is_empty() {
        return Err(invalid(format!("no `{base}` or `{base}-1` member")));
    }
    if indices.len() != chunks {
        return Err(invalid(format!(
            "`{base}` chunks stop at {}, but later ones exist, which libsigrok would not read",
            indices.len()
        )));
    }
    Ok(indices)
}

/// Where a member's bytes sit in the archive.
#[derive(Clone)]
enum Member {
    /// Stored, at `start..start + size` in the session file.
    Stored { start: usize, size: usize },
    /// Deflated: unzipped again through rc-zip.
    Deflated(rc_zip::Entry),
}

struct Stream {
    names: Vec<String>,
    members: Vec<Member>,
    /// Decompressed bytes across all members.
    bytes: u64,
}

/// Reads every member of a stream once: each must be stored or deflated, decompress with a
/// matching CRC, and hold whole units of `unit` bytes.
fn check_stream(
    archive: &Members,
    indices: &[usize],
    unit: usize,
    mut visit: impl FnMut(&[u8]),
) -> Result<Stream, Error> {
    let mut stream = Stream {
        names: Vec::new(),
        members: Vec::new(),
        bytes: 0,
    };
    let mut buf = vec![0; 1 << 16];
    for &index in indices {
        let entry = &archive.entries[index];
        let name = entry.name.clone();
        let fail = |message: String| invalid(format!("member `{name}`: {message}"));
        if entry.flags & 1 != 0 {
            return Err(fail("encrypted".to_owned()));
        }
        let expected = entry.uncompressed_size;
        if !expected.is_multiple_of(unit as u64) {
            return Err(fail(format!(
                "{expected} bytes is not a whole number of {unit}-byte samples"
            )));
        }
        let member = match entry.method {
            Method::Store => {
                // A conversion reads the bytes stored, where the pass below may unzip them: the
                // member's own header says how it is packed, and needn't agree with the archive's.
                let held = entry.compressed_size;
                if held != expected {
                    return Err(fail(format!(
                        "{held} bytes are stored, but the archive says {expected}"
                    )));
                }
                let start = zipped::data_start(&**archive.input, entry)?;
                Member::Stored {
                    start: usize::try_from(start)
                        .map_err(|_| fail("offset too large".to_owned()))?,
                    size: usize::try_from(held).map_err(|_| fail("too large".to_owned()))?,
                }
            }
            Method::Deflate => Member::Deflated(entry.clone()),
            other => {
                let method = zipped::method_name(other);
                return Err(fail(format!("compression {method} is not supported")));
            }
        };
        let mut file = archive.unzip(index);
        let mut read = 0u64;
        loop {
            let n = match file.read(&mut buf) {
                Ok(n) => n,
                // rc-zip checks the size the archive states; its words are these.
                Err(e) => match wrong_size(&e) {
                    Some((expected, got)) => {
                        return Err(fail(format!(
                            "decompressed to {got} bytes, but the archive says {expected}"
                        )));
                    }
                    None => {
                        return Err(Error::Member {
                            member: name.clone(),
                            source: e,
                        });
                    }
                },
            };
            if n == 0 {
                break;
            }
            visit(&buf[..n]);
            read += n as u64;
        }
        if read != expected {
            return Err(fail(format!(
                "decompressed to {read} bytes, but the archive says {expected}"
            )));
        }
        stream.bytes += read;
        stream.names.push(name);
        stream.members.push(member);
    }
    Ok(stream)
}

/// The sizes stated and read, where `e` is rc-zip's refusal of a member that doesn't unzip to
/// the size its archive states.
fn wrong_size(e: &io::Error) -> Option<(u64, u64)> {
    match e.get_ref()?.downcast_ref::<rc_zip::error::Error>()? {
        rc_zip::error::Error::Format(rc_zip::error::FormatError::WrongSize {
            expected,
            actual,
        }) => Some((*expected, *actual)),
        _ => None,
    }
}

/// A sample's bits, in order, as the logic scan keeps them: a probe the metadata names, or a span
/// it names none in. Every named probe costs a metadata line, and the run of bits between two is
/// a part a bit when it is `SPLIT` bits or fewer and one part when longer, so nothing here is
/// sized by `unitsize`.
enum Part {
    Named {
        bit: usize,
        /// Its level in the first sample, and in the last read.
        first: bool,
        level: bool,
        changes: u64,
        /// Its edges, as `Track` writes them, where the scan held every one.
        held: Option<Vec<u8>>,
    },
    /// Bits `from..to`: whether any is ever set, and ever clear.
    Unnamed {
        from: usize,
        to: usize,
        set: bool,
        clear: bool,
    },
}

impl Part {
    fn end(&self) -> usize {
        match *self {
            Part::Named { bit, .. } => bit + 1,
            Part::Unnamed { to, .. } => to,
        }
    }
}

/// A run of unnamed bits up to this long is reported a bit at a time, as libsigrok's disabled
/// probes are; a longer one as one span.
const SPLIT: usize = 8;

/// The most a scan holds of the logic channels' edges, in bytes. Holding them saves each channel
/// a read of the whole stream. Past this each channel reads it, in little memory however large the
/// capture is.
const HOLD: usize = 64 << 20;

/// One bit's edges: the ticks from each to the next, seven bits a byte, the lowest first, the top
/// bit set on all but the last.
#[derive(Clone, Default)]
struct Track {
    last: u64,
    bytes: Vec<u8>,
}

/// The edges of the named bits of a sample.
struct Tracks {
    /// Bit `b` of byte `p` at `p * 8 + b`; None where no probe has the bit's name.
    bits: Vec<Option<Track>>,
    /// Bytes they may still take.
    room: usize,
}

impl Tracks {
    /// Holds an edge of bit `bit` at each sample `at` has a bit set for, counted from `from`;
    /// false where there is no room for them.
    #[inline]
    fn push(&mut self, bit: usize, mut at: u64, from: u64) -> bool {
        let Some(track) = &mut self.bits[bit] else {
            return true;
        };
        let before = track.bytes.len();
        while at != 0 {
            let tick = from + u64::from(at.trailing_zeros());
            at &= at - 1;
            let mut delta = tick - track.last;
            track.last = tick;
            while delta >= 0x80 {
                track.bytes.push(delta as u8 | 0x80);
                delta >>= 7;
            }
            track.bytes.push(delta as u8);
        }
        let took = track.bytes.len() - before;
        let fits = took <= self.room;
        self.room = self.room.saturating_sub(took);
        fits
    }
}

/// The edges a scan held.
struct Held {
    bytes: Arc<[u8]>,
    at: usize,
    tick: i64,
}

impl Iterator for Held {
    type Item = i64;

    #[inline]
    fn next(&mut self) -> Option<i64> {
        let mut delta = 0;
        let mut shift = 0;
        loop {
            let b = *self.bytes.get(self.at)?;
            self.at += 1;
            delta |= i64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                self.tick += delta;
                return Some(self.tick);
            }
            shift += 7;
        }
    }
}

/// How the logic stream is scanned.
enum Scan {
    /// `GROUP` samples at a time, against the sample before each: a group that holds no change
    /// costs a pass or two over its bytes. State is kept for every byte of a sample.
    Bytes {
        /// The first sample's bytes, as far as the stream holds it.
        first: Vec<u8>,
        /// The last whole sample's bytes, then those of the sample being read.
        last: Vec<u8>,
        /// Each bit's changes, by byte of a sample.
        changes: Vec<[u64; 8]>,
        /// The named bits' edges, until they pass the most the scan holds.
        tracks: Option<Tracks>,
    },
    /// By part, for samples too wide to keep state for each of their bytes.
    Parts {
        /// The part the bit at `pos * 8` lies in.
        cursor: usize,
    },
}

/// Samples whose changes are gathered together: a bit each in a `u64`.
const GROUP: usize = 64;

/// The bits of `samples` that differ from the sample before, `last` before the first, given to
/// `changed` by byte of a sample and bit: which samples of a group they change in, and the group's
/// first sample. `samples` holds whole samples of `unit` bytes.
#[inline(always)]
fn changes(
    unit: usize,
    last: &[u8],
    samples: &[u8],
    mut changed: impl FnMut(usize, usize, u64, u64),
) {
    let mut differ = [0u8; GROUP * Scan::BYTEWISE];
    for (g, group) in samples.chunks(GROUP * unit).enumerate() {
        let from = g * GROUP * unit;
        let before = if g == 0 {
            last
        } else {
            &samples[from - unit..from]
        };
        for ((d, now), was) in differ.iter_mut().zip(&group[..unit]).zip(before) {
            *d = now ^ was;
        }
        for ((d, now), was) in differ[unit..].iter_mut().zip(&group[unit..]).zip(group) {
            *d = now ^ was;
        }
        let differ = &mut differ[..GROUP * unit];
        differ[group.len()..].fill(0);
        if differ.iter().fold(0, |any, d| any | d) == 0 {
            continue;
        }
        for p in 0..unit {
            let mut bits = [0u64; 8];
            for (row, eight) in differ.chunks_exact(8 * unit).enumerate() {
                let column = u64::from_le_bytes(std::array::from_fn(|k| eight[k * unit + p]));
                if column == 0 {
                    continue;
                }
                // Bit `b` of each of the eight samples, side by side in byte `b`.
                let turned = transposed(column).to_le_bytes();
                for (bits, turned) in bits.iter_mut().zip(turned) {
                    *bits |= u64::from(turned) << (8 * row);
                }
            }
            for (bit, &at) in bits.iter().enumerate() {
                if at != 0 {
                    changed(p, bit, at, (g * GROUP) as u64);
                }
            }
        }
    }
}

/// Counts the changes in `samples` and holds the named bits' edges. `last` is the sample before
/// them, and `from` the first one's number.
fn count_changes(
    unit: usize,
    last: &[u8],
    samples: &[u8],
    from: u64,
    counts: &mut [[u64; 8]],
    tracks: &mut Option<Tracks>,
) {
    let changed = |p: usize, bit: usize, at: u64, group: u64| {
        counts[p][bit] += u64::from(at.count_ones());
        if let Some(t) = tracks
            && !t.push(p * 8 + bit, at, from + group)
        {
            *tracks = None;
        }
    };
    // The usual widths, each compiled on its own: gathering a column is then a shuffle.
    match unit {
        1 => changes(1, last, samples, changed),
        2 => changes(2, last, samples, changed),
        4 => changes(4, last, samples, changed),
        _ => changes(unit, last, samples, changed),
    }
}

/// Eight bytes as rows of an 8 by 8 square of bits, turned so that rows are columns.
#[inline(always)]
fn transposed(mut x: u64) -> u64 {
    for (by, mask) in [
        (7, 0x00aa_00aa_00aa_00aa),
        (14, 0x0000_cccc_0000_cccc),
        (28, 0x0000_0000_f0f0_f0f0),
    ] {
        let swap = (x ^ x >> by) & mask;
        x ^= swap ^ swap << by;
    }
    x
}

impl Scan {
    /// Samples of up to this many bytes are scanned a byte at a time.
    const BYTEWISE: usize = 64;

    fn for_unit(unit: usize) -> Self {
        Self::holding(unit, HOLD)
    }

    /// The scan for samples `unit` bytes wide, holding up to `room` bytes of edges.
    fn holding(unit: usize, room: usize) -> Self {
        if unit <= Self::BYTEWISE {
            Self::Bytes {
                first: Vec::with_capacity(unit),
                last: Vec::with_capacity(2 * unit),
                changes: vec![[0; 8]; unit],
                tracks: Some(Tracks {
                    bits: vec![None; unit * 8],
                    room,
                }),
            }
        } else {
            Self::Parts { cursor: 0 }
        }
    }

    /// A scan with room for 1,000 bytes of edges, which gives up on them past that.
    #[cfg(test)]
    fn cramped(unit: usize) -> Self {
        Self::holding(unit, 1000)
    }

    #[cfg(test)]
    fn by_parts(_: usize) -> Self {
        Self::Parts { cursor: 0 }
    }
}

/// The logic stream read once through: each named probe's first level and changes, and which
/// unnamed bits are ever set or clear.
struct LogicScan {
    unit: usize,
    /// The byte of its sample the next byte of the stream is.
    pos: usize,
    /// Whether a whole sample has been read.
    past_first: bool,
    /// The sample the next byte is of.
    sample: u64,
    parts: Vec<Part>,
    scan: Scan,
}

impl LogicScan {
    fn new(logic: &Logic, mut scan: Scan) -> Self {
        if let Scan::Bytes {
            tracks: Some(tracks),
            ..
        } = &mut scan
        {
            for &probe in logic.names.keys() {
                tracks.bits[probe as usize - 1] = Some(Track::default());
            }
        }
        let mut parts = Vec::new();
        let span = |parts: &mut Vec<Part>, from: usize, to: usize| {
            let unnamed = |from, to| Part::Unnamed {
                from,
                to,
                set: false,
                clear: false,
            };
            if to - from <= SPLIT {
                parts.extend((from..to).map(|b| unnamed(b, b + 1)));
            } else {
                parts.push(unnamed(from, to));
            }
        };
        let total = logic.total as usize;
        let mut at = 0;
        for &probe in logic.names.keys() {
            let bit = probe as usize - 1;
            span(&mut parts, at, bit);
            parts.push(Part::Named {
                bit,
                first: false,
                level: false,
                changes: 0,
                held: None,
            });
            at = bit + 1;
        }
        span(&mut parts, at, total);
        span(&mut parts, total, logic.unitsize * 8);
        Self {
            unit: logic.unitsize,
            pos: 0,
            past_first: false,
            sample: 0,
            parts,
            scan,
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        match &mut self.scan {
            Scan::Bytes {
                first,
                last,
                changes,
                tracks,
            } => {
                let unit = self.unit;
                let mut bytes = bytes;
                if first.len() < unit {
                    let (sample, rest) = bytes.split_at(bytes.len().min(unit - first.len()));
                    first.extend(sample);
                    bytes = rest;
                    if first.len() < unit {
                        return;
                    }
                    last.clone_from(first);
                    self.sample = 1;
                }
                // The rest of a sample the bytes before these cut short, then the whole ones.
                if last.len() > unit {
                    let (sample, rest) = bytes.split_at(bytes.len().min(2 * unit - last.len()));
                    last.extend(sample);
                    bytes = rest;
                    if last.len() < 2 * unit {
                        return;
                    }
                    let (was, now) = last.split_at(unit);
                    count_changes(unit, was, now, self.sample, changes, tracks);
                    self.sample += 1;
                    last.drain(..unit);
                }
                let (whole, rest) = bytes.split_at(bytes.len() - bytes.len() % unit);
                if !whole.is_empty() {
                    count_changes(unit, last, whole, self.sample, changes, tracks);
                    self.sample += (whole.len() / unit) as u64;
                    last.copy_from_slice(&whole[whole.len() - unit..]);
                }
                last.extend(rest);
            }
            Scan::Parts { cursor } => {
                for &b in bytes {
                    let lo = self.pos * 8;
                    while self.parts[*cursor].end() <= lo {
                        *cursor += 1;
                    }
                    let mut i = *cursor;
                    loop {
                        match &mut self.parts[i] {
                            Part::Named {
                                bit,
                                first,
                                level,
                                changes,
                                ..
                            } => {
                                let now = b >> (*bit - lo) & 1 == 1;
                                if !self.past_first {
                                    *first = now;
                                } else if now != *level {
                                    *changes += 1;
                                }
                                *level = now;
                            }
                            Part::Unnamed {
                                from,
                                to,
                                set,
                                clear,
                            } => {
                                let (a, z) = ((*from).max(lo) - lo, (*to).min(lo + 8) - lo);
                                let mask = (0xffu16 << a & 0xffu16 >> (8 - z)) as u8;
                                *set |= b & mask != 0;
                                *clear |= b & mask != mask;
                            }
                        }
                        if self.parts[i].end() >= lo + 8 {
                            break;
                        }
                        i += 1;
                    }
                    *cursor = i;
                    self.pos += 1;
                    if self.pos == self.unit {
                        self.pos = 0;
                        *cursor = 0;
                        self.past_first = true;
                    }
                }
            }
        }
    }

    /// The parts, each with what the stream said of it. A bit the stream never reached keeps
    /// its part as it was made: first low, no changes, never set or clear.
    fn finish(self) -> Vec<Part> {
        let Scan::Bytes {
            first,
            last,
            changes,
            mut tracks,
        } = self.scan
        else {
            return self.parts;
        };
        let read = first.len() * 8;
        let bit = |bytes: &[u8], i: usize| bytes[i / 8] >> (i % 8) & 1 == 1;
        let mut parts = self.parts;
        for part in &mut parts {
            match part {
                Part::Named {
                    bit: i,
                    first: f,
                    level,
                    changes: c,
                    held,
                } if *i < read => {
                    *f = bit(&first, *i);
                    *level = bit(&last, *i);
                    *c = changes[*i / 8][*i % 8];
                    *held = (tracks.as_mut())
                        .and_then(|t| t.bits[*i].take())
                        .map(|t| t.bytes);
                }
                Part::Named { .. } => {}
                Part::Unnamed {
                    from,
                    to,
                    set,
                    clear,
                } => {
                    for i in *from..(*to).min(read) {
                        let (first, changed) = (bit(&first, i), changes[i / 8][i % 8] > 0);
                        *set |= first || changed;
                        *clear |= !first || changed;
                    }
                }
            }
        }
        parts
    }
}

/// A member's stored bytes.
struct Raw {
    data: Arc<[u8]>,
    pos: usize,
    end: usize,
}

impl Read for Raw {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = buf.len().min(self.end - self.pos);
        buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// A stream's members decompressed one after another.
struct StreamReader {
    data: Arc<[u8]>,
    stream: Arc<Stream>,
    next: usize,
    current: Option<Box<dyn Read + Send>>,
}

impl StreamReader {
    fn new(data: &Arc<[u8]>, stream: &Arc<Stream>) -> Self {
        Self {
            data: Arc::clone(data),
            stream: Arc::clone(stream),
            next: 0,
            current: None,
        }
    }
}

impl Read for StreamReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if let Some(current) = &mut self.current {
                let n = current.read(buf)?;
                if n > 0 || buf.is_empty() {
                    return Ok(n);
                }
                self.current = None;
            }
            let Some(member) = self.stream.members.get(self.next) else {
                return Ok(0);
            };
            self.next += 1;
            self.current = Some(match member {
                Member::Stored { start, size } => Box::new(Raw {
                    data: Arc::clone(&self.data),
                    pos: *start,
                    end: start + size,
                }),
                Member::Deflated(entry) => {
                    let input: Arc<dyn Input> = Arc::new(Arc::clone(&self.data));
                    Box::new(Unzipping::new(input, entry))
                }
            });
        }
    }
}

/// One bit of every logic sample, read from the stream a chunk at a time: the byte holding it is
/// all a sample needs, however wide the sample.
struct BitEdges {
    reader: StreamReader,
    unit: u64,
    mask: u8,
    level: bool,
    /// The tick of the next sample.
    tick: i64,
    /// Samples not yet looked at.
    remaining: u64,
    /// Stream bytes not yet read.
    left: u64,
    buf: Vec<u8>,
    /// The stream offset of `buf[0]`, and the bytes it holds.
    at: u64,
    len: usize,
    /// The stream offset of the next sample's byte.
    next: u64,
    #[cfg(test)]
    per_sample: bool,
}

impl Iterator for BitEdges {
    type Item = i64;

    fn next(&mut self) -> Option<i64> {
        #[cfg(test)]
        if self.per_sample {
            return self.next_per_sample();
        }
        while self.remaining > 0 {
            while self.next >= self.at + self.len as u64 {
                self.at += self.len as u64;
                let n = (self.buf.len() as u64).min(self.left) as usize;
                self.reader.read_exact(&mut self.buf[..n]).expect(VALIDATED);
                self.left -= n as u64;
                self.len = n;
            }
            // The samples whose byte is in the buffer, looked at together.
            let from = (self.next - self.at) as usize;
            let held = ((self.len - from - 1) as u64 / self.unit + 1).min(self.remaining);
            let bytes = &self.buf[from..self.len];
            let found = first_change(bytes, self.unit as usize, self.mask, self.level, held);
            let looked = found.map_or(held, |k| k + 1);
            let tick = self.tick + found.unwrap_or(0) as i64;
            self.next += looked * self.unit;
            self.tick += looked as i64;
            self.remaining -= looked;
            if found.is_some() {
                self.level = !self.level;
                return Some(tick);
            }
        }
        None
    }
}

/// Of the first `n` samples in `bytes`, one every `unit` bytes, the first whose bit `mask`
/// isn't `level`. A sample a byte wide is looked at eight at a time.
fn first_change(bytes: &[u8], unit: usize, mask: u8, level: bool, n: u64) -> Option<u64> {
    let n = n as usize;
    let mut k = 0;
    if unit == 1 {
        let wide = u64::from_ne_bytes([mask; 8]);
        let same = if level { wide } else { 0 };
        while k + 8 <= n {
            let word = u64::from_ne_bytes(bytes[k..k + 8].try_into().unwrap());
            let changed = (word & wide) ^ same;
            if changed != 0 {
                let byte = if cfg!(target_endian = "little") {
                    changed.trailing_zeros()
                } else {
                    changed.leading_zeros()
                } / 8;
                return Some((k + byte as usize) as u64);
            }
            k += 8;
        }
    }
    (k..n)
        .find(|&i| (bytes[i * unit] & mask != 0) != level)
        .map(|i| i as u64)
}

#[cfg(test)]
impl BitEdges {
    /// `next`, a sample at a time, as it was before `first_change`: the tests' reference.
    fn next_per_sample(&mut self) -> Option<i64> {
        while self.remaining > 0 {
            while self.next >= self.at + self.len as u64 {
                self.at += self.len as u64;
                let n = (self.buf.len() as u64).min(self.left) as usize;
                self.reader.read_exact(&mut self.buf[..n]).expect(VALIDATED);
                self.left -= n as u64;
                self.len = n;
            }
            let level = self.buf[(self.next - self.at) as usize] & self.mask != 0;
            let tick = self.tick;
            self.next += self.unit;
            self.tick += 1;
            self.remaining -= 1;
            if level != self.level {
                self.level = level;
                return Some(tick);
            }
        }
        None
    }
}

#[cfg(test)]
thread_local! {
    /// Whether the bit iterators made on this thread go a sample at a time.
    static PER_SAMPLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct Values {
    reader: StreamReader,
    remaining: u64,
    buf: Vec<u8>,
    pos: usize,
    len: usize,
}

impl Iterator for Values {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.pos == self.len {
            if self.remaining == 0 {
                return None;
            }
            let n = self.remaining.min(BLOCK as u64) as usize;
            self.reader
                .read_exact(&mut self.buf[..n * 4])
                .expect(VALIDATED);
            self.remaining -= n as u64;
            self.pos = 0;
            self.len = n;
        }
        let at = self.pos * 4;
        self.pos += 1;
        Some(f32::from_le_bytes(
            self.buf[at..at + 4].try_into().expect("4 bytes"),
        ))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = (self.len - self.pos) as u64 + self.remaining;
        let left = usize::try_from(left).unwrap_or(usize::MAX);
        (left, Some(left))
    }
}

struct Logic {
    capturefile: String,
    unitsize: usize,
    total: u32,
    names: BTreeMap<u32, String>,
}

struct AnalogChannel {
    /// The number in its `analogN` key and its member names.
    index: u32,
    name: Option<String>,
}

struct Metadata {
    samplerate: Option<u64>,
    logic: Option<Logic>,
    analog: Vec<AnalogChannel>,
    extra: BTreeMap<String, String>,
}

impl Metadata {
    fn parse(text: &str) -> Result<Self, Error> {
        // GKeyFile has no quoting, and its escapes differ from rust-ini's: take values raw and
        // unescape them here.
        let ini = Ini::load_from_str_opt(
            text,
            ParseOption {
                enabled_quote: false,
                enabled_escape: false,
                ..ParseOption::default()
            },
        )
        .map_err(|e| invalid(format!("metadata: {e}")))?;

        let mut extra = BTreeMap::new();
        let mut device = None;
        let mut sections = HashSet::new();
        for (section, properties) in &ini {
            let Some(section) = section else {
                if properties.is_empty() {
                    continue;
                }
                return Err(invalid("metadata has keys before its first [section]"));
            };
            if !sections.insert(section) {
                return Err(invalid(format!("metadata repeats [{section}]")));
            }
            let mut keys = HashSet::new();
            let mut pairs = Vec::new();
            for (key, value) in properties {
                if !keys.insert(key) {
                    return Err(invalid(format!("metadata repeats `{key}` in [{section}]")));
                }
                pairs.push((key.to_owned(), unescape(value)?));
            }
            match section {
                "global" => {
                    for (key, value) in pairs {
                        extra.insert(key, value);
                    }
                }
                "device 1" => device = Some(pairs),
                other => {
                    return Err(invalid(format!(
                        "metadata section [{other}]: only [global] and [device 1] are read"
                    )));
                }
            }
        }
        let device = device.ok_or_else(|| invalid("metadata has no [device 1]"))?;

        let mut samplerate = None;
        let mut capturefile = None;
        let mut total_probes = None;
        let mut total_analog = None;
        let mut unitsize = None;
        let mut probes = BTreeMap::new();
        let mut analogs = BTreeMap::new();
        for (key, value) in device {
            match key.as_str() {
                "samplerate" => {
                    samplerate = Some(
                        parse_samplerate(&value)
                            .map_err(|e| invalid(format!("samplerate {value:?}: {e}")))?,
                    );
                }
                "capturefile" => capturefile = Some(value),
                "total probes" => total_probes = Some(count(&key, &value)?),
                "total analog" => total_analog = Some(count(&key, &value)?),
                "unitsize" => unitsize = Some(count(&key, &value)?),
                // libsigrok refuses the file on any other key starting with these.
                _ if key.starts_with("probe") => {
                    probes.insert(numbered(&key, "probe")?, value);
                }
                _ if key.starts_with("analog") => {
                    analogs.insert(numbered(&key, "analog")?, value);
                }
                _ => {
                    if extra.insert(key.clone(), value).is_some() {
                        return Err(invalid(format!(
                            "metadata has `{key}` in both [global] and [device 1]"
                        )));
                    }
                }
            }
        }

        let total = total_probes.unwrap_or(0);
        let logic = match capturefile {
            Some(capturefile) => {
                let total = total_probes
                    .ok_or_else(|| invalid("metadata has a capturefile but no total probes"))?;
                let unitsize = unitsize
                    .ok_or_else(|| invalid("metadata has a capturefile but no unitsize"))?;
                if unitsize == 0 || u64::from(unitsize) * 8 < u64::from(total) {
                    return Err(invalid(format!(
                        "unitsize {unitsize} does not hold {total} probes"
                    )));
                }
                if let Some((&n, _)) = probes.iter().find(|&(&n, _)| n > total) {
                    return Err(invalid(format!("probe{n}, but total probes is {total}")));
                }
                Some(Logic {
                    capturefile,
                    unitsize: unitsize as usize,
                    total,
                    names: probes,
                })
            }
            None => {
                if let Some(n) = probes.keys().next() {
                    return Err(invalid(format!(
                        "probe{n}, but no capturefile holds logic data"
                    )));
                }
                None
            }
        };

        // Analog channels number on from the logic ones, as libsigrok's reader assumes.
        let analog_count = total_analog.unwrap_or(0);
        let first = total + 1;
        let last = u64::from(total) + u64::from(analog_count);
        if let Some(&n) = analogs.keys().find(|&&n| n < first || u64::from(n) > last) {
            return Err(invalid(format!(
                "analog{n}, but analog channels are numbered {first} to {last}"
            )));
        }
        let analog = (0..analog_count)
            .map(|i| {
                let index = first + i;
                AnalogChannel {
                    index,
                    name: analogs.remove(&index),
                }
            })
            .collect();

        Ok(Self {
            samplerate,
            logic,
            analog,
            extra,
        })
    }
}

fn count(key: &str, value: &str) -> Result<u32, Error> {
    value
        .trim()
        .parse()
        .map_err(|_| invalid(format!("`{key}` is {value:?}, not a count")))
}

fn numbered(key: &str, prefix: &str) -> Result<u32, Error> {
    let digits = &key[prefix.len()..];
    match digits.parse::<u32>() {
        Ok(n) if n > 0 && digits.bytes().all(|b| b.is_ascii_digit()) => Ok(n),
        _ => Err(invalid(format!(
            "metadata key `{key}`: libsigrok expects {prefix}N with N from 1"
        ))),
    }
}

/// GKeyFile's value escapes.
fn unescape(value: &str) -> Result<String, Error> {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next() {
            Some('s') => ' ',
            Some('n') => '\n',
            Some('t') => '\t',
            Some('r') => '\r',
            Some('\\') => '\\',
            other => {
                return Err(invalid(format!(
                    "metadata value {value:?}: invalid escape {other:?}"
                )));
            }
        });
    }
    Ok(out)
}

/// A samplerate as libsigrok's `sr_samplerate_string` writes it ("100 kHz", "31.5 kHz") and
/// `sr_parse_sizestring` reads it, in whole hertz.
///
/// Where libsigrok's parser misreads, this refuses rather than agree or disagree silently: it
/// drops a fraction written without a space before the prefix ("1.5kHz" is 1 Hz to libsigrok),
/// truncates a fraction of a hertz, and reads `m` and `p` as mega and peta.
pub fn parse_samplerate(text: &str) -> Result<u64, String> {
    let text = text.trim();
    let int_len = text.bytes().take_while(u8::is_ascii_digit).count();
    if int_len == 0 {
        return Err("no number".to_owned());
    }
    let (int, rest) = text.split_at(int_len);
    let (frac, rest) = match rest.strip_prefix('.') {
        Some(rest) => {
            let len = rest.bytes().take_while(u8::is_ascii_digit).count();
            let (frac, rest) = rest.split_at(len);
            if !rest.starts_with(' ') && !rest.trim_start().is_empty() {
                return Err(
                    "a fraction needs a space before the unit, or libsigrok drops it".to_owned(),
                );
            }
            (frac, rest)
        }
        None => ("", rest),
    };
    let rest = rest.trim_start_matches(' ');
    let (exponent, unit) = match rest.chars().next() {
        Some('k' | 'K') => (3, &rest[1..]),
        Some('M') => (6, &rest[1..]),
        Some('g' | 'G') => (9, &rest[1..]),
        Some('t' | 'T') => (12, &rest[1..]),
        Some('P') => (15, &rest[1..]),
        Some('e' | 'E') => (18, &rest[1..]),
        Some('m' | 'p') => {
            return Err(
                "libsigrok reads `m` as mega and `p` as peta; refusing the ambiguity".into(),
            );
        }
        _ => (0, rest),
    };
    if !(unit.is_empty() || unit.eq_ignore_ascii_case("hz")) {
        return Err(format!("unit {unit:?} is not Hz"));
    }
    let frac = frac.trim_end_matches('0');
    let digits: u128 = format!("{int}{frac}")
        .parse()
        .map_err(|_| "too large".to_owned())?;
    let scale = exponent - frac.len() as i32;
    let hz = if scale >= 0 {
        10u128
            .checked_pow(scale as u32)
            .and_then(|p| digits.checked_mul(p))
    } else {
        // Past 38 fraction digits the power passes u128, and no such rate is a whole number of hertz.
        match 10u128.checked_pow((-scale) as u32) {
            Some(p) if digits.is_multiple_of(p) => Some(digits / p),
            _ => return Err("not a whole number of hertz".to_owned()),
        }
    };
    match hz.map(u64::try_from) {
        Some(Ok(0)) => Err("zero".to_owned()),
        Some(Ok(hz)) => Ok(hz),
        _ => Err("too large".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// What an import holds, every edge and value drained, as text to compare.
    fn described(import: Import) -> String {
        let mut out = format!("{:?}\n", import.skipped);
        let recording = import.recording;
        out += &format!(
            "{:?} {} {:?} {:?}\n",
            recording.timebase, recording.length, recording.derived, recording.sources
        );
        for channel in recording.channels {
            out += &format!(
                "{} {} {} ",
                channel.name, channel.source_name, channel.source
            );
            match channel.data {
                ChannelData::Digital(d) => {
                    out += &format!("digital {} {} {} {:?}: ", d.initial, d.end, d.count, d.gaps);
                    for edge in d.edges {
                        out += &format!("{edge},");
                    }
                }
                ChannelData::Analog(a) => {
                    out += &format!(
                        "analog {} {} {:?} {:?}: ",
                        a.unit, a.first, a.period, a.count
                    );
                    if let Samples::F32(values) = a.samples {
                        for value in values {
                            out += &format!("{},", value.to_bits());
                        }
                    }
                }
            }
            out += "\n";
        }
        out
    }

    /// The same file as crates/bench/benches/zip.rs's `large_sr`: six probes, 4 Mi samples in
    /// four chunks, two analog channels.
    fn large_sr() -> Vec<u8> {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        let member = |zip: &mut zip::ZipWriter<_>, name: &str, bytes: &[u8]| {
            zip.start_file(name, options).unwrap();
            zip.write_all(bytes).unwrap();
        };
        member(&mut zip, "version", b"2");
        let meta = "[global]\nsigrok version=0.5.2\n\n[device 1]\ncapturefile=logic-1\n\
                    total probes=6\nsamplerate=1 MHz\ntotal analog=2\nprobe1=CLK\nprobe2=DATA\n\
                    probe3=CS\nprobe4=IRQ\nprobe5=A\nprobe6=B\nanalog7=V\nanalog8=mA\nunitsize=1\n";
        member(&mut zip, "metadata", meta.as_bytes());
        let (mut data, mut cs, mut slow) = (0u8, 0u8, 0u8);
        for chunk in 1..=4 {
            let mut bytes = Vec::with_capacity(1 << 20);
            for i in 0..1u64 << 20 {
                let r = next();
                if r % 37 == 0 {
                    data ^= 1;
                }
                if r % 4099 == 0 {
                    cs ^= 1;
                }
                if r % 65_537 == 0 {
                    slow ^= 0b1100;
                }
                let clock = ((i / 3) & 1) as u8;
                bytes.push(clock | data << 1 | cs << 2 | slow << 2);
            }
            member(&mut zip, &format!("logic-1-{chunk}"), &bytes);
        }
        for (n, scale) in [(7, 3.3f32), (8, 120.0)] {
            let values: Vec<u8> = (0..1u32 << 19)
                .flat_map(|i| {
                    let wave = (i as f32 / 4096.0).sin() * scale;
                    let noise = (next() % 1000) as f32 / 1000.0 * scale / 50.0;
                    (wave + noise).to_le_bytes()
                })
                .collect();
            member(&mut zip, &format!("analog-1-{n}-1"), &values);
        }
        zip.finish().unwrap().into_inner()
    }

    /// A session of 10,000 samples `unit` bytes wide, the `probes` named, every bit toggling at
    /// random: a sample's bytes fall across the iterators' 4 KiB reads.
    fn wide(unit: usize, probes: &[u32]) -> Vec<u8> {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut sample = vec![0u8; unit];
        let mut stream = Vec::new();
        for _ in 0..10_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let byte = (seed % unit as u64) as usize;
            sample[byte] ^= 1 << ((seed >> 32) % 8);
            stream.extend_from_slice(&sample);
        }
        let names: String = probes.iter().map(|p| format!("probe{p}=P{p}\n")).collect();
        let meta = format!(
            "[global]\nsigrok version=0.5.2\n\n[device 1]\ncapturefile=logic-1\n\
             total probes={}\nsamplerate=1 MHz\n{names}unitsize={unit}\n",
            unit * 8
        );
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, bytes) in [
            ("version", b"2".to_vec()),
            ("metadata", meta.into_bytes()),
            ("logic-1", stream),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(&bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    /// The byte-wise scan, the edges it holds and the edges found eight samples at a time give the import the part
    /// scan and the edges found a sample at a time give, on every sigrok fixture and on the
    /// bench's large file: the same channels, skipped bits, edges and values.
    #[test]
    fn a_bytewise_scan_imports_as_the_part_scan_does() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import");
        let mut files: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "sr"))
            .map(|p| (p.display().to_string(), std::fs::read(&p).unwrap()))
            .collect();
        assert!(files.len() >= 6, "{} fixtures", files.len());
        files.push(("large.sr".into(), large_sr()));
        files.push(("3 bytes a sample".into(), wide(3, &[1, 9, 17, 24])));
        files.push(("8 bytes a sample".into(), wide(8, &[1, 30, 64])));
        files.push(("11 bytes a sample".into(), wide(11, &[2, 17, 88])));
        files.push(("65 bytes a sample".into(), wide(65, &[1, 8, 300, 513, 520])));
        // Every bit named, one of which changes in the sample that a read cuts in two.
        let every: Vec<u32> = (1..=88).collect();
        files.push(("88 names".into(), wide(11, &every)));
        for (name, bytes) in files {
            let data: Arc<[u8]> = bytes.into();
            let held = described(read_with(Arc::clone(&data), "f.sr", Scan::for_unit).unwrap());
            let bytewise = described(read_with(Arc::clone(&data), "f.sr", Scan::cramped).unwrap());
            PER_SAMPLE.set(true);
            let reference = described(read_with(data, "f.sr", Scan::by_parts).unwrap());
            PER_SAMPLE.set(false);
            assert!(bytewise == reference, "{name} imports otherwise");
            assert!(held == reference, "{name} holds other edges");
        }
    }

    #[test]
    fn samplerates() {
        for (text, hz) in [
            ("1 Hz", 1),
            ("100 Hz", 100),
            ("1 kHz", 1_000),
            ("100 kHz", 100_000),
            ("31.5 kHz", 31_500),
            ("1.000001 GHz", 1_000_001_000),
            ("24 MHz", 24_000_000),
            ("2.50 MHz", 2_500_000),
            ("1 EHz", 1_000_000_000_000_000_000),
            ("18446744073709551615 Hz", u64::MAX),
            ("100k", 100_000),
            ("100 khz", 100_000),
            ("1.5 kHz", 1_500),
            (" 10 MHz ", 10_000_000),
        ] {
            assert_eq!(parse_samplerate(text), Ok(hz), "{text:?}");
        }
    }

    #[test]
    fn samplerates_refused() {
        for text in [
            "",
            "kHz",
            "0 Hz",
            "1.5 Hz",
            "1.0005 kHz",
            "1.5kHz",
            "1 mHz",
            "1 pHz",
            "18446744073709551616 Hz",
            "19 EHz",
            "-1 Hz",
            "1 kHz extra",
            "1 k Hz",
            "1 s",
        ] {
            assert!(parse_samplerate(text).is_err(), "{text:?} was accepted");
        }
    }
}
