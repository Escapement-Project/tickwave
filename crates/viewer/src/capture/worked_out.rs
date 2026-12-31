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
use escapement_tickwave_words::{Marked, of, tr};

use super::digital::Form;
use super::made::read;
use super::off::{OPENING, SAVING, UNFINISHED};
use super::reworked::Rework;
use super::{Capture, Stage};
use crate::capture_list::Shaping;
use crate::source::Source;
use crate::spool;
use crate::worked_out::{Asked, With, Work, WorkedOut};

/// The sheet for one, a digital one's form, and the folder for what is made of the recording.
pub struct Works {
    pub sheet: WorkedOut,
    pub form: Option<Form>,
    pub spools: PathBuf,
    /// Why the channels worked out from others can't change now.
    pub off: Option<Marked>,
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
            form: None,
            spools: spool::folder(),
            off: None,
            asked: None,
            own: false,
            wrote: None,
            reads: None,
        }
    }
}

impl Works {
    /// What was being added couldn't be, and why: whether the form or the sheet that asked for it is
    /// open, and says so.
    pub fn failed(&mut self, why: &str) -> bool {
        self.form.as_mut().is_some_and(|form| form.failed(why)) || self.sheet.failed(why)
    }
}

impl Capture {
    /// Whether the channels worked out from others can change, now that nothing else is under way where
    /// `idle`.
    pub(super) fn works_while(&mut self, idle: bool) {
        // Or a capture converts again.
        let busy = if self.saving() { SAVING } else { OPENING };
        self.works.off = match &self.stage {
            Stage::Followed(_) => Some(UNFINISHED),
            _ => (!idle || self.works.asked.is_some()).then_some(busy),
        };
        let off = self.works.off.is_some();
        // It is on that one's row.
        (self.works.form).take_if(|form| !self.rows.shows(form.levels.channel()));
        if let Some(form) = &mut self.works.form {
            form.levels.works(off);
            // What was being added may have been cancelled.
            form.adds.take_if(|_| !off);
        }
    }

    /// The names there are, which no other channel can have.
    pub(super) fn called(&self) -> Vec<String> {
        match self.stage.shaping() {
            Some(shaping) => shaping.called(),
            None => self.own_names(),
        }
    }

    /// The sheet, while it is open, before the graph is drawn, which would have its Escape.
    pub(super) fn worked_out_sheet(&mut self, ctx: &Context, palette: &Palette) {
        let idle = self.works.off.is_none();
        if idle {
            self.works.sheet.rests();
        }
        let (choices, analogs, called) = (self.choices(), self.analogs(), self.called());
        let (Some(by), shaping) = (&self.adds_from, self.stage.shaping()) else {
            return;
        };
        let with = With {
            choices: &choices,
            analogs: &analogs,
            names: &called,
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
        let asked = match self.works.sheet.show(ctx, palette, by, &with, tries) {
            None => return,
            Some(Asked::Add(asked)) => asked,
            Some(Asked::Levels(from)) => {
                let of = self.channels.iter().position(|c| c.name == from);
                if let Some(of) = of {
                    self.digital_from(ctx, of);
                }
                return;
            }
        };
        if let Some(shaping) = self.stage.shaping_mut() {
            match shaping.add(asked, None) {
                Ok(()) => self.works.sheet.adds(),
                Err(why) => self.works.sheet.refused(why),
            }
            return;
        }
        self.works.sheet.adds();
        let change = Change {
            add: vec![asked],
            ..Change::default()
        };
        self.ask_rework(ctx, change);
    }

    /// Has the recording made anew with `change`, with its notes, which are read for that even where
    /// they couldn't be before.
    pub(super) fn ask_rework(&mut self, ctx: &Context, change: Change) {
        self.works.asked = Some(Rework::Change(change));
        self.open_document(ctx);
    }

    /// What a channel can be worked out from here, and the readings worked out already: none in a
    /// merge. A recording's that states no unit can't be given one.
    pub(super) fn choices(&self) -> Vec<Choice> {
        if let Some(shaping) = self.stage.shaping() {
            return shaping.choices();
        }
        let names = self.names();
        let choice = |(at, c): (usize, &ChannelInfo)| {
            let added = match &c.kind {
                ChannelKind::Analog => false,
                // Of one channel, as a sensor's reading is.
                ChannelKind::Derived { operands: (a, b) } if a == b => true,
                _ => return None,
            };
            (!c.unit.is_empty()).then(|| Choice {
                key: c.name.clone(),
                name: c.name.clone(),
                shown: names.of(at).shown.to_owned(),
                unit: c.unit.clone(),
                added,
            })
        };
        let channels = self.channels.iter().enumerate();
        channels.filter_map(choice).collect()
    }
}

/// Makes only `asked` and what it takes of the recording that `source` holds and `viewer` shows.
fn of_recording(
    source: &Source,
    viewer: &Viewer,
    asked: &Derive,
    spools: &Path,
) -> Result<Work, String> {
    let id = viewer
        .recording(|r| r.content_id())
        .ok_or_else(|| of(UNFINISHED))?;
    let change = Change {
        add: vec![asked.clone()],
        alone: true,
        ..Change::default()
    };
    let (source, spools) = (source.clone(), spools.to_owned());
    Ok(Box::new(move |progress| {
        // Which can take long: no file is there for it meanwhile.
        let input = read(&source, id, progress)?;
        let mut spool = spool::create(&spools).map_err(|e| e.to_string())?;
        worked(input, &change, "trial", progress, spool.as_file_mut())
            .map_err(|e| e.to_string())?;
        Ok(spool)
    }))
}

/// Converts only `asked` and what it takes of the capture that `shaping` shapes.
fn of_capture(shaping: &Shaping, asked: &Derive, spools: &Path) -> Result<Work, String> {
    let first = shaping.first().ok_or(tr!("there is no capture to read"))?;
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
