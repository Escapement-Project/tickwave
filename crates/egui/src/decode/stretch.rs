//! A stretch of its own in small, as a card's moment and an article's figure have one: a wire in the pens
//! of whoever drives it, and a row of a decoder.

use std::ops::Range;

use egui::{Rect, Sense, Shape, Ui};
use escapement_tickwave_decode::{Id, Schema};
use escapement_tickwave_present::decoding::{Running, Source};
use escapement_tickwave_present::{Labels, Reach};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::roles::{Driven, stretches_by_place};
use escapement_tickwave_view::{Answer, Paint};

use super::about::Held;
use crate::draw::Pen;
use crate::graph::Shown;
use crate::palette::Palette;
use crate::track::{Places, Track};

pub(crate) struct Stretch<'a> {
    pub at: &'a Range<i64>,
    pub timebase: Ratio,
    pub p: &'a Palette,
}

/// What a row is drawn of: what was kept of it, or all that the decode has of a lane.
pub(crate) enum Drawn<'a> {
    Held(&'a Held),
    Decoded(&'a Running, usize, Source<'a>),
}

/// Who drove a wire when, by name, as `paint` has it of a decoder with the roles of `schema`.
pub(crate) fn drove<'a>(
    schema: &'a Schema,
    paint: &'a [Driven],
) -> impl Iterator<Item = (&'a Range<i64>, &'a str)> {
    paint.iter().filter_map(|d| {
        let role = schema.roles.get(usize::from(d.role))?;
        Some((&d.span, &**role))
    })
}

/// The same of the wire `channel`, as the sidecar's notes in `answer` paint it.
pub(crate) fn noted<'a>(
    answer: &'a Answer,
    channel: &'a str,
) -> impl Iterator<Item = (&'a Range<i64>, &'a str)> {
    let on = move |p: &&Paint| p.channels.is_empty() || p.channels.iter().any(|c| c == channel);
    (answer.markers.paints.iter())
        .filter(on)
        .map(|p| (&p.span, &*p.role))
}

impl Stretch<'_> {
    /// `rect` cut where who drives its wire changes, each part in the pen that `pen` has for them, and
    /// in `plain` where nobody does: who `drives` when, a later one over those before it.
    pub fn cut<'d>(
        &self,
        ui: &Ui,
        rect: Rect,
        (plain, pen): (&Pen, impl Fn(&str) -> Option<Pen>),
        drives: impl Iterator<Item = (&'d Range<i64>, &'d str)>,
    ) -> Vec<(Rect, Pen)> {
        let mut pens: Vec<(&str, Pen)> = Vec::new();
        let ppp = ui.ctx().pixels_per_point();
        let w = self.at;
        let per = f64::from(rect.width() * ppp) / (w.end - w.start).max(1) as f64;
        let column = |t: i64| ((t.saturating_sub(w.start)) as f64 * per).round() as i64;
        let mut spans: Vec<(i64, i64, usize)> = Vec::new();
        for (span, role) in drives {
            let at = pens.iter().position(|(name, _)| *name == role).or_else(|| {
                pens.push((role, pen(role)?));
                Some(pens.len() - 1)
            });
            spans.extend(at.map(|at| (column(span.start), column(span.end), at)));
        }
        let all = (rect.width() * ppp).round() as i64;
        let mut cut: Vec<(Rect, Pen)> = Vec::new();
        for s in stretches_by_place(&spans, 0, all) {
            let pen = s.role.map_or(plain, |r| &pens[r].1).clone();
            let x = |px: i64| rect.left() + px as f32 / ppp;
            match cut.last_mut() {
                // Neighbours in one pen are one, so no edge shows where nothing changes.
                Some((last, was)) if *was == pen => last.max.x = x(s.px1),
                _ => cut.push((
                    Rect::from_x_y_ranges(x(s.px0)..=x(s.px1), rect.y_range()),
                    pen,
                )),
            }
        }
        if cut.is_empty() {
            cut.push((rect, plain.clone()));
        }
        cut
    }

    /// The row of the decoder called `name` in `rect`, its lanes at `places`, as its own row on the plot
    /// draws it; `selected` lit in it.
    pub fn row(
        &self,
        ui: &Ui,
        (rect, places): (Rect, &Places),
        (name, schema, labels): (&str, &Schema, &Labels),
        drawn: &Drawn<'_>,
        selected: Option<Id>,
    ) -> Vec<Shape> {
        let shown = Shown::new(self.at.clone(), rect.left()..rect.right());
        // Nothing of it answers to the pointer: what holds it does.
        let nowhere = ui.unique_id().with("no part of a stretch");
        let nowhere = ui.interact(Rect::NOTHING, nowhere, Sense::hover());
        let draw = |track: Track<'_>| {
            let track = track.timebase(self.timebase).selected(selected);
            track.draw(ui, rect, places, &nowhere).0
        };
        let p = self.p;
        let of =
            |items, density, map| Track::new(&shown, name, schema, items, density, labels, p, map);
        match drawn {
            Drawn::Held(held) => {
                // Where all of them are summaries, no width is crowded by less.
                let summaries = Some((&held.items, Reach::of(held.items.values())));
                let track = of(&held.items, &held.density, held.map);
                let track = track.settled(held.settled).lost(&held.lost);
                let track = track.summaries(summaries).said(&held.lines);
                draw(track.wrong(Some(&held.wrong)).errs(&|i| held.is_error(i)))
            }
            Drawn::Decoded(r, k, src) => {
                let summaries = r.summaries_drawn(*k).map(|(s, reach)| (s.items(), reach));
                draw(
                    of(src.items, src.density, r.lanes[*k].map)
                        .settled(src.settled)
                        .lost(src.lost)
                        .provisional(src.provisional)
                        .summaries(summaries)
                        .to_counts(src.to_counts),
                )
            }
        }
    }
}
