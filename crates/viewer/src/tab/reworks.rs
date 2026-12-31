//! A recording made anew with other channels worked out from its own, or opened again without: what
//! takes its place stands as it does.

use std::sync::Arc;

use eframe::egui::Context;
use escapement_tickwave_import::merge::worked::Change;
use escapement_tickwave_words::tr;

use super::Tab;
use crate::capture::{Capture, Rework, Reworking, made};
use crate::capture_words::listed;
use crate::convert::{Converting, Progress};
use crate::opening::Opens;
use crate::shared::Shared;

impl Tab {
    /// Makes the recording shown anew, or opens it as it was, as the open under way; Cancel leaves what
    /// is shown.
    pub fn rework(&mut self, shared: &mut Shared, ctx: &Context, rework: Rework) {
        let Some(shown) = &self.capture else { return };
        let what = Opens {
            name: shown.name(),
            ..Opens::default()
        };
        match rework {
            Rework::Change(change) => {
                let made = shown.remade(change.clone()).zip(shown.standing());
                let Some((remade, standing)) = made else {
                    return;
                };
                let (spools, progress) = (shared.spools.clone(), Progress::new(ctx));
                let what = Opens {
                    converting: Some(Converting(Arc::clone(&progress))),
                    rework: Some(Reworking::Change { change, standing }),
                    ..what
                };
                self.begin(shared, ctx, what, move |ctx, _, _| {
                    made::reworked(ctx, remade, &spools, &progress)
                });
            }
            Rework::Back => {
                let Some(opens) = shown.stage.reworked().map(|r| r.opens()) else {
                    return;
                };
                let what = Opens {
                    rework: Some(Reworking::Back),
                    ..what
                };
                let left = shared.left_off();
                self.begin(shared, ctx, what, move |ctx, _, _| opens.open(ctx, left));
            }
        }
    }

    /// Shows `opened` as the recording shown stands. One made while the notes changed is made again,
    /// with those.
    pub fn place_rework(
        &mut self,
        shared: &mut Shared,
        ctx: &Context,
        mut opened: Capture,
        rework: Reworking,
    ) {
        let Some(mut shown) = self.capture.take() else {
            return;
        };
        match rework {
            Reworking::Change { change, standing }
                if shown.standing().as_ref() != Some(&standing) =>
            {
                shown.works.asked = Some(Rework::Change(change));
                self.capture = Some(shown);
                return;
            }
            Reworking::Change { change, .. } => opened.made_from(ctx, shown, &change),
            Reworking::Back => opened.back_from(ctx, shown),
        }
        opened.heed(&shared.settings);
        opened.works.spools.clone_from(&shared.spools);
        self.capture = Some(opened);
    }

    /// Says why the shown capture wasn't made anew, with `change` where only that differs: in the sheet
    /// or the form of the channel that was to be added, while that is open.
    pub fn not_remade(&mut self, change: Option<&Change>, why: String) {
        let out = change.filter(|change| change.add.is_empty());
        let out = out.map_or(&[][..], |change| &change.remove);
        if !out.is_empty() {
            self.error = Some(tr!(
                "{name} can't be taken out: {why}",
                name = listed(out),
                why
            ));
            return;
        }
        let works = self.capture.as_mut().map(|c| &mut c.works);
        if !works.is_some_and(|works| works.failed(&why)) {
            self.error = Some(why);
        }
    }
}
