//! What a host runs a decoder through. A run is a decoder with its types put away. Each call of one
//! takes and gives flat data, so that a decoder loaded at run time could answer it too, and what it
//! answers is held to the input it was given. [`Feed`] gives a wire decoder's run its input.
//!
//! A [`Host`](crate::Host) makes its runs with the [`Factory`](crate::Factory) it is given.

use super::{
    Breach, Broke, Cut, Edge, EdgeDecoder, Got, Refusal, StackedDecoder, Wire, WireDecoder,
    out::{Giving, Ids},
    state,
    wire::{Levels, Origin, Stage, Waits},
};
use crate::{
    host::Bound,
    output::{CutBy, FieldId, KindId, SeqId, Tick},
};
use serde::{Deserialize, Serialize};
use std::cell::Cell;

pub(crate) use super::feed::FILL;
pub use super::{
    feed::{Feed, Step},
    out::Batch,
};

/// The frames in a row that may take no input.
pub(super) const STILL_AT_MOST: u32 = 16;

pub trait Run: Send {
    /// Known input begins at `at`.
    fn begin(&mut self, at: Tick, out: &mut Batch) -> Result<(), Broke>;

    /// Appends its state's bytes, or says why they wouldn't be read back.
    fn save(&self, out: &mut Vec<u8>) -> Result<(), String>;

    /// Takes the state that `bytes` spell. They are untrusted. Where they are none, it's left as it
    /// was.
    fn load(&mut self, bytes: &[u8]) -> Result<(), String>;
}

/// A run of a decoder of the wire, whichever kind it is.
pub trait WireRun: Run {
    /// Takes every whole frame of `input`, or as many as one call may.
    fn read(&mut self, input: &Input<'_>, out: &mut Batch) -> Answer;

    /// The input ends, and the frame under way with it, if any, which began at `from`. Gives where
    /// the first of the edges its decoder held that made nothing began.
    fn cut(&mut self, cut: Cut, from: Tick, out: &mut Batch) -> Result<Option<Tick>, Broke>;
}

/// A run of a stacked decoder.
pub trait ItemRun: Run {
    /// Takes the items of an upstream's batch from the `from`th on that `reads` names, or as many as
    /// one call may. Gives how far it came.
    fn items(
        &mut self,
        reads: &[Reads],
        of: &Batch,
        from: usize,
        out: &mut Batch,
    ) -> Result<usize, Broke>;

    /// The upstream's input ends.
    fn cut(&mut self, cut: Cut, clear: Tick, out: &mut Batch) -> Result<(), Broke>;

    /// Where the earliest item its state holds back may start.
    fn holds(&self) -> Option<Tick>;
}

/// The input a wire run reads, from the first edge no frame has taken.
#[derive(Clone, Copy)]
pub struct Input<'a> {
    pub(super) edges: &'a [Edge],
    /// The lines before the first of them, and where each came to its level.
    pub(super) levels: Levels,
    pub(super) since: &'a [Tick],
    /// The frames so far took the input before here.
    pub(super) at: Tick,
    /// The input is known before here.
    pub(super) known: Tick,
    /// Why it ends there, where it does.
    pub(super) cut: Option<CutBy>,
    /// The lines where the read under way first began, where it has let go of input since.
    pub(super) origin: Option<&'a Origin>,
}

impl Input<'_> {
    /// How far the frames so far took the input.
    #[cfg(feature = "external")]
    pub(crate) fn at(&self) -> Tick {
        self.at
    }
}

/// Where a call left a wire run.
#[derive(Clone, Debug)]
pub struct Answer {
    /// The edges its frames took and the read under way let go of, and how far that took it.
    pub taken: usize,
    pub at: Tick,
    /// Whether it took any frame.
    pub framed: bool,
    /// After how many of them the read under way began, if it let go of any input.
    pub lets_go: Option<usize>,
    /// Where an item still to come may start, at the earliest.
    pub floor: Tick,
    pub stop: Stopped,
}

/// Why a call of a wire run ended.
#[derive(Clone, Debug)]
pub enum Stopped {
    /// It wants more input.
    More,
    /// It came to the input's end. The frame under way began at `from`, and the first edge of it at
    /// `clear`: the end, where it had none.
    Cut {
        from: Tick,
        clear: Tick,
    },
    /// It has given as much as one call may.
    Full,
    Broke(Broke),
}

/// An upstream kind that a stacked decoder reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reads {
    pub kind: KindId,
    /// The fields and sequences it reads, in the order its input declares them. None for a sequence
    /// that only another of its kinds has.
    pub fields: Vec<FieldId>,
    pub seqs: Vec<Option<SeqId>>,
    /// Whether it gets each part of an open item as it comes, rather than whole items as they close.
    pub follows: bool,
}

/// What a run keeps besides its decoder's state.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    ids: Ids,
    /// The latest frames in a row that took no input, whatever calls they came in.
    still: u32,
}

macro_rules! run {
    ($(#[$doc:meta])* $run:ident of $decoder:ident, holds: $holds:expr, begins: $begins:expr) => {
        $(#[$doc])*
        pub struct $run<D: $decoder> {
            decoder: D,
            state: D::State,
            kept: Kept,
        }

        impl<D: $decoder> $run<D> {
            /// A run from the recording's start, or from the middle of it.
            pub fn new(bound: &Bound, from: Option<Tick>) -> Result<Self, Refusal> {
                let decoder = D::bind(bound)?;
                Ok(Self {
                    state: decoder.start(from),
                    decoder,
                    kept: Kept::default(),
                })
            }
        }

        impl<D: $decoder> Run for $run<D> {
            fn begin(&mut self, at: Tick, out: &mut Batch) -> Result<(), Broke> {
                let Self { decoder, state, kept } = self;
                let holds: fn(&D, &D::State) -> Option<Tick> = $holds;
                let begins: fn(Tick, Tick) -> Tick = $begins;
                let floor = begins(earliest(holds(decoder, state)), at);
                Giving::new(out, &mut kept.ids).frame(at, floor, |out| {
                    decoder.begin(state, at, out);
                    earliest(holds(decoder, state))
                })?;
                Ok(())
            }

            fn save(&self, out: &mut Vec<u8>) -> Result<(), String> {
                state::write(&(&self.kept, &self.state), out)
            }

            fn load(&mut self, bytes: &[u8]) -> Result<(), String> {
                let (kept, mut state) = state::read_all(bytes)?;
                self.decoder.restore(&mut state)?;
                (self.kept, self.state) = (kept, state);
                Ok(())
            }
        }
    };
}

run!(
    /// A run of a [`WireDecoder`].
    OnFrames of WireDecoder,
    holds: |_, _| None,
    begins: |_, at| at
);
run!(
    /// A run of an [`EdgeDecoder`].
    OnEdges of EdgeDecoder,
    holds: D::holds,
    // The input's end before took all it held.
    begins: |_, at| at
);
run!(
    /// A run of a [`StackedDecoder`].
    OnItems of StackedDecoder,
    holds: D::holds,
    begins: Tick::min
);

/// The run of a decoder whose `bind` refused. It stops where its input begins.
pub struct Unfit(pub Refusal);

impl Unfit {
    fn at<T>(&self, at: Tick) -> Result<T, Broke> {
        Err(Broke {
            at,
            why: self.0.0.clone(),
        })
    }
}

impl Run for Unfit {
    fn begin(&mut self, at: Tick, _: &mut Batch) -> Result<(), Broke> {
        self.at(at)
    }

    /// Before its input begins it has no state.
    fn save(&self, _: &mut Vec<u8>) -> Result<(), String> {
        Ok(())
    }

    fn load(&mut self, bytes: &[u8]) -> Result<(), String> {
        match bytes {
            [] => Ok(()),
            _ => Err(self.0.to_string()),
        }
    }
}

impl WireRun for Unfit {
    fn read(&mut self, input: &Input<'_>, _: &mut Batch) -> Answer {
        let at = input.at;
        Answer {
            taken: 0,
            at,
            framed: false,
            lets_go: None,
            floor: at,
            stop: Stopped::Broke(Broke {
                at,
                why: self.0.0.clone(),
            }),
        }
    }

    fn cut(&mut self, cut: Cut, _: Tick, _: &mut Batch) -> Result<Option<Tick>, Broke> {
        self.at(cut.at)
    }
}

impl ItemRun for Unfit {
    fn items(
        &mut self,
        _: &[Reads],
        of: &Batch,
        from: usize,
        _: &mut Batch,
    ) -> Result<usize, Broke> {
        self.at(of.items.get(from).map_or(0, |i| i.given))
    }

    fn cut(&mut self, cut: Cut, _: Tick, _: &mut Batch) -> Result<(), Broke> {
        self.at(cut.at)
    }

    fn holds(&self) -> Option<Tick> {
        None
    }
}

/// Where the earliest of what a decoder holds back may start: past every tick, where it holds none.
#[inline]
fn earliest(held: Option<Tick>) -> Tick {
    held.unwrap_or(Tick::MAX)
}

impl<D: WireDecoder> WireRun for OnFrames<D> {
    fn read(&mut self, input: &Input<'_>, out: &mut Batch) -> Answer {
        let Self {
            decoder,
            state,
            kept,
        } = self;
        let waits = Waits::default();
        let since: Vec<Cell<Tick>> = input.since.iter().copied().map(Cell::new).collect();
        let mut wire = Wire::new(input, &since, &waits);
        let mut giving = Giving::new(out, &mut kept.ids);
        let mut framed = false;
        let ends = |wire: &Wire<'_>| Stopped::Cut {
            from: wire.frame(),
            clear: wire.unfinished(input.known),
        };
        let broke = |wire: &Wire<'_>, why| {
            let at = wire.frame();
            Stopped::Broke(Broke { at, why })
        };
        let stop = loop {
            let frame = decoder.read(state, &mut wire);
            // At the first wait for such a line, whatever input is at hand: more would change nothing.
            if let Some(at) = waits.undeclared.get() {
                let why = Breach::Undeclared;
                break Stopped::Broke(Broke { at, why });
            }
            // What a read makes of where the host's input stops is no frame: it's read again once
            // there is more. Nor is what one makes of a find that comes to the input's end.
            if waits.stage.get() == Stage::Starved {
                break Stopped::More;
            }
            if wire.loose {
                break ends(&wire);
            }
            if waits.astray.get() {
                break broke(&wire, Breach::Astray);
            }
            let Ok(frame) = frame else {
                break match waits.ended.get() {
                    true => ends(&wire),
                    false => broke(&wire, Breach::Kept),
                };
            };
            kept.still = match wire.moved() {
                true => 0,
                false => kept.still.saturating_add(1),
            };
            if kept.still > STILL_AT_MOST {
                break broke(&wire, Breach::Still);
            }
            // A frame may hold a clone of the cursor.
            waits.stage.set(Stage::Over);
            let begins = wire.frame();
            let given = giving.frame(begins, begins, |out| {
                decoder.take(state, frame, out);
                if waits.astray.get() {
                    out.broke.get_or_insert(Breach::Astray);
                }
                Tick::MAX
            });
            let full = match given {
                Ok(full) => full,
                Err(why) => break Stopped::Broke(why),
            };
            framed = true;
            wire.begin();
            if full {
                break Stopped::Full;
            }
        };
        let began = wire.began();
        let (place, lets_go) = match stop {
            Stopped::More => wire.again(),
            _ => (began, false),
        };
        // Where the next read hasn't been tried, it may yet begin its frame at the last edge taken.
        let floor = match stop {
            Stopped::More | Stopped::Cut { .. } => wire.promise(),
            _ => wire.last_taken(),
        };
        Answer {
            taken: place.next,
            at: place.at,
            framed,
            lets_go: lets_go.then_some(began.next),
            floor,
            stop,
        }
    }

    fn cut(&mut self, cut: Cut, from: Tick, out: &mut Batch) -> Result<Option<Tick>, Broke> {
        let Self {
            decoder,
            state,
            kept,
        } = self;
        Giving::new(out, &mut kept.ids).frame(cut.at, from, |out| {
            decoder.cut(state, cut, out);
            Tick::MAX
        })?;
        Ok(None)
    }
}

impl<D: EdgeDecoder> WireRun for OnEdges<D> {
    fn read(&mut self, input: &Input<'_>, out: &mut Batch) -> Answer {
        let Self {
            decoder,
            state,
            kept,
        } = self;
        let mut giving = Giving::new(out, &mut kept.ids);
        let mut held = earliest(decoder.holds(state));
        let mut taken = 0;
        let ended = loop {
            let Some(e) = input.edges.get(taken) else {
                break None;
            };
            let floor = held.min(e.at);
            let given = giving.frame(e.at, floor, |out| {
                decoder.edge(state, e, out);
                held = earliest(decoder.holds(state));
                held
            });
            match given {
                Ok(full) => {
                    taken += 1;
                    if full && taken < input.edges.len() {
                        break Some(Stopped::Full);
                    }
                }
                Err(why) => {
                    held = floor;
                    break Some(Stopped::Broke(why));
                }
            }
        };
        let at = input.edges.get(taken).map_or(input.known, |e| e.at);
        Answer {
            taken,
            at,
            framed: taken > 0,
            lets_go: None,
            floor: held.min(at),
            stop: ended.unwrap_or(match input.cut {
                Some(_) => Stopped::Cut {
                    from: at,
                    clear: at,
                },
                None => Stopped::More,
            }),
        }
    }

    fn cut(&mut self, cut: Cut, from: Tick, out: &mut Batch) -> Result<Option<Tick>, Broke> {
        let Self {
            decoder,
            state,
            kept,
        } = self;
        let floor = earliest(decoder.holds(state)).min(from);
        let mut unread = None;
        Giving::new(out, &mut kept.ids).frame(cut.at, floor, |out| {
            unread = decoder.cut(state, cut, out);
            earliest(unread)
        })?;
        Ok(unread)
    }
}

impl<D: StackedDecoder> ItemRun for OnItems<D> {
    fn items(
        &mut self,
        reads: &[Reads],
        of: &Batch,
        from: usize,
        out: &mut Batch,
    ) -> Result<usize, Broke> {
        let Self {
            decoder,
            state,
            kept,
        } = self;
        let mut giving = Giving::new(out, &mut kept.ids);
        let mut held = earliest(decoder.holds(state));
        for (k, item) in of.items.iter().enumerate().skip(from) {
            let read = |r: &&Reads| r.kind == item.id.kind && (r.follows || item.closes.is_some());
            let Some(reads) = reads.iter().find(read) else {
                continue;
            };
            let got = Got {
                batch: of,
                item,
                reads,
            };
            let floor = held.min(got.from());
            let full = giving.frame(item.given, floor, |out| {
                decoder.take(state, &got, out);
                held = earliest(decoder.holds(state));
                held
            })?;
            if full {
                return Ok(k + 1);
            }
        }
        Ok(of.items.len())
    }

    fn cut(&mut self, cut: Cut, clear: Tick, out: &mut Batch) -> Result<(), Broke> {
        let floor = earliest(self.holds()).min(clear);
        let Self {
            decoder,
            state,
            kept,
        } = self;
        Giving::new(out, &mut kept.ids).frame(cut.at, floor, |out| {
            decoder.cut(state, cut, clear, out);
            Tick::MAX
        })?;
        Ok(())
    }

    fn holds(&self) -> Option<Tick> {
        self.decoder.holds(&self.state)
    }
}
