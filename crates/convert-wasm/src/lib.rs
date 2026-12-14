//! tickwave's converter for the browser: the CLI's conversion, run in a worker over files the
//! reader picked. JavaScript keeps the files and reads them for it through `tickwaveConvert.read`,
//! a slice at a time, so a Saleae export larger than WASM's memory still converts. It also edits a
//! sidecar's hand-written file for the annotation editor, bundles a sidecar into a recording, and
//! ranks a filtered list's choices as the viewer's do.

use std::path::PathBuf;
use std::sync::Arc;

use escapement_tickwave_format::model::{ChannelData, Recording};
use escapement_tickwave_import::convert::{self, Keep, Pass, Progress, Settings, Step, select};
use escapement_tickwave_import::input::{Input, read_all};
use escapement_tickwave_import::saleae::SampleRate;
use escapement_tickwave_import::{saleae, sigrok, vcd};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

// The worker defines these on `globalThis.tickwaveConvert` before it calls in. Free functions,
// rather than a JS object handed in, keep the readers' iterators `Send`, as the model needs.
#[wasm_bindgen]
extern "C" {
    /// Fills `into` with file `file`'s bytes from `offset`. Throws, ending the run, when the file
    /// cannot be read.
    #[wasm_bindgen(js_namespace = tickwaveConvert)]
    fn read(file: u32, offset: f64, into: &mut [u8]);
    /// A pass starts: `check`, `codes` (with the channel) or `encode`, over `total` items.
    #[wasm_bindgen(js_namespace = tickwaveConvert)]
    fn start(pass: &str, channel: &str, total: f64);
    /// The pass under way has taken `n` more items.
    #[wasm_bindgen(js_namespace = tickwaveConvert)]
    fn step(n: f64);
    /// A panic's message, before the module traps.
    #[wasm_bindgen(js_namespace = tickwaveConvert)]
    fn panicked(message: &str);
    /// The next bytes of the zipped file being unzipped. `chunk` is a view of the module's memory,
    /// valid only during the call.
    #[wasm_bindgen(js_namespace = tickwaveConvert)]
    fn unzipped(chunk: &[u8]);
}

/// A file the worker holds, by its index there.
struct JsFile {
    id: u32,
    size: u64,
}

impl Input for JsFile {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) {
        read(self.id, offset as f64, buf);
    }
}

#[derive(Deserialize)]
struct FileRef {
    id: u32,
    name: String,
    size: f64,
}

impl FileRef {
    fn input(&self) -> Arc<dyn Input> {
        Arc::new(JsFile {
            id: self.id,
            size: self.size as u64,
        })
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Saleae,
    Sigrok,
    Vcd,
}

#[derive(Serialize)]
struct Described {
    channels: Vec<ChannelInfo>,
    skipped: Vec<SkippedInfo>,
    /// A digital file records no sample rate: a Saleae export of version 0.
    #[serde(rename = "rateMissing")]
    rate_missing: bool,
}

#[derive(Serialize)]
struct ChannelInfo {
    /// The source's own name: a Saleae file's stem, a sigrok probe, a VCD scope path.
    name: String,
    analog: bool,
    /// Edges or samples, where the source states them before it is read.
    count: Option<f64>,
    unit: Option<String>,
}

#[derive(Serialize)]
struct SkippedInfo {
    name: String,
    reason: String,
}

fn js(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

fn hook() {
    std::panic::set_hook(Box::new(|info| panicked(&info.to_string())));
}

fn single(files: &[FileRef]) -> Result<&FileRef, JsError> {
    match files {
        [one] => Ok(one),
        _ => Err(JsError::new("a sigrok or VCD source is one file")),
    }
}

fn channels_of(recording: &Recording) -> Vec<ChannelInfo> {
    recording
        .channels
        .iter()
        .map(|c| match &c.data {
            ChannelData::Digital(d) => ChannelInfo {
                name: c.name.clone(),
                analog: false,
                count: d.edges.size_hint().1.map(|n| n as f64),
                unit: None,
            },
            ChannelData::Analog(a) => ChannelInfo {
                name: c.name.clone(),
                analog: true,
                count: Some(a.count as f64),
                unit: Some(a.unit.clone()),
            },
        })
        .collect()
}

fn skipped_of(skipped: Vec<sigrok::Skipped>) -> Vec<SkippedInfo> {
    skipped
        .into_iter()
        .map(|s| SkippedInfo {
            name: s.name,
            reason: s.reason,
        })
        .collect()
}

#[derive(Deserialize)]
struct DescribeRequest {
    kind: Kind,
    files: Vec<FileRef>,
}

/// The channels a source offers. `request` is JSON, `{kind, files}`, where `files` is `[{id, name,
/// size}]`: a Saleae export's `.bin` files, or one sigrok or VCD file. The answer is JSON too,
/// `{channels: [{name, analog, count, unit}], skipped: [{name, reason}]}`. A Saleae file that is
/// not one is listed as skipped.
#[wasm_bindgen]
pub fn describe(request: &str) -> Result<String, JsError> {
    hook();
    let DescribeRequest { kind, files } = serde_json::from_str(request).map_err(js)?;
    let described = match kind {
        Kind::Saleae => {
            let mut channels = Vec::new();
            let mut skipped = Vec::new();
            let mut rate_missing = false;
            for f in &files {
                let Some(stem) = f.name.strip_suffix(".bin") else {
                    continue;
                };
                match saleae::file_info(PathBuf::from(&f.name), f.input()) {
                    Ok(info) => {
                        rate_missing |= info.rate.is_none();
                        channels.push(ChannelInfo {
                            name: stem.to_owned(),
                            analog: info.analog,
                            count: Some(info.count as f64),
                            unit: info.analog.then(|| "V".to_owned()),
                        })
                    }
                    Err(e) => skipped.push(SkippedInfo {
                        name: f.name.clone(),
                        reason: e.to_string(),
                    }),
                }
            }
            channels.sort_by_cached_key(|c| natural(&c.name));
            Described {
                channels,
                skipped,
                rate_missing,
            }
        }
        Kind::Sigrok => {
            let f = single(&files)?;
            let import = sigrok::read_bytes(read_all(&*f.input()), &f.name).map_err(js)?;
            Described {
                channels: channels_of(&import.recording),
                skipped: skipped_of(import.skipped),
                rate_missing: false,
            }
        }
        Kind::Vcd => {
            let f = single(&files)?;
            let bytes = read_all(&*f.input());
            let import = vcd::read_from(&bytes[..], &f.name).map_err(js)?;
            Described {
                channels: channels_of(&import.recording),
                skipped: skipped_of(import.skipped),
                rate_missing: false,
            }
        }
    };
    serde_json::to_string(&described).map_err(js)
}

/// A name's runs of digits as numbers, so `digital_10` sorts after `digital_9`.
fn natural(name: &str) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut digits = String::new();
    for ch in name.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else {
            if !digits.is_empty() {
                out.push((
                    std::mem::take(&mut text),
                    digits.parse().unwrap_or(u64::MAX),
                ));
                digits.clear();
            }
            text.push(ch);
        }
    }
    out.push((text, digits.parse().unwrap_or(0)));
    out
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    kind: Kind,
    files: Vec<FileRef>,
    /// `[source name, name]`, in the order to store them. A Saleae export needs at least one; for
    /// the others, none takes every channel under its own name.
    channels: Vec<(String, String)>,
    title: Option<String>,
    #[serde(default)]
    meta: Vec<(String, String)>,
    level: i32,
    block_kib: u32,
    #[serde(default)]
    units: Vec<(String, String)>,
    /// A Saleae export's sample rate as typed, such as `50M`: none to take the rate its files
    /// record, or to infer it.
    #[serde(default)]
    rate: Option<SampleRate>,
    /// `[name, time]`: channels to move, by the names stored, each by a time in the source's
    /// time. Positive moves the channel later.
    #[serde(default)]
    offsets: Vec<(String, String)>,
    /// `[name, from, to]`: channels to keep only part of, each end a time in the channel's own
    /// source time, before its offset, or null for an open end.
    #[serde(default)]
    keeps: Vec<Keep>,
}

struct Report;

impl Progress for Report {
    fn start(&self, pass: Pass<'_>, total: u64) -> Step {
        match pass {
            Pass::Check => start("check", "", total as f64),
            Pass::Codes(channel) => start("codes", channel, total as f64),
            Pass::Encode => start("encode", "", total as f64),
            // `tickwave verify`'s pass: neither a conversion nor a merge checks what it writes.
            Pass::Verify => start("verify", "", total as f64),
        }
        Arc::new(|n| step(n as f64))
    }
}

/// The recording made, and what the conversion found on the way.
#[wasm_bindgen]
pub struct Converted {
    file: Vec<u8>,
    codes: String,
}

#[wasm_bindgen]
impl Converted {
    /// The recording's bytes, copied out of the module.
    #[wasm_bindgen(getter)]
    pub fn file(&self) -> Vec<u8> {
        self.file.clone()
    }

    /// `[[channel, bits or null]]`: each analog channel's exact codes, where it has some.
    #[wasm_bindgen(getter)]
    pub fn codes(&self) -> String {
        self.codes.clone()
    }
}

#[derive(Deserialize)]
struct UnzipRequest {
    file: FileRef,
    /// The ends of the names the page opens, such as `.tickwave`, in lower case.
    ends: Vec<String>,
}

#[derive(Serialize)]
struct UnzippedFile {
    name: String,
    size: f64,
    /// A stored file's offset in the zip; null for a deflated one, whose bytes came through
    /// `tickwaveConvert.unzipped`.
    start: Option<f64>,
}

/// The files in a zip that the page opens, out of their folders, as JSON: `[{name, size, start}]`.
/// `request` is `{file: {id, name, size}, ends}`. Each deflated file is unzipped in turn, its bytes
/// handed to `tickwaveConvert.unzipped` before the next one starts; a stored file is left in the
/// zip for the page to slice.
#[wasm_bindgen]
pub fn unzip(request: &str) -> Result<String, JsError> {
    use escapement_tickwave_import::zipped::{Data, Limits, Zipped};
    hook();
    let UnzipRequest { file, ends } = serde_json::from_str(request).map_err(js)?;
    let wanted = |name: &str| {
        let name = name.to_ascii_lowercase();
        ends.iter().any(|end| name.ends_with(end.as_str()))
    };
    let mut zipped = Zipped::open(file.input(), &wanted, Limits::default()).map_err(js)?;
    let entries = zipped.entries().to_vec();
    let mut out = Vec::with_capacity(entries.len());
    for e in &entries {
        let start = match e.data {
            Data::Stored { start } => Some(start as f64),
            Data::Deflated => {
                zipped
                    .inflate(e, &mut |chunk| unzipped(chunk))
                    .map_err(js)?;
                None
            }
        };
        out.push(UnzippedFile {
            name: e.name.clone(),
            size: e.size as f64,
            start,
        });
    }
    serde_json::to_string(&out).map_err(js)
}

/// Applies one edit to a sidecar's hand-written TOML `text` and returns the new text. `op` is
/// JSON: `{op: "start", recording, recording_id}` on empty text, `{op: "insert" | "replace",
/// index, fields}`, `{op: "remove", index}`, `{op: "move", from, to}`, or `{op: "decode",
/// recipe}` or `{op: "decode", tables}`, which puts a recipe's `[[decode]]` tables, or tables
/// given as JSON, in place of the file's. Throws with a message
/// when the edit can't be made. Needs nothing from `tickwaveConvert`, so a page can call it from
/// a worker that never converts.
#[wasm_bindgen(js_name = editAnnotations)]
pub fn edit_annotations(text: &str, op: &str) -> Result<String, JsError> {
    escapement_tickwave_format::edit::edit_json(text, op).map_err(js)
}

/// `choices`, a JSON array of strings, ranked against `typed` as the viewer's filtered lists rank
/// theirs (`present::rank`): `{order, matched}`, the places of those that match, best first, and
/// the places of each one's characters that matched. Needs nothing from `tickwaveConvert`.
#[wasm_bindgen]
pub fn rank(typed: &str, choices: &str) -> Result<String, JsError> {
    let choices: Vec<String> = serde_json::from_str(choices).map_err(js)?;
    let ranked = escapement_tickwave_present::rank(typed, &choices);
    let (order, matched): (Vec<usize>, Vec<Vec<u32>>) = ranked.into_iter().unzip();
    serde_json::to_string(&serde_json::json!({"order": order, "matched": matched})).map_err(js)
}

/// Converts a source as `tickwave convert` does, with the same defaults and checks, so the same
/// source and settings give the same bytes. `request` is `{kind, files, channels, title, meta,
/// level, blockKib, units, rate, offsets, keeps}`, as JSON.
#[wasm_bindgen]
pub fn convert(request: &str) -> Result<Converted, JsError> {
    hook();
    let r: Request = serde_json::from_str(request).map_err(js)?;
    let settings = Settings {
        title: r.title.filter(|t| !t.is_empty()),
        meta: r.meta.into_iter().collect(),
        level: r.level,
        block_kib: r.block_kib,
        units: r.units,
        offsets: r.offsets,
        keeps: r.keeps,
    };
    let mut out = std::io::Cursor::new(Vec::new());
    let converted = match r.kind {
        Kind::Saleae => {
            let files = r
                .files
                .iter()
                .map(|f| (PathBuf::from(&f.name), f.input()))
                .collect();
            let headers = saleae::Headers::read(files, &r.channels, r.rate).map_err(js)?;
            let export = convert::check_saleae(headers, &Report).map_err(js)?;
            convert::convert(&|| Ok(export.recording()), &settings, &Report, &mut out)
        }
        Kind::Sigrok => {
            let f = single(&r.files)?;
            let bytes: Arc<[u8]> = read_all(&*f.input()).into();
            let open = || {
                select(
                    sigrok::read_bytes(Arc::clone(&bytes), &f.name)?.recording,
                    &r.channels,
                )
            };
            convert::convert(&open, &settings, &Report, &mut out)
        }
        Kind::Vcd => {
            let f = single(&r.files)?;
            let bytes = read_all(&*f.input());
            let open = || select(vcd::read_from(&bytes[..], &f.name)?.recording, &r.channels);
            convert::convert(&open, &settings, &Report, &mut out)
        }
    }
    .map_err(js)?;
    Ok(Converted {
        codes: serde_json::to_string(&converted.codes).map_err(js)?,
        file: out.into_inner(),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MergeInput {
    file: FileRef,
    /// The file's name without its extension: it names a clashing channel or generator apart.
    stem: String,
    /// A time at the merged rate, positive later, or two marks `x@y,x@y` in seconds.
    #[serde(default)]
    align: Option<String>,
    /// The input's clock against the axis: `a/b` or `±N ppm`.
    #[serde(default)]
    stretch: Option<String>,
    /// `[name, new name or null]`, in the order to store them; none takes every channel.
    #[serde(default)]
    channels: Vec<(String, Option<String>)>,
    /// The sidecar beside the file, name to text, for a recording that bundles none.
    #[serde(default)]
    annotations: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MergeRequest {
    inputs: Vec<MergeInput>,
    #[serde(default)]
    offsets: Vec<(String, String)>,
    #[serde(default)]
    keeps: Vec<Keep>,
    #[serde(default)]
    units: Vec<(String, String)>,
    title: Option<String>,
    #[serde(default)]
    meta: Vec<(String, String)>,
    level: i32,
    block_kib: u32,
    /// The merged file's name without its extension, which names the generator files it bundles.
    #[serde(default)]
    stem: Option<String>,
}

/// The merged recording, and what the merge did that its settings didn't say.
#[wasm_bindgen]
pub struct MergedFile {
    file: Vec<u8>,
    report: String,
}

#[wasm_bindgen]
impl MergedFile {
    /// The recording's bytes, copied out of the module.
    #[wasm_bindgen(getter)]
    pub fn file(&self) -> Vec<u8> {
        self.file.clone()
    }

    /// The merge's report, as a JSON array of strings: derived channels and annotations left out,
    /// and generators renamed.
    #[wasm_bindgen(getter)]
    pub fn report(&self) -> String {
        self.report.clone()
    }
}

/// Merges .tickwave recordings as `tickwave merge` does, with the same defaults and checks. It
/// decodes only the channels the merge takes.
/// `request` is `{inputs: [{file, stem, align, stretch, channels, annotations}], offsets, keeps, units,
/// title, meta, level, blockKib, stem}`, as JSON.
#[wasm_bindgen]
pub fn merge(request: &str) -> Result<MergedFile, JsError> {
    use escapement_tickwave_import::merge::{self, Input, InputSettings, Settings};
    hook();
    let r: MergeRequest = serde_json::from_str(request).map_err(js)?;
    let settings = Settings {
        inputs: r
            .inputs
            .iter()
            .map(|i| InputSettings {
                align: i.align.clone().filter(|a| !a.is_empty()),
                stretch: i.stretch.clone().filter(|s| !s.is_empty()),
                channels: i.channels.clone(),
                anchor: None,
            })
            .collect(),
        offsets: r.offsets,
        keeps: r.keeps,
        units: r.units,
        title: r.title.filter(|t| !t.is_empty()),
        meta: r.meta.into_iter().collect(),
        level: r.level,
        block_kib: r.block_kib,
        stem: r.stem.unwrap_or_else(|| "merged".into()),
        overlay: false,
    };
    let open = || -> Result<Vec<Input>, merge::Error> {
        r.inputs
            .iter()
            .map(|i| {
                let mut input = Input::read(i.file.input(), i.stem.clone())?;
                if input.bundled.is_none() {
                    input.bundled = i.annotations.clone();
                }
                Ok(input)
            })
            .collect()
    };
    let mut out = std::io::Cursor::new(Vec::new());
    let merged = merge::merge(&open, &settings, &Report, &mut out).map_err(js)?;
    let report: Vec<String> = merged.notes.iter().map(|n| n.to_string()).collect();
    Ok(MergedFile {
        report: serde_json::to_string(&report).map_err(js)?,
        file: out.into_inner(),
    })
}

#[derive(Deserialize)]
struct BundleRequest {
    file: FileRef,
    /// The sidecar's files by name: its hand-written `.toml` file, and files it may include.
    files: std::collections::BTreeMap<String, String>,
}

/// A recording with its sidecar's files in it: the recording's first `keep` bytes, then `tail`.
#[wasm_bindgen]
pub struct Bundled {
    keep: f64,
    tail: Vec<u8>,
}

#[wasm_bindgen]
impl Bundled {
    /// The recording's bytes the copy starts with: none where `tail` is the whole copy.
    #[wasm_bindgen(getter)]
    pub fn keep(&self) -> f64 {
        self.keep
    }

    /// The copy's bytes after them, copied out of the module.
    #[wasm_bindgen(getter)]
    pub fn tail(&self) -> Vec<u8> {
        self.tail.clone()
    }
}

/// Of a sidecar's `files`, by name, those a bundle holds: its hand-written file, its one TOML file,
/// and those it includes. Refused where they hold no TOML file or more than one, as `tickwave`
/// refuses a bundled sidecar that holds more than one.
fn bundled_files(
    mut files: std::collections::BTreeMap<String, String>,
) -> Result<std::collections::BTreeMap<String, String>, String> {
    use escapement_tickwave_format::annotations::{hand_written, include_order};
    let hand = hand_written(files.keys().map(String::as_str))
        .map_err(|n| format!("the sidecar holds {n} TOML files, not one hand-written one"))?
        .to_owned();
    let included = include_order(&files[&hand]).unwrap_or_default();
    files.retain(|name, _| *name == hand || included.contains(name));
    Ok(files)
}

/// Bundles a sidecar into a recording as `tickwave bundle` does, at the converter's level: a
/// bundle the recording held is replaced. `request` is `{file: {id, name, size}, files: {name:
/// text}}`, as JSON; of the files, the hand-written one and those it includes go in, as the CLI
/// reads only those. Where the recording's annotation parts lie among its data, as a recorder
/// writes them, the copy is written again whole; else it keeps the recording's bytes up to its old
/// tail.
#[wasm_bindgen]
pub fn bundle(request: &str) -> Result<Bundled, JsError> {
    use escapement_tickwave_format::bundle::{Tail, bundled_tail};
    use escapement_tickwave_format::decode::{DecodeError, FIRST_READ, Footer};
    use escapement_tickwave_format::recut::Recutter;
    use escapement_tickwave_format::writer::WriteOptions;
    hook();
    let BundleRequest { file, files } = serde_json::from_str(request).map_err(js)?;
    let files = bundled_files(files).map_err(|e| JsError::new(&e))?;
    let input = file.input();
    let len = input.size();
    let fetch = |at: u64, n: u32| -> Result<Vec<u8>, DecodeError> {
        if at.checked_add(u64::from(n)).is_none_or(|end| end > len) {
            return Err(DecodeError::Corrupt(format!(
                "bytes {at} to {at} + {n} past the recording's end"
            )));
        }
        let mut out = vec![0; n as usize];
        input.read_at(at, &mut out);
        Ok(out)
    };
    let mut from = len.saturating_sub(FIRST_READ as u64);
    let footer = loop {
        let tail = fetch(from, (len - from) as u32).map_err(js)?;
        match Footer::parse(&tail, len) {
            Ok(footer) => break footer,
            Err(DecodeError::NeedFrom(at)) if at < from => from = at,
            Err(e) => return Err(js(e)),
        }
    };
    let record = fetch(footer.trailer.footer_offset, footer.trailer.footer_len).map_err(js)?;
    let level = Settings::default().level;
    match bundled_tail(&record, &footer, files, level, fetch).map_err(js)? {
        Tail::Append { keep, tail } => {
            // As `tickwave bundle` checks its copy: the same recording, by its content id.
            let total = keep + tail.len() as u64;
            let copy = |at: u64| -> Result<Vec<u8>, DecodeError> {
                let mut out = if at < keep {
                    fetch(at, (keep - at) as u32)?
                } else {
                    vec![]
                };
                out.extend_from_slice(&tail[(at.max(keep) - keep) as usize..]);
                Ok(out)
            };
            let mut from = total.saturating_sub(FIRST_READ as u64);
            let check = loop {
                match Footer::parse(&copy(from).map_err(js)?, total) {
                    Ok(footer) => break footer,
                    Err(DecodeError::NeedFrom(at)) if at < from => from = at,
                    Err(e) => return Err(js(e)),
                }
            };
            if check.header.content_id != footer.header.content_id {
                return Err(JsError::new("bundling changed the content id"));
            }
            Ok(Bundled {
                keep: keep as f64,
                tail,
            })
        }
        Tail::Recut(files) => {
            let mut recutter = Recutter::new(WriteOptions::default().with_level(level));
            recutter.sidecar(files);
            let mut out = Vec::new();
            let mut chunk = vec![0; 1 << 20];
            let mut at = 0;
            while at < len {
                let n = (len - at).min(chunk.len() as u64) as usize;
                input.read_at(at, &mut chunk[..n]);
                recutter.feed(&chunk[..n]).map_err(js)?;
                out.extend_from_slice(recutter.output());
                let written = recutter.output().len();
                recutter.consume(written);
                at += n as u64;
            }
            out.extend_from_slice(&recutter.finish().map_err(js)?.tail);
            Ok(Bundled {
                keep: 0.0,
                tail: out,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bundle holds the sidecar's one TOML file and those it includes; a sidecar of no TOML file,
    /// or two, as a recipe beside it would make, is refused rather than bundled by which name
    /// sorts first.
    #[test]
    fn a_sidecar_bundles_its_one_toml_file_and_what_it_includes() {
        let files = |names: &[&str]| -> std::collections::BTreeMap<String, String> {
            let hand = "include = [\"g.jsonl\"]\n";
            (names.iter())
                .map(|&n| {
                    (
                        n.to_owned(),
                        if n == "r.annotations.toml" { hand } else { "" },
                    )
                })
                .map(|(n, t)| (n, t.to_owned()))
                .collect()
        };
        let kept = bundled_files(files(&["r.annotations.toml", "g.jsonl", "other.jsonl"]));
        let names: Vec<String> = kept.unwrap().into_keys().collect();
        assert_eq!(names, ["g.jsonl", "r.annotations.toml"]);
        assert_eq!(
            bundled_files(files(&["a.recipe.toml", "r.annotations.toml", "g.jsonl"])),
            Err("the sidecar holds 2 TOML files, not one hand-written one".into())
        );
        assert_eq!(
            bundled_files(files(&["g.jsonl"])),
            Err("the sidecar holds 0 TOML files, not one hand-written one".into())
        );
    }
}
