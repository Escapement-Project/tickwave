//! A shelf that its host draws itself (`DecodedGraph::shelved`), and what a host reads to draw a list
//! of the decoders and to show an item its own way.

use super::{
    Decode, DecodeState, Duration, Graph, Harness, Instant, Phase, Queryable, Range, SWD,
    ViewState, Viewer, Window, decoding, finished, fixture, listed, of_kind, open, palette,
};
use super::{first_row, opened};
use crate::Step;
use crate::decode::Bound;
use crate::shelf::{List, Shelf, ShelfState};
use egui::accesskit::Role;

struct Hosted {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    shelf: ShelfState,
    lanes: Vec<usize>,
    /// Whether the host draws a shelf.
    open: bool,
    drawn: Option<(crate::Shown, f32)>,
    /// The shelf's height in each frame that asked for the item's row.
    brought: Vec<f32>,
    /// Its height in the last frame.
    tall: f32,
    /// The host's own control for the first decoder's settings is pressed.
    settings: bool,
    /// Decoders being bound are there between the graph and the shelf.
    between: bool,
}

/// SWCLK and SWDIO over the first three transfers, decoded, with a shelf where `shelf`.
fn hosted(shelf: bool) -> Harness<'static, Hosted> {
    hosted_by(SWD, shelf)
}

/// `hosted` with the decoders of `recipe`.
fn hosted_by(recipe: &str, shelf: bool) -> Harness<'static, Hosted> {
    let rec = open();
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let window = transfers[0].1.start - 10_000..transfers[2].1.end + 10_000;
    let lanes = vec![rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()];
    let ctx = egui::Context::default();
    let v = Hosted {
        viewer: Viewer::open(&ctx, &fixture()).unwrap(),
        state: ViewState {
            window: Window::At(window),
            ..ViewState::default()
        },
        decode: decoding(&ctx, recipe),
        decoded: opened(recipe),
        shelf: ShelfState::default(),
        lanes,
        open: shelf,
        drawn: None,
        brought: Vec::new(),
        tall: 0.0,
        settings: false,
        between: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1000.0, 1100.0))
        .build_ui_state(draw, v);
    frames_until(&mut h, |v| {
        let g = v.decode.lock();
        let drawn = matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.is_some());
        drop(g);
        drawn && finished(&v.decode)
    });
    h
}

fn draw(ui: &mut egui::Ui, v: &mut Hosted) {
    let palette = palette();
    let room = v.shelf.room(ui.max_rect());
    let r = ui
        .scope_builder(egui::UiBuilder::new().max_rect(room.above), |ui| {
            let graph = Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                .lanes(&v.lanes)
                .motion(false);
            ui.add(graph.decoded(&v.decode, &mut v.decoded).shelved())
        })
        .inner;
    let shown = Graph::shown(&r);
    v.drawn = shown.clone().map(first_row);
    if std::mem::take(&mut v.settings) {
        v.decoded.edit_decoder("swd", &r);
    }
    while v.between && v.decode.lock().rebinding {
        std::thread::yield_now();
    }
    if let (true, Some(shown)) = (v.open, shown) {
        let asks = Shelf::new(&palette, &mut v.shelf, &v.viewer, &shown, r.id)
            .decoded(&v.decode, &mut v.decoded)
            .show(ui, room);
        v.tall = room.shelf.height();
        if asks.item {
            v.brought.push(v.tall);
        }
    }
}

fn frames_until(h: &mut Harness<'static, Hosted>, done: impl Fn(&Hosted) -> bool) {
    let t = Instant::now();
    while !done(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20));
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Where the middle of `item` is drawn on the first track.
fn on_track(h: &Harness<'static, Hosted>, item: &Range<i64>) -> egui::Pos2 {
    let (shown, top) = h.state().drawn.as_ref().unwrap();
    let w = &shown.window;
    let per = (w.end - w.start) as f32 / (shown.plot.end - shown.plot.start);
    let middle = (item.start + item.end) / 2 - w.start;
    egui::pos2(shown.plot.start + middle as f32 / per, top + 12.0)
}

/// With only the foot of a shelf there, nothing is read of the stores until an item is selected.
/// Then a step goes to the next, and the shelf comes and has the item at once.
#[test]
fn a_step_goes_on_while_no_shelf_shows() {
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let mut h = hosted(true);
    h.run_steps(5);
    let near = |h: &Harness<'static, Hosted>, k: usize| {
        let all = super::kept();
        let schema = &all.definition(all.index("swd").unwrap()).schema;
        (h.state().decoded.chosen).neighbours(schema, (0, transfers[k].0))
    };
    assert_eq!(near(&h, 1), (None, None), "nothing selected, nothing read");
    h.state_mut().decoded.chosen.selected = Some((0, transfers[0].0));
    h.run_steps(3);
    assert_eq!(near(&h, 1), (Some(transfers[0].0), Some(transfers[2].0)));
    assert!(!h.state().shelf.shows());
    let v = h.state_mut();
    assert!(v.decode.can_step(&v.decoded, Step::Next));
    v.decode.step(&mut v.decoded, Step::Next);
    assert_eq!(v.decoded.chosen.selected, Some((0, transfers[1].0)));
    h.step();
    assert!(h.state().shelf.shows(), "a step goes to an item");
    assert!(h.query_by_label("Next transfer").is_some());
}

/// A decoder taken off, whose words the card of the item selected has, can be gone by the time the
/// shelf is drawn: that stands on the item all the same.
#[test]
fn the_decoders_can_change_between_the_graph_and_the_shelf() {
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let mut h = hosted_by(super::changed::THREE, true);
    let v = h.state_mut();
    v.decoded.chosen.selected = Some((1, transfers[0].0));
    v.shelf.show_item();
    let beside = |v: &Hosted| {
        let about = v.decoded.chosen.shown().map(|kept| &kept.about);
        about.and_then(|about| Some(about.moment.as_ref()?.beside.len()))
    };
    frames_until(&mut h, |v| beside(v) == Some(2));
    h.run_steps(3);
    let v = h.state_mut();
    v.decoded.decoders.change = Some(crate::decode::Change::Remove(0));
    v.between = true;
    h.run_steps(3);
    assert_eq!(h.state().decoded.chosen.selected, Some((0, transfers[0].0)));
    frames_until(&mut h, |v| beside(v) == Some(1));
}

/// The host is asked for the row of an item gone to once the shelf is as tall as the item makes it,
/// and not again. One clicked on the plot asks for nothing: its row is under the pointer.
#[test]
fn an_items_row_is_asked_for_at_the_shelfs_full_height() {
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let mut h = hosted(true);
    let v = h.state_mut();
    v.decoded.chosen.selected = Some((0, transfers[0].0));
    v.shelf.show_item();
    frames_until(&mut h, |v| {
        v.decoded
            .chosen
            .shown()
            .is_some_and(|k| k.at == (0, transfers[0].0))
    });
    h.run_steps(5);
    let brought = std::mem::take(&mut h.state_mut().brought);
    assert_eq!(brought.last(), Some(&h.state().tall), "{brought:?}");
    h.run_steps(5);
    assert!(h.state().brought.is_empty(), "asked for again");
    let at = on_track(&h, &transfers[1].1);
    super::super::click(&mut h, at);
    h.run_steps(5);
    assert_eq!(h.state().decoded.chosen.selected, Some((0, transfers[1].0)));
    assert!(h.state().brought.is_empty(), "asked for one clicked");
}

/// The span the pointer rests on in the list is lit on the tracks, and no longer once that is shut
/// from under it.
#[test]
fn what_the_list_lit_goes_out_with_it() {
    let mut h = hosted(true);
    let swd = List::Decoder("swd".to_owned());
    h.state_mut().shelf.open(Some(swd));
    frames_until(&mut h, |v| listed(&v.decode, 0).is_some());
    h.run_steps(3);
    let at = (h.get_all_by_role(Role::ListBoxOption).next().unwrap()).rect();
    h.event(egui::Event::PointerMoved(at.center()));
    h.run_steps(2);
    assert!(
        h.state().decoded.chosen.lit.is_some(),
        "lit under the pointer"
    );
    h.state_mut().shelf.open(None);
    h.run_steps(2);
    assert_eq!(h.state().decoded.chosen.lit, None);
}

/// A host is told of each item the reader goes to on the tracks, the one already selected too, and
/// once each; a right click, which asks for a menu, isn't one.
#[test]
fn a_host_is_told_of_an_item_the_reader_goes_to() {
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let mut h = hosted(false);
    let click = |h: &mut Harness<'static, Hosted>, at| {
        for pressed in [true, false] {
            h.event(egui::Event::PointerMoved(at));
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.run_steps(1);
    };
    let at = on_track(&h, &transfers[1].1);
    super::super::right_click(&mut h, at);
    assert_eq!(h.state().decoded.chosen.selected, Some((0, transfers[1].0)));
    assert!(!h.state_mut().decoded.take_picked(), "a right click");
    for case in ["the one selected", "again"] {
        click(&mut h, at);
        assert!(h.state_mut().decoded.take_picked(), "{case}");
        assert!(!h.state_mut().decoded.take_picked(), "{case}, told once");
    }
    // Enter on the plot takes the item in its middle.
    let item = &transfers[1].1;
    h.state_mut().state.window = Window::At(item.start - 5_000..item.end + 5_000);
    h.run_steps(2);
    h.get_by_label_contains("Plot.").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    let t = Instant::now();
    while !h.state_mut().decoded.take_picked() {
        assert!(t.elapsed() < Duration::from_secs(10), "Enter");
        h.step();
    }
}

/// A host's own list has each analysis by its name with what it reads, and opens the settings of
/// one, as its name on the tracks does.
#[test]
fn a_hosts_list_of_the_decoders_names_what_each_reads_and_opens_its_settings() {
    let mut h = hosted(true);
    let reads = |h: &Harness<'static, Hosted>| -> Vec<(String, Vec<String>, Option<String>)> {
        let bound = h.state().decode.analyses().into_iter();
        bound
            .map(
                |Bound {
                     name, channels, on, ..
                 }| (name, channels, on),
            )
            .collect()
    };
    let swclk = ["SWCLK", "SWDIO"].map(str::to_owned).to_vec();
    let [first, second] = &reads(&h)[..] else {
        panic!("{:?}", reads(&h));
    };
    assert_eq!(*first, ("SWD".to_owned(), swclk, None));
    assert_eq!((&second.1, &second.2), (&vec![], &Some("SWD".to_owned())));
    let settings = h.state().decode.settings().expect("bound");
    assert_eq!(settings.switch, "Use the recording's settings");
    assert!(!settings.can_switch, "the recording's already");
    assert!(!crate::tests::form_open(&h));
    h.state_mut().settings = true;
    h.run_steps(3);
    assert!(crate::tests::form_open(&h), "SWD's form");
}

/// A host takes a change back by giving the decode the analyses it had, their rows where they were. One
/// that can't be bound leaves them all as they are.
#[test]
fn a_host_puts_the_analyses_back() {
    let mut h = hosted(false);
    let had = h.state().decode.recipe();
    let lies = |v: &Hosted, id: &str| v.decode.row_of(&v.decoded, id).map(|row| row.at.min);
    let first = |v: &Hosted| v.drawn.as_ref().map(|(_, top)| *top);
    assert_eq!(lies(h.state(), "swd"), first(h.state()));
    assert_eq!(lies(h.state(), "none"), None);

    let v = h.state_mut();
    v.decode.take_off(&mut v.decoded, "swd");
    h.run_steps(2);
    assert_eq!(h.state().decode.recipe().analyses.len(), 0);
    assert_eq!(lies(h.state(), "swd"), None);
    let v = h.state_mut();
    v.decode.take_recipe(&mut v.decoded, &had);
    frames_until(&mut h, |v| lies(v, "swd").is_some() && finished(&v.decode));
    assert_eq!(h.state().decode.recipe(), had);
    assert_eq!(lies(h.state(), "swd"), first(h.state()));

    let mut other = had.clone();
    other.analyses.truncate(1);
    other.analyses[0].decoder = "none".into();
    let v = h.state_mut();
    v.decode.take_recipe(&mut v.decoded, &other);
    h.run_steps(2);
    assert_eq!(h.state().decode.recipe(), had);
}
