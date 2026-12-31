//! Going to where one of the table's figures is: the plot shows the sample or the period, lit, and
//! its channel's row. A second press goes back.

use std::ops::Range;
use std::sync::Arc;

use egui::Painter;
use escapement_tickwave_present::figures;

use super::On;
use super::cells::Goes;
use super::read::first_at;
use crate::graph::Shown;
use crate::palette::Palette;
use crate::shelf::figured::within;
use crate::shelf::{Did, Sees};
use crate::viewer::{Alone, insist};

/// The least width of what is lit on the plot.
const LIT: f32 = 3.0;

/// The figure pressed: its channel, and which of its row's.
type Figure = (usize, Goes);

#[derive(Default)]
pub(super) struct Going {
    seen: Option<Seen>,
    /// The figure whose place is still looked for.
    sought: Option<(Figure, Alone<i64>)>,
}

/// The place gone to.
struct Seen {
    figure: Figure,
    at: Range<i64>,
    /// The window it was gone from, and the one the plot came to: None until it is drawn.
    from: Range<i64>,
    to: Option<Range<i64>>,
    asked: bool,
}

/// Where a figure is: known, or among the samples of a stretch.
pub(super) enum Place {
    At(Range<i64>),
    First(Range<i64>, f64),
}

/// The window that shows `at`, gone to from `window`: a period with a quarter of it on either side,
/// and a sample, which has no width to show it by, in the middle of one as wide as there was.
pub(in crate::shelf) fn around(at: &Range<i64>, window: &Range<i64>) -> Range<i64> {
    let long = window.end - window.start;
    if at.is_empty() {
        let start = at.start.saturating_sub(long / 2);
        return start..start.saturating_add(long);
    }
    let pad = ((at.end - at.start) / 4).max(1);
    at.start.saturating_sub(pad)..at.end.saturating_add(pad)
}

impl Going {
    pub fn is_at(&self, figure: Figure) -> bool {
        self.seen.as_ref().is_some_and(|s| s.figure == figure)
    }

    pub fn let_go(&mut self) {
        *self = Self::default();
    }

    /// Goes to `figure`, or where it is gone to, back. Pressed again while its place is looked for,
    /// it goes nowhere.
    pub fn press(&mut self, figure: Figure, place: Option<Place>, on: &On<'_>, did: &mut Did) {
        if self.sought.take().is_some_and(|(was, _)| was == figure) {
            return;
        }
        if let Some(seen) = self.seen.take_if(|seen| seen.figure == figure) {
            let stands = seen.to.as_ref() == Some(&on.shown.target);
            did.sees = Some(Sees {
                window: stands.then_some(seen.from),
                back: true,
                ..Sees::default()
            });
            return;
        }
        match place {
            Some(Place::At(at)) => self.see(figure, at, on, did),
            Some(Place::First(span, value)) => {
                let (channel, goes) = figure;
                let shape = Arc::<[_]>::from(on.shape);
                let alone = on.viewer.alone(move |recording, cancel, give| {
                    let found = insist(cancel, &|_| {}, || {
                        let over = within(&span, &figures::kept(recording, &shape, channel)?);
                        first_at(recording, channel, (&over, value, goes), cancel)
                    });
                    found.ok().flatten().into_iter().for_each(give);
                });
                self.sought = Some((figure, alone));
            }
            None => {}
        }
    }

    fn see(&mut self, figure: Figure, at: Range<i64>, on: &On<'_>, did: &mut Did) {
        let from = on.shown.target.clone();
        did.sees = Some(Sees {
            channel: Some(figure.0),
            window: Some(around(&at, &from)),
            back: false,
        });
        // From one place to the next, a press goes back to where the first was gone from.
        let from = match self.seen.take() {
            Some(seen) if seen.to.as_ref() == Some(&from) => seen.from,
            _ => from,
        };
        self.seen = Some(Seen {
            figure,
            at,
            from,
            to: None,
            asked: true,
        });
    }

    /// Takes in what was found, and the window the plot came to.
    pub fn follow(&mut self, on: &On<'_>, did: &mut Did) {
        if let Some(seen) = &mut self.seen
            && !std::mem::take(&mut seen.asked)
            && seen.to.is_none()
        {
            seen.to = Some(on.shown.target.clone());
        }
        let Some((figure, (found, ended))) = (self.sought.as_ref()).map(|(f, a)| (*f, a.take()))
        else {
            return;
        };
        if let Some(&at) = found.first() {
            self.sought = None;
            self.see(figure, at..at, on, did);
        } else if ended {
            self.sought = None;
        }
    }

    /// Lights the place gone to over the plot.
    pub fn light(&self, painter: &Painter, shown: &Shown, p: &Palette) {
        if let Some(seen) = &self.seen {
            light(&seen.at, painter, shown, p);
        }
    }
}

/// Lights `at` over the plot, as wide as can be seen.
pub(in crate::shelf) fn light(at: &Range<i64>, painter: &Painter, shown: &Shown, p: &Palette) {
    let (w, plot) = (&shown.window, &shown.plot);
    let per = f64::from(plot.end - plot.start) / (w.end - w.start).max(1) as f64;
    let x = |t: i64| plot.start + (t.saturating_sub(w.start) as f64 * per) as f32;
    let (from, to) = (x(at.start), x(at.end));
    let more = ((LIT - (to - from)) / 2.0).max(0.0);
    let (from, to) = (from - more, to + more);
    if to < plot.start || from > plot.end {
        return;
    }
    let across = from.max(plot.start)..=to.min(plot.end);
    let rect = egui::Rect::from_x_y_ranges(across, shown.ground.y_range());
    painter.rect_filled(rect, 0.0, p.wash);
}
