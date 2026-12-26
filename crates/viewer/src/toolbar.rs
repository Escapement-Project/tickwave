//! The toolbar: its row of controls, and the line at the row's end that says what is under way.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Context, Ui};
use escapement_tickwave_egui::view::readouts::format_bytes;

use crate::capture::Capture;
use crate::menus::{NOTHING_OPEN, On, Pressed};
use crate::row::{line, rest_of_row};
use crate::source::filename;
use crate::{App, STALL, keys, lines};

pub(crate) const STILL_LOADING: &str = "Still loading after 5 s.";
const REPAIR: &str = "Repair a copy…";

impl App {
    /// The toolbar: the menus, the capture's controls, what is under way at input time `now`, and
    /// Save while the notes have something to save. What was pressed, with what `pressed` has from
    /// the keys.
    pub(crate) fn toolbar(
        &mut self,
        ui: &mut Ui,
        mut pressed: Pressed,
        now: f64,
        theme: usize,
    ) -> Pressed {
        let idle = self.busy().is_none();
        let ctx = ui.ctx().clone();
        let mut cut = false;
        let bar = egui::Panel::top("capture controls")
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ui, |ui| {
                self.asking.mark(ui, 16.0);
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
                    if let Some(capture) = &mut self.capture {
                        capture.controls(ui, &self.palettes[theme]);
                        let fitted = capture.fitted();
                        if fitted != self.settings.keep_values_fitted {
                            self.settings.keep_values_fitted = fitted;
                            self.keep_settings();
                        }
                    } else {
                        // As they stand with a recording open, so opening one moves none.
                        for (words, framed) in [
                            ("Channels", true),
                            ("Decoders", true),
                            ("Annotations", false),
                            ("Edit", false),
                            ("Select", true),
                        ] {
                            let button =
                                egui::Button::selectable(false, words).frame_when_inactive(framed);
                            ui.add_enabled(false, button)
                                .on_disabled_hover_text(NOTHING_OPEN);
                        }
                    }
                    let saves = self.capture.as_ref().filter(|c| c.notes_changed());
                    let save = saves.map(|c| c.to_save().err().or(asked));
                    pressed.save |= at_the_end(ui, save, |ui| {
                        let said = self.toolbar_says(now);
                        cut = matches!(&said, Some(Said::Problem(text)) if self.cuts(ui, text));
                        if !cut {
                            (pressed.repair, pressed.stop) = self.toolbar_buttons(ui, idle);
                        }
                        if let Some(said) = said {
                            said.draw(ui);
                        }
                    });
                });
            });
        if cut && self.whole_problem(&ctx, bar.response.rect, idle, &mut pressed) {
            self.error = None;
        }
        pressed
    }

    /// Whether the room left on the toolbar's row cuts `problem` short, or the button to its left.
    fn cuts(&self, ui: &Ui, problem: &str) -> bool {
        let font = egui::TextStyle::Body.resolve(ui.style());
        let wide = |words: &str| {
            let laid =
                ui.painter()
                    .layout_no_wrap(words.to_owned(), font.clone(), egui::Color32::BLACK);
            laid.size().x
        };
        let room = &ui.spacing().button_padding.x;
        let button = (self.repairable.as_ref()).map_or(0.0, |_| wide(REPAIR) + 2.0 * room);
        self.error.is_some() && wide(problem) + button + 8.0 > ui.available_width()
    }

    /// The problem the toolbar's row cuts short, whole, in a box under `bar` over what is there, so
    /// nothing moves for it, with the row's buttons. Whether Dismiss was pressed.
    fn whole_problem(
        &self,
        ctx: &Context,
        bar: egui::Rect,
        idle: bool,
        pressed: &mut Pressed,
    ) -> bool {
        let Some(problem) = &self.error else {
            return false;
        };
        let area = egui::Area::new(egui::Id::unique("the whole problem"))
            .order(egui::Order::Foreground)
            .fixed_pos(bar.left_bottom() + egui::vec2(16.0, 4.0));
        let shown = area.show(ctx, |ui| {
            let frame = egui::Frame::popup(ui.style()).inner_margin(10.0);
            let shown = frame.show(ui, |ui| {
                ui.set_max_width(bar.width() - 60.0);
                ui.label(egui::RichText::new(problem).color(ui.visuals().error_fg_color));
                let row = ui.horizontal(|ui| {
                    (pressed.repair, pressed.stop) = self.toolbar_buttons(ui, idle);
                    ui.button("Dismiss").clicked()
                });
                row.inner
            });
            shown.inner
        });
        shown.inner
    }

    /// The toolbar's buttons for what is under way, in one place on its row: Stop repair while a
    /// copy is written, else Repair a copy… after an open finds a local file cut off; and Stop
    /// while an address opens, Cancel while a capture converts. Whether Repair a copy… and Stop or
    /// Cancel were pressed.
    fn toolbar_buttons(&self, ui: &mut Ui, idle: bool) -> (bool, bool) {
        let mut repair = false;
        if let Some(repairing) = &self.repairing {
            if ui.button("Stop repair").clicked() {
                repairing.result.cancel();
            }
        } else if self.repairable.is_some() {
            repair = ui
                .add_enabled(idle, egui::Button::new(REPAIR))
                .on_hover_text("Writes a repaired copy where you choose, then opens it")
                .clicked();
        }
        let stops = (self.opening.as_ref()).filter(|o| o.address || o.converting.is_some());
        let words = match stops {
            Some(o) if o.converting.is_some() => "Cancel",
            _ => "Stop",
        };
        let stop = self.repairing.is_none()
            && self.unzipping.is_none()
            && stops.is_some()
            && ui.button(words).clicked();
        (repair, stop)
    }

    /// What the toolbar's line says at input time `now`, the first of: a repair's progress, an
    /// unzip, an open (what has come of a file sent whole, or that it is still loading after
    /// `STALL`), a problem, the plot's data still loading, the capture's status.
    pub(crate) fn toolbar_says(&self, now: f64) -> Option<Said> {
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
        (self.capture.as_ref())
            .and_then(Capture::status_line)
            .map(Said::Plain)
    }
}

/// `add` in the room left on the toolbar's row, before Save's place at its end, which is kept while
/// there is no Save, so nothing moves as it comes. `save` is why it is off, where there is one.
/// Whether it was pressed.
pub(crate) fn at_the_end(
    ui: &mut Ui,
    save: Option<Option<&str>>,
    add: impl FnOnce(&mut Ui),
) -> bool {
    // egui sets a button's words in Body.
    let font = egui::TextStyle::Body.resolve(ui.style());
    let words = ui
        .painter()
        .layout_no_wrap("Save".into(), font, egui::Color32::BLACK);
    let button = words.size() + 2.0 * ui.spacing().button_padding;
    let wide = button.x;
    if ui.available_size_before_wrap().x < wide {
        ui.end_row();
    }
    rest_of_row(ui, button.y, |ui| {
        let whole = ui.available_rect_before_wrap();
        let (mut rest, mut end) = (whole, whole);
        end.min.x = whole.max.x - wide;
        rest.max.x = (end.min.x - ui.spacing().item_spacing.x).max(whole.min.x);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rest).layout(layout), add);
        let from_right = egui::Layout::right_to_left(egui::Align::Center);
        let builder = egui::UiBuilder::new().max_rect(end).layout(from_right);
        let Some(off) = save else { return false };
        let key = keys::SAVE.text(ui.ctx());
        let button = |ui: &mut Ui| ui.add_enabled(off.is_none(), egui::Button::new("Save"));
        let save = ui.scope_builder(builder, button).inner;
        save.on_hover_text(key)
            .on_disabled_hover_text(off.unwrap_or_default())
            .clicked()
    })
}

/// What the toolbar's line says, and how.
pub(crate) enum Said {
    Plain(String),
    /// Read out as it changes.
    Live(String),
    /// A problem: in the error's colour, read out, and in full on hover.
    Problem(String),
}

impl Said {
    fn draw(self, ui: &mut Ui) {
        match self {
            Said::Plain(text) => {
                line(ui, text);
            }
            Said::Live(text) => {
                let said = line(ui, text);
                lines::live(ui, said.id);
            }
            Said::Problem(text) => {
                let colored = egui::RichText::new(&text).color(ui.visuals().error_fg_color);
                let said = line(ui, colored);
                lines::live(ui, said.id);
                said.on_hover_text(text);
            }
        }
    }
}
