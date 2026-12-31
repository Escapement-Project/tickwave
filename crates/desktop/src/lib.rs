//! The Escapement Project's face for its desktop apps in egui, tickwave's native viewer and Verge:
//! the design tokens, the fonts, egui's widgets set in them, and the focus ring; the window
//! following the desktop's day or night face and its reduced-motion setting, and a face the user
//! keeps, which the window turns to as the project's pages do; and plumbing both apps share: work on a thread of its own that the window polls, a file
//! dialog the window keeps drawing behind, and a settings file each part of an app keeps its own
//! keys in ([`kept`], [`keep`]).
//!
//! [`install`] sets the fonts, the text styles and both faces' visuals; the window's theme then
//! picks the face, `Theme::Light` the day and `Theme::Dark` the night, and [`face`] gives its
//! colours. The fonts go in front of egui's own families, so egui's fonts stay as fallbacks for
//! any glyph they lack, with Martian Mono first behind Hanken Grotesk, for the arrows it lacks.
//! Every font is OFL 1.1, a fixed instance the tokens' build cuts, with its licence in `fonts/` and
//! in [`FONT_LICENCES`].

// A copy of the design tokens' generated file, kept byte for byte so that the site's
// `design/build.py --check` can compare it.
pub mod tokens;

#[cfg(feature = "buttons")]
mod buttons;
mod face;
mod motion;
mod pending;
pub mod picker;
mod settings;
mod style;
mod switch;
#[cfg(test)]
mod tests;
mod turn;

#[cfg(feature = "buttons")]
pub use buttons::{PRIMARY, raise_buttons};
pub use face::{FaceChoice, KeptFace, desktop_face, follow_desktop_face, set_desktop_face};
pub use motion::{follow_desktop_motion, motion, set_motion};
pub use pending::{Pending, Stopped};
pub use rfd;
pub use settings::{change, change_spare, keep, kept};
pub use style::{FONT_LICENCES, RADIUS, Role, face, focus_ring, space, text, worn};
pub use tokens::{DAY, FOCUS_WIDTH, Face, NIGHT, WASH};

/// Fonts, text styles and both faces' visuals for the window. The theme picks the face:
/// `Theme::Light` wears the day, `Theme::Dark` the night.
pub fn install(ctx: &egui::Context) {
    style::install(ctx);
    ctx.add_plugin(turn::Turn::default());
}
