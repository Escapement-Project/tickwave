//! The whole recording over the time axis (`Graph::overview`): what it draws and marks, the lens and
//! the ways to move it, the buttons beside it, the end of one still being written, and the flags
//! that carry their cursors' times.

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, Rangef, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable as _, by};

use super::live::Live;
use super::*;
use crate::{Cursors, Goes, Window};

/// Where the digital channel `CLK` of `clocked` changes level: a few edges, then many, then one.
fn edges() -> Vec<i64> {
    let few = (0..3).map(|k| SECOND + k * 10);
    let many = (0..64).map(|k| 4 * SECOND + k * 10);
    few.chain(many).chain([7 * SECOND]).collect()
}
const END: i64 = 8 * SECOND;

/// A recording of digital channels alone, whose edges are `edges` and one more of the second's.
fn clocked() -> Vec<u8> {
    let timebase = Ratio::integer(SECOND as u64).unwrap();
    let digital = |n: &str| DeclaredChannel::new(n.into(), DeclaredKind::digital(false));
    let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
    let declaration =
        Declaration::new(timebase, vec![digital("CLK"), digital("DAT")], vec![source]);
    let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
    for t in edges() {
        w.edge(0, t).unwrap();
        if t == 7 * SECOND {
            w.edge(1, t + 5).unwrap();
        }
    }
    let mut out = w.take_output();
    out.extend(w.finish(END, &[END; 2], Finish::default()).unwrap().tail);
    out
}

/// `file` over `window` with the strip, and cursors.
fn open(file: Vec<u8>, window: Range<i64>, lanes: &[usize]) -> Harness<'static, Host> {
    let state = ViewState {
        window: Window::At(window),
        ..ViewState::default()
    };
    let (mut h, _gate) = showing(file, state, true);
    let host = h.state_mut();
    (host.over, host.cursors) = (Some(Over::default()), Some(Cursors::default()));
    host.lanes = lanes.to_vec();
    if lanes.len() == 2 {
        (host.trace, host.flags) = (None, vec![]);
    }
    wait(&mut h);
    h.run_steps(2);
    h
}

/// The two digital channels of `clocked` over `window`.
pub(super) fn clocks(window: Range<i64>) -> Harness<'static, Host> {
    open(clocked(), window, &[0, 1])
}

/// The strip.
fn strip(h: &Harness<'_, Host>) -> Rect {
    drawn(h).layout.overview.expect("the strip")
}

/// Where `tick` lies across the strip of a finished recording `end` long.
fn across(h: &Harness<'_, Host>, tick: i64, end: i64) -> f32 {
    let strip = strip(h);
    strip.left() + (tick as f64 / end as f64) as f32 * strip.width()
}

/// The lens's outline.
fn lens(h: &Harness<'_, Host>) -> Rangef {
    let strip = strip(h);
    let found: Vec<_> = (flat(&h.output().shapes).iter())
        .filter_map(|s| match &s.shape {
            Shape::Rect(r) if r.stroke.width == 1.5 && r.rect.y_range() == strip.y_range() => {
                Some(r.rect.x_range())
            }
            _ => None,
        })
        .collect();
    let [lens] = found[..] else {
        panic!("one lens: {found:?}")
    };
    lens
}

fn window(h: &Harness<'_, Host>) -> Range<i64> {
    match h.state().state.window.clone() {
        Window::At(w) => w,
        w => panic!("a window of its own, not {w:?}"),
    }
}

fn ticks(h: &Harness<'_, Host>) -> [Option<i64>; 2] {
    h.state().cursors.as_ref().unwrap().ticks()
}

#[track_caller]
fn near(a: i64, b: i64, by: i64) {
    assert!((a - b).abs() <= by, "{a} is {} off {b}", a - b);
}

fn press(h: &mut Harness<'_, Host>, at: Pos2) {
    h.event(Event::PointerMoved(at));
    h.step();
    button(h, at, true);
    button(h, at, false);
    h.run_steps(3);
}

/// The strip is over the time axis and on the plot's edges, whatever the window; the lens lies over
/// the window, all of the strip at the whole recording and never narrower than 10 points.
#[test]
fn the_strip_is_as_wide_as_the_plot_and_the_lens_lies_over_the_window() {
    let mut h = clocks(2 * SECOND..4 * SECOND);
    let l = drawn(&h).layout;
    assert_eq!(strip(&h).x_range(), l.plot.x_range());
    assert!(strip(&h).bottom() < l.axis.top(), "{l:?}");
    let (seen, from) = (lens(&h), across(&h, 2 * SECOND, END));
    assert!((seen.min - from).abs() < 0.5, "{seen:?}");
    assert!((seen.max - across(&h, 4 * SECOND, END)).abs() < 0.5);
    for (to, wide) in [(0..END, strip(&h).width()), (SECOND..SECOND + 100, 10.0)] {
        h.state_mut().state.window = Window::At(to.clone());
        answered(&mut h, to);
        assert_eq!(lens(&h).span(), wide);
    }
    // Under a graph a host asks for no strip of, none.
    h.state_mut().over = None;
    h.step();
    assert_eq!(drawn(&h).layout.overview, None);
    assert_eq!(drawn(&h).corner, None);
}

/// What a host is given to draw in lies beside the strip and beside its lane, and clear of the
/// buttons there, whatever the graph's width.
#[test]
fn the_corner_lies_beside_the_strip_and_past_the_buttons() {
    let mut h = clocks(0..END);
    for wide in [1080.0, 400.0] {
        h.set_size(vec2(wide, 700.0));
        h.run_steps(2);
        let (layout, corner) = (drawn(&h).layout, drawn(&h).corner.unwrap());
        let (strip, lane) = (strip(&h), layout.strip.unwrap());
        assert_eq!(corner.name.y_range(), strip.y_range());
        assert_eq!(corner.lane.y_range(), lane.y_range());
        for part in [corner.name, corner.lane] {
            assert_eq!(part.right(), strip.left());
        }
        assert_eq!(corner.name.left(), layout.rect.left());
        let last = h.get_by_label("Show the whole capture").rect();
        assert!((0.0..4.0).contains(&(corner.lane.left() - last.right())));
    }
}

/// Each column over the foot is as high as the number of edges in it has it, of the busiest's, all
/// channels' together, in a recording with nothing analog too.
#[test]
fn the_columns_are_as_high_as_what_happens_in_them() {
    let h = clocks(0..END);
    let strip = strip(&h);
    let p = palette();
    let mut lines: Vec<(f32, f32)> = vec![];
    for s in shapes(&h) {
        let Shape::Mesh(mesh) = &s.shape else {
            continue;
        };
        let inside = mesh.vertices.iter().all(|v| strip.contains(v.pos));
        let faint = |c: Color32| c != p.surface && c.a() < 255;
        if !inside || !mesh.vertices.iter().all(|v| faint(v.color)) {
            continue;
        }
        for quad in mesh.vertices.as_chunks::<4>().0 {
            let ys = Rangef::new(quad[0].pos.y, quad[3].pos.y);
            lines.push((quad[0].pos.x, ys.span()));
        }
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The tallest is the busiest's, and one more is a step of `most`'s logarithm: what that is comes
    // from the first of the three, whose three edges may lie in two columns.
    let tallest = 0.62 * strip.height();
    let edges = |at: i64, most: f64| -> f64 {
        (lines.iter())
            .filter(|(x, _)| (x - across(&h, at, END)).abs() < 6.0)
            .map(|(_, tall)| (f64::from(tall / tallest) * (1.0 + most).log2()).exp2() - 1.0)
            .sum()
    };
    let (mut low, mut high) = (1.0, 1000.0);
    for _ in 0..60 {
        let most = (low + high) / 2.0;
        match edges(SECOND, most) < 3.0 {
            true => low = most,
            false => high = most,
        }
    }
    // An overview rounds a large count.
    let seen = [4, 7].map(|s| edges(s * SECOND, low));
    assert!(
        (seen[0] / 64.0 - 1.0).abs() < 0.1 && (seen[1] - 2.0).abs() < 0.01,
        "{seen:?}"
    );
    let top = lines.iter().map(|l| l.1).fold(0.0, f32::max);
    assert!((top - tallest).abs() < 0.01, "{lines:?}");
    let near = |x: f32| {
        [1, 4, 7]
            .iter()
            .any(|s| (x - across(&h, s * SECOND, END)).abs() < 6.0)
    };
    assert!(
        lines.iter().all(|&(x, _)| near(x)),
        "nothing elsewhere: {lines:?}"
    );
}

/// Moving the window draws none of the recording in the strip again; another size does.
#[test]
fn a_pan_leaves_the_strips_drawing_as_it_is() {
    let mut h = open(fixture().write(), 2 * SECOND..4 * SECOND, &LANES);
    let kept = |h: &Harness<'_, Host>| {
        let strip = strip(h);
        let of = |s: &ClippedShape| match &s.shape {
            Shape::Mesh(m) if !m.is_empty() && strip.contains_rect(m.calc_bounds()) => {
                Some(Arc::clone(m))
            }
            _ => None,
        };
        shapes(h).iter().filter_map(of).collect::<Vec<_>>()
    };
    // Those it is held against are still there, so none new has the place of an old one.
    let among =
        |m: &Arc<egui::Mesh>, all: &[Arc<egui::Mesh>]| all.iter().any(|a| Arc::ptr_eq(a, m));
    let before = kept(&h);
    assert!(!before.is_empty());
    let seen = lens(&h);
    for k in 1..=10 {
        let to = 2 * SECOND + k * SECOND..4 * SECOND + k * SECOND;
        h.state_mut().state.window = Window::At(to.clone());
        answered(&mut h, to);
        let now = kept(&h);
        let same = now.len() == before.len() && now.iter().all(|m| among(m, &before));
        assert!(same, "moved {k} times");
    }
    assert_ne!(lens(&h), seen);
    h.set_size(vec2(900.0, 700.0));
    h.run_steps(3);
    let again = kept(&h);
    assert!(!again.is_empty(), "drawn within the new size");
    assert!(!again.iter().any(|m| among(m, &before)));
}

/// The errors stand along the foot, those of one column as one, a cursor is a dashed line, and what
/// isn't searched is hatched to the end: from nowhere once it all is.
#[test]
fn errors_and_cursors_are_marked_and_what_isnt_searched_is_hatched() {
    let mut h = clocks(2 * SECOND..4 * SECOND);
    let over = h.state_mut().over.as_mut().unwrap();
    over.errors = vec![SECOND, SECOND + 1, 6 * SECOND];
    over.searched = Some(5 * SECOND);
    h.state_mut().cursors.as_mut().unwrap().place_at(3 * SECOND);
    h.run_steps(2);
    let (area, p) = (strip(&h), palette());
    // A mark is two triangles.
    let marks = |h: &Harness<'_, Host>| -> Vec<f32> {
        (spans_of(h, area, p.fault_fill).as_chunks::<2>().0.iter())
            .map(|[a, b]| (a.0.min(b.0) + a.1.max(b.1)) / 2.0)
            .collect()
    };
    let [first, second] = marks(&h)[..] else {
        panic!("two marks: {:?}", marks(&h))
    };
    assert!((first - across(&h, SECOND, END)).abs() <= 2.0);
    assert!((second - across(&h, 6 * SECOND, END)).abs() <= 2.0);
    let hatched = |h: &Harness<'_, Host>| {
        let wash = p.ink_2.gamma_multiply(p.pale * 0.25);
        let corners = vertices_of(h, area, wash);
        let ends = corners.iter().map(|v| v.x);
        ends.fold(Rangef::NOTHING, |r, x| {
            Rangef::new(r.min.min(x), r.max.max(x))
        })
    };
    let from = across(&h, 5 * SECOND, END);
    let hatch = hatched(&h);
    assert!((hatch.min - from).abs() < 1.0, "{hatch:?} from {from}");
    assert!((hatch.max - area.right()).abs() < 1.0, "{hatch:?}");
    let x = across(&h, 3 * SECOND, END);
    let dashes = (shapes(&h).iter())
        .filter(|s| match &s.shape {
            Shape::LineSegment { points, .. } => points
                .iter()
                .all(|q| (q.x - x).abs() < 0.5 && area.contains(*q)),
            _ => false,
        })
        .count();
    assert!(dashes > 3, "{dashes} dashes at {x}");
    h.state_mut().over.as_mut().unwrap().searched = None;
    h.run_steps(2);
    assert_eq!(hatched(&h), Rangef::NOTHING);
    assert_eq!(marks(&h).len(), 2);
}

/// The middle of the lens takes the window along, an end of it that end alone, and a press elsewhere
/// brings the window there and goes on as a drag.
#[test]
fn the_lens_moves_the_window_and_its_ends_change_it() {
    let mut h = clocks(2 * SECOND..4 * SECOND);
    let y = strip(&h).center().y;
    let per = (END as f32 / strip(&h).width()).ceil() as i64;
    let at = |h: &Harness<'_, Host>, t: i64| pos2(across(h, t, END), y);
    let pull = |h: &mut Harness<'_, Host>, from: i64, to: i64| {
        let (from, to) = (at(h, from), at(h, to));
        drag(h, from, to - from, 5);
        h.run_steps(2);
    };
    pull(&mut h, 3 * SECOND, 5 * SECOND);
    let w = window(&h);
    near(w.start, 4 * SECOND, per);
    assert_eq!(w.end - w.start, 2 * SECOND);
    pull(&mut h, w.start, 3 * SECOND);
    near(window(&h).start, 3 * SECOND, per);
    assert_eq!(window(&h).end, w.end);
    pull(&mut h, w.end, 7 * SECOND);
    near(window(&h).end, 7 * SECOND, per);
    near(window(&h).start, 3 * SECOND, per);
    // From outside: its middle under the pointer, then along with it.
    h.state_mut().state.window = Window::At(6 * SECOND..7 * SECOND);
    answered(&mut h, 6 * SECOND..7 * SECOND);
    let (from, to) = (at(&h, 2 * SECOND), at(&h, 3 * SECOND));
    drag_with(&mut h, from, vec2(0.0, 0.0), 1, |h| {
        near(window(h).start, 3 * SECOND / 2, per);
    });
    h.run_steps(60);
    drag(&mut h, to, vec2(0.0, 0.0), 1);
    h.run_steps(60);
    near(window(&h).start, 5 * SECOND / 2, per);
    // Past the recording's end it stops there, as wide.
    pull(&mut h, 3 * SECOND, 20 * SECOND);
    assert_eq!(window(&h), 7 * SECOND..8 * SECOND);
}

/// The wheel over the strip zooms the window about the tick the pointer is on there.
#[test]
fn the_wheel_over_the_strip_zooms_about_its_pointer() {
    let mut h = clocks(2 * SECOND..6 * SECOND);
    let at = pos2(across(&h, 5 * SECOND, END), strip(&h).center().y);
    let share = |w: Range<i64>| (5 * SECOND - w.start) as f64 / (w.end - w.start) as f64;
    wheel(&mut h, at, vec2(0.0, 120.0), Modifiers::NONE);
    let w = window(&h);
    assert!(w.end - w.start < 3 * SECOND, "{w:?}");
    assert!((share(w) - 0.75).abs() < 0.01);
}

/// One Tab stop: the arrows move by a tenth and with Shift by the whole window, Home and End go to
/// the recording's ends, plus and minus zoom; and none of them reaches the plot.
#[test]
fn the_strips_keys_move_and_zoom_the_window() {
    let mut h = clocks(2 * SECOND..4 * SECOND);
    let group = by().role(Role::Group).label("The whole capture");
    h.get(group).focus();
    h.run_steps(2);
    let said = h.get(by().role(Role::Group).label("The whole capture"));
    let said = said.accesskit_node().value().expect("its value");
    assert_eq!(
        said.replace('\u{a0}', " "),
        "2.000000 s to 4.000000 s of 8.000000 s"
    );
    let mut key = |modifiers, key| {
        h.key_press_modifiers(modifiers, key);
        h.run_steps(3);
        window(&h)
    };
    let (none, tenth) = (Modifiers::NONE, SECOND / 5);
    assert_eq!(
        key(none, Key::ArrowRight),
        2 * SECOND + tenth..4 * SECOND + tenth
    );
    assert_eq!(key(none, Key::ArrowLeft), 2 * SECOND..4 * SECOND);
    assert_eq!(
        key(Modifiers::SHIFT, Key::ArrowRight),
        4 * SECOND..6 * SECOND
    );
    assert_eq!(key(none, Key::End), 6 * SECOND..8 * SECOND);
    assert_eq!(key(none, Key::Home), 0..2 * SECOND);
    let zoomed = key(none, Key::Plus);
    assert!(zoomed.end - zoomed.start < 2 * SECOND, "{zoomed:?}");
    let back = key(none, Key::Minus);
    near(back.end - back.start, 2 * SECOND, 2);
}

/// A picture has none of the buttons beside the strip.
#[test]
fn a_picture_leaves_the_buttons_out() {
    let mut h = clocks(0..END / 2);
    let button = h.get_by_label("Show the whole capture").rect();
    let drawn = |h: &Harness<'_, Host>| {
        let shapes = shapes(h);
        let within = |s: &&ClippedShape| button.contains_rect(s.shape.visual_bounding_rect());
        shapes.iter().filter(within).count()
    };
    assert!(drawn(&h) > 0);
    h.state_mut().grips = false;
    h.run_steps(2);
    assert_eq!(drawn(&h), 0);
}

/// Back and forward say what they are and are off while there is nowhere to go; the host is told of
/// a press on one. The third shows the whole recording and is off there.
#[test]
fn the_buttons_beside_the_strip_ask_the_host_or_show_it_all() {
    let mut h = clocks(2 * SECOND..4 * SECOND);
    let find = |h: &Harness<'_, Host>, name: &str| {
        let node = h.get(by().role(Role::Button).label(name));
        (node.rect().center(), node.accesskit_node().is_disabled())
    };
    let (back, forward) = ("Back to what was shown before", "Forward again");
    assert!(find(&h, back).1 && find(&h, forward).1);
    h.state_mut().over.as_mut().unwrap().leads = [true, true];
    h.run_steps(2);
    for (name, goes) in [(back, Goes::Back), (forward, Goes::Forward)] {
        let (at, off) = find(&h, name);
        assert!(!off, "{name}");
        h.event(Event::PointerMoved(at));
        h.step();
        button(&mut h, at, true);
        button(&mut h, at, false);
        assert_eq!(drawn(&h).goes, Some(goes));
        h.step();
        assert_eq!(drawn(&h).goes, None, "once");
    }
    assert_eq!(window(&h), 2 * SECOND..4 * SECOND, "the host's to move");
    let whole = "Show the whole capture";
    let (at, off) = find(&h, whole);
    assert!(!off);
    press(&mut h, at);
    assert_eq!(h.state().state.window, ViewState::default().window);
    assert!(find(&h, whole).1);
}

/// The end of one still being written goes on across the strip by what comes, however the reader zooms,
/// till it has as long as the window first showed. There it rests.
#[test]
fn a_live_strips_end_goes_on_until_it_rests() {
    let mut live = Live::new(Capture::new(1000, 60_000, noisy));
    let snapshot = live.write(2_000);
    let mut h = harness(ViewState {
        window: Window::Follow { span: 10 * SECOND },
        ..ViewState::default()
    });
    h.state_mut().over = Some(Over::default());
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    stepped(&mut h, "an answer", |h| viewer(h).answer().is_some());
    let mut ends = Vec::new();
    for (to, span) in [
        (2_500, 10),
        (5_000, 4),
        (9_000, 3600),
        (10_000, 10),
        (12_000, 10),
        (40_000, 1),
    ] {
        h.state_mut().state.window = Window::Follow {
            span: span * SECOND,
        };
        grown(&mut h, &mut live, to);
        ends.push(lens(&h).max - strip(&h).left());
    }
    let rests = h.get_by_label("Follow").rect().left() - strip(&h).left();
    let [a, b, c, rest, on, last] = ends[..] else {
        unreachable!()
    };
    for (end, share) in [(a, 0.25), (b, 0.5), (c, 0.9)] {
        assert!(
            (end - share * rest).abs() < 1.0,
            "{end} of {rest}: {ends:?}"
        );
    }
    assert!(
        rest < rests && on == rest && last == rest,
        "{ends:?} before {rests}"
    );
}

/// Has `live` written to its sample `to`, and the graph draw that.
fn grown(h: &mut Harness<'_, Host>, live: &mut Live, to: u64) {
    viewer(h).update(live.write(to));
    let end = live.cap.tick(to);
    stepped(h, "the snapshot's answer", |h| {
        viewer(h).answer().unwrap().extent == Some(0..end)
    });
    h.run_steps(2);
}

/// The strip of a recording still being written leaves room at its end, which says how it stands, and
/// a press there or End follows it again.
#[test]
fn a_live_strip_follows_again() {
    let mut live = Live::new(Capture::new(1000, 60_000, noisy));
    let snapshot = live.write(10_000);
    let mut h = harness(ViewState {
        window: Window::At(SECOND..2 * SECOND),
        ..ViewState::default()
    });
    h.state_mut().over = Some(Over::default());
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    answered(&mut h, SECOND..2 * SECOND);
    grown(&mut h, &mut live, 20_000);
    let follow = h.get_by_label("Follow").rect();
    h.get_by_label("Follow").hover();
    h.run_steps(60);
    let says = "Stay at the end as it grows (End)";
    assert!(texts(&h).iter().any(|(t, _)| t == says));
    let filled = |h: &Harness<'_, Host>| {
        let ink = palette().ink;
        let is = |s: &Shape| matches!(s, Shape::Rect(r) if (r.rect, r.fill) == (follow, ink));
        flat(&h.output().shapes).iter().any(|s| is(&s.shape))
    };
    assert!(!filled(&h));
    press(&mut h, follow.center());
    assert_eq!(h.state().state.window, Window::Follow { span: SECOND });
    assert!(filled(&h), "pressed in");
    assert_eq!(
        h.get_by_label("Follow").rect(),
        follow,
        "it holds its place"
    );
    press(&mut h, follow.center());
    assert!(!filled(&h));
    let end = live.cap.tick(20_000);
    let stays = Window::At(end - SECOND..end);
    assert_eq!(h.state().state.window, stays, "pressed again");
    h.get(by().role(Role::Group).label("The whole capture"))
        .focus();
    h.run_steps(2);
    h.key_press(Key::End);
    h.run_steps(2);
    assert_eq!(h.state().state.window, Window::Follow { span: SECOND });
}

/// The dot, or where `ring`, the ring, ahead of a recording still being written.
fn ahead(h: &Harness<'_, Host>, ring: bool) -> Option<egui::Pos2> {
    let strip = strip(h);
    let found: Vec<_> = (flat(&h.output().shapes).iter())
        .filter_map(|s| match &s.shape {
            Shape::Circle(c) if strip.contains(c.center) => {
                Some((c.center, c.fill == Color32::TRANSPARENT))
            }
            _ => None,
        })
        .collect();
    assert!(found.len() < 2, "{found:?}");
    found.iter().find(|(_, r)| *r == ring).map(|(at, _)| *at)
}

/// Ten seconds of one still being written, all of it in sight.
fn written(h: &mut Harness<'_, Host>, over: Over) -> (Live, Range<i64>) {
    let mut live = Live::new(Capture::new(1000, 60_000, noisy));
    let snapshot = live.write(10_000);
    let all = 0..live.cap.tick(10_000);
    h.state_mut().state.window = Window::At(all.clone());
    h.state_mut().over = Some(over);
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    answered(h, all.clone());
    (live, all)
}

/// Past the end of one still being written a dot stands, which breathes where things move, and where
/// nothing comes, how long that has been takes Follow's place, with a line under it for the host.
#[test]
fn the_strips_end_says_how_long_nothing_has_come() {
    let mut h = harness(ViewState::default());
    let _live = written(&mut h, Over::default());
    let end = lens(&h).max;
    let dot = ahead(&h, false).expect("a dot");
    assert!((dot.x - end - 12.5).abs() < 0.5, "{dot:?} past {end}");
    assert!(h.get_by_label("Follow").rect().left() > dot.x + 4.5);
    let delay = |h: &Harness<'_, Host>| {
        let out = &h.output().viewport_output[&egui::ViewportId::ROOT];
        out.repaint_delay
    };
    h.run_steps(30);
    assert!(delay(&h) > Duration::from_secs(1), "it stands still");
    h.state_mut().motion = true;
    h.run_steps(30);
    assert!(delay(&h) <= Duration::from_millis(66), "it breathes");
    h.state_mut().motion = false;

    let said = |h: &Harness<'_, Host>| {
        let all = texts(h);
        let from = all.iter().position(|(t, _)| t == "nothing for ")?;
        let words = all[from..from + 3].iter();
        let whole = words.clone().map(|(t, _)| t.as_str()).collect::<String>();
        Some((whole, words.fold(Rect::NOTHING, |r, (_, at)| r | *at)))
    };
    assert_eq!(said(&h), None);
    let mut lefts = Vec::new();
    for (seconds, words) in [
        (15, "nothing for 15 s"),
        (16, "nothing for 16 s"),
        (720, "nothing for 12 min"),
    ] {
        h.state_mut().over.as_mut().unwrap().quiet = Some(Duration::from_secs(seconds));
        h.run_steps(30);
        let (says, at) = said(&h).unwrap();
        assert_eq!(says, words);
        lefts.push(at.left());
        assert!(ahead(&h, true).is_some_and(|ring| ring.x == dot.x));
        assert!(h.query_by_label("Follow").is_none());
        let node = h.get_by_label("Nothing more is being written");
        let live = node.accesskit_node().live();
        assert_eq!(live, egui::accesskit::Live::Polite);
        let corner = drawn(&h).corner.unwrap();
        let under = corner.quiet.expect("a line for the host");
        assert!(under.top() >= at.bottom() - 1.0 && strip(&h).contains_rect(under));
        assert!(under.left() == at.left() && at.right() <= under.right());
    }
    assert!(lefts.iter().all(|&x| x == lefts[0]), "it moves: {lefts:?}");
    assert!(delay(&h) <= Duration::from_secs(60), "until the next");
    // It follows from the keys all the same.
    h.get(by().role(Role::Group).label("The whole capture"))
        .focus();
    h.run_steps(2);
    h.key_press(Key::End);
    h.run_steps(2);
    let window = &h.state().state.window;
    assert!(matches!(window, Window::Follow { .. }), "{window:?}");
}

/// However narrow the strip, and however full of the recording, what stands at its end stays in it and
/// off what is drawn of the recording, for which half of it is kept.
#[test]
fn a_narrow_strips_end_keeps_off_the_recording() {
    let mut h = harness_sized(ViewState::default(), vec2(330.0, 500.0), 1.0, false);
    let _live = written(&mut h, Over::default());
    let share = lens(&h).span() / strip(&h).width();
    assert_eq!(share, 0.5);
    for quiet in [None, Some(15), Some(720)].map(|q| q.map(Duration::from_secs)) {
        for wide in [430.0, 560.0, 900.0] {
            let over = Over {
                quiet,
                ..Over::default()
            };
            let size = vec2(wide, 500.0);
            let mut h = harness_sized(ViewState::default(), size, 1.0, false);
            let _live = written(&mut h, over);
            h.run_steps(30);
            let (end, strip) = (lens(&h).max, strip(&h));
            let at = match quiet {
                None => h.get_by_label("Follow").rect(),
                Some(_) => h.get_by_label("Nothing more is being written").rect(),
            };
            let case = format!("{quiet:?} in {wide}: {at:?} past {end} in {strip:?}");
            assert!(at.left() > end && strip.contains_rect(at), "{case}");
            if let Some(dot) = ahead(&h, quiet.is_some()) {
                assert!(dot.x + 4.5 < at.left(), "{case}, over {dot:?}");
            }
        }
    }
}

/// A picture of one still being written has nothing at the strip's end.
#[test]
fn a_picture_has_no_follow() {
    let mut h = harness(ViewState::default());
    let quiet = Some(Duration::from_secs(15));
    let _live = written(&mut h, Over::default());
    h.state_mut().grips = false;
    for quiet in [None, quiet] {
        h.state_mut().over.as_mut().unwrap().quiet = quiet;
        h.run_steps(2);
        assert_eq!((ahead(&h, false), ahead(&h, true)), (None, None));
        let of = |t: &str| t == "Follow" || t.starts_with("nothing for");
        assert!(!texts(&h).iter().any(|(t, _)| of(t)));
        assert_eq!(drawn(&h).corner.unwrap().quiet, None);
    }
}

/// The flags' grounds, from the left, with what each says.
fn flags(h: &Harness<'_, Host>) -> Vec<(String, Rect)> {
    let lane = drawn(h).layout.strip.unwrap();
    let ink = palette().ink;
    let grounds: Vec<_> = (flat(&h.output().shapes).iter())
        .filter_map(|s| match &s.shape {
            Shape::Rect(r) if r.fill == ink && lane.contains_rect(r.rect) => Some(r.rect),
            _ => None,
        })
        .collect();
    let mut said: Vec<_> = (texts(h).into_iter())
        .filter_map(|(t, at)| {
            let ground = grounds.iter().find(|g| g.contains(at.center()))?;
            Some((t.replace('\u{a0}', " "), *ground))
        })
        .collect();
    said.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    said
}

fn placed(h: &mut Harness<'_, Host>, at: &[i64]) {
    let cursors = h.state_mut().cursors.as_mut().unwrap();
    cursors.clear();
    at.iter().for_each(|&t| cursors.place_at(t));
    h.run_steps(2);
}

/// Each flag carries its cursor's time and stands outside the stretch between the two, over which
/// its length is written; two near each other stay apart; and one out of sight stays at that edge.
#[test]
fn the_flags_carry_their_times_and_keep_off_each_other() {
    let mut h = clocks(2 * SECOND..4 * SECOND);
    let l = drawn(&h).layout;
    let x = |t: i64| {
        let share = (t - 2 * SECOND) as f64 / (2 * SECOND) as f64;
        l.plot.left() + share as f32 * l.plot.width()
    };
    placed(&mut h, &[5 * SECOND / 2, 7 * SECOND / 2]);
    let seen = flags(&h);
    let words: Vec<_> = seen.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(words, ["A 2.500000 s", "B 3.500000 s"]);
    assert!((seen[0].1.right() - x(5 * SECOND / 2)).abs() < 0.5);
    assert!((seen[1].1.left() - x(7 * SECOND / 2)).abs() < 0.5);
    let length = (texts(&h).into_iter()).find(|(t, _)| t.replace('\u{a0}', " ") == "Δ 1.000000 s");
    let length = length.expect("the length").1;
    assert!(length.left() > seen[0].1.right() && length.right() < seen[1].1.left());
    for (a, b) in [
        (3 * SECOND, 3 * SECOND + 10),
        (2 * SECOND, 2 * SECOND + 10),
        (4 * SECOND - 10, 4 * SECOND),
        (SECOND, SECOND + 10),
        (6 * SECOND, 7 * SECOND),
        (3 * SECOND, 3 * SECOND),
    ] {
        placed(&mut h, &[a, b]);
        let seen = flags(&h);
        assert_eq!(seen.len(), 2, "{a} and {b}: {seen:?}");
        assert!(seen[0].1.right() < seen[1].1.left(), "{a}, {b}: {seen:?}");
        for (_, at) in &seen {
            assert!(at.left() >= l.plot.left() && at.right() <= l.plot.right());
        }
    }
}

/// A press on the flag of a cursor out of sight brings it into the window, and types nothing.
#[test]
fn a_press_on_a_flag_out_of_sight_brings_its_cursor_into_view() {
    let mut h = clocks(2 * SECOND..4 * SECOND);
    placed(&mut h, &[6 * SECOND]);
    let (_, at) = flags(&h)[0].clone();
    assert_eq!(at.right(), drawn(&h).layout.plot.right());
    press(&mut h, at.center());
    h.run_steps(60);
    assert_eq!(window(&h), 5 * SECOND..7 * SECOND);
    assert_eq!(ticks(&h), [Some(6 * SECOND), None]);
    assert!(h.query_by_label("Time of cursor A").is_none());
}

/// A press on a flag opens the field of its time: a time or a number in the unit it shows puts the
/// cursor there, one that can't be read says so and changes nothing, and Escape puts the old one
/// back.
#[test]
fn a_time_typed_at_a_flag_puts_its_cursor_there() {
    let mut h = clocks(2 * SECOND..4 * SECOND);
    placed(&mut h, &[5 * SECOND / 2, 7 * SECOND / 2]);
    let typed = |h: &mut Harness<'_, Host>, text: &str| {
        let at = flags(h)[0].1.center();
        // Apart from the last press, or egui takes the two for a double click.
        h.run_steps(60);
        let next = h.state().next;
        press(h, at);
        assert!(h.query_by_label("Time of cursor A").is_some());
        assert_eq!(h.state().next, next, "what is under the graph stays there");
        h.event(Event::Text(text.into()));
        h.step();
        h.key_press(Key::Enter);
        h.run_steps(3);
    };
    for (text, to) in [
        ("2100 ms", 2_100_000),
        ("2.2", 2_200_000),
        ("2300000us", 2_300_000),
    ] {
        typed(&mut h, text);
        assert_eq!(ticks(&h), [Some(to), Some(7 * SECOND / 2)], "{text}");
        assert!(h.query_by_label("Time of cursor A").is_none());
    }
    typed(&mut h, "soon");
    let said = |h: &Harness<'_, Host>, words: &str| texts(h).iter().any(|(t, _)| t == words);
    let how = "Write a time as \"12.4 ms\"";
    assert!(said(&h, how), "{:?}", texts(&h));
    assert_eq!(ticks(&h)[0], Some(2_300_000));
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!said(&h, how));
    assert!(h.query_by_label("Time of cursor A").is_none());
    assert_eq!(ticks(&h), [Some(2_300_000), Some(7 * SECOND / 2)]);
    // Escape cleared neither them nor what shows: the field had it.
    assert_eq!(flags(&h)[0].0, "A 2.300000 s");
}

/// A flag dragged takes its cursor along.
#[test]
fn a_flag_is_dragged_with_its_time() {
    let mut h = clocks(2 * SECOND..4 * SECOND);
    placed(&mut h, &[5 * SECOND / 2]);
    let (_, from) = flags(&h)[0].clone();
    let by = drawn(&h).layout.plot.width() / 4.0;
    drag(&mut h, from.center(), vec2(by, 0.0), 5);
    stepped(&mut h, "the edge search", |h| {
        h.state().cursors.as_ref().unwrap().idle()
    });
    h.run_steps(2);
    near(ticks(&h)[0].unwrap(), 3 * SECOND, 20_000);
    assert!(flags(&h)[0].0.starts_with("A 3") || flags(&h)[0].0.starts_with("A 2.9"));
}
