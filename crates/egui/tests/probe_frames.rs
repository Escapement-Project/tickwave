//! The probe's costs, wall-clock, for the caller to hold to one core:
//!
//!     TICKWAVE_SYNTH=synth-600.tickwave taskset -c 0 cargo test --release \
//!         -p escapement-tickwave-egui --test probe_frames -- --ignored --nocapture
//!
//! `TICKWAVE_SYNTH` is crates/view/examples/synth.rs's recording at 100,000 pairs a second over
//! 600 s. Each case prints a JSON line.
//!
//! - A frame's time, laid out and tessellated, with the pointer moving a point a frame across the
//!   trace's row, DIO0 or DIO2, the probe on and off: on the recording over 10 s, unpaced; and
//!   live at 100,000 pairs a second (the demo's recorder, 600 s in), following 10 s, a frame every
//!   16.7 ms, each after a second of frames unmeasured. With the frames that drew a reading, and
//!   those whose reading's tick moved from the frame before.
//! - The rest: the pointer still in a pulse whose edges lie past the answer until its figures
//!   show, in ms, and the `measure` span on the viewer's query thread. On the recording, DIO1's
//!   half-second pulses and DIO3's 30 s ones, each in a window 10 ms wide of its own. Live,
//!   following 100 ms, the pointer 75 ms behind now, while every snapshot runs a follow-up, with
//!   the `query job` and `snapshot` spans meanwhile: DIO3's pulse and `range`'s, read in turn
//!   400 ms apart, so each is measured afresh where it began before the answer; then 5 s still on
//!   DIO3, its open pulse measured again after each rest.
#![cfg(feature = "live")]

#[allow(
    dead_code,
    reason = "the demo's recorder, of which this takes what a live case needs"
)]
#[path = "../examples/demo/live.rs"]
mod live;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Pos2, RawInput, Rect, vec2};
use escapement_tickwave_egui::{Flag, Graph, Palette, ViewState, Viewer, Window};
use tracing::span::{Attributes, Id};
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{Layer, Registry};

/// verge's window, 1,080 by 700 points.
const SIZE: egui::Vec2 = vec2(1080.0, 700.0);
/// The time axis's height and a lane's, as the graph lays them out.
const AXIS: f32 = 24.0;
const LANE: f32 = 24.0;
const FRAMES: usize = 300;
const PACE: Duration = Duration::from_micros(16_667);
const SECOND: i64 = 96_000_000;

/// The time of each closed span of the names it keeps, in ms.
#[derive(Clone, Default)]
struct Spans(Arc<Mutex<HashMap<&'static str, Vec<f64>>>>);

struct Opened(Instant);

impl<S: tracing::Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Spans {
    fn on_new_span(&self, _: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(Opened(Instant::now()));
        }
    }

    fn on_close(&self, id: Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(&id) else { return };
        let name = span.name();
        if !matches!(name, "measure" | "query job" | "snapshot") {
            return;
        }
        if let Some(Opened(t)) = span.extensions().get::<Opened>() {
            let ms = t.elapsed().as_secs_f64() * 1e3;
            self.0.lock().unwrap().entry(name).or_default().push(ms);
        }
    }
}

impl Spans {
    fn take(&self, name: &str) -> Vec<f64> {
        self.0.lock().unwrap().remove(name).unwrap_or_default()
    }
}

/// The count, median, p95 and max of `v`.
fn summary(mut v: Vec<f64>) -> String {
    if v.is_empty() {
        return "null".into();
    }
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    format!(
        "{{\"n\": {}, \"median\": {:.3}, \"p95\": {:.3}, \"max\": {:.3}}}",
        v.len(),
        at(0.5),
        at(0.95),
        v[v.len() - 1]
    )
}

struct Host {
    ctx: egui::Context,
    viewer: Arc<Viewer>,
    state: ViewState,
    palette: Palette,
    trace: usize,
    flags: Vec<Flag<'static>>,
    lanes: Vec<usize>,
    probe: bool,
    now: Option<i64>,
    /// egui's clock, wall-clock from here, so a rest takes its time.
    start: Instant,
    /// The graph's rect, where its plot lies across it, and the tick read and whether it waits
    /// on a measurement, last frame.
    rect: Rect,
    plot: std::ops::Range<f32>,
    reading: Option<(i64, bool)>,
}

impl Host {
    fn new(viewer: Arc<Viewer>, ctx: egui::Context, window: Window) -> Self {
        let names = viewer.recording(|r| {
            (r.channels().iter())
                .map(|c| c.name.clone())
                .collect::<Vec<_>>()
        });
        let by = |n: &str| names.iter().position(|x| x == n);
        let mut state = ViewState::default();
        state.window = window;
        Self {
            ctx,
            viewer,
            state,
            palette: Palette::from_visuals(&egui::Visuals::default()),
            trace: by("I").unwrap(),
            flags: (by("under_range").into_iter())
                .map(|channel| Flag {
                    trace: by("I").unwrap(),
                    channel,
                    word: Some("under range"),
                })
                .collect(),
            lanes: ["DIO0", "DIO1", "DIO2", "DIO3"]
                .map(|n| by(n).unwrap())
                .into(),
            probe: true,
            now: None,
            start: Instant::now(),
            rect: Rect::NOTHING,
            plot: 0.0..0.0,
            reading: None,
        }
    }

    /// A frame with `event`, laid out and tessellated; its time in ms.
    fn frame(&mut self, event: Option<egui::Event>) -> f64 {
        let t = Instant::now();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)),
            time: Some(self.start.elapsed().as_secs_f64()),
            events: event.into_iter().collect(),
            ..RawInput::default()
        };
        let mut shown = None;
        let out = self.ctx.run_ui(input, |ui| {
            let response = ui.add(
                Graph::new(&self.viewer, &mut self.state, &self.palette, self.trace)
                    .flags(&self.flags)
                    .lanes(&self.lanes)
                    .include_zero(true)
                    .now(self.now)
                    .probe(self.probe)
                    .motion(false),
            );
            shown = Graph::shown(&response).map(|s| (response.rect, s));
        });
        std::hint::black_box(self.ctx.tessellate(out.shapes, out.pixels_per_point));
        let ms = t.elapsed().as_secs_f64() * 1e3;
        if let Some((rect, s)) = shown {
            self.rect = rect;
            self.plot = s.plot;
            self.reading = s.reading.map(|r| (r.tick, r.measuring));
        }
        ms
    }

    /// Frames until the answer is in and nothing is under way.
    fn settle(&mut self, live: Option<&live::Live>) {
        let t = Instant::now();
        let mut quiet = 0;
        while quiet < 5 {
            self.now = live.and_then(live::Live::now);
            self.frame(None);
            // A recording being written runs a follow-up after each snapshot: its answer is in
            // once there is one.
            let done = self.viewer.answer().is_some() && (live.is_some() || !self.viewer.busy());
            quiet = if done { quiet + 1 } else { 0 };
            assert!(t.elapsed() < Duration::from_secs(120), "no answer");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The x `across` of the plot's width from its left.
    fn x(&self, across: f32) -> f32 {
        self.plot.start + across * (self.plot.end - self.plot.start)
    }

    /// The middle of the trace's row, and of lane `i`.
    fn rows(&self, i: usize) -> (f32, f32) {
        let top = self.rect.bottom() - AXIS - self.lanes.len() as f32 * LANE;
        let lane = top + (i as f32 + 0.5) * LANE;
        ((self.rect.top() + top) / 2.0, lane)
    }
}

/// A second of frames, unmeasured, paced where `live` gives the host's now: the first few hundred
/// milliseconds of frames in a process run at about half the speed of the rest, so whichever case
/// ran first would carry them.
fn warm(host: &mut Host, live: Option<&live::Live>) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(1) {
        let t = Instant::now();
        host.now = live.and_then(live::Live::now);
        host.frame(None);
        if live.is_some()
            && let Some(rest) = PACE.checked_sub(t.elapsed())
        {
            std::thread::sleep(rest);
        }
    }
}

/// `FRAMES` frames with the pointer a point further across at height `y` each, paced where
/// `live` gives the host's now: each frame's time, the frames that drew a reading, and those
/// whose reading's tick moved.
fn sweep(host: &mut Host, y: f32, live: Option<&live::Live>) -> (Vec<f64>, usize, usize) {
    let (left, right) = (host.rect.left() + 100.0, host.rect.right() - 20.0);
    let (mut times, mut read, mut moved) = (Vec::with_capacity(FRAMES), 0, 0);
    let mut last = None;
    for k in 0..FRAMES {
        let t = Instant::now();
        host.now = live.and_then(live::Live::now);
        let x = left + (k as f32) % (right - left);
        times.push(host.frame(Some(egui::Event::PointerMoved(Pos2::new(x, y)))));
        let tick = host.reading.map(|r| r.0);
        read += usize::from(tick.is_some());
        moved += usize::from(tick.is_some() && tick != last);
        last = tick;
        if live.is_some()
            && let Some(rest) = PACE.checked_sub(t.elapsed())
        {
            std::thread::sleep(rest);
        }
    }
    host.frame(Some(egui::Event::PointerGone));
    (times, read, moved)
}

/// The pointer still at `across` of the plot's width on lane `i`, a frame every 16.7 ms, until
/// the reading there shows figures: the time from the first frame, in ms, where that frame's
/// reading was waiting on a measurement; None where it read at once.
fn rest(host: &mut Host, i: usize, across: f32, live: Option<&live::Live>) -> Option<f64> {
    let (_, y) = host.rows(i);
    let p = Pos2::new(host.x(across), y);
    let t = Instant::now();
    let mut event = Some(egui::Event::PointerMoved(p));
    let mut waited = false;
    loop {
        let started = Instant::now();
        host.now = live.and_then(live::Live::now);
        host.frame(event.take());
        match host.reading {
            Some((_, true)) => waited = true,
            Some((_, false)) => break,
            None => panic!("no reading on lane {i}"),
        }
        assert!(t.elapsed() < Duration::from_secs(20), "never measured");
        if let Some(rest) = PACE.checked_sub(started.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    let ms = t.elapsed().as_secs_f64() * 1e3;
    host.frame(Some(egui::Event::PointerGone));
    waited.then_some(ms)
}

#[test]
#[ignore = "prints wall-clock figures; run held to one core"]
fn probe_frames() {
    let spans = Spans::default();
    let subscriber = Registry::default().with(spans.clone());
    tracing::subscriber::set_global_default(subscriber).unwrap();
    let synth = PathBuf::from(std::env::var("TICKWAVE_SYNTH").expect("TICKWAVE_SYNTH"));
    let frames = |case: &str, (times, read, moved): (Vec<f64>, usize, usize)| {
        println!(
            "{{\"case\": \"{case}\", \"frame ms\": {}, \"read\": {read}, \"moved\": {moved}}}",
            summary(times)
        );
    };
    let rests = |case: &str, waits: Vec<f64>, spans: &Spans| {
        println!(
            "{{\"case\": \"{case}\", \"still to figures ms\": {}, \"measure ms\": {}, \
             \"query job ms\": {}, \"snapshot ms\": {}}}",
            summary(waits),
            summary(spans.take("measure")),
            summary(spans.take("query job")),
            summary(spans.take("snapshot")),
        );
    };

    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &synth).unwrap());
    let mut host = Host::new(viewer, ctx, Window::At(300 * SECOND..310 * SECOND));
    for probe in [true, false] {
        // The probe asks for the flag channel's columns: its answer lands before the frames.
        host.probe = probe;
        host.settle(None);
        warm(&mut host, None);
        let on = if probe { "on" } else { "off" };
        for (row, i) in [("trace", None), ("DIO0", Some(0)), ("DIO2", Some(2))] {
            let (trace, lane) = host.rows(i.unwrap_or(0));
            let y = if i.is_some() { lane } else { trace };
            frames(
                &format!("finished {row} probe {on}"),
                sweep(&mut host, y, None),
            );
        }
    }
    host.probe = true;
    spans.take("measure");
    spans.take("query job");
    // DIO1 high over the first half of each second, DIO3's edges 30 s apart, at 29.5 s.
    let mut waits = Vec::new();
    for k in 0..20 {
        let at = (20 + 27 * k) * SECOND + SECOND / 4;
        host.state.window = Window::At(at - SECOND / 200..at + SECOND / 200);
        host.settle(None);
        spans.take("query job");
        waits.extend(rest(&mut host, 1, 0.5, None));
    }
    rests("finished DIO1 rest", waits, &spans);
    let mut waits = Vec::new();
    for k in 0..15 {
        let at = (45 + 37 * k) * SECOND;
        host.state.window = Window::At(at - SECOND / 200..at + SECOND / 200);
        host.settle(None);
        spans.take("query job");
        waits.extend(rest(&mut host, 3, 0.5, None));
    }
    rests("finished DIO3 rest", waits, &spans);
    drop(host);

    let ctx = egui::Context::default();
    let (viewer, recorder) = live::start(&ctx, 100_000, None, 600).unwrap();
    let mut host = Host::new(viewer, ctx, Window::Follow { span: 10 * SECOND });
    for probe in [true, false] {
        host.probe = probe;
        host.settle(Some(&recorder));
        warm(&mut host, Some(&recorder));
        let on = if probe { "on" } else { "off" };
        for (row, i) in [("trace", None), ("DIO0", Some(0)), ("DIO2", Some(2))] {
            let (trace, lane) = host.rows(i.unwrap_or(0));
            let y = if i.is_some() { lane } else { trace };
            frames(
                &format!("live {row} probe {on}"),
                sweep(&mut host, y, Some(&recorder)),
            );
        }
    }
    host.probe = true;
    let range = host.viewer.recording(|r| {
        (r.channels().iter())
            .position(|c| c.name == "range")
            .unwrap()
    });
    host.lanes.push(range);
    host.state.window = Window::Follow { span: SECOND / 10 };
    host.settle(Some(&recorder));
    // 75 ms behind now.
    let across = 0.25;
    spans.take("measure");
    spans.take("query job");
    spans.take("snapshot");
    let mut waits = Vec::new();
    for _ in 0..10 {
        for lane in [3, 4] {
            waits.extend(rest(&mut host, lane, across, Some(&recorder)));
            // The pointer away 400 ms, so a pulse that began in the answer has left it.
            let away = Instant::now();
            while away.elapsed() < Duration::from_millis(400) {
                let t = Instant::now();
                host.now = recorder.now();
                host.frame(None);
                if let Some(rest) = PACE.checked_sub(t.elapsed()) {
                    std::thread::sleep(rest);
                }
            }
        }
    }
    rests("live DIO3 and range rest", waits, &spans);
    let (_, y) = host.rows(3);
    let p = Pos2::new(host.x(across), y);
    let mut event = Some(egui::Event::PointerMoved(p));
    let still = Instant::now();
    while still.elapsed() < Duration::from_secs(5) {
        let t = Instant::now();
        host.now = recorder.now();
        host.frame(event.take());
        if let Some(rest) = PACE.checked_sub(t.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    rests("live DIO3 still 5 s", Vec::new(), &spans);
}
