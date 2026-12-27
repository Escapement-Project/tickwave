//! The annotation editor beside the plot, and the lane of notes while it is open.

use super::*;

/// The list holds every annotation, the hand-written file's and the generator's, by time: each by
/// its label, with its kind and its times under it. What it is from, and an alias's or a named
/// one's other, is said of the one chosen. The words are identify-swd.annotations.toml's and
/// identify-swd.swd.jsonl's, read by hand.
#[test]
fn the_list_holds_the_files_annotations_and_the_generators() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let row = |capture: &mut Scene, id: &str| {
        let row = capture.show_row(id);
        (row.label, row.says.replace('\u{a0}', " "))
    };
    let attach = row(&mut capture, "attach");
    let reset = row(&mut capture, "swd/reset/376719436");
    let first = "Attaching: line reset, select, line reset, then the first read";
    let times = "attach · 376.719436 ms to 377.140560 ms";
    assert_eq!((attach.0.as_str(), attach.1.as_str()), (first, times));
    let times = "reset · 376.719436 ms to 376.774581 ms";
    assert_eq!(
        (reset.0.as_str(), reset.1.as_str()),
        ("line reset, 51 clocks", times)
    );
    // By time: first-wait is the file's first, and the last of these.
    let tick = (capture.timebase, capture.cursor_step);
    let at = |id| capture.navigating.navigation.row(id, tick).unwrap().0;
    assert!(at("attach") < at("reset-clock") && at("reset-clock") < at("first-wait"));
    let mut says = |id: &str| {
        capture.press_row(id);
        let nodes = capture.seen().0;
        let edit = nodes.iter().find(|n| n.label == "Edit").unwrap().rect;
        let mut said: Vec<&Node> = (nodes.iter())
            .filter(|n| n.role == egui::accesskit::Role::Label && n.rect.left() >= edit.left())
            .filter(|n| n.rect.bottom() < edit.top())
            .collect();
        let grip = (nodes.iter()).find(|n| n.label == "Height of the annotation chosen");
        said.retain(|n| n.rect.top() > grip.unwrap().rect.top());
        said.sort_by(|a, b| {
            let place = |n: &Node| (n.rect.center().y.round(), n.rect.left());
            place(a).partial_cmp(&place(b)).unwrap()
        });
        let said: Vec<String> = said.iter().map(|n| n.value.clone()).collect();
        said.join("|")
    };
    let wait = says("first-wait");
    assert!(
        wait.starts_with("The target answers WAIT|379.065159 ms to 379.068159 ms|"),
        "{wait}"
    );
    assert!(wait.contains("Channels|SWDIO|Kind|wait|ID|first-wait|Names|swd/wait/379065159|"));
    assert!(wait.ends_with("Place|1 of 8 in the file"), "{wait}");
    let named = says("swd/reset/376719436");
    let from = "ID|swd/reset/376719436|From|swd|Named|line-reset";
    assert!(named.ends_with(from), "{named}");
    let reset = says("swd/reset/376944982");
    assert!(
        reset.ends_with("ID|swd/reset/376944982|From|swd"),
        "{reset}"
    );
}

/// Alt+↑ and Alt+↓ on a hand-written annotation's row move it in the file, and so do its menu's
/// entries, where there is one to move it past; a generated one has neither.
#[test]
fn an_annotation_is_moved_in_the_file_from_its_row_and_its_menu() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let place = |capture: &Scene, id: &str| {
        let document = capture.annotating.editing.document().unwrap();
        let text = document.text().to_owned();
        let at = |id: &str| text.find(&format!("id = \"{id}\""));
        (document.place(id), at("first-wait") < at("attach"))
    };
    let alt = |key| pressed_with(key, egui::Modifiers::ALT);
    assert_eq!(place(&capture, "first-wait"), (Some((0, 8)), true));
    capture.press_row("first-wait");
    capture.whole(vec![alt(egui::Key::ArrowUp)]);
    capture.landed();
    assert_eq!(
        place(&capture, "first-wait"),
        (Some((0, 8)), true),
        "the first"
    );
    capture.whole(vec![alt(egui::Key::ArrowDown)]);
    capture.landed();
    assert_eq!(place(&capture, "first-wait"), (Some((1, 8)), false));
    capture.whole(vec![alt(egui::Key::ArrowUp)]);
    capture.landed();
    assert_eq!(place(&capture, "first-wait"), (Some((0, 8)), true));
    let menu = |capture: &mut Scene, id: &str| {
        capture.press_row(id);
        capture.press("More for the annotation");
        let entries = capture.labels();
        let ways = ["Move up in the file", "Move down in the file"];
        ways.map(|way| {
            (entries.iter())
                .find(|(l, _)| l.starts_with(way))
                .map(|e| e.1.1)
        })
    };
    let shut = |capture: &mut Scene| capture.whole(vec![pressed(egui::Key::Escape)]);
    assert_eq!(menu(&mut capture, "first-wait"), [Some(true), Some(false)]);
    shut(&mut capture);
    assert_eq!(menu(&mut capture, "reset-clock"), [Some(false), Some(true)]);
    shut(&mut capture);
    assert_eq!(menu(&mut capture, "swd/reset/376719436"), [None, None]);
    shut(&mut capture);
    menu(&mut capture, "attach");
    let entries = capture.labels();
    let up = entries.iter().find(|(l, _)| l.starts_with("Move up"));
    capture.click(up.unwrap().1.0.center());
    capture.landed();
    assert_eq!(place(&capture, "attach"), (Some((0, 8)), false));
    // The form follows the annotation it shows as it moves: Apply then changes that one.
    capture.edit("attach");
    capture.show_row("attach");
    capture.press_row("attach");
    capture.whole(vec![alt(egui::Key::ArrowDown)]);
    capture.landed();
    assert_eq!(place(&capture, "attach"), (Some((1, 8)), true));
    capture.retype("Label", "Attaching");
    capture.press("Apply");
    capture.landed();
    let doc = capture.annotating.editing.document().unwrap();
    assert_eq!(doc.problem(), None);
    let text = doc.text();
    let table = |id: &str| {
        let at = text.find(&format!("id = \"{id}\"")).unwrap();
        text[at..]
            .split("[[annotation]]")
            .next()
            .unwrap()
            .to_owned()
    };
    assert!(table("attach").contains("label = \"Attaching\""), "{text}");
    assert!(
        table("first-wait").contains("The target answers WAIT"),
        "{text}"
    );
}

/// Another annotation picked while the form differs from the one it shows asks first.
/// Keep editing stays with the changes; Discard drops them and takes the other; Apply applies
/// them, then takes the other. With the form as it opened, nothing is asked.
#[test]
fn picking_another_annotation_asks_first_where_the_form_has_changes() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let before = capture
        .annotating
        .editing
        .document()
        .unwrap()
        .text()
        .to_owned();
    let asked = |capture: &Capture| capture.annotating.editing.document().unwrap().asking();
    // Unchanged: nothing asked.
    capture.edit("attach");
    assert_eq!(capture.title(), "attach");
    capture.edit("dpidr-read");
    assert!(!asked(&capture));
    assert_eq!(capture.title(), "dpidr-read");
    // Keep editing.
    capture.retype("Label", "Reading DPIDR");
    capture.edit("attach");
    assert!(asked(&capture));
    let said = heard(&capture.whole(vec![]));
    assert!(said.iter().any(|l| l == annotation_edit::ASK), "{said:?}");
    capture.answer("Keep editing");
    assert!(!asked(&capture));
    assert_eq!(capture.title(), "dpidr-read");
    let nodes = capture.seen().0;
    assert_eq!(field(&nodes, "Label").value, "Reading DPIDR");
    // Discard.
    capture.edit("attach");
    capture.answer("Discard");
    assert_eq!(capture.title(), "attach");
    assert_eq!(
        capture.annotating.editing.document().unwrap().text(),
        before
    );
    // Apply.
    capture.retype("Label", "Attach");
    capture.edit("first-wait");
    capture.answer("Apply");
    capture.landed();
    let text = capture
        .annotating
        .editing
        .document()
        .unwrap()
        .text()
        .to_owned();
    assert!(text.contains("label = \"Attach\"\n"), "{text}");
    assert_eq!(capture.title(), "first-wait");
}

/// An alias's span and channels are the annotation's it names, shown with their fields off and
/// its times in the list's words; the form keeps its height from a span's annotation to an alias.
#[test]
fn an_aliass_span_and_channels_are_off_and_the_form_keeps_its_height() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let form = |capture: &mut Scene| {
        let nodes = capture.seen().0;
        let f = |label: &str| {
            let n = field(&nodes, label);
            (n.label.clone(), n.value.clone(), n.off)
        };
        let foot = field(&nodes, "Text").rect.bottom();
        ([f("Label"), f("Start"), f("End"), f("Channels")], foot)
    };
    capture.edit("attach");
    let (span, foot) = form(&mut capture);
    assert_eq!(span[1].1, "376.719436 ms");
    assert!(!span[1].2 && !span[2].2 && !span[3].2, "{span:?}");
    assert_eq!(span[3].0, "2 channels");
    capture.edit("first-wait");
    let (alias, held) = form(&mut capture);
    assert!(!alias[0].2, "the label takes changes");
    assert_eq!(
        (alias[1].1.as_str(), alias[1].2),
        ("379.065159 ms", true),
        "the start of swd/wait/379065159"
    );
    assert_eq!((alias[2].1.as_str(), alias[2].2), ("379.068159 ms", true));
    assert_eq!((alias[3].0.as_str(), alias[3].2), ("SWDIO", true));
    assert_eq!(held, foot, "the form keeps its height");
}

/// Every change of testdata/view/edits.json, which the Open page's editor is held to as well
/// (web/e2e/editor.spec.ts), typed and pressed in the form: the file is the one the table gives
/// after each, whatever of an annotation the form can't show or offer.
#[test]
fn a_change_to_one_field_leaves_every_other_as_the_file_has_it() {
    use egui::accesskit::Role;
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
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();

    // What the form shows of each note: its channels, its measure, and whether its text's hint is
    // the generator's.
    let shows = |capture: &mut Scene| {
        let (nodes, texts) = capture.seen();
        let text = field(&nodes, "Text").rect;
        (
            field(&nodes, "Channels").label.clone(),
            field(&nodes, "Measure").value.clone(),
            drawn_in(&texts, "What the generator says", text),
        )
    };
    let mut text = file("hand");
    let mut on = "";
    for change in table["changes"].as_array().unwrap() {
        let of = |key: &str| change[key].as_str();
        let note = of("note").unwrap();
        if note != on {
            // Its measure is of a channel this version can't read, so no list shows it.
            if note == "of-e" {
                capture.press("Edit one…");
                capture.press(note);
            } else {
                capture.edit(note);
            }
            let expected = match note {
                "alias" => ("D", "None", false),
                "of-e" => ("Every channel", "E rate", false),
                _ => ("2 channels", "D jitter", false),
            };
            let (channels, measure, hinted) = shows(&mut capture);
            assert_eq!(
                (channels.as_str(), measure.as_str(), hinted),
                expected,
                "{note}"
            );
        }
        on = note;
        let value = of("value").unwrap_or_default();
        match of("field") {
            None => {}
            Some("channels") => {
                let picker = field(&capture.seen().0, "Channels").rect.center();
                capture.click(picker);
                let nodes = capture.seen().0;
                let choice = (nodes.iter()).find(|n| n.role == Role::CheckBox && n.label == value);
                capture.click(choice.unwrap().rect.center());
                capture.whole(vec![pressed(egui::Key::Escape)]);
            }
            Some(name @ ("paint" | "measure")) => {
                assert_eq!(value, "", "the table takes one out");
                let label = if name == "paint" { "Paint" } else { "Measure" };
                let list = field(&capture.seen().0, label).rect;
                capture.click(list.center());
                // The list opens under or over its field, its first choice None.
                let nodes = capture.seen().0;
                let none = (nodes.iter())
                    .find(|n| n.role != Role::ComboBox && n.label == "None")
                    .unwrap_or_else(|| panic!("{label}'s None"));
                capture.click(none.rect.center());
            }
            Some(name) => {
                let label = match name {
                    "label" => "Label",
                    "id" => "ID",
                    "start" => "Start",
                    "end" => "End",
                    "kind" => "Kind",
                    "text" => "Text",
                    other => panic!("{other}"),
                };
                capture.retype(label, value);
                if value.is_empty() {
                    capture.whole(vec![pressed(egui::Key::Backspace)]);
                }
            }
        }
        if let (Some(was), Some(is)) = (of("was"), of("is")) {
            assert_eq!(text.matches(was).count(), 1, "{was} is in the file once");
            text = text.replace(was, is);
        }
        let nodes = capture.seen().0;
        let apply = (nodes.iter())
            .find(|n| n.role == Role::Button && n.label == "Apply")
            .unwrap();
        capture.click(apply.rect.center());
        capture.landed();
        let doc = capture.annotating.editing.document().unwrap();
        assert_eq!(doc.problem(), None, "{change}");
        assert_eq!(doc.text(), text, "{change}");
    }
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

/// A generated annotation in the form is read-only. Name it opens a new alias of it, whose
/// empty Label, Kind and Text show the generated one's as hints, its id made from the label.
#[test]
fn name_it_opens_an_alias_with_the_generated_ones_words_as_hints() {
    let (_dir, recording) = events_copy();
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    capture.edit("events/ready");
    assert_eq!(capture.title(), "events/ready");
    let nodes = capture.seen().0;
    for label in ["Label", "ID", "Start", "Kind", "Text"] {
        assert!(field(&nodes, label).off, "{label} read-only");
    }
    assert_eq!(field(&nodes, "Label").value, "Target ready");
    // Times it can't change, in the list's words.
    assert_eq!(field(&nodes, "Start").value, "377.100000 ms");
    assert_eq!(field(&nodes, "End").value, "377.120000 ms");
    let apply = (nodes.iter())
        .find(|n| n.label == "Add" || n.label == "Apply")
        .unwrap();
    assert!(apply.off);
    capture.press("More for the annotation");
    capture.press("Name it");
    assert_eq!(capture.title(), "A name for events/ready");
    let (nodes, texts) = capture.seen();
    let (label, kind, text) = (
        field(&nodes, "Label"),
        field(&nodes, "Kind"),
        field(&nodes, "Text"),
    );
    assert_eq!((label.value.as_str(), label.off), ("", false));
    assert_eq!(kind.value, "");
    assert_eq!(text.value, "");
    assert!(
        drawn_in(&texts, "Target ready", label.rect),
        "the label's hint"
    );
    assert!(drawn_in(&texts, "event", kind.rect), "the kind's hint");
    assert!(
        drawn_in(&texts, "The target answers.", text.rect),
        "the text's hint"
    );
    assert_eq!(field(&nodes, "ID").value, "target-ready");
    assert_eq!(field(&nodes, "Start").value, "377.100000 ms");
    assert!(field(&nodes, "Start").off);
}

/// An alias's empty Label, Kind and Text are its own where the file gives them as empty: the form
/// shows no hint of the generated one's there. Neither drawing them nor a text typed and taken out
/// again is a change, so another annotation picked asks nothing. Its measure, a later version's with
/// no channel, reads by its name.
#[test]
fn an_aliass_empty_fields_show_no_hints_and_are_no_changes() {
    let (_dir, recording) = events_copy();
    let path = sidecar::beside(&recording);
    let hand = (fs::read_to_string(&path).unwrap()).replace("annotations/1\"", "annotations/1.4\"")
        + "\n[[annotation]]\nid = \"quiet\"\nref = \"events/ready\"\nlabel = \"\"\nkind = \"\"\n\
           text = \"\"\nmeasure = { what = \"ripple\", of = \"SWCLK\" }\n";
    fs::write(&path, &hand).unwrap();
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    capture.edit("quiet");
    let (nodes, texts) = capture.seen();
    for (label, hint) in [
        ("Label", "Target ready"),
        ("Kind", "event"),
        ("Text", "The target answers."),
    ] {
        let rect = field(&nodes, label).rect;
        assert!(!drawn_in(&texts, hint, rect), "{label} hints at {hint}");
    }
    assert_eq!(field(&nodes, "Measure").value, "ripple");
    capture.retype("Label", "Loud");
    capture.whole(vec![pressed_with(egui::Key::A, egui::Modifiers::COMMAND)]);
    capture.whole(vec![pressed(egui::Key::Backspace)]);
    capture.edit("events/ready");
    let doc = capture.annotating.editing.document().unwrap();
    assert!(!doc.asking(), "nothing changed");
    assert_eq!(doc.text(), hand);
    assert_eq!(capture.title(), "events/ready");
    // Another field's change leaves them empty.
    capture.edit("quiet");
    capture.retype("ID", "hush");
    let nodes = capture.whole(vec![]);
    capture.click(at(&nodes, "Apply").center());
    capture.landed();
    let doc = capture.annotating.editing.document().unwrap();
    assert_eq!(doc.problem(), None);
    assert_eq!(doc.text(), hand.replace("\"quiet\"", "\"hush\""));
}

/// The Channels picker says "Every channel" for none, the channel's name for one, and "n
/// channels" for several, as the web's; it filters as the reader types.
#[test]
fn the_channels_picker_says_every_channel_the_name_or_how_many() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New…");
    let says = |capture: &mut Scene| field(&capture.seen().0, "Channels").label.clone();
    assert_eq!(says(&mut capture), "Every channel");
    capture.press("Every channel");
    let tick = |capture: &mut Scene, name: &str| {
        let at = (capture.seen().0.into_iter())
            .find(|n| n.role == egui::accesskit::Role::CheckBox && n.label == name)
            .unwrap_or_else(|| panic!("{name}'s choice"))
            .rect
            .center();
        capture.click(at);
    };
    tick(&mut capture, "SWCLK");
    assert_eq!(says(&mut capture), "SWCLK");
    tick(&mut capture, "SWDIO");
    assert_eq!(says(&mut capture), "2 channels");
    tick(&mut capture, "SWCLK");
    assert_eq!(says(&mut capture), "SWDIO");
}

/// The Kind field offers the kinds the sidecar names that match what is typed, ranked as the
/// browser's lists rank theirs: a click takes one, and so does Enter on the one lit.
#[test]
fn the_kind_field_offers_the_sidecars_kinds_that_match() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New…");
    let kind = |capture: &mut Scene| {
        let nodes = capture.seen().0;
        let f = field(&nodes, "Kind");
        let offered: Vec<String> = (nodes.iter())
            .filter(|n| n.role == egui::accesskit::Role::Button && n.rect.top() >= f.rect.bottom())
            .filter(|n| {
                n.rect.left() >= f.rect.left() - 1.0 && n.rect.top() < f.rect.bottom() + 200.0
            })
            .map(|n| n.label.clone())
            .collect();
        (f.value.clone(), f.rect, offered)
    };
    let (_, field_at, _) = kind(&mut capture);
    capture.click(field_at.center());
    capture.whole(vec![egui::Event::Text("wa".into())]);
    let (typed, _, offered) = kind(&mut capture);
    assert_eq!(typed, "wa");
    assert_eq!(offered, ["wait"], "the kinds that match");
    let wait = (capture.seen().0.into_iter())
        .find(|n| n.role == egui::accesskit::Role::Button && n.label == "wait")
        .unwrap()
        .rect;
    capture.click(wait.center());
    assert_eq!(kind(&mut capture).0, "wait");
    capture.click(field_at.center());
    capture.whole(vec![pressed_with(egui::Key::A, egui::Modifiers::COMMAND)]);
    capture.whole(vec![egui::Event::Text("rese".into())]);
    assert_eq!(kind(&mut capture).2, ["reset"]);
    capture.whole(vec![pressed(egui::Key::Enter)]);
    assert_eq!(kind(&mut capture).0, "reset");
}

/// While editing, a note clicked in the lane goes into the form: a generated one read-only.
/// A row clicked in the list shows its annotation in the plot as a note's click does.
#[test]
fn a_notes_click_fills_the_form_and_a_rows_click_shows_it_in_the_plot() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.state.window = Window::At(377_150_000..377_260_000);
    capture.annotations();
    capture.edit("attach");
    capture.state.window = Window::At(377_150_000..377_260_000);
    capture.until("the lane's notes", |s| {
        s.viewer_answered() && !s.viewer_busy()
    });
    let out = capture.whole_output(vec![]);
    let note = text_at(&out, "ABORT write");
    out.drop_without_applying_deltas();
    let note = note.expect("a generated note drawn");
    capture.click(note);
    let id = capture.title();
    assert!(id.starts_with("swd/write/"), "{id}");
    capture.edit("attach");
    for _ in 0..5 {
        capture.whole(vec![]);
    }
    assert_eq!(capture.state.note.as_deref(), Some("attach"));
    let Window::At(window) = &capture.state.window else {
        panic!("a window");
    };
    assert!(
        window.start <= 376_719_436 && window.end >= 377_140_560,
        "{window:?} around attach"
    );
}

const PLOT: &str = "Plot. ← → pan, ↑ ↓ zoom, Home fits, Enter places a cursor, . takes A to the \
    next edge and > B, Esc clears";

/// Edit turns the part under the list into the form, and Done turns it back: the list stays where
/// it is. With nothing chosen that part says what to do.
#[test]
fn edit_turns_the_part_under_the_list_into_the_form_and_done_goes_back() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let says = |capture: &mut Scene, words: &str| {
        let nodes = capture.seen().0;
        nodes.iter().any(|n| n.label == words || n.value == words)
    };
    let hint = "Click a note in the list or over the plot.";
    assert!(says(&mut capture, hint) && !says(&mut capture, "Edit"));
    capture.press_row("attach");
    assert!(!says(&mut capture, hint) && !says(&mut capture, "Done"));
    let row = capture.show_row("attach").rect;
    capture.press("Edit");
    assert_eq!(capture.title(), "attach");
    assert!(!says(&mut capture, "Edit"));
    assert_eq!(capture.show_row("attach").rect, row);
    capture.press("Done");
    assert!(says(&mut capture, "Edit") && !says(&mut capture, "Done"));
    assert_eq!(capture.show_row("attach").rect, row);
}

/// Done asks about the form's changes first, and with Keep editing the form stays.
#[test]
fn done_asks_first_where_the_form_has_changes() {
    let (_dir, recording) = events_copy();
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New…");
    capture.retype("Label", "Mine");
    capture.press("Done");
    capture.answer("Keep editing");
    assert_eq!(field(&capture.seen().0, "Label").value, "Mine");
    capture.press("Done");
    capture.answer("Discard");
    capture.whole(vec![]);
    assert!(!capture.annotating.editor_open);
    assert_eq!(capture.annotating.editing.document().unwrap().notes(), 0);
    capture.press("New…");
    capture.retype("Label", "Mine");
    capture.press("Done");
    capture.answer("Apply");
    capture.landed();
    assert!(!capture.annotating.editor_open);
    assert_eq!(capture.annotating.editing.document().unwrap().notes(), 1);
    capture.catalog_holds("mine");
    let chosen = capture.navigating.navigation.selected_id();
    assert_eq!(chosen.as_deref(), Some("mine"), "the one written");
}

/// The form follows what is chosen elsewhere, a step here, asking first where it has changes; with
/// Keep editing the list goes back to the form's.
#[test]
fn the_form_follows_a_step_and_asks_first() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    capture.edit("dpidr-request");
    let step = |capture: &mut Scene, id: &str| {
        let to = capture.navigating.navigation.destination(id);
        let Capture {
            navigating,
            state,
            length,
            ..
        } = &mut capture.capture;
        navigating.show(state, id, to, *length);
        capture.whole(vec![]);
        capture.whole(vec![]);
    };
    step(&mut capture, "dpidr-ack");
    assert_eq!(capture.title(), "dpidr-ack");
    capture.retype("Label", "Acknowledged");
    step(&mut capture, "attach");
    capture.answer("Keep editing");
    capture.whole(vec![]);
    assert_eq!(capture.title(), "dpidr-ack");
    let chosen = capture.navigating.navigation.selected_id();
    assert_eq!(chosen.as_deref(), Some("dpidr-ack"));
    step(&mut capture, "attach");
    capture.answer("Discard");
    capture.whole(vec![]);
    assert_eq!(capture.title(), "attach");
    let chosen = capture.navigating.navigation.selected_id();
    assert_eq!(chosen.as_deref(), Some("attach"));
}

/// An annotation added shows in the graph's answer, the lane's page holding it, with no save:
/// the file stays as it was. Discarding takes it out again.
#[test]
fn an_applied_change_shows_in_the_lane_without_a_save() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (dir, recording) = identify_copy(true);
    let sidecar = dir.path().join("identify-swd.annotations.toml");
    let before = fs::read_to_string(&sidecar).unwrap();
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    // A window where the lane lays the new note out among the generated ones.
    capture.state.window = Window::At(376_990_000..377_110_000);
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New…");
    capture.press("Add");
    capture.landed();
    capture.lane_holds("annotation", true);
    capture.catalog_holds("annotation");
    assert_eq!(fs::read_to_string(&sidecar).unwrap(), before, "no save");
    assert!(capture.unsaved());
    capture.press("Discard changes…");
    capture.press("Discard changes");
    capture.landed();
    capture.lane_holds("annotation", false);
    assert!(!capture.unsaved());
}

/// The viewer reads an applied change on a worker: with the worker held, frames go on and
/// the lane keeps what it had; let go, the lane takes the change. One reached on the frame's
/// thread panics in the hold.
#[test]
fn annotate_runs_off_the_frame() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    // A window where the lane lays the new note out among the generated ones.
    capture.state.window = Window::At(376_990_000..377_110_000);
    capture.state.selection = Some(377_000_000..377_100_000);
    let held = annotation_edit::tests::hold(&capture.viewer);
    capture.press("New…");
    capture.press("Add");
    for _ in 0..20 {
        let nodes = capture.whole(vec![]);
        assert!(heard(&nodes).iter().any(|l| l == "Working…"), "held");
        assert!(!lane_ids(&capture).iter().any(|i| i == "annotation"));
    }
    drop(held);
    capture.landed();
    capture.lane_holds("annotation", true);
}

/// Save writes the file and opens nothing again: the window, the cursors, the selection and
/// the viewer stay as they are.
#[test]
fn save_keeps_the_view_and_reopens_nothing() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (dir, recording) = identify_copy(true);
    let sidecar = dir.path().join("identify-swd.annotations.toml");
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New…");
    capture.press("Add");
    capture.landed();
    let window = Window::At(376_900_000..377_300_000);
    capture.state.window = window.clone();
    capture.cursors.place_at(377_010_000);
    capture.cursors.place_at(377_020_000);
    capture.state.selection = Some(377_030_000..377_040_000);
    let viewer = Arc::clone(&capture.viewer);
    capture.press("Save");
    capture.landed();
    assert!(!capture.unsaved());
    let saved = fs::read_to_string(&sidecar).unwrap();
    assert!(saved.contains("id = \"annotation\""), "{saved}");
    assert_eq!(capture.state.window, window);
    assert_eq!(
        capture.cursors.ticks(),
        [Some(377_010_000), Some(377_020_000)]
    );
    assert_eq!(capture.state.selection, Some(377_030_000..377_040_000));
    assert!(Arc::ptr_eq(&viewer, &capture.viewer), "the same viewer");
    assert_eq!(capture.sidecar_path(), Some(sidecar.as_path()));
    assert_eq!(
        capture.save_state().as_deref(),
        Some("Saved identify-swd.annotations.toml")
    );
}

/// A copy of the recording with its notes opens as the view stands.
#[test]
fn a_copy_saved_with_the_notes_opens_as_the_view_stands() {
    let (dir, recording) = identify_copy(false);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    capture.lanes.remove(0);
    let window = Window::At(376_900_000..377_300_000);
    capture.state.window = window.clone();
    let to = dir.path().join("copy.tickwave");
    crate::testing::set_save_to(&capture.ctx, to.clone());
    capture.press("File");
    capture.press("Save a copy of the recording with the notes…");
    capture.landed();
    let copy = Capture::open(&capture.ctx, to, None).ok().unwrap();
    assert_eq!(copy.rows(), [1]);
    assert_eq!(copy.state.window, window);
}

/// New… takes the selection; else a point at cursor A; with neither, the web's words and no
/// form.
#[test]
fn new_annotation_takes_the_selection_else_cursor_a_else_says_so() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let times = |capture: &Capture| {
        let doc = capture.annotating.editing.document().unwrap();
        doc.draft_times().map(|(s, e)| (s.to_owned(), e.to_owned()))
    };
    capture.press("New…");
    let said = capture.failure();
    assert_eq!(said.as_deref(), Some(annotation_edit::NO_SPAN));
    assert_eq!(times(&capture), None, "no form");
    capture.cursors.place_at(377_050_000);
    capture.press("New…");
    assert_eq!(
        times(&capture),
        Some(("377.050000 ms".into(), String::new()))
    );
    // The new one untouched, New… takes the selection in its place.
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New…");
    assert_eq!(
        times(&capture),
        Some(("377.000000 ms".into(), "377.100000 ms".into()))
    );
}

/// The save state at the foot while the form is open, in the web's words: nothing until there is a
/// note, then that it's not saved and where Save puts it, then "Saved" and the recording's file
/// until the next change.
#[test]
fn the_save_state_reads_changed_then_saved() {
    let (_dir, recording) = identify_copy(false);
    let mut capture = Scene::open(recording.clone(), None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let state = |capture: &mut Scene| {
        let says = heard(&capture.whole(vec![]));
        (says.into_iter()).find(|l| l.starts_with("Saved ") || l.starts_with("Changes not saved"))
    };
    assert_eq!(state(&mut capture), None);
    let changed = Some("Changes not saved: Save puts them in the recording");
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New…");
    capture.press("Add");
    capture.landed();
    assert_eq!(state(&mut capture).as_deref(), changed);
    capture.press("Save");
    capture.landed();
    assert_eq!(
        state(&mut capture).as_deref(),
        Some("Saved identify-swd.tickwave")
    );
    assert!(!capture.unsaved());
    capture.press("New…");
    capture.press("Add");
    capture.landed();
    assert_eq!(state(&mut capture).as_deref(), changed);
    capture.press("Done");
    assert_eq!(capture.save_state().as_deref(), changed);
    // The recording on its own has the notes saved, and not the one since.
    let mut again = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    again.annotations();
    assert_eq!(again.annotating.editing.document().unwrap().notes(), 1);
}

/// While the form is open the lane of notes stays, though the capture has no annotation, and says
/// so: the web's `EMPTY_LANE`. The tab alone brings no lane.
#[test]
fn the_lane_stays_while_editing_and_says_when_empty() {
    let (_dir, recording) = identify_copy(false);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    let words = |capture: &mut Scene| {
        let out = capture.whole_output(vec![]);
        let said = (out.shapes.iter())
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == EMPTY_LANE));
        out.drop_without_applying_deltas();
        said
    };
    for _ in 0..5 {
        assert!(!words(&mut capture), "no lane, the tab shut");
    }
    capture.annotations();
    for _ in 0..5 {
        assert!(!words(&mut capture), "no lane, no form");
    }
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New…");
    let t = Instant::now();
    while !words(&mut capture) {
        assert!(t.elapsed() < Duration::from_secs(20), "the lane's words");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A capture opened with no annotation, given one in the editor: once the editor closes, the
/// lane stays and shows it, as it would for a capture opened with it.
#[test]
fn a_lane_given_its_first_note_in_the_editor_stays_once_it_closes() {
    let (_dir, recording) = identify_copy(false);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.state.window = Window::At(376_990_000..377_110_000);
    let bare = capture.first_row();
    capture.annotations();
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New…");
    capture.retype("Label", "Idle before the read");
    capture.press("Add");
    capture.landed();
    capture.catalog_holds("idle-before-the-read");
    capture.press("Done");
    let drawn = |capture: &mut Scene| {
        let out = capture.whole_output(vec![]);
        let note = text_at(&out, "Idle before the read");
        out.drop_without_applying_deltas();
        note
    };
    let t = Instant::now();
    while drawn(&mut capture).is_none() {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the note in the lane"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!capture.annotating.editor_open);
    assert!(
        capture.first_row().top() > bare.top(),
        "the lane over the rows"
    );
}

/// A capture opened with no annotation, the form opened and closed with nothing applied: the lane
/// goes with the form.
#[test]
fn a_lane_never_given_a_note_goes_when_the_editor_closes() {
    let (_dir, recording) = identify_copy(false);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.catalogued();
    let bare = capture.first_row();
    capture.annotations();
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New…");
    capture.whole(vec![]);
    assert!(
        capture.first_row().top() > bare.top(),
        "the lane while editing"
    );
    capture.press("Done");
    for _ in 0..10 {
        assert_eq!(capture.first_row(), bare, "no lane");
    }
}

/// In a short window the form takes the list's place and scrolls over its acts: its last field
/// comes into the panel, and the acts and the line saying what went wrong stay where they are.
#[test]
fn the_form_scrolls_over_its_acts() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let size = egui::vec2(1600.0, 600.0);
    let mut capture = Scene::open(recording, None, size);
    capture.annotations();
    capture.navigating.navigation.select_id("attach");
    capture.press("Edit");
    // A start that doesn't read: Apply says why, under the form.
    let nodes = capture.whole(vec![]);
    let start = at(&nodes, "Start");
    assert!(start.bottom() < size.y, "Start in reach: {start:?}");
    capture.click(egui::pos2(start.right() + 120.0, start.center().y));
    let all = pressed_with(egui::Key::A, egui::Modifiers::COMMAND);
    capture.whole(vec![all]);
    capture.whole(vec![egui::Event::Text("soon".into())]);
    capture.press("Apply");
    capture.landed();
    let problem = (capture.annotating.editing.document().unwrap().problem())
        .expect("Apply says why")
        .to_owned();
    let nodes = capture.whole(vec![]);
    let kept =
        |nodes: &[(String, egui::Rect)]| ["Apply", "Done", &problem].map(|label| *at(nodes, label));
    let (stay, says) = (kept(&nodes), kept(&nodes)[2]);
    assert!(stay[0].bottom() < size.y - FOOT, "{:?}", stay[0]);
    assert!(says.bottom() <= stay[0].top(), "{says:?} over the acts");
    let last = |nodes: &[(String, egui::Rect)]| at(nodes, "Text").bottom();
    assert!(last(&nodes) > says.top(), "the form runs past its room");
    let body = egui::pos2(size.x - 300.0, at(&nodes, "Label").center().y);
    for _ in 0..20 {
        let nodes = capture.whole(vec![]);
        if last(&nodes) <= says.top() {
            assert_eq!(kept(&nodes), stay, "they stay");
            return;
        }
        capture.turn(body, -200.0);
    }
    panic!("Text never in the panel");
}

/// The status at the foot where no problem shows: what the navigation is under way with, else the
/// save state while there are changes not saved, the form open or shut, else what reading the
/// annotations left out. The capture
/// is unavailable.tickwave with a sidecar of its own holding a note on V, a channel this
/// version can't read: left out by the sidecar given at open and by the previewed one alike.
#[test]
fn the_foot_says_the_state_only_while_unsaved() {
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("unavailable.tickwave");
    fs::copy(fixture("unavailable.tickwave"), &recording).unwrap();
    let ctx = context();
    let id = Viewer::open(&ctx, &recording)
        .unwrap()
        .recording(|r| r.content_id())
        .unwrap();
    fs::write(
        sidecar::beside(&recording),
        format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n\
             [[annotation]]\nid = \"on-v\"\nstart = 1000\nchannels = [\"V\"]\n"
        ),
    )
    .unwrap();
    let mut capture = Scene::new(&ctx, recording, None, egui::vec2(1600.0, 900.0));
    assert_eq!(capture.failure(), None);
    capture.catalogued();
    let left = Some("1 left out of the annotations".to_owned());
    assert_eq!(capture.status_line(), left);
    capture.annotations();
    capture.state.selection = Some(10_000..20_000);
    capture.press("New…");
    capture.press("Add");
    capture.landed();
    capture.catalog_holds("annotation");
    let unsaved = Some("Changes not saved");
    assert_eq!(capture.status_line().as_deref(), unsaved, "the form open");
    capture.press("Done");
    assert_eq!(capture.status_line().as_deref(), unsaved, "and shut");
    capture.navigating.target = Some("annotation".into());
    assert_eq!(
        capture.status_line().as_deref(),
        Some("Reading annotations…")
    );
    capture.navigating.target = None;
    capture.press("Save");
    capture.landed();
    assert!(!capture.unsaved());
    assert_eq!(capture.status_line(), left, "saved: no state words");
}

/// New annotation keeps its place as the state line goes from saying nothing to "Changes
/// not saved".
#[test]
fn the_editors_controls_hold_their_place_as_the_state_line_fills() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let nodes = capture.whole(vec![]);
    assert_eq!(capture.save_state(), None, "says nothing");
    let before = *at(&nodes, "New…");
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New…");
    capture.press("Add");
    capture.landed();
    let nodes = capture.whole(vec![]);
    assert_eq!(capture.save_state().as_deref(), Some("Changes not saved"));
    assert_eq!(*at(&nodes, "New…"), before);
}

/// The editor keeps its width as its form changes, an alias's, with no span, and a span's,
/// so the plot beside it doesn't move.
#[test]
fn the_plot_holds_its_place_as_the_form_changes() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    let plot = |capture: &mut Scene| *at(&capture.whole(vec![]), PLOT);
    let none = plot(&mut capture);
    capture.edit("first-wait");
    let alias = plot(&mut capture);
    capture.edit("attach");
    let span = plot(&mut capture);
    assert_eq!(alias, none);
    assert_eq!(span, none);
}
