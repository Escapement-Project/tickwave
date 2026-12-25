//! Decoders loaded at run time, each from a WASM module that somebody else built.
//!
//! A module holds one or more decoders and runs them against the same contract as those built in.
//! The host gives it what a [`run`](crate::run) takes and checks what it answers, so a pass, a
//! window from a checkpoint and a live recording go on as they do for any other decoder. A module
//! imports nothing, so it can reach no file, clock or network, and it answers the same each time.
//!
//! # The boundary
//!
//! A module exports its `memory` and three functions:
//!
//! | Export | What |
//! | --- | --- |
//! | `tickwave_abi_2()` | nothing: its name says which version of this boundary it was built for, [`ABI`] |
//! | `tickwave_room(len: i32) -> i32` | where the host may write `len` bytes, until it asks again |
//! | `tickwave_call(op: i32, len: i32) -> i64` | answers call `op` of the `len` bytes written there: where its answer is, in the low 32 bits, and how long, in the high |
//!
//! [`Op`] lists the calls. An instance serves one run, so one [`Op::Bind`]. Every number is
//! little-endian. The records are in `contract/flat.rs`.

use crate::{
    Tick,
    contract::{Breach, flat},
};

/// The version of the boundary: of the exports, the calls and their bytes. What a decoder may do
/// through them is the contract's ([`CONTRACT`](crate::CONTRACT)).
pub const ABI: u32 = 2;

/// A call that a module answers.
///
/// An answer that `Gives` begins with a [`REPLY`]-byte head, and then holds a batch. Any other
/// begins with a `u32`: 0, and what was asked for follows, or 1, and why not follows as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Op {
    /// Nothing to a JSON list of its decoders' definitions.
    Definitions = 0,
    /// Makes the instance's run: which decoder, its ports, runs of lines, settings and input, and
    /// where it begins. Why not is the decoder's own refusal of its input, for a reader to see.
    Bind = 1,
    /// `Run::begin`. Gives.
    Begin = 2,
    /// `WireRun::read`. Gives.
    Read = 3,
    /// Either run's `cut`. Gives.
    Cut = 4,
    /// `ItemRun::items`. Gives.
    Items = 5,
    /// Nothing to the state's bytes.
    Save = 6,
    /// A state's bytes to nothing.
    Load = 7,
    /// Nothing to its last words: what a panic said. It's asked after a call that failed.
    Said = 8,
}

/// How long the head of an answer that gives items is.
pub const REPLY: usize = 64;

/// The head of an answer that gives a batch.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Head {
    /// 0 for more, 1 for a cut, 2 for full and 3 for a rule broken.
    pub stop: u32,
    pub framed: bool,
    pub taken: u64,
    /// How far a read came, or where a rule was broken.
    pub at: Tick,
    pub lets_go: Option<u64>,
    /// A read's floor, or where the earliest item a stacked run holds back may start: `Tick::MAX`
    /// for none.
    pub floor: Tick,
    pub from: Tick,
    /// A cut read's `clear`, or where what a decoder made nothing of began.
    pub clear: Option<Tick>,
    pub breach: u32,
}

const MORE: u32 = 0;
const CUT: u32 = 1;
const FULL: u32 = 2;
const BROKE: u32 = 3;

impl Head {
    #[cfg(feature = "guest")]
    pub fn put(&self, out: &mut Vec<u8>) {
        let flags = u32::from(self.framed)
            | u32::from(self.lets_go.is_some()) << 1
            | u32::from(self.clear.is_some()) << 2;
        out.extend_from_slice(&self.stop.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&self.taken.to_le_bytes());
        out.extend_from_slice(&self.at.to_le_bytes());
        out.extend_from_slice(&self.lets_go.unwrap_or(0).to_le_bytes());
        out.extend_from_slice(&self.floor.to_le_bytes());
        out.extend_from_slice(&self.from.to_le_bytes());
        out.extend_from_slice(&self.clear.unwrap_or(0).to_le_bytes());
        out.extend_from_slice(&u64::from(self.breach).to_le_bytes());
    }

    fn get(from: &mut flat::From<'_>) -> Option<Self> {
        let (stop, flags) = (from.u32()?, from.u32()?);
        let (taken, at, lets_go) = (from.u64()?, from.i64()?, from.u64()?);
        let (floor, begins, clear) = (from.i64()?, from.i64()?, from.i64()?);
        Some(Self {
            stop,
            framed: flags & 1 != 0,
            taken,
            at,
            lets_go: (flags & 2 != 0).then_some(lets_go),
            floor,
            from: begins,
            clear: (flags & 4 != 0).then_some(clear),
            breach: from.u64()?.try_into().ok()?,
        })
    }
}

/// The rules a module can say it broke, by their number less 1.
const BREACHES: [Breach; 8] = [
    Breach::Still,
    Breach::Late,
    Breach::Back,
    Breach::Astray,
    Breach::Kept,
    Breach::TooMuch,
    Breach::Lied,
    Breach::Undeclared,
];

#[cfg(feature = "guest")]
pub(crate) fn breach_number(why: Breach) -> u32 {
    let k = BREACHES.iter().position(|b| *b == why);
    k.map_or(0, |k| k as u32 + 1)
}
