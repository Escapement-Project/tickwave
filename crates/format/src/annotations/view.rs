//! A recording's stored view (ANNOTATIONS.md, "The stored view"): the hand-written file's
//! `[view]` table, the channels a view of the recording shows and the span it starts at where the
//! page or host gives neither, the trace's colour, the errors that are no news, and the decoders
//! hidden.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::analyses;
use super::persistence::Anchor;
use super::roles::{Colour, colour_field};
use super::{FORMAT, minor};
use crate::header::Header;
use crate::times::{Time, ticks};

/// The `[view]` table's keys.
pub(crate) const KEYS: [&str; 7] = [
    "channels",
    "start",
    "end",
    "colour",
    "expected",
    "expected_kinds",
    "hidden_decoders",
];

/// The most errors a table names as expected by what they say, the most kinds of them, and the most
/// decoders it hides.
pub const EXPECTED_AT_MOST: usize = 64;

/// The `[view]` table, held to the recording: its times in ticks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct View {
    /// The channels shown, in this order; None for every channel.
    pub channels: Option<Vec<String>>,
    /// The span a view starts at; None for the capture's start.
    pub start: Option<i64>,
    /// None for the capture's end. Exclusive.
    pub end: Option<i64>,
    /// The trace's colour, under a page's own.
    pub colour: Option<Colour>,
    /// What the errors say that a reader of the recording expects, which a view doesn't mark.
    #[serde(default)]
    pub expected: Vec<String>,
    /// The kinds of which a reader expects every error: each an analysis's id and the kind's name.
    #[serde(default)]
    pub expected_kinds: Vec<(String, String)>,
    /// The ids of the analyses that have no row until a reader brings it back.
    #[serde(default)]
    pub hidden_decoders: Vec<String>,
}

impl View {
    /// The channels shown, in this order; None for every channel.
    #[must_use]
    pub fn with_channels(mut self, channels: Option<Vec<String>>) -> Self {
        self.channels = channels;
        self
    }

    /// The span's start; None for the capture's.
    #[must_use]
    pub fn with_start(mut self, start: Option<i64>) -> Self {
        self.start = start;
        self
    }

    /// The span's end, exclusive; None for the capture's.
    #[must_use]
    pub fn with_end(mut self, end: Option<i64>) -> Self {
        self.end = end;
        self
    }

    /// The trace's colour.
    #[must_use]
    pub fn with_colour(mut self, colour: Option<Colour>) -> Self {
        self.colour = colour;
        self
    }

    /// The errors a reader expects, by what they say.
    #[must_use]
    pub fn with_expected(mut self, says: Vec<String>) -> Self {
        self.expected = says;
        self
    }

    /// The kinds of which a reader expects every error, each an analysis's id and the kind.
    #[must_use]
    pub fn with_expected_kinds(mut self, kinds: Vec<(String, String)>) -> Self {
        self.expected_kinds = kinds;
        self
    }

    /// The analyses without a row, by their ids.
    #[must_use]
    pub fn with_hidden_decoders(mut self, ids: Vec<String>) -> Self {
        self.hidden_decoders = ids;
        self
    }
}

/// The texts `fields` lists as `key`, each as `read` takes it, with every problem in `problems`.
fn listed<T>(
    fields: &Map<String, Value>,
    key: &str,
    read: impl Fn(&str) -> Result<T, String>,
    problems: &mut Vec<String>,
) -> Vec<T> {
    let list = match fields.get(key) {
        None => return vec![],
        Some(Value::Array(list)) if list.len() <= EXPECTED_AT_MOST => list,
        Some(Value::Array(list)) => {
            let n = list.len();
            problems.push(format!(
                "view: {key} lists {n}, more than {EXPECTED_AT_MOST}"
            ));
            return vec![];
        }
        Some(_) => {
            problems.push(format!("view: {key} is a list of texts"));
            return vec![];
        }
    };
    let mut out = Vec::new();
    for v in list {
        match v.as_str().map(&read) {
            Some(Ok(t)) => out.push(t),
            Some(Err(why)) => problems.push(format!("view: {key}: {why}")),
            None => problems.push(format!("view: {key} is a list of texts")),
        }
    }
    out
}

/// `expected`, `expected_kinds` and `hidden_decoders`, which a file has from version 1.4 on, into
/// `view`.
fn later(fields: &Map<String, Value>, format: &str, view: &mut View, problems: &mut Vec<String>) {
    if let Some(key) = (KEYS[4..].iter()).find(|k| fields.contains_key(**k))
        && minor(format).is_some_and(|m| m < 4)
    {
        problems.push(format!("view: {key} needs format \"{FORMAT}.4\""));
    }
    let says = |t: &str| match t {
        "" => Err("one says nothing".to_owned()),
        t => Ok(t.to_owned()),
    };
    let of_kind = |t: &str| match Anchor::parse(t) {
        Ok(Anchor::Decoded { analysis, kind }) => Ok((analysis, kind)),
        _ => Err(format!("{t:?} is not <analysis>/<kind>")),
    };
    let id = |t: &str| match analyses::check_id(t) {
        Some(why) => Err(why.to_owned()),
        None => Ok(t.to_owned()),
    };
    view.expected = listed(fields, "expected", says, problems);
    view.expected_kinds = listed(fields, "expected_kinds", of_kind, problems);
    view.hidden_decoders = listed(fields, "hidden_decoders", id, problems);
}

/// `[view]` as a hand-written file of `format` gives it, held to `header`, or every problem with it.
pub(crate) fn view(v: &Value, format: &str, header: &Header) -> Result<View, Vec<String>> {
    let Some(fields) = v.as_object() else {
        return Err(vec!["view: not a table".into()]);
    };
    let mut problems = Vec::new();
    if let Some(key) = fields.keys().find(|k| !KEYS.contains(&k.as_str())) {
        problems.push(format!(
            "view: unknown field {key:?}; a view takes channels, start, end, colour, expected, \
             expected_kinds and hidden_decoders"
        ));
    }
    let channels = match fields.get("channels") {
        None => None,
        Some(Value::Array(list)) => {
            let mut names: Vec<String> = Vec::new();
            for c in list {
                match c.as_str() {
                    Some(n) if names.iter().any(|m| m == n) => {
                        problems.push(format!("view: channel {n:?} is listed twice"));
                    }
                    Some(n)
                        if !header.channels.iter().any(|h| h.name == n)
                            && !header.derived.iter().any(|h| h.name == n) =>
                    {
                        problems.push(format!("view: no channel {n:?}"));
                    }
                    Some(n) => names.push(n.to_owned()),
                    None => problems.push("view: a channel is a name".into()),
                }
            }
            if list.is_empty() {
                problems.push("view: channels lists none; leave it out for every channel".into());
            }
            Some(names)
        }
        Some(_) => {
            problems.push("view: channels is a list of names".into());
            None
        }
    };
    let time = |key: &str, problems: &mut Vec<String>| {
        let t = fields.get(key)?;
        match serde_json::from_value::<Time>(t.clone())
            .map_err(|e| e.to_string())
            .and_then(|t| ticks(&t, header.timebase).map_err(|e| e.to_string()))
        {
            Ok(t) => Some(t),
            Err(e) => {
                problems.push(format!("view: {key}: {e}"));
                None
            }
        }
    };
    let start = time("start", &mut problems);
    let end = time("end", &mut problems);
    let (from, to) = (start.unwrap_or(0), end.unwrap_or(header.length));
    if from < 0 || to > header.length || from >= header.length {
        problems.push(format!(
            "view: ticks {from} to {to} fall outside the capture, 0..{}",
            header.length
        ));
    } else if to <= from {
        problems.push("view: ends before it starts".into());
    }
    let colour = fields.get("colour").and_then(|c| {
        let c = colour_field(c).map_err(|problem| problems.push(format!("view: {problem}")));
        c.ok()
    });
    let mut view = View {
        channels,
        start,
        end,
        colour,
        ..View::default()
    };
    later(fields, format, &mut view, &mut problems);
    if problems.is_empty() {
        Ok(view)
    } else {
        Err(problems)
    }
}
