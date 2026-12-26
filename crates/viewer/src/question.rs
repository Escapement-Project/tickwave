//! A question over the window, before what loses something.

use eframe::egui::{Button, Context, Id};
use escapement_tickwave_egui::{Palette, modal};

const WIDTH: f32 = 440.0;

/// Asks `words` with a button for each of `answers`, the last filled. The one pressed, by its
/// place, or `keep`'s where the reader puts the question away.
pub(crate) fn ask(
    ctx: &Context,
    palette: &Palette,
    words: &str,
    answers: &[&str],
    keep: usize,
) -> Option<usize> {
    let shown = modal::show(ctx, palette, Id::unique("a question"), WIDTH, |ui| {
        ui.label(words);
        ui.add_space(8.0);
        modal::buttons(ui, answers, |ui| {
            let mut answer = None;
            for (k, words) in answers.iter().enumerate() {
                let pressed = match k + 1 == answers.len() {
                    true => modal::primary(ui, palette, true, words),
                    false => ui.add(Button::new(*words)),
                };
                if pressed.clicked() {
                    answer = Some(k);
                }
            }
            answer
        })
    });
    shown.inner.or(shown.should_close().then_some(keep))
}
