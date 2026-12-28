//! The note at the right of the shelf: the annotation chosen, or the form that changes it.

use eframe::egui::{self, Button, Rect, Ui, UiBuilder};
use escapement_tickwave_egui::Palette;

use super::Capture;
use super::navigating::Went;
use super::right_click::On;
use crate::annotation_edit::{Document, FormOn, Plot};
use crate::look;
use crate::navigation::READING;

/// What was pressed of the acts of the annotation chosen.
enum Act {
    Edit,
    Zoom,
    Copy,
    Menu(egui::Pos2),
}

/// The list's choice and the form's note as they last stood together, and which catalog the choice
/// was in: what says which of the two changed.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Together {
    chosen: Option<String>,
    form: Option<String>,
    catalog: u64,
}

impl Capture {
    /// Goes to the annotation `id` picked in the list: once the form takes it, where that is open.
    pub(super) fn show_note(&mut self, id: &str) {
        if self.annotating.editor_open {
            return self
                .annotating
                .editing
                .form_on(FormOn::Pick(id.to_owned(), true));
        }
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
        let has = self.annotating.editor_open || self.navigating.navigation.chosen();
        self.shelf.show_note(has && self.shelf.notes_stand());
        if self.shelf.notes_stand() {
            self.keep_together();
        } else {
            self.annotating.together = None;
        }
    }

    /// Shuts the note at the right of the shelf, or asks first where its form has changes, which
    /// keep it there.
    pub(super) fn leave_note(&mut self) {
        if self.annotating.editor_open {
            if let Some(document) = self.annotating.editing.document_mut() {
                let stays = document.occupied().is_some();
                if document.idle() {
                    document.shut();
                }
                if stays {
                    return self.shelf.show_note(true);
                }
            }
            self.annotating.editing.take_left();
            self.annotating.editor_open = false;
        }
        self.navigating.navigation.unselect();
        self.state.note = None;
    }

    /// The annotation chosen, or its form, in `at`.
    pub(super) fn chosen(&mut self, ui: &mut Ui, palette: &Palette, at: Rect) {
        let build = UiBuilder::new().id_salt("the one chosen").max_rect(at);
        let ui = &mut ui.new_child(build);
        ui.shrink_clip_rect(at);
        ui.spacing_mut().item_spacing.y = 0.0;
        if self.annotating.editor_open {
            let plot = self.plot();
            let (done, needs) = self.annotating.editing.show(ui, at, &plot, palette);
            if done {
                self.annotating.editor_open = false;
            }
            self.shelf.grows(ui.ctx(), needs);
            return;
        }
        let tick = (self.timebase, self.cursor_step);
        let navigation = &self.navigating.navigation;
        let Some(shown) = navigation.selected(tick) else {
            if navigation.reading() {
                look::band(ui, |ui| ui.weak(READING));
            }
            return;
        };
        let (id, to) = (shown.id.to_owned(), shown.at.clone());
        let off = self.unedited(&id);
        let mut act = None;
        let laid = look::footed(
            ui,
            (at, 0.0),
            "the annotation chosen",
            |ui| {
                let edit = ui.add_enabled(off.is_none(), Button::new("Edit"));
                if (edit.on_disabled_hover_text(off.unwrap_or_default())).clicked() {
                    act = Some(Act::Edit);
                }
                if ui.button("Zoom to it").clicked() {
                    act = Some(Act::Zoom);
                }
                if ui.button("Copy its id").clicked() {
                    act = Some(Act::Copy);
                }
                if let Some(at) = look::more(ui, "the annotation") {
                    act = Some(Act::Menu(at));
                }
            },
            |ui| {
                look::band(ui, |ui| {
                    self.annotating
                        .details(ui, palette, &shown, &self.channels, &self.viewer);
                });
            },
        );
        self.shelf.grows(ui.ctx(), laid.needs);
        match act {
            Some(Act::Edit) => self.edit_note(ui.ctx(), &id),
            Some(Act::Zoom) => (self.navigating).show(&mut self.state, &id, Some(to), self.length),
            Some(Act::Copy) => ui.ctx().copy_text(id),
            Some(Act::Menu(at)) => self.right_click.ask(at, On::Note(id)),
            None => {}
        }
    }

    /// Where a new annotation can lie, as the plot has it.
    pub(super) fn plot(&self) -> Plot {
        Plot {
            selection: self.state.selection.clone(),
            cursors: self.cursors.resolved_ticks(),
        }
    }

    /// Opens the form on annotation `id`, asking first where it has changes to another.
    pub(super) fn edit_note(&mut self, ctx: &egui::Context, id: &str) {
        self.annotating.editor_open = true;
        self.shelf.show_note(true);
        self.open_document(ctx);
        self.annotating
            .editing
            .form_on(FormOn::Pick(id.to_owned(), false));
        self.shut_form();
    }

    /// Opens the form on a new annotation where the plot has one, or says that it has none.
    pub(super) fn new_note(&mut self, ctx: &egui::Context) {
        let plot = self.plot();
        self.annotating.editor_open = true;
        self.open_document(ctx);
        self.annotating.editing.form_on(FormOn::New(plot));
        self.shut_form();
        // With nowhere to put one, the state line says so, and what stands stays.
        if self.annotating.editor_open {
            self.shelf.show_note(true);
        }
    }

    /// The form is open while it has a note, one asked for or a change under way.
    pub(super) fn shut_form(&mut self) {
        if (self.annotating.editing.document()).is_some_and(|d| d.idle() && d.form().is_none()) {
            self.annotating.editor_open = false;
        }
    }

    /// Keeps the list's choice and the form on one annotation: the form follows a step, a click on
    /// a note and Go, asking first where it has changes; the list goes back to the form's where
    /// that stays, and to one it has just written.
    fn keep_together(&mut self) {
        let document = (self.annotating.editing.document())
            .filter(|d| self.annotating.editor_open && d.idle() && !d.asking());
        let Some(form) = document.and_then(Document::form) else {
            self.annotating.together = None;
            return;
        };
        let navigation = &mut self.navigating.navigation;
        let now = Together {
            chosen: navigation.selected_id(),
            form: form.map(str::to_owned),
            catalog: navigation.generation(),
        };
        let was = self.annotating.together.replace(now.clone());
        if was.as_ref() == Some(&now) || now.chosen == now.form {
            return;
        }
        let went = was.is_some_and(|was| was.catalog == now.catalog && was.chosen != now.chosen);
        match (went, &now.chosen, &now.form) {
            (true, Some(chosen), _) => {
                let pick = FormOn::Pick(chosen.clone(), false);
                self.annotating.editing.form_on(pick);
            }
            (_, _, Some(form)) => navigation.select_id(form),
            (_, _, None) => navigation.unselect(),
        }
    }
}
