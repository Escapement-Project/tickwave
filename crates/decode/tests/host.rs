//! The host's rules, on synthetic analyses: what it binds and refuses, the passes, checkpoints and
//! windows it runs, and what it hands over of them.

mod common;

use common::*;
use escapement_tickwave_decode::{
    AnalysisId, BindError, Bound, CONTRACT, CheckpointError, Definition, ElementType, Factory,
    FieldDecl, FieldId, FieldType, Host, HostOptions, Id, InputDecl, InputId, InputSpec, Item,
    Keeping, KindDecl, LinkDecl, LinkId, LinkTo, MAX_PHRASE, Measure, Mode, Name, Notation,
    PortDecl, Ref, RunView, Schema, SchemaError, Seek, Setting, SettingDecl, SettingId, Source,
    SourceError, Span, Status, Store, Tick, TickLength, Time, UpstreamDecl, Value, Window,
    WindowId, WireRead, field, name, seq,
};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// A decoder of `def` that gives nothing, on a wire with nothing on it, added to a host of its own.
fn alone(def: Definition) -> Result<AnalysisId, BindError> {
    let input = on_wire(Nothing::default());
    swallow(&mut Host::default(), "alone", Arc::new(def), input, &[])
}

fn options(f: impl FnOnce(&mut HostOptions)) -> HostOptions {
    let mut o = HostOptions::default();
    f(&mut o);
    o
}

/// Analysis `a`'s run in window chain `w`, which is live.
fn win(h: &Host, w: WindowId, a: AnalysisId) -> RunView<'_> {
    h.window_run(w, a).unwrap()
}

/// Those of `items` that meet `w`, each with its end and how many fields it has.
fn meeting(items: &BTreeMap<Id, Item>, w: Span) -> Vec<(Id, Option<Tick>, usize)> {
    let meets = |i: &&Item| i.start < w.end && i.end.is_none_or(|e| e > w.start);
    let there = items.values().filter(meets);
    there.map(|i| (i.id, i.end, i.fields.len())).collect()
}

#[test]
fn a_decoder_built_for_another_contract_is_refused_when_added() {
    let with = |contract| {
        let mut def = (*toy()).clone();
        def.contract = contract;
        alone(def)
    };
    for built in [0, CONTRACT - 1, CONTRACT + 1] {
        let decoder = name("toy");
        assert_eq!(with(built), Err(BindError::Contract { decoder, built }));
    }
    assert!(with(CONTRACT).is_ok());
}

#[test]
fn a_schema_and_its_inputs_are_checked_when_added() {
    let kind = |name_: &'static str, parents: Vec<Name>, fields, links| {
        KindDecl::new(name_)
            .with_parents(parents)
            .with_fields(fields)
            .with_links(links)
    };
    let schema = |kinds: Vec<KindDecl>| {
        let mut s = toy_schema();
        s.kinds = kinds;
        s
    };
    let to = |l: LinkTo| vec![LinkDecl::new("l", vec![l])];
    let refused = [
        (
            schema(vec![
                kind("k", vec![], vec![], vec![]),
                kind("k", vec![], vec![], vec![]),
            ]),
            SchemaError::Duplicate {
                kind: name("k"),
                name: name("k"),
            },
        ),
        (
            schema(vec![kind("k", vec![name("nobody")], vec![], vec![])]),
            SchemaError::UnknownParent {
                kind: name("k"),
                parent: name("nobody"),
            },
        ),
        (
            schema(vec![kind(
                "k",
                vec![],
                vec![field("w", FieldType::Word { bits: 0 })],
                vec![],
            )]),
            SchemaError::OverBound {
                kind: name("k"),
                name: name("w"),
            },
        ),
        (
            schema(vec![kind(
                "k",
                vec![],
                vec![field("w", FieldType::Name(vec![]))],
                vec![],
            )]),
            SchemaError::EmptyNames {
                kind: name("k"),
                name: name("w"),
            },
        ),
        (
            schema(vec![kind(
                "k",
                vec![],
                vec![],
                to(LinkTo::Own(name("elsewhere"))),
            )]),
            SchemaError::UnknownLinkTarget {
                kind: name("k"),
                role: name("l"),
                to: name("elsewhere"),
            },
        ),
        (
            schema(vec![kind(
                "k",
                vec![],
                vec![],
                to(LinkTo::Upstream(name("pulse"))),
            )]),
            SchemaError::UnknownLinkTarget {
                kind: name("k"),
                role: name("l"),
                to: name("pulse"),
            },
        ),
        (
            schema(vec![kind("", vec![], vec![], vec![])]),
            SchemaError::BadName,
        ),
        (toy_schema().with_open_at_most(0), SchemaError::OpenBound(0)),
        (
            schema(vec![kind(
                "k",
                vec![],
                vec![field("w", FieldType::Name(vec![name("a"), name("")]))],
                vec![],
            )]),
            SchemaError::BadName,
        ),
        (
            schema(vec![kind(
                "k",
                vec![],
                vec![field("w", FieldType::Name(vec![name("a"), name("a")]))],
                vec![],
            )]),
            SchemaError::Duplicate {
                kind: name("k"),
                name: name("a"),
            },
        ),
        (
            schema(vec![KindDecl::new("k").with_sequences(vec![seq(
                "s",
                ElementType::Name((0..=256).map(|n| Name::from(n.to_string())).collect()),
            )])]),
            SchemaError::OverBound {
                kind: name("k"),
                name: name("s"),
            },
        ),
        (
            schema(vec![
                KindDecl::new("k").with_sequences(vec![seq("s", ElementType::Lines(16))]),
            ]),
            SchemaError::ElementLines {
                kind: name("k"),
                sequence: name("s"),
                lines: 16,
            },
        ),
        (
            schema(vec![
                KindDecl::new("k").with_sequences(vec![seq("s", ElementType::Name(vec![]))]),
            ]),
            SchemaError::EmptyNames {
                kind: name("k"),
                name: name("s"),
            },
        ),
        (
            schema(vec![KindDecl::new("k").with_sequences(vec![seq(
                "s",
                ElementType::Name(vec![name("x"); 2]),
            )])]),
            SchemaError::Duplicate {
                kind: name("k"),
                name: name("x"),
            },
        ),
        (
            toy_schema().with_roles(["probe", "target", "probe"]),
            SchemaError::DuplicateRole(name("probe")),
        ),
        (
            schema(vec![kind(
                "k",
                vec![],
                vec![],
                vec![
                    LinkDecl::new("l", vec![LinkTo::Own(name("k"))]),
                    LinkDecl::new("l", vec![LinkTo::Own(name("k"))]),
                ],
            )]),
            SchemaError::Duplicate {
                kind: name("k"),
                name: name("l"),
            },
        ),
        (
            Schema::new(vec![
                KindDecl::new("a"),
                KindDecl::new("b").with_row(escapement_tickwave_decode::MAX_LANES),
            ]),
            SchemaError::Row {
                kind: name("b"),
                row: 8,
            },
        ),
        (
            Schema::new(vec![
                KindDecl::new("a").with_lanes(8),
                KindDecl::new("b").with_row(1),
            ]),
            SchemaError::RowLanes(9),
        ),
        (toy_schema().with_lead(1), SchemaError::Lead(1)),
        (
            Schema::new(vec![KindDecl::new("a").with_read_as("b")]),
            SchemaError::ReadAs {
                kind: name("a"),
                other: name("b"),
            },
        ),
        (
            schema(vec![kind("k", vec![], vec![], vec![]).with_sequences(
                vec![seq("bits", ElementType::Bit).with_names(["a", ""])],
            )]),
            SchemaError::BadName,
        ),
        (
            (toy_schema().with_bits_row("a", [0, 1])).with_bits_row("b", [1]),
            SchemaError::BitsRow {
                name: name("b"),
                row: 1,
            },
        ),
        (
            toy_schema().with_bits_row("a", [escapement_tickwave_decode::MAX_LANES]),
            SchemaError::BitsRow {
                name: name("a"),
                row: 8,
            },
        ),
    ];
    for (k, (s, why)) in refused.into_iter().enumerate() {
        let mut def = (*toy()).clone();
        def.schema = s;
        let got = alone(def);
        assert_eq!(got.err(), Some(BindError::Schema(why)), "schema {k}");
    }

    let (mut h, [p, _]) = pulses_host(line(1, 2, 10, vec![]), HostOptions::default());
    let mut sub = |kinds: Vec<&'static str>, mode, sequences: Vec<&'static str>, n| {
        let input = UpstreamDecl::new("in", mode)
            .with_kinds(kinds)
            .with_sequences(sequences);
        let def = stacked("pairs", pairs_schema(), input);
        swallow(&mut h, n, def, InputSpec::Upstream(p), &[])
    };
    assert!(matches!(
        sub(vec!["frame"], Mode::Parts, vec![], "x"),
        Err(BindError::UnknownKind { .. })
    ));
    assert!(matches!(
        sub(vec!["pulse"], Mode::Whole, vec!["levels"], "x"),
        Err(BindError::Schema(SchemaError::SequenceOfWhole { .. }))
    ));
    assert!(matches!(
        sub(vec!["pulse"], Mode::Parts, vec!["bits"], "x"),
        Err(BindError::UnknownSequence(_))
    ));
    assert!(matches!(
        sub(vec!["pulse"], Mode::Parts, vec!["levels"], "pairs"),
        Err(BindError::DuplicateAnalysis(_))
    ));
    assert!(sub(vec!["pulse"], Mode::Parts, vec!["levels"], "x").is_ok());
    // An id from a host with more analyses than this one.
    let mut other = Host::default();
    let ids = (0..10).map(|k| {
        let on = on_wire(Nothing::default());
        swallow(&mut other, &format!("t{k}"), toy(), on, &[])
    });
    let foreign = ids.last().unwrap().unwrap();
    let input = UpstreamDecl::new("in", Mode::Whole);
    let def = stacked("pairs", pairs_schema(), input);
    let missing = swallow(&mut h, "y", def, InputSpec::Upstream(foreign), &[]);
    assert_eq!(missing, Err(BindError::NoAnalysis(foreign)));
}

/// A schema that says nothing of bits rows has one, for the items of every row. One that names some
/// has those, each for its own rows, and none for a row no bits row names.
#[test]
fn each_rows_bits_draw_in_the_bits_row_that_names_it() {
    let rows = |s: &Schema| -> Vec<String> { s.bits_rows().map(str::to_owned).collect() };
    let one = toy_schema();
    assert_eq!(rows(&one), ["bits"]);
    assert_eq!([0, 5].map(|r| one.bits_row(r)), [Some(0); 2]);
    let two = (toy_schema().with_bits_row("MOSI bits", [1])).with_bits_row("MISO bits", [2, 3]);
    assert_eq!(rows(&two), ["MOSI bits", "MISO bits"]);
    let drawn = [0, 1, 2, 3].map(|r| two.bits_row(r));
    assert_eq!(drawn, [None, Some(0), Some(1), Some(1)]);
}

#[test]
fn an_item_is_named_by_its_analysis_kind_and_anchor() {
    let mut h = Host::default();
    let a = swallow(&mut h, "toy", toy(), on_wire(Nothing::default()), &[]).unwrap();
    assert_eq!(h.id_text(a, &frame(10)), "toy/frame/10");
    let second = Id {
        disc: 2,
        ..Id::new(CHILD, 12)
    };
    assert_eq!(h.id_text(a, &second), "toy/child/12.2");
}

#[test]
fn a_stacked_analysis_reads_each_item_once_it_closes() {
    let (mut h, [p, q]) = pulses_host(line(6, 3, 20, vec![]), HostOptions::default());
    run_all(&mut h);
    assert_eq!(h.store(p).counts.closes, 6);
    assert_eq!(h.store(q).counts.closes, 3, "three pairs");
    let pair = h.store(q).items().values().next().unwrap();
    assert_eq!(pair.links, vec![(FIRST, Ref::Upstream(Id::new(PULSE, 10)))]);
    assert_eq!(widths(h.store(q))[0].1, 6);
    assert_eq!((h.finished(p), h.finished(q)), (Some(130), Some(130)));
}

#[test]
fn an_item_a_gap_cuts_has_no_recorded_end() {
    let mut cut = line(3, 6, 20, vec![]);
    cut.gaps = vec![Span { start: 33, end: 45 }];
    let (mut h, [p, _]) = pulses_host(cut, HostOptions::default());
    h.tally(p);
    run_all(&mut h);
    let of = |anchor| &h.store(p).items()[&Id::new(PULSE, anchor)];
    assert_eq!((of(10).end, of(10).recorded_end()), (Some(16), Some(16)));
    assert_eq!((of(30).end, of(30).recorded_end()), (Some(33), None));
    let cuts: Vec<_> = (h.closed(p).iter())
        .map(|c| (c.end, c.cut.map(|c| c.code())))
        .collect();
    assert_eq!(cuts, [(16, None), (33, Some("gap")), (56, None)]);
}

#[test]
fn a_stacked_analysis_loses_what_the_one_it_reads_does() {
    let gap = Span {
        start: 95,
        end: 130,
    };
    let (mut h, [p, q]) = pulses_host(line(20, 3, 20, vec![gap]), HostOptions::default());
    run_all(&mut h);
    assert_eq!((h.lost(p), h.lost(q)), (&[gap][..], &[gap][..]));
    let pairs = h.store(q).items();
    assert!(
        (pairs.values()).all(|i| i.start >= gap.end || i.end.unwrap() <= gap.start),
        "no pair spans the gap"
    );
}

/// A loss is let go once nothing before it can change, but where a view keeps a span that it meets.
/// The count of them stays.
#[test]
fn a_loss_is_held_until_it_settles_and_where_a_view_looks() {
    let gaps = [(95, 130), (215, 230), (335, 350)].map(|(start, end)| Span { start, end });
    let source = || Few(line(20, 3, 20, gaps.to_vec()), 1);
    let (mut h, p) = pulses_alone(source(), HostOptions::default());
    let over = |start, end| vec![Span { start, end }];
    h.set_keep(p, over(100, 105));
    run_all(&mut h);
    assert_eq!((h.lost(p), h.lost_total(p)), (&gaps[..1], 3));
    let (mut h, p) = pulses_alone(source(), HostOptions::default());
    h.set_keep(p, vec![]);
    run_all(&mut h);
    assert_eq!((h.lost(p), h.lost_total(p)), (&[][..], 3));
}

#[test]
fn a_checkpoint_needs_a_root_and_restores_as_new_generations() {
    let host = || pulses_host(Few(line(30, 3, 20, vec![]), 1), HostOptions::default());
    let full = {
        let (mut h, [p, q]) = host();
        run_all(&mut h);
        (h.store(p).counts, h.store(q).counts)
    };
    let (mut h, [p, q]) = host();
    assert!(matches!(h.checkpoint(q), Err(CheckpointError::NotARoot(_))));
    while h.consumed(p) < 200 {
        h.step().unwrap();
    }
    let cut = h.checkpoint(p).unwrap();
    run_all(&mut h);
    assert_eq!((h.store(p).counts, h.store(q).counts), full);
    for time in ["once", "twice"] {
        let retired = h.restore(&cut).unwrap();
        assert_eq!(retired.len(), 2);
        assert_ne!(h.run_id(p), cut.runs[0], "a restore is a new generation");
        run_all(&mut h);
        assert_eq!(
            (h.store(p).counts, h.store(q).counts),
            full,
            "restored {time}, a chain ends where the whole run did"
        );
    }
}

#[test]
fn kept_checkpoints_spread_within_their_budget_and_a_seek_replays_from_the_nearest() {
    let run = || {
        let (mut h, [p, q]) = pulses_host(Few(line(60, 3, 20, vec![]), 1), HostOptions::default());
        (
            h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap(),
            (h, p, q),
        )
            .1
    };
    let (mut h, p, q) = run();
    run_all(&mut h);
    let full = (
        h.store(p).counts,
        h.store(q).counts,
        h.store(q).items().len(),
    );
    let forward = h.store(q).items().clone();
    let all = h.kept(p).unwrap();
    assert!(all.count > 10, "{all:?}");
    assert!(
        all.widest >= 50 && all.widest < 50 + 15,
        "spaced by the keeping: {all:?}"
    );
    assert!(matches!(
        h.keep_checkpoints(q, Keeping::new(50, 0)),
        Err(CheckpointError::NotARoot(_))
    ));

    let Seek::Restored(at) = h.seek(p, 700).unwrap() else {
        panic!("a checkpoint at or before 700 is held");
    };
    assert!(at <= 700 && 700 - at < all.widest, "the nearest: {at}");
    assert!(h.consumed(p) == at);
    run_all(&mut h);
    assert_eq!(
        (h.store(p).counts, h.store(q).counts),
        (full.0, full.1),
        "a replay from the nearest ends where the forward pass did"
    );
    let replayed = &h.store(q).items();
    assert!(replayed.keys().all(|id| forward.contains_key(id)));
    assert!(
        (forward.iter())
            .filter(|(_, i)| i.start >= at)
            .all(|(id, i)| replayed.get(id).is_some_and(|r| r.end == i.end)),
        "everything from the checkpoint on is kept again"
    );
    assert!(
        replayed.len() < forward.len(),
        "a kept checkpoint holds no closed items"
    );
    assert_eq!(h.kept(p).unwrap(), all, "a replay takes no checkpoints");

    // A window starting just before a checkpoint is re-derived from the one before it.
    let window = Span {
        start: at - 1,
        end: at + 100,
    };
    h.set_keep(q, vec![window]);
    let Seek::Restored(before) = h.seek(p, window.start).unwrap() else {
        panic!("a checkpoint before {at} is held");
    };
    assert!(before < at);
    run_all(&mut h);
    let (got, want) = (
        meeting(h.store(q).items(), window),
        meeting(&forward, window),
    );
    assert!(!want.is_empty());
    assert_eq!(got, want, "the window's items are the forward pass's");
    h.set_keep(q, common::all());
    assert_eq!(h.seek(p, Tick::MIN).unwrap(), Seek::FromStart);
    run_all(&mut h);
    assert_eq!(
        (
            h.store(p).counts,
            h.store(q).counts,
            h.store(q).items().len()
        ),
        full
    );

    // Room for ten: the first and the latest stay, and no gap is twice an even spread's.
    let (mut h, p, _) = run();
    run_all(&mut h);
    let one = h.kept(p).unwrap().bytes / all.count;
    let (mut small, sp, _) = run();
    let budget = one * 10 + one / 2;
    small
        .keep_checkpoints(sp, Keeping::new(50, budget))
        .unwrap();
    run_all(&mut small);
    let few = small.kept(sp).unwrap();
    assert!(few.count == 10 && few.bytes <= budget, "{few:?}");
    assert_eq!((few.first, few.latest), (all.first, all.latest));
    let even = (all.latest.unwrap() - all.first.unwrap()) / 9;
    assert!(few.widest < 2 * even, "{few:?} against {even}");

    // A checkpoint restores only onto the decoders it was taken of.
    let cut = h.checkpoint(p).unwrap();
    let mut other = Host::default();
    swallow(
        &mut other,
        "pulses",
        toy(),
        on_wire(Nothing::default()),
        &[],
    )
    .unwrap();
    assert!(matches!(
        other.restore(&cut),
        Err(CheckpointError::Incompatible)
    ));
}

#[test]
fn kept_checkpoints_can_be_spaced_by_the_edges_taken() {
    let kept = |keeping: Keeping| {
        let (mut h, [p, _]) = pulses_host(Few(line(60, 3, 20, vec![]), 1), HostOptions::default());
        h.keep_checkpoints(p, keeping).unwrap();
        run_all(&mut h);
        (h.kept(p).unwrap().count as u64, h.edges_taken(p))
    };
    let (by_ticks, taken) = kept(Keeping::new(Tick::MAX, usize::MAX));
    assert_eq!(by_ticks, 1, "only the first, ticks alone never due again");
    assert!(taken >= 100, "{taken}");
    let (by_edges, _) = kept(Keeping::new(Tick::MAX, usize::MAX).with_edges(10));
    assert!(
        by_edges + 2 >= taken / 10 && by_edges <= taken / 10 + 1,
        "{by_edges} for {taken} edges"
    );
}

#[test]
fn checkpoints_spaced_by_edges_are_evicted_by_edges() {
    // Sparse pulses, then ten times the edges in under half the ticks: checkpoints spaced by edges
    // crowd together in ticks where those do.
    let (mut edges, mut at) = (vec![], 10);
    for period in [100; 50].into_iter().chain([4; 500]) {
        edges.extend([at, at + 2]);
        at += period;
    }
    let host = |keeping: Keeping| {
        let line = common::Line {
            initial: false,
            edges: edges.clone(),
            gaps: vec![],
            end: at,
        };
        let (mut h, [p, _]) = pulses_host(Few(line, 1), HostOptions::default());
        h.keep_checkpoints(p, keeping).unwrap();
        run_all(&mut h);
        (h.kept(p).unwrap(), h.edges_taken(p))
    };
    let keeping = |budget| Keeping::new(Tick::MAX, budget).with_edges(20);
    let (all, taken) = host(keeping(usize::MAX));
    assert!(all.count > 40, "{all:?}");

    // Room for about ten, as checkpoints differ in size: no gap holds twice the edges of an even
    // spread.
    let one = all.bytes / all.count;
    let budget = one * 10 + one / 2;
    let (few, _) = host(keeping(budget));
    assert!(
        (9..=11).contains(&few.count) && few.bytes <= budget,
        "{few:?}"
    );
    assert_eq!((few.first, few.latest), (all.first, all.latest));
    let even = taken / (few.count as u64 - 1);
    assert!(few.widest_edges < 2 * even, "{few:?} against {even}");
}

/// A pass that keeps nothing still says what it decoded: tallied, each item comes once as it
/// closes, as a pass keeping everything holds it. Window chains and checkpoints record nothing,
/// and a run that replaces the forward one records from its own start.
#[test]
fn a_tallied_pass_hands_over_each_item_once_as_it_closes() {
    let input = || line(80, 3, 20, vec![]);
    let (mut all, [ap, aq]) = pulses_host(Few(input(), 1), HostOptions::default());
    run_all(&mut all);
    let want = |a| -> Vec<_> {
        (all.store(a).items().values())
            .map(|i| (i.id, i.start, i.end, i.status))
            .collect()
    };
    let (want_p, want_q) = (want(ap), want(aq));
    let (mut h, [p, q]) = pulses_host(Few(input(), 1), HostOptions::default());
    for a in [p, q] {
        h.set_keep(a, vec![]);
    }
    h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
    h.tally(p);
    h.tally(q);
    let (mut got_p, mut got_q) = (vec![], vec![]);
    while h.step().unwrap() {
        got_p.extend(h.closed(p));
        got_q.extend(h.closed(q));
    }
    assert!(h.store(q).items().is_empty(), "nothing kept");
    let seen = |got: &[escapement_tickwave_decode::Closed]| {
        let mut v: Vec<_> = (got.iter())
            .map(|c| (c.id, c.start, Some(c.end), Some(c.status)))
            .collect();
        v.sort_by_key(|x| x.0);
        v
    };
    assert_eq!(seen(&got_p), want_p);
    assert_eq!(seen(&got_q), want_q);
    assert!(got_p.iter().all(|c| !c.unknown));
    let window = Span {
        start: 700,
        end: 800,
    };
    let w = h.derive(p, window).unwrap().window;
    run_all(&mut h);
    assert!(!win(&h, w, q).store().items().is_empty());
    assert!(
        h.closed(p).is_empty() && h.closed(q).is_empty(),
        "the window records nothing"
    );
    let before = h.run_id(p);
    h.seek(p, 700).unwrap();
    assert_ne!(h.run_id(p), before);
    run_all(&mut h);
    let again = h.closed(q);
    assert!(
        !again.is_empty() && again.len() < want_q.len(),
        "from the checkpoint on"
    );
    assert_eq!(h.seek(p, Tick::MIN).unwrap(), Seek::FromStart);
    run_all(&mut h);
    assert_eq!(seen(&h.closed(q)), want_q, "from the start, all again");
    let (mut off, [o, _]) = pulses_host(Few(input(), 1), HostOptions::default());
    run_all(&mut off);
    assert!(off.closed(o).is_empty(), "nothing where it does not tally");
}

/// A window chain decodes its window whole and stops short of the recording's end, its stores
/// readable until it is retired.
#[test]
fn a_window_chain_decodes_its_window_whole_and_stops_short_of_the_end() {
    let (mut h, [p, q]) = pulses_host(Few(line(80, 3, 20, vec![]), 1), HostOptions::default());
    h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
    run_all(&mut h);
    let end = h.consumed(p);
    let window = Span {
        start: 700,
        end: 800,
    };
    let id = h.derive(p, window).unwrap().window;
    run_all(&mut h);
    let (wp, wq) = (win(&h, id, p), win(&h, id, q));
    assert!(wp.settled() >= window.end && wq.settled() >= window.end);
    assert!(
        wp.consumed() < end - 100,
        "it stopped short of the end: {} of {end}",
        wp.consumed()
    );
    assert!(h.window_settled(id));
    let want = meeting(h.store(q).items(), window);
    assert!(!want.is_empty());
    assert_eq!(
        meeting(wq.store().items(), window),
        want,
        "the window's items, complete"
    );
}

/// A window chain stops once none of its analyses will emit an item starting in the window: here
/// once the pairs decoder, holding the pulse across the end until the next one comes, emits their
/// pair. It holds every item that meets the window, as the forward pass does, and stops short of
/// the recording's end.
#[test]
fn a_window_chain_stops_once_nothing_more_starts_in_its_window() {
    let (mut h, [p, q]) = pulses_host(Few(line(3, 2000, 3000, vec![]), 1), HostOptions::default());
    h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
    run_all(&mut h);
    let window = Span {
        start: 100,
        end: 200,
    };
    let id = h.derive(p, window).unwrap().window;
    run_all(&mut h);
    let (wp, wq) = (win(&h, id, p), win(&h, id, q));
    assert!(h.window_settled(id));
    assert!(wp.start_frontier() >= window.end && wq.start_frontier() >= window.end);
    assert!(
        (5010..9010).contains(&wp.consumed()),
        "past the pair's close at 5010, short of the end at 9010: {}",
        wp.consumed()
    );
    for (a, w) in [(p, wp), (q, wq)] {
        let want = meeting(h.store(a).items(), window);
        assert!(!want.is_empty());
        assert_eq!(
            meeting(w.store().items(), window),
            want,
            "the window's items, complete"
        );
    }
}

#[test]
fn a_window_chain_beside_the_forward_pass_re_derives_its_span_and_leaves_the_pass_unchanged() {
    let keeping = Keeping::new(50, usize::MAX);
    let alone = {
        let (mut h, [p, q]) = pulses_host(Few(line(80, 3, 20, vec![]), 1), HostOptions::default());
        h.keep_checkpoints(p, keeping).unwrap();
        run_all(&mut h);
        (
            h.store(p).counts,
            h.store(q).counts,
            h.store(q).items().clone(),
            h.kept(p).unwrap(),
        )
    };
    let (mut h, [p, q]) = pulses_host(Few(line(80, 3, 20, vec![]), 1), HostOptions::default());
    h.keep_checkpoints(p, keeping).unwrap();
    while h.consumed(p) < 1200 {
        h.step().unwrap();
    }
    assert!(h.finished(p).is_none(), "the forward pass is under way");
    let window = Span {
        start: 700,
        end: 800,
    };
    let w = h.derive(p, window).unwrap();
    assert_eq!(w.window.root(), p);
    assert!(
        w.restored
            .is_some_and(|t| t <= window.start && window.start - t < 50 + 15)
    );
    let id = w.window;
    assert_ne!(win(&h, id, p).id(), h.run_id(p), "a run of its own");
    assert!(!h.window_settled(id));
    h.run_until(|h| win(h, id, p).consumed() >= window.end)
        .unwrap();
    assert!(
        h.finished(p).is_none(),
        "the forward pass waits behind the window"
    );
    let want = meeting(&alone.2, window);
    assert!(!want.is_empty());
    assert_eq!(
        meeting(win(&h, id, q).store().items(), window),
        want,
        "the window's items are the forward pass's"
    );
    h.retire(id);
    assert!(h.window_run(id, p).is_none() && h.window_run(id, q).is_none());
    run_all(&mut h);
    assert_eq!(
        (
            h.store(p).counts,
            h.store(q).counts,
            h.store(q).items().len(),
            h.kept(p).unwrap()
        ),
        (alone.0, alone.1, alone.2.len(), alone.3),
        "the forward pass's output and checkpoints as without the window"
    );
}

#[test]
fn a_window_keeps_an_item_open_across_its_checkpoint_when_the_forward_pass_kept_nothing() {
    let (mut all, [ap, aq]) = pulses_host(Few(line(80, 3, 20, vec![]), 1), HostOptions::default());
    run_all(&mut all);
    // A checkpoint every tick, so that the nearest one falls inside a pulse, open from its rise to
    // its fall.
    let (mut h, [p, q]) = pulses_host(Few(line(80, 3, 20, vec![]), 1), HostOptions::default());
    h.set_keep(p, vec![]);
    h.set_keep(q, vec![]);
    h.keep_checkpoints(p, Keeping::new(1, usize::MAX)).unwrap();
    run_all(&mut h);
    assert!(
        h.store(q).items().is_empty(),
        "the forward pass keeps nothing closed"
    );
    for start in [695, 700, 705, 711, 712] {
        let window = Span {
            start,
            end: start + 60,
        };
        let w = h.derive(p, window).unwrap().window;
        h.run_until(|h| h.window_run(w, q).unwrap().settled() >= window.end)
            .unwrap();
        for (a, x) in [(ap, p), (aq, q)] {
            let want = meeting(all.store(a).items(), window);
            let got = meeting(h.window_run(w, x).unwrap().store().items(), window);
            assert_eq!(got, want, "the window at {start}");
        }
        if start == 711 {
            let pulses = meeting(all.store(ap).items(), window);
            assert!(
                pulses.iter().any(|(id, ..)| id.anchor < start),
                "a pulse open at {start}"
            );
        }
        h.retire(w);
    }
}

/// What an analysis gave is final up to the earliest item still open, however far past it the next
/// one would start.
#[test]
fn nothing_past_an_open_item_is_settled() {
    let source = Few(line(40, 3, 20, vec![]), 1);
    let (mut h, p) = pulses_alone(source, HostOptions::default());
    let open = |h: &Host| {
        let mut items = h.store(p).items().values();
        items.find(|i| i.end.is_none()).map(|i| i.start)
    };
    h.run_until(|h| open(h).is_some_and(|t| t > 100)).unwrap();
    let start = open(&h).unwrap();
    assert!(h.start_frontier(p) > start);
    assert_eq!(h.settled(p), start);
}

#[test]
fn an_item_ending_past_a_checkpoints_input_is_kept_by_a_window_restored_from_it() {
    // Pulses fall at 13 past every 20 and end 20 later: the one falling at 73 ends at 93, past the
    // input up to 90 that the checkpoint after it had taken.
    let host = || pulses_host_tail(Few(line(80, 3, 20, vec![]), 1), 20, HostOptions::default());
    let (mut all, [ap, aq]) = host();
    run_all(&mut all);
    let (mut h, [p, q]) = host();
    h.set_keep(p, vec![]);
    h.set_keep(q, vec![]);
    h.keep_checkpoints(p, Keeping::new(1, usize::MAX)).unwrap();
    run_all(&mut h);
    for start in 60..100 {
        let window = Span {
            start,
            end: start + 40,
        };
        let w = h.derive(p, window).unwrap();
        if start == 91 {
            assert_eq!(w.restored, Some(90));
        }
        let w = w.window;
        h.run_until(|h| win(h, w, q).settled() >= window.end)
            .unwrap();
        for (f, x) in [(ap, p), (aq, q)] {
            let want = meeting(all.store(f).items(), window);
            assert_eq!(
                meeting(win(&h, w, x).store().items(), window),
                want,
                "the window at {start}"
            );
        }
        h.retire(w);
    }
    assert!(
        h.store(p).items().is_empty() && h.store(q).items().is_empty(),
        "finished, the forward pass holds nothing past its spans"
    );
}

/// Two bursts of pulses with a long silence between them and a long gap in it, and a silence to the
/// end.
fn quiet_line() -> Line {
    let burst = |at: Tick| (0..10).flat_map(move |k| [at + k * 20, at + k * 20 + 3]);
    Line {
        initial: false,
        edges: burst(10).chain(burst(300_000)).collect(),
        gaps: vec![Span {
            start: 150_000,
            end: 250_000,
        }],
        end: 500_000,
    }
}

type Reads = Arc<Mutex<Vec<(Tick, Tick)>>>;

/// A line that notes each read's `from..upto`, its ticks `.2` long where it says.
struct Noted(Line, Reads, Option<TickLength>);

impl Source for Noted {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        self.1.lock().unwrap().push((from, upto));
        self.0.window(from, upto, most, w)
    }

    fn binding(&self) -> escapement_tickwave_decode::Binding {
        self.0.binding()
    }

    fn ports(&self) -> Vec<bool> {
        self.0.ports()
    }

    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(Self(self.0.clone(), Arc::clone(&self.1), self.2)))
    }

    fn tick(&self) -> Option<TickLength> {
        self.2
    }
}

/// `.0`, read a tick's edges at a time.
struct Few1(Noted);

impl Source for Few1 {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        self.0.window(from, upto, most.min(1), w)
    }

    fn binding(&self) -> escapement_tickwave_decode::Binding {
        self.0.binding()
    }

    fn ports(&self) -> Vec<bool> {
        self.0.ports()
    }

    fn fork(&self) -> Option<Box<dyn Source>> {
        let Noted(line, reads, tick) = &self.0;
        Some(Box::new(Self(Noted(
            line.clone(),
            Arc::clone(reads),
            *tick,
        ))))
    }
}

/// `Few1` whose read after `.1` more fails, once.
struct Fails(Noted, usize);

impl Source for Fails {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        let left = self.1;
        self.1 = left.wrapping_sub(1);
        match left {
            0 => Err(SourceError::new(std::io::Error::other("no bytes"))),
            _ => self.0.window(from, upto, most.min(1), w),
        }
    }

    fn binding(&self) -> escapement_tickwave_decode::Binding {
        self.0.binding()
    }

    fn ports(&self) -> Vec<bool> {
        self.0.ports()
    }
}

#[test]
fn a_silence_takes_one_read_however_long() {
    let reads = Arc::default();
    let source = Noted(quiet_line(), Arc::clone(&reads), None);
    let (mut h, [p, _]) = pulses_host(source, HostOptions::default());
    run_all(&mut h);
    assert_eq!(h.store(p).items().len(), 20);
    let reads = reads.lock().unwrap();
    assert!(reads.len() <= 3, "{reads:?}");
}

/// A window chain reads on past its window for an item that ends there: 100 us, and twice as far
/// each time that isn't enough.
#[test]
fn a_window_chain_reads_little_past_its_own_end() {
    let us = TickLength {
        num: 1,
        den: 1_000_000,
    };
    for (tick, past) in [(Some(us), 100), (None, 1 << 16)] {
        let reads = Arc::default();
        let source = Noted(quiet_line(), Arc::clone(&reads), tick);
        let (mut h, [p, _]) = pulses_host(source, HostOptions::default());
        run_all(&mut h);
        reads.lock().unwrap().clear();
        let window = Span {
            start: 100,
            end: 100_000,
        };
        h.derive(p, window).unwrap();
        run_all(&mut h);
        let reads = reads.lock().unwrap();
        let furthest = reads.iter().map(|r| r.1).max().unwrap();
        assert_eq!(furthest, window.end + past, "{reads:?}");
    }
}

#[test]
fn a_window_chain_reads_twice_as_far_past_its_end_each_time() {
    // A pulse rises in the window and falls long after it, and a pair waits for its fall.
    let line = Line {
        initial: false,
        edges: vec![500, 10_000_000],
        gaps: vec![],
        end: 10_000_100,
    };
    let reads = Arc::default();
    let source = Noted(line, Arc::clone(&reads), None);
    let (mut h, [p, _]) = pulses_host(source, HostOptions::default());
    run_all(&mut h);
    reads.lock().unwrap().clear();
    let window = Span {
        start: 100,
        end: 1_000,
    };
    h.derive(p, window).unwrap();
    run_all(&mut h);
    let reads = reads.lock().unwrap();
    let past: Vec<Tick> = reads.iter().map(|r| r.1 - window.end).collect();
    let twice: Vec<Tick> = (16..).map(|k| 1 << k).take(past.len()).collect();
    assert_eq!(past, twice);
    assert!(past.len() > 5, "{past:?}");
}

#[test]
fn two_live_window_chains_each_read_their_own_window() {
    let (mut all, [ap, aq]) = pulses_host(Few(line(80, 3, 20, vec![]), 1), HostOptions::default());
    run_all(&mut all);
    let (mut h, [p, q]) = pulses_host(Few(line(80, 3, 20, vec![]), 1), HostOptions::default());
    h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
    run_all(&mut h);
    let windows = [(300, 360), (900, 960)].map(|(start, end)| Span { start, end });
    let [a, b] = windows.map(|w| h.derive(p, w).unwrap().window);
    h.run_until(|h| {
        win(h, a, q).settled() >= windows[0].end && win(h, b, q).settled() >= windows[1].end
    })
    .unwrap();
    for (w, window) in [(a, windows[0]), (b, windows[1])] {
        for (f, x) in [(ap, p), (aq, q)] {
            let want = meeting(all.store(f).items(), window);
            assert!(!want.is_empty());
            assert_eq!(meeting(win(&h, w, x).store().items(), window), want);
        }
    }
    h.retire(a);
    assert!(
        h.window_run(a, q).is_none(),
        "the retired chain reads nothing"
    );
    assert_eq!(
        meeting(win(&h, b, q).store().items(), windows[1]),
        meeting(all.store(aq).items(), windows[1]),
        "the other chain is untouched"
    );
    // A third chain while the second is live: neither handle reads the other's runs.
    let c = h.derive(p, windows[0]).unwrap().window;
    h.run_until(|h| win(h, c, q).settled() >= windows[0].end)
        .unwrap();
    assert!(h.window_run(a, q).is_none());
    assert_ne!(win(&h, b, q).id(), win(&h, c, q).id());
    assert_eq!(
        meeting(win(&h, c, q).store().items(), windows[0]),
        meeting(all.store(aq).items(), windows[0])
    );
}

#[test]
fn retired_window_chains_leave_nothing_behind() {
    let (mut h, [p, q]) = pulses_host(Few(line(80, 3, 20, vec![]), 1), HostOptions::default());
    h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
    run_all(&mut h);
    let first = h
        .derive(
            p,
            Span {
                start: 300,
                end: 400,
            },
        )
        .unwrap();
    let first = first.window;
    let mut runs = vec![h.window_run(first, p).unwrap().id()];
    h.retire(first);
    for k in 0..300 {
        let start = 100 + (k * 7) % 1200;
        let w = h
            .derive(
                p,
                Span {
                    start,
                    end: start + 50,
                },
            )
            .unwrap()
            .window;
        assert!(
            h.window_run(first, q).is_none(),
            "a retired chain's handle reads nothing, window {k}"
        );
        runs.push(h.window_run(w, p).unwrap().id());
        h.run_until(|h| h.window_run(w, q).unwrap().settled() >= start + 50)
            .unwrap();
        h.retire(w);
    }
    let distinct: std::collections::HashSet<_> = runs.iter().copied().collect();
    assert_eq!(distinct.len(), 301, "no two chains share a run id");
    assert!(
        !h.store(q).items().is_empty(),
        "the forward chain is untouched"
    );
}

#[test]
fn the_forward_pass_takes_a_step_after_a_run_of_window_steps() {
    let alone = {
        let (mut h, [p, q]) = pulses_host(Few(line(80, 3, 20, vec![]), 1), HostOptions::default());
        run_all(&mut h);
        (h.store(p).counts, h.store(q).counts)
    };
    let run = |window_steps| {
        let opts = options(|o| o.window_steps = window_steps);
        let (mut h, [p, q]) = pulses_host(Few(line(80, 3, 20, vec![]), 1), opts);
        h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
        while h.consumed(p) < 1200 {
            h.step().unwrap();
        }
        let before = h.consumed(p);
        let window = Span {
            start: 300,
            end: 700,
        };
        let w = h.derive(p, window).unwrap().window;
        h.run_until(|h| h.window_run(w, q).unwrap().settled() >= window.end)
            .unwrap();
        let moved = h.consumed(p) - before;
        let items: Vec<_> = (h.window_run(w, q).unwrap().store().items().iter())
            .map(|(id, i)| (*id, i.end, i.fields.len()))
            .collect();
        h.retire(w);
        run_all(&mut h);
        (moved, items, (h.store(p).counts, h.store(q).counts))
    };
    let (strict, strict_items, strict_end) = run(usize::MAX);
    let (shared, shared_items, shared_end) = run(2);
    assert_eq!(strict, 0, "windows only, the forward pass waits");
    assert!(shared > 0, "it moves while the window runs");
    assert!(strict_items.len() > 3);
    assert_eq!(
        shared_items, strict_items,
        "the window's output whichever way"
    );
    assert_eq!(strict_end, alone);
    assert_eq!(
        shared_end, alone,
        "the forward pass's output as without the window"
    );
}

#[test]
fn a_window_ahead_of_the_forward_pass_is_provisional_until_the_pass_reaches_it() {
    let (mut all, [_, aq]) = pulses_host(Few(line(80, 3, 20, vec![]), 1), HostOptions::default());
    run_all(&mut all);
    let (mut h, [p, q]) = pulses_host(Few(line(80, 3, 20, vec![]), 1), HostOptions::default());
    h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
    while h.consumed(p) < 300 {
        h.step().unwrap();
    }
    let window = Span {
        start: 1000,
        end: 1100,
    };
    let ahead = h.derive(p, window).unwrap();
    assert!(ahead.provisional && ahead.restored.is_none());
    let w = ahead.window;
    assert_eq!(
        win(&h, w, p).consumed(),
        window.start,
        "it starts at the window"
    );
    h.run_until(|h| win(h, w, q).settled() >= window.end)
        .unwrap();
    assert!(
        h.consumed(p) < window.start,
        "the forward pass has not reached it"
    );
    assert!(!win(&h, w, p).store().items().is_empty());
    h.retire(w);
    h.run_until(|h| h.consumed(p) >= window.end).unwrap();
    let again = h.derive(p, window).unwrap();
    assert!(!again.provisional && again.restored.is_some());
    let w = again.window;
    h.run_until(|h| win(h, w, q).settled() >= window.end)
        .unwrap();
    assert_eq!(
        meeting(win(&h, w, q).store().items(), window),
        meeting(all.store(aq).items(), window),
        "exact once the pass is past"
    );
}

/// `line(80, 3, 20)`, read a tick's edges at a time, each read noted.
fn noted() -> (Noted, Reads) {
    let reads = Reads::default();
    let source = Noted(line(80, 3, 20, vec![]), Arc::clone(&reads), None);
    (source, reads)
}

/// The next read of `h`, out of it.
fn lent(h: &mut Host) -> WireRead {
    h.next_read(|_| true).expect("there is input to read")
}

/// A read made out of its host gives what a step does, in as many reads, whatever is asked of the
/// host while it's out: a checkpoint, or a window of its own.
#[test]
fn a_host_is_free_while_its_read_is_out() {
    let window = Span {
        start: 300,
        end: 400,
    };
    let run = |apart: bool| {
        let (source, reads) = noted();
        let (mut h, [p, q]) = pulses_host(Few1(source), HostOptions::default());
        h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
        while h.consumed(p) < 800 {
            h.step().unwrap();
        }
        let read = apart.then(|| lent(&mut h));
        let cut = h.checkpoint(p).unwrap();
        let w = h.derive(p, window).unwrap();
        assert!(w.restored.is_some());
        if let Some(mut read) = read {
            assert_eq!(read.run(), h.run_id(p));
            let other = lent(&mut h);
            assert_ne!(
                other.run(),
                h.run_id(p),
                "the window's, as the pass's is out"
            );
            assert!(h.next_read(|_| true).is_none(), "both are out");
            assert!(!h.step().unwrap());
            read.read();
            assert!(h.take(read).unwrap());
            let mut other = other;
            other.read();
            assert!(h.take(other).unwrap());
        }
        while let Some(mut read) = h.next_read(|_| true) {
            read.read();
            assert!(h.take(read).unwrap());
        }
        let derived = meeting(win(&h, w.window, q).store().items(), window);
        let all = widths(h.store(q));
        h.restore(&cut).unwrap();
        run_all(&mut h);
        assert_eq!(
            widths(h.store(q)).last(),
            all.last(),
            "the checkpoint holds"
        );
        let mut reads = reads.lock().unwrap().clone();
        reads.sort_unstable();
        (derived, all, reads)
    };
    let (derived, all, reads) = run(false);
    assert!(!derived.is_empty() && all.len() > 30);
    assert_eq!(run(true), (derived, all, reads));
}

/// While one analysis's read is out, the next is of another line's.
#[test]
fn another_line_is_read_while_a_read_is_out() {
    let mut h = Host::default();
    let mut add = |of: &'static str| {
        let input = InputSpec::Wire {
            source: Box::new(Few1(noted().0)),
            local: None,
        };
        h.add(name(of), Factory::edges::<Pulses>(), input, &[], all())
            .unwrap()
    };
    let lines = [add("one"), add("other")];
    let (first, second) = (lent(&mut h), lent(&mut h));
    let mut out = [first.run().analysis, second.run().analysis];
    out.sort_unstable();
    assert_eq!(out, lines);
    assert!(h.next_read(|_| true).is_none(), "both are out");
}

/// The passes grow together, a line with many edges and one with few: each read is of the one that
/// has come least far.
#[test]
fn the_pass_that_has_come_least_far_reads_next() {
    let mut h = Host::default();
    let mut add = |of: &'static str, line: Line| {
        let source = Noted(line, Reads::default(), None);
        let input = InputSpec::Wire {
            source: Box::new(Few1(source)),
            local: None,
        };
        h.add(name(of), Factory::edges::<Pulses>(), input, &[], all())
            .unwrap()
    };
    let many = add("many", line(80, 3, 20, vec![]));
    let few = add("few", line(16, 3, 100, vec![]));
    let mut turns = vec![];
    while let Some(mut read) = h.next_read(|_| true) {
        let of = read.run().analysis;
        let going = [many, few].into_iter().filter(|&a| h.finished(a).is_none());
        let least = going.map(|a| h.consumed(a)).min();
        assert_eq!(Some(h.consumed(of)), least, "{turns:?}");
        turns.push(of);
        read.read();
        assert!(h.take(read).unwrap());
    }
    assert!(turns.windows(2).filter(|t| t[0] != t[1]).count() > 20);
}

/// What a read gave is dropped where the run it was for is gone, and its source reads on for the
/// run that took its place.
#[test]
fn a_read_of_a_run_replaced_while_it_was_out_is_dropped() {
    let fresh = |settings: &[(&str, Setting)]| {
        let (mut h, [_, q]) = pulses_host(Few1(noted().0), HostOptions::default());
        h.rebind(q, settings).unwrap();
        run_all(&mut h);
        widths(h.store(q))
    };
    let add = [("add", Setting::Int(5))];
    for (replaced, settings) in [("replaced", &[][..]), ("rebound", &add[..])] {
        let (mut h, [p, q]) = pulses_host(Few1(noted().0), HostOptions::default());
        while h.consumed(p) < 800 {
            h.step().unwrap();
        }
        let mut read = lent(&mut h);
        let old = h.run_id(p);
        match replaced {
            "replaced" => drop(h.replace(p, None).unwrap()),
            _ => drop(h.rebind(q, settings).unwrap()),
        }
        assert!(h.next_read(|_| true).is_none(), "its source is still out");
        read.read();
        assert_eq!(read.run(), old);
        assert!(!h.take(read).unwrap(), "{replaced}");
        assert_eq!(h.edges_taken(p), 0, "{replaced}");
        run_all(&mut h);
        assert_eq!(widths(h.store(q)), fresh(settings), "{replaced}");
    }
}

/// A read that fails leaves its run where it stood, and the next step makes it again. For a run
/// that's gone meanwhile, it's nobody's error.
#[test]
fn a_read_that_fails_is_made_again_where_its_run_still_is() {
    let (mut h, [p, q]) = pulses_host(Fails(noted().0, 40), HostOptions::default());
    let mut failed = vec![];
    loop {
        match h.step() {
            Ok(true) => {}
            Ok(false) => break,
            Err(why) => failed.push(why.run),
        }
    }
    assert_eq!(failed, [h.run_id(p)]);
    let (mut all, [_, aq]) = pulses_host(Few1(noted().0), HostOptions::default());
    run_all(&mut all);
    assert_eq!(widths(h.store(q)), widths(all.store(aq)));

    let (mut h, [p, _]) = pulses_host(Fails(noted().0, 0), HostOptions::default());
    let mut read = lent(&mut h);
    read.read();
    h.replace(p, None).unwrap();
    assert!(!h.take(read).unwrap());
}

/// `Few1` whose reads fail while `.1` says so, and how many did.
#[derive(Clone)]
struct Cut(Line, Arc<AtomicBool>, Arc<AtomicUsize>);

impl Source for Cut {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        if self.1.load(Relaxed) {
            self.2.fetch_add(1, Relaxed);
            return Err(SourceError::new(std::io::Error::other("no bytes")));
        }
        self.0.window(from, upto, most.min(1), w)
    }

    fn binding(&self) -> escapement_tickwave_decode::Binding {
        self.0.binding()
    }

    fn ports(&self) -> Vec<bool> {
        self.0.ports()
    }

    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }
}

/// Analyses that each read a `Cut` of `line(80, 3, 20)`, with the sources.
fn cuts<const N: usize>() -> (Host, [(AnalysisId, Cut); N]) {
    let mut h = Host::default();
    let of = std::array::from_fn(|k| {
        let cut = Cut(line(80, 3, 20, vec![]), Arc::default(), Arc::default());
        let input = on_wire(cut.clone());
        let pulses = Factory::edges::<Pulses>();
        let a = h.add(format!("of{k}").into(), pulses, input, &[], all());
        (a.unwrap(), cut)
    });
    (h, of)
}

/// A line that doesn't read leaves the others to be decoded whole, whichever it is, and is tried
/// only now and then meanwhile. Once nothing else can read, every step tries it, and says why.
#[test]
fn a_run_whose_read_fails_is_passed_over_while_another_can_run() {
    let whole = {
        let (mut h, [(a, _)]) = cuts();
        run_all(&mut h);
        widths(h.store(a))
    };
    for broken in 0..3 {
        let (mut h, of) = cuts::<3>();
        let (a, cut) = &of[broken];
        cut.1.store(true, Relaxed);
        let mut steps = 0;
        let why = loop {
            match h.step() {
                Ok(ran) => assert!(ran, "{broken}: it still has input to read"),
                Err(why) => break why,
            }
            steps += 1;
        };
        assert_eq!(why.run, h.run_id(*a));
        for (other, _) in of.iter().filter(|(other, _)| other != a) {
            assert_eq!(widths(h.store(*other)), whole, "{broken}");
        }
        let tried = cut.2.swap(0, Relaxed);
        assert!(tried * 20 < steps, "{broken}: {tried} of {steps} steps");
        for _ in 0..3 {
            assert_eq!(h.step().unwrap_err().run, h.run_id(*a));
        }
        assert_eq!(cut.2.load(Relaxed), 3, "{broken}");
        cut.1.store(false, Relaxed);
        run_all(&mut h);
        assert_eq!(widths(h.store(*a)), whole, "{broken}");
    }
}

/// Where no line reads, a step tries each and says why, and the first to read again goes on.
#[test]
fn every_run_whose_read_fails_has_its_turn() {
    let (mut h, of) = cuts::<3>();
    of.iter().for_each(|(_, cut)| cut.1.store(true, Relaxed));
    for _ in 0..4 {
        h.step().unwrap_err();
    }
    for (_, cut) in &of {
        assert_eq!(cut.2.load(Relaxed), 4);
    }
    for (a, cut) in &of {
        cut.1.store(false, Relaxed);
        while h.finished(*a).is_none() {
            assert!(h.step().unwrap());
        }
    }
}

/// A window whose read failed is derived beside the passes, not after them.
#[test]
fn a_window_whose_read_failed_does_not_wait_for_the_passes() {
    let (mut h, [(a, cut), (other, _)]) = cuts();
    let window = Span {
        start: 300,
        end: 400,
    };
    let w = h.derive(a, window).unwrap().window;
    cut.1.store(true, Relaxed);
    assert!(h.step().unwrap());
    assert!(cut.2.load(Relaxed) > 0, "the window's read is the first");
    cut.1.store(false, Relaxed);
    h.run_until(|h| h.window_settled(w)).unwrap();
    assert!(h.finished(other).is_none(), "its pass has far to go");
}

/// A window chain retired while its read is out takes the source with it, and the pass goes on.
#[test]
fn a_read_of_a_window_retired_while_it_was_out_is_dropped() {
    let (source, reads) = noted();
    let (mut h, [p, q]) = pulses_host(Few1(source), HostOptions::default());
    run_all(&mut h);
    let all = widths(h.store(q));
    h.replace(p, None).unwrap();
    while h.consumed(p) < 800 {
        h.step().unwrap();
    }
    let window = Span {
        start: 300,
        end: 400,
    };
    let w = h.derive(p, window).unwrap().window;
    let mut read = lent(&mut h);
    assert_ne!(read.run(), h.run_id(p));
    h.retire(w);
    read.read();
    let (taken, next) = (h.edges_taken(p), h.consumed(p));
    assert!(!h.take(read).unwrap());
    assert_eq!((h.edges_taken(p), h.consumed(p)), (taken, next));
    reads.lock().unwrap().clear();
    run_all(&mut h);
    assert_eq!(widths(h.store(q)), all);
    let first = reads.lock().unwrap()[0].0;
    assert!(first >= next, "the pass reads on from {next}, not {first}");
}

/// A run held while its read is out stands where it stood, and goes on from there once let go.
#[test]
fn a_read_of_a_run_held_while_it_was_out_is_dropped() {
    let (mut h, [p, q]) = pulses_host(Few1(noted().0), HostOptions::default());
    while h.consumed(p) < 800 {
        h.step().unwrap();
    }
    let mut read = lent(&mut h);
    h.hold(p, true).unwrap();
    read.read();
    let taken = h.edges_taken(p);
    assert!(!h.take(read).unwrap());
    assert_eq!(h.edges_taken(p), taken);
    h.hold(p, false).unwrap();
    run_all(&mut h);
    let (mut all, [_, aq]) = pulses_host(Few1(noted().0), HostOptions::default());
    run_all(&mut all);
    assert_eq!(widths(h.store(q)), widths(all.store(aq)));
}

#[test]
fn a_kind_declares_between_one_and_eight_lanes() {
    let add = |lanes| {
        let mut schema = toy_schema();
        schema.kinds[0] = schema.kinds[0].clone().with_lanes(lanes);
        alone((*definition("toy", schema)).clone())
    };
    assert!(add(1).is_ok() && add(escapement_tickwave_decode::MAX_LANES).is_ok());
    for lanes in [0, escapement_tickwave_decode::MAX_LANES + 1] {
        let refused = add(lanes);
        assert!(
            matches!(refused, Err(BindError::Schema(SchemaError::Lanes { .. }))),
            "{lanes} lanes"
        );
    }
}

#[test]
fn the_size_of_a_read_does_not_change_the_output() {
    let gaps = [(101, 130), (300, 301), (900, 1020)].map(|(start, end)| Span { start, end });
    let decoded = |most| {
        let source = Few(line(80, 3, 20, gaps.to_vec()), most);
        let (mut h, [p, q]) = pulses_host(source, HostOptions::default());
        run_all(&mut h);
        let items = |a| format!("{:?}", h.store(a).items());
        let of = |a| (items(a), h.store(a).counts, h.lost(a).to_vec());
        (of(p), of(q))
    };
    let want = decoded(1 << 20);
    for most in [1, 2, 3, 50] {
        assert_eq!(decoded(most), want, "reads of {most} ticks");
    }
}

#[test]
fn names_and_phrases_have_bounds_of_their_own() {
    let add = |schema: Schema| {
        let mut def = (*toy()).clone();
        def.schema = schema;
        alone(def).err()
    };
    let long = |n: usize| "x".repeat(n);
    let mut s = toy_schema();
    s.reasons = vec![long(MAX_PHRASE).into()];
    assert_eq!(add(s), None, "a reason is a sentence");
    let mut s = toy_schema();
    s.roles = vec![long(escapement_tickwave_decode::MAX_NAME).into()];
    assert_eq!(add(s), None);
    let mut s = toy_schema();
    s.causes = vec![long(257).into()];
    assert_eq!(add(s), Some(BindError::Schema(SchemaError::BadPhrase)));
    let mut s = toy_schema();
    s.roles = vec![long(65).into()];
    assert_eq!(add(s), Some(BindError::Schema(SchemaError::BadName)));
    assert_eq!(
        add(toy_schema().with_rows(["scans", ""])),
        Some(BindError::Schema(SchemaError::BadName))
    );
    let rows = toy_schema().with_rows(vec!["row"; escapement_tickwave_decode::MAX_LANES + 1]);
    let too_many = SchemaError::TooMany { what: "row names" };
    assert_eq!(add(rows), Some(BindError::Schema(too_many)));
}

#[test]
fn a_fields_notation_writes_its_type() {
    let add = |f: FieldDecl| {
        let kinds = vec![KindDecl::new("k").with_fields(vec![f])];
        let def = Definition::new("set", 1, Schema::new(kinds));
        bound(Arc::new(def), vec![], &[]).err()
    };
    let refused = |f| {
        Some(BindError::Schema(SchemaError::Notation {
            kind: name("k"),
            field: name(f),
        }))
    };
    let word = FieldDecl::new("w", FieldType::Word { bits: 8 });
    let bits = FieldDecl::new("b", FieldType::Bits { max: 8 });
    assert_eq!(add(word.clone().in_notation(Notation::Decimal)), None);
    assert_eq!(add(bits.clone().in_notation(Notation::Binary)), None);
    assert_eq!(add(bits.in_notation(Notation::Decimal)), refused("b"));
    let flag = FieldDecl::new("n", FieldType::Bool).in_notation(Notation::Hex);
    assert_eq!(add(flag), refused("n"));
}

#[test]
fn a_source_error_keeps_the_recordings_error_as_its_source() {
    use std::error::Error;
    let inner = std::io::Error::other("the file is cut off");
    let e = escapement_tickwave_decode::SourceError::new(inner);
    let source = e.source().map(|s| s.to_string());
    assert_eq!(source.as_deref(), Some("the file is cut off"));
    assert!(
        !e.to_string().contains("cut off"),
        "a reporter walking the chain shows the recording's error once"
    );
}

fn configured(settings: Vec<SettingDecl>) -> Arc<Definition> {
    Arc::new(
        Definition::new("set", 1, pulses_schema())
            .with_ports(["clock"])
            .with_optional_ports(["data"])
            .with_settings(settings),
    )
}

fn three() -> Vec<SettingDecl> {
    vec![
        SettingDecl::int("cycles", 1..=4, 1),
        SettingDecl::choice("edge", ["rise", "fall"], 0),
        SettingDecl::flag("assume", true),
        SettingDecl::list("lengths", 1..=8, 3, vec![]),
    ]
}

/// What a decoder of `def` is bound with, given `settings` on a source of `ports`.
fn bound(
    def: Arc<Definition>,
    ports: Vec<bool>,
    settings: &[(&str, Setting)],
) -> Result<Bound, BindError> {
    bound_at(def, ports, settings, None)
}

/// `bound`, on a source whose ticks are `tick` long where it says.
fn bound_at(
    def: Arc<Definition>,
    ports: Vec<bool>,
    settings: &[(&str, Setting)],
    tick: Option<TickLength>,
) -> Result<Bound, BindError> {
    let mut h = Host::default();
    let a = swallow(&mut h, "set", def, on_wire(Nothing(ports, tick)), settings)?;
    Ok(h.settings(a).clone())
}

#[test]
fn a_decoder_is_bound_with_the_settings_given_by_name_and_the_rest_at_their_defaults() {
    let (cycles, edge, assume) = (SettingId(0), SettingId(1), SettingId(2));
    let given = [
        ("edge", Setting::Name(name("fall"))),
        ("cycles", Setting::Int(3)),
    ];
    let b = bound(configured(three()), vec![true, true], &given).unwrap();
    assert_eq!(
        (b.int(cycles), b.choice(edge), b.flag(assume)),
        (Ok(3), Ok(1), Ok(true))
    );
    let misread = [
        b.flag(cycles).map(drop),
        b.int(edge).map(drop),
        b.int(SettingId(4)).map(drop),
    ];
    let says = misread.map(|r| r.unwrap_err().to_string());
    let want = [0, 1, 4].map(|k| format!("it reads setting {k} as what it isn't"));
    assert_eq!(says, want);
    let lengths = SettingId(3);
    assert_eq!(b.list(lengths), Ok(&[][..]));
    assert!(b.list(cycles).is_err());
    let b = bound(
        configured(three()),
        vec![true, true],
        &[("lengths", Setting::List(vec![4, 6]))],
    )
    .unwrap();
    assert_eq!(b.list(lengths), Ok(&[4, 6][..]));
    assert!(b.port(0) && b.port(1) && !b.port(2));
    let b = bound(configured(three()), vec![true, true], &[]).unwrap();
    assert_eq!((b.int(cycles), b.choice(edge)), (Ok(1), Ok(0)));

    let refused = |given: &[(&str, Setting)]| bound(configured(three()), vec![true, true], given);
    let value = |n: &'static str| Err(BindError::SettingValue(name(n)));
    assert_eq!(refused(&[("cycles", Setting::Int(5))]), value("cycles"));
    assert_eq!(refused(&[("cycles", Setting::Int(0))]), value("cycles"));
    assert!(refused(&[("cycles", Setting::Int(4))]).is_ok());
    assert_eq!(refused(&[("cycles", Setting::Flag(true))]), value("cycles"));
    // A list's entries each in its range, and no more of them than it takes.
    for list in [vec![0], vec![9], vec![1, 2, 3, 4]] {
        assert_eq!(
            refused(&[("lengths", Setting::List(list))]),
            value("lengths")
        );
    }
    assert!(refused(&[("lengths", Setting::List(vec![1, 8, 8]))]).is_ok());
    assert_eq!(
        refused(&[("edge", Setting::Name(name("both")))]),
        value("edge")
    );
    assert_eq!(
        refused(&[("speed", Setting::Int(1))]),
        Err(BindError::UnknownSetting(name("speed")))
    );
    assert_eq!(
        refused(&[
            ("assume", Setting::Flag(false)),
            ("assume", Setting::Flag(true))
        ]),
        Err(BindError::SettingTwice(name("assume")))
    );
}

/// A tick of a nanosecond, and of a 150 MHz clock.
const NS: TickLength = TickLength {
    num: 1,
    den: 1_000_000_000,
};

const MHZ_150: TickLength = TickLength {
    num: 1,
    den: 150_000_000,
};

#[test]
fn a_time_is_a_decimal_a_space_and_a_unit_written_back_in_the_largest_unit_it_fills() {
    let parse = Time::parse;
    assert_eq!(parse("20 ms"), Some(Time::ms(20)));
    assert_eq!(parse("5 us"), Some(Time::us(5)));
    assert_eq!(parse("5 µs"), Some(Time::us(5)));
    assert_eq!(parse("2 s"), Some(Time::ms(2000)));
    assert_eq!(parse("1.5 ns"), Some(Time::ps(1500)));
    assert_eq!(parse("0.001 ns"), Some(Time::ps(1)));
    assert_eq!(parse("7 ps"), Some(Time::ps(7)));
    assert_eq!(parse("0 ns"), Some(Time::ZERO));
    let most = "18446744073709551615 ps";
    assert_eq!(parse(most), Some(Time::ps(u64::MAX)));
    for bad in [
        "20ms",
        "20  ms",
        " 20 ms",
        "20 min",
        "20 MS",
        "-1 ms",
        "+1 ms",
        ".5 ns",
        "5. ns",
        "1.0005 ns",
        "1e3 ns",
        "1,000 ns",
        "",
        "ms",
        "18446744073709551616 ps",
        "99999999999 s",
        "100000000000000000000 s",
    ] {
        assert_eq!(parse(bad), None, "{bad:?}");
    }
    for (t, text) in [
        (Time::ms(20), "20 ms"),
        (Time::us(5), "5 us"),
        (Time::ms(2000), "2 s"),
        (Time::ps(1500), "1500 ps"),
        (Time::ZERO, "0 ns"),
    ] {
        assert_eq!(t.to_string(), text);
        assert_eq!(parse(text), Some(t), "{text} reads back");
    }
}

#[test]
fn a_time_is_the_nearest_whole_number_of_ticks_half_up() {
    assert_eq!(Time::ms(20).ticks(NS), Some(20_000_000));
    // At 150 MHz: 50 ns is 7.5 ticks, 40 ns 6, 43 ns 6.45 and 47 ns 7.05.
    assert_eq!(Time::ns(50).ticks(MHZ_150), Some(8));
    assert_eq!(Time::ns(40).ticks(MHZ_150), Some(6));
    assert_eq!(Time::ns(43).ticks(MHZ_150), Some(6));
    assert_eq!(Time::ns(47).ticks(MHZ_150), Some(7));
    let four_ns = TickLength {
        num: 4,
        den: 1_000_000_000,
    };
    assert_eq!(Time::ns(2).ticks(four_ns), Some(1), "half a tick, up");
    assert_eq!(Time::ps(1999).ticks(four_ns), Some(0));
    let fs = TickLength {
        num: 1,
        den: 1_000_000_000_000_000,
    };
    assert_eq!(Time::ps(u64::MAX).ticks(fs), None, "past a tick count");
    let none = TickLength { num: 0, den: 1 };
    assert_eq!(Time::ns(1).ticks(none), None);
    // Ticks to a time and back, where a tick is a picosecond or longer.
    for tick in [NS, MHZ_150, four_ns] {
        for t in [0, 1, 7, 8, 1000, 3_000_000] {
            let back = Time::from_ticks(t, tick).and_then(|x| x.ticks(tick));
            assert_eq!(back, Some(t), "{t} ticks of {tick:?}");
            let back = Time::from_ticks_at_most(t, tick).and_then(|x| x.ticks_at_least(tick));
            assert_eq!(back, Some(t), "{t} ticks of {tick:?}, rounded up");
        }
    }
    assert_eq!(Time::from_ticks(8, MHZ_150), Some(Time::ps(53_333)));
    assert_eq!(Time::from_ticks(-1, NS), None);
    let huge = TickLength {
        num: u64::MAX,
        den: 1,
    };
    assert_eq!(Time::from_ticks(i64::MAX, huge), None, "past 2^64 ps");
}

/// So many ticks last as long as the time, and one fewer don't.
#[test]
fn a_time_is_at_least_the_fewest_ticks_that_last_as_long() {
    let mhz = |n: u64| TickLength {
        num: 1,
        den: n * 1_000_000,
    };
    // 50 ns is 1.2, 1.25, 2.4 and 7.5 ticks, and a whole number at the others.
    for (rate, ticks) in [
        (24, 2),
        (25, 2),
        (48, 3),
        (150, 8),
        (20, 1),
        (100, 5),
        (1_000, 50),
    ] {
        let got = Time::ns(50).ticks_at_least(mhz(rate));
        assert_eq!(got, Some(ticks), "{rate} MHz");
    }
    assert_eq!(Time::ps(1).ticks_at_least(mhz(1)), Some(1));
    assert_eq!(Time::ZERO.ticks_at_least(mhz(1)), Some(0));
    let fs = TickLength {
        num: 1,
        den: 1_000_000_000_000_000,
    };
    assert_eq!(Time::ps(u64::MAX).ticks_at_least(fs), None);
    let none = TickLength { num: 0, den: 1 };
    assert_eq!(Time::ns(1).ticks_at_least(none), None);
}

/// A pause and a gap, the gap zero unless given.
fn timed() -> Vec<SettingDecl> {
    vec![
        SettingDecl::time("pause", Time::ms(20)),
        SettingDecl::time("gap", Time::ZERO),
    ]
}

#[test]
fn a_time_setting_binds_in_ticks_of_the_sources_timeline() {
    let (pause, gap) = (SettingId(0), SettingId(1));
    let at =
        |given: &[(&str, Setting)], tick| bound_at(configured(timed()), vec![true; 2], given, tick);
    let b = at(&[], Some(NS)).unwrap();
    assert_eq!((b.time(pause), b.time(gap)), (Ok(20_000_000), Ok(0)));
    assert_eq!(b.tick(), Some(NS));
    assert!(b.int(pause).is_err(), "a time reads only as one");
    let given = [
        ("pause", Setting::Name(name("5 us"))),
        ("gap", Setting::Time(Time::ns(50))),
    ];
    let b = at(&given, Some(MHZ_150)).unwrap();
    assert_eq!((b.time(pause), b.time(gap)), (Ok(750), Ok(8)));
    // 43 ns is 6.45 ticks: 6 to the nearest, and 7 last as long.
    let short = [("gap", Setting::Time(Time::ns(43)))];
    assert_eq!(at(&short, Some(MHZ_150)).unwrap().time(gap), Ok(6));
    let up: Vec<_> = timed().into_iter().map(SettingDecl::at_least).collect();
    let b = bound_at(configured(up), vec![true; 2], &short, Some(MHZ_150)).unwrap();
    assert_eq!(b.time(gap), Ok(7));
    // Without a tick length, zero binds and nothing else does.
    let zero = [("pause", Setting::Name(name("0 ms")))];
    assert!(at(&zero, None).is_ok());
    assert_eq!(at(&[], None), Err(BindError::NoTick(name("pause"))));
    for bad in [
        Setting::Name(name("20ms")),
        Setting::Name(name("fast")),
        Setting::Int(20),
        Setting::Flag(true),
    ] {
        let e = at(&[("gap", bad.clone())], Some(NS));
        assert_eq!(e, Err(BindError::SettingValue(name("gap"))), "{bad:?}");
    }
    let fs = TickLength {
        num: 1,
        den: 1_000_000_000_000_000,
    };
    let past = [("gap", Setting::Time(Time::ps(u64::MAX)))];
    assert_eq!(
        at(&past, Some(fs)),
        Err(BindError::SettingValue(name("gap"))),
        "more ticks than a tick count holds"
    );
}

/// A decimal is written in as few places as hold it, and read back from what it writes; anything
/// else, more than 18 places, or past an i64 of units is no decimal.
#[test]
fn a_decimal_is_held_exactly_in_its_places_and_written_in_as_few() {
    use escapement_tickwave_decode::Decimal;
    let d = |t: &str| Decimal::parse(t).unwrap_or_else(|| panic!("{t}"));
    assert_eq!((d("0.5").units(), d("0.5").places()), (5, 1));
    assert_eq!(
        (d("2.50").units(), d("2.50").places()),
        (25, 1),
        "no place to spare"
    );
    assert_eq!((d("-1.25").units(), d("-1.25").places()), (-125, 2));
    for (text, written) in [
        ("0.5", "0.5"),
        ("2", "2"),
        ("2.0", "2"),
        ("0.05", "0.05"),
        ("-0.05", "-0.05"),
        ("100.00", "100"),
        ("12.340", "12.34"),
    ] {
        assert_eq!(d(text).to_string(), written, "{text}");
    }
    assert_eq!(d("0.5").at(2), Some(50));
    assert_eq!(d("0.25").at(1), None, "two places don't fit in one");
    assert_eq!(d("2").at(2), Some(200));
    assert_eq!(
        Decimal::new(250, 2).map(|x| x.to_string()),
        Some("2.5".into())
    );
    assert_eq!(Decimal::new(1, 19), None);
    for junk in [
        "",
        "-",
        ".",
        "1.",
        ".5",
        "1.2.3",
        "1,5",
        "+1",
        "1e3",
        "0x10",
        " 1",
        "--1",
        "0.1234567890123456789",
        "9223372036854775808",
    ] {
        assert_eq!(Decimal::parse(junk), None, "{junk:?}");
    }
    assert_eq!(d("9223372036854775807").at(1), None, "past an i64 of units");
}

/// Decimals order by number, whatever places they're written in, and as `Eq` has them: "20" is
/// "20.0", and neither is below the other.
#[test]
fn decimals_order_by_number_as_eq_has_them() {
    use escapement_tickwave_decode::Decimal;
    use std::cmp::Ordering;
    let d = |t: &str| Decimal::parse(t).unwrap_or_else(|| panic!("{t}"));
    assert_eq!(d("20"), d("20.0"));
    assert_eq!(d("20").cmp(&d("20.0")), Ordering::Equal);
    assert_eq!(d("20.0").partial_cmp(&d("20")), Some(Ordering::Equal));
    assert!(!(d("20") < d("20.0")) && !(d("20.0") < d("20")));
    // 9.99 is below 10 by number, though its text sorts after and its units are more.
    let mut v = [
        "50", "10", "37.5", "9.99", "100", "-1", "-1.5", "0.001", "0",
    ]
    .map(d);
    v.sort();
    let sorted = [
        "-1.5", "-1", "0", "0.001", "9.99", "10", "37.5", "50", "100",
    ]
    .map(d);
    assert_eq!(v, sorted);
    // An i64 of units against 18 places, the widest apart two decimals' places lie.
    assert!(d("9223372036854775807") > d("0.000000000000000001"));
    assert!(d("-9223372036854775807") < d("-0.000000000000000001"));
}

/// A decimal setting binds in units of its places: a whole number or a decimal with no more places
/// than it takes, in its range. More places is refused, saying how many it takes.
#[test]
fn a_decimal_setting_binds_in_units_of_its_places() {
    use escapement_tickwave_decode::Decimal;
    let share = SettingId(0);
    let decls = vec![SettingDecl::decimal("share", 2, 0..=10_000, 200)];
    let at = |given: &[(&str, Setting)]| {
        bound_at(configured(decls.clone()), vec![true; 2], given, Some(NS))
    };
    assert_eq!(at(&[]).unwrap().decimal(share), Ok(200), "2 by default");
    let decimal = |t: &str| Setting::Decimal(Decimal::parse(t).unwrap());
    for (given, units) in [
        (Setting::Int(2), 200),
        (decimal("0.5"), 50),
        (decimal("0.25"), 25),
        (decimal("100"), 10_000),
        (Setting::Int(0), 0),
    ] {
        assert_eq!(
            at(&[("share", given.clone())]).unwrap().decimal(share),
            Ok(units),
            "{given:?}"
        );
    }
    let misread = at(&[]).unwrap().int(share);
    assert!(misread.is_err(), "a decimal reads only as one");
    assert_eq!(
        at(&[("share", decimal("0.125"))]),
        Err(BindError::SettingPlaces(name("share"), 2))
    );
    assert_eq!(
        BindError::SettingPlaces(name("share"), 2).to_string(),
        "setting share takes a number with at most 2 decimal places"
    );
    for bad in [
        decimal("100.01"),
        decimal("-0.01"),
        Setting::Int(101),
        Setting::Int(i64::MAX),
        Setting::Name(name("0.5")),
        Setting::Flag(true),
    ] {
        assert_eq!(
            at(&[("share", bad.clone())]),
            Err(BindError::SettingValue(name("share"))),
            "{bad:?}"
        );
    }
}

/// `root` on a source of `ports` whose ticks are `tick` long, `mid` stacked on it, and `top`,
/// defined as `def`, on `mid`.
fn three_deep(
    ports: Vec<bool>,
    tick: Option<TickLength>,
    def: Definition,
    settings: &[(&str, Setting)],
) -> Result<(Host, AnalysisId), BindError> {
    let mut h = Host::default();
    let source = on_wire(Nothing(ports, tick));
    let root = swallow(&mut h, "root", configured(vec![]), source, &[])?;
    let any = || UpstreamDecl::new("in", Mode::Whole);
    let mid = stacked("mid", pulses_schema(), any());
    let mid = swallow(&mut h, "mid", mid, InputSpec::Upstream(root), &[])?;
    let def = Arc::new(def.with_inputs([any()]));
    let top = swallow(&mut h, "top", def, InputSpec::Upstream(mid), settings)?;
    Ok((h, top))
}

#[test]
fn a_stacked_analysis_binds_times_in_its_chains_ticks_and_so_does_a_rebinding() {
    let def = Definition::new("top", 1, pulses_schema()).with_settings(timed());
    let given = [("gap", Setting::Time(Time::ns(50)))];
    let (mut h, top) = three_deep(vec![true, true], Some(MHZ_150), def, &given).unwrap();
    let b = h.settings(top);
    assert_eq!(
        (b.time(SettingId(0)), b.time(SettingId(1))),
        (Ok(3_000_000), Ok(8))
    );
    assert_eq!(b.tick(), Some(MHZ_150));
    h.rebind(top, &[("gap", Setting::Name(name("40 ns")))])
        .unwrap();
    assert_eq!(h.settings(top).time(SettingId(1)), Ok(6));
}

#[test]
fn a_binding_may_leave_out_an_optional_port_and_no_other() {
    let b = bound(configured(vec![]), vec![true, false], &[]).unwrap();
    assert!(b.port(0) && !b.port(1));
    assert_eq!(
        bound(configured(vec![]), vec![false, true], &[]),
        Err(BindError::Unbound(name("clock")))
    );
    assert_eq!(
        bound(configured(vec![]), vec![true], &[]),
        Err(BindError::Ports {
            declared: 2,
            given: 1
        })
    );
}

#[test]
fn a_definition_whose_settings_or_ports_clash_is_refused() {
    let refused = |settings: Vec<SettingDecl>| bound(configured(settings), vec![true, true], &[]);
    let schema = |e| Err(BindError::Schema(e));
    assert_eq!(
        refused(vec![SettingDecl::int("n", 1..=4, 0)]),
        schema(SchemaError::SettingDefault(name("n")))
    );
    assert_eq!(
        refused(vec![SettingDecl::choice("n", ["a", "b"], 2)]),
        schema(SchemaError::SettingDefault(name("n")))
    );
    assert_eq!(
        refused(vec![SettingDecl::choice("n", Vec::<Name>::new(), 0)]),
        schema(SchemaError::SettingDefault(name("n")))
    );
    // A list's default out of its range or longer than it takes, and one taking more than the
    // contract's lists hold.
    for default in [vec![0], vec![1, 1, 1]] {
        assert_eq!(
            refused(vec![SettingDecl::list("n", 1..=4, 2, default)]),
            schema(SchemaError::SettingDefault(name("n")))
        );
    }
    assert!(matches!(
        refused(vec![SettingDecl::list("n", 1..=4, 257, vec![])]),
        Err(BindError::Schema(SchemaError::TooMany { .. }))
    ));
    assert_eq!(
        refused(vec![SettingDecl::choice("n", ["a", "a"], 0)]),
        schema(SchemaError::DuplicateChoice {
            setting: name("n"),
            name: name("a")
        })
    );
    assert_eq!(
        refused(vec![
            SettingDecl::flag("n", false),
            SettingDecl::flag("n", true)
        ]),
        schema(SchemaError::DuplicateSetting(name("n")))
    );
    assert_eq!(
        refused(vec![SettingDecl::flag("", false)]),
        schema(SchemaError::BadName)
    );
    assert_eq!(
        refused(vec![SettingDecl::flag("n", false).for_inputs([InputId(1)])]),
        schema(SchemaError::SettingInput(name("n")))
    );
    assert_eq!(
        refused(vec![SettingDecl::flag("n", false).about("")]),
        schema(SchemaError::BadPhrase)
    );
    assert_eq!(
        refused(vec![SettingDecl::flag("n", false).label("")]),
        schema(SchemaError::BadPhrase)
    );
    assert_eq!(
        refused(vec![SettingDecl::list("n", 0..=1, 4, vec![]).entries("")]),
        schema(SchemaError::BadName)
    );
    let port =
        Definition::new("set", 1, pulses_schema()).with_ports([PortDecl::new("p").about("")]);
    assert_eq!(
        bound(Arc::new(port), vec![true], &[]),
        schema(SchemaError::BadPhrase)
    );
    let twice = Arc::new(
        Definition::new("set", 1, pulses_schema())
            .with_ports(["clock"])
            .with_optional_ports(["clock"]),
    );
    assert_eq!(
        bound(twice, vec![true, true], &[]),
        schema(SchemaError::DuplicatePort(name("clock")))
    );
    let inputs = |inputs: Vec<InputDecl>| {
        let def = Definition::new("set", 1, pulses_schema()).with_ports(["clock", "data"]);
        bound(Arc::new(def.with_inputs(inputs)), vec![true, true], &[])
    };
    let up = |port| InputDecl::Upstream(UpstreamDecl::new(port, Mode::Whole));
    assert_eq!(inputs(vec![]), schema(SchemaError::NoInputs));
    assert_eq!(
        inputs(vec![InputDecl::Wire, InputDecl::Wire]),
        schema(SchemaError::WireTwice)
    );
    assert_eq!(
        inputs(vec![InputDecl::Wire, up("in"), up("other")]),
        schema(SchemaError::AnyTwice)
    );
    let from =
        |port, f: &'static str| InputDecl::Upstream(UpstreamDecl::new(port, Mode::Whole).from([f]));
    assert_eq!(
        inputs(vec![from("in", "swd"), from("other", "swd")]),
        schema(SchemaError::TakenTwice(name("swd")))
    );
    // One port name over several upstreams, each its own alternative.
    let alternatives = vec![
        InputDecl::Wire,
        from("in", "swd"),
        from("in", "jtag-dp"),
        up("in"),
    ];
    assert!(inputs(alternatives).is_ok());
    assert_eq!(inputs(vec![up("")]), schema(SchemaError::BadName));
    let about = UpstreamDecl::new("in", Mode::Whole).about("x".repeat(MAX_PHRASE + 1));
    assert_eq!(
        inputs(vec![InputDecl::Wire, about.into()]),
        schema(SchemaError::BadPhrase)
    );
}

#[test]
fn an_upstream_binds_to_the_input_naming_its_definition_and_the_decoder_is_told_which() {
    let (mut h, [p, _]) = pulses_host(line(1, 2, 10, vec![]), HostOptions::default());
    let mut add = |n: &'static str, inputs: Vec<InputDecl>| {
        let def = Definition::new("pairs", 1, pairs_schema()).with_inputs(inputs);
        let a = swallow(&mut h, n, Arc::new(def), InputSpec::Upstream(p), &[])?;
        Ok(h.settings(a).input())
    };
    let named = |port: &'static str, from: &'static str| {
        InputDecl::Upstream(
            UpstreamDecl::new(port, Mode::Whole)
                .from([from])
                .with_kinds(["pulse"]),
        )
    };
    let any = || InputDecl::Upstream(UpstreamDecl::new("any", Mode::Whole).with_kinds(["pulse"]));
    // The input naming "pulses" wins over one taking any, wherever each sits.
    let inputs = vec![
        InputDecl::Wire,
        any(),
        named("other", "jtag"),
        named("in", "pulses"),
    ];
    assert_eq!(add("a", inputs), Ok(InputId(3)));
    // With none naming it, the first taking any.
    let inputs = vec![named("other", "jtag"), any()];
    assert_eq!(add("b", inputs), Ok(InputId(1)));
    assert_eq!(
        add("c", vec![InputDecl::Wire, named("other", "jtag")]),
        Err(BindError::NotAnInput {
            upstream: name("pulses"),
            definition: name("pulses")
        })
    );
    // A wire binding of a decoder that only stacks.
    let stacked_only = Definition::new("pairs", 1, pairs_schema()).with_inputs([any()]);
    assert_eq!(alone(stacked_only), Err(BindError::NoWireInput));
}

/// A stacked binding refused for its settings leaves the host as it was, and the host runs on.
#[test]
fn a_refused_stacked_binding_leaves_its_upstream_as_it_was() {
    let (mut h, [p, q]) = pulses_host(line(1, 2, 10, vec![]), HostOptions::default());
    let input = UpstreamDecl::new("in", Mode::Whole).with_kinds(["pulse"]);
    let def = stacked("set", pulses_schema(), input);
    let given = [("none", Setting::Flag(true))];
    assert_eq!(
        swallow(&mut h, "stacked", def, InputSpec::Upstream(p), &given),
        Err(BindError::UnknownSetting(name("none")))
    );
    run_all(&mut h);
    assert!(h.finished(p).is_some() && h.finished(q).is_some());
}

#[test]
fn a_setting_for_some_inputs_is_refused_on_the_others() {
    let (mut h, [p, _]) = pulses_host(line(1, 2, 10, vec![]), HostOptions::default());
    let def = Arc::new(
        Definition::new("set", 1, pulses_schema())
            .with_inputs([
                InputDecl::Wire,
                UpstreamDecl::new("in", Mode::Whole)
                    .with_kinds(["pulse"])
                    .into(),
            ])
            .with_settings(vec![
                SettingDecl::flag("edge", false).for_inputs([InputId(0)]),
            ]),
    );
    let mut add = |n, settings: &[(&str, Setting)]| {
        swallow(&mut h, n, def.clone(), InputSpec::Upstream(p), settings)
    };
    let edge = [("edge", Setting::Flag(true))];
    assert_eq!(
        add("given", &edge).unwrap_err(),
        BindError::NotForInput(name("edge"))
    );
    add("bare", &[]).unwrap();
    assert_eq!(
        bound(def.clone(), vec![], &edge)
            .unwrap()
            .flag(SettingId(0)),
        Ok(true)
    );
}

#[test]
fn a_checkpoint_restores_only_where_the_settings_are_the_same() {
    let host = |tail| {
        let source = Few(line(20, 3, 20, vec![]), 1);
        pulses_host_tail(source, tail, HostOptions::default())
    };
    let (mut h, [p, _]) = host(2);
    h.run_until(|h| h.consumed(p) >= 100).unwrap();
    let cut = h.checkpoint(p).unwrap();
    assert!(host(2).0.restore(&cut).is_ok());
    assert!(matches!(
        host(3).0.restore(&cut),
        Err(CheckpointError::Incompatible)
    ));
}

#[test]
fn a_label_that_shows_a_field_its_kind_does_not_declare_is_refused() {
    let schema = |labels: Vec<escapement_tickwave_decode::Label>| {
        Schema::new(vec![
            KindDecl::new("a")
                .with_fields(vec![
                    field("n", FieldType::Word { bits: 8 }).with_short("N"),
                ])
                .with_labels(labels),
        ])
    };
    let add = |schema| alone((*definition("a", schema)).clone());
    let label = escapement_tickwave_decode::Label::default;
    assert!(add(schema(vec![label().text("n ").field(FieldId(0))])).is_ok());
    assert!(matches!(
        add(schema(vec![label().field(FieldId(1))])),
        Err(BindError::Schema(SchemaError::LabelField(k))) if k == "a"
    ));
    assert!(matches!(
        add(schema(vec![label().text("")])),
        Err(BindError::Schema(SchemaError::BadName))
    ));
    assert!(matches!(
        add(schema(vec![
            label();
            escapement_tickwave_decode::MAX_LABELS + 1
        ])),
        Err(BindError::Schema(SchemaError::TooMany { .. }))
    ));
}

/// A label naming a linked item's field names a link to one kind of the analysis's own, and a
/// field that kind declares.
#[test]
fn a_label_that_shows_a_linked_items_field_names_one_own_kind_and_a_field_of_it() {
    let schema = |links: Vec<LinkDecl>, field_of: u16| {
        Schema::new(vec![
            KindDecl::new("group").with_fields(vec![field("count", FieldType::Word { bits: 8 })]),
            KindDecl::new("pulse").with_links(links).with_labels(vec![
                escapement_tickwave_decode::Label::default().linked(LinkId(0), FieldId(field_of)),
            ]),
        ])
    };
    let add = |schema| alone((*definition("a", schema)).clone());
    let to = |kinds: &[&'static str]| {
        let to = kinds.iter().map(|k| LinkTo::Own(name(k))).collect();
        vec![LinkDecl::new("group", to)]
    };
    assert!(add(schema(to(&["group"]), 0)).is_ok());
    let refused =
        |s| matches!(add(s), Err(BindError::Schema(SchemaError::LabelField(k))) if k == "pulse");
    assert!(refused(schema(to(&["group"]), 1)), "a field the kind lacks");
    assert!(
        refused(schema(to(&["group", "pulse"]), 0)),
        "a link to two kinds"
    );
    assert!(refused(schema(vec![], 0)), "no such link");
    let upstream = vec![LinkDecl::new("group", vec![LinkTo::Upstream(name("x"))])];
    assert!(
        refused(schema(upstream, 0)),
        "a link to another analysis's item"
    );
}

#[test]
fn a_kind_reads_as_text_from_a_field_of_bytes_it_declares() {
    let schema = |ty: FieldType, text: u16| {
        Schema::new(vec![
            KindDecl::new("a")
                .with_fields(vec![field("data", ty)])
                .with_text(FieldId(text)),
        ])
    };
    let add = |schema| alone((*definition("a", schema)).clone());
    assert!(add(schema(FieldType::Word { bits: 8 }, 0)).is_ok());
    assert!(add(schema(FieldType::Bits { max: 64 }, 0)).is_ok());
    for (ty, at) in [
        (FieldType::Word { bits: 16 }, 0),
        (FieldType::Bool, 0),
        (FieldType::Word { bits: 8 }, 1),
    ] {
        assert!(matches!(
            add(schema(ty, at)),
            Err(BindError::Schema(SchemaError::TextField(k))) if k == "a"
        ));
    }
}

#[test]
fn what_a_field_calls_wrong_is_a_name_it_takes() {
    let add = |ty: FieldType, wrong: u16| {
        let kind = KindDecl::new("a").with_fields(vec![field("p", ty).with_wrong(wrong)]);
        alone((*definition("a", Schema::new(vec![kind]))).clone())
    };
    let names = || FieldType::Name(vec![name("ok"), name("bad")]);
    assert!(add(names(), 1).is_ok());
    for (ty, wrong) in [(names(), 2), (FieldType::Bool, 1)] {
        assert!(matches!(
            add(ty, wrong),
            Err(BindError::Schema(SchemaError::Wrong { kind, field })) if kind == "a" && field == "p"
        ));
    }
}

/// A stacked run takes its upstream's output as it comes, so only a wire analysis's chain is
/// sought or replaced; with no checkpoint, it starts again where its forward run did.
#[test]
fn only_a_wire_analysis_is_sought_or_replaced() {
    let (mut h, [p, q]) = pulses_host(line(40, 3, 20, vec![]), HostOptions::default());
    run_all(&mut h);
    assert!(matches!(h.seek(q, 100), Err(CheckpointError::NotARoot(_))));
    assert!(matches!(
        h.replace(q, None),
        Err(CheckpointError::NotARoot(_))
    ));
    assert!(h.replace(p, None).is_ok());

    let mut h = Host::default();
    let input = InputSpec::Wire {
        source: Box::new(line(40, 3, 20, vec![])),
        local: Some(500),
    };
    let pulses = Factory::edges::<Pulses>();
    let p = h.add(name("pulses"), pulses, input, &[], all());
    let p = p.unwrap();
    run_all(&mut h);
    assert_eq!(h.seek(p, 0), Ok(Seek::FromStart));
    assert_eq!(h.consumed(p), 500);
}

/// A checkpoint restores only onto a chain reading the same input as the one it was taken of.
#[test]
fn a_checkpoint_restores_only_onto_a_chain_reading_the_same_input() {
    let (mut h, [p, _]) = pulses_host(Few(line(40, 3, 20, vec![]), 1), HostOptions::default());
    for _ in 0..20 {
        h.step().unwrap();
    }
    let cut = h.checkpoint(p).unwrap();
    let (mut same, _) = pulses_host(Few(line(40, 3, 20, vec![]), 1), HostOptions::default());
    assert!(same.restore(&cut).is_ok());
    let (mut other, [p, _]) = pulses_host(line(40, 3, 21, vec![]), HostOptions::default());
    let refused = Some(CheckpointError::Incompatible);
    assert_eq!(other.restore(&cut).err(), refused);
    let window = Span {
        start: 300,
        end: 400,
    };
    assert_eq!(other.derive_from(p, window, &cut).err(), refused);
}

/// Each item's id and width, in id order.
fn widths(store: &Store) -> Vec<(Id, u64)> {
    (store.items().values())
        .map(|i| match i.field(WIDTH).map(|f| &f.value) {
            Some(&Value::Word { value, .. }) => (i.id, value),
            _ => (i.id, u64::MAX),
        })
        .collect()
}

/// A setting changed on a stacked analysis decodes its chain again from the start, the wire
/// analysis under it too: the stacked run takes its upstream's output only as it comes. What was
/// kept or derived under the old settings goes.
#[test]
fn a_rebound_analysis_decodes_its_chain_again_with_its_new_settings() {
    let (mut h, [p, q]) = pulses_host(Few(line(40, 3, 20, vec![]), 1), HostOptions::default());
    h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
    run_all(&mut h);
    let before = widths(h.store(q));
    assert!(before.len() > 10);
    assert!(h.kept(p).unwrap().count > 0);
    let window = Span {
        start: 300,
        end: 400,
    };
    let w = h.derive(p, window).unwrap().window;
    run_all(&mut h);
    let (rp, rq) = (h.run_id(p), h.run_id(q));
    assert_eq!(h.rebind(q, &[("add", Setting::Int(5))]).unwrap(), [rp, rq]);
    assert_eq!(h.settings(q).int(SettingId(0)), Ok(5));
    assert!(h.run_id(p) != rp && h.run_id(q) != rq);
    assert!(
        h.window_run(w, q).is_none(),
        "its window chains are retired"
    );
    assert_eq!(h.kept(p).unwrap().count, 0, "its checkpoints are dropped");
    assert!(h.store(q).items().is_empty());
    run_all(&mut h);
    let grown: Vec<_> = before.iter().map(|&(id, w)| (id, w + 5)).collect();
    assert_eq!(widths(h.store(q)), grown);
    assert!(h.kept(p).unwrap().count > 0, "kept again as the pass goes");
    let w = h.derive(p, window).unwrap();
    assert!(
        w.restored.is_some(),
        "from a checkpoint under the new settings"
    );
    run_all(&mut h);
    let derived = widths(h.window_run(w.window, q).unwrap().store());
    assert!(!derived.is_empty() && derived.iter().all(|x| grown.contains(x)));
}

#[test]
fn a_refused_rebinding_changes_nothing() {
    let (mut h, [p, q]) = pulses_host(Few(line(40, 3, 20, vec![]), 1), HostOptions::default());
    h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
    run_all(&mut h);
    let w = h
        .derive(
            p,
            Span {
                start: 300,
                end: 400,
            },
        )
        .unwrap()
        .window;
    let (rp, rq, kept) = (h.run_id(p), h.run_id(q), h.kept(p).unwrap().count);
    assert_eq!(
        h.rebind(q, &[("add", Setting::Int(101))]),
        Err(BindError::SettingValue(name("add")))
    );
    assert_eq!(
        h.rebind(q, &[("more", Setting::Int(1))]),
        Err(BindError::UnknownSetting(name("more")))
    );
    assert_eq!(
        h.rebind(q, &[("add", Setting::Flag(true))]),
        Err(BindError::SettingValue(name("add")))
    );
    assert_eq!((h.run_id(p), h.run_id(q)), (rp, rq));
    assert_eq!(h.settings(q).int(SettingId(0)), Ok(0));
    assert_eq!(h.kept(p).unwrap().count, kept);
    assert!(h.window_run(w, q).is_some());
}

/// An analysis stacked on a chain that has decoded gets everything from the start, the chain
/// decoding again; on one that has not run, nothing restarts.
#[test]
fn an_analysis_added_on_a_chain_under_way_decodes_it_from_the_start() {
    let line = || Few(common::line(40, 3, 20, vec![]), 1);
    let (mut whole, [_, wq]) = pulses_host(line(), HostOptions::default());
    run_all(&mut whole);
    let want = widths(whole.store(wq));

    let (mut h, p) = pulses_alone(line(), HostOptions::default());
    h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
    run_all(&mut h);
    let window = Span {
        start: 300,
        end: 400,
    };
    let w = h.derive(p, window).unwrap().window;
    let rp = h.run_id(p);
    let q = pairs_on(&mut h, p);
    assert_ne!(h.run_id(p), rp, "the chain decodes again");
    assert!(h.window_run(w, p).is_none());
    assert_eq!(h.kept(p).unwrap().count, 0);
    run_all(&mut h);
    assert_eq!(widths(h.store(q)), want);
    let w = h
        .derive(p, window)
        .expect("checkpoints of the chain as it is");
    run_all(&mut h);
    assert!(
        !h.window_run(w.window, q)
            .unwrap()
            .store()
            .items()
            .is_empty()
    );

    // On one put back to a checkpoint, which has read nothing since.
    let (mut h, p) = pulses_alone(line(), HostOptions::default());
    h.run_until(|h| h.consumed(p) > 300).unwrap();
    let cut = h.checkpoint(p).unwrap();
    h.restore(&cut).unwrap();
    let q = pairs_on(&mut h, p);
    run_all(&mut h);
    assert_eq!(widths(h.store(q)), want);

    let (mut h, p) = pulses_alone(line(), HostOptions::default());
    let rp = h.run_id(p);
    pairs_on(&mut h, p);
    assert_eq!(h.run_id(p), rp, "nothing had run");
}

/// `pulses_schema` with its pulse taking a duration over the channel bound to `port`.
fn measuring(port: &'static str) -> Schema {
    let mut s = pulses_schema();
    s.kinds[0] = s.kinds[0].clone().with_measure(Measure::Duration, port);
    s
}

fn measured(port: &'static str) -> Definition {
    Definition::new("set", 1, measuring(port))
        .with_ports(["clock"])
        .with_optional_ports(["data"])
}

#[test]
fn a_measure_reads_a_wire_port_of_its_decoder() {
    let refused = |e| Err(BindError::Schema(e));
    assert!(bound(Arc::new(measured("clock")), vec![true, true], &[]).is_ok());
    assert!(bound(Arc::new(measured("data")), vec![true, true], &[]).is_ok());
    assert_eq!(
        bound(Arc::new(measured("strobe")), vec![true, true], &[]),
        refused(SchemaError::MeasurePort {
            kind: name("pulse"),
            port: name("strobe")
        })
    );
    // A decoder that takes no wire input measures a port of its chain's wire analysis, which
    // binding it checks (below): its definition alone is not refused.
    let stacked = measured("strobe").with_inputs([UpstreamDecl::new("in", Mode::Whole)]);
    assert_eq!(
        bound(Arc::new(stacked), vec![true, true], &[]),
        Err(BindError::NoWireInput)
    );
}

/// A decoder on two others above a source of `ports`, its pulse measuring `port`.
fn measured_chain(ports: Vec<bool>, port: &'static str) -> Result<(), BindError> {
    let def = Definition::new("top", 1, measuring(port));
    three_deep(ports, None, def, &[]).map(drop)
}

#[test]
fn a_summary_kinds_parents_are_summary_kinds() {
    let kinds = |parent_summary: bool| {
        let session = KindDecl::new("session");
        let session = if parent_summary {
            session.as_summary()
        } else {
            session
        };
        let group = KindDecl::new("group")
            .with_parents(["session"])
            .as_summary();
        Definition::new("sessions", 1, Schema::new(vec![session, group])).with_ports(["clock"])
    };
    assert!(bound(Arc::new(kinds(true)), vec![true], &[]).is_ok());
    assert_eq!(
        bound(Arc::new(kinds(false)), vec![true], &[]),
        Err(BindError::Schema(SchemaError::SummaryParent {
            kind: name("group"),
            parent: name("session"),
        }))
    );
}

#[test]
fn a_stacked_kind_measures_a_port_its_chains_wire_analysis_binds() {
    assert_eq!(measured_chain(vec![true, true], "clock"), Ok(()));
    assert_eq!(measured_chain(vec![true, true], "data"), Ok(()));
    let unmeasured = |port: &'static str| {
        Err(BindError::Unmeasured {
            kind: name("pulse"),
            port: name(port),
        })
    };
    assert_eq!(
        measured_chain(vec![true, false], "data"),
        unmeasured("data"),
        "the wire analysis leaves the port out"
    );
    assert_eq!(
        measured_chain(vec![true, true], "strobe"),
        unmeasured("strobe"),
        "the wire analysis has no such port"
    );
}

#[test]
fn a_binding_that_leaves_out_a_port_a_kind_measures_is_refused() {
    let def = Arc::new(measured("data"));
    assert_eq!(
        bound(def.clone(), vec![true, false], &[]),
        Err(BindError::Unmeasured {
            kind: name("pulse"),
            port: name("data")
        })
    );
    assert!(bound(def, vec![true, true], &[]).is_ok());
    assert!(
        bound(Arc::new(measured("clock")), vec![true, false], &[]).is_ok(),
        "a port no kind measures may still be left out"
    );
}

/// What an item holds besides its elements, to compare items handed over with items kept.
fn whole(i: &Item) -> String {
    format!(
        "{:?}",
        (
            i.id, i.parent, i.start, i.end, i.status, &i.fields, &i.links
        )
    )
}

/// A pass keeping nothing hands each item over whole as it closes, as a pass keeping everything
/// holds it: kept, held for a checkpoint, or dropped at once. Window chains and checkpoints hold
/// none of it, and a run that replaces the forward one hands over from its own start.
#[test]
fn a_forward_run_hands_each_item_over_whole_as_it_closes() {
    let input = || {
        // A gap from inside the pulse that rises at 510.
        let mut l = line(80, 3, 20, vec![]);
        l.gaps = vec![Span {
            start: 511,
            end: 560,
        }];
        l
    };
    // Each pulse ends 5 past its fall, so some end past the input a checkpoint has taken.
    let host = || pulses_host_tail(Few(input(), 1), 5, HostOptions::default());
    let (mut all, [ap, aq]) = host();
    run_all(&mut all);
    let want = |a| -> Vec<String> { all.store(a).items().values().map(whole).collect() };
    let (want_p, want_q) = (want(ap), want(aq));
    assert!(
        (all.store(ap).items().values()).any(|i| matches!(i.status, Some(Status::Incomplete(_)))),
        "a pulse the gap cuts"
    );
    assert!(all.store(aq).items().values().all(|i| !i.links.is_empty()));
    let handed = |keep: bool, checkpoints: bool| {
        let (mut h, [p, q]) = host();
        if !keep {
            h.set_keep(p, vec![]);
            h.set_keep(q, vec![]);
        }
        if checkpoints {
            h.keep_checkpoints(p, Keeping::new(1, usize::MAX)).unwrap();
        }
        h.hand_over(p);
        h.hand_over(q);
        let (mut got_p, mut got_q) = (vec![], vec![]);
        while h.step().unwrap() {
            got_p.extend(h.handed(p));
            got_q.extend(h.handed(q));
        }
        let sorted = |mut v: Vec<Item>| {
            assert!(v.iter().all(|i| i.end.is_some() && i.status.is_some()));
            v.sort_by_key(|i| i.id);
            v.iter().map(whole).collect::<Vec<_>>()
        };
        (sorted(got_p), sorted(got_q), h, [p, q])
    };
    for (keep, checkpoints) in [(false, false), (false, true), (true, false)] {
        let (got_p, got_q, h, [_, q]) = handed(keep, checkpoints);
        let case = format!("keeping {keep}, checkpoints {checkpoints}");
        assert_eq!(got_p, want_p, "{case}");
        assert_eq!(got_q, want_q, "{case}");
        assert_eq!(h.store(q).items().is_empty(), !keep, "{case}");
    }

    let (_, _, mut h, [p, q]) = handed(false, true);
    let (mut unhanded, [u, v]) = host();
    unhanded.set_keep(u, vec![]);
    unhanded.set_keep(v, vec![]);
    unhanded
        .keep_checkpoints(u, Keeping::new(1, usize::MAX))
        .unwrap();
    run_all(&mut unhanded);
    assert_eq!(
        h.kept(p).map(|k| k.bytes),
        unhanded.kept(u).map(|k| k.bytes),
        "a checkpoint holds nothing to hand over"
    );
    let window = Span {
        start: 700,
        end: 800,
    };
    let w = h.derive(p, window).unwrap().window;
    run_all(&mut h);
    assert!(!win(&h, w, q).store().items().is_empty());
    assert!(
        h.handed(p).is_empty() && h.handed(q).is_empty(),
        "the window hands over nothing"
    );
    h.seek(p, 700).unwrap();
    run_all(&mut h);
    let again = h.handed(q);
    assert!(
        !again.is_empty() && again.len() < want_q.len(),
        "from the checkpoint on"
    );
    assert_eq!(h.seek(p, Tick::MIN).unwrap(), Seek::FromStart);
    run_all(&mut h);
    assert_eq!(h.handed(q).len(), want_q.len(), "from the start, all again");
    h.hand_over_summaries(q);
    h.seek(p, Tick::MIN).unwrap();
    run_all(&mut h);
    assert!(h.handed(q).is_empty(), "no kind of its is a summary kind");
    let (mut off, [o, _]) = host();
    run_all(&mut off);
    assert!(off.handed(o).is_empty(), "nothing where it is not asked");
}

/// The fields an input reads and an output-only setting are checked when the decoder is added:
/// each names what there is, and binding finds the fields upstream.
#[test]
fn the_fields_an_input_reads_and_output_only_settings_are_checked_when_added() {
    let mut h = Host::default();
    let a = swallow(&mut h, "toy", toy(), on_wire(Nothing::default()), &[]).unwrap();
    let mut stack = |n: &'static str, input: UpstreamDecl| {
        let def = Definition::new(n, 1, toy_schema()).with_inputs([input]);
        swallow(&mut h, n, Arc::new(def), InputSpec::Upstream(a), &[])
    };
    let pieces = || UpstreamDecl::new("in", Mode::Parts).with_kinds(["frame"]);
    assert_eq!(
        stack("a", pieces().with_fields("child", ["v"])).unwrap_err(),
        BindError::Schema(SchemaError::FieldsKind {
            input: name("in"),
            kind: name("child"),
        }),
        "a kind it doesn't read"
    );
    assert!(matches!(
        stack(
            "b",
            pieces()
                .with_fields("frame", ["v"])
                .with_fields("frame", ["n"])
        ),
        Err(BindError::Schema(SchemaError::FieldsKind { .. }))
    ));
    assert_eq!(
        stack("d", pieces().with_fields("frame", ["nope"])).unwrap_err(),
        BindError::UnknownField {
            upstream: name("toy"),
            kind: name("frame"),
            field: name("nope"),
        }
    );
    assert!(stack("e", pieces().with_fields("frame", ["v", "p"])).is_ok());
    let wired = |settings| alone((*toy()).clone().with_settings(settings));
    let marked = |fields: Vec<&'static str>| SettingDecl::flag("f", false).output_only(fields);
    assert!(wired(vec![marked(vec!["v", "b"])]).is_ok());
    assert!(wired(vec![marked(vec![])]).is_ok(), "drivers alone");
    assert_eq!(
        wired(vec![marked(vec!["nope"])]).unwrap_err(),
        BindError::Schema(SchemaError::OutputField {
            setting: name("f"),
            field: name("nope"),
        })
    );
}
