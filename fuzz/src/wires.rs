//! Wires for the decoder targets: lines built from a structured input, given through the host to each
//! reference decoder stack. A run must end without a panic and with no decoder stopped, since the host
//! stops one that breaks a rule.

use arbitrary::Arbitrary;
use escapement_tickwave_decode::{
    AnalysisId, Factory, Host, InputSpec, Setting, Source, SourceError, Span, Tick, TickLength,
    Time, Window,
};
use escapement_tickwave_decoders::{
    adiv5, cjtag, clock, flash, i2c, jtag, jtagdp, sessions, smbus, spi, swd, uart,
};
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
    /// The most ticks a read gives of those at which something happens; 0 for all there are.
    pub window: u16,
    pub local: Option<u16>,
    pub reversed: bool,
    pub setting: u8,
}

#[derive(Clone)]
pub(crate) struct Line {
    pub initial: bool,
    pub edges: Vec<Tick>,
    pub gaps: Vec<Span>,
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

/// The lines as a source, which tells of a tick's ports in order or in reverse, and doesn't read the
/// line of the ports `without`.
#[derive(Clone)]
pub(crate) struct Wires {
    pub lines: Vec<Line>,
    pub end: Tick,
    pub reversed: bool,
    pub without: Vec<u8>,
    /// The most ticks it gives a read of those at which something happens, whatever it's asked for.
    pub most: usize,
}

impl Source for Wires {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        let read = |port| !self.without.contains(&port);
        let before = |(port, line): (u8, &Line)| {
            let level = line.level_at(from - 1).filter(|_| from - 1 < self.end);
            level.filter(|_| read(port))
        };
        w.begin(upto, (0..).zip(&self.lines).map(before));
        let mut points = vec![];
        for (port, line) in (0..).zip(&self.lines).filter(|&(port, _)| read(port)) {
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
            match (what, level) {
                (0, Some(level)) => w.found(at, port, level),
                (1, Some(level)) => w.change(at, port, level),
                _ => w.lost(at, port),
            }
        }
        w.end = (self.end < w.upto).then_some(self.end);
        Ok(())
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
            .map(|p| !self.without.contains(&(p as u8)))
            .collect()
    }

    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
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
        without: vec![],
        most: usize::MAX,
    }
}

/// The case's wires for `ports` lines, giving as many ticks a read as its window says, from the
/// local start it asks for.
pub(crate) fn wires(c: &Case, ports: usize, without: Vec<u8>) -> InputSpec {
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
        factory: Factory,
        input: InputSpec,
        settings: &[(&str, Setting)],
    ) -> AnalysisId {
        let k = self.analyses.len();
        if matches!(input, InputSpec::Wire { .. }) {
            self.roots.push(k);
        }
        let from = match self.mode {
            Mode::Restore { which, state, made } if *which == k => Some((state, made)),
            _ => None,
        };
        let makes = match from {
            Some((state, _)) => factory.clone().from_state(state.to_vec()),
            None => factory.clone(),
        };
        let all = vec![Span {
            start: Tick::MIN,
            end: Tick::MAX,
        }];
        let name = factory.definition().name.clone();
        let a = (self.host).add(name, makes, input, settings, all);
        let a = a.unwrap();
        if let Some((state, made)) = from {
            let restores = factory.restores(self.host.settings(a), state);
            made.store(restores.is_ok(), Relaxed);
        }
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
    let on = wires(c, 2, vec![]);
    let s = stack.add(swd::factory(), on, &settings);
    let on = InputSpec::Upstream(s);
    let a = stack.add(adiv5::adi_factory(), on, &[]);
    let on = InputSpec::Upstream(a);
    stack.add(adiv5::mem_factory(), on, &[]);
    // SWD's sessions, and a clock on SWCLK, at times a case's short steps reach.
    let ns = |n: u8| Setting::Time(Time::ns(u64::from(n)));
    let settings = [("pause", ns(c.setting)), ("stretch", ns(c.setting % 8))];
    let (factory, on) = (sessions::factory(), InputSpec::Upstream(s));
    stack.add(factory, on, &settings);
    let settings = [
        ("pause", ns(c.setting)),
        ("gap", ns(c.setting / 4)),
        ("share", Setting::Int(i64::from(c.setting % 4))),
    ];
    let (factory, on) = (clock::factory(), wires(c, 1, vec![]));
    stack.add(factory, on, &settings);
    stack.run();
}

/// Chains a JTAG case is cut by: none, one TAP, a few short ones, and two with a 4-bit TAP
/// nearest TDO, which JTAG-DP and ADIv5 are stacked on.
pub(crate) const CHAINS: [&[u8]; 6] = [&[], &[1], &[2, 1], &[1, 1, 1], &[4], &[4, 1]];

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
    let on = wires(c, 4, if has_tdo { vec![] } else { vec![jtag::TDO] });
    let j = stack.add(jtag::factory(), on, &settings);
    if chain.first() == Some(&4) {
        let (factory, on) = (jtagdp::factory(), InputSpec::Upstream(j));
        let dp = stack.add(factory, on, &[]);
        let on = InputSpec::Upstream(dp);
        stack.add(adiv5::adi_factory(), on, &[]);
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
    let (factory, on) = (cjtag::factory(), wires(c, 2, vec![]));
    let k = stack.add(factory, on, &settings);
    let on = InputSpec::Upstream(k);
    stack.add(jtag::factory(), on, &[]);
    stack.run();
}

/// The analyses `uart_with` adds.
pub const UART_STACK: usize = 1;

pub fn uart(c: &Case) {
    uart_with(c, &Mode::Plain)
}

/// A UART of any format, at 2 to 9 ticks a bit or measured. A case's line starts at either level, so
/// it is read uninverted.
pub fn uart_with(c: &Case, mode: &Mode) {
    let digit = |place: u8, of: usize| usize::from(c.setting / place) % of;
    let choice = |of: &[&'static str], k: usize| Setting::Name(of[k].into());
    let rate = match digit(75, 4) {
        0 => ("measure", Setting::Flag(true)),
        k => (
            "baud",
            Setting::Int([300_000_000, 115_200_000, 500_000_000][k - 1]),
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
    let (factory, on) = (uart::factory(), wires(c, 1, vec![]));
    stack.add(factory, on, &settings);
    stack.run();
}

/// The analyses `i2c_with` adds, in order.
pub const I2C_STACK: usize = 2;

pub fn i2c(c: &Case) {
    i2c_with(c, &Mode::Plain)
}

/// I2C, passing over pulses as short as a case's steps, or none, and SMBus on it. Its bus is free at
/// ticks a case can wait, and its time-outs are longer than any.
pub fn i2c_with(c: &Case, mode: &Mode) {
    let ns = |n: u8| Setting::Time(Time::ns(n.into()));
    let settings = [("pulse", ns(c.setting % 16)), ("held", ns(c.setting))];
    let mut stack = Stack::new(mode);
    let (factory, on) = (i2c::factory(), wires(c, 2, vec![]));
    let i = stack.add(factory, on, &settings);
    let pec = ["not said", "none", "listed", "all"][usize::from(c.setting >> 6)];
    let blocks = ["not said", "none", "listed"][usize::from(c.setting >> 4) % 3];
    let settings = [
        ("pec", Setting::Name(pec.into())),
        ("pec_devices", Setting::List((0..0x40).collect())),
        ("blocks", Setting::Name(blocks.into())),
        ("block_commands", Setting::List((0x2000..0x2100).collect())),
    ];
    stack.add(smbus::factory(), InputSpec::Upstream(i), &settings);
    stack.run();
}

/// The analyses `spi_with` adds.
pub const SPI_STACK: usize = 2;

pub fn spi(c: &Case) {
    spi_with(c, &Mode::Plain)
}

/// SPI on 2 data lines with a select and without, 4 and 8, in any mode, given or measured, and a serial
/// flash's commands on it.
pub fn spi_with(c: &Case, mode: &Mode) {
    let digit = |place: u8, of: usize| usize::from(c.setting / place) % of;
    let choice = |of: &[&'static str], k: usize| Setting::Name(of[k].into());
    let (together, bound) = (digit(5, 3), digit(15, 4));
    // Words that come on several lines are a whole number of clocks, and flash commands a byte.
    let bits = match (together, bound) {
        (1, _) => 8,
        (0, 0 | 1) => [8, 5, 16, 32][digit(60, 4)],
        _ => [8, 24, 16, 32][digit(60, 4)],
    };
    let settings = [
        (
            "mode",
            choice(&["measured", "0", "1", "2", "3"], digit(1, 5)),
        ),
        ("bits", Setting::Int(bits)),
        ("lsb_first", Setting::Flag(c.reversed)),
        (
            "together",
            choice(&["measured", "flash commands", "always"], together),
        ),
    ];
    let lines = [2, 2, 4, 8][bound];
    let mut without: Vec<u8> = (2 + lines..10).collect();
    if bound == 1 {
        without.push(spi::CS);
    }
    let mut stack = Stack::new(mode);
    let (factory, on) = (spi::factory(), wires(c, 10, without));
    let s = stack.add(factory, on, &settings);
    let settings = [
        (
            "address",
            choice(&["by the commands", "3 bytes", "4 bytes"], digit(1, 3)),
        ),
        ("page", Setting::Int([256, 1][digit(3, 2)])),
    ];
    stack.add(flash::factory(), InputSpec::Upstream(s), &settings);
    stack.run();
}
