//! The reader's notes on a recording followed: edited over a finished recording that stands in for it,
//! and put with those of the finished one once it's there.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_egui::Viewer;
use escapement_tickwave_egui::view::format::record::MAX_BUNDLE;
use escapement_tickwave_format::edit::{self, Fields, Op};
use escapement_tickwave_import::sidecar;

use super::Followed;
use crate::annotation_edit::Editing;
use crate::capture::{Capture, Stage};
use crate::explain::Failure;
use crate::sidecar::Sidecar;
use crate::source::{Converted, Hand, Source};

/// What the notes are edited over, as a live recording is read with no sidecar.
pub(super) struct StandIn {
    source: Source,
    pub(super) viewer: Arc<Viewer>,
}

impl StandIn {
    pub(super) fn spool(&self) -> Option<&Path> {
        self.source.spool()
    }
}

/// What the notes are edited over, and the sidecar they start from.
type Edited = (Source, Arc<Viewer>, Option<Arc<Sidecar>>);

fn words(why: impl std::fmt::Display) -> String {
    why.to_string()
}

/// The sidecar the recording `source` holds, which `viewer` shows, else one with nothing in it.
fn held(source: &Source, viewer: &Viewer) -> Result<Sidecar, String> {
    let path = sidecar::beside(&source.path());
    let bundle = viewer.recording(|r| r.bundled_sidecar(MAX_BUNDLE));
    if let Some(bundle) = bundle.map_err(words)? {
        return Sidecar::from_bundle(path, bundle.files);
    }
    let id = viewer.recording(|r| r.content_id()).ok_or("it has no id")?;
    let start = Op::Start {
        recording: source.name(),
        recording_id: id.to_string(),
    };
    Ok(Sidecar {
        path,
        hand: edit::edit("", &start).map_err(words)?,
        files: Vec::new(),
    })
}

/// `text` with `notes` after its own, one whose id it has already under another.
fn with(mut text: String, notes: Vec<Fields>) -> Result<String, edit::Error> {
    let own = edit::fields(&text)?;
    let after = own.len();
    let mut taken: HashSet<String> = own.into_iter().filter_map(|note| note.id).collect();
    for (index, mut fields) in (after..).zip(notes) {
        if let Some(id) = &fields.id
            && taken.contains(id)
        {
            let free = (2..).map(|k| format!("{id}-{k}"));
            fields.id = free.into_iter().find(|id| !taken.contains(id));
        }
        taken.extend(fields.id.clone());
        text = edit::edit(&text, &Op::Insert { index, fields })?;
    }
    Ok(text)
}

impl Followed {
    /// The recording that stands in for this one, of the file `source`, made where there is none yet.
    fn stand_in(&mut self, ctx: &egui::Context, source: &Source) -> Result<&StandIn, String> {
        let stand_in = match self.stand_in.take() {
            Some(stand_in) => stand_in,
            None => {
                let spool = self.following.stand_in().map_err(words)?;
                let viewer = Arc::new(Viewer::open(ctx, spool.path()).map_err(words)?);
                let converted = Converted {
                    spool,
                    name: source.name(),
                    beside: (source.path().parent()).map_or_else(PathBuf::new, Path::to_owned),
                };
                StandIn {
                    source: Source::Converted(Arc::new(converted)),
                    viewer,
                }
            }
        };
        Ok(self.stand_in.insert(stand_in))
    }
}

impl Capture {
    /// What the editor opens over.
    pub(in crate::capture) fn edited(&mut self, ctx: &egui::Context) -> Result<Edited, String> {
        let Stage::Followed(followed) = &mut self.stage else {
            let sidecar = self.annotating.sidecar.clone();
            return Ok((self.source.clone(), Arc::clone(&self.viewer), sidecar));
        };
        let over = followed.stand_in(ctx, &self.source)?;
        let sidecar = held(&over.source, &over.viewer)?;
        let (source, viewer) = (over.source.clone(), Arc::clone(&over.viewer));
        Ok((source, viewer, Some(Arc::new(sidecar))))
    }

    /// Shows the notes on a recording followed as they are now, where it's one.
    pub(in crate::capture) fn show_notes(&mut self, ctx: &egui::Context) -> bool {
        let Some(over) = self.stage.followed().and_then(|f| f.stand_in.as_ref()) else {
            return false;
        };
        let viewer = Arc::clone(&over.viewer);
        self.viewer
            .annotate_from(viewer.recording(|r| r.moved(&[])).ok());
        self.navigating.navigation.reload(ctx, viewer);
        true
    }

    /// The reader's notes on a recording followed; none while they're being read or changed, or
    /// the form in the editor has some that isn't in them.
    pub(super) fn settled(&self) -> Option<Vec<Fields>> {
        match &self.annotating.editing {
            Editing::Idle | Editing::Failed(_) => Some(Vec::new()),
            Editing::Loading { .. } => None,
            Editing::Ready(notes) if notes.occupied().is_some() => None,
            Editing::Ready(notes) => edit::fields(&notes.carrying().0).ok(),
        }
    }

    /// What keeps the finished recording from its place: a note in the form, most of all.
    pub fn waits(&self) -> Option<String> {
        self.stage.followed()?.finished.as_ref()?;
        let why = self.annotating.editing.document()?.occupied()?;
        Some(format!("Finished. {why}."))
    }

    /// This recording, just opened from its file, with `notes` after its own: they're kept nowhere
    /// yet.
    pub(super) fn bringing(self, ctx: &egui::Context, notes: Vec<Fields>) -> Result<Self, Failure> {
        let name = self.source.name();
        let failed = |why: String| Failure::Other {
            message: format!("Could not put the notes on {name}: {why}"),
        };
        let own = match &self.annotating.sidecar {
            Some(sidecar) => Sidecar::clone(sidecar),
            None => held(&self.source, &self.viewer).map_err(failed)?,
        };
        let put = Arc::new(Sidecar {
            hand: with(own.hand.clone(), notes).map_err(|why| failed(words(why)))?,
            path: own.path.clone(),
            files: own.files.clone(),
        });
        let hand = Some(Hand::Read(put));
        let mut opened = Self::open_source(ctx, self.source.clone(), hand)?;
        if let (None, Some(problems)) = (&opened.annotating.sidecar, &opened.annotating.problems) {
            return Err(failed(problems.lines.join("; ")));
        }
        opened.annotating.brought = Some(Arc::new(own));
        if let Some(problems) = self.annotating.problems {
            opened.annotating.problems = Some(problems);
        }
        Ok(opened)
    }
}
