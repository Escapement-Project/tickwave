//! More than a list holds, drawn: how many there are of each row against how many it takes, and
//! where in the recording they lie, with a stretch over them that the reader moves, as long as a
//! list takes from there.

use std::ops::Range;

use egui::{
    Align, Align2, CursorIcon, EventFilter, Key, Layout, Rect, Role, ScrollArea, Sense, Stroke, Ui,
    WidgetInfo, pos2, vec2,
};
use escapement_tickwave_decode::grouped;
use escapement_tickwave_present::Density;
use escapement_tickwave_present::decoding::{Listing, Running, SearchFor};
use escapement_tickwave_view::readouts::format_interval;

use super::act::Act;
use super::{Did, List, Narrow, Over, SIDE, Scene, ShelfState, within};
use crate::draw::hatched;
use crate::keys::{self, KEYS};
use crate::modal::button_height;
use crate::palette::Palette;

/// How tall a bar's row and the map are, and how wide the names of the bars.
const ROW: f32 = 22.0;
const MAP: f32 = 56.0;
/// The room of the bars' line, over them and under.
const LIMIT: f32 = 32.0;
/// What lists the stretch stands beside the map in a room this wide, and then has this much of it.
const BESIDE: f32 = 760.0;
const LISTS: f32 = 300.0;
const NAMES: f32 = 200.0;
const COUNTS: f32 = 110.0;
/// How wide a column of the map is.
const COLUMN: f32 = 3.0;

/// Where the reader put the stretch, from its start.
pub(super) type Dragged = Option<i64>;

/// A bar: what it is of, how many there are after how many others, and what a press on it opens.
struct Bar {
    name: String,
    after: u64,
    count: u64,
    opens: Option<List>,
}

/// Draws what there is of analysis `lane` in what `ui` has left; how tall it is.
pub(super) fn show(
    ui: &mut Ui,
    state: &ShelfState,
    scene: &Scene<'_>,
    lane: Option<usize>,
    did: &mut Did,
) -> f32 {
    let (Some(r), Some(lane)) = (scene.r, lane) else {
        return 0.0;
    };
    let most = r.list_at_most();
    let bars = bars(r, scene, lane);
    let room = ui.available_rect_before_wrap();
    let beside = room.width() >= BESIDE;
    let button = if beside { 0.0 } else { button_height(ui) + 4.0 };
    let (above, under) = (bars.len() as f32 * ROW + LIMIT, MAP + button + 6.0);
    // The map keeps its room at the foot, and the bars scroll over it where they are many.
    let edge = (room.top() + above).min(room.bottom() - under);
    let mut over = within(ui, room.with_max_y(edge), "bars");
    ScrollArea::vertical()
        .auto_shrink(false)
        .show(&mut over, |ui| against(ui, &bars, most, scene, did));
    let ui = &mut within(ui, room.with_min_y(edge), "map");
    map(ui, state, scene, (r, lane, most, beside), did);
    above + under
}

/// How many items lane `k`'s row `row` starts in `at`; of every row with none.
fn count(r: &Running, k: usize, row: Option<usize>, at: &Range<i64>) -> u64 {
    let lane = &r.lanes[k];
    let counts: &Density = lane.overview.as_ref().unwrap_or(&lane.tally);
    (counts.rows().iter().enumerate())
        .filter(|(_, of)| row.is_none_or(|row| row == **of))
        .map(|(n, _)| (counts.row_count(n, counts.row_scale(n, 0.0), at.start, at.end)).0)
        .sum()
}

/// How many items a list of lane `k` over `at` decodes: those of every analysis it reads or that
/// reads what it does, parts included.
pub(super) fn chain(r: &Running, k: usize, at: &Range<i64>) -> u64 {
    let root = r.lanes[k].root;
    (0..r.lanes.len())
        .filter(|&j| r.lanes[j].root == root)
        .map(|j| count(r, j, None, at))
        .sum()
}

/// How many items lane `k` may come to have of the kinds that `narrow` shows, with others of their
/// rows: no telling while it is still counted.
pub(super) fn shown(r: &Running, k: usize, narrow: Option<&Narrow>) -> u64 {
    let lane = &r.lanes[k];
    if lane.overview.is_none() && r.done(k).is_some() {
        return u64::MAX;
    }
    let hides = |kind: usize| {
        narrow.is_some_and(|n| n.hidden.iter().any(|hidden| usize::from(hidden.0) == kind))
    };
    let kinds = || lane.schema.kinds.iter().enumerate();
    let shown = |row| kinds().any(|(n, kind)| kind.row == row && !hides(n));
    (0..lane.schema.rows.len())
        .filter(|&row| shown(row))
        .map(|row| count(r, k, Some(row), &(0..r.recording.length())))
        .sum()
}

/// All there are; then what they are, each row's after those before it, for a list decodes all of
/// them whatever it shows; and what is short enough to list by itself.
fn bars(r: &Running, scene: &Scene<'_>, lane: usize) -> Vec<Bar> {
    let all = 0..scene.length;
    let whole = match r.listed() {
        Some(Listing::TooMany(n)) => n,
        _ => chain(r, lane, &all),
    };
    let mut bars = vec![Bar {
        name: "all".to_owned(),
        after: 0,
        count: whole,
        opens: None,
    }];
    let mut after = 0;
    let mut add = |name: String, count: u64| {
        if count > 0 {
            bars.push(Bar {
                name,
                after,
                count,
                opens: None,
            });
            after += count;
        }
    };
    let schema = scene.analyses[lane].schema;
    for (row, name) in schema.rows.iter().enumerate() {
        add(name.to_string(), count(r, lane, Some(row), &all));
    }
    let root = r.lanes[lane].root;
    for j in (0..r.lanes.len()).filter(|&j| j != lane && r.lanes[j].root == root) {
        add(r.lanes[j].name.clone(), count(r, j, None, &all));
    }
    if let Some(s) = r.search(SearchFor::Errors).filter(|s| s.count() > 0) {
        bars.push(Bar {
            name: "errors".to_owned(),
            after: 0,
            count: s.count() as u64,
            opens: Some(List::Errors),
        });
    }
    bars
}

/// The bars, against a line at how many a list takes.
fn against(ui: &mut Ui, bars: &[Bar], most: u64, scene: &Scene<'_>, did: &mut Did) {
    let p = scene.p;
    ui.add_space(4.0);
    let wide = ui.available_width() - 2.0 * SIDE;
    let room = (wide - NAMES - COUNTS).max(40.0);
    let widest = bars
        .iter()
        .map(|b| b.after + b.count)
        .max()
        .unwrap_or(1)
        .max(most);
    let left = ui.cursor().left() + SIDE;
    let x = |n: u64| left + NAMES + room * (n as f32 / widest as f32);
    let top = ui.cursor().top();
    for bar in bars {
        let (_, row) = ui.allocate_space(vec2(ui.available_width(), ROW));
        let y = row.center().y;
        let painter = ui.painter();
        let (from, to) = (
            x(bar.after),
            x(bar.after + bar.count).max(x(bar.after) + 2.0),
        );
        let at = Rect::from_min_max(pos2(from, y - 6.0), pos2(to, y + 6.0));
        let ink = if bar.opens.is_some() {
            p.fault_ink
        } else {
            p.ink_2
        };
        let line = x(most).clamp(from, to);
        painter.rect_filled(at.with_max_x(line), 0.0, ink);
        let past = at.with_min_x(line);
        if past.width() > 0.0 {
            let mut shapes = Vec::new();
            hatched(past, past.left(), past.right(), p, &mut shapes);
            painter.extend(shapes);
            let edge = Stroke::new(1.0, p.grip);
            painter.rect_stroke(past, 0.0, edge, egui::StrokeKind::Inside);
        }
        let count = pos2(left + wide, y);
        let says = grouped(bar.count);
        painter.text(count, Align2::RIGHT_CENTER, says, p.figures.clone(), p.ink);
        let name = Rect::from_x_y_ranges(left..=left + NAMES - 12.0, row.y_range());
        named(ui, name, bar, p, did);
    }
    let bottom = ui.cursor().top();
    let line = [pos2(x(most), top), pos2(x(most), bottom + 4.0)];
    let dashes = egui::Shape::dashed_line(&line, Stroke::new(1.0, p.ink), 4.0, 3.0);
    ui.painter().extend(dashes);
    let (_, row) = ui.allocate_space(vec2(ui.available_width(), 20.0));
    let says = format!("a list holds {}", grouped(most));
    let galley = (ui.painter()).layout_no_wrap(says, p.labels.clone(), p.ink_2);
    let at = (x(most) + 6.0).min(left + wide - galley.size().x);
    let y = row.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(at, y), galley, p.ink_2);
}

/// The name of `bar` in `at`, a link where it opens a list.
fn named(ui: &mut Ui, at: Rect, bar: &Bar, p: &Palette, did: &mut Did) {
    let Some(list) = &bar.opens else {
        let (left, font) = (at.left_center(), p.labels.clone());
        let painter = ui.painter().with_clip_rect(at);
        painter.text(left, Align2::LEFT_CENTER, &bar.name, font, p.ink_2);
        return;
    };
    let words = egui::RichText::new(&bar.name).underline().color(p.ink);
    let link = egui::Label::new(words).sense(Sense::click());
    let middle = Layout::left_to_right(Align::Center);
    let build = egui::UiBuilder::new().max_rect(at).layout(middle);
    let link = ui.scope_builder(build, |ui| ui.add(link)).inner;
    link.widget_info(|| WidgetInfo::labeled(Role::Button, true, &bar.name));
    if link.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        did.acts.push(Act::Open(list.clone()));
    }
}

/// How much each column of the map in `at` holds, against the one that holds the most.
fn columns(painter: &egui::Painter, at: Rect, held: impl Fn(usize) -> u64, p: &Palette) {
    let columns = (at.width() / COLUMN).ceil().max(1.0) as usize;
    let counts: Vec<u64> = (0..columns).map(held).collect();
    let top = counts.iter().copied().max().unwrap_or(1).max(1);
    for (k, n) in counts.iter().enumerate().filter(|(_, n)| **n > 0) {
        let tall = (at.height() * *n as f32 / top as f32).max(1.0);
        let left = at.left() + k as f32 * COLUMN;
        let corner = pos2(left, at.bottom() - tall);
        let bar = Rect::from_min_size(corner, vec2(COLUMN - 1.0, tall));
        painter.rect_filled(bar, 0.0, p.ink_2);
    }
}

/// How long the stretch from `from` is that a list still takes, of at most `most` items.
fn holds(r: &Running, lane: usize, from: i64, most: u64) -> i64 {
    let length = r.recording.length();
    let (mut lo, mut hi) = (0, length - from);
    if chain(r, lane, &(from..length)) <= most {
        return hi;
    }
    while hi - lo > (length >> 12).max(1) {
        let mid = lo + (hi - lo) / 2;
        match chain(r, lane, &(from..from + mid)) <= most {
            true => lo = mid,
            false => hi = mid,
        }
    }
    lo
}

/// Where the items lie, and over them the stretch, which drags; `beside` it or under it what lists
/// that.
fn map(
    ui: &mut Ui,
    state: &ShelfState,
    scene: &Scene<'_>,
    (r, lane, most, beside): (&Running, usize, u64, bool),
    did: &mut Did,
) {
    let p = scene.p;
    let length = scene.length.max(1);
    let (_, row) = ui.allocate_space(vec2(ui.available_width(), MAP));
    let at = row.shrink2(vec2(SIDE, 2.0));
    let at = at.with_max_x(at.right() - if beside { LISTS } else { 0.0 });
    let ticks = |x: f32| (f64::from((x - at.left()) / at.width()) * length as f64) as i64;
    let x = |t: i64| at.left() + (t as f64 / length as f64) as f32 * at.width();
    let painter = ui.painter_at(row);
    let lead = scene.analyses[lane].schema.lead;
    let edge = |k: usize| at.left() + k as f32 * COLUMN;
    let held = |k| count(r, lane, Some(lead), &(ticks(edge(k))..ticks(edge(k + 1))));
    columns(&painter, at, held, p);
    painter.hline(at.x_range(), at.bottom(), Stroke::new(1.0, p.hair));
    let from = state
        .long
        .unwrap_or(scene.window.start)
        .clamp(0, length - 1);
    let span = from..from + holds(r, lane, from, most).max(1);
    let band = Rect::from_x_y_ranges(
        x(span.start)..=x(span.end).max(x(span.start) + 3.0),
        at.y_range(),
    );
    let id = ui.scope_id().with("stretch");
    let response = ui.interact(band.expand2(vec2(4.0, 2.0)), id, Sense::click_and_drag());
    let lit = response.hovered() || response.dragged() || response.has_focus();
    painter.rect_filled(band, 0.0, p.wash);
    let ink = if lit { p.ink } else { p.grip };
    painter.rect_stroke(band, 2.0, Stroke::new(2.0, ink), egui::StrokeKind::Inside);
    if lit {
        ui.set_cursor_icon(CursorIcon::Grab);
    }
    let step = scene.analyses[lane].map.m();
    let time = |t| format_interval(t, scene.timebase, step);
    let says = format!("{} to {}", time(span.start), time(span.end));
    response.widget_info(|| WidgetInfo::labeled(Role::Slider, true, format!("Stretch {says}")));
    let mut to = None;
    if response.dragged() {
        to = Some(from + ticks(at.left() + response.drag_delta().x));
    }
    if response.has_focus() {
        let filter = EventFilter {
            horizontal_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        for (key, far) in KEYS.taken(ui.ctx(), keys::STRETCH) {
            let by = (length / if far { 10 } else { 100 }).max(1);
            to = Some(from + if key == Key::ArrowLeft { -by } else { by });
        }
    }
    if let Some(to) = to {
        did.acts.push(Act::Stretch(to.clamp(0, length - 1)));
    }
    let button = match beside {
        true => row.with_min_x(at.right() + SIDE),
        false => Rect::from_x_y_ranges(at.x_range(), row.bottom() + 4.0..=ui.max_rect().bottom()),
    };
    let middle = Layout::left_to_right(if beside { Align::Center } else { Align::Min });
    let build = egui::UiBuilder::new().max_rect(button).layout(middle);
    if ui
        .scope_builder(build, |ui| ui.button(format!("List {says}")))
        .inner
        .clicked()
    {
        did.acts.push(Act::Over(Over::Stretch(span)));
    }
}
