//! What moves a note where the capture's channels are moved.

use escapement_tickwave_egui::view::{alike, moved_with};

/// The channels a note is on, and the one it measures.
pub type GoesBy<'a> = (&'a [String], Option<&'a str>);

/// What a note is drawn moved by, `moves` holding every channel's by its name, or none where none is
/// moved.
pub fn moved_by(moves: &[(String, i64)], (channels, measure): GoesBy<'_>) -> i64 {
    let of = |name: &str| (moves.iter()).find_map(|(c, by)| (c == name).then_some(*by));
    moved_with(channels, measure, of, alike(moves.iter().map(|m| m.1))).unwrap_or(0)
}
