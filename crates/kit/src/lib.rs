//! A short way to write a decoder that reads the wire: one function, top to bottom, that reads a
//! frame and says what it means as it goes.
//!
//! It sits on [`WireDecoder`], and gives up none of its rules: a frame's function can wait for the
//! wire and change its state, because nothing it does counts until the frame is whole. What a
//! decoder of the wire has to write besides its protocol is done here:
//!
//! - Kinds, fields and settings go by name, so there are no ids to keep.
//! - `?` on a wait is all that an input's end takes. An item under way there is given as far as it
//!   came, and one that an earlier frame left open is closed.
//! - A field of an item cut short, such as how many bits of it came, is said ahead
//!   ([`Reader::if_short`]).
//!
//! Where a protocol needs more, such as sequences, links or a decoder stacked on it, write the trait
//! itself: a module can hold both kinds.
//!
//! ```
//! use escapement_tickwave_kit::*;
//!
//! /// Each time a line is high, and for how long.
//! struct Pulses;
//!
//! impl Protocol for Pulses {
//!     type State = ();
//!
//!     fn about() -> About {
//!         About::new("example/pulses", 1)
//!             .port("line", "Any line.")
//!             .kind("pulse", [word("ticks", 64)], ["{ticks}"])
//!     }
//!
//!     fn bind(_: &Settings<'_>) -> Result<Self, Refusal> {
//!         Ok(Self)
//!     }
//!
//!     fn frame(&self, _: &mut (), wire: &mut Reader<'_, '_>) -> Result<(), Stop> {
//!         let start = wire.rise(0)?.at;
//!         let pulse = wire.item("pulse", start);
//!         let end = wire.fall(0)?.at;
//!         wire.set(pulse, "ticks", (end - start) as u64);
//!         wire.close(pulse, end);
//!         Ok(())
//!     }
//! }
//!
//! let factory = factory::<Pulses>();
//! ```

mod about;
mod reader;

pub use about::{About, Settings, bits, flag, name, phase, text, word};
#[cfg(feature = "module")]
pub use escapement_tickwave_decode::export_decoders;
#[cfg(feature = "testing")]
pub use escapement_tickwave_decode::testing;
pub use escapement_tickwave_decode::{
    Cut, Edge, Factory, LineSet, LinesDecl, Notation, Raw, Refusal, SettingDecl, Span, State, Stop,
    Tick, Time,
};
pub use reader::{Item, Mark, Reader, Value, seen};

use about::Names;
use escapement_tickwave_decode::{Bound, Definition, Out, Status, Wire, WireDecoder};
use reader::{Frame, Open};
use serde::{Deserialize, Serialize};

/// A decoder written as one function.
pub trait Protocol: Send + Sync + Sized + 'static {
    /// What one frame leaves for the next. It begins as its default, at the input's start and after
    /// each gap.
    type State: State + Clone + Default;

    /// What it reads, what it can be set to and what it gives.
    fn about() -> About;

    /// The decoder with its settings, or why it can't read the input with them.
    fn bind(settings: &Settings<'_>) -> Result<Self, Refusal>;

    /// Reads the next frame, and says what it means. `?` on each wait is enough. Where the input at
    /// hand ends first, all this did is let go, and it's called again from the same place once there
    /// is more. So it keeps nothing but what's in `state`.
    fn frame(&self, state: &mut Self::State, wire: &mut Reader<'_, '_>) -> Result<(), Stop>;
}

/// `P` as a host adds it.
pub fn factory<P: Protocol>() -> Factory {
    Factory::frames::<Plain<P>>()
}

struct Plain<P> {
    protocol: P,
    names: Names,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Kept<S> {
    own: S,
    open: Vec<Option<Open>>,
}

impl<P: Protocol> WireDecoder for Plain<P> {
    type State = Kept<P::State>;
    type Frame<'a> = (Kept<P::State>, Frame);

    fn definition() -> Definition {
        P::about().definition()
    }

    fn bind(bound: &Bound) -> Result<Self, Refusal> {
        let about = P::about();
        Ok(Self {
            protocol: P::bind(&Settings::new(&about, bound))?,
            names: about.names(),
        })
    }

    fn start(&self, _: Option<Tick>) -> Self::State {
        Kept::default()
    }

    fn read<'a>(&self, state: &Self::State, wire: &mut Wire<'a>) -> Result<Self::Frame<'a>, Stop> {
        let mut own = state.own.clone();
        let mut reader = Reader::new(wire, &self.names, &state.open);
        let read = self.protocol.frame(&mut own, &mut reader);
        let frame = reader.over(read.err().and_then(|stop| stop.cut()));
        match read {
            Err(stop) if stop.cut().is_none() || frame.is_empty() => Err(stop),
            _ => Ok((Kept { own, open: vec![] }, frame)),
        }
    }

    fn take(&self, state: &mut Self::State, (now, frame): Self::Frame<'_>, out: &mut Out<'_>) {
        state.own = now.own;
        frame.give(&mut state.open, out);
    }

    fn cut(&self, state: &mut Self::State, cut: Cut, out: &mut Out<'_>) {
        for open in state.open.drain(..).flatten() {
            let status = Status::Incomplete(self.names.cut);
            open.short(out).cut(cut.at, status, cut.by);
        }
        state.own = P::State::default();
    }
}
