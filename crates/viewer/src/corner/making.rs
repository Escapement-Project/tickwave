//! The name of the recording that Save is to make of a capture or a merge, where a recording's own
//! name stands: a field, and the button that drops down what the capture is.

use eframe::egui::{Align2, Key, Response, TextEdit, Ui, vec2};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::icons::{self, Mark, SQUARE};
use escapement_tickwave_words::{Marked, of, tr_mark};

use super::{GAP, Named, TALL, name_font};
use crate::capture::Capture;
use crate::keys::{self, VIEWS};
use crate::lines;

const NAME: Marked = tr_mark!("Save it as");

/// Lays it out in the room of `named` where `capture` isn't a recording yet: the button, and whether
/// the field asks for Save.
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    named: &Named<'_>,
    capture: &mut Capture,
) -> Option<(Response, bool)> {
    let idle = !capture.saving();
    let shaping = capture.stage.shaping_mut()?;
    ui.spacing_mut().item_spacing.x = GAP;
    let wide = named.room - GAP - SQUARE;
    let field = ui.add_enabled_ui(idle, |ui| {
        let (text, own) = shaping.save_as();
        let edit = TextEdit::singleline(text).font(name_font()).hint_text(own);
        ui.add_sized(vec2(wide, TALL), edit.align(Align2::LEFT_CENTER))
    });
    let field = field.inner.on_hover_text(of(NAME));
    lines::named(ui, &field, of(NAME));
    let saves = field.lost_focus() && VIEWS.pressed(ui.ctx(), keys::FORM, Key::Enter);
    let drops = icons::plain(ui, p, Mark::Down, &named.says());
    let open = named.open;
    ui.ctx()
        .accesskit_node_builder(drops.id, |n| n.set_expanded(open));
    Some((drops, saves))
}
