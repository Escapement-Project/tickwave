//! Shaping the rows (`Graph::shaping`): each row drawn at its channel's move, from the answer
//! held while the moved recording's is on the way and from that answer once it lands, an overlaid
//! row's traces each at its own, its lost time with them; a trace fitting what its row shows; the
//! parts a trim leaves out faded; a paint or a note moved with its channels; the probe
//! reading no row drawn moved from an answer read before the move, nor a pulse measured before
//! it; the moves given to the viewer in the frame they change, or once a grip lets go of them;
//! the sketch, a reopen and a recording being written read moved. And the names a host shows
//! channels under (`Graph::names`).

use egui::{Pos2, Rect, Shape};
use egui_kittest::kittest::Queryable;

use super::live::Live;
use super::*;
use crate::graph::hold_moves;
use crate::{ShapeState, TraceState, Window};

/// Ticks a column of verge's fixture: the window holds the plot's columns at this many ticks
/// each, so a move of a whole number of them draws the same columns moved.
pub(super) const PER: i64 = 2 * MS;
pub(super) const GREEN: Color32 = Color32::from_rgb(0, 200, 0);
const BLUE: Color32 = Color32::from_rgb(0, 0, 230);

/// Verge's fixture with DIO3 high while the current is, 30 ms from each second; V and I lost
/// from 1.4 s to 1.45 s, and DIO3's edges from 1.5 s to 1.6 s.
pub(super) fn pulsed() -> Capture {
    let mut cap = fixture();
    cap.dio = true;
    cap.lost = std::iter::once(1_400..1_450).collect();
    cap.dio_gaps = std::iter::once(1_500 * MS..1_600 * MS).collect();
    cap
}

/// The window from tick 0 holding the plot's columns at `per` ticks each, as the plot is laid out
/// once what the host changed is drawn, its answer landed and drawn.
pub(super) fn align(h: &mut Harness<'_, Host>, per: i64) {
    h.run_steps(2);
    let columns = drawn(h).layout.plot.width().round() as i64;
    let window = 0..columns * per;
    h.state_mut().state.window = Window::At(window.clone());
    answered(h, window);
    // Where the host changed its lanes and the window is the same, that can be the answer from before.
    stepped(h, "an answer with every lane", |h| {
        let lanes = &h.state().lanes;
        (viewer(h).held()).is_some_and(|x| lanes.iter().all(|c| x.request.channels.contains(c)))
    });
    h.run_steps(2);
}

/// A harness showing `file` through a gate, keeping decoded data where `keep`, its rows shaped,
/// over a window of `PER` a column from tick 0, its answer landed and drawn.
pub(super) fn shaped(file: Vec<u8>, keep: bool) -> (Harness<'static, Host>, Arc<Gate>) {
    let state = ViewState {
        window: Window::At(0..2 * SECOND),
        ..ViewState::default()
    };
    let (mut h, gate) = showing(file, state, keep);
    h.state_mut().shape = Some(ShapeState::default());
    wait(&mut h);
    align(&mut h, PER);
    (h, gate)
}

pub(super) fn shape<'h>(h: &'h mut Harness<'_, Host>) -> &'h mut ShapeState {
    h.state_mut().shape.as_mut().expect("a shape")
}

pub(super) fn graph_id(h: &Harness<'_, Host>) -> egui::Id {
    h.state().id.expect("a graph")
}

/// Where tick `t` lies across the plot as last drawn, as the graph's view places it.
pub(super) fn x_of(h: &Harness<'_, Host>, t: i64) -> f32 {
    let s = drawn(h);
    let (plot, w) = (s.layout.plot, s.window);
    let per = (w.end - w.start) as f64 / f64::from(plot.width());
    plot.left() + ((t - w.start) as f64 / per) as f32
}

/// The x span of the plot clear of the columns a move of `dx` points brings in from past the
/// window's ends, and of the lines' ends.
pub(super) fn inside(h: &Harness<'_, Host>, dx: f32) -> Range<f32> {
    let plot = drawn(h).layout.plot;
    match dx > 0.0 {
        true => plot.left() + dx + 4.0..plot.right() - 4.0,
        false => plot.left() + 4.0..plot.right() + dx - 4.0,
    }
}

pub(super) const EVERYWHERE: Range<f32> = f32::NEG_INFINITY..f32::INFINITY;

/// The corners of every mesh clipped to `rect` in a colour `colour` takes: a row's lines and
/// fills, sorted by x.
pub(super) fn corners_if(
    h: &Harness<'_, Host>,
    rect: Rect,
    colour: impl Fn(Color32) -> bool,
) -> Vec<Pos2> {
    let mut out: Vec<Pos2> = (shapes(h).iter())
        .filter(|s| s.clip_rect == rect)
        .filter_map(|s| match &s.shape {
            Shape::Mesh(mesh) => Some(
                (mesh.vertices.iter())
                    .filter(|v| colour(v.color))
                    .map(|v| v.pos)
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect();
    out.sort_by(|a, b| a.x.total_cmp(&b.x));
    out
}

pub(super) fn corners(h: &Harness<'_, Host>, rect: Rect) -> Vec<Pos2> {
    corners_if(h, rect, |_| true)
}

/// Whether `drawn` is `from` moved `dx` points along x, over the x span `within`: each corner of
/// either there has one of the other within a hundredth of a point. Both sorted by x.
pub(super) fn moved_by(
    from: &[Pos2],
    drawn: &[Pos2],
    dx: f32,
    within: Range<f32>,
) -> Result<(), String> {
    let moved: Vec<Pos2> = from.iter().map(|p| Pos2::new(p.x + dx, p.y)).collect();
    let near = |p: Pos2, set: &[Pos2]| {
        let i = set.partition_point(|q| q.x < p.x - 0.01);
        set[i..]
            .iter()
            .take_while(|q| q.x <= p.x + 0.01)
            .any(|q| (q.y - p.y).abs() < 0.01)
    };
    let mut seen = 0;
    for (set, other, what) in [(&moved[..], drawn, "moved"), (drawn, &moved[..], "drawn")] {
        for &p in set.iter().filter(|p| within.contains(&p.x)) {
            seen += 1;
            if !near(p, other) {
                return Err(format!("{p:?} {what} has no match"));
            }
        }
    }
    match seen {
        0 => Err("no corner within".into()),
        _ => Ok(()),
    }
}

/// Whether `drawn` is `from` moved `dx` points along x, rect for rect, within a hundredth.
pub(super) fn rects_moved(from: &[Rect], drawn: &[Rect], dx: f32) -> bool {
    from.len() == drawn.len()
        && (from.iter().zip(drawn)).all(|(a, b)| {
            let a = a.translate(egui::vec2(dx, 0.0));
            (a.min - b.min).length() < 0.01 && (a.max - b.max).length() < 0.01
        })
}

/// The colour lost time and a lane's gaps are shaded in.
fn lost_shade() -> Color32 {
    let p = palette();
    p.attention_fill.gamma_multiply(p.shade)
}

/// The x spans of the clips of shapes drawing in `colour` inside `rect`: a painted stretch's.
fn painted(h: &Harness<'_, Host>, rect: Rect, colour: Color32) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = (shapes(h).iter())
        .filter(|s| rect.contains_rect(s.clip_rect))
        .filter(|s| match &s.shape {
            Shape::Mesh(mesh) => mesh.vertices.iter().any(|v| v.color == colour),
            _ => false,
        })
        .map(|s| (s.clip_rect.left(), s.clip_rect.right()))
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.dedup();
    out
}

/// The ends of each bracket the lane of notes draws, a span note's.
fn brackets(h: &Harness<'_, Host>) -> Vec<(f32, f32)> {
    let lane = drawn(h).layout.notes.expect("the lane of notes");
    (shapes(h).iter())
        .filter(|s| s.clip_rect == lane)
        .filter_map(|s| match &s.shape {
            Shape::Path(p) if p.points.len() == 4 => Some((p.points[0].x, p.points[3].x)),
            _ => None,
        })
        .collect()
}

/// The left of the text `words` painted.
fn left_of(h: &Harness<'_, Host>, words: &str) -> f32 {
    let found = texts(h).into_iter().find(|(t, _)| t == words);
    found.unwrap_or_else(|| panic!("{words:?} drawn")).1.left()
}

/// The texts painted left of the plot: the names column's.
fn gutter(h: &Harness<'_, Host>) -> Vec<String> {
    let left = drawn(h).layout.plot.left();
    (texts(h).into_iter())
        .filter(|(_, r)| r.right() <= left)
        .map(|(t, _)| t)
        .collect()
}

/// The moves a graph last gave the viewer, none before it shapes.
pub(super) fn asked(h: &Harness<'_, Host>) -> Vec<(usize, i64)> {
    viewer(h).asked().map_or_else(Vec::new, |m| m.to_vec())
}

/// The moved recording's query held at `gate`, the frames drawn meanwhile.
pub(super) fn held_back(h: &mut Harness<'_, Host>, gate: &Arc<Gate>) {
    stepped(h, "the moved recording's query held", |_| {
        gate.holding() > 0
    });
    h.run_steps(2);
}

/// Frames until the answer held was read with the moves the viewer was last given, some, then
/// two drawn with it.
pub(super) fn landed_moved(h: &mut Harness<'_, Host>) {
    stepped(h, "an answer read moved", |h| {
        (viewer(h).held()).is_some_and(|x| *x.moves == asked(h) && !x.moves.is_empty())
    });
    h.run_steps(2);
}

#[test]
fn each_row_draws_at_its_move_from_the_answer_held_then_from_the_moved_recordings() {
    let (mut h, gate) = shaped(pulsed().write(), false);
    let _opens = Opens(Arc::clone(&gate));
    let l = drawn(&h).layout;
    let (trace, flat, lane) = (l.traces[0], l.lanes[0], l.lanes[3]);
    let rows = [trace, flat, lane];
    let before: Vec<Vec<Pos2>> = rows.iter().map(|&r| corners(&h, r)).collect();
    let shaded = |h: &Harness<'_, Host>| rows.map(|r| rects_of(h, r, lost_shade()));
    let shaded_before = shaded(&h);
    assert!(!shaded_before[0].is_empty() && !shaded_before[2].is_empty());
    let y = drawn(&h).y;
    let (di, dl) = (150 * PER, -100 * PER);
    let (dxi, dxl) = (x_of(&h, di) - x_of(&h, 0), x_of(&h, dl) - x_of(&h, 0));

    gate.close();
    shape(&mut h).set_offset(I, di);
    shape(&mut h).set_offset(DIO3, dl);
    held_back(&mut h, &gate);
    assert_eq!(asked(&h), [(I, di), (DIO3, dl)]);
    assert!(viewer(&h).held().unwrap().moves.is_empty());
    let flight: Vec<Vec<Pos2>> = rows.iter().map(|&r| corners(&h, r)).collect();
    moved_by(&before[0], &flight[0], dxi, inside(&h, dxi)).unwrap();
    moved_by(&before[2], &flight[2], dxl, inside(&h, dxl)).unwrap();
    moved_by(&before[1], &flight[1], 0.0, EVERYWHERE).unwrap();
    // Unmoved, the moved rows aren't what was drawn.
    assert!(moved_by(&before[0], &flight[0], 0.0, inside(&h, dxi)).is_err());
    assert!(moved_by(&before[2], &flight[2], 0.0, inside(&h, dxl)).is_err());
    let shaded_flight = shaded(&h);
    for (k, dx) in [(0, dxi), (2, dxl)] {
        let (a, b) = (&shaded_before[k], &shaded_flight[k]);
        assert!(
            rects_moved(a, b, dx),
            "row {k}: {a:?} moved {dx} against {b:?}"
        );
    }
    assert_eq!(drawn(&h).y, y);

    gate.open();
    landed_moved(&mut h);
    let after: Vec<Vec<Pos2>> = rows.iter().map(|&r| corners(&h, r)).collect();
    for (k, (flight, after)) in flight.iter().zip(&after).enumerate() {
        moved_by(flight, after, 0.0, EVERYWHERE).unwrap_or_else(|e| panic!("row {k}: {e}"));
    }
    let shaded_after = shaded(&h);
    for k in 0..3 {
        let (a, b) = (&shaded_flight[k], &shaded_after[k]);
        assert!(rects_moved(a, b, 0.0), "row {k}: {a:?} against {b:?}");
    }
    assert_eq!(drawn(&h).y, y);
    let length = viewer(&h).recording(|r| r.length());
    assert_eq!(length, pulsed().length() + di);
}

#[test]
fn a_moved_trace_fits_the_values_its_row_shows_at_its_move() {
    // One pulse, at 0.5 s: a move of 0.6 s earlier takes it out of the window.
    let pulse = Capture::new(1000, 20_000, |i| {
        if (500..530).contains(&i) {
            3_000_000
        } else {
            350_000
        }
    });
    let (mut h, _gate) = shaped(pulse.write(), true);
    let before = drawn(&h).y;
    hold_moves(&h.ctx, graph_id(&h), true);
    shape(&mut h).set_offset(I, -300 * PER);
    h.run_steps(2);
    let flight = drawn(&h).y;
    assert!(flight.1 < before.1 / 4.0, "{flight:?} against {before:?}");
    hold_moves(&h.ctx, graph_id(&h), false);
    landed_moved(&mut h);
    assert_eq!(drawn(&h).y, flight);
}

/// The rails in one row on one scale, V3 in the `verge` series.
const RAILS_V3: &str = "[[overlay]]\nlabel = \"Rails\"\nscale = \"shared\"\n\
     traces = [{ channel = \"V5\" }, { channel = \"V3\", series = \"verge\" }, { channel = \"V1\" }]\n\n";

#[test]
fn each_trace_of_an_overlaid_row_draws_at_its_own_move_under_the_name_given_it() {
    let per = 20;
    let mut h = overlaid(Some(&overlaid_sidecar(RAILS_V3)), &[V5, V3, V1], 0..20_000);
    let host = h.state_mut();
    host.palette.series.insert("verge".into(), GREEN);
    host.shape = Some(ShapeState::default());
    host.names = vec![(V3, "Middle rail")];
    align(&mut h, per);
    let row = drawn(&h).layout.traces[0];
    let red = palette().trace.unwrap();
    let (v5, v3) = (
        corners_if(&h, row, |c| c == red),
        corners_if(&h, row, |c| c == GREEN),
    );
    assert!(
        gutter(&h).iter().any(|t| t == "Middle rail"),
        "{:?}",
        gutter(&h)
    );
    assert!(!gutter(&h).iter().any(|t| t == "V3"), "{:?}", gutter(&h));

    hold_moves(&h.ctx, graph_id(&h), true);
    let d = 100 * per;
    shape(&mut h).set_offset(V3, d);
    h.run_steps(2);
    let dx = x_of(&h, d) - x_of(&h, 0);
    let flight = corners_if(&h, row, |c| c == GREEN);
    moved_by(&v3, &flight, dx, inside(&h, dx)).unwrap();
    assert!(moved_by(&v3, &flight, 0.0, inside(&h, dx)).is_err());
    moved_by(&v5, &corners_if(&h, row, |c| c == red), 0.0, EVERYWHERE).unwrap();
    h.event(egui::Event::PointerMoved(row.center()));
    h.run_steps(2);
    assert!(drawn(&h).reading.is_none(), "a moved trace's row read");

    hold_moves(&h.ctx, graph_id(&h), false);
    landed_moved(&mut h);
    moved_by(
        &flight,
        &corners_if(&h, row, |c| c == GREEN),
        0.0,
        EVERYWHERE,
    )
    .unwrap();
    assert!(
        drawn(&h).reading.is_some(),
        "its answer moved, the row reads"
    );
    h.get_by_label_contains("Middle rail ");
    h.get_by_label_contains("Scale of Rails (V5, Middle rail, V1)");
}

/// V and I in one row, each on its own scale, I in the `verge` series.
const V_AND_I: &str = "[[overlay]]\nscale = \"own\"\n\
     traces = [{ channel = \"V\" }, { channel = \"I\", series = \"verge\" }]\n\n";

#[test]
fn an_overlaid_row_shades_each_traces_lost_time_at_its_move() {
    let (mut h, _gate) = shaped(bundled(&pulsed(), "1.2", V_AND_I), true);
    h.state_mut().traces = vec![TraceState::new(0), TraceState::new(I)];
    align(&mut h, PER);
    let row = drawn(&h).layout.traces[0];
    assert!(
        drawn(&h).layout.overlaid_of(1).is_some(),
        "V and I in one row"
    );
    // V's and I's lost time is the same span: one band.
    let lost = rects_of(&h, row, lost_shade());
    assert_eq!(lost.len(), 1, "{lost:?}");
    hold_moves(&h.ctx, graph_id(&h), true);
    let d = 100 * PER;
    shape(&mut h).set_offset(I, d);
    h.run_steps(2);
    let dx = x_of(&h, d) - x_of(&h, 0);
    let shaded = rects_of(&h, row, lost_shade());
    let wanted = [lost[0], lost[0].translate(egui::vec2(dx, 0.0))];
    assert!(
        rects_moved(&wanted, &shaded, 0.0),
        "{shaded:?} against {wanted:?}"
    );
}

#[test]
fn a_trimmed_row_fades_outside_its_kept_span_moved_with_it_over_its_data() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    shape(&mut h).set_offset(DIO3, 100 * PER);
    shape(&mut h).set_keep(DIO3, Some(200 * PER..500 * PER));
    shape(&mut h).set_keep(I, Some(-10 * SECOND..300 * PER));
    landed_moved(&mut h);
    let l = drawn(&h).layout;
    let veil = palette().surface.gamma_multiply(0.7);
    let span = |r: Rect, a: f32, b: f32| Rect::from_x_y_ranges(a..=b, r.y_range());
    let lane = l.lanes[3];
    let faded = rects_of(&h, lane, veil);
    let kept = (x_of(&h, 300 * PER), x_of(&h, 600 * PER));
    let wanted = [
        span(lane, lane.left(), kept.0),
        span(lane, kept.1, lane.right()),
    ];
    assert!(
        rects_moved(&wanted, &faded, 0.0),
        "{faded:?} against {wanted:?}"
    );
    // A kept span reaching past the plot's left fades its right alone.
    let trace = l.traces[0];
    let faded = rects_of(&h, trace, veil);
    let wanted = [span(trace, x_of(&h, 300 * PER), trace.right())];
    assert!(
        rects_moved(&wanted, &faded, 0.0),
        "{faded:?} against {wanted:?}"
    );
    for (k, &other) in l.lanes[..3].iter().enumerate() {
        assert!(rects_of(&h, other, veil).is_empty(), "lane {k}");
    }
    // Over each row's lines and fills.
    let all = shapes(&h);
    for row in [lane, trace] {
        let last_line =
            (all.iter()).rposition(|s| s.clip_rect == row && matches!(s.shape, Shape::Mesh(_)));
        let first_veil = all.iter().position(|s| {
            s.clip_rect == row && matches!(&s.shape, Shape::Rect(r) if r.fill == veil)
        });
        assert!(first_veil > last_line, "{first_veil:?} over {last_line:?}");
    }

    shape(&mut h).set_keep(DIO3, None);
    h.run_steps(2);
    assert!(rects_of(&h, lane, veil).is_empty());
}

/// Roles for the paints, `alone` green and `both` blue; a paint on DIO3 alone and one on DIO3 and
/// DIO2; a point note on DIO3, a span note on it, and a point note on every channel.
const PAINTED: &str = "[[role]]\nname = \"alone\"\ncolour = \"#00c800\"\n\n\
     [[role]]\nname = \"both\"\ncolour = \"#0000e6\"\n\n\
     [[annotation]]\nid = \"p1\"\nstart = 1_000_000\nend = 1_200_000\nchannels = [\"DIO3\"]\npaint = \"alone\"\n\n\
     [[annotation]]\nid = \"p2\"\nstart = 400_000\nend = 600_000\nchannels = [\"DIO3\", \"DIO2\"]\npaint = \"both\"\n\n\
     [[annotation]]\nid = \"n1\"\nstart = 900_000\nlabel = \"one channel\"\nchannels = [\"DIO3\"]\n\n\
     [[annotation]]\nid = \"n2\"\nstart = 1_300_000\nend = 1_400_000\nlabel = \"a span\"\nchannels = [\"DIO3\"]\n\n\
     [[annotation]]\nid = \"n3\"\nstart = 300_000\nlabel = \"every channel\"\n\n";

#[test]
fn a_paint_or_a_note_moves_with_its_channel_and_one_on_channels_apart_stays() {
    let (mut h, gate) = shaped(bundled(&fixture(), "1", PAINTED), false);
    let _opens = Opens(Arc::clone(&gate));
    let lane = drawn(&h).layout.lanes[3];
    let d = 100 * PER;
    let within =
        |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() <= 1.0 && (a.1 - b.1).abs() <= 1.0;
    let at = |h: &Harness<'_, Host>, from: i64, to: i64| (x_of(h, from), x_of(h, to));
    assert!(within(
        painted(&h, lane, GREEN)[0],
        at(&h, SECOND, 1_200 * MS)
    ));
    assert_eq!(brackets(&h).len(), 1);
    assert!(within(brackets(&h)[0], at(&h, 1_300 * MS, 1_400 * MS)));
    let (one, every) = (left_of(&h, "one channel"), left_of(&h, "every channel"));
    let dx = x_of(&h, d) - x_of(&h, 0);

    gate.close();
    shape(&mut h).set_offset(DIO3, d);
    held_back(&mut h, &gate);
    let check = |h: &Harness<'_, Host>, when: &str| {
        let green = painted(h, lane, GREEN);
        let moved = at(h, SECOND + d, 1_200 * MS + d);
        assert!(
            green.len() == 1 && within(green[0], moved),
            "{when}: {green:?} against {moved:?}"
        );
        let blue = painted(h, lane, BLUE);
        let still = at(h, 400 * MS, 600 * MS);
        assert!(
            blue.len() == 1 && within(blue[0], still),
            "{when}: {blue:?} against {still:?}"
        );
        let moved = left_of(h, "one channel") - one;
        assert!((moved - dx).abs() <= 1.0, "{when}: {moved} against {dx}");
        let (span, wanted) = (brackets(h), at(h, 1_300 * MS + d, 1_400 * MS + d));
        assert!(
            span.len() == 1 && within(span[0], wanted),
            "{when}: {span:?} against {wanted:?}"
        );
        assert_eq!(left_of(h, "every channel"), every, "{when}");
    };
    check(&h, "drawn from the answer held");
    gate.open();
    landed_moved(&mut h);
    check(&h, "drawn from the moved recording's");
}

/// A note goes with its recording as that is aligned, whatever moves one of its channels has: it's
/// there in a window that is nowhere near where the file has it.
#[test]
fn a_note_is_read_where_its_recordings_alignment_has_it() {
    let (mut h, _gate) = shaped(bundled(&fixture(), "1", PAINTED), false);
    let all = viewer(&h).recording(|r| (0..r.channels().len()).collect());
    let shape = shape(&mut h);
    shape.set_groups(vec![("one".into(), all)]);
    shape.set_align(0, SECOND);
    shape.set_offset(DIO3, PER);
    h.state_mut().state.window = Window::At(1_250 * MS..1_350 * MS);
    landed_moved(&mut h);
    let off = left_of(&h, "every channel") - x_of(&h, 1_300 * MS);
    assert!((0.0..20.0).contains(&off), "{off} from where it lies");
}

/// The answer held was read with DIO3 moved alone: a paint on DIO3 and DIO2 goes with them once DIO2
/// has come after, and the note on every channel once they all have.
#[test]
fn a_paint_or_a_note_on_several_channels_goes_with_them_once_they_lie_alike() {
    let (mut h, gate) = shaped(bundled(&fixture(), "1", PAINTED), false);
    let _opens = Opens(Arc::clone(&gate));
    let lane = drawn(&h).layout.lanes[3];
    let d = 100 * PER;
    let every = left_of(&h, "every channel");
    let dx = x_of(&h, d) - x_of(&h, 0);
    shape(&mut h).set_offset(DIO3, d);
    landed_moved(&mut h);
    let check = |h: &Harness<'_, Host>, (paint, note): (i64, f32), when: &str| {
        let blue = painted(h, lane, BLUE);
        let (from, to) = (x_of(h, 400 * MS + paint), x_of(h, 600 * MS + paint));
        assert!(
            blue.len() == 1 && (blue[0].0 - from).abs() <= 1.0 && (blue[0].1 - to).abs() <= 1.0,
            "{when}: {blue:?} against {from} to {to}"
        );
        let moved = left_of(h, "every channel") - every;
        assert!(
            (moved - note).abs() <= 1.0,
            "{when}: {moved} against {note}"
        );
    };
    check(&h, (0, 0.0), "the two apart");
    let rest: Vec<usize> = (0..DIO3 - 1).chain([DIO3 + 1]).collect();
    for (channels, note, when) in [
        (vec![DIO3 - 1], 0.0, "the two"),
        (rest, dx, "every channel"),
    ] {
        gate.close();
        for c in channels {
            shape(&mut h).set_offset(c, d);
        }
        held_back(&mut h, &gate);
        check(&h, (d, note), &format!("{when}, from the answer held"));
        gate.open();
        landed_moved(&mut h);
        check(
            &h,
            (d, note),
            &format!("{when}, from the moved recording's"),
        );
    }
}

/// A note goes with the recording that its channels are of, and by their own moves where those are
/// alike; of its channels, by those that Save takes, where it takes any.
#[test]
fn a_note_goes_with_its_recording_and_by_the_channels_taken() {
    let (h, _gate) = shaped(fixture().write(), false);
    let channels = viewer(&h).recording(|r| r.channels().to_vec());
    let named =
        |on: &[usize]| -> Vec<String> { on.iter().map(|&c| channels[c].name.clone()).collect() };
    let mut shape = ShapeState::default();
    let goes = |shape: &ShapeState, on: &[usize], measure: Option<usize>| {
        let measure = measure.map(|c| &*channels[c].name);
        shape.note_moves(&channels).of(&named(on), measure)
    };
    assert_eq!(goes(&shape, &[1], None), 0);
    let two = vec![("one".into(), vec![0, 1]), ("two".into(), vec![2, 3])];
    shape.set_groups(two);
    shape.set_align(1, 1000);
    shape.set_offset(0, 10);
    shape.set_offset(3, 30);
    for (on, measure, by) in [
        (&[0][..], None, 10),
        (&[0, 1], None, 0),
        (&[0, 1], Some(0), 10),
        (&[2], None, 1000),
        (&[3], None, 1030),
        (&[2, 3], None, 1000),
        (&[2, 3], Some(3), 1030),
        (&[1, 2], None, 0),
        (&[1, 2], Some(2), 1000),
        (&[], None, 0),
    ] {
        assert_eq!(goes(&shape, on, measure), by, "{on:?} by {measure:?}");
    }
    shape.set_left_out(vec![2]);
    for (on, measure, by) in [
        (&[2, 3][..], None, 1030),
        (&[2, 3], Some(2), 1030),
        (&[1, 2], None, 0),
        (&[2], None, 1000),
    ] {
        assert_eq!(
            goes(&shape, on, measure),
            by,
            "{on:?} by {measure:?}, 2 left out"
        );
    }
}

#[test]
fn the_probe_reads_no_row_drawn_moved_from_an_answer_read_before_the_move() {
    let (mut h, gate) = shaped(pulsed().write(), false);
    let _opens = Opens(Arc::clone(&gate));
    let l = drawn(&h).layout;
    let at = |r: Rect| Pos2::new(l.plot.left() + 100.0, r.center().y);
    let rows = [
        ("the trace", l.traces[0]),
        ("DIO0", l.lanes[0]),
        ("DIO3", l.lanes[3]),
    ];
    let read = |h: &mut Harness<'_, Host>, r: Rect| {
        h.event(egui::Event::PointerMoved(at(r)));
        h.run_steps(2);
        drawn(h).reading.is_some()
    };
    for (name, r) in rows {
        assert!(read(&mut h, r), "{name} unread");
    }
    gate.close();
    shape(&mut h).set_offset(I, 30 * PER);
    shape(&mut h).set_offset(DIO3, 30 * PER);
    held_back(&mut h, &gate);
    for (name, r) in rows {
        assert_eq!(read(&mut h, r), name == "DIO0", "{name}");
    }
    gate.open();
    landed_moved(&mut h);
    for (name, r) in rows {
        assert!(read(&mut h, r), "{name} unread, its answer moved");
    }
}

/// Frames, ten seconds at most, until the probe reads a high pulse's width: that reading's first
/// line.
fn measured(h: &mut Harness<'_, Host>) -> String {
    let t = Instant::now();
    loop {
        h.step();
        let first = drawn(h).reading.and_then(|r| r.lines.first().cloned());
        if let Some(line) = first.filter(|l| l.starts_with("high ")) {
            return line;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "no pulse measured");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_pulse_measured_before_a_move_isnt_read_after_it() {
    // DIO3 high from 2 s to 5 s and from 8 s to 9 s: 5 s earlier, the second holds 3.05 s.
    let mut cap = Capture::new(1000, 20_000, |i| {
        if (2_000..5_000).contains(&i) || (8_000..9_000).contains(&i) {
            3_000_000
        } else {
            350_000
        }
    });
    cap.dio = true;
    let window = 3_000 * MS..3_100 * MS;
    let state = ViewState {
        window: Window::At(window.clone()),
        ..ViewState::default()
    };
    let (mut h, _gate) = showing(cap.write(), state, true);
    h.state_mut().shape = Some(ShapeState::default());
    answered(&mut h, window);
    let at = Pos2::new(x_of(&h, 3_050 * MS), drawn(&h).layout.lanes[3].center().y);
    h.event(egui::Event::PointerMoved(at));
    let before = measured(&mut h);
    assert!(before.starts_with("high 3"), "{before}");
    shape(&mut h).set_offset(DIO3, -5 * SECOND);
    landed_moved(&mut h);
    let after = measured(&mut h);
    assert!(after.starts_with("high 1"), "{after}");
}

#[test]
fn a_move_goes_to_the_viewer_in_the_frame_it_is_made_and_waits_while_a_grip_holds_it() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    let id = graph_id(&h);
    let lane = drawn(&h).layout.lanes[3];
    let before = corners(&h, lane);
    let issued = viewer(&h).issued();
    h.run_steps(2);
    assert!(asked(&h).is_empty());
    assert_eq!(viewer(&h).issued(), issued, "no move, nothing asked");
    // A channel the recording doesn't have isn't asked for.
    shape(&mut h).set_offset(99, 50 * PER);
    h.run_steps(2);
    assert!(asked(&h).is_empty());
    assert_eq!(viewer(&h).failure(), None);
    shape(&mut h).set_offset(99, 0);

    shape(&mut h).set_offset(DIO3, 50 * PER);
    h.step();
    assert_eq!(asked(&h), [(DIO3, 50 * PER)]);
    assert!(
        viewer(&h).issued() > issued,
        "asked again in the same frame"
    );
    landed_moved(&mut h);

    hold_moves(&h.ctx, id, true);
    shape(&mut h).set_offset(DIO3, 80 * PER);
    h.run_steps(3);
    assert_eq!(asked(&h), [(DIO3, 50 * PER)], "held back");
    assert_eq!(*viewer(&h).held().unwrap().moves, [(DIO3, 50 * PER)]);
    let dx = x_of(&h, 80 * PER) - x_of(&h, 0);
    moved_by(&before, &corners(&h, lane), dx, inside(&h, dx)).unwrap();

    hold_moves(&h.ctx, id, false);
    h.step();
    assert_eq!(asked(&h), [(DIO3, 80 * PER)], "let go");
    landed_moved(&mut h);

    shape(&mut h).set_offset(DIO3, 0);
    h.step();
    assert!(asked(&h).is_empty());
    stepped(&mut h, "an answer read unmoved", |h| {
        viewer(h).held().is_some_and(|x| x.moves.is_empty())
    });
    h.run_steps(2);
    moved_by(&before, &corners(&h, lane), 0.0, EVERYWHERE).unwrap();
}

#[test]
fn a_sketch_drawn_before_the_first_answer_is_read_moved() {
    let gate = Arc::new(Gate::default());
    let mut h = harness(ViewState {
        window: Window::At(0..2 * SECOND),
        ..ViewState::default()
    });
    let mut shaped = ShapeState::default();
    shaped.set_offset(DIO3, 100 * PER);
    h.state_mut().shape = Some(shaped);
    h.state_mut().viewer = Some(gated(&h.ctx, pulsed().write(), &gate, false));
    // Dropped before the harness, so the viewer's thread isn't left waiting at the gate.
    let _opens = Opens(Arc::clone(&gate));
    gate.close();
    stepped(&mut h, "a sketch", |h| viewer(h).sketches() > 0);
    assert!(viewer(&h).answer().is_none(), "an answer past the gate");
    assert_eq!(*viewer(&h).held().unwrap().moves, [(DIO3, 100 * PER)]);
}

#[test]
fn a_reopened_or_annotated_recording_is_read_with_the_moves_it_had() {
    let (mut h, _gate) = shaped(pulsed().write(), true);
    let d = 50 * PER;
    shape(&mut h).set_offset(I, d);
    landed_moved(&mut h);
    let length = pulsed().length() + d;
    assert_eq!(viewer(&h).recording(|r| r.length()), length);
    viewer(&h).annotate(None).unwrap();
    assert_eq!(viewer(&h).recording(|r| r.length()), length, "annotated");
    viewer(&h).reopen().unwrap();
    stepped(&mut h, "the reopened recording in place", |h| {
        viewer(h).recording(|r| r.length()) == length
    });
    assert_eq!(asked(&h), [(I, d)]);
    landed_moved(&mut h);
}

#[test]
fn a_reopened_recording_without_a_moved_channel_goes_in_unmoved_and_its_moves_are_asked_again() {
    let other = Arc::new(AtomicBool::new(false));
    let (first, then): (Arc<[u8]>, Arc<[u8]>) = (pulsed().write().into(), Arc::from(OVERLAID));
    let open = {
        let other = Arc::clone(&other);
        move || {
            let bytes = match other.load(Ordering::Relaxed) {
                true => Arc::clone(&then),
                false => Arc::clone(&first),
            };
            Ok(Arc::new(bytes) as Arc<dyn Bytes>)
        }
    };
    let mut h = harness(ViewState {
        window: Window::At(0..2 * SECOND),
        ..ViewState::default()
    });
    let opened = Viewer::with_opener(&h.ctx, Box::new(open), 0).unwrap();
    let host = h.state_mut();
    (host.flags, host.lanes) = (vec![], Vec::new());
    host.viewer = Some(opened);
    host.shape = Some(ShapeState::default());
    wait(&mut h);
    shape(&mut h).set_offset(DIO3, 100 * PER);
    landed_moved(&mut h);
    // A recording of six channels, DIO3's place past its last.
    other.store(true, Ordering::Relaxed);
    viewer(&h).reopen().unwrap();
    // The recording is in place a moment before its moves are.
    until("the reopened recording in place, unmoved", || {
        viewer(&h).recording(|r| r.length()) == OVERLAID_LENGTH && asked(&h).is_empty()
    });
    h.run_steps(3);
    assert!(asked(&h).is_empty());
    assert_eq!(viewer(&h).failure(), None);
}

#[test]
fn a_moved_trace_of_a_recording_being_written_draws_what_is_added_at_its_move() {
    let mut live = Live::new(fixture());
    let snapshot = live.write(1_000);
    let mut h = harness(ViewState {
        window: Window::At(0..2 * SECOND),
        ..ViewState::default()
    });
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    h.state_mut().shape = Some(ShapeState::default());
    wait(&mut h);
    let d = 200 * MS;
    shape(&mut h).set_offset(I, d);
    landed_moved(&mut h);
    // Still being written: the Live toggle stays.
    assert!(texts(&h).iter().any(|(t, _)| t == "Live"));
    viewer(&h).update(live.write(1_500));
    stepped(&mut h, "the snapshot taken", |h| {
        viewer(h).recording(|r| r.length()) == 1_500 * MS + d
    });
    stepped(&mut h, "its answer", |h| {
        viewer(h)
            .answer()
            .is_some_and(|a| a.extent.as_ref().is_some_and(|e| e.end == 1_500 * MS + d))
    });
    h.run_steps(2);
    let trace = drawn(&h).layout.traces[0];
    let end = corners(&h, trace)
        .iter()
        .map(|p| p.x)
        .fold(f32::MIN, f32::max);
    let wanted = x_of(&h, 1_500 * MS + d);
    assert!((end - wanted).abs() <= 2.0, "{end} against {wanted}");
}

#[test]
fn a_named_channel_shows_its_name_where_it_is_shown_and_its_own_where_it_is_named_to_the_recording()
{
    const NOTE: &str = "[[annotation]]\nid = \"n\"\nstart = 1_000_000\nlabel = \"on DIO3\"\nchannels = [\"DIO3\"]\n\n";
    let names = [(DIO3, "Debug clock line"), (I, "Current")];
    let (mut h, _gate) = showing(bundled(&fixture(), "1", NOTE), ViewState::default(), true);
    h.state_mut().traces = vec![TraceState::new(0), TraceState::new(I)];
    wait(&mut h);
    h.run_steps(2);
    let left = drawn(&h).layout.plot.left();
    h.state_mut().names = names.to_vec();
    h.run_steps(3);
    stepped(&mut h, "nothing asked", |h| !viewer(h).busy());
    h.run_steps(2);
    let gutter = gutter(&h);
    for (shown, own) in [("Debug clock line", "DIO3"), ("Current", "I")] {
        assert!(gutter.iter().any(|t| t == shown), "{shown} in {gutter:?}");
        assert!(!gutter.iter().any(|t| t == own), "{own} in {gutter:?}");
    }
    assert!(gutter.iter().any(|t| t == "DIO2"), "{gutter:?}");
    let l = drawn(&h).layout;
    assert!(
        l.plot.left() > left,
        "the names column as wide as the longest name"
    );
    h.get_by_label("Height of Debug clock line");
    h.get_by_label_contains("Scale of Current");
    // The lane of notes takes the note on DIO3, by the recording's name.
    assert!(drawn(&h).laid.iter().any(|(id, _)| id == "n"));
    h.event(egui::Event::PointerMoved(l.lanes[3].center()));
    h.run_steps(2);
    h.get_by_label_contains("Debug clock line: ");
}
