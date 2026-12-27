//! Save, of a capture or a merge as it's shaped: what it writes and where, and how far it has got.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_egui::Window;
use escapement_tickwave_egui::view::ChannelKind;

use super::{Capture, Stage};
use crate::capture_list::Shaping;
use crate::carry::{self, Axis, Carried, Opens};
use crate::convert::Progress;
use crate::folders::filename;
use crate::merge::stem_of;
use crate::save::{Carry, Carrying, MergePlan, Written};
use crate::source::Source;

impl Capture {
    /// Whether the shaped capture or merge can be saved as the list stands; where it can't, the
    /// row at the foot says why.
    pub fn save_check(&mut self) -> bool {
        let (checked, shaping) = match &mut self.stage {
            Stage::Merge { merging, shaping } => {
                let settings = shaping.merge_settings(merging, String::new());
                (settings.map(drop), shaping)
            }
            Stage::Shaped(shaping) => (shaping.chosen().map(drop), shaping),
            Stage::Recording | Stage::Followed(_) | Stage::Saved(_) => return false,
        };
        match checked {
            Ok(()) => true,
            Err(why) => {
                shaping.problem = Some(why);
                false
            }
        }
    }

    /// Where Save offers to write: where it last wrote, else where the converted capture stands,
    /// `<stem>.tickwave` beside the capture; a merge's, its recordings' stems joined by `+` beside
    /// the first.
    pub fn save_destination(&self) -> PathBuf {
        (self.stage.shaping())
            .and_then(|s| s.last.clone())
            .unwrap_or_else(|| self.path())
    }

    /// Saves the shaped capture to `destination` on a worker, `progress` counting its passes, with
    /// the notes and decoders on it, to open as the view stands: the list's settings, or, where
    /// they are what the first conversion took, a copy of its recording. A merge's recordings are
    /// merged with the list's settings, the generator files it bundles named after `destination`,
    /// as `tickwave merge` names them after its output.
    pub fn start_save(
        &mut self,
        ctx: &egui::Context,
        destination: PathBuf,
        progress: Arc<Progress>,
    ) {
        let opens = self.opens();
        let decoders = self.decoders_by_saved_name();
        if let Stage::Merge { merging, shaping } = &mut self.stage {
            let stem = stem_of(&filename(&destination));
            match shaping.merge_settings(merging, stem) {
                Ok(settings) => {
                    let plan = MergePlan {
                        inputs: merging.inputs.clone(),
                        settings,
                        decoders,
                        opens,
                        destination,
                    };
                    shaping.save_merge(ctx, plan, progress);
                }
                Err(why) => shaping.problem = Some(why),
            }
            return;
        }
        let first = match &self.source {
            Source::Converted(c) => c.spool.reopen().ok(),
            _ => None,
        };
        let carried = self.carried();
        let Stage::Shaped(shaping) = &mut self.stage else {
            return;
        };
        match shaping.chosen() {
            Ok(chosen) => {
                let carry = Carry {
                    carrying: carried,
                    kept: shaping.kept(&chosen),
                    opens,
                };
                shaping.save(ctx, chosen, carry, first, destination, progress)
            }
            Err(why) => shaping.problem = Some(why),
        }
    }

    /// The recording a Save under way wrote, opened, once it has; a Save that failed says why on
    /// the toolbar's line.
    pub fn poll_save(&mut self) -> Option<Written> {
        let shaping = self.stage.shaping_mut()?;
        match shaping.poll_save()? {
            Ok(written) => Some(written),
            Err(why) => {
                shaping.problem = Some(why);
                None
            }
        }
    }

    /// Cancels a Save under way, its partial file gone once this returns, or a few seconds on.
    pub fn stop_save(&mut self) {
        if let Some(shaping) = self.stage.shaping_mut() {
            shaping.stop_save();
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
            Window::At(window) => {
                let mut axis = (self.viewer).recording(|r| Axis::of(r.timebase(), r.sources()));
                if self.stage.merging().is_some() {
                    axis.origin += shaping.map_or(0, |s| s.shape.align(0));
                }
                Some((window.clone(), axis))
            }
            Window::Follow { .. } => None,
        };
        Opens {
            channels: (self.order.iter().copied())
                .filter(|&c| self.shows(c) && self.saves(c))
                .map(|c| named[c].clone())
                .collect(),
            window,
        }
    }

    /// Each channel's name in what Save writes: the one typed for it, else its own.
    fn saved_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.channels.iter().map(|c| c.name.clone()).collect();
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
    fn decoders_by_saved_name(&self) -> Carried {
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
        match (row(c), &self.channels[c].kind, &self.stage) {
            (Some(false), ..) => false,
            (_, &ChannelKind::Derived { operands: (a, b) }, Stage::Merge { .. }) => {
                row(a).unwrap_or(true) && row(b).unwrap_or(true)
            }
            (Some(true), ..) => true,
            (None, ChannelKind::Derived { .. }, _) => self.stage.shaping().is_none(),
            (None, ..) => true,
        }
    }
}
