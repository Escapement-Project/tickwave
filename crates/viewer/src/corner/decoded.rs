//! The tick for what was decoded, in the recording that Save or a copy writes, with what that adds to
//! it: in Save's menu and on Send's sheet.

use eframe::egui::{Frame, Label, Margin, RichText, Ui};
use escapement_tickwave_words::{Marked, of, tr_mark};

use crate::annotation_edit::Too;
use crate::capture::Capture;
use crate::lines;

const DECODED_TOO: Marked = tr_mark!("What was decoded too");
const SAYS: Marked = tr_mark!("It then opens with its decoding done");
const WORDS: f32 = 13.0;

/// Lays it out where anything decodes. The line under it is there without words too, so that nothing
/// moves as it gets some.
pub fn tick(ui: &mut Ui, capture: &mut Capture) {
    let Some(Too { mut on, says }) = capture.decoded_too() else {
        return;
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let ticked = ui
            .checkbox(&mut on, of(DECODED_TOO))
            .on_hover_text(of(SAYS));
        if ticked.changed() {
            capture.set_decoded_too(ui.ctx(), on);
        }
        let under_words = Margin {
            left: (ui.spacing().icon_width + ui.spacing().icon_spacing) as i8,
            bottom: 4,
            ..Margin::ZERO
        };
        Frame::NONE.inner_margin(under_words).show(ui, |ui| {
            let words = RichText::new(&says).size(WORDS).weak();
            let line = ui.add(Label::new(words).truncate());
            lines::live(ui, line.id);
        });
    });
}
