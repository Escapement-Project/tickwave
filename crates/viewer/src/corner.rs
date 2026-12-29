//! The recording's own corner, left of its strip: its name, which drops down what it is and what can
//! be done with it, and the eye that a program has read what the window shows; and the settings,
//! which drop down from there too.

pub mod about;
pub mod entries;

use std::path::PathBuf;

use eframe::egui::containers::AreaState;
use eframe::egui::{
    self, Align, Context, FontId, Id, Label, LayerId, Layout, Order, Rect, Response, RichText,
    Role, Sense, TextStyle, TextWrapMode, Ui, UiBuilder, Vec2, WidgetInfo, WidgetText, pos2, vec2,
};
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::icons::{self, Mark, SQUARE};
use escapement_tickwave_egui::sheet::{Sheet, Stands};

use crate::asked::Read;
use crate::capture::Capture;
use crate::command::Command;
use crate::preferences;
use crate::tabs::TabId;

/// How tall what stands in it is.
const TALL: f32 = 28.0;
/// The room in the name's button, before its words and after its arrow, and between those.
const BEFORE: f32 = 6.0;
const AFTER: f32 = 4.0;
const APART: f32 = 5.0;
const ARROW: f32 = 13.0;
/// What it leaves before the strip, and between what stands in it.
const CLEAR: f32 = 8.0;
const GAP: f32 = 4.0;
/// Between a sheet's edge and what it holds, at both sides.
const SIDES: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dropped {
    /// What the recording is.
    About,
    /// Who has read what the window shows.
    Read,
    Settings,
}

/// What it has dropped down, one at a time, from frame to frame.
#[derive(Default)]
pub struct Corner {
    /// The tab and the recording it is of.
    of: Option<(TabId, PathBuf)>,
    open: Option<Dropped>,
    /// The settings have yet to take the focus, and what had it as a key opened them.
    opening: bool,
    back: Option<Id>,
    /// What they drop down from in this frame, and where they stand beside it.
    from: Option<(Response, Rect)>,
}

/// What it is drawn of.
pub struct Of<'a> {
    pub tab: TabId,
    pub capture: &'a mut Capture,
    pub read: &'a Read,
    pub off: entries::Off,
}

impl Corner {
    /// Draws it where the capture last drew its strip, before the capture, so that Tab comes to it
    /// first.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        mut of: Of<'_>,
        pressed: &mut Vec<Command>,
    ) {
        let is = Some((of.tab, of.capture.path()));
        if self.of != is {
            self.of = is;
            self.open = self.open.filter(|open| *open == Dropped::Settings);
        }
        let Some(at) = of.capture.beside() else {
            return;
        };
        // Right of all that stands in it, which stays in sight.
        let stands = at.name.with_max_x(at.name.right() - CLEAR);
        let file = of.capture.name();
        let eye_at = at.name.right() - CLEAR - SQUARE;
        let (name, eye) = over(ui, at.name, "the recording's name", |ui| {
            let room = eye_at - GAP - ui.max_rect().left();
            let name = name(
                ui,
                palette,
                &file,
                (room, self.open == Some(Dropped::About)),
            );
            let said = of.read.said.as_deref();
            (
                name,
                said.map(|said| (eye(ui, palette, eye_at, said), said)),
            )
        });
        if name.clicked() {
            self.toggle(Dropped::About);
        }
        let mut open = self.open == Some(Dropped::About);
        about::show(
            ui.ctx(),
            palette,
            (&name, stands, &mut open),
            &mut of,
            pressed,
        );
        self.keep(Dropped::About, open);
        if let Some((eye, said)) = &eye {
            if eye.clicked() {
                self.toggle(Dropped::Read);
            }
            let mut open = self.open == Some(Dropped::Read);
            let id = Id::unique("who has read what the window shows");
            let sheet = Sheet::new(id, eye, titled("Read by a program"));
            let sheet = sheet.stands(stands, Stands::Beside);
            sheet.show(ui.ctx(), palette, &mut open, |ui| {
                ui.add(Label::new(*said).wrap());
            });
            self.keep(Dropped::Read, open);
        }
        self.from = Some((name, stands));
    }

    fn toggle(&mut self, what: Dropped) {
        self.open = (self.open != Some(what)).then_some(what);
    }

    /// Takes whether `what` is still open once it was shown.
    fn keep(&mut self, what: Dropped, open: bool) {
        if self.open == Some(what) && !open {
            self.open = None;
        }
    }

    /// Has the settings drop down from `by` in this frame, beside `at`: with nothing open there is no
    /// name they could.
    pub fn drops_from(&mut self, by: Response, at: Rect) {
        self.from = Some((by, at));
    }

    /// Drops the settings down, in place of what else is, or puts them away.
    pub fn settings(&mut self, ctx: &Context) {
        // What else had dropped down goes with the focus in it.
        match self.open {
            None => self.back = ctx.memory(egui::Memory::focused),
            Some(Dropped::Settings) => {}
            Some(_) => self.back = None,
        }
        self.toggle(Dropped::Settings);
        self.opening = true;
    }

    pub fn has_settings(&self) -> bool {
        self.open == Some(Dropped::Settings)
    }

    /// Shows them where they are open, over a recording that is still there to use: a choice is
    /// tried on it. After all else, so an Escape that is for something under them is taken first.
    pub fn show_settings(
        &mut self,
        ctx: &Context,
        palette: &Palette,
        settings: &mut preferences::On<'_>,
    ) {
        let Some((by, at)) = self.from.take() else {
            return;
        };
        let mut open = self.has_settings();
        let sheet = Sheet::new(Id::unique("the settings"), &by, titled("Settings"))
            .stands(at, Stands::Beside)
            .wide(preferences::WIDTH + SIDES)
            .lasts(true)
            .back(self.back);
        let opening = std::mem::take(&mut self.opening);
        sheet.show(ctx, palette, &mut open, |ui| settings.show(ui, opening));
        self.keep(Dropped::Settings, open);
    }
}

/// The button that says a program `said` so, its left end at `left`.
fn eye(ui: &mut Ui, p: &Palette, left: f32, said: &str) -> Response {
    let middle = ui.max_rect().center().y;
    let at = Rect::from_min_size(pos2(left, middle - SQUARE / 2.0), Vec2::splat(SQUARE));
    let build = UiBuilder::new().id_salt("eye").max_rect(at);
    icons::plain(&mut ui.new_child(build), p, Mark::Eye, said)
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

/// What a sheet is called, as the name is set.
fn titled(words: &str) -> RichText {
    RichText::new(words).font(FontId::new(15.0, desktop::Role::Instruction.font().family))
}

/// The button that `file`'s name is, short of its extension, cut to `room`.
fn name(ui: &mut Ui, p: &Palette, file: &str, (room, open): (f32, bool)) -> Response {
    let words = file.strip_suffix(".tickwave").unwrap_or(file);
    let font = FontId::new(14.0, desktop::Role::Instruction.font().family);
    let around = BEFORE + APART + ARROW + AFTER;
    let text = WidgetText::from(RichText::new(words).font(font)).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        room - around,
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
