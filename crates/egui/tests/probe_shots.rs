//! Screenshots of the probe for Escapement, at the window sizes verge's own tests use, in the day
//! and the night face, rendered through egui_kittest's wgpu renderer:
//!
//!     TICKWAVE_SHOTS=DIR TICKWAVE_SYNTH=synth-600.tickwave \
//!         cargo test -p escapement-tickwave-egui --test probe_shots -- --ignored
//!
//! `TICKWAVE_SYNTH` is crates/view/examples/synth.rs's recording at 100,000 pairs a second over
//! 600 s, laid out as verge's energy captures are, a marker every minute. Each picture shows a
//! reading: in the I row, a tall row; over a marker in it; over a DIO lane; crowded; and over the
//! time axis in a recording of one digital lane, identify-swd's SWCLK.

#[path = "../examples/demo/tokens.rs"]
mod tokens;

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::{Pos2, Rect};
use egui_kittest::Harness;
use escapement_tickwave_egui::{Graph, Shown, Strip, ViewState, Viewer, Window};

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
    face: tokens::Face,
    trace: Option<usize>,
    flag: Option<usize>,
    lanes: Vec<usize>,
    /// The graph's rect and what it drew in the last frame.
    rect: Rect,
    shown: Option<Shown>,
}

fn face(night: bool) -> tokens::Face {
    let mut face = tokens::face(night).unwrap();
    face.palette.trace = Some(face.series);
    face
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
        flag: None,
        lanes: Vec::new(),
        rect: Rect::NOTHING,
        shown: None,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(size.0, size.1))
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
                        .flag(host.flag)
                        .flag_word("under range")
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
    host.flag = names.iter().position(|n| n == "under_range");
    host.lanes = match host.trace {
        Some(_) => (0..names.len())
            .filter(|&i| names[i].starts_with("DIO"))
            .collect(),
        None => vec![0],
    };
    host.viewer = Some(viewer);
    h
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
        h.ctx.set_visuals(tokens::visuals(&h.state().face));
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
}
