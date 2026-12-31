//! A persistence view as a reader sets one up (ANNOTATIONS.md, "Persistence"): what a first one is
//! taken at, the rows and the window around each occurrence it opens with, what else it may be
//! taken at, the words of the sentence that says so, what a change makes of its table, and the
//! tables a file is left with. Held to testdata/view/persistence-setup.json.

use escapement_tickwave_view::format::annotations::persistence::{
    Edge, PERSISTENCES_AT_MOST, Persistence, PersistenceTrace, SpanOf, TRACES_AT_MOST,
};
use escapement_tickwave_view::format::annotations::roles::Colour;
use escapement_tickwave_view::format::annotations::{OverlayScale, overlays};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_interval;
use escapement_tickwave_words::{tr, tr_n};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::free_name;

mod views;

pub use escapement_tickwave_view::format::annotations::persistence::Anchor;
pub use views::{View, Views};

/// How many occurrences, from the first, say what is usual of them.
pub const USUAL_OF: usize = 4000;
/// How many usual times a view reaches before an occurrence, and after it.
const REACHES: (i64, i64) = (12, 24);
/// The furthest from an occurrence that a file's window goes.
const FURTHEST: i64 = (1 << 53) - 1;
/// What the names of a clock's port hold, in lower case.
const CLOCKS: [&str; 5] = ["scl", "sck", "tck", "clk", "clock"];

/// A channel of the recording, `shown` as the view names it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Channel {
    pub name: String,
    pub shown: String,
    /// Its whole name, where `shown` is a short one.
    #[serde(default)]
    pub whole: Option<String>,
    pub digital: bool,
    /// An analog or a derived channel's unit.
    pub unit: Option<String>,
    pub edges: u64,
}

/// The name of a channel to say: the one it's shown by, or the whole one, for what is read out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Shown,
    Whole,
}

impl Channel {
    pub fn called(&self, by: By) -> &str {
        match (&self.whole, by) {
            (Some(whole), By::Whole) => whole,
            _ => &self.shown,
        }
    }
}

/// A decoder that runs: `on` its ports, each with its channel's name, those of the decoder under
/// it all where it's stacked; `kinds` what it decodes, with how many of each there are so far.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Decoder {
    pub id: String,
    pub shown: String,
    pub on: Vec<(String, String)>,
    pub kinds: Vec<(String, u64)>,
}

/// The notes of a kind, and the channels they name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Noted {
    pub kind: String,
    pub count: u64,
    pub channels: Vec<String>,
}

/// What a recording holds that a persistence view may be of, each in the order the view lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Holds {
    pub channels: Vec<Channel>,
    pub decoders: Vec<Decoder>,
    pub noted: Vec<Noted>,
}

/// What is usual of what a view is taken at, in ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Usual {
    /// The time from one to the next.
    Between(i64),
    /// How long one lasts.
    Lasts(i64),
}

impl Usual {
    /// What is usual of `spans`, the first `USUAL_OF` occurrences' starts and lengths, in a
    /// recording `length` ticks long, which says it where they can't.
    pub fn of(spans: &[(i64, i64)], length: i64) -> Self {
        let middle = |mut l: Vec<i64>| {
            l.sort_unstable();
            l.get(l.len() / 2).copied().filter(|&m| m > 0)
        };
        if let Some(lasts) = middle(spans.iter().map(|&(_, l)| l).collect()) {
            return Self::Lasts(lasts);
        }
        let between = spans.windows(2).map(|w| w[1].0.saturating_sub(w[0].0));
        let one = || (length / 100).max(1);
        Self::Between(even(middle(between.collect()).unwrap_or_else(one)))
    }

    /// The window around each occurrence that a view opens with.
    pub fn around(self) -> (i64, i64) {
        let part = |of: i64, hundredths: i128| {
            let ticks = (i128::from(of) * hundredths + 50) / 100;
            ticks.min(FURTHEST.into()) as i64
        };
        match self {
            Self::Between(t) => (-part(t, 40), part(t, 160).max(1)),
            Self::Lasts(t) => (-part(t, 15), part(t, 105).max(1)),
        }
    }

    /// How far the window of a view that opened with `around` may reach.
    pub fn reach(self, around: (i64, i64)) -> (i64, i64) {
        let (Self::Between(t) | Self::Lasts(t)) = self;
        let times = |n: i64| t.saturating_mul(n).min(FURTHEST);
        (
            around.0.min(-times(REACHES.0)),
            around.1.max(times(REACHES.1)),
        )
    }
}

/// `n` to its first digit.
fn even(n: i64) -> i64 {
    let ten = 10i64.pow(n.max(1).ilog10());
    (n / ten + i64::from(n % ten >= ten - ten / 2)) * ten
}

/// Whether a file can hold `at`: a channel whose name starts with `#` has edges no anchor names.
fn writes(at: &Anchor) -> bool {
    Anchor::parse(&at.to_string()).is_ok_and(|read| read == *at)
}

/// `word` for more than one. A kind may be named for several already.
fn several(word: &str) -> String {
    let ends = |with: &[&str]| with.iter().any(|w| word.ends_with(w));
    match word {
        _ if ends(&["ss", "x", "ch", "sh"]) => format!("{word}es"),
        _ if ends(&["s"]) => word.into(),
        _ => format!("{word}s"),
    }
}

fn rise(channel: &str) -> Anchor {
    Anchor::Edge {
        channel: channel.into(),
        edge: Edge::Rise,
    }
}

/// A trace of `channel` as a file that says no more of it gives it.
fn trace(channel: &str) -> PersistenceTrace {
    serde_json::from_value(json!({ "channel": channel })).expect("a trace is its channel's name")
}

impl Holds {
    fn channel(&self, name: &str) -> Option<&Channel> {
        self.channels.iter().find(|c| c.name == name)
    }

    /// The channels whose edges a view may be taken at.
    pub fn wires(&self) -> impl Iterator<Item = &Channel> {
        (self.channels.iter()).filter(|c| c.digital && writes(&rise(&c.name)))
    }

    /// The kinds of what was decoded or noted that there are at least `least` of.
    fn kinds_of(&self, least: u64) -> Vec<Anchor> {
        let decoded = self.decoders.iter().flat_map(|d| {
            let enough = d.kinds.iter().filter(move |(_, n)| *n >= least);
            enough.map(|(kind, _)| Anchor::Decoded {
                analysis: d.id.clone(),
                kind: kind.clone(),
            })
        });
        let noted = self.noted.iter().filter(|n| n.count >= least);
        let noted = noted.map(|n| Anchor::Kind {
            kind: n.kind.clone(),
        });
        decoded.chain(noted).filter(writes).collect()
    }

    /// The kinds of what was decoded or noted that a view may be taken at: those there are several
    /// of.
    pub fn kinds(&self) -> Vec<Anchor> {
        self.kinds_of(2)
    }

    /// What a reader's first view is taken at: the rises of a decoder's clock, else of the wire with
    /// the most edges, else a kind. None where there is nothing to lay over itself.
    pub fn first(&self) -> Option<Anchor> {
        let clock = |port: &str| CLOCKS.iter().any(|c| port.to_lowercase().contains(c));
        let on = self.decoders.iter().flat_map(|d| &d.on);
        let clock = (on.filter(|(port, _)| clock(port)))
            .find_map(|(_, name)| self.wires().find(|w| w.name == *name));
        // The first of those with as many.
        let busiest = || {
            self.wires()
                .reduce(|a, b| if b.edges > a.edges { b } else { a })
        };
        (clock.or_else(busiest).map(|w| rise(&w.name)))
            .or_else(|| self.kinds_of(2).into_iter().next())
            .or_else(|| self.kinds_of(1).into_iter().next())
    }

    /// The rows a view taken at `at` opens with: its wire and the others of that wire's decoder; the
    /// decoder's wires; or the channels the notes name.
    pub fn rows(&self, at: &Anchor) -> Vec<String> {
        let of = |d: Option<&Decoder>| -> Vec<String> {
            d.map_or_else(Vec::new, |d| d.on.iter().map(|(_, c)| c.clone()).collect())
        };
        let mut rows = match at {
            Anchor::Edge { channel, .. } => {
                let mut on = self.decoders.iter();
                let mut rows = vec![channel.clone()];
                rows.extend(of(on.find(|d| d.on.iter().any(|(_, c)| c == channel))));
                rows
            }
            Anchor::Decoded { analysis, .. } => {
                of(self.decoders.iter().find(|d| d.id == *analysis))
            }
            Anchor::Kind { kind } => {
                let noted = self.noted.iter().find(|n| n.kind == *kind);
                noted.map_or_else(Vec::new, |n| n.channels.clone())
            }
            _ => Vec::new(),
        };
        rows.retain(|r| self.channel(r).is_some());
        if rows.is_empty() {
            let first = self.wires().next().or(self.channels.first());
            rows.extend(first.map(|c| c.name.clone()));
        }
        let mut seen = std::collections::BTreeSet::new();
        rows.retain(|r| seen.insert(r.clone()));
        rows.truncate(TRACES_AT_MOST);
        rows
    }

    fn shown<'a>(&'a self, name: &'a str, by: By) -> &'a str {
        self.channel(name).map_or(name, |c| c.called(by))
    }

    /// What `at` takes, one of it: "console byte", "\u{201c}write\u{201d} note", or a wire's name.
    fn one(&self, at: &Anchor, by: By) -> String {
        match at {
            Anchor::Edge { channel, .. } => self.shown(channel, by).into(),
            Anchor::Decoded { analysis, kind } => {
                let decoder = self.decoders.iter().find(|d| d.id == *analysis);
                format!("{} {kind}", decoder.map_or(analysis, |d| &d.shown))
            }
            Anchor::Kind { kind } => tr!("\u{201c}{kind}\u{201d} note", kind),
            _ => at.to_string(),
        }
    }

    /// What a view taken at `at` is at: "every rise of SCL", "every console byte".
    pub fn every(&self, at: &Anchor, by: By) -> String {
        let one = self.one(at, by);
        match at {
            Anchor::Edge {
                edge: Edge::Rise, ..
            } => tr!("every rise of {wire}", wire = one),
            Anchor::Edge {
                edge: Edge::Fall, ..
            } => tr!("every fall of {wire}", wire = one),
            Anchor::Edge { .. } => tr!("every change of {wire}", wire = one),
            _ => tr!("every {one}", one),
        }
    }

    /// What `n` of what `at` takes are called: "SCL rises", "console byte".
    pub fn many(&self, at: &Anchor, n: u64, by: By) -> String {
        let one = self.one(at, by);
        match at {
            Anchor::Edge { edge, .. } => match edge {
                Edge::Rise => tr_n!(n, "{wire} rise", "{wire} rises", wire = one),
                Edge::Fall => tr_n!(n, "{wire} fall", "{wire} falls", wire = one),
                _ => tr_n!(n, "{wire} change", "{wire} changes", wire = one),
            },
            Anchor::Kind { kind } if n != 1 => {
                tr_n!(
                    n,
                    "\u{201c}{kind}\u{201d} note",
                    "\u{201c}{kind}\u{201d} notes",
                    kind
                )
            }
            _ if n == 1 => one,
            Anchor::Decoded { .. } => several(&one),
            _ => format!("{one}s"),
        }
    }

    /// What a view is called: its table's label, else what it is taken at.
    pub fn named(&self, table: &Persistence, by: By) -> String {
        (table.label.clone()).unwrap_or_else(|| self.many(&table.anchor, 0, by))
    }

    /// What `table` says of its view that no control shows: its paint, a span it names by an id, and
    /// each trace under an anchor of its own.
    pub fn besides(&self, table: &Persistence, by: By) -> Option<String> {
        let paint = table.paint.as_ref();
        let paint = paint.map(|p| {
            let channel = self.shown(&p.channel, by);
            tr!("where {channel} is painted {role}", channel, role = p.role)
        });
        let within = match &table.span {
            Some(SpanOf::Annotation { id }) => Some(tr!("within \u{201c}{id}\u{201d}", id)),
            _ => None,
        };
        let own = table.traces.iter().filter_map(|t| {
            let every = self.every(t.anchor.as_ref()?, by);
            let channel = self.shown(&t.channel, by);
            Some(tr!("{channel} at {every}", channel, every))
        });
        let says: Vec<String> = paint.into_iter().chain(within).chain(own).collect();
        (!says.is_empty()).then(|| says.join(", "))
    }

    /// What a picture says that `table`'s view is, where there is nothing to press: "At every rise of
    /// SCL", after its label where it has one, and with what no control shows.
    pub fn said(&self, table: &Persistence, by: By) -> String {
        let every = self.every(&table.anchor, by);
        let at = match &table.label {
            Some(label) => tr!("{label}, at {every}", label, every),
            None => tr!("At {every}", every),
        };
        let besides = self.besides(table, by).map(|says| format!(", {says}"));
        at + &besides.unwrap_or_default()
    }

    /// A view taken at `at`, as the file holds it under an id that none of `views` has. None where a
    /// file holds no more.
    pub fn made(&self, at: &Anchor, usual: Usual, views: &[&str]) -> Option<Persistence> {
        if views.len() >= PERSISTENCES_AT_MOST {
            return None;
        }
        let table = serde_json::from_value(json!({
            "id": id_of(at, views),
            "anchor": at,
            "around": usual.around(),
            "traces": [],
        }));
        let table = table.expect("a table is its id, anchor, window and traces");
        Some(self.laid(table, self.rows(at)))
    }

    /// `table` taken at `at` instead. Another edge of its wire keeps its rows and its window; all
    /// else takes them anew, but a trace under an anchor of its own stays.
    pub fn taken_at(&self, table: &Persistence, at: &Anchor, usual: Usual) -> Persistence {
        let mut table = table.clone();
        let wire = |a: &Anchor| match a {
            Anchor::Edge { channel, .. } => Some(channel.clone()),
            _ => None,
        };
        let same = wire(&table.anchor).is_some_and(|w| wire(at) == Some(w));
        table.anchor = at.clone();
        if same {
            return self.settled(table);
        }
        table.around = usual.around();
        self.laid(table, self.rows(at))
    }

    /// `table` with `rows` for the traces under its own anchor.
    fn laid(&self, mut table: Persistence, rows: Vec<String>) -> Persistence {
        let own: Vec<_> = table
            .traces
            .drain(..)
            .filter(|t| t.anchor.is_some())
            .collect();
        table.traces = rows.iter().map(|r| trace(r)).collect();
        table
            .traces
            .truncate(TRACES_AT_MOST - own.len().min(TRACES_AT_MOST - 1));
        table.traces.extend(own);
        self.settled(table)
    }

    /// `table` with a row of `channel` under the others. None where it has one, or no room.
    pub fn with_row(&self, table: &Persistence, channel: &str) -> Option<Persistence> {
        let has = (table.traces.iter()).any(|t| t.channel == channel && t.anchor.is_none());
        if has || table.traces.len() >= TRACES_AT_MOST || self.channel(channel).is_none() {
            return None;
        }
        let mut table = table.clone();
        table.traces.push(trace(channel));
        Some(self.settled(table))
    }

    /// `table` without the traces `gone`, by their places. None where that leaves none.
    pub fn without_row(&self, table: &Persistence, gone: &[usize]) -> Option<Persistence> {
        let mut table = table.clone();
        let mut at = 0..;
        table
            .traces
            .retain(|_| !at.next().is_some_and(|k| gone.contains(&k)));
        (!table.traces.is_empty()).then(|| self.settled(table))
    }

    /// `table` with its traces as the file takes them: no channel twice under one anchor, a scale
    /// where two of them or more have values, and a dash for each such past the fourth.
    fn settled(&self, mut table: Persistence) -> Persistence {
        let mut had: Vec<(String, Anchor)> = Vec::new();
        let at = table.anchor.clone();
        table.traces.retain(|t| {
            let this = (t.channel.clone(), t.anchor.clone().unwrap_or(at.clone()));
            let new = !had.contains(&this);
            had.push(this);
            new
        });
        let units: Vec<Option<&String>> = (table.traces.iter())
            .map(|t| self.channel(&t.channel).and_then(|c| c.unit.as_ref()))
            .collect();
        let mut place = 0;
        for (t, _) in (table.traces.iter_mut().zip(&units)).filter(|(_, u)| u.is_some()) {
            place += 1;
            if place > overlays::UNDASHED_AT_MOST && t.dash.is_none() {
                t.dash = Some(vec![place as f64, 2.0]);
            }
        }
        let mut units = units.into_iter().flatten();
        let first = units.next();
        let rest: Vec<_> = units.collect();
        table.scale = match (rest.is_empty(), rest.iter().all(|u| Some(*u) == first)) {
            (true, _) => None,
            (_, false) => Some(OverlayScale::Own),
            (_, true) => table.scale.or(Some(OverlayScale::Shared)),
        };
        table
    }
}

/// "every rise".
pub fn every(edge: Edge) -> &'static str {
    match edge {
        Edge::Rise => tr!("every rise"),
        Edge::Fall => tr!("every fall"),
        _ => tr!("every change"),
    }
}

/// The edges' word in an id, which the file holds: English.
fn edges(edge: Edge, n: u64) -> &'static str {
    match (edge, n == 1) {
        (Edge::Rise, false) => "rises",
        (Edge::Rise, true) => "rise",
        (Edge::Fall, false) => "falls",
        (Edge::Fall, true) => "fall",
        (_, false) => "changes",
        (_, true) => "change",
    }
}

/// An id for a view taken at `at` that none of `taken` is.
fn id_of(at: &Anchor, taken: &[&str]) -> String {
    let words = match at {
        Anchor::Edge { channel, edge } => format!("{channel}-{}", edges(*edge, 0)),
        Anchor::Decoded { analysis, kind } => format!("{analysis}-{kind}"),
        Anchor::Kind { kind } => kind.clone(),
        _ => at.to_string(),
    };
    let plain = |c: char| {
        if c.is_whitespace() || c == '/' {
            '-'
        } else {
            c
        }
    };
    let id: String = words.chars().map(plain).take(40).collect();
    free_name(&id, |n| format!("{id}-{n}"), |id| taken.contains(&id))
}

/// The tables of a recording's own file: every id there, in its order, and the tables a reader
/// keeps of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filed {
    /// None for a table that gives none.
    pub ids: Vec<Option<String>>,
    pub kept: Vec<Persistence>,
}

impl Filed {
    /// Those of the recording's own file, whose keys are `hand`, of which a reader keeps `kept`.
    pub fn of(hand: &Map<String, Value>, kept: Vec<Persistence>) -> Self {
        let tables = hand.get("persistence").and_then(Value::as_array);
        let id = |t: &Value| Some(t.get("id")?.as_str()?.to_owned());
        let ids = tables.into_iter().flatten().map(id).collect();
        Self { ids, kept }
    }
}

/// `table` with each channel called as `channel` names it, where that keeps all it is taken by, and
/// `decoder` keeps the one of an item; without the rows whose channel goes. None where none is left.
pub fn renamed(
    table: &Persistence,
    channel: impl Fn(&str) -> Option<String>,
    decoder: impl Fn(&str) -> bool,
) -> Option<Persistence> {
    let anchor = |at: &Anchor| match at {
        Anchor::Edge { channel: c, edge } => Some(Anchor::Edge {
            channel: channel(c)?,
            edge: *edge,
        }),
        Anchor::Decoded { analysis, .. } => decoder(analysis).then(|| at.clone()),
        _ => Some(at.clone()),
    };
    let mut table = table.clone();
    table.anchor = anchor(&table.anchor)?;
    if let Some(paint) = &mut table.paint {
        paint.channel = channel(&paint.channel)?;
    }
    table.traces = (table.traces.into_iter())
        .filter_map(|mut t| {
            t.channel = channel(&t.channel)?;
            t.anchor = match &t.anchor {
                Some(own) => Some(anchor(own)?),
                None => None,
            };
            Some(t)
        })
        .collect();
    (!table.traces.is_empty()).then_some(table)
}

/// The tables that leave the file with `views`, as `format::edit::Op::Persistence` takes them, each
/// with only what changed of it. A table that no reader keeps stays as it is. None where nothing
/// changes; Err where the file can't be left whole.
pub fn written(
    views: &[Persistence],
    filed: &Filed,
    timebase: Ratio,
) -> Result<Option<Vec<Map<String, Value>>>, String> {
    if views == filed.kept {
        return Ok(None);
    }
    let mut out: Vec<Map<String, Value>> = Vec::new();
    for (k, id) in filed.ids.iter().enumerate() {
        let Some(id) = id else {
            return Err("a persistence view in the file has no id".into());
        };
        if filed.ids[..k]
            .iter()
            .any(|before| before.as_ref() == Some(id))
        {
            return Err(format!(
                "two persistence views in the file have the id {id:?}"
            ));
        }
        let was = filed.kept.iter().find(|p| p.id == *id);
        let now = views.iter().find(|p| p.id == *id);
        match (was, now) {
            (Some(was), Some(now)) => out.push(changed(now, Some(was), timebase)),
            (None, None) => out.push(Map::from_iter([("id".into(), json!(id))])),
            (None, Some(_)) => {
                return Err(format!(
                    "the file has a persistence view {id:?} that can't be read"
                ));
            }
            (Some(_), None) => {}
        }
    }
    let new = (views.iter()).filter(|v| !filed.ids.iter().any(|id| id.as_ref() == Some(&v.id)));
    out.extend(new.map(|v| changed(v, None, timebase)));
    match out.len() > PERSISTENCES_AT_MOST {
        true => Err(format!(
            "a file holds at most {PERSISTENCES_AT_MOST} persistence views"
        )),
        false => Ok(Some(out)),
    }
}

/// `now` as the file gives it, but for what `was` gives the same.
fn changed(now: &Persistence, was: Option<&Persistence>, timebase: Ratio) -> Map<String, Value> {
    let had = was.map_or_else(Map::new, |w| fields(w, timebase));
    let mut now = fields(now, timebase);
    // A null takes a field out, where there is one.
    now.retain(|k, v| k == "id" || had.get(k).unwrap_or(&Value::Null) != v);
    now
}

/// A table's fields as the file gives them, null for one it has not.
fn fields(p: &Persistence, timebase: Ratio) -> Map<String, Value> {
    let range = |(a, b): (i64, i64)| format!("{}..{}", time(a, timebase), time(b, timebase));
    let span = p.span.as_ref().map(|s| match s {
        SpanOf::Ticks { start, end } => range((*start, *end)),
        SpanOf::Annotation { id } => format!("@{id}"),
        _ => String::new(),
    });
    let traces: Vec<Value> = p.traces.iter().map(trace_of).collect();
    let all = [
        ("id", json!(p.id)),
        ("label", json!(p.label)),
        ("anchor", json!(p.anchor.to_string())),
        ("around", json!(range(p.around))),
        ("span", json!(span)),
        ("paint", json!(p.paint)),
        ("scale", json!(p.scale)),
        ("traces", json!(traces)),
    ];
    all.map(|(k, v)| (k.to_owned(), v)).into_iter().collect()
}

/// A colour as a file gives it: once where day and night have the same.
pub(crate) fn colour_of(c: &Colour) -> Value {
    match c.day == c.night {
        true => json!(c.day),
        false => json!([c.day, c.night]),
    }
}

/// A trace as the file gives it: only what it has.
fn trace_of(t: &PersistenceTrace) -> Value {
    let mut fields = json!(t);
    if let Some(fields) = fields.as_object_mut() {
        fields.insert(
            "anchor".into(),
            json!(t.anchor.as_ref().map(Anchor::to_string)),
        );
        fields.insert("colour".into(), json!(t.colour.as_ref().map(colour_of)));
        fields.retain(|_, v| !v.is_null());
    }
    fields
}

/// `ticks` as a file gives a time: it reads back as the same tick, since the last digit is no
/// coarser than one.
fn time(ticks: i64, timebase: Ratio) -> String {
    let text = format_interval(ticks, timebase, Ratio::ONE);
    text.replace('\u{a0}', "").replace('\u{2212}', "-")
}

#[cfg(test)]
mod tests;
