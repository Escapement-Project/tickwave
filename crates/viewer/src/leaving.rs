//! What the reader asked for that would lose changes, which waits while the window asks.

use crate::capture::Capture;
use crate::command::Next;

/// The asks' words: the web's before another recording opens (site/site.ts `leaveEdits`), and the
/// same for the window's close.
pub const LOSE_ON_CLOSE: &str =
    "The annotations have changes that aren't saved. Close the window and lose them?";
pub const LOSE_ON_OPEN: &str =
    "The annotations have changes that aren't saved. Open another recording and lose them?";
/// The same before Shape again puts away the recording Save wrote, and its notes with it.
pub const LOSE_ON_SHAPE_AGAIN: &str =
    "The annotations have changes that aren't saved. Shape again and lose them?";
/// The same where they were saved: the capture still has them as they were.
pub const LEAVE_ON_SHAPE_AGAIN: &str =
    "The annotations saved since aren't on the capture. Shape again without them?";
/// The asks' words where a capture shaped isn't saved as it stands.
pub const LOSE_CAPTURE_ON_CLOSE: &str = "The capture isn't saved: its channels' settings, moves, trims, \
                                     notes and decoders go with it. Close the window and lose them?";
pub const LOSE_CAPTURE_ON_OPEN: &str = "The capture isn't saved: its channels' settings, moves, trims, \
                                    notes and decoders go with it. Open another and lose them?";

/// What the reader asked for that loses the annotations' unsaved changes: the ask waits on them.
pub enum Leave {
    /// The window's close, cancelled while the ask waits.
    Close,
    /// Another capture: by Open… or its shortcut, Open annotations…, a drop, or Shape again.
    Open(Next),
    /// A capture that has opened, in place of one the reader changed while it did: `over` where it
    /// is the one shown, with another sidecar.
    Place { opened: Box<Capture>, over: bool },
}

/// What another capture in the shown one's place would lose.
#[derive(Clone, Copy, Default)]
pub struct Unsaved {
    /// The annotations' changes.
    pub annotations: bool,
    /// Those, or a shaped capture that isn't saved as it stands.
    pub any: bool,
}

impl Unsaved {
    /// Where the decoders are `kept`, they aren't lost.
    pub fn of(shown: Option<&Capture>, kept: bool) -> Self {
        shown.map_or_else(Self::default, |c| {
            let annotations = c.editing_lost(kept);
            Self {
                annotations,
                any: annotations || c.capture_changed(),
            }
        })
    }

    /// Whether it holds something that `before` didn't.
    pub fn more_than(self, before: Self) -> bool {
        (self.annotations && !before.annotations) || (self.any && !before.any)
    }
}
