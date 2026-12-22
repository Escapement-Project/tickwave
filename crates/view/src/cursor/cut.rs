//! A digital channel read trimmed (`Recording::shaped`): what its kept span holds, as the recording
//! Save writes holds it (FORMAT.md, "Moved and trimmed channels").

use std::sync::OnceLock;

/// A trimmed channel's kept span, `from..to` in its source's ticks, and what a digital channel's
/// first reads find of it.
pub(crate) struct Cut {
    pub from: i64,
    pub to: i64,
    /// Where the level is last known (`DigitalCursor::cut_end`).
    pub(super) end: OnceLock<i64>,
    /// How many edges it keeps (`DigitalCursor::kept_edges`).
    pub(super) edges: OnceLock<u64>,
}

impl Cut {
    pub fn new(from: i64, to: i64) -> Self {
        Self {
            from,
            to,
            end: OnceLock::new(),
            edges: OnceLock::new(),
        }
    }
}

/// A cursor's place in a cut channel, over the file's own observations, which it passes on from
/// `from` up to `end`, source ticks.
#[derive(Clone, Copy)]
pub(super) struct CutPos {
    pub from: i64,
    pub end: i64,
    pub stage: Stage,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    /// The cut's start is still to be reported, with the level just before it, None where that is
    /// not known.
    Before(Option<bool>),
    Inside,
    /// Its end is reported.
    After,
}
