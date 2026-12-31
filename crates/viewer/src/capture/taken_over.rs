//! A capture that takes the place of the one shown and has its channels, but for some worked out from
//! the others: it stands as that one does.

use eframe::egui;

use super::Capture;
use super::rows::Rows;

/// Where each of the channels `names` is in `among`.
pub fn places(names: &[String], among: &[String]) -> Vec<Option<usize>> {
    let place = |name| among.iter().position(|n| n == name);
    names.iter().map(place).collect()
}

impl Capture {
    /// Stands as `shown` does: its rows in the order `listed`, their heights and scales and which stay
    /// at the top, the window and the cursors, what is open beside the plot, the decoders' sheet, and
    /// the note being written. A channel listed that `shown` hasn't shows.
    pub(super) fn stand_as(&mut self, ctx: &egui::Context, shown: &mut Capture, listed: &[usize]) {
        let places = places(&shown.own_names(), &self.own_names());
        let now = |c: usize| places.get(c).copied().flatten();
        // One that the reader hid stays hidden.
        let hides = |c: &usize| !shown.rows.shows(*c);
        let hidden: Vec<usize> = (shown.rows.order.iter().copied())
            .filter(hides)
            .filter_map(now)
            .collect();
        let rest = (0..self.channels.len()).filter(|c| !listed.contains(c));
        let order: Vec<usize> = listed.iter().copied().chain(rest).collect();
        let had = |c: &usize| listed.contains(c) || places.contains(&Some(*c));
        let shows = (order.iter().copied()).filter(|c| had(c) && !hidden.contains(c));
        let shows: Vec<usize> = shows.collect();
        let mut rows = Rows::new(&self.channels, order, &shows, self.rows.scale);
        for was in &shown.rows.traces {
            let trace = (rows.traces.iter_mut()).find(|t| Some(t.channel) == now(was.channel));
            if let Some(trace) = trace {
                trace.y = was.y;
            }
        }
        rows.kept = shown.rows.kept.iter().filter_map(|&c| now(c)).collect();
        self.rows = rows;
        for channel in shown.lengths.channels().filter_map(now) {
            self.lengths.show(channel, true);
        }
        self.state = shown.state.clone();
        let heights = [
            &mut self.state.heights,
            &mut self.state.overlay_heights,
            &mut self.state.length_heights,
        ];
        for heights in heights {
            let of = std::mem::take(heights).into_iter();
            *heights = of.filter_map(|(c, h)| Some((now(c)?, h))).collect();
        }
        self.cursors = std::mem::take(&mut shown.cursors);
        self.trail = std::mem::take(&mut shown.trail);
        self.carry_view(shown, &places);
        self.carry_sheet(ctx, shown);
        // A merge has gone on from them already.
        if self.stage.merging().is_none() {
            self.carry_views(shown);
        }
        if let Some(note) = shown.navigating.navigation.selected_id() {
            self.navigating.navigation.select_id(&note);
        }
        self.carry_note(ctx, shown);
        self.works.form = shown.works.form.take().and_then(|form| form.carried(now));
    }

    /// Goes on with the decoders' sheet that is open in `shown`, where the decoders are the same.
    fn carry_sheet(&mut self, ctx: &egui::Context, shown: &mut Capture) {
        let recipe = self.decoding.running();
        let same = (shown.decoding.decode)
            .take_if(|(decode, state)| state.has_sheet() && decode.recipe() == recipe);
        let Some((decode, was)) = same else {
            return;
        };
        // One of none, begun for the list of what can have a row.
        if self.decoding.decode.is_none() {
            self.decode(ctx, recipe);
        }
        if let Some((_, state)) = &mut self.decoding.decode {
            state.carry_sheet(decode, was);
        }
    }

    /// Goes on with the note that `shown` was writing, or was about to, and what it asked of one.
    fn carry_note(&mut self, ctx: &egui::Context, shown: &mut Capture) {
        let was = &mut shown.annotating;
        (self.annotating.writing, self.annotating.wants) = (was.writing.take(), was.wants.take());
        if let Some(writing) = &mut self.annotating.writing {
            writing.channels(&self.channels);
            writing.form.stays(ctx);
        }
        self.annotating.asking = was.asking.take();
        let writes = self.annotating.writing.is_some() || self.annotating.wants.is_some();
        if writes || self.annotating.sidecar.is_some() {
            self.open_document(ctx);
        }
    }
}
