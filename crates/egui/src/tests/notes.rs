//! The lane of notes over the rows: when it shows, where it lies, what it draws and says.

use egui::{Shape, pos2};
use escapement_tickwave_format::decode::Footer;

use super::live::Live;
use super::*;
use crate::{ClickedNote, Cursors, Notes, Window};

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

/// Notes off the grid's lines, which cross the rows as rules do.
const FOCUS: &str = r#"
[[annotation]]
id = "span"
start = 4_630_000
end = 4_910_000
label = "a span"

[[annotation]]
id = "point"
start = 5_270_000
label = "a point"

[[annotation]]
id = "later"
start = 5_530_000
end = 5_770_000
label = "later"
"#;

/// Where the label `words` was drawn in the last frame.
fn label_at(h: &Harness<'_, Host>, words: &str) -> Rect {
    (texts(h).into_iter())
        .find(|(t, _)| t == words)
        .unwrap_or_else(|| panic!("{words} drawn"))
        .1
}

/// A click at `p`: the frame of the release is the last drawn.
fn click_at(h: &mut Harness<'_, Host>, p: Pos2) {
    h.event(egui::Event::PointerMoved(p));
    h.step();
    button(h, p, true);
    button(h, p, false);
}

/// What the last frame said was clicked in the lane.
fn clicked(h: &Harness<'_, Host>) -> Option<ClickedNote> {
    h.state()
        .shown
        .as_ref()
        .and_then(|s| s.clicked_note.clone())
}

/// A click on a note's label shows it, as the web view's does: the window a quarter of a span's
/// length either side of it, or for a point the larger of ten of the closest span the view shows
/// and a two-thousandth of the recording either side, eased there; the note focused; and the
/// frame of the click says which, by id, cursor and span, and the next says nothing.
#[test]
fn a_click_on_a_note_shows_it_focused_and_says_which() {
    let mut h = annotated(&fixture(), FOCUS, 4 * SECOND..6 * SECOND);
    h.state_mut().motion = true;
    let at = label_at(&h, "a span").center();
    click_at(&mut h, at);
    let c = clicked(&h).expect("a note clicked");
    assert_eq!(
        (c.id.as_str(), c.span.clone(), c.cursor.map(|c| c.tick)),
        ("span", 4_630_000..4_910_000, Some(4_630_000))
    );
    assert_eq!(h.state().state.note.as_deref(), Some("span"));
    // 280 ms long: 70 ms either side.
    let to = 4_560_000..4_980_000;
    assert_eq!(h.state().state.window, Window::At(to.clone()));
    // The frame of the click draws where the view was; the next eases on towards the note.
    assert_eq!(drawn(&h).window, 4 * SECOND..6 * SECOND);
    h.step();
    let w = drawn(&h).window;
    assert!(
        w.start > 4 * SECOND && w.end < 6 * SECOND && w != to,
        "{w:?}"
    );
    assert_eq!(clicked(&h), None);
    // A point, in a 20 s recording: 10 ms either side.
    h.state_mut().state.window = Window::At(4 * SECOND..6 * SECOND);
    answered(&mut h, 4 * SECOND..6 * SECOND);
    h.run_steps(20);
    let at = label_at(&h, "a point").center();
    click_at(&mut h, at);
    let c = clicked(&h).expect("a note clicked");
    assert_eq!((c.id.as_str(), c.span), ("point", 5_270_000..5_270_000));
    assert_eq!(h.state().state.note.as_deref(), Some("point"));
    assert_eq!(h.state().state.window, Window::At(5_260_000..5_280_000));
}

/// Without cursors, a click in the lane between its notes does nothing at all, in select mode
/// too: the window still follows, nothing is selected and no note is shown. With cursors it
/// places one, as a click on the rows does; a click on a note places none.
#[test]
fn a_click_between_notes_places_a_cursor_or_does_nothing() {
    let follow = Window::Follow { span: i64::MAX };
    for select_mode in [false, true] {
        let mut h = annotated(&fixture(), FOCUS, 4 * SECOND..6 * SECOND);
        h.state_mut().state.window = follow.clone();
        h.state_mut().state.select_mode = select_mode;
        stepped(&mut h, "the whole recording", |h| {
            drawn(h).window == (0..20 * SECOND)
        });
        h.run_steps(5);
        let between = pos2(x_at(&h, 12 * SECOND), lane(&h).top() + 6.0);
        click_at(&mut h, between);
        h.run_steps(2);
        let s = &h.state().state;
        assert_eq!(s.window, follow, "select mode {select_mode}");
        assert_eq!(s.selection, None);
        assert_eq!(s.note, None);
        assert_eq!(clicked(&h), None);
        if select_mode {
            continue;
        }
        h.state_mut().cursors = Some(Cursors::default());
        click_at(&mut h, between);
        let ticks = h.state().cursors.as_ref().unwrap().ticks();
        let off = ticks[0].map(|t| (t - 12 * SECOND).abs());
        assert!(off.is_some_and(|d| d < 100 * MS), "{ticks:?}");
        h.state_mut().cursors = Some(Cursors::default());
        let at = label_at(&h, "a span").center();
        click_at(&mut h, at);
        assert_eq!(clicked(&h).map(|c| c.id), Some("span".to_owned()));
        assert_eq!(h.state().cursors.as_ref().unwrap().ticks(), [None, None]);
    }
}

/// The x of each hair rule drawn from the lane's foot to the rows' foot, left to right.
fn rules(h: &Harness<'_, Host>) -> Vec<f32> {
    let (l, hair) = (drawn(h).layout, palette().hair);
    let top = l.notes.expect("the lane").bottom();
    let foot = (l.traces.iter().chain(&l.lanes))
        .map(|r| r.bottom())
        .fold(f32::MIN, f32::max);
    let mut xs: Vec<f32> = (shapes(h).into_iter())
        .filter_map(|s| match s.shape {
            Shape::LineSegment {
                points: [a, b],
                stroke,
            } if stroke.color == hair
                && a.x == b.x
                && (a.y.min(b.y) - top).abs() < 0.5
                && (a.y.max(b.y) - foot).abs() < 0.5 =>
            {
                Some(a.x)
            }
            _ => None,
        })
        .collect();
    xs.sort_by(f32::total_cmp);
    xs
}

/// The colour the label `words` was drawn in.
fn ink_of(h: &Harness<'_, Host>, words: &str) -> Color32 {
    (shapes(h).into_iter())
        .find_map(|s| match s.shape {
            Shape::Text(t) if t.galley.text() == words => {
                Some(t.galley.job.sections[0].format.color)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("{words} drawn"))
}

/// The focused note, which a host sets, is drawn in ink, the others in ink-2, and its bounds are
/// ruled across the rows; so are the hovered note's. With `note_rules`, every note's bounds are,
/// and the hovered span is washed across the rows.
#[test]
fn the_focused_and_the_hovered_notes_have_their_bounds_ruled_across_the_rows() {
    let mut h = annotated(&fixture(), FOCUS, 4 * SECOND..6 * SECOND);
    let near = |got: Vec<f32>, want: &[i64], h: &Harness<'_, Host>| {
        let want: Vec<f32> = want.iter().map(|&t| x_at(h, t)).collect();
        assert!(
            got.len() == want.len() && got.iter().zip(&want).all(|(g, w)| (g - w).abs() < 1.0),
            "{got:?} against {want:?}"
        );
    };
    assert!(rules(&h).is_empty(), "{:?}", rules(&h));
    assert_eq!(ink_of(&h, "a span"), palette().ink_2);
    h.state_mut().state.note = Some("span".into());
    h.run_steps(2);
    near(rules(&h), &[4_630_000, 4_910_000], &h);
    assert_eq!(ink_of(&h, "a span"), palette().ink);
    assert_eq!(ink_of(&h, "a point"), palette().ink_2);
    // The point hovered: its tick ruled too.
    h.event(egui::Event::PointerMoved(label_at(&h, "a point").center()));
    h.run_steps(2);
    near(rules(&h), &[4_630_000, 4_910_000, 5_270_000], &h);
    // Off the lane, every note's with `note_rules`.
    h.state_mut().note_rules = true;
    h.event(egui::Event::PointerMoved(pos2(
        x_at(&h, 5 * SECOND),
        lane(&h).bottom() + 40.0,
    )));
    h.run_steps(2);
    let every = [4_630_000, 4_910_000, 5_270_000, 5_530_000, 5_770_000];
    near(rules(&h), &every, &h);
    // A span hovered, washed from the first row's top to the last's foot.
    h.event(egui::Event::PointerMoved(label_at(&h, "later").center()));
    h.run_steps(2);
    let l = drawn(&h).layout;
    let (x0, x1) = (x_at(&h, 5_530_000), x_at(&h, 5_770_000));
    let rows = l.order.len();
    assert!(rows > 1);
    let foot = (l.traces.iter().chain(&l.lanes))
        .map(|r| r.bottom())
        .fold(f32::MIN, f32::max);
    let washed = (shapes(&h).into_iter()).any(|s| match s.shape {
        Shape::Rect(r) if r.fill == palette().wash => {
            (r.rect.left() - x0).abs() < 1.0
                && (r.rect.right() - x1).abs() < 1.0
                && (r.rect.top() - l.notes.unwrap().bottom()).abs() < 0.5
                && (r.rect.bottom() - foot).abs() < 0.5
        }
        _ => false,
    });
    assert!(washed, "no wash over {x0}..{x1} across the rows");
    // Without `note_rules`, no wash across the rows.
    h.state_mut().note_rules = false;
    h.run_steps(2);
    let across = (shapes(&h).into_iter()).any(|s| match s.shape {
        Shape::Rect(r) if r.fill == palette().wash => {
            r.rect.bottom() > l.notes.unwrap().bottom() + 1.0
        }
        _ => false,
    });
    assert!(!across, "a wash across the rows without note_rules");
    // The focused span from before the window: its end ruled, its start, off the plot, not.
    h.state_mut().state.window = Window::At(4_700_000..6 * SECOND);
    answered(&mut h, 4_700_000..6 * SECOND);
    h.event(egui::Event::PointerMoved(pos2(
        x_at(&h, 5 * SECOND),
        lane(&h).bottom() + 40.0,
    )));
    h.run_steps(2);
    near(rules(&h), &[4_910_000], &h);
}

/// A point near the recording's start is shown with the window held inside the recording; in a
/// recording short enough, a point's window is ten of the closest span the view shows either
/// side, the zoom's least: a point per 40 of the plot's points.
#[test]
fn a_point_is_shown_inside_the_recording_and_at_least_ten_closest_spans_wide() {
    let early = "[[annotation]]\nid = \"early\"\nstart = 1_000\nlabel = \"early\"\n";
    let mut h = annotated(&fixture(), early, 0..2 * SECOND);
    let at = label_at(&h, "early").center();
    click_at(&mut h, at);
    // 10 ms either side of 1 ms, moved inside the recording.
    assert_eq!(h.state().state.window, Window::At(0..20 * MS));
    // 100 ms long: a two-thousandth is 50 ticks, less than ten of the closest span.
    let short = Capture::new(1000, 100, |_| 350_000);
    let mid = "[[annotation]]\nid = \"mid\"\nstart = 50_000\nlabel = \"mid\"\n";
    let mut h = annotated(&short, mid, 0..100 * MS);
    let at = label_at(&h, "mid").center();
    click_at(&mut h, at);
    let closest = (drawn(&h).layout.plot.width() / 40.0).ceil() as i64;
    assert!(closest * 10 > 50, "{closest}");
    let pad = 10 * closest;
    assert_eq!(
        h.state().state.window,
        Window::At(50_000 - pad..50_000 + pad)
    );
}
