//! `tickwave decode --record`, `--check` and `--full`: a recipe's decode record written into the
//! recording, and whether the one it holds is current (DECODE-RECORD.md).

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_decode::record::{self, Fault, Reading};
use escapement_tickwave_decode::{Host, HostOptions};
use escapement_tickwave_files::{Original, same_file};
use escapement_tickwave_format::annotations;
use escapement_tickwave_format::auxiliary;
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::decode_record::{self as rec, Expect, Place};
use escapement_tickwave_format::record::{CHECK_LEN, PAYLOAD_AT};
use escapement_tickwave_view::{Cache, Recording};
use tracing::{info, info_span};
use tracing_indicatif::span_ext::IndicatifSpanExt;

use crate::Exit;
use crate::sidecar::SidecarFiles;
use crate::words::complain;

/// What the decoded blocks may hold, in bytes, as a view's cache.
const CACHE: usize = 64 << 20;
/// The exit status of a record that is missing, ignored or stale.
pub const STALE_EXIT: u8 = 3;
/// The exit status of a record whose stamps match and that is broken, or whose result a decode
/// now doesn't give.
pub const DIFFERS_EXIT: u8 = 4;

/// Where a decode's `[[decode]]` tables come from.
#[derive(Clone, Copy, Debug)]
pub enum Tables<'a> {
    /// A recipe file.
    Recipe(&'a Path),
    /// A sidecar's hand-written file, its includes beside it.
    Sidecar(&'a Path),
    /// The decoders `-d` gives, of a registry.
    Given(&'a Registry, &'a [String]),
    /// The sidecar bundled in the recording.
    Bundled,
}

/// Reads `len` bytes of `file` from `at`.
pub fn fetch(file: &mut (impl Read + Seek)) -> impl FnMut(u64, u32) -> Result<Vec<u8>> + '_ {
    |at, len| {
        let mut bytes = vec![0; len as usize];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

/// The recipe `tables` gives for the recording at `path`, whose footer is `footer`. A sidecar,
/// given or bundled, is checked against the recording first, and one with a problem fails, each
/// problem printed. A bundled sidecar's `recording` isn't held against the file's name: it names
/// the file the sidecar was bundled from.
pub fn recipe_of(
    path: &Path,
    file: &mut (impl Read + Seek),
    footer: &Footer,
    tables: Tables<'_>,
) -> Result<Recipe> {
    let (name, files): (PathBuf, SidecarFiles) = match tables {
        Tables::Recipe(r) => {
            let text = fs::read_to_string(r).with_context(|| format!("reading {}", r.display()))?;
            return Recipe::parse(&text).with_context(|| format!("reading {}", r.display()));
        }
        Tables::Given(registry, given) => {
            return crate::decoders::recipe(registry, &footer.header, given);
        }
        Tables::Sidecar(s) => (s.to_owned(), crate::sidecar::read_sidecar(s)?),
        Tables::Bundled => match bundled(path, file, footer)? {
            Some(sidecar) => sidecar,
            None => bail!(
                "{}: bundles no sidecar to say what to decode. Give a decoder with -d, such as \
                 `-d uart` (`tickwave decoders` lists them), or --recipe or --sidecar",
                path.display()
            ),
        },
    };
    crate::sidecar::say_later(&name, &files);
    let checked = match tables {
        Tables::Bundled => crate::sidecar::resolve_bundled(&footer.header, &files),
        _ => crate::sidecar::resolve_files(&footer.header, path, &files),
    };
    crate::sidecar::reported(&name, checked)?;
    let included = crate::sidecar::included(&files);
    let (tables, problems) = annotations::analyses(&files[0].1, &included, &footer.header);
    if let Some(p) = problems.first() {
        bail!("{}: {p}", name.display());
    }
    Ok(Recipe::from_tables(&tables)?)
}

/// The sidecar bundled in the recording at `path`, whose footer is `footer`, its hand-written file
/// first, and the name its problems are reported under; None where it bundles none.
pub fn bundled(
    path: &Path,
    file: &mut (impl Read + Seek),
    footer: &Footer,
) -> Result<Option<(PathBuf, SidecarFiles)>> {
    let sidecar = footer.read_sidecar(fetch(file))?;
    sidecar.map(|s| hand_first(path, s.files)).transpose()
}

/// `files`, bundled in the recording at `path`, as `bundled` gives them.
fn hand_first(path: &Path, mut files: BTreeMap<String, String>) -> Result<(PathBuf, SidecarFiles)> {
    let hand = match annotations::hand_written(files.keys().map(String::as_str)) {
        Ok(hand) => hand.to_owned(),
        Err(n) => bail!(
            "{}: its bundled sidecar holds {n} TOML files, not one",
            path.display()
        ),
    };
    let name = bundled_name(path, &hand);
    let first = files.remove_entry(&hand);
    Ok((name, first.into_iter().chain(files).collect()))
}

/// The name a sidecar bundled in the recording at `path` goes by, `hand` its hand-written file.
pub fn bundled_name(path: &Path, hand: &str) -> PathBuf {
    PathBuf::from(format!("{} (bundled {hand})", path.display()))
}

/// `sidecar::say_later` of the sidecar bundled in the recording at `path`, for a command that reads
/// of it only what it shows. A generator's lines are read only where its first line names a later
/// version. A bundle that doesn't read is for what reads it to report.
pub fn say_later(path: &Path, file: &mut (impl Read + Seek), footer: &Footer) {
    let Ok(Some(heads)) = footer.read_bundle(fetch(file)) else {
        return;
    };
    let files = match heads.values().any(|t| annotations::later_generator(t)) {
        true => bundled(path, file, footer),
        false => hand_first(path, heads).map(Some),
    };
    if let Ok(Some((name, files))) = files {
        crate::sidecar::say_later(&name, &files);
    }
}

/// The recording at `path`, open for decoding.
fn open(path: &Path) -> Result<Arc<Recording>> {
    let file = fs::File::open(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(Arc::new(
        Recording::open(Arc::new(file), Cache::new(CACHE))
            .with_context(|| format!("reading {}", path.display()))?,
    ))
}

/// What a reader holds the record in a file of `footer` against.
fn expect(footer: &Footer) -> Expect {
    Expect::new(*footer.header.content_id.as_bytes(), footer.header.length)
}

/// A whole record's payload.
fn payload(record: &[u8]) -> &[u8] {
    &record[PAYLOAD_AT..record.len() - CHECK_LEN]
}

/// A decode record a header places, its bytes and those opened, or why a reader ignores it.
pub type Opened = Result<(Place, Vec<u8>, rec::Opened), String>;

/// The decode record the file's header places, whole, and opened from the head the header places,
/// as a viewer opens it: None where it places none, and why a reader ignores it where it doesn't
/// fit the file or doesn't open.
pub fn placed(file: &mut fs::File, footer: &Footer) -> Result<Option<Opened>> {
    let Some(found) = auxiliary::placed(footer, fetch(file))? else {
        return Ok(None);
    };
    Ok(Some(found.and_then(|(place, bytes)| {
        let head = (bytes.get(..place.head as usize)).ok_or("a head past its record")?;
        let opened = rec::Opened::open(head, place, &expect(footer)).map_err(|e| e.0)?;
        Ok((place, bytes, opened))
    })))
}

/// `n` of what `one` names, `many` past one: "1 analysis", "2 analyses".
fn counted(n: usize, one: &str, many: &str) -> String {
    match n {
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

/// Writes the decode record of the recipe `tables` gives over the recording at `path`, through
/// `registry`'s decoders, into the file or into a copy at `output`: in place of its own, just
/// before its annotation bundle or its footer, every byte before it kept. A file whose record
/// holds that result already is left as it is, or copied as it is.
///
/// A decode takes a while. The file it updates is the one there after it: a bundle made meanwhile
/// stays, and another recording is an error and stays too.
pub fn write(
    registry: &Registry,
    path: &Path,
    output: Option<&Path>,
    tables: Tables<'_>,
    options: record::Options,
) -> Result<()> {
    let started = Instant::now();
    let dest = output.unwrap_or(path);
    crate::output::check(
        dest,
        match tables {
            Tables::Recipe(p) | Tables::Sidecar(p) => Some(p),
            Tables::Given(..) | Tables::Bundled => None,
        },
    )?;
    let in_place = same_file(dest, path);
    let (mut file, _, mut footer) = crate::recording::read_footer(path)?;
    let recipe = recipe_of(path, &mut file, &footer, tables)?;
    if recipe.analyses.is_empty() {
        bail!("{}: no [[decode]] table to decode with", path.display());
    }
    let rec = open(path)?;
    let written = pass(registry, path, &rec, &recipe, options)?;
    let result = rec::result(payload(&written.record))?;
    let decoded = footer.header.content_id;
    let mut tries = 0..crate::output::TRIES;
    loop {
        if tries.next().is_none() {
            return Err(crate::output::changing(path));
        }
        if in_place {
            (file, _, footer) = crate::recording::read_footer(path)?;
            if footer.header.content_id != decoded {
                return Err(crate::output::replaced(path));
            }
        }
        let original = Original::of(&file)?;
        let trailer = &footer.trailer;
        let footer_record = fetch(&mut file)(trailer.footer_offset, trailer.footer_len)?;
        // Placed first, so a file whose record lies elsewhere is refused whatever it holds.
        let placed_tail = auxiliary::place_decode_record(
            &footer_record,
            &footer,
            Some(&written.record),
            fetch(&mut file),
        )
        .with_context(|| format!("placing the decode record in {}", path.display()))?;
        let held = match placed(&mut file, &footer)? {
            Some(Ok((_, bytes, _))) => rec::result(payload(&bytes)).ok(),
            _ => None,
        };
        if held.as_ref() == Some(&result) {
            if !in_place {
                crate::output::write_atomically(dest, |out| {
                    file.seek(SeekFrom::Start(0))?;
                    std::io::copy(&mut file, out)?;
                    Ok(())
                })?;
            }
            info!(
                "{}: its decode record holds what decoding it gives, so the file is as it was",
                dest.display()
            );
            return Ok(());
        }
        let record = |out: &mut fs::File| {
            crate::output::copy_then(&mut file, placed_tail.keep, &placed_tail.tail, out)?;
            let (_, check) = crate::recording::footer_of(out, dest)?;
            if check.header.content_id != decoded {
                bail!("writing the decode record changed the content id");
            }
            match placed(out, &check)? {
                Some(Ok((_, bytes, _))) if rec::result(payload(&bytes))? == result => Ok(()),
                _ => bail!(
                    "{}: the decode record written doesn't read back",
                    dest.display()
                ),
            }
        };
        if !in_place {
            crate::output::write_atomically(dest, record)?;
            break;
        }
        if crate::output::update(dest, &original, record)? {
            break;
        }
    }
    let checkpoints: usize = (written.chains.iter()).map(|c| c.checkpoints.len()).sum();
    info!(
        "{}: decode record of {}, {}, {} bytes, in {:.1} s",
        dest.display(),
        counted(written.head.analyses.len(), "analysis", "analyses"),
        counted(checkpoints, "checkpoint", "checkpoints"),
        written.record.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

/// The pass that writes the record of `recipe` over `rec`, the recording at `path`, with a
/// progress bar.
fn pass(
    registry: &Registry,
    path: &Path,
    rec: &Arc<Recording>,
    recipe: &Recipe,
    options: record::Options,
) -> Result<record::Written> {
    let span = info_span!("decode record");
    span.pb_set_style(
        &indicatif::ProgressStyle::with_template("{span_name} {wide_bar} {percent}% {eta}")
            .expect("a fixed template"),
    );
    let length = rec.length().max(1);
    span.pb_set_length(length as u64);
    let _entered = span.enter();
    let written = record::write_reporting(rec, recipe, registry, options, &mut |reached| {
        span.pb_set_position(reached.clamp(0, length) as u64);
    });
    written.with_context(|| format!("decoding {}", path.display()))
}

/// Why a checkpoint of the record `bytes` holds, as `reading` takes them, doesn't restore on
/// `host`: the first that doesn't. None where each does.
fn unrestored(reading: &Reading, host: &Host, recipe: &Recipe, bytes: &[u8]) -> Option<String> {
    for t in recipe.analyses.iter().filter(|t| t.upstream().is_none()) {
        let Some(root) = host.index(&t.id) else {
            return Some(format!(
                "analysis {:?}: the host holds no such analysis",
                t.id
            ));
        };
        let at = match reading.checkpoints(root) {
            Ok(at) => at,
            Err(why) => return Some(format!("analysis {:?}: its checkpoints: {why}", t.id)),
        };
        // A frame's checkpoints are restored from one decode of it.
        for ats in at.chunk_by(|a, b| a.frame == b.frame) {
            let k = ats[0].frame;
            let frame = (reading.opened.frame_at(k)).and_then(|(offset, len)| {
                bytes.get(offset as usize..(offset + u64::from(len)) as usize)
            });
            let Some(frame) = frame else {
                return Some(format!(
                    "analysis {:?}: its head lists checkpoint frame {k}, which the record lacks",
                    t.id
                ));
            };
            let restored = reading.restore_frame(host, root, ats, frame);
            if let Some((at, Err(e))) = ats.iter().zip(&restored).find(|(_, r)| r.is_err()) {
                return Some(format!(
                    "analysis {:?}: its checkpoint at {} doesn't restore: {e}",
                    t.id, at.entry.consumed
                ));
            }
        }
    }
    None
}

/// Checks that the recording at `path` holds a decode record current for the recipe `tables`
/// gives and `registry`'s decoders, and with `full` that decoding the recording again gives its
/// result. Fails with `STALE_EXIT` where it is missing, ignored or stale, its stamps differing
/// from what the recipe binds, and with `DIFFERS_EXIT` where its stamps match and a part of it
/// doesn't read or, with `full`, the result differs; saying why.
pub fn check(
    registry: &Registry,
    path: &Path,
    tables: Tables<'_>,
    full: bool,
    options: record::Options,
) -> Result<()> {
    let (mut file, _, footer) = crate::recording::read_footer(path)?;
    let recipe = recipe_of(path, &mut file, &footer, tables)?;
    if recipe.analyses.is_empty() {
        bail!("{}: no [[decode]] table to check against", path.display());
    }
    let rec = open(path)?;
    let bound = recipe
        .bind(registry, &rec, &[], HostOptions::default())
        .with_context(|| format!("binding the [[decode]] tables over {}", path.display()))?;
    let stale = |why: String| -> Result<()> {
        complain(format_args!("{}: {why}", path.display()));
        Err(Exit(STALE_EXIT).into())
    };
    let (bytes, opened) = match placed(&mut file, &footer)? {
        None => return stale("no decode record".into()),
        Some(Err(why)) => return stale(format!("its decode record is ignored: {why}")),
        Some(Ok((_, bytes, opened))) => (bytes, opened),
    };
    let broken = |why: String| -> Result<()> {
        complain(format_args!(
            "{}: its decode record is broken: {why}",
            path.display()
        ));
        Err(Exit(DIFFERS_EXIT).into())
    };
    let reading = Reading::new(opened, &bound.host, &recipe);
    match reading.stale(&recipe) {
        Some(s) if s.fault == Fault::Stale => {
            return stale(format!("its decode record is stale: {s}"));
        }
        Some(s) => return broken(s.to_string()),
        None => {}
    }
    if let Some(why) = unrestored(&reading, &bound.host, &recipe, &bytes) {
        return broken(why);
    }
    // Its density overviews, decoded, are no part of the pass's result.
    drop(reading);
    if full {
        let written = pass(registry, path, &rec, &recipe, options);
        let stopped = written.as_ref().err().and_then(|e| e.downcast_ref());
        if let Some(record::WriteError::Stopped(stop)) = stopped {
            complain(format_args!(
                "{}: its decode record is current, but decoding the recording again gives another \
                 result: {stop}",
                path.display()
            ));
            return Err(Exit(DIFFERS_EXIT).into());
        }
        let written = written?;
        let now = rec::result(payload(&written.record))?;
        let held = rec::result(payload(&bytes))?;
        if let Some(part) = differs(&held, &now) {
            complain(format_args!(
                "{}: its decode record is current, but decoding the recording again gives another \
                 result: {part} differs",
                path.display()
            ));
            return Err(Exit(DIFFERS_EXIT).into());
        }
    }
    info!(
        "{}: its decode record is current for {}{}",
        path.display(),
        counted(recipe.analyses.len(), "analysis", "analyses"),
        if full {
            ", and decoding the recording again gives its result"
        } else {
            ""
        }
    );
    Ok(())
}

/// The first part of `a` that differs from `b`'s, named; None where the results are equal.
fn differs(a: &rec::Unpacked, b: &rec::Unpacked) -> Option<String> {
    if a.head != b.head {
        return Some("its head".into());
    }
    if a.density != b.density {
        return Some("its density overview".into());
    }
    if a.frames.len() != b.frames.len() {
        return Some("the number of its checkpoint frames".into());
    }
    let k = (a.frames.iter().zip(&b.frames)).position(|(x, y)| x != y)?;
    Some(format!("its checkpoint frame {k}"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use escapement_tickwave_decode::Factory;
    use escapement_tickwave_format::decode::from_memory;
    use escapement_tickwave_format::header::{
        Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_format::model::Ratio;
    use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

    /// A clock period, in the recording's nanoseconds.
    const P: i64 = 20;
    /// Between sessions: longer than swd-sessions' pause.
    const PAUSE: i64 = 25_000_000;

    /// SWD's bits for a transfer, LSB first: acknowledged OK, one turnaround cycle, then two idle
    /// cycles.
    fn bits(ap: bool, read: bool, addr: u8, data: u32) -> Vec<bool> {
        let (a2, a3) = (addr & 4 != 0, addr & 8 != 0);
        let mut out = vec![
            true,
            ap,
            read,
            a2,
            a3,
            ap ^ read ^ a2 ^ a3,
            false,
            true,
            true,
        ];
        out.extend([true, false, false]);
        if !read {
            out.push(true);
        }
        out.extend((0..32).map(|k| data >> k & 1 != 0));
        out.push(data.count_ones() % 2 == 1);
        if read {
            out.push(true);
        }
        out.extend([false, false]);
        out
    }

    /// A session: the DP's id read, SELECT, CSW and TAR written, then `n` MEM-AP reads through
    /// DRW, each with its data from RDBUFF.
    fn session(s: u32, n: u32) -> Vec<bool> {
        let mut out = vec![false; 8];
        out.extend(bits(false, true, 0x0, 0x2BA0_1477));
        out.extend(bits(false, false, 0x8, 0));
        out.extend(bits(true, false, 0x0, 0x2300_0012));
        out.extend(bits(true, false, 0x4, 0x2000_0000));
        for k in 0..n {
            out.extend(bits(true, true, 0xC, 0));
            let x = s.wrapping_mul(7919).wrapping_add(k);
            out.extend(bits(false, true, 0xC, x.wrapping_mul(2_654_435_761)));
        }
        out
    }

    /// Sessions of SWD `PAUSE` apart on SWCLK and SWDIO, at 1 GHz, one of `n` reads each.
    pub(crate) fn swd(path: &Path, sessions: &[u32]) {
        let (mut clk, mut dio) = (vec![], vec![]);
        let (mut rise, mut level) = (100, false);
        for (s, &n) in sessions.iter().enumerate() {
            for b in session(s as u32, n) {
                if b != level {
                    dio.push(rise - P / 2);
                    level = b;
                }
                clk.extend([rise, rise + P / 2]);
                rise += P;
            }
            rise += PAUSE;
        }
        let channel = |name: &str| {
            DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
                .with_source_name(name.to_lowercase())
        };
        let timebase = Ratio::integer(1_000_000_000).unwrap();
        let d = Declaration::new(
            timebase,
            vec![channel("SWCLK"), channel("SWDIO")],
            vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
        )
        .with_overview_shift(6);
        // Blocks far smaller than a re-cut's, so a recording written again shows.
        let options = WriteOptions::default().with_block_bytes(1024);
        let mut w = Writer::new(d, options).unwrap();
        let mut bytes = w.take_output();
        let mut edges: Vec<(i64, usize)> = clk.iter().map(|&t| (t, 0)).collect();
        edges.extend(dio.iter().map(|&t| (t, 1)));
        edges.sort();
        for (k, (t, c)) in edges.into_iter().enumerate() {
            // A block closes at a promise once it holds its share.
            if k % 1000 == 0 {
                w.promise(t).unwrap();
            }
            w.edge(c, t).unwrap();
        }
        bytes.extend(w.take_output());
        let end = rise;
        bytes.extend(&w.finish(end, &[end, end], Finish::default()).unwrap().tail);
        fs::write(path, bytes).unwrap();
    }

    pub(crate) const TABLES: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

    /// A 1.1 sidecar beside `rec` holding `body`.
    pub(crate) fn sidecar(rec: &Path, body: &str) -> PathBuf {
        let (_, _, f) = crate::recording::read_footer(rec).unwrap();
        let path = rec.with_extension("annotations.toml");
        let text = format!(
            "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{}\"\n{body}",
            f.header.content_id
        );
        fs::write(&path, text).unwrap();
        path
    }

    /// The work between checkpoints these small recordings are written with.
    pub(crate) fn options() -> record::Options {
        let mut o = record::Options::default();
        o.spacing = 1 << 12;
        o
    }

    pub(crate) fn registry() -> Registry {
        escapement_tickwave_decoders::recipe::registry()
    }

    /// A recording of three sessions, and a sidecar of `TABLES` beside it.
    pub(crate) struct Case {
        pub(crate) dir: tempfile::TempDir,
        pub(crate) rec: PathBuf,
        pub(crate) sidecar: PathBuf,
    }

    impl Case {
        pub(crate) fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let rec = dir.path().join("s.tickwave");
            swd(&rec, &[60, 90, 40]);
            let sidecar = sidecar(&rec, TABLES);
            Case { dir, rec, sidecar }
        }

        fn at(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }
    }

    /// The footer record of the file `bytes`: its header's JSON and its top index.
    fn footer_of(bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let f = Footer::parse(bytes, bytes.len() as u64).unwrap();
        let at = f.trailer.footer_offset as usize;
        let payload = &bytes[at + PAYLOAD_AT..at + f.trailer.footer_len as usize - CHECK_LEN];
        let header_len = u32::from_le_bytes(payload[..4].try_into().unwrap()) as usize;
        let index_len = u32::from_le_bytes(payload[4..8].try_into().unwrap()) as usize;
        (
            payload[8..8 + header_len].to_vec(),
            payload[8 + header_len..8 + header_len + index_len].to_vec(),
        )
    }

    /// Each record from kind 128 up in `bytes`.
    fn later(bytes: &[u8]) -> Vec<(u64, u8, u64)> {
        let f = Footer::parse(bytes, bytes.len() as u64).unwrap();
        f.placed_from_128(from_memory(bytes)).unwrap()
    }

    /// The record the file at `path` places, opened.
    fn opened(path: &Path) -> (Place, Vec<u8>, rec::Opened) {
        let (mut file, _, f) = crate::recording::read_footer(path).unwrap();
        placed(&mut file, &f).unwrap().unwrap().unwrap()
    }

    #[test]
    fn a_record_goes_just_before_the_bundle_and_the_rest_of_the_file_stays_as_it_was() {
        let case = Case::new();
        let bundled = case.at("s.bundle.tickwave");
        crate::bundle::bundle_file(&case.rec, &case.sidecar, &bundled, false).unwrap();
        let before = fs::read(&bundled).unwrap();
        let f0 = Footer::parse(&before, before.len() as u64).unwrap();
        let (bundle_at, bundle_len) = f0.bundle.unwrap();
        write(&registry(), &bundled, None, Tables::Bundled, options()).unwrap();
        let after = fs::read(&bundled).unwrap();
        let at = bundle_at as usize;
        assert_eq!(after[..at], before[..at], "every byte before the record");
        let (place, bytes, opened) = opened(&bundled);
        assert_eq!(place.offset, bundle_at, "just before the bundle");
        assert_eq!(later(&after), [(bundle_at, rec::KIND, place.length)]);
        let f1 = Footer::parse(&after, after.len() as u64).unwrap();
        let moved = (bundle_at + place.length) as usize;
        assert_eq!(f1.bundle, Some((moved as u64, bundle_len)));
        let len = bundle_len as usize;
        assert_eq!(
            after[moved..moved + len],
            before[at..at + len],
            "the bundle as it was"
        );
        assert_eq!(f1.header.content_id, f0.header.content_id);
        // The footer differs only in `auxiliary`, the header's last member, and the bundle's place.
        let ((h0, i0), (h1, i1)) = (footer_of(&before), footer_of(&after));
        assert_eq!(auxiliary::without_auxiliary(&h1).unwrap(), h0);
        assert!(h1.ends_with(b"}}}"), "{}", String::from_utf8_lossy(&h1));
        assert_eq!(i1[8..], i0[8..]);
        assert_eq!(bytes.len() as u64, place.length);
        assert!(
            !opened.head.frames.is_empty(),
            "a recording with checkpoints"
        );
        crate::verify::verify_file(&bundled, &[], 64 << 20).unwrap();
    }

    #[test]
    fn writing_it_again_leaves_the_file_as_it_is_and_other_tables_replace_it_in_its_place() {
        let case = Case::new();
        let original = fs::read(&case.rec).unwrap();
        let (one, two) = (case.at("one.tickwave"), case.at("two.tickwave"));
        for out in [&one, &two] {
            let tables = Tables::Sidecar(&case.sidecar);
            write(&registry(), &case.rec, Some(out), tables, options()).unwrap();
        }
        assert_eq!(
            fs::read(&case.rec).unwrap(),
            original,
            "-o leaves the recording"
        );
        let first = fs::read(&one).unwrap();
        assert_eq!(fs::read(&two).unwrap(), first, "the same bytes twice");
        write(
            &registry(),
            &one,
            None,
            Tables::Sidecar(&case.sidecar),
            options(),
        )
        .unwrap();
        assert_eq!(fs::read(&one).unwrap(), first, "decoded again, as it was");
        let three = case.at("three.tickwave");
        let tables = Tables::Sidecar(&case.sidecar);
        write(&registry(), &one, Some(&three), tables, options()).unwrap();
        assert_eq!(fs::read(&three).unwrap(), first, "copied as it is");
        // Fewer tables: another record, in the first one's place.
        let swd = case.at("swd.toml");
        fs::write(
            &swd,
            &TABLES[..TABLES.find("\n[[decode]]\nid = \"adi\"").unwrap()],
        )
        .unwrap();
        write(&registry(), &one, None, Tables::Recipe(&swd), options()).unwrap();
        let other = fs::read(&one).unwrap();
        let (place, _, opened) = opened(&one);
        assert_eq!(opened.head.analyses.len(), 1);
        assert_eq!(later(&other), [(place.offset, rec::KIND, place.length)]);
        let at = place.offset as usize;
        assert_eq!(other[..at], first[..at]);
        let f = Footer::parse(&original, original.len() as u64).unwrap();
        assert_eq!(
            place.offset, f.trailer.footer_offset,
            "just before the footer"
        );
    }

    /// `registry`, whose SWD decoder runs `meanwhile` as a decode starts: once the recording has
    /// been read, and before its record is written.
    fn during(meanwhile: impl FnOnce() + Send + 'static) -> Registry {
        let mut registry = registry();
        let swd = (registry.decoders.iter_mut()).find(|e| e.definition().name == "swd");
        let swd = swd.unwrap();
        let own = swd.factory.clone();
        let meanwhile = std::sync::Mutex::new(Some(meanwhile));
        swd.factory = Factory::by_input(own.definition().clone(), move |_| {
            if let Some(run) = meanwhile.lock().unwrap().take() {
                run();
            }
            own.clone()
        });
        registry
    }

    /// A capture that takes the recording's place during its decode, by its own name or by a link
    /// moved on to it, is refused and stays, and so does the one decoded.
    #[cfg(unix)]
    #[test]
    fn another_recording_that_comes_during_a_decode_stays() {
        use std::os::unix::fs::symlink;
        for linked in [false, true] {
            let case = Case::new();
            let next = case.at("next.tickwave");
            swd(&next, &[70, 50]);
            let (decoded, came) = (fs::read(&case.rec).unwrap(), fs::read(&next).unwrap());
            let named = case.at("latest.tickwave");
            symlink("s.tickwave", &named).unwrap();
            let path = if linked { &named } else { &case.rec };
            let (link, rec) = (named.clone(), case.rec.clone());
            let registry = during(move || {
                if linked {
                    fs::remove_file(&link).unwrap();
                    symlink("next.tickwave", &link).unwrap();
                } else {
                    fs::rename(&next, &rec).unwrap();
                }
            });
            let tables = Tables::Sidecar(&case.sidecar);
            let e = write(&registry, path, None, tables, options()).unwrap_err();
            let said = "another recording took its place meanwhile, so nothing was written";
            assert_eq!(e.to_string(), format!("{}: {said}", path.display()));
            assert!(fs::read(path).unwrap() == came, "linked: {linked}");
            if linked {
                assert!(fs::read(&case.rec).unwrap() == decoded, "the one decoded");
            }
        }
    }

    /// A bundle made over the recording during its decode stays, with the record in it.
    #[test]
    fn a_bundle_made_during_a_decode_stays() {
        let case = Case::new();
        let (rec, sidecar) = (case.rec.clone(), case.sidecar.clone());
        let registry =
            during(move || crate::bundle::bundle_file(&rec, &sidecar, &rec, false).unwrap());
        let tables = Tables::Sidecar(&case.sidecar);
        write(&registry, &case.rec, None, tables, options()).unwrap();
        opened(&case.rec);
        let (mut file, _, footer) = crate::recording::read_footer(&case.rec).unwrap();
        assert!(bundled(&case.rec, &mut file, &footer).unwrap().is_some());
        crate::verify::verify_file(&case.rec, &[], 64 << 20).unwrap();
    }

    /// A copy with `-o` is of the recording decoded, whatever has its name by the end.
    #[test]
    fn a_copy_is_of_the_recording_decoded() {
        let case = Case::new();
        let next = case.at("next.tickwave");
        swd(&next, &[70, 50]);
        let id = |path: &Path| {
            let (_, _, f) = crate::recording::read_footer(path).unwrap();
            f.header.content_id
        };
        let was = id(&case.rec);
        let (rec, copy) = (case.rec.clone(), case.at("copy.tickwave"));
        let registry = during(move || fs::rename(&next, &rec).unwrap());
        let tables = Tables::Sidecar(&case.sidecar);
        write(&registry, &case.rec, Some(&copy), tables, options()).unwrap();
        opened(&copy);
        assert_eq!(id(&copy), was);
        assert_ne!(id(&case.rec), was);
    }

    /// Bundling a decoded recording drops its record and keeps every byte before it, rather than
    /// writing the recording again.
    #[test]
    fn bundling_a_decoded_recording_keeps_every_byte_before_its_record() {
        let case = Case::new();
        let tables = Tables::Sidecar(&case.sidecar);
        write(&registry(), &case.rec, None, tables, options()).unwrap();
        let (place, _, _) = opened(&case.rec);
        let bundled = case.at("s.bundle.tickwave");
        crate::bundle::bundle_file(&case.rec, &case.sidecar, &bundled, false).unwrap();
        let (decoded, copy) = (fs::read(&case.rec).unwrap(), fs::read(&bundled).unwrap());
        let at = place.offset as usize;
        assert_eq!(copy[..at], decoded[..at]);
        assert_eq!(later(&copy), []);
        let f = Footer::parse(&copy, copy.len() as u64).unwrap();
        assert_eq!(f.bundle.map(|(b, _)| b), Some(place.offset));
    }

    /// The file at `path` with decode record `record` in place of its own, placed as `--record`
    /// places one.
    pub(crate) fn with_record(path: &Path, record: Option<&[u8]>) {
        let bytes = fs::read(path).unwrap();
        let f = Footer::parse(&bytes, bytes.len() as u64).unwrap();
        let at = f.trailer.footer_offset as usize;
        let footer_record = &bytes[at..at + f.trailer.footer_len as usize];
        let p =
            auxiliary::place_decode_record(footer_record, &f, record, from_memory(&bytes)).unwrap();
        let mut out = bytes[..p.keep as usize].to_vec();
        out.extend(p.tail);
        fs::write(path, out).unwrap();
    }

    /// `record`'s result in a record whose frames are compressed at zstd `level`.
    fn recompressed(record: &[u8], level: i32) -> Vec<u8> {
        let u = rec::result(payload(record)).unwrap();
        let z = |raw: &[u8]| escapement_tickwave_format::compress::compress(raw, level).unwrap();
        let (head, density) = (z(&u.head), z(&u.density));
        let frames: Vec<Vec<u8>> = u.frames.iter().map(|f| z(f)).collect();
        let mut p = u.version.to_le_bytes().to_vec();
        for n in [
            frames.len(),
            u.head.len(),
            head.len(),
            u.density.len(),
            density.len(),
        ] {
            p.extend((n as u32).to_le_bytes());
        }
        for f in &frames {
            p.extend((f.len() as u32).to_le_bytes());
        }
        p.extend(head);
        p.extend(density);
        p.extend(frames.concat());
        rec::record(&p)
    }

    fn exit(r: Result<()>) -> Option<u8> {
        r.err()
            .map(|e| e.downcast_ref::<Exit>().expect("an exit status").0)
    }

    /// The result decides, not the compressed bytes: a record of the same result compressed
    /// otherwise is current, a decode gives its result, and writing again leaves it.
    #[test]
    fn a_record_compressed_otherwise_holds_the_same_result_and_stays() {
        let case = Case::new();
        let tables = Tables::Sidecar(&case.sidecar);
        write(&registry(), &case.rec, None, tables, options()).unwrap();
        let (_, nineteen, _) = opened(&case.rec);
        let three = recompressed(&nineteen, 3);
        assert_ne!(three, nineteen);
        with_record(&case.rec, Some(&three));
        let held = fs::read(&case.rec).unwrap();
        assert_eq!(opened(&case.rec).1, three);
        write(&registry(), &case.rec, None, tables, options()).unwrap();
        assert_eq!(fs::read(&case.rec).unwrap(), held, "left as it is");
        assert_eq!(
            exit(check(&registry(), &case.rec, tables, true, options())),
            None
        );
    }

    /// The file at `path` with its header placing its decode record's head as `head` bytes, every
    /// other byte as it was.
    fn with_head(path: &Path, head: u64) {
        use escapement_tickwave_format::header::{Auxiliary, Trailer};
        use escapement_tickwave_format::record::{self as framing, Kind};
        let bytes = fs::read(path).unwrap();
        let f = Footer::parse(&bytes, bytes.len() as u64).unwrap();
        let place = f.header.auxiliary.unwrap().decode.unwrap();
        let at = f.trailer.footer_offset as usize;
        let payload = &bytes[at + PAYLOAD_AT..at + f.trailer.footer_len as usize - CHECK_LEN];
        let (header, index) = footer_of(&bytes);
        let strips = &payload[8 + header.len() + index.len()..];
        let aux =
            Auxiliary::default().with_decode(Some(Place::new(place.offset, place.length, head)));
        let header = auxiliary::with_auxiliary(&header, &aux).unwrap();
        let footer = framing::footer_bytes(&header, &index, strips).unwrap();
        let mut out = bytes[..at].to_vec();
        framing::write(&mut out, Kind::Footer, &[&footer]);
        let trailer = Trailer {
            footer_len: (out.len() - at) as u32,
            ..f.trailer
        };
        out.extend_from_slice(&trailer.to_bytes());
        fs::write(path, out).unwrap();
    }

    /// A header that places the record's head one byte short: `--check` ignores the record, as a
    /// viewer reading that head does, and `--record` writes it again, placed right.
    #[test]
    fn a_record_whose_header_places_another_head_is_ignored_and_written_again() {
        let case = Case::new();
        let tables = Tables::Sidecar(&case.sidecar);
        let check = || exit(check(&registry(), &case.rec, tables, false, options()));
        write(&registry(), &case.rec, None, tables, options()).unwrap();
        let (place, record, _) = opened(&case.rec);
        assert_eq!(check(), None);
        with_head(&case.rec, place.head - 1);
        let (mut file, _, f) = crate::recording::read_footer(&case.rec).unwrap();
        let why = placed(&mut file, &f).unwrap().unwrap().unwrap_err();
        assert_eq!(why, "a head that doesn't end at its density frame's end");
        assert_eq!(check(), Some(STALE_EXIT), "ignored");
        write(&registry(), &case.rec, None, tables, options()).unwrap();
        let (again, written, _) = opened(&case.rec);
        assert_eq!((again, written), (place, record), "placed right");
        assert_eq!(check(), None);
    }

    #[test]
    fn a_decode_record_lying_anywhere_but_just_before_the_bundle_or_footer_is_refused() {
        let case = Case::new();
        let tables = Tables::Sidecar(&case.sidecar);
        write(&registry(), &case.rec, None, tables, options()).unwrap();
        let (_, record, _) = opened(&case.rec);
        // Another auxiliary record after it, before the footer.
        let mut both = record.clone();
        escapement_tickwave_format::record::write_of(&mut both, 200, &[b"later"]);
        with_record(&case.rec, Some(&both));
        let e = write(&registry(), &case.rec, None, tables, options()).unwrap_err();
        assert!(
            format!("{e:#}").contains("not just before the footer"),
            "{e:#}"
        );
    }

    /// Missing, current, and current with another result: what `--check` and `--full` say.
    #[test]
    fn check_says_whether_the_record_is_missing_or_current_and_full_whether_it_is_the_result() {
        let case = Case::new();
        let tables = Tables::Sidecar(&case.sidecar);
        let check = |full| exit(check(&registry(), &case.rec, tables, full, options()));
        assert_eq!(check(false), Some(STALE_EXIT), "no record");
        write(&registry(), &case.rec, None, tables, options()).unwrap();
        assert_eq!((check(false), check(true)), (None, None));
        // A density overview another decode doesn't give, at the same versions.
        let rec = open(&case.rec).unwrap();
        let (mut file, _, footer) = crate::recording::read_footer(&case.rec).unwrap();
        let recipe = recipe_of(&case.rec, &mut file, &footer, tables).unwrap();
        let w = record::write_with(&rec, &recipe, &registry(), options()).unwrap();
        let stamped = |head: &rec::Head, density: &[rec::Density]| {
            let (payload, _) = rec::payload(head, density, &w.chains).unwrap();
            with_record(&case.rec, Some(&rec::record(&payload)));
        };
        let mut density = w.density.clone();
        density[0].rows[0].counts[0].buckets[0].1 += 1;
        stamped(&w.head, &density);
        assert_eq!((check(false), check(true)), (None, Some(DIFFERS_EXIT)));
        // Stamped by another version: a decoder's major, or the host's.
        let mut head = w.head.clone();
        let sessions = head
            .analyses
            .iter()
            .position(|a| a.id == "sessions")
            .unwrap();
        head.analyses[sessions].major += 1;
        stamped(&head, &w.density);
        assert_eq!(check(false), Some(STALE_EXIT), "another major");
        // A later host's, or an earlier one's, as a record written before the spacing changed.
        for host in [w.head.host_version + 1, w.head.host_version - 1] {
            let mut head = w.head.clone();
            head.host_version = host;
            stamped(&head, &w.density);
            assert_eq!(check(false), Some(STALE_EXIT), "host version {host}");
        }
        // Broken, its stamps matching: a summary its schema refuses, a density row of no kind it
        // declares, and a checkpoint whose decoder's state its decoder refuses.
        let mut head = w.head.clone();
        head.analyses[sessions].summaries[0]
            .fields
            .push(rec::Field {
                field: 63,
                value: rec::Value::Flag(true),
                span: None,
                driver: None,
            });
        stamped(&head, &w.density);
        assert_eq!(check(false), Some(DIFFERS_EXIT), "a summary refused");
        let mut density = w.density.clone();
        density[0].rows.last_mut().unwrap().row = 7;
        stamped(&w.head, &density);
        assert_eq!(check(false), Some(DIFFERS_EXIT), "a row refused");
        let mut chains = w.chains.clone();
        let (consumed, _, bytes) = &mut chains[0].checkpoints[1];
        let mut cut = rec::decode_checkpoint(bytes, *consumed).unwrap();
        cut.analyses[0].decoder.truncate(1);
        *bytes = rec::encode_checkpoint(&cut, *consumed).unwrap();
        let with_chains = |head: &rec::Head| {
            let (payload, _) = rec::payload(head, &w.density, &chains).unwrap();
            with_record(&case.rec, Some(&rec::record(&payload)));
        };
        with_chains(&w.head);
        assert_eq!(
            check(false),
            Some(DIFFERS_EXIT),
            "a checkpoint that doesn't restore"
        );
        // Stale wins: a stamp that differs, and that checkpoint broken too.
        let mut head = w.head.clone();
        head.analyses[sessions].major += 1;
        with_chains(&head);
        assert_eq!(check(false), Some(STALE_EXIT), "another major and a break");
        stamped(&w.head, &w.density);
        assert_eq!(check(true), None, "as written");
        with_record(&case.rec, None);
        assert_eq!(check(false), Some(STALE_EXIT), "taken out again");
    }

    /// A record of an earlier version is ignored, so stale: `--check` says so, and `--record`
    /// writes it again.
    #[test]
    fn a_record_of_an_earlier_version_is_stale_and_written_again() {
        let case = Case::new();
        let tables = Tables::Sidecar(&case.sidecar);
        let check = |full| exit(check(&registry(), &case.rec, tables, full, options()));
        write(&registry(), &case.rec, None, tables, options()).unwrap();
        assert_eq!(check(false), None);
        let (_, record, opened) = opened(&case.rec);
        assert_eq!((rec::VERSION, opened.head.host_version), (3, 4));
        let mut before = payload(&record).to_vec();
        before[..2].copy_from_slice(&2u16.to_le_bytes());
        // In the record's place, as long as it: a writer places no record it doesn't read.
        let before = rec::record(&before);
        let mut bytes = fs::read(&case.rec).unwrap();
        let at = find(&bytes, &record);
        bytes[at..at + record.len()].copy_from_slice(&before);
        fs::write(&case.rec, &bytes).unwrap();
        assert_eq!(opened_bytes(&case.rec), before);
        assert_eq!(check(false), Some(STALE_EXIT));
        write(&registry(), &case.rec, None, tables, options()).unwrap();
        assert_eq!(opened_bytes(&case.rec), record, "written again");
        assert_eq!(check(true), None);
    }

    /// Where `part` starts in `bytes`, once.
    fn find(bytes: &[u8], part: &[u8]) -> usize {
        let at: Vec<usize> = (0..=bytes.len() - part.len())
            .filter(|&k| bytes[k..].starts_with(part))
            .collect();
        assert_eq!(at.len(), 1);
        at[0]
    }

    /// The decode record `path` places, its bytes, read without opening it.
    fn opened_bytes(path: &Path) -> Vec<u8> {
        let bytes = fs::read(path).unwrap();
        let f = Footer::parse(&bytes, bytes.len() as u64).unwrap();
        let place = escapement_tickwave_format::auxiliary::decode_place(&f)
            .unwrap()
            .unwrap();
        bytes[place.offset as usize..(place.offset + place.length) as usize].to_vec()
    }

    /// `--check` restores each checkpoint from its own frame: in a record of several, one broken
    /// in the last frame is found.
    #[test]
    fn check_restores_each_checkpoint_from_its_own_frame() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.tickwave");
        swd(&path, &[600, 900, 400]);
        let sidecar = sidecar(&path, TABLES);
        let tables = Tables::Sidecar(&sidecar);
        let mut often = options();
        often.spacing = 1 << 8;
        let rec = open(&path).unwrap();
        let (mut file, _, footer) = crate::recording::read_footer(&path).unwrap();
        let recipe = recipe_of(&path, &mut file, &footer, tables).unwrap();
        let w = record::write_with(&rec, &recipe, &registry(), often).unwrap();
        let (payload, head) = rec::payload(&w.head, &w.density, &w.chains).unwrap();
        assert!(head.frames.len() > 1, "{} frames", head.frames.len());
        let check = || exit(check(&registry(), &path, tables, false, options()));
        with_record(&path, Some(&rec::record(&payload)));
        assert_eq!(check(), None, "every checkpoint restores");
        let last = head.frames.last().unwrap();
        let consumed = last.checkpoints[0].consumed;
        let mut chains = w.chains.clone();
        let c = (chains.iter_mut()).find(|c| c.wire == last.wire).unwrap();
        let (_, _, bytes) = (c.checkpoints.iter_mut())
            .find(|(at, _, _)| *at == consumed)
            .unwrap();
        let mut cut = rec::decode_checkpoint(bytes, consumed).unwrap();
        cut.analyses[0].decoder.truncate(1);
        *bytes = rec::encode_checkpoint(&cut, consumed).unwrap();
        let (payload, _) = rec::payload(&w.head, &w.density, &chains).unwrap();
        with_record(&path, Some(&rec::record(&payload)));
        assert_eq!(
            check(),
            Some(DIFFERS_EXIT),
            "the last frame's first doesn't restore"
        );
    }
}
