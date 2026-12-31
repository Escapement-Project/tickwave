//! What can be done with a channel's row, or one that several share, from the sheet at its name and
//! from its menu.

use eframe::egui::{Button, Context, Response, Ui};
use escapement_tickwave_egui::controls::menu_item;
use escapement_tickwave_egui::view::ChannelKind;
use escapement_tickwave_egui::view::format::annotations::persistence::Anchor;
use escapement_tickwave_egui::{
    ChannelRow, ChannelSheet, Graph, Names, Palette, Placing, RowWay, ShapeChange, Shown, Y,
};
use escapement_tickwave_import::merge::worked::Change;
use escapement_tickwave_present::persistence::By;
use escapement_tickwave_words::tr;

use super::Capture;
use super::right_click::heading;
use crate::row::of_a_row;

#[derive(Default)]
pub(super) struct AtNames {
    pub sheet: ChannelSheet,
    /// The graph as last drawn, while there is one.
    pub plot: Option<Response>,
}

/// A row as last drawn, and what is laid over one another of its channel's edges.
struct Row<'r> {
    is: ChannelRow<'r>,
    edge: Anchor,
}

impl Row<'_> {
    fn channels(&self) -> Vec<usize> {
        self.is.channels.iter().map(|(c, _)| *c).collect()
    }
}

impl Capture {
    /// The sheet at a row's name, while it is open, before the graph is drawn, which would have its
    /// Escape.
    pub(super) fn channel_sheet(&mut self, ctx: &Context, palette: &Palette) {
        let open = self.at_names.sheet.channel();
        let open = open.filter(|_| self.folding.shown().is_none());
        let drawn = open.and_then(|c| Some((c, self.plotted()?, self.names())));
        let row = (drawn.as_ref()).and_then(|(c, shown, names)| self.row(shown, names, *c, None));
        let is = row.as_ref().map(|row| &row.is);
        let asked = (self.at_names.sheet).show(ctx, palette, &self.viewer, is);
        if let Some((way, row)) = asked.zip(row) {
            self.do_to_row(ctx, &row, way);
        }
    }

    /// What the graph drew last.
    fn plotted(&self) -> Option<Shown> {
        self.at_names.plot.as_ref().and_then(Graph::shown)
    }

    /// The row that shows `channel` in the graph that drew `shown`, by its name in `names`, with what
    /// can be done with it as it is asked for at `tick`.
    fn row<'r>(
        &mut self,
        shown: &'r Shown,
        names: &'r Names,
        channel: usize,
        tick: Option<i64>,
    ) -> Option<Row<'r>> {
        let mut is = ChannelRow::of(shown, channel, names)?;
        let of = |c: usize| is.channels.iter().any(|(o, _)| *o == c);
        let mut traces = (self.rows.traces.iter())
            .filter(|t| of(t.channel))
            .peekable();
        // Kept fitted, the rows take no scale of their own.
        if !self.fitted && traces.peek().is_some() {
            is.zoomed = Some(traces.any(|t| t.y != Y::Whole));
        }
        let info = &self.channels[channel];
        let lays = &mut self.folding.lays;
        let edge = lays.near(&self.viewer, &info.name, tick);
        if info.kind == ChannelKind::Digital {
            is.lengths = Some(self.lengths.shows(channel));
            let every = |by| lays.every(&edge, by);
            is.every = (lays.offers(&edge)).then(|| [By::Shown, By::Whole].map(every));
        }
        let can = self
            .works
            .off
            .map_or(Ok(()), |why| Err(escapement_tickwave_words::of(why)));
        is.digital = (is.channels.iter().all(|(c, _)| self.is_analog(*c))).then_some(can);
        if self.stage.merging().is_none() {
            is.levels = self.levels_say(channel).map(|says| (says.into(), can));
        }
        // One of a capture being set up goes by Remove, and one that shares its row can't alone.
        let made = matches!(info.kind, ChannelKind::Derived { .. }) || is.levels.is_some();
        if made && self.stage.shaping().is_none() && is.channels.len() == 1 {
            is.out = Some(can);
        }
        Some(Row { is, edge })
    }

    fn do_to_row(&mut self, ctx: &Context, row: &Row<'_>, way: RowWay) {
        let channels = row.channels();
        match way {
            RowWay::Fit(on) => {
                let traces = self.rows.traces.iter_mut();
                for trace in traces.filter(|t| channels.contains(&t.channel)) {
                    trace.y = if on { Y::Fit } else { Y::Whole };
                }
            }
            RowWay::Lengths(on) => channels.iter().for_each(|&c| self.lengths.show(c, on)),
            RowWay::Lay => self.folding.lays.lay(&row.edge, self.stretch()),
            RowWay::Share(share) => self.share(ctx, share),
            RowWay::Place(placing) => self.place_rows(placing),
            RowWay::Hide => channels.iter().for_each(|&c| self.rows.set(c, false)),
            RowWay::Digital(of) => self.digital_from(ctx, of),
            RowWay::Levels => channels.iter().for_each(|&c| self.change_levels(ctx, c)),
            RowWay::TakeOut => {
                let names = channels.iter().map(|&c| self.channels[c].name.clone());
                let change = Change {
                    remove: names.collect(),
                    ..Change::default()
                };
                self.ask_rework(ctx, change);
            }
            _ => {}
        }
    }

    /// Has rows go where the reader asked.
    pub(super) fn place_rows(&mut self, placing: Placing) {
        match placing {
            Placing::Move(moved) => match moved.channels[..] {
                [channel] if self.stage.shaping().is_some() => {
                    let before = moved.before;
                    self.follow_shape(ShapeChange::Reordered { channel, before });
                }
                _ => self.move_rows(&moved),
            },
            Placing::Keep(channels, on) => self.rows.keep(&channels, on),
        }
    }

    /// The entries of the row that shows `channel`, under its name, asked for at `tick`: those of its
    /// sheet, after what a capture being set up has for it.
    pub(super) fn row_items(&mut self, ui: &mut Ui, channel: usize, tick: Option<i64>) {
        let names = self.names();
        let shown = self.plotted();
        let row = (shown.as_ref()).and_then(|shown| self.row(shown, &names, channel, tick));
        let Some(row) = row else { return };
        heading(ui, &row.is.name, &row.is.whole);
        let idle = !self.saving();
        if let Some(shaping) = self.stage.shaping_mut() {
            if shaping.lists(channel) && menu_item(ui, idle, Button::new(tr!("Rename…"))) {
                shaping.rename(channel);
            }
            let current = Button::new(tr!("Work out a current from it…"));
            if let Some(key) = shaping.sensor(channel)
                && menu_item(ui, idle, current)
            {
                self.works.sheet.current_from(key);
            }
        }
        for entry in row.is.entries().into_iter().flatten() {
            match entry.way {
                Some(RowWay::Lay) => self.lay_entry(ui, &row.edge),
                _ => {
                    if let Some(way) = of_a_row(ui, &entry) {
                        self.do_to_row(ui.ctx(), &row, way);
                    }
                }
            }
        }
    }
}
