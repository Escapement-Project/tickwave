//! Which analog channels share a row, as the reader asks it of the host (`Graph::shares`): the row
//! dragged by its grip on to the middle of another.

use egui::epaint::RoundedRect;
use egui::epaint::tessellator::path;

use super::*;

/// How far from the middle of a row, as a share of its height, one let go joins it: nearer an edge it
/// goes between the rows, as the web view has it.
const MIDDLE: f32 = 0.28;

/// What the reader asked of the analog channels that share a row (`Shown::share`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Share {
    /// The channels of `from`'s row go into the row of `onto`, after those there.
    Join { from: usize, onto: usize },
    /// The channel gets a row of its own.
    Split(usize),
}

impl Graph<'_> {
    /// Lets the reader have analog channels share a row, in a graph with `names_column` whose rows
    /// aren't shaped: a row let go by its grip over the middle of another analog one joins it, a × at
    /// each name but the first takes that channel out, and the sheet and the menu of a row offer both
    /// (`ChannelRow::entries`). `Shown::share` says what was asked. The graph draws it once the host
    /// has put it in the sidecar that the recording is read with.
    pub fn shares(mut self, on: bool) -> Self {
        self.shares = on;
        self
    }

    /// The channel that stands for block `k` of the column's, where that is one row of analog channels
    /// others can join.
    pub(super) fn joinable(&self, layout: &Layout, facts: &Facts, k: usize) -> Option<usize> {
        let placed = layout.column.as_ref().filter(|_| self.shares_rows())?;
        let rows = &placed.blocks[k].rows;
        let Row::Trace(i) = layout.order[rows.start] else {
            return None;
        };
        let channel = self.trace_channels().nth(i)?;
        let kind = facts.channels.get(channel).map(|c| &c.kind);
        let analog = matches!(
            kind,
            Some(ChannelKind::Analog | ChannelKind::Derived { .. })
        );
        (analog && rows.len() == 1).then_some(channel)
    }

    pub(super) fn shares_rows(&self) -> bool {
        self.shares && self.shape.is_none()
    }

    /// The block that block `at`, held by its grip, joins where the pointer is, and what that asks.
    pub(super) fn joins(
        &self,
        ui: &Ui,
        (layout, facts): (&Layout, &Facts),
        at: usize,
    ) -> Option<(usize, Share)> {
        let from = self.joinable(layout, facts, at)?;
        let y = ui.input(|i| i.pointer.interact_pos())?.y;
        let placed = layout.column.as_ref()?;
        let over = |k: &usize| {
            let span = placed.blocks[*k].span;
            (y - span.center()).abs() < MIDDLE * span.span()
        };
        let onto = placed.mates(at).filter(|&k| k != at).find(over)?;
        let share = Share::Join {
            from,
            onto: self.joinable(layout, facts, onto)?,
        };
        Some((onto, share))
    }

    /// Marks block `k` as the one that what is dragged joins once it is let go.
    pub(super) fn paint_onto(&self, ui: &Ui, layout: &Layout, k: usize) {
        let Some(placed) = &layout.column else { return };
        let row = layout.order[placed.blocks[k].rows.start];
        let across = layout.rect.left()..=layout.plot.right();
        let at = Rect::from_x_y_ranges(across, layout.row(row).y_range()).shrink(1.0);
        let mut line = Vec::new();
        path::rounded_rectangle(&mut line, RoundedRect::new(at, 4.0));
        line.extend(line.first().copied());
        let painter = ui.painter().with_clip_rect(layout.seen_of(row));
        painter.extend(egui::Shape::dashed_line(
            &line,
            Stroke::new(2.0, self.palette.ink),
            6.0,
            4.0,
        ));
    }
}
