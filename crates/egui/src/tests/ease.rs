//! A zoom step eased: the host's window set at once, the window drawn easing there, steps and
//! pans during an ease, and what draws while the step's answer is pending.

use std::sync::Arc;
use std::time::Duration;

use egui::vec2;

use super::*;
use crate::Window;

fn at(window: Range<i64>) -> ViewState {
    ViewState {
        window: Window::At(window),
        ..ViewState::default()
    }
}

/// A finished capture shown over `window`, the ease on, its answer landed.
fn eased(window: Range<i64>) -> (Harness<'static, Host>, Arc<Gate>) {
    let (mut h, gate) = showing(fixture().write(), at(window.clone()), true);
    h.state_mut().motion = true;
    answered(&mut h, window);
    (h, gate)
}

/// A zoom step by `factor` about the plot's middle, in one frame.
fn zoom(h: &mut Harness<'_, Host>, factor: f32) {
    let p = plot(h).center();
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.event(egui::Event::Zoom(factor));
    h.step();
}

fn target(h: &Harness<'_, Host>) -> Range<i64> {
    let Window::At(w) = h.state().state.window.clone() else {
        panic!("a window of its own");
    };
    w
}

fn width(w: &Range<i64>) -> i64 {
    w.end - w.start
}

/// Whether the last frame asked for the next at once.
fn asks_again(h: &Harness<'_, Host>) -> bool {
    h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay == Duration::ZERO
}

#[test]
fn a_zoom_step_sets_the_hosts_window_at_once_and_eases_the_window_drawn_there() {
    let before = 8 * SECOND..12 * SECOND;
    let (mut h, _gate) = eased(before.clone());
    h.state_mut().changed = false;
    zoom(&mut h, 2.0);
    // The host's window is where the view goes, its middle where it was, and the query asks for
    // it in the same frame.
    let to = target(&h);
    assert_eq!(to, 9 * SECOND..11 * SECOND);
    assert!(h.state().changed);
    assert_eq!(viewer(&h).sent().unwrap().window, Window::At(to.clone()));
    // The frame of the step draws where the view was, and asks for another frame.
    assert_eq!(drawn(&h).window, before);
    assert!(asks_again(&h));
    // Each frame narrower, about the same middle, quick at first, and asking for the next; there
    // by 150 ms.
    let mut widths = vec![width(&before)];
    let mut frames = 0;
    while drawn(&h).window != to {
        assert!(asks_again(&h), "frame {frames} asked for no next");
        h.state_mut().changed = false;
        h.step();
        frames += 1;
        let w = drawn(&h).window;
        assert!((w.start + w.end - 20 * SECOND).abs() <= 1, "{w:?}");
        assert!(
            !h.state().changed,
            "frame {frames}: the host's window moved"
        );
        widths.push(width(&w));
        assert!(frames <= 10, "still easing after {frames} frames: {w:?}");
    }
    assert!(frames >= 8, "{frames} frames: {widths:?}");
    assert!(widths.windows(2).all(|p| p[1] < p[0]), "{widths:?}");
    assert!(
        widths[0] - widths[1] > widths[frames - 1] - widths[frames],
        "{widths:?}"
    );
    // Landed, with the step's answer in, which under load can come after the ease's last frame:
    // no more frames asked for.
    answered(&mut h, to);
    h.step();
    assert!(!asks_again(&h));
}

#[test]
fn a_step_during_an_ease_goes_on_from_where_the_last_was_going_and_starts_from_the_window_drawn() {
    let (mut h, _gate) = eased(8 * SECOND..12 * SECOND);
    zoom(&mut h, 2.0);
    h.step();
    h.step();
    let mid = drawn(&h).window;
    assert!(
        width(&mid) < 4 * SECOND && width(&mid) > 2 * SECOND,
        "{mid:?}"
    );
    zoom(&mut h, 2.0);
    // Two steps from where the first started: half of the first's target.
    assert_eq!(target(&h), 9_500 * MS..10_500 * MS);
    // The new ease starts where the window drawn was, not where the first was going.
    let w = drawn(&h).window;
    assert!(
        width(&w) <= width(&mid) && width(&w) > 2 * SECOND,
        "{w:?} after {mid:?}"
    );
    for _ in 0..12 {
        h.step();
    }
    assert_eq!(drawn(&h).window, 9_500 * MS..10_500 * MS);
}

#[test]
fn a_window_the_host_sets_during_an_ease_is_drawn_at_once() {
    let (mut h, _gate) = eased(8 * SECOND..12 * SECOND);
    zoom(&mut h, 2.0);
    h.step();
    h.state_mut().state.window = Window::At(2 * SECOND..3 * SECOND);
    h.step();
    assert_eq!(drawn(&h).window, 2 * SECOND..3 * SECOND);
}

/// Once: a window the host sets after that is drawn at once again.
#[test]
fn a_window_the_host_goes_to_is_the_hosts_at_once_and_eased_to() {
    let from = 8 * SECOND..12 * SECOND;
    let to = 2 * SECOND..3 * SECOND;
    let (mut h, _gate) = eased(from.clone());
    h.state_mut().state.go(to.clone());
    assert_eq!(target(&h), to);
    h.step();
    h.step();
    let on_the_way = drawn(&h).window;
    assert!(on_the_way != from && on_the_way != to, "{on_the_way:?}");
    h.run_steps(20);
    assert_eq!(drawn(&h).window, to);
    h.state_mut().state.window = Window::At(from.clone());
    h.step();
    assert_eq!(drawn(&h).window, from);
    h.state_mut().motion = false;
    h.state_mut().state.go(to.clone());
    h.step();
    assert_eq!(drawn(&h).window, to);
}

#[test]
fn a_pan_during_an_ease_moves_on_from_where_it_was_going_and_jumps() {
    let (mut h, _gate) = eased(8 * SECOND..12 * SECOND);
    zoom(&mut h, 2.0);
    let to = target(&h);
    // Panned by 100 points of the target's 2 s across the plot.
    let by = (100.0 / plot(&h).width() * width(&to) as f32) as i64;
    let p = plot(&h).center();
    drag(&mut h, p, vec2(-100.0, 0.0), 1);
    let w = target(&h);
    assert!(
        (w.start - (to.start + by)).abs() <= 2 * MS,
        "{w:?} from {to:?}"
    );
    assert_eq!(width(&w), width(&to));
    assert_eq!(drawn(&h).window, w);
}

#[test]
fn with_motion_off_a_zoom_step_jumps() {
    let (mut h, _gate) = eased(8 * SECOND..12 * SECOND);
    h.state_mut().motion = false;
    zoom(&mut h, 2.0);
    assert_eq!(drawn(&h).window, 9 * SECOND..11 * SECOND);
}

#[test]
fn while_an_ease_runs_with_its_answer_pending_no_column_drawn_goes_blank() {
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.dio = true;
    let window = 8 * SECOND..10 * SECOND;
    let (mut h, gate) = showing(cap.write(), at(window.clone()), false);
    h.state_mut().motion = true;
    let a = answered(&mut h, window);
    let extent = a.extent.clone().unwrap();
    let _opens = Opens(Arc::clone(&gate));
    gate.close();
    let mut frames = 0;
    for factor in [0.5, 2.0, 0.5] {
        zoom(&mut h, factor);
        loop {
            assert!(
                Arc::ptr_eq(&viewer(&h).answer().unwrap(), &a),
                "the answer held"
            );
            let blank = super::graph::blank(&h, &extent);
            assert!(
                blank.is_empty(),
                "zoom {factor}, frame {frames}: blank at {blank:?}"
            );
            if drawn(&h).window == target(&h) {
                break;
            }
            h.step();
            std::thread::sleep(Duration::from_millis(1));
            frames += 1;
            assert!(frames < 60);
        }
    }
}

/// A decoded graph eased: its tracks draw from the decode's chains for the window drawn each
/// frame, as the web view's must from its answers.
#[cfg(feature = "decode")]
mod decoded {
    use std::ops::Range;
    use std::time::{Duration, Instant};

    use egui::{Rect, Shape};
    use egui_kittest::Harness;

    use crate::decode::{Decode, DecodeState, Phase};
    use crate::graph::Shown;
    use crate::tests::decode::{SWD, decoding, fixture};
    use crate::tests::finished;
    use crate::tests::palette;
    use crate::{Graph, ViewState, Viewer, Window};

    struct View {
        viewer: Viewer,
        state: ViewState,
        decode: Decode,
        decoded: DecodeState,
        lanes: Vec<usize>,
        /// What the graph drew last frame.
        shown: Option<Shown>,
        /// Where the graph's response lies, which a zoom's pointer must be over.
        rect: Rect,
    }

    /// identify-swd decoded as SWD and ADIv5 over `window`, eased, the window's chain drawn.
    fn showing(window: Range<i64>) -> Harness<'static, View> {
        let ctx = egui::Context::default();
        let viewer = Viewer::open(&ctx, &fixture()).unwrap();
        let lanes =
            viewer.recording(|r| vec![r.channel("SWCLK").unwrap(), r.channel("SWDIO").unwrap()]);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
                |ui, v: &mut View| {
                    let palette = palette();
                    let r = ui.add(
                        Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                            .lanes(&v.lanes)
                            .motion(true)
                            .decoded(&v.decode, &mut v.decoded),
                    );
                    v.shown = Graph::shown(&r);
                    v.rect = r.rect;
                },
                View {
                    viewer,
                    state: ViewState {
                        window: Window::At(window),
                        ..ViewState::default()
                    },
                    decode: decoding(&ctx, SWD),
                    decoded: crate::tests::decode::opened(SWD),
                    lanes,
                    shown: None,
                    rect: Rect::NOTHING,
                },
            );
        let t = Instant::now();
        loop {
            h.step();
            let drawn = {
                let g = h.state().decode.lock();
                matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.is_some())
            };
            if drawn && finished(&h.state().decode) {
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(20), "drawn");
            std::thread::sleep(Duration::from_millis(2));
        }
        h.run_steps(3);
        h
    }

    /// The item boxes the last frame drew: rects stroked, the height of a lane's box, in the plot.
    fn boxes(h: &Harness<'_, View>) -> Vec<Rect> {
        let plot = h.state().shown.as_ref().expect("drawn").plot.clone();
        (crate::tests::flat(&h.output().shapes).iter())
            .filter_map(|c| match &c.shape {
                Shape::Rect(r)
                    if r.stroke.width > 0.0 && r.rect.height() > 8.0 && r.rect.height() < 24.0 =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .filter(|r| r.right() > plot.start && r.left() < plot.end)
            .collect()
    }

    /// The x of tick `t` in a frame that drew `shown`.
    fn x_of(shown: &Shown, t: i64) -> f32 {
        let (w, p) = (&shown.window, &shown.plot);
        p.start + ((t - w.start) as f64 / (w.end - w.start) as f64) as f32 * (p.end - p.start)
    }

    /// Each frame from a step to where it lands: how many boxes the frame before the step drew
    /// that it shows 3 points or more of in `outside` (tick ranges outside where the view goes),
    /// and how many of those it draws a box over.
    fn kept(
        h: &mut Harness<'_, View>,
        step: impl FnOnce(&mut Harness<'_, View>),
        outside: impl Fn(&Range<i64>) -> Vec<Range<i64>>,
    ) -> Vec<(usize, usize, usize)> {
        let before = h.state().shown.clone().expect("drawn");
        let tick = |s: &Shown, x: f32| {
            let (w, p) = (&s.window, &s.plot);
            w.start + (((x - p.start) / (p.end - p.start)) as f64 * (w.end - w.start) as f64) as i64
        };
        // The ticks each box before the step spans.
        let had: Vec<(i64, i64)> = boxes(h)
            .iter()
            .map(|r| (tick(&before, r.left()), tick(&before, r.right())))
            .collect();
        step(h);
        let Window::At(to) = h.state().state.window.clone() else {
            panic!("a window of its own");
        };
        let ranges = outside(&to);
        let mut out = vec![];
        for frame in 0..40 {
            let s = h.state().shown.clone().expect("drawn");
            let now: Vec<Rect> = boxes(h);
            let mut want = 0;
            let mut drawn = 0;
            for &(a, b) in &had {
                // The part of the box in a range outside where the view goes, and in the plot.
                let Some((xa, xb)) = ranges.iter().find_map(|r| {
                    let xa = x_of(&s, a.max(r.start)).max(s.plot.start);
                    let xb = x_of(&s, b.min(r.end)).min(s.plot.end);
                    (xb - xa >= 3.0).then_some((xa, xb))
                }) else {
                    continue;
                };
                want += 1;
                if now
                    .iter()
                    .any(|n| n.right() > xa + 1.0 && n.left() < xb - 1.0)
                {
                    drawn += 1;
                }
            }
            if want > 0 {
                out.push((frame, want, drawn));
            }
            if s.window == to {
                break;
            }
            h.step();
            std::thread::sleep(Duration::from_millis(2));
        }
        out
    }

    /// The first WAIT's neighbourhood: boxes edge to edge, each lane's box a few points wide.
    const AROUND: Range<i64> = 379_000_000..379_200_000;

    #[test]
    fn through_a_zoom_steps_ease_the_tracks_go_on_drawing_what_they_drew_outside_where_the_view_goes()
     {
        let mut h = showing(AROUND);
        let seen = kept(
            &mut h,
            |h| {
                let p = h.state().shown.clone().unwrap();
                let at = egui::pos2((p.plot.start + p.plot.end) / 2.0, h.state().rect.center().y);
                h.event(egui::Event::PointerMoved(at));
                h.step();
                h.event(egui::Event::Zoom(2.0));
                h.step();
            },
            |to| vec![AROUND.start..to.start, to.end..AROUND.end],
        );
        assert!(seen.len() >= 3, "{seen:?}");
        for &(frame, want, drawn) in &seen {
            assert_eq!(drawn, want, "frame {frame}: {seen:?}");
        }
    }
}
