//! Persistence views: the grammar of a `[[persistence]]` table's anchor, of the window around each
//! occurrence and of the span its occurrences come from. Held to testdata/view/persistence.json,
//! whose rows hold `tickwave merge --anchor` too: its edge is split as `edge_anchor` splits one.

use serde::{Deserialize, Serialize};

use super::items::part_problem;
use crate::model::Ratio;
use crate::times::exact_ticks;

/// The longest id, label or kind a table gives, in bytes.
pub const TEXT_BYTES: usize = 200;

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
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "no table's read calls it yet, only the tests")
)]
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
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "no table's read calls it yet, only the tests")
)]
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
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "no table's read calls it yet, only the tests")
)]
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
    /// `tickwave merge --anchor`'s.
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
                    "anchor" => continue,
                    other => panic!(
                        "{}: no function {other} in format or the CLI",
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
