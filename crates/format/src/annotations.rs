//! Sidecar annotations: a hand-written TOML file beside a recording, and one JSON Lines file for
//! each generator that the TOML includes. `ANNOTATIONS.md` specifies both.
//!
//! `resolve` turns them into one list and checks it against the recording's header. It reports
//! every problem it finds, not only the first, so a page's build can show them all at once.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::header::{ChannelKind, ContentId, Declaration, DeclaredKind, Header};
use crate::model::Ratio;
use crate::record::check_source;
pub use crate::times::{ExactTicks, Time, exact_ticks, ticks};

pub mod analyses;
pub mod items;
pub mod overlays;
pub mod persistence;
pub mod roles;
pub mod view;
pub use analyses::{ANALYSES_AT_MOST, Analysis, Input};
pub use items::{Citation, Item, Pending, joined_label, joined_values};
pub use overlays::{Overlay, OverlayScale, OverlayTrace};
pub use persistence::{PaintFilter, Persistence, PersistenceTrace};
pub use roles::{Colour, Role};
pub use view::View;

pub const FORMAT: &str = "tickwave-annotations/1";

/// The latest minor version of `FORMAT` this reader knows. A file that names a later one,
/// `tickwave-annotations/1.<minor>`, may hold keys this reader doesn't, at its top level, in an
/// annotation, a role, a `measure`, `[view]`, a `[[decode]]` table, an `[[overlay]]` table or one
/// of its traces, a `[[persistence]]` table, its `paint` or one of its traces, and `measure`s of a
/// `what` it doesn't know, which it leaves out (ANNOTATIONS.md, "Versions").
const MINOR: u32 = 4;

/// The minor version a format names, `FORMAT` itself being minor 0: None for any other format.
pub(crate) fn minor(format: &str) -> Option<u32> {
    let rest = format.strip_prefix(FORMAT)?;
    if rest.is_empty() {
        return Some(0);
    }
    let digits = rest.strip_prefix('.')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// A file's `format` alone, read before the file is.
#[derive(Deserialize)]
struct FormatOnly {
    format: Option<String>,
}

fn newer(format: Option<FormatOnly>) -> bool {
    format
        .and_then(|f| f.format)
        .and_then(|f| minor(&f))
        .is_some_and(|m| m > MINOR)
}

const HAND_KEYS: [&str; 10] = [
    "format",
    "recording",
    "recording_id",
    "include",
    "role",
    "view",
    "decode",
    "overlay",
    "persistence",
    "annotation",
];
const HEAD_KEYS: [&str; 5] = ["format", "source", "version", "recording_id", "role"];
/// An annotation's keys, which `Entry` takes, and its `measure`'s, which `Measure` takes.
const ENTRY_KEYS: [&str; 11] = [
    "id", "ref", "start", "end", "channels", "label", "kind", "text", "paint", "measure", "values",
];
const MEASURE_KEYS: [&str; 2] = ["channel", "what"];

type Map = serde_json::Map<String, Value>;

/// What a reader leaves out of a file of a later minor version than it knows (ANNOTATIONS.md,
/// "Versions"), each named in `left` by where it sits: the top-level keys outside `top`, and the
/// keys it doesn't know of each annotation, role, `[view]`, `[[decode]]`, `[[overlay]]` and
/// `[[persistence]]` table the file holds, of each overlay's traces, and of each persistence
/// table's `paint` and traces.
fn known_file(file: &mut Map, top: &[&str], left: &mut BTreeSet<String>) {
    keep_known(file, top, "", left);
    if let Some(Value::Array(list)) = file.get_mut("annotation") {
        for a in list.iter_mut().filter_map(Value::as_object_mut) {
            known_entry(a, left);
        }
    }
    if let Some(Value::Array(list)) = file.get_mut("role") {
        for r in list.iter_mut().filter_map(Value::as_object_mut) {
            keep_known(r, &roles::KEYS, "role.", left);
        }
    }
    if let Some(Value::Array(list)) = file.get_mut("decode") {
        for t in list.iter_mut().filter_map(Value::as_object_mut) {
            keep_known(t, &analyses::KEYS, "decode.", left);
        }
    }
    if let Some(Value::Object(v)) = file.get_mut("view") {
        keep_known(v, &view::KEYS, "view.", left);
    }
    if let Some(Value::Array(list)) = file.get_mut("overlay") {
        for o in list.iter_mut().filter_map(Value::as_object_mut) {
            keep_known(o, &overlays::KEYS, "overlay.", left);
            if let Some(Value::Array(traces)) = o.get_mut("traces") {
                for t in traces.iter_mut().filter_map(Value::as_object_mut) {
                    keep_known(t, &overlays::TRACE_KEYS, "overlay.traces.", left);
                }
            }
        }
    }
    if let Some(Value::Array(list)) = file.get_mut("persistence") {
        for p in list.iter_mut().filter_map(Value::as_object_mut) {
            keep_known(p, &persistence::KEYS, "persistence.", left);
            if let Some(Value::Object(paint)) = p.get_mut("paint") {
                keep_known(paint, &persistence::PAINT_KEYS, "persistence.paint.", left);
            }
            if let Some(Value::Array(traces)) = p.get_mut("traces") {
                for t in traces.iter_mut().filter_map(Value::as_object_mut) {
                    keep_known(t, &persistence::TRACE_KEYS, "persistence.traces.", left);
                }
            }
        }
    }
}

/// As `known_file`, for one annotation's fields: and its `measure` where that names a `what` this
/// reader doesn't know.
fn known_entry(fields: &mut Map, left: &mut BTreeSet<String>) {
    keep_known(fields, &ENTRY_KEYS, "annotation.", left);
    let Some(Value::Object(m)) = fields.get_mut("measure") else {
        return;
    };
    keep_known(m, &MEASURE_KEYS, "annotation.measure.", left);
    if let Some(Value::String(what)) = m.get("what")
        && serde_json::from_value::<MeasureKind>(Value::String(what.clone())).is_err()
    {
        left.insert(format!("annotation.measure.what {what:?}"));
        fields.remove("measure");
    }
}

/// Leaves out of `fields` each key outside `keys`, naming it in `left` after `at`. One function
/// for every table, so the reader holds one copy of `retain` for them all.
fn keep_known(fields: &mut Map, keys: &[&str], at: &str, left: &mut BTreeSet<String>) {
    fields.retain(|key, _| {
        keys.contains(&key.as_str()) || {
            left.insert(format!("{at}{key}"));
            false
        }
    });
}

/// `text` with each line ending in a line feed alone, so that a text over several lines reads the
/// same however its file writes them.
#[cfg(feature = "toml")]
pub(crate) fn lines(text: &str) -> std::borrow::Cow<'_, str> {
    match text.contains("\r\n") {
        true => text.replace("\r\n", "\n").into(),
        false => text.into(),
    }
}

/// The hand-written file, from its TOML. A file of a later minor version has what this reader
/// doesn't know left out first (`known_file`); any other is parsed as it stands, so an unknown key
/// in it is an error.
#[cfg(feature = "toml")]
fn hand_toml(hand: &str) -> Result<HandFile, String> {
    let hand = &lines(hand);
    let refused = |e: toml::de::Error| toml_refused(hand, &e);
    if newer(toml::from_str(hand).ok()) {
        let mut file = toml_map(toml::from_str(hand).map_err(refused)?)?;
        known_file(&mut file, &HAND_KEYS, &mut BTreeSet::new());
        return serde_json::from_value(Value::Object(file)).map_err(|e| lacking(&e.to_string()));
    }
    toml::from_str(hand).map_err(refused)
}

/// Why the TOML `text` was refused, on one line, the place before the reason. The error's own
/// words draw the line of the text between the two, and a list that shows a few lines of them ends
/// before the reason.
#[cfg(feature = "toml")]
fn toml_refused(text: &str, e: &toml::de::Error) -> String {
    let reason = lacking(&e.message().replace('\n', ", "));
    let span = e.span().unwrap_or_default();
    // What the whole file lacks has no place in it: its span starts where the file does.
    let before = match text.get(..span.start) {
        Some(before) if !before.is_empty() => before,
        _ => return reason,
    };
    let line = before.matches('\n').count() + 1;
    let column = before.chars().rev().take_while(|&c| c != '\n').count() + 1;
    // The words there, short ones, where the reason doesn't hold them: which key is given twice.
    let there = (text.get(span).and_then(|s| s.lines().next()))
        .filter(|s| !s.is_empty() && s.chars().count() <= 40 && !reason.contains(s));
    match there {
        Some(there) => format!("line {line}, column {column}, `{there}`: {reason}"),
        None => format!("line {line}, column {column}: {reason}"),
    }
}

/// `reason`, saying of a missing `recording_id` what it is and where to find it.
fn lacking(reason: &str) -> String {
    match reason {
        "missing field `recording_id`" => "missing field `recording_id`, its recording's id, \
                                           which `tickwave info` and a viewer's All details give"
            .into(),
        _ => reason.to_owned(),
    }
}

/// A TOML table as the JSON a page makes of it.
#[cfg(feature = "toml")]
fn toml_map(table: toml::Table) -> Result<Map, String> {
    match serde_json::to_value(table) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err("not a table".into()),
        Err(e) => Err(e.to_string()),
    }
}

/// As `hand_toml`, from the JSON a page made of the TOML. A problem gives no position: it would be
/// one in the JSON, which its author doesn't have.
fn hand_json(hand: &str) -> Result<HandFile, String> {
    known_json(hand, &HAND_KEYS).map_err(|e| {
        let text = e.to_string();
        let at = format!(" at line {} column {}", e.line(), e.column());
        lacking(text.strip_suffix(&at).unwrap_or(&text))
    })
}

/// A generator file's first line, as `hand_toml` reads the hand-written file.
fn head_json(first: &str) -> serde_json::Result<GeneratorHead> {
    once(first)?;
    known_json(first, &HEAD_KEYS)
}

/// Refuses a line of a generator's file in which an object names a key twice, whatever the
/// version, `values` included (FORMAT.md, "Annotations"): a parse into a map keeps the last.
fn once(line: &str) -> serde_json::Result<()> {
    match key_named_twice(line) {
        Some(key) => Err(serde::de::Error::custom(format!("names key {key:?} twice"))),
        None => Ok(()),
    }
}

/// The first key an object in `line` names twice; None for none, or for a line that isn't JSON,
/// whose parse says so.
pub fn key_named_twice(line: &str) -> Option<String> {
    crate::json::line_object(line).ok().flatten()
}

fn known_json<T: serde::de::DeserializeOwned>(text: &str, keys: &[&str]) -> serde_json::Result<T> {
    if newer(json(text).ok()) {
        let mut map: Map = json(text)?;
        known_file(&mut map, keys, &mut BTreeSet::new());
        return serde_json::from_value(Value::Object(map));
    }
    json(text)
}

/// What a reader leaves out of a sidecar of a later minor version than it knows: a note for the
/// hand-written file, and for each generator file, its first line and the lines `included` gives,
/// that holds what it doesn't know, naming each (ANNOTATIONS.md, "Versions"). They are not
/// problems: the rest reads as the file means it.
#[cfg(feature = "toml")]
pub fn notes(hand: &str, included: &[Included<'_>]) -> Vec<String> {
    let table: Option<toml::Table> = toml::from_str(hand).ok();
    let hand = table
        .and_then(|t| toml_map(t).ok())
        .and_then(|file| file_note("the TOML file", file, &HAND_KEYS));
    hand.into_iter().chain(head_notes(included)).collect()
}

/// As `notes`, with the hand-written file's TOML already parsed and written out as JSON.
pub fn notes_json(hand: &str, included: &[Included<'_>]) -> Vec<String> {
    json(hand)
        .ok()
        .and_then(|file| file_note("the TOML file", file, &HAND_KEYS))
        .into_iter()
        .chain(head_notes(included))
        .collect()
}

fn head_notes<'i>(included: &'i [Included<'_>]) -> impl Iterator<Item = String> + 'i {
    included.iter().filter_map(|inc| {
        let mut lines = inc.text.lines().filter(|l| !l.trim().is_empty());
        let mut head: Map = json(lines.next()?).ok()?;
        let format = later(&head)?;
        let mut left = BTreeSet::new();
        known_file(&mut head, &HEAD_KEYS, &mut left);
        for line in lines {
            if let Ok(mut fields) = json::<Map>(line) {
                known_entry(&mut fields, &mut left);
            }
        }
        note(inc.name, &format, &left)
    })
}

/// The note for `file`, the hand-written file or a generator file's first line, where it is of
/// a later minor version and holds what `known_file` leaves out.
fn file_note(what: &str, mut file: Map, top: &[&str]) -> Option<String> {
    let format = later(&file)?;
    let mut left = BTreeSet::new();
    known_file(&mut file, top, &mut left);
    note(what, &format, &left)
}

/// The note for the lines of generator file `name`, `text` the file or its first line alone, where
/// they held what `resolve_line` left out of them: `left`, as it names each. None where they held
/// nothing it left out.
pub fn lines_note(name: &str, text: &str, left: &BTreeSet<String>) -> Option<String> {
    let head = text.lines().find(|l| !l.trim().is_empty())?;
    let format = later(&json(head).ok()?)?;
    note(name, &format, left)
}

/// The format a file's top level names, where it is a later minor version than this reader's.
fn later(file: &Map) -> Option<String> {
    let format = file.get("format")?.as_str()?;
    minor(format)
        .is_some_and(|m| m > MINOR)
        .then(|| format.to_owned())
}

/// The later format of two files' top levels, where either names a later minor version than this
/// reader's: what a file takes that holds what both did.
pub fn later_of(a: &Map, b: &Map) -> Option<String> {
    let formats = [a, b].into_iter().filter_map(later);
    formats.max_by_key(|f| minor(f))
}

/// Whether a generator file's first line names a later minor version than this reader's, so that
/// its lines are read as `resolve_line` reads one with `later` set.
pub fn later_generator(text: &str) -> bool {
    text.lines()
        .find(|l| !l.trim().is_empty())
        .and_then(|first| json::<Map>(first).ok())
        .is_some_and(|head| later(&head).is_some())
}

fn note(what: &str, format: &str, left: &BTreeSet<String>) -> Option<String> {
    (!left.is_empty()).then(|| {
        let left: Vec<&str> = left.iter().map(String::as_str).collect();
        format!(
            "{what}: {format:?} is newer than this reader, which leaves out {}",
            left.join(", ")
        )
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measure {
    pub channel: String,
    pub what: MeasureKind,
}

/// What a measure reads from a channel's edges in a span (ANNOTATIONS.md, "Measures").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MeasureKind {
    Rate,
    Period,
    Duration,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    #[serde(rename = "ref")]
    target: Option<String>,
    start: Option<Time>,
    #[serde(default, deserialize_with = "end")]
    end: Option<Time>,
    channels: Option<Vec<String>>,
    label: Option<String>,
    kind: Option<String>,
    text: Option<String>,
    paint: Option<String>,
    measure: Option<Measure>,
    values: Option<BTreeMap<String, String>>,
}

/// An `end` given is a time: a null, which an annotation record can't hold, and which a TOML
/// float that isn't finite becomes as JSON, is refused rather than read as a point.
fn end<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Time>, D::Error> {
    Time::deserialize(d).map(Some)
}

/// Its keys are `HAND_KEYS`: a key added here goes there too, or a file of a later minor version
/// loses it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HandFile {
    format: String,
    recording: Option<String>,
    recording_id: ContentId,
    #[serde(default)]
    include: Vec<String>,
    /// Checked by `roles::declared`, which names a role in each problem.
    #[serde(default)]
    role: Vec<serde_json::Value>,
    /// Checked by `view::view`.
    view: Option<serde_json::Value>,
    /// Checked by `analyses::read`, which names a table in each problem.
    #[serde(default)]
    decode: Vec<serde_json::Value>,
    /// Checked by `overlays::read`, which names a table in each problem.
    #[serde(default)]
    overlay: Vec<serde_json::Value>,
    /// Checked by `persistence::read`, which names a table in each problem.
    #[serde(default)]
    persistence: Vec<serde_json::Value>,
    #[serde(default)]
    annotation: Vec<Entry>,
}

/// Its keys are `HEAD_KEYS`, as `HandFile`'s are `HAND_KEYS`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GeneratorHead {
    format: String,
    source: String,
    // Accepted for provenance; nothing reads it.
    #[allow(dead_code)]
    version: Option<String>,
    recording_id: ContentId,
    #[serde(default)]
    role: Vec<serde_json::Value>,
}

/// One annotation, resolved: times in ticks, a `ref` followed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    /// The full id: a hand-written id, or `<source>/<id>` for a generated one.
    pub id: String,
    /// The generator's name; None for a hand-written annotation.
    pub source: Option<String>,
    /// For a hand-written alias, the full id of the generated annotation it names.
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub start: i64,
    /// None for a point.
    pub end: Option<i64>,
    /// Empty means every channel.
    #[serde(default)]
    pub channels: Vec<String>,
    pub label: Option<String>,
    pub kind: Option<String>,
    pub text: Option<String>,
    pub paint: Option<String>,
    pub measure: Option<Measure>,
    /// Figures the annotation states, by name: each a decimal and its unit, as `"37.5 MHz"`, or
    /// a decimal alone for a count, as `"17"`.
    pub values: Option<BTreeMap<String, String>>,
}

/// A generator's file, as handed to `resolve`: the name the TOML includes it by, and its text.
pub struct Included<'a> {
    pub name: &'a str,
    pub text: &'a str,
}

/// Why a `values` entry is refused, if it is: its name must be lower-case letters, digits and
/// `_`, starting with a letter, and its value a decimal, then one space and a unit where it has
/// one, as `"37.5 MHz"`, or `"17"` for a count. A chart compares units as text, so micro is
/// U+00B5 alone, as in times, never Greek mu U+03BC.
fn check_value(name: &str, value: &str) -> Option<String> {
    let mut chars = name.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_lowercase())
        || !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Some(format!(
            "values: name {name:?} is not lower-case letters, digits and '_', starting with a letter"
        ));
    }
    let decimal = |s: &str| {
        let digits = s.strip_prefix('-').unwrap_or(s);
        let (whole, fraction) = match digits.split_once('.') {
            Some((w, f)) => (w, Some(f)),
            None => (digits, None),
        };
        let all_digits = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit());
        all_digits(whole) && fraction.is_none_or(all_digits)
    };
    let fits = match value.split_once(' ') {
        Some((number, unit)) => {
            decimal(number) && !unit.is_empty() && !unit.chars().any(char::is_whitespace)
        }
        None => decimal(value),
    };
    if !fits {
        return Some(format!(
            "values: {name} = {value:?} is not a decimal with one space and a unit where it has \
             one, as \"37.5 MHz\" or \"17\""
        ));
    }
    value.contains('\u{3bc}').then(|| {
        format!("values: {name} = {value:?} writes micro as Greek mu (U+03BC); use µ (U+00B5)")
    })
}

/// The problems with one annotation's id, paint and values.
fn field_problems(entry: &Entry, generated: bool) -> Vec<String> {
    let mut problems: Vec<String> = check_id(&entry.id, generated).into_iter().collect();
    if let Some(problem) = entry.paint.as_deref().and_then(roles::check_name) {
        problems.push(format!("paint: {problem}"));
    }
    for (name, value) in entry.values.iter().flatten() {
        problems.extend(check_value(name, value));
    }
    problems
}

const GENERATED_REF: &str = "only hand-written annotations take a ref";

/// What is wrong with a second file of generator `source`, whose first is `first`: a recording's
/// parts name their generator alone, so a bundle has room for one file of each.
pub(crate) fn two_files(source: &str, first: &str) -> String {
    format!("generator {source:?} has a file in the sidecar already, {first}")
}

/// The problems with where an annotation lies: its ticks against the recording's length, where
/// that is known, and its channels and measure against the recording's. `digital` says whether a
/// channel of that name is digital, None where there is none, and Some(None) for a kind this
/// version doesn't know, which a measure is not held to.
fn place_problems(
    start: i64,
    end: Option<i64>,
    channels: &[String],
    measure: Option<&Measure>,
    length: Option<i64>,
    digital: impl Fn(&str) -> Option<Option<bool>>,
) -> Vec<String> {
    let mut problems = Vec::new();
    let last = end.unwrap_or(start);
    // A span's end is exclusive, so it may sit at the length; a point may not.
    match length {
        Some(length) if start < 0 || start >= length || last > length => problems.push(format!(
            "ticks {start} to {last} fall outside the capture, 0..{length}"
        )),
        None if start < 0 => problems.push(format!("tick {start} lies before the capture")),
        _ => {}
    }
    if last < start {
        problems.push("ends before it starts".to_owned());
    }
    for c in channels {
        if digital(c).is_none() {
            problems.push(format!("no channel {c:?}"));
        }
    }
    if let Some(m) = measure {
        match digital(&m.channel) {
            None => problems.push(format!("measure: no channel {:?}", m.channel)),
            Some(Some(false)) => problems.push(format!(
                "measure: {:?} is analog; measures are taken from edges",
                m.channel
            )),
            Some(Some(true) | None) => {}
        }
        if end.is_none() {
            problems.push("measure needs a span, not a point".to_owned());
        }
    }
    problems
}

/// Generators' lines, held to what `resolve` asks of each before the recording's length is known,
/// as a writer takes them: the line's fields and their types, times in whole ticks, and a place on
/// the recording's channels. Ids are not held to be unique, which would mean holding every one: a
/// reader keeps the first of an id its generator gives twice (FORMAT.md, "Annotations"). A reader
/// drops a line that starts at or past the length and ends a span there, which keeps the rest.
pub struct Lines {
    /// Each channel's name, and whether it is digital.
    channels: BTreeMap<String, bool>,
    /// Whether a key or a `measure` this version doesn't know is carried rather than refused.
    carry: bool,
}

/// The keys and `measure`s a line held that this version doesn't know, which `Lines::carrying`
/// takes, each named as `known_entry` names it.
pub type Carried = BTreeSet<String>;

/// A note for each generator whose lines a tool carried what this version doesn't know of, naming
/// what it carried: `carried` by generator.
pub fn carried_notes(carried: &BTreeMap<String, Carried>) -> Vec<String> {
    carried
        .iter()
        .filter(|(_, keys)| !keys.is_empty())
        .map(|(source, keys)| {
            let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
            format!(
                "generator {source:?}: carried what this version doesn't know, {}",
                keys.join(", ")
            )
        })
        .collect()
}

impl Lines {
    pub fn new(channels: impl IntoIterator<Item = (String, bool)>) -> Self {
        Self {
            channels: channels.into_iter().collect(),
            carry: false,
        }
    }

    /// Lines on the channels `declaration` declares, its derived ones included.
    pub fn declared(declaration: &Declaration) -> Self {
        let stored = declaration.channels.iter().map(|c| {
            let digital = matches!(c.data, DeclaredKind::Digital { .. });
            (c.name.clone(), digital)
        });
        let derived = declaration.derived.iter().map(|d| (d.name.clone(), false));
        Self::new(stored.chain(derived))
    }

    /// Lines a tool carries from a recording it writes again (FORMAT.md, "Annotations"), which
    /// may come from a later minor version whose first line it hasn't read: a key or a `measure`
    /// this version doesn't know is carried and named, and the rest held to the rules.
    pub fn carrying(self) -> Self {
        Self {
            carry: true,
            ..self
        }
    }

    /// As `take`, for a line as its file's text gives it.
    pub fn take_line(&mut self, source: &str, line: &str) -> Result<Carried, String> {
        match once(line).and_then(|()| serde_json::from_str(line)) {
            Ok(fields) => self.take(source, &fields),
            Err(e) => Err(format!("annotation with no id: {e}")),
        }
    }

    /// As `take_line`, for a line of a generator's file rather than an annotation record: its
    /// times may be decimals with a unit, at `timebase`, as ANNOTATIONS.md allows a file's.
    pub fn take_file_line(
        &mut self,
        source: &str,
        line: &str,
        timebase: Ratio,
    ) -> Result<Carried, String> {
        match once(line).and_then(|()| serde_json::from_str(line)) {
            Ok(fields) => self.check(source, &fields, Some(timebase), self.carry),
            Err(e) => Err(format!("annotation with no id: {e}")),
        }
    }

    /// Takes generator `source`'s `line`, or says why it can't stand: `annotation "<id>": ...`,
    /// or `annotation with no id: ...`. What it carries is none unless these are `carrying`.
    pub fn take(&mut self, source: &str, line: &Map) -> Result<Carried, String> {
        self.check(source, line, None, self.carry)
    }

    /// `take`, carrying what this version doesn't know whether these are `carrying` or not: for a
    /// line of a generator's file whose first line names a later minor version.
    pub fn take_carried(&mut self, source: &str, line: &Map) -> Result<Carried, String> {
        self.check(source, line, None, true)
    }

    /// `take`, with times in ticks alone where `timebase` is None, or also as decimals with a
    /// unit at it.
    fn check(
        &mut self,
        source: &str,
        line: &Map,
        timebase: Option<Ratio>,
        carry: bool,
    ) -> Result<Carried, String> {
        let who = match line.get("id").and_then(|id| id.as_str()) {
            Some(id) => format!("annotation {id:?}"),
            None => "annotation with no id".to_owned(),
        };
        let refused = |problem: &str| Err(format!("{who}: {problem}"));
        if let Some(problem) = check_source(source) {
            return refused(&problem);
        }
        let mut carried = Carried::new();
        let mut known = line.clone();
        if carry {
            known_entry(&mut known, &mut carried);
        }
        let entry: Entry = match serde_json::from_value(Value::Object(known)) {
            Ok(entry) => entry,
            Err(e) => return refused(&e.to_string()),
        };
        let tick = |key: &'static str| {
            line.get(key)
                .map(|t| match (t.as_i64(), t.as_str(), timebase) {
                    (Some(t), ..) => Ok(t),
                    (None, Some(text), Some(timebase)) => {
                        ticks(&Time::Text(text.to_owned()), timebase)
                            .map_err(|e| format!("{key}: {e}"))
                    }
                    _ => Err(format!(
                        "{key} is not a whole tick count: a writer's times are axis ticks"
                    )),
                })
        };
        let (start, end) = match (tick("start"), tick("end").transpose()) {
            (Some(Ok(start)), Ok(end)) => (start, end),
            (None, _) => return refused("no start"),
            (Some(Err(why)), _) | (_, Err(why)) => return refused(&why),
        };
        let mut problems = field_problems(&entry, true);
        if entry.target.is_some() {
            problems.push(GENERATED_REF.to_owned());
        }
        problems.extend(place_problems(
            start,
            end,
            entry.channels.as_deref().unwrap_or_default(),
            entry.measure.as_ref(),
            None,
            |c| self.channels.get(c).map(|&d| Some(d)),
        ));
        if !problems.is_empty() {
            return refused(&problems.join("; "));
        }
        Ok(carried)
    }
}

/// Each of `header`'s channels by name, its derived ones included, as `place_problems` takes them.
fn edges_of(header: &Header) -> BTreeMap<&str, Option<bool>> {
    let stored = header.channels.iter().map(|c| {
        let digital = match c.data {
            ChannelKind::Digital { .. } => Some(true),
            ChannelKind::Analog { .. } => Some(false),
            ChannelKind::Other { .. } => None,
        };
        (c.name.as_str(), digital)
    });
    let derived = header
        .derived
        .iter()
        .map(|d| (d.name.as_str(), Some(false)));
    stored.chain(derived).collect()
}

fn check_id(id: &str, generated: bool) -> Option<String> {
    if id.is_empty() {
        return Some("an empty id".into());
    }
    if id.chars().any(char::is_whitespace) {
        return Some(format!("id {id:?} holds whitespace"));
    }
    if !generated && id.contains('/') {
        return Some(format!(
            "hand-written id {id:?} holds a '/', which only generated ids carry"
        ));
    }
    None
}

/// The generator a sidecar file is from, when its first line is a generator's head: a file a
/// merge carries, where a hand-written file's annotations stay behind.
pub fn generator_source(text: &str) -> Option<String> {
    let first = text.lines().find(|l| !l.trim().is_empty())?;
    let head = head_json(first).ok()?;
    minor(&head.format).map(|_| head.source)
}

/// The generator a bundled file's first line names, where that is a JSON object with a `format`,
/// whatever else it holds and whether or not it holds to the rules (`generator_source`).
pub fn source_named(text: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Named {
        #[serde(rename = "format")]
        _format: IgnoredAny,
        source: String,
    }
    let first: Named = json(text.lines().next()?).ok()?;
    Some(first.source)
}

/// The id a line of a generator's file gives, where it gives a string, whether or not the line
/// holds to the rules: a reader names what it leaves out by it.
pub fn line_id(line: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Line {
        id: Option<String>,
    }
    json::<Line>(line).ok()?.id
}

/// The generators whose files `included` holds, by name, in its order: names no `[[decode]]`
/// table's id may take.
pub fn generator_names(included: &[Included<'_>]) -> Vec<String> {
    (included.iter())
        .filter_map(|inc| generator_source(inc.text))
        .collect()
}

/// A generator file's first line's keys, as it gives them; None where it is no generator's file.
/// A merge carries them (ANNOTATIONS.md, "Merging").
pub fn generator_head_keys(text: &str) -> Option<Map> {
    generator_source(text)?;
    json(text.lines().find(|l| !l.trim().is_empty())?).ok()
}

/// The role tables a sidecar file's keys declare, unchecked, as a reader takes them: without what
/// this version doesn't know of a file of a later minor version. `roles::declared` holds them to
/// the schema.
pub fn role_tables(file: &Map) -> Vec<Value> {
    let Some(Value::Array(tables)) = file.get("role") else {
        return Vec::new();
    };
    let mut tables = tables.clone();
    if later(file).is_some() {
        for table in tables.iter_mut().filter_map(Value::as_object_mut) {
            keep_known(table, &roles::KEYS, "role.", &mut BTreeSet::new());
        }
    }
    tables
}

/// The role tables a generator's file declares in its first line, unchecked; none where that
/// line doesn't read. `roles::declared` holds them to the schema.
pub fn generator_roles(text: &str) -> Vec<serde_json::Value> {
    text.lines()
        .find(|l| !l.trim().is_empty())
        .and_then(|first| head_json(first).ok())
        .map(|head| head.role)
        .unwrap_or_default()
}

/// A sidecar's hand-written file among its files, by their names: its one TOML file. Where they
/// hold none, or more than one, how many they hold, as a sidecar bundled holds one.
pub fn hand_written<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<&'a str, usize> {
    let mut tomls = names.into_iter().filter(|n| n.ends_with(".toml"));
    match (tomls.next(), tomls.count()) {
        (Some(one), 0) => Ok(one),
        (first, rest) => Err(usize::from(first.is_some()) + rest),
    }
}

/// The files a hand-written file includes, in its order; None when its TOML doesn't read or its
/// `include` isn't a list of strings. Read through `toml_edit`, as the editor reads the file, so a
/// converter that bundles and edits sidecars carries one TOML parser.
#[cfg(feature = "toml")]
pub fn include_order(hand: &str) -> Option<Vec<String>> {
    let doc = toml_edit::Document::parse(hand).ok()?;
    match doc.as_table().get("include") {
        None => Some(Vec::new()),
        Some(item) => (item.as_array()?.iter())
            .map(|v| v.as_str().map(str::to_owned))
            .collect(),
    }
}

/// A hand-written file's keys, as the JSON a page makes of its TOML; None when that doesn't read.
/// Read through `toml_edit`, as `include_order` is.
#[cfg(feature = "toml")]
pub fn hand_keys(hand: &str) -> Option<Map> {
    let doc = toml_edit::Document::parse(hand).ok()?;
    Some(edit_table(doc.as_table()))
}

/// How many annotations a hand-written file holds; None when its TOML doesn't read or its
/// `annotation` isn't a list. Read through `toml_edit`, as `include_order` is.
#[cfg(feature = "toml")]
pub fn hand_written_count(hand: &str) -> Option<usize> {
    use toml_edit::{Item, Value};
    let doc = toml_edit::Document::parse(hand).ok()?;
    match doc.as_table().get("annotation") {
        None => Some(0),
        Some(Item::ArrayOfTables(a)) => Some(a.len()),
        Some(Item::Value(Value::Array(a))) => Some(a.len()),
        Some(_) => None,
    }
}

/// What a hand-written file holds of its own, for a tool that leaves the file out to name: each
/// annotation's id, then its tables, as `[view]` or `[[decode]]`. None of either where the file only
/// names its recording and what it includes, or where its TOML doesn't read.
#[cfg(feature = "toml")]
pub fn hand_written_holds(hand: &str) -> Vec<String> {
    use toml_edit::Item;
    let Ok(doc) = toml_edit::Document::parse(hand) else {
        return Vec::new();
    };
    let (mut ids, mut tables) = (Vec::new(), Vec::new());
    for (key, item) in doc.as_table() {
        match (key, item) {
            ("format" | "recording" | "recording_id" | "include", _) => {}
            ("annotation", Item::ArrayOfTables(list)) => {
                ids.extend(
                    list.iter()
                        .map(|a| match a.get("id").and_then(Item::as_str) {
                            Some(id) => id.to_owned(),
                            None => "one with no id".to_owned(),
                        }),
                );
            }
            (key, Item::ArrayOfTables(_)) => tables.push(format!("[[{key}]]")),
            (key, _) => tables.push(format!("[{key}]")),
        }
    }
    ids.into_iter().chain(tables).collect()
}

/// The roles a sidecar declares (ANNOTATIONS.md, "Roles"), `hand` its hand-written file's TOML and
/// `included` the files it includes, each whole or its first line alone: the first declaration
/// of each name, in sidecar order, and every problem with them, as `resolve` reports them.
#[cfg(feature = "toml")]
pub fn roles(hand: &str, included: &[Included<'_>]) -> (Vec<Role>, Vec<String>) {
    match hand_toml(hand) {
        Ok(file) => declared_in(&file, included),
        Err(e) => (Vec::new(), vec![format!("the TOML file: {e}")]),
    }
}

/// As `roles`, with the hand-written file's TOML already parsed and written out as JSON.
pub fn roles_json(hand: &str, included: &[Included<'_>]) -> (Vec<Role>, Vec<String>) {
    match hand_json(hand) {
        Ok(file) => declared_in(&file, included),
        Err(e) => (Vec::new(), vec![format!("the TOML file: {e}")]),
    }
}

/// A sidecar's stored view (ANNOTATIONS.md, "The stored view"), `hand` its hand-written file's
/// TOML, held to the recording's `header`: None where it has no `[view]`; every problem with it,
/// as `resolve` reports them.
#[cfg(feature = "toml")]
pub fn view(hand: &str, header: &Header) -> Result<Option<View>, Vec<String>> {
    match hand_toml(hand) {
        Ok(file) => file
            .view
            .as_ref()
            .map(|v| view::view(v, &file.format, header))
            .transpose(),
        Err(e) => Err(vec![format!("the TOML file: {e}")]),
    }
}

/// A sidecar's overlays (ANNOTATIONS.md, "Overlays"), `hand` its hand-written file's TOML, held
/// to the recording's `header`: those that hold to the rules, in the file's order, and every
/// problem with them, as `resolve` reports them. An overlay that breaks a rule is left out.
#[cfg(feature = "toml")]
pub fn overlays(hand: &str, header: &Header) -> (Vec<Overlay>, Vec<String>) {
    match hand_toml(hand) {
        Ok(file) => {
            let read = overlays_in(&file, header);
            (read.kept, read.problems)
        }
        Err(e) => (Vec::new(), vec![format!("the TOML file: {e}")]),
    }
}

/// As `overlays`, with the hand-written file's TOML already parsed and written out as JSON.
pub fn overlays_json(hand: &str, header: &Header) -> (Vec<Overlay>, Vec<String>) {
    match hand_json(hand) {
        Ok(file) => {
            let read = overlays_in(&file, header);
            (read.kept, read.problems)
        }
        Err(e) => (Vec::new(), vec![format!("the TOML file: {e}")]),
    }
}

/// A sidecar's persistence views (ANNOTATIONS.md, "Persistence"), `hand` its hand-written file's
/// TOML and `included` the files it includes, each whole or its first line alone, held to the
/// recording's `header`, the roles the sidecar declares and its analyses: the tables that hold to
/// the rules, in the file's order, and every problem with them, as `resolve` reports them. A table
/// that breaks a rule is left out. Whether a `span`'s `@<id>` names an annotation is `resolve`'s
/// to check, which reads every annotation.
#[cfg(feature = "toml")]
pub fn persistences(
    hand: &str,
    included: &[Included<'_>],
    header: &Header,
) -> (Vec<Persistence>, Vec<String>) {
    match hand_toml(hand) {
        Ok(file) => persistences_of(&file, included, header),
        Err(e) => (Vec::new(), vec![format!("the TOML file: {e}")]),
    }
}

/// As `persistences`, with the hand-written file's TOML already parsed and written out as JSON.
pub fn persistences_json(
    hand: &str,
    included: &[Included<'_>],
    header: &Header,
) -> (Vec<Persistence>, Vec<String>) {
    match hand_json(hand) {
        Ok(file) => persistences_of(&file, included, header),
        Err(e) => (Vec::new(), vec![format!("the TOML file: {e}")]),
    }
}

fn persistences_of(
    file: &HandFile,
    included: &[Included<'_>],
    header: &Header,
) -> (Vec<Persistence>, Vec<String>) {
    let heads: Vec<Vec<Value>> = included.iter().map(|i| generator_roles(i.text)).collect();
    let declared =
        roles::names(std::iter::once(&file.role[..]).chain(heads.iter().map(Vec::as_slice)));
    let tables = analyses_in(file, included, header);
    let read = persistences_in(file, &declared, header, &tables);
    (
        read.kept.into_iter().map(|(_, p)| p).collect(),
        read.problems,
    )
}

/// As `view`, with the hand-written file's TOML already parsed and written out as JSON.
pub fn view_json(hand: &str, header: &Header) -> Result<Option<View>, Vec<String>> {
    match hand_json(hand) {
        Ok(file) => file
            .view
            .as_ref()
            .map(|v| view::view(v, &file.format, header))
            .transpose(),
        Err(e) => Err(vec![format!("the TOML file: {e}")]),
    }
}

/// The analyses a sidecar runs over its recording (ANNOTATIONS.md, "Decoding"), `hand` its
/// hand-written file's TOML and `included` the files it includes, each whole or its first line
/// alone, held to the recording's `header`: the `[[decode]]` tables that hold to the rules, in the
/// file's order, and every problem with them, as `resolve` reports them. A table that breaks a
/// rule is left out, and so is each that reads it.
#[cfg(feature = "toml")]
pub fn analyses(
    hand: &str,
    included: &[Included<'_>],
    header: &Header,
) -> (Vec<Analysis>, Vec<String>) {
    match hand_toml(hand) {
        Ok(file) => {
            let read = analyses_in(&file, included, header);
            (read.kept, read.problems)
        }
        Err(e) => (Vec::new(), vec![format!("the TOML file: {e}")]),
    }
}

/// `tables` as a recipe file: their `[[decode]]` tables, in their order, as the `toml` crate
/// writes them.
#[cfg(feature = "toml")]
pub fn recipe_text(tables: &[Analysis]) -> Result<String, String> {
    #[derive(Serialize)]
    struct Recipe<'a> {
        decode: &'a [Analysis],
    }
    toml::to_string(&Recipe { decode: tables }).map_err(|e| format!("the recipe: {e}"))
}

/// A recipe file's analyses: `[[decode]]` tables and nothing else, each held to the rules a
/// hand-written file's are (ANNOTATIONS.md, "Decoding"), in the file's order; or every problem.
/// A recipe names no recording, so whether its channels exist is checked when it binds.
#[cfg(feature = "toml")]
pub fn recipe(text: &str) -> Result<Vec<Analysis>, Vec<String>> {
    let table: toml::Table = toml::from_str(text).map_err(|e| vec![format!("the recipe: {e}")])?;
    if let Some(k) = table.keys().find(|k| *k != "decode") {
        return Err(vec![format!(
            "the recipe holds [[decode]] tables and nothing else, not {k}"
        )]);
    }
    let file = toml_map(table).map_err(|e| vec![format!("the recipe: {e}")])?;
    recipe_tables(&file)
}

/// As `recipe`, the text parsed by `toml_edit`, as the annotation editor parses a sidecar, and
/// its document turned into the JSON a page makes of TOML: the editor reads a recipe without the
/// `toml` crate's parser.
#[cfg(feature = "edit")]
pub fn recipe_edited(text: &str) -> Result<Vec<Analysis>, Vec<String>> {
    let doc: toml_edit::Document<&str> =
        (toml_edit::Document::parse(text)).map_err(|e| vec![format!("the recipe: {e}")])?;
    let table = doc.as_table();
    if let Some((k, _)) = table.iter().find(|(k, _)| *k != "decode") {
        return Err(vec![format!(
            "the recipe holds [[decode]] tables and nothing else, not {k}"
        )]);
    }
    recipe_tables(&edit_table(table))
}

/// As `recipe_edited`, for tables a page holds as JSON, each an `Analysis` as it serializes: held
/// to the same rules. A label left to the decoder is null there, where a table leaves it out.
#[cfg(feature = "edit")]
pub fn recipe_json(tables: Vec<Value>) -> Result<Vec<Analysis>, Vec<String>> {
    let tables = (tables.into_iter())
        .map(|mut t| {
            if let Some(fields) = t.as_object_mut() {
                fields.retain(|_, v| !v.is_null());
            }
            t
        })
        .collect();
    recipe_tables(&Map::from_iter([(
        "decode".to_owned(),
        Value::Array(tables),
    )]))
}

/// A `toml_edit` table as the JSON the `toml` crate's table makes (`toml_map`): a date or a time
/// as that crate writes one, a float that isn't finite as null.
#[cfg(feature = "toml")]
fn edit_table(table: &toml_edit::Table) -> Map {
    use toml_edit::Item;
    let item = |i: &Item| match i {
        Item::None => None,
        Item::Value(v) => Some(edit_value(v)),
        Item::Table(t) => Some(Value::Object(edit_table(t))),
        Item::ArrayOfTables(a) => Some(Value::Array(
            a.iter().map(|t| Value::Object(edit_table(t))).collect(),
        )),
    };
    // Inserted one by one: a map collected from an iterator sorts it first, which is code of its
    // own in the convert module, the size this read is for.
    let mut out = Map::new();
    for (k, i) in table.iter() {
        if let Some(v) = item(i) {
            out.insert(k.to_owned(), v);
        }
    }
    out
}

#[cfg(feature = "toml")]
fn edit_value(v: &toml_edit::Value) -> Value {
    use toml_edit::Value as V;
    match v {
        V::String(s) => Value::String(s.value().clone()),
        V::Integer(i) => Value::from(*i.value()),
        V::Float(f) => serde_json::Number::from_f64(*f.value()).map_or(Value::Null, Value::Number),
        V::Boolean(b) => Value::Bool(*b.value()),
        V::Datetime(d) => {
            let mut m = Map::new();
            m.insert(
                "$__toml_private_datetime".into(),
                Value::String(d.value().to_string()),
            );
            Value::Object(m)
        }
        V::Array(a) => Value::Array(a.iter().map(edit_value).collect()),
        V::InlineTable(t) => {
            let mut out = Map::new();
            for (k, v) in t.iter() {
                out.insert(k.to_owned(), edit_value(v));
            }
            Value::Object(out)
        }
    }
}

/// A recipe's `[[decode]]` tables, from the JSON a page makes of its TOML.
#[cfg(any(feature = "toml", feature = "edit"))]
fn recipe_tables(file: &Map) -> Result<Vec<Analysis>, Vec<String>> {
    let tables = match file.get("decode") {
        None => return Ok(Vec::new()),
        Some(Value::Array(tables)) => tables,
        Some(_) => {
            return Err(vec![
                "the recipe: decode is an array of tables, [[decode]]".into(),
            ]);
        }
    };
    let read = analyses::read(tables, &[], |_| true);
    if read.problems.is_empty() {
        Ok(read.kept)
    } else {
        Err(read.problems)
    }
}

/// As `analyses`, with the hand-written file's TOML already parsed and written out as JSON.
pub fn analyses_json(
    hand: &str,
    included: &[Included<'_>],
    header: &Header,
) -> (Vec<Analysis>, Vec<String>) {
    match hand_json(hand) {
        Ok(file) => {
            let read = analyses_in(&file, included, header);
            (read.kept, read.problems)
        }
        Err(e) => (Vec::new(), vec![format!("the TOML file: {e}")]),
    }
}

/// `file`'s `[[decode]]` tables read against `header`'s channels and the names of the generators
/// `included` holds. A file of minor version 0 holds none: tables in one are a problem, and are not
/// read.
fn analyses_in(file: &HandFile, included: &[Included<'_>], header: &Header) -> analyses::Read {
    match minor(&file.format) {
        Some(0) if !file.decode.is_empty() => analyses::Read {
            problems: vec![format!(
                "the TOML file: [[decode]] needs format \"{FORMAT}.1\""
            )],
            ..analyses::Read::default()
        },
        Some(1..) => {
            let generators = generator_names(included);
            analyses::read(&file.decode, &generators, |c| {
                header.channels.iter().any(|h| h.name == c)
            })
        }
        _ => analyses::Read::default(),
    }
}

/// The overlays `file` declares (ANNOTATIONS.md, "Overlays"), held to `header`: those of a file of
/// minor version 2 or later. One of an earlier version holds none, and holding any is a problem.
fn overlays_in(file: &HandFile, header: &Header) -> overlays::Read {
    match minor(&file.format) {
        Some(0 | 1) if !file.overlay.is_empty() => overlays::Read {
            problems: vec![format!(
                "the TOML file: [[overlay]] needs format \"{FORMAT}.2\""
            )],
            ..overlays::Read::default()
        },
        Some(2..) => overlays::read(&file.overlay, header),
        _ => overlays::Read::default(),
    }
}

/// The persistence views `file` declares (ANNOTATIONS.md, "Persistence"), held to `header`, the
/// roles the sidecar declares, `declared`, and its analyses, `tables`: those of a file of minor
/// version 3 or later. One of an earlier version holds none, and holding any is a problem.
fn persistences_in(
    file: &HandFile,
    declared: &BTreeSet<&str>,
    header: &Header,
    tables: &analyses::Read,
) -> persistence::Read {
    if file.persistence.is_empty() {
        return persistence::Read::default();
    }
    match minor(&file.format) {
        Some(0..=2) => persistence::Read {
            problems: vec![format!(
                "the TOML file: [[persistence]] needs format \"{FORMAT}.3\""
            )],
            ..persistence::Read::default()
        },
        Some(3..) => {
            let sidecar = persistence::Sidecar {
                header,
                roles: declared,
                analyses: tables.kept.iter().map(|a| a.id.as_str()).collect(),
                left_out: &tables.left_out,
            };
            persistence::read(&file.persistence, &sidecar)
        }
        None => persistence::Read::default(),
    }
}

/// The roles `file` and the generator files' first lines declare, in sidecar order. A first line
/// that doesn't read declares none: `find` names its problem.
fn declared_in(file: &HandFile, included: &[Included<'_>]) -> (Vec<Role>, Vec<String>) {
    let heads: Vec<(&str, Vec<serde_json::Value>)> = in_include_order(&file.include, included)
        .into_iter()
        .filter_map(|inc| {
            let first = inc.text.lines().find(|l| !l.trim().is_empty())?;
            Some((inc.name, head_json(first).ok()?.role))
        })
        .collect();
    roles::declared(
        std::iter::once(("the TOML file", &file.role[..]))
            .chain(heads.iter().map(|(name, r)| (*name, &r[..]))),
    )
}

/// A sidecar that checks, resolved: its annotations, and its aliases of decoded items, which wait
/// for a decode (ANNOTATIONS.md, "Decoded items").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Checked {
    /// In sidecar order.
    pub annotations: Vec<Annotation>,
    /// Each with the index it takes in `annotations` once it is resolved and each before it is put
    /// in first: so in sidecar order.
    pub pending: Vec<(usize, Pending)>,
}

/// Resolves and checks a sidecar against the recording's header, and against the recording's
/// file name when the caller knows it. `hand` is the hand-written file's TOML. Returns the
/// annotations and the aliases of decoded items, or every problem found.
#[cfg(feature = "toml")]
pub fn resolve(
    hand: &str,
    included: &[Included<'_>],
    header: &Header,
    recording_file: Option<&str>,
) -> Result<Checked, Vec<String>> {
    match hand_toml(hand) {
        Ok(file) => resolve_file(file, included, header, recording_file),
        Err(e) => Err(vec![format!("the TOML file: {e}")]),
    }
}

/// Parses JSON text as bytes, as the header is parsed: the WASM module then carries one of
/// serde_json's readers rather than two.
fn json<'a, T: Deserialize<'a>>(text: &'a str) -> serde_json::Result<T> {
    serde_json::from_slice(text.as_bytes())
}

/// As `resolve`, with the hand-written file's TOML already parsed and written out as JSON.
pub fn resolve_json(
    hand: &str,
    included: &[Included<'_>],
    header: &Header,
    recording_file: Option<&str>,
) -> Result<Checked, Vec<String>> {
    match hand_json(hand) {
        Ok(file) => resolve_file(file, included, header, recording_file),
        Err(e) => Err(vec![format!("the TOML file: {e}")]),
    }
}

/// Where an entry came from, as a problem names it.
#[derive(Clone, Copy)]
enum At<'a> {
    /// The TOML file's annotation, counted from 1.
    Hand(usize),
    /// An included file's line, counted from 1.
    Line(&'a str, usize),
}

impl std::fmt::Display for At<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            At::Hand(n) => write!(f, "annotation {n}"),
            At::Line(name, n) => write!(f, "{name}, line {n}"),
        }
    }
}

/// Whom a problem found while resolving belongs to: one annotation, by its place in sidecar
/// order, an included file's lines, or the sidecar as a whole, which a reader still shows, or
/// `Refused`, where its hand-written file isn't one for this reader and this recording.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner<'a> {
    Entry(usize),
    File(&'a str),
    Sidecar,
    Refused,
}

/// A sidecar resolved as far as it goes: each annotation that resolved and each alias of a decoded
/// item, with its place in sidecar order and its file, the ids of the analyses the file declares
/// and leaves out, and every problem found, with whom it belongs to.
struct Found<'a> {
    annotations: Vec<(usize, At<'a>, Annotation)>,
    pending: Vec<(usize, At<'a>, Pending)>,
    analyses_left_out: BTreeSet<String>,
    problems: Vec<(Owner<'a>, String)>,
}

/// What a lenient reader keeps of a `Found`, each with its place in sidecar order, and why it
/// leaves out each alias whose target it leaves out.
struct Kept<'f> {
    annotations: Vec<(usize, &'f Annotation)>,
    pending: Vec<(usize, &'f Pending)>,
    problems: Vec<String>,
}

/// `pending`, each at its place in sidecar order, with that made the index it takes among the
/// annotations at places `kept` and the pending before it. Both are in sidecar order.
fn merged(
    kept: &[usize],
    pending: impl IntoIterator<Item = (usize, Pending)>,
) -> Vec<(usize, Pending)> {
    pending
        .into_iter()
        .enumerate()
        .map(|(before, (place, alias))| (kept.partition_point(|&k| k < place) + before, alias))
        .collect()
}

impl Found<'_> {
    /// What a lenient reader keeps: the annotations and aliases but the ones that break a rule, or
    /// whose file's first line does. A `ref` resolves only to an annotation the reader keeps, and
    /// cites only an item of an analysis it keeps, so it leaves out an alias of one it leaves out,
    /// and says why.
    fn kept(&self) -> Kept<'_> {
        let mut entries = BTreeSet::new();
        let mut files = BTreeSet::new();
        for (owner, _) in &self.problems {
            match owner {
                Owner::Entry(p) => {
                    entries.insert(*p);
                }
                Owner::File(name) => {
                    files.insert(*name);
                }
                Owner::Sidecar | Owner::Refused => {}
            }
        }
        let dropped = |p: usize, at: &At<'_>| {
            entries.contains(&p) || matches!(at, At::Line(file, _) if files.contains(file))
        };
        let kept_ids: BTreeSet<&str> = self
            .annotations
            .iter()
            .filter(|(p, at, a)| a.source.is_some() && !dropped(*p, at))
            .map(|(_, _, a)| a.id.as_str())
            .collect();
        let left_out: BTreeSet<&str> = self
            .annotations
            .iter()
            .filter(|(p, at, a)| a.source.is_some() && dropped(*p, at))
            .map(|(_, _, a)| a.id.as_str())
            .filter(|id| !kept_ids.contains(id))
            .collect();
        let mut problems = Vec::new();
        let kept = self
            .annotations
            .iter()
            .filter(|(p, at, a)| {
                if dropped(*p, at) {
                    return false;
                }
                match &a.target {
                    Some(t) if left_out.contains(t.as_str()) => {
                        problems.push(format!("{at}: ref {t:?} names an annotation left out"));
                        false
                    }
                    _ => true,
                }
            })
            .map(|(p, _, a)| (*p, a))
            .collect();
        let pending = self
            .pending
            .iter()
            .filter(|(p, at, alias)| {
                if dropped(*p, at) {
                    return false;
                }
                let analysis = alias.citation.split('/').next().unwrap_or_default();
                if self.analyses_left_out.contains(analysis) {
                    problems.push(format!(
                        "{at}: ref {:?} cites an item of analysis {analysis:?}, which is left out",
                        alias.citation
                    ));
                    return false;
                }
                true
            })
            .map(|(p, _, alias)| (*p, alias))
            .collect();
        Kept {
            annotations: kept,
            pending,
            problems,
        }
    }
}

fn resolve_file(
    file: HandFile,
    included: &[Included<'_>],
    header: &Header,
    recording_file: Option<&str>,
) -> Result<Checked, Vec<String>> {
    let found = find(file, included, header, recording_file, None);
    if !found.problems.is_empty() {
        return Err(found.problems.into_iter().map(|(_, p)| p).collect());
    }
    let places: Vec<usize> = found.annotations.iter().map(|(p, ..)| *p).collect();
    Ok(Checked {
        annotations: found.annotations.into_iter().map(|(.., a)| a).collect(),
        pending: merged(&places, found.pending.into_iter().map(|(p, _, a)| (p, a))),
    })
}

/// A sidecar resolved the way a reader shows one (ANNOTATIONS.md, "What a reader leaves out"): each
/// annotation that breaks a rule is left out, and so are an included file's lines where its first
/// line does, rather than the whole sidecar; the first of an id given twice stays. `problems` names
/// each.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resolved {
    pub annotations: Vec<Annotation>,
    /// The aliases of decoded items kept, each with its index, as `Checked`'s.
    pub pending: Vec<(usize, Pending)>,
    pub problems: Vec<String>,
    /// The hand-written file's TOML doesn't read, its format is another, or it is for another
    /// recording: a reader of a sidecar beside its recording shows none of it.
    pub refused: bool,
}

/// One line of generator `source`'s file resolved alone, as `resolve` resolves it: its fields,
/// times and place held to the recording's `header`, or every rule it breaks. What only the whole
/// sidecar says, an id given twice or a `ref`, it can't check: a reader that reads a few parts
/// of a recording's annotations resolves their lines this way. `later` says the generator's
/// file's first line names a later minor version (`later_generator`): what this version doesn't
/// know is then left out of the line, and named beside the annotation, as `lines_note` takes it.
pub fn resolve_line(
    source: &str,
    line: &str,
    header: &Header,
    later: bool,
) -> Result<(Annotation, BTreeSet<String>), Vec<String>> {
    LinesOf::new(header).resolve(source, line, later)
}

/// A recording whose generators' lines are resolved one after another, its channels read once.
pub struct LinesOf<'h> {
    header: &'h Header,
    channels: BTreeMap<&'h str, Option<bool>>,
}

impl<'h> LinesOf<'h> {
    pub fn new(header: &'h Header) -> Self {
        Self {
            header,
            channels: edges_of(header),
        }
    }

    /// As `resolve_line`.
    pub fn resolve(
        &self,
        source: &str,
        line: &str,
        later: bool,
    ) -> Result<(Annotation, BTreeSet<String>), Vec<String>> {
        resolve_on(self, source, line, later)
    }
}

fn resolve_on(
    LinesOf { header, channels }: &LinesOf<'_>,
    source: &str,
    line: &str,
    later: bool,
) -> Result<(Annotation, BTreeSet<String>), Vec<String>> {
    let mut left = BTreeSet::new();
    let entry = entry(line, later, &mut left).map_err(|e| vec![e.to_string()])?;
    let mut problems = field_problems(&entry, true);
    if entry.target.is_some() {
        problems.push(GENERATED_REF.to_owned());
    }
    let time = |t: &Option<Time>, key: &str| {
        t.as_ref()
            .map(|t| ticks(t, header.timebase).map_err(|e| format!("{key}: {e}")))
            .transpose()
    };
    let (start, end) = match (time(&entry.start, "start"), time(&entry.end, "end")) {
        (Ok(Some(start)), Ok(end)) => (start, end),
        (Ok(None), _) => return Err(vec!["no start".into()]),
        (Err(e), _) | (_, Err(e)) => return Err(vec![e]),
    };
    // Held to the length as a reader holds a part's lines (FORMAT.md, "Annotations").
    if start >= header.length {
        return Err(vec![format!(
            "starts at or past the length, {}",
            header.length
        )]);
    }
    let end = end.map(|e| e.min(header.length));
    let a = Annotation {
        id: format!("{source}/{}", entry.id),
        source: Some(source.to_owned()),
        target: None,
        start,
        end,
        channels: entry.channels.unwrap_or_default(),
        label: entry.label,
        kind: entry.kind,
        text: entry.text,
        paint: entry.paint,
        measure: entry.measure,
        values: entry.values,
    };
    problems.extend(place_problems(
        a.start,
        a.end,
        &a.channels,
        a.measure.as_ref(),
        Some(header.length),
        |c| channels.get(c).copied(),
    ));
    if problems.is_empty() {
        Ok((a, left))
    } else {
        Err(problems)
    }
}

/// One annotation's fields from its JSON text: of a file of a later minor version, `later`, with
/// what `known_entry` leaves out left out first, and named in `left`.
fn entry(line: &str, later: bool, left: &mut BTreeSet<String>) -> serde_json::Result<Entry> {
    once(line)?;
    if later {
        let mut fields: Map = json(line)?;
        known_entry(&mut fields, left);
        return serde_json::from_value(Value::Object(fields));
    }
    json(line)
}

/// A sidecar resolved apart from its generator files' lines, as a reader that reads those from a
/// recording's annotation parts resolves it, leaving out what breaks a rule as `resolve_lenient`
/// does: `included` the bundle's generator files, each its first line alone. Each `ref` is
/// followed through `targets`, the generated annotations by full id.
#[cfg(feature = "toml")]
pub fn resolve_apart<'a>(
    hand: &str,
    included: &[Included<'a>],
    header: &Header,
    targets: Targets<'_>,
) -> Apart<'a> {
    match hand_toml(hand) {
        Ok(file) => apart(file, included, header, targets),
        Err(e) => Apart {
            problems: vec![format!("the TOML file: {e}")],
            ..Apart::default()
        },
    }
}

/// As `resolve_apart`, with the hand-written file's TOML already parsed and written out as JSON.
pub fn resolve_apart_json<'a>(
    hand: &str,
    included: &[Included<'a>],
    header: &Header,
    targets: Targets<'_>,
) -> Apart<'a> {
    match hand_json(hand) {
        Ok(file) => apart(file, included, header, targets),
        Err(e) => Apart {
            problems: vec![format!("the TOML file: {e}")],
            ..Apart::default()
        },
    }
}

/// `included` in `include`'s order: those it doesn't list first, each in the order given, as a
/// stable sort by place in `include` would put them, without a sort's code for each caller.
pub fn in_include_order<'b, 'a>(
    include: &[String],
    included: &'b [Included<'a>],
) -> Vec<&'b Included<'a>> {
    let places: Vec<Option<usize>> = included
        .iter()
        .map(|inc| include.iter().position(|n| n == inc.name))
        .collect();
    let at = |place: Option<usize>| {
        included
            .iter()
            .zip(&places)
            .filter(move |(_, p)| **p == place)
            .map(|(inc, _)| inc)
    };
    let mut order: Vec<&Included<'a>> = at(None).collect();
    for k in 0..include.len() {
        order.extend(at(Some(k)));
    }
    order
}

fn apart<'a>(
    file: HandFile,
    included: &[Included<'a>],
    header: &Header,
    targets: Targets<'_>,
) -> Apart<'a> {
    let order = in_include_order(&file.include, included);
    let found = find(file, included, header, None, Some(targets));
    let Kept {
        annotations,
        pending,
        problems: left_out,
    } = found.kept();
    let annotations = annotations
        .into_iter()
        .map(|(p, a)| (p, a.clone()))
        .collect();
    let pending = pending.into_iter().map(|(p, a)| (p, a.clone())).collect();
    let dropped = |owner: Owner<'_>| found.problems.iter().any(|(o, _)| *o == owner);
    let files = order
        .into_iter()
        .map(|inc| (inc.name, !dropped(Owner::File(inc.name))))
        .collect();
    let mut problems: Vec<String> = found.problems.into_iter().map(|(_, p)| p).collect();
    problems.extend(left_out);
    Apart {
        annotations,
        pending,
        files,
        problems,
    }
}

/// `resolve_apart`'s answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Apart<'a> {
    /// The hand-written file's annotations kept, each with its place in it.
    pub annotations: Vec<(usize, Annotation)>,
    /// The hand-written file's aliases of decoded items kept, each with its place in it, as
    /// `annotations`'.
    pub pending: Vec<(usize, Pending)>,
    /// The included files in sidecar order, which puts their lines after the hand-written file's
    /// annotations, each with whether its lines are kept: not where its first line breaks a rule.
    pub files: Vec<(&'a str, bool)>,
    pub problems: Vec<String>,
}

/// As `resolve`, leaving out what breaks a rule rather than refusing the sidecar.
#[cfg(feature = "toml")]
pub fn resolve_lenient(
    hand: &str,
    included: &[Included<'_>],
    header: &Header,
    recording_file: Option<&str>,
) -> Resolved {
    match hand_toml(hand) {
        Ok(file) => leniently(file, included, header, recording_file),
        Err(e) => unread(e),
    }
}

/// As `resolve_lenient`, with the hand-written file's TOML already parsed and written out as JSON.
pub fn resolve_lenient_json(
    hand: &str,
    included: &[Included<'_>],
    header: &Header,
    recording_file: Option<&str>,
) -> Resolved {
    match hand_json(hand) {
        Ok(file) => leniently(file, included, header, recording_file),
        Err(e) => unread(e),
    }
}

fn unread(why: String) -> Resolved {
    Resolved {
        problems: vec![format!("the TOML file: {why}")],
        refused: true,
        ..Resolved::default()
    }
}

fn leniently(
    file: HandFile,
    included: &[Included<'_>],
    header: &Header,
    recording_file: Option<&str>,
) -> Resolved {
    let found = find(file, included, header, recording_file, None);
    let Kept {
        annotations,
        pending,
        problems: left_out,
    } = found.kept();
    let places: Vec<usize> = annotations.iter().map(|(p, _)| *p).collect();
    let pending = merged(&places, pending.into_iter().map(|(p, a)| (p, a.clone())));
    let annotations = annotations.into_iter().map(|(_, a)| a.clone()).collect();
    let refused = found.problems.iter().any(|(o, _)| *o == Owner::Refused);
    let mut problems: Vec<String> = found.problems.into_iter().map(|(_, p)| p).collect();
    problems.extend(left_out);
    Resolved {
        annotations,
        pending,
        problems,
        refused,
    }
}

/// The generated annotations a hand-written file's `ref` can name where its generator files are
/// read apart from it, as a reader of a few parts reads them: by full id.
pub type Targets<'t> = &'t dyn Fn(&str) -> Option<Annotation>;

fn find<'a>(
    file: HandFile,
    included: &[Included<'a>],
    header: &Header,
    recording_file: Option<&str>,
    elsewhere: Option<Targets<'_>>,
) -> Found<'a> {
    let mut problems: Vec<(Owner<'a>, String)> = Vec::new();
    let heads: Vec<Vec<serde_json::Value>> =
        included.iter().map(|i| generator_roles(i.text)).collect();
    let declared: BTreeSet<&str> =
        roles::names(std::iter::once(&file.role[..]).chain(heads.iter().map(Vec::as_slice)));
    let (tables, views) = check_head(
        &file,
        included,
        &declared,
        header,
        recording_file,
        &mut problems,
    );
    let item_refs = minor(&file.format).is_some_and(|m| m >= 1);
    let entries = gather_entries(
        file.annotation,
        &file.include,
        included,
        header,
        &mut problems,
    );
    let Taken {
        mut plain,
        refs,
        pending,
    } = take_entries(entries, header, &tables.declared, &declared, &mut problems);
    let followed = follow_refs(refs, &plain, elsewhere, item_refs, &mut problems);
    plain.extend(followed);
    check_places(&plain, header, &mut problems);
    for (k, view) in &views.kept {
        if let Some(persistence::SpanOf::Annotation { id }) = &view.span
            && !plain.iter().any(|(.., a)| a.id == *id)
            && !pending.iter().any(|(.., p)| p.id == *id)
            && !elsewhere.is_some_and(|find| find(id).is_some())
        {
            problems.push((
                Owner::Sidecar,
                format!(
                    "persistence {} ({:?}): span names no annotation {id:?}",
                    k + 1,
                    view.id
                ),
            ));
        }
    }
    plain.sort_by_key(|(position, ..)| *position);
    Found {
        annotations: plain,
        pending,
        analyses_left_out: tables.left_out,
        problems,
    }
}

/// The sidecar's own problems: its format, the recording it names, what it includes, its view, its
/// overlays, its analyses and its persistence views, which a reader keeps but for those that break
/// a rule, the roles the sidecar declares being `declared`. Gives the analyses and the persistence
/// views read.
fn check_head<'a>(
    file: &HandFile,
    included: &[Included<'a>],
    declared: &BTreeSet<&str>,
    header: &Header,
    recording_file: Option<&str>,
    problems: &mut Vec<(Owner<'a>, String)>,
) -> (analyses::Read, persistence::Read) {
    if minor(&file.format).is_none() {
        problems.push((
            Owner::Refused,
            format!(
                "the TOML file's format is {:?}, not {FORMAT:?}",
                file.format
            ),
        ));
    }
    if let (Some(named), Some(actual)) = (&file.recording, recording_file)
        && named != actual
    {
        problems.push((
            Owner::Sidecar,
            format!("the TOML file names {named:?}, not {actual:?}"),
        ));
    }
    if file.recording_id != header.content_id {
        problems.push((
            Owner::Refused,
            format!(
                "the TOML file is for {}, but the recording is {}",
                file.recording_id, header.content_id
            ),
        ));
    }
    for name in &file.include {
        if name.contains(['/', '\\']) || name == ".." || name == "." {
            problems.push((
                Owner::Sidecar,
                format!("{name}: an included file is named on its own, as it sits beside this one"),
            ));
        }
    }
    problems.extend(
        declared_in(file, included)
            .1
            .into_iter()
            .map(|p| (Owner::Sidecar, p)),
    );
    if let Some(Err(view_problems)) =
        (file.view.as_ref()).map(|v| view::view(v, &file.format, header))
    {
        problems.extend(view_problems.into_iter().map(|p| (Owner::Sidecar, p)));
    }
    // A reader leaves out an analysis, an overlay or a persistence view that breaks a rule, and
    // keeps the rest of the file.
    problems.extend((overlays_in(file, header).problems.into_iter()).map(|p| (Owner::Sidecar, p)));
    let mut tables = analyses_in(file, included, header);
    problems.extend(tables.problems.drain(..).map(|p| (Owner::Sidecar, p)));
    let mut views = persistences_in(file, declared, header, &tables);
    problems.extend(views.problems.drain(..).map(|p| (Owner::Sidecar, p)));
    let listed: BTreeSet<&str> = file.include.iter().map(String::as_str).collect();
    let given: BTreeSet<&str> = included.iter().map(|i| i.name).collect();
    for name in listed.difference(&given) {
        problems.push((Owner::Sidecar, format!("{name}: included but not provided")));
    }
    for name in given.difference(&listed) {
        problems.push((Owner::Sidecar, format!("{name}: provided but not included")));
    }
    (tables, views)
}

/// The entries in sidecar order, with where each comes from: the TOML file's annotations, then
/// each included file's lines in `include` order, each file's head checked.
fn gather_entries<'a>(
    annotation: Vec<Entry>,
    include: &[String],
    included: &[Included<'a>],
    header: &Header,
    problems: &mut Vec<(Owner<'a>, String)>,
) -> Vec<(Option<String>, Entry, At<'a>)> {
    // (source, entry, where it came from)
    let mut entries: Vec<(Option<String>, Entry, At<'a>)> = Vec::new();
    for (i, entry) in annotation.into_iter().enumerate() {
        entries.push((None, entry, At::Hand(i + 1)));
    }
    // Each generator's file, the first of it.
    let mut files: BTreeMap<String, &str> = BTreeMap::new();
    // Sidecar order: the TOML file's annotations, then each included file's in `include` order.
    for inc in in_include_order(include, included) {
        let mut lines = inc
            .text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty());
        let whole = Owner::File(inc.name);
        let Some((first_n, first)) = lines.next() else {
            problems.push((whole, format!("{}: empty", inc.name)));
            continue;
        };
        let head = match head_json(first) {
            Ok(head) => head,
            Err(e) => {
                problems.push((whole, format!("{}, line {}: {e}", inc.name, first_n + 1)));
                continue;
            }
        };
        if minor(&head.format).is_none() {
            problems.push((
                whole,
                format!("{}: format {:?}, not {FORMAT:?}", inc.name, head.format),
            ));
        }
        if head.recording_id != header.content_id {
            problems.push((
                whole,
                format!(
                    "{}: generated for {}, but the recording is {}",
                    inc.name, head.recording_id, header.content_id
                ),
            ));
        }
        if let Some(problem) = check_source(&head.source) {
            problems.push((whole, format!("{}: {problem}", inc.name)));
        }
        match files.get(&head.source) {
            Some(first) => problems.push((
                whole,
                format!("{}: {}", inc.name, two_files(&head.source, first)),
            )),
            None => {
                files.insert(head.source.clone(), inc.name);
            }
        }
        let later = minor(&head.format).is_some_and(|m| m > MINOR);
        for (n, line) in lines {
            match entry(line, later, &mut BTreeSet::new()) {
                Ok(entry) => {
                    entries.push((Some(head.source.clone()), entry, At::Line(inc.name, n + 1)))
                }
                // A line that doesn't read is no annotation: nothing of it is left to drop.
                Err(e) => problems.push((
                    Owner::Entry(usize::MAX),
                    format!("{}, line {}: {e}", inc.name, n + 1),
                )),
            }
        }
    }

    entries
}

/// The entries checked one by one, as plain annotations, refs to follow and aliases of decoded
/// items, each with its position in sidecar order.
struct Taken<'a> {
    plain: Vec<(usize, At<'a>, Annotation)>,
    refs: Vec<(usize, String, String, Entry, At<'a>)>,
    pending: Vec<(usize, At<'a>, Pending)>,
}

/// Each entry checked, and taken as a plain annotation, a ref to follow, or an alias of a decoded
/// item where its ref's first segment names an analysis of `analyses`; `declared` are the roles the
/// sidecar declares.
fn take_entries<'a>(
    entries: Vec<(Option<String>, Entry, At<'a>)>,
    header: &Header,
    analyses: &BTreeSet<String>,
    declared: &BTreeSet<&str>,
    problems: &mut Vec<(Owner<'a>, String)>,
) -> Taken<'a> {
    // Each undeclared name once, where it is first used: a generator that leaves one out paints
    // with it on line after line.
    let mut undeclared: BTreeSet<String> = BTreeSet::new();
    let mut seen = BTreeSet::new();
    // (position in sidecar order, where it came from, annotation)
    let mut plain = Vec::with_capacity(entries.len());
    let mut refs = Vec::new();
    let mut pending = Vec::new();
    for (position, (source, entry, at)) in entries.into_iter().enumerate() {
        let id = match &source {
            Some(s) => format!("{s}/{}", entry.id),
            None => entry.id.clone(),
        };
        let own = Owner::Entry(position);
        for problem in field_problems(&entry, source.is_some()) {
            problems.push((own, format!("{at}: {problem}")));
        }
        // A reader keeps the annotation and draws its channels as if it painted nothing, so the
        // problem is the sidecar's, not the annotation's.
        if let Some(paint) = &entry.paint
            && roles::check_name(paint).is_none()
            && !declared.contains(paint.as_str())
            && undeclared.insert(paint.clone())
        {
            problems.push((
                Owner::Sidecar,
                format!("{at}: paint {paint:?} names no role the sidecar declares"),
            ));
        }
        if !seen.insert(id.clone()) {
            problems.push((own, format!("{at}: id {id:?} is used twice")));
        }
        if let Some(target) = entry.target.clone() {
            if source.is_some() {
                problems.push((own, format!("{at}: {GENERATED_REF}")));
            }
            if entry.start.is_some() || entry.end.is_some() {
                problems.push((
                    own,
                    format!("{at}: a ref takes its span from its target; drop start and end"),
                ));
            }
            // No analysis takes a generator's name, so a first segment that names an analysis
            // makes the ref a citation.
            let analysis = target.split('/').next().unwrap_or_default();
            if source.is_none() && analyses.contains(analysis) {
                if let Err(why) = Citation::parse(&target) {
                    problems.push((own, format!("{at}: ref {target:?}: {why}")));
                }
                for (given, field, from) in [
                    (entry.channels.is_some(), "channels", "the item's channels"),
                    (
                        entry.measure.is_some(),
                        "measure",
                        "the measure the item's kind declares",
                    ),
                ] {
                    if given {
                        problems.push((
                            own,
                            format!("{at}: an alias of a decoded item takes {from}; drop {field}"),
                        ));
                    }
                }
                pending.push((
                    position,
                    at,
                    Pending {
                        id,
                        citation: target,
                        label: entry.label,
                        kind: entry.kind,
                        text: entry.text,
                        paint: entry.paint,
                        values: entry.values,
                    },
                ));
                continue;
            }
            refs.push((position, id, target, entry, at));
            continue;
        }
        let Some(start) = &entry.start else {
            problems.push((own, format!("{at}: no start")));
            continue;
        };
        let start = match ticks(start, header.timebase) {
            Ok(t) => t,
            Err(e) => {
                problems.push((own, format!("{at}: start: {e}")));
                continue;
            }
        };
        let end = match entry
            .end
            .as_ref()
            .map(|e| ticks(e, header.timebase))
            .transpose()
        {
            Ok(e) => e,
            Err(e) => {
                problems.push((own, format!("{at}: end: {e}")));
                continue;
            }
        };
        plain.push((
            position,
            at,
            Annotation {
                id,
                source,
                target: None,
                start,
                end,
                channels: entry.channels.unwrap_or_default(),
                label: entry.label,
                kind: entry.kind,
                text: entry.text,
                paint: entry.paint,
                measure: entry.measure,
                values: entry.values,
            },
        ));
    }
    Taken {
        plain,
        refs,
        pending,
    }
}

/// Each ref followed to the generated annotation it names, among `plain` or `elsewhere`; one that
/// names none is a problem.
fn follow_refs<'a>(
    refs: Vec<(usize, String, String, Entry, At<'a>)>,
    plain: &[(usize, At<'a>, Annotation)],
    elsewhere: Option<Targets<'_>>,
    item_refs: bool,
    problems: &mut Vec<(Owner<'a>, String)>,
) -> Vec<(usize, At<'a>, Annotation)> {
    // A ref names a generated annotation (ANNOTATIONS.md): a name for a decoder's find, not a
    // second name for a hand-written one.
    let by_id: BTreeMap<&str, &Annotation> = if refs.is_empty() {
        BTreeMap::new()
    } else {
        // The first of an id, which a reader keeps.
        let mut by_id = BTreeMap::new();
        for (_, _, a) in plain.iter().filter(|(_, _, a)| a.source.is_some()) {
            by_id.entry(a.id.as_str()).or_insert(a);
        }
        by_id
    };
    let mut followed = Vec::with_capacity(refs.len());
    for (position, id, target, entry, at) in refs {
        let found = elsewhere.and_then(|f| f(&target));
        let Some(t) = by_id.get(target.as_str()).copied().or(found.as_ref()) else {
            let hand = plain.iter().any(|(_, _, a)| a.id == target);
            problems.push((
                Owner::Entry(position),
                if hand {
                    format!(
                        "{at}: ref {target:?} names a hand-written annotation, not a generated one"
                    )
                } else if item_refs {
                    let first = target.split('/').next().unwrap_or_default();
                    format!(
                        "{at}: ref {target:?} does not resolve: no generated annotation has this \
                         id, and no [[decode]] table is {first:?}"
                    )
                } else {
                    format!("{at}: ref {target:?} does not resolve")
                },
            ));
            continue;
        };
        followed.push((
            position,
            at,
            Annotation {
                id,
                source: None,
                target: Some(target),
                start: t.start,
                end: t.end,
                channels: entry.channels.unwrap_or_else(|| t.channels.clone()),
                label: entry.label.or_else(|| t.label.clone()),
                kind: entry.kind.or_else(|| t.kind.clone()),
                text: entry.text.or_else(|| t.text.clone()),
                paint: entry.paint.or_else(|| t.paint.clone()),
                measure: entry.measure.or_else(|| t.measure.clone()),
                values: entry.values.or_else(|| t.values.clone()),
            },
        ));
    }
    followed
}

/// Where each annotation lies, against the recording's length and channels.
fn check_places<'a>(
    plain: &[(usize, At<'a>, Annotation)],
    header: &Header,
    problems: &mut Vec<(Owner<'a>, String)>,
) {
    let channels = edges_of(header);
    for (position, at, a) in plain {
        let place = place_problems(
            a.start,
            a.end,
            &a.channels,
            a.measure.as_ref(),
            Some(header.length),
            |c| channels.get(c).copied(),
        );
        problems.extend(
            place
                .into_iter()
                .map(|p| (Owner::Entry(*position), format!("{at}: {p}"))),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GS: Ratio = Ratio::whole(std::num::NonZeroU64::new(1_000_000_000).unwrap());

    fn text(s: &str) -> Time {
        Time::Text(s.into())
    }

    /// The fields a struct that denies unknown ones takes, as serde lists them refusing one.
    fn fields_of<T: serde::de::DeserializeOwned>() -> Vec<String> {
        let err = serde_json::from_str::<T>(r#"{"?":0}"#)
            .err()
            .unwrap()
            .to_string();
        // "expected `a` or `b`", or "expected one of `a`, `b`, `c`".
        let listed = err.split("expected ").nth(1).unwrap();
        let listed = listed.split(" at line").next().unwrap();
        listed
            .trim_start_matches("one of ")
            .split(", ")
            .flat_map(|f| f.split(" or "))
            .map(|f| f.trim_matches('`').to_owned())
            .collect()
    }

    /// What a reader keeps of a later minor version's annotation is what `Entry` and `Measure`
    /// take: a field added to either and not to its list would be left out of such a file.
    #[test]
    fn the_keys_a_later_version_keeps_are_the_fields_this_one_reads() {
        assert_eq!(fields_of::<Entry>(), ENTRY_KEYS);
        assert_eq!(fields_of::<Measure>(), MEASURE_KEYS);
        assert_eq!(fields_of::<HandFile>(), HAND_KEYS);
    }

    #[test]
    fn decimal_times_convert_exactly() {
        // By hand: 438.208327 ms at 1 ns a tick is 438,208,327 ticks.
        assert_eq!(ticks(&text("438.208327 ms"), GS), Ok(438_208_327));
        // 0.1 ms is 100,000 ticks; a float route gives 99,999.99... and truncation would be wrong.
        assert_eq!(ticks(&text("0.1ms"), GS), Ok(100_000));
        assert_eq!(ticks(&text("1.5 us"), GS), Ok(1_500));
        assert_eq!(ticks(&text("1.5 µs"), GS), Ok(1_500));
        assert_eq!(ticks(&text("2 s"), GS), Ok(2_000_000_000));
        // Half a tick rounds away from zero; less than half rounds down.
        assert_eq!(ticks(&text("0.5 ns"), GS), Ok(1));
        assert_eq!(ticks(&text("0.49 ns"), GS), Ok(0));
        assert_eq!(ticks(&text("-0.5 ns"), GS), Ok(-1));
        // At 100 kHz a tick is 10 us: 15 us is 1.5 ticks, so 2; 14 us is 1.4, so 1.
        assert_eq!(
            ticks(&text("15 us"), Ratio::new(100_000, 1).unwrap()),
            Ok(2)
        );
        assert_eq!(
            ticks(&text("14 us"), Ratio::new(100_000, 1).unwrap()),
            Ok(1)
        );
        // A ratio timebase: 3 ticks a microsecond as 3,000,000/1 and as 6,000,000/2 agree.
        assert_eq!(
            ticks(&text("7 us"), Ratio::new(6_000_000, 2).unwrap()),
            Ok(21)
        );
        assert_eq!(ticks(&Time::Ticks(42), GS), Ok(42));
    }

    #[test]
    fn bad_times_are_refused() {
        for bad in ["12", "12 minutes", "ms", "1.2.3 ms", "1e3 ns", "--1 ns"] {
            assert!(ticks(&text(bad), GS).is_err(), "{bad}");
        }
    }
}
