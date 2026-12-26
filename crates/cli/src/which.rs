//! Which edges of a channel a name given to `edges` or `measure` picks: `SCL:rise` is its rises.

use escapement_tickwave_view::pairs::EdgeKind;
use serde::Serialize;

/// Which of a channel's edges.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Which {
    Rise,
    Fall,
    Edge,
}

impl Which {
    /// What `text` picks with a colon before it.
    pub fn named(text: &str) -> Option<Self> {
        let all = [Self::Rise, Self::Fall, Self::Edge];
        all.into_iter().find(|w| w.word() == text)
    }

    pub fn word(self) -> &'static str {
        EdgeKind::from(self).word()
    }

    pub fn has(self, rises: bool) -> bool {
        match self {
            Self::Rise => rises,
            Self::Fall => !rises,
            Self::Edge => true,
        }
    }
}

impl From<Which> for EdgeKind {
    fn from(which: Which) -> Self {
        match which {
            Which::Rise => Self::Rise,
            Which::Fall => Self::Fall,
            Which::Edge => Self::Edge,
        }
    }
}

/// `name` as a command takes it for the channel of that name, whose `which` edges are the usual ones: a
/// name that reads as some edges of another is followed by which.
pub fn as_picked(name: &str, which: Which) -> String {
    match name.rsplit_once(':').and_then(|(_, w)| Which::named(w)) {
        Some(_) => format!("{name}:{}", which.word()),
        None => name.into(),
    }
}
