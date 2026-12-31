//! The entries of a menu.

use eframe::egui::{Button, Role, Ui, Widget, WidgetInfo};
use escapement_tickwave_egui::controls::menu_item;
use escapement_tickwave_egui::keys::Press;
use escapement_tickwave_egui::{RowEntry, RowWay};
use escapement_tickwave_words::of;

use crate::lines;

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
    offered(ui, item, off.is_none(), off.map(of).or(says))
}

/// `told`'s, for one that says `more` of itself, or of why it isn't `on` where that isn't plain.
pub fn offered(ui: &mut Ui, item: impl Widget, on: bool, more: Option<&str>) -> bool {
    menu_item(ui, on, |ui: &mut Ui| {
        let entry = lines::in_sight(ui.add(item));
        match more {
            Some(words) => entry.on_hover_text(words).on_disabled_hover_text(words),
            None => entry,
        }
    })
}

/// An entry of a row's sheet, in the row's menu. What the reader asked for, where it was chosen.
pub fn of_a_row(ui: &mut Ui, entry: &RowEntry<'_>) -> Option<RowWay> {
    let whole = entry.whole.as_deref();
    let words = |ui: &mut Ui| {
        let on = ui.is_enabled();
        let r = ui.add(Button::new(&*entry.words));
        let said = whole.unwrap_or(&entry.words);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, on, said));
        r
    };
    let more = entry.off.map(of).or(entry.says.as_deref()).or(whole);
    let chosen = offered(ui, words, entry.way.is_some(), more);
    entry.way.clone().filter(|_| chosen)
}
