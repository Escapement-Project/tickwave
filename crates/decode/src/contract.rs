//! What a decoder is written against, and in [`run`] a host's side of it. The crate's own
//! documentation says how the parts fit.

use crate::{
    output::Tick,
    schema::{LinesId, SettingId},
};
use std::sync::Arc;

mod decoder;
mod feed;
#[cfg(feature = "external")]
#[cfg_attr(
    feature = "guest",
    expect(dead_code, reason = "a module's own side comes in the next change")
)]
pub(crate) mod flat;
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
pub use wire::{Cut, Edge, LINES_AT_MOST, LineSet, Stop, Wire};

/// Where a decoder broke a rule: the tick that the frame or edge which broke it begins at. For a
/// stacked decoder that's the frame or edge its upstream gave the item at, however long before the
/// item began. It's the same whatever reads the input came in. The decoder is run no more. What it
/// emitted before there stands.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("at tick {at}, {why}")]
pub struct Broke {
    pub at: Tick,
    pub why: Breach,
}

/// A rule of the contract that a decoder broke, or why its `bind` refused its input
/// ([`Self::Unreadable`]), which breaks none.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Breach {
    /// Its frames go on without taking an edge or any time: 16 in a row may.
    #[error("more than {} frames in a row took no input", run::STILL_AT_MOST)]
    Still,
    /// An item, a field's span or an element starts where views already draw the input as final.
    #[error("what a frame gave starts before it, and before anything the decoder held")]
    Late,
    /// What `holds` gives went back.
    #[error("the decoder holds what starts before a tick it had let go of")]
    Back,
    /// A read asked a [`Wire`] for what it can't tell, or made a wait of another cursor's after its
    /// frame.
    #[error(
        "a read asked for a level from before its frame or a line that isn't there, or waited once \
         it was over"
    )]
    Astray,
    /// Such a line never changes, so the wait would last to the input's end.
    #[error("a read waited for a line that the decoder doesn't declare")]
    Undeclared,
    /// None of its waits gave it: it was kept from another read.
    #[error("a read ended with a `Stop` that isn't its own")]
    Kept,
    /// More than the host takes of one frame, or a text past `MAX_TEXT` or bits past `MAX_BITS`.
    #[error(
        "one frame gave more records than a batch takes, or a text or bits longer than a field's"
    )]
    TooMuch,
    /// Only a run that isn't one of this crate's can: it gave more input as taken than it had.
    #[error("the run answered for input it wasn't given")]
    Lied,
    /// It asked the binding for another type than its definition gives the setting, or for one past
    /// those it declares.
    #[error("it reads setting {} as what it isn't", .0.0)]
    Misread(SettingId),
    /// It asked the binding for a run of lines past those its definition declares.
    #[error("it asks for run of lines {}, which it doesn't declare", .0.0)]
    UndeclaredLines(LinesId),
    /// The decoder says so itself: it can't read this input as it's bound.
    #[error("{0}")]
    Unreadable(Arc<str>),
    /// One loaded at run time: its code did what no code may, such as a panic, or couldn't be
    /// started. What it gave in the call that ended so is lost.
    #[error("its module failed")]
    Failed,
    #[error("its module ran for longer than a call may")]
    TooLong,
    #[error("its module's answer doesn't read as one")]
    Garbled,
}

/// Why a decoder's `bind` gave none, so that it stops where its input begins, and what is stacked on
/// it too. A reader sees the reason where the decoder's items would be.
///
/// It's made of a sentence that says what's wrong with the input as it's bound and what would help,
/// with the figures that show it, or by [`Bound`](crate::Bound) where the decoder misreads a setting
/// or asks for a run of lines it doesn't declare.
/// `?` turns either into one. The sentence comes after "stopped at 0 ms: ", so it begins in lower
/// case and has no full stop.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error(transparent)]
pub struct Refusal(pub(crate) Breach);

impl From<&str> for Refusal {
    fn from(why: &str) -> Self {
        Self(Breach::Unreadable(why.into()))
    }
}

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Self(Breach::Unreadable(why.into()))
    }
}
