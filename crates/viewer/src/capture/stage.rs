use super::Capture;
use super::followed::Followed;
use crate::capture_list::{Shaping, said};
use crate::merge::Merging;

/// What a capture shown is, which says what its bar and its list hold and what Save writes.
pub enum Stage {
    /// A recording, as it was opened.
    Recording,
    /// A recording that another program is still writing.
    Followed(Box<Followed>),
    /// A capture converted as it opened, while it is shaped: the list that describes it and what
    /// its conversion found.
    Shaped(Shaping),
    /// A merge being made, not saved yet: the recordings this one merged as they were added, and
    /// the list that shapes them.
    Merge { merging: Merging, shaping: Shaping },
    /// A recording Save wrote from a shaped capture, which Shape again puts away for it.
    Saved(Saved),
}

/// A recording Save wrote from a capture or a merge, while what it came from waits to be shaped
/// again, and what its conversion or merge found.
pub struct Saved {
    pub again: Box<Capture>,
    pub took: String,
    pub stored: String,
    /// What Save says of the notes and decoders it carried, where it carried any.
    pub carried: Option<String>,
}

impl Saved {
    /// What the Save's conversion found, and what it carried.
    pub fn found(&self) -> Option<String> {
        let carried = self.carried.as_deref().unwrap_or_default();
        said([&self.took, &self.stored, carried])
    }
}

impl Stage {
    /// The list, where there is one: a capture's or a merge's.
    pub fn shaping(&self) -> Option<&Shaping> {
        match self {
            Stage::Shaped(shaping) | Stage::Merge { shaping, .. } => Some(shaping),
            Stage::Recording | Stage::Followed(_) | Stage::Saved(_) => None,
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
            Stage::Shaped(shaping) | Stage::Merge { shaping, .. } => Some(shaping),
            Stage::Recording | Stage::Followed(_) | Stage::Saved(_) => None,
        }
    }

    pub fn merging(&self) -> Option<&Merging> {
        match self {
            Stage::Merge { merging, .. } => Some(merging),
            _ => None,
        }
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
