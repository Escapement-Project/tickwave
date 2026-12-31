//! A dropdown's list (`pick`), which opens on the choice it says.

use egui::{Id, Key, Rect, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;

use super::palette;
use crate::pick::{Choice, Pick, pick};

/// How many choices there are, more than the list shows at once.
const MANY: usize = 40;

type H = Harness<'static, (Option<usize>, Option<usize>)>;

/// A dropdown of `MANY` choices under a heading: which is current, and the one taken last.
fn host(current: Option<usize>) -> H {
    of(MANY, current)
}

/// `host`, of `many`.
fn of(many: usize, current: Option<usize>) -> H {
    list(
        (0..many)
            .map(|k| [(); 2].map(|()| format!("Wire {k}")))
            .collect(),
        current,
    )
}

/// `host`, of `names`, each as shown and whole.
fn list(names: Vec<[String; 2]>, current: Option<usize>) -> H {
    let builder = Harness::builder().with_size(vec2(400.0, 500.0));
    builder.build_ui_state(
        move |ui, (current, taken): &mut (Option<usize>, Option<usize>)| {
            let choices = names.iter().enumerate().map(|(k, [name, whole])| {
                let choice = Choice::new(name).whole(whole);
                if k == 0 {
                    choice.heading("Wires")
                } else {
                    choice
                }
            });
            let choices: Vec<Choice<'_>> = choices.collect();
            let p =
                Pick::new(Id::unique("of"), "Of what", "Find a wire", &choices).current(*current);
            *taken = pick(ui, &palette(), &p).1.or(*taken);
        },
        (current, None),
    )
}

fn press(h: &mut H, key: Key) {
    h.key_press(key);
    h.run_steps(3);
}

fn opened(h: &mut H) {
    h.get_by_role_and_label(Role::Button, "Of what").click();
    h.run_steps(3);
}

/// Whether what `label` names lies in the part of the list that shows, under the field.
fn in_sight(h: &H, label: &str) -> bool {
    let field: Rect = h.get_by_role(Role::TextInput).rect();
    let at = h.get_by_label(label).rect();
    at.top() >= field.bottom() && at.bottom() <= field.bottom() + 290.0
}

/// The list opens with the current choice lit and in sight, however far down it is; the arrows go on
/// from it, and Enter takes the one lit.
#[test]
fn a_list_opens_on_the_current_choice() {
    let mut h = host(Some(30));
    opened(&mut h);
    assert!(in_sight(&h, "Wire 30") && !in_sight(&h, "Wire 0"));
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::Enter);
    assert_eq!(h.state().1, Some(31));

    // An arrow brings what it lights into sight, round from the last to the first.
    h.state_mut().0 = Some(MANY - 1);
    opened(&mut h);
    assert!(in_sight(&h, "Wire 39"));
    press(&mut h, Key::ArrowDown);
    assert!(in_sight(&h, "Wire 0") && in_sight(&h, "Wires"));
    press(&mut h, Key::Escape);

    // With none current it opens at its top, wherever it was scrolled to.
    opened(&mut h);
    assert!(in_sight(&h, "Wire 39"));
    press(&mut h, Key::Escape);
    h.state_mut().0 = None;
    opened(&mut h);
    assert!(in_sight(&h, "Wires"));
    press(&mut h, Key::Enter);
    assert_eq!(h.state().1, Some(0));
}

/// While something is typed the first match is lit, though the current choice matches too; once
/// nothing is, that one again.
#[test]
fn typing_lights_the_first_match() {
    let mut h = host(Some(30));
    opened(&mut h);
    for typed in ["3", "\u{8}"] {
        match typed {
            "\u{8}" => h.key_press(Key::Backspace),
            _ => h.event(egui::Event::Text(typed.into())),
        }
        h.run_steps(3);
        let lit = if typed == "3" { "Wire 3" } else { "Wire 30" };
        assert!(in_sight(&h, lit), "{lit}");
    }
    h.event(egui::Event::Text("3".into()));
    h.run_steps(3);
    press(&mut h, Key::Enter);
    assert_eq!(h.state().1, Some(3));
    opened(&mut h);
    press(&mut h, Key::Enter);
    assert_eq!(h.state().1, Some(30));
}

/// A list of a few has no field to type in, and the arrows, Enter and Escape do as in one that has.
#[test]
fn a_list_of_a_few_has_no_field() {
    for (many, has) in [(5, false), (6, true)] {
        let mut h = of(many, Some(1));
        opened(&mut h);
        assert_eq!(h.query_by_role(Role::TextInput).is_some(), has, "{many}");
        press(&mut h, Key::ArrowDown);
        press(&mut h, Key::ArrowDown);
        press(&mut h, Key::ArrowUp);
        press(&mut h, Key::Enter);
        assert_eq!(h.state().1, Some(2), "{many}");
        assert!(h.query_by_label("Wire 2").is_none(), "it shuts");
        opened(&mut h);
        press(&mut h, Key::ArrowDown);
        press(&mut h, Key::Escape);
        assert!(h.query_by_label("Wire 2").is_none());
        assert_eq!(h.state().1, Some(2));
        opened(&mut h);
        h.get_by_label("Wire 4").click();
        h.run_steps(3);
        assert_eq!(h.state().1, Some(4));
    }
}

/// By the keyboard alone: Enter opens the list as Space does and takes nothing yet, and the key that
/// shuts it, on a choice or on none, leaves the focus on the button, where it was. A press on a choice
/// leaves it off.
#[test]
fn the_focus_goes_into_a_list_and_back_to_its_button() {
    for many in [5, 6] {
        let mut h = of(many, Some(1));
        let on = |h: &H| {
            h.get_by_role_and_label(Role::Button, "Of what")
                .is_focused()
        };
        press(&mut h, Key::Tab);
        assert!(on(&h));
        for (opens, shuts) in [
            (Key::Enter, Key::Enter),
            (Key::Space, Key::Enter),
            (Key::Enter, Key::Escape),
        ] {
            h.state_mut().1 = None;
            press(&mut h, opens);
            assert!(
                h.query_by_label("Wire 2").is_some(),
                "{many}: {opens:?} opens it"
            );
            assert!(h.state().1.is_none() && !on(&h), "{many}: {opens:?}");
            press(&mut h, Key::ArrowDown);
            press(&mut h, shuts);
            assert!(h.query_by_label("Wire 2").is_none());
            assert_eq!(h.state().1, (shuts == Key::Enter).then_some(2));
            assert!(on(&h), "{many}: {shuts:?} goes back");
        }
        press(&mut h, Key::Enter);
        h.get_by_label("Wire 4").click();
        h.run_steps(3);
        assert!(h.state().1 == Some(4) && !on(&h));
    }
}

/// A name shown short is found by its whole one too, which a screen reader has.
#[test]
fn a_short_name_is_found_by_its_whole_one_too() {
    let names = [
        "i2c.scl", "i2c.sda", "spi.scl", "spi.mosi", "spi.miso", "rst",
    ];
    let names = names.map(|name| [name.to_owned(), format!("bench.board.{name}")]);
    for typed in ["i2c.sc", "board.i2c.sc"] {
        let mut h = list(names.to_vec(), None);
        opened(&mut h);
        h.get_by_role(Role::TextInput).type_text(typed);
        h.run_steps(3);
        assert!(h.query_by_label("bench.board.i2c.scl").is_some(), "{typed}");
        assert!(h.query_by_label("bench.board.spi.scl").is_none(), "{typed}");
        press(&mut h, Key::Enter);
        assert_eq!(h.state().1, Some(0), "{typed}");
    }
}
