//! The host running decoders: what it holds an item to, where it stops one that breaks
//! a rule and what goes on, what it closes, and what it hands to those stacked on it.

mod common;

use common::{BITS, CHILD, FRAME, N, P, V, all, defined, frame, stacked, toy_schema};
use escapement_tickwave_decode::{
    AnalysisId, BindError, Binding, Bound, Breach, Cause, Checkpoint, CheckpointError, Cut, CutBy,
    Definition, Edge, EdgeDecoder, Element, Factory, FieldId, Got, Host, HostOptions, Id,
    InputSpec, ItemFault, Keeping, KindId, LINES_AT_MOST, LinkId, Mismatch, Mode, Need, Out,
    PULSE_AT_LEAST, PortDecl, Reason, Ref, Refusal, Refused, Role, SeqId, Setting, SettingDecl,
    SettingId, Source, SourceError, Span, StackedDecoder, Status, Stop, StopReason, Tick,
    TickLength, Time, UpstreamDecl, Val, Value, Window, Wire, WireDecoder, name,
};
use std::sync::{Arc, Mutex};

/// Some lines, each with its edges and gaps, read so many ticks at a time.
#[derive(Clone)]
struct Lines {
    lines: Vec<common::Line>,
    most: usize,
}

impl Source for Lines {
    fn window(
        &mut self,
        from: Tick,
        mut upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        let most = most.min(self.most);
        // Each line's window ends where it has `most` ticks. The least of them is all lines'.
        for l in &self.lines {
            upto = common::cut_at(&l.points(from, upto), |p| p.0, most).unwrap_or(upto);
        }
        let mut points = vec![];
        for (port, l) in (0..).zip(&self.lines) {
            // A line isn't known before its channel starts.
            points.extend((from == 0).then_some((port, (0, 2, Some(l.initial)))));
            points.extend(l.points(from, upto).into_iter().map(|p| (port, p)));
        }
        points.sort_by_key(|&(_, (at, ..))| at);
        let before = |l: &common::Line| l.level_at(from - 1).filter(|_| from > 0);
        w.begin(upto, self.lines.iter().map(before));
        for (port, point) in points {
            common::tell(w, port, point);
        }
        w.end = self.lines.last().map(|l| l.end).filter(|&end| end < upto);
        Ok(())
    }

    fn binding(&self) -> Binding {
        Binding::new([])
    }

    fn ports(&self) -> Vec<bool> {
        vec![true; self.lines.len()]
    }

    fn tick(&self) -> Option<TickLength> {
        Some(TickLength {
            num: 1,
            den: 1_000_000_000,
        })
    }

    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }
}

/// Lines, and how many ticks each read asked for.
#[derive(Clone)]
struct Asked(Lines, Arc<Mutex<Vec<usize>>>);

impl Source for Asked {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        self.1.lock().unwrap().push(most);
        self.0.window(from, upto, most, w)
    }

    fn binding(&self) -> Binding {
        self.0.binding()
    }

    fn ports(&self) -> Vec<bool> {
        self.0.ports()
    }

    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }
}

fn line(edges: impl IntoIterator<Item = Tick>, gaps: &[(Tick, Tick)], end: Tick) -> common::Line {
    common::Line {
        initial: false,
        edges: edges.into_iter().collect(),
        gaps: gaps
            .iter()
            .map(|&(start, end)| Span { start, end })
            .collect(),
        end,
    }
}

/// A line that changes each ten ticks from 10 on, `n` times.
fn clock(n: Tick, gaps: &[(Tick, Tick)]) -> common::Line {
    line((1..=n).map(|k| 10 * k), gaps, 10 * n + 10)
}

/// How many ticks at which something happens the host is given at a time.
const READS: [usize; 4] = [1, 3, 50, 1 << 20];

/// `factory`'s decoder over `lines` in host `h`.
fn wire(
    h: &mut Host,
    factory: Factory,
    lines: Vec<common::Line>,
    most: usize,
    does: i64,
) -> Result<AnalysisId, BindError> {
    let input = InputSpec::Wire {
        source: Box::new(Lines { lines, most }),
        local: None,
    };
    let does = [("does", escapement_tickwave_decode::Setting::Int(does))];
    let a = h.add(name("wire"), factory, input, &does, all())?;
    Ok(a)
}

fn on(
    h: &mut Host,
    up: AnalysisId,
    n: &'static str,
    factory: Factory,
    does: i64,
) -> Result<AnalysisId, BindError> {
    let does = [("does", escapement_tickwave_decode::Setting::Int(does))];
    let input = InputSpec::Upstream(up);
    let a = h.add(name(n), factory, input, &does, all())?;
    Ok(a)
}

fn run_all(h: &mut Host) {
    h.run_until(|_| false).unwrap();
}

fn anchors(h: &Host, a: AnalysisId, kind: KindId) -> Vec<Tick> {
    let items = h.store(a).items().keys();
    items
        .filter(|id| id.kind == kind)
        .map(|id| id.anchor)
        .collect()
}

fn definition(n: &'static str, ports: &[&'static str]) -> Definition {
    Definition::new(n, 1, toy_schema())
        .with_versions(1, 1)
        .with_ports(ports.iter().copied())
        .with_settings(vec![does()])
}

fn does() -> SettingDecl {
    SettingDecl::int("does", 0..=100, 0)
}

fn does_what(b: &Bound) -> i64 {
    b.int(SettingId(0)).unwrap()
}

const NEXT: LinkId = LinkId(0);

fn over(start: Tick, end: Tick) -> Span {
    Span { start, end }
}

fn cell(at: Tick, value: u8) -> Element {
    Element {
        at,
        cell: over(at, at + 1),
        value,
    }
}

// ---- What an item is held to ---------------------------------------------------------------------

/// Gives an item for each edge, and at the 20th, at tick 200, one that `does` something wrong.
struct Wrongs(i64);

impl WireDecoder for Wrongs {
    type State = (u32, Option<Id>);
    type Frame<'a> = Tick;

    fn definition() -> Definition {
        definition("wrongs", &["line"])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        Ok(Self(does_what(b)))
    }

    fn start(&self, _: Option<Tick>) -> Self::State {
        (0, None)
    }

    fn read(&self, _: &Self::State, wire: &mut Wire<'_>) -> Result<Tick, Stop> {
        Ok(wire.next()?.at)
    }

    fn take(&self, (n, last): &mut Self::State, at: Tick, out: &mut Out<'_>) {
        *n += 1;
        if *n != 20 {
            *last = Some(out.item(FRAME, at).close(at + 1));
            return;
        }
        let Some(closed) = *last else { return };
        let word = Val::Word(1);
        if self.0 == 0 {
            out.item(KindId(7), at).close(at);
            return;
        }
        if self.0 == 1 {
            out.again(closed).close(at);
            return;
        }
        if self.0 == 2 {
            out.item(CHILD, at).within(closed).close(at);
            return;
        }
        if self.0 == 3 {
            out.item(FRAME, at).within(closed).close(at);
            return;
        }
        if self.0 == 4 {
            out.anchored(FRAME, at, at - 1).close(at);
            return;
        }
        if self.0 == 5 {
            // Between them the kind has another anchor.
            for anchor in [at, at + 1, at] {
                out.anchored(FRAME, at, anchor).close(at);
            }
            return;
        }
        if self.0 == 6 {
            (0..5).for_each(|_| drop(out.item(FRAME, at)));
            return;
        }
        let mut item = out.item(FRAME, at);
        match self.0 {
            7 => item.set(FieldId(9), word),
            8 => item.set(V, Val::Bool(true)),
            9 => item.set(V, Val::Word(256)),
            10 => item.set(N, Val::Name(2)),
            11 => item.set(FieldId(3), Val::Bits(&[1, 2, 3], 17)),
            12 => item.set(FieldId(3), Val::Bits(&[0xFF], 4)),
            13 => item.set(P, Val::Phase),
            14 => item.set(V, word).set(V, word),
            15 => item.set(V, Val::Unknown(Reason(1), None)),
            16 => item.set(V, Val::Unknown(Reason(0), Some(Need(1)))),
            17 => item.driven(V, word, over(at, at), Role(1)),
            18 => item.part(V, word, over(at - 1, at)),
            19 => item.part(V, word, over(at + 1, at)),
            20 => item.part(V, word, over(at, at + 9)),
            21 => item.elements(SeqId(1), [cell(at, 0)]),
            22 => item.elements(BITS, [cell(at, 2)]),
            23 => item.elements(BITS, [cell(at - 1, 1)]),
            24 => item.link(LinkId(1), Ref::Own(closed)),
            25 => item.link(NEXT, Ref::Upstream(closed)),
            26 => (0..17).fold(&mut item, |i, _| i.link(NEXT, Ref::Own(closed))),
            27 => {
                item.child(CHILD, at);
                &mut item
            }
            28 => {
                item.child(CHILD, at).close(at + 9);
                &mut item
            }
            29 => {
                item.child(CHILD, at - 1).close(at);
                &mut item
            }
            30 => {
                item.child(FRAME, at).close(at);
                &mut item
            }
            33 => {
                let backwards = Element {
                    cell: over(at + 1, at),
                    ..cell(at, 1)
                };
                item.elements(BITS, [cell(at, 0), backwards])
            }
            _ => &mut item,
        };
        match self.0 {
            31 => item.close(at - 1),
            32 => item.incomplete(at + 1, Cause(1)),
            _ => item.close(at + 1),
        };
    }

    fn cut(&self, _: &mut Self::State, _: Cut, _: &mut Out<'_>) {}
}

#[test]
fn an_item_that_breaks_a_rule_stops_its_decoder_before_it() {
    let (k, at) = (FRAME, 200);
    let unspanned = Mismatch::Unspanned { kind: k, field: 2 };
    let typed = |field| ItemFault::Schema(Mismatch::Type { kind: k, field });
    let schema = ItemFault::Schema;
    let lifecycle = ItemFault::Lifecycle;
    let to = Ref::Upstream(frame(190));
    let wants = [
        schema(Mismatch::Kind(KindId(7))),
        lifecycle(Refused::NotOpen),
        lifecycle(Refused::ParentNotOpen),
        schema(Mismatch::Parent { kind: k, parent: k }),
        ItemFault::AnchorBeforeStart,
        ItemFault::IdTwice,
        lifecycle(Refused::TooManyOpen {
            open: 5,
            at_most: 4,
        }),
        schema(Mismatch::Field { kind: k, field: 9 }),
        typed(0),
        typed(0),
        typed(1),
        typed(3),
        lifecycle(Refused::Padding),
        schema(unspanned),
        lifecycle(Refused::FieldTwice),
        schema(Mismatch::Reason(1)),
        schema(Mismatch::Need(1)),
        schema(Mismatch::Role(1)),
        lifecycle(Refused::BeforeStart),
        lifecycle(Refused::EndBeforeStart),
        lifecycle(Refused::PastEnd),
        schema(Mismatch::Sequence { kind: k, seq: 1 }),
        schema(Mismatch::Element {
            kind: k,
            seq: 0,
            value: 2,
        }),
        lifecycle(Refused::BeforeStart),
        schema(Mismatch::Link { kind: k, link: 1 }),
        schema(Mismatch::LinkTarget {
            kind: k,
            link: 0,
            to,
        }),
        lifecycle(Refused::TooManyLinks),
        lifecycle(Refused::ChildOpen),
        lifecycle(Refused::PastEnd),
        lifecycle(Refused::OutsideParent),
        schema(Mismatch::Parent { kind: k, parent: k }),
        lifecycle(Refused::EndBeforeStart),
        schema(Mismatch::Cause(1)),
        lifecycle(Refused::EndBeforeStart),
    ];
    for (does, want) in wants.into_iter().enumerate() {
        for most in READS {
            let mut h = Host::default();
            let makes = Factory::frames::<Wrongs>();
            let lines = vec![clock(40, &[])];
            let a = wire(&mut h, makes, lines, most, does as i64).unwrap();
            run_all(&mut h);
            let stopped = h.stopped(a).unwrap_or_else(|| panic!("{does}: {want:?}"));
            let StopReason::Item { why, .. } = &stopped.why else {
                panic!("{does}: {stopped:?}");
            };
            assert_eq!((why, stopped.at), (&want, at), "{does}");
            assert_eq!(h.finished(a), None);
            // The item isn't there, nor any part of it. All before it is.
            let given = match does {
                // Its first two are items of their own, and so are four of the five left open.
                5 => 19 + 2,
                6 => 19 + 4,
                _ => 19,
            };
            let items = h.store(a).items();
            assert_eq!(items.len(), given, "{does}, {most} at a time");
            assert_eq!(h.store(a).counts.peak_open, if does == 6 { 4 } else { 0 });
            assert!(items.values().all(|i| i.id.kind == FRAME && i.start <= at));
        }
    }
    // Nothing wrong: it goes on to the end.
    let mut h = Host::default();
    let lines = vec![clock(40, &[])];
    let makes = Factory::frames::<Wrongs>();
    let a = wire(&mut h, makes, lines, 3, 99).unwrap();
    run_all(&mut h);
    assert_eq!((h.stopped(a), h.finished(a)), (None, Some(410)));
    assert_eq!(h.store(a).items().len(), 40);
}

#[test]
fn a_stop_is_said_by_the_names_the_decoder_declares() {
    let (kind, schema) = (FRAME, toy_schema());
    let to = Ref::Own(Id::new(CHILD, 0));
    let mismatches = [
        (Mismatch::Kind(KindId(7)), "its decoder declares no kind 7"),
        (
            Mismatch::Parent {
                kind,
                parent: CHILD,
            },
            "a frame can't be part of a child",
        ),
        (Mismatch::Field { kind, field: 9 }, "a frame has no field 9"),
        (
            Mismatch::Type { kind, field: 3 },
            "its b doesn't take that value",
        ),
        (
            Mismatch::Sequence { kind, seq: 1 },
            "a frame has no sequence 1",
        ),
        (
            Mismatch::Element {
                kind,
                seq: 0,
                value: 2,
            },
            "its bits has no element 2",
        ),
        (Mismatch::Role(1), "its decoder declares no role 1"),
        (Mismatch::Reason(1), "its decoder declares no reason 1"),
        (Mismatch::Need(1), "its decoder declares no need 1"),
        (Mismatch::Cause(1), "its decoder declares no cause 1"),
        (Mismatch::Link { kind, link: 1 }, "a frame has no link 1"),
        (
            Mismatch::LinkTarget { kind, link: 0, to },
            "its next can't point to an item of that kind",
        ),
        (Mismatch::Unspanned { kind, field: 2 }, "its p needs a span"),
    ];
    for (why, says) in mismatches {
        let (id, why) = (frame(30), ItemFault::Schema(why));
        let why = StopReason::Item { id, why };
        assert_eq!((&*why.says(&schema), why.item()), (says, Some(&id)));
    }
    let broke = StopReason::from(Breach::Late);
    assert_eq!(
        (broke.says(&schema), broke.item()),
        (broke.to_string(), None)
    );
}

// ---- What a chain does when one of it stops ------------------------------------------------------

/// Counts the items it is given, and at the `does`th gives one that isn't its schema's.
struct Counts(i64);

impl StackedDecoder for Counts {
    type State = u64;

    fn definition() -> Definition {
        let up = UpstreamDecl::new("in", Mode::Whole).with_kinds(["frame"]);
        Definition::new("counts", 1, toy_schema())
            .with_versions(1, 1)
            .with_inputs([up])
            .with_settings(vec![does()])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        Ok(Self(does_what(b)))
    }

    fn start(&self, _: Option<Tick>) -> u64 {
        0
    }

    fn take(&self, n: &mut u64, item: &Got<'_>, out: &mut Out<'_>) {
        *n += 1;
        let mut made = out.item(FRAME, item.start());
        let field = if *n as i64 == self.0 { FieldId(9) } else { V };
        made.set(field, Val::Word(*n & 0xFF));
        made.close(item.end().unwrap());
    }

    fn cut(&self, _: &mut u64, _: Cut, _: Tick, _: &mut Out<'_>) {}
}

#[test]
fn a_decoder_that_breaks_a_rule_stops_with_what_is_stacked_on_it_and_no_other() {
    for most in READS {
        let mut h = Host::default();
        let lines = vec![clock(40, &[(105, 125)])];
        let w = wire(&mut h, Factory::frames::<Wrongs>(), lines, most, 99);
        let w = w.unwrap();
        let counts = || Factory::items::<Counts>();
        let bad = on(&mut h, w, "bad", counts(), 3).unwrap();
        let def = Counts::definition()
            .with_inputs([UpstreamDecl::new("in", Mode::Whole).with_kinds(["frame"])]);
        let above = on(&mut h, bad, "above", defined(def.clone(), counts()), 0).unwrap();
        let good = on(&mut h, w, "good", defined(def, counts()), 0).unwrap();
        h.keep_checkpoints(w, Keeping::new(50, 1 << 20)).unwrap();
        run_all(&mut h);

        let stopped = h.stopped(bad).unwrap();
        assert_eq!(stopped.at, 30);
        assert!(matches!(&stopped.why, StopReason::Item { id, .. } if *id == frame(30)));
        let by = [w, bad, above, good].map(|a| h.stopped_by(a));
        assert_eq!(by, [None, Some(bad), Some(bad), None]);
        let above_it = h.stopped(above).unwrap();
        assert_eq!((above_it.at, &above_it.why), (30, &StopReason::Upstream));
        // What it gave before stands, and reached those stacked on it.
        assert!(h.start_frontier(bad) <= 30);
        for a in [bad, above] {
            assert_eq!(anchors(&h, a, FRAME), [10, 20]);
        }
        assert_eq!((h.finished(bad), h.finished(above)), (None, None));
        for a in [w, good] {
            assert_eq!((h.stopped(a), h.finished(a)), (None, Some(410)));
            assert_eq!(anchors(&h, a, FRAME).len(), 38);
        }
        assert!([w, bad, above, good].iter().all(|&a| h.over(a)));

        // A window past where it stopped is settled all the same, and says that it did.
        let d = h.derive(w, over(200, 260)).unwrap();
        assert!(most > 3 || d.restored.is_some_and(|at| at > 30));
        h.run_until(|h| h.window_settled(d.window)).unwrap();
        assert!(h.window_settled(d.window));
        let run = |a| h.window_run(d.window, a).unwrap();
        assert_eq!(run(bad).stopped(), h.stopped(bad));
        assert_eq!(run(good).stopped(), None);
        let there = run(good).store().items().keys().map(|id| id.anchor);
        assert_eq!(there.collect::<Vec<_>>(), [200, 210, 220, 230, 240, 250]);
        #[cfg(feature = "record")]
        assert_eq!(
            h.checkpoint_data(w).err(),
            Some(CheckpointError::Stopped(name("bad")))
        );
    }
}

#[test]
fn a_wire_decoder_that_breaks_a_rule_stops_its_chain() {
    for most in READS {
        let mut h = Host::default();
        let lines = vec![clock(40, &[])];
        let wrongs = Factory::frames::<Wrongs>();
        let w = wire(&mut h, wrongs, lines, most, 7).unwrap();
        let counts = Factory::items::<Counts>();
        let c = on(&mut h, w, "counts", counts, 0).unwrap();
        h.keep_checkpoints(w, Keeping::new(50, 1 << 20)).unwrap();
        let ahead = h.derive(w, over(300, 340)).unwrap();
        assert!(ahead.provisional && !h.over(w));
        run_all(&mut h);
        assert_eq!(h.stopped(w).unwrap().at, 200);
        assert_eq!(h.stopped(c).unwrap().why, StopReason::Upstream);
        assert_eq!(anchors(&h, c, FRAME).len(), 19);
        assert!(!h.step().unwrap(), "nothing of it goes on");
        assert!(h.over(w) && h.over(c));

        // The pass won't come to a window past it, so one stops where the pass did, and gives what
        // the pass gave before there.
        for (window, there) in [(over(150, 340), 5), (over(300, 340), 0)] {
            let d = h.derive(w, window).unwrap();
            assert!(!d.provisional, "{window:?}, {most} at a time");
            h.run_until(|h| h.window_settled(d.window)).unwrap();
            for a in [w, c] {
                let run = h.window_run(d.window, a).unwrap();
                assert!(run.over());
                assert_eq!(run.stopped(), h.stopped(a));
                assert_eq!(
                    run.store().items().len(),
                    there,
                    "{window:?}, {most} at a time"
                );
            }
        }
    }
}

/// Breaks a rule of the contract itself, at the 20th edge.
struct Late;

impl EdgeDecoder for Late {
    type State = u32;

    fn definition() -> Definition {
        definition("late", &["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) -> u32 {
        0
    }

    fn edge(&self, n: &mut u32, e: &Edge, out: &mut Out<'_>) {
        *n += 1;
        let start = if *n == 20 { e.at - 5 } else { e.at };
        out.item(FRAME, start).close(e.at);
    }

    fn cut(&self, _: &mut u32, _: Cut, _: &mut Out<'_>) -> Option<Tick> {
        None
    }

    fn holds(&self, _: &u32) -> Option<Tick> {
        None
    }
}

#[test]
fn a_rule_of_the_contract_stops_a_decoder_where_the_run_says() {
    for most in READS {
        let mut h = Host::default();
        let lines = vec![clock(40, &[])];
        let a = wire(&mut h, Factory::edges::<Late>(), lines, most, 0).unwrap();
        run_all(&mut h);
        let stopped = h.stopped(a).unwrap();
        assert_eq!((stopped.at, &stopped.why), (200, &Breach::Late.into()));
        assert_eq!(h.store(a).items().len(), 19);
        assert!(stopped.to_string().starts_with("at tick 200, "));
    }
}

/// Opens an item at the first edge and adds a bit to it at each, and at the 20th closes it at a
/// tick before its start where it `does` that.
struct Long(i64);

impl EdgeDecoder for Long {
    type State = (u32, Option<Id>);

    fn definition() -> Definition {
        definition("long", &["line"])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        Ok(Self(does_what(b)))
    }

    fn start(&self, _: Option<Tick>) -> Self::State {
        (0, None)
    }

    fn edge(&self, (n, long): &mut Self::State, e: &Edge, out: &mut Out<'_>) {
        *n += 1;
        let id = *long.get_or_insert(frame(e.at));
        let mut item = match n {
            1 => out.item(FRAME, e.at),
            _ => out.again(id),
        };
        item.elements(BITS, [cell(e.at, 1)]);
        if *n == 20 && self.0 == 1 {
            item.close(id.anchor - 1);
        }
    }

    fn cut(&self, _: &mut Self::State, _: Cut, _: &mut Out<'_>) -> Option<Tick> {
        None
    }

    fn holds(&self, _: &Self::State) -> Option<Tick> {
        None
    }
}

/// Follows a frame's bits, and at the 20th gives an item that starts before all it was given, or
/// closes one open since the first at a tick before its start.
struct AtBits(i64);

impl StackedDecoder for AtBits {
    type State = u32;

    fn definition() -> Definition {
        let up = UpstreamDecl::new("in", Mode::Parts).with_kinds(["frame"]);
        Definition::new("at bits", 1, toy_schema())
            .with_versions(1, 1)
            .with_inputs([up.with_sequences(["bits"])])
            .with_settings(vec![does()])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        Ok(Self(does_what(b)))
    }

    fn start(&self, _: Option<Tick>) -> u32 {
        0
    }

    fn take(&self, n: &mut u32, item: &Got<'_>, out: &mut Out<'_>) {
        *n += 1;
        match (*n, self.0) {
            (20, 2) => drop(out.item(FRAME, item.start() - 1)),
            (1, 3) => drop(out.item(FRAME, item.start())),
            (20, 3) => drop(out.again(item.id()).close(item.start() - 1)),
            _ => {}
        }
    }

    fn cut(&self, _: &mut u32, _: Cut, _: Tick, _: &mut Out<'_>) {}
}

/// Each breaks a rule at tick 200, over an item open since tick 10.
#[test]
fn a_stop_is_where_the_input_had_got_however_long_ago_the_item_began() {
    for (does, most) in (1..=3).flat_map(|does| READS.map(|most| (does, most))) {
        let mut h = Host::default();
        let lines = vec![clock(40, &[])];
        let w = wire(&mut h, Factory::edges::<Long>(), lines, most, does).unwrap();
        let f = on(&mut h, w, "at bits", Factory::items::<AtBits>(), does).unwrap();
        run_all(&mut h);
        let stopped = h.stopped(if does == 1 { w } else { f }).unwrap();
        let why = match does {
            2 => Breach::Late.into(),
            _ => StopReason::Item {
                id: frame(10),
                why: Refused::EndBeforeStart.into(),
            },
        };
        assert_eq!((stopped.at, &stopped.why), (200, &why), "{most} at a time");
        assert_eq!(h.stopped(w).is_some(), does == 1);
    }
}

/// Gives items on and on, and holds back the first tick it saw.
struct Hoards;

impl EdgeDecoder for Hoards {
    type State = Option<Tick>;

    fn definition() -> Definition {
        definition("hoards", &["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) -> Self::State {
        None
    }

    fn edge(&self, first: &mut Self::State, e: &Edge, out: &mut Out<'_>) {
        first.get_or_insert(e.at);
        out.item(FRAME, e.at).close(e.at);
    }

    fn cut(&self, _: &mut Self::State, _: Cut, _: &mut Out<'_>) -> Option<Tick> {
        None
    }

    fn holds(&self, first: &Self::State) -> Option<Tick> {
        *first
    }
}

#[test]
fn ids_held_ahead_of_the_frontier_have_a_bound() {
    let mut options = HostOptions::default();
    options.recent_at_most = 100;
    let mut h = Host::new(options);
    let lines = || vec![clock(1000, &[])];
    let hoards = Factory::edges::<Hoards>();
    let a = wire(&mut h, hoards, lines(), 16, 0).unwrap();
    run_all(&mut h);
    let stopped = h.stopped(a).unwrap();
    let StopReason::TooManyIds { held, at_most: 100 } = stopped.why else {
        panic!("{stopped:?}");
    };
    assert!((101..=116).contains(&held), "{held}");
    assert_eq!(stopped.at, 10 * held as Tick, "the last it gave");
    // One whose frontier moves on gives as many, and the host lets go of those behind it.
    let mut h = Host::new(options);
    let wrongs = Factory::frames::<Wrongs>();
    let a = wire(&mut h, wrongs, lines(), 16, 99).unwrap();
    run_all(&mut h);
    assert_eq!((h.stopped(a), h.store(a).items().len()), (None, 1000));
}

#[test]
fn a_run_stopped_at_a_loss_took_its_input_no_further() {
    let mut options = HostOptions::default();
    options.recent_at_most = 0;
    let mut h = Host::new(options);
    let lines = vec![line(vec![120], &[(45, 55), (85, 95)], 200)];
    let hoards = Factory::edges::<Hoards>();
    let a = wire(&mut h, hoards, lines, 64, 0).unwrap();
    run_all(&mut h);
    let stopped = h.stopped(a).unwrap();
    let why = StopReason::TooManyLosses {
        held: 1,
        at_most: 0,
    };
    assert_eq!((stopped.at, &stopped.why), (45, &why));
    assert_eq!(h.consumed(a), 55, "it had been read to the end");
}

/// Gives nothing, and holds back the first item it got.
struct Waits;

impl StackedDecoder for Waits {
    type State = Option<Tick>;

    fn definition() -> Definition {
        Counts::definition()
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) -> Self::State {
        None
    }

    fn take(&self, first: &mut Self::State, item: &Got<'_>, _: &mut Out<'_>) {
        first.get_or_insert(item.start());
    }

    fn cut(&self, _: &mut Self::State, _: Cut, _: Tick, _: &mut Out<'_>) {}

    fn holds(&self, first: &Self::State) -> Option<Tick> {
        *first
    }
}

#[test]
fn losses_held_unsettled_have_a_bound() {
    let gaps: Vec<(Tick, Tick)> = (1..=8).map(|k| (40 * k + 5, 40 * k + 15)).collect();
    for (at_most, most) in [5, 8].into_iter().flat_map(|n| READS.map(|most| (n, most))) {
        let mut options = HostOptions::default();
        options.recent_at_most = at_most;
        let mut h = Host::new(options);
        let lines = vec![clock(40, &gaps)];
        let wrongs = Factory::frames::<Wrongs>();
        let w = wire(&mut h, wrongs, lines, most, 99).unwrap();
        let waits = Factory::items::<Waits>();
        let a = on(&mut h, w, "waits", waits, 0).unwrap();
        h.run_until(|h| h.consumed(w) >= 200).unwrap();
        let cut = h.checkpoint(w);
        run_all(&mut h);
        // The wire decoder's own losses settle as it goes on after each.
        assert_eq!((h.stopped(w), h.finished(w)), (None, Some(410)));
        match at_most {
            5 => {
                let stopped = h.stopped(a).unwrap();
                let why = StopReason::TooManyLosses { held: 6, at_most };
                assert_eq!((stopped.at, &stopped.why), (gaps[5].0, &why));
            }
            _ => {
                assert_eq!((h.stopped(a), h.finished(a)), (None, Some(410)));
                // From a checkpoint, those from before it are held too.
                let lost = h.lost(a).to_vec();
                h.restore(&cut.unwrap()).unwrap();
                run_all(&mut h);
                assert_eq!((h.lost(a), lost.len()), (&lost[..], 8));
            }
        }
    }
}

// ---- What the host closes ------------------------------------------------------------------------

/// Opens an item with a part in it at the first edge of each stretch, and forgets them.
struct Forgets;

impl WireDecoder for Forgets {
    type State = bool;
    type Frame<'a> = Tick;

    fn definition() -> Definition {
        definition("forgets", &["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) -> bool {
        false
    }

    fn read(&self, _: &bool, wire: &mut Wire<'_>) -> Result<Tick, Stop> {
        Ok(wire.next()?.at)
    }

    fn take(&self, open: &mut bool, at: Tick, out: &mut Out<'_>) {
        if !std::mem::replace(open, true) {
            let mut item = out.item(FRAME, at);
            item.child(CHILD, at);
            // This ends past the second stretch's end, and not the first's.
            item.part(P, Val::Phase, over(at, at + 60));
        }
    }

    fn cut(&self, open: &mut bool, _: Cut, _: &mut Out<'_>) {
        *open = false;
    }
}

#[test]
fn what_a_decoder_leaves_open_is_closed_where_its_input_ends_and_named() {
    for most in READS {
        let mut h = Host::default();
        let lines = vec![clock(40, &[(305, 375)])];
        let w = wire(&mut h, Factory::frames::<Forgets>(), lines, most, 0);
        let w = w.unwrap();
        let counts = Factory::items::<Counts>();
        let c = on(&mut h, w, "counts", counts, 0).unwrap();
        run_all(&mut h);
        let child = |at| Id::new(CHILD, at);
        let ends = |id: Id| {
            let i = &h.store(w).items()[&id];
            (i.end.unwrap(), i.cut.unwrap().code(), i.status.unwrap())
        };
        let done = Status::Complete;
        assert_eq!(ends(frame(10)), (305, "gap", done));
        assert_eq!(ends(child(10)), (305, "gap", done));
        // What holds a part ends no sooner than it does.
        assert_eq!(ends(frame(380)), (440, "recording-end", done));
        assert_eq!(ends(child(380)), (410, "recording-end", done));

        let (named, total) = h.left_open(w);
        let named: Vec<(Id, Tick)> = named.iter().map(|l| (l.id, l.at)).collect();
        let (first, second) = (frame(10), frame(380));
        let want = [
            (child(10), 305),
            (first, 305),
            (child(380), 410),
            (second, 410),
        ];
        assert_eq!((&named[..], total), (&want[..], 4));
        // It isn't a rule that stops it, and those stacked on it get the items whole.
        assert_eq!((h.stopped(w), h.finished(w)), (None, Some(410)));
        assert_eq!(anchors(&h, c, FRAME), [10, 380]);
        assert_eq!(h.left_open(c), (&[][..], 0));
    }
}

#[test]
fn a_frame_of_too_many_edges_is_cut_and_a_tick_of_as_many_is_lost() {
    /// A frame from each rise of line 1 to its next, whatever line 0 does.
    struct Marks;

    impl WireDecoder for Marks {
        type State = ();
        type Frame<'a> = (Tick, Tick);

        fn definition() -> Definition {
            definition("marks", &["clock", "mark"])
        }

        fn bind(_: &Bound) -> Result<Self, Refusal> {
            Ok(Self)
        }

        fn start(&self, _: Option<Tick>) {}

        fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<(Tick, Tick), Stop> {
            let start = wire.rise(1)?.at;
            match wire.rise(1) {
                Ok(next) => Ok((start, next.at)),
                Err(stop) => {
                    let cut = stop.cut().ok_or(stop)?;
                    Ok((start, cut.at))
                }
            }
        }

        fn take(&self, (): &mut (), (start, end): (Tick, Tick), out: &mut Out<'_>) {
            out.item(FRAME, start).end(end, Status::Complete, None);
        }

        fn cut(&self, (): &mut (), cut: Cut, out: &mut Out<'_>) {
            if cut.by == CutBy::TooDense {
                out.item(CHILD, cut.at).close(cut.at);
            }
        }
    }

    // Where it was cut, the frames it gave, and what it lost.
    let dense = |edges: Vec<Tick>, gaps: &[(Tick, Tick)]| {
        let mut h = Host::default();
        let end = edges[edges.len() - 1] + 10;
        let lines = vec![line(edges, gaps, end), line([5], &[], end)];
        let marks = Factory::frames::<Marks>();
        let a = wire(&mut h, marks, lines, 1 << 20, 0).unwrap();
        run_all(&mut h);
        assert_eq!((h.stopped(a), h.finished(a)), (None, Some(end)));
        let given = h.store(a).items()[&frame(5)].end;
        (anchors(&h, a, CHILD), given.unwrap(), h.lost(a).to_vec())
    };
    // As many as fit, the mark's own among them, and one more.
    let most = 65_536;
    let fit = dense((0..most - 1).map(|k| 10 + k).collect(), &[]);
    assert_eq!(fit, (vec![], most + 18, vec![]));
    let one_more = dense((0..most).map(|k| 10 + k).collect(), &[]);
    assert_eq!(one_more, (vec![most + 9], most + 9, vec![]));
    let one_tick = || {
        let there = (0..=most).map(|_| 20);
        [10].into_iter().chain(there).chain([30]).collect()
    };
    let alone = dense(one_tick(), &[]);
    assert_eq!(alone, (vec![20], 20, vec![over(20, 21)]));
    // A gap right after it is one loss with it.
    let joined = dense(one_tick(), &[(21, 25)]);
    assert_eq!(joined, (vec![20], 20, vec![over(20, 25)]));

    // However long a frame goes on, a read asks for no more than one may hold.
    let asked = Arc::default();
    let edges = 200_000;
    let lines = vec![
        line((0..edges).map(|k| 10 + k), &[], edges + 20),
        line([5], &[], edges + 20),
    ];
    let source = Asked(
        Lines {
            lines,
            most: 1 << 20,
        },
        Arc::clone(&asked),
    );
    let input = InputSpec::Wire {
        source: Box::new(source),
        local: None,
    };
    let mut h = Host::default();
    let marks = Factory::frames::<Marks>();
    h.add(name("marks"), marks, input, &[], all()).unwrap();
    run_all(&mut h);
    let asked = asked.lock().unwrap();
    assert!(asked[0] < 1_000 && asked.iter().any(|&n| n > 10_000));
    assert!(asked.iter().all(|&n| n <= most as usize + 1), "{asked:?}");
}

// ---- What a stacked decoder gets -----------------------------------------------------------------

/// Builds each item over three edges: a word at the first, a link and an element at the second,
/// another field and two elements at the third, which ends it. A part is built inside it at the
/// first and one put in it at the second.
struct Builds;

impl WireDecoder for Builds {
    type State = (u64, Option<Id>);
    type Frame<'a> = Tick;

    fn definition() -> Definition {
        definition("builds", &["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) -> Self::State {
        (0, None)
    }

    fn read(&self, _: &Self::State, wire: &mut Wire<'_>) -> Result<Tick, Stop> {
        Ok(wire.next()?.at)
    }

    fn take(&self, (n, open): &mut Self::State, at: Tick, out: &mut Out<'_>) {
        *n += 1;
        let Some(id) = *open else {
            let mut item = out.item(FRAME, at);
            item.set(V, Val::Word(*n));
            item.child(CHILD, at).close(at + 1);
            *open = Some(item.id());
            return;
        };
        if *n % 3 == 2 {
            let mut item = out.again(id);
            item.link(NEXT, Ref::Own(id));
            item.elements(BITS, [cell(at, 1)]);
            drop(item);
            out.item(CHILD, at).within(id).close(at + 2);
            return;
        }
        let mut item = out.again(id);
        item.part(N, Val::Name(1), over(at, at + 3));
        item.elements(BITS, [cell(at, 0), cell(at + 1, 1)]);
        item.close(at + 4);
        *open = None;
    }

    fn cut(&self, (_, open): &mut Self::State, cut: Cut, out: &mut Out<'_>) {
        if let Some(id) = open.take() {
            out.again(id).cut(cut.at, Status::Complete, cut.by);
        }
    }
}

/// What a stacked decoder was given, in words.
struct Says<const FOLLOWS: bool>;

static SAID: Mutex<Vec<String>> = Mutex::new(vec![]);

impl<const FOLLOWS: bool> StackedDecoder for Says<FOLLOWS> {
    type State = ();

    fn definition() -> Definition {
        // Another order than the kind's own.
        let read = |mode| {
            UpstreamDecl::new("in", mode)
                .with_kinds(["child", "frame"])
                .with_fields("frame", ["n", "v"])
        };
        let up = match FOLLOWS {
            true => read(Mode::Parts).with_sequences(["bits"]),
            false => read(Mode::Whole),
        };
        Definition::new("says", 1, toy_schema())
            .with_versions(1, 1)
            .with_inputs([up])
            .with_settings(vec![does()])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn take(&self, (): &mut (), i: &Got<'_>, _: &mut Out<'_>) {
        let bits: String = i.elements(0).map(|e| char::from(b'0' + e.value)).collect();
        let said = format!(
            "{}@{} in {:?} {}..{:?} n {:?} over {:?} v {:?} links {} bits {bits}",
            i.id().kind.0,
            i.id().anchor,
            i.parent().map(|p| p.anchor),
            i.start(),
            i.end(),
            i.name(0),
            i.span(0).map(|s| (s.start, s.end)),
            i.word(1),
            i.links().count(),
        );
        SAID.lock().unwrap().push(said);
    }

    fn cut(&self, (): &mut (), _: Cut, _: Tick, _: &mut Out<'_>) {}
}

#[test]
fn a_stacked_decoder_reads_items_whole_or_a_part_at_a_time() {
    fn said<const FOLLOWS: bool>(most: usize) -> Vec<String> {
        SAID.lock().unwrap().clear();
        let mut h = Host::default();
        let lines = vec![clock(4, &[])];
        let w = wire(&mut h, Factory::frames::<Builds>(), lines, most, 0);
        let says = Factory::items::<Says<FOLLOWS>>();
        let def = Says::<FOLLOWS>::definition();
        let a = on(&mut h, w.unwrap(), "says", defined(def, says), 0).unwrap();
        run_all(&mut h);
        assert_eq!(h.stopped(a), None);
        std::mem::take(&mut SAID.lock().unwrap())
    }
    for most in READS {
        assert_eq!(
            said::<false>(most),
            [
                "1@10 in Some(10) 10..Some(11) n None over None v None links 0 bits ",
                "1@20 in Some(10) 20..Some(22) n None over None v None links 0 bits ",
                "0@10 in None 10..Some(34) n Some(1) over Some((30, 33)) v Some(1) links 1 bits ",
                "1@40 in Some(40) 40..Some(41) n None over None v None links 0 bits ",
                "0@40 in None 40..Some(50) n None over None v Some(4) links 0 bits ",
            ]
        );
        assert_eq!(
            said::<true>(most),
            [
                "1@10 in Some(10) 10..Some(11) n None over None v None links 0 bits ",
                "0@10 in None 10..None n None over None v Some(1) links 0 bits ",
                "0@10 in None 10..None n None over None v None links 1 bits 1",
                "1@20 in Some(10) 20..Some(22) n None over None v None links 0 bits ",
                "0@10 in None 10..Some(34) n Some(1) over Some((30, 33)) v None links 0 bits 01",
                "1@40 in Some(40) 40..Some(41) n None over None v None links 0 bits ",
                "0@40 in None 40..None n None over None v Some(4) links 0 bits ",
                "0@40 in None 40..Some(50) n None over None v None links 0 bits ",
            ]
        );
    }
}

/// Holds one item open from its third edge to its thirtieth, and gives a short one at each between.
struct Spans;

impl WireDecoder for Spans {
    type State = (u32, Option<Id>);
    type Frame<'a> = Tick;

    fn definition() -> Definition {
        definition("spans", &["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) -> Self::State {
        (0, None)
    }

    fn read(&self, _: &Self::State, wire: &mut Wire<'_>) -> Result<Tick, Stop> {
        Ok(wire.next()?.at)
    }

    fn take(&self, (n, open): &mut Self::State, at: Tick, out: &mut Out<'_>) {
        *n += 1;
        match (*n, *open) {
            (3, _) => *open = Some(out.item(FRAME, at).id()),
            (30, Some(id)) => drop(out.again(id).close(at)),
            _ => drop(out.item(FRAME, at).close(at)),
        }
    }

    fn cut(&self, _: &mut Self::State, _: Cut, _: &mut Out<'_>) {}
}

#[test]
fn a_decoder_added_where_only_a_window_was_derived_has_it_derived_again() {
    let mut h = Host::default();
    let w = wire(
        &mut h,
        Factory::frames::<Wrongs>(),
        vec![clock(60, &[])],
        1 << 20,
        99,
    )
    .unwrap();
    let window = over(200, 260);
    let d = h.derive(w, window).unwrap();
    h.run_until(|h| h.window_settled(d.window)).unwrap();
    // The pass hasn't begun.
    assert_eq!(h.consumed(w), Tick::MIN);
    let counts = on(&mut h, w, "counts", Factory::items::<Counts>(), 0).unwrap();
    // The window it isn't in is gone.
    assert!(h.window_run(d.window, w).is_none());
    let d = h.derive(w, window).unwrap();
    h.run_until(|h| h.window_settled(d.window)).unwrap();
    let run = h.window_run(d.window, counts).unwrap();
    let there = run.store().items().values().map(|i| i.start);
    let there: Vec<_> = there
        .filter(|&at| window.start <= at && at < window.end)
        .collect();
    assert_eq!(there, [200, 210, 220, 230, 240, 250]);
}

/// Follows its upstream's items as they come, and gives nothing.
struct Follows;

impl StackedDecoder for Follows {
    type State = ();

    fn definition() -> Definition {
        let up = UpstreamDecl::new("in", Mode::Parts).with_kinds(["frame"]);
        Definition::new("follows", 1, toy_schema())
            .with_versions(1, 1)
            .with_inputs([up])
            .with_settings(vec![does()])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn take(&self, (): &mut (), _: &Got<'_>, _: &mut Out<'_>) {}

    fn cut(&self, (): &mut (), _: Cut, _: Tick, _: &mut Out<'_>) {}
}

/// One that reads items whole gives nothing of an item until it closes, which may be far past a
/// window's end, and what it gives then may start in the window. One that follows them waits for none.
#[test]
fn a_window_goes_on_until_what_is_stacked_has_the_items_it_waits_for() {
    for most in READS {
        let mut h = Host::default();
        let lines = vec![clock(60, &[])];
        let spans = Factory::frames::<Spans>();
        let w = wire(&mut h, spans, lines, most, 0).unwrap();
        let counts = || Factory::items::<Counts>();
        let c = on(&mut h, w, "counts", counts(), 0).unwrap();
        let follows = Factory::items::<Follows>();
        let f = on(&mut h, w, "follows", follows, 0).unwrap();
        // Its frontier stays behind the item it waits for.
        h.run_until(|h| h.consumed(w) >= 200).unwrap();
        if h.consumed(w) < 300 {
            assert_eq!(
                (h.settled(c), h.finished(c)),
                (30, None),
                "{most} at a time"
            );
        }
        assert_eq!(h.start_frontier(f), h.start_frontier(w));
        assert!(h.start_frontier(f) > 100, "{most} at a time");
        run_all(&mut h);
        let window = over(50, 100);
        let d = h.derive(w, window).unwrap();
        h.run_until(|h| h.window_settled(d.window)).unwrap();
        let of = |a| {
            let items = h.window_run(d.window, a).unwrap().store().items();
            let there = items.values().filter(|i| i.start < window.end);
            there.map(|i| (i.start, i.end)).collect::<Vec<_>>()
        };
        let short = [50, 60, 70, 80, 90].map(|at| (at, Some(at)));
        let whole = [&[(30, Some(300))][..], &short].concat();
        assert_eq!(of(c), whole, "{most} at a time");
        assert_eq!(of(w), whole, "{most} at a time");
    }
}

/// A frame of every two edges, and an item of each.
struct Pairs;

impl WireDecoder for Pairs {
    type State = ();
    type Frame<'a> = (Tick, Tick);

    fn definition() -> Definition {
        definition("pairs", &["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<(Tick, Tick), Stop> {
        Ok((wire.next()?.at, wire.next()?.at))
    }

    fn take(&self, (): &mut (), (from, to): (Tick, Tick), out: &mut Out<'_>) {
        out.item(FRAME, from).close(to);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) {}
}

/// Joins every ten items to one, which it holds the start of, with 3,000 elements where asked. Says
/// where its input begins, and where it's cut, what was unfinished there.
struct Joins(bool);

const WIDE: i64 = 1;

impl StackedDecoder for Joins {
    type State = (u32, Option<Tick>);

    fn definition() -> Definition {
        stacked(
            "joins",
            toy_schema(),
            UpstreamDecl::new("in", Mode::Whole).with_kinds(["frame"]),
        )
        .as_ref()
        .clone()
        .with_versions(1, 1)
        .with_settings(vec![does()])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        Ok(Self(does_what(b) == WIDE))
    }

    fn start(&self, _: Option<Tick>) -> Self::State {
        (0, None)
    }

    fn begin(&self, _: &mut Self::State, at: Tick, out: &mut Out<'_>) {
        out.item(CHILD, at).close(at);
    }

    fn take(&self, (n, first): &mut Self::State, item: &Got<'_>, out: &mut Out<'_>) {
        *n += 1;
        let from = *first.get_or_insert(item.start());
        if self.0 {
            let mut wide = out.item(FRAME, item.start());
            wide.elements(BITS, (0..3000).map(|_| cell(item.start(), 0)));
            wide.close(item.start() + 1);
        }
        if *n % 10 == 0 {
            out.anchored(FRAME, from, item.start()).close(item.start());
            *first = None;
        }
    }

    fn cut(&self, state: &mut Self::State, cut: Cut, clear: Tick, out: &mut Out<'_>) {
        let from = clear.min(state.1.unwrap_or(clear));
        out.item(CHILD, from).close(cut.at);
        state.1 = None;
    }

    fn holds(&self, (_, first): &Self::State) -> Option<Tick> {
        *first
    }
}

#[test]
fn a_stacked_decoder_hears_where_its_input_begins_and_is_cut_and_what_was_left() {
    for most in READS {
        let mut h = Host::default();
        // Eleven edges before the gap, so one is left over there, and none at the end.
        let lines = vec![clock(40, &[(115, 125)])];
        let pairs = Factory::frames::<Pairs>();
        let w = wire(&mut h, pairs, lines, most, 0).unwrap();
        let joins = Factory::items::<Joins>();
        let j = on(&mut h, w, "joins", joins, 0).unwrap();
        run_all(&mut h);
        assert_eq!(h.stopped(j), None);
        let of = |i: &escapement_tickwave_decode::Item| (i.start, i.end.unwrap());
        let items = h.store(j).items().values();
        let heard: Vec<_> = items.filter(|i| i.id.kind == CHILD).map(of).collect();
        // It held on to its own first item at each cut, which came before what the wire left.
        assert_eq!(
            heard,
            [(0, 0), (10, 115), (125, 125), (230, 410)],
            "{most} at a time"
        );
    }
}

#[test]
fn a_stacked_decoders_frontier_waits_for_what_it_holds() {
    for most in READS {
        let mut h = Host::default();
        let wrongs = Factory::frames::<Wrongs>();
        let lines = vec![clock(40, &[])];
        let w = wire(&mut h, wrongs, lines, most, 99).unwrap();
        let joins = Factory::items::<Joins>();
        let j = on(&mut h, w, "joins", joins, WIDE).unwrap();
        h.hand_over(j);
        let (mut held, mut given) = (0, 0);
        let mut frontier = Tick::MIN;
        while h.step().unwrap() {
            // Nor does it say that nothing starts before what is yet to come.
            for i in h.handed(j) {
                assert!(i.start >= frontier, "{} after {frontier}", i.start);
                given += 1;
            }
            frontier = h.start_frontier(j);
            // What it holds: the first of each ten.
            let n = anchors(&h, w, FRAME).len() as Tick;
            if n % 10 != 0 && h.finished(w).is_none() {
                assert_eq!(h.settled(j), 10 * (n / 10) * 10 + 10, "{most} at a time");
                held += 1;
            }
        }
        assert!(most > 3 || held > 10, "{held}");
        assert_eq!(h.stopped(j), None);
        assert!(given > 40, "{given}");
    }
}

// ---- Input ---------------------------------------------------------------------------------------

/// Says what its input came to: an item at each beginning, cut and edge, its word the levels then.
struct Tells;

const BEGINS: KindId = FRAME;

impl EdgeDecoder for Tells {
    type State = ();

    fn definition() -> Definition {
        definition("tells", &["a", "b"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn begin(&self, (): &mut (), at: Tick, out: &mut Out<'_>) {
        let mut item = out.item(BEGINS, at);
        item.set(N, Val::Name(0));
        item.close(at);
    }

    fn edge(&self, (): &mut (), e: &Edge, out: &mut Out<'_>) {
        let of = |f: &dyn Fn(u8) -> bool| (0..4).map(|l| u64::from(f(l)) << l).sum::<u64>();
        let mut item = out.item(FRAME, e.at);
        item.set(
            V,
            Val::Word(of(&|l| e.after(l)) << 4 | of(&|l| e.changed(l))),
        );
        item.close(e.at);
    }

    fn cut(&self, (): &mut (), cut: Cut, out: &mut Out<'_>) -> Option<Tick> {
        out.item(CHILD, cut.at)
            .cut(cut.at, Status::Complete, cut.by);
        None
    }

    fn holds(&self, (): &()) -> Option<Tick> {
        None
    }
}

/// `Tells`, by frames: one for each edge.
struct TellsFrames;

impl WireDecoder for TellsFrames {
    type State = ();
    type Frame<'a> = Edge;

    fn definition() -> Definition {
        Tells::definition()
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<Edge, Stop> {
        wire.next()
    }

    fn take(&self, (): &mut (), e: Edge, out: &mut Out<'_>) {
        Tells.edge(&mut (), &e, out);
    }

    fn begin(&self, (): &mut (), at: Tick, out: &mut Out<'_>) {
        Tells.begin(&mut (), at, out);
    }

    fn cut(&self, (): &mut (), cut: Cut, out: &mut Out<'_>) {
        Tells.cut(&mut (), cut, out);
    }
}

/// What a decoder of `lines` is told, worked out a tick at a time.
fn told(lines: &[common::Line]) -> Vec<String> {
    let end = lines[0].end;
    let known = |t: Tick| {
        let gap = |l: &common::Line| l.gaps.iter().any(|g| g.start <= t && t < g.end);
        (0..end).contains(&t) && !lines.iter().any(gap)
    };
    let level = |l: &common::Line, t: Tick| {
        l.initial ^ (l.edges.iter().filter(|&&e| e <= t).count() % 2 == 1)
    };
    let mut said = vec![];
    for t in 0..=end {
        match (known(t - 1), known(t)) {
            (false, true) => said.push(format!("begins {t}")),
            (true, false) => said.push(format!("cut {t}")),
            _ => {}
        }
        let of = |f: &dyn Fn(&common::Line) -> bool| {
            u64::from(f(&lines[0])) | u64::from(f(&lines[1])) << 1
        };
        let changed = of(&|l| l.edges.contains(&t));
        // A line found at `t` isn't known just before, so another's edge there is no edge: the
        // stretch begins at the level after it.
        if known(t - 1) && known(t) && changed != 0 {
            said.push(format!("edge {t}: {}", of(&|l| level(l, t)) << 4 | changed));
        }
    }
    // A run that begins in a gap is told of that first.
    if !known(0) {
        said.insert(0, "cut 0".into());
    }
    said
}

/// What `Tells` said it was told.
fn said(h: &Host, a: AnalysisId) -> Vec<String> {
    let mut said: Vec<(Tick, u8, String)> = (h.store(a).items().values())
        .map(|i| {
            let word = match i.field(V).map(|f| &f.value) {
                Some(Value::Word { value, .. }) => Some(*value),
                _ => None,
            };
            match (i.id.kind == CHILD, word) {
                (true, _) => (i.start, 0, format!("cut {}", i.start)),
                (_, None) => (i.start, 1, format!("begins {}", i.start)),
                (_, Some(v)) => (i.start, 2, format!("edge {}: {v}", i.start)),
            }
        })
        .collect();
    said.sort_by_key(|s| (s.0, s.1));
    said.into_iter().map(|s| s.2).collect()
}

/// Lines that do as they're told in a recording that ends at `end`.
struct Script {
    starts: Vec<Option<bool>>,
    /// The decoder's ports.
    ports: Vec<bool>,
    points: Vec<(u8, common::Point)>,
    end: Tick,
}

impl Script {
    /// Two lines low from before the first tick.
    fn low(points: Vec<(u8, common::Point)>, end: Tick) -> Self {
        Self {
            starts: vec![Some(false); 2],
            ports: vec![true; 2],
            points,
            end,
        }
    }

    /// What a decoder of them is told.
    fn told<D: EdgeDecoder>(self) -> Vec<String> {
        self.told_by(D::definition(), Factory::edges::<D>())
    }

    fn told_by(self, def: Definition, by: Factory) -> Vec<String> {
        let mut h = Host::default();
        let end = self.end;
        let input = common::on_wire(self);
        let a = h
            .add(name("tells"), defined(def, by), input, &[], all())
            .unwrap();
        h.run_until(|_| false).unwrap();
        assert_eq!((h.stopped(a), h.finished(a)), (None, Some(end)));
        said(&h, a)
    }
}

impl Source for Script {
    fn window(&mut self, _: Tick, upto: Tick, _: usize, w: &mut Window) -> Result<(), SourceError> {
        w.begin(upto, self.starts.iter().copied());
        for &(port, point) in &self.points {
            common::tell(w, port, point);
        }
        w.end = Some(self.end);
        Ok(())
    }

    fn binding(&self) -> Binding {
        Binding::new([])
    }

    fn ports(&self) -> Vec<bool> {
        self.ports.clone()
    }
}

/// A source may tell of ports that have no channel, or that the decoder doesn't declare.
#[test]
fn a_decoder_sees_nothing_of_a_port_it_does_not_read() {
    let mut r = fastrand::Rng::with_seed(11);
    let mut hidden = 0;
    for case in 0..1_000 {
        let starts: Vec<_> = (0..4).map(|_| r.bool().then(|| r.bool())).collect();
        let mut points: Vec<(u8, common::Point)> = vec![];
        for at in 0..r.i64(1..20) {
            for port in 0..4 {
                match r.u8(..12) {
                    0 => points.push((port, (at, 0, None))),
                    1..=2 => points.push((port, (at, 2, Some(r.bool())))),
                    _ => {}
                }
                points.extend((0..r.usize(..3)).map(|_| (port, (at, 1, Some(r.bool())))));
            }
        }
        // The second has no channel, and the fourth no port.
        let read = |port: usize| port == 0 || port == 2;
        let ports = vec![true, false, true];
        let mut fewer = Script {
            starts: starts.clone(),
            ports: ports.clone(),
            points: points.clone(),
            end: 25,
        };
        (fewer.points).retain(|&(port, _)| read(port.into()));
        for port in (0..4).filter(|&p| !read(p)) {
            fewer.starts[port] = None;
        }
        hidden += points.len() - fewer.points.len();
        let all = Script {
            starts,
            ports,
            points,
            end: 25,
        };
        let def = || {
            Definition::new("tells", 1, toy_schema())
                .with_versions(1, 1)
                .with_optional_ports(["a", "b", "c"])
        };
        let told = all.told_by(def(), Factory::edges::<Tells>());
        let want = fewer.told_by(def(), Factory::edges::<Tells>());
        assert_eq!(told, want, "case {case}");
    }
    assert!(hidden > 1_000, "{hidden}");
}

#[test]
fn a_line_lost_and_found_at_one_tick_cuts_the_input_there() {
    let points = vec![
        (0, (10, 1, Some(true))),
        (1, (20, 0, None)),
        (1, (20, 2, Some(true))),
        (0, (30, 1, Some(false))),
    ];
    let want = [
        "begins 0",
        "edge 10: 17",
        "cut 20",
        "begins 20",
        "edge 30: 33",
        "cut 40",
    ];
    assert_eq!(Script::low(points, 40).told::<Tells>(), want);
}

#[test]
fn what_a_source_tells_of_the_recordings_end_and_after_is_not_read() {
    let after = [
        (0, (20, 1, Some(false))),
        (1, (21, 0, None)),
        (1, (22, 2, Some(true))),
        (0, (23, 1, Some(true))),
    ];
    for skip in 0..after.len() {
        let mut points = vec![(0, (10, 1, Some(true)))];
        points.extend(&after[skip..]);
        let told = Script::low(points, 20).told::<Tells>();
        assert_eq!(told, ["begins 0", "edge 10: 17", "cut 20"]);
    }
}

#[test]
fn a_run_is_told_of_its_first_tick_as_it_is() {
    let starts = |starts: [_; 2], points, end| {
        let starts = starts.to_vec();
        let low = Script::low(points, end);
        Script { starts, ..low }.told::<Tells>()
    };
    let up = |at| (at, 1, Some(true));
    let found = |at| (1, (at, 2, Some(false)));
    // A line's edge at the tick where the other is found is one the run is given.
    let at_the_first = starts([Some(false), None], vec![found(0), (0, up(0))], 20);
    assert_eq!(at_the_first, ["begins 0", "edge 0: 17", "cut 20"]);
    let in_a_gap = starts([Some(false), None], vec![found(10), (0, up(15))], 20);
    assert_eq!(in_a_gap, ["cut 0", "begins 10", "edge 15: 17", "cut 20"]);
    let at_the_end = starts([Some(false); 2], vec![], 0);
    assert_eq!(at_the_end, ["cut 0"]);
}

/// Says the levels before each two edges.
struct Twos;

impl WireDecoder for Twos {
    type State = ();
    type Frame<'a> = (Tick, u64);

    fn definition() -> Definition {
        Tells::definition()
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<Self::Frame<'_>, Stop> {
        let levels = u64::from(wire.high(0)) | u64::from(wire.high(1)) << 1;
        let at = wire.next()?.at;
        wire.next()?;
        Ok((at, levels))
    }

    fn take(&self, (): &mut (), (at, levels): Self::Frame<'_>, out: &mut Out<'_>) {
        let mut item = out.item(FRAME, at);
        item.set(V, Val::Word(levels));
        item.close(at);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) {}
}

#[test]
fn a_stretch_begins_at_the_levels_its_lines_have_there() {
    // Line 0 goes up in a frame of its own, or in one that line 1's gap cuts, or in the gap, or
    // where the gap ends.
    for ups in [vec![5, 6, 7], vec![7], vec![15], vec![20]] {
        let mut points = vec![(1, (10, 0, None)), (1, (20, 2, Some(true)))];
        let level = |k: usize| Some(k.is_multiple_of(2));
        points.extend((0..).zip(&ups).map(|(k, &at)| (0, (at, 1, level(k)))));
        points.extend([(0, (30, 1, Some(false))), (0, (31, 1, Some(true)))]);
        points.sort_by_key(|p| p.1.0);
        let told = Script::low(points, 40).told_by(Twos::definition(), Factory::frames::<Twos>());
        let last = told.last().map(String::as_str);
        assert_eq!(last, Some("edge 30: 3"), "up at {ups:?}: {told:?}");
    }
}

#[test]
fn a_decoder_is_given_its_lines_where_all_are_known() {
    let mut r = fastrand::Rng::with_seed(9);
    for case in 0..300 {
        let end = r.i64(20..200);
        let lines: Vec<common::Line> = (0..2)
            .map(|_| {
                let mut gaps: Vec<(Tick, Tick)> = vec![];
                let mut at = r.i64(0..60);
                while at < end - 2 && r.u8(..) < 180 {
                    let to = (at + r.i64(1..30)).min(end - 1);
                    gaps.push((at, to));
                    at = to + r.i64(1..60);
                }
                // The kit's line begins known, as one in a gap from its first tick isn't.
                gaps.retain(|g| g.0 > 0);
                let ends = |t: Tick| gaps.iter().any(|g| g.0 == t || g.1 == t);
                let edges = (1..end).filter(|&t| r.u8(..) < 60 && !ends(t));
                line(edges.collect::<Vec<_>>(), &gaps, end)
            })
            .collect();
        // One line's gap may end where the other's edge is.
        let want = told(&lines);
        let ways = READS
            .into_iter()
            .flat_map(|n| (0..4).map(move |how| (n, how)));
        for (most, how) in ways {
            let (frames, restored) = (how & 1 != 0, how & 2 != 0);
            let mut h = Host::default();
            let tells = match frames {
                true => Factory::frames::<TellsFrames>(),
                false => Factory::edges::<Tells>(),
            };
            let a = wire(
                &mut h,
                defined(Tells::definition(), tells),
                lines.clone(),
                most,
                0,
            )
            .unwrap();
            // It's told the same where it goes on from a checkpoint after every step.
            let mut steps = 0;
            while h.step().unwrap() {
                steps += 1;
                assert!(steps < 1_000, "case {case}: it goes nowhere");
                if restored {
                    let cut = h.checkpoint(a).unwrap();
                    h.restore(&cut).unwrap();
                }
            }
            assert_eq!(
                said(&h, a),
                want,
                "case {case}, {most} at a time, by frames {frames}, restored {restored}: {:?}",
                lines_text(&lines)
            );
            assert_eq!((h.stopped(a), h.finished(a)), (None, Some(end)));
        }
    }
}

fn lines_text(lines: &[common::Line]) -> Vec<(&[Tick], &[Span])> {
    lines.iter().map(|l| (&l.edges[..], &l.gaps[..])).collect()
}

/// `Lines` that tells nothing the first and the third time it's asked for each read, and fails the
/// second, once it has told of a loss and an end that aren't there.
#[derive(Clone)]
struct Fails(Lines, usize);

impl Source for Fails {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        self.1 += 1;
        match self.1 % 4 {
            1 | 3 => Ok(()),
            2 => {
                w.begin(from + 2, [Some(true)]);
                w.lost(from + 1, 0);
                w.end = Some(from + 2);
                Err(SourceError::new(std::io::Error::other("no bytes")))
            }
            _ => self.0.window(from, upto, most, w),
        }
    }

    fn binding(&self) -> Binding {
        self.0.binding()
    }

    fn ports(&self) -> Vec<bool> {
        self.0.ports()
    }
}

#[test]
fn a_read_that_fails_or_tells_nothing_is_made_again() {
    let lines = Lines {
        lines: vec![clock(40, &[(105, 125)])],
        most: 3,
    };
    let of = |source: Box<dyn Source>| {
        let mut h = Host::default();
        let input = InputSpec::Wire {
            source,
            local: None,
        };
        let does = [("does", escapement_tickwave_decode::Setting::Int(99))];
        let wrongs = Factory::frames::<Wrongs>();
        let a = h.add(name("wire"), wrongs, input, &does, all()).unwrap();
        let (mut failed, mut steps) = (0, 0);
        while h.finished(a).is_none() {
            steps += 1;
            assert!(steps < 1000, "a read isn't made again");
            let before = h.checkpoint_data(a);
            match h.step() {
                Ok(_) => {}
                Err(e) if e.to_string().contains("no bytes") => {
                    failed += 1;
                    assert_eq!(h.checkpoint_data(a), before);
                }
                Err(e) => panic!("{e}"),
            }
        }
        let made = format!("{:?} {:?}", h.store(a).items(), h.lost(a));
        (made, failed)
    };
    let (whole, failed) = of(Box::new(lines.clone()));
    assert_eq!(failed, 0);
    let (again, failed) = of(Box::new(Fails(lines, 0)));
    assert!(failed > 5, "{failed}");
    assert_eq!(again, whole);
}

// ---- Short pulses --------------------------------------------------------------------------------

fn at_least(ns: u64) -> [(&'static str, Setting); 1] {
    [(PULSE_AT_LEAST, Setting::Time(Time::ns(ns)))]
}

/// What a decoder of `lines` is told where a line changes level only to hold the new one for `least`
/// ticks, worked out a tick at a time.
fn told_steady(lines: &[common::Line], least: Tick) -> Vec<String> {
    let end = lines[0].end;
    let gap = |l: &common::Line, t: Tick| l.gaps.iter().any(|g| g.start <= t && t < g.end);
    let known = |t: Tick| (0..end).contains(&t) && !lines.iter().any(|l| gap(l, t));
    let level = |l: &common::Line, t: Tick| {
        l.initial ^ (l.edges.iter().filter(|&&e| e <= t).count() % 2 == 1)
    };
    let mut said = vec![];
    if !known(0) {
        said.push("cut 0".into());
    }
    let mut given = vec![];
    for t in 0..=end {
        match (known(t - 1), known(t)) {
            (false, true) => {
                said.push(format!("begins {t}"));
                given = lines.iter().map(|l| level(l, t)).collect();
            }
            (true, false) => said.push(format!("cut {t}")),
            (true, true) => {
                let mut changed = 0;
                for (k, l) in lines.iter().enumerate() {
                    let now = level(l, t);
                    // Held for as long, or cut before the recording shows it wasn't.
                    let mut on = (t..t + least).take_while(|&u| known(u));
                    if now != given[k] && level(l, t - 1) != now && on.all(|u| level(l, u) == now) {
                        given[k] = now;
                        changed |= 1 << k;
                    }
                }
                let after: u64 = (given.iter().enumerate())
                    .map(|(k, &l)| u64::from(l) << k)
                    .sum();
                if changed != 0 {
                    said.push(format!("edge {t}: {}", after << 4 | changed));
                }
            }
            _ => {}
        }
    }
    said
}

/// What `Tells` is told of `lines`, `most` ticks a read, behind a `least` of so many ticks. It goes
/// on from a checkpoint after each step that took any where `restored`.
fn told_behind(lines: &[common::Line], least: u64, most: usize, restored: bool) -> Vec<String> {
    let mut h = Host::default();
    let input = InputSpec::Wire {
        source: Box::new(Lines {
            lines: lines.to_vec(),
            most,
        }),
        local: None,
    };
    let tells = Factory::edges::<Tells>();
    let a = h.add(name("tells"), tells, input, &at_least(least), all());
    let a = a.unwrap();
    let (mut steps, mut last) = (0, Tick::MIN);
    while h.step().unwrap() {
        steps += 1;
        assert!(steps < 2_000, "it goes nowhere");
        // A checkpoint holds nothing of a change still to be judged, which is read again.
        if restored && h.consumed(a) > last {
            last = h.consumed(a);
            let cut = h.checkpoint(a).unwrap();
            h.restore(&cut).unwrap();
        }
    }
    assert_eq!((h.stopped(a), h.finished(a)), (None, Some(lines[0].end)));
    said(&h, a)
}

#[test]
fn a_decoder_is_given_no_pulse_too_short() {
    let mut r = fastrand::Rng::with_seed(23);
    let (mut fewer, mut same) = (0, 0);
    for case in 0..400 {
        let end = r.i64(20..200);
        let odds = [20, 60, 128][r.usize(..3)];
        let lines: Vec<common::Line> = (0..2)
            .map(|_| {
                let mut gaps: Vec<(Tick, Tick)> = vec![];
                let mut at = r.i64(1..60);
                while at < end - 2 && r.u8(..) < 120 {
                    let to = (at + r.i64(1..30)).min(end - 1);
                    gaps.push((at, to));
                    at = to + r.i64(1..60);
                }
                let ends = |t: Tick| gaps.iter().any(|g| g.0 == t || g.1 == t);
                let edges = (1..end).filter(|&t| r.u8(..) < odds && !ends(t));
                line(edges.collect::<Vec<_>>(), &gaps, end)
            })
            .collect();
        let without = told(&lines);
        for least in [0, 1, 2, 3, 7, 40, 1_000] {
            let want = told_steady(&lines, least);
            if least < 2 {
                assert_eq!(want, without, "no pulse is that short");
            }
            fewer += usize::from(want.len() < without.len());
            same += usize::from(want == without);
            for (most, restored) in READS.into_iter().flat_map(|n| [(n, false), (n, true)]) {
                assert_eq!(
                    told_behind(&lines, least as u64, most, restored),
                    want,
                    "case {case}, {least} at least, {most} at a time, restored {restored}: {:?}",
                    lines_text(&lines)
                );
            }
        }
    }
    assert!(
        fewer > 1_000 && same > 800,
        "{fewer} fewer, {same} the same"
    );
}

/// Says line 0's level at an edge and so many ticks after it, where its frame ends: between two
/// edges, and maybe inside a pulse it isn't given.
struct Later;

impl WireDecoder for Later {
    type State = ();
    type Frame<'a> = (Tick, u64);

    fn definition() -> Definition {
        Tells::definition()
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<Self::Frame<'_>, Stop> {
        let e = wire.next()?;
        let later = wire.level_at(0, e.at + 4)?;
        Ok((e.at, u64::from(e.after(0)) | u64::from(later) << 1))
    }

    fn take(&self, (): &mut (), (at, levels): Self::Frame<'_>, out: &mut Out<'_>) {
        let mut item = out.item(FRAME, at);
        item.set(V, Val::Word(levels));
        item.close(at);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) {}
}

#[test]
fn a_decoder_goes_on_from_inside_a_pulse_it_is_not_given() {
    let mut r = fastrand::Rng::with_seed(31);
    let mut inside = 0;
    for case in 0..300 {
        let end = r.i64(50..400);
        let edges = (1..end).filter(|_| r.u8(..) < 50).collect::<Vec<_>>();
        let of = line(edges, &[], end);
        let mut run = |most, restored| {
            let mut h = Host::default();
            let lines = vec![of.clone(), line([], &[], end)];
            let source = Box::new(Lines { lines, most });
            let input = InputSpec::Wire {
                source,
                local: None,
            };
            let later = Factory::frames::<Later>();
            let a = h.add(name("later"), later, input, &at_least(3), all());
            let (a, mut last) = (a.unwrap(), Tick::MIN);
            while h.step().unwrap() {
                let at = h.consumed(a);
                if restored && at > last && h.finished(a).is_none() {
                    last = at;
                    let cut = h.checkpoint(a).unwrap();
                    h.restore(&cut).unwrap();
                    let short = |w: &[Tick]| w[0] < at && at < w[1] && w[1] - w[0] < 3;
                    inside += usize::from(of.edges.windows(2).any(short));
                }
            }
            said(&h, a)
        };
        let whole = run(1 << 20, false);
        for most in [3, 5, 17] {
            assert_eq!(run(most, true), whole, "case {case}, {most} at a time");
        }
    }
    assert!(inside > 100, "{inside}");
}

#[test]
fn a_pulse_is_short_by_what_the_recording_shows_of_it() {
    let one = |edges: &[Tick], gaps: &[(Tick, Tick)]| {
        let of = line(edges.iter().copied(), gaps, 100);
        let told = told_behind(&[of, line([], &[], 100)], 5, 50, false);
        let edges = told.iter().filter_map(|t| t.strip_prefix("edge "));
        edges.map(str::to_owned).collect::<Vec<_>>()
    };
    let (up, down) = (|t: Tick| format!("{t}: 17"), |t: Tick| format!("{t}: 1"));
    assert_eq!(one(&[20, 24], &[]), [""; 0], "4 ticks");
    assert_eq!(one(&[20, 25], &[]), [up(20), down(25)], "5 ticks");
    let bounces = one(&[20, 22, 23, 26, 27, 60, 61, 63], &[]);
    assert_eq!(bounces, [up(27), down(63)], "from where it holds");
    let twice = one(&[20, 40, 41, 60], &[]);
    assert_eq!(twice, [up(20), down(60)], "low for a tick");
    // What a gap or the recording's end cuts may have gone on.
    assert_eq!(one(&[20, 60, 97], &[]), [up(20), down(60), up(97)]);
    assert_eq!(one(&[38], &[(40, 50)]), [up(38)]);
    assert_eq!(one(&[51], &[(40, 50)]), [up(51)], "low from a gap's end");
}

#[test]
fn a_time_is_held_as_the_fewest_ticks_that_last_as_long() {
    // 32 MHz.
    let tick = TickLength {
        num: 1,
        den: 32_000_000,
    };
    let held = |t: &str| {
        let mut h = Host::default();
        let on = common::on_wire(common::Nothing(vec![true; 2], Some(tick)));
        let given = [(PULSE_AT_LEAST, Setting::Name(t.to_owned().into()))];
        let a = h.add(name("a"), Factory::edges::<Tells>(), on, &given, vec![]);
        let settings = h.settings(a.unwrap()).clone();
        let own = Tells::definition().settings.len();
        settings.time(SettingId(own as u16))
    };
    let of = ["0 ns", "20 ns", "31.25 ns", "31.251 ns", "40 ns", "62.5 ns"];
    assert_eq!(of.map(held), [0, 1, 1, 2, 2, 2].map(Ok));
}

#[test]
fn only_a_decoder_of_the_wire_that_leaves_short_pulses_to_the_host_has_its_setting() {
    let has = |f: &Factory| (f.definition().settings.iter()).any(|s| s.name == PULSE_AT_LEAST);
    assert!(has(&Factory::edges::<Tells>()) && has(&Factory::frames::<TellsFrames>()));
    let itself = Tells::definition().judging_pulses();
    assert!(!has(&defined(itself, Factory::edges::<Tells>())));
    let mut h = Host::default();
    let two = |n| common::on_wire(common::Nothing(vec![true; 2], n));
    let a = h.add(
        name("a"),
        Factory::edges::<Tells>(),
        two(None),
        &at_least(9),
        vec![],
    );
    assert!(matches!(a, Err(BindError::NoTick(_))), "{a:?}");
    let up = common::on_wire(common::Nothing(vec![true], None));
    let w = common::swallow(&mut h, "w", common::toy(), up, &[]).unwrap();
    let input = UpstreamDecl::new("in", Mode::Whole).with_kinds(["frame"]);
    let def = common::stacked("s", common::toy_schema(), input);
    let s = common::swallow(&mut h, "s", def, InputSpec::Upstream(w), &at_least(9));
    assert!(matches!(s, Err(BindError::UnknownSetting(_))), "{s:?}");
}

// ---- Binding and checkpoints ---------------------------------------------------------------------

#[test]
fn what_a_decoder_is_bound_to_is_what_it_reads() {
    let mut h = Host::default();
    let two = || vec![clock(4, &[])];
    let w = wire(&mut h, Factory::frames::<Wrongs>(), two(), 1, 99).unwrap();

    let odd = Wrongs::definition().with_inputs([UpstreamDecl::new("in", Mode::Whole)]);
    let e = on(&mut h, w, "a", defined(odd, Factory::frames::<Wrongs>()), 0);
    assert_eq!(e, Err(BindError::WrongInput), "a wire decoder stacked");

    let mut other = Host::default();
    let e = wire(
        &mut other,
        defined(Wrongs::definition(), Factory::items::<Counts>()),
        two(),
        1,
        0,
    );
    assert_eq!(e, Err(BindError::WrongInput), "a stacked one on the wire");

    let lines = |n: usize| vec![clock(4, &[]); n];
    let wide = |n: usize| {
        let ports = (0..n).map(|k| PortDecl::new(format!("d{k}")));
        definition("wide", &[]).with_ports(ports.collect::<Vec<_>>())
    };
    let mut bus = Host::default();
    let e = wire(
        &mut bus,
        defined(wide(65), Factory::frames::<Wrongs>()),
        lines(65),
        1,
        99,
    );
    assert_eq!(e, Err(BindError::TooManyLines(65)));
    let a = wire(
        &mut bus,
        defined(wide(LINES_AT_MOST), Factory::frames::<Wrongs>()),
        lines(64),
        1,
        99,
    );
    run_all(&mut bus);
    assert_eq!(bus.store(a.unwrap()).items().len(), 4);
}

/// Keeps bits as if they were a number.
struct Shifts;

impl WireDecoder for Shifts {
    type State = Kept;
    type Frame<'a> = Tick;

    fn definition() -> Definition {
        definition("shifts", &["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) -> Kept {
        Kept { last: 1 }
    }

    fn read(&self, _: &Kept, wire: &mut Wire<'_>) -> Result<Tick, Stop> {
        Ok(wire.next()?.at)
    }

    fn take(&self, kept: &mut Kept, at: Tick, out: &mut Out<'_>) {
        kept.last = kept.last << 1 | 1;
        out.item(FRAME, at).close(at);
    }

    fn cut(&self, _: &mut Kept, _: Cut, _: &mut Out<'_>) {}
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    last: u64,
}

#[test]
fn a_state_that_would_not_be_read_back_is_told_where_a_checkpoint_is_taken() {
    let mut h = Host::default();
    let lines = vec![clock(100, &[])];
    let a = wire(&mut h, Factory::frames::<Shifts>(), lines, 1, 0).unwrap();
    h.run_until(|h| h.consumed(a) > 100).unwrap();
    h.checkpoint(a).unwrap();
    #[cfg(feature = "record")]
    h.checkpoint_data(a).unwrap();
    h.run_until(|h| h.consumed(a) > 700).unwrap();
    let told = |e: Option<CheckpointError>| {
        let Some(CheckpointError::State { analysis, why }) = e else {
            panic!("{e:?}");
        };
        assert!(
            analysis == "wire" && why.contains("`last`") && why.contains("`Raw`"),
            "{why}"
        );
    };
    told(h.checkpoint(a).err());
    #[cfg(feature = "record")]
    told(h.checkpoint_data(a).err());
    run_all(&mut h);
    assert_eq!(h.finished(a), Some(1010), "it goes on");
}

/// A checkpoint of `a`'s chain as it stands, and where records are built, the same from its data.
fn checkpoints(h: &Host, a: AnalysisId) -> Vec<Checkpoint> {
    let kept = h.checkpoint(a).unwrap();
    #[cfg(feature = "record")]
    {
        let (consumed, edges, data) = h.checkpoint_data(a).unwrap();
        let read = h.checkpoint_from_data(a, consumed, edges, &data);
        vec![kept, read.unwrap()]
    }
    #[cfg(not(feature = "record"))]
    vec![kept]
}

/// Holds on to its first edge, and gives an item there again once it has given others.
struct Repeats;

impl EdgeDecoder for Repeats {
    type State = Option<(Tick, u32)>;

    fn definition() -> Definition {
        definition("repeats", &["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) -> Self::State {
        None
    }

    fn edge(&self, state: &mut Self::State, e: &Edge, out: &mut Out<'_>) {
        let (first, n) = state.get_or_insert((e.at, 0));
        *n += 1;
        let anchor = if *n == 20 { *first } else { e.at };
        out.anchored(FRAME, *first, anchor).close(e.at);
    }

    fn cut(&self, _: &mut Self::State, _: Cut, _: &mut Out<'_>) -> Option<Tick> {
        None
    }

    fn holds(&self, state: &Self::State) -> Option<Tick> {
        state.map(|s| s.0)
    }
}

#[test]
fn an_id_given_before_a_checkpoint_is_known_after_it() {
    let mut h = Host::default();
    let repeats = Factory::edges::<Repeats>();
    let lines = vec![clock(40, &[])];
    let a = wire(&mut h, repeats, lines, 1, 0).unwrap();
    h.run_until(|h| h.consumed(a) >= 100).unwrap();
    let cuts = checkpoints(&h, a);
    run_all(&mut h);
    let twice = |s: &escapement_tickwave_decode::StoppedAt| {
        let (id, why) = (frame(10), ItemFault::IdTwice);
        s.why == StopReason::Item { id, why }
    };
    assert!(h.stopped(a).is_some_and(twice));
    for cut in cuts {
        h.restore(&cut).unwrap();
        assert_eq!(h.stopped(a), None);
        run_all(&mut h);
        assert!(h.stopped(a).is_some_and(twice), "{:?}", h.stopped(a));
    }
}

/// Gives an item from each edge to 35 ticks on.
struct Reaches;

impl WireDecoder for Reaches {
    type State = ();
    type Frame<'a> = Tick;

    fn definition() -> Definition {
        definition("reaches", &["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<Tick, Stop> {
        Ok(wire.next()?.at)
    }

    fn take(&self, (): &mut (), at: Tick, out: &mut Out<'_>) {
        out.item(FRAME, at).close(at + 35);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) {}
}

#[test]
fn a_checkpoint_holds_what_ends_past_the_input_it_took() {
    let mut h = Host::default();
    let input = InputSpec::Wire {
        source: Box::new(Lines {
            lines: vec![clock(40, &[])],
            most: 1,
        }),
        local: None,
    };
    // No view keeps anything.
    let reaches = Factory::frames::<Reaches>();
    let a = h.add(name("wire"), reaches, input, &[], vec![]).unwrap();
    h.run_until(|h| h.consumed(a) >= 200).unwrap();
    let at = h.consumed(a);
    let cuts = checkpoints(&h, a);
    run_all(&mut h);
    assert!(h.store(a).items().is_empty(), "it keeps none of them");
    for cut in cuts {
        let window = over(at + 1, at + 5);
        let d = h.derive_from(a, window, &cut).unwrap();
        h.run_until(|h| h.window_settled(d.window)).unwrap();
        let items = h.window_run(d.window, a).unwrap().store().items();
        let there: Vec<Tick> = (items.values())
            .filter(|i| i.start < window.end)
            .map(|i| i.start)
            .collect();
        assert_eq!(there, [170, 180, 190, 200]);
    }
}

/// As above, of the checkpoints the host keeps, for a window that starts past the input's end.
#[test]
fn a_window_past_the_inputs_end_holds_what_ends_in_it() {
    let mut h = Host::default();
    let input = InputSpec::Wire {
        source: Box::new(Lines {
            lines: vec![clock(40, &[])],
            most: 1,
        }),
        local: None,
    };
    let reaches = Factory::frames::<Reaches>();
    let a = h.add(name("wire"), reaches, input, &[], vec![]).unwrap();
    h.keep_checkpoints(a, Keeping::new(1, usize::MAX)).unwrap();
    run_all(&mut h);
    let end = h.finished(a).unwrap();
    let window = over(end + 1, end + 5);
    let d = h.derive(a, window).unwrap();
    assert!(!d.provisional);
    h.run_until(|h| h.window_settled(d.window)).unwrap();
    let items = h.window_run(d.window, a).unwrap().store().items();
    let there = items.values().filter(|i| i.start < window.end);
    assert!(there.count() > 0, "none of what ends past {end}");
}

#[cfg(feature = "record")]
#[test]
fn a_checkpoint_kept_as_data_says_where_its_input_stands_once() {
    let mut h = Host::default();
    let lines = vec![clock(100, &[])];
    let a = wire(&mut h, Factory::frames::<Wrongs>(), lines, 3, 99).unwrap();
    h.run_until(|h| h.consumed(a) > 300).unwrap();
    let (consumed, edges, data) = h.checkpoint_data(a).unwrap();
    assert!(h.checkpoint_from_data(a, consumed, edges, &data).is_ok());
    let e = h.checkpoint_from_data(a, consumed + 10, edges, &data);
    assert!(matches!(e.err(), Some(CheckpointError::Broken(_))));
    // In a stretch by one half of the bytes, and past the input's end by the other.
    let mut two = data.clone();
    assert_eq!(two.analyses[0].decoder[0], 1);
    two.analyses[0].decoder[0] = 3;
    let e = h.checkpoint_from_data(a, consumed, edges, &two);
    assert!(matches!(
        e.err(),
        Some(CheckpointError::Broken(_) | CheckpointError::State { .. })
    ));
    let mut twice = data.clone();
    let id = twice.analyses[0].recent.first().cloned().unwrap();
    twice.analyses[0].recent.push(id);
    let e = h.checkpoint_from_data(a, consumed, edges, &twice);
    assert!(matches!(e.err(), Some(CheckpointError::Broken(_))));
}

/// An item that a file gives is held to the schema and to its own times, as one a decoder gives is.
#[cfg(feature = "record")]
#[test]
fn an_item_read_back_as_data_is_held_to_its_schema() {
    use escapement_tickwave_view::format::decode_record as rec;
    let mut h = Host::default();
    let lines = vec![clock(100, &[])];
    let a = wire(&mut h, Factory::frames::<Wrongs>(), lines, 3, 99).unwrap();
    h.run_until(|h| h.consumed(a) > 300).unwrap();
    let (consumed, edges, data) = h.checkpoint_data(a).unwrap();
    let id = |kind: KindId, anchor| rec::Id {
        anchor,
        kind: kind.0,
        disc: 0,
    };
    let field = |field: FieldId, value, end| rec::Field {
        field: field.0,
        value,
        span: Some((consumed, end)),
        driver: Some(0),
    };
    let (bits, value) = (8, 7);
    let end = consumed + 10;
    let whole = rec::Item {
        id: id(FRAME, consumed + 1),
        start: consumed,
        parent: None,
        state: rec::ItemState::Closed {
            end,
            cause: Some(0),
        },
        fields: vec![field(V, rec::Value::Word { bits, value }, end)],
        links: vec![],
    };
    type Change<'a> = &'a dyn Fn(&mut rec::Item);
    let taken = |change: Change<'_>| {
        let (mut item, mut data) = (whole.clone(), data.clone());
        change(&mut item);
        data.analyses[0].items.push(item);
        h.checkpoint_from_data(a, consumed, edges, &data)
    };
    assert!(taken(&|_| {}).is_ok());
    let link = |link, to| rec::Link {
        link,
        upstream: false,
        id: id(to, 10),
    };
    let ends = |end, cause| rec::ItemState::Closed { end, cause };
    let breaks: [(&str, Change<'_>); 14] = [
        ("anchor", &|i| i.id.anchor = consumed - 1),
        ("no kind", &|i| i.id.kind = 9),
        ("for parent", &|i| i.parent = Some(id(CHILD, 10))),
        ("no field", &|i| i.fields[0].field = 9),
        ("set before", &|i| i.fields.push(i.fields[0].clone())),
        ("does not take", &|i| {
            i.fields[0].value = rec::Value::Flag(true)
        }),
        // A value the field takes, spelt as wider than it is.
        ("does not take", &|i| {
            i.fields[0].value = rec::Value::Word { bits: 9, value }
        }),
        ("no role", &|i| i.fields[0].driver = Some(9)),
        ("starts before its item", &|i| {
            i.fields[0].span = Some((consumed - 1, end))
        }),
        ("no link", &|i| i.links.push(link(9, FRAME))),
        ("link", &|i| i.links.push(link(0, CHILD))),
        ("no cause", &|i| i.state = ends(end, Some(9))),
        ("ends before what it holds", &|i| {
            i.state = ends(end - 1, None)
        }),
        ("end before its start", &|i| {
            i.fields.clear();
            i.state = ends(consumed - 1, None);
        }),
    ];
    for (why, change) in breaks {
        let Some(CheckpointError::Broken(said)) = taken(change).err() else {
            panic!("{why}");
        };
        assert!(said.contains(why), "{why}: {said}");
    }
}

/// A run's state never says that its input ended while the run goes on, but a file may hold one that
/// does. It ends, and doesn't leave the host stepping for ever.
#[cfg(feature = "record")]
#[test]
fn a_state_whose_input_had_ended_ends() {
    let mut h = Host::default();
    let lines = vec![clock(100, &[])];
    let a = wire(&mut h, Factory::frames::<Wrongs>(), lines, 3, 99).unwrap();
    let (consumed, edges, mut data) = h.checkpoint_data(a).unwrap();
    // It stands at the start, from tick 0, having taken nothing. Then as ended at tick 2,000, which
    // is past where the input does.
    let bytes = &mut data.analyses[0].decoder;
    assert_eq!(bytes[..4], [0; 4]);
    bytes.splice(..3, [3, 0xC0, 0x3E]);
    let cut = h.checkpoint_from_data(a, consumed, edges, &data).unwrap();
    h.restore(&cut).unwrap();
    let steps = (0..1_000).take_while(|_| h.step().unwrap()).count();
    assert!(steps < 1_000);
    assert_eq!((h.finished(a), h.stopped(a)), (Some(2_000), None));
}
