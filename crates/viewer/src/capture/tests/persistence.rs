//! The persistence views a sidecar declares: the picker, and the readout while one shows.

use escapement_tickwave_egui::Folded;
use escapement_tickwave_egui::view::persistence::readout_words;

use super::*;
use crate::capture::folding::{NO_TABLE, PERSISTENCE, PICKER_NAME};
use crate::lines::{Line, figures, words};

/// The overlaid fixture's sidecar with two persistence views, "en" (EN's edges, no label) and
/// "rails" (labelled Rails), and `more` after them, written into `dir`.
fn tabled_sidecar(dir: &Path, more: &str) -> PathBuf {
    let bytes = fs::read(fixture("overlaid.tickwave")).unwrap();
    let id = escapement_tickwave_egui::view::format::decode::Footer::parse_file(&bytes)
        .unwrap()
        .header
        .content_id;
    let text = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
         [[persistence]]\nid = \"en\"\nanchor = \"EN:edge\"\naround = \"-2ms..4ms\"\n\
         traces = [{{ channel = \"EN\" }}]\n\n\
         [[persistence]]\nid = \"rails\"\nlabel = \"Rails\"\nanchor = \"EN:edge\"\n\
         around = \"-2ms..4ms\"\nscale = \"shared\"\n\
         traces = [{{ channel = \"V5\" }}, {{ channel = \"V3\" }}]\n{more}"
    );
    let path = dir.join("tabled.annotations.toml");
    fs::write(&path, text).unwrap();
    path
}

/// The overlaid fixture opened with `tabled_sidecar`, on a screen 1400 by 900.
pub(super) fn tabled(dir: &Path) -> Scene {
    let sidecar = tabled_sidecar(dir, "");
    Scene::open(
        fixture("overlaid.tickwave"),
        Some(sidecar),
        egui::vec2(1400.0, 900.0),
    )
}

/// The drawn text `text`'s rect, the first from the top.
fn drawn_text(texts: &[(String, egui::Rect)], text: &str) -> Option<egui::Rect> {
    texts.iter().find(|(t, _)| t == text).map(|(_, r)| *r)
}

/// Whole frames until the persistence view's fold is complete.
pub(super) fn folded_whole(scene: &mut Scene) -> Folded {
    scene.until("the fold complete", |s| {
        s.folding.folded.as_ref().is_some_and(|f| f.complete)
    });
    scene.whole(vec![]);
    scene.folding.folded.clone().unwrap()
}

/// The picker, the toolbar's last control, offers the sidecar's tables where it declares any:
/// "Persistence" while the rows show, None and each table's label in its list, the label of
/// one without its own its traces' names. Picked, the table shows; None brings the rows back.
/// The fixture's own sidecar declares none, and no picker shows.
#[test]
fn the_picker_shows_the_sidecars_tables_and_none_goes_back() {
    let mut plain = Scene::open(
        fixture("overlaid.tickwave"),
        None,
        egui::vec2(1400.0, 900.0),
    );
    let (_, texts) = plain.seen();
    assert!(
        drawn_text(&texts, PERSISTENCE).is_none(),
        "no picker without tables"
    );

    let dir = tempfile::tempdir().unwrap();
    let mut scene = tabled(dir.path());
    assert_eq!(
        scene.folding.tables,
        [
            ("en".to_owned(), "EN".to_owned()),
            ("rails".to_owned(), "Rails".to_owned())
        ]
    );
    let (nodes, texts) = scene.seen();
    let picker = drawn_text(&texts, PERSISTENCE).expect("the picker");
    // The picker's node, by its name: AccessKit's nodes come in no set order.
    fn node(nodes: &[Node]) -> Option<&Node> {
        (nodes.iter()).find(|n| n.role == egui::accesskit::Role::ComboBox && n.label == PICKER_NAME)
    }
    let combo = |nodes: &[Node]| node(nodes).map(|n| n.rect);
    let box_was = combo(&nodes).expect("the picker's node");
    assert!(
        box_was.contains(picker.center()),
        "{box_was:?} holds {picker:?}"
    );
    // A screen reader hears what the control is, then what it shows.
    let named = |nodes: &[Node]| node(nodes).map(|n| n.value.clone());
    assert_eq!(named(&nodes).as_deref(), Some(PERSISTENCE));
    scene.click(picker.center());
    let (_, texts) = scene.seen();
    for item in [NO_TABLE, "EN", "Rails"] {
        assert!(
            drawn_text(&texts, item).is_some(),
            "{item} in the list: {texts:?}"
        );
    }
    scene.click(drawn_text(&texts, "Rails").unwrap().center());
    assert_eq!(scene.folding.persistence.as_deref(), Some("rails"));
    let f = folded_whole(&mut scene);
    assert_eq!(f.id, "rails");
    let (nodes, texts) = scene.seen();
    let shown = drawn_text(&texts, "Rails").expect("the picker says the table");
    assert_eq!(
        combo(&nodes),
        Some(box_was),
        "the picker holds its place and width"
    );
    assert_eq!(named(&nodes).as_deref(), Some("Rails"));
    scene.click(shown.center());
    let (_, texts) = scene.seen();
    let none = (texts.iter()).rfind(|(t, _)| t == NO_TABLE).unwrap().1;
    scene.click(none.center());
    assert_eq!(scene.folding.persistence, None);
    scene.whole(vec![]);
    assert!(scene.folding.folded.is_none());
}

/// While a table shows, the stepper and the strip keep their room and draw nothing: the picker
/// after the stepper and the readout row under the strip stay where they were. The View menu's
/// Fit item says the web's words.
#[test]
fn the_stepper_and_strip_keep_their_room_under_a_table() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = tabled(dir.path());
    scene.catalogued();
    let combos = |nodes: &[Node]| {
        (nodes.iter())
            .filter(|n| n.role == egui::accesskit::Role::ComboBox)
            .count()
    };
    let (nodes, texts) = scene.seen();
    let picker = drawn_text(&texts, PERSISTENCE).unwrap();
    let clear = at_node(&nodes, "Clear");
    assert_eq!(combos(&nodes), 2, "the stepper's kind and the picker");
    scene.folding.show_table(Some("en".into()));
    folded_whole(&mut scene);
    let (nodes, texts) = scene.seen();
    assert_eq!(combos(&nodes), 1, "the stepper draws nothing");
    assert_eq!(
        drawn_text(&texts, "EN").map(|r| r.left()),
        Some(picker.left())
    );
    assert_eq!(at_node(&nodes, "Clear"), clear, "the readout row stays");
    // Zoom in, then the Fit item in the web's words: the window around each occurrence.
    scene.view_item("Zoom in");
    let zoomed = scene.folding.folded.as_ref().unwrap().window.clone();
    assert!(zoomed.end - zoomed.start < 6000, "{zoomed:?}");
    scene.view_item(FIT_AROUND);
    assert_eq!(scene.folding.folded.as_ref().unwrap().window, -2000..4000);
}

/// The node labelled `label`'s rect, the parts of a node's label after a no-break space
/// aside.
fn at_node(nodes: &[Node], label: &str) -> egui::Rect {
    (nodes.iter())
        .find(|n| n.label == label)
        .map(|n| n.rect)
        .unwrap_or_else(|| panic!("{label} in the nodes"))
}

/// While a table shows, the readout row holds the view's cursor line in `readout_words`'
/// words, A, B and B − A from the anchor; the Measurements panel holds its selection's line;
/// Copy copies both; Clear clears the view's marks. The rows' cursors stay unplaced.
#[test]
fn the_readout_and_panel_say_the_views_marks_from_the_anchor() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = tabled(dir.path());
    scene.folding.show_table(Some("en".into()));
    let f = folded_whole(&mut scene);
    assert_eq!(f.cursors, [None, None]);
    scene.tabs.show(Tab::Measure);
    let (nodes, _) = scene.seen();
    let plot = at_node(&nodes, "Clear");
    // Two clicks on the plot: A, then B, a third and two thirds across what the panel leaves of the
    // window.
    let wide = 800.0;
    let y = plot.top() - 200.0;
    for x in [0.3, 0.6] {
        scene.click(egui::pos2(wide * x, y));
    }
    scene.whole(vec![]);
    let [a, b] = scene.folding.folded.as_ref().unwrap().cursors;
    let (a, b) = (a.expect("A placed"), b.expect("B placed"));
    let said = readout_words(Some(a), Some(b), None, scene.timebase, scene.cursor_step);
    let labels = heard(&scene.whole(vec![]));
    for (name, value) in &said[0] {
        let label = format!("{name}  {value}").replace('\u{a0}', " ");
        assert!(labels.contains(&label), "{label:?} in {labels:?}");
        assert!(
            value.contains("from the anchor") || *name == "B \u{2212} A",
            "{value}"
        );
    }
    assert!(
        scene.cursors.ticks().iter().all(Option::is_none),
        "the rows' cursors unplaced"
    );
    // The view keeps its cursors as they are: no time there is a button to type over.
    let typed = |n: &Node| n.role == egui::accesskit::Role::Button && n.label.contains("  ");
    assert!(!scene.seen().0.iter().any(typed));
    // A selection by a Shift-drag across the plot: its line in the panel.
    scene.whole(vec![egui::Event::ModifiersChanged(egui::Modifiers::SHIFT)]);
    let (from, to) = (egui::pos2(wide * 0.4, y), egui::pos2(wide * 0.5, y));
    scene.whole(vec![egui::Event::PointerMoved(from)]);
    scene.whole(vec![egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::SHIFT,
    }]);
    for k in 1..=5 {
        let p = from + (to - from) * (k as f32 / 5.0);
        scene.whole(vec![egui::Event::PointerMoved(p)]);
    }
    scene.whole(vec![egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::SHIFT,
    }]);
    scene.whole(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
    let sel = scene
        .folding
        .folded
        .as_ref()
        .unwrap()
        .selection
        .clone()
        .expect("selected");
    let span = readout_words(
        None,
        None,
        Some((sel.start, sel.end)),
        scene.timebase,
        scene.cursor_step,
    );
    let line = Line(
        span[0]
            .iter()
            .flat_map(|(n, v)| [words(*n), figures(v.clone())])
            .collect(),
    );
    let (_, texts) = scene.seen();
    assert!(
        texts
            .iter()
            .any(|(t, _)| t.replace('\u{a0}', " ").contains("duration")),
        "{texts:?}"
    );
    // Copy: the cursor line, then the selection's.
    let copy = at_node(&scene.seen().0, "Copy");
    let mut copied = Vec::new();
    for events in click(copy.center()) {
        let out = scene.whole_output(events);
        copied.extend(copy_texts(&out));
        out.drop_without_applying_deltas();
    }
    let cursor = Line(
        said[0]
            .iter()
            .flat_map(|(n, v)| [words(*n), figures(v.clone())])
            .collect(),
    );
    assert_eq!(copied, [format!("{}\n{}", cursor.text(), line.text())]);
    // Clear: the view's marks go, through the key the graph takes.
    scene.press("Clear");
    scene.whole(vec![]);
    let f = scene.folding.folded.clone().unwrap();
    assert_eq!((f.cursors, f.selection), ([None, None], None));
}

/// A capture asked for a table by `--persistence` shows it; one the sidecar lacks shows the
/// rows, and the toolbar's line says why. With no channel chosen, the table shows all the same.
#[test]
fn the_flag_shows_a_table_or_says_the_sidecar_lacks_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = tabled(dir.path());
    scene.open_at(OpenAt {
        persistence: Some("rails".into()),
        ..OpenAt::default()
    });
    assert_eq!(scene.folding.persistence.as_deref(), Some("rails"));
    assert_eq!(scene.failure(), None);
    (scene.rows.traces, scene.rows.lanes) = (Vec::new(), Vec::new());
    assert_eq!(folded_whole(&mut scene).id, "rails");
    let mut scene = tabled(dir.path());
    scene.open_at(OpenAt {
        persistence: Some("nothing".into()),
        ..OpenAt::default()
    });
    assert_eq!(scene.folding.persistence, None);
    assert_eq!(
        scene.failure().as_deref(),
        Some("Persistence: the sidecar has no [[persistence]] table \"nothing\"")
    );
}

/// Open annotations from a file… over a capture showing a table keeps it where the new sidecar declares it,
/// and shows the rows where it doesn't, saying why; a capture opened anew starts at the rows.
/// The sidecar read again after an edit drops a table it no longer has, alike.
#[test]
fn a_sidecar_without_the_shown_table_goes_back_to_the_rows_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut shown = tabled(dir.path());
    shown.folding.show_table(Some("rails".into()));
    let mut kept = tabled(dir.path());
    assert_eq!(kept.folding.persistence, None, "opened anew at the rows");
    kept.carry_table(&shown);
    assert_eq!(kept.folding.persistence.as_deref(), Some("rails"));
    let other = dir.path().join("other");
    fs::create_dir(&other).unwrap();
    let bytes = fs::read(fixture("overlaid.tickwave")).unwrap();
    let id = escapement_tickwave_egui::view::format::decode::Footer::parse_file(&bytes)
        .unwrap()
        .header
        .content_id;
    let bare = other.join("bare.annotations.toml");
    fs::write(
        &bare,
        format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n"),
    )
    .unwrap();
    let mut dropped = Scene::open(
        fixture("overlaid.tickwave"),
        Some(bare.clone()),
        egui::vec2(1400.0, 900.0),
    );
    dropped.carry_table(&shown);
    assert_eq!(dropped.folding.persistence, None);
    let said = "Persistence: the sidecar has no [[persistence]] table \"rails\"";
    assert_eq!(dropped.failure().as_deref(), Some(said));
    // The viewer takes another sidecar, as an edit's preview has it take: read again, the
    // table it no longer declares goes.
    let text = fs::read_to_string(&bare).unwrap();
    shown.viewer.annotate(Some((&text, &[]))).unwrap();
    let capture = &mut shown.capture;
    (capture.folding).read_tables(&capture.viewer, &capture.channels);
    assert_eq!(shown.folding.persistence, None);
    assert_eq!(shown.failure().as_deref(), Some(said));
    assert!(shown.folding.tables.is_empty());
}

/// The tables are read again as an edit lands in the viewer: an annotation added in the
/// editor, the tables the capture held cleared beforehand, are back once it lands.
#[test]
fn an_edit_landing_reads_the_tables_again() {
    let dir = tempfile::tempdir().unwrap();
    let sidecar = tabled_sidecar(dir.path(), "");
    let size = egui::vec2(1400.0, 900.0);
    let mut scene = Scene::open(fixture("overlaid.tickwave"), Some(sidecar), size);
    scene.annotations();
    scene.folding.tables.clear();
    scene.state.selection = Some(10_000..12_000);
    scene.press("New…");
    scene.press("Add");
    scene.landed();
    assert_eq!(
        scene.folding.tables.len(),
        2,
        "read again as the edit landed"
    );
}
