//! The app's own keys, beside the views' (`escapement_tickwave_egui::keys`): the two tables are
//! every key there is, which the Keys window and the menus read.

use eframe::egui::Key;
pub use escapement_tickwave_egui::keys::ITS_MENU;
pub use escapement_tickwave_egui::keys::{CHOICES, FORM, KEYS as VIEWS, MENU, Place};
use escapement_tickwave_egui::keys::{Keys, Press, Table};

/// Whatever has the focus.
pub const ANYWHERE: Place = Place("Anywhere");
/// Where a cursor's time, or the limit of the pairs, is typed.
pub const TIME: Place = Place("A time you're typing");
pub const HELP: Place = Place("The Keys and About windows");
/// Where an annotation is looked for, or its ID given.
pub const SEARCH: Place = Place("The annotations' search box");
pub const ANNOTATIONS: Place = Place("The annotations' list");
/// The strip that opens the panel.
pub const SIDE: Place = Place("The tabs at the right");
/// The panel they open.
pub const TAB: Place = Place("A tab's panel");

pub const OPEN: Press = Press::Command(Key::O);
/// The desktop's open-location key.
pub const ADDRESS: Press = Press::Command(Key::L);
pub const SAVE: Press = Press::Command(Key::S);
pub const NEW: Press = Press::Command(Key::N);
/// Taken before a text field reads it, where it would drop a word.
pub const CLOSE: Press = Press::Command(Key::W);
/// The Keys window's.
pub const EVERY: Press = Press::Key(Key::F1);
/// Taken after the views have had their pick: a plot, a scale or a list with the focus has its own.
pub const WHOLE: Press = Press::Key(Key::Home);
/// As `WHOLE`.
pub const FOLLOW: Press = Press::Key(Key::End);

/// Moves an annotation among those of its file.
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
        presses: &[CLOSE, Press::Command(Key::Q)],
        does: "close the window",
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
        place: MENU,
        presses: &[Press::Key(Key::ArrowLeft), Press::Key(Key::ArrowRight)],
        does: "from File, View or Help, go to the menu beside it; into and out of Open recent",
    },
    Keys {
        place: TIME,
        presses: &[Press::Key(Key::Enter)],
        does: "take it",
    },
    Keys {
        place: TIME,
        presses: &[Press::Key(Key::Escape)],
        does: "leave it as it was",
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
        place: SEARCH,
        presses: &[Press::Key(Key::Enter)],
        does: "go to what it finds",
    },
    Keys {
        place: ANNOTATIONS,
        presses: ITS_MENU,
        does: "open the annotation's menu",
    },
    Keys {
        place: ANNOTATIONS,
        presses: &[UP, DOWN],
        does: "move the annotation up, down in its file",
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
