//! What a host's menu of a decoder's row takes: where the reader asked for it
//! (`DecodeState::take_row_menu`), what it has (`Decode::decoder_row`), and what makes the reader's
//! choice in it.

use egui::{Pos2, Response, Ui};
use escapement_tickwave_present::decoding::{Change, Lane, Running};
use escapement_tickwave_present::rows::Row;

use super::{Decode, DecodeState, Phase};
use crate::decoder_row::DecoderRow;
use crate::keys::{self, KEYS};

/// A menu the reader asked for on a decoder's row (`DecodeState::take_row_menu`): the decoder, by its
/// analysis's id, and where they asked, for the menu's corner.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct RowMenu {
    pub at: Pos2,
    pub id: String,
}

/// Where the menu of the row whose name is `r` opens, if the reader asks for it there.
pub(super) fn asked_at(ui: &Ui, r: &Response) -> Option<Pos2> {
    let key = |&press| KEYS.take(ui.ctx(), keys::NAME, press);
    if r.has_focus() && keys::ITS_MENU.iter().any(key) {
        return Some(r.rect.left_bottom());
    }
    pressed_at(r)
}

/// Where on `r` a right click or a long press is, if one is.
pub(super) fn pressed_at(r: &Response) -> Option<Pos2> {
    r.interact_pointer_pos().filter(|_| r.secondary_clicked())
}

/// Has the decoder `id` show its wires and its every row where `on`, else the one that stands for it,
/// in `open`.
pub(super) fn unfold(open: &mut Vec<String>, id: &str, on: bool) {
    open.retain(|o| o != id);
    if on {
        open.push(id.to_owned());
    }
}

/// Whether a chevron on decoder `k` would show anything: its other rows, its bits, or its wires,
/// which all are a wire analysis's own.
pub(super) fn opens(r: &Running, k: usize) -> bool {
    let Lane { reads, schema, .. } = &r.lanes[k];
    reads.is_none() || schema.kinds.iter().any(|kind| kind.row != schema.lead)
}

impl DecodeState {
    /// The menu the reader asked for on a decoder's row in the frame just drawn, for the host to
    /// open: by a right click or a long press on its name or where no item is under it, or with the
    /// key for one at the name. Given once.
    pub fn take_row_menu(&mut self) -> Option<RowMenu> {
        self.row_menu.take()
    }

    /// Opens the settings of the analysis of this `id` at its name, as a press on that does, from when
    /// the decode view next draws: for a host's menu.
    pub fn set_up(&mut self, id: &str) {
        self.set_up = Some(id.to_owned());
    }

    /// Opens the decoder of this analysis's `id`, or with `on` false shuts it, and leaves the others as
    /// they are (`open`).
    pub fn unfold(&mut self, id: &str, on: bool) {
        unfold(&mut self.open, id, on);
    }

    /// Hides the rows of the decoder of this analysis's `id`, or with `on` false shows them again, and
    /// leaves the others as they are (`hide`).
    pub fn hide_rows(&mut self, id: &str, on: bool) {
        self.hidden.retain(|of| of != id);
        self.hidden.extend(on.then(|| id.to_owned()));
    }
}

/// The place of the analysis of this `id` among the lanes of `r`.
fn lane(r: &Running, id: &str) -> Option<usize> {
    r.lanes.iter().position(|l| r.host.name(l.id) == id)
}

impl Decode {
    /// The rows of the analysis of this `id` as the view last drew them, with what can be done with
    /// them. None while they have no place there.
    pub fn decoder_row(&self, state: &DecodeState, id: &str) -> Option<DecoderRow> {
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return None;
        };
        let k = lane(r, id)?;
        let listed = state.listed.as_ref().filter(|l| l.run == g.run)?;
        let of_it = |row: &Row| matches!(row, Row::Decoder { analysis, .. } if *analysis == k);
        let at = listed.rows.iter().position(of_it)?;
        let (_, moves) = &listed.listing.blocks[listed.listing.rows[at].block];
        let place = moves
            .first()
            .and_then(|&c| state.shown.as_ref()?.place_of(c));
        let folds = !listed.all;
        Some(DecoderRow {
            id: id.to_owned(),
            name: r.lanes[k].name.clone(),
            open: (folds && opens(r, k)).then(|| state.open.iter().any(|o| o == id)),
            listed: None,
            place: place.filter(|_| folds).cloned(),
        })
    }

    /// Takes the analysis of this `id` off, and every one that reads it, as its sheet does.
    pub fn take_off(&self, state: &mut DecodeState, id: &str) {
        let k = match &self.lock().phase {
            Phase::Running(r) => lane(r, id),
            _ => None,
        };
        if let Some(k) = k {
            self.make(state, Change::Remove(k));
        }
    }
}
