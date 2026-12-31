//! What the rest of a capture's decoders found while an item or a note lasted: of each, what to
//! draw beside it on one stretch of time, and in a few words what it is and when. A card shows it,
//! so that somebody who looks at a bus error sees what else went on.

use std::ops::Range;

use escapement_tickwave_decode::{Id, Item, KindDecl, grouped};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::{format_brief, format_count};
use escapement_tickwave_words::{tr, tr_in, tr_n};

use crate::selected::Panelled;
use crate::stretch::Stretch;
use crate::{Lines, candidates, heading};

/// How many times as long as the item the stretch may reach to either side of it, for what lies
/// nearest there (`reach`).
const REACH: i64 = 60;

/// An instant is taken for this share of the recording: as wide in what is drawn around it as in a
/// list of instants (`stretch`).
const INSTANT: i64 = 200 * 16;

/// What the other decoders found, and the stretch of the axis to draw it over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moment {
    pub stretch: Range<i64>,
    pub beside: Vec<Beside>,
}

/// What one decoder found at that moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beside {
    /// Its analysis, by its place.
    pub analysis: usize,
    /// The item it says, or the first of the line of text it says; None where nothing lies in
    /// reach.
    pub item: Option<Id>,
    /// Whether that is an error.
    pub wrong: bool,
    /// What it says, fullest first: a row shows the first that fits.
    pub texts: Vec<String>,
    /// When it is, or how many there are: "1.2 ms before", "3 times", "and 2 more". Empty where it
    /// is there with the item and alone.
    pub when: String,
    /// Where its items spell text, the lines of it in the stretch, which a row draws in their place:
    /// a letter is seldom wide enough there to read.
    pub lines: Vec<Line>,
}

/// A line of text, without the end it was sent with, and where it lies on the axis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub at: Range<i64>,
    pub text: String,
    /// The item it begins with.
    pub first: Id,
}

/// One thing a decoder found: an item, or a line of the text its items spell.
struct Thing<'a> {
    item: &'a Item,
    line: Option<String>,
    /// Where it lies on the axis.
    at: Range<i64>,
}

/// How long `span` is taken for: an instant for a share of `extent`, the whole recording.
fn length(span: &Range<i64>, extent: &Range<i64>) -> i64 {
    let whole = extent.end.saturating_sub(extent.start);
    match span.end.saturating_sub(span.start) {
        ..=0 => (whole / INSTANT).max(1),
        long => long,
    }
}

/// How far around `span`, an item's, what `moment` says of it may lie: a view that holds the other
/// decoders' items over all of it has them all.
pub fn reach(span: &Range<i64>, extent: &Range<i64>) -> Range<i64> {
    let by = length(span, extent).saturating_mul(REACH);
    let start = span.start.saturating_sub(by).max(extent.start);
    start..span.end.saturating_add(by).min(extent.end).max(start)
}

/// Whether a note over `span` is short enough for its card to say what happened meanwhile: 0.4 s.
/// Over more than that a decoder has too much to say in a row.
pub fn of_note(span: &Range<i64>, timebase: Ratio) -> bool {
    let long = i128::from(span.end) - i128::from(span.start);
    long * i128::from(timebase.den()) * 5 <= i128::from(timebase.num()) * 2
}

/// What each of `analyses` found around `span`, on an axis of `timebase`'s ticks: an item's of
/// analysis `a`, or a note's, which is of none. Of the analyses on `a`'s own wires, only the one it
/// reads and those that read it. The stretch lies inside `extent`, the whole recording, and reaches
/// to what each found nearest; around an item that went `wrong`, as far as beside its row in the
/// list of errors too. An error of an analysis, by its place, is one that `is_error` says
/// (`Running::is_error`).
pub fn moment(
    analyses: &[Panelled<'_>],
    a: impl Into<Option<usize>>,
    span: &Range<i64>,
    wrong: bool,
    extent: &Range<i64>,
    timebase: Ratio,
    is_error: impl Fn(usize, &Item) -> bool,
) -> Moment {
    let root = |mut k: usize| {
        while let Some(under) = analyses[k].reads {
            k = under;
        }
        k
    };
    let of = a.into();
    let is_beside = |k: usize| {
        let Some(a) = of else {
            return true;
        };
        let near = analyses[a].reads == Some(k) || analyses[k].reads == Some(a);
        k != a && (root(k) != root(a) || near)
    };
    let (len, reach) = (length(span, extent), reach(span, extent));
    let mut stretch = span.start.saturating_sub(len)..span.end.saturating_add(len);
    if wrong {
        let whole = extent.end.saturating_sub(extent.start);
        let around = Stretch::around_errors([Some(len)], whole).around(span.start);
        stretch.start = stretch.start.min(around.start);
        stretch.end = stretch.end.max(around.end);
    }
    let mut found: Vec<Beside> = (0..analyses.len())
        .filter(|&k| is_beside(k))
        .map(|k| {
            let is_error = |i: &Item| is_error(k, i);
            let all = lead(&analyses[k]);
            let (mut beside, at) =
                beside(&analyses[k], k, &all, (span, &reach), timebase, is_error);
            beside.lines = all.into_iter().filter_map(Thing::spelled).collect();
            if let Some(at) = at {
                stretch.start = stretch.start.min(at.start.max(reach.start));
                stretch.end = stretch.end.max(at.end.min(reach.end));
            }
            beside
        })
        .collect();
    let start = stretch.start.max(extent.start).min(extent.end);
    let stretch = start..stretch.end.clamp(start, extent.end);
    for b in &mut found {
        (b.lines).retain(|l| l.at.start < stretch.end && stretch.start < l.at.end);
    }
    Moment {
        stretch,
        beside: found,
    }
}

/// The role a decoder gives a stretch that nobody drives, as ANNOTATIONS.md names it.
const NOBODY: &str = "neither";

/// What a wire did while an item lasted, in a few words, from its `level` as the item begins and how
/// many `edges` it has until the end; as many clocks as it rises where the decoder reads it as its
/// `clock`. `drivers` are who drove it, stretch after stretch (`Running::drivers`). The cases are
/// in testdata/view/wire.json.
pub fn wire_did(level: bool, edges: u64, clock: bool, drivers: Option<&[&str]>) -> String {
    if let Some(drivers) = drivers {
        let mut turns = drivers.to_vec();
        turns.retain(|&d| d != NOBODY);
        turns.dedup();
        return match &turns[..] {
            [] => tr!("nobody drives").to_owned(),
            [one] => tr!("{one} drives", one),
            [first, second] => tr!("{first}, then {second}", first, second),
            [first, second, third] => {
                tr!("{first}, then {second}, then {third}", first, second, third)
            }
            [first, second, ..] => tr!("{first} and {second}", first, second),
        };
    }
    match (edges, level) {
        (0, true) => tr!("high").to_owned(),
        (0, false) => tr!("low").to_owned(),
        (1, true) => tr_in!("what a wire does", "falls").to_owned(),
        (1, false) => tr_in!("what a wire does", "rises").to_owned(),
        (n, level) if clock => {
            let clocks = (n + u64::from(!level)) / 2;
            tr_n!(clocks, "{n} clock", "{n} clocks", n = grouped(clocks))
        }
        (n, _) => tr_n!(n, "{n} edge", "{n} edges", n = grouped(n)),
    }
}

/// What `an`, whose row is of `all`, says it found at `span`, and where the nearest of it lies
/// where that is apart from `span` and in `reach`.
fn beside(
    an: &Panelled<'_>,
    analysis: usize,
    all: &[Thing<'_>],
    (span, reach): (&Range<i64>, &Range<i64>),
    timebase: Ratio,
    is_error: impl Fn(&Item) -> bool,
) -> (Beside, Option<Range<i64>>) {
    let brief = |ticks: i64| format_brief(ticks, timebase, an.map.m());
    let row = |thing: Option<&Thing<'_>>, wrong, when| Beside {
        analysis,
        item: thing.map(|t| t.item.id),
        wrong,
        texts: thing.map_or(vec![], |t| t.texts(an)),
        when,
        lines: vec![],
    };
    let times = |n: usize| match n {
        1 => String::new(),
        n => tr_n!(n, "{n} time", "{n} times", n = format_count(n as i64)),
    };
    let during =
        |t: &&Thing<'_>| t.at.start < span.end.max(span.start + 1) && t.at.end > span.start;
    // What went wrong says more than what went on.
    let errors = of_kinds(an, |k| k.error);
    let errors: Vec<&Thing<'_>> = (errors.iter())
        .filter(during)
        .filter(|t| is_error(t.item))
        .collect();
    if let Some(first) = errors.first() {
        return (row(Some(first), true, times(errors.len())), None);
    }
    let there: Vec<&Thing<'_>> = all.iter().filter(during).collect();
    if let [first, others @ ..] = &there[..] {
        let late = first.at.start.saturating_sub(span.start);
        let when = if others.is_empty() {
            // Where it starts well into the item, that's what one wants to know of it.
            match late > (span.end - span.start) / 10 {
                true => tr!("{time} in", time = brief(late)),
                false => String::new(),
            }
        } else if others.iter().all(|t| t.says(an) == first.says(an)) {
            times(there.len())
        } else {
            let more = others.len();
            tr_n!(more, "and {n} more", n = format_count(more as i64))
        };
        return (row(Some(first), false, when), None);
    }
    // The gap to what lies in reach, before the span or after.
    let gap = |t: &Thing<'_>| match t.at.end <= span.start {
        true => (span.start - t.at.end, true),
        false => (t.at.start - span.end, false),
    };
    let near = (all.iter()).filter(|t| t.at.start < reach.end && t.at.end > reach.start);
    let Some(nearest) = near.min_by_key(|t| gap(t).0) else {
        return (row(None, false, String::new()), None);
    };
    let when = match gap(nearest) {
        (0, true) => tr!("right before").to_owned(),
        (0, false) => tr!("right after").to_owned(),
        (ticks, true) => tr!("{time} before", time = brief(ticks)),
        (ticks, false) => tr!("{time} after", time = brief(ticks)),
    };
    (row(Some(nearest), false, when), Some(nearest.at.clone()))
}

fn of_kinds<'a>(an: &Panelled<'a>, is: impl Fn(&KindDecl) -> bool) -> Vec<Thing<'a>> {
    (an.items.values())
        .filter(|i| an.schema.kind(i.id.kind).is_some_and(&is))
        .map(|item| Thing {
            item,
            line: None,
            at: lies(an, item),
        })
        .collect()
}

/// Its items of the row that stands for it, or the lines they spell where those are text: what a
/// board printed is a line, not the letter it began with.
fn lead<'a>(an: &Panelled<'a>) -> Vec<Thing<'a>> {
    let leads = |k: &KindDecl| k.row == an.schema.lead;
    let text =
        (Lines::of(an.schema).into_iter()).find(|l| an.schema.kind(l.kind()).is_some_and(leads));
    let Some(mut joined) = text else {
        return of_kinds(an, leads);
    };
    let kind = joined.kind();
    let of = an.items.values().filter(|i| i.id.kind == kind);
    let mut lines: Vec<_> = of.flat_map(|i| joined.push(i)).collect();
    lines.extend(joined.finish());
    let thing = |l: crate::Line| {
        let (first, last) = (
            an.items.get(l.from.first()?)?,
            an.items.get(l.from.last()?)?,
        );
        // A line's end is shown as it was sent; a row of its own needs none.
        let text = l.text.trim_end_matches("\\n").trim();
        (!text.is_empty()).then(|| Thing {
            item: first,
            line: Some(text.to_owned()),
            at: lies(an, first).start..lies(an, last).end,
        })
    };
    lines.into_iter().filter_map(thing).collect()
}

fn lies(an: &Panelled<'_>, item: &Item) -> Range<i64> {
    let end = item.end.map_or(i64::MAX, |t| an.map.axis_saturating(t));
    an.map.axis_saturating(item.start)..end
}

impl Thing<'_> {
    fn spelled(self) -> Option<Line> {
        let first = self.item.id;
        self.line.map(|text| Line {
            at: self.at,
            text,
            first,
        })
    }

    fn says(&self, an: &Panelled<'_>) -> String {
        let heading = || heading(an.schema, an.labels, an.items, self.item);
        self.line.clone().unwrap_or_else(heading)
    }

    fn texts(&self, an: &Panelled<'_>) -> Vec<String> {
        let mut texts = vec![self.says(an)];
        if self.line.is_none() {
            texts.extend(candidates(an.schema, an.labels, an.items, self.item));
            texts.dedup();
        }
        texts
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use escapement_tickwave_decode::{
        Field, FieldDecl, FieldId, FieldType, KindId, Label, Schema, Value,
    };
    use escapement_tickwave_view::format::mapping::Mapping;

    use super::*;
    use crate::Labels;

    /// As testdata/view/wire.json gives it.
    #[test]
    fn a_wire_did_what_the_shared_table_says() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/view/wire.json");
        let table = std::fs::read_to_string(path).unwrap();
        let table: serde_json::Value = serde_json::from_str(&table).unwrap();
        for row in table["tests"][0]["rows"].as_array().unwrap() {
            let args = &row["args"];
            let drivers = args["drivers"].as_array();
            let drivers: Option<Vec<&str>> =
                drivers.map(|d| d.iter().map(|d| d.as_str().unwrap()).collect());
            let did = wire_did(
                args["level"].as_bool().unwrap(),
                args["edges"].as_u64().unwrap(),
                args["clock"].as_bool().unwrap_or(false),
                drivers.as_deref(),
            );
            assert_eq!(did, row["expect"], "{args}");
        }
    }

    /// A bus that names what it moved, on its second row, its rate on the first, and what failed.
    fn bus() -> Schema {
        let to = || vec![FieldDecl::new("to", FieldType::Word { bits: 8 })];
        Schema::new(vec![
            KindDecl::new("rate").with_labels(vec![Label::default().text("100 kHz")]),
            KindDecl::new("transfer")
                .with_row(1)
                .with_fields(to())
                .with_labels(vec![
                    Label::default().text("to ").field(FieldId(0)),
                    Label::default().field(FieldId(0)),
                ]),
            KindDecl::error("refused")
                .with_row(2)
                .with_labels(vec![Label::default().text("Refused")]),
        ])
        .with_lead(1)
    }

    /// Of kind `kind` over these ticks, to address `to`.
    fn item(kind: u16, start: i64, end: i64, to: u64) -> Item {
        let mut i = Item::new(Id::new(KindId(kind), start), start);
        i.end = Some(end);
        i.fields = vec![Field::new(FieldId(0), Value::Word { bits: 8, value: to })];
        i
    }

    /// What a bus of `items` says beside an item over `span`, at 1 MHz.
    fn says(items: &[Item], span: Range<i64>) -> (String, String, bool) {
        says_but(items, span, |_| true)
    }

    /// `says`, where only what `is_error` says is an error.
    fn says_but(
        items: &[Item],
        span: Range<i64>,
        is_error: impl Fn(&Item) -> bool,
    ) -> (String, String, bool) {
        let (schema, labels) = (bus(), Labels::default());
        let none = BTreeMap::new();
        let items: BTreeMap<Id, Item> = items.iter().map(|i| (i.id, i.clone())).collect();
        let panelled = |id, items| Panelled {
            id,
            name: id,
            schema: &schema,
            labels: &labels,
            items,
            reads: None,
            map: Mapping::IDENTITY,
        };
        let analyses = [panelled("own", &none), panelled("other", &items)];
        let mhz = Ratio::integer(1_000_000).unwrap();
        let beside = moment(&analyses, 0, &span, false, &(0..200_000), mhz, |_, i| {
            is_error(i)
        })
        .beside;
        assert_eq!(beside.len(), 1);
        let b = &beside[0];
        assert_eq!(b.item.is_none(), b.texts.is_empty());
        (
            b.texts.first().cloned().unwrap_or_default(),
            b.when.clone(),
            b.wrong,
        )
    }

    #[test]
    fn a_bus_says_what_it_did_and_when() {
        let rate = item(0, 0, 100_000, 0);
        let transfer = |start, end, to| item(1, start, end, to);
        let refused = |start| item(2, start, start + 10, 0);
        let cases: [(&[Item], &str, &str, bool); 13] = [
            // A rate that holds all along isn't what it did.
            (std::slice::from_ref(&rate), "", "", false),
            (&[transfer(900, 2_500, 0x48)], "to 0x48", "", false),
            (&[transfer(1_100, 1_200, 0x48)], "to 0x48", "", false),
            (
                &[transfer(1_101, 1_200, 0x48)],
                "to 0x48",
                "101\u{a0}µs in",
                false,
            ),
            (
                &[transfer(900, 1_100, 0x48), transfer(1_300, 1_400, 0x48)],
                "to 0x48",
                "2 times",
                false,
            ),
            (
                &[
                    transfer(900, 1_100, 0x48),
                    transfer(1_300, 1_400, 0x48),
                    transfer(1_500, 1_600, 0x49),
                ],
                "to 0x48",
                "and 2 more",
                false,
            ),
            (
                &[transfer(900, 1_100, 0x48), refused(1_500), refused(1_700)],
                "Refused",
                "2 times",
                true,
            ),
            // One that only touches it is before or after it, the nearer of the two.
            (
                &[transfer(0, 700, 0x48), transfer(2_000, 2_100, 0x49)],
                "to 0x49",
                "right after",
                false,
            ),
            (
                &[transfer(0, 700, 0x48), transfer(2_400, 2_500, 0x49)],
                "to 0x48",
                "300\u{a0}µs before",
                false,
            ),
            (
                &[transfer(900, 1_000, 0x48), transfer(2_001, 2_100, 0x49)],
                "to 0x48",
                "right before",
                false,
            ),
            // An error in the stretch but not in the item isn't said to be of that moment.
            (
                &[refused(700), transfer(3_000, 3_100, 0x48)],
                "to 0x48",
                "1.00\u{a0}ms after",
                false,
            ),
            (&[transfer(62_000, 62_100, 0x48)], "", "", false),
            (
                &[transfer(61_999, 62_100, 0x48)],
                "to 0x48",
                "60.0\u{a0}ms after",
                false,
            ),
        ];
        for (k, (items, text, when, wrong)) in cases.into_iter().enumerate() {
            let expected = (text.to_owned(), when.to_owned(), wrong);
            assert_eq!(says(items, 1_000..2_000), expected, "case {k}");
        }
        // An error that a reader expects isn't what went wrong: the bus says what else it did.
        let items = [transfer(900, 1_100, 0x48), refused(1_500), refused(1_700)];
        let one_expected = says_but(&items, 1_000..2_000, |i| i.start == 1_700);
        assert_eq!(one_expected, ("Refused".into(), String::new(), true));
        let expected = says_but(&items, 1_000..2_000, |_| false);
        assert_eq!(expected, ("to 0x48".into(), String::new(), false));
        // At an instant, what holds then.
        let at = says(
            &[transfer(900, 1_100, 0x48), transfer(1_100, 1_200, 0x49)],
            1_100..1_100,
        );
        assert_eq!(at, ("to 0x49".to_owned(), String::new(), false));
    }

    /// Of a stack on the same wires, an item has beside it only what it stands on and what stands on
    /// it; and of other wires, everything.
    #[test]
    fn a_stack_has_its_neighbours_beside_an_item() {
        let (schema, labels, none) = (bus(), Labels::default(), BTreeMap::new());
        let analyses =
            [None, Some(0), Some(1), Some(2), Some(0), None, Some(5)].map(|reads| Panelled {
                id: "a",
                name: "a",
                schema: &schema,
                labels: &labels,
                items: &none,
                reads,
                map: Mapping::IDENTITY,
            });
        let of = |a: Option<usize>| -> Vec<usize> {
            let mhz = Ratio::integer(1_000_000).unwrap();
            let m = moment(&analyses, a, &(0..1), false, &(0..6), mhz, |_, _| true);
            m.beside.iter().map(|b| b.analysis).collect()
        };
        assert_eq!(of(Some(0)), [1, 4, 5, 6]);
        assert_eq!(of(Some(1)), [0, 2, 5, 6]);
        assert_eq!(of(Some(3)), [2, 5, 6]);
        assert_eq!(of(Some(5)), [0, 1, 2, 3, 4, 6]);
        assert_eq!(of(None), [0, 1, 2, 3, 4, 5, 6], "a note is of none");
    }

    /// To the tick, also where 0.4 s is no whole number of them and past what a float holds.
    #[test]
    fn a_note_of_up_to_four_tenths_of_a_second_has_its_moment() {
        let short = |ticks, rate: Ratio| of_note(&(7..7 + ticks), rate);
        let mhz = Ratio::integer(1_000_000).unwrap();
        assert!(short(0, mhz) && short(400_000, mhz) && !short(400_001, mhz));
        let odd = Ratio::new(1_000_001, 3).unwrap();
        assert!(short(133_333, odd) && !short(133_334, odd));
        let fine = Ratio::integer(1 << 55).unwrap();
        let most = (1_i64 << 56) / 5;
        assert!(short(most, fine) && !short(most + 1, fine));
    }

    /// What the stretch is around an item over `span`, beside a bus of `items`, in 100,000 ticks.
    fn stretch(span: Range<i64>, wrong: bool, items: &[Item]) -> Range<i64> {
        let (schema, labels) = (bus(), Labels::default());
        let items: BTreeMap<Id, Item> = items.iter().map(|i| (i.id, i.clone())).collect();
        let analyses = [(None, "own"), (None, "other")].map(|(reads, id)| Panelled {
            id,
            name: id,
            schema: &schema,
            labels: &labels,
            items: &items,
            reads,
            map: Mapping::IDENTITY,
        });
        let mhz = Ratio::integer(1_000_000).unwrap();
        moment(&analyses, 0, &span, wrong, &(0..100_000), mhz, |_, _| true).stretch
    }

    #[test]
    fn the_stretch_reaches_what_lies_nearest_and_stays_in_the_recording() {
        assert_eq!(stretch(10_000..11_000, false, &[]), 9_000..12_000);
        assert_eq!(stretch(10_000..10_000, false, &[]), 9_969..10_031);
        assert_eq!(stretch(200..1_200, false, &[]), 0..2_200);
        assert_eq!(stretch(99_500..100_000, false, &[]), 99_000..100_000);
        // The whole of the nearest, and only that one.
        let before = item(1, 5_000, 5_100, 0);
        let after = item(1, 20_000, 21_000, 0);
        let both = [before, after];
        assert_eq!(stretch(10_000..11_000, false, &both), 5_000..12_000);
        assert_eq!(stretch(15_000..16_000, false, &both), 14_000..21_000);
        // As far as it may reach, of one that goes on past that, or lies past it.
        let long = [item(1, 11_500, 90_000, 0)];
        assert_eq!(stretch(10_000..11_000, false, &long), 9_000..71_000);
        assert_eq!(stretch(10_000..10_010, false, &long), 9_990..10_020);
        let long = [item(1, 0, 79_500, 0)];
        assert_eq!(stretch(80_000..81_000, false, &long), 20_000..82_000);
        // What lies in the item itself needs no more room.
        assert_eq!(
            stretch(10_000..11_000, false, &[item(1, 0, 50_000, 0)]),
            9_000..12_000
        );
    }

    /// What went wrong shows what led to it and what came of it, as far as its row in the list of
    /// errors does, and further where something nearest lies past that.
    #[test]
    fn an_errors_moment_reaches_as_far_as_beside_its_row_in_the_list() {
        let row = Stretch::around_errors([Some(100)], 100_000).around(10_000);
        assert_eq!(stretch(10_000..10_100, true, &[]), row);
        assert_eq!(stretch(200..300, true, &[]), 0..5_400);
        let after = [item(1, 15_500, 15_600, 0)];
        let further = stretch(10_000..10_100, true, &after);
        assert_eq!(further, row.start..15_600);
    }

    /// It holds the stretch, wherever that reaches.
    #[test]
    fn the_reach_is_all_that_the_stretch_may_hold() {
        let all = 0..100_000;
        assert_eq!(reach(&(10_000..10_100), &all), 4_000..16_100);
        assert_eq!(reach(&(50_000..50_000), &all), 48_140..51_860);
        assert_eq!(reach(&(200..99_000), &all), all);
        let near = [item(1, 0, 90_000, 0)];
        let wrong = stretch(10_000..10_100, true, &near);
        let held = reach(&(10_000..10_100), &all);
        assert!(held.start <= wrong.start && wrong.end <= held.end);
        let far = [item(1, 10_200, 90_000, 0)];
        assert_eq!(stretch(10_000..10_100, false, &far).end, held.end);
    }

    /// A decoder of text says the line, without the end it was sent with, and counts lines.
    #[test]
    fn a_console_says_its_lines() {
        let schema = Schema::new(vec![
            KindDecl::new("byte")
                .with_fields(vec![FieldDecl::new("data", FieldType::Word { bits: 8 })])
                .with_text(FieldId(0)),
        ]);
        let sent = "\r\nERR i2c\r\nretry";
        let bytes = sent.bytes().enumerate();
        let bytes = bytes.map(|(k, b)| item(0, 100 * k as i64, 100 * k as i64 + 90, u64::from(b)));
        let items: BTreeMap<Id, Item> = bytes.map(|i| (i.id, i)).collect();
        let (labels, none) = (Labels::default(), BTreeMap::new());
        let panelled = |items| Panelled {
            id: "a",
            name: "a",
            schema: &schema,
            labels: &labels,
            items,
            reads: None,
            map: Mapping::IDENTITY,
        };
        let analyses = [panelled(&none), panelled(&items)];
        let mhz = Ratio::integer(1_000_000).unwrap();
        let of = |span| {
            let m = moment(&analyses, 0, &span, false, &(0..10_000), mhz, |_, _| true);
            let b = m.beside.into_iter().next().unwrap();
            (b.texts, b.item.map(|i| i.anchor), b.when)
        };
        let err = || vec!["ERR i2c".to_owned()];
        assert_eq!(
            of(150..190),
            (err(), Some(200), "10\u{a0}µs after".to_owned())
        );
        assert_eq!(of(500..600), (err(), Some(200), String::new()));
        assert_eq!(of(500..1_500), (err(), Some(200), "and 1 more".to_owned()));

        // Drawn are those in the stretch, also of one that says nothing of itself there.
        let drawn = |span| {
            let m = moment(&analyses, 0, &span, false, &(0..10_000), mhz, |_, _| true);
            let lines = m.beside.into_iter().next().unwrap().lines;
            let of = |l: Line| (l.at, l.text, l.first.anchor);
            lines.into_iter().map(of).collect::<Vec<_>>()
        };
        let line = |at: Range<i64>, text: &str| (at.clone(), text.to_owned(), at.start);
        let (err, retry) = (line(200..1_090, "ERR i2c"), line(1_100..1_590, "retry"));
        assert_eq!(drawn(500..600), std::slice::from_ref(&err));
        assert_eq!(drawn(500..1_100), [err, retry.clone()]);
        assert_eq!(drawn(1_500..1_600), [retry]);
    }
}
