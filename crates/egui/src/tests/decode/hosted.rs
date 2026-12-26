//! The panel in room of its host's own (`Place::Host`, `Decode::panel`), and what a host reads to
//! draw a list of the decoders and to bring its panel up.

use super::{
    Decode, DecodeState, Duration, Graph, Harness, Instant, Phase, Place, Queryable, Range, SWD,
    ViewState, Viewer, Window, decoding, finished, fixture, of_kind, open, palette,
};
use crate::Step;
use crate::decode::Bound;
use crate::panel::Tab;
use egui::accesskit::Role;

/// The host's room: down the right of the window, under a row of its own.
const ROOM: egui::Rect = egui::Rect {
    min: egui::pos2(1000.0, 60.0),
    max: egui::pos2(1400.0, 560.0),
};

struct Hosted {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    lanes: Vec<usize>,
    /// Whether the host shows its panel.
    open: bool,
    drawn: Option<(crate::Shown, f32)>,
    /// The host's own control for the first decoder's settings is pressed.
    settings: bool,
}

/// SWCLK and SWDIO over the first three transfers, decoded, the host's panel shown where `open`.
fn hosted(open_panel: bool) -> Harness<'static, Hosted> {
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
        decode: decoding(&ctx, SWD),
        decoded: DecodeState::default(),
        lanes,
        open: open_panel,
        drawn: None,
        settings: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 700.0))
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
    let left = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(ROOM.left(), 700.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
        let r = ui.add(
            Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                .lanes(&v.lanes)
                .motion(false)
                .decoded(&v.decode, &mut v.decoded)
                .panel(Place::Host { drawn: v.open }),
        );
        let top = r.rect.bottom() + ui.spacing().item_spacing.y;
        v.drawn = Graph::shown(&r).map(|s| (s, top));
        if std::mem::take(&mut v.settings) {
            v.decoded.edit_decoder("swd", &r);
        }
    });
    if v.open {
        ui.scope_builder(egui::UiBuilder::new().max_rect(ROOM), |ui| {
            v.decode.panel(ui, &mut v.decoded, &palette);
        });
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

/// The panel is drawn once, in the host's room and filling it, with no control of its own to put it
/// away: one a graph's own panel had put away shows here too. The names have their controls.
#[test]
fn a_panel_in_the_hosts_room_fills_it_and_has_no_control_to_put_it_away() {
    let mut h = hosted(true);
    h.state_mut().decoded.panel.collapsed = true;
    h.run_steps(2);
    let tabs: Vec<_> = h.get_all_by_role(Role::Tab).map(|t| t.rect()).collect();
    assert_eq!(tabs.len(), 3);
    assert!(tabs.iter().all(|t| ROOM.contains_rect(*t)), "{tabs:?}");
    for sign in ["⇤", "⇥"] {
        assert!(h.query_by_label(sign).is_none(), "{sign}");
    }
    let head = palette().raised;
    let wide = (h.output().shapes.iter()).any(|s| match &s.shape {
        egui::Shape::Vec(v) => v.iter().any(|s| match s {
            egui::Shape::Rect(r) => r.fill == head && r.rect.x_range() == ROOM.x_range(),
            _ => false,
        }),
        _ => false,
    });
    assert!(wide, "its head goes across the room");
    assert!(h.query_by_label("SWD").is_some(), "a name's control");
    h.state_mut().open = false;
    h.run_steps(2);
    assert!(h.query_by_role(Role::Tab).is_none(), "nothing in its place");
}

/// With the host's panel not shown, nothing is read of the stores until an item is selected. Then a
/// step goes to the next and the panel, once shown, has the item at once.
#[test]
fn a_step_goes_on_while_the_hosts_panel_is_not_shown() {
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let mut h = hosted(false);
    h.run_steps(5);
    let near = |h: &Harness<'static, Hosted>, k: usize| {
        h.state().decoded.panel.neighbours((0, transfers[k].0))
    };
    assert_eq!(near(&h, 1), (None, None), "nothing selected, nothing read");
    h.state_mut().decoded.panel.selected = Some((0, transfers[0].0));
    h.run_steps(3);
    assert_eq!(near(&h, 1), (Some(transfers[0].0), Some(transfers[2].0)));
    let v = h.state_mut();
    assert!(v.decode.can_step(&v.decoded, Step::Next));
    assert!(!v.decoded.take_picked());
    v.decode.step(&mut v.decoded, Step::Next);
    assert!(v.decoded.take_picked(), "a step goes to an item");
    assert_eq!(v.decoded.panel.selected, Some((0, transfers[1].0)));
    h.state_mut().open = true;
    h.step();
    assert!(h.query_by_label("next transfer \u{25b8}").is_some());
}

/// The span the pointer rests on in the panel is lit on the tracks, and no longer once the host has
/// put the panel away from under it.
#[test]
fn what_the_hosts_panel_lit_goes_out_with_it() {
    let mut h = hosted(true);
    h.state_mut().decoded.panel.tab = Tab::List;
    h.run_steps(3);
    let at = h
        .get_all_by_role(Role::ListBoxOption)
        .next()
        .unwrap()
        .rect();
    h.event(egui::Event::PointerMoved(at.center()));
    h.run_steps(2);
    assert!(
        h.state().decoded.panel.lit.is_some(),
        "lit under the pointer"
    );
    h.state_mut().open = false;
    h.step();
    assert_eq!(h.state().decoded.panel.lit, None);
}

/// A host is told of each item the reader goes to on the tracks, the one already selected too, and
/// once each; a right click, which asks for a menu, isn't one.
#[test]
fn a_host_is_told_of_an_item_the_reader_goes_to() {
    let transfers = of_kind(escapement_tickwave_decoders::swd::TRANSFER);
    let mut h = hosted(true);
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
    assert_eq!(h.state().decoded.panel.selected, Some((0, transfers[1].0)));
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
    assert!(h.query_by_label("Save").is_none());
    h.state_mut().settings = true;
    h.run_steps(3);
    assert!(h.query_by_label("Save").is_some(), "SWD's dialog");
}
