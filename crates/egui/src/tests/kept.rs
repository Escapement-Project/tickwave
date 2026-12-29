//! Rows kept at a graph's top while the others scroll under them (`Graph::kept`).

use egui::{Event, Rangef, Shape, pos2};
use egui_kittest::kittest::Queryable;

use super::*;
use crate::{Window, Y};

/// The digital channels of `fixture`, DIO0 to DIO3, and its current, in the order `rows`, the first
/// `kept` of them kept, in a graph of which `seen` shows.
fn keeping(rows: &[usize], kept: usize, seen: Rangef) -> Harness<'static, Host> {
    let state = ViewState {
        window: Window::At(4_100_000..4_900_000),
        ..ViewState::default()
    };
    let (mut h, _gate) = showing(fixture().write(), state, true);
    let host = h.state_mut();
    (host.column, host.kept, host.seen) = (true, Some(kept), Some(seen));
    host.order = rows.to_vec();
    host.traces = vec![TraceState {
        y: Y::Whole,
        ..TraceState::new(I)
    }];
    wait(&mut h);
    h.run_steps(2);
    h
}

/// The graph as tall as it is, and scrolled until its first rows are out of sight.
const ALL: Rangef = Rangef {
    min: 0.0,
    max: 700.0,
};
const LATER: Rangef = Rangef {
    min: 150.0,
    max: 700.0,
};

/// What is drawn in the band `within` down the graph: each shape's kind and the part of it there, from
/// the band's top.
fn drawn_in(h: &Harness<'_, Host>, within: Rangef) -> Vec<(String, [i32; 4])> {
    let mut said: Vec<_> = (flat(&h.output().shapes).iter())
        .filter_map(|s| {
            let at = (s.shape.visual_bounding_rect()).intersect(s.clip_rect);
            let y = within.intersection(at.y_range());
            let kind = match &s.shape {
                Shape::Text(t) => t.galley.text().to_owned(),
                Shape::Rect(_) => "a rect".into(),
                Shape::LineSegment { .. } => "a line".into(),
                _ => "a path".into(),
            };
            let place = [
                at.left(),
                at.right(),
                y.min - within.min,
                y.max - within.min,
            ];
            (y.span() > 0.5 && at.width() > 0.0).then(|| (kind, place.map(|x| x.round() as i32)))
        })
        .collect();
    said.sort();
    said.dedup();
    said
}

/// The rows kept are drawn at the top of what shows as they are where nothing is scrolled, with
/// nothing of the rows that pass under them, and a line ends them.
#[test]
fn rows_kept_stay_at_the_top_and_nothing_under_them_shows() {
    let rows = [5, 6, 3, 4, I];
    let h = keeping(&rows, 2, ALL);
    let l = drawn(&h).layout;
    let band =
        |l: &crate::layout::Layout| Rangef::new(l.plot.top() + 1.0, l.lanes[3].bottom() - 1.0);
    let still = drawn_in(&h, band(&l));
    assert!(still.iter().any(|(what, _)| what == "DIO2"), "{still:?}");
    assert_eq!(drawn(&h).rows_from, l.lanes[3].bottom());

    let h = keeping(&rows, 2, LATER);
    let l = drawn(&h).layout;
    assert!(l.plot.top() > 150.0 && l.lanes[2].top() == l.plot.top());
    assert_eq!(l.lanes[3].top(), l.lanes[2].bottom());
    assert!(
        l.lanes[0].top() < l.lanes[3].bottom(),
        "others lie under them"
    );
    assert_eq!(drawn_in(&h, band(&l)), still);
    let foot = l.lanes[3].bottom();
    let lines = drawn_in(&h, Rangef::new(foot - 0.5, foot + 0.5));
    let across = [l.rect.left(), l.rect.right()].map(|x| x as i32);
    let ends = |at: &[i32; 4]| at[..2] == across;
    assert!(
        lines.iter().any(|(what, at)| what == "a line" && ends(at)),
        "{lines:?}"
    );
}

/// Where a kept row lies, the pointer reads it and a click puts a cursor on its channel, as a right
/// click names it, whatever row is under it there.
#[test]
fn a_kept_row_takes_the_pointer_from_the_rows_under_it() {
    let mut h = keeping(&[5, 6, 3, 4, I], 1, Rangef::new(80.0, 700.0));
    h.state_mut().cursors = Some(crate::Cursors::default());
    h.run_steps(2);
    let l = drawn(&h).layout;
    let on = pos2(l.plot.center().x, l.lanes[2].center().y);
    let under = [0, 1, 3].map(|k| l.lanes[k].y_range().contains(on.y));
    assert!(under.contains(&true), "a row lies under it: {:?}", l.lanes);
    h.hover_at(on);
    h.run_steps(2);
    let reading = drawn(&h).reading.expect("it reads there");
    assert_eq!(reading.channel, 5);
    button(&mut h, on, true);
    button(&mut h, on, false);
    h.run_steps(2);
    h.event(Event::Text(".".into()));
    h.run_steps(2);
    let along = |(words, _): &(String, Rect)| words == "No edge of DIO2 after this";
    stepped(&mut h, "a step along the channel clicked", |h| {
        texts(h).iter().any(along)
    });
    right_click(&mut h, on);
    assert_eq!(drawn(&h).menu_row, Some(vec![5]));
}

/// A grip and its keys move a kept row among those kept and another among the others, never across,
/// and Escape puts a kept one back.
#[test]
fn a_row_moves_among_those_of_its_own_standing() {
    let mut h = keeping(&[3, 4, 5, 6, I], 2, ALL);
    let key = |h: &mut Harness<'_, Host>, name: &str, key| {
        h.get_by_label(name).focus();
        h.run_steps(2);
        h.key_press(key);
        h.run_steps(3);
        h.state().order.clone()
    };
    use egui::Key::{ArrowDown, ArrowUp};
    assert_eq!(key(&mut h, "Move DIO1", ArrowDown), [3, 4, 5, 6, I]);
    assert_eq!(key(&mut h, "Move DIO2", ArrowUp), [3, 4, 5, 6, I]);
    assert_eq!(key(&mut h, "Move DIO1", ArrowUp), [4, 3, 5, 6, I]);
    assert_eq!(key(&mut h, "Move DIO2", ArrowDown), [4, 3, 6, 5, I]);
    // By the pointer, far past the others and far over those kept, scrolled.
    h.state_mut().seen = Some(LATER);
    h.run_steps(2);
    let grip = |h: &Harness<'_, Host>, name| h.get_by_label(name).rect().center();
    let from = grip(&h, "Move DIO1");
    assert!(from.y > drawn(&h).layout.plot.top(), "in sight");
    drag(&mut h, from, egui::vec2(0.0, 400.0), 6);
    h.run_steps(2);
    assert_eq!(h.state().order, [3, 4, 6, 5, I]);
    let from = grip(&h, "Move DIO0");
    drag_with(&mut h, from, egui::vec2(0.0, 400.0), 6, |h| {
        assert_eq!(h.state().order, [4, 3, 6, 5, I]);
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
    });
    h.run_steps(2);
    assert_eq!(h.state().order, [3, 4, 6, 5, I]);
    let from = grip(&h, "Move I");
    drag(&mut h, from, egui::vec2(0.0, -600.0), 8);
    h.run_steps(2);
    assert_eq!(h.state().order, [3, 4, I, 6, 5]);
}

/// A host's own ways to move a row are the grips': a place up or down among those of its own standing,
/// an overlaid row whole. Whether it is kept is said only where the host has rows kept.
#[test]
fn a_rows_place_is_among_those_of_its_own_standing() {
    let mut h = keeping(&[3, 4, 5, 6, I], 2, ALL);
    let of = |h: &Harness<'_, Host>, c| {
        let place = drawn(h).place_of(c).expect("a row").clone();
        let before = |m: crate::RowsMoved| {
            assert_eq!(m.channels, place.channels);
            m.before
        };
        (place.kept, place.up.map(before), place.down.map(before))
    };
    let (kept, scrolls) = (Some(true), Some(false));
    assert_eq!(of(&h, 3), (kept, None, Some(Some(5))));
    assert_eq!(of(&h, 4), (kept, Some(Some(3)), None));
    assert_eq!(of(&h, 5), (scrolls, None, Some(Some(I))));
    assert_eq!(of(&h, 6), (scrolls, Some(Some(5)), Some(None)));
    assert_eq!(of(&h, I), (scrolls, Some(Some(6)), None));
    let words = |h: &Harness<'_, Host>, c| -> Vec<&str> {
        let shown = drawn(h);
        let place = shown.place_of(c).expect("a row");
        place.ways().iter().map(|(words, _)| *words).collect()
    };
    let moves = ["Move up", "Move down"];
    assert_eq!(
        words(&h, 3),
        [&moves[..], &["Let it scroll with the rest"]].concat()
    );
    assert_eq!(words(&h, 5), [&moves[..], &["Keep it at the top"]].concat());
    h.state_mut().kept = None;
    h.run_steps(2);
    assert_eq!(of(&h, 4), (None, Some(Some(3)), Some(Some(6))));
    assert_eq!(words(&h, 4), moves);
}

/// Rows kept that would leave the others too little room scroll with them, and still move among
/// themselves; and as the graph's end comes up, those kept stop with it.
#[test]
fn rows_kept_scroll_where_they_would_take_too_much_and_end_with_the_graph() {
    // The current alone is over three fifths of what shows.
    let h = keeping(&[I, 3, 4, 5, 6], 1, Rangef::new(150.0, 320.0));
    let l = drawn(&h).layout;
    assert!(l.traces[0].height() > 0.6 * 170.0 && l.stays.is_none());
    assert!(l.traces[0].top() < l.plot.top(), "it scrolls");
    assert_eq!(l.column.as_ref().map(|c| c.kept), Some(1));
    assert_eq!(drawn(&h).rows_from, l.plot.top());

    let mut h = keeping(&[3, 4, 5, 6, I], 2, ALL);
    let end = drawn(&h).layout.rect.bottom();
    h.state_mut().seen = Some(Rangef::new(end - 60.0, end + 400.0));
    h.run_steps(2);
    let l = drawn(&h).layout;
    let kept = l.lanes[1];
    assert_eq!(kept.bottom(), l.rect.bottom());
    assert!(
        l.lanes[0].top() < l.plot.top(),
        "they go with the graph's end"
    );
}
