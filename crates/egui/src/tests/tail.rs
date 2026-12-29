//! The live tail as a host drives it: snapshots coming faster than the query thread answers
//! them, what `busy` promises, a snapshot given after a reopen, a reopen before the writer
//! finishes, the now a snapshot's follow-up ends at, a window of its own asked again after each
//! snapshot, and the slot's gates on what it runs.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Pos2, vec2};
use escapement_tickwave_view::format::snapshot::Snapshot;
use escapement_tickwave_view::{Answer, Drawn, Error, MarkerQuery};

use super::live::Live;
use super::*;
use crate::viewer::Request;
use crate::{ViewerOptions, Window};

fn request(window: Window) -> Request {
    Request {
        window,
        now: None,
        columns: 640,
        channels: vec![I],
        flags: Vec::new(),
        strip: Some((I, 640)),
        fallbacks: Vec::new(),
        measures_window: true,
        stretch: None,
        markers: MarkerQuery::default(),
    }
}

fn follow(span: i64) -> Request {
    request(Window::Follow { span })
}

fn span(v: &Viewer) -> Option<i64> {
    v.answer().map(|a| a.window.end - a.window.start)
}

fn extent_end(v: &Viewer) -> Option<i64> {
    v.answer().and_then(|a| a.extent.as_ref().map(|e| e.end))
}

#[test]
fn a_users_change_is_asked_at_once_while_snapshots_come_faster_than_their_follow_ups() {
    let mut live = Live::new(Capture::new(1000, 100_000, noisy));
    let snapshot = live.write(4000);
    let gate = Arc::new(Gate::default());
    let mut h = harness(ViewState {
        window: Window::Follow { span: SECOND },
        ..ViewState::default()
    });
    h.state_mut().viewer = Some(gated_live(&h.ctx, &live.path, snapshot, &gate));
    let _opens = Opens(Arc::clone(&gate));
    followed(&mut h, 4 * SECOND);
    // A snapshot every frame, and each read 2 ms: each follow-up runs for several frames, and
    // the next snapshot waits for it.
    gate.slow(2000);
    let mut pairs = 4000;
    let mut frame = |h: &mut Harness<'_, Host>| {
        pairs += 5;
        viewer(h).update(live.write(pairs));
        h.step();
    };
    for _ in 0..200 {
        frame(&mut h);
        if viewer(&h).started() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        viewer(&h).started() && viewer(&h).busy(),
        "a follow-up runs"
    );
    let issued = viewer(&h).issued();
    h.state_mut().state.window = Window::Follow { span: 2 * SECOND };
    frame(&mut h);
    assert_eq!(
        viewer(&h).issued(),
        issued + 1,
        "asked in the frame it changed"
    );
    // Another change while that request runs waits for it, so a pan never cancels its own
    // queries; its answer lands while the snapshots go on, and then the next is asked.
    h.state_mut().state.window = Window::Follow { span: 3 * SECOND };
    let lands = |h: &Harness<'_, Host>, span: i64| {
        (viewer(h).held()).is_some_and(|x| x.request.window == Window::Follow { span })
    };
    for _ in 0..1000 {
        if lands(&h, 2 * SECOND) {
            break;
        }
        assert_eq!(
            viewer(&h).issued(),
            issued + 1,
            "asked over a request running"
        );
        frame(&mut h);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(lands(&h, 2 * SECOND));
    for _ in 0..1000 {
        frame(&mut h);
        if lands(&h, 3 * SECOND) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(lands(&h, 3 * SECOND));
    assert_eq!(viewer(&h).issued(), issued + 2);
}

#[test]
fn busy_holds_from_a_snapshot_given_until_its_answer_lands() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let ctx = egui::Context::default();
    let snapshot = live.write(3000);
    let v = Viewer::live(&ctx, &live.path, snapshot).unwrap();
    v.request(follow(SECOND));
    until("the first answer", || !v.busy() && v.answer().is_some());
    for k in 1..=20u64 {
        let to = 3000 + 50 * k;
        v.update(live.write(to));
        let end = live.cap.tick(to);
        // Read in this order, an answer read after `busy` is no older than the one then.
        until("the snapshot's answer", || {
            let busy = v.busy();
            let covered = extent_end(&v) == Some(end);
            assert!(
                busy || covered,
                "snapshot {k}: not busy, answer to {:?}",
                extent_end(&v)
            );
            covered && !busy
        });
    }
    assert_eq!(v.failure(), None);
}

#[test]
fn busy_holds_while_a_snapshot_is_taken() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let ctx = egui::Context::default();
    let snapshot = live.write(3000);
    let v = Viewer::live(&ctx, &live.path, snapshot).unwrap();
    v.request(follow(SECOND));
    until("the first answer", || !v.busy() && v.answer().is_some());
    let snapshots = v.snapshots();
    // A read of the recording holds the query thread at the snapshot it took, since taking it
    // writes to the recording, until the read is let go.
    let (held, holding) = std::sync::mpsc::channel();
    let (go, going) = std::sync::mpsc::channel::<()>();
    let reader = &v;
    std::thread::scope(|s| {
        // Dropped as an assertion here fails, so the read ends and the scope can join it.
        let go = go;
        s.spawn(move || {
            reader.recording(|_| {
                held.send(()).unwrap();
                let _ = going.recv();
            })
        });
        holding.recv().unwrap();
        v.update(live.write(3500));
        until("the query thread held at the snapshot", || v.applying());
        assert_eq!(v.snapshots(), snapshots, "still being taken");
        assert!(v.busy(), "busy while it is taken");
        go.send(()).unwrap();
    });
    until("its answer", || {
        !v.busy() && extent_end(&v) == Some(3500 * MS)
    });
}

#[test]
fn a_snapshot_given_after_a_reopen_is_dropped() {
    let mut live = Live::new(Capture::new(1000, 4000, noisy));
    let ctx = egui::Context::default();
    let snapshot = live.write(3000);
    let v = Viewer::live(&ctx, &live.path, snapshot).unwrap();
    v.request(follow(SECOND));
    until("the first answer", || !v.busy() && v.answer().is_some());
    // One the host took before the finish, and gives after the reopen.
    let late = live.write(3500);
    live.finish();
    v.reopen().unwrap();
    v.request(follow(SECOND));
    until("the finished file's answer", || {
        !v.busy() && extent_end(&v) == Some(4 * SECOND)
    });
    v.update(late);
    assert!(!v.busy(), "dropped, so nothing waits");
    until("nothing left to run", || v.idle());
    assert_eq!(v.failure(), None);
    v.request(follow(2 * SECOND));
    until("a later answer", || {
        !v.busy() && span(&v) == Some(2 * SECOND)
    });
    assert_eq!((v.failure(), extent_end(&v)), (None, Some(4 * SECOND)));
}

#[test]
fn a_reopen_after_release_of_a_file_still_being_written_carries_on_live() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let ctx = egui::Context::default();
    let snapshot = live.write(3000);
    let v = Viewer::live(&ctx, &live.path, snapshot).unwrap();
    v.request(follow(SECOND));
    until("the first answer", || !v.busy() && v.answer().is_some());
    v.release();
    v.update(live.write(3500));
    until("the query thread waits", || v.idle());
    assert!(v.busy(), "the snapshot waits while the file is let go of");
    assert!(matches!(v.reopen(), Err(Error::Unfinished)));
    // The file read again: the snapshot is taken and its answer lands.
    until("the snapshot's answer", || {
        !v.busy() && extent_end(&v) == Some(3500 * MS)
    });
    assert!(v.facts().live);
    v.request(follow(2 * SECOND));
    until("a later answer", || {
        !v.busy() && span(&v) == Some(2 * SECOND)
    });
    v.update(live.write(4000));
    until("the next snapshot's answer", || {
        !v.busy() && extent_end(&v) == Some(4 * SECOND)
    });
    assert_eq!(v.failure(), None);
}

#[test]
fn a_snapshots_follow_up_ends_its_window_at_the_latest_now() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(ViewState {
        window: Window::Follow { span: SECOND },
        ..ViewState::default()
    });
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    followed(&mut h, 4 * SECOND);
    let issued = viewer(&h).issued();
    // Now past the data, inside what the held answer covers: nothing asked.
    let now = 4 * SECOND + 600 * MS;
    h.state_mut().now = Some(now);
    h.step();
    assert_eq!(viewer(&h).issued(), issued);
    viewer(&h).update(live.write(4200));
    for _ in 0..400 {
        h.step();
        if !viewer(&h).busy() && extent_end(viewer(&h)) == Some(4200 * MS) {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let a = viewer(&h).answer().unwrap();
    assert_eq!(a.extent, Some(0..4200 * MS));
    assert_eq!(viewer(&h).issued(), issued, "the viewer's own follow-up");
    // The window's statistics are those of the window drawn.
    assert_eq!(drawn(&h).window, now - SECOND..now);
    assert_eq!(a.statistics[0].interval, now - SECOND..now);
}

#[test]
fn a_request_waiting_when_a_snapshot_is_taken_runs_once() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let gate = Arc::new(Gate::default());
    let ctx = egui::Context::default();
    let v = gated_live(&ctx, &live.path, snapshot, &gate);
    let _opens = Opens(Arc::clone(&gate));
    v.request(follow(SECOND));
    until("the first answer", || !v.busy() && v.answer().is_some());
    let runs = v.runs();
    // One request held at its first read, a newer one waiting, then a snapshot. Running is not
    // enough: cancelled before its first read, it ends at once, and the newer one can start
    // before the snapshot is given.
    gate.close();
    v.request(follow(2 * SECOND));
    until("it is held at its first read", || gate.holding() == 1);
    v.request(follow(3 * SECOND));
    v.update(live.write(5000));
    gate.open();
    until("the waiting request's answer", || {
        !v.busy() && span(&v) == Some(3 * SECOND) && extent_end(&v) == Some(5 * SECOND)
    });
    until("nothing left to run", || v.idle());
    assert_eq!(
        v.runs(),
        runs + 2,
        "the one cancelled, and the one waiting once"
    );
}

/// Waits until `v` has taken `n` snapshots since it opened and runs nothing.
fn settled(v: &Viewer, n: u64) {
    until("the snapshot taken and nothing under way", || {
        v.snapshots() == n && !v.busy() && v.idle()
    });
}

fn own(window: Range<i64>) -> ViewState {
    ViewState {
        window: Window::At(window),
        ..ViewState::default()
    }
}

/// The pairs whose time the answer's interval `k` measures, of I.
fn samples(a: &Answer, k: usize) -> u64 {
    a.statistics[k].channels[I].as_ref().unwrap().samples
}

#[test]
fn a_window_of_its_own_past_the_newest_data_gains_a_snapshots_samples_and_statistics() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let window = 3500 * MS..4500 * MS;
    let mut h = harness(own(window.clone()));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    answered(&mut h, window.clone());
    settled(viewer(&h), 0);
    h.step();
    let a = viewer(&h).answer().unwrap();
    assert_eq!(samples(&a, 0), 500, "the pairs from 3.5 s to 4 s");
    let plot = plot(&h);
    let x = |t: i64| {
        plot.left()
            + ((t - window.start) as f64 / (window.end - window.start) as f64) as f32 * plot.width()
    };
    let end = super::live::trace_end(&h);
    assert!(
        (end - x(4 * SECOND)).abs() < 2.0,
        "{end} against {}",
        x(4 * SECOND)
    );
    let (issued, extends) = (viewer(&h).issued(), viewer(&h).extends());
    viewer(&h).update(live.write(4200));
    settled(viewer(&h), 1);
    h.step();
    let a = viewer(&h).answer().unwrap();
    assert_eq!(a.extent, Some(0..4200 * MS));
    assert_eq!(a.statistics[0].interval, window);
    assert_eq!(samples(&a, 0), 700, "the pairs from 3.5 s to 4.2 s");
    let end = super::live::trace_end(&h);
    assert!(
        (end - x(4200 * MS)).abs() < 2.0,
        "{end} against {}",
        x(4200 * MS)
    );
    assert_eq!(
        viewer(&h).issued(),
        issued,
        "the viewer's own follow-up, with no pan"
    );
    assert_eq!(
        viewer(&h).extends(),
        extends + 1,
        "the answer held extended"
    );
}

/// What the answer says of I from A to B: the time asked about, the pairs in it, and its least,
/// greatest and mean value in nanoamperes.
fn from_a_to_b(a: &Answer) -> (Range<i64>, u64, Option<[i64; 3]>) {
    let (s, nano) = (&a.statistics[1], |v: f64| (v * 1e9).round() as i64);
    let i = s.channels[I].as_ref().unwrap();
    let figures = || Some([i.min?, i.max?, i.mean()?].map(nano));
    (s.interval.clone(), i.samples, figures())
}

/// While a recording is being written, a stretch that is all there keeps its statistics, one that
/// reaches past the newest data gains each snapshot's pairs, one wholly after it has them once they
/// are there, and each is of the stretch asked about: in a window that follows the newest data, and
/// in one of its own.
#[test]
fn the_statistics_from_a_to_b_grow_only_where_the_stretch_reaches_past_the_newest_data() {
    // Of the pairs in it, by the codes written.
    let codes = |pairs: Range<u64>| {
        let all: Vec<i64> = pairs.map(|k| noisy(k) as i64).collect();
        let (n, sum) = (all.len() as i64, all.iter().sum::<i64>());
        let figures = || Some([*all.iter().min()?, *all.iter().max()?, (sum + n / 2) / n]);
        (n as u64, figures())
    };
    let follow = ViewState {
        window: Window::Follow { span: SECOND },
        ..ViewState::default()
    };
    for state in [follow, own(3500 * MS..4500 * MS)] {
        for (from, to) in [(1200, 2600), (3500, 4300), (4100, 4350)] {
            let mut live = Live::new(Capture::new(1000, 10_000, noisy));
            let snapshot = live.write(4000);
            let mut h = harness(state.clone());
            h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
            h.state_mut().cursor_statistics = true;
            let stretch = from as i64 * MS..to as i64 * MS;
            set_stretch(&mut h, stretch.clone());
            for (n, end) in [4000, 4200, 4400].into_iter().enumerate() {
                if n > 0 {
                    viewer(&h).update(live.write(end));
                }
                h.step();
                settled(viewer(&h), n as u64);
                let (pairs, figures) = codes(from..to.min(end).max(from));
                assert_eq!(
                    from_a_to_b(&viewer(&h).answer().unwrap()),
                    (stretch.clone(), pairs, figures),
                    "{from}..{to} ms with {end} ms written, {:?}",
                    state.window
                );
            }
        }
    }
}

#[test]
fn a_window_wholly_before_the_data_is_asked_again_after_each_snapshot_keeping_every_column() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let ctx = egui::Context::default();
    let snapshot = live.write(4000);
    let v = Viewer::live(&ctx, &live.path, snapshot).unwrap();
    // `around` runs from 0 to 3 s, the data to 4 s.
    v.request(request(Window::At(SECOND..2 * SECOND)));
    settled(&v, 0);
    let held = v.answer().unwrap();
    for (k, to) in [4100, 4200, 4300].into_iter().enumerate() {
        let (runs, extends) = (v.runs(), v.extends());
        v.update(live.write(to));
        settled(&v, k as u64 + 1);
        let at = format!("snapshot {}", k + 1);
        assert_eq!((v.runs(), v.extends()), (runs + 1, extends + 1), "{at}");
        let a = v.answer().unwrap();
        assert_eq!(a.channels, held.channels, "{at}: every column kept");
        assert_eq!(a.statistics[0], held.statistics[0], "{at}");
        assert_eq!(a.extent, Some(0..to as i64 * MS), "{at}");
    }
}

/// Nothing held says where the newest data is: before any data, and after the query failed.
#[test]
fn a_window_of_its_own_with_nothing_held_of_the_data_is_asked_again_after_a_snapshot() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let ctx = egui::Context::default();
    let gate = Arc::new(Gate::default());
    let snapshot = live.write(0);
    let empty = Viewer::live(&ctx, &live.path, snapshot).unwrap();
    let snapshot = live.write(1000);
    let failed = gated_live(&ctx, &live.path, snapshot, &gate);
    let _opens = Opens(Arc::clone(&gate));
    empty.request(request(Window::At(0..SECOND)));
    settled(&empty, 0);
    assert_eq!(empty.answer().unwrap().extent, None);
    gate.fail(true);
    failed.request(request(Window::At(0..SECOND)));
    settled(&failed, 0);
    assert!(failed.answer().is_none() && failed.failure().is_some());
    gate.fail(false);
    let s = live.write(2000);
    empty.update(s.clone());
    failed.update(s);
    for v in [&empty, &failed] {
        settled(v, 1);
        assert_eq!(extent_end(v), Some(2 * SECOND));
    }
}

#[test]
fn a_pan_cancels_a_window_of_its_owns_follow_up_and_nothing_lands_after_its_answer() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let gate = Arc::new(Gate::default());
    let window = 3500 * MS..4500 * MS;
    let mut h = harness(own(window.clone()));
    h.state_mut().viewer = Some(gated_live(&h.ctx, &live.path, snapshot, &gate));
    let _opens = Opens(Arc::clone(&gate));
    answered(&mut h, window.clone());
    settled(viewer(&h), 0);
    let issued = viewer(&h).issued();
    gate.close();
    viewer(&h).update(live.write(4200));
    until("the follow-up held at its first read", || {
        gate.holding() == 1
    });
    assert!(viewer(&h).started());
    let plot = plot(&h);
    drag_with(
        &mut h,
        plot.center(),
        vec2(plot.width() / 4.0, 0.0),
        4,
        |h| {
            assert_eq!(
                viewer(h).issued(),
                issued + 1,
                "the pan asked over the follow-up"
            );
            assert!(viewer(h).cancelled(), "the follow-up cancelled");
            gate.open();
        },
    );
    stepped(&mut h, "the answer to the window the pan left", |h| {
        let state = &h.state().state.window;
        !viewer(h).busy() && viewer(h).held().is_some_and(|x| x.request.window == *state)
    });
    let moved = viewer(&h).answer().unwrap();
    assert_ne!(moved.window, window);
    assert_eq!(
        moved.extent,
        Some(0..4200 * MS),
        "the pan's answer holds the snapshot's samples"
    );
    // The follow-up, cancelled, never landed: only the first answer has its generation.
    let landed = viewer(&h).landed();
    assert_eq!(
        landed.iter().filter(|(g, _)| *g == issued).count(),
        1,
        "{landed:?}"
    );
    assert!(landed.iter().all(|(g, newest)| g == newest), "{landed:?}");
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(viewer(&h).landed(), landed, "nothing landed after it");
    assert!(Arc::ptr_eq(&viewer(&h).answer().unwrap(), &moved));
}

#[test]
fn a_stretch_past_the_newest_data_is_measured_again_after_a_snapshot() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let ctx = egui::Context::default();
    let snapshot = live.write(4000);
    // In a window wholly before the data, a stretch past its end, 4 s.
    let v = Viewer::live(&ctx, &live.path, snapshot).unwrap();
    v.request(Request {
        stretch: Some(3900 * MS..4300 * MS),
        ..request(Window::At(SECOND..2 * SECOND))
    });
    settled(&v, 0);
    assert_eq!(samples(&v.answer().unwrap(), 1), 100);
    let extends = v.extends();
    v.update(live.write(4200));
    settled(&v, 1);
    let a = v.answer().unwrap();
    assert_eq!(samples(&a, 1), 300, "the pairs from 3.9 s to 4.2 s");
    assert_eq!(samples(&a, 0), 1000, "the window's, as they were");
    assert_eq!(v.extends(), extends + 1, "the window's columns kept");
}

/// Markers at 0.5 s, 3.5 s and 4.1 s, numbered from 1.
fn marked() -> Capture {
    let mut cap = Capture::new(1000, 10_000, noisy);
    cap.markers = [500, 3500, 4100]
        .into_iter()
        .zip(1..)
        .map(|(ms, n)| (ms * MS, n, format!("marker {n}")))
        .collect();
    cap
}

#[test]
fn a_snapshot_adding_markers_updates_a_listed_page_in_a_window_before_the_data() {
    let mut live = Live::new(marked());
    let snapshot = live.write(4000);
    let mut h = harness(own(SECOND..2 * SECOND));
    h.state_mut().extras.marker_list = Some((None, 10));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    answered(&mut h, SECOND..2 * SECOND);
    settled(viewer(&h), 0);
    let listed = |v: &Viewer| {
        let page = v.answer().unwrap().markers.list.clone().unwrap();
        let labels: Vec<String> = (page.entries.iter())
            .filter_map(|m| m.annotation.label.clone())
            .collect();
        (page.total, labels)
    };
    assert_eq!(listed(viewer(&h)).0, 2);
    let issued = viewer(&h).issued();
    // Pairs to 4.05 s, no marker among them, then to 4.2 s, past the third.
    viewer(&h).update(live.write(4050));
    settled(viewer(&h), 1);
    assert_eq!(listed(viewer(&h)).0, 2);
    viewer(&h).update(live.write(4200));
    settled(viewer(&h), 2);
    assert_eq!(
        listed(viewer(&h)),
        (
            3,
            vec!["marker 1".into(), "marker 2".into(), "marker 3".into()]
        )
    );
    assert_eq!(viewer(&h).issued(), issued, "the viewer's own follow-up");
}

#[test]
fn a_snapshot_adding_the_successor_asked_of_the_last_marker_updates_it() {
    let mut live = Live::new(marked());
    let snapshot = live.write(4000);
    let mut h = harness(own(SECOND..2 * SECOND));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    let last = viewer(&h).recording(|r| r.markers(i64::MIN..i64::MAX, None, 10).entries[1].cursor);
    assert_eq!(last.tick, 3500 * MS);
    h.state_mut().extras.successor_of = Some(last);
    answered(&mut h, SECOND..2 * SECOND);
    settled(viewer(&h), 0);
    let successor = |v: &Viewer| {
        let (of, next) = v.answer().unwrap().markers.successor.clone().unwrap();
        assert_eq!(of, last);
        next.map(|m| m.cursor.tick)
    };
    assert_eq!(successor(viewer(&h)), None, "the last marker has none");
    viewer(&h).update(live.write(4050));
    settled(viewer(&h), 1);
    assert_eq!(successor(viewer(&h)), None, "no marker added");
    viewer(&h).update(live.write(4200));
    settled(viewer(&h), 2);
    assert_eq!(successor(viewer(&h)), Some(4100 * MS));
}

/// A viewer opened at `snapshot`, asked `request`: what a whole query answers there.
fn fresh(live: &Live, snapshot: Snapshot, request: Request) -> Arc<Answer> {
    let v = Viewer::live(&egui::Context::default(), &live.path, snapshot).unwrap();
    v.request(request);
    settled(&v, 0);
    v.answer().unwrap()
}

/// `a` is `want`, the snapshot each was made from aside, each part said apart where it isn't.
fn assert_same(a: &Answer, want: &Answer, what: &str) {
    assert_eq!(a.channels.len(), want.channels.len(), "{what}");
    for (k, (x, y)) in a.channels.iter().zip(&want.channels).enumerate() {
        assert!(x == y, "{what}: channel {k} of the request differs");
    }
    assert!(a.strip == want.strip, "{what}: the strip differs");
    assert!(
        a.statistics == want.statistics,
        "{what}: the statistics differ"
    );
    assert!(a.markers == want.markers, "{what}: the markers differ");
    assert_eq!(a.extent, want.extent, "{what}: the extent");
    let mut a = a.clone();
    a.revision = want.revision;
    assert!(a == *want, "{what}: the answer differs");
}

/// The four ways a snapshot changes a window that, with a width either side, ends at or before
/// the held answer's extent, each asked again after the snapshot as a fresh viewer answers it.
/// The first: a marker ahead of the newest sample widens the extent past `around`, though the
/// samples end inside it.
#[test]
fn a_window_reaching_past_the_samples_but_not_a_marker_ahead_of_them_gains_the_samples() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let ctx = egui::Context::default();
    live.write(4000);
    let snapshot = live.mark(4050 * MS, 1);
    let v = Viewer::live(&ctx, &live.path, snapshot).unwrap();
    // `around` from 1.05 to 4.05 s; the extent to the marker's 4.05 s and a tick.
    let asked = request(Window::At(2050 * MS..3050 * MS));
    v.request(asked.clone());
    settled(&v, 0);
    let held = v.answer().unwrap();
    assert_eq!(held.extent, Some(0..4050 * MS + 1));
    let snapshot = live.write(4100);
    v.update(snapshot.clone());
    settled(&v, 1);
    let want = fresh(&live, snapshot, asked);
    assert_ne!(
        held.channels, want.channels,
        "the pairs from 4 s inside `around`"
    );
    assert_same(&v.answer().unwrap(), &want, "asked again");
}

/// The second: the extent ends with the analog channels, and a lane behind them takes an edge
/// inside `around` after the pairs have passed it. Where each item promises every channel to its
/// tick, no channel can take one behind the pairs; this capture promises with its flushes alone,
/// so its lanes lag the pairs by up to a second, as verge's lag by up to a message.
#[test]
fn a_lane_behind_the_analog_channels_fills_in_a_window_before_their_end() {
    let mut cap = Capture::new(1000, 10_000, noisy);
    cap.promise_with_items = false;
    let mut live = Live::new(cap);
    let ctx = egui::Context::default();
    let snapshot = live.write_unflushed(4500);
    let v = Viewer::live(&ctx, &live.path, snapshot).unwrap();
    // Unflushed, the last pair's time is a tick: the pairs end at 4.499 s and a tick, and
    // `around` ends there too.
    let end = 4499 * MS + 1;
    let asked = Request {
        channels: vec![I, DIO3],
        ..request(Window::At(end - 2 * SECOND..end - SECOND))
    };
    v.request(asked.clone());
    settled(&v, 0);
    let held = v.answer().unwrap();
    assert_eq!((held.extent.clone(), held.around.end), (Some(0..end), end));
    live.edge(DIO3, 4200 * MS);
    let snapshot = live.write(4600);
    v.update(snapshot.clone());
    settled(&v, 1);
    let want = fresh(&live, snapshot, asked);
    assert_ne!(held.channels[1], want.channels[1], "DIO3 high from 4.2 s");
    assert_same(&v.answer().unwrap(), &want, "asked again");
}

/// The third: a gap is reported once the pairs reach its end, after the time it starts. Its
/// ends sit between DIO3's edges, which come at 0 and 2 ms of every 10.
#[test]
fn a_gap_reported_after_its_start_lands_in_a_window_before_the_data() {
    let gap = 3805 * MS..4205 * MS;
    let mut cap = Capture::new(1000, 10_000, noisy);
    cap.dio = true;
    cap.dio_gaps = vec![gap.clone()];
    let mut live = Live::new(cap);
    let ctx = egui::Context::default();
    let snapshot = live.write(4000);
    let v = Viewer::live(&ctx, &live.path, snapshot).unwrap();
    // `around` from 1 to 4 s, where the data ends.
    let asked = Request {
        channels: vec![I, DIO3],
        ..request(Window::At(2 * SECOND..3 * SECOND))
    };
    v.request(asked.clone());
    settled(&v, 0);
    let held = v.answer().unwrap();
    let gaps = |a: &Answer| match &a.channels[1] {
        Drawn::Digital { gaps, .. } => gaps.clone(),
        other => panic!("DIO3 drawn as {other:?}"),
    };
    assert_eq!(gaps(&held), []);
    let snapshot = live.write(4300);
    v.update(snapshot.clone());
    settled(&v, 1);
    let a = v.answer().unwrap();
    assert_eq!(gaps(&a), [gap]);
    assert_same(&a, &fresh(&live, snapshot, asked), "asked again");
}

/// The fourth: the strip spans the extent, which grows with every snapshot.
#[test]
fn the_strip_and_extent_of_a_window_before_the_data_grow_with_each_snapshot() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let ctx = egui::Context::default();
    let snapshot = live.write(4000);
    let v = Viewer::live(&ctx, &live.path, snapshot).unwrap();
    let asked = request(Window::At(SECOND..2 * SECOND));
    v.request(asked.clone());
    settled(&v, 0);
    let snapshot = live.write(4200);
    v.update(snapshot.clone());
    settled(&v, 1);
    let a = v.answer().unwrap();
    assert_eq!(a.extent, Some(0..4200 * MS));
    assert_eq!(
        a.strip.as_ref().map(|s| s.extent.clone()),
        Some(0..4200 * MS)
    );
    assert_same(&a, &fresh(&live, snapshot, asked), "asked again");
}

#[test]
fn a_query_release_cancels_lands_nothing() {
    let gate = Arc::new(Gate::default());
    let ctx = egui::Context::default();
    let v = gated(&ctx, fixture().write(), &gate, false);
    let _opens = Opens(Arc::clone(&gate));
    v.request(request(Window::At(0..SECOND)));
    until("the first answer", || !v.busy() && span(&v) == Some(SECOND));
    let held = v.answer().unwrap();
    gate.close();
    v.request(request(Window::At(SECOND..3 * SECOND)));
    until("it runs", || v.started());
    // `release` waits for the read under way, so the gate opens from here, once the query is
    // cancelled.
    std::thread::scope(|s| {
        let released = s.spawn(|| v.release());
        until("let go of", || v.released());
        gate.open();
        released.join().unwrap();
    });
    until("it stops", || !v.started());
    until("the query thread waits", || v.idle());
    assert_eq!(v.failure(), None);
    assert!(Arc::ptr_eq(&v.answer().unwrap(), &held));
}

fn following(span: i64) -> ViewState {
    ViewState {
        window: Window::Follow { span },
        ..ViewState::default()
    }
}

/// Steps, ten seconds at most, until the answer held covers the recording to `end` and nothing is
/// under way, then draws it.
fn landed_to(h: &mut Harness<'_, Host>, end: i64) -> Arc<Answer> {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        h.step();
        if !viewer(h).busy()
            && let Some(a) = viewer(h).answer()
            && a.extent == Some(0..end)
        {
            h.step();
            return a;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("no answer to {end}: {:?}", extent_end(viewer(h)));
}

#[test]
fn a_followed_span_longer_than_the_recording_keeps_its_width_and_extends_from_the_first_snapshot() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(1000);
    let mut h = harness(following(5 * SECOND));
    h.state_mut().strip = true;
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    let a = landed_to(&mut h, SECOND);
    assert_eq!(drawn(&h).window, -4 * SECOND..SECOND);
    assert_eq!(a.window.end - a.window.start, 5 * SECOND);
    // Nothing is drawn before the capture: the trace starts at tick 0.
    let plot = plot(&h);
    let x0 = plot.left() + plot.width() * 4.0 / 5.0;
    let trace = vertices_of(&h, plot, palette().trace.unwrap());
    let left = trace.iter().map(|v| v.x).fold(f32::INFINITY, f32::min);
    assert!(!trace.is_empty() && left >= x0 - 1.0, "{left} against {x0}");
    // Each snapshot extends the answer held, its width the span's.
    let mut extends = 0;
    for k in 1..=5u64 {
        let before = viewer(&h).extends();
        viewer(&h).update(live.write(1000 + 100 * k));
        let a = landed_to(&mut h, (1000 + 100 * k) as i64 * MS);
        assert_eq!(a.window.end - a.window.start, 5 * SECOND, "snapshot {k}");
        extends += viewer(&h).extends() - before;
    }
    assert!(extends >= 4, "{extends} of 5 extended");
    // The strip spans the recording, and the window's start handle sits at its start: dragged,
    // it moves the start alone.
    let (_, band) = crate::strip::shown(&h.ctx, h.state().strip_id.unwrap()).unwrap();
    let from = Pos2::new(band.left() + 2.0, band.center().y);
    drag(&mut h, from, vec2(band.width() / 3.0, 0.0), 4);
    h.step();
    let Window::At(w) = h.state().state.window.clone() else {
        panic!("a window of its own")
    };
    assert_eq!(w.end, 1500 * MS);
    assert!((w.start - 500 * MS).abs() < 20 * MS, "{w:?}");
}

#[test]
fn the_whole_recording_followed_starts_at_its_start_and_widens() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(1000);
    let mut h = harness(following(i64::MAX));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    landed_to(&mut h, SECOND);
    assert_eq!(drawn(&h).window, 0..SECOND);
    viewer(&h).update(live.write(2000));
    landed_to(&mut h, 2 * SECOND);
    assert_eq!(drawn(&h).window, 0..2 * SECOND);
    // Its width changes with each snapshot, so none is extended.
    assert_eq!(viewer(&h).extends(), 0);
}

#[test]
fn a_small_cache_budget_holds_while_following_and_answers_as_the_default_does() {
    let mut live = Live::new(Capture::new(100_000, 1_000_000, noisy));
    let snapshot = live.write(200_000);
    let ctx = egui::Context::default();
    let small = ViewerOptions {
        cache_bytes: 512 << 10,
        ..ViewerOptions::default()
    };
    let a = Viewer::live_with(&ctx, &live.path, snapshot.clone(), small.clone()).unwrap();
    let b = Viewer::live(&ctx, &live.path, snapshot).unwrap();
    for v in [&a, &b] {
        v.request(follow(SECOND));
    }
    for k in 0..=10u64 {
        let to = 200_000 + 10_000 * k;
        if k > 0 {
            let s = live.write(to);
            a.update(s.clone());
            b.update(s);
        }
        let end = live.cap.tick(to);
        for v in [&a, &b] {
            until("the snapshot's answer", || {
                !v.busy() && extent_end(v) == Some(end)
            });
        }
        let (x, y) = (a.answer().unwrap(), b.answer().unwrap());
        let mut x = Answer::clone(&x);
        x.revision = y.revision;
        assert_eq!(x, *y, "snapshot {k}");
        assert!(
            a.cached() <= small.cache_bytes,
            "snapshot {k}: {}",
            a.cached()
        );
    }
    // The default holds more, so the budget is what kept the small one under it.
    assert!(b.cached() > small.cache_bytes, "{}", b.cached());
    // Reopened finished, each keeps its budget.
    live.finish();
    for v in [&a, &b] {
        v.reopen().unwrap();
        v.request(follow(SECOND));
        until("the finished file's answer", || {
            !v.busy() && extent_end(v) == Some(live.cap.length())
        });
    }
    assert!(a.cached() <= small.cache_bytes, "reopened: {}", a.cached());
    assert!(b.cached() > small.cache_bytes, "reopened: {}", b.cached());
    // Given less room later it lets go of the rest at once, and has no more after it's reopened.
    b.resize_cache(small.cache_bytes);
    assert!(b.cached() <= small.cache_bytes, "resized: {}", b.cached());
    b.reopen().unwrap();
    b.request(follow(SECOND));
    until("the answer in less room", || {
        !b.busy() && extent_end(&b) == Some(live.cap.length())
    });
    assert!(b.cached() <= small.cache_bytes, "again: {}", b.cached());
}
