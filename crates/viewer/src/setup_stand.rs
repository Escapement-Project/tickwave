//! What Save makes of a capture or a merge, as the reader has it at one time, for Undo to go back to.

use std::ops::Range;

use escapement_tickwave_egui::{Clock, Met};
use escapement_tickwave_import::convert::Settings;

#[derive(Clone, Debug, PartialEq)]
pub struct SetupStand {
    /// In their order.
    pub rows: Vec<RowStand>,
    /// A merge's recordings, by their places.
    pub heads: Vec<HeadStand>,
    pub save_as: String,
    pub rest: Rest,
    pub rate: String,
    /// What it took of a recording's setup, in words.
    pub taken: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowStand {
    /// Its place among the recording's channels, and its name there.
    pub channel: usize,
    pub source: String,
    pub take: bool,
    pub name: String,
    pub unit: String,
    pub offset: i64,
    /// What it keeps, on its own ticks.
    pub keep: Option<Range<i64>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeadStand {
    pub align: i64,
    pub clock: Option<Clock>,
    pub met: Option<Met>,
}

impl RowStand {
    pub fn called(&self) -> &str {
        Some(self.name.trim())
            .filter(|name| !name.is_empty())
            .unwrap_or(&self.source)
    }
}

impl SetupStand {
    /// Has its channels and recordings lie as in `is`, and its channels keep what they do there.
    pub fn takes_times(&mut self, is: &Self) {
        for row in &mut self.rows {
            if let Some(is) = is.rows.iter().find(|is| is.channel == row.channel) {
                (row.offset, row.keep) = (is.offset, is.keep.clone());
            }
        }
        self.heads.clone_from(&is.heads);
    }
}

/// The title, the encoding and the metadata, as typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Rest {
    pub title: String,
    pub level: i32,
    pub block_kib: u32,
    pub meta: String,
}

impl Default for Rest {
    fn default() -> Self {
        let defaults = Settings::default();
        Self {
            title: String::new(),
            level: defaults.level,
            block_kib: defaults.block_kib,
            meta: String::new(),
        }
    }
}
