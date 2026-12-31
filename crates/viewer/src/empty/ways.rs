//! The ways on from the place to drop a capture on: choosing one, what else can be done about one
//! that didn't open, and going back to what it was opened over.

use eframe::egui::{
    Align, FontId, Layout, Popup, Rect, Response, RichText, Role, Sense, TextWrapMode, Ui,
    UiBuilder, WidgetInfo, WidgetText, pos2, vec2,
};
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::icons::{self, Mark};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use crate::command::{Command, Next};
use crate::row::entry;
use crate::said::Way;
use crate::split::Size;
use crate::{keys, lines};

const CHOOSE: Size = Size {
    tall: 38.0,
    words: 16.0,
    pad: 18.0,
    more: 32.0,
    arrow: 14.0,
    edged: false,
};
/// Beside another way on.
const CHOOSE_ELSE: Size = Size {
    edged: true,
    ..CHOOSE
};
pub const TALL: f32 = CHOOSE.tall;
const FILES: Marked = tr_mark!("Choose files");
/// Between two that stand side by side, or one over the other.
const BESIDE: f32 = 10.0;
/// The way back: how tall it is, the room at its sides, its words and what is drawn before them.
const BACK: f32 = 32.0;
const AT_SIDES: f32 = 12.0;
const WORDS: f32 = 15.0;
const MARK: f32 = 14.0;
const AFTER_MARK: f32 = 7.0;

/// What else can be done about one that didn't open.
#[derive(Clone, Copy)]
pub enum First {
    /// The folder that Logic 2 has written it to.
    Folder,
    Way(Way),
}

impl First {
    fn words(self) -> &'static str {
        match self {
            First::Folder => tr!("Choose the folder it wrote"),
            First::Way(way) => way.words(),
        }
    }

    fn does(self) -> Command {
        match self {
            First::Folder => Command::Open(Next::Folder),
            First::Way(way) => way.does(),
        }
    }
}

/// How tall they are, `first` among them.
pub fn height(ui: &Ui, first: Option<First>) -> f32 {
    match first.is_some_and(|first| !side_by_side(ui, first)) {
        true => 2.0 * TALL + BESIDE,
        false => TALL,
    }
}

fn wide(ui: &Ui, first: First) -> f32 {
    CHOOSE.wide(ui, first.words()) + BESIDE + CHOOSE.wide(ui, of(FILES)) + CHOOSE.more
}

fn side_by_side(ui: &Ui, first: First) -> bool {
    wide(ui, first) <= ui.available_width()
}

/// Lays them out in the middle of `ui`: `first`, where there is that, and the ways to choose
/// something else. They take a press where the window is `idle`.
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    (first, idle): (Option<First>, bool),
    pressed: &mut Vec<Command>,
) {
    let Some(way) = first else {
        return choose(ui, p, (&CHOOSE, idle), pressed);
    };
    let layout = match side_by_side(ui, way) {
        true => Layout::left_to_right(Align::Center),
        false => Layout::top_down(Align::Center),
    };
    let across = wide(ui, way).min(ui.available_width());
    let (_, at) = ui.allocate_space(vec2(across, height(ui, first)));
    let ui = &mut ui.new_child(UiBuilder::new().max_rect(at).layout(layout));
    ui.spacing_mut().item_spacing = vec2(BESIDE, BESIDE);
    if one(ui, p, way, idle).clicked() {
        pressed.push(way.does());
    }
    choose(ui, p, (&CHOOSE_ELSE, idle), pressed);
}

fn one(ui: &mut Ui, p: &Palette, first: First, idle: bool) -> Response {
    let words = first.words();
    let (id, at) = ui.allocate_space(vec2(CHOOSE.wide(ui, words), CHOOSE.tall));
    let ui = &mut ui.new_child(UiBuilder::new().id_salt(id).max_rect(at));
    if !idle {
        ui.disable();
    }
    let button = CHOOSE.button(ui, p, (id, at), words, false);
    let says = match first {
        First::Folder => None,
        First::Way(way) => way.off().map(of).or(way.says()),
    };
    match says {
        Some(says) => button.on_hover_text(says).on_disabled_hover_text(says),
        None => button,
    }
}

/// The button that chooses files, and behind its ▾ the one for a folder.
fn choose(ui: &mut Ui, p: &Palette, (size, idle): (&Size, bool), pressed: &mut Vec<Command>) {
    let wide = size.wide(ui, of(FILES));
    let (id, at) = ui.allocate_space(vec2(wide + size.more, size.tall));
    let (files, more) = at.split_left_right_at_x(at.left() + wide);
    let ui = &mut ui.new_child(UiBuilder::new().id_salt(id).max_rect(at));
    if !idle {
        ui.disable();
    }
    let button = size.button(ui, p, (id.with("files"), files), of(FILES), true);
    let button = button.on_hover_text(keys::OPEN.text(ui.ctx()));
    if button.clicked() {
        pressed.push(Command::Open(Next::Pick));
    }
    let more = size.arrow(ui, p, (id.with("more"), more), tr!("More ways to choose"));
    let menu = Popup::menu(&more).show(|ui| entry(ui, tr!("Choose a folder"), None, None, None));
    if menu.is_some_and(|chosen| chosen.inner) {
        more.request_focus();
        pressed.push(Command::Open(Next::Folder));
    }
}

/// The way back to what is called `to`, in the middle of `ui`.
pub fn back(ui: &mut Ui, p: &Palette, to: &str, pressed: &mut Vec<Command>) {
    let font = FontId::new(WORDS, desktop::Role::Body.font().family);
    let before = AT_SIDES + MARK + AFTER_MARK;
    let most = ui.available_width() - before - AT_SIDES;
    let line = WidgetText::from(RichText::new(to).font(font.clone()).color(p.ink));
    let line = line.into_galley(ui, Some(TextWrapMode::Truncate), most, font);
    let size = vec2(before + line.size().x + AT_SIDES, BACK);
    let (_, row) = ui.allocate_space(vec2(ui.available_width(), BACK));
    let at = Rect::from_center_size(row.center(), size);
    let r = lines::in_sight(ui.interact(at, ui.scope_id().with("back"), Sense::click()));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), to));
    if ui.is_enabled() && (r.hovered() || r.is_pointer_button_down_on()) {
        ui.painter().rect_filled(at, 6, p.wash);
    }
    let middle = pos2(at.left() + AT_SIDES + MARK / 2.0, at.center().y);
    icons::sized(ui.painter(), (Mark::Back, MARK), middle, p.ink);
    let corner = pos2(at.left() + before, at.center().y - line.size().y / 2.0);
    ui.painter().galley(corner, line, p.ink);
    if r.clicked() {
        pressed.push(Command::Back);
    }
}
