//! Decoders that each break one rule, at one frame, edge or item. They're stopped there, and all
//! that came before stands, whatever reads the input comes in.

use super::kit::*;
use crate::{
    contract::{
        run::{Batch, Reads},
        *,
    },
    host::Bound,
    output::{Element, Id, Span, Tick},
    schema::Definition,
};
use std::sync::Mutex;

/// A clock that rises and falls each 5 ticks, from 10 on.
fn clock(edges: i64) -> Lines {
    let changes = (0..edges).map(|k| (10 + 5 * k, 0, k % 2 == 0)).collect();
    wire(1, 0, 10 + 5 * edges, changes)
}

/// Gives an item for each edge of a clock, and breaks a rule at the 200th.
struct Breaks<const RULE: u8>(Mutex<Option<Stop>>);

const EARLY_ITEM: u8 = 0;
const EARLY_PART: u8 = 1;
const EARLY_CHILD: u8 = 2;
const EARLY_ELEMENT: u8 = 3;
const EARLY_LEVEL: u8 = 4;
const NO_SUCH_LINE: u8 = 5;
const KEPT_STOP: u8 = 6;
const NO_INPUT: u8 = 7;
const KEPT_CURSOR: u8 = 8;
const TOO_MANY: u8 = 9;
const LONG_TEXT: u8 = 10;
/// Breaks one where the input ends, or where it begins again.
const EARLY_AT_THE_END: u8 = 11;
const EARLY_AFTER_A_GAP: u8 = 12;

struct Edged<'a> {
    at: Tick,
    wire: Option<Wire<'a>>,
}

/// The items so far, and the one open.
type Count = (u64, Option<Id>);

impl<const RULE: u8> WireDecoder for Breaks<RULE> {
    type State = Count;
    type Frame<'a> = Edged<'a>;

    fn definition() -> Definition {
        blank()
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self(Mutex::new(None)))
    }

    fn start(&self, _: Option<Tick>) -> Count {
        (0, None)
    }

    fn read<'a>(&self, &(n, _): &Count, wire: &mut Wire<'a>) -> Result<Edged<'a>, Stop> {
        let mut frame = Edged { at: 0, wire: None };
        let now = n == 199;
        if now && RULE == NO_INPUT {
            return Ok(frame);
        }
        if n == 0 && RULE == KEPT_STOP {
            let mut ahead = wire.clone();
            if let Err(stop) = ahead.level_at(0, Tick::MAX) {
                *self.0.lock().unwrap() = Some(stop);
            }
        }
        if now && let Some(stop) = *self.0.lock().unwrap() {
            return Err(stop);
        }
        frame.at = wire.next()?.at;
        if now {
            match RULE {
                EARLY_LEVEL => drop(wire.level_at(0, frame.at - 6)?),
                NO_SUCH_LINE => frame.at = wire.since(7),
                KEPT_CURSOR => frame.wire = Some(wire.clone()),
                _ => {}
            }
        }
        Ok(frame)
    }

    fn take(&self, (n, open): &mut Count, frame: Edged<'_>, out: &mut Out<'_>) {
        let (now, at) = (*n == 199, frame.at);
        *n += 1;
        if now && RULE == NO_INPUT {
            *n -= 1;
            return;
        }
        if now && let Some(mut wire) = frame.wire {
            while wire.next().is_ok() {}
        }
        let span = Span {
            start: at - 1,
            end: at,
        };
        if now && let Some(id) = open.take() {
            let mut item = out.again(id);
            match RULE {
                EARLY_PART => drop(item.part(A, Val::Phase, span)),
                EARLY_CHILD => drop(item.child(PART_KIND, at - 1)),
                EARLY_ELEMENT => drop(item.elements(BITS, [cell(span)])),
                _ => {}
            }
        }
        let mut item = match now {
            true if RULE == EARLY_ITEM => out.item(WHOLE_KIND, at - 1),
            _ => out.item(WHOLE_KIND, at),
        };
        if now && RULE == TOO_MANY {
            item.elements(BITS, std::iter::repeat(cell(span)));
        }
        if now && RULE == LONG_TEXT {
            item.set(A, &*"long ".repeat(60));
        }
        match open {
            None => *open = Some(item.id()),
            Some(_) => drop(item.close(at)),
        }
    }

    fn begin(&self, (n, _): &mut Count, at: Tick, out: &mut Out<'_>) {
        if RULE == EARLY_AFTER_A_GAP && *n > 0 {
            out.item(WHOLE_KIND, at - 1);
        }
    }

    fn cut(&self, _: &mut Count, cut: Cut, out: &mut Out<'_>) {
        if RULE == EARLY_AT_THE_END {
            // The last edge was 5 ticks before, and it's a whole frame's.
            out.item(WHOLE_KIND, cut.at - 5);
        }
    }
}

fn cell(cell: Span) -> Element {
    Element {
        at: cell.start,
        cell,
        value: 0,
    }
}

/// `make`'s decoder is stopped for `why`, after `items` of them.
fn stops(make: Make<'_>, lines: &Lines, items: usize, why: Breach) {
    let ran = alike(make, lines, &ways());
    assert_eq!((ran.items().count(), ran.why()), (items, Some(why)));
}

#[test]
fn a_decoder_is_stopped_at_the_frame_that_breaks_a_rule() {
    let lines = &clock(300);
    stops(&frames::<Breaks<EARLY_ITEM>>, lines, 199, Breach::Late);
    stops(&frames::<Breaks<EARLY_PART>>, lines, 199, Breach::Late);
    stops(&frames::<Breaks<EARLY_CHILD>>, lines, 199, Breach::Late);
    stops(&frames::<Breaks<EARLY_ELEMENT>>, lines, 199, Breach::Late);
    stops(&frames::<Breaks<EARLY_LEVEL>>, lines, 199, Breach::Astray);
    stops(&frames::<Breaks<NO_SUCH_LINE>>, lines, 199, Breach::Astray);
    stops(&frames::<Breaks<KEPT_CURSOR>>, lines, 199, Breach::Astray);
    stops(&frames::<Breaks<KEPT_STOP>>, lines, 199, Breach::Kept);
    stops(&frames::<Breaks<NO_INPUT>>, lines, 199, Breach::Still);
    stops(&frames::<Breaks<TOO_MANY>>, lines, 199, Breach::TooMuch);
    stops(&frames::<Breaks<LONG_TEXT>>, lines, 199, Breach::TooMuch);

    let lines = &clock_with_a_gap(100);
    stops(
        &frames::<Breaks<EARLY_AT_THE_END>>,
        lines,
        100,
        Breach::Late,
    );
    stops(
        &frames::<Breaks<EARLY_AFTER_A_GAP>>,
        lines,
        100,
        Breach::Late,
    );
}

/// Frames that each look an edge further ahead than the last, and take nothing.
struct Looks;

impl WireDecoder for Looks {
    type State = usize;
    type Frame<'a> = ();

    plain!();

    fn start(&self, _: Option<Tick>) -> usize {
        0
    }

    fn read(&self, n: &usize, wire: &mut Wire<'_>) -> Result<(), Stop> {
        let mut ahead = wire.clone();
        (0..=*n).try_for_each(|_| ahead.next().map(drop))
    }

    fn take(&self, n: &mut usize, (): (), out: &mut Out<'_>) {
        *n += 1;
        out.item(WHOLE_KIND, 0).close(0);
    }

    fn cut(&self, _: &mut usize, _: Cut, _: &mut Out<'_>) {}
}

#[test]
fn frames_that_take_nothing_are_counted_whatever_calls_they_come_in() {
    stops(&frames::<Looks>, &clock(100), 16, Breach::Still);
}

/// An item for each ten ticks, whatever the line does.
struct Ticks;

impl WireDecoder for Ticks {
    type State = Tick;
    type Frame<'a> = ();

    plain!();

    fn start(&self, _: Option<Tick>) -> Tick {
        0
    }

    fn read(&self, next: &Tick, wire: &mut Wire<'_>) -> Result<(), Stop> {
        wire.level_at(0, *next).map(drop)
    }

    fn take(&self, next: &mut Tick, (): (), out: &mut Out<'_>) {
        out.item(WHOLE_KIND, *next).close(*next);
        *next += 10;
    }

    fn cut(&self, _: &mut Tick, _: Cut, _: &mut Out<'_>) {}
}

#[test]
fn frames_that_take_time_alone_go_on_through_a_silence() {
    let ran = alike(&frames::<Ticks>, &wire(1, 0, 2000, vec![]), &ways());
    assert_eq!((ran.items().count(), ran.why()), (200, None));
}

/// Starts each item where the line came to its level before the edge that ends it. Asked first, that
/// begins the frame; `LOOKS` first, it doesn't.
struct Lows<const LOOKS: bool>;

impl<const LOOKS: bool> WireDecoder for Lows<LOOKS> {
    type State = ();
    type Frame<'a> = Span;

    plain!();

    fn start(&self, _: Option<Tick>) {}

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<Span, Stop> {
        if LOOKS {
            wire.peek()?;
        }
        let start = wire.since(0);
        let end = wire.next()?.at;
        Ok(Span { start, end })
    }

    fn take(&self, (): &mut (), s: Span, out: &mut Out<'_>) {
        out.item(WHOLE_KIND, s.start).close(s.end);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) {}
}

#[test]
fn a_frame_begins_at_the_last_edge_taken_where_that_is_asked_first() {
    let ran = alike(&frames::<Lows<false>>, &clock(100), &ways());
    assert_eq!((ran.items().count(), ran.why()), (100, None));
    stops(&frames::<Lows<true>>, &clock(100), 0, Breach::Late);
}

/// Frames that take time and no edge, the last of them back to the edge that ended the frame before:
/// a low is told from a pulse by time, in two goes.
struct Waits;

impl WireDecoder for Waits {
    type State = u8;
    type Frame<'a> = (Tick, Tick);

    plain!();

    fn start(&self, _: Option<Tick>) -> u8 {
        0
    }

    fn read(&self, n: &u8, wire: &mut Wire<'_>) -> Result<(Tick, Tick), Stop> {
        match n {
            0 => {
                let at = wire.next()?.at;
                Ok((at, at))
            }
            1 => {
                let next = wire.peek()?.at;
                wire.change_before(0, next - 2)?;
                Ok((next - 2, next - 2))
            }
            _ => {
                let since = wire.since(0);
                wire.change_before(0, since + 4)?;
                Ok((since, since + 4))
            }
        }
    }

    fn take(&self, n: &mut u8, (start, end): (Tick, Tick), out: &mut Out<'_>) {
        *n = (*n + 1) % 3;
        out.item(WHOLE_KIND, start).close(end);
    }

    fn cut(&self, _: &mut u8, _: Cut, _: &mut Out<'_>) {}
}

#[test]
fn a_frame_of_time_alone_leaves_the_last_edge_for_the_next_to_begin_at() {
    let ran = alike(&frames::<Waits>, &clock(100), &ways());
    assert_eq!(ran.why(), None);
    assert_eq!(ran.items().count(), 99 * 3 + 1);
}

/// An item over each ten edges.
struct Tens<const HOLDS: u8>;

const FIRST: u8 = 0;
const NOTHING: u8 = 1;
/// Forgets the first of them for two edges of the 30th ten.
const FORGETS: u8 = 2;
/// Keeps what it held when the input ended.
const PAST_A_GAP: u8 = 3;
/// Gives an item from before it, where the input ends.
const BEFORE_IT: u8 = 4;

impl<const HOLDS: u8> EdgeDecoder for Tens<HOLDS> {
    type State = (Option<Tick>, u32, u32);

    plain!();

    fn start(&self, _: Option<Tick>) -> Self::State {
        (None, 0, 0)
    }

    fn edge(&self, (first, n, tens): &mut Self::State, e: &Edge, out: &mut Out<'_>) {
        let from = *first.get_or_insert(e.at);
        *n += 1;
        if *n == 10 {
            out.item(WHOLE_KIND, from).close(e.at);
            (*first, *n, *tens) = (None, 0, *tens + 1);
        }
    }

    fn cut(&self, state: &mut Self::State, _: Cut, out: &mut Out<'_>) -> Option<Tick> {
        let first = state.0;
        if HOLDS == BEFORE_IT {
            out.item(WHOLE_KIND, first.unwrap_or(0) - 1);
        }
        if HOLDS != PAST_A_GAP {
            *state = (None, 0, state.2);
        }
        first
    }

    fn holds(&self, &(first, n, tens): &Self::State) -> Option<Tick> {
        match HOLDS {
            NOTHING => None,
            FORGETS if tens == 29 && (5..7).contains(&n) => None,
            _ => first,
        }
    }
}

/// `clock(n)`, then as much again after a gap.
fn clock_with_a_gap(n: i64) -> Lines {
    let mut lines = clock(n);
    let (first, by) = (lines.stretches[0].clone(), lines.end + 40);
    let changes = first.changes.iter().map(|&(t, line, l)| (t + by, line, l));
    lines.stretches.push(Stretch {
        start: by,
        end: first.end + by,
        levels: 0,
        changes: changes.collect(),
    });
    lines.end += by;
    lines
}

#[test]
fn what_a_decoder_of_edges_holds_is_asked_after_each() {
    let ran = alike(&edges::<Tens<FIRST>>, &clock_with_a_gap(1004), &ways());
    assert_eq!((ran.items().count(), ran.why()), (200, None));
    let unread = ran.told.iter().filter_map(|t| match t {
        Told::Cut(_, clear) => Some(*clear),
        _ => None,
    });
    let first = 10 + 5 * 1000;
    assert_eq!(
        unread.collect::<Vec<_>>(),
        [first, first + 10 + 5 * 1004 + 40]
    );

    let lines = &clock_with_a_gap(404);
    stops(&edges::<Tens<NOTHING>>, lines, 0, Breach::Late);
    stops(&edges::<Tens<FORGETS>>, lines, 29, Breach::Back);
    stops(&edges::<Tens<PAST_A_GAP>>, lines, 40, Breach::Back);
    stops(&edges::<Tens<BEFORE_IT>>, lines, 40, Breach::Late);
}

/// Two items at each edge, with the same anchor.
struct Twins;

impl WireDecoder for Twins {
    type State = ();
    type Frame<'a> = Tick;

    plain!();

    fn start(&self, _: Option<Tick>) {}

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<Tick, Stop> {
        Ok(wire.next()?.at)
    }

    fn take(&self, (): &mut (), at: Tick, out: &mut Out<'_>) {
        out.item(WHOLE_KIND, at).child(PART_KIND, at).close(at);
        out.item(WHOLE_KIND, at).close(at);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) {}
}

#[test]
fn items_that_share_an_anchor_are_told_apart() {
    // The line changes three times at tick 20, which is three edges.
    let changes = [(10, true), (20, false), (20, true), (20, false), (30, true)];
    let changes = changes.map(|(t, level)| (t, 0, level)).to_vec();
    let ran = alike(&frames::<Twins>, &wire(1, 0, 40, changes), &ways());
    let numbers = |t: Tick| {
        let of = ran
            .items()
            .filter(move |i| i.id.anchor == t && i.id.kind == WHOLE_KIND);
        of.map(|i| i.id.disc).collect::<Vec<_>>()
    };
    assert_eq!(numbers(10), [0, 1]);
    assert_eq!(numbers(20), [0, 1, 2, 3, 4, 5]);
}

/// An item from each select to its deselect, whose clocks are its elements as they come.
struct Selects;

impl WireDecoder for Selects {
    type State = Option<Id>;
    type Frame<'a> = Edge;

    plain!();

    fn start(&self, _: Option<Tick>) -> Self::State {
        None
    }

    fn read(&self, _: &Self::State, wire: &mut Wire<'_>) -> Result<Edge, Stop> {
        wire.next()
    }

    fn take(&self, open: &mut Self::State, e: Edge, out: &mut Out<'_>) {
        if e.fell(0) {
            *open = Some(out.item(WHOLE_KIND, e.at).id());
        } else if let Some(id) = *open {
            let mut item = out.again(id);
            if e.rose(0) {
                item.set(A, Val::Word(7));
                item.close(e.at);
                *open = None;
            } else if e.rose(1) {
                let span = Span {
                    start: e.at,
                    end: e.at + 1,
                };
                item.elements(BITS, [cell(span)]);
            }
        }
    }

    fn cut(&self, _: &mut Self::State, _: Cut, _: &mut Out<'_>) {}
}

/// Stacked: an item over each two items it is given, holding the first back; and for each element of
/// an open one it follows, an item as it comes.
struct Pairs<const HOLDS: u8>;

impl<const HOLDS: u8> StackedDecoder for Pairs<HOLDS> {
    type State = Option<Tick>;

    plain!();

    fn start(&self, _: Option<Tick>) -> Self::State {
        None
    }

    fn take(&self, first: &mut Self::State, item: &Got<'_>, out: &mut Out<'_>) {
        for e in item.elements(0) {
            out.item(PART_KIND, e.at).close(e.cell.end);
        }
        if let (Some(end), None) = (item.end(), item.parent())
            && item.word(0) != Some(7)
        {
            match first.take() {
                Some(start) => drop(out.item(WHOLE_KIND, start).close(end)),
                None => *first = Some(item.start()),
            }
        }
    }

    fn cut(&self, first: &mut Self::State, _: Cut, clear: Tick, out: &mut Out<'_>) {
        if HOLDS == BEFORE_IT {
            out.item(WHOLE_KIND, first.unwrap_or(clear) - 1);
        }
        *first = None;
    }

    fn holds(&self, first: &Self::State) -> Option<Tick> {
        first.filter(|_| HOLDS != NOTHING)
    }
}

fn reads(follows: bool) -> Vec<Reads> {
    vec![Reads {
        kind: WHOLE_KIND,
        fields: vec![A],
        seqs: vec![Some(BITS)],
        follows,
    }]
}

#[test]
fn a_stacked_decoder_gives_the_same_whatever_the_reads() {
    fn on_tens<const HOLDS: u8>(items: usize, broke: Option<Breach>) {
        // 5 tens before the gap and as many after it.
        let lines = &clock_with_a_gap(52);
        let on = |how| stacked::<Pairs<HOLDS>>(&edges::<Tens<FIRST>>, reads(false), lines, how);
        let whole = on(WHOLE);
        assert_eq!((whole.0.items().count(), whole.0.why()), (items, broke));
        // What stops it doesn't stop what it is stacked on.
        assert_eq!((whole.1.items().count(), whole.1.why()), (10, None));
        for how in ways() {
            assert!(on(how) == whole, "{how:?}");
        }
    }
    on_tens::<FIRST>(4, None);
    on_tens::<NOTHING>(0, Some(Breach::Late));
    on_tens::<BEFORE_IT>(2, Some(Breach::Late));
}

#[test]
fn a_follower_gets_an_open_items_elements_as_they_come() {
    let lines = &spi(1, 30, 6, false);
    let follow = |how| stacked::<Pairs<FIRST>>(&frames::<Selects>, reads(true), lines, how);
    let (ran, below) = follow(WHOLE);
    let elements = below.items().map(|i| i.elements.len()).sum();
    assert_eq!((ran.items().count(), ran.why()), (elements, None));
    assert!(elements > 200);
    for how in ways() {
        assert!(follow(how).0 == ran, "{how:?}");
    }
}

/// Gives an item where one it follows ends: from what a part that brings no span or cell says.
struct Ends;

impl StackedDecoder for Ends {
    type State = ();

    plain!();

    fn start(&self, _: Option<Tick>) {}

    fn take(&self, (): &mut (), item: &Got<'_>, out: &mut Out<'_>) {
        if let Some(end) = item.end() {
            out.item(WHOLE_KIND, end).close(end);
        }
    }

    fn cut(&self, (): &mut (), _: Cut, _: Tick, _: &mut Out<'_>) {}
}

/// How far its upstream had read by then is the host's to know, so nothing says where such an item
/// may start.
#[test]
fn what_is_made_of_a_part_with_no_place_is_refused() {
    let lines = &spi(1, 30, 6, false);
    for how in ways().into_iter().chain([WHOLE]) {
        let (ran, below) = stacked::<Ends>(&frames::<Selects>, reads(true), lines, how);
        assert_eq!((ran.items().count(), ran.why()), (0, Some(Breach::Late)));
        assert_eq!(below.why(), None);
    }
}

/// A value of each kind is what a stacked decoder reads back.
#[test]
fn a_field_reads_as_it_was_set() {
    use crate::output::{KindId, Need, Reason};
    let mut batch = Batch::default();
    let mut ids = Default::default();
    let mut giving = super::super::out::Giving::new(&mut batch, &mut ids);
    let given = [
        Val::Phase,
        Val::Bool(true),
        Val::Word(u64::MAX),
        Val::Name(3),
        Val::Text("µs"),
        Val::Bits(&[0xA5, 1], 9),
        Val::Unknown(Reason(2), Some(Need(1))),
    ];
    let gave = giving.frame(0, 0, |out| {
        let mut item = out.item(KindId(4), 0);
        for (k, v) in given.into_iter().enumerate() {
            item.set(crate::FieldId(k as u16), v);
            // Something else between two fields.
            item.child(PART_KIND, 0).set(A, "part");
        }
        // Fewer bytes than its bits fill, and more.
        item.set(crate::FieldId(7), Val::Bits(&[1], 12));
        item.set(crate::FieldId(8), Val::Bits(&[1, 2, 3], 7));
        Tick::MAX
    });
    assert_eq!(gave, Ok(false));
    // In another order than the kind has them.
    let reads = Reads {
        kind: KindId(4),
        fields: (0..9).rev().map(crate::FieldId).collect(),
        seqs: vec![],
        follows: true,
    };
    let got = Got {
        batch: &batch,
        item: batch.items.last().unwrap(),
        reads: &reads,
    };
    let read: Vec<_> = (0..9).rev().map(|k| got.field(k).unwrap()).collect();
    assert_eq!(read[..7], given);
    assert_eq!(read[7..], [Val::Bits(&[1, 0], 12), Val::Bits(&[1], 7)]);
    assert_eq!(got.field(9), None);
}

/// An upstream item is headed as its own analysis's views head it, by the fields the input reads.
#[test]
fn an_item_is_headed_by_the_fields_read_of_it() {
    use crate::{FieldId, FieldType, KindDecl, KindId, Label, Notation, Schema, field};
    let word = |n| field(n, FieldType::Word { bits: 8 }).in_notation(Notation::Hex);
    let label = || Label::default().text("at ").field(FieldId(1));
    let schema = Schema::new(vec![
        KindDecl::new("access")
            .with_fields(vec![word("value"), word("address")])
            .with_labels(vec![label().text(": ").field(FieldId(0)), label()]),
    ]);
    let mut batch = Batch::default();
    let mut ids = Default::default();
    let mut giving = super::super::out::Giving::new(&mut batch, &mut ids);
    let gave = giving.frame(0, 0, |out| {
        let mut item = out.item(KindId(0), 0);
        item.set(FieldId(0), Val::Word(5));
        item.set(FieldId(1), Val::Word(0xC));
        Tick::MAX
    });
    assert_eq!(gave, Ok(false));
    for (fields, want) in [(vec![1, 0], "at 0x0C: 0x05"), (vec![1], "at 0x0C")] {
        let reads = Reads {
            kind: KindId(0),
            fields: fields.into_iter().map(FieldId).collect(),
            seqs: vec![],
            follows: true,
        };
        let item = batch.items.last().unwrap();
        let got = Got {
            batch: &batch,
            item,
            reads: &reads,
        };
        assert_eq!(got.heading(&schema), want);
    }
}
