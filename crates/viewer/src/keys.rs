//! The app's own keys, beside the views' (`escapement_tickwave_egui::keys`): the two tables are
//! every key there is, which the Keys window and the menus read.

use eframe::egui::Key;
pub use escapement_tickwave_egui::keys::{FORM, ITS_MENU, KEYS as VIEWS, LIST, MENU, Place};
use escapement_tickwave_egui::keys::{Keys, Press, Table};

/// Whatever has the focus.
pub const ANYWHERE: Place = Place("Anywhere");
pub const HELP: Place = Place("The Keys, About and Settings windows");
/// The row of the recordings open.
pub const TABS: Place = Place("The tabs over the recording");
/// The strip that opens the panel.
pub const SIDE: Place = Place("The tabs at the right");
/// The panel they open.
pub const TAB: Place = Place("A tab's panel");

pub const OPEN: Press = Press::Command(Key::O);
/// The desktop's open-location key.
pub const ADDRESS: Press = Press::Command(Key::L);
pub const SAVE: Press = Press::Command(Key::S);
pub const NEW: Press = Press::Command(Key::N);
pub const NEW_TAB: Press = Press::Command(Key::T);
/// Taken before a text field reads it, where it would drop a word.
pub const SHUT: Press = Press::Command(Key::W);
pub const NEXT_TAB: Press = Press::Ctrl(Key::Tab);
pub const LAST_TAB: Press = Press::CtrlShift(Key::Tab);
/// The first tab to the ninth.
pub const PICK_TAB: [Press; 9] = [
    Press::Command(Key::Num1),
    Press::Command(Key::Num2),
    Press::Command(Key::Num3),
    Press::Command(Key::Num4),
    Press::Command(Key::Num5),
    Press::Command(Key::Num6),
    Press::Command(Key::Num7),
    Press::Command(Key::Num8),
    Press::Command(Key::Num9),
];
pub const CLOSE: Press = Press::Command(Key::Q);
pub const SETTINGS: Press = Press::Command(Key::Comma);
/// The Keys window's.
pub const EVERY: Press = Press::Key(Key::F1);
/// Taken after the views have had their pick: a plot, a scale or a list with the focus has its own.
pub const WHOLE: Press = Press::Key(Key::Home);
/// As `WHOLE`.
pub const FOLLOW: Press = Press::Key(Key::End);

/// As `WHOLE`.
pub const BACK: Press = Press::Key(Key::Backspace);
pub const FORWARD: Press = Press::Shift(Key::Backspace);

/// The shelf's, which move a note among those of its file, as its menu does.
pub const UP: Press = Press::Alt(Key::ArrowUp);
pub const DOWN: Press = Press::Alt(Key::ArrowDown);

pub static APP: Table = Table(&[
    Keys {
        place: ANYWHERE,
        presses: &[OPEN],
        does: "open files",
    },
    Keys {
        place: ANYWHERE,
        presses: &[ADDRESS],
        does: "open an address",
    },
    Keys {
        place: ANYWHERE,
        presses: &[SAVE],
        does: "save",
    },
    Keys {
        place: ANYWHERE,
        presses: &[NEW],
        does: "open a new window",
    },
    Keys {
        place: ANYWHERE,
        presses: &[NEW_TAB],
        does: "open a new tab",
    },
    Keys {
        place: ANYWHERE,
        presses: &[SHUT],
        does: "close the tab",
    },
    Keys {
        place: ANYWHERE,
        presses: &[NEXT_TAB, LAST_TAB],
        does: "go to the next tab, the one before",
    },
    Keys {
        place: ANYWHERE,
        presses: &PICK_TAB,
        does: "go to the first tab, the second, and so on",
    },
    Keys {
        place: ANYWHERE,
        presses: &[CLOSE],
        does: "close the window",
    },
    Keys {
        place: ANYWHERE,
        presses: &[SETTINGS],
        does: "open the settings, or close them",
    },
    Keys {
        place: ANYWHERE,
        presses: &[Press::Alt(Key::F), Press::Alt(Key::V), Press::Alt(Key::H)],
        does: "open the File, the View or the Help menu",
    },
    Keys {
        place: ANYWHERE,
        presses: &[EVERY],
        does: "list every key",
    },
    Keys {
        place: ANYWHERE,
        presses: &[WHOLE],
        does: "show the whole capture",
    },
    Keys {
        place: ANYWHERE,
        presses: &[FOLLOW],
        does: "follow the end of a recording that's being written",
    },
    Keys {
        place: ANYWHERE,
        presses: &[BACK, FORWARD],
        does: "go back to what was shown before, forward again",
    },
    Keys {
        place: ANYWHERE,
        presses: &[Press::Key(Key::Tab), Press::Shift(Key::Tab)],
        does: "go to the next control, the one before",
    },
    Keys {
        place: ANYWHERE,
        presses: &[Press::Key(Key::Enter), Press::Key(Key::Space)],
        does: "press the control you're at",
    },
    Keys {
        place: ANYWHERE,
        presses: &[
            Press::Command(Key::Plus),
            Press::Command(Key::Equals),
            Press::Command(Key::Minus),
            Press::Command(Key::Num0),
        ],
        does: "make the window's words and controls larger, smaller, as they were",
    },
    Keys {
        place: TABS,
        presses: &[Press::Key(Key::ArrowLeft), Press::Key(Key::ArrowRight)],
        does: "go to the tab before, the next one",
    },
    Keys {
        place: MENU,
        presses: &[Press::Key(Key::ArrowLeft), Press::Key(Key::ArrowRight)],
        does: "from File, View or Help, go to the menu beside it; into and out of Open recent",
    },
    Keys {
        place: HELP,
        presses: &[
            Press::Key(Key::ArrowUp),
            Press::Key(Key::ArrowDown),
            Press::Key(Key::PageUp),
            Press::Key(Key::PageDown),
            Press::Key(Key::Home),
            Press::Key(Key::End),
        ],
        does: "scroll it a line, a page, to its start or end",
    },
    Keys {
        place: HELP,
        presses: &[Press::Key(Key::Escape)],
        does: "close it",
    },
    Keys {
        place: SIDE,
        presses: &[Press::Key(Key::ArrowUp), Press::Key(Key::ArrowDown)],
        does: "go to the tab above, below",
    },
    Keys {
        place: SIDE,
        presses: &[Press::Key(Key::Home), Press::Key(Key::End)],
        does: "go to the first tab, the last",
    },
    Keys {
        place: TAB,
        presses: &[Press::Key(Key::Escape)],
        does: "go back to the plot",
    },
]);
