//! The recordings of a set, in the place to drop another on, for the reader to open one of them.

use eframe::egui::{
    Align, Label, Layout, RichText, TextStyle, TextWrapMode, Ui, UiBuilder, WidgetText, vec2,
};
use escapement_tickwave_egui::Palette;

use super::ones::{self, One};
use super::ways;
use super::words;
use crate::command::{Command, Next};
use crate::lines::{self, text_width};
use crate::pick_list::Set;
use crate::said::Way;
use crate::sketch::Sketch;
use crate::told;

/// Between two rows.
const ROWS: f32 = 4.0;
const PICTURE: f32 = 148.0;
/// In a narrow window.
const SMALLER: f32 = 92.0;
const NARROW: f32 = 440.0;
/// Between what is under way and what the reader can do about it.
const APART: f32 = 12.0;

/// The set to choose from, and the place in it of the one that is open.
pub struct Several<'a> {
    pub set: &'a mut Set,
    pub open: Option<usize>,
}

/// Lays the list out across `ui`, over the ways to choose something else, or in their place what is
/// under way, with what the reader can do about that. It takes a press where the window is `idle`.
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    Several { set, open }: Several<'_>,
    (under_way, idle): (Option<(&str, Option<Way>)>, bool),
    pressed: &mut Vec<Command>,
) {
    let wide = ui.available_width();
    let title = words::asks(ui, p, &set.title(), wide);
    words::heads(ui, title);
    set.look(ui.ctx());
    let count = set.members.len() as f32;
    let (_, at) = ui.allocate_space(vec2(wide, count * (ones::ROW + ROWS) - ROWS));
    ui.scope(|ui| {
        if !idle {
            ui.disable();
        }
        let first = at.with_max_y(at.top() + ones::ROW);
        let picture = if wide < NARROW { SMALLER } else { PICTURE };
        let takes = std::mem::take(&mut set.focus).then_some(open.unwrap_or(0));
        for place in 0..set.members.len() {
            let source = &set.members[place].source;
            let (name, whole) = (
                source.name(),
                source.file().map(|f| f.display().to_string()),
            );
            let mut unread = Sketch::default();
            let one = One {
                name: &name,
                sketch: Some(set.looks(place).unwrap_or(&mut unread)),
                open: open == Some(place),
            };
            let at = first.translate(vec2(0.0, place as f32 * (ones::ROW + ROWS)));
            let id = ui.scope_id().with(place);
            let row = ones::row(ui, p, (at, id, picture), one);
            if takes == Some(place) {
                row.request_focus();
            }
            if row.on_hover_text(whole.unwrap_or(name)).clicked() {
                pressed.push(match open == Some(place) {
                    true => Command::Back,
                    false => Command::Open(Next::Member(place)),
                });
            }
        }
    });
    match under_way {
        None => ways::show(ui, p, (None, idle), pressed),
        Some((said, way)) => beside(ui, p, (said, way), pressed),
    }
}

/// What is under way, `said` on one line with what the reader can do about it, as tall as the ways to
/// choose something else.
fn beside(ui: &mut Ui, p: &Palette, (said, way): (&str, Option<Way>), pressed: &mut Vec<Command>) {
    let font = TextStyle::Button.resolve(ui.style());
    let pad = 2.0 * ui.spacing().button_padding.x;
    let button = way.map_or(0.0, |way| APART + text_width(ui, way.words(), &font) + pad);
    let line = RichText::new(said).size(15.0).color(p.ink);
    let most = ui.available_width() - button;
    let line = WidgetText::from(line);
    let line = line.into_galley(ui, Some(TextWrapMode::Truncate), most, font);
    let (_, at) = ui.allocate_space(vec2(line.size().x + button, ways::TALL));
    let layout = Layout::left_to_right(Align::Center);
    let ui = &mut ui.new_child(UiBuilder::new().max_rect(at).layout(layout));
    ui.spacing_mut().item_spacing.x = APART;
    let line = ui.add(Label::new(line));
    lines::live(ui, line.id);
    if let Some(way) = way {
        pressed.extend(told::offered(ui, way));
    }
}
