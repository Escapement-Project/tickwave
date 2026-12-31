//! The card of the host's note: its words, when it lies, its place among those of its kind, and what
//! a reader can do with it; beside that the figure it measures, the rest of its words, what else
//! there is to know of it, and what happened while it lasted.

use std::ops::Range;

use egui::text::LayoutJob;
use egui::{FontId, Label, Rect, Response, Ui};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use super::sheet::{Parts, Sheet};
use super::{Beam, Focus, HEADING, How, View, ZOOM, note_on};
use crate::graph::Shown;
use crate::shelf::act::Act;
use crate::shelf::icons::{self, Mark};
use crate::shelf::rows::Key as RowKey;
use crate::shelf::{By, Did, NoteCard, Scene, Writes};
const ABOUT: Marked = tr_mark!("Write one of your own about it");
const AGAIN: Marked =
    tr_mark!("Write one of your own about it: its program writes this one again each time it runs");

/// The card of note `n`, which says `note`.
pub(in crate::shelf) struct NoteOn<'s> {
    pub scene: &'s Scene<'s>,
    pub shown: &'s Shown,
    pub note: &'s NoteCard,
    pub n: usize,
    /// Its place among those of its kind, from 1, and whether there is one before it and a next.
    pub nth: Option<(u64, u64)>,
    pub steps: [bool; 2],
    pub how: How,
}

impl NoteOn<'_> {
    /// Draws it in `at`. How tall what it holds is.
    pub fn show(&self, ui: &mut Ui, at: Rect, view: &mut View, did: &mut Did) -> f32 {
        view.of = None;
        let mut one = One {
            sheet: &Sheet::new(ui, self.scene, self.shown, (self.how, at.width())),
            of: self,
        };
        let heading = (at, &*self.note.heading);
        let (needs, _) = one.sheet.show(ui, heading, &mut one, view, did);
        needs
    }
}

struct One<'s> {
    sheet: &'s Sheet<'s>,
    of: &'s NoteOn<'s>,
}

impl Parts for One<'_> {
    fn who(&mut self, ui: &mut Ui, room: Rect, did: &mut Did) {
        let (s, of) = (self.sheet, self.of);
        s.row(ui, room, &mut |ui| self.heading(ui, did));
        s.row(ui, room, &mut |ui| self.when(ui, did));
        if s.how.alone {
            return;
        }
        let listed = s.how.listed.map(|(k, n)| (k as u64 + 1, n as u64));
        let steps = (listed.or(of.nth), of.steps, "note");
        s.row(ui, room, &mut |ui| s.steps(ui, steps));
        s.row(ui, room, &mut |ui| self.acts(ui, did));
    }

    fn what(
        &mut self,
        ui: &mut Ui,
        (room, foot): (Rect, f32),
        view: &mut View,
        did: &mut Did,
    ) -> (f32, Option<Beam>) {
        let (s, p, note) = (self.sheet, self.sheet.inks.p, self.of.note);
        let from = room.top();
        if let Some(reads) = &note.reads {
            // It has its line from before it is read.
            let reads = if reads.is_empty() { " " } else { reads };
            let reads = s.text(reads, &p.figures, p.ink);
            s.part(ui, room, &mut |ui| {
                _ = ui.add(Label::new(reads.clone()).wrap())
            });
        }
        if let Some(text) = &note.text {
            let font = p.labels.clone();
            let wide = room
                .width()
                .min(72.0 * ui.fonts_mut(|f| f.glyph_width(&font, '0')));
            let job = LayoutJob::simple(text.clone(), font, p.ink, wide);
            s.part(ui, room, &mut |ui| _ = ui.add(Label::new(job.clone())));
        }
        if !note.figures.is_empty() {
            s.part(ui, room, &mut |ui| s.figures(ui, &note.figures));
        }
        let needs = ui.cursor().top() - from;
        let zoom = || self.zoom();
        let of = (s.scene.chosen.meanwhile(), &zoom as &dyn Fn() -> Act);
        (needs + s.moment(ui, (room, foot), of, view, did), None)
    }
}

impl One<'_> {
    /// Where it lies, where that is known.
    fn at(&self) -> Option<&Range<i64>> {
        self.sheet.scene.notes.rows.get(self.of.n)?.at.as_ref()
    }

    fn zoom(&self) -> Act {
        Act::Go(
            RowKey::Note(self.of.n),
            self.at().cloned().unwrap_or_default(),
        )
    }

    /// Its menu is its row's in the list.
    fn heading(&self, ui: &mut Ui, did: &mut Did) {
        let (s, p, words) = (self.sheet, self.sheet.inks.p, &self.of.note.heading);
        let font = FontId::new(p.figures.size * HEADING, p.labels.family.clone());
        let (r, room) = s.heading(ui, (Mark::Note, p.ink_2), &font, did);
        if let Some(at) = s.headed(ui, (&r, words), (room, room.width()), &font) {
            did.acts.push(Act::Menu(at, RowKey::Note(self.of.n), None));
        }
        r.on_hover_text(words);
    }

    fn when(&self, ui: &mut Ui, did: &mut Did) {
        let (start, long) = &self.of.note.when;
        if self.at().is_none() {
            let p = self.sheet.inks.p;
            ui.label(self.sheet.text(start, &p.figures, p.ink_2));
        } else if self
            .sheet
            .when(ui, (start, long.as_deref().unwrap_or("")), of(ZOOM))
        {
            did.acts.push(self.zoom());
        }
    }

    /// Changing it and doing away with it, or writing one about it, and the cursors on its ends.
    fn acts(&self, ui: &mut Ui, did: &mut Did) {
        let note = self.of.note;
        ui.horizontal(|ui| {
            if self.sheet.scene.notes.may_write.is_some() {
                let tip = match note.by {
                    By::Reader => None,
                    By::Program => Some(of(AGAIN)),
                    By::Agent => Some(of(ABOUT)),
                };
                match tip {
                    Some(tip) => {
                        let may = note.off.map_or(Ok(()), Err);
                        note_on(ui, may, tip, Writes::AboutNote, did);
                    }
                    None => self.act(
                        ui,
                        (Mark::Pencil, tr!("Change the note"), Writes::Change),
                        did,
                    ),
                }
                if note.by != By::Program {
                    self.act(ui, (Mark::Bin, tr!("Remove the note"), Writes::Remove), did);
                }
            }
            if let Some(at) = self.at() {
                self.sheet.measure(ui, at, did);
            }
        });
    }

    /// The button that does `what`, where the reader can write now.
    fn act(&self, ui: &mut Ui, (mark, name, what): (Mark, &str, Writes), did: &mut Did) {
        let (p, off) = (self.sheet.inks.p, self.of.note.off);
        let button = |ui: &mut Ui| icons::button(ui, p, mark, name);
        let r: Response = ui.add_enabled_ui(off.is_none(), button).inner;
        if r.clicked() {
            did.acts.push(Act::Write(what));
        }
        if what == Writes::Remove && self.sheet.how.focus == Some(Focus::Bin) {
            r.request_focus();
        }
        r.on_disabled_hover_text(off.unwrap_or_default());
    }
}
