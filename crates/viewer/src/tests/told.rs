//! The boxes beside the recording's name: what went wrong, what is under way and what came of it, and a
//! sidecar's problems.

use egui::accesskit::Role;

use super::adding::showing;
use super::converting::data;
use super::entries::{LEAST, WIDE, after, capture_of, dropped, find, focused, sent, tapped};
use super::*;
use crate::annotation_edit::Elsewhere;
use crate::command::Command;
use crate::testing::Node;

const NARROW: egui::Vec2 = egui::vec2(700.0, 600.0);
const LONG: &str = "Could not open broken.tickwave: no trailer at the end: a tickwave recording cut \
                    off or still being written, or not one at all, and what else there is to say of \
                    it in the words of whatever read it, which go on for longer than a line has \
                    room for beside what else is there";

/// Where the words `said` are, of the boxes and not of a control.
fn said<'a>(nodes: &'a [Node], words: &str) -> Option<&'a Node> {
    let mut labels = nodes.iter().filter(|n| n.role == Role::Label);
    labels.find(|n| n.value == words)
}

fn shut(app: &mut App, ctx: &Context, size: egui::Vec2) -> Vec<Node> {
    let nodes = after(app, ctx, size, vec![]);
    let cross = nodes.iter().find(|n| n.label == "Shut").expect("its cross");
    after(app, ctx, size, crate::testing::click(cross.rect.center()))
}

/// What went wrong is told whole, in the window, over a recording that stays where it is, until its
/// cross puts it away. With the focus there, that goes to the name.
#[test]
fn a_problem_is_told_whole_until_it_is_shut() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &crate::testing::fixture("energy.tickwave"));
    for size in [WIDE, NARROW, LEAST] {
        let still = |nodes: &[Node]| -> Vec<(String, egui::Rect)> {
            let rest = nodes.iter().filter(|n| n.role == Role::Button);
            let rest = rest.filter(|n| n.label != "Shut");
            rest.map(|n| (n.label.clone(), n.rect)).collect()
        };
        let before = still(&after(&mut app, &ctx, size, vec![]));
        app.tab.error = Some(LONG.into());
        let nodes = after(&mut app, &ctx, size, vec![]);
        assert_eq!(still(&nodes), before, "{size}");
        let words = said(&nodes, LONG).expect("told").rect;
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let cross = find(&nodes, "Shut").rect;
        assert!(window.contains_rect(words) && window.contains_rect(cross));
        let name = nodes.iter().find(|n| n.label == "energy").unwrap().rect;
        assert!(!words.intersects(name), "{size}: over the name");
        let nodes = shut(&mut app, &ctx, size);
        assert!(said(&nodes, LONG).is_none() && app.tab.error.is_none());

        app.tab.error = Some(LONG.into());
        let mut went = 0;
        while focused(&after(&mut app, &ctx, size, vec![])) != "Shut" {
            assert!(went < 40, "{size}: the cross");
            went += 1;
            let tab = vec![tapped(egui::Key::Tab, egui::Modifiers::NONE)];
            after(&mut app, &ctx, size, tab);
        }
        let enter = vec![tapped(egui::Key::Enter, egui::Modifiers::NONE)];
        after(&mut app, &ctx, size, enter);
        let nodes = after(&mut app, &ctx, size, vec![]);
        assert!(app.tab.error.is_none());
        assert_eq!(focused(&nodes), "energy", "{size}");
    }
}

/// It stands right of the name, or of the sheet that has dropped down from that, whose cross isn't its
/// own; with no room there, over the window's foot.
#[test]
fn it_stands_beside_the_name_or_its_sheet() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &crate::testing::fixture("energy.tickwave"));
    app.tab.error = Some(LONG.into());
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let beside = said(&nodes, LONG).unwrap().rect;
    assert!(beside.top() < 100.0, "{beside:?}");
    let nodes = dropped(&mut app, &ctx, WIDE);
    let sheet = |nodes: &[Node]| {
        let sheet = nodes.iter().find(|n| n.role == Role::Dialog);
        sheet.map(|n| n.rect)
    };
    let open = sheet(&nodes).expect("its sheet");
    let moved = said(&nodes, LONG).unwrap().rect;
    assert!(moved.left() > open.right() && moved.top() == beside.top());
    let crosses = nodes.iter().filter(|n| n.label == "Shut");
    let cross = crosses.max_by(|a, b| a.rect.left().total_cmp(&b.rect.left()));
    let at = cross.unwrap().rect.center();
    let nodes = after(&mut app, &ctx, WIDE, crate::testing::click(at));
    assert!(said(&nodes, LONG).is_none());
    assert_eq!(sheet(&nodes), Some(open), "it stays");
    app.tab.error = Some(LONG.into());
    for size in [LEAST, NARROW] {
        let nodes = after(&mut app, &ctx, size, vec![]);
        let foot = said(&nodes, LONG).unwrap().rect;
        assert!(foot.bottom() < size.y - 56.0 && foot.bottom() > size.y / 2.0);
        assert!(foot.left() < 40.0 && foot.width() > 300.0, "{foot:?}");
    }
}

/// What was put away is said again as what brings it about is done again.
#[test]
fn what_goes_wrong_again_is_told_again() {
    let (dir, ctx, mut app) = shown(true);
    let gone = dir.path().join("no such folder").join("copy.tickwave");
    crate::testing::set_save_to(&ctx, gone);
    for _ in 0..2 {
        let copy = Command::Save(Some(Elsewhere::Copy));
        app.act(&ctx, &eframe::Frame::_new_kittest(), copy);
        run_until(&mut app, &ctx, WIDE, "the copy", |app| {
            capture_of(app).document().unwrap().idle() && capture_of(app).failure().is_some()
        });
        let why = capture_of(&app).failure().unwrap();
        let nodes = after(&mut app, &ctx, WIDE, vec![]);
        assert!(said(&nodes, &why).is_some(), "{why}");
        let nodes = shut(&mut app, &ctx, WIDE);
        assert!(said(&nodes, &why).is_none());
        assert_eq!(capture_of(&app).failure(), Some(why), "put away alone");
    }
}

/// So is what stays wrong all along, as Save is pressed again.
#[test]
fn a_save_that_still_cant_be_says_why_again() {
    let dir = tempfile::tempdir().unwrap();
    let export = data().join("saleae/identify-swd");
    let (ctx, mut app) = super::saving::shaped(&export, &dir.path().join("none.tickwave"));
    super::saving::shaping(&mut app).take_as(&[]);
    let none = "Take at least one channel.";
    for _ in 0..2 {
        press(&mut app, &ctx, "Save");
        let nodes = after(&mut app, &ctx, SIZE, vec![]);
        assert!(said(&nodes, none).is_some());
        let nodes = shut(&mut app, &ctx, SIZE);
        assert!(said(&nodes, none).is_none());
    }
}

/// A sidecar's problems are told a line each up to a hundred, how many more there are after that, and
/// what else there is to say over them. Each box has a cross of its own.
#[test]
fn a_sidecars_many_problems_are_counted() {
    use std::fmt::Write as _;
    let (dir, ctx) = (
        copies(&[("identify-swd.tickwave", "identify-swd.tickwave")]),
        desktop_context(),
    );
    let recording = dir.path().join("identify-swd.tickwave");
    let id = Capture::open(&ctx, recording.clone(), None).unwrap().id();
    let mut hand = format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n");
    for k in 0..103 {
        write!(
            hand,
            "\n[[annotation]]\nid = \"n{k}\"\nstart = 5000\nchannels = [\"NOPE\"]\n"
        )
        .unwrap();
    }
    std::fs::write(dir.path().join("identify-swd.annotations.toml"), hand).unwrap();
    let mut app = showing(&ctx, &recording);
    app.tab.error = Some("broken".into());
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let lines = |nodes: &[Node]| {
        let lines = nodes.iter().filter(|n| n.role == Role::Label);
        lines.filter(|n| n.value.starts_with("annotation ")).count()
    };
    assert_eq!(lines(&nodes), 100);
    assert!(said(&nodes, "And 3 more.").is_some());
    let lead = said(
        &nodes,
        "The sidecar has problems, so the recording shows without what breaks a rule:",
    );
    let broken = said(&nodes, "broken").unwrap().rect;
    assert!(lead.expect("the lead").rect.top() > broken.bottom());
    assert_eq!(nodes.iter().filter(|n| n.label == "Shut").count(), 2);
    let nodes = shut(&mut app, &ctx, WIDE);
    assert!(said(&nodes, "broken").is_none());
    assert_eq!(lines(&nodes), 100, "the other box's alone");
    let nodes = shut(&mut app, &ctx, WIDE);
    assert_eq!(lines(&nodes), 0);
}

/// A picture of the window is of the recording, and not of what is told over it.
#[test]
fn a_picture_leaves_it_out() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &crate::testing::fixture("energy.tickwave"));
    app.tab.error = Some("broken".into());
    assert!(said(&after(&mut app, &ctx, WIDE, vec![]), "broken").is_some());
    app.tab.capture.as_mut().unwrap().picture.ask(&ctx);
    sent(&mut app, &ctx, WIDE, vec![]);
    let nodes = sent(&mut app, &ctx, WIDE, vec![]);
    assert!(said(&nodes, "broken").is_none());
}
