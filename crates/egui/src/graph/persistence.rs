//! A persistence view in a graph's place (`Graph::persistence`; ANNOTATIONS.md, "Persistence"):
//! the table's rows laid out in the box the rows would take, each digital trace in a row of its
//! own and the rest in one row as an overlaid row's, the fold's image over them, the names column,
//! the time axis from the anchor with the anchor's rule across the rows, and the key under the
//! axis, a line an anchor. The fold runs on the viewer's query thread (`viewer::fold`): a frame
//! asks for it over the grid it lays out, and draws what has come.

use std::ops::Range;

use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, Rect, Response, Sense, Stroke, Ui, pos2, vec2};
use escapement_tickwave_view::ChannelKind;
use escapement_tickwave_view::axis::time_axis;
use escapement_tickwave_view::format::annotations::OverlayScale;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::overlay::{self, dash_columns};
use escapement_tickwave_view::persistence::{
    Anchor, Grid, PIXELS_AT_MOST, Persistence, Row as TableRow, RowGrid, anchor_rule, fold_ratio,
    key_words, places, rows, shade, unavailable_words, unreadable_words,
};
use escapement_tickwave_view::readouts::{format_marks, widest_mark};
use escapement_tickwave_view::roles::Dash;
use escapement_tickwave_view::scale::{Rounded, ScaleLimits, ValueRange, edge_place};

use super::{Folded, FoldedAnchor, Graph, Memory, Shown, resolution};
use crate::cursors::paint_ticks;
use crate::draw::{self, AXIS_GAP};
use crate::layout::{AXIS_HEIGHT, KEY_GAP, KEY_PAD, MARKS_GAP, View, shown_name};
use crate::palette::{KEY_SWATCH, Palette};
use crate::viewer::{Facts, FoldAsk, FoldState, Folding};

/// Room over the first row, as the web's persistence plot's `ROWS_TOP`.
const ROWS_TOP: f32 = 6.0;
/// Room over an analog row that isn't the first, for its top label.
const ANALOG_ABOVE: f32 = 8.0;
/// Inside a row, above its high rail or highest value and below its low rail or lowest.
const INSET: f32 = 4.0;
/// A row's least height, as egui's lanes' and traces' least and the web's `LEAST`.
const LEAST_DIGITAL: f32 = 24.0;
const LEAST_ANALOG: f32 = 40.0;
/// A key's swatch's height, and the room after it.
const SWATCH_HEIGHT: f32 = 8.0;
const SWATCH_GAP: f32 = 4.0;

mod controls;

use controls::{Areas, PERSIST, Persist};

/// Drops a graph's persistence view's own state: the window, ranges and marks it kept.
pub(super) fn forget(ui: &Ui, id: egui::Id) {
    ui.data_mut(|d| d.remove::<Persist>(id.with(PERSIST)));
}

/// The table as a frame lays it out.
struct Table<'t> {
    table: &'t Persistence,
    traces: Vec<TableTrace>,
    rows: Vec<TraceRow>,
    /// The analog row's label: the table's, else its traces' names joined, as an overlay's.
    label: String,
    /// The analog row's traces share one scale.
    shared: bool,
    /// The analog traces' whole ranges aren't measured yet.
    unmeasured: bool,
    /// The heights of a row of labels and a row of figures.
    label_row: f32,
    figure_row: f32,
}

/// A trace of the table: `whole`, its range out to round steps, and its scale's `limits` where it
/// is analog and measured.
struct TableTrace {
    /// Its row among the table's; None for one on a channel this version can't read, which takes
    /// none and has a line of the key after the anchors'.
    row: Option<usize>,
    name: String,
    look: (Color32, Dash),
    /// Its swatch's length in the names column: its dash's period at the line weight, at least
    /// `KEY_SWATCH` (`overlay::swatch_length`).
    swatch: f32,
    whole: Option<Rounded>,
    limits: Option<ScaleLimits>,
    /// What its marks are rounded by.
    resolution: Option<f64>,
    unit: String,
}

/// A row of the table: a digital trace's own, or the analog traces'.
struct TraceRow {
    traces: Vec<usize>,
    digital: bool,
}

/// A row as laid out, in points.
#[derive(Clone, Copy)]
struct Laid {
    top: f32,
    height: f32,
}

impl Laid {
    /// Its foot, and the highest and lowest its trace is drawn.
    fn bottom(&self) -> f32 {
        self.top + self.height
    }

    fn inside(&self) -> (f32, f32) {
        (self.top + INSET, self.bottom() - INSET)
    }
}

impl<'a> Graph<'a> {
    /// The least height the table `id` needs, once its viewer has read it: the cursors' strip, its
    /// rows at their least, the time axis and the key; 0 before.
    pub(super) fn table_least(&self, ctx: &egui::Context, id: &str, facts: &Facts) -> f32 {
        let folding = self.viewer.fold_shown();
        let table = folding.table.as_ref().filter(|t| t.id() == id);
        table.map_or(0.0, |table| {
            let t = self.laid_table(ctx, table, &folding, facts);
            self.strip() + t.least() + t.key_height()
        })
    }

    /// The height the graph's rows would take in a frame of them, which the box keeps when a table
    /// comes or goes.
    fn rows_height(&self, ui: &Ui, facts: &Facts, memory: &Memory) -> f32 {
        let notes = match memory.notes {
            Some((v, shown)) if v == self.viewer.id() => shown,
            _ => self.notes_now(facts),
        };
        let lines = self.palette.line_heights(ui.ctx());
        self.height_of(ui, &self.plan(lines, facts, notes))
    }

    /// The graph's box, at least `height` tall, and the view's parts in it.
    fn areas(&self, ui: &mut Ui, t: Option<&Table<'_>>, height: f32) -> Areas {
        let (label_row, _) = self.palette.line_heights(ui.ctx());
        let key = t.map_or(label_row + 2.0 * KEY_PAD, Table::key_height);
        let gutter = t.map_or(40.0, |t| self.table_gutter(ui, t));
        let least = t.map_or(0.0, Table::least) + self.strip() + key;
        let width = ui.available_width().max(gutter + 40.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height.max(least)), Sense::hover());
        let plot = Rect::from_min_max(
            pos2(rect.left() + gutter, rect.top() + self.strip()),
            pos2(rect.right(), rect.bottom() - key - AXIS_HEIGHT),
        );
        let axis = Rect::from_min_max(
            plot.left_bottom(),
            pos2(rect.right(), plot.bottom() + AXIS_HEIGHT),
        );
        Areas {
            rect,
            plot,
            axis,
            key: Rect::from_min_max(pos2(plot.left(), axis.bottom()), rect.right_bottom()),
            rows: t.map_or_else(Vec::new, |t| t.lay(plot)),
        }
    }

    /// The frame of a graph that shows table `id` in place of its rows.
    pub(super) fn persistence_ui(mut self, ui: &mut Ui, id: egui::Id, table_id: &str) -> Response {
        let p = self.palette;
        let facts = self.viewer.facts();
        let mut memory: Memory = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let height = self.rows_height(ui, &facts, &memory);
        // A host that shapes the rows while a table shows reads its fold moved, refused.
        self.give_moves(&facts, &mut memory);
        let folding = self.viewer.fold_shown();
        let table = (folding.table.as_ref())
            .filter(|t| t.id() == table_id)
            .map(|t| self.laid_table(ui.ctx(), t, &folding, &facts));
        let areas = self.areas(ui, table.as_ref(), height);
        let Areas { rect, plot, .. } = areas;
        let mut response = ui.interact(rect, id, Sense::click_and_drag());
        let time = ui.input(|i| i.time);
        let mut view = Persist::of(ui, id, table_id);

        // Until the table is read and its analog traces measured, the ask is for those alone.
        let mut ask = FoldAsk {
            table: table_id.into(),
            grid: None,
            dashes: Vec::new(),
            fed: self.fed,
        };
        // Why the graph asks no fold itself, where no texture holds the grid.
        let mut refused = None;
        let mut window = 0..1;
        // The fold asked is of what the view shows: it has settled.
        let mut settled = false;
        let mut scale = None;
        if let Some(t) = &table {
            scale = self.persist_scale_of(ui, id, t, &areas);
            self.persist_input(
                ui,
                &mut view,
                &mut response,
                scale.as_ref(),
                t,
                &folding,
                &areas,
                time,
            );
            let home = t.table.around();
            window = view.window(&home);
            let (asked, now) = view.asked(&home, time);
            settled = now;
            if let Some(at) = view.settles {
                ui.ctx()
                    .request_repaint_after_secs((at - time).max(0.0) as f32);
            }
            if !t.unmeasured {
                let values = t.ranges(asked.1.as_deref());
                match grid(t, &areas, asked.0, &values, p, ui) {
                    Ok((g, dashes)) => (ask.grid, ask.dashes) = (Some(g), dashes),
                    Err(why) => refused = Some(why),
                }
            }
        }
        self.viewer.fold(Some(ask.clone()));

        let shown_view = View::new(window.clone(), plot);
        let mut reading = None;
        // The image is of what the view shows.
        let exact = settled && fold_is(&folding, &ask);
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        if let Some(t) = &table {
            let shows = refused.is_none().then_some(&*folding);
            let ranges = t.ranges(view.set.as_deref());
            draw_rows(&painter, p, t, &areas, shows, &shown_view, &ranges, exact);
            if let Some(s) = &view.selection {
                let (a, b) = (shown_view.x(s.start as f64), shown_view.x(s.end as f64));
                let (a, b) = (a.max(plot.left()), b.min(plot.right()));
                if a < b {
                    painter.rect_filled(Rect::from_x_y_ranges(a..=b, plot.y_range()), 0.0, p.wash);
                }
            }
            draw_names(&painter, p, t, &areas, &t.marks(view.set.as_deref()));
            draw_axis(&painter, p, &areas, window.clone(), facts.timebase);
            let strip = Rect::from_min_max(rect.min, pos2(rect.right(), plot.top()));
            let foot = areas.axis.top();
            paint_ticks(ui, view.cursors, &shown_view, strip, foot, None, p);
            if exact && refused.is_none() {
                reading = self.reading(
                    ui,
                    id,
                    &mut view,
                    t,
                    &folding,
                    &response,
                    &areas,
                    &shown_view,
                    facts.timebase,
                );
            } else {
                view.reading = None;
            }
        }
        let lines = self.key_lines(table.as_ref(), &folding, refused.as_deref(), &facts);
        draw_key(&painter, p, areas.key, &lines, table.as_ref());
        let refusing =
            refused.is_some() || folding.state.refused.is_some() || folding.state.error.is_some();
        let counting = table.is_some() && !folding.state.complete && !refusing;
        let named =
            (view.named.as_ref()).is_some_and(|n| n.iter().eq(lines.iter().map(|l| &l.words)));
        if !named && (!counting || view.named.is_none()) {
            view.named = Some(lines.iter().map(|l| l.words.clone()).collect());
        }
        // As the web's `tableLabel`: the table's own, else every trace's name.
        let label = || match &table {
            None => table_id.to_owned(),
            Some(t) => match t.table.label() {
                Some(label) => label.to_owned(),
                None => joined_names(&t.traces),
            },
        };
        self.persist_hint_and_name(ui, &mut view, &response, &areas, &label, time);
        if let Some((r, _, scale)) = &scale
            && let Some(t) = &table
        {
            self.name_persist_scale(scale, t, *r, &view, &label);
        }

        let anchors = (table.as_ref()).map_or(lines.len(), |t| t.table.anchors().len());
        let folded = Folded {
            id: table_id.into(),
            anchors: (lines.iter().take(anchors))
                .map(|l| FoldedAnchor {
                    folded: l.folded,
                    total: if refusing { None } else { l.total },
                    key: l.words.clone(),
                })
                .collect(),
            complete: folding.state.complete && !refusing && exact,
            window: window.clone(),
            cursors: view.cursors,
            selection: view.selection.clone(),
            reading: reading.unwrap_or_default(),
        };
        let across = plot.left()..plot.right();
        let mut shown = memory.shown.take().unwrap_or_else(|| {
            Shown::new(self.state.window.resolve(None, self.now), across.clone())
        });
        shown.plot = across;
        shown.scales = (scale.iter())
            .filter(|_| self.values)
            .map(|(_, r, _)| *r)
            .collect();
        shown.reading = None;
        shown.clicked_note = None;
        shown.menu_note = None;
        shown.menu_row = None;
        shown.shape_change = None;
        shown.last_trim = None;
        #[cfg(feature = "decode")]
        {
            shown.entered = None;
        }
        shown.persistence = Some(folded);
        memory.shown = Some(shown);
        memory.folding = true;
        // The plot's focus is one widget's across both: the rows don't take it as gained on return.
        memory.focused = response.has_focus();
        ui.data_mut(|d| {
            d.insert_temp(id, memory);
            d.insert_temp(id.with(PERSIST), view);
        });
        response
    }

    /// `table` as this frame lays it out, from what `folding` has measured.
    fn laid_table<'t>(
        &self,
        ctx: &egui::Context,
        table: &'t Persistence,
        folding: &Folding,
        facts: &Facts,
    ) -> Table<'t> {
        let p = self.palette;
        let kind = |c: usize| facts.channels.get(c).map(|i| &i.kind);
        let digital = |c: usize| matches!(kind(c), Some(ChannelKind::Digital));
        let unavailable = |c: usize| matches!(kind(c), Some(ChannelKind::Unavailable));
        let ink = p.trace_colour(facts.stored.as_ref());
        let mut traces: Vec<TableTrace> = (table.traces().iter().zip(places(table, digital)))
            .map(|(t, place)| {
                let look = p.trace_look(t.series(), t.colour(), t.dash(), place, ink);
                let weight = f64::from(p.line_weight);
                TableTrace {
                    row: None,
                    name: shown_name(self.names, facts, t.channel()).to_owned(),
                    swatch: overlay::swatch_length(&look.1, weight, f64::from(KEY_SWATCH)) as f32,
                    look,
                    whole: None,
                    limits: None,
                    resolution: None,
                    unit: facts.unit(t.channel()).to_owned(),
                }
            })
            .collect();
        let mut laid_rows = Vec::new();
        for (r, row) in rows(table, digital, unavailable).into_iter().enumerate() {
            let ks = match row {
                TableRow::Digital { trace } => vec![trace],
                TableRow::Analog { traces } => traces,
                _ => continue,
            };
            for &k in &ks {
                traces[k].row = Some(r);
            }
            laid_rows.push(TraceRow {
                digital: ks.len() == 1 && digital(table.traces()[ks[0]].channel()),
                traces: ks,
            });
        }
        let scale = table.scale().unwrap_or(OverlayScale::Shared);
        for TraceRow { traces: ks, .. } in laid_rows.iter().filter(|r| !r.digital) {
            let raw = |&k: &usize| folding.wholes.as_ref()?.get(k).copied().flatten();
            let raws: Vec<Option<ValueRange>> = ks.iter().map(raw).collect();
            let own: Vec<Option<f64>> = (ks.iter())
                .map(|&k| resolution(facts, table.traces()[k].channel()))
                .collect();
            let wholes = overlay::wholes(scale, &raws, &own);
            let plain: Vec<Option<ValueRange>> = wholes.iter().map(|w| w.map(range_of)).collect();
            let limits = overlay::limits(scale, &plain, &own);
            let resolutions = overlay::resolutions(scale, &own);
            for (i, &k) in ks.iter().enumerate() {
                let t = &mut traces[k];
                (t.whole, t.limits, t.resolution) = (wholes[i], limits[i], resolutions[i]);
            }
        }
        let label = match (table.label(), laid_rows.iter().find(|r| !r.digital)) {
            (Some(l), _) => l.to_owned(),
            (None, Some(row)) => joined_names(row.traces.iter().map(|&k| &traces[k])),
            (None, None) => String::new(),
        };
        let measurable = |c: usize| {
            matches!(
                kind(c),
                Some(ChannelKind::Analog | ChannelKind::Derived { .. })
            )
        };
        let (label_row, figure_row) = p.line_heights(ctx);
        Table {
            table,
            unmeasured: folding.wholes.is_none()
                && table.traces().iter().any(|t| measurable(t.channel())),
            traces,
            rows: laid_rows,
            label,
            shared: scale != OverlayScale::Own,
            label_row,
            figure_row,
        }
    }

    /// The names column's width: each digital row's name, and the analog row's label and a line
    /// a trace, beside its marks, as an overlaid row's, which take the room of the widest label each
    /// trace's unit can take, whatever the scale shows, as the timeline's do.
    fn table_gutter(&self, ui: &Ui, t: &Table<'_>) -> f32 {
        let p = self.palette;
        let measure = |text: &str, font: &egui::FontId| {
            ui.painter()
                .layout_no_wrap(text.to_owned(), font.clone(), p.ink_2)
                .size()
                .x
        };
        let mut gutter: f32 = 0.0;
        for row in &t.rows {
            let traces = || row.traces.iter().map(|&k| &t.traces[k]);
            if row.digital {
                gutter = gutter.max(measure(&t.traces[row.traces[0]].name, &p.labels));
                continue;
            }
            let left = traces()
                .map(|t| t.swatch + KEY_GAP + measure(&t.name, &p.labels))
                .fold(measure(&t.label, &p.labels), f32::max);
            let marks = traces()
                .map(|t| measure(&widest_mark(&t.unit), &p.figures))
                .fold(0.0, f32::max);
            let right = match t.shared || marks == 0.0 {
                true => marks,
                false => marks + KEY_GAP + traces().map(|t| t.swatch).fold(0.0, f32::max),
            };
            gutter = gutter.max(left + MARKS_GAP + right);
        }
        ((gutter + 12.0).ceil().max(40.0)).max(self.gutter)
    }

    /// The key's lines: an anchor's each, saying where its fold stands, or why it can't fold, or
    /// waits; then a line for each trace on a channel this version can't read.
    fn key_lines(
        &self,
        t: Option<&Table<'_>>,
        folding: &Folding,
        refused: Option<&str>,
        facts: &Facts,
    ) -> Vec<KeyLine> {
        let s = &folding.state;
        let Some(t) = t else {
            // Before the table is read: why it can't be, where it can't.
            let words = s.refused.clone().or_else(|| s.error.clone());
            return words.map_or_else(Vec::new, |w| vec![KeyLine::words(w)]);
        };
        let refused = refused.map(str::to_owned).or_else(|| s.refused.clone());
        let anchors = t.table.anchors();
        let spanned = t.table.span().is_some();
        let mut lines: Vec<KeyLine> = (anchors.iter().enumerate())
            .map(|(a, anchor)| {
                let folded = s.folded.get(a).copied().unwrap_or(0);
                let total = s.total.get(a).copied().flatten();
                let unreadable = match anchor {
                    Anchor::Edge { channel, .. } => {
                        let c = facts.channels.get(*channel);
                        c.filter(|c| matches!(c.kind, ChannelKind::Unavailable))
                            .map(|_| shown_name(self.names, facts, *channel).to_owned())
                    }
                    _ => None,
                };
                let words = line_words(refused.as_deref(), s, unreadable.as_deref(), a, spanned);
                let words = match anchors.len() {
                    1 => words,
                    _ => format!("{}: {words}", anchor.text(&facts.channels)),
                };
                let traces = (t.table.traces().iter().enumerate())
                    .filter(|(k, tr)| tr.anchor() == a && t.traces[*k].row.is_some())
                    .map(|(k, _)| k)
                    .collect();
                KeyLine {
                    traces,
                    folded,
                    total,
                    words,
                }
            })
            .collect();
        lines.extend((t.unreadable()).map(|t| KeyLine::words(unavailable_words(&t.name))));
        lines
    }
}

/// Each trace's counts as `folding`'s image draws them, in its colour, over its row; the
/// analog rows' top and bottom rules, and the anchor's rule. Where the image is of what the
/// view shows, `exact`, a texel to a device pixel; else from its grid's window and ranges to
/// `view`'s and `ranges`, so the last image follows the view until the fold catches up. A
/// fold that refuses or fails has no image (`viewer::fold`'s `publish`); a frame that refuses
/// itself gives no `folding`.
#[expect(
    clippy::too_many_arguments,
    reason = "the table and the fold, and the view and ranges they are drawn over"
)]
fn draw_rows(
    painter: &egui::Painter,
    p: &Palette,
    t: &Table<'_>,
    a: &Areas,
    folding: Option<&Folding>,
    view: &View,
    ranges: &[Option<ValueRange>],
    exact: bool,
) {
    let plot = a.plot;
    let ppp = painter.ctx().pixels_per_point();
    let hair = Stroke::new(1.0 / ppp, p.hair);
    for (_, row) in t.rows.iter().zip(&a.rows).filter(|(r, _)| !r.digital) {
        for y in <[f32; 2]>::from(row.inside()) {
            let y = (y * ppp).round() / ppp + 0.5 / ppp;
            painter.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], hair);
        }
    }
    if let Some(image) = folding.and_then(|f| f.image.as_ref()) {
        let g = &image.grid;
        let ratio = g.columns as f32 / plot.width().max(1.0);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        for (k, tex) in image.textures.iter().enumerate() {
            let Some(r) = t.traces[k].row else {
                continue;
            };
            let (Some(tex), Some(row), Some(grid_row)) = (tex, a.rows.get(r), g.rows.get(r)) else {
                continue;
            };
            let inset = row.inside();
            let (top, bottom) = match exact {
                true => {
                    let top = plot.top() + grid_row.top as f32 / ratio;
                    (top, top + grid_row.height as f32 / ratio)
                }
                false => {
                    let place = t.rows[r].traces.iter().position(|&j| j == k);
                    let was = place.and_then(|i| grid_row.values.get(i).copied().flatten());
                    match (was, ranges.get(k).copied().flatten()) {
                        (Some(was), Some(now)) if now.hi > now.lo => {
                            let y = |v: f64| {
                                let f = ((now.hi - v) / (now.hi - now.lo)) as f32;
                                inset.0 + f * (inset.1 - inset.0)
                            };
                            (y(was.hi), y(was.lo))
                        }
                        _ => inset,
                    }
                }
            };
            let (left, right) = match exact {
                true => (plot.left(), plot.right()),
                false => (view.x(g.window.start as f64), view.x(g.window.end as f64)),
            };
            let clip = Rect::from_x_y_ranges(plot.x_range(), row.top..=row.bottom());
            let at = Rect::from_min_max(pos2(left, top), pos2(right, bottom));
            painter
                .with_clip_rect(painter.clip_rect().intersect(clip))
                .image(tex.id(), at, uv, t.traces[k].look.0);
        }
    }
    let window = &view.window;
    let (left, right) = (plot.left() * ppp, plot.right() * ppp);
    if let (Some(x), Some(first)) = (
        anchor_rule(
            window.start as f64,
            window.end as f64,
            left.into(),
            right.into(),
        ),
        a.rows.first(),
    ) {
        let x = x as f32 / ppp;
        painter.line_segment(
            [pos2(x, first.top), pos2(x, plot.bottom())],
            Stroke::new(1.0 / ppp, p.rule),
        );
    }
}

/// The names column: a digital row's name, as a lane's; the analog row's label and a line a
/// trace, its swatch and its name, and its `marks`, by trace, as an overlaid row's.
fn draw_names(
    painter: &egui::Painter,
    p: &Palette,
    t: &Table<'_>,
    a: &Areas,
    marks: &[Option<Rounded>],
) {
    let (label_row, figure_row) = (t.label_row, t.figure_row);
    let right = a.plot.left() - 6.0;
    let ppp = painter.ctx().pixels_per_point();
    let shared = t.shared;
    for (
        TraceRow {
            traces: ks,
            digital,
        },
        row,
    ) in t.rows.iter().zip(&a.rows)
    {
        if *digital {
            let at = pos2(right, row.top + row.height / 2.0);
            painter.text(
                at,
                Align2::RIGHT_CENTER,
                &t.traces[ks[0]].name,
                p.labels.clone(),
                p.ink_2,
            );
            continue;
        }
        let x = a.rect.left() + 6.0;
        let top = row.top + row.height / 2.0 - (ks.len() + 1) as f32 * label_row / 2.0;
        painter.text(
            pos2(x, top + label_row / 2.0),
            Align2::LEFT_CENTER,
            &t.label,
            p.labels.clone(),
            p.ink_2,
        );
        for (i, &k) in ks.iter().enumerate() {
            let y = top + (i as f32 + 1.5) * label_row;
            let (colour, dash) = t.traces[k].look.clone();
            let length = t.traces[k].swatch;
            draw::swatch(
                painter,
                pos2(x, y),
                length,
                &draw::pen(p, colour, dash, ppp),
            );
            painter.text(
                pos2(x + length + KEY_GAP, y),
                Align2::LEFT_CENTER,
                &t.traces[k].name,
                p.labels.clone(),
                p.ink_2,
            );
        }
        let marked: Vec<(usize, (String, String))> = (ks.iter())
            .take(if shared { 1 } else { ks.len() })
            .filter_map(|&k| {
                let w = marks[k]?;
                Some((k, format_marks(w.hi, w.lo, w.place, &t.traces[k].unit)?))
            })
            .collect();
        let width = |text: &str| {
            (painter.layout_no_wrap(text.to_owned(), p.figures.clone(), p.ink_2))
                .size()
                .x
        };
        let widest = (marked.iter())
            .flat_map(|(_, (hi, lo))| [width(hi), width(lo)])
            .fold(0.0, f32::max);
        for (line, (k, (hi, lo))) in marked.into_iter().enumerate() {
            let (a, b) = (
                row.inside().0 + line as f32 * figure_row,
                row.inside().1 - line as f32 * figure_row,
            );
            // Under scales of their own, each mark after its trace's swatch, as the
            // timeline's overlaid rows draw theirs.
            if !shared {
                let length = t.traces[k].swatch;
                let (colour, dash) = t.traces[k].look.clone();
                let pen = draw::pen(p, colour, dash, ppp);
                let x = right - widest - KEY_GAP - length;
                draw::swatch(painter, pos2(x, a + figure_row / 2.0), length, &pen);
                draw::swatch(painter, pos2(x, b - figure_row / 2.0), length, &pen);
            }
            painter.text(
                pos2(right, a),
                Align2::RIGHT_TOP,
                &hi,
                p.figures.clone(),
                p.ink_2,
            );
            painter.text(
                pos2(right, b),
                Align2::RIGHT_BOTTOM,
                &lo,
                p.figures.clone(),
                p.ink_2,
            );
        }
    }
}

/// What anchor `a`'s key line says: why the fold refuses, `refused`; else that it failed or
/// stopped on a fault; else that the decode's walk failed, in the web's words; else that it can't
/// read the anchor's channel, `unreadable`; else what it waits for; else how many occurrences it
/// has folded (`key_words`).
pub(crate) fn line_words(
    refused: Option<&str>,
    s: &FoldState,
    unreadable: Option<&str>,
    a: usize,
    spanned: bool,
) -> String {
    let folded = s.folded.get(a).copied().unwrap_or(0);
    let total = s.total.get(a).copied().flatten();
    (refused.map(str::to_owned))
        .or_else(|| s.error.clone())
        .or_else(|| (s.failed.as_ref()).map(|why| format!("the decode failed: {why}")))
        .or_else(|| unreadable.map(unreadable_words))
        .or_else(|| s.waiting.clone())
        .unwrap_or_else(|| key_words(folded, total, s.complete, spanned))
}

/// A line of the key: the traces whose swatches lead it, the occurrences they shade over and how
/// many there are, and its words.
struct KeyLine {
    traces: Vec<usize>,
    folded: u64,
    total: Option<u64>,
    words: String,
}

impl KeyLine {
    fn words(words: String) -> Self {
        Self {
            traces: Vec::new(),
            folded: 0,
            total: None,
            words,
        }
    }
}

fn range_of(w: Rounded) -> ValueRange {
    ValueRange { lo: w.lo, hi: w.hi }
}

/// `traces`' names, joined as an overlaid row's.
fn joined_names<'t>(traces: impl IntoIterator<Item = &'t TableTrace>) -> String {
    let names: Vec<&str> = traces.into_iter().map(|t| t.name.as_str()).collect();
    names.join(" / ")
}

impl Table<'_> {
    /// Each trace's range as the view shows it: the reader's, `set`, by trace, else its whole
    /// range.
    fn ranges(&self, set: Option<&[Option<ValueRange>]>) -> Vec<Option<ValueRange>> {
        (self.traces.iter().enumerate())
            .map(|(k, t)| {
                let set = set.and_then(|s| s.get(k).copied().flatten());
                set.or(t.whole.map(range_of))
            })
            .collect()
    }

    /// Each trace's range as the names column marks it: the reader's, `set`, its edges at a place
    /// finer than its marks' would be (`edge_place`), else its whole, as the web's `rangesShown`.
    fn marks(&self, set: Option<&[Option<ValueRange>]>) -> Vec<Option<Rounded>> {
        (self.traces.iter().enumerate())
            .map(|(k, t)| {
                let set = set.and_then(|s| s.get(k).copied().flatten());
                let place = set.and_then(|r| edge_place(r, t.resolution));
                match (set, place) {
                    (Some(r), Some(place)) => Some(Rounded {
                        lo: r.lo,
                        hi: r.hi,
                        place,
                    }),
                    _ => t.whole,
                }
            })
            .collect()
    }

    /// The traces whose channel this version can't read.
    fn unreadable(&self) -> impl Iterator<Item = &TableTrace> {
        self.traces.iter().filter(|t| t.row.is_none())
    }

    /// The key's height: a line an anchor and a line an unreadable trace, and room over and under.
    fn key_height(&self) -> f32 {
        let lines = self.table.anchors().len() + self.unreadable().count();
        lines as f32 * self.label_row + 2.0 * KEY_PAD
    }

    /// Row `r`'s least height: its kind's, and room for its names column's lines and marks.
    fn row_least(&self, r: &TraceRow) -> f32 {
        if r.digital {
            return LEAST_DIGITAL;
        }
        let n = r.traces.len();
        let marks = if self.shared { 2.0 } else { 2.0 * n as f32 };
        LEAST_ANALOG
            .max((n + 1) as f32 * self.label_row + 6.0)
            .max(marks * self.figure_row + 2.0 * INSET)
            .ceil()
    }

    /// The least height the table's rows and the time axis take, the key aside.
    fn least(&self) -> f32 {
        let rows: f32 = self.rows.iter().map(|r| self.row_least(r)).sum();
        ROWS_TOP + self.aboves() + rows + AXIS_HEIGHT
    }

    /// Room over the analog row where it isn't the first.
    fn aboves(&self) -> f32 {
        self.rows.iter().skip(1).filter(|r| !r.digital).count() as f32 * ANALOG_ABOVE
    }

    /// The rows over `plot`, split evenly, each at least its least.
    fn lay(&self, plot: Rect) -> Vec<Laid> {
        let n = self.rows.len().max(1) as f32;
        let per = (plot.height() - ROWS_TOP - self.aboves()) / n;
        let mut top = plot.top() + ROWS_TOP;
        let mut out = Vec::with_capacity(self.rows.len());
        for (i, r) in self.rows.iter().enumerate() {
            if i > 0 && !r.digital {
                top += ANALOG_ABOVE;
            }
            let height = per.max(self.row_least(r));
            out.push(Laid { top, height });
            top += height;
        }
        out
    }
}

/// Whether `folding` is of `ask`: the fold shown is the one asked for.
fn fold_is(folding: &Folding, ask: &FoldAsk) -> bool {
    (folding.image.as_ref()).is_some_and(|i| Some(&i.grid) == ask.grid.as_ref())
}

/// The grid the fold counts into: `window` in ticks, a column a device pixel across the plot,
/// each row inside its inset from the plot's top, an analog row's traces over `values`; at
/// the largest pixel ratio under `PIXELS_AT_MOST` and the most a texture's side holds, down to 1.
/// And each trace's dash in the grid's pixels. Err, in words, where a texture can't hold the grid
/// even at 1; a grid past `PIXELS_AT_MOST` at 1 is `Fold::new`'s to refuse.
fn grid(
    t: &Table<'_>,
    a: &Areas,
    window: Range<i64>,
    values: &[Option<ValueRange>],
    p: &Palette,
    ui: &Ui,
) -> Result<(Grid, Vec<Vec<f64>>), String> {
    let plot = a.plot;
    let side = ui.ctx().input(|i| i.max_texture_side) as u64;
    let at = |r: f64| {
        let columns = ((f64::from(plot.width()) * r).round() as u64).max(1);
        let rows: Vec<(u64, u64)> = (a.rows.iter())
            .map(|l| {
                let top = ((f64::from(l.top - plot.top() + INSET)) * r).round() as u64;
                let bottom =
                    ((f64::from(l.top + l.height - INSET - plot.top())) * r).round() as u64;
                (top, bottom.saturating_sub(top).max(1))
            })
            .collect();
        (columns, rows)
    };
    let past = |(columns, rows): &(u64, Vec<(u64, u64)>)| {
        *columns > side || rows.iter().any(|&(_, h)| h > side)
    };
    let pixels = |r: f64| {
        let laid = at(r);
        let traces: u64 = (t.traces.iter().filter_map(|t| t.row))
            .map(|k| laid.1.get(k).map_or(0, |&(_, h)| h))
            .sum();
        if past(&laid) {
            u64::MAX
        } else {
            laid.0 * traces
        }
    };
    // Behind a trait object, as LLVM unrolls the ratio's search with `pixels` inlined in each step.
    let ratio = fold_ratio(
        f64::from(ui.pixels_per_point()),
        &pixels as &dyn Fn(f64) -> u64,
        PIXELS_AT_MOST,
    );
    let laid_at = at(ratio);
    if past(&laid_at) {
        let tallest = laid_at.1.iter().map(|&(_, h)| h).max().unwrap_or(0);
        return Err(format!(
            "its grid, {} by {tallest} pixels, is past the {side} a side a texture holds",
            laid_at.0
        ));
    }
    let (columns, rows) = laid_at;
    let grids = (t.rows.iter().zip(rows))
        .map(|(row, (top, height))| {
            let values = match row.digital {
                true => vec![],
                false => (row.traces.iter())
                    .map(|&k| values.get(k).copied().flatten())
                    .collect(),
            };
            RowGrid::new(top as u32, height as u32, values)
        })
        .collect();
    let dashes = (t.traces.iter())
        .map(|t| lengths(&t.look.1, |w| w * f64::from(p.line_weight) * ratio))
        .collect();
    Ok((Grid::new(window, columns as u32, grids), dashes))
}

/// `dash`'s lengths, each as `px` gives it; none for a solid line.
fn lengths(dash: &Dash, px: impl Fn(f64) -> f64) -> Vec<f64> {
    match dash {
        Dash::Pattern(d) => d.iter().map(|&w| px(w)).collect(),
        _ => Vec::new(),
    }
}

/// The time axis under the plot, from the anchor: its rule and each tick's mark and label.
fn draw_axis(
    painter: &egui::Painter,
    p: &Palette,
    &Areas { plot, axis, .. }: &Areas,
    window: Range<i64>,
    timebase: Ratio,
) {
    let measure = |s: &str| {
        painter
            .layout_no_wrap(s.to_owned(), p.figures.clone(), p.ink_2)
            .size()
            .x
    };
    let ticks = time_axis(
        window.start as f64,
        window.end as f64,
        f64::from(plot.width()),
        timebase,
        measure,
        AXIS_GAP,
    );
    painter.line_segment(
        [axis.left_top(), axis.right_top()],
        Stroke::new(1.0, p.hair),
    );
    for t in &ticks.ticks {
        let x = plot.left() + t.x as f32;
        painter.line_segment(
            [pos2(x, axis.top()), pos2(x, axis.top() + 4.0)],
            Stroke::new(1.0, p.ink_2),
        );
        painter.text(
            pos2(x, axis.top() + 5.0),
            Align2::CENTER_TOP,
            &t.label,
            p.figures.clone(),
            p.ink_2,
        );
    }
}

/// A key line's words in the labels' font, its counts, digits grouped by commas, in the
/// figures'.
pub(crate) fn key_job(words: &str, p: &Palette) -> LayoutJob {
    let format = |font: &egui::FontId| TextFormat {
        valign: egui::Align::Center,
        ..TextFormat::simple(font.clone(), p.ink_2)
    };
    let mut job = LayoutJob::default();
    let bytes = words.as_bytes();
    let figure = |i: usize| {
        let digit = |j: Option<usize>| j.and_then(|j| bytes.get(j)).is_some_and(u8::is_ascii_digit);
        digit(Some(i)) || (bytes[i] == b',' && digit(i.checked_sub(1)) && digit(Some(i + 1)))
    };
    let mut from = 0;
    while from < bytes.len() {
        let kind = figure(from);
        let to = (from..bytes.len())
            .find(|&i| figure(i) != kind)
            .unwrap_or(bytes.len());
        let font = if kind { &p.figures } else { &p.labels };
        job.append(&words[from..to], 0.0, format(font));
        from = to;
    }
    job
}

/// The key under the axis, a line each from the plot's left: where its anchor folded any, a
/// swatch for each of its traces shading from one occurrence to all of them, cut by its dash,
/// then its words.
fn draw_key(
    painter: &egui::Painter,
    p: &Palette,
    rect: Rect,
    lines: &[KeyLine],
    t: Option<&Table<'_>>,
) {
    let (label_row, _) = p.line_heights(painter.ctx());
    for (n, line) in lines.iter().enumerate() {
        let middle = rect.top() + KEY_PAD + (n as f32 + 0.5) * label_row;
        let mut x = rect.left();
        if let Some(t) = t.filter(|_| line.folded > 0) {
            for &k in &line.traces {
                swatch(painter, p, x, middle, line.folded, &t.traces[k].look);
                x += KEY_SWATCH + SWATCH_GAP;
            }
        }
        let job = key_job(&line.words, p);
        let galley = painter.layout_job(job);
        painter.galley(pos2(x, middle - galley.size().y / 2.0), galley, p.ink_2);
    }
}

/// A key's swatch from (`x`, the line's middle): each device-pixel column shaded as a pixel a share
/// of `folded` occurrences passed through, from one at its left to all at its right, cut by the
/// trace's dash, in its colour.
fn swatch(
    painter: &egui::Painter,
    p: &Palette,
    x: f32,
    middle: f32,
    folded: u64,
    look: &(Color32, Dash),
) {
    let ppp = painter.ctx().pixels_per_point();
    let width = (KEY_SWATCH * ppp).round().max(1.0) as usize;
    let dash = lengths(&look.1, |w| w * f64::from(p.line_weight * ppp));
    let kept = dash_columns(width, &dash);
    let top = middle - SWATCH_HEIGHT / 2.0;
    for (c, keep) in kept.into_iter().enumerate() {
        if !keep {
            continue;
        }
        let at = c as f64 / (width.saturating_sub(1).max(1)) as f64;
        let count = (folded as f64)
            .powf(at)
            .round()
            .clamp(1.0, f64::from(u32::MAX)) as u32;
        let alpha = shade(count, folded);
        let left = x + c as f32 / ppp;
        let r = Rect::from_min_size(pos2(left, top), vec2(1.0 / ppp, SWATCH_HEIGHT));
        painter.rect_filled(r, 0.0, look.0.gamma_multiply(f32::from(alpha) / 255.0));
    }
}
