//! Wires for the decoder targets: lines built from a structured input, given through the host to each
//! reference decoder stack. A run must end without a panic and with no decoder stopped, since the host
//! stops one that breaks a rule.

use arbitrary::Arbitrary;
use escapement_tickwave_decode::contract::run::{Makes, edges, frames, items};
use escapement_tickwave_decode::{
    AnalysisId, Bound, Definition, Host, InputSpec, Observed, Setting, Source, SourceError, Span,
    Tick, TickLength, Time, Window,
};
use escapement_tickwave_decoders::{adiv5, cjtag, clock, jtag, jtagdp, sessions, swd, uart};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// One line: its level from tick 0, the steps between its edges, and its gaps, each an offset
/// from the last gap's end and a length.
#[derive(Arbitrary, Debug)]
pub struct LineIn {
    pub initial: bool,
    pub steps: Vec<u8>,
    pub gaps: Vec<(u8, u8)>,
}

#[derive(Arbitrary, Debug)]
pub struct Case {
    pub lines: Vec<LineIn>,
    pub end: u16,
    /// The ticks of observations a read gives; 0 for all there are.
    pub window: u16,
    pub local: Option<u16>,
    pub reversed: bool,
    pub setting: u8,
}

#[derive(Clone)]
struct Line {
    initial: bool,
    edges: Vec<Tick>,
    gaps: Vec<Span>,
}

impl Line {
    fn from(l: &LineIn) -> Self {
        let mut at = 0;
        let edges = (l.steps.iter())
            .map(|&s| {
                at += Tick::from(s) + 1;
                at
            })
            .collect();
        let mut after = 0;
        let gaps = (l.gaps.iter())
            .map(|&(off, len)| {
                let start = after + Tick::from(off);
                let end = start + Tick::from(len) + 1;
                after = end + 1;
                Span { start, end }
            })
            .collect();
        Self {
            initial: l.initial,
            edges,
            gaps,
        }
    }

    fn in_gap(&self, t: Tick) -> bool {
        self.gaps.iter().any(|g| g.start <= t && t < g.end)
    }

    /// Whether a gap ends at `t`: an edge there is part of the level it ends at, as a recording has
    /// it.
    fn found_at(&self, t: Tick) -> bool {
        self.gaps.iter().any(|g| g.end == t)
    }

    fn level_at(&self, t: Tick) -> Option<bool> {
        if t < 0 || self.in_gap(t) {
            return None;
        }
        let n = self.edges.partition_point(|&e| e <= t);
        Some(self.initial ^ (n % 2 == 1))
    }
}

/// The lines as a source, its observations at one tick in port order or in reverse, and the line
/// of port `without` not read.
#[derive(Clone)]
pub(crate) struct Wires {
    lines: Vec<Line>,
    end: Tick,
    reversed: bool,
    without: Option<u8>,
    /// The most ticks of its observations it gives a read, whatever it's asked for.
    most: usize,
}

impl Source for Wires {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        cancel: &AtomicBool,
    ) -> Result<Option<Window>, SourceError> {
        if cancel.load(Relaxed) {
            return Ok(None);
        }
        let mut w = Window::new(from, upto);
        let mut points = vec![];
        for (port, line) in self.lines.iter().enumerate() {
            let port = port as u8;
            if self.without == Some(port) {
                continue;
            }
            w.events.push(Observed::Start {
                port,
                level: line.level_at(from - 1).filter(|_| from - 1 < self.end),
            });
            let inside = |t: Tick| from <= t && t < upto && t < self.end;
            if inside(0) && !line.in_gap(0) {
                points.push((0, port, 0, Some(line.initial)));
            }
            for &e in &line.edges {
                if inside(e) && !line.in_gap(e) && !line.found_at(e) {
                    points.push((e, port, 1, line.level_at(e)));
                }
            }
            for g in &line.gaps {
                if inside(g.start) {
                    points.push((g.start, port, 2, None));
                }
                if inside(g.end) {
                    points.push((g.end, port, 0, line.level_at(g.end)));
                }
            }
            if from <= self.end && self.end < upto {
                points.push((self.end, port, 2, None));
            }
        }
        if self.reversed {
            points.sort_by_key(|&(at, port, what, _)| (at, std::cmp::Reverse(port), what));
        } else {
            points.sort_by_key(|&(at, port, what, _)| (at, port, what));
        }
        if let Some(t) = cut_at(&points, |p| p.0, most.min(self.most)) {
            points.retain(|p| p.0 < t);
            w.upto = t;
        }
        for (at, port, what, level) in points {
            w.events.push(match (what, level) {
                (0, Some(level)) => Observed::Known { at, port, level },
                (1, Some(level)) => Observed::Edge { at, port, level },
                _ => Observed::Unknown { at, port },
            });
        }
        w.end = (self.end < w.upto).then_some(self.end);
        Ok(Some(w))
    }

    fn binding(&self) -> escapement_tickwave_decode::Binding {
        // Each line's edges after their count.
        let lines = (self.lines.iter()).flat_map(|l| {
            [l.edges.len() as u64]
                .into_iter()
                .chain(l.edges.iter().map(|&e| e as u64))
        });
        escapement_tickwave_decode::Binding::new([self.end as u64].into_iter().chain(lines))
    }

    fn ports(&self) -> Vec<bool> {
        (0..self.lines.len())
            .map(|p| self.without != Some(p as u8))
            .collect()
    }

    /// Ticks of a nanosecond, so time settings bind.
    fn tick(&self) -> Option<TickLength> {
        Some(TickLength {
            num: 1,
            den: 1_000_000_000,
        })
    }
}

/// Where a window of `points`, sorted by tick, ends to hold at most `most` ticks of them and at
/// least one: at the first tick past them, or None where all fit.
fn cut_at<T>(points: &[T], tick: impl Fn(&T) -> Tick, most: usize) -> Option<Tick> {
    let (mut ticks, mut last) = (0, None);
    for t in points.iter().map(tick) {
        if last != Some(t) {
            if ticks == most.max(1) {
                return Some(t);
            }
            ticks += 1;
            last = Some(t);
        }
    }
    None
}

/// The first three of `lines` as a source, each low where there are fewer.
pub(crate) fn source(lines: &[LineIn], end: u16) -> Wires {
    let low = LineIn {
        initial: false,
        steps: vec![],
        gaps: vec![],
    };
    let lines = lines.iter().chain(std::iter::repeat(&low)).take(3);
    Wires {
        lines: lines.map(Line::from).collect(),
        end: Tick::from(end) + 1,
        reversed: false,
        without: None,
        most: usize::MAX,
    }
}

/// The case's wires for `ports` lines, giving as many ticks of observations a read as its window
/// says, from the local start it asks for.
fn wires(c: &Case, ports: usize, without: Option<u8>) -> InputSpec {
    let mut lines: Vec<Line> = c.lines.iter().take(ports).map(Line::from).collect();
    while lines.len() < ports {
        lines.push(Line {
            initial: false,
            edges: vec![],
            gaps: vec![],
        });
    }
    let source = Wires {
        lines,
        end: Tick::from(c.end) + 1,
        reversed: c.reversed,
        without,
        most: match c.window {
            0 => usize::MAX,
            n => n.into(),
        },
    };
    InputSpec::Wire {
        source: Box::new(source),
        local: c.local.map(Tick::from),
    }
}

/// How a stack's decoders are made: from the start; one of them from a state's bytes, for the
/// restore target; or from the start, their states after each step kept to give that target seeds.
pub enum Mode {
    Plain,
    /// Analysis `which`, counted in the order its stack adds them, made from `state` where those
    /// bytes restore. `made` says whether they did.
    Restore {
        which: usize,
        state: Arc<Vec<u8>>,
        made: Arc<AtomicBool>,
    },
    /// Every analysis's states, with its place in the stack.
    Capture(Captured),
}

/// The states decoders wrote, each with its decoder's place in the stack.
pub type Captured = Arc<Mutex<Vec<(usize, Vec<u8>)>>>;

/// Decoders in a host, each added after the one it reads.
struct Stack<'a> {
    host: Host,
    mode: &'a Mode,
    analyses: Vec<AnalysisId>,
    /// The places of those that read the wire, each of whose chain comes right after it.
    roots: Vec<usize>,
}

impl<'a> Stack<'a> {
    fn new(mode: &'a Mode) -> Self {
        Self {
            host: Host::default(),
            mode,
            analyses: vec![],
            roots: vec![],
        }
    }

    fn add(
        &mut self,
        definition: Arc<Definition>,
        input: InputSpec,
        makes: fn() -> Makes,
        settings: &[(&str, Setting)],
    ) -> AnalysisId {
        let k = self.analyses.len();
        if matches!(input, InputSpec::Wire { .. }) {
            self.roots.push(k);
        }
        let Makes {
            factory, restorer, ..
        } = makes();
        let factory = match self.mode {
            Mode::Restore { which, state, made } if *which == k => {
                let (state, made, from) = (state.clone(), made.clone(), makes().restorer);
                Box::new(move |b: &Bound, local| match from(b, &state) {
                    Ok(d) => {
                        made.store(true, Relaxed);
                        d
                    }
                    Err(_) => factory(b, local),
                })
            }
            _ => factory,
        };
        let all = vec![Span {
            start: Tick::MIN,
            end: Tick::MAX,
        }];
        let name = definition.name.clone();
        let a = (self.host).add(name, definition, input, factory, settings, all);
        let a = a.unwrap();
        self.host.set_restorer(a, restorer);
        self.analyses.push(a);
        a
    }

    /// Runs the host to the end, which must finish what it read with no decoder stopped, and none
    /// leaving an item open. A stack with a decoder restored from arbitrary bytes runs only where they
    /// restored, and only without a panic: a reader leaves out a chain whose decoder breaks a rule.
    fn run(self) {
        let mut h = self.host;
        match self.mode {
            Mode::Restore { made, .. } => {
                while made.load(Relaxed) && h.step().unwrap_or(false) {
                    // A state that restores may still be one no decoder wrote.
                    for &k in &self.roots {
                        let _ = h.checkpoint(self.analyses[k]);
                    }
                }
            }
            _ => {
                while h.step().unwrap_or_else(|why| panic!("refused: {why:?}")) {
                    let Mode::Capture(into) = self.mode else {
                        continue;
                    };
                    for &k in &self.roots {
                        if let Ok((.., state)) = h.checkpoint_data(self.analyses[k]) {
                            let states = state.analyses.into_iter().map(|a| a.decoder);
                            into.lock().unwrap().extend((k..).zip(states));
                        }
                    }
                }
                for a in self.analyses {
                    assert_eq!(h.stopped(a), None);
                    assert_eq!(h.left_open(a).1, 0, "items left open");
                    assert!(h.finished(a).is_some(), "an analysis did not finish");
                }
            }
        }
    }
}

/// The analyses `swd_with` adds, in order.
pub const SWD_STACK: usize = 5;

pub fn swd(c: &Case) {
    swd_with(c, &Mode::Plain)
}

/// SWD, ADIv5, MEM-AP and its sessions, and a clock on SWCLK.
pub fn swd_with(c: &Case, mode: &Mode) {
    let mut stack = Stack::new(mode);
    let settings = [
        swd::turnaround(c.setting % 4 + 1),
        swd::orundetect(c.setting & 4 != 0),
    ];
    let on = wires(c, 2, None);
    let s = stack.add(swd::definition(), on, edges::<swd::Swd>, &settings);
    let on = InputSpec::Upstream(s);
    let a = stack.add(adiv5::adi_definition(), on, items::<adiv5::Adi>, &[]);
    let on = InputSpec::Upstream(a);
    stack.add(adiv5::mem_definition(), on, items::<adiv5::Mem>, &[]);
    // SWD's sessions, and a clock on SWCLK, at times a case's short steps reach.
    let ns = |n: u8| Setting::Time(Time::ns(u64::from(n)));
    let settings = [("pause", ns(c.setting)), ("stretch", ns(c.setting % 8))];
    let (def, on) = (sessions::definition(), InputSpec::Upstream(s));
    stack.add(def, on, items::<sessions::Sessions>, &settings);
    let settings = [
        ("pause", ns(c.setting)),
        ("gap", ns(c.setting / 4)),
        ("share", Setting::Int(i64::from(c.setting % 4))),
    ];
    let (def, on) = (clock::definition(), wires(c, 1, None));
    stack.add(def, on, edges::<clock::Clock>, &settings);
    stack.run();
}

/// Chains a JTAG case is cut by: none, one TAP, a few short ones, and two with a 4-bit TAP
/// nearest TDO, which JTAG-DP and ADIv5 are stacked on.
const CHAINS: [&[u8]; 6] = [&[], &[1], &[2, 1], &[1, 1, 1], &[4], &[4, 1]];

/// The analyses `jtag_with` adds at most, in order.
pub const JTAG_STACK: usize = 3;

pub fn jtag(c: &Case) {
    jtag_with(c, &Mode::Plain)
}

/// JTAG, and on a chain whose TAP nearest TDO is 4 bits, JTAG-DP and ADIv5.
pub fn jtag_with(c: &Case, mode: &Mode) {
    let has_tdo = c.setting & 1 != 0;
    let edges = [
        jtag::TdoEdge::Rise,
        jtag::TdoEdge::Fall,
        jtag::TdoEdge::IrCapture,
    ];
    // Short chains, which random IR scans fit now and then.
    let chain = CHAINS[usize::from(c.setting >> 4) % CHAINS.len()];
    let settings = [
        jtag::tdo_edge(edges[usize::from(c.setting >> 1) % 3]),
        jtag::chain(chain),
    ];
    let mut stack = Stack::new(mode);
    let on = wires(c, 4, (!has_tdo).then_some(jtag::TDO));
    let j = stack.add(jtag::definition(), on, jtag::makes, &settings);
    if chain.first() == Some(&4) {
        let (def, on) = (jtagdp::definition(), InputSpec::Upstream(j));
        let dp = stack.add(def, on, items::<jtagdp::JtagDp>, &[]);
        let on = InputSpec::Upstream(dp);
        stack.add(adiv5::adi_definition(), on, items::<adiv5::Adi>, &[]);
    }
    stack.run();
}

/// The analyses `cjtag_with` adds, in order.
pub const CJTAG_STACK: usize = 2;

pub fn cjtag(c: &Case) {
    cjtag_with(c, &Mode::Plain)
}

/// cJTAG, and JTAG on it.
pub fn cjtag_with(c: &Case, mode: &Mode) {
    let settings = [
        cjtag::assume_qualified(c.setting & 1 != 0),
        cjtag::start_up(c.setting & 2 != 0),
    ];
    let mut stack = Stack::new(mode);
    let (def, on) = (cjtag::definition(), wires(c, 2, None));
    let k = stack.add(def, on, edges::<cjtag::Cjtag>, &settings);
    let on = InputSpec::Upstream(k);
    stack.add(jtag::definition(), on, jtag::makes, &[]);
    stack.run();
}

/// The analyses `uart_with` adds.
pub const UART_STACK: usize = 1;

pub fn uart(c: &Case) {
    uart_with(c, &Mode::Plain)
}

/// A UART of any format, at 1 to 9 ticks a bit or measured. A case's line starts at either level, so
/// it is read uninverted.
pub fn uart_with(c: &Case, mode: &Mode) {
    let digit = |place: u8, of: usize| usize::from(c.setting / place) % of;
    let choice = |of: &[&'static str], k: usize| Setting::Name(of[k].into());
    let rate = match digit(75, 4) {
        0 => ("measure", Setting::Flag(true)),
        k => (
            "baud",
            Setting::Int([300_000_000, 115_200_000, 1_000_000_000][k - 1]),
        ),
    };
    let settings = [
        rate,
        ("data", Setting::Int(5 + digit(1, 5) as i64)),
        (
            "parity",
            choice(&["none", "even", "odd", "mark", "space"], digit(5, 5)),
        ),
        ("stop", choice(&["1", "1.5", "2"], digit(25, 3))),
        // The order of lines against each other, which one line leaves free.
        ("msb_first", Setting::Flag(c.reversed)),
    ];
    let mut stack = Stack::new(mode);
    let (def, on) = (uart::definition(), wires(c, 1, None));
    stack.add(def, on, frames::<uart::Uart>, &settings);
    stack.run();
}
