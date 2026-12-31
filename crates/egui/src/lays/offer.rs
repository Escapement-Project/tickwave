//! The entry of a host's menu that lays every one of what the reader points at over the others
//! (`Lays::entry`), with a small picture of the view it goes to.

use std::ops::Range;

use egui::{Atom, Button, IdSalt, Rect, Response, Role, Ui, Vec2, WidgetInfo, pos2, vec2};
use escapement_tickwave_present::persistence::{Anchor, By, USUAL_OF, Usual, Views};
use escapement_tickwave_view::format::annotations::persistence::Edge;
use escapement_tickwave_words::tr;

use super::pictures::Pictures;
use super::{Lays, Measuring, measured, part_of};
use crate::viewer::{Alone, Seek, Viewer, insist};

/// The picture, which has the view's first rows, `ROWS` at most and `APART` from each other; and
/// how tall the entry is about it.
const PICTURE: Vec2 = vec2(92.0, 38.0);
const ROWS: usize = 2;
const APART: f32 = 6.0;
const TALL: f32 = 50.0;

/// What the entry last drawn is of.
#[derive(Default)]
pub(super) struct Offer {
    of: Option<(Anchor, Option<Range<i64>>)>,
    /// The frame it was drawn in: one after a gap is of a menu opened anew.
    frame: u64,
    /// The view a press would open, alone.
    views: Views,
    measuring: Option<Measuring>,
    pictures: Pictures,
    near: Option<Near>,
}

#[cfg(test)]
impl Offer {
    pub(super) fn pictured(&self) -> usize {
        self.pictures.len()
    }
}

/// The edge nearest a tick of a channel, as a thread finds it.
struct Near {
    of: (String, i64),
    finding: Option<Alone<Edge>>,
    edge: Edge,
}

impl Lays {
    /// What a view of `channel` is taken at for a reader who points at `tick`: its falls where the
    /// edge nearest there is one, else its rises. Its rises too until that edge is found, a frame or
    /// two later.
    pub fn near(&mut self, viewer: &Viewer, channel: &str, tick: Option<i64>) -> Anchor {
        let edge = tick.map_or(Edge::Rise, |tick| self.edge_near(viewer, channel, tick));
        Anchor::Edge {
            channel: channel.to_owned(),
            edge,
        }
    }

    fn edge_near(&mut self, viewer: &Viewer, channel: &str, tick: i64) -> Edge {
        let is = |near: &Near| near.of.0 == channel && near.of.1 == tick;
        if !self.offer.near.as_ref().is_some_and(is) {
            let facts = viewer.facts();
            let place = facts.channels.iter().position(|c| c.name == channel);
            self.offer.near = Some(Near {
                of: (channel.to_owned(), tick),
                finding: place.map(|c| nearest(viewer, c, tick)),
                edge: Edge::Rise,
            });
        }
        let Some(near) = &mut self.offer.near else {
            return Edge::Rise;
        };
        if let Some(finding) = &near.finding {
            let (found, ended) = finding.take();
            near.edge = found.into_iter().next().unwrap_or(near.edge);
            if ended {
                near.finding = None;
            }
        }
        near.edge
    }

    /// `entry`, where `items` are those on screen of the kind `at` is.
    pub(crate) fn entry_over(
        &mut self,
        ui: &mut Ui,
        viewer: &Viewer,
        items: &[(i64, i64)],
        at: &Anchor,
        within: Option<Range<i64>>,
    ) -> Response {
        self.pictured_offer(ui, viewer, items, (at, &within));
        let every = self.every(at, By::Shown);
        let id = IdSalt::new("a view's picture");
        let words = tr!("Lay {every}\nover the others", every);
        let button = Button::new((Atom::custom(id, PICTURE), words));
        let button = button.min_size(vec2(0.0, TALL)).atom_ui(ui);
        if let Some(rect) = button.rect(id) {
            self.draw_offer(ui, rect);
        }
        let r = button.response;
        let says = || {
            tr!(
                "Lay {every} over the others",
                every = self.every(at, By::Whole)
            )
        };
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, says()));
        if r.clicked() {
            self.lay(at, within);
        }
        r
    }

    /// Has the pictures made of the view that a press would open, once its window is known.
    fn pictured_offer(
        &mut self,
        ui: &Ui,
        viewer: &Viewer,
        items: &[(i64, i64)],
        (at, within): (&Anchor, &Option<Range<i64>>),
    ) {
        let frame = ui.ctx().cumulative_frame_nr();
        let same = |(was, over): &(Anchor, Option<Range<i64>>)| was == at && over == within;
        let anew = frame > self.offer.frame + 1 || !self.offer.of.as_ref().is_some_and(same);
        self.offer.frame = frame;
        if anew {
            self.offer.views = Views::default();
            let part = within.as_ref();
            let part = part.and_then(|w| part_of(&(0..self.length), w));
            self.offer.views.lay(&self.holds, at, part);
            self.offer.of = Some((at.clone(), within.clone()));
            self.offer.measuring = None;
        }
        let length = viewer.facts().length;
        if self.offer.views.shown().is_some_and(|v| v.waits()) {
            let first = |spans: &[(i64, i64)]| {
                (!spans.is_empty()).then(|| Usual::of(&spans[..spans.len().min(USUAL_OF)], length))
            };
            let usual = match at {
                Anchor::Edge { channel, edge } => {
                    measured(&mut self.offer.measuring, viewer, (channel, *edge), length)
                }
                Anchor::Kind { kind } => self.spans.get(kind).and_then(|spans| first(spans)),
                _ => first(items),
            };
            if let Some(usual) = usual {
                self.offer.views.measured(usual);
            }
        }
        let Some(view) = self.offer.views.shown().filter(|v| !v.waits()) else {
            return;
        };
        let table = view.table.clone();
        let rows = table.traces.iter().take(ROWS);
        let rows: Vec<String> = rows.map(|t| t.channel.clone()).collect();
        let ppp = ui.ctx().pixels_per_point();
        let size = [PICTURE.x, row_tall(rows.len())].map(|n| (n * ppp).round() as u32);
        let mut pictures = std::mem::take(&mut self.offer.pictures);
        self.picture(&mut pictures, viewer, (&table, items), rows, size);
        self.offer.pictures = pictures;
    }

    /// The rows of the view that a press would open, in `rect`, as far as they are made.
    fn draw_offer(&mut self, ui: &Ui, rect: Rect) {
        let Some(view) = self.offer.views.shown() else {
            return;
        };
        let rows = view.table.traces.iter().take(ROWS).map(|t| &t.channel);
        let rows: Vec<String> = rows.cloned().collect();
        let tall = row_tall(rows.len());
        let ink = ui.visuals().text_color();
        let drawn = self.offer.pictures.drawn(ui.ctx());
        for (k, row) in rows.iter().enumerate() {
            let Some(picture) = drawn.get(row) else {
                continue;
            };
            let top = rect.top() + k as f32 * (tall + APART);
            let at = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), tall));
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(picture.id(), at, whole, ink);
        }
    }
}

/// How tall each of `n` rows of the picture is.
fn row_tall(n: usize) -> f32 {
    let n = n.max(1) as f32;
    (PICTURE.y - APART * (n - 1.0)) / n
}

/// Finds whether channel `c`'s edge nearest `tick` rises or falls.
fn nearest(viewer: &Viewer, c: usize, tick: i64) -> Alone<Edge> {
    let seek = Seek::Near {
        channels: vec![c],
        range: i64::MIN..i64::MAX,
        origin: tick,
        at: 0.0,
    };
    viewer.alone(move |rec, cancel, give| {
        let before = insist(cancel, &|_| {}, || {
            let found = seek.find(rec, cancel)?;
            found
                .map(|(at, _)| rec.edges(c, at, at + 1, cancel))
                .transpose()
        });
        if let Ok(Some((high, _))) = before {
            give(if high { Edge::Fall } else { Edge::Rise });
        }
    })
}
