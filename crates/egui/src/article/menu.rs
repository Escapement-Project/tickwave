//! What a right click offers in an article: to copy what was pressed, or its citation.

use egui::{Align, Context, Id, LayerId, Layout, Popup, PopupKind, Pos2, SetOpenCommand};
use escapement_tickwave_words::tr;

use super::Article;
use crate::controls::menu_item;
use crate::graph::Shown;

/// The one open, or opening.
pub(super) struct Menu {
    at: Pos2,
    says: String,
    citation: String,
    opens: bool,
}

impl Article {
    /// Opens the menu that the reader asked for in this frame, on the plot or on the note's card at
    /// `card`.
    pub(super) fn ask_menu(&mut self, ctx: &Context, shown: &Shown, card: Option<Pos2>) {
        let item = self.decoded.as_mut().and_then(|(_, s)| s.take_menu());
        let pointed = || ctx.pointer_interact_pos();
        let noted = match (&shown.menu_note, card) {
            (Some(note), _) => pointed().map(|at| (at, note.id.as_str())),
            (None, Some(at)) => self.stands.note().map(|id| (at, id)),
            (None, None) => None,
        };
        let (at, says, citation) = match (item, noted) {
            (Some(menu), _) => (menu.at, menu.item.label, menu.item.citation),
            (None, Some((at, id))) => (at, self.notes.words(id), id.to_owned()),
            (None, None) => return,
        };
        self.menu = Some(Menu {
            at,
            says,
            citation,
            opens: true,
        });
    }

    pub(super) fn show_menu(&mut self, ctx: &Context) {
        let Some(menu) = &mut self.menu else {
            return;
        };
        let opens = std::mem::take(&mut menu.opens);
        let id = Id::unique(("tickwave article's menu", self.viewer.id()));
        let popup = Popup::new(id, ctx.clone(), menu.at, LayerId::background())
            .kind(PopupKind::Menu)
            .layout(Layout::top_down_justified(Align::Min))
            .style(egui::containers::menu::menu_style)
            .open_memory(opens.then_some(SetOpenCommand::Bool(true)));
        let shown = popup.show(|ui| {
            if menu_item(ui, true, egui::Button::new(tr!("Copy"))) {
                ctx.copy_text(menu.says.clone());
            }
            if menu_item(ui, true, egui::Button::new(tr!("Copy its citation"))) {
                ctx.copy_text(menu.citation.clone());
            }
        });
        if shown.is_none() {
            self.menu = None;
        }
    }
}
