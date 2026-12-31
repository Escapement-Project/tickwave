//! The persistence views a reader sets up (`Lays`) over the decoded graph and its shelf's foot: how
//! one opens and goes, what its sentence changes, and that it counts what the recording holds.

use super::super::{Gate, Gated};
use super::*;
use crate::ViewerOptions;
use crate::{Cursors, Lays, Overview, Shown};
use egui::accesskit::Role;
use egui::{Key, vec2};
use escapement_tickwave_decode::{Notation, grouped};
use escapement_tickwave_present::decoding::Change;
use escapement_tickwave_present::persistence::Anchor;
use escapement_tickwave_view::format::annotations::persistence::Edge;
use std::sync::atomic::AtomicBool;

/// A host of the decoded graph with its shelf and the reader's persistence views.
struct Host {
    viewer: Option<Viewer>,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    shelf: ShelfState,
    lays: Lays,
    cursors: Cursors,
    lanes: Vec<usize>,
    shown: Option<Shown>,
    plot: Option<egui::Id>,
    palette: crate::Palette,
    /// What a menu of the host's is on.
    menu: Option<Anchor>,
}

type H = Harness<'static, Host>;

fn frame(ui: &mut egui::Ui, v: &mut Host) {
    let Some(viewer) = &v.viewer else { return };
    let graph = Graph::lanes_only(viewer, &mut v.state, &v.palette)
        .lanes(&v.lanes)
        .names_column(true)
        .motion(false)
        .overview(Overview::default())
        .cursors(&mut v.cursors)
        .drag_sets_cursors(true)
        .lays(&mut v.lays)
        .decoded(&v.decode, &mut v.decoded)
        .shelf(&mut v.shelf);
    let response = ui.add(graph);
    (v.shown, v.plot) = (Graph::shown(&response), Some(response.id));
    if let Some(at) = &v.menu {
        egui::Window::new("menu").show(ui.ctx(), |ui| {
            v.lays.entry(ui, viewer, Some(&v.decode), at, None);
        });
    }
}

/// SWD and ADIv5 over all of the fixture, decoded, `size` points.
fn host(size: egui::Vec2, drawn: bool) -> H {
    let file = std::fs::read(fixture()).unwrap();
    let mut h = host_of(file, size, drawn, &Arc::default());
    until(&mut h, "decoded", |h| finished(&h.state().decode));
    h.run_steps(2);
    h
}

/// SWD and ADIv5 over `file`, which its decode reads through `gate`.
fn host_of(file: Vec<u8>, size: egui::Vec2, drawn: bool, gate: &Arc<Gate>) -> H {
    let bytes: Arc<dyn escapement_tickwave_view::Bytes> = Arc::new(Arc::<[u8]>::from(file));
    let rec = Recording::open(Arc::clone(&bytes), Cache::new(1 << 20)).unwrap();
    let lanes = vec![rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()];
    let ctx = egui::Context::default();
    let gated = (Arc::clone(&bytes), Arc::clone(gate));
    let decode = move || {
        let (bytes, gate) = gated.clone();
        let gated = Arc::new(Gated { bytes, gate });
        Ok(Arc::new(Recording::open(gated, Cache::new(0))?))
    };
    let decode = Decode::start(
        &ctx,
        DecodeOptions::default(),
        registry(),
        Recipe::parse(SWD).unwrap(),
        decode,
    );
    let builder = Harness::builder().with_size(size).with_step_dt(1.0 / 60.0);
    let builder = if drawn { builder.wgpu() } else { builder };
    let mut h = builder.build_ui_state(
        frame,
        Host {
            viewer: None,
            state: ViewState {
                window: Window::At(100..rec.length() / 2),
                ..ViewState::default()
            },
            decode,
            decoded: opened(SWD),
            shelf: ShelfState::default(),
            lays: Lays::default(),
            cursors: Cursors::default(),
            lanes,
            shown: None,
            plot: None,
            palette: palette(),
            menu: None,
        },
    );
    // On the harness's own context, which holds the textures it draws.
    let open = move || Ok(Arc::clone(&bytes));
    let viewer = Viewer::open_bytes(&h.ctx, open, ViewerOptions::default(), None);
    h.state_mut().viewer = Some(viewer.unwrap());
    h
}

/// Steps `h` until it is `done`, or the fold has stood still for two minutes: it starts only after the
/// decode's own pass, and another after that.
fn until(h: &mut H, what: &str, done: impl Fn(&H) -> bool) {
    let mut at = folded(h);
    let mut t = Instant::now();
    while !done(h) {
        let now = folded(h);
        if now != at {
            (at, t) = (now, Instant::now());
        }
        assert!(t.elapsed() < Duration::from_secs(120), "{what}: {at:?}");
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn folded(h: &H) -> Option<crate::Folded> {
    h.state().shown.as_ref()?.persistence.clone()
}

/// Steps until the view that shows has folded all there is.
fn full(h: &mut H) -> crate::Folded {
    h.run_steps(2);
    until(h, "folded", |h| folded(h).is_some_and(|f| f.complete));
    h.run_steps(2);
    folded(h).unwrap()
}

/// Presses the button called `name`.
fn press(h: &mut H, name: &str) {
    h.get_by_role_and_label(Role::Button, name).click();
    h.run_steps(3);
}

/// Chooses `to` in the dropdown called `name`, whose list opens on what that says: Enter alone
/// changes nothing.
fn choose(h: &mut H, name: &str, to: &str) {
    press(h, name);
    h.key_press(Key::Enter);
    h.run_steps(3);
    press(h, name);
    let lines = h.get_all_by_role_and_label(Role::Button, to);
    lines.last().expect("a line of the list").click();
    h.run_steps(3);
}

fn has(h: &H, name: &str) -> bool {
    h.query_by_role_and_label(Role::Button, name).is_some()
}

/// Presses the plot's key for that.
fn zoom_in(h: &mut H) {
    let plot = h.state().plot.unwrap();
    h.ctx.memory_mut(|m| m.request_focus(plot));
    h.run_steps(2);
    h.key_press(Key::ArrowUp);
    h.run_steps(3);
}

const ALL: std::ops::Range<i64> = 0..i64::MAX;

/// How often channel `name` of the fixture goes the way of `rise` in `within`, counted from its
/// levels.
fn turns(name: &str, rise: bool, within: std::ops::Range<i64>) -> u64 {
    let rec = open();
    let c = rec.channel(name).unwrap();
    let never = AtomicBool::new(false);
    let (high, edges) = rec.edges(c, within.start, within.end, &never).unwrap();
    // The first edge of a wire that starts low is a rise, and every other one from it.
    let first = usize::from(high == rise);
    edges.iter().skip(first).step_by(2).count() as u64
}

/// Where each SWD transfer of the fixture starts.
fn transfers() -> Vec<i64> {
    let all = kept();
    let store = all.store(all.index("swd").unwrap());
    let schema = &all.definition(all.index("swd").unwrap()).schema;
    let of =
        |i: &&escapement_tickwave_decode::Item| schema.kind(i.id.kind).unwrap().name == "transfer";
    let starts = store.items().values().filter(of).map(|i| i.start);
    starts.collect()
}

/// The foot's entry says what it is of once there is a view, and pressed again gives back the rows
/// and the shelf as they were.
#[test]
fn the_foots_entry_lays_the_clock_over_itself_and_goes_back() {
    let mut h = host(vec2(1200.0, 800.0), false);
    h.state_mut().shelf.open(Some(List::Decoder("swd".into())));
    h.run_steps(4);
    let stretch = 377_105_000..377_130_000;
    let place = |h: &mut H| {
        let ends = [(stretch.start, None), (stretch.end, None)];
        h.state_mut().cursors.place_on(ends);
    };
    place(&mut h);
    let was = (h.state().state.window.clone(), h.state().cursors.ticks());
    // Between A and B, for both are there.
    press(&mut h, "persistence");
    assert_eq!(h.state().lays.shown(), Some("SWCLK-rises"));
    assert!(!h.state().shelf.shows(), "the shelf is out of its way");
    let all = turns("SWCLK", true, ALL);
    let between = turns("SWCLK", true, stretch.clone());
    assert!(0 < between && between < all, "{between}");
    assert_eq!(full(&mut h).anchors[0].total, Some(between));
    h.state_mut().lays.take_away();
    h.state_mut().cursors.clear();
    h.run_steps(2);
    press(&mut h, "persistence");
    let f = full(&mut h);
    let rises = turns("SWCLK", true, ALL);
    assert_eq!(
        (f.anchors[0].folded, f.anchors[0].total),
        (rises, Some(rises))
    );
    let says = format!("{} SWCLK rises", grouped(rises));
    assert!(has(&h, &says) && !has(&h, "persistence"), "{says}");
    // The other wire of the clock's decoder is a row of its own.
    let written = h.state().lays.views().written();
    assert!(written.is_empty(), "opening one is nothing to save");
    let rows = |h: &H| {
        let table = &h.state().lays.views().shown().unwrap().table;
        let names = table.traces.iter().map(|t| t.channel.clone());
        names.collect::<Vec<_>>()
    };
    assert_eq!(rows(&h), ["SWCLK", "SWDIO"]);
    place(&mut h);
    press(&mut h, &says);
    assert!(h.state().lays.shown().is_none() && h.state().shelf.shows());
    assert_eq!(
        (h.state().state.window.clone(), h.state().cursors.ticks()),
        was
    );
    assert!(folded(&h).is_none(), "the rows are back");
}

/// Another edge keeps the window, zoomed as it is; another wire or a kind takes one of its own, and the rows with
/// it. What was drawn stays until there is something of the other to draw.
#[test]
fn the_sentence_takes_the_view_at_something_else() {
    let mut h = host(vec2(1200.0, 800.0), false);
    press(&mut h, "persistence");
    let opened = full(&mut h);
    zoom_in(&mut h);
    let first = full(&mut h);
    assert_ne!(first.window, opened.window);
    choose(&mut h, "At what: every rise", "every fall");
    choose(&mut h, "At what: every fall", "every fall");
    let f = full(&mut h);
    assert_eq!(f.anchors[0].folded, turns("SWCLK", false, ALL));
    assert_eq!(f.window, first.window);
    choose(&mut h, "Of what: SWCLK", "SWDIO");
    let t = Instant::now();
    while !folded(&h).is_some_and(|f| f.complete) {
        assert!(
            !super::super::persistence::pictures(&h).is_empty(),
            "went blank"
        );
        assert!(t.elapsed() < Duration::from_secs(20));
        h.step();
    }
    let f = full(&mut h);
    assert_eq!(f.anchors[0].folded, turns("SWDIO", false, ALL));
    assert_ne!(f.window, first.window);
    choose(&mut h, "Of what: SWDIO", "every SWD transfer");
    let f = full(&mut h);
    assert_eq!(f.anchors[0].folded, transfers().len() as u64);
    assert!(
        !has(&h, "At what: every fall"),
        "a kind has no edge to choose"
    );
    assert!(h.state().lays.unsaved());
}

/// The marks along the strip are of all that was found of a kind, wherever the view looks now.
#[test]
fn what_was_decoded_is_marked_wherever_the_view_looks() {
    let mut h = host(vec2(1200.0, 800.0), false);
    let at = Anchor::Decoded {
        analysis: "swd".into(),
        kind: "transfer".into(),
    };
    let transfers = transfers();
    let (first, last) = (transfers[0], *transfers.last().unwrap());
    let half = first.midpoint(last);
    h.state_mut().lays.lay(&at, Some(half..i64::MAX / 2));
    let in_half = transfers.iter().filter(|t| **t >= half).count() as u64;
    assert_eq!(full(&mut h).anchors[0].folded, in_half);
    assert!(h.state().lays.marks().iter().all(|t| *t >= half));
    h.state_mut().lays.look_at(None);
    assert_eq!(full(&mut h).anchors[0].folded, transfers.len() as u64);
    let marks = h.state().lays.marks().to_vec();
    assert_eq!((marks[0], *marks.last().unwrap()), (first, last));
    h.state_mut().lays.look_at(Some((half, i64::MAX / 2)));
    assert_eq!(full(&mut h).anchors[0].folded, in_half);
    assert_eq!(h.state().lays.marks(), marks);
}

/// The bin takes the view away, for the rows, and what the host kept of it puts it back as it was.
#[test]
fn a_view_taken_away_comes_back_whole() {
    let mut h = host(vec2(1200.0, 800.0), false);
    press(&mut h, "persistence");
    choose(&mut h, "At what: every rise", "every fall");
    full(&mut h);
    zoom_in(&mut h);
    let was = h.state().lays.views().shown().unwrap().table.clone();
    assert_ne!(was.around, (-400, 1600), "zoomed in");
    let then = h.state().lays.kept().unwrap().to_vec();
    assert_eq!(h.state().lays.called(&then[0]), "SWCLK falls");
    press(&mut h, "Take this view away");
    assert!(h.state().lays.shown().is_none() && folded(&h).is_none());
    assert!(has(&h, "persistence"), "as if there had been none");
    assert_eq!(h.state().lays.kept(), Some(&[][..]));
    h.state_mut().lays.put_back(&then, &[]);
    h.run_steps(3);
    assert_eq!(h.state().lays.views().shown().unwrap().table, was);
    assert_eq!(full(&mut h).window, was.around.0..was.around.1);
}

/// With several views a dropdown says which it is, and each keeps its own window.
#[test]
fn several_views_have_a_dropdown_that_says_which() {
    let mut h = host(vec2(1200.0, 800.0), false);
    press(&mut h, "persistence");
    let first = full(&mut h);
    assert!(!has(&h, "Which persistence view: SWCLK rises"));
    let at = Anchor::Edge {
        channel: "SWDIO".into(),
        edge: Edge::Rise,
    };
    h.state_mut().lays.lay(&at, None);
    h.run_steps(2);
    let second = full(&mut h);
    choose(&mut h, "Which persistence view: SWDIO rises", "SWCLK rises");
    assert_eq!(h.state().lays.shown(), Some("SWCLK-rises"));
    assert_eq!(full(&mut h), first);
    choose(&mut h, "Which persistence view: SWCLK rises", "SWDIO rises");
    assert_eq!(full(&mut h), second);
}

/// Escape takes the view's cursors away first, and then goes back to the rows; so does what the
/// reader opens in the foot.
#[test]
fn escape_and_the_foots_lists_go_back_to_the_rows() {
    let mut h = host(vec2(1200.0, 800.0), false);
    press(&mut h, "persistence");
    full(&mut h);
    let plot = h.state().plot.unwrap();
    h.ctx.memory_mut(|m| m.request_focus(plot));
    h.state_mut()
        .lays
        .cursors
        .place_on([(0, None), (100, None)]);
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().lays.cursors.ticks(), [None; 2]);
    assert!(h.state().lays.shown().is_some(), "one Escape, one thing");
    h.ctx.memory_mut(|m| m.request_focus(plot));
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state().lays.shown().is_none());
    let says = format!("{} SWCLK rises", grouped(turns("SWCLK", true, ALL)));
    press(&mut h, &says);
    assert!(h.state().lays.shown().is_some());
    press(&mut h, "find");
    assert!(h.state().lays.shown().is_none());
    assert_eq!(h.state().shelf.opened(), Some(&List::Find));
}

/// A view of what is still being decoded fills as that goes on.
#[test]
fn a_view_of_a_kind_fills_as_it_is_decoded() {
    let (file, _) = super::super::record::swd_blocks(&swd_bits(2_000), 200);
    let gate = Arc::new(Gate::default());
    gate.slow(2_000);
    let mut h = host_of(file, vec2(1200.0, 800.0), false, &gate);
    let at = Anchor::Decoded {
        analysis: "swd".into(),
        kind: "transfer".into(),
    };
    until(&mut h, "some found", |h| h.state().lays.offers(&at));
    h.state_mut().lays.lay(&at, None);
    let so_far = |h: &H| folded(h).map_or(0, |f| f.anchors[0].folded);
    until(&mut h, "some folded", |h| so_far(h) > 0);
    let some = so_far(&h);
    // The writes of SELECT, CSW and TAR, then the reads.
    let all = 3 + 2_000;
    assert!(some < all && !folded(&h).unwrap().complete, "{some}");
    gate.slow(0);
    let f = full(&mut h);
    assert_eq!(f.anchors[0].folded, all);
}

/// A decoder named anew is called that in the view of what it found, in the entry of it at the foot
/// and in a menu's, and the view holds on to it by its id. How values are written changes none of it.
#[test]
fn a_view_calls_a_decoder_as_it_is_named_now() {
    let mut h = host(vec2(1200.0, 800.0), false);
    let at = Anchor::Decoded {
        analysis: "swd".into(),
        kind: "transfer".into(),
    };
    h.state_mut().lays.lay(&at, None);
    let folded = full(&mut h).anchors[0].folded;
    let was = h.state().lays.views().shown().unwrap().table.clone();
    h.state_mut().menu = Some(at);
    let says = |h: &H, name: &str| {
        let sentence = has(h, &format!("Of what: every {name} transfer"));
        let entry = format!("Lay every {name} transfer over the others");
        (
            sentence,
            has(h, &format!("{folded} {name} transfers")),
            has(h, &entry),
        )
    };
    h.run_steps(2);
    assert_eq!(says(&h, "SWD"), (true, true, true));
    h.state().decode.write_values(Notation::Binary);
    h.run_steps(3);
    assert_eq!(says(&h, "SWD"), (true, true, true));
    h.state_mut().decoded.decoders.change = Some(Change::Name(0, Some("Debug port".into())));
    h.run_steps(3);
    assert_eq!(says(&h, "Debug port"), (true, true, true));
    assert_eq!(full(&mut h).anchors[0].folded, folded);
    assert_eq!(h.state().lays.views().shown().unwrap().table, was);
}

/// A menu's entry on a decoded item has a picture of both wires around those on screen, before any
/// view has been opened.
#[test]
fn an_entry_pictures_the_items_on_screen() {
    let mut h = host(vec2(1200.0, 800.0), false);
    h.state_mut().state.window = Window::At(377_000_000..377_400_000);
    h.run_steps(2);
    let quiet = |h: &H| !h.state().decode.busy() && !h.state().viewer.as_ref().unwrap().busy();
    until(&mut h, "the items", quiet);
    let at = Anchor::Decoded {
        analysis: "swd".into(),
        kind: "transfer".into(),
    };
    h.state_mut().menu = Some(at.clone());
    until(&mut h, "its picture", |h| h.state().lays.pictured()[1] == 2);
    press(&mut h, "Lay every SWD transfer over the others");
    h.state_mut().menu = None;
    let table = &h.state().lays.views().shown().unwrap().table;
    assert_eq!(table.anchor, at);
    assert_eq!(full(&mut h).anchors[0].folded, transfers().len() as u64);
}

#[test]
#[ignore = "writes pictures where TICKWAVE_SHOTS says"]
fn shots() {
    let Some(dir) = std::env::var_os("TICKWAVE_SHOTS").map(PathBuf::from) else {
        return;
    };
    let mut h = host(vec2(1440.0, 900.0), true);
    h.ctx.set_visuals(egui::Visuals::light());
    let shot = |h: &mut H, name: &str| {
        h.render().unwrap().save(dir.join(name)).unwrap();
    };
    shot(&mut h, "rows.png");
    press(&mut h, "persistence");
    full(&mut h);
    shot(&mut h, "clock.png");
    h.state_mut().lays.look_at(Some((300_000_000, 387_000_000)));
    for (x, pressed) in [(400.0, Some(true)), (700.0, None), (700.0, Some(false))] {
        let at = egui::pos2(x, 500.0);
        h.event(egui::Event::PointerMoved(at));
        if let Some(pressed) = pressed {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.step();
    }
    full(&mut h);
    shot(&mut h, "part.png");
}
