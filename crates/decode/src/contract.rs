//! What a decoder is written against, and in [`run`] a host's side of it. The crate's own
//! documentation says how the parts fit.

use crate::output::Tick;

mod decoder;
mod feed;
mod out;
pub mod run;
mod state;
#[cfg(test)]
mod tests;
mod wire;

pub(crate) use out::{Batch, Giving, Held, ItemRec};
pub(crate) use state::{read, write};

pub use decoder::{EdgeDecoder, Got, StackedDecoder, State, WireDecoder};
pub use out::{Draft, Out, Val};
pub use state::{Raw, writes_the_same};
pub(crate) use wire::Levels;
pub use wire::{Cut, Edge, LINES_AT_MOST, Stop, Wire};

/// Where a decoder broke a rule: the tick that the frame or edge which broke it begins at. For a
/// stacked decoder that's the frame or edge its upstream gave the item at, however long before the
/// item began. It's the same whatever reads the input came in. The decoder is run no more. What it
/// emitted before there stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("at tick {at}, {why}")]
pub struct Broke {
    pub at: Tick,
    pub why: Breach,
}

/// A rule of the contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Breach {
    #[error("more than {} frames in a row took no input", run::STILL_AT_MOST)]
    Still,
    #[error("what a frame gave starts before it, and before anything the decoder held")]
    Late,
    #[error("the decoder holds what starts before a tick it had let go of")]
    Back,
    #[error(
        "a read asked for a level from before its frame or a line that isn't there, or waited once \
         it was over"
    )]
    Astray,
    /// None of its waits gave it: it was kept from another read.
    #[error("a read ended with a `Stop` that isn't its own")]
    Kept,
    #[error(
        "one frame gave more records than a batch takes, or a text or bits longer than a field's"
    )]
    TooMuch,
    #[error("the run answered for input it wasn't given")]
    Lied,
}
