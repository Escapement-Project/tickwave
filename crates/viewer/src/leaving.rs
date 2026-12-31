//! What the reader asked for that would lose changes, which waits while the window asks.

use escapement_tickwave_words::{of, tr, tr_mark};

use crate::capture::Capture;
use crate::command::Next;

/// The asks' words: the web's before another recording opens (site/site.ts `leaveEdits`), and the
/// same for the window's close.
pub const LOSE_ON_CLOSE: &str =
    tr_mark!("The annotations have changes that aren't saved. Close the window and lose them?");
pub const LOSE_ON_OPEN: &str = tr_mark!(
    "The annotations have changes that aren't saved. Open another recording and lose them?"
);
/// The same before Shape again puts away the recording Save wrote, and its notes with it.
pub const LOSE_ON_SHAPE_AGAIN: &str =
    tr_mark!("The annotations have changes that aren't saved. Shape again and lose them?");
/// The same where they were saved: the capture still has them as they were.
pub const LEAVE_ON_SHAPE_AGAIN: &str =
    tr_mark!("The annotations saved since aren't on the capture. Shape again without them?");
/// The asks' words where a capture shaped isn't saved as it stands.
pub const LOSE_CAPTURE_ON_CLOSE: &str = tr_mark!(
    "The capture isn't saved: its channels' settings, moves, trims, \
     notes, decoders and persistence views go with it. Close the \
     window and lose them?"
);
pub const LOSE_CAPTURE_ON_OPEN: &str = tr_mark!(
    "The capture isn't saved: its channels' settings, moves, trims, \
     notes, decoders and persistence views go with it. Open another \
     and lose them?"
);

/// What of a recording has changes that aren't saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    Annotations,
    Channels,
    Both,
}

/// What the reader asked for that loses the annotations' unsaved changes: the ask waits on them.
pub enum Leave {
    /// The window's close, cancelled while the ask waits.
    Close,
    /// The tab's.
    Shut,
    /// Another capture: by Open… or its shortcut, Open annotations from a file…, a drop, or Shape again.
    Open(Next),
    /// A capture that has opened, in place of one the reader changed while it did: `over` where it
    /// is the one shown, with another sidecar.
    /// The one shown had the changes `unsaved` as this one began to open.
    Place {
        opened: Box<Capture>,
        over: bool,
        unsaved: Unsaved,
    },
}

impl Leave {
    /// What the window asks, and the words of the answer that goes on, over the capture `shown`.
    pub fn asks(&self, shown: Option<&Capture>) -> (String, &'static str) {
        if let Self::Open(Next::Remove(k)) = self {
            let words = shown.and_then(|merge| merge.asks_without(*k));
            return (words.unwrap_or_default(), tr!("Take it out"));
        }
        // On a capture shaped, its annotations go with the list's settings, moves and trims.
        let capture = shown.is_some_and(|c| c.stage.shaping().is_some());
        let lost = shown.map_or(Lost::Annotations, Capture::changed);
        match self {
            Self::Shut => {
                let name = shown.map(Capture::name).unwrap_or_default();
                let words = match (capture, lost) {
                    (true, _) => tr!(
                        "{name} isn't saved: its channels' settings, moves, trims, notes, decoders \
                         and persistence views go with it. Close it and lose them?",
                        name
                    ),
                    (false, Lost::Annotations) => tr!(
                        "{name} has changes to its annotations that aren't saved. Close it and lose \
                         them?",
                        name
                    ),
                    (false, Lost::Channels) => tr!(
                        "{name} has changes to its channels that aren't saved. Close it and lose them?",
                        name
                    ),
                    (false, Lost::Both) => tr!(
                        "{name} has changes to its channels and its annotations that aren't saved. \
                         Close it and lose them?",
                        name
                    ),
                };
                (words, tr!("Close without saving"))
            }
            Self::Close if capture => (
                of(LOSE_CAPTURE_ON_CLOSE).to_owned(),
                tr!("Close without saving"),
            ),
            Self::Close => {
                let words = match lost {
                    Lost::Annotations => of(LOSE_ON_CLOSE),
                    Lost::Channels => tr!(
                        "The channels have changes that aren't saved. Close the window and lose them?"
                    ),
                    Lost::Both => tr!(
                        "The channels and the annotations have changes that aren't saved. Close the \
                         window and lose them?"
                    ),
                };
                (words.to_owned(), tr!("Close without saving"))
            }
            _ if capture => (
                of(LOSE_CAPTURE_ON_OPEN).to_owned(),
                tr!("Open without saving"),
            ),
            // Shape again is offered on a recording that Save wrote, which has its annotations alone.
            Self::Open(Next::ShapeAgain) => match shown.is_some_and(Capture::unsaved) {
                true => (
                    of(LOSE_ON_SHAPE_AGAIN).to_owned(),
                    tr!("Shape again without saving"),
                ),
                false => (
                    of(LEAVE_ON_SHAPE_AGAIN).to_owned(),
                    tr!("Shape again without them"),
                ),
            },
            _ => {
                let words = match lost {
                    Lost::Annotations => of(LOSE_ON_OPEN),
                    Lost::Channels => tr!(
                        "The channels have changes that aren't saved. Open another recording and lose \
                         them?"
                    ),
                    Lost::Both => tr!(
                        "The channels and the annotations have changes that aren't saved. Open another \
                         recording and lose them?"
                    ),
                };
                (words.to_owned(), tr!("Open without saving"))
            }
        }
    }

    /// It adds to what is shown, whose notes go along.
    pub fn adds(&self) -> bool {
        match self {
            Self::Open(next) => matches!(next, Next::Add { .. }),
            Self::Place { opened, .. } => opened.stage.merging().is_some(),
            _ => false,
        }
    }
}

/// What another capture in the shown one's place would lose.
#[derive(Clone, Copy, Default)]
pub struct Unsaved {
    /// The annotations' changes.
    pub annotations: bool,
    /// Those, or a shaped capture that isn't saved as it stands.
    pub any: bool,
    /// A note being written, which is in no file yet.
    pub note: bool,
}

impl Unsaved {
    /// Where the decoders, the persistence views and the rows that channels share are `kept`, they
    /// aren't lost.
    pub fn of(shown: Option<&Capture>, kept: bool) -> Self {
        shown.map_or_else(Self::default, |c| {
            let annotations = c.editing_lost(kept);
            Self {
                annotations,
                any: annotations || c.capture_changed(),
                note: c.unfinished(),
            }
        })
    }

    /// Whether it holds something that `before` didn't.
    pub fn more_than(self, before: Self) -> bool {
        (self.annotations && !before.annotations)
            || (self.any && !before.any)
            || (self.note && !before.note)
    }
}
