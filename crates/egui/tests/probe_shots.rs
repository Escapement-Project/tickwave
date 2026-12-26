//! Screenshots of the probe for Escapement, at the window sizes verge's own tests use, in the day
//! and the night face, rendered through egui_kittest's wgpu renderer:
//!
//!     TICKWAVE_SHOTS=DIR TICKWAVE_SYNTH=synth-600.tickwave \
//!         cargo test -p escapement-tickwave-egui --features face --test probe_shots -- --ignored
//!
//! `TICKWAVE_SYNTH` is crates/view/examples/synth.rs's recording at 100,000 samples a second over
//! 600 s, with V and I samples, a range flag, `under_range` and DIO lanes, as verge's energy
//! captures have when they record DIO pins, and a marker every minute. Each picture shows a
//! reading: in the I row, a tall row; over a marker in it; over a DIO lane; crowded; and over the
//! time axis in a recording of one digital lane, identify-swd's SWCLK. At 1080x700 alone, a spiky I
//! trace zoomed out, its columns spanning the row: the reading beside the row, under it with the
//! DIO lanes, over the time axis with the I row alone.

#![cfg(feature = "face")]

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::{Pos2, Rect};
use egui_kittest::Harness;
use escapement_tickwave_desktop::{DAY, NIGHT};
use escapement_tickwave_egui::{Flag, Graph, Palette, Shown, Strip, ViewState, Viewer, Window};
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Exact, IntCoding, SourceFormat,
    SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

/// A lane's height and the time axis's, as the graph lays them out, in points.
const LANE: f32 = 24.0;
const AXIS: f32 = 24.0;
const STRIP: f32 = 64.0;
const SPACE: f32 = 8.0;
/// verge's tests' window sizes, in points.
const SIZES: [(f32, f32); 4] = [
    (1080.0, 700.0),
    (860.0, 640.0),
    (2560.0, 1440.0),
    (600.0, 300.0),
];

struct Host {
    viewer: Option<Viewer>,
    state: ViewState,
    face: Face,
    trace: Option<usize>,
    flags: Vec<Flag<'static>>,
    lanes: Vec<usize>,
    /// The graph's rect and what it drew in the last frame.
    rect: Rect,
    shown: Option<Shown>,
}

/// A face's page, and the palette drawn on it.
struct Face {
    page: egui::Color32,
    palette: Palette,
}

/// The desktop face whose trace is in `--series-verge`, as a page naming the series draws it.
fn face(night: bool) -> Face {
    let face = if night { &NIGHT } else { &DAY };
    let mut palette = Palette::from(face);
    palette.trace = Some(face.series_verge);
    Face {
        page: face.page,
        palette,
    }
}

fn theme(night: bool) -> egui::Theme {
    if night {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    }
}

fn harness(path: &Path, size: (f32, f32), window: Window) -> Harness<'static, Host> {
    let host = Host {
        viewer: None,
        state: {
            let mut state = ViewState::default();
            state.window = window;
            state
        },
        face: face(false),
        trace: None,
        flags: Vec::new(),
        lanes: Vec::new(),
        rect: Rect::NOTHING,
        shown: None,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(size.0, size.1))
        .with_context_setup(escapement_tickwave_desktop::install)
        .with_theme(theme(false))
        .wgpu()
        .build_ui_state(
            |ui, host: &mut Host| {
                let Some(viewer) = &host.viewer else { return };
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0.0, host.face.page);
                let palette = &host.face.palette;
                let graph = match host.trace {
                    Some(t) => Graph::new(viewer, &mut host.state, palette, t)
                        .height(ui.available_height() - STRIP - SPACE),
                    None => Graph::lanes_only(viewer, &mut host.state, palette),
                };
                let response = ui.add(
                    graph
                        .motion(false)
                        .flags(&host.flags)
                        .lanes(&host.lanes)
                        .include_zero(true),
                );
                (host.rect, host.shown) = (response.rect, Graph::shown(&response));
                if host.trace.is_some() {
                    ui.add_space(SPACE);
                    ui.add(
                        Strip::new(viewer, &mut host.state, &host.face.palette)
                            .include_zero(true)
                            .height(STRIP),
                    );
                }
            },
            host,
        );
    let viewer = Viewer::open(&h.ctx, path).unwrap();
    let names = viewer.recording(|r| {
        r.channels()
            .iter()
            .map(|c| c.name.clone())
            .collect::<Vec<_>>()
    });
    let host = h.state_mut();
    host.trace = names.iter().position(|n| n == "I");
    let under = names.iter().position(|n| n == "under_range");
    let flag = host.trace.zip(under).map(|(trace, channel)| Flag {
        trace,
        channel,
        word: Some("under range"),
    });
    host.flags = flag.into_iter().collect();
    host.lanes = match host.trace {
        Some(_) => (0..names.len())
            .filter(|&i| names[i].starts_with("DIO"))
            .collect(),
        None => vec![0],
    };
    host.viewer = Some(viewer);
    h
}

/// 20 s of I at 1,000 samples a second in nA, about 2 mA with a 40 mA spike every seventh one, as a
/// radio's bursts draw; DIO0 a 5 Hz square wave and DIO1 to DIO3 low; at 1 MHz.
fn spiky(path: &Path) {
    let int = |den| AnalogCoding::Int(IntCoding::new(32, false).with_scale(Exact::new(1, den)));
    let channel = |name: &str, data| {
        DeclaredChannel::new(name.into(), data).with_source_name(name.to_lowercase())
    };
    let analog = |unit: &str, den| {
        DeclaredKind::analog(unit.into(), Ratio::integer(1000).unwrap(), int(den))
            .with_significant(Some(4))
    };
    let digital = || DeclaredKind::digital(false);
    let timebase = Ratio::integer(1_000_000).unwrap();
    let declaration = Declaration::new(
        timebase,
        vec![
            channel("V", analog("V", 1000)),
            channel("I", analog("A", 1_000_000_000)),
            channel("under_range", digital()),
            channel("DIO0", digital()),
            channel("DIO1", digital()),
            channel("DIO2", digital()),
            channel("DIO3", digital()),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("verge-energy".into()),
            timebase,
        )],
    )
    .with_overview_shift(20);
    let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
    let mut out = w.take_output();
    w.run(0, 0, 0).unwrap();
    w.run(1, 0, 0).unwrap();
    for i in 0..20_000u64 {
        let tick = i as i64 * 1000;
        if i > 0 && i.is_multiple_of(1000) {
            w.flush(tick).unwrap();
        }
        if i > 0 && i.is_multiple_of(100) {
            w.edge(3, tick).unwrap();
        }
        let noise = ((i * 2_654_435_761) >> 20) & 0x3ffff;
        let code = if i.is_multiple_of(7) {
            40_000_000
        } else {
            2_000_000
        } + noise;
        w.sample(0, 3300u64).unwrap();
        w.sample(1, code).unwrap();
    }
    out.extend(w.take_output());
    let length = 20_000_000;
    out.extend(
        w.finish(length, &[length; 5], Finish::default())
            .unwrap()
            .tail,
    );
    std::fs::write(path, out).unwrap();
}

/// Steps until the answer is for the window on screen, then draws it.
fn settle(h: &mut Harness<'_, Host>) {
    for _ in 0..4000 {
        h.step();
        let host = h.state();
        if let Some(a) = host.viewer.as_ref().unwrap().answer() {
            let window = host.state.window.resolve(a.extent.as_ref(), None);
            if a.window == window && !host.viewer.as_ref().unwrap().busy() {
                h.step();
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("no answer");
}

/// The x of `tick` across the plot the last frame drew.
fn x_of(h: &Harness<'_, Host>, tick: i64) -> f32 {
    let s = h.state().shown.clone().unwrap();
    let (w, plot) = (s.window, s.plot);
    plot.start
        + ((tick - w.start) as f64 / (w.end - w.start) as f64) as f32 * (plot.end - plot.start)
}

/// The middle of lane `i`, the lanes under the trace over the time axis.
fn lane_y(h: &Harness<'_, Host>, i: usize) -> f32 {
    let host = h.state();
    let top = host.rect.bottom() - AXIS - host.lanes.len() as f32 * LANE;
    top + (i as f32 + 0.5) * LANE
}

/// The pointer at `p`, rested past the tooltip's delay and any measurement, then rendered to
/// `<name>-<size>-<face>.png` in both faces.
fn shoot(h: &mut Harness<'_, Host>, dir: &Path, name: &str, p: Pos2) {
    h.event(egui::Event::PointerMoved(p));
    for _ in 0..60 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    let size = h.ctx.content_rect().size();
    for night in [false, true] {
        h.state_mut().face = face(night);
        h.ctx.set_theme(theme(night));
        h.step();
        h.step();
        let face = if night { "night" } else { "day" };
        let file = format!("{name}-{}x{}-{face}.png", size.x, size.y);
        h.render().unwrap().save(dir.join(file)).unwrap();
    }
}

#[test]
#[ignore = "renders the probe's screenshots with wgpu into TICKWAVE_SHOTS"]
fn probe_shots() {
    let dir = PathBuf::from(std::env::var("TICKWAVE_SHOTS").expect("TICKWAVE_SHOTS"));
    let synth = PathBuf::from(std::env::var("TICKWAVE_SYNTH").expect("TICKWAVE_SYNTH"));
    let swd =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/identify-swd.tickwave");
    std::fs::create_dir_all(&dir).unwrap();
    // The synthetic recording's 96 MHz ticks.
    let s = |seconds: f64| (seconds * 96e6) as i64;
    for size in SIZES {
        // In the I row, a tall row, beside the pointer.
        let window: Range<i64> = s(120.0)..s(120.01);
        let mut h = harness(&synth, size, Window::At(window));
        settle(&mut h);
        let top = h.state().rect.top();
        let p = Pos2::new(
            x_of(&h, s(120.004)),
            top + (lane_y(&h, 0) - LANE / 2.0 - top) * 0.4,
        );
        shoot(&mut h, &dir, "i-row", p);
        // Over the marker at 210 s, in the I row: synth's are at 30 s past each minute.
        h.state_mut().state.window = Window::At(s(209.995)..s(210.005));
        settle(&mut h);
        let p = Pos2::new(
            x_of(&h, s(210.0)) + 1.0,
            top + (lane_y(&h, 0) - LANE / 2.0 - top) * 0.5,
        );
        shoot(&mut h, &dir, "marker-i-row", p);
        // Over DIO0, its 10 Hz square wave: a pulse and its period, marked.
        h.state_mut().state.window = Window::At(s(300.0)..s(300.3));
        settle(&mut h);
        let p = Pos2::new(x_of(&h, s(300.12)), lane_y(&h, 0));
        shoot(&mut h, &dir, "dio-lane", p);
        // The whole recording: DIO2's millisecond pulses crowd every pixel.
        h.state_mut().state.window = ViewState::default().window;
        settle(&mut h);
        let p = Pos2::new(x_of(&h, s(300.0)), lane_y(&h, 2));
        shoot(&mut h, &dir, "crowded", p);
        // One digital lane, no room above or below it: over the time axis.
        let mut h = harness(&swd, size, Window::At(376_719_200..376_721_000));
        settle(&mut h);
        let p = Pos2::new(x_of(&h, 376_719_700), lane_y(&h, 0));
        shoot(&mut h, &dir, "one-lane-axis", p);
    }
    // A spiky I zoomed out over its 20 s: no place in the row is clear of it.
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("spiky.tickwave");
    spiky(&path);
    let mut h = harness(&path, SIZES[0], Window::At(0..20_000_000));
    settle(&mut h);
    let top = h.state().rect.top();
    let p = Pos2::new(
        x_of(&h, 10_000_000),
        top + (lane_y(&h, 0) - LANE / 2.0 - top) * 0.5,
    );
    shoot(&mut h, &dir, "spiky-i-row-dio", p);
    h.state_mut().lanes.clear();
    settle(&mut h);
    let p = Pos2::new(x_of(&h, 10_000_000), h.state().rect.center().y);
    shoot(&mut h, &dir, "spiky-i-row-alone", p);
}
