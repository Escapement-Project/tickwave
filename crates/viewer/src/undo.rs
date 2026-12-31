//! Undo: what one press of the reader's changed of what Save writes, as one step.

mod changes;
mod presses;
mod steps;

pub use changes::{
    CHANGES_DISCARDED, RowsStand, SETUP_TAKEN, What, agents_said, decoder_called, decoders_said,
    laid_said, notes_said, opens_said, rows_said, setup_said, shared,
};
pub use presses::{NO_PRESS, Presses};
pub use steps::{Changed, Cut, Said, Sight, Step, Steps};
