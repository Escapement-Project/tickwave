//! The toolbar, the window's row of controls at its head; and the row at its foot: the cursors'
//! times, what is under way, Discard changes…, and Save.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Align, Context, Layout, Rect, Response, Ui, UiBuilder, vec2};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::view::readouts::format_bytes;

use crate::capture::{Capture, FOLLOWING, GROWING, QUIET, Stage};
use crate::capture_list::{Pressed as OfCapture, Shaping};
use crate::lines::text_width;
use crate::menus::{NOTHING_OPEN, On, Pressed};
use crate::row::drags;
use crate::source::filename;
use crate::{App, STALL, keys, lines, look};

pub(crate) const STILL_LOADING: &str = "Still loading after 5 s.";
const REPAIR: &str = "Repair a copy…";
/// `QUIET`, in a narrow window.
const QUIET_SHORT: &str = "Quiet for 10 s";
const SHAPE_AGAIN: &str = "Shape again";

/// The height of the row at the foot, and of the second one a narrow window has.
const FOOT: f32 = 42.0;
const SECOND: f32 = 36.0;
/// In a window narrower than this, its words are shorter.
const NARROW: f32 = 660.0;
/// The room at its sides, and between its groups.
const SIDE: f32 = 12.0;
const GAP: f32 = 16.0;
/// The least that what is under way has on the row; without it, the row is two.
const SAID: f32 = 140.0;
/// The most Save's button takes: a longer name is cut.
const SAVE: f32 = 240.0;

/// What a button for what is under way does.
#[derive(Clone, Copy)]
enum Way {
    StopRepair,
    Repair,
    /// Stop, or Cancel, an open.
    Stop,
}

/// What stands in Save's place at the row's end.
enum End<'a> {
    /// Nothing to save now.
    Nothing,
    /// The notes, and why they can't be saved now, where they can't.
    Notes(Option<&'static str>),
    /// A converted capture, as the recording of this name.
    Capture(&'a str),
    Cancel(&'a str),
}

impl App {
    /// The toolbar: the menus and the capture's controls. What was pressed, with what `pressed` has
    /// from the keys.
    pub(crate) fn toolbar(&mut self, ui: &mut Ui, mut pressed: Pressed, theme: usize) -> Pressed {
        let frame = egui::Frame::new()
            .fill(ui.visuals().panel_fill)
            .inner_margin(egui::Margin::symmetric(12, 9));
        egui::Panel::top("capture controls")
            .frame(frame)
            .show(ui, |ui| {
                self.asking.mark(ui, 12.0);
                ui.horizontal_wrapped(|ui| {
                    let (asked, busy, shown) = (self.asked(), self.busy(), self.shown());
                    let on = On {
                        capture: self.capture.as_mut(),
                        shown,
                        face: &mut self.face,
                        recent: &mut self.recent,
                        asked,
                        busy,
                        opening: self.opening.is_some(),
                    };
                    self.menus.show(ui, on, &mut pressed);
                    ui.separator();
                    let Some(capture) = &mut self.capture else {
                        // As it stands with a recording open, so opening one doesn't move it.
                        return drags(ui, Err(NOTHING_OPEN));
                    };
                    capture.controls(ui, &self.palettes[theme]);
                    let fitted = capture.fitted();
                    if fitted != self.settings.keep_values_fitted {
                        self.settings.keep_values_fitted = fitted;
                        self.keep_settings();
                    }
                });
            });
        pressed
    }

    /// How tall the row at the foot of `ui` is: two rows where the window is too narrow for the
    /// times and the rest on one.
    pub(crate) fn foot_height(&self, ui: &Ui) -> f32 {
        let times = Capture::times_least(GAP) + buttons(ui, &["Clear", "Copy"]) + 2.0 * GAP;
        let rest = self.said_least(ui) + GAP + self.end_width(ui) + 2.0 * SIDE;
        match self.capture.is_some() && times + rest > ui.available_width() {
            true => FOOT + SECOND,
            false => FOOT,
        }
    }

    /// The row at the foot, `at`: the cursors' times, over the graph that gave `plot`, with Clear
    /// and Copy, what is under way at input time `now`, and at its end Discard changes… and Save,
    /// whose places are kept while there is nothing to save. What was pressed goes in `pressed`.
    pub(crate) fn foot(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        (at, plot): (Rect, Option<&Response>),
        pressed: &mut Pressed,
        now: f64,
    ) {
        ui.painter().rect_filled(at, 0.0, ui.visuals().panel_fill);
        let edge = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.painter().hline(at.x_range(), at.top() + 0.5, edge);
        let inside = at.shrink2(vec2(SIDE, 0.0));
        let two = at.height() > FOOT;
        let mut row = inside.with_max_y(at.top() + FOOT);
        let from_left = Layout::left_to_right(Align::Center);
        let end = self.end_width(ui);
        let said_least = self.said_least(ui);
        if let Some(capture) = &mut self.capture {
            let marks = buttons(ui, &["Clear", "Copy"]);
            let room = match two {
                true => row.width(),
                false => row.width() - marks - end - said_least - 3.0 * GAP,
            };
            let build = UiBuilder::new().id_salt("times").max_rect(row);
            let took = ui.scope_builder(build.layout(from_left), |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                capture.times(ui, palette, plot, room);
                ui.min_rect().right()
            });
            let mut left = took.inner + GAP;
            if two {
                let top = row.bottom() - (FOOT - look::TALL) / 2.0;
                row = inside.with_min_y(top).with_max_y(top + look::TALL);
                left = row.left();
            }
            let marks = Rect::from_x_y_ranges(left..=left + marks, row.y_range());
            let build = UiBuilder::new().id_salt("marks").max_rect(marks);
            ui.scope_builder(build.layout(from_left), |ui| capture.clear_and_copy(ui));
            row.min.x = marks.right() + GAP;
        }
        let said = self.foot_says(now);
        let ways = self.ways(ui);
        let words: Vec<&str> = ways.iter().map(|(words, _)| *words).collect();
        let took = match (&said, ways.is_empty()) {
            // Its words stay where they are as the button comes and goes.
            (Some(Said::Following(_)), _) => repair_room(ui),
            (_, true) => 0.0,
            (_, false) => buttons(ui, &words) + 8.0,
        };
        let mut line = row;
        line.max.x -= end + GAP;
        let cut = matches!(&said, Some(Said::Problem(text))
            if self.error.is_some() && said_width(ui, text) + took > line.width());
        let ways_at = line.with_min_x(line.right() - took + 8.0);
        if !cut {
            line.max.x -= took;
        }
        if let Some(said) = said {
            let build = UiBuilder::new().id_salt("under way").max_rect(line);
            let from_right = Layout::right_to_left(Align::Center);
            ui.scope_builder(build.layout(from_right), |ui| said.draw(ui));
        }
        if cut {
            if self.whole_problem(ui.ctx(), at, pressed) {
                self.error = None;
            }
        } else {
            let build = UiBuilder::new().id_salt("ways").max_rect(ways_at);
            let from_right = Layout::right_to_left(Align::Center);
            ui.scope_builder(build.layout(from_right), |ui| self.press_ways(ui, pressed));
        }
        let at = row.with_min_x(row.right() - end);
        let build = UiBuilder::new().id_salt("save").max_rect(at);
        ui.scope_builder(build.layout(from_left), |ui| self.end(ui, pressed));
    }

    /// The least that what is under way has on the row; without it, the row is two.
    fn said_least(&self, ui: &Ui) -> f32 {
        match self.capture.as_ref().and_then(Capture::follows) {
            Some(_) => SAID.max(following_width(ui) + repair_room(ui)),
            None => SAID,
        }
    }

    /// The problem the row at the foot, `foot`, cuts short, whole, in a box over what is above it,
    /// so nothing moves for it, with the row's buttons. Whether Dismiss was pressed.
    fn whole_problem(&self, ctx: &Context, foot: Rect, pressed: &mut Pressed) -> bool {
        let Some(problem) = &self.error else {
            return false;
        };
        let area = egui::Area::new(egui::Id::unique("the whole problem"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(foot.right_top() - vec2(SIDE, 6.0));
        let shown = area.show(ctx, |ui| {
            let frame = egui::Frame::popup(ui.style()).inner_margin(10.0);
            let shown = frame.show(ui, |ui| {
                ui.set_max_width((foot.width() - 60.0).min(720.0));
                ui.label(egui::RichText::new(problem).color(ui.visuals().error_fg_color));
                let row = ui.horizontal(|ui| {
                    self.press_ways(ui, pressed);
                    ui.button("Dismiss").clicked()
                });
                row.inner
            });
            shown.inner
        });
        shown.inner
    }

    /// The buttons for what is under way: Stop repair while a copy is written, else Repair a copy…
    /// after an open finds a local file cut off; and Stop while an address opens, Cancel while a
    /// capture converts.
    fn ways(&self, ui: &Ui) -> Vec<(&'static str, Way)> {
        if self.repairing.is_some() {
            return vec![("Stop repair", Way::StopRepair)];
        }
        let mut ways = Vec::new();
        if self.to_repair().is_some() {
            ways.push((repair(ui), Way::Repair));
        }
        let stops = (self.opening.as_ref()).filter(|o| o.address || o.converting.is_some());
        if let Some(opening) = stops.filter(|_| self.unzipping.is_none()) {
            let words = match opening.converting {
                Some(_) => "Cancel",
                None => "Stop",
            };
            ways.push((words, Way::Stop));
        }
        ways
    }

    fn press_ways(&self, ui: &mut Ui, pressed: &mut Pressed) {
        ui.spacing_mut().item_spacing.x = 8.0;
        let mut ways = self.ways(ui);
        if ui.layout().prefer_right_to_left() {
            ways.reverse();
        }
        for (words, way) in ways {
            let repairs = matches!(way, Way::Repair);
            let on = !repairs || self.busy().is_none();
            let mut button = ui.add_enabled(on, egui::Button::new(words));
            if repairs {
                button =
                    button.on_hover_text("Writes a repaired copy where you choose, then opens it");
            }
            if !button.clicked() {
                continue;
            }
            match (way, &self.repairing) {
                (Way::StopRepair, Some(repairing)) => repairing.result.cancel(),
                (Way::StopRepair, None) => {}
                (Way::Repair, _) => pressed.repair = true,
                (Way::Stop, _) => pressed.stop = true,
            }
        }
    }

    fn end_of(&self) -> End<'_> {
        let Some(capture) = &self.capture else {
            return End::Nothing;
        };
        match capture.stage.shaping() {
            Some(shaping) if shaping.saving() => End::Cancel(&shaping.recording),
            Some(shaping) => End::Capture(&shaping.recording),
            None if capture.notes_changed() => End::Notes(capture.to_save().err().or(self.asked())),
            None => End::Nothing,
        }
    }

    /// Whether the recording shown is what Save wrote of a capture, which can be shaped again.
    fn shapes_again(&self) -> bool {
        (self.capture.as_ref()).is_some_and(|c| matches!(c.stage, Stage::Saved(_)))
    }

    /// The width of Save's place in a row of `width`, whatever stands in it: for a converted
    /// capture as wide as Save with its name; of Discard changes… before it on a recording; and of
    /// Shape again before that.
    fn end_width(&self, ui: &Ui) -> f32 {
        let place = match self.end_of() {
            End::Capture(name) | End::Cancel(name) => {
                let save = buttons(ui, &[&format!("Save {name}")]).min(SAVE);
                save.max(buttons(ui, &["Cancel"]))
            }
            End::Notes(_) | End::Nothing => {
                let save = buttons(ui, &["Save"]);
                match self.capture.is_some() {
                    true => buttons(ui, &[discard(ui)]) + 8.0 + save,
                    false => save,
                }
            }
        };
        match self.shapes_again() {
            true => place + buttons(ui, &[SHAPE_AGAIN]) + 8.0,
            false => place,
        }
    }

    /// Shape again, where the recording can be, and what stands in Save's place.
    fn end(&self, ui: &mut Ui, pressed: &mut Pressed) {
        ui.spacing_mut().item_spacing.x = 8.0;
        if self.shapes_again() && ui.button(SHAPE_AGAIN).clicked() {
            pressed.capture = Some(OfCapture::ShapeAgain);
        }
        if matches!(self.end_of(), End::Notes(_)) {
            let on =
                self.asked().is_none() && (self.capture.as_ref()).is_some_and(Capture::discards);
            let button = ui.add_enabled(on, egui::Button::new(discard(ui)));
            pressed.discard |= button.clicked();
        }
        let size = vec2(ui.available_width(), look::TALL);
        match self.end_of() {
            End::Nothing => {}
            End::Notes(off) => {
                let save = ui.add_enabled(off.is_none(), look::prime("Save").min_size(size));
                pressed.save |= save
                    .on_hover_text(keys::SAVE.text(ui.ctx()))
                    .on_disabled_hover_text(off.unwrap_or_default())
                    .clicked();
            }
            End::Capture(name) => {
                let words = format!("Save {name}");
                let cut = buttons(ui, &[&words]) > SAVE;
                let mut save = ui.add_sized(size, look::prime(&words).truncate());
                if cut {
                    save = save.on_hover_text(&words);
                }
                if save.clicked() {
                    pressed.capture = Some(OfCapture::Save);
                }
            }
            End::Cancel(_) => {
                if ui.add_sized(size, egui::Button::new("Cancel")).clicked() {
                    pressed.capture = Some(OfCapture::Cancel);
                }
            }
        }
    }

    /// What the row at the foot says at input time `now`, the first of: a repair's progress, an
    /// unzip, an open (what has come of a file sent whole, or that it is still loading after
    /// `STALL`), a problem, the plot's data still loading, how a file followed stands, the
    /// capture's status.
    pub(crate) fn foot_says(&self, now: f64) -> Option<Said> {
        if let Some(repairing) = &self.repairing {
            let read = repairing.read.load(Ordering::Relaxed);
            let share = (read * 100).checked_div(repairing.size).unwrap_or(0);
            let name = filename(&repairing.from);
            return Some(Said::Plain(format!("Repairing {name}: {share} %")));
        }
        if let Some(unzipping) = &self.unzipping {
            return Some(Said::Plain(format!("Unzipping {}…", unzipping.names)));
        }
        if let Some(converting) = self.opening.as_ref().and_then(|o| o.converting.as_ref()) {
            return Some(Said::Live(converting.0.line()));
        }
        if let Some(opening) = &self.opening {
            let got = opening.received.got.load(Ordering::Relaxed);
            let of = opening.received.of.load(Ordering::Relaxed);
            let name = &opening.name;
            return Some(Said::Live(match (got, of) {
                (0, _) if now - opening.began >= STALL => STILL_LOADING.into(),
                (0, _) => format!("Opening {name}"),
                (got, u64::MAX) => format!("Opening {name}: {}", format_bytes(got)),
                (got, of) => format!(
                    "Opening {name}: {} of {}",
                    format_bytes(got),
                    format_bytes(of)
                ),
            }));
        }
        let failure = || self.capture.as_ref().and_then(Capture::failure);
        if let Some(problem) = self.error.clone().or_else(failure) {
            return Some(Said::Problem(problem));
        }
        if self.capture.as_ref().is_some_and(|c| c.stalled(now)) {
            return Some(Said::Live(STILL_LOADING.into()));
        }
        let shaping = self.capture.as_ref().and_then(|c| c.stage.shaping());
        if let Some(saves) = shaping.and_then(Shaping::saves) {
            return Some(Said::Live(saves));
        }
        let capture = self.capture.as_ref()?;
        let says = match capture.editing() {
            true => Said::Live,
            false => Said::Plain,
        };
        (capture.following_says().map(Said::Following)).or_else(|| capture.status_line().map(says))
    }
}

/// The width of buttons of the `words`, joined.
fn buttons(ui: &Ui, words: &[&str]) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let padding = 2.0 * ui.spacing().button_padding.x;
    (words.iter())
        .map(|w| (text_width(ui, w, &font) + padding).ceil())
        .sum()
}

/// The window is one whose row at the foot has shorter words, as what it says needs the room.
fn narrow(ui: &Ui) -> bool {
    ui.ctx().content_rect().width() < NARROW
}

/// The words of the button that puts the notes back.
fn discard(ui: &Ui) -> &'static str {
    match narrow(ui) {
        true => "Discard…",
        false => "Discard changes…",
    }
}

fn repair(ui: &Ui) -> &'static str {
    match narrow(ui) {
        true => "Repair…",
        false => REPAIR,
    }
}

fn quiet(ui: &Ui) -> &'static str {
    match narrow(ui) {
        true => QUIET_SHORT,
        false => QUIET,
    }
}

fn said_width(ui: &Ui, words: &str) -> f32 {
    let font = escapement_tickwave_desktop::Role::Label.font();
    text_width(ui, words, &font)
}

/// How a file followed stands, from the left of a box as wide as the longest of what it can say.
fn following(ui: &mut Ui, words: &str) {
    let size = vec2(following_width(ui), ui.available_height());
    let layout = Layout::left_to_right(Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.set_min_width(size.x);
        let words = if words == QUIET { quiet(ui) } else { words };
        let text = look::quiet(ui, words);
        let mut said = ui.add(egui::Label::new(text).truncate());
        if words == GROWING {
            said = said.on_hover_text("End follows it again");
        }
        lines::live(ui, said.id);
    });
}

/// The width of the words for a file followed, whichever they are.
fn following_width(ui: &Ui) -> f32 {
    let widths = [FOLLOWING, GROWING, quiet(ui)].map(|words| said_width(ui, words));
    widths.into_iter().fold(0.0, f32::max).ceil()
}

/// The room Repair a copy… takes beside them.
fn repair_room(ui: &Ui) -> f32 {
    buttons(ui, &[repair(ui)]) + 8.0
}

/// What the row at the foot says, and how.
pub(crate) enum Said {
    Plain(String),
    /// Read out as it changes.
    Live(String),
    /// A problem: in the error's colour, read out, and in full on hover.
    Problem(String),
    /// How a file followed stands: as `Live`, in one place whichever it says.
    Following(&'static str),
}

impl Said {
    /// Cut to the room there is, the whole of it on hover.
    fn draw(self, ui: &mut Ui) {
        let (text, live) = match &self {
            Said::Plain(text) => (look::quiet(ui, text), false),
            Said::Live(text) => (look::quiet(ui, text), true),
            Said::Following(text) => return following(ui, text),
            Said::Problem(text) => {
                let color = ui.visuals().error_fg_color;
                (look::quiet(ui, text).color(color), true)
            }
        };
        let said = ui.add(egui::Label::new(text).truncate());
        if live {
            lines::live(ui, said.id);
        }
    }
}
