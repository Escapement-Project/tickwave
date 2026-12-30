//! The rows of how long each pulse of a wire lasts (`Graph::lengths`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_kittest::Harness;

use super::{Capture, DIO3, Gate, fixture, gated, palette};
use crate::{Graph, Lengths, ViewState, Viewer, Window};

struct Host {
    viewer: Option<Viewer>,
    state: ViewState,
    lengths: Lengths,
}

/// One that fails to read says why, and has its dots by itself once it can be read; so has one whose
/// dots alone failed.
#[test]
fn a_row_that_fails_to_read_comes_by_itself() {
    let gate = Arc::new(Gate::default());
    let host = Host {
        viewer: None,
        state: ViewState::default(),
        lengths: Lengths::default(),
    };
    let draw = |ui: &mut egui::Ui, v: &mut Host| {
        let Some(viewer) = &v.viewer else { return };
        let palette = palette();
        let graph = Graph::lanes_only(viewer, &mut v.state, &palette).lanes(&[DIO3]);
        ui.add(graph.lengths(&mut v.lengths));
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(900.0, 400.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(draw, host);
    let capture = Capture {
        dio: true,
        ..fixture()
    };
    h.state_mut().viewer = Some(gated(&h.ctx, capture.write(), &gate, false));
    h.run_steps(3);
    let until =
        |h: &mut Harness<'_, Host>, what: &str, done: &dyn Fn(&crate::lengths::Of) -> bool| {
            let t = Instant::now();
            while !h.state().lengths.of(DIO3).is_some_and(done) {
                assert!(t.elapsed() < Duration::from_secs(20), "{what}");
                h.step();
                std::thread::sleep(Duration::from_millis(1000 / 60));
            }
        };
    gate.fail(true);
    h.state_mut().lengths.show(DIO3, true);
    until(&mut h, "why", &|row| row.says() == Some("unreadable"));
    gate.fail(false);
    until(&mut h, "the dots", &|row| {
        row.says().is_none() && row.drawn.is_some()
    });

    let next = 0..capture.tick(3_000);
    gate.fail(true);
    let failed = gate.failed();
    h.state_mut().state.window = Window::At(next.clone());
    until(&mut h, "dots that fail", &|row| {
        row.waits() && gate.failed() > failed
    });
    gate.fail(false);
    until(&mut h, "the next dots", &|row| {
        row.window() == Some(next.clone())
    });
}
