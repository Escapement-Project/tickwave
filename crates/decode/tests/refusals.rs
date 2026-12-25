//! Decoders whose `bind` gives none: one that misreads a setting, and one that says it can't read
//! its input.

mod common;

use common::*;
use escapement_tickwave_decode::{
    AnalysisId, Bound, Breach, Cut, Definition, Edge, EdgeDecoder, Factory, Got, Host, InputSpec,
    KindDecl, Mode, Out, Refusal, Schema, Setting, SettingDecl, SettingId, Span, StackedDecoder,
    Stop, StopReason, Tick, UpstreamDecl, Wire, WireDecoder, name,
};

const TICKS: SettingId = SettingId(0);
const SHORT: &str = "a bit is 3 ticks long, and reading one takes 4, so capture faster";

fn definition_of(n: &'static str) -> Definition {
    Definition::new(n, 1, Schema::new(vec![KindDecl::new("item")]))
        .with_versions(1, 1)
        .with_settings(vec![SettingDecl::int("ticks", 1..=100, 10)])
}

/// Its setting, a whole number, which `MISREADS` asks for as a time. Under 4 it can't be read.
fn ticks<const MISREADS: bool>(b: &Bound) -> Result<i64, Refusal> {
    let ticks = match MISREADS {
        true => b.time(TICKS)?,
        false => b.int(TICKS)?,
    };
    match ticks {
        ..4 => Err(format!(
            "a bit is {ticks} ticks long, and reading one takes 4, so capture faster"
        ))?,
        _ => Ok(ticks),
    }
}

/// An item from each edge of its line, by frames.
struct Frames<const MISREADS: bool>(Tick);

impl<const MISREADS: bool> WireDecoder for Frames<MISREADS> {
    type State = ();
    type Frame<'a> = Tick;

    fn definition() -> Definition {
        definition_of("frames").with_ports(["line"])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        ticks::<MISREADS>(b).map(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<Tick, Stop> {
        Ok(wire.next()?.at)
    }

    fn take(&self, (): &mut (), at: Tick, out: &mut Out<'_>) {
        out.item(FRAME, at).close(at + self.0);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) {}
}

/// The same by edges, and the same of each item of another.
struct Each(Tick);

impl EdgeDecoder for Each {
    type State = ();

    fn definition() -> Definition {
        definition_of("edges").with_ports(["line"])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        ticks::<false>(b).map(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn edge(&self, (): &mut (), e: &Edge, out: &mut Out<'_>) {
        out.item(FRAME, e.at).close(e.at + self.0);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) -> Option<Tick> {
        None
    }

    fn holds(&self, (): &()) -> Option<Tick> {
        None
    }
}

impl StackedDecoder for Each {
    type State = ();

    fn definition() -> Definition {
        let input = UpstreamDecl::new("items", Mode::Whole).with_kinds(["item"]);
        definition_of("stacked").with_inputs([input])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        ticks::<false>(b).map(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn take(&self, (): &mut (), item: &Got<'_>, out: &mut Out<'_>) {
        out.item(FRAME, item.start()).close(item.start() + self.0);
    }

    fn cut(&self, (): &mut (), _: Cut, _: Tick, _: &mut Out<'_>) {}
}

fn line(gaps: Vec<Span>) -> InputSpec {
    let line = Line {
        initial: false,
        edges: (1..100).map(|k| 10 * k).collect(),
        gaps,
        end: 1_000,
    };
    on_wire(Few(line, 7))
}

fn add(h: &mut Host, n: &'static str, of: Factory, input: InputSpec, ticks: i64) -> AnalysisId {
    let given = [("ticks", Setting::Int(ticks))];
    h.add(name(n), of, input, &given, all()).unwrap()
}

fn stop(h: &Host, a: AnalysisId) -> Option<(Tick, StopReason)> {
    h.stopped(a).map(|s| (s.at, s.why.clone()))
}

fn unreadable() -> StopReason {
    StopReason::Broke(Breach::Unreadable(SHORT.into()))
}

fn run_all(h: &mut Host) {
    h.run_until(|_| false).unwrap();
}

#[test]
fn a_decoder_that_cannot_read_its_input_stops_where_that_begins() {
    let starts_lost = Span { start: 0, end: 55 };
    for gaps in [vec![], vec![starts_lost]] {
        for of in [Factory::frames::<Frames<false>>(), Factory::edges::<Each>()] {
            let mut h = Host::default();
            let w = add(&mut h, "wire", of, line(gaps.clone()), 3);
            let on = add(
                &mut h,
                "on",
                Factory::items::<Each>(),
                InputSpec::Upstream(w),
                9,
            );
            assert_eq!(stop(&h, w), None, "nothing was read yet");
            run_all(&mut h);
            assert_eq!(stop(&h, w), Some((0, unreadable())));
            assert_eq!(stop(&h, on), Some((0, StopReason::Upstream)));
            assert!(h.store(w).items().is_empty() && h.over(w) && h.over(on));
            assert_eq!(h.stopped(w).unwrap().why.to_string(), SHORT);

            // Bound so that it can, it decodes.
            h.rebind(w, &[("ticks", Setting::Int(4))]).unwrap();
            run_all(&mut h);
            assert_eq!((stop(&h, w), stop(&h, on)), (None, None));
            assert_eq!(h.finished(on), Some(1_000));
            assert!(h.store(on).items().len() > 90);
        }
    }
}

#[test]
fn one_stacked_stops_alone() {
    let mut h = Host::default();
    let w = add(&mut h, "wire", Factory::edges::<Each>(), line(vec![]), 4);
    let up = || InputSpec::Upstream(w);
    let bad = add(&mut h, "bad", Factory::items::<Each>(), up(), 3);
    let above = add(
        &mut h,
        "above",
        Factory::items::<Each>(),
        InputSpec::Upstream(bad),
        4,
    );
    let good = add(&mut h, "good", Factory::items::<Each>(), up(), 4);
    run_all(&mut h);
    assert_eq!(stop(&h, bad), Some((0, unreadable())));
    assert_eq!(stop(&h, above), Some((0, StopReason::Upstream)));
    assert_eq!((stop(&h, w), stop(&h, good)), (None, None));
    assert_eq!(h.store(good).items().len(), 99);
}

/// A window beside the pass and a checkpoint from before anything was read hold as they do for any
/// decoder that stops.
#[test]
fn its_windows_and_checkpoints_hold() {
    let mut h = Host::default();
    let of = Factory::frames::<Frames<false>>();
    let w = add(&mut h, "wire", of, line(vec![]), 3);
    let cut = h.checkpoint(w).unwrap();
    let span = Span {
        start: 400,
        end: 500,
    };
    for _ in 0..2 {
        let d = h.derive(w, span).unwrap().window;
        h.run_until(|h| h.window_settled(d)).unwrap();
        let run = h.window_run(d, w).unwrap();
        assert!(run.over() && run.store().items().is_empty());
        assert_eq!(run.stopped().unwrap().why, unreadable());
        h.retire(d);
        run_all(&mut h);
    }
    h.restore(&cut).unwrap();
    run_all(&mut h);
    assert_eq!(stop(&h, w), Some((0, unreadable())));
}

#[test]
fn a_setting_read_as_another_type_stops_its_decoder() {
    let mut h = Host::default();
    let of = Factory::frames::<Frames<true>>();
    let w = add(&mut h, "wire", of, line(vec![]), 50);
    run_all(&mut h);
    assert_eq!(stop(&h, w), Some((0, Breach::Misread(TICKS).into())));
    let says = h.stopped(w).unwrap().to_string();
    assert_eq!(says, "at tick 0, it reads setting 0 as what it isn't");
}
