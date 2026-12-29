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
    viewer: Viewer,
    pictures: Pictures,
    /// Each trace's channel and stretch.
    shows: Vec<(usize, Range<i64>)>,
    reach: Vec<Option<(f64, f64)>>,
}

fn at(k: usize) -> Rect {
    Rect::from_min_size(pos2(10.0, 10.0 + 40.0 * k as f32), vec2(200.0, 24.0))
}

fn form(shows: &[(usize, Range<i64>)]) -> Harness<'static, Form> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = path.join("../../web/fixtures/energy.tickwave");
    let ctx = egui::Context::default();
    let viewer = Viewer::open(&ctx, &path).unwrap();
    (Harness::builder().with_size(vec2(400.0, 300.0))).build_ui_state(
        |ui, f: &mut Form| {
            let (p, shows) = (palette(), f.shows.clone());
            let draws = shows.into_iter().enumerate();
            f.reach = (draws)
                .map(|(k, of)| (f.pictures).draw(ui, (Id::unique(k), at(k)), &f.viewer, of, &p))
                .collect();
        },
        Form {
            viewer,
            pictures: Pictures::default(),
            shows: shows.to_vec(),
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
