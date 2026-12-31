//! What can be done with a decoder's rows from their menu. Its sheet, at its name, is the
//! decoders' own.

use eframe::egui::Ui;
use escapement_tickwave_egui::shelf::List;
use escapement_tickwave_egui::{DecoderRow, RowWay};

use super::Capture;
use super::right_click::heading;
use crate::row::of_a_row;

impl Capture {
    /// The rows of the decoder whose analysis is `id`, as last drawn.
    fn decoder_row(&self, id: &str) -> Option<DecoderRow> {
        let (decode, state) = self.decoding.decode.as_ref()?;
        let mut row = decode.decoder_row(state, id)?;
        let open = self.shelf.opened();
        row.listed = Some(matches!(open, Some(List::Decoder(of)) if of == id));
        Some(row)
    }

    /// The entries of the decoder whose analysis is `id`, under its name.
    pub(super) fn decoder_items(&mut self, ui: &mut Ui, id: &str) {
        let Some(row) = self.decoder_row(id) else {
            return;
        };
        heading(ui, &row.name, &row.name);
        for entry in row.entries().concat() {
            if let Some(way) = of_a_row(ui, &entry) {
                self.do_to_decoder(id, way);
                ui.ctx().request_repaint();
            }
        }
    }

    fn do_to_decoder(&mut self, id: &str, way: RowWay) {
        let Some((decode, state)) = &mut self.decoding.decode else {
            return;
        };
        match way {
            RowWay::Settings => state.set_up(id),
            RowWay::Open(on) => state.unfold(id, on),
            RowWay::List(on) => self.shelf.open(on.then(|| List::Decoder(id.to_owned()))),
            RowWay::Place(placing) => self.place_rows(placing),
            RowWay::Hide => state.hide_rows(id, true),
            RowWay::TakeOut => decode.take_off(state, id),
            _ => {}
        }
    }
}
