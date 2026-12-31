//! The menu of what is right-clicked, or has the focus as a menu's key is pressed.

use super::*;
use crate::browser::Way;
use crate::capture::right_click::On;

/// identify-swd in a window 1600 points wide, inside the transfer of its first read, SWD decoded,
/// with a note there on SWCLK alone.
pub(super) fn decoded() -> (tempfile::TempDir, Scene) {
    let dir = tempfile::tempdir().unwrap();
    let sidecar = dir.path().join("swd.annotations.toml");
    let hand = format!(
        "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{CONTENT}\"\n\n\
         [[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
         inputs = {{ SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }}\n\n\
         [[annotation]]\nid = \"ack\"\nstart = 377110000\nend = 377118000\n\
         channels = [\"SWCLK\"]\nlabel = \"The <ack> & what follows\"\n"
    );
    fs::write(&sidecar, hand).unwrap();
    let recording = fixture("identify-swd.tickwave");
    let mut scene = Scene::open(recording, Some(sidecar), egui::vec2(1600.0, 900.0));
    scene.state.window = Window::At(377_100_000..377_135_000);
    scene.catalogued();
    scene.quiet();
    (dir, scene)
}

impl Scene {
    /// Whole frames until the view and the decode have answered, the cursors have the edges they
    /// went to, and the notes' document has what changed.
    pub(super) fn quiet(&mut self) {
        let placed = |s: &Self| s.cursors.ticks() == s.cursors.resolved_ticks();
        for _ in 0..3 {
            self.until("the decode", |s| {
                !s.viewer_busy() && !s.notes_busy() && placed(s)
            });
            self.whole(vec![]);
        }
    }

    /// The menu that `opens` opens, from the top: its entries' words, each no-break space a space,
    /// where they are, and whether they're off.
    fn menu(&mut self, opens: impl FnOnce(&mut Self)) -> Vec<(String, egui::Rect, bool)> {
        self.menu_with(None, opens)
    }

    /// `menu`, once it has `entry`: which edge a row's is of is looked up after it opens.
    fn menu_with(
        &mut self,
        entry: Option<&str>,
        opens: impl FnOnce(&mut Self),
    ) -> Vec<(String, egui::Rect, bool)> {
        self.whole(vec![]);
        let was = self.seen().0;
        opens(self);
        let t = Instant::now();
        loop {
            // The first frame measures it, the next places it.
            self.whole(vec![]);
            let nodes = self.seen().0;
            let area = |m: &egui::Memory| m.area_rect(egui::Id::unique("right click"));
            let area = self.ctx.memory(area).expect("a menu");
            let mut menu: Vec<_> = (nodes.into_iter())
                .filter(|n| n.role != egui::accesskit::Role::TextRun && area.contains_rect(n.rect))
                .map(|n| (says(&n), n.rect, n.off))
                .filter(|(w, r, _)| {
                    !w.is_empty() && !was.iter().any(|n| says(n) == *w && n.rect == *r)
                })
                .collect();
            menu.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
            if entry.is_none_or(|entry| menu.iter().any(|(w, ..)| w == entry)) {
                return menu;
            }
            assert!(t.elapsed() < HANGS, "{entry:?} in {menu:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    pub(super) fn right_clicked(&mut self, at: egui::Pos2) -> Vec<(String, egui::Rect, bool)> {
        self.menu(|s| s.click_right(at))
    }

    fn right_clicked_with(
        &mut self,
        at: egui::Pos2,
        entry: &str,
    ) -> Vec<(String, egui::Rect, bool)> {
        self.menu_with(Some(entry), |s| s.click_right(at))
    }

    fn click_right(&mut self, at: egui::Pos2) {
        for events in testing::right_click(at) {
            self.whole(events);
        }
    }

    /// The menu of note `id`, as its row in the list of notes asks for it.
    fn asked(&mut self, id: &str) -> Vec<(String, egui::Rect, bool)> {
        let on = On::Note(id.into());
        self.menu(|s| {
            s.right_click.ask(egui::pos2(300.0, 300.0), on);
            s.whole(vec![]);
        })
    }

    /// Where the plot's middle is across, and the track of `decoder` down.
    pub(super) fn on_track(&mut self, decoder: &str) -> egui::Pos2 {
        let nodes = self.seen().0;
        let plot = (nodes.iter())
            .find(|n| n.label.starts_with("Plot."))
            .unwrap();
        let button = egui::accesskit::Role::Button;
        let name = (nodes.iter())
            .filter(|n| plot.rect.x_range().contains(n.rect.left()))
            .find(|n| n.role == button && n.label == decoder)
            .unwrap_or_else(|| panic!("{decoder}"));
        egui::pos2(plot.rect.center().x, name.rect.center().y)
    }

    /// Where row `name`'s lane is down, and the middle of the plot across. The decoders are opened:
    /// shut, one stands for its wires.
    fn on_row(&mut self, name: &str) -> egui::Pos2 {
        let ids = self.decoding.running().analyses.into_iter().map(|a| a.id);
        self.decoding.open(Some(ids.collect()));
        let nodes = self.whole(vec![]);
        let plot = (nodes.iter())
            .find(|(l, _)| l.starts_with("Plot."))
            .unwrap()
            .1;
        egui::pos2(
            plot.center().x,
            at(&nodes, &format!("Height of {name}")).top() - 6.0,
        )
    }

    /// Chooses the entry `label` of the menu open, and what that copied.
    pub(super) fn chosen(
        &mut self,
        menu: &[(String, egui::Rect, bool)],
        label: &str,
    ) -> Vec<String> {
        let (_, rect, off) = (menu.iter())
            .find(|(l, ..)| l == label)
            .unwrap_or_else(|| panic!("{label} in {menu:?}"));
        assert!(!off, "{label}");
        let mut copied = Vec::new();
        for events in click(rect.center()) {
            let out = self.whole_output(events);
            copied.extend(copy_texts(&out));
            out.drop_without_applying_deltas();
        }
        copied
    }

    /// Where the card of what is selected names the note "ack".
    fn note_on_the_card(&mut self) -> Option<egui::Pos2> {
        let nodes = self.seen().0;
        let shelf = (nodes.iter().find(|n| n.label == "Height of the shelf")).expect("a shelf");
        let mut below = nodes.iter().filter(|n| n.rect.top() > shelf.rect.bottom());
        let note = below.find(|n| n.label == "The <ack> & what follows");
        note.map(|n| n.rect.center())
    }

    /// Shuts the shelf, which lies over the rows.
    pub(super) fn shuts(&mut self) {
        self.press("Shut what's selected");
        self.quiet();
        assert!(!self.shelf.shows());
    }
}

/// What a control reads: a field what it holds, a button its words.
pub(super) fn says(n: &Node) -> String {
    match n.label.is_empty() || n.role == egui::accesskit::Role::TextInput {
        true => n.value.clone(),
        false => n.label.clone(),
    }
}

pub(super) fn words(menu: &[(String, egui::Rect, bool)]) -> Vec<&str> {
    menu.iter().map(|(l, ..)| l.as_str()).collect()
}

/// What an item's menu has once the items of its kind are counted.
const ONCE_COUNTED: &str = "Lay every SWD transfer over the others";

/// A decoded item's menu, on its track and on its row in the list, copies what its box says and its
/// citation, whatever the window shows of it.
#[test]
fn a_decoded_items_menu_copies_its_value_and_citation() {
    let (_dir, mut scene) = decoded();
    let on = scene.on_track("SWD");
    let menu = scene.right_clicked_with(on, ONCE_COUNTED);
    let value = "Read DP 0x00: OK, 0x6BA02477";
    let entries = [
        value,
        "Copy its value",
        "Copy its citation",
        "Copy as text",
        "Zoom to it",
        "Note this…",
        ONCE_COUNTED,
        "Copy for a page",
    ];
    assert_eq!(words(&menu), entries);
    assert_eq!(scene.chosen(&menu, "Copy its value"), [value]);
    let menu = scene.right_clicked(on);
    let citation = "wire/transfer/377095057";
    assert_eq!(scene.chosen(&menu, "Copy its citation"), [citation]);
    let shown = scene.state.window.clone();
    scene.shelf.open(Some(List::Decoder("wire".into())));
    scene.quiet();
    let row = scene.row_that_says(value);
    let menu = scene.right_clicked(row.rect.center());
    assert_eq!(words(&menu), entries);
    assert_eq!(scene.chosen(&menu, "Copy its citation"), [citation]);
    assert_eq!(scene.state.window, shown);
}

/// The heading of an item's card has the item's menu, with what the card says as text and the zoom
/// to its ends. Measure on the card puts A and B there, and pressed again takes them away; Note
/// starts one about it.
#[test]
fn a_card_has_its_items_menu_and_puts_the_cursors_on_its_ends() {
    let (_dir, mut scene) = decoded();
    let on = scene.on_track("SWD");
    let menu = scene.right_clicked_with(on, ONCE_COUNTED);
    let of_its_box = words(&menu).join("\n");
    scene.whole(vec![pressed(egui::Key::Escape)]);
    scene.click(on);
    scene.quiet();
    let on_card = |scene: &mut Scene, role, starts: &str| {
        let nodes = scene.seen().0;
        let mut of = nodes.iter().filter(|n| n.role == role);
        let node = of.find(|n| n.label.starts_with(starts));
        node.unwrap_or_else(|| panic!("{starts}")).rect.center()
    };
    use egui::accesskit::Role;
    let at = on_card(&mut scene, Role::Heading, "Read DP");
    let menu = scene.right_clicked(at);
    assert_eq!(words(&menu).join("\n"), of_its_box);
    let text = scene.chosen(&menu, "Copy as text").join("");
    for said in ["Read DP 0x00: OK, 0x6BA02477", "377.094557", "0xA5"] {
        assert!(text.contains(said), "{said} in {text}");
    }
    let menu = scene.right_clicked(at);
    scene.chosen(&menu, "Zoom to it");
    let ends = 377_094_557..377_140_560;
    let zoomed = |s: &Scene| matches!(&s.state.window, Window::At(w) if w.start <= ends.start && ends.end <= w.end);
    scene.until("zoomed to", zoomed);
    for cursors in [[Some(ends.start), Some(ends.end)], [None; 2]] {
        let measure = on_card(&mut scene, Role::Button, "Measure");
        scene.click(measure);
        assert_eq!(scene.cursors.resolved_ticks(), cursors);
    }
    scene.press("Note");
    scene.begun();
    assert_eq!(
        scene.cursors.resolved_ticks(),
        [Some(ends.start), Some(ends.end)]
    );
    assert!(scene.says("377.094557 ms to 377.140560 ms"));
}

/// The notes that start and end within an item are on its card, and a press opens one; the card of
/// the item after it has none of them.
#[test]
fn a_card_names_the_notes_on_its_item() {
    let (_dir, mut scene) = decoded();
    let on = scene.on_track("SWD");
    scene.click(on);
    scene.quiet();
    let note = scene.note_on_the_card().expect("its note");
    scene.press("Next transfer");
    scene.quiet();
    assert_eq!(scene.note_on_the_card(), None);
    scene.press("Previous transfer");
    scene.quiet();
    scene.click(note);
    scene.quiet();
    let selected = scene.navigating.navigation.selected_id();
    assert_eq!(selected.as_deref(), Some("ack"));
}

/// A card's arrows stand in one place whatever is counted between them, so a count that comes in
/// later moves neither.
#[test]
fn a_cards_arrows_stand_whatever_is_counted() {
    let (_dir, mut scene) = decoded();
    let next = |s: &mut Scene, of: &str| {
        let label = format!("Next {of}");
        let nodes = s.seen().0;
        let node = nodes.iter().find(|n| n.label == label);
        node.unwrap_or_else(|| panic!("{label}")).rect.x_range()
    };
    let on = scene.on_track("SWD");
    scene.click(on);
    scene.heard_until("its count", |said| said.contains(&"1 of 175".into()));
    let counted = next(&mut scene, "transfer");
    let note = scene.note_on_the_card().expect("its note");
    scene.click(note);
    scene.quiet();
    assert_eq!(next(&mut scene, "note"), counted);
}

/// Note this… on a decoded item reads the sidecar, then opens the form on a new note over the item,
/// on the channels its decoder reads. Between the cursors it is from A to B, on every channel.
#[test]
fn a_note_starts_from_a_decoded_item_or_from_a_to_b() {
    let (_dir, mut scene) = decoded();
    let on = scene.on_track("SWD");
    let menu = scene.right_clicked(on);
    scene.chosen(&menu, "Note this…");
    scene.begun();
    assert_eq!(scene.written(HERE).value, "");
    assert!(scene.says("377.094557 ms to 377.140560 ms"));
    scene.write_in_field(HERE, "The first read");
    scene.press("Add the note");
    scene.put_away();
    let text = scene
        .annotating
        .editing
        .document()
        .unwrap()
        .text()
        .to_owned();
    for line in [
        "start = \"377.094557 ms\"",
        "channels = [\"SWCLK\", \"SWDIO\"]",
        "label = \"The first read\"",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
    scene.shuts();
    scene.state.window = Window::At(377_100_000..377_135_000);
    scene.place_cursors([377_120_000, 377_130_000]);
    let on = scene.on_row("SWDIO") + egui::vec2(300.0, 0.0);
    let menu = scene.right_clicked(on);
    scene.chosen(&menu, "Note this…");
    scene.begun();
    assert!(scene.says("377.120000 ms to 377.130000 ms"));
    let form = scene.annotating.writing.as_ref().unwrap();
    assert_eq!(form.form.note().channels, [""; 0]);
}

/// Note this… over a form with something typed in it asks before it takes its place, and goes on to
/// the new one once that is dropped. As Note this… left it, there is nothing to ask about.
#[test]
fn a_note_starts_over_a_form_with_changes_once_they_are_dropped() {
    let (_dir, mut scene) = decoded();
    let on = scene.on_track("SWD");
    let menu = scene.right_clicked(on);
    scene.chosen(&menu, "Note this…");
    scene.begun();
    let again = |scene: &mut Scene| {
        let on = scene.on_track("SWD");
        let menu = scene.right_clicked(on);
        scene.chosen(&menu, "Note this…");
        scene.whole(vec![]);
        scene.whole(vec![]);
        scene.annotating.asking.is_some()
    };
    assert!(!again(&mut scene), "as it opened");
    scene.begun();
    scene.write_in_field(HERE, "typed");
    assert!(again(&mut scene));
    scene.press("Keep writing");
    assert_eq!(scene.written(HERE).value, "typed");
    assert!(again(&mut scene));
    scene.press("Drop it");
    scene.begun();
    assert_eq!(scene.written(HERE).value, "");
}

/// What the row of SWDIO has in its menu, where `on` lies nearest a fall of it.
const ON_SWDIO: [&str; 7] = [
    "SWDIO",
    "A row of how long each pulse lasts",
    "Lay every fall of SWDIO over the others",
    "Move up",
    "Move down",
    "Keep it at the top",
    "Hide it",
];

/// Between the cursors a right click has its menu, then the row's under it by the channel's name;
/// off it, the row's alone. On a note in it, the note's, whose place in the file is known by then:
/// the menu between them had the notes read.
#[test]
fn the_nearest_of_note_stretch_and_row_has_the_menu() {
    let (_dir, mut scene) = decoded();
    let on = scene.on_row("SWDIO");
    let menu = scene.right_clicked_with(on, ON_SWDIO[2]);
    assert_eq!(words(&menu), ON_SWDIO);
    scene.whole(vec![pressed(egui::Key::Escape)]);
    scene.place_cursors([377_105_000, 377_130_000]);
    let menu = scene.right_clicked(on);
    let of_the_stretch = [
        "A to B, 25.000 µs",
        "Zoom to it",
        "Note this…",
        "Copy for a page",
        "Save A to B as a recording…",
        "Open in the browser",
    ];
    assert_eq!(words(&menu), [&of_the_stretch[..], &ON_SWDIO].concat());
    scene.whole(vec![pressed(egui::Key::Escape)]);
    // The middle is at 377.1175 ms.
    scene.place_cursors([377_120_000, 377_130_000]);
    let menu = scene.right_clicked(on);
    assert_eq!(words(&menu), ON_SWDIO);
    scene.whole(vec![pressed(egui::Key::Escape)]);
    scene.place_cursors([377_105_000, 377_130_000]);
    let note = scene.drawn("The <ack>");
    scene.quiet();
    let menu = scene.right_clicked(note);
    assert_eq!(
        words(&menu),
        [
            "The <ack> & what follows",
            "Edit…",
            "Copy its id",
            "Move up in the file Alt+↑",
            "Move down in the file Alt+↓",
            "Copy for a page"
        ]
    );
    scene.whole(vec![pressed(egui::Key::Escape)]);
    let menu = scene.right_clicked(on);
    scene.chosen(&menu, "Zoom to it");
    let zoomed = Window::At(377_105_000 - 6_250..377_130_000 + 6_250);
    assert_eq!(scene.state.window, zoomed);
    let menu = scene.right_clicked(on);
    scene.chosen(&menu, "Hide it");
    assert!(
        !scene
            .rows
            .lanes
            .iter()
            .any(|&c| scene.channels[c].name == "SWDIO")
    );
}

/// A note's menu in the list of notes, by a right click and by either key of a menu, copies its
/// id and opens Edit on it. Neither picks it nor moves the window.
#[test]
fn a_notes_menu_opens_from_the_list_by_a_click_or_a_key() {
    let (_dir, mut scene) = decoded();
    scene.annotations();
    let shown = scene.state.window.clone();
    let on = scene.show_row("ack").rect;
    let menu = scene.right_clicked(on.center());
    let entries = [
        "The <ack> & what follows",
        "Edit…",
        "Copy its id",
        "Move up in the file Alt+↑",
        "Move down in the file Alt+↓",
        "Copy for a page",
    ];
    assert_eq!(words(&menu), entries);
    assert_eq!(scene.chosen(&menu, "Copy its id"), ["ack"]);
    let list = |n: &Node| n.role == egui::accesskit::Role::ListBox;
    let on_list = |s: &mut Scene| s.seen().0.iter().any(|n| n.focused && list(n));
    for _ in 0..60 {
        if on_list(&mut scene) {
            break;
        }
        scene.whole(vec![pressed(egui::Key::Tab)]);
    }
    assert!(on_list(&mut scene), "Tab goes to the list");
    let shift = egui::Modifiers::SHIFT;
    for key in [
        pressed(egui::Key::Menu),
        pressed_with(egui::Key::F10, shift),
    ] {
        let menu = scene.menu(|s| {
            s.whole(vec![key.clone()]);
        });
        assert_eq!(words(&menu), entries);
        // Beside its row, or over it where the window ends under it.
        let (top, bottom) = (menu[0].1.top(), menu.last().unwrap().1.bottom());
        assert!(
            top < on.bottom() + 12.0 && bottom > on.top(),
            "{menu:?} {on:?}"
        );
        let at = |s: &mut Scene| s.seen().0.into_iter().find(|n| n.focused).map(|n| n.label);
        assert_eq!(at(&mut scene).as_deref(), Some("Edit…"));
        // The same key shuts it, and the list has the focus again.
        scene.whole(vec![key]);
        scene.whole(vec![]);
        assert!(on_list(&mut scene));
    }
    assert_eq!((&scene.state.window, &scene.state.note), (&shown, &None));
    let menu = scene.right_clicked(on.center());
    scene.chosen(&menu, "Edit…");
    scene.begun();
    assert_eq!(scene.written(HERE).value, "The <ack> & what follows");
}

/// Copy for a page gives the note, and the item, with the sidecar's name and the words escaped. What
/// the sidecar doesn't hold as saved, a note added or a decoder set otherwise, a page wouldn't have:
/// it's off, until it is saved.
#[test]
fn a_page_is_given_what_is_saved() {
    let (_dir, mut scene) = decoded();
    let page = "Copy for a page";
    let item = |s: &mut Scene| {
        let on = s.on_track("SWD");
        s.right_clicked(on)
    };
    let off = |s: &mut Scene, menu: Vec<(String, egui::Rect, bool)>| {
        s.whole(vec![pressed(egui::Key::Escape)]);
        menu.iter().find(|(l, ..)| l == page).unwrap().2
    };
    let files = r#"src="identify-swd.tickwave" annotations="swd.annotations.toml""#;
    let read = format!(
        "<tickwave-ref {files} annotation=\"wire/transfer/377095057\">\
         Read DP 0x00: OK, 0x6BA02477</tickwave-ref>"
    );
    let on = scene.on_track("SWD");
    let menu = scene.right_clicked_with(on, ONCE_COUNTED);
    assert_eq!(scene.chosen(&menu, page), [read.as_str()]);
    let menu = scene.asked("ack");
    let note = format!(
        "<tickwave-ref {files} annotation=\"ack\">The &lt;ack&gt; &amp; what follows</tickwave-ref>"
    );
    assert_eq!(scene.chosen(&menu, page), [note]);
    // A stretch, with the rows shown.
    let lanes = std::mem::replace(&mut scene.rows.lanes, vec![1]);
    scene.quiet();
    scene.place_cursors([377_105_000, 377_130_000]);
    scene.quiet();
    let on = scene.on_row("SWDIO");
    let menu = scene.right_clicked(on);
    let view = format!(
        "<tickwave-view {files} window=\"377105000 377130000\" channels=\"SWDIO\"></tickwave-view>"
    );
    assert_eq!(scene.chosen(&menu, page), [view]);
    scene.rows.lanes = lanes;
    scene.cursors.clear();
    scene.quiet();

    let menu = item(&mut scene);
    scene.chosen(&menu, "Note this…");
    scene.begun();
    scene.write_in_field(HERE, "Added");
    scene.press("Add the note");
    scene.put_away();
    let added = "added";
    scene.quiet();
    let menu = scene.asked(added);
    assert!(off(&mut scene, menu), "added");
    let menu = scene.asked("ack");
    assert!(!off(&mut scene, menu), "as it was saved");
    let save = |s: &mut Scene| {
        s.press("Save");
        s.until("the save", |s| !s.unsaved());
    };
    save(&mut scene);
    let menu = scene.asked(added);
    assert!(!off(&mut scene, menu), "saved");

    scene.shelf.open(None);
    scene.press("SWD");
    scene.set("Turnaround cycles", "2");
    scene.until("the change", |s| {
        s.decoding.running() != s.decoding.saved_recipe()
    });
    scene.quiet();
    let menu = item(&mut scene);
    assert!(off(&mut scene, menu), "set otherwise");
    scene.shelf.open(Some(List::Notes));
    save(&mut scene);
    let menu = item(&mut scene);
    assert!(!off(&mut scene, menu), "saved");
}

/// Notes in the recording leave a page no sidecar to name, the editor open or not.
#[test]
fn a_page_is_given_no_sidecar_for_notes_in_the_recording() {
    if !generated("overlaid.bundle.tickwave") {
        return;
    }
    let bundle = fixture("overlaid.bundle.tickwave");
    let mut scene = Scene::open(bundle, None, egui::vec2(1600.0, 900.0));
    scene.catalogued();
    let markup = "<tickwave-ref src=\"overlaid.bundle.tickwave\" annotation=\"load-on\">\
                  The load is on</tickwave-ref>";
    for _ in 0..2 {
        let menu = scene.asked("load-on");
        assert_eq!(scene.chosen(&menu, "Copy for a page"), [markup]);
        scene.annotations();
    }
}

/// Open in the browser has `tickwave open` serve the file with the sidecar on disk, at the window
/// shown, the item selected and the cursors. A page has the sidecar as saved: where that isn't what the plot
/// shows, the entry says so, and an item its decoders wouldn't give is left out.
#[test]
fn the_browser_is_given_the_file_and_what_is_shown() {
    let (dir, mut scene) = decoded();
    let command = dir.path().join("tickwave");
    testing::COMMAND.set(Some(command.clone()));
    let open = "Open in the browser";
    // One the shelf leaves in sight.
    let lane = scene.on_row("SWCLK");
    let track = scene.on_track("SWD");
    let hint = "The page won't have the changes you haven't saved to a file";
    // What it starts, and whether it says the page is without the changes.
    let started = |s: &mut Scene| {
        s.place_cursors([377_105_000, 377_130_000]);
        let menu = s.right_clicked(lane);
        let (_, rect, off) = *menu.iter().find(|(l, ..)| l == open).unwrap();
        assert!(!off);
        s.whole(vec![egui::Event::PointerMoved(rect.center())]);
        let mut hinted = false;
        for _ in 0..90 {
            hinted |= heard(&s.whole(vec![])).iter().any(|l| l == hint);
        }
        s.chosen(&menu, open);
        let serve = s.take_serve().expect("asked for");
        assert_eq!(serve.command, command);
        assert!(s.take_serve().is_none(), "once");
        let args = serve.args.iter().map(|a| a.to_str().unwrap().to_owned());
        (args.collect::<Vec<_>>(), hinted)
    };
    let sidecar = format!(
        "--sidecar={}",
        dir.path().join("swd.annotations.toml").display()
    );
    let recording = fixture("identify-swd.tickwave");
    let recording = recording.to_str().unwrap();
    let window = "--window=377100000..377135000";
    let args = |given: &[&str]| -> Vec<String> {
        let cursors = ["--cursor=377105000", "--cursor=377130000"];
        let (first, last) = (["open", "--browser"], ["--", recording]);
        let ends = [&first, given, &[window], &cursors, &last].concat();
        ends.into_iter().map(str::to_owned).collect()
    };
    assert_eq!(started(&mut scene), (args(&[&sidecar]), false));
    // A click selects the item.
    scene.click(track);
    let item = "--at=wire/transfer/377095057";
    assert_eq!(started(&mut scene), (args(&[&sidecar, item]), false));

    let menu = scene.right_clicked(track);
    scene.chosen(&menu, "Note this…");
    scene.begun();
    scene.write_in_field(HERE, "Added");
    scene.press("Add the note");
    scene.put_away();
    scene.shelf.open(None);
    assert_eq!(
        started(&mut scene),
        (args(&[&sidecar, item]), true),
        "a note"
    );
    scene.shelf.open(Some(List::Notes));
    scene.press("Save");
    scene.until("the save", |s| !s.unsaved());
    scene.shelf.open(None);
    scene.quiet();
    assert_eq!(
        started(&mut scene),
        (args(&[&sidecar, item]), false),
        "saved"
    );

    scene.press("SWD");
    scene.set("Turnaround cycles", "2");
    scene.until("the change", |s| {
        s.decoding.running() != s.decoding.saved_recipe()
    });
    scene.quiet();
    scene.click(track);
    assert!((scene.decoding.decode.as_ref()).is_some_and(|(d, state)| d.cited(state).is_some()));
    assert_eq!(started(&mut scene), (args(&[&sidecar]), true), "a decoder");
}

/// A sidecar that isn't on this disk, as one out of a zip, is none of `tickwave open`'s.
#[test]
fn the_browser_is_given_no_sidecar_that_is_not_on_disk() {
    let (_dir, mut scene) = decoded();
    testing::COMMAND.set(Some("tickwave".into()));
    scene.annotating.placed = false;
    let track = scene.on_track("SWD");
    scene.click(track);
    let to = scene.to_browser().unwrap();
    let Way::Command(serve) = to.way else {
        panic!("a file");
    };
    let words = |arg: &std::ffi::OsString| arg.to_str().unwrap().to_owned();
    let options: Vec<_> = serve
        .args
        .iter()
        .map(words)
        .filter(|a| a.starts_with("--"))
        .collect();
    assert_eq!(
        options,
        ["--browser", "--window=377100000..377135000", "--"]
    );
    assert!(to.without.is_some());
}

/// Without the command, and for a recording in a zip, the browser is off, and the entry says why.
#[test]
fn the_browser_is_off_where_nothing_opens_there() {
    let (dir, mut scene) = decoded();
    let on = scene.on_row("SWDIO");
    let off = |s: &mut Scene, why: &str| {
        s.place_cursors([377_105_000, 377_130_000]);
        let menu = s.right_clicked(on);
        let (_, rect, off) = *(menu.iter())
            .find(|(l, ..)| l == "Open in the browser")
            .unwrap();
        assert!(off, "{why}");
        s.whole(vec![egui::Event::PointerMoved(rect.center())]);
        s.heard_until(why, |said| said.iter().any(|l| l == why));
        s.whole(vec![pressed(egui::Key::Escape)]);
    };
    off(
        &mut scene,
        "A file opens in the browser by the tickwave command, which isn't beside this app or on \
         your PATH",
    );
    testing::COMMAND.set(Some("tickwave".into()));
    let zip = testing::fixtures().join("zip/stored.zip");
    let items = crate::source::unzip(&zip, dir.path()).unwrap();
    scene.source = (items.iter().find_map(crate::source::Item::source)).unwrap();
    off(
        &mut scene,
        "Take the recording out of its zip first, to open it in the browser",
    );
}

/// The arrows go into a menu a right click opened, whatever had the focus: the plot, which they
/// pan and zoom, stays where it is, and has the focus again once the menu is shut.
#[test]
fn the_arrows_go_into_the_menu_and_leave_the_plot() {
    let mut scene = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1600.0, 900.0),
    );
    scene.state.window = Window::At(377_100_000..377_135_000);
    scene.quiet();
    let on = scene.on_row("SWDIO");
    scene.click(on);
    let at = |s: &mut Scene| s.seen().0.into_iter().find(|n| n.focused).map(|n| n.label);
    assert!(at(&mut scene).is_some_and(|l| l.starts_with("Plot.")));
    let shown = scene.state.window.clone();
    scene.right_clicked(on);
    scene.whole(vec![pressed(egui::Key::ArrowDown)]);
    scene.whole(vec![]);
    assert_eq!(at(&mut scene).as_deref(), Some(ON_SWDIO[1]));
    assert_eq!(scene.state.window, shown);
    scene.whole(vec![pressed(egui::Key::Escape)]);
    scene.whole(vec![]);
    assert!(at(&mut scene).is_some_and(|l| l.starts_with("Plot.")));
}

/// The channels a decoder of another's items reads are those the first reads, once each.
#[test]
fn a_decoder_of_items_reads_the_channels_under_them() {
    use escapement_tickwave_decode::recipe::{Analysis, Input};
    let analysis = |id: &str, inputs: Vec<Input>| Analysis {
        id: id.into(),
        decoder: "any".into(),
        version: 1,
        label: None,
        inputs: inputs.into_iter().map(|i| ("in".to_owned(), i)).collect(),
        settings: vec![],
    };
    let channel = |name: &str| Input::Channel(name.into());
    let of = |id: &str| Input::Analysis(id.into());
    let recipe = Recipe {
        analyses: vec![
            analysis("wire", vec![channel("CLK"), channel("IO")]),
            analysis("dap", vec![of("wire"), channel("RESET"), channel("IO")]),
            analysis("round", vec![of("round"), channel("X")]),
        ],
    };
    let read = |id| crate::capture::right_click::read_by(&recipe, id);
    assert_eq!(read("wire"), ["CLK", "IO"]);
    assert_eq!(read("dap"), ["RESET", "IO", "CLK"]);
    assert_eq!(read("round"), ["X"]);
    assert!(read("none").is_empty());
}

/// Chooses "Lay `every` over the others" in the menu at `on`, and goes back to the rows. The view it
/// went to, by its id, and how many that took.
fn laid(scene: &mut Scene, on: egui::Pos2, every: &str) -> (String, u64) {
    let entry = format!("Lay {every} over the others");
    let menu = scene.right_clicked_with(on, &entry);
    scene.chosen(&menu, &entry);
    let folded = super::persistence::folded_whole(scene);
    scene.folding.show_table(None);
    scene.whole(vec![]);
    (folded.id, folded.anchors[0].folded)
}

/// A right click lays what is under it over the others: the edge of a wire nearest it, or a decoded
/// kind; from A to B, those of that part. The view there is already shows again.
#[test]
fn what_is_under_a_right_click_is_laid_over_the_others() {
    let (_dir, mut scene) = decoded();
    let on = scene.on_row("SWDIO");
    let falls = laid(&mut scene, on, "every fall of SWDIO");
    assert_eq!(falls.0, "SWDIO-falls");
    assert_eq!(laid(&mut scene, on, "every fall of SWDIO"), falls);
    let track = scene.on_track("SWD");
    let transfers = laid(&mut scene, track, "every SWD transfer");
    assert_eq!(transfers.0, "wire-transfer");
    scene.place_cursors([377_105_000, 377_130_000]);
    let part = laid(&mut scene, on, "every fall of SWDIO");
    assert_eq!(part.0, "SWDIO-falls-2");
    assert!(0 < part.1 && part.1 < falls.1, "{part:?} of {falls:?}");
    assert!(!scene.folding.lays.unsaved(), "opened and left");
}

/// A note with a kind has the entry in its menu where there are several of that kind, and a channel
/// in its row's menu, as every rise of it.
#[test]
fn a_kind_of_note_and_a_channel_are_laid_over_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let note = |id: &str, kind: &str, at: i64| {
        format!("\n[[annotation]]\nid = \"{id}\"\nkind = \"{kind}\"\nstart = {at}\n")
    };
    let notes = note("a", "dip", 3_000) + &note("b", "dip", 9_000) + &note("c", "once", 5_000);
    let mut scene = super::persistence::tabled_with(dir.path(), &notes);
    scene.catalogued();
    scene.whole(vec![]);
    let lays = |menu: &[(String, egui::Rect, bool)]| {
        let mut words = words(menu).into_iter();
        words.find(|w| w.starts_with("Lay ")).map(str::to_owned)
    };
    let of_note = |scene: &mut Scene, id| {
        let menu = lays(&scene.asked(id));
        scene.whole(vec![pressed(egui::Key::Escape)]);
        menu
    };
    let every_dip = Some("Lay every “dip” note over the others".to_owned());
    assert_eq!(of_note(&mut scene, "a"), every_dip);
    assert_eq!(of_note(&mut scene, "c"), None, "there is one of it");
    let row = (scene.channels.iter())
        .position(|c| c.name == "EN")
        .unwrap();
    let menu = scene.menu(|s| s.right_click.ask_row(egui::pos2(300.0, 300.0), row));
    assert_eq!(
        lays(&menu).as_deref(),
        Some("Lay every rise of EN over the others")
    );
}
