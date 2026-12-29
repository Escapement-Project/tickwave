//! The channels worked out from others here: what the sheet beside `+ Row` takes to work one out, and
//! what makes the small recording for its picture.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::Context;
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind};
use escapement_tickwave_egui::{Palette, Viewer};
use escapement_tickwave_import::derive::Derive;
use escapement_tickwave_import::merge::worked::{Change, worked};
use escapement_tickwave_present::worked::Choice;

use super::Capture;
use super::made::read;
use super::off::UNFINISHED;
use super::reworked::Rework;
use crate::capture_list::Shaping;
use crate::source::Source;
use crate::spool;
use crate::worked_out::{With, Work, WorkedOut};

/// The sheet for one, and the folder for what it makes of the recording.
pub struct Works {
    pub sheet: WorkedOut,
    pub spools: PathBuf,
    /// What the reader asked of a recording's channels, until its notes have nothing under way.
    pub asked: Option<Rework>,
    /// A Save here made the recording's file, so the next writes that again without asking where.
    pub own: bool,
    /// The file a Save has just made, for the list of recent ones.
    pub wrote: Option<String>,
    /// What the viewer reads, where a Save has made a file of it since.
    pub reads: Option<Source>,
}

impl Default for Works {
    fn default() -> Self {
        Self {
            sheet: WorkedOut::default(),
            spools: spool::folder(),
            asked: None,
            own: false,
            wrote: None,
            reads: None,
        }
    }
}

impl Capture {
    /// The sheet, while it is open, before the graph is drawn, which would have its Escape. One can be
    /// added while `idle`.
    pub(super) fn worked_out_sheet(&mut self, ctx: &Context, palette: &Palette, idle: bool) {
        let idle = idle && self.works.asked.is_none();
        if idle {
            self.works.sheet.rests();
        }
        let choices = self.choices();
        let (Some(by), shaping) = (&self.adds_from, self.stage.shaping()) else {
            return;
        };
        let with = With {
            choices: &choices,
            names: &match shaping {
                Some(shaping) => shaping.called(),
                None => self.channels.iter().map(|c| c.name.as_str()).collect(),
            },
            viewer: &self.viewer,
            channel: &|key| match shaping {
                Some(shaping) => shaping.channel_of(key),
                None => self.channels.iter().position(|c| c.name == key),
            },
            idle,
        };
        let spools = &self.works.spools;
        let tries = |d: &Derive| match shaping {
            Some(shaping) => of_capture(shaping, d, spools),
            None => of_recording(&self.source, &self.viewer, d, spools),
        };
        let Some(asked) = self.works.sheet.show(ctx, palette, by, &with, tries) else {
            return;
        };
        if let Some(shaping) = self.stage.shaping_mut() {
            match shaping.add(asked) {
                Ok(()) => self.works.sheet.adds(),
                Err(why) => self.works.sheet.refused(why),
            }
            return;
        }
        self.works.sheet.adds();
        self.works.asked = Some(Rework::Change(Change {
            add: vec![asked],
            ..Change::default()
        }));
        // Even where they couldn't be read before.
        self.open_document(ctx);
    }

    /// What a channel can be worked out from here, and the readings worked out already: none in a
    /// merge. A recording's that states no unit can't be given one.
    pub(super) fn choices(&self) -> Vec<Choice> {
        if let Some(shaping) = self.stage.shaping() {
            return shaping.choices();
        }
        let choice = |c: &ChannelInfo| {
            let added = match &c.kind {
                ChannelKind::Analog => false,
                // Of one channel, as a sensor's reading is.
                ChannelKind::Derived { operands: (a, b) } if a == b => true,
                _ => return None,
            };
            (!c.unit.is_empty()).then(|| Choice {
                key: c.name.clone(),
                name: c.name.clone(),
                unit: c.unit.clone(),
                added,
            })
        };
        self.channels.iter().filter_map(choice).collect()
    }
}

/// Makes only `asked` and what it takes of the recording that `source` holds and `viewer` shows.
fn of_recording(
    source: &Source,
    viewer: &Viewer,
    asked: &Derive,
    spools: &Path,
) -> Result<Work, String> {
    let id = viewer.recording(|r| r.content_id()).ok_or(UNFINISHED)?;
    let change = Change {
        add: vec![asked.clone()],
        alone: true,
        ..Change::default()
    };
    let (source, spools) = (source.clone(), spools.to_owned());
    Ok(Box::new(move |progress| {
        let mut spool = spool::create(&spools).map_err(|e| e.to_string())?;
        worked(
            read(&source, id)?,
            &change,
            "trial",
            progress,
            spool.as_file_mut(),
        )
        .map_err(|e| e.to_string())?;
        Ok(spool)
    }))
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
