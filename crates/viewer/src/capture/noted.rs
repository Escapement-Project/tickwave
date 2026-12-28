//! The note at the right of the shelf: the annotation chosen, and going to one.

use escapement_tickwave_egui::shelf::NoteCard;

use super::Capture;
use super::navigating::Went;

impl Capture {
    /// Goes to the annotation `id`.
    pub(super) fn show_note(&mut self, id: &str) {
        if let Some(to) = self.navigating.navigation.destination(id) {
            (self.navigating).show(&mut self.state, id, Some(to), self.length);
        }
    }

    /// Has the shelf show the annotation gone to, and no longer one that is chosen no more.
    pub(super) fn stand_note(&mut self) {
        match self.navigating.went.take() {
            Some(Went::Note) => self.shelf.show_note(true),
            Some(Went::Item) => self.shelf.show_item(),
            None => {}
        }
        let chosen = self.navigating.navigation.chosen();
        self.shelf.show_note(chosen && self.shelf.notes_stand());
    }

    /// Shuts the note at the right of the shelf.
    pub(super) fn leave_note(&mut self) {
        self.navigating.navigation.unselect();
        self.state.note = None;
    }

    /// The card of the annotation chosen, where the shelf shows one.
    pub(super) fn note_card(&mut self) -> Option<NoteCard> {
        if !self.shelf.notes_stand() {
            return None;
        }
        let tick = (self.timebase, self.cursor_step);
        let shown = self.navigating.navigation.selected(tick)?;
        let off = self.unedited(shown.id);
        Some(self.annotating.card(&shown, &self.channels, off))
    }

    /// What the notes on an item's card measure, by their places, as far as it is read.
    pub(super) fn note_figures(&mut self) -> Vec<(usize, String)> {
        let navigation = &self.navigating.navigation;
        let (generation, on) = std::mem::take(&mut self.annotating.on_item);
        if generation != navigation.generation() {
            return Vec::new();
        }
        let mut figures = Vec::new();
        for at in on {
            if let Some(of) = navigation.measured(at) {
                figures.push((at, self.annotating.reading(of, &self.channels)));
            }
        }
        figures.retain(|(_, says)| !says.is_empty());
        figures
    }
}
