//! Screenshots of a graph with its strip, in the day and the night face, rendered through
//! egui_kittest's wgpu renderer, and of the same graph shaped, its grips and bars drawn, then with
//! the pointer on a grip:
//!
//!     TICKWAVE_SHOTS=DIR TICKWAVE_HOUR=hour-100k.tickwave \
//!         cargo test -p escapement-tickwave-egui --features face --test shots -- --ignored
//!
//! `TICKWAVE_HOUR` is the synthetic hour crates/view/examples/synth.rs writes at 100,000 pairs a
//! second; without it the hour's pictures are left out. The adapter that rendered them is written
//! to `adapter.txt` beside them.

#![cfg(feature = "face")]

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use escapement_tickwave_desktop::{DAY, NIGHT};
use escapement_tickwave_egui::{
    Flag, Graph, Palette, ShapeState, Strip, ViewState, Viewer, ViewerOptions, Window,
};
use escapement_tickwave_view::Bytes;

struct Host {
    viewer: Option<Viewer>,
    state: ViewState,
    face: Face,
    trace: usize,
    flags: Vec<Flag<'static>>,
    lanes: Vec<usize>,
    /// The rows' moves and kept spans, where the graph shapes them, and the names shown.
    shape: Option<ShapeState>,
    names: Vec<(usize, &'static str)>,
}

const SIZE: egui::Vec2 = egui::vec2(1280.0, 720.0);
const STRIP: f32 = 64.0;
const SPACE: f32 = 8.0;

/// `flag` marking the samples of `trace`.
fn flags_of(trace: usize, flag: Option<usize>) -> Vec<Flag<'static>> {
    let marks = |channel| Flag {
        trace,
        channel,
        word: None,
    };
    flag.map(marks).into_iter().collect()
}

/// A face's page, and the palette drawn on it.
struct Face {
    page: egui::Color32,
    palette: Palette,
}

/// The desktop face whose trace is in `--series-verge`, as a page naming the series draws it.
fn series_face(night: bool) -> Face {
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

/// A harness showing `path` over `window`, its channels picked by name as the demo picks them.
fn harness(path: &Path, window: Window) -> Harness<'static, Host> {
    let face = series_face(false);
    let host = Host {
        viewer: None,
        state: {
            let mut state = ViewState::default();
            state.window = window;
            state
        },
        face,
        trace: 0,
        flags: Vec::new(),
        lanes: Vec::new(),
        shape: None,
        names: Vec::new(),
    };
    let mut h = Harness::builder()
        .with_size(SIZE)
        .with_context_setup(escapement_tickwave_desktop::install)
        .with_theme(theme(false))
        .wgpu()
        .build_ui_state(
            |ui, host: &mut Host| {
                let Some(viewer) = &host.viewer else { return };
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0.0, host.face.page);
                let graph = Graph::new(viewer, &mut host.state, &host.face.palette, host.trace)
                    .motion(false)
                    .flags(&host.flags)
                    .lanes(&host.lanes)
                    .include_zero(true)
                    .names(&host.names)
                    .height(ui.available_height() - STRIP - SPACE);
                let graph = match &mut host.shape {
                    Some(shape) => graph.shaping(shape),
                    None => graph,
                };
                ui.add(graph);
                ui.add_space(SPACE);
                ui.add(
                    Strip::new(viewer, &mut host.state, &host.face.palette)
                        .include_zero(true)
                        .height(STRIP),
                );
            },
            host,
        );
    let viewer = Viewer::open(&h.ctx, path).unwrap();
    let (trace, flag, lanes) = viewer.recording(|r| {
        let lanes = (0..r.channels().len())
            .filter(|&i| r.channels()[i].name.starts_with("DIO"))
            .collect();
        (r.channel("I").unwrap(), r.channel("under_range"), lanes)
    });
    let host = h.state_mut();
    (host.trace, host.flags, host.lanes) = (trace, flags_of(trace, flag), lanes);
    host.viewer = Some(viewer);
    h
}

/// Steps until the answer is for the window on screen, then draws it.
fn settle(h: &mut Harness<'_, Host>) {
    for _ in 0..2000 {
        h.step();
        let host = h.state();
        if let Some(a) = host.viewer.as_ref().unwrap().answer() {
            let window = host.state.window.resolve(a.extent.as_ref(), None);
            if a.window == window {
                h.step();
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("no answer");
}

/// Renders the frame to `<name>-day.png` and `<name>-night.png` in `dir`.
fn shoot(h: &mut Harness<'_, Host>, dir: &Path, name: &str) {
    for night in [false, true] {
        h.state_mut().face = series_face(night);
        h.ctx.set_theme(theme(night));
        h.step();
        h.step();
        let face = if night { "night" } else { "day" };
        h.render()
            .unwrap()
            .save(dir.join(format!("{name}-{face}.png")))
            .unwrap();
    }
}

/// The plot's width in device pixels, from a frame drawn at the window's size: the columns a
/// query asks for.
fn plot_columns(path: &Path) -> i64 {
    let mut h = harness(path, ViewState::default().window);
    settle(&mut h);
    let columns = h
        .state()
        .viewer
        .as_ref()
        .unwrap()
        .answer()
        .unwrap()
        .grid
        .count
        / 3;
    columns as i64
}

#[test]
#[ignore = "renders screenshots with wgpu into TICKWAVE_SHOTS"]
fn shots() {
    let dir = PathBuf::from(std::env::var("TICKWAVE_SHOTS").expect("TICKWAVE_SHOTS"));
    std::fs::create_dir_all(&dir).unwrap();
    // The adapter the harness's renderer takes: the same choice, made again to name it.
    let state = egui_kittest::wgpu::create_render_state(
        egui_kittest::wgpu::default_wgpu_setup(),
        Default::default(),
    );
    let info = state.adapter.get_info();
    std::fs::write(dir.join("adapter.txt"), format!("{info:#?}\n")).unwrap();

    let energy =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/energy.tickwave");
    let mut h = harness(&energy, ViewState::default().window);
    settle(&mut h);
    shoot(&mut h, &dir, "energy-whole");

    // The first lane a tenth of the recording later, renamed, and the trace kept to its middle
    // half: the rest of it faded.
    let length = h.state().viewer.as_ref().unwrap().recording(|r| r.length());
    let host = h.state_mut();
    let (lane, trace) = (host.lanes[0], host.trace);
    let mut shape = ShapeState::default();
    shape.set_offset(lane, length / 10);
    shape.set_keep(trace, Some(length / 4..length * 3 / 4));
    host.shape = Some(shape);
    host.names = vec![(lane, "Debug clock")];
    // The recording read moved, its length reaching the moved lane's end, and its answer landed.
    let moved = (0..2000).any(|_| {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
        let viewer = h.state().viewer.as_ref().unwrap();
        viewer.recording(|r| r.length()) > length && viewer.answer().is_some() && !viewer.busy()
    });
    assert!(moved, "no answer read moved");
    h.step();
    shoot(&mut h, &dir, "energy-shaped");

    // The pointer on the renamed lane's grip, which washes it.
    let grip = h.get_by_label_contains("Move Debug clock,").rect().center();
    h.hover_at(grip);
    h.run_steps(2);
    shoot(&mut h, &dir, "energy-grip");

    if let Ok(hour) = std::env::var("TICKWAVE_HOUR") {
        let hour = PathBuf::from(hour);
        let columns = plot_columns(&hour);
        // The finest level's buckets are 2^20 ticks: a column each at its edge, two a bucket
        // one step in. Both windows sit in the middle of the hour.
        for (name, per) in [
            ("hour-finest-edge", 1i64 << 20),
            ("hour-one-step-in", 1 << 19),
        ] {
            let width = columns * per;
            let middle = 1800 * 96_000_000;
            let window: Range<i64> = middle - width / 2..middle - width / 2 + width;
            let mut h = harness(&hour, Window::At(window));
            settle(&mut h);
            shoot(&mut h, &dir, name);
        }
    }
}

/// Pictures of a list of views, for a question a person settles by looking, as how a dense digital
/// channel reads at each zoom:
///
///     TICKWAVE_SHOTS=DIR TICKWAVE_VIEWS=LIST \
///         cargo test -p escapement-tickwave-egui --features face --test shots -- --ignored views
///
/// LIST's lines, tab-separated: a name, a recording's path, the trace's channel (`-` for none,
/// where every channel is digital), the window in ticks as `from..to` (`whole` for the whole
/// recording), and the lanes' channels, comma-separated. Each is rendered at two device pixels a
/// point, as a page at a DPR of 2 draws, to `DIR/<name>.png`, with `DIR/<name>.txt` saying the
/// window, its ticks a device column and the face. Lines starting with `#` are skipped.
#[test]
#[ignore = "renders the listed views with wgpu into TICKWAVE_SHOTS"]
fn views() {
    let dir = PathBuf::from(std::env::var("TICKWAVE_SHOTS").expect("TICKWAVE_SHOTS"));
    let list = std::env::var("TICKWAVE_VIEWS").expect("TICKWAVE_VIEWS");
    std::fs::create_dir_all(&dir).unwrap();
    for line in std::fs::read_to_string(list).unwrap().lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let [name, path, trace, window, lanes] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("not five fields: {line:?}");
        };
        let window = match window {
            "whole" => ViewState::default().window,
            w => {
                let (a, b) = w.split_once("..").expect("from..to");
                Window::At(a.parse().unwrap()..b.parse().unwrap())
            }
        };
        let lanes: Vec<&str> = lanes.split(',').filter(|s| !s.is_empty()).collect();
        let height = 64.0 + 24.0 * lanes.len() as f32 + if trace == "-" { 0.0 } else { 160.0 };
        let face = series_face(false);
        let host = Host {
            viewer: None,
            state: {
                let mut state = ViewState::default();
                state.window = window;
                state
            },
            face,
            trace: 0,
            flags: Vec::new(),
            lanes: Vec::new(),
            shape: None,
            names: Vec::new(),
        };
        let mut h = Harness::builder()
            .with_size(egui::vec2(SIZE.x, height))
            .with_pixels_per_point(2.0)
            .with_context_setup(escapement_tickwave_desktop::install)
            .with_theme(theme(false))
            .wgpu()
            .build_ui_state(
                |ui, host: &mut Host| {
                    let Some(viewer) = &host.viewer else { return };
                    ui.painter()
                        .rect_filled(ui.ctx().content_rect(), 0.0, host.face.page);
                    let graph = Graph::new(viewer, &mut host.state, &host.face.palette, host.trace)
                        .motion(false)
                        .flags(&host.flags)
                        .lanes(&host.lanes)
                        .include_zero(true)
                        .height(ui.available_height());
                    ui.add(graph);
                },
                host,
            );
        let viewer = Viewer::open(&h.ctx, Path::new(path)).unwrap();
        let (trace, flag, lanes) = viewer.recording(|r| {
            let by = |n: &str| {
                r.channel(n)
                    .unwrap_or_else(|| panic!("{name}: no channel {n}"))
            };
            let lanes: Vec<usize> = lanes.iter().map(|n| by(n)).collect();
            let trace = if trace == "-" { lanes[0] } else { by(trace) };
            (trace, r.channel("under_range"), lanes)
        });
        let host = h.state_mut();
        (host.trace, host.flags, host.lanes) = (trace, flags_of(trace, flag), lanes);
        host.viewer = Some(viewer);
        settle(&mut h);
        let answer = h.state().viewer.as_ref().unwrap().answer().unwrap();
        let w = &answer.window;
        std::fs::write(
            dir.join(format!("{name}.txt")),
            format!(
                "{path}\nwindow {}..{} ({} ticks), {} ticks a device column, day face\n",
                w.start,
                w.end,
                w.end - w.start,
                answer.grid.per
            ),
        )
        .unwrap();
        h.render()
            .unwrap()
            .save(dir.join(format!("{name}.png")))
            .unwrap();
    }
}

/// Pictures of decoded tracks zoomed out, in the day and the night face: swd-long's whole capture
/// from its record, and the SWD fixture's traffic, each row of a track where its items start and
/// the parts row where they start together.
///
///     TICKWAVE_SHOTS=DIR cargo test -p escapement-tickwave-egui --features decode,face --test shots \
///         -- --ignored decoded
///
/// It reads web/fixtures' records, which `web/scripts/generate.ts` writes.
#[cfg(feature = "decode")]
#[test]
#[ignore = "renders decoded tracks with wgpu into TICKWAVE_SHOTS"]
fn decoded() {
    use escapement_tickwave_decode::recipe::Recipe;
    use escapement_tickwave_egui::{Decode, DecodeOptions, DecodeState, Progress, shelf};
    use std::sync::Arc;
    struct Decoded {
        host: Host,
        decode: Decode,
        decoded: DecodeState,
        shelf: shelf::ShelfState,
    }
    let dir = PathBuf::from(std::env::var("TICKWAVE_SHOTS").expect("TICKWAVE_SHOTS"));
    std::fs::create_dir_all(&dir).unwrap();
    let web = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures");
    let swd = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../decoders/recipes/swd.toml"),
    )
    .unwrap();
    for (name, file, window) in [
        ("decoded-swd-long-whole", "swd-long.record.tickwave", None),
        (
            "decoded-swd-traffic",
            "decoding.record.tickwave",
            Some(376_000_000..390_000_000),
        ),
    ] {
        let path = web.join(file);
        let host = Host {
            viewer: None,
            state: {
                let mut state = ViewState::default();
                if let Some(w) = &window {
                    state.window = Window::At(w.clone());
                }
                state
            },
            face: series_face(false),
            trace: 0,
            flags: Vec::new(),
            lanes: Vec::new(),
            shape: None,
            names: Vec::new(),
        };
        let ctx = egui::Context::default();
        let open = {
            let path = path.clone();
            move || {
                let file = std::fs::File::open(&path)?;
                Ok(Arc::new(escapement_tickwave_egui::view::Recording::open(
                    Arc::new(file),
                    escapement_tickwave_egui::view::Cache::new(64 << 20),
                )?))
            }
        };
        let decode = Decode::start(
            &ctx,
            DecodeOptions::default(),
            escapement_tickwave_decoders::recipe::registry(),
            Recipe::parse(&swd).unwrap(),
            open,
        );
        let mut h = Harness::builder()
            .with_size(egui::vec2(SIZE.x, 560.0))
            .with_context_setup(escapement_tickwave_desktop::install)
            .with_theme(theme(false))
            .wgpu()
            .build_ui_state(
                |ui, d: &mut Decoded| {
                    let Some(viewer) = &d.host.viewer else { return };
                    ui.painter()
                        .rect_filled(ui.ctx().content_rect(), 0.0, d.host.face.page);
                    let graph = Graph::lanes_only(viewer, &mut d.host.state, &d.host.face.palette)
                        .motion(false)
                        .lanes(&d.host.lanes)
                        .decoded(&d.decode, &mut d.decoded)
                        .shelf(&mut d.shelf);
                    ui.add(graph);
                },
                Decoded {
                    host,
                    decode,
                    decoded: DecodeState::default(),
                    shelf: shelf::ShelfState::default(),
                },
            );
        let viewer = Viewer::open(&h.ctx, &path).unwrap();
        let lanes = viewer.recording(|r| ["SWCLK", "SWDIO"].map(|c| r.channel(c).unwrap()));
        h.state_mut().host.lanes = lanes.to_vec();
        h.state_mut().host.viewer = Some(viewer);
        for _ in 0..4000 {
            h.step();
            let d = h.state();
            let answered = d.host.viewer.as_ref().unwrap().answer().is_some();
            let done = matches!(d.decode.progress(), Progress::Running(r)
                if r.iter().all(|x| x.finished.is_some()));
            if answered && done {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        for _ in 0..30 {
            h.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        for night in [false, true] {
            h.state_mut().host.face = series_face(night);
            h.ctx.set_theme(theme(night));
            h.run_steps(4);
            let face = if night { "night" } else { "day" };
            h.render()
                .unwrap()
                .save(dir.join(format!("{name}-{face}.png")))
                .unwrap();
        }
    }
}

/// What a host keeps for a graph of the overlaid fixture: its traces, or `Graph::new`'s one.
struct Overlaid {
    viewer: Option<Viewer>,
    state: ViewState,
    face: Face,
    traces: Vec<escapement_tickwave_egui::TraceState>,
    single: Option<usize>,
}

/// Pictures of the web's overlaid fixture with its sidecar, fixtures/overlaid.annotations.toml:
/// its rails in one row on a shared scale and the load's current and power in another, each on its
/// own scale, over EN's lane, in the day and the night face; the same zoomed in to where the traces
/// draw as lines; the pointer resting on the rails, at one and two device pixels a point; and V3
/// alone, `Graph::new`'s one trace, which the sidecar overlays and which draws as a channel's row:
///
///     TICKWAVE_SHOTS=DIR cargo test -p escapement-tickwave-egui --features face --test shots \
///         -- --ignored overlays
#[test]
#[ignore = "renders overlaid rows with wgpu into TICKWAVE_SHOTS"]
fn overlays() {
    use escapement_tickwave_egui::TraceState;
    let dir = PathBuf::from(std::env::var("TICKWAVE_SHOTS").expect("TICKWAVE_SHOTS"));
    std::fs::create_dir_all(&dir).unwrap();
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures");
    let sidecar = std::fs::read_to_string(fixtures.join("overlaid.annotations.toml")).unwrap();
    let path = fixtures.join("overlaid.tickwave");
    let harness = |ppp: f32, window: Range<i64>, single: Option<usize>| {
        let host = Overlaid {
            viewer: None,
            state: {
                let mut state = ViewState::default();
                state.window = Window::At(window);
                state
            },
            face: overlay_face(false),
            traces: Vec::new(),
            single,
        };
        let mut h = Harness::builder()
            .with_size(SIZE)
            .with_pixels_per_point(ppp)
            .with_context_setup(escapement_tickwave_desktop::install)
            .with_theme(theme(false))
            .wgpu()
            .build_ui_state(
                |ui, host: &mut Overlaid| {
                    let Some(viewer) = &host.viewer else { return };
                    ui.painter()
                        .rect_filled(ui.ctx().content_rect(), 0.0, host.face.page);
                    let p = &host.face.palette;
                    let graph = match host.single {
                        Some(t) => Graph::new(viewer, &mut host.state, p, t),
                        None => Graph::traces(viewer, &mut host.state, p, &mut host.traces),
                    };
                    let en = [4];
                    ui.add(graph.motion(false).lanes(&en));
                },
                host,
            );
        let viewer = {
            let path = path.clone();
            let open = move || Ok(Arc::new(std::fs::File::open(&path)?) as Arc<dyn Bytes>);
            let options = ViewerOptions::default();
            Viewer::open_bytes(&h.ctx, open, options, Some((&sidecar, &[]))).unwrap()
        };
        let host = h.state_mut();
        host.traces = [0, 1, 2, 3, 5].map(TraceState::new).to_vec();
        host.viewer = Some(viewer);
        h
    };
    let settled = |h: &mut Harness<'_, Overlaid>| {
        for _ in 0..2000 {
            h.step();
            let host = h.state();
            if let Some(a) = host.viewer.as_ref().unwrap().answer() {
                let window = host.state.window.resolve(a.extent.as_ref(), None);
                if a.window == window && !host.viewer.as_ref().unwrap().busy() {
                    h.step();
                    h.step();
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no answer");
    };
    let take = |h: &mut Harness<'_, Overlaid>, name: &str, faces: &[bool]| {
        for &night in faces {
            h.state_mut().face = overlay_face(night);
            h.ctx.set_theme(theme(night));
            h.step();
            h.step();
            let face = if night { "night" } else { "day" };
            h.render()
                .unwrap()
                .save(dir.join(format!("{name}-{face}.png")))
                .unwrap();
        }
    };
    let mut h = harness(1.0, 0..40_000, None);
    settled(&mut h);
    take(&mut h, "overlaid", &[false, true]);
    let mut h = harness(1.0, 9_000..11_500, None);
    settled(&mut h);
    take(&mut h, "overlaid-zoomed", &[false, true]);
    for (ppp, name) in [(1.0, "overlaid-reading"), (2.0, "overlaid-reading-2x")] {
        let mut h = harness(ppp, 0..40_000, None);
        settled(&mut h);
        // On the rails, a third of the way across, between V5 and V3.
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE);
        h.event(egui::Event::PointerMoved(egui::pos2(
            rect.width() * 0.4,
            rect.height() * 0.2,
        )));
        h.step();
        h.step();
        take(&mut h, name, &[false]);
    }
    let mut h = harness(1.0, 0..40_000, Some(1));
    settled(&mut h);
    take(&mut h, "one-trace-v3", &[false, true]);
}

/// The desktop face as a page draws the overlaid fixture: its own series colours, the trace in
/// ink as the recording stores none.
fn overlay_face(night: bool) -> Face {
    let face = if night { &NIGHT } else { &DAY };
    Face {
        page: face.page,
        palette: Palette::from(face),
    }
}

/// The persistence view of a table of each kind of the overlaid fixture's, in the day and night
/// face, at two device pixels a point: EN's edges, a digital row; the rails on one scale; and the
/// load's current and power each on its own:
///
///     TICKWAVE_SHOTS=DIR cargo test -p escapement-tickwave-egui --features face --test shots \
///         -- --ignored persistence
#[test]
#[ignore = "renders the persistence view with wgpu into TICKWAVE_SHOTS"]
fn persistence() {
    struct Shown {
        viewer: Viewer,
        state: ViewState,
        face: Face,
        table: &'static str,
        complete: bool,
    }
    let dir = PathBuf::from(std::env::var("TICKWAVE_SHOTS").expect("TICKWAVE_SHOTS"));
    std::fs::create_dir_all(&dir).unwrap();
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/overlaid.tickwave");
    let bytes: std::sync::Arc<[u8]> = std::fs::read(&path).unwrap().into();
    let id = escapement_tickwave_format::decode::Footer::parse_file(&bytes)
        .unwrap()
        .header
        .content_id;
    let sidecar = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
         [[persistence]]\nid = \"digital\"\nanchor = \"EN:edge\"\naround = \"-2ms..4ms\"\n\
         traces = [{{ channel = \"EN\" }}]\n\n\
         [[persistence]]\nid = \"shared\"\nlabel = \"Rails\"\nanchor = \"EN:edge\"\n\
         around = \"-2ms..4ms\"\nscale = \"shared\"\n\
         traces = [{{ channel = \"V5\" }}, {{ channel = \"V3\" }}, {{ channel = \"V1\" }}]\n\n\
         [[persistence]]\nid = \"own\"\nlabel = \"Load\"\nanchor = \"EN:rise\"\n\
         around = \"-1ms..3ms\"\nscale = \"own\"\n\
         traces = [{{ channel = \"I\", series = \"verge\" }}, {{ channel = \"P\" }}]\n"
    );
    for table in ["digital", "shared", "own"] {
        let mut h = Harness::builder()
            .with_size(egui::vec2(SIZE.x, 360.0))
            .with_pixels_per_point(2.0)
            .with_context_setup(escapement_tickwave_desktop::install)
            .with_theme(theme(false))
            .wgpu()
            .build_ui_state(
                |ui, host: &mut Option<Shown>| {
                    let Some(host) = host else { return };
                    ui.painter()
                        .rect_filled(ui.ctx().content_rect(), 0.0, host.face.page);
                    let graph = Graph::new(&host.viewer, &mut host.state, &host.face.palette, 1)
                        .motion(false)
                        .persistence(Some(host.table));
                    let response = ui.add(graph);
                    host.complete = Graph::shown(&response)
                        .and_then(|s| s.persistence)
                        .is_some_and(|f| f.complete);
                },
                None,
            );
        let open = {
            let bytes = std::sync::Arc::clone(&bytes);
            move || Ok(std::sync::Arc::new(std::sync::Arc::clone(&bytes)) as _)
        };
        let options = escapement_tickwave_egui::ViewerOptions::default();
        let viewer = Viewer::open_bytes(&h.ctx, open, options, Some((&sidecar, &[]))).unwrap();
        *h.state_mut() = Some(Shown {
            viewer,
            state: ViewState::default(),
            face: series_face(false),
            table,
            complete: false,
        });
        for night in [false, true] {
            h.state_mut().as_mut().unwrap().face = series_face(night);
            h.ctx.set_theme(theme(night));
            let folded = (0..2000).any(|_| {
                h.step();
                std::thread::sleep(Duration::from_millis(5));
                h.state().as_ref().unwrap().complete
            });
            assert!(folded, "{table} never folded");
            h.step();
            let face = if night { "night" } else { "day" };
            h.render()
                .unwrap()
                .save(dir.join(format!("persistence-{table}-{face}.png")))
                .unwrap();
        }
    }
}
