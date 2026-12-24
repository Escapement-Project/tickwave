//! What the decoder contract costs by itself, as instructions and estimated cycles under Callgrind:
//! its cursor, its output and the feed that gives a run its input, with no host to check or keep
//! what comes out.
//!
//! - `uart_pass`: 4,000 bytes of text, every other line of it back to back and the rest spaced, read
//!   by a UART with no settings. Its items are as `uart_session`'s are in the `decode` bench: per
//!   byte, a find, nine levels and an item of five fields and eight elements.
use std::hint::black_box;

use escapement_tickwave_bench::uart_text;
use escapement_tickwave_decode::contract::{
    Cut, Element, Out, Stop, Val, Why, Wire, WireDecoder,
    run::{Batch, Feed, OnFrames, Step},
};
use escapement_tickwave_decode::{
    Bound, Definition, Host, HostOptions, InputSpec, Observed, Source, SourceError, Span, Tick,
    TickLength, Window, name,
};
use escapement_tickwave_decoders::uart::{self, BITS, BYTE, CHAR, DATA, START, STOP, STOP_BAD};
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
        let start = wire.fall(uart::LINE)?.at;
        let mut bits = 0;
        for (k, bit) in self.borders.windows(2).enumerate() {
            let high = wire.level_at(uart::LINE, start + bit[0].midpoint(bit[1]))?;
            bits |= u16::from(high) << k;
        }
        let end = start + self.borders[10];
        let next = wire.change_before(uart::LINE, end)?;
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
        _: &std::sync::atomic::AtomicBool,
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
    let factory = uart::Uart::factory(1 << 16);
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
        p.feed
            .changes(edges.map(|(&at, k)| (at, uart::LINE, k % 2 == 1)));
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

library_benchmark_group!(name = contract, benchmarks = [uart_pass]);

main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = contract
);
