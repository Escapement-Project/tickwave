//! What a merge goes on with of what was shown as another recording was added to it. The decoders read
//! the merge's channels at once, and Save has the rest go along. Taking the others out again gives the
//! recording back as it was.

use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::view::format::annotations::Persistence;
use escapement_tickwave_format::edit;
use escapement_tickwave_present::persistence::renamed;

use super::{Capture, bundled};
use crate::annotation_edit::Document;
use crate::capture_words::coming_along;
use crate::carry::{self, Axis, Carried, Laid, OnFirst};
use crate::sidecar::Sidecar;

#[derive(Default)]
pub(super) struct Begun {
    /// The recording it began with, while it is the first of those merged. A capture is moved about by
    /// value.
    pub(super) first: Option<Box<First>>,
    /// The decoders it was given, by the names its channels have: others are changes made on it.
    brought: Recipe,
}

pub(super) struct First {
    pub(super) capture: Capture,
    /// The decoders and the persistence views on it are kept for it to open with again.
    kept: bool,
    /// The notes written by hand on it, until they're read to be edited.
    notes: usize,
}

impl First {
    fn notes(&self) -> usize {
        let document = self.capture.annotating.editing.document();
        document.map_or(self.notes, Document::notes)
    }
}

impl Capture {
    /// Begins this merge from `shown`, which it has taken in: held whole where it is the first of those
    /// merged. `kept` where the file of where the reader left off has its decoders and views.
    pub fn begin_from(&mut self, ctx: &egui::Context, mut shown: Capture, kept: bool) {
        self.go_on_from(ctx, &mut shown);
        if shown.stage.merging().is_some() {
            return self.lay_over(&shown);
        }
        if self.is_first(&shown.merged_so_far()[0].name) {
            let hand = shown.showing_sidecar();
            let fields = hand.and_then(|sidecar| edit::fields(&sidecar.hand).ok());
            // Nothing of it is drawn until it's given back.
            shown.give_room(0);
            self.begun.first = Some(Box::new(First {
                notes: fields.map_or(0, |fields| fields.len()),
                capture: shown,
                kept,
            }));
        }
    }

    /// Has the decoders of `shown` read this merge's channels, and goes on with the recording that one
    /// began with.
    pub fn go_on_from(&mut self, ctx: &egui::Context, shown: &mut Capture) {
        let first = shown.begun.first.take();
        self.begun.first = first.filter(|f| self.is_first(&f.capture.merged_so_far()[0].name));
        let renamed = |recipe: &Recipe| {
            let tables = carry::decoders(&recipe.to_tables(), |c| self.taken_as(shown, c));
            Recipe::from_tables(&tables).unwrap_or_default()
        };
        let running = shown.decoding.running();
        let recipe = renamed(&running);
        self.begun.brought = match shown.stage.merging() {
            Some(_) => renamed(&shown.begun.brought),
            None => recipe.clone(),
        };
        if recipe.analyses.is_empty() {
            return;
        }
        let (decoding, was) = (&mut self.decoding, &shown.decoding);
        decoding.take_registry(&was.registry());
        decoding.open(was.open_still());
        decoding.hide(was.hidden().to_vec());
        decoding.expect(was.expected().to_vec());
        decoding.expect_written = was.expected().to_vec();
        self.decode(ctx, recipe);
    }

    /// The recording `name` is the first of those merged here.
    fn is_first(&self, name: &str) -> bool {
        let merging = self.stage.merging();
        merging.is_some_and(|m| m.inputs.first().is_some_and(|i| i.name == name))
    }

    /// What this merge calls `channel` of `shown`, which it has taken in.
    fn taken_as(&self, shown: &Capture, channel: &str) -> Option<String> {
        let of = shown.merged_so_far();
        let (input, own) = match shown.stage.merging() {
            None => (&of[0].name, channel),
            Some(was) => {
                let c = was.channels.iter().find(|c| c.name == channel)?;
                (&of[c.input].name, c.own.as_str())
            }
        };
        let merging = self.stage.merging()?;
        let mut channels = merging.channels.iter();
        let same = channels.find(|c| c.own == own && merging.inputs[c.input].name == *input)?;
        Some(same.name.clone())
    }

    /// Goes on with the persistence views set up on `shown`, a merge that this one has taken in.
    fn lay_over(&mut self, shown: &Capture) {
        let mut both = shown.channels.iter().filter_map(|c| {
            let now = self.taken_as(shown, &c.name)?;
            Some((shown.axis_by(&c.name)?, self.axis_by(&now)?))
        });
        let Some((from, to)) = both.next() else {
            return;
        };
        let recipe = self.decoding.running();
        let decoder = |id: &str| recipe.analyses.iter().any(|a| a.id == id);
        let over = |tables: Vec<Persistence>| {
            let named = |view| renamed(view, |c| self.taken_as(shown, c), decoder);
            let laid = Laid {
                tables: tables.iter().filter_map(named).collect(),
                on: from,
                left_out: 0,
            };
            laid.over(to, self.length)
        };
        let was = &shown.folding.lays;
        let (mine, opened) = (over(was.written()), over(was.opened()));
        self.folding.lays.resume(Vec::new(), mine);
        self.folding.lays.open(opened);
        self.folding.lays.show(shown.folding.shown());
    }

    /// The axis this merge shows by where the source of `channel` lies on it.
    fn axis_by(&self, channel: &str) -> Option<Axis> {
        let merging = self.stage.merging()?;
        let input = merging.channels.iter().find(|c| c.name == channel)?.input;
        let c = self.channels.iter().position(|c| c.name == channel)?;
        let mapping = self.viewer.recording(|r| r.mapping(c)).ok()?;
        let align = (self.stage.shaping()).map_or(0, |shaping| shaping.shape.align(input));
        Some(Axis {
            timebase: self.timebase,
            origin: mapping.origin() + align,
            begin_s: 0.0,
        })
    }

    /// The sidecar it shows, its recording's own where no other is over that.
    fn showing_sidecar(&self) -> Option<Arc<Sidecar>> {
        let own = || self.viewer.recording(bundled).map(Arc::new);
        self.annotating.read_sidecar().or_else(own)
    }

    /// What Save has go along of what is on the recording this merge began with.
    pub(super) fn on_first(&self) -> Option<OnFirst> {
        let First { capture, .. } = &**self.begun.first.as_ref()?;
        let merging = self.stage.merging()?;
        let names = self.saved_names();
        let saved = |own: &str, name: &str| {
            let c = self.channels.iter().position(|c| c.name == name)?;
            self.saves(c).then(|| (own.to_owned(), names[c].clone()))
        };
        let channels = merging.channels.iter().filter(|c| c.input == 0);
        Some(OnFirst {
            name: merging.inputs[0].name.clone(),
            source: capture.source.clone(),
            sidecar: capture.showing_sidecar(),
            bundled: capture.annotating.read_sidecar().is_none(),
            laid: capture.folding.lays.written(),
            channels: channels.filter_map(|c| saved(&c.own, &c.name)).collect(),
        })
    }

    /// The decoders on this merge for Save, and what it says they are on: the recording they came with,
    /// or the merge once others are on it.
    pub(super) fn merge_decoders(&self) -> (Carried, String) {
        let first = self.begun.first.as_ref();
        let first = first.filter(|_| self.decoding.recipe == self.begun.brought);
        let of = first.and(self.stage.merging()).map(|m| &m.inputs[0].name);
        let of = of.map_or("the merge", String::as_str);
        (self.decoders_by_saved_name(), of.to_owned())
    }

    /// What is said under a merge's rows of the notes on its recordings.
    pub(super) fn coming_along(&self) -> String {
        let first = self.begun.first.as_ref().zip(self.stage.merging());
        let on = first.map(|(first, merging)| {
            let views = first.capture.folding.lays.written().len();
            (merging.inputs[0].name.as_str(), first.notes(), views)
        });
        coming_along(on)
    }

    /// What is on this merge has changes that aren't saved.
    pub(super) fn merge_changed(&self) -> bool {
        let changed = |f: &First| f.capture.editing_lost(f.kept);
        self.begun.first.as_deref().is_some_and(changed) || !self.set_up_here().is_empty()
    }

    /// What was set up on this merge and isn't saved.
    fn set_up_here(&self) -> Vec<&'static str> {
        let decoders = (self.decoding.recipe != self.begun.brought).then_some("decoders");
        let views = (self.folding.lays.unsaved()).then_some("persistence views");
        decoders.into_iter().chain(views).collect()
    }

    /// The question before recording `k` is taken out of this merge, where something that isn't saved
    /// goes with it.
    pub fn asks_without(&self, k: usize) -> Option<String> {
        let inputs = &self.stage.merging()?.inputs;
        let first = self.begun.first.as_deref().filter(|_| k == 0);
        let lost = match first.filter(|f| f.capture.editing_lost(f.kept)) {
            Some(first) => first.capture.changed().to_vec(),
            // One left alone is as it was before.
            None if inputs.len() == 2 => self.set_up_here(),
            None => return None,
        };
        let (lost, name) = (lost.join(" and the "), &inputs.get(k)?.name);
        (!lost.is_empty()).then(|| {
            format!("The {lost} have changes that aren't saved. Take {name} out and lose them?")
        })
    }

    /// The recording this merge began with, as it was then, for where the others are taken out.
    pub fn take_first(&mut self) -> Option<Capture> {
        Some(self.begun.first.take()?.capture)
    }
}
