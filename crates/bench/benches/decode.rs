//! Decoding and drawing decoded output, as instructions and estimated cycles under Callgrind, on
//! synthetic SWD: no recording, no file and no query thread, so a count is the pattern's alone.
//!
//! - `swd_session`: SWD, ADIv5 and MEM-AP over 2,000 transfers through the host, from windows already
//!   built: the per-transfer path from framing to admission and delivery.
//! - `cjtag_session`: cJTAG with JTAG stacked on it over an OScan1 session of about 2,700 Scan
//!   Packets: per-bit framing, packets and the TAP engine stacked by pieces.
//! - `sessions_session`: SWD and its sessions stacked on it over the 2,000 transfers: per
//!   transfer, its clocks, its group, its own item and its label read from SWD's.
//! - `clock_bursts`: the clock over 2,000 bursts of 64 periods: per rise, bursts, medians and
//!   groups.
//! - `clock_jitter`: the clock over 40 bursts of 5,000 periods, each one of 16 lengths in no
//!   order: a burst holding more lengths than a few.
//! - `track_frame`: one egui frame, its shapes built and tessellated, of an SWD track over those
//!   transfers, zoomed in on six of them with labels and parts, on half of one with its bits, and
//!   zoomed out on all of them as density bins; and of the cJTAG track over its session, zoomed in
//!   on six Scan Packets, inside the control level that spans them all.
//! - `driver_paint`: the paint by driving role a graph takes from the SWD track's parts each
//!   frame, over 2,000 points: zoomed out on all the transfers, on 600 of them, and on six.
use std::hint::black_box;
use std::sync::atomic::AtomicBool;

use egui::{Pos2, RawInput, Rect, vec2};
use escapement_tickwave_decode::{
    Host, InputSpec, Observed, Schema, Source, SourceError, Span, Store, Tick, TickLength, Window,
    name,
};
use escapement_tickwave_decoders::{adiv5, cjtag, clock, jtag, sessions, swd};
use escapement_tickwave_egui::track::{Density, Labels, Track, condition, driver_paints};
use escapement_tickwave_egui::{Palette, Shown};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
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
}

impl Wires {
    /// Lines from their edges: each low before its first.
    fn of(lines: [Vec<Tick>; 2], end: Tick) -> Self {
        let mut events = vec![];
        for (port, edges) in lines.iter().enumerate() {
            for (k, &at) in edges.iter().enumerate() {
                events.push((at, port as u8, k % 2 == 0));
            }
        }
        events.sort();
        Self { events, end }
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
        Self { events, end }
    }
}

impl Source for Wires {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        _: usize,
        _: &AtomicBool,
    ) -> Result<Option<Window>, SourceError> {
        let mut w = Window::new(from, upto);
        let before = self.events.partition_point(|e| e.0 < from);
        let level = |port: u8| {
            self.events[..before]
                .iter()
                .rev()
                .find(|e| e.1 == port)
                .is_some_and(|e| e.2)
        };
        for port in 0..2 {
            let known = from > 0;
            w.events.push(Observed::Start {
                port,
                level: known.then(|| level(port)),
            });
        }
        if from <= 0 {
            for port in 0..2 {
                w.events.push(Observed::Known {
                    at: 0,
                    port,
                    level: false,
                });
            }
        }
        let after = self.events.partition_point(|e| e.0 < upto.min(self.end));
        for &(at, port, level) in &self.events[before..after] {
            w.events.push(Observed::Edge { at, port, level });
        }
        if self.end < upto {
            w.end = Some(self.end);
        }
        Ok(Some(w))
    }

    fn binding(&self) -> escapement_tickwave_decode::Binding {
        escapement_tickwave_decode::Binding::new([self.end as u64, self.events.len() as u64])
    }

    fn ports(&self) -> Vec<bool> {
        vec![true; 2]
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

/// One clock line rising at `rises`, low between, served from its edges.
struct Clock {
    edges: Vec<Tick>,
    end: Tick,
}

impl Source for Clock {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        _: usize,
        _: &AtomicBool,
    ) -> Result<Option<Window>, SourceError> {
        let mut w = Window::new(from, upto);
        let before = self.edges.partition_point(|&e| e < from);
        w.events.push(Observed::Start {
            port: 0,
            level: (from > 0).then_some(before % 2 == 1),
        });
        if from <= 0 {
            w.events.push(Observed::Known {
                at: 0,
                port: 0,
                level: false,
            });
        }
        let after = self.edges.partition_point(|&e| e < upto.min(self.end));
        for (k, &at) in self.edges[before..after].iter().enumerate() {
            let level = (before + k) % 2 == 0;
            w.events.push(Observed::Edge { at, port: 0, level });
        }
        if self.end < upto {
            w.end = Some(self.end);
        }
        Ok(Some(w))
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

/// TCKC and TMSC at 20 MHz with 1 ns ticks, as the cJTAG tests build them: TMSC changes with TCKC
/// low, and an escape toggles it with TCKC high.
struct Gen {
    t: Tick,
    line: bool,
    edges: [Vec<Tick>; 2],
}

impl Gen {
    fn line_to(&mut self, v: bool) {
        if self.line != v {
            self.edges[1].push(self.t);
            self.line = v;
        }
    }

    fn bit(&mut self, value: bool, toggles: usize) {
        self.t += 10;
        self.line_to(value);
        self.t += 15;
        self.edges[0].push(self.t);
        for _ in 0..toggles {
            self.t += 2;
            let v = !self.line;
            self.line_to(v);
        }
        self.t += 25 - 2 * toggles as Tick;
        self.edges[0].push(self.t);
    }

    fn tms(&mut self, seq: &[u8]) {
        for &b in seq {
            self.bit(b == 1, 0);
        }
    }

    fn oscan1(&mut self, tms: bool, tdi: bool, tdo: bool) {
        self.bit(!tdi, 0);
        self.bit(tms, 0);
        self.bit(tdo, 0);
    }

    fn check(&mut self) {
        for _ in 0..4 {
            self.bit(false, 0);
        }
    }
}

/// A DR scan from Run-Test/Idle shifting `n` bits, back to Run-Test/Idle; zero-bit for 0.
fn dr_scan(n: u32) -> Vec<u8> {
    if n == 0 {
        return vec![1, 0, 1, 1, 0];
    }
    let mut v = vec![1, 0, 0];
    v.extend(std::iter::repeat_n(0, n as usize - 1));
    v.extend([1, 1, 0]);
    v
}

fn command(opcode: u8, operand: u8) -> Vec<u8> {
    let mut v = dr_scan(u32::from(opcode));
    v.extend(dr_scan(u32::from(operand)));
    v
}

/// The probe's activation into OScan1, then JTAG clocks as Scan Packets: IR and DR scans of a
/// 36-bit width, as the project's captures hold, about 2,700 packets in all.
fn oscan1() -> Wires {
    let mut g = Gen {
        t: 1_000,
        line: false,
        edges: Default::default(),
    };
    g.bit(true, 10);
    let mut jscan = vec![1, 1, 1, 1, 1, 0];
    jscan.extend([1, 0, 1, 1, 0, 1, 0, 1, 1, 0]);
    jscan.extend(dr_scan(1));
    jscan.extend(command(1, 1));
    jscan.extend(command(3, 9));
    g.tms(&jscan);
    g.check();
    for (opcode, operand) in [(0, 4), (7, 0), (0, 1)] {
        for b in command(opcode, operand) {
            g.oscan1(b == 1, false, true);
        }
        g.oscan1(false, false, true);
        g.check();
    }
    // From Run-Test/Idle, where the activation leaves the TAPC: in the Advanced Protocol,
    // Test-Logic-Reset would bring back the Standard Protocol.
    for &b in &[0u8, 0] {
        g.oscan1(b == 1, true, true);
    }
    for k in 0..60u64 {
        for &b in &[1u8, 0, 0] {
            g.oscan1(b == 1, true, true);
        }
        for i in 0..36 {
            let v = (k * 2_654_435_761) >> (i % 32) & 1 == 1;
            g.oscan1(i == 35, v, !v);
        }
        for &b in &[1u8, 0, 0, 0] {
            g.oscan1(b == 1, true, true);
        }
    }
    let end = g.t + 100;
    Wires::of(g.edges, end)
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
            cjtag::definition(),
            InputSpec::Wire {
                source: Box::new(oscan1()),
                local: None,
            },
            cjtag::Cjtag::factory(1 << 16),
            &[cjtag::assume_qualified(true)],
            keep.clone(),
        )
        .unwrap();
    h.add(
        name("jtag"),
        jtag::definition(),
        InputSpec::Upstream(c),
        jtag::Jtag::factory(1 << 16),
        &[],
        keep,
    )
    .unwrap();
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
            swd::definition(),
            InputSpec::Wire {
                source: Box::new(Wires::new()),
                local: None,
            },
            swd::Swd::factory(4096),
            &[],
            keep.clone(),
        )
        .unwrap();
    let a = h
        .add(
            name("adi"),
            adiv5::adi_definition(),
            InputSpec::Upstream(s),
            adiv5::Adi::factory(),
            &[],
            keep.clone(),
        )
        .unwrap();
    h.add(
        name("mem"),
        adiv5::mem_definition(),
        InputSpec::Upstream(a),
        adiv5::Mem::factory(),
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

/// SWD and its sessions over the session, counting their items only.
fn sessions_host(_: ()) -> Host {
    let mut h = Host::default();
    let s = h
        .add(
            name("swd"),
            swd::definition(),
            InputSpec::Wire {
                source: Box::new(Wires::new()),
                local: None,
            },
            swd::Swd::factory(4096),
            &[],
            vec![],
        )
        .unwrap();
    h.add(
        name("sessions"),
        sessions::definition(),
        InputSpec::Upstream(s),
        sessions::Sessions::factory(),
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
    clock_over(edges, at)
}

#[library_benchmark]
#[bench::counted(args = ((),), setup = clock_host)]
fn clock_bursts(mut h: Host) -> Host {
    h.run_until(|_| false).unwrap();
    black_box(&h);
    h
}

/// The clock alone over `edges`, ending at `end`, counting its items only.
fn clock_over(edges: Vec<Tick>, end: Tick) -> Host {
    let mut h = Host::default();
    h.add(
        name("clock"),
        clock::definition(),
        InputSpec::Wire {
            source: Box::new(Clock { edges, end }),
            local: None,
        },
        clock::Clock::factory(1 << 16),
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
    clock_over(edges, at)
}

#[library_benchmark]
#[bench::counted(args = ((),), setup = jitter_host)]
fn clock_jitter(mut h: Host) -> Host {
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

#[library_benchmark]
#[bench::bits(setup = bits_in)]
#[bench::zoomed_in(setup = zoomed_in)]
#[bench::zoomed_out(setup = zoomed_out)]
#[bench::cjtag_in(setup = cjtag_in)]
#[bench::crowded(setup = six_hundred)]
#[bench::adi_crowded(setup = adi_crowded)]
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

library_benchmark_group!(
    name = decode,
    benchmarks = [
        swd_session,
        cjtag_session,
        sessions_session,
        clock_bursts,
        clock_jitter,
        track_frame,
        driver_paint
    ]
);

main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = decode
);
