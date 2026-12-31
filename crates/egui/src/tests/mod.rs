//! The graph's behaviour, held through egui_kittest: recordings with V and I samples, `under_range`
//! and DIO lanes, as verge's energy captures have when they record DIO pins, a host that keeps a
//! `ViewState`, and readers of what a frame painted.

mod annotate;
#[cfg(feature = "article")]
mod article;
#[cfg(feature = "decode")]
mod channel_sheet;
#[cfg(feature = "decode")]
mod cite;
mod clocks;
mod column;
#[cfg(feature = "decode")]
mod crossings;
mod cursors;
#[cfg(feature = "decode")]
mod decode;
mod ease;
mod fallback;
mod gestures;
mod graph;
mod grips;
mod groups;
mod heads;
mod host;
mod kept;
mod keys;
mod lanes;
#[cfg(feature = "decode")]
mod lays;
mod live;
#[cfg(feature = "decode")]
mod measure;
mod met;
#[cfg(feature = "decode")]
mod names;
mod notes;
mod overview;
mod persist_controls;
#[cfg(feature = "decode")]
mod persist_fed;
mod persist_moved;
mod persistence;
#[cfg(feature = "decode")]
mod pick;
#[cfg(feature = "decode")]
mod pictures;
mod probe;
#[cfg(feature = "decode")]
mod pulses;
#[cfg(feature = "decode")]
mod record;
mod roles;
mod rows;
mod shape;
mod sharing;
mod sheet;
mod small_recording;
#[cfg(feature = "decode")]
mod stops;
mod stretch;
mod strip;
mod tail;
mod taking;
mod tools;
#[cfg(feature = "decode")]
mod two_levels;
mod unanswered;
mod viewer;

use std::collections::BTreeMap;
use std::io;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use egui::epaint::ClippedShape;
use egui::{Color32, FontId, IdSalt, Pos2, Rect, Shape, Vec2};
use egui_kittest::Harness;
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, Exact, IntCoding,
    SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::{Gap, Ratio};
use escapement_tickwave_format::writer::{Bundle, Finish, WriteOptions, Writer};
use escapement_tickwave_view::overlay::Overlay;
use escapement_tickwave_view::{Answer, Bytes};

use crate::graph::{Shown, shown};
use crate::{Extras, Graph, Palette, Strip, TraceState, ViewState, Viewer, ViewerOptions, Wheel};

/// Ticks a second: a microsecond each.
pub const SECOND: i64 = 1_000_000;
pub const MS: i64 = 1_000;

/// Channel indices in a capture: V, I, under_range, DIO0 to DIO3, then P.
pub const I: usize = 1;
pub const UNDER: usize = 2;
pub const DIO3: usize = 6;
pub const LANES: [usize; 4] = [3, 4, 5, 6];

/// A capture as verge's tests make one: `count` pairs at `rate` a second, each pair's current
/// code (nA) from `code`, the pairs in `lost` never arriving, and time held for `hold` ticks
/// before each pair in `held`, as a debugger connecting does.
pub struct Capture {
    pub rate: i64,
    pub count: u64,
    pub code: fn(u64) -> u64,
    pub lost: Vec<Range<u64>>,
    pub held: Vec<u64>,
    pub hold: i64,
    /// DIO3 is high while the current is above 1 mA; the others stay low.
    pub dio: bool,
    /// Gaps in DIO3, as its edges lost.
    pub dio_gaps: Vec<Range<i64>>,
    /// Pairs read under range.
    pub under: fn(u64) -> bool,
    /// (tick, number, label)
    pub markers: Vec<(i64, u64, String)>,
    /// Each item promises every channel to its tick (`WriteOptions::promise_with_items`); verge
    /// writes with it off. Without it items move no promise: a channel's is the later of the
    /// writer's, which `Writer::promise` and a flush move, and its own `promise_channel`. This
    /// capture flushes at each second and calls neither, so its channels are known to the last
    /// flush.
    pub promise_with_items: bool,
}

impl Capture {
    pub fn new(rate: i64, count: u64, code: fn(u64) -> u64) -> Self {
        Self {
            rate,
            count,
            code,
            lost: Vec::new(),
            held: Vec::new(),
            hold: 0,
            dio: false,
            dio_gaps: Vec::new(),
            under: |_| false,
            markers: Vec::new(),
            promise_with_items: true,
        }
    }

    pub fn period(&self) -> i64 {
        SECOND / self.rate
    }

    /// Where pair `i` sits, held time included.
    pub fn tick(&self, i: u64) -> i64 {
        let holds = self.held.iter().filter(|&&at| at <= i).count() as i64;
        i as i64 * self.period() + holds * self.hold
    }

    fn lost_at(&self, i: u64) -> bool {
        self.lost.iter().any(|r| r.contains(&i))
    }

    /// The finished file, its markers bundled.
    pub fn write(&self) -> Vec<u8> {
        let (mut w, mut out) = self.writer();
        self.items(&mut w, 0..self.count);
        out.extend(w.take_output());
        out.extend(self.finish(w));
        out
    }

    pub fn writer(&self) -> (Writer, Vec<u8>) {
        let int = |den| AnalogCoding::Int(IntCoding::new(32, false).with_scale(Exact::new(1, den)));
        let analog = |name: &str, unit: &str, coding| {
            DeclaredChannel::new(
                name.into(),
                DeclaredKind::analog(
                    unit.into(),
                    Ratio::integer(self.period() as u64).unwrap(),
                    coding,
                )
                .with_significant(Some(4)),
            )
            .with_source_name(name.to_lowercase())
        };
        let digital = |name: &str| {
            DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
                .with_source_name(name.to_lowercase())
        };
        let timebase = Ratio::integer(SECOND as u64).unwrap();
        let declaration = Declaration::new(
            timebase,
            vec![
                analog("V", "V", int(1000)),
                analog("I", "A", int(1_000_000_000)),
                digital("under_range"),
                digital("DIO0"),
                digital("DIO1"),
                digital("DIO2"),
                digital("DIO3"),
            ],
            vec![SourceHeader::new(
                SourceFormat::Other("verge-energy".into()),
                timebase,
            )],
        )
        .with_derived(vec![Derived::multiply("P", "W", "I", "V")])
        // The Recorder's rule: round(log2(1024 × ticks a pair)).
        .with_overview_shift((1024.0 * self.period() as f64).log2().round() as u8);
        let mut w = Writer::new(
            declaration,
            WriteOptions::default()
                .with_level(1)
                .with_block_bytes(1 << 16)
                .with_promise_with_items(self.promise_with_items),
        )
        .unwrap();
        let out = w.take_output();
        w.run(0, 0, 0).unwrap();
        w.run(1, 0, 0).unwrap();
        (w, out)
    }

    /// Writes pairs `pairs`, with their runs, edges, gaps and markers, flushing at each second.
    /// DIO3 has no edge inside a gap; the gap ends at the level its pairs left.
    pub fn items(&self, w: &mut Writer, pairs: Range<u64>) {
        let high = |i: u64| self.dio && (self.code)(i) > 1_000_000;
        // The levels the last pair written left.
        let before = (0..pairs.start).rev().find(|&j| !self.lost_at(j));
        let mut level = before.is_some_and(high);
        let mut under = before.is_some_and(self.under);
        let mut flushed = self.tick(pairs.start) / SECOND;
        let start = self.tick(pairs.start);
        // A gap is written once a pair reaches its end: those the pairs before reached are in.
        let reached = pairs
            .start
            .checked_sub(1)
            .map_or(i64::MIN, |j| self.tick(j));
        let mut gaps = self.dio_gaps.iter().filter(|g| g.end > reached).peekable();
        let mut markers = self.markers.iter().filter(|m| m.0 >= start).peekable();
        let last = pairs.end == self.count;
        for i in pairs {
            if self.lost_at(i) {
                continue;
            }
            let tick = self.tick(i);
            while (flushed + 1) * SECOND <= tick {
                flushed += 1;
                w.flush(flushed * SECOND).unwrap();
            }
            while let Some(m) = markers.next_if(|m| m.0 <= tick) {
                marker(w, m);
            }
            while let Some(g) = gaps.next_if(|g| g.end <= tick) {
                let gap = Gap {
                    from: g.start,
                    to: g.end,
                    level,
                };
                w.gap(DIO3, gap).unwrap();
            }
            let lost = (0..i).rev().take_while(|&j| self.lost_at(j)).count() as u64;
            if i > 0 && (lost > 0 || self.held.contains(&i)) {
                w.run(0, tick, lost).unwrap();
                w.run(1, tick, lost).unwrap();
            }
            if high(i) != level {
                level = !level;
                if !self.dio_gaps.iter().any(|g| g.contains(&tick)) {
                    w.edge(DIO3, tick).unwrap();
                }
            }
            if (self.under)(i) != under {
                under = !under;
                w.edge(UNDER, tick).unwrap();
            }
            w.sample(0, 3300u64).unwrap();
            w.sample(1, (self.code)(i)).unwrap();
        }
        if last {
            for m in markers {
                marker(w, m);
            }
        }
    }

    pub fn length(&self) -> i64 {
        self.tick(self.count - 1) + self.period()
    }

    pub fn finish(&self, w: Writer) -> Vec<u8> {
        let length = self.length();
        let finish = Finish::default()
            .with_bundle((!self.markers.is_empty()).then(|| Bundle::generated("capture".into())));
        w.finish(length, &[length; 5], finish).unwrap().tail
    }
}

/// A marker as verge's Recorder writes one.
fn marker(w: &mut Writer, (tick, number, label): &(i64, u64, String)) {
    let serde_json::Value::Object(marker) = serde_json::json!({
        "id": format!("marker/{number}"),
        "kind": "marker",
        "start": tick,
        "label": label,
        "values": {"number": number.to_string()},
    }) else {
        unreachable!("an object")
    };
    w.annotation("verge", marker).unwrap();
}

/// `capture` written finished with a hand-written sidecar of version `version` bundled, whose body
/// after its head is `body`, unchecked, as a writer bundles the files it is handed.
pub fn bundled(capture: &Capture, version: &str, body: &str) -> Vec<u8> {
    let write = |files: Option<BTreeMap<String, String>>| {
        let (mut w, mut out) = capture.writer();
        capture.items(&mut w, 0..capture.count);
        out.extend(w.take_output());
        let length = capture.length();
        let finish = Finish::default().with_bundle(files.map(Bundle::Files));
        out.extend(w.finish(length, &[length; 5], finish).unwrap().tail);
        out
    };
    // The content id is the data's alone: a first pass gives the one the sidecar names.
    let id = Footer::parse_file(&write(None)).unwrap().header.content_id;
    let toml =
        format!("format = \"tickwave-annotations/{version}\"\nrecording_id = \"{id}\"\n\n{body}");
    write(Some(BTreeMap::from([(
        "capture.annotations.toml".to_owned(),
        toml,
    )])))
}

/// The web's fixtures/overlaid.tickwave, which crates/format/examples/overlaid.rs writes: three
/// supply rails, V5, V3 and V1, in volts, sagging while a load draws I in amps; the load's enable,
/// EN; and P, I × V3. A sample every 10 ticks of a microsecond, 4,000 of them.
pub const OVERLAID: &[u8] = include_bytes!("../../../../web/fixtures/overlaid.tickwave");
pub const V5: usize = 0;
pub const V3: usize = 1;
pub const V1: usize = 2;
pub const LOAD: usize = 3;
pub const EN: usize = 4;
pub const POWER: usize = 5;
pub const OVERLAID_LENGTH: i64 = 40_000;
/// When the load is on, in ticks: each rail steps down there and back up.
pub const LOAD_ON: (i64, i64) = (10_000, 25_000);

/// The rails in one row on one scale, and the load's current and power in another, each on its
/// own scale: fixtures/overlaid.annotations.toml's overlays.
pub const RAILS: &str = "[[overlay]]\nlabel = \"Rails\"\nscale = \"shared\"\n\
     traces = [{ channel = \"V5\" }, { channel = \"V3\" }, { channel = \"V1\" }]\n\n\
     [[overlay]]\nscale = \"own\"\n\
     traces = [{ channel = \"I\", series = \"verge\" }, { channel = \"P\" }]\n\n";

/// A hand-written sidecar of `OVERLAID`, version 1.2, whose body after its head is `body`.
pub fn overlaid_sidecar(body: &str) -> String {
    let id = Footer::parse_file(OVERLAID).unwrap().header.content_id;
    format!("format = \"tickwave-annotations/1.2\"\nrecording_id = \"{id}\"\n\n{body}")
}

/// A harness showing `OVERLAID` over `window` with `sidecar` in place of none, its traces
/// `traces` and EN in a lane, fitted without zero, its answer landed.
pub fn overlaid(
    sidecar: Option<&str>,
    traces: &[usize],
    window: Range<i64>,
) -> Harness<'static, Host> {
    overlaid_in(Arc::from(OVERLAID), sidecar, traces, &[EN], window)
}

/// A harness showing the recording `bytes` as `overlaid` shows `OVERLAID`, its lanes `lanes`.
pub fn overlaid_in(
    bytes: Arc<[u8]>,
    sidecar: Option<&str>,
    traces: &[usize],
    lanes: &[usize],
    window: Range<i64>,
) -> Harness<'static, Host> {
    let mut h = harness(ViewState {
        window: crate::Window::At(window),
        ..ViewState::default()
    });
    let open = move || Ok(Arc::new(Arc::clone(&bytes)) as Arc<dyn Bytes>);
    let sidecar = sidecar.map(|s| (s, &[][..]));
    let viewer = Viewer::open_bytes(&h.ctx, open, ViewerOptions::default(), sidecar).unwrap();
    let host = h.state_mut();
    host.viewer = Some(viewer);
    (host.trace, host.flags, host.include_zero) = (None, vec![], false);
    host.lanes = lanes.to_vec();
    host.traces = traces.iter().copied().map(TraceState::new).collect();
    wait(&mut h);
    h
}

/// 20 s at 1,000 pairs a second, with a 30 ms pulse each second: verge's fixture.
pub fn fixture() -> Capture {
    Capture::new(1000, 20_000, |i| {
        if i % 1000 < 30 { 3_000_000 } else { 350_000 }
    })
}

/// 2 ms of every 10, with noise on both levels: verge's `noisy_marker`.
pub fn noisy(i: u64) -> u64 {
    let noise = u64::from((i as u32).wrapping_mul(2_654_435_761) >> 24);
    if i % 10 < 2 {
        2_900_000 + noise * 500
    } else {
        340_000 + noise * 60
    }
}

/// Holds reads while closed, fails them while failing, and slows each by `slow`.
#[derive(Default)]
pub struct Gate {
    /// The reads let through before it closes; None while it is open.
    reads: Mutex<Option<u64>>,
    turn: Condvar,
    fail: AtomicBool,
    replaced: AtomicBool,
    /// Microseconds each read takes at least.
    slow: std::sync::atomic::AtomicU64,
    /// Reads waiting for it to open.
    holding: std::sync::atomic::AtomicU64,
    failed: std::sync::atomic::AtomicU64,
}

impl Gate {
    pub fn close(&self) {
        self.pass(0);
    }

    pub fn open(&self) {
        *self.reads.lock().unwrap() = None;
        self.turn.notify_all();
    }

    /// Lets `n` more reads through, then holds the rest.
    pub fn pass(&self, n: u64) {
        *self.reads.lock().unwrap() = Some(n);
        self.turn.notify_all();
    }

    pub fn fail(&self, fail: bool) {
        self.fail.store(fail, Ordering::Relaxed);
    }

    /// Whether a read that fails says that the file was replaced.
    pub fn replaced(&self, replaced: bool) {
        self.replaced.store(replaced, Ordering::Relaxed);
    }

    /// Each read takes at least `us` microseconds from now on.
    pub fn slow(&self, us: u64) {
        self.slow.store(us, Ordering::Relaxed);
    }

    /// Reads waiting for it to open.
    pub fn holding(&self) -> u64 {
        self.holding.load(Ordering::Relaxed)
    }

    /// Reads it has failed so far.
    pub fn failed(&self) -> u64 {
        self.failed.load(Ordering::Relaxed)
    }

    /// The reads it lets through before it closes; None while it is open.
    pub fn left(&self) -> Option<u64> {
        *self.reads.lock().unwrap()
    }
}

/// Opens the gate when dropped, so a failing test never leaves the query thread waiting on it.
pub struct Opens(pub Arc<Gate>);

impl Drop for Opens {
    fn drop(&mut self) {
        self.0.open();
    }
}

struct Gated {
    bytes: Arc<dyn Bytes>,
    gate: Arc<Gate>,
}

impl Bytes for Gated {
    fn size(&self) -> io::Result<u64> {
        self.bytes.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let mut reads = self.gate.reads.lock().unwrap();
        let held = *reads == Some(0);
        if held {
            self.gate.holding.fetch_add(1, Ordering::Relaxed);
        }
        while *reads == Some(0) {
            reads = self.gate.turn.wait(reads).unwrap();
        }
        if held {
            self.gate.holding.fetch_sub(1, Ordering::Relaxed);
        }
        if let Some(n) = reads.as_mut() {
            *n -= 1;
        }
        drop(reads);
        let slow = self.gate.slow.load(Ordering::Relaxed);
        if slow > 0 {
            std::thread::sleep(Duration::from_micros(slow));
        }
        if self.gate.fail.load(Ordering::Relaxed) {
            self.gate.failed.fetch_add(1, Ordering::Relaxed);
            return Err(match self.gate.replaced.load(Ordering::Relaxed) {
                true => io::Error::new(io::ErrorKind::StaleNetworkFileHandle, "replaced"),
                false => io::Error::other("unreadable"),
            });
        }
        self.bytes.read_at(offset, buf)
    }
}

/// `bytes`, whose reads go through `gate`.
#[cfg(feature = "article")]
fn gating(bytes: Arc<dyn Bytes>, gate: &Arc<Gate>) -> Arc<dyn Bytes> {
    let gate = Arc::clone(gate);
    Arc::new(Gated { bytes, gate })
}

/// A viewer of `file` whose reads go through `gate`, keeping no decoded data when `keep` is
/// false, so every query reads.
pub fn gated(ctx: &egui::Context, file: Vec<u8>, gate: &Arc<Gate>, keep: bool) -> Viewer {
    let bytes: Arc<dyn Bytes> = Arc::new(Arc::<[u8]>::from(file));
    let gate = Arc::clone(gate);
    Viewer::with_opener(
        ctx,
        Box::new(move || {
            Ok(Arc::new(Gated {
                bytes: Arc::clone(&bytes),
                gate: Arc::clone(&gate),
            }) as Arc<dyn Bytes>)
        }),
        if keep { 64 << 20 } else { 0 },
    )
    .unwrap()
}

/// A live viewer of the file at `path`, its reads through `gate`, keeping no decoded data.
pub fn gated_live(
    ctx: &egui::Context,
    path: &std::path::Path,
    snapshot: escapement_tickwave_format::snapshot::Snapshot,
    gate: &Arc<Gate>,
) -> Viewer {
    let path = path.to_owned();
    let gate = Arc::clone(gate);
    Viewer::live_with_opener(
        ctx,
        Box::new(move || {
            Ok(Arc::new(Gated {
                bytes: Arc::new(std::fs::File::open(&path)?),
                gate: Arc::clone(&gate),
            }) as Arc<dyn Bytes>)
        }),
        snapshot,
        0,
    )
    .unwrap()
}

pub fn palette() -> Palette {
    Palette {
        trace: Some(Color32::from_rgb(200, 30, 30)),
        dark: false,
        roles: BTreeMap::new(),
        series: BTreeMap::new(),
        dashes: BTreeMap::new(),
        surface: Color32::from_rgb(250, 250, 250),
        raised: Color32::from_rgb(240, 240, 240),
        hair: Color32::from_rgb(220, 220, 220),
        rule: Color32::from_rgb(130, 130, 130),
        grip: Color32::from_rgb(120, 120, 120),
        ink: Color32::from_rgb(10, 10, 10),
        ink_2: Color32::from_rgb(90, 90, 90),
        attention_fill: Color32::from_rgb(240, 160, 0),
        attention_ink: Color32::from_rgb(160, 80, 0),
        fault_fill: Color32::from_rgb(220, 0, 60),
        fault_ink: Color32::from_rgb(170, 0, 40),
        wash: Color32::from_rgba_unmultiplied(0, 0, 200, 40),
        backdrop: Color32::from_black_alpha(60),
        figures: FontId::monospace(11.0),
        labels: FontId::monospace(11.0),
        title: FontId::proportional(18.0),
        pale: 0.35,
        fill: 0.45,
        shade: 0.2,
        part: 0.18,
        // The width the lanes' geometry in these tests is worked for.
        line_weight: 1.0,
    }
}

const SALT: &str = "test graph";
const STRIP_SALT: &str = "test strip";
/// The strip's height in the tests.
pub const STRIP: f32 = 64.0;

/// What a host keeps for its graph.
pub struct Host {
    pub viewer: Option<Viewer>,
    pub state: ViewState,
    pub palette: Palette,
    /// None for a graph of lanes alone.
    pub trace: Option<usize>,
    pub traces: Vec<TraceState>,
    /// The channels that mark the traces' samples.
    pub flags: Vec<crate::Flag<'static>>,
    pub lanes: Vec<usize>,
    pub include_zero: bool,
    pub extras: Extras,
    pub id: Option<egui::Id>,
    /// Some frame's response said the window or a cursor moved.
    pub changed: bool,
    /// A strip under the graph, and what its response said.
    pub strip: bool,
    pub strip_id: Option<egui::Id>,
    pub strip_changed: bool,
    /// The host's now, given to the graph and the strip.
    pub now: Option<i64>,
    /// Whether a zoom step eases: off but in the tests of the ease.
    pub motion: bool,
    /// Whether an answer holds the window's statistics; on, as a graph's does by default.
    pub window_statistics: bool,
    /// What the graph's response said it drew, through `Graph::shown`.
    pub shown: Option<crate::Shown>,
    /// A span lit from elsewhere, in axis ticks.
    pub lit: Option<std::ops::Range<i64>>,
    /// Paint from decoded output, an analysis's at a time.
    pub decoded: Vec<PaintSet>,
    /// Whether the probe reads; on, as a graph's is by default.
    pub probe: bool,
    pub cursors: Option<crate::Cursors>,
    /// Whether an answer holds the statistics from one to the other (`Graph::cursor_statistics`).
    pub cursor_statistics: bool,
    /// Whether a click on the rows places one (`Graph::cursor_clicks`).
    pub cursor_clicks: bool,
    /// Whether any drag on the rows sets both (`Graph::drag_sets_cursors`).
    pub drag_sets_cursors: bool,
    /// What stands beside their flags, where a test asks for it (`Graph::cursor_tools`).
    pub tools: Option<crate::CursorTools>,
    /// The host's own menu presses the scissors there in the next frame (`Graph::press_scissors`).
    pub scissors: bool,
    /// What was pressed there, in order (`Shown::tool`).
    pub pressed: Vec<crate::CursorTool>,
    /// What the plain wheel does (`Graph::wheel`).
    pub wheel: Wheel,
    /// The wheel's movement the graph left in the input, for a scroll area around it, summed over
    /// the frames since a test last set it.
    pub scroll_left: Vec2,
    /// A key the host presses for the reader in the next frame (`Graph::press`).
    pub press: Option<egui::Key>,
    /// The rows' order, by channel (`Graph::order`), as the column's grips move them.
    pub order: Vec<usize>,
    /// How many of those are kept at the top, where rows can be (`Graph::kept`).
    pub kept: Option<usize>,
    /// The sheet at the names, where a test asks for it (`Graph::name_buttons`).
    #[cfg(feature = "decode")]
    pub sheeted: Option<channel_sheet::Sheeted>,
    /// The form for a digital channel from an analog one, where a test asks for it.
    #[cfg(feature = "decode")]
    pub two_levels: Option<crate::TwoLevels>,
    /// The rows a grip or its keys moved, in order (`Shown::rows_moved`).
    pub rows_moved: Vec<crate::RowsMoved>,
    /// Whether the names have a column of their own (`Graph::names_column`).
    pub column: bool,
    /// What the strip over the axis shows, where a test asks for one (`Graph::overview`).
    pub over: Option<Over>,
    /// Whether the grips are drawn (`Graph::grips`).
    pub grips: bool,
    /// Whether the value scales take their gestures (`Graph::value_gestures`).
    pub value_gestures: bool,
    /// Whether a zoom of a followed window follows on (`Graph::follow_zoomed`).
    pub follow_zoomed: bool,
    /// The graph's height, where the host gives one.
    pub height: Option<f32>,
    /// What `lanes_fill` gives the lanes to share.
    pub lanes_fill: Option<f32>,
    /// The room `reaches` says the graph has, from its top.
    pub reaches: Option<f32>,
    /// What `Graph::least_height` said in the last frame.
    pub least: f32,
    /// When the graph shows its lane of notes, where the test sets it (`Graph::notes`).
    pub notes: Option<crate::Notes>,
    /// What the lane says where it takes nothing (`Graph::empty_notes`).
    pub empty_notes: Option<&'static str>,
    /// The note its reader is writing.
    pub written: Option<crate::WrittenNote>,
    /// Whether every note's bounds are ruled across the rows (`Graph::note_rules`).
    pub note_rules: bool,
    /// Where a menu lies over the graph.
    pub covered: Option<Rect>,
    /// From where to where down the screen the graph shows, as in a scroll area shorter than it.
    pub seen: Option<egui::Rangef>,
    /// The overlays the graph draws, where a test chooses them (`Graph::overlays`).
    pub overlays: Option<Vec<Overlay>>,
    /// A decoded item's span the graph zooms to in the next frame (`Graph::frame`).
    #[cfg_attr(
        not(feature = "decode"),
        expect(dead_code, reason = "a decode view frames")
    )]
    pub frame: Option<std::ops::Range<i64>>,
    /// The shape the rows draw at, where a test shapes them (`Graph::shaping`).
    pub shape: Option<crate::ShapeState>,
    /// Whether the reader has analog channels share a row (`Graph::shares`).
    pub shares: bool,
    /// What each frame said was asked of that, in order.
    pub shared: Vec<crate::Share>,
    /// The names the rows show channels under (`Graph::names`).
    pub names: Vec<(usize, &'static str)>,
    /// What is taken of a recording that isn't saved, where a test asks for it (`Graph::taking`).
    pub taking: Option<Taken>,
    /// What each frame's grips, bars and keys changed of the shape, in order.
    pub shape_changes: Vec<crate::ShapeChange>,
    /// The persistence view drawn in place of the rows, by its table's id (`Graph::persistence`).
    pub persistence: Option<&'static str>,
    /// Where the graph drew in the last frame.
    pub rect: egui::Rect,
    /// Where what the page has next then stands, from the top.
    pub next: f32,
}

/// What a test host's `Graph::taking` is given.
#[derive(Default)]
pub struct Taken {
    pub channels: Vec<usize>,
    pub says: Vec<crate::RowSays>,
    pub fields: f32,
    pub cut: Option<usize>,
    /// Asked for in the next frame alone.
    pub hold: Option<usize>,
    pub band: f32,
    pub pressed: bool,
}

/// What a test host's `Graph::overview` is given.
#[derive(Default)]
pub struct Over {
    pub leads: [bool; 2],
    pub errors: Vec<i64>,
    pub searched: Option<i64>,
    pub quiet: Option<Duration>,
    pub keeps: f32,
}

/// An analysis's decoded paint: its stretches, the channels it paints, the decoder's roles, and
/// whether it comes from a provisional window.
pub type PaintSet = (
    Vec<crate::Driven>,
    Vec<String>,
    Vec<escapement_tickwave_view::format::annotations::Role>,
    bool,
);

pub fn harness(state: ViewState) -> Harness<'static, Host> {
    harness_at(state, 1.0)
}

/// A harness at `pixels_per_point` device pixels a point.
pub fn harness_at(state: ViewState, pixels_per_point: f32) -> Harness<'static, Host> {
    harness_sized(state, egui::vec2(1080.0, 700.0), pixels_per_point, false)
}

/// A harness `size` points, at `pixels_per_point` device pixels a point, rendering through wgpu
/// where `wgpu`.
pub fn harness_sized(
    state: ViewState,
    size: Vec2,
    pixels_per_point: f32,
    wgpu: bool,
) -> Harness<'static, Host> {
    let host = Host {
        viewer: None,
        state,
        palette: palette(),
        trace: Some(I),
        traces: Vec::new(),
        flags: vec![crate::Flag {
            trace: I,
            channel: UNDER,
            word: None,
        }],
        lanes: LANES.to_vec(),
        include_zero: true,
        extras: Extras::default(),
        id: None,
        changed: false,
        strip: false,
        strip_id: None,
        strip_changed: false,
        now: None,
        motion: false,
        window_statistics: true,
        shown: None,
        decoded: Default::default(),
        lit: None,
        probe: true,
        cursors: None,
        cursor_statistics: false,
        cursor_clicks: true,
        drag_sets_cursors: false,
        tools: None,
        scissors: false,
        pressed: Vec::new(),
        wheel: Wheel::Zooms,
        scroll_left: Vec2::ZERO,
        press: None,
        order: Vec::new(),
        kept: None,
        #[cfg(feature = "decode")]
        sheeted: None,
        #[cfg(feature = "decode")]
        two_levels: None,
        rows_moved: Vec::new(),
        column: false,
        over: None,
        grips: true,
        value_gestures: true,
        follow_zoomed: true,
        height: None,
        lanes_fill: None,
        reaches: None,
        least: 0.0,
        notes: None,
        empty_notes: None,
        written: None,
        note_rules: false,
        covered: None,
        seen: None,
        overlays: None,
        frame: None,
        shape: None,
        shares: false,
        shared: Vec::new(),
        names: Vec::new(),
        taking: None,
        shape_changes: Vec::new(),
        persistence: None,
        rect: egui::Rect::NOTHING,
        next: 0.0,
    };
    let builder = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(pixels_per_point)
        // A frame's time, so two clicks a few frames apart make a double click.
        .with_step_dt(1.0 / 60.0);
    let builder = if wgpu { builder.wgpu() } else { builder };
    builder.build_ui_state(
        |ui, host: &mut Host| {
            #[cfg(feature = "decode")]
            let sheeted = channel_sheet::before(ui, host);
            let Some(viewer) = &host.viewer else { return };
            host.id = Some(ui.make_persistent_id(IdSalt::new(SALT)));
            let decoded: Vec<crate::DecodedPaint<'_>> = (host.decoded.iter())
                .map(
                    |(paints, channels, roles, provisional)| crate::DecodedPaint {
                        paints,
                        channels,
                        roles,
                        provisional: *provisional,
                        counted: false,
                    },
                )
                .collect();
            let graph = match host.trace {
                _ if !host.traces.is_empty() => {
                    Graph::traces(viewer, &mut host.state, &host.palette, &mut host.traces)
                }
                Some(t) => Graph::new(viewer, &mut host.state, &host.palette, t),
                None => Graph::lanes_only(viewer, &mut host.state, &host.palette),
            };
            let mut graph = graph
                .flags(&host.flags)
                .lanes(&host.lanes)
                .include_zero(host.include_zero)
                .extras(host.extras)
                .now(host.now)
                .motion(host.motion)
                .window_statistics(host.window_statistics)
                .decoded_paint(&decoded)
                .lit(host.lit.clone())
                .probe(host.probe)
                .order(&host.order)
                .id_salt(SALT);
            // Only where a test asks for it, so every other test draws the graph a host gets.
            graph = graph.press(host.press.take());
            if host.column {
                graph = graph.names_column(true);
            }
            if let Some(kept) = host.kept {
                graph = graph.kept(kept);
            }
            if host.shares {
                graph = graph.shares(true);
            }
            #[cfg(feature = "decode")]
            if let Some(open) = sheeted {
                graph = graph.name_buttons(open);
            }
            if let Some(over) = &host.over {
                graph = graph.overview(crate::Overview {
                    leads: over.leads,
                    errors: &over.errors,
                    searched: over.searched,
                    quiet: over.quiet,
                    listed: &[],
                    keeps: over.keeps,
                });
            }
            graph = graph.wheel(host.wheel);
            if let Some(cursors) = &mut host.cursors {
                graph = graph.cursors(cursors);
            }
            if !host.cursor_clicks {
                graph = graph.cursor_clicks(false);
            }
            if host.drag_sets_cursors {
                graph = graph.drag_sets_cursors(true);
            }
            if host.cursor_statistics {
                graph = graph.cursor_statistics(true);
            }
            if let Some(tools) = host.tools {
                let pressed = std::mem::take(&mut host.scissors);
                graph = graph.cursor_tools(tools).press_scissors(pressed);
            }
            if host.strip {
                graph = graph.height(ui.available_height() - STRIP - 8.0);
            }
            if !host.grips {
                graph = graph.grips(false);
            }
            if !host.follow_zoomed {
                graph = graph.follow_zoomed(false);
            }
            if !host.value_gestures {
                graph = graph.value_gestures(false);
            }
            if let Some(height) = host.lanes_fill {
                graph = graph.lanes_fill(height);
            }
            if let Some(height) = host.reaches {
                graph = graph.reaches(height);
            }
            if let Some(height) = host.height {
                graph = graph.height(height);
            }
            if let Some(notes) = host.notes {
                graph = graph.notes(notes);
            }
            if let Some(words) = host.empty_notes {
                graph = graph.empty_notes(words);
            }
            if host.written.is_some() {
                graph = graph.writing(host.written.as_ref());
            }
            if host.note_rules {
                graph = graph.note_rules(true);
            }
            if let Some(overlays) = &host.overlays {
                graph = graph.overlays(Some(overlays));
            }
            if let Some(shape) = &mut host.shape {
                graph = graph.shaping(shape);
            }
            if !host.names.is_empty() {
                graph = graph.names(&host.names);
            }
            if let Some(taken) = &mut host.taking {
                graph = graph.taking(crate::Taking {
                    channels: &taken.channels,
                    says: &taken.says,
                    fields: taken.fields,
                    cut: taken.cut,
                    hold: taken.hold.take(),
                    band: taken.band,
                    pressed: taken.pressed,
                });
            }
            #[cfg(feature = "decode")]
            if let Some(form) = &mut host.two_levels {
                graph = graph.two_levels(form);
            }
            #[cfg(feature = "decode")]
            if let Some(item) = host.frame.take() {
                graph = graph.frame(item);
            }
            if let Some(table) = host.persistence {
                graph = graph.persistence(Some(table));
            }
            host.least = graph.least_height(ui.ctx());
            let whole = ui.clip_rect();
            if let Some(seen) = host.seen {
                ui.set_clip_rect(Rect::from_x_y_ranges(whole.x_range(), seen));
            }
            let response = ui.add(graph);
            ui.set_clip_rect(whole);
            host.rect = response.rect;
            host.next = ui.cursor().top();
            host.scroll_left += ui.input(|i| i.smooth_scroll_delta);
            host.changed |= response.changed();
            host.shown = Graph::shown(&response);
            (host.pressed).extend(host.shown.as_ref().and_then(|s| s.tool));
            if let Some(m) = host.shown.as_ref().and_then(|s| s.rows_moved.clone()) {
                host.order.retain(|c| !m.channels.contains(c));
                let at = m
                    .before
                    .and_then(|b| host.order.iter().position(|&c| c == b));
                let at = at.unwrap_or(host.order.len());
                host.order.splice(at..at, m.channels.clone());
                host.rows_moved.push(m);
            }
            if let Some(over) = host.covered {
                egui::Area::new(egui::Id::unique("over the graph"))
                    .fixed_pos(over.min)
                    .show(ui.ctx(), |ui| ui.allocate_space(over.size()));
            }
            host.shared
                .extend(host.shown.as_ref().and_then(|s| s.share));
            host.shape_changes
                .extend(host.shown.as_ref().and_then(|s| s.shape_change));
            if host.strip {
                host.strip_id = Some(ui.make_persistent_id(IdSalt::new(STRIP_SALT)));
                let response = ui.add(
                    Strip::new(viewer, &mut host.state, &host.palette)
                        .include_zero(host.include_zero)
                        .now(host.now)
                        .height(STRIP)
                        .id_salt(STRIP_SALT),
                );
                host.strip_changed |= response.changed();
            }
            #[cfg(feature = "decode")]
            channel_sheet::after(host);
        },
        host,
    )
}

/// A harness showing `file` through a gate, with `state`.
pub fn showing(file: Vec<u8>, state: ViewState, keep: bool) -> (Harness<'static, Host>, Arc<Gate>) {
    let gate = Arc::new(Gate::default());
    let mut h = harness(state);
    h.state_mut().viewer = Some(gated(&h.ctx, file, &gate, keep));
    (h, gate)
}

/// From one cursor to the other, as they are drawn.
pub fn stretch(h: &Harness<'_, Host>) -> Option<Range<i64>> {
    crate::cursors::apart(h.state().cursors.as_ref()?.ticks())
}

/// Puts the cursors on the ends of `span`.
pub fn set_stretch(h: &mut Harness<'_, Host>, span: Range<i64>) {
    let cursors = h.state_mut().cursors.get_or_insert_default();
    cursors.place_a_at(span.start);
    cursors.place_b_at(span.end);
}

pub fn viewer<'a>(h: &'a Harness<'_, Host>) -> &'a Viewer {
    h.state().viewer.as_ref().expect("a viewer")
}

/// What the graph drew last.
pub fn drawn(h: &Harness<'_, Host>) -> Shown {
    shown(&h.ctx, h.state().id.expect("a graph")).expect("a frame drawn")
}

/// Steps, ten seconds at most, until an answer has landed.
pub fn wait(h: &mut Harness<'_, Host>) -> Arc<Answer> {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        h.step();
        if let Some(a) = viewer(h).answer() {
            h.step();
            return a;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("no answer");
}

/// Whether `a` answers a window a second wide that follows a recording being written to `end`:
/// its columns whole ticks, and its window ending at the first of their ends at or after `end`.
pub fn follows_to(a: &Answer, end: i64) -> bool {
    let (x0, per) = (a.grid.x0, a.grid.per);
    let ends = a.window.end as f64 - x0;
    per.fract() == 0.0
        && x0.fract() == 0.0
        && ends % per == 0.0
        && a.window.end - a.window.start == SECOND
        && (end..end + per as i64).contains(&a.window.end)
}

/// Steps, ten seconds at most, until the answer held follows the recording to `end`, as
/// `follows_to` has it, then draws it.
pub fn followed(h: &mut Harness<'_, Host>, end: i64) -> Arc<Answer> {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        h.step();
        if let Some(a) = viewer(h).answer()
            && follows_to(&a, end)
        {
            h.step();
            return a;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!(
        "no answer following to {end}: {:?}",
        viewer(h).answer().map(|a| (a.window.clone(), a.grid))
    );
}

/// A notch of the wheel out with Ctrl or Cmd held, the pointer on the plot's middle, and the frames
/// it takes to settle.
pub fn notch_out(h: &mut Harness<'_, Host>) {
    h.event(egui::Event::PointerMoved(plot(h).center()));
    h.step();
    h.event_modifiers(
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -40.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::COMMAND,
        },
        egui::Modifiers::COMMAND,
    );
    for _ in 0..30 {
        h.step();
    }
}

/// The wheel turned by `delta` points with `modifiers` held, the pointer at `at`, and the frames
/// egui takes to hand all of it over.
pub fn wheel<S>(h: &mut Harness<'_, S>, at: Pos2, delta: Vec2, modifiers: egui::Modifiers) {
    h.event(egui::Event::PointerMoved(at));
    h.step();
    h.event_modifiers(
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers,
        },
        modifiers,
    );
    for _ in 0..30 {
        h.step();
    }
}

/// Waits until `done`, 30 seconds at most; past that, fails saying what it waited for.
fn until(what: &str, done: impl Fn() -> bool) {
    let t = Instant::now();
    while !done() {
        assert!(t.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Whether every analysis of `d` has finished its pass.
#[cfg(feature = "decode")]
fn finished(d: &crate::decode::Decode) -> bool {
    use crate::decode::Progress;
    matches!(d.progress(), Progress::Running(r) if r.iter().all(|x| x.finished.is_some()))
}

/// Steps, ten seconds at most, until `done`.
pub fn stepped(h: &mut Harness<'_, Host>, what: &str, done: impl Fn(&Harness<'_, Host>) -> bool) {
    let t = Instant::now();
    while !done(h) {
        assert!(t.elapsed() < Duration::from_secs(10), "{what}");
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Steps, ten seconds at most, until the answer held is for `window`, then draws it.
pub fn answered(h: &mut Harness<'_, Host>, window: Range<i64>) -> Arc<Answer> {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        h.step();
        if let Some(a) = viewer(h).answer()
            && a.window == window
        {
            h.step();
            return a;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("no answer for {window:?}");
}

pub fn button<S>(h: &mut Harness<'_, S>, pos: Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    });
    h.step();
}

/// A right click at `at`: the frame of its release is the last drawn.
pub fn right_click<S>(h: &mut Harness<'_, S>, at: Pos2) {
    pressed(h, at, egui::PointerButton::Secondary);
}

#[cfg(feature = "decode")]
pub fn click<S>(h: &mut Harness<'_, S>, at: Pos2) {
    pressed(h, at, egui::PointerButton::Primary);
}

fn pressed<S>(h: &mut Harness<'_, S>, at: Pos2, button: egui::PointerButton) {
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: Default::default(),
        });
        h.step();
    }
}

/// Drags from `from` by `by` in `steps` frames, letting queries run between them, calling
/// `during` before the button is released.
pub fn drag_with<'a, S>(
    h: &mut Harness<'a, S>,
    from: Pos2,
    by: Vec2,
    steps: u32,
    during: impl FnOnce(&mut Harness<'a, S>),
) {
    h.event(egui::Event::PointerMoved(from));
    h.step();
    button(h, from, true);
    for step in 1..=steps {
        h.event(egui::Event::PointerMoved(
            from + by * step as f32 / steps as f32,
        ));
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    during(h);
    button(h, from + by, false);
}

pub fn drag<S>(h: &mut Harness<'_, S>, from: Pos2, by: Vec2, steps: u32) {
    drag_with(h, from, by, steps, |_| {});
}

/// The traces and the band over them (`Layout::traced`).
pub fn plot(h: &Harness<'_, Host>) -> Rect {
    drawn(h).layout.traced()
}

/// Every shape the last frame painted, with its clip.
pub fn shapes(h: &Harness<'_, Host>) -> Vec<ClippedShape> {
    h.output().shapes.clone()
}

/// The x spans of the triangles all of whose corners are `colour`, in the meshes clipped to
/// `clip`.
pub fn spans_of(h: &Harness<'_, Host>, clip: Rect, colour: Color32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for s in shapes(h) {
        let Shape::Mesh(mesh) = &s.shape else {
            continue;
        };
        if s.clip_rect != clip {
            continue;
        }
        for t in mesh.indices.as_chunks::<3>().0 {
            let v = t.map(|i| mesh.vertices[i as usize]);
            if v.iter().all(|v| v.color == colour) {
                let xs = v.map(|v| v.pos.x);
                out.push((
                    xs.iter().copied().fold(f32::INFINITY, f32::min),
                    xs.iter().copied().fold(f32::NEG_INFINITY, f32::max),
                ));
            }
        }
    }
    out
}

/// Whether a triangle with a corner coloured `colour`, in the meshes clipped to `clip`, reaches
/// into the open interval (a, b) of x: a line drawn across it has no corner inside it.
pub fn crossed(h: &Harness<'_, Host>, clip: Rect, colour: Color32, a: f32, b: f32) -> bool {
    shapes(h).iter().any(|s| match &s.shape {
        Shape::Mesh(mesh) if s.clip_rect == clip => {
            mesh.indices.as_chunks::<3>().0.iter().any(|t| {
                let v = t.map(|i| mesh.vertices[i as usize]);
                let lo = v.iter().map(|v| v.pos.x).fold(f32::INFINITY, f32::min);
                let hi = v.iter().map(|v| v.pos.x).fold(f32::NEG_INFINITY, f32::max);
                v.iter().any(|v| v.color == colour) && lo < b && hi > a
            })
        }
        _ => false,
    })
}

/// The points of every vertex coloured `colour` in the meshes clipped to `clip`.
pub fn vertices_of(h: &Harness<'_, Host>, clip: Rect, colour: Color32) -> Vec<Pos2> {
    shapes(h)
        .iter()
        .filter(|s| s.clip_rect == clip)
        .filter_map(|s| match &s.shape {
            Shape::Mesh(mesh) => Some(mesh.vertices.clone()),
            _ => None,
        })
        .flatten()
        .filter(|v| v.color == colour)
        .map(|v| v.pos)
        .collect()
}

/// The filled rectangles of `colour` clipped to `clip`.
pub fn rects_of(h: &Harness<'_, Host>, clip: Rect, colour: Color32) -> Vec<Rect> {
    shapes(h)
        .iter()
        .filter(|s| s.clip_rect == clip)
        .filter_map(|s| match &s.shape {
            Shape::Rect(r) if r.fill == colour => Some(r.rect),
            _ => None,
        })
        .collect()
}

/// `shapes`, those that one of them holds each on its own under its clip.
pub fn flat(shapes: &[ClippedShape]) -> Vec<ClippedShape> {
    let mut out = vec![];
    for s in shapes {
        match &s.shape {
            Shape::Vec(held) => {
                let held: Vec<_> = (held.iter().cloned())
                    .map(|shape| ClippedShape { shape, ..*s })
                    .collect();
                out.extend(flat(&held));
            }
            _ => out.push(s.clone()),
        }
    }
    out
}

/// The words of every text in `shapes`.
#[cfg(feature = "decode")]
pub fn texts_of(shapes: &[ClippedShape]) -> Vec<String> {
    (flat(shapes).iter())
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

/// Every text painted, and where.
pub fn texts(h: &Harness<'_, Host>) -> Vec<(String, Rect)> {
    shapes(h)
        .iter()
        .filter_map(|s| match &s.shape {
            // A galley laid out from its right end stands left of its `pos`.
            Shape::Text(t) => Some((
                t.galley.text().to_owned(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            _ => None,
        })
        .collect()
}

/// What a test host calls its control for a new row.
#[cfg(feature = "decode")]
pub const ADD: &str = "+ Row";

/// A test host's control `ADD`, over the screen's corner at the end of the axis, where it moves
/// nothing.
#[cfg(feature = "decode")]
pub fn host_add(ui: &mut egui::Ui, state: &mut crate::DecodeState) {
    egui::Area::new(egui::Id::unique("test host add"))
        .anchor(egui::Align2::LEFT_TOP, [0.0; 2])
        .show(ui.ctx(), |ui| {
            let row = ui.button(ADD);
            if row.clicked() {
                state.add_row(&row);
            }
        });
}

/// The one that switches whose settings the decoders have, over the end of the foot.
#[cfg(feature = "decode")]
pub fn host_switch(ui: &mut egui::Ui, decode: &crate::Decode, state: &mut crate::DecodeState) {
    egui::Area::new(egui::Id::unique("test host switch"))
        .anchor(egui::Align2::RIGHT_BOTTOM, [0.0; 2])
        .show(ui.ctx(), |ui| {
            let Some(settings) = decode.settings() else {
                return;
            };
            let switch = egui::Button::new(settings.switch).wrap_mode(egui::TextWrapMode::Extend);
            if ui.add_enabled(settings.can_switch, switch).clicked() {
                decode.switch_settings(state);
            }
        });
}

/// Whether the decoders' sheet shows a form: what takes its decoder off, or puts it on.
#[cfg(feature = "decode")]
pub fn form_open<S>(h: &Harness<'_, S>) -> bool {
    use egui_kittest::kittest::Queryable;
    ["Take it off", "Put it on"]
        .iter()
        .any(|words| h.query_by_label(words).is_some())
}

/// The sheet of this title, where it is open.
#[cfg(feature = "decode")]
pub fn sheet_titled<'a, S>(
    h: &'a Harness<'_, S>,
    title: &'a str,
) -> Option<egui_kittest::Node<'a>> {
    use egui_kittest::kittest::Queryable;
    h.query_by_role_and_label(egui::accesskit::Role::Dialog, title)
}

/// Whether the decoders' sheet shows what can have a row.
#[cfg(feature = "decode")]
pub fn list_open<S>(h: &Harness<'_, S>) -> bool {
    sheet_titled(h, "Add a row").is_some()
}

/// The frames a click on what opens a sheet takes to show it: the one that takes the click, the
/// sheet's first, which only sizes it, and the one that shows it.
#[cfg(feature = "decode")]
pub const SHEET_STEPS: usize = 3;

/// The name of the decoder `label` in the names column. Its entry in the foot, which looks pressed or
/// not, can have the same name.
#[cfg(feature = "decode")]
pub fn in_the_column<'a, S>(h: &'a Harness<'_, S>, label: &'a str) -> egui_kittest::Node<'a> {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{Queryable, by};
    let button = by().label(label).role(Role::Button);
    h.get(button.predicate(|n| n.toggled().is_none()))
}

/// The form of the analysis `label` names, opened from its name in the column.
#[cfg(feature = "decode")]
pub fn open_form<S>(h: &mut Harness<'_, S>, label: &str) {
    in_the_column(h, label).click();
    h.run_steps(SHEET_STEPS);
}

/// The sheet that is open shut, with nothing typed that isn't made.
#[cfg(feature = "decode")]
pub fn shut_sheet<S>(h: &mut Harness<'_, S>) {
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
}

/// The decoder `label` taken off, from its form.
#[cfg(feature = "decode")]
pub fn remove_decoder<S>(h: &mut Harness<'_, S>, label: &str) {
    use egui_kittest::kittest::Queryable;
    open_form(h, label);
    h.get_by_label("Take it off").click();
    h.run_steps(SHEET_STEPS);
}

/// The test host's control `item` pressed.
#[cfg(feature = "decode")]
pub fn from_host<S>(h: &mut Harness<'_, S>, item: &str) {
    use egui_kittest::kittest::Queryable;
    h.get_by_label(item).click();
    h.run_steps(SHEET_STEPS);
}

/// The setting `name` names in the form that is open, `text` typed in it and Enter not pressed yet.
#[cfg(feature = "decode")]
pub fn type_setting<S>(h: &mut Harness<'_, S>, name: &str, text: &str) {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{Queryable, by};
    let field = || by().label(name).role(Role::TextInput);
    h.get(field()).focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get(field()).type_text(text);
    h.run_steps(1);
}

/// The setting `name` of the analysis `label` typed as given in its form, taken with Enter, and the
/// sheet shut.
#[cfg(feature = "decode")]
pub fn set_in_form<S>(h: &mut Harness<'_, S>, label: &str, (name, text): (&str, &str)) {
    if !form_open(h) {
        open_form(h, label);
    }
    type_setting(h, name, text);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    shut_sheet(h);
}

/// The choice `words` names taken from the list of what can have a row, opened from the test host's
/// control: the last of its name, as a track's may be too.
#[cfg(feature = "decode")]
pub fn take_from_list<S>(h: &mut Harness<'_, S>, words: &str) {
    use egui_kittest::kittest::{NodeT, Queryable};
    from_host(h, ADD);
    // The channels named for a decoder go after its name; a preset's own has commas too.
    let named = |label: String| match label.strip_prefix(words) {
        Some(on) => on.is_empty() || on.strip_prefix(", ").is_some_and(|on| !on.contains(", ")),
        None => false,
    };
    let choice = |h: &Harness<'_, S>, act: fn(&egui_kittest::Node<'_>)| {
        let choice = (h.get_all_by_role(egui::accesskit::Role::Button))
            .rfind(|n| n.accesskit_node().label().is_some_and(named));
        act(&choice.unwrap_or_else(|| panic!("the list's {words}")));
    };
    choice(h, |c| c.scroll_to_me());
    h.run_steps(8);
    choice(h, |c| c.click());
    h.run_steps(2);
}

/// The choice `words` names taken from that list and put on, and the rows slid to where the decoder
/// puts them.
#[cfg(feature = "decode")]
pub fn add_from_list<S>(h: &mut Harness<'_, S>, words: &str) {
    use egui_kittest::kittest::Queryable;
    take_from_list(h, words);
    h.get_by_label("Put it on").click();
    h.run_steps(4);
}

/// What each analysis `labels` names takes from the decode record, in plain words, as its form says it
/// under More: each opened in turn, and shut again.
#[cfg(feature = "decode")]
pub fn record_lines<S>(h: &mut Harness<'_, S>, labels: &[&str]) -> Vec<String> {
    use egui_kittest::kittest::{NodeT, Queryable};
    let mut out = vec![];
    for label in labels {
        open_form(h, label);
        more(h);
        // A text's words are its node's value.
        let said = (h.query_all_by_label_contains("From "))
            .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Label)
            .filter_map(|n| n.accesskit_node().value())
            .collect::<Vec<_>>();
        out.push(said.join(" | "));
        shut_sheet(h);
    }
    out
}

/// What the form that is open has under More, in sight: a form keeps how the reader left it.
#[cfg(feature = "decode")]
pub fn more<S>(h: &mut Harness<'_, S>) {
    use egui_kittest::kittest::Queryable;
    if h.query_by_label_contains(" decoder, version ").is_none() {
        h.get_by_label("More").click();
        // It opens in a movement.
        h.run_steps(20);
    }
}
