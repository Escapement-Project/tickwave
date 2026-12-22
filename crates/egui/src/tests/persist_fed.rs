//! A persistence view whose fold the decode feeds (T9): a `DecodedGraph` over SWD on SWCLK and
//! SWDIO, written in the test (`decode::wires`), its tables anchored on the decode's transfers,
//! kept by a paint filter where the sidecar paints over the decode, and over an alias of a
//! decoded transfer; the decode bound anew refolding; and the tracks hidden under the view.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use egui::vec2;
use egui_kittest::Harness;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_view::persistence::{NO_DECODE, SHAPED, unbound_analysis_words};
use escapement_tickwave_view::{Cache, Recording};

use super::decode::{PERIOD, swd_bits, wires};
use super::palette;
use crate::decode::{Decode, DecodeOptions, DecodeState};
use crate::{Folded, Graph, ViewState, Viewer, ViewerOptions};

const RECIPE: &str = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
                      inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";

/// A viewer and a decode over the same recording, its sidecar `body`, drawn as a decoded graph of
/// SWCLK and SWDIO, a plain graph where `plain`.
struct Fed {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    persistence: Option<&'static str>,
    plain: bool,
    folded: Option<Folded>,
    /// How much of the frame's height lies under the graph: the decode's tracks' room.
    under: f32,
}

fn sidecar(bytes: &[u8], body: &str) -> String {
    let id = Footer::parse_file(bytes).unwrap().header.content_id;
    format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n{RECIPE}\n{body}")
}

fn fed(body: &str) -> Harness<'static, Fed> {
    fed_held(body, Arc::default())
}

/// `fed`, its decode's opener held until `open` is set.
fn fed_held(body: &str, open: Arc<(Mutex<bool>, Condvar)>) -> Harness<'static, Fed> {
    let bytes: Arc<[u8]> = wires(false).into();
    *open.0.lock().unwrap() |= Arc::strong_count(&open) == 1;
    let sidecar = sidecar(&bytes, body);
    let ctx_bytes = Arc::clone(&bytes);
    let decoding = sidecar.clone();
    let open = move || {
        let mut opened = open.0.lock().unwrap();
        while !*opened {
            opened = open.1.wait(opened).unwrap();
        }
        drop(opened);
        let rec = Recording::open(Arc::new(Arc::clone(&ctx_bytes)), Cache::new(16 << 20))?;
        Ok(Arc::new(rec.with_sidecar(&decoding, &[])?))
    };
    Harness::builder()
        .with_size(vec2(1000.0, 600.0))
        .build_ui_state(
            |ui, v: &mut Fed| {
                let p = palette();
                let graph = Graph::lanes_only(&v.viewer, &mut v.state, &p)
                    .lanes(&[0, 1])
                    .persistence(v.persistence)
                    .motion(false);
                let r = match v.plain {
                    true => ui.add(graph),
                    false => ui.add(graph.decoded(&v.decode, &mut v.decoded)),
                };
                v.folded = Graph::shown(&r).and_then(|s| s.persistence);
                v.under = ui.min_rect().bottom() - r.rect.bottom();
            },
            {
                let ctx = egui::Context::default();
                let open_view = {
                    let bytes = Arc::clone(&bytes);
                    move || Ok(Arc::new(Arc::clone(&bytes)) as _)
                };
                let options = ViewerOptions::default();
                let viewer =
                    Viewer::open_bytes(&ctx, open_view, options, Some((&sidecar, &[]))).unwrap();
                let recipe = Recipe::parse(RECIPE).unwrap();
                let decode =
                    Decode::start(&ctx, DecodeOptions::default(), registry(), recipe, open);
                Fed {
                    viewer,
                    state: ViewState::default(),
                    decode,
                    decoded: DecodeState::default(),
                    persistence: None,
                    plain: false,
                    folded: None,
                    under: 0.0,
                }
            },
        )
}

/// Steps until the view of the shown table holds to `done`, twenty seconds at most.
fn until(h: &mut Harness<'static, Fed>, what: &str, done: impl Fn(&Folded) -> bool) -> Folded {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(20) {
        h.step();
        if let Some(f) = h.state().folded.clone().filter(|f| done(f)) {
            h.step();
            return f;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("{what}: {:?}", h.state().folded);
}

/// SWD's transfers in the recording, from a host of its own that keeps every item, run to the
/// end: each one's citation, start and end.
fn transfers() -> Vec<(String, i64, i64)> {
    use escapement_tickwave_decode::recipe;
    use escapement_tickwave_decode::{HostOptions, Span, Tick};
    let bytes: Arc<[u8]> = wires(false).into();
    let rec = Arc::new(Recording::open(Arc::new(bytes), Cache::new(16 << 20)).unwrap());
    let all = [Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }];
    let window = recipe::window(&rec);
    let bound = (Recipe::parse(RECIPE).unwrap())
        .bind(&registry(), &rec, window, &all, HostOptions::default())
        .unwrap();
    let (mut h, a) = (bound.host, bound.analyses[0].id);
    h.run_until(|_| false).unwrap();
    let kind = h.definition(a).schema.kind_id("transfer").unwrap();
    (h.store(a).items().values())
        .filter(|i| i.id.kind == kind)
        .map(|i| (h.id_text(a, &i.id), i.start, i.end.unwrap()))
        .collect()
}

const ANCHORED: &str = "[[persistence]]\nid = \"t\"\nanchor = \"swd/transfer\"\n\
                        around = \"-100ns..400ns\"\ntraces = [{ channel = \"SWCLK\" }]\n";

/// The decode's seven transfers (three writes and four reads) fold around their starts, fed from
/// the worker's walk, the tracks hidden while the view shows and their room kept. A plain graph
/// with no decode refuses the same table in `NO_DECODE`'s words.
#[test]
fn a_decoded_anchor_folds_from_the_walk_and_the_tracks_keep_their_room() {
    let mut h = fed(ANCHORED);
    assert_eq!(transfers().len(), 7);
    let t = Instant::now();
    while !super::finished(&h.state().decode) {
        h.step();
        assert!(t.elapsed() < Duration::from_secs(20), "the pass finishes");
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(3);
    let (rows, shown) = (h.state().under, texts_of_tracks(&h));
    assert!(rows > 40.0, "{rows}");
    assert!(shown, "the decode's track drawn");
    h.state_mut().persistence = Some("t");
    let f = until(&mut h, "folded", |f| f.complete);
    assert_eq!((f.anchors[0].folded, f.anchors[0].total), (7, Some(7)));
    assert_eq!(f.anchors[0].key, "share of 7 occurrences");
    assert!(!texts_of_tracks(&h), "no track drawn under the view");
    assert_eq!(h.state().under, rows, "the tracks' room kept");
    h.state_mut().plain = true;
    let f = until(&mut h, "refused", |f| {
        f.anchors.first().is_some_and(|a| a.total.is_none())
    });
    assert_eq!(f.anchors[0].key, NO_DECODE);
}

/// Whether the decode's track is drawn: its name, and its rows' names.
fn texts_of_tracks(h: &Harness<'static, Fed>) -> bool {
    let shapes = h.output().shapes.clone();
    let texts = super::texts_of(&shapes);
    ["SWD", "transfers"]
        .iter()
        .all(|n| texts.iter().any(|t| t == n))
}

/// A paint filter, SWDIO driven by the probe, the decode's paint giving every transfer's start to
/// the probe, and the sidecar painting the target over the third transfer's start, which wins
/// over the decode's: six of the seven fold.
#[test]
fn the_sidecars_paint_over_the_decodes_keeps_what_it_paints() {
    let third = transfers()[2].1;
    let body = format!(
        "[[role]]\nname = \"probe\"\n\n[[role]]\nname = \"target\"\n\n\
         [[annotation]]\nid = \"a\"\nstart = {}\nend = {}\nchannels = [\"SWDIO\"]\n\
         paint = \"target\"\n\n\
         [[persistence]]\nid = \"t\"\nanchor = \"swd/transfer\"\naround = \"-100ns..400ns\"\n\
         paint = {{ channel = \"SWDIO\", role = \"probe\" }}\n\
         traces = [{{ channel = \"SWCLK\" }}]\n",
        third - 10,
        third + 10,
    );
    let mut h = fed(&body);
    h.state_mut().persistence = Some("t");
    let f = until(&mut h, "folded", |f| f.complete);
    assert_eq!(f.anchors[0].folded, 6, "{f:?}");
}

/// A span `@read` naming an alias of the fifth transfer: SWCLK's rises inside that transfer
/// alone fold, once the feed has resolved it; before, the key says it waits for the decode.
#[test]
fn an_alias_span_resolves_through_the_feed() {
    let (cite, start, end) = transfers()[4].clone();
    let body = format!(
        "[[annotation]]\nid = \"read\"\nref = \"{cite}\"\n\n\
         [[persistence]]\nid = \"t\"\nanchor = \"SWCLK:rise\"\naround = \"-100ns..100ns\"\n\
         span = \"@read\"\ntraces = [{{ channel = \"SWCLK\" }}]\n"
    );
    let mut h = fed(&body);
    h.state_mut().persistence = Some("t");
    let f = until(&mut h, "folded", |f| f.complete);
    // SWCLK rises half a period into each bit, the bits a period apart from tick 10.
    let bits = swd_bits(4).len() as i64;
    let rises = (0..bits)
        .map(|k| 10 + k * PERIOD + PERIOD / 2)
        .filter(|t| (start..end).contains(t))
        .count() as u64;
    assert!(rises > 30, "{rises}");
    assert_eq!(f.anchors[0].folded, rises, "{f:?}");
}

/// The decode bound anew while its fold shows (its settings restarted, `Decode::restart`): the
/// fold is asked again from its start, fed from the new decode's walk, and folds as many.
#[test]
fn a_decode_bound_anew_folds_again() {
    let mut h = fed(ANCHORED);
    h.state_mut().persistence = Some("t");
    until(&mut h, "folded", |f| f.complete);
    let (g, starts) = (
        h.state().viewer.folding().generation,
        h.state().viewer.fold_counts().starts,
    );
    {
        let v = h.state_mut();
        v.decode.restart(&mut v.decoded);
    }
    let t = Instant::now();
    while h.state().viewer.folding().generation == g {
        h.step();
        assert!(t.elapsed() < Duration::from_secs(20), "asked again");
        std::thread::sleep(Duration::from_millis(2));
    }
    let f = until(&mut h, "folded again", |f| f.complete);
    assert_eq!(f.anchors[0].folded, 7);
    assert!(h.state().viewer.fold_counts().starts > starts);
}

/// A zoom folds again over its new grid from what the walk has fed, without walking the decode
/// again: the fold's feed carries across a new grid of the same table.
#[test]
fn a_zoom_folds_again_from_the_walk_already_fed() {
    let mut h = fed(ANCHORED);
    h.state_mut().persistence = Some("t");
    let before = until(&mut h, "folded", |f| f.complete);
    let (g, feeds) = (
        h.state().viewer.folding().generation,
        h.state().decode.feeds_started(),
    );
    assert_eq!(feeds, 1);
    h.event(egui::Event::PointerMoved(egui::pos2(600.0, 40.0)));
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, 60.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    let f = until(&mut h, "folded again", |f| {
        f.complete && f.window != before.window
    });
    assert_ne!(h.state().viewer.folding().generation, g, "a new fold");
    assert_eq!((f.anchors[0].folded, f.anchors[0].total), (7, Some(7)));
    assert_eq!(h.state().decode.feeds_started(), feeds, "no walk anew");
}

/// A fold refused while SWCLK is read moved, and folding again once it isn't, takes a feed that
/// walks the decode anew: a zoom then folds from that walk's alone, its transfers once each.
#[test]
fn a_zoom_after_a_move_undone_folds_each_transfer_once() {
    let mut h = fed(ANCHORED);
    h.state_mut().persistence = Some("t");
    until(&mut h, "folded", |f| f.complete);
    h.state().viewer.shape(vec![(0, 5)]);
    until(&mut h, "refused", |f| f.anchors[0].key == SHAPED);
    h.state().viewer.shape(vec![]);
    let before = until(&mut h, "folded again", |f| f.complete);
    assert_eq!(h.state().decode.feeds_started(), 2);
    h.event(egui::Event::PointerMoved(egui::pos2(600.0, 40.0)));
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, 60.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    let f = until(&mut h, "zoomed", |f| {
        f.complete && f.window != before.window
    });
    assert_eq!((f.anchors[0].folded, f.anchors[0].total), (7, Some(7)));
}

/// The sidecar read again while the fold shows (`Viewer::annotate`), which puts a new recording in
/// place: the fold starts again from a feed that walks the decode anew, and a zoom then folds the
/// transfers once each.
#[test]
fn a_zoom_after_the_sidecar_is_read_again_folds_each_transfer_once() {
    let mut h = fed(ANCHORED);
    h.state_mut().persistence = Some("t");
    until(&mut h, "folded", |f| f.complete);
    let again = sidecar(&wires(false), ANCHORED);
    h.state().viewer.annotate(Some((&again, &[]))).unwrap();
    let before = until(&mut h, "folded again", |f| f.complete);
    h.event(egui::Event::PointerMoved(egui::pos2(600.0, 40.0)));
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, 60.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    let f = until(&mut h, "zoomed", |f| {
        f.complete && f.window != before.window
    });
    assert_eq!((f.anchors[0].folded, f.anchors[0].total), (7, Some(7)));
}

/// Until the decode binds, the key says the fold waits for it (Q11); once bound, it folds.
#[test]
fn the_key_says_the_fold_waits_for_the_decode_until_it_binds() {
    let gate: Arc<(Mutex<bool>, Condvar)> = Arc::default();
    let mut h = fed_held(ANCHORED, Arc::clone(&gate));
    h.state_mut().persistence = Some("t");
    let f = until(&mut h, "waiting", |f| {
        f.anchors.first().is_some_and(|a| !a.key.is_empty())
    });
    h.run_steps(5);
    let f = h.state().folded.clone().unwrap_or(f);
    assert_eq!(f.anchors[0].key, "waiting for the decode");
    assert_eq!((f.anchors[0].folded, f.complete), (0, false));
    *gate.0.lock().unwrap() = true;
    gate.1.notify_all();
    let f = until(&mut h, "folded", |f| f.complete);
    assert_eq!(f.anchors[0].folded, 7);
}

/// An anchor on an analysis the sidecar declares and the decode doesn't bind (`wired`, left out
/// of the recipe the decode runs) refuses in the check's words: the feed's refusal.
#[test]
fn an_anchor_on_an_analysis_the_decode_leaves_out_refuses_in_the_checks_words() {
    let body = "[[decode]]\nid = \"wired\"\ndecoder = \"swd\"\nversion = 1\n\
                inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n\n\
                [[persistence]]\nid = \"t\"\nanchor = \"wired/transfer\"\n\
                around = \"-100ns..400ns\"\ntraces = [{ channel = \"SWCLK\" }]\n";
    let mut h = fed(body);
    h.state_mut().persistence = Some("t");
    let words = unbound_analysis_words("wired", "transfer");
    let f = until(&mut h, "refused", |f| {
        f.anchors.first().is_some_and(|a| a.key == words)
    });
    assert_eq!((f.anchors[0].total, f.complete), (None, false));
}
