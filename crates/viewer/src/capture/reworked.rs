//! A recording whose channels worked out from others the reader has changed since it was opened. It is
//! in no file until Save makes one of it, and Discard opens the one it was made from again.

use std::path::{Path, PathBuf};

use eframe::egui;
use escapement_tickwave_egui::view::format::annotations::Persistence;
use escapement_tickwave_import::merge::worked::Change;

use super::made::Remade;
use super::{Capture, Saved, Stage};
use crate::annotation_bundle::Filed;
use crate::annotation_edit::{Document, Editing, Makes};
use crate::explain::Failure;
use crate::merge::stem_of;
use crate::sidecar::Agents;
use crate::source::{Hand, Source};
use crate::{facts, left, recent};

/// What no file's name can have, on one system or another.
const NOT_IN_NAMES: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// What the reader asked of a recording's channels.
pub enum Rework {
    Change(Change),
    /// Those it was opened with again.
    Back,
}

/// A change that can't be made, and why.
pub struct Refused {
    pub change: Change,
    pub why: String,
}

/// What of a recording has changes that aren't saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    Annotations,
    Channels,
    Both,
}

/// What is opening in the place of the recording it was made from, or of the one made from it.
pub enum Reworking {
    Change {
        change: Change,
        /// The recording's notes as this began, which it has.
        standing: Standing,
    },
    Back,
}

impl Reworking {
    pub fn change(&self) -> Option<&Change> {
        match self {
            Reworking::Change { change, .. } => Some(change),
            Reworking::Back => None,
        }
    }
}

pub struct Reworked {
    before: Before,
    makes: Makes,
    /// Its notes had changes of their own that no file has.
    noted: bool,
}

/// The recording it was made from, as it was opened.
struct Before {
    opens: Reopens,
    /// What the list of tabs has the sidecar by (`Capture::sidecar_kept`).
    sidecar: Option<String>,
    /// What Save wrote it from.
    saved: Option<Saved>,
    /// Its channels in the order of the rows, by name, as the first change was made.
    rows: Vec<String>,
}

/// What opens a recording again with the notes it was opened with.
#[derive(Clone)]
pub struct Reopens {
    source: Source,
    hand: Option<Hand>,
    /// Where the sidecar was read, where that was an address.
    address: Option<String>,
}

/// The notes and the persistence views as they stand, for a recording made of this one to have.
#[derive(PartialEq)]
pub struct Standing {
    hand: String,
    /// The notes of agents that the reader has taken out or put back.
    agents: Agents,
    laid: Vec<Persistence>,
}

impl Reworked {
    /// The recording it was made from.
    pub fn source(&self) -> &Source {
        &self.before.opens.source
    }

    pub fn opens(&self) -> Reopens {
        self.before.opens.clone()
    }

    pub fn makes(&self) -> &Makes {
        &self.makes
    }

    pub fn sidecar(&self) -> Option<&String> {
        self.before.sidecar.as_ref()
    }

    pub fn saved(&self) -> Option<&Saved> {
        self.before.saved.as_ref()
    }
}

impl Reopens {
    /// Reopens it, for its view to be that of the one shown; `left` is where the reader left off.
    pub fn open(self, ctx: &egui::Context, left: Option<left::From>) -> Result<Capture, Failure> {
        let mut capture = Capture::open_source(ctx, self.source, self.hand)?;
        capture.sidecar_from(self.address);
        let left = left.zip(capture.leaving());
        if let Some(left) = left.and_then(|(from, open)| from.open(&open.id)) {
            capture.had = Some(left);
        }
        Ok(capture)
    }
}

/// The file that Save offers for the recording `source` holds with `change` made, beside it.
fn offered(source: &Source, change: &Change) -> PathBuf {
    let stem = stem_of(&source.name());
    let name = match (change.add.last(), change.remove.last()) {
        (Some(added), _) => format!("{stem}-{}", added.name),
        (None, Some(gone)) => format!("{stem}-without-{gone}"),
        (None, None) => stem,
    };
    let kept = |c: char| match c.is_control() || NOT_IN_NAMES.contains(&c) {
        true => '_',
        false => c,
    };
    let name: String = name.chars().map(kept).collect();
    source.path().with_file_name(format!("{name}.tickwave"))
}

/// The place among `listed` under the nearest of those that stood over `name` in `stood`.
fn under_those_over(name: &str, stood: &[String], listed: &[String]) -> usize {
    let over = stood.iter().take_while(|n| *n != name);
    let at = |over: &String| listed.iter().position(|n| n == over);
    over.filter_map(at).last().map_or(0, |at| at + 1)
}

impl Capture {
    /// The change of the channels that the reader asked for, once the notes have nothing under way:
    /// they go into what is made.
    pub(super) fn take_rework(&mut self, ctx: &egui::Context) -> Option<Result<Rework, Refused>> {
        let change = match self.works.asked.take()? {
            Rework::Back => return Some(Ok(Rework::Back)),
            Rework::Change(change) => change,
        };
        let refused = match &self.annotating.editing {
            Editing::Failed(why) => Some(why.clone()),
            Editing::Ready(document) => document.unwritten().map(str::to_owned),
            Editing::Idle | Editing::Loading { .. } => None,
        };
        if let Some(why) = refused {
            return Some(Err(Refused { change, why }));
        }
        if self.standing().is_some() {
            return Some(Ok(Rework::Change(change)));
        }
        self.works.asked = Some(Rework::Change(change));
        self.read_notes(ctx);
        None
    }

    /// What has changes that aren't saved.
    pub fn changed(&self) -> Lost {
        let notes = |r: &Reworked| r.noted || self.notes_changed();
        match self.stage.reworked().map(notes) {
            None => Lost::Annotations,
            Some(false) => Lost::Channels,
            Some(true) => Lost::Both,
        }
    }

    /// None while the notes aren't read, or change.
    pub fn standing(&self) -> Option<Standing> {
        let (hand, agents) = self.annotating.editing.document()?.stands()?;
        Some(Standing {
            hand: hand.to_owned(),
            agents: agents.clone(),
            laid: self.folding.lays.written(),
        })
    }

    /// What makes this recording anew with `change`, with its notes as they stand.
    pub fn remade(&self, change: Change) -> Option<Remade> {
        let document = self.annotating.editing.document()?;
        let files = Box::new(document.bundled(self.opens(), change.remove.clone()));
        Some(Remade {
            source: self.source.clone(),
            id: self.viewer.recording(|r| r.content_id())?,
            change,
            files,
        })
    }

    /// Takes the place of `shown`, which this was made from with `change`.
    pub fn made_from(&mut self, ctx: &egui::Context, mut shown: Capture, change: &Change) {
        let noted = shown.notes_changed();
        let before = shown.opened_as();
        let sidecar = shown.sidecar_kept();
        let document = shown.annotating.editing.document();
        let over = document
            .filter(|_| shown.works.own)
            .and_then(Document::on_file);
        let (before, noted, over) = match std::mem::replace(&mut shown.stage, Stage::Recording) {
            Stage::Reworked(was) => (was.before, was.noted || noted, was.makes.over),
            stage => {
                let saved = match stage {
                    Stage::Saved(saved) => Some(saved),
                    _ => None,
                };
                let before = Before {
                    opens: before,
                    sidecar,
                    saved,
                    rows: shown.listed_names(),
                };
                (before, noted, over)
            }
        };
        let offers = offered(&before.opens.source, change);
        self.stage = Stage::Reworked(Box::new(Reworked {
            before,
            makes: Makes { offers, over },
            noted,
        }));
        // One in place of another is that one here, by its new name: it has all that one's row had.
        if let ([made], [gone]) = (&change.add[..], &change.remove[..])
            && let Some(was) = shown.channels.iter_mut().find(|c| c.name == *gone)
        {
            was.name.clone_from(&made.name);
        }
        // Each other under the first it's worked out from, or last where that has no row.
        let place = |name: &str, listed: &[String]| {
            let added = change.add.iter().find(|d| d.name == name);
            let from = added.and_then(|added| added.operands().first().cloned());
            let from = from.and_then(|from| shown.channels.iter().position(|c| c.name == from));
            let from = from.filter(|&from| shown.rows.shows(from));
            // Several in one row stand where the first of them does.
            let mut row = from.map_or(Vec::new(), |from| shown.row_of(from));
            row.retain(|&c| shown.rows.shows(c));
            let over =
                (listed.iter()).position(|n| row.iter().any(|&c| shown.channels[c].name == *n));
            over.map_or(listed.len(), |at| at + 1)
        };
        let listed = self.listed(&shown, place);
        self.goes_on(ctx, &mut shown, &listed);
        self.open_document(ctx);
    }

    /// Takes the place of `shown`, which was made from this one.
    pub fn back_from(&mut self, ctx: &egui::Context, mut shown: Capture) {
        let mut stood = Vec::new();
        if let Stage::Reworked(was) = std::mem::replace(&mut shown.stage, Stage::Recording) {
            self.works.own = was.makes.over.is_some();
            stood = was.before.rows;
            if let Some(saved) = was.before.saved {
                self.stage = Stage::Saved(saved);
            }
        }
        let place = |name: &str, listed: &[String]| under_those_over(name, &stood, listed);
        let listed = self.listed(&shown, place);
        self.goes_on(ctx, &mut shown, &listed);
        // What went with the notes isn't of the view.
        self.folding.stand(None);
        self.folding.problem = None;
        self.decoding.expect(self.decoding.expect_saved.clone());
    }

    fn goes_on(&mut self, ctx: &egui::Context, shown: &mut Capture, listed: &[usize]) {
        self.place = shown.place.take();
        self.works.sheet = shown.works.sheet.carried();
        self.stand_as(ctx, shown, listed);
    }

    /// The names of the channels in the order of the rows.
    fn listed_names(&self) -> Vec<String> {
        let name = |&c: &usize| self.channels[c].name.clone();
        self.rows.order.iter().map(name).collect()
    }

    /// The channels in the order `shown` has them, each that it hasn't at the place `place` gives for
    /// it among the names of the others.
    fn listed(&self, shown: &Capture, place: impl Fn(&str, &[String]) -> usize) -> Vec<usize> {
        let of = |name: &String| self.channels.iter().position(|c| c.name == *name);
        let mut listed = shown.listed_names();
        listed.retain(|name| of(name).is_some());
        for channel in self.channels.iter() {
            if !listed.contains(&channel.name) {
                listed.insert(place(&channel.name, &listed), channel.name.clone());
            }
        }
        listed.iter().filter_map(of).collect()
    }

    /// What opens the recording shown again as it was opened.
    fn opened_as(&self) -> Reopens {
        let hand = self.annotating.own_sidecar();
        Reopens {
            source: self.source.clone(),
            hand: hand.map(|(sidecar, placed)| match placed {
                true => Hand::Path(sidecar.path.clone()),
                false => Hand::Read(sidecar.clone().into()),
            }),
            address: self.sidecar_url(),
        }
    }

    /// The recording is in the file that Save has made of it, where none had it until then.
    pub(super) fn is_filed(&mut self) {
        let filed = self
            .annotating
            .editing
            .document()
            .and_then(Document::on_file);
        let (Some(_), Some(Filed { at, .. })) = (self.stage.reworked(), filed) else {
            return;
        };
        self.stage = Stage::Recording;
        self.place = recent::file(&at);
        self.works.own = true;
        self.works.wrote.clone_from(&self.place);
        let size = at.metadata().ok().map(|file| file.len());
        let was = std::mem::replace(&mut self.source, Source::File(at));
        self.works.reads = Some(was);
        let name = self.source.name();
        self.described = (self.viewer).recording(|r| facts::describe(r, &name, size));
    }

    /// Where the rows' place under the scrollbar is remembered: a Save leaves it as it is.
    pub(super) fn scrolls_as(&self) -> PathBuf {
        self.works.reads.as_ref().unwrap_or(&self.source).path()
    }

    /// The spool files of what this was made from.
    pub(super) fn earlier_spools(&self) -> impl Iterator<Item = &Path> {
        let made = self.stage.reworked().map(Reworked::source);
        self.works
            .reads
            .iter()
            .chain(made)
            .filter_map(Source::spool)
    }
}
