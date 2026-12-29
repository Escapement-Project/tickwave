//! What an open viewer shows, told to a command of the same user that asks: the answer, the local
//! socket a viewer answers on, and the asking.
//!
//! A viewer ([`Listener`]) listens on a Unix socket in a folder of the user's own, or on a Windows
//! pipe only that user can open. It says nothing until it's asked, then how things are at that
//! moment. [`ask`] asks every viewer open. Both ends check that the other is the same user, and
//! hold what they read to a size and a time: a question to [`MAX_QUESTION`], an answer to
//! [`MAX_ANSWER`].
//!
//! The question and the answer are a line of JSON each. Asking only reads: no question changes a
//! viewer or writes a file.
//!
//! A program that would have a viewer open something says so in [`open`], at another socket: none of
//! it can be asked for here. [`app`] starts the app where none is, and [`page`] is a recording's link
//! to the Open page.

mod answer;
pub mod app;
mod ask;
mod decoders;
mod ends;
mod listen;
pub mod open;
pub mod page;
mod wire;

pub use answer::{
    Asked, At, Channel, Cursors, Decoder, FORMAT, Item, Persistence, Reply, Seen, Shown, Span,
    Times, Viewer, Viewing, now, stamp,
};
pub use ask::{Found, Silent, ask, ask_in};
pub use decoders::{Decoding, decoding};
pub use ends::{ASKERS, CantListen, CantLook, Places};
pub use listen::Listener;
pub use wire::{ANSWERED_WITHIN, ASKED_WITHIN, MAX_ANSWER, MAX_QUESTION};
