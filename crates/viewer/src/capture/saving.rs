//! Save, of a capture or a merge as it's shaped: what it writes and where, and how far it has got.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_desktop::{Pending, Stopped};
use escapement_tickwave_egui::Window;
use escapement_tickwave_egui::view::ChannelKind;
use escapement_tickwave_egui::view::format::annotations::Persistence;
use escapement_tickwave_present::persistence::renamed;

use super::Capture;
use super::off::WRITING;
use crate::capture_list::Shaping;
use crate::carry::{self, Axis, Carried, Laid, Opens};
use crate::convert::{Converting, Progress};
use crate::folders::filename;
use crate::merge::stem_of;
use crate::save::{Carry, Carrying, MergePlan, Plan, Written};
use crate::source::Source;

/// A Save under way.
pub(super) struct Saving {
    /// How far it has got; dropped, it stops.
    converting: Converting,
    copies: bool,
    destination: PathBuf,
    result: Pending<Result<(Capture, Written), String>>,
}

impl Saving {
    /// Starts `plan` on a worker, which then opens what it wrote.
    fn start(ctx: &egui::Context, plan: Plan) -> Result<Self, String> {
        let progress = Progress::new(ctx);
        let (copies, destination) = (plan.copies(), plan.destination().to_owned());
        let (worker, worker_ctx) = (Arc::clone(&progress), ctx.clone());
        let to = Source::File(destination.clone());
        let started = Pending::cancellable(ctx, "tickwave save", move |cancelled| {
            let written = plan.write(&worker, cancelled)?;
            let capture = Capture::open_source(&worker_ctx, to, None).map_err(|f| f.words())?;
            Ok((capture, written))
        });
        Ok(Self {
            converting: Converting(progress),
            copies,
            destination,
            result: started.map_err(|why| format!("Could not start the save: {why}"))?,
        })
    }

    fn line(&self) -> String {
        match self.copies {
            true => format!("Saving {}", filename(&self.destination)),
            false => self.converting.0.line(),
        }
    }
}

impl Capture {
    /// Whether the shaped capture or merge can be saved as the list stands; where it can't, why is
    /// said.
    pub fn save_check(&mut self) -> bool {
        let Some(shaping) = self.stage.shaping_mut() else {
            return false;
        };
        let checked = match shaping.merged() {
            Some(merging) => (shaping.merge_settings(merging, String::new())).map(drop),
            None => shaping.chosen().map(drop),
        };
        match checked {
            Ok(()) => true,
            Err(why) => {
                shaping.cannot_save(why);
                false
            }
        }
    }

    /// Where Save offers to write: where it last wrote, else beside the capture, or a merge's first
    /// recording, by the name it's to have.
    pub fn save_destination(&self) -> PathBuf {
        let at = self.path();
        match self.stage.shaping() {
            Some(shaping) => shaping.destination(at),
            None => at,
        }
    }

    /// Saves the shaped capture or merge to `destination` on a worker, or says why the list can't be
    /// saved.
    pub fn start_save(&mut self, ctx: &egui::Context, destination: PathBuf) {
        let Some(plan) = self.plan(destination) else {
            return;
        };
        // The dialog that asked where leaves the window to the reader.
        let plan = match self.unfinished() {
            true => Err(WRITING.to_owned()),
            false => plan,
        };
        let problem = match plan.and_then(|plan| Saving::start(ctx, plan)) {
            Ok(saving) => {
                self.drop_form();
                self.saving = Some(saving);
                None
            }
            Err(why) => Some(why),
        };
        if let Some(shaping) = self.stage.shaping_mut() {
            shaping.problem = problem;
        }
    }

    /// What a Save to `destination` writes, or what is wrong with the list; None for a recording. A
    /// capture is converted with the list's settings and the notes and decoders on it, to open as
    /// the view stands, or its recording copied where the settings are what that conversion took. A
    /// merge's recordings are merged with the list's settings, the generator files it bundles named
    /// after `destination`, as `tickwave merge` names them after its output.
    fn plan(&self, destination: PathBuf) -> Option<Result<Plan, String>> {
        let shaping = self.stage.shaping()?;
        if let Some(merging) = shaping.merged() {
            let stem = stem_of(&filename(&destination));
            let settings = shaping.merge_settings(merging, stem);
            return Some(settings.map(|settings| {
                Plan::Merge(MergePlan {
                    inputs: merging.inputs.clone(),
                    settings,
                    first: self.on_first(),
                    decoders: self.merge_decoders(),
                    opens: self.opens(),
                    destination,
                })
            }));
        }
        let chosen = match shaping.chosen() {
            Ok(chosen) => chosen,
            Err(why) => return Some(Err(why)),
        };
        let carry = Carry {
            carrying: self.carried(),
            kept: shaping.kept(&chosen),
            opens: self.opens(),
        };
        let converted = match &self.source {
            Source::Converted(c) => c.spool.reopen().ok(),
            _ => None,
        };
        let plan = shaping.plan(chosen, carry, converted, destination)?;
        Some(Ok(Plan::Capture(plan)))
    }

    /// The recording a Save under way wrote, opened, and what the Save found, once it's done. Where
    /// it wrote is where the next Save offers. One that failed says why.
    pub fn poll_save(&mut self) -> Option<(Capture, Written)> {
        let done = self.saving.as_ref()?.result.poll()?;
        let destination = self.saving.take()?.destination;
        let shaping = self.stage.shaping_mut()?;
        let stopped = |Stopped| {
            let name = filename(&destination);
            Err(format!("Could not save {name}: the save stopped"))
        };
        match done.unwrap_or_else(stopped) {
            Ok(written) => {
                shaping.saved_to(destination);
                self.undoing.begins();
                Some(written)
            }
            Err(why) => {
                shaping.problem = Some(why);
                None
            }
        }
    }

    /// How far a Save under way has got.
    pub fn save_line(&self) -> Option<String> {
        self.saving.as_ref().map(Saving::line)
    }

    /// A Save is under way.
    pub fn saving(&self) -> bool {
        self.saving.is_some()
    }

    /// Something waits to be written until the recording is decoded for it.
    pub fn decodes_to_save(&self) -> bool {
        (self.annotating.editing.document()).is_some_and(|d| d.decodes().is_some())
    }

    /// Cancel: a Save under way stops.
    pub fn cancel_save(&mut self) {
        self.saving = None;
        if let Some(document) = self.annotating.editing.document_mut() {
            document.cancel_write();
        }
    }

    /// Cancels a Save under way and waits, a few seconds at most, for its worker to stop, so its
    /// partial file goes before the process does.
    pub fn stop_save(&mut self) {
        if let Some(saving) = self.saving.take() {
            saving.converting.0.cancel();
            saving.result.stop();
        }
    }

    /// The capture is shaped, and what Save would write isn't the capture as converted.
    pub fn capture_changed(&self) -> bool {
        self.stage.shaping().is_some_and(Shaping::changed)
    }

    /// What Save carries into the recording it writes, where there are notes or decoders on the
    /// shaped capture: its sidecar's text, and the header it's held to.
    pub fn carried(&self) -> Option<Carrying> {
        self.stage.shaping()?;
        let Some(doc) = self.annotating.editing.document() else {
            // Not read yet: what it was converted again with, to add a channel.
            let sidecar = self.annotating.sidecar.as_ref()?;
            let header = Arc::clone(&self.stage.shaping()?.first()?.header);
            return Some(Carrying {
                hand: sidecar.hand.clone(),
                header,
            });
        };
        if doc.notes() == 0 && self.decoding.recipe.analyses.is_empty() {
            return None;
        }
        let (hand, header) = doc.carrying();
        Some(Carrying { hand, header })
    }

    /// How the view stands, by the names and on the axis of what Save writes: the first recording
    /// of a merge where its alignment puts it. A view of all the data as captured has no window,
    /// though a channel moved ends past it.
    pub(super) fn opens(&self) -> Opens {
        let shaping = self.stage.shaping();
        let named = self.saved_names();
        let end = shaping.map_or_else(|| self.viewer.recording(|r| r.length()), Shaping::end);
        let window = match &self.state.window {
            Window::At(window) if window.start <= 0 && window.end >= end => None,
            Window::At(window) => Some((window.clone(), self.saved_axis())),
            Window::Follow { .. } => None,
        };
        Opens {
            channels: (self.rows.shown())
                .filter(|&c| self.saves(c))
                .map(|c| named[c].clone())
                .collect(),
            window,
            expected: self.decoding.expected().to_vec(),
            hidden: Some(self.saved_hidden()),
            laid: self.laid(),
        }
    }

    /// The ids of the decoders hidden, of those that Save writes.
    fn saved_hidden(&self) -> Vec<String> {
        let mut hidden = self.hidden_decoders();
        if self.stage.shaping().is_some() && !hidden.is_empty() {
            let decoders = self.decoders_by_saved_name().decode;
            hidden.retain(|id| decoders.iter().any(|d| d.id == *id));
        }
        hidden
    }

    /// The persistence views as Save is to write them, where the file it writes hasn't them.
    fn laid(&self) -> Option<Laid> {
        let lays = &self.folding.lays;
        let tables = lays.unsaved().then(|| lays.written())?;
        let of = tables.len();
        let tables = self.by_saved_name(tables);
        Some(Laid {
            left_out: of - tables.len(),
            tables,
            on: self.saved_axis(),
        })
    }

    /// The persistence views `tables` by the names of what Save writes, without those of what it
    /// leaves out.
    fn by_saved_name(&self, tables: Vec<Persistence>) -> Vec<Persistence> {
        if self.stage.shaping().is_none() {
            return tables;
        }
        let names = self.saved_names();
        let channel = |name: &str| {
            let c = self.channels.iter().position(|c| c.name == name)?;
            self.saves(c).then(|| names[c].clone())
        };
        let decoders = self.decoders_by_saved_name().decode;
        let decoder = |id: &str| decoders.iter().any(|d| d.id == id);
        (tables.iter())
            .filter_map(|table| renamed(table, channel, decoder))
            .collect()
    }

    /// Goes on with the persistence views that the reader had opened on `shaped`, whose Save wrote
    /// this recording: the one that shows, and those that aren't in the file.
    pub fn carry_laid(&mut self, shaped: &Self) {
        let to = self
            .viewer
            .recording(|r| Axis::of(r.timebase(), r.sources()));
        let opened = Laid {
            tables: shaped.by_saved_name(shaped.folding.lays.opened()),
            on: shaped.saved_axis(),
            left_out: 0,
        };
        self.folding.lays.open(opened.over(to, self.length));
        self.folding.lays.show(shaped.folding.shown());
    }

    /// The axis the view shows, a merge's by its first recording where the alignment puts it.
    fn saved_axis(&self) -> Axis {
        let mut axis = (self.viewer).recording(|r| Axis::of(r.timebase(), r.sources()));
        if let Some(shaping) = self.stage.shaping().filter(|s| s.merged().is_some()) {
            axis.origin += shaping.shape.align(0);
        }
        axis
    }

    /// Each channel's own name.
    pub fn own_names(&self) -> Vec<String> {
        self.channels.iter().map(|c| c.name.clone()).collect()
    }

    /// Each channel's name in what Save writes: the one typed for it, else its own.
    pub fn saved_names(&self) -> Vec<String> {
        let mut names = self.own_names();
        for (c, name) in (self.stage.shaping())
            .map(Shaping::names)
            .unwrap_or_default()
        {
            names[c] = name;
        }
        names
    }

    /// The decoders running, reading the channels Save writes by the names it gives them, and how
    /// many of them read one it leaves out.
    pub(super) fn decoders_by_saved_name(&self) -> Carried {
        let tables = self.decoding.recipe.to_tables();
        let names = self.saved_names();
        let named = |name: &str| {
            let c = self.channels.iter().position(|c| c.name == name)?;
            self.saves(c).then(|| names[c].clone())
        };
        let decode = carry::decoders(&tables, named);
        Carried {
            decoders: tables.len() - decode.len(),
            decode,
            ..Default::default()
        }
    }

    /// Whether Save writes channel `c`: one whose row the list takes, or a merge's derived one, which
    /// has no row, of two it takes. One of a capture that has no row was removed.
    pub(super) fn saves(&self, c: usize) -> bool {
        let row = |c| self.stage.shaping().and_then(|s| s.taken(c));
        match (row(c), &self.channels[c].kind, self.stage.merging()) {
            (Some(false), ..) => false,
            (_, &ChannelKind::Derived { operands: (a, b) }, Some(_)) => {
                row(a).unwrap_or(true) && row(b).unwrap_or(true)
            }
            (Some(true), ..) => true,
            (None, ChannelKind::Derived { .. }, _) => self.stage.shaping().is_none(),
            (None, ..) => true,
        }
    }
}
