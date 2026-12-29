//! The channels worked out from others here: what the sheet beside `+ Row` takes to work one out, and
//! what makes the small recording for its picture.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::Context;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_import::derive::Derive;

use super::Capture;
use crate::capture_list::Shaping;
use crate::spool;
use crate::worked_out::{With, Work, WorkedOut};

/// The sheet for one, and the folder for what it makes of the recording.
pub struct Works {
    pub sheet: WorkedOut,
    pub spools: PathBuf,
}

impl Default for Works {
    fn default() -> Self {
        Self {
            sheet: WorkedOut::default(),
            spools: spool::folder(),
        }
    }
}

impl Capture {
    /// The sheet, while it is open, before the graph is drawn, which would have its Escape. One can be
    /// added while `idle`.
    pub(super) fn worked_out_sheet(&mut self, ctx: &Context, palette: &Palette, idle: bool) {
        let (Some(by), Some(shaping)) = (&self.adds_from, self.stage.shaping_mut()) else {
            return;
        };
        if idle {
            self.works.sheet.rests();
        }
        let choices = shaping.choices();
        let with = With {
            choices: &choices,
            names: &shaping.called(),
            viewer: &self.viewer,
            channel: &|key| shaping.channel_of(key),
            idle,
        };
        let tries = |d: &Derive| of_capture(shaping, d, &self.works.spools);
        let asked = self.works.sheet.show(ctx, palette, by, &with, tries);
        if let Some(asked) = asked {
            match shaping.add(asked) {
                Ok(()) => self.works.sheet.adds(),
                Err(why) => self.works.sheet.refused(why),
            }
        }
    }
}

/// Converts only `asked` and what it takes of the capture that `shaping` shapes.
fn of_capture(shaping: &Shaping, asked: &Derive, spools: &Path) -> Result<Work, String> {
    let first = shaping.first().ok_or("there is no capture to read")?;
    let (channels, settings) = shaping.alone(asked)?;
    let (origin, spools) = (Arc::clone(&first.origin), spools.to_owned());
    Ok(Box::new(move |progress| {
        let mut spool = spool::create(&spools).map_err(|e| e.to_string())?;
        (origin.captured)
            .convert(&channels, None, &settings, progress, spool.as_file_mut())
            .map_err(|e| e.to_string())?;
        Ok(spool)
    }))
}
