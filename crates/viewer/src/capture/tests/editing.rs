//! The annotation editor beside the plot, and the lane of notes while it is open.

use super::*;

/// The editor's list: every annotation in sidecar order, the hand-written file's then the
/// generator's lines, each in the web's words (`renderList`): "id · kind · label", its times,
/// and "names X" for an alias or "from src, named Y" for a generated one. The expected rows
/// are identify-swd.annotations.toml's and identify-swd.swd.jsonl's, read by hand. The row
/// drawn says the same.
#[test]
fn the_editors_list_holds_every_annotation_in_sidecar_order() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    let rows = capture.annotating.editing.document().unwrap().rows();
    // 8 hand-written, and the generator file's 688 lines less its first.
    assert_eq!(rows.len(), 8 + 687);
    let ids: Vec<&str> = (rows.iter().take(9))
        .map(|r| r[0].split(" · ").next().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "first-wait",
            "attach",
            "line-reset",
            "jtag-to-swd",
            "dpidr-read",
            "dpidr-request",
            "dpidr-ack",
            "reset-clock",
            "swd/reset/376719436"
        ]
    );
    let row = |what: &str, when: &str, from: &str| -> [String; 3] {
        [what.into(), when.into(), from.into()]
    };
    assert_eq!(
        rows[0],
        row(
            "first-wait · wait · The target answers WAIT",
            "379.065159 ms to 379.068159 ms",
            "names swd/wait/379065159"
        )
    );
    assert_eq!(
        rows[1],
        row(
            "attach · attach · Attaching: line reset, select, line reset, then the first read",
            "376.719436 ms to 377.140560 ms",
            ""
        )
    );
    assert_eq!(
        rows[8],
        row(
            "swd/reset/376719436 · reset · line reset, 51 clocks",
            "376.719436 ms to 376.774581 ms",
            "from swd, named line-reset"
        )
    );
    assert_eq!(
        rows[10],
        row(
            "swd/reset/376944982 · reset · line reset, 51 clocks",
            "376.944982 ms to 377.000125 ms",
            "from swd"
        )
    );
    let nodes = capture.whole(vec![]);
    assert!(
        nodes.iter().any(|(l, _)| l
            == "first-wait · wait · The target answers WAIT, 379.065159\u{a0}ms to \
                379.068159\u{a0}ms, names swd/wait/379065159"),
        "{nodes:?}"
    );
}

/// ↑ and ↓ beside a hand-written row move it in the file; the first can't go up. A generated
/// row has neither.
#[test]
fn the_arrows_move_a_hand_written_annotation() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    let nodes = capture.seen().0;
    let arrow = |label: &str| (nodes.iter()).find(|n| n.label == label).map(|n| n.off);
    assert_eq!(
        arrow("Move up: first-wait"),
        Some(true),
        "the first can't go up"
    );
    assert_eq!(arrow("Move down: first-wait"), Some(false));
    capture.press("Move down: first-wait");
    capture.landed();
    let order = |capture: &Capture| {
        let text = capture
            .annotating
            .editing
            .document()
            .unwrap()
            .text()
            .to_owned();
        (
            text.find("id = \"attach\"").unwrap(),
            text.find("id = \"first-wait\"").unwrap(),
        )
    };
    let (attach, first) = order(&capture);
    assert!(attach < first, "moved down");
    let rows = capture.annotating.editing.document().unwrap().rows();
    assert!(rows[0][0].starts_with("attach · "), "{:?}", rows[0]);
    assert!(rows[1][0].starts_with("first-wait · "), "{:?}", rows[1]);
    capture.press("Move up: first-wait");
    capture.landed();
    let (attach, first) = order(&capture);
    assert!(first < attach, "and up again");
    // The form follows the annotation it shows as it moves: Apply then changes that one.
    capture.press_row("attach");
    capture.press("Move up: attach");
    capture.landed();
    let rows = capture.annotating.editing.document().unwrap().rows();
    assert!(rows[0][0].starts_with("attach · "), "{:?}", rows[0]);
    capture.retype("Label", "Attaching");
    let nodes = capture.whole(vec![]);
    let apply = (nodes.iter())
        .filter(|(l, _)| l == "Apply")
        .map(|(_, r)| *r)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    capture.click(apply.center());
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
    // The last hand-written row and the first generated one, in view together: arrows on the
    // one, none on the other, and the last can't go down.
    let (_, nodes) = capture.show_row("swd/reset/376719436");
    let has = |label: &str| nodes.iter().any(|(l, _)| l == label);
    assert!(
        has("Move up: reset-clock") && has("Move down: reset-clock"),
        "{nodes:?}"
    );
    assert!(!has("Move up: swd/reset/376719436") && !has("Move down: swd/reset/376719436"));
    let last = (capture.seen().0.into_iter()).find(|n| n.label == "Move down: reset-clock");
    assert!(last.unwrap().off, "the last can't go down");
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
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    let before = capture
        .annotating
        .editing
        .document()
        .unwrap()
        .text()
        .to_owned();
    let asked = |capture: &Capture| capture.annotating.editing.document().unwrap().asking();
    // Unchanged: nothing asked.
    capture.press_row("attach");
    assert_eq!(capture.title(), "attach");
    capture.press_row("dpidr-read");
    assert!(!asked(&capture));
    assert_eq!(capture.title(), "dpidr-read");
    // Keep editing.
    capture.retype("Label", "Reading DPIDR");
    capture.press_row("attach");
    assert!(asked(&capture));
    let said = heard(&capture.whole(vec![]));
    assert!(said.iter().any(|l| l == annotation_edit::ASK), "{said:?}");
    capture.answer("Keep editing");
    assert!(!asked(&capture));
    assert_eq!(capture.title(), "dpidr-read");
    let nodes = capture.seen().0;
    assert_eq!(field(&nodes, "Label").value, "Reading DPIDR");
    // Discard.
    capture.press_row("attach");
    capture.answer("Discard");
    assert_eq!(capture.title(), "attach");
    assert_eq!(
        capture.annotating.editing.document().unwrap().text(),
        before
    );
    // Apply.
    capture.retype("Label", "Attach");
    capture.press_row("first-wait");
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
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    let form = |capture: &mut Scene| {
        let nodes = capture.seen().0;
        let f = |label: &str| {
            let n = field(&nodes, label);
            (n.label.clone(), n.value.clone(), n.off)
        };
        let foot = field(&nodes, "Text").rect.bottom();
        ([f("Label"), f("Start"), f("End"), f("Channels")], foot)
    };
    capture.press_row("attach");
    let (span, foot) = form(&mut capture);
    assert_eq!(span[1].1, "376.719436 ms");
    assert!(!span[1].2 && !span[2].2 && !span[3].2, "{span:?}");
    assert_eq!(span[3].0, "2 channels");
    capture.press_row("first-wait");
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
    fs::write(Sidecar::adjacent(&recording), file("hand")).unwrap();
    fs::write(dir.path().join("every.gen.jsonl"), file("generated")).unwrap();
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();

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
            capture.press_row(note);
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
    fs::write(Sidecar::adjacent(&recording), hand).unwrap();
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
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    capture.press_row("events/ready");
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
    capture.press("⋯");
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
    let path = Sidecar::adjacent(&recording);
    let hand = (fs::read_to_string(&path).unwrap()).replace("annotations/1\"", "annotations/1.4\"")
        + "\n[[annotation]]\nid = \"quiet\"\nref = \"events/ready\"\nlabel = \"\"\nkind = \"\"\n\
           text = \"\"\nmeasure = { what = \"ripple\", of = \"SWCLK\" }\n";
    fs::write(&path, &hand).unwrap();
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    capture.press_row("quiet");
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
    capture.press_row("events/ready");
    let doc = capture.annotating.editing.document().unwrap();
    assert!(!doc.asking(), "nothing changed");
    assert_eq!(doc.text(), hand);
    assert_eq!(capture.title(), "events/ready");
    // Another field's change leaves them empty.
    capture.press_row("quiet");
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
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New annotation");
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
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New annotation");
    let kind = |capture: &mut Scene| {
        let nodes = capture.seen().0;
        let f = field(&nodes, "Kind");
        let offered: Vec<String> = (nodes.iter())
            .filter(|n| n.role == egui::accesskit::Role::Button && n.rect.top() >= f.rect.bottom())
            .filter(|n| {
                n.rect.left() >= f.rect.left() - 1.0 && n.rect.top() < f.rect.bottom() + 200.0
            })
            // The list's arrows lie under the form too.
            .filter(|n| !n.label.starts_with("Move "))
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
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.state.window = Window::At(377_150_000..377_260_000);
    capture.edit();
    capture.catalogued();
    let out = capture.whole_output(vec![]);
    let note = text_at(&out, "ABORT write");
    out.drop_without_applying_deltas();
    let note = note.expect("a generated note drawn");
    capture.click(note);
    let id = capture.title();
    assert!(id.starts_with("swd/write/"), "{id}");
    capture.press_row("attach");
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

const PLOT: &str = "Plot. ← → pan, ↑ ↓ zoom, Home fits, Enter places a cursor, . takes it to the \
    next edge, Esc clears";

/// Edit opens the editor beside the plot and, pressed again, closes it; the Annotations
/// panel has no Edit annotations… of its own.
#[test]
fn edit_opens_and_closes_the_editor_beside_the_plot() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.navigating.navigation.open = true;
    let closed = heard(&capture.whole(vec![]));
    assert!(
        !closed.iter().any(|l| l == "Edit annotations"),
        "{closed:?}"
    );
    assert!(
        !closed.iter().any(|l| l == "Edit annotations…"),
        "{closed:?}"
    );
    capture.edit();
    let nodes = capture.whole(vec![]);
    let title = at(&nodes, "Edit annotations");
    assert!(
        title.left() > at(&nodes, PLOT).right() - 1.0,
        "beside the plot"
    );
    capture.press("Edit");
    let shut = heard(&capture.whole(vec![]));
    assert!(!shut.iter().any(|l| l == "Edit annotations"), "{shut:?}");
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
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    // A window where the lane lays the new note out among the generated ones.
    capture.state.window = Window::At(376_990_000..377_110_000);
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New annotation");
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
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    // A window where the lane lays the new note out among the generated ones.
    capture.state.window = Window::At(376_990_000..377_110_000);
    capture.state.selection = Some(377_000_000..377_100_000);
    let held = annotation_edit::tests::hold(&capture.viewer);
    capture.press("New annotation");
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
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New annotation");
    capture.press("Add");
    capture.landed();
    let window = Window::At(376_900_000..377_300_000);
    capture.state.window = window.clone();
    capture.cursors.place_at(377_010_000);
    capture.cursors.place_at(377_020_000);
    capture.state.selection = Some(377_030_000..377_040_000);
    let viewer = Arc::clone(&capture.viewer);
    capture.press("Save sidecar");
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

/// Save a copy's capture opens as the view stands while the editor is open.
#[test]
fn a_copy_saved_from_the_editor_opens_as_the_view_stands() {
    let (dir, recording) = identify_copy(false);
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    capture.lanes.remove(0);
    let window = Window::At(376_900_000..377_300_000);
    capture.state.window = window.clone();
    let to = dir.path().join("copy.tickwave");
    crate::testing::set_save_to(&capture.ctx, to.clone());
    capture.press("Save a copy");
    capture.press("Capture with sidecar…");
    capture.landed();
    let copy = Capture::open(&capture.ctx, to, None).ok().unwrap();
    assert_eq!(copy.rows(), [1]);
    assert_eq!(copy.state.window, window);
}

/// New annotation takes the selection; else a point at cursor A; with neither, the web's
/// words and no form.
#[test]
fn new_annotation_takes_the_selection_else_cursor_a_else_says_so() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    let times = |capture: &Capture| {
        let doc = capture.annotating.editing.document().unwrap();
        doc.draft_times().map(|(s, e)| (s.to_owned(), e.to_owned()))
    };
    capture.press("New annotation");
    let said = heard(&capture.whole(vec![]));
    assert!(
        said.iter().any(|l| l == annotation_edit::NO_SPAN),
        "{said:?}"
    );
    assert_eq!(times(&capture), None, "no form");
    capture.cursors.place_at(377_050_000);
    capture.press("New annotation");
    assert_eq!(
        times(&capture),
        Some(("377.050000 ms".into(), String::new()))
    );
    // The new one untouched, New annotation takes the selection in its place: the button,
    // over the form's title that says the same.
    capture.state.selection = Some(377_000_000..377_100_000);
    let nodes = capture.whole(vec![]);
    let button = (nodes.iter())
        .filter(|(l, _)| l == "New annotation")
        .map(|(_, r)| *r)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    capture.click(button.center());
    assert_eq!(
        times(&capture),
        Some(("377.000000 ms".into(), "377.100000 ms".into()))
    );
}

/// The save state line, a polite live region under the editor's head, in the web's words: a
/// sidecar started here reads as not saved yet through its changes until its first save, then
/// "Saved" and the file until the next change, then "Changes not saved". With the editor
/// closed, the capture gives the same words for the toolbar.
#[test]
fn the_save_state_reads_new_then_saved_then_changed() {
    let (_dir, recording) = identify_copy(false);
    let mut capture = Scene::desktop(recording.clone(), None, egui::vec2(1600.0, 900.0));
    capture.edit();
    let state = |capture: &mut Scene| {
        // Taken before the output drops: dropped as a failing assertion unwinds, an output
        // that carries texture changes aborts the run.
        let out = capture.whole_output(vec![]);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        // The label, not the text run inside it.
        let line = (update.nodes.iter())
            .filter(|(_, n)| n.role() == egui::accesskit::Role::Label)
            .find(|(_, n)| {
                let words = n.label().or(n.value()).unwrap_or_default();
                words.starts_with("New sidecar")
                    || words.starts_with("Saved ")
                    || words == "Changes not saved"
            })
            .map(|(_, n)| {
                let words = n.label().or(n.value()).unwrap_or_default().to_owned();
                (words, n.live())
            });
        out.drop_without_applying_deltas();
        line.map(|(words, live)| {
            assert_eq!(live, Some(egui::accesskit::Live::Polite));
            words
        })
    };
    assert_eq!(
        state(&mut capture).as_deref(),
        Some("New sidecar, not saved yet")
    );
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New annotation");
    capture.press("Add");
    capture.landed();
    assert_eq!(
        state(&mut capture).as_deref(),
        Some("New sidecar, not saved yet")
    );
    capture.press("Save sidecar");
    capture.landed();
    assert_eq!(
        state(&mut capture).as_deref(),
        Some("Saved identify-swd.annotations.toml")
    );
    let saved = recording.with_file_name("identify-swd.annotations.toml");
    assert_eq!(
        capture.sidecar_path(),
        Some(saved.as_path()),
        "read from now on"
    );
    capture.press("New annotation");
    capture.press("Add");
    capture.landed();
    assert_eq!(state(&mut capture).as_deref(), Some("Changes not saved"));
    capture.press("Edit");
    assert_eq!(capture.save_state().as_deref(), Some("Changes not saved"));
}

/// While the editor is open the lane of notes stays, though the capture has no annotation,
/// and says so: the web's `EMPTY_LANE`. Closed, the lane goes with nothing to show.
#[test]
fn the_lane_stays_while_editing_and_says_when_empty() {
    let (_dir, recording) = identify_copy(false);
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    let words = |capture: &mut Scene| {
        let out = capture.whole_output(vec![]);
        let said = (out.shapes.iter())
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == EMPTY_LANE));
        out.drop_without_applying_deltas();
        said
    };
    for _ in 0..5 {
        assert!(!words(&mut capture), "no lane, the editor closed");
    }
    capture.edit();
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
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.state.window = Window::At(376_990_000..377_110_000);
    let bare = capture.first_row();
    capture.edit();
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New annotation");
    capture.retype("Label", "Idle before the read");
    capture.press("Add");
    capture.landed();
    capture.catalog_holds("idle-before-the-read");
    capture.press("Edit");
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

/// A capture opened with no annotation, the editor opened and closed with nothing applied:
/// the lane goes with the editor.
#[test]
fn a_lane_never_given_a_note_goes_when_the_editor_closes() {
    let (_dir, recording) = identify_copy(false);
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.catalogued();
    let bare = capture.first_row();
    capture.edit();
    assert!(
        capture.first_row().top() > bare.top(),
        "the lane while editing"
    );
    capture.press("Edit");
    for _ in 0..10 {
        assert_eq!(capture.first_row(), bare, "no lane");
    }
}

/// In a short window the editor's body scrolls under its head: the form's last field and the
/// line saying what went wrong come into the panel, and the head and the state line stay put.
#[test]
fn the_editors_body_scrolls_under_its_head() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let size = egui::vec2(1600.0, 600.0);
    let mut capture = Scene::desktop(recording, None, size);
    capture.edit();
    capture.press_row("attach");
    // The body back at its top, the list's row picked.
    let top = egui::pos2(size.x - EDITOR_WIDTH / 2.0, 150.0);
    for _ in 0..4 {
        capture.turn(top, 400.0);
    }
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
    let head = *at(&nodes, "Edit annotations");
    assert!(
        at(&nodes, "Text").bottom() > size.y,
        "the form runs past the foot"
    );
    let body = egui::pos2(size.x - EDITOR_WIDTH / 2.0, at(&nodes, "Label").center().y);
    let inside = |nodes: &[(String, egui::Rect)], label: &str| {
        (nodes.iter()).any(|(l, r)| l == label && r.bottom() <= size.y && r.top() > head.bottom())
    };
    for _ in 0..20 {
        let nodes = capture.whole(vec![]);
        if inside(&nodes, "Text") && inside(&nodes, &problem) {
            assert_eq!(*at(&nodes, "Edit annotations"), head, "the head stays");
            return;
        }
        capture.turn(body, -200.0);
    }
    let nodes = capture.whole(vec![]);
    panic!("Text and {problem:?} never in the panel: {nodes:?}");
}

/// The toolbar's status line where no problem shows: what the navigation is under way with,
/// else, with the editor closed, the save state while there are changes not saved, else what
/// reading the annotations left out. Saved, or the editor open, it says no state. The capture
/// is unavailable.tickwave with a sidecar of its own holding a note on V, a channel this
/// version can't read: left out by the sidecar given at open and by the previewed one alike.
#[test]
fn the_toolbar_says_the_state_only_while_unsaved() {
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("unavailable.tickwave");
    fs::copy(fixture("unavailable.tickwave"), &recording).unwrap();
    let ctx = context(true);
    let id = Viewer::open(&ctx, &recording)
        .unwrap()
        .recording(|r| r.content_id())
        .unwrap();
    fs::write(
        Sidecar::adjacent(&recording),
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
    capture.edit();
    capture.state.selection = Some(10_000..20_000);
    capture.press("New annotation");
    capture.press("Add");
    capture.landed();
    capture.catalog_holds("annotation");
    assert_eq!(capture.status_line(), left, "the editor says it");
    capture.press("Edit");
    assert_eq!(capture.status_line().as_deref(), Some("Changes not saved"));
    capture.navigating.target = Some("annotation".into());
    assert_eq!(
        capture.status_line().as_deref(),
        Some("Reading annotations…")
    );
    capture.navigating.target = None;
    capture.press("Edit");
    capture.press("Save sidecar");
    capture.landed();
    capture.press("Edit");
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
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    let nodes = capture.whole(vec![]);
    assert_eq!(capture.save_state(), None, "says nothing");
    let before = *at(&nodes, "New annotation");
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New annotation");
    capture.press("Add");
    capture.landed();
    let nodes = capture.whole(vec![]);
    assert_eq!(capture.save_state().as_deref(), Some("Changes not saved"));
    assert_eq!(*at(&nodes, "New annotation"), before);
}

/// The editor keeps its width as its form changes, an alias's, with no span, and a span's,
/// so the plot beside it doesn't move.
#[test]
fn the_plot_holds_its_place_as_the_form_changes() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::desktop(recording, None, egui::vec2(1600.0, 900.0));
    capture.edit();
    let plot = |capture: &mut Scene| *at(&capture.whole(vec![]), PLOT);
    let none = plot(&mut capture);
    capture.press_row("first-wait");
    let alias = plot(&mut capture);
    capture.press_row("attach");
    let span = plot(&mut capture);
    assert_eq!(alias, none);
    assert_eq!(span, none);
}
