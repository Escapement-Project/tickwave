//! What the recording's name drops down: every entry of it and what it says of one that is off; the
//! keys that do the same; and Keys and About.

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};

use super::adding::showing;
use super::carrying::{edit, note};
use super::converting::{data, settled};
use super::merging::merging;
use super::saving::saved;
use super::*;
use crate::annotation_edit::NOTHING_TO_SAVE;
use crate::testing::{Node, WINDOWS, nodes_of};

pub(super) const WIDE: egui::Vec2 = egui::vec2(1280.0, 800.0);
/// The least the window can be.
pub(super) const LEAST: egui::Vec2 = egui::vec2(480.0, 320.0);

/// What a frame of `events` shows in a window `size` points, the app's logic run first.
pub(super) fn sent(
    app: &mut App,
    ctx: &Context,
    size: egui::Vec2,
    events: Vec<Event>,
) -> Vec<Node> {
    let out = drawn(app, ctx, size, events);
    let nodes = nodes_of(&out);
    out.drop_without_applying_deltas();
    nodes
}

pub(super) fn drawn(
    app: &mut App,
    ctx: &Context,
    size: egui::Vec2,
    events: Vec<Event>,
) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let mut eframe = eframe::Frame::_new_kittest();
    crate::testing::as_frame(|| {
        ctx.run_ui(input, |ui| {
            eframe::App::logic(app, ui.ctx(), &mut eframe);
            eframe::App::ui(app, ui, &mut eframe)
        })
    })
}

/// What shows once `events` have been taken in, a frame each: what drops down is measured before it
/// shows.
pub(super) fn after(
    app: &mut App,
    ctx: &Context,
    size: egui::Vec2,
    events: Vec<Vec<Event>>,
) -> Vec<Node> {
    for events in events {
        sent(app, ctx, size, events);
    }
    for _ in 0..3 {
        sent(app, ctx, size, vec![]);
    }
    sent(app, ctx, size, vec![])
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

/// A key pressed and let go: pressed again without that, egui calls it held.
pub(super) fn tapped(letter: Key, modifiers: Modifiers) -> Vec<Event> {
    let mut up = key(letter, modifiers);
    if let Event::Key { pressed, .. } = &mut up {
        *pressed = false;
    }
    vec![key(letter, modifiers), up]
}

/// The entry, or the control, whose words start so.
pub(super) fn find<'a>(nodes: &'a [Node], words: &str) -> &'a Node {
    (nodes.iter().find(|n| n.label.starts_with(words)))
        .unwrap_or_else(|| panic!("{words} in {:?}", labels(nodes)))
}

pub(super) fn labels(nodes: &[Node]) -> Vec<&str> {
    nodes.iter().map(|n| &*n.label).collect()
}

pub(super) fn focused(nodes: &[Node]) -> &str {
    nodes.iter().find(|n| n.focused).map_or("", |n| &n.label)
}

/// Clicks the name of the recording `app` shows, in a window `size` points, and what shows then.
fn dropped(app: &mut App, ctx: &Context, size: egui::Vec2) -> Vec<Node> {
    let nodes = after(app, ctx, size, vec![]);
    let file = app.tab.capture.as_ref().unwrap().name();
    let name = file.strip_suffix(".tickwave").unwrap_or(&file);
    let name = |n: &&Node| n.label == name && n.role == Role::Button && n.rect.top() > 40.0;
    let at = nodes.iter().find(name).unwrap().rect.center();
    after(app, ctx, size, crate::testing::click(at))
}

/// What can be done with a recording, a capture and a merge, in one order, each once; each that is off
/// says why under it.
#[test]
fn every_entry_stands_in_its_place_and_says_why_it_is_off() {
    let ctx = desktop_context();
    let mut shaped = app(None);
    dropping(&mut shaped, &ctx, &[data().join("saleae/swd50-cut")]);
    settled(&mut shaped, &ctx, "the conversion");
    let (_dir, merge) = merging(&ctx);
    let mut recording = showing(&ctx, &crate::testing::fixture("identify-swd.tickwave"));
    recording.tab.capture.as_mut().unwrap().read_notes(&ctx);
    noted(&mut recording, &ctx);
    let after_files = [
        "Add a recording to this one…",
        "Add a Logic 2 export to this one…",
        "Channels",
        "Reset the view to how it was saved",
        "Save a picture of this window…",
        "Export as VCD or sigrok…",
        "Keys",
        "Settings…",
        "Documentation",
        "About tickwave",
    ];
    let notes = [
        "Open another…",
        "Open annotations from a file…",
        "Save the notes and decoders on their own…",
        "Save a copy of the recording with the notes…",
    ];
    let taking = ["Open another…", "Take names and decoders from a recording…"];
    let unsaved = "Save it as a recording first";
    let of = [
        (
            recording,
            &notes[..],
            vec![("Reset the view", "Nothing differs from how it was saved")],
            "a recording",
        ),
        (
            shaped,
            &taking[..],
            vec![("Reset the view", unsaved), ("Export", unsaved)],
            "a capture",
        ),
        (
            merge,
            &taking[..1],
            vec![("Reset the view", unsaved), ("Export", unsaved)],
            "a merge",
        ),
    ];
    for (mut app, files, off, what) in of {
        let shut = after(&mut app, &ctx, SIZE, vec![]);
        let shut: Vec<_> = shut.iter().map(|n| (&n.label, n.rect)).collect();
        let mut nodes = dropped(&mut app, &ctx, SIZE);
        let sheet = nodes.iter().find(|n| n.role == Role::Dialog).unwrap().rect;
        let details = find(&nodes, "All details").rect.bottom();
        nodes.retain(|n| {
            [Role::Button, Role::Link].contains(&n.role)
                && sheet.contains_rect(n.rect)
                && !shut.contains(&(&n.label, n.rect))
                && n.rect.top() >= details
        });
        let words: Vec<&str> = files.iter().chain(&after_files).copied().collect();
        assert_eq!(labels(&nodes), words, "of {what}");
        let grey: Vec<(&str, &str)> = (nodes.iter())
            .filter(|n| n.off)
            .map(|n| (&*n.label, &*n.says))
            .collect();
        assert_eq!(grey.len(), off.len(), "of {what}: {grey:#?}");
        for (grey, off) in grey.iter().zip(off) {
            assert!(grey.0.starts_with(off.0) && grey.1 == off.1, "{grey:?}");
        }
    }
}

/// Where the view alone has changed, the sheet saves how the recording opens; with the notes changed
/// Save is there for both.
#[test]
fn how_it_opens_is_saved_from_the_sheet() {
    let words = "Save how it opens";
    let has = |nodes: &[Node]| labels(nodes).contains(&words);
    let dir = copies(&[("identify-swd.tickwave", "identify-swd.tickwave")]);
    let ctx = desktop_context();
    let mut app = showing(&ctx, &dir.path().join("identify-swd.tickwave"));
    assert!(!has(&dropped(&mut app, &ctx, SIZE)), "it opens so");
    app.tab.capture.as_mut().unwrap().set_window(2_000..50_000);
    let nodes = after(&mut app, &ctx, SIZE, vec![]);
    let save = find(&nodes, words).rect.center();
    after(&mut app, &ctx, SIZE, crate::testing::click(save));
    until(&mut app, &ctx, "the save", |app| {
        capture_of(app).to_save() == Err(NOTHING_TO_SAVE)
    });
    let again = Capture::open(&ctx, dir.path().join("identify-swd.tickwave"), None).unwrap();
    assert_eq!(again.window(), Some(2_000..50_000));
    app.tab.capture.as_mut().unwrap().set_window(3_000..50_000);
    edit(&mut app, &ctx, note(0, "a-note", (100, 200), &[]));
    assert!(!has(&dropped(&mut app, &ctx, SIZE)), "Save does it");
}

/// Frames until the notes of the recording `app` shows are read.
fn noted(app: &mut App, ctx: &Context) {
    until(app, ctx, "the notes", |app| {
        app.tab.capture.as_ref().unwrap().document().is_some()
    });
}

/// What saves a recording's notes elsewhere needs them read, and the sheet has them read as it opens,
/// whatever else is open: the entries come on in it.
#[test]
fn the_sheet_has_the_notes_read() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &crate::testing::fixture("identify-swd.tickwave"));
    let saves = [
        "Save the notes and decoders on their own…",
        "Save a copy of the recording with the notes…",
    ];
    let capture = app.tab.capture.as_ref().unwrap();
    assert!(capture.document().is_none() && capture.off(Offer::CopyNotes).is_some());
    dropped(&mut app, &ctx, SIZE);
    noted(&mut app, &ctx);
    let nodes = after(&mut app, &ctx, SIZE, vec![]);
    for save in saves {
        assert!(!find(&nodes, save).off, "{save}");
    }
}

/// In a window as small as it can be, every entry comes into sight as Tab goes to it.
#[test]
fn a_sheet_taller_than_the_window_scrolls() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &crate::testing::fixture("identify-swd.tickwave"));
    dropped(&mut app, &ctx, LEAST);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, LEAST);
    let mut went = Vec::new();
    while went.last().is_none_or(|l| l != "About tickwave") {
        assert!(went.len() < 20, "{went:?}");
        let tab = vec![tapped(Key::Tab, Modifiers::NONE)];
        after(&mut app, &ctx, LEAST, tab);
        let nodes = after(&mut app, &ctx, LEAST, vec![vec![]; 30]);
        let on = nodes.iter().find(|n| n.focused).unwrap();
        assert!(
            screen.contains_rect(on.rect),
            "{} at {:?}",
            on.label,
            on.rect
        );
        went.push(on.label.clone());
    }
    for entry in ["Open another…", "Channels", "Settings…"] {
        assert!(went.iter().any(|l| l == entry), "{entry} in {went:?}");
    }
}

/// Save stands at the foot's end while the notes have changes, and Discard changes… before it.
/// Nothing else in the window moves as they come and go, however the foot wraps, what it says last
/// of all; nor does anything as the sheet drops down.
#[test]
fn nothing_moves_as_save_comes_and_goes() {
    let dir = copies(&[("identify-swd.tickwave", "identify-swd.tickwave")]);
    let ctx = desktop_context();
    let mut app = showing(&ctx, &dir.path().join("identify-swd.tickwave"));
    edit(&mut app, &ctx, note(0, "a-note", (100, 200), &[]));
    let long = "A line the toolbar cuts short, as there are more words in it than it has room for.";
    let sizes = (0..=20).map(|k| egui::vec2(480.0 + 40.0 * k as f32, 500.0));
    let sizes: Vec<_> = sizes.chain([LEAST]).collect();
    // What shows at each size, but for Save and Discard, and where.
    let shown = |app: &mut App, saves: bool| -> Vec<Vec<(String, egui::Rect)>> {
        let each = |&size: &egui::Vec2| {
            app.tab.error = Some(long.into());
            let mut nodes = after(app, &ctx, size, vec![]);
            let save = nodes.iter().position(|n| n.label == "Save");
            let save = save.map(|k| nodes.remove(k).rect.right());
            assert_eq!(save, saves.then_some(size.x - 12.0), "Save's end, {size}");
            let had = nodes.len();
            nodes.retain(|n| !n.label.starts_with("Discard"));
            assert_eq!(had - nodes.len(), usize::from(saves), "Discard, {size}");
            let mut said: Vec<_> = (nodes.into_iter())
                .filter(|n| n.role != Role::TextRun)
                .map(|n| (n.label.replace(", not saved", "") + &n.value, n.rect))
                .filter(|(words, _)| !words.is_empty())
                .collect();
            said.sort_by(|a, b| (&a.0, a.1.top()).partial_cmp(&(&b.0, b.1.top())).unwrap());
            said
        };
        sizes.iter().map(each).collect()
    };
    let changed = shown(&mut app, true);
    after(&mut app, &ctx, WIDE, vec![tapped(Key::S, CTRL)]);
    run_until(&mut app, &ctx, SIZE, "the save", |app| {
        !capture_of(app).unsaved()
    });
    let saved = shown(&mut app, false);
    for ((changed, saved), size) in changed.iter().zip(&saved).zip(&sizes) {
        assert_eq!(changed, saved, "{size}");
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

fn capture_of(app: &App) -> &Capture {
    app.tab.capture.as_ref().unwrap()
}

/// Ctrl+S saves whichever there is to save: the notes, or the capture shaped. While a note is being
/// written it says to add that first.
#[test]
fn the_save_key_saves_what_there_is_to_save() {
    let save = || vec![tapped(Key::S, CTRL)];
    let (_dir, ctx, mut app) = shown(true);
    write_a_note(&mut app, &ctx);
    after(&mut app, &ctx, WIDE, save());
    let says = "Add the note you're writing first, or drop it";
    assert_eq!(app.tab.error.as_deref(), Some(says));
    assert!(capture_of(&app).unsaved() && capture_of(&app).unfinished());
    press(&mut app, &ctx, "Add the note");
    run_until(&mut app, &ctx, SIZE, "the note added", |app| {
        !capture_of(app).editing()
    });
    after(&mut app, &ctx, WIDE, save());
    run_until(&mut app, &ctx, WIDE, "the save", |app| {
        !capture_of(app).unsaved()
    });
    assert_eq!(app.tab.error, None);

    let to = tempfile::tempdir().unwrap();
    let to = to.path().join("saved.tickwave");
    let (ctx, mut app) = super::carrying::shaped(&data().join("saleae/swd50-cut"), &to);
    after(&mut app, &ctx, WIDE, save());
    saved(&mut app, &ctx);
    assert!(to.exists());
}

/// The foot says where a copy of the notes went, or why it didn't.
#[test]
fn the_foot_says_what_became_of_a_copy() {
    let (dir, ctx, mut app) = shown(true);
    let to = dir.path().join("copy.tickwave");
    let gone = dir.path().join("no such folder").join("copy.tickwave");
    for (to, says) in [(&to, "Saved "), (&gone, "")] {
        crate::testing::set_save_to(&ctx, to.clone());
        let entry = "Save a copy of the recording with the notes…";
        in_sheet(&mut app, &ctx, entry);
        run_until(&mut app, &ctx, SIZE, "the copy", |app| {
            capture_of(app).document().unwrap().idle()
        });
        let failed = capture_of(&app).failure();
        assert_eq!(failed.is_none(), to.exists(), "{failed:?}");
        let said = quiet(&mut app, &ctx);
        let name = to.display().to_string();
        let line = failed.unwrap_or(format!("{says}{name}"));
        assert!(said.iter().any(|(l, _)| *l == line), "{line} in {said:?}");
    }
}

/// A to B is saved with its notes, unsaved ones too, by a right click between them, and the one shown
/// stays. The foot says where it went.
#[test]
fn a_to_b_is_saved_as_a_recording() {
    let (dir, ctx, mut app) = shown(true);
    let capture = app.tab.capture.as_mut().unwrap();
    // The note is somewhere about the middle, as the plot lies in the window.
    capture.place_cursors([100_000_000, 400_000_000]);
    let to = dir.path().join("part.tickwave");
    crate::testing::set_save_to(&ctx, to.clone());
    let nodes = quiet(&mut app, &ctx);
    let plot = nodes.iter().find(|(l, _)| l.starts_with("Plot.")).unwrap();
    for events in crate::testing::right_click(plot.1.center()) {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    quiet(&mut app, &ctx);
    press(&mut app, &ctx, "Save A to B as a recording…");
    run_until(&mut app, &ctx, SIZE, "the stretch", |app| {
        capture_of(app).document().unwrap().idle()
    });
    assert_eq!(capture_of(&app).failure(), None);
    let said = quiet(&mut app, &ctx);
    let line = format!("Saved {}, with 1 annotation", to.display());
    assert!(said.iter().any(|(l, _)| *l == line), "{line} in {said:?}");
    let shown = capture_of(&app).source.path();
    assert_eq!(shown, dir.path().join("identify-swd.tickwave"));
    let part = std::fs::File::open(to).unwrap();
    let part = crate::annotation_bundle::footer(&part).unwrap();
    assert_eq!(part.header.length, 300_000_000);
}

/// The scissors beside the cursors do the same, though nothing has had the notes read.
#[test]
fn the_scissors_save_a_to_b_as_a_recording() {
    let (dir, ctx, mut app) = shown(false);
    let to = dir.path().join("scissors.tickwave");
    crate::testing::set_save_to(&ctx, to.clone());
    let capture = app.tab.capture.as_mut().unwrap();
    capture.place_cursors([10_000_000, 400_000_000]);
    let words = "Save A to B as a recording…";
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let scissors = loop {
        let nodes = after(&mut app, &ctx, WIDE, vec![vec![]; 3]);
        let scissors = find(&nodes, words);
        if !scissors.off {
            break scissors.rect.center();
        }
        assert!(std::time::Instant::now() < deadline, "off");
    };
    after(&mut app, &ctx, WIDE, crate::testing::click(scissors));
    run_until(&mut app, &ctx, SIZE, "the stretch", |app| {
        capture_of(app).document().unwrap().idle() && to.exists()
    });
    let part = std::fs::File::open(to).unwrap();
    let part = crate::annotation_bundle::footer(&part).unwrap();
    assert_eq!(part.header.length, 390_000_000);
}

/// Ctrl+N starts one, however long the key is held.
#[test]
fn a_new_window_opens_once_a_press() {
    let ctx = desktop_context();
    let mut app = app(None);
    let was = WINDOWS.get();
    let mut held = key(Key::N, CTRL);
    after(&mut app, &ctx, WIDE, vec![vec![held.clone()]]);
    if let Event::Key { repeat, .. } = &mut held {
        *repeat = true;
    }
    after(&mut app, &ctx, WIDE, vec![vec![held]; 5]);
    assert_eq!(WINDOWS.get(), was + 1);
}

/// Ctrl+Q, whatever is typed in, asks the window to close, which asks first where that loses
/// something. Ctrl+W drops no word of what is typed, and leaves the tab that the form is over.
#[test]
fn closing_goes_the_windows_own_way() {
    let ctx = desktop_context();
    let mut app = app(None);
    after(&mut app, &ctx, SIZE, vec![vec![key(Key::L, CTRL)]]);
    let typed = vec![Event::Text("some words".into())];
    frame(&mut app, &ctx, typed, false, None).drop_without_applying_deltas();
    let out = frame(&mut app, &ctx, vec![key(Key::W, CTRL)], false, None);
    assert!(!commands(out).contains(&egui::ViewportCommand::Close));
    let out = frame(&mut app, &ctx, vec![key(Key::Q, CTRL)], false, None);
    assert!(commands(out).contains(&egui::ViewportCommand::Close));
    assert_eq!(app.shared.address.as_ref().unwrap().recording, "some words");
}

/// F1, or the sheet's Keys, opens every key by place, with what each does, over what is there, and shuts
/// it: the focus goes to it, and back where it was. A dialog open keeps it shut.
#[test]
fn every_key_is_listed_by_place() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &crate::testing::fixture("identify-swd.tickwave"));
    let f1 = || vec![tapped(Key::F1, Modifiers::NONE)];
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let plot = find(&nodes, "Plot.").rect;
    after(&mut app, &ctx, WIDE, crate::testing::click(plot.center()));
    let open = after(&mut app, &ctx, WIDE, f1());
    assert_eq!(focused(&open), "Every key");
    assert_eq!(find(&open, "Plot.").rect, plot, "nothing moves");
    let said: Vec<&str> = open.iter().map(|n| &*n.value).collect();
    for words in ["Anywhere", "Ctrl+O", "open files", "The plot", "← →"] {
        assert!(said.contains(&words), "{words} in {said:?}");
    }
    let shut = after(&mut app, &ctx, WIDE, f1());
    assert!(!labels(&shut).contains(&"Every key"));
    assert!(focused(&shut).starts_with("Plot."), "{}", focused(&shut));
    in_sheet(&mut app, &ctx, "Keys");
    let open = after(&mut app, &ctx, WIDE, vec![]);
    assert!(!labels(&open).contains(&"All details"), "the sheet is shut");
    let cross = find(&open, "Close window").rect.center();
    let shut = after(&mut app, &ctx, WIDE, crate::testing::click(cross));
    assert!(!labels(&shut).contains(&"Every key"));

    let all = |app: &mut App, size: egui::Vec2| {
        let mut seen = std::collections::BTreeSet::new();
        let mut events = f1();
        for _ in 0..60 {
            let nodes = after(app, &ctx, size, events);
            let window = find(&nodes, "Every key").rect;
            assert!(window.right() <= size.x && window.bottom() <= size.y);
            let shown = nodes.iter().filter(|n| window.contains_rect(n.rect));
            seen.extend(shown.map(|n| n.value.clone()));
            // Up again by a line: one of two lines can be across the pages' edge.
            let next = [Key::PageDown, Key::ArrowUp];
            events = next.map(|key| tapped(key, Modifiers::NONE)).into();
        }
        seen
    };
    let seen = all(&mut app, LEAST);
    for line in (crate::keys::APP.0.iter()).chain(crate::keys::VIEWS.0) {
        assert!(seen.contains(line.does), "{:?} in {seen:?}", line.does);
        assert!(seen.contains(line.place.0) && seen.contains(&line.text(&ctx)));
    }
    let escape = vec![tapped(Key::Escape, Modifiers::NONE)];
    let shut = after(&mut app, &ctx, LEAST, escape);
    assert!(!labels(&shut).contains(&"Every key"));

    after(&mut app, &ctx, WIDE, vec![vec![key(Key::L, CTRL)]]);
    let asked = after(&mut app, &ctx, WIDE, f1());
    assert!(!labels(&asked).contains(&"Every key"));
}

/// About says the version and shows each licence of what is in the program: the crates', which a
/// program from source hasn't, and the fonts'. Keys in its place, and About again shuts it.
#[test]
fn about_shows_the_version_and_the_licences() {
    let ctx = desktop_context();
    let mut app = showing(&ctx, &crate::testing::fixture("identify-swd.tickwave"));
    let said = |nodes: &[Node], words: &str| nodes.iter().any(|n| n.value.contains(words));
    in_sheet(&mut app, &ctx, "About tickwave");
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    assert!(said(&nodes, concat!("Version ", env!("CARGO_PKG_VERSION"))));
    assert!(said(&nodes, "isn't beside this program"));
    let licence = nodes.iter().find(|n| n.role == Role::ComboBox).unwrap();
    after(
        &mut app,
        &ctx,
        WIDE,
        crate::testing::click(licence.rect.center()),
    );
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let font = find(&nodes, "Hanken Grotesk").rect.center();
    let nodes = after(&mut app, &ctx, WIDE, crate::testing::click(font));
    assert!(said(&nodes, "Copyright") && said(&nodes, "Hanken"));
    let nodes = after(&mut app, &ctx, WIDE, vec![tapped(Key::F1, Modifiers::NONE)]);
    find(&nodes, "Every key");
    assert!(!labels(&nodes).contains(&"The licence"));
    in_sheet(&mut app, &ctx, "About tickwave");
    let nodes = after(&mut app, &ctx, SIZE, vec![]);
    find(&nodes, "The licence");
    press_name(&mut app, &ctx);
    // The window goes by the link's name.
    let nodes = after(&mut app, &ctx, SIZE, vec![]);
    let link = |n: &&Node| n.role == Role::Link && n.label == "About tickwave";
    let link = nodes.iter().find(link).unwrap().rect.center();
    let nodes = after(&mut app, &ctx, SIZE, crate::testing::click(link));
    assert!(!labels(&nodes).contains(&"The licence"));
}

/// The documentation opens in the reader's browser, from a tab with nothing open too.
#[test]
fn the_documentation_opens_in_the_browser() {
    let ctx = desktop_context();
    let mut recording = showing(&ctx, &crate::testing::fixture("identify-swd.tickwave"));
    dropped(&mut recording, &ctx, SIZE);
    for mut app in [app(None), recording] {
        let nodes = after(&mut app, &ctx, SIZE, vec![]);
        let at = find(&nodes, "Documentation").rect.center();
        let mut asked = Vec::new();
        for events in crate::testing::click(at) {
            let out = frame(&mut app, &ctx, events, false, None);
            let opens = |c: &egui::OutputCommand| matches!(c, egui::OutputCommand::OpenUrl(_));
            asked.extend(
                out.platform_output
                    .commands
                    .iter()
                    .filter(|c| opens(c))
                    .cloned(),
            );
            out.drop_without_applying_deltas();
        }
        let page = egui::OpenUrl::new_tab(crate::help::DOCUMENTATION);
        assert_eq!(asked, [egui::OutputCommand::OpenUrl(page)]);
    }
}
