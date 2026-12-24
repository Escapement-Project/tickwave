//! Persistence views (ANNOTATIONS.md, "Persistence"): the hand-written file's `[[persistence]]`
//! tables, held to the recording, and the grammar of a table's anchor, of the window around each
//! occurrence and of the span its occurrences come from. The grammar is held to
//! testdata/view/persistence.json, whose rows hold `tickwave merge --anchor` too: its edge is
//! split as `edge_anchor` splits one.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::items::part_problem;
use super::overlays::{self, OverlayScale};
use super::roles::{self, Colour};
use crate::header::{ChannelKind, Header};
use crate::model::Ratio;
use crate::times::exact_ticks;

/// The longest id, label or kind a table gives, in bytes.
pub const TEXT_BYTES: usize = 200;
/// The most `[[persistence]]` tables a file holds.
pub const PERSISTENCES_AT_MOST: usize = 64;
/// The most traces a table gives.
pub const TRACES_AT_MOST: usize = 16;

/// A `[[persistence]]` table's keys, its `paint`'s and a trace's.
pub(crate) const KEYS: [&str; 8] = [
    "id", "label", "anchor", "around", "span", "paint", "scale", "traces",
];
pub(crate) const PAINT_KEYS: [&str; 2] = ["channel", "role"];
pub(crate) const TRACE_KEYS: [&str; 5] = ["channel", "series", "colour", "dash", "anchor"];

/// Keeps only the occurrences at whose tick `channel` is painted `role`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PaintFilter {
    pub channel: String,
    pub role: String,
}

/// One channel a table folds, and how it looks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PersistenceTrace {
    pub channel: String,
    pub series: Option<String>,
    pub colour: Option<Colour>,
    /// (dash, gap) pairs, in line widths; None where the table gives none.
    pub dash: Option<Vec<f64>>,
    /// Its own anchor, in place of the table's: for each run of a merged recording, say.
    pub anchor: Option<Anchor>,
}

/// A `[[persistence]]` table as a reader keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Persistence {
    pub id: String,
    pub label: Option<String>,
    pub anchor: Anchor,
    /// The window around each occurrence, in ticks from it: start <= 0 < end.
    pub around: (i64, i64),
    /// None: the whole recording.
    pub span: Option<SpanOf>,
    pub paint: Option<PaintFilter>,
    /// Given where two or more traces are analog or derived, and only then.
    pub scale: Option<OverlayScale>,
    /// One or more, in the table's order.
    pub traces: Vec<PersistenceTrace>,
}

/// What the tables are held to besides the recording's header: the roles the sidecar declares,
/// and the ids of the analyses it keeps and of those it leaves out.
pub(crate) struct Sidecar<'a> {
    pub header: &'a Header,
    pub roles: &'a BTreeSet<&'a str>,
    pub analyses: BTreeSet<&'a str>,
    pub left_out: &'a BTreeSet<String>,
}

/// The tables that hold to the rules, in the file's order, each with its place among the file's
/// tables, from 0; and every problem. One that breaks a rule is left out.
#[derive(Debug, Default)]
pub(crate) struct Read {
    pub kept: Vec<(usize, Persistence)>,
    pub problems: Vec<String>,
}

/// How a problem names table `k`, from 0: by its id where it gives one that reads.
fn which(k: usize, v: &Value) -> String {
    match (v.get("id").and_then(Value::as_str)).filter(|id| id.len() <= TEXT_BYTES) {
        Some(id) => format!("persistence {} ({id:?})", k + 1),
        None => format!("persistence {}", k + 1),
    }
}

/// The tables `tables` give, held to `sidecar`, as `Read` keeps them. Tables past
/// `PERSISTENCES_AT_MOST` are not read.
pub(crate) fn read(tables: &[Value], sidecar: &Sidecar<'_>) -> Read {
    let mut out = Read::default();
    if tables.len() > PERSISTENCES_AT_MOST {
        out.problems.push(format!(
            "the TOML file holds {} [[persistence]] tables, more than {PERSISTENCES_AT_MOST}",
            tables.len()
        ));
    }
    for (k, v) in tables.iter().take(PERSISTENCES_AT_MOST).enumerate() {
        let taken = |id: &str| out.kept.iter().any(|(_, p)| p.id == id);
        match table(v, sidecar, taken) {
            Ok(p) => out.kept.push((k, p)),
            Err(problems) => {
                let which = which(k, v);
                (out.problems).extend(problems.into_iter().map(|p| format!("{which}: {p}")));
            }
        }
    }
    out
}

/// What kind of channel `name` is, as a table holds a trace or an anchor to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind<'h> {
    Digital,
    /// Analog, with its unit.
    Analog(&'h str),
    /// Derived, with its unit.
    Derived(&'h str),
    /// A kind this version doesn't know, which a table is held to nothing of.
    Other,
}

fn kind<'h>(header: &'h Header, name: &str) -> Option<Kind<'h>> {
    if let Some(c) = header.channels.iter().find(|c| c.name == name) {
        return Some(match &c.data {
            ChannelKind::Digital { .. } => Kind::Digital,
            ChannelKind::Analog { unit, .. } => Kind::Analog(unit),
            ChannelKind::Other { .. } => Kind::Other,
        });
    }
    (header.derived.iter())
        .find(|d| d.name == name)
        .map(|d| Kind::Derived(&d.unit))
}

/// Why `anchor` can't stand against the recording and the sidecar's analyses, where it can't.
/// An analysis's kinds, as its decoder declares them, are held to it when the analysis binds.
fn anchor_problem(anchor: &Anchor, sidecar: &Sidecar<'_>) -> Option<String> {
    match anchor {
        Anchor::Edge { channel, .. } => match kind(sidecar.header, channel) {
            Some(Kind::Digital | Kind::Other) => None,
            Some(Kind::Analog(_)) => Some(format!(
                "{channel:?} is analog, and an edge anchor is a digital channel's"
            )),
            Some(Kind::Derived(_)) => Some(format!(
                "{channel:?} is a derived channel, and an edge anchor is a digital channel's"
            )),
            None => Some(format!("no channel {channel:?}")),
        },
        Anchor::Decoded { analysis, kind: k } => {
            if sidecar.analyses.contains(analysis.as_str()) {
                return None;
            }
            if sidecar.left_out.contains(analysis) {
                return Some(format!("names analysis {analysis:?}, which is left out"));
            }
            let named = format!("{analysis}/{k}");
            Some(match kind(sidecar.header, &named) {
                Some(_) => format!(
                    "no analysis {analysis:?}; {named:?} is a channel, and an edge anchor ends in \
                     :rise, :fall or :edge"
                ),
                None => format!("no analysis {analysis:?}"),
            })
        }
        Anchor::Kind { .. } => None,
    }
}

/// The anchor `fields` give, read and held to the recording; None where they give none.
fn anchor_field(
    fields: &serde_json::Map<String, Value>,
    sidecar: &Sidecar<'_>,
) -> Result<Option<Anchor>, String> {
    let text = match fields.get("anchor") {
        None => return Ok(None),
        Some(Value::String(t)) => t,
        Some(_) => return Err("anchor is text".into()),
    };
    let anchor = Anchor::parse(text).map_err(|e| format!("anchor {e}"))?;
    match anchor_problem(&anchor, sidecar) {
        Some(problem) => Err(format!("anchor {text:?}: {problem}")),
        None => Ok(Some(anchor)),
    }
}

/// One trace, as the table gives it, with its channel's kind, or why it doesn't hold.
fn trace<'h>(v: &Value, sidecar: &Sidecar<'h>) -> Result<(PersistenceTrace, Kind<'h>), String> {
    let Some(fields) = v.as_object() else {
        return Err("a trace is a table".into());
    };
    if let Some(key) = fields.keys().find(|k| !TRACE_KEYS.contains(&k.as_str())) {
        return Err(format!(
            "a trace: unknown field {key:?}; a trace takes channel, series, colour, dash and \
             anchor"
        ));
    }
    let channel = overlays::trace_channel(fields)?;
    let Some(of) = kind(sidecar.header, &channel) else {
        return Err(format!("no channel {channel:?}"));
    };
    let (series, colour, dash) = overlays::look(fields, &channel)?;
    let anchor = anchor_field(fields, sidecar).map_err(|e| format!("{channel:?}: {e}"))?;
    let t = PersistenceTrace {
        channel,
        series,
        colour,
        dash,
        anchor,
    };
    Ok((t, of))
}

/// A text field of `fields` held to `TEXT_BYTES`: None where they give none.
fn text_field(
    fields: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<String>, String> {
    match fields.get(key) {
        None => Ok(None),
        Some(Value::String(t)) if t.len() <= TEXT_BYTES => Ok(Some(t.clone())),
        Some(Value::String(_)) => Err(format!("{key} is longer than {TEXT_BYTES} bytes")),
        Some(_) => Err(format!("{key} is not text")),
    }
}

/// One table, as the file gives it, or every problem with it. `taken` says whether a table kept
/// before this one gives an id.
fn table(
    v: &Value,
    sidecar: &Sidecar<'_>,
    taken: impl Fn(&str) -> bool,
) -> Result<Persistence, Vec<String>> {
    let Some(fields) = v.as_object() else {
        return Err(vec!["not a table".into()]);
    };
    let mut problems = Vec::new();
    if let Some(key) = fields.keys().find(|k| !KEYS.contains(&k.as_str())) {
        problems.push(format!(
            "unknown field {key:?}; a persistence table takes id, label, anchor, around, span, \
             paint, scale and traces"
        ));
    }
    let id = match text_field(fields, "id") {
        Ok(Some(id)) => {
            let problem = if id.is_empty() {
                Some("an empty id".to_owned())
            } else if id.chars().any(char::is_whitespace) {
                Some(format!("id {id:?} holds whitespace"))
            } else if id.contains('/') {
                Some(format!("id {id:?} holds a '/'"))
            } else {
                taken(&id).then(|| "id is used twice".to_owned())
            };
            problems.extend(problem);
            Some(id)
        }
        Ok(None) => {
            problems.push("id is missing".into());
            None
        }
        Err(e) => {
            problems.push(e);
            None
        }
    };
    let label = text_field(fields, "label").unwrap_or_else(|e| {
        problems.push(e);
        None
    });
    let anchor = match anchor_field(fields, sidecar) {
        Ok(Some(a)) => Some(a),
        Ok(None) => {
            problems.push("anchor is missing".into());
            None
        }
        Err(e) => {
            problems.push(e);
            None
        }
    };
    let timebase = sidecar.header.timebase;
    let around = match fields.get("around") {
        Some(Value::String(t)) => around(t, timebase)
            .map_err(|e| problems.push(format!("around {e}")))
            .ok(),
        Some(_) => {
            problems.push("around is text, START..END".into());
            None
        }
        None => {
            problems.push("around is missing".into());
            None
        }
    };
    let span = match fields.get("span") {
        None => None,
        Some(Value::String(t)) => span(t, timebase, sidecar.header.length)
            .map_err(|e| problems.push(format!("span {e}")))
            .ok(),
        Some(_) => {
            problems.push("span is text, START..END or @<id>".into());
            None
        }
    };
    let paint = match fields.get("paint") {
        None => None,
        Some(p) => paint(p, sidecar)
            .map_err(|e| problems.push(format!("paint: {e}")))
            .ok(),
    };
    let mut traces: Vec<(PersistenceTrace, Kind<'_>)> = Vec::new();
    // Whether every trace read: the scale is held to their count only then.
    let mut whole = false;
    match fields.get("traces") {
        Some(Value::Array(list)) if list.is_empty() => {
            problems.push("traces names no channel".into());
        }
        Some(Value::Array(list)) if list.len() > TRACES_AT_MOST => {
            problems.push(format!(
                "traces names {} channels, more than {TRACES_AT_MOST}",
                list.len()
            ));
        }
        Some(Value::Array(list)) => {
            whole = true;
            let mut analog = 0;
            // A trace without an anchor of its own is under the table's.
            let under = |t: &PersistenceTrace| t.anchor.as_ref().or(anchor.as_ref()).cloned();
            for t in list {
                match trace(t, sidecar) {
                    Ok((t, _))
                        if (traces.iter())
                            .any(|(u, _)| u.channel == t.channel && under(u) == under(&t)) =>
                    {
                        whole = false;
                        problems.push(format!("{:?} is named twice under one anchor", t.channel));
                    }
                    Ok((t, of)) => {
                        if matches!(of, Kind::Analog(_) | Kind::Derived(_)) {
                            analog += 1;
                            if analog > overlays::UNDASHED_AT_MOST && t.dash.is_none() {
                                problems.push(format!(
                                    "{:?}: an analog trace past the fourth needs a dash of its own",
                                    t.channel
                                ));
                            }
                        }
                        traces.push((t, of));
                    }
                    Err(p) => {
                        whole = false;
                        problems.push(p);
                    }
                }
            }
        }
        Some(_) => problems.push("traces is a list of tables".into()),
        None => problems.push("traces is missing".into()),
    }
    let units: Vec<(&str, &str)> = (traces.iter())
        .filter_map(|(t, of)| match of {
            Kind::Analog(u) | Kind::Derived(u) => Some((t.channel.as_str(), *u)),
            _ => None,
        })
        .collect();
    let scale = match fields.get("scale").map(Value::as_str) {
        None => None,
        Some(Some("shared")) => Some(OverlayScale::Shared),
        Some(Some("own")) => Some(OverlayScale::Own),
        Some(_) => {
            problems.push("scale is \"shared\" or \"own\"".into());
            None
        }
    };
    // A channel of a kind this version doesn't know may be analog to a later one, so it may make
    // up the two a scale needs.
    let unknown = traces.iter().filter(|(_, of)| *of == Kind::Other).count();
    match (whole, fields.contains_key("scale"), units.len()) {
        (true, true, n) if n + unknown < 2 => problems.push(format!(
            "scale is for two or more analog or derived traces, and this table has {n}"
        )),
        (true, false, 2..) => problems.push(
            "scale is missing: \"shared\" for one range over every analog trace, \"own\" for \
             one each"
                .into(),
        ),
        _ => {}
    }
    if scale == Some(OverlayScale::Shared)
        && let Some(&(first, unit)) = units.first()
        && let Some(&(other, theirs)) = units.iter().find(|(_, u)| *u != unit)
    {
        problems.push(format!(
            "a shared scale takes channels of one unit: {first:?} is in {unit:?}, {other:?} in \
             {theirs:?}"
        ));
    }
    match (id, anchor, around, problems.is_empty()) {
        (Some(id), Some(anchor), Some(around), true) => Ok(Persistence {
            id,
            label,
            anchor,
            around,
            span,
            paint,
            scale,
            traces: traces.into_iter().map(|(t, _)| t).collect(),
        }),
        _ => Err(problems),
    }
}

/// A table's `paint`, held to the recording and the roles. A role the sidecar doesn't declare
/// may be one a decoder of its analyses declares, which is held to the decoder when it binds.
fn paint(v: &Value, sidecar: &Sidecar<'_>) -> Result<PaintFilter, String> {
    let Some(fields) = v.as_object() else {
        return Err("a table, { channel, role }".into());
    };
    if let Some(key) = fields.keys().find(|k| !PAINT_KEYS.contains(&k.as_str())) {
        return Err(format!(
            "unknown field {key:?}; paint takes channel and role"
        ));
    }
    let field = |key: &str| match fields.get(key) {
        Some(Value::String(t)) => Ok(t.clone()),
        Some(_) => Err(format!("{key} is a name")),
        None => Err(format!("{key} is missing")),
    };
    let (channel, role) = (field("channel")?, field("role")?);
    match kind(sidecar.header, &channel) {
        None => return Err(format!("no channel {channel:?}")),
        Some(Kind::Derived(_)) => {
            return Err(format!(
                "{channel:?} is a derived channel, and a view's paint is another channel's"
            ));
        }
        Some(_) => {}
    }
    if let Some(problem) = roles::check_name(&role) {
        return Err(problem);
    }
    if !sidecar.roles.contains(role.as_str()) && sidecar.analyses.is_empty() {
        return Err(format!(
            "no role {role:?}: the sidecar declares none of that name, and runs no analysis \
             whose decoder could"
        ));
    }
    Ok(PaintFilter { channel, role })
}

/// A time a file gives lies within 2^53 ticks of 0 (ANNOTATIONS.md, "Times").
const TICKS_BELOW: u64 = 1 << 53;

/// Which edges of a digital channel an anchor takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Edge {
    /// `:rise`.
    Rise,
    /// `:fall`.
    Fall,
    /// `:edge`: rises and falls both.
    Either,
}

impl Edge {
    fn word(self) -> &'static str {
        match self {
            Edge::Rise => "rise",
            Edge::Fall => "fall",
            Edge::Either => "edge",
        }
    }
}

/// What a persistence view folds on. Each occurrence's tick becomes time zero.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "lowercase")]
#[non_exhaustive]
pub enum Anchor {
    /// `<channel>:rise`, `:fall` or `:edge`: every such edge of a digital channel.
    Edge { channel: String, edge: Edge },
    /// `<analysis>/<kind>`: the start of every decoded item of that kind.
    Decoded { analysis: String, kind: String },
    /// `#<kind>`: the start of every annotation of that kind.
    Kind { kind: String },
}

const SHAPE: &str =
    "an anchor is <channel>:rise, <channel>:fall or <channel>:edge; <analysis>/<kind>; or #<kind>";
const NO_AT: &str = "a persistence anchor takes no @<id> or @<time>; span narrows the occurrences";

impl Anchor {
    /// `text` as an anchor, or why it isn't one. `@` and `#` are read first, as `tickwave merge
    /// --anchor` reads its `@`, then an edge's word after the last colon, then `<analysis>/<kind>`.
    /// The caller checks that the recording has the channel, and the sidecar the analysis.
    pub fn parse(text: &str) -> Result<Self, String> {
        let refused = |why: &str| Err(format!("{text:?}: {why}"));
        if text.starts_with('@') {
            return refused(NO_AT);
        }
        if let Some(kind) = text.strip_prefix('#') {
            // An annotation's kind is a free word: nothing refuses its whitespace (ANNOTATIONS.md,
            // "Fields"), so an anchor on it doesn't either.
            if kind.is_empty() {
                return refused("a #<kind> anchor names a kind");
            }
            if let Some(why) = too_long(kind) {
                return refused(&why);
            }
            return Ok(Anchor::Kind { kind: kind.into() });
        }
        if let Some((channel, edge, at)) = edge_parts(text) {
            if at.is_some() {
                return refused(NO_AT);
            }
            if channel.is_empty() {
                return refused(
                    "an edge anchor names its channel before its :rise, :fall or :edge",
                );
            }
            return Ok(Anchor::Edge {
                channel: channel.into(),
                edge,
            });
        }
        let Some((analysis, kind)) = text.split_once('/') else {
            return refused(SHAPE);
        };
        for (what, part) in [("analysis", analysis), ("kind", kind)] {
            if let Some(problem) = part_problem(part) {
                return refused(&format!("its {what} {problem}"));
            }
        }
        if kind.contains('/') {
            return refused(
                "its kind holds a '/': an <analysis>/<kind> anchor names a kind, not an item",
            );
        }
        if let Some(why) = too_long(kind) {
            return refused(&why);
        }
        Ok(Anchor::Decoded {
            analysis: analysis.into(),
            kind: kind.into(),
        })
    }
}

fn too_long(kind: &str) -> Option<String> {
    (kind.len() > TEXT_BYTES).then(|| format!("its kind is longer than {TEXT_BYTES} bytes"))
}

/// The anchor as its grammar writes it: `parse` reads back each anchor it gave.
impl std::fmt::Display for Anchor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Anchor::Edge { channel, edge } => write!(f, "{channel}:{}", edge.word()),
            Anchor::Decoded { analysis, kind } => write!(f, "{analysis}/{kind}"),
            Anchor::Kind { kind } => write!(f, "#{kind}"),
        }
    }
}

/// `<channel>:<edge>`, split at the last colon as `tickwave merge --anchor` splits its edge, so a
/// channel's name may hold one, with the `@<time>` after it where it has one. `merge --anchor`
/// takes no `Either` and a persistence anchor no time, and each refuses what it doesn't take. The
/// time is the caller's to read.
pub fn edge_anchor(text: &str) -> Result<(&str, Edge, Option<&str>), String> {
    match edge_parts(text) {
        Some((channel, edge, at)) if !channel.is_empty() && at != Some("") => {
            Ok((channel, edge, at))
        }
        _ => Err(format!(
            "{text:?}: an edge is <channel>:rise, <channel>:fall or <channel>:edge, then @<time> \
             where it has one"
        )),
    }
}

/// The channel, edge and time `text` splits into where an edge's word follows its last colon,
/// none of them yet held to anything; None where no edge's word does.
fn edge_parts(text: &str) -> Option<(&str, Edge, Option<&str>)> {
    let (channel, rest) = text.rsplit_once(':')?;
    let (word, at) = match rest.split_once('@') {
        Some((word, at)) => (word, Some(at)),
        None => (rest, None),
    };
    let edge = match word {
        "rise" => Edge::Rise,
        "fall" => Edge::Fall,
        "edge" => Edge::Either,
        _ => return None,
    };
    Some((channel, edge, at))
}

/// The part of the recording a table's occurrences come from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "lowercase")]
#[non_exhaustive]
pub enum SpanOf {
    /// `START..END` in the recording's own time, in its ticks, `end` exclusive.
    Ticks { start: i64, end: i64 },
    /// `@<id>`: the extent of the annotation of that id.
    Annotation { id: String },
}

/// `START..END`'s times in ticks at `timebase`, each to the nearest tick (ANNOTATIONS.md,
/// "Times"); `shape` says what the text is where it holds no `..`. No time holds `..`, so the
/// first one splits them, and END may start with a decimal's point, as `.5ns` does.
fn range(text: &str, timebase: Ratio, shape: &str) -> Result<(i64, i64), String> {
    let refused = |why: String| format!("{text:?}: {why}");
    let (start, end) = text.split_once("..").ok_or_else(|| refused(shape.into()))?;
    let tick = |which: &str, time: &str| {
        let exact =
            exact_ticks(time, timebase).map_err(|e| refused(format!("its {which}: {e}")))?;
        (exact.rounded())
            .filter(|t| t.unsigned_abs() < TICKS_BELOW)
            .ok_or_else(|| refused(format!("its {which}: {:?}: out of range", time.trim())))
    };
    Ok((tick("start", start)?, tick("end", end)?))
}

/// `around`'s window in ticks from the occurrence, at `timebase`: it holds the occurrence, so
/// START is zero or less and END more, once each is a tick.
pub(crate) fn around(text: &str, timebase: Ratio) -> Result<(i64, i64), String> {
    let shape = "a window is START..END, each a time with its unit, such as -20ns..80ns";
    let (start, end) = range(text, timebase, shape)?;
    if start > 0 {
        return Err(format!(
            "{text:?}: starts after the occurrence, at tick {start} from it; START is zero or less"
        ));
    }
    if end <= 0 {
        return Err(format!(
            "{text:?}: ends at or before the occurrence, at tick {end} from it; END is after it"
        ));
    }
    Ok((start, end))
}

/// `span` in a recording `length` ticks long at `timebase`: `@<id>`, or `START..END` in its own
/// time, which lies in the capture and ends after it starts, as `[view]`'s span does.
pub(crate) fn span(text: &str, timebase: Ratio, length: i64) -> Result<SpanOf, String> {
    if let Some(id) = text.strip_prefix('@') {
        if id.is_empty() {
            return Err(format!(
                "{text:?}: @ names no annotation; give its id, @<id>"
            ));
        }
        if id.chars().any(char::is_whitespace) {
            return Err(format!("{text:?}: an annotation's id holds no whitespace"));
        }
        return Ok(SpanOf::Annotation { id: id.into() });
    }
    let shape = "a span is START..END, each a time with its unit, or @<id>";
    let (start, end) = range(text, timebase, shape)?;
    if start < 0 || end > length || start >= length {
        return Err(format!(
            "{text:?}: ticks {start} to {end} fall outside the capture, 0..{length}"
        ));
    }
    if end <= start {
        return Err(format!("{text:?}: ends at or before its start"));
    }
    Ok(SpanOf::Ticks { start, end })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{Value, json};

    use super::*;

    /// `got` held to a row's `expect` as testdata/view/README.md says: an object expected of an
    /// object names only the keys checked.
    fn matches(expect: &Value, got: &Value) -> bool {
        match (expect, got) {
            (Value::Object(e), Value::Object(g)) => {
                (e.iter()).all(|(k, v)| g.get(k).is_some_and(|w| matches(v, w)))
            }
            _ => expect == got,
        }
    }

    fn refused<T>(read: Result<T, String>, ok: impl FnOnce(T) -> Value) -> Value {
        read.map_or_else(|why| json!({ "refused": why }), ok)
    }

    fn timebase(v: &Value) -> Ratio {
        let n = |i: usize| v[i].as_u64().expect("a timebase is [num, den]");
        Ratio::new(n(0), n(1)).expect("a timebase above 0")
    }

    /// Every row of testdata/view/persistence.json that format reads: the edge both grammars
    /// split, a persistence anchor, a window and a span. The CLI's tests read the `anchor` rows,
    /// `tickwave merge --anchor`'s, and the view's its rows, paint, shade, words, readout, limits
    /// and folds.
    #[test]
    fn the_grammar_reads_as_its_shared_table_says() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/persistence.json"
        );
        let text = std::fs::read_to_string(path).expect("persistence.json");
        let table: Value = serde_json::from_str(&text).expect("persistence.json is JSON");
        let mut ran: BTreeMap<&str, usize> = BTreeMap::new();
        let mut wrong = Vec::new();
        for group in table["tests"].as_array().expect("tests") {
            for row in group["rows"].as_array().expect("rows") {
                let (f, args) = (row["fn"].as_str().expect("fn"), &row["args"]);
                // The CLI's `anchor` rows, and the view's rows, places, rule, paint, shade, words,
                // readout, limits and folds.
                let theirs = [
                    "anchor",
                    "rows",
                    "places",
                    "anchor_rule",
                    "pixels_at_most",
                    "fold_ratio",
                    "readout_words",
                    "paint_at",
                    "shade",
                    "key_words",
                    "unreadable_words",
                    "unavailable_words",
                    "reading_words",
                    "fold",
                    "waiting_words",
                ];
                if theirs.contains(&f) {
                    continue;
                }
                let text = args["text"].as_str().expect("text");
                let got = match f {
                    "edge_anchor" => refused(
                        edge_anchor(text),
                        |(channel, edge, at)| json!({ "channel": channel, "edge": edge, "at": at }),
                    ),
                    "Anchor::parse" => match Anchor::parse(text) {
                        Ok(a) => {
                            if a.to_string() != text {
                                wrong.push(format!("{text:?} writes back as {:?}", a.to_string()));
                            }
                            serde_json::to_value(a).expect("an anchor serialises")
                        }
                        Err(why) => json!({ "refused": why }),
                    },
                    "around" => refused(around(text, timebase(&args["timebase"])), |(s, e)| {
                        json!([s, e])
                    }),
                    "span" => {
                        let length = args["length"].as_i64().expect("a length");
                        refused(span(text, timebase(&args["timebase"]), length), |s| {
                            serde_json::to_value(s).expect("a span serialises")
                        })
                    }
                    other => panic!(
                        "{}: no function {other} in format, the CLI or the view",
                        group["name"]
                    ),
                };
                *ran.entry(f).or_default() += 1;
                if !matches(&row["expect"], &got) {
                    wrong.push(format!("{f}({text:?}): {got}, not {}", row["expect"]));
                }
            }
        }
        let all: usize = ran.values().sum();
        assert!(
            wrong.is_empty(),
            "{} of {all} rows:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
        for f in ["edge_anchor", "Anchor::parse", "around", "span"] {
            assert!(ran.get(f).is_some_and(|&n| n >= 10), "{f}: {ran:?}");
        }
    }

    /// An annotation's kind and an analysis's are held to `TEXT_BYTES` in bytes, not characters:
    /// 101 two-byte characters are 202 bytes.
    #[test]
    fn a_kind_is_held_to_two_hundred_bytes() {
        let most = "µ".repeat(TEXT_BYTES / 2);
        let over = format!("{most}µ");
        for text in [format!("#{most}"), format!("swd/{most}")] {
            assert!(Anchor::parse(&text).is_ok(), "{text}");
        }
        for text in [format!("#{over}"), format!("swd/{over}")] {
            let why = Anchor::parse(&text).unwrap_err();
            assert!(
                why.ends_with(": its kind is longer than 200 bytes"),
                "{why}"
            );
        }
    }
}
