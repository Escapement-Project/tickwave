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

/// What is opening in the place of the recording it was made from, or of the one made from it.
pub enum Reworking {
    Change {
        change: Change,
        /// The recording's notes as this began, which it has.
        standing: Standing,
    },
    Back,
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
    /// The notes of agents that the reader has taken out.
    gone: Vec<String>,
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

impl Capture {
    /// The change of the channels that the reader asked for, once the notes have nothing under way:
    /// they go into what is made. Why it can't be is said where it was asked for.
    pub(super) fn take_rework(&mut self, ctx: &egui::Context) -> Option<Rework> {
        let asked = self.works.asked.take()?;
        if let Rework::Back = asked {
            return Some(asked);
        }
        let refused = match &self.annotating.editing {
            Editing::Failed(why) => Some(why.clone()),
            Editing::Ready(document) => document.unwritten().map(str::to_owned),
            Editing::Idle | Editing::Loading { .. } => None,
        };
        if let Some(why) = refused {
            self.works.sheet.failed(&why);
            return None;
        }
        if self.standing().is_some() {
            return Some(asked);
        }
        self.works.asked = Some(asked);
        self.read_notes(ctx);
        None
    }

    /// What has changes that aren't saved.
    pub fn changed(&self) -> &'static [&'static str] {
        let notes = |r: &Reworked| r.noted || self.notes_changed();
        match self.stage.reworked().map(notes) {
            None => &["annotations"],
            Some(false) => &["channels"],
            Some(true) => &["channels", "annotations"],
        }
    }

    /// None while the notes aren't read, or change.
    pub fn standing(&self) -> Option<Standing> {
        let (hand, gone) = self.annotating.editing.document()?.stands()?;
        Some(Standing {
            hand: hand.to_owned(),
            gone: gone.to_vec(),
            laid: self.folding.lays.written(),
        })
    }

    /// What makes this recording anew with `change`, with its notes as they stand.
    pub fn remade(&self, change: Change) -> Option<Remade> {
        Some(Remade {
            source: self.source.clone(),
            id: self.viewer.recording(|r| r.content_id())?,
            change,
            files: Box::new(self.annotating.editing.document()?.bundled(self.opens())),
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
        let under = |name: &str| {
            let added = change.add.iter().find(|d| d.name == name)?;
            let from = added.operands().first().cloned()?;
            shown.shows(&from).then_some(from)
        };
        let listed = self.listed(&shown, under);
        self.goes_on(ctx, &mut shown, &listed);
        self.open_document(ctx);
    }

    /// Takes the place of `shown`, which was made from this one.
    pub fn back_from(&mut self, ctx: &egui::Context, mut shown: Capture) {
        if let Stage::Reworked(was) = std::mem::replace(&mut shown.stage, Stage::Recording) {
            self.works.own = was.makes.over.is_some();
            if let Some(saved) = was.before.saved {
                self.stage = Stage::Saved(saved);
            }
        }
        let own: Vec<String> = self.channels.iter().map(|c| c.name.clone()).collect();
        let under = |name: &str| {
            let at = own.iter().position(|n| n == name)?;
            let before = own[..at].iter().rev();
            before.into_iter().find(|n| shown.shows(n)).cloned()
        };
        let listed = self.listed(&shown, under);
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

    fn shows(&self, name: &str) -> bool {
        let channel = self.channels.iter().position(|c| c.name == name);
        channel.is_some_and(|c| self.rows.shows(c))
    }

    /// The channels in the order `shown` has them, each that it hasn't after the one `under` gives for
    /// it, or last.
    fn listed(&self, shown: &Capture, under: impl Fn(&str) -> Option<String>) -> Vec<usize> {
        let place = |name: &str| self.channels.iter().position(|c| c.name == name);
        let named = |&c: &usize| place(&shown.channels[c].name);
        let mut listed: Vec<usize> = shown.rows.order.iter().filter_map(named).collect();
        for (c, channel) in self.channels.iter().enumerate() {
            if !listed.contains(&c) {
                let over = under(&channel.name).and_then(|name| place(&name));
                let at = over.and_then(|over| listed.iter().position(|&l| l == over));
                listed.insert(at.map_or(listed.len(), |at| at + 1), c);
            }
        }
        listed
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
