//! A recording at a glance, for a list of them: its traces in small, how long it is and how many
//! channels it has.

use std::sync::atomic::AtomicBool;

use escapement_tickwave_egui::SmallRecording;
use escapement_tickwave_egui::view::{Cache, Error, Recording};

use crate::facts::Brief;
use crate::source::Source;

/// The most of its blocks that are held while it is read.
const CACHE: usize = 16 << 20;

#[derive(Clone, Debug, Default)]
pub struct Sketch {
    pub facts: String,
    /// None where no channel of it can be read.
    pub small: Option<SmallRecording>,
}

impl Sketch {
    /// Reads the recording `source` holds, in `columns` columns, about two for each point its
    /// picture will be wide. It is opened on its own: what else reads it never waits for this.
    pub fn read(source: &Source, columns: u16, cancel: &AtomicBool) -> Result<Self, Error> {
        let (brief, small) = Self::parts(source, columns, cancel)?;
        Ok(Self {
            facts: brief.says(),
            small,
        })
    }

    /// The same before it is said, to be kept.
    pub fn parts(
        source: &Source,
        columns: u16,
        cancel: &AtomicBool,
    ) -> Result<(Brief, Option<SmallRecording>), Error> {
        let recording = Recording::open(source.bytes()?, Cache::new(CACHE))?;
        let small = SmallRecording::read(&recording, columns, cancel)?;
        Ok((Brief::of(&recording), small))
    }
}
