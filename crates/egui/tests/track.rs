//! Decode tracks under a graph of SWCLK and SWDIO, on tickwave's own SWD capture: SWD and ADIv5
//! decoded through the wire source, drawn zoomed out, at the transfers' scale and at the bits'.
//! The shots add JTAG on tickwave's own JTAG capture, and cJTAG with JTAG on it where
//! `TICKWAVE_SHOTS_CJTAG` names a recording of TCKC and TMSC.
//!
//!     TICKWAVE_SHOTS=DIR cargo test -p escapement-tickwave-egui --features decode,face --test track \
//!         -- --ignored
//!
//! writes the pictures to DIR, in the day and the night face.

#![cfg(all(feature = "decode", feature = "face"))]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use egui_kittest::Harness;
use escapement_tickwave_decode::{
    AnalysisId, Host, Id, InputSpec, Out, Ref, Schema, Span, Store, Tick, Value, name,
    wire::WireSource,
};
use escapement_tickwave_decoders::{adiv5, cjtag, jtag, swd};
use escapement_tickwave_desktop::{DAY, NIGHT};
use escapement_tickwave_egui::panel::{Analysis, Panel, PanelState};
use escapement_tickwave_egui::track::{
    self, Density, Labels, Track, condition, decoder_roles, driver_paints,
};
use escapement_tickwave_egui::{DecodedPaint, Graph, Palette, ViewState, Viewer, Window};
use escapement_tickwave_view::cursor::timeline_map;
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_interval;
use escapement_tickwave_view::{Cache, Recording};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/identify-swd.tickwave")
}

fn jtag_fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/identify-jtag.tickwave")
}

fn all() -> Vec<Span> {
    vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }]
}

fn open(path: &Path) -> Arc<Recording> {
    let file = std::fs::File::open(path).unwrap();
    Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap())
}

/// A recording, the lanes its graph shows, and the analyses drawn under it.
struct Case {
    path: PathBuf,
    lanes: Vec<usize>,
    decoded: Vec<Decoded>,
    map: Mapping,
    /// The channels the first analysis's parts paint by who drives them.
    painted: Vec<String>,
    size: egui::Vec2,
    /// Drawn as a provisional window's.
    provisional: bool,
    /// The item selected, by the index of its analysis, and shown in a side panel.
    selected: Option<(usize, Id)>,
}

fn swd_case() -> Case {
    let (decoded, map, lanes) = decode(&fixture());
    Case {
        path: fixture(),
        lanes: lanes.to_vec(),
        decoded,
        map,
        painted: vec!["SWDIO".into()],
        size: SIZE,
        provisional: false,
        selected: None,
    }
}

/// One analysis's store as a track draws it.
fn decoded(
    h: &Host,
    a: AnalysisId,
    name: &'static str,
    labels: Labels,
    map: &Mapping,
    parts: bool,
) -> Decoded {
    let store = h.store(a).clone();
    let schema = h.definition(a).schema.clone();
    let density = Density::of(&schema, store.items(), map, condition);
    Decoded {
        name,
        schema,
        store,
        density,
        labels,
        parts,
    }
}

/// JTAG over TCK, TMS, TDI and, where recorded, TDO.
fn jtag_case(path: &Path) -> Case {
    let rec = open(path);
    let mut lanes: Vec<usize> = ["TCK", "TMS", "TDI"]
        .map(|n| rec.channel(n).unwrap())
        .to_vec();
    let tdo = rec.channel("TDO");
    lanes.extend(tdo);
    let map = timeline_map(&rec, lanes[0]).unwrap();
    let ports = (lanes[..3].iter().copied().map(Some)).chain([tdo]);
    let source = WireSource::with_ports(rec.clone(), ports.collect()).unwrap();
    let mut h = Host::default();
    let j = h
        .add(
            name("JTAG"),
            jtag::factory(),
            InputSpec::Wire {
                source: Box::new(source),
                local: None,
            },
            &[],
            all(),
        )
        .unwrap();
    h.run_until(|_| false).unwrap();
    Case {
        path: path.to_path_buf(),
        lanes,
        decoded: vec![decoded(&h, j, "JTAG", Labels::default(), &map, false)],
        map,
        painted: vec![],
        size: SIZE,
        provisional: false,
        selected: None,
    }
}

/// cJTAG over TCKC and TMSC with JTAG on it, decoded until `ahead` ticks past the first scan
/// format, so a long recording keeps its first activation's items only.
fn cjtag_case(path: &Path, ahead: Tick) -> Case {
    let rec = open(path);
    let lanes = vec![rec.channel("TCKC").unwrap(), rec.channel("TMSC").unwrap()];
    let map = timeline_map(&rec, lanes[0]).unwrap();
    let source = WireSource::new(rec.clone(), lanes.clone()).unwrap();
    let mut h = Host::default();
    let c = h
        .add(
            name("cJTAG"),
            cjtag::factory(),
            InputSpec::Wire {
                source: Box::new(source),
                local: None,
            },
            &[cjtag::assume_qualified(true)],
            all(),
        )
        .unwrap();
    let j = h
        .add(
            name("JTAG"),
            jtag::factory(),
            InputSpec::Upstream(c),
            &[],
            all(),
        )
        .unwrap();
    let mut until: Tick = 0;
    let format = loop {
        until += 1_000_000;
        h.run_until(|h| h.settled(j) >= until).unwrap();
        let first = (h.store(c).items().values()).find(|i| i.id.kind == cjtag::FORMAT);
        if let Some(i) = first {
            break i.start;
        }
        assert!(h.finished(c).is_none(), "no scan format in the recording");
    };
    h.run_until(|h| h.settled(j) >= format + ahead).unwrap();
    let labels = Labels::default();
    Case {
        path: path.to_path_buf(),
        lanes,
        decoded: vec![
            decoded(&h, c, "cJTAG", labels, &map, true),
            decoded(&h, j, "JTAG", Labels::default(), &map, false),
        ],
        map,
        painted: vec!["TMSC".into()],
        size: egui::vec2(1280.0, 480.0),
        provisional: false,
        selected: None,
    }
}

/// One analysis as a track draws it.
struct Decoded {
    name: &'static str,
    schema: Schema,
    store: Store,
    density: Density,
    labels: Labels,
    parts: bool,
}

/// SWD and ADIv5 over the recording's SWCLK and SWDIO, every item kept.
fn decode(path: &Path) -> (Vec<Decoded>, Mapping, [usize; 2]) {
    decode_with(path, false)
}

/// `decode`, and MEM-AP over ADIv5 where `mem`.
fn decode_with(path: &Path, mem: bool) -> (Vec<Decoded>, Mapping, [usize; 2]) {
    let file = std::fs::File::open(path).unwrap();
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap());
    let lanes = [rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()];
    let map = timeline_map(&rec, lanes[0]).unwrap();
    let source = WireSource::new(rec.clone(), lanes.to_vec()).unwrap();
    let mut h = Host::default();
    let s = h
        .add(
            name("SWD"),
            swd::factory(),
            InputSpec::Wire {
                source: Box::new(source),
                local: None,
            },
            &[],
            all(),
        )
        .unwrap();
    let a = h
        .add(
            name("ADIv5"),
            adiv5::adi_factory(),
            InputSpec::Upstream(s),
            &[],
            all(),
        )
        .unwrap();
    let m = mem.then(|| {
        h.add(
            name("MEM-AP"),
            adiv5::mem_factory(),
            InputSpec::Upstream(a),
            &[],
            all(),
        )
        .unwrap()
    });
    h.run_until(|_| false).unwrap();
    // The lanes each level draws in come from its schema: ADIv5's AP reads may overlap.
    let mut out = vec![
        decoded(&h, s, "SWD", Labels::default(), &map, true),
        decoded(&h, a, "ADIv5", Labels::default(), &map, false),
    ];
    if let Some(m) = m {
        out.push(decoded(&h, m, "MEM-AP", Labels::default(), &map, false));
    }
    (out, map, lanes)
}

struct Host2 {
    viewer: Option<Viewer>,
    state: ViewState,
    face: Face,
    lanes: Vec<usize>,
    decoded: Vec<Decoded>,
    map: Mapping,
    painted: Vec<String>,
    provisional: bool,
    /// Where decoding has reached, for drawing a run under way.
    settled: Tick,
    heights: Vec<f32>,
    /// The window the graph drew last, for painting SWDIO by who drives it.
    shown: Option<escapement_tickwave_egui::Shown>,
    panel: PanelState,
    timebase: Ratio,
}

/// The analyses as a panel reads them, each stacked on the one before it, all on `map`.
fn analyses(decoded: &[Decoded], map: Mapping) -> Vec<Analysis<'_>> {
    (decoded.iter().enumerate())
        .map(|(k, d)| Analysis {
            id: d.name,
            name: d.name,
            schema: &d.schema,
            labels: &d.labels,
            store: &d.store,
            reads: k.checked_sub(1),
            map,
        })
        .collect()
}

/// A face's page, and the palette drawn on it.
struct Face {
    page: egui::Color32,
    palette: Palette,
}

/// The desktop face whose levels are in `--series-verge`, as a page naming the series draws them.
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

const SIZE: egui::Vec2 = egui::vec2(1280.0, 360.0);

fn harness(window: Window, case: Case) -> Harness<'static, Host2> {
    let Case {
        path,
        lanes,
        decoded,
        map,
        painted,
        size,
        provisional,
        selected,
    } = case;
    let face = series_face(false);
    let timebase = open(&path).timebase();
    let host = Host2 {
        viewer: None,
        state: {
            let mut s = ViewState::default();
            s.window = window;
            s
        },
        face,
        lanes,
        decoded,
        map,
        painted,
        provisional,
        settled: Tick::MAX,
        heights: vec![],
        shown: None,
        panel: {
            let mut p = PanelState::default();
            p.selected = selected;
            p
        },
        timebase,
    };
    let mut h = Harness::builder()
        .with_size(size)
        .with_context_setup(escapement_tickwave_desktop::install)
        .with_theme(theme(false))
        .wgpu()
        .build_ui_state(
            |ui, host: &mut Host2| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0.0, host.face.page);
                if host.panel.selected.is_none() {
                    draw(ui, host);
                    return;
                }
                ui.horizontal_top(|ui| {
                    let reserved = Panel::reserved(&host.panel, PANEL);
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - reserved - ui.spacing().item_spacing.x);
                        draw(ui, host);
                    });
                    let analyses = analyses(&host.decoded, host.map);
                    ui.add(Panel::new(
                        &host.face.palette,
                        &mut host.panel,
                        &analyses,
                        PANEL,
                        host.timebase,
                    ));
                });
            },
            host,
        );
    let viewer = Viewer::open(&h.ctx, &path).unwrap();
    h.state_mut().viewer = Some(viewer);
    h
}

/// The width of the side panel.
const PANEL: f32 = 360.0;

/// The graph and the tracks under it; a click on a track selects the item under it.
fn draw(ui: &mut egui::Ui, host: &mut Host2) {
    let Some(viewer) = &host.viewer else { return };
    // The data line painted by who drives each part of the items on screen.
    let first = &host.decoded[0];
    let paints = host.shown.as_ref().map_or(vec![], |s| {
        driver_paints(
            &first.schema,
            first.store.items(),
            &first.density,
            &host.map,
            &s.window,
            s.plot.end - s.plot.start,
        )
    });
    let roles = decoder_roles(&first.schema);
    let paint = [DecodedPaint {
        paints: &paints,
        channels: &host.painted,
        roles: &roles,
        provisional: host.provisional,
        counted: false,
    }];
    let lit = (host.panel.lit)
        .map(|l| host.map.axis_saturating(l.start)..host.map.axis_saturating(l.end));
    let gutter = (host.decoded.iter())
        .map(|d| track::gutter(ui, &host.face.palette, d.name, &d.schema))
        .fold(0.0, f32::max);
    let response = ui.add(
        Graph::lanes_only(viewer, &mut host.state, &host.face.palette)
            .gutter(gutter)
            .lit(lit)
            .motion(false)
            .lanes(&host.lanes)
            .decoded_paint(&paint),
    );
    host.heights.clear();
    let Some(shown) = Graph::shown(&response) else {
        return;
    };
    host.shown = Some(shown.clone());
    for (k, d) in host.decoded.iter().enumerate() {
        let selected = host
            .panel
            .selected
            .filter(|(s, _)| *s == k)
            .map(|(_, id)| id);
        let r = ui.add(
            Track::new(
                &shown,
                d.name,
                &d.schema,
                d.store.items(),
                &d.density,
                &d.labels,
                &host.face.palette,
                host.map,
            )
            .settled(host.settled)
            .provisional(host.provisional)
            .parts(d.parts)
            .selected(selected)
            .lit(host.panel.lit)
            .timebase(viewer.recording(|r| r.timebase())),
        );
        if let Some(id) = Track::clicked(&r) {
            host.panel.selected = Some((k, id));
        }
        host.heights.push(r.rect.height());
    }
}

fn settle(h: &mut Harness<'_, Host2>) {
    for _ in 0..2000 {
        h.step();
        let host = h.state();
        if let Some(a) = host.viewer.as_ref().unwrap().answer() {
            let window = host.state.window.resolve(a.extent.as_ref(), None);
            if a.window == window {
                h.step();
                h.step();
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("no answer");
}

#[test]
fn a_tracks_rows_are_reserved_before_anything_is_decoded() {
    let case = swd_case();
    let first = case.decoded[0].store.items().values().next().unwrap().start;
    let mut h = harness(ViewState::default().window, case);
    settle(&mut h);
    let full = h.state().heights.clone();
    // The same tracks with nothing decoded yet past the first transfer's start.
    h.state_mut().settled = first;
    h.step();
    h.step();
    assert_eq!(h.state().heights, full);
    assert_eq!(full.len(), 2);
    assert_eq!(
        (full[0], full[1]),
        (6.0 * full[1] / 2.0, full[1]),
        "SWD's five rows and its parts row, and ADIv5's second lane, are reserved"
    );
}

/// The decoders' own fields as a label writes them (`Schema::value_text`, whose notations
/// decode's tests cover).
#[test]
fn a_bool_reads_as_a_bit_a_check_by_its_name_and_a_length_in_decimal() {
    let cjtag = cjtag::schema();
    let tms = cjtag.value_text(cjtag::PACKET, cjtag::PACKET_TMS, &Value::Bool(true));
    let tdo = cjtag.value_text(cjtag::PACKET, cjtag::PACKET_TDO, &Value::Bool(false));
    assert_eq!((tms.as_str(), tdo.as_str()), ("1", "0"));
    let parity = |n| swd::schema().value_text(swd::TRANSFER, swd::PARITY, &Value::Name(n));
    assert_eq!(parity(swd::PARITY_OK), "ok");
    assert_eq!(parity(swd::PARITY_BAD), "bad");
    let word = Value::Word { value: 4, bits: 32 };
    let length = jtag::schema().value_text(jtag::IR_SCAN, jtag::LENGTH, &word);
    assert_eq!(length, "4", "a scan's length in decimal");
}

#[test]
#[ignore = "writes pictures where TICKWAVE_SHOTS says"]
fn shots() {
    let Some(dir) = std::env::var_os("TICKWAVE_SHOTS").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    let case = swd_case();
    let transfers: Vec<(Tick, Tick)> = (case.decoded[0].store.items().values())
        .map(|i| (i.start, i.end.unwrap()))
        .collect();
    let axis = |t: Tick| case.map.axis_saturating(t);
    let mid = transfers.len() / 2;
    let views = [
        ("track-whole", ViewState::default().window),
        (
            "track-transfers",
            Window::At(axis(transfers[mid].0)..axis(transfers[mid + 6].1)),
        ),
        (
            "track-bits",
            Window::At(
                axis(transfers[mid].0)
                    ..axis(transfers[mid].0 + (transfers[mid].1 - transfers[mid].0) / 2),
            ),
        ),
    ];
    shoot(&dir, swd_case, &views);
    // The same as a provisional window's: decoded from a local start without earlier context.
    let provisional = || Case {
        provisional: true,
        ..swd_case()
    };
    shoot(
        &dir,
        provisional,
        &[
            ("track-provisional-whole", views[0].1.clone()),
            ("track-provisional-transfers", views[1].1.clone()),
        ],
    );

    // A transfer selected, beside the graph, with its acknowledgement opened; then the ADIv5
    // access it carries.
    let case = swd_case();
    let ids: Vec<Id> = case.decoded[0].store.items().keys().copied().collect();
    let transfer = ids[mid + 2];
    let access = (case.decoded[1].store.items().values())
        .find(|i| (i.links.iter()).any(|(_, r)| *r == Ref::Upstream(transfer)))
        .map(|i| i.id);
    let panel = |selected| {
        move || Case {
            selected: Some(selected),
            size: egui::vec2(1280.0, 420.0),
            ..swd_case()
        }
    };
    shoot_opened(
        &dir,
        panel((0, transfer)),
        &[("panel-transfer", views[1].1.clone())],
        &["ack  OK"],
    );
    shoot(
        &dir,
        panel((1, access.unwrap())),
        &[("panel-access", views[1].1.clone())],
    );

    // JTAG: an IR scan and the DR scan after it, with the states they shift in.
    let case = jtag_case(&jtag_fixture());
    let axis = |t: Tick| case.map.axis_saturating(t);
    let items = &case.decoded[0].store.items();
    let ir = (items.values())
        .find(|i| i.id.kind == jtag::IR_SCAN)
        .unwrap();
    let dr = (items.values())
        .find(|i| i.id.kind == jtag::DR_SCAN && i.start > ir.start)
        .unwrap();
    let (a, b) = (ir.start, dr.end.unwrap());
    let views = [
        ("jtag-whole", ViewState::default().window),
        (
            "jtag-scans",
            Window::At(axis(a - (b - a) / 8)..axis(b + (b - a) / 8)),
        ),
        (
            "jtag-ir",
            Window::At(axis(ir.start - 2_000)..axis(ir.end.unwrap() + 2_000)),
        ),
    ];
    shoot(&dir, || jtag_case(&jtag_fixture()), &views);

    // cJTAG: the first activation, its control level and the Scan Packets after it.
    let Some(rec) = std::env::var_os("TICKWAVE_SHOTS_CJTAG").map(PathBuf::from) else {
        return;
    };
    const AHEAD: Tick = 2_000_000;
    let case = cjtag_case(&rec, AHEAD);
    let axis = |t: Tick| case.map.axis_saturating(t);
    let items = &case.decoded[0].store.items();
    let first = |k| (items.values()).find(|i| i.id.kind == k).unwrap();
    let (escape, level, format) = (
        first(cjtag::ESCAPE),
        first(cjtag::LEVEL),
        first(cjtag::FORMAT),
    );
    let packets: Vec<_> = (items.values())
        .filter(|i| i.id.kind == cjtag::PACKET && i.start >= format.start)
        .take(12)
        .collect();
    let views = [
        (
            "cjtag-activation",
            Window::At(axis(escape.start)..axis(packets[0].start)),
        ),
        (
            "cjtag-level",
            Window::At(axis(level.start)..axis(level.end.unwrap())),
        ),
        (
            "cjtag-packets",
            Window::At(axis(packets[0].start)..axis(packets[11].end.unwrap())),
        ),
    ];
    shoot(&dir, || cjtag_case(&rec, AHEAD), &views);
}

/// Each view of the case `make` builds, in the day and the night face.
fn shoot(dir: &Path, make: impl Fn() -> Case, views: &[(&str, Window)]) {
    shoot_opened(dir, make, views, &[]);
}

/// `shoot`, with the panel's sections titled `opened` open.
fn shoot_opened(dir: &Path, make: impl Fn() -> Case, views: &[(&str, Window)], opened: &[&str]) {
    use egui_kittest::kittest::Queryable;
    for (name, window) in views {
        let mut h = harness(window.clone(), make());
        settle(&mut h);
        for title in opened {
            h.get_by_label(title).click();
            h.step();
            h.step();
        }
        h.event(egui::Event::PointerGone);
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
}

/// One frame of the SWD and ADIv5 tracks at each zoom, its shapes built and tessellated, timed on
/// this machine: the median of 101 frames, printed. A calibration for the instruction counts in
/// crates/bench, not a gate.
#[test]
#[ignore = "prints wall-clock frame times"]
fn frame_times() {
    use escapement_tickwave_egui::{Palette, Shown};
    let (decoded, map, _) = decode(&fixture());
    let transfers: Vec<(Tick, Tick)> = (decoded[0].store.items().values())
        .map(|i| (i.start, i.end.unwrap()))
        .collect();
    let axis = |t: Tick| map.axis_saturating(t);
    let mid = transfers.len() / 2;
    let (first, last) = (transfers[0].0, transfers[transfers.len() - 1].1);
    let half = (transfers[mid].1 - transfers[mid].0) / 2;
    let zooms = [
        ("whole", axis(first)..axis(last)),
        (
            "transfers",
            axis(transfers[mid].0)..axis(transfers[mid + 6].1),
        ),
        (
            "bits",
            axis(transfers[mid].0)..axis(transfers[mid].0 + half),
        ),
    ];
    let palette = Palette::from_visuals(&egui::Visuals::default());
    for (name, window) in zooms {
        let ctx = egui::Context::default();
        let shown = Shown::new(window, 100.0..2000.0);
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(2000.0, 200.0),
            )),
            ..egui::RawInput::default()
        };
        let frame = || {
            ctx.run_ui(input(), |ui| {
                for d in &decoded {
                    ui.add(
                        Track::new(
                            &shown,
                            d.name,
                            &d.schema,
                            d.store.items(),
                            &d.density,
                            &d.labels,
                            &palette,
                            map,
                        )
                        .parts(d.parts),
                    );
                }
            })
        };
        for _ in 0..5 {
            frame().textures_delta.clear();
        }
        let mut times: Vec<f64> = (0..101)
            .map(|_| {
                let t = std::time::Instant::now();
                let mut out = frame();
                out.textures_delta.clear();
                std::hint::black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
                t.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!("{name}: median {:.0} us a frame", times[50]);
    }
}

/// One whole frame as a host draws it: the graph of SWCLK and SWDIO, SWDIO painted by who drives
/// it, and the SWD, ADIv5 and MEM-AP tracks under it, its shapes built and tessellated, at each
/// zoom, its answer landed: the median of 101 frames, printed. A frame's time on this machine,
/// against the ×4 target of 16.7 ms and the unrelaxed 4.17 ms.
#[test]
#[ignore = "prints wall-clock frame times"]
fn graph_frame_times() {
    let (decoded, map, lanes) = decode_with(&fixture(), true);
    let transfers: Vec<(Tick, Tick)> = (decoded[0].store.items().values())
        .map(|i| (i.start, i.end.unwrap()))
        .collect();
    let axis = |t: Tick| map.axis_saturating(t);
    let mid = transfers.len() / 2;
    let (first, last) = (transfers[0].0, transfers[transfers.len() - 1].1);
    let half = (transfers[mid].1 - transfers[mid].0) / 2;
    let zooms = [
        ("whole", axis(first)..axis(last)),
        (
            "transfers",
            axis(transfers[mid].0)..axis(transfers[mid + 6].1),
        ),
        (
            "bits",
            axis(transfers[mid].0)..axis(transfers[mid].0 + half),
        ),
    ];
    let face = series_face(false);
    let painted = vec!["SWDIO".to_owned()];
    let roles = decoder_roles(&decoded[0].schema);
    for (name, window) in zooms {
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        ctx.set_theme(theme(false));
        let viewer = Viewer::open(&ctx, &fixture()).unwrap();
        let mut state = ViewState::default();
        state.window = Window::At(window.clone());
        let mut shown: Option<escapement_tickwave_egui::Shown> = None;
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
            ..egui::RawInput::default()
        };
        let mut frame = |state: &mut ViewState| {
            ctx.run_ui(input(), |ui| {
                let first = &decoded[0];
                let paints = shown.as_ref().map_or(vec![], |s| {
                    driver_paints(
                        &first.schema,
                        first.store.items(),
                        &first.density,
                        &map,
                        &s.window,
                        s.plot.end - s.plot.start,
                    )
                });
                let paint = [DecodedPaint {
                    paints: &paints,
                    channels: &painted,
                    roles: &roles,
                    provisional: false,
                    counted: false,
                }];
                let response = ui.add(
                    Graph::lanes_only(&viewer, state, &face.palette)
                        .motion(false)
                        .lanes(&lanes)
                        .decoded_paint(&paint),
                );
                let Some(s) = Graph::shown(&response) else {
                    return;
                };
                for d in &decoded {
                    ui.add(
                        Track::new(
                            &s,
                            d.name,
                            &d.schema,
                            d.store.items(),
                            &d.density,
                            &d.labels,
                            &face.palette,
                            map,
                        )
                        .settled(Tick::MAX)
                        .parts(d.parts),
                    );
                }
                shown = Some(s.clone());
            })
        };
        let mut landed = false;
        for _ in 0..2000 {
            frame(&mut state).textures_delta.clear();
            if let Some(a) = viewer.answer()
                && a.window == state.window.resolve(a.extent.as_ref(), None)
                && !viewer.busy()
            {
                landed = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(landed, "no answer for {name}");
        for _ in 0..5 {
            frame(&mut state).textures_delta.clear();
        }
        let mut times: Vec<f64> = (0..101)
            .map(|_| {
                let t = std::time::Instant::now();
                let mut out = frame(&mut state);
                out.textures_delta.clear();
                std::hint::black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
                t.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!("{name}: median {:.0} us a frame", times[50]);
    }
}

/// One frame of the cJTAG and JTAG tracks over a real recording, zoomed in on six Scan Packets
/// and on one, inside the control level open across them: the median of 101 frames, printed.
/// `TICKWAVE_SHOTS_CJTAG` names the recording, decoded 10^9 ticks past its first scan format.
#[test]
#[ignore = "prints wall-clock frame times"]
fn cjtag_frame_times() {
    use escapement_tickwave_egui::{Palette, Shown};
    let Some(rec) = std::env::var_os("TICKWAVE_SHOTS_CJTAG").map(PathBuf::from) else {
        return;
    };
    let case = cjtag_case(&rec, 1_000_000_000);
    let axis = |t: Tick| case.map.axis_saturating(t);
    let packets: Vec<(Tick, Tick)> = (case.decoded[0].store.items().values())
        .filter(|i| i.id.kind == cjtag::PACKET)
        .filter_map(|i| Some((i.start, i.end?)))
        .collect();
    let n = packets.len();
    let held: u64 = case.decoded.iter().map(|d| d.density.items()).sum();
    println!("{n} packets, {held} items in the stores");
    let zooms = [
        (
            "six packets",
            axis(packets[n - 7].0)..axis(packets[n - 2].1),
        ),
        ("one packet", axis(packets[n - 2].0)..axis(packets[n - 2].1)),
    ];
    let palette = Palette::from_visuals(&egui::Visuals::default());
    for (name, window) in zooms {
        let ctx = egui::Context::default();
        let shown = Shown::new(window, 100.0..2000.0);
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(2000.0, 300.0),
            )),
            ..egui::RawInput::default()
        };
        let frame = || {
            ctx.run_ui(input(), |ui| {
                for d in &case.decoded {
                    ui.add(
                        Track::new(
                            &shown,
                            d.name,
                            &d.schema,
                            d.store.items(),
                            &d.density,
                            &d.labels,
                            &palette,
                            case.map,
                        )
                        .settled(Tick::MAX)
                        .parts(d.parts),
                    );
                }
            })
        };
        for _ in 0..5 {
            frame().textures_delta.clear();
        }
        let mut times: Vec<f64> = (0..101)
            .map(|_| {
                let t = std::time::Instant::now();
                let mut out = frame();
                out.textures_delta.clear();
                std::hint::black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
                t.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!("{name}: median {:.0} us a frame", times[50]);
    }
}

/// The text the last frame copied.
fn copied(h: &Harness<'_, PanelState>) -> Option<String> {
    (h.output().platform_output.commands.iter()).find_map(|c| match c {
        egui::OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    })
}

/// A panel showing `item` as an item of the analysis `decoded[k]`, each analysis stacked on the
/// one before it. The panel's state is the harness's.
fn panel<'a>(
    decoded: &'a [Decoded],
    k: usize,
    item: &'a escapement_tickwave_decode::Item,
    map: Mapping,
    path: &Path,
) -> Harness<'a, PanelState> {
    placed(decoded, k, item, map, path, None)
}

/// The height of the stand-in for a plot above a panel under it.
const PLOT: f32 = 300.0;

/// The frames a panel test lets the panel read its stores in: a million items each, at
/// `READ_AT_MOST` ids a frame shared between two analyses.
const READ_FRAMES: u64 = 4096;

/// A store holding `items` of `schema` as given, an open one left open, each in no other. What they
/// link to is of `upstream`.
fn replayed<'a>(
    items: impl IntoIterator<Item = &'a escapement_tickwave_decode::Item>,
    schema: &Schema,
    upstream: Option<&Schema>,
) -> Store {
    // In the order of their ids, so that those that share an anchor get them again.
    let items: BTreeMap<Id, _> = items.into_iter().map(|i| (i.id, i)).collect();
    let mut store = Store::with_keep(all());
    let given = store.fill(schema, upstream, |out| {
        for (&id, i) in &items {
            let mut item = out.anchored(id.kind, i.start, id.anchor);
            assert_eq!(item.id(), id);
            for f in &i.fields {
                match (f.span, f.driver) {
                    (None, _) => item.set(f.field, &f.value),
                    (Some(over), None) => item.part(f.field, &f.value, over),
                    (Some(over), Some(by)) => item.driven(f.field, &f.value, over, by),
                };
            }
            for (seq, elements) in &i.seqs {
                item.elements(*seq, elements.iter().copied());
            }
            for &(link, other) in &i.links {
                item.link(link, other);
            }
            if let (Some(end), Some(status)) = (i.end, i.status) {
                item.end(end, status, i.cut);
            }
        }
    });
    given.unwrap();
    store
}

/// As `panel`; with `under`, a 400-point-wide window whose top `PLOT` points stand in for a plot
/// and whose panel lies under it, that many points tall.
fn placed<'a>(
    decoded: &'a [Decoded],
    k: usize,
    item: &'a escapement_tickwave_decode::Item,
    map: Mapping,
    path: &Path,
    under: Option<f32>,
) -> Harness<'a, PanelState> {
    let timebase = open(path).timebase();
    let palette = escapement_tickwave_egui::Palette::from_visuals(&egui::Visuals::default());
    // The item as given, an open one in place of its closed self.
    let held = (decoded[k].store.items().get(&item.id)).is_some_and(|i| std::ptr::eq(i, item));
    let replaced = (!held).then(|| {
        let others = (decoded[k].store.items().values()).filter(|i| i.id != item.id);
        let reads = k.checked_sub(1).map(|up| &decoded[up].schema);
        replayed(others.chain([item]), &decoded[k].schema, reads)
    });
    let mut state = PanelState::default();
    state.selected = Some((k, item.id));
    let mut h = Harness::builder()
        .with_size(egui::vec2(400.0, 900.0))
        .with_max_steps(READ_FRAMES)
        .build_ui_state(
            move |ui, state: &mut PanelState| {
                let analyses: Vec<Analysis> = (decoded.iter().enumerate())
                    .map(|(j, d)| Analysis {
                        id: d.name,
                        name: d.name,
                        schema: &d.schema,
                        labels: &d.labels,
                        store: replaced.as_ref().filter(|_| j == k).unwrap_or(&d.store),
                        reads: j.checked_sub(1),
                        map,
                    })
                    .collect();
                let panel = Panel::new(&palette, state, &analyses, 360.0, timebase);
                match under {
                    Some(h) => {
                        let plot = egui::vec2(ui.available_width(), PLOT);
                        ui.allocate_exact_size(plot, egui::Sense::hover());
                        ui.add(panel.under(h));
                        ui.label("after the panel");
                    }
                    None => {
                        // Against the right edge, as a host beside its plot puts it.
                        let right = egui::Layout::right_to_left(egui::Align::Min);
                        ui.with_layout(right, |ui| ui.add(panel));
                    }
                }
            },
            state,
        );
    h.run();
    h
}

/// The nodes whose label holds `words` in the part of the item selected, under the panel's edge.
fn of_item<'h>(h: &'h Harness<'_, PanelState>, words: &'h str) -> Vec<egui_kittest::Node<'h>> {
    use egui_kittest::kittest::{NodeT as _, Queryable};
    let edge = h.get_by_role(egui::accesskit::Role::Splitter).rect();
    h.query_all_by_label_contains(words)
        .filter(|n| n.rect().top() >= edge.bottom())
        // The list lays out a row past its end.
        .filter(|n| n.accesskit_node().role() != egui::accesskit::Role::ListBoxOption)
        .collect()
}

#[test]
fn the_panel_shows_a_selected_transfer_in_full_and_an_access_with_its_links() {
    use egui_kittest::kittest::Queryable;
    let (decoded, map, _) = decode(&fixture());
    let transfer = (decoded[0].store.items().values())
        .find(|i| i.field(swd::DATA).is_some())
        .unwrap();
    let mut h = panel(&decoded, 0, transfer, map, &fixture());
    // Its fullest label: direction, port, address, acknowledgement and data.
    let text = |f| {
        let v = &transfer.field(f).unwrap().value;
        decoded[0].schema.value_text(transfer.id.kind, f, v)
    };
    let [dir, port, a, ack, data] = [swd::DIR, swd::PORT, swd::A, swd::ACK, swd::DATA].map(text);
    let fullest = format!("{dir} {port} {a}: {ack}, {data}");
    h.get_by_label(&fullest);
    h.get_by_label(&format!("SWD/transfer/{}", transfer.id.anchor));
    assert_eq!(of_item(&h, "\u{a0}ms for ").len(), 1);
    h.get_by_label("complete");
    h.get_by_label("port");
    h.get_by_label("dir");
    h.get_by_label_contains("request  0x");
    h.get_by_label("trn");
    // A part opens to its span, who drives it and its bits, each at its time.
    assert!(h.query_by_label_contains("driven by").is_none());
    h.get_by_label_contains("data  0x").click();
    h.run();
    assert_eq!(of_item(&h, "\u{a0}ms for ").len(), 2);
    h.get_by_label("driven by target");
    // Each bit at its time from the part's start, which the line above gives in full.
    assert_eq!(h.query_all_by_label_contains("+").count(), 32);
    assert_eq!(
        h.query_all_by_label("31").count(),
        1,
        "32 data bits, numbered"
    );
    assert!(h.query_by_label("32").is_none());
    // ADIv5 over it: an access, what it links to in SWD below, and the values it could not know.
    let access = (decoded[1].store.items().values())
        .find(|i| !i.links.is_empty())
        .unwrap();
    let h = panel(&decoded, 1, access, map, &fixture());
    h.get_by_label(&format!(
        "ADIv5/{}",
        escapement_tickwave_decode::citation(decoded[1].name, &decoded[1].schema, &access.id)
            .split_once('/')
            .unwrap()
            .1
    ));
    // Its link to its transfer, in SWD below, by name.
    h.get_by_label_contains("the SWD transfer ");
    // JTAG on its own capture: the values a scan could not know, one sentence for each reason.
    let jtag = jtag_case(&jtag_fixture());
    let scan = (jtag.decoded[0].store.items().values())
        .find(|i| (i.fields.iter()).any(|f| matches!(f.value, Value::Unknown { .. })))
        .unwrap();
    let h = panel(&jtag.decoded, 0, scan, jtag.map, &jtag_fixture());
    h.get_by_label_contains(" unknown: ");
    // Its one label is the state it could not know, so it is headed by its kind.
    h.get_by_label("state");
}

/// An access's heading says whether it reads or writes, where the fixture holds one of its kind
/// with every value known.
#[test]
fn an_access_says_whether_it_reads_or_writes() {
    let (decoded, map, _) = decode_with(&fixture(), true);
    let cases = [
        (1, adiv5::DP_READ, "DP read "),
        (1, adiv5::DP_WRITE, "DP write "),
        (1, adiv5::AP_READ, "AP read "),
        (1, adiv5::AP_WRITE, "AP write "),
        (2, adiv5::MEM_READ, "read 0x"),
        (2, adiv5::MEM_WRITE, "write 0x"),
    ];
    let mut seen = 0;
    for (k, kind, head) in cases {
        let Some(item) = (decoded[k].store.items().values())
            .find(|i| i.id.kind == kind && i.end.is_some() && !condition(i))
        else {
            continue;
        };
        seen += 1;
        // Only its heading holds the words: a link reads "ADIv5/ap-read/..." and a reader "read as".
        let h = panel(&decoded, k, item, map, &fixture());
        assert_eq!(of_item(&h, head).len(), 1, "{head}");
    }
    assert!(
        seen >= 4,
        "the fixture holds reads and writes of each layer"
    );
}

/// The selected item's ⋯ menu copies its citation, and what it shows as text, to the
/// clipboard.
#[test]
fn the_selected_items_citation_and_text_copy() {
    use egui_kittest::kittest::Queryable;
    let (decoded, map, _) = decode(&fixture());
    let access = (decoded[1].store.items().values())
        .find(|i| !i.links.is_empty() && i.end.is_some())
        .unwrap();
    let mut h = panel(&decoded, 1, access, map, &fixture());
    let cite =
        escapement_tickwave_decode::citation(decoded[1].name, &decoded[1].schema, &access.id);
    let take = |h: &mut Harness<'_, PanelState>, item: &str| {
        h.get_by_label("More for the selected item").click();
        h.run();
        h.get_by_label(item).click();
        h.step();
    };
    take(&mut h, "Copy the citation");
    assert_eq!(copied(&h).as_ref(), Some(&cite));
    take(&mut h, "Copy as text");
    let text = copied(&h).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    // Its heading, time, status and citation, then its fields and links as the tab shows them.
    assert!(lines[1].contains(" for "), "{text}");
    assert_eq!(&lines[2..4], ["complete", cite.as_str()], "{text}");
    for (l, r) in &access.links {
        let role = &decoded[1].schema.kind(access.id.kind).unwrap().links[usize::from(l.0)].role;
        let Ref::Upstream(id) = r else { continue };
        let to = escapement_tickwave_decode::citation(decoded[0].name, &decoded[0].schema, id);
        assert!(lines.contains(&format!("{role}  {to}").as_str()), "{text}");
    }
    assert!(lines.iter().any(|l| l.starts_with("reg  ")), "{text}");
}

#[test]
fn an_open_item_closing_moves_nothing_in_the_panel() {
    use egui_kittest::kittest::Queryable;
    let (decoded, map, _) = decode(&fixture());
    let closed = (decoded[0].store.items().values())
        .find(|i| i.field(swd::DATA).is_some())
        .unwrap();
    let mut still_open = closed.clone();
    (still_open.end, still_open.status) = (None, None);
    let cite = format!("SWD/transfer/{}", closed.id.anchor);
    let timebase = open(&fixture()).timebase();
    let start = format_interval(map.axis_saturating(closed.start), timebase, map.m());
    // The status a label of its own, and the start, the citation and the fields where they were.
    let places = |item, status: &str| {
        let h = panel(&decoded, 0, item, map, &fixture());
        let mut at = vec![h.get_by_label(status).rect().min];
        for words in [&start[..], &cite, "port", "data  0x"] {
            let [node] = &of_item(&h, words)[..] else {
                panic!("one {words}");
            };
            at.push(node.rect().min);
        }
        at
    };
    assert_eq!(places(&still_open, "open"), places(closed, "complete"));
}

fn transfers(decoded: &[Decoded]) -> Vec<&escapement_tickwave_decode::Item> {
    (decoded[0].store.items().values())
        .filter(|i| i.id.kind == swd::TRANSFER)
        .collect()
}

#[test]
fn previous_and_next_step_through_its_kind_and_stay_where_pressed() {
    use egui_kittest::kittest::Queryable;
    let (decoded, map, _) = decode(&fixture());
    let t = transfers(&decoded);
    let mut h = panel(&decoded, 0, t[1], map, &fixture());
    let next = "next transfer \u{25b8}";
    let previous = "\u{25c2} previous transfer";
    let at = h.get_by_label(next).rect();
    h.get_by_label(next).click();
    h.run();
    assert_eq!(h.state().selected, Some((0, t[2].id)));
    assert_eq!(h.get_by_label(next).rect(), at, "it stays where pressed");
    for want in [t[1], t[0], t[0]] {
        h.get_by_label(previous).click();
        h.run();
        assert_eq!(
            h.state().selected,
            Some((0, want.id)),
            "none before the first"
        );
    }
    // ADIv5's kinds interleave: next steps over the others to a DP write's next.
    let writes: Vec<Id> = (decoded[1].store.items().keys())
        .filter(|id| id.kind == adiv5::DP_WRITE)
        .copied()
        .collect();
    let between = (decoded[1].store.items().keys())
        .any(|id| id.kind != adiv5::DP_WRITE && writes[0] < *id && *id < writes[1]);
    assert!(between, "another kind lies between the first two DP writes");
    let first = &decoded[1].store.items()[&writes[0]];
    let mut h = panel(&decoded, 1, first, map, &fixture());
    h.get_by_label("next dp-write \u{25b8}").click();
    h.run();
    assert_eq!(h.state().selected, Some((1, writes[1])));
}

#[test]
fn the_collapse_control_stays_where_it_is_pressed() {
    use egui_kittest::kittest::Queryable;
    let (decoded, map, _) = decode(&fixture());
    let t = transfers(&decoded);
    let mut h = panel(&decoded, 0, t[0], map, &fixture());
    let at = h.get_by_label("\u{21e5}").rect();
    h.get_by_label("\u{21e5}").click();
    h.run();
    assert!(h.state().collapsed);
    assert_eq!(Panel::reserved(h.state(), 360.0), Panel::COLLAPSED);
    assert_eq!(h.get_by_label("\u{21e4}").rect(), at);
    assert!(
        h.query_by_label("complete").is_none(),
        "collapsed to its control"
    );
    h.get_by_label("\u{21e4}").click();
    h.run();
    assert!(!h.state().collapsed);
    h.get_by_label("complete");
}

#[test]
fn pointing_at_a_section_or_the_heading_lights_its_span() {
    use egui_kittest::kittest::Queryable;
    let (decoded, map, _) = decode(&fixture());
    let transfer = (decoded[0].store.items().values())
        .find(|i| i.field(swd::DATA).is_some())
        .unwrap();
    let mut h = panel(&decoded, 0, transfer, map, &fixture());
    assert_eq!(h.state().lit, None);
    h.get_by_label_contains("data  0x").hover();
    h.run();
    assert_eq!(h.state().lit, transfer.field(swd::DATA).unwrap().span);
    let [dir, port, a, ack, data] = [swd::DIR, swd::PORT, swd::A, swd::ACK, swd::DATA].map(|f| {
        let v = &transfer.field(f).unwrap().value;
        decoded[0].schema.value_text(transfer.id.kind, f, v)
    });
    let fullest = format!("{dir} {port} {a}: {ack}, {data}");
    h.get_by_label(&fullest).hover();
    h.run();
    let whole = Span {
        start: transfer.start,
        end: transfer.end.unwrap(),
    };
    assert_eq!(h.state().lit, Some(whole));
}

#[test]
fn read_as_lists_what_reads_it_and_a_link_selects_what_it_names() {
    use egui_kittest::kittest::Queryable;
    let (decoded, map, _) = decode(&fixture());
    let reads = |t: &escapement_tickwave_decode::Item| -> Vec<Id> {
        (decoded[1].store.items().values())
            .filter(|i| (i.links.iter()).any(|(_, r)| *r == Ref::Upstream(t.id)))
            .map(|i| i.id)
            .collect()
    };
    // A transfer a DP read reads, and nothing else.
    let transfer = (transfers(&decoded).into_iter())
        .find(|t| {
            let r = reads(t);
            r.len() == 1 && r[0].kind == adiv5::DP_READ
        })
        .unwrap();
    let reader = reads(transfer)[0];
    let mut h = panel(&decoded, 0, transfer, map, &fixture());
    // Room for the whole of it.
    h.state_mut().split.height = 500.0;
    h.run();
    // Among the links, by its title, which names how it reads it: a click selects it.
    assert_eq!(h.query_all_by_label_contains("read as ").count(), 1);
    h.get_by_label_contains("read as ").click();
    h.run();
    assert_eq!(h.state().selected, Some((1, reader)));
    // The DP read's link to its transfer, in SWD below, named by its label, selects the transfer
    // again.
    h.get_by_label_contains("the SWD transfer Read DP ").click();
    h.run();
    assert_eq!(h.state().selected, Some((0, transfer.id)));
}

#[test]
fn the_list_shows_an_analysis_as_rows_filters_them_and_selects_one() {
    use egui_kittest::kittest::Queryable;
    let (decoded, map, _) = decode(&fixture());
    let timebase = open(&fixture()).timebase();
    let time = |i: &escapement_tickwave_decode::Item| {
        format!(
            "{}  ",
            format_interval(map.axis_saturating(i.start), timebase, map.m())
        )
    };
    let t = transfers(&decoded);
    let mut h = panel(&decoded, 0, t[0], map, &fixture());
    h.get_by_label_contains(&time(t[1]));
    // SWD has kinds besides its transfers, so each row says its kind.
    assert!(
        h.query_by_label_contains(&format!("{}transfer  ", time(t[1])))
            .is_some()
    );
    h.get_by_label_contains(&time(t[3])).click();
    h.run();
    assert_eq!(h.state().selected, Some((0, t[3].id)));
    h.get_by_label_contains(&time(t[2])).hover();
    h.run();
    let span = Span {
        start: t[2].start,
        end: t[2].end.unwrap(),
    };
    assert_eq!(h.state().lit, Some(span));
    // A selection far down scrolls the list to it.
    let last = *t.last().unwrap();
    assert!(h.query_by_label_contains(&time(last)).is_none());
    h.state_mut().selected = Some((0, last.id));
    h.run();
    let row = h.get_by_label_contains(&time(last)).rect();
    // Once there, the list scrolls as the reader scrolls it.
    h.event(egui::Event::PointerMoved(row.center()));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 2000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Default::default(),
    });
    h.run_steps(60);
    assert!(h.query_by_label_contains(&time(last)).is_none());

    // ADIv5's rows, then without its DP writes, then only those holding a condition.
    choose(&mut h, "Analysis", decoded[1].name);
    assert_eq!(h.state().listed, Some(1));
    let items: Vec<_> = decoded[1].store.items().values().collect();
    let write = *(items.iter())
        .find(|i| i.id.kind == adiv5::DP_WRITE)
        .unwrap();
    h.get_by_label_contains(&time(write));
    kinds(&mut h, &["dp-write"]);
    assert!(h.query_by_label_contains(&time(write)).is_none());
    let marked = (items.iter()).find(|i| escapement_tickwave_egui::track::condition(i));
    let plain = (items.iter())
        .find(|i| i.id.kind != adiv5::DP_WRITE && !escapement_tickwave_egui::track::condition(i))
        .unwrap();
    h.get_by_label_contains(&time(plain));
    kinds(&mut h, &["marked only"]);
    assert!(h.query_by_label_contains(&time(plain)).is_none());
    let marked = marked.expect("an ADIv5 item holding a condition");
    h.get_by_label_contains(&time(marked));

    // With nothing chosen, the list is the selected item's analysis, with its kinds to filter.
    let mut h = panel(&decoded, 1, write, map, &fixture());
    h.state_mut().text = false;
    h.run();
    let all = format!("All {} kinds", decoded[1].schema.kinds.len());
    h.get_by_label(&all);
    // Each row says its kind while more than one is shown.
    h.get_by_label_contains(&format!("{}dp-write  ", time(write)));
    kinds(&mut h, &["context", "dp-read", "ap-write", "ap-read"]);
    h.get_by_label_contains(&time(write));
    assert!(
        h.query_by_label_contains(&format!("{}dp-write  ", time(write)))
            .is_none()
    );
}

/// The List's "copy rows" copies the rows it shows, a line each, its columns tab-separated: the
/// kind only while the List names each row's, the mark's column on every row.
#[test]
fn the_lists_copy_writes_the_rows_shown_tab_separated() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let (decoded, map, _) = decode(&fixture());
    let timebase = open(&fixture()).timebase();
    let time = |i: &escapement_tickwave_decode::Item| {
        format_interval(map.axis_saturating(i.start), timebase, map.m())
    };
    // The start as the copy writes it: milliseconds, a plain number, to the ns tick.
    let ms = |i: &escapement_tickwave_decode::Item| {
        let t = map.axis_saturating(i.start);
        format!("{}.{:06}", t / 1_000_000, t % 1_000_000)
    };
    let t = transfers(&decoded);
    let mut h = panel(&decoded, 0, t[0], map, &fixture());
    h.get_by_label("More for the List").click();
    h.run();
    h.get_by_label("Copy the rows").click();
    h.step();
    let text = copied(&h).expect("copy rows copies");
    // Each time a plain ASCII number of milliseconds; a label keeps its own characters, as a WAIT
    // run's "µs" does.
    let plain = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    assert!(
        (text.lines().skip(1)).all(|l| l.split('\t').next().is_some_and(plain)),
        "{text}"
    );
    let lines: Vec<&str> = text.lines().collect();
    // A header, then every item of SWD's, each with its kind.
    assert_eq!(lines[0], "time (ms)\tkind\tlabel\tmarked");
    assert_eq!(lines.len() - 1, decoded[0].store.items().len(), "{text}");
    assert!(text.ends_with('\n'));
    let row = (lines.iter())
        .find(|l| l.starts_with(&format!("{}\t", ms(t[1]))))
        .unwrap();
    let cells: Vec<&str> = row.split('\t').collect();
    assert_eq!(cells.len(), 4, "{row}");
    assert_eq!(cells[1], "transfer");
    // The label the row shows.
    let named = format!("{}  transfer  ", time(t[1]));
    let shown = h.get_by_label_contains(&named);
    assert_eq!(
        shown.accesskit_node().label().unwrap(),
        format!("{}  transfer  {}", time(t[1]), cells[2])
    );

    // ADIv5's rows without its DP writes, only those holding a condition: each marked.
    choose(&mut h, "Analysis", decoded[1].name);
    kinds(&mut h, &["dp-write", "marked only"]);
    h.get_by_label("More for the List").click();
    h.run();
    h.get_by_label("Copy the rows").click();
    h.step();
    let text = copied(&h).unwrap();
    let marked = (decoded[1].store.items().values())
        .filter(|i| i.id.kind != adiv5::DP_WRITE && escapement_tickwave_egui::track::condition(i))
        .count();
    assert!(marked > 0);
    assert_eq!(text.lines().count() - 1, marked, "{text}");
    assert!(text.lines().skip(1).all(|l| l.ends_with("\t!")), "{text}");

    // One kind shown: no kind column.
    kinds(&mut h, &["context", "dp-read", "ap-write"]);
    h.get_by_label("More for the List").click();
    h.run();
    h.get_by_label("Copy the rows").click();
    h.step();
    let text = copied(&h).unwrap();
    assert_eq!(text.lines().next(), Some("time (ms)\tlabel\tmarked"));
    assert!(text.lines().count() > 1);
    assert!(text.lines().all(|l| l.split('\t').count() == 3), "{text}");
}

/// An analysis of one byte an item, its kind's text the byte, `None` a byte it could not know:
/// each byte 1000 ticks after the one before.
fn bytes_decoded(bytes: &[Option<u8>]) -> Decoded {
    let values = (bytes.iter())
        .map(|b| match b {
            Some(b) => Value::Word {
                value: u64::from(*b),
                bits: 8,
            },
            None => Value::Unknown {
                reason: escapement_tickwave_decode::Reason(0),
                needs: None,
            },
        })
        .collect();
    text_decoded(
        "bytes",
        escapement_tickwave_decode::FieldType::Word { bits: 8 },
        values,
    )
}

/// An analysis named `name` of one item a value, its kind's text a field of type `ty`: each
/// item 1000 ticks after the one before.
fn text_decoded(
    name: &'static str,
    ty: escapement_tickwave_decode::FieldType,
    values: Vec<Value>,
) -> Decoded {
    use escapement_tickwave_decode::{FieldId, KindDecl, field};
    let byte = KindDecl::new("byte").with_fields(vec![field("data", ty)]);
    decoded_of(name, byte.with_text(FieldId(0)), values)
}

/// An analysis named `name` of items of the one kind `kind`, each with one of `values` in its
/// first field, a thousand ticks apart.
fn decoded_of(
    name: &'static str,
    kind: escapement_tickwave_decode::KindDecl,
    values: Vec<Value>,
) -> Decoded {
    use escapement_tickwave_decode::{FieldId, KindId};
    let schema = Schema::new(vec![kind]).with_reasons(["a framing error"]);
    let mut store = Store::with_keep(all());
    let given = store.fill(&schema, None, |out| {
        for (start, value) in (1000..).step_by(1000).zip(&values) {
            let mut item = out.item(KindId(0), start);
            item.set(FieldId(0), value);
            item.close(start + 800);
        }
    });
    given.unwrap();
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    let density = Density::of(&schema, store.items(), &map, condition);
    Decoded {
        name,
        schema,
        store,
        density,
        labels: Labels::default(),
        parts: false,
    }
}

#[test]
fn the_text_joins_an_analysis_bytes_into_lines_each_character_from_its_item() {
    use egui_kittest::kittest::{NodeT as _, Queryable};
    let text: Vec<Option<u8>> = (b"hi\r\nok\n".iter().map(|&b| Some(b)))
        .chain([None, Some(b'z'), Some(0x15)])
        .collect();
    let decoded = vec![bytes_decoded(&text)];
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    let items: Vec<_> = decoded[0].store.items().values().cloned().collect();
    let mut h = panel(&decoded, 0, &items[0], map, &fixture());
    h.get_by_label("Text").click();
    h.run();
    assert!(h.state().text);
    h.get_by_label_contains("  hi\\n");
    // As copied, a line holding a byte its decoder couldn't know ends in a mark.
    h.get_by_label("More for the Text").click();
    h.run();
    h.get_by_label("Copy the text").click();
    h.step();
    let copy = copied(&h).expect("copies the text");
    let lines: Vec<&str> = copy
        .lines()
        .map(|l| l.split_once('\t').unwrap().1)
        .collect();
    assert_eq!(lines, ["hi\\n", "ok\\n", "\u{b7}z\\x15\t!"]);
    h.run();
    let ok = h.get_by_label_contains("  ok\\n").rect();
    h.get_by_label_contains("  \u{b7}z\\x15");
    // Across "ok\n", the pointer lights each character's byte in turn; a click selects one.
    let span = |i: &escapement_tickwave_decode::Item| Span {
        start: i.start,
        end: i.end.unwrap(),
    };
    let mut seen = vec![];
    let mut x = ok.left();
    while x < ok.right() {
        h.event(egui::Event::PointerMoved(egui::pos2(x, ok.center().y)));
        h.run();
        if let Some(l) = h.state().lit
            && seen.last() != Some(&l)
        {
            seen.push(l);
        }
        x += 1.0;
    }
    assert_eq!(seen, [span(&items[4]), span(&items[5]), span(&items[6])]);
    // Back onto the "k", then a click.
    let mut x = ok.left();
    while h.state().lit != Some(span(&items[5])) {
        h.event(egui::Event::PointerMoved(egui::pos2(x, ok.center().y)));
        h.run();
        x += 1.0;
    }
    let at = egui::pos2(x - 1.0, ok.center().y);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
    }
    h.run();
    assert_eq!(h.state().selected, Some((0, items[5].id)));

    // A second analysis, of frames whose text is two bytes each, chosen by name: a lone carriage
    // return escaped, and a line without a newline wrapping.
    let frames = |b: &[u8]| Value::Bits {
        bytes: b.to_vec().into(),
        bits: 8 * b.len() as u32,
    };
    let long = [b'a'; escapement_tickwave_egui::panel::LINE_AT_MOST + 2];
    let mut values = vec![frames(b"x\r"), frames(b"y\n")];
    values.extend(long.chunks(2).map(frames));
    let ty = escapement_tickwave_decode::FieldType::Bits { max: 16 };
    let decoded = vec![bytes_decoded(&text), text_decoded("frames", ty, values)];
    let mut h = panel(&decoded, 0, &items[0], map, &fixture());
    h.state_mut().text = true;
    h.run();
    h.get_by_label_contains("  hi\\n");
    choose(&mut h, "Analysis", "frames");
    assert_eq!(
        h.state().texted,
        Some((1, escapement_tickwave_decode::KindId(0)))
    );
    h.get_by_label_contains("  x\\ry\\n");
    // Its first line ends at `LINE_AT_MOST`, and each row that begins a line has its time.
    let rows: Vec<String> = (h.query_all_by_label_contains("aa"))
        .filter_map(|n| n.accesskit_node().label())
        .collect();
    let begins: Vec<usize> = (0..rows.len())
        .filter(|&k| !rows[k].starts_with('a'))
        .collect();
    let run = |rows: &[String]| rows.concat().matches('a').count();
    assert_eq!((begins.len(), begins[0]), (2, 0), "{rows:?}");
    let first = run(&rows[..begins[1]]);
    assert_eq!(first, escapement_tickwave_egui::panel::LINE_AT_MOST);
    assert_eq!(run(&rows), long.len());
    assert!(h.query_by_label_contains("  hi\\n").is_none());

    // With no analysis declaring text, a note.
    let (swd, map, _) = decode(&fixture());
    let t = transfers(&swd);
    let mut h = panel(&swd, 0, t[0], map, &fixture());
    h.state_mut().text = true;
    h.run();
    h.get_by_label("No analysis here reads as text.");
}

/// Two lines that carry text at once, each a kind of one analysis, read apart: the dropdown has an
/// entry for each, and the first shows until the other is chosen, or an item of the other's is
/// selected.
#[test]
fn two_kinds_of_text_read_apart() {
    use egui_kittest::kittest::Queryable;
    use escapement_tickwave_decode::{FieldId, FieldType, Id, KindDecl, KindId, Val, field};
    let kind = |name: &'static str| {
        KindDecl::new(name)
            .with_fields(vec![field("data", FieldType::Word { bits: 8 })])
            .with_text(FieldId(0))
    };
    let schema = Schema::new(vec![
        KindDecl::new("transaction"),
        kind("mosi"),
        kind("miso"),
    ]);
    let mut store = Store::with_keep(all());
    let given = store.fill(&schema, None, |out| {
        for (start, sent) in (1000..).step_by(1000).zip(*b"ohki") {
            let word = u64::from(sent);
            // o and k went out while h and i came back.
            let (at, k) = ((start - 1000) / 2000 * 2000 + 1000, (start / 1000 + 1) % 2);
            let mut item = out.item(KindId(1 + k as u16), at);
            item.set(FieldId(0), Val::Word(word));
            item.close(at + 800);
        }
    });
    given.unwrap();
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    let density = Density::of(&schema, store.items(), &map, condition);
    let decoded = vec![Decoded {
        name: "SPI",
        schema,
        store,
        density,
        labels: Labels::default(),
        parts: false,
    }];
    let first = decoded[0].store.items().values().next().unwrap();
    let mut h = panel(&decoded, 0, first, map, &fixture());
    h.state_mut().selected = None;
    h.state_mut().text = true;
    h.run();
    h.get_by_label_contains("  ok");
    assert!(h.query_by_label_contains("  hi").is_none());
    choose(&mut h, "Analysis", "SPI, miso");
    h.get_by_label_contains("  hi");
    assert!(h.query_by_label_contains("  ok").is_none());
    // With none chosen, the selected item's kind.
    h.state_mut().texted = None;
    h.run();
    h.get_by_label_contains("  ok");
    h.state_mut().selected = Some((0, Id::new(KindId(2), 1000)));
    h.run();
    h.get_by_label_contains("  hi");
}

/// The focused node's role and label.
fn focused<S>(h: &Harness<'_, S>) -> Option<(egui::accesskit::Role, String)> {
    use egui_kittest::kittest::{NodeT, Queryable, by};
    let n = h.query(by().predicate(|n| n.is_focused()))?;
    let a = n.accesskit_node();
    Some((a.role(), a.label().unwrap_or_default()))
}

/// What Tab reaches from what has the focus, once round to it again: each stop's role and label.
fn tab_stops<S>(h: &mut Harness<'_, S>) -> Vec<(egui::accesskit::Role, String)> {
    let first = focused(h).expect("a focus to start from");
    let mut stops = vec![first.clone()];
    for _ in 0..100 {
        h.key_press(egui::Key::Tab);
        h.run();
        let at = focused(h).expect("a focus");
        if at == first {
            return stops;
        }
        stops.push(at);
    }
    panic!("Tab never came back to {first:?}: {stops:?}");
}

/// Items | Text says what the list's place holds, and Text pressed again goes back to the items.
/// Neither moves as it is pressed, nor does the edge under the list.
#[test]
fn text_pressed_again_goes_back_to_the_items() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{Queryable, by};
    let decoded = vec![bytes_decoded(&[Some(b'h'), Some(b'i')])];
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    let first = decoded[0].store.items().values().next().unwrap();
    let mut h = panel(&decoded, 0, first, map, &fixture());
    let places = |h: &Harness<'_, PanelState>| {
        let of = |name, role| h.get(by().role(role).label(name)).rect();
        [
            of("Items", Role::Button),
            of("Text", Role::Button),
            of("Height of the item selected", Role::Splitter),
        ]
    };
    let at = places(&h);
    for (press, text) in [
        ("Text", true),
        ("Text", false),
        ("Text", true),
        ("Items", false),
        ("Items", false),
    ] {
        h.get(by().role(Role::Button).label(press)).click();
        h.run();
        assert_eq!(h.state().text, text, "{press}");
        assert_eq!(h.query_by_label("Lines").is_some(), text);
        assert_eq!(h.query_by_role(Role::ListBox).is_some(), !text);
        assert_eq!(places(&h), at, "{press}");
    }
}

/// With nothing selected the panel says how to select an item, under its items; the text has all of
/// the room instead, until something is selected.
#[test]
fn the_panel_says_how_to_select_an_item() {
    use egui_kittest::kittest::Queryable;
    let decoded = vec![bytes_decoded(&[Some(b'h'), Some(b'i')])];
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    let first = decoded[0].store.items().values().next().unwrap();
    let mut h = panel(&decoded, 0, first, map, &fixture());
    let says = |h: &Harness<'_, PanelState>| {
        let how = "Click an item in the list or on its track.";
        let edge = h.query_by_label("Height of the item selected").is_some();
        (h.query_by_label(how).is_some(), edge)
    };
    assert_eq!(says(&h), (false, true));
    h.state_mut().selected = None;
    h.run();
    assert_eq!(says(&h), (true, true));
    h.state_mut().text = true;
    h.run();
    assert_eq!(says(&h), (false, false));
    h.state_mut().selected = Some((0, first.id));
    h.run();
    assert_eq!(says(&h), (false, true));
}

/// The edge between the two parts goes where the pointer drags it, and no further than leaves
/// either 120 points.
#[test]
fn the_edge_between_the_list_and_the_item_is_dragged() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    let (decoded, map, _) = decode(&fixture());
    let t = transfers(&decoded);
    let mut h = panel(&decoded, 0, t[0], map, &fixture());
    let edge = |h: &Harness<'_, PanelState>| h.get_by_role(Role::Splitter).rect();
    let list = |h: &Harness<'_, PanelState>| h.get_by_role(Role::ListBox).rect();
    let drag = |h: &mut Harness<'_, PanelState>, by: f32| {
        // Not by its middle, which the edge isn't to jump to.
        let from = edge(h).center() + egui::vec2(0.0, 3.0);
        for at in [from, from + egui::vec2(0.0, by)] {
            h.event(egui::Event::PointerMoved(at));
            h.run();
            if at == from {
                h.event(press(at, true));
                h.run();
            }
        }
        h.event(press(from + egui::vec2(0.0, by), false));
        h.run();
    };
    let (at, height) = (edge(&h), h.state().split.height);
    drag(&mut h, -60.0);
    assert_eq!(h.state().split.height, height + 60.0);
    assert_eq!(edge(&h), at.translate(egui::vec2(0.0, -60.0)));
    assert_eq!(list(&h).bottom(), edge(&h).top(), "the list ends at it");
    drag(&mut h, 2000.0);
    assert_eq!(h.state().split.height, 120.0);
    drag(&mut h, -2000.0);
    assert_eq!(list(&h).height(), 120.0);
}

/// A press of the pointer's button at `at`, or its release.
fn press(at: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }
}

/// An item selected elsewhere is brought into sight in the list, near its middle, and the list
/// stays as it is where it shows the item's row already.
#[test]
fn the_list_brings_the_item_selected_into_sight_and_moves_for_nothing_else() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT as _, Queryable};
    let (decoded, map, _) = decode(&fixture());
    let t = transfers(&decoded);
    let ids: Vec<Id> = decoded[0].store.items().keys().copied().collect();
    let mut h = panel(&decoded, 0, t[0], map, &fixture());
    // What the list shows whole, by their labels, and the one selected of them.
    let shown = |h: &Harness<'_, PanelState>| {
        let list = h.get_by_role(Role::ListBox).rect();
        let whole = h
            .query_all_by_role(Role::ListBoxOption)
            .filter(|n| list.contains_rect(n.rect()));
        let mut on = None;
        let rows: Vec<String> = (whole.enumerate())
            .map(|(k, n)| {
                let node = n.accesskit_node();
                if node.is_selected() == Some(true) {
                    on = Some(k);
                }
                node.label().unwrap_or_default()
            })
            .collect();
        (rows, on)
    };
    let (top, on) = shown(&h);
    assert_eq!(on, Some(0));
    let last = top.len() - 1;
    h.state_mut().selected = Some((0, ids[last]));
    h.run();
    assert_eq!(shown(&h), (top.clone(), Some(last)), "the last in sight");
    h.state_mut().selected = Some((0, ids[last + 1]));
    h.run();
    let (rows, on) = shown(&h);
    assert_ne!(rows, top, "one out of sight");
    let on = on.expect("its row in sight");
    assert!(on.abs_diff(rows.len() / 2) <= 1, "{on} of {}", rows.len());
}

/// Where the panel is too low for the list and the item selected, the item takes the list's place
/// as the reader selects one, with the way back at its head.
#[test]
fn an_item_selected_takes_the_lists_place_in_a_low_panel() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    let (decoded, map, _) = decode(&fixture());
    let t = transfers(&decoded);
    let mut h = placed(&decoded, 0, t[0], map, &fixture(), Some(240.0));
    let shows = |h: &Harness<'_, PanelState>| {
        let list = h.query_by_role(Role::ListBox).is_some();
        (list, h.query_by_label("complete").is_some())
    };
    // Not for one a host selects.
    assert_eq!(shows(&h), (true, false));
    let row = |h: &Harness<'_, PanelState>, k: usize| {
        h.get_all_by_role(Role::ListBoxOption)
            .nth(k)
            .unwrap()
            .click();
    };
    row(&h, 0);
    h.run();
    assert_eq!(shows(&h), (false, true));
    let at = h.state().selected;
    h.get_by_label("\u{25c2} Back to the list").click();
    h.run();
    assert_eq!(shows(&h), (true, false));
    assert_eq!(h.state().selected, at, "it stays selected");
    row(&h, 0);
    h.run();
    assert_eq!(shows(&h), (false, true), "its row again");
}

/// The List is one Tab stop, however many rows it shows. Its keys move its active row as the web
/// view's do, and Enter selects it: ↓ ↓ from none selected reaches the second row; from the
/// selected item's row where none is active; a page the rows it shows whole less one; Home End the
/// first and last; held at either end. A click on a row selects it and gives the List the keys.
#[test]
fn the_lists_keys_move_its_active_row_and_enter_selects_it() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT as _, Queryable};
    let (decoded, map, _) = decode(&fixture());
    let t = transfers(&decoded);
    // The List's rows: the analysis's items in id order, every kind shown.
    let rows: Vec<Id> = decoded[0].store.items().keys().copied().collect();
    let last = rows.len() - 1;
    let mut h = panel(&decoded, 0, t[0], map, &fixture());
    h.state_mut().selected = None;
    h.state_mut().text = false;
    h.run();
    // The rows the list box shows whole, by their nodes.
    let boxed = h.get_by_role(Role::ListBox).rect();
    let whole = (h.query_all_by_role(Role::ListBoxOption))
        .filter(|n| boxed.contains_rect(n.rect()))
        .count();
    assert!(whole > 3, "{whole}");
    h.get_by_role(Role::ListBox).focus();
    h.run();
    let stops = tab_stops(&mut h);
    let of = |role: Role| stops.iter().filter(|(r, _)| *r == role).count();
    let one = (of(Role::ListBox), of(Role::ListBoxOption));
    assert_eq!(one, (1, 0), "one Tab stop: {stops:?}");
    let keys = |h: &mut Harness<'_, PanelState>, keys: &[egui::Key]| {
        for &k in keys.iter().chain([&egui::Key::Enter]) {
            h.key_press(k);
            h.run();
        }
        let s = h.state().selected;
        rows.iter().position(|&id| s == Some((0, id)))
    };
    use egui::Key::{ArrowDown, ArrowUp, End, Home, PageDown, PageUp};
    assert_eq!(keys(&mut h, &[ArrowDown, ArrowDown]), Some(1), "from none");
    assert_eq!(keys(&mut h, &[PageDown]), Some(1 + whole - 1), "a page");
    assert_eq!(keys(&mut h, &[PageUp]), Some(1), "a page back");
    assert_eq!(
        keys(&mut h, &[ArrowUp, ArrowUp, ArrowUp]),
        Some(0),
        "held at the first"
    );
    assert_eq!(
        keys(&mut h, &[End, ArrowDown, PageDown]),
        Some(last),
        "held at the last"
    );
    assert_eq!(keys(&mut h, &[Home]), Some(0));
    // ↑ from none to the first.
    let mut h = panel(&decoded, 0, t[0], map, &fixture());
    h.state_mut().selected = None;
    h.state_mut().text = false;
    h.run();
    h.get_by_role(Role::ListBox).focus();
    h.run();
    assert_eq!(keys(&mut h, &[ArrowUp]), Some(0), "↑ from none");
    // From the selected item's row, where none is active.
    let mut h = panel(&decoded, 0, t[0], map, &fixture());
    h.state_mut().selected = Some((0, rows[5]));
    h.state_mut().text = false;
    h.run();
    h.get_by_role(Role::ListBox).focus();
    h.run();
    assert_eq!(keys(&mut h, &[ArrowDown]), Some(6), "from the selected row");
    // A click on a row selects it and gives the List the keys, which go on from it. Its focus
    // reads as the row's, the List's active one.
    h.key_press(egui::Key::Escape);
    h.run();
    assert_eq!(focused(&h), None);
    let row = h.get_all_by_role(Role::ListBoxOption).nth(3).unwrap();
    let label = row.accesskit_node().label().unwrap();
    row.click();
    h.run();
    let at = (rows.iter())
        .position(|&id| h.state().selected == Some((0, id)))
        .expect("a row selected");
    assert_eq!(
        focused(&h),
        Some((Role::ListBoxOption, label)),
        "the List has the keys"
    );
    assert_eq!(
        keys(&mut h, &[ArrowDown]),
        Some(at + 1),
        "on from the clicked row"
    );
}

/// The Text is one Tab stop, its lines none, and its keys scroll it.
#[test]
fn the_text_is_one_tab_stop_its_keys_scroll_it() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT as _, Queryable};
    let byte = |b: u8| Value::Word {
        value: u64::from(b),
        bits: 8,
    };
    // A hundred lines, more than the panel shows, and a last.
    let text: Vec<Value> = ((0..100).flat_map(|k| [byte(b'0' + (k % 10) as u8), byte(b'\n')]))
        .chain([byte(b'z'), byte(b'\n')])
        .collect();
    let ty = escapement_tickwave_decode::FieldType::Word { bits: 8 };
    let decoded = vec![text_decoded("uart", ty, text)];
    let items: Vec<_> = decoded[0].store.items().values().cloned().collect();
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    let mut h = panel(&decoded, 0, &items[0], map, &fixture());
    h.state_mut().text = true;
    h.run();
    h.get_by_label("Lines").focus();
    h.run();
    let stops = tab_stops(&mut h);
    let region = |s: &(Role, String)| s.0 == Role::ScrollView;
    assert_eq!(stops.iter().filter(|s| region(s)).count(), 1, "{stops:?}");
    assert!(
        stops.iter().all(|s| !s.1.contains("\\n")),
        "no line a stop: {stops:?}"
    );
    let first = |h: &Harness<'_, PanelState>| {
        let lines = h.query_all_by_role(Role::Button).filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.ends_with("\\n"))
        });
        lines.map(|n| n.rect().top()).fold(f32::INFINITY, f32::min)
    };
    h.get_by_role(Role::ScrollView).focus();
    h.run();
    let before = first(&h);
    h.key_press(egui::Key::PageDown);
    h.run();
    let paged = first(&h);
    h.key_press(egui::Key::End);
    h.run();
    h.get_by_label_contains("z\\n");
    h.key_press(egui::Key::Home);
    h.run();
    assert_eq!(first(&h), before, "back at the top");
    assert!(paged != before, "a page down");
}

/// An export is named after its analysis's id, as the web view's downloads are: the List's rows
/// `<id>.tsv`, the Text's lines `<id>.txt`, the selected item `<id>-item.txt`. Where no id names
/// the analysis: `items.tsv`, `text.txt` and `item.txt`.
#[test]
fn an_export_is_named_after_its_analysis() {
    use egui_kittest::kittest::Queryable;
    let ty = || escapement_tickwave_decode::FieldType::Word { bits: 8 };
    let byte = |b: u8| Value::Word {
        value: u64::from(b),
        bits: 8,
    };
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    for (id, names) in [
        ("uart", ["uart.tsv", "uart.txt", "uart-item.txt"]),
        ("", ["items.tsv", "text.txt", "item.txt"]),
    ] {
        let decoded = vec![text_decoded(
            id,
            ty(),
            b"hi\n".iter().map(|&b| byte(b)).collect(),
        )];
        let items: Vec<_> = decoded[0].store.items().values().cloned().collect();
        let mut h = panel(&decoded, 0, &items[0], map, &fixture());
        h.state_mut().enable_export(true);
        let mut saved = vec![];
        for (text, more, save) in [
            (false, "More for the List", "Save rows as TSV…"),
            (true, "More for the Text", "Save the text…"),
            (true, "More for the selected item", "Save item as text…"),
        ] {
            h.state_mut().text = text;
            h.run();
            h.get_by_label(more).click();
            h.run();
            h.get_by_label(save).click();
            h.run();
            let export = h.state_mut().take_export().expect(save);
            saved.push(export.filename);
        }
        assert_eq!(saved, names, "{id:?}");
    }
}

/// A selected item's long value takes further lines within the panel, words apart or one unbroken
/// run, so nothing beside it is pushed out of sight.
#[test]
fn a_long_value_of_the_item_wraps_inside_the_panel() {
    use egui_kittest::kittest::Queryable;
    use escapement_tickwave_decode::{FieldType, KindDecl, field};
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    let text = field("data", FieldType::Text { max: 256 });
    let write = KindDecl::new("write").with_fields(vec![text]);
    for value in ["0x5a ".repeat(50).trim_end().to_owned(), "5a".repeat(120)] {
        let decoded = vec![decoded_of(
            "bus",
            write.clone(),
            vec![Value::Text(value.clone())],
        )];
        let items: Vec<_> = decoded[0].store.items().values().cloned().collect();
        let h = panel(&decoded, 0, &items[0], map, &fixture());
        let end = h.get_by_label("More for the selected item").rect();
        let shown = h.get_by_label(&value).rect();
        assert!(shown.right() <= end.right() + 0.5, "{shown:?} past {end:?}");
        assert!(shown.height() > 2.0 * end.height(), "{shown:?} on lines");
    }
}

#[test]
fn a_narrow_panel_sits_under_the_plot_and_scrolls_inside() {
    use egui_kittest::kittest::Queryable;
    let at_least = 360.0 + Panel::PLOT_AT_LEAST;
    assert!(Panel::fits_beside(at_least, 360.0));
    assert!(!Panel::fits_beside(at_least - 1.0, 360.0));
    let (decoded, map, _) = decode(&fixture());
    let t = transfers(&decoded);
    let height = 200.0;
    let mut h = placed(&decoded, 0, t[0], map, &fixture(), Some(height));
    // The whole width under the plot, its control at the top right.
    let at = h.get_by_label("\u{21e5}").rect();
    // The window's right edge, inside the harness's 8-point margin.
    assert_eq!(at.right(), 400.0 - 8.0);
    assert!(
        at.top() >= PLOT && at.top() < PLOT + 20.0,
        "just under the plot: {at:?}"
    );
    // The list scrolls inside the height: its rows end above the panel's foot.
    let foot = at.top() + height;
    let rows: Vec<egui::Rect> = (t.iter())
        .filter_map(|i| {
            let time = format_interval(
                map.axis_saturating(i.start),
                open(&fixture()).timebase(),
                map.m(),
            );
            h.query_by_label_contains(&format!("{time}  "))
                .map(|n| n.rect())
        })
        .collect();
    assert!(
        !rows.is_empty() && rows.len() < t.len(),
        "{} rows",
        rows.len()
    );
    // What comes after the panel starts at its foot, however long the list.
    let after = h.get_by_label("after the panel").rect().top();
    assert!(
        after >= foot && after < foot + 10.0,
        "{after} after a foot at {foot}"
    );
    // Collapsed, it keeps its control's row, the control where it was.
    h.get_by_label("\u{21e5}").click();
    h.run();
    assert_eq!(Panel::reserved_height(h.state(), height), Panel::COLLAPSED);
    assert_eq!(h.get_by_label("\u{21e4}").rect(), at);
    let after = h.get_by_label("after the panel").rect().top();
    let row = at.top() + Panel::COLLAPSED;
    assert!(
        after >= row && after < row + 10.0,
        "{after} after the control's row"
    );
}

/// What the side panel costs over a million items in each of two analyses. A fresh panel reads
/// its stores a slice a frame. After that a new selection, a new analysis listed or texted, a
/// filter, and stores gaining a thousand items a frame each cost what changed. Run with
/// `--ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn panel_frame_times() {
    use egui_kittest::kittest::Queryable;
    const N: usize = 1_000_000;
    let values: Vec<Option<u8>> = (0..N).map(|k| Some(b'a' + (k % 26) as u8)).collect();
    let mut a = bytes_decoded(&values);
    a.name = "upstream";
    let mut b = bytes_decoded(&values);
    b.name = "downstream";
    let decoded = vec![a, b];
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    let ids: Vec<Id> = decoded[0].store.items().keys().copied().collect();
    let middle = &decoded[0].store.items()[&ids[N / 2]];
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let timed = |step: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        step();
        t.elapsed().as_secs_f64() * 1e3
    };
    for text in [false, true] {
        let what = if text { "text" } else { "items" };
        let mut h = panel(&decoded, 0, middle, map, &fixture());
        h.state_mut().text = text;
        h.run();
        // A new selection, and the other analysis chosen.
        let mut chosen = vec![];
        for k in 0..20 {
            h.state_mut().selected = Some((0, ids[N / 2 + k + 1]));
            h.state_mut().listed = Some(k % 2);
            h.state_mut().texted = Some((k % 2, escapement_tickwave_decode::KindId(0)));
            chosen.push(timed(&mut || h.step()));
        }
        let mut kept = vec![];
        for _ in 0..50 {
            kept.push(timed(&mut || h.step()));
        }
        println!(
            "{what}: a new selection {:.2} ms (median of 20), a frame after {:.2} ms (median of 50)",
            median(chosen),
            median(kept)
        );
        if !text {
            // A kind left out and put back, and the marked only and all again.
            let mut filtered = vec![];
            for _ in 0..10 {
                for label in ["byte", "marked only"] {
                    h.get_by_label(label).click();
                    filtered.push(timed(&mut || h.step()));
                    h.step();
                }
            }
            println!(
                "items: a new filter {:.2} ms (median of 20)",
                median(filtered)
            );
        }
    }
    // A fresh panel reading both stores.
    let mut state = PanelState::default();
    state.selected = Some((0, middle.id));
    let timebase = open(&fixture()).timebase();
    let palette = escapement_tickwave_egui::Palette::from_visuals(&egui::Visuals::default());
    // Built, the harness runs two frames, timed together.
    let t = std::time::Instant::now();
    let mut h = Harness::builder()
        .with_size(egui::vec2(400.0, 900.0))
        .with_max_steps(1)
        .build_ui_state(
            |ui, state: &mut PanelState| {
                let analyses = analyses(&decoded, map);
                ui.add(Panel::new(&palette, state, &analyses, 360.0, timebase));
            },
            state,
        );
    let built = t.elapsed().as_secs_f64() * 1e3;
    let mut reading = vec![];
    while reading.is_empty() || h.query_by_label_contains("Still reading").is_some() {
        reading.push(timed(&mut || h.step()));
    }
    let frames = reading.len() + 2;
    let slowest = reading.iter().copied().fold(0.0, f64::max);
    println!(
        "Reading two stores of a million items: {frames} frames; past the first two ({built:.2} ms together), {:.2} ms a frame (median), {slowest:.2} ms the slowest, {:.0} ms in all",
        median(reading.clone()),
        built + reading.iter().sum::<f64>()
    );
    drop(h);
    // Stores that grow a thousand items a frame, as a live decode's do.
    for text in [false, true] {
        let what = if text { "text" } else { "items" };
        let decoded = vec![bytes_decoded(&values), bytes_decoded(&values)];
        let last = *decoded[0].store.items().keys().next_back().unwrap();
        let mut h = growing(decoded, (0, last), text);
        let mut at = 1000 * (N as Tick + 1);
        let mut grown = vec![];
        for _ in 0..30 {
            for _ in 0..1000 {
                at += 1000;
                push(&mut h.state_mut().decoded[0], at, byte(b'q'), None);
                push(&mut h.state_mut().decoded[1], at, byte(b'q'), None);
            }
            grown.push(timed(&mut || h.step()));
        }
        println!(
            "{what}: a frame after a thousand items appended {:.2} ms (median of 30)",
            median(grown)
        );
    }
}

/// Analyses a test grows between frames, and the panel over them.
struct Grown {
    decoded: Vec<Decoded>,
    panel: PanelState,
}

fn growing(decoded: Vec<Decoded>, selected: (usize, Id), text: bool) -> Harness<'static, Grown> {
    let timebase = open(&fixture()).timebase();
    let palette = escapement_tickwave_egui::Palette::from_visuals(&egui::Visuals::default());
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    let mut panel = PanelState::default();
    panel.selected = Some(selected);
    panel.text = text;
    let mut h = Harness::builder()
        .with_size(egui::vec2(400.0, 900.0))
        .with_max_steps(READ_FRAMES)
        .build_ui_state(
            move |ui, g: &mut Grown| {
                let Grown { decoded, panel } = g;
                let analyses = analyses(decoded, map);
                let right = egui::Layout::right_to_left(egui::Align::Min);
                ui.with_layout(right, |ui| {
                    ui.add(Panel::new(&palette, panel, &analyses, 360.0, timebase));
                });
            },
            Grown { decoded, panel },
        );
    h.run();
    h
}

/// Adds an item of kind 0 at `start` to `d`'s store: its field 0 `value`, its link 0 to `of`
/// upstream.
fn push(d: &mut Decoded, start: Tick, value: Option<Value>, of: Option<Id>) -> Id {
    use escapement_tickwave_decode::{FieldId, KindId, LinkId};
    let read = bytes_decoded(&[]).schema;
    let given = d.store.fill(&d.schema, Some(&read), |out| {
        let mut item = out.item(KindId(0), start);
        if let Some(value) = &value {
            item.set(FieldId(0), value);
        }
        if let Some(o) = of {
            item.link(LinkId(0), Ref::Upstream(o));
        }
        item.close(start + 800);
    });
    given.unwrap();
    Id::new(KindId(0), start)
}

fn byte(b: u8) -> Option<Value> {
    Some(Value::Word {
        value: u64::from(b),
        bits: 8,
    })
}

#[test]
fn the_panel_takes_in_what_a_growing_store_gains() {
    use egui_kittest::kittest::Queryable;
    use escapement_tickwave_decode::{KindDecl, LinkDecl, LinkTo};
    // Text: a carriage return waits for what follows it.
    let decoded = vec![bytes_decoded(&[Some(b'x'), Some(b'\r')])];
    let first = *decoded[0].store.items().keys().next().unwrap();
    let mut h = growing(decoded, (0, first), true);
    h.get_by_label_contains("  x\\r");
    push(&mut h.state_mut().decoded[0], 3000, byte(b'\n'), None);
    h.run();
    h.get_by_label_contains("  x\\n");
    assert!(h.query_by_label_contains("  x\\r").is_none());
    push(&mut h.state_mut().decoded[0], 4000, byte(b'y'), None);
    h.run();
    h.get_by_label_contains("  y");
    // An item before the others takes a full pass.
    push(&mut h.state_mut().decoded[0], 500, byte(b'w'), None);
    h.run();
    h.get_by_label_contains("  wx\\n");
    // The list adds a row for an item appended.
    h.state_mut().panel.text = false;
    h.run();
    let rows = |h: &Harness<'_, Grown>| h.query_all_by_label_contains("  byte").count();
    let before = rows(&h);
    push(&mut h.state_mut().decoded[0], 5000, byte(b'z'), None);
    h.run();
    assert_eq!(rows(&h), before + 1);

    // A line that starts inside a frame of several bytes is joined again from that byte.
    let frame = |b: &[u8]| Value::Bits {
        bytes: b.to_vec().into(),
        bits: 8 * b.len() as u32,
    };
    let ty = escapement_tickwave_decode::FieldType::Bits { max: 64 };
    let decoded = vec![text_decoded("frames", ty, vec![frame(b"ab\ncd")])];
    let first = *decoded[0].store.items().keys().next().unwrap();
    let mut h = growing(decoded, (0, first), true);
    h.get_by_label_contains("  cd");
    push(&mut h.state_mut().decoded[0], 3000, Some(frame(b"e")), None);
    h.run();
    h.get_by_label_contains("  ab\\n");
    h.get_by_label_contains("  cde");
    assert_eq!(h.query_all_by_label_contains("ab\\n").count(), 1);

    // A reader appended downstream, and a next of the selected item's kind.
    let readers = Schema::new(vec![KindDecl::new("reader").with_links(vec![
        LinkDecl::new("of", vec![LinkTo::Upstream(name("byte"))]),
    ])]);
    let store = Store::with_keep(all());
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    let reader = Decoded {
        name: "readers",
        density: Density::of(&readers, store.items(), &map, condition),
        schema: readers,
        store,
        labels: Labels::default(),
        parts: false,
    };
    let decoded = vec![bytes_decoded(&[Some(b'a'), Some(b'b')]), reader];
    let last = *decoded[0].store.items().keys().next_back().unwrap();
    let mut h = growing(decoded, (0, last), false);
    assert!(h.query_by_label_contains("read as ").is_none());
    h.get_by_label("next byte \u{25b8}").click();
    h.run();
    assert_eq!(
        h.state().panel.selected,
        Some((0, last)),
        "none after the last"
    );
    push(&mut h.state_mut().decoded[1], 2500, None, Some(last));
    let next = push(&mut h.state_mut().decoded[0], 3000, byte(b'c'), None);
    h.run();
    h.get_by_label_contains("read as ");
    h.get_by_label("next byte \u{25b8}").click();
    h.run();
    assert_eq!(h.state().panel.selected, Some((0, next)));
}

#[test]
fn a_reader_linked_in_a_later_batch_reads_the_selected_item() {
    use egui_kittest::kittest::Queryable;
    use escapement_tickwave_decode::{KindDecl, KindId, LinkDecl, LinkId, LinkTo};
    let readers = Schema::new(vec![KindDecl::new("reader").with_links(vec![
        LinkDecl::new("of", vec![LinkTo::Upstream(name("byte"))]),
    ])]);
    let store = Store::with_keep(all());
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    let reader = Decoded {
        name: "readers",
        density: Density::of(&readers, store.items(), &map, condition),
        schema: readers,
        store,
        labels: Labels::default(),
        parts: false,
    };
    let mut decoded = vec![bytes_decoded(&[Some(b'a'), Some(b'b')]), reader];
    let last = *decoded[0].store.items().keys().next_back().unwrap();
    let rid = Id::new(KindId(0), 2500);
    let read = decoded[0].schema.clone();
    let give = |d: &mut Decoded, f: &dyn Fn(&mut Out<'_>)| {
        d.store.fill(&d.schema, Some(&read), f).unwrap();
    };
    give(&mut decoded[1], &|out| drop(out.item(KindId(0), 2500)));
    let mut h = growing(decoded, (0, last), false);
    assert!(h.query_by_label_contains("read as ").is_none());
    give(&mut h.state_mut().decoded[1], &|out| {
        let mut reader = out.again(rid);
        reader.link(LinkId(0), Ref::Upstream(last));
        reader.close(3300);
    });
    h.run();
    h.get_by_label_contains("read as ");
}

#[test]
fn the_panel_lets_go_of_what_its_store_drops() {
    use egui_kittest::kittest::Queryable;
    use escapement_tickwave_decode::{FieldId, KindId, Span, Val};
    let mut d = bytes_decoded(&[Some(b'a'), Some(b'b')]);
    d.store.keep = vec![Span {
        start: 0,
        end: 2500,
    }];
    let first = *d.store.items().keys().next().unwrap();
    let mut h = growing(vec![d], (0, first), true);
    h.get_by_label_contains("  ab");
    // Open past the kept span, the store holds it; closed there, it drops it.
    let id = Id::new(KindId(0), 3000);
    let schema = h.state().decoded[0].schema.clone();
    let opened = h.state_mut().decoded[0].store.fill(&schema, None, |out| {
        out.item(KindId(0), 3000)
            .set(FieldId(0), Val::Word(u64::from(b'z')));
    });
    opened.unwrap();
    h.run();
    h.get_by_label_contains("  abz");
    h.state_mut().panel.text = false;
    h.run();
    let rows = |h: &Harness<'_, Grown>| h.query_all_by_label_contains("  byte").count();
    assert_eq!(rows(&h), 3);
    let closed = h.state_mut().decoded[0].store.fill(&schema, None, |out| {
        out.again(id).close(3800);
    });
    closed.unwrap();
    assert!(!h.state().decoded[0].store.items().contains_key(&id));
    h.run();
    assert_eq!(rows(&h), 2);
    h.state_mut().panel.text = true;
    h.run();
    h.get_by_label_contains("  ab");
    assert!(h.query_by_label_contains("abz").is_none());
}

/// The List and the Text say present's lines in place of rows, as the web's say the worker's: while
/// the panel still reads a store, and over a store with no items.
#[test]
fn the_lists_and_texts_lines_in_place_of_rows_are_presents() {
    use egui_kittest::kittest::Queryable;
    use escapement_tickwave_egui::panel::READ_AT_MOST;
    use escapement_tickwave_present::decoding::{list_empty, text_empty};
    let timebase = open(&fixture()).timebase();
    let palette = escapement_tickwave_egui::Palette::from_visuals(&egui::Visuals::default());
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    // Ten slices to read: still reading after the harness's first frames. None: read at once.
    for (values, read) in [(vec![Some(b'a'); 10 * READ_AT_MOST], false), (vec![], true)] {
        let decoded = vec![bytes_decoded(&values)];
        let lines = [
            (false, list_empty(read, 0, false, false)),
            (true, text_empty(read, 0)),
        ];
        for (text, line) in lines {
            let mut state = PanelState::default();
            state.text = text;
            let h = Harness::builder()
                .with_size(egui::vec2(400.0, 900.0))
                .with_max_steps(1)
                .build_ui_state(
                    |ui, state: &mut PanelState| {
                        let analyses = analyses(&decoded, map);
                        ui.add(Panel::new(&palette, state, &analyses, 360.0, timebase));
                    },
                    state,
                );
            let line = line.expect("a line in place of rows");
            assert!(
                h.query_by_label(line).is_some(),
                "text {text}, read {read}: {line}"
            );
        }
    }
}

#[test]
fn a_panel_reads_a_large_store_a_slice_a_frame() {
    use egui_kittest::kittest::Queryable;
    use escapement_tickwave_egui::panel::READ_AT_MOST;
    let n = 10 * READ_AT_MOST;
    let values: Vec<Option<u8>> = (0..n).map(|k| Some(b'a' + (k % 26) as u8)).collect();
    let decoded = vec![bytes_decoded(&values)];
    let ids: Vec<Id> = decoded[0].store.items().keys().copied().collect();
    let last = *ids.last().unwrap();
    let mut state = PanelState::default();
    state.selected = Some((0, last));
    let timebase = open(&fixture()).timebase();
    let palette = escapement_tickwave_egui::Palette::from_visuals(&egui::Visuals::default());
    let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
    // Built, the harness runs three frames: the first, and two more as it waits to settle.
    let mut h = Harness::builder()
        .with_size(egui::vec2(400.0, 900.0))
        .with_max_steps(1)
        .build_ui_state(
            |ui, state: &mut PanelState| {
                let analyses = analyses(&decoded, map);
                ui.add(Panel::new(&palette, state, &analyses, 360.0, timebase));
            },
            state,
        );
    // Said once for its list and once for what the item may lack.
    let reading = |h: &Harness<'_, PanelState>| {
        h.query_all_by_label_contains("Still reading the decode")
            .count()
    };
    assert_eq!(reading(&h), 2);
    // The last item's neighbour is not read yet, so there is none to step to; a click takes two
    // frames.
    h.get_by_label("\u{25c2} previous byte").click();
    h.step();
    h.step();
    assert_eq!(h.state().selected, Some((0, last)));
    // The List shows no rows until its store is read through.
    h.get_by_label("Still reading the decode.");
    assert_eq!(h.query_all_by_label_contains("  byte").count(), 0);
    while reading(&h) > 0 {
        h.step();
    }
    assert_eq!(h.ctx.cumulative_frame_nr(), 10, "a slice a frame");
    assert!(h.query_all_by_label_contains("  byte").count() > 10);
    h.get_by_label("\u{25c2} previous byte").click();
    h.run_steps(3);
    assert_eq!(h.state().selected, Some((0, ids[n - 2])));
}

/// `option` chosen from the panel's dropdown named `name`.
fn choose(h: &mut Harness<'_, PanelState>, name: &str, option: &str) {
    use egui_kittest::kittest::Queryable;
    h.get_by_label(name).click();
    h.run();
    h.get_by_label(option).click();
    h.run();
}

/// Each of `kinds` ticked or unticked in the List's Kinds list, which is put away after.
fn kinds(h: &mut Harness<'_, PanelState>, kinds: &[&str]) {
    use egui_kittest::kittest::Queryable;
    // "Marked, …" while the marked items alone show.
    match h.query_by_label_contains(" kinds") {
        Some(b) => b.click(),
        None => h.get_by_label_contains("Marked, ").click(),
    }
    h.run();
    for kind in kinds {
        let role = egui::accesskit::Role::CheckBox;
        h.get(egui_kittest::kittest::by().role(role).label_contains(kind))
            .click();
        h.run();
    }
    h.key_press(egui::Key::Escape);
    h.run();
}
