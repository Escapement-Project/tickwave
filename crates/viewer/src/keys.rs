//! The app's own keys, beside the views' (`escapement_tickwave_egui::keys`): the two tables are
//! every key there is, which the Keys window and the menus read.

use eframe::egui::Key;
pub use escapement_tickwave_egui::keys::{CHOICES, FORM, KEYS as VIEWS, Place};
use escapement_tickwave_egui::keys::{Keys, Press, Table};

/// Whatever has the focus.
pub const ANYWHERE: Place = Place("Anywhere");
/// Where a cursor's time, or the limit of the pairs, is typed.
pub const TIME: Place = Place("A time you're typing");
/// Where an annotation is looked for, or its ID given.
pub const SEARCH: Place = Place("The annotations' search box");

pub const OPEN: Press = Press::Command(Key::O);
/// The desktop's open-location key.
pub const ADDRESS: Press = Press::Command(Key::L);
/// Taken after the views have had their pick: a plot, a scale or a list with the focus has its own.
pub const WHOLE: Press = Press::Key(Key::Home);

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
        presses: &[WHOLE],
        does: "show the whole capture",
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
        place: ANYWHERE,
        presses: &[Press::Command(Key::Q)],
        does: "close the window",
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
        place: SEARCH,
        presses: &[Press::Key(Key::Enter)],
        does: "go to what it finds",
    },
]);
