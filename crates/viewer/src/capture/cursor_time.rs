//! A cursor's time in the readout, which a click or Enter turns into a box to type another in.

use eframe::egui::{
    self, Align2, CursorIcon, Key, Rect, Role, Sense, Stroke, TextEdit, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::readouts::format_interval;
use escapement_tickwave_egui::view::time::{to_ticks, typed_time};

use crate::capture_list::take_whole;
use crate::keys;
use crate::lines::NONE;

/// What the plot says of text that isn't a time, as the web view does.
const HOW: &str = "Write a time as \"12.4 ms\"";

/// The time being typed for cursor A, or B.
pub struct Typing {
    pub b: bool,
    text: String,
    /// The time it stands in for, which gives a number alone its unit.
    shown: String,
    wrong: bool,
    /// Drawn for the first time: it takes the focus.
    fresh: bool,
}

/// How a frame of the box ended.
pub enum Typed {
    /// Enter, with a time inside the capture, or None where the text is as it was.
    Taken(Option<i64>),
    /// Enter, and what the plot says of the text; the box stays.
    Wrong(String),
    Escaped,
    /// The focus went elsewhere.
    Left,
}

impl Typing {
    /// A box for the time `shown`, empty where the cursor isn't placed.
    pub fn new(b: bool, shown: Option<&str>) -> Self {
        let shown = shown.unwrap_or_default().to_owned();
        Self {
            b,
            text: shown.clone(),
            shown,
            wrong: false,
            fresh: true,
        }
    }

    /// The tick typed, in a capture `length` ticks long, or why it isn't one.
    fn tick(&self, timebase: Ratio, step: Ratio, length: i64) -> Result<i64, String> {
        let spec = typed_time(&self.text, &self.shown).ok_or(HOW)?;
        let at = |t| format_interval(t, timebase, step);
        (to_ticks(&spec, timebase).filter(|t| (0..=length).contains(t)))
            .ok_or_else(|| format!("The capture goes from {} to {}", at(0), at(length)))
    }

    /// Draws the box in `rect`, cursor `name`'s slot, its text where the time was.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        rect: Rect,
        (timebase, step, length): (Ratio, Ratio, i64),
    ) -> Option<Typed> {
        let name = if self.b { "B" } else { "A" };
        let left = named(ui, palette, rect, name);
        let place = Rect::from_min_max(pos2(left, rect.top()), rect.max);
        let id = ui.make_persistent_id(("time of cursor", self.b));
        let edit = TextEdit::singleline(&mut self.text)
            .id(id)
            .font(palette.figures.clone())
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .align(Align2::LEFT_CENTER);
        let field = ui.put(place, edit);
        if self.fresh {
            take_whole(&field, &self.text);
            ui.ctx().request_repaint();
        }
        self.wrong &= !field.changed();
        let wrong = self.wrong;
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_label(format!("Time of cursor {name}"));
            if wrong {
                node.set_invalid(egui::accesskit::Invalid::True);
            }
        });
        if wrong {
            let width = text(ui, palette, &self.text).size().x;
            let right = (left + width).min(rect.right());
            let y = foot(ui, palette, rect) + 1.0;
            let wave = (0..)
                .map(|i| {
                    pos2(
                        left + 2.0 * i as f32,
                        y + if i % 2 == 0 { 1.0 } else { -1.0 },
                    )
                })
                .take_while(|p| p.x <= right);
            let ink = Stroke::new(1.0, palette.ink);
            ui.painter().add(egui::Shape::line(wave.collect(), ink));
        }
        if std::mem::take(&mut self.fresh) || field.has_focus() {
            return None;
        }
        if keys::APP.pressed(ui.ctx(), keys::TIME, Key::Enter) {
            if self.text == self.shown {
                return Some(Typed::Taken(None));
            }
            return Some(match self.tick(timebase, step, length) {
                Ok(tick) => Typed::Taken(Some(tick)),
                Err(why) => {
                    self.wrong = true;
                    field.request_focus();
                    Typed::Wrong(why)
                }
            });
        }
        Some(match keys::APP.take(ui.ctx(), keys::TIME, Key::Escape) {
            true => Typed::Escaped,
            false => Typed::Left,
        })
    }
}

/// Cursor `name`'s time, or a dash, as a button in `rect` that opens the box: dotted under, as what
/// can be typed over.
pub fn button(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: Rect,
    name: &str,
    time: Option<&str>,
) -> egui::Response {
    let (response, [left, right]) = slot(ui, palette, rect, (name, time), true);
    let y = foot(ui, palette, rect);
    let under = [pos2(left, y), pos2(right, y)];
    let ink = Stroke::new(1.0, palette.ink);
    let painter = ui.painter_at(rect);
    match response.hovered() {
        true => painter.extend([egui::Shape::line_segment(under, ink)]),
        // egui rounds a dash of one point to nothing.
        false => painter.extend(egui::Shape::dashed_line(&under, ink, 2.0, 2.0)),
    }
    response.on_hover_cursor(CursorIcon::Text)
}

/// The figure `time` of `name` in `rect`, or a dash, which is only read.
pub fn still(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: Rect,
    name: &str,
    time: Option<&str>,
) -> egui::Response {
    slot(ui, palette, rect, (name, time), false).0
}

/// `name` and its `time` in `rect`, a button where it is `pressed`, and from where to where the
/// time is.
fn slot(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: Rect,
    (name, time): (&str, Option<&str>),
    pressed: bool,
) -> (egui::Response, [f32; 2]) {
    let id = ui.make_persistent_id(("cursor time", name));
    let (sense, role) = match pressed {
        true => (Sense::click(), Role::Button),
        false => (Sense::hover(), Role::Label),
    };
    let response = ui.interact(rect, id, sense);
    let shown = time.unwrap_or(NONE);
    let words = format!("{name}  {shown}");
    response.widget_info(|| WidgetInfo::labeled(role, ui.is_enabled(), &words));
    let left = named(ui, palette, rect, name);
    let galley = egui::WidgetText::from(egui::RichText::new(shown).color(palette.ink)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        rect.right() - left,
        palette.figures.clone(),
    );
    let right = left + galley.size().x;
    let cut = galley.elided;
    let y = foot(ui, palette, rect) - galley.size().y;
    ui.painter_at(rect)
        .galley(pos2(left, y), galley, palette.ink);
    let response = match cut {
        true => response.on_hover_text(words),
        false => response,
    };
    (response, [left, right])
}

fn text(ui: &egui::Ui, palette: &Palette, text: &str) -> std::sync::Arc<egui::Galley> {
    (ui.painter()).layout_no_wrap(text.into(), palette.figures.clone(), palette.ink)
}

/// Where the figures' line ends in `rect`, centred there.
fn foot(ui: &egui::Ui, palette: &Palette, rect: Rect) -> f32 {
    rect.center().y + text(ui, palette, NONE).size().y / 2.0
}

/// Writes `name` in `rect`, a cursor's as the flag the plot has at its foot, and gives where its
/// time starts.
fn named(ui: &egui::Ui, palette: &Palette, rect: Rect, name: &str) -> f32 {
    let flag = matches!(name, "A" | "B");
    let (ink, inset) = match flag {
        true => (ui.visuals().panel_fill, 6.0),
        false => (palette.ink_2, 0.0),
    };
    let galley = (ui.painter()).layout_no_wrap(name.into(), palette.figures.clone(), ink);
    let size = vec2(galley.size().x + 2.0 * inset, 18.0);
    let at = Align2::LEFT_CENTER.anchor_size(rect.left_center(), size);
    if flag {
        ui.painter().rect_filled(at, 2.0, palette.ink);
    }
    let words = Align2::CENTER_CENTER.anchor_size(at.center(), galley.size());
    ui.painter().galley(words.min, galley, ink);
    at.right() + 9.0
}
