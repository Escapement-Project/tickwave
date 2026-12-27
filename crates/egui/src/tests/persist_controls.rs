//! A persistence view's controls (T3) and its refold (T6), on `OVERLAID`'s tables
//! (`persistence::TABLES`): EN's edges, a digital row over -2 ms to 4 ms, 2 occurrences; the rails
//! on one scale; the load's current and power each on its own. The settle (Q4, 150 ms) is
//! counted in frames of the harness's 1/60 s, and refolds in the fold job's starts.

use std::ops::Range;

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::persistence::reading_words;

use super::persistence::{folded, tabled, textures, until};
use super::select::{AXIS_SELECTS, shift_drag};
use super::{Host, button, drag, drag_with, drawn, texts, viewer, wheel};
use crate::{Cursors, Folded};

/// The window "en" and "rails" show at home: `around`.
const AROUND: Range<i64> = -2000..4000;

/// A harness showing table `table` folded, the host's cursors given where `cursors`.
fn shown(table: &'static str, cursors: bool) -> Harness<'static, Host> {
    let mut h = tabled(vec2(900.0, 360.0), 1.0);
    if cursors {
        h.state_mut().cursors = Some(Cursors::default());
    }
    h.state_mut().persistence = Some(table);
    folded(&mut h);
    h
}

fn view(h: &Harness<'_, Host>) -> Folded {
    drawn(h).persistence.expect("a persistence view")
}

/// The tick from the anchor at `x`, as the window maps the plot.
fn tick_at(h: &Harness<'_, Host>, x: f32) -> f64 {
    let (w, plot) = (view(h).window, drawn(h).plot);
    let f = f64::from((x - plot.start) / (plot.end - plot.start));
    w.start as f64 + f * (w.end - w.start) as f64
}

/// `share` of the way across the plot, `down` points below the graph's top.
fn at(h: &Harness<'_, Host>, share: f32, down: f32) -> Pos2 {
    let plot = drawn(h).plot;
    pos2(
        plot.start + share * (plot.end - plot.start),
        h.state().rect.top() + down,
    )
}

/// The time axis's middle, from its labels.
fn axis_y(h: &Harness<'_, Host>) -> f32 {
    let (_, r) = (texts(h).into_iter())
        .find(|(t, _)| t.ends_with("ms"))
        .expect("the axis's labels");
    r.top() - 5.0 + crate::layout::AXIS_HEIGHT / 2.0
}

fn generation(h: &Harness<'_, Host>) -> u64 {
    viewer(h).folding().generation
}

/// The host's window, traces, cursors and shape, as text.
fn host_state(h: &Harness<'_, Host>) -> String {
    let host = h.state();
    let cursors = host.cursors.as_ref().map(|c| c.ticks());
    format!(
        "{:?} {:?} {cursors:?} {:?}",
        host.state, host.traces, host.shape
    )
}

/// The analog row's first trace's range in the fold's image.
fn image_range(h: &Harness<'_, Host>) -> (f64, f64) {
    let image = viewer(h).folding().image.expect("an image");
    let r = image.grid.rows[0].values[0].expect("a range");
    (r.lo, r.hi)
}

/// `key` pressed with `modifiers`, and the frames after.
fn key(h: &mut Harness<'_, Host>, modifiers: Modifiers, key: Key) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(2);
}

/// Steps `n` frames.
fn steps(h: &mut Harness<'_, Host>, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

/// The wheel zooms about the pointer, the tick under it staying put, and the fold asks again 150
/// ms after the last step, once for the whole gesture, the host's state untouched.
#[test]
fn the_wheel_zooms_about_the_pointer_and_folds_once_still() {
    let mut h = shown("en", false);
    let (host, starts, g0) = (
        host_state(&h),
        viewer(&h).fold_counts().starts,
        generation(&h),
    );
    let p = at(&h, 0.25, 40.0);
    let under = tick_at(&h, p.x);
    assert_eq!(under, -500.0);
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, 60.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    let (mut moved, mut asked, mut last) = (0, None, view(&h).window);
    for frame in 1..=60 {
        h.step();
        let w = view(&h).window;
        if w != last {
            (moved, last) = (frame, w);
            assert_eq!(asked, None, "asked again before the view was still");
        }
        if asked.is_none() && generation(&h) != g0 {
            asked = Some(frame);
        }
    }
    let w = view(&h).window;
    assert!(w.end - w.start < 6000, "{w:?}");
    // Each smooth-scrolled step rounds the window to whole ticks.
    assert!((tick_at(&h, p.x) - under).abs() <= 5.0, "{w:?}");
    let asked = asked.expect("asked again");
    assert!((9..=10).contains(&(asked - moved)), "{asked} after {moved}");
    let f = folded(&mut h);
    assert!(f.complete && f.window == w);
    assert_eq!(viewer(&h).fold_counts().starts - starts, 1);
    assert_eq!(host_state(&h), host);
}

/// A pinch, or Ctrl with the wheel, zooms about the pointer; a sideways wheel, or Shift with it,
/// pans; both held inside `around`.
#[test]
fn a_pinch_zooms_and_a_sideways_wheel_pans() {
    let mut h = shown("en", false);
    let p = at(&h, 0.5, 40.0);
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.event(egui::Event::Zoom(2.0));
    steps(&mut h, 2);
    assert_eq!(view(&h).window, -500..2500);
    wheel(&mut h, p, vec2(-200.0, 0.0), Modifiers::NONE);
    let w = view(&h).window;
    assert_eq!(w.end - w.start, 3000);
    assert!(w.start > -500, "{w:?}");
    wheel(&mut h, p, vec2(0.0, 2000.0), Modifiers::SHIFT);
    let w2 = view(&h).window;
    assert_eq!(w2.end - w2.start, 3000);
    assert!(w2.start < w.start && w2.start >= AROUND.start, "{w2:?}");
    // Out no wider than `around`.
    h.event(egui::Event::Zoom(0.1));
    steps(&mut h, 2);
    assert_eq!(view(&h).window, AROUND);
}

/// A drag pans, and the fold asks again only once it is let go of.
#[test]
fn a_drag_pans_and_folds_again_at_its_let_go() {
    let mut h = shown("en", false);
    let p = at(&h, 0.5, 40.0);
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.event(egui::Event::Zoom(2.0));
    folded(&mut h);
    let (w, g) = (view(&h).window, generation(&h));
    drag_with(&mut h, p, vec2(-100.0, 0.0), 5, |h| {
        steps(h, 15);
        assert_ne!(view(h).window, w, "the drag moves the view");
        assert_eq!(generation(h), g, "no fold asked while the drag holds");
    });
    h.step();
    assert_ne!(generation(&h), g, "asked at the let-go");
    let after = view(&h).window;
    assert!(
        after.start > w.start && after.end - after.start == 3000,
        "{after:?}"
    );
}

/// The keys, with the plot's focus or pressed by the host: ↑ + zoom in 1.6 about the middle, ↓ −
/// out, ← → pan an eighth of the span and Shift half, held inside `around`; Home goes back to it
/// and folds at once.
#[test]
fn the_keys_step_the_view_and_home_goes_back() {
    let mut h = shown("en", false);
    let p = at(&h, 0.5, 40.0);
    button(&mut h, p, true);
    button(&mut h, p, false);
    key(&mut h, Modifiers::NONE, Key::ArrowUp);
    assert_eq!(view(&h).window, -875..2875);
    key(&mut h, Modifiers::NONE, Key::ArrowRight);
    assert_eq!(view(&h).window, -406..3344);
    key(&mut h, Modifiers::SHIFT, Key::ArrowLeft);
    assert_eq!(view(&h).window, -2000..1750);
    key(&mut h, Modifiers::NONE, Key::Minus);
    assert_eq!(view(&h).window, AROUND);
    key(&mut h, Modifiers::NONE, Key::Plus);
    assert_eq!(view(&h).window, -875..2875);
    h.state_mut().press = Some(Key::ArrowDown);
    h.step();
    assert_eq!(view(&h).window, AROUND);
    h.state_mut().press = Some(Key::ArrowUp);
    h.step();
    folded(&mut h);
    let g = generation(&h);
    h.state_mut().press = Some(Key::Home);
    h.step();
    assert_eq!(view(&h).window, AROUND);
    assert_ne!(generation(&h), g, "Home folds at once, with no settle");
}

/// The rails' scale, over the analog row's names column: the wheel zooms the values, a drag
/// moves them, a double click fits them to what the fold shows, and with its focus ↑ moves them
/// down, + zooms in, Enter fits and Home gives back the whole range. Each refolds.
#[test]
fn the_value_scale_zooms_moves_and_fits_the_rows_values() {
    let mut h = shown("rails", false);
    let whole = image_range(&h);
    let span = |r: (f64, f64)| r.1 - r.0;
    let on = pos2(h.state().rect.left() + 10.0, h.state().rect.top() + 100.0);
    wheel(&mut h, on, vec2(0.0, 100.0), Modifiers::NONE);
    folded(&mut h);
    let zoomed = image_range(&h);
    assert!(span(zoomed) < span(whole), "{zoomed:?} in {whole:?}");
    assert_eq!(
        view(&h).window,
        AROUND,
        "the wheel on the scale leaves time"
    );
    drag(&mut h, on, vec2(0.0, 40.0), 4);
    folded(&mut h);
    let moved = image_range(&h);
    assert!(
        (span(moved) - span(zoomed)).abs() < 1e-9 && moved.0 > zoomed.0,
        "{moved:?}"
    );
    // A double click fits to the values the fold saw: the rails between 1 V and 5 V, inside the
    // whole range rounded out to 1 V and 6 V.
    for _ in 0..2 {
        button(&mut h, on, true);
        button(&mut h, on, false);
    }
    folded(&mut h);
    let fit = image_range(&h);
    assert!(fit.0 > whole.0 && fit.1 < whole.1, "{fit:?} in {whole:?}");
    key(&mut h, Modifiers::NONE, Key::Home);
    folded(&mut h);
    assert_eq!(image_range(&h), whole);
    key(&mut h, Modifiers::NONE, Key::Plus);
    folded(&mut h);
    let plus = image_range(&h);
    assert!((span(plus) - span(whole) / 1.6).abs() < 1e-9, "{plus:?}");
    key(&mut h, Modifiers::NONE, Key::ArrowUp);
    folded(&mut h);
    assert!(image_range(&h).0 < plus.0);
    key(&mut h, Modifiers::NONE, Key::Enter);
    folded(&mut h);
    assert_eq!(image_range(&h), fit);
}

/// With `value_gestures` off, the scale takes no gesture and the row keeps its whole range.
#[test]
fn without_value_gestures_the_row_keeps_its_whole_range() {
    let mut h = tabled(vec2(900.0, 360.0), 1.0);
    h.state_mut().value_gestures = false;
    h.state_mut().persistence = Some("rails");
    folded(&mut h);
    let whole = image_range(&h);
    let on = pos2(h.state().rect.left() + 10.0, h.state().rect.top() + 100.0);
    wheel(&mut h, on, vec2(0.0, 100.0), Modifiers::NONE);
    drag(&mut h, on, vec2(0.0, 40.0), 4);
    folded(&mut h);
    assert_eq!(image_range(&h), whole);
    assert!(drawn(&h).scales.is_empty());
}

/// With the host's cursors given, a click on the rows places A, then B, then a new A; Enter
/// places the next at the middle, Shift+Enter B; `press(Escape)` and Escape clear them. The
/// host's cursors stay unplaced.
#[test]
fn clicks_and_enter_place_the_views_own_cursors() {
    let mut h = shown("en", true);
    let click = |h: &mut Harness<'_, Host>, share: f32| {
        let p = at(h, share, 40.0);
        button(h, p, true);
        button(h, p, false);
        tick_at(h, p.x).round() as i64
    };
    let a = click(&mut h, 0.25);
    assert_eq!(view(&h).cursors, [Some(a), None]);
    let b = click(&mut h, 0.75);
    assert_eq!(view(&h).cursors, [Some(a), Some(b)]);
    let a2 = click(&mut h, 0.5);
    assert_eq!(view(&h).cursors, [Some(a2), None]);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(view(&h).cursors, [Some(a2), Some(1000)]);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(view(&h).cursors, [Some(1000), None]);
    key(&mut h, Modifiers::SHIFT, Key::Enter);
    assert_eq!(view(&h).cursors, [Some(1000), Some(1000)]);
    h.state_mut().press = Some(Key::Escape);
    h.step();
    assert_eq!(view(&h).cursors, [None, None]);
    click(&mut h, 0.25);
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(view(&h).cursors, [None, None]);
    assert_eq!(
        h.state().cursors.as_ref().map(|c| c.ticks()),
        Some([None, None])
    );
}

/// Without the host's cursors, the view places none and selects nothing: a click, Enter and an
/// axis drag do nothing of the kind, and the axis says nothing of selecting.
#[test]
fn without_cursors_the_view_has_no_marks() {
    let mut h = shown("en", false);
    let p = at(&h, 0.25, 40.0);
    button(&mut h, p, true);
    button(&mut h, p, false);
    key(&mut h, Modifiers::NONE, Key::Enter);
    let y = axis_y(&h);
    drag(&mut h, pos2(p.x, y), vec2(100.0, 0.0), 4);
    let f = view(&h);
    assert_eq!((f.cursors, f.selection), ([None, None], None));
    h.event(egui::Event::PointerMoved(pos2(p.x, y)));
    steps(&mut h, 2);
    assert!(!texts(&h).iter().any(|(t, _)| t == AXIS_SELECTS));
}

/// With cursors given, a drag along the axis selects, from the anchor; so does a Shift-drag on
/// the rows, and a drag in the host's Select mode; coming onto the axis says how.
#[test]
fn the_axis_shift_and_select_mode_select_a_span() {
    let mut h = shown("en", true);
    let y = axis_y(&h);
    h.event(egui::Event::PointerMoved(pos2(at(&h, 0.5, 0.0).x, y)));
    steps(&mut h, 2);
    assert!(texts(&h).iter().any(|(t, _)| t == AXIS_SELECTS));
    let (a, b) = (at(&h, 0.25, 0.0).x, at(&h, 0.5, 0.0).x);
    drag(&mut h, pos2(a, y), vec2(b - a, 0.0), 4);
    let span = (tick_at(&h, a).round() as i64)..(tick_at(&h, b).round() as i64);
    assert_eq!(view(&h).selection, Some(span));
    assert_eq!(view(&h).window, AROUND, "a selection doesn't pan");
    let from = at(&h, 0.75, 40.0);
    shift_drag(&mut h, from, vec2(-(b - a), 0.0));
    let span = (tick_at(&h, at(&h, 0.5, 0.0).x).round() as i64)
        ..(tick_at(&h, at(&h, 0.75, 0.0).x).round() as i64);
    assert_eq!(view(&h).selection, Some(span));
    h.state_mut().state.select_mode = true;
    let from = at(&h, 0.1, 40.0);
    drag(&mut h, from, vec2(b - a, 0.0), 4);
    let s = view(&h).selection.expect("selected");
    assert_eq!(s.start, tick_at(&h, at(&h, 0.1, 0.0).x).round() as i64);
    assert!(
        h.state().state.selection.is_none(),
        "the host's selection untouched"
    );
}

/// The pointer on EN's high rail before the anchor reads the one occurrence of two that passed
/// there, the fall's, in the web's words; with `probe` off, or off the rows, nothing.
#[test]
fn the_pointer_reads_the_counts_under_it() {
    let mut h = shown("en", false);
    // The row's grid starts 10 points down: 6 over the rows, 4 of inset.
    let p = at(&h, 0.25, 10.5);
    h.event(egui::Event::PointerMoved(p));
    steps(&mut h, 3);
    let tick = tick_at(&h, p.x).round() as i64;
    let said = reading_words(tick, Ratio::integer(1_000_000).unwrap(), Ratio::ONE, 1, 2);
    assert_eq!(view(&h).reading, vec![said.clone()]);
    assert!(said.contains("1 of 2 occurrences"), "{said}");
    h.event(egui::Event::PointerGone);
    steps(&mut h, 2);
    assert!(view(&h).reading.is_empty());
    h.state_mut().probe = false;
    h.event(egui::Event::PointerMoved(p));
    steps(&mut h, 3);
    assert!(view(&h).reading.is_empty());
}

/// The plot's accessible name says the view, its traces, where the fold stands and its keys.
#[test]
fn the_view_is_named_with_its_key_and_keys() {
    let h = shown("en", true);
    let node = h.get_by_label_contains("Persistence view of EN, share of 2 occurrences.");
    let label = node.accesskit_node().label().unwrap_or_default().to_owned();
    assert!(
        label.ends_with(
            "Home fits the window around each occurrence, Enter places a cursor, Esc clears"
        ),
        "{label}"
    );
}

/// The analog row's scale is named for the row's label and the range it marks: under a shared
/// scale the row's, under scales of their own each trace's by its name; then its keys.
#[test]
fn the_scale_is_named_with_its_range_and_keys() {
    const KEYS: &str = "Up and down move it, plus and minus zoom it, Enter fits it to what the \
                        fold shows, Home shows the whole range.";
    for (table, said) in [
        ("rails", "Rails, 1\u{a0}V to 6\u{a0}V"),
        (
            "load",
            "I / P, I 0\u{a0}mA to 150\u{a0}mA, P 0\u{a0}mW to 400\u{a0}mW",
        ),
    ] {
        let h = shown(table, false);
        let node = h.get_by_label_contains("Scale of ");
        let label = node.accesskit_node().label().unwrap_or_default().to_owned();
        assert_eq!(label, format!("Scale of {said}. {KEYS}"));
    }
}

/// The rows' handles and a shape's grips are the timeline's: none shows over the view.
#[test]
fn the_timelines_handles_and_grips_stay_hidden() {
    let mut h = shown("en", false);
    h.state_mut().handles = true;
    h.state_mut().shape = Some(crate::ShapeState::default());
    steps(&mut h, 2);
    assert!(h.query_all_by_label_contains("Move ").next().is_none());
    h.state_mut().persistence = None;
    steps(&mut h, 2);
    assert!(h.query_all_by_label_contains("Move ").next().is_some());
}

/// The x extent of the first texture's mesh.
fn image_x(h: &Harness<'_, Host>) -> (f32, f32) {
    let id = textures(h)[0];
    let xs = (h.output().shapes.iter()).filter_map(|s| match &s.shape {
        egui::Shape::Mesh(m) if m.texture_id == id => Some(m.vertices.iter().map(|v| v.pos.x)),
        _ => None,
    });
    let xs: Vec<f32> = xs.flatten().collect();
    (
        xs.iter().copied().fold(f32::MAX, f32::min),
        xs.iter().copied().fold(f32::MIN, f32::max),
    )
}

/// T6. A zoom draws the last image scaled to the view, wider than the plot, until the new fold
/// takes its place; then it fills the plot. A resize and a pixel ratio's change fold again.
#[test]
fn the_last_image_follows_the_view_until_the_fold_catches_up() {
    let mut h = shown("en", false);
    let plot = drawn(&h).plot;
    assert_eq!(image_x(&h), (plot.start, plot.end));
    h.event(egui::Event::PointerMoved(at(&h, 0.5, 40.0)));
    h.step();
    h.event(egui::Event::Zoom(2.0));
    h.step();
    let (l, r) = image_x(&h);
    let half = (plot.end - plot.start) / 2.0;
    assert!(
        (l - (plot.start - half)).abs() < 1.0 && (r - (plot.end + half)).abs() < 1.0,
        "{l} {r}"
    );
    folded(&mut h);
    assert_eq!(image_x(&h), (plot.start, plot.end));

    let columns = |h: &Harness<'_, Host>| viewer(h).folding().image.map(|i| i.grid.columns);
    let before = columns(&h);
    h.set_size(vec2(700.0, 360.0));
    let f = until(&mut h, |f| f.complete);
    assert!(f.complete);
    assert!(columns(&h) < before, "{:?} after {before:?}", columns(&h));
    let narrow = columns(&h);
    h.set_pixels_per_point(2.0);
    until(&mut h, |f| f.complete);
    let plot = drawn(&h).plot;
    let at_two = ((plot.end - plot.start) * 2.0).round() as u32;
    assert_eq!(columns(&h), Some(at_two));
    assert_ne!(columns(&h), narrow);
}

/// T6. The viewer reopened on a file with no tables, as a new recording opened: the fold goes and
/// the view says so, in the same box; annotated again, it folds again there.
#[test]
fn a_reopened_recording_drops_the_fold_and_keeps_the_box() {
    let mut h = shown("en", false);
    let rect = h.state().rect;
    viewer(&h).reopen().unwrap();
    let f = until(&mut h, |f| {
        f.anchors.first().is_some_and(|a| a.total.is_none())
    });
    assert_eq!(
        f.anchors[0].key,
        "the sidecar has no [[persistence]] table \"en\""
    );
    assert!(textures(&h).is_empty());
    assert_eq!(h.state().rect, rect);
    let sidecar = super::persistence::sidecar("");
    viewer(&h).annotate(Some((&sidecar, &[]))).unwrap();
    let f = until(&mut h, |f| f.complete);
    assert_eq!(f.window, AROUND);
    assert_eq!(textures(&h).len(), 1);
    assert_eq!(h.state().rect, rect);
}

/// The view's marks are its table's: another table starts without them, and so does the first
/// again, after another table or after the rows.
#[test]
fn another_table_drops_the_views_marks() {
    let mut h = shown("en", true);
    let p = at(&h, 0.25, 40.0);
    button(&mut h, p, true);
    button(&mut h, p, false);
    key(&mut h, Modifiers::NONE, Key::ArrowUp);
    assert!(view(&h).cursors[0].is_some());
    h.state_mut().persistence = Some("rails");
    folded(&mut h);
    assert_eq!(view(&h).cursors, [None, None]);
    h.state_mut().persistence = Some("en");
    let f = folded(&mut h);
    assert_eq!((f.cursors, f.window), ([None, None], AROUND));
    // And with the rows shown between.
    button(&mut h, p, true);
    button(&mut h, p, false);
    assert!(view(&h).cursors[0].is_some());
    h.state_mut().persistence = None;
    steps(&mut h, 2);
    h.state_mut().persistence = Some("en");
    let f = folded(&mut h);
    assert_eq!(f.cursors, [None, None]);
}

/// The occurrences a reading's first line says it is of: "… of N occurrences, …".
fn reading_of(f: &Folded) -> Option<u64> {
    let line = f.reading.first()?;
    let (_, after) = line.split_once(" of ")?;
    let n = after.split(" occurrence").next()?;
    n.replace(',', "").parse().ok()
}

/// C rises 20,000 times, every 10 ticks, and D is high throughout, in blocks of 512 bytes, each
/// read slowed: the pointer resting on D's high rail reads the counts the image shows as the fold
/// grows over its slices, and ends reading the whole fold, not the first slice's.
#[test]
fn a_resting_pointers_reading_follows_the_fold_to_its_end() {
    use escapement_tickwave_bench::{digital_declaration, digital_file_with};
    use escapement_tickwave_format::decode::Footer;
    use escapement_tickwave_format::writer::WriteOptions;
    use std::sync::Arc;

    use super::{Gate, Opens, gated, harness_sized};
    use crate::ViewState;

    let rises = 20_000;
    let c: Vec<i64> = (1..=rises).flat_map(|k| [10 * k, 10 * k + 5]).collect();
    let d = digital_declaration(&["C", "D"], 1_000_000_000, "test", 6);
    let options = WriteOptions::default().with_block_bytes(1 << 9);
    let file = digital_file_with(d, &[c, vec![1]], 10 * rises + 10, options);
    let id = Footer::parse_file(&file).unwrap().header.content_id;
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
         [[persistence]]\nid = \"d\"\nanchor = \"C:rise\"\naround = \"-2ns..6ns\"\n\
         traces = [{{ channel = \"D\" }}]\n"
    );
    let gate = Arc::new(Gate::default());
    let _opens = Opens(Arc::clone(&gate));
    let mut h = harness_sized(ViewState::default(), vec2(900.0, 360.0), 1.0, false);
    let v = gated(&h.ctx, file, &gate, false);
    v.annotate(Some((&hand, &[]))).unwrap();
    let host = h.state_mut();
    host.viewer = Some(v);
    (host.trace, host.flags, host.include_zero) = (None, vec![], false);
    (host.lanes, host.traces) = (vec![1], vec![]);
    super::wait(&mut h);
    gate.slow(2000);
    h.state_mut().persistence = Some("d");
    until_growing(&mut h);
    // D's high rail: 10 points down, the rows' 6 and the row's inset 4.
    let p = at(&h, 0.7, 10.5);
    h.event(egui::Event::PointerMoved(p));
    let mut seen = Vec::new();
    for _ in 0..20_000 {
        h.step();
        let f = view(&h);
        if let Some(n) = reading_of(&f)
            && seen.last() != Some(&n)
        {
            seen.push(n);
        }
        if f.complete && seen.last() == Some(&(rises as u64)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(
        seen.len() >= 2,
        "the reading never followed the fold: {seen:?}"
    );
    assert_eq!(seen.last(), Some(&(rises as u64)), "{seen:?}");
}

/// Steps until the view shows an image of a fold that has started and isn't complete.
fn until_growing(h: &mut Harness<'_, Host>) {
    for _ in 0..20_000 {
        h.step();
        let growing = (drawn(h).persistence)
            .is_some_and(|f| !f.complete && f.anchors.first().is_some_and(|a| a.folded > 0));
        if growing && !textures(h).is_empty() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("the fold never showed growing: {:?}", drawn(h).persistence);
}

/// The plot keeps its left edge as the value scale zooms in and out and its marks' labels grow:
/// the names column keeps room for the whole range's marks, as the web's does.
#[test]
fn the_plot_keeps_its_left_edge_as_the_scale_zooms() {
    for table in ["rails", "load"] {
        let mut h = shown(table, false);
        let on = pos2(h.state().rect.left() + 10.0, h.state().rect.top() + 100.0);
        let whole = drawn(&h).plot.start;
        for (dy, steps, what) in [(100.0, 4, "in"), (-100.0, 8, "out")] {
            for _ in 0..steps {
                wheel(&mut h, on, vec2(0.0, dy), Modifiers::NONE);
            }
            folded(&mut h);
            assert_eq!(drawn(&h).plot.start, whole, "{table}, zoomed {what}");
        }
    }
}
