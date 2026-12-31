//! What was decoded, in the recordings that Save and copies write.

use std::fs;
use std::time::{Duration, Instant};

use escapement_tickwave_decode::record::write;
use escapement_tickwave_egui::Viewer;
use escapement_tickwave_format::annotations::Time;
use escapement_tickwave_format::edit::Fields;

use super::super::{Change, Mode, UNDER_WAY};
use super::*;
use crate::testing::Gate;

/// A recording of two wires, with a decoder of them in it, in a folder of its own.
struct Wired {
    dir: tempfile::TempDir,
    ctx: egui::Context,
    /// Where a decode waits as it begins: how many have is in `arrived`.
    gate: Arc<Gate>,
}

const WIRE: &str = "wire.tickwave";

fn table(id: &str) -> String {
    format!(
        "[[decode]]\nid = \"{id}\"\ndecoder = \"swd\"\nversion = 1\n\
         inputs = {{ SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }}\n"
    )
}

fn recipe(id: &str) -> Recipe {
    Recipe::parse(&table(id)).unwrap()
}

/// The record that the command writes of the decoder `id`.
fn command(id: &str) -> Vec<u8> {
    let bytes = include_bytes!("../../../../../web/fixtures/identify-swd.tickwave");
    let recording = Recording::open(Arc::new(bytes.to_vec()), Cache::new(1 << 24)).unwrap();
    (write(&Arc::new(recording), &recipe(id), &registry()).unwrap()).record
}

fn wired() -> Wired {
    let (dir, ctx) = (tempfile::tempdir().unwrap(), egui::Context::default());
    let plain = dir.path().join("plain.tickwave");
    let recorded = include_bytes!("../../../../../web/fixtures/identify-swd.tickwave");
    fs::write(&plain, recorded).unwrap();
    let id = annotation_bundle::footer(&recorded.to_vec()).unwrap();
    let id = id.header.content_id;
    let head = format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n");
    let files = [("wire.annotations.toml".to_owned(), head + &table("wire"))];
    let files = std::collections::BTreeMap::from(files);
    let to = dir.path().join(WIRE);
    annotation_bundle::write(&plain.into(), &to, id, Some(files.into()), false).unwrap();
    let gate = Arc::new(Gate::default());
    crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
    Wired { dir, ctx, gate }
}

impl Wired {
    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn open(&self, name: &str) -> Document {
        let viewer = Arc::new(Viewer::open(&self.ctx, &self.at(name)).unwrap());
        Document::open(self.at(name), viewer, None, Mode::default()).unwrap()
    }

    /// The record that the recording `name` has.
    fn record(&self, name: &str) -> Option<Vec<u8>> {
        let bytes = fs::read(self.at(name)).unwrap();
        let footer = annotation_bundle::footer(&bytes).unwrap();
        let found = placed(&footer, |at, len| annotation_bundle::read(&bytes, at, len));
        found.unwrap().map(|found| found.unwrap().1)
    }

    /// The copy `name` with what `document` has in it.
    fn copy(&self, document: &mut Document, name: &str) {
        document.write(&self.ctx, self.at(name), Output::RecordingCopy, false);
        self.finish(document);
    }

    /// One of the recording with the record in it.
    fn recorded(&self) -> Document {
        let mut document = self.open(WIRE);
        document.set_decoded_too(&self.ctx, true, &recipe("wire"));
        self.copy(&mut document, "had.tickwave");
        fs::rename(self.at("had.tickwave"), self.at(WIRE)).unwrap();
        self.gate.arrived.store(0, Ordering::Relaxed);
        self.open(WIRE)
    }

    /// How many times the recording has been decoded from its start.
    fn decodes(&self) -> usize {
        self.gate.arrived.load(Ordering::Relaxed)
    }

    /// Has what is under way in `document` land.
    fn finish(&self, document: &mut Document) {
        self.until(document, |d| !d.busy() && d.decoded.pass.is_none());
        assert_eq!(document.problem, None);
    }

    fn until(&self, document: &mut Document, done: impl Fn(&Document) -> bool) {
        let deadline = Instant::now() + crate::testing::HANGS;
        while !done(document) {
            document.poll(&self.ctx);
            assert!(Instant::now() < deadline, "{:?}", document.problem);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn shut(&mut self) {
        self.gate = Gate::shut();
        crate::testing::hold_passes(&self.ctx, Some(Arc::clone(&self.gate)));
    }
}

fn note(id: &str) -> Fields {
    Fields {
        id: Some(id.to_owned()),
        start: Some(Time::Ticks(10)),
        ..Fields::default()
    }
}

fn adds(id: &str) -> Too {
    let says = format!("Adds {} bytes", command(id).len());
    Too { on: true, says }
}

/// It is off until it's asked for. The recording is decoded for it then, once, and what it adds is said
/// before a file is written, which has the record that the command writes. Taken off again, none does.
#[test]
fn a_copy_has_it_once_it_is_asked_for() {
    let on = wired();
    let mut document = on.open(WIRE);
    let wire = recipe("wire");
    assert_eq!(document.decoded_too(&wire), Too::default());
    on.copy(&mut document, "without.tickwave");
    assert_eq!((on.decodes(), on.record("without.tickwave")), (0, None));

    document.set_decoded_too(&on.ctx, true, &wire);
    on.finish(&mut document);
    assert_eq!(document.decoded_too(&wire), adds("wire"));
    assert!(!document.changed(), "nothing to save");
    on.copy(&mut document, "with.tickwave");
    assert!(on.record("with.tickwave") == Some(command("wire")));
    assert_eq!(on.decodes(), 1);

    document.set_decoded_too(&on.ctx, false, &wire);
    assert_eq!(document.decoded_too(&wire), Too::default());
    document.set_decoded_too(&on.ctx, true, &wire);
    assert_eq!(document.decoded_too(&wire), adds("wire"), "known still");
    document.set_decoded_too(&on.ctx, false, &wire);
    on.copy(&mut document, "again.tickwave");
    let [without, again] = ["without.tickwave", "again.tickwave"].map(|n| fs::read(on.at(n)));
    assert!(without.unwrap() == again.unwrap());
}

/// One that has it keeps it, byte for byte in a copy, and through a Save of a note, with nothing
/// decoded again, until the reader takes it off.
#[test]
fn a_recording_that_has_it_keeps_it() {
    let on = wired();
    let mut document = on.recorded();
    let wire = recipe("wire");
    assert_eq!(document.decoded_too(&wire), adds("wire"), "at once");
    on.copy(&mut document, "copy.tickwave");
    let [had, copy] = [WIRE, "copy.tickwave"].map(|n| fs::read(on.at(n)).unwrap());
    assert!(had == copy);

    document.put(&on.ctx, None, note("mine"), None);
    on.finish(&mut document);
    document.save(&on.ctx, None);
    on.finish(&mut document);
    assert!(!document.changed());
    assert!(on.record(WIRE) == Some(command("wire")));
    assert_eq!(on.decodes(), 0);
    let mut document = on.open(WIRE);
    assert!(document.has("mine"));

    document.set_decoded_too(&on.ctx, false, &wire);
    document.put(&on.ctx, None, note("more"), None);
    on.finish(&mut document);
    document.save(&on.ctx, None);
    on.finish(&mut document);
    assert_eq!(on.record(WIRE), None);
    assert_eq!(document.decoded_too(&wire), Too::default());
    assert_eq!(on.open(WIRE).decoded_too(&wire), Too::default());
}

/// With other decoders it is made again as the file is written, which waits for that, and so does a
/// change made meanwhile.
#[test]
fn other_decoders_have_it_made_again_as_it_is_saved() {
    let mut on = wired();
    let mut document = on.recorded();
    let link = recipe("link");
    document.take(&on.ctx, 0, Change::Decoders(Ok(table("link"))));
    on.finish(&mut document);
    let later = Too {
        on: true,
        says: "Decoded as it's saved".to_owned(),
    };
    assert_eq!(document.decoded_too(&link), later);
    assert_eq!(on.decodes(), 0, "not by itself");
    on.shut();
    document.save(&on.ctx, None);
    on.until(&mut document, |_| on.decodes() == 1);
    assert_eq!(document.write_line().as_deref(), Some("Decoding"));
    assert_eq!(document.occupied(), Some(UNDER_WAY));
    assert!(on.record(WIRE) == Some(command("wire")));
    document.take(&on.ctx, 0, Change::Decoders(Ok(table("last"))));
    assert!(document.queued());
    on.gate.open();
    on.until(&mut document, |d| !d.busy() && !d.queued());
    assert_eq!(document.problem, None);
    assert!(on.record(WIRE) == Some(command("link")));
    assert!(document.changed() && document.hand.contains("\"last\""));
    assert_eq!(document.decoded_too(&link), adds("link"));
    assert_eq!(document.decoded_too(&recipe("last")), later);

    // Where the notes go into a sidecar, nothing waits.
    let decodes = on.decodes();
    let beside = on.at("wire.annotations.toml");
    document.write(&on.ctx, beside.clone(), Output::Sidecar, false);
    on.finish(&mut document);
    let beside = fs::read_to_string(beside).unwrap();
    assert!(beside.contains("\"last\""), "{beside}");
    assert_eq!(on.decodes(), decodes);
}

/// A Save while the recording is still decoded as it was has what has changed since. Decoders that are
/// the same aren't decoded twice.
#[test]
fn a_decode_begun_before_a_change_is_taken_where_it_still_holds() {
    for (other, times) in [(false, 1), (true, 2)] {
        let mut on = wired();
        let mut document = on.open(WIRE);
        on.shut();
        document.set_decoded_too(&on.ctx, true, &recipe("wire"));
        on.until(&mut document, |_| on.decodes() == 1);
        match other {
            true => document.take(&on.ctx, 0, Change::Decoders(Ok(table("link")))),
            false => document.put(&on.ctx, None, note("mine"), None),
        }
        on.until(&mut document, |d| !d.busy());
        document.save(&on.ctx, None);
        on.gate.open();
        on.finish(&mut document);
        let id = if other { "link" } else { "wire" };
        assert!(on.record(WIRE) == Some(command(id)), "{id}");
        assert_eq!(on.decodes(), times);
        assert_eq!(on.open(WIRE).has("mine"), !other);
    }
}

/// Cancel, or the tick taken off, ends the decode that a Save waits for. The one leaves the file as it
/// was and the notes unsaved, and the other writes it without.
#[test]
fn a_save_that_waits_can_be_cancelled_or_go_without() {
    for cancel in [true, false] {
        let mut on = wired();
        let mut document = on.open(WIRE);
        let was = fs::read(on.at(WIRE)).unwrap();
        document.put(&on.ctx, None, note("mine"), None);
        on.finish(&mut document);
        on.shut();
        document.set_decoded_too(&on.ctx, true, &recipe("wire"));
        document.save(&on.ctx, None);
        on.until(&mut document, |_| on.decodes() == 1);
        let far = Arc::clone(&document.decoded.pass.as_ref().unwrap().far);
        assert!(!far.stop.load(Ordering::Relaxed));
        match cancel {
            true => document.cancel_write(),
            false => document.set_decoded_too(&on.ctx, false, &recipe("wire")),
        }
        assert!(far.stop.load(Ordering::Relaxed) && document.write_line().is_none());
        on.gate.open();
        on.finish(&mut document);
        assert_eq!(document.changed(), cancel);
        assert_eq!(fs::read(on.at(WIRE)).unwrap() == was, cancel);
        assert_eq!(on.open(WIRE).has("mine"), !cancel);
        assert_eq!(on.record(WIRE), None);
        assert_eq!(
            document.decoded_too(&recipe("wire")).on,
            cancel,
            "the tick stays"
        );
    }
}

/// Why it can't be decoded is said, and nothing is written without a word of that. A record of decoders
/// that aren't loaded goes along as it is while they are those it came with.
#[test]
fn what_cannot_be_decoded_is_said_and_a_record_there_stays() {
    let on = wired();
    let mut document = on.recorded();
    let bare = Arc::new(Registry::default());
    document.decoded.registry = Arc::clone(&bare);
    document.put(&on.ctx, None, note("mine"), None);
    on.finish(&mut document);
    document.save(&on.ctx, None);
    on.finish(&mut document);
    assert!(on.record(WIRE) == Some(command("wire")));
    document.take(&on.ctx, 0, Change::Decoders(Ok(table("link"))));
    on.finish(&mut document);
    document.save(&on.ctx, None);
    on.until(&mut document, |d| !d.busy());
    assert!(document.problem.is_some(), "it is of others");

    let on = wired();
    let mut document = on.open(WIRE);
    document.decoded.registry = bare;
    let was = fs::read(on.at(WIRE)).unwrap();
    document.put(&on.ctx, None, note("mine"), None);
    on.finish(&mut document);
    document.set_decoded_too(&on.ctx, true, &recipe("wire"));
    on.until(&mut document, |d| d.decoded.pass.is_none());
    let says = document.decoded_too(&recipe("wire")).says;
    assert!(
        says.starts_with("It can't be decoded: ") && says.contains("swd"),
        "{says}"
    );
    assert_eq!(document.problem, None);
    document.save(&on.ctx, None);
    on.until(&mut document, |d| !d.busy());
    let problem = document.problem.clone().unwrap_or_default();
    assert!(
        problem.starts_with("Not saved, as it can't be decoded: "),
        "{problem}"
    );
    assert!(document.changed() && fs::read(on.at(WIRE)).unwrap() == was);
    document.take(&on.ctx, 0, Change::Decoders(Ok(table("link"))));
    on.until(&mut document, |d| !d.busy());
    let says = document.decoded_too(&recipe("link")).says;
    assert_eq!(says, "Decoded as it's saved", "that was of the other");
}

/// How far it is goes up to 99, and a decode that is to stop ends at the next bytes it reads.
#[test]
fn a_decode_says_how_far_it_is_and_stops() {
    let far = Arc::new(Far::default());
    let says = |at: i64| {
        let other = far.reach(at, 1000);
        (other, far.words())
    };
    assert_eq!(says(5), (false, "Decoding".to_owned()));
    assert_eq!(says(430), (true, "Decoding, 43 %".to_owned()));
    assert_eq!(says(439), (false, "Decoding, 43 %".to_owned()));
    assert_eq!(says(1000), (true, "Decoding, 99 %".to_owned()));
    let bytes = Until(Arc::new(vec![7; 8]), Arc::clone(&far));
    let mut into = [0; 4];
    bytes.read_at(2, &mut into).unwrap();
    assert_eq!(into, [7; 4]);
    far.stop.store(true, Ordering::Relaxed);
    assert!(bytes.read_at(2, &mut into).is_err());
}
