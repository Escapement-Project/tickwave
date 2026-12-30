//! What a view shows where a decoder broke a rule: every window comes to its end, holding what the
//! pass gave before the stop, and says where that was.

use super::{Asked, BindFailure, DecodeOptions, Hit, Listing, Running, SearchFor, cite::Cited};
use crate::find::Query;
use escapement_tickwave_decode::recipe::{Entry, Recipe, Registry};
use escapement_tickwave_decode::{
    Bound, Cut, Definition, Factory, Got, Id, KindDecl, KindId, Mode, Out, Refusal, Schema,
    StackedDecoder, Status, Stop, Tick, UpstreamDecl, Wire, WireDecoder,
};
use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::{Cache, Recording};
use std::ops::Range;
use std::sync::Arc;

/// The recording's length, in microseconds.
const LENGTH: Tick = 200_000;
/// The beat, and its note, that a decoder that stops gets wrong, and where the frame that gives it
/// begins: past the last beat's tick, which the frame before it read.
const WRONG: Tick = 60_000;
const STOP: Tick = WRONG - 99;

const BEAT: KindId = KindId(0);
const LONG: Id = Id::new(KindId(1), 50_000);
/// Lies in the long item.
const LATE: Id = Id::new(KindId(2), 65_000);

/// Gives a beat every 100 ticks, and two errors, a long one from 50,000 to 70,000 and a short one in
/// it. One that `STOPS` ends the beat at `WRONG` before its start.
struct Beats<const STOPS: bool>;

impl<const STOPS: bool> WireDecoder for Beats<STOPS> {
    /// The next beat.
    type State = Tick;
    type Frame<'a> = ();

    fn definition() -> Definition {
        let schema = Schema::new(vec![
            KindDecl::new("beat"),
            KindDecl::error("long").with_row(1),
            KindDecl::error("late").with_row(1),
        ]);
        Definition::new(if STOPS { "stops" } else { "beats" }, 1, schema)
            .with_versions(1, 1)
            .with_ports(["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, from: Option<Tick>) -> Tick {
        from.unwrap_or(0)
    }

    fn begin(&self, next: &mut Tick, at: Tick, _: &mut Out<'_>) {
        *next = (at.max(*next) as u64).next_multiple_of(100) as Tick;
    }

    fn read(&self, &next: &Tick, wire: &mut Wire<'_>) -> Result<(), Stop> {
        wire.level_at(0, next).map(drop)
    }

    fn take(&self, next: &mut Tick, (): (), out: &mut Out<'_>) {
        let t = *next;
        *next += 100;
        if t == LONG.anchor {
            out.item(LONG.kind, t);
        }
        if t == LATE.anchor && !STOPS {
            out.item(LATE.kind, t).close(t + 40);
        }
        if t == 70_000 && !STOPS {
            out.again(LONG).close(t);
        }
        let end = if STOPS && t == WRONG { t - 1 } else { t + 40 };
        out.item(BEAT, t).close(end);
    }

    fn cut(&self, _: &mut Tick, _: Cut, _: &mut Out<'_>) {}
}

/// Gives a note for each beat. One that `STOPS` ends the note at `WRONG` before its start.
struct Notes<const STOPS: bool>;

impl<const STOPS: bool> StackedDecoder for Notes<STOPS> {
    type State = ();

    fn definition() -> Definition {
        let up = UpstreamDecl::new("in", Mode::Whole).with_kinds(["beat"]);
        let name = if STOPS { "stops-notes" } else { "notes" };
        Definition::new(name, 1, Schema::new(vec![KindDecl::new("note")]))
            .with_versions(1, 1)
            .with_inputs([up])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn take(&self, (): &mut (), beat: &Got<'_>, out: &mut Out<'_>) {
        let t = beat.start();
        let end = if STOPS && t == WRONG { t - 1 } else { t + 40 };
        out.item(KindId(0), t).close(end);
    }

    fn cut(&self, (): &mut (), _: Cut, _: Tick, _: &mut Out<'_>) {}
}

/// Lines `a` and `b`, each changing every 10 ticks, a tick a microsecond.
fn recording() -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let line = |n: &str| DeclaredChannel::new(n.into(), DeclaredKind::digital(false));
    let source = SourceHeader::new(SourceFormat::Other("t".into()), timebase);
    let d = Declaration::new(timebase, vec![line("a"), line("b")], vec![source]);
    let mut w = Writer::new(d.with_overview_shift(6), WriteOptions::default()).unwrap();
    let mut bytes = w.take_output();
    for t in (1..LENGTH).step_by(10) {
        w.edge(0, t).unwrap();
        w.edge(1, t).unwrap();
    }
    bytes.extend(w.take_output());
    let finished = w.finish(LENGTH, &[LENGTH; 2], Finish::default()).unwrap();
    bytes.extend(&finished.tail);
    bytes
}

/// The chain of `wire` on line `line`, and `notes` on it.
fn chain(line: &str, wire: &str, notes: &str) -> String {
    format!(
        "[[decode]]\nid = \"{line}\"\ndecoder = \"{wire}\"\nversion = 1\nlabel = \"{}\"\n\
         inputs = {{ line = \"{line}\" }}\n\
         [[decode]]\nid = \"{line}-notes\"\ndecoder = \"{notes}\"\nversion = 1\n\
         label = \"Notes {line}\"\ninputs = {{ in = {{ analysis = \"{line}\" }} }}\n",
        line.to_uppercase(),
    )
}

/// The chain of which the wire decoder stops, and the one of which the stacked decoder does.
const STOPPING: [(&str, &str); 2] = [("stops", "notes"), ("beats", "stops-notes")];

fn bound(tables: &str) -> Running {
    let registry = Registry {
        decoders: vec![
            Entry::new("Beats", Factory::frames::<Beats<false>>()),
            Entry::new("Stops", Factory::frames::<Beats<true>>()),
            Entry::new("Notes", Factory::items::<Notes<false>>()),
            Entry::new("Stops notes", Factory::items::<Notes<true>>()),
        ],
        presets: vec![],
    };
    let bytes = recording();
    let open = move || -> Result<Arc<Recording>, BindFailure> {
        let rec = Recording::open(Arc::new(bytes.clone()), Cache::new(1 << 20))?;
        Ok(Arc::new(rec))
    };
    let recipe = Recipe::parse(tables).unwrap();
    Running::bind(&open, &registry, &recipe, &DecodeOptions::default()).unwrap()
}

fn asked(window: Range<i64>) -> Asked {
    Asked {
        window,
        width: 1000.0,
        per_second: 1e6,
    }
}

/// Steps until nothing is left to do, which has to come.
fn settle(r: &mut Running) {
    for _ in 0..100_000 {
        if !(r.host.step().unwrap() | r.after_step()) {
            return;
        }
    }
    panic!("it never settles");
}

/// What lane `k` draws over `window`: the anchors of the items meeting it, where it is settled to,
/// where it stopped, and whether it's provisional.
fn drawn(r: &Running, k: usize, window: &Range<i64>) -> (Vec<Tick>, Tick, Option<Tick>, bool) {
    let s = r.source(k, window);
    let meets = |i: &&escapement_tickwave_decode::Item| {
        i.start < window.end && i.end.is_none_or(|e| e > window.start)
    };
    (
        s.items
            .values()
            .filter(meets)
            .map(|i| i.id.anchor)
            .collect(),
        s.settled,
        s.stopped.map(|s| s.at),
        s.provisional,
    )
}

/// The anchors of the beats from `from` to `to`.
fn beats(from: Tick, to: Tick) -> Vec<Tick> {
    (from..to).step_by(100).collect()
}

#[test]
fn a_window_holds_what_came_before_a_stop_and_ends_there() {
    let (before, across, past) = (
        20_000..22_000,
        WRONG - 1_000..WRONG + 1_000,
        100_000..102_000,
    );
    for (wire, notes) in STOPPING {
        let mut r = bound(&chain("a", wire, notes));
        // The first asked for has a chain to replace, and the others are asked for one after
        // another as a view that pans asks.
        settle(&mut r);
        for (window, given) in [
            (&before, beats(20_000, 22_000)),
            (&across, beats(WRONG - 1_000, WRONG)),
            (&past, vec![]),
        ] {
            r.ask(&asked(window.clone())).unwrap();
            settle(&mut r);
            assert!(!r.deriving(0, window) && !r.deriving(1, window));
            let (items, settled, stop, provisional) = drawn(&r, 1, window);
            assert_eq!((items, stop), (given, Some(STOP)), "{wire}, {window:?}");
            assert!(!provisional && settled >= window.end.min(STOP));
            assert!(window == &before || settled == STOP, "{settled}");
        }
        // The wire decoder's own lane goes on where only the one stacked on it stopped. The long
        // item is open at the stop.
        r.ask(&asked(across.clone())).unwrap();
        settle(&mut r);
        let (items, settled, stop, _) = drawn(&r, 0, &across);
        let mut given = match wire {
            "stops" => beats(WRONG - 1_000, WRONG),
            _ => beats(WRONG - 1_000, WRONG + 1_000),
        };
        given.push(LONG.anchor);
        given.sort_unstable();
        let mut items = items;
        items.sort_unstable();
        assert_eq!(items, given, "{wire}");
        let long = &r.source(0, &across).items[&LONG];
        match wire {
            "stops" => assert_eq!((settled, stop, long.status), (STOP, Some(STOP), None)),
            _ => assert_eq!((stop, long.status), (None, None)),
        }
    }
}

/// A stretch decoded aside comes to its end too, and says where the stop was.
#[test]
fn a_stretch_aside_holds_what_came_before_a_stop_and_ends_there() {
    let axes = [WRONG - 1_000..WRONG + 1_000, 100_000..102_000];
    for (wire, notes) in STOPPING {
        let mut r = bound(&chain("a", wire, notes));
        r.read_aside(&axes.clone().map(|axis| (1, axis)));
        while r.after_step() | r.aside_step() | r.host.step().unwrap() {}
        for (axis, given) in axes.iter().zip([beats(WRONG - 1_000, WRONG), vec![]]) {
            let s = r.aside(1, axis).unwrap().expect("a stretch decoded");
            let within = s.items.values().map(|i| i.id.anchor);
            let within: Vec<Tick> = within.filter(|t| axis.contains(t)).collect();
            assert_eq!(within, given, "{wire}, {axis:?}");
            assert_eq!(s.stopped.map(|s| s.at), Some(STOP), "{wire}, {axis:?}");
        }
    }
}

#[test]
fn a_window_ahead_of_the_pass_gives_way_where_the_pass_stops_before_it() {
    let window = 100_000..102_000;
    for (wire, notes) in STOPPING {
        let mut r = bound(&chain("a", wire, notes));
        r.ask(&asked(window.clone())).unwrap();
        for _ in 0..10 {
            r.host.step().unwrap();
            r.after_step();
        }
        let ahead = drawn(&r, 1, &window);
        assert_eq!(
            (ahead.0, ahead.2, ahead.3),
            (beats(100_000, 102_000), None, true)
        );
        settle(&mut r);
        assert_eq!(
            drawn(&r, 1, &window),
            (vec![], STOP, Some(STOP), false),
            "{wire}"
        );
    }
}

/// A provisional window can come to a stop of its own, which says nothing of the pass's.
#[test]
fn a_window_ahead_of_the_pass_says_nothing_of_where_it_stops_itself() {
    let window = WRONG - 1_000..WRONG + 1_000;
    let mut r = bound(&chain("a", "stops", "notes"));
    r.ask(&asked(window.clone())).unwrap();
    for _ in 0..10 {
        r.host.step().unwrap();
        r.after_step();
    }
    let (items, settled, stop, provisional) = drawn(&r, 0, &window);
    assert_eq!(items, beats(WRONG - 1_000, WRONG));
    assert!(
        provisional && stop.is_none() && settled <= STOP,
        "{settled}"
    );
}

#[test]
fn a_stop_is_said_on_every_line_that_says_how_far_a_pass_is() {
    let mut r = bound(&chain("a", "stops", "notes"));
    let why = "an end before its start (a/beat/60000)";
    assert_eq!(r.pass_says(0), "decoding, 0 %: 0 items so far");
    settle(&mut r);
    assert_eq!((r.done(0), r.done(1)), (None, None));
    assert!(r.reached(0).over() && r.reached(1).over());
    assert_eq!(
        [r.pass_says(0), r.pass_says(1)],
        [
            format!("stopped at 59.901\u{a0}ms, 600 items: {why}"),
            "stopped at 59.901\u{a0}ms, 600 items, with A, which it reads".to_owned(),
        ]
    );
    let says = |k| r.stop_says(k, r.source(k, &(0..LENGTH)).stopped.unwrap());
    assert_eq!(says(0), format!("A stopped at 59.901\u{a0}ms: {why}"));
    assert_eq!(
        says(1),
        "Notes a stopped at 59.901\u{a0}ms with A, which it reads"
    );
    let stop = r.source(0, &(0..LENGTH)).stopped.unwrap();
    assert_eq!(
        r.stop_tip(0, stop),
        format!("A stopped at 59.901\u{a0}ms\n{why}")
    );
    // Said once, for the decoder that broke the rule.
    let line = (r.record_line_plainly(), r.record_line());
    assert_eq!(
        line,
        (Some("A stopped at 59.901\u{a0}ms".into()), Some(says(0)))
    );
    // Where there is nothing to list, up to the stop or past it.
    assert_eq!(r.stopped_before(0, &(0..STOP)), None);
    assert_eq!(r.stopped_before(0, &(0..STOP + 1)), Some(says(0)));
    assert_eq!(r.stopped_before(1, &(100_000..102_000)), Some(says(1)));

    // A stacked decoder's own stop leaves the one it reads as it was.
    let mut r = bound(&chain("a", "beats", "stops-notes"));
    settle(&mut r);
    assert_eq!(r.pass_says(0), "decoded: 2,002 items");
    let line = r.record_line_plainly();
    assert_eq!(line.as_deref(), Some("Notes a stopped at 59.901\u{a0}ms"));
}

/// The passes grow together: `b`'s stops, and `a`'s has come as far.
#[test]
fn the_line_goes_on_about_the_passes_a_stop_leaves_under_way() {
    let tables = [chain("a", "beats", "notes"), chain("b", "stops", "notes")].concat();
    let mut r = bound(&tables);
    while r.host.stopped(r.lanes[3].id).is_none() {
        assert!(r.host.step().unwrap());
        r.after_step();
    }
    let none = "as the recording has no decode record";
    assert_eq!(
        r.record_line_plainly(),
        Some(format!(
            "B stopped at 59.901\u{a0}ms; decoding from the start, 25 %, {none}"
        ))
    );
    settle(&mut r);
    let line = r.record_line_plainly();
    assert_eq!(line.as_deref(), Some("B stopped at 59.901\u{a0}ms"));
}

#[test]
fn an_item_cited_past_a_stop_is_missing_and_says_so() {
    let mut r = bound(&chain("a", "stops", "notes"));
    let citations = [
        "a/beat/59800",
        "a/beat/59850",
        "a/beat/60000",
        "a/long/50000",
        "a-notes/note/100000",
    ];
    assert!(citations.iter().all(|c| r.watch(c)));
    let states = |r: &Running| -> Vec<String> {
        (r.cites.iter())
            .map(|c| match &c.state {
                Cited::Current { .. } => "current".to_owned(),
                Cited::Pending(why) => format!("pending: {why}"),
                Cited::Missing(why) => why.clone(),
            })
            .collect()
    };
    settle(&mut r);
    let says = [
        "current",
        "the decoder finds no item there with these settings",
        "A stopped before it, at 59.901\u{a0}ms",
        "A stopped before it closed, at 59.901\u{a0}ms",
        "Notes a stopped before it, at 59.901\u{a0}ms",
    ];
    assert_eq!(states(&r), says);

    // One asked for later is derived again, and comes to the same.
    let mut r = bound(&chain("a", "stops", "notes"));
    settle(&mut r);
    assert!(citations.iter().all(|c| r.request_citation(c).unwrap()));
    settle(&mut r);
    let mut says = says.map(str::to_owned);
    says[1] = "the decoder finds no item there".into();
    assert_eq!(states(&r), says);
}

#[test]
fn a_list_and_a_walk_past_a_stop_come_to_an_end() {
    for (wire, notes) in STOPPING {
        let mut r = bound(&chain("a", wire, notes));
        // Asked for before the pass has counted the span.
        let span = WRONG - 1_000..100_000;
        assert_eq!(r.list_span(1, span.clone()).unwrap(), Listing::Waiting);
        r.walk_span(0..LENGTH, &[(1, KindId(0))], None).unwrap();
        settle(&mut r);
        assert_eq!(r.listed(), Some(Listing::Listed), "{wire}");
        let listed = r.listed_store(1).unwrap().items();
        assert_eq!(listed.len(), 10, "{wire}");
        assert!((listed.values()).all(|i| i.status == Some(Status::Complete)));
        let walked = r.walked().unwrap();
        assert!(walked.done && walked.failed.is_none());
        assert_eq!(walked.starts, [(0, beats(0, WRONG))], "{wire}");
    }
}

/// A find over a capture whose decoder stopped tells how far it looked, not that it looked at the
/// whole of it; one that ends before the stop has nothing to say of it.
#[test]
fn a_find_past_a_stop_says_how_far_it_looked() {
    let find = |r: &mut Running, axis: Range<i64>| {
        let beat = Query::parse("beat").unwrap();
        r.find_matches(beat, Some(0), axis, vec![]);
        settle(r);
        let f = r.search(SearchFor::Find).unwrap();
        assert!(f.over());
        let line = r.find_line(f.count()).unwrap();
        (line, r.search_short(SearchFor::Find))
    };
    let mut r = bound(&chain("a", "stops", "notes"));
    let (line, short) = find(&mut r, 0..LENGTH);
    assert_eq!(line, "600 found, up to 59.901\u{a0}ms");
    assert!(short.unwrap().starts_with("A stopped at 59.901\u{a0}ms: "));
    let before = ("10 found in the span".to_owned(), None);
    assert_eq!(find(&mut r, 20_000..21_000), before);
}

/// The errors before a stop are found, one still open there too, and those of the other chain
/// whole. A stop is said where errors may be missing for it: not one of a decoder that gives none.
#[test]
fn the_errors_up_to_a_stop_are_found_and_the_stop_is_said() {
    for (wire, notes) in STOPPING {
        let mut r = bound(&[chain("a", wire, notes), chain("b", "beats", "notes")].concat());
        r.find_errors();
        assert_eq!(r.search_short(SearchFor::Errors), None);
        settle(&mut r);
        let e = r.search(SearchFor::Errors).unwrap();
        assert!(e.over() && e.through() == LENGTH);
        let (found, short) = match wire {
            "stops" => {
                let stop = r.host.stopped(r.lanes[0].id).unwrap();
                (
                    vec![(0, LONG), (2, LONG), (2, LATE)],
                    Some(r.stop_says(0, stop)),
                )
            }
            _ => (vec![(0, LONG), (2, LONG), (0, LATE), (2, LATE)], None),
        };
        assert_eq!(errors(&r), found, "{wire}");
        assert_eq!(r.search_short(SearchFor::Errors), short, "{wire}");
    }
}

/// Errors that run on past the piece they start in are found once, though the next piece holds them
/// too.
#[test]
fn errors_open_at_a_pieces_end_are_found_once() {
    let mut r = bound(&chain("b", "beats", "notes"));
    settle(&mut r);
    r.fetches = true;
    r.find_errors();
    for to in [LONG.anchor + 1, LATE.anchor + 1] {
        let plan = r.plan_search(1 << 20, |_, _| false).unwrap();
        let search = plan.unwrap_or_else(|| panic!("no piece to {to}")).search;
        r.search_on(search, 0, to);
        settle(&mut r);
    }
    assert!(r.search(SearchFor::Errors).unwrap().over());
    assert_eq!(errors(&r), [(0, LONG), (0, LATE)]);
}

/// The errors found, each by its lane and id.
fn errors(r: &Running) -> Vec<(usize, Id)> {
    let rows = r.search(SearchFor::Errors).unwrap().rows(None);
    rows.map(|hit| match hit {
        Hit::Item(lane, m) => (lane, m.id),
        Hit::Note(_) => unreachable!("an error is an item"),
    })
    .collect()
}
