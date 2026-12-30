use super::Capture;
use super::followed::Followed;
use super::reworked::Reworked;
use crate::capture_list::{Shaping, said};
use crate::merge::Merging;
use crate::save::Written;

/// What a capture shown is, which says what its list holds and what Save writes.
pub enum Stage {
    /// A recording, as it was opened.
    Recording,
    /// A recording that another program is still writing.
    Followed(Box<Followed>),
    /// A capture converted as it opened, or a merge being made, while it is shaped: the list that
    /// describes it, and what its conversion found.
    Shaped(Box<Shaping>),
    /// A recording with channels worked out from others added or taken out, which no file has until
    /// Save writes one: what it was made from.
    Reworked(Box<Reworked>),
    /// A recording Save wrote from a shaped capture, which Shape again puts away for it.
    Saved(Saved),
}

/// A recording Save wrote from a capture or a merge, while what it came from waits to be shaped
/// again, and what its conversion or merge found.
pub struct Saved {
    pub again: Box<Capture>,
    pub written: Written,
}

impl Saved {
    /// What the Save's conversion found, and what it carried.
    pub fn found(&self) -> Option<String> {
        let Written {
            took,
            stored,
            carried,
        } = &self.written;
        said([took, stored, carried.as_deref().unwrap_or_default()])
    }
}

impl Stage {
    /// The list, where there is one: a capture's or a merge's.
    pub fn shaping(&self) -> Option<&Shaping> {
        match self {
            Stage::Shaped(shaping) => Some(shaping),
            _ => None,
        }
    }

    pub fn reworked(&self) -> Option<&Reworked> {
        match self {
            Stage::Reworked(reworked) => Some(reworked),
            _ => None,
        }
    }

    pub fn followed(&self) -> Option<&Followed> {
        match self {
            Stage::Followed(followed) => Some(followed),
            _ => None,
        }
    }

    pub fn shaping_mut(&mut self) -> Option<&mut Shaping> {
        match self {
            Stage::Shaped(shaping) => Some(shaping),
            _ => None,
        }
    }

    /// The recordings merged, of a merge being made.
    pub fn merging(&self) -> Option<&Merging> {
        self.shaping()?.merged()
    }

    #[cfg(test)]
    pub fn saved(&self) -> Option<&Saved> {
        match self {
            Stage::Saved(saved) => Some(saved),
            _ => None,
        }
    }

    /// What Save wrote this recording from, taken out for Shape again: a plain recording is left.
    pub fn take_saved(&mut self) -> Option<Saved> {
        match std::mem::replace(self, Stage::Recording) {
            Stage::Saved(saved) => Some(saved),
            other => {
                *self = other;
                None
            }
        }
    }
}
