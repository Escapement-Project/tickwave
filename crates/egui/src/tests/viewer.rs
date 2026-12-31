//! The viewer: its latest-only slot, its repaints, a live recording and a reopen.

use std::io::Write as _;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use escapement_tickwave_format::recut::Recutter;
use escapement_tickwave_format::writer::WriteOptions;
use escapement_tickwave_view::{Error, MarkerQuery};

use super::*;
use crate::Window;
use crate::viewer::Request;

fn request(window: Range<i64>, stretch: Option<Range<i64>>) -> Request {
    Request {
        window: Window::At(window),
        now: None,
        columns: 64,
        channels: vec![I],
        flags: Vec::new(),
        strip: None,
        fallbacks: Vec::new(),
        measures_window: true,
        stretch,
        markers: MarkerQuery::default(),
    }
}

/// Waits for the query thread to have started a query.
fn started(v: &Viewer) {
    for _ in 0..400 {
        if v.started() {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("no query started");
}

#[test]
fn superseded_queries_cannot_replace_a_new_stretch() {
    let ctx = egui::Context::default();
    let gate = Arc::new(Gate::default());
    let v = gated(&ctx, fixture().write(), &gate, false);
    // What the viewer holds is the queries' alone.
    v.no_sketch();
    // After the viewer, so it opens the gate before the viewer waits for its thread.
    let _opens = Opens(Arc::clone(&gate));
    let stretch = |g: i64| Some(g * SECOND / 10..(g + 1) * SECOND / 10);
    gate.close();
    // The first is under way, held at its first read; the rest arrive while it waits.
    v.request(request(12 * SECOND..14 * SECOND, stretch(1)));
    started(&v);
    for g in 2..=20 {
        v.request(request(12 * SECOND..14 * SECOND, stretch(g)));
    }
    // The first's read goes through, and it stops at its next block, cancelled; the last starts
    // and is held at its first read.
    gate.pass(1);
    for _ in 0..400 {
        if v.runs() == 1 && v.started() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!((v.runs(), v.started()), (1, true));
    // A cancelled query reports nothing: no answer, no failure.
    assert!(v.held().is_none());
    assert_eq!(v.failure(), None);
    gate.open();
    let mut seen = Vec::new();
    for _ in 0..400 {
        if let Some(held) = v.held() {
            seen.push(held.request.stretch.clone());
            if held.request.stretch == stretch(20) {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!seen.is_empty(), "no answer");
    assert!(seen.iter().all(|s| *s == stretch(20)), "{seen:?}");
    let s = &v.answer().unwrap().statistics[1];
    assert_eq!(s.interval, stretch(20).unwrap());
    // The first, cancelled, and the last: the ones between were replaced before they started.
    assert_eq!(v.runs(), 2);
}

/// A viewer dropped while a query's read is out goes at once, and what its opener holds with it;
/// the query thread ends by itself once the read returns, the last to hold the file.
#[test]
fn a_dropped_viewer_waits_for_no_read() {
    let gate = Arc::new(Gate::default());
    let opens = Opens(Arc::clone(&gate));
    let file: Arc<[u8]> = fixture().write().into();
    let kept = Arc::new(());
    let (held, read) = (Arc::downgrade(&kept), Arc::downgrade(&file));
    let through = Arc::clone(&gate);
    let open = move || {
        let _ = &kept;
        Ok(Arc::new(Gated {
            bytes: Arc::new(Arc::clone(&file)),
            gate: Arc::clone(&through),
        }) as Arc<dyn Bytes>)
    };
    let v = Viewer::with_opener(&egui::Context::default(), Box::new(open), 0).unwrap();
    gate.close();
    v.request(request(0..SECOND, None));
    until("the read is out", || gate.holding() == 1);
    let (tx, dropped) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(v);
        let _ = tx.send(());
    });
    (dropped.recv_timeout(Duration::from_secs(20))).expect("the drop returns");
    assert_eq!(gate.holding(), 1, "the read is still out");
    assert_eq!(held.strong_count(), 0, "the opener is gone");
    drop(opens);
    until("the thread ends", || read.strong_count() == 0);
}

#[test]
fn an_answer_asks_egui_for_a_frame() {
    let ctx = egui::Context::default();
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&asked);
    ctx.set_request_repaint_callback(move |_| {
        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    let gate = Arc::new(Gate::default());
    let v = gated(&ctx, fixture().write(), &gate, true);
    let before = asked.load(std::sync::atomic::Ordering::Relaxed);
    v.request(request(0..SECOND, None));
    // The answer is in the slot a moment before the thread asks for the frame.
    let asked_for = || asked.load(std::sync::atomic::Ordering::Relaxed) > before;
    for _ in 0..400 {
        if v.answer().is_some() && asked_for() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(v.answer().is_some());
    assert!(asked_for());
}

#[test]
fn a_file_that_is_not_a_recording_is_refused_at_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty.tickwave");
    std::fs::write(&path, b"").unwrap();
    let ctx = egui::Context::default();
    assert!(Viewer::open(&ctx, &path).is_err());
}

/// The repaint the last frame asked for.
fn repaint(h: &Harness<'_, Host>) -> Duration {
    h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
}

/// Steps until the view asks for no frame of its own: what it reads aside lands when it does.
fn rests(h: &mut Harness<'_, Host>) {
    let t = Instant::now();
    while repaint(h) <= Duration::from_secs(1) {
        assert!(t.elapsed() < Duration::from_secs(10), "{:?}", repaint(h));
        std::thread::sleep(Duration::from_millis(1));
        h.step();
    }
}

#[test]
fn a_live_recording_is_followed_and_a_reopen_keeps_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live.tickwave");
    let cap = Capture::new(1000, 10_000, noisy);
    let (mut w, head) = cap.writer();
    let mut file = std::fs::File::create(&path).unwrap();
    file.write_all(&head).unwrap();
    let mut write = |w: &mut escapement_tickwave_format::writer::Writer, pairs: Range<u64>| {
        let end = cap.tick(pairs.end);
        cap.items(w, pairs);
        w.flush(end).unwrap();
        file.write_all(&w.take_output()).unwrap();
        file.flush().unwrap();
        w.snapshot()
    };
    let snapshot = write(&mut w, 0..2000);
    let state = ViewState {
        window: Window::Follow { span: SECOND },
        ..ViewState::default()
    };
    let mut h = harness(state.clone());
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &path, snapshot).unwrap());
    let a = followed(&mut h, 2 * SECOND);
    assert_eq!(a.extent, Some(0..2 * SECOND));

    // A newer snapshot: within a quarter of a second of egui's time the window ends with it.
    let snapshot = write(&mut w, 2000..5000);
    viewer(&h).update(snapshot);
    let a = followed(&mut h, 5 * SECOND);
    assert_eq!(a.extent, Some(0..5 * SECOND));
    assert_eq!(h.state().state, state);

    // Not finished yet: the viewer keeps what it has.
    assert!(matches!(viewer(&h).reopen(), Err(Error::Unfinished)));
    assert!(viewer(&h).facts().live);

    let snapshot = write(&mut w, 5000..cap.count);
    viewer(&h).update(snapshot);
    let live = followed(&mut h, 10 * SECOND);
    file.write_all(&cap.finish(w)).unwrap();
    file.flush().unwrap();
    viewer(&h).reopen().unwrap();
    // The same view asked again of the finished file.
    for _ in 0..400 {
        h.step();
        if !Arc::ptr_eq(&viewer(&h).answer().unwrap(), &live) {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let a = viewer(&h).answer().unwrap();
    assert!(!Arc::ptr_eq(&a, &live), "no answer from the finished file");
    assert_eq!(a.window, 9 * SECOND..10 * SECOND);
    assert_eq!(a.extent, Some(0..10 * SECOND));
    assert!(!viewer(&h).facts().live);
    assert_eq!(h.state().state, state);
    // Finished, it asks for no frames of its own once its answer has landed.
    for _ in 0..5 {
        h.step();
    }
    assert!(repaint(&h) > Duration::from_secs(1), "{:?}", repaint(&h));
}

/// The finished file's own viewer, put in place of the one that followed it, draws what that one
/// drew from its first frame, and then what it reads itself.
#[test]
fn a_viewer_that_takes_anothers_place_draws_its_answer_first() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live.tickwave");
    let cap = Capture::new(1000, 2000, noisy);
    let (mut w, mut file) = cap.writer();
    cap.items(&mut w, 0..cap.count);
    w.flush(cap.length()).unwrap();
    file.extend(w.take_output());
    std::fs::write(&path, &file).unwrap();
    let mut h = harness(ViewState {
        window: Window::At(0..SECOND),
        ..ViewState::default()
    });
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &path, w.snapshot()).unwrap());
    let live = answered(&mut h, 0..SECOND);
    file.extend(cap.finish(w));
    std::fs::write(&path, &file).unwrap();
    let finished = Viewer::open(&h.ctx, &path).unwrap();
    finished.take_place_of(viewer(&h));
    assert!(Arc::ptr_eq(&finished.answer().unwrap(), &live));
    h.state_mut().viewer = Some(finished);
    stepped(&mut h, "an answer of its own", |h| {
        !Arc::ptr_eq(&viewer(h).answer().unwrap(), &live)
    });
    let own = viewer(&h).answer().unwrap();
    assert_eq!(own.window, live.window);
    // It has one of its own by now.
    let other = Viewer::open(&h.ctx, &path).unwrap();
    viewer(&h).take_place_of(&other);
    assert!(Arc::ptr_eq(&viewer(&h).answer().unwrap(), &own));
}

#[test]
fn only_a_graph_following_the_hosts_now_asks_for_every_frame() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live.tickwave");
    let cap = Capture::new(1000, 2000, noisy);
    let (mut w, head) = cap.writer();
    cap.items(&mut w, 0..cap.count);
    w.flush(cap.length()).unwrap();
    let mut file = head;
    file.extend(w.take_output());
    std::fs::write(&path, &file).unwrap();
    let following = ViewState {
        window: Window::Follow { span: SECOND },
        ..ViewState::default()
    };
    let mut h = harness(following.clone());
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &path, w.snapshot()).unwrap());
    followed(&mut h, 2 * SECOND);
    rests(&mut h);
    // It ends at the host's now, which moves.
    h.state_mut().now = Some(2 * SECOND);
    for _ in 0..5 {
        h.step();
    }
    assert_eq!(repaint(&h), Duration::ZERO);
    // A window of its own on the same recording: no frame of its own once its answer landed.
    h.state_mut().state.window = Window::At(0..SECOND);
    answered(&mut h, 0..SECOND);
    rests(&mut h);

    let finished = dir.path().join("finished.tickwave");
    std::fs::write(&finished, cap.write()).unwrap();
    let mut h = harness(following);
    h.state_mut().viewer = Some(Viewer::open(&h.ctx, &finished).unwrap());
    answered(&mut h, SECOND..2 * SECOND);
    rests(&mut h);
}

#[test]
fn a_snapshot_given_a_finished_recording_is_its_failure() {
    let ctx = egui::Context::default();
    let gate = Arc::new(Gate::default());
    let mut cap = fixture();
    cap.lost = std::iter::once(500..502).collect();
    let v = gated(&ctx, cap.write(), &gate, true);
    // What a host reads of the whole capture for its notes.
    assert_eq!(v.recording(|r| r.lost(I)), 2);
    let (w, _) = cap.writer();
    v.update(w.snapshot());
    for _ in 0..400 {
        if v.failure().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        v.failure().as_deref(),
        Some("the recording is finished: it takes no snapshot")
    );
}

#[test]
fn a_reopen_after_compaction_reads_the_file_renamed_over_the_live_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live.tickwave");
    let cap = Capture::new(1000, 10_000, noisy);
    let (mut w, head) = cap.writer();
    let mut file = std::fs::File::create(&path).unwrap();
    file.write_all(&head).unwrap();
    let mut write = |w: &mut escapement_tickwave_format::writer::Writer, pairs: Range<u64>| {
        let end = cap.tick(pairs.end);
        cap.items(w, pairs);
        w.flush(end).unwrap();
        file.write_all(&w.take_output()).unwrap();
        file.flush().unwrap();
        w.snapshot()
    };
    let snapshot = write(&mut w, 0..4000);
    let state = ViewState {
        window: Window::Follow { span: SECOND },
        ..ViewState::default()
    };
    let mut h = harness(state.clone());
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &path, snapshot).unwrap());
    followed(&mut h, 4 * SECOND);

    // Before the writer finishes, a reopen finds no footer and the live recording stays.
    assert!(matches!(viewer(&h).reopen(), Err(Error::Unfinished)));
    let snapshot = write(&mut w, 4000..cap.count);
    viewer(&h).update(snapshot);
    let live = followed(&mut h, 10 * SECOND);
    assert!(viewer(&h).facts().live);

    // The writer finishes in place; a compacted copy is written beside it and renamed over it.
    file.write_all(&cap.finish(w)).unwrap();
    file.flush().unwrap();
    let finished = std::fs::read(&path).unwrap();
    let mut recut = Recutter::new(WriteOptions::default().with_level(1));
    recut.feed(&finished).unwrap();
    let mut compacted = recut.take_output();
    compacted.extend(recut.finish().unwrap().tail);
    let beside = dir.path().join("live.tickwave.compacting");
    std::fs::write(&beside, &compacted).unwrap();
    std::fs::rename(&beside, &path).unwrap();
    // The file the writer wrote, now unlinked, empties: nothing can be read from it any more,
    // so an answer that lands is the compacted file's.
    file.set_len(0).unwrap();

    viewer(&h).reopen().unwrap();
    for _ in 0..400 {
        h.step();
        if !Arc::ptr_eq(&viewer(&h).answer().unwrap(), &live) {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let a = viewer(&h).answer().unwrap();
    assert!(!Arc::ptr_eq(&a, &live), "no answer from the compacted file");
    assert_eq!(a.window, 9 * SECOND..10 * SECOND);
    assert_eq!(a.extent, Some(0..10 * SECOND));
    assert!(!viewer(&h).facts().live);
    assert_eq!(h.state().state, state);
    h.step();
    assert_eq!(viewer(&h).failure(), None);
}

/// What a thread of its own reads comes a part at a time, asks for frames, and is read no further
/// once dropped. While it reads, the plot's questions are answered.
#[test]
#[cfg(feature = "decode")]
fn a_reading_of_its_own_ends_as_it_is_let_go() {
    let ctx = egui::Context::default();
    let gate = Arc::new(Gate::default());
    let v = gated(&ctx, fixture().write(), &gate, true);
    let (ended, end) = std::sync::mpsc::channel();
    let reading = v.alone(move |recording, cancel, give| {
        give(recording.length());
        let t = std::time::Instant::now();
        while !cancel.load(Ordering::Relaxed) && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
        }
        ended.send(cancel.load(Ordering::Relaxed)).unwrap();
    });
    let t = std::time::Instant::now();
    let mut parts = Vec::new();
    while parts.is_empty() {
        assert!(t.elapsed() < Duration::from_secs(20), "no part");
        let (more, over) = reading.take();
        assert!(!over);
        parts.extend(more);
    }
    assert_eq!(parts, [v.facts().length]);
    v.request(request(0..v.facts().length, None));
    while v.answer().is_none() {
        assert!(t.elapsed() < Duration::from_secs(20), "no answer");
        std::thread::sleep(Duration::from_millis(1));
    }
    drop(reading);
    assert_eq!(end.recv_timeout(Duration::from_secs(20)), Ok(true));
}

/// Another try is made only of what one may answer, and none once it is let go of.
#[test]
#[cfg(feature = "decode")]
fn a_read_is_made_again_until_it_is_let_go_of() {
    use super::super::viewer::{REPLACED, insist};
    let (cancel, tries) = (AtomicBool::new(false), std::cell::Cell::new(0));
    let fails = |kind: std::io::ErrorKind| {
        tries.set(0);
        let read = || {
            tries.set(tries.get() + 1);
            Err::<(), _>(Error::Io(kind.into()))
        };
        insist(&cancel, &|_| cancel.store(true, Ordering::Relaxed), read)
    };
    assert!(matches!(fails(REPLACED), Err(Error::Io(_))));
    assert!(!cancel.load(Ordering::Relaxed), "it isn't to be made again");
    let t = std::time::Instant::now();
    let gone = std::io::ErrorKind::ConnectionReset;
    assert!(matches!(fails(gone), Err(Error::Cancelled)));
    assert!(t.elapsed().as_secs_f64() < 1.0 && tries.get() == 1);
}

/// What is read beside the plot and fails is missing from the answer. Asked for again it waits as long
/// as the plot does, and what is asked after that doesn't.
#[test]
#[cfg(feature = "decode")]
fn what_fails_beside_the_plot_is_read_again_later() {
    use super::super::viewer::{Pending, RETRY, SmallAsk, Smalls};
    let ctx = egui::Context::default();
    let gate = Arc::new(Gate::default());
    let v = gated(&ctx, fixture().write(), &gate, false);
    let ask = || {
        v.aside(SmallAsk {
            channel: 0,
            whole: true,
            rows: vec![(1_000, 900..1_100)],
            columns: 20,
            shape: Arc::default(),
        })
    };
    let read = |pending: &Pending<Smalls>| {
        let t = std::time::Instant::now();
        loop {
            if let Some(read) = pending.poll() {
                return (read.unwrap(), t.elapsed().as_secs_f64());
            }
            assert!(t.elapsed() < Duration::from_secs(20), "no answer");
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    gate.fail(true);
    let (first, _) = read(&ask());
    assert!(first.whole.is_none() && first.rows.is_empty());
    let (failed, again) = (gate.failed(), ask());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(gate.failed(), failed);
    gate.fail(false);
    let (all, took) = read(&again);
    assert!(took > RETRY - 1.0, "{took}");
    assert!(all.whole.is_some() && all.rows[0].1.answer.is_some());
    let (_, took) = read(&ask());
    assert!(took < 1.0, "{took}");
}

/// A frame can come between a thread's answer and its end: it has the answer, whole.
#[test]
#[cfg(feature = "decode")]
fn an_answer_is_taken_before_its_thread_ends() {
    use std::task::Poll;
    let ctx = egui::Context::default();
    let gate = Arc::new(Gate::default());
    let v = gated(&ctx, fixture().write(), &gate, true);
    let waits = |answers: bool| {
        let (go, going) = std::sync::mpsc::channel::<()>();
        let reading = v.alone(move |recording, _, give| {
            if answers {
                give(recording.length());
            }
            _ = going.recv();
        });
        (go, reading)
    };
    let within = |reading: &super::super::viewer::Alone<i64>| {
        let t = std::time::Instant::now();
        loop {
            match reading.answer() {
                Poll::Ready(is) => return is,
                Poll::Pending => assert!(t.elapsed() < Duration::from_secs(20), "no answer"),
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    let (go, reading) = waits(true);
    assert_eq!(within(&reading), Some(v.facts().length));
    drop(go);
    let (go, reading) = waits(false);
    assert_eq!(reading.answer(), Poll::Pending);
    drop(go);
    assert_eq!(within(&reading), None);
}
