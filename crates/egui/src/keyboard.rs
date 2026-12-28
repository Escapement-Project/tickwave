//! What the keyboard did last, for the keys hint, and the arrows a text naming keys draws.

use egui::{Context, FontId, RawInput, Ui};

/// The arrows a text names keys with, where its font draws them.
pub(crate) const ARROWS: &str = "←→↑↓";

/// Whether the last input was a pointer press rather than a key press or an AccessKit action, as
/// a page's `:focus-visible` follows: read from each frame's input before any widget takes from it.
///
/// The desktop face's focus ring follows the same rule through its own copy, `LastInput` in
/// crates/desktop/src/style.rs, as this crate doesn't depend on that one: change the two together.
#[derive(Default)]
struct LastInput {
    pointer: bool,
}

impl egui::plugin::Plugin for LastInput {
    fn debug_name(&self) -> &'static str {
        "tickwave last input"
    }

    fn input_hook(&mut self, _: &Context, input: &mut RawInput) {
        for event in &input.events {
            match event {
                egui::Event::Key { pressed: true, .. } | egui::Event::AccessKitActionRequest(_) => {
                    self.pointer = false;
                }
                egui::Event::PointerButton { pressed: true, .. } => self.pointer = true,
                _ => {}
            }
        }
    }
}

/// Whether the keyboard or an AccessKit action gave the last input, not a pointer press. The
/// first call watches the input from the next frame on, and says so of none before.
pub(crate) fn keyboard_last(ctx: &Context) -> bool {
    match ctx.with_plugin(|last: &mut LastInput| last.pointer) {
        Some(pointer) => !pointer,
        None => {
            ctx.add_plugin(LastInput::default());
            true
        }
    }
}

/// Whether letters are keys now, not typed into a field or taken by a menu or a dialog.
pub(crate) fn letters(ctx: &Context) -> bool {
    !(ctx.text_edit_focused()
        || egui::Popup::is_any_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some()))
}

/// Whether `font` draws every arrow: a text naming keys says them in words where it doesn't, as
/// egui's own fonts don't.
pub(crate) fn draws_arrows(ui: &Ui, font: &FontId) -> bool {
    ui.fonts_mut(|f| f.has_glyphs(font, ARROWS))
}
