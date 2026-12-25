//! What the decoder contract costs, as instructions and estimated cycles under Callgrind: by itself,
//! and in a host.
//!
//! - `uart_pass`: 4,000 bytes of text, every other line of it back to back and the rest spaced, read
//!   by a UART with no settings, with no host to check or keep what comes out. Its items are as
//!   `uart_session`'s are in the `decode` bench: per byte, a find, nine levels and an item of five
//!   fields and eight elements.
//! - `uart_host`: the UART over the same line, as a viewer's forward pass reads it: tallied, and its
//!   items kept or not.
//! - `bus_host`: 4,000 words read off a strobed bus of 16 lines, the levels taken together or a line
//!   at a time.
//! - `swd_host`: SWD over 2,000 transfers the same way, and with ADIv5 stacked on it: `adi`.
use std::hint::black_box;

use escapement_tickwave_bench::{swd_wires, uart_text};
use escapement_tickwave_decode::{
    Bound, Cut, CutBy, Definition, Edge, EdgeDecoder, Element, Factory, FieldId, FieldType, Host,
    HostOptions, InputSpec, KindDecl, KindId, LineSet, LinesDecl, LinesId, Out, Refusal, Schema,
    Source, SourceError, Span, Stop, Tick, TickLength, Val, Window, Wire, WireDecoder, field, name,
    run::{Batch, Feed, OnFrames, Step},
};
use escapement_tickwave_decoders::uart::{BITS, BYTE, CHAR, DATA, LINE, START, STOP, STOP_BAD};
use escapement_tickwave_decoders::{adiv5, swd, uart};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

/// Eight data bits and a stop bit at 115,200 baud, in ticks of a nanosecond.
struct Uart {
    /// Where each bit begins after the start bit's fall, and the last one ends.
    borders: [Tick; 11],
}

struct Byte {
    start: Tick,
    end: Tick,
    bits: u16,
}

impl WireDecoder for Uart {
    type State = ();
    type Frame<'a> = Byte;

    fn definition() -> Definition {
        (**uart::factory().definition()).clone()
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self {
            borders: std::array::from_fn(|bit| bit as Tick * 1_000_000_000 / 115_200),
        })
    }

    fn start(&self, _: Option<Tick>) {}

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<Byte, Stop> {
        let start = wire.fall(LINE)?.at;
        let mut bits = 0;
        for (k, bit) in self.borders.windows(2).enumerate() {
            let high = wire.level_at(LINE, start + bit[0].midpoint(bit[1]))?;
            bits |= u16::from(high) << k;
        }
        let end = start + self.borders[10];
        let next = wire.change_before(LINE, end)?;
        Ok(Byte {
            start,
            end: next.map_or(end, |e| e.at),
            bits,
        })
    }

    fn take(&self, (): &mut (), b: Byte, out: &mut Out<'_>) {
        let span = |from: usize, to: usize| Span {
            start: b.start + self.borders[from],
            end: (b.start + self.borders[to]).min(b.end),
        };
        let data = (b.bits >> 1) as u8;
        let mut item = out.item(BYTE, b.start);
        item.part(START, Val::Phase, span(0, 1));
        item.part(DATA, Val::Word(data.into()), span(1, 9));
        if data.is_ascii() {
            item.set(CHAR, &*char::from(data).encode_utf8(&mut [0; 4]));
        }
        item.elements(
            BITS,
            (1..9).map(|k| Element {
                at: span(k, k + 1).start,
                cell: span(k, k + 1),
                value: (b.bits >> k & 1) as u8,
            }),
        );
        let stop = if b.bits >> 9 == 1 { 0 } else { STOP_BAD };
        item.part(STOP, Val::Name(stop), span(9, 10));
        item.close(b.end);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) {}
}

/// A line that is never read: it only binds the UART.
struct Unread;

impl Source for Unread {
    fn window(&mut self, _: Tick, upto: Tick, _: usize, w: &mut Window) -> Result<(), SourceError> {
        w.begin(upto, [None]);
        Ok(())
    }

    fn binding(&self) -> escapement_tickwave_decode::Binding {
        escapement_tickwave_decode::Binding::new([])
    }

    fn ports(&self) -> Vec<bool> {
        vec![true]
    }

    fn tick(&self) -> Option<TickLength> {
        Some(TickLength {
            num: 1,
            den: 1_000_000_000,
        })
    }
}

fn bound() -> Bound {
    let mut host = Host::new(HostOptions::default());
    let source = Box::new(Unread);
    let input = InputSpec::Wire {
        source,
        local: None,
    };
    let a = host.add(name("uart"), uart::factory(), input, &[], vec![]);
    host.settings(a.unwrap()).clone()
}

struct Pass {
    feed: Feed,
    edges: Vec<Edge>,
    end: Tick,
    batch: Batch,
}

fn pass(bytes: usize) -> Pass {
    let (edges, end) = uart_text(bytes);
    let mut line = Lines::new(&[edges], true, end);
    let mut w = Window::default();
    line.window(0, Tick::MAX, usize::MAX, &mut w).unwrap();
    let mut feed = Feed::new(Box::new(OnFrames::<Uart>::new(&bound(), None).unwrap()), 1);
    feed.begin(0, 1);
    Pass {
        feed,
        edges: w.edges().to_vec(),
        end,
        batch: Batch::default(),
    }
}

#[library_benchmark]
#[bench::counted(args = (4_000,), setup = pass)]
fn uart_pass(mut p: Pass) -> Pass {
    let mut given = 0;
    loop {
        while p.feed.step(&mut p.batch).unwrap() != Step::Wants {
            black_box(&p.batch);
        }
        if given == p.edges.len() {
            return p;
        }
        let (_, most) = p.feed.wants();
        let to = p.edges.len().min(given + most);
        p.feed.edges(&p.edges[given..to]);
        given = to;
        match p.edges.get(given) {
            Some(next) => p.feed.known(next.at),
            None => {
                p.feed.known(p.end);
                p.feed.end(CutBy::RecordingEnd);
            }
        }
    }
}

/// Lines served from their changes in order.
struct Lines {
    changes: Vec<(Tick, u8, bool)>,
    /// Each line's level before its first.
    levels: Vec<bool>,
    end: Tick,
}

impl Lines {
    /// Lines from their edges, each at `high` before its first.
    fn new(lines: &[Vec<Tick>], high: bool, end: Tick) -> Self {
        let mut changes = vec![];
        for (port, edges) in (0..).zip(lines) {
            let edge = |(k, &at): (usize, &Tick)| (at, port, high ^ (k % 2 == 0));
            changes.extend(edges.iter().enumerate().map(edge));
        }
        changes.sort_by_key(|c| (c.0, c.1));
        Self {
            changes,
            levels: vec![high; lines.len()],
            end,
        }
    }
}

impl Source for Lines {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        let before = self.changes.partition_point(|c| c.0 < from);
        let full = self.changes.get(before.saturating_add(most));
        let level = |(port, &first)| {
            let last = self.changes[..before].iter().rev().find(|c| c.1 == port);
            (from > 0).then_some(last.map_or(first, |c| c.2))
        };
        let upto = full.map_or(upto, |c| c.0.min(upto));
        w.begin(upto, (0..).zip(&self.levels).map(level));
        if from <= 0 {
            for (port, &level) in (0..).zip(&self.levels) {
                w.found(0, port, level);
            }
        }
        let after = self.changes.partition_point(|c| c.0 < upto.min(self.end));
        for &(at, port, level) in &self.changes[before..after] {
            w.change(at, port, level);
        }
        w.end = (self.end < w.upto).then_some(self.end);
        Ok(())
    }

    fn binding(&self) -> escapement_tickwave_decode::Binding {
        escapement_tickwave_decode::Binding::new([])
    }

    fn ports(&self) -> Vec<bool> {
        vec![true; self.levels.len()]
    }

    fn tick(&self) -> Option<TickLength> {
        Some(TickLength {
            num: 1,
            den: 1_000_000_000,
        })
    }
}

fn keep(whole: bool) -> Vec<Span> {
    let all = Span {
        start: Tick::MIN,
        end: Tick::MAX,
    };
    if whole { vec![all] } else { vec![] }
}

fn uart_over(whole: bool) -> Host {
    let (edges, end) = uart_text(4_000);
    let mut host = Host::new(HostOptions::default());
    let input = InputSpec::Wire {
        source: Box::new(Lines::new(&[edges], true, end)),
        local: None,
    };
    let a = host.add(name("uart"), uart::factory(), input, &[], keep(whole));
    host.tally(a.unwrap());
    host
}

#[library_benchmark]
#[bench::counted(args = (false,), setup = uart_over)]
#[bench::kept(args = (true,), setup = uart_over)]
fn uart_host(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

/// SWD, and where `stacked` ADIv5 on it.
fn swd_over(stacked: bool, whole: bool) -> Host {
    let (lines, end) = swd_wires(2_000);
    let mut host = Host::default();
    let input = InputSpec::Wire {
        source: Box::new(Lines::new(&lines, false, end)),
        local: None,
    };
    let a = host.add(name("swd"), swd::factory(), input, &[], keep(whole));
    let a = a.unwrap();
    host.tally(a);
    if !stacked {
        return host;
    }
    let factory = adiv5::adi_factory();
    let up = InputSpec::Upstream(a);
    let adi = host.add(name("adi"), factory, up, &[], keep(whole));
    host.tally(adi.unwrap());
    host
}

#[library_benchmark]
#[bench::counted(args = (false, false), setup = swd_over)]
#[bench::kept(args = (false, true), setup = swd_over)]
#[bench::adi(args = (true, false), setup = swd_over)]
fn swd_host(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

/// A bus read at each rise of its strobe, its levels taken together or a line at a time.
struct Strobed<const TOGETHER: bool>(LineSet);

impl<const TOGETHER: bool> EdgeDecoder for Strobed<TOGETHER> {
    type State = ();

    fn definition() -> Definition {
        let word =
            KindDecl::new("word").with_fields(vec![field("value", FieldType::Word { bits: 16 })]);
        Definition::new("strobed", 1, Schema::new(vec![word]))
            .with_ports(["WR"])
            .with_lines(LinesDecl::numbered("D", [8, 16]))
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        Ok(Self(b.lines(LinesId(0))?))
    }

    fn start(&self, _: Option<Tick>) {}

    fn edge(&self, (): &mut (), e: &Edge, out: &mut Out<'_>) {
        if !e.rose(0) {
            return;
        }
        let value = match TOGETHER {
            true => e.all_before(self.0),
            false => (0..self.0.count()).fold(0, |v, k| v | u64::from(e.before(k + 1)) << k),
        };
        let mut word = out.item(KindId(0), e.at);
        word.set(FieldId(0), Val::Word(value));
        word.close(e.at);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) -> Option<Tick> {
        None
    }

    fn holds(&self, (): &()) -> Option<Tick> {
        None
    }
}

/// 4,000 words on 16 lines, each up for a strobe.
fn bus_over(together: bool) -> Host {
    let mut lines = vec![vec![]; 17];
    let mut word = 1_u32;
    let mut was = 0;
    for k in 0..4_000 {
        let at = 100 * k + 10;
        word = word.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let now = word >> 16;
        for (bit, line) in lines[1..].iter_mut().enumerate() {
            if (now ^ was) >> bit & 1 == 1 {
                line.push(at);
            }
        }
        was = now;
        lines[0].extend([at + 40, at + 80]);
    }
    let input = InputSpec::Wire {
        source: Box::new(Lines::new(&lines, false, 400_100)),
        local: None,
    };
    let factory = match together {
        true => Factory::edges::<Strobed<true>>(),
        false => Factory::edges::<Strobed<false>>(),
    };
    let mut host = Host::default();
    let a = host.add(name("bus"), factory, input, &[], vec![]);
    host.tally(a.unwrap());
    host
}

#[library_benchmark]
#[bench::together(args = (true,), setup = bus_over)]
#[bench::by_line(args = (false,), setup = bus_over)]
fn bus_host(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

library_benchmark_group!(
    name = contract,
    benchmarks = [uart_pass, uart_host, swd_host, bus_host]
);

main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = contract
);
