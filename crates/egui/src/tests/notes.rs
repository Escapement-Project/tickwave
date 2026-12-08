//! The lane of notes over the rows: when it shows, where it lies, what it draws and says.

use egui::{Shape, pos2};
use escapement_tickwave_format::decode::Footer;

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

/// The lane of notes as last drawn.
pub(super) fn lane(h: &Harness<'_, Host>) -> Rect {
    drawn(h).layout.notes.expect("the lane of notes")
}

/// Where tick `t` sits across the plot as last drawn.
pub(super) fn x_at(h: &Harness<'_, Host>, t: i64) -> f32 {
    let s = drawn(h);
    let (plot, w) = (s.layout.plot, s.window);
    plot.left() + ((t - w.start) as f64 / (w.end - w.start) as f64) as f32 * plot.width()
}

/// The x of each tick drawn in the lane: an upright line inside it.
pub(super) fn ticks(h: &Harness<'_, Host>) -> Vec<f32> {
    let lane = lane(h);
    (shapes(h).into_iter())
        .filter_map(|s| match s.shape {
            Shape::LineSegment { points: [a, b], .. }
                if a.x == b.x && lane.contains(a) && lane.contains(b) =>
            {
                Some(a.x)
            }
            _ => None,
        })
        .collect()
}

/// The ends of each bracket drawn in the lane, solid: a path of four points inside it.
pub(super) fn brackets(h: &Harness<'_, Host>) -> Vec<(f32, f32)> {
    let lane = lane(h);
    (shapes(h).into_iter())
        .filter_map(|s| match s.shape {
            Shape::Path(p) if p.points.len() == 4 && p.points.iter().all(|q| lane.contains(*q)) => {
                Some((p.points[0].x, p.points[3].x))
            }
            _ => None,
        })
        .collect()
}

/// A harness showing `cap` with the hand-written annotations `annotations`, TOML tables after the
/// file's head, as a host's sidecar gives them.
pub(super) fn annotated(
    cap: &Capture,
    annotations: &str,
    window: Range<i64>,
) -> Harness<'static, Host> {
    let file = cap.write();
    let id = Footer::parse_file(&file).unwrap().header.content_id;
    let hand =
        format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n{annotations}");
    let mut h = harness(ViewState {
        window: Window::At(window),
        ..ViewState::default()
    });
    let bytes: Arc<dyn Bytes> = Arc::new(Arc::<[u8]>::from(file));
    let open = Box::new(move || Ok(Arc::clone(&bytes)));
    h.state_mut().viewer =
        Some(Viewer::annotated_with_opener(&h.ctx, open, 64 << 20, &hand).unwrap());
    wait(&mut h);
    h.run_steps(2);
    h
}

const SPANS: &str = r#"
[[annotation]]
id = "early"
start = 3_500_000
end = 4_300_000
label = "early"

[[annotation]]
id = "span"
start = 4_600_000
end = 4_900_000
label = "a span"

[[annotation]]
id = "point"
start = 5_050_000
label = "a point"

[[annotation]]
id = "on-dio1"
start = 5_200_000
end = 5_400_000
label = "on DIO1"
channels = ["DIO1"]

[[annotation]]
id = "on-i"
start = 5_600_000
label = "on I"
channels = ["I"]
"#;

/// Spans draw as brackets over their ticks, one from before the window from the plot's left, and
/// points as ticks, each label in the lane: a point's 4 points right of its tick, a span's over
/// its bracket's middle. An annotation on a channel shown, the trace's or a lane's, draws; on one
/// not shown, nothing. Nothing is drawn across the rows for them.
#[test]
fn spans_draw_as_brackets_and_points_as_ticks_on_the_channels_shown() {
    let mut h = annotated(&fixture(), SPANS, 4 * SECOND..6 * SECOND);
    let plot = drawn(&h).layout.plot;
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    let got = brackets(&h);
    let want = [
        (plot.left(), x_at(&h, 4_300_000)),
        (x_at(&h, 4_600_000), x_at(&h, 4_900_000)),
        (x_at(&h, 5_200_000), x_at(&h, 5_400_000)),
    ];
    assert_eq!(got.len(), 3, "{got:?}");
    for w in want {
        assert!(
            got.iter().any(|g| near(g.0, w.0) && near(g.1, w.1)),
            "{w:?} among {got:?}"
        );
    }
    // Off the grid's lines, which do cross the rows.
    let x = x_at(&h, 5_050_000);
    let on_i = x_at(&h, 5_600_000);
    for at in [x, on_i] {
        assert!(
            ticks(&h).iter().any(|&t| near(t, at)),
            "{:?} at {at}",
            ticks(&h)
        );
    }
    let label = |words: &str| (texts(&h).into_iter()).find(|(t, _)| t == words).unwrap().1;
    assert!(
        near(label("a point").left(), x + 4.0),
        "{:?} by {x}",
        label("a point")
    );
    assert!(
        near(label("on I").left(), on_i + 4.0),
        "{:?} by {on_i}",
        label("on I")
    );
    let middle = (want[1].0 + want[1].1) / 2.0;
    assert!(
        near(label("a span").center().x, middle),
        "{:?} over {middle}",
        label("a span")
    );
    let lane = lane(&h);
    for words in ["early", "a span", "a point", "on DIO1", "on I"] {
        let at: Vec<Rect> = (texts(&h).into_iter())
            .filter(|(t, _)| t == words)
            .map(|(_, r)| r)
            .collect();
        assert!(
            at.len() == 1 && lane.contains_rect(at[0]),
            "{words}: {at:?} in {lane:?}"
        );
    }
    // The span from before the window reads from the plot's left edge, not from the names
    // column beside it.
    let y = label("early").center().y;
    for (x, lit) in [(plot.left() + 2.0, 1), (plot.left() - 2.0, 0)] {
        h.event(egui::Event::PointerMoved(pos2(x, y)));
        h.run_steps(2);
        let washes = rects_of(&h, lane, palette().wash);
        assert_eq!(washes.len(), lit, "{washes:?} at {x}");
    }
    // Under the lane, no line at the point's tick.
    let under = (shapes(&h).into_iter()).any(|s| match s.shape {
        Shape::LineSegment { points: [a, b], .. } => {
            near(a.x, x) && near(b.x, x) && a.y.max(b.y) > lane.bottom() + 0.5
        }
        _ => false,
    });
    assert!(!under, "a line across the rows at {x}");
    // DIO1 not shown: its annotation goes.
    h.state_mut().lanes = vec![LANES[0], LANES[2], LANES[3]];
    stepped(&mut h, "two brackets", |h| brackets(h).len() == 2);
    assert!(!texts(&h).iter().any(|(t, _)| t == "on DIO1"));
}

/// The lane says the host's words where nothing lies on the channels shown, and nothing without
/// them, or where something does.
#[test]
fn the_lane_says_the_hosts_words_where_nothing_lies_on_the_channels_shown() {
    let words = "No annotations on the channels shown";
    let on_dio1 = r#"
[[annotation]]
id = "on-dio1"
start = 5_200_000
label = "on DIO1"
channels = ["DIO1"]
"#;
    let said = |h: &Harness<'_, Host>| texts(h).iter().any(|(t, _)| t == words);
    let mut h = annotated(&fixture(), on_dio1, 4 * SECOND..6 * SECOND);
    h.state_mut().lanes = vec![LANES[0]];
    h.run_steps(30);
    assert!(!said(&h), "without the host's words");
    h.state_mut().empty_notes = Some(words);
    stepped(&mut h, "the words", said);
    let at = texts(&h).into_iter().find(|(t, _)| t == words).unwrap().1;
    assert!(lane(&h).contains_rect(at), "{at:?}");
    // Elsewhere in the recording, nothing still.
    h.state_mut().state.window = Window::At(0..SECOND);
    answered(&mut h, 0..SECOND);
    assert!(said(&h));
    // DIO1 shown again, though its annotation is out of the window: no words.
    h.state_mut().lanes = vec![LANES[0], LANES[1]];
    stepped(&mut h, "no words", |h| !said(h));
}

/// Where the sub-lanes have no room for a note, the lane says how many it leaves out, beside it in
/// the names column, and what to do on hover.
#[test]
fn notes_no_sub_lane_has_room_for_are_counted_beside_the_lane() {
    let spans: String = (0..5)
        .map(|k| {
            format!(
                r#"
[[annotation]]
id = "s{k}"
start = 4_500_000
end = 5_500_000
label = "s{k}"
"#
            )
        })
        .collect();
    let mut h = annotated(&fixture(), &spans, 4 * SECOND..6 * SECOND);
    assert_eq!(brackets(&h).len(), 3, "{:?}", brackets(&h));
    let more: Vec<(String, Rect)> = (texts(&h).into_iter())
        .filter(|(t, _)| t.ends_with(" more"))
        .collect();
    assert_eq!(more.len(), 1, "{more:?}");
    assert_eq!(more[0].0, "2 more");
    let (l, at) = (drawn(&h).layout, more[0].1);
    assert!(
        l.gutter.contains_rect(at) && lane(&h).y_range().contains(at.center().y),
        "{at:?} beside {:?}",
        lane(&h)
    );
    h.event(egui::Event::PointerMoved(at.center()));
    h.run_steps(60);
    assert!(texts(&h).iter().any(|(t, _)| t == crate::notes::LEFT_OUT));
}

/// Until an answer says whether anything the lane could take lies on the channels shown, the
/// lane says none of the host's words.
#[test]
fn the_lane_says_nothing_before_an_answer_says_it_has_nothing() {
    let words = "No annotations on the channels shown";
    let state = ViewState {
        window: Window::At(4 * SECOND..6 * SECOND),
        ..ViewState::default()
    };
    let (mut h, gate) = showing(fixture().write(), state, true);
    let _opens = Opens(Arc::clone(&gate));
    gate.close();
    h.state_mut().notes = Some(Notes::Always);
    h.state_mut().empty_notes = Some(words);
    let said = |h: &Harness<'_, Host>| texts(h).iter().any(|(t, _)| t == words);
    h.run_steps(30);
    assert!(viewer(&h).answer().is_none());
    assert!(drawn(&h).layout.notes.is_some(), "the lane");
    assert!(!said(&h));
    gate.open();
    stepped(&mut h, "the words", said);
}
