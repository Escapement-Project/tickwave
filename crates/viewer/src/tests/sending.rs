//! Note and Send under the recording's name, and what Send drops down.

use std::path::Path;

use egui::accesskit::Role;
use escapement_tickwave_egui::view::format::edit::Op;
use escapement_tickwave_egui::view::format::writer::generator_file;

use super::adding::showing;
use super::carrying::{edit, note};
use super::converting::data;
use super::entries::{LEAST, WIDE, after, capture_of, drawn, find, labels};
use super::merging::merging;
use super::*;
use crate::testing::{COMMAND, Node, fixture, fixture_bytes};

const AGENTS: &str = "Agents' notes too";
const NOTE: &str = "Write a note";
pub(super) const SEND: &str = "Send it";
pub(super) const SAVE: &str = "Save the file";
pub(super) const SWD: &str = "identify-swd.tickwave";
pub(super) const DECODED: &str = "[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
                       inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";

fn is_send(n: &&Node) -> bool {
    n.label == SEND && n.role == Role::Button
}

/// Presses what is called `label` in a window `WIDE`; what shows then, and what it copied.
pub(super) fn pressed(app: &mut App, ctx: &Context, label: &str) -> (Vec<Node>, Vec<String>) {
    let nodes = after(app, ctx, WIDE, vec![]);
    let named = |n: &&Node| n.label == label && n.role == Role::Button;
    let at = nodes.iter().find(named);
    let at = at.unwrap_or_else(|| panic!("{label} in {:?}", labels(&nodes)));
    let mut copied = Vec::new();
    for events in crate::testing::click(at.rect.center()) {
        let out = drawn(app, ctx, WIDE, events);
        copied.extend(out.platform_output.commands.iter().filter_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        }));
        out.drop_without_applying_deltas();
    }
    (after(app, ctx, WIDE, vec![]), copied)
}

/// Send's sheet over `app`, once the notes are read.
pub(super) fn sent(app: &mut App, ctx: &Context) -> Vec<Node> {
    pressed(app, ctx, SEND);
    until(app, ctx, "the notes", |app| {
        let capture = capture_of(app);
        capture.document().is_some() && !capture.reading_notes()
    });
    after(app, ctx, WIDE, vec![])
}

/// The lines of the sheet that say something, but for its buttons.
pub(super) fn lines(nodes: &[Node]) -> Vec<&str> {
    let sheet = nodes.iter().find(|n| n.role == Role::Dialog).unwrap().rect;
    (nodes.iter())
        .filter(|n| n.role == Role::Label && sheet.contains_rect(n.rect))
        .map(|n| &*n.value)
        .filter(|line| !line.is_empty())
        .collect()
}

/// A copy of identify-swd in `dir`, with `hand` in a sidecar beside it, less its head.
pub(super) fn with(dir: &Path, hand: &str) -> PathBuf {
    let recording = dir.join(SWD);
    std::fs::write(&recording, fixture_bytes(SWD)).unwrap();
    let all = String::from_utf8(fixture_bytes("identify-swd.annotations.toml")).unwrap();
    let id = all.lines().find(|l| l.starts_with("recording_id")).unwrap();
    let head = format!("format = \"tickwave-annotations/1.1\"\n{id}\n\n");
    let beside = recording.with_extension("annotations.toml");
    std::fs::write(beside, head + hand).unwrap();
    recording
}

/// Both stand between the whole recording's button and the strip, clear of each other, in a window of
/// any width; and where a capture is made there is nothing to send yet, nor a note on a merge.
#[test]
fn note_and_send_stand_under_the_name() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &fixture(SWD));
    let sizes = (0..=20).map(|k| egui::vec2(480.0 + 40.0 * k as f32, 500.0));
    for size in sizes.chain([LEAST]) {
        let nodes = after(&mut app, &ctx, size, vec![]);
        let named = |l: &str| nodes.iter().find(|n| n.label == l).unwrap().rect;
        let [whole, note] = ["Show the whole capture", NOTE].map(named);
        let send = nodes.iter().find(is_send).unwrap().rect;
        let strip = named("The whole capture");
        assert!(
            whole.right() <= note.left() && note.right() <= send.left(),
            "{size}: {whole:?} {note:?} {send:?}"
        );
        assert!(send.right() < strip.left(), "{size}: {send:?} {strip:?}");
        for at in [note, send] {
            assert!(at.width() >= 28.0 && at.height() == 28.0, "{size}: {at:?}");
            assert!((at.center().y - whole.center().y).abs() < 1.0, "{size}");
        }
    }

    let has = |app: &mut App, ctx: &Context| {
        let nodes = after(app, ctx, WIDE, vec![]);
        let note = nodes.iter().any(|n| n.label == NOTE);
        (note, nodes.iter().any(|n| is_send(&n)))
    };
    let export = data().join("saleae/identify-swd");
    let (ctx, mut made) = super::saving::shaped(&export, Path::new("unused.tickwave"));
    assert_eq!(has(&mut made, &ctx), (true, false), "a capture");
    let ctx = desktop_context();
    let (_dir, mut merge) = merging(&ctx);
    assert_eq!(has(&mut merge, &ctx), (false, false), "a merge");
}

/// Note opens the form and is down meanwhile; pressed again it lets that go, once the reader has said
/// so where there is something in it.
#[test]
fn note_opens_the_form_and_shuts_it() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &fixture(SWD));
    let on = |nodes: &[Node]| find(nodes, NOTE).on;
    assert!(!on(&after(&mut app, &ctx, WIDE, vec![])));
    writing(&mut app, &ctx);
    assert!(on(&after(&mut app, &ctx, WIDE, vec![])));
    let (nodes, _) = pressed(&mut app, &ctx, NOTE);
    assert!(!on(&nodes) && !capture_of(&app).editing());

    writing(&mut app, &ctx);
    let types = vec![vec![egui::Event::Text("Mine".into())]];
    after(&mut app, &ctx, WIDE, types);
    let (nodes, _) = pressed(&mut app, &ctx, NOTE);
    assert!(capture_of(&app).unfinished(), "asked first");
    find(&nodes, "Keep writing");
}

/// Presses Note, and frames until its form is there.
fn writing(app: &mut App, ctx: &Context) {
    pressed(app, ctx, NOTE);
    until(app, ctx, "the form", |app| capture_of(app).editing());
    after(app, ctx, WIDE, vec![]);
}

/// Over a persistence view there is no time to note, which its button says.
#[test]
fn note_says_why_it_is_off() {
    let dir = copies(&[
        (SWD, "x.tickwave"),
        ("persistence.annotations.toml", "x.annotations.toml"),
    ]);
    let ctx = desktop_context();
    let mut app = showing(&ctx, &dir.path().join("x.tickwave"));
    app.tab.capture.as_mut().unwrap().open_at(OpenAt {
        persistence: Some("times".into()),
        ..OpenAt::default()
    });
    until(&mut app, &ctx, "the view", |app| {
        capture_of(app).persistence().is_some()
    });
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let note = find(&nodes, NOTE);
    assert!(note.off);
    assert_eq!(note.says, "Go back to the timeline first");
}

/// What goes along with the file is said under it: its notes, or else its decoders.
#[test]
fn send_says_what_goes_along() {
    let ctx = desktop_context();
    let note = |n| format!("[[annotation]]\nid = \"n{n}\"\nstart = {n}\n\n");
    let two = note(1) + &note(2);
    for (hand, says) in [
        (String::new(), "No notes in it yet"),
        (DECODED.to_owned(), "Its decoders go along"),
        (note(1) + DECODED, "Its note goes along"),
        (two, "Its 2 notes go along"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = showing(&ctx, &with(dir.path(), &hand));
        let nodes = sent(&mut app, &ctx);
        let expect = [
            "A link to this window",
            SWD,
            "Files from this computer can't be shared by link.",
            says,
        ];
        let said = lines(&nodes);
        assert_eq!(said.len(), expect.len(), "{said:?}");
        for line in expect {
            assert!(said.contains(&line), "{line} in {said:?}");
        }
        assert!(!nodes.iter().any(|n| n.label == "Copy the link"));
        let save = find(&nodes, SAVE).rect;
        assert!(save.width() < 150.0, "pressed where it is drawn: {save:?}");
    }
}

/// Where agents wrote some of its notes a tick leaves those out, which the line over it says, and so
/// does Save's menu, which stays open for it. The copy goes without them, the recording's own sidecar
/// keeps them, and the next recording shown takes them along again.
#[test]
fn a_tick_leaves_agents_notes_out() {
    let ctx = desktop_context();
    let mine = "[[annotation]]\nid = \"mine\"\nstart = 5\n";
    for (mine, ids, out) in [
        (mine, &["one", "two"][..], "1 of its 3 notes goes along"),
        ("", &["one", "two"], "None of its notes go along"),
        ("", &["one"], "Its note doesn't go along"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let recording = with(dir.path(), &(format!("{INCLUDE}\n{mine}")));
        let agent = dir.path().join("identify-swd.agent.jsonl");
        std::fs::write(&agent, agents(ids)).unwrap();
        let mut app = showing(&ctx, &recording);
        let nodes = sent(&mut app, &ctx);
        assert!(find(&nodes, AGENTS).on);
        assert!(!lines(&nodes).contains(&out), "{:?}", lines(&nodes));
        let nodes = click_at(&mut app, &ctx, find(&nodes, AGENTS));
        assert!(!find(&nodes, AGENTS).on);
        assert!(lines(&nodes).contains(&out), "{:?}", lines(&nodes));

        let to = dir.path().join("less.tickwave");
        crate::testing::set_save_to(&ctx, to.clone());
        pressed(&mut app, &ctx, SAVE);
        run_until(&mut app, &ctx, WIDE, "the copy", |app| {
            capture_of(app).document().unwrap().idle()
        });
        assert_eq!(capture_of(&app).failure(), None);
        let copy = Capture::open(&ctx, to, None).unwrap();
        let files = copy.viewer().recording(|r| r.bundled_sidecar(1 << 20));
        let files = files.unwrap().unwrap().files;
        assert_eq!(files["identify-swd.agent.jsonl"], agents(&[]));
        assert_eq!(std::fs::read_to_string(&agent).unwrap(), agents(ids));

        edit(&mut app, &ctx, note(0, "more", (100, 200), &[]));
        let nodes = after(&mut app, &ctx, WIDE, vec![]);
        let nodes = click_at(&mut app, &ctx, find(&nodes, "More ways to save"));
        assert!(!find(&nodes, AGENTS).on, "the same tick");
        let nodes = click_at(&mut app, &ctx, find(&nodes, AGENTS));
        assert!(find(&nodes, AGENTS).on, "and the menu stays");
    }

    let dir = tempfile::tempdir().unwrap();
    let mut app = showing(&ctx, &with(dir.path(), mine));
    let nodes = sent(&mut app, &ctx);
    assert!(!nodes.iter().any(|n| n.label == AGENTS), "none of theirs");
}

pub(super) const INCLUDE: &str = "include = [\"identify-swd.agent.jsonl\"]\n";

/// What an agent's file says with the notes `ids`, for identify-swd.
pub(super) fn agents(ids: &[&str]) -> String {
    let line = |id: &&str| format!("{{\"id\":\"{id}\",\"start\":7}}");
    let id = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697";
    let lines: Vec<String> = ids.iter().map(line).collect();
    generator_file("agent", None, id.parse().unwrap(), &lines)
}

/// Clicks `on` in a window `WIDE`, and what shows then.
pub(super) fn click_at(app: &mut App, ctx: &Context, on: &Node) -> Vec<Node> {
    after(app, ctx, WIDE, crate::testing::click(on.rect.center()))
}

/// The file can't be saved while a note is being written, and that is said in its line.
#[test]
fn send_says_why_the_file_cant_be_saved() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &fixture(SWD));
    writing(&mut app, &ctx);
    let types = vec![vec![egui::Event::Text("Mine".into())]];
    after(&mut app, &ctx, WIDE, types);
    let nodes = sent(&mut app, &ctx);
    assert!(find(&nodes, SAVE).off);
    let why = "Add the note you're writing first, or drop it";
    assert!(lines(&nodes).contains(&why), "{:?}", lines(&nodes));
}

/// A recording read by its address has a link to the window, which is copied, and that is said for
/// two seconds. What the reader has changed it doesn't have, which is said too.
#[test]
fn a_link_is_copied_and_says_what_it_leaves_out() {
    let ctx = desktop_context();
    let server = site(vec![(SWD.into(), fixture_bytes(SWD))]);
    let source = PathBuf::from(server.url(&format!("/f/{SWD}")));
    let mut app = app(None);
    (app.tab).open_given(&mut app.shared, &ctx, source, None, OpenAt::default());
    super::converting::settled(&mut app, &ctx, "the recording");
    app.tab
        .capture
        .as_mut()
        .unwrap()
        .set_window(377_100_000..377_135_000);
    let nodes = sent(&mut app, &ctx);
    let src = server.url("/f/").replace(':', "%3A").replace('/', "%2F");
    let to = format!(
        "{}?src={src}{SWD}&window=377100000+377135000",
        escapement_tickwave_viewing::page::OPEN_PAGE
    );
    assert!(lines(&nodes).contains(&&*to), "{:?}", lines(&nodes));
    let lacks = |nodes: &[Node], what: &str| {
        let says = format!("Your {what} don't go along");
        lines(nodes).contains(&&*says)
    };
    assert!(!lacks(&nodes, "notes") && !lacks(&nodes, "decoders"));

    let (nodes, copied) = pressed(&mut app, &ctx, "Copy the link");
    assert_eq!(copied, [to]);
    assert!(nodes.iter().any(|n| n.label == "Copied"));
    let wide = find(&nodes, "Copied").rect;
    let nodes = after(&mut app, &ctx, WIDE, vec![vec![]; 60]);
    assert!(nodes.iter().any(|n| n.label == "Copied"), "a second on");
    let nodes = after(&mut app, &ctx, WIDE, vec![vec![]; 80]);
    assert_eq!(find(&nodes, "Copy the link").rect, wide, "as wide");

    edit(&mut app, &ctx, note(0, "mine", (100, 200), &[]));
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    assert!(lacks(&nodes, "notes"), "{:?}", lines(&nodes));
}

/// Channels put in one row are in no file at the address, so the link leaves them out and says so; a
/// note, which it also does, is said before them.
#[test]
fn a_link_leaves_joined_rows_out() {
    let ctx = desktop_context();
    let name = "overlaid.tickwave";
    let server = site(vec![(name.into(), fixture_bytes(name))]);
    let source = PathBuf::from(server.url(&format!("/f/{name}")));
    let mut app = app(None);
    (app.tab).open_given(&mut app.shared, &ctx, source, None, OpenAt::default());
    super::converting::settled(&mut app, &ctx, "the recording");
    pressed(&mut app, &ctx, "V3");
    pressed(&mut app, &ctx, "Put it in one row with V5");
    until(&mut app, &ctx, "the change", |app| {
        (capture_of(app).document()).is_some_and(|d| d.idle() && d.changed())
    });
    let nodes = sent(&mut app, &ctx);
    assert!(
        lines(&nodes).contains(&"Your joined rows don't go along"),
        "{:?}",
        lines(&nodes)
    );
    edit(&mut app, &ctx, note(0, "mine", (100, 200), &[]));
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    assert!(
        lines(&nodes).contains(&"Your notes don't go along"),
        "{:?}",
        lines(&nodes)
    );
}

/// Saved with nothing added, the file is the one that came, byte for byte; with a note it has that,
/// and the recording shown stays as it was. The sheet goes either way, and Send has the focus.
#[test]
fn the_file_is_saved_with_what_goes_along() {
    let dir = copies(&[(SWD, SWD)]);
    let ctx = desktop_context();
    let recording = dir.path().join(SWD);
    let mut app = showing(&ctx, &recording);
    let save = |app: &mut App, name: &str| {
        let to = dir.path().join(name);
        crate::testing::set_save_to(&ctx, to.clone());
        sent(app, &ctx);
        let (nodes, _) = pressed(app, &ctx, SAVE);
        assert!(!nodes.iter().any(|n| n.label == SAVE), "shut");
        assert!(nodes.iter().find(is_send).unwrap().focused);
        run_until(app, &ctx, WIDE, "the copy", |app| {
            capture_of(app).document().unwrap().idle()
        });
        assert_eq!(capture_of(app).failure(), None);
        std::fs::read(to).unwrap()
    };
    let came = fixture_bytes(SWD);
    assert!(save(&mut app, "plain.tickwave") == came);
    edit(&mut app, &ctx, note(0, "mine", (100, 200), &[]));
    save(&mut app, "noted.tickwave");
    let copy = Capture::open(&ctx, dir.path().join("noted.tickwave"), None).unwrap();
    let hand = copy.viewer().recording(|r| {
        let files = r.bundled_sidecar(1 << 20).unwrap().unwrap().files;
        files.into_values().next().unwrap()
    });
    assert!(hand.contains("id = \"mine\""), "{hand}");
    assert!(std::fs::read(&recording).unwrap() == came);
    assert!(capture_of(&app).unsaved());

    edit(&mut app, &ctx, Op::Remove { index: 0 });
    assert!(save(&mut app, "again.tickwave") == came, "taken away again");
}

/// The window on screen goes to a page as markup, and to the browser through the command, which isn't
/// always there.
#[test]
fn the_window_goes_to_a_page() {
    let ctx = desktop_context();
    COMMAND.set(None);
    let mut app = showing(&ctx, &fixture(SWD));
    app.tab
        .capture
        .as_mut()
        .unwrap()
        .set_window(377_100_000..377_135_000);
    let nodes = sent(&mut app, &ctx);
    let browser = find(&nodes, "Open in the browser");
    assert!(browser.off && browser.says.contains("PATH"), "{browser:?}");
    let (_, copied) = pressed(&mut app, &ctx, "Copy for a page");
    let [page] = &copied[..] else {
        panic!("{copied:?}");
    };
    assert!(
        page.contains(SWD) && page.contains("window=\"377100000 377135000\""),
        "{page}"
    );

    COMMAND.set(Some("/nowhere/tickwave".into()));
    sent(&mut app, &ctx);
    pressed(&mut app, &ctx, "Open in the browser");
    app.tab.error = app.shared.poll_served().or(app.tab.error.take());
    let says = "Could not open the recording in the browser: ";
    assert!(app.tab.error.as_ref().is_some_and(|e| e.starts_with(says)));
}
