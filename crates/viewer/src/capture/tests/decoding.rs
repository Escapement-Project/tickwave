//! The decode: bound again as the sidecar changes, its decoders in the sidecar, and its record
//! line.

use escapement_tickwave_decode::Factory;
use escapement_tickwave_decode::recipe::{Entry, Recipe};
use escapement_tickwave_egui::{Look, Progress};

use super::*;
use crate::capture::decoding::record_job;
use crate::testing::Recorder;

/// An alias of a decoded item added in the editor resolves: the decode binds again in place,
/// as it binds a sidecar's aliases only as it starts, once, the item the panel shows still
/// selected.
#[test]
fn an_alias_added_binds_the_decode_again() {
    if !generated("decoding.bundle.tickwave") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("decoding.bundle.tickwave");
    fs::copy(fixture("decoding.bundle.tickwave"), &recording).unwrap();
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.state.window = Window::At(377_000_000..377_600_000);
    let t = Instant::now();
    loop {
        capture.whole(vec![]);
        let (decode, state) = capture.decoding.decode.as_mut().unwrap();
        if let Ok(Some(_)) = decode.select_citation(state, "wire/transfer/377230978") {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "the item selected");
        std::thread::sleep(Duration::from_millis(2));
    }
    let selected = capture.decoding.decode.as_ref().unwrap().1.panel.selected;
    let starts = capture.decoding.starts;
    capture.annotations();
    capture.state.selection = Some(377_200_000..377_300_000);
    capture.press("New…");
    let nodes = capture.whole(vec![]);
    let reference = at(&nodes, "Reference");
    let field = egui::pos2(reference.right() + 120.0, reference.center().y);
    capture.click(field);
    let typed = egui::Event::Text("wire/transfer/377230978".into());
    capture.whole(vec![typed]);
    capture.press("Add");
    capture.landed();
    // An alias, not a span: resolved by the decode, from the start of the transfer that
    // holds the citation's tick (377.230478 ms, as the Selected panel says).
    let t = Instant::now();
    loop {
        let marks = capture.navigating.navigation.marks();
        let alias = (marks.iter().flat_map(|m| &m.aliases))
            .find(|(_, a)| a.id == "annotation")
            .map(|(_, a)| (a.start, a.end));
        if let Some((start, Some(_))) = alias {
            assert_eq!(start, 377_230_478);
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the alias resolved: {alias:?}"
        );
        capture.whole(vec![]);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(capture.decoding.starts, starts + 1, "bound again once");
    let now = capture.decoding.decode.as_ref().unwrap().1.panel.selected;
    assert_eq!(now, selected, "the item still selected");
}

/// An alias the decode resolved stays resolved through a change that leaves the aliases as
/// they were: the decode, which says what changed only once, isn't started again, and the
/// catalog read again takes what it said from the one before.
#[test]
fn a_resolved_alias_stays_resolved_through_a_reload() {
    if !generated("decoding.bundle.tickwave") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("decoding.bundle.tickwave");
    fs::copy(fixture("decoding.bundle.tickwave"), &recording).unwrap();
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.state.window = Window::At(377_000_000..377_600_000);
    let resolved = |capture: &Capture| {
        let marks = capture.navigating.navigation.marks();
        (marks.iter().flat_map(|m| &m.aliases))
            .any(|(_, a)| a.id == "first-read" && a.end.is_some())
    };
    capture.until("first-read resolved", |c| resolved(c));
    capture.annotations();
    capture.state.selection = Some(377_200_000..377_300_000);
    capture.press("New…");
    capture.press("Add");
    capture.landed();
    capture.catalog_holds("annotation");
    for _ in 0..10 {
        capture.whole(vec![]);
    }
    assert!(resolved(&capture), "first-read after the reload");
}

/// An alias whose reference an edit changes to an item no decode holds keeps no place of the
/// item it cited before, in any frame from the one that reads the catalog again: the decode
/// bound again says where the new one is.
#[test]
fn an_alias_whose_reference_changed_waits_and_keeps_no_old_place() {
    if !generated("decoding.bundle.tickwave") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("decoding.bundle.tickwave");
    fs::copy(fixture("decoding.bundle.tickwave"), &recording).unwrap();
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    capture.state.window = Window::At(377_000_000..377_600_000);
    let current = Some((Look::Current, 377_094_557));
    capture.until("first-read resolved", |c| {
        c.navigating
            .navigation
            .alias("first-read")
            .and_then(|a| a.1)
            == current
    });
    let (old, _) = capture.navigating.navigation.alias("first-read").unwrap();
    assert_eq!(old, "wire/transfer/377095057");
    capture.annotations();
    capture.navigating.navigation.select_id("first-read");
    capture.press("Edit");
    let nodes = capture.whole(vec![]);
    let reference = at(&nodes, "Reference");
    capture.click(egui::pos2(reference.right() + 120.0, reference.center().y));
    let all = pressed_with(egui::Key::A, egui::Modifiers::COMMAND);
    capture.whole(vec![all]);
    let typed = egui::Event::Text("wire/transfer/1".into());
    capture.whole(vec![typed]);
    capture.press("Apply");
    capture.landed();
    capture.until("the catalog read again", |c| {
        c.navigating.navigation.alias("first-read").map(|a| a.0) == Some("wire/transfer/1")
    });
    // Until the decode bound again says the item isn't there, every frame: unbound, then
    // pending at the citation's tick, then missing there.
    let t = Instant::now();
    loop {
        let (_, state) = capture.navigating.navigation.alias("first-read").unwrap();
        if state == Some((Look::Missing, 1)) {
            break;
        }
        assert!(
            matches!(state, None | Some((Look::Pending, 1))),
            "{state:?}"
        );
        assert!(t.elapsed() < Duration::from_secs(20), "first-read missing");
        capture.whole(vec![]);
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The decoders as the reader changes them go into the document's `[[decode]]` tables,
/// read first where nothing had read it, and the viewer reads them; the decode, which
/// changed in place, isn't started again by its own tables coming back.
#[test]
fn a_decoder_added_in_the_dialog_goes_into_the_sidecar() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording.clone(), None, egui::vec2(1400.0, 900.0));
    assert!(capture.decoding.decode.is_none());
    capture.tabs.show(Tab::Decoders);
    capture.press("Add decoder…");
    capture.heard_until("the dialog", |said| said.iter().any(|l| l == "SWD"));
    capture.press("SWD");
    capture.press("Save");
    // The dialog binds the change in place: no decode starts.
    let starts = capture.decoding.starts;
    let t = Instant::now();
    let text = loop {
        capture.whole(vec![]);
        if let Some(doc) = capture.annotating.editing.document()
            && doc.text().contains("[[decode]]")
        {
            break doc.text().to_owned();
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the tables in the document"
        );
        std::thread::sleep(Duration::from_millis(2));
    };
    assert!(text.contains("decoder = \"swd\""), "{text}");
    assert!(
        text.contains("id = \"first-wait\""),
        "the sidecar read first: {text}"
    );
    capture.landed();
    let tables = capture.viewer.recording(|r| r.analyses().unwrap().0);
    assert_eq!(tables.len(), 1, "the viewer reads them");
    assert_eq!(tables[0].decoder, "swd");
    let opens = opened_with(&recording).len();
    for _ in 0..30 {
        capture.whole(vec![]);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(opened_with(&recording).len(), opens, "nor opened again");
    assert_eq!(capture.decoding.starts, starts, "not started again");
    let (decode, _) = capture.decoding.decode.as_ref().unwrap();
    assert_eq!(decode.recipe(), capture.decoding.recipe);
    assert_eq!(capture.save_state().as_deref(), Some("Changes not saved"));
}

/// A decoder this viewer lacks is left out and named, and the rest decode. A change in the dialog
/// leaves its table's text in the document as the file has it.
#[test]
fn a_decoder_the_viewer_lacks_is_named_and_a_change_keeps_its_table() {
    let (_dir, recording) = identify_copy(false);
    let lacking = "\n# Kept.\n[[decode]]\nid = \"swo\"\ndecoder = \"itm\"\nversion = 3   # later\n\
                   inputs = { transfers = { analysis = \"swd\" } }\nsettings = { ports = [\"a\"] }\n";
    let swd = "\n[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
               inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
    let head = format!("format = \"tickwave-annotations/1.1\"\nrecording_id = \"{CONTENT}\"\n");
    fs::write(sidecar::beside(&recording), format!("{head}{lacking}{swd}")).unwrap();
    let mut capture = Scene::open(recording, None, egui::vec2(1400.0, 900.0));
    capture.until("bound", |c| {
        c.decoding
            .decode
            .as_ref()
            .is_some_and(|(d, _)| matches!(d.progress(), Progress::Running(_)))
    });
    let lanes = |c: &Scene| match c.decoding.decode.as_ref().unwrap().0.progress() {
        Progress::Running(lanes) => lanes.len(),
        other => panic!("{other:?}"),
    };
    assert_eq!(lanes(&capture), 1, "SWD's");
    let said = "Decoders: decode \"swo\" does not bind: swo: no decoder itm of major version 3; \
                this tickwave has no decoder of that name";
    assert_eq!(capture.failure().as_deref(), Some(said));
    capture.tabs.show(Tab::Decoders);
    capture.press("Add decoder…");
    capture.heard_until("the dialog", |said| {
        said.iter().any(|l| l == "ADIv5 on SWD")
    });
    capture.press("ADIv5 on SWD");
    capture.press("Save");
    capture.until("the tables written", |c| c.unsaved());
    capture.landed();
    let text = (capture.annotating.editing.document().unwrap().text()).to_owned();
    assert!(text.contains("decoder = \"adiv5\""), "{text}");
    assert!(text.contains(lacking), "{text}");
    assert_eq!(lanes(&capture), 2);
}

/// A sidecar's `[[decode]]` table that breaks a rule is left out of the view, so a change in the
/// dialog can't write it back: the document refuses the change, naming it, and stays as it was.
#[test]
fn a_decoders_change_is_refused_where_it_would_drop_a_broken_table() {
    let (_dir, recording) = identify_copy(false);
    let text = format!(
        "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{CONTENT}\"\n\
         [[decode]]\nid = \"broken\"\ndecoder = \"swd\"\nversion = 1\n\
         inputs = {{ SWCLK = \"NOPE\", SWDIO = \"SWDIO\" }}\n"
    );
    fs::write(sidecar::beside(&recording), &text).unwrap();
    let mut capture = Scene::open(recording, None, egui::vec2(1400.0, 900.0));
    capture.add_swd();
    let says = "The decoders' change can't go into the sidecar: decode \"broken\": input \"SWCLK\": \
                no channel \"NOPE\"";
    capture.until("refused", |c| c.status_line().as_deref() == Some(says));
    let doc = capture.annotating.editing.document().unwrap();
    assert_eq!(doc.text(), text);
}

/// Decoders that can't be written as tables are refused as a change the file can't take:
/// the sidecar is read first, nothing is written, and with the editor closed the toolbar says
/// why. No recipe fails `recipe_text` (every setting is a bool, a whole number, a string, a
/// list of whole numbers or a finite decimal), so the refusal is handed in as the capture
/// hands it on.
#[test]
fn decoders_that_cant_be_written_say_why() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    assert!(matches!(capture.annotating.editing, Editing::Idle));
    let ctx = capture.ctx.clone();
    capture.write_recipe(&ctx, Err("the recipe: a value TOML can't hold".into()));
    let says = "The decoders' change can't go into the sidecar: the recipe: a value TOML \
                can't hold";
    let t = Instant::now();
    while capture.status_line().as_deref() != Some(says) {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "{:?}",
            capture.status_line()
        );
        capture.whole(vec![]);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!capture.unsaved(), "nothing written");
    capture.annotations();
    let said = heard(&capture.whole(vec![]));
    assert!(said.iter().any(|l| l == says), "{said:?}");
}

/// Discard after a decoder change puts the decoders back with the text: the decode takes the
/// sidecar's (none here), nothing is unsaved, and nothing is written back.
#[test]
fn discarding_a_decoder_change_puts_the_decoders_back() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1400.0, 900.0));
    capture.add_swd();
    capture.until("the tables written", |c| c.unsaved());
    capture.annotations();
    capture.press("Discard changes…");
    capture.press("Discard changes");
    capture.landed();
    for _ in 0..30 {
        capture.whole(vec![]);
        std::thread::sleep(Duration::from_millis(2));
    }
    let (decode, _) = capture.decoding.decode.as_ref().unwrap();
    assert_eq!(decode.recipe(), Recipe::default(), "the sidecar's decoders");
    assert_eq!(capture.decoding.recipe, Recipe::default());
    assert!(!capture.unsaved(), "nothing written back");
    let text = capture
        .annotating
        .editing
        .document()
        .unwrap()
        .text()
        .to_owned();
    assert!(!text.contains("[[decode]]"), "{text}");
}

/// A decoder change that comes while another change is under way waits for it and goes in
/// after: the annotation added and the decoder's table both land.
#[test]
fn a_decoder_change_during_another_goes_in_after_it() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let mut capture = Scene::open(recording, None, egui::vec2(1400.0, 900.0));
    capture.annotations();
    let held = crate::testing::hold(&capture.viewer);
    capture.state.selection = Some(377_000_000..377_100_000);
    capture.press("New…");
    capture.press("Add");
    capture.add_swd();
    capture.until("the decoders queued", |c| {
        c.annotating.editing.document().unwrap().queued()
    });
    let text = capture
        .annotating
        .editing
        .document()
        .unwrap()
        .text()
        .to_owned();
    assert!(
        !text.contains("id = \"annotation\""),
        "the Add still under way"
    );
    drop(held);
    let t = Instant::now();
    let text = loop {
        capture.whole(vec![]);
        let doc = capture.annotating.editing.document().unwrap();
        if doc.text().contains("[[decode]]") && !doc.queued() {
            break doc.text().to_owned();
        }
        assert!(t.elapsed() < Duration::from_secs(20), "both landed");
        std::thread::sleep(Duration::from_millis(2));
    };
    capture.landed();
    assert!(text.contains("id = \"annotation\""), "{text}");
    assert!(text.contains("decoder = \"swd\""), "{text}");
    let (decode, _) = capture.decoding.decode.as_ref().unwrap();
    assert_eq!(decode.recipe(), capture.decoding.recipe);
}

/// A sidecar whose decoders are an inline array can't take the dialog's change: the state
/// says so in the web's words, and the change stays in the view.
#[test]
fn a_decoders_change_the_sidecar_cant_take_says_so() {
    let (dir, recording) = identify_copy(false);
    fs::write(
        sidecar::beside(&recording),
        format!(
            "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{CONTENT}\"\n\
             decode = [{{ id = \"wire\", decoder = \"swd\", version = 1, inputs = {{ SWCLK = \
             \"SWCLK\", SWDIO = \"SWDIO\" }} }}]\n"
        ),
    )
    .unwrap();
    let mut capture = Scene::open(recording, None, egui::vec2(1400.0, 900.0));
    capture.until("bound", |c| {
        c.decoding
            .decode
            .as_ref()
            .is_some_and(|(d, _)| matches!(d.progress(), Progress::Running(_)))
    });
    // The decoders as the sidecar gives them aren't written back: nothing has read it.
    assert!(matches!(capture.annotating.editing, Editing::Idle));
    capture.tabs.show(Tab::Decoders);
    capture.press("Add decoder…");
    capture.heard_until("the dialog", |said| {
        said.iter().any(|l| l == "ADIv5 on SWD")
    });
    capture.press("ADIv5 on SWD");
    capture.press("Save");
    let lead = "The decoders' change can't go into the sidecar: ";
    let t = Instant::now();
    let line = loop {
        capture.whole(vec![]);
        if let Some(line) = capture.status_line().filter(|l| l.starts_with(lead)) {
            break line;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "{:?}",
            capture.status_line()
        );
        std::thread::sleep(Duration::from_millis(2));
    };
    assert!(line.len() > lead.len(), "and why: {line}");
    assert!(!capture.unsaved(), "the file as it was");
    let (decode, _) = capture.decoding.decode.as_ref().unwrap();
    assert_eq!(decode.recipe().analyses.len(), 2, "the view keeps it");
    drop(dir);
}

/// The decode's opener reads the sidecar the viewer reads as it opens, not as the decode
/// started: a change that doesn't start the decode again is in what it opens next.
#[test]
fn the_decodes_opener_reads_the_documents_text_as_it_opens() {
    if !generated("decoding.bundle.tickwave") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("decoding.bundle.tickwave");
    fs::copy(fixture("decoding.bundle.tickwave"), &recording).unwrap();
    let mut capture = Scene::open(recording.clone(), None, egui::vec2(1600.0, 900.0));
    capture.annotations();
    capture.state.selection = Some(377_200_000..377_300_000);
    capture.press("New…");
    capture.press("Add");
    capture.landed();
    let opens = opened_with(&recording).len();
    let (decode, _) = capture.decoding.decode.as_ref().unwrap();
    decode.reopen().unwrap();
    let opened = opened_with(&recording);
    assert_eq!(opened.len(), opens + 1, "opened again, in place");
    let text = capture
        .annotating
        .editing
        .document()
        .unwrap()
        .text()
        .to_owned();
    assert_eq!(opened.last().unwrap().as_deref(), Some(text.as_str()));
    assert!(text.contains("id = \"annotation\""));
}

/// With no decode, the Decoders menu offers "Add decoder…" where it offered "Enable decoding",
/// and one press starts a decode of none and opens the decoder dialog once it binds.
#[test]
fn add_decoder_with_no_decode_opens_the_dialog_in_one_press() {
    let mut capture = Scene::open(fixture("energy.tickwave"), None, egui::vec2(1400.0, 900.0));
    assert!(capture.decoding.decode.is_none());
    let at = |nodes: &[(String, egui::Rect)], label: &str| {
        (nodes.iter())
            .find(|(l, _)| l == label)
            .map(|(_, r)| r.center())
            .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
    };
    capture.tabs.show(Tab::Decoders);
    let nodes = capture.whole(vec![]);
    assert!(
        nodes.iter().all(|(l, _)| l != "Enable decoding"),
        "{nodes:?}"
    );
    capture.click(at(&nodes, "Add decoder…"));
    assert!(capture.decoding.decode.is_some(), "a decode of none");
    let t = Instant::now();
    loop {
        let nodes = capture.whole(vec![]);
        // The dialog's heading over what can be added.
        if nodes.iter().any(|(l, _)| l == "Add decoder") {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the dialog: {nodes:?}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    // What is typed goes to the list, with no press on its field, and Cancel stays by the list.
    capture.whole(vec![]);
    let nodes = capture.whole(vec![]);
    let last = at(&nodes, "Clock").y;
    let cancel = at(&nodes, "Cancel").y;
    assert!(
        cancel - last < 200.0,
        "Cancel at {cancel}, a choice at {last}"
    );
    capture.whole(vec![egui::Event::Text("uart".to_owned())]);
    let nodes = capture.whole(vec![]);
    assert!(nodes.iter().any(|(l, _)| l == "UART"), "{nodes:?}");
    assert!(nodes.iter().all(|(l, _)| l != "Clock"), "{nodes:?}");
}

/// identify-swd with its decoders and no decode record: the line above the plot says so in
/// plain words, the record's own as its hover text, and keeps its row once the decode lets go
/// of the file, so the graph doesn't move; with no decoder there is no row.
#[test]
fn the_record_line_says_why_the_decode_runs_from_the_start() {
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("capture.tickwave");
    fs::copy(fixture("identify-swd.tickwave"), &recording).unwrap();
    let ctx = context();
    ctx.global_style_mut(|s| {
        s.interaction.tooltip_delay = 0.0;
        s.interaction.show_tooltips_only_when_still = false;
    });
    let size = egui::vec2(1400.0, 900.0);
    let mut bare = Scene::new(&ctx, recording.clone(), None, size);
    let top = |nodes: &[(String, egui::Rect)]| {
        let plot = nodes.iter().find(|(l, _)| l.starts_with("Plot."));
        plot.expect("the plot").1.top()
    };
    let unrecorded = top(&bare.whole(vec![]));
    fs::write(
        sidecar::beside(&recording),
        format!(
            r#"format = "tickwave-annotations/1.1"
recording_id = "{CONTENT}"

[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = {{ SWCLK = "SWCLK", SWDIO = "SWDIO" }}

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = {{ transfers = {{ analysis = "wire" }} }}

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
inputs = {{ accesses = {{ analysis = "adi" }} }}
"#
        ),
    )
    .unwrap();
    let mut capture = Scene::new(&ctx, recording, None, size);
    let said = "Decoded from the start, as the recording has no decode record";
    let deadline = Instant::now() + Duration::from_secs(60);
    let nodes = loop {
        let nodes = capture.whole(vec![]);
        if nodes.iter().any(|(l, _)| l == said) {
            break nodes;
        }
        assert!(Instant::now() < deadline, "no record line in {nodes:?}");
        std::thread::sleep(Duration::from_millis(10));
    };
    let recorded = top(&nodes);
    assert!(recorded > unrecorded, "{recorded} under {unrecorded}");
    let line = *at(&nodes, said);
    capture.whole(vec![egui::Event::PointerMoved(line.center())]);
    let hovered = capture.whole(vec![]);
    at(&hovered, "decode record: none; decoded");
    capture.decoding.decode.as_ref().unwrap().0.release();
    let released = capture.whole(vec![]);
    assert!(!released.iter().any(|(l, _)| l == said));
    assert_eq!(top(&released), recorded);
    // A decode with no analyses has no line, and the last decode's row goes with it.
    capture.decode_with(&ctx, Recipe::default());
    assert_eq!(top(&capture.whole(vec![])), unrecorded);
}

/// The record line's share decoded is set in the figures font, and the rest in words.
#[test]
fn the_record_lines_share_is_in_figures() {
    let ctx = egui::Context::default();
    let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
    let said = "Decoding from the start, 37 %, as the recording has no decode record";
    let mut sections = vec![];
    ctx.run_ui(egui::RawInput::default(), |ui| {
        let job = record_job(said, ui, &palette);
        sections = (job.sections.iter())
            .map(|s| (s.byte_range.start.0..s.byte_range.end.0, &s.format.font_id))
            .map(|(range, font)| (said[range].to_owned(), *font == palette.figures))
            .collect();
    })
    .drop_without_applying_deltas();
    assert_eq!(
        sections,
        [
            ("Decoding from the start, ".to_owned(), false),
            ("37 %".into(), true),
            (", as the recording has no decode record".into(), false),
        ]
    );
}

/// A sidecar's table whose decoder a module gives is left out, and the toolbar says why, until the
/// decoders the window has loaded are given to the capture: it decodes then, with nothing changed in
/// the document.
#[test]
fn a_table_a_modules_decoder_reads_decodes_once_the_window_has_it() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let (_dir, recording) = identify_copy(true);
    let hand = recording.with_extension("annotations.toml");
    let table = "\n[[decode]]\nid = \"theirs\"\ndecoder = \"test/swd\"\nversion = 1\n\
                 inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
    let text = fs::read_to_string(&hand).unwrap() + table;
    let text = text.replacen(
        "\"tickwave-annotations/1\"",
        "\"tickwave-annotations/1.1\"",
        1,
    );
    fs::write(&hand, text).unwrap();
    let mut capture = Scene::open(recording, None, egui::vec2(1400.0, 900.0));
    capture.until("the table left out", |c| {
        (c.failure()).is_some_and(|why| why.contains("no module loaded here has it"))
    });
    let swd = escapement_tickwave_decoders::swd::factory();
    let mut d = (**swd.definition()).clone();
    d.name = "test/swd".into();
    let mut with = escapement_tickwave_decoders::recipe::registry();
    let theirs = Factory::by_input(d, move |_| swd.clone());
    with.decoders.push(Entry::new("test/swd", theirs));
    capture.take_registry(&Arc::new(with));
    capture.until("decoding", |c| {
        let decode = c.decoding.decode.as_ref().unwrap();
        matches!(decode.0.progress(), Progress::Running(lanes) if lanes.len() == 1)
    });
    assert_eq!(capture.failure(), None);
    assert_eq!(capture.save_state(), None, "nothing written");
}

/// The reader's decoders read on in a finished recording with the sidecar it has, which the one
/// followed hadn't.
#[test]
fn decoders_read_a_finished_recording_with_its_sidecar() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("growing.tickwave");
    let mut recorder = Recorder::new(path.clone());
    recorder.write(2_000);
    let ctx = egui::Context::default();
    let source = Source::File(path.clone());
    let mut capture = Capture::open_or_follow(&ctx, source, None, dir.path()).unwrap();
    let uart = "[[decode]]\nid = \"uart\"\ndecoder = \"uart\"\nversion = 1\n\
                inputs = { line = \"CLK\" }\nsettings = { baud = 1000000 }\n";
    capture.decode_with(&ctx, Recipe::parse(uart).unwrap());
    recorder.finish();
    let copy = dir.path().join("copy.tickwave");
    fs::copy(&path, &copy).unwrap();
    let id = Capture::open(&ctx, copy, None).unwrap().id();
    let hand =
        format!("# Its own.\nformat = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n");
    fs::write(dir.path().join("growing.annotations.toml"), &hand).unwrap();
    let t = Instant::now();
    let its_own =
        |read: Option<Option<String>>| read.flatten().is_some_and(|s| s.contains("# Its"));
    while !its_own(opened_with(&path).pop()) {
        capture.keep_following(&ctx, false);
        assert!(t.elapsed() < HANGS, "{:?}", opened_with(&path));
        std::thread::sleep(Duration::from_millis(2));
    }
}
