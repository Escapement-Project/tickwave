use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{Align2, Rect, Stroke, Ui, pos2, vec2};
use escapement_tickwave_view::probe::find_edge;
use escapement_tickwave_view::{Error, Recording};

use crate::graph::{Layout, View};
use crate::{Palette, Viewer};

const SNAP_REACH: f32 = 6.0;

/// Two marks in recording ticks, placed A, B, then a new A.
#[derive(Default)]
pub struct Cursors {
    marks: [Option<Mark>; 2],
}

struct Mark {
    tick: i64,
    pending: Option<PendingSnap>,
}

impl Cursors {
    /// The two positions, including any placement awaiting its edge search.
    pub fn ticks(&self) -> [Option<i64>; 2] {
        self.marks.each_ref().map(|m| m.as_ref().map(|m| m.tick))
    }

    /// Positions whose edge search, if any, has finished.
    pub fn resolved_ticks(&self) -> [Option<i64>; 2] {
        self.marks
            .each_ref()
            .map(|m| m.as_ref().filter(|m| m.pending.is_none()).map(|m| m.tick))
    }

    pub fn clear(&mut self) {
        self.marks = [None, None];
    }

    pub(crate) fn span(&self) -> Option<Range<i64>> {
        let [a, b] = self.resolved_ticks();
        a.zip(b)
            .and_then(|(a, b)| (a != b).then(|| a.min(b)..a.max(b)))
    }

    /// Places the next mark at `tick`, as a click on the plot does but snapping to no edge: A, then
    /// B, then a new A with B cleared.
    pub fn place_at(&mut self, tick: i64) {
        let i = self.next();
        self.marks[i] = Some(Mark {
            tick,
            pending: None,
        });
    }

    /// Places B at `tick`, keeping A, or A where none is placed.
    pub(crate) fn place_b_at(&mut self, tick: i64) {
        let i = usize::from(self.marks[0].is_some());
        self.marks[i] = Some(Mark {
            tick,
            pending: None,
        });
    }

    /// The mark a placement sets: B after a lone A, else A, the pair cleared.
    fn next(&mut self) -> usize {
        let i = usize::from(self.marks[0].is_some() && self.marks[1].is_none());
        if i == 0 {
            self.clear();
        }
        i
    }

    pub(crate) fn place(&mut self, x: f32, view: &View, lane: Option<usize>, viewer: &Viewer) {
        let i = self.next();
        let offset = |x: f32| f64::from(x - view.left) * view.per;
        let origin = view.window.start;
        let at = offset(x);
        let tick = origin.saturating_add(at.round() as i64);
        let pending = lane.and_then(|channel| {
            let first = origin.saturating_add(offset(x - SNAP_REACH).ceil() as i64);
            let last = origin.saturating_add(offset(x + SNAP_REACH).floor() as i64);
            let range = first.max(origin)..last.min(view.window.end).saturating_add(1);
            (!range.is_empty()).then(|| {
                viewer.snap(
                    i,
                    Snap {
                        channel,
                        range,
                        origin,
                        at,
                    },
                )
            })
        });
        self.marks[i] = Some(Mark { tick, pending });
    }

    /// Apply completed snap results. The graph calls this while it is showing.
    pub fn poll(&mut self) {
        for mark in self.marks.iter_mut().flatten() {
            let Some(pending) = &mark.pending else {
                continue;
            };
            match pending.answer.try_recv() {
                Ok(edge) => {
                    mark.tick = edge.unwrap_or(mark.tick);
                    mark.pending = None;
                }
                Err(TryRecvError::Disconnected) => mark.pending = None,
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    pub(crate) fn paint(&self, ui: &Ui, view: &View, layout: &Layout, p: &Palette) {
        let bounds = Rect::from_min_max(layout.plot.min, layout.axis.max);
        paint_ticks(ui, self.ticks(), view, bounds, layout.axis.top(), p);
    }
}

/// Cursors at `ticks` across `view`, inside `bounds`: each a dashed line from its top to `axis`,
/// the time axis's top, its tag over that end, A's to the left of its line and B's to the right.
pub(crate) fn paint_ticks(
    ui: &Ui,
    ticks: [Option<i64>; 2],
    view: &View,
    bounds: Rect,
    axis: f32,
    p: &Palette,
) {
    let [Some(a), b] = ticks else { return };
    let painter = ui.painter_at(bounds);
    let (left, right) = (Align2::RIGHT_TOP, Align2::LEFT_TOP);
    let tags = match b {
        Some(b) if a == b => [(Some(a), "A/B", left), (None, "", right)],
        Some(b) if b < a => [(Some(b), "B", left), (Some(a), "A", right)],
        _ => [(Some(a), "A", left), (b, "B", right)],
    };
    for (tick, word, align) in tags {
        if let Some(tick) = tick.filter(|t| view.window.start <= *t && *t <= view.window.end) {
            let x = view.left + ((tick - view.window.start) as f64 / view.per) as f32;
            let line = [pos2(x, bounds.top()), pos2(x, axis)];
            painter.line_segment(line, Stroke::new(3.0, p.surface));
            painter.extend(egui::Shape::dashed_line(
                &line,
                Stroke::new(1.0, p.ink),
                5.0,
                3.0,
            ));
            let galley = painter.layout_no_wrap(word.into(), p.figures.clone(), p.ink);
            let tag = align
                .anchor_size(pos2(x, axis), galley.size() + vec2(6.0, 0.0))
                .translate(vec2(0.0, -galley.size().y));
            let tag = tag.translate(vec2(
                tag.left()
                    .min(bounds.right() - tag.width())
                    .max(bounds.left())
                    - tag.left(),
                0.0,
            ));
            painter.rect_filled(tag, 0.0, p.surface);
            painter.galley(tag.min + vec2(3.0, 0.0), galley, p.ink);
        }
    }
}

pub(crate) struct Snap {
    pub channel: usize,
    pub range: Range<i64>,
    pub origin: i64,
    pub at: f64,
}

impl Snap {
    pub(crate) fn find(
        &self,
        recording: &Recording,
        cancel: &AtomicBool,
    ) -> Result<Option<i64>, Error> {
        let split = self
            .origin
            .saturating_add(self.at.ceil() as i64)
            .clamp(self.range.start, self.range.end);
        let before = find_edge(
            recording,
            self.channel,
            self.range.start,
            split,
            false,
            cancel,
        )?;
        let after = find_edge(recording, self.channel, split, self.range.end, true, cancel)?;
        let distance = |edge: i64| ((edge - self.origin) as f64 - self.at).abs();
        Ok(before
            .into_iter()
            .chain(after)
            .min_by(|&a, &b| distance(a).total_cmp(&distance(b))))
    }
}

pub(crate) struct PendingSnap {
    pub answer: Receiver<Option<i64>>,
    pub cancel: Arc<AtomicBool>,
}

impl Drop for PendingSnap {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
