//! A recording decoded on a worker: binding, the tally a zoomed-out track draws, the window chain
//! a zoomed-in one draws, letting go of the file and taking it again, and the widget over a
//! graph, on tickwave's own SWD capture.

mod card;
mod expected;
mod find;
mod hosted;
mod later;
mod lays;
mod notes;
mod pairs;
mod reads;
mod rows;
mod shelf;
mod table;
mod worker;
mod wrong;

use super::{finished, palette, until};
use crate::decode::{Asked, Decode, DecodeOptions, DecodeState, Phase, Progress, Running};
use crate::shelf::{List, ShelfState};
use crate::{Graph, ViewState, Viewer, Window};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use escapement_tickwave_decode::recipe::{self, Entry, Recipe};
use escapement_tickwave_decode::{Factory, Host, HostOptions, Span, Tick};
use escapement_tickwave_decode::{Setting, SettingId};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_view::{Cache, Recording};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/identify-swd.tickwave")
}

pub(super) const SWD: &str = r#"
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

/// `SWD` with a name wider than the graph's own gutter.
const LONG: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD on the debug port"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#;

fn open() -> Arc<Recording> {
    let file = std::fs::File::open(fixture()).unwrap();
    Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap())
}

/// Every item, kept.
const ALL: &[Span] = &[Span {
    start: Tick::MIN,
    end: Tick::MAX,
}];

/// Opens the recording at `path`, as a host's open function does.
fn opening(
    path: PathBuf,
) -> impl Fn() -> Result<Arc<Recording>, crate::BindFailure> + Send + Sync + 'static {
    move || {
        let file = std::fs::File::open(&path)?;
        Ok(Arc::new(Recording::open(
            Arc::new(file),
            Cache::new(64 << 20),
        )?))
    }
}

/// A decode of `recipe` over the fixture, through this crate's tests' registry.
pub(super) fn decoding(ctx: &egui::Context, recipe: &str) -> Decode {
    let recipe = Recipe::parse(recipe).unwrap();
    Decode::start(
        ctx,
        DecodeOptions::default(),
        registry(),
        recipe,
        opening(fixture()),
    )
}

/// A decode's view state with every decoder of `recipe` open.
pub(super) fn opened(recipe: &str) -> DecodeState {
    all_open(Recipe::parse(recipe).unwrap())
}

pub(super) fn all_open(recipe: Recipe) -> DecodeState {
    let mut state = DecodeState::default();
    state.open(recipe.analyses.into_iter().map(|a| a.id).collect());
    state
}

/// The top of the first row a graph's decode draws, with what the graph showed.
pub(super) fn first_row(shown: crate::Shown) -> (crate::Shown, f32) {
    let top = shown.layout.held.first().map_or(f32::NAN, |r| r.top());
    (shown, top)
}

/// The same recipe's analyses, every item kept, run to the end.
pub(super) fn kept() -> Host {
    let rec = open();
    let mut h = (Recipe::parse(SWD).unwrap())
        .bind(&registry(), &rec, ALL, HostOptions::default())
        .unwrap()
        .host;
    h.run_until(|_| false).unwrap();
    h
}

#[test]
fn a_decode_binds_on_its_worker_and_tallies_what_its_pass_keeps_none_of() {
    let ctx = egui::Context::default();
    let d = decoding(&ctx, SWD);
    until("the pass finishes", || finished(&d));
    let all = kept();
    let g = d.lock();
    let Phase::Running(r) = &g.phase else {
        panic!("running");
    };
    for l in &r.lanes {
        let want = all
            .store(all.index(r.host.name(l.id)).unwrap())
            .items()
            .len();
        assert!(want > 0);
        assert_eq!(l.tally.items(), want as u64, "{}", l.name);
        assert!(
            r.host.store(l.id).items().is_empty(),
            "the pass keeps nothing"
        );
    }
    let kept = r.host.kept(r.lanes[0].id).map(|k| k.bytes);
    drop(g);
    assert!(kept.is_some_and(|b| b > 0), "the pass keeps checkpoints");
    assert_eq!(Some(d.checkpoint_bytes()), kept);
}

#[test]
fn a_window_few_enough_items_to_draw_apart_is_derived_and_a_crowded_one_is_not() {
    let ctx = egui::Context::default();
    let d = decoding(&ctx, SWD);
    until("the pass finishes", || finished(&d));
    let all = kept();
    let swd = all.index("swd").unwrap();
    // A window around the first transfer, as the axis gives it: one tick a nanosecond.
    let first = all.store(swd).items().values().next().unwrap().start;
    let window = first - 20_000..first + 80_000;
    d.show(window.clone(), 800.0, 1e9);
    until("the window is drawn", || {
        let g = d.lock();
        matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.is_some())
    });
    let g = d.lock();
    let Phase::Running(r) = &g.phase else {
        panic!("running");
    };
    let chain = r.chains[0].drawn.as_ref().unwrap();
    assert!(chain.axis.start <= window.start && window.end <= chain.axis.end);
    let ours = r.host.window_run(chain.id, r.lanes[0].id).unwrap();
    let meets = |i: &&escapement_tickwave_decode::Item| {
        i.start < window.end && i.end.is_none_or(|e| e > window.start)
    };
    let got: Vec<_> = ours
        .store()
        .items()
        .values()
        .filter(meets)
        .map(|i| i.id)
        .collect();
    let want: Vec<_> = all
        .store(swd)
        .items()
        .values()
        .filter(meets)
        .map(|i| i.id)
        .collect();
    assert!(!want.is_empty());
    assert_eq!(
        got, want,
        "the window's items, as a pass keeping all of them holds them"
    );
    let density = chain.densities[0].as_ref().unwrap();
    assert_eq!(
        density.items(),
        ours.store().items().len() as u64,
        "the chain's density counts its store"
    );
    drop(g);
    // The whole recording at 80 points is too crowded to draw apart: no chain for it.
    d.show(0..i64::MAX / 4, 80.0, 1e9);
    until("the worker takes the window in", || {
        d.shown() == Some(0..i64::MAX / 4)
    });
    let g = d.lock();
    let Phase::Running(r) = &g.phase else {
        panic!("running");
    };
    assert!(
        r.chains[0].pending.is_none(),
        "no chain for a crowded window"
    );
}

/// Once it isn't busy, the worker has taken in the window last shown, and derived its items.
#[test]
fn a_decode_is_busy_until_it_has_the_window_shown() {
    let d = decoding(&egui::Context::default(), SWD);
    for k in 0..200 {
        let window = 376_700_000 + k * 1000..380_000_000;
        d.show(window.clone(), 800.0, 1e9);
        until("the window's decode", || !d.busy());
        assert_eq!(d.shown(), Some(window.clone()));
        let g = d.lock();
        let Phase::Running(r) = &g.phase else {
            panic!("running");
        };
        // The pass may have come there since, and have it derived once more, now exactly.
        let source = r.source(0, &window);
        assert!(!source.to_counts && !source.items.is_empty());
    }
}

/// Where no chain meets the window, the shelf reads what the tracks draw: nothing, not the forward
/// pass's store, which holds the items open at its frontier for a while.
#[test]
fn where_no_chain_meets_the_window_the_shelf_reads_nothing() {
    let open = opening(fixture());
    let recipe = Recipe::parse(SWD).unwrap();
    let mut r = Running::bind(&open, &registry(), &recipe, &DecodeOptions::default()).unwrap();
    let far = i64::MAX / 2..i64::MAX / 2 + 1;
    let mut held = 0;
    while r.host.step().unwrap() {
        for k in 0..r.lanes.len() {
            held += r.host.store(r.lanes[k].id).items().len();
            assert!(r.source(k, &far).store.items().is_empty());
        }
    }
    assert!(held > 0, "the forward stores held items along the way");
}

#[test]
fn a_released_decode_lets_go_and_a_reopened_one_starts_again() {
    let ctx = egui::Context::default();
    let d = decoding(&ctx, SWD);
    until("the pass finishes", || finished(&d));
    d.release();
    assert_eq!(d.progress(), Progress::Released);
    d.reopen().unwrap();
    until("the pass finishes again", || finished(&d));
}

/// Once the forward pass has finished, a lane drawn from its tally leaves nothing hatched as not
/// decoded yet, wherever the pass's last start frontier lies; and a window chain that has finished
/// counts every item its store holds, those anchored past its last frontier too, and leaves
/// nothing hatched either. On the fixture both frontiers stop at 389.45 ms, before the last
/// transfers, of a recording 523.58 ms long.
#[test]
fn a_finished_pass_or_window_is_decoded_to_its_end() {
    let ctx = egui::Context::default();
    let d = decoding(&ctx, SWD);
    until("the pass finishes", || finished(&d));
    let length = open().length();
    {
        let g = d.lock();
        let Phase::Running(r) = &g.phase else {
            panic!("running");
        };
        for (k, l) in r.lanes.iter().enumerate() {
            assert!(
                r.host.settled(l.id) < length,
                "the pass's frontier stops short"
            );
            assert_eq!(r.source(k, &(0..length)).settled, Tick::MAX, "{}", l.name);
        }
    }
    // To the recording's end, over a plot wide enough to draw its last transfers apart.
    let window = 389_400_000..length;
    d.show(window.clone(), 20_000.0, 1e9);
    until("the window is drawn", || {
        let g = d.lock();
        matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.as_ref()
            .is_some_and(|c| c.axis.start <= window.start && window.end <= c.axis.end))
    });
    let g = d.lock();
    let Phase::Running(r) = &g.phase else {
        panic!("running");
    };
    let c = r.chains[0].drawn.as_ref().unwrap();
    for (k, l) in r.lanes.iter().enumerate() {
        let run = r.host.window_run(c.id, l.id).unwrap();
        assert!(run.finished().is_some() && run.start_frontier() < length);
        let counted = c.densities[k].as_ref().unwrap().items();
        assert_eq!(
            counted,
            run.store().items().len() as u64,
            "{}: every item",
            l.name
        );
        assert_eq!(r.source(k, &window).settled, Tick::MAX, "{}", l.name);
    }
}

/// A table that doesn't bind is left out and named, the others decoding, and stays in the recipe.
#[test]
fn a_table_that_doesnt_bind_is_left_out_and_named() {
    let ctx = egui::Context::default();
    let lacking = "\n[[decode]]\nid = \"x\"\ndecoder = \"none\"\nversion = 1\ninputs = {}\n";
    let d = decoding(&ctx, &format!("{SWD}{lacking}"));
    let alone = decoding(&ctx, SWD);
    let lanes = |d: &Decode| {
        until("running", || matches!(d.progress(), Progress::Running(_)));
        match d.progress() {
            Progress::Running(lanes) => lanes.len(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(lanes(&d), lanes(&alone));
    assert_eq!((alone.left_out(), d.failure()), (None, None));
    let why = d.left_out().unwrap();
    assert!(why.contains("no decoder none"), "{why}");
    let kept = d.recipe().analyses.len();
    assert_eq!(kept, alone.recipe().analyses.len() + 1);
}

/// tickwave's own SWD under the name `test/swd`, as a module gives a decoder.
fn from_a_module() -> Entry {
    let swd = escapement_tickwave_decoders::swd::factory();
    let mut d = (**swd.definition()).clone();
    d.name = "test/swd".into();
    Entry::new("test/swd", Factory::by_input(d, move |_| swd.clone()))
}

/// A table left out for want of its decoder binds once a module gives it, and what reads it, the
/// analyses that ran staying in the recipe; the same decoders again bind nothing.
#[test]
fn a_table_left_out_binds_once_a_module_gives_its_decoder() {
    let ctx = egui::Context::default();
    let theirs = SWD.replace("decoder = \"swd\"", "decoder = \"test/swd\"");
    let theirs = theirs.replace("adiv5", "adiv5-of-none");
    let ours = "\n[[decode]]\nid = \"ours\"\ndecoder = \"swd\"\nversion = 1\n\
                inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
    let d = decoding(&ctx, &format!("{theirs}{ours}"));
    let running = |n: usize| {
        until(
            "running",
            || matches!(d.progress(), Progress::Running(lanes) if lanes.len() == n),
        );
    };
    running(1);
    let why = d.left_out().unwrap();
    assert!(why.contains("no module loaded here has it"), "{why}");
    let recipe = d.recipe();
    let mut state = DecodeState::default();
    let mut with = registry();
    with.decoders.push(from_a_module());
    d.set_registry(&mut state, with.clone());
    running(2);
    assert_eq!(d.recipe(), recipe);
    let why = d.left_out().unwrap();
    assert!(!why.contains("test/swd"), "{why}");
    d.set_registry(&mut state, with);
    let on = matches!(d.progress(), Progress::Running(_));
    assert!(on, "the same decoders bind nothing again");
}

#[test]
fn a_bind_that_fails_shows_in_progress() {
    let ctx = egui::Context::default();
    let recipe = Recipe::parse(SWD).unwrap();
    let options = DecodeOptions::default();
    let d = Decode::start(&ctx, options, registry(), recipe, || {
        Err("the file is gone".to_owned().into())
    });
    until("refused", || matches!(d.progress(), Progress::Refused(_)));
    let Progress::Refused(why) = d.progress() else {
        unreachable!()
    };
    assert_eq!(why, "the file is gone");
}

struct View {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    shelf: ShelfState,
    lanes: Vec<usize>,
    /// It draws the foot and the shelf.
    shelved: bool,
    /// What `Graph::shown` read from the decoded graph's response last frame: the gutter it drew,
    /// and its decoders' rows.
    shown: Option<(f32, Vec<egui::Rect>)>,
}

/// The decoded graph draws the decoders' rows among its own, answers `Graph::shown`, and keeps its
/// names' column as wide whatever a name takes, with the foot under it or none. With the foot, a
/// decoder's name is a button that opens its dialog; with the rows alone, plain text.
#[test]
fn the_decoded_graph_draws_its_decoders_among_its_rows() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    let rec = open();
    let lanes = vec![rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()];
    let all = kept();
    let first = all
        .store(all.index("swd").unwrap())
        .items()
        .values()
        .next()
        .unwrap()
        .start;
    let mut stood = vec![];
    for shelved in [false, true] {
        let mut h = Harness::builder()
            .with_size(egui::vec2(1000.0, 600.0))
            .build_ui_state(
                |ui, v: &mut View| {
                    let palette = palette();
                    let graph = Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                        .lanes(&v.lanes)
                        .decoded(&v.decode, &mut v.decoded);
                    let r = ui.add(match v.shelved {
                        true => graph.shelf(&mut v.shelf),
                        false => graph,
                    });
                    v.shown = Graph::shown(&r).map(|s| {
                        assert!(s.layout.held.iter().all(|h| r.rect.contains_rect(*h)));
                        (s.plot.start - r.rect.left(), s.layout.held.clone())
                    });
                },
                {
                    let ctx = egui::Context::default();
                    View {
                        viewer: Viewer::open(&ctx, &fixture()).unwrap(),
                        state: ViewState {
                            window: Window::At(first - 20_000..first + 80_000),
                            ..ViewState::default()
                        },
                        decode: decoding(&ctx, LONG),
                        decoded: opened(LONG),
                        shelf: ShelfState::default(),
                        lanes: lanes.clone(),
                        shelved,
                        shown: None,
                    }
                },
            );
        let t = Instant::now();
        loop {
            h.step();
            let drawn = {
                let g = h.state().decode.lock();
                matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.is_some())
            };
            if drawn && finished(&h.state().decode) {
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(20), "drawn");
            std::thread::sleep(Duration::from_millis(2));
        }
        h.run_steps(3);
        let (column, rows) = (h.state().shown.clone()).expect("Graph::shown reads its response");
        assert_eq!(column, 232.0, "the names' column");
        assert!(rows.len() > 1, "SWD's rows inside the graph: {rows:?}");
        stood.push(rows);
        let foot = h.query_by_label("find").is_some();
        assert_eq!(foot, shelved, "a foot only where its host asks for one");
        let named = (h.query_all_by_label("SWD on the debug port"))
            .filter(|n| n.accesskit_node().role() == Role::Button)
            .count();
        assert_eq!(
            named,
            usize::from(shelved),
            "shelved {shelved}: the name's button"
        );
    }
    assert_eq!(
        stood[0], stood[1],
        "the rows stand where they do without a foot"
    );
}

struct Painting {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    lanes: Vec<usize>,
    painted: Option<Vec<String>>,
    /// The lanes' rects the graph drew last frame, and the plot across it.
    drawn: Vec<egui::Rect>,
    plot: Range<f32>,
}

/// The recording at `path` over `window`, `recipe` decoded over it and its analysis `analysis` drawn,
/// each role of `looks` in its colour, on the channels the decode paints or on `painted`.
fn painting(
    path: &Path,
    (recipe, analysis): (&str, &str),
    lanes: Vec<usize>,
    window: Range<i64>,
    looks: [(&'static str, egui::Color32); 2],
    painted: Option<Vec<String>>,
) -> Harness<'static, Painting> {
    let ctx = egui::Context::default();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1000.0, 600.0))
        .build_ui_state(
            move |ui, v: &mut Painting| {
                let mut palette = palette();
                for (name, colour) in looks {
                    let look = escapement_tickwave_view::roles::Host {
                        colour: Some(colour),
                        ..Default::default()
                    };
                    palette.roles.insert(name.into(), look);
                }
                let graph = Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                    .lanes(&v.lanes)
                    .decoded(&v.decode, &mut v.decoded);
                let r = match &v.painted {
                    Some(on) => ui.add(graph.painted(on)),
                    None => ui.add(graph),
                };
                if let Some(s) = Graph::shown(&r) {
                    (v.drawn, v.plot) = (s.layout.lanes, s.plot);
                }
            },
            Painting {
                viewer: Viewer::open(&ctx, path).unwrap(),
                state: ViewState {
                    window: Window::At(window),
                    ..ViewState::default()
                },
                decode: Decode::start(
                    &ctx,
                    DecodeOptions::default(),
                    registry(),
                    Recipe::parse(recipe).unwrap(),
                    opening(path.to_owned()),
                ),
                decoded: opened(recipe),
                lanes,
                painted,
                drawn: vec![],
                plot: 0.0..0.0,
            },
        );
    let t = Instant::now();
    loop {
        h.step();
        let drawn = {
            let g = h.state().decode.lock();
            let of = |r: &Running| r.lanes.iter().position(|l| r.host.name(l.id) == analysis);
            matches!(&g.phase, Phase::Running(r) if of(r).is_some_and(|k| r.chains[k].drawn.is_some()))
        };
        if drawn && finished(&h.state().decode) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "drawn");
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(3);
    h
}

/// The stretches of lane `k` that the graph drew in `colour`, along the plot: each a shape's part
/// that its clip shows.
fn drawn_in(h: &Harness<'_, Painting>, colour: egui::Color32, k: usize) -> Vec<Range<f32>> {
    let lane = h.state().drawn[k];
    (super::flat(&h.output().shapes).iter())
        .filter_map(|s| {
            let egui::Shape::Mesh(m) = &s.shape else {
                return None;
            };
            let lies = |v: &&egui::epaint::Vertex| v.color == colour && lane.contains(v.pos);
            let mut drawn = egui::Rect::NOTHING;
            (m.vertices.iter().filter(lies)).for_each(|v| drawn.extend_with(v.pos));
            let shown = drawn.intersect(s.clip_rect);
            (shown.width() > 0.0).then(|| shown.left()..shown.right())
        })
        .collect()
}

/// `SWD` after a clock on SWCLK, which paints nothing.
const CLOCK_FIRST: &str = r#"
[[decode]]
id = "clock"
decoder = "clock"
version = 1
inputs = { clock = "SWCLK" }

[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#;

/// A decoded graph paints the channels its decode paints by who drives each part of their
/// analysis's items: SWD's SWDIO, not ADIv5's, stacked on it, nor a clock's before it. A host's
/// channels take their place.
#[test]
fn the_decoded_graph_paints_swdio_by_who_drives_it_unless_the_host_names_other_channels() {
    const PROBE: egui::Color32 = egui::Color32::from_rgb(0, 0, 230);
    const TARGET: egui::Color32 = egui::Color32::from_rgb(230, 0, 0);
    let rec = open();
    let lanes = vec![rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()];
    let all = kept();
    let first = (all.store(all.index("swd").unwrap()).items().values().next())
        .unwrap()
        .start;
    let mut seen = vec![];
    let cases = [
        (SWD, None),
        (CLOCK_FIRST, None),
        (SWD, Some(vec!["SWCLK".to_owned()])),
        (SWD, Some(vec![])),
    ];
    for (recipe, painted) in cases {
        let window = first - 20_000..first + 80_000;
        let looks = [("probe", PROBE), ("target", TARGET)];
        let of = (recipe, "swd");
        let h = painting(&fixture(), of, lanes.clone(), window, looks, painted);
        assert_eq!(h.state().drawn.len(), 2);
        let painted = |k| [PROBE, TARGET].map(|c| !drawn_in(&h, c, k).is_empty());
        seen.push((painted(0), painted(1)));
    }
    let (both, none) = ([true, true], [false, false]);
    assert_eq!(
        seen,
        [(none, both), (none, both), (both, none), (none, none)],
        "SWCLK's and SWDIO's paint, by the probe and the target: by default, after a clock, on \
         SWCLK, on none"
    );
}

/// Zoomed out until its items are only counted, a wire who drives which would be told of draws in
/// neutral ink, never in one party's colour; a wire nobody is told of draws in its own.
#[test]
fn a_wire_whose_items_are_only_counted_draws_in_no_partys_colour() {
    const PROBE: egui::Color32 = egui::Color32::from_rgb(0, 0, 230);
    const TARGET: egui::Color32 = egui::Color32::from_rgb(230, 0, 0);
    let rec = open();
    let lanes = vec![rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()];
    let all = kept();
    let first = (all.store(all.index("swd").unwrap()).items().values().next())
        .unwrap()
        .start;
    let window = first - 20_000..first + 80_000;
    let looks = [("probe", PROBE), ("target", TARGET)];
    let mut h = painting(&fixture(), (SWD, "swd"), lanes, window, looks, None);
    let p = palette();
    let [own, neutral] = [p.trace.unwrap(), p.ink_2];
    let inks = |h: &Harness<'_, Painting>, k: usize| {
        [own, neutral, PROBE, TARGET].map(|c| !drawn_in(h, c, k).is_empty())
    };
    assert_eq!(inks(&h, 0), [true, false, false, false]);
    assert!(!inks(&h, 1)[1], "decoded, no part is neutral");
    h.state_mut().state.window = Window::At(0..i64::MAX / 4);
    let t = Instant::now();
    while h.state().decode.shown().is_none_or(|w| w.end < 1 << 40) || inks(&h, 1)[2] {
        assert!(t.elapsed() < Duration::from_secs(20), "zoomed out");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(3);
    assert_eq!(inks(&h, 0), [true, false, false, false]);
    assert_eq!(inks(&h, 1), [false, true, false, false]);
}

/// The decoders' I2C bus (testdata/decoders/README.md), and its channels SCL and SDA.
fn i2c_bus() -> (PathBuf, Vec<usize>) {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/decoders/i2c.tickwave");
    (path, vec![0, 1])
}

/// I2C's SDA is painted by who should drive it: in a read, the controller up to the address's last
/// bit, the device from its acknowledge to its byte's last bit, and the controller again to
/// acknowledge that.
#[test]
fn a_decoded_i2c_bus_paints_sda_by_who_drives_it() {
    const CONTROLLER: egui::Color32 = egui::Color32::from_rgb(0, 0, 230);
    const DEVICE: egui::Color32 = egui::Color32::from_rgb(230, 0, 0);
    const I2C: &str = r#"
[[decode]]
id = "i2c"
decoder = "i2c"
version = 1
inputs = { SCL = "SCL", SDA = "SDA" }
"#;
    let (path, lanes) = i2c_bus();
    let window = 78_000..126_000;
    let looks = [("controller", CONTROLLER), ("device", DEVICE)];
    let h = painting(&path, (I2C, "i2c"), lanes, window.clone(), looks, None);
    let plot = h.state().plot.clone();
    let x = |tick: i64| {
        let along = (tick - window.start) as f32 / (window.end - window.start) as f32;
        plot.start + along * (plot.end - plot.start)
    };
    // The window starts in the clock of the repeated START, which is the controller's too.
    let controller = [(window.start, 100_000), (122_500, 125_000)];
    let device = [(100_000, 122_500), (125_000, window.end)];
    for (colour, stretches) in [(CONTROLLER, controller), (DEVICE, device)] {
        let drawn = drawn_in(&h, colour, 1);
        assert_eq!(drawn.len(), 2, "{drawn:?}");
        for (at, (from, to)) in drawn.iter().zip(stretches) {
            let near = (at.start - x(from)).abs() < 1.5 && (at.end - x(to)).abs() < 1.5;
            assert!(near, "{at:?} for {from}..{to}");
        }
    }
    for colour in [CONTROLLER, DEVICE] {
        assert!(drawn_in(&h, colour, 0).is_empty(), "SCL");
    }
}

/// The bits of SWD writing SELECT, CSW and TAR, then reading DRW `reads` times, idle before and
/// after each, as `web/scripts/generate.ts`'s swd-long has them.
pub(super) fn swd_bits(reads: u32) -> Vec<bool> {
    swd_bits_with(reads, None, None)
}

/// `swd_bits`, the read numbered `fault` answered FAULT, and the one numbered `parity` with its
/// data's parity bit wrong.
pub(super) fn swd_bits_with(reads: u32, fault: Option<u32>, parity: Option<u32>) -> Vec<bool> {
    let mut bits = vec![false; 8];
    let mut put = |ap: bool, read: bool, addr: u32, data: u32, ack: u8, wrong: bool| {
        let (a2, a3) = (addr & 4 != 0, addr & 8 != 0);
        let parity = ap ^ read ^ a2 ^ a3;
        bits.extend([true, ap, read, a2, a3, parity, false, true, true]);
        bits.extend((0..3).map(|k| ack >> k & 1 == 1));
        if ack != 1 {
            bits.extend([true, false, false]);
            return;
        }
        if !read {
            bits.push(true);
        }
        bits.extend((0..32).map(|k| data >> k & 1 == 1));
        bits.push((data.count_ones() % 2 == 1) != wrong);
        if read {
            bits.push(true);
        }
        bits.extend([false, false]);
    };
    put(false, false, 0x8, 0, 1, false);
    put(true, false, 0x0, 0x2300_0012, 1, false);
    put(true, false, 0x4, 0x2000_0000, 1, false);
    for k in 0..reads {
        let ack = if fault == Some(k) { 4 } else { 1 };
        put(
            true,
            true,
            0xC,
            k.wrapping_mul(2_654_435_761),
            ack,
            parity == Some(k),
        );
    }
    bits.extend([false; 8]);
    bits
}

/// Ticks a nanosecond; SWD's clock at 4 MHz.
pub(super) const PERIOD: i64 = 250;
/// How much later the second wire carries the same bits.
const LATER: i64 = 4_000;

/// SWCLK and SWDIO carrying `swd_bits(4)` from tick 10, and CLK2 and DIO2 the same `LATER`.
fn two_wires() -> Vec<u8> {
    wires(false)
}

/// `two_wires` with CLK2 and DIO2 on a second source at 500 MHz, so each of their ticks is two of
/// the recording's.
fn two_sources() -> Vec<u8> {
    wires(true)
}

pub(super) fn wires(two_sources: bool) -> Vec<u8> {
    use escapement_tickwave_format::header::{
        Declaration, DeclaredChannel, DeclaredKind, Shaping, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_format::model::Ratio;
    use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let bits = swd_bits(4);
    let end = 10 + bits.len() as i64 * PERIOD + LATER + PERIOD;
    // A recording of several sources states each channel's kept span.
    let shaping = Shaping::default().with_kept(two_sources.then(|| (0, end).into()));
    let digital = |n: &str, source: u32| {
        DeclaredChannel::new(n.into(), DeclaredKind::digital(false))
            .with_source_name(n.to_lowercase())
            .with_source(source)
            .with_shaping(shaping.clone())
    };
    let second = u32::from(two_sources);
    let mut sources = vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)];
    if two_sources {
        let half = Ratio::integer(500_000_000).unwrap();
        sources.push(SourceHeader::new(SourceFormat::Other("u".into()), half));
    }
    let channels = vec![
        digital("SWCLK", 0),
        digital("SWDIO", 0),
        digital("CLK2", second),
        digital("DIO2", second),
    ];
    let declaration = Declaration::new(timebase, channels, sources).with_overview_shift(6);
    let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
    let mut file = w.take_output();
    let (mut edges, mut level, mut at) = (vec![], false, 10);
    for b in bits {
        if b != level {
            edges.extend([(at, 1), (at + LATER, 3)]);
            level = b;
        }
        for t in [at + PERIOD / 2, at + PERIOD] {
            edges.extend([(t, 0), (t + LATER, 2)]);
        }
        at += PERIOD;
    }
    edges.sort();
    for (t, c) in edges {
        w.edge(c, t).unwrap();
    }
    // On the recording's axis, where the second source's last tick is two of its ticks.
    let length = if two_sources { 2 * end } else { end };
    file.extend(w.take_output());
    file.extend(&w.finish(length, &[end; 4], Finish::default()).unwrap().tail);
    file
}

/// SWD on each of `two_wires`' wires.
const TWO: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "second"
decoder = "swd"
version = 1
inputs = { SWCLK = "CLK2", SWDIO = "DIO2" }
"#;

struct Two {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    shelf: ShelfState,
    lanes: Vec<usize>,
    /// What the graph drew last frame.
    shown: Option<crate::Shown>,
}

/// Where two analyses paint, each paints its own channel from its own items: the second wire's
/// data line by the second SWD, its target's stretches `LATER` than the first's.
#[test]
fn the_decoded_graph_paints_each_analysis_s_channels_from_its_own_items() {
    const TARGET: egui::Color32 = egui::Color32::from_rgb(230, 0, 0);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("two.tickwave");
    std::fs::write(&path, two_wires()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1000.0, 600.0))
        .build_ui_state(
            |ui, v: &mut Two| {
                let mut palette = palette();
                let look = escapement_tickwave_view::roles::Host {
                    colour: Some(TARGET),
                    ..Default::default()
                };
                palette.roles.insert("target".into(), look);
                let graph = Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                    .lanes(&v.lanes)
                    .decoded(&v.decode, &mut v.decoded);
                v.shown = Graph::shown(&ui.add(graph));
            },
            {
                let ctx = egui::Context::default();
                let recipe = Recipe::parse(TWO).unwrap();
                Two {
                    viewer: Viewer::open(&ctx, &path).unwrap(),
                    state: ViewState {
                        window: Window::At(0..40_000),
                        ..ViewState::default()
                    },
                    decode: Decode::start(
                        &ctx,
                        DecodeOptions::default(),
                        registry(),
                        recipe,
                        opening(path.clone()),
                    ),
                    decoded: opened(TWO),
                    shelf: ShelfState::default(),
                    lanes: vec![0, 1, 2, 3],
                    shown: None,
                }
            },
        );
    let t = Instant::now();
    loop {
        h.step();
        let drawn = {
            let g = h.state().decode.lock();
            matches!(&g.phase, Phase::Running(r) if r.chains.iter().all(|c| c.drawn.is_some()))
        };
        if drawn && finished(&h.state().decode) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "drawn");
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(3);
    let shown = h.state().shown.clone().expect("a frame drawn");
    // The leftmost of the target's vertices in each lane.
    let first = |lane: egui::Rect| {
        (super::flat(&h.output().shapes).iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Mesh(m) => Some(&m.vertices),
                _ => None,
            })
            .flatten()
            .filter(|v| v.color == TARGET && lane.contains(v.pos))
            .map(|v| v.pos.x)
            .reduce(f32::min)
    };
    let lanes = &shown.layout.lanes;
    let firsts = lanes.iter().map(|&l| first(l)).collect::<Vec<_>>();
    let per = (shown.plot.end - shown.plot.start) / (shown.window.end - shown.window.start) as f32;
    let (Some(a), Some(b)) = (firsts[1], firsts[3]) else {
        panic!("SWDIO and DIO2 both painted by the target: {firsts:?}");
    };
    assert_eq!((firsts[0], firsts[2]), (None, None), "{firsts:?}");
    assert!(
        (b - a - LATER as f32 * per).abs() < 2.0,
        "DIO2's target starts {LATER} ticks after SWDIO's, {} points: {a} and {b}",
        LATER as f32 * per
    );
}

/// The shelf times each analysis's items by its own source's map: the second SWD's first transfer,
/// at its source's ticks 6,010 to 17,510, two of the recording's ticks each, starts 12.020 µs in
/// and lasts 23.000 µs, where the first SWD's map would make it 6.010 µs for 11.500 µs. So for
/// the item selected and in the List's rows.
#[test]
fn the_shelf_times_each_analysis_s_items_by_its_own_map() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("two.tickwave");
    std::fs::write(&path, two_sources()).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(
            |ui, v: &mut Two| {
                let palette = palette();
                let graph = Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                    .lanes(&v.lanes)
                    .decoded(&v.decode, &mut v.decoded)
                    .shelf(&mut v.shelf);
                v.shown = Graph::shown(&ui.add(graph));
            },
            {
                let ctx = egui::Context::default();
                Two {
                    viewer: Viewer::open(&ctx, &path).unwrap(),
                    state: ViewState {
                        window: Window::At(0..2 * 40_000),
                        ..ViewState::default()
                    },
                    decode: Decode::start(
                        &ctx,
                        DecodeOptions::default(),
                        registry(),
                        Recipe::parse(TWO).unwrap(),
                        opening(path.clone()),
                    ),
                    decoded: DecodeState::default(),
                    shelf: ShelfState::default(),
                    lanes: vec![0, 1, 2, 3],
                    shown: None,
                }
            },
        );
    let t = Instant::now();
    loop {
        h.step();
        let drawn = {
            let g = h.state().decode.lock();
            matches!(&g.phase, Phase::Running(r) if r.chains.iter().all(|c| c.drawn.is_some()))
        };
        if drawn && finished(&h.state().decode) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "drawn");
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(3);
    let window = h.state().shown.clone().unwrap().window;
    let item = {
        let g = h.state().decode.lock();
        let Phase::Running(r) = &g.phase else {
            panic!("running")
        };
        r.source(1, &window).items.values().next().unwrap().clone()
    };
    assert_eq!((item.start, item.end), (6_010, Some(17_510)), "the item");
    let (own, first) = ("12.020\u{a0}µs", "6.010\u{a0}µs");
    let long = ["23.000\u{a0}µs", "11.500\u{a0}µs"];
    h.state_mut().decoded.chosen.selected = Some((1, item.id));
    h.state_mut().shelf.show_item();
    h.run_steps(3);
    let shown = |h: &Harness<'_, Two>, label: &str| h.query_by_label(label).is_some();
    assert_eq!(
        [own, long[0], first, long[1]].map(|says| shown(&h, says)),
        [true, true, false, false],
        "the selected item's time, by the item's own map and by the first analysis's"
    );
    h.state_mut()
        .shelf
        .open(Some(List::Decoder("second".to_owned())));
    let row = |h: &Harness<'_, Two>, time: &str| {
        use egui_kittest::kittest::NodeT;
        (h.query_all_by_label_contains(time))
            .filter_map(|n| n.accesskit_node().label())
            .any(|l| l.starts_with(time))
    };
    let t = Instant::now();
    while !row(&h, own) && !row(&h, first) {
        assert!(t.elapsed() < Duration::from_secs(20), "the List's rows");
        h.step();
    }
    assert_eq!(
        (row(&h, own), row(&h, first)),
        (true, false),
        "a List row's time, by the item's own map and by the first analysis's"
    );
}

/// SWD with the id `wire` and the label `SWD`.
const LABELLED: &str = r#"
[[decode]]
id = "wire"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#;

struct Citing {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    shelf: ShelfState,
    lanes: Vec<usize>,
}

/// An item is cited by its analysis's id, as the recipe names it, not by the label its track
/// shows: in the menu its card asks the host for, and in its text.
#[test]
fn an_analysis_labelled_apart_from_its_id_is_cited_by_its_id() {
    use egui_kittest::kittest::Queryable;
    let rec = open();
    let all = kept();
    let swd = all.index("swd").unwrap();
    let item = (all.store(swd).items().values())
        .find(|i| i.id.kind == escapement_tickwave_decoders::swd::TRANSFER && i.end.is_some())
        .unwrap();
    let cite = escapement_tickwave_decode::citation("wire", &all.definition(swd).schema, &item.id);
    let mut decoded = DecodeState::default();
    decoded.chosen.selected = Some((0, item.id));
    let mut shelf = ShelfState::default();
    shelf.show_item();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 700.0))
        .build_ui_state(
            |ui, v: &mut Citing| {
                let palette = palette();
                ui.add(
                    Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                        .lanes(&v.lanes)
                        .motion(false)
                        .decoded(&v.decode, &mut v.decoded)
                        .shelf(&mut v.shelf),
                );
            },
            {
                let ctx = egui::Context::default();
                Citing {
                    viewer: Viewer::open(&ctx, &fixture()).unwrap(),
                    state: ViewState {
                        window: Window::At(item.start - 20_000..item.end.unwrap() + 20_000),
                        ..ViewState::default()
                    },
                    decode: decoding(&ctx, LABELLED),
                    decoded,
                    shelf,
                    lanes: vec![rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()],
                }
            },
        );
    let t = Instant::now();
    loop {
        h.step();
        let drawn = {
            let g = h.state().decode.lock();
            matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.is_some())
        };
        if drawn && finished(&h.state().decode) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "drawn");
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(3);
    assert!(cite.starts_with("wire/transfer/"), "{cite}");
    assert!(
        h.query_by_label_contains("SWD/").is_none(),
        "cited by its label"
    );
    let heading = (h.get_by_role(egui::accesskit::Role::Heading)).rect();
    h.hover_at(heading.center());
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: heading.center(),
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.step();
    let menu = h.state_mut().decoded.take_menu().expect("asked for");
    assert_eq!(menu.item.citation, cite);
    let export = h.state().decoded.item_text().unwrap();
    assert!(export.text.lines().any(|l| l == cite), "{}", export.text);
    assert!(!export.text.contains("SWD/"), "{}", export.text);
    assert_eq!(
        export.filename, "wire-item.txt",
        "named by its id, not its label"
    );
}

/// Pictures of the decoded graph: SWD and ADIv5 under SWCLK and SWDIO, zoomed in to the first
/// transfer, the shelf showing it selected beside SWD's list, then SWD's decoder dialog.
///
///     TICKWAVE_SHOTS=DIR cargo test -p escapement-tickwave-egui --features decode --lib \
///         tests::decode::shots -- --ignored
#[test]
#[ignore = "writes pictures where TICKWAVE_SHOTS says"]
fn shots() {
    let Some(dir) = std::env::var_os("TICKWAVE_SHOTS").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    let rec = open();
    let lanes = vec![rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()];
    let all = kept();
    let swd = all.store(all.index("swd").unwrap());
    let first = swd.items().values().next().unwrap();
    let (start, id) = (first.start, first.id);
    let ctx = egui::Context::default();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 800.0))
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
            },
            View {
                viewer: Viewer::open(&ctx, &fixture()).unwrap(),
                state: ViewState {
                    window: Window::At(start - 5_000..start + 45_000),
                    ..ViewState::default()
                },
                decode: decoding(&ctx, SWD),
                decoded: opened(SWD),
                shelf: ShelfState::default(),
                lanes,
                shelved: true,
                shown: None,
            },
        );
    let t = Instant::now();
    loop {
        h.step();
        let drawn = {
            let g = h.state().decode.lock();
            matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.is_some())
        };
        if drawn && finished(&h.state().decode) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "drawn");
        std::thread::sleep(Duration::from_millis(2));
    }
    // Asked for at the first frame, ahead of the pass: derived again exact once the pass is past.
    let t = Instant::now();
    loop {
        h.step();
        let exact = {
            let g = h.state().decode.lock();
            matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.as_ref().is_some_and(|c| !c.provisional))
        };
        if exact {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "exact");
        std::thread::sleep(Duration::from_millis(2));
    }
    h.state_mut().decoded.chosen.selected = Some((0, id));
    h.state_mut()
        .shelf
        .open(Some(List::Decoder("swd".to_owned())));
    h.state_mut().shelf.show_item();
    h.run_steps(8);
    h.render()
        .unwrap()
        .save(dir.join("decoded-swd.png"))
        .unwrap();
    super::open_form(&mut h, "SWD");
    h.run_steps(4);
    h.render()
        .unwrap()
        .save(dir.join("decoder-dialog.png"))
        .unwrap();
}

/// The recording and recipe `TICKWAVE_DECODE_REC` and `TICKWAVE_DECODE_RECIPE` name, else the
/// SWD fixture: its path, the first analysis's channels, its length, its ticks a microsecond, and
/// a bind function over it.
struct Real {
    path: PathBuf,
    lanes: Vec<usize>,
    length: i64,
    per_us: f64,
    recipe: &'static str,
}

impl Real {
    fn open() -> Self {
        let path = std::env::var_os("TICKWAVE_DECODE_REC").map_or_else(fixture, PathBuf::from);
        let recipe: &'static str = match std::env::var_os("TICKWAVE_DECODE_RECIPE") {
            Some(f) => Box::leak(std::fs::read_to_string(f).unwrap().into_boxed_str()),
            None => SWD,
        };
        let file = std::fs::File::open(&path).unwrap();
        let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap());
        let r = Recipe::parse(recipe).unwrap();
        let lanes: Vec<usize> = (r.analyses[0].inputs.iter())
            .filter_map(|(_, i)| match i {
                recipe::Input::Channel(c) => rec.channel(c),
                recipe::Input::Analysis(_) => None,
            })
            .collect();
        Self {
            path,
            lanes,
            length: rec.length(),
            per_us: rec.timebase().num() as f64 / rec.timebase().den() as f64 / 1e6,
            recipe,
        }
    }

    fn start(&self, ctx: &egui::Context) -> Decode {
        let recipe = Recipe::parse(self.recipe).unwrap();
        let open = opening(self.path.clone());
        Decode::start(ctx, DecodeOptions::default(), registry(), recipe, open)
    }

    fn us(&self, n: f64) -> i64 {
        (n * self.per_us) as i64
    }
}

fn cpu_cap() {
    let cap = std::fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_max_freq");
    println!(
        "CPU clock cap: {} kHz",
        cap.as_deref().unwrap_or("unknown").trim()
    );
}

fn quantiles(v: &mut [Duration]) -> String {
    v.sort_unstable();
    let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize].as_secs_f64() * 1e3;
    format!(
        "n {}  p50 {:.2}  p99 {:.2}  max {:.2} ms",
        v.len(),
        at(0.5),
        at(0.99),
        at(1.0)
    )
}

/// Where the first item `tally` counted at or after axis tick `from`, before `to`, starts.
fn first_after(tally: &crate::track::Density, from: i64, to: i64) -> Option<i64> {
    if tally.count(from, to, 0.0).0 == 0 {
        return None;
    }
    let (mut lo, mut hi) = (from + 1, to);
    while lo < hi {
        let m = lo + (hi - lo) / 2;
        if tally.count(from, m, 0.0).0 > 0 {
            hi = m;
        } else {
            lo = m + 1;
        }
    }
    Some(lo - 1)
}

/// Sleeps to the next 60 Hz frame after `next`, or starts the count again where a frame overran.
fn pace(next: &mut Instant) {
    *next += Duration::from_nanos(16_666_667);
    match next.checked_duration_since(Instant::now()) {
        Some(w) => std::thread::sleep(w),
        None => *next = Instant::now(),
    }
}

/// Frames of the decoded graph (the graph, its tracks and SWD's list under them, laid out and
/// tessellated) timed at 60 Hz while the forward pass runs and once it has finished, at four zooms:
/// the whole recording, a few transfers, a transfer's bits, and the widest window from the middle
/// whose first track still draws boxes. That last is timed again with the pointer resting on a box,
/// its hover text shown, and a few transfers with the first analysis's dialog open. Run it under
/// `taskset -c 0` for one core, the worker and the query thread then sharing it with the frames.
/// With `TICKWAVE_DECODE_REC` and `TICKWAVE_DECODE_RECIPE` set, on that recording and recipe file;
/// else on the SWD fixture. With `TICKWAVE_DECODE_UNPAINTED` set, the graph paints no channel by
/// who drives it (`.painted(&[])`): the default paint's share of a frame.
///
///     TICKWAVE_DECODE_REC=REC TICKWAVE_DECODE_RECIPE=crates/decoders/recipes/swd.toml \
///         taskset -c 0 cargo test --release -p escapement-tickwave-egui --features decode --lib \
///         tests::decode::frame_times -- --ignored --nocapture
#[test]
#[ignore = "prints wall-clock frame times"]
fn frame_times() {
    use crate::Palette;
    let real = Real::open();
    let (length, mid) = (real.length, real.length / 2);
    let mut zooms = vec![
        ("whole", 0..length),
        ("transfers", mid..mid + real.us(400.0)),
        ("bits", mid..mid + real.us(20.0)),
    ];
    let palette = Palette::from_visuals(&egui::Visuals::dark());
    let unpainted = std::env::var_os("TICKWAVE_DECODE_UNPAINTED").is_some();
    println!(
        "decoded paint: {}",
        ["by default", "none"][usize::from(unpainted)]
    );
    cpu_cap();
    let mut k = 0;
    while k < zooms.len() {
        let (name, window) = zooms[k].clone();
        k += 1;
        let ctx = egui::Context::default();
        let viewer = Viewer::open(&ctx, &real.path).unwrap();
        let decode = real.start(&ctx);
        let mut state = ViewState {
            window: Window::At(window.clone()),
            ..ViewState::default()
        };
        let mut decoded = DecodeState::default();
        let mut shelf = ShelfState::default();
        shelf.open(Some(List::Decoder("swd".to_owned())));
        let input = |events: Vec<egui::Event>| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1920.0, 1000.0),
            )),
            events,
            ..egui::RawInput::default()
        };
        // Where the plot lies across the graph, and the top of its first track.
        let drawn = std::cell::Cell::new((0.0f32, 0.0f32, 0.0f32));
        let mut frame =
            |events: Vec<egui::Event>, state: &mut ViewState, decoded: &mut DecodeState| {
                let t = Instant::now();
                let out = ctx.run_ui(input(events), |ui| {
                    let graph = Graph::lanes_only(&viewer, state, &palette)
                        .lanes(&real.lanes)
                        .decoded(&decode, decoded)
                        .shelf(&mut shelf);
                    let r = match unpainted {
                        true => ui.add(graph.painted(&[])),
                        false => ui.add(graph),
                    };
                    if let Some(s) = Graph::shown(&r) {
                        let (s, top) = first_row(s);
                        drawn.set((s.plot.start, s.plot.end, top));
                    }
                });
                let hover = (out.shapes.iter()).any(|c| match &c.shape {
                    egui::Shape::Text(t) => t.galley.text().contains(" for "),
                    _ => false,
                });
                let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
                (t.elapsed(), hover)
            };
        let (mut running, mut done) = (vec![], vec![]);
        let started = Instant::now();
        let mut next = Instant::now();
        let mut after = 0;
        while after < 120 && started.elapsed() < Duration::from_secs(300) {
            let (took, _) = frame(vec![], &mut state, &mut decoded);
            if finished(&decode) {
                done.push(took);
                after += 1;
            } else {
                running.push(took);
            }
            pace(&mut next);
        }
        let pass = started.elapsed().as_secs_f64() - after as f64 / 60.0;
        // From the whole recording's tally, the widest window from the first item after the
        // middle that still draws boxes on the first track.
        if name == "whole" {
            let (left, right, _) = drawn.get();
            let width = right - left;
            let g = decode.lock();
            if let Phase::Running(r) = &g.phase
                && let Some(from) = first_after(&r.lanes[0].tally, mid, length)
            {
                let tally = &r.lanes[0].tally;
                let (mut lo, mut hi) = (from + 1, length);
                while lo < hi {
                    let m = lo + (hi - lo + 1) / 2;
                    if tally.crowded(&(from..m), width) {
                        hi = m - 1;
                    } else {
                        lo = m;
                    }
                }
                let (count, _) = tally.count(from, lo, 0.0);
                println!("crowded: {count} items over {width:.0} points");
                zooms.push(("crowded", from..lo));
            }
        }
        // The pointer resting on a box of the first track, after the pass: the hover's cost.
        let mut pointed = vec![];
        let mut shown = 0;
        if name == "crowded" {
            let at = {
                let g = decode.lock();
                let Phase::Running(r) = &g.phase else {
                    unreachable!("decoding");
                };
                let src = r.source(0, &window);
                let map = r.lanes[0].map;
                // The longest item starting in the window (not in the decoded wings) in a row of
                // one lane, whose lane is then known.
                let (_, rows) = r.lanes[0].schema.layout();
                let lane = |i: &escapement_tickwave_decode::Item| {
                    let l = rows.get(usize::from(i.id.kind.0))?;
                    (l.len() == 1).then_some(l.start)
                };
                let item = (src.items.values())
                    .filter(|i| lane(i).is_some() && i.end.is_some())
                    .filter(|i| window.contains(&map.axis_saturating(i.start)))
                    .max_by_key(|i| i.end.unwrap() - i.start)
                    .expect("an item in the window");
                // The middle of the part the window shows.
                let a = map.axis_saturating(item.start).max(window.start);
                let b = map.axis_saturating(item.end.unwrap()).min(window.end);
                let middle = a + (b - a) / 2;
                let (left, right, top) = drawn.get();
                let per = (window.end - window.start) as f32 / (right - left);
                let row = lane(item).unwrap() as f32;
                egui::pos2(
                    left + (middle - window.start) as f32 / per,
                    top + (row + 0.5) * crate::track::ROW,
                )
            };
            let mut events = vec![egui::Event::PointerMoved(at)];
            let mut next = Instant::now();
            for _ in 0..120 {
                let (took, hover) = frame(std::mem::take(&mut events), &mut state, &mut decoded);
                pointed.push(took);
                shown += usize::from(hover);
                pace(&mut next);
            }
        }
        // The first analysis's dialog open, after the pass: its form's share of a frame.
        let mut tabbed = vec![];
        if name == "transfers" {
            let first = match &decode.lock().phase {
                Phase::Running(r) => r.host.name(r.lanes[0].id).to_owned(),
                _ => unreachable!("the pass has finished"),
            };
            decoded.dialog.edit(&first, egui::Id::NULL);
            let mut next = Instant::now();
            for _ in 0..120 {
                tabbed.push(frame(vec![], &mut state, &mut decoded).0);
                pace(&mut next);
            }
            decoded.dialog = Default::default();
        }
        drop(decode);
        // The same graph alone, nothing decoded: the decode's own share of a frame.
        let mut plain = vec![];
        let mut next = Instant::now();
        for _ in 0..120 {
            let t = Instant::now();
            let out = ctx.run_ui(input(vec![]), |ui| {
                ui.add(Graph::lanes_only(&viewer, &mut state, &palette).lanes(&real.lanes));
            });
            let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
            plain.push(t.elapsed());
            pace(&mut next);
        }
        println!("{name}: pass about {pass:.1} s");
        if !running.is_empty() {
            println!("  while the pass runs: {}", quantiles(&mut running));
        }
        println!("  after it:           {}", quantiles(&mut done));
        if !pointed.is_empty() {
            println!(
                "  pointer on a box:   {} (hover text in {shown} frames)",
                quantiles(&mut pointed)
            );
        }
        if !tabbed.is_empty() {
            println!("  its dialog open:    {}", quantiles(&mut tabbed));
        }
        println!("  the graph alone:    {}", quantiles(&mut plain));
    }
}

/// Latency from a settings change through the decoder dialog to the first exact answer: the frame
/// that applies the change, then frames paced at 60 Hz until each chain draws the window exact,
/// and the frame that draws it. On `TICKWAVE_DECODE_REC` with `TICKWAVE_DECODE_RECIPE`, at the
/// window `TICKWAVE_DECODE_WINDOW` (`start..end`, axis ticks), the first change that takes the
/// recipe to `TICKWAVE_DECODE_CHANGED`'s.
#[test]
#[ignore = "prints wall-clock latencies"]
fn settings_change_latency() {
    use escapement_tickwave_present::decoding::Taking;
    let real = Real::open();
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} unset"));
    let (from, to) = var("TICKWAVE_DECODE_WINDOW")
        .split_once("..")
        .map(|(a, b)| (a.parse::<i64>().unwrap(), b.parse::<i64>().unwrap()))
        .expect("start..end");
    let window = from..to;
    let changed =
        Recipe::parse(&std::fs::read_to_string(var("TICKWAVE_DECODE_CHANGED")).unwrap()).unwrap();
    cpu_cap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1920.0, 900.0))
        .build_ui_state(
            |ui, v: &mut Stepped| {
                let palette = palette();
                v.ready = ready(v);
                let r = ui.add(
                    Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                        .lanes(&v.lanes)
                        .decoded(&v.decode, &mut v.decoded)
                        .shelf(&mut v.shelf),
                );
                v.drawn = Graph::shown(&r).map(|s| (s, 0.0));
            },
            {
                let ctx = egui::Context::default();
                Stepped {
                    viewer: Viewer::open(&ctx, &real.path).unwrap(),
                    state: ViewState {
                        window: Window::At(window.clone()),
                        ..ViewState::default()
                    },
                    decode: real.start(&ctx),
                    decoded: DecodeState::default(),
                    cursors: crate::Cursors::default(),
                    shelf: ShelfState::default(),
                    lanes: real.lanes.clone(),
                    drawn: None,
                    ready: false,
                }
            },
        );
    // Whether every chain draws `window` exact, and how far each wire analysis's pass has gone.
    let exact = |h: &Harness<'_, Stepped>| -> (bool, Vec<Tick>) {
        let g = h.state().decode.lock();
        let Phase::Running(r) = &g.phase else {
            return (false, vec![]);
        };
        let roots: Vec<usize> = (0..r.lanes.len())
            .filter(|&k| r.lanes[k].reads.is_none() && !r.summary_chain(k))
            .collect();
        let drawn = roots.iter().all(|&k| {
            r.chains[k].drawn.as_ref().is_some_and(|c| {
                !c.provisional && c.axis.start <= window.start && window.end <= c.axis.end
            })
        });
        let reached = roots
            .iter()
            .map(|&k| r.host.consumed(r.lanes[k].id))
            .collect();
        (drawn, reached)
    };
    let mut next = Instant::now();
    let t = Instant::now();
    while !(exact(&h).0 && h.state().ready) {
        assert!(t.elapsed() < Duration::from_secs(300), "drawn at the start");
        h.step();
        pace(&mut next);
    }
    let change = {
        let g = h.state().decode.lock();
        let Phase::Running(r) = &g.phase else {
            unreachable!("decoding");
        };
        let bound = Recipe::parse(real.recipe).unwrap();
        match r.recipe_changes(&bound, &changed) {
            Ok(Taking::Changes(c)) => c.into_iter().next().expect("a change"),
            other => panic!("not a change of settings: {other:?}"),
        }
    };
    println!("change: {change:?}");
    h.state_mut().decoded.dialog.change = Some(change);
    let t = Instant::now();
    h.step();
    let applied = t.elapsed();
    let mut frames = 1;
    let (mut first, mut reached) = (None, vec![]);
    while first.is_none() {
        assert!(
            t.elapsed() < Duration::from_secs(600),
            "exact after the change"
        );
        pace(&mut next);
        let (drawn, at) = exact(&h);
        if drawn {
            first = Some((t.elapsed(), frames));
            reached = at;
        }
        h.step();
        frames += 1;
    }
    let drew = t.elapsed();
    let (at, frames) = first.unwrap();
    println!(
        "applied in {:.1} ms; exact at {:.1} ms, {frames} frames after the change; drawn by {:.1} ms; \
         the pass then at {reached:?}, the window at {}",
        applied.as_secs_f64() * 1e3,
        at.as_secs_f64() * 1e3,
        drew.as_secs_f64() * 1e3,
        window.start,
    );
}

/// Latency from a press of the shelf's next to the first frame whose window, graph answer and
/// decoded window are all the new window's, frames paced at 60 Hz once the pass has finished.
/// Each press is on the last item starting in a window of a few transfers, so its next lies past
/// the window's edge. On the recording and recipe `frame_times` takes; run it under
/// `taskset -c 0` too.
#[test]
#[ignore = "prints wall-clock latencies"]
fn step_latency() {
    use egui_kittest::kittest::NodeT as _;
    let real = Real::open();
    let whole = 0..real.length;
    cpu_cap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1920.0, 600.0))
        .build_ui_state(
            |ui, v: &mut Stepped| {
                let palette = palette();
                v.ready = ready(v);
                let r = ui.add(
                    Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                        .lanes(&v.lanes)
                        .decoded(&v.decode, &mut v.decoded)
                        .shelf(&mut v.shelf),
                );
                v.drawn = Graph::shown(&r).map(|s| (s, 0.0));
            },
            {
                let ctx = egui::Context::default();
                Stepped {
                    viewer: Viewer::open(&ctx, &real.path).unwrap(),
                    state: ViewState {
                        window: Window::At(whole.clone()),
                        ..ViewState::default()
                    },
                    decode: real.start(&ctx),
                    decoded: DecodeState::default(),
                    cursors: crate::Cursors::default(),
                    shelf: ShelfState::default(),
                    lanes: real.lanes.clone(),
                    drawn: None,
                    ready: false,
                }
            },
        );
    // Whether the last frame drew `window` settled.
    let settled = |h: &Harness<'_, Stepped>, window: &Range<i64>| {
        let v = h.state();
        v.ready && v.drawn.as_ref().is_some_and(|(s, _)| s.window == *window)
    };
    let mut next = Instant::now();
    let t = Instant::now();
    while !finished(&h.state().decode) {
        assert!(t.elapsed() < Duration::from_secs(300), "the pass finished");
        h.step();
        pace(&mut next);
    }
    // A few transfers, from the first item after the middle.
    let from = {
        let g = h.state().decode.lock();
        let Phase::Running(r) = &g.phase else {
            unreachable!("decoding");
        };
        first_after(&r.lanes[0].tally, real.length / 2, real.length).expect("an item")
    };
    let window = from..from + real.us(400.0);
    h.state_mut().state.window = Window::At(window.clone());
    while !settled(&h, &window) {
        assert!(
            t.elapsed() < Duration::from_secs(300),
            "settled at the start"
        );
        h.step();
        pace(&mut next);
    }
    let (mut took, mut frames, mut stuck) = (vec![], vec![], 0);
    for _ in 0..30 {
        // The last item starting in the window: next steps past its edge, into the decoded wing.
        let Window::At(w) = h.state().state.window.clone() else {
            unreachable!("a window set by the test or the shelf");
        };
        let last = {
            let g = h.state().decode.lock();
            let Phase::Running(r) = &g.phase else {
                unreachable!("decoding");
            };
            let map = r.lanes[0].map;
            (r.source(0, &w).items.values())
                .filter(|i| (w.start..w.end).contains(&map.axis_saturating(i.start)))
                .max_by_key(|i| i.start)
                .map(|i| {
                    (
                        i.id,
                        r.lanes[0].schema.kind(i.id.kind).unwrap().name.to_string(),
                    )
                })
        };
        let Some((id, kind)) = last else {
            // Nothing decoded starts here: on to the next item after it.
            let from = {
                let g = h.state().decode.lock();
                let Phase::Running(r) = &g.phase else {
                    unreachable!("decoding");
                };
                first_after(&r.lanes[0].tally, w.end, real.length)
            };
            let Some(from) = from else { break };
            let on = from..from + (w.end - w.start);
            h.state_mut().state.window = Window::At(on.clone());
            while !settled(&h, &on) {
                h.step();
                pace(&mut next);
            }
            continue;
        };
        h.state_mut().decoded.chosen.selected = Some((0, id));
        h.step();
        pace(&mut next);
        let label = format!("next {kind} \u{25b8}");
        let Some(button) = h
            .query_by_label(&label)
            .filter(|b| !b.accesskit_node().is_disabled())
        else {
            // Its next lies past the decoded wing; step on from there.
            stuck += 1;
            let span = w.end - w.start;
            let on = Window::At(w.end..w.end + span);
            h.state_mut().state.window = on;
            while !matches!(&h.state().state.window, Window::At(x) if settled(&h, x)) {
                h.step();
                pace(&mut next);
            }
            continue;
        };
        button.click();
        let t = Instant::now();
        let mut n = 0;
        loop {
            h.step();
            n += 1;
            let now = h.state().state.window.clone();
            let Window::At(moved) = &now else {
                unreachable!("a window set by the shelf");
            };
            if *moved != w && settled(&h, moved) {
                took.push(t.elapsed());
                frames.push(n);
                break;
            }
            assert!(
                t.elapsed() < Duration::from_secs(10),
                "settled after a step"
            );
            pace(&mut next);
        }
        pace(&mut next);
    }
    assert!(!took.is_empty(), "a step that moved the window");
    frames.sort_unstable();
    println!(
        "next, to the picture settled: {} (frames: median {}, most {}); {stuck} items had no next decoded",
        quantiles(&mut took),
        frames[frames.len() / 2],
        frames[frames.len() - 1]
    );
}

/// Whether `v`'s window has its graph answer and its decoded window held, before the window a
/// shelf step asked for is set: a frame starting so draws the settled picture.
fn ready(v: &Stepped) -> bool {
    let Window::At(window) = &v.state.window else {
        return false;
    };
    if v.decoded.jumping() {
        return false;
    }
    let answered = (v.viewer.answer()).is_some_and(|a| a.window == *window) && !v.viewer.busy();
    let g = v.decode.lock();
    let decoded = matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.as_ref()
        .is_some_and(|c| c.axis.start <= window.start && window.end <= c.axis.end));
    answered && decoded
}

/// cJTAG over the decoders' synthetic recording, as `crates/decode-wasm`'s tests decode it.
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

/// A decoded graph over a recording of the test's, whose window the test sets.
struct Panned {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    lanes: Vec<usize>,
}

/// cJTAG's frames each meet the next, so they alternate between their row's two lanes: panned by
/// half a window at a time, each frame keeps the lane its track laid it on, frame after frame,
/// while it stays in the window.
#[test]
fn a_frame_keeps_its_lane_frame_after_frame_while_it_stays_in_the_window() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/decoders/cjtag.tickwave");
    let rec = Recording::open(
        Arc::new(std::fs::File::open(&path).unwrap()),
        Cache::new(1 << 20),
    )
    .unwrap();
    let lanes = vec![rec.channel("TCKC").unwrap(), rec.channel("TMSC").unwrap()];
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 700.0))
        .build_ui_state(
            |ui, v: &mut Panned| {
                let palette = palette();
                ui.add(
                    Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                        .lanes(&v.lanes)
                        .motion(false)
                        .decoded(&v.decode, &mut v.decoded),
                );
            },
            {
                let ctx = egui::Context::default();
                let recipe = Recipe::parse(CJTAG).unwrap();
                Panned {
                    viewer: Viewer::open(&ctx, &path).unwrap(),
                    state: ViewState {
                        window: Window::At(12_000..14_000),
                        ..ViewState::default()
                    },
                    decode: Decode::start(
                        &ctx,
                        DecodeOptions::default(),
                        registry(),
                        recipe,
                        opening(path.clone()),
                    ),
                    decoded: opened(CJTAG),
                    lanes,
                }
            },
        );
    // Each frame's lanes, as its track laid it frame after frame, by its id.
    let mut seen: std::collections::BTreeMap<escapement_tickwave_decode::Id, Vec<usize>> =
        Default::default();
    for pan in 0..7 {
        let window = 12_000 + pan * 1000..14_000 + pan * 1000;
        h.state_mut().state.window = Window::At(window.clone());
        let t = Instant::now();
        let mut settled = 0;
        while settled < 3 {
            h.step();
            let g = h.state().decode.lock();
            let Phase::Running(r) = &g.phase else {
                panic!("running");
            };
            let a = r.lanes[0].id;
            for (id, lane) in (h.state().decoded.kept(a).into_iter()).flat_map(|k| k.laid()) {
                let lanes = seen.entry(id).or_default();
                if lanes.last() != Some(&lane) {
                    lanes.push(lane);
                }
            }
            let ready = r.chains.iter().all(|c| c.pending.is_none()) && r.chains[0].drawn.is_some();
            drop(g);
            settled = if ready && finished(&h.state().decode) {
                settled + 1
            } else {
                0
            };
            assert!(t.elapsed() < Duration::from_secs(20), "drawn at {window:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let lanes: std::collections::BTreeSet<usize> = seen.values().flatten().copied().collect();
    assert_eq!(lanes.len(), 2, "both of the frames' lanes: {seen:?}");
    assert!(seen.len() > 10, "frames laid: {seen:?}");
    let moved: Vec<_> = seen.iter().filter(|(_, l)| l.len() > 1).collect();
    assert!(moved.is_empty(), "{moved:?}");
}

/// A decoded graph with its shelf under it, and where it last drew: the graph's `Shown`, and
/// the top of its first track.
struct Stepped {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    cursors: crate::Cursors,
    shelf: ShelfState,
    lanes: Vec<usize>,
    drawn: Option<(crate::Shown, f32)>,
    /// The last frame began with its window's answer and decoded window both held, so drew the
    /// settled picture.
    ready: bool,
}

/// SWCLK and SWDIO over `window`, decoded as SWD with the shelf under it, once the window's items
/// are drawn and the pass is done.
fn stepping(rec: &Recording, window: Range<i64>) -> Harness<'static, Stepped> {
    let lanes = vec![rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()];
    let mut h = Harness::builder()
        .with_size(egui::vec2(1040.0, 1100.0))
        .build_ui_state(
            |ui, v: &mut Stepped| {
                let palette = palette();
                let r = ui.add(
                    Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                        .lanes(&v.lanes)
                        .motion(false)
                        .cursors(&mut v.cursors)
                        .decoded(&v.decode, &mut v.decoded)
                        .shelf(&mut v.shelf),
                );
                v.drawn = Graph::shown(&r).map(first_row);
            },
            {
                let ctx = egui::Context::default();
                Stepped {
                    viewer: Viewer::open(&ctx, &fixture()).unwrap(),
                    state: ViewState {
                        window: Window::At(window),
                        ..ViewState::default()
                    },
                    decode: decoding(&ctx, SWD),
                    decoded: opened(SWD),
                    cursors: crate::Cursors::default(),
                    shelf: ShelfState::default(),
                    lanes,
                    drawn: None,
                    ready: false,
                }
            },
        );
    let t = Instant::now();
    loop {
        h.step();
        let drawn = {
            let g = h.state().decode.lock();
            matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.is_some())
        };
        if drawn && finished(&h.state().decode) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "drawn");
        std::thread::sleep(Duration::from_millis(2));
    }
    h
}

/// A decoded graph that eases, and where it last drew: the graph's `Shown`,
/// and the top of its first track.
struct Framed {
    viewer: Viewer,
    state: ViewState,
    traces: Vec<crate::TraceState>,
    lanes: Vec<usize>,
    decode: Decode,
    decoded: DecodeState,
    drawn: Option<(crate::Shown, f32)>,
}

/// SWDIO as a lane, and SWCLK as a trace where `traced`, else as a lane over it, over `window`,
/// decoded as SWD; once the window's items are drawn and the pass is done.
fn framed(window: Range<i64>, traced: bool) -> Harness<'static, Framed> {
    let ctx = egui::Context::default();
    let viewer = Viewer::open(&ctx, &fixture()).unwrap();
    let [clock, data] = viewer.recording(|r| ["SWCLK", "SWDIO"].map(|c| r.channel(c).unwrap()));
    let (traces, lanes) = match traced {
        true => (vec![crate::TraceState::new(clock)], vec![data]),
        false => (vec![], vec![clock, data]),
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        // A frame's time, so two clicks a few frames apart make a double click, and an ease runs.
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, v: &mut Framed| {
                let palette = palette();
                let graph = match v.traces.is_empty() {
                    true => Graph::lanes_only(&v.viewer, &mut v.state, &palette),
                    false => Graph::traces(&v.viewer, &mut v.state, &palette, &mut v.traces)
                        .height(400.0),
                };
                let r = ui.add(graph.lanes(&v.lanes).decoded(&v.decode, &mut v.decoded));
                v.drawn = Graph::shown(&r).map(first_row);
            },
            Framed {
                viewer,
                state: ViewState {
                    window: Window::At(window),
                    ..ViewState::default()
                },
                traces,
                lanes,
                decode: decoding(&ctx, SWD),
                decoded: opened(SWD),
                drawn: None,
            },
        );
    let t = Instant::now();
    loop {
        h.step();
        let drawn = {
            let g = h.state().decode.lock();
            matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.is_some())
        };
        if drawn && finished(&h.state().decode) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "drawn");
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(2);
    h
}

/// Two clicks at `p`, a frame apart, half a second after the last click anywhere: egui makes a
/// click within 0.3 s of the one before it a double or triple click, wherever that was.
fn double_click<S>(h: &mut Harness<'_, S>, p: egui::Pos2) {
    h.event(egui::Event::PointerMoved(p));
    h.run_steps(30);
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.step();
    }
}

/// A double click on a decoded item's box zooms to it, as the web view's does and as Zoom to it
/// does: the item in the middle with a quarter of its length either side, eased there. Its first
/// click selected it.
#[test]
fn a_double_click_on_a_decoded_item_zooms_to_it() {
    let all = kept();
    let transfers: Vec<_> = (all.store(all.index("swd").unwrap()).items().values())
        .filter(|i| i.id.kind == escapement_tickwave_decoders::swd::TRANSFER)
        .filter_map(|i| Some((i.start, i.end?, i.id)))
        .collect();
    let (start, end, cut) = transfers[3];
    // Ending halfway through the fourth transfer.
    let window = (start + end) / 2 - 100_000..(start + end) / 2;
    let mut h = framed(window.clone(), false);
    let (shown, top) = h.state().drawn.clone().unwrap();
    let per = (window.end - window.start) as f32 / (shown.plot.end - shown.plot.start);
    let x = shown.plot.start + ((start + window.end) / 2 - window.start) as f32 / per;
    double_click(&mut h, egui::pos2(x, top + 12.0));
    assert_eq!(h.state().decoded.chosen.selected, Some((0, cut)));
    let Window::At(to) = h.state().state.window.clone() else {
        panic!("zoomed: {:?}", h.state().state.window);
    };
    let (middle, quarter) = ((start + end) / 2, (end - start) * 3 / 4);
    assert!(
        (to.start - (middle - quarter)).abs() <= 1 && (to.end - (middle + quarter)).abs() <= 1,
        "{to:?} about {start}..{end}"
    );
    h.step();
    let eased = h.state().drawn.as_ref().unwrap().0.window.clone();
    assert!(eased != to && eased != window, "eased: {eased:?}");
    h.run_steps(20);
    assert_eq!(h.state().drawn.as_ref().unwrap().0.window, to);
}

/// A right click on a decoded item's box selects it and gives the host its menu, once, where the
/// pointer is; one off the items selects none.
#[test]
fn a_right_click_on_a_decoded_item_asks_for_its_menu() {
    let (id, item) = of_kind(escapement_tickwave_decoders::swd::TRANSFER).swap_remove(3);
    let (start, end) = (item.start, item.end);
    let window = start - 100_000..end + 100_000;
    let mut h = framed(window.clone(), false);
    let (shown, top) = h.state().drawn.clone().unwrap();
    let per = (window.end - window.start) as f32 / (shown.plot.end - shown.plot.start);
    let x = |tick: i64| shown.plot.start + (tick - window.start) as f32 / per;
    let on = egui::pos2(x((start + end) / 2), top + 12.0);
    super::right_click(&mut h, on);
    let menu = h.state_mut().decoded.take_menu().expect("its menu");
    assert_eq!(
        (menu.at, menu.item.start, menu.item.end),
        (on, start, Some(end))
    );
    let v = h.state();
    assert_eq!(v.decoded.chosen.selected, Some((0, id)));
    assert_eq!(v.decode.selected(&v.decoded).as_ref(), Some(&menu.item));
    assert_eq!(h.state_mut().decoded.take_menu(), None);
    super::right_click(&mut h, on);
    h.step();
    assert_eq!(h.state_mut().decoded.take_menu(), None, "a frame later");
    assert_eq!(h.state().drawn.as_ref().unwrap().0.window, window);
    h.state_mut().decoded.chosen.selected = None;
    super::right_click(&mut h, egui::pos2(shown.plot.start - 5.0, top + 12.0));
    assert_eq!(h.state_mut().decoded.take_menu(), None);
    assert_eq!(h.state().decoded.chosen.selected, None);
}

/// The decoders' rows take the plot's drags and clicks, but Tab from the plot goes on past them to a
/// control with a name, the first row's grip.
#[test]
fn the_tracks_are_no_tab_stop_of_their_own() {
    use egui_kittest::kittest::{NodeT as _, by};
    let mut h = framed(2_000_000..2_100_000, false);
    h.key_press(egui::Key::Tab);
    h.step();
    assert!(h.get_by_label_contains("Plot.").is_focused());
    h.key_press(egui::Key::Tab);
    h.step();
    let focused = h.query(by().predicate(|n| n.is_focused()));
    let label = focused.map(|n| n.accesskit_node().label());
    assert_eq!(label, Some(Some("Move SWD".to_owned())));
}

/// With a decoded item selected, a double click on a trace's scale gives it its default, the whole
/// recording's, and one on a row's height handle gives the row its own: neither zooms to the item
/// nor moves the window.
#[test]
fn a_double_click_on_a_scale_or_a_handle_zooms_to_no_item() {
    let all = kept();
    let (start, end) = (all.store(all.index("swd").unwrap()).items().values())
        .filter(|i| i.id.kind == escapement_tickwave_decoders::swd::TRANSFER)
        .find_map(|i| Some((i.start, i.end?)))
        .unwrap();
    let window = start - 100_000..end + 100_000;
    let mut h = framed(window.clone(), true);
    let (shown, top) = h.state().drawn.clone().unwrap();
    let per = (window.end - window.start) as f32 / (shown.plot.end - shown.plot.start);
    let x = shown.plot.start + ((start + end) / 2 - window.start) as f32 / per;
    let on = egui::pos2(x, top + 12.0);
    h.event(egui::Event::PointerMoved(on));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: on,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(2);
    let selected = h.state().decoded.chosen.selected;
    assert!(selected.is_some(), "the first transfer");
    let scale = h.state().drawn.as_ref().unwrap().0.scales[0];
    super::wheel(
        &mut h,
        scale.center(),
        egui::vec2(0.0, 40.0),
        egui::Modifiers::NONE,
    );
    assert!(matches!(h.state().traces[0].y, crate::Y::Fixed { .. }));
    double_click(&mut h, scale.center());
    h.run_steps(2);
    assert_eq!(h.state().traces[0].y, crate::Y::Whole, "the scale's own");
    assert_eq!(h.state().state.window, Window::At(window.clone()));
    assert_eq!(h.state().decoded.chosen.selected, selected);

    let handle = h.get_by_label("Height of SWDIO").rect();
    super::drag(&mut h, handle.center(), egui::vec2(0.0, 30.0), 4);
    h.run_steps(2);
    let data = h.state().lanes[0];
    assert_eq!(h.state().state.heights.get(&data), Some(&66.0));
    let handle = h.get_by_label("Height of SWDIO").rect();
    double_click(&mut h, handle.center());
    h.run_steps(2);
    assert_eq!(h.state().state.heights.get(&data), None, "the default");
    assert_eq!(h.state().state.window, Window::At(window));
    assert_eq!(h.state().decoded.chosen.selected, selected);
}

/// A drag on the decoded tracks is the plot's, as in the web view, whose tracks are in its plot:
/// with Shift it sets both cursors and leaves the window, and without it, it pans.
#[test]
fn a_shift_drag_on_the_tracks_sets_both_and_a_plain_drag_pans() {
    let rec = open();
    let window = 2_000_000..2_100_000;
    let mut h = stepping(&rec, window.clone());
    let (shown, top) = h.state().drawn.clone().unwrap();
    let width = shown.plot.end - shown.plot.start;
    let from = egui::pos2(shown.plot.start + width / 4.0, top + 12.0);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    super::drag(&mut h, from, egui::vec2(width / 2.0, 0.0), 4);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.step();
    assert_eq!(h.state().state.window, Window::At(window.clone()), "panned");
    let span = window.end - window.start;
    let set = |h: &Harness<'_, Stepped>| crate::cursors::apart(h.state().cursors.ticks());
    let was = set(&h);
    assert!(
        was.as_ref().is_some_and(|s| {
            (s.start - (window.start + span / 4)).abs() <= 1
                && (s.end - (window.start + span * 3 / 4)).abs() <= 1
        }),
        "{was:?}"
    );
    // Beside A's line, which a press would take.
    let from = from + egui::vec2(40.0, 0.0);
    super::drag(&mut h, from, egui::vec2(width / 2.0, 0.0), 4);
    let Window::At(panned) = h.state().state.window.clone() else {
        panic!("a window of its own");
    };
    assert!(panned.start < window.start, "{panned:?}");
    assert_eq!(panned.end - panned.start, span);
    assert_eq!(set(&h), was, "a plain drag sets nothing");
}

/// Previous and next in the shelf move the window to an item it does not show whole, keeping its
/// span; a click on the track selects an item the window cuts off without moving it; zoom to it
/// fits the window to the item. (The fixture's timeline is the axis.)
#[test]
fn a_step_brings_its_item_into_view_and_a_track_click_moves_nothing() {
    use egui_kittest::kittest::Queryable;
    let rec = open();
    let all = kept();
    let transfers: Vec<_> = (all.store(all.index("swd").unwrap()).items().values())
        .filter(|i| i.id.kind == escapement_tickwave_decoders::swd::TRANSFER)
        .filter_map(|i| Some((i.start, i.end?, i.id)))
        .collect();
    let (start, end, cut) = transfers[3];
    // Ending halfway through the fourth transfer.
    let window = (start + end) / 2 - 100_000..(start + end) / 2;
    let mut h = stepping(&rec, window.clone());
    // A click on the cut-off transfer's box, between its start and the plot's edge.
    let (shown, top) = h.state().drawn.clone().unwrap();
    let per = (window.end - window.start) as f32 / (shown.plot.end - shown.plot.start);
    let x = shown.plot.start + ((start + window.end) / 2 - window.start) as f32 / per;
    h.event(egui::Event::PointerMoved(egui::pos2(x, top + 12.0)));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: egui::pos2(x, top + 12.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(3);
    assert_eq!(h.state().decoded.chosen.selected, Some((0, cut)));
    assert_eq!(
        h.state().state.window,
        Window::At(window.clone()),
        "a track click"
    );
    // Next: the fifth transfer, past the window, in the middle of one as wide, drawn in the
    // frame that took the press.
    h.get_by_label("Next transfer").click();
    h.step();
    let (start5, end5, fifth) = transfers[4];
    assert_eq!(h.state().decoded.chosen.selected, Some((0, fifth)));
    let moved = crate::decode::bring(&window, start5..end5).unwrap();
    assert_eq!(h.state().drawn.as_ref().unwrap().0.window, moved);
    h.run_steps(2);
    assert_eq!(h.state().state.window, Window::At(moved.clone()));
    assert_eq!(moved.end - moved.start, window.end - window.start);
    // Previous: the fourth, wherever that leaves it.
    h.get_by_label("Previous transfer").click();
    h.run_steps(3);
    assert_eq!(h.state().decoded.chosen.selected, Some((0, cut)));
    let back = crate::decode::bring(&moved, start..end).unwrap_or(moved);
    assert_eq!(h.state().state.window, Window::At(back));
    // A press on when it starts: the fourth with a quarter of its length either side.
    let (ms, ns) = (start / 1_000_000, start % 1_000_000);
    h.get_by_label(&format!("{ms}.{ns:06}\u{a0}ms")).click();
    h.run_steps(2);
    let length = end - start;
    let quarter = length / 4;
    assert_eq!(
        h.state().state.window,
        Window::At(start - quarter..start - quarter + length + length / 2)
    );
}

/// Escape in the shelf gives the plot the focus: from a button, from the list with a row clicked,
/// and from the item's card.
#[test]
fn escape_in_the_shelf_gives_the_plot_the_focus() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT as _, by};
    let rec = open();
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let window = transfers[0].1.start - 10_000..transfers[2].1.end + 10_000;
    let mut h = stepping(&rec, window);
    select(&mut h, transfers[0].0);
    let plot = |h: &Harness<'static, Stepped>| h.get_by_label_contains("Plot.").is_focused();
    let escape = |h: &mut Harness<'static, Stepped>| {
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
    };
    h.state_mut()
        .shelf
        .open(Some(List::Decoder("swd".to_owned())));
    h.run_steps(3);
    h.get(by().role(Role::Button).label("Set up")).focus();
    h.run_steps(2);
    assert!(!plot(&h));
    escape(&mut h);
    assert!(plot(&h), "from a button");
    let row = || by().role(Role::ListBoxOption);
    let t = Instant::now();
    while h.query_all(row()).next().is_none() {
        assert!(t.elapsed() < Duration::from_secs(20), "never listed");
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    h.get_all(row()).next().unwrap().click();
    h.run_steps(2);
    let focused = h.query(by().predicate(|n| n.is_focused()));
    assert_eq!(
        focused.map(|n| n.accesskit_node().role()),
        Some(Role::ListBoxOption)
    );
    escape(&mut h);
    assert!(plot(&h), "from the list");
    // From an item's card too.
    h.get_by_label("Next transfer").focus();
    h.run_steps(2);
    assert!(!plot(&h));
    escape(&mut h);
    assert!(plot(&h), "from the item");
}

/// Enter in a list with no row marked takes its first.
#[test]
fn enter_in_a_list_with_no_row_marked_takes_its_first() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::by;
    let rec = open();
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let window = transfers[0].1.start - 10_000..transfers[2].1.end + 10_000;
    let mut h = stepping(&rec, window);
    h.state_mut()
        .shelf
        .open(Some(List::Decoder("swd".to_owned())));
    frames_until(&mut h, "listed", |v| listed(&v.decode, 0).is_some());
    h.run_steps(3);
    assert_eq!(h.state().decoded.chosen.selected, None);
    h.get(by().role(Role::ListBox)).focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    let first = (h.state().decoded.chosen.selected).expect("the first row's item");
    h.key_press(egui::Key::Home);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().decoded.chosen.selected, Some(first));
}

/// In a list a right click on a row selects its item and asks for its menu, and so do the Menu key
/// and Shift+F10 for the row the arrows are at, under that row. Rows of a stretch far from the
/// window have theirs too, and the window stays.
#[test]
fn a_list_row_asks_for_its_items_menu_where_the_window_stands() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::by;
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let length = open().length();
    let mut h = configuring(SWD, 0..length);
    stepped(&mut h, "decoded", finished);
    let ends = |k: usize| (transfers[k].1.start, transfers[k].1.end);
    h.state_mut().cursors = Some((ends(0).0 - 10, ends(3).1 + 10));
    list(&mut h, "swd");
    keep_to(&mut h, "from A to B");
    assert_eq!(rows(&h).len(), 4, "{:?}", rows(&h));
    let place = |id| transfers.iter().position(|t| t.0 == id).unwrap();
    let row = |h: &Harness<'_, Configuring>, k: usize| rows(h)[k].0;
    let at = row(&h, 1).center();
    super::right_click(&mut h, at);
    let menu = h.state_mut().decoded.take_menu().expect("a row's menu");
    let said = |m: &crate::ItemMenu| (m.item.start, m.item.end);
    assert_eq!((menu.at, said(&menu)), (at, (ends(1).0, Some(ends(1).1))));
    assert!(!menu.item.label.is_empty());
    assert_eq!(h.state().decoded.chosen.selected, Some((0, transfers[1].0)));
    h.run_steps(2);
    h.get(by().role(Role::ListBox)).focus();
    h.run_steps(2);
    // The press alone in its frame, whose release would come a frame after the ask.
    let press = |h: &mut Harness<'_, Configuring>, key, modifiers| {
        h.input_mut().events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        h.step();
    };
    for (key, held) in [
        (egui::Key::Menu, egui::Modifiers::NONE),
        (egui::Key::F10, egui::Modifiers::SHIFT),
    ] {
        press(&mut h, egui::Key::ArrowDown, egui::Modifiers::NONE);
        press(&mut h, key, held);
        let menu = h.state_mut().decoded.take_menu().expect("the key's menu");
        let on = (h.state().decoded.chosen.selected).expect("selected").1;
        assert_eq!(menu.at, row(&h, place(on)).left_bottom(), "{key:?}");
    }
    let on = h.state().decoded.chosen.selected;
    assert_eq!(on, Some((0, transfers[3].0)));
    // Without Shift, F10 is no key of the list's.
    press(&mut h, egui::Key::F10, egui::Modifiers::NONE);
    assert_eq!(h.state_mut().decoded.take_menu(), None);
    h.run_steps(5);
    assert_eq!(h.state().state.window, Window::At(0..length));
}

/// A row the find finds has its menu with what the row says, of an item the window doesn't hold.
#[test]
fn a_row_the_find_finds_asks_for_its_menu() {
    use egui::accesskit::Role;
    let mut h = configuring(SWD, 0..open().length());
    stepped(&mut h, "decoded", finished);
    h.state_mut().shelf.open(Some(List::Find));
    h.run_steps(2);
    h.get_by_label("Find").type_text("read dp");
    let t = Instant::now();
    while h.query_all_by_role(Role::ListBoxOption).next().is_none() {
        assert!(t.elapsed() < Duration::from_secs(20), "found");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(2);
    let at = (h
        .get_all_by_role(Role::ListBoxOption)
        .next()
        .unwrap()
        .rect())
    .center();
    super::right_click(&mut h, at);
    let menu = h.state_mut().decoded.take_menu().expect("its menu");
    assert!(menu.item.label.starts_with("Read DP"), "{menu:?}");
    assert!(menu.item.citation.starts_with("swd/"), "{menu:?}");
}

/// The SWD fixture's items of `kind`, in order: each one's id and span.
fn of_kind(
    kind: escapement_tickwave_decode::KindId,
) -> Vec<(escapement_tickwave_decode::Id, Range<i64>)> {
    let all = kept();
    let mut items: Vec<_> = (all.store(all.index("swd").unwrap()).items().values())
        .filter(|i| i.id.kind == kind)
        .map(|i| (i.id, i.start..i.end.unwrap_or(i.start)))
        .collect();
    items.sort_by_key(|(_, s)| s.start);
    items
}

/// Selects item `id` of SWD's analysis and draws frames until the decode holds it, and two more
/// for the shelf's index to read it.
fn select(h: &mut Harness<'static, Stepped>, id: escapement_tickwave_decode::Id) {
    h.state_mut().decoded.chosen.selected = Some((0, id));
    h.state_mut().shelf.show_item();
    frames_until(h, "the decode holds the item", |v| {
        v.decode.selected(&v.decoded).is_some()
    });
    h.run_steps(2);
}

/// An item that is A to B is washed once, no darker than without the cursors; they and it are where
/// B lies past its end.
#[test]
fn an_item_that_is_a_to_b_is_washed_once() {
    let rec = open();
    let all = kept();
    let transfer = (all.store(all.index("swd").unwrap()).items().values())
        .find(|i| i.id.kind == escapement_tickwave_decoders::swd::TRANSFER)
        .unwrap();
    let (start, end) = (transfer.start, transfer.end.unwrap());
    let mut h = stepping(&rec, start - 50_000..end + 50_000);
    select(&mut h, transfer.id);
    let washes = |h: &Harness<'_, Stepped>| {
        let (shown, top) = h.state().drawn.clone().unwrap();
        let row = egui::pos2((shown.plot.start + shown.plot.end) / 2.0, top + 2.0);
        (super::flat(&h.output().shapes).iter())
            .filter(|s| match &s.shape {
                egui::Shape::Rect(r) => {
                    r.fill == palette().wash && r.rect.intersect(s.clip_rect).contains(row)
                }
                _ => false,
            })
            .count()
    };
    assert_eq!(washes(&h), 1, "the item's alone");
    h.state_mut().cursors.place_a_at(start);
    h.state_mut().cursors.place_b_at(end);
    h.run_steps(2);
    assert_eq!(washes(&h), 1);
    h.state_mut().cursors.place_b_at(end + 10_000);
    h.run_steps(2);
    assert_eq!(washes(&h), 2);
}

/// Draws frames until `done` holds, the decode's worker given time between them.
fn frames_until(h: &mut Harness<'static, Stepped>, what: &str, done: impl Fn(&Stepped) -> bool) {
    let t = Instant::now();
    while !done(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20), "{what}");
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn step(h: &mut Harness<'static, Stepped>, step: crate::Step) {
    let v = h.state_mut();
    v.decode.step(&mut v.decoded, step);
}

fn can(h: &Harness<'static, Stepped>, step: crate::Step) -> bool {
    h.state().decode.can_step(&h.state().decoded, step)
}

/// Whether the last frame painted `words`.
fn says(h: &Harness<'static, Stepped>, words: &str) -> bool {
    (super::flat(&h.output().shapes).iter())
        .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == words))
}

/// Whether the shelf's step button labelled `label` is enabled.
fn enabled(h: &Harness<'static, Stepped>, label: &str) -> bool {
    use egui_kittest::kittest::NodeT as _;
    !h.get_by_label(label).accesskit_node().is_disabled()
}

/// `Decode::selected` gives the selected item's citation, kind and span, and none with nothing
/// selected. `Decode::step` goes from item to item among the window's, which the window shows
/// whole, so nothing moves.
#[test]
fn selected_names_the_item_and_a_step_goes_among_the_windows_items() {
    use crate::Step;
    let rec = open();
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let window = transfers[0].1.start - 10_000..transfers[2].1.end + 10_000;
    let mut h = stepping(&rec, window.clone());
    assert_eq!(h.state().decode.selected(&h.state().decoded), None);
    select(&mut h, transfers[0].0);
    let selected = h.state().decode.selected(&h.state().decoded).unwrap();
    assert_eq!(selected.citation, "swd/transfer/377095057");
    assert_eq!(selected.kind, "transfer");
    assert_eq!(selected.label, "Read DP 0x00: OK, 0x6BA02477");
    assert_eq!(selected.start, 377_094_557);
    assert_eq!(selected.end, Some(377_140_560));
    let cited = |h: &Harness<'static, Stepped>| h.state().decode.cited(&h.state().decoded);
    assert_eq!(cited(&h), Some(selected.citation));
    assert!(can(&h, Step::Next));
    step(&mut h, Step::Next);
    h.run_steps(2);
    assert_eq!(h.state().decoded.chosen.selected, Some((0, transfers[1].0)));
    assert!(can(&h, Step::Previous) && can(&h, Step::Next));
    step(&mut h, Step::Next);
    h.run_steps(2);
    assert_eq!(h.state().decoded.chosen.selected, Some((0, transfers[2].0)));
    step(&mut h, Step::Previous);
    h.run_steps(2);
    assert_eq!(h.state().decoded.chosen.selected, Some((0, transfers[1].0)));
    assert_eq!(h.state().state.window, Window::At(window), "nothing moved");
    h.state_mut().decoded.chosen.selected = None;
    h.step();
    assert_eq!(h.state().decode.selected(&h.state().decoded), None);
    assert_eq!(cited(&h), None);
    assert!(!can(&h, Step::Next));
}

/// The transfer after the widest gap between two, a window round the one before it: the shelf's
/// next looks past the window, where the pass's counts say transfers start, and selects the next,
/// the window centred on it at its own width.
#[test]
fn the_shelfs_next_looks_past_the_window_and_centres_what_it_finds() {
    let rec = open();
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let i = (0..transfers.len() - 1)
        .max_by_key(|&i| transfers[i + 1].1.start - transfers[i].1.start)
        .unwrap();
    let from = transfers[i].clone();
    assert_eq!(from.1, 381_875_374..381_921_377);
    let window = from.1.start - 5_000..from.1.end + 5_000;
    let mut h = stepping(&rec, window.clone());
    select(&mut h, from.0);
    assert!(enabled(&h, "Next transfer"));
    h.get_by_label("Next transfer").click();
    frames_until(&mut h, "the next transfer", |v| {
        v.decoded.chosen.selected != Some((0, from.0))
    });
    h.run_steps(2);
    let found = h.state().decode.selected(&h.state().decoded).unwrap();
    assert_eq!(found.citation, "swd/transfer/384245612");
    assert_eq!(found.start, 384_245_112);
    assert_eq!(found.end, Some(384_291_141));
    // Its middle, 384_268_126.5, less half of the window's 56_003 ticks, rounded.
    assert_eq!(h.state().state.window, Window::At(384_240_125..384_296_128));
}

/// A step shows the item it selects: the shelf opens, and one with room for the list alone has the
/// item in the list's place. So does a neighbour among the window's items, and one a look past the
/// window finds.
#[test]
fn a_step_shows_its_item_where_no_shelf_is_open_or_the_list_has_all_of_it() {
    use crate::Step;
    let rec = open();
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let widest = (0..transfers.len() - 1)
        .max_by_key(|&i| transfers[i + 1].1.start - transfers[i].1.start)
        .unwrap();
    let shown = "Next transfer";
    for past in [false, true] {
        for shut in [true, false] {
            let case = format!("past the window {past}, the shelf shut {shut}");
            let i = if past { widest } else { 0 };
            let (from, to) = (&transfers[i], &transfers[i + 1]);
            let window = match past {
                true => from.1.start - 5_000..from.1.end + 5_000,
                false => from.1.start - 10_000..transfers[2].1.end + 10_000,
            };
            let mut h = stepping(&rec, window);
            if !shut {
                h.set_size(egui::vec2(700.0, 1100.0));
            }
            select(&mut h, from.0);
            h.state_mut().shelf = ShelfState::default();
            if !shut {
                h.state_mut().shelf.show_item();
                h.state_mut()
                    .shelf
                    .open(Some(List::Decoder("swd".to_owned())));
            }
            h.run_steps(2);
            assert!(h.query_by_label(shown).is_none(), "{case}: not shown");
            step(&mut h, Step::Next);
            frames_until(&mut h, &case, |v| {
                v.decode.selected(&v.decoded).is_some()
                    && v.decoded.chosen.selected == Some((0, to.0))
            });
            h.run_steps(2);
            assert!(h.query_by_label(shown).is_some(), "{case}: the item shown");
        }
    }
}

/// The first request, which its row's counts can't say is the first: the shelf's previous finds none.
/// The window stays, the plot says so, and previous is off for the request until another item is
/// selected and it again. The one after it is its transfer's ack, for the parts of one have a row
/// together.
#[test]
fn a_step_that_finds_none_says_so_and_is_off_for_that_item() {
    use crate::Step;
    let rec = open();
    let first = of_kind(escapement_tickwave_decoders::swd::REQUEST_PART)[0].clone();
    let ack = of_kind(escapement_tickwave_decoders::swd::ACK_PART)[0].clone();
    assert_eq!(
        (&first.1, &ack.1),
        (&(377_095_057..377_102_059), &(377_103_058..377_106_059))
    );
    let window = 377_094_500..377_110_000;
    let mut h = stepping(&rec, window.clone());
    select(&mut h, first.0);
    let previous = "Previous item";
    assert!(can(&h, Step::Previous) && enabled(&h, previous));
    h.get_by_label(previous).click();
    let words = "No previous item found past this one";
    let t = Instant::now();
    while !says(&h, words) {
        assert!(t.elapsed() < Duration::from_secs(20), "the plot says so");
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(h.state().state.window, Window::At(window));
    assert_eq!(h.state().decoded.chosen.selected, Some((0, first.0)));
    assert_eq!(h.state().decoded.stepping(), None);
    frames_until(&mut h, "the decode holds it again", |v| {
        v.decode.selected(&v.decoded).is_some()
    });
    h.run_steps(2);
    assert!(!can(&h, Step::Previous));
    assert!(!enabled(&h, previous));
    assert!(can(&h, Step::Next) && enabled(&h, "Next item"));
    // Another item, then the request again: previous may look once more.
    step(&mut h, Step::Next);
    h.run_steps(2);
    assert_eq!(h.state().decoded.chosen.selected, Some((0, ack.0)));
    select(&mut h, first.0);
    assert!(can(&h, Step::Previous) && enabled(&h, previous));
}

/// A look past the window under way ends where it is when the reader moves the window, here with
/// →, when the host sets one, or when another item is selected: nothing more selected, nothing
/// said, the window left where it went. A step while it looks does nothing.
#[test]
fn moving_the_window_or_selecting_ends_a_look_past_it_where_it_is() {
    use crate::Step;
    #[derive(Clone, Copy, Debug)]
    enum End {
        Reader,
        Host,
        Selects,
    }
    let rec = open();
    // The last part before the longest pause: what is decoded round one selected ends in it.
    let parts = of_kind(escapement_tickwave_decoders::swd::DATA_PART);
    let i = (0..parts.len() - 1)
        .max_by_key(|&i| parts[i + 1].1.start - parts[i].1.start)
        .unwrap();
    let from = parts[i].clone();
    let window = from.1.start - 25_000..from.1.end + 25_000;
    let mut h = stepping(&rec, window.clone());
    let words = "No next item found past this one";
    for end in [End::Reader, End::Host, End::Selects] {
        // The look's first window, drawn, the decode not yet settled on it. The worker may settle
        // before that frame, and the look is over: it looks again.
        let under_way = (0..200).any(|_| {
            h.state_mut().state.window = Window::At(window.clone());
            select(&mut h, from.0);
            h.get_by_label_contains("Plot.").focus();
            h.run_steps(2);
            step(&mut h, Step::Next);
            h.step();
            let looks = h.state().decoded.stepping().is_some();
            if !looks {
                // What it found is centred over the next frames.
                h.run_steps(2);
            }
            looks
        });
        assert!(under_way, "{end:?}: every look was over by its first frame");
        assert_eq!(h.state().decoded.stepping(), Some(1), "{end:?}");
        let looked = h.state().drawn.as_ref().unwrap().0.window.clone();
        assert_ne!(looked, window);
        // A step while it looks does nothing.
        step(&mut h, Step::Next);
        assert_eq!(
            h.state().decoded.stepping(),
            Some(1),
            "still the first look"
        );
        let selected = match end {
            End::Reader => {
                h.key_press(egui::Key::ArrowRight);
                from.0
            }
            End::Host => {
                h.state_mut().state.window = Window::At(window.clone());
                from.0
            }
            End::Selects => {
                h.state_mut().decoded.chosen.selected = Some((0, parts[0].0));
                parts[0].0
            }
        };
        h.step();
        assert_eq!(h.state().decoded.stepping(), None, "{end:?} ended it");
        let moved = h.state().state.window.clone();
        match end {
            End::Selects => assert_eq!(moved, Window::At(looked)),
            _ => assert_ne!(moved, Window::At(looked)),
        }
        for _ in 0..40 {
            h.step();
            std::thread::sleep(Duration::from_millis(1));
            assert!(!says(&h, words));
        }
        assert_eq!(h.state().decoded.chosen.selected, Some((0, selected)));
        assert_eq!(h.state().state.window, moved, "left where it went");
    }
}

/// The whole capture, SWD's track crowded: the pointer on a column it counts washes it under a
/// zoom-in cursor, and a click there zooms in until the track draws boxes, among them the
/// transfer the column counts. A right click there does nothing.
#[test]
fn a_click_on_a_crowded_column_zooms_in_until_its_items_draw_apart() {
    let rec = open();
    let lanes = vec![rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()];
    let all = kept();
    let first = (all.store(all.index("swd").unwrap()).items().values())
        .find(|i| i.id.kind == escapement_tickwave_decoders::swd::TRANSFER)
        .map(|i| (i.start, i.id))
        .unwrap();
    let window = 0..rec.length();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 700.0))
        .build_ui_state(
            |ui, v: &mut Stepped| {
                let palette = palette();
                let r = ui.add(
                    Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                        .lanes(&v.lanes)
                        .motion(false)
                        .decoded(&v.decode, &mut v.decoded)
                        .shelf(&mut v.shelf),
                );
                v.drawn = Graph::shown(&r).map(first_row);
            },
            {
                let ctx = egui::Context::default();
                Stepped {
                    viewer: Viewer::open(&ctx, &fixture()).unwrap(),
                    state: ViewState {
                        window: Window::At(window.clone()),
                        ..ViewState::default()
                    },
                    decode: decoding(&ctx, SWD),
                    decoded: opened(SWD),
                    cursors: crate::Cursors::default(),
                    shelf: ShelfState::default(),
                    lanes,
                    drawn: None,
                    ready: false,
                }
            },
        );
    let t = Instant::now();
    while !finished(&h.state().decode) {
        h.step();
        assert!(t.elapsed() < Duration::from_secs(20), "the pass");
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(3);
    let (shown, top) = h.state().drawn.clone().unwrap();
    let per = (window.end - window.start) as f32 / (shown.plot.end - shown.plot.start);
    let at = egui::pos2(
        shown.plot.start + (first.0 - window.start) as f32 / per,
        top + crate::track::ROW / 2.0,
    );
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(2);
    assert_eq!(
        h.output().platform_output.cursor_icon,
        egui::CursorIcon::ZoomIn
    );
    super::right_click(&mut h, at);
    h.run_steps(5);
    assert_eq!(h.state().state.window, Window::At(window.clone()));
    assert_eq!(h.state_mut().decoded.take_menu(), None);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    // Stepped until the window stops moving and SWD's chain has drawn it.
    let drawn = |h: &Harness<'_, Stepped>, w: &Range<i64>| {
        let g = h.state().decode.lock();
        let Phase::Running(r) = &g.phase else {
            return false;
        };
        let c = &r.chains[0];
        let covers = |c: &crate::decode::Chain| c.axis.start <= w.start && w.end <= c.axis.end;
        c.pending.is_none() && c.drawn.as_ref().is_some_and(covers)
    };
    let t = Instant::now();
    let mut last = window.clone();
    let mut still = 0;
    while still < 20 {
        h.step();
        let Window::At(w) = h.state().state.window.clone() else {
            panic!("a window");
        };
        still = if w == last && drawn(&h, &w) {
            still + 1
        } else {
            0
        };
        last = w;
        assert!(t.elapsed() < Duration::from_secs(20), "zoomed");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        h.state().decoded.chosen.selected,
        None,
        "a column selects nothing"
    );
    let width = shown.plot.end - shown.plot.start;
    let g = h.state().decode.lock();
    let Phase::Running(r) = &g.phase else {
        panic!("running");
    };
    let src = r.source(0, &last);
    assert!(
        last.end - last.start < window.end - window.start && last.contains(&first.0),
        "{last:?}"
    );
    assert!(
        !src.to_counts && !src.density.crowded(&last, width),
        "the track draws boxes over {last:?}"
    );
    assert!(src.items.contains_key(&first.1), "the column's transfer");
}

/// SWD and its sessions without a record, the whole capture shown once the pass has run: SWD's
/// chain is left to the counts, and the sessions' track draws the session the pass handed over
/// over its transfers' counts. A click selects the session, the shelf giving its span.
#[test]
fn zoomed_out_the_sessions_track_draws_the_session_from_the_pass_and_a_click_selects_it() {
    let rec = open();
    let lanes = vec![rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()];
    let mut all = (Recipe::parse(SESSIONS).unwrap())
        .bind(&registry(), &rec, ALL, HostOptions::default())
        .unwrap()
        .host;
    all.run_until(|_| false).unwrap();
    let session = (all.store(all.index("sessions").unwrap()).items().values())
        .find(|i| i.id.kind == escapement_tickwave_decoders::sessions::SESSION)
        .map(|i| (i.start, i.end.unwrap(), i.id))
        .unwrap();
    let window = 0..rec.length();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1040.0, 1100.0))
        .build_ui_state(
            |ui, v: &mut Stepped| {
                let palette = palette();
                let r = ui.add(
                    Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                        .lanes(&v.lanes)
                        .motion(false)
                        .decoded(&v.decode, &mut v.decoded)
                        .shelf(&mut v.shelf),
                );
                v.drawn = Graph::shown(&r).map(first_row);
            },
            {
                let ctx = egui::Context::default();
                Stepped {
                    viewer: Viewer::open(&ctx, &fixture()).unwrap(),
                    state: ViewState {
                        window: Window::At(window.clone()),
                        ..ViewState::default()
                    },
                    decode: decoding(&ctx, SESSIONS),
                    decoded: opened(SESSIONS),
                    cursors: crate::Cursors::default(),
                    shelf: ShelfState::default(),
                    lanes,
                    drawn: None,
                    ready: false,
                }
            },
        );
    let t = Instant::now();
    while !finished(&h.state().decode) {
        h.step();
        assert!(t.elapsed() < Duration::from_secs(20), "the pass");
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(3);
    {
        let g = h.state().decode.lock();
        let Phase::Running(r) = &g.phase else {
            panic!("running");
        };
        assert!(r.skipped[0].is_some(), "SWD's chain left to the counts");
    }
    // The session's box, and under it, in the transfers' row, their bands.
    let (shown, top) = h.state().drawn.clone().unwrap();
    let per = (window.end - window.start) as f32 / (shown.plot.end - shown.plot.start);
    let at = |t: i64| shown.plot.start + (t - window.start) as f32 / per;
    let shapes: Vec<egui::Shape> = (super::flat(&h.output().shapes).iter())
        .map(|c| c.shape.clone())
        .collect();
    let boxed = (shapes.iter())
        .find_map(|s| match s {
            egui::Shape::Rect(r)
                if r.stroke.width > 0.0
                    && (r.rect.left() - at(session.0)).abs() < 2.0
                    && (r.rect.right() - at(session.1)).abs() < 2.0 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("the session's box");
    let (_, by_kind) = escapement_tickwave_decoders::sessions::schema().layout();
    let row = crate::track::ROW;
    let transfers = boxed.center().y - row / 2.0 + by_kind[2].start as f32 * row;
    let bands = (shapes.iter())
        .flat_map(crate::track::tests::fills)
        .filter(|(r, _)| (transfers..transfers + row).contains(&r.center().y))
        .filter(|(r, _)| boxed.left() <= r.left() && r.right() <= boxed.right())
        .count();
    assert!(bands > 0, "the transfers' counts under the session");
    // Down the sessions' track at the session's middle, past SWD's track, until a click lands on
    // its box.
    let x = at((session.0 + session.1) / 2);
    let mut y = top + 5.0 * crate::track::ROW;
    while h.state().decoded.chosen.selected.is_none() && y < top + 8.0 * crate::track::ROW {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: egui::pos2(x, y),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.run_steps(2);
        y += 4.0;
    }
    assert_eq!(h.state().decoded.chosen.selected, Some((1, session.2)));
    h.run_steps(2);
    // When it was, as its card has it.
    h.get_by_label("377.094557\u{a0}ms");
    h.get_by_label("12.664572\u{a0}ms");
}

/// A decode under a graph with the shelf under it, and the host's menu under them: a setting
/// changed in the decoder dialog decodes its chain again, and the recipe keeps what changed.
struct Configuring {
    viewer: Viewer,
    state: ViewState,
    /// Shared, for a test that calls it from another thread as a host may.
    decode: Arc<Decode>,
    decoded: DecodeState,
    shelf: ShelfState,
    lanes: Vec<usize>,
    /// The host's cursors A and B, where it has them.
    cursors: Option<(i64, i64)>,
    /// The graph's `motion`: on, as a graph's is by default.
    motion: bool,
    /// The host's own "Add decoder…" pressed, in a layer of its own: `DecodeState::add_decoder`
    /// called in the next frame.
    add: bool,
    /// The graph's `names`.
    names: Vec<(usize, &'static str)>,
    /// The analog channels it draws over its lanes.
    traces: Vec<crate::TraceState>,
    /// Where a menu lies over the graph.
    covered: Option<egui::Rect>,
}

fn configuring(recipe: &str, window: Range<i64>) -> Harness<'static, Configuring> {
    configuring_with(recipe, window, DecodeOptions::default())
}

fn configuring_with(
    recipe: &str,
    window: Range<i64>,
    options: DecodeOptions,
) -> Harness<'static, Configuring> {
    let rec = open();
    let lanes = vec![rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()];
    configured_on(fixture(), lanes, recipe, window, options)
}

/// `configuring_with` over the recording at `path`, its channels `lanes` drawn.
fn configured_on(
    path: PathBuf,
    lanes: Vec<usize>,
    recipe: &str,
    window: Range<i64>,
    options: DecodeOptions,
) -> Harness<'static, Configuring> {
    let ctx = egui::Context::default();
    Harness::builder()
        .with_size(egui::vec2(920.0, 1300.0))
        .build_ui_state(
            |ui, v: &mut Configuring| {
                let palette = palette();
                let mut g = Graph::traces(&v.viewer, &mut v.state, &palette, &mut v.traces)
                    .lanes(&v.lanes)
                    .names(&v.names)
                    .motion(v.motion)
                    .decoded(&v.decode, &mut v.decoded)
                    .shelf(&mut v.shelf);
                if let Some((a, b)) = v.cursors {
                    g = g.cursors(a, b);
                }
                ui.add(g);
                super::host_menu(ui, &v.decode, &mut v.decoded);
                if std::mem::take(&mut v.add) {
                    let id = ui.make_persistent_id("test host's own add");
                    egui::Area::new(id).show(ui.ctx(), |ui| v.decoded.add_decoder(ui));
                }
                if let Some(over) = v.covered {
                    egui::Area::new(egui::Id::unique("over the tracks"))
                        .fixed_pos(over.min)
                        .show(ui.ctx(), |ui| ui.allocate_space(over.size()));
                }
            },
            Configuring {
                viewer: Viewer::open(&ctx, &path).unwrap(),
                state: ViewState {
                    window: Window::At(window),
                    ..ViewState::default()
                },
                decode: Arc::new(Decode::start(
                    &ctx,
                    options,
                    registry(),
                    Recipe::parse(recipe).unwrap(),
                    opening(path),
                )),
                decoded: opened(recipe),
                shelf: ShelfState::default(),
                lanes,
                cursors: None,
                motion: true,
                add: false,
                names: vec![],
                traces: vec![],
                covered: None,
            },
        )
}

/// Steps `h` until `done` holds of its decode, for at most 20 s.
fn stepped(h: &mut Harness<'_, Configuring>, what: &str, done: impl Fn(&Decode) -> bool) {
    let t = Instant::now();
    loop {
        h.step();
        if done(&h.state().decode) {
            return;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// SESSIONS with a session wherever the transfers pause 50 µs: sessions start at the first
/// transfer, 377.095 ms, and at the second, 377.231 ms, which the default pause of 20 ms joins.
const SESSIONS_APART: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
settings = { pause = "50 us" }
"#;

/// The sessions' pause back to its default, 20 ms, and their stretch at its own.
fn sessions_joined() -> crate::decode::Change {
    use escapement_tickwave_decode::Time;
    let settings = vec![
        ("pause".to_owned(), Setting::Time(Time::ms(20))),
        ("stretch".to_owned(), Setting::Time(Time::ns(4))),
    ];
    crate::decode::Change::Settings(1, settings)
}

/// What the shelf says where a change of the decoders leaves no item where the one selected was.
const GONE: &str = "The change leaves no such item here.";

/// The decode view's selection after `change`, frame by frame: the frames, `held` of them at
/// least, the selection is as it was, and the first that differs, or `still` frames more of it.
fn selected_across(
    h: &mut Harness<'static, Configuring>,
    change: crate::decode::Change,
) -> (usize, Option<(usize, escapement_tickwave_decode::Id)>) {
    let was = h.state().decoded.chosen.selected;
    h.state_mut().decoded.dialog.change = Some(change);
    let t = Instant::now();
    let mut held = 0;
    loop {
        h.step();
        let now = h.state().decoded.chosen.selected;
        if now != was {
            return (held, now);
        }
        held += 1;
        // Decoded again and settled with it kept, a hundred frames more of it.
        if finished(&h.state().decode) && held > 100 {
            return (held, now);
        }
        assert!(t.elapsed() < Duration::from_secs(20), "the change decoded");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A setting changed keeps the selection while its lane decodes again, the web view's
/// `#reselect`: the session starting at the second transfer, which the default pause joins to the
/// first, goes once the lane has decoded past its anchor, and the shelf says why. The first
/// session, and a transfer under the sessions, stay selected.
#[test]
fn a_change_that_leaves_no_such_item_says_so_and_one_that_keeps_it_keeps_it() {
    use escapement_tickwave_decode::{Id, KindId};
    let window = 377_000_000..377_600_000;
    let second = Id::new(KindId(0), 377_230_978);
    let mut h = configuring(SESSIONS_APART, window.clone());
    stepped(&mut h, "decoded", finished);
    h.state_mut().decoded.chosen.selected = Some((1, second));
    h.state_mut().shelf.show_item();
    h.run_steps(3);
    assert!(
        h.state().decode.selected(&h.state().decoded).is_some(),
        "decoded"
    );
    let (held, now) = selected_across(&mut h, sessions_joined());
    assert!(held >= 1, "held while the lane decodes again");
    assert_eq!(now, None);
    h.run_steps(2);
    h.get_by_label(GONE);
    // Another item selected, the words go.
    let transfer = Id::new(escapement_tickwave_decoders::swd::TRANSFER, 377_095_057);
    h.state_mut().decoded.chosen.selected = Some((0, transfer));
    h.run_steps(2);
    h.state_mut().decoded.chosen.selected = None;
    h.run_steps(2);
    assert!(h.query_by_label(GONE).is_none());
    assert!(!h.state().shelf.shows(), "nothing to show");
    // The window away from it as the change decodes: kept until the window holds it again.
    let mut h = configuring(SESSIONS_APART, window.clone());
    stepped(&mut h, "decoded", finished);
    h.state_mut().decoded.chosen.selected = Some((1, second));
    h.state_mut().shelf.show_item();
    h.run_steps(3);
    h.state_mut().state.window = Window::At(380_000_000..380_600_000);
    h.run_steps(2);
    stepped(&mut h, "decoded away", finished);
    let (_, now) = selected_across(&mut h, sessions_joined());
    assert_eq!(
        now,
        Some((1, second)),
        "kept while the window leaves it out"
    );
    h.state_mut().state.window = Window::At(window.clone());
    let t = Instant::now();
    while h.state().decoded.chosen.selected.is_some() {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the window back on it"
        );
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(2);
    h.get_by_label(GONE);
    // A transfer, which the change keeps, the same way: kept while the window leaves it out, and
    // kept once it holds it again and the decode has settled there.
    let mut h = configuring(SESSIONS_APART, window.clone());
    stepped(&mut h, "decoded", finished);
    h.state_mut().decoded.chosen.selected = Some((0, transfer));
    h.run_steps(3);
    h.state_mut().state.window = Window::At(380_000_000..380_600_000);
    h.run_steps(2);
    stepped(&mut h, "decoded away", finished);
    let (_, now) = selected_across(&mut h, sessions_joined());
    assert_eq!(
        now,
        Some((0, transfer)),
        "kept while the window leaves it out"
    );
    h.state_mut().state.window = Window::At(window.clone());
    for _ in 0..200 {
        h.step();
        assert_eq!(
            h.state().decoded.chosen.selected,
            Some((0, transfer)),
            "kept"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        h.state().decode.selected(&h.state().decoded).is_some(),
        "shown"
    );
    // Another item selected as the change decodes: it stays.
    let mut h = configuring(SESSIONS_APART, window.clone());
    stepped(&mut h, "decoded", finished);
    h.state_mut().decoded.chosen.selected = Some((1, second));
    h.run_steps(3);
    h.state_mut().decoded.dialog.change = Some(sessions_joined());
    h.step();
    h.state_mut().decoded.chosen.selected = Some((0, transfer));
    stepped(&mut h, "decoded again", finished);
    h.run_steps(3);
    assert_eq!(h.state().decoded.chosen.selected, Some((0, transfer)));
    assert!(h.query_by_label(GONE).is_none());
    // The first session stays, as does a transfer the sessions read.
    for (k, kept) in [
        (1, Id::new(KindId(0), 377_095_057)),
        (
            0,
            Id::new(escapement_tickwave_decoders::swd::TRANSFER, 377_095_057),
        ),
    ] {
        let mut h = configuring(SESSIONS_APART, window.clone());
        stepped(&mut h, "decoded", finished);
        h.state_mut().decoded.chosen.selected = Some((k, kept));
        h.run_steps(3);
        let (held, now) = selected_across(&mut h, sessions_joined());
        assert_eq!(now, Some((k, kept)), "kept, {held} frames");
        assert!(h.query_by_label(GONE).is_none());
        assert!(
            h.state().decode.selected(&h.state().decoded).is_some(),
            "shown"
        );
    }
}

/// The SWD analysis's table, and sessions on it.
const SWD_TABLE: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#;
const SESSIONS_TABLE: &str = r#"
[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

/// Two SWD analyses on the same wire, and sessions on the second.
const AGAIN: &str = r#"
[[decode]]
id = "again"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

/// Across a change that binds the analyses afresh, the selection stays where an analysis of its
/// id is still bound, at its place there, once bound: the first of two SWD analyses removed, the
/// second's transfer is selected at the first place. An analysis added keeps it where it is. Its
/// own analysis removed, nothing is selected, with no word of a change.
#[test]
fn a_rebind_keeps_the_selection_at_its_analysis_new_place_or_lets_it_go() {
    use escapement_tickwave_decode::Id;
    let transfer = Id::new(escapement_tickwave_decoders::swd::TRANSFER, 377_095_057);
    let mut h = configuring(AGAIN, 377_000_000..377_600_000);
    stepped(&mut h, "decoded", finished);
    h.state_mut().decoded.chosen.selected = Some((1, transfer));
    h.run_steps(3);
    // The selection once `change` is bound and decoded.
    let after = |h: &mut Harness<'static, Configuring>, change| {
        h.state_mut().decoded.dialog.change = Some(change);
        h.run_steps(2);
        stepped(h, "bound and decoded", finished);
        h.run_steps(3);
        h.state().decoded.chosen.selected
    };
    let now = after(&mut h, crate::decode::Change::Remove(0));
    assert_eq!(now, Some((0, transfer)), "at its new place");
    let cited = h
        .state()
        .decode
        .selected(&h.state().decoded)
        .map(|s| s.citation);
    assert_eq!(cited.as_deref(), Some("swd/transfer/377095057"));
    // A second sessions analysis on the SWD analysis left, parsed with it, which is there.
    let with = Recipe::parse(&format!("{SWD_TABLE}{SESSIONS_TABLE}")).unwrap();
    let sessions = Recipe {
        analyses: with.analyses[1..].to_vec(),
    };
    let now = after(&mut h, crate::decode::Change::Add(sessions));
    assert_eq!(now, Some((0, transfer)), "an analysis added");
    let now = after(&mut h, crate::decode::Change::Remove(0));
    assert_eq!(now, None, "let go");
    assert!(h.query_by_label(GONE).is_none());
}

/// "Use the recording's settings" taken in place holds the selection as a setting changed does:
/// with the reader's pause of 50 µs, the session from the second transfer, which the recording's
/// own pause joins to the first, goes once its lane has decoded again, and the shelf says why; the
/// first session stays.
#[test]
fn the_recordings_settings_taken_in_place_hold_the_selection_as_a_change_does() {
    use escapement_tickwave_decode::{Id, KindId, Time};
    let window = 377_000_000..377_600_000;
    let apart = vec![
        ("pause".to_owned(), Setting::Time(Time::us(50))),
        ("stretch".to_owned(), Setting::Time(Time::ns(4))),
    ];
    for (session, gone) in [(377_230_978, true), (377_095_057, false)] {
        let item = Id::new(KindId(0), session);
        let mut h = configuring(SESSIONS, window.clone());
        stepped(&mut h, "decoded", finished);
        let reader = crate::decode::Change::Settings(1, apart.clone());
        h.state_mut().decoded.dialog.change = Some(reader);
        h.run_steps(2);
        stepped(&mut h, "decoded apart", finished);
        h.state_mut().decoded.chosen.selected = Some((1, item));
        h.state_mut().shelf.show_item();
        h.run_steps(3);
        assert!(
            h.state().decode.selected(&h.state().decoded).is_some(),
            "{session}"
        );
        h.state_mut().decoded.dialog.switch = Some(true);
        h.run_steps(2);
        assert_eq!(
            h.state().decode.recipe(),
            Recipe::parse(SESSIONS).unwrap(),
            "the recording's, in place"
        );
        stepped(&mut h, "decoded again", finished);
        for _ in 0..100 {
            h.step();
            std::thread::sleep(Duration::from_millis(1));
        }
        match gone {
            true => {
                assert_eq!(h.state().decoded.chosen.selected, None, "{session}");
                h.get_by_label(GONE);
            }
            false => {
                assert_eq!(h.state().decoded.chosen.selected, Some((1, item)));
                assert!(h.state().decode.selected(&h.state().decoded).is_some());
                assert!(h.query_by_label(GONE).is_none());
            }
        }
    }
}

/// Each lane's name, and the items its forward pass has counted.
fn counted(d: &Decode) -> Vec<(String, u64)> {
    match &d.lock().phase {
        Phase::Running(r) => (r.lanes.iter())
            .map(|l| (l.name.clone(), l.tally.items()))
            .collect(),
        _ => vec![],
    }
}

#[test]
fn a_setting_changed_in_the_dialog_decodes_its_chain_again() {
    let all = kept();
    let first = (all.store(all.index("swd").unwrap()).items().values())
        .next()
        .unwrap()
        .start;
    let mut h = configuring(SWD, first - 5_000..first + 45_000);
    stepped(&mut h, "decoded", finished);
    let before = counted(&h.state().decode);
    assert!(before.iter().all(|(_, n)| *n > 0), "{before:?}");
    let runs = |d: &Decode| match &d.lock().phase {
        Phase::Running(r) => r.lanes.iter().map(|l| r.host.run_id(l.id)).collect(),
        _ => vec![],
    };
    let old = runs(&h.state().decode);
    // SWD's turnaround in its form: 1 to 2, saved.
    super::set_in_form(&mut h, "SWD", &[("Turnaround cycles", "2")]);
    let new = runs(&h.state().decode);
    assert!(
        old.iter().zip(&new).all(|(a, b)| a != b),
        "SWD and ADIv5 decode again"
    );
    let recipe = h.state().decode.recipe();
    assert_eq!(
        recipe.analyses[0].settings,
        [("turnaround".to_owned(), Setting::Int(2))]
    );
    let bound = |d: &Decode| match &d.lock().phase {
        Phase::Running(r) => r.host.settings(r.lanes[0].id).int(SettingId(0)).ok(),
        _ => None,
    };
    assert_eq!(bound(&h.state().decode), Some(2));
    stepped(&mut h, "decoded again", finished);
    h.run_steps(2);
    let estimates = |d: &Decode| match &d.lock().phase {
        Phase::Running(r) => r.lanes.iter().filter(|l| l.estimate.is_some()).count(),
        _ => usize::MAX,
    };
    assert_eq!(
        estimates(&h.state().decode),
        0,
        "the count before goes once the pass is done"
    );
    // Back to the default: the recipe leaves it out, and the pass counts what it did.
    super::set_in_form(&mut h, "SWD", &[("Turnaround cycles", "1")]);
    assert_eq!(bound(&h.state().decode), Some(1));
    assert!(h.state().decode.recipe().analyses[0].settings.is_empty());
    stepped(&mut h, "decoded as at first", finished);
    assert_eq!(counted(&h.state().decode), before);
}

/// Whether the test host's menu offers `words`, enabled: the menu opened and put away again.
fn offers(h: &mut Harness<'_, Configuring>, words: &str) -> bool {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, by};
    h.get_by_label(super::HOST_MENU).click();
    h.run_steps(2);
    let enabled = (h.query(by().label(words).role(Role::Button)))
        .is_some_and(|n| !n.accesskit_node().is_disabled());
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    enabled
}

/// Save with nothing changed in an analysis's form makes no change: the dialog closes, as Cancel
/// closes it, no chain decodes again, and the reader's analyses "Use the recording's settings"
/// kept stay kept, which a change of the reader's own lets go.
#[test]
fn a_save_with_nothing_changed_makes_no_change() {
    let all = kept();
    let first = (all.store(all.index("swd").unwrap()).items().values())
        .next()
        .unwrap()
        .start;
    let mut h = configuring(SWD, first - 5_000..first + 45_000);
    stepped(&mut h, "decoded", finished);
    super::set_in_form(&mut h, "SWD", &[("Turnaround cycles", "2")]);
    super::from_host(&mut h, "Use the recording's settings");
    stepped(&mut h, "the recording's", |d| {
        d.recipe() == Recipe::parse(SWD).unwrap()
    });
    stepped(&mut h, "decoded", finished);
    h.run_steps(2);
    assert!(offers(&mut h, "Use my settings"), "the reader's kept");
    let runs = |d: &Decode| match &d.lock().phase {
        Phase::Running(r) => (r.lanes.iter()).map(|l| r.host.run_id(l.id)).collect(),
        _ => vec![],
    };
    let old = runs(&h.state().decode);
    super::open_form(&mut h, "SWD");
    h.get_by_label("Save").click();
    h.run_steps(3);
    assert!(!super::form_open(&h), "the dialog closed");
    assert_eq!(runs(&h.state().decode), old, "no chain decoded again");
    assert!(finished(&h.state().decode), "the passes at their ends");
    assert!(offers(&mut h, "Use my settings"), "the reader's still kept");
}

/// A form's names are in one column and its fields in another, each name level with its field, and
/// its buttons end where the fields do, Save last.
#[test]
fn a_forms_fields_and_buttons_are_lined_up() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::by;
    let mut h = configuring(SWD, 0..50_000);
    // A host's buttons may be taller than its fields.
    (h.ctx).all_styles_mut(|s| s.spacing.button_padding = egui::vec2(11.0, 7.0));
    stepped(&mut h, "decoded", finished);
    super::open_form(&mut h, "SWD");
    let place = |role, name: &str| h.get(by().label(name).role(role)).rect();
    let names = ["SWCLK", "Turnaround cycles", "Ignore pulses under"];
    let fields = [
        place(Role::ComboBox, names[0]),
        place(Role::TextInput, names[1]),
        place(Role::TextInput, names[2]),
    ];
    // The name's own words, not its field, which is named by them.
    let words = names.map(|name| {
        let mut all: Vec<_> = (h.query_all(by().value(name).role(Role::Label)))
            .map(|n| n.rect())
            .collect();
        all.sort_by(|a, b| b.left().total_cmp(&a.left()));
        all[0]
    });
    for k in 0..3 {
        assert_eq!(words[k].left(), words[0].left(), "{}", names[k]);
        assert_eq!(fields[k].left(), fields[0].left(), "{}", names[k]);
        assert_eq!(fields[k].height(), fields[0].height(), "{}", names[k]);
        let off = words[k].center().y - fields[k].center().y;
        assert!(off.abs() <= 1.0, "{} is {off} off its field", names[k]);
    }
    let [reset, cancel, save] = ["Reset", "Cancel", "Save"].map(|words| place(Role::Button, words));
    assert!(reset.right() < cancel.left() && cancel.right() < save.left());
    // The dialog is in the window's middle, with the same room at either side.
    let middle = h.ctx.content_rect().center().x;
    let end = 2.0 * middle - words[0].left();
    // Each button's width is rounded up in laying them out.
    assert!(
        (0.0..=3.0).contains(&(end - save.right())),
        "{save:?}, the end {end}"
    );
}

/// The dialog says why of a change it sent while open alone: SWD added twice is refused, saying so
/// in its form; closed, and opened again on the add list or SWD's form, it says nothing of it.
#[test]
fn the_dialog_says_why_of_its_own_change_alone() {
    let mut h = configuring("", 0..1_000_000);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::add_from_list(&mut h, "SWD");
    super::add_from_list(&mut h, "SWD");
    h.get_by_label("Not done: SWD on SWCLK and SWDIO is here already");
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    super::from_host(&mut h, "Add decoder…");
    assert!(
        h.query_by_label("Cancel").is_some() && !super::form_open(&h),
        "the add list open"
    );
    assert!(
        h.query_by_label_contains("Not done").is_none(),
        "the add list"
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    super::open_form(&mut h, "SWD");
    assert!(
        h.query_by_label_contains("Not done").is_none(),
        "SWD's form"
    );
}

/// SWD and its sessions, whose pause is a time.
const SESSIONS: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

#[test]
fn a_time_setting_is_typed_with_its_unit_and_kept_in_ticks() {
    use escapement_tickwave_decode::Time;
    let mut h = configuring(SESSIONS, 0..1_000_000);
    stepped(&mut h, "decoded", finished);
    let pause = |d: &Decode| match &d.lock().phase {
        Phase::Running(r) => {
            let b = r.host.settings(r.lanes[1].id);
            b.time(SettingId(0)).ok().zip(b.tick())
        }
        _ => None,
    };
    let (ticks, tick) = pause(&h.state().decode).unwrap();
    assert_eq!(Some(ticks), Time::ms(20).ticks(tick));
    // Typed in the sessions' form and saved.
    let typed = |h: &mut Harness<'_, Configuring>, text: &str| {
        super::set_in_form(h, "SWD sessions", &[("Pause between sessions", text)]);
    };
    typed(&mut h, "1.5 us");
    assert_eq!(
        pause(&h.state().decode).map(|p| p.0),
        Time::ns(1500).ticks(tick)
    );
    assert_eq!(
        h.state().decode.recipe().analyses[1].settings,
        [("pause".to_owned(), Setting::Time(Time::ns(1500)))]
    );
    // Something it does not read is refused: the setting as it was, the form open, saying what it
    // takes beside the setting.
    typed(&mut h, "soon");
    assert_eq!(
        pause(&h.state().decode).map(|p| p.0),
        Time::ns(1500).ticks(tick)
    );
    h.get_by_label("A number and its unit: s, ms, us, ns or ps.");
    h.get_by_label("Not done: Pause between sessions: A number and its unit: s, ms, us, ns or ps.");
    typed(&mut h, "20 ms");
    assert_eq!(
        pause(&h.state().decode).map(|p| p.0),
        Time::ms(20).ticks(tick)
    );
    assert!(
        h.state().decode.recipe().analyses[1].settings.is_empty(),
        "back at its default, the recipe leaves it out"
    );
}

/// A wire port's chooser in the decoder dialog names each channel with its edges, and puts the
/// port on another channel in place. On the other port's channel, nothing decodes, and the dialog
/// says why.
#[test]
fn a_wire_ports_chooser_puts_it_on_another_channel() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::NodeT;
    let mut h = configuring(SWD, 0..1_000_000);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::open_form(&mut h, "SWD");
    // The bound SWD's chooser for SWCLK in its form, which shows the channel it is on.
    let clock = (h.get_all_by_role(Role::ComboBox))
        .find(|n| n.accesskit_node().value().as_deref() == Some("SWCLK"))
        .expect("SWCLK's chooser");
    clock.click();
    h.run_steps(2);
    // The open chooser's SWDIO, named with its edges.
    (h.get_all_by_label("SWDIO (1,874 edges)"))
        .find(|n| n.accesskit_node().role() == Role::Button)
        .expect("the chooser's SWDIO")
        .click();
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(3);
    let inputs = h.state().decode.recipe().analyses[0].inputs.clone();
    assert_eq!(
        inputs[0],
        (
            "SWCLK".to_owned(),
            recipe::Input::Channel("SWDIO".to_owned())
        )
    );
    // Bound again, its dialog opened again.
    stepped(&mut h, "bound again", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    assert!(!super::form_open(&h), "the dialog closed once saved");
    super::open_form(&mut h, "SWD");
    let t = Instant::now();
    while h.query_all_by_label("decoded: 0 items").next().is_none() {
        h.step();
        assert!(t.elapsed() < Duration::from_secs(20), "decoded nothing");
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(2);
    h.get_by_label("SWCLK and SWDIO are on the same channel, SWDIO.");
}

/// With the graph showing the channels under other names, a wire port's chooser shows them under
/// those names, while the port reads the channel by its own name, and the dialog's words on two
/// ports on one channel name it as the chooser does.
#[test]
fn a_wire_ports_chooser_shows_the_names_the_graph_shows() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::NodeT;
    let mut h = configuring(SWD, 0..1_000_000);
    let (clk, dio) = (h.state().lanes[0], h.state().lanes[1]);
    h.state_mut().names = vec![(clk, "CLOCK"), (dio, "DATA")];
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::open_form(&mut h, "SWD");
    let value = |n: &egui_kittest::Node<'_>| n.accesskit_node().value();
    let choosers: Vec<_> = (h.get_all_by_role(Role::ComboBox))
        .filter_map(|n| value(&n))
        .collect();
    assert!(
        choosers.contains(&"CLOCK".to_owned()) && choosers.contains(&"DATA".to_owned()),
        "{choosers:?}"
    );
    (h.get_all_by_role(Role::ComboBox))
        .find(|n| value(n).as_deref() == Some("CLOCK"))
        .expect("SWCLK's chooser")
        .click();
    h.run_steps(2);
    (h.get_all_by_label("DATA (1,874 edges)"))
        .find(|n| n.accesskit_node().role() == Role::Button)
        .expect("the chooser's SWDIO, named DATA")
        .click();
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(3);
    let inputs = h.state().decode.recipe().analyses[0].inputs.clone();
    assert_eq!(
        inputs[0],
        (
            "SWCLK".to_owned(),
            recipe::Input::Channel("SWDIO".to_owned())
        ),
        "read by its own name"
    );
    // Both ports on one channel: the dialog says so by the name the graph shows it under.
    stepped(&mut h, "bound again", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::open_form(&mut h, "SWD");
    let t = Instant::now();
    while h.query_all_by_label("decoded: 0 items").next().is_none() {
        h.step();
        assert!(t.elapsed() < Duration::from_secs(20), "decoded nothing");
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(2);
    h.get_by_label("SWCLK and SWDIO are on the same channel, DATA.");
}

/// The add list's form starts each port on the channel the graph shows under its name.
#[test]
fn a_form_starts_its_ports_by_the_names_the_graph_shows() {
    let mut h = configuring("", 0..1_000_000);
    let (clk, dio) = (h.state().lanes[0], h.state().lanes[1]);
    h.state_mut().names = vec![(clk, "SWDIO"), (dio, "SWCLK")];
    h.run_steps(2);
    super::add_from_list(&mut h, "SWD");
    let on = |port: &str, c: &str| (port.to_owned(), recipe::Input::Channel(c.to_owned()));
    let inputs = h.state().decode.recipe().analyses[0].inputs.clone();
    assert_eq!(inputs, [on("SWCLK", "SWDIO"), on("SWDIO", "SWCLK")]);
}

/// Where the graph shows two channels under one name, the dialog's words name each by its own,
/// which tells them apart.
#[test]
fn channels_shown_alike_are_named_by_their_own_names_in_the_dialogs_words() {
    let one = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
               inputs = { SWCLK = \"SWDIO\", SWDIO = \"SWDIO\" }\n";
    let mut h = configuring(one, 0..1_000_000);
    let (clk, dio) = (h.state().lanes[0], h.state().lanes[1]);
    h.state_mut().names = vec![(clk, "WIRE"), (dio, "WIRE")];
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::open_form(&mut h, "SWD");
    let t = Instant::now();
    while h.query_all_by_label("decoded: 0 items").next().is_none() {
        h.step();
        assert!(t.elapsed() < Duration::from_secs(20), "decoded nothing");
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(2);
    h.get_by_label("SWCLK and SWDIO are on the same channel, SWDIO.");
}

/// The dialog opened again, a port's list opens over it, a press and its release in one frame, as a
/// quick click between two slow frames is.
#[test]
fn a_ports_list_opens_over_the_dialog_each_time() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::NodeT as _;
    let mut h = configuring("", 0..1_000_000);
    for form in ["Add SWD", "Add SWD again"] {
        super::take_from_list(&mut h, "SWD");
        let chooser = (h.get_all_by_role(Role::ComboBox))
            .find(|n| n.accesskit_node().value().as_deref() == Some("SWCLK"))
            .expect("a port")
            .rect();
        let click = |h: &mut Harness<'_, Configuring>, pos: egui::Pos2| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            h.event(egui::Event::PointerMoved(pos));
            h.step();
            (h.input_mut().events).extend([button(true), button(false)]);
            h.run_steps(3);
        };
        click(&mut h, chooser.center());
        let list = (h.get_by_label("SWDIO (1,874 edges)")).rect();
        let layer = |pos| h.ctx.layer_id_at(pos).expect("a layer").id;
        assert_ne!(layer(list.center()), layer(chooser.center()), "{form}");
        click(&mut h, list.center());
        h.get_by_label("Save").click();
        h.run_steps(3);
    }
}

/// Escape in the decoder dialog while one of its dropdowns is open closes the dropdown alone;
/// pressed again, it closes the dialog, and the focus goes back to the name that opened it.
#[test]
fn escape_closes_a_forms_open_dropdown_before_the_dialog() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, by};
    let mut h = configuring(SWD, 0..1_000_000);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::open_form(&mut h, "SWD");
    (h.get_all_by_role(Role::ComboBox))
        .find(|n| n.accesskit_node().value().as_deref() == Some("SWCLK"))
        .expect("SWCLK's chooser")
        .click();
    h.run_steps(2);
    let open = |h: &Harness<'_, Configuring>| {
        (h.query_all_by_label("SWDIO (1,874 edges)"))
            .any(|n| n.accesskit_node().role() == Role::Button)
    };
    assert!(open(&h), "the chooser's list open");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!open(&h), "the list closed");
    assert!(super::form_open(&h), "the dialog open");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!super::form_open(&h), "the dialog closed");
    assert!(
        h.get(by().label("SWD").role(Role::Button)).is_focused(),
        "the focus on the name that opened it"
    );
}

/// An item its track marks says why where it stands, and a list of kinds offers those items alone,
/// saying what it shows.
#[test]
fn an_item_its_track_marks_says_why_and_a_list_keeps_to_the_marked_ones() {
    use escapement_tickwave_decode::{Id, KindId};
    let mut h = configuring(SWD, 378_800_000..379_100_000);
    stepped(&mut h, "decoded", finished);
    // ADIv5's AP read whose value the decode couldn't know.
    h.state_mut().decoded.chosen.selected = Some((1, Id::new(KindId(4), 378_858_521)));
    h.state_mut().shelf.show_item();
    h.run_steps(3);
    let heading = h.get_by_role(egui::accesskit::Role::Heading);
    let heading = egui_kittest::kittest::NodeT::accesskit_node(&heading).label();
    assert_eq!(heading.as_deref(), Some("AP read 0x00 0x00080027"));
    assert!(
        h.query_all_by_label_contains("Marked on its track: ")
            .count()
            == 1,
        "why its track marks it"
    );
    list(&mut h, "adi");
    let all = rows(&h).len();
    kinds(&mut h, "marked only");
    let marked = rows(&h);
    assert!(
        (1..all).contains(&marked.len()),
        "{} of {all}",
        marked.len()
    );
    // The control says that it shows the marked items alone.
    let says = super::texts_of(&h.output().shapes);
    let marks = says.iter().filter(|t| *t == "!").count();
    assert!(marks >= marked.len(), "{marks} marks, {marked:?}");
    assert!(says.iter().any(|t| t.starts_with("marked, ")), "{says:?}");
}

/// The dialog's pass line is present's, as a view's is: a pass that has finished says how many
/// items it decoded.
#[test]
fn the_dialogs_pass_line_is_presents() {
    let mut h = configuring(SWD, 0..1_000_000);
    stepped(&mut h, "decoded", finished);
    super::open_form(&mut h, "SWD");
    h.get_by_label("decoded: 191 items");
}

/// A change to the settings as bound is no change of the reader's: what "Use the recording's
/// settings" kept stays, and "Use my settings" still puts the reader's back.
#[test]
fn a_change_to_the_settings_as_bound_keeps_what_use_the_recordings_settings_kept() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, by};
    use escapement_tickwave_present::decoding::{Change, held};
    let mut h = configuring(SWD, 0..1_000_000);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::set_in_form(&mut h, "SWD", &[("Turnaround cycles", "2")]);
    super::from_host(&mut h, "Use the recording's settings");
    stepped(&mut h, "the recording's", |d| {
        d.recipe() == Recipe::parse(SWD).unwrap()
    });
    h.run_steps(2);
    // The settings as bound, as a form saved with nothing changed sends them.
    let as_bound = match &h.state().decode.lock().phase {
        Phase::Running(r) => {
            let id = r.lanes[0].id;
            held(r.host.definition(id), r.host.settings(id))
        }
        _ => panic!("not running"),
    };
    h.state_mut().decoded.dialog.change = Some(Change::Settings(0, as_bound));
    h.run_steps(3);
    h.get_by_label(super::HOST_MENU).click();
    h.run_steps(2);
    let mine = h.get(by().label("Use my settings").role(Role::Button));
    assert!(!mine.accesskit_node().is_disabled(), "the reader's kept");
}

/// Each setting in an analysis's form is named by its label, its key on hover, with its default
/// beside it and what it does under it; and where the value differs from the recording's tables,
/// theirs, as it is typed.
#[test]
fn a_setting_says_what_it_does_and_the_recordings_value_where_it_differs() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::by;
    let mut h = configuring(SWD, 0..1_000_000);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::open_form(&mut h, "SWD");
    h.get_by_label(
        "The turnaround in cycles where the recording starts, until a DLCR write or a line \
         reset changes it.",
    );
    h.get_by_label("Turnaround cycles");
    h.get_by_label("default 1");
    assert!(
        h.query_by_label("turnaround").is_none(),
        "its key on hover alone"
    );
    assert!(h.query_by_label_contains("recording's: ").is_none());
    // Typed, nothing comes or goes under the pointer: Save stays where it was.
    let field = || by().label("Turnaround cycles").role(Role::TextInput);
    let save = h.get_by_label("Save").rect();
    h.get(field()).focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get(field()).type_text("2");
    h.run_steps(2);
    assert_eq!(h.get_by_label("Save").rect(), save);
    assert!(h.query_by_label_contains("recording's: ").is_none());
    // Saved, the form opened again says the recording's.
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    super::open_form(&mut h, "SWD");
    h.get_by_label("recording's: 1");
    super::set_in_form(&mut h, "SWD", &[("Turnaround cycles", "1")]);
    super::open_form(&mut h, "SWD");
    assert!(h.query_by_label_contains("recording's: ").is_none());
}

/// The rows in sight of the list that is open, from the top: where each is, and what it says.
fn rows<S>(h: &Harness<'_, S>) -> Vec<(egui::Rect, String)> {
    use egui_kittest::kittest::NodeT;
    let mut rows: Vec<_> = (h.query_all_by_role(egui::accesskit::Role::ListBoxOption))
        .map(|n| (n.rect(), n.accesskit_node().label().unwrap_or_default()))
        .collect();
    rows.sort_by(|a, b| a.0.top().total_cmp(&b.0.top()));
    rows
}

/// Decoder `id`'s list opened, and its rows drawn once they are read.
fn list(h: &mut Harness<'_, Configuring>, id: &str) {
    let of = List::Decoder(id.to_owned());
    h.state_mut().shelf.open(Some(of));
    stepped(h, "listed", |d| match &d.lock().phase {
        Phase::Running(r) => (r.list_lane())
            .is_some_and(|k| r.host.name(r.lanes[k].id) == id && r.listed_store(k).is_some()),
        _ => false,
    });
    h.run_steps(4);
}

/// What a decoder's open list shows changed by the choice `words` of its kinds.
fn kinds(h: &mut Harness<'_, Configuring>, words: &str) {
    use egui_kittest::kittest::by;
    let button = || by().role(egui::accesskit::Role::Button);
    h.get(button().label_contains("Kinds: ")).click();
    h.run_steps(2);
    // The field has the focus: typed there, it comes into sight.
    h.event(egui::Event::Text(words.to_owned()));
    h.run_steps(2);
    (h.get_all_by_label(words).last()).unwrap().click();
    h.run_steps(2);
    // Its list stays open for another.
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
}

/// The open list kept to the span that its menu calls `words`.
fn keep_to(h: &mut Harness<'_, Configuring>, words: &str) {
    use egui_kittest::kittest::by;
    h.get_by_label_contains("Other spans").click();
    h.run_steps(2);
    let choice = by().role(egui::accesskit::Role::Button).label(words);
    h.get(choice).click();
    h.run_steps(4);
}

/// The spans that the open list's menu offers, opened and closed again; none where it has no menu.
fn spans(h: &mut Harness<'_, Configuring>) -> Vec<&'static str> {
    if h.query_by_label_contains("Other spans").is_none() {
        return vec![];
    }
    h.get_by_label_contains("Other spans").click();
    h.run_steps(2);
    let words = ["from A to B", "in the session", "in the transfer"];
    let shown = (words.into_iter())
        .filter(|w| h.query_by_label(w).is_some())
        .collect();
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    shown
}

/// Each item of SWD's kept host that meets `axis`, by id.
fn meeting(axis: &Range<i64>) -> Vec<escapement_tickwave_decode::Id> {
    let all = kept();
    (all.store(all.index("swd").unwrap()).items().values())
        .filter(|i| i.start < axis.end && axis.start <= i.end.unwrap_or(i.start))
        .map(|i| i.id)
        .collect()
}

/// The ids that were decoded for the list of lane `k`, once they are.
fn listed(d: &Decode, k: usize) -> Option<Vec<escapement_tickwave_decode::Id>> {
    match &d.lock().phase {
        Phase::Running(r) => Some(r.listed_store(k)?.items().keys().copied().collect()),
        _ => None,
    }
}

/// The rows a list of SWD's transfers has over `span`, by where they start.
fn transfers_over(span: &Range<i64>) -> usize {
    (of_kind(escapement_tickwave_decoders::swd::TRANSFER).iter())
        .filter(|(_, at)| at.start < span.end && span.start < at.end)
        .count()
}

/// Whatever the window shows of them, a decoder's list has all its items, and keeps to what lies
/// from A to B where the reader says so and there is any. With none of it left it is of all of them
/// again.
#[test]
fn a_list_has_all_there_is_and_keeps_to_the_span_the_reader_says() {
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let first = transfers[0].1.start;
    let length = open().length();
    let mut h = configuring(SWD, 0..length);
    stepped(&mut h, "decoded", finished);
    list(&mut h, "swd");
    let all = listed(&h.state().decode, 0).unwrap();
    assert_eq!(all, meeting(&(0..length)));
    let count = |h: &Harness<'_, Configuring>, says: &str| {
        let drawn = super::texts_of(&h.output().shapes);
        assert!(drawn.iter().any(|t| t == says), "{says}: {drawn:?}");
    };
    let of = escapement_tickwave_decode::grouped(transfers.len() as u64);
    count(&h, &of);
    assert_eq!(spans(&mut h), [""; 0], "nothing else to keep it to yet");
    let marked = first + 100_000..first + 600_000;
    h.state_mut().cursors = Some((marked.end, marked.start));
    h.run_steps(2);
    assert_eq!(spans(&mut h), ["from A to B"]);
    keep_to(&mut h, "from A to B");
    let n = transfers_over(&marked);
    assert!(n > 0 && n < transfers.len(), "{n}");
    assert_eq!(rows(&h).len(), n);
    count(&h, &format!("{n} of {of}"));
    // Nothing was decoded for it: the list has it.
    assert_eq!(listed(&h.state().decode, 0).unwrap(), all);
    h.state_mut().cursors = None;
    h.run_steps(3);
    count(&h, &of);
}

/// What a decoder's chain gives where a list holds too few to have them all: SWD's fixture with
/// `at_most` of them, SWD's list open.
fn too_many(at_most: u64) -> Harness<'static, Configuring> {
    too_many_over(0..open().length(), at_most)
}

/// `too_many`, its list opened over `window`.
fn too_many_over(window: Range<i64>, at_most: u64) -> Harness<'static, Configuring> {
    let options = DecodeOptions {
        list_at_most: at_most,
        ..DecodeOptions::default()
    };
    let mut h = configuring_with(SWD, window, options);
    stepped(&mut h, "decoded", finished);
    let swd = List::Decoder("swd".to_owned());
    h.state_mut().shelf.open(Some(swd));
    h.run_steps(5);
    h
}

/// The span decoded for the list, once it is and stays that.
fn part_of(h: &mut Harness<'_, Configuring>) -> Range<i64> {
    let (mut was, mut same) = (None, 0);
    let now = |d: &Decode| match &d.lock().phase {
        Phase::Running(r) => {
            let listed = r.listed() == Some(escapement_tickwave_present::decoding::Listing::Listed);
            r.list_axis().cloned().filter(|_| listed)
        }
        _ => None,
    };
    let t = Instant::now();
    while same < 8 {
        h.step();
        let at = now(&h.state().decode);
        same = if at.is_some() && at == was {
            same + 1
        } else {
            0
        };
        was = at;
        assert!(t.elapsed() < Duration::from_secs(20), "never settled");
        std::thread::sleep(Duration::from_millis(1));
    }
    was.unwrap()
}

/// How many rows a list of a chain that isn't held whole has, before it has some of them alone.
/// Two thirds of the fixture's 175 transfers are more.
const MOST: u64 = 60;

/// Turns the wheel by so many points where the pointer is.
fn wheel(h: &mut Harness<'_, Configuring>, by: f32) {
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, by),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
}

/// A list too long to have all its rows opens at the window's own with nothing pressed, and says how
/// many there are. The wheel goes through all of them, each once and in order, and only some of them
/// are ever decoded for it.
#[test]
fn a_list_too_long_to_hold_is_scrolled_from_end_to_end() {
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let mut h = too_many(MOST);
    let first = part_of(&mut h);
    assert!(first.end < open().length() / 2 + transfers[0].1.start / 2 || first.start > 0);
    let count = escapement_tickwave_decode::grouped(transfers.len() as u64);
    let drawn = super::texts_of(&h.output().shapes);
    assert!(drawn.contains(&count), "{count}: {drawn:?}");
    assert!(!rows(&h).is_empty(), "with nothing pressed");
    // To its first row, then on by less than what is in sight.
    let mut seen: Vec<String> = Vec::new();
    let place = h
        .get_by_role(egui::accesskit::Role::ListBox)
        .rect()
        .center();
    h.hover_at(place);
    for _ in 0..2_000 {
        part_of(&mut h);
        let shown = rows(&h);
        assert!(!shown.is_empty());
        for (at, says) in &shown {
            // Of one only partly in sight, whole in the next.
            if !seen.contains(says) {
                assert!(seen.is_empty() || at.top() > shown[0].0.top() || seen.len() == 1);
                seen.push(says.clone());
            }
        }
        if seen.len() == transfers.len() {
            break;
        }
        wheel(&mut h, -80.0);
        h.run_steps(12);
        let held = listed(&h.state().decode, 0).map_or(0, |ids| ids.len());
        assert!(held as u64 <= MOST, "{held}");
    }
    assert_eq!(seen.len(), transfers.len());
    let time = |s: &String| s.split_whitespace().next().unwrap().parse::<f64>().unwrap();
    assert!(
        seen.windows(2).all(|w| time(&w[0]) <= time(&w[1])),
        "in order"
    );
}

/// A list too long to hold says how many rows it has where its kinds are counted apart from those it
/// leaves out, and else no figure: the count is of those too.
#[test]
fn a_long_list_says_no_count_that_is_of_hidden_kinds_too() {
    // After those of the foot.
    let figure = |h: &mut Harness<'_, Configuring>| {
        part_of(h);
        let mut drawn = super::texts_of(&h.output().shapes);
        drawn.retain(|says| says.chars().all(|c| c.is_ascii_digit()) && !says.is_empty());
        assert_eq!(drawn[..2], ["175", "144"], "{drawn:?}");
        drawn.split_off(2)
    };
    let mut h = too_many(MOST);
    kinds(&mut h, "all kinds");
    assert_eq!(figure(&mut h), ["875"]);
    kinds(&mut h, "transfer");
    assert_eq!(figure(&mut h), ["700"]);
    kinds(&mut h, "ack");
    assert_eq!(figure(&mut h), [""; 0], "counted with the requests");
}

/// A list that may hold more from now on has all its rows, or as many more as that is, and with
/// less again it has some of them, those in sight among them; and so it goes for one bound again.
#[test]
fn a_list_has_as_many_rows_as_it_may_hold_from_now_on() {
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER).len();
    let mut h = too_many(MOST);
    part_of(&mut h);
    let held = |h: &Harness<'_, Configuring>| listed(&h.state().decode, 0).map_or(0, |l| l.len());
    assert!(held(&h) < 60);
    h.state().decode.list_at_most(200);
    part_of(&mut h);
    let more = held(&h);
    assert!((100..=200).contains(&more), "{more}");
    h.state().decode.list_at_most(u64::MAX);
    part_of(&mut h);
    assert!(held(&h) >= transfers);
    let Configuring {
        decode, decoded, ..
    } = h.state_mut();
    decode.restart(decoded);
    stepped(&mut h, "decoded again", finished);
    part_of(&mut h);
    assert!(held(&h) >= transfers, "{}", held(&h));
    h.state().decode.list_at_most(MOST);
    part_of(&mut h);
    assert!(held(&h) < 60);
    assert!(!rows(&h).is_empty());
}

/// The rows in sight stay where they are as others are decoded around them.
#[test]
fn the_rows_in_sight_stand_as_others_come() {
    let mut h = too_many(MOST);
    let mut was = part_of(&mut h);
    let place = h
        .get_by_role(egui::accesskit::Role::ListBox)
        .rect()
        .center();
    h.hover_at(place);
    let mut others = 0;
    for _ in 0..60 {
        wheel(&mut h, -60.0);
        h.run_steps(12);
        let before = rows(&h);
        let now = part_of(&mut h);
        others += usize::from(now != was);
        was = now;
        let after = rows(&h);
        let moved = |(at, says): &(egui::Rect, String)| {
            let still = after.iter().find(|(_, now)| now == says);
            still.is_none_or(|(now, _)| (now.top() - at.top()).abs() > 0.6)
        };
        let gone: Vec<_> = before.iter().filter(|row| moved(row)).collect();
        assert!(gone.is_empty(), "{gone:?} of {before:?}, {after:?}");
    }
    assert!(others > 2, "others came: {others}");
}

/// Home and End go to such a list's ends, whose rows are decoded then, and the arrows go on from
/// there; N goes to the next item though its row is in another part; and an item selected elsewhere
/// comes into sight.
#[test]
fn the_keys_go_through_a_list_too_long_to_hold() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::by;
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let mut h = too_many(MOST);
    part_of(&mut h);
    let selected = |h: &Harness<'_, Configuring>| {
        let (_, id) = h.state().decoded.chosen.selected.unwrap();
        transfers.iter().position(|(t, _)| *t == id).unwrap()
    };
    h.get(by().role(Role::ListBox)).focus();
    h.run_steps(2);
    let last = transfers.len() - 1;
    for (key, n) in [
        (egui::Key::End, last),
        (egui::Key::ArrowUp, last - 1),
        (egui::Key::Home, 0),
        (egui::Key::ArrowDown, 1),
    ] {
        h.key_press(key);
        h.run_steps(2);
        part_of(&mut h);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert_eq!(selected(&h), n, "{key:?}");
        h.get(by().role(Role::ListBox)).focus();
        h.run_steps(2);
    }
    for n in 2..MOST as usize + 20 {
        h.key_press(egui::Key::N);
        h.run_steps(3);
        part_of(&mut h);
        assert_eq!(selected(&h), n, "N");
    }
    // One selected on the plot, far from the rows there are.
    h.state_mut().decoded.chosen.selected = Some((0, transfers[last - 3].0));
    h.run_steps(3);
    part_of(&mut h);
    let on = h.query_all_by_role(Role::ListBoxOption);
    use egui_kittest::kittest::NodeT;
    let on = on.filter(|n| n.accesskit_node().is_selected() == Some(true));
    assert_eq!(on.count(), 1, "its row is in sight");
}

/// The parts of a transfer are counted together, and few of them may be of one kind: its list reads
/// on until it has some, and fills all the same.
#[test]
fn a_long_list_of_a_kind_that_few_are_of_has_its_rows() {
    // Over a stretch with none, in a low shelf.
    let mut h = too_many_over(385_500_000..400_000_000, 80);
    h.state_mut().shelf.set_height(Some(190.0));
    h.run_steps(3);
    kinds(&mut h, "turnaround");
    kinds(&mut h, "transfer");
    let has = |at: &Range<i64>| {
        let every = of_kind(escapement_tickwave_decoders::swd::TURNAROUND_PART);
        every.iter().filter(|(_, i)| at.contains(&i.start)).count()
    };
    let mut reached = false;
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(1));
        if let Phase::Running(r) = &h.state().decode.lock().phase
            && let (Some(asked), Some(reaches)) = (r.list_axis(), r.list_reaches())
        {
            reached |= has(asked) < has(reaches);
        }
        h.step();
    }
    assert!(reached, "it had enough");
    part_of(&mut h);
    let shown = rows(&h);
    let there = shown.iter().filter(|(_, says)| says.contains("Turnaround"));
    assert!(there.count() > 3, "{shown:?}");
}

/// Dragged by its bar, such a list says about when the rows are that aren't there, and has them once
/// the pointer rests.
#[test]
fn a_long_lists_bar_goes_anywhere_in_it() {
    use egui_kittest::kittest::by;
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let mut h = too_many(MOST);
    part_of(&mut h);
    let bar = by()
        .role(egui::accesskit::Role::Slider)
        .label("Where in the list");
    let bar = h.get(bar).rect();
    h.drag_at(egui::pos2(bar.center().x, bar.top() + 2.0));
    h.run_steps(2);
    h.hover_at(bar.center_bottom());
    h.run_steps(1);
    h.drop_at(bar.center_bottom());
    h.run_steps(2);
    let part = part_of(&mut h);
    assert_eq!(part.end, open().length());
    let (last, says) = rows(&h).pop().unwrap();
    let start = transfers.last().unwrap().1.start;
    assert!(part.contains(&start) && last.bottom() <= bar.bottom() + 0.6);
    let time = escapement_tickwave_present::time(
        &escapement_tickwave_view::format::mapping::Mapping::IDENTITY,
        open().timebase(),
        start,
    );
    assert!(says.trim_start().starts_with(&time), "{says}: {time}");
}

/// What the open list saves, all of it once that is read.
fn saved(h: &mut Harness<'_, Configuring>) -> crate::shelf::Export {
    h.state_mut().shelf.enable_export(true);
    h.run_steps(2);
    h.get_by_label("Save what it shows…").click();
    let t = Instant::now();
    loop {
        h.step();
        if let Some(export) = h.state_mut().shelf.take_export() {
            return export;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "never saved");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Saved or copied, a list too long to have all its rows gives them all, as one that has them does.
#[test]
fn a_list_too_long_to_hold_saves_all_its_rows() {
    let mut whole = too_many(u64::MAX);
    list(&mut whole, "swd");
    let want = saved(&mut whole);
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER).len();
    assert_eq!(want.text.lines().count(), transfers + 1);
    let mut h = too_many(MOST);
    part_of(&mut h);
    let shown = rows(&h);
    let got = saved(&mut h);
    assert_eq!((&got.filename, &got.text), (&want.filename, &want.text));
    h.run_steps(3);
    assert_eq!(rows(&h), shown, "the list stands as it was");
    let name = |h: &Harness<'_, Configuring>, n| h.query_by_label_contains(n).is_some();
    assert!(name(&h, "Save what it shows…") && !name(&h, "Stop saving"));
    h.get_by_label("Copy what it shows").click();
    let t = Instant::now();
    let copied = loop {
        h.step();
        let out = h
            .output()
            .platform_output
            .commands
            .iter()
            .find_map(|c| match c {
                egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            });
        if let Some(text) = out {
            break text;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "never copied");
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(copied, want.text);

    // Another list opened meanwhile saves nothing, and has nothing to stop.
    h.get_by_label("Save what it shows…").click();
    h.step();
    h.state_mut().shelf.open(Some(List::Notes));
    h.run_steps(3);
    assert!(h.state_mut().shelf.take_export().is_none());
    list(&mut h, "swd");
    part_of(&mut h);
    assert!(name(&h, "Save what it shows…") && !name(&h, "Stop saving"));
}

/// A long text goes by its lines, the first and the last of them whole, and is saved whole.
#[test]
fn a_text_too_long_to_hold_goes_by_its_lines() {
    let lines = (0..300).map(|n| format!("line {n:04} of the log\r\n"));
    // The last of them never ends.
    let sent: String = lines.chain(["> ".to_owned()]).collect();
    let end = 700_000_000;
    let open = |most: u64| {
        let options = DecodeOptions {
            list_at_most: most,
            ..DecodeOptions::default()
        };
        let (mut h, dir) = uart_with(&sent, end, UART_TX, options);
        stepped(&mut h, "decoded", finished);
        (h, dir)
    };
    let (mut whole, _dir) = open(u64::MAX);
    reads_as(&mut whole, "tx", &["line 0003 of the log"]);
    let want = saved(&mut whole);
    assert_eq!(want.text.lines().count(), 301);
    assert!(want.text.ends_with("> \n"), "{:?}", want.text);
    let (mut h, _dir) = open(2_000);
    reads_as(&mut h, "tx", &["line 0003 of the log"]);
    part_of(&mut h);
    let has = |h: &Harness<'_, Configuring>, line| h.query_by_label_contains(line).is_some();
    assert!(has(&h, "line 0000 of the log") && !has(&h, "line 0299"));
    let bytes = escapement_tickwave_decode::grouped(sent.len() as u64);
    let drawn = super::texts_of(&h.output().shapes);
    assert!(drawn.contains(&format!("{bytes} bytes")), "{drawn:?}");
    h.get_by_label("Lines").focus();
    h.run_steps(2);
    for (key, line) in [
        (egui::Key::End, "line 0299 of"),
        (egui::Key::Home, "line 0000 of"),
    ] {
        h.key_press(key);
        h.run_steps(2);
        part_of(&mut h);
        assert!(has(&h, line), "{key:?}");
    }
    // Down by pages, no line is left out or cut in two where one part ends.
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..40 {
        part_of(&mut h);
        use egui_kittest::kittest::NodeT;
        for n in h.query_all_by_label_contains(" of the log\\n") {
            let said = n.accesskit_node().label().unwrap();
            seen.insert(said.split("line ").nth(1).unwrap()[..4].to_owned());
        }
        h.key_press(egui::Key::PageDown);
        h.run_steps(2);
    }
    assert_eq!(seen.len(), 300, "{seen:?}");
    let got = saved(&mut h);
    assert_eq!((&got.filename, &got.text), (&want.filename, &want.text));
}

/// Where there are more than a list holds, a stretch from A to B of few enough is decoded for the
/// list alone.
#[test]
fn a_to_b_of_more_than_a_list_holds_is_decoded_for_it_alone() {
    let first = of_kind(escapement_tickwave_decoders::swd::TRANSFER)[0]
        .1
        .start;
    let mut h = too_many(400);
    let marked = first - 1_000..first + 200_000;
    h.state_mut().cursors = Some((marked.start, marked.end));
    h.run_steps(2);
    keep_to(&mut h, "from A to B");
    assert_eq!(part_of(&mut h), marked);
    assert_eq!(listed(&h.state().decode, 0).unwrap(), meeting(&marked));
    assert_eq!(rows(&h).len(), transfers_over(&marked));
    // Shut, it lets that go.
    h.get_by_label("Shut the list").click();
    h.run_steps(3);
    assert!(listed(&h.state().decode, 0).is_none(), "let go");
}

/// SWD, its sessions, and the clock on SWCLK, a chain of its own.
const SESSIONS_CLOCK: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "clock"
decoder = "clock"
version = 1
inputs = { clock = "SWCLK" }
"#;

/// A selected session offers its span to any list. Kept to it, a list stays with that session as
/// one of its rows is selected in the session's place.
#[test]
fn a_list_keeps_to_a_selected_sessions_span() {
    use escapement_tickwave_decoders::sessions::SESSION;
    let mut all = (Recipe::parse(SESSIONS_APART).unwrap())
        .bind(&registry(), &open(), ALL, HostOptions::default())
        .unwrap()
        .host;
    all.run_until(|_| false).unwrap();
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let session = (all.store(all.index("sessions").unwrap()).items().values())
        .filter(|i| i.id.kind == SESSION)
        .map(|i| (i.start, i.end.unwrap(), i.id))
        .find(|s| (3..20).contains(&transfers_over(&(s.0..s.1))))
        .unwrap();
    let within = transfers_over(&(session.0..session.1));
    let mut h = configuring(SESSIONS_APART, session.0 - 10_000..session.0 + 200_000);
    stepped(&mut h, "decoded", finished);
    // A transfer selected, a kind of no summary: no span of its own offered.
    h.state_mut().decoded.chosen.selected = Some((0, transfers[0].0));
    list(&mut h, "swd");
    assert_eq!(spans(&mut h), [""; 0]);
    h.state_mut().decoded.chosen.selected = Some((1, session.2));
    h.run_steps(3);
    assert_eq!(spans(&mut h), ["in the session"]);
    keep_to(&mut h, "in the session");
    let grouped = |n: usize| escapement_tickwave_decode::grouped(n as u64);
    let says = format!("{} of {}", grouped(within), grouped(transfers.len()));
    let said = |h: &Harness<'_, Configuring>| super::texts_of(&h.output().shapes).contains(&says);
    assert!(said(&h), "{says}");
    let row = rows(&h)[1].0.center();
    h.hover_at(row);
    super::click(&mut h, row);
    h.run_steps(3);
    let on = h.state().decoded.chosen.selected.unwrap();
    assert_eq!(on.0, 0, "one of its rows");
    assert!(said(&h), "still {says}");
    assert_eq!(spans(&mut h), ["in the session"]);
}

/// A restart binds the decode again in place, its analyses as the reader has them, its turnaround
/// changed: what the decode started with stays, so "Use the recording's settings" still puts the
/// recording's tables back, and "Use my settings" the reader's.
#[test]
fn a_restart_binds_again_and_keeps_what_the_decode_started_with() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut h = configuring(SWD, 0..1_000_000);
    // Each binding opens the recording: counted, since a worker can bind before a frame sees it.
    let opened = Arc::new(AtomicUsize::new(0));
    let (open, by_worker) = (opening(fixture()), Arc::clone(&opened));
    h.state_mut().decode = Arc::new(Decode::start(
        &h.ctx.clone(),
        DecodeOptions::default(),
        registry(),
        Recipe::parse(SWD).unwrap(),
        move || {
            by_worker.fetch_add(1, Ordering::Relaxed);
            open()
        },
    ));
    let running = |d: &Decode| matches!(d.progress(), Progress::Running(_));
    stepped(&mut h, "bound", running);
    h.run_steps(2);
    super::set_in_form(&mut h, "SWD", &[("Turnaround cycles", "2")]);
    let mine = h.state().decode.recipe();
    assert_ne!(mine, Recipe::parse(SWD).unwrap());
    stepped(&mut h, "bound with the reader's", running);
    let before = opened.load(Ordering::Relaxed);
    let state = h.state_mut();
    state.decode.restart(&mut state.decoded);
    stepped(&mut h, "bound again", running);
    assert_eq!(opened.load(Ordering::Relaxed), before + 1, "opened again");
    h.run_steps(2);
    assert_eq!(h.state().decode.recipe(), mine, "the reader's analyses");
    super::from_host(&mut h, "Use the recording's settings");
    stepped(&mut h, "the recording's", |d| {
        d.recipe() == Recipe::parse(SWD).unwrap()
    });
    stepped(&mut h, "bound", running);
    h.run_steps(2);
    super::from_host(&mut h, "Use my settings");
    stepped(&mut h, "mine again", |d| d.recipe() == mine);
}

/// A decode started with the reader's analyses, kept from another time, and given the recording's:
/// a setting that differs shows the recording's beside it, and its tables can be put back.
#[test]
fn a_decode_started_with_the_readers_analyses_goes_back_to_the_recordings() {
    let mine = SWD.replacen(
        "version = 1\n",
        "version = 1\nsettings = { turnaround = 2 }\n",
        1,
    );
    let (mine, recording) = [&mine, SWD].map(|t| Recipe::parse(t).unwrap()).into();
    let mut h = configuring(SWD, 0..1_000_000);
    h.state_mut().decode = Arc::new(Decode::start(
        &h.ctx.clone(),
        DecodeOptions::default(),
        registry(),
        mine,
        opening(fixture()),
    ));
    h.state().decode.set_recorded(recording.clone());
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::open_form(&mut h, "SWD");
    h.get_by_label("recording's: 1");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    super::from_host(&mut h, "Use the recording's settings");
    stepped(&mut h, "the recording's", |d| d.recipe() == recording);
}

/// The host's menu: "Use the recording's settings" puts the recording's tables back in place
/// of the reader's analyses, a setting changed and a decoder added; it reads "Use my settings"
/// until taken again, which puts the reader's back. It is disabled where the reader's analyses
/// are the recording's, and where the recording has no tables.
#[test]
fn use_the_recordings_settings_and_use_mine_put_each_back() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, by};
    let mut h = configuring(SWD, 0..1_000_000);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    let item = |h: &mut Harness<'_, Configuring>, words: &str| -> bool {
        h.get_by_label(super::HOST_MENU).click();
        h.run_steps(2);
        let enabled = !h
            .get(by().label(words).role(Role::Button))
            .accesskit_node()
            .is_disabled();
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        enabled
    };
    assert!(
        !item(&mut h, "Use the recording's settings"),
        "nothing differs yet"
    );
    let bound = |d: &Decode| match &d.lock().phase {
        Phase::Running(r) => (
            r.host.settings(r.lanes[0].id).int(SettingId(0)).ok(),
            r.lanes.len(),
        ),
        _ => (None, 0),
    };
    // ADIv5 removed, every setting as it was: they differ.
    super::remove_decoder(&mut h, "ADIv5");
    stepped(&mut h, "ADIv5 removed", |d| bound(d) == (Some(1), 1));
    h.run_steps(2);
    assert!(item(&mut h, "Use the recording's settings"));
    super::add_from_list(&mut h, "Clock");
    super::set_in_form(&mut h, "SWD", &[("Turnaround cycles", "2")]);
    assert_eq!(bound(&h.state().decode), (Some(2), 2));
    let mine = h.state().decode.recipe();
    super::from_host(&mut h, "Use the recording's settings");
    stepped(&mut h, "the recording's", |d| {
        d.recipe() == Recipe::parse(SWD).unwrap()
    });
    stepped(&mut h, "bound", |d| bound(d) == (Some(1), 2));
    h.run_steps(2);
    assert!(item(&mut h, "Use my settings"));
    super::from_host(&mut h, "Use my settings");
    stepped(&mut h, "mine again", |d| d.recipe() == mine);
    stepped(&mut h, "bound", |d| bound(d) == (Some(2), 2));
    h.run_steps(2);
    // Nothing kept: "Use the recording's settings" again.
    assert!(item(&mut h, "Use the recording's settings"));
    // Taken again, then a change of the reader's own: what it kept goes.
    super::from_host(&mut h, "Use the recording's settings");
    stepped(&mut h, "the recording's", |d| {
        d.recipe() == Recipe::parse(SWD).unwrap()
    });
    stepped(&mut h, "bound", |d| bound(d) == (Some(1), 2));
    h.run_steps(2);
    super::set_in_form(&mut h, "SWD", &[("Turnaround cycles", "3")]);
    assert_eq!(bound(&h.state().decode), (Some(3), 2));
    assert!(item(&mut h, "Use the recording's settings"));
    // A recording without tables: nothing to go back to, a decoder added or not.
    let mut h = configuring("", 0..1_000_000);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::add_from_list(&mut h, "Clock");
    stepped(&mut h, "added", |d| bound(d).1 == 1);
    h.run_steps(2);
    assert!(!item(&mut h, "Use the recording's settings"));
}

/// A host's own "Add decoder…" on a decode with no analyses: the decoder dialog opens on what can
/// be added once the decode is bound, and as it closes the focus goes back to the plot, which had
/// it.
#[test]
fn add_decoder_opens_the_dialog_once_bound_and_gives_the_focus_back() {
    let mut h = configuring("", 0..1_000_000);
    h.get_by_label_contains("Plot.").focus();
    h.step();
    h.state_mut().add = true;
    h.step();
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(super::DIALOG_STEPS);
    h.get_by_label("Add decoder");
    h.key_press(egui::Key::Escape);
    h.run_steps(super::DIALOG_STEPS);
    assert!(h.query_by_label("Add decoder").is_none(), "closed");
    assert!(
        h.get_by_label_contains("Plot.").is_focused(),
        "the focus back"
    );
}

/// Where the host loads modules, the list has "Load a module…", which only tells the host. A
/// module's decoders then lead the list, which says what came of it, and one that gives none is said
/// why with nothing in the dialog moved. A decoder of a module's takes an id of its name's
/// last part, as a citation's parts end at a slash.
#[test]
fn a_module_loaded_leads_the_add_list() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, by};
    let mut h = configuring("", 0..1_000_000);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::from_host(&mut h, "Add decoder…");
    assert!(h.query_by_label("Load a module…").is_none(), "not offered");
    h.key_press(egui::Key::Escape);
    h.run_steps(super::DIALOG_STEPS);
    h.state_mut().decoded.enable_modules(true);
    super::from_host(&mut h, "Add decoder…");
    let cancel = h.get_by_label("Cancel").rect();
    h.get_by_label("Load a module…").click();
    h.run_steps(2);
    assert!(h.state_mut().decoded.take_module_asked());
    assert!(!h.state_mut().decoded.take_module_asked(), "asked once");

    let tip = "A WASM module of decoders, for this window until it closes";
    h.get_by_label("Load a module…").hover();
    // Past the pointer's rest and the delay before a tip.
    h.run_steps(60);
    assert!(h.query_by_label(tip).is_some());
    let refused = Err("it imports env.now".to_owned());
    h.state_mut().decoded.module_loaded("clock.wasm", refused);
    h.run_steps(2);
    assert!(h.query_by_label(tip).is_none(), "over what came of it");
    h.get_by_label("Couldn't load clock.wasm: it imports env.now");
    assert_eq!(h.get_by_label("Cancel").rect(), cancel, "nothing moved");

    let mut with = registry();
    with.decoders.push(from_a_module());
    let Configuring {
        decode, decoded, ..
    } = h.state_mut();
    decode.set_registry(decoded, with);
    decoded.module_loaded("swd.wasm", Ok(vec!["test/swd".into()]));
    h.run_steps(2);
    h.get_by_label("Loaded test/swd from swd.wasm");
    let first = (h.get_all_by_role(Role::Button))
        .filter_map(|n| n.accesskit_node().label())
        .find(|l| l.contains("SWD") || l.contains("swd"));
    let says = "test/swd, SWCLK SWDIO";
    assert_eq!(first.as_deref(), Some(says), "it leads the list");
    assert!(h.get(by().role(Role::TextInput)).is_focused());
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    h.get_by_label("Add test/swd");
    h.get_by_label("Save").click();
    stepped(&mut h, "added", |d| d.recipe().analyses.len() == 1);
    let added = &h.state().decode.recipe().analyses[0];
    assert_eq!((&*added.id, &*added.decoder), ("swd", "test/swd"));
}

/// "Add decoder…" opens the decoder dialog on what can be added, its field focused, filtered as
/// typed, the field staying where it is as the list shortens: taken, a decoder's form shows in the
/// same dialog, and a stack's has a section a decoder.
/// Cancel closes the dialog, and the list puts what it took first while nothing is typed.
#[test]
fn the_add_list_shows_a_form_in_the_same_dialog() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, by};
    let mut h = configuring(SWD, 0..1_000_000);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::from_host(&mut h, "Add decoder…");
    h.get_by_label("Add decoder");
    assert!(
        h.get(by().role(Role::TextInput)).is_focused(),
        "the field focused"
    );
    // Typed: those that match, the closest first; the dialog shorter, its field where it was.
    let at = h.get(by().role(Role::TextInput)).rect();
    h.get(by().role(Role::TextInput)).type_text("jtg");
    h.run_steps(2);
    assert_eq!(
        h.get(by().role(Role::TextInput)).rect(),
        at,
        "the field stays"
    );
    let shown: Vec<String> = (h.get_all_by_role(Role::Button))
        .filter_map(|n| n.accesskit_node().label())
        .filter(|l| l.contains("JTAG"))
        .collect();
    assert_eq!(shown.first().map(String::as_str), Some("JTAG"), "{shown:?}");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get(by().role(Role::TextInput)).type_text("clock");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    h.get_by_label("Add Clock");
    assert!(
        h.query_by_label("Add decoder").is_none(),
        "in place of the list"
    );
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(
        h.query_by_label("Add Clock").is_none(),
        "Cancel, taller than the list, in reach, and the dialog closed"
    );
    // A stack's form: a section a decoder, by its name.
    super::take_from_list(&mut h, "SWD, ADIv5, MEM-AP, a stack");
    h.get_by_label("Add SWD, ADIv5, MEM-AP");
    for section in ["SWD", "ADIv5", "MEM-AP"] {
        assert!(
            (h.query_all_by_label(section)).any(|n| n.accesskit_node().role() == Role::Label),
            "{section}'s section"
        );
    }
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    // Taken once, Clock comes before the decoders it was listed after while nothing is typed.
    super::from_host(&mut h, "Add decoder…");
    let first = (h.get_all_by_role(Role::Button))
        .filter_map(|n| n.accesskit_node().label())
        .find(|l| ["JTAG", "cJTAG", "Clock"].contains(&l.as_str()));
    assert_eq!(first.as_deref(), Some("Clock"));
}

/// An item under the pointer is washed, and not where a menu lies between them.
#[test]
fn an_item_under_a_menu_is_not_lit() {
    let mut h = configuring(SESSIONS, 377_090_000..377_150_000);
    stepped(&mut h, "decoded", finished);
    h.run_steps(2);
    let p = super::palette();
    // The last frame's boxes of items, by their outlines, and those washed.
    let boxes = |h: &Harness<'_, Configuring>, washed: bool| -> Vec<egui::Rect> {
        (super::flat(&h.output().shapes).iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if washed && r.fill == p.wash => Some(r.rect),
                egui::Shape::Rect(r) if !washed && r.stroke.color == p.ink_2 => Some(r.rect),
                _ => None,
            })
            .collect()
    };
    let item = (boxes(&h, false).into_iter())
        .find(|r| r.width() > 40.0)
        .expect("an item's box");
    h.hover_at(item.center());
    h.run_steps(2);
    let lit = |h: &Harness<'_, Configuring>| boxes(h, true).contains(&item);
    assert!(lit(&h), "{item:?} in {:?}", boxes(&h, true));
    h.state_mut().covered = Some(egui::Rect::from_center_size(
        item.center(),
        egui::vec2(60.0, 60.0),
    ));
    h.run_steps(4);
    assert!(!lit(&h), "lit through the menu");
}

/// The dialog opened from the host's menu by the keys gives the focus back to the menu's button as
/// it closes; opened from a track's name, its first control takes the focus.
#[test]
fn the_dialog_gives_the_focus_back_to_what_opened_it() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, by};
    let mut h = configuring(SWD, 0..1_000_000);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    let host = || by().label(super::HOST_MENU).role(Role::Button);
    h.get(host()).focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    h.get_by_label("Add decoder…").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(super::DIALOG_STEPS);
    h.get_by_label("Add decoder");
    assert!(
        h.query_by_label("Add decoder…").is_none(),
        "the menu closed"
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Add decoder").is_none(), "closed");
    assert!(
        h.get(host()).is_focused(),
        "the focus back on the menu's button"
    );
    super::open_form(&mut h, "SWD");
    let clock = (h.get_all_by_role(Role::ComboBox))
        .find(|n| n.accesskit_node().value().as_deref() == Some("SWCLK"))
        .expect("SWCLK's chooser");
    assert!(clock.is_focused(), "its first control focused");
}

/// The parts row under the wire analysis's own rows is named in the gutter, as they are; ADIv5,
/// which reads no wire, has none.
#[test]
fn the_parts_row_is_named() {
    let mut h = configuring(SWD, 377_000_000..377_300_000);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(3);
    let texts = super::texts_of(&h.output().shapes);
    let named = texts
        .iter()
        .filter(|t| *t == escapement_tickwave_decode::BITS_ROW)
        .count();
    assert_eq!(
        (escapement_tickwave_decode::BITS_ROW, named),
        ("bits", 1),
        "{texts:?}"
    );
}

/// A decoded box draws the fullest of its item's labels that fits it (`present::first_fitting`). The
/// DP read of DPIDR across 170 µs holds its access and acknowledge but not its value, and ADIv5's
/// box for it, longer, its register and value; across 400 µs, the read its port and ADIv5's its
/// register alone.
#[test]
fn a_decoded_box_draws_the_fullest_label_that_fits() {
    let shown = |width: i64| {
        let mut h = configuring(SWD, 377_090_000..377_090_000 + width);
        stepped(&mut h, "bound", |d| {
            matches!(d.progress(), Progress::Running(_))
        });
        // Until ADIv5's box for the read is drawn, whichever of its labels it shows.
        let t = Instant::now();
        while !super::texts_of(&h.output().shapes)
            .iter()
            .any(|t| t.contains("DPIDR"))
        {
            assert!(t.elapsed() < Duration::from_secs(20), "the read drawn");
            h.step();
            std::thread::sleep(Duration::from_millis(1));
        }
        h.run_steps(2);
        super::texts_of(&h.output().shapes)
    };
    let has = |texts: &[String], t: &str| texts.iter().any(|x| x == t);
    let narrow = shown(170_000);
    assert!(has(&narrow, "Read DP 0x00: OK"), "{narrow:?}");
    assert!(!has(&narrow, "Read DP 0x00: OK, 0x6BA02477"), "{narrow:?}");
    assert!(has(&narrow, "DP read DPIDR 0x6BA02477"), "{narrow:?}");
    let wide = shown(400_000);
    assert!(has(&wide, "DP") && has(&wide, "DPIDR"), "{wide:?}");
    assert!(
        !has(&wide, "Read DP 0x00: OK") && !has(&wide, "DP read DPIDR"),
        "{wide:?}"
    );
}

/// The decoder dialog lies inside the screen, 16 points in from either side where the screen is
/// narrow. A stack's form taller than the screen scrolls between its title and its buttons, which
/// stay where they are.
#[test]
fn the_dialog_lies_inside_the_screen_and_scrolls_inside_itself() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::by;
    let (width, height) = (320.0, 300.0);
    let mut h = configuring(SWD, 0..1_000_000);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::take_from_list(&mut h, "SWD, ADIv5, MEM-AP, a stack");
    // Small only once the form is open, as a choice past the list's foot takes no click.
    h.set_size(egui::vec2(width, height));
    h.run_steps(2);
    let title = h.get_by_label("Add SWD, ADIv5, MEM-AP").rect();
    assert!(title.left() >= 16.0 && title.top() >= 16.0, "{title:?}");
    let field = (h.get_all_by_role(Role::TextInput)).map(|n| n.rect().right());
    let right = field.fold(0.0f32, f32::max);
    assert!(right <= width - 16.0, "its fields end {right}");
    let save = h.get(by().label("Save").role(Role::Button)).rect();
    // The dialog's own room under it, and the least round the dialog.
    assert!(save.bottom() <= height - 32.0, "Save in sight: {save:?}");
    let last = |h: &Harness<'_, Configuring>| {
        let fields = h.get_all_by_role(Role::TextInput);
        fields.map(|n| n.rect().bottom()).fold(0.0, f32::max)
    };
    assert!(last(&h) > save.top(), "the form runs past its room");
    // The wheel over what is between them scrolls it.
    let over = egui::pos2(title.center().x, (title.bottom() + save.top()) / 2.0);
    h.event(egui::Event::PointerMoved(over));
    for _ in 0..20 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -200.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(30);
    assert!(last(&h) <= save.top(), "the last field in sight");
    assert_eq!(h.get(by().label("Save").role(Role::Button)).rect(), save);
    assert_eq!(h.get_by_label("Add SWD, ADIv5, MEM-AP").rect(), title);
}

/// From nothing decoded: SWD added with its ports bound by name, ADIv5 stacked on it, each gone
/// from the Add list once added and the SWD preset with them, and ADIv5 removed with what reads
/// it.
#[test]
fn decoders_are_added_stacked_and_removed_from_the_dialog() {
    let mut h = configuring("", 0..1_000_000);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::add_from_list(&mut h, "SWD");
    let recipe = h.state().decode.recipe();
    assert_eq!(recipe.analyses.len(), 1);
    assert_eq!(
        recipe.analyses[0].inputs,
        [
            (
                "SWCLK".to_owned(),
                recipe::Input::Channel("SWCLK".to_owned())
            ),
            (
                "SWDIO".to_owned(),
                recipe::Input::Channel("SWDIO".to_owned())
            ),
        ],
        "each port bound to the channel of its name"
    );
    // Whether "Add decoder…" offers `words`, its list opened and put away again.
    let offered = |h: &mut Harness<'_, Configuring>, words: &str| {
        super::from_host(h, "Add decoder…");
        let there = h.query_by_label(words).is_some();
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        there
    };
    // SWD again on the same channels: refused, saying so in its form, and nothing added.
    super::add_from_list(&mut h, "SWD");
    h.get_by_label("Not done: SWD on SWCLK and SWDIO is here already");
    assert_eq!(h.state().decode.recipe().analyses.len(), 1);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    super::add_from_list(&mut h, "ADIv5 on SWD");
    assert!(!offered(&mut h, "ADIv5 on SWD"), "offered once");
    super::add_from_list(&mut h, "MEM-AP on ADIv5");
    assert!(!offered(&mut h, "MEM-AP on ADIv5"), "offered once");
    let ids =
        |d: &Decode| -> Vec<String> { d.recipe().analyses.iter().map(|a| a.id.clone()).collect() };
    assert_eq!(ids(&h.state().decode), ["swd", "adiv5", "mem-ap"]);
    stepped(&mut h, "decoded", finished);
    let names: Vec<_> = counted(&h.state().decode)
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names, ["SWD", "ADIv5", "MEM-AP"]);
    assert!(counted(&h.state().decode).iter().all(|(_, n)| *n > 0));
    // The window derived again since, so it draws the analyses added too.
    stepped(&mut h, "the window drawn with MEM-AP", |d| {
        matches!(&d.lock().phase, Phase::Running(r) if r.chains[0].drawn.as_ref()
            .is_some_and(|c| r.host.window_run(c.id, r.lanes[2].id).is_some()))
    });

    // Each of the preset's decoders is here on its channels.
    assert!(!offered(&mut h, "SWD, ADIv5, MEM-AP, a stack"));
    // ADIv5 removed from its track's ⋯, with MEM-AP, which reads it.
    super::remove_decoder(&mut h, "ADIv5");
    stepped(&mut h, "bound again", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    assert_eq!(ids(&h.state().decode), ["swd"]);
    h.run_steps(2);
    assert!(
        offered(&mut h, "SWD, ADIv5, MEM-AP, a stack"),
        "offered again"
    );
}

/// A recipe that differs from the running one only in its tables' order takes moves, never
/// binding afresh: each sibling group into its place, the tracks following, the lanes keeping
/// their runs.
#[test]
fn a_recipe_in_another_order_is_taken_as_moves() {
    use escapement_tickwave_present::decoding::{Change, Taking};
    let open = opening(fixture());
    let recipe = Recipe::parse(SESSIONS_CLOCK).unwrap();
    let mut r = Running::bind(&open, &registry(), &recipe, &DecodeOptions::default()).unwrap();
    let runs = |r: &Running| {
        r.lanes
            .iter()
            .map(|l| r.host.run_id(l.id))
            .collect::<Vec<_>>()
    };
    let before = runs(&r);
    assert_eq!(r.stack_order(), [0, 1, 2]);
    let mut other = recipe.clone();
    other.analyses.rotate_right(1);
    let ids: Vec<&str> = other.analyses.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["clock", "swd", "sessions"]);
    let taking = r.recipe_changes(&recipe, &other).unwrap();
    let Taking::Changes(changes) = &taking else {
        panic!("{taking:?}");
    };
    assert!(
        !changes.is_empty() && changes.iter().all(|c| matches!(c, Change::Move(..))),
        "{changes:?}"
    );
    let (mut now, mut refused) = (recipe.clone(), None);
    assert_eq!(
        r.take_recipe(&mut now, &other, &mut refused, &registry()),
        None
    );
    assert_eq!((refused, now), (None, other.clone()));
    assert_eq!(r.stack_order(), [2, 0, 1]);
    assert_eq!(runs(&r), before, "no pass starts again");
    assert!(r.recipe_differs(&recipe, &other));
    assert!(!r.recipe_differs(&other, &other));
}

/// The moves a recipe in another order takes, exactly: the roots' group first, then each group
/// stacked on a lane in the lanes' order, every lane in a group that moves placed in turn; then
/// the tables in its order. Tables that share an id are refused before any move. The analyses as
/// the reader has them, holding a table twice, are not the same tables, and keep their order.
#[test]
fn moves_go_group_by_group() {
    use escapement_tickwave_present::decoding::{Change, Taking};
    let open = opening(fixture());
    let adi = "\n[[decode]]\nid = \"adi\"\ndecoder = \"adiv5\"\nversion = 1\n\
               inputs = { transfers = { analysis = \"swd\" } }\n";
    let recipe = Recipe::parse(&format!("{SESSIONS_CLOCK}{adi}")).unwrap();
    let mut r = Running::bind(&open, &registry(), &recipe, &DecodeOptions::default()).unwrap();
    let mut other = recipe.clone();
    other.analyses.reverse();
    let taking = r.recipe_changes(&recipe, &other).unwrap();
    let Taking::Changes(changes) = taking else {
        panic!("{taking:?}");
    };
    let moves = [(2, 0), (0, 1), (3, 0), (1, 1)].map(|(k, at)| Change::Move(k, at));
    assert_eq!(changes, moves);
    let mut twice = other.clone();
    twice.analyses.push(other.analyses[0].clone());
    let (mut now, mut refused) = (recipe.clone(), None);
    assert_eq!(
        r.take_recipe(&mut now, &twice, &mut refused, &registry()),
        None
    );
    assert_eq!(
        (refused.as_deref(), &now),
        (Some("adi: an analysis named adi is already added"), &recipe)
    );
    assert_eq!(
        r.take_recipe(&mut now, &other, &mut refused, &registry()),
        None
    );
    assert_eq!((&refused, &now), (&None, &other));
    assert_eq!(r.stack_order(), [2, 0, 3, 1]);
    let mut doubled = other.clone();
    doubled.analyses.push(other.analyses[0].clone());
    let mut now = doubled.clone();
    r.take_recipe(&mut now, &other, &mut refused, &registry());
    assert_eq!((refused, now), (None, doubled));
}

/// Analyses added together stop at the first refused: it says why, and none after it joins,
/// though it would bind alone. One added later that binds clears the refusal.
#[test]
fn analyses_added_stop_at_the_first_refused() {
    use escapement_tickwave_present::decoding::Change;
    let open = opening(fixture());
    let mut recipe = Recipe::parse(SWD).unwrap();
    let mut r = Running::bind(&open, &registry(), &recipe, &DecodeOptions::default()).unwrap();
    let added = Recipe::parse(
        r#"
[[decode]]
id = "bad"
decoder = "swd"
version = 1
inputs = { SWCLK = "NOPE", SWDIO = "SWDIO" }

[[decode]]
id = "good"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#,
    )
    .unwrap();
    let mut refused = None;
    let removed = r.apply(Change::Add(added), &mut recipe, &mut refused, &registry());
    assert!(removed.is_none());
    assert!(refused.is_some(), "the first is refused");
    assert_eq!(r.lanes.len(), 2, "SWD and ADIv5, and nothing added");
    let ids: Vec<&str> = recipe.analyses.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["swd", "adi"]);
    // One that binds, added after, clears the refusal: SWD with its channels the other way
    // round, which no analysis here is.
    let good = Recipe::parse(
        r#"
[[decode]]
id = "good"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWDIO", SWDIO = "SWCLK" }
"#,
    )
    .unwrap();
    assert!(
        r.apply(Change::Add(good), &mut recipe, &mut refused, &registry())
            .is_none()
    );
    assert_eq!(refused, None, "the refusal goes once an add binds");
    assert_eq!(r.lanes.len(), 3);
}

/// What each track draws over `window`, by lane: its items there as boxes, and the items its
/// rows' density counts there.
fn drawn(d: &Decode, window: &Range<i64>) -> Vec<(usize, u64)> {
    match &d.lock().phase {
        Phase::Running(r) => (0..r.lanes.len())
            .map(|k| {
                let src = r.source(k, window);
                let per = (window.end - window.start) as f64 / 1000.0;
                let rows = (0..src.density.rows().len()).map(|row| {
                    let scale = src.density.row_scale(row, per);
                    src.density
                        .row_count(row, scale, window.start, window.end)
                        .0
                });
                (src.items.len(), rows.sum())
            })
            .collect(),
        _ => vec![],
    }
}

/// A decoder added at run time, from nothing decoded: SWD's track draws, and once ADIv5 is added
/// on it, both tracks draw, as a recipe given at the start draws them: over a window of the
/// capture's first reads, their items, and over the whole recording, their rows' density.
#[test]
fn a_decoder_added_at_run_time_draws_and_the_one_it_reads_still_does() {
    for window in [376_700_000..377_700_000, 0..523_583_100] {
        added_at_run_time(window);
    }
}

fn added_at_run_time(window: Range<i64>) {
    let mut h = configuring("", window.clone());
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::add_from_list(&mut h, "SWD");
    // Boxes in the narrow window, density over the whole recording.
    let narrow = window.end - window.start < 10_000_000;
    let shows = |d: &Decode, lanes: usize| {
        let n = drawn(d, &window);
        n.len() == lanes
            && (n.iter()).all(|&(items, rows)| if narrow { items > 0 } else { rows > 0 })
    };
    stepped(&mut h, "SWD draws", |d| finished(d) && shows(d, 1));
    super::add_from_list(&mut h, "ADIv5 on SWD");
    let t = Instant::now();
    while !(finished(&h.state().decode) && shows(&h.state().decode, 2)) {
        h.step();
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "both draw over {window:?}: {:?}",
            drawn(&h.state().decode, &window)
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// One table, as a decoder dialog adds one: `inputs` a channel each, or `@` and the analysis it
/// reads.
fn table(id: &str, decoder: &str, inputs: &[(&str, &str)]) -> Recipe {
    let inputs = (inputs.iter())
        .map(|&(port, i)| {
            let i = match i.strip_prefix('@') {
                Some(up) => recipe::Input::Analysis(up.to_owned()),
                None => recipe::Input::Channel(i.to_owned()),
            };
            (port.to_owned(), i)
        })
        .collect();
    let a = recipe::Analysis {
        id: id.to_owned(),
        decoder: decoder.to_owned(),
        version: 1,
        label: None,
        inputs,
        settings: vec![],
    };
    Recipe { analyses: vec![a] }
}

/// An analysis one bound stands for already, the same decoder on the same inputs whatever its
/// settings, isn't added again: alone it is refused, saying so; in a stack, the rest of the stack
/// reads the one bound; a stack all of it bound is refused. One on other inputs is added. The Add
/// list offers neither the decoder on the analysis it reads already nor the stack.
#[test]
fn an_analysis_one_bound_stands_for_is_not_added_again() {
    use escapement_tickwave_present::decoding::{Change, not_bound, tab_added};
    let reg = registry();
    let open = opening(fixture());
    let mut recipe = Recipe::parse(SWD).unwrap();
    let mut r = Running::bind(&open, &reg, &recipe, &DecodeOptions::default()).unwrap();
    let mut refused = None;
    // As the decoder dialog adds them.
    let add =
        |r: &mut Running, recipe: &mut Recipe, refused: &mut Option<String>, added: Recipe| {
            match tab_added(recipe, r.generators(), &added, &reg) {
                Ok(rest) => assert!(r.apply(Change::Add(rest), recipe, refused, &reg).is_none()),
                Err(why) => *refused = Some(why),
            }
        };
    let ids =
        |recipe: &Recipe| -> Vec<String> { recipe.analyses.iter().map(|a| a.id.clone()).collect() };
    let entry = |name: &str| {
        reg.decoders
            .iter()
            .position(|e| e.definition().name.as_ref() == name)
            .unwrap()
    };
    let offered = |r: &Running, recipe: &Recipe| -> Vec<(usize, usize)> {
        r.fits(&reg, recipe)
            .into_iter()
            .map(|(k, e, _)| (k, e))
            .collect()
    };
    assert!(
        !offered(&r, &recipe).contains(&(0, entry("adiv5"))),
        "ADIv5 reads SWD already"
    );
    assert!(offered(&r, &recipe).contains(&(1, entry("mem-ap"))));
    let adiv5 = table("adiv5", "adiv5", &[("transfers", "@swd")]);
    add(&mut r, &mut recipe, &mut refused, adiv5);
    assert_eq!(refused.as_deref(), Some("ADIv5 on SWD is here already"));
    assert_eq!(
        (r.lanes.len(), ids(&recipe)),
        (2, vec!["swd".into(), "adi".into()])
    );
    // Other settings make no other analysis.
    let mut idr = table("adiv5", "adiv5", &[("transfers", "@swd")]);
    idr.analyses[0].settings = vec![("idr".into(), Setting::List(vec![0x2477_0011]))];
    add(&mut r, &mut recipe, &mut refused, idr);
    assert_eq!(refused.as_deref(), Some("ADIv5 on SWD is here already"));
    // The SWD preset: its SWD and ADIv5 are here, so MEM-AP alone is added, reading this ADIv5.
    let preset = &reg
        .presets
        .iter()
        .find(|p| p.name == "SWD, ADIv5, MEM-AP")
        .unwrap()
        .recipe;
    let on = preset.on_channels(&reg, &r.channels, |c| c);
    assert!(
        not_bound(&recipe, &on, &reg).is_ok(),
        "offered while MEM-AP is not here"
    );
    add(&mut r, &mut recipe, &mut refused, on.clone());
    assert_eq!(refused, None);
    assert_eq!(ids(&recipe), ["swd", "adi", "mem"]);
    assert_eq!(
        recipe.analyses[2].inputs,
        [(
            "accesses".to_owned(),
            recipe::Input::Analysis("adi".to_owned())
        )]
    );
    assert_eq!(r.lanes.len(), 3);
    assert!(!offered(&r, &recipe).contains(&(1, entry("mem-ap"))));
    assert_eq!(
        not_bound(&recipe, &on, &reg).map(|_| ()),
        Err("each decoder of it is here already".to_owned()),
        "not offered with every decoder of it here"
    );
    add(&mut r, &mut recipe, &mut refused, on);
    assert_eq!(
        refused.as_deref(),
        Some("each decoder of it is here already")
    );
    assert_eq!(r.lanes.len(), 3);
    // SWD on its channels the other way round is another analysis.
    let other = table("swd", "swd", &[("SWCLK", "SWDIO"), ("SWDIO", "SWCLK")]);
    add(&mut r, &mut recipe, &mut refused, other);
    assert_eq!(refused, None);
    assert_eq!(ids(&recipe), ["swd", "adi", "mem", "swd-2"]);
}

/// A sidecar the host opens with a generator named `swd`, as the SWD example's is: SWD added as
/// the decoder dialog adds it takes `swd-2`, which the sidecar's tables may take, and the ADIv5
/// added on it reads `swd-2`. Opened without the generator, SWD takes `swd`.
#[test]
fn an_analysis_added_takes_no_name_of_a_generator_in_the_sidecar() {
    use escapement_tickwave_present::decoding::{Change, tab_added};
    use escapement_tickwave_view::format::annotations::Included;
    let reg = registry();
    let id = open().content_id().unwrap();
    let head = format!(
        "{{\"format\":\"tickwave-annotations/1\",\"source\":\"swd\",\"recording_id\":\"{id}\"}}\n"
    );
    let ids = |generator: bool| {
        let hand = format!(
            "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n{}",
            if generator {
                "include = [\"identify-swd.swd.jsonl\"]\n"
            } else {
                ""
            }
        );
        let head = head.clone();
        let open = move || -> Result<Arc<Recording>, crate::BindFailure> {
            let file = std::fs::File::open(fixture())?;
            let rec = Recording::open(Arc::new(file), Cache::new(64 << 20))?;
            let included = [Included {
                name: "identify-swd.swd.jsonl",
                text: &head,
            }];
            Ok(Arc::new(rec.with_sidecar(
                &hand,
                &included[..usize::from(generator)],
            )?))
        };
        let mut recipe = Recipe { analyses: vec![] };
        let mut r = Running::bind(&open, &reg, &recipe, &DecodeOptions::default()).unwrap();
        let mut refused = None;
        let mut add = |r: &mut Running, recipe: &mut Recipe, added: Recipe| {
            let rest = tab_added(recipe, r.generators(), &added, &reg).unwrap();
            assert!(
                r.apply(Change::Add(rest), recipe, &mut refused, &reg)
                    .is_none()
            );
            assert_eq!(refused, None);
        };
        add(
            &mut r,
            &mut recipe,
            table("swd", "swd", &[("SWCLK", "SWCLK"), ("SWDIO", "SWDIO")]),
        );
        // ADIv5 on the SWD added, by the id it took.
        let up = format!("@{}", recipe.analyses[0].id);
        add(
            &mut r,
            &mut recipe,
            table("adi", "adiv5", &[("transfers", &up)]),
        );
        let named: &[&str] = if generator { &["swd"] } else { &[] };
        assert_eq!(r.generators(), named);
        (recipe.analyses.iter())
            .map(|a| (a.id.clone(), a.inputs.clone()))
            .collect::<Vec<_>>()
    };
    let reads = |up: &str| {
        vec![(
            "transfers".to_owned(),
            recipe::Input::Analysis(up.to_owned()),
        )]
    };
    let wire = || {
        vec![
            (
                "SWCLK".to_owned(),
                recipe::Input::Channel("SWCLK".to_owned()),
            ),
            (
                "SWDIO".to_owned(),
                recipe::Input::Channel("SWDIO".to_owned()),
            ),
        ]
    };
    assert_eq!(
        ids(true),
        [
            ("swd-2".to_owned(), wire()),
            ("adi".to_owned(), reads("swd-2"))
        ]
    );
    assert_eq!(
        ids(false),
        [("swd".to_owned(), wire()), ("adi".to_owned(), reads("swd"))]
    );
}

/// The tracks lie in the stack's order: each analysis right under the one it reads, whenever it
/// was added, those on one analysis in the order they were.
#[test]
fn the_tracks_follow_the_stack_whenever_an_analysis_was_added() {
    use escapement_tickwave_present::decoding::Change;
    let reg = registry();
    let open = opening(fixture());
    let mut recipe = Recipe::parse(SWD).unwrap();
    let mut r = Running::bind(&open, &reg, &recipe, &DecodeOptions::default()).unwrap();
    let mut refused = None;
    for t in [
        table("sessions", "swd-sessions", &[("transfers", "@swd")]),
        table("mem", "mem-ap", &[("accesses", "@adi")]),
    ] {
        r.apply(Change::Add(t), &mut recipe, &mut refused, &reg);
        assert_eq!(refused, None);
    }
    let names = |r: &Running| -> Vec<String> {
        r.stack_order()
            .into_iter()
            .map(|k| r.lanes[k].name.clone())
            .collect()
    };
    let bound: Vec<&str> = r.lanes.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(bound, ["SWD", "ADIv5", "SWD sessions", "MEM-AP"]);
    assert_eq!(names(&r), ["SWD", "ADIv5", "MEM-AP", "SWD sessions"]);
}

/// After a setting changes, a window the new pass has not reached derives ahead of it, however
/// long, where the pass before counted few enough items there: provisional until the pass is
/// past it.
#[test]
fn a_window_ahead_of_a_pass_after_a_change_derives_on_the_count_before_it() {
    let recipe = Recipe::parse(SWD).unwrap();
    let options = DecodeOptions::default();
    let mut r = Running::bind(&opening(fixture()), &registry(), &recipe, &options).unwrap();
    while r.host.step().unwrap() | r.after_step() {}
    let all = kept();
    let last = (all.store(all.index("swd").unwrap()).items().values())
        .last()
        .unwrap()
        .start;
    // A narrow window in ticks, which a slow axis makes seconds long: the rule for a window ahead
    // of the pass with nothing counted would wait for the pass.
    let asked = Asked {
        window: last - 20_000..last + 20_000,
        width: 1000.0,
        per_second: 1.0,
    };
    let turnaround = [("turnaround".to_owned(), Setting::Int(1))];
    let estimated = |r: &crate::decode::Running| -> Vec<u64> {
        let count = |l: &crate::decode::Lane| l.estimate.as_ref().map_or(0, |e| e.items());
        r.lanes.iter().map(count).collect()
    };
    r.rebind(0, &turnaround).unwrap();
    assert!(r.lanes.iter().all(|l| l.tally.items() == 0));
    let full = estimated(&r);
    assert!(full.iter().all(|&n| n > 0), "{full:?}");
    // Changed again before the new pass finishes: what it counted is cut short.
    r.rebind(0, &turnaround).unwrap();
    assert_eq!(estimated(&r), full, "the finished pass's count stays");
    r.ask(&asked).unwrap();
    let pending = r.chains[0]
        .pending
        .as_ref()
        .expect("derived on the count before");
    assert!(pending.provisional, "ahead of the pass, without context");
    let derived = pending.id;
    // The whole recording over a few points, crowded by the count before: not derived, where the
    // new pass's empty count would have it.
    let crowded = Asked {
        window: 0..open().length(),
        width: 50.0,
        per_second: 1.0,
    };
    r.ask(&crowded).unwrap();
    assert_eq!(r.chains[0].pending.as_ref().map(|c| c.id), Some(derived));
    for l in &mut r.lanes {
        l.estimate = None;
    }
    r.rebind(0, &turnaround).unwrap();
    assert!(
        r.lanes.iter().all(|l| l.estimate.is_none()),
        "no finished pass, no estimate"
    );
    r.ask(&asked).unwrap();
    assert!(
        r.chains[0].pending.is_none(),
        "without it, the window waits for the pass"
    );
}

/// A setting changed while a window of a few transfers shows, on a recording decoded through: the
/// time from the change to the window drawn with the new pass's items (derived ahead of the pass,
/// provisional), to it drawn exact once the pass is past it, and to the pass's end. The change
/// rebinds the first analysis with the settings it has, so every round decodes the same. Run as
/// `frame_times` is: TICKWAVE_DECODE_REC and TICKWAVE_DECODE_RECIPE name a recording and its
/// recipe, the fixture and SWD where unset.
#[test]
#[ignore = "timing: run alone, under taskset"]
fn rebind_latency() {
    let real = Real::open();
    let whole = 0..real.length;
    cpu_cap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1920.0, 600.0))
        .build_ui_state(
            |ui, v: &mut Stepped| {
                let palette = palette();
                v.ready = ready(v);
                let r = ui.add(
                    Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                        .lanes(&v.lanes)
                        .decoded(&v.decode, &mut v.decoded)
                        .shelf(&mut v.shelf),
                );
                v.drawn = Graph::shown(&r).map(|s| (s, 0.0));
            },
            {
                let ctx = egui::Context::default();
                Stepped {
                    viewer: Viewer::open(&ctx, &real.path).unwrap(),
                    state: ViewState {
                        window: Window::At(whole.clone()),
                        ..ViewState::default()
                    },
                    decode: real.start(&ctx),
                    decoded: DecodeState::default(),
                    cursors: crate::Cursors::default(),
                    shelf: ShelfState::default(),
                    lanes: real.lanes.clone(),
                    drawn: None,
                    ready: false,
                }
            },
        );
    let mut next = Instant::now();
    let t = Instant::now();
    while !finished(&h.state().decode) {
        assert!(t.elapsed() < Duration::from_secs(300), "the pass finished");
        h.step();
        pace(&mut next);
    }
    let from = {
        let g = h.state().decode.lock();
        let Phase::Running(r) = &g.phase else {
            unreachable!("decoding");
        };
        first_after(&r.lanes[0].tally, real.length / 2, real.length).expect("an item")
    };
    let window = from..from + real.us(400.0);
    h.state_mut().state.window = Window::At(window.clone());
    while !h.state().ready {
        assert!(
            t.elapsed() < Duration::from_secs(300),
            "settled at the start"
        );
        h.step();
        pace(&mut next);
    }
    let settings = h.state().decode.recipe().analyses[0].settings.clone();
    let exact = |h: &Harness<'_, Stepped>| {
        let g = h.state().decode.lock();
        matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.as_ref().is_some_and(|c| !c.provisional))
    };
    let (mut shown, mut settled, mut replayed) = (vec![], vec![], vec![]);
    for _ in 0..3 {
        {
            let mut g = h.state().decode.lock();
            let Phase::Running(r) = &mut g.phase else {
                unreachable!("decoding");
            };
            r.rebind(0, &settings).unwrap();
        }
        h.state().decode.wake();
        let t = Instant::now();
        let (mut first, mut whole) = (None, None);
        loop {
            h.step();
            if first.is_none() && h.state().ready {
                first = Some(t.elapsed());
            }
            if whole.is_none() && h.state().ready && exact(&h) {
                whole = Some(t.elapsed());
            }
            if first.is_some() && whole.is_some() && finished(&h.state().decode) {
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(300), "decoded again");
            pace(&mut next);
        }
        shown.extend(first);
        settled.extend(whole);
        replayed.push(t.elapsed());
    }
    println!("to items in the window: {}", quantiles(&mut shown));
    println!("to the window exact:    {}", quantiles(&mut settled));
    println!("to the pass's end:      {}", quantiles(&mut replayed));
}

/// A click or a drag on a decoded track gives the plot the keys, as one on the plot does: → then
/// moves the window on.
#[test]
fn a_press_on_a_track_gives_the_plot_the_keys() {
    for dragged in [false, true] {
        let mut h = framed(2_000_000..2_100_000, false);
        let (shown, top) = h.state().drawn.clone().unwrap();
        let at = egui::pos2((shown.plot.start + shown.plot.end) / 2.0, top + 12.0);
        match dragged {
            true => super::drag(&mut h, at, egui::vec2(-40.0, 0.0), 4),
            false => {
                h.event(egui::Event::PointerMoved(at));
                h.step();
                for pressed in [true, false] {
                    h.event(egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
        }
        h.run_steps(30);
        assert!(
            h.get_by_label_contains("Plot.").is_focused(),
            "dragged: {dragged}"
        );
        let Window::At(before) = h.state().state.window.clone() else {
            panic!("a window of its own: {:?}", h.state().state.window);
        };
        h.key_press(egui::Key::ArrowRight);
        h.run_steps(30);
        let Window::At(moved) = h.state().state.window.clone() else {
            panic!("a window of its own: {:?}", h.state().state.window);
        };
        assert!(moved.start > before.start, "dragged: {dragged}, {moved:?}");
    }
}

/// Once its decode has drawn the window and finished, the graph asks for no more frames: the
/// worker, woken by each frame's window, finds the same window and nothing to do, and asks for
/// none, even after a pause longer than the pass's repaints are apart. Another window the decoded
/// chain covers, which the worker has nothing more to run for, still gets one frame from it, to
/// draw what the worker made of it.
#[test]
fn a_decoded_graph_at_rest_asks_for_no_frames() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut h = framed(2_000_000..2_100_000, false);
    // On the harness's own context, so the worker's repaints reach it, counted by the thread
    // that asks.
    let ctx = h.ctx.clone();
    let asked = Arc::new(AtomicUsize::new(0));
    let by_worker = Arc::clone(&asked);
    ctx.set_repaint_observer(move |_| {
        if std::thread::current().name() == Some("tickwave decode") {
            by_worker.fetch_add(1, Ordering::Relaxed);
        }
    });
    h.state_mut().viewer = Viewer::open(&ctx, &fixture()).unwrap();
    h.state_mut().decode = decoding(&ctx, SWD);
    let t = Instant::now();
    loop {
        h.step();
        let drawn = {
            let g = h.state().decode.lock();
            // The exact window drawn, and none on its way.
            matches!(&g.phase, Phase::Running(r) if r.chains[0].pending.is_none()
                && r.chains[0].drawn.as_ref().is_some_and(|c| !c.provisional))
        };
        if drawn && finished(&h.state().decode) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "drawn");
        std::thread::sleep(Duration::from_millis(2));
    }
    // A frame apart, so a repaint the worker asks for lands before the next frame.
    if let Err(e) = h.try_run_realtime() {
        panic!("{e}");
    }
    let frame = Duration::from_secs_f32(1.0 / 60.0);
    // The repaints the worker asks for after a frame `pause` after the last, waiting up to five
    // seconds for `want` of them, then a frame more for any beyond.
    let after = |h: &mut Harness<'_, Framed>, pause: Duration, want: usize| {
        std::thread::sleep(pause);
        asked.store(0, Ordering::Relaxed);
        h.step();
        let t = Instant::now();
        while asked.load(Ordering::Relaxed) < want && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(frame);
        asked.load(Ordering::Relaxed)
    };
    assert_eq!(after(&mut h, frame, 0), 0, "a frame at rest");
    let pause = DecodeOptions::default().repaint_every + frame;
    assert_eq!(after(&mut h, pause, 0), 0, "after a pause");
    h.state_mut().state.window = Window::At(2_001_000..2_101_000);
    assert_eq!(after(&mut h, frame, 1), 1, "another window");
}

/// Tab from the plot goes all the way round and back to it, and every node it focuses on the way
/// has a name: the tracks take clicks, not the focus.
#[test]
fn tab_goes_round_the_decoded_graph_by_named_stops() {
    use egui_kittest::kittest::{NodeT as _, by};
    let mut h = configuring(SWD, 2_000_000..2_100_000);
    stepped(&mut h, "finished", finished);
    h.run_steps(2);
    let plot = |label: &str| label.starts_with("Plot.");
    let mut stops = vec![];
    let mut round = false;
    for _ in 0..40 {
        h.key_press(egui::Key::Tab);
        h.step();
        let focused = h.query(by().predicate(|n| n.is_focused()));
        let label = focused.and_then(|n| n.accesskit_node().label());
        if label
            .as_deref()
            .is_some_and(|l| plot(l) && !stops.is_empty())
        {
            round = true;
            break;
        }
        stops.push(label);
    }
    assert!(
        stops
            .first()
            .is_some_and(|l| l.as_deref().is_some_and(plot)),
        "{stops:?}"
    );
    assert!(round, "round: {stops:?}");
    for name in [
        "Height of SWCLK",
        "SWD",
        "ADIv5",
        "find",
        "errors",
        "175 SWD",
    ] {
        assert!(
            stops.contains(&Some(name.to_owned())),
            "{name} in {stops:?}"
        );
    }
    assert!(
        stops
            .iter()
            .all(|l| l.as_ref().is_some_and(|l| !l.is_empty())),
        "{stops:?}"
    );
}

#[test]
fn the_selected_session_cut_at_eof_keeps_its_start_and_has_no_duration() {
    use escapement_tickwave_decode::Id;
    use escapement_tickwave_decoders::sessions::SESSION;
    let mut h = configuring(
        &format!("{SESSIONS}\nsettings = {{ pause = \"20 s\" }}"),
        377_084_557..377_294_557,
    );
    stepped(&mut h, "decoded", finished);
    h.state_mut().decoded.chosen.selected = Some((1, Id::new(SESSION, 377_095_057)));
    h.state_mut().shelf.show_item();
    h.run_steps(3);
    let s = h.state().decode.selected(&h.state().decoded).unwrap();
    assert_eq!(s.start, 377_094_557);
    assert_eq!(s.end, None);
    h.get_by_label("end not recorded (recording ended)");
}

/// What `uart_lines`' TX and RX send, and the lines its list reads each as.
const TX: (&str, &[&str]) = (
    "hello from TX\r\n\tand a tab\r\n",
    &["  hello from TX\\n", "  \\tand a tab\\n"],
);
const RX: (&str, &[&str]) = ("ok, go on\r\n", &["  ok, go on\\n"]);
/// Where the recording of them ends, both sent.
const UART_END: i64 = 2_700_000;

/// A UART's two lines at 115,200 baud, 8 data bits, no parity and 1 stop bit, on 1 ns ticks: TX's
/// text, `tx`, from 100 µs on, and RX's from 1.5 ms; the recording ends at `end`.
fn uart_lines(tx: &str, end: i64) -> Vec<u8> {
    uart_sent([(100_000, tx), (1_500_000, RX.0)], end)
}

/// `uart_lines`, each line's text sent from the tick beside it on.
fn uart_sent(sent: [(i64, &str); 2], end: i64) -> Vec<u8> {
    lines_and_supply(&["TX", "RX"], &sent, &[], end)
}

/// `lines` with the text that each sends from a time on, as `uart_sent`, and a voltage of `supply`
/// from the start to `end`, where that has samples.
fn lines_and_supply(lines: &[&str], sent: &[(i64, &str)], supply: &[f32], end: i64) -> Vec<u8> {
    use escapement_tickwave_format::header::{
        AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_format::model::Ratio;
    use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let line = |n: &&str| DeclaredChannel::new((*n).into(), DeclaredKind::digital(true));
    let mut channels: Vec<_> = lines.iter().map(line).collect();
    if !supply.is_empty() {
        let every = Ratio::integer(end as u64 / supply.len() as u64).unwrap();
        let kind = DeclaredKind::analog("V".into(), every, AnalogCoding::F32);
        channels.push(DeclaredChannel::new("3V3".into(), kind));
    }
    let source = SourceHeader::new(SourceFormat::Other("t".into()), timebase);
    let mut w = Writer::new(
        Declaration::new(timebase, channels, vec![source]),
        WriteOptions::default(),
    )
    .unwrap();
    let mut edges = vec![];
    for (c, &(from, text)) in sent.iter().enumerate() {
        // Each byte's start bit, its data from the least significant bit on, and its stop bit.
        let frames = text.bytes().map(|b| u16::from(b) << 1 | 1 << 9);
        let bits = frames.flat_map(|f| (0..10).map(move |k| f >> k & 1 == 1));
        let mut high = true;
        for (k, b) in bits.enumerate() {
            if b != high {
                edges.push((from + k as i64 * 1_000_000_000 / 115_200, c));
                high = b;
            }
        }
    }
    edges.sort();
    for (t, c) in edges {
        w.edge(c, t).unwrap();
    }
    if !supply.is_empty() {
        w.run(lines.len(), 0, 0).unwrap();
    }
    for &v in supply {
        w.sample(lines.len(), v).unwrap();
    }
    let mut file = w.take_output();
    let ends = vec![end; lines.len()];
    file.extend(w.finish(end, &ends, Finish::default()).unwrap().tail);
    file
}

/// `uart_lines` open with nothing decoded yet, and the folder that holds its file while it is kept.
fn uart() -> (Harness<'static, Configuring>, tempfile::TempDir) {
    uart_sending(TX.0, UART_END)
}

/// `uart`, its TX sending `tx`, its recording ending at `end`.
fn uart_sending(tx: &str, end: i64) -> (Harness<'static, Configuring>, tempfile::TempDir) {
    uart_decoding(tx, end, "")
}

/// `uart_sending`, opened with `recipe`'s tables.
fn uart_decoding(
    tx: &str,
    end: i64,
    recipe: &str,
) -> (Harness<'static, Configuring>, tempfile::TempDir) {
    uart_with(tx, end, recipe, DecodeOptions::default())
}

/// `uart_decoding` with `options`.
fn uart_with(
    tx: &str,
    end: i64,
    recipe: &str,
    options: DecodeOptions,
) -> (Harness<'static, Configuring>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uart.tickwave");
    std::fs::write(&path, uart_lines(tx, end)).unwrap();
    let mut h = configured_on(path, vec![0, 1], recipe, 0..end, options);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    (h, dir)
}

/// Channel `to` chosen for the UART's one port in its form.
fn choose_line(h: &mut Harness<'_, Configuring>, to: &str) {
    use egui::accesskit::Role;
    use egui_kittest::kittest::by;
    h.get(by().label("line").role(Role::ComboBox)).click();
    h.run_steps(2);
    (h.get_all(by().role(Role::Button).label_contains(&format!("{to} ("))))
        .last()
        .expect("the channel in the chooser")
        .click();
    h.run_steps(2);
}

/// The list of decoder `id` as the text it reads, which shows `lines`, each a line of its own.
fn reads_as(h: &mut Harness<'_, Configuring>, id: &str, lines: &[&str]) {
    use egui_kittest::kittest::NodeT;
    let of = List::Decoder(id.to_owned());
    if h.state().shelf.opened() != Some(&of) {
        h.state_mut().shelf.open(Some(of));
        h.run_steps(2);
    }
    let on = |h: &Harness<'_, Configuring>| {
        let toggled = h.get_by_label("As text").accesskit_node().toggled();
        toggled == Some(egui::accesskit::Toggled::True)
    };
    let has = |h: &Harness<'_, Configuring>, label| h.query_by_label_contains(label).is_some();
    let t = Instant::now();
    while !has(h, "As text") && !has(h, "Kinds: ") {
        assert!(t.elapsed() < Duration::from_secs(20), "{id}'s list");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    if h.query_by_label("As text").is_none() {
        // One whose row holds other things lists those first.
        kinds(h, "lines");
    }
    if !on(h) {
        h.get_by_label("As text").click();
        h.run_steps(2);
    }
    assert!(on(h));
    let t = Instant::now();
    while !lines.iter().all(|l| h.query_by_label_contains(l).is_some()) {
        h.step();
        assert!(t.elapsed() < Duration::from_secs(20), "{lines:?} read");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The rate comes first in the UART's form with the offer to measure it under it, and measuring
/// reads a line whose rate was typed wrong.
#[test]
fn the_uarts_form_offers_to_measure_the_rate_it_asks_for() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::by;
    let (mut h, _dir) = uart();
    super::take_from_list(&mut h, "UART");
    let measure = || by().label("Measure the baud rate").role(Role::CheckBox);
    let rows = [
        h.get(by().label("Baud rate").role(Role::TextInput)).rect(),
        h.get(measure()).rect(),
        h.get(by().label("Data bits").role(Role::TextInput)).rect(),
    ];
    assert!(
        rows.is_sorted_by(|a, b| a.bottom() <= b.top()),
        "one under the other: {rows:?}"
    );
    choose_line(&mut h, "TX");
    h.get(measure()).click();
    h.run_steps(2);
    super::set_in_form(&mut h, "UART", &[("Baud rate", "9600")]);
    stepped(&mut h, "decoded", finished);
    list(&mut h, "uart");
    kinds(&mut h, "all kinds");
    let drawn = super::texts_of(&h.output().shapes);
    assert!(
        drawn.iter().any(|t| t == "115,200 baud, measured"),
        "{drawn:?}"
    );
    kinds(&mut h, "lines");
    reads_as(&mut h, "uart", TX.1);
}

#[test]
fn a_list_reads_as_the_text_a_uart_sent() {
    let (mut h, _dir) = uart();
    super::take_from_list(&mut h, "UART");
    choose_line(&mut h, "TX");
    h.get_by_label("Save").click();
    stepped(&mut h, "decoded", finished);
    reads_as(&mut h, "uart", TX.1);
}

/// A UART's table, decoding TX.
const UART_TX: &str = r#"
[[decode]]
id = "tx"
decoder = "uart"
version = 1
inputs = { line = "TX" }
"#;

/// Over a window whose items the track only counts, a list reads all of the text there is, once.
/// Kept to the window it has the lines that lie in it, and says so where none does. A character
/// pressed selects its item, which shows though the window doesn't hold it. Bound again, the decode
/// is asked again.
#[test]
fn a_list_reads_all_the_text_whose_items_the_track_only_counts() {
    let end = 2_000_000_000;
    let (mut h, _dir) = uart_decoding(TX.0, end, UART_TX);
    stepped(&mut h, "decoded", finished);
    let counted = |h: &Harness<'_, Configuring>| match &h.state().decode.lock().phase {
        Phase::Running(r) => (r.source(0, &(0..end)).to_counts, r.list_lane()),
        _ => unreachable!(),
    };
    assert_eq!(counted(&h), (true, None));
    reads_as(&mut h, "tx", TX.1);
    assert_eq!(counted(&h), (true, Some(0)));

    let hello = |h: &Harness<'_, Configuring>| h.query_by_label_contains("hello from TX").is_some();
    let says = |h: &Harness<'_, Configuring>, words: &str| {
        (super::texts_of(&h.output().shapes).iter()).any(|t| t == words)
    };
    h.get_by_label("this window").click();
    h.run_steps(2);
    // In the second line.
    let second = 1_500_000;
    for (window, first, words) in [
        (0..end, true, "2"),
        (second..end, false, "1 of 2"),
        (end / 2..end, false, "0 of 2"),
    ] {
        h.state_mut().state.window = Window::At(window.clone());
        h.run_steps(4);
        assert_eq!(hello(&h), first, "{window:?}");
        assert!(says(&h, words), "{window:?}: {words}");
    }
    h.state_mut().state.window = Window::At(0..end);
    h.get_by_label("all").click();
    h.run_steps(2);

    let Configuring {
        decode, decoded, ..
    } = h.state_mut();
    decode.restart(decoded);
    stepped(&mut h, "decoded again", finished);
    reads_as(&mut h, "tx", TX.1);
    h.run_steps(5);
    assert!(hello(&h));
    let row = h.get_by_label_contains("hello from TX").rect();
    let mut at = row.left_center();
    while h.state().decoded.chosen.lit.is_none() {
        at.x += 8.0;
        assert!(row.contains(at), "a character under the pointer");
        h.hover_at(at);
        h.run_steps(2);
    }
    super::click(&mut h, at);
    h.run_steps(5);
    assert!(h.state().decoded.chosen.selected.is_some());
    h.get_by_label("Next byte");
}

/// The preset of a UART's two directions: its form starts each on the channel of its name, and
/// saved, each has a track of its own that reads that line.
#[test]
fn the_uart_preset_adds_a_track_for_each_direction() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, by};
    let (mut h, _dir) = uart();
    super::take_from_list(&mut h, "UART, both directions, 2 decoders");
    let chosen: Vec<_> = (h.get_all(by().label("line").role(Role::ComboBox)))
        .filter_map(|n| n.accesskit_node().value())
        .collect();
    assert_eq!(chosen, ["TX", "RX"]);
    // The two forms are taller than the dialog, which scrolls to its buttons.
    h.get_by_label("Save").scroll_to_me();
    h.run_steps(20);
    h.get_by_label("Save").click();
    stepped(&mut h, "decoded", finished);
    h.run_steps(2);
    let ids = h.state().decode.analyses().into_iter().map(|a| a.id);
    let ids: Vec<String> = ids.collect();
    assert_eq!(ids.len(), 2);
    for (id, (name, sent)) in ids.iter().zip([("UART TX", TX.1), ("UART RX", RX.1)]) {
        super::in_the_column(&h, name);
        reads_as(&mut h, id, sent);
    }
}

/// Every text drawn in the shelf that crosses the right edge of its room, or comes within 2 points
/// of another.
fn cut_or_crowded(h: &Harness<'_, Configuring>) -> Vec<String> {
    use egui::epaint::Shape;
    let shelf = h.state().shelf.room(h.ctx.content_rect()).shelf;
    let texts: Vec<_> = (super::flat(&h.output().shapes).iter())
        .filter_map(|s| match &s.shape {
            Shape::Text(t) if shelf.contains(t.pos) && !t.galley.text().is_empty() => Some((
                t.galley.text().to_owned(),
                t.galley.mesh_bounds.translate(t.pos.to_vec2()),
                s.clip_rect,
            )),
            _ => None,
        })
        .filter(|(_, r, clip)| r.intersects(*clip))
        .collect();
    let mut wrong = vec![];
    for (k, (text, r, clip)) in texts.iter().enumerate() {
        if r.right() > clip.right() {
            wrong.push(format!("{text:?} cut"));
        }
        for (other, o, _) in &texts[k + 1..] {
            if r.expand(1.0).intersects(o.expand(1.0)) {
                wrong.push(format!("{text:?} against {other:?}"));
            }
        }
    }
    wrong
}

/// A label longer than its row's room in a list ends there, clear of the mark at its right.
#[test]
fn a_long_label_in_the_list_ends_within_its_row() {
    let mut h = configuring(SWD, 378_800_000..379_100_000);
    h.set_size(egui::vec2(360.0, 1300.0));
    stepped(&mut h, "decoded", finished);
    list(&mut h, "swd");
    kinds(&mut h, "all kinds");
    let drawn = super::texts_of(&h.output().shapes);
    assert!(
        drawn.iter().any(|t| t.starts_with("Turnaround and ack")),
        "a label longer than its room: {drawn:?}"
    );
    assert_eq!(cut_or_crowded(&h), [""; 0]);
    // ADIv5's, one of them marked, in a shelf too narrow for it.
    h.set_size(egui::vec2(300.0, 1300.0));
    list(&mut h, "adi");
    let drawn = super::texts_of(&h.output().shapes);
    assert!(drawn.iter().any(|t| t == "!"), "{drawn:?}");
    assert_eq!(cut_or_crowded(&h), [""; 0]);
}

/// A line of text longer than the shelf is wide goes on in the rows under it, whose first alone has
/// its time, and none of it is cut.
#[test]
fn a_long_line_of_text_goes_on_in_the_rows_under_it() {
    let sent = "a line too long for a shelf this wide goes on under it, no word of it lost\n";
    let (mut h, _dir) = uart_sending(sent, 7_000_000);
    h.set_size(egui::vec2(420.0, 1300.0));
    super::take_from_list(&mut h, "UART");
    choose_line(&mut h, "TX");
    h.get_by_label("Save").click();
    stepped(&mut h, "decoded", finished);
    reads_as(&mut h, "uart", &["a line"]);
    assert_eq!(cut_or_crowded(&h), [""; 0]);
    let drawn: Vec<(String, egui::Pos2)> = (super::flat(&h.output().shapes).iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.pos)),
            _ => None,
        })
        .filter(|(t, _)| !t.is_empty())
        .collect();
    let first = (drawn.iter())
        .position(|(t, _)| t.starts_with("a line"))
        .expect("the line's first row");
    let rows = &drawn[first..first + 3];
    let text: String = rows.iter().map(|(t, _)| t.as_str()).collect();
    assert!(text.starts_with(&sent.replace('\n', "\\n")), "{rows:?}");
    // The second row's first character lights its own byte.
    h.hover_at(rows[1].1 + egui::vec2(2.0, 4.0));
    h.run_steps(2);
    let lit = h.state().decoded.chosen.lit.expect("a byte lit");
    let byte = rows[0].0.chars().count() as i64;
    assert_eq!(lit.start, 100_000 + byte * 10 * 1_000_000_000 / 115_200);
}

/// A character whose parity or stop bit is wrong is underlined in the text, in the ink of a
/// track's marks, and its row is marked. Each here is sent with 8 data bits, the last low. Read as 7
/// and even parity, one with an odd number of ones has its parity wrong. Read as 7 and no parity,
/// every one has its stop bit low.
#[test]
fn a_character_read_with_an_error_is_marked_in_the_text() {
    for (settings, doubted, others) in [
        ("data = 7, parity = \"even\"", &["h"][..], "  ee\\n"),
        ("data = 7", &["hello\\n"], "  ee\\n  !"),
    ] {
        let recipe = format!(
            r#"
[[decode]]
id = "uart"
decoder = "uart"
version = 1
inputs = {{ line = "TX" }}
settings = {{ {settings} }}
"#
        );
        let (mut h, _dir) = uart_decoding("hello\nee\n", UART_END, &recipe);
        stepped(&mut h, "decoded", finished);
        reads_as(&mut h, "uart", &["  hello\\n  !", others]);
        let ink = super::palette().attention_ink;
        let marked: Vec<String> = (super::flat(&h.output().shapes).iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().contains("ell") => Some(&t.galley.job),
                _ => None,
            })
            .flat_map(|job| {
                (job.sections.iter())
                    .filter(|s| s.format.color == ink && s.format.underline.width > 0.0)
                    .map(|s| job.text[s.byte_range.start.0..s.byte_range.end.0].to_owned())
            })
            .collect();
        assert_eq!(marked, doubted, "{settings}");
    }
}

/// What `f` gives of analysis `k`'s items as the decode holds them for `window`.
fn decoded_over<T>(
    h: &Harness<'static, Stepped>,
    k: usize,
    window: &Range<i64>,
    f: impl FnOnce(
        &std::collections::BTreeMap<
            escapement_tickwave_decode::Id,
            escapement_tickwave_decode::Item,
        >,
    ) -> T,
) -> T {
    let g = h.state().decode.lock();
    let Phase::Running(r) = &g.phase else {
        unreachable!("bound");
    };
    f(r.source(k, window).items)
}

/// Sets the window and draws frames until the decode holds it, and two more for the shelf.
fn pan(h: &mut Harness<'static, Stepped>, window: Range<i64>) {
    h.state_mut().state.window = Window::At(window);
    frames_until(h, "the decode holds the window", ready);
    h.run_steps(2);
}

/// Panned far from the selected item, Selected goes on showing it, and next and previous go on
/// from it, not from the window: the transfers just after and before it.
#[test]
fn an_item_off_screen_stays_in_selected_and_a_step_goes_on_from_it() {
    let rec = open();
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let around = |i: usize| transfers[i].1.start - 5_000..transfers[i].1.end + 5_000;
    // Past what is decoded round an item selected for a while.
    let (near, far) = (2, transfers.len() - 3);
    for (label, to) in [("Next transfer", near + 1), ("Previous transfer", near - 1)] {
        let mut h = stepping(&rec, around(near));
        select(&mut h, transfers[near].0);
        let selected = h.state().decode.selected(&h.state().decoded);
        pan(&mut h, around(far));
        assert!(
            decoded_over(&h, 0, &around(far), |i| !i.contains_key(&transfers[near].0)),
            "the window's decode holds it no more"
        );
        assert_eq!(h.state().decode.selected(&h.state().decoded), selected);
        assert!(enabled(&h, label));
        h.get_by_label(label).click();
        frames_until(&mut h, label, |v| {
            v.decoded.chosen.selected != Some((0, transfers[near].0))
        });
        assert_eq!(
            h.state().decoded.chosen.selected,
            Some((0, transfers[to].0)),
            "{label}"
        );
    }
    // Another item, which no window has shown: Selected doesn't show the last one as though it were.
    let mut h = stepping(&rec, around(near));
    select(&mut h, transfers[near].0);
    h.state_mut().decoded.chosen.selected = Some((0, transfers[far].0));
    h.run_steps(2);
    h.get_by_label("The item selected is not decoded here.");
}

/// The link of an item off screen names one the window's decode doesn't hold either: it is
/// selected, and brought into view.
#[test]
fn a_link_to_an_item_out_of_the_window_brings_it_into_view() {
    let rec = open();
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let around = |i: usize| transfers[i].1.start - 5_000..transfers[i].1.end + 5_000;
    let mut h = stepping(&rec, around(2));
    let of = escapement_tickwave_decode::Ref::Upstream(transfers[2].0);
    let reader = decoded_over(&h, 1, &around(2), |items| {
        let mut reads = items
            .values()
            .filter(|i| i.links.iter().any(|(_, r)| *r == of));
        reads.next().unwrap().id
    });
    h.state_mut().decoded.chosen.selected = Some((1, reader));
    h.state_mut().shelf.show_item();
    frames_until(&mut h, "the access", |v| {
        v.decode.selected(&v.decoded).is_some()
    });
    h.run_steps(2);
    pan(&mut h, around(transfers.len() / 2));
    h.get_by_label_contains("the SWD transfer").click();
    frames_until(&mut h, "the transfer", |v| {
        let selected = v.decode.selected(&v.decoded);
        selected.is_some_and(|s| s.kind == "transfer")
    });
    let Window::At(w) = h.state().state.window.clone() else {
        unreachable!("a window set by the shelf");
    };
    assert!(
        w.start < transfers[2].1.end && transfers[2].1.start < w.end,
        "{w:?}"
    );
}

/// A list of the window has the items that meet it, the one the window cuts too, and not those its
/// decode holds past its ends; and those of another as the window moves there.
#[test]
fn the_list_over_the_window_leaves_out_what_lies_outside_it() {
    let rec = open();
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    // From the middle of one to past the end of the sixth after it.
    let middle = i64::midpoint(transfers[10].1.start, transfers[10].1.end);
    let window = middle..transfers[16].1.end + 1_000;
    let mut h = stepping(&rec, window.clone());
    let past = |i: usize| decoded_over(&h, 0, &window, |d| d.contains_key(&transfers[i].0));
    assert!(past(9) || past(17), "decoded, though out of the window");
    let map = escapement_tickwave_view::format::mapping::Mapping::new(
        0,
        0,
        escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
    );
    h.state_mut()
        .shelf
        .open(Some(List::Decoder("swd".to_owned())));
    frames_until(&mut h, "listed", |v| listed(&v.decode, 0).is_some());
    h.run_steps(2);
    h.get_by_label("this window").click();
    let of = |h: &Harness<'static, Stepped>| -> Vec<usize> {
        let shown = rows(h);
        let listed = |i: &usize| {
            let at = escapement_tickwave_present::time(&map, rec.timebase(), transfers[*i].1.start);
            shown
                .iter()
                .any(|(_, says)| says.starts_with(&format!("{at}  ")))
        };
        (0..transfers.len()).filter(listed).collect()
    };
    h.run_steps(3);
    assert_eq!(of(&h), (10..=16).collect::<Vec<_>>());
    pan(&mut h, middle..transfers[12].1.end + 1_000);
    assert_eq!(of(&h), [10, 11, 12]);
}

/// Two graph cursors, which a decode's tracks draw on through and let the reader drag there.
#[test]
fn a_cursor_is_drawn_and_dragged_across_the_decodes_tracks() {
    struct Dragging {
        viewer: Viewer,
        state: ViewState,
        decode: Decode,
        decoded: DecodeState,
        cursors: crate::Cursors,
        rect: egui::Rect,
    }
    let rec = open();
    let lanes = vec![rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()];
    let ctx = egui::Context::default();
    let window = 377_000_000..377_600_000;
    let mut h = Harness::builder()
        .with_step_dt(1.0 / 60.0)
        .with_size(egui::vec2(1000.0, 500.0))
        .build_ui_state(
            |ui, v: &mut Dragging| {
                let palette = palette();
                let g = Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                    .lanes(&lanes)
                    .cursors(&mut v.cursors)
                    .decoded(&v.decode, &mut v.decoded);
                v.rect = ui.add(g).rect;
            },
            Dragging {
                viewer: Viewer::open(&ctx, &fixture()).unwrap(),
                state: ViewState {
                    window: Window::At(window.clone()),
                    ..ViewState::default()
                },
                decode: decoding(&ctx, SWD),
                decoded: opened(SWD),
                cursors: crate::Cursors::default(),
                rect: egui::Rect::NOTHING,
            },
        );
    let t = Instant::now();
    while !finished(&h.state().decode) || h.state().viewer.answer().is_none() {
        assert!(t.elapsed() < Duration::from_secs(20), "decoded");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    h.state_mut().cursors.place_at(377_300_000);
    h.run_steps(3);
    // Under the graph's own rect.
    let top = h.state().rect.bottom();
    let tracks = top - 24.0..top;
    assert!(tracks.end - tracks.start > 20.0, "{tracks:?}");
    // The line's dashes in the tracks, by their x.
    let ink = palette().ink;
    let dashes = |h: &Harness<'_, Dragging>| -> Vec<f32> {
        (super::flat(&h.output().shapes).iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, stroke } if stroke.color == ink => {
                    let y = points[0].y;
                    let in_tracks = tracks.contains(&y) && s.clip_rect.y_range().contains(y);
                    (in_tracks && points[0].x == points[1].x).then_some(points[0].x)
                }
                _ => None,
            })
            .collect()
    };
    let xs = dashes(&h);
    assert!(xs.len() > 2 && xs.iter().all(|x| *x == xs[0]), "{xs:?}");
    let at = egui::pos2(xs[0], tracks.end - 6.0);
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(3);
    let icon = |h: &Harness<'_, Dragging>| h.output().platform_output.cursor_icon;
    assert_eq!(icon(&h), egui::CursorIcon::ResizeHorizontal);
    super::drag(&mut h, at, egui::vec2(60.0, 0.0), 6);
    h.run_steps(3);
    let to = h.state().cursors.ticks()[0].unwrap();
    assert!(to > 377_310_000, "{to}");
    assert_eq!(h.state().state.window, Window::At(window));
    let moved = dashes(&h);
    assert!(
        (moved[0] - xs[0] - 60.0).abs() < 1.0,
        "{} {}",
        xs[0],
        moved[0]
    );
    // Zoomed out, where a track counts its items and shows the pointer that zooms in on them, the
    // cursor's is over it.
    h.state_mut().state.window = Window::At(376_000_000..390_000_000);
    h.run_steps(5);
    let line = dashes(&h)[0];
    let mut over = |x: f32| {
        h.event(egui::Event::PointerMoved(egui::pos2(x, tracks.end - 6.0)));
        h.run_steps(3);
        icon(&h)
    };
    assert_eq!(over(line + 6.0), egui::CursorIcon::ZoomIn);
    assert_eq!(over(line + 1.0), egui::CursorIcon::ResizeHorizontal);
}

/// SPI's form starts on as many data lines as the recording has, shows the ports of as many as are
/// chosen, and holds Save while one of them has no channel.
#[test]
fn spis_form_shows_the_data_lines_chosen_and_waits_for_each() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, by};
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/decoders/spi.tickwave");
    let options = DecodeOptions::default();
    let mut h = configured_on(path, (0..6).collect(), "", 0..60_000, options);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::take_from_list(&mut h, "SPI");
    let holds = |h: &Harness<'_, Configuring>, name: &str| {
        let node = h.query(by().label(name).role(Role::ComboBox))?;
        node.accesskit_node().value()
    };
    let choose = |h: &mut Harness<'_, Configuring>, name: &str, of: &str| {
        h.get(by().label(name).role(Role::ComboBox)).click();
        h.run_steps(4);
        h.get(by().label(of).role(Role::Button)).click();
        h.run_steps(4);
    };
    let disabled =
        |h: &Harness<'_, Configuring>| h.get_by_label("Save").accesskit_node().is_disabled();
    for (port, on) in [
        ("Data lines", "4"),
        ("MOSI, IO0", "MOSI"),
        ("MISO, IO1", "MISO"),
        ("IO2", "IO2"),
        ("IO3", "IO3"),
    ] {
        assert_eq!(holds(&h, port).as_deref(), Some(on), "{port}");
    }
    assert_eq!(holds(&h, "IO4"), None);
    assert!(!disabled(&h));

    choose(&mut h, "Data lines", "2");
    assert_eq!(holds(&h, "IO2"), None);
    assert!(!disabled(&h));
    choose(&mut h, "Data lines", "4");
    assert_eq!(holds(&h, "IO3").as_deref(), Some("none"));
    let lacks = "Data lines takes 2, 4 or 8 lines: for 4, IO2 and IO3 need a channel each";
    assert!(h.query_by_label(lacks).is_some());
    assert!(disabled(&h));
    choose(&mut h, "Data lines", "2");
    assert!(!disabled(&h));
    h.get_by_label("Save").click();
    stepped(&mut h, "decoded", finished);
}

/// I2C's form starts on the channels named SCL and SDA with each setting at its default, and once it's
/// saved its list reads as what the bus carried.
#[test]
fn an_i2c_bus_is_added_as_its_form_starts_and_its_text_read() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, by};
    let (path, lanes) = i2c_bus();
    let options = DecodeOptions::default();
    let mut h = configured_on(path, lanes, "", 28_000..332_000, options);
    stepped(&mut h, "bound", |d| {
        matches!(d.progress(), Progress::Running(_))
    });
    h.run_steps(2);
    super::take_from_list(&mut h, "I2C");
    let holds = |role, name| h.get(by().label(name).role(role)).accesskit_node().value();
    for port in ["SCL", "SDA"] {
        assert_eq!(holds(Role::ComboBox, port).as_deref(), Some(port));
    }
    let pulse = holds(Role::TextInput, "Ignore pulses shorter than");
    let held = holds(Role::TextInput, "Clock held for");
    assert_eq!(
        (pulse.as_deref(), held.as_deref()),
        (Some("50 ns"), Some("50 us"))
    );
    h.get_by_label("Save").click();
    stepped(&mut h, "decoded", finished);
    let id = h.state().decode.analyses()[0].id.clone();
    reads_as(&mut h, &id, &["tickwave\\n"]);
}
