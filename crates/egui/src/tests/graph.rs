//! Ports of verge-gui's graph tests (verge 08108de, gui/src/bench.rs from line 2137) as the
//! graph's behaviour, and the properties the brief adds.

use std::sync::Arc;
use std::time::Duration;

use egui::{Color32, Pos2, Shape, pos2, vec2};
use escapement_tickwave_view::{Answer, Drawn, MarkerCursor};

use super::*;
use crate::draw::fitted;
use crate::{Window, Y};

fn at(window: std::ops::Range<i64>) -> ViewState {
    ViewState {
        window: Window::At(window),
        ..ViewState::default()
    }
}

fn fill(p: &Palette) -> Color32 {
    p.trace.unwrap().gamma_multiply(p.fill)
}

fn pale_fill(p: &Palette) -> Color32 {
    p.trace
        .unwrap()
        .gamma_multiply(p.pale)
        .gamma_multiply(p.fill)
}

fn shade(p: &Palette) -> Color32 {
    p.attention_fill.gamma_multiply(p.shade)
}

/// The vertices of `clip`'s meshes in the trace's colour at an opacity between none and full:
/// a lane's shaded columns, which `shade` gives their opacities.
fn shaded(h: &Harness<'_, Host>, clip: Rect, p: &Palette) -> Vec<Pos2> {
    shapes(h)
        .iter()
        .filter(|s| s.clip_rect == clip)
        .filter_map(|s| match &s.shape {
            Shape::Mesh(mesh) => Some(mesh.vertices.clone()),
            _ => None,
        })
        .flatten()
        .filter(|v| {
            let a = v.color.a();
            a > 0 && a < 255 && v.color == p.trace.unwrap().gamma_multiply(f32::from(a) / 255.0)
        })
        .map(|v| v.pos)
        .collect()
}

/// Where tick `t` sits across the plot as last drawn.
fn x_of(h: &Harness<'_, Host>, t: i64) -> f32 {
    let s = drawn(h);
    let plot = s.layout.traced();
    let w = s.window;
    plot.left() + ((t - w.start) as f64 / (w.end - w.start) as f64) as f32 * plot.width()
}

/// The plot's device pixel columns inside `extent` that no band of the trace covers.
pub(super) fn blank(h: &Harness<'_, Host>, extent: &std::ops::Range<i64>) -> Vec<f32> {
    let s = drawn(h);
    let plot = s.layout.traced();
    let p = palette();
    let mut spans = spans_of(h, plot, fill(&p));
    spans.extend(spans_of(h, plot, pale_fill(&p)));
    let per = (s.window.end - s.window.start) as f64 / f64::from(plot.width());
    // The middle of each device pixel across the plot.
    let ppp = h.ctx.pixels_per_point();
    let pixels = (plot.width() * ppp).round() as i32;
    (0..pixels)
        .map(|k| plot.left() + (k as f32 + 0.5) / ppp)
        .filter(|&x| {
            let tick = s.window.start as f64 + f64::from(x - plot.left()) * per;
            tick >= extent.start as f64 && tick < extent.end as f64
        })
        .filter(|&x| !spans.iter().any(|&(a, b)| a <= x && x <= b))
        .collect()
}

/// A zoom to a decoded item no longer than a tick takes the closest zoom about it, and one at
/// the recording's start keeps the window inside the recording.
#[cfg(feature = "decode")]
#[test]
fn a_zoom_to_an_item_is_no_closer_than_the_closest_zoom_and_stays_inside_the_recording() {
    let (mut h, _gate) = showing(fixture().write(), at(5 * SECOND..10 * SECOND), true);
    let extent = wait(&mut h).extent.clone().unwrap();
    h.state_mut().frame = Some(6 * SECOND..6 * SECOND + 1);
    h.run_steps(2);
    let Window::At(w) = h.state().state.window.clone() else {
        panic!("zoomed: {:?}", h.state().state.window);
    };
    // The closest zoom: forty points a tick.
    let least = (f64::from(plot(&h).width()) / 40.0).ceil() as i64;
    assert_eq!(w.end - w.start, least, "{w:?}");
    assert!(w.start <= 6 * SECOND && 6 * SECOND < w.end, "{w:?}");

    let first = extent.start..extent.start + 4 * MS;
    h.state_mut().frame = Some(first);
    h.run_steps(2);
    assert_eq!(
        h.state().state.window,
        Window::At(extent.start..extent.start + 6 * MS)
    );
}

/// Notes' labels sit in a lane of their own over the rows, so a first trace keeps no room for
/// them: its fit is the one the same recording without markers has, and the labels lie above it.
#[test]
fn a_first_traces_fit_keeps_no_room_for_notes() {
    // Labels long enough that four markers 50 ms apart fill all three rows.
    let markers: Vec<_> = (0..4)
        .map(|n| {
            (
                5 * SECOND + n * 50 * MS,
                n as u64,
                format!("a label of some length {n}"),
            )
        })
        .collect();
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.markers = markers;
    let window = 4 * SECOND..6 * SECOND;
    let (mut h, _gate) = showing(cap.write(), at(window.clone()), true);
    wait(&mut h);
    let l = drawn(&h).layout;
    let labels: Vec<Rect> = texts(&h)
        .into_iter()
        .filter(|(t, _)| t.contains("a label of some length"))
        .map(|(_, r)| r)
        .collect();
    assert!(!labels.is_empty());
    assert!(
        labels
            .iter()
            .all(|r| r.bottom() <= l.traces[0].top() + 0.01),
        "{labels:?} over the trace at {:?}",
        l.traces[0]
    );
    let fitted = drawn(&h).y;

    let mut bare = Capture::new(1000, 20_000, noisy);
    bare.markers.clear();
    let (mut h, _gate) = showing(bare.write(), at(window), true);
    wait(&mut h);
    assert_eq!(fitted, drawn(&h).y);
}

#[test]
fn zooming_the_plot_queries_the_range_it_shows() {
    let (mut h, _gate) = showing(fixture().write(), ViewState::default(), true);
    let before = wait(&mut h).window.clone();
    let p = plot(&h).center() + vec2(100.0, 0.0);
    let under = drawn(&h).window.start as f64
        + f64::from(p.x - plot(&h).left()) / f64::from(plot(&h).width())
            * (before.end - before.start) as f64;
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.event(egui::Event::Zoom(2.0));
    h.step();
    let Window::At(wanted) = h.state().state.window.clone() else {
        panic!("a window of its own");
    };
    assert!(h.state().changed);
    assert!(
        (wanted.end - wanted.start) < (before.end - before.start) * 3 / 4,
        "{wanted:?} from {before:?}"
    );
    // The tick under the pointer stays there.
    let now = wanted.start as f64
        + f64::from(p.x - plot(&h).left()) / f64::from(plot(&h).width())
            * (wanted.end - wanted.start) as f64;
    assert!((now - under).abs() < 1.0, "{now} from {under}");
    answered(&mut h, wanted);
}

#[test]
fn a_shift_drag_straight_after_a_zoom_keeps_the_zoom() {
    let (mut h, _gate) = showing(fixture().write(), ViewState::default(), true);
    h.state_mut().cursors = Some(crate::Cursors::default());
    wait(&mut h);
    let p = plot(&h).center();
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.event(egui::Event::Zoom(2.0));
    h.step();
    let Window::At(zoomed) = h.state().state.window.clone() else {
        panic!("zoomed");
    };
    super::stretch::shift_drag(&mut h, p, vec2(60.0, 0.0));
    h.step();
    assert_eq!(h.state().state.window, Window::At(zoomed.clone()));
    let set = stretch(&h).expect("a stretch");
    assert!(set.start >= zoomed.start && set.end <= zoomed.end);
    let per = (zoomed.end - zoomed.start) as f64 / f64::from(plot(&h).width());
    let points = (set.end - set.start) as f64 / per;
    assert!((points - 60.0).abs() < 1.0, "{points}");
    // Washed from where the drag started to where it ended, the pointer gone so the probe washes
    // no row.
    h.event(egui::Event::PointerGone);
    h.step();
    let layout = drawn(&h).layout;
    let wash: Vec<Rect> = (flat(&h.output().shapes).iter())
        .filter_map(|s| match &s.shape {
            Shape::Rect(r) if r.fill == palette().wash => Some(r.rect.intersect(s.clip_rect)),
            _ => None,
        })
        .filter(|r| r.intersects(layout.plot))
        .collect();
    let [wash] = wash[..] else {
        panic!("{wash:?}");
    };
    assert!((wash.left() - p.x).abs() < 1.0 && (wash.right() - (p.x + 60.0)).abs() < 1.0);
    // Over the rows and the time axis with them.
    assert_eq!(wash.y_range(), layout.plot.union(layout.axis).y_range());
}

#[test]
fn answers_arrive_while_the_plot_is_still_moving() {
    let (mut h, _gate) = showing(fixture().write(), at(5 * SECOND..10 * SECOND), true);
    wait(&mut h);
    let p = plot(&h).center();
    h.event(egui::Event::PointerMoved(p));
    h.step();
    button(&mut h, p, true);
    let mut answers = std::collections::HashSet::new();
    for step in 1..=40 {
        h.event(egui::Event::PointerMoved(p - vec2(5.0 * step as f32, 0.0)));
        h.step();
        std::thread::sleep(Duration::from_millis(5));
        let w = viewer(&h).answer().unwrap().window.clone();
        answers.insert((w.start, w.end));
    }
    button(&mut h, p - vec2(200.0, 0.0), false);
    assert!(
        answers.len() > 3,
        "{} answers during the drag",
        answers.len()
    );
}

#[test]
fn zoomed_in_the_answer_holds_samples_and_the_strip_covers_the_extent() {
    let mut cap = fixture();
    cap.dio = true;
    let (mut h, _gate) = showing(cap.write(), ViewState::default(), true);
    let whole = wait(&mut h);
    let Drawn::Analog { samples, .. } = &whole.channels[0] else {
        panic!("analog")
    };
    assert!(samples.is_none());
    let visible = 5 * SECOND..5 * SECOND + 50 * MS;
    h.state_mut().state.window = Window::At(visible.clone());
    let a = answered(&mut h, visible);
    let Drawn::Analog {
        samples: Some(samples),
        ..
    } = &a.channels[0]
    else {
        panic!("single samples");
    };
    // 50 ms shown, 50 ms either side, and the sample past each end.
    assert_eq!(samples.len(), 152);
    let strip = a.strip.as_ref().expect("the strip");
    let extent = a.extent.clone().unwrap();
    assert_eq!(strip.extent, extent);
    assert_eq!(strip.grid.x0, extent.start as f64);
    let end = strip.grid.x0 + strip.grid.per * strip.grid.count as f64;
    assert!((end - extent.end as f64).abs() < 1.0, "{end}");
    assert!(
        a.channels[1..]
            .iter()
            .all(|c| matches!(c, Drawn::Digital { .. }))
    );
    let window = &a.statistics[0];
    assert_eq!(window.channels[I].as_ref().unwrap().samples, 50);
    // Drawn as samples, not as bands.
    let p = palette();
    assert!(spans_of(&h, plot(&h), fill(&p)).is_empty());
    assert!(!vertices_of(&h, plot(&h), p.trace.unwrap()).is_empty());
}

#[test]
fn a_pause_leaves_a_gap_and_only_lost_time_is_shaded() {
    // Held for 4 ms before pairs 10,120 and 15,000; pairs lost from 17,000 (17.008 s to 17.011
    // s, after both holds) and at 18,000 (18.008 s to 18.009 s).
    let mut cap = Capture::new(1000, 20_000, |_| 350_000);
    cap.lost = vec![17_000..17_003, 18_000..18_001];
    cap.held = vec![10_120, 15_000];
    cap.hold = 4 * MS;
    let (mut h, _gate) = showing(cap.write(), ViewState::default(), true);
    wait(&mut h);
    let p = palette();
    let lost = [17_008 * MS..17_011 * MS, 18_008 * MS..18_009 * MS];
    let near = |h: &Harness<'_, Host>, a: f32, b: f32, r: &std::ops::Range<i64>| {
        a <= x_of(h, r.start) + 1.0 && b >= x_of(h, r.end) - 1.0
    };
    let bands = rects_of(&h, plot(&h), shade(&p));
    assert_eq!(bands.len(), 2, "{bands:?}");
    for (band, r) in bands.iter().zip(&lost) {
        assert!(near(&h, band.left(), band.right(), r), "{band:?} for {r:?}");
        assert!(band.width() <= x_of(&h, r.end) - x_of(&h, r.start) + 2.0);
    }
    let pale = spans_of(&h, plot(&h), pale_fill(&p));
    assert!(!pale.is_empty());
    for (a, b) in &pale {
        assert!(
            lost.iter()
                .any(|r| *b >= x_of(&h, r.start) - 1.0 && *a <= x_of(&h, r.end) + 1.0),
            "pale at {a}..{b}"
        );
    }

    // Zoomed in on the first pause: a gap in the trace, and no shade.
    let pause = 10_120 * MS..10_124 * MS;
    let window = 10_110 * MS..10_135 * MS;
    h.state_mut().state.window = Window::At(window.clone());
    answered(&mut h, window);
    assert!(rects_of(&h, plot(&h), shade(&p)).is_empty());
    let (a, b) = (x_of(&h, pause.start), x_of(&h, pause.end));
    let line = vertices_of(&h, plot(&h), p.trace.unwrap());
    assert!(line.iter().any(|v| v.x < a) && line.iter().any(|v| v.x > b));
    // Clear of the dots at either end, 2.5 points and their feathering.
    assert!(
        !crossed(&h, plot(&h), p.trace.unwrap(), a + 4.0, b - 4.0),
        "the trace crosses the pause at {a}..{b}"
    );

    // Zoomed in on the first loss: a gap, shaded.
    let window = 17_000 * MS..17_020 * MS;
    h.state_mut().state.window = Window::At(window.clone());
    answered(&mut h, window);
    let bands = rects_of(&h, plot(&h), shade(&p));
    assert_eq!(bands.len(), 1, "{bands:?}");
    let (a, b) = (x_of(&h, lost[0].start), x_of(&h, lost[0].end));
    assert!((bands[0].left() - a).abs() < 1.0 && (bands[0].right() - b).abs() < 1.0);
    assert!(
        !crossed(&h, plot(&h), p.trace.unwrap(), a + 4.0, b - 4.0),
        "the trace crosses the loss at {a}..{b}"
    );
}

#[test]
fn a_window_past_the_capture_counts_only_the_capture_as_unmeasured() {
    // 2 s of pairs, five of them lost before 1.1 s.
    let mut cap = Capture::new(1000, 2000, |_| 350_000);
    cap.lost = vec![500..502, 1000..1003];
    let (mut h, _gate) = showing(cap.write(), ViewState::default(), true);
    wait(&mut h);
    for (window, unmeasured) in [(1500 * MS..2300 * MS, 0), (0..2300 * MS, 5 * MS)] {
        h.state_mut().state.window = Window::At(window.clone());
        let a = answered(&mut h, window.clone());
        let extent = a.extent.clone().unwrap();
        let s = a.statistics[0].channels[I].as_ref().unwrap();
        assert_eq!(
            s.unmeasured(&window, &extent),
            escapement_tickwave_view::Ticks::whole(unmeasured),
            "{window:?}"
        );
    }
}

#[test]
fn no_column_goes_blank_while_a_finer_answer_is_pending() {
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.dio = true;
    // `around` is 6 s to 12 s.
    let window = 8 * SECOND..10 * SECOND;
    let (mut h, gate) = showing(cap.write(), at(window.clone()), false);
    let _opens = Opens(Arc::clone(&gate));
    let a = answered(&mut h, window);
    let extent = a.extent.clone().unwrap();
    assert!(blank(&h, &extent).is_empty());
    gate.close();
    let p = plot(&h).center();
    let check = |h: &mut Harness<'_, Host>, what: &str| {
        for _ in 0..5 {
            h.step();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(viewer(h).busy(), "{what}: a query held back");
        assert!(
            Arc::ptr_eq(&viewer(h).answer().unwrap(), &a),
            "{what}: the answer held"
        );
        let blank = blank(h, &extent);
        assert!(blank.is_empty(), "{what}: blank at {blank:?}");
    };
    // A pan inside `around`. Its first frame asks; the rest wait for that query, which never
    // stops the drag.
    let issued = viewer(&h).issued();
    drag(&mut h, p, vec2(-300.0, 0.0), 5);
    check(&mut h, "a pan");
    assert_eq!(viewer(&h).issued(), issued + 1);
    let Window::At(panned) = h.state().state.window.clone() else {
        panic!("panned");
    };
    assert_eq!(drawn(&h).window, panned);
    // A zoom in: the held columns stretched.
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.event(egui::Event::Zoom(4.0));
    check(&mut h, "a zoom in");
    // Past `around`, after it and before it: the strip's columns.
    h.state_mut().state.window = Window::At(14 * SECOND..16 * SECOND);
    check(&mut h, "after around");
    h.state_mut().state.window = Window::At(2 * SECOND..4 * SECOND);
    check(&mut h, "before around");
    // A zoom out past `around` on both sides: the answer's columns, and the strip's either side.
    h.state_mut().state.window = Window::At(0..20 * SECOND);
    check(&mut h, "a zoom out");
    gate.open();
    let landed = answered(&mut h, 0..20 * SECOND);
    assert!(!Arc::ptr_eq(&landed, &a));
    assert!(blank(&h, &extent).is_empty());
}

#[test]
fn a_new_trace_is_asked_for_at_once_and_drawn_only_from_its_own_answer() {
    let window = 2 * SECOND..4 * SECOND;
    let (mut h, gate) = showing(fixture().write(), at(window.clone()), false);
    let _opens = Opens(Arc::clone(&gate));
    answered(&mut h, window);
    let p = palette();
    assert!(!spans_of(&h, plot(&h), fill(&p)).is_empty());
    gate.close();
    // A moved window holds a query back.
    h.state_mut().state.window = Window::At(3 * SECOND..5 * SECOND);
    h.step();
    h.step();
    assert!(viewer(&h).busy());
    let issued = viewer(&h).issued();
    // V in place of I: asked for though a query is under way.
    h.state_mut().trace = Some(0);
    h.step();
    assert_eq!(viewer(&h).issued(), issued + 1);
    for _ in 0..3 {
        h.step();
    }
    assert!(spans_of(&h, plot(&h), fill(&p)).is_empty());
    assert!(vertices_of(&h, plot(&h), p.trace.unwrap()).is_empty());
    gate.open();
    for _ in 0..400 {
        h.step();
        if viewer(&h)
            .held()
            .is_some_and(|held| held.request.channels[0] == 0)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    h.step();
    assert_eq!(viewer(&h).held().unwrap().request.channels[0], 0);
    assert!(!spans_of(&h, plot(&h), fill(&p)).is_empty());
}

#[test]
fn the_fit_follows_the_window_on_screen_while_its_answer_is_pending() {
    // The current rises by 100 nA a pair from 1 mA.
    let cap = Capture::new(1000, 20_000, |i| 1_000_000 + i * 100);
    let amps = |t: i64| (1_000_000 + t / MS * 100) as f64 * 1e-9;
    let window = 2 * SECOND..4 * SECOND;
    let (mut h, gate) = showing(cap.write(), at(window.clone()), false);
    let _opens = Opens(Arc::clone(&gate));
    let a = answered(&mut h, window);
    let fit = |raw: (f64, f64)| fitted(raw, true);
    let own = |a: &Answer| match &a.channels[0] {
        Drawn::Analog { fit: Some(f), .. } => *f,
        _ => panic!("a fit"),
    };
    assert_eq!(drawn(&h).y, fit(own(&a)));
    gate.close();
    let moved = 3 * SECOND..5 * SECOND;
    h.state_mut().state.window = Window::At(moved.clone());
    for _ in 0..3 {
        h.step();
    }
    assert!(Arc::ptr_eq(&viewer(&h).answer().unwrap(), &a));
    // The answer held is for 2 s to 4 s; the range drawn is the moved window's, from the
    // columns held.
    let pending = drawn(&h).y;
    assert_ne!(pending, fit(own(&a)));
    let want = fit((amps(moved.start), amps(moved.end)));
    assert!(
        (pending.1 - want.1).abs() < 1e-6,
        "{pending:?} for {want:?}"
    );
    gate.open();
    let b = answered(&mut h, moved);
    assert_eq!(drawn(&h).y, fit(own(&b)));
}

#[test]
fn the_statistics_from_a_to_b_stay_fixed_when_the_window_changes() {
    let (mut h, _gate) = showing(fixture().write(), ViewState::default(), true);
    h.state_mut().cursor_statistics = true;
    set_stretch(&mut h, 12 * SECOND..14 * SECOND);
    let a = wait(&mut h);
    let expected = a.statistics[1].clone();
    assert_eq!(expected.interval, 12 * SECOND..14 * SECOND);
    assert_eq!(expected.channels[I].as_ref().unwrap().samples, 2000);
    h.state_mut().state.window = Window::At(0..1000 * SECOND);
    let a = answered(&mut h, 0..1000 * SECOND);
    assert_eq!(a.statistics[1], expected);
    h.state_mut().cursors = Some(crate::Cursors::default());
    for _ in 0..400 {
        h.step();
        if viewer(&h).answer().unwrap().statistics.len() == 1 {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the statistics from A to B stayed");
}

/// Without the window's statistics a float channel is drawn from its overview, its samples read
/// only where the window ends; with them, all are read. Those from A to B are read as they are set,
/// where the host asks for them.
#[test]
fn a_float_channel_is_read_whole_only_for_the_windows_statistics() {
    const N: i64 = 2_000_000;
    let timebase = Ratio::integer(1_000_000).unwrap();
    let kind = DeclaredKind::analog("V".into(), Ratio::integer(1).unwrap(), AnalogCoding::F32);
    let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
    let channels = vec![DeclaredChannel::new("V".into(), kind)];
    let declaration = Declaration::new(timebase, channels, vec![source]);
    let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
    let mut file = w.take_output();
    w.run(0, 0, 0).unwrap();
    for i in 0..N {
        w.sample(0, (i as f32 * 0.37).sin()).unwrap();
        if i % 1000 == 0 {
            w.promise(i).unwrap();
            file.extend(w.take_output());
        }
    }
    file.extend(w.take_output());
    file.extend(w.finish(N, &[], Finish::default()).unwrap().tail);
    let opened = |window_statistics| {
        let mut h = harness(ViewState::default());
        let (viewer, reads) = super::annotate::logged(&h.ctx, file.clone());
        // What opening it takes is the same either way.
        reads.clear();
        let host = h.state_mut();
        (host.trace, host.flags, host.lanes) = (Some(0), vec![], vec![]);
        (host.viewer, host.window_statistics) = (Some(viewer), window_statistics);
        wait(&mut h);
        (h, reads)
    };
    let (_h, reads) = opened(true);
    let whole = reads.log().len();
    let (mut h, reads) = opened(false);
    let drawn = reads.log().len();
    assert!(drawn * 3 < whole, "{drawn} reads of {whole}");
    assert_eq!(viewer(&h).answer().unwrap().statistics, []);
    let set = 500_000..600_000;
    set_stretch(&mut h, set.clone());
    h.run_steps(20);
    assert_eq!(viewer(&h).answer().unwrap().statistics, [], "not asked for");
    h.state_mut().cursor_statistics = true;
    stepped(&mut h, "the statistics from A to B", |h| {
        viewer(h).answer().unwrap().statistics.len() == 1
    });
    let a = viewer(&h).answer().unwrap();
    assert_eq!(a.statistics[0].interval, set);
    let read = reads.log().len();
    assert!(drawn < read && read < whole, "{read} reads of {whole}");
}

#[test]
fn marker_pages_and_the_successor_come_with_the_answer() {
    let mut cap = Capture::new(1000, 40_000, |_| 350_000);
    cap.markers = (0..30)
        .map(|n| ((n + 1) * SECOND, n as u64, format!("step {n}")))
        .collect();
    let (mut h, _gate) = showing(cap.write(), ViewState::default(), true);
    h.state_mut().extras.marker_list = Some((None, 24));
    let a = wait(&mut h);
    let list = a.markers.list.as_ref().unwrap();
    assert_eq!(list.entries.len(), 24);
    assert_eq!(list.total, 30);
    let number = |m: &escapement_tickwave_view::Marker| {
        m.annotation.values.as_ref().unwrap()["number"].clone()
    };
    let c23: MarkerCursor = list.entries[23].cursor;
    assert_eq!(number(&list.entries[23]), "23");
    // Every marker in the window has its tick in the lane of notes.
    assert_eq!(super::notes::ticks(&h).len(), 30);

    h.state_mut().extras = Extras {
        marker_list: Some((Some(c23), 24)),
        successor_of: Some(c23),
    };
    let mut a = viewer(&h).answer().unwrap();
    for _ in 0..400 {
        h.step();
        a = viewer(&h).answer().unwrap();
        if a.markers.successor.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let list = a.markers.list.as_ref().unwrap();
    assert_eq!(list.entries.len(), 6);
    assert_eq!(list.total, 30);
    assert_eq!(number(&list.entries[0]), "24");
    let (asked, next) = a.markers.successor.clone().unwrap();
    assert_eq!(asked, c23);
    let next = next.unwrap();
    assert_eq!(number(&next), "24");
    // From the marker to the one after it.
    set_stretch(&mut h, c23.tick..next.cursor.tick);
    h.state_mut().cursor_statistics = true;
    for _ in 0..400 {
        h.step();
        let a = viewer(&h).answer().unwrap();
        if let Some(s) = a.statistics.get(1) {
            assert_eq!(s.interval, 24 * SECOND..25 * SECOND);
            assert_eq!(s.channels[I].as_ref().unwrap().samples, 1000);
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("no statistics from A to B");
}

/// Where the window holds more markers than the lane has room for, the lane says how many it
/// leaves out, beside it in the names column, and what to do on hover; nothing where it takes
/// them all.
#[test]
fn more_markers_than_the_lane_has_room_for_says_how_many_beside_it() {
    let mut cap = Capture::new(1000, 10_000, |_| 350_000);
    cap.markers = (0..600)
        .map(|n| (n * 10 * MS, n as u64, String::new()))
        .collect();
    let (mut h, _gate) = showing(cap.write(), ViewState::default(), true);
    wait(&mut h);
    // Ticks 1.6 points apart: the sub-lanes hold the ticks drawn, and with the count, every
    // marker in the window.
    let more: Vec<(String, Rect)> = (texts(&h).into_iter())
        .filter(|(t, _)| t.ends_with(" more"))
        .collect();
    assert_eq!(more.len(), 1, "{more:?}");
    let ticks = super::notes::ticks(&h).len();
    assert!(ticks < 600, "{ticks} ticks");
    assert_eq!(more[0].0, format!("{} more", 600 - ticks));
    let (l, at) = (drawn(&h).layout, more[0].1);
    let lane = l.notes.expect("the lane of notes");
    assert!(
        at.right() <= l.plot.left()
            && l.gutter.contains_rect(at)
            && lane.y_range().contains(at.center().y),
        "{at:?} beside {lane:?}, in {:?}",
        l.gutter
    );
    h.event(egui::Event::PointerMoved(at.center()));
    for _ in 0..60 {
        h.step();
    }
    assert!(
        texts(&h)
            .iter()
            .any(|(t, _)| t == crate::notes::LEFT_OUT.english())
    );
    // Fifty, a tick each.
    let window = 0..SECOND / 2;
    h.state_mut().state.window = Window::At(window.clone());
    answered(&mut h, window);
    assert_eq!(super::notes::ticks(&h).len(), 50);
    assert!(!texts(&h).iter().any(|(t, _)| t.ends_with(" more")));
}

#[test]
fn a_failed_query_is_asked_once() {
    let (mut h, gate) = showing(fixture().write(), at(2 * SECOND..4 * SECOND), false);
    let _opens = Opens(Arc::clone(&gate));
    wait(&mut h);
    gate.fail(true);
    h.state_mut().state.window = Window::At(3 * SECOND..5 * SECOND);
    for _ in 0..200 {
        h.step();
        if viewer(&h).failure().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(viewer(&h).failure().as_deref(), Some("unreadable"));
    let runs = viewer(&h).runs();
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(viewer(&h).runs(), runs);
    gate.fail(false);
    h.state_mut().state.window = Window::At(4 * SECOND..6 * SECOND);
    answered(&mut h, 4 * SECOND..6 * SECOND);
    assert_eq!(viewer(&h).failure(), None);
}

/// A failed query is asked again 3 s of input time after a frame first saw it failed, counted
/// in frames of 1/60 s, not sooner; the failure stays while the retry is in flight, and goes when
/// it lands an answer.
#[test]
fn a_failed_query_is_asked_again_after_three_seconds_keeping_its_failure_until_one_lands() {
    let (mut h, gate) = showing(fixture().write(), at(2 * SECOND..4 * SECOND), false);
    let _opens = Opens(Arc::clone(&gate));
    wait(&mut h);
    gate.fail(true);
    h.state_mut().state.window = Window::At(3 * SECOND..5 * SECOND);
    // Frames until one sees the query failed, which starts the clock.
    let mut tries = 0;
    loop {
        let failed = viewer(&h).failure().is_some() && !viewer(&h).busy();
        h.step();
        if failed {
            break;
        }
        tries += 1;
        assert!(tries < 2000, "no failure");
        std::thread::sleep(Duration::from_millis(2));
    }
    let (runs, seen) = (viewer(&h).runs(), h.ctx.input(|i| i.time));
    gate.fail(false);
    gate.close();
    let mut frames = 0;
    while !viewer(&h).busy() {
        h.step();
        frames += 1;
        assert!(frames <= 200, "no retry in {frames} frames");
    }
    let waited = h.ctx.input(|i| i.time) - seen;
    assert!(
        (3.0..3.0 + 1.5 / 60.0).contains(&waited),
        "asked after {waited} s, {frames} frames"
    );
    assert_eq!(viewer(&h).runs(), runs, "nothing ran meanwhile");
    assert_eq!(
        viewer(&h).failure().as_deref(),
        Some("unreadable"),
        "kept while in flight"
    );
    gate.open();
    answered(&mut h, 3 * SECOND..5 * SECOND);
    assert_eq!(viewer(&h).failure(), None);
}

/// A query whose bytes say that the file was replaced isn't asked again by itself, however long the
/// graph stands. A change of the window asks, and draws once the file is back.
#[test]
fn a_query_of_a_file_replaced_is_asked_again_only_as_the_window_changes() {
    let (mut h, gate) = showing(fixture().write(), at(2 * SECOND..4 * SECOND), false);
    let _opens = Opens(Arc::clone(&gate));
    wait(&mut h);
    gate.replaced(true);
    gate.fail(true);
    h.state_mut().state.window = Window::At(3 * SECOND..5 * SECOND);
    let mut tries = 0;
    while viewer(&h).failure().is_none() || viewer(&h).busy() {
        h.step();
        tries += 1;
        assert!(tries < 2000, "no failure");
        std::thread::sleep(Duration::from_millis(2));
    }
    let runs = viewer(&h).runs();
    // Ten seconds of input time.
    for _ in 0..600 {
        h.step();
        assert!(!viewer(&h).busy());
    }
    assert_eq!(viewer(&h).runs(), runs);
    assert_eq!(viewer(&h).failure().as_deref(), Some("replaced"));
    gate.fail(false);
    h.state_mut().state.window = Window::At(4 * SECOND..6 * SECOND);
    answered(&mut h, 4 * SECOND..6 * SECOND);
    assert_eq!(viewer(&h).failure(), None);
}

#[test]
fn trace_rows_keep_separate_value_scales_and_share_time() {
    let (mut h, _) = showing(fixture().write(), at(5 * SECOND..10 * SECOND), true);
    let power = viewer(&h).recording(|r| r.channel("P").unwrap());
    h.state_mut().traces = [0, I, power].map(TraceState::new).into();
    h.state_mut().lanes = vec![DIO3];
    wait(&mut h);
    let before = drawn(&h);
    assert_eq!(
        before.traces.iter().map(|(c, _)| *c).collect::<Vec<_>>(),
        [0, I, power]
    );
    let [voltage, current, product] = before.layout.traces[..] else {
        panic!("three trace rows");
    };
    let x = voltage.center().x;
    for (rect, channel) in [(voltage, 0), (current, I), (product, power)] {
        assert!(!vertices_of(&h, rect, palette().trace.unwrap()).is_empty());
        h.event(egui::Event::PointerMoved(Pos2::new(x, rect.center().y)));
        h.step();
        let reading = drawn(&h).reading.unwrap();
        assert_eq!(reading.channel, channel);
        assert_eq!(reading.tick, 7_500_000);
    }

    let from = Pos2::new(before.layout.gutter.center().x, current.center().y);
    drag(&mut h, from, vec2(0.0, 30.0), 3);
    let after = drawn(&h);
    assert_eq!(after.window, before.window);
    assert_eq!(after.traces[0], before.traces[0]);
    assert_ne!(after.traces[1], before.traces[1]);
    assert_eq!(after.traces[2], before.traces[2]);

    drag(&mut h, product.center(), vec2(60.0, 0.0), 3);
    let panned = drawn(&h);
    assert!(panned.window.start < before.window.start);
    assert_eq!(panned.traces[1], after.traces[1]);
    h.event(egui::Event::Zoom(2.0));
    h.step();
    let zoomed = drawn(&h);
    assert!(zoomed.window.end - zoomed.window.start < panned.window.end - panned.window.start);

    h.state_mut().cursors = Some(crate::Cursors::default());
    let from = voltage.left_top() + vec2(voltage.width() * 0.25, voltage.height() * 0.5);
    let to = product.left_top() + vec2(product.width() * 0.75, product.height() * 0.5);
    super::stretch::shift_drag(&mut h, from, to - from);
    let now = drawn(&h);
    assert_eq!(now.window, zoomed.window);
    let span = now.window.end - now.window.start;
    let set = stretch(&h).unwrap();
    assert!((set.start - (now.window.start + span / 4)).abs() <= 1);
    assert!((set.end - (now.window.start + span * 3 / 4)).abs() <= 1);
    assert_eq!(now.traces[1], after.traces[1]);
}

#[test]
fn cursors_snap_on_the_clicked_lane_and_escape_takes_them_away() {
    let range = 4_990 * MS..5_020 * MS;
    let capture = Capture {
        dio: true,
        ..fixture()
    };
    let (mut h, gate) = showing(capture.write(), at(range.clone()), false);
    h.state_mut().cursors = Some(crate::Cursors::default());
    wait(&mut h);
    let layout = drawn(&h).layout;
    let click = |h: &mut Harness<'_, Host>, pos| {
        h.event(egui::Event::PointerMoved(pos));
        h.step();
        button(h, pos, true);
        button(h, pos, false);
        h.step();
    };
    let ticks = |h: &Harness<'_, Host>| h.state().cursors.as_ref().unwrap().ticks();
    let edge = 5 * SECOND;
    let near = x_of(&h, edge) + 4.0;
    let view = crate::layout::View::new(range, layout.traced());
    let unsnapped = view.tick(near).round() as i64;
    assert_ne!(unsnapped, edge);

    // Both clicks land before the edge read finishes. The quiet lane must keep its own tick.
    let open = Opens(Arc::clone(&gate));
    gate.close();
    click(&mut h, pos2(near, layout.lanes[3].center().y));
    click(&mut h, pos2(near, layout.lanes[0].center().y));
    assert_eq!(ticks(&h), [Some(unsnapped), Some(unsnapped)]);
    drop(open);
    for _ in 0..400 {
        h.step();
        if drawn(&h).cursor_span.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(ticks(&h), [Some(edge), Some(unsnapped)]);
    assert_eq!(drawn(&h).cursor_span, Some(edge..unsnapped));

    h.key_press(egui::Key::Escape);
    h.step();
    assert_eq!(ticks(&h), [None, None]);

    // A trace uses the shared x coordinate without snapping to a digital edge; a click on the
    // time axis places no cursor.
    click(&mut h, pos2(near, layout.traced().center().y));
    click(&mut h, pos2(near, layout.axis.center().y));
    assert_eq!(ticks(&h), [Some(unsnapped), None]);
    click(&mut h, pos2(near, layout.traced().center().y));
    assert_eq!(ticks(&h), [Some(unsnapped), Some(unsnapped)]);
    assert_eq!(drawn(&h).cursor_span, None);
}

#[test]
fn a_lane_shades_its_gaps_and_what_it_cannot_resolve() {
    // DIO3 high for 2 ms of every 10, with its edges lost from 5.0013 s to 5.0057 s.
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.dio = true;
    cap.dio_gaps = std::iter::once(5_001_300..5_005_700).collect();
    let (mut h, _gate) = showing(cap.write(), ViewState::default(), true);
    wait(&mut h);
    let p = palette();
    let lane = drawn(&h).layout.lanes[3];
    // Zoomed out, a column holds several pulses: shaded.
    assert!(!shaded(&h, lane, &p).is_empty());
    let window = 4_990 * MS..5_020 * MS;
    h.state_mut().state.window = Window::At(window.clone());
    answered(&mut h, window);
    let lane = drawn(&h).layout.lanes[3];
    let gaps = rects_of(&h, lane, shade(&p));
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    let (a, b) = (x_of(&h, 5_001_300), x_of(&h, 5_005_700));
    assert!((gaps[0].left() - a).abs() < 1.0 && (gaps[0].right() - b).abs() < 1.0);
    // Zoomed in, every pulse resolves: levels as lines, nothing shaded.
    assert!(shaded(&h, lane, &p).is_empty());
    let levels = vertices_of(&h, lane, p.trace.unwrap());
    assert!(levels.iter().any(|v| v.x < a) && levels.iter().any(|v| v.x > b));
    // The other lanes are flat low lines, with nothing shaded.
    let lane0 = drawn(&h).layout.lanes[0];
    assert!(rects_of(&h, lane0, shade(&p)).is_empty());
}

#[test]
fn a_pulse_across_a_column_boundary_draws_as_one_full_ink_stroke_at_its_middle() {
    // DIO3 high for the one pair at 10 s: a 1 ms pulse alone. Its edges fall in different columns,
    // `apart` columns apart, under the join distance, a line's width and a pixel: one stroke a line
    // wide at its middle. A line 1 wide joins them 1.25 apart; a line 3 wide joins them 2.5 apart,
    // which a line 1 wide leaves apart.
    let cap = Capture {
        dio: true,
        ..Capture::new(
            1000,
            20_000,
            |i| {
                if i == 10_000 { 3_000_000 } else { 350_000 }
            },
        )
    };
    let file = cap.write();
    for (weight, half_span, (lo, hi)) in [(1.0, 400 * MS, (1.0, 2.0)), (3.0, 200 * MS, (2.0, 4.0))]
    {
        let window = 10_000 * MS - half_span..10_000 * MS + half_span;
        let (mut h, _gate) = showing(file.clone(), at(window.clone()), true);
        h.state_mut().palette.line_weight = weight;
        answered(&mut h, window);
        let p = h.state().palette.clone();
        let lane = drawn(&h).layout.lanes[3];
        let apart = 1000.0 * drawn(&h).layout.traced().width() / (2 * half_span) as f32;
        assert!((lo..hi).contains(&apart), "edges {apart} columns apart");
        assert!(shaded(&h, lane, &p).is_empty(), "weight {weight}");
        let mid = x_of(&h, 10_000_500);
        let strokes: Vec<_> = spans_of(&h, lane, p.trace.unwrap())
            .into_iter()
            .filter(|&(a, b)| (b - a - weight).abs() < 0.01 && ((a + b) / 2.0 - mid).abs() < 0.6)
            .collect();
        assert!(
            !strokes.is_empty(),
            "weight {weight}: no stroke a line wide at {mid}"
        );
    }
}

#[test]
fn a_short_pause_between_two_runs_keeps_its_gap_and_its_line_takes_the_larger_band() {
    // DIO3 toggles each millisecond for 60 ms, rests low, then toggles every 2 ms for 60 ms: at a
    // column a millisecond and a line 3 wide, two runs, the first's band the darker. At 10 s the rest
    // is 5 ms, last edge to first, a bare 2 between their paint, under the join distance of 4; at
    // 12 s it is 9 ms, a bare 6.
    let cap = Capture {
        dio: true,
        ..Capture::new(1000, 20_000, |i| {
            let high = match i {
                10_000..10_060 | 12_000..12_060 => i % 2 == 0,
                10_064..10_124 => (i - 10_064) / 2 % 2 == 0,
                12_068..12_128 => (i - 12_068) / 2 % 2 == 0,
                _ => false,
            };
            if high { 3_000_000 } else { 350_000 }
        })
    };
    let file = cap.write();
    let width = {
        let (mut h, _gate) = showing(file.clone(), at(0..1000 * MS), true);
        answered(&mut h, 0..1000 * MS);
        plot(&h).width()
    };
    let span = (f64::from(width) * MS as f64) as i64;
    for (start, rest, held) in [(10_000, 5, true), (12_000, 9, false)] {
        let (last, first) = ((start + 59) * MS, (start + 59 + rest) * MS);
        let window = (last + first) / 2 - span / 2..(last + first) / 2 + span / 2;
        let (mut h, _gate) = showing(file.clone(), at(window.clone()), true);
        h.state_mut().palette.line_weight = 3.0;
        answered(&mut h, window);
        let p = h.state().palette.clone();
        let lane = drawn(&h).layout.lanes[3];
        // The low level: draw.rs's LANE_FOOT over the foot, 17 points under the lane's top.
        let low = lane.top() + 3.0 + 14.0;
        let (a, b) = (x_of(&h, last), x_of(&h, first));
        let inside = |x: f32| x > a + 1.5 && x < b - 1.5;
        // The lane's vertices drawn short of full ink and not clear: its fills, not the line.
        let toned: Vec<(Pos2, u8)> = shapes(&h)
            .iter()
            .filter(|s| s.clip_rect == lane)
            .filter_map(|s| match &s.shape {
                Shape::Mesh(mesh) => Some(mesh.vertices.clone()),
                _ => None,
            })
            .flatten()
            .filter(|v| v.color.a() > 0 && v.color.a() < 255)
            .map(|v| (v.pos, v.color.a()))
            .collect();
        let darkest = |from: i64, to: i64| {
            let (x0, x1) = (x_of(&h, from), x_of(&h, to));
            toned
                .iter()
                .filter(|(v, _)| v.x > x0 && v.x < x1)
                .map(|&(_, a)| a)
                .max()
                .unwrap_or(0)
        };
        let (first_band, second_band) = (
            darkest((start + 2) * MS, (start + 57) * MS),
            darkest((start + 62 + rest) * MS, (start + 117 + rest) * MS),
        );
        assert!(first_band > second_band, "{first_band} {second_band}");
        let rest_toned: Vec<(Pos2, u8)> =
            toned.iter().copied().filter(|(v, _)| inside(v.x)).collect();
        let ink = spans_of(&h, lane, p.trace.unwrap())
            .into_iter()
            .any(|(x0, x1)| x0 <= (a + b) / 2.0 && x1 >= (a + b) / 2.0);
        match held {
            true => {
                assert!(!rest_toned.is_empty(), "no line in the {rest} ms rest");
                assert!(
                    rest_toned
                        .iter()
                        .all(|(v, _)| (v.y - low).abs() <= 1.5 + 0.01),
                    "band in the rest: {rest_toned:?}"
                );
                assert!(
                    rest_toned.iter().all(|&(_, a)| a == first_band),
                    "{rest_toned:?} against {first_band}"
                );
                assert!(!ink, "the rest's line at full ink");
            }
            false => {
                assert!(
                    rest_toned.is_empty(),
                    "the {rest} ms rest toned: {rest_toned:?}"
                );
                assert!(ink, "no line at full ink in the {rest} ms rest");
            }
        }
    }
}

#[test]
fn ctrl_and_the_wheel_zoom_time_about_the_pointer() {
    let (mut h, _gate) = showing(fixture().write(), ViewState::default(), true);
    let before = wait(&mut h).window.clone();
    assert!(!h.state().changed);
    let p = plot(&h).center() - vec2(150.0, 0.0);
    let tick = |w: &std::ops::Range<i64>, h: &Harness<'_, Host>| {
        w.start as f64
            + f64::from(p.x - plot(h).left()) / f64::from(plot(h).width())
                * (w.end - w.start) as f64
    };
    let under = tick(&before, &h);
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.event_modifiers(
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, 40.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::COMMAND,
        },
        egui::Modifiers::COMMAND,
    );
    for _ in 0..30 {
        h.step();
    }
    let Window::At(zoomed) = h.state().state.window.clone() else {
        panic!("a window of its own");
    };
    assert!(h.state().changed);
    assert!(zoomed.end - zoomed.start < before.end - before.start);
    assert!((tick(&zoomed, &h) - under).abs() < 2.0);
    // The wheel zoomed time and left Y fitted.
    assert_eq!(h.state().state.y, Y::Fit);
}

/// A host's window wider than a finished recording, a minute over its 10 s, stays as the host set
/// it when the wheel zooms out: a zoom out never narrows, and grows no wider than the larger of
/// the window and the recording.
#[test]
fn a_notch_out_of_a_window_wider_than_the_recording_keeps_it() {
    let file = Capture::new(1000, 10_000, noisy).write();
    let wide = 10 * SECOND - 60 * SECOND..10 * SECOND;
    let (mut h, _gate) = showing(file, at(wide.clone()), true);
    wait(&mut h);
    notch_out(&mut h);
    assert_eq!(h.state().state.window, Window::At(wide));
}

/// Zoomed out from inside a recording, the window widens a notch at a time, inside the recording,
/// and stops at the whole of it.
#[test]
fn zoomed_out_from_inside_the_recording_the_window_stops_at_its_whole_extent() {
    let file = Capture::new(1000, 10_000, noisy).write();
    let (mut h, _gate) = showing(file, at(4 * SECOND..5 * SECOND), true);
    let extent = wait(&mut h).extent.clone().expect("the recording's extent");
    let mut width = SECOND;
    for _ in 0..40 {
        notch_out(&mut h);
        let Window::At(w) = h.state().state.window.clone() else {
            panic!("a window of its own");
        };
        assert!(w.end - w.start >= width, "narrowed to {w:?}");
        assert!(
            extent.start <= w.start && w.end <= extent.end,
            "{w:?} outside {extent:?}"
        );
        width = w.end - w.start;
    }
    assert_eq!(h.state().state.window, Window::At(extent));
}

#[test]
fn at_two_pixels_a_point_a_query_asks_a_column_a_pixel() {
    let window = 2 * SECOND..4 * SECOND;
    let gate = Arc::new(Gate::default());
    let mut h = harness_at(at(window.clone()), 2.0);
    h.state_mut().viewer = Some(gated(
        &h.ctx,
        Capture::new(1000, 20_000, noisy).write(),
        &gate,
        true,
    ));
    let a = answered(&mut h, window);
    let plot = plot(&h);
    let columns = viewer(&h).sent().unwrap().columns;
    assert_eq!(columns, (plot.width() * 2.0).round() as u32, "{plot:?}");
    assert_eq!(a.grid.count, 3 * columns as usize);
    let extent = a.extent.clone().unwrap();
    let blank = blank(&h, &extent);
    assert!(blank.is_empty(), "blank at {blank:?}");
}

/// A first draw: before the first answer lands, the graph draws the sketch, from the coarsest
/// levels the footer holds, over the whole extent, while the query waits on what it reads; then
/// the answer replaces it.
#[test]
fn a_first_frame_draws_the_sketch_while_the_query_reads() {
    let cap = fixture();
    let gate = Arc::new(Gate::default());
    // Opening reads the magic and the last 32 KiB, which hold the footer; nothing after.
    gate.pass(2);
    let mut h = harness(ViewState::default());
    h.state_mut().viewer = Some(gated(&h.ctx, cap.write(), &gate, true));
    // Dropped before the harness, so a failure lets the query thread's read through.
    let _opens = Opens(Arc::clone(&gate));
    for _ in 0..400 {
        h.step();
        if viewer(&h).sketches() > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    h.step();
    assert_eq!(viewer(&h).sketches(), 1);
    assert!(
        viewer(&h).answer().is_none(),
        "the query waits on its reads"
    );
    let extent = 0..cap.length();
    assert_eq!(drawn(&h).window, extent);
    assert_eq!(
        blank(&h, &extent),
        Vec::<f32>::new(),
        "the sketch covers the extent"
    );
    gate.open();
    let a = wait(&mut h);
    assert_eq!(a.window, extent);
    assert!(a.statistics.len() == 1, "the answer, not the sketch");
    assert_eq!(blank(&h, &extent), Vec::<f32>::new());
}

#[test]
fn the_trace_and_the_lanes_draw_at_the_palettes_line_weight() {
    // A flat stretch of the trace, its samples under a point apart so no dot draws, and DIO0's
    // lane, flat low: each the depth of its line's solid core, at two weights.
    let window = 2_100 * MS..2_900 * MS;
    let depths = |weight: f32| {
        let (mut h, _gate) = showing(fixture().write(), at(window.clone()), true);
        h.state_mut().palette.line_weight = weight;
        answered(&mut h, window.clone());
        let p = h.state().palette.clone();
        let depth = |clip: Rect| {
            let ys: Vec<f32> = vertices_of(&h, clip, p.trace.unwrap())
                .iter()
                .map(|v| v.y)
                .collect();
            ys.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                - ys.iter().copied().fold(f32::INFINITY, f32::min)
        };
        (depth(plot(&h)), depth(drawn(&h).layout.lanes[0]))
    };
    let (thin, thick) = (depths(1.0), depths(3.0));
    assert!(
        (thick.0 - thin.0 - 2.0).abs() < 0.01,
        "trace {thin:?} {thick:?}"
    );
    assert!(
        (thick.1 - thin.1 - 2.0).abs() < 0.01,
        "lane {thin:?} {thick:?}"
    );
}

#[test]
fn a_palette_from_the_hosts_theme_takes_its_colours_and_the_webs_opacities_and_weight() {
    for v in [egui::Visuals::light(), egui::Visuals::dark()] {
        let p = Palette::from_visuals(&v);
        let ink = v.text_color();
        assert_eq!((p.ink, p.ink_2), (ink, v.weak_text_color()));
        // The trace left to a recording's stored colour, else ink, on the theme's face.
        assert_eq!((p.trace, p.dark), (None, v.dark_mode));
        assert!(p.roles.is_empty());
        assert_eq!(p.surface, v.panel_fill);
        assert_eq!(p.wash, ink.gamma_multiply(0.12));
        assert_eq!(p.attention_ink, v.warn_fg_color);
        // The hair 22 % ink, the rest the panel: between the two, nearer the panel.
        for (h, (i, s)) in [p.hair.r(), p.hair.g(), p.hair.b()].into_iter().zip([
            (ink.r(), v.panel_fill.r()),
            (ink.g(), v.panel_fill.g()),
            (ink.b(), v.panel_fill.b()),
        ]) {
            let want = f32::from(i) * 0.22 + f32::from(s) * 0.78;
            assert!((f32::from(h) - want).abs() <= 0.5, "{h} against {want}");
        }
        assert_eq!(
            (p.pale, p.fill, p.shade, p.line_weight),
            (0.35, 1.0, 0.12, 1.5)
        );
    }
}

#[test]
fn a_lit_span_washes_the_plot_between_hairlines() {
    let (mut h, _gate) = showing(fixture().write(), ViewState::default(), true);
    wait(&mut h);
    let (wash, hair) = (h.state().palette.wash, h.state().palette.ink_2);
    let washes = |h: &Harness<'_, Host>| -> Vec<Rect> {
        (shapes(h).into_iter())
            .filter_map(|s| match s.shape {
                Shape::Rect(r) if r.fill == wash => Some(r.rect),
                _ => None,
            })
            .collect()
    };
    let upright = |h: &Harness<'_, Host>| -> Vec<f32> {
        (shapes(h).into_iter())
            .filter_map(|s| match s.shape {
                Shape::LineSegment { points, stroke }
                    if stroke.color == hair && points[0].x == points[1].x =>
                {
                    Some(points[0].x)
                }
                _ => None,
            })
            .collect()
    };
    let (before, lines) = (washes(&h), upright(&h));
    h.state_mut().lit = Some(SECOND..2 * SECOND);
    h.step();
    h.step();
    let after = washes(&h);
    assert_eq!(after.len(), before.len() + 1);
    let band = *after.iter().find(|r| !before.contains(r)).unwrap();
    let near = |x: f32, t: i64| (x - x_of(&h, t)).abs() <= 1.0;
    assert!(
        near(band.left(), SECOND) && near(band.right(), 2 * SECOND),
        "{band:?}"
    );
    let mut edges = upright(&h);
    for x in lines {
        let k = edges.iter().position(|&e| e == x).unwrap();
        edges.remove(k);
    }
    edges.sort_by(f32::total_cmp);
    assert_eq!(edges, [band.left(), band.right()]);
}

// Overlaid rows (ANNOTATIONS.md, "Overlays"), on the web's overlaid fixture.

const GREEN: Color32 = Color32::from_rgb(0, 200, 0);
const BLUE: Color32 = Color32::from_rgb(0, 0, 230);
const MAGENTA: Color32 = Color32::from_rgb(230, 0, 230);

/// The rails overlaid alone, each trace as `traces` gives it in the sidecar's terms, on a shared
/// scale.
fn rails(traces: &str) -> String {
    overlaid_sidecar(&format!(
        "[[overlay]]\nlabel = \"Rails\"\nscale = \"shared\"\ntraces = [{traces}]\n"
    ))
}

/// The x spans of the triangles of `colour` whose corners all are, in the meshes clipped to `clip`,
/// as `spans_of`, for any clip inside `clip`.
fn spans_in(h: &Harness<'_, Host>, clip: Rect, colour: Color32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for s in shapes(h) {
        let Shape::Mesh(mesh) = &s.shape else {
            continue;
        };
        if !clip.contains_rect(s.clip_rect) {
            continue;
        }
        for t in mesh.indices.as_chunks::<3>().0 {
            let v = t.map(|i| mesh.vertices[i as usize]);
            if v.iter().all(|v| v.color == colour) {
                let xs = v.map(|v| v.pos.x);
                out.push((
                    xs.iter().copied().fold(f32::INFINITY, f32::min),
                    xs.iter().copied().fold(f32::NEG_INFINITY, f32::max),
                ));
            }
        }
    }
    out
}

#[test]
fn an_overlays_shown_traces_take_one_row_where_the_earliest_of_them_is() {
    use crate::rows::Row;
    let sidecar = overlaid_sidecar(RAILS);
    let all = [V5, V3, V1, LOAD, POWER];
    let mut h = overlaid(Some(&sidecar), &all, 0..OVERLAID_LENGTH);
    let l = drawn(&h).layout;
    assert_eq!(l.order, [Row::Trace(0), Row::Trace(3), Row::Lane(0)]);
    let traces: Vec<_> = l.overlaid.iter().map(|o| o.traces.clone()).collect();
    assert_eq!(traces, [vec![(0, 0), (1, 1), (2, 2)], vec![(3, 0), (4, 1)]]);
    assert!(l.traces[0] == l.traces[1] && l.traces[0] == l.traces[2]);
    assert!(l.traces[3] == l.traces[4] && l.traces[0] != l.traces[3]);
    // In the host's order, at the place of the earliest of its traces there, named by its first.
    h.state_mut().order = vec![EN, V1, LOAD, V5, V3, POWER];
    h.step();
    assert_eq!(
        drawn(&h).layout.order,
        [Row::Lane(0), Row::Trace(0), Row::Trace(3)]
    );
    // Showing V3 and V1 of the rails, and I alone of the load's: one row of two, and I's own.
    h.state_mut().order = Vec::new();
    h.state_mut().traces = [V3, V1, LOAD].map(TraceState::new).into();
    h.step();
    let l = drawn(&h).layout;
    assert_eq!(l.order, [Row::Trace(0), Row::Trace(2), Row::Lane(0)]);
    assert_eq!(l.overlaid.len(), 1);
    assert_eq!(l.overlaid[0].traces, [(0, 1), (1, 2)]);
    // The host's choice of the declared ones: the load's alone, then none.
    let declared = viewer(&h).recording(|r| r.overlays().unwrap());
    h.state_mut().traces = all.map(TraceState::new).into();
    h.state_mut().overlays = Some(declared[1..].to_vec());
    h.step();
    let l = drawn(&h).layout;
    assert_eq!(l.order.len(), 5, "{:?}", l.order);
    assert_eq!(l.overlaid[0].traces, [(3, 0), (4, 1)]);
    h.state_mut().overlays = Some(Vec::new());
    h.step();
    let l = drawn(&h).layout;
    assert_eq!(l.order.len(), 6);
    assert!(l.overlaid.is_empty());
}

/// Escapement's pin (PARITY-REVIEW.md, item 6): one trace, on a recording whose sidecar overlays
/// its channel with another and gives it a colour and a dash, draws exactly as without the
/// declaration: `Graph::new`'s trace, and `Graph::traces`'s one with its own name, no key and no
/// stacked marks.
#[test]
fn one_trace_of_an_overlay_draws_as_a_channel_row_as_without_the_declaration() {
    let sidecar = overlaid_sidecar(
        "[[overlay]]\nscale = \"own\"\ntraces = [{ channel = \"V5\" }, \
         { channel = \"V3\", colour = \"#00c800\", dash = [2, 1] }]\n",
    );
    for named in [false, true] {
        let frame = |sidecar: Option<&str>| {
            let mut h = overlaid(sidecar, &[], 5_000..30_000);
            let host = h.state_mut();
            match named {
                true => host.traces = vec![TraceState::new(V3)],
                false => host.trace = Some(V3),
            }
            // Until the answer held was asked with V3, and nothing more is asked.
            stepped(&mut h, "V3's answer", |h| {
                let (held, asking) = viewer(h).held_asking();
                !asking && held.is_some_and(|x| x.request.channels.contains(&V3))
            });
            h.step();
            h.step();
            let layout = drawn(&h).layout;
            let traced = !vertices_of(&h, layout.traces[0], palette().trace.unwrap()).is_empty();
            (shapes(&h), layout, traced)
        };
        let (declared, layout, traced) = frame(Some(&sidecar));
        let (plain, ..) = frame(None);
        assert!(layout.overlaid.is_empty());
        assert!(traced, "named {named}: V3 drawn in the trace's colour");
        assert!(declared == plain, "named {named}: the frames differ");
    }
}

#[test]
fn an_overlaid_traces_colour_is_its_series_else_its_own_else_its_places() {
    let sidecar = rails(
        "{ channel = \"V5\" }, { channel = \"V3\", series = \"verge\" }, \
         { channel = \"V1\", colour = \"#00c800\" }",
    );
    let mut h = overlaid(Some(&sidecar), &[V5, V3, V1], 0..OVERLAID_LENGTH);
    h.state_mut().palette.series.insert("verge".into(), MAGENTA);
    h.step();
    let row = drawn(&h).layout.traces[0];
    let p = palette();
    for (colour, what) in [
        (p.trace.unwrap(), "the first in the trace's colour"),
        (MAGENTA, "the series' colour"),
        (GREEN, "its own colour"),
    ] {
        assert!(!vertices_of(&h, row, colour).is_empty(), "{what}");
    }
    assert!(vertices_of(&h, row, p.ink_2).is_empty());
    // With no colour for its series the second takes its place's: the second ink.
    h.state_mut().palette.series.clear();
    h.step();
    assert!(vertices_of(&h, row, MAGENTA).is_empty());
    assert!(!vertices_of(&h, row, p.ink_2).is_empty());
}

#[test]
fn an_overlaid_rows_traces_draw_the_later_over_the_earlier() {
    let sidecar = rails(
        "{ channel = \"V5\", colour = \"#0000e6\" }, { channel = \"V3\", colour = \"#00c800\" }, \
         { channel = \"V1\", colour = \"#e600e6\" }",
    );
    // The host's traces in another order: the sidecar's list sets the order they draw in.
    let h = overlaid(Some(&sidecar), &[V1, V5, V3], 0..OVERLAID_LENGTH);
    let row = drawn(&h).layout.traces[0];
    let first = |colour: Color32| {
        shapes(&h).iter().position(|s| match &s.shape {
            Shape::Mesh(m) => s.clip_rect == row && m.vertices.iter().any(|v| v.color == colour),
            _ => false,
        })
    };
    let at = [BLUE, GREEN, MAGENTA].map(|c| first(c).expect("each trace drawn"));
    assert!(at[0] < at[1] && at[1] < at[2], "{at:?}");
}

/// The dash runs from `left`, each `(from, to)` along x, of `pattern` within `left` to `right`.
fn runs_of(left: f32, right: f32, pattern: &[f32]) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    let (mut x, mut k) = (left, 0);
    while x < right {
        if k % 2 == 0 {
            out.push((x, (x + pattern[k]).min(right)));
        }
        x += pattern[k];
        k = (k + 1) % pattern.len();
    }
    out
}

/// Whether span `(a, b)` lies inside one of `runs`, give or take a hundredth.
fn inside_runs(runs: &[(f32, f32)], (a, b): (f32, f32)) -> bool {
    runs.iter().any(|r| a >= r.0 - 0.01 && b <= r.1 + 0.01)
}

#[test]
fn an_overlaid_traces_dash_is_its_places_and_cuts_its_bands_along_x_from_the_rows_start() {
    let sidecar = rails(
        "{ channel = \"V5\", colour = \"#0000e6\" }, { channel = \"V3\", colour = \"#00c800\" }, \
         { channel = \"V1\", colour = \"#e600e6\" }",
    );
    // The load's row too, so the rails' is short enough that their ripple, 8 mV, stays under the
    // line's width: their columns are flat but where the load comes on and goes off.
    for host_dash in [None, Some(vec![4.0, 4.0])] {
        let mut h = overlaid(
            Some(&sidecar),
            &[V5, V3, V1, LOAD, POWER],
            0..OVERLAID_LENGTH,
        );
        if let Some(d) = &host_dash {
            h.state_mut()
                .palette
                .dashes
                .insert("--dash-overlay-2".into(), d.clone());
            h.step();
        }
        let s = drawn(&h);
        let row = s.layout.traces[0];
        // The second's pattern, in points at the palette's line weight of 1: the view's, 6 2 6 6
        // at a 2 point line, or the host's.
        let pattern: Vec<f32> = match &host_dash {
            None => vec![3.0, 1.0, 3.0, 3.0],
            Some(d) => d.iter().map(|x| x / 2.0).collect(),
        };
        let runs = runs_of(row.left(), row.right(), &pattern);
        // Away from the steps where the load comes on and goes off, which draw whole.
        let x = |t: i64| x_of(&h, t);
        let steps = [x(LOAD_ON.0), x(LOAD_ON.1)];
        let flat = |&(a, b): &(f32, f32)| steps.iter().all(|&e| b < e - 4.0 || a > e + 4.0);
        let fill = GREEN.gamma_multiply(palette().fill);
        for colour in [GREEN, fill] {
            let spans: Vec<_> = spans_in(&h, row, colour).into_iter().filter(flat).collect();
            assert!(spans.len() > 20, "{host_dash:?}: {spans:?}");
            let out: Vec<_> = spans.iter().filter(|s| !inside_runs(&runs, **s)).collect();
            assert!(out.is_empty(), "{host_dash:?}: {out:?} past the dashes");
        }
        // The first draws solid: its band draws in the second's gaps.
        let gaps: Vec<(f32, f32)> = runs
            .windows(2)
            .map(|w| (w[0].1, w[1].0))
            .filter(flat)
            .collect();
        let solid = spans_in(&h, row, BLUE.gamma_multiply(palette().fill));
        let filled = (gaps.iter())
            .filter(|g| solid.iter().any(|s| s.0 < g.1 - 0.01 && s.1 > g.0 + 0.01))
            .count();
        assert!(
            filled * 10 >= gaps.len() * 9,
            "{host_dash:?}: {filled} of {}",
            gaps.len()
        );
    }
}

#[test]
fn a_dashed_bands_steep_column_draws_whole_in_a_gap_of_its_dash() {
    let sidecar = rails(
        "{ channel = \"V5\", colour = \"#0000e6\" }, { channel = \"V3\", colour = \"#00c800\" }, \
         { channel = \"V1\", colour = \"#e600e6\" }",
    );
    // The load's row too, so the rails' columns are flat but at the load's steps.
    let mut h = overlaid(Some(&sidecar), &[V5, V3, V1, LOAD, POWER], 0..30_000);
    let row = drawn(&h).layout.traces[0];
    // V3's pattern 3 1 3 3 points from where its band starts: the row's left, in a window that
    // starts after the data does. Its last gap is 7 to 10 into a period. A window 30,000 ticks
    // wide that puts the step at 10,000 halfway along such a gap, 8.5 in.
    let per = 30_000.0 / f64::from(row.width());
    let start = (10_000.0 - (8.5 + 10.0 * 20.0) * per).round() as i64;
    assert!(start > 0);
    h.state_mut().state.window = crate::Window::At(start..start + 30_000);
    answered(&mut h, start..start + 30_000);
    let step = x_of(&h, LOAD_ON.0);
    let into = (step - row.left()).rem_euclid(10.0);
    assert!((7.5..9.5).contains(&into), "the step {into} into a period");
    let near = |x: f32| move |s: &(f32, f32)| s.1 > x - 0.5 && s.0 < x + 0.5;
    let green = spans_in(&h, row, GREEN);
    assert!(
        green.iter().any(near(step)),
        "the step in a gap of the dash"
    );
    // The same gap a few periods either side, flat, is empty.
    for k in [-3.0, -2.0, 2.0, 3.0] {
        assert!(
            !green.iter().any(near(step + 10.0 * k)),
            "a gap {k} periods off"
        );
    }
}

#[test]
fn a_dashed_traces_line_through_samples_dashes_along_it_beside_the_strips_cut_bands() {
    // V first, which the strip draws, and dashed by the sidecar: 2 line widths on, 4 off.
    let body = "[[overlay]]\nscale = \"own\"\n\
                traces = [{ channel = \"V\", dash = [2, 4] }, { channel = \"I\" }]\n";
    let window = 5 * SECOND..5 * SECOND + 200 * MS;
    let (mut h, gate) = showing(bundled(&fixture(), "1.2", body), at(window.clone()), false);
    let _opens = Opens(Arc::clone(&gate));
    h.state_mut().traces = [0, I].map(TraceState::new).into();
    let a = answered(&mut h, window);
    let Drawn::Analog {
        samples: Some(_), ..
    } = &a.channels[0]
    else {
        panic!("single samples");
    };
    // The answer holds samples a window's width either side of it. With its reads held, a window
    // past that on both sides draws the strip's bands, the samples' line, and the strip's bands
    // again, all in V's one row; the samples too many across it for dots.
    gate.close();
    let held = (5 * SECOND - 200 * MS, 5 * SECOND + 400 * MS);
    h.state_mut().state.window = Window::At(4 * SECOND..6 * SECOND);
    for _ in 0..3 {
        h.step();
    }
    let row = drawn(&h).layout.traces[0];
    let p = palette();
    let (from, to) = (x_of(&h, held.0), x_of(&h, held.1));
    let runs = |colour: Color32, keep: &dyn Fn(&(f32, f32)) -> bool| {
        let mut spans: Vec<(f32, f32)> =
            spans_in(&h, row, colour).into_iter().filter(keep).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut runs: Vec<(f32, f32)> = Vec::new();
        for s in spans {
            match runs.last_mut() {
                Some(r) if s.0 <= r.1 + 0.5 => r.1 = r.1.max(s.1),
                _ => runs.push(s),
            }
        }
        runs
    };
    let trace = p.trace.unwrap();
    let line = runs(trace, &|s| s.0 > from + 2.0 && s.1 < to - 2.0);
    assert!(
        line.len() > 10,
        "the line in {} dashes: {line:?}",
        line.len()
    );
    // The strip's bands, fill and edges, cut along x either side.
    for colour in [trace, trace.gamma_multiply(p.fill)] {
        let (before, after) = (runs(colour, &|s| s.1 < from), runs(colour, &|s| s.0 > to));
        assert!(
            before.len() > 10 && after.len() > 10,
            "{colour:?} in {} runs before, {} after",
            before.len(),
            after.len()
        );
    }
}

#[test]
fn an_overlaid_row_shades_where_any_of_its_traces_lost_data_once() {
    let mut capture = fixture();
    capture.lost = std::iter::once(2000..2100).collect();
    let body =
        "[[overlay]]\nscale = \"own\"\ntraces = [{ channel = \"V\" }, { channel = \"I\" }]\n";
    let (mut h, gate) = showing(bundled(&capture, "1.2", body), at(0..10 * SECOND), true);
    gate.open();
    h.state_mut().traces = [0, I].map(TraceState::new).into();
    wait(&mut h);
    h.step();
    let row = drawn(&h).layout.traces[0];
    let p = palette();
    let shaded = rects_of(&h, row, shade(&p));
    assert_eq!(shaded.len(), 1, "{shaded:?}");
    let (a, b) = (x_of(&h, 2 * SECOND), x_of(&h, 2 * SECOND + 100 * MS));
    assert!((shaded[0].left() - a).abs() < 1.0 && (shaded[0].right() - b).abs() < 1.0);
}

#[test]
fn an_overlaid_rows_names_column_holds_its_label_its_key_and_its_marks_apart() {
    let sidecar = overlaid_sidecar(RAILS);
    let mut h = overlaid(
        Some(&sidecar),
        &[V5, V3, V1, LOAD, POWER],
        0..OVERLAID_LENGTH,
    );
    // At a line weight of 2 the second's pattern, 10 line widths a period, is 20 points long:
    // longer than the key's least, 18. The others' are 18.
    h.state_mut().palette.line_weight = 2.0;
    h.step();
    let l = drawn(&h).layout;
    let (rails, load) = (l.traces[0], l.traces[3]);
    let in_row = |row: Rect| {
        let gutter = Rect::from_x_y_ranges(l.gutter.x_range(), row.y_range());
        let mut t: Vec<(String, Rect)> = texts(&h)
            .into_iter()
            .filter(|(_, r)| gutter.contains_rect(*r))
            .collect();
        t.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
        t
    };
    fn words(t: &[(String, Rect)]) -> Vec<&str> {
        t.iter().map(|(w, _)| w.as_str()).collect()
    }
    let left = l.gutter.left() + 6.0;
    // The label and a line a trace at the left, its name after its swatch.
    let r = in_row(rails);
    let key: Vec<_> = r
        .iter()
        .filter(|(_, rect)| rect.left() < l.gutter.center().x)
        .cloned()
        .collect();
    assert_eq!(words(&key), ["Rails", "V5", "V3", "V1"]);
    assert!((key[0].1.left() - left).abs() < 0.5);
    for ((_, rect), swatch) in key[1..].iter().zip([18.0, 20.0, 18.0]) {
        let at = left + swatch + crate::layout::KEY_GAP;
        assert!(
            (rect.left() - at).abs() < 0.5,
            "{rect:?} after a swatch {swatch} long"
        );
    }
    // Under the shared scale its marks, two, at the right, clear of the key.
    let marks: Vec<_> = r
        .iter()
        .filter(|(_, rect)| rect.left() >= l.gutter.center().x)
        .collect();
    assert_eq!(marks.len(), 2, "{r:?}");
    let key_right = key.iter().map(|(_, r)| r.right()).fold(0.0, f32::max);
    assert!(
        marks
            .iter()
            .all(|(_, m)| m.left() >= key_right + crate::layout::MARKS_GAP - 0.5)
    );
    // Each its own: the load's two marks a trace, stacked from the row's top and foot, I's
    // outermost, a swatch before each.
    let r = in_row(load);
    let marks: Vec<_> = r
        .iter()
        .filter(|(_, rect)| rect.left() >= l.gutter.center().x)
        .collect();
    assert_eq!(marks.len(), 4, "{r:?}");
    let line = l.figure_row;
    assert!((marks[0].1.top() - (load.top() + 1.0)).abs() < 0.5);
    assert!((marks[1].1.top() - (load.top() + 1.0 + line)).abs() < 0.5);
    assert!((marks[3].1.bottom() - (load.bottom() - 1.0)).abs() < 0.5);
    assert!((marks[2].1.bottom() - (load.bottom() - 1.0 - line)).abs() < 0.5);
    let key: Vec<_> = r
        .iter()
        .filter(|(_, rect)| rect.left() < l.gutter.center().x)
        .collect();
    assert_eq!(
        words(&key.iter().map(|x| (*x).clone()).collect::<Vec<_>>()),
        ["I / P", "I", "P"]
    );
    let swatches = (shapes(&h).iter())
        .filter_map(|s| match &s.shape {
            Shape::Path(p) => Some(p.points.clone()),
            _ => None,
        })
        .filter(|p| p.len() == 2 && p[0].y == p[1].y && load.y_range().contains(p[0].y))
        .filter(|p| p[0].x > key_right)
        .count();
    assert!(swatches >= 4, "{swatches} swatches beside the load's marks");
}

#[test]
fn an_overlaid_row_set_short_is_as_tall_as_its_names_column_needs() {
    let sidecar = overlaid_sidecar(RAILS);
    let mut h = overlaid(
        Some(&sidecar),
        &[V5, V3, V1, LOAD, POWER],
        0..OVERLAID_LENGTH,
    );
    let host = h.state_mut();
    host.state
        .overlay_heights
        .extend([(V5, 40.0), (LOAD, 1000.0)]);
    h.step();
    let l = drawn(&h).layout;
    // The label and three keys, or two marks.
    let need = (4.0 * l.label_row).max(2.0 * l.figure_row) + 12.0;
    assert!(need.ceil() > 40.0);
    assert!(
        (l.traces[0].height() - need.ceil()).abs() < 0.01,
        "{} against {}",
        l.traces[0].height(),
        need.ceil()
    );
}

#[test]
fn an_overlaid_rows_height_is_kept_by_its_overlay_whichever_of_its_traces_show() {
    use egui_kittest::kittest::Queryable;
    let sidecar = overlaid_sidecar(RAILS);
    let mut h = overlaid(
        Some(&sidecar),
        &[V5, V3, V1, LOAD, POWER],
        0..OVERLAID_LENGTH,
    );
    h.get_by_label("Height of Rails").focus();
    h.step();
    h.key_press(egui::Key::ArrowDown);
    h.step();
    h.step();
    let state = &h.state().state;
    assert!(state.heights.is_empty(), "{:?}", state.heights);
    assert_eq!(
        state.overlay_heights.keys().copied().collect::<Vec<_>>(),
        [V5, LOAD]
    );
    let set = drawn(&h).layout.traces[0].height();
    // V3 and V1 alone of the rails: the row keeps its height, and its handle keeps it where it
    // did. In a graph of a fixed height an unset row takes what the set ones leave, so the keys
    // tell where it is kept.
    h.state_mut().traces = [V3, V1, LOAD, POWER].map(TraceState::new).into();
    h.step();
    h.step();
    assert!((drawn(&h).layout.traces[0].height() - set).abs() < 0.01);
    h.get_by_label("Height of Rails").focus();
    h.step();
    h.key_press(egui::Key::ArrowDown);
    h.step();
    h.step();
    let state = &h.state().state;
    assert_eq!(
        state.overlay_heights.keys().copied().collect::<Vec<_>>(),
        [V5, LOAD]
    );
    assert!((drawn(&h).layout.traces[0].height() - set - 4.0).abs() < 0.01);
}

#[test]
fn an_overlaid_rows_traces_share_a_scale_or_each_take_their_own() {
    let sidecar = overlaid_sidecar(RAILS);
    let mut h = overlaid(
        Some(&sidecar),
        &[V5, V3, V1, LOAD, POWER],
        0..OVERLAID_LENGTH,
    );
    let s = drawn(&h);
    let y = |s: &Shown, c: usize| s.traces.iter().find(|(t, _)| *t == c).unwrap().1;
    // The rails share the fit over them all, from V1's lowest to V5's highest.
    let rails = y(&s, V5);
    assert!(y(&s, V3) == rails && y(&s, V1) == rails);
    assert!(rails.0 < 1.78 && rails.1 > 5.008, "{rails:?}");
    // The load's each fit their own.
    assert!(y(&s, LOAD) != y(&s, POWER));
    assert!(y(&s, LOAD).1 < 1.0 && y(&s, POWER).1 < 1.0);
    // A range fixed on one of the rails holds for all: the first fixed in the list.
    h.state_mut().traces[1].y = Y::Fixed {
        low: 3.0,
        high: 3.5,
    };
    h.step();
    let s = drawn(&h);
    assert!([V5, V3, V1].iter().all(|&c| y(&s, c) == (3.0, 3.5)));
    h.state_mut().traces[0].y = Y::Fixed {
        low: 4.0,
        high: 6.0,
    };
    h.step();
    let s = drawn(&h);
    assert!([V5, V3, V1].iter().all(|&c| y(&s, c) == (4.0, 6.0)));
}

#[test]
fn an_overlaid_rows_scale_names_its_traces() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let sidecar = overlaid_sidecar(RAILS);
    let h = overlaid(
        Some(&sidecar),
        &[V5, V3, V1, LOAD, POWER],
        0..OVERLAID_LENGTH,
    );
    let said: Vec<String> = (h.query_all_by_label_contains("Scale of "))
        .filter_map(|n| n.accesskit_node().label())
        .collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(
        said[0].starts_with("Scale of Rails (V5, V3, V1), "),
        "{said:?}"
    );
    assert!(said[1].starts_with("Scale of I / P, I "), "{said:?}");
    assert!(said[1].contains(", P "), "{said:?}");
}

/// The mark labels painted in the names column, top to bottom: texts in a unit, left of the plot.
pub(super) fn mark_texts(h: &Harness<'_, Host>, unit: &str) -> Vec<String> {
    let left = plot(h).left();
    let mut marks: Vec<(String, Rect)> = (texts(h).into_iter())
        .filter(|(t, r)| r.right() <= left && t.contains('\u{a0}') && t.ends_with(unit))
        .collect();
    marks.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    marks.into_iter().map(|(t, _)| t).collect()
}

/// A set range's marks never carry a digit the channel doesn't: I holds 1.5 µA, read to the
/// nanoamp. Set 4 nA wide, a tenth of it is finer than a nanoamp, so the marks step by 1 nA; 1 nA
/// wide and off its steps, one nanoamp falls inside and one mark draws; half a nanoamp between two,
/// none.
#[test]
fn a_set_ranges_marks_keep_to_the_channels_digits_one_or_none_where_the_steps_are_wide() {
    let marks = |low: f64, high: f64| {
        let (mut h, _gate) = showing(
            Capture::new(1000, 10_000, |_| 1500).write(),
            at(SECOND..2 * SECOND),
            true,
        );
        h.state_mut().state.y = Y::Fixed { low, high };
        wait(&mut h);
        mark_texts(&h, "A")
    };
    assert_eq!(marks(1.5e-6, 1.504e-6), ["1.504\u{a0}µA", "1.500\u{a0}µA"]);
    assert_eq!(marks(1.5003e-6, 1.5013e-6), ["1.501\u{a0}µA"]);
    assert_eq!(marks(1.5003e-6, 1.5008e-6), Vec::<String>::new());
}

/// A mark's label keeps off the channel's name, which sits in the row's middle, wherever in the
/// row the mark falls: 1.501 µA, the one mark in a range 1 nA wide, from its top to its foot.
#[test]
fn a_marks_label_keeps_off_the_channels_name() {
    let recording = Capture::new(1000, 10_000, |_| 1500).write();
    let (mut h, _gate) = showing(recording, at(SECOND..2 * SECOND), true);
    h.state_mut().traces = vec![TraceState::new(I)];
    for tenth in 1..10 {
        let low = 1.501e-6 - 1e-10 * f64::from(tenth);
        h.state_mut().traces[0].y = Y::Fixed {
            low,
            high: low + 1e-9,
        };
        wait(&mut h);
        h.step();
        let left = plot(&h).left();
        let label = |want: &str| {
            let found = texts(&h)
                .into_iter()
                .find(|(t, r)| t == want && r.right() <= left);
            found
                .unwrap_or_else(|| panic!("no {want} at {tenth} tenths"))
                .1
        };
        let (name, mark) = (label("I"), label("1.501\u{a0}µA"));
        assert!(
            mark.bottom() <= name.top() + 0.5 || mark.top() >= name.bottom() - 0.5,
            "{mark:?} over {name:?} at {tenth} tenths"
        );
    }
}

/// An overlaid trace's own scale labels its set range's ends to its channel's digits: I, read to
/// a tenth of a milliamp, set 0.1 mA wide, labels 100.1 mA and 100.0 mA, not to the hundredth a
/// place finer than its marks would give.
#[test]
fn an_own_scales_ends_keep_to_the_channels_digits() {
    let sidecar = overlaid_sidecar(RAILS);
    let mut h = overlaid(
        Some(&sidecar),
        &[V5, V3, V1, LOAD, POWER],
        0..OVERLAID_LENGTH,
    );
    h.state_mut().traces[3].y = Y::Fixed {
        low: 0.10003,
        high: 0.10013,
    };
    h.step();
    let load = mark_texts(&h, "mA");
    assert_eq!(load, ["100.1\u{a0}mA", "100.0\u{a0}mA"]);
}

/// A shared scale set narrow marks by the finest resolution among its traces, and its name says
/// the one value where its marks meet: the rails, read to the millivolt, set 1 mV wide off their
/// steps, mark 1.001 V once.
#[test]
fn a_shared_scale_set_narrow_marks_one_value_and_says_it_once() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let sidecar = overlaid_sidecar(RAILS);
    let mut h = overlaid(
        Some(&sidecar),
        &[V5, V3, V1, LOAD, POWER],
        0..OVERLAID_LENGTH,
    );
    h.state_mut().traces[0].y = Y::Fixed {
        low: 1.0003,
        high: 1.0013,
    };
    h.step();
    assert_eq!(mark_texts(&h, "V"), ["1.001\u{a0}V"]);
    let said: Vec<String> = (h.query_all_by_label_contains("Scale of Rails"))
        .filter_map(|n| n.accesskit_node().label())
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with("Scale of Rails (V5, V3, V1), 1.001\u{a0}V."),
        "{said:?}"
    );
}

/// A recording of one analog channel, A, in V at 1 MHz: `values` a sample every 10 ticks from
/// tick 0, stored as f32 so a sample can be NaN; 10 ticks past the last.
fn analog_f32(values: &[f32]) -> Arc<[u8]> {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let kind = DeclaredKind::analog("V".into(), Ratio::integer(10).unwrap(), AnalogCoding::F32);
    let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
    let d = Declaration::new(
        timebase,
        vec![DeclaredChannel::new("A".into(), kind)],
        vec![source],
    );
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    w.run(0, 0, 0).unwrap();
    for &v in values {
        w.sample(0, v).unwrap();
    }
    let length = 10 * values.len() as i64;
    let mut file = w.take_output();
    file.extend(w.finish(length, &[], Finish::default()).unwrap().tail);
    Arc::from(file)
}

/// The least and greatest y of the trace's triangles that reach across x.
fn trace_ys_across(h: &Harness<'_, Host>, x: f32) -> Option<(f32, f32)> {
    let colour = palette().trace.unwrap();
    let mut out: Option<(f32, f32)> = None;
    for s in shapes(h) {
        let Shape::Mesh(mesh) = &s.shape else {
            continue;
        };
        for t in mesh.indices.as_chunks::<3>().0 {
            let v = t.map(|i| mesh.vertices[i as usize]);
            let (lo, hi) = (v.iter().map(|v| v.pos.x))
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), x| {
                    (a.min(x), b.max(x))
                });
            if v.iter().all(|v| v.color == colour) && lo <= x && x <= hi {
                let ys = v.map(|v| v.pos.y);
                let (a, b) = (
                    ys.iter().copied().fold(f32::INFINITY, f32::min),
                    ys.iter().copied().fold(f32::NEG_INFINITY, f32::max),
                );
                out = Some(out.map_or((a, b), |(p, q)| (p.min(a), q.max(b))));
            }
        }
    }
    out
}

/// An analog trace's line runs straight from one sample to the next, and leaves a gap at a NaN
/// sample: none of it crosses the time from the sample before a NaN to the one after.
#[test]
fn an_analog_line_runs_straight_between_samples_and_breaks_at_nan() {
    let values = [0.0, 4.0, 0.0, 4.0, f32::NAN, 4.0, 0.0, 4.0, 0.0, 4.0];
    let h = overlaid_in(analog_f32(&values), None, &[0], &[], 0..100);
    let colour = palette().trace.unwrap();
    let all = vertices_of(&h, plot(&h), colour);
    let span = (all.iter().map(|p| p.y)).fold(f32::NEG_INFINITY, f32::max)
        - (all.iter().map(|p| p.y)).fold(f32::INFINITY, f32::min);
    // Halfway from 0 V at tick 0 to 4 V at tick 10 the line is at 2 V: across that x it spans most
    // of the rise. A held step would be flat there, a line's width tall.
    let (lo, hi) = trace_ys_across(&h, x_of(&h, 5)).expect("the line at tick 5");
    assert!(hi - lo > 0.5 * span, "{lo}..{hi} of a {span} rise");
    // 4 V at tick 30, NaN at 40, 4 V at 50: nothing between, past the dots on the two.
    let (a, b) = (x_of(&h, 30) + 4.0, x_of(&h, 50) - 4.0);
    assert!(
        !crossed(&h, plot(&h), colour, a, b),
        "the line crosses {a}..{b}"
    );
}

/// A trace's fit takes what its line draws over the window: the samples in it, ends included, and
/// its value where it crosses either end. The view core's fit and the graph's own agree.
#[test]
fn a_traces_fit_takes_what_its_line_draws_over_the_window() {
    // k volts at tick 10 k.
    let values: Vec<f32> = (0..20).map(|k| k as f32).collect();
    for (window, want) in [(95..130, (9.5, 13.0)), (95..125, (9.5, 12.5))] {
        let mut h = overlaid_in(analog_f32(&values), None, &[0], &[], window.clone());
        let a = answered(&mut h, window.clone());
        let Drawn::Analog { fit, .. } = &a.channels[0] else {
            panic!("analog");
        };
        assert_eq!(*fit, Some(want), "the answer's over {window:?}");
        assert_eq!(
            drawn(&h).traces[0].1,
            fitted(want, false),
            "drawn over {window:?}"
        );
    }
}
