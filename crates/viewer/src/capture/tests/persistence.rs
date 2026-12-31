//! The persistence views over a capture: the foot's entry, the one taken away, and the marks of the
//! one that shows.

use escapement_tickwave_egui::Folded;
use escapement_tickwave_egui::view::format::annotations::persistence::{Anchor, Edge, SpanOf};
use escapement_tickwave_words::Marked;

use super::*;

const SIZE: egui::Vec2 = egui::vec2(1400.0, 900.0);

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
    tabled_with(dir, "")
}

/// `tabled`, with `more` in the sidecar.
pub(super) fn tabled_with(dir: &Path, more: &str) -> Scene {
    let sidecar = tabled_sidecar(dir, more);
    Scene::open(fixture("overlaid.tickwave"), Some(sidecar), SIZE)
}

impl Scene {
    /// The foot's entry of the persistence views.
    pub(super) fn foot_entry(&mut self) -> Node {
        self.whole(vec![]);
        let mut nodes = self.seen().0.into_iter();
        let says = |n: &Node| {
            let of = |end: &str| n.label.ends_with(end);
            of("persistence") || of("EN changes") || of("EN rises") || of("Rails")
        };
        let in_foot = |n: &Node| n.role == egui::accesskit::Role::Button && n.rect.top() > 700.0;
        nodes
            .find(|n| in_foot(n) && says(n))
            .expect("the foot's entry")
    }
}

/// Whole frames until the persistence view's fold is complete.
pub(super) fn folded_whole(scene: &mut Scene) -> Folded {
    scene.until("the fold complete", |s| {
        s.folding.folded.as_ref().is_some_and(|f| f.complete)
    });
    scene.whole(vec![]);
    scene.folding.folded.clone().unwrap()
}

/// The foot has the sidecar's views from the start: the first is what a press goes to, the
/// dropdown before the sentence has every one, and a second press goes back to the rows with their
/// window and their cursors as they were.
#[test]
fn the_foot_shows_the_sidecars_views_and_goes_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = tabled(dir.path());
    scene.catalogued();
    scene.set_window(3_000..9_000);
    scene.place_cursors([4_000, 6_000]);
    let foot = scene.foot_entry();
    assert_eq!(foot.label, "EN changes");
    scene.click(foot.rect.center());
    assert_eq!(scene.folding.shown(), Some("en"));
    assert_eq!(folded_whole(&mut scene).window, -2000..4000);
    scene.press("Which persistence view: EN changes");
    scene.whole(vec![]);
    let rails = scene.labels()["Rails"].0;
    scene.click(rails.center());
    assert_eq!(folded_whole(&mut scene).id, "rails");
    let foot = scene.foot_entry();
    assert!(foot.label.ends_with("Rails"), "{foot:?}");
    scene.click(foot.rect.center());
    assert_eq!(scene.folding.shown(), None);
    scene.whole(vec![]);
    assert!(scene.folding.folded.is_none());
    assert_eq!(scene.window(), Some(3_000..9_000));
    assert_eq!(scene.placed(), [Some(4_000), Some(6_000)]);
}

/// A recording with no view opens one on its wire of the most edges. The bin takes it away for the
/// rows and says so; Undo there brings it back as it was, over the same one opened anew since, and what
/// is said goes by itself.
#[test]
fn a_view_taken_away_comes_back_by_undo() {
    let mut scene = Scene::open(
        fixture("overlaid.tickwave"),
        None,
        egui::vec2(1400.0, 900.0),
    );
    scene.catalogued();
    assert_eq!(scene.foot_entry().label, "persistence");
    let at = scene.foot_entry().rect.center();
    scene.click(at);
    let opened = folded_whole(&mut scene).window;
    scene.plot_key(egui::Key::ArrowUp);
    let was = folded_whole(&mut scene);
    assert_eq!(was.id, "EN-rises");
    assert_ne!(was.window, opened);
    scene.press("Take this view away");
    assert_eq!(scene.folding.shown(), None);
    assert!(scene.says("EN rises: taken away"));
    assert_eq!(scene.foot_entry().label, "persistence");
    scene.press("Undo");
    let back = folded_whole(&mut scene);
    assert_eq!((&back.id, &back.window), (&was.id, &was.window));
    assert!(!scene.says("EN rises: taken away"));

    scene.press("Take this view away");
    scene.click(at);
    assert_eq!(folded_whole(&mut scene).window, opened);
    scene.press("Undo");
    assert_eq!(folded_whole(&mut scene).window, was.window);

    scene.press("Take this view away");
    assert!(scene.says("EN rises: taken away"));
    let later = scene.ctx.input(|i| i.time) + 9.0;
    let input = egui::RawInput {
        time: Some(later),
        ..Default::default()
    };
    (scene.ctx.run_ui(input, |_| {})).drop_without_applying_deltas();
    assert!(!scene.says("EN rises: taken away"));
}

/// Zoomed in, a view goes back to the window its table gives by Home.
#[test]
fn a_view_fits_what_its_table_gives() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = tabled(dir.path());
    scene.catalogued();
    scene.folding.show_table(Some("en".into()));
    folded_whole(&mut scene);
    scene.plot_key(egui::Key::ArrowUp);
    let zoomed = scene.folding.folded.as_ref().unwrap().window.clone();
    assert!(zoomed.end - zoomed.start < 6000, "{zoomed:?}");
    scene.plot_key(egui::Key::Home);
    scene.until("the window its table gives", |s| {
        (s.folding.folded.as_ref()).is_some_and(|f| f.window == (-2000..4000))
    });
}

/// A view has the marks that the rows have: a click places A and then B, a drag along its axis sets
/// both, and the cross beside their flags takes them away. The rows' own stay as they were.
#[test]
fn a_views_marks_are_set_as_those_of_the_rows_are() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = tabled(dir.path());
    scene.catalogued();
    scene.place_cursors([4_000, 6_000]);
    scene.folding.show_table(Some("en".into()));
    let marks = |scene: &mut Scene| folded_whole(scene).cursors;
    assert_eq!(marks(&mut scene), [None, None]);
    for x in [500.0, 900.0] {
        scene.click(egui::pos2(x, 500.0));
    }
    let [Some(a), Some(b)] = marks(&mut scene) else {
        panic!("{:?}", scene.folding.folded);
    };
    assert!(-2_000 < a && a < b && b < 4_000, "{a} and {b}");
    let plain = |t: &str| t.replace(char::is_whitespace, " ");
    let length = plain(&format!("\u{394} {}", scene.time(b - a)));
    let texts: Vec<String> = scene.seen().1.iter().map(|(t, _)| plain(t)).collect();
    assert!(texts.contains(&length), "{length} in {texts:?}");
    scene.press("Take A and B away");
    assert_eq!(marks(&mut scene), [None, None]);
    let texts = scene.seen().1;
    let figure = texts.iter().find(|(t, _)| plain(t) == "1.0 ms");
    let axis = figure.expect("the axis's figure").1.center().y;
    let held = |scene: &mut Scene, x: f32, pressed: bool| {
        let pos = egui::pos2(x, axis);
        let button = egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        scene.whole(vec![egui::Event::PointerMoved(pos), button]);
    };
    held(&mut scene, 500.0, true);
    scene.whole(vec![egui::Event::PointerMoved(egui::pos2(900.0, axis))]);
    held(&mut scene, 900.0, false);
    assert_eq!(marks(&mut scene), [Some(a), Some(b)]);
    assert_eq!(scene.placed(), [Some(4_000), Some(6_000)]);
}

/// A view shows no one time that a note could be of, so there is no writing one until the timeline
/// is back.
#[test]
fn no_note_is_written_while_a_view_shows() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = tabled(dir.path());
    scene.catalogued();
    scene.until("the notes read", |s| s.off(Offer::NewNote).is_none());
    scene.folding.show_table(Some("en".into()));
    folded_whole(&mut scene);
    assert_eq!(
        scene.off(Offer::NewNote).map(Marked::english),
        Some("Go back to the timeline first")
    );
    scene.folding.show_table(None);
    assert_eq!(scene.off(Offer::NewNote), None);
}

/// A capture asked for a table by `--persistence` shows it; one the sidecar lacks shows the
/// rows, and says why. With no channel chosen, the table shows all the same.
#[test]
fn the_flag_shows_a_table_or_says_the_sidecar_lacks_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = tabled(dir.path());
    scene.open_at(OpenAt {
        persistence: Some("rails".into()),
        ..OpenAt::default()
    });
    assert_eq!(scene.folding.shown(), Some("rails"));
    assert_eq!(scene.failure(), None);
    (scene.rows.traces, scene.rows.lanes) = (Vec::new(), Vec::new());
    assert_eq!(folded_whole(&mut scene).id, "rails");
    let mut scene = tabled(dir.path());
    scene.open_at(OpenAt {
        persistence: Some("nothing".into()),
        ..OpenAt::default()
    });
    assert_eq!(scene.folding.shown(), None);
    assert_eq!(
        scene.failure().as_deref(),
        Some("Persistence: the sidecar has no [[persistence]] table \"nothing\"")
    );
}

/// Open annotations from a file… over a capture showing a table keeps it where the new sidecar declares it,
/// and shows the rows where it doesn't, saying why; a capture opened anew starts at the rows.
#[test]
fn a_sidecar_without_the_shown_table_goes_back_to_the_rows_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut shown = tabled(dir.path());
    shown.folding.show_table(Some("rails".into()));
    let mut kept = tabled(dir.path());
    assert_eq!(kept.folding.shown(), None, "opened anew at the rows");
    kept.carry_views(&shown);
    assert_eq!(kept.folding.shown(), Some("rails"));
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
    dropped.carry_views(&shown);
    assert_eq!(dropped.folding.shown(), None);
    let said = "Persistence: the sidecar has no [[persistence]] table \"rails\"";
    assert_eq!(dropped.failure().as_deref(), Some(said));
    // One the reader set up goes over with it.
    shown.folding.show_table(None);
    shown.catalogued();
    let edge = |edge| Anchor::Edge {
        channel: "EN".into(),
        edge,
    };
    shown.folding.lays.lay(&edge(Edge::Fall), None);
    folded_whole(&mut shown);
    shown.plot_key(egui::Key::ArrowUp);
    let around = folded_whole(&mut shown).window;
    dropped.carry_views(&shown);
    assert_eq!(dropped.failure(), None);
    assert_eq!(dropped.folding.shown(), Some("EN-falls"));
    let views = dropped.folding.lays.written();
    let [view] = &views[..] else {
        panic!("{views:?}");
    };
    assert_eq!(view.around, (around.start, around.end));
}

/// Saved as an SVG, a persistence view shown in the rows' place is what it holds: the sidecar's, or
/// one the reader has set up, over the window they gave it.
#[test]
fn an_svg_has_the_persistence_view_shown() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = tabled(dir.path());
    let svg = |scene: &mut Scene| super::picture::taken(scene).svg();
    let folded = |svg: &str| svg.contains("<image");
    let rails = |svg: &str| svg.contains(">Rails<");
    assert!(!folded(&svg(&mut scene)));
    scene.folding.show_table(Some("rails".into()));
    folded_whole(&mut scene);
    let shown = svg(&mut scene);
    assert!(folded(&shown) && rails(&shown));
    let falls = Anchor::Edge {
        channel: "EN".into(),
        edge: Edge::Fall,
    };
    scene.folding.lays.lay(&falls, None);
    folded_whole(&mut scene);
    let shown = svg(&mut scene);
    assert!(folded(&shown) && !rails(&shown));
    scene.plot_key(egui::Key::ArrowUp);
    folded_whole(&mut scene);
    let nearer = svg(&mut scene);
    assert!(folded(&nearer) && nearer != shown);
}

/// The window of the table `id` and the part it looks at, as the core reads them for every viewer and
/// `tickwave render`.
fn read_back(scene: &Scene, id: &str) -> (Range<i64>, Option<SpanOf>) {
    let tables = scene.viewer.recording(|r| r.persistences()).unwrap();
    let table = tables.iter().find(|t| t.id() == id).expect(id);
    (table.around(), table.span().cloned())
}

/// A view only opened is nothing to save. Once it's another, Save writes it into the sidecar and
/// nothing else there changes, not a table with what no control shows; opened again it's the same.
/// One taken away is saved so too.
#[test]
fn a_view_set_up_is_saved_and_opens_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let own = "\n# By hand.\n[[persistence]]\nid = \"own\"\nanchor = \"EN:rise\"\naround = \"-1ms..1ms\"\n\
               traces = [{ channel = \"EN\" }, { channel = \"V3\", anchor = \"EN:fall\" }]\n";
    let mut scene = tabled_with(dir.path(), own);
    let sidecar = dir.path().join("tabled.annotations.toml");
    let before = fs::read_to_string(&sidecar).unwrap();
    scene.catalogued();
    let falls = Anchor::Edge {
        channel: "EN".into(),
        edge: Edge::Fall,
    };
    let nothing = Err(annotation_edit::NOTHING_TO_SAVE);
    scene.folding.lays.lay(&falls, None);
    folded_whole(&mut scene);
    assert_eq!(scene.to_save(), nothing, "only opened");
    scene.plot_key(egui::Key::ArrowUp);
    assert_eq!(scene.to_save(), Ok(Saves::Notes));
    scene.folding.show_table(None);
    scene.place_cursors([3_000, 30_000]);
    let stretch = scene.stretch();
    scene.folding.lays.lay(&falls, stretch);
    let part = folded_whole(&mut scene);
    scene.plot_key(egui::Key::ArrowUp);
    scene.folding.show_table(Some("EN-falls".into()));
    let zoomed = folded_whole(&mut scene);
    scene.press("Save");
    scene.until("the save", |s| s.to_save() == nothing);
    let said = "Saved tabled.annotations.toml. It keeps your persistence views.";
    assert_eq!(scene.saved().as_deref(), Some(said));
    let saved = fs::read_to_string(&sidecar).unwrap();
    assert!(saved.starts_with(before.trim_end()), "{saved}");

    let open = || Scene::open(fixture("overlaid.tickwave"), Some(sidecar.clone()), SIZE);
    let mut again = open();
    again.catalogued();
    assert_eq!(read_back(&again, "EN-falls"), (zoomed.window.clone(), None));
    let (start, end) = (3_000, 30_000);
    let (_, span) = read_back(&again, "EN-falls-2");
    assert_eq!(span, Some(SpanOf::Ticks { start, end }));
    again.folding.show_table(Some("EN-falls".into()));
    assert_eq!(folded_whole(&mut again), zoomed);
    again.folding.show_table(Some("EN-falls-2".into()));
    assert_eq!(folded_whole(&mut again).anchors, part.anchors);
    assert_eq!(again.to_save(), nothing);
    for id in ["EN-falls", "EN-falls-2"] {
        again.folding.show_table(Some(id.into()));
        again.press("Take this view away");
    }
    assert_eq!(again.to_save(), Ok(Saves::Notes));
    again.press("Save");
    again.until("the save", |s| s.to_save() == nothing);
    assert_eq!(fs::read_to_string(&sidecar).unwrap(), before);
}

/// Views changed alone are something to save, and discarding puts them back.
#[test]
fn discarding_puts_changed_views_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = tabled(dir.path());
    scene.catalogued();
    let nothing = Err(annotation_edit::NOTHING_TO_SAVE);
    scene.folding.show_table(Some("en".into()));
    let was = folded_whole(&mut scene).window;
    scene.plot_key(egui::Key::ArrowUp);
    assert_ne!(folded_whole(&mut scene).window, was);
    assert!(scene.editing_changed());
    scene.discard();
    scene.until("the discard", |s| s.to_save() == nothing);
    assert!(!scene.editing_changed());
    scene.folding.show_table(Some("en".into()));
    assert_eq!(folded_whole(&mut scene).window, was);
}
