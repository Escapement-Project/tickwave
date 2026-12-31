//! Who drives the wires where none of the roles there are does: one more, by its name and how its stretch
//! is drawn. It goes into the file with the note.

use egui::accesskit::Invalid;
use egui::{
    Align2, Id, Role as Is, Sense, Stroke, StrokeKind, TextEdit, Ui, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_present::new_role::NewLook;
use escapement_tickwave_view::format::annotations::Role;
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use super::{Chip, One};
use crate::draw::{Pen, along, role_pen_of};
use crate::shelf::Did;
use crate::shelf::icons::{self, Mark};

/// How large a look's chip is, and the stretch of trace in it.
const CHIP: egui::Vec2 = vec2(64.0, 28.0);
const TRACE: egui::Vec2 = vec2(54.0, 9.0);
/// How long a role's label can be, however many bytes its letters take.
const LONG: usize = 60;
const SUCH: Marked = tr_mark!("who, such as bootloader");
const NAMED: Marked = tr_mark!("Who it is");

pub(super) fn field(id: Id) -> Id {
    id.with("a role of its own")
}

/// What a look is called for a reader that doesn't see it.
fn says(look: &NewLook) -> String {
    match &look.dash {
        None => tr!("{colour}, solid", colour = of(look.called)),
        Some(dash) => {
            let dash: Vec<String> = dash.iter().map(f64::to_string).collect();
            tr!(
                "{colour}, dashed {pattern}",
                colour = of(look.called),
                pattern = dash.join(" ")
            )
        }
    }
}

impl One<'_, '_> {
    /// What adds one, the last of those to choose from.
    pub(super) fn adds_role(&mut self, ui: &mut Ui) {
        let Some(adding) = &self.form.adding else {
            return;
        };
        let chip = Chip {
            mark: Some(Mark::Plus),
            ..Chip::new(tr!("name one"), adding.on)
        };
        let r = self.chip(ui, chip);
        if r.on_hover_text(tr!("Add one, by a name and a look"))
            .clicked()
        {
            self.form.press_role();
        }
    }

    /// Its name and its look, while the reader adds one.
    pub(super) fn added(&mut self, ui: &mut Ui, did: &mut Did) {
        let Some(adding) = self.form.adding.as_mut().filter(|adding| adding.on) else {
            return;
        };
        ui.add_space(8.0);
        let edit = TextEdit::singleline(&mut adding.label)
            .id(field(self.id))
            .char_limit(LONG)
            .hint_text(of(SUCH))
            .align(Align2::LEFT_CENTER);
        let r = ui.add_sized(vec2(ui.available_width(), 30.0), edit);
        if r.changed() {
            adding.wrong = None;
        }
        let wrong = adding.wrong.clone();
        let (looks, on) = (adding.looks().to_vec(), adding.look);
        icons::named(&r, of(NAMED));
        self.held(&r);
        if r.changed() {
            self.form.wrote();
        }
        if let Some(why) = wrong {
            (r.ctx).accesskit_node_builder(r.id, |n| n.set_invalid(Invalid::True));
            self.says_wrong(ui, &why, r.id);
        }
        if Self::entered(ui, &r) {
            self.done(did);
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            for (k, look) in looks.iter().enumerate() {
                if self.look(ui, look, k == on)
                    && let Some(adding) = &mut self.form.adding
                {
                    adding.look = k;
                }
            }
        });
    }

    /// A short stretch of a trace as `look` draws it. Whether it was pressed.
    fn look(&mut self, ui: &mut Ui, look: &NewLook, on: bool) -> bool {
        let inks = &self.sheet.inks;
        let (rect, r) = ui.allocate_exact_size(CHIP, Sense::click());
        let says = says(look);
        r.widget_info(|| WidgetInfo::selected(Is::RadioButton, ui.is_enabled(), on, &says));
        if r.hovered() {
            ui.painter().rect_filled(rect, 8.0, inks.p.wash);
        }
        // The trace keeps the ground it is read on.
        let edge = match on {
            true => Stroke::new(2.0, inks.p.ink),
            false => Stroke::new(1.0, inks.p.hair),
        };
        (ui.painter()).rect_stroke(rect, 8.0, edge, StrokeKind::Inside);
        let at = egui::Rect::from_center_size(rect.center(), TRACE);
        let step = at.left() + 24.0;
        let line = [
            at.left_bottom(),
            pos2(step, at.bottom()),
            pos2(step, at.top()),
            at.right_top(),
        ];
        if let Some(pen) = self.pen_of(look) {
            along(ui.painter(), &line, &pen);
        }
        self.held(&r);
        self.sheet.inks.focused(ui, &r);
        r.on_hover_text(says).clicked()
    }

    /// The pen of a role with this `look`.
    fn pen_of(&self, look: &NewLook) -> Option<Pen> {
        let inks = &self.sheet.inks;
        let role = Role {
            name: String::new(),
            label: String::new(),
            colour: Some(look.colour.clone()),
            weight: 0.0,
            dash: look.dash.clone(),
        };
        role_pen_of(&[role], "", inks.p, (inks.trace, inks.per_point))
    }
}
