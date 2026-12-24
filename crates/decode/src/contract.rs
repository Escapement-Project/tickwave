//! What a decoder is written against: the wire a frame or an edge at a time, or another decoder's
//! items, and where to put its own.
//!
//! - A [`WireDecoder`] reads the wire by frames. `read` finds the next one, `take` says what it means.
//! - An [`EdgeDecoder`] is given every edge, for a protocol where an edge's meaning shows only long
//!   after it.
//! - A [`StackedDecoder`] is given the items of the decoder it is stacked on.
//!
//! A recording has one answer, however the host cuts it into reads. A forward pass, a window from a
//! checkpoint and a recording still being written all give it. The types keep most of what that
//! takes: a read can't change the state, and can't ask how much input is at hand. The rest is held
//! to rules as a decoder runs, by the frame, edge or item, so one that breaks a rule is stopped at
//! the same place each time ([`Broke`]). What neither can keep is in the traits' own documentation.
//!
//! [`run`] is a host's side of it. The crate's [`Host`](crate::Host) runs these beside decoders that
//! take turns ([`Decoder`](crate::Decoder)). One that takes turns may be stacked on one of these, and
//! not the other way round.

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
pub use out::{Element, Item, Out, Val};
pub use state::{Raw, writes_the_same};
pub use wire::{Cut, Edge, LINES_AT_MOST, Stop, Why, Wire};

/// Where a decoder broke a rule: the tick that the frame, edge or item which broke it begins at, the
/// same whatever reads the input came in. It's run no more. What it emitted before there stands.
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
