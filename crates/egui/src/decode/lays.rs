//! What the reader's persistence views (`Lays`) take from a decode: the items on screen, which the
//! menu's entry has its picture of.

use std::ops::Range;

use egui::{Response, Ui};
use escapement_tickwave_present::persistence::Anchor;

use super::{Decode, Phase, on_axis};
use crate::lays::Lays;
use crate::viewer::Viewer;

impl Decode {
    /// The items of `kind`, of the analysis `id`, in the window last shown, in order: each one's
    /// start on the axis and how long it lasts, nought where it has no end.
    fn spans_shown(&self, id: &str, kind: &str) -> Vec<(i64, i64)> {
        let g = self.lock();
        let (Phase::Running(r), Some(asked)) = (&g.phase, &g.shown) else {
            return Vec::new();
        };
        let Some(k) = (0..r.lanes.len()).find(|&k| r.host.name(r.lanes[k].id) == id) else {
            return Vec::new();
        };
        let (lane, items) = (&r.lanes[k], r.source(k, &asked.window).items);
        let kind = lane.schema.kind_id(kind);
        let of = items.values().filter(|item| Some(item.id.kind) == kind);
        let at = of.map(|item| on_axis(&lane.map, item.start, item.end));
        let mut spans: Vec<_> = at.map(|at| (at.start, at.end - at.start)).collect();
        spans.sort_unstable();
        spans
    }
}

impl Lays {
    /// An entry for a menu of the host's: "Lay every rise of SCL over the others", for `at`, with a
    /// small picture of that. As the reader presses it the view taken there shows, the one there is
    /// already or a new one; with `within`, one of that stretch of the recording. For what `offers`
    /// has: the host shows none for anything else.
    pub fn entry(
        &mut self,
        ui: &mut Ui,
        viewer: &Viewer,
        decode: Option<&Decode>,
        at: &Anchor,
        within: Option<Range<i64>>,
    ) -> Response {
        let items = match (at, decode) {
            (Anchor::Decoded { analysis, kind }, Some(decode)) => {
                decode.spans_shown(analysis, kind)
            }
            _ => Vec::new(),
        };
        self.entry_over(ui, viewer, &items, at, within)
    }
}
