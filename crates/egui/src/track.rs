//! A decode track: one analysis's items drawn under a graph, on the graph's time axis.
//!
//! Its rows are reserved from the first frame and keep their height: the rows its schema's kinds
//! declare, each with its lanes, and where asked for, its bits rows, of their parts and bits. The gutter
//! holds the analysis's name and the name the schema gives each row. The pointer resting on a box
//! shows its fullest label, start and length. Zoomed out, where items would crowd, it draws where
//! each row's items start from a `Density` ladder instead, as a crowded lane draws its edges, and
//! in each bits row where the items start whose bits it draws, so a frame's work follows the columns on
//! screen, not the capture. Rows of summary kinds draw their items there still, from the analysis's
//! summaries, where few enough meet the window. A row of a kind that says its text (a UART's bytes)
//! says it a line at a time where the items are too narrow for a letter. The pointer on a column a row
//! counts washes it, and a click there asks the host to zoom in on it (`Track::zoomed`). Conditions (an
//! item closed incomplete, a value unknown, anything the host marks) show at every zoom, and so does the
//! selected item, as an ink tick at its start while the track draws density. Lost input is shaded
//! as the waveform's lost time is, and so is all that comes after a decoder broke a rule and was
//! stopped, where the pointer says why. Input not decoded yet is hatched, and decoded input with
//! nothing in it is left bare, so the three differ without hue.

use egui::{
    Align2, CursorIcon, Rangef, Rect, Response, Sense, Shape, Stroke, Ui, Widget, pos2, vec2,
};
use escapement_tickwave_decode::{
    Element, ElementType, Id, Item, KindId, Schema, SeqId, Span, Tick,
};
use escapement_tickwave_present as present;
use escapement_tickwave_view::columns::Grid;
use escapement_tickwave_view::format::annotations::Role;
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::shade;

use crate::draw;
use crate::graph::Shown;
use crate::grip;
use crate::palette::{PROVISIONAL_DASH, Palette};

mod text_row;
use text_row::Placed;

pub use escapement_tickwave_present::{
    Density, Kept, Labels, closed_condition, condition, driver_paint as driver_paints,
};

/// A row's height, as a lane's.
pub const ROW: f32 = 24.0;
/// A provisional item's dashed outline: its dashes and the gaps between them, in points.
const DASH: f32 = PROVISIONAL_DASH[0];
const GAP: f32 = PROVISIONAL_DASH[1];
const PAD: f32 = 3.0;
/// The radius of a box's corners.
const CORNER: f32 = 2.0;
/// The foot of an item's box that an error happened to; and an error's mark on a row that counts its
/// items: how wide it is at least, and how tall.
const FOOT: f32 = 3.0;
const ERROR: egui::Vec2 = vec2(3.0, 4.0);
/// Room in the gutter at either side of its names, and between a track's name and its rows'.
const GUTTER_PAD: f32 = 6.0;
/// The room at the left of a track's name for its grip's dots, there whether or not it has one.
const NAME_LEFT: f32 = grip::DOTS;
/// How near a column the pointer finds it, in points: a crowded track's columns are a few wide.
const COLUMN_PT: f32 = 3.0;
const NAME_GAP: f32 = 12.0;
/// How far left of the plot a row of more than one lane has its bracket, between its name, which
/// ends `GUTTER_PAD` left of the plot, and the plot.
pub(crate) const BRACKET: f32 = 4.0;

/// The names of the rows that draw the parts and bits of its schema's items, with `parts`; none
/// without.
fn bits_rows(schema: &Schema, parts: bool) -> Vec<&str> {
    schema.bits_rows().filter(|_| parts).collect()
}

/// Each row its schema names, by the first lane it takes, in lane order.
fn named_rows<'s>(schema: &'s Schema, rows: &[std::ops::Range<usize>]) -> Vec<(usize, &'s str)> {
    let mut named: Vec<(usize, &str)> = (schema.kinds.iter().zip(rows))
        .filter_map(|(k, lanes)| Some((lanes.start, schema.rows.get(k.row)?.as_ref())))
        .collect();
    named.sort_unstable();
    named.dedup();
    named
}

/// The gutter a track of `schema` named `name` takes: its name at the left, then its rows'
/// names. A host drawing tracks under a graph passes the widest to `Graph::gutter`. A bits row
/// the schema names has its name in a lane of its own, so it needs no room beside the track's.
pub fn gutter(ui: &Ui, palette: &Palette, name: &str, schema: &Schema) -> f32 {
    let measure = |t: String| {
        let galley = ui
            .painter()
            .layout_no_wrap(t, palette.labels.clone(), palette.ink);
        galley.size().x
    };
    let (_, rows) = schema.layout();
    let widest = (named_rows(schema, &rows).into_iter())
        .map(|(_, n)| measure(n.to_owned()) + NAME_GAP)
        .fold(0.0, f32::max);
    let bits = (schema.bits.iter())
        .map(|row| measure(row.name.to_string()))
        .fold(0.0, f32::max);
    (2.0 * GUTTER_PAD + (NAME_LEFT + measure(name.to_owned()) + widest).max(bits)).ceil()
}

/// Where a track drawn at `rect` draws its analysis's name, `name`: at the gutter's left, across
/// its first row's middle.
pub(crate) fn name_rect(ui: &Ui, palette: &Palette, rect: Rect, name: &str) -> Rect {
    let galley =
        (ui.painter()).layout_no_wrap(name.to_owned(), palette.labels.clone(), palette.ink);
    let at = pos2(rect.left() + NAME_LEFT + GUTTER_PAD, rect.top() + ROW / 2.0);
    Align2::LEFT_CENTER.anchor_size(at, galley.size())
}

/// Where a track's row name sits: ending `GUTTER_PAD` left of the plot, across the middle `y`.
fn row_name_at(plot_left: f32, y: f32) -> egui::Pos2 {
    pos2(plot_left - GUTTER_PAD, y)
}

/// The roles a decoder declares, as a graph takes them: named, labelled with their names, with
/// no look of their own, so the host's or the sidecar's look for the name draws them.
pub fn decoder_roles(schema: &Schema) -> Vec<Role> {
    (schema.roles.iter())
        .map(|r| Role {
            name: r.to_string(),
            label: r.to_string(),
            colour: None,
            weight: 0.0,
            dash: None,
        })
        .collect()
}

/// An analysis's items under a graph, on the window and plot the graph drew last.
pub struct Track<'a> {
    shown: &'a Shown,
    name: &'a str,
    schema: &'a Schema,
    items: &'a std::collections::BTreeMap<Id, Item>,
    density: &'a Density,
    labels: &'a Labels,
    /// Words that stand in place of an item's labels.
    said: Option<&'a std::collections::BTreeMap<Id, String>>,
    palette: &'a Palette,
    map: Mapping,
    settled: Tick,
    lost: &'a [Span],
    stopped: Option<(Tick, String)>,
    parts: bool,
    provisional: bool,
    selected: Option<Id>,
    lit: Option<Span>,
    timebase: Option<Ratio>,
    summaries: Option<(&'a std::collections::BTreeMap<Id, Item>, present::Reach)>,
    to_counts: bool,
    wrong: Option<&'a present::wrong::Wrong>,
    /// Which of its items are errors, where not every one of an error kind is.
    errs: Option<&'a dyn Fn(&Item) -> bool>,
    errors: &'a [i64],
    /// The lanes its rows take together, and each kind's range of them.
    lanes: usize,
    rows: Vec<std::ops::Range<usize>>,
    kept: Option<&'a mut Kept>,
    /// An x across the plot to say what lies under (`Track::found`).
    under: Option<f32>,
}

/// What lies under the x a host asked a track about: the item whose box spans it, its topmost lane
/// first, or the middle of the column a crowded track counts its items in there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Under {
    Item(Id),
    Counted(i64),
}

/// What the reader did on a track this frame, and what lies under the x its host asked about: the
/// host reads it off the track's response.
#[derive(Clone, Copy, Debug, Default)]
struct Answer {
    clicked: Option<Id>,
    double: bool,
    zoomed: Option<i64>,
    under: Option<Under>,
}

impl Answer {
    fn of(response: &Response) -> Self {
        (response.ctx.data(|d| d.get_temp(response.id))).unwrap_or_default()
    }
}

impl<'a> Track<'a> {
    /// `items` are an analysis's, kept by its store, placed on the axis by `map` (its source's
    /// timeline mapping). `settled` is where decoding has reached; past it the track hatches.
    #[expect(clippy::too_many_arguments, reason = "each is the track's own")]
    pub fn new(
        shown: &'a Shown,
        name: &'a str,
        schema: &'a Schema,
        items: &'a std::collections::BTreeMap<Id, Item>,
        density: &'a Density,
        labels: &'a Labels,
        palette: &'a Palette,
        map: Mapping,
    ) -> Self {
        let (lanes, rows) = schema.layout();
        Self {
            shown,
            name,
            schema,
            items,
            density,
            labels,
            said: None,
            palette,
            map,
            settled: Tick::MAX,
            lost: &[],
            stopped: None,
            parts: false,
            provisional: false,
            selected: None,
            lit: None,
            timebase: None,
            summaries: None,
            to_counts: false,
            wrong: None,
            errs: None,
            errors: &[],
            lanes,
            rows,
            kept: None,
            under: None,
        }
    }

    /// Says what lies under `x` across the plot, for `Track::found` to read after it draws.
    pub(crate) fn under(mut self, x: Option<f32>) -> Self {
        self.under = x;
        self
    }

    /// What lay under the x the track with `response` was asked about this frame (`Track::under`).
    pub(crate) fn found(response: &Response) -> Option<Under> {
        Answer::of(response).under
    }

    /// The lanes its items took when it was last drawn: an item still in the window keeps its
    /// lane, though those before it leave. The host keeps one for each analysis, from frame to
    /// frame; without one, the items are laid afresh.
    pub fn kept(mut self, kept: &'a mut Kept) -> Self {
        self.kept = Some(kept);
        self
    }

    /// Where decoding has reached, on the analysis's timeline.
    pub fn settled(mut self, t: Tick) -> Self {
        self.settled = t;
        self
    }

    /// Where the analysis's input was lost, on its timeline, in order and apart, as a host holds
    /// them.
    pub fn lost(mut self, lost: &'a [Span]) -> Self {
        self.lost = lost;
        self
    }

    /// Where the analysis's decoder stopped, on its timeline, and what the pointer resting past
    /// there says of it. Nothing comes from there on, so it's shaded as over lost input rather than
    /// hatched.
    pub fn stopped(mut self, at: Option<(Tick, String)>) -> Self {
        self.stopped = at;
        self
    }

    /// Whether a second row draws each item's spanned fields and their elements.
    pub fn parts(mut self, on: bool) -> Self {
        self.parts = on;
        self
    }

    /// The item the reader selected, outlined in ink as the focus is. The host keeps it, from
    /// `Track::clicked`.
    pub fn selected(mut self, id: Option<Id>) -> Self {
        self.selected = id;
        self
    }

    /// A span the reader points at elsewhere, on the analysis's timeline (`PanelState::lit`):
    /// washed across every row as the pointer's wash is, edged with hairlines.
    pub fn lit(mut self, span: Option<Span>) -> Self {
        self.lit = span;
        self
    }

    /// The ticks of the recording's axis a second, for the times its hover text gives and the rate
    /// a crowded column shades by. Without it the text gives only the item's label, and a crowded
    /// column draws in full.
    pub fn timebase(mut self, timebase: Ratio) -> Self {
        self.timebase = Some(timebase);
        self
    }

    /// The analysis's summary items and their reach (`Running::summaries_drawn`): where the track
    /// draws density, its rows of summary kinds draw these, where few enough meet the window
    /// (`summary_rows`).
    pub fn summaries(
        mut self,
        summaries: Option<(&'a std::collections::BTreeMap<Id, Item>, present::Reach)>,
    ) -> Self {
        self.summaries = summaries;
        self
    }

    /// Whether the window is left to the counts with no chain drawn for it (`Source::to_counts`):
    /// the track draws density, as where it is crowded.
    pub fn to_counts(mut self, on: bool) -> Self {
        self.to_counts = on;
        self
    }

    /// Has each item in `said` say that, in place of its labels.
    pub(crate) fn said(mut self, said: &'a std::collections::BTreeMap<Id, String>) -> Self {
        self.said = Some(said);
        self
    }

    /// What the analysis's errors happened to on the row that stands for it, `wrong`'s of its
    /// schema's `lead` row: marked there in the fault colour and said with the item's words, and an
    /// error that happened to nothing on that row drawn there itself. Without it, an error is drawn
    /// on its own row alone, as any item.
    pub fn wrong(mut self, wrong: Option<&'a present::wrong::Wrong>) -> Self {
        self.wrong = wrong;
        self
    }

    /// Has the items that `errs` says marked as errors, in place of every one of an error kind.
    pub(crate) fn errs(mut self, errs: &'a dyn Fn(&Item) -> bool) -> Self {
        self.errs = Some(errs);
        self
    }

    /// Where the analysis's errors are, in axis ticks, in order: marked at the foot of the row that
    /// stands for it where that only counts its items.
    pub fn errors(mut self, errors: &'a [i64]) -> Self {
        self.errors = errors;
        self
    }

    /// The item a click on the track with `response` landed on this frame, if one did, with the
    /// secondary button too.
    pub fn clicked(response: &Response) -> Option<Id> {
        Answer::of(response).clicked
    }

    /// The item a double click on the track with `response` landed on this frame, if one did:
    /// its second click, which `clicked` gives too.
    pub fn double_clicked(response: &Response) -> Option<Id> {
        let answer = Answer::of(response);
        answer.clicked.filter(|_| answer.double)
    }

    /// Where a click on a column the crowded track with `response` counts landed this frame, if
    /// one did, on the axis: the middle of the column, which the host zooms in on until the track
    /// draws its items apart (`Running::window_apart`).
    pub fn zoomed(response: &Response) -> Option<i64> {
        Answer::of(response).zoomed
    }

    /// Whether the items are a provisional window's, decoded from a local start without earlier
    /// context (`Derived::provisional`). They draw at the palette's `pale` opacity, outlines
    /// dashed, and density over a dashed baseline: unlike input not decoded yet, which hatches.
    pub fn provisional(mut self, on: bool) -> Self {
        self.provisional = on;
        self
    }

    /// The height it takes: a lane's for each lane its schema's rows take, and for each bits row
    /// where they are drawn. An item past its row's lanes at once draws as an overflow mark.
    pub fn height(&self) -> f32 {
        self.strips() as f32 * ROW
    }

    /// Its lanes, and its bits rows where it draws them.
    fn strips(&self) -> usize {
        self.lanes + bits_rows(self.schema, self.parts).len()
    }
}

/// Of the items a track drew: the one under a click this frame; the one under the pointer, and the
/// store its label reads linked fields from; and the topmost one under the x the host asked about, with
/// its lane.
#[derive(Default)]
struct Hit<'s> {
    clicked: Option<Id>,
    pointed: Option<(&'s Item, &'s std::collections::BTreeMap<Id, Item>)>,
    under: Option<(usize, Id)>,
}

/// The window's axis ticks across the plot's x range.
struct Scale {
    from: f64,
    per: f64,
    left: f32,
    right: f32,
}

impl Scale {
    fn x(&self, tick: f64) -> f32 {
        self.left + ((tick - self.from) / self.per) as f32
    }

    /// What shows of ticks `a` to `b`, a point wide at least.
    fn across(&self, a: f64, b: f64) -> Rangef {
        let from = self.x(a).max(self.left);
        Rangef::new(from, self.x(b).min(self.right).max(from + 1.0))
    }
}

/// Where a track's rows lie across the plot: those shown, from the top; and each lane its schema's
/// rows take and each of its bits rows, `Rect::NOTHING` where its row isn't shown.
pub(crate) struct Places {
    pub shown: Vec<Rect>,
    pub lanes: Vec<Rect>,
    pub parts: Vec<Rect>,
}

/// Whether the row or lane at `at` is one of those shown, as `Places` has them.
fn is_shown(at: Option<&Rect>) -> bool {
    at.is_some_and(Rect::is_positive)
}

/// The row of a track, its plot at `plot`, `k` rows down.
fn row(plot: Rect, k: usize) -> Rect {
    let at = pos2(plot.left(), plot.top() + k as f32 * ROW);
    Rect::from_min_size(at, vec2(plot.width(), ROW))
}

impl Widget for Track<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let _span = tracing::debug_span!("track", name = self.name).entered();
        let height = self.height();
        // Clicks, not the focus: the plot is the Tab stop for its tracks.
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::CLICK);
        let plot = Rect::from_min_max(
            pos2(self.shown.plot.start.max(rect.left()), rect.top()),
            pos2(self.shown.plot.end.min(rect.right()), rect.bottom()),
        );
        self.names(ui, rect, plot);
        let places = Places {
            shown: vec![plot],
            lanes: (0..self.lanes).map(|k| row(plot, k)).collect(),
            parts: (self.lanes..self.strips()).map(|k| row(plot, k)).collect(),
        };
        let (shapes, said) = self.draw(ui, plot, &places, &response);
        ui.painter_at(plot).extend(shapes);
        match said {
            Some(said) => response.on_hover_text_at_pointer(said),
            None => response,
        }
    }
}

impl Track<'_> {
    /// What it draws in its rows at `places`, `plot` their part of the plot, and what the pointer
    /// resting there says; what the reader did there with `response`, the response of the rows
    /// shown, is read off that (`Track::clicked`).
    pub(crate) fn draw(
        mut self,
        ui: &Ui,
        plot: Rect,
        places: &Places,
        response: &Response,
    ) -> (Vec<Shape>, Option<String>) {
        let mut own = Kept::default();
        let kept = self.kept.take().unwrap_or(&mut own);
        let p = self.palette;
        let mut answer = Answer {
            double: response.double_clicked(),
            ..Answer::default()
        };
        let mut shapes = Vec::new();
        let w = &self.shown.window;
        if plot.width() < 1.0 || w.end <= w.start {
            ui.data_mut(|d| d.insert_temp(response.id, answer));
            return (shapes, None);
        }
        let s = Scale {
            from: w.start as f64,
            per: (w.end - w.start) as f64 / f64::from(plot.width()),
            left: plot.left(),
            right: plot.right(),
        };
        let axis = |t: Tick| self.map.axis_saturating(t);
        // Past where its decoder stopped, nothing is still to come.
        let stop = self.stopped.as_ref().map(|(at, _)| axis(*at));
        let stop_x = stop.map(|at| s.x(at as f64).clamp(plot.left(), plot.right()));
        // Not decoded yet: hatched, so it differs from decoded and quiet without hue.
        let settled = axis(self.settled);
        if settled < stop.unwrap_or(i64::MAX).min(w.end) {
            let from = s.x(settled as f64).max(plot.left());
            let to = stop_x.unwrap_or(plot.right());
            for row in &places.shown {
                draw::hatched(*row, from, to, p, &mut shapes);
            }
        }
        let (hit, on_column) = self.contents(
            ui,
            (&s, plot),
            places,
            (response, kept),
            &mut answer,
            &mut shapes,
        );
        self.bands(&s, &places.shown, stop_x, &mut shapes);
        ui.data_mut(|d| d.insert_temp(response.id, answer));
        let past_stop =
            |at: egui::Pos2| !on_column && plot.contains(at) && stop_x.is_some_and(|x| at.x >= x);
        let said = match (hit.pointed, &self.stopped) {
            (Some((item, store)), _) => Some(self.hover(item, store)),
            (None, Some((_, said))) if response.hover_pos().is_some_and(past_stop) => {
                Some(said.clone())
            }
            _ => None,
        };
        (shapes, said)
    }

    /// Its items in the rows at `places`, or where it is crowded their counts and its summary
    /// rows' items, with what the reader's click and the host's x hit of them in `answer`; and
    /// whether the pointer is on a column it counts.
    fn contents(
        &self,
        ui: &Ui,
        (s, plot): (&Scale, Rect),
        places: &Places,
        (response, kept): (&Response, &mut Kept),
        answer: &mut Answer,
        shapes: &mut Vec<Shape>,
    ) -> (Hit<'_>, bool) {
        let (lanes, parts) = (&places.lanes, &places.parts);
        let (p, w) = (self.palette, &self.shown.window);
        let click = (response.clicked() || response.secondary_clicked())
            .then(|| response.interact_pointer_pos())
            .flatten();
        // Crowded where the longest item is a few points wide, or where the window holds more
        // items than its columns could show apart; and where it has no items to draw, the window
        // left to the counts.
        let crowded = self.to_counts || self.density.crowded(w, plot.width());
        let grid = bin_columns(self.shown, s, ui.pixels_per_point());
        let mut summary = present::SummaryRows::default();
        // The rows it doesn't count: those that draw their items, and those not shown.
        let mut apart = Vec::new();
        let drawn = shapes.len();
        // Crowded, it counts them, and draws the few items of its summary rows alone.
        let items = if crowded {
            if let Some((items, reach)) = &self.summaries {
                let (map, settled, width) = (&self.map, self.settled, plot.width());
                summary = present::summary_rows(self.schema, items, reach, map, w, width, settled);
            }
            apart.extend_from_slice(&summary.rows);
            let hidden = (self.schema.kinds.iter().zip(&self.rows))
                .filter(|(_, taken)| !is_shown(lanes.get(taken.start)));
            apart.extend(hidden.map(|(k, _)| k.row));
            self.density_bins(s, grid, lanes, parts, &apart, shapes);
            (self.summaries.filter(|_| !summary.rows.is_empty()))
                .map(|(items, _)| (summary.items.clone(), items))
        } else {
            let meeting = self.density.meeting(self.items, &self.map, w, self.settled);
            Some((meeting.collect(), self.items))
        };
        let hit = items.map_or_else(Hit::default, |of| {
            self.items(ui, s, (lanes, parts), click, of, kept, shapes)
        });
        answer.clicked = hit.clicked;
        answer.under = hit.under.map(|(_, id)| Under::Item(id));
        let mut on_column = false;
        if crowded {
            // Off its items, the column it counts under the pointer is washed, and a click there
            // zooms in on it.
            let column = |x: f32| self.counted_column(s, &grid, &apart, x);
            let middle = |(a, b): (f64, f64)| ((a + b) / 2.0) as i64;
            let hover = response.hover_pos().filter(|_| hit.pointed.is_none());
            if let Some((a, b)) = hover.and_then(|p| column(p.x)) {
                on_column = true;
                for row in &places.shown {
                    let band = Rect::from_x_y_ranges(s.across(a, b), row.y_range());
                    shapes.push(Shape::rect_filled(band, 0.0, p.wash));
                }
                ui.ctx().set_cursor_icon(CursorIcon::ZoomIn);
            }
            answer.zoomed = click
                .filter(|_| hit.clicked.is_none() && response.clicked())
                .and_then(|c| column(c.x))
                .map(middle);
            if answer.under.is_none() {
                let counted = self.under.and_then(column);
                answer.under = counted.map(|c| Under::Counted(middle(c)));
            }
        }
        let first = lanes.iter().find(|r| r.is_positive()).copied();
        if self.provisional {
            let decoded = shapes.split_off(drawn);
            provisional(decoded, p.pale, shapes);
            if let Some(lane) = first.filter(|_| crowded) {
                let y = lane.bottom() - PAD / 2.0;
                let line = [pos2(plot.left(), y), pos2(plot.right(), y)];
                let stroke = Stroke::new(1.0, p.ink_2.gamma_multiply(p.pale));
                shapes.extend(Shape::dashed_line(&line, stroke, DASH, GAP));
            }
        }
        // After the decoded shapes, so a provisional window's paling leaves it in ink. A
        // selection drawn as a box is outlined there instead.
        if let Some(lane) = first.filter(|_| crowded)
            && !(summary.items.iter()).any(|i| Some(i.id) == self.selected)
        {
            self.selection_tick(s, lane, shapes);
        }
        (hit, on_column)
    }

    /// Lost input over each of `rows`, as the waveform shades its lost time, only the spans the
    /// window meets; what comes after its decoder stopped, at `stop_x`; and the span lit.
    fn bands(&self, s: &Scale, rows: &[Rect], stop_x: Option<f32>, shapes: &mut Vec<Shape>) {
        let (p, w) = (self.palette, &self.shown.window);
        let axis = |t: Tick| self.map.axis_saturating(t);
        let lost = p.attention_fill.gamma_multiply(p.shade);
        let first = self.lost.partition_point(|l| axis(l.end) <= w.start);
        for l in &self.lost[first..] {
            let (a, b) = (axis(l.start), axis(l.end));
            if a >= w.end {
                break;
            }
            for row in rows {
                let band = Rect::from_x_y_ranges(s.across(a as f64, b as f64), row.y_range());
                shapes.push(Shape::rect_filled(band, 0.0, lost));
            }
        }
        for row in rows {
            if let Some(x) = stop_x.filter(|&x| x < row.right()) {
                shapes.push(Shape::rect_filled(row.with_min_x(x), 0.0, lost));
            }
            if let Some(l) = self.lit {
                let (a, b) = (axis(l.start), axis(l.end));
                if a < w.end && b >= w.start {
                    let band = Rect::from_x_y_ranges(s.across(a as f64, b as f64), row.y_range());
                    lit(band, p, shapes);
                }
            }
        }
    }
}

/// Adds `mesh` to `shapes`, if it holds anything.
fn add_mesh(mesh: egui::Mesh, shapes: &mut Vec<Shape>) {
    if !mesh.is_empty() {
        shapes.push(Shape::mesh(mesh));
    }
}

/// A lit span, `band` across the plot: the pointer's wash, edged with hairlines so it reads apart
/// from a selection's.
fn lit(band: Rect, p: &Palette, shapes: &mut Vec<Shape>) {
    shapes.push(Shape::rect_filled(band, 0.0, p.wash));
    let edge = Stroke::new(1.0, p.ink_2);
    for x in [band.left(), band.right()] {
        shapes.push(Shape::line_segment(
            [pos2(x, band.top()), pos2(x, band.bottom())],
            edge,
        ));
    }
}

/// The columns a density bins in, those meeting `shown`'s window: the lanes' where the graph drew
/// them at this scale, so a bin lies under the column it counts; else a point wide from the
/// window's start. An answer for another scale is drawn stretched until the next comes, and its
/// columns would bin too coarsely or too finely.
fn bin_columns(shown: &Shown, s: &Scale, pixels_per_point: f32) -> Grid {
    let w = &shown.window;
    let pixel = s.per / f64::from(pixels_per_point);
    let (x0, per) = match shown.grid {
        Some(g) if (0.5..=2.0).contains(&(g.per / pixel)) => (g.x0, g.per),
        _ => (s.from, s.per),
    };
    let first = ((w.start as f64 - x0) / per).floor();
    let last = ((w.end as f64 - x0) / per).ceil();
    Grid {
        x0: x0 + first * per,
        per,
        count: (last - first).max(0.0) as usize,
    }
}

impl Track<'_> {
    /// The analysis's name at the left of the gutter of the track at `rect`, and each named row's
    /// beside `plot`, as a lane's. A row of more than one lane is bracketed down its lanes, so a
    /// lane under its name, or under the track's where the row has none, reads as the row's.
    fn names(&self, ui: &Ui, rect: Rect, plot: Rect) {
        let (p, painter) = (self.palette, ui.painter_at(rect));
        painter.text(
            name_rect(ui, p, rect, self.name).left_center(),
            Align2::LEFT_CENTER,
            self.name,
            p.labels.clone(),
            p.ink,
        );
        let bits = (self.lanes..).zip(bits_rows(self.schema, self.parts));
        for (lane, name) in (named_rows(self.schema, &self.rows).into_iter()).chain(bits) {
            painter.text(
                row_name_at(plot.left(), row(plot, lane).center().y),
                Align2::RIGHT_CENTER,
                name,
                p.labels.clone(),
                p.ink_2,
            );
        }
        let stroke = Stroke::new(1.0, p.ink_2);
        for lanes in present::spans(&self.rows) {
            let x = plot.left() - BRACKET + 0.5;
            let top = row(plot, lanes.start).top() + PAD + 0.5;
            let bottom = row(plot, lanes.end - 1).bottom() - PAD - 0.5;
            let foot = x + BRACKET - 2.0;
            painter.line_segment([pos2(x, top), pos2(x, bottom)], stroke);
            painter.line_segment([pos2(x, top), pos2(foot, top)], stroke);
            painter.line_segment([pos2(x, bottom), pos2(foot, bottom)], stroke);
        }
    }

    /// Where each row's items start in each of `grid`'s columns, in the row's lanes, as a crowded
    /// lane draws its edges: a column where any does filled to the row's height, at the band's
    /// opacity for the rate they start at (`shade::band`), so a steady run reads as one band and
    /// changes only at its edges; a mark along the row's top where any is a condition. In each bits
    /// row, `parts`, where the items start whose parts it draws: a part lies inside its item, so
    /// parts are where items are. The rows numbered in `apart` it leaves out.
    fn density_bins(
        &self,
        s: &Scale,
        grid: Grid,
        lanes: &[Rect],
        parts: &[Rect],
        apart: &[usize],
        shapes: &mut Vec<Shape>,
    ) {
        let p = self.palette;
        let d = self.density;
        // Each row's place in the density, the lanes it takes, its levels at this scale, and which
        // bits row draws its items' parts.
        type Counted = (usize, Rect, present::RowScale, Option<usize>);
        let rows: Vec<Counted> = (d.rows().iter().enumerate())
            .filter(|(_, n)| !apart.contains(n))
            .filter_map(|(r, &n)| {
                let (_, taken) =
                    (self.schema.kinds.iter().zip(&self.rows)).find(|(k, _)| k.row == n)?;
                let (first, last) = (
                    lanes.get(taken.start)?,
                    lanes.get(taken.end.checked_sub(1)?)?,
                );
                let bits = (self.schema.bits_row(n)).filter(|&b| is_shown(parts.get(b)));
                Some((r, first.union(*last), d.row_scale(r, grid.per), bits))
            })
            .collect();
        let lost = |a: i64, b: i64| {
            (self.lost.iter()).any(|l| {
                let (la, lb) = (
                    self.map.axis_saturating(l.start),
                    self.map.axis_saturating(l.end),
                );
                la < b && a < lb
            })
        };
        // The band's ink for `c` starts a column, the last worked kept for each strip, the bits
        // rows' last: a steady run's columns count alike.
        let opacity = |c: u64| {
            (self.timebase).map_or(1.0, |tb| {
                shade::band(shade::rate(c as f64, grid.per, tb)) as f32
            })
        };
        let mut last: Vec<(u64, f32)> = vec![(0, 0.0); rows.len() + parts.len()];
        let mut ink = |strip: usize, c: u64| {
            let l = &mut last[strip];
            if l.0 != c {
                *l = (c, opacity(c));
            }
            l.1
        };
        // Every strip's bands and marks in one mesh, as a lane's fills are.
        let mut mesh = egui::Mesh::default();
        let mut all = vec![0; parts.len()];
        for k in 0..grid.count {
            let (x0, x1) = (
                grid.x0 + k as f64 * grid.per,
                grid.x0 + (k + 1) as f64 * grid.per,
            );
            let a = x0.floor() as i64;
            let b = (x1.floor() as i64).max(a + 1);
            let x = s.x(x0).max(s.left);
            let x1 = s.x(x1).min(s.right).max(x);
            let mut lost_here = None;
            let mut band = |opacity: f32, rect: Rect, mesh: &mut egui::Mesh| {
                let ink = match *lost_here.get_or_insert_with(|| lost(a, b)) {
                    true => p.ink.gamma_multiply(opacity * p.pale),
                    false => p.ink.gamma_multiply(opacity),
                };
                mesh.add_colored_rect(
                    Rect::from_min_max(pos2(x, rect.top() + PAD), pos2(x1, rect.bottom() - PAD)),
                    ink,
                );
            };
            all.fill(0);
            for (strip, &(r, rect, scale, bits)) in rows.iter().enumerate() {
                let (c, m) = d.row_count(r, scale, a, b);
                if let Some(b) = bits {
                    all[b] += c;
                }
                if c > 0 {
                    band(ink(strip, c), rect, &mut mesh);
                }
                if m > 0 {
                    mesh.add_colored_rect(
                        Rect::from_min_max(pos2(x, rect.top()), pos2(x1, rect.top() + PAD)),
                        p.attention_ink,
                    );
                }
            }
            for (b, (&prow, &c)) in parts.iter().zip(&all).enumerate() {
                if c > 0 {
                    band(ink(rows.len() + b, c), prow, &mut mesh);
                }
            }
        }
        add_mesh(mesh, shapes);
        self.error_marks(s, lanes, shapes);
    }

    /// The column of `grid` the track counts items in nearest `x`, within a few points, as
    /// `density_bins` draws them, its rows numbered in `apart` left out: the column's axis ticks.
    fn counted_column(
        &self,
        s: &Scale,
        grid: &Grid,
        apart: &[usize],
        x: f32,
    ) -> Option<(f64, f64)> {
        let d = self.density;
        let points = (grid.per / s.per) as f32;
        if grid.count == 0 || points.is_nan() || points <= 0.0 {
            return None;
        }
        let rows: Vec<(usize, present::RowScale)> = (d.rows().iter().enumerate())
            .filter(|(_, n)| !apart.contains(n))
            .map(|(r, _)| (r, d.row_scale(r, grid.per)))
            .collect();
        let span = |k: i64| {
            let x0 = grid.x0 + k as f64 * grid.per;
            (x0, x0 + grid.per)
        };
        let counts = |k: i64| {
            let (x0, x1) = span(k);
            let a = x0.floor() as i64;
            let b = (x1.floor() as i64).max(a + 1);
            (rows.iter()).any(|&(r, scale)| d.row_count(r, scale, a, b) != (0, 0))
        };
        let tick = s.from + f64::from(x - s.left) * s.per;
        let at = ((tick - grid.x0) / grid.per).floor() as i64;
        let reach = (COLUMN_PT / points).ceil() as i64;
        let last = grid.count as i64 - 1;
        (at.saturating_sub(reach).max(0)..=at.saturating_add(reach).min(last))
            .filter(|&k| counts(k))
            .min_by_key(|&k| k.abs_diff(at))
            .map(span)
    }

    /// Each error's place at the foot of the row that stands for the decoder, two in one place as one.
    fn error_marks(&self, s: &Scale, lanes: &[Rect], shapes: &mut Vec<Shape>) {
        let (Some(foot), w) = (self.lead_foot(lanes), &self.shown.window) else {
            return;
        };
        let mut mesh = egui::Mesh::default();
        let mut reached = f32::NEG_INFINITY;
        let first = self.errors.partition_point(|&t| t < w.start);
        for &t in self.errors[first..].iter().take_while(|&&t| t < w.end) {
            let x = s.x(t as f64);
            if x < reached {
                continue;
            }
            let from = x.min(s.right - ERROR.x).max(s.left);
            reached = from + ERROR.x;
            let at = pos2(from, foot.bottom() - PAD - ERROR.y);
            mesh.add_colored_rect(Rect::from_min_size(at, ERROR), self.palette.fault_fill);
        }
        add_mesh(mesh, shapes);
    }

    /// `meeting`, each with the id it is laid by: its own, and for an error that happened to nothing
    /// on the row that stands for the decoder, one of that row's kind too, where that row has nothing
    /// at its time. The errors it has something at the time of come after: no item gives way to them.
    fn laid_by<'s>(&self, meeting: Vec<&'s Item>) -> (Vec<(Id, &'s Item)>, Vec<&'s Item>) {
        let apart = self.wrong.map_or(&[][..], |w| &w.apart);
        let on_row =
            |k: &KindId| (self.schema.kind(*k)).is_some_and(|kind| kind.row == self.schema.lead);
        let lead = (0..self.schema.kinds.len() as u16).map(KindId).find(on_row);
        let Some(lead) = lead.filter(|_| !apart.is_empty()) else {
            return (meeting.into_iter().map(|i| (i.id, i)).collect(), vec![]);
        };
        // The row's items' starts, in order, and the furthest any up to each reaches.
        let mut reached: Vec<(Tick, Tick)> = vec![];
        for i in meeting.iter().filter(|i| on_row(&i.id.kind)) {
            let end = i.end.unwrap_or(Tick::MAX);
            let so_far = reached.last().map_or(end, |&(_, e)| e.max(end));
            reached.push((i.start, so_far));
        }
        let taken = |i: &Item| {
            let before = reached.partition_point(|&(from, _)| from < i.end.unwrap_or(Tick::MAX));
            before > 0 && reached[before - 1].1 > i.start
        };
        // No item of that kind is there under the same id: its own is counted from the other end.
        let on_lead = |id: Id| Id {
            kind: lead,
            disc: !id.disc,
            ..id
        };
        let errors = meeting
            .iter()
            .filter(|i| apart.binary_search(&i.id).is_ok());
        let (over, free): (Vec<&Item>, Vec<&Item>) = errors.partition(|i| taken(i));
        let mut free = free.into_iter().peekable();
        let mut laid = Vec::with_capacity(meeting.len() + free.len());
        for &i in &meeting {
            laid.push((i.id, i));
            laid.extend(free.next_if(|e| e.id == i.id).map(|e| (on_lead(e.id), e)));
        }
        (laid, over)
    }

    /// The errors of `over` (`laid_by`) along the foot of the row that stands for the decoder, over
    /// what it has there, and what the pointer and `click` hit of them.
    fn laid_over<'s>(
        &self,
        s: &Scale,
        lanes: &[Rect],
        (over, store): (Vec<&'s Item>, &'s std::collections::BTreeMap<Id, Item>),
        (pointer, click): (Option<egui::Pos2>, Option<egui::Pos2>),
        hit: &mut Hit<'s>,
        shapes: &mut Vec<Shape>,
    ) {
        let Some(row) = self.lead_foot(lanes).filter(|_| !over.is_empty()) else {
            return;
        };
        for error in over {
            let (start, end) = self.ticks(error);
            let x = s.across(start, end);
            let x = Rangef::new(x.min, x.max.max(x.min + ERROR.x));
            let foot = row.bottom() - PAD;
            let r = Rect::from_x_y_ranges(x, foot - ERROR.y..=foot);
            shapes.push(Shape::rect_filled(r, 0.0, self.palette.fault_fill));
            if pointer.is_some_and(|q| r.contains(q)) {
                hit.pointed = Some((error, store));
            }
            if click.is_some_and(|q| r.contains(q)) {
                hit.clicked = Some(error.id);
            }
        }
    }

    /// The last lane of the row that stands for the decoder, where it shows.
    fn lead_foot(&self, lanes: &[Rect]) -> Option<Rect> {
        let mut rows = self.schema.kinds.iter().zip(&self.rows);
        let (_, taken) = rows.find(|(k, _)| k.row == self.schema.lead)?;
        let foot = lanes.get(taken.clone())?.last().copied();
        foot.filter(|r| r.is_positive())
    }

    /// Whether `item` is an error, or an error happened to it.
    fn is_wrong(&self, item: &Item) -> bool {
        let is_error = || match self.errs {
            Some(errs) => errs(item),
            None => self.schema.kind(item.id.kind).is_some_and(|k| k.error),
        };
        (self.wrong).is_some_and(|w| w.items.contains_key(&item.id) || is_error())
    }

    /// The error that happened to `item`.
    fn error_of(&self, item: &Item) -> Option<&Item> {
        self.items.get(self.wrong?.items.get(&item.id)?)
    }

    /// `item`'s words and those of the `error` that happened to it.
    fn with_error(
        &self,
        store: &std::collections::BTreeMap<Id, Item>,
        item: &Item,
        error: &Item,
    ) -> String {
        let of = |item| present::heading(self.schema, self.labels, store, item);
        format!("{}: {}", of(item), of(error))
    }

    /// The selected item's start, where the window holds it, as an ink tick across the density's
    /// row, so the selection stays in sight at every zoom. Where the track holds no item of its
    /// id, at its anchor, which lies at or after its start.
    fn selection_tick(&self, s: &Scale, row: Rect, shapes: &mut Vec<Shape>) {
        let Some(id) = self.selected else {
            return;
        };
        let at = self.items.get(&id).map_or(id.anchor, |i| i.start);
        let t = self.map.axis_saturating(at);
        if !self.shown.window.contains(&t) {
            return;
        }
        let x = s.x(t as f64);
        shapes.push(Shape::line_segment(
            [pos2(x, row.top()), pos2(x, row.bottom())],
            Stroke::new(2.0, self.palette.ink),
        ));
    }

    /// The items of `meeting`, which meet the window, from `store`: boxes with the fullest label
    /// that fits, or beside a box too narrow for one where the next begins past the words, its
    /// linked fields read from `store`, conditions outlined in the attention ink, and in their bits
    /// rows their spanned fields and elements, each on the lane `kept` lays it on.
    /// What `click`, a point clicked this frame, the pointer and `self.under` hit of them.
    #[expect(clippy::too_many_arguments, reason = "each is the frame's own")]
    fn items<'s>(
        &self,
        ui: &Ui,
        s: &Scale,
        (lanes, parts): (&[Rect], &[Rect]),
        click: Option<egui::Pos2>,
        (meeting, store): (Vec<&'s Item>, &'s std::collections::BTreeMap<Id, Item>),
        kept: &mut Kept,
        shapes: &mut Vec<Shape>,
    ) -> Hit<'s> {
        let mut hit = Hit::default();
        let p = self.palette;
        let pointer = ui.input(|i| i.pointer.hover_pos());
        // On what shows of the track, and not on a menu over it.
        let pointer = pointer.filter(|_| ui.rect_contains_pointer(ui.clip_rect()));
        let least = Least::new(ui);
        // The last box of each lane, where it's too narrow for its words: the next on the lane, as
        // items come in time order, says how far they can run beside it.
        let mut bare: Vec<Option<(Rect, &Item)>> = vec![None; lanes.len()];
        // What each lane of a row that says its text has, drawn once all of it is known.
        let mut texts: std::collections::BTreeMap<usize, Vec<Placed<'_>>> = Default::default();
        let mut laid = present::Lanes::new(lanes.len(), &self.rows);
        let (meeting, mut over) = self.laid_by(meeting);
        let text_rows = self.text_rows(ui, s, &meeting);
        let under = self.lead_foot(lanes).filter(|_| !over.is_empty());
        let at = self.kept_lanes(&meeting, &mut laid, kept);
        for (n, &(by, item)) in meeting.iter().enumerate() {
            let (start, end) = self.ticks(item);
            let lane = match at {
                Some(at) => at[n],
                None => laid.place(by.kind, start, end),
            };
            let x = s.across(start, end);
            let row = lanes[lane.unwrap_or(laid.row(by.kind).start)];
            if !is_shown(Some(&row)) {
                continue;
            }
            let Some(lane) = lane else {
                if by != item.id {
                    over.push(item);
                    continue;
                }
                // Every lane of its row holds an item it overlaps: an overflow mark over the
                // first lane instead of a box.
                shapes.push(Shape::line_segment(
                    [pos2(x.min, row.top()), pos2(x.min, row.top() + PAD)],
                    Stroke::new(1.0, p.attention_ink),
                ));
                continue;
            };
            if let Some(before) = bare[lane].take() {
                self.beside(ui, &least, store, before, x.min, shapes);
            }
            let r = Rect::from_x_y_ranges(x, row.top() + PAD..=row.bottom() - PAD);
            self.hits((r, lane), (item, store), (pointer, click), &mut hit, shapes);
            let meets = |e: &&Item| self.ticks(e).0 < end && start < self.ticks(e).1;
            let at = Placed {
                r,
                item,
                ends: s.x(end) <= s.right,
                footed: under == Some(row) && over.iter().any(meets),
            };
            let of = self.schema.kind(by.kind).map(|k| k.row);
            if of.is_some_and(|row| text_rows.contains(&row)) {
                // Its text begins with the first of them in sight: not one that ends as the window starts.
                if end > s.from {
                    texts.entry(lane).or_default().push(at);
                }
            } else if !self.boxed(ui, &least, &at, store, shapes) {
                bare[lane] = Some((r, item));
            }
            let bits = of.and_then(|row| self.schema.bits_row(row));
            if let Some(&prow) = (bits.and_then(|b| parts.get(b))).filter(|r| is_shown(Some(r))) {
                self.parts_of(ui, s, item, prow, &least, shapes);
            }
        }
        for last in bare.into_iter().flatten() {
            self.beside(ui, &least, store, last, s.right, shapes);
        }
        for placed in texts.values() {
            self.text_row(ui, s, &least, (placed, store), shapes);
        }
        self.laid_over(s, lanes, (over, store), (pointer, click), &mut hit, shapes);
        hit
    }

    /// What the pointer, `click` and `self.under` hit of `item`, whose box is `r` on `lane`.
    fn hits<'s>(
        &self,
        (r, lane): (Rect, usize),
        (item, store): (&'s Item, &'s std::collections::BTreeMap<Id, Item>),
        (pointer, click): (Option<egui::Pos2>, Option<egui::Pos2>),
        hit: &mut Hit<'s>,
        shapes: &mut Vec<Shape>,
    ) {
        if pointer.is_some_and(|q| r.contains(q)) {
            shapes.push(Shape::rect_filled(r, 2.0, self.palette.wash));
            hit.pointed = Some((item, store));
        }
        if click.is_some_and(|q| r.contains(q)) {
            hit.clicked = Some(item.id);
        }
        let above = hit.under.is_none_or(|(above, _)| lane < above);
        if above && self.under.is_some_and(|at| r.x_range().contains(at)) {
            hit.under = Some((lane, item.id));
        }
    }

    /// What the box of `at` has at its end where that is open: the item was cut short there, or its end
    /// isn't known.
    fn end_mark(&self, at: &Placed<'_>) -> Option<&'static str> {
        if at.item.cut.is_some() && at.ends {
            return Some("/");
        }
        present::unknown_end(at.item, self.provisional).then_some("?")
    }

    /// `mark` at the open end of the box `r`, where it fits: how much of the box's room it takes.
    fn marked(&self, ui: &Ui, r: Rect, mark: &str, shapes: &mut Vec<Shape>) -> f32 {
        let p = self.palette;
        let mark = (ui.painter()).layout_no_wrap(mark.into(), p.labels.clone(), p.ink);
        if mark.size().x > r.width() - 2.0 * PAD {
            return 0.0;
        }
        let right = r.right_center() - vec2(PAD, 0.);
        let at = Align2::RIGHT_CENTER.anchor_size(right, mark.size());
        let taken = mark.size().x + PAD;
        shapes.push(Shape::galley(at.min, mark, p.ink));
        taken
    }

    /// The axis ticks `item` lies on.
    fn ticks(&self, item: &Item) -> (f64, f64) {
        let axis = |t: Tick| self.map.axis_saturating(t) as f64;
        (axis(item.start), axis(item.end.unwrap_or(self.settled)))
    }

    /// The lane of each of `meeting` where a row has more than one: laid through the lanes `kept`,
    /// ahead of drawing them. None otherwise, as each is laid as it comes and nothing is kept.
    fn kept_lanes<'k>(
        &self,
        meeting: &[(Id, &Item)],
        laid: &mut present::Lanes<'_>,
        kept: &'k mut Kept,
    ) -> Option<&'k [Option<usize>]> {
        if self.rows.iter().all(|r| r.len() < 2) {
            return None;
        }
        let ticked: Vec<_> = (meeting.iter())
            .map(|&(by, i)| {
                let (start, end) = self.ticks(i);
                (by, start, end)
            })
            .collect();
        Some(kept.lay(laid, &ticked, self.provisional))
    }

    /// What outlines `item`'s box.
    fn stroke(&self, item: &Item) -> Stroke {
        let p = self.palette;
        match (self.selected == Some(item.id), condition(item)) {
            (true, _) => Stroke::new(2.0, p.ink),
            (false, true) => Stroke::new(1.0, p.attention_ink),
            (false, false) => Stroke::new(1.0, p.ink_2),
        }
    }

    /// The foot of the box `r`, outlined with `stroke`, of an item that is wrong.
    fn foot(&self, r: Rect, stroke: Stroke) -> Shape {
        let foot = r.shrink(stroke.width.min(r.width() / 4.0));
        let foot = foot.with_min_y(foot.bottom() - FOOT);
        Shape::rect_filled(foot, 0.0, self.palette.fault_fill)
    }

    /// The item `at` in its box, with its words in it, read from `store`: whether it has room for any.
    fn boxed(
        &self,
        ui: &Ui,
        least: &Least<'_>,
        at: &Placed<'_>,
        store: &std::collections::BTreeMap<Id, Item>,
        shapes: &mut Vec<Shape>,
    ) -> bool {
        let (p, r, item) = (self.palette, at.r, at.item);
        let (stroke, mark) = (self.stroke(item), self.end_mark(at));
        shapes.push(outline(r, stroke, mark.is_some()));
        let taken = mark.map_or(0.0, |mark| self.marked(ui, r, mark, shapes));
        let room = r.width() - 2.0 * PAD - taken;
        let (wrong, mut middle) = (self.is_wrong(item), r.center().y);
        let ink = if wrong { p.fault_ink } else { p.ink };
        if wrong || at.footed {
            middle -= FOOT / 2.0;
        }
        if wrong {
            shapes.push(self.foot(r, stroke));
        }
        // Its lane lies closer to the next than words are tall.
        if r.height() < p.labels.size {
            return true;
        }
        let Some(words) = self.words(ui, least, store, item, room, ink) else {
            return false;
        };
        let at = pos2(r.left() + PAD, middle - words.size().y / 2.0);
        shapes.push(Shape::galley(at, words, ink));
        true
    }

    /// An item's words to the right of its box `r`, too narrow for them, where they end before
    /// `next`.
    fn beside(
        &self,
        ui: &Ui,
        least: &Least<'_>,
        store: &std::collections::BTreeMap<Id, Item>,
        (r, item): (Rect, &Item),
        next: f32,
        shapes: &mut Vec<Shape>,
    ) {
        let (p, from) = (self.palette, r.right() + PAD);
        let room = next - PAD - from;
        if room <= 0.0 {
            return;
        }
        let ink = match (self.is_wrong(item), condition(item)) {
            (true, _) => p.fault_ink,
            (false, true) => p.attention_ink,
            (false, false) => p.ink_2,
        };
        if let Some(galley) = self.words(ui, least, store, item, room, ink) {
            let at = pos2(from, r.center().y - galley.size().y / 2.0);
            shapes.push(Shape::galley(at, galley, ink));
        }
    }

    /// The fullest of `item`'s labels that `room` points hold, in `ink`. Where they hold no digit
    /// none is formatted or laid out.
    fn words(
        &self,
        ui: &Ui,
        least: &Least<'_>,
        store: &std::collections::BTreeMap<Id, Item>,
        item: &Item,
        room: f32,
        ink: egui::Color32,
    ) -> Option<std::sync::Arc<egui::Galley>> {
        let labels = &self.palette.labels;
        if !least.holds(room, labels) {
            return None;
        }
        let lay = |s: String| ui.painter().layout_no_wrap(s, labels.clone(), ink);
        if let Some(said) = self.said.and_then(|said| said.get(&item.id)) {
            return present::first_fitting([said.clone()], room, lay, |g| g.size().x);
        }
        let texts = present::candidates(self.schema, self.labels, store, item);
        let Some(error) = self.error_of(item) else {
            return present::first_fitting(texts, room, lay, |g| g.size().x);
        };
        let whole = self.with_error(store, item, error);
        let errors = present::candidates(self.schema, self.labels, store, error);
        let texts = [whole].into_iter().chain(errors).chain(texts);
        present::first_fitting(texts, room, lay, |g| g.size().x)
    }

    /// An item's spanned fields, each its stretch with its value where it fits; where its
    /// sequence's cells are wide enough, their elements instead. A stretch with less room than
    /// a digit holds no text.
    fn parts_of(
        &self,
        ui: &Ui,
        s: &Scale,
        item: &Item,
        row: Rect,
        least: &Least<'_>,
        shapes: &mut Vec<Shape>,
    ) {
        let p = self.palette;
        let axis = |t: Tick| self.map.axis_saturating(t) as f64;
        let kind = self.schema.kind(item.id.kind);
        let rule = Stroke::new(1.0, p.ink_2);
        for f in &item.fields {
            let Some(span) = f.span else { continue };
            let (x0, x1) = (s.x(axis(span.start)), s.x(axis(span.end)));
            if x1 < s.left || x0 > s.right {
                continue;
            }
            let r = Rect::from_min_max(
                pos2(x0.max(s.left), row.top() + PAD),
                pos2(x1.min(s.right), row.bottom() - PAD),
            );
            let role = f
                .driver
                .and_then(|d| self.schema.roles.get(usize::from(d.0)))
                .and_then(|name| p.roles.get(name.as_ref()))
                .and_then(|look| look.colour);
            if let Some(c) = role {
                shapes.push(Shape::rect_filled(r, 0.0, c.gamma_multiply(p.part)));
            }
            shapes.push(Shape::rect_stroke(r, 1.0, rule, egui::StrokeKind::Inside));
            // The sequence named as the field holds its bits.
            let name = kind.and_then(|k| k.fields.get(usize::from(f.field.0)).map(|d| &d.name));
            let seq = kind.and_then(|k| {
                (k.sequences.iter().enumerate())
                    .find(|(_, q)| Some(&q.name) == name)
                    .map(|(i, q)| (SeqId(i as u16), &q.element))
            });
            let elements: &[Element] = seq.map_or(&[], |(q, _)| item.seq(q));
            let of = seq.map_or(&ElementType::Bit, |(_, of)| of);
            let bit = least.bit(&p.figures) * f32::from(of.digits(elements));
            if present::every_cell(elements, &self.map, |w| (w / s.per) as f32 >= bit) {
                for e in elements {
                    let (a, b) = (s.x(axis(e.cell.start)), s.x(axis(e.cell.end)));
                    if b < s.left || a > s.right {
                        continue;
                    }
                    shapes.push(Shape::line_segment(
                        [
                            pos2(a, row.bottom() - PAD - 4.0),
                            pos2(a, row.bottom() - PAD),
                        ],
                        rule,
                    ));
                    let galley =
                        ui.painter()
                            .layout_no_wrap(of.figure(e.value), p.figures.clone(), p.ink);
                    let at = pos2(
                        (a + b) / 2.0 - galley.size().x / 2.0,
                        row.center().y - galley.size().y / 2.0,
                    );
                    shapes.push(Shape::galley(at, galley, p.ink));
                }
                continue;
            }
            if !least.holds(r.width() - 2.0 * PAD, &p.figures) {
                continue;
            }
            for text in present::part_texts(self.schema, item, f) {
                if text.is_empty() {
                    continue;
                }
                let galley = ui
                    .painter()
                    .layout_no_wrap(text, p.figures.clone(), p.ink_2);
                if galley.size().x <= r.width() - 2.0 * PAD {
                    let at = pos2(r.left() + PAD, r.center().y - galley.size().y / 2.0);
                    shapes.push(Shape::galley(at, galley, p.ink_2));
                    break;
                }
            }
        }
    }
}

impl Track<'_> {
    /// What resting the pointer on `item` shows: the first of its labels that applies
    /// (`present::label`), its linked fields read from `store`, then its start and duration.
    fn hover(&self, item: &Item, store: &std::collections::BTreeMap<Id, Item>) -> String {
        let label = match self.error_of(item) {
            Some(error) => self.with_error(store, item, error),
            None => present::label(self.schema, self.labels, store, item),
        };
        present::hover(label, &self.map, self.timebase, item, self.provisional)
    }
}

/// Whether a room is tried for text: one narrower than a digit isn't, or a crowd of thin boxes, each
/// with room for an "i", would have every label written and laid out. A digit is measured for each
/// font at most once a frame, and only for a room narrower than the font's size, which holds one in
/// any font. And the least width a sequence's cell takes for its value to show, measured once a frame.
struct Least<'u> {
    ui: &'u Ui,
    fonts: std::cell::RefCell<Vec<(egui::FontId, f32)>>,
    bit: std::cell::OnceCell<f32>,
}

impl<'u> Least<'u> {
    fn new(ui: &'u Ui) -> Self {
        Self {
            ui,
            fonts: Default::default(),
            bit: Default::default(),
        }
    }

    /// The least width, in points, a sequence's cell takes for its value in `font` to show: the
    /// wider of "0" and "1" by the ink they leave, not by their advance, and a pixel.
    fn bit(&self, font: &egui::FontId) -> f32 {
        *self.bit.get_or_init(|| {
            let ink = |d: &str| {
                let painter = self.ui.painter();
                let galley =
                    painter.layout_no_wrap(d.to_owned(), font.clone(), egui::Color32::BLACK);
                galley.mesh_bounds.width()
            };
            ink("0").max(ink("1")) + 1.0 / self.ui.ctx().pixels_per_point()
        })
    }

    fn holds(&self, room: f32, font: &egui::FontId) -> bool {
        if room >= font.size {
            return true;
        }
        let mut fonts = self.fonts.borrow_mut();
        let least = match fonts.iter().find(|(f, _)| f == font) {
            Some(&(_, w)) => w,
            None => {
                let w = self.ui.fonts_mut(|f| f.glyph_width(font, '0'));
                fonts.push((font.clone(), w));
                w
            }
        };
        room >= least
    }
}

/// The box `r`, `open` at its right where its end isn't known.
fn outline(r: Rect, stroke: Stroke, open: bool) -> Shape {
    if !open {
        return Shape::rect_stroke(r, CORNER, stroke, egui::StrokeKind::Inside);
    }
    let edge = r.shrink((stroke.width / 2.0).min(r.width() / 2.0));
    let mid = edge.right_center();
    Shape::line(
        vec![
            mid - vec2(0., PAD),
            edge.right_top(),
            edge.left_top(),
            edge.left_bottom(),
            edge.right_bottom(),
            mid + vec2(0., PAD),
        ],
        stroke,
    )
}

/// `decoded`, a track's items or density, into `out` as a provisional window's: each outline
/// dashed, and every colour at opacity `pale`.
fn provisional(decoded: Vec<Shape>, pale: f32, out: &mut Vec<Shape>) {
    for shape in decoded {
        match shape {
            Shape::Rect(r) => {
                let fill = r.fill.gamma_multiply(pale);
                if fill.a() > 0 {
                    out.push(Shape::rect_filled(r.rect, r.corner_radius, fill));
                }
                if r.stroke.width > 0.0 {
                    let q = r.rect;
                    let path = [
                        q.left_top(),
                        q.right_top(),
                        q.right_bottom(),
                        q.left_bottom(),
                        q.left_top(),
                    ];
                    let stroke = Stroke::new(r.stroke.width, r.stroke.color.gamma_multiply(pale));
                    out.extend(Shape::dashed_line(&path, stroke, DASH, GAP));
                }
            }
            Shape::LineSegment { points, stroke } => {
                let stroke = Stroke::new(stroke.width, stroke.color.gamma_multiply(pale));
                out.push(Shape::line_segment(points, stroke));
            }
            Shape::Text(mut t) => {
                t.opacity_factor *= pale;
                out.push(Shape::Text(t));
            }
            Shape::Mesh(m) => {
                let mut m = std::sync::Arc::unwrap_or_clone(m);
                for v in &mut m.vertices {
                    v.color = v.color.gamma_multiply(pale);
                }
                out.push(Shape::mesh(m));
            }
            other => out.push(other),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use escapement_tickwave_decode::{KindId, Status};

    /// A density bins in the lanes' columns where the graph drew them at this scale, across the
    /// whole window though the answer held covers less; at another scale, or with none, in the
    /// plot's points from the window's start.
    #[test]
    fn a_density_bins_in_the_lanes_columns_drawn_at_its_scale_else_in_points() {
        let s = Scale {
            from: 1000.0,
            per: 10.0,
            left: 0.0,
            right: 100.0,
        };
        let mut shown = Shown::new(1000..2000, 0.0..100.0);
        let grid = |x0: f64, per: f64, count: usize| Grid { x0, per, count };
        let points = grid(1000.0, 10.0, 100);
        assert_eq!(bin_columns(&shown, &s, 1.0), points);
        // The lanes' columns, 5 ticks off the window's start and drawn over part of it.
        let lanes = |per: f64| Some(grid(1005.0, per, 20));
        shown.grid = lanes(10.0);
        assert_eq!(bin_columns(&shown, &s, 1.0), grid(995.0, 10.0, 101));
        // At two pixels a point, columns half a point wide.
        shown.grid = lanes(5.0);
        assert_eq!(bin_columns(&shown, &s, 2.0), grid(1000.0, 5.0, 200));
        // Half and twice a pixel, a scale's rounding, still the lanes'.
        assert_eq!(bin_columns(&shown, &s, 1.0), grid(1000.0, 5.0, 200));
        shown.grid = lanes(20.0);
        assert_eq!(bin_columns(&shown, &s, 1.0), grid(985.0, 20.0, 51));
        // An answer for a scale further off: points.
        for per in [4.9, 20.5, 80.0] {
            shown.grid = lanes(per);
            assert_eq!(bin_columns(&shown, &s, 1.0), points, "{per}");
        }
    }

    fn all() -> Span {
        Span {
            start: Tick::MIN,
            end: Tick::MAX,
        }
    }

    /// Each filled rectangle in `shape` and its colour: a filled rect shape's, or each of a mesh's
    /// quads, as `Mesh::add_colored_rect` adds them.
    pub(crate) fn fills(shape: &Shape) -> Vec<(Rect, egui::Color32)> {
        let mut out = vec![];
        let mut walk = |s: &Shape| match s {
            Shape::Rect(r) if r.stroke.width == 0.0 => out.push((r.rect, r.fill)),
            Shape::Mesh(m) => {
                for q in m.vertices.as_chunks::<4>().0 {
                    let rect = Rect::from_points(&q.iter().map(|v| v.pos).collect::<Vec<_>>());
                    out.push((rect, q[0].color));
                }
            }
            _ => {}
        };
        match shape {
            Shape::Vec(v) => v.iter().for_each(&mut walk),
            s => walk(s),
        }
        out
    }

    /// Zoomed out, a steady run of items draws as a crowded lane draws its edges: each column it
    /// covers filled to one height, the row's. Where items start about 2.5 to a column, so the
    /// columns count 2 and 3 in turn, their opacities differ by little; where they start faster
    /// than `shade::RATE_TOP` a second, the band takes its top opacity.
    #[test]
    fn a_steady_run_of_items_draws_one_band_of_the_rows_height() {
        use escapement_tickwave_decode::Store;
        use escapement_tickwave_view::shade::TOP;
        // A tick a nanosecond: 400 ticks apart over the first 100,000 ticks, then 4 apart.
        let starts = (0..250i64)
            .map(|k| k * 400)
            .chain((0..25_000).map(|k| 100_000 + k * 4));
        let schema = Schema::new(vec![escapement_tickwave_decode::KindDecl::new("item")]);
        let mut store = Store::with_keep(vec![all()]);
        let points = store.fill(&schema, None, |out| {
            for t in starts {
                out.item(KindId(0), t).close(t + 1);
            }
        });
        points.unwrap();
        let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
        let density = Density::of(&schema, store.items(), &map, condition);
        // 1,000 ticks a point.
        let shown = Shown::new(0..200_000, 0.0..200.0);
        let (labels, palette) = (
            Labels::default(),
            Palette::from_visuals(&egui::Visuals::default()),
        );
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0))),
            ..egui::RawInput::default()
        };
        let mut out = egui::Context::default().run_ui(input, |ui| {
            let track = Track::new(
                &shown,
                "t",
                &schema,
                store.items(),
                &density,
                &labels,
                &palette,
                map,
            )
            .timebase(Ratio::integer(1_000_000_000).unwrap());
            ui.add(track);
        });
        out.textures_delta.clear();
        let bars: Vec<(Rect, egui::Color32)> = (out.shapes.iter())
            .flat_map(|c| fills(&c.shape))
            .filter(|(r, _)| r.height() > PAD)
            .collect();
        assert_eq!(bars.len(), 200, "a column each: {bars:?}");
        let heights: std::collections::BTreeSet<_> = (bars.iter())
            .map(|(r, _)| (r.top().to_bits(), r.bottom().to_bits()))
            .collect();
        assert_eq!(heights.len(), 1, "one height: {bars:?}");
        let alpha =
            |r: std::ops::Range<usize>| -> Vec<u8> { bars[r].iter().map(|b| b.1.a()).collect() };
        // From 2 to 3 a column moves the opacity 0.4 * log2(1.5) / log2(1e8), 2.2 parts in 255.
        // The column each side of where the rate changes counts some of both: the ladder's
        // buckets can be wider than a column.
        let sparse = alpha(1..99);
        let (lo, hi) = (sparse.iter().min().unwrap(), sparse.iter().max().unwrap());
        assert!(hi - lo <= 5, "2.5 a column: {sparse:?}");
        let top = palette.ink.gamma_multiply(TOP as f32);
        assert!(
            bars[101..].iter().all(|b| b.1 == top),
            "faster than the top rate"
        );
    }

    /// The fills a track draws of an item of 2,000 ticks in its first row and its part in the
    /// second, closing incomplete at 1,900, zoomed out at 1,000 ticks a column: the parts row
    /// under them where `parts`, the window provisional where `provisional`. And its palette.
    fn item_and_part(parts: bool, provisional: bool) -> (Vec<(Rect, egui::Color32)>, Palette) {
        item_and_part_in(parts, provisional, 1)
    }

    /// `item_and_part`, the part's row `lanes` lanes high.
    fn item_and_part_in(
        parts: bool,
        provisional: bool,
        lanes: usize,
    ) -> (Vec<(Rect, egui::Color32)>, Palette) {
        use escapement_tickwave_decode::{Cause, Store};
        let schema = Schema::new(vec![
            escapement_tickwave_decode::KindDecl::new("item"),
            (escapement_tickwave_decode::KindDecl::new("part").with_parents(["item"]))
                .with_row(1)
                .with_lanes(lanes),
        ])
        .with_causes(["a cause"]);
        let mut store = Store::with_keep(vec![all()]);
        let items = store.fill(&schema, None, |out| {
            let mut item = out.item(KindId(0), 0);
            item.child(KindId(1), 1_900).incomplete(1_950, Cause(0));
            item.close(2_000);
        });
        items.unwrap();
        let map = Mapping::new(
            0,
            0,
            escapement_tickwave_view::format::model::Ratio::integer(1).unwrap(),
        );
        let density = Density::of(&schema, store.items(), &map, condition);
        let shown = Shown::new(0..100_000, 0.0..100.0);
        let (labels, palette) = (
            Labels::default(),
            Palette::from_visuals(&egui::Visuals::default()),
        );
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0))),
            ..egui::RawInput::default()
        };
        let mut out = egui::Context::default().run_ui(input, |ui| {
            let track = Track::new(
                &shown,
                "t",
                &schema,
                store.items(),
                &density,
                &labels,
                &palette,
                map,
            )
            .parts(parts)
            .provisional(provisional);
            ui.add(track);
        });
        out.textures_delta.clear();
        let fills = out.shapes.iter().flat_map(|c| fills(&c.shape)).collect();
        (fills, palette)
    }

    /// Zoomed in, an item's bits stand out as its box does: outlined in the same ink, as zoomed out
    /// both rows are filled in the same.
    #[test]
    fn an_items_bits_are_outlined_as_its_box_is() {
        use escapement_tickwave_decode::{FieldDecl, FieldId, FieldType, KindDecl, Store, Val};
        let data = FieldDecl::new("data", FieldType::Word { bits: 8 });
        let schema = Schema::new(vec![KindDecl::new("word").with_fields(vec![data])]);
        let mut store = Store::with_keep(vec![all()]);
        let items = store.fill(&schema, None, |out| {
            let mut item = out.item(KindId(0), 10);
            item.part(FieldId(0), Val::Word(0x5a), Span { start: 10, end: 90 });
            item.close(90);
        });
        items.unwrap();
        let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
        let density = Density::of(&schema, store.items(), &map, condition);
        let shown = Shown::new(0..100, 0.0..100.0);
        let palette = Palette::from_visuals(&egui::Visuals::dark());
        let labels = Labels::default();
        let items = store.items();
        let mut out = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            let of = (&schema, items, &density, &labels, &palette);
            ui.add(Track::new(&shown, "t", of.0, of.1, of.2, of.3, of.4, map).parts(true));
        });
        out.textures_delta.clear();
        let outlines: Vec<(Rect, Stroke)> = (out.shapes.iter())
            .filter_map(|c| match &c.shape {
                Shape::Rect(r) if !r.stroke.is_empty() => Some((r.rect, r.stroke)),
                _ => None,
            })
            .collect();
        let [(item, of_item), (bits, of_bits)] = outlines[..] else {
            panic!("a box and its bits: {outlines:?}");
        };
        assert!(in_row(&item, 0.0) && in_row(&bits, 1.0));
        assert_eq!(of_bits, of_item);
    }

    /// Whether `r` lies in the track's `row`th strip from its top.
    fn in_row(r: &Rect, row: f32) -> bool {
        r.top() >= row * ROW && r.bottom() <= (row + 1.0) * ROW
    }

    /// Zoomed out, each row draws its own items: the item in the first row, its part in the
    /// second, where the part's condition marks the column it starts in, and no mark in the first.
    #[test]
    fn a_parts_condition_marks_the_column_it_starts_in_in_its_own_row() {
        let (fills, palette) = item_and_part(false, false);
        let (mut marks, mut bars) = (vec![], vec![]);
        // Without a timebase, a column's band draws in full ink.
        for (r, fill) in fills {
            if fill == palette.ink {
                bars.push(r);
            } else if r.height() <= PAD {
                marks.push(r);
            }
        }
        // The first row's lane from the track's top, the second's a row below it.
        let first: Vec<&Rect> = bars.iter().filter(|r| in_row(r, 0.0)).collect();
        let second: Vec<&Rect> = bars.iter().filter(|r| in_row(r, 1.0)).collect();
        assert_eq!(first.len(), 1, "the item's column: {bars:?}");
        assert_eq!(first.len() + second.len(), bars.len(), "{bars:?}");
        // The columns whose ticks meet the bucket the part starts in, all after the item's.
        let after = |m: &&Rect| m.left() >= first[0].right();
        assert!(!second.is_empty() && second.iter().all(after), "{second:?}");
        assert!(!marks.is_empty(), "the part's columns");
        assert!(
            marks.iter().all(|m| in_row(m, 1.0) && after(&m)),
            "{marks:?} in the second row, after {first:?}"
        );
    }

    /// Zoomed out, the parts row draws where its rows' items start together: the item's columns
    /// and its part's, each where the rows above draw it.
    #[test]
    fn zoomed_out_the_parts_row_draws_where_the_rows_items_start_together() {
        let (fills, palette) = item_and_part(true, false);
        let bands = |row: f32| -> Vec<(f32, f32)> {
            (fills.iter())
                .filter(|(r, fill)| *fill == palette.ink && in_row(r, row))
                .map(|(r, _)| (r.left(), r.right()))
                .collect()
        };
        let (item, part, parts) = (bands(0.0), bands(1.0), bands(2.0));
        assert!(!item.is_empty() && !part.is_empty(), "{fills:?}");
        let mut both = [item, part].concat();
        both.sort_by(|a, b| a.0.total_cmp(&b.0));
        both.dedup();
        assert_eq!(parts, both);
    }

    /// Two lines' words at once, each on a row of its own, draw their bits each in its own bits
    /// row, in reach of its digits and zoomed out.
    #[test]
    fn two_lines_words_at_once_draw_their_bits_a_row_each() {
        use escapement_tickwave_decode::{
            Element, ElementType, Field, FieldId, FieldType, Item, KindDecl, SeqId, Value, field,
            seq,
        };
        let word = |name: &'static str, row| {
            KindDecl::new(name)
                .with_row(row)
                .with_fields(vec![field("data", FieldType::Word { bits: 8 })])
                .with_sequences(vec![seq("data", ElementType::Lines(8))])
        };
        let schema = Schema::new(vec![word("out", 0), word("in", 1)])
            .with_rows(["out", "in"])
            .with_bits_row("out bits", [0])
            .with_bits_row("in bits", [1]);
        let item = |kind, value: u8| {
            let mut item = Item::new(Id::new(KindId(kind), 0), 0);
            item.end = Some(100);
            let word = Value::Word {
                value: value.into(),
                bits: 8,
            };
            let mut f = Field::new(FieldId(0), word);
            f.span = Some(Span { start: 0, end: 100 });
            item.fields = vec![f];
            let cell = Span { start: 0, end: 100 };
            item.seqs = vec![(
                SeqId(0),
                vec![Element {
                    at: 50,
                    cell,
                    value,
                }],
            )];
            (item.id, item)
        };
        let items: std::collections::BTreeMap<Id, Item> = [item(0, 0x5A), item(1, 0xC)].into();
        let map = Mapping::IDENTITY;
        let density = Density::of(&schema, &items, &map, condition);
        let (labels, palette) = (
            Labels::default(),
            Palette::from_visuals(&egui::Visuals::default()),
        );
        let drawn = |window: i64| {
            let shown = Shown::new(0..window, 0.0..400.0);
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))),
                ..egui::RawInput::default()
            };
            let mut out = egui::Context::default().run_ui(input, |ui| {
                let track = Track::new(
                    &shown, "t", &schema, &items, &density, &labels, &palette, map,
                );
                ui.add(track.parts(true));
            });
            out.textures_delta.clear();
            out.shapes
        };
        let strip = |y: f32| (y / ROW).floor() as usize;
        let texts: Vec<(usize, String)> = (drawn(100).iter())
            .filter_map(|c| match &c.shape {
                Shape::Text(t) => Some((strip(t.pos.y), t.galley.text().to_owned())),
                _ => None,
            })
            .collect();
        for (at, text) in [(2, "out bits"), (3, "in bits"), (2, "5A"), (3, "C")] {
            assert!(texts.contains(&(at, text.into())), "{text}: {texts:?}");
        }
        let shapes = drawn(1_000_000);
        let mut bands: Vec<usize> = (shapes.iter().flat_map(|c| fills(&c.shape)))
            .filter(|(_, fill)| *fill == palette.ink)
            .map(|(r, _)| strip(r.top()))
            .collect();
        bands.sort_unstable();
        bands.dedup();
        assert_eq!(bands, [0, 1, 2, 3], "a band in each row and each bits row");
    }

    /// Zoomed out, a row of two lanes bands its columns over both, from the top of the first to
    /// the bottom of the second, less the pad at each, as a row of one lane bands its own.
    #[test]
    fn zoomed_out_a_row_of_two_lanes_bands_over_both() {
        let (fills, palette) = item_and_part_in(false, false, 2);
        // The item's row in the track's first lane; the part's in its second and third.
        let part: Vec<Rect> = (fills.iter())
            .filter(|(r, fill)| *fill == palette.ink && r.top() >= ROW)
            .map(|(r, _)| *r)
            .collect();
        assert!(!part.is_empty(), "{fills:?}");
        for r in part {
            assert_eq!((r.top(), r.bottom()), (ROW + PAD, 3.0 * ROW - PAD), "{r:?}");
        }
    }

    /// A provisional window's bands and marks draw pale, at the palette's `pale`.
    #[test]
    fn a_provisional_windows_bands_draw_pale() {
        let (exact, palette) = item_and_part(true, false);
        let (pale, _) = item_and_part(true, true);
        let ink = |f: &[(Rect, egui::Color32)], colour: egui::Color32| -> Vec<Rect> {
            (f.iter())
                .filter(|(_, c)| *c == colour)
                .map(|(r, _)| *r)
                .collect()
        };
        let bands = ink(&exact, palette.ink);
        assert!(!bands.is_empty());
        assert_eq!(ink(&pale, palette.ink.gamma_multiply(palette.pale)), bands);
        let marks = ink(&exact, palette.attention_ink);
        assert!(!marks.is_empty());
        assert_eq!(
            ink(&pale, palette.attention_ink.gamma_multiply(palette.pale)),
            marks
        );
    }

    /// What a track over ticks 0..100, a point each, draws of a word on ticks 10 to 30 and of errors
    /// that happened to nothing, each on its ticks, with `errors` where the row only counts: each
    /// fill in the fault colour on the row that stands for the decoder, and the outlines there.
    fn with_errors(at: &[(i64, i64)], errors: &[i64], window: i64) -> (Vec<Rect>, Vec<Rect>) {
        use escapement_tickwave_decode::{KindDecl, Store};
        let schema = Schema::new(vec![
            KindDecl::new("word"),
            KindDecl::error("fault").with_row(1),
        ]);
        let mut store = Store::with_keep(vec![all()]);
        let items = store.fill(&schema, None, |out| {
            out.item(KindId(0), 10).close(30);
            for &(from, to) in at {
                out.item(KindId(1), from).close(to);
            }
        });
        items.unwrap();
        let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
        let density = Density::of(&schema, store.items(), &map, condition);
        let shown = Shown::new(0..window, 0.0..100.0);
        let palette = Palette::from_visuals(&egui::Visuals::light());
        let (labels, items) = (Labels::default(), store.items());
        let wrong = present::wrong::wrong(&schema, items, 0, |i| i.id.kind == KindId(1));
        assert_eq!(wrong.apart.len(), at.len());
        let mut out = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            let of = (&schema, items, &density, &labels, &palette);
            let track = Track::new(&shown, "t", of.0, of.1, of.2, of.3, of.4, map);
            ui.add(track.wrong(Some(&wrong)).errors(errors));
        });
        out.textures_delta.clear();
        let fault = (out.shapes.iter())
            .flat_map(|c| fills(&c.shape))
            .filter(|(r, c)| *c == palette.fault_fill && in_row(r, 0.0))
            .map(|(r, _)| r)
            .collect();
        let boxes = (out.shapes.iter())
            .filter_map(|c| match &c.shape {
                Shape::Rect(r) if !r.stroke.is_empty() && in_row(&r.rect, 0.0) => Some(r.rect),
                _ => None,
            })
            .collect();
        (fault, boxes)
    }

    /// An error that happened to nothing on the row that stands for the decoder has a box there where
    /// the row has nothing else, and where it has, only a foot under that, whichever came first: it
    /// takes no item's place. Two at a time are one box and one foot.
    #[test]
    fn an_error_by_itself_has_a_box_where_nothing_else_is() {
        let across =
            |of: &[Rect]| -> Vec<(f32, f32)> { of.iter().map(|r| (r.left(), r.right())).collect() };
        let word = (10.0, 30.0);
        let (fault, boxes) = with_errors(&[(50, 80)], &[], 100);
        assert_eq!(across(&boxes), [word, (50.0, 80.0)]);
        assert_eq!(across(&fault), [(51.0, 79.0)]);
        for (from, to) in [(5, 20), (12, 20), (25, 60)] {
            let (fault, boxes) = with_errors(&[(from, to)], &[], 100);
            assert_eq!(across(&boxes), [word]);
            assert_eq!(across(&fault), [(from as f32, to as f32)]);
        }
        let (fault, boxes) = with_errors(&[(50, 80), (60, 90)], &[], 100);
        assert_eq!(across(&boxes), [word, (50.0, 80.0)]);
        assert_eq!(across(&fault), [(51.0, 79.0), (60.0, 90.0)]);
    }

    /// Where the row only counts its items, each error found has a mark at its foot, two in one place
    /// one, and none outside the window.
    #[test]
    fn a_row_that_counts_marks_the_errors_found_at_its_foot() {
        let (marks, boxes) = with_errors(&[], &[-50, 20_000, 20_500, 60_000, 100_050], 100_000);
        assert_eq!(boxes, []);
        let at = |x: f32| Rect::from_min_size(pos2(x, ROW - PAD - ERROR.y), ERROR);
        assert_eq!(marks, [at(20.0), at(60.0)]);
    }

    /// Zoomed out, a row of summary kinds draws its items as boxes from the analysis's summaries,
    /// beside the other rows' bands, and the selection drawn as a box takes no tick; where the
    /// track is handed no summaries, every row bands.
    #[test]
    fn zoomed_out_a_summary_row_draws_its_items_beside_the_other_rows_bands() {
        use escapement_tickwave_decode::{KindDecl, Store};
        // A session from 20,000 to 150,000 ticks over 250 transfers, a tick a nanosecond.
        let schema = Schema::new(vec![
            KindDecl::new("session").as_summary(),
            KindDecl::new("transfer").with_row(1),
        ]);
        let mut store = Store::with_keep(vec![all()]);
        let items = store.fill(&schema, None, |out| {
            out.item(KindId(0), 20_000).close(150_000);
            for t in (0..250).map(|k| 20_000 + k * 500) {
                out.item(KindId(1), t).close(t + 100);
            }
        });
        items.unwrap();
        let summaries: std::collections::BTreeMap<Id, Item> = (store.items().iter())
            .filter(|(id, _)| id.kind == KindId(0))
            .map(|(id, i)| (*id, i.clone()))
            .collect();
        let session = Id::new(KindId(0), 20_000);
        let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
        let density = Density::of(&schema, store.items(), &map, condition);
        // 1,000 ticks a point.
        let shown = Shown::new(0..200_000, 0.0..200.0);
        let (labels, palette) = (
            Labels::default(),
            Palette::from_visuals(&egui::Visuals::default()),
        );
        let drawn = |summaries: Option<&std::collections::BTreeMap<Id, Item>>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0))),
                ..egui::RawInput::default()
            };
            let mut out = egui::Context::default().run_ui(input, |ui| {
                let track = Track::new(
                    &shown,
                    "t",
                    &schema,
                    store.items(),
                    &density,
                    &labels,
                    &palette,
                    map,
                )
                .summaries(summaries.map(|s| (s, present::Reach::of(s.values()))))
                .selected(Some(session));
                ui.add(track);
            });
            out.textures_delta.clear();
            let shapes: Vec<Shape> = out.shapes.into_iter().map(|c| c.shape).collect();
            let row = |r: &Rect| (r.center().y / ROW) as usize;
            let bands: std::collections::BTreeSet<usize> = (shapes.iter())
                .flat_map(fills)
                .filter(|(r, _)| r.height() > PAD)
                .map(|(r, _)| row(&r))
                .collect();
            let boxes: Vec<(usize, f32, f32)> = (shapes.iter())
                .filter_map(|s| match s {
                    Shape::Rect(r) if r.stroke.width > 0.0 => {
                        Some((row(&r.rect), r.rect.left(), r.rect.right()))
                    }
                    _ => None,
                })
                .collect();
            let ticks = (shapes.iter())
                .filter(|s| matches!(s, Shape::LineSegment { stroke, .. } if stroke.width == 2.0))
                .count();
            (bands, boxes, ticks)
        };
        let (bands, boxes, ticks) = drawn(Some(&summaries));
        assert_eq!(bands, [1].into(), "the transfers' row bands");
        assert_eq!(boxes, [(0, 20.0, 150.0)], "the session's box");
        assert_eq!(ticks, 0, "the selection outlined, not ticked");
        let (bands, boxes, ticks) = drawn(None);
        assert_eq!((bands, boxes, ticks), ([0, 1].into(), vec![], 1));
    }

    #[test]
    fn exact_window_an_unknown_end_breaks_the_border_and_marks_only_where_it_fits() {
        use escapement_tickwave_decode::KindDecl;
        let schema = Schema::new(vec![KindDecl::new("state")]);
        let palette = Palette::from_visuals(&egui::Visuals::default());
        let labels = Labels::default();
        for (start, closed, provisional, cut) in [
            (0, false, false, None),
            (98, false, false, None),
            (0, true, false, None),
            (0, false, true, None),
            (0, true, false, Some(90)),
            (0, true, false, Some(120)),
        ] {
            let mut item = Item::new(Id::new(KindId(0), start), start);
            if closed {
                item.end = Some(cut.unwrap_or(120));
                item.cut = cut.map(|_| escapement_tickwave_decode::CutBy::Gap);
                item.status = Some(Status::Complete);
            }
            let mut other = Item::new(Id::new(KindId(0), -100), -100);
            other.end = Some(-10);
            other.status = Some(Status::Complete);
            let items = std::collections::BTreeMap::from([(item.id, item), (other.id, other)]);
            let density = Density::of(&schema, &items, &Mapping::IDENTITY, condition);
            let shown = Shown::new(0..100, 0.0..100.);
            let mut out = egui::Context::default().run_ui(Default::default(), |ui| {
                ui.add(
                    Track::new(
                        &shown,
                        "t",
                        &schema,
                        &items,
                        &density,
                        &labels,
                        &palette,
                        Mapping::IDENTITY,
                    )
                    .settled(120)
                    .parts(false)
                    .provisional(provisional),
                );
            });
            out.textures_delta.clear();
            let has_mark = out
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "?"));
            assert_eq!(has_mark, !closed && !provisional && start == 0);
            if !provisional {
                let broken = out.shapes.iter().any(
                    |s| matches!(&s.shape, Shape::Path(p) if !p.closed && p.points.len() == 6),
                );
                let slash = out
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text()=="/"));
                assert_eq!(slash, cut == Some(90));
                assert_eq!(broken, !closed || slash);
            }
        }
    }

    /// In a font whose letters differ in width, a box narrower than a digit has no words, though "i"
    /// would fit: what keeps a crowd of thin boxes from laying out every label.
    #[test]
    fn a_box_narrower_than_a_digit_has_no_words() {
        use escapement_tickwave_decode::{KindDecl, Label};
        let kind = KindDecl::new("letter").with_labels(vec![Label::default().text("i")]);
        let schema = Schema::new(vec![kind]);
        let mut palette = Palette::from_visuals(&egui::Visuals::default());
        palette.labels = egui::FontId::proportional(14.0);
        let (labels, map) = (Labels::default(), Mapping::IDENTITY);
        // How many boxes show their "i", one with `room` and a wide one right after it, and how wide
        // an "i" and a digit are.
        let drawn = |room: f32| {
            // Ten ticks a point.
            let end = ((room + 2.0 * PAD) * 10.0) as i64;
            let item = |start, end| {
                let mut item = Item::new(Id::new(KindId(0), start), start);
                (item.end, item.status) = (Some(end), Some(Status::Complete));
                (item.id, item)
            };
            let items = std::collections::BTreeMap::from([item(0, end), item(end, 900)]);
            let density = Density::of(&schema, &items, &map, condition);
            let shown = Shown::new(0..1000, 0.0..100.0);
            let mut wide = (0.0, 0.0);
            let mut out = egui::Context::default().run_ui(Default::default(), |ui| {
                wide = ui.fonts_mut(|f| {
                    let font = &palette.labels;
                    (f.glyph_width(font, 'i'), f.glyph_width(font, '0'))
                });
                ui.add(Track::new(
                    &shown, "t", &schema, &items, &density, &labels, &palette, map,
                ));
            });
            out.textures_delta.clear();
            let shows = (out.shapes.iter())
                .filter(|c| matches!(&c.shape, Shape::Text(t) if t.galley.text() == "i"))
                .count();
            (shows, wide)
        };
        let (_, (letter, digit)) = drawn(0.0);
        assert!(letter + 2.0 < digit, "{letter} and {digit}");
        assert_eq!(drawn(digit - 1.0).0, 1, "an i fits, a digit doesn't");
        assert_eq!(drawn(digit + 1.0).0, 2);
    }

    /// A part's bits draw in its cells only once its narrowest cell holds a digit: a write's data,
    /// its first cell 80 ticks as after a turnaround held and its other 31 cells 20 ticks, at 5
    /// ticks a point draws no digit, at 2 ticks a point all 32.
    #[test]
    fn a_parts_bits_draw_once_its_narrowest_cell_holds_a_digit() {
        use escapement_tickwave_decode::{
            Element, ElementType, Field, FieldDecl, FieldId, FieldType, KindDecl, SeqDecl, SeqId,
            Value,
        };
        let schema = Schema::new(vec![
            KindDecl::new("transfer")
                .with_fields(vec![FieldDecl::new("data", FieldType::Word { bits: 32 })])
                .with_sequences(vec![SeqDecl::new("data", ElementType::Bit)]),
        ]);
        let mut item = Item::new(Id::new(KindId(0), 0), 0);
        item.end = Some(700);
        let mut f = Field::new(
            FieldId(0),
            Value::Word {
                value: 0x0008_0027,
                bits: 32,
            },
        );
        f.span = Some(Span { start: 0, end: 700 });
        item.fields = vec![f];
        let cell = |start, end| Element {
            at: start,
            cell: Span { start, end },
            value: 1,
        };
        let cells =
            std::iter::once(cell(0, 80)).chain((0..31).map(|i| cell(80 + i * 20, 100 + i * 20)));
        item.seqs = vec![(SeqId(0), cells.collect())];
        let items: std::collections::BTreeMap<Id, Item> = [(item.id, item)].into();
        let map = Mapping::IDENTITY;
        let density = Density::of(&schema, &items, &map, condition);
        let (labels, palette) = (
            Labels::default(),
            Palette::from_visuals(&egui::Visuals::default()),
        );
        let digits = |per: f32| {
            let shown = Shown::new(0..(per * 400.0) as i64, 0.0..400.0);
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 100.0))),
                ..egui::RawInput::default()
            };
            let mut out = egui::Context::default().run_ui(input, |ui| {
                let track = Track::new(
                    &shown, "t", &schema, &items, &density, &labels, &palette, map,
                )
                .parts(true);
                ui.add(track);
            });
            out.textures_delta.clear();
            (out.shapes.iter())
                .filter(|c| matches!(&c.shape, Shape::Text(t) if t.galley.text() == "1"))
                .count()
        };
        assert_eq!(digits(5.0), 0, "its first cell wide enough, the others not");
        assert_eq!(digits(2.0), 32);
        // A cell as wide as a digit's ink and a pixel holds it, and a narrower one doesn't. (In
        // this font a digit's ink and a pixel are wider than its advance.)
        let (advance, ink) = {
            let mut sizes = (0.0, 0.0);
            let mut out = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
                let font = palette.figures.clone();
                let g = (ui.painter()).layout_no_wrap("0".into(), font, egui::Color32::BLACK);
                sizes = (g.size().x, g.mesh_bounds.width());
            });
            out.textures_delta.clear();
            sizes
        };
        assert_eq!((ink, advance), (6.0, 6.625), "the figures font's 0");
        assert_eq!(digits(20.0 / 8.0), 32, "8 points against 7");
        assert_eq!(digits(20.0 / 7.0), 32, "7 points against 7");
        assert_eq!(digits(20.0 / 6.75), 0, "6.75 points against 7");
    }
}
