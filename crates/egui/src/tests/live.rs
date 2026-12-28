//! Following a recording as it is written, at frame rate: the host's now, nothing drawn past
//! the data, a held answer scrolling with now, and asking again as answers land.

use std::fs::File;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use egui::{Color32, Pos2, Rect};
use escapement_tickwave_format::snapshot::Snapshot;
use escapement_tickwave_format::writer::Writer;

use super::*;
use crate::Window;

/// A recording a writer is writing, pair by pair, to a file.
pub(super) struct Live {
    _dir: tempfile::TempDir,
    pub path: PathBuf,
    pub cap: Capture,
    writer: Writer,
    file: File,
    pairs: u64,
}

impl Live {
    pub fn new(cap: Capture) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("live.tickwave");
        let (writer, head) = cap.writer();
        let mut file = File::create(&path).unwrap();
        file.write_all(&head).unwrap();
        Self {
            _dir: dir,
            path,
            cap,
            writer,
            file,
            pairs: 0,
        }
    }

    /// Writes pairs up to `to`, flushed and in the file, and the snapshot that covers them.
    pub fn write(&mut self, to: u64) -> Snapshot {
        let end = self.cap.tick(to);
        self.cap.items(&mut self.writer, self.pairs..to);
        self.writer.flush(end).unwrap();
        self.file.write_all(&self.writer.take_output()).unwrap();
        self.file.flush().unwrap();
        self.pairs = to;
        self.writer.snapshot()
    }

    /// Writes pairs up to `to`, flushed only at each whole second before them, and the snapshot
    /// that covers them.
    pub fn write_unflushed(&mut self, to: u64) -> Snapshot {
        self.cap.items(&mut self.writer, self.pairs..to);
        self.file.write_all(&self.writer.take_output()).unwrap();
        self.file.flush().unwrap();
        self.pairs = to;
        self.writer.snapshot()
    }

    /// Writes an edge of digital channel `c` at `tick`, which may lie behind pairs already
    /// written, as a channel whose items come late has one.
    pub fn edge(&mut self, c: usize, tick: i64) {
        self.writer.edge(c, tick).unwrap();
    }

    /// Writes marker `number` at `tick`, wherever the pairs have reached, and the snapshot after
    /// it.
    pub fn mark(&mut self, tick: i64, number: u64) -> Snapshot {
        super::marker(
            &mut self.writer,
            &(tick, number, format!("marker {number}")),
        );
        self.file.write_all(&self.writer.take_output()).unwrap();
        self.file.flush().unwrap();
        self.writer.snapshot()
    }

    /// Writes pairs up to `to` as verge's energy recorder does: in messages of `per` pairs, each
    /// after `Writer::promise` with the message before's last pair, a flush at each whole second,
    /// and the snapshot after the last whole message. With each item promising nothing
    /// (`promise_with_items` off), a lane is known only to the message before's last pair, or
    /// the last flush, while V and I hold the current message's.
    pub fn messages(&mut self, to: u64, per: u64) -> Snapshot {
        assert!(
            !self.cap.promise_with_items,
            "verge writes with promise_with_items off"
        );
        while self.pairs < to {
            let end = (self.pairs + per).min(to);
            if self.pairs > 0 {
                let last = self.cap.tick(self.pairs - 1);
                self.writer
                    .promise(last.max(self.writer.promised()))
                    .unwrap();
                // `items` flushes at each whole second inside the pairs it writes, not at one
                // they start on.
                let at = self.cap.tick(self.pairs);
                if at % SECOND == 0 {
                    self.writer.flush(at).unwrap();
                }
            }
            self.cap.items(&mut self.writer, self.pairs..end);
            self.pairs = end;
        }
        self.file.write_all(&self.writer.take_output()).unwrap();
        self.file.flush().unwrap();
        self.writer.snapshot()
    }

    /// Writes the rest of the pairs and finishes the file.
    pub fn finish(&mut self) {
        self.write(self.cap.count);
        let (fresh, _) = self.cap.writer();
        let w = std::mem::replace(&mut self.writer, fresh);
        self.file.write_all(&self.cap.finish(w)).unwrap();
        self.file.flush().unwrap();
    }
}

fn follow(span: i64) -> ViewState {
    ViewState {
        window: Window::Follow { span },
        ..ViewState::default()
    }
}

/// The repaint the last frame asked for.
fn repaint(h: &Harness<'_, Host>) -> Duration {
    h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
}

/// The right end of the trace drawn: the greatest x of its lines' and dots' corners.
pub(super) fn trace_end(h: &Harness<'_, Host>) -> f32 {
    let plot = plot(h);
    let p = palette();
    vertices_of(h, plot, p.trace.unwrap())
        .iter()
        .map(|v| v.x)
        .fold(f32::NEG_INFINITY, f32::max)
}

#[test]
fn a_followed_live_window_ends_at_now_once_now_is_past_the_data() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(follow(SECOND));
    h.state_mut().strip = true;
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    // No now: the window follows the extent.
    let a = followed(&mut h, 4 * SECOND);
    assert_eq!(a.extent, Some(0..4 * SECOND));
    // Nothing moves it until a snapshot is taken, so it asks for no frame.
    for _ in 0..5 {
        h.step();
    }
    assert!(repaint(&h) > Duration::from_secs(60), "{:?}", repaint(&h));
    // Now past the data: the window ends there, drawn from the answer held, which covers it.
    let now = 4 * SECOND + 300 * MS;
    h.state_mut().now = Some(now);
    h.step();
    assert_eq!(drawn(&h).window, now - SECOND..now);
    // It moves with now, so it asks for every frame, with no answer landing.
    for _ in 0..5 {
        h.step();
    }
    assert_eq!(repaint(&h), Duration::ZERO);
    // The strip washes the same window, cut at the extent's end.
    let band = crate::strip::shown(&h.ctx, h.state().strip_id.unwrap())
        .unwrap()
        .1;
    let wash = rects_of(&h, band, palette().wash);
    assert_eq!(wash.len(), 1, "{wash:?}");
    let x = |t: i64| band.left() + (t as f64 / (4 * SECOND) as f64) as f32 * band.width();
    assert!((wash[0].left() - x(now - SECOND)).abs() < 0.5, "{wash:?}");
    assert!((wash[0].right() - band.right()).abs() < 0.5, "{wash:?}");
    // Now behind the data: the window ends at the data's end.
    h.state_mut().now = Some(3 * SECOND + 500 * MS);
    followed(&mut h, 4 * SECOND);
    assert_eq!(drawn(&h).window, 3 * SECOND..4 * SECOND);
    // A window of its own doesn't move with now, and asks nothing as now moves.
    h.state_mut().state.window = Window::At(SECOND..2 * SECOND);
    answered(&mut h, SECOND..2 * SECOND);
    let issued = viewer(&h).issued();
    for k in 1..=10 {
        h.state_mut().now = Some(4 * SECOND + k * 16 * MS);
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(viewer(&h).issued(), issued);
    assert_eq!(drawn(&h).window, SECOND..2 * SECOND);
}

#[test]
fn nothing_is_drawn_between_the_data_end_and_now() {
    let mut cap = Capture::new(1000, 10_000, noisy);
    cap.dio = true;
    cap.under = |i| i % 10 == 3;
    // Pairs lost just before the end, so a shade and pale samples sit near it.
    cap.lost = std::iter::once(3980..3983).collect();
    let mut live = Live::new(cap);
    let snapshot = live.write(4000);
    let mut h = harness(follow(SECOND));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    let now = 4 * SECOND + 500 * MS;
    h.state_mut().now = Some(now);
    followed(&mut h, now);
    let s = drawn(&h);
    let plot = s.layout.traced();
    let end = plot.left() + 0.5 * plot.width();
    let p = palette();
    let past =
        |points: Vec<Pos2>, slack: f32| points.into_iter().filter(|v| v.x > end + slack).count();
    // A dot at the last sample reaches 2.5 points and its feathering past the sample's tick,
    // which lies a period before the end: nothing reaches past the end.
    assert_eq!(
        past(vertices_of(&h, plot, p.trace.unwrap()), 1.0),
        0,
        "the trace past the data"
    );
    let pale = p.trace.unwrap().gamma_multiply(p.pale);
    assert!(
        !vertices_of(&h, plot, pale).is_empty(),
        "pale samples before the end"
    );
    assert_eq!(
        past(vertices_of(&h, plot, pale), 1.0),
        0,
        "pale samples past the data"
    );
    let shade = p.attention_fill.gamma_multiply(p.shade);
    let shades = rects_of(&h, plot, shade);
    assert_eq!(shades.len(), 1, "{shades:?}");
    assert!(
        shades.iter().all(|r: &Rect| r.right() <= end + 1.0),
        "{shades:?}"
    );
    for lane in &s.layout.lanes {
        assert!(!vertices_of(&h, *lane, p.trace.unwrap()).is_empty());
        assert_eq!(
            past(vertices_of(&h, *lane, p.trace.unwrap()), 1.0),
            0,
            "a lane past the data"
        );
        assert!(
            rects_of(&h, *lane, shade)
                .iter()
                .all(|r| r.right() <= end + 1.0)
        );
    }
}

#[test]
fn a_held_answer_scrolls_with_now_while_a_query_is_held_back() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let gate = Arc::new(Gate::default());
    let mut h = harness(follow(SECOND));
    h.state_mut().viewer = Some(gated_live(&h.ctx, &live.path, snapshot, &gate));
    let _opens = Opens(Arc::clone(&gate));
    h.state_mut().now = Some(4 * SECOND);
    let a = followed(&mut h, 4 * SECOND);
    // A snapshot: the viewer answers again, held back at its first read, and the graph asks
    // nothing.
    gate.close();
    let issued = viewer(&h).issued();
    viewer(&h).update(live.write(5000));
    for _ in 0..400 {
        if viewer(&h).snapshots() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    h.step();
    assert!(viewer(&h).busy());
    assert_eq!(viewer(&h).issued(), issued);
    let per = SECOND as f64 / f64::from(plot(&h).width());
    let mut before = trace_end(&h);
    for k in 1..=5 {
        let now = 4 * SECOND + k * 10 * MS;
        h.state_mut().now = Some(now);
        h.step();
        assert_eq!(drawn(&h).window, now - SECOND..now, "frame {k}");
        assert!(
            Arc::ptr_eq(&viewer(&h).answer().unwrap(), &a),
            "frame {k}: the answer held"
        );
        // The data's end moves left by the 10 ms now moved.
        let end = trace_end(&h);
        let moved = f64::from(before - end) * per;
        assert!(
            (moved - (10 * MS) as f64).abs() < per,
            "frame {k}: {moved} ticks"
        );
        before = end;
    }
    // Nothing asked while it was held.
    assert_eq!(viewer(&h).issued(), issued);
    gate.open();
    followed(&mut h, 5 * SECOND);
}

#[test]
fn a_moving_now_asks_only_once_the_window_leaves_what_the_held_answer_covers() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(follow(SECOND));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    h.state_mut().now = Some(4 * SECOND);
    let a = followed(&mut h, 4 * SECOND);
    // The answer covers 2 s to 5 s at least: now moving 30 frames inside it, with no snapshot,
    // asks nothing, and the window still ends at now.
    let issued = viewer(&h).issued();
    for k in 1..=30 {
        let now = 4 * SECOND + k * 16 * MS;
        h.state_mut().now = Some(now);
        h.step();
        std::thread::sleep(Duration::from_millis(1));
        assert_eq!(drawn(&h).window, now - SECOND..now, "frame {k}");
    }
    assert_eq!(viewer(&h).issued(), issued);
    assert!(Arc::ptr_eq(&viewer(&h).answer().unwrap(), &a));
    // A snapshot: the viewer answers again from it, and the graph asks nothing.
    viewer(&h).update(live.write(4500));
    stepped(&mut h, "the snapshot's answer", |h| {
        !Arc::ptr_eq(&viewer(h).answer().unwrap(), &a)
    });
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(viewer(&h).answer().unwrap().extent, Some(0..4500 * MS));
    assert_eq!(viewer(&h).issued(), issued);
    // Now carried past what the latest answer covers, with no snapshot: asked once, at that now.
    let around = viewer(&h).answer().unwrap().around.clone();
    let now = around.end + 200 * MS;
    h.state_mut().now = Some(now);
    let landed = followed(&mut h, now);
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(viewer(&h).issued(), issued + 1);
    assert!(landed.around.contains(&now));
}

#[test]
fn the_viewer_answers_each_snapshot_again_itself_and_never_on_a_timer() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let gate = Arc::new(Gate::default());
    let mut h = harness(follow(SECOND));
    h.state_mut().viewer = Some(gated_live(&h.ctx, &live.path, snapshot, &gate));
    let _opens = Opens(Arc::clone(&gate));
    followed(&mut h, 4 * SECOND);
    let issued = viewer(&h).issued();
    let runs = viewer(&h).runs();
    // Half a second of frames with no new snapshot and no now: nothing asked or run.
    for _ in 0..30 {
        h.step();
    }
    assert_eq!((viewer(&h).issued(), viewer(&h).runs()), (issued, runs));
    // A snapshot taken: the viewer answers again at once, with no frame between, held back at
    // its first read.
    gate.close();
    viewer(&h).update(live.write(5000));
    let snapshots = |h: &Harness<'_, Host>| viewer(h).snapshots();
    for _ in 0..400 {
        if snapshots(&h) == 1 && viewer(&h).started() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(snapshots(&h), 1);
    assert!(viewer(&h).started());
    h.step();
    assert_eq!(viewer(&h).issued(), issued);
    // Another snapshot, and now moving every frame inside what the held answer covers, while
    // that one is in flight: nothing asked.
    viewer(&h).update(live.write(6000));
    for k in 1..=10 {
        h.state_mut().now = Some(4 * SECOND + k * 16 * MS);
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(viewer(&h).issued(), issued);
    // It lands, the newer snapshot is taken, and the viewer answers that again too.
    h.state_mut().now = None;
    gate.open();
    let a = followed(&mut h, 6 * SECOND);
    assert_eq!(a.extent, Some(0..6 * SECOND));
    assert_eq!(viewer(&h).issued(), issued);
    assert_eq!(viewer(&h).runs(), runs + 2);
}

#[test]
fn a_snapshot_extends_the_answer_held_and_a_newer_request_wins_over_it() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let gate = Arc::new(Gate::default());
    let mut h = harness(follow(SECOND));
    h.state_mut().viewer = Some(gated_live(&h.ctx, &live.path, snapshot, &gate));
    let _opens = Opens(Arc::clone(&gate));
    let mut before = followed(&mut h, 4 * SECOND);
    // 10 ms of pairs at a time. Each answer whose `around` starts where the one before it did
    // is that one extended; `around` moves on a window's columns at a time, at most once here.
    let mut kept = 0;
    for k in 1..=5u64 {
        let extends = viewer(&h).extends();
        viewer(&h).update(live.write(4000 + 10 * k));
        let a = followed(&mut h, (4000 + 10 * k) as i64 * MS);
        assert_eq!(a.extent, Some(0..(4000 + 10 * k) as i64 * MS));
        let same = a.around.start == before.around.start;
        assert_eq!(
            viewer(&h).extends(),
            extends + u64::from(same),
            "snapshot {k}"
        );
        kept += u32::from(same);
        before = a;
    }
    assert!(kept >= 4, "{kept}");
    // Another, held back at its first read. A change of the lanes drawn asks at once, while it
    // waits: that request's answer is the one held, whether the extend was cancelled or ran on
    // to the end.
    gate.close();
    viewer(&h).update(live.write(4060));
    for _ in 0..400 {
        if viewer(&h).started() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(viewer(&h).started());
    let issued = viewer(&h).issued();
    h.state_mut().lanes = vec![DIO3];
    h.step();
    assert_eq!(viewer(&h).issued(), issued + 1);
    gate.open();
    for _ in 0..400 {
        h.step();
        if viewer(&h)
            .held()
            .is_some_and(|h| h.request.channels == [I, DIO3])
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    let held = viewer(&h).held().unwrap();
    assert_eq!(
        (held.request.channels.clone(), held.generation),
        (vec![I, DIO3], issued + 1)
    );
    // Every answer held answered the newest request when it landed.
    let landed = viewer(&h).landed();
    assert!(landed.iter().all(|(g, newest)| g == newest), "{landed:?}");
}

#[test]
fn the_strip_labels_its_time_axis_at_the_times_they_name() {
    let (mut h, _gate) = {
        let gate = Arc::new(Gate::default());
        let mut h = harness(ViewState::default());
        h.state_mut().strip = true;
        h.state_mut().viewer = Some(gated(&h.ctx, fixture().write(), &gate, true));
        (h, gate)
    };
    let extent = wait(&mut h).extent.clone().unwrap();
    let (rect, band) = crate::strip::shown(&h.ctx, h.state().strip_id.unwrap()).unwrap();
    let below = Rect::from_min_max(Pos2::new(rect.left(), band.bottom()), rect.max);
    let labels: Vec<(String, Rect)> = texts(&h)
        .into_iter()
        .filter(|(_, r)| below.contains_rect(*r))
        .collect();
    assert!(labels.len() >= 3, "{labels:?}");
    for (text, r) in &labels {
        // "<seconds> s", its space a no-break one.
        let seconds: f64 = text
            .strip_suffix("\u{a0}s")
            .unwrap_or_else(|| panic!("{text:?}"))
            .parse()
            .unwrap();
        let t = (seconds * SECOND as f64).round() as i64;
        let x = rect.left()
            + ((t - extent.start) as f64 / (extent.end - extent.start) as f64) as f32
                * rect.width();
        assert!(
            (r.center().x - x).abs() < 1.0,
            "{text} at {}, its tick at {x}",
            r.center().x
        );
    }
}

#[test]
fn a_zoom_step_while_following_keeps_following_and_eases_the_span_at_the_end() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(follow(SECOND));
    h.state_mut().motion = true;
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    followed(&mut h, 4 * SECOND);
    let p = plot(&h).center();
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.event(egui::Event::Zoom(2.0));
    h.step();
    // The host follows still, at half the span.
    assert_eq!(h.state().state.window, Window::Follow { span: 500 * MS });
    // The window drawn ends at the host's now each frame, past the data's end and moving, its span
    // easing from 1 s to 0.5 s; the host stating its window again each frame, as one that keeps it
    // does, cancels nothing.
    let mut spans = Vec::new();
    for k in 1..=12 {
        let now = 4 * SECOND + k * 16 * MS;
        h.state_mut().now = Some(now);
        h.state_mut().state.window = Window::Follow { span: 500 * MS };
        h.step();
        let w = drawn(&h).window;
        assert_eq!(w.end, now);
        spans.push(w.end - w.start);
    }
    assert!(spans[0] > 600 * MS, "{spans:?}");
    assert!(spans.windows(2).all(|p| p[1] <= p[0]), "{spans:?}");
    assert_eq!(*spans.last().unwrap(), 500 * MS, "{spans:?}");
}

/// Following a live recording 3 s long over a span of 10 s, as a host set it, the wheel zooming
/// out keeps the span: a zoom out never narrows, and grows no wider than the larger of the span
/// and the data so far.
#[test]
fn a_notch_out_of_a_follow_wider_than_the_data_so_far_keeps_its_span() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(3000);
    let mut h = harness(follow(10 * SECOND));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    stepped(&mut h, "an answer", |h| viewer(h).answer().is_some());
    notch_out(&mut h);
    assert_eq!(h.state().state.window, Window::Follow { span: 10 * SECOND });
}

/// Following a recording as it is written, the wheel zooms and follows on at the new span; Shift
/// and the wheel, or a drag, move back along time and stop following.
#[test]
fn the_wheel_while_following_keeps_following_and_a_pan_stops() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(follow(SECOND));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    followed(&mut h, 4 * SECOND);
    let p = plot(&h).center();
    wheel(&mut h, p, egui::vec2(0.0, 40.0), egui::Modifiers::NONE);
    let Window::Follow { span } = h.state().state.window else {
        panic!("following still: {:?}", h.state().state.window);
    };
    let by = SECOND as f64 / span as f64;
    assert!((by - 0.2f64.exp()).abs() < 1e-3, "in by {by}");
    wheel(&mut h, p, egui::vec2(0.0, 40.0), egui::Modifiers::SHIFT);
    assert!(matches!(h.state().state.window, Window::At(_)));
    h.state_mut().state.window = Window::Follow { span: SECOND };
    h.step();
    drag(&mut h, p, egui::vec2(100.0, 0.0), 4);
    assert!(matches!(h.state().state.window, Window::At(_)));
}

/// Where the host has a zoom stop following, the wheel zooms about the pointer, as it does over a
/// finished recording, and the window stays there as more is written.
#[test]
fn with_follow_zoomed_off_the_wheel_while_following_zooms_about_the_pointer_and_stops() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(follow(i64::MAX));
    h.state_mut().follow_zoomed = false;
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    stepped(&mut h, "an answer", |h| viewer(h).answer().is_some());
    let all = plot(&h);
    let p = all.center() - egui::vec2(all.width() / 4.0, 0.0);
    wheel(&mut h, p, egui::vec2(0.0, 40.0), egui::Modifiers::NONE);
    let Window::At(w) = h.state().state.window.clone() else {
        panic!("following still: {:?}", h.state().state.window);
    };
    let by = (4 * SECOND) as f64 / (w.end - w.start) as f64;
    assert!((by - 0.2f64.exp()).abs() < 1e-3, "in by {by}");
    // A quarter of the way along both windows lies the tick at a quarter of the recording.
    let quarter = w.start + (w.end - w.start) / 4;
    assert!((quarter - SECOND).abs() < 10 * MS, "{w:?}");
    let later = live.write(6000);
    viewer(&h).update(later);
    stepped(&mut h, "the recording longer", |h| {
        viewer(h).recording(|r| r.length()) == 6 * SECOND
    });
    assert_eq!(h.state().state.window, Window::At(w));
}

/// While the recording is being written, the recording so far runs to the host's now where that
/// is past the data: a followed window ends there, so a drag toward later moves nothing and keeps
/// following, → steps no earlier, and a drag toward earlier moves it.
#[test]
fn a_pan_from_a_followed_window_holds_it_inside_the_recording_so_far() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(follow(SECOND));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    followed(&mut h, 4 * SECOND);
    let now = 4 * SECOND + 50 * MS;
    h.state_mut().now = Some(now);
    h.run_steps(2);
    assert_eq!(drawn(&h).window, now - SECOND..now);
    let p = plot(&h).center();
    drag(&mut h, p, egui::vec2(-100.0, 0.0), 4);
    assert_eq!(h.state().state.window, Window::Follow { span: SECOND });
    {
        use egui_kittest::kittest::Queryable as _;
        h.get_by_label_contains("Plot.").focus();
    }
    h.run_steps(2);
    h.key_press(egui::Key::ArrowRight);
    h.step();
    assert_eq!(h.state().state.window, Window::At(now - SECOND..now));
    h.state_mut().state.window = Window::Follow { span: SECOND };
    h.run_steps(2);
    drag(&mut h, p, egui::vec2(100.0, 0.0), 4);
    let Window::At(w) = h.state().state.window.clone() else {
        panic!("moved: {:?}", h.state().state.window);
    };
    assert!(w.end < now && w.end - w.start == SECOND, "{w:?}");
}

#[test]
fn a_stretch_set_while_following_stops_at_the_window_drawn() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(follow(SECOND));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    h.state_mut().cursors = Some(crate::Cursors::default());
    followed(&mut h, 4 * SECOND);
    let drawn_then = drawn(&h).window;
    assert_eq!(drawn_then, 3 * SECOND..4 * SECOND);
    let p = plot(&h).center();
    super::stretch::shift_drag(&mut h, p, egui::vec2(-200.0, 0.0));
    assert_eq!(h.state().state.window, Window::At(drawn_then.clone()));
    let marked = stretch(&h).expect("a stretch");
    assert!(
        marked.start >= drawn_then.start && marked.end <= drawn_then.end,
        "{marked:?}"
    );
    // More of the recording, and the window stays where the span was marked.
    let snapshot = live.write(6000);
    viewer(&h).update(snapshot);
    answered(&mut h, drawn_then.clone());
    assert_eq!(drawn(&h).window, drawn_then);
    assert_eq!(stretch(&h), Some(marked));
}

/// The Live toggle's AccessKit state, its rect and the fill it was painted with.
fn toggle(h: &Harness<'_, Host>) -> (bool, Rect, Color32) {
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    let node = h.get_by_label("Live");
    let on = node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
    let rect = node.rect();
    let fill = shapes(h)
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect == rect => Some(r.fill),
            _ => None,
        })
        .expect("the toggle painted");
    (on, rect, fill)
}

fn press_live(h: &mut Harness<'_, Host>) {
    use egui_kittest::kittest::Queryable as _;
    h.get_by_label("Live").click();
    h.step();
    h.step();
}

#[test]
fn the_live_toggle_says_whether_the_view_follows_and_a_press_stops_or_follows_again() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(follow(SECOND));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    followed(&mut h, 4 * SECOND);
    let p = palette();
    let (on, place, fill) = toggle(&h);
    assert!(on);
    assert_eq!(fill, p.ink, "filled in ink while following");
    // At the time axis's right end.
    let axis = drawn(&h).layout.axis;
    assert!(
        axis.contains_rect(place) && (axis.right() - place.right()) < 2.0,
        "{place:?} in {axis:?}"
    );
    // The axis's labels keep clear of it: windows with a tick a few points from their end.
    for end in [3_520 * MS, 1_010 * MS, 2_030 * MS] {
        h.state_mut().state.window = Window::At(0..end);
        h.step();
        h.step();
        let over: Vec<String> = (texts(&h).into_iter())
            .filter(|(t, r)| t != "Live" && r.intersects(place))
            .map(|(t, _)| t)
            .collect();
        assert!(over.is_empty(), "0..{end}: {over:?} over the toggle");
    }
    h.state_mut().state.window = Window::Follow { span: SECOND };
    followed(&mut h, 4 * SECOND);
    // A press stops at the window drawn, outlined, in the same place and width.
    let drawn_then = drawn(&h).window;
    h.state_mut().changed = false;
    press_live(&mut h);
    assert_eq!(h.state().state.window, Window::At(drawn_then.clone()));
    assert!(h.state().changed, "changed() when it toggles");
    let (on, rect, fill) = toggle(&h);
    assert!(!on);
    assert_eq!(fill, p.surface, "outlined while not");
    assert_eq!(rect, place);
    // Again: follows at the window's span.
    press_live(&mut h);
    assert_eq!(h.state().state.window, Window::Follow { span: SECOND });
    assert!(toggle(&h).0);
    // Space and Enter with the focus on it.
    {
        use egui_kittest::kittest::Queryable as _;
        h.get_by_label("Live").focus();
    }
    h.step();
    h.key_press(egui::Key::Space);
    h.step();
    assert!(
        matches!(h.state().state.window, Window::At(_)),
        "{:?}",
        h.state().state.window
    );
    h.key_press(egui::Key::Enter);
    h.step();
    assert_eq!(h.state().state.window, Window::Follow { span: SECOND });
}

#[test]
fn a_followed_window_the_host_sets_fills_the_toggle_and_a_later_press_keeps_its_span() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(follow(SECOND));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    followed(&mut h, 4 * SECOND);
    press_live(&mut h);
    assert!(!toggle(&h).0);
    // The host's preset, as verge's 1 s, 10 s and 60 s buttons set it: filled on the next frame.
    h.state_mut().state.window = Window::Follow { span: 2 * SECOND };
    h.step();
    let (on, _, fill) = toggle(&h);
    assert!(on);
    assert_eq!(fill, palette().ink);
    for _ in 0..400 {
        h.step();
        if viewer(&h)
            .answer()
            .is_some_and(|a| a.window.end - a.window.start == 2 * SECOND)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    h.step();
    assert_eq!(drawn(&h).window, 2 * SECOND..4 * SECOND);
    // Stopped and followed again: the preset's span.
    press_live(&mut h);
    assert_eq!(h.state().state.window, Window::At(2 * SECOND..4 * SECOND));
    press_live(&mut h);
    assert_eq!(h.state().state.window, Window::Follow { span: 2 * SECOND });
}

#[test]
fn a_finished_recording_has_no_live_toggle() {
    use egui_kittest::kittest::Queryable as _;
    let (mut h, _gate) = showing(fixture().write(), ViewState::default(), true);
    wait(&mut h);
    h.step();
    assert!(h.query_by_label("Live").is_none());
    assert!(!texts(&h).iter().any(|(t, _)| t == "Live"));
}

/// A drag along the time axis, as a Shift-drag on the plot, stops a followed window where it is
/// drawn.
#[test]
fn an_axis_drag_or_a_shift_drag_while_following_stops_at_the_window_drawn() {
    for shift in [false, true] {
        let mut live = Live::new(Capture::new(1000, 10_000, noisy));
        let snapshot = live.write(4000);
        let mut h = harness(follow(SECOND));
        h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
        h.state_mut().cursors = Some(crate::Cursors::default());
        followed(&mut h, 4 * SECOND);
        let drawn_then = drawn(&h).window;
        let layout = drawn(&h).layout;
        let by = egui::vec2(-200.0, 0.0);
        match shift {
            false => drag(&mut h, layout.axis.center(), by, 4),
            true => super::stretch::shift_drag(&mut h, layout.traced().center(), by),
        }
        assert_eq!(h.state().state.window, Window::At(drawn_then.clone()));
        let marked = stretch(&h).expect("a stretch");
        assert!(
            marked.start >= drawn_then.start && marked.end <= drawn_then.end,
            "{marked:?}"
        );
    }
}

/// A click on the Live toggle, at the time axis's right end, stays the toggle's: following stops,
/// and the axis neither sets a cursor nor says how to.
#[test]
fn a_click_on_live_stops_following_and_neither_sets_a_cursor_nor_says_how() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(follow(SECOND));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    h.state_mut().cursors = Some(crate::Cursors::default());
    followed(&mut h, 4 * SECOND);
    let drawn_then = drawn(&h).window;
    press_live(&mut h);
    assert_eq!(h.state().state.window, Window::At(drawn_then));
    let ticks = |h: &Harness<'_, Host>| h.state().cursors.as_ref().unwrap().ticks();
    assert_eq!(ticks(&h), [None, None]);
    assert!(!super::stretch::says_how_to_set(&h));
}

/// A drag that starts on the Live toggle is no click on it, and the graph takes nothing from it:
/// no cursor, no pan, and the window still follows.
#[test]
fn a_drag_from_live_sets_nothing_and_keeps_following() {
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(follow(SECOND));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    h.state_mut().cursors = Some(crate::Cursors::default());
    followed(&mut h, 4 * SECOND);
    let place = toggle(&h).1;
    drag(&mut h, place.center(), egui::vec2(-200.0, 0.0), 4);
    assert_eq!(stretch(&h), None);
    assert_eq!(h.state().state.window, Window::Follow { span: SECOND });
    assert!(!super::stretch::says_how_to_set(&h));
    let plot_focused = |h: &Harness<'_, Host>| {
        use egui_kittest::kittest::Queryable as _;
        h.get_by_label_contains("Plot.").is_focused()
    };
    assert!(
        !plot_focused(&h),
        "a drag from Live gives the plot no focus"
    );
    let middle = plot(&h).center();
    drag(&mut h, middle, egui::vec2(-200.0, 0.0), 4);
    assert!(plot_focused(&h), "a drag on the plot does");
}

/// Coming onto the time axis over Live says nothing, and nor does moving from Live along the axis,
/// which the pointer has been on all along; coming onto the axis elsewhere says how to set both
/// cursors.
#[test]
fn coming_onto_the_axis_over_live_says_nothing() {
    use super::stretch::{says_how_to_set, to};
    let mut live = Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(follow(SECOND));
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    h.state_mut().cursors = Some(crate::Cursors::default());
    followed(&mut h, 4 * SECOND);
    let (place, axis, middle) = (toggle(&h).1, drawn(&h).layout.axis, plot(&h).center());
    to(&mut h, middle);
    to(&mut h, place.center());
    assert!(!says_how_to_set(&h), "onto Live");
    to(&mut h, egui::pos2(axis.center().x, place.center().y));
    assert!(!says_how_to_set(&h), "from Live along the axis");
    to(&mut h, middle);
    to(&mut h, axis.center());
    assert!(says_how_to_set(&h), "onto the axis off Live");
}
