//! tickwave's decoder for the browser. JavaScript fetches the file's end, which holds the footer, and
//! asks for a span of a channel at a time (`reads`), or for the annotations the file bundles; where
//! a call lacks bytes, it says which, and JavaScript fetches those, hands them in and asks again.

mod reads;

#[cfg(feature = "annotations")]
use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
#[cfg(feature = "annotations")]
use std::collections::HashMap;
use std::ops::ControlFlow;
use std::sync::Arc;

#[cfg(feature = "annotations")]
use escapement_tickwave_format::annotations::{
    self, Analysis, Annotation, Included, Overlay, Pending, Persistence, Role, View,
};
use escapement_tickwave_format::decode::{self, DecodeError, Footer};
use escapement_tickwave_format::header::{MAGIC, MAJOR, PREAMBLE_LEN, TRAILER_LEN, Trailer};
use escapement_tickwave_format::index::{PAGE, Page};
#[cfg(feature = "annotations")]
use escapement_tickwave_format::parts::{self, PartRow};
use escapement_tickwave_view as view;
#[cfg(feature = "annotations")]
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

/// About the most a recording's annotation parts take once read: they are kept for as long as it is
/// open, whatever the page's bound. A part of 4 MiB takes a few hundred bytes of a file, so a small
/// file can claim any number, and past the memory a module has, every recording on the page ends.
#[cfg(feature = "annotations")]
const ANNOTATIONS_AT_MOST: usize = 256 << 20;

fn js(e: DecodeError) -> JsError {
    JsError::new(&e.to_string())
}

/// Whether a file that starts with `head` and ends with `tail` is a recording cut off before its
/// footer, or one still being written: the magic first, and no trailer last. `tickwave repair`
/// finishes one.
#[wasm_bindgen(js_name = cutOff)]
pub fn cut_off(head: &[u8], tail: &[u8]) -> bool {
    let trailer = (tail.len().checked_sub(TRAILER_LEN)).map(|at| &tail[at..]);
    head.starts_with(&MAGIC) && !trailer.is_some_and(|t| Trailer::parse(t).is_some())
}

/// Where the footer starts, from the file's last bytes, `tail`, of a file `fileLen` long: the
/// offset to read from to the end. When `tail` already holds the footer, that is where `tail`
/// starts. It reads only the trailer, so the footer is parsed once, by `new Recording`. Throws
/// when the trailer is not a finished tickwave recording's.
#[wasm_bindgen(js_name = footerStart)]
pub fn footer_start(tail: &[u8], file_len: f64) -> Result<f64, JsError> {
    let len = file_len as u64;
    let tail_start = len
        .checked_sub(tail.len() as u64)
        .ok_or_else(|| JsError::new("more bytes than the file holds"))?;
    if len < (PREAMBLE_LEN + TRAILER_LEN) as u64 {
        return Err(js(DecodeError::NotTickwave));
    }
    if tail.len() < TRAILER_LEN {
        return Ok((len - TRAILER_LEN as u64) as f64);
    }
    let trailer = Trailer::parse(&tail[tail.len() - TRAILER_LEN..])
        .ok_or_else(|| js(DecodeError::Unfinished))?;
    if trailer.major != MAJOR {
        return Err(js(DecodeError::Version {
            major: trailer.major,
            minor: trailer.minor,
        }));
    }
    let ends = trailer.footer_offset >= PREAMBLE_LEN as u64
        && trailer
            .footer_offset
            .checked_add(u64::from(trailer.footer_len))
            .is_some_and(|end| end == len - TRAILER_LEN as u64);
    if !ends {
        return Err(JsError::new(
            "the trailer's footer does not end where the trailer starts",
        ));
    }
    Ok(trailer.footer_offset.min(tail_start) as f64)
}

/// An annotation part's row from the six numbers `partRows` gives it in.
#[cfg(feature = "annotations")]
fn part_row(r: &[f64]) -> Result<PartRow, JsError> {
    let &[_, offset, length, decoded, start, end] = r else {
        return Err(JsError::new(&format!(
            "a part row is 6 numbers, not {}",
            r.len()
        )));
    };
    Ok(PartRow {
        offset: offset as u64,
        length: length as u32,
        decoded_length: decoded as u32,
        start: start as i64,
        end: end as i64,
    })
}

/// A recording as its footer says, and what a page asks of it.
#[wasm_bindgen]
pub struct Recording {
    /// The recording as a page reads it a span at a time (`reads`), over the bytes handed in.
    view: view::Recording,
    held: Arc<view::Held>,
    footer: Footer,
    header: String,
    /// The bytes the last call that read lacked.
    missing: RefCell<Vec<(u64, u32)>>,
    /// The annotation bundle's files by name, once read.
    files: OnceCell<BTreeMap<String, String>>,
    /// The annotation parts read so far.
    #[cfg(feature = "annotations")]
    parts: RefCell<view::PartsRead>,
}

#[wasm_bindgen]
impl Recording {
    /// Parses the footer from the file's last bytes, which hold at least what `footerStart` asks
    /// for. `maxDecoded` is the most it decodes from one frame, its blocks' included, 64 MiB
    /// unless given.
    #[wasm_bindgen(constructor)]
    pub fn new(tail: &[u8], file_len: f64, max_decoded: Option<u32>) -> Result<Recording, JsError> {
        let footer = Footer::parse(tail, file_len as u64).map_err(js)?;
        // The header's JSON as the file stores it: after the footer record's framing and the
        // footer's two lengths.
        let at =
            (footer.trailer.footer_offset - (file_len as u64 - tail.len() as u64)) as usize + 5;
        let header_len = u32::from_le_bytes(tail[at..at + 4].try_into().unwrap()) as usize;
        let stored = &tail[at + 8..at + 8 + header_len];
        let max = max_decoded.map_or(decode::MAX_DECODED, |m| m as usize);
        let (view, held) = reads::open(footer.clone(), file_len as u64, max);
        Ok(Self {
            header: String::from_utf8_lossy(stored).into_owned(),
            view,
            held,
            footer,
            missing: RefCell::default(),
            files: OnceCell::new(),
            #[cfg(feature = "annotations")]
            parts: RefCell::new(view::PartsRead::new(ANNOTATIONS_AT_MOST)),
        })
    }

    /// The header, as the file stores it.
    #[wasm_bindgen(getter)]
    pub fn header(&self) -> String {
        self.header.clone()
    }

    /// Why this version can't read overview channel `o` (FORMAT.md, "Unavailable channels"), a
    /// channel or a derived channel numbered after the channels; undefined for one it reads.
    pub fn unavailable(&self, o: usize) -> Option<String> {
        self.footer.check_available(o).err().map(|e| e.to_string())
    }

    /// The value one step of derived channel `d` stands for, where both its operands are `int`
    /// (FORMAT.md, "Derived channels"; `Product::step`); undefined for a float operand, a product
    /// with an offset, or a channel this version doesn't compute.
    #[wasm_bindgen(js_name = derivedStep)]
    pub fn derived_step(&self, d: usize) -> Option<f64> {
        let (_, _, product) = self.footer.products.get(d).copied().flatten()?;
        let (scale, _) = product.step()?;
        Some(scale.num() as f64 / scale.den() as f64)
    }

    /// Resolves and checks a sidecar: the hand-written TOML file parsed and written out as JSON,
    /// and the generator files it includes, by name and text. Returns JSON: its `annotations`, its
    /// aliases of decoded items, which wait for a decode, as `pending`, each with the `place` in
    /// `annotations` it takes once resolved, those before it first, the `analyses` its
    /// `[[decode]]` tables give, its `generators`' names, which no analysis takes, the `roles` it
    /// declares and its stored `view`, or null. Throws with every problem found, one a line.
    #[cfg(feature = "annotations")]
    #[wasm_bindgen(js_name = resolveAnnotations)]
    pub fn resolve_annotations(
        &self,
        hand: &str,
        names: Vec<String>,
        texts: Vec<String>,
        recording_file: Option<String>,
    ) -> Result<String, JsError> {
        let included: Vec<Included<'_>> = names
            .iter()
            .zip(&texts)
            .map(|(name, text)| Included { name, text })
            .collect();
        let header = &self.footer.header;
        let resolved =
            annotations::resolve_json(hand, &included, header, recording_file.as_deref())
                .map_err(|problems| JsError::new(&problems.join("\n")))?;
        // Resolving checked the roles, the view and the analyses, so none has a problem left.
        let out = Sidecar {
            annotations: &resolved.annotations,
            pending: placed(&resolved.pending),
            analyses: annotations::analyses_json(hand, &included, header).0,
            generators: annotations::generator_names(&included),
            notes: annotations::notes_json(hand, &included),
            roles: annotations::roles_json(hand, &included).0,
            view: annotations::view_json(hand, header).ok().flatten(),
            overlays: annotations::overlays_json(hand, header).0,
            persistences: annotations::persistences_json(hand, &included, header).0,
        };
        Ok(serde_json::to_string(&out).expect("annotations serialise"))
    }

    /// The bytes the last call that answered undefined lacked, as ranges
    /// `[offset, end, offset, end, ...]`.
    pub fn missing(&self) -> Vec<f64> {
        (self.missing.borrow().iter())
            .flat_map(|&(o, l)| [o as f64, (o + u64::from(l)) as f64])
            .collect()
    }

    /// The rows of the annotation parts table whose part meets ticks `[start, end)`: six numbers a
    /// row, its place among the rows, which is the order the parts were written in, its frame's
    /// offset, length and decoded length, and the earliest tick and the latest its annotations
    /// reach. None for a recording with no parts.
    #[wasm_bindgen(js_name = partRows)]
    pub fn part_rows(&self, start: f64, end: f64) -> Result<Option<Vec<f64>>, JsError> {
        let Some(table) = self.footer.parts.clone() else {
            return Ok(Some(Vec::new()));
        };
        let from = start.floor() as i64;
        let ticks = from..(end.ceil() as i64).max(from.saturating_add(1));
        self.ask(|v| {
            let mut fetch = |offset: u64, len: u32| v.stored(offset, len as usize);
            let mut pages = Vec::new();
            table.locate(ticks.clone(), &mut fetch, |at| {
                pages.push(at);
                Ok(ControlFlow::Continue(()))
            })?;
            let mut out = Vec::new();
            let mut lacking = None;
            for at in pages {
                let bytes = match fetch(at.entry.offset, at.entry.length) {
                    Err(e) if reads::not_here(&e) => {
                        lacking = Some(e);
                        continue;
                    }
                    bytes => bytes?,
                };
                let Page::Parts(rows) = table.parse_page(0, at.j, &at.entry, &bytes)? else {
                    let why = "an annotation parts page holds other rows";
                    return Err(DecodeError::Corrupt(why.into()).into());
                };
                // A part meets the span where it starts before the span's end and ends at or after
                // its start.
                let first = at.j.saturating_mul(PAGE as u64);
                for (place, r) in (first..).zip(rows) {
                    if r.start < ticks.end && r.end >= ticks.start {
                        out.extend([
                            place as f64,
                            r.offset as f64,
                            f64::from(r.length),
                            f64::from(r.decoded_length),
                            r.start as f64,
                            r.end as f64,
                        ]);
                    }
                }
            }
            lacking.map_or(Ok(out), Err)
        })
    }

    /// The annotation part at `row` (six numbers, as `partRows` gives it), each line resolved
    /// alone (FORMAT.md, "Annotations"). `names` and `texts` are the bundle's generator files, as
    /// `resolveBundled` takes them: a part of a generator whose file's first line names a later
    /// minor version has what this version doesn't know left out of its lines (ANNOTATIONS.md,
    /// "Versions"). JSON: its generator, `source`, and its `lines`, each with its `id` where it
    /// reads, and either its `annotation` or why it is `left` out. One that starts at or past the
    /// length is `past` it too, and claims no id. And a `note`, where something was left out of
    /// the lines kept, naming each: not a problem.
    #[cfg(feature = "annotations")]
    #[wasm_bindgen(js_name = partAnnotations)]
    pub fn part_annotations(
        &self,
        row: &[f64],
        names: Vec<String>,
        texts: Vec<String>,
    ) -> Result<Option<String>, JsError> {
        let row = part_row(row)?;
        let part = self.ask(|v| {
            let frame = v.stored(row.offset, row.length as usize)?;
            Ok(self.footer.decode_part(&row, &frame)?)
        })?;
        let Some(part) = part else {
            return Ok(None);
        };
        let header = &self.footer.header;
        let file = names.iter().zip(&texts).find(|(_, text)| {
            annotations::generator_source(text).as_deref() == Some(part.source.as_str())
        });
        let later = file.is_some_and(|(_, text)| annotations::later_generator(text));
        let mut left_out = std::collections::BTreeSet::new();
        let lines: Vec<PartLine> = part
            .lines()
            .map(|line| {
                // A line whose id is not a string has none, as the resolver reads it.
                let id = serde_json::from_str::<LineId>(line).ok().and_then(|l| l.id);
                let name = format!("{}/{}", part.source, id.as_deref().unwrap_or("(no id)"));
                if let Ok((start, _)) = parts::line_span(line, header.timebase)
                    && start >= header.length
                {
                    let why = format!("{name}: starts at or past the length, {}", header.length);
                    return PartLine {
                        left: Some(why),
                        past: true,
                        ..PartLine::default()
                    };
                }
                match annotations::resolve_line(&part.source, line, header, later) {
                    Ok((a, left)) => {
                        left_out.extend(left);
                        PartLine {
                            id,
                            annotation: Some(a),
                            ..PartLine::default()
                        }
                    }
                    Err(problems) => PartLine {
                        id,
                        left: Some(format!("{name}: {}", problems.join("; "))),
                        ..PartLine::default()
                    },
                }
            })
            .collect();
        let note = file.and_then(|(name, text)| annotations::lines_note(name, text, &left_out));
        let out = PartOut {
            source: &part.source,
            lines,
            note,
        };
        Ok(Some(
            serde_json::to_string(&out).expect("a part serialises"),
        ))
    }

    /// A bundled sidecar's hand-written annotations, resolved apart from its generator files'
    /// lines, which the annotation parts hold, leaving out what breaks a rule (FORMAT.md,
    /// "Annotations"). `hand` is the TOML file parsed and written out as JSON, `names` and
    /// `texts` the bundle's generator files, each its first line alone, and `targets` a JSON
    /// array of the generated annotations its refs may name; a ref to one not there is left out.
    /// JSON: its `annotations`, each with its `place` in the file; its aliases of decoded items,
    /// which wait for a decode, as `pending`, each with its `place` in the file too; the `analyses`
    /// its `[[decode]]` tables give, and its `generators`' names, which no analysis takes; its
    /// included `files` in sidecar order, each with whether its lines are `kept`; and its
    /// `problems`.
    #[cfg(feature = "annotations")]
    #[wasm_bindgen(js_name = resolveBundled)]
    pub fn resolve_bundled(
        &self,
        hand: &str,
        names: Vec<String>,
        texts: Vec<String>,
        targets: &str,
    ) -> Result<String, JsError> {
        let targets: Vec<Annotation> = serde_json::from_str(targets)
            .map_err(|e| JsError::new(&format!("the refs' targets: {e}")))?;
        let by_id: HashMap<&str, &Annotation> =
            targets.iter().map(|a| (a.id.as_str(), a)).collect();
        let included: Vec<Included<'_>> = names
            .iter()
            .zip(&texts)
            .map(|(name, text)| Included { name, text })
            .collect();
        let header = &self.footer.header;
        let apart = annotations::resolve_apart_json(hand, &included, header, &|t| {
            by_id.get(t).map(|a| (*a).clone())
        });
        // A downloaded file shows the roles and the view before any part is read: they are in
        // the bundle, the hand-written file's and the generator files' first lines. So are the
        // analyses.
        let roles = annotations::roles_json(hand, &included).0;
        let view = annotations::view_json(hand, header).ok().flatten();
        let out = Apart {
            annotations: apart
                .annotations
                .iter()
                .map(|(place, annotation)| Placed {
                    place: *place,
                    annotation,
                })
                .collect(),
            pending: placed(&apart.pending),
            analyses: annotations::analyses_json(hand, &included, header).0,
            generators: annotations::generator_names(&included),
            files: apart
                .files
                .iter()
                .map(|&(name, kept)| Kept { name, kept })
                .collect(),
            problems: &apart.problems,
            notes: annotations::notes_json(hand, &included),
            roles,
            view,
            overlays: annotations::overlays_json(hand, header).0,
            persistences: annotations::persistences_json(hand, &included, header).0,
        };
        Ok(serde_json::to_string(&out).expect("annotations serialise"))
    }

    /// The bundled sidecar's annotations as far as its parts are read, with those that meet ticks
    /// `[start, end)` read too, none where that is empty: `AnnotationsRead` (opened.ts) as JSON, or
    /// `{refused}`, why the bundle's files don't fit its parts. `hand` is the hand-written file,
    /// parsed and written out as JSON: the bundle's, or a reader's edit of it.
    #[cfg(feature = "annotations")]
    pub fn annotations(&self, hand: &str, start: f64, end: f64) -> Result<Option<String>, JsError> {
        let Some(files) = self.files()? else {
            return Ok(None);
        };
        let included: Vec<Included<'_>> = (files.iter())
            .filter(|(name, _)| !name.ends_with(".toml"))
            .map(|(name, text)| Included { name, text })
            .collect();
        let from = start.floor() as i64;
        let span = match end <= start {
            true => 0..0,
            false => from..(end.ceil() as i64).max(from.saturating_add(1)),
        };
        let header = &self.footer.header;
        let mut parts = self.parts.borrow_mut();
        let read = self.ask(|v| match v.annotations(hand, &included, span, &mut parts) {
            Err(view::Error::Annotations(why)) => Ok(Err(why)),
            read => read.map(Ok),
        })?;
        let json = match read {
            None => return Ok(None),
            Some(Err(why)) => serde_json::to_string(&Refused { refused: &why }),
            Some(Ok(read)) => serde_json::to_string(&Read {
                list: &read.list,
                problems: &read.problems,
                notes: &read.notes,
                complete: read.complete,
                roles: annotations::roles_json(hand, &included).0,
                view: annotations::view_json(hand, header).ok().flatten(),
                overlays: annotations::overlays_json(hand, header).0,
                persistences: annotations::persistences_json(hand, &included, header).0,
                analyses: annotations::analyses_json(hand, &included, header).0,
                pending: placed(&read.pending),
                generators: annotations::generator_names(&included),
            }),
        };
        Ok(Some(json.expect("annotations serialise")))
    }

    /// Whether the file holds a decode record (FORMAT.md, "Decode record"): written from its
    /// sidecar's `[[decode]]` tables.
    #[wasm_bindgen(js_name = decodeRecorded)]
    pub fn decode_recorded(&self) -> bool {
        self.footer
            .header
            .auxiliary
            .is_some_and(|a| a.decode.is_some())
    }

    /// Whether the file bundles a sidecar.
    pub fn bundled(&self) -> bool {
        self.footer.bundle.is_some()
    }

    /// The annotation bundle's files: a JSON object of each file's name and text.
    #[wasm_bindgen(js_name = bundleFiles)]
    pub fn bundle_files(&self) -> Result<Option<String>, JsError> {
        let files = self.files()?;
        Ok(files.map(|f| serde_json::to_string(f).expect("strings serialise")))
    }
}

impl Recording {
    /// The annotation bundle's files by name, read the first time; None where its bytes aren't
    /// here, which `missing` then names.
    fn files(&self) -> Result<Option<&BTreeMap<String, String>>, JsError> {
        if let Some(files) = self.files.get() {
            return Ok(Some(files));
        }
        let Some((_, len)) = self.footer.bundle else {
            return Err(JsError::new("the recording bundles no annotations"));
        };
        // The footer bounds the record by the file's size alone, and a read takes room for it.
        if len as usize > 2 * decode::MAX_DECODED {
            let why = format!("the annotation bundle is {len} bytes, past the format's limits");
            return Err(JsError::new(&why));
        }
        let files = self.ask(|v| {
            let fetch = |offset, len: u32| v.stored(offset, len as usize);
            Ok(self.footer.read_bundle(fetch)?.unwrap_or_default())
        })?;
        Ok(files.map(|f| self.files.get_or_init(|| f)))
    }
}

/// A line's id, where it is a string.
#[cfg(feature = "annotations")]
#[derive(Deserialize)]
struct LineId {
    id: Option<String>,
}

/// A line of an annotation part as `partAnnotations` gives it.
#[cfg(feature = "annotations")]
#[derive(Default, Serialize)]
struct PartLine {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    annotation: Option<Annotation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    left: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    past: bool,
}

#[cfg(feature = "annotations")]
#[derive(Serialize)]
struct PartOut<'a> {
    source: &'a str,
    lines: Vec<PartLine>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

/// `resolveBundled`'s answer.
#[cfg(feature = "annotations")]
#[derive(Serialize)]
struct Apart<'a> {
    annotations: Vec<Placed<'a>>,
    pending: Vec<Waiting<'a>>,
    analyses: Vec<Analysis>,
    generators: Vec<String>,
    files: Vec<Kept<'a>>,
    problems: &'a [String],
    /// What a later minor version holds that this reader leaves out: not problems.
    notes: Vec<String>,
    roles: Vec<Role>,
    view: Option<View>,
    /// The overlays that hold to the rules (ANNOTATIONS.md, "Overlays").
    overlays: Vec<Overlay>,
    /// The persistence views that hold to the rules (ANNOTATIONS.md, "Persistence").
    persistences: Vec<Persistence>,
}

/// A sidecar resolved whole: its annotations, and what it declares beside them.
#[cfg(feature = "annotations")]
#[derive(Serialize)]
struct Sidecar<'a> {
    annotations: &'a [Annotation],
    pending: Vec<Waiting<'a>>,
    analyses: Vec<Analysis>,
    generators: Vec<String>,
    /// As `Apart`'s.
    notes: Vec<String>,
    roles: Vec<Role>,
    view: Option<View>,
    /// The overlays that hold to the rules (ANNOTATIONS.md, "Overlays").
    overlays: Vec<Overlay>,
    /// The persistence views that hold to the rules (ANNOTATIONS.md, "Persistence").
    persistences: Vec<Persistence>,
}

/// `annotations`' answer, whose fields opened.ts describes. What the sidecar declares is in its
/// hand-written file and its generator files' first lines, so it is whole before any part is read.
#[cfg(feature = "annotations")]
#[derive(Serialize)]
struct Read<'a> {
    list: &'a [Cow<'a, Annotation>],
    problems: &'a [String],
    notes: &'a [String],
    complete: bool,
    roles: Vec<Role>,
    view: Option<View>,
    overlays: Vec<Overlay>,
    persistences: Vec<Persistence>,
    analyses: Vec<Analysis>,
    pending: Vec<Waiting<'a>>,
    generators: Vec<String>,
}

#[cfg(feature = "annotations")]
#[derive(Serialize)]
struct Refused<'a> {
    refused: &'a str,
}

#[cfg(feature = "annotations")]
#[derive(Serialize)]
struct Placed<'a> {
    place: usize,
    annotation: &'a Annotation,
}

/// An alias of a decoded item, and its place, as `Placed` gives an annotation's.
#[cfg(feature = "annotations")]
#[derive(Serialize)]
struct Waiting<'a> {
    place: usize,
    alias: &'a Pending,
}

#[cfg(feature = "annotations")]
fn placed(pending: &[(usize, Pending)]) -> Vec<Waiting<'_>> {
    pending
        .iter()
        .map(|(place, alias)| Waiting {
            place: *place,
            alias,
        })
        .collect()
}

#[cfg(feature = "annotations")]
#[derive(Serialize)]
struct Kept<'a> {
    name: &'a str,
    kept: bool,
}
