//! Errors that the reader expects: marked on their group in the list of errors, on the card or by
//! the host, they are none anywhere, until that's taken back.

use super::shelf::{H, bus, cells, drawn, foot, heading, said, selected, show, until};
use super::*;
use crate::Expected;
use egui::Key;
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, by};
use escapement_tickwave_decode::Id;
use escapement_tickwave_decoders::i2c;
use escapement_tickwave_present::decoding::{Hit, SearchFor};

/// A UART's text of 8 data bits and no parity bit, read as if it had one.
const MISREAD: &str = r#"
[[decode]]
id = "tx"
decoder = "uart"
version = 1
inputs = { line = "TX" }
settings = { data = 8, parity = "even" }
"#;
const FRAMING: &str = "Framing error";
const PARITY: &str = "Parity wrong";

/// `MISREAD`, whole: 30 framing errors, among them 3 of parity. Its list of errors is open.
fn misread() -> (H, tempfile::TempDir) {
    let (h, dir) = misread_times(1);
    assert_eq!(said(&h)[1], "33 errors");
    (h, dir)
}

/// `misread`, of a text sent `times` over.
fn misread_times(times: usize) -> (H, tempfile::TempDir) {
    let sent = "The quick brown fox jumps over the lazy dog, twice".repeat(times);
    let end = 5_000_000 * i64::try_from(times).unwrap();
    let (mut h, dir) = uart_decoding(&sent, end, MISREAD);
    stepped(&mut h, "decoded", finished);
    h.state_mut().shelf.open(Some(List::Errors));
    until(&mut h, "searched", |h| !looking(h));
    h.run_steps(3);
    (h, dir)
}

/// Whether errors are being looked for.
fn looking(h: &H) -> bool {
    let g = h.state().decode.lock();
    let Phase::Running(r) = &g.phase else {
        return true;
    };
    !(r.search(SearchFor::Errors)).is_some_and(|s| s.over())
}

/// The errors, those expected too, in their order.
fn errors(h: &H) -> Vec<(Id, String)> {
    let g = h.state().decode.lock();
    let Phase::Running(r) = &g.phase else {
        return vec![];
    };
    (r.search(SearchFor::Errors).unwrap().rows(None))
        .filter_map(|hit| match hit {
            Hit::Item(_, m) => Some((m.id, m.says.clone())),
            Hit::Note(_) => None,
        })
        .collect()
}

fn words(says: &str) -> Expected {
    Expected::Words(says.to_owned())
}

/// The groups of the errors from the left: what each says with its count, and whether it is
/// expected.
fn groups(h: &H) -> Vec<(String, bool)> {
    let marks = h.query_all(by().role(Role::Button).label_contains("Expect these: "));
    let mut marks: Vec<_> = marks
        .map(|n| {
            let on = n.accesskit_node().toggled() == Some(Toggled::True);
            (n.rect(), on)
        })
        .collect();
    marks.sort_by(|a, b| a.0.left().total_cmp(&b.0.left()));
    let texts = super::super::flat(&h.output().shapes);
    (marks.iter())
        .map(|(at, on)| {
            let before = texts.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if (t.pos.y - at.top()).abs() < at.height() => {
                    Some((t.pos.x, t.galley.text().to_owned()))
                }
                _ => None,
            });
            let last = (before.filter(|(x, _)| *x < at.left())).max_by(|a, b| a.0.total_cmp(&b.0));
            (last.unwrap().1, *on)
        })
        .collect()
}

/// Presses the mark of the errors that say `says`.
fn press(h: &mut H, says: &str) {
    let mark = format!("Expect these: {says}");
    let at = h.get_by_label(&mark).rect().center();
    super::super::click(h, at);
}

/// How much is drawn in the fault colours in `at`.
fn wrong_in(h: &H, at: egui::Rect) -> usize {
    let p = palette();
    let meshes = h.ctx.tessellate(h.output().shapes.clone(), 1.0);
    (meshes.into_iter())
        .filter_map(|c| match c.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some((c.clip_rect.intersect(at), mesh.vertices)),
            egui::epaint::Primitive::Callback(_) => None,
        })
        .flat_map(|(within, vertices)| vertices.into_iter().map(move |v| (within, v)))
        .filter(|(within, v)| within.contains(v.pos))
        .filter(|(_, v)| [p.fault_ink, p.fault_fill].contains(&v.color))
        .count()
}

/// The shelf's upper edge.
fn edge(h: &H) -> egui::Rect {
    h.get(by().role(Role::Splitter).label_contains("shelf"))
        .rect()
}

/// `wrong_in` over the shelf, and in it with the foot.
fn faults(h: &H) -> [usize; 2] {
    let [over, under] = h
        .ctx
        .content_rect()
        .split_top_bottom_at_y(edge(h).center().y)
        .into();
    [wrong_in(h, over), wrong_in(h, under)]
}

/// Marked as expected on their group, errors are none: neither the list nor the foot has them, and
/// nothing over the rows, on them or in the shelf is in the colours of a fault once none is left.
/// The group goes behind the others, and pressed again it comes back with its errors. The shelf
/// and the foot stay as they are for all of it.
#[test]
fn errors_marked_as_expected_on_their_group_are_none_until_that_is_taken_back() {
    let (mut h, _dir) = misread();
    let has = |of: &[(&str, bool)]| -> Vec<(String, bool)> {
        of.iter().map(|(w, on)| ((*w).to_owned(), *on)).collect()
    };
    let stands = |h: &H| {
        let foot: Vec<_> = foot(h).into_iter().map(|(_, _, at)| at).collect();
        (edge(h), foot)
    };
    let stood = stands(&h);
    let (framing, parity) = ("Framing error30", "Parity wrong3");
    assert_eq!(groups(&h), has(&[(framing, false), (parity, false)]));
    assert!(faults(&h).iter().all(|&n| n > 0), "{:?}", faults(&h));

    press(&mut h, FRAMING);
    h.run_steps(3);
    assert_eq!(said(&h)[1], "3 errors, 30 more that you expect");
    assert_eq!(groups(&h), has(&[(parity, false), (framing, true)]));
    let of_parity = |h: &H| rows(h).iter().filter(|(_, r)| r.contains(PARITY)).count();
    assert_eq!((rows(&h).len(), of_parity(&h)), (3, 3));
    assert_eq!(stands(&h), stood);
    let some = faults(&h);
    assert!(some.iter().all(|&n| n > 0), "{some:?}");

    press(&mut h, PARITY);
    h.run_steps(3);
    assert_eq!(said(&h)[1], "0 errors, 33 more that you expect");
    assert!(drawn(&h).contains(&"None but the 33 you expect.".to_owned()));
    assert_eq!(rows(&h), []);
    assert_eq!(faults(&h), [0, 0]);
    assert_eq!(stands(&h), stood);

    for says in [PARITY, FRAMING] {
        press(&mut h, says);
        assert_eq!(stands(&h), stood, "as they are looked for again");
        // Until then how far that is covers the last mark.
        until(&mut h, "looked for again", |h| !looking(h));
        h.run_steps(3);
    }
    until(&mut h, "all back", |h| said(h)[1] == "33 errors");
    h.run_steps(3);
    assert_eq!(groups(&h), has(&[(framing, false), (parity, false)]));
    assert!(rows(&h).len() > 3);
    assert!(faults(&h).iter().all(|&n| n > 0), "{:?}", faults(&h));
    assert_eq!(stands(&h), stood);
}

/// Taken back on their group, errors come into the list in the room that it has: the shelf doesn't
/// rise under the pointer that pressed the mark, and the foot's places stay.
#[test]
fn errors_that_are_taken_back_leave_the_shelf_as_tall() {
    let (mut h, _dir) = misread();
    h.state_mut().shelf.open(None);
    let both = vec![words(FRAMING), words(PARITY)];
    h.state_mut().decoded.expect(both);
    h.run_steps(3);
    h.state_mut().shelf.open(Some(List::Errors));
    until(&mut h, "none left", |h| {
        said(h)[1] == "0 errors, 33 more that you expect"
    });
    h.run_steps(3);
    let stands = |h: &H| (edge(h), foot(h)[2].2);
    let stood = stands(&h);
    press(&mut h, FRAMING);
    assert_eq!(stands(&h), stood);
    until(&mut h, "back", |h| rows(h).len() > 1);
    h.run_steps(3);
    assert_eq!(said(&h)[1], "30 errors, 3 more that you expect");
    assert_eq!(stands(&h), stood);
}

/// The list goes back to all of them as the group it shows alone is expected, and a mark that the
/// keyboard presses keeps the focus where it goes.
#[test]
fn a_group_that_the_list_shows_alone_can_be_expected() {
    let (mut h, _dir) = misread();
    let group = || by().role(Role::Button).label("Parity wrong3");
    h.get(group()).click();
    h.run_steps(3);
    assert_eq!(rows(&h).len(), 3);
    let mark = "Expect these: Parity wrong";
    h.get_by_label(mark).focus();
    h.run_steps(2);
    let was = h.get_by_label("Expect these: Framing error").rect();
    h.key_press(Key::Space);
    h.run_steps(3);
    assert_eq!(said(&h)[1], "30 errors, 3 more that you expect");
    assert!(rows(&h).iter().all(|(_, r)| r.contains(FRAMING)));
    assert!(!rows(&h).is_empty());
    assert!(h.get_by_label(mark).is_focused());
    assert!(h.query(group()).is_none(), "nothing to narrow it to");
    assert_eq!(h.get_by_label("Expect these: Framing error").rect(), was);
    h.key_press(Key::Space);
    until(&mut h, "back", |h| said(h)[1] == "33 errors");
    h.run_steps(3);
    assert!(h.get_by_label(mark).is_focused());
}

/// Where there is no room for all the groups they scroll, and the one chosen is brought in: as it is
/// chosen, and as it goes to another place among them. Scrolled past, it stays there.
#[test]
fn the_group_chosen_is_in_sight_among_more_than_fit() {
    let (mut h, _dir) = misread();
    let wide = 220.0;
    h.set_size(egui::vec2(wide, 600.0));
    h.run_steps(20);
    let parity = |h: &H| h.get_by_label("Parity wrong3").rect();
    assert!(parity(&h).right() > wide, "{:?}", parity(&h));
    h.get_by_label("Parity wrong3").click_accesskit();
    h.run_steps(20);
    let there = parity(&h);
    let all = h.get_by_label("all33").rect();
    assert!(
        there.left() > all.right() && there.right() < wide,
        "{there:?} {all:?}"
    );
    super::super::wheel(
        &mut h,
        there.center(),
        egui::vec2(300.0, 0.0),
        egui::Modifiers::NONE,
    );
    h.run_steps(20);
    assert!(parity(&h).right() > wide);
}

/// Once errors that were expected count again, all are looked for from the start. Meanwhile the
/// groups stand where they come to, and the focus stays on the mark that was pressed, which takes
/// it back at once.
#[test]
fn groups_stand_while_errors_are_looked_for_again() {
    let (mut h, _dir) = misread_times(300);
    // Room for both beside how far the search is.
    h.set_size(egui::vec2(1400.0, 700.0));
    h.run_steps(3);
    let stood = groups(&h);
    assert_eq!(stood.len(), 2, "{stood:?}");
    let mark = "Expect these: Framing error";
    h.get_by_label(mark).focus();
    h.run_steps(2);
    let mut seen = 0;
    for _ in 0..2 {
        h.key_press(Key::Space);
        h.run_steps(2);
        let marked = groups(&h);
        assert_eq!(
            marked,
            [(stood[1].0.clone(), false), (stood[0].0.clone(), true)]
        );
        h.key_press(Key::Space);
        h.run_steps(2);
        loop {
            assert_eq!(groups(&h), stood);
            assert!(h.get_by_label(mark).is_focused());
            if !looking(&h) {
                break;
            }
            seen += 1;
            h.step();
        }
    }
    assert!(seen > 0, "looked for in more than a frame");
}

/// N and P go from one error that counts to the next, past any number that are expected, and from
/// one that has just been marked to those on either side of it.
#[test]
fn n_and_p_pass_by_what_is_expected() {
    let (mut h, _dir) = misread();
    let all = errors(&h);
    let parity: Vec<Id> = (all.iter().filter(|(_, says)| says == PARITY))
        .map(|(id, _)| *id)
        .collect();
    press(&mut h, FRAMING);
    h.get_by_label_contains("Plot.").focus();
    h.run_steps(3);
    let to = |h: &mut H, key, id: Id| {
        h.key_press(key);
        until(h, "gone to", |h| selected(h) == Some(id));
        h.run_steps(3);
        assert_eq!(selected(h), Some(id));
    };
    to(&mut h, Key::N, parity[0]);
    assert_eq!(heading(&h), PARITY);
    h.get_by_label("1 of 3");
    to(&mut h, Key::N, parity[1]);
    to(&mut h, Key::P, parity[0]);

    press(&mut h, FRAMING);
    until(&mut h, "all back", |h| said(h)[1] == "33 errors");
    let between = |(id, says): &&(Id, String)| {
        says == FRAMING && parity[0].anchor < id.anchor && id.anchor < parity[1].anchor
    };
    let (one, _) = all.iter().find(between).unwrap();
    for (key, id) in [(Key::N, parity[1]), (Key::P, parity[0])] {
        show(&mut h, 0, *one);
        press(&mut h, FRAMING);
        h.run_steps(3);
        assert_eq!(selected(&h), Some(*one), "it stays selected");
        for arrow in ["Previous item", "Next item"] {
            let arrow = h.get_by_label(arrow);
            assert!(!arrow.accesskit_node().is_disabled());
        }
        h.get_by_label_contains("Plot.").focus();
        h.run_steps(3);
        to(&mut h, key, id);
        press(&mut h, FRAMING);
        until(&mut h, "all back", |h| said(h)[1] == "33 errors");
    }
}

/// The card of an error that is expected says so beside its heading and to a reader who doesn't
/// see it, with nothing in the colours of a fault. A press there has it be one again, and leaves
/// the focus on the heading.
#[test]
fn the_card_of_an_error_says_that_it_is_expected_and_takes_that_back() {
    let mut h = bus();
    h.state_mut().shelf.open(Some(List::Errors));
    until(&mut h, "searched", |h| said(h)[1] == "2 errors");
    let refused = Id::new(i2c::NO_ANSWER, 537_500);
    let transfer = Id::new(i2c::TRANSFER, 535_000);
    let says = "No answer from 0x2C";
    // The card, right of the list whose one row left is wrong still.
    let wrong = |h: &H| {
        let from = egui::pos2(h.get_by_role(Role::Heading).rect().left(), edge(h).bottom());
        let to = egui::pos2(h.ctx.content_rect().right(), foot(h)[1].2.top());
        wrong_in(h, egui::Rect::from_two_pos(from, to))
    };
    let told = |h: &H| (h.get_by_role(Role::Status).accesskit_node()).label();
    for id in [refused, transfer] {
        show(&mut h, 0, id);
        assert!(h.query_by_label("expected").is_none());
        assert!(wrong(&h) > 0, "{id:?}");
        let (named, held) = (heading(&h), cells(&h));
        let stood = edge(&h);
        h.state_mut().decoded.expect(vec![words(says)]);
        h.run_steps(3);
        // The other error is none of it.
        assert_eq!(said(&h)[1], "1 error, 1 more that you expect");
        assert_eq!((heading(&h), edge(&h)), (named.clone(), stood));
        assert_eq!(told(&h), Some(format!("{named}, expected")));
        let places = |cells: Vec<(String, egui::Rect)>| -> Vec<_> {
            cells.into_iter().map(|(_, at)| at).collect()
        };
        assert_eq!(places(cells(&h)), places(held));
        assert_eq!(wrong(&h), 0);

        let pill = h.get_by_label("expected");
        assert_eq!(pill.accesskit_node().toggled(), Some(Toggled::True));
        pill.focus();
        h.run_steps(2);
        h.key_press(Key::Enter);
        until(&mut h, "taken back", |h| said(h)[1] == "2 errors");
        h.run_steps(3);
        assert!(h.state().decoded.expected().is_empty());
        assert!(h.query_by_label("expected").is_none());
        assert!(h.get_by_role(Role::Heading).is_focused());
        assert_eq!(told(&h), Some(named));
        assert!(wrong(&h) > 0);
    }
}

/// The foot's cross is in the colour of a fault while an error is left that nobody expects.
#[test]
fn the_foots_cross_is_plain_where_every_error_is_expected() {
    let (mut h, _dir) = misread();
    h.state_mut().shelf.open(None);
    let cross = |h: &mut H, expected: &[&str]| {
        let expected = expected.iter().map(|says| words(says)).collect();
        h.state_mut().decoded.expect(expected);
        h.run_steps(3);
        until(h, "looked for", |h| {
            said(h)[1].contains("33") || said(h)[1].starts_with('3')
        });
        wrong_in(h, foot(h)[1].2)
    };
    assert!(cross(&mut h, &[]) > 0);
    assert!(cross(&mut h, &[FRAMING]) > 0);
    assert_eq!(cross(&mut h, &[FRAMING, PARITY]), 0);
    assert_eq!(said(&h)[1], "0 errors, 33 more that you expect");
}

/// The menu of an item has the error it is or that happened to it, by what the reader would expect
/// with it, the same from its row, its box and its card; one that nothing went wrong with has
/// none.
#[test]
fn the_menu_of_an_error_names_what_would_be_expected_with_it() {
    let mut h = bus();
    list(&mut h, "bus");
    kinds(&mut h, "all kinds");
    let transfer = Id::new(i2c::TRANSFER, 535_000);
    show(&mut h, 0, transfer);
    let asked = |h: &mut H, at: egui::Pos2| {
        super::super::right_click(h, at);
        let menu = h.state_mut().decoded.take_menu();
        menu.expect("a menu").error
    };
    let no_answer = Some(words("No answer from 0x2C"));
    let on_card = h.get_by_role(Role::Heading).rect().center();
    assert_eq!(asked(&mut h, on_card), no_answer);
    let row = |h: &H, says: &str| {
        let rows = rows(h);
        let row = rows.iter().find(|(_, r)| r.contains(says));
        row.unwrap_or_else(|| panic!("{says} in {rows:?}"))
            .0
            .center()
    };
    for says in ["No answer from 0x2C", "Byte refused"] {
        let at = row(&h, says);
        let error = asked(&mut h, at);
        assert_eq!(error, Some(words(says)));
        h.run_steps(3);
    }
    let read = row(&h, "Read ");
    assert_eq!(asked(&mut h, read), None);
}

/// What is expected stays so as its decoder is changed, and as it goes and comes back, for all of
/// a kind too, and errors that say something else are none of it.
#[test]
fn what_is_expected_outlasts_the_decoder_it_is_of() {
    let (mut h, _dir) = misread();
    let framing = Expected::Kind {
        analysis: "tx".to_owned(),
        kind: "framing".to_owned(),
    };
    for expects in [words(FRAMING), framing] {
        h.state_mut().decoded.expect(vec![expects.clone()]);
        let marked = "3 errors, 30 more that you expect";
        until(&mut h, "expected", |h| said(h)[1] == marked);
        super::super::set_in_form(&mut h, "UART", ("Baud rate", "115201"));
        until(&mut h, "with another rate", |h| said(h)[1] == marked);
        super::super::remove_decoder(&mut h, "UART");
        // While the recipe is bound anew the foot has none either, and the menu nothing to put back.
        until(&mut h, "none", |h| {
            said(h).len() < 3 && h.state().decode.settings().is_some()
        });
        assert_eq!(h.state().decoded.expected(), std::slice::from_ref(&expects));
        super::super::from_host(&mut h, "Use the recording's settings");
        h.state_mut().shelf.open(Some(List::Errors));
        until(&mut h, "back", |h| {
            said(h).get(1).is_some_and(|s| s == marked)
        });
        assert_eq!(h.state().decoded.expected(), [expects]);
    }
}

/// The card kept beside the next one has the errors expected, and taken back, as they are by now.
#[test]
fn a_card_kept_beside_says_what_is_expected_by_now() {
    let (mut h, _dir) = misread();
    let all = errors(&h);
    show(&mut h, 0, all[0].0);
    h.get_by_label("Keep it beside the next one").click();
    h.run_steps(3);
    let parity = all.iter().find(|(_, says)| says == PARITY).unwrap().0;
    show(&mut h, 0, parity);
    let kept = |h: &H| (h.get_by_label("Kept beside").query_by_label("expected")).map(|n| n.rect());
    assert_eq!(kept(&h), None);
    press(&mut h, FRAMING);
    h.run_steps(3);
    let pill = kept(&h).expect("the kept one says so");
    let is = h.get_by_label("Selected");
    assert!(is.query_by_label("expected").is_none());
    super::super::click(&mut h, pill.center());
    until(&mut h, "taken back", |h| said(h)[1] == "33 errors");
    h.run_steps(3);
    assert_eq!(kept(&h), None);
    assert!(h.state().decoded.expected().is_empty());
}

/// A find has the errors that are expected among what it found, as any other item.
#[test]
fn a_find_shows_an_expected_error_as_any_other_item() {
    let (mut h, _dir) = misread();
    h.state_mut().shelf.open(Some(List::Find));
    h.run_steps(3);
    let field = || by().label("Find").role(Role::TextInput);
    h.get(field()).focus();
    h.run_steps(2);
    h.get(field()).type_text(FRAMING);
    // Each with what its small trace says, which comes later.
    until(&mut h, "found", |h| {
        let rows = rows(h);
        rows.len() > 3 && rows.iter().all(|(_, says)| says.ends_with("low"))
    });
    h.run_steps(3);
    let mut rows_of = rows(&h);
    let foot = foot(&h)[0].2.top();
    rows_of.retain(|(at, _)| at.bottom() < foot);
    assert!((rows_of.iter()).all(|(at, _)| wrong_in(&h, *at) > 0));
    h.state_mut().decoded.expect(vec![words(FRAMING)]);
    h.run_steps(3);
    assert_eq!(rows(&h)[..rows_of.len()], rows_of);
    assert!((rows_of.iter()).all(|(at, _)| wrong_in(&h, *at) == 0));
    assert!(
        h.query_by_label_contains("Expect these: ").is_none(),
        "a find's groups have no mark"
    );
}
