//! What didn't open: a tab of its own that says what it is, why, and the ways on.

use egui::accesskit::Role;

use super::entries::{LEAST, WIDE, after, capture_of, find, labels};
use super::*;
use crate::files::{LOGIC2_OWN, NOTHING_HERE, SIDECAR_ALONE};
use crate::testing::{Node, click, fixture_bytes};

const FOLDER: &str = "Choose the folder it wrote";
const STAYS: &str = "This file stays as it is.";
const BACK: &str = "Back to identify-swd.tickwave";
const STEPS: [&str; 3] = [
    "1\u{2002}Options, at the lower right",
    "2\u{2002}Export Raw Data",
    "3\u{2002}Binary, not CSV",
];

/// `app` with files called `names` dropped on it, and what shows then; `bytes` are in each.
fn dropped(app: &mut App, ctx: &Context, names: &[&str], bytes: &[u8]) -> Vec<Node> {
    let dir = tempfile::tempdir().unwrap();
    let paths: Vec<PathBuf> = names.iter().map(|name| dir.path().join(name)).collect();
    for path in &paths {
        std::fs::write(path, bytes).unwrap();
    }
    dropping(app, ctx, &paths);
    run_until(app, ctx, SIZE, "the open", |app| {
        app.tab.unzipping.is_none() && app.tab.opening.is_none()
    });
    after(app, ctx, WIDE, vec![])
}

pub(super) fn says(nodes: &[Node], words: &str) -> bool {
    nodes.iter().any(|n| n.value == words || n.label == words)
}

pub(super) fn names(app: &App) -> Vec<String> {
    app.behind.row(&app.tab).map(|tab| tab.name()).collect()
}

/// Logic 2's own capture, dropped on a recording with changes: a tab in front called as it is says
/// what to press in Logic 2, and has the folder that writes chosen, nothing else pressed meanwhile. The
/// one it was dropped on stays as it was, and Back goes there.
#[test]
fn logic_2s_own_says_how_it_is_written_out() {
    let (_dir, ctx, mut app) = shown(true);
    let nodes = dropped(&mut app, &ctx, &["session.sal"], b"PK");
    assert_eq!(names(&app), ["identify-swd.tickwave", "session.sal"]);
    assert_eq!(app.behind.place(), 1);
    assert!(app.behind.row(&app.tab).next().unwrap().error.is_none());
    for words in ["session.sal", LOGIC2_OWN.english()]
        .into_iter()
        .chain(STEPS)
    {
        assert!(says(&nodes, words), "{words} in {:?}", labels(&nodes));
    }
    let steps = STEPS.map(|step| nodes.iter().find(|n| n.value == step).unwrap().rect);
    assert!(steps[0].right() < steps[1].left() && steps[1].right() < steps[2].left());
    let [folder, files] = [FOLDER, "Choose files"].map(|way| find(&nodes, way).rect);
    assert!(folder.right() < files.left());

    let nodes = after(&mut app, &ctx, WIDE, click(folder.center()));
    for way in [FOLDER, "Choose files", BACK] {
        assert!(find(&nodes, way).off, "{way}");
    }
    let wants = app.tab.dialog.take().unwrap().wants;
    assert!(matches!(wants, Wants::Folder { add: false }));
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let back = find(&nodes, BACK).rect;
    after(&mut app, &ctx, WIDE, click(back.center()));
    assert_eq!(names(&app), ["identify-swd.tickwave"]);
    assert!(capture_of(&app).editing_changed());
}

/// What nothing reads goes by its own name, several by how many they are, a folder's or a zip's by that
/// one's. Annotations that don't go with a recording say so beside it.
#[test]
fn what_nothing_reads_has_a_tab_by_its_name() {
    let (_dir, ctx, mut app) = shown(false);
    let own = "identify-swd.tickwave";
    let nodes = dropped(&mut app, &ctx, &["letter.pdf"], b"words");
    assert_eq!(names(&app), [own, "letter.pdf"]);
    let heads = |nodes: &[Node], words: &str| {
        (nodes.iter()).any(|n| n.role == Role::Heading && (n.label == words || n.value == words))
    };
    assert!(heads(&nodes, "letter.pdf"));
    assert!(says(&nodes, NOTHING_HERE.english()));
    for step in STEPS {
        assert!(!says(&nodes, step), "{step}");
    }
    let nodes = dropped(&mut app, &ctx, &["a.txt", "b.txt"], b"words");
    assert_eq!(
        names(&app),
        [own, "2 files"],
        "in the tab with nothing open"
    );
    assert!(heads(&nodes, "2 files"));

    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("run-7");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("a.txt"), "words").unwrap();
    dropping(&mut app, &ctx, &[folder]);
    after(&mut app, &ctx, WIDE, vec![]);
    assert_eq!(names(&app), [own, "run-7"]);

    dropped(&mut app, &ctx, &["bench.zip"], b"words");
    assert_eq!(names(&app), [own, "bench.zip"]);
    let why = app.tab.error.clone().unwrap();
    app.tabs_do(&ctx, Do::Show(0));
    dropped(&mut app, &ctx, &["bench.zip"], b"words");
    assert_eq!(names(&app), [own, "bench.zip", "bench.zip"]);
    assert_eq!(app.tab.error, Some(why));

    app.tabs_do(&ctx, Do::Show(0));
    let two = ["a.annotations.toml", "b.annotations.toml"];
    dropped(&mut app, &ctx, &two, b"");
    let beside = |app: &App| {
        assert_eq!((app.behind.count(), app.behind.place()), (3, 0));
        assert_eq!(app.tab.error.as_deref(), Some(SIDECAR_ALONE.english()));
    };
    beside(&app);
    app.tab.error = None;
    let chosen = two.map(PathBuf::from).to_vec();
    let App { tab, shared, .. } = &mut app;
    tab.picked(shared, &ctx, Wants::Files { add: false }, chosen);
    after(&mut app, &ctx, WIDE, vec![]);
    beside(&app);
}

/// What was to be added to a recording, and can't be, is said beside that recording.
#[test]
fn what_was_to_join_is_refused_where_it_was_to() {
    let (_dir, ctx, mut app) = shown(false);
    let dir = tempfile::tempdir().unwrap();
    for name in ["letter.pdf", "bench.zip"] {
        let path = dir.path().join(name);
        std::fs::write(&path, "words").unwrap();
        app.tab.error = None;
        app.tab.add(&mut app.shared, &ctx, vec![path], None);
        run_until(&mut app, &ctx, SIZE, name, |app| {
            app.tab.unzipping.is_none()
        });
        assert!(app.tab.error.is_some(), "{name}");
        assert_eq!(app.behind.count(), 1, "{name}");
    }
}

/// A recording cut off before anything in it was whole can't be repaired, and says why. One that isn't
/// followed, for want of a place to copy it to, offers the repair, and says what becomes of it.
#[test]
fn one_cut_off_offers_a_repair_where_one_can_help() {
    let ctx = desktop_context();
    let cut =
        "cut.tickwave is a tickwave recording cut off before its end, or still being written.";
    let hopeless = format!("{cut} It can't be repaired: the file holds no whole declaration.");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cut.tickwave");
    for (name, most, says_so, repairs) in [
        ("identify-swd.tickwave", 100, hopeless.as_str(), false),
        ("swd50-cut.tickwave", 60_000, cut, true),
    ] {
        std::fs::write(&path, &fixture_bytes(name)[..most]).unwrap();
        let mut app = app(None);
        if repairs {
            // A file is no folder to copy it into.
            app.shared.spools = path.clone();
        }
        dropping(&mut app, &ctx, std::slice::from_ref(&path));
        run_until(&mut app, &ctx, SIZE, name, |app| app.tab.opening.is_none());
        let nodes = after(&mut app, &ctx, WIDE, vec![]);
        assert_eq!(app.tab.name(), "cut.tickwave");
        assert!(says(&nodes, says_so), "{:?}", app.tab.error);
        assert_eq!(says(&nodes, "Repair a copy"), repairs, "{name}");
        assert_eq!(says(&nodes, STAYS), repairs, "{name}");
        if repairs {
            let repair = find(&nodes, "Repair a copy").rect.center();
            after(&mut app, &ctx, WIDE, click(repair));
            let wants = &app.tab.dialog.as_ref().unwrap().wants;
            assert!(matches!(wants, Wants::Repair(from) if *from == path));
        }
    }
}

/// Its tab is the one the next opens in, and is called so only while that is what is wrong.
#[test]
fn the_next_opens_in_its_place() {
    let (_dir, ctx, mut app) = shown(false);
    let nodes = dropped(&mut app, &ctx, &["letter.pdf"], b"words");
    let open = nodes
        .iter()
        .find(|n| n.label == "Open" && n.role == Role::Button);
    let open = open.unwrap().rect.center();
    let nodes = after(&mut app, &ctx, WIDE, click(open));
    assert_eq!(app.tab.name(), "New tab");
    assert!(!says(&nodes, "letter.pdf"));

    let energy = crate::testing::fixture("energy.tickwave");
    dropping(&mut app, &ctx, &[energy]);
    run_until(&mut app, &ctx, SIZE, "energy", |app| {
        app.tab.opening.is_none()
    });
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    assert_eq!(names(&app), ["identify-swd.tickwave", "energy.tickwave"]);
    assert!(!says(&nodes, BACK));
    assert_eq!(app.tab.error, None);
}

/// Several recordings to choose from keep their tab: it has no way back that would take them away.
#[test]
fn a_list_to_choose_from_has_no_way_back() {
    let (_dir, ctx, mut app) = shown(false);
    let two = ["energy.tickwave", "phased.tickwave"].map(crate::testing::fixture);
    dropping(&mut app, &ctx, &two);
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    assert_eq!(names(&app), ["identify-swd.tickwave", "2 recordings"]);
    assert!(!says(&nodes, BACK));
}

/// Everything about it lies in the middle of any window, its ways on one over the other where there is
/// no room for them side by side.
#[test]
fn its_ways_stand_side_by_side_where_there_is_room() {
    let (_dir, ctx, mut app) = shown(false);
    dropped(&mut app, &ctx, &["session.sal"], b"PK");
    for (size, beside) in [
        (WIDE, true),
        (LEAST, true),
        (egui::vec2(380.0, 700.0), false),
    ] {
        let nodes = after(&mut app, &ctx, size, vec![]);
        let [folder, files, more] =
            [FOLDER, "Choose files", "More ways"].map(|way| find(&nodes, way).rect);
        assert_eq!(folder.top() == files.top(), beside, "{size}");
        assert!(!folder.intersects(files), "{size}");
        let around = folder.union(files).union(more);
        for at in [around, find(&nodes, BACK).rect] {
            assert!(
                (at.center().x - size.x / 2.0).abs() <= 1.0,
                "{at} in {size}"
            );
            assert!(at.left() >= 0.0, "{at} in {size}");
        }
    }
}
