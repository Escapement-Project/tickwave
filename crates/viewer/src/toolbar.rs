//! The toolbar: its row of controls, and the line at the row's end that says what is under way.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Context, Ui};
use escapement_tickwave_desktop::FaceChoice;
use escapement_tickwave_egui::panel::menu_item;
use escapement_tickwave_egui::view::readouts::format_bytes;

use crate::capture::{Capture, MERGE_UNEDITED};
use crate::files::{CAPTURE_SIDECAR, Shown};
use crate::row::{group, line, rest_of_row};
use crate::source::filename;
use crate::{ADDRESS, App, OPEN, STALL, lines};

/// What Use the setup of a recording… does, and when it does nothing.
const SETUP: &str =
    "Take the channels' names and order, and the decoders, of a recording you saved";
const NO_SETUP: &str = "A capture you've just opened takes one, before you save it";
/// What Add… does, on hover and for a screen reader: the page's words for its control.
pub(crate) const ADD: &str = "Add a capture or recording to merge with this one";
pub(crate) const MORE_TO_ADD: &str = "More ways to add";
pub(crate) const STILL_LOADING: &str = "Still loading after 5 s.";
const REPAIR: &str = "Repair a copy…";

impl App {
    /// Day, night, or the desktop's: one dropdown, kept across launches.
    fn face_choice(&mut self, ui: &mut Ui) {
        let mut chosen = self.face.choice();
        let words = |choice| {
            FaceChoice::ALL
                .iter()
                .find(|(c, _)| *c == choice)
                .map_or("", |(_, words)| *words)
        };
        egui::ComboBox::from_id_salt("face")
            .selected_text(words(chosen))
            .show_ui(ui, |ui| {
                for (choice, words) in FaceChoice::ALL {
                    ui.selectable_value(&mut chosen, choice, words);
                }
            })
            .response
            .on_hover_text("Day or night: as the desktop is set, or always one of them");
        if chosen != self.face.choice() {
            self.face.choose(chosen);
        }
    }

    /// The toolbar: the ways to open, the capture's controls, the face, and what is under way at
    /// input time `now`. What was pressed.
    pub(crate) fn toolbar(&mut self, ui: &mut Ui, idle: bool, now: f64, theme: usize) -> Pressed {
        let mut pressed = Pressed::default();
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
                    group(ui, "open", |ui| {
                        pressed.pick = ui
                            .add_enabled(idle, egui::Button::new("Open…"))
                            .on_hover_text(ctx.format_shortcut(&OPEN))
                            .clicked();
                        // The web's split control, "Choose files ▾": the other ways to open.
                        ui.add_enabled_ui(idle, |ui| {
                            ui.menu_button("▾", |ui| {
                                pressed.folder =
                                    menu_item(ui, true, egui::Button::new("Open a folder…"));
                                let key = ctx.format_shortcut(&ADDRESS);
                                let address =
                                    egui::Button::new("Open an address…").shortcut_text(key);
                                pressed.address = menu_item(ui, true, address);
                                ui.separator();
                                let shaped = matches!(self.shown(), Shown::Capture);
                                let setup = |ui: &mut egui::Ui| {
                                    ui.button("Use the setup of a recording…")
                                        .on_hover_text(SETUP)
                                        .on_disabled_hover_text(NO_SETUP)
                                };
                                pressed.setup = menu_item(ui, shaped, setup);
                            })
                            .response
                            .on_hover_text("More ways to open");
                        });
                    });
                    let shown = self.shown();
                    let annotations = ui.add_enabled(
                        matches!(shown, Shown::Recording) && idle,
                        egui::Button::new("Open annotations…"),
                    );
                    pressed.annotations = match shown {
                        Shown::Capture => annotations.on_disabled_hover_text(CAPTURE_SIDECAR),
                        Shown::Merge => annotations.on_disabled_hover_text(MERGE_UNEDITED),
                        _ => annotations,
                    }
                    .clicked();
                    (pressed.add, pressed.add_folder) = self.add_buttons(ui, idle);
                    ui.separator();
                    if let Some(capture) = &mut self.capture {
                        capture.controls(ui, &self.palettes[theme]);
                        if capture.fitted() != self.settings.keep_values_fitted {
                            self.settings.keep_values_fitted = capture.fitted();
                            self.keep_settings();
                        }
                    } else {
                        ui.add_enabled_ui(false, |ui| {
                            let _ = ui.button("Channels");
                            let _ = ui.button("Decoders");
                            let _ = ui.button("Annotations");
                            let _ = ui.button("Select");
                            let _ = ui.button("View");
                        });
                    }
                    ui.separator();
                    self.face_choice(ui);
                    // Last, after the face chooser: as it comes and goes with the sidecar's
                    // tables, no control moves.
                    if let Some(capture) = &mut self.capture {
                        capture.picker(ui);
                    }
                    rest_of_row(ui, |ui| {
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

    /// Add…, the page's "Add a capture or recording", and its ▾, which holds Add an export's
    /// folder…: on while what is shown can take another to merge with and nothing is opening,
    /// and off, in its place, otherwise. Whether each was pressed.
    fn add_buttons(&self, ui: &mut Ui, idle: bool) -> (bool, bool) {
        let takes = (self.capture.as_ref()).is_some_and(Capture::takes_another);
        let on = idle && takes && self.opening.is_none();
        let mut pressed = (false, false);
        group(ui, "add", |ui| {
            ui.add_enabled_ui(on, |ui| {
                let add = ui.button("Add…");
                ui.ctx()
                    .accesskit_node_builder(add.id, |node| node.set_label(ADD));
                pressed.0 = add.on_hover_text(ADD).clicked();
                let more = ui.menu_button("▾", |ui| {
                    pressed.1 = menu_item(ui, true, egui::Button::new("Add an export's folder…"));
                });
                // Its own name, where Open's ▾ is ▾ alone.
                ui.ctx()
                    .accesskit_node_builder(more.response.id, |node| node.set_label(MORE_TO_ADD));
                more.response.on_hover_text(MORE_TO_ADD);
            });
        });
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

/// What the toolbar was pressed for this frame.
#[derive(Default)]
pub(crate) struct Pressed {
    /// Open…, or its key.
    pub(crate) pick: bool,
    pub(crate) folder: bool,
    /// Open an address…, or its key.
    pub(crate) address: bool,
    pub(crate) annotations: bool,
    /// Use the setup of a recording….
    pub(crate) setup: bool,
    /// Add…, and its ▾'s Add an export's folder….
    pub(crate) add: bool,
    pub(crate) add_folder: bool,
    pub(crate) repair: bool,
    /// Stop, while an address opens, or Cancel, while a capture converts.
    pub(crate) stop: bool,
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
