//! The app's own keys, beside the views' (`escapement_tickwave_egui::keys`): the two tables are
//! every key there is, which the Keys window and what names a key read.

use eframe::egui::Key;
pub use escapement_tickwave_egui::keys::{FORM, ITS_MENU, KEYS as VIEWS, LIST, Place};
use escapement_tickwave_egui::keys::{Keys, Press, Table};
use escapement_tickwave_words::tr_mark;

/// Whatever has the focus.
pub const ANYWHERE: Place = Place(tr_mark!("Anywhere"));
pub const HELP: Place = Place(tr_mark!("The Keys and About windows"));
/// The row of the recordings open.
pub const TABS: Place = Place(tr_mark!("The tabs over the recording"));
/// Of a capture that isn't saved.
pub const FIELDS: Place = Place(tr_mark!("A field at a channel's row"));

pub const OPEN: Press = Press::Command(Key::O);
/// The desktop's open-location key.
pub const ADDRESS: Press = Press::Command(Key::L);
pub const SAVE: Press = Press::Command(Key::S);
/// Taken after the views have had their pick, as `WHOLE` is: a text field has them for its own words.
pub const UNDO: Press = Press::Command(Key::Z);
pub const REDO: Press = Press::CommandShift(Key::Z);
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
        does: tr_mark!("open files"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[ADDRESS],
        does: tr_mark!("open an address"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[SAVE],
        does: tr_mark!("save"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[UNDO],
        does: tr_mark!("take back the last change"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[REDO],
        does: tr_mark!("make it again"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[NEW],
        does: tr_mark!("open a new window"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[NEW_TAB],
        does: tr_mark!("open a new tab"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[SHUT],
        does: tr_mark!("close the tab"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[NEXT_TAB, LAST_TAB],
        does: tr_mark!("go to the next tab, the one before"),
    },
    Keys {
        place: ANYWHERE,
        presses: &PICK_TAB,
        does: tr_mark!("go to the first tab, the second, and so on"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[CLOSE],
        does: tr_mark!("close the window"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[SETTINGS],
        does: tr_mark!("open the settings, or close them"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[EVERY],
        does: tr_mark!("list every key"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[WHOLE],
        does: tr_mark!("show the whole capture"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[FOLLOW],
        does: tr_mark!("follow the end of a recording that's being written"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[BACK, FORWARD],
        does: tr_mark!("go back to what was shown before, forward again"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[Press::Key(Key::Tab), Press::Shift(Key::Tab)],
        does: tr_mark!("go to the next control, the one before"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[Press::Key(Key::Enter), Press::Key(Key::Space)],
        does: tr_mark!("press the control you're at"),
    },
    Keys {
        place: ANYWHERE,
        presses: &[
            Press::Command(Key::Plus),
            Press::Command(Key::Equals),
            Press::Command(Key::Minus),
            Press::Command(Key::Num0),
        ],
        does: tr_mark!("make the window's words and controls larger, smaller, as they were"),
    },
    Keys {
        place: TABS,
        presses: &[Press::Key(Key::ArrowLeft), Press::Key(Key::ArrowRight)],
        does: tr_mark!("go to the tab before, the next one"),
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
        does: tr_mark!("scroll it a line, a page, to its start or end"),
    },
    Keys {
        place: HELP,
        presses: &[Press::Key(Key::Escape)],
        does: tr_mark!("close it"),
    },
    Keys {
        place: FIELDS,
        presses: &[Press::Key(Key::Enter)],
        does: tr_mark!("go to the next channel's name"),
    },
    Keys {
        place: FIELDS,
        presses: &[Press::Key(Key::Escape)],
        does: tr_mark!("go back to the plot"),
    },
]);
