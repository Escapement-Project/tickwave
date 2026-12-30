//! A note written on the card: where it begins, what it holds, and every way out of it.

use super::*;

const SIZE: egui::Vec2 = egui::vec2(1440.0, 900.0);
/// One note, and a decoder that reads TX at 115,200 baud: the page's e2e/writing.spec.ts has the
/// same.
const SIDECAR: &str = r#"# Kept as it is.
format = "tickwave-annotations/1.1"
recording_id = "blake3:3c5eabd275573da6dcbef563a0bca6b27646466225b3f4127ee1a70193ae4c6c"

[[annotation]]
id = "first"   # by hand
start = "10 us"
end = "60 us"
label = "The first"
kind = "fault"

[[decode]]
id = "tx"
decoder = "uart"
version = 1
inputs = { line = "TX" }
settings = { baud = 115200 }
"#;

/// The first byte TX sent, at 115,200 baud.
const BYTE: (&str, Range<i64>) = ("tx/byte/100000", 100_000..186_805);
const DROP: &str = "Drop the note you're writing?";

/// The recording, a copy with its sidecar beside it. None where it isn't generated.
fn uart() -> Option<(tempfile::TempDir, Scene)> {
    uart_in(SIZE)
}

fn uart_in(size: egui::Vec2) -> Option<(tempfile::TempDir, Scene)> {
    if !generated("uart.tickwave") {
        return None;
    }
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("uart.tickwave");
    fs::copy(fixture("uart.tickwave"), &recording).unwrap();
    fs::write(sidecar::beside(&recording), SIDECAR).unwrap();
    let mut scene = Scene::open(recording, None, size);
    // Room for the form with all of its fields.
    scene.tall = Some(420.0);
    scene.catalogued();
    scene.quiet();
    Some((dir, scene))
}

/// `uart` with the byte on the card.
fn on_item() -> Option<(tempfile::TempDir, Scene)> {
    let (dir, mut scene) = uart()?;
    scene.go_to_byte();
    Some((dir, scene))
}

impl Scene {
    fn go_to_byte(&mut self) {
        let t = Instant::now();
        loop {
            let (decode, state) = self.decoding.decode.as_mut().unwrap();
            // Not while the decoders bind.
            if let Ok(Some(_)) = decode.select_citation(state, BYTE.0) {
                break;
            }
            assert!(t.elapsed() < HANGS, "the byte selected");
            self.whole(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        self.shelf.show_item();
        self.until("the byte", |s| s.citation().as_deref() == Some(BYTE.0));
        self.quiet();
    }

    fn citation(&self) -> Option<String> {
        self.selected_item().map(|item| item.citation)
    }

    /// What the card is headed.
    fn heading(&mut self) -> String {
        let nodes = self.seen().0;
        let of = |n: &&Node| n.role == egui::accesskit::Role::Heading;
        nodes.iter().find(of).expect("a card").label.clone()
    }

    fn focused(&mut self) -> String {
        let nodes = self.seen().0;
        let at = nodes.iter().find(|n| n.focused);
        at.map_or_else(String::new, |n| n.label.clone())
    }

    fn key(&mut self, key: egui::Key) {
        self.whole(vec![pressed(key)]);
        self.whole(vec![]);
    }

    /// The focus on nothing, where the viewer's keys are the plot's.
    fn lets_go(&mut self) {
        self.ctx.memory_mut(|m| {
            let on = m.focused().expect("a focus");
            m.surrender_focus(on);
        });
    }

    fn types(&mut self, words: &str) {
        self.whole(vec![egui::Event::Text(words.into())]);
    }

    /// The Note of an item's card pressed, and the form there.
    fn note(&mut self) {
        self.press("Note");
        self.begun();
    }

    fn ends(&self) -> [Option<i64>; 2] {
        self.cursors.resolved_ticks()
    }

    fn file(&self) -> String {
        self.document().unwrap().text().to_owned()
    }

    /// The note as the plot draws it so far.
    fn so_far(&self) -> &escapement_tickwave_format::annotations::Annotation {
        &(self.annotating.writing.as_ref().unwrap())
            .plotted()
            .annotation
    }

    /// The channel or role `name` of the form.
    fn chip(&mut self, name: &str) -> Node {
        use egui::accesskit::Role;
        let nodes = self.seen().0;
        let form = nodes.iter().position(|n| n.label == HERE).expect("a form");
        let chip = nodes[form..]
            .iter()
            .find(|n| matches!(n.role, Role::CheckBox | Role::Button) && n.label.starts_with(name));
        chip.unwrap_or_else(|| panic!("{name} in {nodes:?}"))
            .clone()
    }

    /// The rest of the form shown, which it is still where the last one had it.
    fn more(&mut self) {
        if !self.says(ID) {
            self.press("More");
        }
    }

    fn asks(&mut self) -> bool {
        self.whole(vec![]);
        self.says(DROP)
    }
}

/// It begins over the item, on the wires its decoder reads, with the first field ready to type in.
/// The item is on the card again once the note is in the file, which keeps what else it holds, and
/// the note is among the item's lines, one of which opens it.
#[test]
fn a_note_on_an_item_covers_it_and_the_item_stays_on_the_card() {
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    let was = s.heading();
    s.note();
    assert_eq!(s.focused(), HERE);
    assert_eq!(s.so_far().channels, ["TX"]);
    assert_eq!(s.ends(), [Some(BYTE.1.start), Some(BYTE.1.end)]);
    s.types("The first byte");
    s.key(egui::Key::Enter);
    s.put_away();
    assert_eq!(s.focused(), was);
    assert_eq!((s.heading(), s.citation().as_deref()), (was, Some(BYTE.0)));
    assert_eq!(s.ends(), [None, None]);
    let (kept, decoder) = SIDECAR.split_at(SIDECAR.find("[[decode]]").unwrap());
    let added = "[[annotation]]\nid = \"the-first-byte\"\nstart = \"100.000 µs\"\nend = \"186.805 µs\"\n\
                 channels = [\"TX\"]\nlabel = \"The first byte\"\n";
    assert_eq!(s.file(), format!("{kept}{added}\n{decoder}"));
    s.quiet();
    s.press("The first byte");
    s.whole(vec![]);
    assert_eq!(s.heading(), "The first byte");
}

/// What it names is offered under More: pressed, the note has its stretch and its channels, which
/// are off, and moving A lets go of it.
#[test]
fn a_note_names_the_item_it_is_about_until_an_end_moves() {
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    s.note();
    s.types("Named");
    s.press("More");
    s.cursors.place_b_at(BYTE.1.end + 5_000);
    s.whole(vec![]);
    let off = |s: &mut Scene| s.chip("RX").off;
    assert!(!off(&mut s));
    s.press(BYTE.0);
    s.whole(vec![]);
    assert!(off(&mut s));
    assert_eq!(s.ends(), [Some(BYTE.1.start), Some(BYTE.1.end)]);
    s.cursors.place_a_at(20_000);
    s.whole(vec![]);
    assert!(!off(&mut s));
    s.press(BYTE.0);
    s.whole(vec![]);
    assert_eq!(s.ends(), [Some(BYTE.1.start), Some(BYTE.1.end)]);
    s.press("Add the note");
    s.put_away();
    let named = format!(
        "[[annotation]]\nid = \"named\"\nref = \"{}\"\nlabel = \"Named\"\n",
        BYTE.0
    );
    assert!(s.file().contains(&named), "{}", s.file());
}

/// A and B are its ends however they move, one past the other or a stretch selected in their place,
/// and what the plot draws of it follows. Let go, all is as it was.
#[test]
fn a_and_b_are_the_ends_of_the_note_being_written() {
    let Some((_dir, mut s)) = uart() else {
        return;
    };
    s.annotations();
    s.cursors.place_a_at(1_000_000);
    s.cursors.place_b_at(1_200_000);
    s.press("New…");
    s.begun();
    let span = |s: &mut Scene| {
        s.whole(vec![]);
        (s.so_far().start, s.so_far().end)
    };
    assert_eq!(span(&mut s), (1_000_000, Some(1_200_000)));
    s.cursors.place_b_at(500_000);
    assert_eq!(span(&mut s), (500_000, Some(1_000_000)));
    assert!(s.says("500.000 µs to 1.000000 ms"));
    s.drawn("…");
    s.place_cursors([1_300_000, 1_400_000]);
    assert_eq!(span(&mut s), (1_300_000, Some(1_400_000)));
    s.cursors.clear();
    s.cursors.place_a_at(700_000);
    assert_eq!(span(&mut s), (700_000, None));
    // No question: nothing is written.
    s.key(egui::Key::Escape);
    assert!(s.annotating.writing.is_none() && !s.asks());
    assert_eq!(s.ends(), [Some(1_000_000), Some(1_200_000)]);
    assert_eq!(s.file(), SIDECAR);
}

/// The graph washes from A to B, and the shelf from the plot to its card: over the rows the note
/// between them is washed once.
#[test]
fn the_note_being_written_is_washed_once() {
    let Some((_dir, mut s)) = uart() else {
        return;
    };
    // The rows stay in sight over the form.
    s.size.y = 1400.0;
    s.annotations();
    s.cursors.place_a_at(1_000_000);
    s.cursors.place_b_at(1_200_000);
    s.press("New…");
    s.begun();
    s.quiet();
    let out = s.whole_output(vec![]);
    let nodes = labelled(&out);
    let found = |label: &str| nodes.iter().find(|n| n.0.starts_with(label)).unwrap().1;
    // Between the two flags, and on the rows under the time axis and the lane of notes.
    let (a, b) = (found("Cursor A"), found("Cursor B"));
    let on_rows = egui::pos2(a.right().midpoint(b.left()), a.bottom() + 130.0);
    let wash = Palette::from_visuals(&s.ctx.style_of(egui::Theme::Light).visuals).wash;
    let washed: Vec<egui::Rect> = (out.shapes.iter())
        .filter_map(|c| match &c.shape {
            egui::Shape::Rect(r) if r.fill == wash => Some(r.rect.intersect(c.clip_rect)),
            _ => None,
        })
        .filter(|r| r.contains(on_rows))
        .collect();
    out.drop_without_applying_deltas();
    assert_eq!(washed.len(), 1, "{washed:?}");
}

/// A new note lies from A to B or at A, else about the item selected, else in the window's middle.
#[test]
fn a_new_note_begins_where_the_reader_is() {
    let Some((_dir, mut s)) = uart() else {
        return;
    };
    s.annotations();
    let begins = |s: &mut Scene, names: bool| {
        s.press("New…");
        s.begun();
        s.press("More");
        assert_eq!(s.says("what it names"), names);
        let ends = s.ends();
        s.press("Cancel");
        ends
    };
    s.state.window = Window::At(1_000_000..2_000_000);
    let [Some(a), Some(b)] = begins(&mut s, false) else {
        panic!("a stretch")
    };
    assert!(1_000_000 < a && a < b && b < 2_000_000, "{a} {b}");
    s.go_to_byte();
    assert_eq!(begins(&mut s, true), [Some(BYTE.1.start), Some(BYTE.1.end)]);
    s.cursors.place_a_at(300_000);
    assert_eq!(begins(&mut s, false), [Some(300_000), None]);
    s.cursors.place_b_at(200_000);
    assert_eq!(begins(&mut s, false), [Some(200_000), Some(300_000)]);
}

/// Escape asks where something is written, after a press on a button too, which has no focus, and
/// "Keep writing" goes back to the field that had it. Dropped, the cursors and the file are as they
/// were. Cancel asks nothing.
#[test]
fn escape_asks_first_and_cancel_does_not() {
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    s.cursors.place_a_at(20_000);
    s.cursors.place_b_at(30_000);
    let stood = |s: &Scene| {
        assert_eq!(s.ends(), [Some(20_000), Some(30_000)]);
        assert_eq!(s.file(), SIDECAR);
        assert_eq!(s.citation().as_deref(), Some(BYTE.0));
    };
    s.note();
    s.types("Half a tho");
    s.write_in_field(MORE, "ught");
    s.key(egui::Key::Escape);
    assert!(s.asks());
    s.key(egui::Key::Escape);
    s.whole(vec![]);
    assert!(!s.asks());
    assert_eq!(s.focused(), MORE);
    assert_eq!(s.written(HERE).value, "Half a tho");
    s.press("More");
    s.key(egui::Key::Escape);
    assert!(s.asks());
    s.key(egui::Key::Escape);
    s.whole(vec![]);
    assert!(!s.asks());
    s.key(egui::Key::Escape);
    s.press("Drop it");
    s.whole(vec![]);
    assert!(s.annotating.writing.is_none());
    stood(&s);
    s.note();
    s.types("Another");
    s.press("Cancel");
    assert!(s.annotating.writing.is_none() && !s.asks());
    stood(&s);
}

/// What would take the card from a note being written asks first. With "Keep writing" nothing has
/// changed, and once it is dropped the reader is where they went. N does nothing meanwhile.
#[test]
fn what_takes_the_card_asks_first_and_goes_on_once_the_note_is_dropped() {
    type Way = (&'static str, fn(&mut Scene), fn(&mut Scene) -> bool);
    let ways: [Way; 5] = [
        (
            "a row of the list",
            |s| {
                let rows = s.rows_in_sight();
                s.click(rows[1].rect.center());
            },
            |s| s.citation().is_some_and(|c| c != BYTE.0),
        ),
        (
            "an item on the plot",
            |s| {
                // The byte at 1,402,083 ns, in a window of the whole capture.
                let y = s.on_track("UART").y;
                let across = at(&s.whole(vec![]), "The whole capture").x_range();
                let x = across.min + across.span() * 1_445_000.0 / s.length as f32;
                s.click(egui::pos2(x, y));
            },
            |s| s.citation().is_some_and(|c| c != BYTE.0),
        ),
        (
            "a note on the plot",
            |s| {
                let on = s.drawn("The first");
                s.click(on);
            },
            |s| s.heading() == "The first",
        ),
        (
            "a note of the list",
            |s| {
                s.shelf.open(Some(List::Notes));
                s.whole(vec![]);
                s.press_row("first");
            },
            |s| s.heading() == "The first",
        ),
        (
            "another note",
            |s| {
                s.shelf.open(Some(List::Notes));
                s.press("New…");
            },
            |s| s.annotating.writing.is_some() && s.written(HERE).value.is_empty(),
        ),
    ];
    for (way, go, went) in ways {
        let Some((_dir, mut s)) = uart() else {
            return;
        };
        s.annotations();
        s.shelf.open(Some(List::Decoder("tx".into())));
        // Room for the decoder's rows.
        s.tall = Some(300.0);
        s.go_to_byte();
        s.note();
        s.types("Unfinished");
        s.lets_go();
        s.key(egui::Key::N);
        assert!(!s.asks(), "{way}: N does nothing");
        assert_eq!(s.citation().as_deref(), Some(BYTE.0));
        go(&mut s);
        assert!(s.asks(), "{way}");
        s.press("Keep writing");
        assert_eq!(s.written(HERE).value, "Unfinished", "{way}");
        assert_eq!(s.citation().as_deref(), Some(BYTE.0), "{way}");
        s.press("Cancel");
        s.quiet();
        assert!(!went(&mut s), "{way}: it isn't gone to later");
        s.note();
        s.types("Unfinished");
        go(&mut s);
        assert!(s.asks(), "{way}, again");
        s.press("Drop it");
        s.quiet();
        assert!(went(&mut s), "{way}");
        assert_eq!(s.file(), SIDECAR, "{way}");
    }
}

/// Where only one of them has the room, a list opened comes in front of the card of a note.
#[test]
fn a_list_opens_over_the_card_of_a_note() {
    let Some((_dir, mut s)) = uart_in(egui::vec2(700.0, 900.0)) else {
        return;
    };
    s.annotations();
    s.press_row("first");
    s.quiet();
    assert_eq!(s.heading(), "The first");
    s.press("find");
    s.quiet();
    assert_eq!(s.focused(), "Find");
}

/// What the reader goes on to while the note is on its way into the file stays as they have it: the
/// find they type in, beside the card or in its place, and the cursors they place.
#[test]
fn what_the_reader_goes_on_to_stays_as_the_note_lands() {
    for size in [SIZE, egui::vec2(700.0, 900.0)] {
        let Some((_dir, mut s)) = uart_in(size) else {
            return;
        };
        s.go_to_byte();
        s.annotations();
        s.press_row("first");
        s.press("Write a note");
        s.begun();
        s.types("On its way");
        s.key(egui::Key::Enter);
        // Nothing comes of it until this is back.
        let editing = std::mem::take(&mut s.annotating.editing);
        s.press("find");
        s.quiet();
        s.types("0x");
        s.place_cursors([200_000, 300_000]);
        s.whole(vec![]);
        // It has the ends it was sent with.
        assert_eq!(s.so_far().start, BYTE.1.start, "{size}");
        s.annotating.editing = editing;
        s.put_away();
        s.quiet();
        assert_eq!(s.focused(), "Find", "{size}");
        s.types("41");
        assert_eq!(s.written("Find").value, "0x41", "{size}");
        assert_eq!(s.ends(), [Some(200_000), Some(300_000)], "{size}");
        assert!(s.file().contains("label = \"On its way\""), "{size}");
    }
}

/// So does the focus, where they went to the plot; the note is on the card all the same.
#[test]
fn the_focus_stays_on_the_plot_as_the_note_lands() {
    let Some((_dir, mut s)) = uart() else {
        return;
    };
    s.press("Write a note");
    s.begun();
    s.types("On its way");
    s.key(egui::Key::Enter);
    let editing = std::mem::take(&mut s.annotating.editing);
    s.click(egui::pos2(900.0, 250.0));
    s.quiet();
    let on = s.ctx.memory(|m| m.focused());
    assert!(on.is_some());
    s.annotating.editing = editing;
    s.put_away();
    s.quiet();
    assert_eq!(s.ctx.memory(|m| m.focused()), on);
    assert_eq!(s.heading(), "On its way");
}

/// What the card says is wrong goes with the next word.
#[test]
fn a_note_with_nothing_in_it_is_not_added() {
    const EMPTY: &str = "Write what happens here first";
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    s.note();
    s.press("Add the note");
    s.quiet();
    assert!(s.says(EMPTY));
    assert_eq!(s.focused(), HERE);
    s.types("x");
    s.whole(vec![]);
    assert!(!s.says(EMPTY));
    assert_eq!(s.file(), SIDECAR);
}

/// The form stays with what is in it where the file can't have the note, and says why.
#[test]
fn a_note_the_file_refuses_stays_in_the_form() {
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    s.note();
    s.types("Twice");
    s.press("More");
    s.write_in_field(ID, "first");
    s.press("Add the note");
    s.landed();
    let said = s.seen().0;
    let why = said.iter().find(|n| n.value.contains("\"first\""));
    assert!(why.is_some(), "{said:?}");
    assert_eq!(s.written(HERE).value, "Twice");
    assert_eq!(s.file(), SIDECAR);
    s.write_in_field(ID, "second");
    s.press("Add the note");
    s.put_away();
    assert!(s.file().contains("id = \"second\""));
}

/// Escape leaves it and gives the bin the focus back. Taken out, nothing else of the file goes with
/// it, and what was selected before it is on the card again.
#[test]
fn removing_a_note_asks_first() {
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    let was = s.heading();
    s.annotations();
    s.press_row("first");
    s.quiet();
    assert_eq!(s.heading(), "The first");
    s.press("Remove the note");
    s.whole(vec![]);
    assert!(s.says("Remove this note?"));
    s.key(egui::Key::Escape);
    s.whole(vec![]);
    assert!(!s.says("Remove this note?"));
    assert_eq!(s.focused(), "Remove the note");
    s.press("Remove the note");
    s.press("Remove it");
    s.landed();
    s.quiet();
    assert_eq!((s.heading(), s.focused()), (was.clone(), was));
    let (head, decoder) = SIDECAR.split_at(SIDECAR.find("[[decode]]").unwrap());
    let head = &head[..head.find("[[annotation]]").unwrap()];
    assert_eq!(s.file(), format!("{head}{decoder}"));
}

/// The one there was has a kind, and isn't among them.
#[test]
fn a_notes_arrows_go_through_those_with_no_kind_either() {
    let Some((_dir, mut s)) = uart() else {
        return;
    };
    s.annotations();
    for (words, from) in [("One", 100_000), ("Two", 200_000)] {
        s.cursors.clear();
        s.cursors.place_a_at(from);
        s.cursors.place_b_at(from + 10_000);
        s.add_note(words);
    }
    s.shelf.open(None);
    s.quiet();
    let stands = |s: &mut Scene| {
        let heading = s.heading();
        let nodes = s.seen().0;
        let off = |name: &str| nodes.iter().find(|n| n.label == name).unwrap().off;
        let place = nodes.iter().find(|n| n.value.ends_with(" of 2"));
        let place = place.map_or("", |n| &n.value).to_owned();
        (heading, place, off("Previous note"), off("Next note"))
    };
    let at = |words: &str, place: &str, [first, last]: [bool; 2]| {
        (words.to_owned(), place.to_owned(), first, last)
    };
    assert_eq!(stands(&mut s), at("Two", "2 of 2", [false, true]));
    s.press("Previous note");
    s.quiet();
    assert_eq!(stands(&mut s), at("One", "1 of 2", [true, false]));
    s.key(egui::Key::N);
    s.quiet();
    assert_eq!(stands(&mut s), at("Two", "2 of 2", [false, true]));
}

/// A wire's figures are over the note as its ends stand. The one pressed is in the file, on the
/// card, and pressed as the note is opened again, which is no change.
#[test]
fn the_figures_under_more_follow_the_notes_ends() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut s = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    s.annotations();
    s.cursors.place_a_at(377_000_000);
    s.cursors.place_b_at(377_150_000);
    s.press("New…");
    s.begun();
    s.write_in_field(HERE, "The read");
    s.press("More");
    let rate = |s: &mut Scene, other: Option<&str>| {
        let t = Instant::now();
        loop {
            let nodes = s.seen().0;
            let chip = nodes.iter().find(|n| n.label.starts_with("rate "));
            if let Some(chip) = chip.filter(|n| n.label.ends_with("Hz"))
                && Some(&*chip.label) != other
            {
                return chip.clone();
            }
            assert!(t.elapsed() < HANGS, "a rate that isn't {other:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let wide = rate(&mut s, None);
    assert!(!wide.on);
    s.click(wide.rect.center());
    s.cursors.place_b_at(377_100_000);
    let says = rate(&mut s, Some(&wide.label));
    assert!(says.on);
    s.press("Add the note");
    s.put_away();
    assert!(
        s.file()
            .contains("measure = { channel = \"SWCLK\", what = \"rate\" }")
    );
    let figure = says.label.strip_prefix("rate ").unwrap().to_owned();
    let on_card = format!("SWCLK {figure} ");
    s.until("the figure read", |s| !s.viewer_busy());
    s.quiet();
    let nodes = s.seen().0;
    let card = nodes.iter().find(|n| n.value.starts_with(&on_card));
    assert!(card.is_some(), "{on_card} in {nodes:?}");
    let written = s.file();
    s.press("Change the note");
    s.begun();
    assert!(rate(&mut s, None).on);
    assert_eq!(s.written(ID).value, "the-read");
    // The form's own button, which has the words the pencil had.
    s.press("Change the note");
    s.put_away();
    assert_eq!(s.file(), written);
}

/// A role the reader names is in the file with the note it paints, whose own figures are there and on its
/// card. Opened again, the form has them as they are, and what is taken out goes.
#[test]
fn a_note_brings_a_role_and_figures_of_its_own() {
    const WHO: &str = "Who it is";
    const FIGURE: &str = "The figure's name";
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    s.tall = Some(700.0);
    s.note();
    s.types("The answer");
    s.press("More");
    s.press("name one");
    s.whole(vec![]);
    assert_eq!(s.focused(), WHO);
    s.types("Boot loader");
    s.whole(vec![]);
    let mine = |s: &Scene| {
        let role = s
            .annotating
            .writing
            .as_ref()
            .unwrap()
            .plotted()
            .role
            .clone();
        role.map(|role| (role.name, role.label))
    };
    let named = Some(("boot_loader".into(), "Boot loader".into()));
    assert_eq!(
        (mine(&s), s.so_far().paint.as_deref()),
        (named, Some("boot_loader"))
    );
    s.write_in_field(FIGURE, "asked");
    s.write_in_field("What it is", "50MHz");
    // The file says it isn't one, at its line, and has nothing of the note.
    s.press("Add the note");
    s.landed();
    s.whole(vec![]);
    assert_eq!(s.focused(), "What it is");
    let nodes = s.seen().0;
    let why = "asked = \"50MHz\" is not a decimal";
    assert!(nodes.iter().any(|n| n.value.starts_with(why)), "{nodes:?}");
    assert_eq!(s.file(), SIDECAR);
    s.write_in_field("What it is", "50 MHz");
    s.press("Add the note");
    s.put_away();
    let file = s.file();
    let role = "[[role]]\nname = \"boot_loader\"\nlabel = \"Boot loader\"\ncolour = [\"#0f8a6c\", \"#1aa384\"]\n";
    let note = "label = \"The answer\"\npaint = \"boot_loader\"\nvalues = { asked = \"50 MHz\" }\n";
    assert!(file.contains(role) && file.contains(note), "{file}");

    s.annotations();
    s.press_row("the-answer");
    s.quiet();
    let nodes = s.seen().0;
    let figure = nodes.iter().any(|n| n.value == "asked50 MHz");
    assert!(figure, "{nodes:?}");
    s.press("Change the note");
    s.begun();
    s.whole(vec![]);
    assert!(s.chip("Boot loader").on);
    let writing = s.annotating.writing.as_ref().unwrap();
    assert_eq!(writing.plotted().changes, Some(1), "the second of the file");
    s.press("Boot loader");
    s.press("Take the figure out");
    s.press("Change the note");
    s.put_away();
    let without = "paint = \"boot_loader\"\nvalues = { asked = \"50 MHz\" }\n";
    assert_eq!(s.file(), file.replace(without, ""));
}

/// The list of notes stands beside the one being written, and has it in its new place after.
#[test]
fn a_note_changed_is_in_its_place_in_the_list() {
    let Some((_dir, mut s)) = uart() else {
        return;
    };
    s.annotations();
    s.edit("first");
    assert_eq!(s.rows_in_sight().len(), 1);
    s.cursors.place_a_at(100_000);
    s.cursors.place_b_at(120_000);
    s.write_in_field(HERE, "Later");
    s.press("Change the note");
    s.put_away();
    s.quiet();
    let rows = s.rows_in_sight();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].label.contains("Later"), "{rows:?}");
    assert!(rows[0].label.contains("100.000 µs"), "{rows:?}");
    // What the reader left as it was is as the file has it.
    assert!(s.file().contains("id = \"first\"   # by hand\n"));
}

/// Note on a note a program wrote names it: the empty fields show what the program says, and the
/// card does where the reader wrote nothing. That note can be changed, the program's can't.
#[test]
fn a_note_on_a_programs_note_names_it() {
    let (_dir, recording) = events_copy();
    let mut s = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    s.annotations();
    s.press_row("events/ready");
    s.quiet();
    let marks = |s: &mut Scene| {
        let labels = s.labels();
        ["Note", "Change the note", "Remove the note"].map(|m| labels.contains_key(m))
    };
    assert_eq!(marks(&mut s), [true, false, false]);
    s.note();
    let (nodes, texts) = s.seen();
    for (name, hint) in [
        (HERE, "Target ready"),
        (MORE, "The target answers."),
        (KIND, "event"),
    ] {
        let field = form_field(&nodes, name);
        assert_eq!(field.value, "", "{name}");
        assert!(drawn_in(&texts, hint, field.rect), "{hint} in {name}");
    }
    assert!(s.chip("SWCLK").off, "the channels are the program's");
    s.write_in_field(MORE, "Why it is here");
    s.press("Add the note");
    s.put_away();
    s.quiet();
    let named = "\n[[annotation]]\nid = \"target-ready\"\nref = \"events/ready\"\n\
                 text = \"Why it is here\"\n";
    assert!(s.file().ends_with(named), "{}", s.file());
    assert_eq!(s.heading(), "Target ready");
    assert!(s.says("Why it is here"));
    assert_eq!(marks(&mut s), [false, true, true]);
}

/// A field the file gives as empty is the note's own: the form shows no word of the program's there.
/// Text typed and taken out again is no change, and the next change leaves the empty ones.
#[test]
fn a_names_empty_fields_are_its_own() {
    let (_dir, recording) = events_copy();
    let path = sidecar::beside(&recording);
    let hand = (fs::read_to_string(&path).unwrap()).replace("annotations/1\"", "annotations/1.9\"")
        + "\n[[annotation]]\nid = \"quiet\"\nref = \"events/ready\"\nlabel = \"\"\nkind = \"\"\n\
           text = \"\"\nmeasure = { what = \"ripple\", of = \"SWCLK\" }\n";
    fs::write(&path, &hand).unwrap();
    let mut s = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    s.annotations();
    s.edit("quiet");
    let texts = s.seen().1;
    for hint in ["Target ready", "event", "The target answers."] {
        let field = [HERE, MORE, KIND].map(|name| s.written(name).rect);
        let drawn = field.iter().any(|at| drawn_in(&texts, hint, *at));
        assert!(!drawn, "{hint} is no hint");
    }
    s.write_in_field(HERE, "Loud");
    s.write_in_field(HERE, "");
    s.key(egui::Key::Escape);
    assert!(
        s.annotating.writing.is_none(),
        "nothing changed, and nothing asked"
    );
    s.edit("quiet");
    s.more();
    s.write_in_field(ID, "hush");
    s.press("Change the note");
    s.put_away();
    assert_eq!(s.file(), hand.replace("\"quiet\"", "\"hush\""));
}

/// The kinds in use that match what is typed are offered: a click takes one, and so does Enter on
/// the one lit.
#[test]
fn the_kinds_in_use_are_offered() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut s = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    s.annotations();
    s.press("New…");
    s.begun();
    let offered = |s: &mut Scene, typed: &str| {
        s.write_in_field(KIND, typed);
        s.whole(vec![]);
        let (nodes, field) = (s.seen().0, s.written(KIND).rect);
        let under = egui::Rect::from_min_max(field.left_bottom(), field.right_bottom())
            .expand2(egui::vec2(1.0, 0.0))
            .with_max_y(field.bottom() + 200.0);
        let button = egui::accesskit::Role::Button;
        (nodes.into_iter())
            .filter(|n| n.role == button && under.contains(n.rect.left_center()))
            .collect::<Vec<_>>()
    };
    let words = |nodes: &[Node]| nodes.iter().map(|n| n.label.clone()).collect::<Vec<_>>();
    let wait = offered(&mut s, "wa");
    assert_eq!(words(&wait), ["wait"]);
    s.click(wait[0].rect.center());
    assert_eq!(s.written(KIND).value, "wait");
    assert_eq!(words(&offered(&mut s, "rese")), ["reset"]);
    s.key(egui::Key::ArrowDown);
    s.key(egui::Key::Enter);
    assert_eq!(s.written(KIND).value, "reset");
    assert!(s.annotating.writing.is_some(), "Enter took the kind");
}

/// Every change of testdata/view/edits.json, which the page's form is held to as well
/// (web/e2e/editor.spec.ts), made in the form: the file is the one the table gives after each,
/// whatever of a note the form can't show or offer.
#[test]
fn a_change_to_one_field_leaves_every_other_as_the_file_has_it() {
    let table: serde_json::Value =
        serde_json::from_str(include_str!("../../../../../testdata/view/edits.json")).unwrap();
    let file = |key: &str| -> String {
        (table[key].as_array().unwrap().iter())
            .map(|l| format!("{}\n", l.as_str().unwrap()))
            .collect()
    };
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("every.tickwave");
    fs::copy(fixture("unavailable.tickwave"), &recording).unwrap();
    fs::write(sidecar::beside(&recording), file("hand")).unwrap();
    fs::write(dir.path().join("every.gen.jsonl"), file("generated")).unwrap();
    let mut s = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    s.annotations();
    let on = |s: &mut Scene, name: &str| s.chip(name).on;
    let mut text = file("hand");
    let mut last = "";
    for change in table["changes"].as_array().unwrap() {
        let of = |key: &str| change[key].as_str();
        let note = of("note").unwrap();
        let id = match text.contains("id = \"mine\"") && note == "own" {
            true => "mine",
            false => note,
        };
        // Its measure is of a channel this version can't read, so no list shows it.
        if note == "of-e" {
            let n = s.navigating.navigation.left_out().len();
            s.press(&format!("{n} left out ▾"));
            s.press("Edit one…");
            s.press(note);
            s.begun();
        } else {
            s.edit(id);
        }
        s.more();
        if note != last {
            let shown = match note {
                // Its channels and its empty text are its own, not the program's.
                "alias" => {
                    let texts = s.seen().1;
                    let more = s.written(MORE).rect;
                    on(&mut s, "D")
                        && !on(&mut s, "I")
                        && !drawn_in(&texts, "What the generator says", more)
                }
                "of-e" => on(&mut s, "rate"),
                _ => on(&mut s, "jitter") && on(&mut s, "probe"),
            };
            assert!(shown, "{note}");
        }
        last = note;
        let value = of("value").unwrap_or_default();
        let mut is = of("is").unwrap_or_default().to_owned();
        match of("field") {
            None => {}
            Some(chip @ ("channels" | "paint" | "measure")) => {
                let name = match chip {
                    "channels" => value,
                    "paint" => "probe",
                    _ => "jitter",
                };
                let chip = s.chip(name);
                assert!(chip.on, "the table takes one out");
                s.click(chip.rect.center());
            }
            // Times are the cursors', on a tick of a microsecond, written as the viewer writes any.
            Some("start") => {
                s.cursors.place_a_at(20);
                is = "\"20 µs\"".into();
            }
            Some("end") => {
                s.cursors.place_b_at(80);
                is = "end = \"80 µs\"\nchannels".into();
            }
            Some("label") => s.write_in_field(HERE, value),
            Some("text") => s.write_in_field(MORE, value),
            Some("kind") => {
                s.write_in_field(KIND, value);
                // The kinds it offers lie over the form's button.
                s.key(egui::Key::Tab);
            }
            Some("id") => s.write_in_field(ID, value),
            Some(other) => panic!("{other}"),
        }
        s.whole(vec![]);
        if let Some(was) = of("was") {
            assert_eq!(text.matches(was).count(), 1, "{was} is in the file once");
            text = text.replace(was, &is);
        }
        s.press("Change the note");
        s.put_away();
        assert_eq!(s.file(), text, "{change}");
    }
}

/// From the item to a note added, to that note changed and to it gone, with no pointer.
#[test]
fn the_keyboard_alone_adds_changes_and_removes_a_note() {
    let Some((_dir, mut s)) = on_item() else {
        return;
    };
    let tab = || pressed(egui::Key::Tab);
    s.focus_on(tab(), "Note");
    s.key(egui::Key::Enter);
    s.begun();
    assert_eq!(s.focused(), HERE);
    s.types("By hand");
    s.key(egui::Key::Enter);
    s.put_away();
    s.quiet();
    s.focus_on(tab(), "By hand");
    s.key(egui::Key::Enter);
    s.quiet();
    assert_eq!(s.heading(), "By hand");
    s.focus_on(tab(), "Change the note");
    s.key(egui::Key::Enter);
    s.begun();
    assert_eq!(s.focused(), HERE);
    s.focus_on(tab(), MORE);
    s.types("and why");
    s.whole(vec![pressed_with(
        egui::Key::Enter,
        egui::Modifiers::COMMAND,
    )]);
    s.put_away();
    assert!(s.file().contains("label = \"By hand\"\ntext = \"and why\""));
    s.quiet();
    s.focus_on(tab(), "Remove the note");
    s.key(egui::Key::Enter);
    s.whole(vec![]);
    s.focus_on(tab(), "Remove it");
    s.key(egui::Key::Enter);
    s.landed();
    assert_eq!(s.file(), SIDECAR);
}

/// A sidecar whose generator file holds one line with a label, a kind and a text.
fn events_copy() -> (tempfile::TempDir, PathBuf) {
    let (dir, recording) = identify_copy(false);
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{CONTENT}\"\n\
         include = [\"identify-swd.events.jsonl\"]\n"
    );
    let generated = format!(
        "{{\"format\":\"tickwave-annotations/1\",\"source\":\"events\",\"recording_id\":\"{CONTENT}\"}}\n\
         {{\"id\":\"ready\",\"start\":377100000,\"end\":377120000,\"label\":\"Target ready\",\
         \"kind\":\"event\",\"text\":\"The target answers.\"}}\n"
    );
    fs::write(sidecar::beside(&recording), hand).unwrap();
    fs::write(dir.path().join("identify-swd.events.jsonl"), generated).unwrap();
    (dir, recording)
}

/// Text drawn whose words start with `starts`, inside `rect`.
fn drawn_in(texts: &[(String, egui::Rect)], starts: &str, rect: egui::Rect) -> bool {
    (texts.iter()).any(|(t, r)| t.starts_with(starts) && rect.contains(r.center()))
}
