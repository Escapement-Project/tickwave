//! The recordings, captures and addresses opened last: what enters the list, and what opens again from
//! a tab with nothing open.

use egui::accesskit::Role;
use egui::{Key, Modifiers};

use super::adding::showing;
use super::converting::{data, settled};
use super::entries::{LEAST, WIDE, after, find, focused, labels, tapped};
use super::saving::saved;
use super::*;
use crate::http::tests::{Reply, head, ranged, serve};
use crate::testing::{click, fixture};

/// An app with nothing open and `places` in its list, the first the last opened, kept in `dir`.
fn listing(dir: &Path, places: &[String]) -> App {
    let file = Some(dir.join("tickwave-viewer.json"));
    let mut list = Recent::load(file.clone());
    for place in places.iter().rev() {
        assert_eq!(list.add(place), None);
    }
    let mut app = app(None);
    app.shared.recent = Recent::load(file);
    app
}

/// `path` as the list keeps it: on Windows, without its `..` and with one kind of slash.
fn text(path: &Path) -> String {
    let whole = std::path::absolute(path).unwrap();
    whole.to_str().unwrap().to_owned()
}

/// The list as another window would read it.
fn kept(dir: &Path) -> Vec<String> {
    let file = std::fs::read(dir.join("tickwave-viewer.json")).unwrap();
    let file: serde_json::Value = serde_json::from_slice(&file).unwrap();
    serde_json::from_value(file["recent"].clone()).unwrap()
}

fn open(app: &mut App, ctx: &Context, what: &str) {
    app.open_asked(ctx);
    run_until(app, ctx, WIDE, what, |app| {
        app.tab.opening.is_none() && app.tab.unzipping.is_none()
    });
}

/// Each thing that opens enters the list once it has, a folder and a zip as one, and opens again
/// from it as it did.
#[test]
fn what_opens_enters_the_list_and_opens_again() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let export = data().join("saleae/identify-swd");
    let given = [
        fixture("identify-swd.tickwave"),
        data().join("import/demo-logic.vcd"),
        export.clone(),
        fixture("zip").join("saleae.zip"),
    ];
    for path in &given {
        let mut first = listing(dir.path(), &[]);
        dropping(&mut first, &ctx, std::slice::from_ref(path));
        open(&mut first, &ctx, "the drop");
        assert_eq!(kept(dir.path()), [text(path)]);
        let opened = |app: &App| {
            let capture = app.tab.capture.as_ref().unwrap();
            let id = capture.viewer().recording(|r| r.content_id());
            (capture.source.name(), id.map(|id| id.to_string()))
        };
        let mut again = listing(dir.path(), &[]);
        again.tab.open_recent(&mut again.shared, text(path));
        open(&mut again, &ctx, "the same again");
        assert_eq!(opened(&again), opened(&first));
        again.shared.recent.clear();
    }

    // Some of a folder's files: the folder would open as more.
    let mut some = listing(dir.path(), &[]);
    let part = tempfile::tempdir().unwrap();
    for name in ["digital_0.bin", "digital_1.bin", "digital_2.bin"] {
        std::fs::copy(export.join("digital_3_0.bin"), part.path().join(name)).unwrap();
    }
    let two = ["digital_0.bin", "digital_1.bin"].map(|n| part.path().join(n));
    dropping(&mut some, &ctx, &two);
    open(&mut some, &ctx, "two of three");
    assert!(some.tab.capture.is_some(), "{:?}", some.tab.error);
    assert_eq!(kept(dir.path()), [""; 0]);

    // What doesn't open doesn't.
    let not = part.path().join("not.tickwave");
    std::fs::write(&not, "not a recording\n".repeat(4000)).unwrap();
    dropping(&mut some, &ctx, &[not]);
    open(&mut some, &ctx, "one that isn't a recording");
    assert_eq!(kept(dir.path()), [""; 0]);
}

/// A capture saved enters as the recording it is now.
#[test]
fn a_capture_saved_enters_the_list() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let mut app = listing(dir.path(), &[]);
    let to = dir.path().join("mine.tickwave");
    crate::testing::set_save_to(&ctx, to.clone());
    let from = data().join("import/demo-logic.vcd");
    dropping(&mut app, &ctx, std::slice::from_ref(&from));
    settled(&mut app, &ctx, "the conversion");
    press(&mut app, &ctx, "Save demo-logic.tickwave");
    saved(&mut app, &ctx);
    assert_eq!(kept(dir.path()), [text(&to), text(&from)]);
}

/// An address enters without a query, which may hold a secret, and leaves where its server has
/// nothing there any more; one whose server gives no answer stays.
#[test]
fn an_address_leaves_the_list_once_it_is_gone() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let file = std::fs::read(fixture("identify-swd.tickwave")).unwrap();
    let there = Arc::new(AtomicBool::new(true));
    let still = Arc::clone(&there);
    let server = serve(move |asked| match still.load(Ordering::Relaxed) {
        true => ranged(&file, asked, "\"v1\""),
        false => Reply::Answer {
            head: head("404 Not Found", &[("Content-Length", "0".into())]),
            body: Vec::new(),
        },
    });
    let mut app = listing(dir.path(), &[]);
    let url = server.url("/f/r.tickwave");
    for secret in ["?token=abc", ""] {
        app.tab.open_address(
            &mut app.shared,
            &ctx,
            format!("{url}{secret}"),
            None,
            OpenAt::default(),
        );
        open(&mut app, &ctx, "the address");
        assert!(app.tab.capture.is_some(), "{:?}", app.tab.error);
    }
    assert_eq!(kept(dir.path()), std::slice::from_ref(&url));

    there.store(false, Ordering::Relaxed);
    // One that has it open comes to the front, whatever the address says now.
    app.tabs_do(&ctx, Do::Shut(0));
    app.tab.open_recent(&mut app.shared, url.clone());
    open(&mut app, &ctx, "the address gone");
    let said = format!("There's no file at {url}: the server answered 404. It's off the list now.");
    assert_eq!(app.tab.error, Some(said));
    assert_eq!(kept(dir.path()), [""; 0]);

    let none = "http://127.0.0.1:1/r.tickwave".to_owned();
    app.shared.recent.add(&none);
    app.tab.open_recent(&mut app.shared, none.clone());
    open(&mut app, &ctx, "no server");
    assert!(app.tab.error.is_some());
    assert_eq!(kept(dir.path()), [none]);
}

/// A new tab lists them by the pointer and the keys, with what another window opened while the list was
/// out of sight or the reader in that window, and Clear the list empties it.
#[test]
fn a_new_tab_opens_a_recent_one() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let (swd, energy) = (fixture("identify-swd.tickwave"), fixture("energy.tickwave"));
    let mut app = listing(dir.path(), &[text(&swd)]);
    after(&mut app, &ctx, WIDE, vec![]);
    let another = || Recent::load(Some(dir.path().join("tickwave-viewer.json")));
    another().add(&text(&energy));
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    assert!(
        !labels(&nodes).contains(&"energy.tickwave"),
        "not looked for"
    );
    let back = vec![vec![egui::Event::WindowFocused(true)]];
    let nodes = after(&mut app, &ctx, WIDE, back);
    assert_eq!(find(&nodes, "energy.tickwave").says, text(&energy));
    let mut stops = 0;
    while focused(&after(&mut app, &ctx, WIDE, vec![])) != "identify-swd.tickwave" {
        stops += 1;
        assert!(stops < 20, "Tab never came to it");
        after(
            &mut app,
            &ctx,
            WIDE,
            vec![tapped(Key::Tab, Modifiers::NONE)],
        );
    }
    after(
        &mut app,
        &ctx,
        WIDE,
        vec![tapped(Key::Enter, Modifiers::NONE)],
    );
    open(&mut app, &ctx, "the second");
    let name = |app: &App| app.tab.capture.as_ref().unwrap().source.name();
    assert_eq!(name(&app), "identify-swd.tickwave");
    assert_eq!(kept(dir.path()), [text(&swd), text(&energy)]);

    let demo = text(&data().join("import/demo-logic.vcd"));
    another().add(&demo);
    app.tabs_do(&ctx, Do::New);
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    find(&nodes, "demo-logic.vcd");
    let clear = find(&nodes, "Clear the list").rect.center();
    let nodes = after(&mut app, &ctx, WIDE, click(clear));
    assert!(!labels(&nodes).contains(&"Open recent"));
    assert_eq!(kept(dir.path()), [""; 0]);
}

/// With the notes changed, one of the list opens beside them.
#[test]
fn a_recent_one_opens_beside_what_is_there() {
    let (_dir, ctx, mut app) = shown(true);
    app.shared.recent.add(&text(&fixture("energy.tickwave")));
    app.tabs_do(&ctx, Do::New);
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let at = find(&nodes, "energy.tickwave").rect.center();
    after(&mut app, &ctx, WIDE, click(at));
    open(&mut app, &ctx, "the recent one");
    assert_eq!(app.tab.name(), "energy.tickwave");
    let first = app.behind.row(&app.tab).next().unwrap();
    assert!(first.capture.as_ref().unwrap().editing_changed());
}

/// The empty window has the list under what it says, whole in the least window. One that's gone
/// says so and leaves it, and nothing over it moves; another opens.
#[test]
fn the_empty_window_opens_a_recent_one() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("gone.tickwave");
    let last = fixture("energy.tickwave");
    let mut app = listing(
        dir.path(),
        &[
            text(&fixture("identify-swd.tickwave")),
            text(&gone),
            text(&last),
        ],
    );
    let least = after(&mut app, &ctx, LEAST, vec![]);
    for node in &least {
        assert!(node.rect.right() <= LEAST.x, "{node:?}");
    }
    let before = after(&mut app, &ctx, WIDE, vec![]);
    let at = find(&before, "gone.tickwave").rect;
    let nodes = after(&mut app, &ctx, WIDE, click(at.center()));
    let said = format!(
        "There's nothing at {} any more. It's off the list now.",
        text(&gone)
    );
    assert_eq!(app.tab.error, Some(said));
    assert!(!labels(&nodes).contains(&"gone.tickwave"));
    assert_eq!(kept(dir.path()).len(), 2);
    let place = |nodes: &[crate::testing::Node], words: &str| find(nodes, words).rect;
    let first = "identify-swd.tickwave";
    assert_eq!(place(&nodes, first), place(&before, first));
    assert_eq!(place(&nodes, "energy.tickwave"), at, "in its place");
    let hint = |nodes: &[crate::testing::Node]| {
        nodes
            .iter()
            .find(|n| n.value == HINT || n.label == HINT)
            .unwrap()
            .rect
    };
    assert_eq!(hint(&nodes), hint(&before));
    after(&mut app, &ctx, WIDE, click(at.center()));
    open(&mut app, &ctx, "the last");
    let name = app.tab.capture.as_ref().unwrap().source.name();
    assert_eq!(name, "energy.tickwave");
}

/// The recording shown opens again from the list, as any other does.
#[test]
fn a_recent_one_replaces_a_pick_list() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &fixture("identify-swd.tickwave"));
    let two = ["identify-swd.tickwave", "energy.tickwave"].map(fixture);
    dropping(&mut app, &ctx, &two);
    assert!(app.tab.set.is_some());
    app.tab.open_recent(&mut app.shared, text(&two[1]));
    open(&mut app, &ctx, "one of the list");
    assert!(app.tab.set.is_none());
}

/// An empty tab has every key and About tickwave at its foot, where a recording's name would have
/// them.
#[test]
fn the_empty_windows_foot_has_what_the_name_would() {
    let ctx = desktop_context();
    let mut app = app(None);
    for (link, shows) in [("Keys", "Every key"), ("About tickwave", "The licence")] {
        for shown in [true, false] {
            let nodes = after(&mut app, &ctx, SIZE, vec![]);
            let by = |n: &&crate::testing::Node| n.role == Role::Link && n.label == link;
            let at = nodes.iter().find(by).unwrap().rect.center();
            let nodes = after(&mut app, &ctx, SIZE, click(at));
            let has = nodes.iter().any(|n| n.label.starts_with(shows));
            assert_eq!(has, shown, "{link}");
        }
    }
}

/// An empty tab opens files, a folder or an address, each by a button of its own in the middle, and none
/// while it waits for an answer.
#[test]
fn the_empty_window_has_the_ways_to_open() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let ways = ["Open…", "Open a folder…", "Open an address…"];
    for places in [vec![], vec![text(&fixture("identify-swd.tickwave"))]] {
        for way in ways {
            let mut app = listing(dir.path(), &places);
            let nodes = after(&mut app, &ctx, WIDE, vec![vec![]]);
            let button = find(&nodes, way);
            assert!(!button.off);
            let [left, right] = [find(&nodes, ways[0]).rect, find(&nodes, ways[2]).rect];
            let middle = (left.left() + right.right()) / 2.0;
            assert!((middle - WIDE.x / 2.0).abs() < 2.0, "{middle}");
            let pressed = after(&mut app, &ctx, WIDE, click(button.rect.center()));
            match way {
                "Open…" => {
                    let wants = &app.tab.dialog.as_ref().unwrap().wants;
                    assert!(matches!(wants, Wants::Files { add: false }));
                }
                "Open a folder…" => {
                    let wants = &app.tab.dialog.as_ref().unwrap().wants;
                    assert!(matches!(wants, Wants::Folder { add: false }));
                }
                _ => assert!(app.shared.address.is_some()),
            }
            assert!(ways.iter().all(|way| find(&pressed, way).off), "{way}");
        }
    }
}
