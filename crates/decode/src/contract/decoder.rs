//! The three kinds of decoder, and what each keeps between two calls.

use super::{
    Cut, Edge, Out, Refusal, Stop, Val, Wire,
    out::{Batch, FieldRec, ItemRec, Range},
    run::Reads,
};
use crate::{
    host::Bound,
    output::{CutBy, Element, Id, LinkId, Ref, Span, Status, Tick},
    schema::{Definition, Schema},
    store::{Field, Item, value},
};
use serde::{Serialize, de::DeserializeOwned};

/// A decoder that reads the wire a frame at a time: the shortest stretch of input that means
/// something on its own, such as a UART's byte or nine I2C bits.
///
/// `self` is what the binding gave: the settings, and what follows from them. The host alternates
/// two calls. `read` finds the next frame. It may wait for edges, and it can change nothing. `take`
/// says what the frame means. It changes the state and emits items, and it can wait for nothing.
/// Where the input at hand runs out inside a frame, the host drops the read and calls it again from
/// the same place once there is more.
///
/// A frame here needn't be what the protocol calls one. It's the protocol's own where what it holds
/// means nothing until its end, as with CAN's, which its CRC proves. It's less where the parts mean
/// something alone, as in I2C. A frame of more than 256 edges is read again with twice the input
/// each time, which at worst costs as much as reading it once more.
///
/// # What nothing checks
///
/// The types keep some of the contract's rules, and the host refuses a decoder that breaks most of
/// the others ([`Breach`](super::Breach)). These are left to whoever writes one:
///
/// - `read` and `take` return. A loop that never ends hangs the pass.
/// - A decoder keeps nothing outside its [`State`]: no `Mutex` or atomic in `self`, no static, no
///   clock. A read begun again would find it changed.
/// - A state holds all its decoder needs, `restore` works out what its bytes leave out, and the
///   same state gives the same bytes each time. A `HashMap` doesn't
///   ([`writes_the_same`](super::writes_the_same)).
/// - `restore` refuses a state the decoder would panic on. A recording's decode record holds
///   states, so their bytes are as untrusted as any file's.
pub trait WireDecoder: Send + Sync + Sized + 'static {
    type State: State;
    /// What `read` makes of the wire. It may borrow the edges it passed ([`Wire::passed`]).
    type Frame<'a>;

    fn definition() -> Definition;

    /// The decoder with its settings and ports bound, which the host has checked. `?` on each setting
    /// is enough. A decoder that can't read its input as it's bound says why instead, such as a
    /// UART's whose bits would be shorter than two ticks.
    fn bind(bound: &Bound) -> Result<Self, Refusal>;

    /// The state a run begins in: at the recording's start, or at `from`, in the middle of it and
    /// without what came before.
    fn start(&self, from: Option<Tick>) -> Self::State;

    /// The next frame. `?` on each wait is enough: where the input ends part-way through a frame,
    /// what was read of it is let go. Where a reader should see that part, ask the `Stop` for its
    /// `cut` and return the part as a frame.
    ///
    /// A frame takes an edge or some time. Up to 16 in a row may take neither, such as one that
    /// looks ahead for a line's rate.
    fn read<'a>(&self, state: &Self::State, wire: &mut Wire<'a>) -> Result<Self::Frame<'a>, Stop>;

    /// What a frame means: items, and the state after it.
    fn take(&self, state: &mut Self::State, frame: Self::Frame<'_>, out: &mut Out<'_>);

    /// Known input begins at `at`: the run's start, or a gap's end. At a gap's end a line's level just
    /// before isn't known, so an edge at that very tick is given as part of the levels there.
    fn begin(&self, _state: &mut Self::State, _at: Tick, _out: &mut Out<'_>) {}

    /// The input ends, after every frame before there was taken. Closes what is open, and forgets
    /// what a gap makes doubtful.
    fn cut(&self, state: &mut Self::State, cut: Cut, out: &mut Out<'_>);

    /// Works out what a restored state's bytes left out, or says why it is no state of this
    /// decoder's.
    fn restore(&self, _state: &mut Self::State) -> Result<(), &'static str> {
        Ok(())
    }
}

/// A decoder that is given the wire an edge at a time, and keeps in its state what it needs of
/// them: for a protocol where an edge's meaning shows only long after it, as an SWD transfer is told
/// from data by those that follow it.
///
/// Its duty beside a [`WireDecoder`]'s is `holds`. The rules nothing checks are the same: `edge`
/// returns, nothing is kept outside the state, the state is whole and writes the same bytes each
/// time, and `restore` refuses one the decoder would panic on.
pub trait EdgeDecoder: Send + Sync + Sized + 'static {
    type State: State;

    fn definition() -> Definition;

    fn bind(bound: &Bound) -> Result<Self, Refusal>;

    fn start(&self, from: Option<Tick>) -> Self::State;

    /// What the next edge means, with all those before it: items, and the state after it.
    fn edge(&self, state: &mut Self::State, edge: &Edge, out: &mut Out<'_>);

    /// Known input begins at `at`. Nothing is held from before it.
    fn begin(&self, _state: &mut Self::State, _at: Tick, _out: &mut Out<'_>) {}

    /// The input ends. Emits what the edges it holds make without more, and gives where the first
    /// of them that made nothing began.
    fn cut(&self, state: &mut Self::State, cut: Cut, out: &mut Out<'_>) -> Option<Tick>;

    /// Where the earliest item it still has to emit may start: no later than any item to come that
    /// starts before the next edge. It never goes back. None where it holds nothing.
    fn holds(&self, state: &Self::State) -> Option<Tick>;

    fn restore(&self, _state: &mut Self::State) -> Result<(), &'static str> {
        Ok(())
    }
}

/// A decoder that reads the items of the analysis it is stacked on, each once it closes. An input
/// that follows a kind gets its open items too, a part at a time as each frame adds to them.
///
/// The rules nothing checks are a [`WireDecoder`]'s: `take` returns, nothing is kept outside the
/// state, the state is whole and writes the same bytes each time, and `restore` refuses one the
/// decoder would panic on.
pub trait StackedDecoder: Send + Sync + Sized + 'static {
    type State: State;

    fn definition() -> Definition;

    fn bind(bound: &Bound) -> Result<Self, Refusal>;

    fn start(&self, from: Option<Tick>) -> Self::State;

    /// What an item means. What this emits starts no earlier than the item, or than what the state
    /// `holds`. For a part of an open one, that is no earlier than the first span or cell it brings.
    fn take(&self, state: &mut Self::State, item: &Got<'_>, out: &mut Out<'_>);

    fn begin(&self, _state: &mut Self::State, _at: Tick, _out: &mut Out<'_>) {}

    /// The upstream's input ends. `clear` is where the last thing it could not finish began, or the
    /// end itself: nothing began between its last item and there.
    fn cut(&self, state: &mut Self::State, cut: Cut, clear: Tick, out: &mut Out<'_>);

    /// Where the earliest item it still has to emit may start, where that is before the next item it
    /// is given. It never goes back.
    fn holds(&self, _state: &Self::State) -> Option<Tick> {
        None
    }

    fn restore(&self, _state: &mut Self::State) -> Result<(), &'static str> {
        Ok(())
    }
}

/// What a decoder keeps between two calls, as data. The host writes it for a checkpoint and reads
/// it back.
///
/// An `i64` in it lies within 2^60 of 0, and a `u64` or `usize` is at most 2^62, so a sum or a
/// difference of two ticks or counts from a restored state stays in range. The host checks both as
/// it writes a state and as it reads one. Say "none yet" with an `Option`, and keep bits that are
/// no number in a [`Raw`](super::Raw). Narrower and wider numbers take any value.
pub trait State: Send + Sync + Serialize + DeserializeOwned + 'static {}
impl<T: Send + Sync + Serialize + DeserializeOwned + 'static> State for T {}

/// An upstream item as a stacked decoder gets it: whole once it closes, or for an input that follows
/// its kind, what one frame gave it. It has the fields and sequences the input declares for the kind,
/// each read by its place in that declaration.
pub struct Got<'a> {
    pub(super) batch: &'a Batch,
    pub(super) item: &'a ItemRec,
    pub(super) reads: &'a Reads,
}

impl<'a> Got<'a> {
    pub fn id(&self) -> Id {
        self.item.id
    }

    /// The item it is a part of.
    pub fn parent(&self) -> Option<Id> {
        self.item.parent
    }

    pub fn start(&self) -> Tick {
        self.item.start
    }

    /// None while it is open.
    pub fn end(&self) -> Option<Tick> {
        self.item.closes.map(|(end, ..)| end)
    }

    /// None while it is open.
    pub fn status(&self) -> Option<Status> {
        self.item.closes.map(|(_, status, _)| status)
    }

    /// What cut it short, where the input ended before it did.
    pub fn cut(&self) -> Option<CutBy> {
        self.item.closes.and_then(|(.., cut)| cut)
    }

    /// The fields and links earlier frames gave it. One that follows the item got them as they came.
    fn earlier(&self) -> (Range, Range) {
        match self.reads.follows {
            true => Default::default(),
            false => self.item.earlier,
        }
    }

    fn record(&self, field: usize) -> Option<&'a FieldRec> {
        let id = self.reads.fields.get(field)?;
        let of = |r: Range| r.of(&self.batch.fields).iter();
        (of(self.item.fields).chain(of(self.earlier().0))).find(|f| f.field == *id)
    }

    pub fn field(&self, field: usize) -> Option<Val<'a>> {
        Some(self.batch.value(self.record(field)?.value))
    }

    pub fn word(&self, field: usize) -> Option<u64> {
        match self.field(field)? {
            Val::Word(n) => Some(n),
            _ => None,
        }
    }

    pub fn name(&self, field: usize) -> Option<u16> {
        match self.field(field)? {
            Val::Name(n) => Some(n),
            _ => None,
        }
    }

    pub fn span(&self, field: usize) -> Option<Span> {
        self.record(field)?.span
    }

    pub fn links(&self) -> impl Iterator<Item = (LinkId, Ref)> + use<'a> {
        let batch = self.batch;
        let of = |r: Range| r.of(&batch.links).iter().copied();
        of(self.earlier().1).chain(of(self.item.links))
    }

    /// What a view heads it with, `schema` being its own analysis's: the first of its kind's labels
    /// that the fields the input reads fill.
    pub fn heading(&self, schema: &Schema) -> String {
        let Some(kind) = schema.kind(self.item.id.kind) else {
            return String::new();
        };
        let mut item = Item::new(self.item.id, self.item.start);
        let read = (0..self.reads.fields.len()).filter_map(|k| self.record(k));
        item.fields.extend(read.map(|f| {
            let value = value(self.batch.value(f.value), kind, f.field);
            Field::new(f.field, value)
        }));
        schema.heading(&item)
    }

    /// The elements this part brings to a sequence. Only an input that follows a kind gets any: the
    /// host doesn't hold an open item's elements, which have no bound.
    pub fn elements(&self, seq: usize) -> impl Iterator<Item = &'a Element> + use<'a> {
        let id = self.reads.seqs.get(seq).copied().flatten();
        let batch = self.batch;
        (self.item.seqs.of(&batch.seqs).iter())
            .filter(move |s| Some(s.seq) == id)
            .flat_map(|s| s.elements.of(&batch.elements))
    }

    /// Where what a decoder makes of it may start, at the earliest.
    pub(super) fn from(&self) -> Tick {
        if self.item.opens || !self.reads.follows {
            return self.item.start;
        }
        let spans = self.item.fields.of(&self.batch.fields).iter();
        let seqs = self.item.seqs.of(&self.batch.seqs).iter();
        let cells = seqs.flat_map(|s| s.elements.of(&self.batch.elements));
        (spans.filter_map(|f| f.span).map(|s| s.start))
            .chain(cells.map(|e| e.cell.start))
            .min()
            .unwrap_or(Tick::MAX)
    }
}
