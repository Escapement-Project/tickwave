//! What stands beside the recording's name while something isn't saved, and once it is.

use egui::accesskit::{Live, Role};
use egui::{Key, Modifiers};

use super::adding::showing;
use super::asked::{listening, seen};
use super::carrying::{edit, note};
use super::entries::{CTRL, LEAST, WIDE, after, capture_of, drawn, dropped, find, focused, tapped};
use super::*;
use crate::testing::Node;

pub(super) const WAYS: &str = "More ways to save, and to discard";

/// The app on a copy of identify-swd in `dir`, a note put on it that isn't saved.
fn changed(ctx: &Context, dir: &tempfile::TempDir) -> App {
    let mut app = showing(ctx, &dir.path().join("identify-swd.tickwave"));
    edit(&mut app, ctx, note(0, "a-note", (100, 200), &[]));
    app
}

fn copy() -> tempfile::TempDir {
    copies(&[("identify-swd.tickwave", "identify-swd.tickwave")])
}

fn is_name(n: &Node) -> bool {
    n.label == "identify-swd" && n.role == Role::Button && n.rect.top() > 40.0
}

/// Save and its arrow stand in room beside the recording's name that is kept for them: as they come and
/// go nothing else in the window moves, whatever its size, nor does anything as the sheet drops down.
#[test]
fn nothing_moves_as_save_comes_and_goes() {
    let (dir, ctx) = (copy(), desktop_context());
    let mut app = changed(&ctx, &dir);
    // A program has read it, which the eye beside the name says.
    let (_listens, places) = listening(&ctx, &mut app);
    seen(&mut app, &ctx, &places);
    let sizes = (0..=20).map(|k| egui::vec2(480.0 + 40.0 * k as f32, 500.0));
    let sizes: Vec<_> = sizes.chain([LEAST]).collect();
    // What shows at each size, but for Save, and where; and Save with its arrow.
    let shown = |app: &mut App| -> Vec<(Vec<_>, Vec<egui::Rect>)> {
        let each = |&size: &egui::Vec2| {
            let mut nodes = after(app, &ctx, size, vec![]);
            nodes.retain(|n| n.role != Role::TextRun && n.value != "Saved");
            let is = |n: &Node| n.label == "Save" || n.label == WAYS;
            let (saves, rest): (Vec<Node>, Vec<Node>) = nodes.into_iter().partition(is);
            // The dot takes no room of what comes after the name.
            let end = |n: &Node| match is_name(n) {
                true => n.rect.with_max_x(0.0),
                false => n.rect,
            };
            let mut rest: Vec<_> = (rest.iter())
                .map(|n| (n.label.replace(", not saved", "") + &n.value, end(n)))
                .filter(|(words, _)| !words.is_empty())
                .collect();
            rest.sort_by(|a, b| (&a.0, a.1.top()).partial_cmp(&(&b.0, b.1.top())).unwrap());
            (rest, saves.iter().map(|n| n.rect).collect())
        };
        sizes.iter().map(each).collect()
    };
    let unsaved = shown(&mut app);
    after(&mut app, &ctx, WIDE, vec![tapped(Key::S, CTRL)]);
    run_until(&mut app, &ctx, SIZE, "the save", |app| {
        !capture_of(app).unsaved()
    });
    let saved = shown(&mut app);
    for ((unsaved, saved), size) in unsaved.iter().zip(&saved).zip(&sizes) {
        assert_eq!(unsaved.0, saved.0, "{size}");
        assert_eq!((unsaved.1.len(), saved.1.len()), (2, 0), "{size}");
        let [save, ways] = unsaved.1[..] else {
            panic!("{size}: {:?}", unsaved.1);
        };
        assert!(save.right() <= ways.left() && save.y_range() == ways.y_range());
        let eye = unsaved
            .0
            .iter()
            .find(|(words, _)| words.starts_with("A program"));
        assert!(eye.unwrap().1.right() <= save.left(), "{size}: in its room");
    }

    let shut = after(&mut app, &ctx, LEAST, vec![]);
    let open = dropped(&mut app, &ctx, LEAST);
    find(&open, "All details");
    for control in [
        "identify-swd",
        "The whole capture",
        "Forward again",
        "+ Row",
    ] {
        assert_eq!(find(&open, control).rect, find(&shut, control).rect);
    }
}

/// The name says that something isn't saved. With the focus on Save, or on its arrow, the name takes it
/// as they go, and what was written is read out.
#[test]
fn the_name_says_so_and_takes_the_focus_once_it_is_saved() {
    let (dir, ctx) = (copy(), desktop_context());
    let mut app = changed(&ctx, &dir);
    for on in ["Save", WAYS] {
        let nodes = after(&mut app, &ctx, WIDE, vec![]);
        let says = |nodes: &[Node]| nodes.iter().find(|n| is_name(n)).unwrap().says.clone();
        assert_eq!(says(&nodes), "Changes not saved");
        let mut went = 0;
        while focused(&after(&mut app, &ctx, WIDE, vec![])) != on {
            assert!(went < 20, "{on}");
            went += 1;
            let tab = vec![tapped(Key::Tab, Modifiers::NONE)];
            after(&mut app, &ctx, WIDE, tab);
        }
        let keys = match on == "Save" {
            true => tapped(Key::Enter, Modifiers::NONE),
            false => tapped(Key::S, CTRL),
        };
        after(&mut app, &ctx, WIDE, vec![keys]);
        run_until(&mut app, &ctx, WIDE, "the save", |app| {
            !capture_of(app).unsaved()
        });
        let nodes = after(&mut app, &ctx, WIDE, vec![]);
        assert_eq!(focused(&nodes), "identify-swd", "{on}");
        let what = "identify-swd.tickwave: what it is, and what to do with it";
        assert_eq!(says(&nodes), what);
        let out = drawn(&mut app, &ctx, WIDE, vec![]);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let live = (update.nodes.iter())
            .find(|(_, n)| n.role() == Role::Label && n.value() == Some("Saved"))
            .and_then(|(_, n)| n.live());
        out.drop_without_applying_deltas();
        assert_eq!(live, Some(Live::Polite), "{on}");
        edit(&mut app, &ctx, note(0, on, (100, 200), &[]));
    }
}

/// On hover "Saved" says what was written.
#[test]
fn saved_says_what_was_written() {
    let (dir, ctx) = (copy(), desktop_context());
    let mut app = changed(&ctx, &dir);
    after(&mut app, &ctx, WIDE, vec![tapped(Key::S, CTRL)]);
    run_until(&mut app, &ctx, WIDE, "the save", |app| {
        !capture_of(app).unsaved()
    });
    let wrote = "Saved identify-swd.tickwave";
    let hovers = |app: &mut App, at: egui::Pos2| {
        let to = vec![vec![egui::Event::PointerMoved(at)]];
        let nodes = after(app, &ctx, WIDE, [to, vec![vec![]; 40]].concat());
        nodes.iter().any(|n| n.value == wrote)
    };
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let saved = nodes.iter().find(|n| n.value == "Saved").unwrap().rect;
    assert!(!hovers(&mut app, saved.center() + egui::vec2(0.0, 300.0)));
    assert!(hovers(&mut app, saved.center()));
}

/// The arrow beside Save has what puts the changes back, which asks first, and what saves them
/// elsewhere, after which the arrow has the focus.
#[test]
fn the_changes_are_discarded_behind_saves_arrow() {
    let (dir, ctx) = (copy(), desktop_context());
    let mut app = changed(&ctx, &dir);
    let press = |app: &mut App, words: &str| {
        let nodes = after(app, &ctx, WIDE, vec![]);
        let at = find(&nodes, words).rect.center();
        after(app, &ctx, WIDE, crate::testing::click(at))
    };
    let open = press(&mut app, WAYS);
    let starts = ["Discard", "Save the", "Save a"];
    let ways: Vec<&str> = (open.iter().map(|n| &*n.label))
        .filter(|l| starts.iter().any(|s| l.starts_with(s)))
        .collect();
    let all = [
        "Discard the changes",
        "Save the notes and decoders on their own…",
        "Save a copy of the recording with the notes…",
    ];
    assert_eq!(ways, all);
    let to = dir.path().join("copy.tickwave");
    crate::testing::set_save_to(&ctx, to.clone());
    let nodes = press(&mut app, all[2]);
    assert_eq!(focused(&nodes), WAYS);
    run_until(&mut app, &ctx, WIDE, "the copy", |app| {
        to.exists() && capture_of(app).document().unwrap().idle()
    });
    press(&mut app, WAYS);
    press(&mut app, "Discard the changes");
    press(&mut app, "Keep editing");
    assert!(capture_of(&app).unsaved());
    press(&mut app, WAYS);
    press(&mut app, "Discard the changes");
    press(&mut app, "Discard changes");
    until(&mut app, &ctx, "the discard", |app| {
        !capture_of(app).unsaved()
    });
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    assert!(!nodes.iter().any(|n| n.label == "Save" || n.label == WAYS));
}
