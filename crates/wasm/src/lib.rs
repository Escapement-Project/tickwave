//! tickwave's decoder for the browser. JavaScript fetches the file's end, which holds the footer, and
//! asks for a span of a channel at a time (`reads`), or for the annotations the file bundles; where
//! a call lacks bytes, it says which, and JavaScript fetches those, hands them in and asks again.

mod crossings;
mod lengths;
mod pairs;
mod reads;
mod swings;
mod totals;

#[cfg(feature = "annotations")]
use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::sync::Arc;

#[cfg(feature = "annotations")]
use escapement_tickwave_format::annotations::{
    self, Analysis, Annotation, Included, Overlay, Pending, Persistence, Role, View,
};
use escapement_tickwave_format::decode::{self, DecodeError, Footer};
use escapement_tickwave_format::header::{
    ChannelKind, MAGIC, MAJOR, PREAMBLE_LEN, TRAILER_LEN, Trailer,
};
#[cfg(feature = "annotations")]
use escapement_tickwave_format::record::MAX_BUNDLE;
use escapement_tickwave_look::{Tails, names};
#[cfg(feature = "annotations")]
use escapement_tickwave_present::persistence::{Anchor, By, Channel, Holds};
use escapement_tickwave_view as view;
use escapement_tickwave_words::Language;
#[cfg(feature = "annotations")]
use serde::Serialize;
use wasm_bindgen::prelude::*;

/// Has the module say its texts in the language whose file is `json`.
#[wasm_bindgen]
pub fn speak(json: &str) -> Result<(), JsError> {
    let language = Language::read(json).map_err(|why| JsError::new(&why))?;
    escapement_tickwave_words::speak(Some(language));
    Ok(())
}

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

/// The name each of a recording's channels shows under (`look`'s `names::shown`), from their own names
/// and the places of those worked out from others.
#[wasm_bindgen(js_name = shownNames)]
pub fn shown_names(names: Vec<String>, worked_out: &[u32]) -> Vec<String> {
    let of = |(c, name): (usize, _)| (String::as_str(name), worked_out.contains(&(c as u32)));
    let channels: Vec<_> = names.iter().enumerate().map(of).collect();
    let shown = names::shown(&channels);
    shown.into_iter().map(str::to_owned).collect()
}

/// A recording as its footer says, and what a page asks of it.
#[wasm_bindgen]
pub struct Recording {
    /// The recording as a page reads it a span at a time (`reads`), over the bytes handed in.
    view: view::Recording,
    held: Arc<view::Held>,
    tails: Tails,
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
            tails: Tails::default(),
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

    /// The value one step of derived channel `d` stands for (FORMAT.md, "Derived channels";
    /// `Product::step_size`); undefined for a float operand, a product with an offset, or a
    /// channel this version doesn't compute.
    #[wasm_bindgen(js_name = derivedStep)]
    pub fn derived_step(&self, d: usize) -> Option<f64> {
        let (_, _, product) = self.footer.products.get(d).copied().flatten()?;
        product.step_size()
    }

    /// The most significant figures a reading of derived channel `d` takes (`Product::figures`);
    /// undefined where nothing bounds them.
    #[wasm_bindgen(js_name = derivedFigures)]
    pub fn derived_figures(&self, d: usize) -> Option<u8> {
        let (a, b, product) = self.footer.products.get(d).copied().flatten()?;
        let header = &self.footer.header;
        let of = |c: usize| match header.channels[c].data {
            ChannelKind::Analog { significant, .. } => significant,
            _ => None,
        };
        product.figures(header.derived[d].significant, of(a), of(b))
    }

    /// Resolves and checks a sidecar: the hand-written TOML file parsed and written out as JSON,
    /// and the generator files it includes, by name and text. Returns JSON: its `annotations`, its
    /// aliases of decoded items, which wait for a decode, as `pending`, each with the `place` in
    /// `annotations` it takes once resolved, those before it first, the `analyses` its
    /// `[[decode]]` tables give, its `generators`' names, which no analysis takes, the `roles` it
    /// declares, its stored `view`, or null, and its `problems`, what each names left out. Throws
    /// with every problem, one a line, where none of it is this recording's to show
    /// (`annotations::Resolved::refused`).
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
        let file = recording_file.as_deref();
        let resolved = annotations::resolve_lenient_json(hand, &included, header, file);
        if resolved.refused {
            return Err(JsError::new(&resolved.problems.join("\n")));
        }
        // `problems` names what each of these leaves out.
        let persistences = annotations::persistences_json(hand, &included, header).0;
        let out = Sidecar {
            annotations: &resolved.annotations,
            problems: &resolved.problems,
            pending: placed(&resolved.pending),
            analyses: annotations::analyses_json(hand, &included, header).0,
            generators: annotations::generator_names(&included),
            notes: annotations::notes_json(hand, &included),
            roles: annotations::roles_json(hand, &included).0,
            view: annotations::view_json(hand, header).ok().flatten(),
            overlays: annotations::overlays_json(hand, header).0,
            called: persistences.iter().map(called).collect(),
            persistences,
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
        let persistences = annotations::persistences_json(hand, &included, header).0;
        let json = match read {
            None => return Ok(None),
            Some(Err(why)) => serde_json::to_string(&Refused { refused: &why }),
            Some(Ok(read)) => serde_json::to_string(&Read {
                called: persistences.iter().map(called).collect(),
                persistences,
                list: &read.list,
                problems: &read.problems,
                notes: &read.notes,
                complete: read.complete,
                roles: annotations::roles_json(hand, &included).0,
                view: annotations::view_json(hand, header).ok().flatten(),
                overlays: annotations::overlays_json(hand, header).0,
                analyses: annotations::analyses_json(hand, &included, header).0,
                pending: placed(&read.pending),
                generators: annotations::generator_names(&included),
            }),
        };
        Ok(Some(json.expect("annotations serialise")))
    }

    /// How many bytes the file's decode record is (DECODE-RECORD.md), written from its sidecar's
    /// `[[decode]]` tables; none where it holds none.
    #[wasm_bindgen(js_name = decodeRecorded)]
    pub fn decode_recorded(&self) -> Option<f64> {
        let place = self.footer.header.auxiliary?.decode?;
        Some(place.length as f64)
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

    /// As `bundleFiles`, each generator's file with the lines of its annotation parts.
    #[cfg(feature = "annotations")]
    #[wasm_bindgen(js_name = sidecarFiles)]
    pub fn sidecar_files(&self) -> Result<Option<String>, JsError> {
        let sidecar = self.ask(|v| {
            let fetch = |offset, len: u32| v.stored(offset, len as usize);
            self.footer.read_sidecar_limited(fetch, MAX_BUNDLE)
        })?;
        let files = sidecar.map(|s| s.map(|s| s.files).unwrap_or_default());
        Ok(files.map(|f| serde_json::to_string(&f).expect("strings serialise")))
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

/// A sidecar resolved: its annotations, what it declares beside them, and what is wrong with it.
#[cfg(feature = "annotations")]
#[derive(Serialize)]
struct Sidecar<'a> {
    annotations: &'a [Annotation],
    problems: &'a [String],
    pending: Vec<Waiting<'a>>,
    analyses: Vec<Analysis>,
    generators: Vec<String>,
    /// What a later minor version holds that this reader leaves out: not problems.
    notes: Vec<String>,
    roles: Vec<Role>,
    view: Option<View>,
    /// The overlays that hold to the rules (ANNOTATIONS.md, "Overlays").
    overlays: Vec<Overlay>,
    /// The persistence views that hold to the rules (ANNOTATIONS.md, "Persistence").
    persistences: Vec<Persistence>,
    called: Vec<Called>,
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
    called: Vec<Called>,
    analyses: Vec<Analysis>,
    pending: Vec<Waiting<'a>>,
    generators: Vec<String>,
}

/// What a persistence view is taken at in words, and one and several of those: a channel's name
/// stands in them as `CHANNEL`, for the view to put what it shows the channel as.
#[cfg(feature = "annotations")]
type Called = [String; 3];
#[cfg(feature = "annotations")]
const CHANNEL: &str = "\u{fffc}";

#[cfg(feature = "annotations")]
fn called(table: &Persistence) -> Called {
    let mut holds = Holds::default();
    if let Anchor::Edge { channel, .. } = &table.anchor {
        holds.channels.push(Channel {
            name: channel.clone(),
            shown: CHANNEL.into(),
            ..Channel::default()
        });
    }
    let at = &table.anchor;
    let by = By::Shown;
    [
        holds.every(at, by),
        holds.many(at, 1, by),
        holds.many(at, 2, by),
    ]
}

#[cfg(feature = "annotations")]
#[derive(Serialize)]
struct Refused<'a> {
    refused: &'a str,
}

/// An alias of a decoded item, and the index it takes among the annotations.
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
