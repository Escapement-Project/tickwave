//! The recording's own corner, left of its strip: its name, which drops down what it is.

pub mod about;

use std::path::PathBuf;

use eframe::egui::containers::AreaState;
use eframe::egui::{
    Align, FontId, Id, LayerId, Layout, Order, Rect, Response, RichText, Role, Sense, TextStyle,
    TextWrapMode, Ui, UiBuilder, WidgetInfo, WidgetText, pos2, vec2,
};
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::icons::{self, Mark};

use crate::capture::Capture;
use crate::tabs::TabId;

/// How tall what stands in it is.
const TALL: f32 = 28.0;
/// The room in the name's button, before its words and after its arrow, and between those.
const BEFORE: f32 = 6.0;
const AFTER: f32 = 4.0;
const APART: f32 = 5.0;
const ARROW: f32 = 13.0;
/// What it leaves before the strip.
const CLEAR: f32 = 8.0;

/// What it has dropped down, from frame to frame.
#[derive(Default)]
pub struct Corner {
    /// The tab and the recording it is of.
    of: Option<(TabId, PathBuf)>,
    about: bool,
}

impl Corner {
    /// Draws it for the `capture` in `tab`, where that last drew its strip; `read` says when a
    /// program read what the window shows. Before the capture, so that Tab comes to it first.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        (tab, capture): (TabId, &mut Capture),
        read: &str,
    ) {
        let of = Some((tab, capture.path()));
        if self.of != of {
            *self = Self {
                of,
                ..Self::default()
            };
        }
        let Some(at) = capture.beside() else {
            return;
        };
        let file = capture.name();
        let name = over(ui, at.name, "the recording's name", |ui| {
            name(ui, palette, &file, self.about)
        });
        if name.clicked() {
            self.about = !self.about;
        }
        about::show(
            ui.ctx(),
            palette,
            (&name, &mut self.about),
            &file,
            (capture, read),
        );
    }
}

/// What `add` lays out from the left end of `at`, on a layer over the recording's, which is drawn
/// after it and would have its pointer, and under all that drops down.
fn over<R>(ui: &mut Ui, at: Rect, salt: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let layer = LayerId::new(Order::Background, Id::unique(salt));
    let state = AreaState {
        pivot_pos: Some(at.min),
        size: Some(at.size()),
        ..AreaState::default()
    };
    ui.memory_mut(|m| {
        m.areas_mut().set_state(layer, state);
        m.areas_mut().set_sublayer(LayerId::background(), layer);
    });
    let inside = UiBuilder::new()
        .id_salt(salt)
        .layer_id(layer)
        .max_rect(at)
        .layout(Layout::left_to_right(Align::Center));
    add(&mut ui.new_child(inside))
}

/// The button that `file`'s name is, short of its extension, cut to the room there is.
fn name(ui: &mut Ui, p: &Palette, file: &str, open: bool) -> Response {
    let words = file.strip_suffix(".tickwave").unwrap_or(file);
    let font = FontId::new(14.0, desktop::Role::Instruction.font().family);
    let around = BEFORE + APART + ARROW + AFTER;
    let text = WidgetText::from(RichText::new(words).font(font)).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        ui.available_width() - CLEAR - around,
        TextStyle::Button,
    );
    let size = vec2(text.size().x + around, TALL);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, words));
    ui.ctx()
        .accesskit_node_builder(r.id, |n| n.set_expanded(open));
    if open || r.hovered() || r.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 6.0, p.wash);
    }
    let arrow = pos2(rect.right() - AFTER - ARROW / 2.0, rect.center().y);
    icons::sized(ui.painter(), (Mark::Down, ARROW), arrow, p.ink);
    let at = pos2(rect.left() + BEFORE, rect.center().y - text.size().y / 2.0);
    ui.painter().galley(at, text, p.ink);
    r.on_hover_text(format!("{file}: what it is, and what to do with it"))
}
