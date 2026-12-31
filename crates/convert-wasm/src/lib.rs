//! tickwave's converter for the browser: the CLI's conversion, run in a worker over files the
//! reader picked. JavaScript keeps the files and reads them for it through `tickwaveConvert.read`,
//! a slice at a time, so a Saleae export larger than WASM's memory still converts. It also writes a
//! recording in another tool's format, finishes one cut off, edits a sidecar's hand-written file for
//! the Open page, keeps the persistence views a reader sets up there, and bundles a sidecar into a
//! recording.

use std::path::PathBuf;
use std::sync::Arc;

use escapement_tickwave_format::decode::{DecodeError, Footer};
use escapement_tickwave_import::capture::Capture;
use escapement_tickwave_import::convert::{Keep, Pass, Progress, Settings, Step};
use escapement_tickwave_import::derive::{self, Derive, Offered};
use escapement_tickwave_import::input::Input;
use escapement_tickwave_import::merge;
use escapement_tickwave_import::saleae::SampleRate;
use escapement_tickwave_words::{Language, tr};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

mod copy;
mod persistences;
use copy::{Copy, Own};

// The worker defines these on `globalThis.tickwaveConvert` before it calls in. Free functions,
// rather than a JS object handed in, keep the readers' iterators `Send`, as the model needs.
#[wasm_bindgen]
extern "C" {
    /// Fills `into` with file `file`'s bytes from `offset`. Throws, ending the run, when the file
    /// cannot be read.
    #[wasm_bindgen(js_namespace = tickwaveConvert)]
    fn read(file: u32, offset: f64, into: &mut [u8]);
    /// A pass starts: `check`, `codes` (with the channel), `encode` or `read` (with the file's name),
    /// over `total` items.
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
    /// The next bytes of the file being exported, a view as `unzipped`'s is.
    #[wasm_bindgen(js_namespace = tickwaveConvert)]
    fn exported(chunk: &[u8]);
    /// How much of an export is done, of how much. Both start again as its next pass does.
    #[wasm_bindgen(js_namespace = tickwaveConvert)]
    fn exporting(done: f64, total: f64);
}

/// Has the module say its texts in the language whose file is `json`.
#[wasm_bindgen]
pub fn speak(json: &str) -> Result<(), JsError> {
    let language = Language::read(json).map_err(|why| JsError::new(&why))?;
    escapement_tickwave_words::speak(Some(language));
    Ok(())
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
    Csv,
}

#[derive(Serialize)]
struct Described {
    channels: Vec<ChannelInfo>,
    skipped: Vec<SkippedInfo>,
    /// What else to say of its files, each a clause.
    notes: Vec<String>,
    /// A digital file records no sample rate: a Saleae export of version 0.
    #[serde(rename = "rateMissing")]
    rate_missing: bool,
}

#[derive(Serialize)]
struct ChannelInfo {
    /// The source's own name: a Saleae file's stem, a sigrok probe, a VCD scope path, a CSV column's
    /// header.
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

/// The capture `files` hold: a Saleae export's files, or the one sigrok, VCD or CSV file.
fn capture(kind: Kind, files: &[FileRef]) -> Result<Capture, JsError> {
    let single = || match files {
        [one] => Ok((one.name.clone(), one.input())),
        _ => Err(JsError::new("a sigrok, VCD or CSV source is one file")),
    };
    Ok(match kind {
        Kind::Saleae => Capture::Saleae(
            (files.iter())
                .map(|f| (PathBuf::from(&f.name), f.input()))
                .collect(),
        ),
        Kind::Sigrok => {
            let (name, input) = single()?;
            Capture::Sigrok { name, input }
        }
        Kind::Vcd => {
            let (name, input) = single()?;
            Capture::Vcd { name, input }
        }
        Kind::Csv => {
            let (name, input) = single()?;
            Capture::Csv { name, input }
        }
    })
}

#[derive(Deserialize)]
struct DescribeRequest {
    kind: Kind,
    files: Vec<FileRef>,
}

/// The channels a source offers. `request` is JSON, `{kind, files}`, where `files` is `[{id, name,
/// size}]`: a Saleae export's `.bin` files, or one sigrok, VCD or CSV file. The answer is JSON too,
/// `{channels: [{name, analog, count, unit}], skipped: [{name, reason}], notes: [string],
/// rateMissing}`. A Saleae file that is not one is listed as skipped.
#[wasm_bindgen]
pub fn describe(request: &str) -> Result<String, JsError> {
    hook();
    let DescribeRequest { kind, files } = serde_json::from_str(request).map_err(js)?;
    let d = capture(kind, &files)?.describe().map_err(js)?;
    let described = Described {
        channels: (d.channels.into_iter())
            .map(|c| ChannelInfo {
                name: c.name,
                analog: c.analog,
                count: c.count.map(|n| n as f64),
                unit: c.unit,
            })
            .collect(),
        skipped: (d.skipped.into_iter())
            .map(|s| SkippedInfo {
                name: s.name,
                reason: s.reason,
            })
            .collect(),
        notes: d.notes.iter().map(ToString::to_string).collect(),
        rate_missing: d.rate_missing,
    };
    serde_json::to_string(&described).map_err(js)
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
    /// record, or to infer it. Read after the request, so a rate that isn't one is refused in the
    /// words the native viewer uses.
    #[serde(default)]
    rate: Option<String>,
    /// `[name, time]`: channels to move, by the names stored, each by a time in the source's
    /// time. Positive moves the channel later.
    #[serde(default)]
    offsets: Vec<(String, String)>,
    /// `[name, from, to]`: channels to keep only part of, each end a time in the channel's own
    /// source time, before its offset, or null for an open end.
    #[serde(default)]
    keeps: Vec<Keep>,
    /// The `begin_s` of the conversion on whose axis the keeps' times count, where that isn't this
    /// one.
    #[serde(default)]
    keeps_begin_s: Option<f64>,
    /// Channels to add, each `{name, rule: "sensor", from, output, reading, zero}`, or `{name,
    /// rule: "power" | "difference", from: [name, name]}`.
    #[serde(default)]
    derived: Vec<Derive>,
}

#[derive(Deserialize)]
struct DeriveRequest {
    /// `[name, unit]`, the unit null for a digital channel.
    channels: Vec<(String, Option<String>)>,
    derived: Vec<Derive>,
}

/// The unit of each channel `derived` asks for over `channels`, as a JSON array of strings; throws
/// why where one can't be worked out. `request` is `{channels, derived}`, `derived` as `convert`
/// takes it.
#[wasm_bindgen]
pub fn derive(request: &str) -> Result<String, JsError> {
    hook();
    let DeriveRequest { channels, derived } = serde_json::from_str(request).map_err(js)?;
    let channels: Vec<Offered<'_>> = (channels.iter())
        .map(|(name, unit)| (name.as_str(), unit.as_deref()))
        .collect();
    let derived = derive::resolve(&channels, &[], &derived).map_err(js)?;
    let units: Vec<&str> = derived.iter().map(|d| d.unit.as_str()).collect();
    serde_json::to_string(&units).map_err(js)
}

struct Report;

impl Progress for Report {
    fn start(&self, pass: Pass<'_>, total: u64) -> Step {
        match pass {
            Pass::Check => start("check", "", total as f64),
            Pass::Codes(channel) => start("codes", channel, total as f64),
            Pass::Encode => start("encode", "", total as f64),
            Pass::Bundle => start("bundle", "", total as f64),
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
/// index, fields}`, `{op: "change", index, fields, remove}`, which leaves every field it doesn't
/// name as it is, `{op: "remove", index}`, `{op: "move", from, to}`, or `{op: "decode",
/// recipe}` or `{op: "decode", tables}`, which puts a recipe's `[[decode]]` tables, or tables
/// given as JSON, in place of the file's, or `{op: "view", channels, start, end, expected,
/// expected_kinds, hidden_decoders}`, which stores how the recording opens, which errors are
/// expected and which decoders are hidden, `{op: "persistence", tables}`, which does the same with
/// `[[persistence]]` tables, or `{op: "include", file}`, which adds a generator's file. Throws with a message when the edit can't be made.
/// Needs nothing from `tickwaveConvert`, so a page can call it from a worker that never converts.
#[wasm_bindgen(js_name = editAnnotations)]
pub fn edit_annotations(text: &str, op: &str) -> Result<String, JsError> {
    escapement_tickwave_format::edit::edit_json(text, op).map_err(js)
}

/// Converts a source as `tickwave convert` does, with the same defaults and checks, so the same
/// source and settings give the same bytes. `request` is `{kind, files, channels, title, meta,
/// level, blockKib, units, rate, offsets, keeps, keepsBeginS}`, as JSON.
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
        keep_all: Default::default(),
        keeps_begin_s: r.keeps_begin_s,
        derived: r.derived,
    };
    let rate = (r.rate.as_deref())
        .map(str::parse::<SampleRate>)
        .transpose()
        .map_err(|why| JsError::new(&why))?;
    let mut out = std::io::Cursor::new(Vec::new());
    let converted = capture(r.kind, &r.files)?
        .convert(&r.channels, rate, &settings, &Report, &mut out)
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
    /// `[name, new name or null]`: the derived channels that don't come along under their own names,
    /// null for one left out.
    #[serde(default)]
    derived: Vec<(String, Option<String>)>,
    /// The sidecar beside the file, name to text, which comes before one that the recording bundles.
    #[serde(default)]
    annotations: Option<std::collections::BTreeMap<String, String>>,
}

impl MergeInput {
    fn read(&self) -> Result<merge::Input, merge::Error> {
        let mut input = merge::Input::read(self.file.input(), self.stem.clone())?;
        input.beside = self.annotations.clone();
        Ok(input)
    }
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

impl MergeRequest {
    /// Its inputs, and the rest.
    fn settings(self) -> (Vec<MergeInput>, merge::Settings) {
        let of = |i: &MergeInput| merge::InputSettings {
            align: i.align.clone().filter(|a| !a.is_empty()),
            stretch: i.stretch.clone().filter(|s| !s.is_empty()),
            channels: i.channels.clone(),
            derived: i.derived.clone(),
            anchor: None,
        };
        let settings = merge::Settings {
            inputs: self.inputs.iter().map(of).collect(),
            offsets: self.offsets,
            keeps: self.keeps,
            keep_all: Default::default(),
            units: self.units,
            title: self.title.filter(|t| !t.is_empty()),
            meta: self.meta.into_iter().collect(),
            level: self.level,
            block_kib: self.block_kib,
            stem: self.stem.unwrap_or_else(|| "merged".into()),
            overlay: false,
            preview: false,
        };
        (self.inputs, settings)
    }
}

/// A merged, trimmed or repaired recording, and what was done that wasn't asked, in words.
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

    /// The report, as JSON. A merge's is an array of strings: what came along of its inputs, then what
    /// was left out or renamed.
    #[wasm_bindgen(getter)]
    pub fn report(&self) -> String {
        self.report.clone()
    }
}

/// Merges .tickwave recordings as `tickwave merge` does, with the same defaults and checks. It
/// decodes only the channels the merge takes.
/// `request` is `{inputs: [{file, stem, align, stretch, channels, derived, annotations}], offsets, keeps,
/// units, title, meta, level, blockKib, stem}`, as JSON, and `names` what the page calls each input.
#[wasm_bindgen]
pub fn merge(request: &str, names: &str) -> Result<MergedFile, JsError> {
    hook();
    let r: MergeRequest = serde_json::from_str(request).map_err(js)?;
    let names: Vec<String> = serde_json::from_str(names).map_err(js)?;
    let (inputs, settings) = r.settings();
    let open = || inputs.iter().map(MergeInput::read).collect();
    // It comes to about what its inputs are. Grown as it is written, it would move to twice its size
    // each time, in a memory that never shrinks. Without that much room it may still get there.
    let mut out = Vec::new();
    _ = out.try_reserve_exact(inputs.iter().map(|i| i.file.size as usize).sum());
    let mut out = std::io::Cursor::new(out);
    let merged = merge::merge(&open, &settings, &Report, &mut out).map_err(js)?;
    let report = merge::came_along(&merged.notes, &names);
    Ok(MergedFile {
        report: serde_json::to_string(&report).map_err(js)?,
        file: out.into_inner(),
    })
}

#[derive(Serialize)]
struct AlongsideReport {
    /// What comes along, in words; empty for nothing.
    says: String,
    /// By input, the ids of its notes on no channel.
    loose: Vec<Vec<String>>,
}

/// The notes that merging the inputs of `request`, which `merge` takes, brings along, in a recording of
/// the merge's channels with nothing in them (`merge::alongside`). `names` is what the page calls each
/// input, as JSON, and the report is `{says, loose}`.
#[wasm_bindgen]
pub fn alongside(request: &str, names: &str) -> Result<MergedFile, JsError> {
    hook();
    let r: MergeRequest = serde_json::from_str(request).map_err(js)?;
    let names: Vec<String> = serde_json::from_str(names).map_err(js)?;
    let (inputs, settings) = r.settings();
    let inputs: Result<Vec<_>, _> = inputs.iter().map(MergeInput::read).collect();
    let mut out = std::io::Cursor::new(Vec::new());
    let merged =
        merge::alongside(&inputs.map_err(js)?, &settings, &Report, &mut out).map_err(js)?;
    let report = AlongsideReport {
        says: merge::coming_along(&merged.notes, &names, [true; 3]),
        loose: merged.loose,
    };
    Ok(MergedFile {
        report: serde_json::to_string(&report).map_err(js)?,
        file: out.into_inner(),
    })
}

#[derive(Deserialize)]
struct TrimRequest {
    file: FileRef,
    /// The recording's file name without its extension.
    stem: String,
    from: i64,
    to: i64,
    /// The new recording's file name.
    name: String,
    /// The sidecar shown with the recording, name to text, in the place of the one it bundles.
    #[serde(default)]
    annotations: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Serialize)]
struct TrimReport {
    /// Annotations in the stretch, and outside it.
    kept: usize,
    outside: usize,
    notes: Vec<String>,
}

/// Writes a stretch of a recording as a recording of its own, as `tickwave trim` does. `request` is
/// `{file, stem, from, to, name, annotations}`, as JSON, the ends in ticks; the report is `{kept,
/// outside, notes}`.
#[wasm_bindgen]
pub fn trim(request: &str) -> Result<MergedFile, JsError> {
    use escapement_tickwave_import::merge::{Input, trim};
    hook();
    let r: TrimRequest = serde_json::from_str(request).map_err(js)?;
    let open = || {
        let mut input = Input::read(r.file.input(), r.stem.clone())?;
        if r.annotations.is_some() {
            input.bundled = r.annotations.clone();
        }
        Ok(input)
    };
    let mut out = std::io::Cursor::new(Vec::new());
    let trimmed = trim::trim(&open, r.from..r.to, &r.name, &Report, &mut out).map_err(js)?;
    let report = TrimReport {
        kept: trimmed.kept,
        outside: trimmed.outside,
        notes: trimmed.notes.iter().map(|n| n.to_string()).collect(),
    };
    Ok(MergedFile {
        report: serde_json::to_string(&report).map_err(js)?,
        file: out.into_inner(),
    })
}

#[derive(Deserialize)]
struct WorkedRequest {
    file: FileRef,
    /// The new recording's file name.
    name: String,
    /// The sidecar shown with the recording, name to text, in the place of the one it bundles.
    #[serde(default)]
    annotations: Option<std::collections::BTreeMap<String, String>>,
    add: Vec<Derive>,
    remove: Vec<String>,
    alone: bool,
}

/// Writes a recording again with channels worked out from its own added, or some of those taken out
/// (`merge::worked`). `request` is `{file, name, annotations, add, remove, alone}`, as JSON, `add` as
/// `convert` takes `derived`.
#[wasm_bindgen]
pub fn worked(request: &str) -> Result<Vec<u8>, JsError> {
    use escapement_tickwave_import::merge::Input;
    use escapement_tickwave_import::merge::worked::{Change, worked};
    hook();
    let r: WorkedRequest = serde_json::from_str(request).map_err(js)?;
    let mut input = Input::read(r.file.input(), r.file.name.clone()).map_err(js)?;
    if r.annotations.is_some() {
        input.bundled = r.annotations;
    }
    // It comes to about what the recording is, as a merge does.
    let mut out = Vec::new();
    if !r.alone {
        _ = out.try_reserve_exact(r.file.size as usize);
    }
    let change = Change {
        add: r.add,
        remove: r.remove,
        alone: r.alone,
    };
    let mut out = std::io::Cursor::new(out);
    worked(input, &change, &r.name, &Report, &mut out).map_err(js)?;
    Ok(out.into_inner())
}

#[derive(Deserialize)]
struct RepairRequest {
    file: FileRef,
    /// The copy's file name without its extension.
    stem: String,
    level: i32,
}

#[derive(Serialize)]
struct RepairReport {
    /// How many of the file's bytes the copy starts with: none for one written again.
    keep: u64,
    /// What the copy lacks or carries, a line each.
    said: Vec<String>,
}

/// Finishes a recording cut off before its end, as `tickwave repair` does. `request` is `{file,
/// stem, level}`, as JSON, and the report is `{keep, said}`: the copy is the file's first `keep`
/// bytes, then those given here. An error says why it can't be repaired, and not that it can't.
#[wasm_bindgen]
pub fn repair(request: &str) -> Result<MergedFile, JsError> {
    use escapement_tickwave_format::writer::WriteOptions;
    use escapement_tickwave_import::input::in_order;
    use escapement_tickwave_import::repair::{Copied, Error, mend};
    hook();
    let r: RepairRequest = serde_json::from_str(request).map_err(js)?;
    let input = r.file.input();
    let mut read = 0;
    let mut progress = |n: u64| {
        // A re-cut reads the file again.
        if n <= read || read == 0 {
            start("read", &r.file.name, r.file.size);
            read = 0;
        }
        step((n - read) as f64);
        read = n;
        std::ops::ControlFlow::Continue(())
    };
    let options = WriteOptions::default().with_level(r.level);
    let memory = || Ok(std::io::Cursor::new(Vec::new()));
    let file = &mut in_order(&*input);
    let mended = mend(file, &r.stem, options, memory, &mut progress).map_err(|e| match e {
        Error::Repair(e) => js(e),
        // Its words follow the file's name.
        e @ (Error::Shaped | Error::Damaged { .. }) => js(format!("it {e}")),
        e => js(e),
    })?;
    let (keep, file) = match mended.copy {
        Copied::Kept { keep, tail } => (keep, tail),
        Copied::Recut { out, .. } => (0, out.into_inner()),
    };
    let report = RepairReport {
        keep,
        said: mended.rewritten.lines().map(|(_, line)| line).collect(),
    };
    Ok(MergedFile {
        report: serde_json::to_string(&report).map_err(js)?,
        file,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Vcd,
    Sr,
}

#[derive(Deserialize)]
struct ExportRequest {
    file: FileRef,
    format: Format,
    /// In the order to write them; none takes every one.
    channels: Vec<String>,
    /// In ticks; null for the whole recording.
    window: Option<(i64, i64)>,
    /// A session file's, as typed; null for the lowest that keeps every edge.
    rate: Option<String>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Exported {
    /// What isn't in the file, a line each.
    Whole { missing: Vec<String> },
    /// Nothing was written, as `why` says; `rate` would do.
    TooLarge { why: String, rate: String },
}

/// Hands an export's file to the worker, which keeps it out of the module's memory.
struct ToWorker;

impl std::io::Write for ToWorker {
    fn write(&mut self, chunk: &[u8]) -> std::io::Result<usize> {
        exported(chunk);
        Ok(chunk.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Writes a recording as `tickwave export` does, the file handed to `tickwaveConvert.exported` a
/// piece at a time. `request` is `{file, format: "vcd" | "sr", channels, window, rate}`, as JSON,
/// and so is the answer: `{missing}`, or `{why, rate}` where a session file at the exact rate is too
/// large. Throws with a message on any other refusal.
#[wasm_bindgen(js_name = exportAs)]
pub fn export_as(request: &str) -> Result<String, JsError> {
    use escapement_tickwave_import::export_sr;
    use escapement_tickwave_import::export_vcd::{self, Wrote};
    hook();
    let r: ExportRequest = serde_json::from_str(request).map_err(js)?;
    let rate = (r.rate.as_deref())
        .map(str::parse::<SampleRate>)
        .transpose()
        .map_err(|why| JsError::new(&why))?;
    let (input, window) = (r.file.input(), r.window.map(|(start, end)| start..end));
    let out = std::io::BufWriter::with_capacity(1 << 20, ToWorker);
    let mut progress = |done: i64, total: i64| {
        exporting(done as f64, total as f64);
        std::ops::ControlFlow::Continue(())
    };
    let wrote = match r.format {
        Format::Vcd => {
            export_vcd::write(&*input, &r.channels, window, out, &mut progress).map(Wrote::from)
        }
        Format::Sr => export_sr::write(&*input, &r.channels, window, rate, out, &mut progress)
            .map(Wrote::from),
    };
    let answer = match wrote {
        Ok(wrote) => Exported::Whole {
            missing: wrote.missing(),
        },
        Err(e) => match e.too_large(tr!("sample rate")).filter(|_| rate.is_none()) {
            Some((why, rate)) => Exported::TooLarge { why, rate },
            None => return Err(js(e)),
        },
    };
    serde_json::to_string(&answer).map_err(js)
}

#[derive(Deserialize)]
struct BundleRequest {
    file: FileRef,
    /// The sidecar's files by name: its hand-written `.toml` file, and files it may include.
    files: std::collections::BTreeMap<String, String>,
    /// The generators' notes to leave out, each by its id, `<source>/<id>`.
    #[serde(default)]
    without: std::collections::BTreeSet<String>,
    /// Whether the copy is to hold what the sidecar's decoders find.
    #[serde(default)]
    decoded: bool,
}

/// A recording with its sidecar's files in it: the recording's first `keep` bytes, then `tail`.
#[wasm_bindgen]
pub struct Bundled {
    keep: f64,
    tail: Vec<u8>,
    record: Option<Vec<u8>>,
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

    /// The decode record in it, where it was asked to hold one and there is something to decode.
    #[wasm_bindgen(getter)]
    pub fn record(&self) -> Option<Vec<u8>> {
        self.record.clone()
    }
}

/// Of a sidecar's `files`, by name, those a bundle holds: its hand-written file, its one TOML file,
/// and those it includes. One it includes that isn't among them comes from `held`, the files the
/// recording holds already. Refused where they hold no TOML file or more than one, as `tickwave`
/// refuses a bundled sidecar that holds more than one.
fn bundled_files(
    mut files: std::collections::BTreeMap<String, String>,
    held: impl FnOnce() -> Result<std::collections::BTreeMap<String, String>, String>,
) -> Result<std::collections::BTreeMap<String, String>, String> {
    use escapement_tickwave_format::annotations::{hand_written, include_order};
    let hand = hand_written(files.keys().map(String::as_str))
        .map_err(|n| format!("the sidecar holds {n} TOML files, not one hand-written one"))?
        .to_owned();
    let included = include_order(&files[&hand]).unwrap_or_default();
    files.retain(|name, _| *name == hand || included.contains(name));
    if included.iter().any(|name| !files.contains_key(name)) {
        let mut held = held()?;
        held.retain(|name, _| *name != hand && included.contains(name));
        held.append(&mut files);
        files = held;
    }
    Ok(files)
}

/// Takes the notes with the ids `gone` out of a sidecar's generators' `files`. A file whose notes all
/// go keeps its first line, as the hand-written file still includes it. Refused where the sidecar of
/// the recording with `header` doesn't check without them.
fn leave_out(
    files: &mut std::collections::BTreeMap<String, String>,
    gone: &std::collections::BTreeSet<String>,
    header: &escapement_tickwave_format::header::Header,
) -> Result<(), String> {
    use escapement_tickwave_format::annotations::{
        Included, generator_source, hand_written, include_order, line_id, resolve,
    };
    if gone.is_empty() {
        return Ok(());
    }
    for text in files.values_mut() {
        let Some(source) = generator_source(text) else {
            continue;
        };
        let stays =
            |line: &&str| !line_id(line).is_some_and(|id| gone.contains(&format!("{source}/{id}")));
        *text = text.split_inclusive('\n').filter(stays).collect();
    }
    let hand = hand_written(files.keys().map(String::as_str))
        .map_err(|n| format!("the sidecar holds {n} TOML files"))?;
    let hand = &files[hand];
    let included: Vec<Included<'_>> = (include_order(hand).unwrap_or_default().iter())
        .filter_map(|name| files.get_key_value(name))
        .map(|(name, text)| Included { name, text })
        .collect();
    match resolve(hand, &included, header, None) {
        Ok(_) => Ok(()),
        Err(why) => Err(format!(
            "without the notes left out, its sidecar doesn't check: {}",
            why.join("; ")
        )),
    }
}

/// Bundles a sidecar into a recording as `tickwave bundle` does, at the converter's level: a
/// bundle the recording held is replaced. `request` is `{file: {id, name, size}, files: {name:
/// text}, without: [id]}`, as JSON. Of the files, the hand-written one and those it includes go in,
/// as the CLI reads only those, and one it includes that isn't given is the one the recording holds.
/// The generators' notes that `without` names stay out. Where the recording's annotation parts lie
/// among its data, as a recorder writes them, the copy is written again whole; else it keeps the
/// recording's bytes up to its old tail.
///
/// With `decoded` the copy holds a decode record of the sidecar's decoders too, as `tickwave decode
/// --record` writes one: the recording's own or `had`, one that an earlier copy held, where a reader
/// takes all of it, else one written now. Without, it holds none, whether the recording did or not.
#[wasm_bindgen]
pub fn bundle(request: &str, had: Option<Vec<u8>>) -> Result<Bundled, JsError> {
    use escapement_tickwave_format::auxiliary;
    use escapement_tickwave_format::bundle::{Tail, bundled_tail};
    hook();
    let BundleRequest {
        file,
        files,
        without,
        decoded,
    } = serde_json::from_str(request).map_err(js)?;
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
    let footer = Footer::read(len, fetch).map_err(js)?;
    let held = || {
        let held = footer.read_sidecar(fetch).map_err(|e| e.to_string())?;
        Ok(held.map(|s| s.files).unwrap_or_default())
    };
    let mut files = bundled_files(files, held).map_err(|e| JsError::new(&e))?;
    leave_out(&mut files, &without, &footer.header).map_err(|e| JsError::new(&e))?;
    let record = fetch(footer.trailer.footer_offset, footer.trailer.footer_len).map_err(js)?;
    let level = Settings::default().level;
    let tail = bundled_tail(&record, &footer, files.clone(), level, fetch).map_err(js)?;
    let copy = match tail {
        // As `tickwave bundle` checks its copy: the same recording, by its content id.
        Tail::Append { keep, tail } => Copy::new(Arc::clone(&input), keep, tail),
        Tail::Recut(files) => Copy::new(Arc::clone(&input), 0, recut(&*input, files, level)?),
    };
    if copy.footer().map_err(js)?.header.content_id != footer.header.content_id {
        return Err(JsError::new("bundling changed the content id"));
    }
    let (copy, record) = match decoded {
        true => {
            let own = auxiliary::placed(&footer, fetch).map_err(js)?;
            let own = Own {
                files: held().map_err(|e| JsError::new(&e))?,
                record: own.and_then(Result::ok).map(|(_, bytes)| bytes),
            };
            let mut done = None;
            let mut reached = |at: i64, length: i64| {
                let was = *done.get_or_insert_with(|| {
                    start("decode", "", length as f64);
                    0
                });
                step((at - was).max(0) as f64);
                done = Some(at.max(was));
            };
            let copy = copy.decoded(&files, (own, had), &mut reached);
            copy.map_err(|e| JsError::new(&e))?
        }
        false => (copy, None),
    };
    Ok(Bundled {
        keep: copy.keep as f64,
        tail: copy.tail,
        record,
    })
}

/// The recording `input` written again whole, with the sidecar's `files` in it.
fn recut(
    input: &dyn Input,
    files: std::collections::BTreeMap<String, String>,
    level: i32,
) -> Result<Vec<u8>, JsError> {
    use escapement_tickwave_format::recut::Recutter;
    use escapement_tickwave_format::writer::WriteOptions;
    let mut recutter = Recutter::new(WriteOptions::default().with_level(level));
    recutter.sidecar(files);
    let (mut out, mut chunk) = (Vec::new(), vec![0; 1 << 20]);
    let (mut at, len) = (0, input.size());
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
    Ok(out)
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
        let none = || -> Result<_, String> { panic!("nothing is missing") };
        let kept = bundled_files(
            files(&["r.annotations.toml", "g.jsonl", "other.jsonl"]),
            none,
        );
        let names: Vec<String> = kept.unwrap().into_keys().collect();
        assert_eq!(names, ["g.jsonl", "r.annotations.toml"]);
        assert_eq!(
            bundled_files(
                files(&["a.recipe.toml", "r.annotations.toml", "g.jsonl"]),
                none
            ),
            Err("the sidecar holds 2 TOML files, not one hand-written one".into())
        );
        assert_eq!(
            bundled_files(files(&["g.jsonl"]), none),
            Err("the sidecar holds 0 TOML files, not one hand-written one".into())
        );
        // A hand-written file edited alone: what it includes is the recording's own.
        let held = || {
            let own = |n: &str| (n.to_owned(), format!("held {n}"));
            Ok(["r.annotations.toml", "g.jsonl", "other.jsonl"]
                .map(own)
                .into())
        };
        let kept = bundled_files(files(&["r.annotations.toml"]), held).unwrap();
        let kept: Vec<(&str, &str)> = kept.iter().map(|(n, t)| (&**n, &**t)).collect();
        assert_eq!(
            kept,
            [
                ("g.jsonl", "held g.jsonl"),
                ("r.annotations.toml", "include = [\"g.jsonl\"]\n")
            ]
        );
    }

    /// Notes left out go line by line, each from the file of the generator its id names, and the file
    /// stays, as the sidecar includes it. One that a person's note is about can't go alone.
    #[test]
    fn notes_left_out_go_from_their_own_file_and_what_is_left_has_to_check() {
        let recording = include_bytes!("../../../web/fixtures/identify-swd.tickwave");
        let footer = Footer::parse(recording, recording.len() as u64).unwrap();
        let id = footer.header.content_id.to_string();
        let hand = |note: &str| {
            format!(
                "format = \"tickwave-annotations/1\"\nrecording = \"r.tickwave\"\n\
                 recording_id = \"{id}\"\ninclude = [\"r.agent.jsonl\", \"r.swd.jsonl\"]\n{note}"
            )
        };
        let head = |source: &str| {
            format!(
                "{{\"format\":\"tickwave-annotations/1\",\"source\":\"{source}\",\"recording_id\":\"{id}\"}}\n"
            )
        };
        let line = |id: &str| format!("{{\"id\":\"{id}\",\"start\":5,\"label\":\"{id}\"}}\n");
        let files = |note: &str| {
            [
                ("r.annotations.toml", hand(note)),
                (
                    "r.agent.jsonl",
                    head("agent") + &line("one") + "\n" + &line("two"),
                ),
                ("r.swd.jsonl", head("swd") + &line("one")),
            ]
            .map(|(name, text)| (name.to_owned(), text))
            .into()
        };
        let left = |note: &str, gone: &[&str]| {
            let mut files: std::collections::BTreeMap<String, String> = files(note);
            let gone = gone.iter().map(|&id| id.to_owned()).collect();
            leave_out(&mut files, &gone, &footer.header).map(|()| files)
        };
        let one = left("", &["agent/one"]).unwrap();
        assert_eq!(one["r.agent.jsonl"], head("agent") + "\n" + &line("two"));
        assert_eq!(one["r.swd.jsonl"], head("swd") + &line("one"));
        let both = left("", &["agent/one", "agent/two"]).unwrap();
        assert_eq!(both["r.agent.jsonl"], head("agent") + "\n");
        assert_eq!(left("", &[]).unwrap(), files(""));

        let mine = "\n[[annotation]]\nid = \"mine\"\nref = \"agent/one\"\n";
        assert!(left(mine, &["agent/two"]).is_ok());
        let why = left(mine, &["agent/one"]).unwrap_err();
        assert!(
            why.starts_with("without the notes left out, its sidecar doesn't check: "),
            "{why}"
        );
        assert!(why.contains("agent/one"), "{why}");
    }
}
