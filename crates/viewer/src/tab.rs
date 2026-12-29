//! What the window has of one recording: the one shown, what is opening in its place, and what waits
//! on the reader about it.

mod leaves;
mod opens;
mod picks;
mod saves;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Context, Ui};
use escapement_tickwave_decode::recipe::Registry;
use escapement_tickwave_desktop::Pending;

use crate::browser::Served;
use crate::capture::{Capture, STALL};
use crate::command::Command;
use crate::dialog::Dialog;
use crate::jobs::landed;
use crate::leaving::Leave;
use crate::menus::NOTHING_OPEN;
use crate::opening::Opening;
use crate::pick_list::Set;
use crate::repairing::Repairing;
use crate::shared::Shared;
use crate::unzipping::Unzipping;
use crate::{TITLE, side};

#[derive(Default)]
pub struct Tab {
    pub capture: Option<Capture>,
    pub opening: Option<Opening>,
    pub dialog: Option<Dialog>,
    pub saving: Option<Pending<Result<(), String>>>,
    pub error: Option<String>,
    /// The recordings of the last set taken that held several, which the pick list shows.
    pub set: Option<Set>,
    /// The local file the last open found cut off, which Repair a copy… repairs.
    pub repairable: Option<PathBuf>,
    pub repairing: Option<Repairing>,
    pub unzipping: Option<Unzipping>,
    /// What waits on the reader's answer to losing the annotations' unsaved changes.
    pub leaving: Option<Leave>,
    /// The files it has open in the browser, which stop being served as it closes.
    pub served: Vec<Served>,
}

impl Tab {
    /// Takes what its workers have done since the last frame, seen or not.
    pub fn go_on(&mut self, shared: &mut Shared, ctx: &Context) {
        self.poll_export();
        self.poll_dialog(shared, ctx);
        self.poll_repair(shared, ctx);
        self.poll_unzip(shared, ctx);
        self.poll_save(shared, ctx);
        self.poll_served();
        self.keep_up(shared, ctx);
        // Its finished recording takes its place once nothing asks about the one shown.
        let held = self.leaving.is_some() || self.exporting();
        if let Some(capture) = &mut self.capture {
            capture.poll_setup(ctx);
            if capture.keep_following(ctx, held) {
                name_window(ctx, capture);
            }
        }
        // One that opens while an ask waits keeps until it is answered, and while the export form is
        // open until it closes: they are about the capture shown.
        if self.leaving.is_none()
            && !self.exporting()
            && let Some((opening, done)) = landed(&mut self.opening, |o| &o.result)
        {
            self.land(shared, ctx, opening, done);
        } else if let Some(opening) = &self.opening {
            // The frame that says it is still loading.
            let waited = ctx.input(|i| i.time) - opening.began;
            if waited < STALL {
                ctx.request_repaint_after_secs((STALL - waited) as f32);
            }
        }
    }

    /// Tells the capture that asked for the module `name` what came of it.
    pub fn module_loaded(
        &mut self,
        registry: &Arc<Registry>,
        name: &str,
        gave: Result<Vec<String>, String>,
    ) {
        if let Some(capture) = &mut self.capture {
            capture.take_registry(registry);
            capture.module_loaded(name, gave);
        }
    }

    /// Before the window goes: where the reader left off is kept. A Save or an export under way is
    /// cancelled, and its partial file goes before the process does, as the capture's spool file does.
    pub fn stop(&mut self, shared: &mut Shared) {
        self.keep_left(shared);
        if let Some(capture) = &mut self.capture {
            capture.stop_save();
            if let Some(form) = &mut capture.exporting {
                form.stop();
            }
            capture.remove_spools();
        }
    }

    /// Why nothing more can be asked of the reader, where a dialog waits for its answer.
    pub fn asked(&self, shared: &Shared) -> Option<&'static str> {
        let asks = self.dialog.is_some()
            || self.exporting()
            || shared.address.is_some()
            || self.leaving.is_some();
        asks.then_some("Answer the dialog that's open first")
    }

    /// Why no other file can open, where none can; one that is opening is replaced.
    pub fn busy(&self, shared: &Shared) -> Option<&'static str> {
        (self.asked(shared))
            .or((self.repairing.is_some()).then_some("A copy is still being repaired"))
            .or((self.unzipping.is_some()).then_some("A zip is still being unzipped"))
    }

    /// The export's form is open.
    pub fn exporting(&self) -> bool {
        (self.capture.as_ref()).is_some_and(|c| c.exporting.is_some())
    }

    /// The window under the toolbar: the capture with its panel and the strip of tabs, or where
    /// none is open, the recordings opened last; and the row at the foot. `read` says what a program
    /// asked about it.
    pub fn under_the_bar(
        &mut self,
        shared: &mut Shared,
        ui: &mut Ui,
        pressed: &mut Vec<Command>,
        theme: usize,
        read: &str,
    ) {
        let now = ui.input(|i| i.time);
        let idle = self.busy(shared).is_none();
        let can_export = self.saving.is_none() && self.opening.is_none() && self.dialog.is_none();
        let converting = (self.opening.as_ref()).is_some_and(|o| o.what.again.is_some());
        let palette = shared.palettes[theme].clone();
        let frame = egui::Frame::new().fill(ui.visuals().panel_fill);
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let all = ui.available_rect_before_wrap();
            let foot = self.foot_height();
            let Some(capture) = &mut self.capture else {
                let (at, _) = shared.size.room(ui.ctx(), all, foot, false, 0.0);
                side::Tabs::default().strip(ui, &palette, at.strip, Some(NOTHING_OPEN));
                let inside = egui::UiBuilder::new().max_rect(at.capture.shrink(16.0));
                ui.scope_builder(inside, |ui| {
                    if self.opening.is_none() {
                        shared
                            .recent
                            .empty(ui, self.error.as_deref(), idle, pressed);
                    }
                });
                return self.foot(shared, ui, &palette, at.foot, pressed, now);
            };
            capture.enable_export(can_export);
            capture.take_registry(&shared.registry);
            let body = capture.body(ui, &palette, &mut shared.size, foot, (read, converting));
            capture.home(ui.ctx());
            capture.end(ui.ctx());
            capture.back(ui.ctx());
            pressed.extend(body.listed.removed.map(Command::Remove));
            pressed.extend(body.listed.add.map(Command::Derive));
            if body.resized {
                shared.settings.panel_width = shared.size.width as u32;
                shared.settings.shelf_height = shared.size.shelf.map(|h| h as u32);
                if let Some(problem) = shared.keep_settings() {
                    self.error = Some(problem);
                }
            }
            self.foot(shared, ui, &palette, body.foot, pressed, now);
        });
    }
}

fn name_window(ctx: &Context, shown: &Capture) {
    let title = format!("{} · {TITLE}", shown.title());
    ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
}
