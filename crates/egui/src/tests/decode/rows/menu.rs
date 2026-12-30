//! What a host's menu of a decoder's row takes: where the reader asks for it, what it has, and that
//! each of those does what the name's sheet and its chevron do.

use super::*;
use crate::tests::{form_open, in_the_column, right_click};
use crate::{DecoderRow, RowMenu, RowWay};
use egui::{Key, Modifiers};

fn asked(h: &mut Harness<'_, Arranged>) -> Option<RowMenu> {
    h.state_mut().decoded.take_row_menu()
}

fn row(h: &Harness<'_, Arranged>, id: &str) -> Option<DecoderRow> {
    h.state().decode.decoder_row(&h.state().decoded, id)
}

/// The words of the entries of the decoder `id`, and which are off.
fn entries(h: &Harness<'_, Arranged>, id: &str) -> Vec<(String, bool)> {
    let row = row(h, id).expect(id);
    (row.entries().concat().into_iter())
        .map(|e| (e.words.into_owned(), e.way.is_none()))
        .collect()
}

/// A right click asks for the menu of the decoder's row on its name, beside that and on the plot off
/// its items, once; one on an item asks for the item's alone, and one on a channel's row for that
/// row's.
#[test]
fn a_right_click_on_a_decoders_row_asks_for_its_menu() {
    let mut h = arranged(SWD_TABLE);
    let name = in_the_column(&h, "SWD").rect();
    let item = over(&h, first_write(&h).start as f64 + 10.0);
    let before = over(&h, 1.0);
    let id = || "swd".to_owned();
    let gutter = Pos2::new(name.right() + 60.0, name.center().y);
    for at in [name.center(), gutter, before] {
        right_click(&mut h, at);
        assert_eq!(asked(&mut h), Some(RowMenu { at, id: id() }));
        assert_eq!(asked(&mut h), None, "given once");
        assert_eq!(h.state_mut().decoded.take_menu(), None);
        assert_eq!(h.state().shown.as_ref().unwrap().menu_row, None);
        h.step();
        assert_eq!(asked(&mut h), None, "a frame later");
    }
    right_click(&mut h, item);
    assert_eq!(asked(&mut h), None);
    assert!(h.state_mut().decoded.take_menu().is_some());
    let clk2 = rows(&h)[1] + 5.0;
    right_click(&mut h, Pos2::new(before.x, clk2));
    assert_eq!(asked(&mut h), None);
    assert_eq!(h.state().shown.as_ref().unwrap().menu_row, Some(vec![2]));
    assert!(!form_open(&h));
}

/// Either key of a menu asks for it at a name with the focus, under the name; Enter there still opens
/// the settings.
#[test]
fn a_menus_key_at_a_decoders_name_asks_for_its_rows_menu() {
    let mut h = arranged(SWD_TABLE);
    let press = |h: &mut Harness<'_, Arranged>, key, modifiers| {
        h.event(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        h.step();
        asked(h)
    };
    assert_eq!(press(&mut h, Key::Menu, Modifiers::NONE), None, "no focus");
    in_the_column(&h, "SWD").focus();
    h.run_steps(2);
    let at = in_the_column(&h, "SWD").rect().left_bottom();
    for (key, with) in [(Key::Menu, Modifiers::NONE), (Key::F10, Modifiers::SHIFT)] {
        let id = "swd".to_owned();
        assert_eq!(
            press(&mut h, key, with),
            Some(RowMenu { at, id }),
            "{key:?}"
        );
        assert!(!form_open(&h));
    }
    h.key_press(Key::Enter);
    h.run_steps(SHEET_STEPS);
    assert!(form_open(&h));
}

/// Its entries, in one order: its rows say what a press does next, its list where the host has one. The
/// ways the host makes do what the chevron, the name and the sheet do.
#[test]
fn a_decoders_entries_do_what_its_name_and_its_chevron_do() {
    let mut h = arranged(SESSIONS_CLOCK);
    let words = |h: &Harness<'_, Arranged>, id| -> Vec<String> {
        entries(h, id).into_iter().map(|(words, _)| words).collect()
    };
    let shut = [
        "Settings…",
        "Show its wires and rows",
        "Move up",
        "Move down",
        "Keep it at the top",
        "Hide it",
        "Take it off",
    ];
    assert_eq!(words(&h, "swd"), shut);
    // One stacked on it moves with it.
    let place = |id| row(&h, id).unwrap().place;
    assert_eq!(place("sessions"), place("swd"));
    let mut listed = row(&h, "swd").unwrap();
    listed.listed = Some(false);
    assert_eq!(listed.entries()[0][2].words, "List what it found");
    assert_eq!(listed.entries()[0][2].way, Some(RowWay::List(true)));

    let folded = names(&h);
    h.get_by_label("SWD's rows").click();
    h.run_steps(2);
    let unfolded = names(&h);
    assert_ne!(folded, unfolded);
    assert_eq!(words(&h, "swd")[1], "Fold into one row");
    h.state_mut().decoded.unfold("swd", false);
    h.run_steps(2);
    assert_eq!(names(&h), folded);
    h.state_mut().decoded.unfold("swd", true);
    h.run_steps(2);
    assert_eq!(names(&h), unfolded);

    let name = row(&h, "sessions").unwrap().name;
    h.state_mut().decoded.set_up("sessions");
    h.run_steps(SHEET_STEPS);
    assert!(crate::tests::sheet_titled(&h, &name).is_some());
    crate::tests::shut_sheet(&mut h);
    assert!(in_the_column(&h, &name).accesskit_node().is_focused());

    let v = h.state_mut();
    v.decode.take_off(&mut v.decoded, "swd");
    still(&mut h);
    let left: Vec<String> = (decoded(&h).1.analyses.into_iter()).map(|a| a.id).collect();
    assert!(
        !left.iter().any(|id| id == "swd" || id == "sessions"),
        "{left:?}"
    );
    assert!(row(&h, "swd").is_none());
}

/// While the rows are shaped every decoder has to be open, and its wires move by themselves.
#[test]
fn shaped_a_decoders_rows_neither_fold_nor_move() {
    let mut h = arranged(SWD_TABLE);
    let mut shape = crate::ShapeState::default();
    shape.set_groups(vec![("a".into(), vec![0, 1, 2]), ("b".into(), vec![3])]);
    h.state_mut().shape = Some(shape);
    h.run_steps(3);
    assert_eq!(
        entries(&h, "swd"),
        [
            ("Settings…".to_owned(), false),
            ("Hide it".to_owned(), false),
            ("Take it off".to_owned(), false)
        ]
    );
}
