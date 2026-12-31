//! The figures a note states of its own, on its form: a line for each, and one more that is empty.

use egui::accesskit::Invalid;
use egui::{Align2, Id, Response, RichText, TextEdit, Ui, vec2};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use super::One;
use crate::shelf::Did;
use crate::shelf::icons::{self, Mark};
use crate::shelf::writing::{At, Line, Part};

const TALL: f32 = 30.0;
const BETWEEN: f32 = 5.0;
const NAMES: Marked = tr_mark!("Lower-case letters, digits and _, starting with a letter");
const FIGURES: Marked = tr_mark!("A number, then a space and its unit where it has one");

/// What the reader did in one line.
#[derive(Default)]
struct In {
    wrote: bool,
    entered: bool,
    taken: bool,
}

/// The id of the field `part` of the line `key`, of a form of this `id`.
pub(super) fn field((key, part): At, id: Id) -> Id {
    id.with(("a figure of its own", key, part == Part::Name))
}

impl One<'_, '_> {
    pub(super) fn stated(&mut self, ui: &mut Ui, did: &mut Did) {
        let of = self.form.stated.lines().len();
        let (mut wrote, mut entered, mut taken) = (false, false, None);
        for k in 0..of {
            let got = self.line(ui, k, k + 1 == of);
            wrote |= got.wrote;
            entered |= got.entered;
            if got.taken {
                taken = Some(self.form.stated.lines()[k].key);
            }
        }
        if wrote {
            self.form.stated.changed();
            self.form.wrote();
        }
        if let Some(key) = taken {
            self.form.take_figure(key);
        }
        if entered {
            self.done(did);
        }
    }

    /// The line at place `k`, the `last` one empty with nothing to take out.
    fn line(&mut self, ui: &mut Ui, k: usize, last: bool) -> In {
        let p = self.sheet.inks.p;
        let mut got = In::default();
        let wide = (ui.available_width() - icons::SQUARE - 2.0 * BETWEEN) / 2.0;
        let key = self.form.stated.lines()[k].key;
        let row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = BETWEEN;
            let parts = [
                (Part::Name, tr!("name"), tr!("The figure's name"), of(NAMES)),
                (Part::Is, "50 MHz", tr!("What it is"), of(FIGURES)),
            ];
            for (part, such, called, tip) in parts {
                let id = field((key, part), self.id);
                let line = &mut self.form.stated.lines()[k];
                let text = match part {
                    Part::Name => &mut line.name,
                    Part::Is => &mut line.is,
                };
                let edit = TextEdit::singleline(text)
                    .id(id)
                    .font(p.figures.clone())
                    .hint_text(RichText::new(such).font(p.figures.clone()))
                    .align(Align2::LEFT_CENTER);
                let r = ui.add_sized(vec2(wide, TALL), edit).on_hover_text(tip);
                wrong_or_not(&r, line, part);
                icons::named(&r, called);
                if r.changed() {
                    line.wrong = None;
                    got.wrote = true;
                }
                self.held(&r);
                got.entered |= Self::entered(ui, &r);
            }
            if last {
                ui.add_space(icons::SQUARE);
            } else {
                got.taken = icons::plain(ui, p, Mark::Shut, tr!("Take the figure out")).clicked();
            }
        });
        let line = &self.form.stated.lines()[k];
        if let Some((_, why)) = &line.wrong {
            let (why, of) = (why.clone(), row.response.id);
            self.says_wrong(ui, &why, of);
        }
        ui.add_space(BETWEEN);
        got
    }
}

/// Tells a reader that doesn't see it whether the field `r` is the wrong one of its `line`.
fn wrong_or_not(r: &Response, line: &Line, part: Part) {
    if line.wrong.as_ref().is_some_and(|(of, _)| *of == part) {
        (r.ctx).accesskit_node_builder(r.id, |n| n.set_invalid(Invalid::True));
    }
}
