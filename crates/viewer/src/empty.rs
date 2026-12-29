//! A tab with nothing open: what can be opened and how, what was opened last, and at its foot what a
//! recording's name drops down of the program itself.

use eframe::egui::{
    Align, Button, Label, Layout, Rect, Response, RichText, ScrollArea, TextStyle, Ui, UiBuilder,
    Vec2, vec2,
};
use escapement_tickwave_desktop::{Role, text};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::keys::Press;

use crate::command::{Command, Next};
use crate::help::Page;
use crate::keys;
use crate::lines::{self, text_width};
use crate::links::{self, ABOUT, DOCUMENTS, link, links};
use crate::recent::{MOST, Recent};
use crate::said::{Said, Way};
use crate::told::offered;

/// The most its words take across.
pub const WIDTH: f32 = 560.0;
/// What it says opens: the Open page's words.
pub const HINT: &str = "Choose Open… or drop files here: a .tickwave recording, with its sidecar's \
                    .toml and .jsonl files if it has them. Or convert a capture: a Saleae \
                    export's folder, a sigrok .sr file, or a .vcd or .csv file. A folder or a \
                    .zip of any of these opens too.";
/// The room round what one of the list is called, between those, and over the ways to open.
const AROUND: Vec2 = vec2(8.0, 5.0);
const APART: f32 = 2.0;
const BEFORE: f32 = 12.0;
/// How tall its foot is, and what stands there before the links.
const FOOT: f32 = 32.0;
/// About how tall what is said of an open is, with its button.
const LINES: f32 = 54.0;
const SETTINGS: &str = "Settings…";
const KEYS: &str = "Keys";

pub struct On<'a> {
    /// What there is to say, and what the reader can do about it.
    pub said: Option<(Said, Option<Way>)>,
    pub recent: &'a mut Recent,
    /// Nothing waits on the reader or is under way: it takes a press.
    pub idle: bool,
    /// Something opens in it: that is all there is to say.
    pub opening: bool,
}

/// Lays it out, and gives what the settings drop down from there, and what they stand beside.
pub fn show(ui: &mut Ui, p: &Palette, on: On<'_>, pressed: &mut Vec<Command>) -> (Response, Rect) {
    let all = ui.max_rect();
    let (above, foot) = all.split_top_bottom_at_y((all.bottom() - FOOT).max(all.top()));
    on.recent.follow(ui.ctx());
    let build = UiBuilder::new().id_salt("what opens").max_rect(above);
    ui.scope_builder(build, |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let middle = Layout::top_down(Align::Center);
            ui.with_layout(middle, |ui| match on.opening {
                true => {
                    ui.add_space((ui.available_height() - LINES).max(0.0) / 2.0);
                    says(ui, &on.said, pressed);
                }
                false => what_opens(ui, &on, pressed),
            });
        })
    });
    let column = Vec2::new(WIDTH.min(all.width()), all.height());
    let column = Rect::from_center_size(all.center(), column);
    (the_foot(ui, p, foot, pressed), column)
}

fn what_opens(ui: &mut Ui, on: &On<'_>, pressed: &mut Vec<Command>) {
    // The words stand where a full list leaves them: they hold still as it gets shorter.
    let row = ui.text_style_height(&TextStyle::Body) + 2.0 * AROUND.y + APART;
    let list = match on.recent.began {
        true => (MOST + 2) as f32 * row,
        false => 0.0,
    };
    let open = row + BEFORE;
    let above = (ui.available_height() - 50.0 - open - list).max(0.0) / 2.0;
    let width = WIDTH.min(ui.available_width());
    ui.add_space(above);
    ui.label(text(Role::Title, "Open a capture"));
    let middle = Layout::top_down(Align::Center);
    ui.allocate_ui_with_layout(vec2(width, 0.0), middle, |ui| {
        ui.add(Label::new(HINT).wrap())
    });
    ui.add_space(BEFORE);
    ways(ui, on.idle, pressed);
    if !on.recent.is_empty() {
        ui.add_space(16.0);
        let rows = Layout::top_down_justified(Align::Min);
        ui.allocate_ui_with_layout(vec2(width, 0.0), rows, |ui| {
            ui.spacing_mut().button_padding = AROUND;
            ui.spacing_mut().item_spacing.y = APART;
            ui.horizontal(|ui| {
                ui.add_space(AROUND.x);
                ui.label(text(Role::Label, "Open recent"));
            });
            on.recent.entries(ui, pressed, |ui, words, says| {
                let button = Button::new(words).frame_when_inactive(false).truncate();
                let button = ui.add_enabled(on.idle, button);
                button.on_hover_text(says).clicked()
            });
        });
    }
    ui.add_space(12.0);
    says(ui, &on.said, pressed);
}

/// What is `said`, and the button for what the reader can do about it.
fn says(ui: &mut Ui, said: &Option<(Said, Option<Way>)>, pressed: &mut Vec<Command>) {
    let Some((said, way)) = said else {
        return;
    };
    let width = WIDTH.min(ui.available_width());
    let middle = Layout::top_down(Align::Center);
    ui.allocate_ui_with_layout(vec2(width, 0.0), middle, |ui| {
        let words = RichText::new(said.words());
        let words = match said {
            Said::Problem(_) => words.color(ui.visuals().error_fg_color),
            _ => words,
        };
        let line = ui.add(Label::new(words).wrap());
        lines::live(ui, line.id);
        if let &Some(way) = way {
            ui.add_space(4.0);
            pressed.extend(offered(ui, way));
        }
    });
}

/// The ways to choose what opens, side by side in the middle.
fn ways(ui: &mut Ui, idle: bool, pressed: &mut Vec<Command>) {
    let ways: [(&str, Option<Press>, Command); 3] = [
        ("Open…", Some(keys::OPEN), Command::Open(Next::Pick)),
        ("Open a folder…", None, Command::Open(Next::Folder)),
        ("Open an address…", Some(keys::ADDRESS), Command::Address),
    ];
    // What egui sets a button's words in, whatever the style has for them.
    let font = TextStyle::Body.resolve(ui.style());
    let around = 2.0 * ui.spacing().button_padding.x;
    let gap = ui.spacing().item_spacing.x;
    let widths = ways.iter().map(|(words, ..)| text_width(ui, words, &font));
    let wide: f32 = widths.map(|w| w.ceil() + around + gap).sum();
    let row = Layout::left_to_right(Align::Center);
    ui.allocate_ui_with_layout(vec2(wide - gap, 0.0), row, |ui| {
        for (words, key, does) in ways {
            let mut way = ui.add_enabled(idle, Button::new(words));
            if let Some(key) = key {
                way = way.on_hover_text(key.text(ui.ctx()));
            }
            if way.clicked() {
                pressed.push(does);
            }
        }
    });
}

/// The settings, every key, the documentation and About, which stand still whatever is over them.
/// Gives the first.
fn the_foot(ui: &mut Ui, p: &Palette, at: Rect, pressed: &mut Vec<Command>) -> Response {
    let font = TextStyle::Body.resolve(ui.style());
    let words = [SETTINGS, KEYS, DOCUMENTS, ABOUT];
    let wide: f32 = words.map(|words| text_width(ui, words, &font)).iter().sum();
    let wide = wide + (words.len() - 1) as f32 * links::APART;
    let left = (at.center().x - wide / 2.0).max(at.left());
    let build = UiBuilder::new()
        .id_salt("the foot")
        .max_rect(at.with_min_x(left))
        .layout(Layout::left_to_right(Align::Center));
    let laid = ui.scope_builder(build, |ui| {
        ui.spacing_mut().item_spacing.x = links::APART;
        let settings = link(ui, p, SETTINGS).on_hover_text(keys::SETTINGS.text(ui.ctx()));
        if settings.clicked() {
            pressed.push(Command::Settings);
        }
        let every = link(ui, p, KEYS).on_hover_text(keys::EVERY.text(ui.ctx()));
        if every.clicked() {
            pressed.push(Command::Help(Page::Keys));
        }
        links(ui, p, pressed);
        settings
    });
    laid.inner
}
