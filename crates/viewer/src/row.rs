//! What the toolbar's wrapping row and the menus lay out: its groups, what a drag does, and a
//! menu's entries.

use eframe::egui::{self, Button, Ui, Widget};
use escapement_tickwave_egui::controls::{either, menu_item};
use escapement_tickwave_egui::keys::Press;

/// What `add` lays out, as one group of a wrapping row: its controls stay on one row, lined up
/// with the row's controls so far. Where the room left on the row is less than the group took as
/// last laid out, the group starts the next row; where that changes how it lies, the frame is laid
/// out again before it shows.
pub(crate) fn group<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = ui.make_persistent_id(("toolbar group", name));
    let last = ui.ctx().data(|d| d.get_temp::<f32>(id));
    let first = ui.cursor().min.x <= ui.max_rect().min.x;
    let room = ui.available_size_before_wrap().x;
    let wraps = |width: f32| !first && width > room;
    let wrapped = last.is_some_and(wraps);
    if wrapped {
        ui.end_row();
    }
    // As tall as the row so far, so its controls line up with those; a row it starts takes its
    // height from it.
    let row = Some(ui.cursor().height()).filter(|h| h.is_finite() && *h > 0.0);
    let height = row.unwrap_or(ui.spacing().interact_size.y);
    let size = egui::vec2(ui.available_size_before_wrap().x, height);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let laid = ui.allocate_ui_with_layout(size, layout, add);
    let took = laid.response.rect.width();
    if last != Some(took) {
        ui.ctx().data_mut(|d| d.insert_temp(id, took));
        if wraps(took) != wrapped {
            ui.ctx().request_discard("a toolbar group's place changed");
        }
    }
    laid.inner
}

/// What a drag on the plot does, as two joined buttons: moves it, or selects, where `select` says
/// so. Select pressed again goes back to Move. Both are off where `select` says why.
pub(crate) fn drags(ui: &mut Ui, select: Result<&mut bool, &str>) {
    group(ui, "what a drag does", |ui| {
        either(ui, ["Move", "Select"], select);
    });
}

/// An entry of a menu: its words, the key that does the same, what it does where the words don't
/// say, and why it is off, where it is. Whether it was chosen.
pub fn entry(
    ui: &mut Ui,
    words: &str,
    key: Option<Press>,
    says: Option<&str>,
    off: Option<&str>,
) -> bool {
    let mut button = Button::new(words);
    if let Some(key) = key {
        button = button.shortcut_text(key.text(ui.ctx()));
    }
    told(ui, button, says, off)
}

/// `entry`'s, whatever `item` draws it.
pub fn told(ui: &mut Ui, item: impl Widget, says: Option<&str>, off: Option<&str>) -> bool {
    menu_item(ui, off.is_none(), |ui: &mut Ui| {
        let entry = ui.add(item);
        if entry.gained_focus() {
            entry.scroll_to_me(None);
        }
        match off.or(says) {
            Some(words) => entry.on_hover_text(words).on_disabled_hover_text(words),
            None => entry,
        }
    })
}
