//! The checks for a decoder's own tests: a sound decoder passes them all, and each finds a mistake
//! that the host can't see.

mod common;

use common::*;
use escapement_tickwave_decode::testing::{Checks, Failed, Layer, Line, Wires};
use escapement_tickwave_decode::{
    Bound, Cut, Definition, Factory, FieldType, Got, KindDecl, Mode, Out, PortDecl, Refusal,
    Schema, Span, StackedDecoder, Status, Stop, Tick, UpstreamDecl, Val, Wire, WireDecoder, field,
};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

const SOUND: u8 = 0;
const KEEPS_OUTSIDE: u8 = 1;
const LEAVES_OUT: u8 = 2;
const CLAIMS_AT_A_CUT: u8 = 3;
const CARRIES_OVER: u8 = 4;
const READS_ANOTHER_LINE: u8 = 5;
const READS_IT_AT_THE_RISE: u8 = 6;
const WAITS_FOR_ANOTHER_LINE: u8 = 7;

/// The line another decoder has, past the two of this one.
const ANOTHER: u8 = 2;
/// Its second port, which may be left out.
const GATE: u8 = 1;

/// Gives a pulse as its length, and which of three it is since the input began. It gives only those
/// that begin while its gate is high, where that has a channel.
struct Pulses<const MISTAKE: u8> {
    gated: bool,
    kept: Mutex<u64>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Counted {
    n: u64,
    #[serde(skip)]
    skipped: u64,
}

struct Pulse {
    rise: Tick,
    fall: Tick,
    /// What the input ended for first.
    cut: Option<Cut>,
    other: bool,
}

fn schema() -> Schema {
    let fields = vec![field("n", word()), field("long", word())];
    Schema::new(vec![KindDecl::new("pulse").with_fields(fields)]).with_causes(["cut"])
}

fn word() -> FieldType {
    FieldType::Word { bits: 64 }
}

impl<const MISTAKE: u8> WireDecoder for Pulses<MISTAKE> {
    type State = Counted;
    type Frame<'a> = Pulse;

    fn definition() -> Definition {
        let mut gate = PortDecl::new("gate");
        gate.optional = true;
        Definition::new("pulses", 1, schema()).with_ports([PortDecl::new("line"), gate])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        Ok(Self {
            gated: b.port(GATE),
            kept: Mutex::default(),
        })
    }

    fn start(&self, _: Option<Tick>) -> Counted {
        Counted::default()
    }

    fn read(&self, _: &Counted, wire: &mut Wire<'_>) -> Result<Pulse, Stop> {
        let rise = match (self.gated, MISTAKE) {
            (true, _) => wire.find(|e| e.rose(0) && e.after(GATE))?,
            (_, WAITS_FOR_ANOTHER_LINE) => wire.find(|e| e.rose(0) || e.rose(ANOTHER))?,
            _ => wire.rise(0)?,
        };
        let (rise, at_the_rise) = (rise.at, rise.after(ANOTHER));
        let (fall, cut) = match wire.fall(0) {
            Ok(e) => (e.at, None),
            Err(stop) => match stop.cut() {
                Some(c) if c.at > rise => (c.at, Some(c)),
                _ => return Err(stop),
            },
        };
        let other = match MISTAKE {
            READS_ANOTHER_LINE => wire.high(ANOTHER),
            READS_IT_AT_THE_RISE => at_the_rise,
            _ => false,
        };
        Ok(Pulse {
            rise,
            fall,
            cut,
            other,
        })
    }

    fn take(&self, state: &mut Counted, p: Pulse, out: &mut Out<'_>) {
        let mut kept = self.kept.lock().unwrap();
        let n = match MISTAKE {
            KEEPS_OUTSIDE => &mut *kept,
            LEAVES_OUT => &mut state.skipped,
            _ => &mut state.n,
        };
        *n = (*n + 1) % 3;
        let mut item = out.item(FRAME, p.rise);
        item.set(V, Val::Word(*n + 8 * u64::from(p.other)));
        item.set(N, Val::Word((p.fall - p.rise) as u64));
        match p.cut {
            Some(c) if MISTAKE != CLAIMS_AT_A_CUT => item.cut(p.fall, Status::Complete, c.by),
            _ => item.close(p.fall),
        };
    }

    fn cut(&self, state: &mut Counted, _: Cut, _: &mut Out<'_>) {
        if MISTAKE != CARRIES_OVER {
            *state = Counted::default();
        }
    }
}

/// Counts the pulses it's given, and forgets at a cut, or not.
struct Counts<const FORGETS: bool>;

impl<const FORGETS: bool> StackedDecoder for Counts<FORGETS> {
    type State = u64;

    fn definition() -> Definition {
        let kind = KindDecl::new("pulse").with_fields(vec![field("n", word())]);
        Definition::new("counts", 1, Schema::new(vec![kind])).with_inputs([UpstreamDecl::new(
            "in",
            Mode::Whole,
        )
        .with_kinds(["pulse"])])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) -> u64 {
        0
    }

    fn take(&self, n: &mut u64, item: &Got<'_>, out: &mut Out<'_>) {
        *n += 1;
        let end = item.end().unwrap_or(item.start());
        let mut counted = out.item(FRAME, item.start());
        counted.set(V, Val::Word(*n));
        match item.cut() {
            Some(by) => counted.cut(end, Status::Complete, by),
            None => counted.close(end),
        };
    }

    fn cut(&self, n: &mut u64, _: Cut, _: Tick, _: &mut Out<'_>) {
        if FORGETS {
            *n = 0;
        }
    }
}

/// Forty pulses of every length from 3 to 9 ticks, one of them lost in a gap, and a gate that's high
/// for half of them.
fn pulses() -> Wires {
    let edges = (0..40).flat_map(|k| [20 * k + 10, 20 * k + 13 + k % 7]);
    let line = Line {
        initial: false,
        edges: edges.collect(),
        gaps: vec![span(402, 418)],
    };
    let gate = Line {
        edges: vec![105, 305, 505, 705],
        ..Line::default()
    };
    Wires {
        lines: vec![line, gate],
        end: 1_000,
        reversed: false,
    }
}

fn span(start: Tick, end: Tick) -> Span {
    Span { start, end }
}

/// Those with a mistake have no gate.
fn of<const MISTAKE: u8>() -> Checks {
    Checks::new(Factory::frames::<Pulses<MISTAKE>>(), &[]).without([GATE])
}

fn stack<const FORGETS: bool>() -> Checks {
    let layer = |factory, on| Layer {
        factory,
        settings: vec![],
        on,
    };
    Checks::stack(vec![
        layer(Factory::frames::<Pulses<SOUND>>(), None),
        layer(Factory::items::<Counts<FORGETS>>(), Some(0)),
    ])
    .without([GATE])
}

#[test]
fn a_sound_decoder_passes_every_check_however_few_edges_it_is_given() {
    for most in [1, 2, 7, 60] {
        let checks = of::<SOUND>().reading(most);
        assert_eq!(checks.pass(&pulses()).unwrap()[0].len(), 39);
        checks.all(&pulses()).unwrap();
        stack::<true>().reading(most).all(&pulses()).unwrap();
    }
}

#[test]
fn a_decoder_is_checked_with_a_port_and_without_it() {
    let gated = Checks::new(Factory::frames::<Pulses<SOUND>>(), &[]);
    // The gate's own changes are no pulses, and half of the pulses come while it's low.
    assert_eq!(gated.pass(&pulses()).unwrap()[0].len(), 20);
    gated.all(&pulses()).unwrap();
    let no_line = gated.clone().without([0]).pass(&pulses()).unwrap_err();
    assert_eq!(no_line.to_string(), "port line needs a channel");
}

/// Which checks `checks` fails, and what each says.
fn fails(checks: &Checks) -> Vec<(&'static str, String)> {
    let on = &pulses();
    let windows = [span(300, 400), span(700, 800)];
    let gaps = [span(215, 230), span(612, 640)];
    let all: [(&str, Result<(), Failed>); 5] = [
        ("restored", checks.restored(on, 1)),
        ("windows", checks.windows(on, &windows)),
        ("ended early", checks.ended_early(on, &[211, 212, 600])),
        ("after a gap", checks.after_a_gap(on, &gaps)),
        ("undeclared", checks.undeclared(on)),
    ];
    (all.into_iter())
        .filter_map(|(what, held)| Some((what, held.err()?.to_string())))
        .collect()
}

#[test]
fn each_mistake_the_host_cannot_see_fails_a_check() {
    let what = |checks: Checks| -> Vec<&str> { fails(&checks).iter().map(|f| f.0).collect() };
    assert_eq!(what(of::<SOUND>()), [""; 0]);
    assert_eq!(
        what(of::<KEEPS_OUTSIDE>()),
        ["restored", "windows", "after a gap"]
    );
    assert_eq!(what(of::<LEAVES_OUT>()), ["restored", "windows"]);
    assert_eq!(what(of::<CLAIMS_AT_A_CUT>()), ["ended early"]);
    assert_eq!(what(of::<CARRIES_OVER>()), ["after a gap"]);
    assert_eq!(what(of::<READS_ANOTHER_LINE>()), ["undeclared"]);
    assert_eq!(what(of::<READS_IT_AT_THE_RISE>()), ["undeclared"]);
    assert_eq!(what(of::<WAITS_FOR_ANOTHER_LINE>()), ["undeclared"]);
    assert_eq!(what(stack::<false>()), ["after a gap"]);
}

#[test]
fn a_check_says_which_decoder_differs_and_where() {
    let says = &fails(&of::<CLAIMS_AT_A_CUT>())[0].1;
    let ended = "with its input ended at 211, pulses gives as whole Id { ";
    assert!(says.starts_with(ended), "{says}");
    let says = &fails(&stack::<false>())[0].1;
    let gap = "after a gap over Span { start: 215, end: 230 }, counts gives Item { ";
    assert!(says.starts_with(gap), "{says}");
}
