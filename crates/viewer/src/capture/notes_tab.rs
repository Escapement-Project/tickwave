//! The Annotations tab: the list with its search and its kinds, and under it the annotation chosen,
//! or the form that changes it. Where the panel is too low for both, that takes the list's place,
//! from when the reader chooses one until they go back.

use eframe::egui::{self, Button, Rect, Ui, UiBuilder};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::panel::{back_to, menu_item};
use escapement_tickwave_egui::split::Split;

use super::Capture;
use super::right_click::On;
use crate::annotation_edit::{Document, Editing, Plot};
use crate::look;
use crate::navigation::{Asked, READING};

const NONE_CHOSEN: &str = "Click a note in the list or over the plot.";
const NONE_YET: &str = "New… writes a note on the selection, or at cursor A.";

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
    pub(super) fn annotations_tab(&mut self, ui: &mut Ui, palette: &Palette, split: &mut Split) {
        let editable = self.unnoted().is_none();
        if editable && matches!(self.annotating.editing, Editing::Idle) {
            self.open_document(ui.ctx(), None);
        }
        self.keep_together();
        let room = ui.available_rect_before_wrap();
        let form = self.annotating.editor_open;
        let one = form || self.navigating.in_front && self.navigating.navigation.chosen();
        if one && !Split::fits(room.height() - self.navigating.head) {
            self.chosen(ui, palette, room, true);
            return;
        }
        look::head(ui, "Annotations", None, |ui| {
            let document = self.annotating.editing.document();
            let off = (self.unnoted()).or_else(|| document.and_then(Document::occupied));
            let new = ui.add_enabled(off.is_none(), Button::new("New…"));
            if (new.on_disabled_hover_text(off.unwrap_or_default())).clicked() {
                self.new_note(ui.ctx());
            }
        });
        let own = self.annotating.editing.document().into_iter();
        let unlisted = (self.navigating.navigation).unlisted(own.flat_map(Document::own));
        let mut edit = None;
        self.navigating.navigation.left_out_ui(ui, |ui| {
            if unlisted.is_empty() {
                return;
            }
            ui.menu_button("Edit one…", |ui| {
                for id in unlisted {
                    let says = if id.is_empty() {
                        "The one with no ID"
                    } else {
                        id
                    };
                    if menu_item(ui, true, Button::new(says)) {
                        edit = Some(id.to_owned());
                    }
                }
            });
        });
        if let Some(id) = edit {
            self.edit_note(ui.ctx(), &id);
        }
        let go = self.navigating.navigation.search(ui);
        let head = ui.cursor().top() - room.top();
        if head != self.navigating.head {
            self.navigating.head = head;
            ui.ctx().request_discard("the annotations' head changed");
        }
        let left = room.with_min_y(ui.cursor().top());
        let (list, under) = match Split::fits(left.height()) {
            true => {
                let (list, under) =
                    split.show(ui, palette, left, "Height of the annotation chosen");
                (list, Some(under))
            }
            false => (left, None),
        };
        let page = ui.visuals().panel_fill;
        ui.painter().rect_filled(list, 0.0, page);
        let build = UiBuilder::new().id_salt("the list").max_rect(list);
        let within = &mut ui.new_child(build);
        within.shrink_clip_rect(list);
        within.spacing_mut().item_spacing.y = 0.0;
        look::rule(within);
        let tick = (self.timebase, self.cursor_step);
        let asked = (self.navigating.navigation).rows(within, palette, tick);
        if let Some(under) = under {
            self.chosen(ui, palette, under, false);
        }
        if let Some(id) = go {
            self.navigating.citation = None;
            self.navigating.problem = None;
            self.navigating.target = Some(id);
            self.poll_navigation();
        }
        match asked {
            Some(Asked::Show(id)) => self.show_note(&id),
            Some(Asked::Menu(id, at)) => self.right_click.ask(at, On::Note(id)),
            Some(Asked::Move { id, up }) => {
                if let Some(document) = self.annotating.editing.document_mut() {
                    document.reorder(ui.ctx(), &id, up);
                }
            }
            None => {}
        }
    }

    /// Goes to the annotation `id` picked in the list: once the form takes it, where that is open.
    fn show_note(&mut self, id: &str) {
        if self.annotating.editor_open {
            return self.annotating.editing.pick_id(id, true);
        }
        if let Some(to) = self.navigating.navigation.destination(id) {
            (self.navigating).show(&mut self.state, id, Some(to), self.length);
        }
    }

    /// The annotation chosen, or its form, in `at`; `alone` where it has the list's place.
    fn chosen(&mut self, ui: &mut Ui, palette: &Palette, at: Rect, alone: bool) {
        let build = UiBuilder::new().id_salt("the one chosen").max_rect(at);
        let ui = &mut ui.new_child(build);
        ui.shrink_clip_rect(at);
        ui.spacing_mut().item_spacing.y = 0.0;
        if self.annotating.editor_open {
            let plot = self.plot();
            let done = self.annotating.editing.show(ui, at, &plot, palette);
            if done {
                self.annotating.editor_open = false;
            }
            return;
        }
        if alone {
            let back = look::band(ui, |ui| back_to(ui, "list").clicked());
            look::rule(ui);
            if back {
                self.navigating.in_front = false;
            }
        }
        let tick = (self.timebase, self.cursor_step);
        let navigation = &self.navigating.navigation;
        let Some(shown) = navigation.selected(tick) else {
            let says = if navigation.reading() {
                READING
            } else if navigation.is_empty() {
                self.unnoted().unwrap_or(NONE_YET)
            } else {
                NONE_CHOSEN
            };
            look::band(ui, |ui| ui.weak(says));
            return;
        };
        let (id, to) = (shown.id.to_owned(), shown.at.clone());
        let off = self.unnoted();
        let mut act = None;
        let left = at.with_min_y(ui.cursor().top());
        look::footed(
            ui,
            (left, 0.0),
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
        self.open_document(ctx, None);
        self.annotating.editing.pick_id(id, false);
        self.shut_form();
    }

    /// Opens the form on a new annotation where the plot has one, or says that it has none.
    fn new_note(&mut self, ctx: &egui::Context) {
        let plot = self.plot();
        self.annotating.editor_open = true;
        self.open_document(ctx, None);
        self.annotating.editing.new_note(plot);
        self.shut_form();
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
            (true, Some(chosen), _) => self.annotating.editing.pick_id(chosen, false),
            (_, _, Some(form)) => navigation.select_id(form),
            (_, _, None) => navigation.unselect(),
        }
    }
}
