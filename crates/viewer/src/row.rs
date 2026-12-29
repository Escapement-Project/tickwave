//! The entries of a menu.

use eframe::egui::{Button, Ui, Widget};
use escapement_tickwave_egui::controls::menu_item;
use escapement_tickwave_egui::keys::Press;
use escapement_tickwave_egui::{RowEntry, RowWay};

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
    offered(ui, item, off.is_none(), off.or(says))
}

/// `told`'s, for one that says `more` of itself, or of why it isn't `on` where that isn't plain.
pub fn offered(ui: &mut Ui, item: impl Widget, on: bool, more: Option<&str>) -> bool {
    menu_item(ui, on, |ui: &mut Ui| {
        let entry = ui.add(item);
        if entry.gained_focus() {
            entry.scroll_to_me(None);
        }
        match more {
            Some(words) => entry.on_hover_text(words).on_disabled_hover_text(words),
            None => entry,
        }
    })
}

/// An entry of a row's sheet, in the row's menu. What the reader asked for, where it was chosen.
pub fn of_a_row(ui: &mut Ui, entry: &RowEntry<'_>) -> Option<RowWay> {
    let words = Button::new(&*entry.words);
    let more = entry.off.or(entry.says.as_deref());
    let chosen = offered(ui, words, entry.way.is_some(), more);
    entry.way.clone().filter(|_| chosen)
}
