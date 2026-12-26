//! How the toolbar's wrapping row lays out: its groups, and what a drag does.

use eframe::egui::{self, Ui};

use crate::look;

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
    let on = select.as_deref().copied();
    let pressed = group(ui, "what a drag does", |ui| {
        look::joined(ui, |ui| {
            ["Move", "Select"].map(|words| {
                let this = on.is_ok_and(|select| select == (words == "Select"));
                let button = egui::Button::selectable(this, words)
                    .frame_when_inactive(true)
                    .corner_radius(look::end(ui, words == "Move"));
                let button = ui.add_enabled(on.is_ok(), button);
                match on {
                    Ok(_) => button.clicked(),
                    Err(why) => button.on_disabled_hover_text(*why).clicked(),
                }
            })
        })
    });
    if let Ok(select) = select {
        *select = !pressed[0] && (*select ^ pressed[1]);
    }
}
