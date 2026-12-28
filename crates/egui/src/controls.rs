//! Controls a view and its host make alike: buttons joined at their edges, a menu's items, signs that
//! draw whatever the host's font holds, and a region that is one Tab stop.

use egui::{Button, CornerRadius, FontFamily, Response, RichText, Ui, Widget, WidgetText};
#[cfg(feature = "decode")]
use egui::{EventFilter, Role, Sense, TextStyle, TextWrapMode, UiBuilder, WidgetInfo};

use crate::modal::words_font;

/// Whether the item `item` of the menu `ui` is in was chosen this frame, which closes the menu:
/// egui's own closes on a click alone, and stays open where a key presses an item. `Decode::menu`'s
/// items do so, and a host's beside them can.
pub fn menu_item(ui: &mut Ui, enabled: bool, item: impl Widget) -> bool {
    let clicked = ui.add_enabled(enabled, item).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// Lays out what `add` does as controls joined at their edges, on one row.
pub fn joined<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        // Two edges between them are one.
        ui.spacing_mut().item_spacing.x = -1.0;
        add(ui)
    })
    .inner
}

/// The corners of a joined control: rounded at the end it is at, the `first` or the last.
pub fn end(ui: &Ui, first: bool) -> CornerRadius {
    let r = ui.visuals().widgets.inactive.corner_radius;
    match first {
        true => CornerRadius { ne: 0, se: 0, ..r },
        false => CornerRadius { nw: 0, sw: 0, ..r },
    }
}

/// Two joined buttons, one of them on: the second where `second` says so, else the first. The
/// second pressed again goes back to the first. Both are off where `second` says why.
pub fn either(ui: &mut Ui, words: [&str; 2], second: Result<&mut bool, &str>) {
    let on = second.as_deref().copied();
    let pressed = joined(ui, |ui| {
        [false, true].map(|this| {
            let button = Button::selectable(on == Ok(this), words[usize::from(this)])
                .frame_when_inactive(true)
                .corner_radius(end(ui, !this));
            let button = ui.add_enabled(on.is_ok(), button);
            match on {
                Ok(_) => button.clicked(),
                Err(why) => button.on_disabled_hover_text(*why).clicked(),
            }
        })
    });
    if let Ok(second) = second {
        *second = !pressed[0] && (*second ^ pressed[1]);
    }
}

/// `words` with one of the signs ⋯, ◂, ▸ and ▾, which not every host's own font has: in monospace
/// where it lacks one, so that no box is drawn.
pub(crate) fn signed(ui: &Ui, words: impl Into<String>) -> WidgetText {
    let words = words.into();
    let mut font = words_font(ui);
    let (has, height) = ui.fonts_mut(|f| (f.has_glyphs(&font, &words), f.row_height(&font)));
    if has {
        return words.into();
    }
    font.family = FontFamily::Monospace;
    let text = RichText::new(words).font(font);
    text.line_height(Some(height)).into()
}

/// How wide a button is that says `words`, `signed`.
#[cfg(feature = "decode")]
pub(crate) fn signed_width(ui: &Ui, words: &str) -> f32 {
    let words = signed(ui, words);
    let wrap = Some(TextWrapMode::Extend);
    let galley = words.into_galley(ui, wrap, f32::INFINITY, TextStyle::Button);
    galley.size().x.ceil() + 2.0 * ui.spacing().button_padding.x
}

/// The button that goes back to what a part has the place of: `to`, "list".
pub fn back_to(ui: &mut Ui, to: &str) -> Response {
    ui.add(Button::new(signed(ui, back_words(to))))
}

pub(crate) fn back_words(to: &str) -> String {
    format!("◂ Back to the {to}")
}

/// A region that scrolls, `role` named `name`: one Tab stop, which keeps the arrow keys while it has
/// the focus. `add` is given its id and whether it has the focus, and says whether a press on a row
/// of it gives it the focus.
#[cfg(feature = "decode")]
pub(crate) fn region<R>(
    ui: &mut Ui,
    salt: impl egui::AsIdSalt,
    (role, name): (Role, &str),
    add: impl FnOnce(&mut Ui, egui::Id, bool) -> (bool, R),
) -> R {
    // Whatever is drawn before it, it is the same one, and keeps the focus.
    let region = UiBuilder::new()
        .scope_id(ui.scope_id().with(salt))
        .sense(Sense::focusable_noninteractive())
        .accessibility_role(role);
    let shown = ui.scope_builder(region, |ui| {
        let id = ui.unique_id();
        let focused = ui.memory(|m| m.has_focus(id));
        if focused {
            let filter = EventFilter {
                vertical_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        }
        add(ui, id, focused)
    });
    let (pressed, inner) = shown.inner;
    let r = &shown.response;
    r.widget_info(|| WidgetInfo::labeled(role, true, name));
    // After the region's own response, which a press on a row, not on it, lets go of the focus.
    if pressed {
        r.request_focus();
    }
    inner
}
