//! The keys a focused plot takes, as the web view's: the arrows and + − move and zoom the window,
//! eased as `motion` says unless the graph's frames are slow; Home shows the whole recording; Enter
//! places the cursors; and a hint names them when the keyboard brings the focus.

use std::ops::Range;

use egui::{Key, Modifiers, Pos2, vec2};
use egui_kittest::kittest::Queryable as _;

use super::*;
use crate::{Cursors, TraceState, Window, Y};

const SHOWN: Range<i64> = 5 * SECOND..10 * SECOND;
const SPAN: i64 = SHOWN.end - SHOWN.start;

fn at(window: Range<i64>) -> ViewState {
    ViewState {
        window: Window::At(window),
        ..ViewState::default()
    }
}

/// The fixture's I trace over `SHOWN`, with `motion`, drawn once its answer is in.
fn shown(motion: bool) -> (Harness<'static, Host>, std::sync::Arc<Gate>) {
    let (mut h, gate) = showing(fixture().write(), at(SHOWN), true);
    h.state_mut().motion = motion;
    wait(&mut h);
    (h, gate)
}

/// The host's window, one of its own.
fn window(h: &Harness<'_, Host>) -> Range<i64> {
    match h.state().state.window.clone() {
        Window::At(w) => w,
        w => panic!("a window of its own, not {w:?}"),
    }
}

/// The plot given the focus through AccessKit, as a screen reader or Tab gives it.
fn focus_plot(h: &mut Harness<'_, Host>) {
    h.get_by_label_contains("Plot.").focus();
    h.step();
    h.step();
}

fn key(h: &mut Harness<'_, Host>, modifiers: Modifiers, key: Key) {
    h.key_press_modifiers(modifiers, key);
    h.step();
}

/// The words of the hint painted over the rows, if one is.
fn hint(h: &Harness<'_, Host>) -> Option<String> {
    texts(h)
        .into_iter()
        .map(|(t, _)| t)
        .find(|t| t.starts_with("← → pan") || t.starts_with("No decoded item"))
}

/// The windows drawn over the next `frames` frames.
fn drawn_over(h: &mut Harness<'_, Host>, frames: usize) -> Vec<Range<i64>> {
    (0..frames)
        .map(|_| {
            h.step();
            drawn(h).window
        })
        .collect()
}

/// → moves the host's window an eighth of its span at once, and the window drawn glides there over
/// the frames after; Shift and ← move it back half its span. Held down, as the key's repeats come,
/// the window glides on from where it was going, never back.
#[test]
fn the_arrows_glide_the_window_an_eighth_or_half_of_its_span_with_shift() {
    let (mut h, _gate) = shown(true);
    focus_plot(&mut h);
    key(&mut h, Modifiers::NONE, Key::ArrowRight);
    let eighth = SPAN / 8;
    assert_eq!(window(&h), SHOWN.start + eighth..SHOWN.end + eighth);
    assert!(h.state().changed);
    let glide = drawn_over(&mut h, 12);
    assert!(
        glide[0].start > SHOWN.start && glide[0].start < SHOWN.start + eighth,
        "eased: {:?}",
        glide[0]
    );
    assert_eq!(glide.last(), Some(&window(&h)));
    key(&mut h, Modifiers::SHIFT, Key::ArrowLeft);
    let back = SHOWN.start + eighth - SPAN / 2;
    assert_eq!(window(&h), back..back + SPAN);
    // Held: a press and its repeats, a frame apart.
    let from = window(&h);
    drawn_over(&mut h, 12);
    let mut starts = vec![drawn(&h).window.start];
    for repeat in [false, true, true] {
        h.event(egui::Event::Key {
            key: Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: Modifiers::NONE,
        });
        starts.extend(drawn_over(&mut h, 2).iter().map(|w| w.start));
    }
    starts.extend(drawn_over(&mut h, 12).iter().map(|w| w.start));
    assert_eq!(window(&h).start, from.start + 3 * eighth);
    assert!(starts.windows(2).all(|p| p[1] >= p[0]), "{starts:?}");
    assert_eq!(starts.last(), Some(&(from.start + 3 * eighth)));
}

/// The arrows keep a window that fits in the recording inside it.
#[test]
fn the_arrows_hold_the_window_inside_the_recording() {
    let (mut h, _gate) = shown(false);
    let end = fixture().length();
    h.state_mut().state.window = Window::At(end - SPAN - SPAN / 16..end - SPAN / 16);
    h.step();
    focus_plot(&mut h);
    key(&mut h, Modifiers::NONE, Key::ArrowRight);
    assert_eq!(window(&h), end - SPAN..end);
}

/// ↑, + and = zoom in by 1.6 about the window's middle, ↓ and − back out, each eased as a wheel's
/// zoom step is.
#[test]
fn up_and_down_plus_and_minus_are_zoom_steps_about_the_middle() {
    let (mut h, _gate) = shown(true);
    focus_plot(&mut h);
    let middle = |w: &Range<i64>| (w.start + w.end) as f64 / 2.0;
    let width = |w: &Range<i64>| (w.end - w.start) as f64;
    for (zoom, by) in [
        (Key::ArrowUp, 1.6),
        (Key::ArrowDown, 1.0 / 1.6),
        (Key::Plus, 1.6),
        (Key::Minus, 1.0 / 1.6),
        (Key::Equals, 1.6),
    ] {
        let before = window(&h);
        key(&mut h, Modifiers::NONE, zoom);
        let after = window(&h);
        let ratio = width(&before) / width(&after);
        assert!((ratio / by - 1.0).abs() < 1e-6, "{zoom:?}: in by {ratio}");
        assert!(
            (middle(&after) - middle(&before)).abs() <= 1.0,
            "{zoom:?}: {after:?}"
        );
        let eased = drawn_over(&mut h, 12);
        assert_ne!(eased[0], after, "{zoom:?} eases");
        assert_eq!(eased.last(), Some(&after));
    }
}

/// With `motion` off, a key's step jumps; and so it does while the graph's last three frames each
/// took longer than a frame at 60 Hz, though not where they took a little less.
#[test]
fn a_key_step_jumps_with_motion_off_or_while_the_graphs_frames_are_slow() {
    let (mut h, _gate) = shown(false);
    focus_plot(&mut h);
    key(&mut h, Modifiers::NONE, Key::ArrowUp);
    assert_eq!(drawn(&h).window, window(&h), "motion off");

    for (cost, jumps) in [(0.016, false), (0.017, true)] {
        let (mut h, _gate) = shown(true);
        crate::graph::FRAME_COST.with(|c| c.set(cost));
        focus_plot(&mut h);
        h.run_steps(3);
        key(&mut h, Modifiers::NONE, Key::ArrowUp);
        h.step();
        crate::graph::FRAME_COST.with(|c| c.set(0.0));
        assert_eq!(drawn(&h).window == window(&h), jumps, "frames of {cost} s");
    }
}

/// Home on the focused plot shows the whole recording, followed, and each trace's channel's whole
/// range: the fixture's I, 0.35 mA to 3 mA, out to round steps, 0 to 3 mA.
#[test]
fn home_on_the_focused_plot_shows_the_whole_recording_and_each_traces_whole_range() {
    let (mut h, _gate) = shown(false);
    focus_plot(&mut h);
    key(&mut h, Modifiers::NONE, Key::Home);
    assert_eq!(h.state().state.window, Window::Follow { span: i64::MAX });
    let Y::Fixed { low, high } = h.state().state.y else {
        panic!("the whole range, not {:?}", h.state().state.y);
    };
    assert!(
        low.abs() < 1e-12 && (high - 3e-3).abs() < 1e-12,
        "{low}..{high}"
    );
}

/// Home's whole range is never finer than the channel's resolution: an I that holds 1.5 µA, read
/// to the nanoamp, has no spread without zero. A thousandth of its value, 1.5 nA, stands in, and a
/// quarter of that is finer than the resolution, so the range is one step of it: 1.5 µA to
/// 1.501 µA.
#[test]
fn homes_whole_range_is_never_finer_than_the_resolution() {
    let (mut h, _gate) = showing(
        Capture::new(1000, 10_000, |_| 1500).write(),
        at(SHOWN),
        true,
    );
    h.state_mut().include_zero = false;
    wait(&mut h);
    focus_plot(&mut h);
    key(&mut h, Modifiers::NONE, Key::Home);
    let Y::Fixed { low, high } = h.state().state.y else {
        panic!("the whole range, not {:?}", h.state().state.y);
    };
    assert!(
        (low - 1.5e-6).abs() < 1e-15 && (high - 1.501e-6).abs() < 1e-15,
        "{low}..{high}"
    );
}

/// Home's whole range is marked at its edges, to the place it was rounded to, as the web view
/// marks one: the fixture's I, 0 to 3 mA in steps of 1 mA, reads 3 mA and 0 mA, not marks a tenth
/// of the range apart.
#[test]
fn homes_whole_range_is_marked_at_its_edges() {
    let (mut h, _gate) = shown(false);
    focus_plot(&mut h);
    key(&mut h, Modifiers::NONE, Key::Home);
    h.step();
    assert_eq!(
        super::graph::mark_texts(&h, "A"),
        ["3\u{a0}mA", "0\u{a0}mA"]
    );
}

/// A shared row's whole range is the one over all its traces' values, rounded once by the finest
/// resolution among them, as the web view's: the rails, 1.78 V to 5.02 V, read to the millivolt,
/// span 1 V to 6 V, marked 6 V and 1 V at its edges.
#[test]
fn homes_shared_whole_range_is_rounded_once_over_all_its_traces() {
    let sidecar = overlaid_sidecar(RAILS);
    let mut h = overlaid(
        Some(&sidecar),
        &[V5, V3, V1, LOAD, POWER],
        0..OVERLAID_LENGTH,
    );
    focus_plot(&mut h);
    key(&mut h, Modifiers::NONE, Key::Home);
    h.step();
    let Y::Fixed { low, high } = h.state().traces[0].y else {
        panic!("the whole range, not {:?}", h.state().traces[0].y);
    };
    assert!(
        (low - 1.0).abs() < 1e-9 && (high - 6.0).abs() < 1e-9,
        "{low}..{high}"
    );
    let rails = super::graph::mark_texts(&h, "V");
    assert!(
        rails.starts_with(&["6\u{a0}V".to_owned(), "1\u{a0}V".to_owned()]),
        "{rails:?}"
    );
}

/// A shared row's whole range is rounded by the finest resolution among its traces: A and B both
/// hold 100 mV, A read to the millivolt and B to ten. Home spans one of A's steps, 100 mV to
/// 101 mV. The union of each one's own whole range would reach B's 110 mV.
#[test]
fn homes_shared_whole_range_is_rounded_by_the_finest_resolution() {
    use escapement_tickwave_format::header::{
        AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Exact, IntCoding, SourceFormat,
        SourceHeader,
    };
    use escapement_tickwave_format::model::Ratio;
    use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
    let timebase = Ratio::integer(1_000_000).unwrap();
    let channel = |name: &str, per: i64| {
        let coding = AnalogCoding::Int(IntCoding::new(16, false).with_scale(Exact::new(1, per)));
        let kind = DeclaredKind::analog("V".into(), Ratio::integer(1).unwrap(), coding);
        DeclaredChannel::new(name.into(), kind)
    };
    let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
    let d = Declaration::new(
        timebase,
        vec![channel("A", 1000), channel("B", 100)],
        vec![source],
    );
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    w.run(0, 0, 0).unwrap();
    w.run(1, 0, 0).unwrap();
    for _ in 0..1000 {
        w.sample(0, 100u64).unwrap();
        w.sample(1, 10u64).unwrap();
    }
    let mut bytes = w.take_output();
    bytes.extend(w.finish(1000, &[], Finish::default()).unwrap().tail);
    let id = Footer::parse_file(&bytes).unwrap().header.content_id;
    let sidecar = format!(
        "format = \"tickwave-annotations/1.2\"\nrecording_id = \"{id}\"\n\n\
         [[overlay]]\nscale = \"shared\"\ntraces = [{{ channel = \"B\" }}, {{ channel = \"A\" }}]\n"
    );
    let mut h = overlaid_in(Arc::from(bytes), Some(&sidecar), &[1, 0], &[], 0..1000);
    focus_plot(&mut h);
    key(&mut h, Modifiers::NONE, Key::Home);
    h.step();
    let Y::Fixed { low, high } = h.state().traces[0].y else {
        panic!("the whole range, not {:?}", h.state().traces[0].y);
    };
    assert!(
        (low - 0.1).abs() < 1e-12 && (high - 0.101).abs() < 1e-12,
        "{low}..{high}"
    );
    assert_eq!(
        super::graph::mark_texts(&h, "V"),
        ["101\u{a0}mV", "100\u{a0}mV"]
    );
}

/// Home's whole range, the plot's and a scale's, reaches zero where the graph includes zero: the
/// fixture's V, a steady 3.3 V, from 0 out to round steps, 0 to 4 V. Without zero it stays by
/// 3.3 V.
#[test]
fn homes_whole_range_reaches_zero_where_the_graph_includes_it() {
    let v = |h: &Harness<'_, Host>| match h.state().traces[0].y {
        Y::Fixed { low, high } => (low, high),
        Y::Fit => panic!("the whole range"),
    };
    for (include_zero, via_scale) in [(true, false), (true, true), (false, false)] {
        let (mut h, _gate) = showing(fixture().write(), at(SHOWN), true);
        h.state_mut().traces = [0, I].map(TraceState::new).into();
        h.state_mut().include_zero = include_zero;
        wait(&mut h);
        match via_scale {
            true => h.get_by_label_contains("Scale of V").focus(),
            false => h.get_by_label_contains("Plot.").focus(),
        }
        h.run_steps(2);
        key(&mut h, Modifiers::NONE, Key::Home);
        let (low, high) = v(&h);
        let row = (include_zero, via_scale);
        if include_zero {
            assert!(
                low.abs() < 1e-12 && (high - 4.0).abs() < 1e-12,
                "{row:?}: {low}..{high}"
            );
        } else {
            assert!(
                low > 3.0 && (high - 3.3).abs() < 1e-9,
                "{row:?}: {low}..{high}"
            );
        }
    }
}

/// While the recording is being written, Home on the plot shows the whole recording and leaves
/// each trace to fit it, so the trace grows with it; a focused scale's Home still fixes its range.
#[test]
fn home_while_recording_leaves_each_trace_to_fit_and_a_scales_home_fixes_it() {
    let mut live = super::live::Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(ViewState {
        window: Window::Follow { span: SECOND },
        y: Y::Fixed {
            low: 0.0,
            high: 1.0,
        },
        ..ViewState::default()
    });
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    followed(&mut h, 4 * SECOND);
    focus_plot(&mut h);
    key(&mut h, Modifiers::NONE, Key::Home);
    assert_eq!(h.state().state.window, Window::Follow { span: i64::MAX });
    assert_eq!(h.state().state.y, Y::Fit);
    h.get_by_label_contains("Scale of I").focus();
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::Home);
    assert!(
        matches!(h.state().state.y, Y::Fixed { .. }),
        "{:?}",
        h.state().state.y
    );
}

/// The host presses a key for the reader, as a menu item does: the plot takes it without the
/// focus.
#[test]
fn a_key_the_host_presses_is_taken_without_the_focus() {
    let (mut h, _gate) = shown(false);
    h.state_mut().press = Some(Key::ArrowUp);
    h.step();
    let w = window(&h);
    assert!(
        ((SPAN as f64 / (w.end - w.start) as f64) / 1.6 - 1.0).abs() < 1e-6,
        "{w:?}"
    );
    h.state_mut().press = Some(Key::Home);
    h.step();
    assert_eq!(h.state().state.window, Window::Follow { span: i64::MAX });
}

/// A key held with Alt, Ctrl or Cmd is left to the host, and no key moves anything before the plot
/// has the focus.
#[test]
fn keys_with_alt_ctrl_or_cmd_or_without_the_focus_move_nothing() {
    let (mut h, _gate) = shown(false);
    key(&mut h, Modifiers::NONE, Key::ArrowRight);
    key(&mut h, Modifiers::NONE, Key::Home);
    assert_eq!(
        h.state().state.window,
        Window::At(SHOWN),
        "before the focus"
    );
    focus_plot(&mut h);
    for held in [Modifiers::ALT, Modifiers::CTRL, Modifiers::COMMAND] {
        key(&mut h, held, Key::ArrowRight);
        key(&mut h, held, Key::ArrowUp);
        key(&mut h, held, Key::Home);
        assert_eq!(h.state().state.window, Window::At(SHOWN), "with {held:?}");
    }
}

/// Enter places A at the window's middle, then B; a third Enter starts a new pair. Shift and Enter
/// moves B to the middle, keeping A, or places A where none is.
#[test]
fn enter_places_a_then_b_at_the_middle_and_shift_enter_places_b() {
    let (mut h, _gate) = shown(false);
    h.state_mut().cursors = Some(Cursors::default());
    h.step();
    focus_plot(&mut h);
    let ticks = |h: &Harness<'_, Host>| h.state().cursors.as_ref().unwrap().ticks();
    let middle = (SHOWN.start + SHOWN.end) / 2;
    key(&mut h, Modifiers::SHIFT, Key::Enter);
    assert_eq!(
        ticks(&h),
        [Some(middle), None],
        "Shift and Enter with none placed"
    );
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(ticks(&h), [Some(middle), Some(middle)]);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(ticks(&h), [Some(middle), None], "a new pair");
    key(&mut h, Modifiers::NONE, Key::ArrowRight);
    let moved = middle + SPAN / 8;
    key(&mut h, Modifiers::SHIFT, Key::Enter);
    assert_eq!(ticks(&h), [Some(middle), Some(moved)]);
    key(&mut h, Modifiers::SHIFT, Key::ArrowLeft);
    key(&mut h, Modifiers::SHIFT, Key::Enter);
    assert_eq!(
        ticks(&h),
        [Some(middle), Some(moved - SPAN / 2)],
        "B moved, A kept"
    );
}

/// `Cursors::place_at` places the next mark at a tick, as a click places it, snapping to nothing.
#[test]
fn a_host_places_the_cursors_at_ticks() {
    let mut cursors = Cursors::default();
    cursors.place_at(10);
    assert_eq!(cursors.ticks(), [Some(10), None]);
    cursors.place_at(30);
    assert_eq!(cursors.ticks(), [Some(10), Some(30)]);
    cursors.place_at(20);
    assert_eq!(cursors.ticks(), [Some(20), None]);
}

/// Tab bringing the focus to the plot shows a hint naming its keys over the rows for five seconds,
/// or until a key is pressed there; a click bringing it shows none. A graph without cursors names
/// no Enter or Esc.
#[test]
fn the_keys_hint_shows_on_the_keyboards_focus_not_a_clicks() {
    let (mut h, _gate) = shown(false);
    h.state_mut().cursors = Some(Cursors::default());
    h.step();
    key(&mut h, Modifiers::NONE, Key::Tab);
    let said = "← → pan, ↑ ↓ zoom, Home fits, Enter places a cursor, Esc clears";
    assert_eq!(hint(&h).as_deref(), Some(said));
    h.run_steps(60 * 4);
    assert_eq!(hint(&h).as_deref(), Some(said), "four seconds on");
    h.run_steps(60);
    assert_eq!(hint(&h), None, "five seconds on");
    // Off and on again by Tab, then a key pressed there.
    key(&mut h, Modifiers::SHIFT, Key::Tab);
    key(&mut h, Modifiers::NONE, Key::Tab);
    assert!(hint(&h).is_some());
    key(&mut h, Modifiers::NONE, Key::ArrowRight);
    assert_eq!(hint(&h), None, "a key pressed");
    // A click brings the focus with no hint.
    key(&mut h, Modifiers::SHIFT, Key::Tab);
    assert!(!h.get_by_label_contains("Plot.").is_focused());
    let p: Pos2 = plot(&h).center();
    h.event(egui::Event::PointerMoved(p));
    h.step();
    button(&mut h, p, true);
    button(&mut h, p, false);
    h.step();
    assert!(h.get_by_label_contains("Plot.").is_focused());
    assert_eq!(hint(&h), None, "a click");

    let (mut h, _gate) = shown(false);
    key(&mut h, Modifiers::NONE, Key::Tab);
    assert_eq!(hint(&h).as_deref(), Some("← → pan, ↑ ↓ zoom, Home fits"));
}

/// Where the host moves the focus to the plot frames after the last input, the hint follows that
/// input: it shows after a key press, and not after a pointer press.
#[test]
fn the_keys_hint_follows_the_last_input_whichever_frame_the_focus_moves_in() {
    let (mut h, _gate) = shown(false);
    let focus = |h: &mut Harness<'_, Host>| {
        let id = h.state().id.expect("a graph");
        h.ctx.memory_mut(|m| m.request_focus(id));
        h.run_steps(2);
    };
    key(&mut h, Modifiers::NONE, Key::Space);
    h.run_steps(3);
    focus(&mut h);
    assert!(hint(&h).is_some(), "after a key press");
    h.ctx
        .memory_mut(|m| m.surrender_focus(h.state().id.unwrap()));
    h.run_steps(60 * 6);
    assert_eq!(hint(&h), None);
    let off = plot(&h).center();
    h.event(egui::Event::PointerButton {
        pos: off,
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(3);
    focus(&mut h);
    assert_eq!(hint(&h), None, "after a pointer press");
}

/// A graph whose first focus comes from a click shows no hint: it watches the input from its first
/// frame on.
#[test]
fn a_first_focus_by_a_click_shows_no_hint() {
    let (mut h, _gate) = shown(false);
    let p = plot(&h).center();
    h.event(egui::Event::PointerMoved(p));
    h.step();
    button(&mut h, p, true);
    button(&mut h, p, false);
    h.step();
    assert!(h.get_by_label_contains("Plot.").is_focused());
    assert_eq!(hint(&h), None);
}

/// Where the hint's font lacks the arrows, as egui's own proportional fonts do, it names them in
/// words.
#[test]
fn the_keys_hint_says_the_arrows_in_words_where_its_font_lacks_them() {
    let (mut h, _gate) = shown(false);
    h.state_mut().palette.labels = egui::FontId::proportional(11.0);
    let lacks = |h: &Harness<'_, Host>| {
        !h.ctx
            .fonts_mut(|f| f.has_glyphs(&egui::FontId::proportional(11.0), "←→↑↓"))
    };
    assert!(lacks(&h), "egui's proportional fonts draw the arrows");
    key(&mut h, Modifiers::NONE, Key::Tab);
    let said = texts(&h).into_iter().map(|(t, _)| t);
    let said: Vec<String> = said.filter(|t| t.ends_with("Home fits")).collect();
    assert_eq!(
        said,
        ["left and right arrows pan, up and down zoom, Home fits"]
    );
}

/// In the desktop face, whose fonts draw the arrows, the hint names the keys by them.
#[cfg(feature = "face")]
#[test]
fn in_the_desktop_face_the_keys_hint_draws_its_arrows() {
    let (mut h, _gate) = shown(false);
    escapement_tickwave_desktop::install(&h.ctx);
    h.state_mut().palette = Palette::from(&escapement_tickwave_desktop::NIGHT);
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::Tab);
    assert_eq!(hint(&h).as_deref(), Some("← → pan, ↑ ↓ zoom, Home fits"));
}

/// Following a recording as it is written, a zoom step by key keeps following at its new span, and
/// an arrow's move stops following.
#[test]
fn following_a_key_zoom_keeps_following_and_an_arrow_stops() {
    let mut live = super::live::Live::new(Capture::new(1000, 10_000, noisy));
    let snapshot = live.write(4000);
    let mut h = harness(ViewState {
        window: Window::Follow { span: SECOND },
        ..ViewState::default()
    });
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    followed(&mut h, 4 * SECOND);
    focus_plot(&mut h);
    key(&mut h, Modifiers::NONE, Key::ArrowUp);
    let Window::Follow { span } = h.state().state.window else {
        panic!("following still: {:?}", h.state().state.window);
    };
    assert!(
        ((SECOND as f64 / span as f64) / 1.6 - 1.0).abs() < 1e-6,
        "{span}"
    );
    key(&mut h, Modifiers::NONE, Key::ArrowLeft);
    assert!(matches!(h.state().state.window, Window::At(_)));
}

/// A notch of a mouse's wheel, which egui gets in lines, zooms time by egui's 40 points a line at
/// its 1/200 a point: e^0.2.
#[test]
fn a_notch_of_a_mouse_wheel_in_lines_zooms_by_its_points() {
    let (mut h, _gate) = shown(false);
    let p = plot(&h).center();
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, 1.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(30);
    let w = window(&h);
    let by = SPAN as f64 / (w.end - w.start) as f64;
    assert!((by - 0.2f64.exp()).abs() < 1e-3, "in by {by}");
}
