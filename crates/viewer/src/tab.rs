//! What the window has of one recording: the one shown, what is opening in its place, and what waits
//! on the reader about it.

mod leaves;
mod lists;
mod opens;
mod picks;
mod reworks;
mod saves;
mod says;

use std::path::PathBuf;
use std::time::SystemTime;

use eframe::egui::{self, Context, Rect, Response, Ui};
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_words::{Marked, of, tr_mark};

use crate::capture::{Capture, OPENING, Refused, STALL};
use crate::capture_list::Asked;
use crate::command::{Command, Next};
use crate::dialog::Dialog;
use crate::empty::{self, Several, Start};
use crate::files::Refusal;
use crate::handed::{Given, Place};
use crate::jobs::landed;
use crate::leaving::Leave;
use crate::opening::Opening;
use crate::pick_list::Set;
use crate::reopened::Kept;
use crate::repairing::Repairing;
use crate::said::{Heard, Way};
use crate::shared::Shared;
use crate::tabs::TabId;
use crate::told;
use crate::unzipping::Unzipping;

/// What an empty one is called.
const EMPTY: Marked = tr_mark!("New tab");

#[derive(Default)]
pub struct Tab {
    pub id: TabId,
    /// The tab that asked for what it was made to open.
    pub by: Option<TabId>,
    /// When the reader last did something in it.
    pub used: Option<SystemTime>,
    pub capture: Option<Capture>,
    /// What the last window had in it, which opens once it comes to the front.
    pub waits: Option<Given>,
    pub opening: Option<Opening>,
    pub dialog: Option<Dialog>,
    pub saving: Option<Pending<Result<(), String>>>,
    pub error: Option<String>,
    /// What didn't open last, and what `error` says of it.
    pub unopened: Option<(String, Refusal)>,
    pub heard: Heard,
    /// The recordings of a set that held several, one of which it opens at a time.
    pub set: Option<Set>,
    /// What it is with nothing open.
    pub start: Start,
    /// The local file the last open found cut off, which Repair a copy repairs.
    pub repairable: Option<PathBuf>,
    pub repairing: Option<Repairing>,
    pub unzipping: Option<Unzipping>,
    /// What waits on the reader's answer to losing the annotations' unsaved changes.
    pub leaving: Option<Leave>,
    /// It was shut, and nothing holds it.
    pub gone: bool,
}

impl Tab {
    /// Takes what its workers have done since the last frame, seen or not.
    pub fn go_on(&mut self, shared: &mut Shared, ctx: &Context) {
        self.poll_export();
        self.poll_dialog(shared, ctx);
        self.poll_repair(shared);
        self.poll_unzip(shared, ctx);
        self.poll_save(shared);
        // Its finished recording takes its place once nothing asks about the one shown.
        let held = self.leaving.is_some() || self.exporting();
        if let Some(capture) = &mut self.capture {
            capture.poll_setup(ctx);
            capture.keep_following(ctx, held);
            if let Some((place, source)) = capture.to_sketch() {
                shared.recent.draw(ctx, place, source);
            }
        }
        // One that opens while an ask waits keeps until it is answered, and while the export form is
        // open until it closes: they are about the capture shown. So is a Save, until it's done, and a
        // change to what is on it, which goes along into a merge.
        let busy = |c: &Capture| c.saving() || c.changing();
        let busy = self.capture.as_ref().is_some_and(busy);
        if self.leaving.is_none()
            && !self.exporting()
            && !busy
            // Its tables may name the decoders of one that came with it.
            && !shared.loading()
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

    /// Before it goes, or the window does: where the reader left off is kept. A Save or an export
    /// under way is cancelled, and its partial file goes before the process does, as the capture's
    /// spool file does.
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

    /// Whether it has nothing, and does nothing.
    pub fn empty(&self) -> bool {
        self.capture.is_none()
            && self.waits.is_none()
            && self.opening.is_none()
            && self.set.is_none()
            && self.unzipping.is_none()
            && self.repairing.is_none()
    }

    /// Whether it has what `given` names open, or is opening it.
    pub fn has(&self, given: &Given) -> bool {
        match (&self.opening, &self.capture) {
            // What's still opening has nowhere to go to yet.
            (Some(opening), _) => {
                let recording = opening.what.converting.is_none();
                let plain = given.sidecar.is_none() && !given.target.aims();
                let at = opening.what.place.as_deref().and_then(Place::of);
                recording && plain && at.is_some() && at == given.at
            }
            (None, Some(capture)) => capture.is(given),
            (None, None) => (self.waits.as_ref()).is_some_and(|waits| waits.is(given)),
        }
    }

    /// Opens what the last window had in it, as it comes to the front.
    pub fn wake(&mut self, shared: &mut Shared, ctx: &Context) {
        if let Some(waits) = self.waits.take() {
            let Given {
                recording,
                sidecar,
                target,
                ..
            } = waits;
            self.open_given(shared, ctx, recording, sidecar, target);
        }
    }

    /// Goes where `given`, which it has, says to.
    pub fn go_to(&mut self, given: Given) {
        if !given.target.aims() {
            return;
        }
        match (&mut self.waits, &mut self.capture) {
            (Some(waits), _) => waits.target = given.target,
            (None, Some(capture)) => capture.go_to(given.target),
            (None, None) => {}
        }
    }

    /// What opens it again as it is, where something does.
    pub fn as_kept(&self) -> Option<Kept> {
        if let Some(waits) = &self.waits {
            let text = |path: &PathBuf| path.to_str().map(str::to_owned);
            return Some(Kept {
                at: text(&waits.recording)?,
                sidecar: waits.sidecar.as_ref().and_then(text),
            });
        }
        match (&self.capture, &self.opening) {
            (Some(capture), _) => Some(Kept {
                at: capture.place.clone()?,
                sidecar: capture.sidecar_kept(),
            }),
            (None, Some(opening)) => Some(Kept {
                at: opening.what.place.clone()?,
                sidecar: None,
            }),
            (None, None) => None,
        }
    }

    /// What the row of tabs calls it.
    pub fn name(&self) -> String {
        match (&self.capture, &self.opening, &self.set, &self.waits) {
            (Some(capture), ..) => capture.name(),
            (None, Some(opening), ..) => opening.what.name.clone(),
            (None, None, Some(set), _) => set.name(),
            (None, None, None, Some(waits)) => waits.name(),
            (None, None, None, None) => {
                (self.unopened()).map_or_else(|| of(EMPTY).to_owned(), |it| it.name)
            }
        }
    }

    /// Where what it shows is, as a whole path or an address.
    pub fn at(&self) -> Option<String> {
        let waits = |waits: &Given| waits.recording.display().to_string();
        match &self.capture {
            Some(capture) => capture.at(),
            None => self.waits.as_ref().map(waits),
        }
    }

    /// Whether something in it isn't saved.
    pub fn unsaved(&self) -> bool {
        (self.capture.as_ref()).is_some_and(|c| c.unsaved() || c.unfinished())
    }

    /// Why nothing more can be asked of the reader, where a dialog waits for its answer.
    pub fn asked(&self, shared: &Shared) -> Option<Marked> {
        let asks = self.dialog.is_some()
            || self.exporting()
            || shared.address.is_some()
            || shared.over_all.is_some()
            || self.leaving.is_some();
        asks.then_some(tr_mark!("Answer the dialog that's open first"))
    }

    /// Why no other file can open, where none can; one that is opening is replaced.
    pub fn busy(&self, shared: &Shared) -> Option<Marked> {
        (self.asked(shared))
            .or((self.repairing.is_some()).then_some(tr_mark!("A copy is still being repaired")))
            .or((self.unzipping.is_some()).then_some(tr_mark!("A zip is still being unzipped")))
    }

    /// The export's form is open.
    pub fn exporting(&self) -> bool {
        (self.capture.as_ref()).is_some_and(|c| c.exporting.is_some())
    }

    /// The window under its tabs: the capture with its shelf; or where none is open, or the list shows
    /// that it was chosen from, what can be. It then gives what the settings drop down from, and what
    /// they stand beside.
    pub fn under_the_tabs(
        &mut self,
        shared: &mut Shared,
        ui: &mut Ui,
        pressed: &mut Vec<Command>,
        theme: usize,
    ) -> Option<(Response, Rect)> {
        let (idle, asked) = (self.busy(shared).is_none(), self.asked(shared).is_some());
        let can_export = self.saving.is_none() && self.opening.is_none() && self.dialog.is_none();
        let converting = (self.opening.as_ref()).is_some_and(|o| o.what.remakes());
        let opening = self.opening.is_some().then_some(OPENING);
        let joins_off = self.busy(shared).or(opening);
        let palette = shared.palettes[theme].clone();
        let frame = egui::Frame::new().fill(ui.visuals().panel_fill);
        let (lists, open) = (self.lists(), self.listed());
        let shown = egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let Some(capture) = self.capture.as_mut().filter(|_| !lists) else {
                let on = empty::On {
                    said: self.heard(shared, ui.ctx()),
                    unopened: self.unopened(),
                    start: &mut self.start,
                    several: self.set.as_mut().map(|set| Several { set, open }),
                    problem: &mut self.error,
                    recent: &mut shared.recent,
                    examples: shared.examples.each(ui.ctx(), &shared.spools),
                    idle,
                    opening: self.opening.is_some(),
                };
                return Some(empty::show(ui, &palette, on, pressed));
            };
            capture.enable_export(can_export);
            capture.enable_joins(joins_off);
            let body = capture.body(ui, &palette, &mut shared.shelf, converting);
            if let Some(at) = capture.repair_at()
                && let Some(repair) = told::linked(ui, &palette, at, Way::Repair(joins_off))
            {
                // Of this one, whatever didn't open over it.
                self.repairable = None;
                pressed.push(repair);
            }
            capture.home(ui.ctx());
            capture.end(ui.ctx());
            capture.back(ui.ctx());
            if !asked && !converting {
                capture.undo_by_key(ui.ctx());
            }
            let asks = body.asked.is_some();
            pressed.extend(body.asked.map(|asked| match asked {
                Asked::Remove(input) => Command::Open(Next::Remove(input)),
                Asked::Add(adding) => Command::Derive(adding),
            }));
            let rests = !asks && self.opening.is_none() && !capture.saving();
            if rests && capture.is_stale(ui.ctx()) {
                pressed.push(Command::MakeAgain);
            }
            pressed.extend(body.joins.map(|folder| Command::Open(Next::Add { folder })));
            match body.rework {
                Some(Ok(rework)) => self.rework(shared, ui.ctx(), rework),
                Some(Err(Refused { change, why })) => self.not_remade(Some(&change), why),
                None => {}
            }
            if body.resized {
                shared.settings.shelf_height = shared.shelf.map(|h| h as u32);
                if let Some(problem) = shared.keep_settings() {
                    self.error = Some(problem);
                }
            }
            None
        });
        shown.inner
    }
}
