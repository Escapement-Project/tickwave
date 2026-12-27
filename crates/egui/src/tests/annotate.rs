//! `Viewer::annotate`: another sidecar's annotations, or the bundled ones again, over the same
//! file and cache.

use std::collections::BTreeSet;
use std::sync::atomic::AtomicU64;

use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_view::Error;
#[cfg(feature = "live")]
use escapement_tickwave_view::{Cache, Recording};

#[cfg(feature = "live")]
use super::live::Live;
use super::*;
use crate::{Notes, Window};

/// Bytes that log each read's offset, and hold a read at an offset outside a set while asked to.
struct Logged {
    bytes: Arc<dyn Bytes>,
    reads: Arc<Reads>,
}

#[derive(Default)]
pub(super) struct Reads {
    log: Mutex<Vec<u64>>,
    /// While Some, a read at an offset outside the set waits.
    hold: Mutex<Option<BTreeSet<u64>>>,
    turn: Condvar,
    /// Reads waiting on `hold`.
    waiting: AtomicU64,
}

impl Reads {
    pub(super) fn log(&self) -> Vec<u64> {
        self.log.lock().unwrap().clone()
    }

    pub(super) fn clear(&self) {
        self.log.lock().unwrap().clear();
    }

    fn hold(&self, free: BTreeSet<u64>) {
        *self.hold.lock().unwrap() = Some(free);
    }

    fn let_go(&self) {
        *self.hold.lock().unwrap() = None;
        self.turn.notify_all();
    }
}

impl Bytes for Logged {
    fn size(&self) -> io::Result<u64> {
        self.bytes.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let mut hold = self.reads.hold.lock().unwrap();
        if hold.as_ref().is_some_and(|free| !free.contains(&offset)) {
            self.reads.waiting.fetch_add(1, Ordering::SeqCst);
            while hold.as_ref().is_some_and(|free| !free.contains(&offset)) {
                hold = self.reads.turn.wait(hold).unwrap();
            }
            self.reads.waiting.fetch_sub(1, Ordering::SeqCst);
        }
        drop(hold);
        self.reads.log.lock().unwrap().push(offset);
        self.bytes.read_at(offset, buf)
    }
}

/// Lets a held read go when dropped, so a failing test never leaves the query thread waiting.
struct LetGo(Arc<Reads>);

impl Drop for LetGo {
    fn drop(&mut self) {
        self.0.let_go();
    }
}

/// `file` opened through logged bytes, and its reads.
pub(super) fn logged(ctx: &egui::Context, file: Vec<u8>) -> (Viewer, Arc<Reads>) {
    let reads = Arc::new(Reads::default());
    let bytes: Arc<dyn Bytes> = Arc::new(Arc::<[u8]>::from(file));
    let open = {
        let reads = Arc::clone(&reads);
        Box::new(move || {
            Ok(Arc::new(Logged {
                bytes: Arc::clone(&bytes),
                reads: Arc::clone(&reads),
            }) as Arc<dyn Bytes>)
        })
    };
    (Viewer::with_opener(ctx, open, 64 << 20).unwrap(), reads)
}

/// A harness over `window` showing `file` through logged bytes, the lane of notes kept, its
/// answer landed; and the reads, and the offsets opening the recording read.
fn showing_logged(
    file: Vec<u8>,
    window: Range<i64>,
) -> (Harness<'static, Host>, Arc<Reads>, BTreeSet<u64>) {
    let mut h = harness(ViewState {
        window: Window::At(window.clone()),
        ..ViewState::default()
    });
    h.state_mut().notes = Some(Notes::Always);
    let (viewer, reads) = logged(&h.ctx, file);
    h.state_mut().viewer = Some(viewer);
    let opening: BTreeSet<u64> = reads.log().into_iter().collect();
    answered(&mut h, window);
    (h, reads, opening)
}

/// A hand-written sidecar for `file` holding `annotations`.
fn hand(file: &[u8], annotations: &str) -> String {
    let id = Footer::parse_file(file).unwrap().header.content_id;
    format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n{annotations}")
}

const ADDED: &str = "[[annotation]]\nid = \"added\"\nstart = 2_500_000\nlabel = \"added\"\n";

/// The ids of every marker the viewer's recording reads.
fn ids(h: &Harness<'_, Host>) -> Vec<String> {
    viewer(h).recording(|r| {
        let page = r.markers(i64::MIN..i64::MAX, None, 100);
        page.entries
            .iter()
            .map(|m| m.annotation.id.clone())
            .collect()
    })
}

/// A capture with one marker bundled, as verge writes one.
fn marked() -> Capture {
    let mut cap = fixture();
    cap.markers = vec![(2 * SECOND, 1, "one".into())];
    cap
}

/// The sidecar's markers in place of the bundled ones, once `annotate` returns: in what the
/// recording reads, and in the next answer for the same window, which the graph asks for again.
/// Reading them again opens the recording over the same file and cache: only what opening it
/// reads is read again, no data block. `None` brings the bundled markers back.
#[test]
fn annotate_puts_a_sidecars_markers_in_and_reads_no_block_again() {
    let cap = marked();
    let file = cap.write();
    let window = SECOND..3 * SECOND;
    let (mut h, reads, opening) = showing_logged(file.clone(), window.clone());
    assert_eq!(ids(&h), ["verge/marker/1"]);
    let queried: BTreeSet<u64> = reads.log().into_iter().collect();
    let blocks: BTreeSet<u64> = queried.difference(&opening).copied().collect();
    assert!(!blocks.is_empty(), "the window's query read blocks");
    reads.clear();
    let sent = viewer(&h).sent();
    viewer(&h)
        .annotate(Some((&hand(&file, ADDED), &[])))
        .unwrap();
    assert_eq!(ids(&h), ["added"]);
    assert_eq!(viewer(&h).sent(), None, "the graph asks again");
    assert!(sent.is_some());
    // The same window again, its answer holding the new note.
    stepped(&mut h, "the note in the answer", |h| {
        viewer(h).answer().is_some_and(|a| {
            a.window == window
                && (a.markers.window.entries.iter()).any(|m| m.annotation.id == "added")
        })
    });
    let again: BTreeSet<u64> = reads.log().into_iter().collect();
    assert!(
        again.is_subset(&opening),
        "{again:?} read past opening's {opening:?}"
    );
    assert!(again.is_disjoint(&blocks), "{again:?} read a block again");
    viewer(&h).annotate(None).unwrap();
    assert_eq!(ids(&h), ["verge/marker/1"]);
}

/// What the viewer says of its recording follows: whether it has markers, how many, and what its
/// annotations leave out. Its bundle holds a sidecar of a later version, which leaves its chart
/// out; a sidecar of no annotation has none of those; `None` reads the bundle again.
#[test]
fn annotate_takes_the_facts_of_the_annotations_it_reads() {
    let plain = fixture().write();
    let footer = Footer::parse_file(&plain).unwrap();
    let later = hand(&plain, ADDED)
        .replace("tickwave-annotations/1\"", "tickwave-annotations/1.9\"")
        + "[[chart]]\nid = \"rate\"\nseries = \"swd\"\n";
    let files = BTreeMap::from([("rec.annotations.toml".to_owned(), later)]);
    let file = escapement_tickwave_format::bundle::bundle(&plain, &footer, files, 3).unwrap();
    let (h, _reads, _) = showing_logged(file.clone(), SECOND..3 * SECOND);
    let v = viewer(&h);
    let facts = |v: &Viewer| {
        let left_out = v.recording(|r| r.markers_left_out().len());
        (
            v.facts().markers,
            v.recording(|r| r.marker_count()),
            left_out,
        )
    };
    assert_eq!(facts(v), (true, 1, 1));
    v.annotate(Some((&hand(&file, ""), &[]))).unwrap();
    assert_eq!(facts(v), (false, 0, 0));
    v.annotate(None).unwrap();
    assert_eq!(facts(v), (true, 1, 1));
}

/// An error keeps what the viewer had, here a sidecar's note: a sidecar that doesn't resolve, and
/// a viewer `release` let go of, whose reads fail until `reopen`, which reads the bundle again.
#[test]
fn annotate_keeps_what_the_viewer_had_on_an_error() {
    let cap = marked();
    let file = cap.write();
    let (mut h, _reads, _) = showing_logged(file.clone(), SECOND..3 * SECOND);
    viewer(&h)
        .annotate(Some((&hand(&file, ADDED), &[])))
        .unwrap();
    let wrong = hand(&fixture().write(), ADDED).replace("blake3:", "blake3:0");
    assert!(matches!(
        viewer(&h).annotate(Some((&wrong, &[]))),
        Err(Error::Annotations(_))
    ));
    // Nothing left for the query thread to put in place.
    let t = Instant::now();
    while !viewer(&h).idle() {
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "the query thread idle"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(ids(&h), ["added"]);
    viewer(&h).release();
    let failed = viewer(&h).annotate(None);
    assert!(failed.is_err(), "{failed:?}");
    assert_eq!(ids(&h), ["added"]);
    viewer(&h).reopen().unwrap();
    stepped(&mut h, "the reopened recording, its bundle read", |h| {
        ids(h) == ["verge/marker/1"]
    });
}

/// A live viewer's file its writer hasn't finished is `Error::Unfinished`, as opening it is, and
/// the viewer carries on with its writer's markers.
#[cfg(feature = "live")]
#[test]
fn annotate_on_a_file_still_being_written_is_unfinished() {
    let mut live = Live::new(fixture());
    live.write(3000);
    let snapshot = live.mark(SECOND, 1);
    let ctx = egui::Context::default();
    let v = Viewer::live(&ctx, &live.path, snapshot).unwrap();
    let before = v.recording(|r| r.marker_count());
    let hand = "format = \"tickwave-annotations/1\"\n".to_owned() + ADDED;
    assert!(matches!(
        v.annotate(Some((&hand, &[]))),
        Err(Error::Unfinished)
    ));
    assert!(matches!(v.annotate(None), Err(Error::Unfinished)));
    assert_eq!(v.recording(|r| r.marker_count()), before);
    assert_eq!(before, 1);
}

/// A live viewer shows the annotations of a finished recording it is given beside those its writer
/// writes, before and after, in their order; with None, or with one that has none, its writer's own
/// alone.
#[cfg(feature = "live")]
#[test]
fn a_live_viewer_shows_the_annotations_it_is_given_beside_the_writers() {
    let mut live = Live::new(fixture());
    let snapshot = live.write(3000);
    let mut h = harness(ViewState {
        window: Window::At(2 * SECOND..3 * SECOND),
        ..ViewState::default()
    });
    h.state_mut().notes = Some(Notes::Always);
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    let said =
        |label: &'static str| move |h: &Harness<'_, Host>| texts(h).iter().any(|(t, _)| t == label);
    stepped(&mut h, "an answer", |h| viewer(h).answer().is_some());
    assert!(!viewer(&h).facts().markers);
    // Its channels with no data, longer than what is written so far, and the note.
    let empty = {
        let (w, mut out) = live.cap.writer();
        let length = 100 * SECOND;
        out.extend(
            w.finish(length, &[length; 5], Default::default())
                .unwrap()
                .tail,
        );
        out
    };
    let last = ADDED.replace("added", "last").replace("500", "800");
    let hand = hand(&empty, &format!("{last}{ADDED}"));
    let empty: Arc<[u8]> = empty.into();
    let given = || Recording::open(Arc::new(Arc::clone(&empty)), Cache::new(0)).unwrap();
    viewer(&h).annotate_from(Some(given().with_sidecar(&hand, &[]).unwrap()));
    stepped(&mut h, "the note", said("added"));
    assert!(viewer(&h).facts().markers);
    live.write(6000);
    let later = live.mark(2_600_000, 1);
    viewer(&h).update(later);
    stepped(&mut h, "the recording longer", |h| {
        viewer(h).recording(|r| r.length()) == 6 * SECOND && !viewer(h).busy()
    });
    stepped(&mut h, "the writer's marker", said("1 marker 1"));
    let shown = |h: &Harness<'_, Host>| {
        let markers = viewer(h).answer().unwrap().markers.clone();
        assert_eq!(markers.notes_anywhere, Some(true));
        let of = markers.window.entries.into_iter();
        let ids: Vec<String> = of.map(|m| m.annotation.id).collect();
        assert_eq!(markers.window.total, ids.len());
        ids
    };
    let writers = shown(&h).remove(1);
    assert_eq!(shown(&h), ["added", &writers, "last"]);
    viewer(&h).annotate_from(None);
    stepped(&mut h, "the writer's alone", |h| !said("added")(h));
    assert_eq!(shown(&h), [&*writers]);
    viewer(&h).annotate_from(Some(given()));
    h.run_steps(2);
    stepped(&mut h, "none beside them", |h| !viewer(h).busy());
    assert!(viewer(&h).facts().markers);
    assert_eq!(shown(&h), [writers]);
}

/// The lane of notes draws a note `annotate` adds.
#[test]
fn the_lane_draws_a_note_annotate_adds() {
    let file = fixture().write();
    let (mut h, _reads, _) = showing_logged(file.clone(), 2 * SECOND..3 * SECOND);
    let said = |h: &Harness<'_, Host>| texts(h).iter().any(|(t, _)| t == "added");
    assert!(!said(&h));
    viewer(&h)
        .annotate(Some((&hand(&file, ADDED), &[])))
        .unwrap();
    stepped(&mut h, "the added note drawn", said);
}

/// While `annotate` waits for the query thread, which a read holds, frames read the slot and the
/// recording: nothing holds the slot while it waits. It returns once the query has let go.
#[test]
fn frames_go_on_while_annotate_waits_for_a_query_held_in_a_read() {
    let file = fixture().write();
    let (mut h, reads, opening) = showing_logged(file.clone(), SECOND..2 * SECOND);
    let _let_go = LetGo(Arc::clone(&reads));
    // A window whose blocks no query has read, its first read held.
    reads.hold(opening.clone());
    h.state_mut().state.window = Window::At(15 * SECOND..16 * SECOND);
    h.step();
    let t = Instant::now();
    while reads.waiting.load(Ordering::SeqCst) == 0 {
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "the query held in a read"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let returned = Arc::new(AtomicBool::new(false));
    std::thread::scope(|s| {
        let v = viewer(&h);
        let added = hand(&file, ADDED);
        let done = Arc::clone(&returned);
        let call = s.spawn(move || {
            let r = v.annotate(Some((&added, &[])));
            done.store(true, Ordering::SeqCst);
            r
        });
        let t = Instant::now();
        while v.annotating() == 0 {
            assert!(t.elapsed() < Duration::from_secs(10), "annotate waiting");
            std::thread::sleep(Duration::from_millis(1));
        }
        // It waits for the query thread; frames read the slot and the recording meanwhile.
        for _ in 0..5 {
            let _ = v.answer();
            let _ = v.busy();
            let _ = v.recording(|r| r.length());
        }
        assert!(
            !returned.load(Ordering::SeqCst),
            "annotate returned with the query held"
        );
        reads.let_go();
        call.join().unwrap().unwrap();
    });
    assert_eq!(ids(&h), ["added"]);
    h.run_steps(2);
}

/// Of a `reopen` and an `annotate` after it, the `annotate` returns last and wins, though the
/// reopened recording may not yet be in place when it asks; an `annotate` and a `reopen` after
/// it, the reopen.
#[test]
fn the_last_of_reopen_and_annotate_to_return_wins() {
    let cap = marked();
    let file = cap.write();
    let (mut h, _reads, _) = showing_logged(file.clone(), SECOND..3 * SECOND);
    viewer(&h).reopen().unwrap();
    viewer(&h)
        .annotate(Some((&hand(&file, ADDED), &[])))
        .unwrap();
    h.run_steps(5);
    stepped(&mut h, "settled", |h| !viewer(h).busy());
    assert_eq!(ids(&h), ["added"]);
    viewer(&h).reopen().unwrap();
    stepped(&mut h, "the reopened recording in place", |h| {
        !viewer(h).busy() && ids(h) == ["verge/marker/1"]
    });
}
