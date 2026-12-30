//! The menu of a decoder's row.

use super::right_click::words;
use super::*;

/// What the row of SWD has in its menu while it is open, as it is by itself on both channels, and no
/// list is.
const ON_SWD: [&str; 9] = [
    "SWD",
    "Settings…",
    "Fold into one row",
    "List what it found",
    "Move up",
    "Move down",
    "Keep it at the top",
    "Hide it",
    "Take it off",
];

impl Scene {
    /// Takes `entry` from the menu of the decoder `name`, asked for at its name.
    #[track_caller]
    pub(super) fn take(&mut self, name: &str, entry: &str) {
        let at = self.name_at(name).rect.center();
        let menu = self.right_clicked(at);
        assert_eq!(words(&menu)[0], name);
        self.chosen(&menu, entry);
        self.quiet();
    }
}

/// The decoder that opened by itself stays open as one comes that shares its wires, with which none
/// would have.
#[test]
fn a_decoder_open_by_itself_stays_so_as_another_comes() {
    let (_dir, mut scene) = super::right_click::decoded();
    assert_eq!(scene.decoding.opened(), ["wire"]);
    let mut tables = scene.decoding.running().to_tables();
    let clock = "[[decode]]\nid = \"clock\"\ndecoder = \"clock\"\nversion = 1\ninputs = { clock = \"SWCLK\" }\n";
    tables.extend(Recipe::parse(clock).unwrap().to_tables());
    let recipe = Recipe::from_tables(&tables).unwrap();
    let Scene { capture, ctx, .. } = &mut scene;
    capture.decode(ctx, recipe);
    scene.quiet();
    assert_eq!(scene.decoding.running().analyses.len(), 2);
    assert_eq!(scene.decoding.opened(), ["wire"]);
}

/// Each entry does what the sheet, the chevron and the foot do, and says the other way once it's done.
#[test]
fn a_decoders_menu_does_what_is_elsewhere_for_it() {
    let (_dir, mut scene) = super::right_click::decoded();
    let at = scene.name_at("SWD").rect.center();
    let menu = scene.right_clicked(at);
    assert_eq!(words(&menu), ON_SWD);
    scene.whole(vec![pressed(egui::Key::Escape)]);

    assert_eq!(scene.decoding.opened(), ["wire"]);
    scene.take("SWD", "Fold into one row");
    assert!(scene.decoding.opened().is_empty());
    scene.take("SWD", "Show its wires and rows");
    assert_eq!(scene.decoding.opened(), ["wire"]);
    scene.take("SWD", "List what it found");
    assert_eq!(scene.shelf.opened(), Some(&List::Decoder("wire".into())));
    scene.take("SWD", "Shut its list");
    assert_eq!(scene.shelf.opened(), None);
    scene.take("SWD", "Keep it at the top");
    assert_eq!(scene.rows.drawn(), (vec![0, 1], 2));
    scene.take("SWD", "Let it scroll with the rest");
    assert_eq!(scene.rows.drawn(), (vec![0, 1], 0));

    scene.take("SWD", "Settings…");
    assert!(scene.has_sheet("SWD"));
    scene.whole(vec![pressed(egui::Key::Escape)]);
    assert!(!scene.has_sheet("SWD") && scene.name_at("SWD").focused);
    scene.take("SWD", "Take it off");
    assert_eq!(scene.decoding.running().analyses, []);
}

/// On the plot the row has it where none of its items is, after what is there for A to B.
#[test]
fn a_decoders_row_has_its_menu_off_its_items() {
    let (_dir, mut scene) = super::right_click::decoded();
    let on = scene.on_track("SWD");
    let menu = scene.right_clicked(on);
    assert_eq!(words(&menu)[1], "Copy its value", "on an item");
    assert!(!words(&menu).contains(&"Settings…"));
    scene.whole(vec![pressed(egui::Key::Escape)]);
    // Before the first transfer.
    scene.state.window = Window::At(377_000_000..377_090_000);
    scene.quiet();
    let menu = scene.right_clicked(on);
    assert_eq!(words(&menu), ON_SWD);
    scene.whole(vec![pressed(egui::Key::Escape)]);
    scene.place_cursors([377_010_000, 377_080_000]);
    let menu = scene.right_clicked(on);
    assert_eq!(words(&menu)[..2], ["A to B, 70.000 µs", "Zoom to it"]);
    assert!(words(&menu).ends_with(&ON_SWD), "{menu:?}");
}

/// A menu's key at the name opens it on its first entry, and the name has the focus again after.
#[test]
fn a_menus_key_opens_a_decoders_menu_at_its_name() {
    let (_dir, mut scene) = super::right_click::decoded();
    // The name has the focus once its sheet is shut.
    scene.press_name("SWD");
    scene.whole(vec![pressed(egui::Key::Escape)]);
    assert!(scene.name_at("SWD").focused);
    let shift = egui::Modifiers::SHIFT;
    for key in [
        pressed(egui::Key::Menu),
        pressed_with(egui::Key::F10, shift),
    ] {
        scene.whole(vec![key]);
        for _ in 0..3 {
            scene.whole(vec![]);
        }
        let nodes = scene.seen().0;
        let focused = nodes.iter().find(|n| n.focused).map(|n| n.label.as_str());
        assert_eq!(focused, Some("Settings…"));
        scene.whole(vec![pressed(egui::Key::Escape)]);
        assert!(scene.name_at("SWD").focused);
    }
}

/// What a finger down at `at`, or lifted from there, is to egui.
fn finger(at: egui::Pos2, down: bool) -> Vec<egui::Event> {
    let touch = egui::Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase: match down {
            true => egui::TouchPhase::Start,
            false => egui::TouchPhase::End,
        },
        pos: at,
        force: None,
    };
    let press = egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: down,
        modifiers: egui::Modifiers::NONE,
    };
    match down {
        true => vec![touch, egui::Event::PointerMoved(at), press],
        false => vec![touch, press, egui::Event::PointerGone],
    }
}

/// A finger resting on the name opens the menu, which stays as it lifts with nothing pressed; a tap
/// opens the settings.
#[test]
fn a_finger_resting_on_a_decoders_name_opens_its_menu() {
    let (_dir, mut scene) = super::right_click::decoded();
    let at = scene.name_at("SWD").rect.center();
    let menu = |s: &mut Scene| s.labels().contains_key("Take it off") && !s.has_sheet("SWD");
    scene.whole(finger(at, true));
    let frames = (0..90).position(|_| menu(&mut scene));
    assert!(frames.is_some_and(|n| n > 3), "after {frames:?}");
    scene.whole(finger(at, false));
    for _ in 0..5 {
        assert!(menu(&mut scene), "it stays");
    }
    scene.whole(vec![pressed(egui::Key::Escape)]);
    scene.quiet();
    assert!(!menu(&mut scene) && !scene.has_sheet("SWD"));
    scene.whole(finger(at, true));
    scene.whole(finger(at, false));
    scene.quiet();
    assert!(scene.has_sheet("SWD"));
}
