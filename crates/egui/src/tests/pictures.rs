//! The small traces beside a form's fields (`Pictures`).

use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Id, Rect, pos2, vec2};
use egui_kittest::Harness;

use super::{flat, palette};
use crate::{Pictures, Viewer};

/// V, I, the wires range and DIO0.
const V: usize = 0;
const I: usize = 1;
const RANGE: usize = 2;
const DIO0: usize = 4;

struct Form {
    /// The traces go by turns to each.
    viewers: Vec<Viewer>,
    pictures: Pictures,
    /// Each trace's channel and stretch.
    shows: Vec<(usize, Range<i64>)>,
    scale: Option<(f64, f64)>,
    reach: Vec<Option<(f64, f64)>>,
}

fn at(k: usize) -> Rect {
    Rect::from_min_size(pos2(10.0, 10.0 + 40.0 * k as f32), vec2(200.0, 24.0))
}

fn form(shows: &[(usize, Range<i64>)]) -> Harness<'static, Form> {
    form_of(&["energy"], shows)
}

fn form_of(recordings: &[&str], shows: &[(usize, Range<i64>)]) -> Harness<'static, Form> {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures");
    let ctx = egui::Context::default();
    let open = |name| Viewer::open(&ctx, &fixtures.join(format!("{name}.tickwave"))).unwrap();
    let viewers = recordings.iter().map(open).collect();
    (Harness::builder().with_size(vec2(400.0, 300.0))).build_ui_state(
        |ui, f: &mut Form| {
            let (p, shows, scale) = (palette(), f.shows.clone(), f.scale);
            let draws = shows.into_iter().enumerate();
            f.reach = (draws)
                .map(|(k, of)| {
                    let at = (Id::unique(k), at(k));
                    let viewer = &f.viewers[k % f.viewers.len()];
                    f.pictures.draw(ui, at, viewer, of, scale, &p)
                })
                .collect();
        },
        Form {
            viewers,
            pictures: Pictures::default(),
            shows: shows.to_vec(),
            scale: None,
            reach: vec![],
        },
    )
}

/// How far what trace `k` drew reaches across and down.
fn drawn(h: &Harness<'_, Form>, k: usize) -> Rect {
    (flat(&h.output().shapes).iter())
        .filter(|s| s.clip_rect == at(k))
        .fold(Rect::NOTHING, |all, s| {
            all.union(s.shape.visual_bounding_rect())
        })
}

fn read(h: &mut Harness<'_, Form>, done: impl Fn(&Harness<'_, Form>) -> bool) {
    let t = Instant::now();
    while !done(h) {
        assert!(t.elapsed() < Duration::from_secs(20), "the traces");
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Each trace is of its own channel and stretch, two of one channel too, and an analog one says how
/// far it reaches.
#[test]
fn each_field_has_the_trace_of_its_own_channel_and_stretch() {
    let whole = 0..2_880_000;
    // DIO0's gap, and a stretch that it is level in.
    let mut h = form(&[
        (V, whole.clone()),
        (DIO0, whole),
        (DIO0, 960_000..1_008_000),
    ]);
    let lines = |h: &Harness<'_, Form>, k| drawn(h, k).is_positive();
    read(&mut h, |h| lines(h, 0) && lines(h, 1));
    let reach = h.state().reach.clone();
    let (lo, hi) = reach[0].expect("the volts");
    assert!(0.0 < lo && lo < hi && hi < 10.0, "{lo} to {hi}");
    assert_eq!(reach[1..], [None, None]);
    for k in 0..2 {
        assert!(drawn(&h, k).width() > 190.0, "{:?}", drawn(&h, k));
    }
}

/// Another stretch of the same channel goes on drawing the one before until it is read, and another
/// channel's trace is never drawn for it.
#[test]
fn a_trace_stays_while_another_stretch_is_read_and_goes_with_its_channel() {
    let whole = 0..2_880_000;
    let mut h = form(&[(I, whole.clone())]);
    read(&mut h, |h| h.state().reach[0].is_some());
    let was = h.state().reach[0];
    h.state_mut().shows[0].1 = 100_000..200_000;
    let t = Instant::now();
    while h.state().reach[0] == was {
        assert!(t.elapsed() < Duration::from_secs(20), "the stretch");
        assert!(drawn(&h, 0).is_positive());
        h.step();
    }
    assert!(h.state().reach[0].is_some());

    h.state_mut().shows[0] = (RANGE, whole);
    h.step();
    assert_eq!(h.state().reach[0], None);
    assert!(!drawn(&h, 0).is_positive());
    read(&mut h, |h| drawn(h, 0).is_positive());
}

/// A trace goes to another scale in the frame that gives it, is cut off past it, and gives its own
/// least and greatest whatever the scale.
#[test]
fn a_trace_is_on_the_scale_its_host_gives() {
    // Before anything is lost, whose shade is as tall as the rect.
    let mut h = form(&[(V, 0..900_000)]);
    // As a host does that knows both recordings' values before it draws.
    h.state_mut().scale = Some((0.0, 20.0));
    // It can be read already, and drawn on its own scale.
    h.step();
    read(&mut h, |h| h.state().reach[0].is_some());
    let own = h.state().reach[0];
    let (lo, hi) = own.unwrap();
    let at = at(0);
    let tall = |v: f64| at.bottom() - (v / 20.0) as f32 * at.height();
    let is = drawn(&h, 0);
    // The line's own width, and the room for it at either end.
    assert!((is.bottom() - tall(lo)).abs() < 3.0, "{is:?}");
    assert!((is.top() - tall(hi)).abs() < 3.0, "{is:?}");

    let wide = (lo - (hi - lo), hi + (hi - lo));
    for (scale, covers) in [(Some(wide), 1.0 / 3.0), (Some((lo, hi)), 1.0), (None, 0.9)] {
        h.state_mut().scale = scale;
        h.step();
        assert_eq!(h.state().reach[0], own);
        let share = drawn(&h, 0).height() / at.height();
        assert!((share - covers).abs() < 0.12, "{scale:?}: {share}");
    }
    // Past its top, so nothing of it is in sight.
    h.state_mut().scale = Some((hi + 1.0, hi + 2.0));
    h.step();
    assert_eq!(h.state().reach[0], own);
    assert!(drawn(&h, 0).top() >= at.bottom());
    // One of no height has the value in its middle.
    h.state_mut().scale = Some((hi, hi));
    h.step();
    let is = drawn(&h, 0);
    assert!(
        is.is_finite() && (is.top() - at.center().y).abs() < 3.0,
        "{is:?}"
    );
    // One without an end is as none.
    h.state_mut().scale = Some((lo, f64::NAN));
    h.step();
    assert!(drawn(&h, 0).is_finite());
}

/// Two recordings side by side are each drawn from their own, though one form has both.
#[test]
fn each_recording_has_its_own_trace() {
    // Volts in the one, and a wire in the other.
    let mut h = form_of(&["energy", "burst"], &[(V, 0..900_000), (V, 0..900_000)]);
    read(&mut h, |h| (0..2).all(|k| drawn(h, k).is_positive()));
    let reach = &h.state().reach;
    assert!(reach[0].is_some() && reach[1].is_none(), "{reach:?}");
}
