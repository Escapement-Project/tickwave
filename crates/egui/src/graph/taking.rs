//! A graph whose rows are the table of what is taken of a recording that isn't saved
//! (`Graph::taking`): the rooms where a host stands its fields, the bands that drag a group, and the
//! rows of what isn't taken, drawn pale.

use egui::{Color32, Mesh, Rangef, Shape};

use super::column::Named;
use super::*;
use crate::cells::{self, FIELD, ROOM_AT, RowSays};

/// A group's head band at its least, as tall as a host's fields with room above and below.
const BAND: f32 = 32.0;
/// The least height of a digital row there.
pub(super) const TAKEN_LANE: f32 = 34.0;
/// Between the words under an analog row's fields and its edge: the handle, with the ring round it.
const OFF_EDGE: f32 = 5.0;
/// Between a row's room and the plot.
const ROOM_END: f32 = 8.0;
/// How far the dots of a band are apart, how large each is, and how opaque, at rest and lit.
const DOTS: f32 = 5.0;
const DOT: f32 = 1.4;
const DOTTED: [f32; 2] = [0.45, 0.8];

/// What a host takes of a recording that isn't saved (`Graph::taking`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Taking<'a> {
    /// The channels taken: the rows of the others are drawn pale, and what is kept is what these keep.
    pub channels: &'a [usize],
    /// What the rows say, and how far the host's fields go right from where their room starts
    /// (`Rooms::rows`), over which a digital row says nothing.
    pub says: &'a [RowSays],
    pub fields: f32,
    /// The channel whose ends are dragged in its own row.
    pub cut: Option<usize>,
    /// The group that the reader asked in this frame to have held, or where it is held, let go of
    /// (`ShapeState::hold`): at the edge it shares with another group's nearest the middle of the
    /// window, else at that middle.
    pub hold: Option<usize>,
    /// How tall a group's head band is, where the host has more there than a line of fields.
    pub band: f32,
    /// Whether the press under way began on what the host draws over a group's band. The band is dragged
    /// by it only once it is no click.
    pub pressed: bool,
}

/// Where a host stands its fields by a graph's rows (`Graph::taking`).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Rooms {
    /// What shows of the rows and their names: what lies in a room draws and takes the pointer only
    /// there.
    pub shows: Rect,
    /// Each channel's in the names' column, right of its grip and as tall as a field, in the rows'
    /// order. An analog row's scale has its figures over and under it; one with the levels of a digital
    /// channel (`Graph::two_levels`) ends before their flags.
    pub rows: Vec<(usize, Rect)>,
    /// Each group's, from the top.
    pub heads: Vec<HeadRoom>,
    /// Over the names, beside the time axis, as far as what says when they read.
    pub over: Rect,
}

impl Rooms {
    /// The `rows` out of sight, by their places, that a host lays out too for Tab to go on to: the
    /// first, the last, and the ones beside those that show.
    pub fn beyond_sight(&self) -> Vec<usize> {
        let shows = |&(_, room): &(usize, Rect)| self.shows.intersects(room);
        cells::beyond_sight(self.rows.iter().map(shows).enumerate())
    }
}

/// The head band of a group of channels, where a host stands the group's name.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct HeadRoom {
    /// The group, by its place in the host's `ShapeState`.
    pub group: usize,
    /// Across the names and the plot.
    pub rect: Rect,
    /// The grip that drags the group: the part of the band beside the plot. It takes a drag from
    /// under anything of the host's there that takes clicks alone.
    pub grip: egui::Id,
}

impl<'a> Graph<'a> {
    /// Makes the rows of `shaping` the table of what a host takes of a recording that isn't saved. The
    /// graph is arranged as `names_column` has it, and leaves the channels' names, the groups' and the
    /// room over the names to the host, which stands its own in `Shown::rooms`. A channel that
    /// isn't in `Taking::channels` is drawn pale. A row has bars at its ends only where
    /// `Taking::cut` says, and the whole band over a group's rows is its grip, with room for the
    /// host's fields; a group none of whose channels the graph shows keeps its band.
    pub fn taking(mut self, taking: Taking<'a>) -> Self {
        self.column.get_or_insert_default();
        self.taking = Some(taking);
        self
    }

    /// What an analog row's words need of its height: a line `line` tall over the host's fields and
    /// one under them.
    pub(super) fn words(&self, line: f32) -> f32 {
        (self.taking).map_or(0.0, |_| FIELD + 2.0 * (line + OFF_EDGE))
    }

    /// How tall a group's head band is.
    pub(super) fn band(&self) -> f32 {
        self.taking.map_or(HEAD, |t| t.band.max(BAND))
    }

    /// What is taken, where the rows are the table of it: a picture of them isn't (`Graph::grips`).
    pub(super) fn table(&self) -> Option<Taking<'a>> {
        self.taking.filter(|_| self.grips)
    }

    /// Whether channel `c`'s row has bars at the ends of what it keeps.
    pub(super) fn barred(&self, c: usize) -> bool {
        self.taking.is_none_or(|t| self.grips && t.cut == Some(c))
    }

    /// `heads`, by the row each goes over, with those of the groups that have no row: over the
    /// next group's, or under the last row, `rows` rows down.
    pub(super) fn with_empty(&self, heads: &mut Vec<(usize, usize)>, rows: usize) {
        let Some(shape) = self.shape.as_deref().filter(|_| self.taking.is_some()) else {
            return;
        };
        for g in 0..shape.groups().len() {
            if heads.iter().any(|&(_, of)| of == g) {
                continue;
            }
            let next = heads.iter().position(|&(_, of)| of > g);
            let place = next.map_or(rows, |k| heads[k].0);
            heads.insert(next.unwrap_or(heads.len()), (place, g));
        }
    }

    /// The rows of a picture, laid by `lay` from the row's top it is given: `was` as the window has
    /// them, `seen` of which shows, but closed up over those that aren't taken. These lie under the
    /// others, past the foot, and `plan` has them no more. The first that shows in the window is the
    /// picture's first. Also gives the foot.
    pub(super) fn only_taken(
        &self,
        (plan, heights): (&mut Plan, &mut [f32]),
        was: RowRects,
        seen: Rangef,
        lay: impl Fn(f32, &Plan, &[f32]) -> RowRects,
    ) -> (RowRects, Option<f32>) {
        let Some(taking) = self.taking.filter(|_| !self.grips) else {
            return (was, None);
        };
        let traces: Vec<usize> = self.trace_channels().collect();
        let takes = |c: usize| taking.channels.contains(&c);
        let taken = |r: Row| match r {
            Row::Trace(i) => match plan.overlaid.iter().find(|o| o.traces[0].0 == i) {
                Some(o) => o.traces.iter().any(|&(t, _)| takes(traces[t])),
                None => takes(traces[i]),
            },
            Row::Lane(k) | Row::Under(k) => takes(self.lanes[k]),
            Row::Held(_) => true,
            Row::Made(_) => false,
        };
        let mut places: Vec<usize> = (0..plan.order.len()).collect();
        places.sort_by_key(|&k| !taken(plan.order[k]));
        let count = plan.order.iter().filter(|&&r| taken(r)).count();
        let tall: Vec<f32> = places.iter().map(|&k| heights[k]).collect();
        heights.copy_from_slice(&tall);
        plan.heights.sized = places.iter().map(|&k| plan.heights.sized[k]).collect();
        plan.order = places.iter().map(|&k| plan.order[k]).collect();
        plan.heads = self.headed(&plan.order[..count], &traces);
        let at_top = lay(0.0, plan, heights);
        let band = |place| plan.heads.iter().any(|h| h.0 == place);
        let over = |place| if band(place) { self.band() } else { 0.0 };
        let from = plan.order[..count]
            .iter()
            .enumerate()
            .find_map(|(place, &r)| {
                let (now, then) = (at_top.row(r).top(), was.row(r));
                // Cut by the top as the window has it, or else whole.
                let top = then.top().min(seen.min + over(place));
                (then.bottom() > seen.min).then_some(top - now)
            });
        let tall = heights[..count].iter().sum::<f32>() + self.band() * plan.heads.len() as f32;
        let last = seen.max - tall;
        let from = from.map_or(last, |from| from.max(last)).min(seen.min);
        let rows = lay(from, plan, heights);
        plan.order.truncate(count);
        plan.heights.sized.truncate(count);
        (rows, Some(from + tall))
    }

    /// Where the host's own stands, as the frame drew the names and `flags` (`draw::Frame::flags`).
    pub(super) fn rooms(
        &self,
        id: egui::Id,
        layout: &Layout,
        named: &Named,
        flags: Option<(usize, f32)>,
    ) -> Option<Rooms> {
        self.table()?;
        let placed = layout.column.as_ref()?;
        let across = |inset: f32| {
            let left = layout.gutter.left() + ROOM_AT + inset;
            Rangef::new(left, layout.gutter.right() - ROOM_END)
        };
        let rows = (layout.order.iter().zip(&named.lines)).enumerate();
        let rows = rows.filter_map(|(place, (&r, &y))| {
            let channel = match r {
                Row::Trace(i) => self.trace_channels().nth(i)?,
                Row::Lane(k) => self.lanes[k],
                Row::Held(_) | Row::Under(_) | Row::Made(_) => return None,
            };
            let half = FIELD.min(layout.row(r).height()) / 2.0;
            let down = Rangef::new(y - half, y + half);
            let mut across = across(placed.insets[place]);
            if let Some((_, left)) = flags.filter(|flags| r == Row::Trace(flags.0)) {
                across.max = across.max.min(left - ROOM_END);
            }
            Some((channel, Rect::from_x_y_ranges(across, down)))
        });
        let heads = shaping::first_heads(layout).into_iter();
        let mut over = across(0.0);
        over.max = over
            .max
            .min(named.when.map_or(f32::INFINITY, |x| x - ROOM_END));
        Some(Rooms {
            shows: layout.rows(),
            rows: rows.collect(),
            heads: heads
                .map(|h| HeadRoom {
                    group: h.group,
                    rect: h.rect,
                    grip: shaping::head_id(id, h.group),
                })
                .collect(),
            over: Rect::from_x_y_ranges(over, layout.axis.y_range()),
        })
    }

    /// Each channel shown that isn't taken.
    pub(super) fn left_out(&self) -> Vec<usize> {
        let Some(taking) = self.taking else {
            return Vec::new();
        };
        let shown = self.trace_channels().chain(self.lanes.iter().copied());
        shown.filter(|c| !taking.channels.contains(c)).collect()
    }

    /// The groups' bands, each a hairline over it and one under, dotted between them where it can be
    /// dragged: more where the pointer is on it. A picture has the groups' names there (`paint_heads`).
    pub(super) fn paint_bands(&self, ui: &Ui, layout: &Layout, bands: &[(Rect, bool, bool)]) {
        if !self.grips {
            return;
        }
        let p = self.palette;
        let clip = layout.rows().intersect(ui.clip_rect());
        let painter = ui.painter().with_clip_rect(clip);
        for &(band, lit, ring) in bands {
            for y in [band.top() + 0.5, band.bottom() - 0.5] {
                painter.hline(band.x_range(), y, Stroke::new(1.0, p.hair));
            }
            if band.intersects(clip) {
                let ink = p.ink_2.gamma_multiply(DOTTED[usize::from(lit)]);
                painter.add(Shape::mesh(dotted(band.shrink2(vec2(0.0, 2.0)), ink)));
            }
            if ring {
                let at = band.shrink(1.5);
                painter.rect_stroke(at, 4.0, Stroke::new(1.5, p.ink), StrokeKind::Inside);
            }
        }
    }
}

/// Dots over `band`.
fn dotted(band: Rect, ink: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    let along = |room: f32| (0..(room / DOTS) as usize).map(|k| (k as f32 + 0.5) * DOTS);
    for y in along(band.height()) {
        for x in along(band.width()) {
            let at = band.min + vec2(x, y);
            mesh.add_colored_rect(Rect::from_center_size(at, Vec2::splat(DOT)), ink);
        }
    }
    mesh
}
