//! The reader's notes and decoders on a recording followed: edited over a finished recording that
//! stands in for it, and put with those of the finished one once it's there.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::Viewer;
use escapement_tickwave_format::annotations;
use escapement_tickwave_format::edit::Fields;
use escapement_tickwave_words::tr;

use super::Followed;
use crate::annotation_edit::{Document, Editing, Mode};
use crate::capture::writing::Writing;
use crate::capture::{Capture, Stage};
use crate::explain::Failure;
use crate::left::{Changed, Left};
use crate::source::{Converted, Source};

/// What the notes are edited over, as a live recording is read with no sidecar.
pub(super) struct StandIn {
    source: Source,
    viewer: Arc<Viewer>,
}

impl StandIn {
    pub(super) fn spool(&self) -> Option<&Path> {
        self.source.spool()
    }
}

/// What the reader has on a recording followed, which goes with it to the finished one.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Kept {
    notes: Vec<Fields>,
    decoders: Recipe,
}

impl Kept {
    /// How the finished recording opens with the decoders, beside its own.
    pub(super) fn left(&self) -> Left {
        let (saved, mine) = (Vec::new(), self.decoders.to_tables());
        Left {
            decoders: (!mine.is_empty()).then_some(Changed { saved, mine }),
            ..Left::default()
        }
    }
}

fn words(why: impl std::fmt::Display) -> String {
    why.to_string()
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
    /// What the document is read from and shown in.
    pub(in crate::capture) fn edited(
        &mut self,
        ctx: &egui::Context,
    ) -> Result<(Source, Arc<Viewer>), String> {
        let Stage::Followed(followed) = &mut self.stage else {
            return Ok((self.source.clone(), Arc::clone(&self.viewer)));
        };
        let over = followed.stand_in(ctx, &self.source)?;
        Ok((over.source.clone(), Arc::clone(&over.viewer)))
    }

    /// Has the list read again what the viewers show: on a recording followed, the reader's notes
    /// and its writer's.
    pub(in crate::capture) fn read_list(&mut self, ctx: &egui::Context) {
        let followed = self.stage.followed();
        let notes = followed.and_then(|f| Some(Arc::clone(&f.stand_in.as_ref()?.viewer)));
        let from = notes.into_iter().chain([Arc::clone(&self.viewer)]);
        (self.navigating.navigation).reload(ctx, from.collect());
    }

    /// Shows the document's notes over a recording followed. False where it's a finished one,
    /// whose own viewer has them.
    pub(in crate::capture) fn show_notes(&self) -> bool {
        let Some(over) = self.stage.followed().and_then(|f| f.stand_in.as_ref()) else {
            return false;
        };
        let notes = over.viewer.recording(|r| r.moved(&[]));
        self.viewer.annotate_from(notes.ok());
        true
    }

    /// What the reader has on a recording followed; none while a note is being read or changed, or
    /// a question about them waits. The one being written goes with it as it is.
    pub(super) fn kept(&self) -> Option<Kept> {
        let annotating = &self.annotating;
        if annotating.asking.is_some() || annotating.writing.as_ref().is_some_and(Writing::busy) {
            return None;
        }
        let notes = match &self.annotating.editing {
            Editing::Idle | Editing::Failed(_) => Vec::new(),
            Editing::Loading { .. } => return None,
            Editing::Ready(document) => document.settled()?.to_vec(),
        };
        Some(Kept {
            notes,
            decoders: self.decoding.running(),
        })
    }

    /// This recording, just opened from its file, with what is `kept` beside its own notes and
    /// decoders, as changes not saved.
    pub(super) fn bringing(mut self, kept: &Kept) -> Result<Self, Failure> {
        let opened = Document::open(
            self.source.clone(),
            Arc::clone(&self.viewer),
            self.annotating.sidecar.clone(),
            Mode {
                placed: self.annotating.placed,
                ..Mode::default()
            },
        );
        let recipe = self.decoders_of(&kept.left());
        let changed = recipe != self.decoding.saved_recipe();
        let text = changed.then(|| annotations::recipe_text(&recipe.to_tables()));
        let brought = opened.and_then(|mut document| {
            let aliases = document.bring(&kept.notes, text)?;
            Ok((document, aliases))
        });
        let (document, aliases) = match brought {
            Ok(brought) => brought,
            Err(why) if *kept == Kept::default() => {
                self.annotating.editing = Editing::Failed(why);
                return Ok(self);
            }
            Err(why) => {
                let name = self.source.name();
                return Err(Failure::Other {
                    message: tr!("Could not put the notes on {name}: {why}", name, why),
                });
            }
        };
        self.annotating.editing = Editing::Ready(Box::new(document));
        self.decoding.recipe = recipe;
        *self.annotating.viewed() = self.annotating.read_sidecar();
        if aliases {
            self.decoding.restart();
        }
        Ok(self)
    }
}
