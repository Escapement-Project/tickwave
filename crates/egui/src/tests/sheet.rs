//! What drops down from its control (`sheet`): what opens and shuts it, where the focus goes, where
//! it stands, and its entries.

use egui::accesskit::Role;
use egui::{Area, Id, Key, Pos2, Rect, Response, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

use super::palette;
use crate::icons::Mark;
use crate::keys::Press;
use crate::sheet::{Entry, Sheet, Stands, group};

struct Host {
    open: bool,
    lasts: bool,
    /// Whether the control beside it has the focus back.
    back: bool,
    stands: Stands,
    /// Where its control lies.
    at: Pos2,
    /// Whether what lies under it is what it is about.
    keeps: bool,
    /// But for this.
    but: Vec<Rect>,
    /// Whether that has something to put back.
    undoes: bool,
    /// How many times Escape was left to it.
    escapes: usize,
    /// How many lines it holds.
    lines: usize,
    off: Option<&'static str>,
    waits: bool,
    pressed: usize,
    /// What the control beside it was pressed.
    other: usize,
}

const WHY: &str = "Nothing is unsaved";

fn ui(ui: &mut egui::Ui, h: &mut Host) {
    let p = palette();
    let put = |ui: &mut egui::Ui, at: Pos2, words: &str| -> Response {
        ui.put(
            Rect::from_min_size(at, vec2(70.0, 28.0)),
            egui::Button::new(words),
        )
    };
    let by = put(ui, h.at, "Opener");
    if by.clicked() {
        h.open = !h.open;
    }
    let said = Id::unique("said");
    Area::new(said)
        .fixed_pos([10.0, 520.0])
        .show(ui.ctx(), |ui| ui.label("What is told"));
    let sheet = Sheet::new(Id::unique("sheet"), &by, "What it is");
    let sheet = sheet.stands(by.rect, h.stands).lasts(h.lasts).with(said);
    let other = put(ui, Pos2::new(10.0, 560.0), "Other");
    h.other += usize::from(other.clicked());
    let sheet = sheet.back(h.back.then_some(other.id));
    let about = [other.rect];
    let sheet = sheet.keeps(if h.keeps { &about } else { &[] }, &h.but);
    let sheet = sheet.undoes(h.undoes);
    sheet.show(ui.ctx(), &p, &mut h.open, |ui| {
        ui.menu_button("Which", |ui| ui.label("This one"));
        (0..h.lines).for_each(|k| drop(ui.label(format!("Line {k}"))));
        group(ui, &p, |ui| {
            let save = Entry::new(Mark::Save, "Save").key(Some(Press::Ctrl(Key::S)));
            let save = save.off(h.off).waits(h.waits);
            h.pressed += usize::from(save.show(ui, &p));
            Entry::new(Mark::Channel, "Channels").on(true).show(ui, &p);
        });
    });
    h.escapes += usize::from(ui.input(|i| i.key_pressed(Key::Escape)));
}

fn shown() -> Harness<'static, Host> {
    let host = Host {
        open: false,
        lasts: false,
        back: false,
        stands: Stands::Beside,
        at: Pos2::new(10.0, 10.0),
        keeps: false,
        but: Vec::new(),
        undoes: false,
        escapes: 0,
        lines: 2,
        off: None,
        waits: false,
        pressed: 0,
        other: 0,
    };
    let builder = Harness::builder().with_size(vec2(600.0, 600.0));
    builder.build_ui_state(ui, host)
}

fn press(h: &mut Harness<'_, Host>, name: &str) {
    h.get_by_role_and_label(Role::Button, name).click();
    h.run_steps(3);
}

/// A press as a reader's, by its place.
fn press_at(h: &mut Harness<'_, Host>, at: Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

/// The sheet, with its edge.
fn sheet(h: &Harness<'_, Host>) -> Option<Rect> {
    h.query_by_role_and_label(Role::Dialog, "What it is")
        .map(|n| n.rect().expand(1.0))
}

fn focused(h: &Harness<'_, Host>, name: &str) -> bool {
    h.get_all_by_label(name).any(|n| n.is_focused())
}

/// Its control opens it and shuts it, and so do its cross and Escape, which give that control the
/// focus back.
#[test]
fn its_control_opens_it_and_shuts_it() {
    let mut h = shown();
    press(&mut h, "Opener");
    assert!(sheet(&h).is_some() && focused(&h, "What it is"));
    press(&mut h, "Opener");
    assert_eq!(sheet(&h), None);
    for shuts in [Some("Shut"), None] {
        press(&mut h, "Opener");
        assert!(sheet(&h).is_some());
        match shuts {
            Some(cross) => press(&mut h, cross),
            None => {
                h.key_press(Key::Escape);
                h.run_steps(3);
            }
        }
        assert_eq!(sheet(&h), None, "{shuts:?}");
        assert!(focused(&h, "Opener"), "{shuts:?}");
    }
}

/// One that a key opened gives the focus back to what had it, also as its host shuts it, unless that
/// has gone elsewhere by then.
#[test]
fn the_focus_goes_back_to_what_had_it() {
    let mut h = shown();
    h.state_mut().back = true;
    for shuts in ["the key", "Escape"] {
        h.state_mut().open = true;
        h.run_steps(3);
        assert!(focused(&h, "What it is"), "{shuts}");
        match shuts {
            "Escape" => h.key_press(Key::Escape),
            _ => h.state_mut().open = false,
        }
        h.run_steps(3);
        assert_eq!(sheet(&h), None, "{shuts}");
        assert!(focused(&h, "Other"), "{shuts}");
    }
    (h.state_mut().open, h.state_mut().lasts) = (true, true);
    h.run_steps(3);
    h.get_by_label("Opener").focus();
    h.run_steps(3);
    h.state_mut().open = false;
    h.run_steps(3);
    assert!(focused(&h, "Opener"));
}

/// A press elsewhere shuts it and does what it does there; one in it, or on what goes with it,
/// leaves it, and with `lasts` any does.
#[test]
fn a_press_elsewhere_shuts_it() {
    let mut h = shown();
    press(&mut h, "Opener");
    for in_it in ["Line 1", "What is told"] {
        let at = h.get_by_label(in_it).rect().center();
        press_at(&mut h, at);
        assert!(sheet(&h).is_some(), "{in_it}");
    }
    h.state_mut().lasts = true;
    let other = h.get_by_label("Other").rect().center();
    press_at(&mut h, other);
    assert!(sheet(&h).is_some());
    h.state_mut().lasts = false;
    press_at(&mut h, other);
    assert_eq!(sheet(&h), None);
    assert_eq!(h.state().other, 2);
    // A press on its control is that control's alone.
    press(&mut h, "Opener");
    let at = h.get_by_label("Opener").rect().center();
    press_at(&mut h, at);
    assert_eq!(sheet(&h), None);
}

/// One about something elsewhere in the window stays open while the reader is at that, but for what the
/// host takes out of it: a control there shuts it only where it lies whole in what is taken out.
#[test]
fn what_it_is_about_leaves_it_open() {
    // How much of what it is about is taken out of it.
    for (keeps, but) in [(false, 0.0), (true, 0.0), (true, 1.0), (true, 0.4)] {
        for keys in [false, true] {
            let mut h = shown();
            h.state_mut().keeps = keeps;
            let at = h.get_by_label("Other").rect();
            let out = Rect::from_min_size(at.min, at.size() * but);
            h.state_mut().but = Vec::from_iter((but > 0.0).then_some(out));
            press(&mut h, "Opener");
            match keys {
                true => h.get_by_label("Other").focus(),
                false => press_at(&mut h, at.center()),
            }
            h.run_steps(3);
            let case = format!("keeps {keeps}, but {but} of it, by the keys {keys}");
            assert_eq!(sheet(&h).is_some(), keeps && but < 1.0, "{case}");
        }
    }
}

/// Escape is first for what it is about while the pointer drags there, and where that has something to
/// put back; not where the focus is in the sheet, nor with nothing to put back.
#[test]
fn escape_is_first_for_what_it_is_about() {
    for (undoes, inside, drags, theirs) in [
        (false, false, false, false),
        (true, false, false, true),
        (true, true, false, false),
        (false, true, true, true),
    ] {
        let mut h = shown();
        h.state_mut().keeps = true;
        h.state_mut().undoes = undoes;
        press(&mut h, "Opener");
        let at = h.get_by_label("Other").rect().center();
        if !inside {
            h.get_by_label("Other").focus();
            h.run_steps(2);
        }
        if drags {
            h.hover_at(at);
            h.step();
            h.drag_at(at);
            h.step();
        }
        h.key_press(Key::Escape);
        h.run_steps(3);
        let case = format!("undoes {undoes}, focus inside {inside}, drags {drags}");
        assert_eq!(sheet(&h).is_some(), theirs, "{case}");
        assert_eq!(h.state().escapes, usize::from(theirs), "{case}");
    }
}

/// What comes into it while it's open has the room it would have had as it opened.
#[test]
fn it_grows_with_what_it_holds() {
    let mut h = shown();
    h.state_mut().lines = 12;
    press(&mut h, "Opener");
    let whole = sheet(&h).unwrap().height();
    press(&mut h, "Opener");
    h.state_mut().lines = 2;
    press(&mut h, "Opener");
    assert!(sheet(&h).unwrap().height() < whole);
    h.state_mut().lines = 12;
    h.run_steps(3);
    assert_eq!(sheet(&h).unwrap().height(), whole);
}

/// One beside its control near the window's foot goes up as far as what it holds takes, further as that
/// grows, and stays there as it shrinks.
#[test]
fn one_beside_its_control_goes_up_as_it_grows() {
    let mut h = shown();
    h.state_mut().at = Pos2::new(10.0, 500.0);
    h.run_steps(2);
    press(&mut h, "Opener");
    let tops = [2, 12, 2].map(|lines| {
        h.state_mut().lines = lines;
        // In the frame it grows in already.
        h.step();
        let sheet = sheet(&h).unwrap();
        assert!(sheet.bottom() <= 594.0, "{lines}: {sheet:?}");
        (sheet.top(), 592.0 - sheet.bottom())
    });
    let [(few, _), (many, below), (again, _)] = tops;
    assert!(many < few && few < 500.0, "{tops:?}");
    assert!(below.abs() <= 2.0, "no further than it takes: {tops:?}");
    assert_eq!(again, many);
    // Shut and opened again, it is as high as what it holds now takes.
    press(&mut h, "Opener");
    press(&mut h, "Opener");
    assert_eq!(sheet(&h).unwrap().top(), few);
}

/// Tab past its last control shuts it, and the focus stays where it went.
#[test]
fn the_focus_going_elsewhere_shuts_it() {
    let mut h = shown();
    press(&mut h, "Opener");
    let mut been = Vec::new();
    while sheet(&h).is_some() {
        let on = ["What it is", "Shut", "Which", "Save", "Channels"];
        been.extend(on.into_iter().find(|name| focused(&h, name)));
        assert!(been.len() < 9, "{been:?}");
        h.key_press(Key::Tab);
        h.run_steps(3);
    }
    assert_eq!(been, ["What it is", "Shut", "Which", "Save", "Channels"]);
    assert!(!focused(&h, "Opener") && h.ctx.memory(|m| m.focused()).is_some());
}

/// Escape shuts a list opened in it alone.
#[test]
fn escape_is_first_for_a_list_open_in_it() {
    let mut h = shown();
    press(&mut h, "Opener");
    press(&mut h, "Which");
    assert!(h.query_by_label("This one").is_some());
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("This one").is_none() && sheet(&h).is_some());
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(sheet(&h), None);
}

/// An entry does what it says and shuts the sheet. One that's off says why, under it and to a reader
/// that doesn't see it, and does nothing.
#[test]
fn an_entry_shuts_it_and_one_that_is_off_says_why() {
    let mut h = shown();
    h.state_mut().off = Some(WHY);
    press(&mut h, "Opener");
    let off = h.get_by_role_and_label(Role::Button, "Save");
    let node = off.accesskit_node();
    assert!(node.is_disabled());
    assert_eq!(node.description().as_deref(), Some(WHY));
    let (at, tall) = (off.rect().center(), off.rect().height());
    press_at(&mut h, at);
    assert!(sheet(&h).is_some());
    h.state_mut().off = None;
    h.run_steps(2);
    let on = h.get_by_role_and_label(Role::Button, "Save").rect();
    assert!(on.height() < tall, "{on:?}");
    let channels = h.get_by_role_and_label(Role::Button, "Channels");
    assert_eq!(channels.accesskit_node().data().is_expanded(), Some(true));
    press_at(&mut h, on.center());
    assert_eq!((sheet(&h), h.state().pressed), (None, 1));
    assert!(focused(&h, "Opener"));
}

/// One that waits a moment can't be pressed, and what is under it stays in its place as it can.
#[test]
fn an_entry_that_waits_moves_nothing() {
    let mut h = shown();
    h.state_mut().waits = true;
    press(&mut h, "Opener");
    let at = |h: &Harness<Host>, name| h.get_by_role_and_label(Role::Button, name).rect();
    let (save, under) = (at(&h, "Save"), at(&h, "Channels"));
    let node = h.get_by_role_and_label(Role::Button, "Save");
    assert!(node.accesskit_node().is_disabled());
    press_at(&mut h, save.center());
    assert!(sheet(&h).is_some());
    h.state_mut().waits = false;
    h.run_steps(2);
    assert_eq!((at(&h, "Save"), at(&h, "Channels")), (save, under));
    press_at(&mut h, save.center());
    assert_eq!((sheet(&h), h.state().pressed), (None, 1));
}

/// It stands under or beside what it drops from, all of it in the window: further left where that is
/// too narrow, further up or over its control where it's too low, and what is too long for it scrolls
/// under the title.
#[test]
fn it_stands_by_its_control_in_the_window() {
    let window = Rect::from_min_size(Pos2::ZERO, Vec2::splat(600.0));
    let stood = |stands: Stands, at: [f32; 2], lines: usize| {
        let mut h = shown();
        (h.state_mut().stands, h.state_mut().at) = (stands, at.into());
        h.state_mut().lines = lines;
        h.run_steps(2);
        press(&mut h, "Opener");
        let by = h.get_by_role_and_label(Role::Button, "Opener").rect();
        (sheet(&h).unwrap(), by, h)
    };
    let (sheet, by, _) = stood(Stands::Beside, [10.0, 10.0], 2);
    assert_eq!((sheet.left(), sheet.top()), (by.right() + 8.0, by.top()));
    assert!((340.0..343.0).contains(&sheet.width()), "{sheet:?}");
    let (sheet, by, _) = stood(Stands::Under, [10.0, 10.0], 2);
    assert_eq!((sheet.left(), sheet.top()), (by.left(), by.bottom() + 8.0));
    let (sheet, by, _) = stood(Stands::Under, [10.0, 500.0], 2);
    assert_eq!((sheet.left(), sheet.bottom()), (by.left(), by.top() - 8.0));
    for (at, lines) in [([500.0, 10.0], 2), ([10.0, 500.0], 60)] {
        for stands in [Stands::Under, Stands::Beside] {
            let (sheet, _, h) = stood(stands, at, lines);
            assert!(window.contains_rect(sheet), "{stands:?} {at:?}: {sheet:?}");
            let title = h.get_by_label("Shut").rect();
            assert!(sheet.contains_rect(title), "{sheet:?} {title:?}");
        }
    }
}

/// Where it is too long for the window, what the keys go to comes into sight.
#[test]
fn the_keys_scroll_it() {
    let mut h = shown();
    h.state_mut().lines = 60;
    press(&mut h, "Opener");
    let whole = sheet(&h).unwrap();
    let last = |h: &Harness<Host>| h.get_by_role_and_label(Role::Button, "Channels").rect();
    assert!(!whole.contains_rect(last(&h)), "{:?}", last(&h));
    for stop in ["Shut", "Which", "Save", "Channels"] {
        h.key_press(Key::Tab);
        h.run_steps(30);
        assert!(focused(&h, stop), "{stop}");
    }
    assert!(whole.contains_rect(last(&h)), "{:?}", last(&h));
}
