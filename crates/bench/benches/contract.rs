//! What the decoder contract costs, as instructions and estimated cycles under Callgrind: by itself,
//! and in a host.
//!
//! - `uart_pass`: 4,000 bytes of text, every other line of it back to back and the rest spaced, read
//!   by a UART with no settings, with no host to check or keep what comes out. Its items are as
//!   `uart_session`'s are in the `decode` bench: per byte, a find, nine levels and an item of five
//!   fields and eight elements.
//! - `uart_host`: the UART over the same line, as a viewer's forward pass reads it: tallied, and its
//!   items kept or not.
//! - `swd_host`: SWD over 2,000 transfers the same way, and with ADIv5 stacked on it: `adi`, and
//!   `adi_turns`, the one that takes turns.
use std::hint::black_box;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_bench::{swd_wires, uart_text};
use escapement_tickwave_decode::contract::{
    Cut, Element, Out, Stop, Val, Why, Wire, WireDecoder,
    run::{self, Batch, Feed, OnFrames, Step},
};
use escapement_tickwave_decode::{
    Bound, Definition, Host, HostOptions, InputSpec, Observed, Source, SourceError, Span, Tick,
    TickLength, Window, name,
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
        (*uart::definition()).clone()
    }

    fn bind(_: &Bound) -> Self {
        Self {
            borders: std::array::from_fn(|bit| bit as Tick * 1_000_000_000 / 115_200),
        }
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
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        _: usize,
        _: &AtomicBool,
    ) -> Result<Option<Window>, SourceError> {
        let mut w = Window::new(from, upto);
        w.events.push(Observed::Unknown { at: from, port: 0 });
        Ok(Some(w))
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
    let factory = run::frames::<uart::Uart>().factory;
    let a = host.add(
        name("uart"),
        uart::definition(),
        input,
        factory,
        &[],
        vec![],
    );
    host.settings(a.unwrap()).clone()
}

struct Pass {
    feed: Feed,
    edges: Vec<Tick>,
    end: Tick,
    batch: Batch,
}

fn pass(bytes: usize) -> Pass {
    let (edges, end) = uart_text(bytes);
    let mut feed = Feed::new(Box::new(OnFrames::<Uart>::new(&bound(), None)), 1);
    feed.begin(0, 1);
    Pass {
        feed,
        edges,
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
        let edges = p.edges[given..to].iter().zip(given..);
        p.feed.changes(edges.map(|(&at, k)| (at, LINE, k % 2 == 1)));
        given = to;
        match p.edges.get(given) {
            Some(&next) => p.feed.known(next),
            None => {
                p.feed.known(p.end);
                p.feed.end(Why::RecordingEnd);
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
        _: &AtomicBool,
    ) -> Result<Option<Window>, SourceError> {
        let before = self.changes.partition_point(|c| c.0 < from);
        let full = self.changes.get(before.saturating_add(most));
        let mut w = Window::new(from, full.map_or(upto, |c| c.0.min(upto)));
        for (port, &first) in (0..).zip(&self.levels) {
            let last = self.changes[..before].iter().rev().find(|c| c.1 == port);
            let level = last.map_or(first, |c| c.2);
            let level = (from > 0).then_some(level);
            w.events.push(Observed::Start { port, level });
        }
        if from <= 0 {
            let known = (0..)
                .zip(&self.levels)
                .map(|(port, &level)| Observed::Known { at: 0, port, level });
            w.events.extend(known);
        }
        let upto = w.upto.min(self.end);
        let there = self.changes[before..].partition_point(|c| c.0 < upto);
        let edge = |&(at, port, level): &_| Observed::Edge { at, port, level };
        w.events
            .extend(self.changes[before..][..there].iter().map(edge));
        w.end = (self.end < w.upto).then_some(self.end);
        Ok(Some(w))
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
    let mut host = Host::new(HostOptions::filling());
    let input = InputSpec::Wire {
        source: Box::new(Lines::new(&[edges], true, end)),
        local: None,
    };
    let (def, makes) = (uart::definition(), run::frames::<uart::Uart>());
    let a = host.add(name("uart"), def, input, makes.factory, &[], keep(whole));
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

/// What is stacked on SWD.
#[derive(Clone, Copy, PartialEq)]
enum On {
    Nothing,
    Adi,
    AdiTurns,
}

fn swd_over(on: On, whole: bool) -> Host {
    let (lines, end) = swd_wires(2_000);
    let mut host = Host::default();
    let input = InputSpec::Wire {
        source: Box::new(Lines::new(&lines, false, end)),
        local: None,
    };
    let (def, makes) = (swd::definition(), run::edges::<swd::Swd>());
    let a = host.add(name("swd"), def, input, makes.factory, &[], keep(whole));
    let a = a.unwrap();
    host.tally(a);
    let (def, factory) = match on {
        On::Nothing => return host,
        On::Adi => {
            let makes = run::items::<adiv5::Adi>();
            (adiv5::adi_definition(), makes.factory)
        }
        On::AdiTurns => (adiv5::turns::adi_definition(), adiv5::turns::Adi::factory()),
    };
    let up = InputSpec::Upstream(a);
    let adi = host.add(name("adi"), def, up, factory, &[], keep(whole));
    host.tally(adi.unwrap());
    host
}

#[library_benchmark]
#[bench::counted(args = (On::Nothing, false), setup = swd_over)]
#[bench::kept(args = (On::Nothing, true), setup = swd_over)]
#[bench::adi(args = (On::Adi, false), setup = swd_over)]
#[bench::adi_turns(args = (On::AdiTurns, false), setup = swd_over)]
fn swd_host(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

library_benchmark_group!(
    name = contract,
    benchmarks = [uart_pass, uart_host, swd_host]
);

main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = contract
);
