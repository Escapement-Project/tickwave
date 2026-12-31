//! The notes made on a capture and its decoders, and how its view stands, carried into the sidecar
//! of the recording Save writes from it, as the Open page carries them (site/carry.ts;
//! testdata/view/carry.json). A merge carries what is on its recordings itself (`import::merge`),
//! which `on` gives it as the reader has it.

use std::collections::BTreeSet;
use std::ops::Range;

use escapement_tickwave_egui::Expected;
use escapement_tickwave_egui::view::{alike, moved_with};
use escapement_tickwave_format::annotations::{self, Analysis, Included, Input, View};
use escapement_tickwave_format::edit::{self, Fields, MeasureField, Op};
use escapement_tickwave_format::header::{Header, SourceHeader};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::times::Time;
use escapement_tickwave_words::{Marked, of, tr, tr_mark, tr_n};

use crate::capture_words::exact_time;

mod decoders;
mod laid;
mod on;

pub use decoders::{Decoders, Redone};
pub use laid::Laid;
pub use on::On;

/// A hand-written note on the capture, with its ticks as the file holds them, unmoved.
#[derive(Clone, Debug)]
pub struct Note {
    pub fields: Fields,
    pub start: i64,
    pub end: Option<i64>,
    /// None, or none listed: every channel.
    pub channels: Option<Vec<String>>,
}

/// The notes written by hand in `hand`, a sidecar's hand-written file with those it includes, held to
/// the recording's `header`.
pub fn notes(hand: &str, included: &[Included<'_>], header: &Header) -> Result<Vec<Note>, String> {
    let resolved = annotations::resolve_lenient(hand, included, header, None);
    let own = |id: &str| (resolved.annotations.iter()).find(|a| a.source.is_none() && a.id == id);
    let noted = |fields: Fields| {
        if fields.target.is_some() {
            return Some(Note {
                fields,
                start: 0,
                end: None,
                channels: None,
            });
        }
        let a = own(fields.id.as_deref()?)?;
        Some(Note {
            start: a.start,
            end: a.end,
            channels: Some(a.channels.clone()),
            fields,
        })
    };
    let fields = edit::fields(hand).map_err(|e| e.to_string())?;
    Ok(fields.into_iter().filter_map(noted).collect())
}

/// A capture channel as Save keeps it, all in the capture's ticks.
#[derive(Clone, Debug)]
pub struct Kept {
    /// Its name in the saved recording.
    pub name: String,
    pub moved: i64,
    /// The part of its own data kept, before the move.
    pub from: i64,
    pub to: i64,
}

/// A recording's ticks a second, its tick where its source's tick 0 lies, and the source's own time
/// there, in seconds, 0 where it states none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    pub timebase: Ratio,
    pub origin: i64,
    pub begin_s: f64,
}

impl Axis {
    /// The axis of a recording of `sources`, by the first of them.
    pub fn of(timebase: Ratio, sources: &[SourceHeader]) -> Self {
        let source = sources.first();
        Self {
            timebase,
            origin: source.map_or(0, |s| s.origin),
            begin_s: source.and_then(|s| s.begin_s).unwrap_or(0.0),
        }
    }

    /// The tick of `to` at the same source time as tick `t` of this one, at `to`'s rate.
    fn tick(self, t: i64, to: Self) -> i64 {
        // How many ticks after `to`'s source tick 0 this one's lies: Save starts a Saleae export
        // later without the channel that began first.
        let (num, den) = (to.timebase.num() as f64, to.timebase.den() as f64);
        let shift = ((self.begin_s - to.begin_s) * num / den).round() as i64;
        rescale(t.saturating_sub(self.origin), self.timebase, to.timebase)
            .saturating_add(shift)
            .saturating_add(to.origin)
    }
}

/// How a view stands, for the file a Save writes to open so.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Opens {
    /// The channels shown, in the view's order, by their names in that file.
    pub channels: Vec<String>,
    /// The window, on the axis the view shows, where it isn't the whole of it.
    pub window: Option<(Range<i64>, Axis)>,
    /// The errors the reader expects.
    pub expected: Vec<Expected>,
    /// The decoders hidden, by their ids; None for those the file hides.
    pub hidden: Option<Vec<String>>,
    /// The persistence views, where they are others than that file has.
    pub laid: Option<Laid>,
}

impl Opens {
    /// Names what it says of decoders as `decoders` does.
    pub fn go_by(&mut self, decoders: &Decoders) {
        self.expected = decoders.expected(&self.expected);
        for id in self.hidden.iter_mut().flatten() {
            *id = decoders.named(id);
        }
        for view in self.laid.iter_mut().flat_map(|laid| &mut laid.tables) {
            decoders.lay(view);
        }
    }

    /// As the sidecar of the recording `header` describes stores it, one just written, and what Save
    /// says of it; None where that opens so as it is, which `was` says of a merge's. Its channels are
    /// in an order of their own, which isn't stored where all of them show.
    pub fn stored(&self, header: &Header, was: &View) -> Option<(Op, String)> {
        let (mut channels, window) = self.in_order(header);
        if channels.len() == names(header).len() {
            channels.clear();
        }
        let hidden = (self.hidden.clone()).filter(|now| !same(now, &was.hidden_decoders));
        let decoders = hidden.as_ref().map_or(0, Vec::len);
        let opens = opens_text(&channels, window.is_some(), header, decoders, false);
        let expected = expected_in(Some(was));
        let expects = self.expected.len() != expected.len()
            || !self.expected.iter().all(|e| expected.contains(e));
        let said: Vec<String> = (opens.into_iter())
            .chain(expects.then(|| of(EXPECTED).to_owned()))
            .collect();
        let stands = said.is_empty() && hidden.is_none();
        let op = with_expected(view(channels, window, hidden, header), &self.expected);
        (!stands).then(|| (op, said.join(" ")))
    }

    /// The channels of the recording `header` describes that are shown, none where they are all of
    /// them in its order, and the window on its axis, where that isn't all of it.
    fn in_order(&self, header: &Header) -> (Vec<String>, Option<Range<i64>>) {
        let names = names(header);
        let mut channels = self.channels.clone();
        channels.retain(|c| names.contains(c));
        if channels == names {
            channels.clear();
        }
        (channels, self.window_in(header))
    }

    /// `hand`, the sidecar of the recording `header` describes, storing this in place of how it says
    /// that opens, and what Save says of that; as it is, with nothing to say, where it says so
    /// already, however it's written.
    pub fn kept_in(&self, hand: &str, header: &Header) -> Result<(String, Option<String>), String> {
        let part = |channels: Vec<String>| match channels == names(header) {
            true => Vec::new(),
            false => channels,
        };
        let was = (annotations::view(hand, header).ok().flatten()).unwrap_or_default();
        let span = was.start.unwrap_or(0)..was.end.unwrap_or(header.length);
        let stored = (
            part(was.channels.unwrap_or_default()),
            Some(span).filter(|s| *s != (0..header.length)),
        );
        let now = self.in_order(header);
        let hidden = (self.hidden.clone()).filter(|now| !same(now, &was.hidden_decoders));
        if now == stored && hidden.is_none() {
            return Ok((hand.to_owned(), None));
        }
        let decoders = hidden.as_ref().unwrap_or(&was.hidden_decoders).len();
        let ordered = now.0.len() == names(header).len();
        let window = now.1.is_some();
        let said = match opens_text(&now.0, window, header, decoders, ordered) {
            Some(said) => said,
            None if ordered => tr!("It opens with the rows in this order.").to_owned(),
            None => tr!("It opens on all of it.").to_owned(),
        };
        let op = view(now.0, now.1, hidden, header);
        let hand = edit::edit(hand, &op).map_err(|e| e.to_string())?;
        Ok((hand, Some(said)))
    }

    fn window_in(&self, header: &Header) -> Option<Range<i64>> {
        let (window, from) = self.window.as_ref()?;
        let to = Axis::of(header.timebase, &header.sources);
        window_in(window, *from, to, header.length)
    }
}

/// Whether `a` and `b` are the same ids, in whatever order.
fn same(a: &[String], b: &[String]) -> bool {
    a.iter().collect::<BTreeSet<_>>() == b.iter().collect()
}

/// What Save says where it keeps the errors a reader expects.
const EXPECTED: Marked = tr_mark!("It keeps which errors you expect.");

/// The errors that `view`, as a sidecar stores it, says are expected.
pub fn expected_in(view: Option<&View>) -> Vec<Expected> {
    let words = |v: &View| v.expected.clone().into_iter().map(Expected::Words);
    let kinds = |v: &View| {
        let named = v.expected_kinds.clone().into_iter();
        named.map(|(analysis, kind)| Expected::Kind { analysis, kind })
    };
    view.map_or_else(Vec::new, |v| words(v).chain(kinds(v)).collect())
}

/// `op`, an edit of how a recording opens, storing that `expected` are.
fn with_expected(mut op: Op, expected: &[Expected]) -> Op {
    if let Op::View {
        expected: words,
        expected_kinds: kinds,
        ..
    } = &mut op
    {
        let (mut says, mut named) = (vec![], vec![]);
        for e in expected {
            match e {
                Expected::Words(text) => says.push(text.clone()),
                Expected::Kind { analysis, kind } => named.push(format!("{analysis}/{kind}")),
            }
        }
        (*words, *kinds) = (Some(says), Some(named));
    }
    op
}

/// `hand`, the sidecar of the recording `header` describes, storing that `expected` are, the rest of
/// how it opens as it is.
pub fn expecting(hand: &str, expected: &[Expected], header: &Header) -> Result<String, String> {
    let was = annotations::view(hand, header).map_err(|e| e.join("; "))?;
    let op = opens_on(None, &was.unwrap_or_default(), header);
    edit::edit(hand, &with_expected(op, expected)).map_err(|e| e.to_string())
}

/// `hand`, the sidecar of the recording `header` describes, without the channels `gone` among those it
/// opens with. The reader sets those by the rows, so taking one out takes it from them too.
pub fn opening_without(hand: String, gone: &[String], header: &Header) -> Result<String, String> {
    // A view that can't be read is refused as itself.
    let Ok(Some(was)) = annotations::view(&hand, header) else {
        return Ok(hand);
    };
    let mut channels = was.channels.clone().unwrap_or_default();
    if !channels.iter().any(|c| gone.contains(c)) {
        return Ok(hand);
    }
    channels.retain(|c| !gone.contains(c));
    edit::edit(&hand, &opens_on(Some(channels), &was, header)).map_err(|e| e.to_string())
}

/// The edit storing `channels`, where there are any to store, of how the recording `header` describes
/// opens, on the window that `was` says.
fn opens_on(channels: Option<Vec<String>>, was: &View, header: &Header) -> Op {
    let time = |t: Option<i64>| t.map(|t| time_value(t, header.timebase));
    Op::View {
        channels,
        start: time(was.start),
        end: time(was.end),
        expected: None,
        expected_kinds: None,
        hidden_decoders: None,
    }
}

/// The channels of the recording `header` describes, in its order.
fn names(header: &Header) -> Vec<String> {
    (header.channels.iter().map(|c| c.name.clone()))
        .chain(header.derived.iter().map(|d| d.name.clone()))
        .collect()
}

/// The edit storing that the recording `header` describes opens with `channels`, every one where
/// there are none, on `window`, or on all of it, and with the decoders `hidden`, as the file has
/// them where that isn't given.
fn view(
    channels: Vec<String>,
    window: Option<Range<i64>>,
    hidden: Option<Vec<String>>,
    header: &Header,
) -> Op {
    let time = |t| time_value(t, header.timebase);
    Op::View {
        channels: Some(channels),
        start: window.as_ref().map(|w| time(w.start)),
        end: window.as_ref().map(|w| time(w.end)),
        expected: None,
        expected_kinds: None,
        hidden_decoders: hidden,
    }
}

/// `window` of the axis `from` as it lies on `to`, a recording `length` ticks long: what of it the
/// recording holds, or None where that is all of it or nothing.
fn window_in(window: &Range<i64>, from: Axis, to: Axis, length: i64) -> Option<Range<i64>> {
    let (start, end) = (from.tick(window.start, to), from.tick(window.end, to));
    let held = start.max(0)..end.min(length);
    (!held.is_empty() && held != (0..length)).then_some(held)
}

/// What Save says of how the recording opens: on the window, where `window`, with how many of its
/// channels and `decoders` hidden, and with the rows as they are, where `ordered`; None where it opens
/// as any other.
fn opens_text(
    channels: &[String],
    window: bool,
    header: &Header,
    decoders: usize,
    ordered: bool,
) -> Option<String> {
    let left = match channels.is_empty() {
        true => 0,
        false => names(header).len() - channels.len(),
    };
    let channels = || tr_n!(left, "{n} channel", "{n} channels", n = left);
    let decoded = || tr_n!(decoders, "{n} decoder", "{n} decoders", n = decoders);
    let hidden = match (left > 0, decoders > 0) {
        (true, true) => Some(tr!(
            "{first} and {second}",
            first = channels(),
            second = decoded()
        )),
        (true, false) => Some(channels()),
        (false, true) => Some(decoded()),
        (false, false) => None,
    };
    Some(match (hidden, window, ordered) {
        (Some(hidden), true, true) => tr!(
            "It opens on the window shown, with {hidden} hidden, with the rows in this order.",
            hidden
        ),
        (Some(hidden), true, false) => {
            tr!(
                "It opens on the window shown, with {hidden} hidden.",
                hidden
            )
        }
        (Some(hidden), false, true) => tr!(
            "It opens with {hidden} hidden, with the rows in this order.",
            hidden
        ),
        (Some(hidden), false, false) => tr!("It opens with {hidden} hidden.", hidden),
        (None, true, true) => {
            tr!("It opens on the window shown, with the rows in this order.").to_owned()
        }
        (None, true, false) => tr!("It opens on the window shown.").to_owned(),
        (None, false, _) => return None,
    })
}

#[derive(Clone, Debug)]
pub struct Saved {
    /// The capture's channels Save keeps, by their names in the capture.
    pub channels: Vec<(String, Kept)>,
    /// The capture's axis, and the saved recording's with its length.
    pub from: Axis,
    pub to: Axis,
    pub length: i64,
}

impl Saved {
    fn kept(&self, channel: &str) -> Option<&Kept> {
        (self.channels.iter()).find_map(|(c, k)| (c == channel).then_some(k))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carried {
    /// The notes for the saved recording's hand-written file, in their order.
    pub fields: Vec<Fields>,
    /// The decoders for its `[[decode]]` tables, reading the channels' new names, in their order.
    pub decode: Vec<Analysis>,
    /// Notes carried that lie outside what Save keeps of their channels.
    pub outside: usize,
    /// Left out: notes wholly outside the saved recording, notes on channels Save leaves out, notes
    /// naming what isn't there, and decoders reading a channel left out or a decoder that went.
    pub past: usize,
    pub unkept: usize,
    pub aliases: usize,
    pub decoders: usize,
}

/// Ticks `t` of timebase `from` as ticks of timebase `to`, exactly, rounded to the nearest with
/// halves away from zero. A tick past what the arithmetic holds is held at i64's ends.
pub fn rescale(t: i64, from: Ratio, to: Ratio) -> i64 {
    if from == to {
        return t;
    }
    let n = i128::from(t)
        .checked_mul(i128::from(to.num()))
        .and_then(|n| n.checked_mul(i128::from(from.den())));
    let d = i128::from(to.den()).checked_mul(i128::from(from.num()));
    let (Some(n), Some(d)) = (n, d) else {
        return if t < 0 { i64::MIN } else { i64::MAX };
    };
    let q = (2 * n.unsigned_abs() + d.unsigned_abs()) / (2 * d.unsigned_abs());
    let q = i128::try_from(q).unwrap_or(i128::MAX);
    let q = if n < 0 { -q } else { q };
    i64::try_from(q).unwrap_or(if q < 0 { i64::MIN } else { i64::MAX })
}

/// A time as the page's `timeText` writes it: a decimal with a unit where one reads back as the
/// same tick, else the tick count.
pub fn time_value(tick: i64, timebase: Ratio) -> Time {
    exact_time(tick, timebase).map_or(Time::Ticks(tick), Time::Text)
}

/// `notes` and `tables` as the saved recording's sidecar holds them. A note moves with its channels
/// where those kept all move alike, and else keeps its time. Its channels take their new names, a
/// measure on a channel left out goes, and a span reaching past either end of the recording ends
/// there. A decoder stays while every channel it reads is kept and every decoder it reads stays.
pub fn carry(notes: &[Note], tables: &[Analysis], saved: &Saved) -> Carried {
    let (from, to) = (saved.from, saved.to);
    let ticks = |d: i64| rescale(d, from.timebase, to.timebase);
    let tick = |t: i64| from.tick(t, to);
    let every = alike(saved.channels.iter().map(|(_, k)| k.moved));
    let mut out = Carried::default();
    for n in notes {
        if n.fields.target.is_some() {
            out.aliases += 1;
            continue;
        }
        let on = n.channels.as_ref().filter(|c| !c.is_empty());
        let kept: Option<Vec<&Kept>> =
            on.map(|on| on.iter().filter_map(|c| saved.kept(c)).collect());
        if kept.as_ref().is_some_and(Vec::is_empty) {
            out.unkept += 1;
            continue;
        }
        let measured = n.fields.measure.as_ref().map(|m| m.channel.as_str());
        let of = |c: &str| saved.kept(c).map(|k| k.moved);
        let moved = moved_with(on.map_or(&[], |on| &on[..]), measured, of, every).unwrap_or(0);
        let at = |t: i64| tick(t).saturating_add(ticks(moved));
        let mut start = at(n.start);
        let mut end = n.end.map(at);
        let past = match end {
            None => start < 0 || start >= saved.length,
            Some(end) => end <= 0 || start >= saved.length,
        };
        if past {
            out.past += 1;
            continue;
        }
        start = start.max(0);
        end = end.map(|end| end.min(saved.length));
        let last = end.unwrap_or(start.saturating_add(1));
        let held = |k: &Kept| {
            let end = |t: i64| tick(t).saturating_add(ticks(k.moved));
            start < end(k.to) && last > end(k.from)
        };
        let inside = match &kept {
            Some(kept) => kept.iter().any(|k| held(k)),
            None => saved.channels.iter().any(|(_, k)| held(k)),
        };
        if !inside {
            out.outside += 1;
        }
        let f = &n.fields;
        let measure = (f.measure.as_ref()).and_then(|m| {
            saved.kept(&m.channel).map(|k| MeasureField {
                channel: k.name.clone(),
                what: m.what.clone(),
            })
        });
        out.fields.push(Fields {
            id: f.id.clone(),
            start: Some(time_value(start, to.timebase)),
            end: end.map(|end| time_value(end, to.timebase)),
            channels: kept.map(|kept| kept.iter().map(|k| k.name.clone()).collect()),
            label: f.label.clone(),
            kind: f.kind.clone(),
            text: f.text.clone(),
            paint: f.paint.clone(),
            measure,
            values: f.values.clone(),
            target: None,
        });
    }
    out.decode = decoders(tables, |c| saved.kept(c).map(|k| k.name.clone()));
    out.decoders = tables.len() - out.decode.len();
    out
}

/// Of `tables`, those whose every channel has a name by `named`, reading it by that, and whose every
/// decoder stays.
pub fn decoders(tables: &[Analysis], named: impl Fn(&str) -> Option<String>) -> Vec<Analysis> {
    // Until nothing more goes: a decoder reading one that went goes too, wherever it is listed.
    let mut staying: Vec<&str> = tables.iter().map(|t| t.id.as_str()).collect();
    loop {
        let next: Vec<&str> = (tables.iter())
            .filter(|t| staying.contains(&t.id.as_str()))
            .filter(|t| {
                t.inputs.values().all(|i| match i {
                    Input::Channel(c) => named(c).is_some(),
                    Input::Analysis { analysis } => staying.contains(&analysis.as_str()),
                })
            })
            .map(|t| t.id.as_str())
            .collect();
        let changed = next.len() != staying.len();
        staying = next;
        if !changed {
            break;
        }
    }
    (tables.iter())
        .filter(|t| staying.contains(&t.id.as_str()))
        .map(|t| {
            let mut t = t.clone();
            for input in t.inputs.values_mut() {
                if let Input::Channel(c) = input
                    && let Some(name) = named(c)
                {
                    *c = name;
                }
            }
            t
        })
        .collect()
}

/// What Save carries notes and decoders from.
#[derive(Clone, Copy)]
pub enum CarriedFrom {
    Merge,
    Capture,
}

/// What Save says of the notes and decoders it carried into the recording from `of`, or None where
/// there were none.
pub fn carried_text(c: &Carried, of: CarriedFrom) -> Option<String> {
    let notes = |n: usize| tr_n!(n, "{n} note", "{n} notes", n);
    let decoders = |n: usize| tr_n!(n, "{n} decoder", "{n} decoders", n);
    let held = match (c.fields.len(), c.decode.len()) {
        (0, 0) => None,
        (n, 0) => Some(notes(n)),
        (0, n) => Some(decoders(n)),
        (first, second) => Some(tr!(
            "{first} and {second}",
            first = notes(first),
            second = decoders(second)
        )),
    };
    let mut said = Vec::new();
    if let Some(held) = held {
        let merge = matches!(of, CarriedFrom::Merge);
        said.push(match c.outside {
            0 if merge => tr!("The recording holds {held} from the merge.", held),
            0 => tr!("The recording holds {held} from the capture.", held),
            n if merge => tr_n!(
                n,
                "The recording holds {held} from the merge, {n} outside what was kept.",
                held,
                n
            ),
            n => tr_n!(
                n,
                "The recording holds {held} from the capture, {n} outside what was kept.",
                held,
                n
            ),
        });
    }
    let left: Vec<String> = [
        (c.past > 0).then(|| {
            tr_n!(
                c.past,
                "{n} note outside the recording",
                "{n} notes outside the recording",
                n = c.past
            )
        }),
        (c.unkept > 0).then(|| {
            tr_n!(
                c.unkept,
                "{n} note on channels not kept",
                "{n} notes on channels not kept",
                n = c.unkept
            )
        }),
        (c.aliases > 0).then(|| {
            tr_n!(
                c.aliases,
                "{n} note naming a decoded item",
                "{n} notes naming a decoded item",
                n = c.aliases
            )
        }),
        (c.decoders > 0).then(|| {
            tr_n!(
                c.decoders,
                "{n} decoder on channels not kept",
                "{n} decoders on channels not kept",
                n = c.decoders
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !left.is_empty() {
        said.push(tr!("Left out: {what}.", what = left.join(", ")));
    }
    (!said.is_empty()).then(|| said.join(" "))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn ratio(v: &Value) -> Ratio {
        Ratio::new(v["num"].as_u64().unwrap(), v["den"].as_u64().unwrap()).unwrap()
    }

    fn axis(v: &Value) -> Axis {
        Axis {
            timebase: ratio(&v["timebase"]),
            origin: v["origin"].as_i64().unwrap(),
            begin_s: v["beginS"].as_f64().unwrap(),
        }
    }

    fn table() -> Value {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/carry.json"
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// Every case of testdata/view/carry.json, which the page's carry.test.ts reads too: the notes
    /// and decoders carried, whole, the counts, and what Save says.
    #[test]
    fn notes_carry_as_the_page_carries_them() {
        let table = table();
        let cases = table["cases"].as_array().unwrap();
        assert!(cases.len() >= 6, "{} cases", cases.len());
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let notes: Vec<Note> = (case["notes"].as_array().unwrap().iter())
                .map(|n| Note {
                    fields: serde_json::from_value(n["fields"].clone()).unwrap(),
                    start: n["start"].as_i64().unwrap(),
                    end: n["end"].as_i64(),
                    channels: serde_json::from_value(n["channels"].clone()).unwrap(),
                })
                .collect();
            let tables: Vec<Analysis> = serde_json::from_value(case["tables"].clone()).unwrap();
            let s = &case["saved"];
            let saved = Saved {
                channels: (s["channels"].as_array().unwrap().iter())
                    .map(|c| {
                        let k = &c[1];
                        (
                            c[0].as_str().unwrap().to_owned(),
                            Kept {
                                name: k["name"].as_str().unwrap().to_owned(),
                                moved: k["moved"].as_i64().unwrap(),
                                from: k["from"].as_i64().unwrap(),
                                to: k["to"].as_i64().unwrap(),
                            },
                        )
                    })
                    .collect(),
                from: axis(&s["from"]),
                to: axis(&s["to"]),
                length: s["to"]["length"].as_i64().unwrap(),
            };
            let carried = carry(&notes, &tables, &saved);
            let e = &case["expect"];
            let expected = Carried {
                fields: serde_json::from_value(e["fields"].clone()).unwrap(),
                decode: serde_json::from_value(e["decode"].clone()).unwrap(),
                outside: e["outside"].as_u64().unwrap() as usize,
                past: e["past"].as_u64().unwrap() as usize,
                unkept: e["unkept"].as_u64().unwrap() as usize,
                aliases: e["aliases"].as_u64().unwrap() as usize,
                decoders: e["decoders"].as_u64().unwrap() as usize,
            };
            assert_eq!(carried, expected, "{name}");
            assert_eq!(
                carried_text(&carried, CarriedFrom::Capture).as_deref(),
                e["said"].as_str(),
                "{name}"
            );
        }
    }

    /// The table's `opens` rows, as the page stores them: the window and the channels shown, in the
    /// saved recording's time and among its channels, and what Save says.
    #[test]
    fn a_recording_opens_as_the_page_has_it_open() {
        let table = table();
        let rows = table["opens"].as_array().unwrap();
        assert!(rows.len() >= 8, "{} rows", rows.len());
        for row in rows {
            let name = row["name"].as_str().unwrap();
            let header = recording(row);
            let opens = standing(row, &row["from"]);
            let (op, said) = opens.stored(&header, &View::default()).unzip();
            assert_eq!(said.as_deref(), row["said"].as_str(), "{name}");
            let expected = row["expect"].as_object().map(|e| {
                let time = |key| {
                    e.get(key)
                        .map(|t| serde_json::from_value(t.clone()).unwrap())
                };
                let list = |key: &str| serde_json::from_value(e.get(key)?.clone()).unwrap();
                let hidden: Option<Vec<String>> = list("hidden_decoders");
                (list("channels"), time("start"), time("end"), hidden)
            });
            let stored = op.map(|op| match op {
                Op::View {
                    channels,
                    start,
                    end,
                    hidden_decoders,
                    ..
                } => (channels, start, end, hidden_decoders),
                op => panic!("{op:?}"),
            });
            assert_eq!(stored, expected, "{name}");
        }
    }

    /// The recording that a row of the table is saved as.
    fn recording(row: &Value) -> Header {
        let bytes = include_bytes!("../../../web/fixtures/identify-swd.tickwave").to_vec();
        let mut header = crate::annotation_bundle::footer(&bytes).unwrap().header;
        let to = axis(&row["to"]);
        header.timebase = to.timebase;
        header.length = row["to"]["length"].as_i64().unwrap();
        header.sources[0].origin = to.origin;
        header.sources[0].begin_s = Some(to.begin_s);
        let real = header.channels[0].clone();
        header.channels = (row["holds"].as_array().unwrap().iter())
            .map(|name| {
                let mut channel = real.clone();
                channel.name = name.as_str().unwrap().into();
                channel
            })
            .collect();
        header.derived.clear();
        header
    }

    /// The view as a row of the table has it as Save starts, its window on the axis `from`.
    fn standing(row: &Value, from: &Value) -> Opens {
        let hidden = row.get("hidden_decoders").cloned().unwrap_or(json!([]));
        let window = row["window"].as_array();
        Opens {
            channels: serde_json::from_value(row["shown"].clone()).unwrap(),
            window: window.map(|w| {
                let span = w[0].as_i64().unwrap()..w[1].as_i64().unwrap();
                (span, axis(from))
            }),
            hidden: Some(serde_json::from_value(hidden).unwrap()),
            ..Opens::default()
        }
    }

    /// The table's `kept` rows: how the sidecar of a recording has it open once Save has written that
    /// again, and what Save says; nothing where it says so already.
    #[test]
    fn a_sidecar_written_again_has_the_recording_open_as_the_page_does() {
        let table = table();
        let rows = table["kept"].as_array().unwrap();
        assert!(rows.len() >= 14, "{} rows", rows.len());
        for row in rows {
            let name = row["name"].as_str().unwrap();
            let header = recording(row);
            let id = header.content_id;
            let hand = format!("format = \"tickwave-annotations/1.4\"\nrecording_id = \"{id}\"\n");
            let of = |v: &Value| -> String {
                let fields = v.as_object().into_iter().flatten();
                let some = fields.filter(|(_, v)| !v.is_null() && **v != json!([]));
                let lines: String = some.map(|(k, v)| format!("{k} = {v}\n")).collect();
                format!("{hand}\n[view]\n{lines}")
            };
            let stored = of(&row["stored"]);
            let (kept, said) = standing(row, &row["to"]).kept_in(&stored, &header).unwrap();
            // One that never shows a channel can't be stored so, and stays as it was.
            assert_eq!(said.as_deref(), row["said"].as_str(), "{name}");
            let opens = |hand: &str| {
                annotations::view(hand, &header)
                    .unwrap()
                    .unwrap_or_default()
            };
            let mut expected = opens(&match row["expect"].is_null() {
                true => stored.clone(),
                false => of(&row["expect"]),
            });
            if row["expect"].get("hidden_decoders").is_none() {
                expected.hidden_decoders = opens(&stored).hidden_decoders;
            }
            assert_eq!(opens(&kept), expected, "{name}");
        }
    }

    /// A capture saved keeps what a reader expects, whether or not it opens like any other; read back
    /// it is the same.
    #[test]
    fn a_capture_saved_keeps_the_errors_expected() {
        let expected = vec![
            Expected::Words("No answer from 0x2C".into()),
            Expected::Kind {
                analysis: "bus".into(),
                kind: "refused".into(),
            },
        ];
        let opens = Opens {
            expected: expected.clone(),
            ..Opens::default()
        };
        let bytes = include_bytes!("../../../web/fixtures/identify-swd.tickwave").to_vec();
        let header = crate::annotation_bundle::footer(&bytes).unwrap().header;
        let (op, said) = opens.stored(&header, &View::default()).unwrap();
        assert_eq!(said, EXPECTED.english());
        let id = &header.content_id;
        let new = format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n");
        let hand = edit::edit(&new, &op).unwrap();
        let view = annotations::view(&hand, &header).unwrap();
        assert_eq!(expected_in(view.as_ref()), expected);
        assert!(Opens::default().stored(&header, &View::default()).is_none());
    }

    /// One that opens with a channel taken out opens without it, and else as it did.
    #[test]
    fn a_channel_taken_out_is_not_among_those_it_opens_with() {
        let bytes = include_bytes!("../../../web/fixtures/identify-swd.tickwave").to_vec();
        let header = crate::annotation_bundle::footer(&bytes).unwrap().header;
        let id = &header.content_id;
        let hand = format!(
            "format = \"tickwave-annotations/1.4\"\nrecording_id = \"{id}\"\n\n\
             [view]\nchannels = [\"SWDIO\", \"SWCLK\"]\nstart = 100\nend = 200\n\
             expected = [\"No answer\"]\n"
        );
        let without = |gone: &str| {
            let hand = opening_without(hand.clone(), &[gone.to_owned()], &header).unwrap();
            let view = annotations::view(&hand, &header).unwrap().unwrap();
            (hand, view)
        };
        let (_, view) = without("SWDIO");
        assert_eq!(view.channels, Some(vec!["SWCLK".to_owned()]));
        assert_eq!((view.start, view.end), (Some(100), Some(200)));
        assert_eq!(view.expected, ["No answer"]);
        assert_eq!(without("Drawn").0, hand, "it names none");
    }

    #[test]
    fn a_tick_at_another_rate_is_the_nearest_exactly() {
        let table = table();
        let rows = table["rescale"].as_array().unwrap();
        assert!(rows.len() >= 3);
        for r in rows {
            let got = rescale(
                r["tick"].as_i64().unwrap(),
                ratio(&r["from"]),
                ratio(&r["to"]),
            );
            assert_eq!(Some(got), r["expect"].as_i64(), "{r}");
        }
    }
}
