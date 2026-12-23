//! The host's rules, on synthetic analyses.

mod common;

use common::*;
use escapement_tickwave_decode::{
    AnalysisId, Batch, BindError, Bound, CONTRACT, Cause, CheckpointError, Contract, Decoder,
    Definition, Delivery, Element, ElementType, Exchange, FieldDecl, FieldId, FieldType, Host,
    HostOptions, Id, InputDecl, InputId, InputSpec, Keeping, KindDecl, KindId, LinkDecl, LinkId,
    LinkTo, LogEntry, MAX_PHRASE, Measure, Mismatch, Mode, Name, Need, Notation, Observation, Op,
    Pause, PortDecl, Reason, Ref, Refusal, Refused, Reply, Request, Role, RunView, Schema,
    SchemaError, Seek, SeqId, Setting, SettingDecl, SettingId, Source, SourceError, Span, Status,
    Tick, TickLength, Time, UpstreamDecl, Value, Window, WindowId, field, name, seq,
};
use std::sync::{Arc, Mutex, atomic::Ordering::Relaxed};

fn toy_host(turns: Vec<Vec<Act>>, options: HostOptions) -> (Host, AnalysisId) {
    let mut h = Host::new(options);
    let a = h
        .add(
            name("toy"),
            toy(),
            InputSpec::Wire {
                source: Box::new(Nothing::default()),
                local: None,
            },
            Box::new(move |_, _| Box::new(script(turns.clone()))),
            &[],
            all(),
        )
        .unwrap();
    (h, a)
}

fn batch(h: &Host, a: AnalysisId, seq: u64, ops: Vec<Op>) -> Batch {
    Batch::new(h.run_id(a), seq, ops)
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

#[test]
fn a_decoder_for_a_contract_the_host_does_not_run_is_refused_when_added() {
    let mut h = Host::default();
    let with = |contract| Arc::new((*toy()).clone().with_contract(contract));
    let add = |h: &mut Host, n: &'static str, def| {
        h.add(
            name(n),
            def,
            InputSpec::Wire {
                source: Box::new(Nothing::default()),
                local: None,
            },
            Box::new(|_, _| Box::new(script(vec![]))),
            &[],
            all(),
        )
    };
    let newer = Contract {
        minor: CONTRACT.minor + 1,
        ..CONTRACT
    };
    assert_eq!(
        add(&mut h, "a", with(newer)).unwrap_err(),
        BindError::Contract {
            decoder: name("toy"),
            wants: newer,
            runs: CONTRACT,
        }
    );
    let other = Contract {
        major: CONTRACT.major + 1,
        minor: 0,
    };
    assert!(matches!(
        add(&mut h, "b", with(other)),
        Err(BindError::Contract { .. })
    ));
    assert!(
        add(&mut h, "c", with(CONTRACT)).is_ok(),
        "a decoder of the host's own contract is added"
    );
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
    ];
    for (k, (s, why)) in refused.into_iter().enumerate() {
        let mut h = Host::default();
        let mut def = (*toy()).clone();
        def.schema = s;
        let def = Arc::new(def);
        let got = h.add(
            name("toy"),
            def,
            InputSpec::Wire {
                source: Box::new(Nothing::default()),
                local: None,
            },
            Box::new(|_, _| Box::new(script(vec![]))),
            &[],
            all(),
        );
        assert_eq!(got.err(), Some(BindError::Schema(why)), "schema {k}");
    }

    let (mut h, [p, _]) = pulses_host(line(1, 2, 10, vec![]), 100, None, HostOptions::default());
    let mut sub =
        |kinds: Vec<&'static str>, mode, sequences: Vec<&'static str>, n: &'static str| {
            h.add(
                name(n),
                stacked(
                    "pairs",
                    pairs_schema(),
                    UpstreamDecl::new("in", mode)
                        .with_kinds(kinds)
                        .with_sequences(sequences),
                ),
                InputSpec::Upstream(p),
                Box::new(|_, _| Box::new(Pairs::default())),
                &[],
                all(),
            )
        };
    assert!(matches!(
        sub(vec!["frame"], Mode::Pieces, vec![], "x"),
        Err(BindError::UnknownKind { .. })
    ));
    assert!(matches!(
        sub(vec!["pulse"], Mode::Completed, vec!["levels"], "x"),
        Err(BindError::SequenceInCompleted(_))
    ));
    assert!(matches!(
        sub(vec!["pulse"], Mode::Pieces, vec!["bits"], "x"),
        Err(BindError::UnknownSequence(_))
    ));
    assert!(matches!(
        sub(vec!["pulse"], Mode::Pieces, vec!["levels"], "pairs"),
        Err(BindError::DuplicateAnalysis(_))
    ));
    assert!(sub(vec!["pulse"], Mode::Pieces, vec!["levels"], "x").is_ok());
    // An id from a host with more analyses than this one.
    let mut other = Host::default();
    let ids: Vec<AnalysisId> = (0..10)
        .map(|k| {
            let n = format!("t{k}");
            let source = Box::new(Nothing::default());
            let input = InputSpec::Wire {
                source,
                local: None,
            };
            other.add(
                n.into(),
                toy(),
                input,
                Box::new(|_, _| Box::new(Swallow)),
                &[],
                all(),
            )
        })
        .collect::<Result<_, _>>()
        .unwrap();
    let foreign = ids[9];
    let missing = h.add(
        name("y"),
        stacked(
            "pairs",
            pairs_schema(),
            UpstreamDecl::new("in", Mode::Completed),
        ),
        InputSpec::Upstream(foreign),
        Box::new(|_, _| Box::new(Pairs::default())),
        &[],
        all(),
    );
    assert_eq!(missing.unwrap_err(), BindError::NoAnalysis(foreign));
}

#[test]
fn every_operation_is_checked_and_a_batch_commits_whole() {
    let (mut h, a) = toy_host(vec![], HostOptions::default());
    let f = frame(10);
    h.submit(batch(&h, a, 0, vec![open(f, 10)])).unwrap();
    let el = |value| Element::new(value, Observation::Wire(12), Span { start: 11, end: 13 });
    let span = Some(Span { start: 10, end: 12 });
    let word = |value, bits| Value::Word { value, bits };
    let refused = [
        (
            set(f, FieldId(7), Value::Bool(true)),
            Mismatch::Field {
                kind: FRAME,
                field: 7,
            },
        ),
        (
            set(f, V, word(1, 16)),
            Mismatch::Type {
                kind: FRAME,
                field: 0,
            },
        ),
        (
            set(f, V, word(256, 8)),
            Mismatch::Type {
                kind: FRAME,
                field: 0,
            },
        ),
        (
            set(f, N, Value::Name(2)),
            Mismatch::Type {
                kind: FRAME,
                field: 1,
            },
        ),
        (
            set(f, N, Value::Bool(true)),
            Mismatch::Type {
                kind: FRAME,
                field: 1,
            },
        ),
        (
            set(f, P, Value::Phase),
            Mismatch::Unspanned {
                kind: FRAME,
                field: 2,
            },
        ),
        (
            Op::Set {
                id: f,
                field: P,
                value: Value::Phase,
                span,
                driver: Some(Role(1)),
            },
            Mismatch::Role(1),
        ),
        (
            set(
                f,
                V,
                Value::Unknown {
                    reason: Reason(1),
                    needs: None,
                },
            ),
            Mismatch::Reason(1),
        ),
        (
            set(
                f,
                V,
                Value::Unknown {
                    reason: Reason(0),
                    needs: Some(Need(3)),
                },
            ),
            Mismatch::Need(3),
        ),
        (
            Op::Extend {
                id: f,
                seq: BITS,
                offset: 0,
                elements: vec![el(2)],
            },
            Mismatch::Element {
                kind: FRAME,
                seq: 0,
                value: 2,
            },
        ),
        (
            Op::Extend {
                id: f,
                seq: SeqId(1),
                offset: 0,
                elements: vec![el(1)],
            },
            Mismatch::Sequence {
                kind: FRAME,
                seq: 1,
            },
        ),
        (
            Op::Link {
                id: f,
                link: LinkId(1),
                other: Ref::Own(f),
            },
            Mismatch::Link {
                kind: FRAME,
                link: 1,
            },
        ),
        (
            Op::Link {
                id: f,
                link: LinkId(0),
                other: Ref::Own(Id::new(CHILD, 11)),
            },
            Mismatch::LinkTarget {
                kind: FRAME,
                link: 0,
                to: Ref::Own(Id::new(CHILD, 11)),
            },
        ),
        (
            Op::Link {
                id: f,
                link: LinkId(0),
                other: Ref::Upstream(f),
            },
            Mismatch::LinkTarget {
                kind: FRAME,
                link: 0,
                to: Ref::Upstream(f),
            },
        ),
        (
            Op::Open {
                id: Id::new(FRAME, 11),
                parent: Some(f),
                start: 11,
            },
            Mismatch::Parent {
                kind: FRAME,
                parent: FRAME,
            },
        ),
        (
            Op::Close {
                cut: None,
                id: f,
                end: 20,
                status: Status::Incomplete(Cause(4)),
            },
            Mismatch::Cause(4),
        ),
        (open(Id::new(KindId(9), 11), 11), Mismatch::Kind(KindId(9))),
    ];
    for (k, (op, why)) in refused.into_iter().enumerate() {
        let good = set(f, V, word(1, 8));
        let got = h.submit(batch(&h, a, 1, vec![good, op]));
        assert_eq!(got, Err(Refusal::Schema { op: 1, why }), "case {k}");
    }
    assert!(
        h.store(a).items()[&f].fields.is_empty(),
        "a refused batch commits nothing"
    );

    let lifecycle = [
        (vec![open(f, 10)], Refused::Reopened),
        (vec![set(frame(30), V, word(1, 8))], Refused::NotOpen),
        (
            vec![set(f, V, word(1, 8)), set(f, V, word(2, 8))],
            Refused::FieldTwice,
        ),
        (
            vec![Op::Set {
                id: f,
                field: P,
                value: Value::Phase,
                span: Some(Span { start: 9, end: 12 }),
                driver: None,
            }],
            Refused::BeforeStart,
        ),
        (
            vec![Op::Extend {
                id: f,
                seq: BITS,
                offset: 1,
                elements: vec![el(1)],
            }],
            Refused::OffsetGap {
                expected: 0,
                got: 1,
            },
        ),
        (
            vec![Op::Extend {
                id: f,
                seq: BITS,
                offset: 0,
                elements: vec![el(1); 65],
            }],
            Refused::ChunkTooLong,
        ),
        (
            vec![
                Op::Extend {
                    id: f,
                    seq: BITS,
                    offset: 0,
                    elements: vec![el(1)],
                },
                close(f, 12),
            ],
            Refused::PastEnd,
        ),
        (vec![close(f, 9)], Refused::EndBeforeStart),
        (
            vec![Op::Open {
                id: Id::new(CHILD, 12),
                parent: Some(frame(40)),
                start: 12,
            }],
            Refused::ParentNotOpen,
        ),
        (
            vec![Op::Open {
                id: Id::new(CHILD, 9),
                parent: Some(f),
                start: 9,
            }],
            Refused::OutsideParent,
        ),
        (
            vec![
                Op::Open {
                    id: Id::new(CHILD, 12),
                    parent: Some(f),
                    start: 12,
                },
                close(f, 20),
            ],
            Refused::ChildOpen,
        ),
        (
            vec![set(
                f,
                B,
                Value::Bits {
                    bytes: vec![0; 2].into(),
                    bits: 4,
                },
            )],
            Refused::ValueTooLong,
        ),
    ];
    for (k, (ops, why)) in lifecycle.into_iter().enumerate() {
        let n = ops.len() - 1;
        let got = h.submit(batch(&h, a, 1, ops));
        assert_eq!(got, Err(Refusal::Lifecycle { op: n, why }), "case {k}");
    }
    let counts = h.store(a).counts;
    assert_eq!(
        (counts.ops, counts.opens),
        (1, 1),
        "refused batches count nothing"
    );

    assert_eq!(
        h.submit(batch(&h, a, 3, vec![])),
        Err(Refusal::BatchOrder {
            expected: 1,
            got: 3
        })
    );
    let child = Id::new(CHILD, 12);
    let ops = vec![
        Op::Open {
            id: child,
            parent: Some(f),
            start: 12,
        },
        close(child, 18),
        Op::Link {
            id: f,
            link: LinkId(0),
            other: Ref::Own(frame(3)),
        },
        Op::Extend {
            id: f,
            seq: BITS,
            offset: 0,
            elements: vec![el(1), el(0)],
        },
        close(f, 19),
    ];
    h.submit(batch(&h, a, 1, ops)).unwrap();
    let item = &h.store(a).items()[&f];
    assert_eq!((item.end, item.seq(BITS).len()), (Some(19), 2));
    assert_eq!(h.id_text(a, &f), "toy/frame/10");
    assert_eq!(h.id_text(a, &Id { disc: 2, ..child }), "toy/child/12.2");
}

#[test]
fn a_batch_past_the_declared_open_bound_is_refused_where_it_passes_it() {
    let (mut h, a) = toy_host(vec![], HostOptions::default());
    let ops: Vec<Op> = (0..5).map(|k| open(frame(k), k)).collect();
    assert_eq!(
        h.submit(batch(&h, a, 0, ops.clone())),
        Err(Refusal::Lifecycle {
            op: 4,
            why: Refused::TooManyOpen {
                open: 5,
                at_most: 4
            },
        })
    );
    assert_eq!(h.store(a).open_count(), 0);
    let mut ops = ops;
    ops.insert(4, close(frame(0), 4));
    h.submit(batch(&h, a, 0, ops)).unwrap();
    assert_eq!(h.store(a).counts.peak_open, 4);
}

#[test]
fn frontiers_bound_new_starts_and_retire_closed_ids() {
    let options = options(|o| o.recent_at_most = 3);
    let (mut h, a) = toy_host(vec![], options);
    let at = |h: &Host, seq, ops, frontier| {
        let mut b = batch(h, a, seq, ops);
        b.frontier = Some(frontier);
        b
    };
    assert_eq!(
        h.submit(at(&h, 0, vec![], 5)),
        Err(Refusal::FrontierAhead {
            got: 5,
            input: Tick::MIN
        }),
        "nothing taken yet"
    );
    // Take input to 100 through a turn.
    let mut h = {
        let turns = vec![vec![Act::Request(0, 100)], vec![Act::TakeReply]];
        toy_host(turns, options).0
    };
    h.step().unwrap();
    h.step().unwrap();
    assert_eq!(h.consumed(a), 100);
    let ids: Vec<Id> = (0..4).map(|k| frame(10 + k)).collect();
    let mut ops = vec![];
    for &id in &ids[..3] {
        ops.push(open(id, id.anchor));
        ops.push(close(id, id.anchor + 1));
    }
    h.submit(at(&h, 0, ops, 10)).unwrap();
    assert_eq!(h.peak_recent(a), 3);
    assert_eq!(
        h.submit(at(&h, 1, vec![open(ids[3], 13), close(ids[3], 14)], 10)),
        Err(Refusal::TooManyRecent {
            held: 4,
            at_most: 3
        }),
        "a run whose frontier holds still cannot hold every closed id"
    );
    assert_eq!(
        h.submit(at(&h, 1, vec![open(ids[0], 10)], 10)),
        Err(Refusal::Lifecycle {
            op: 0,
            why: Refused::Reopened
        }),
        "a closed id ahead of the frontier is held"
    );
    assert_eq!(
        h.submit(at(&h, 1, vec![], 9)),
        Err(Refusal::FrontierBack { was: 10, got: 9 })
    );
    h.submit(at(&h, 1, vec![open(ids[3], 13), close(ids[3], 14)], 13))
        .unwrap();
    assert_eq!(
        h.peak_recent(a),
        3,
        "the frontier retired the ids behind it"
    );
    assert_eq!(
        h.submit(at(&h, 2, vec![open(frame(12), 12)], 13)),
        Err(Refusal::LateStart {
            op: 0,
            at: 12,
            frontier: 13
        })
    );
    assert_eq!(
        h.submit(at(&h, 2, vec![open(frame(13), 14)], 13)),
        Err(Refusal::AnchorBeforeStart { op: 0 })
    );
    assert_eq!(h.settled(a), 13);
}

#[test]
fn replies_carry_their_run_and_are_taken_once() {
    let turns = vec![
        vec![Act::Request(0, 10)],
        vec![Act::TakeReply, Act::Request(10, 20)],
    ];
    let (mut h, a) = toy_host(turns, HostOptions::default());
    h.step().unwrap();
    let first = h.outstanding(a).unwrap();
    let reply = h.take_io().unwrap().unwrap();
    h.replace(a, None).unwrap();
    assert_eq!(
        h.reply(reply),
        Err(Refusal::StaleReply {
            got: first,
            outstanding: None
        }),
        "a reply to a retired run is refused"
    );
    h.step().unwrap();
    let id = h.outstanding(a).unwrap();
    assert_ne!(id.run, first.run);
    let reply = h.take_io().unwrap().unwrap();
    h.reply(reply).unwrap();
    let again = Reply::new(id, Default::default());
    assert!(
        matches!(h.reply(again), Err(Refusal::StaleReply { .. })),
        "a reply is consumed once"
    );
    h.step().unwrap();
    assert_eq!(h.consumed(a), 10);
}

#[test]
fn a_decoder_that_breaks_the_rules_is_refused_never_a_panic() {
    let twice = vec![vec![Act::Request(0, 10), Act::Request(10, 20)]];
    let (mut h, a) = toy_host(twice, HostOptions::default());
    assert_eq!(h.turn(a), Err(Refusal::RequestTwice(h.run_id(a))));

    let left_open = vec![vec![Act::Emit(open(frame(0), 0)), Act::Finish(5)]];
    let (mut h, a) = toy_host(left_open, HostOptions::default());
    assert_eq!(
        h.turn(a),
        Err(Refusal::LeftOpen {
            run: h.run_id(a),
            open: 1
        })
    );

    let (mut h, a) = toy_host(vec![vec![]], HostOptions::default());
    let t = h.begin_turn(a).unwrap();
    assert_eq!(
        h.begin_turn(a).err(),
        Some(Refusal::TurnUnderWay(h.run_id(a)))
    );
    assert!(!h.runnable(a), "a run whose turn is out does not run again");
    assert!(h.checkpoint(a).is_err(), "nor is it checkpointed");
    assert_eq!(h.end_turn(t), Ok(Pause::Input), "a turn handed back unrun");
    assert!(h.begin_turn(a).is_ok());
}

/// Every frame open and closed in turn, one at each tick of `at`.
fn frames(at: &[Tick]) -> Vec<Op> {
    (at.iter())
        .flat_map(|&t| [open(frame(t), t), close(frame(t), t + 1)])
        .collect()
}

/// The toy decoder on a wire, and a sink on its frames' pieces that records each piece's op.
fn toy_and_sink(options: HostOptions) -> (Host, AnalysisId, AnalysisId, Arc<Mutex<Vec<Op>>>) {
    struct Record(Arc<Mutex<Vec<Op>>>);
    impl Decoder for Record {
        fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
            while let Some(d) = ex.receive() {
                if let Delivery::Piece { piece, .. } = d {
                    self.0.lock().unwrap().push(piece.op().clone());
                }
            }
            if ex.more() { Pause::Work } else { Pause::Input }
        }
    }
    let mut h = Host::new(options);
    let a = h
        .add(
            name("toy"),
            toy(),
            InputSpec::Wire {
                source: Box::new(Nothing::default()),
                local: None,
            },
            Box::new(|_, _| Box::new(script(vec![]))),
            &[],
            all(),
        )
        .unwrap();
    let got = Arc::new(Mutex::new(vec![]));
    let g = got.clone();
    let sink = h
        .add(
            name("sink"),
            stacked(
                "sink",
                toy_schema(),
                UpstreamDecl::new("in", Mode::Pieces).with_kinds(["frame"]),
            ),
            InputSpec::Upstream(a),
            Box::new(move |_, _| Box::new(Record(g.clone()))),
            &[],
            all(),
        )
        .unwrap();
    (h, a, sink, got)
}

#[test]
fn a_batch_past_the_bound_is_refused() {
    let (mut h, a, _, _) = toy_and_sink(options(|o| o.batch_ops = 4));
    assert_eq!(
        h.submit(batch(&h, a, 0, frames(&[10, 20, 30]))),
        Err(Refusal::TooManyOps { got: 6, at_most: 4 })
    );
    assert!(h.submit(batch(&h, a, 0, frames(&[10, 20]))).is_ok());
}

#[test]
fn a_batch_counts_its_losses_against_the_bound() {
    // Each loss is a delivery to every analysis stacked on it.
    let turn = |n: Tick| {
        let losses: Vec<Act> = (0..n).map(|t| Act::Lost(2 * t, 2 * t + 1)).collect();
        let turns = vec![
            vec![Act::Request(0, 1000)],
            [vec![Act::TakeReply], losses].concat(),
        ];
        let mut h = Host::new(options(|o| o.batch_ops = 4));
        let a = h
            .add(
                name("toy"),
                toy(),
                InputSpec::Wire {
                    source: Box::new(Nothing::default()),
                    local: None,
                },
                Box::new(move |_, _| Box::new(script(turns.clone()))),
                &[],
                all(),
            )
            .unwrap();
        h.turn(a).unwrap();
        let reply = h.take_io().unwrap().unwrap();
        h.reply(reply).unwrap();
        h.turn(a)
    };
    assert!(turn(4).is_ok());
    assert_eq!(turn(5), Err(Refusal::TooManyOps { got: 5, at_most: 4 }));
}

#[test]
fn a_run_whose_frontier_stays_holds_no_more_losses_than_the_bound() {
    let mut turns = vec![vec![Act::Request(0, 1000)], vec![Act::TakeReply]];
    turns.extend((0..10).map(|t| vec![Act::Lost(2 * t, 2 * t + 1)]));
    let mut h = Host::new(options(|o| o.recent_at_most = 5));
    let a = h
        .add(
            name("toy"),
            toy(),
            InputSpec::Wire {
                source: Box::new(Nothing::default()),
                local: None,
            },
            Box::new(move |_, _| Box::new(script(turns.clone()))),
            &[],
            vec![],
        )
        .unwrap();
    h.turn(a).unwrap();
    let reply = h.take_io().unwrap().unwrap();
    h.reply(reply).unwrap();
    let got: Vec<_> = (0..7).map(|_| h.turn(a)).collect();
    assert!(got[..6].iter().all(Result::is_ok), "{got:?}");
    assert_eq!(
        got[6],
        Err(Refusal::TooManyLost {
            held: 6,
            at_most: 5
        })
    );
}

#[test]
fn pieces_of_a_batch_longer_than_a_chunk_arrive_whole_and_in_order() {
    let (mut h, a, sink, got) = toy_and_sink(HostOptions::default());
    let at: Vec<Tick> = (0..400).map(|k| 10 * k).collect();
    let ops = frames(&at);
    assert!(ops.len() > 3 * escapement_tickwave_decode::PIECE_CHUNK);
    h.submit(batch(&h, a, 0, ops.clone())).unwrap();
    while h.runnable(sink) {
        h.turn(sink).unwrap();
    }
    assert_eq!(*got.lock().unwrap(), ops);
}

#[test]
fn lost_input_is_checked_joined_and_delivered_at_its_place() {
    let turns = vec![
        vec![Act::Request(0, 100)],
        vec![Act::TakeReply],
        vec![
            Act::Lost(10, 20),
            Act::Emit(open(frame(30), 30)),
            Act::Lost(20, 25),
        ],
        vec![Act::Emit(close(frame(30), 31)), Act::Frontier(40)],
    ];
    let mut h = Host::new(options(|o| o.log = Some(1 << 10)));
    let a = h
        .add(
            name("toy"),
            toy(),
            InputSpec::Wire {
                source: Box::new(Nothing::default()),
                local: None,
            },
            Box::new(move |_, _| Box::new(script(turns.clone()))),
            &[],
            vec![Span { start: 0, end: 15 }],
        )
        .unwrap();
    let sink = h
        .add(
            name("sink"),
            stacked(
                "sink",
                toy_schema(),
                UpstreamDecl::new("in", Mode::Pieces).with_kinds(["frame"]),
            ),
            InputSpec::Upstream(a),
            Box::new(|_, _| Box::new(script(vec![]))),
            &[],
            all(),
        )
        .unwrap();
    let lost = |h: &Host, seq, lost: Vec<(usize, Span)>| {
        let mut b = batch(h, a, seq, vec![]);
        b.lost = lost;
        b
    };
    assert_eq!(
        h.submit(lost(&h, 0, vec![(0, Span { start: 0, end: 5 })])),
        Err(Refusal::LossAhead {
            got: 5,
            input: Tick::MIN
        }),
        "nothing taken yet"
    );
    h.turn(a).unwrap();
    let reply = h.take_io().unwrap().unwrap();
    h.reply(reply).unwrap();
    h.turn(a).unwrap();
    assert_eq!(h.consumed(a), 100);
    let bad = [
        vec![(0, Span { start: 5, end: 5 })],
        vec![
            (0, Span { start: 5, end: 9 }),
            (0, Span { start: 7, end: 9 }),
        ],
        vec![(1, Span { start: 5, end: 9 })],
    ];
    for (k, l) in bad.into_iter().enumerate() {
        assert!(
            matches!(h.submit(lost(&h, 0, l)), Err(Refusal::LossOrder { .. })),
            "case {k}"
        );
    }
    h.turn(a).unwrap();
    assert_eq!(
        h.lost(a),
        &[Span { start: 10, end: 25 }],
        "adjacent losses join"
    );
    assert_eq!(h.lost_total(a), 2);
    let to_sink: Vec<char> = h
        .log()
        .filter_map(|e| match e {
            LogEntry::Delivered { to, what, .. } if *to == h.run_id(sink) => Some(what.0),
            _ => None,
        })
        .collect();
    assert_eq!(
        to_sink,
        ['G', 'O', 'G'],
        "each loss in its place among the output"
    );
    h.turn(a).unwrap();
    assert_eq!(h.settled(a), 40);
    assert_eq!(
        h.lost(a),
        &[Span { start: 10, end: 25 }],
        "a settled loss that meets a kept span stays"
    );

    // A settled loss nothing keeps is let go; the count stays.
    let turns = vec![
        vec![Act::Request(0, 100)],
        vec![Act::TakeReply, Act::Lost(10, 20), Act::Frontier(5)],
        vec![Act::Frontier(30)],
    ];
    let mut h = Host::default();
    let a = h
        .add(
            name("toy"),
            toy(),
            InputSpec::Wire {
                source: Box::new(Nothing::default()),
                local: None,
            },
            Box::new(move |_, _| Box::new(script(turns.clone()))),
            &[],
            vec![],
        )
        .unwrap();
    run_all(&mut h);
    assert_eq!((h.lost(a), h.lost_total(a)), (&[][..], 1));
}

#[test]
fn a_stacked_analysis_receives_each_loss_in_its_place_and_must_declare_it() {
    let gap = Span {
        start: 95,
        end: 130,
    };
    let (mut h, [p, q]) = pulses_host(line(20, 3, 20, vec![gap]), 50, None, HostOptions::default());
    run_all(&mut h);
    assert_eq!(h.lost(p), &[gap]);
    assert_eq!(h.lost(q), &[gap], "the stacked analysis declared it again");
    let pairs = &h.store(q).items();
    assert!(
        pairs
            .values()
            .all(|i| i.start >= gap.end || i.end.unwrap() <= gap.start),
        "no pair spans the gap"
    );

    // One that takes a loss and does not declare it again is refused.
    let mut h = Host::default();
    let p = h
        .add(
            name("pulses"),
            definition("pulses", pulses_schema()),
            InputSpec::Wire {
                source: Box::new(line(20, 3, 20, vec![gap])),
                local: None,
            },
            Box::new(|_, local| Box::new(Pulses::new(local, 50))),
            &[],
            all(),
        )
        .unwrap();
    let q = h
        .add(
            name("pairs"),
            stacked(
                "pairs",
                pairs_schema(),
                UpstreamDecl::new("in", Mode::Completed).with_kinds(["pulse"]),
            ),
            InputSpec::Upstream(p),
            Box::new(|_, _| Box::new(Swallow)),
            &[],
            all(),
        )
        .unwrap();
    let got = h.run_until(|_| false);
    assert_eq!(
        got,
        Err(Refusal::LossNotDeclared {
            run: h.run_id(q),
            span: gap
        })
    );
}

#[test]
fn completed_items_and_pieces_reach_stacked_analyses_as_subscribed() {
    let options = options(|o| o.log = Some(1 << 12));
    let (mut h, [p, q]) = pulses_host(line(6, 3, 20, vec![]), 35, None, options);
    let subscribe = |h: &mut Host, n: &'static str, sequences: Vec<&'static str>| {
        h.add(
            name(n),
            stacked(
                n,
                toy_schema(),
                UpstreamDecl::new("in", Mode::Pieces)
                    .with_kinds(["pulse"])
                    .with_sequences(sequences),
            ),
            InputSpec::Upstream(p),
            Box::new(|_, _| Box::new(Swallow)),
            &[],
            all(),
        )
        .unwrap()
    };
    let bare = subscribe(&mut h, "bare", vec![]);
    let levels = subscribe(&mut h, "levels", vec!["levels"]);
    run_all(&mut h);
    assert_eq!(h.store(p).counts.closes, 6);
    assert_eq!(h.store(q).counts.closes, 3, "three pairs");
    let pair = h.store(q).items().values().next().unwrap();
    assert_eq!(pair.links, vec![(FIRST, Ref::Upstream(Id::new(PULSE, 10)))]);
    assert_eq!(
        pair.field(WIDTH).unwrap().value,
        Value::Word { value: 6, bits: 32 }
    );
    assert_eq!(h.finished(q), Some(130));
    let got = |a: AnalysisId| -> String {
        let run = h.run_id(a);
        h.log()
            .filter_map(|e| match e {
                LogEntry::Delivered { to, what, .. } if *to == run && what.0 != 'F' => Some(what.0),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        got(bare),
        "OSC".repeat(6) + "E",
        "no sequence named, no extends"
    );
    assert_eq!(got(levels), "OXSC".repeat(6) + "E");
    assert_eq!(got(q), "I".repeat(6) + "E");
}

#[test]
fn a_checkpoint_needs_a_root_and_decoders_that_save_and_restores_as_new_generations() {
    let full = {
        let (mut h, [p, q]) =
            pulses_host(line(30, 3, 20, vec![]), 45, None, HostOptions::default());
        run_all(&mut h);
        (h.store(p).counts, h.store(q).counts)
    };
    let (mut h, [p, q]) = pulses_host(line(30, 3, 20, vec![]), 45, None, HostOptions::default());
    assert!(matches!(h.checkpoint(q), Err(CheckpointError::NotARoot(_))));
    while h.consumed(p) < 200 {
        h.step().unwrap();
    }
    let cut = h.checkpoint(p).unwrap();
    run_all(&mut h);
    assert_eq!((h.store(p).counts, h.store(q).counts), full);
    let retired = h.restore(&cut).unwrap();
    assert_eq!(retired.len(), 2);
    assert_ne!(h.run_id(p), cut.runs[0], "a restore is a new generation");
    run_all(&mut h);
    assert_eq!(
        (h.store(p).counts, h.store(q).counts),
        full,
        "a restored chain ends where the whole run did"
    );
    h.restore(&cut).unwrap();
    run_all(&mut h);
    assert_eq!(
        (h.store(p).counts, h.store(q).counts),
        full,
        "restored twice"
    );

    struct Plain;
    impl Decoder for Plain {
        fn turn(&mut self, _: &mut Exchange<'_>) -> Pause {
            Pause::Input
        }
    }
    let mut h = Host::default();
    let a = h
        .add(
            name("plain"),
            toy(),
            InputSpec::Wire {
                source: Box::new(Nothing::default()),
                local: None,
            },
            Box::new(|_, _| Box::new(Plain)),
            &[],
            all(),
        )
        .unwrap();
    assert!(matches!(
        h.checkpoint(a),
        Err(CheckpointError::Unsupported(_))
    ));
}

#[test]
fn an_interrupted_read_stays_outstanding_with_its_source_unmoved() {
    let reads = Nothing::default();
    let count = reads.0.clone();
    let mut h = Host::default();
    let a = h
        .add(
            name("toy"),
            toy(),
            InputSpec::Wire {
                source: Box::new(reads),
                local: None,
            },
            Box::new(|_, _| {
                Box::new(script(vec![
                    vec![Act::Request(0, 10)],
                    vec![Act::TakeReply],
                ]))
            }),
            &[],
            all(),
        )
        .unwrap();
    h.step().unwrap();
    let id = h.outstanding(a).unwrap();
    h.interrupt(a).store(true, Relaxed);
    assert!(h.take_io().unwrap().is_none());
    assert_eq!(h.stats().cancelled_reads, 1);
    assert!(
        !h.interrupt(a).load(Relaxed),
        "the host lowers it once acted on"
    );
    assert_eq!(h.outstanding(a), Some(id), "still outstanding");
    assert_eq!(count.load(Relaxed), 0, "the source did not read");
    h.step().unwrap();
    assert_eq!(count.load(Relaxed), 1);
    h.step().unwrap();
    assert_eq!(h.consumed(a), 10);
}

#[test]
fn a_reply_a_turn_leaves_waits_for_the_decoders_next_turn() {
    // It asks, then works on what it holds for a turn while the reply waits, then takes it.
    let turns = vec![vec![Act::Request(0, 10)], vec![], vec![Act::TakeReply]];
    let (mut h, a) = toy_host(turns, HostOptions::default());
    for _ in 0..3 {
        h.step().unwrap();
    }
    assert_eq!(h.consumed(a), 10);
}

/// Returns `Finished` without saying where its input ended.
struct Quits;

impl Decoder for Quits {
    fn turn(&mut self, _: &mut Exchange<'_>) -> Pause {
        Pause::Finished
    }
}

#[test]
fn a_turn_that_would_leave_its_run_waiting_on_nothing_is_refused() {
    let mut h = Host::new(HostOptions::default());
    let input = InputSpec::Wire {
        source: Box::new(Nothing::default()),
        local: None,
    };
    let quits = Box::new(|_: &Bound, _| Box::new(Quits) as Box<dyn Decoder>);
    let a = h.add(name("q"), toy(), input, quits, &[], all()).unwrap();
    assert_eq!(h.step(), Err(Refusal::FinishedWithoutEnd(h.run_id(a))));

    // Waiting for input with the reply it was offered untaken.
    let turns = vec![vec![Act::Request(0, 10)], vec![]];
    let (mut h, a) = toy_host(turns, HostOptions::default());
    h.step().unwrap();
    assert_eq!(h.step(), Err(Refusal::ReplyLeft(h.run_id(a))));
}

#[test]
fn a_turn_handed_back_unrun_leaves_its_run_as_it_was() {
    let turns = vec![vec![Act::Request(0, 10)], vec![Act::TakeReply]];
    let (mut h, a) = toy_host(turns, HostOptions::default());
    // A first turn, taken out and handed back, as a worker stopped before it ran it would.
    let t = h.begin_turn(a).unwrap();
    h.end_turn(t).unwrap();
    assert!(h.runnable(a));
    for _ in 0..3 {
        h.step().unwrap();
    }
    assert_eq!(h.consumed(a), 10);

    // One whose reply is ready, for a decoder that waits for it.
    let mut h = Host::new(HostOptions::default());
    let input = InputSpec::Wire {
        source: Box::new(Nothing::default()),
        local: None,
    };
    let asks = Box::new(|_: &Bound, _| Box::new(AsksOnce(false)) as Box<dyn Decoder>);
    let a = h.add(name("a"), toy(), input, asks, &[], all()).unwrap();
    h.step().unwrap();
    let reply = h.take_io().unwrap().unwrap();
    h.reply(reply).unwrap();
    let t = h.begin_turn(a).unwrap();
    h.end_turn(t).unwrap();
    assert!(h.runnable(a));
    h.step().unwrap();
    assert_eq!(h.consumed(a), 10);
}

/// Asks for one window and waits for it.
struct AsksOnce(bool);

impl Decoder for AsksOnce {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
        if ex.reply().is_none() && !self.0 {
            self.0 = true;
            ex.request(Request::Window { from: 0, upto: 10 });
        }
        Pause::Input
    }
}

#[test]
fn a_turn_runs_once() {
    let turns = vec![
        vec![Act::Emit(open(frame(0), 0)), Act::Emit(close(frame(0), 1))],
        vec![],
    ];
    let (mut h, a) = toy_host(turns, HostOptions::default());
    let mut t = h.begin_turn(a).unwrap();
    t.run();
    t.run();
    assert_eq!(t.emitted(), 2);
    h.end_turn(t).unwrap();
    assert!(h.store(a).items().contains_key(&frame(0)));
}

#[test]
fn reading_earlier_input_again_does_not_move_the_input_taken_back() {
    let turns = vec![
        vec![Act::Request(0, 1000)],
        vec![Act::TakeReply, Act::Request(0, 10)],
        vec![Act::TakeReply, Act::Frontier(1000)],
    ];
    let (mut h, a) = toy_host(turns, HostOptions::default());
    for _ in 0..3 {
        h.step().unwrap();
    }
    assert_eq!(h.consumed(a), 1000);
    assert_eq!(h.start_frontier(a), 1000);
}

#[test]
fn a_run_whose_turn_is_refused_runs_no_more() {
    // A close of an item never opened, with more to do after it.
    let turns = vec![
        vec![Act::Emit(close(frame(0), 1))],
        vec![Act::Request(0, 10)],
    ];
    let (mut h, a) = toy_host(turns, HostOptions::default());
    assert!(h.step().is_err());
    assert!(!h.runnable(a));
    assert_eq!(h.step(), Ok(false));
}

/// A turn refused for what it asks or how it ends leaves none of its output admitted.
#[test]
fn a_turn_refused_after_its_output_leaves_none_of_it() {
    // A second request while the first is out.
    let turns = vec![
        vec![Act::Request(0, 10)],
        vec![
            Act::Emit(open(frame(0), 0)),
            Act::Emit(close(frame(0), 1)),
            Act::Request(10, 20),
        ],
    ];
    let (mut h, a) = toy_host(turns, HostOptions::default());
    h.turn(a).unwrap();
    assert!(matches!(h.turn(a), Err(Refusal::RequestOutstanding { .. })));
    assert!(h.store(a).items().is_empty());
    // Finished with an item still open.
    let turns = vec![vec![Act::Emit(open(frame(0), 0)), Act::Finish(10)]];
    let (mut h, a) = toy_host(turns, HostOptions::default());
    assert_eq!(
        h.turn(a),
        Err(Refusal::LeftOpen {
            run: h.run_id(a),
            open: 1
        })
    );
    assert!(h.store(a).items().is_empty());
}

#[test]
fn a_turn_whose_run_is_replaced_meanwhile_is_refused_whole() {
    let turns = vec![vec![
        Act::Emit(open(frame(0), 0)),
        Act::Emit(close(frame(0), 1)),
    ]];
    let (mut h, a) = toy_host(turns, HostOptions::default());
    let mut t = h.begin_turn(a).unwrap();
    t.run();
    assert_eq!(t.emitted(), 2);
    let old = h.run_id(a);
    h.replace(a, None).unwrap();
    assert_eq!(
        h.end_turn(t),
        Err(Refusal::StaleRun {
            got: old,
            current: h.run_id(a)
        })
    );
    assert_eq!(h.store(a).counts.ops, 0);
    assert_eq!(h.stats().stale, 1);
}

#[test]
fn deliveries_that_arrive_during_a_turn_queue_behind_those_it_left() {
    let full = {
        let (mut h, [_, q]) = pulses_host(line(8, 3, 20, vec![]), 30, None, HostOptions::default());
        run_all(&mut h);
        h.store(q).counts
    };
    let options = options(|o| o.turn_deliveries = 1);
    let (mut h, [p, q]) = pulses_host(line(8, 3, 20, vec![]), 30, None, options);
    let pump = |h: &mut Host| {
        if let Some(r) = h.take_io().unwrap() {
            h.reply(r).unwrap();
        }
        h.turn(p).unwrap();
    };
    while h.store(p).counts.closes < 2 {
        pump(&mut h);
    }
    // The turn takes one delivery of those queued; the upstream finishes while it is out.
    let mut t = h.begin_turn(q).unwrap();
    while h.finished(p).is_none() {
        pump(&mut h);
    }
    t.run();
    h.end_turn(t).unwrap();
    run_all(&mut h);
    assert_eq!(h.store(q).counts, full);
    assert_eq!(h.finished(q), h.finished(p));
}

#[test]
fn the_log_is_off_by_default_and_bounded_when_on() {
    let quiet = {
        let (mut h, _) = pulses_host(line(40, 3, 20, vec![]), 30, None, HostOptions::default());
        run_all(&mut h);
        assert_eq!(h.log().count(), 0);
        h.stats().admitted
    };
    let options = options(|o| o.log = Some(16));
    let (mut h, _) = pulses_host(line(40, 3, 20, vec![]), 30, None, options);
    run_all(&mut h);
    assert_eq!(h.stats().admitted, quiet);
    assert_eq!(h.log().count(), 16);
    assert!(h.stats().log_dropped > 0);
}

#[test]
fn kept_checkpoints_spread_within_their_budget_and_a_seek_replays_from_the_nearest() {
    let run = || {
        let (mut h, [p, q]) =
            pulses_host(line(60, 3, 20, vec![]), 15, None, HostOptions::default());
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
    let meets = |i: &escapement_tickwave_decode::Item| {
        i.start < window.end && i.end.is_none_or(|e| e > window.start)
    };
    h.set_keep(q, vec![window]);
    let Seek::Restored(before) = h.seek(p, window.start).unwrap() else {
        panic!("a checkpoint before {at} is held");
    };
    assert!(before < at);
    run_all(&mut h);
    let got: Vec<_> = (h.store(q).items().iter())
        .filter(|(_, i)| meets(i))
        .map(|(id, i)| (*id, i.end))
        .collect();
    let want: Vec<_> = (forward.iter())
        .filter(|(_, i)| meets(i))
        .map(|(id, i)| (*id, i.end))
        .collect();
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
    let (mut other, _) = toy_host(vec![], HostOptions::default());
    assert!(matches!(
        other.restore(&cut),
        Err(CheckpointError::Incompatible)
    ));
}

#[test]
fn kept_checkpoints_can_be_spaced_by_the_observations_taken() {
    let kept = |keeping: Keeping| {
        let (mut h, [p, _]) =
            pulses_host(line(60, 3, 20, vec![]), 15, None, HostOptions::default());
        h.keep_checkpoints(p, keeping).unwrap();
        run_all(&mut h);
        (h.kept(p).unwrap().count as u64, h.observed(p))
    };
    let (by_ticks, observed) = kept(Keeping::new(Tick::MAX, usize::MAX));
    assert_eq!(by_ticks, 1, "only the first, ticks alone never due again");
    assert!(observed >= 100, "{observed}");
    let (by_events, _) = kept(Keeping::new(Tick::MAX, usize::MAX).with_events(10));
    assert!(
        by_events + 2 >= observed / 10 && by_events <= observed / 10 + 1,
        "{by_events} for {observed} observations"
    );
}

#[test]
fn checkpoints_spaced_by_observations_are_evicted_by_observations() {
    // Sparse pulses, then ten times the edges in under half the ticks: checkpoints spaced by
    // observations crowd together in ticks where the edges do.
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
        let (mut h, [p, _]) = pulses_host(line, 15, None, HostOptions::default());
        h.keep_checkpoints(p, keeping).unwrap();
        run_all(&mut h);
        (h.kept(p).unwrap(), h.observed(p))
    };
    let keeping = |budget| Keeping::new(Tick::MAX, budget).with_events(20);
    let (all, observed) = host(keeping(usize::MAX));
    assert!(all.count > 40, "{all:?}");

    // Room for about ten, as checkpoints differ in size: no gap holds twice the observations of
    // an even spread.
    let one = all.bytes / all.count;
    let budget = one * 10 + one / 2;
    let (few, _) = host(keeping(budget));
    assert!(
        (9..=11).contains(&few.count) && few.bytes <= budget,
        "{few:?}"
    );
    assert_eq!((few.first, few.latest), (all.first, all.latest));
    let even = observed / (few.count as u64 - 1);
    assert!(few.widest_observed < 2 * even, "{few:?} against {even}");
}

/// A pass that keeps nothing still says what it decoded: tallied, each item comes once as it
/// closes, as a pass keeping everything holds it. Window chains and checkpoints record nothing,
/// and a run that replaces the forward one records from its own start.
#[test]
fn a_tallied_pass_hands_over_each_item_once_as_it_closes() {
    let input = || line(80, 3, 20, vec![]);
    let (mut all, [ap, aq]) = pulses_host(input(), 15, None, HostOptions::default());
    run_all(&mut all);
    let want = |a| -> Vec<_> {
        (all.store(a).items().values())
            .map(|i| (i.id, i.start, i.end, i.status))
            .collect()
    };
    let (want_p, want_q) = (want(ap), want(aq));
    let (mut h, [p, q]) = pulses_host(input(), 15, None, HostOptions::default());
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
    let (mut off, [o, _]) = pulses_host(input(), 15, None, HostOptions::default());
    run_all(&mut off);
    assert!(off.closed(o).is_empty(), "nothing where it does not tally");
}

/// A window chain decodes its window whole and stops short of the recording's end, its stores
/// readable until it is retired.
#[test]
fn a_window_chain_decodes_its_window_whole_and_stops_short_of_the_end() {
    let (mut h, [p, q]) = pulses_host(line(80, 3, 20, vec![]), 15, None, HostOptions::default());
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
    assert!(!wp.runnable() && !wq.runnable());
    let meets = |i: &escapement_tickwave_decode::Item| {
        i.start < window.end && i.end.is_none_or(|e| e > window.start)
    };
    let ids = |items: &std::collections::BTreeMap<Id, escapement_tickwave_decode::Item>| {
        (items.iter())
            .filter(|(_, i)| meets(i))
            .map(|(id, i)| (*id, i.end))
            .collect::<Vec<_>>()
    };
    let want = ids(h.store(q).items());
    assert!(!want.is_empty());
    assert_eq!(
        ids(wq.store().items()),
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
    let (mut h, [p, q]) = pulses_host(
        line(3, 2000, 3000, vec![]),
        15,
        None,
        HostOptions::default(),
    );
    h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
    run_all(&mut h);
    let window = Span {
        start: 100,
        end: 200,
    };
    let id = h.derive(p, window).unwrap().window;
    run_all(&mut h);
    let (wp, wq) = (win(&h, id, p), win(&h, id, q));
    assert!(!wp.runnable() && !wq.runnable());
    assert!(wp.start_frontier() >= window.end && wq.start_frontier() >= window.end);
    assert!(
        (5010..9010).contains(&wp.consumed()),
        "past the pair's close at 5010, short of the end at 9010: {}",
        wp.consumed()
    );
    let meets = |i: &&escapement_tickwave_decode::Item| {
        i.start < window.end && i.end.is_none_or(|e| e > window.start)
    };
    for (a, w) in [(p, wp), (q, wq)] {
        let ids = |items: &std::collections::BTreeMap<Id, escapement_tickwave_decode::Item>| {
            items
                .values()
                .filter(meets)
                .map(|i| (i.id, i.end))
                .collect::<Vec<_>>()
        };
        let want = ids(h.store(a).items());
        assert!(!want.is_empty());
        assert_eq!(ids(w.store().items()), want, "the window's items, complete");
    }
}

#[test]
fn a_window_chain_beside_the_forward_pass_re_derives_its_span_and_leaves_the_pass_unchanged() {
    let keeping = Keeping::new(50, usize::MAX);
    let alone = {
        let (mut h, [p, q]) =
            pulses_host(line(80, 3, 20, vec![]), 15, None, HostOptions::default());
        h.keep_checkpoints(p, keeping).unwrap();
        run_all(&mut h);
        (
            h.store(p).counts,
            h.store(q).counts,
            h.store(q).items().clone(),
            h.kept(p).unwrap(),
        )
    };
    let (mut h, [p, q]) = pulses_host(line(80, 3, 20, vec![]), 15, None, HostOptions::default());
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
    assert!(win(&h, id, p).runnable(), "the window chain runs first");
    h.run_until(|h| win(h, id, p).consumed() >= window.end && win(h, id, p).quiet_below())
        .unwrap();
    assert!(
        h.finished(p).is_none(),
        "the forward pass waits behind the window"
    );
    let meets = |i: &escapement_tickwave_decode::Item| {
        i.start < window.end && i.end.is_none_or(|e| e > window.start)
    };
    let span =
        |items: &std::collections::BTreeMap<Id, escapement_tickwave_decode::Item>| -> Vec<_> {
            (items.iter())
                .filter(|(_, i)| meets(i))
                .map(|(id, i)| (*id, i.end))
                .collect()
        };
    let want = span(&alone.2);
    assert!(!want.is_empty());
    assert_eq!(
        span(win(&h, id, q).store().items()),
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
    let (mut all, [ap, aq]) =
        pulses_host(line(80, 3, 20, vec![]), 15, None, HostOptions::default());
    run_all(&mut all);
    // A checkpoint every tick, so that the nearest one falls inside a pulse, open from its rise to
    // its fall.
    let (mut h, [p, q]) = pulses_host(line(80, 3, 20, vec![]), 15, None, HostOptions::default());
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
        let meets = |i: &escapement_tickwave_decode::Item| {
            i.start < window.end && i.end.is_none_or(|e| e > window.start)
        };
        let span =
            |items: &std::collections::BTreeMap<Id, escapement_tickwave_decode::Item>| -> Vec<_> {
                (items.iter())
                    .filter(|(_, i)| meets(i))
                    .map(|(id, i)| (*id, i.end, i.fields.len()))
                    .collect()
            };
        let w = h.derive(p, window).unwrap().window;
        h.run_until(|h| h.window_run(w, q).unwrap().settled() >= window.end)
            .unwrap();
        for (a, x) in [(ap, p), (aq, q)] {
            let want = span(all.store(a).items());
            let got = span(h.window_run(w, x).unwrap().store().items());
            assert_eq!(got, want, "the window at {start}");
        }
        if start == 711 {
            let pulses = span(all.store(ap).items());
            assert!(
                pulses.iter().any(|(id, ..)| id.anchor < start),
                "a pulse open at {start}"
            );
        }
        h.retire(w);
    }
}

#[test]
fn an_item_ending_past_a_checkpoints_input_is_kept_by_a_window_restored_from_it() {
    // Pulses fall at 13 past every 20 and end 5 later: the one falling at 73, read up to 75,
    // ends at 78, past the input the checkpoint at 75 had taken.
    let host = || pulses_host_tail(line(80, 3, 20, vec![]), 15, None, HostOptions::default(), 5);
    let (mut all, [ap, aq]) = host();
    run_all(&mut all);
    let (mut h, [p, q]) = host();
    h.set_keep(p, vec![]);
    h.set_keep(q, vec![]);
    h.keep_checkpoints(p, Keeping::new(1, usize::MAX)).unwrap();
    run_all(&mut h);
    let span = |items: &std::collections::BTreeMap<Id, escapement_tickwave_decode::Item>,
                w: Span|
     -> Vec<_> {
        (items.iter())
            .filter(|(_, i)| i.start < w.end && i.end.is_none_or(|e| e > w.start))
            .map(|(id, i)| (*id, i.end, i.fields.len()))
            .collect()
    };
    for start in 60..100 {
        let window = Span {
            start,
            end: start + 40,
        };
        let w = h.derive(p, window).unwrap();
        if start == 76 {
            assert_eq!(w.restored, Some(75));
        }
        let w = w.window;
        h.run_until(|h| win(h, w, q).settled() >= window.end)
            .unwrap();
        for (f, x) in [(ap, p), (aq, q)] {
            let want = span(all.store(f).items(), window);
            assert_eq!(
                span(win(&h, w, x).store().items(), window),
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

#[test]
fn a_read_past_the_hosts_bound_ends_early_and_the_output_is_the_same() {
    let gaps = vec![Span {
        start: 300,
        end: 420,
    }];
    let decoded = |options: HostOptions| {
        let (mut h, [p, q]) = pulses_host(line(80, 3, 20, gaps.clone()), 1 << 20, None, options);
        run_all(&mut h);
        (
            h.store(p).counts,
            h.store(q).counts,
            h.lost(p).to_vec(),
            h.lost(q).to_vec(),
        )
    };
    let want = decoded(HostOptions::default());
    for ticks in [1, 2, 3, 50] {
        assert_eq!(
            decoded(options(|o| o.window_ticks = ticks)),
            want,
            "reads of {ticks} ticks"
        );
    }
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

/// A line that notes each read's `from..upto`, and answers one longer than `.2` ticks with an
/// error and an interruption by turns.
struct Noted(Line, Arc<Mutex<Vec<(Tick, Tick)>>>, Tick);

impl Source for Noted {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<Option<Window>, SourceError> {
        let mut reads = self.1.lock().unwrap();
        reads.push((from, upto));
        if upto.saturating_sub(from) <= self.2 {
            return self.0.window(from, upto, most, cancel);
        }
        match reads.len() % 2 {
            0 => {
                cancel.store(true, Relaxed);
                Ok(None)
            }
            _ => Err(SourceError::new(std::io::Error::other("cut off"))),
        }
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
}

#[test]
fn filled_windows_take_fewer_reads_and_decode_the_same() {
    let decoded = |step: Tick, fill: usize, longest: Tick| {
        let reads = Arc::default();
        let source = Noted(quiet_line(), Arc::clone(&reads), longest);
        let o = options(|o| o.window_fill = fill);
        let (mut h, [p, q]) = pulses_host(source, step, None, o);
        run_all(&mut h);
        let items = |a| format!("{:?}", h.store(a).items());
        assert_eq!(h.store(p).items().len(), 20);
        let n = reads.lock().unwrap().len();
        (
            (items(p), items(q), h.lost(p).to_vec(), h.lost(q).to_vec()),
            n,
        )
    };
    let (want, asked) = decoded(15, 0, Tick::MAX);
    assert!(asked > 500_000 / 15);
    for step in [15, 1000] {
        for fill in [1, 3, 256] {
            let (got, reads) = decoded(step, fill, Tick::MAX);
            assert_eq!(got, want, "windows of {step} filled to {fill}");
            assert!(
                reads <= 90,
                "{reads} reads, windows of {step} filled to {fill}"
            );
        }
        // Where a read on fails or is interrupted, the window stands as its decoder asked for it.
        let (got, _) = decoded(step, 256, step);
        assert_eq!(got, want, "windows of {step}, no read on answered");
    }
}

#[test]
fn a_filled_window_is_what_one_read_of_its_stretch_gives() {
    let reply = |longest: Tick, o: HostOptions| {
        let source = Noted(quiet_line(), Arc::default(), longest);
        let (mut h, [p, _]) = pulses_host(source, 15, None, o);
        h.turn(p).unwrap();
        let w = h.take_io().unwrap().unwrap().window;
        assert!(!h.interrupt(p).load(Relaxed), "lowered once acted on");
        w
    };
    let whole = |upto: Tick| {
        let read = quiet_line().window(0, upto, usize::MAX, &false.into());
        read.unwrap().unwrap().events
    };
    let w = reply(Tick::MAX, options(|o| o.window_fill = 30));
    assert!(
        w.upto > 100_000,
        "past the first burst and the silence: {}",
        w.upto
    );
    assert_eq!(w.events, whole(w.upto));
    // Interrupted as it reads on, it is as its decoder asked for it.
    let w = reply(15, options(|o| o.window_fill = 30));
    assert_eq!((w.upto, w.events), (15, whole(15)));
    // It holds no more than one read may.
    let bounded = |o: &mut HostOptions| (o.window_fill, o.window_ticks) = (30, 2);
    assert_eq!(reply(Tick::MAX, options(bounded)).events, whole(30));
}

#[test]
fn a_window_chain_fills_its_windows_no_further_than_its_own_end() {
    let reads = Arc::default();
    let source = Noted(quiet_line(), Arc::clone(&reads), Tick::MAX);
    let (mut h, [p, _]) = pulses_host(source, 15, None, HostOptions::filling());
    run_all(&mut h);
    reads.lock().unwrap().clear();
    h.derive(
        p,
        Span {
            start: 100,
            end: 100_000,
        },
    )
    .unwrap();
    run_all(&mut h);
    let reads = reads.lock().unwrap();
    assert!(
        reads.len() < 20,
        "it reads on through the silence: {reads:?}"
    );
    let furthest = reads.iter().map(|r| r.1).max();
    assert!(furthest <= Some(100_000 + 2 * 15), "{reads:?}");
}

#[test]
fn two_live_window_chains_each_read_their_own_window() {
    let (mut all, [ap, aq]) =
        pulses_host(line(80, 3, 20, vec![]), 15, None, HostOptions::default());
    run_all(&mut all);
    let (mut h, [p, q]) = pulses_host(line(80, 3, 20, vec![]), 15, None, HostOptions::default());
    h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
    run_all(&mut h);
    let windows = [(300, 360), (900, 960)].map(|(start, end)| Span { start, end });
    let span = |items: &std::collections::BTreeMap<Id, escapement_tickwave_decode::Item>,
                w: Span|
     -> Vec<_> {
        (items.iter())
            .filter(|(_, i)| i.start < w.end && i.end.is_none_or(|e| e > w.start))
            .map(|(id, i)| (*id, i.end, i.fields.len()))
            .collect()
    };
    let [a, b] = windows.map(|w| h.derive(p, w).unwrap().window);
    h.run_until(|h| {
        win(h, a, q).settled() >= windows[0].end && win(h, b, q).settled() >= windows[1].end
    })
    .unwrap();
    for (w, window) in [(a, windows[0]), (b, windows[1])] {
        for (f, x) in [(ap, p), (aq, q)] {
            let want = span(all.store(f).items(), window);
            assert!(!want.is_empty());
            assert_eq!(span(win(&h, w, x).store().items(), window), want);
        }
    }
    h.retire(a);
    assert!(
        h.window_run(a, q).is_none(),
        "the retired chain reads nothing"
    );
    assert_eq!(
        span(win(&h, b, q).store().items(), windows[1]),
        span(all.store(aq).items(), windows[1]),
        "the other chain is untouched"
    );
    // A third chain while the second is live: neither handle reads the other's runs.
    let c = h.derive(p, windows[0]).unwrap().window;
    h.run_until(|h| win(h, c, q).settled() >= windows[0].end)
        .unwrap();
    assert!(h.window_run(a, q).is_none());
    assert_ne!(win(&h, b, q).id(), win(&h, c, q).id());
    assert_eq!(
        span(win(&h, c, q).store().items(), windows[0]),
        span(all.store(aq).items(), windows[0])
    );
}

#[test]
fn retired_window_chains_leave_nothing_behind() {
    let (mut h, [p, q]) = pulses_host(line(80, 3, 20, vec![]), 15, None, HostOptions::default());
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
fn the_forward_pass_takes_a_turn_after_a_run_of_window_turns() {
    let alone = {
        let (mut h, [p, q]) =
            pulses_host(line(80, 3, 20, vec![]), 15, None, HostOptions::default());
        run_all(&mut h);
        (h.store(p).counts, h.store(q).counts)
    };
    let run = |window_turns| {
        let opts = options(|o| o.window_turns = window_turns);
        let (mut h, [p, q]) = pulses_host(line(80, 3, 20, vec![]), 15, None, opts);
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
    let (mut all, [_, aq]) = pulses_host(line(80, 3, 20, vec![]), 15, None, HostOptions::default());
    run_all(&mut all);
    let (mut h, [p, q]) = pulses_host(line(80, 3, 20, vec![]), 15, None, HostOptions::default());
    h.keep_checkpoints(p, Keeping::new(50, usize::MAX)).unwrap();
    while h.consumed(p) < 300 {
        h.step().unwrap();
    }
    let window = Span {
        start: 1000,
        end: 1100,
    };
    let span =
        |items: &std::collections::BTreeMap<Id, escapement_tickwave_decode::Item>| -> Vec<_> {
            (items.iter())
                .filter(|(_, i)| i.start < window.end && i.end.is_none_or(|e| e > window.start))
                .map(|(id, i)| (*id, i.end, i.fields.len()))
                .collect()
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
        span(win(&h, w, q).store().items()),
        span(all.store(aq).items()),
        "exact once the pass is past"
    );
}

#[test]
fn a_kind_declares_between_one_and_eight_lanes() {
    let add = |lanes| {
        let mut schema = toy_schema();
        schema.kinds[0] = schema.kinds[0].clone().with_lanes(lanes);
        let mut h = Host::default();
        h.add(
            name("toy"),
            definition("toy", schema),
            InputSpec::Wire {
                source: Box::new(Nothing::default()),
                local: None,
            },
            Box::new(|_, _| Box::new(Swallow)),
            &[],
            all(),
        )
        .map(|_| ())
    };
    assert!(add(1).is_ok() && add(escapement_tickwave_decode::MAX_LANES).is_ok());
    for lanes in [0, escapement_tickwave_decode::MAX_LANES + 1] {
        assert!(
            matches!(
                add(lanes),
                Err(BindError::Schema(SchemaError::Lanes { .. }))
            ),
            "{lanes} lanes"
        );
    }
}

#[test]
fn window_size_does_not_change_the_output() {
    let gaps = vec![
        Span {
            start: 101,
            end: 130,
        },
        Span {
            start: 300,
            end: 301,
        },
    ];
    let digest = |step| {
        let (mut h, [p, q]) = pulses_host(
            line(30, 3, 20, gaps.clone()),
            step,
            None,
            HostOptions::default(),
        );
        run_all(&mut h);
        (h.store(p).counts, h.store(q).counts, h.lost(p).to_vec())
    };
    let want = digest(1000);
    for step in [1, 7, 20, 64] {
        assert_eq!(digest(step), want, "windows of {step}");
    }
}

#[test]
fn a_decoder_that_leaves_its_deliveries_waits_for_new_input_instead_of_spinning() {
    struct Idle(Arc<std::sync::atomic::AtomicUsize>);
    impl Decoder for Idle {
        fn turn(&mut self, _: &mut Exchange<'_>) -> Pause {
            self.0.fetch_add(1, Relaxed);
            Pause::Input
        }
    }
    let (mut h, [p, _]) = pulses_host(line(6, 3, 20, vec![]), 35, None, HostOptions::default());
    let turns = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = turns.clone();
    h.add(
        name("idle"),
        stacked(
            "idle",
            toy_schema(),
            UpstreamDecl::new("in", Mode::Completed).with_kinds(["pulse"]),
        ),
        InputSpec::Upstream(p),
        Box::new(move |_, _| Box::new(Idle(count.clone()))),
        &[],
        all(),
    )
    .unwrap();
    let mut steps = 0;
    while h.step().unwrap() {
        steps += 1;
        assert!(
            steps < 1000,
            "the host keeps running a decoder that took nothing"
        );
    }
    assert_eq!(h.finished(p), Some(130));
    let upstream = h.store(p).counts;
    assert!(
        turns.load(Relaxed) as u64 <= upstream.closes + 8,
        "one turn per arrival, not per step: {} turns",
        turns.load(Relaxed)
    );
}

#[test]
fn names_and_phrases_have_bounds_of_their_own() {
    let add = |schema: Schema| {
        let mut def = (*toy()).clone();
        def.schema = schema;
        Host::default()
            .add(
                name("toy"),
                Arc::new(def),
                InputSpec::Wire {
                    source: Box::new(Nothing::default()),
                    local: None,
                },
                Box::new(|_, _| Box::new(script(vec![]))),
                &[],
                all(),
            )
            .err()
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

/// A source with nothing on it and `.0` its ports, true where one has a channel, its ticks `.1`
/// long where it says.
struct Ports(Vec<bool>, Option<TickLength>);

impl Source for Ports {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        _: usize,
        _: &std::sync::atomic::AtomicBool,
    ) -> Result<Option<Window>, SourceError> {
        Ok(Some(Window::new(from, upto)))
    }

    fn binding(&self) -> escapement_tickwave_decode::Binding {
        escapement_tickwave_decode::Binding::new([])
    }

    fn ports(&self) -> Vec<bool> {
        self.0.clone()
    }

    fn tick(&self) -> Option<TickLength> {
        self.1
    }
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

/// The bound a decoder of `def` is made with, given `settings` on a source of `ports`.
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
    let seen = Arc::new(Mutex::new(None));
    let s = seen.clone();
    Host::default().add(
        name("set"),
        def,
        InputSpec::Wire {
            source: Box::new(Ports(ports, tick)),
            local: None,
        },
        Box::new(move |b, _| {
            *s.lock().unwrap() = Some(b.clone());
            Box::new(Swallow)
        }),
        settings,
        all(),
    )?;
    Ok(seen.lock().unwrap().take().expect("the decoder was made"))
}

#[test]
fn a_decoder_is_made_with_the_settings_given_by_name_and_the_rest_at_their_defaults() {
    let (cycles, edge, assume) = (SettingId(0), SettingId(1), SettingId(2));
    let given = [
        ("edge", Setting::Name(name("fall"))),
        ("cycles", Setting::Int(3)),
    ];
    let b = bound(configured(three()), vec![true, true], &given).unwrap();
    assert_eq!(
        (b.int(cycles), b.choice(edge), b.flag(assume)),
        (Some(3), Some(1), Some(true))
    );
    assert_eq!(
        (b.flag(cycles), b.int(edge), b.int(SettingId(4))),
        (None, None, None)
    );
    let lengths = SettingId(3);
    assert_eq!(b.list(lengths), Some(&[][..]));
    assert_eq!(b.list(cycles), None);
    let b = bound(
        configured(three()),
        vec![true, true],
        &[("lengths", Setting::List(vec![4, 6]))],
    )
    .unwrap();
    assert_eq!(b.list(lengths), Some(&[4, 6][..]));
    assert!(b.port(0) && b.port(1) && !b.port(2));
    let b = bound(configured(three()), vec![true, true], &[]).unwrap();
    assert_eq!((b.int(cycles), b.choice(edge)), (Some(1), Some(0)));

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
    assert_eq!((b.time(pause), b.time(gap)), (Some(20_000_000), Some(0)));
    assert_eq!(b.tick(), Some(NS));
    assert_eq!(b.int(pause), None, "a time reads only as one");
    let given = [
        ("pause", Setting::Name(name("5 us"))),
        ("gap", Setting::Time(Time::ns(50))),
    ];
    let b = at(&given, Some(MHZ_150)).unwrap();
    assert_eq!((b.time(pause), b.time(gap)), (Some(750), Some(8)));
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
    assert_eq!(at(&[]).unwrap().decimal(share), Some(200), "2 by default");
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
            Some(units),
            "{given:?}"
        );
    }
    assert_eq!(
        at(&[]).unwrap().int(share),
        None,
        "a decimal reads only as one"
    );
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

#[test]
fn a_stacked_analysis_binds_times_in_its_chains_ticks_and_so_does_a_rebinding() {
    let mut h = Host::default();
    let swallow = || -> escapement_tickwave_decode::Factory { Box::new(|_, _| Box::new(Swallow)) };
    let source = InputSpec::Wire {
        source: Box::new(Ports(vec![true, true], Some(MHZ_150))),
        local: None,
    };
    let root = h
        .add(
            name("root"),
            configured(vec![]),
            source,
            swallow(),
            &[],
            all(),
        )
        .unwrap();
    let seen = Arc::new(Mutex::new(None));
    let s = seen.clone();
    let input = || UpstreamDecl::new("in", Mode::Completed);
    let mid = stacked("mid", pulses_schema(), input());
    let mid = h
        .add(
            name("mid"),
            mid,
            InputSpec::Upstream(root),
            swallow(),
            &[],
            all(),
        )
        .unwrap();
    let def = Definition::new("top", 1, pulses_schema())
        .with_inputs([input()])
        .with_settings(timed());
    let factory: escapement_tickwave_decode::Factory = Box::new(move |b, _| {
        *s.lock().unwrap() = Some(b.clone());
        Box::new(Swallow)
    });
    let given = [("gap", Setting::Time(Time::ns(50)))];
    let top = h.add(
        name("top"),
        Arc::new(def),
        InputSpec::Upstream(mid),
        factory,
        &given,
        all(),
    );
    let top = top.unwrap();
    let b = seen.lock().unwrap().take().expect("the decoder was made");
    assert_eq!(
        (b.time(SettingId(0)), b.time(SettingId(1))),
        (Some(3_000_000), Some(8))
    );
    assert_eq!(b.tick(), Some(MHZ_150));
    h.rebind(top, &[("gap", Setting::Name(name("40 ns")))])
        .unwrap();
    run_all(&mut h);
    let b = seen
        .lock()
        .unwrap()
        .take()
        .expect("the decoder was made again");
    assert_eq!(b.time(SettingId(1)), Some(6));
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
    let up = |port| InputDecl::Upstream(UpstreamDecl::new(port, Mode::Completed));
    assert_eq!(inputs(vec![]), schema(SchemaError::NoInputs));
    assert_eq!(
        inputs(vec![InputDecl::Wire, InputDecl::Wire]),
        schema(SchemaError::WireTwice)
    );
    assert_eq!(
        inputs(vec![InputDecl::Wire, up("in"), up("other")]),
        schema(SchemaError::AnyTwice)
    );
    let from = |port, f: &'static str| {
        InputDecl::Upstream(UpstreamDecl::new(port, Mode::Completed).from([f]))
    };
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
    let about = UpstreamDecl::new("in", Mode::Completed).about("x".repeat(MAX_PHRASE + 1));
    assert_eq!(
        inputs(vec![InputDecl::Wire, about.into()]),
        schema(SchemaError::BadPhrase)
    );
}

#[test]
fn an_upstream_binds_to_the_input_naming_its_definition_and_the_decoder_is_told_which() {
    let (mut h, [p, _]) = pulses_host(line(1, 2, 10, vec![]), 100, None, HostOptions::default());
    let picked = Arc::new(Mutex::new(vec![]));
    let mut add = |n: &'static str, inputs: Vec<InputDecl>| {
        let def = Definition::new("pairs", 1, pairs_schema()).with_inputs(inputs);
        let got = picked.clone();
        let factory: escapement_tickwave_decode::Factory = Box::new(move |b: &Bound, _| {
            got.lock().unwrap().push(b.input());
            Box::new(Swallow)
        });
        h.add(
            name(n),
            Arc::new(def),
            InputSpec::Upstream(p),
            factory,
            &[],
            all(),
        )
    };
    let named = |port: &'static str, from: &'static str| {
        InputDecl::Upstream(
            UpstreamDecl::new(port, Mode::Completed)
                .from([from])
                .with_kinds(["pulse"]),
        )
    };
    let any =
        || InputDecl::Upstream(UpstreamDecl::new("any", Mode::Completed).with_kinds(["pulse"]));
    // The input naming "pulses" wins over one taking any, wherever each sits.
    add(
        "a",
        vec![
            InputDecl::Wire,
            any(),
            named("other", "jtag"),
            named("in", "pulses"),
        ],
    )
    .unwrap();
    // With none naming it, the first taking any.
    add("b", vec![named("other", "jtag"), any()]).unwrap();
    assert_eq!(*picked.lock().unwrap(), vec![InputId(3), InputId(1)]);
    assert_eq!(
        add("c", vec![InputDecl::Wire, named("other", "jtag")]).unwrap_err(),
        BindError::NotAnInput {
            upstream: name("pulses"),
            definition: name("pulses")
        }
    );
    // A wire binding of a decoder that only stacks.
    let stacked_only = Definition::new("pairs", 1, pairs_schema()).with_inputs([any()]);
    let wire = h.add(
        name("d"),
        Arc::new(stacked_only),
        InputSpec::Wire {
            source: Box::new(Nothing::default()),
            local: None,
        },
        Box::new(|_, _| Box::new(Swallow)),
        &[],
        all(),
    );
    assert_eq!(wire.unwrap_err(), BindError::NoWireInput);
}

/// A stacked binding refused for its settings leaves the host as it was, and the host runs on.
#[test]
fn a_refused_stacked_binding_leaves_its_upstream_as_it_was() {
    let (mut h, [p, q]) = pulses_host(line(1, 2, 10, vec![]), 100, None, HostOptions::default());
    let def = Definition::new("set", 1, pulses_schema()).with_inputs([UpstreamDecl::new(
        "in",
        Mode::Completed,
    )
    .with_kinds(["pulse"])]);
    let refused = h.add(
        name("stacked"),
        Arc::new(def),
        InputSpec::Upstream(p),
        Box::new(|_, _| Box::new(Swallow)),
        &[("none", Setting::Flag(true))],
        all(),
    );
    assert_eq!(
        refused.unwrap_err(),
        BindError::UnknownSetting(name("none"))
    );
    h.run_until(|_| false).unwrap();
    assert!(h.finished(p).is_some() && h.finished(q).is_some());
}

#[test]
fn a_setting_for_some_inputs_is_refused_on_the_others() {
    let (mut h, [p, _]) = pulses_host(line(1, 2, 10, vec![]), 100, None, HostOptions::default());
    let def = Arc::new(
        Definition::new("set", 1, pulses_schema())
            .with_inputs([
                InputDecl::Wire,
                UpstreamDecl::new("in", Mode::Completed)
                    .with_kinds(["pulse"])
                    .into(),
            ])
            .with_settings(vec![
                SettingDecl::flag("edge", false).for_inputs([InputId(0)]),
            ]),
    );
    let mut add = |n: &'static str, settings: &[(&str, Setting)]| {
        h.add(
            name(n),
            def.clone(),
            InputSpec::Upstream(p),
            Box::new(|_, _| Box::new(Swallow)),
            settings,
            all(),
        )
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
        Some(true)
    );
}

#[test]
fn a_checkpoint_restores_only_where_the_settings_are_the_same() {
    let host = |cycles: i64| {
        let def = Arc::new(
            Definition::new("pulses", 1, pulses_schema())
                .with_ports(["line"])
                .with_settings(vec![SettingDecl::int("cycles", 1..=4, 1)]),
        );
        let mut h = Host::default();
        let p = h
            .add(
                name("pulses"),
                def,
                InputSpec::Wire {
                    source: Box::new(line(20, 3, 20, vec![])),
                    local: None,
                },
                Box::new(|_, local| Box::new(Pulses::new(local, 15))),
                &[("cycles", Setting::Int(cycles))],
                all(),
            )
            .unwrap();
        (h, p)
    };
    let (mut h, p) = host(2);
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
    let add = |schema: Schema| {
        Host::default().add(
            name("a"),
            Arc::new(Definition::new("a", 1, schema).with_ports(["line"])),
            InputSpec::Wire {
                source: Box::new(Nothing::default()),
                local: None,
            },
            Box::new(|_, _| Box::new(Swallow)),
            &[],
            all(),
        )
    };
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
    let add = |schema: Schema| {
        Host::default().add(
            name("a"),
            Arc::new(Definition::new("a", 1, schema).with_ports(["line"])),
            InputSpec::Wire {
                source: Box::new(Nothing::default()),
                local: None,
            },
            Box::new(|_, _| Box::new(Swallow)),
            &[],
            all(),
        )
    };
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
    let add = |schema: Schema| {
        Host::default().add(
            name("a"),
            Arc::new(Definition::new("a", 1, schema).with_ports(["line"])),
            InputSpec::Wire {
                source: Box::new(Nothing::default()),
                local: None,
            },
            Box::new(|_, _| Box::new(Swallow)),
            &[],
            all(),
        )
    };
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

/// Pulses on `line`, and pairs stacked on them (`pairs_on`).
fn offset_host(line: Line) -> (Host, [AnalysisId; 2]) {
    let (mut h, p) = pulses_alone(line);
    let q = pairs_on(&mut h, p);
    (h, [p, q])
}

/// Pairs stacked on `p`, their widths grown by their `add` setting.
fn pairs_on(h: &mut Host, p: AnalysisId) -> AnalysisId {
    let def = Arc::new(
        Definition::new("pairs", 1, pairs_schema())
            .with_inputs([UpstreamDecl::new("in", Mode::Completed).with_kinds(["pulse"])])
            .with_settings(vec![SettingDecl::int("add", 0..=100, 0)]),
    );
    h.add(
        name("pairs"),
        def,
        InputSpec::Upstream(p),
        Box::new(|b, _| {
            let add = b.int(SettingId(0)).and_then(|a| u64::try_from(a).ok());
            Box::new(Pairs {
                add: add.unwrap_or(0),
                ..Pairs::default()
            })
        }),
        &[],
        all(),
    )
    .unwrap()
}

fn pulses_alone(line: Line) -> (Host, AnalysisId) {
    let mut h = Host::default();
    let p = h
        .add(
            name("pulses"),
            definition("pulses", pulses_schema()),
            InputSpec::Wire {
                source: Box::new(line),
                local: None,
            },
            Box::new(|_, local| Box::new(Pulses::new(local, 15))),
            &[],
            all(),
        )
        .unwrap();
    (h, p)
}

/// A stacked run takes its upstream's output as it comes, so only a wire analysis's chain is
/// sought or replaced; with no checkpoint, it starts again where its forward run did.
#[test]
fn only_a_wire_analysis_is_sought_or_replaced() {
    let (mut h, [p, q]) = offset_host(line(40, 3, 20, vec![]));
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
    let pulses = Box::new(|_: &Bound, local| Box::new(Pulses::new(local, 15)) as Box<dyn Decoder>);
    let p = h
        .add(
            name("pulses"),
            definition("pulses", pulses_schema()),
            input,
            pulses,
            &[],
            all(),
        )
        .unwrap();
    run_all(&mut h);
    assert_eq!(h.seek(p, 0), Ok(Seek::FromStart));
    assert_eq!(h.consumed(p), 500);
}

#[test]
fn a_turn_takes_a_delivery_whatever_its_budget_says() {
    let mut h = Host::new(options(|o| o.turn_deliveries = 0));
    let input = InputSpec::Wire {
        source: Box::new(line(40, 3, 20, vec![])),
        local: None,
    };
    let pulses = Box::new(|_: &Bound, local| Box::new(Pulses::new(local, 15)) as Box<dyn Decoder>);
    let p = h
        .add(
            name("pulses"),
            definition("pulses", pulses_schema()),
            input,
            pulses,
            &[],
            all(),
        )
        .unwrap();
    let q = pairs_on(&mut h, p);
    for _ in 0..100_000 {
        if !h.step().unwrap() {
            break;
        }
    }
    assert!(!h.runnable(q));
    assert!(widths(h.store(q)).len() > 10);
}

/// A checkpoint restores only onto a chain reading the same input as the one it was taken of.
#[test]
fn a_checkpoint_restores_only_onto_a_chain_reading_the_same_input() {
    let (mut h, [p, _]) = offset_host(line(40, 3, 20, vec![]));
    for _ in 0..20 {
        h.step().unwrap();
    }
    let cut = h.checkpoint(p).unwrap();
    let (mut same, _) = offset_host(line(40, 3, 20, vec![]));
    assert!(same.restore(&cut).is_ok());
    let (mut other, _) = offset_host(line(40, 3, 21, vec![]));
    assert_eq!(
        other.restore(&cut).err(),
        Some(CheckpointError::Incompatible)
    );
}

/// Each item's id and width, in id order.
fn widths(store: &escapement_tickwave_decode::Store) -> Vec<(Id, u64)> {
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
    let (mut h, [p, q]) = offset_host(line(40, 3, 20, vec![]));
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
    assert_eq!(h.settings(q).int(SettingId(0)), Some(5));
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
    let (mut h, [p, q]) = offset_host(line(40, 3, 20, vec![]));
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
    assert_eq!(h.settings(q).int(SettingId(0)), Some(0));
    assert_eq!(h.kept(p).unwrap().count, kept);
    assert!(h.window_run(w, q).is_some());
}

/// An analysis stacked on a chain that has decoded gets everything from the start, the chain
/// decoding again; on one that has not run, nothing restarts.
#[test]
fn an_analysis_added_on_a_chain_under_way_decodes_it_from_the_start() {
    let line = || line(40, 3, 20, vec![]);
    let (mut whole, [_, wq]) = offset_host(line());
    run_all(&mut whole);
    let want = widths(whole.store(wq));

    let (mut h, p) = pulses_alone(line());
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

    let (mut h, p) = pulses_alone(line());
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
fn a_measure_reads_a_wire_port_of_its_decoder_under_the_contract_that_adds_it() {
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
    let first = Contract { major: 1, minor: 0 };
    assert_eq!(
        bound(
            Arc::new(measured("clock").with_contract(first)),
            vec![true, true],
            &[]
        ),
        refused(SchemaError::MeasureContract {
            kind: name("pulse"),
            targets: first
        })
    );
    let unmeasured = Definition::new("set", 1, pulses_schema()).with_ports(["clock"]);
    assert!(
        bound(Arc::new(unmeasured.with_contract(first)), vec![true], &[]).is_ok(),
        "a decoder of 1.0 without measures still runs"
    );
    // A decoder that takes no wire input measures a port of its chain's wire analysis, which
    // binding it checks (below): its definition alone is not refused.
    let stacked = measured("strobe").with_inputs([UpstreamDecl::new("in", Mode::Completed)]);
    assert_eq!(
        bound(Arc::new(stacked), vec![true, true], &[]),
        Err(BindError::NoWireInput)
    );
}

/// `root` on a source of `ports`, `mid` stacked on it, and `top` on `mid` with its pulse
/// measuring `port`.
fn measured_chain(ports: Vec<bool>, port: &'static str) -> Result<(), BindError> {
    let mut h = Host::default();
    let swallow = || -> escapement_tickwave_decode::Factory { Box::new(|_, _| Box::new(Swallow)) };
    let source = InputSpec::Wire {
        source: Box::new(Ports(ports, None)),
        local: None,
    };
    let root = h.add(
        name("root"),
        configured(vec![]),
        source,
        swallow(),
        &[],
        all(),
    )?;
    let input = || UpstreamDecl::new("in", Mode::Completed);
    let mid = stacked("mid", pulses_schema(), input());
    let mid = h.add(
        name("mid"),
        mid,
        InputSpec::Upstream(root),
        swallow(),
        &[],
        all(),
    )?;
    let top = Arc::new(Definition::new("top", 1, measuring(port)).with_inputs([input()]));
    h.add(
        name("top"),
        top,
        InputSpec::Upstream(mid),
        swallow(),
        &[],
        all(),
    )?;
    Ok(())
}

#[test]
fn a_decoder_of_1_0_declares_none_of_what_1_1_adds_for_summaries() {
    let first = Contract { major: 1, minor: 0 };
    let at = |def: Definition| bound(Arc::new(def.with_contract(first)), vec![true], &[]);
    let refused = |what: &str| {
        Err(BindError::Schema(SchemaError::Addition {
            what: what.to_string().into(),
            targets: first,
        }))
    };
    let of = |schema| Definition::new("set", 1, schema).with_ports(["clock"]);
    assert!(at(of(pulses_schema())).is_ok());
    let time = of(pulses_schema()).with_settings(vec![SettingDecl::time("pause", Time::ZERO)]);
    assert_eq!(at(time), refused("setting pause is a time"));
    let decimal =
        of(pulses_schema()).with_settings(vec![SettingDecl::decimal("share", 2, 0..=1, 0)]);
    assert_eq!(at(decimal), refused("setting share is a decimal"));
    let mut grouped = pulses_schema();
    let width = grouped.kinds[0].fields[0].clone();
    grouped.kinds[0].fields[0] = width.in_notation(Notation::Grouped);
    assert_eq!(
        at(of(grouped)),
        refused("kind pulse's field width is grouped")
    );
    let mut linked = pulses_schema();
    let prev = LinkDecl::new("prev", vec![LinkTo::Own(name("pulse"))]);
    let label = escapement_tickwave_decode::Label::default().linked(LinkId(0), FieldId(0));
    linked.kinds[0] = (linked.kinds[0].clone())
        .with_links(vec![prev])
        .with_labels(vec![label]);
    assert_eq!(
        at(of(linked.clone())),
        refused("kind pulse's label names a linked item's field")
    );
    let current = |schema| bound(Arc::new(of(schema)), vec![true], &[]);
    assert!(current(linked).is_ok(), "1.1 takes each");
}

#[test]
fn a_decoder_of_1_0_gives_no_output_or_state_version_and_marks_no_summary_kind() {
    let first = Contract { major: 1, minor: 0 };
    let at = |def: Definition| bound(Arc::new(def.with_contract(first)), vec![true], &[]);
    let refused = |what: &str| {
        Err(BindError::Schema(SchemaError::Addition {
            what: what.to_string().into(),
            targets: first,
        }))
    };
    let of = |schema| Definition::new("set", 1, schema).with_ports(["clock"]);
    assert!(at(of(pulses_schema())).is_ok());
    let refuses_versions = "it gives an output or a state version";
    assert_eq!(
        at(of(pulses_schema()).with_versions(1, 0)),
        refused(refuses_versions)
    );
    assert_eq!(
        at(of(pulses_schema()).with_versions(0, 1)),
        refused(refuses_versions)
    );
    let mut summary = pulses_schema();
    summary.kinds[0] = summary.kinds[0].clone().as_summary();
    assert_eq!(
        at(of(summary.clone())),
        refused("kind pulse is a summary kind")
    );
    let current = |def| bound(Arc::new(def), vec![true], &[]);
    assert!(
        current(of(summary).with_versions(3, 2)).is_ok(),
        "1.1 takes each"
    );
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
fn whole(i: &escapement_tickwave_decode::Item) -> String {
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
    let host = || pulses_host_tail(input(), 15, None, HostOptions::default(), 5);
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
        let sorted = |mut v: Vec<escapement_tickwave_decode::Item>| {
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
    let (mut off, [o, _]) = host();
    run_all(&mut off);
    assert!(off.handed(o).is_empty(), "nothing where it is not asked");
}

fn child_deliveries(provisional: bool) -> Vec<(char, Tick)> {
    struct Log(Arc<Mutex<Vec<(char, Tick)>>>);
    impl Decoder for Log {
        fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
            let mut log = self.0.lock().unwrap();
            while let Some(d) = ex.receive() {
                match d {
                    Delivery::Item { item, .. } => log.push(('I', item.start)),
                    Delivery::Frontier { settled, .. } => log.push(('F', settled)),
                    _ => {}
                }
            }
            Pause::Input
        }
    }

    let mut h = Host::default();
    let child = Id::new(CHILD, 20);
    let a = h
        .add(
            name("toy"),
            toy(),
            InputSpec::Wire {
                source: Box::new(line(10, 3, 20, vec![])),
                local: None,
            },
            Box::new(move |_, _| {
                Box::new(script(vec![
                    vec![Act::Request(1, 100)],
                    vec![
                        Act::TakeReply,
                        Act::Emit(open(frame(10), 10)),
                        Act::Emit(Op::Open {
                            id: child,
                            parent: Some(frame(10)),
                            start: 20,
                        }),
                        Act::Frontier(50),
                    ],
                    vec![Act::Emit(close(child, 40))],
                    vec![Act::Emit(close(frame(10), 60)), Act::Frontier(70)],
                ]))
            }),
            &[],
            all(),
        )
        .unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    for kind in ["frame", "child"] {
        let events = if kind == "child" {
            log.clone()
        } else {
            Arc::default()
        };
        h.add(
            name(kind),
            stacked(
                kind,
                toy_schema(),
                UpstreamDecl::new("in", Mode::Completed).with_kinds([kind]),
            ),
            InputSpec::Upstream(a),
            Box::new(move |_, _| Box::new(Log(events.clone()))),
            &[],
            all(),
        )
        .unwrap();
    }
    if provisional {
        h.hold(a, true).unwrap();
        assert!(h.derive(a, Span { start: 1, end: 65 }).unwrap().provisional);
    }
    run_all(&mut h);
    log.lock().unwrap().clone()
}

#[test]
fn provisional_settlement_follows_each_subscribers_own_items_in_order() {
    assert_eq!(
        child_deliveries(true),
        [('F', 20), ('I', 20), ('F', 50), ('F', 70)]
    );
}

#[test]
fn forward_settlement_still_waits_for_the_open_parent() {
    assert_eq!(child_deliveries(false), [('F', 10), ('I', 20), ('F', 70)]);
}

/// What a stacked analysis received: each piece's op, and each completed item.
#[derive(Default)]
struct Received {
    ops: Vec<Op>,
    items: Vec<escapement_tickwave_decode::Completed>,
}

struct Receives(Arc<Mutex<Received>>);

impl Decoder for Receives {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
        while let Some(d) = ex.receive() {
            let mut got = self.0.lock().unwrap();
            match d {
                Delivery::Piece { piece, .. } => got.ops.push(piece.op().clone()),
                Delivery::Item { item, .. } => got.items.push(*item),
                _ => {}
            }
        }
        if ex.more() { Pause::Work } else { Pause::Input }
    }
}

const BEFORE_READS: Contract = Contract { major: 1, minor: 1 };

/// A frame with a word, a name and a phase field the probe drives, one batch.
fn driven_frame() -> Vec<Op> {
    let f = frame(10);
    vec![
        open(f, 10),
        set(f, V, Value::Word { value: 7, bits: 8 }),
        set(f, N, Value::Name(1)),
        Op::Set {
            id: f,
            field: P,
            value: Value::Phase,
            span: Some(Span { start: 10, end: 20 }),
            driver: Some(Role(0)),
        },
        close(f, 20),
    ]
}

/// An input of contract 1.2 receives no driver, and one that names the fields it reads of a kind
/// receives only those: as pieces and as completed items, and whether or not another input of
/// the same analysis takes drivers. The analysis's own items keep theirs.
#[test]
fn an_input_receives_the_fields_it_reads_and_from_contract_1_2_no_drivers() {
    let p_driven = |driver| Op::Set {
        id: frame(10),
        field: P,
        value: Value::Phase,
        span: Some(Span { start: 10, end: 20 }),
        driver,
    };
    let undriven = |ops: Vec<Op>| -> Vec<Op> {
        (ops.into_iter())
            .map(|op| match op {
                Op::Set {
                    driver: Some(_), ..
                } => p_driven(None),
                op => op,
            })
            .collect()
    };
    let fields = |c: &escapement_tickwave_decode::Completed| -> Vec<(FieldId, Option<Role>)> {
        c.fields.iter().map(|f| (f.field, f.driver)).collect()
    };
    // Every input together, some taking drivers; then those of 1.2 alone.
    for mixed in [true, false] {
        let (mut h, a) = toy_host(vec![], HostOptions::default());
        let mut add = |n: &'static str, input: UpstreamDecl, contract: Contract| {
            let got = Arc::new(Mutex::new(Received::default()));
            let g = got.clone();
            let def = Definition::new(n, 1, toy_schema())
                .with_inputs([input])
                .with_contract(contract);
            h.add(
                name(n),
                Arc::new(def),
                InputSpec::Upstream(a),
                Box::new(move |_, _| Box::new(Receives(g.clone()))),
                &[],
                all(),
            )
            .unwrap();
            got
        };
        let pieces = || UpstreamDecl::new("in", Mode::Pieces).with_kinds(["frame"]);
        let completed = || UpstreamDecl::new("in", Mode::Completed).with_kinds(["frame"]);
        let every = add("every", pieces(), CONTRACT);
        let word = add("word", pieces().with_fields("frame", ["v"]), CONTRACT);
        let named = add(
            "named",
            completed().with_fields("frame", ["n", "p"]),
            CONTRACT,
        );
        let older = mixed.then(|| {
            (
                add("older", pieces(), BEFORE_READS),
                add("older items", completed(), BEFORE_READS),
            )
        });
        h.submit(batch(&h, a, 0, driven_frame())).unwrap();
        while h.step().unwrap() {}
        assert_eq!(
            every.lock().unwrap().ops,
            undriven(driven_frame()),
            "{mixed}"
        );
        let f = frame(10);
        assert_eq!(
            word.lock().unwrap().ops,
            vec![
                open(f, 10),
                set(f, V, Value::Word { value: 7, bits: 8 }),
                close(f, 20)
            ],
            "{mixed}: the word alone"
        );
        let items = &named.lock().unwrap().items;
        assert_eq!(items.len(), 1);
        assert_eq!(fields(&items[0]), [(N, None), (P, None)], "{mixed}");
        if let Some((older, older_items)) = older {
            assert_eq!(
                older.lock().unwrap().ops,
                driven_frame(),
                "before 1.2, drivers"
            );
            let items = &older_items.lock().unwrap().items;
            assert_eq!(
                fields(&items[0]),
                [(V, None), (N, None), (P, Some(Role(0)))]
            );
        }
        let own = h.store(a).items().values().next().unwrap().clone();
        assert_eq!(
            own.field(P).unwrap().driver,
            Some(Role(0)),
            "its own item's"
        );
    }
}

/// The fields an input reads and an output-only setting are checked when the decoder is added:
/// each names what there is, contract 1.2 adds both, and binding finds the fields upstream.
#[test]
fn the_fields_an_input_reads_and_output_only_settings_are_checked_when_added() {
    let (mut h, a) = toy_host(vec![], HostOptions::default());
    let mut stack = |n: &'static str, input: UpstreamDecl, contract: Contract| {
        let def = Definition::new(n, 1, toy_schema())
            .with_inputs([input])
            .with_contract(contract);
        h.add(
            name(n),
            Arc::new(def),
            InputSpec::Upstream(a),
            Box::new(|_, _| Box::new(Swallow)),
            &[],
            all(),
        )
    };
    let pieces = || UpstreamDecl::new("in", Mode::Pieces).with_kinds(["frame"]);
    assert_eq!(
        stack("a", pieces().with_fields("child", ["v"]), CONTRACT).unwrap_err(),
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
                .with_fields("frame", ["n"]),
            CONTRACT
        ),
        Err(BindError::Schema(SchemaError::FieldsKind { .. }))
    ));
    assert!(matches!(
        stack("c", pieces().with_fields("frame", ["v"]), BEFORE_READS),
        Err(BindError::Schema(SchemaError::Later { .. }))
    ));
    assert_eq!(
        stack("d", pieces().with_fields("frame", ["nope"]), CONTRACT).unwrap_err(),
        BindError::UnknownField {
            upstream: name("toy"),
            kind: name("frame"),
            field: name("nope"),
        }
    );
    assert!(stack("e", pieces().with_fields("frame", ["v", "p"]), CONTRACT).is_ok());
    let wired = |settings: Vec<SettingDecl>, contract: Contract| {
        let def = (*toy())
            .clone()
            .with_settings(settings)
            .with_contract(contract);
        Host::default().add(
            name("wired"),
            Arc::new(def),
            InputSpec::Wire {
                source: Box::new(Nothing::default()),
                local: None,
            },
            Box::new(|_, _| Box::new(script(vec![]))),
            &[],
            all(),
        )
    };
    let marked = |fields: Vec<&'static str>| SettingDecl::flag("f", false).output_only(fields);
    assert!(wired(vec![marked(vec!["v", "b"])], CONTRACT).is_ok());
    assert!(
        wired(vec![marked(vec![])], CONTRACT).is_ok(),
        "drivers alone"
    );
    assert_eq!(
        wired(vec![marked(vec!["nope"])], CONTRACT).unwrap_err(),
        BindError::Schema(SchemaError::OutputField {
            setting: name("f"),
            field: name("nope"),
        })
    );
    assert!(matches!(
        wired(vec![marked(vec!["v"])], BEFORE_READS),
        Err(BindError::Schema(SchemaError::Later { .. }))
    ));
}

#[test]
fn a_cut_requires_contract_1_2_and_changes_only_the_close_digest_and_observed_end() {
    use escapement_tickwave_decode::Cut::*;
    let id = frame(10);
    let mut digests = std::collections::BTreeSet::new();
    for cut in [None, Some(Gap), Some(RecordingEnd)] {
        let ops = vec![
            open(id, 10),
            Op::Close {
                id,
                end: 20,
                status: Status::Complete,
                cut,
            },
        ];
        let (mut h, a) = toy_host(vec![], HostOptions::default());
        h.submit(batch(&h, a, 0, ops.clone())).unwrap();
        let item = &h.store(a).items()[&id];
        assert_eq!(item.end, Some(20));
        assert_eq!(item.recorded_end(), cut.is_none().then_some(20));
        assert_eq!(
            escapement_tickwave_decode::Closed::of(item).unwrap().cut,
            cut
        );
        assert!(digests.insert(h.store(a).counts.digest));
        let mut old = Host::default();
        let mut def = toy();
        Arc::make_mut(&mut def).contract = Contract { major: 1, minor: 1 };
        let a = old
            .add(
                name("toy"),
                def,
                InputSpec::Wire {
                    source: Box::new(Nothing::default()),
                    local: None,
                },
                Box::new(|_, _| Box::new(script(vec![]))),
                &[],
                all(),
            )
            .unwrap();
        let result = old.submit(batch(&old, a, 0, ops));
        if cut.is_some() {
            assert_eq!(
                result,
                Err(Refusal::Schema {
                    op: 1,
                    why: Mismatch::Cut
                })
            );
            assert!(old.store(a).items().is_empty());
        } else {
            result.unwrap();
        }
    }
}

#[test]
fn unfinished_input_cannot_begin_after_the_loss_or_end() {
    struct Late(bool);
    impl Decoder for Late {
        fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
            if self.0 {
                ex.lost_with(5, 10, Some(6));
            }
            ex.finish_with(10, (!self.0).then_some(11));
            Pause::Finished
        }
    }
    for gap in [true, false] {
        let mut h = Host::default();
        let input = InputSpec::Wire {
            source: Box::new(Nothing::default()),
            local: None,
        };
        h.add(
            name("late"),
            toy(),
            input,
            Box::new(move |_, _| Box::new(Late(gap))),
            &[],
            all(),
        )
        .unwrap();
        assert_eq!(h.step(), Err(Refusal::UnfinishedPastBoundary));
    }
}
