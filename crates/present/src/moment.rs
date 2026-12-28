//! What the rest of a capture's decoders found while an item lasted: of each, what to draw beside
//! it on one stretch of time, and in a few words what it is and when. A card shows it, so that
//! somebody who looks at a bus error sees what else went on.

use std::ops::Range;

use escapement_tickwave_decode::{Id, Item, KindDecl, grouped};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::{format_brief, format_count};

use crate::selected::Panelled;
use crate::{Lines, candidates, heading};

/// How many times as long as the item the stretch may reach to either side of it, for what lies
/// nearest there.
const REACH: i64 = 60;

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
}

/// One thing a decoder found: an item, or a line of the text its items spell.
struct Thing<'a> {
    item: &'a Item,
    line: Option<String>,
    /// Where it lies on the axis.
    at: Range<i64>,
}

/// What each of `analyses` found around `span`, an item's of analysis `a`, on an axis of
/// `timebase`'s ticks. An instant is taken for `least` long. Of the analyses on `a`'s own wires,
/// only the one it reads and those that read it. The stretch lies inside `extent`, and reaches to
/// what each found nearest.
pub fn moment(
    analyses: &[Panelled<'_>],
    a: usize,
    span: &Range<i64>,
    least: i64,
    extent: &Range<i64>,
    timebase: Ratio,
) -> Moment {
    let root = |mut k: usize| {
        while let Some(under) = analyses[k].reads {
            k = under;
        }
        k
    };
    let near = |k: usize| analyses[a].reads == Some(k) || analyses[k].reads == Some(a);
    let len = (span.end.saturating_sub(span.start)).max(least).max(1);
    let to = |lengths: i64| {
        let by = len.saturating_mul(lengths);
        span.start.saturating_sub(by)..span.end.saturating_add(by)
    };
    let (mut stretch, reach) = (to(1), to(REACH));
    let beside = (0..analyses.len())
        .filter(|&k| k != a && (root(k) != root(a) || near(k)))
        .map(|k| {
            let (beside, at) = beside(&analyses[k], k, span, &reach, timebase);
            if let Some(at) = at {
                stretch.start = stretch.start.min(at.start.max(reach.start));
                stretch.end = stretch.end.max(at.end.min(reach.end));
            }
            beside
        })
        .collect();
    let start = stretch.start.max(extent.start).min(extent.end);
    Moment {
        stretch: start..stretch.end.clamp(start, extent.end),
        beside,
    }
}

/// The role a decoder gives a stretch that nobody drives, as ANNOTATIONS.md names it.
const NOBODY: &str = "neither";

/// What a wire did while an item lasted, in a few words, from its `level` as the item begins and how
/// many `edges` it has until the end; as many clocks as it rises where the decoder reads it as its
/// `clock`. `drivers` are who drove it, stretch after stretch (`Running::drivers`). The cases are in testdata/view/wire.json.
pub fn wire_did(level: bool, edges: u64, clock: bool, drivers: Option<&[&str]>) -> String {
    if let Some(drivers) = drivers {
        let mut turns = drivers.to_vec();
        turns.retain(|&d| d != NOBODY);
        turns.dedup();
        return match &turns[..] {
            [] => "nobody drives".to_owned(),
            [one] => format!("{one} drives"),
            [_, _] | [_, _, _] => turns.join(", then "),
            [one, other, ..] => format!("{one} and {other}"),
        };
    }
    let count = |n: u64, of| format!("{} {of}{}", grouped(n), if n == 1 { "" } else { "s" });
    match (edges, level) {
        (0, true) => "high".to_owned(),
        (0, false) => "low".to_owned(),
        (1, true) => "falls".to_owned(),
        (1, false) => "rises".to_owned(),
        (n, level) if clock => count((n + u64::from(!level)) / 2, "clock"),
        (n, _) => count(n, "edge"),
    }
}

/// What `an` says it found at `span`, and where the nearest of it lies where that is apart from
/// `span` and in `reach`.
fn beside(
    an: &Panelled<'_>,
    analysis: usize,
    span: &Range<i64>,
    reach: &Range<i64>,
    timebase: Ratio,
) -> (Beside, Option<Range<i64>>) {
    let brief = |ticks: i64| format_brief(ticks, timebase, an.map.m());
    let row = |thing: Option<&Thing<'_>>, wrong, when| Beside {
        analysis,
        item: thing.map(|t| t.item.id),
        wrong,
        texts: thing.map_or(vec![], |t| t.texts(an)),
        when,
    };
    let times = |n: usize| match n {
        1 => String::new(),
        n => format!("{} times", format_count(n as i64)),
    };
    let during =
        |t: &&Thing<'_>| t.at.start < span.end.max(span.start + 1) && t.at.end > span.start;
    // What went wrong says more than what went on.
    let errors = of_kinds(an, |k| k.error);
    let errors: Vec<&Thing<'_>> = errors.iter().filter(during).collect();
    if let Some(first) = errors.first() {
        return (row(Some(first), true, times(errors.len())), None);
    }
    let all = lead(an);
    let there: Vec<&Thing<'_>> = all.iter().filter(during).collect();
    if let [first, others @ ..] = &there[..] {
        let late = first.at.start.saturating_sub(span.start);
        let when = if others.is_empty() {
            // Where it starts well into the item, that's what one wants to know of it.
            match late > (span.end - span.start) / 10 {
                true => format!("{} in", brief(late)),
                false => String::new(),
            }
        } else if others.iter().all(|t| t.says(an) == first.says(an)) {
            times(there.len())
        } else {
            format!("and {} more", format_count(others.len() as i64))
        };
        return (row(Some(first), false, when), None);
    }
    // The gap to what lies in reach, before the span or after.
    let gap = |t: &Thing<'_>| match t.at.end <= span.start {
        true => (span.start - t.at.end, "before"),
        false => (t.at.start - span.end, "after"),
    };
    let near = (all.iter()).filter(|t| t.at.start < reach.end && t.at.end > reach.start);
    let Some(nearest) = near.min_by_key(|t| gap(t).0) else {
        return (row(None, false, String::new()), None);
    };
    let when = match gap(nearest) {
        (0, side) => format!("right {side}"),
        (ticks, side) => format!("{} {side}", brief(ticks)),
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
        let beside = moment(&analyses, 0, &span, 100, &(0..200_000), mhz).beside;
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
        let of = |a| -> Vec<usize> {
            let mhz = Ratio::integer(1_000_000).unwrap();
            let m = moment(&analyses, a, &(0..1), 1, &(0..6), mhz);
            m.beside.iter().map(|b| b.analysis).collect()
        };
        assert_eq!(of(0), [1, 4, 5, 6]);
        assert_eq!(of(1), [0, 2, 5, 6]);
        assert_eq!(of(3), [2, 5, 6]);
        assert_eq!(of(5), [0, 1, 2, 3, 4, 6]);
    }

    /// What the stretch is around an item over `span`, beside a bus of `items`, in 100,000 ticks.
    fn stretch(span: Range<i64>, least: i64, items: &[Item]) -> Range<i64> {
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
        moment(&analyses, 0, &span, least, &(0..100_000), mhz).stretch
    }

    #[test]
    fn the_stretch_reaches_what_lies_nearest_and_stays_in_the_recording() {
        assert_eq!(stretch(10_000..11_000, 0, &[]), 9_000..12_000);
        assert_eq!(stretch(10_000..10_000, 500, &[]), 9_500..10_500);
        assert_eq!(stretch(200..1_200, 0, &[]), 0..2_200);
        assert_eq!(stretch(99_500..100_000, 0, &[]), 99_000..100_000);
        // The whole of the nearest, and only that one.
        let before = item(1, 5_000, 5_100, 0);
        let after = item(1, 20_000, 21_000, 0);
        let both = [before, after];
        assert_eq!(stretch(10_000..11_000, 0, &both), 5_000..12_000);
        assert_eq!(stretch(15_000..16_000, 0, &both), 14_000..21_000);
        // As far as it may reach, of one that goes on past that, or lies past it.
        let long = [item(1, 11_500, 90_000, 0)];
        assert_eq!(stretch(10_000..11_000, 0, &long), 9_000..71_000);
        assert_eq!(stretch(10_000..10_010, 0, &long), 9_990..10_020);
        let long = [item(1, 0, 79_500, 0)];
        assert_eq!(stretch(80_000..81_000, 0, &long), 20_000..82_000);
        // What lies in the item itself needs no more room.
        assert_eq!(
            stretch(10_000..11_000, 0, &[item(1, 0, 50_000, 0)]),
            9_000..12_000
        );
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
            let m = moment(&analyses, 0, &span, 1, &(0..10_000), mhz);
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
    }
}
