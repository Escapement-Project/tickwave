//! Decoding and drawing decoded output, as instructions and estimated cycles under Callgrind, on
//! synthetic lines: no recording, no file and no query thread, so a count is the pattern's alone. The
//! one that reads recordings is `recording_session`.
//!
//! - `swd_session`: SWD, ADIv5 and MEM-AP over 2,000 transfers through the host, from windows already
//!   built: the per-transfer path from framing to admission and what is stacked on it.
//! - `swd_ignoring`: SWD alone over the same, given every pulse, and with those shorter than half its
//!   clock's period ignored.
//! - `cjtag_session`: cJTAG with JTAG stacked on it over an OScan1 session of about 2,700 Scan
//!   Packets: per-bit framing, packets and the TAP engine on them.
//! - `jtag_session`: JTAG over 400 accesses of a debug port, about 16,000 clocks, with JTAG-DP and
//!   ADIv5 stacked on it: per clock, a bit of a scan, and per scan, its part and the access.
//! - `sessions_session`: SWD and its sessions stacked on it over the 2,000 transfers: per
//!   transfer, its clocks, its group, its own item and its label read from SWD's.
//! - `clock_bursts`: the clock over 2,000 bursts of 64 periods: per rise, bursts, medians and
//!   groups.
//! - `clock_jitter`: the clock over 40 bursts of 5,000 periods, each one of 16 lengths in no
//!   order: a burst holding more lengths than a few.
//! - `clock_slow`: the clock over 2,000 periods of 1 ms, read as a viewer reads: per read.
//! - `uart_session`: a UART over 4,000 bytes of text at a given rate, every other line of it back to
//!   back and the rest spaced: per byte, its edges, its samples and its item.
//! - `uart_measured`: the same line with its rate measured, so what measuring costs is the
//!   difference.
//! - `uart_sparse`: a UART over 2,000 single bytes 1 ms apart, read as a viewer reads: a console
//!   line, mostly silence.
//! - `i2c_session`: I2C over 400 reads of eight registers, 4,400 bytes, at 400 kHz and 1 MHz, with
//!   pulses under 50 ns passed over and with none: per byte, its edges and its item. And with a
//!   short pulse at each of SCL's rises, so that every frame is read again for the edges that count.
//! - `recording_session`: a whole forward pass over a recording in memory, its blocks read and its
//!   channels' edges merged as in a viewer: SWD, ADIv5 and MEM-AP over 2,000 transfers, JTAG, JTAG-DP,
//!   ADIv5 and MEM-AP over 400 accesses, and a UART over 4,000 bytes. The sessions above take windows
//!   already built, so this one alone shows what reading the edges costs.
//! - `spi_session`: SPI over 400 reads of a flash, 4,800 bytes at 10 MHz on two data lines, with its
//!   mode measured and given, and with no select; and 200 reads on four lines, 4,200 bytes, by the
//!   line that moves and by the flash's command, that alone and with the flash's commands stacked on it:
//!   per byte, its edges and its items.
//! - `track_frame`: one egui frame, its shapes built and tessellated, of an SWD track over those
//!   transfers, zoomed in on six of them with labels and parts, on half of one with its bits, and
//!   zoomed out on all of them as density bins; and of the cJTAG track over its session, zoomed in
//!   on six Scan Packets, inside the control level that spans them all; and of a UART's over 600 bytes
//!   of text sent back to back, three points each, which its row says as lines.
//! - `driver_paint`: the paint by driving role a graph takes from the SWD track's parts each
//!   frame, over 2,000 points: zoomed out on all the transfers, on 600 of them, and on six.
//! - `summary_rows`: the rows of summary kinds a crowded track draws each frame, over 100,000
//!   summary items: a window at their end of 300, drawn apart, and of 3,000, too many to.
use std::collections::BTreeMap;
use std::hint::black_box;
use std::ops::Range;
use std::sync::Arc;

use egui::{Pos2, RawInput, Rect, vec2};
use escapement_tickwave_bench::{
    SWD_WIRES_HZ, cjtag_wires, digital_declaration, digital_file, i2c_wires, jtag_wires, log_text,
    spi_wires, swd_wires, uart_edges, uart_text,
};
use escapement_tickwave_decode::recipe::{Binding, Recipe};
use escapement_tickwave_decode::{
    Host, HostOptions, Id, InputSpec, Item, KindDecl, KindId, PULSE_AT_LEAST, Schema, Setting,
    Source, SourceError, Span, Status, Store, Tick, TickLength, Time, Window, name,
};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_decoders::{
    adiv5, cjtag, clock, flash, i2c, jtag, jtagdp, sessions, spi, swd, uart,
};
use escapement_tickwave_egui::track::{Density, Labels, Track, condition, driver_paints};
use escapement_tickwave_egui::{Palette, Shown};
use escapement_tickwave_present as present;
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::{Cache, Recording};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

/// A bit every 10 ticks.
const PERIOD: Tick = 10;
/// The axis's ticks a second a host gives a track, as swd-long's recording runs.
const TICKS_A_SECOND: u64 = 1_000_000_000;
const TRANSFERS: usize = 2_000;

/// SWD bits for a session of SELECT, TAR and DRW reads and writes, one turnaround cycle.
fn bits() -> Vec<bool> {
    let mut out = vec![false; 8];
    let mut put = |ap: bool, read: bool, addr: u8, data: u32| {
        let (a2, a3) = (addr & 4 != 0, addr & 8 != 0);
        out.extend([
            true,
            ap,
            read,
            a2,
            a3,
            ap ^ read ^ a2 ^ a3,
            false,
            true,
            true,
        ]);
        out.extend([true, false, false]);
        let data: Vec<bool> = (0..32).map(|k| data >> k & 1 != 0).collect();
        let parity = data.iter().filter(|&&b| b).count() % 2 == 1;
        if !read {
            out.push(true);
        }
        out.extend(data);
        out.push(parity);
        if read {
            out.push(true);
        }
        out.extend([false, false]);
    };
    put(false, false, 0x8, 0);
    put(true, false, 0x0, 0x2300_0012);
    put(true, false, 0x4, 0x2000_0000);
    for k in 3..TRANSFERS as u32 {
        put(true, k % 3 == 0, 0xC, k.wrapping_mul(2_654_435_761));
    }
    out
}

/// SWCLK and SWDIO for `bits`, served from windows built once.
struct Wires {
    events: Vec<(Tick, u8, bool)>,
    end: Tick,
    ports: u8,
    /// Ports with no channel.
    without: Vec<u8>,
}

impl Wires {
    /// Lines from their edges: each low before its first.
    fn of<const N: usize>(lines: [Vec<Tick>; N], end: Tick) -> Self {
        let mut events = vec![];
        for (port, edges) in lines.iter().enumerate() {
            for (k, &at) in edges.iter().enumerate() {
                events.push((at, port as u8, k % 2 == 0));
            }
        }
        events.sort();
        Self {
            events,
            end,
            ports: N as u8,
            without: vec![],
        }
    }

    fn new() -> Self {
        let mut events = vec![];
        let mut level = false;
        for (k, &b) in bits().iter().enumerate() {
            let at = 10 + k as Tick * PERIOD;
            if b != level {
                events.push((at, 1, b));
                level = b;
            }
            events.push((at + PERIOD / 2, 0, true));
            events.push((at + PERIOD, 0, false));
        }
        let end = events.last().map_or(0, |e| e.0) + PERIOD;
        Self {
            events,
            end,
            ports: 2,
            without: vec![],
        }
    }
}

impl Source for Wires {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        let before = self.events.partition_point(|e| e.0 < from);
        let full = self.events.get(before.saturating_add(most));
        let upto = full.map_or(upto, |e| e.0.min(upto));
        // Nothing of a port with no channel, whose changes it has none of to look back for.
        let has = |port: u8| !self.without.contains(&port);
        let level = |port: u8| {
            let last = || self.events[..before].iter().rev().find(|e| e.1 == port);
            (from > 0 && has(port)).then(|| last().is_some_and(|e| e.2))
        };
        w.begin(upto, (0..self.ports).map(level));
        if from <= 0 {
            for port in (0..self.ports).filter(|&p| has(p)) {
                w.found(0, port, false);
            }
        }
        let after = self.events.partition_point(|e| e.0 < upto.min(self.end));
        for &(at, port, level) in &self.events[before..after] {
            w.change(at, port, level);
        }
        if self.end < upto {
            w.end = Some(self.end);
        }
        Ok(())
    }

    fn binding(&self) -> escapement_tickwave_decode::Binding {
        escapement_tickwave_decode::Binding::new([self.end as u64, self.events.len() as u64])
    }

    fn ports(&self) -> Vec<bool> {
        (0..self.ports)
            .map(|p| !self.without.contains(&p))
            .collect()
    }

    /// Ticks of a nanosecond, so a decoder's time settings bind.
    fn tick(&self) -> Option<TickLength> {
        Some(NS)
    }
}

const NS: TickLength = TickLength {
    num: 1,
    den: 1_000_000_000,
};

/// One line, `high` or low before its first edge, served from its edges.
struct Line {
    high: bool,
    edges: Vec<Tick>,
    end: Tick,
}

impl Source for Line {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        let before = self.edges.partition_point(|&e| e < from);
        let full = self.edges.get(before.saturating_add(most));
        let upto = full.map_or(upto, |&e| e.min(upto));
        let level = self.high ^ (before % 2 == 1);
        w.begin(upto, [(from > 0).then_some(level)]);
        if from <= 0 {
            w.found(0, 0, self.high);
        }
        let after = self.edges.partition_point(|&e| e < upto.min(self.end));
        for (k, &at) in self.edges[before..after].iter().enumerate() {
            let level = self.high ^ ((before + k) % 2 == 0);
            w.change(at, 0, level);
        }
        if self.end < upto {
            w.end = Some(self.end);
        }
        Ok(())
    }

    fn binding(&self) -> escapement_tickwave_decode::Binding {
        escapement_tickwave_decode::Binding::new([self.end as u64, self.edges.len() as u64])
    }

    fn ports(&self) -> Vec<bool> {
        vec![true]
    }

    fn tick(&self) -> Option<TickLength> {
        Some(NS)
    }
}

/// cJTAG's wires over 60 scans: about 2,700 Scan Packets.
fn oscan1() -> Wires {
    let (edges, end) = cjtag_wires(60);
    Wires::of(edges, end)
}

/// cJTAG and JTAG over it, counting their items only.
fn cjtag_host(_: ()) -> Host {
    cjtag_keeping(vec![])
}

/// cJTAG and JTAG over it, their stores keeping whole items in `keep`.
fn cjtag_keeping(keep: Vec<Span>) -> Host {
    let mut h = Host::default();
    let c = h
        .add(
            name("cjtag"),
            cjtag::factory(),
            InputSpec::Wire {
                source: Box::new(oscan1()),
                local: None,
            },
            &[cjtag::assume_qualified(true)],
            keep.clone(),
        )
        .unwrap();
    h.add(
        name("jtag"),
        jtag::factory(),
        InputSpec::Upstream(c),
        &[],
        keep,
    )
    .unwrap();
    h
}

/// JTAG over 400 accesses of a debug port, JTAG-DP on it and ADIv5 on that, counting their items
/// only.
fn jtag_host(_: ()) -> Host {
    let (edges, end) = jtag_wires(400);
    let mut h = Host::default();
    let on = InputSpec::Wire {
        source: Box::new(Wires::of(edges, end)),
        local: None,
    };
    let (factory, chain) = (jtag::factory(), [jtag::chain(&[4])]);
    let j = h.add(name("jtag"), factory, on, &chain, vec![]);
    let on = InputSpec::Upstream(j.unwrap());
    let dp = h.add(name("dp"), jtagdp::factory(), on, &[], vec![]);
    let on = InputSpec::Upstream(dp.unwrap());
    h.add(name("adi"), adiv5::adi_factory(), on, &[], vec![])
        .unwrap();
    h
}

#[library_benchmark]
#[bench::counted(args = ((),), setup = jtag_host)]
fn jtag_session(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

#[library_benchmark]
#[bench::counted(args = ((),), setup = cjtag_host)]
fn cjtag_session(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

fn all() -> Vec<Span> {
    vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }]
}

/// The three analyses over the session, `keep` saying where their stores keep whole items.
fn host(keep: Vec<Span>) -> Host {
    let mut h = Host::default();
    let s = h
        .add(
            name("swd"),
            swd::factory(),
            InputSpec::Wire {
                source: Box::new(Wires::new()),
                local: None,
            },
            &[],
            keep.clone(),
        )
        .unwrap();
    let a = h
        .add(
            name("adi"),
            adiv5::adi_factory(),
            InputSpec::Upstream(s),
            &[],
            keep.clone(),
        )
        .unwrap();
    h.add(
        name("mem"),
        adiv5::mem_factory(),
        InputSpec::Upstream(a),
        &[],
        keep,
    )
    .unwrap();
    h
}

/// The host, its stores keeping every item or counting them only.
fn session(keep_all: bool) -> Host {
    host(if keep_all { all() } else { vec![] })
}

#[library_benchmark]
#[bench::kept(args = (true,), setup = session)]
#[bench::counted(args = (false,), setup = session)]
fn swd_session(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

/// SWD alone over the session, ignoring pulses under so many nanoseconds, and counting its items
/// only.
fn ignoring(ns: u64) -> Host {
    let mut h = Host::default();
    let source = Box::new(Wires::new());
    let on = InputSpec::Wire {
        source,
        local: None,
    };
    let ignores = [(PULSE_AT_LEAST, Setting::Time(Time::ns(ns)))];
    h.add(name("swd"), swd::factory(), on, &ignores, vec![])
        .unwrap();
    h
}

#[library_benchmark]
#[bench::none(args = (0,), setup = ignoring)]
#[bench::short(args = (5,), setup = ignoring)]
fn swd_ignoring(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

/// SWD and its sessions over the session, counting their items only.
fn sessions_host(_: ()) -> Host {
    let mut h = Host::default();
    let s = h
        .add(
            name("swd"),
            swd::factory(),
            InputSpec::Wire {
                source: Box::new(Wires::new()),
                local: None,
            },
            &[],
            vec![],
        )
        .unwrap();
    h.add(
        name("sessions"),
        sessions::factory(),
        InputSpec::Upstream(s),
        &[],
        vec![],
    )
    .unwrap();
    h
}

#[library_benchmark]
#[bench::counted(args = ((),), setup = sessions_host)]
fn sessions_session(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

/// The clock over 2,000 bursts of 64 periods, 33 ns and 34 ns in turn as a 30 MHz clock sampled
/// each nanosecond reads, 6 us apart; counting its items only.
fn clock_host(_: ()) -> Host {
    let mut edges = vec![];
    let mut at = 100;
    for _ in 0..2_000 {
        for k in 0..65 {
            edges.extend([at, at + 10]);
            at += if k % 3 == 2 { 34 } else { 33 };
        }
        at += 6_000;
    }
    clock_over(HostOptions::default(), edges, at)
}

#[library_benchmark]
#[bench::counted(args = ((),), setup = clock_host)]
fn clock_bursts(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

/// The clock alone over `edges`, ending at `end`, counting its items only.
fn clock_over(options: HostOptions, edges: Vec<Tick>, end: Tick) -> Host {
    let mut h = Host::new(options);
    h.add(
        name("clock"),
        clock::factory(),
        InputSpec::Wire {
            source: Box::new(Line {
                high: false,
                edges,
                end,
            }),
            local: None,
        },
        &[],
        vec![],
    )
    .unwrap();
    h
}

/// 40 bursts of 5,000 periods, 6 us apart, each period 90 to 105 ns in no order, as a clock that
/// jitters reads when sampled each nanosecond.
fn jitter_host(_: ()) -> Host {
    let mut edges = vec![];
    let (mut at, mut x) = (100, 0x2545_f491_u64);
    for _ in 0..40 {
        for _ in 0..5_001 {
            edges.extend([at, at + 40]);
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            at += 90 + (x % 16) as Tick;
        }
        at += 6_000;
    }
    clock_over(HostOptions::default(), edges, at)
}

#[library_benchmark]
#[bench::counted(args = ((),), setup = jitter_host)]
fn clock_jitter(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

/// 2,000 periods of 1 ms.
fn slow_host(_: ()) -> Host {
    let edges = (0..2_000).flat_map(|k| [k * 1_000_000 + 100, k * 1_000_000 + 500_100]);
    clock_over(HostOptions::default(), edges.collect(), 2_000_000_000)
}

#[library_benchmark]
#[bench::counted(args = ((),), setup = slow_host)]
fn clock_slow(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

/// A UART's line that sends each of `bytes` from where `at` says.
fn uart_line(bytes: &[u8], at: impl Fn(usize, Tick) -> Tick) -> Line {
    let (edges, end) = uart_edges(bytes, at);
    Line {
        high: true,
        edges,
        end,
    }
}

/// A UART over `line`, its rate given or measured, keeping its items in `keep` and counting the rest.
fn uart_over(options: HostOptions, line: Line, measured: bool, keep: Vec<Span>) -> Host {
    let mut h = Host::new(options);
    h.add(
        name("uart"),
        uart::factory(),
        InputSpec::Wire {
            source: Box::new(line),
            local: None,
        },
        &[("measure", Setting::Flag(measured))],
        keep,
    )
    .unwrap();
    h
}

/// 4,000 bytes of text.
fn uart_host(measured: bool) -> Host {
    let (edges, end) = uart_text(4_000);
    let line = Line {
        high: true,
        edges,
        end,
    };
    uart_over(HostOptions::default(), line, measured, vec![])
}

#[library_benchmark]
#[bench::counted(args = (false,), setup = uart_host)]
fn uart_session(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

#[library_benchmark]
#[bench::counted(args = (true,), setup = uart_host)]
fn uart_measured(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

/// 2,000 bytes, one each millisecond.
fn uart_sparse_host(_: ()) -> Host {
    let line = uart_line(&log_text(2_000), |k, _| (k as Tick + 1) * 1_000_000);
    uart_over(HostOptions::default(), line, false, vec![])
}

#[library_benchmark]
#[bench::counted(args = ((),), setup = uart_sparse_host)]
fn uart_sparse(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

/// I2C at `hertz`, pulses shorter than `pulse` ns passed over, counting its items only. SCL
/// `chatters` as it rises, or doesn't.
fn i2c_host(hertz: Tick, pulse: u64, chatters: bool) -> Host {
    let (mut edges, end) = i2c_wires(400, 250_000_000 / hertz);
    if chatters {
        let rises = edges[0].iter().step_by(2);
        edges[0] = (edges[0].iter().copied())
            .chain(rises.flat_map(|at| [at + 10, at + 20]))
            .collect();
        edges[0].sort_unstable();
    }
    let mut h = Host::default();
    h.add(
        name("i2c"),
        i2c::factory(),
        InputSpec::Wire {
            source: Box::new(Wires::of(edges, end)),
            local: None,
        },
        &[("pulse", Setting::Time(Time::ns(pulse)))],
        vec![],
    )
    .unwrap();
    h
}

#[library_benchmark]
#[bench::khz_400(args = (400_000, 50, false), setup = i2c_host)]
#[bench::khz_400_unfiltered(args = (400_000, 0, false), setup = i2c_host)]
#[bench::mhz_1(args = (1_000_000, 50, false), setup = i2c_host)]
#[bench::mhz_1_unfiltered(args = (1_000_000, 0, false), setup = i2c_host)]
#[bench::chatter(args = (400_000, 50, true), setup = i2c_host)]
fn i2c_session(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

/// SPI over `reads` of a flash at 10 MHz, on four data lines or two, counting its items only.
fn spi_host(reads: u64, quad: bool, select: bool, settings: &[(&str, &str)]) -> Host {
    let (edges, end) = spi_wires(reads, 50, quad);
    let mut source = Wires::of(edges, end);
    source.ports = 10;
    source.without = (if quad { 6 } else { 4 }..10).collect();
    if !select {
        source.without.push(spi::CS);
    }
    source.events.retain(|e| !source.without.contains(&e.1));
    let settings: Vec<_> = (settings.iter())
        .map(|&(name, v)| (name, Setting::Name(v.to_owned().into())))
        .collect();
    let mut h = Host::default();
    let on = InputSpec::Wire {
        source: Box::new(source),
        local: None,
    };
    h.add(name("spi"), spi::factory(), on, &settings, vec![])
        .unwrap();
    h
}

/// The flash's commands on SPI over `reads` of it, on four lines.
fn flash_host(reads: u64) -> Host {
    let mut h = spi_host(
        reads,
        true,
        true,
        &[("mode", "0"), ("together", "flash commands")],
    );
    let on = InputSpec::Upstream(h.index("spi").unwrap());
    h.add(name("flash"), flash::factory(), on, &[], vec![])
        .unwrap();
    h
}

#[library_benchmark]
#[bench::measured(args = (400, false, true, &[]), setup = spi_host)]
#[bench::given(args = (400, false, true, &[("mode", "0")]), setup = spi_host)]
#[bench::no_select(args = (400, false, false, &[("mode", "0")]), setup = spi_host)]
#[bench::quad(args = (200, true, true, &[("mode", "0")]), setup = spi_host)]
#[bench::quad_by_command(
    args = (200, true, true, &[("mode", "0"), ("together", "flash commands")]),
    setup = spi_host
)]
#[bench::flash(args = (200), setup = flash_host)]
fn spi_session(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

/// What a host keeps to draw a track.
struct Drawn {
    name: &'static str,
    ctx: egui::Context,
    palette: Palette,
    schema: Schema,
    store: Store,
    density: Density,
    labels: Labels,
    shown: Shown,
}

fn drawn(window: std::ops::Range<i64>) -> Drawn {
    let mut h = host(all());
    h.run_until(|_| false).unwrap();
    track(&h, "swd", "SWD", Labels::default(), window)
}

/// Analysis `analysis`'s track as `name`, its store holding every item, over `window`.
fn track(
    h: &Host,
    analysis: &str,
    name: &'static str,
    labels: Labels,
    window: std::ops::Range<i64>,
) -> Drawn {
    let a = h.index(analysis).unwrap();
    let store = h.store(a).clone();
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    let schema = h.definition(a).schema.clone();
    let density = Density::of(&schema, store.items(), &map, condition);
    let mut d = Drawn {
        name,
        palette: Palette::from_visuals(&egui::Visuals::default()),
        schema,
        store,
        density,
        labels,
        shown: Shown::new(window, 100.0..2000.0),
        ctx: egui::Context::default(),
    };
    // Fonts and their glyphs laid out once, as a host's frames after its first.
    for _ in 0..3 {
        let out = frame(&mut d);
        d.ctx.tessellate(out.shapes, out.pixels_per_point);
    }
    d
}

fn frame(d: &mut Drawn) -> egui::FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(2000.0, 200.0))),
        ..RawInput::default()
    };
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    d.ctx.run_ui(input, |ui| {
        ui.add(
            Track::new(
                &d.shown,
                d.name,
                &d.schema,
                d.store.items(),
                &d.density,
                &d.labels,
                &d.palette,
                map,
            )
            .parts(true)
            .timebase(Ratio::integer(TICKS_A_SECOND).unwrap()),
        );
    })
}

/// Six transfers in from the session's middle.
fn zoomed_in() -> Drawn {
    let mid = 10 + (TRANSFERS as Tick / 2) * 48 * PERIOD;
    drawn(mid..mid + 6 * 48 * PERIOD)
}

/// Half a transfer: its request and acknowledge bits.
fn bits_in() -> Drawn {
    let mid = 10 + (TRANSFERS as Tick / 2) * 48 * PERIOD;
    drawn(mid..mid + 24 * PERIOD)
}

fn zoomed_out() -> Drawn {
    drawn(0..10 + TRANSFERS as Tick * 48 * PERIOD)
}

/// Six Scan Packets from the cJTAG session's middle, each 150 ticks.
fn cjtag_in() -> Drawn {
    let mut h = cjtag_keeping(all());
    h.run_until(|_| false).unwrap();
    let mid = oscan1().end / 2;
    track(&h, "cjtag", "cJTAG", Labels::default(), mid..mid + 6 * 150)
}

/// ADIv5's accesses over the session's first 600 transfers: boxes a few points wide, each
/// declaring several labels, none of which fits.
fn adi_crowded() -> Drawn {
    let mut h = host(all());
    h.run_until(|_| false).unwrap();
    track(
        &h,
        "adi",
        "ADIv5",
        Labels::default(),
        0..10 + 600 * 48 * PERIOD,
    )
}

/// 600 bytes from the middle of a UART's text, about as many as are drawn before a row counts them.
fn uart_lines() -> Drawn {
    // The line idles first, or no byte would be sure to be one.
    let at = |k, end| if k == 0 { 1_000_000 } else { end };
    let line = uart_line(&log_text(2_000), at);
    let mut h = uart_over(HostOptions::default(), line, false, all());
    h.run_until(|_| false).unwrap();
    let items = h.store(h.index("uart").unwrap()).items();
    let mut bytes = items.keys().filter(|id| id.kind == uart::BYTE);
    let window = bytes.nth(700).unwrap().anchor..bytes.nth(599).unwrap().anchor;
    track(&h, "uart", "UART", Labels::default(), window)
}

#[library_benchmark]
#[bench::bits(setup = bits_in)]
#[bench::zoomed_in(setup = zoomed_in)]
#[bench::zoomed_out(setup = zoomed_out)]
#[bench::cjtag_in(setup = cjtag_in)]
#[bench::crowded(setup = six_hundred)]
#[bench::adi_crowded(setup = adi_crowded)]
#[bench::uart_lines(setup = uart_lines)]
fn track_frame(mut d: Drawn) -> Drawn {
    let out = frame(&mut d);
    black_box(d.ctx.tessellate(out.shapes, out.pixels_per_point));
    d
}

/// What a graph is handed each frame: the parts driving the wire over `d`'s window.
fn paint(d: &Drawn) -> usize {
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    let paints = driver_paints(
        &d.schema,
        d.store.items(),
        &d.density,
        &map,
        &d.shown.window,
        d.shown.plot.end - d.shown.plot.start,
    );
    paints.len()
}

/// 600 transfers from the session's start.
fn six_hundred() -> Drawn {
    drawn(0..10 + 600 * 48 * PERIOD)
}

#[library_benchmark]
#[bench::zoomed_out(setup = zoomed_out)]
#[bench::six_hundred(setup = six_hundred)]
#[bench::zoomed_in(setup = zoomed_in)]
fn driver_paint(d: Drawn) -> Drawn {
    black_box(paint(&d));
    d
}

/// Summary items of one summary kind, `SUMMARIES` of them, each 1 µs long and 10 µs after the
/// last, their reach, as a lane keeps it as they arrive, and the window over the last `shown` of
/// them.
const SUMMARIES: i64 = 100_000;
const SUMMARY_EVERY: Tick = 10_000;

fn summaries(shown: i64) -> (Schema, BTreeMap<Id, Item>, present::Reach, Range<i64>) {
    let schema = Schema::new(vec![KindDecl::new("session").as_summary()]);
    let items: BTreeMap<Id, Item> = (0..SUMMARIES)
        .map(|k| {
            let start = k * SUMMARY_EVERY;
            let mut i = Item::new(Id::new(KindId(0), start), start);
            (i.end, i.status) = (Some(start + 1_000), Some(Status::Complete));
            (i.id, i)
        })
        .collect();
    let reach = present::Reach::of(items.values());
    let end = SUMMARIES * SUMMARY_EVERY;
    (schema, items, reach, end - shown * SUMMARY_EVERY..end)
}

// The summaries returned, so dropping them isn't counted.
#[library_benchmark]
#[bench::apart(args = (300,), setup = summaries)]
#[bench::crowded(args = (3_000,), setup = summaries)]
fn summary_rows(
    (schema, items, reach, window): (Schema, BTreeMap<Id, Item>, present::Reach, Range<i64>),
) -> (Schema, BTreeMap<Id, Item>) {
    let map = Mapping::IDENTITY;
    let rows = present::summary_rows(&schema, &items, &reach, &map, &window, 1_200.0, Tick::MAX);
    black_box((rows.rows.len(), rows.items.len()));
    (schema, items)
}

/// A UART's line at the decoder's own rate, 115,200 baud.
const UART: &str = r#"
[[decode]]
id = "uart"
decoder = "uart"
version = 1
inputs = { line = "TX" }
"#;

/// `recipe` over a recording at `hz` of the lines `names`, their edges `lines` up to `end`, keeping
/// no items and tallying them, as a viewer's pass does. Only the recording's index is read yet.
fn over_recording(
    names: &[&str],
    hz: u64,
    lines: &[Vec<Tick>],
    end: Tick,
    recipe: &str,
) -> Binding {
    let file = digital_file(digital_declaration(names, hz, "t", 6), lines, end);
    let r = Arc::new(Recording::open(Arc::new(file), Cache::new(8 << 20)).unwrap());
    let recipe = Recipe::parse(recipe).unwrap();
    let bound = recipe.bind(&registry(), &r, &[], HostOptions::default());
    let mut bound = bound.unwrap();
    for a in &bound.analyses {
        bound.host.tally(a.id);
    }
    bound
}

fn swd_recording(_: ()) -> Binding {
    let (lines, end) = swd_wires(2_000);
    let recipe = include_str!("../../decoders/recipes/swd.toml");
    over_recording(&["SWCLK", "SWDIO"], SWD_WIRES_HZ, &lines, end, recipe)
}

fn jtag_recording(_: ()) -> Binding {
    let (lines, end) = jtag_wires(400);
    let names = ["TCK", "TMS", "TDI", "TDO"];
    let recipe = include_str!("../../decoders/recipes/jtag-adi.toml");
    over_recording(&names, TICKS_A_SECOND, &lines, end, recipe)
}

fn uart_recording(_: ()) -> Binding {
    let (edges, end) = uart_text(4_000);
    // A recording's line is low at its start, and a UART's idles high.
    let edges = [vec![0], edges].concat();
    over_recording(&["TX"], TICKS_A_SECOND, &[edges], end, UART)
}

#[library_benchmark]
#[bench::swd(args = ((),), setup = swd_recording, teardown = decoded::<1_990>)]
#[bench::jtag(args = ((),), setup = jtag_recording, teardown = decoded::<390>)]
#[bench::uart(args = ((),), setup = uart_recording, teardown = decoded::<4_000>)]
fn recording_session(mut b: Binding) -> Binding {
    b.host.run_until(|_| false).unwrap();
    black_box(b)
}

/// That the wires' own decoder gave at least `LEAST` items, so the count is of a pass that decoded.
fn decoded<const LEAST: usize>(mut b: Binding) {
    let items = b.host.closed(b.analyses[0].id).len();
    assert!(items >= LEAST, "{items} items");
}

library_benchmark_group!(
    name = decode,
    benchmarks = [
        swd_session,
        swd_ignoring,
        cjtag_session,
        jtag_session,
        sessions_session,
        clock_bursts,
        clock_jitter,
        clock_slow,
        uart_session,
        uart_measured,
        uart_sparse,
        i2c_session,
        spi_session,
        recording_session,
        track_frame,
        driver_paint,
        summary_rows
    ]
);

main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = decode
);
