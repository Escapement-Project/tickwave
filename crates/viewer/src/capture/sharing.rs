//! Which analog channels share a row, as the reader asks it of the rows: it goes into the sidecar's
//! `[[overlay]]` tables, and the plot follows those.

use std::sync::Arc;

use eframe::egui::Context;
use escapement_tickwave_egui::view::format::annotations::Overlay;
use escapement_tickwave_egui::{RowsMoved, Share};

use super::Capture;
use crate::annotation_edit::{Change, Document, Editing, Sharing};
use crate::left::Changed;
use crate::undo;

impl Capture {
    /// Whether the reader can have channels share a row: in a recording, which has its sidecar.
    pub(super) fn shares_rows(&self) -> bool {
        self.recorded() && self.folding.shown().is_none()
    }

    pub(super) fn share(&mut self, ctx: &Context, share: Share) {
        let name = |c: usize| self.channels[c].name.clone();
        let (channel, onto, sharing) = match share {
            Share::Join { from, onto } => {
                let sharing = Sharing::Join {
                    from: name(from),
                    onto: name(onto),
                };
                (from, Some(self.shown_as(onto)), sharing)
            }
            Share::Split(channel) => (channel, None, Sharing::Split(name(channel))),
            _ => return,
        };
        let said = undo::shared((channel, &self.shown_as(channel)), onto.as_deref());
        self.change_document(ctx, Change::Rows(sharing, said));
    }

    /// The channels of the row that channel `c` is in, hidden ones too.
    pub(super) fn row_of(&self, c: usize) -> Vec<usize> {
        let overlays = self.viewer.recording(|r| r.overlays()).unwrap_or_default();
        let mut rows = overlays.iter().map(|o| o.channels().collect::<Vec<_>>());
        rows.find(|row| row.contains(&c)).unwrap_or(vec![c])
    }

    /// Moves rows as `moved` says, with all the channels that share one of them, hidden ones too: one
    /// taken out of it then stands beside it.
    pub(super) fn move_rows(&mut self, moved: &RowsMoved) {
        let mut channels = Vec::new();
        for c in moved.channels.iter().flat_map(|&c| self.row_of(c)) {
            if !channels.contains(&c) {
                channels.push(c);
            }
        }
        self.rows.move_to(&channels, moved.before);
    }

    /// Has channels share rows as they were `left`, before the first frame. On a worker, as it waits
    /// for the viewer.
    pub(super) fn share_as(&mut self, left: &Changed<Vec<Overlay>>) {
        let mode = self.editing_mode();
        let (source, viewer) = (self.source.clone(), Arc::clone(&self.viewer));
        let sidecar = self.annotating.sidecar.clone();
        // Where one of these can't be done, the rows are as the sidecar has them.
        let document = Document::open(source, viewer, sidecar, mode).and_then(|mut document| {
            document.share_as(left)?;
            Ok(document)
        });
        if let Some(document) = document.ok().filter(|d| d.shares().is_some()) {
            self.annotating.editing = Editing::Ready(Box::new(document));
            *self.annotating.viewed() = self.annotating.read_sidecar();
        }
    }
}
