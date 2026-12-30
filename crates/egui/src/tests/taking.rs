//! A graph whose rows are the table of what is taken of a recording that isn't saved
//! (`Graph::taking`): the rooms it leaves a host's fields, the rows of what isn't taken, the ends of
//! one channel in its own row, and the band that drags a group.

use egui::{Modifiers, Vec2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};

use super::shape::{PER, align, landed_moved, pulsed, shape, shaped};
use super::*;
use crate::{CursorTools, Cursors, RowSays, ShapeChange};

const DIO0: usize = 3;
const DIO1: usize = 4;
const DIO2: usize = 5;

/// `pulsed`'s current and its lanes in two groups, and between them one with no row, all taken but
/// DIO2; under_range is high from 0.5 s to 0.52 s of each second.
pub(super) fn taking() -> (Harness<'static, Host>, Arc<Gate>) {
    let mut cap = pulsed();
    cap.under = |i| (500..520).contains(&(i % 1000));
    let (mut h, gate) = shaped(cap.write(), true);
    let host = h.state_mut();
    host.flags = vec![];
    (host.column, host.lanes) = (true, vec![UNDER, DIO0, DIO1, DIO2, DIO3]);
    host.taking = Some(Taken {
        channels: vec![I, UNDER, DIO0, DIO1, DIO3],
        ..Taken::default()
    });
    host.shape.as_mut().unwrap().set_groups(vec![
        ("first".into(), vec![I, UNDER, DIO0]),
        ("folded".into(), vec![]),
        ("second".into(), vec![DIO1, DIO2, DIO3]),
    ]);
    align(&mut h, PER);
    (h, gate)
}

pub(super) fn rooms(h: &Harness<'_, Host>) -> crate::Rooms {
    drawn(h).rooms.expect("rooms")
}

/// The words painted in `room`.
fn words_in(h: &Harness<'_, Host>, room: Rect) -> Vec<String> {
    let within = |r: &Rect| room.contains(r.center());
    let said = texts(h).into_iter().filter(|(_, r)| within(r));
    said.map(|(t, _)| t.replace('\u{a0}', " ")).collect()
}

/// A press at `from`, a move by `by` and the let-go, with `modifiers` held.
pub(super) fn drag(h: &mut Harness<'_, Host>, from: Pos2, by: Vec2, modifiers: Modifiers) {
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.step();
    button(h, from, true);
    h.state_mut().shape_changes.clear();
    if by != Vec2::ZERO {
        h.event(egui::Event::PointerMoved(from + by));
        h.step();
    }
    button(h, from + by, false);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(2);
}

#[test]
fn each_row_and_group_leaves_its_name_to_the_host_and_says_where() {
    let (h, _gate) = taking();
    let (rooms, layout) = (rooms(&h), drawn(&h).layout);
    let channels: Vec<usize> = rooms.rows.iter().map(|r| r.0).collect();
    assert_eq!(channels, [I, UNDER, DIO0, DIO1, DIO2, DIO3]);
    let rects = (layout.traces.iter()).chain(&layout.lanes);
    for ((c, room), row) in rooms.rows.iter().zip(rects) {
        let down = room.y_range();
        assert!(row.top() <= down.min && down.max <= row.bottom(), "{c}");
        assert!(room.left() > layout.gutter.left() && room.right() < layout.plot.left());
        assert_eq!(words_in(&h, *room), Vec::<String>::new(), "{c}");
    }
    let heads: Vec<usize> = rooms.heads.iter().map(|x| x.group).collect();
    assert_eq!(heads, [0, 1, 2], "a group with no row keeps its band");
    assert_eq!(rooms.heads[1].rect.bottom(), rooms.heads[2].rect.top());
    for name in ["first", "folded", "second"] {
        assert!(!texts(&h).iter().any(|(t, _)| t == name), "{name}");
    }
}

#[test]
fn a_row_says_what_the_host_has_for_it_until_the_pointer_reads_it() {
    let (mut h, _gate) = taking();
    let says = |channel, words: &str| RowSays {
        channel,
        words: vec![words.into()],
        more: String::new(),
        made: false,
    };
    h.state_mut().taking.as_mut().unwrap().says = vec![says(I, "over it"), says(DIO3, "40 edges")];
    h.run_steps(2);
    let room = |h: &Harness<'_, Host>, c: usize| {
        let rows = rooms(h).rows;
        rows.iter().find(|r| r.0 == c).unwrap().1
    };
    assert_eq!(words_in(&h, room(&h, DIO3)), ["40 edges"]);
    let over = room(&h, I);
    let analog = over.translate(vec2(0.0, -over.height()));
    assert!(words_in(&h, analog).contains(&"over it".into()));
    h.hover_at(drawn(&h).layout.lanes[4].center());
    h.run_steps(2);
    assert_eq!(words_in(&h, room(&h, DIO3)), ["low"]);
}

/// Where a digital row's words have no room right of the host's fields, it says the first of the
/// shorter that has, whole, or nothing; and all of it where the pointer rests on that.
#[test]
fn a_row_says_what_has_room_whole() {
    let (mut h, _gate) = taking();
    h.state_mut().taking.as_mut().unwrap().says = vec![RowSays {
        channel: DIO3,
        words: ["15,286 edges", "15,286"].map(String::from).into(),
        more: String::new(),
        made: false,
    }];
    h.run_steps(2);
    let room = |h: &Harness<'_, Host>| {
        let rows = rooms(h).rows;
        rows.iter().find(|r| r.0 == DIO3).unwrap().1
    };
    let at = |h: &Harness<'_, Host>| {
        let said = texts(h).into_iter().find(|(t, _)| t.starts_with("15,286"));
        said.map(|(t, r)| (t, r.left(), r.right()))
    };
    let (whole, from, end) = at(&h).unwrap();
    assert_eq!(whole, "15,286 edges");
    let mut leave = |points: f32| {
        let fields = end - room(&h).left() - points;
        h.state_mut().taking.as_mut().unwrap().fields = fields;
        h.run_steps(2);
        at(&h)
    };
    let (short, left, right) = leave(end - from).unwrap();
    assert_eq!((&*short, right), ("15,286", end));
    assert_eq!(leave(end - left), None);
    leave(end - left + 6.0).unwrap();
    h.hover_at(egui::pos2(end - 4.0, room(&h).center().y));
    h.run_steps(90);
    let told = texts(&h).into_iter().filter(|(t, _)| t == "15,286 edges");
    assert_eq!(told.count(), 1);
}

/// However short the reader makes its row, an analog channel's reading stands under the host's
/// fields, clear of the row's handle and of its scale's lower figure.
#[test]
fn an_analog_rows_reading_has_its_room_under_the_fields() {
    let (mut h, _gate) = taking();
    let host = h.state_mut();
    host.height = Some(100.0);
    host.state.heights.insert(I, 40.0);
    host.state.y = crate::Y::Fixed {
        low: 0.000_349_9,
        high: 0.000_350_1,
    };
    h.run_steps(2);
    h.hover_at(drawn(&h).layout.traces[0].center());
    h.run_steps(2);
    let (row, plot) = (drawn(&h).layout.traces[0], drawn(&h).layout.plot);
    let beside = |r: &Rect| row.y_range().contains(r.center().y) && r.right() < plot.left();
    let said: Vec<_> = (texts(&h).into_iter()).filter(|(_, r)| beside(r)).collect();
    let [_, (_, lower), (_, reading)] = &said[..] else {
        panic!("{said:?}")
    };
    assert!(reading.top() > rooms(&h).rows[0].1.bottom(), "{said:?}");
    assert!(reading.bottom() <= row.bottom() - 4.0, "{said:?} in {row}");
    assert!(reading.right() <= lower.left() - 8.0, "{said:?}");
}

#[test]
fn the_room_over_the_names_ends_where_their_time_starts() {
    let (mut h, _gate) = taking();
    let rest = rooms(&h).over;
    h.hover_at(drawn(&h).layout.plot.center());
    h.run_steps(2);
    let over = rooms(&h).over;
    let mut said = texts(&h).into_iter();
    let time = said
        .find(|(_, r)| rest.contains(r.center()))
        .expect("a time")
        .1;
    assert!(over.right() < time.left() && time.right() < rest.right() + 1.0);
    assert_eq!(over.left_top(), rest.left_top());
}

#[test]
fn a_row_that_isnt_taken_is_pale() {
    let (h, _gate) = taking();
    let veil = palette().surface.gamma_multiply(0.6);
    let layout = drawn(&h).layout;
    let pale = |r: &Rect| rects_of(&h, *r, veil) == [*r];
    assert!(!pale(&layout.traces[0]));
    let lanes: Vec<bool> = layout.lanes.iter().map(pale).collect();
    assert_eq!(lanes, [false, false, false, true, false]);
}

/// The rows of the frame drawn last, each by its channel, and how far down it is.
fn rows_down(h: &Harness<'_, Host>) -> Vec<(usize, egui::Rangef)> {
    let rows = drawn(h).rows.into_iter();
    rows.map(|(c, r)| (c.unwrap(), r.at)).collect()
}

/// A frame of a picture, and the rows it has.
fn pictured(h: &mut Harness<'_, Host>) -> Vec<(usize, egui::Rangef)> {
    h.state_mut().grips = false;
    h.step();
    rows_down(h)
}

/// A picture has the rows taken, each as tall as the window has it and one under the other to the
/// picture's end, under the names of the groups they are of, and leaves the host no room.
#[test]
fn a_picture_closes_up_over_what_isnt_taken() {
    let (mut h, _gate) = taking();
    let window = rows_down(&h);
    let picture = pictured(&mut h);
    let taken: Vec<usize> = picture.iter().map(|r| r.0).collect();
    assert_eq!(taken, [I, UNDER, DIO0, DIO1, DIO3]);
    let tall = |rows: &[(usize, egui::Rangef)], of: usize| {
        let row = rows.iter().find(|r| r.0 == of).unwrap();
        row.1.span()
    };
    for &c in &taken {
        assert!((tall(&picture, c) - tall(&window, c)).abs() < 0.01, "{c}");
    }
    let shown = drawn(&h);
    let gaps = picture.windows(2).map(|two| two[1].1.min - two[0].1.max);
    let band = shown.layout.heads[1].rect.height();
    assert_eq!(
        gaps.map(|g| g.round()).collect::<Vec<_>>(),
        [0.0, 0.0, band, 0.0]
    );
    assert_eq!(shown.picture.bottom(), picture[4].1.max);
    assert_eq!(shown.rooms, None);
    let says = |name: &str| texts(&h).iter().any(|(t, _)| t == name);
    assert_eq!(["first", "folded", "second"].map(says), [true, false, true]);
}

/// The first row that the window shows is the picture's first, whatever goes over it.
#[test]
fn a_picture_of_rows_scrolled_starts_with_the_first_shown() {
    let (mut h, _gate) = taking();
    let host = h.state_mut();
    host.taking.as_mut().unwrap().channels = vec![I, DIO0, DIO1, DIO3];
    host.state
        .heights
        .extend([UNDER, DIO0, DIO1, DIO2, DIO3].map(|c| (c, 200.0)));
    h.run_steps(2);
    let (window, layout) = (rows_down(&h), drawn(&h).layout);
    let over = layout.plot.top() - layout.rect.top();
    let row = |rows: &[(usize, egui::Rangef)], c| rows.iter().find(|r| r.0 == c).unwrap().1;
    // Half of DIO0 is over the top of what shows, and UNDER, which isn't taken, whole.
    let middle = row(&window, DIO0).center();
    h.state_mut().seen = Some(egui::Rangef::new(middle - over, middle + 150.0));
    h.run_steps(2);
    let picture = pictured(&mut h);
    let shown = drawn(&h);
    assert_eq!(shown.layout.plot.top(), middle);
    assert_eq!(row(&picture, DIO0), row(&window, DIO0));
    // The band of the group with no row is gone.
    let band = shown.layout.heads[1].rect.height();
    assert_eq!(row(&picture, DIO1).min, row(&window, DIO1).min - band);
    // With that row left out too, the next one's band is the first thing in it.
    h.state_mut().taking.as_mut().unwrap().channels = vec![I, DIO1, DIO3];
    let picture = pictured(&mut h);
    assert_eq!(row(&picture, DIO1).min, middle + band);
}

#[test]
fn only_the_channel_the_host_names_has_its_ends_in_its_row() {
    let (mut h, _gate) = taking();
    let start = |h: &Harness<'_, Host>, name: &str| {
        let label = format!("Start of what is kept of {name}");
        h.query_by_label(&label).is_some()
    };
    assert!(!start(&h, "DIO0") && !start(&h, "DIO3"));
    h.state_mut().taking.as_mut().unwrap().cut = Some(DIO3);
    h.run_steps(2);
    assert!(!start(&h, "DIO0") && start(&h, "DIO3"));
}

/// Dragged from its middle, a group's band aligns it. A press that lets go where it was leaves the
/// group alone, though one of its edges is within a let-go's reach of another group's.
#[test]
fn a_groups_band_drags_it_and_a_press_alone_leaves_it() {
    let (mut h, _gate) = taking();
    let band = rooms(&h).heads[2].rect;
    let at = band.center();
    drag(&mut h, at, vec2(50.0, 0.0), Modifiers::ALT);
    assert_eq!(shape(&mut h).align(2), 50 * PER);
    assert_eq!(h.state().shape_changes, [ShapeChange::Aligned { group: 2 }]);
    // DIO3's fall 15 points short of under_range's rise.
    shape(&mut h).set_align(2, -560 * MS);
    landed_moved(&mut h);
    drag(&mut h, at, Vec2::ZERO, Modifiers::NONE);
    assert_eq!(shape(&mut h).align(2), -560 * MS);
    drag(&mut h, at, vec2(1.0, 0.0), Modifiers::NONE);
    assert_eq!(
        shape(&mut h).align(2),
        -530 * MS,
        "one that moved lands on it"
    );
}

/// Pressed on the host's words, or pressed and not moved, it stays where it is, though an edge lies
/// within reach; dragged from the words further than a click goes, it follows.
#[test]
fn a_press_on_a_band_or_on_its_words_moves_nothing() {
    let (mut h, _gate) = taking();
    let at = rooms(&h).heads[2].rect.center();
    // DIO3's fall 3 points short of under_range's rise.
    let near = -536 * MS;
    shape(&mut h).set_align(2, near);
    landed_moved(&mut h);
    drag(&mut h, at, Vec2::ZERO, Modifiers::NONE);
    assert_eq!(shape(&mut h).align(2), near, "pressed on the band");
    h.state_mut().taking.as_mut().unwrap().pressed = true;
    drag(&mut h, at, vec2(4.0, 0.0), Modifiers::NONE);
    assert_eq!(shape(&mut h).align(2), near, "pressed on the words");
    drag(&mut h, at, vec2(20.0, 0.0), Modifiers::ALT);
    assert_eq!(shape(&mut h).align(2), near + 20 * PER);
}

const START: &str = "Start of what is kept";
const END: &str = "End of what is kept";

/// `taking` with the strip over the rows, over the whole recording: 20 s.
fn ends() -> (Harness<'static, Host>, Arc<Gate>) {
    let (mut h, gate) = taking();
    h.state_mut().over = Some(Over::default());
    h.state_mut().state.window = crate::Window::At(0..20 * SECOND);
    answered(&mut h, 0..20 * SECOND);
    h.run_steps(2);
    (h, gate)
}

/// Ticks a point across the strip, which is as wide as the plot.
fn per(h: &Harness<'_, Host>) -> f64 {
    20.0 * SECOND as f64 / f64::from(drawn(h).layout.plot.width())
}

fn keeps(h: &mut Harness<'_, Host>) -> Vec<(usize, Option<Range<i64>>)> {
    let shape = shape(h);
    [I, DIO0, DIO2, DIO3].map(|c| (c, shape.keep(c))).to_vec()
}

fn press(h: &mut Harness<'_, Host>, modifiers: Modifiers, key: egui::Key) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(2);
}

/// Dragged in from the strip's start, the end cuts every channel there, those that aren't taken with
/// them, on an edge within six points unless Alt is held. A part of one channel that starts later
/// stays; dragged back out, the end takes the others with it, and past where that one starts, it too.
#[test]
fn an_end_dragged_along_the_strip_cuts_every_channel() {
    let (mut h, _gate) = ends();
    shape(&mut h).set_keep(DIO0, Some(9 * SECOND..15 * SECOND));
    h.run_steps(2);
    let bar = h.get_by_label(START).rect();
    let plot = drawn(&h).layout.plot;
    assert_eq!(bar.right(), plot.left(), "outside what is kept");
    // Three points past the rise at 5 s, two past DIO3's fall after it.
    let by = (5 * SECOND) as f64 / per(&h) + 3.0;
    let from = bar.center();
    drag(&mut h, from, vec2(by as f32, 0.0), Modifiers::NONE);
    let last = h.state().shape_changes.last().copied();
    assert_eq!(last, Some(ShapeChange::TrimmedAll));
    let rest = |k: &(usize, Option<Range<i64>>)| k.1.as_ref().map(|k| k.start);
    let starts = |h: &mut Harness<'_, Host>| keeps(h).iter().map(rest).collect::<Vec<_>>();
    let fall = Some(5 * SECOND + 30 * MS);
    assert_eq!(starts(&mut h), [fall, Some(9 * SECOND), fall, fall]);
    let at = h.get_by_label(START).rect().center();
    drag(&mut h, at, vec2(20.0, 0.0), Modifiers::ALT);
    let free = fall.map(|t| t + (20.0 * per(&h)).round() as i64);
    assert_eq!(starts(&mut h), [free, Some(9 * SECOND), free, free]);
    let at = h.get_by_label(START).rect().center();
    drag(&mut h, at, vec2(-600.0, 0.0), Modifiers::ALT);
    assert_eq!(starts(&mut h), [None, Some(9 * SECOND), None, None]);
}

/// A press on an end that lets go where it was cuts nothing, though an edge is within a snap of it.
#[test]
fn a_press_on_an_end_cuts_nothing() {
    let (mut h, _gate) = ends();
    let off = SECOND + (3.0 * per(&h)) as i64;
    for c in [I, UNDER, DIO0, DIO1, DIO2, DIO3] {
        shape(&mut h).set_keep(c, Some(off..19 * SECOND));
    }
    h.run_steps(2);
    let was = keeps(&mut h);
    let at = h.get_by_label(START).rect().center();
    drag(&mut h, at, Vec2::ZERO, Modifiers::NONE);
    assert_eq!(keeps(&mut h), was);
    assert_eq!(h.state().shape_changes, []);
}

/// Its keys move an end about a point of the plot, ten with Shift, and Home puts the start back. Escape
/// takes back the whole run, and leaves the focus.
#[test]
fn an_ends_keys_move_it_and_escape_takes_the_run_back() {
    let (mut h, _gate) = ends();
    h.get_by_label(END).focus();
    h.run_steps(2);
    let step = per(&h).round() as i64;
    press(&mut h, Modifiers::NONE, egui::Key::ArrowLeft);
    press(&mut h, Modifiers::SHIFT, egui::Key::ArrowLeft);
    let end = 20 * SECOND - 11 * step;
    let kept = |c: usize, k: &[(usize, Option<Range<i64>>)]| {
        let of = k.iter().find(|k| k.0 == c).unwrap();
        of.1.as_ref().map(|k| k.end)
    };
    let now = keeps(&mut h);
    assert!(
        kept(DIO3, &now).is_some_and(|e| (e - end).abs() <= SECOND / 1000),
        "{now:?}"
    );
    press(&mut h, Modifiers::NONE, egui::Key::Escape);
    assert!(keeps(&mut h).iter().all(|k| k.1.is_none()));
    assert!(h.get_by_label(END).is_focused());
    press(&mut h, Modifiers::NONE, egui::Key::ArrowLeft);
    assert!(keeps(&mut h).iter().all(|k| k.1.is_some()));
    press(&mut h, Modifiers::NONE, egui::Key::End);
    assert!(keeps(&mut h).iter().all(|k| k.1.is_none()));
    h.get_by_label(START).focus();
    h.run_steps(2);
    for (key, all) in [(egui::Key::ArrowRight, false), (egui::Key::Home, true)] {
        press(&mut h, Modifiers::NONE, key);
        assert!(keeps(&mut h).iter().all(|k| k.1.is_none() == all));
    }
}

/// Types `text` in the field of the time `label` and presses Enter.
fn type_time(h: &mut Harness<'_, Host>, label: &str, text: &str) {
    let at = h.get_by_label(label).rect().center();
    h.hover_at(at);
    h.step();
    button(h, at, true);
    button(h, at, false);
    h.run_steps(2);
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
    press(h, Modifiers::NONE, egui::Key::Enter);
}

/// A time typed over an end's puts it there, a number alone in the unit it was in. One that is none
/// says so under the field, and with no channel taken there is nothing to cut.
#[test]
fn a_time_typed_at_an_end_puts_it_there() {
    let (mut h, _gate) = ends();
    let first = "Time of the start of what is kept";
    type_time(&mut h, first, "1500 ms");
    let cut = SECOND * 3 / 2..20 * SECOND;
    assert_eq!(keeps(&mut h)[3], (DIO3, Some(cut)));
    type_time(&mut h, "Time of the end of what is kept", "12");
    assert_eq!(keeps(&mut h)[3], (DIO3, Some(SECOND * 3 / 2..12 * SECOND)));
    let says = |h: &Harness<'_, Host>, words: &str| texts(h).iter().any(|(t, _)| t == words);
    type_time(&mut h, first, "soon");
    assert!(says(&h, "Write a time as \"12.4 ms\""));
    assert_eq!(keeps(&mut h)[3], (DIO3, Some(SECOND * 3 / 2..12 * SECOND)));
    press(&mut h, Modifiers::NONE, egui::Key::Escape);
    assert!(!says(&h, "Write a time as \"12.4 ms\"") && !says(&h, "soon"));
    h.state_mut().taking.as_mut().unwrap().channels.clear();
    h.run_steps(2);
    type_time(&mut h, first, "1 s");
    assert!(says(&h, "Take a channel first"));
}

/// Where both times have no room, the one of the end in use shows, and the bars stay.
#[test]
fn only_the_time_of_the_end_in_use_shows_where_both_have_no_room() {
    let (mut h, _gate) = ends();
    let times = |h: &Harness<'_, Host>| {
        let fields = h.query_all_by_label_contains("of what is kept");
        let fields = fields.filter_map(|n| n.accesskit_node().label());
        fields.filter(|l| l.starts_with("Time")).collect::<Vec<_>>()
    };
    let (first, last) = (
        "Time of the start of what is kept",
        "Time of the end of what is kept",
    );
    assert_eq!(times(&h), [first, last]);
    let near = (10.0 * per(&h)) as i64;
    // Too near the start of the recording for a time outside.
    for c in [I, UNDER, DIO0, DIO1, DIO2, DIO3] {
        shape(&mut h).set_keep(c, Some(near..3 * near));
    }
    h.run_steps(3);
    assert_eq!(times(&h), Vec::<String>::new());
    for (bar, time) in [(START, first), (END, last)] {
        let at = h.get_by_label(bar).rect().center();
        h.hover_at(at);
        h.run_steps(3);
        assert_eq!(times(&h), [time]);
    }
}

/// The name beside the strip ends short of its first bar, what the page has next stands under the
/// graph, and the trim an end made isn't the scissors': they keep A to B, not put back what was there.
#[test]
fn the_ends_leave_the_name_its_room_and_the_scissors_their_own_trim() {
    let (mut h, _gate) = ends();
    let bar = h.get_by_label(START).rect();
    let corner = drawn(&h).corner.unwrap();
    assert!(corner.name.right() < bar.left());
    assert!(h.state().next >= h.state().rect.bottom());
    let mut cursors = Cursors::default();
    for t in [2 * SECOND, 8 * SECOND] {
        cursors.place_at(t);
    }
    h.state_mut().cursors = Some(cursors);
    h.state_mut().tools = Some(CursorTools::default());
    h.run_steps(3);
    let from = bar.center();
    drag(&mut h, from, vec2(60.0, 0.0), Modifiers::ALT);
    assert!(keeps(&mut h).iter().all(|k| k.1.is_some()));
    let (keep, back) = (
        "Keep only A to B of every channel",
        "Put back what each channel kept",
    );
    h.run_steps(3);
    assert!(h.query_by_label(keep).is_some() && h.query_by_label(back).is_none());
}
