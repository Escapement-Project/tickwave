//! A recording that holds a decode record, decoded from it: the record read head first and a
//! frame as a window needs it, the overview drawn zoomed out and the summaries at once, windows
//! derived from its checkpoints, no forward pass over a chain it gives whole, and each chain it
//! doesn't give, stale, broken or missing, decoded as without it.

use super::{finished, palette, until};
use crate::decode::{Decode, DecodeOptions, DecodeState, Phase, Progress, Record, Running};
use crate::shelf::ShelfState;
use crate::{Graph, ViewState, Viewer, Window};
use egui_kittest::Harness;
use egui_kittest::kittest::{Queryable, by};
use escapement_tickwave_decode::recipe::{self, Recipe, Registry};
use escapement_tickwave_decode::record::{self, Options};
use escapement_tickwave_decode::{AnalysisId, Host, HostOptions, Id, Item, Span, Tick};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_format::auxiliary;
use escapement_tickwave_format::decode::{DecodeError, Footer};
use escapement_tickwave_format::decode_record as rec;
use escapement_tickwave_format::record::PAYLOAD_AT;
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::{Bytes, Cache, Recording};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(super) fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/fixtures")
        .join(name);
    std::fs::read(path).unwrap()
}

/// SWD and ADIv5 on it, one chain.
const SWD: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

/// `SWD` and the memory accesses over it.
const MEM: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
inputs = { accesses = { analysis = "adi" } }
"#;

/// SWD and its sessions, whose sessions and groups are summary kinds.
const SESSIONS: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

/// Two chains on the same channels: SWD with ADIv5, and SWD alone, its turnaround `turnaround`.
fn two(turnaround: u8) -> String {
    format!(
        r#"{SWD}
[[decode]]
id = "again"
decoder = "swd"
version = 1
label = "SWD again"
inputs = {{ SWCLK = "SWCLK", SWDIO = "SWDIO" }}
settings = {{ turnaround = {turnaround} }}
"#
    )
}

/// JTAG on the fixture's TCK, TMS and TDI: it recorded no TDO.
pub(super) const JTAG: &str = r#"
[[decode]]
id = "jtag"
decoder = "jtag"
version = 1
label = "JTAG"
inputs = { TCK = "TCK", TMS = "TMS", TDI = "TDI" }
"#;

/// The work between the fixtures' checkpoints: eight on the SWD fixture, at 204.7, 377.5, 380.0,
/// 381.9, 385.6, 387.0, 388.8 and 500.6 ms, its transfers from 377.1 to 389.7 ms; 22 on the
/// JTAG fixture, the first at 136.4 ms, its items from the start to 488.3 ms.
pub(super) const SPACING: u64 = 1 << 12;

pub(super) fn spaced(spacing: u64) -> Options {
    let mut o = Options::default();
    o.spacing = spacing;
    o
}

/// `file` with the decode record of `recipe` written in, checkpoints every `spacing` units of
/// work, as `tickwave decode --record` writes it.
pub(super) fn decoded(file: &[u8], recipe: &str, spacing: u64) -> Vec<u8> {
    decoded_by(file, recipe, spacing, &registry())
}

/// `decoded`, through `registry`.
pub(super) fn decoded_by(file: &[u8], recipe: &str, spacing: u64, registry: &Registry) -> Vec<u8> {
    let rec = open(file.to_vec());
    let recipe = Recipe::parse(recipe).unwrap();
    let written = record::write_with(&rec, &recipe, registry, spaced(spacing)).unwrap();
    let footer = Footer::parse(file, file.len() as u64).unwrap();
    let (at, len) = (footer.trailer.footer_offset, footer.trailer.footer_len);
    let footer_record = &file[at as usize..(at + u64::from(len)) as usize];
    let fetch = |at: u64, len: u32| -> Result<Vec<u8>, DecodeError> {
        Ok(file[at as usize..at as usize + len as usize].to_vec())
    };
    let placed =
        auxiliary::place_decode_record(footer_record, &footer, Some(&written.record), fetch)
            .unwrap();
    let mut out = file[..placed.keep as usize].to_vec();
    out.extend_from_slice(&placed.tail);
    out
}

pub(super) fn open(file: Vec<u8>) -> Arc<Recording> {
    Arc::new(Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap())
}

/// Where `file`'s decode record lies, and its head opened.
pub(super) fn placed(file: &[u8]) -> (rec::Place, rec::Opened) {
    let rec = open(file.to_vec());
    let place = rec.decode_place().unwrap().unwrap();
    let head = rec.stored(place.offset, place.head as usize).unwrap();
    let expect = rec::Expect::new(*rec.content_id().unwrap().as_bytes(), rec.length());
    (place, rec::Opened::open(&head, place, &expect).unwrap())
}

/// A file's bytes, each read logged: its offset and length.
struct Logged {
    bytes: Vec<u8>,
    reads: Mutex<Vec<(u64, usize)>>,
}

impl Bytes for Logged {
    fn size(&self) -> std::io::Result<u64> {
        Ok(self.bytes.len() as u64)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.reads.lock().unwrap().push((offset, buf.len()));
        self.bytes.read_at(offset, buf)
    }
}

pub(super) type Opening = Box<dyn Fn() -> Result<Arc<Recording>, crate::BindFailure> + Send + Sync>;

/// Opens `bytes`, as a host's open function does.
fn opening(bytes: Arc<dyn Bytes>) -> Opening {
    opening_with(bytes, None)
}

/// Opens `bytes` with the hand-written file `sidecar` where given, its annotations in place of
/// the file's own.
pub(super) fn opening_with(bytes: Arc<dyn Bytes>, sidecar: Option<String>) -> Opening {
    Box::new(move || {
        let rec = Recording::open(Arc::clone(&bytes), Cache::new(64 << 20))?;
        Ok(Arc::new(match &sidecar {
            Some(hand) => rec.with_sidecar(hand, &[])?,
            None => rec,
        }))
    })
}

fn decode(ctx: &egui::Context, bytes: Arc<dyn Bytes>, recipe: &str) -> Decode {
    decode_with(ctx, bytes, None, recipe)
}

fn decode_with(
    ctx: &egui::Context,
    bytes: Arc<dyn Bytes>,
    sidecar: Option<String>,
    recipe: &str,
) -> Decode {
    let recipe = Recipe::parse(recipe).unwrap();
    let open = opening_with(bytes, sidecar);
    Decode::start(ctx, DecodeOptions::default(), registry(), recipe, open)
}

/// The same recipe's analyses over `file`, every item kept, run to the end.
pub(super) fn kept(file: &[u8], recipe: &str) -> Host {
    let rec = open(file.to_vec());
    let all = [Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }];
    let recipe = Recipe::parse(recipe).unwrap();
    let options = HostOptions::default();
    let mut h = recipe.bind(&registry(), &rec, &all, options).unwrap().host;
    h.run_until(|_| false).unwrap();
    h
}

/// A decoded graph with its shelf under it.
pub(super) struct View {
    pub(super) viewer: Viewer,
    pub(super) state: ViewState,
    pub(super) decode: Decode,
    pub(super) decoded: DecodeState,
    pub(super) shelf: ShelfState,
    pub(super) lanes: Vec<usize>,
    /// The plot as the last frame laid it out.
    pub(super) plot: Option<egui::Rect>,
    /// What the lane of notes says where it takes nothing (`Graph::empty_notes`).
    pub(super) empty_notes: Option<&'static str>,
    /// The note the last frame said was clicked (`Shown::clicked_note`).
    pub(super) clicked_note: Option<crate::ClickedNote>,
}

/// A view of `file` at `window`, `width` points wide, its tracks decoding `recipe`, under
/// `channels`.
fn view(
    file: &[u8],
    recipe: &str,
    channels: &[&str],
    window: Range<i64>,
    width: f32,
) -> Harness<'static, View> {
    let bytes: Arc<dyn Bytes> = Arc::new(Arc::<[u8]>::from(file));
    view_of(bytes, recipe, channels, window, width)
}

/// `view`, of a recording `bytes` holds.
pub(super) fn view_of(
    bytes: Arc<dyn Bytes>,
    recipe: &str,
    channels: &[&str],
    window: Range<i64>,
    width: f32,
) -> Harness<'static, View> {
    view_with(bytes, None, recipe, channels, window, width)
}

/// `view_of`, the viewer's recording and the decode's read with the hand-written file `sidecar`
/// where given, as a host reads both.
pub(super) fn view_with(
    bytes: Arc<dyn Bytes>,
    sidecar: Option<String>,
    recipe: &str,
    channels: &[&str],
    window: Range<i64>,
    width: f32,
) -> Harness<'static, View> {
    let start = |ctx: &egui::Context| decode_with(ctx, Arc::clone(&bytes), sidecar.clone(), recipe);
    view_through(
        start,
        Arc::clone(&bytes),
        sidecar.clone(),
        channels,
        window,
        width,
    )
}

/// `view_with`, its tracks drawing the decode that `start` starts.
pub(super) fn view_through(
    start: impl FnOnce(&egui::Context) -> Decode,
    bytes: Arc<dyn Bytes>,
    sidecar: Option<String>,
    channels: &[&str],
    window: Range<i64>,
    width: f32,
) -> Harness<'static, View> {
    let rec = Recording::open(Arc::clone(&bytes), Cache::new(64 << 20)).unwrap();
    let lanes = channels.iter().map(|c| rec.channel(c).unwrap()).collect();
    let ctx = egui::Context::default();
    let opener = Arc::clone(&bytes);
    let open = Box::new(move || Ok(Arc::clone(&opener)));
    let viewer = match &sidecar {
        Some(hand) => Viewer::annotated_with_opener(&ctx, open, 64 << 20, hand),
        None => Viewer::with_opener(&ctx, open, 64 << 20),
    }
    .unwrap();
    let decode = start(&ctx);
    let decoded = super::decode::all_open(decode.recipe());
    Harness::builder()
        .with_size(egui::vec2(width, 1100.0))
        .build_ui_state(
            |ui, v: &mut View| {
                let palette = palette();
                let mut graph =
                    Graph::lanes_only(&v.viewer, &mut v.state, &palette).lanes(&v.lanes);
                if let Some(words) = v.empty_notes {
                    graph = graph.empty_notes(words);
                }
                let r = ui.add(graph.decoded(&v.decode, &mut v.decoded).shelf(&mut v.shelf));
                let shown = Graph::shown(&r);
                v.plot = shown.as_ref().map(|s| s.layout.traced());
                v.clicked_note = shown.and_then(|s| s.clicked_note);
                super::host_menu(ui, &v.decode, &mut v.decoded);
            },
            View {
                viewer,
                state: ViewState {
                    window: Window::At(window),
                    ..ViewState::default()
                },
                decode,
                decoded,
                shelf: ShelfState::default(),
                lanes,
                plot: None,
                empty_notes: None,
                clicked_note: None,
            },
        )
}

/// Whether `v` has drawn its window settled: the waveform's answer held, every analysis
/// finished, and each chain's window drawn exact where it derives one, or none asked for.
fn settled(v: &View) -> bool {
    let Window::At(window) = &v.state.window else {
        return false;
    };
    let answered = (v.viewer.answer()).is_some_and(|a| a.window == *window) && !v.viewer.busy();
    let g = v.decode.lock();
    let Phase::Running(r) = &g.phase else {
        return false;
    };
    let done = (0..r.lanes.len()).all(|k| r.reached(k).finished.is_some());
    let chains = (0..r.lanes.len())
        .filter(|&k| r.lanes[k].reads.is_none())
        .all(|k| {
            let c = &r.chains[k];
            let exact = |c: &crate::decode::Chain| {
                !c.provisional && c.axis.start <= window.start && window.end <= c.axis.end
            };
            c.pending.is_none() && c.drawn.as_ref().is_none_or(exact)
        });
    answered && done && chains
}

/// Steps `h` until `done` holds of it, then a few frames more.
pub(super) fn stepped(h: &mut Harness<'_, View>, what: &str, done: impl Fn(&View) -> bool) {
    let t = Instant::now();
    loop {
        h.step();
        if done(h.state()) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(3);
}

/// Whether each chain of `v` has a window drawn: one zoomed in derives.
fn drawn(v: &View) -> bool {
    let g = v.decode.lock();
    matches!(&g.phase, Phase::Running(r) if (0..r.lanes.len())
        .filter(|&k| r.lanes[k].reads.is_none())
        .all(|k| r.chains[k].drawn.is_some()))
}

/// Every shape the last frame painted, a text by its words, place and look rather than its
/// glyphs, whose places in the font atlas depend on what each context drew before.
pub(super) fn shapes(h: &Harness<'_, View>) -> Vec<String> {
    shapes_over(h, f32::INFINITY)
}

/// `shapes` of what is clipped to a place that starts over `bottom`.
fn shapes_over(h: &Harness<'_, View>, bottom: f32) -> Vec<String> {
    (super::flat(&h.output().shapes).iter())
        .filter(|s| s.clip_rect.top() < bottom)
        .map(|s| match &s.shape {
            egui::Shape::Text(t) => format!(
                "{:?} text {:?} at {:?} size {:?} in {:?} {:?}",
                s.clip_rect,
                t.galley.text(),
                t.pos,
                t.galley.size(),
                t.fallback_color,
                t.override_text_color
            ),
            _ => format!("{s:?}"),
        })
        .collect()
}

/// Where two frames' shapes first differ, a little before it on, and how many each painted.
fn differ(a: &[String], b: &[String]) -> String {
    let counts = format!("{} and {} shapes", a.len(), b.len());
    let Some(k) = a.iter().zip(b).position(|(x, y)| x != y) else {
        return format!("{counts}, alike as far as both go");
    };
    let alike = (a[k].chars().zip(b[k].chars())).take_while(|(x, y)| x == y);
    let from = alike.count().saturating_sub(100);
    let show = |s: &str| -> String { s.chars().skip(from).take(500).collect() };
    let (x, y) = (show(&a[k]), show(&b[k]));
    format!("{counts}, shape {k} from its character {from}:\n{x}\n{y}")
}

/// Wire analysis lane `k`'s analysis, whether its chain is held, and how far its forward run
/// has taken its input.
fn pass_of(d: &Decode, k: usize) -> (AnalysisId, bool, Tick) {
    let g = d.lock();
    let Phase::Running(r) = &g.phase else {
        panic!("running");
    };
    let id = r.lanes[k].id;
    (id, r.host.held(id), r.host.consumed(id))
}

/// The ms of the fixtures' timelines, a nanosecond a tick.
pub(super) const MS: i64 = 1_000_000;

/// What a view of a recording shows from its decode record, every chain held and no forward pass
/// run, equals what it shows from the pass once that has finished, every shape painted: the
/// graph, its tracks and the panel at its Selected and List tabs. Zoomed out, the overview and
/// the tally draw; zoomed in, windows are derived from before the first checkpoint, at one and
/// between two.
#[test]
fn a_view_draws_from_the_record_what_it_draws_from_the_pass() {
    let swd = fixture("identify-swd.tickwave");
    let jtag = fixture("identify-jtag.tickwave");
    // A window whose decoded span, a width either side of it, starts at checkpoint `c`.
    let at = |c: i64, len: i64| c + len..c + 2 * len;
    // A case: the recording, its recipe and channels, the window and the view's width, the
    // spacing of the record's checkpoints, and whether the record's view derives the window.
    type Case<'a> = (&'a [u8], &'a str, &'a [&'a str], Range<i64>, f32, u64, bool);
    let on_swd = |window, width, spacing, derives| -> Case<'_> {
        (
            &swd,
            SWD,
            &["SWCLK", "SWDIO"],
            window,
            width,
            spacing,
            derives,
        )
    };
    let on_jtag = |window, spacing, derives| -> Case<'_> {
        (
            &jtag,
            JTAG,
            &["TCK", "TMS", "TDI"],
            window,
            1040.0,
            spacing,
            derives,
        )
    };
    let cases = [
        // The whole recording over a plot too narrow to draw its 175 transfers apart: the
        // counts, the overview's and the tally's. Over a wider one, the record derives it, the
        // overview knowing no lengths, and its chain's counts draw.
        on_swd(0..523_583_100, 540.0, SPACING, false),
        on_swd(0..523_583_100, 1040.0, SPACING, true),
        // Before the first checkpoint at 382.0 ms, four times as far apart; between those at
        // 377.5 and 380.0 ms, and from the one at 380.0 ms.
        on_swd(377_300_000..377_600_000, 1040.0, 4 * SPACING, true),
        on_swd(378_200_000..378_500_000, 1040.0, SPACING, true),
        on_swd(at(380 * MS, 200_000), 1040.0, SPACING, true),
        // JTAG's whole recording; before its first checkpoint at 384.0 ms, four times as far
        // apart; between those at 380.2 and 384.0 ms, and from the one at 384.0 ms.
        on_jtag(0..626_263_880, SPACING, false),
        on_jtag(378_600_000..378_900_000, 4 * SPACING, true),
        on_jtag(382 * MS..382_300_000, SPACING, true),
        on_jtag(at(384 * MS, 150_000), SPACING, true),
    ];
    for (k, case) in cases.into_iter().enumerate() {
        let (file, recipe, channels, window, width, spacing, derives) = case;
        let with = decoded(file, recipe, spacing);
        let mut a = view(&with, recipe, channels, window.clone(), width);
        let mut b = view(file, recipe, channels, window.clone(), width);
        stepped(&mut a, "drawn from the record", settled);
        stepped(&mut b, "drawn from the pass", settled);
        assert_eq!(
            pass_of(&a.state().decode, 0).2,
            Tick::MIN,
            "case {k}: no forward pass ran over the chain"
        );
        assert!(
            pass_of(&a.state().decode, 0).1,
            "case {k}: its chain is held"
        );
        // The overview knows no item's length, so where the tally finds the items too short to
        // draw apart, the record's chain derives the window for its items to say so. The tracks
        // draw the same, and the shelf shows an item of that chain's.
        let derived = (drawn(a.state()), drawn(b.state()));
        assert_eq!(
            derived.0, derives,
            "case {k}: the record's view derives the window"
        );
        assert!(
            derived.0 || !derived.1,
            "case {k}: a window the pass derives, the record does"
        );
        // Zoomed in, the first item starting in the window selected in both, shown in full.
        let first = |v: &View| {
            let g = v.decode.lock();
            let Phase::Running(r) = &g.phase else {
                return None;
            };
            let items = r.source(0, &window).items;
            (items.values())
                .find(|i| window.contains(&i.start))
                .map(|i| i.id)
        };
        if derived == (true, true) {
            let id = first(a.state()).unwrap_or_else(|| panic!("case {k}: an item in the window"));
            assert_eq!(first(b.state()), Some(id), "case {k}");
            for h in [&mut a, &mut b] {
                h.state_mut().decoded.chosen.selected = Some((0, id));
                h.state_mut().shelf.show_item();
            }
        }
        for h in [&mut a, &mut b] {
            h.run_steps(3);
            // The plot takes the panel's room, and asks again for columns of its new width.
            stepped(h, "drawn beside the panel", settled);
        }
        // The foot keeps room for what a pass may have come to count, and says the same.
        let above = |h: &Harness<'_, View>| -> Vec<String> {
            let find = by().role(egui::accesskit::Role::Button).label("find");
            shapes_over(h, h.get(find).rect().top() - 8.0)
        };
        assert_eq!(
            super::texts_of(&a.output().shapes),
            super::texts_of(&b.output().shapes),
            "case {k}"
        );
        let (x, y) = (above(&a), above(&b));
        assert!(
            x == y,
            "case {k} ({window:?}): what the record draws is what the pass draws: {}",
            differ(&x, &y)
        );
        // Each analysis's dialog: what it decoded, but for what it takes from the record.
        let status = |h: &Harness<'_, View>| -> Vec<String> {
            (super::texts_of(&h.output().shapes).into_iter())
                .filter(|t| !t.starts_with("From the ") && !t.starts_with("Its counts from the "))
                .collect()
        };
        let labels: Vec<String> = match &a.state().decode.lock().phase {
            Phase::Running(r) => r.lanes.iter().map(|l| l.name.clone()).collect(),
            _ => vec![],
        };
        for label in &labels {
            for h in [&mut a, &mut b] {
                super::open_form(h, label);
                h.run_steps(3);
            }
            assert_eq!(status(&a), status(&b), "case {k}: {label}'s dialog");
            for h in [&mut a, &mut b] {
                h.get_by_label("Cancel").click();
                h.run_steps(2);
            }
        }
    }
}

/// Whether `v` holds what it draws for its window: the waveform's answer, every analysis
/// finished, and no chain deriving. Unlike `settled`, the chain drawn may be another window's.
fn quiet(v: &View) -> bool {
    let Window::At(window) = &v.state.window else {
        return false;
    };
    let answered = (v.viewer.answer()).is_some_and(|a| a.window == *window) && !v.viewer.busy();
    let g = v.decode.lock();
    let Phase::Running(r) = &g.phase else {
        return false;
    };
    let done = (0..r.lanes.len()).all(|k| r.reached(k).finished.is_some());
    answered && done && r.chains.iter().all(|c| c.pending.is_none())
}

/// SWCLK and SWDIO carrying `swd_bits(2000)` at 4 MHz from tick 10, a nanosecond a tick, as
/// `web/scripts/generate.ts`'s swd-long: reads from start to end. Its length.
fn swd_long() -> (Vec<u8>, i64) {
    swd_long_of(&super::decode::swd_bits(2000))
}

/// `swd_long` with 600 idle clocks between a DRW read in its middle and the transfer that returns
/// its data; and the tick the read ends at. SWD and ADIv5 are past the read while the clock idles,
/// and MEM-AP's access waits for the data.
fn data_after_an_idle() -> (Vec<u8>, i64) {
    let mut bits = super::decode::swd_bits(2000);
    // Eight idle bits, then three writes and the reads, 48 bits each.
    let end = 8 + 48 * (3 + 1000);
    bits.splice(end..end, [false; 600]);
    (swd_long_of(&bits).0, 10 + end as i64 * SWD_PERIOD)
}

/// The SWD bit period in ticks of `swd_long_of`'s recordings.
const SWD_PERIOD: i64 = 250;

/// SWCLK and SWDIO carrying `bits` as `swd_long` carries its own. Its length.
fn swd_long_of(bits: &[bool]) -> (Vec<u8>, i64) {
    swd_blocks(bits, usize::MAX)
}

pub(super) fn swd_blocks(bits: &[bool], every: usize) -> (Vec<u8>, i64) {
    use escapement_tickwave_format::header::{
        Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_format::model::Ratio;
    use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
    const PERIOD: i64 = SWD_PERIOD;
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let digital = |n: &str| {
        DeclaredChannel::new(n.into(), DeclaredKind::digital(false))
            .with_source_name(n.to_lowercase())
    };
    let declaration = Declaration::new(
        timebase,
        ["SWCLK", "SWDIO"].map(digital).to_vec(),
        vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
    )
    .with_overview_shift(6);
    let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
    let mut file = w.take_output();
    let (mut level, mut at) = (false, 10);
    for (i, &b) in bits.iter().enumerate() {
        if i > 0 && i % every == 0 {
            w.flush(at).unwrap();
        }
        if b != level {
            w.edge(1, at).unwrap();
            level = b;
        }
        w.edge(0, at + PERIOD / 2).unwrap();
        w.edge(0, at + PERIOD).unwrap();
        at += PERIOD;
    }
    let end = at + PERIOD;
    file.extend(w.take_output());
    file.extend(&w.finish(end, &[end; 2], Finish::default()).unwrap().tail);
    (file, end)
}

#[test]
fn a_sparse_window_draws_counts_then_items_on_zoom() {
    let mut bits = super::decode::swd_bits(2);
    bits.resize(8192, false);
    let (file, length) = swd_blocks(&bits, 32);
    let mut r = bound(&decoded(&file, SWD, SPACING), SWD);
    asked(&mut r, 0..length, 0);
    assert!(r.chains[0].to_counts);
    assert!(r.chains[0].pending.is_none());
    let near = 0..32 * SWD_PERIOD;
    asked(&mut r, near.clone(), 1000);
    assert!(!r.chains[0].to_counts);
    assert!(!r.source(0, &near).items.is_empty());
}

/// Zooming in on SWD's sessions, frame by frame, each frame drawn before its window is asked for
/// and before what was asked for is decoded: a row whose items the pass has counted there is never
/// left empty.
#[test]
fn a_row_the_pass_counted_is_never_empty_while_its_window_is_decoded() {
    let (file, length) = swd_long();
    let width = 400.0;
    let mut r = bound(&file, SESSIONS);
    while (0..r.lanes.len()).any(|k| !r.host.over(r.lanes[k].id)) {
        assert!(r.host.step().unwrap(), "the pass goes on");
        r.after_step();
    }
    let mut waited = vec![0; r.lanes.len()];
    let mut span = length;
    while span > 4096 {
        let window = 0..span;
        for ask in [false, true] {
            if ask {
                let asked = crate::decode::Asked {
                    window: window.clone(),
                    width,
                    per_second: 1e9,
                };
                r.ask(&asked).unwrap();
            }
            for (k, waited) in waited.iter_mut().enumerate() {
                let (lane, src) = (&r.lanes[k], r.source(k, &window));
                let of_items = |row: usize| {
                    (lane.schema.kinds.iter()).any(|kind| kind.row == row && !kind.summary)
                };
                let counted = (lane.tally.rows().iter().enumerate())
                    .filter(|&(_, &row)| of_items(row))
                    .map(|(n, _)| {
                        let scale = lane.tally.row_scale(n, 0.0);
                        lane.tally.row_count(n, scale, 0, span).0
                    })
                    .sum::<u64>();
                let holds =
                    (src.items.values()).any(|i| !lane.schema.kind(i.id.kind).unwrap().summary);
                if counted > 0 && !holds {
                    *waited += 1;
                    assert!(
                        src.counted(&window, width),
                        "lane {k} draws none of {counted} items over {window:?}, asked {ask}"
                    );
                }
            }
        }
        span = span * 4 / 5;
    }
    assert!(waited.iter().all(|&n| n > 5), "waited for {waited:?} times");
}

/// Zoomed far in by Ctrl and the wheel near the start of a capture whose reads run its whole
/// length, then back out past the whole of it, a view draws what one opened there draws. That
/// window is crowded, so it derives nothing and the record's overview draws it, not a chain a
/// narrower window derived, which only meets it.
#[test]
fn zoomed_far_in_by_the_wheel_and_back_out_a_view_draws_what_one_opened_there_draws() {
    let (file, length) = swd_long();
    let file = decoded(&file, SWD, SPACING);
    let whole = 0..length;
    let channels = ["SWCLK", "SWDIO"];
    let mut h = view(&file, SWD, &channels, whole.clone(), 900.0);
    stepped(&mut h, "opened", quiet);
    // 1 ms in.
    let plot = h.state().plot.expect("a plot laid out");
    let x = plot.left() + plot.width() * (MS as f32 / length as f32);
    h.event(egui::Event::PointerMoved(egui::pos2(x, plot.center().y)));
    h.step();
    let wheel = |h: &mut Harness<'_, View>, dy: f32| {
        h.event_modifiers(
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, dy),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::COMMAND,
            },
            egui::Modifiers::COMMAND,
        );
        h.step();
    };
    for _ in 0..30 {
        wheel(&mut h, 240.0);
    }
    stepped(&mut h, "zoomed in", |v| quiet(v) && drawn(v));
    let Window::At(deep) = h.state().state.window.clone() else {
        panic!("a window of its own");
    };
    assert!(deep.end - deep.start < MS, "zoomed in to {deep:?}");
    for _ in 0..40 {
        wheel(&mut h, -240.0);
    }
    h.event(egui::Event::PointerGone);
    stepped(&mut h, "zoomed back out", quiet);
    let Window::At(out) = h.state().state.window.clone() else {
        panic!("a window of its own");
    };
    assert!(
        out.start <= whole.start && whole.end <= out.end,
        "zoomed out to {out:?}"
    );
    let mut opened = view(&file, SWD, &channels, out, 900.0);
    stepped(&mut opened, "opened there", quiet);
    let (back, fresh) = (shapes(&h), shapes(&opened));
    assert!(back == fresh, "{}", differ(&back, &fresh));
}

/// Where the filled bands in the row named `row` of the first track lie: the centre of each, in
/// points, from the shapes of the last frame.
fn bands_in_row(h: &Harness<'_, View>, row: &str) -> Vec<f32> {
    let named = texts_of_view(h).into_iter().find(|(t, _)| t == row);
    let (_, at) = named.unwrap_or_else(|| panic!("no row named {row}"));
    let plot = h.state().plot.expect("a plot laid out");
    let mut out: Vec<f32> = (super::flat(&h.output().shapes).iter())
        .flat_map(|c| crate::track::tests::fills(&c.shape))
        .map(|(r, _)| r)
        .filter(|r| {
            r.top() < at.center().y
                && at.center().y < r.bottom()
                && r.height() > 0.5 * crate::track::ROW
                // Not the rows' ground.
                && r.height() < 2.0 * crate::track::ROW
                && plot.left() <= r.left()
                && r.right() <= plot.right()
        })
        .map(|r| r.center().x)
        .collect();
    out.sort_by(f32::total_cmp);
    out
}

/// Each text the last frame drew, with its rect.
pub(super) fn texts_of_view(h: &Harness<'_, View>) -> Vec<(String, egui::Rect)> {
    (super::flat(&h.output().shapes).iter())
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
            _ => None,
        })
        .collect()
}

/// Zoomed out over the whole of a long SWD capture with one FAULT and one parity error, as
/// stock-swd-reads has them, the errors row draws the two where they start, and nothing else:
/// from the record's overview of that row, and from the pass's tally without a record. A row
/// other than the first draws zoomed out.
#[test]
fn zoomed_out_the_errors_row_draws_its_fault_and_parity_error_from_the_record_and_the_pass() {
    let (fault, parity) = (600u32, 1400u32);
    let (file, length) = swd_long_of(&super::decode::swd_bits_with(
        2000,
        Some(fault),
        Some(parity),
    ));
    // Three transfers of 48 bits from bit 8, then 48 a read; the FAULT's has no data, 15 bits in
    // all, so the reads after it start 33 bits sooner. The parity error starts at its data's
    // first bit, 12 into its transfer.
    let read = |k: u32| {
        let bits = 8 + 3 * 48 + 48 * i64::from(k) - if k > fault { 33 } else { 0 };
        10 + bits * SWD_PERIOD
    };
    let at = [read(fault), read(parity) + 12 * SWD_PERIOD];
    for record in [true, false] {
        let file = match record {
            true => decoded(&file, SWD, SPACING),
            false => file.clone(),
        };
        let mut h = view(&file, SWD, &["SWCLK", "SWDIO"], 0..length, 840.0);
        stepped(&mut h, "zoomed out", quiet);
        let plot = h.state().plot.expect("a plot laid out");
        let x = |t: i64| plot.left() + plot.width() * (t as f32 / length as f32);
        let bands = bands_in_row(&h, "errors");
        assert!(
            !bands.is_empty(),
            "record {record}: nothing in the errors row"
        );
        // Each error's column, or the one beside it where a bucket straddles them.
        for b in &bands {
            assert!(
                at.iter().any(|&t| (b - x(t)).abs() <= 1.5),
                "record {record}: a band at {b} from errors at {:?}",
                at.map(x)
            );
        }
        for t in at {
            assert!(
                bands.iter().any(|b| (b - x(t)).abs() <= 1.5),
                "record {record}: none at {} in {bands:?}",
                x(t)
            );
        }
    }
}

/// Without a record, a window the pass hasn't reached and too long to derive ahead of it is left
/// underived with nothing counted there, so the chain a narrower window derived ahead of the pass,
/// which meets it, still draws its items in it.
#[test]
fn a_window_too_far_ahead_of_the_pass_draws_the_chain_that_meets_it() {
    let (file, length) = swd_long();
    let mut r = bound(&file, SWD);
    let near_end = length - 2 * MS;
    asked(&mut r, near_end..near_end + 50_000, 1_000);
    let id = r.lanes[0].id;
    assert!(
        r.chains[0].drawn.as_ref().is_some_and(|c| c.provisional),
        "a provisional chain drawn"
    );
    assert!(
        r.host.consumed(id) < length - 20 * MS,
        "the pass far behind"
    );
    // Fifteen ms, longer than a window derived ahead of the pass, around the one drawn.
    let wide = near_end - 13 * MS..near_end + 2 * MS;
    asked(&mut r, wide.clone(), 0);
    assert!(r.skipped[0].is_some(), "left underived");
    assert!(
        !r.source(0, &wide).items.is_empty(),
        "the chain's items, which nothing counted replaces"
    );
}

/// A window the chain drawn covers draws that chain's items, whatever the last ask left to the
/// counts: a frame drawn before its window is asked for, as one of an ease, draws what it holds.
#[test]
fn a_window_the_chain_drawn_covers_draws_its_items_whatever_was_asked_after() {
    let (file, length) = swd_long();
    let mut r = bound(&decoded(&file, SWD, SPACING), SWD);
    let deep = MS..MS + 50_000;
    asked(&mut r, deep.clone(), 1_000);
    assert!(r.chains[0].drawn.is_some(), "a chain drawn");
    asked(&mut r, 0..length, 0);
    assert!(
        r.chains[0].to_counts,
        "the whole recording left to the overview"
    );
    assert!(
        r.source(0, &(0..length)).items.is_empty(),
        "drawn from the overview"
    );
    assert!(!r.source(0, &deep).items.is_empty(), "drawn from the chain");
}

/// Where `file`'s decode record's head frame, density frame and each checkpoint frame lie.
fn frames(file: &[u8]) -> (Range<usize>, Range<usize>, Vec<Range<usize>>) {
    let (place, opened) = placed(file);
    let p = place.offset as usize + PAYLOAD_AT;
    let u32_at = |k: usize| u32::from_le_bytes(file[p + k..p + k + 4].try_into().unwrap()) as usize;
    let f = u32_at(2);
    let (h, d) = (u32_at(10), u32_at(18));
    let head = p + 22 + 4 * f;
    let checkpoints = (0..f)
        .map(|k| {
            let (offset, len) = opened.frame_at(k).unwrap();
            let at = (place.offset + offset) as usize;
            at..at + len as usize
        })
        .collect();
    (head..head + h, head + h..head + h + d, checkpoints)
}

/// `file` with the byte in the middle of `at` changed.
fn flipped(mut file: Vec<u8>, at: Range<usize>) -> Vec<u8> {
    file[(at.start + at.end) / 2] ^= 0x55;
    file
}

/// The analyses of `recipe` bound over `file` as a view binds them, on this thread.
fn bound(file: &[u8], recipe: &str) -> Running {
    let open = opening(Arc::new(file.to_vec()));
    let recipe = Recipe::parse(recipe).unwrap();
    Running::bind(&*open, &registry(), &recipe, &DecodeOptions::default()).unwrap()
}

/// Takes in `window` over 1,400 points as a view's worker does, and steps until each chain has
/// drawn one, at most `steps` steps.
fn asked(r: &mut Running, window: Range<i64>, steps: usize) {
    let asked = crate::decode::Asked {
        window,
        width: 1400.0,
        per_second: 1e9,
    };
    r.ask(&asked).unwrap();
    for _ in 0..steps {
        let ran = r.host.step().unwrap();
        r.after_step();
        let drawn = (0..r.lanes.len())
            .filter(|&k| r.lanes[k].reads.is_none())
            .all(|k| r.chains[k].drawn.is_some());
        if drawn || !ran {
            return;
        }
    }
}

/// The view reads a record as a browser fetches one: its head at open, then the one frame that
/// holds the checkpoint a window derives from, and no other byte of it. Opening the recording
/// reads its tail for the footer, which in a file this small holds the record too.
#[test]
fn the_record_is_read_head_first_then_a_frame_as_a_window_needs_it() {
    let file = decoded(&fixture("identify-swd.tickwave"), SWD, SPACING);
    let size = file.len() as u64;
    let (place, opened) = placed(&file);
    let logged = Arc::new(Logged {
        bytes: file,
        reads: Mutex::default(),
    });
    let ctx = egui::Context::default();
    let d = decode(&ctx, logged.clone(), SWD);
    until("bound", || matches!(d.progress(), Progress::Running(_)));
    let end = place.offset + place.length;
    let of_record = || -> Vec<(u64, usize)> {
        let reads = logged.reads.lock().unwrap();
        (reads.iter())
            .filter(|&&(at, len)| at < end && at + len as u64 > place.offset)
            .filter(|&&(at, len)| at + len as u64 != size)
            .copied()
            .collect()
    };
    assert_eq!(
        of_record(),
        [(place.offset, place.head as usize)],
        "the head alone"
    );
    assert!(finished(&d), "every chain from the record, at once");
    // Between the checkpoints at 379.6 and 381.7 ms: the first one's frame.
    let window = 380_000_000..380_300_000;
    d.show(window.clone(), 1400.0, 1e9);
    until("drawn", || {
        let g = d.lock();
        matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.is_some())
    });
    let f = (opened.head.frames.iter())
        .position(|f| f.checkpoints.iter().any(|c| c.consumed == 379_602_216))
        .expect("the checkpoint's frame");
    let (offset, len) = opened.frame_at(f).unwrap();
    assert_eq!(
        of_record(),
        [
            (place.offset, place.head as usize),
            (place.offset + offset, len as usize)
        ],
        "then that frame"
    );
}

/// The record's summaries draw at once, before any window is derived, and the panel reads them.
/// Where a window's chain holds a session or its groups open across its end, the view shows them
/// closed, from the record or, without it, as the pass hands them over: a transfer read in the
/// panel gives its group's count, and the session its span.
#[test]
fn the_summaries_show_at_once_and_a_window_closes_its_session_from_the_record_or_the_pass() {
    let swd = fixture("identify-swd.tickwave");
    let with = decoded(&swd, SESSIONS, SPACING);
    let all = kept(&swd, SESSIONS);
    let a = all.index("sessions").unwrap();
    let schema = all.definition(a).schema.clone();
    let summary = |i: &&Item| schema.kind(i.id.kind).is_some_and(|k| k.summary);
    let shown = |i: &Item| {
        format!(
            "{:?} {} {:?} {:?} {:?} {:?}",
            i.id, i.start, i.end, i.status, i.fields, i.links
        )
    };
    let want: Vec<String> = all
        .store(a)
        .items()
        .values()
        .filter(summary)
        .map(shown)
        .collect();
    assert_eq!(want.len(), 3, "a session and its two groups");
    let r = bound(&with, SESSIONS);
    let nowhere = i64::MAX / 2..i64::MAX / 2 + 1;
    let got: Vec<String> = r
        .source(1, &nowhere)
        .store
        .items()
        .values()
        .map(shown)
        .collect();
    assert_eq!(
        got, want,
        "the record's summaries, where no window is derived"
    );
    assert_eq!(
        r.lanes[1].overview.as_ref().map(|o| o.top()),
        Some(
            1 + all
                .store(a)
                .items()
                .values()
                .filter(|i| i.parent.is_none() && !summary(i))
                .count() as u64
        )
    );
    // Inside the session, between the checkpoints at 380.0 and 381.9 ms.
    let window = 380_300_000..380_500_000;
    let mut labels = vec![];
    for file in [&with, &swd] {
        let mut h = view(file, SESSIONS, &["SWCLK", "SWDIO"], window.clone(), 1040.0);
        stepped(&mut h, "drawn", settled);
        let (held, transfer, session) = {
            let g = h.state().decode.lock();
            let Phase::Running(r) = &g.phase else {
                panic!("running");
            };
            let src = r.source(1, &window);
            let open: Vec<String> = (src.items.values())
                .filter(summary)
                .filter(|i| i.end.is_none())
                .map(shown)
                .collect();
            let closed: Vec<String> = src
                .items
                .values()
                .filter(summary)
                .filter(|i| i.end.is_some())
                .map(shown)
                .collect();
            let from = ["the pass's", "the record's"][usize::from(r.held(0))];
            assert!(open.is_empty(), "{from} closed items: {open:?}");
            assert_eq!(closed, want, "{from}");
            let transfer = (src.items.values())
                .find(|i| {
                    i.id.kind == escapement_tickwave_decoders::sessions::TRANSFER
                        && window.contains(&i.start)
                })
                .map(|i| i.id)
                .expect("a transfer in the window");
            let session = (src.items.values())
                .find(|i| i.id.kind == escapement_tickwave_decoders::sessions::SESSION)
                .map(|i| i.id)
                .expect("the session");
            (r.held(0), transfer, session)
        };
        h.state_mut().shelf.show_item();
        h.state_mut().decoded.chosen.selected = Some((1, transfer));
        h.run_steps(3);
        let texts = super::texts_of(&h.output().shapes);
        let counted = texts.iter().any(|t| t.contains("(one of "));
        // The session in the shelf, closed, with its span.
        h.state_mut().decoded.chosen.selected = Some((1, session));
        h.run_steps(3);
        let texts = super::texts_of(&h.output().shapes);
        let spanned = texts.iter().any(|t| t.starts_with("175 transfers, 159 OK"))
            && ["377.094557\u{a0}ms", "12.664572\u{a0}ms"].map(|t| texts.iter().any(|s| s == t))
                == [true; 2];
        labels.push((held, counted, spanned));
    }
    assert_eq!(
        labels,
        [(true, true, true), (false, true, true)],
        "the group's count, read through its link, and the session's span"
    );
}

/// Each lane: whether its chain is held, whether it has the record's overview, and how far its
/// chain's forward run has taken its input.
fn lanes(d: &Decode) -> Vec<(bool, bool, Tick)> {
    let g = d.lock();
    let Phase::Running(r) = &g.phase else {
        return vec![];
    };
    (0..r.lanes.len())
        .map(|k| {
            let root = r.lanes[r.lanes[k].root].id;
            (
                r.held(k),
                r.lanes[k].overview.is_some(),
                r.host.consumed(root),
            )
        })
        .collect()
}

/// What each lane says it takes from the record.
fn said(d: &Decode) -> Vec<String> {
    let g = d.lock();
    let Phase::Running(r) = &g.phase else {
        return vec![];
    };
    (0..r.lanes.len()).map(|k| r.recorded(k)).collect()
}

/// An analysis's dialog's record line wraps where the screen is too narrow for it, rather than lose
/// its end: MEM-AP's, under SWD and ADIv5, from the pass, on a recording with no record, takes two
/// lines of a phone's width.
#[test]
fn the_record_line_wraps_in_a_narrow_dialog() {
    use egui_kittest::kittest::Queryable;
    let swd = fixture("identify-swd.tickwave");
    let recipe = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
                  inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n\n[[decode]]\nid = \"adi\"\n\
                  decoder = \"adiv5\"\nversion = 1\ninputs = { transfers = { analysis = \"swd\" } }\n\n\
                  [[decode]]\nid = \"mem\"\ndecoder = \"mem-ap\"\nversion = 1\n\
                  inputs = { accesses = { analysis = \"adi\" } }\n";
    let mut h = view(
        &swd,
        recipe,
        &["SWCLK", "SWDIO"],
        378_200_000..378_500_000,
        320.0,
    );
    h.run_steps(8);
    // In MEM-AP's dialog, against the line on what its pass has decoded.
    super::open_form(&mut h, "MEM-AP");
    let said = "From the pass, as the recording has no decode record.";
    let line = h.get_by_label(said).rect().height();
    let one = h
        .get_all_by_label_contains(" items")
        .next()
        .unwrap()
        .rect()
        .height();
    assert!(line > 1.5 * one, "{line} against a line's {one}");
}

/// A setting changed in the decoder dialog leaves its chain's part of the record stale: that chain
/// decodes from its start with its forward pass, its window provisional until the pass is past
/// it, while the other chain keeps the record, held. Changed back, the chain takes the record
/// again and is held at its start.
#[test]
fn a_setting_changed_falls_back_for_its_chain_alone_and_changed_back_takes_the_record_again() {
    let swd = fixture("identify-swd.tickwave");
    let with = decoded(&swd, &two(1), SPACING);
    let window = 378_200_000..378_500_000;
    let mut h = view(&with, &two(1), &["SWCLK", "SWDIO"], window.clone(), 1240.0);
    stepped(&mut h, "drawn from the record", settled);
    let all =
        |l: &[(bool, bool, Tick)]| l.iter().all(|&(held, o, at)| held && o && at == Tick::MIN);
    assert!(
        all(&lanes(&h.state().decode)),
        "{:?}",
        lanes(&h.state().decode)
    );
    assert_eq!(
        super::record_lines(&mut h, &["SWD", "ADIv5", "SWD again"]),
        ["From the recording's decode record."; 3]
    );
    // The second chain's turnaround, 1 to 2.
    super::set_in_form(&mut h, "SWD again", &[("Turnaround cycles", "2")]);
    let l = lanes(&h.state().decode);
    assert!(
        l[0].0 && l[1].0 && l[0].2 == Tick::MIN,
        "the first chain keeps the record: {l:?}"
    );
    assert!(
        !l[2].0 && !l[2].1,
        "the second decodes as without it: {l:?}"
    );
    let s = said(&h.state().decode);
    assert!(s[2].starts_with("decode record: not used, stale"), "{s:?}");
    {
        let g = h.state().decode.lock();
        let Phase::Running(r) = &g.phase else {
            panic!("running");
        };
        assert!(
            r.lanes[2].estimate.is_some(),
            "the record's overview, as where items lie"
        );
    }
    stepped(&mut h, "the second chain's pass past the window", |v| {
        settled(v) && lanes(&v.decode)[2].2 > window.end
    });
    assert_eq!(
        super::record_lines(&mut h, &["SWD again"]),
        ["From the pass, as the decode record was made for other settings."]
    );
    // Back to 1: the record is current for the chain again.
    super::set_in_form(&mut h, "SWD again", &[("Turnaround cycles", "1")]);
    let l = lanes(&h.state().decode);
    assert!(all(&l), "the second chain held at its start again: {l:?}");
    assert!(
        said(&h.state().decode)
            .iter()
            .all(|s| s == "decode record: in use")
    );
    stepped(&mut h, "drawn from the record again", settled);
    {
        let g = h.state().decode.lock();
        let Phase::Running(r) = &g.phase else {
            panic!("running");
        };
        assert!(
            r.lanes[2].estimate.is_none(),
            "the record's overview again, so no estimate"
        );
    }
    // As the tab changes it, on this thread: the window after the change is derived ahead of the
    // chain's pass, which is at its start.
    let mut r = bound(&with, &two(1));
    let changed = Recipe::parse(&two(2)).unwrap();
    r.rebind(
        2,
        &[(
            "turnaround".into(),
            escapement_tickwave_decode::Setting::Int(2),
        )],
    )
    .unwrap();
    r.reread(&changed, &[2]);
    asked(&mut r, window.clone(), 0);
    let c = r.chains[2].pending.as_ref().expect("a window asked for");
    assert!(c.provisional, "ahead of the chain's pass");
    assert!(r.held(0) && !r.held(2));
}

/// A record whose stamps differ from what the recipe binds decodes as without one, as a file
/// with none does, and each analysis's dialog says which.
#[test]
fn a_stale_or_missing_record_decodes_as_without_one() {
    let swd = fixture("identify-swd.tickwave");
    let stale = decoded(
        &swd,
        &SWD.replace("SWDIO\" }", "SWDIO\" }\nsettings = { turnaround = 2 }"),
        SPACING,
    );
    let window = 378_200_000..378_500_000;
    let mut a = view(&stale, SWD, &["SWCLK", "SWDIO"], window.clone(), 1040.0);
    let mut b = view(&swd, SWD, &["SWCLK", "SWDIO"], window.clone(), 1040.0);
    stepped(&mut a, "decoded with a stale record", settled);
    stepped(&mut b, "decoded with none", settled);
    for h in [&a, &b] {
        let l = lanes(&h.state().decode);
        assert!(
            l.iter().all(|&(held, o, at)| !held && !o && at > Tick::MIN),
            "{l:?}"
        );
    }
    let s = said(&a.state().decode);
    assert_eq!(
        s[0],
        "decode record: not used, stale, the record holds it with another decoder, inputs or settings"
    );
    assert_eq!(
        s[1],
        "decode record: not used, stale, the analysis it reads, swd, isn't taken"
    );
    assert!(
        said(&b.state().decode)
            .iter()
            .all(|s| s == "decode record: none")
    );
    assert!(
        shapes(&a) == shapes(&b),
        "{}",
        differ(&shapes(&a), &shapes(&b))
    );
}

/// A record whose head frame doesn't read is ignored whole. One whose density frame doesn't read
/// leaves every analysis without its overview: each chain runs its pass, and still derives a
/// window from the record's checkpoints, exact ahead of the pass. One whose checkpoint frame
/// doesn't read is found as a window needs it: the chain takes none of the record's checkpoints
/// from then on and decodes from its start, the window provisional until its pass is past it,
/// and the overview stands.
#[test]
fn a_broken_record_leaves_its_part_and_the_rest_stands() {
    let swd = fixture("identify-swd.tickwave");
    let good = decoded(&swd, SWD, SPACING);
    let (head, density, checkpoints) = frames(&good);
    // Past the first checkpoint.
    let window = 380_000_000..380_300_000;
    // The head.
    let r = bound(&flipped(good.clone(), head), SWD);
    assert!(matches!(r.record, Record::Ignored(_)));
    assert!(!r.held(0) && r.lanes[0].overview.is_none());
    assert!(
        r.recorded(0).starts_with("decode record: ignored, "),
        "{}",
        r.recorded(0)
    );
    // The density frame: no overview, the checkpoints taken.
    let mut r = bound(&flipped(good.clone(), density), SWD);
    assert!(!r.held(0) && r.lanes.iter().all(|l| l.overview.is_none()));
    assert!(
        r.recorded(0)
            .starts_with("decode record: not used, broken, its density overview: "),
        "{}",
        r.recorded(0)
    );
    asked(&mut r, window.clone(), 10_000);
    let at = r.host.consumed(r.lanes[0].id);
    let c = r.chains[0].drawn.as_ref().expect("a window derived");
    assert!(
        !c.provisional && at < window.start,
        "from the record, ahead of the pass at {at}"
    );
    // A checkpoint frame: found as the window needs it.
    assert_eq!(
        checkpoints.len(),
        1,
        "the fixture's checkpoints fill one frame"
    );
    let mut r = bound(&flipped(good.clone(), checkpoints[0].clone()), SWD);
    assert!(r.held(0), "its head reads");
    asked(&mut r, window.clone(), 10_000);
    assert!(!r.held(0) && r.lanes.iter().all(|l| l.overview.is_some()));
    assert!(
        (r.recorded(0))
            .starts_with("decode record: overview only, broken, a checkpoint of its chain: "),
        "{}",
        r.recorded(0)
    );
    let c = r.chains[0].drawn.as_ref().expect("a window derived");
    assert!(c.provisional, "ahead of the pass, from the window's start");
    // Bound again with the settings it has, and the record read again, as a setting changed
    // and changed back in the decoder dialog leave it: its chain takes none of them still.
    r.rebind(0, &[]).unwrap();
    r.reread(&Recipe::parse(SWD).unwrap(), &[0]);
    assert!(!r.held(0));
    assert!(
        r.recorded(0)
            .contains("broken, a checkpoint of its chain: ")
    );
    asked(&mut r, window.clone(), 0);
    let c = r.chains[0].pending.as_ref().expect("a window asked for");
    assert!(c.provisional, "ahead of the pass again");
    for _ in 0..1_000_000 {
        r.host.step().unwrap();
        r.after_step();
        if r.chains[0].drawn.as_ref().is_some_and(|c| !c.provisional) {
            break;
        }
    }
    assert!(
        r.chains[0].drawn.as_ref().is_some_and(|c| !c.provisional),
        "exact once the pass is past it"
    );
}

/// cJTAG and JTAG on it over a 4-bit IR, as the cJTAG fixture's record holds them.
const CJTAG: &str = r#"
[[decode]]
id = "cjtag"
decoder = "cjtag"
version = 1
inputs = { TCKC = "TCKC", TMSC = "TMSC" }

[[decode]]
id = "jtag"
decoder = "jtag"
version = 1
inputs = { clocks = { analysis = "cjtag" } }
settings = { chain = [4] }
"#;

/// A cJTAG setting that changes only who drives, changed through the decoder dialog: the chain
/// keeps the record's checkpoints and the dialog says so, and once settled the view draws what a
/// view of the recording without a record draws under that setting, which isn't what it drew
/// before.
#[test]
fn an_output_only_setting_changed_keeps_the_records_checkpoints() {
    use escapement_tickwave_present::decoding::Taking;
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/decoders/cjtag.tickwave");
    let raw = std::fs::read(path).unwrap();
    let changed = CJTAG.replacen(
        "inputs = { TCKC = \"TCKC\", TMSC = \"TMSC\" }",
        "inputs = { TCKC = \"TCKC\", TMSC = \"TMSC\" }\nsettings = { tdo_at_least = \"200 ns\" }",
        1,
    );
    let length = open(raw.clone()).length();
    // 900 ticks over a plot of about a thousand points: finer than the record's overview.
    let window = length * 3 / 4..length * 3 / 4 + 900;
    let lines = ["TCKC", "TMSC"];
    let file = decoded(&raw, CJTAG, 1 << 9);
    let mut a = view(&file, CJTAG, &lines, window.clone(), 1040.0);
    stepped(&mut a, "decoded from the record", settled);
    let before = shapes(&a);
    let change = {
        let g = a.state().decode.lock();
        let Phase::Running(r) = &g.phase else {
            panic!("running");
        };
        let to = Recipe::parse(&changed).unwrap();
        match r.recipe_changes(&Recipe::parse(CJTAG).unwrap(), &to) {
            Ok(Taking::Changes(mut c)) if c.len() == 1 => c.pop().unwrap(),
            _ => panic!("not one change of settings"),
        }
    };
    a.state_mut().decoded.dialog.change = Some(change);
    stepped(&mut a, "decoded after the change", settled);
    let s = said(&a.state().decode);
    assert!(
        s[0].starts_with("decode record: checkpoints only, stale, "),
        "{s:?}"
    );
    let mut b = view(&raw, &changed, &lines, window.clone(), 1040.0);
    stepped(&mut b, "decoded without a record", settled);
    let (got, want) = (shapes(&a), shapes(&b));
    assert!(got == want, "{}", differ(&got, &want));
    assert!(got != before, "the setting changes what the view draws");
}

/// A clock on SWCLK: its kinds all summary kinds.
const CLOCK: &str = r#"
[[decode]]
id = "clock"
decoder = "clock"
version = 1
label = "SWCLK"
inputs = { clock = "SWCLK" }
"#;

/// A chain whose kinds are all summary kinds, as a clock's are, takes no checkpoints, and the
/// record's summaries are all its items: the view draws them at every zoom, and derives no window.
#[test]
fn a_chain_of_summaries_alone_draws_the_records_at_every_zoom() {
    let swd = fixture("identify-swd.tickwave");
    let all = kept(&swd, CLOCK);
    let want: Vec<Id> = all
        .store(all.index("clock").unwrap())
        .items()
        .keys()
        .copied()
        .collect();
    assert!(want.len() >= 2, "a session and an example: {want:?}");
    let mut r = bound(&decoded(&swd, CLOCK, SPACING), CLOCK);
    assert!(r.held(0), "the record gives the chain whole");
    for window in [0..523_583_100, 378_200_000..378_500_000] {
        asked(&mut r, window.clone(), 100);
        assert!(r.chains[0].pending.is_none() && r.chains[0].drawn.is_none());
        let got: Vec<Id> = r.source(0, &window).items.keys().copied().collect();
        assert_eq!(got, want, "{window:?}");
    }
    assert_eq!(r.host.consumed(r.lanes[0].id), Tick::MIN);
}

/// Without a record, a chain of summaries alone derives no window either, and keeps no
/// checkpoints: zoomed out or in, the lane draws the items its pass hands over as they close,
/// each one closed and nothing past where the pass has settled hatched as not decoded yet, and
/// once the pass has finished every item a whole decode gives.
#[test]
fn a_chain_of_summaries_alone_draws_its_pass_without_a_record() {
    let swd = fixture("identify-swd.tickwave");
    let all = kept(&swd, CLOCK);
    let want: Vec<Id> = all
        .store(all.index("clock").unwrap())
        .items()
        .keys()
        .copied()
        .collect();
    let mut r = bound(&swd, CLOCK);
    assert!(!r.held(0), "no record to give the chain");
    assert!(r.host.kept(r.lanes[0].id).is_none(), "no checkpoints kept");
    let windows = [0..523_583_100, 378_200_000..378_500_000];
    let mut under_way = 0;
    while r.host.step().unwrap() {
        r.after_step();
        for window in &windows {
            asked(&mut r, window.clone(), 0);
            assert!(
                r.chains[0].pending.is_none() && r.chains[0].drawn.is_none(),
                "no window derived over {window:?}"
            );
            let source = r.source(0, window);
            assert!(
                source.items.values().all(|i| i.end.is_some()),
                "each one closed"
            );
            assert!(source.items.keys().all(|id| want.contains(id)));
            if r.host.finished(r.lanes[0].id).is_none() {
                assert!(source.settled < Tick::MAX, "hatched past the pass");
                under_way += 1;
            }
        }
    }
    r.after_step();
    assert!(under_way > 0, "drawn while the pass ran");
    for window in windows {
        asked(&mut r, window.clone(), 100);
        assert!(r.chains[0].pending.is_none() && r.chains[0].drawn.is_none());
        let got: Vec<Id> = r.source(0, &window).items.keys().copied().collect();
        assert_eq!(got, want, "{window:?}");
    }
}

/// A decoder added from the decoder dialog to a chain the record gives whole, which the record
/// lacks, has the chain decode from its start, the analyses there before keeping their overview;
/// removed again, the recipe binds again and the chain takes the record whole. Zoomed out over a
/// plot too narrow to draw the transfers apart, so no window is derived and nothing else has the
/// host decode the chain again.
#[test]
fn a_decoder_added_falls_back_for_its_chain_and_removed_takes_the_record_again() {
    let swd = fixture("identify-swd.tickwave");
    let with = decoded(&swd, SWD, SPACING);
    let mut h = view(&with, SWD, &["SWCLK", "SWDIO"], 0..523_583_100, 540.0);
    stepped(&mut h, "drawn from the record", settled);
    assert!(lanes(&h.state().decode).iter().all(|l| l.0 && l.1));
    assert!(!drawn(h.state()), "no window derived");
    super::add_from_list(&mut h, "MEM-AP on ADIv5");
    let l = lanes(&h.state().decode);
    assert_eq!(l.len(), 3);
    assert!(
        l.iter().all(|&(held, _, _)| !held),
        "the chain decodes from its start: {l:?}"
    );
    assert!(
        l[0].1 && l[1].1 && !l[2].1,
        "SWD and ADIv5 keep their overviews: {l:?}"
    );
    let s = said(&h.state().decode);
    assert!(s[0].starts_with("decode record: overview only, "), "{s:?}");
    stepped(&mut h, "decoded", |v| finished(&v.decode) && settled(v));
    let counted = |d: &Decode| match &d.lock().phase {
        Phase::Running(r) => r.lanes[2].tally.top(),
        _ => 0,
    };
    assert!(counted(&h.state().decode) > 0, "MEM-AP decoded");
    super::remove_decoder(&mut h, "MEM-AP");
    stepped(&mut h, "bound again", |v| lanes(&v.decode).len() == 2);
    let l = lanes(&h.state().decode);
    assert!(
        l.iter().all(|&(held, o, at)| held && o && at == Tick::MIN),
        "{l:?}"
    );
}

/// What the timing tests run on: the recording `TICKWAVE_DECODE_REC` names without a record and
/// its copy `TICKWAVE_RECORD_REC` names with one, decoded with the recipe file
/// `TICKWAVE_DECODE_RECIPE` names; else the SWD fixture, its record written here. Each read
/// from its file, the first analysis's channels under the graph.
pub(super) struct Timed {
    pub(super) without: Arc<dyn Bytes>,
    pub(super) with: Arc<dyn Bytes>,
    pub(super) recipe: String,
    pub(super) channels: Vec<String>,
    pub(super) length: i64,
    pub(super) per_us: f64,
}

impl Timed {
    pub(super) fn open() -> Self {
        let var = |n: &str| std::env::var_os(n).map(PathBuf::from);
        let file = |p: PathBuf| -> Arc<dyn Bytes> { Arc::new(std::fs::File::open(p).unwrap()) };
        let (without, with, recipe): (Arc<dyn Bytes>, Arc<dyn Bytes>, String) =
            match (var("TICKWAVE_DECODE_REC"), var("TICKWAVE_RECORD_REC")) {
                (Some(a), Some(b)) => {
                    let r = std::fs::read_to_string(var("TICKWAVE_DECODE_RECIPE").unwrap());
                    (file(a), file(b), r.unwrap())
                }
                _ => {
                    let swd = fixture("identify-swd.tickwave");
                    let with = decoded(&swd, SWD, SPACING);
                    (Arc::new(swd), Arc::new(with), SWD.to_owned())
                }
            };
        let rec = Recording::open(Arc::clone(&without), Cache::new(64 << 20)).unwrap();
        let r = Recipe::parse(&recipe).unwrap();
        let channels = (r.analyses[0].inputs.iter())
            .filter_map(|(_, i)| match i {
                recipe::Input::Channel(c) => Some(c.clone()),
                recipe::Input::Analysis(_) => None,
            })
            .filter(|c| rec.channel(c).is_some())
            .collect();
        Self {
            without,
            with,
            recipe,
            channels,
            length: rec.length(),
            per_us: rec.timebase().num() as f64 / rec.timebase().den() as f64 / 1e6,
        }
    }

    pub(super) fn us(&self, n: f64) -> i64 {
        (n * self.per_us) as i64
    }

    /// A view of the recording, with its record or without, at `window`.
    pub(super) fn view(&self, record: bool, window: Range<i64>) -> Harness<'static, View> {
        let bytes = match record {
            true => Arc::clone(&self.with),
            false => Arc::clone(&self.without),
        };
        let channels: Vec<&str> = self.channels.iter().map(String::as_str).collect();
        view_of(bytes, &self.recipe, &channels, window, 1560.0)
    }
}

pub(super) fn cpu_cap() {
    let cap = std::fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_max_freq");
    println!(
        "CPU clock cap: {} kHz",
        cap.as_deref().unwrap_or("unknown").trim()
    );
}

pub(super) fn quantiles(v: &mut [Duration]) -> String {
    if v.is_empty() {
        return "none".into();
    }
    v.sort_unstable();
    let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize].as_secs_f64() * 1e3;
    format!(
        "n {}  p50 {:.2}  p90 {:.2}  max {:.2} ms",
        v.len(),
        at(0.5),
        at(0.9),
        at(1.0)
    )
}

/// Sleeps to the next 60 Hz frame after `next`, or starts the count again where a frame overran.
pub(super) fn pace(next: &mut Instant) {
    *next += Duration::from_nanos(16_666_667);
    match next.checked_duration_since(Instant::now()) {
        Some(w) => std::thread::sleep(w),
        None => *next = Instant::now(),
    }
}

/// Whether `v` last drew its window whole: the waveform's answer held and, zoomed out, every
/// analysis's count in, or zoomed in, each chain's window drawn exact.
pub(super) fn whole(v: &View, zoomed: bool) -> bool {
    let Window::At(window) = &v.state.window else {
        return false;
    };
    let answered = (v.viewer.answer()).is_some_and(|a| a.window == *window) && !v.viewer.busy();
    let g = v.decode.lock();
    let Phase::Running(r) = &g.phase else {
        return false;
    };
    let decoded = match zoomed {
        false => (0..r.lanes.len()).all(|k| r.reached(k).finished.is_some()),
        // Each chain's window drawn exact, or none asked for: the view draws it as counts.
        true => (0..r.lanes.len()).filter(|&k| derives(r, k)).all(|k| {
            let c = &r.chains[k];
            let exact = (c.drawn.as_ref()).is_some_and(|c| {
                !c.provisional && c.axis.start <= window.start && window.end <= c.axis.end
            });
            exact || (c.pending.is_none() && r.skipped[k].as_ref() == Some(window))
        }),
    };
    answered && decoded
}

/// Whether lane `k` heads a chain the view derives windows of: not one of summaries alone.
pub(super) fn derives(r: &Running, k: usize) -> bool {
    r.lanes[k].reads.is_none() && !r.summary_chain(k)
}

/// The process's peak resident set, `VmHWM` in /proc/self/status.
pub(super) fn peak_rss() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    (status.lines())
        .find_map(|l| l.strip_prefix("VmHWM:"))
        .map_or_else(|| "unknown".into(), |v| v.trim().to_owned())
}

/// From opening to the first frame that draws a window of 400 µs four fifths in whole: each
/// chain's window exact, not provisional, and each summary item that meets it, as the record
/// holds them, in what the panel reads; frames paced at 60 Hz. From the record where
/// `TICKWAVE_FROM_RECORD` is 1, else from the pass; one run a process, its peak resident set
/// read at the end.
///
///     TICKWAVE_DECODE_REC=REC TICKWAVE_RECORD_REC=DECODED TICKWAVE_DECODE_RECIPE=RECIPE \
///         TICKWAVE_FROM_RECORD=1 taskset -c 0 cargo test --release -p escapement-tickwave-egui \
///         --features decode --lib tests::record::final_four_fifths_in -- --ignored --nocapture
#[test]
#[ignore = "prints a wall-clock latency and the peak resident set"]
fn final_four_fifths_in() {
    let t = Timed::open();
    cpu_cap();
    let record = std::env::var("TICKWAVE_FROM_RECORD").is_ok_and(|v| v == "1");
    let s = t.length / 5 * 4;
    let window = s..s + t.us(400.0);
    // The summary items meeting the window, by lane, as the record holds them.
    let wanted: Vec<Vec<Id>> = {
        let bytes = Arc::clone(&t.with);
        let open = opening(bytes);
        let recipe = Recipe::parse(&t.recipe).unwrap();
        let r = Running::bind(&*open, &registry(), &recipe, &DecodeOptions::default()).unwrap();
        (r.lanes.iter())
            .map(|l| {
                let map = l.map;
                (l.summaries.iter().flat_map(|s| s.items().values()))
                    .filter(|i| {
                        let end = i.end.map_or(i64::MAX, |e| map.axis_saturating(e));
                        map.axis_saturating(i.start) < window.end && end > window.start
                    })
                    .map(|i| i.id)
                    .collect()
            })
            .collect()
    };
    let start = Instant::now();
    let mut h = t.view(record, window.clone());
    let mut next = Instant::now();
    let held = |v: &View| {
        let g = v.decode.lock();
        let Phase::Running(r) = &g.phase else {
            return false;
        };
        (wanted.iter().enumerate()).all(|(k, ids)| {
            let store = r.source(k, &window).store.items();
            ids.iter().all(|id| store.contains_key(id))
        })
    };
    loop {
        h.step();
        if whole(h.state(), true) && held(h.state()) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(1800), "drawn");
        pace(&mut next);
    }
    let took = start.elapsed();
    let summaries: usize = wanted.iter().map(Vec::len).sum();
    let from = if record { "record" } else { "pass" };
    println!(
        "four fifths in from the {from}: {:.2} ms to final, {summaries} summary items in the \
         panel; peak RSS {}",
        took.as_secs_f64() * 1e3,
        peak_rss()
    );
}

/// From opening to the first frame that draws the window whole, frames paced at 60 Hz, at the
/// whole recording and at a window of 400 µs a quarter, a half and three quarters in, from the
/// record and from the pass. With `TICKWAVE_REPS` runs each, 3 where unset.
///
///     TICKWAVE_DECODE_REC=REC TICKWAVE_RECORD_REC=DECODED TICKWAVE_DECODE_RECIPE=RECIPE \
///         taskset -c 0 cargo test --release -p escapement-tickwave-egui --features decode \
///         --lib tests::record::open_to_drawn -- --ignored --nocapture
#[test]
#[ignore = "prints wall-clock latencies"]
fn open_to_drawn() {
    let t = Timed::open();
    cpu_cap();
    let reps: usize = std::env::var("TICKWAVE_REPS").map_or(3, |r| r.parse().unwrap());
    let at = |q: f64| {
        let s = (t.length as f64 * q) as i64;
        s..s + t.us(400.0)
    };
    let zooms = [
        ("whole", 0..t.length, false),
        ("1/4", at(0.25), true),
        ("1/2", at(0.5), true),
        ("3/4", at(0.75), true),
    ];
    for (name, window, zoomed) in zooms {
        for record in [true, false] {
            let mut took = vec![];
            for _ in 0..reps {
                let start = Instant::now();
                let mut h = t.view(record, window.clone());
                let mut next = Instant::now();
                loop {
                    h.step();
                    if whole(h.state(), zoomed) {
                        break;
                    }
                    assert!(start.elapsed() < Duration::from_secs(900), "drawn");
                    pace(&mut next);
                }
                took.push(start.elapsed());
            }
            let from = if record { "record" } else { "pass  " };
            println!("open {name:5} from the {from}: {}", quantiles(&mut took));
        }
    }
}

/// A pan's latency to drawn: from a window of 400 µs moved by twice its width, past what its
/// chain derived, to the first frame that draws it whole, and each frame's time meanwhile and
/// once drawn; frames paced at 60 Hz. From the record, its chain held, and from the pass once it
/// has finished, from the checkpoints it kept. `TICKWAVE_PANS` pans in a row from a tenth in,
/// then as many jumps spread from a tenth to nine tenths; 30 where unset.
///
///     TICKWAVE_DECODE_REC=REC TICKWAVE_RECORD_REC=DECODED TICKWAVE_DECODE_RECIPE=RECIPE \
///         taskset -c 0 cargo test --release -p escapement-tickwave-egui --features decode \
///         --lib tests::record::pan_to_drawn -- --ignored --nocapture
#[test]
#[ignore = "prints wall-clock latencies"]
fn pan_to_drawn() {
    let t = Timed::open();
    cpu_cap();
    let n: usize = std::env::var("TICKWAVE_PANS").map_or(30, |r| r.parse().unwrap());
    let w = t.us(400.0);
    for record in [true, false] {
        let first = (t.length / 10)..(t.length / 10 + w);
        let mut h = t.view(record, first.clone());
        let mut next = Instant::now();
        let start = Instant::now();
        while !(whole(h.state(), true) && finished(&h.state().decode)) {
            h.step();
            assert!(start.elapsed() < Duration::from_secs(900), "decoded");
            pace(&mut next);
        }
        let from = if record { "record" } else { "pass  " };
        for (kind, windows) in [
            (
                "pans ",
                (1..=n as i64)
                    .map(|k| first.start + 2 * k * w)
                    .collect::<Vec<_>>(),
            ),
            (
                "jumps",
                (0..n as i64)
                    .map(|k| t.length / 10 + k * (t.length * 8 / 10) / n as i64)
                    .collect(),
            ),
        ] {
            let (mut took, mut deriving, mut after) = (vec![], vec![], vec![]);
            for s in windows {
                h.state_mut().state.window = Window::At(s..s + w);
                let t0 = Instant::now();
                loop {
                    let f = Instant::now();
                    h.step();
                    let drawn = whole(h.state(), true);
                    match drawn {
                        false => deriving.push(f.elapsed()),
                        true => took.push(t0.elapsed()),
                    }
                    if drawn {
                        break;
                    }
                    assert!(t0.elapsed() < Duration::from_secs(900), "panned");
                    pace(&mut next);
                }
                for _ in 0..3 {
                    pace(&mut next);
                    let f = Instant::now();
                    h.step();
                    after.push(f.elapsed());
                }
            }
            println!("{kind} from the {from}: to drawn {}", quantiles(&mut took));
            println!("  frames while deriving: {}", quantiles(&mut deriving));
            println!("  frames once drawn:     {}", quantiles(&mut after));
        }
    }
}

/// Pictures of a view of the SWD fixture holding the record of the SWD, ADIv5 and MEM-AP preset,
/// as the demo's `--decode` opens it: nothing decoded; the preset added from the dialog, the
/// record in use; a transfer selected in a window from the record's checkpoint; SWD's turnaround
/// changed, its chain decoding without the record, the window provisional; and the same with
/// SWD's sessions, a transfer's label reading its group's count from the record.
///
///     TICKWAVE_SHOTS=DIR cargo test -p escapement-tickwave-egui --features decode --lib \
///         tests::record::shots -- --ignored
#[test]
#[ignore = "writes pictures where TICKWAVE_SHOTS says"]
fn shots() {
    let Some(dir) = std::env::var_os("TICKWAVE_SHOTS").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    let preset = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../decoders/recipes/swd.toml"),
    )
    .unwrap();
    let swd = fixture("identify-swd.tickwave");
    let window = 378_200_000..378_500_000;
    let shoot = |h: &mut Harness<'_, View>, name: &str| {
        h.run_steps(4);
        h.render().unwrap().save(dir.join(name)).unwrap();
    };
    let shown = |file: &[u8], recipe: &str| {
        let bytes: Arc<dyn Bytes> = Arc::new(Arc::<[u8]>::from(file));
        let rec = Recording::open(Arc::clone(&bytes), Cache::new(64 << 20)).unwrap();
        let lanes = ["SWCLK", "SWDIO"].map(|c| rec.channel(c).unwrap()).to_vec();
        let ctx = egui::Context::default();
        let opener = Arc::clone(&bytes);
        let viewer =
            Viewer::with_opener(&ctx, Box::new(move || Ok(Arc::clone(&opener))), 64 << 20).unwrap();
        Harness::builder()
            .with_size(egui::vec2(1400.0, 620.0))
            .wgpu()
            .build_ui_state(
                |ui, v: &mut View| {
                    let palette = palette();
                    ui.add(
                        Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                            .lanes(&v.lanes)
                            .decoded(&v.decode, &mut v.decoded)
                            .shelf(&mut v.shelf),
                    );
                    super::host_menu(ui, &v.decode, &mut v.decoded);
                },
                View {
                    viewer,
                    state: ViewState {
                        window: Window::At(0..523_583_100),
                        ..ViewState::default()
                    },
                    decode: decode(&ctx, bytes, recipe),
                    decoded: DecodeState::default(),
                    shelf: ShelfState::default(),
                    lanes,
                    plot: None,
                    empty_notes: None,
                    clicked_note: None,
                },
            )
    };
    let with = decoded(&swd, &preset, SPACING);
    let mut h = shown(&with, "");
    stepped(&mut h, "bound", |v| {
        matches!(v.decode.progress(), Progress::Running(_))
    });
    shoot(&mut h, "1-opened-nothing-decoded.png");
    super::add_from_list(&mut h, "SWD, ADIv5, MEM-AP, a stack");
    stepped(&mut h, "the preset from the record", |v| {
        lanes(&v.decode).len() == 3
    });
    shoot(&mut h, "2-preset-added-record-in-use.png");
    h.state_mut().state.window = Window::At(window.clone());
    stepped(&mut h, "a window from the record", settled);
    let id = {
        let g = h.state().decode.lock();
        let Phase::Running(r) = &g.phase else {
            panic!("running");
        };
        (r.source(0, &window).items.values())
            .find(|i| window.contains(&i.start))
            .map(|i| i.id)
            .unwrap()
    };
    h.state_mut().decoded.chosen.selected = Some((0, id));
    h.state_mut().shelf.show_item();
    shoot(&mut h, "3-window-from-the-record.png");
    super::set_in_form(&mut h, "SWD", &[("Turnaround cycles", "2")]);
    // Its dialog again, which says what the chain takes from the record now.
    super::open_form(&mut h, "SWD");
    shoot(&mut h, "4-setting-changed-chain-without-the-record.png");
    h.get_by_label("Cancel").click();
    let with = decoded(&swd, SESSIONS, SPACING);
    let mut h = shown(&with, SESSIONS);
    let inside = 380_300_000..380_500_000;
    h.state_mut().state.window = Window::At(inside.clone());
    stepped(&mut h, "a window inside the session", settled);
    let id = {
        let g = h.state().decode.lock();
        let Phase::Running(r) = &g.phase else {
            panic!("running");
        };
        (r.source(1, &inside).items.values())
            .find(|i| {
                i.id.kind == escapement_tickwave_decoders::sessions::TRANSFER
                    && inside.contains(&i.start)
            })
            .map(|i| i.id)
            .unwrap()
    };
    h.state_mut().decoded.chosen.selected = Some((1, id));
    shoot(&mut h, "5-sessions-closed-from-the-record.png");
}

/// SWD alone, its chain's record as `tickwave decode --record` writes it: at its default spacing
/// the record's overview of this sparse capture is one bucket, holding all 175 transfers.
const WIRE: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#;

/// ADIv5 added at run time leaves the record's checkpoints not SWD's chain's, and its overview
/// counts a window: each of its buckets the window cuts for its share. A window of the first read,
/// at a plot 257 points wide, derives, as egui's worker asks it, and each lane draws its items.
#[test]
fn after_an_analysis_is_added_a_narrow_window_derives_from_the_records_overview() {
    use escapement_tickwave_present::decoding::Change;
    let file = decoded(
        &fixture("identify-swd.tickwave"),
        WIRE,
        Options::default().spacing,
    );
    let mut r = bound(&file, WIRE);
    let ask = |r: &mut Running, window: Range<i64>| {
        let asked = crate::decode::Asked {
            window: window.clone(),
            width: 257.0,
            per_second: 1e9,
        };
        r.ask(&asked).unwrap();
        for _ in 0..10_000 {
            let ran = r.host.step().unwrap();
            r.after_step();
            if !ran {
                break;
            }
        }
        r.ask(&asked).unwrap();
    };
    ask(&mut r, 377_000_000..377_150_000);
    assert_eq!(r.skipped[0], None, "derived from the record's checkpoints");
    let mut recipe = Recipe::parse(WIRE).unwrap();
    let mut refused = None;
    let added = Recipe::parse(&format!(
        "{WIRE}\n[[decode]]\nid = \"adi\"\ndecoder = \"adiv5\"\nversion = 1\ninputs = {{ transfers = {{ analysis = \"swd\" }} }}\n"
    ))
    .unwrap();
    let adi = Recipe {
        analyses: added.analyses[1..].to_vec(),
    };
    r.apply(Change::Add(adi), &mut recipe, &mut refused, &registry());
    assert_eq!(refused, None);
    for window in [377_090_000..377_110_000, 377_000_000..377_150_000] {
        ask(&mut r, window.clone());
        assert_eq!(r.skipped[0], None, "{window:?}");
        let items: Vec<usize> = (0..2).map(|k| r.source(k, &window).items.len()).collect();
        assert!(items.iter().all(|&n| n > 0), "{window:?}: {items:?}");
    }
}

/// Each lane takes a new window's chain once its own run is ready: SWD's before MEM-AP's, and
/// MEM-AP draws what it drew over the window until its own run is. Settled, each lane draws what a
/// window asked alone draws.
#[test]
fn each_lane_takes_a_new_windows_chain_once_its_own_run_is_ready() {
    use crate::decode::Asked;
    use std::collections::BTreeSet;
    let (file, read) = data_after_an_idle();
    let file = Arc::new(file);
    let open = move || -> Result<Arc<Recording>, crate::BindFailure> {
        Ok(Arc::new(Recording::open(
            Arc::clone(&file) as Arc<dyn Bytes>,
            Cache::new(64 << 20),
        )?))
    };
    let recipe = Recipe::parse(MEM).unwrap();
    let bind = || Running::bind(&open, &registry(), &recipe, &DecodeOptions::default()).unwrap();
    let run = |r: &mut Running| {
        while r.host.step().unwrap() {
            r.after_step();
        }
        r.after_step();
    };
    let asked = |window: Range<i64>| Asked {
        window,
        width: 1000.0,
        per_second: 1e9,
    };
    // 100 µs, the chain derived for it (a width either side) ending with the read; and one a window
    // and a half before it, whose chain meets it.
    let next = read - 200_000..read - 100_000;
    let first = next.start - 150_000..next.end - 150_000;
    let ids = |r: &Running, k: usize| -> BTreeSet<Id> {
        let src = r.source(k, &next);
        (src.items.values())
            .filter(|i| i.start < next.end && i.end.is_none_or(|e| e > next.start))
            .map(|i| i.id)
            .collect()
    };
    let mut r = bind();
    run(&mut r);
    r.ask(&asked(first)).unwrap();
    run(&mut r);
    let before: Vec<BTreeSet<Id>> = (0..r.lanes.len()).map(|k| ids(&r, k)).collect();
    assert!(
        !before[2].is_empty(),
        "MEM-AP draws some of the next window from the first's chain"
    );
    r.ask(&asked(next.clone())).unwrap();
    assert!(
        r.deriving(0, &next) && r.deriving(2, &next),
        "a chain derives the next window"
    );
    let mut wire_first = false;
    loop {
        let did = r.host.step().unwrap();
        r.after_step();
        if !r.deriving(0, &next) && r.deriving(2, &next) {
            wire_first = true;
        }
        if r.deriving(2, &next) {
            assert_eq!(
                ids(&r, 2),
                before[2],
                "MEM-AP draws what it drew until its run is ready"
            );
        }
        if !did {
            break;
        }
    }
    assert!(
        wire_first,
        "SWD drew the next window while MEM-AP's run wasn't ready"
    );
    assert!(!r.deriving(2, &next));
    let mut alone = bind();
    run(&mut alone);
    alone.ask(&asked(next.clone())).unwrap();
    run(&mut alone);
    for k in 0..r.lanes.len() {
        assert_eq!(ids(&r, k), ids(&alone, k), "{}", r.lanes[k].name);
    }
}

/// A window asked for while the one before is half taken: SWD, which took the one before, draws it
/// until it takes the newer one, as it would have drawn the newer one, never the window before
/// both again. Settled, each lane draws what the newer window asked alone draws.
#[test]
fn a_lane_keeps_the_chain_it_took_until_it_takes_a_newer_one() {
    use crate::decode::Asked;
    use std::collections::BTreeSet;
    let (file, read) = data_after_an_idle();
    let file = Arc::new(file);
    let open = move || -> Result<Arc<Recording>, crate::BindFailure> {
        Ok(Arc::new(Recording::open(
            Arc::clone(&file) as Arc<dyn Bytes>,
            Cache::new(64 << 20),
        )?))
    };
    let recipe = Recipe::parse(MEM).unwrap();
    let bind = || Running::bind(&open, &registry(), &recipe, &DecodeOptions::default()).unwrap();
    let run = |r: &mut Running| {
        while r.host.step().unwrap() {
            r.after_step();
        }
        r.after_step();
    };
    let asked = |window: Range<i64>| Asked {
        window,
        width: 1000.0,
        per_second: 1e9,
    };
    // Three windows of 100 µs, each a window and a half on from the one before. The chain derived
    // for the second (a width either side) ends with the read.
    let shifted = |w: &Range<i64>| w.start + 150_000..w.end + 150_000;
    let first = read - 350_000..read - 250_000;
    let (next, last) = (shifted(&first), shifted(&shifted(&first)));
    let ids = |r: &Running, k: usize, w: &Range<i64>| -> BTreeSet<Id> {
        (r.source(k, w).items.values())
            .filter(|i| i.start < w.end && i.end.is_none_or(|e| e > w.start))
            .map(|i| i.id)
            .collect()
    };
    let mut r = bind();
    run(&mut r);
    r.ask(&asked(first)).unwrap();
    run(&mut r);
    r.ask(&asked(next.clone())).unwrap();
    while r.deriving(0, &next) || !r.deriving(2, &next) {
        assert!(
            r.host.step().unwrap(),
            "SWD never took the next window alone"
        );
        r.after_step();
    }
    let took = ids(&r, 0, &last);
    assert!(!took.is_empty(), "the next window's chain meets the last");
    r.ask(&asked(last.clone())).unwrap();
    assert!(r.deriving(0, &last));
    assert_eq!(ids(&r, 0, &last), took, "SWD draws the chain it took");
    run(&mut r);
    let mut alone = bind();
    run(&mut alone);
    alone.ask(&asked(last.clone())).unwrap();
    run(&mut alone);
    for k in 0..r.lanes.len() {
        assert_eq!(
            ids(&r, k, &last),
            ids(&alone, k, &last),
            "{}",
            r.lanes[k].name
        );
    }
}

/// The line on the decode record, in the reader's words and the worker's, where a chain decodes by
/// its pass; none where the record gives every analysis whole. Worked from present's wording: a
/// recording with no record, its pass run to the end.
#[test]
fn a_decode_gives_its_record_line_where_the_record_does_not_give_every_analysis() {
    let ctx = egui::Context::default();
    let swd = fixture("identify-swd.tickwave");
    let bytes = |file: &[u8]| -> Arc<dyn Bytes> { Arc::new(Arc::<[u8]>::from(file)) };
    let none = decode_with(&ctx, bytes(&swd), None, SWD);
    until("decoded", || finished(&none));
    let line = none.record_line().expect("a pass decodes every analysis");
    assert_eq!(
        (line.said.as_str(), line.worker.as_str()),
        (
            "Decoded from the start, as the recording has no decode record",
            "decode record: none; decoded"
        )
    );
    let whole = decode_with(&ctx, bytes(&decoded(&swd, SWD, SPACING)), None, SWD);
    until("bound", || matches!(whole.progress(), Progress::Running(_)));
    assert_eq!(whole.record_line(), None);
}

/// A recording read moved or trimmed takes none of its decode record: the record holds the channels
/// as the file has them. SWCLK 5 earlier, or without its first 1,000 ticks, keeps the recording's
/// length, which the record is checked against. Read as it is, it takes the record.
#[test]
fn a_shaped_recording_takes_no_decode_record() {
    let file = Arc::new(decoded(&fixture("identify-swd.tickwave"), SWD, SPACING));
    let recipe = Recipe::parse(SWD).unwrap();
    let bind = |shape: Vec<ChannelShape>| {
        let file = Arc::clone(&file);
        let open: Opening = Box::new(move || {
            let rec = Recording::open(Arc::clone(&file) as Arc<dyn Bytes>, Cache::new(64 << 20))?;
            Ok(Arc::new(rec.shaped(&shape)?))
        });
        Running::bind(&*open, &registry(), &recipe, &DecodeOptions::default()).unwrap()
    };
    let read = bind(vec![]);
    assert!(matches!(read.record, Record::Read { .. }) && read.held(0));
    let length = read.recording.length();
    for (by, keep) in [(-5, None), (0, Some(1_000..length))] {
        let channel = 0;
        let shaped = bind(vec![ChannelShape { channel, by, keep }]);
        assert_eq!(shaped.recording.length(), length);
        assert!(!shaped.held(0) && shaped.lanes[0].overview.is_none());
        assert_eq!(
            shaped.recorded(0),
            "decode record: ignored, the recording is read with channels moved or trimmed, and its \
             decode record holds them as the file has them"
        );
    }
}
