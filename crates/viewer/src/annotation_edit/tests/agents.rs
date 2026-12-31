//! What agents wrote: one of their notes taken out, and all of them left out of a copy.

use escapement_tickwave_format::header::ContentId;
use escapement_tickwave_format::writer::generator_file;

use super::*;

const AGENTS: &str = "capture.agent.jsonl";
const EVENTS: &str = "capture.events.jsonl";
const HAND: &str = "capture.annotations.toml";

/// A recording in a folder of its own, with a sidecar beside it that includes two notes of an agent's,
/// and one of a program's that isn't.
struct Noted {
    dir: tempfile::TempDir,
    ctx: egui::Context,
    viewer: Arc<Viewer>,
    id: ContentId,
}

fn noted(more: &str) -> Noted {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("capture.tickwave");
    let recorded = include_bytes!("../../../../../web/fixtures/identify-swd.tickwave");
    fs::write(&capture, recorded).unwrap();
    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let id = viewer.recording(|r| r.content_id()).unwrap();
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\
         include = [\"{AGENTS}\", \"{EVENTS}\"]\n{more}"
    );
    fs::write(dir.path().join(HAND), hand).unwrap();
    let noted = Noted {
        dir,
        ctx,
        viewer,
        id,
    };
    fs::write(noted.at(AGENTS), noted.of("agent", &["one", "two"])).unwrap();
    fs::write(noted.at(EVENTS), noted.of("events", &["ready"])).unwrap();
    noted
}

impl Noted {
    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.at(name)).unwrap()
    }

    /// What `source`'s file says with the notes `ids`.
    fn of(&self, source: &str, ids: &[&str]) -> String {
        let line = |id: &&str| format!("{{\"id\":\"{id}\",\"start\":377200000}}");
        let lines: Vec<String> = ids.iter().map(line).collect();
        generator_file(source, None, self.id, &lines)
    }

    /// Its document, of the sidecar beside it.
    fn open(&self) -> Document {
        let sidecar = Sidecar::load(self.at(HAND)).unwrap().0;
        let (viewer, sidecar) = (Arc::clone(&self.viewer), Some(Arc::new(sidecar)));
        Document::open(self.at("capture.tickwave"), viewer, sidecar, placed(true)).unwrap()
    }

    /// The notes the plot has.
    fn shown(&self) -> Vec<String> {
        shown(&self.viewer)
    }

    /// Takes the note `id` out: why it stays, where it does.
    fn remove(&self, document: &mut Document, id: &str) -> Result<(), String> {
        document.remove(&self.ctx, id);
        if document.pending.is_some() {
            finish(document);
        }
        document.take_wrote().unwrap()
    }
}

fn shown(viewer: &Viewer) -> Vec<String> {
    viewer.recording(|r| {
        let page = r.markers(i64::MIN..i64::MAX, None, 100);
        let ids = page.entries.iter().map(|m| m.annotation.id.clone());
        ids.collect()
    })
}

/// The files the recording at `path` has in it.
fn bundled(ctx: &egui::Context, path: &Path) -> std::collections::BTreeMap<String, String> {
    let viewer = Viewer::open(ctx, path).unwrap();
    viewer.recording(|r| r.bundled_sidecar(MAX_BUNDLE).unwrap().unwrap().files)
}

/// It leaves the plot at once, and its line leaves the agent's file with the next save, which has what
/// the agent has written since. A discard before that puts it back. Another program's stays.
#[test]
fn an_agents_note_goes_from_its_file_with_a_save() {
    let on = noted("");
    let (hand, was) = (on.read(HAND), on.read(AGENTS));
    let mut document = on.open();
    assert_eq!(
        on.remove(&mut document, "events/ready"),
        Err(GONE.english().into())
    );
    assert!(!document.changed());

    on.remove(&mut document, "agent/one").unwrap();
    assert_eq!(on.shown(), ["agent/two", "events/ready"]);
    assert!(document.changed() && document.notes_changed());
    assert_eq!((document.agents(), document.agents_gone()), (1, 1));
    assert_eq!(on.read(AGENTS), was, "not saved yet");
    document.discard(&on.ctx);
    finish(&mut document);
    assert!(!document.changed() && document.agents() == 2);
    assert_eq!(on.shown().len(), 3);

    on.remove(&mut document, "agent/one").unwrap();
    fs::write(on.at(AGENTS), on.of("agent", &["one", "two", "three"])).unwrap();
    document.save(&on.ctx, None);
    let saved = finish(&mut document);
    assert_eq!(document.problem, None);
    assert!(matches!(saved, Some(Landed::Saved(_))));
    assert_eq!(on.read(AGENTS), on.of("agent", &["two", "three"]));
    assert_eq!(on.read(HAND), hand);
    assert_eq!(on.read(EVENTS), on.of("events", &["ready"]));
    assert!(!document.changed());
}

/// So does one that is in the recording, with the rest of it as it was.
#[test]
fn an_agents_note_goes_from_the_recording_it_is_in() {
    let on = noted("");
    let held = on.at("held.tickwave");
    let mut document = on.open();
    document.write(&on.ctx, held.clone(), Output::RecordingCopy, false);
    finish(&mut document);
    let events = bundled(&on.ctx, &held)[EVENTS].clone();

    let viewer = Arc::new(Viewer::open(&on.ctx, &held).unwrap());
    let mut document =
        Document::open(held.clone(), Arc::clone(&viewer), None, placed(true)).unwrap();
    on.remove(&mut document, "agent/two").unwrap();
    assert_eq!(shown(&viewer), ["agent/one", "events/ready"]);
    document.save(&on.ctx, None);
    finish(&mut document);
    assert_eq!(document.problem, None);
    let files = bundled(&on.ctx, &held);
    assert_eq!(
        (&files[AGENTS], &files[EVENTS]),
        (&on.of("agent", &["one"]), &events)
    );
    // And the next save goes on from that.
    on.remove(&mut document, "agent/one").unwrap();
    document.save(&on.ctx, None);
    finish(&mut document);
    assert_eq!(document.problem, None);
    assert_eq!(bundled(&on.ctx, &held)[AGENTS], on.of("agent", &[]));
}

/// The reader's own note about one keeps it there, and so does a persistence view over it: each is
/// said.
#[test]
fn an_agents_note_that_something_names_stays() {
    let on = noted(
        "[[annotation]]\nid = \"mine\"\nref = \"agent/one\"\n\n\
         [[persistence]]\nid = \"over\"\nanchor = \"SWCLK:rise\"\naround = \"-1us..1us\"\n\
         span = \"@agent/two\"\ntraces = [{ channel = \"SWDIO\" }]\n",
    );
    let mut document = on.open();
    assert_eq!(
        on.remove(&mut document, "agent/one"),
        Err("Your note mine is about this one. Remove yours first.".into())
    );
    assert_eq!(
        on.remove(&mut document, "agent/two"),
        Err(LAID_OVER.english().into())
    );
    assert!(!document.changed());
}

/// Copies go without agents' notes where the reader says so, and theirs alone. They are still on the
/// recording, where Save keeps them.
#[test]
fn a_copy_goes_without_agents_notes() {
    let on = noted("");
    let mut document = on.open();
    document.set_agents_too(false);
    let copy = on.at("copy.tickwave");
    document.write(&on.ctx, copy.clone(), Output::RecordingCopy, false);
    finish(&mut document);
    assert_eq!(document.problem, None);
    let files = bundled(&on.ctx, &copy);
    assert_eq!(files[AGENTS], on.of("agent", &[]));
    assert_eq!(files[EVENTS], on.of("events", &["ready"]));

    // Save keeps them. The sidecar on its own is a copy without them; with them, Save goes on in it.
    let held = on.at("held.tickwave");
    document.set_agents_too(true);
    document.write(&on.ctx, held.clone(), Output::RecordingCopy, false);
    finish(&mut document);
    let viewer = Arc::new(Viewer::open(&on.ctx, &held).unwrap());
    let mut document = Document::open(held.clone(), viewer, None, placed(true)).unwrap();
    document.set_agents_too(false);
    let fields = Fields {
        id: Some("mine".into()),
        start: Some(Time::Ticks(377_100_000)),
        ..Fields::default()
    };
    document.apply(&on.ctx, Op::Insert { index: 0, fields });
    finish(&mut document);
    document.save(&on.ctx, None);
    finish(&mut document);
    assert_eq!(document.problem, None);
    let kept = bundled(&on.ctx, &held);
    assert!(kept["held.annotations.toml"].contains("mine"));
    assert_eq!(kept[AGENTS], on.of("agent", &["one", "two"]));

    let out = tempfile::tempdir().unwrap();
    let alone = |name: &str| fs::read_to_string(out.path().join(name)).unwrap();
    for (too, ids) in [(false, &[][..]), (true, &["one", "two"])] {
        let _ = fs::remove_file(out.path().join(AGENTS));
        document.set_agents_too(too);
        crate::testing::set_save_to(&on.ctx, out.path().join("alone.toml"));
        document.save_elsewhere(&on.ctx, None, Elsewhere::Sidecar);
        finish(&mut document);
        assert_eq!(document.problem, None);
        assert_eq!(alone(AGENTS), on.of("agent", ids));
        let moved = matches!(document.home, Home::File { .. });
        assert_eq!((moved, document.agents()), (too, 2));
    }
}

/// A copy that wouldn't check without them isn't written.
#[test]
fn a_copy_that_leans_on_agents_notes_is_refused_without_them() {
    let on = noted("[[annotation]]\nid = \"mine\"\nref = \"agent/one\"\n");
    let mut document = on.open();
    document.set_agents_too(false);
    let copy = on.at("copy.tickwave");
    document.write(&on.ctx, copy.clone(), Output::RecordingCopy, false);
    settle(&mut document);
    let problem = document.problem.clone().unwrap_or_default();
    assert!(
        problem.starts_with("Without the agents' notes, the sidecar doesn't check: ")
            && problem.contains("agent/one"),
        "{problem}"
    );
    assert!(!copy.exists());
}
