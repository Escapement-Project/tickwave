//! The lane of notes over the rows: when it shows.

use super::live::Live;
use super::*;
use crate::{Notes, Window};

fn showing_with(cap: &Capture, notes: Option<Notes>) -> (Harness<'static, Host>, Arc<Gate>) {
    let (mut h, gate) = showing(cap.write(), ViewState::default(), true);
    h.state_mut().notes = notes;
    wait(&mut h);
    h.step();
    (h, gate)
}

/// `Notes::Never` keeps no lane for a recording with markers and `Always` keeps one for a
/// recording with none. `Annotated` decides at the graph's first layout of a viewer: a recording
/// being written that gains its first marker later gets no lane, so no row moves under the
/// reader, while `Always` has one from the first frame.
#[test]
fn notes_show_as_the_host_asks_and_annotated_holds_its_first_layout() {
    let mut marked = fixture();
    marked.markers = vec![(2 * SECOND, 1, "one".into())];
    let (h, _gate) = showing_with(&marked, Some(Notes::Never));
    assert!(drawn(&h).layout.notes.is_none());
    let (h, _gate) = showing_with(&marked, None);
    assert!(drawn(&h).layout.notes.is_some());
    let (h, _gate) = showing_with(&fixture(), Some(Notes::Always));
    assert!(drawn(&h).layout.notes.is_some());
    let (h, _gate) = showing_with(&fixture(), None);
    assert!(drawn(&h).layout.notes.is_none());

    for notes in [None, Some(Notes::Always)] {
        let mut live = Live::new(fixture());
        let snapshot = live.write(5_000);
        let mut h = harness(ViewState {
            window: Window::Follow { span: 2 * SECOND },
            ..ViewState::default()
        });
        h.state_mut().notes = notes;
        h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
        stepped(&mut h, "the first answer", |h| viewer(h).answer().is_some());
        let first = drawn(&h).layout.notes;
        assert_eq!(first.is_some(), notes.is_some(), "{notes:?}");
        viewer(&h).update(live.mark(4 * SECOND, 1));
        stepped(&mut h, "the marker taken", |h| {
            viewer(h).recording(|r| r.has_markers())
        });
        h.run_steps(3);
        assert_eq!(drawn(&h).layout.notes, first, "{notes:?}");
    }
}

/// A graph of lanes alone given more height than its rows take: the room left goes over the lane
/// of notes, which stays right over the first lane.
#[test]
fn the_lane_of_notes_sits_right_over_the_first_row() {
    let mut cap = fixture();
    cap.markers = vec![(2 * SECOND, 1, "one".into())];
    let (mut h, _gate) = showing(cap.write(), ViewState::default(), true);
    (h.state_mut().trace, h.state_mut().height) = (None, Some(400.0));
    wait(&mut h);
    h.run_steps(2);
    let l = drawn(&h).layout;
    let notes = l.notes.expect("the lane of notes");
    assert!(
        notes.top() > l.rect.top() + 1.0,
        "{notes:?} in {:?}",
        l.rect
    );
    assert!(
        (notes.bottom() - l.lanes[0].top()).abs() < 0.01,
        "{notes:?} over {:?}",
        l.lanes[0]
    );
}
