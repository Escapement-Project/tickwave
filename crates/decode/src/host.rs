//! The host: analyses added in order, each with one current run; reads performed outside any
//! decoder's turn; output admitted whole and fanned out to the analyses stacked on it; frontiers,
//! lost input, replacement, checkpoints and cooperative cancellation.

use crate::{
    output::{Cut, Id, KindId, Op, Out, Ref, SeqId, Span, Status, Tick},
    schema::{
        CONTRACT, Contract, Decimal, Definition, InputId, Mismatch, Name, Resolved, SchemaError,
        Setting, SettingId, SettingType, TickLength, Time,
    },
    store::{Closed, Field, Item, Refused, Seen, Store},
};
use foldhash::{HashMap, HashSet};
use std::{
    any::Any,
    collections::{BTreeSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

/// An analysis of a host, as `Host::add` or `Host::index` gives it. A host's methods panic on one
/// another host gave that it does not hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AnalysisId(u16);

impl AnalysisId {
    fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// One execution of an analysis: its forward run, or its run in a window chain. Each run of a host
/// takes a generation no other run has had; nothing from a run replaced or retired is admitted
/// afterwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RunId {
    pub analysis: AnalysisId,
    pub generation: u64,
}

/// A request within a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestId {
    pub run: RunId,
    pub seq: u64,
}

/// A wire observation. A window holds its ports' observations in exact order on the analysis's
/// timeline; observations of different ports at one tick are adjacent, in no order a decoder may
/// rely on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Observed {
    /// Port `port`'s level just before the window's first tick, before anything at that tick;
    /// None where it is not known. Each port's comes first in the window, whether or not the
    /// source read from before it.
    Start { port: u8, level: Option<bool> },
    /// Port `port` changed to `level` at `at`.
    Edge { at: Tick, port: u8, level: bool },
    /// Port `port`'s level is known from `at`: its channel starts, or a gap ends there.
    Known { at: Tick, port: u8, level: bool },
    /// Port `port`'s level is not known from `at`: a gap starts, or its channel ends there.
    Unknown { at: Tick, port: u8 },
}

impl Observed {
    /// Where it lies; None for a window's start levels.
    pub fn at(&self) -> Option<Tick> {
        match *self {
            Observed::Start { .. } => None,
            Observed::Edge { at, .. }
            | Observed::Known { at, .. }
            | Observed::Unknown { at, .. } => Some(at),
        }
    }
}

/// The observations in `from..upto`. `end` is set where the recording ends inside the window, or
/// before it: the host makes an end before `from` the window's start, since that is where the
/// input of a run that starts there ends.
///
/// `events` has each port's start first, and then what lies at each tick in turn. The edges at one
/// tick come port by port, the lowest first, each port's in the order it made them. For a decoder on
/// [`contract`](crate::contract) the host makes edges of them in that order, each taking changes
/// until a line would change twice.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Window {
    pub from: Tick,
    pub upto: Tick,
    pub events: Vec<Observed>,
    pub end: Option<Tick>,
}

impl Window {
    /// An empty window over `from..upto`.
    pub fn new(from: Tick, upto: Tick) -> Self {
        Self {
            from,
            upto,
            events: vec![],
            end: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Request {
    Window { from: Tick, upto: Tick },
}

#[non_exhaustive]
pub struct Reply {
    pub id: RequestId,
    pub window: Window,
}

impl Reply {
    pub fn new(id: RequestId, window: Window) -> Self {
        Self { id, window }
    }
}

/// Where a wire analysis's input comes from. The host calls it outside the decoder's turn.
pub trait Source: Send {
    /// The observations in `from..upto`, or up to where a live recording is settled, at most
    /// `most` ticks of them besides each port's start: past that, the window ends at the next
    /// tick with observations, holding at least one tick's. None where `cancel` stopped the read:
    /// the source is left as it was.
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        cancel: &AtomicBool,
    ) -> Result<Option<Window>, SourceError>;

    /// What the source reads, its recording and channels, which checkpoints are keyed by: a
    /// checkpoint restores only onto a source whose binding is equal to its own.
    fn binding(&self) -> Binding;

    /// Which of the decoder's ports it has a channel for, one entry for each port the definition
    /// declares.
    fn ports(&self) -> Vec<bool>;

    /// A second source over the same input, reading on its own, for a window re-derived beside
    /// the forward pass. None where it cannot be had.
    fn fork(&self) -> Option<Box<dyn Source>> {
        None
    }

    /// How long one of its ticks is, where it knows: what converts a time-valued setting to
    /// ticks, for this analysis and every one stacked on it.
    fn tick(&self) -> Option<TickLength> {
        None
    }
}

/// Why a source could not read a window: the recording's error, kept whole, which `source()`
/// gives.
#[derive(Clone, Debug, thiserror::Error)]
#[error("a source could not read its window")]
pub struct SourceError(#[source] Arc<dyn std::error::Error + Send + Sync>);

impl SourceError {
    pub fn new(e: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self(Arc::new(e))
    }

    /// The error the source met.
    pub fn inner(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
        &*self.0
    }
}

/// What a source reads, as words, which a checkpoint's key holds and compares whole. Two sources
/// reading different input must give different words, so a part whose length varies needs its
/// length or a separator before what follows it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Binding(Arc<[u64]>);

impl Binding {
    pub fn new(words: impl IntoIterator<Item = u64>) -> Self {
        Self(words.into_iter().collect())
    }

    pub fn words(&self) -> &[u64] {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mode {
    /// Every operation on a subscribed item, as its batch commits.
    Pieces,
    /// The item's fields, links and sequence lengths, once it closes. No elements.
    Completed,
}

/// An upstream input's names resolved against its upstream's schema.
#[derive(Clone, Debug)]
struct Resolution {
    kinds: Vec<KindId>,
    mode: Mode,
    sequences: Vec<(KindId, SeqId)>,
    /// The fields it reads of each kind it names fields of, one bit for each field.
    fields: Vec<(KindId, u32)>,
    /// Whether it receives who drives each spanned field: a decoder before contract 1.2.
    drivers: bool,
}

impl Resolution {
    /// Whether it reads field `field` of kind `kind`: every field of a kind it names none of.
    fn reads(&self, kind: KindId, field: crate::FieldId) -> bool {
        (self.fields.iter())
            .find(|(k, _)| *k == kind)
            .is_none_or(|&(_, bits)| field.0 < 32 && bits >> field.0 & 1 == 1)
    }

    /// Item `c` as this input receives it: only the fields it reads, and without drivers where it
    /// takes none.
    fn shape(&self, mut c: Completed) -> Completed {
        if !self.fields.is_empty() {
            c.fields.retain(|f| self.reads(c.id.kind, f.field));
        }
        if !self.drivers {
            c.fields.iter_mut().for_each(|f| f.driver = None);
        }
        c
    }

    /// What a decoder on `contract` that declares `decl` reads of `up`'s items: each field and
    /// sequence by its place in `decl`.
    fn reads_of(&self, decl: &crate::UpstreamDecl, up: &crate::Schema) -> Vec<Reads> {
        let reads = |&id: &KindId| {
            let kind = up.kind(id)?;
            let place = |n: &Name| kind.fields.iter().position(|f| f.name == *n);
            let named = decl.fields.iter().find(|(k, _)| *k == kind.name);
            let fields: Vec<usize> = match named {
                Some((_, names)) => names.iter().filter_map(place).collect(),
                None => (0..kind.fields.len()).collect(),
            };
            let seq = |n: &Name| {
                let k = kind.sequences.iter().position(|q| q.name == *n)?;
                Some(SeqId(k as u16))
            };
            Some(Reads {
                kind: id,
                fields: fields.iter().map(|&f| crate::FieldId(f as u16)).collect(),
                seqs: decl.sequences.iter().map(seq).collect(),
                follows: self.mode == Mode::Pieces,
            })
        };
        self.kinds.iter().filter_map(reads).collect()
    }

    /// The subscription to analysis `up`, as a checkpoint's key holds it. A kind's index never
    /// reaches `u64::MAX`, which ends the kinds.
    fn binding(&self, up: usize) -> Binding {
        let words = (self.kinds.iter().map(|k| u64::from(k.0)))
            .chain([u64::MAX, self.mode as u64, up as u64])
            .chain((self.sequences.iter()).map(|(k, s)| u64::from(k.0) << 16 | u64::from(s.0)));
        Binding::new(words)
    }
}

/// An item as a completed input receives it.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Completed {
    pub id: Id,
    pub parent: Option<Id>,
    pub start: Tick,
    pub end: Tick,
    pub status: Status,
    pub cut: Option<Cut>,
    pub fields: Vec<Field>,
    pub links: Vec<(crate::LinkId, Ref)>,
    pub lengths: Vec<(SeqId, u32)>,
}

impl Completed {
    pub fn field(&self, f: crate::FieldId) -> Option<&Field> {
        self.fields.iter().find(|x| x.field == f)
    }

    pub fn length(&self, s: SeqId) -> u32 {
        self.lengths
            .iter()
            .find(|(n, _)| *n == s)
            .map_or(0, |l| l.1)
    }
}

/// One operation of an upstream batch. Every analysis it is delivered to shares the chunk of the
/// batch that holds it, `PIECE_CHUNK` operations at most.
#[derive(Clone, Debug)]
pub struct Piece {
    ops: Arc<[Op]>,
    index: usize,
}

impl Piece {
    pub fn op(&self) -> &Op {
        &self.ops[self.index]
    }
}

/// `ops` in chunks of `PIECE_CHUNK`, in order, each split off the end so each split copies one.
fn chunked(mut ops: Vec<Op>) -> Vec<Arc<[Op]>> {
    if ops.len() <= PIECE_CHUNK {
        return vec![Arc::from(ops)];
    }
    let mut chunks = Vec::with_capacity(ops.len().div_ceil(PIECE_CHUNK));
    while ops.len() > PIECE_CHUNK {
        let last = (ops.len() - 1) / PIECE_CHUNK * PIECE_CHUNK;
        chunks.push(Arc::<[Op]>::from(ops.split_off(last)));
    }
    chunks.push(Arc::from(ops));
    chunks.reverse();
    chunks
}

/// `op` as an input that takes no drivers receives it.
fn without_driver(mut op: Op) -> Op {
    if let Op::Set { driver, .. } = &mut op {
        *driver = None;
    }
    op
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Delivery {
    Piece {
        from: RunId,
        batch: u64,
        piece: Piece,
    },
    Item {
        from: RunId,
        batch: u64,
        item: Box<Completed>,
    },
    /// The upstream run's frontiers after a batch: no new item starts before `start`, and nothing
    /// before `settled` changes.
    Frontier {
        from: RunId,
        start: Tick,
        settled: Tick,
    },
    /// The upstream run's input was lost over `span`, at this place among its output.
    #[non_exhaustive]
    Lost {
        from: RunId,
        batch: u64,
        span: Span,
        unfinished: Option<Tick>,
    },
    /// The upstream run has finished: everything it emitted has been delivered.
    #[non_exhaustive]
    End {
        from: RunId,
        end: Tick,
        unfinished: Option<Tick>,
    },
}

impl Delivery {
    pub fn from(&self) -> RunId {
        match self {
            Delivery::Piece { from, .. }
            | Delivery::Item { from, .. }
            | Delivery::Frontier { from, .. }
            | Delivery::Lost { from, .. }
            | Delivery::End { from, .. } => *from,
        }
    }

    fn source_mut(&mut self) -> &mut RunId {
        match self {
            Delivery::Piece { from, .. }
            | Delivery::Item { from, .. }
            | Delivery::Frontier { from, .. }
            | Delivery::Lost { from, .. }
            | Delivery::End { from, .. } => from,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Pause {
    /// Waiting for a reply or a delivery.
    Input,
    /// More to do with input already held; call again.
    Work,
    /// Done: the decoder called `Exchange::finish`.
    Finished,
}

/// One turn's view of the host: the reply that is ready, deliveries, and the batch being written.
pub struct Exchange<'a> {
    pub run: RunId,
    pub out: Out,
    reply: Option<Window>,
    taken: Option<(Tick, u64)>,
    inbox: &'a mut VecDeque<Delivery>,
    budget: usize,
    request: Option<Request>,
    twice: bool,
    /// Whether the decoder asked for a delivery after the budget ran out.
    exhausted: bool,
    end: Option<Tick>,
    frontier: Option<Tick>,
    upstream: Option<Tick>,
    lost: Vec<(usize, Span)>,
    received: Vec<Span>,
    unfinished: Vec<(usize, Tick)>,
    final_start: Option<Tick>,
    interrupt: &'a AtomicBool,
}

impl Exchange<'_> {
    /// Whether the host asks the turn to stop. The decoder returns at its next safe point with
    /// what it has emitted, after at least one unit of progress, and carries on next turn.
    pub fn interrupted(&self) -> bool {
        self.interrupt.load(Relaxed)
    }

    /// The reply to the decoder's last request, once. Taking it moves the run's input frontier to
    /// the window's end.
    pub fn reply(&mut self) -> Option<Window> {
        let w = self.reply.take()?;
        self.taken = Some((w.upto, w.events.len() as u64));
        Some(w)
    }

    /// Asks for input. A run has at most one request outstanding, and a turn makes at most one:
    /// the host refuses the turn that makes a second.
    pub fn request(&mut self, r: Request) {
        if self.request.is_some() {
            self.twice = true;
        }
        self.request = Some(r);
    }

    /// The next delivery, while this turn's budget lasts.
    pub fn receive(&mut self) -> Option<Delivery> {
        if self.budget == 0 {
            self.exhausted = !self.inbox.is_empty();
            return None;
        }
        let d = self.inbox.pop_front()?;
        self.budget -= 1;
        match d {
            Delivery::Frontier { start, .. } => self.upstream = Some(start),
            Delivery::Lost { span, .. } => self.received.push(span),
            _ => {}
        }
        Some(d)
    }

    /// The decoder's input was lost from `from` to `to`, after the ops emitted so far this turn.
    /// Subscribers receive it at that place. A loss received this turn must be declared again
    /// this turn, over the same stretch.
    pub fn lost(&mut self, from: Tick, to: Tick) {
        self.lost_with(from, to, None);
    }

    /// As `lost`, also giving the start of input the decoder holds but hasn't decoded, such as a
    /// request the loss cuts part-way. The host refuses a turn whose start is after `from`
    /// ([`Refusal::UnfinishedPastBoundary`]).
    pub fn lost_with(&mut self, from: Tick, to: Tick, unfinished: Option<Tick>) {
        if let Some(t) = unfinished {
            self.unfinished.push((self.lost.len(), t));
        }
        self.lost.push((
            self.out.ops.len(),
            Span {
                start: from,
                end: to,
            },
        ));
    }

    /// The run's start frontier: no item, field span or element this run emits from now on starts
    /// before `t`. It may not pass the input the decoder has taken: its window's end, or the
    /// upstream start frontier it has received.
    pub fn frontier(&mut self, t: Tick) {
        self.frontier = Some(t);
    }

    /// Whether deliveries remain after the budget ran out.
    pub fn more(&self) -> bool {
        !self.inbox.is_empty()
    }

    /// The decoder's input has ended at `end` and it has emitted everything.
    pub fn finish(&mut self, end: Tick) {
        self.finish_with(end, None);
    }

    /// As `finish`, also giving the start of input the decoder holds but hasn't decoded, such as a
    /// request the end cuts part-way. The host refuses a turn whose start is after `end`
    /// ([`Refusal::UnfinishedPastBoundary`]).
    pub fn finish_with(&mut self, end: Tick, unfinished: Option<Tick>) {
        self.final_start = unfinished;
        self.end = Some(end);
    }
}

/// A decoder that takes turns. One on [`contract`](crate::contract) doesn't: `contract::run` makes
/// what a host runs of it.
pub trait Decoder: Send + Any {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause;

    /// A copy of the decoder's state for a checkpoint, between turns. Optional: a decoder that
    /// cannot be copied is replayed instead.
    fn save(&self) -> Option<Box<dyn Decoder>> {
        None
    }

    /// About how many bytes of state the decoder holds outside itself, which a checkpoint keeper
    /// counts against its budget.
    fn heap_bytes(&self) -> usize {
        0
    }

    /// Appends its state's bytes to `out`, between turns, for its definition's `Restorer` to make
    /// a decoder from (contract 1.1). False where it writes none, having appended nothing: it
    /// writes no state, as its definition's state version 0 says, or can't at this point. The
    /// bytes hold what its input so far left it, never its binding's settings, and one state has
    /// one spelling: restoring them and writing again gives the same bytes.
    fn write_state(&self, _out: &mut Vec<u8>) -> bool {
        false
    }
}

/// Makes a decoder from the bytes another of the same definition wrote (`Decoder::write_state`),
/// with the settings and ports its analysis is bound with, which the bytes don't hold. Its first
/// turn comes with no reply and no delivery, whatever the decoder that wrote them was waiting for.
/// The bytes are untrusted, as a file is: any that make no state are a `StateError`, never a
/// panic, and it allocates no more than they can hold.
pub type Restorer =
    Box<dyn Fn(&Bound, &[u8]) -> Result<Box<dyn Decoder>, StateError> + Send + Sync>;

/// Why bytes made no decoder's state, as the decoder says.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the state doesn't restore: {0}")]
pub struct StateError(Name);

impl StateError {
    pub fn new(why: impl Into<Name>) -> Self {
        Self(why.into())
    }
}

/// Stands in for a decoder whose turn is under way. The host never runs it: `begin_turn` refuses
/// a second turn while one is out.
struct Taken;

impl Decoder for Taken {
    fn turn(&mut self, _: &mut Exchange<'_>) -> Pause {
        Pause::Input
    }
}

/// A decoder's turn taken out of the host, so it can run apart from it, as on a worker: the
/// decoder, its ready reply and queued deliveries, and once run, what it produced. `Host::end_turn`
/// admits it, or refuses it whole if the run was replaced meanwhile.
pub struct Turn {
    a: usize,
    run: RunId,
    decoder: Box<dyn Decoder>,
    reply: Option<Window>,
    inbox: VecDeque<Delivery>,
    budget: usize,
    /// Room for the ops it produces, as many as the run's last batch held.
    ops_hint: usize,
    interrupt: Arc<AtomicBool>,
    /// The run's `started` and `fresh` before the turn, which a turn handed back unrun restores.
    started: bool,
    fresh: bool,
    done: Option<Done>,
}

struct Done {
    pause: Pause,
    /// Deliveries remain that the budget kept from the decoder.
    more: bool,
    /// The reply the decoder did not take, which waits for its next turn.
    reply: Option<Window>,
    out: Out,
    taken: Option<(Tick, u64)>,
    request: Option<Request>,
    twice: bool,
    end: Option<Tick>,
    frontier: Option<Tick>,
    upstream: Option<Tick>,
    lost: Vec<(usize, Span)>,
    received: Vec<Span>,
    unfinished: Vec<(usize, Tick)>,
    final_start: Option<Tick>,
}

impl Turn {
    /// Runs the decoder's turn, once: a second call does nothing.
    pub fn run(&mut self) {
        if self.done.is_some() {
            return;
        }
        let mut ex = Exchange {
            run: self.run,
            out: Out {
                ops: Vec::new(),
                hint: self.ops_hint,
            },
            reply: self.reply.take(),
            taken: None,
            inbox: &mut self.inbox,
            budget: self.budget,
            request: None,
            twice: false,
            exhausted: false,
            end: None,
            frontier: None,
            upstream: None,
            lost: vec![],
            received: vec![],
            unfinished: vec![],
            final_start: None,
            interrupt: &self.interrupt,
        };
        let pause = self.decoder.turn(&mut ex);
        let more = ex.exhausted && ex.more();
        let Exchange {
            run: _,
            out,
            reply,
            taken,
            inbox: _,
            budget: _,
            request,
            twice,
            exhausted: _,
            end,
            frontier,
            upstream,
            lost,
            received,
            unfinished,
            final_start,
            interrupt: _,
        } = ex;
        self.done = Some(Done {
            pause,
            more,
            reply,
            out,
            taken,
            request,
            twice,
            end,
            frontier,
            upstream,
            lost,
            received,
            unfinished,
            final_start,
        });
    }

    /// How many ops the turn emitted.
    pub fn emitted(&self) -> usize {
        self.done.as_ref().map_or(0, |d| d.out.ops.len())
    }
}

/// An item's semantic id as text, as a citation names it: its analysis, its kind's name as
/// `schema` declares it and its anchor, and its discriminator after a dot where it has one.
pub fn citation(analysis: &str, schema: &crate::Schema, id: &Id) -> String {
    let kind = schema.kind(id.kind).map_or("?", |k| &k.name);
    match id.disc {
        0 => format!("{analysis}/{kind}/{}", id.anchor),
        d => format!("{analysis}/{kind}/{}.{d}", id.anchor),
    }
}

/// Makes a decoder for a run, with the settings and ports its analysis was bound with. `local` is
/// where a run starts without earlier context; None starts it at the recording's beginning.
pub type Factory = Box<dyn Fn(&Bound, Option<Tick>) -> Box<dyn Decoder> + Send + Sync>;

/// What an analysis was bound with: each setting's value, checked against its definition, and
/// which of its ports have a channel. A decoder reading its own settings by their index gets the
/// type it declared, so None means it asked for another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bound {
    settings: Vec<Held>,
    ports: Vec<bool>,
    input: InputId,
    tick: Option<TickLength>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Held {
    Flag(bool),
    Int(i64),
    Choice(usize),
    List(Vec<i64>),
    /// A time, in ticks.
    Ticks(i64),
    /// A decimal, in 10^-places units of its declaration.
    Decimal(i64),
}

impl Bound {
    /// Binds `given` to `def`'s settings by name, each one left out at its default; a time in
    /// ticks `tick` long.
    pub(crate) fn new(
        def: &Definition,
        given: &[(&str, Setting)],
        ports: Vec<bool>,
        input: InputId,
        tick: Option<TickLength>,
    ) -> Result<Self, BindError> {
        for (k, (n, _)) in given.iter().enumerate() {
            let Some(d) = def.settings.iter().find(|d| d.name == *n) else {
                return Err(BindError::UnknownSetting(Name::Owned((*n).to_owned())));
            };
            if !d.applies_to(input) {
                return Err(BindError::NotForInput(d.name.clone()));
            }
            if given[..k].iter().any(|(m, _)| m == n) {
                return Err(BindError::SettingTwice(Name::Owned((*n).to_owned())));
            }
        }
        let mut settings = Vec::with_capacity(def.settings.len());
        for d in &def.settings {
            let value = given.iter().find(|(n, _)| d.name == *n).map(|(_, v)| v);
            let held = match (&d.ty, value) {
                (&SettingType::Flag { default }, None) => Some(Held::Flag(default)),
                (&SettingType::Int { default, .. }, None) => Some(Held::Int(default)),
                (&SettingType::Choice { default, .. }, None) => Some(Held::Choice(default)),
                (SettingType::List { default, .. }, None) => Some(Held::List(default.clone())),
                (&SettingType::Time { default }, None) => Some(ticks(&d.name, default, tick)?),
                (SettingType::Flag { .. }, Some(&Setting::Flag(f))) => Some(Held::Flag(f)),
                (&SettingType::Int { min, max, .. }, Some(&Setting::Int(i))) => {
                    (min..=max).contains(&i).then_some(Held::Int(i))
                }
                (SettingType::Choice { names, .. }, Some(Setting::Name(n))) => {
                    names.iter().position(|c| c == n).map(Held::Choice)
                }
                (
                    &SettingType::List {
                        min, max, at_most, ..
                    },
                    Some(Setting::List(v)),
                ) => (v.len() <= at_most && v.iter().all(|x| (min..=max).contains(x)))
                    .then(|| Held::List(v.clone())),
                (SettingType::Time { .. }, Some(&Setting::Time(t))) => {
                    Some(ticks(&d.name, t, tick)?)
                }
                (SettingType::Time { .. }, Some(Setting::Name(n))) => match Time::parse(n) {
                    Some(t) => Some(ticks(&d.name, t, tick)?),
                    None => None,
                },
                (&SettingType::Decimal { default, .. }, None) => Some(Held::Decimal(default)),
                (
                    &SettingType::Decimal {
                        places, min, max, ..
                    },
                    Some(v),
                ) => {
                    let decimal = match *v {
                        Setting::Int(i) => Decimal::new(i, 0),
                        Setting::Decimal(d) => Some(d),
                        _ => None,
                    };
                    let units = match decimal {
                        Some(x) if x.places() > places => {
                            return Err(BindError::SettingPlaces(d.name.clone(), places));
                        }
                        Some(x) => x.at(places),
                        None => None,
                    };
                    units.filter(|u| (min..=max).contains(u)).map(Held::Decimal)
                }
                _ => None,
            };
            settings.push(held.ok_or_else(|| BindError::SettingValue(d.name.clone()))?);
        }
        Ok(Self {
            settings,
            ports,
            input,
            tick,
        })
    }

    /// The input the binding picked.
    pub fn input(&self) -> InputId {
        self.input
    }

    pub fn flag(&self, s: SettingId) -> Option<bool> {
        match self.settings.get(usize::from(s.0))? {
            &Held::Flag(f) => Some(f),
            _ => None,
        }
    }

    pub fn int(&self, s: SettingId) -> Option<i64> {
        match self.settings.get(usize::from(s.0))? {
            &Held::Int(i) => Some(i),
            _ => None,
        }
    }

    /// The index of the name setting `s` holds, in its declaration's names.
    pub fn choice(&self, s: SettingId) -> Option<usize> {
        match self.settings.get(usize::from(s.0))? {
            &Held::Choice(c) => Some(c),
            _ => None,
        }
    }

    /// The whole numbers list setting `s` holds.
    pub fn list(&self, s: SettingId) -> Option<&[i64]> {
        match self.settings.get(usize::from(s.0))? {
            Held::List(l) => Some(l),
            _ => None,
        }
    }

    /// The time setting `s` holds, in the nearest whole number of the timeline's ticks.
    pub fn time(&self, s: SettingId) -> Option<i64> {
        match self.settings.get(usize::from(s.0))? {
            &Held::Ticks(t) => Some(t),
            _ => None,
        }
    }

    /// The decimal setting `s` holds, in 10^-places units of its declaration's places: 0.5 with 2
    /// places is 50.
    pub fn decimal(&self, s: SettingId) -> Option<i64> {
        match self.settings.get(usize::from(s.0))? {
            &Held::Decimal(d) => Some(d),
            _ => None,
        }
    }

    /// How long one tick of the analysis's timeline is, where its wire source says: a stacked
    /// analysis's is its chain's wire analysis's.
    pub fn tick(&self) -> Option<TickLength> {
        self.tick
    }

    /// Whether port `p` has a channel. A stacked analysis has none.
    pub fn port(&self, p: u8) -> bool {
        self.ports.get(usize::from(p)).copied().unwrap_or(false)
    }
}

/// Output a run submits after a turn.
#[non_exhaustive]
pub struct Batch {
    pub run: RunId,
    pub seq: u64,
    pub ops: Vec<Op>,
    pub frontier: Option<Tick>,
    /// Lost input, each after the ops before its index.
    pub lost: Vec<(usize, Span)>,
}

impl Batch {
    /// Ops with no frontier and no lost input.
    pub fn new(run: RunId, seq: u64, ops: Vec<Op>) -> Self {
        Self {
            run,
            seq,
            ops,
            frontier: None,
            lost: vec![],
        }
    }
}

/// Why the host did not admit something.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Refusal {
    /// A batch or turn from a run that is no longer current.
    #[error("run {got:?} is no longer current: {current:?} is")]
    StaleRun { got: RunId, current: RunId },
    #[error("batch {got}, where {expected} was next")]
    BatchOrder { expected: u64, got: u64 },
    #[error("op {op}: {why}")]
    Schema { op: usize, why: Mismatch },
    #[error("op {op}: {why}")]
    Lifecycle { op: usize, why: Refused },
    /// A reply that does not answer the current run's outstanding request.
    #[error("reply {got:?} answers no outstanding request")]
    StaleReply {
        got: RequestId,
        outstanding: Option<RequestId>,
    },
    /// A delivery from an upstream run the downstream run is not bound to.
    #[error("delivery from {from:?}, not the bound {bound:?}")]
    StaleDelivery { from: RunId, bound: Option<RunId> },
    /// A run finished with items still open.
    #[error("run {run:?} finished with {open} items open")]
    LeftOpen { run: RunId, open: usize },
    /// A request while one is outstanding.
    #[error("a request while {outstanding:?} is outstanding")]
    RequestOutstanding { outstanding: RequestId },
    /// A turn that made two requests.
    #[error("run {0:?} made two requests in one turn")]
    RequestTwice(RunId),
    /// A turn that returned `Pause::Finished` without saying where its input ended.
    #[error("run {0:?} returned Finished without finishing")]
    FinishedWithoutEnd(RunId),
    /// A turn that returned `Pause::Input`, waiting, with the reply it was offered untaken.
    #[error("run {0:?} waits for input with its reply untaken")]
    ReplyLeft(RunId),
    /// A turn begun while the run's last is still out.
    #[error("run {0:?} has a turn under way")]
    TurnUnderWay(RunId),
    /// A turn begun of a decoder on `contract`: the host runs it as it steps.
    #[error("run {0:?} takes no turns")]
    TakesNoTurns(RunId),
    /// A start frontier moving back.
    #[error("the start frontier moves back from {was} to {got}")]
    FrontierBack { was: Tick, got: Tick },
    /// A start frontier past the input the run has taken.
    #[error("the start frontier {got} is past the input taken, {input}")]
    FrontierAhead { got: Tick, input: Tick },
    /// An item, field span or element starting before the run's start frontier.
    #[error("op {op} starts at {at}, before the start frontier {frontier}")]
    LateStart { op: usize, at: Tick, frontier: Tick },
    /// An item whose id's anchor is before its start: retiring closed ids by the start frontier
    /// relies on every anchor being at or after its item's start.
    #[error("op {op}: an anchor before its item's start")]
    AnchorBeforeStart { op: usize },
    /// More closed ids held than the host allows: a run whose start frontier does not move on.
    #[error("{held} closed ids held, past the host's {at_most}")]
    TooManyRecent { held: usize, at_most: usize },
    /// More losses held unsettled than the host allows: a run whose frontiers do not move on.
    #[error("{held} losses held unsettled, past the host's {at_most}")]
    TooManyLost { held: usize, at_most: usize },
    /// More operations and losses in one batch than the host allows.
    #[error("{got} operations and losses in a batch, past the host's {at_most}")]
    TooManyOps { got: usize, at_most: usize },
    /// Lost input that is empty, out of the batch's op order, or not after the run's last.
    #[error("lost input {got:?}, out of order after {was}")]
    LossOrder { was: Tick, got: Span },
    /// Lost input past what the run has taken: its window's end, or the loss it was delivered.
    #[error("lost input to {got}, past the input taken, {input}")]
    LossAhead { got: Tick, input: Tick },
    /// A turn that received a loss and did not declare it again.
    #[error("run {run:?} received lost input {span:?} and did not declare it")]
    LossNotDeclared { run: RunId, span: Span },
    /// A source's read failed; the request stays outstanding.
    #[error("run {run:?}'s read failed: {why}")]
    Read { run: RunId, why: String },
    /// A turn that gave an unfinished start after its loss's first tick, or after the end it
    /// finished at (`Exchange::lost_with`, `Exchange::finish_with`).
    #[error("unfinished input starts after its boundary")]
    UnfinishedPastBoundary,
}

/// Why a checkpoint cannot be taken or restored.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CheckpointError {
    /// A decoder in the cut cannot copy its state.
    #[error("{0} cannot copy its state")]
    Unsupported(Name),
    /// A cut must start at an analysis that reads the wire, so that nothing outside it feeds it.
    #[error("{0} does not read the wire")]
    NotARoot(Name),
    /// The checkpoint was taken of other analyses than this host holds.
    #[error("the checkpoint names an analysis this host does not hold")]
    Foreign,
    /// The analyses it was taken of are not the ones this host now holds there: another decoder,
    /// version or stacking.
    #[error("the checkpoint was taken of other decoders than this host now holds")]
    Incompatible,
    /// A decoder's state wouldn't be read back: it says why, and which field that is.
    #[error("{analysis}: {why}")]
    State { analysis: Name, why: String },
    /// A window chain needs a second source over the wire analysis's input.
    #[error("{0}'s source cannot be forked for a window")]
    CannotFork(Name),
    /// A checkpoint kept as data breaks a rule the host holds it to, or a decoder refuses its
    /// state.
    #[error("the checkpoint doesn't restore: {0}")]
    Broken(String),
    /// A checkpoint kept as data is taken where everything stacked on the wire analysis has taken
    /// what was delivered to it.
    #[error("{0} has deliveries waiting")]
    NotQuiet(Name),
}

/// A window chain `derive` made: a run of its wire analysis and of each analysis stacked on it,
/// sharing one run generation. `Host::window_run` reads its runs until `Host::retire`, and none
/// after, so a handle kept past its chain reads nothing rather than another window's items.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId {
    root: AnalysisId,
    generation: u64,
}

impl WindowId {
    /// The wire analysis it was derived from.
    pub fn root(self) -> AnalysisId {
        self.root
    }
}

/// A window chain derived beside the forward pass, and the input consumed at the checkpoint it
/// was restored from, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Derived {
    pub window: WindowId,
    pub restored: Option<Tick>,
    /// Started locally at the window's start, ahead of the forward pass: its decoders begin
    /// without context, which their unknowns say. Derive it again once the pass is past it.
    pub provisional: bool,
}

/// One run's state in a checkpoint.
struct Snapshot {
    analysis: usize,
    taken: RunId,
    decoder: Box<dyn Decoder>,
    store: Store,
    inbox: VecDeque<Delivery>,
    assembling: HashMap<Id, Completed>,
    recent: BTreeSet<(Tick, Id)>,
    local: Option<Tick>,
    frontier: Tick,
    settled: Tick,
    input: Tick,
    consumed: Tick,
    observed: u64,
    finished: Option<Tick>,
    lost: Vec<Span>,
    lost_end: Tick,
    lost_total: u64,
    lost_input: Tick,
    seen: Seen,
    stopped: Option<StoppedAt>,
    left_open: Vec<LeftOpen>,
    left_open_total: u64,
}

/// A checkpoint of a wire analysis and every analysis stacked on it, taken between turns, so that
/// each stacked state matches exactly the upstream output delivered to it.
#[non_exhaustive]
pub struct Checkpoint {
    pub runs: Vec<RunId>,
    /// How far the wire analysis had taken its input, and how many observations that was.
    pub consumed: Tick,
    pub observed: u64,
    /// Each analysis in it, upstream first: its name, decoder, decoder version, what it reads and
    /// its decoder's settings. A restore requires the host to hold the same there.
    chain: Vec<Link>,
    snaps: Vec<Snapshot>,
}

impl Checkpoint {
    /// About how many bytes it holds: decoder states, stores and queued deliveries. An estimate
    /// for a budget, not an exact figure.
    pub fn bytes(&self) -> usize {
        use std::mem::size_of;
        (self.snaps.iter())
            .map(|s| {
                size_of::<Snapshot>()
                    + std::mem::size_of_val(&*s.decoder)
                    + s.decoder.heap_bytes()
                    + s.store.bytes()
                    + s.inbox.len() * size_of::<Delivery>()
                    + s.assembling.len() * (size_of::<(Id, Completed)>() + 256)
                    + s.recent.len() * 2 * size_of::<(Tick, Id)>()
                    + s.lost.capacity() * size_of::<Span>()
            })
            .sum()
    }
}

/// One analysis of a checkpoint's chain, as its key holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Link {
    name: Name,
    decoder: Name,
    version: u32,
    binding: Binding,
    bound: Bound,
}

/// How a host keeps checkpoints of a wire analysis and everything stacked on it as its input
/// advances: one each time it has taken `every` more ticks, or sooner where `events` is set,
/// each time it has taken that many more observations, at most `budget` bytes of them. Replay
/// costs about the same per observation, so spacing by observations makes every replay about
/// the same work where the input's density varies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Keeping {
    pub every: Tick,
    pub events: Option<u64>,
    pub budget: usize,
}

impl Keeping {
    pub fn new(every: Tick, budget: usize) -> Self {
        Self {
            every,
            events: None,
            budget,
        }
    }

    pub fn with_events(mut self, events: u64) -> Self {
        self.events = Some(events);
        self
    }
}

/// The checkpoints kept for one wire analysis, by input consumed.
struct Keeper {
    root: AnalysisId,
    keeping: Keeping,
    next: Tick,
    next_events: u64,
    held: Vec<(Checkpoint, usize)>,
    bytes: usize,
}

impl Keeper {
    /// Drops checkpoints until the rest fit the budget. Each time the one dropped is the one
    /// whose loss leaves the shortest stretch between its neighbours to replay, in observations
    /// where `events` is set and in ticks otherwise; the first and the latest stay while there
    /// are others.
    fn fit(&mut self) {
        let stretch = |a: &Checkpoint, b: &Checkpoint| match self.keeping.events {
            Some(_) => b.observed.saturating_sub(a.observed),
            None => b.consumed.saturating_sub(a.consumed).unsigned_abs(),
        };
        while self.bytes > self.keeping.budget && !self.held.is_empty() {
            let n = self.held.len();
            let at = if n <= 2 {
                0
            } else {
                (1..n - 1)
                    .min_by_key(|&k| stretch(&self.held[k - 1].0, &self.held[k + 1].0))
                    .unwrap_or(0)
            };
            let (_, b) = self.held.remove(at);
            self.bytes -= b;
        }
    }
}

/// What a seek restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Seek {
    /// The checkpoint that had taken its input to here.
    Restored(Tick),
    /// No checkpoint at or before the tick: the chain starts again where its forward run did.
    FromStart,
}

/// The checkpoints a host keeps for one wire analysis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Kept {
    pub count: usize,
    pub bytes: usize,
    /// The input consumed at the first and the latest, and the longest stretch between two
    /// neighbours, in ticks and in observations.
    pub first: Option<Tick>,
    pub latest: Option<Tick>,
    pub widest: Tick,
    pub widest_observed: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BindError {
    #[error("decoder {decoder} targets contract {wants}; this host runs {runs}")]
    Contract {
        decoder: Name,
        wants: Contract,
        runs: Contract,
    },
    #[error("{0}")]
    Schema(SchemaError),
    #[error("an analysis named {0} is already added")]
    DuplicateAnalysis(Name),
    #[error("more analyses than a run id numbers")]
    TooManyAnalyses,
    #[error("more wire ports than a window numbers")]
    TooManyPorts,
    /// More wire ports than a decoder on `contract` reads (`contract::LINES_AT_MOST`).
    #[error("{0} wire ports, more than a decoder reads")]
    TooManyLines(usize),
    /// A decoder of the wire was given another analysis to read, or a stacked one the wire.
    #[error("the decoder doesn't read what its definition says it does")]
    WrongInput,
    /// A decoder on `contract` stacks only on another that is.
    #[error("{0} takes turns, which the decoder can't be stacked on")]
    OnTurns(Name),
    #[error("no analysis {0:?} to stack on")]
    NoAnalysis(AnalysisId),
    #[error("it takes no wire input")]
    NoWireInput,
    #[error("no input takes {upstream}, an analysis of {definition}")]
    NotAnInput { upstream: Name, definition: Name },
    #[error("{upstream} has no kind {kind}")]
    UnknownKind { upstream: Name, kind: Name },
    #[error("no subscribed kind has a sequence {0}")]
    UnknownSequence(Name),
    #[error("{upstream}'s kind {kind} has no field {field}")]
    UnknownField {
        upstream: Name,
        kind: Name,
        field: Name,
    },
    /// A completed input cannot carry sequences: they have no bound.
    #[error("a completed input cannot carry sequence {0}")]
    SequenceInCompleted(Name),
    #[error("the decoder declares no setting {0}")]
    UnknownSetting(Name),
    #[error("setting {0} does not apply to the input bound")]
    NotForInput(Name),
    #[error("setting {0} is given twice")]
    SettingTwice(Name),
    #[error("setting {0} does not take that value")]
    SettingValue(Name),
    #[error("setting {0} takes a number with at most {1} decimal places")]
    SettingPlaces(Name, u8),
    #[error("the source has {given} ports; the decoder declares {declared}")]
    Ports { declared: usize, given: usize },
    #[error("port {0} needs a channel")]
    Unbound(Name),
    /// An optional port a kind measures, left out.
    #[error("kind {kind} measures port {port}, which the binding gives no channel")]
    Unmeasured { kind: Name, port: Name },
    /// A time setting other than zero, where the source does not say how long a tick is.
    #[error("setting {0} is a time, and the source does not say how long its ticks are")]
    NoTick(Name),
}

/// Time `t` as setting `name` holds it, in ticks `tick` long: zero needs no tick length.
fn ticks(name: &Name, t: Time, tick: Option<TickLength>) -> Result<Held, BindError> {
    if t == Time::ZERO {
        return Ok(Held::Ticks(0));
    }
    let tick = tick.ok_or_else(|| BindError::NoTick(name.clone()))?;
    t.ticks(tick)
        .map(Held::Ticks)
        .ok_or_else(|| BindError::SettingValue(name.clone()))
}

/// One line of the host's record, for tests and the trace.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum LogEntry {
    Admitted {
        order: u64,
        run: RunId,
        batch: u64,
        ops: Vec<(char, Id)>,
    },
    Delivered {
        order: u64,
        to: RunId,
        from: RunId,
        what: (char, Option<Id>),
    },
    Request {
        order: u64,
        id: RequestId,
        request: Request,
    },
    Replaced {
        order: u64,
        old: RunId,
        new: RunId,
    },
    Refused {
        order: u64,
        why: Refusal,
    },
}

#[non_exhaustive]
pub enum InputSpec {
    Wire {
        source: Box<dyn Source>,
        local: Option<Tick>,
    },
    /// Another analysis's output, read through the definition's input that takes it
    /// (`Definition::upstream_input`).
    Upstream(AnalysisId),
}

enum Input {
    Wire(Box<dyn Source>),
    Upstream { index: usize, sub: Resolution },
}

/// Reads `w` on, where it holds fewer than `most` observations, until it holds about that many or
/// reaches `far`.
fn fill(source: &mut dyn Source, w: &mut Window, far: Tick, most: usize, interrupt: &AtomicBool) {
    let seen = |e: &Observed| !matches!(e, Observed::Start { .. });
    let have = w.events.iter().filter(|e| seen(e)).take(most).count();
    if have >= most || far <= w.upto || w.end.is_some() {
        return;
    }
    match source.window(w.upto, far, most - have, interrupt) {
        Ok(Some(on)) => {
            w.events.extend(on.events.into_iter().filter(seen));
            w.upto = on.end.map_or(on.upto, |e| e.saturating_add(1));
            w.end = on.end;
        }
        // The window stands as it was asked for. A read that fails does so again for the
        // decoder's next request.
        Ok(None) => interrupt.store(false, Relaxed),
        Err(_) => {}
    }
}

/// The most operations of its batch a piece keeps alive: fan-out shares a batch in chunks this
/// long.
pub const PIECE_CHUNK: usize = 256;

/// What a host allows and keeps. Each bound refuses rather than grows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct HostOptions {
    /// Deliveries one turn may take; at least one, whatever this says.
    pub turn_deliveries: usize,
    /// The most a stacked analysis's inbox holds before its upstream waits. A queued piece keeps
    /// at most `PIECE_CHUNK` operations of its batch alive.
    pub inbox_at_most: usize,
    /// The host's record, off where None, else the most entries it keeps, the oldest dropped.
    pub log: Option<usize>,
    /// The most closed ids a run holds to refuse a repeated open, and the most losses it holds
    /// unsettled; past either, its batch is refused.
    pub recent_at_most: usize,
    /// The largest open-item bound a schema may declare.
    pub open_at_most: usize,
    /// The turns window chains take in a row, while the forward chain also has work, before the
    /// forward chain takes one: windows come first, and the forward pass still moves.
    pub window_turns: usize,
    /// The most ticks with observations one read gives a decoder, whatever window it asked for:
    /// the source ends the window early where they stop.
    pub window_ticks: usize,
    /// The observations a window is filled to: one with fewer reads on past what its decoder asked
    /// for, so a slow line takes few turns and a silent one a single turn, however long. A window
    /// chain's reads on no further than one window past the chain's end. 0, the default, reads what
    /// was asked for alone: where a decode record's checkpoints go depends on it.
    pub window_fill: usize,
    /// The most operations and losses one batch holds: each is a delivery to every analysis
    /// stacked on it.
    pub batch_ops: usize,
}

impl Default for HostOptions {
    fn default() -> Self {
        Self {
            turn_deliveries: 512,
            inbox_at_most: 4096,
            log: None,
            recent_at_most: 1 << 16,
            open_at_most: 1 << 16,
            window_turns: 4,
            window_ticks: 1 << 17,
            window_fill: 0,
            batch_ops: 1 << 20,
        }
    }
}

impl HostOptions {
    /// The defaults, with windows filled: for a host that decodes for a reader.
    pub fn filling() -> Self {
        Self {
            window_fill: 256,
            ..Self::default()
        }
    }
}

mod carried;
#[cfg(feature = "record")]
mod data;
mod lines;
mod turns;

pub use carried::{LeftOpen, Makes, StopReason, StoppedAt, edges, frames, items};

use crate::contract::{self, run::Reads};
use carried::{Carried, Hand};
#[cfg(feature = "record")]
pub(crate) use data::item_data;

struct Run {
    provisional: bool,
    id: RunId,
    local: Option<Tick>,
    decoder: Box<dyn Decoder>,
    /// Whether the decoder is out for a turn.
    out: bool,
    store: Store,
    next_batch: u64,
    next_request: u64,
    outstanding: Option<(RequestId, Request)>,
    ready: Option<Window>,
    inbox: VecDeque<Delivery>,
    bound: Option<RunId>,
    /// Items being assembled for completed subscribers: fields, links and sequence lengths.
    assembling: HashMap<Id, Completed>,
    started: bool,
    /// The decoder has more to do with input it holds or was kept from by its budget.
    more: bool,
    /// Input arrived since the decoder's last turn: a reply or a delivery.
    fresh: bool,
    finished: Option<Tick>,
    /// The host refused one of its turns, so it runs no more.
    refused: bool,
    /// Its decoder is on `contract`: the host calls it, and it takes no turns.
    on_contract: bool,
    /// Where it stopped, of a decoder on `contract` or stacked on one.
    stopped: Option<StoppedAt>,
    /// What its decoder left open where its input ended: the first of them, and how many.
    left_open: Vec<LeftOpen>,
    left_open_total: u64,
    /// Held where it stands (`Host::hold`): it takes no turns.
    held: bool,
    consumed: Tick,
    /// How many observations its decoder has taken from the wire.
    observed: u64,
    /// The start frontier this run declared last, and the settlement frontier derived from it.
    frontier: Tick,
    settled: Tick,
    /// For a stacked run, the upstream start frontier its decoder has received.
    input: Tick,
    /// Closed ids whose anchors are not yet behind the start frontier: a repeated open of one is
    /// refused here, and every older one would start too late to repeat.
    recent: BTreeSet<(Tick, Id)>,
    /// As `recent`, of a decoder on `contract`, the ids of items still open among them.
    seen: Seen,
    peak_recent: usize,
    /// How many ops its last batch held: room its next turn's output starts with.
    ops_hint: usize,
    /// The input lost, as declared, adjacent stretches joined: those not yet settled or meeting a
    /// kept span. `lost_end` is where the last ends, and `lost_total` counts every one.
    lost: Vec<Span>,
    lost_end: Tick,
    lost_total: u64,
    /// For a stacked run, the end of the last loss delivered.
    lost_input: Tick,
    /// Raised to stop the run's read or turn in progress; the host lowers it once acted on.
    interrupt: Arc<AtomicBool>,
}

struct Slot {
    name: Name,
    def: Arc<Definition>,
    resolved: Resolved,
    input: Input,
    /// What a decoder on `contract` reads of its upstream's items.
    reads: Arc<[Reads]>,
    factory: Arc<Factory>,
    /// What makes its decoder from a state's bytes, for a checkpoint kept as data.
    restorer: Option<Arc<Restorer>>,
    keep: Vec<Span>,
    downstream: Vec<usize>,
    /// What it reads, and what it was bound with, as checkpoints are keyed by them.
    binding: Binding,
    bound: Bound,
    /// The forward run, and its runs in live window chains.
    run: Run,
    windows: Vec<Run>,
    /// Whether its forward runs record each item as it closes (`Host::tally`).
    tally: bool,
    /// Whether its forward runs hand each item over whole as it closes (`Host::hand_over`), and
    /// the kinds they hand over, by kind, where not all (`Host::hand_over_summaries`).
    hand_over: bool,
    hand_kinds: Option<Vec<bool>>,
}

/// A live window chain's fork of its wire analysis's source.
struct Chain {
    id: WindowId,
    source: Box<dyn Source>,
    window: Span,
    /// The analyses it runs, by slot.
    slots: Vec<usize>,
}

/// One run of an analysis, as `Host::window_run` finds it.
pub struct RunView<'a> {
    host: &'a Host,
    slot: usize,
    run: &'a Run,
}

impl<'a> RunView<'a> {
    pub fn id(&self) -> RunId {
        self.run.id
    }

    pub fn store(&self) -> &'a Store {
        &self.run.store
    }

    /// How far its decoder has taken its wire input.
    pub fn consumed(&self) -> Tick {
        self.run.consumed
    }

    pub fn finished(&self) -> Option<Tick> {
        self.run.finished
    }

    /// No item it emits from now on starts before this.
    pub fn start_frontier(&self) -> Tick {
        self.run.frontier
    }

    /// Nothing it has emitted before this will change.
    pub fn settled(&self) -> Tick {
        self.run.settled
    }

    /// The stretches it has declared its input lost over that are not yet settled or meet a kept
    /// span, adjacent ones joined.
    pub fn lost(&self) -> &'a [Span] {
        &self.run.lost
    }

    /// The flag that stops its read or turn in progress.
    pub fn interrupt(&self) -> Arc<AtomicBool> {
        self.run.interrupt.clone()
    }

    /// Where the host stopped it, and why (`Host::stopped`).
    pub fn stopped(&self) -> Option<&'a StoppedAt> {
        self.run.stopped.as_ref()
    }

    /// Whether it has something to do and room downstream to put it, and, in a window chain,
    /// the window has not settled yet.
    pub fn runnable(&self) -> bool {
        self.host.runnable_run(self.slot, self.run) && !self.host.window_done(self.run.id)
    }

    /// Whether the runs stacked on it have nothing waiting.
    pub fn quiet_below(&self) -> bool {
        self.host.quiet_below_run(self.slot, self.run.id)
    }
}

/// What a host has done so far, for reports and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Stats {
    /// Batches admitted.
    pub admitted: u64,
    /// Deliveries queued for stacked analyses.
    pub delivered: u64,
    /// Replies, batches and deliveries refused as from a run replaced or retired.
    pub stale: u64,
    /// The most deliveries one inbox held.
    pub peak_inbox: usize,
    /// The most operations a batch admitted held.
    pub peak_batch: usize,
    /// Reads an interrupt stopped.
    pub cancelled_reads: u64,
    /// Log entries dropped past its bound.
    pub log_dropped: u64,
}

/// Analyses, their runs and the schedule between them. Every method that takes an `AnalysisId`
/// panics where the id is not one of this host's.
pub struct Host {
    options: HostOptions,
    analyses: Vec<Slot>,
    io: VecDeque<(usize, RequestId, Request)>,
    log: VecDeque<LogEntry>,
    order: u64,
    stats: Stats,
    keepers: Vec<Keeper>,
    chains: Vec<Chain>,
    /// Window turns taken in a row while the forward chain waited.
    window_streak: usize,
    /// The last run generation taken. Every run takes the next, so no two runs share an id, a
    /// forward run and a window run of one analysis included.
    generation: u64,
    /// The ids a batch under admission closes: empty between batches, as each admitted batch
    /// drains it, and kept for its room.
    closing: HashSet<Id>,
    /// Batches of decoders on `contract`, between uses, for their room.
    batches: Vec<contract::Batch>,
}

impl Default for Host {
    fn default() -> Self {
        Self::new(HostOptions::default())
    }
}

impl Host {
    pub fn new(options: HostOptions) -> Self {
        Self {
            options,
            analyses: vec![],
            io: VecDeque::new(),
            log: VecDeque::new(),
            order: 0,
            stats: Stats::default(),
            keepers: vec![],
            chains: vec![],
            window_streak: 0,
            generation: 0,
            closing: HashSet::default(),
            batches: vec![],
        }
    }

    /// A run generation no run has had.
    fn fresh(&mut self) -> u64 {
        self.generation = self.generation.saturating_add(1);
        self.generation
    }

    /// Run `id`, while it is current: its analysis's forward run or one of its window runs.
    fn run_of(&self, id: RunId) -> Option<&Run> {
        let an = self.analyses.get(id.analysis.index())?;
        std::iter::once(&an.run)
            .chain(&an.windows)
            .find(|r| r.id == id)
    }

    fn run_of_mut(&mut self, id: RunId) -> Option<&mut Run> {
        let an = self.analyses.get_mut(id.analysis.index())?;
        std::iter::once(&mut an.run)
            .chain(&mut an.windows)
            .find(|r| r.id == id)
    }

    /// How far run `id`'s chain has taken its wire input: its wire analysis's run of the same
    /// chain, forward or window.
    fn chain_consumed(&self, id: RunId) -> Tick {
        let an = &self.analyses[self.root_of(id.analysis.index())];
        let forward = self.analyses[id.analysis.index()].run.id == id;
        std::iter::once(&an.run)
            .chain(&an.windows)
            .find(|r| match forward {
                true => r.id == an.run.id,
                false => r.id.generation == id.generation,
            })
            .map_or(Tick::MIN, |r| r.consumed)
    }

    /// The wire analysis under analysis `a`, by slot.
    fn root_of(&self, mut a: usize) -> usize {
        while let Input::Upstream { index, .. } = &self.analyses[a].input {
            a = *index;
        }
        a
    }

    /// Analysis `d`'s run bound to upstream run `up`.
    fn bound_to(&self, d: usize, up: RunId) -> Option<&Run> {
        let an = &self.analyses[d];
        std::iter::once(&an.run)
            .chain(&an.windows)
            .find(|r| r.bound == Some(up))
    }

    pub fn options(&self) -> HostOptions {
        self.options
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    fn note(&mut self, entry: impl FnOnce(u64) -> LogEntry) {
        self.order += 1;
        let Some(most) = self.options.log else {
            return;
        };
        if most == 0 {
            self.stats.log_dropped += 1;
            return;
        }
        if self.log.len() >= most {
            self.log.pop_front();
            self.stats.log_dropped += 1;
        }
        self.log.push_back(entry(self.order));
    }

    fn refuse(&mut self, why: Refusal) -> Refusal {
        if matches!(
            why,
            Refusal::StaleRun { .. } | Refusal::StaleReply { .. } | Refusal::StaleDelivery { .. }
        ) {
            self.stats.stale += 1;
        }
        let w = why.clone();
        self.note(|order| LogEntry::Refused { order, why: w });
        why
    }

    /// Adds analysis `name` after those it reads from, and creates its first run, which starts on
    /// the next step. `settings` gives its decoder's settings by name, each one left out at its
    /// default, and `keep` is where the run's store retains whole items. A decoder that targets a
    /// contract this host does not run is refused here, as is a setting it does not take or a
    /// required port with no channel. Stacked on a chain that has run, or has checkpoints or
    /// window chains, it decodes the chain again, as `rebind` does: its upstream's output so far
    /// would not reach it.
    pub fn add(
        &mut self,
        name: Name,
        def: Arc<Definition>,
        input: InputSpec,
        factory: Factory,
        settings: &[(&str, Setting)],
        keep: Vec<Span>,
    ) -> Result<AnalysisId, BindError> {
        if !CONTRACT.runs(def.contract) {
            return Err(BindError::Contract {
                decoder: def.name.clone(),
                wants: def.contract,
                runs: CONTRACT,
            });
        }
        if def.ports.len() > usize::from(u8::MAX) + 1 {
            return Err(BindError::TooManyPorts);
        }
        def.check().map_err(BindError::Schema)?;
        if self.analyses.iter().any(|a| a.name == name) {
            return Err(BindError::DuplicateAnalysis(name));
        }
        let index = self.analyses.len();
        let analysis = u16::try_from(index).map_err(|_| BindError::TooManyAnalyses)?;
        let (input, local, bound, resolved, binding, ports, picked, tick) = match input {
            InputSpec::Wire { source, local } => {
                let picked = def.wire_input().ok_or(BindError::NoWireInput)?;
                let r = def
                    .schema
                    .resolve(None, self.options.open_at_most)
                    .map_err(BindError::Schema)?;
                let ports = source.ports();
                if ports.len() != def.ports.len() {
                    return Err(BindError::Ports {
                        declared: def.ports.len(),
                        given: ports.len(),
                    });
                }
                let unbound = (def.ports.iter().zip(&ports)).find(|&(p, &b)| !b && !p.optional);
                if let Some((p, _)) = unbound {
                    return Err(BindError::Unbound(p.name.clone()));
                }
                for k in &def.schema.kinds {
                    let Some(m) = &k.measure else {
                        continue;
                    };
                    if !(def.ports.iter().zip(&ports)).any(|(p, &b)| b && p.name == m.port) {
                        return Err(BindError::Unmeasured {
                            kind: k.name.clone(),
                            port: m.port.clone(),
                        });
                    }
                }
                let binding = source.binding();
                let tick = source.tick();
                (
                    Input::Wire(source),
                    local,
                    None,
                    r,
                    binding,
                    ports,
                    picked,
                    tick,
                )
            }
            InputSpec::Upstream(upstream) => {
                let up = upstream.index();
                let ua = (self.analyses.get(up)).ok_or(BindError::NoAnalysis(upstream))?;
                let (picked, sub) =
                    def.upstream_input(&ua.def.name)
                        .ok_or_else(|| BindError::NotAnInput {
                            upstream: ua.name.clone(),
                            definition: ua.def.name.clone(),
                        })?;
                let us = &ua.def.schema;
                let r = def
                    .schema
                    .resolve(Some(us), self.options.open_at_most)
                    .map_err(BindError::Schema)?;
                let mut kinds = vec![];
                for k in &sub.kinds {
                    kinds.push(us.kind_id(k).ok_or_else(|| BindError::UnknownKind {
                        upstream: ua.name.clone(),
                        kind: k.clone(),
                    })?);
                }
                let mut sequences = vec![];
                for s in &sub.sequences {
                    if sub.mode == Mode::Completed {
                        return Err(BindError::SequenceInCompleted(s.clone()));
                    }
                    let before = sequences.len();
                    for &k in &kinds {
                        let decl = us.kind(k).map(|d| &d.sequences);
                        if let Some(q) = decl.and_then(|q| q.iter().position(|q| q.name == *s)) {
                            sequences.push((k, SeqId(q as u16)));
                        }
                    }
                    if sequences.len() == before {
                        return Err(BindError::UnknownSequence(s.clone()));
                    }
                }
                let mut fields = vec![];
                for (k, names) in &sub.fields {
                    let unknown = || BindError::UnknownKind {
                        upstream: ua.name.clone(),
                        kind: k.clone(),
                    };
                    let id = us.kind_id(k).ok_or_else(unknown)?;
                    let decl = us.kind(id).ok_or_else(unknown)?;
                    let mut bits = 0u32;
                    for n in names {
                        // A kind declares at most `MAX_FIELDS`, 32: a bit for each.
                        let f = (decl.fields.iter().position(|d| d.name == *n))
                            .filter(|&f| f < 32)
                            .ok_or_else(|| BindError::UnknownField {
                                upstream: ua.name.clone(),
                                kind: k.clone(),
                                field: n.clone(),
                            })?;
                        bits |= 1 << f;
                    }
                    fields.push((id, bits));
                }
                let sub = Resolution {
                    kinds,
                    mode: sub.mode,
                    sequences,
                    fields,
                    drivers: def.takes_drivers(),
                };
                // A stacked kind measures a port of the wire analysis at its chain's root.
                let root = &self.analyses[self.root_of(up)];
                for k in &def.schema.kinds {
                    let Some(m) = &k.measure else {
                        continue;
                    };
                    let port = root.def.ports.iter().position(|p| p.name == m.port);
                    if !port.is_some_and(|p| p < 256 && root.bound.port(p as u8)) {
                        return Err(BindError::Unmeasured {
                            kind: k.name.clone(),
                            port: m.port.clone(),
                        });
                    }
                }
                let (local, bound) = (ua.run.local, Some(ua.run.id));
                let binding = sub.binding(up);
                let tick = ua.bound.tick();
                (
                    Input::Upstream { index: up, sub },
                    local,
                    bound,
                    r,
                    binding,
                    vec![],
                    picked,
                    tick,
                )
            }
        };
        let with = Bound::new(&def, settings, ports, picked, tick)?;
        let decoder = factory(&with, local);
        let mut reads = vec![];
        if let Some(carried) = Carried::of(&*decoder) {
            reads = match (&carried.hand, &input) {
                (Hand::Wire(_), Input::Wire(_)) if def.ports.len() <= contract::LINES_AT_MOST => {
                    vec![]
                }
                (Hand::Wire(_), Input::Wire(_)) => {
                    return Err(BindError::TooManyLines(def.ports.len()));
                }
                (Hand::Items(_), Input::Upstream { index, sub }) => {
                    let up = &self.analyses[*index];
                    if !up.run.on_contract {
                        return Err(BindError::OnTurns(up.name.clone()));
                    }
                    let decl = def.upstream_input(&up.def.name);
                    decl.map_or_else(Vec::new, |(_, decl)| sub.reads_of(decl, &up.def.schema))
                }
                _ => return Err(BindError::WrongInput),
            };
        }
        // Only once nothing can refuse it, so that a refused binding leaves its upstream as it was.
        if let Input::Upstream { index: up, .. } = input {
            self.analyses[up].downstream.push(index);
        }
        let id = RunId {
            analysis: AnalysisId(analysis),
            generation: self.fresh(),
        };
        let run = Run::new(id, local, decoder, Store::with_keep(keep.clone()), bound);
        self.analyses.push(Slot {
            name,
            def,
            resolved,
            input,
            reads: reads.into(),
            factory: Arc::new(factory),
            restorer: None,
            keep,
            downstream: vec![],
            binding,
            bound: with,
            run,
            windows: vec![],
            tally: false,
            hand_over: false,
            hand_kinds: None,
        });
        // A run stacked on one under way would miss what it emitted already.
        if let Input::Upstream { index: up, .. } = &self.analyses[index].input {
            let root = self.root_of(*up);
            let kept = (self.keepers.iter()).any(|k| k.root.index() == root && !k.held.is_empty());
            let windows = self.chains.iter().any(|c| c.id.root.index() == root);
            if self.analyses[root].run.started || kept || windows {
                self.restart(root);
            }
        }
        Ok(AnalysisId(analysis))
    }

    /// Gives analysis `a` what makes its decoder from a state's bytes, so a checkpoint kept as
    /// data restores its chain.
    pub fn set_restorer(&mut self, a: AnalysisId, restorer: Restorer) {
        self.analyses[a.index()].restorer = Some(Arc::new(restorer));
    }

    pub fn index(&self, name: &str) -> Option<AnalysisId> {
        let a = self.analyses.iter().position(|a| a.name == name)?;
        Some(AnalysisId(u16::try_from(a).ok()?))
    }

    pub fn name(&self, a: AnalysisId) -> &str {
        let a = a.index();
        &self.analyses[a].name
    }

    pub fn definition(&self, a: AnalysisId) -> &Definition {
        let a = a.index();
        &self.analyses[a].def
    }

    /// Item `id` of analysis `a` as a citation names it (`citation`).
    pub fn id_text(&self, a: AnalysisId, id: &Id) -> String {
        let an = &self.analyses[a.index()];
        citation(&an.name, &an.def.schema, id)
    }

    pub fn run_id(&self, a: AnalysisId) -> RunId {
        let a = a.index();
        self.analyses[a].run.id
    }

    pub fn bound(&self, a: AnalysisId) -> Option<RunId> {
        let a = a.index();
        self.analyses[a].run.bound
    }

    /// What analysis `a` is bound with: its settings' values, its ports and the input it took.
    pub fn settings(&self, a: AnalysisId) -> &Bound {
        &self.analyses[a.index()].bound
    }

    pub fn store(&self, a: AnalysisId) -> &Store {
        let a = a.index();
        &self.analyses[a].run.store
    }

    /// How many observations the run's decoder has taken from the wire.
    pub fn observed(&self, a: AnalysisId) -> u64 {
        self.analyses[a.index()].run.observed
    }

    /// How far the run's decoder has taken its wire input.
    pub fn consumed(&self, a: AnalysisId) -> Tick {
        let a = a.index();
        self.analyses[a].run.consumed
    }

    pub fn finished(&self, a: AnalysisId) -> Option<Tick> {
        let a = a.index();
        self.analyses[a].run.finished
    }

    /// Whether the analyses stacked on `a` have nothing waiting.
    pub fn quiet_below(&self, a: AnalysisId) -> bool {
        let a = a.index();
        self.quiet_below_run(a, self.analyses[a].run.id)
    }

    /// Whether the runs stacked on run `id` of analysis `a` have nothing waiting.
    fn quiet_below_run(&self, a: usize, id: RunId) -> bool {
        let mut stack: Vec<(usize, RunId)> = (self.analyses[a].downstream.iter())
            .map(|&d| (d, id))
            .collect();
        while let Some((d, up)) = stack.pop() {
            let Some(r) = self.bound_to(d, up) else {
                continue;
            };
            if !r.inbox.is_empty() || r.more {
                return false;
            }
            stack.extend(self.analyses[d].downstream.iter().map(|&e| (e, r.id)));
        }
        true
    }

    /// Analysis `a`'s run in window chain `w`: None once the chain is retired, or where `a` is not
    /// in it.
    pub fn window_run(&self, w: WindowId, a: AnalysisId) -> Option<RunView<'_>> {
        let slot = a.index();
        let an = self.analyses.get(slot)?;
        let run = an
            .windows
            .iter()
            .find(|r| r.id.generation == w.generation)?;
        Some(RunView {
            host: self,
            slot,
            run,
        })
    }

    /// The host's record, oldest first, where `HostOptions::log` keeps one.
    pub fn log(&self) -> impl Iterator<Item = &LogEntry> {
        self.log.iter()
    }

    /// No item analysis `a`'s run emits from now on starts before this.
    pub fn start_frontier(&self, a: AnalysisId) -> Tick {
        let a = a.index();
        self.analyses[a].run.frontier
    }

    /// Nothing analysis `a`'s run has emitted before this will change: the view's decoded
    /// coverage.
    pub fn settled(&self, a: AnalysisId) -> Tick {
        let a = a.index();
        self.analyses[a].run.settled
    }

    /// The most closed ids the run has held to refuse a repeated open.
    pub fn peak_recent(&self, a: AnalysisId) -> usize {
        let a = a.index();
        self.analyses[a].run.peak_recent
    }

    /// The flag that stops analysis `a`'s current run's read or turn in progress: another thread
    /// raises it, and the host lowers it once acted on.
    pub fn interrupt(&self, a: AnalysisId) -> Arc<AtomicBool> {
        let a = a.index();
        self.analyses[a].run.interrupt.clone()
    }

    /// The stretches analysis `a`'s run has declared its input lost over that are not yet settled
    /// or meet a kept span, adjacent ones joined.
    pub fn lost(&self, a: AnalysisId) -> &[Span] {
        let a = a.index();
        &self.analyses[a].run.lost
    }

    /// How many losses analysis `a`'s run has declared.
    pub fn lost_total(&self, a: AnalysisId) -> u64 {
        let a = a.index();
        self.analyses[a].run.lost_total
    }

    pub fn outstanding(&self, a: AnalysisId) -> Option<RequestId> {
        let a = a.index();
        self.analyses[a].run.outstanding.map(|o| o.0)
    }

    /// Admits a batch whole or refuses it whole: the run must be current and the batch next, every
    /// op must fit the schema, and the lifecycle must hold. Then fans it out downstream.
    pub fn submit(&mut self, b: Batch) -> Result<(), Refusal> {
        self.admit(b, &[]).map_err(|why| self.refuse(why))
    }

    fn admit(&mut self, b: Batch, unfinished: &[(usize, Tick)]) -> Result<(), Refusal> {
        let a = b.run.analysis.index();
        let recent_at_most = self.options.recent_at_most;
        let size = b.ops.len() + b.lost.len();
        if size > self.options.batch_ops {
            return Err(Refusal::TooManyOps {
                got: size,
                at_most: self.options.batch_ops,
            });
        }
        let Some(an) = self.analyses.get_mut(a) else {
            return Err(Refusal::StaleRun {
                got: b.run,
                current: b.run,
            });
        };
        let current = an.run.id;
        let Slot {
            def,
            resolved,
            input,
            run: forward,
            windows,
            ..
        } = an;
        let Some(run) = std::iter::once(forward)
            .chain(windows.iter_mut())
            .find(|r| r.id == b.run)
        else {
            return Err(Refusal::StaleRun {
                got: b.run,
                current,
            });
        };
        if b.seq != run.next_batch {
            return Err(Refusal::BatchOrder {
                expected: run.next_batch,
                got: b.seq,
            });
        }
        for (k, op) in b.ops.iter().enumerate() {
            if matches!(op, Op::Close { cut: Some(_), .. }) && !def.contract.states_cuts() {
                return Err(Refusal::Schema {
                    op: k,
                    why: Mismatch::Cut,
                });
            }
            def.schema
                .check(resolved, op)
                .map_err(|why| Refusal::Schema { op: k, why })?;
        }
        let wire = matches!(input, Input::Wire(_));
        let at_most = def.schema.open_at_most;
        if let Some(got) = b.frontier {
            if got < run.frontier {
                return Err(Refusal::FrontierBack {
                    was: run.frontier,
                    got,
                });
            }
            let input = if wire { run.consumed } else { run.input };
            if got > input {
                return Err(Refusal::FrontierAhead { got, input });
            }
        }
        let mut was = run.lost_end;
        let mut place = 0;
        for &(k, got) in &b.lost {
            if k < place || k > b.ops.len() || got.start >= got.end || got.start < was {
                return Err(Refusal::LossOrder { was, got });
            }
            let input = if wire { run.consumed } else { run.lost_input };
            if got.end > input {
                return Err(Refusal::LossAhead {
                    got: got.end,
                    input,
                });
            }
            (was, place) = (got.end, k);
        }
        let mut closing = std::mem::take(&mut self.closing);
        for (k, op) in b.ops.iter().enumerate() {
            let at = match op {
                Op::Open { id, start, .. } => {
                    if id.anchor < *start {
                        return Err(Refusal::AnchorBeforeStart { op: k });
                    }
                    if run.recent.contains(&(id.anchor, *id)) || closing.contains(id) {
                        return Err(Refusal::Lifecycle {
                            op: k,
                            why: Refused::Reopened,
                        });
                    }
                    Some(*start)
                }
                Op::Set { span, .. } => span.map(|s| s.start),
                Op::Extend { elements, .. } => elements.iter().map(|e| e.cell.start).min(),
                Op::Close { id, .. } => {
                    closing.insert(*id);
                    None
                }
                Op::Link { .. } => None,
            };
            if let Some(at) = at
                && at < run.frontier
            {
                return Err(Refusal::LateStart {
                    op: k,
                    at,
                    frontier: run.frontier,
                });
            }
        }
        let frontier = b.frontier.unwrap_or(run.frontier);
        let floor = (frontier, Id::new(KindId(0), Tick::MIN));
        let held = run.recent.range(floor..).count()
            + closing.iter().filter(|id| id.anchor >= frontier).count();
        if held > recent_at_most {
            return Err(Refusal::TooManyRecent {
                held,
                at_most: recent_at_most,
            });
        }
        // Losses are held until settled. Counted before the batch settles any, at most.
        let unsettled = (run.lost.iter().rev())
            .take_while(|l| l.end > run.settled)
            .count()
            + b.lost.len();
        if unsettled > recent_at_most {
            return Err(Refusal::TooManyLost {
                held: unsettled,
                at_most: recent_at_most,
            });
        }
        if run.store.fields_of.is_empty() {
            run.store.fields_of = (def.schema.kinds.iter())
                .map(|k| u8::try_from(k.fields.len()).unwrap_or(u8::MAX))
                .collect();
        }
        run.store
            .apply_batch(&b.ops, at_most)
            .map_err(|(op, why)| Refusal::Lifecycle { op, why })?;
        run.next_batch += 1;
        run.ops_hint = b.ops.len();
        for id in closing.drain() {
            run.recent.insert((id.anchor, id));
        }
        self.closing = closing;
        let before = (run.frontier, run.settled);
        if b.frontier.is_some() {
            run.frontier = frontier;
            run.recent = run.recent.split_off(&floor);
        }
        run.peak_recent = run.peak_recent.max(run.recent.len());
        for &(_, span) in &b.lost {
            run.lose(span);
        }
        run.settle();
        let after = (run.frontier, run.settled);
        let provisional = run.provisional;
        self.stats.admitted += 1;
        self.stats.peak_batch = self.stats.peak_batch.max(b.ops.len());
        if self.options.log.is_some() {
            let summary = b.ops.iter().map(|op| (op.letter(), *op.id())).collect();
            let (run, batch) = (b.run, b.seq);
            self.note(|order| LogEntry::Admitted {
                order,
                run,
                batch,
                ops: summary,
            });
        }
        let closed = self.fan_out(a, b.run, b.seq, b.ops, &b.lost, unfinished)?;
        self.tell_frontier(b.run, before, after, provisional, closed)
    }

    /// Tells the runs that take turns stacked on run `from` how far its frontiers moved, if they
    /// did. A `provisional` run's completed items move them too, where it gave one.
    fn tell_frontier(
        &mut self,
        from: RunId,
        before: (Tick, Tick),
        after: (Tick, Tick),
        provisional: bool,
        closed: bool,
    ) -> Result<(), Refusal> {
        if after != before || provisional && closed {
            for d in self.analyses[from.analysis.index()].downstream.clone() {
                if self.bound_to(d, from).is_some_and(|r| r.on_contract) {
                    continue;
                }
                // The pass replaces provisional items. Exact windows need the ends of
                // unrelated open items too, and forward settlement enters checkpoints.
                let settled = match &self.analyses[d].input {
                    Input::Upstream { sub, .. } if provisional && sub.mode == Mode::Completed => {
                        self.run_of(from)
                            .into_iter()
                            .flat_map(|r| r.assembling.values())
                            .filter(|item| sub.kinds.contains(&item.id.kind))
                            .fold(after.0, |t, item| t.min(item.start))
                    }
                    _ if after == before => continue,
                    _ => after.1,
                };
                self.deliver(
                    d,
                    Delivery::Frontier {
                        from,
                        start: after.0,
                        settled,
                    },
                )?;
            }
        }
        Ok(())
    }

    /// Hands the batch to the runs stacked on it. Returns whether a completed item was sent.
    fn fan_out(
        &mut self,
        a: usize,
        from: RunId,
        batch: u64,
        mut ops: Vec<Op>,
        lost: &[(usize, Span)],
        unfinished: &[(usize, Tick)],
    ) -> Result<bool, Refusal> {
        let subs: Vec<(usize, Resolution)> = self.analyses[a]
            .downstream
            .iter()
            .filter(|&&d| !self.bound_to(d, from).is_some_and(|r| r.on_contract))
            .filter_map(|&d| match &self.analyses[d].input {
                Input::Upstream { sub, .. } => Some((d, sub.clone())),
                Input::Wire(_) => None,
            })
            .collect();
        if subs.is_empty() {
            return Ok(false);
        }
        let assemble: HashSet<KindId> = subs
            .iter()
            .filter(|(_, s)| s.mode == Mode::Completed)
            .flat_map(|(_, s)| s.kinds.iter().copied())
            .collect();
        let pieces = |drivers: bool| {
            (subs.iter()).any(|(_, s)| s.mode == Mode::Pieces && s.drivers == drivers)
        };
        // An input of contract 1.2 receives no drivers. Where every input that reads the batch's
        // operations takes none, they leave the batch here; else those inputs read a copy.
        let driven = |op: &Op| {
            matches!(
                op,
                Op::Set {
                    driver: Some(_),
                    ..
                }
            )
        };
        let undriven = pieces(false) && ops.iter().any(driven);
        let assembled_drivers = (subs.iter()).any(|(_, s)| s.mode == Mode::Completed && s.drivers);
        let copy = undriven && (pieces(true) || assembled_drivers);
        let stripped: Vec<Arc<[Op]>> = match copy {
            true => chunked(ops.iter().cloned().map(without_driver).collect()),
            false => vec![],
        };
        if undriven && !copy {
            for op in &mut ops {
                if let Op::Set { driver, .. } = op {
                    *driver = None;
                }
            }
        }
        // Pieces share their batch in chunks, so a queued piece keeps only its chunk alive.
        let (owned, chunks) = match subs.iter().any(|(_, s)| s.mode == Mode::Pieces) {
            false => (ops, vec![]),
            true => (vec![], chunked(ops)),
        };
        let plain = (!owned.is_empty()).then_some((&owned[..], None, None));
        let slices = plain
            .into_iter()
            .chain((chunks.iter().enumerate()).map(|(k, c)| (&c[..], Some(c), stripped.get(k))));
        let def = self.analyses[a].def.clone();
        // Admitted a moment ago, so the run is current.
        let mut asm = (self.run_of_mut(from))
            .map(|r| std::mem::take(&mut r.assembling))
            .unwrap_or_default();
        let mut out = vec![];
        let mut losses = lost.iter().enumerate().peekable();
        let mut starts = unfinished.iter().peekable();
        let mut lose = |at: usize, out: &mut Vec<(usize, Delivery)>| {
            while let Some((i, &(_, span))) = losses.next_if(|(_, l)| l.0 == at) {
                let unfinished = starts.next_if(|s| s.0 == i).map(|s| s.1);
                for (d, _) in &subs {
                    out.push((
                        *d,
                        Delivery::Lost {
                            from,
                            batch,
                            span,
                            unfinished,
                        },
                    ));
                }
            }
        };
        let mut base = 0;
        for (slice, chunk, bare) in slices {
            for (index, op) in slice.iter().enumerate() {
                lose(base + index, &mut out);
                let id = *op.id();
                for (d, sub) in &subs {
                    if sub.mode != Mode::Pieces || !sub.kinds.contains(&id.kind) {
                        continue;
                    }
                    if let Op::Extend { seq, .. } = op
                        && !sub.sequences.contains(&(id.kind, *seq))
                    {
                        continue;
                    }
                    if let Op::Set { field, .. } = op
                        && !sub.reads(id.kind, *field)
                    {
                        continue;
                    }
                    let ops = match (sub.drivers, bare) {
                        (false, Some(bare)) => Some(bare),
                        _ => chunk,
                    };
                    if let Some(ops) = ops {
                        let piece = Piece {
                            ops: ops.clone(),
                            index,
                        };
                        out.push((*d, Delivery::Piece { from, batch, piece }));
                    }
                }
                if !assemble.contains(&id.kind) {
                    continue;
                }
                // The store admitted every op, so an item being assembled is open.
                match op {
                    Op::Open { id, parent, start } => {
                        asm.insert(
                            *id,
                            Completed {
                                id: *id,
                                parent: *parent,
                                start: *start,
                                end: *start,
                                status: Status::Complete,
                                cut: None,
                                fields: vec![],
                                links: vec![],
                                lengths: vec![],
                            },
                        );
                    }
                    Op::Set {
                        id,
                        field,
                        value,
                        span,
                        driver,
                    } => {
                        if let Some(c) = asm.get_mut(id) {
                            if c.fields.capacity() == 0
                                && let Some(k) = def.schema.kind(id.kind)
                            {
                                c.fields.reserve_exact(k.fields.len());
                            }
                            c.fields.push(Field {
                                field: *field,
                                value: value.clone(),
                                span: *span,
                                driver: *driver,
                            });
                        }
                    }
                    Op::Extend {
                        id, seq, elements, ..
                    } => {
                        if let Some(c) = asm.get_mut(id) {
                            let n = elements.len() as u32;
                            match c.lengths.iter_mut().find(|(s, _)| s == seq) {
                                Some((_, len)) => *len = len.saturating_add(n),
                                None => c.lengths.push((*seq, n)),
                            }
                        }
                    }
                    Op::Link { id, link, other } => {
                        if let Some(c) = asm.get_mut(id) {
                            c.links.push((*link, *other));
                        }
                    }
                    Op::Close {
                        id,
                        end,
                        status,
                        cut,
                    } => {
                        let Some(mut c) = asm.remove(id) else {
                            continue;
                        };
                        c.end = *end;
                        c.status = *status;
                        c.cut = *cut;
                        let mut to = (subs.iter()).filter(|(_, s)| {
                            s.mode == Mode::Completed && s.kinds.contains(&id.kind)
                        });
                        // The last subscriber takes the item itself.
                        if let Some(mut d) = to.next() {
                            for next in to {
                                let item = Box::new(d.1.shape(c.clone()));
                                out.push((d.0, Delivery::Item { from, batch, item }));
                                d = next;
                            }
                            out.push((
                                d.0,
                                Delivery::Item {
                                    from,
                                    batch,
                                    item: Box::new(d.1.shape(c)),
                                },
                            ));
                        }
                    }
                }
            }
            base += slice.len();
        }
        lose(base, &mut out);
        if let Some(r) = self.run_of_mut(from) {
            r.assembling = asm;
        }
        let mut closed = false;
        for (d, delivery) in out {
            closed |= matches!(delivery, Delivery::Item { .. });
            self.deliver(d, delivery)?;
        }
        Ok(closed)
    }

    /// Queues a delivery for analysis `to`'s run bound to the delivery's upstream run.
    fn deliver(&mut self, to: usize, d: Delivery) -> Result<(), Refusal> {
        let from = d.from();
        let an = &mut self.analyses[to];
        let Some(r) = std::iter::once(&mut an.run)
            .chain(&mut an.windows)
            .find(|r| r.bound == Some(from))
        else {
            let why = Refusal::StaleDelivery {
                from,
                bound: an.run.bound,
            };
            return Err(self.refuse(why));
        };
        let to_run = r.id;
        let what = match &d {
            Delivery::Piece { piece, .. } => (piece.op().letter(), Some(*piece.op().id())),
            Delivery::Item { item, .. } => ('I', Some(item.id)),
            Delivery::Frontier { .. } => ('F', None),
            Delivery::Lost { .. } => ('G', None),
            Delivery::End { .. } => ('E', None),
        };
        r.inbox.push_back(d);
        r.fresh = true;
        let depth = r.inbox.len();
        self.stats.peak_inbox = self.stats.peak_inbox.max(depth);
        self.stats.delivered += 1;
        if self.options.log.is_some() {
            self.note(|order| LogEntry::Delivered {
                order,
                to: to_run,
                from,
                what,
            });
        }
        Ok(())
    }

    /// Performs the next pending read against its source, outside any decoder's turn. A read for
    /// a run replaced meanwhile still happens: it was already under way. An interrupted read
    /// returns None and stays first in line, still outstanding; so does a failed one.
    pub fn take_io(&mut self) -> Result<Option<Reply>, Refusal> {
        let Some((a, id, req)) = self.io.pop_front() else {
            return Ok(None);
        };
        // A window run reads its chain's fork; the forward run, current or replaced, the source.
        let chain = (self.chains.iter()).position(|c| c.id.generation == id.run.generation);
        let interrupt = match chain {
            Some(_) => self.run_of(id.run).map(|r| r.interrupt.clone()),
            None => Some(self.analyses[a].run.interrupt.clone()),
        };
        let Request::Window { from, upto } = req;
        let far = match chain {
            // As far past its end as the decoder's own windows may take it, so an item that ends
            // just past it closes.
            Some(k) => (self.chains[k].window.end).saturating_add(upto.saturating_sub(from)),
            None => Tick::MAX,
        };
        let source = match (chain, &mut self.analyses[a].input) {
            (Some(k), _) => &mut self.chains[k].source,
            (None, Input::Wire(source)) => source,
            // Only wire analyses request.
            (None, Input::Upstream { .. }) => return Ok(None),
        };
        let Some(interrupt) = interrupt else {
            return Ok(None);
        };
        let most = self.options.window_ticks;
        match source.window(from, upto, most, &interrupt) {
            Ok(Some(mut window)) => {
                let fill_to = self.options.window_fill.min(most);
                fill(&mut **source, &mut window, far, fill_to, &interrupt);
                Ok(Some(Reply { id, window }))
            }
            Ok(None) => {
                interrupt.store(false, Relaxed);
                self.io.push_front((a, id, req));
                self.stats.cancelled_reads += 1;
                Ok(None)
            }
            Err(e) => {
                self.io.push_front((a, id, req));
                let why = format!("{e}: {}", e.inner());
                Err(self.refuse(Refusal::Read { run: id.run, why }))
            }
        }
    }

    /// Admits a reply if it answers the current run's outstanding request; it is consumed once.
    pub fn reply(&mut self, reply: Reply) -> Result<(), Refusal> {
        let outstanding = self.run_of(reply.id.run).and_then(|r| r.outstanding);
        match (outstanding, self.run_of_mut(reply.id.run)) {
            (Some((id, _)), Some(r)) if id == reply.id => {
                r.outstanding = None;
                let mut window = reply.window;
                // A decoder closes what it holds at the end, and nothing it holds starts before
                // the window, so an end before it would close items before they start.
                window.end = window.end.map(|e| e.max(window.from));
                r.ready = Some(window);
                r.fresh = true;
                Ok(())
            }
            _ => {
                let why = Refusal::StaleReply {
                    got: reply.id,
                    outstanding: outstanding.map(|o| o.0),
                };
                Err(self.refuse(why))
            }
        }
    }

    /// Runs one turn of analysis `a`'s forward decoder and admits what it produced.
    pub fn turn(&mut self, a: AnalysisId) -> Result<Pause, Refusal> {
        self.turn_run(self.analyses[a.index()].run.id)
    }

    fn turn_run(&mut self, id: RunId) -> Result<Pause, Refusal> {
        if self.run_of(id).is_some_and(|r| r.on_contract) {
            return self.read_on(id);
        }
        let mut t = self.begin_turn_run(id)?;
        t.run();
        self.end_turn(t)
    }

    /// Takes analysis `a`'s forward decoder out for a turn, with its ready reply and queued
    /// deliveries.
    pub fn begin_turn(&mut self, a: AnalysisId) -> Result<Turn, Refusal> {
        self.begin_turn_run(self.analyses[a.index()].run.id)
    }

    fn begin_turn_run(&mut self, id: RunId) -> Result<Turn, Refusal> {
        let a = id.analysis.index();
        let budget = self.options.turn_deliveries.max(1);
        let Some(r) = self.run_of_mut(id) else {
            let current = self.analyses[a].run.id;
            return Err(self.refuse(Refusal::StaleRun { got: id, current }));
        };
        if r.out {
            let why = Refusal::TurnUnderWay(r.id);
            return Err(self.refuse(why));
        }
        if r.on_contract {
            return Err(self.refuse(Refusal::TakesNoTurns(id)));
        }
        let (started, fresh) = (r.started, r.fresh);
        r.started = true;
        r.out = true;
        r.fresh = false;
        Ok(Turn {
            a,
            run: r.id,
            decoder: std::mem::replace(&mut r.decoder, Box::new(Taken)),
            reply: r.ready.take(),
            inbox: std::mem::take(&mut r.inbox),
            budget,
            ops_hint: r.ops_hint,
            interrupt: r.interrupt.clone(),
            started,
            fresh,
            done: None,
        })
    }

    /// Admits a turn that has run, if its run is still current: its output and frontier, its
    /// request, and its end. A turn from a run replaced meanwhile is refused whole. A run whose
    /// turn is refused runs no more: what it holds may be partly updated, and its next batch
    /// would be admitted over the hole.
    pub fn end_turn(&mut self, t: Turn) -> Result<Pause, Refusal> {
        let run = t.run;
        let ended = self.admit_turn(t);
        if ended.is_err()
            && let Some(r) = self.run_of_mut(run)
        {
            r.refused = true;
        }
        ended
    }

    fn admit_turn(&mut self, mut t: Turn) -> Result<Pause, Refusal> {
        let a = t.a;
        let current = self.analyses[a].run.id;
        let Some(r) = self.run_of_mut(t.run) else {
            let why = Refusal::StaleRun {
                got: t.run,
                current,
            };
            return Err(self.refuse(why));
        };
        r.decoder = t.decoder;
        r.out = false;
        // Deliveries the turn did not take come before any that arrived meanwhile.
        t.inbox.append(&mut r.inbox);
        r.inbox = t.inbox;
        r.interrupt.store(false, Relaxed);
        let Some(Done {
            pause,
            more,
            reply,
            out,
            taken,
            request,
            twice,
            end,
            frontier,
            upstream,
            lost,
            received,
            unfinished,
            final_start,
        }) = t.done.take()
        else {
            // A turn handed back without running leaves the run as it was, its reply back too.
            r.started = t.started;
            r.fresh |= t.fresh;
            r.ready = t.reply;
            return Ok(Pause::Input);
        };
        r.more = pause == Pause::Work || (pause == Pause::Input && more);
        // What arrived during the turn is new to the decoder. A reply it was offered and did not
        // take is not, and waits for a turn it runs for another reason.
        r.fresh |= r.ready.is_some();
        let left = reply.is_some();
        if left {
            r.ready = reply;
        }
        // A decoder may read earlier input again; what it has taken stays the furthest it has read.
        if let Some((t, n)) = taken {
            r.consumed = r.consumed.max(t);
            r.observed += n;
        }
        if let Some(u) = upstream {
            r.input = u;
        }
        if let Some(l) = received.last() {
            r.lost_input = l.end;
        }
        let (id, seq) = (r.id, r.next_batch);
        if twice {
            return Err(self.refuse(Refusal::RequestTwice(id)));
        }
        if unfinished.iter().any(|&(i, t)| t > lost[i].1.start)
            || final_start.zip(end).is_some_and(|(t, e)| t > e)
        {
            return Err(self.refuse(Refusal::UnfinishedPastBoundary));
        }
        if pause == Pause::Finished && end.is_none() {
            return Err(self.refuse(Refusal::FinishedWithoutEnd(id)));
        }
        if pause == Pause::Input && left && !more {
            return Err(self.refuse(Refusal::ReplyLeft(id)));
        }
        if let Some(&span) = received.iter().find(|s| !lost.iter().any(|l| l.1 == **s)) {
            return Err(self.refuse(Refusal::LossNotDeclared { run: id, span }));
        }
        // Refused before anything is admitted, so a refused turn leaves nothing.
        if request.is_some()
            && let Some((outstanding, _)) = r.outstanding
        {
            return Err(self.refuse(Refusal::RequestOutstanding { outstanding }));
        }
        if end.is_some() {
            let opens = (out.ops.iter()).filter(|op| matches!(op, Op::Open { .. }));
            let closes = (out.ops.iter()).filter(|op| matches!(op, Op::Close { .. }));
            let open = (r.store.open_count() + opens.count()).saturating_sub(closes.count());
            if open > 0 {
                return Err(self.refuse(Refusal::LeftOpen { run: id, open }));
            }
        }
        let moved = frontier.is_some_and(|f| f != r.frontier);
        // Passed before its batch, the store drops an item the batch closes inside the input its
        // chain has taken, unless kept, and holds one that ends past it for a checkpoint.
        // Finished, the run takes no more.
        let to = match end {
            Some(_) => Tick::MAX,
            None => self.chain_consumed(id),
        };
        if let Some(r) = self.run_of_mut(id) {
            r.store.pass(to);
        }
        if !out.ops.is_empty() || moved || !lost.is_empty() {
            self.admit(
                Batch {
                    run: id,
                    seq,
                    ops: out.ops,
                    frontier,
                    lost,
                },
                &unfinished,
            )
            .map_err(|why| self.refuse(why))?;
        }
        if let Some(req) = request {
            // Found above, and admitting its batch removes no run.
            let Some(r) = self.run_of_mut(id) else {
                return Ok(pause);
            };
            let rid = RequestId {
                run: id,
                seq: r.next_request,
            };
            r.next_request += 1;
            r.outstanding = Some((rid, req));
            self.io.push_back((a, rid, req));
            self.note(|order| LogEntry::Request {
                order,
                id: rid,
                request: req,
            });
        }
        if let Some(end) = end {
            let Some(r) = self.run_of_mut(id) else {
                return Ok(pause);
            };
            r.finished = Some(end);
            for d in self.analyses[a].downstream.clone() {
                self.deliver(
                    d,
                    Delivery::End {
                        from: id,
                        end,
                        unfinished: final_start,
                    },
                )?;
            }
        }
        Ok(pause)
    }

    /// One scheduling step: completes pending reads, then runs one turn, preferring analyses
    /// further downstream so that inboxes drain before their upstream produces more. Returns
    /// whether anything ran.
    pub fn step(&mut self) -> Result<bool, Refusal> {
        let mut read = false;
        while !self.io.is_empty() {
            read = true;
            // An interrupted read stays outstanding and is tried again next step.
            let Some(reply) = self.take_io()? else {
                break;
            };
            match self.reply(reply) {
                Ok(()) | Err(Refusal::StaleReply { .. }) => {}
                Err(e) => return Err(e),
            }
        }
        // The newest window chain's runs before older ones', and each chain's last runnable
        // analysis: stacked ones before what feeds them. A chain whose window has settled is done.
        let window = (0..self.analyses.len())
            .flat_map(|a| (self.analyses[a].windows.iter()).map(move |r| (a, r)))
            .filter(|&(a, r)| self.runnable_run(a, r) && !self.window_done(r.id))
            .max_by_key(|&(a, r)| (r.id.generation, a))
            .map(|(_, r)| r.id);
        let forward = (0..self.analyses.len())
            .rev()
            .find(|&a| self.runnable_run(a, &self.analyses[a].run))
            .map(|a| self.analyses[a].run.id);
        let next = match (window, forward) {
            (Some(w), Some(_)) if self.window_streak < self.options.window_turns => {
                self.window_streak += 1;
                Some(w)
            }
            (Some(w), None) => Some(w),
            (_, Some(f)) => {
                self.window_streak = 0;
                Some(f)
            }
            (None, None) => None,
        };
        if let Some(id) = next {
            self.turn_run(id)?;
            self.take_due();
            return Ok(true);
        }
        Ok(read)
    }

    /// Whether analysis `a`'s forward run has something to do and room downstream to put it.
    pub fn runnable(&self, a: AnalysisId) -> bool {
        let a = a.index();
        self.runnable_run(a, &self.analyses[a].run)
    }

    fn runnable_run(&self, a: usize, r: &Run) -> bool {
        let blocked = (self.analyses[a].downstream.iter()).any(|&d| {
            self.bound_to(d, r.id)
                .is_some_and(|b| b.inbox.len() > self.options.inbox_at_most)
        });
        let due = match (r.on_contract, &self.analyses[a].input) {
            (true, Input::Wire(_)) => r.stopped.is_none(),
            // The run it's stacked on hands it what there is.
            (true, Input::Upstream { .. }) => false,
            // Stacked on one that stopped, it takes what that gave before.
            (false, _) if r.stopped.is_some() => !r.inbox.is_empty() || r.more,
            (false, _) => !r.started || r.fresh || r.more,
        };
        r.finished.is_none() && !r.refused && !r.held && !r.out && due && !blocked
    }

    /// Steps until `stop` holds or nothing can run.
    pub fn run_until(&mut self, stop: impl Fn(&Host) -> bool) -> Result<(), Refusal> {
        while !stop(self) {
            if !self.step()? {
                break;
            }
        }
        Ok(())
    }

    /// Replaces wire analysis `a`'s run with a new generation starting at `local` (None: the
    /// beginning), and every run stacked on it with a new generation bound to its replaced
    /// upstream. Their output, queued input and outstanding requests are dropped; a reply or
    /// batch for an old generation is refused when it arrives. Returns the retired runs. A
    /// stacked analysis is refused: a new run of it would take its upstream's output only from
    /// then on.
    pub fn replace(
        &mut self,
        a: AnalysisId,
        local: Option<Tick>,
    ) -> Result<Vec<RunId>, CheckpointError> {
        self.root(a)?;
        Ok(self.replace_chain(a.index(), local))
    }

    /// The wire analysis `a`, or why it is not one.
    fn root(&self, a: AnalysisId) -> Result<usize, CheckpointError> {
        let an = &self.analyses[a.index()];
        match an.input {
            Input::Wire(_) => Ok(a.index()),
            Input::Upstream { .. } => Err(CheckpointError::NotARoot(an.name.clone())),
        }
    }

    fn replace_chain(&mut self, a: usize, local: Option<Tick>) -> Vec<RunId> {
        let mut retired = vec![];
        let mut queue = VecDeque::from([(a, local)]);
        let mut seen = HashSet::default();
        while let Some((x, local)) = queue.pop_front() {
            if !seen.insert(x) {
                continue;
            }
            let bound = match &self.analyses[x].input {
                Input::Upstream { index, .. } => Some(self.analyses[*index].run.id),
                Input::Wire(_) => None,
            };
            let generation = self.fresh();
            let an = &mut self.analyses[x];
            let old = an.run.id;
            let id = RunId {
                analysis: old.analysis,
                generation,
            };
            let decoder = (an.factory)(&an.bound, local);
            an.run = Run::new(id, local, decoder, Store::with_keep(an.keep.clone()), bound);
            an.run.store.tally = an.tally.then(Vec::new);
            an.run.store.handed = an.hand_over.then(Vec::new);
            an.run.store.handed_kinds = an.hand_kinds.clone();
            retired.push(old);
            queue.extend(an.downstream.iter().map(|&d| (d, local)));
            self.note(|order| LogEntry::Replaced {
                order,
                old,
                new: id,
            });
        }
        retired
    }

    /// Binds analysis `a` with `settings` in place of those it was bound with, each left out at
    /// its default and checked as `add` checks them, and decodes its chain again: the wire
    /// analysis under it and everything stacked there start new runs where their forward runs
    /// started, as `replace` starts them. A stacked run takes its input from its upstream's
    /// output as it comes, so the upstream starts again too. The chain's checkpoints, keyed on the
    /// old settings, are dropped, and its window chains retired. Refused, nothing changes.
    /// Returns the retired forward runs.
    pub fn rebind(
        &mut self,
        a: AnalysisId,
        settings: &[(&str, Setting)],
    ) -> Result<Vec<RunId>, BindError> {
        let an = &self.analyses[a.index()];
        let (ports, input, tick) = (an.bound.ports.clone(), an.bound.input, an.bound.tick);
        let with = Bound::new(&an.def, settings, ports, input, tick)?;
        self.analyses[a.index()].bound = with;
        Ok(self.restart(self.root_of(a.index())))
    }

    /// Decodes wire analysis `root`'s chain again from where its forward run started, as a
    /// change to the chain needs: its checkpoints dropped, its window chains retired.
    fn restart(&mut self, root: usize) -> Vec<RunId> {
        for k in &mut self.keepers {
            if k.root.index() == root {
                (k.held, k.bytes) = (vec![], 0);
                (k.next, k.next_events) = (Tick::MIN, 0);
            }
        }
        let windows: Vec<WindowId> = (self.chains.iter())
            .filter(|c| c.id.root.index() == root)
            .map(|c| c.id)
            .collect();
        for w in windows {
            self.retire(w);
        }
        let local = self.analyses[root].run.local;
        self.replace_chain(root, local)
    }

    /// Analysis `a` and every analysis stacked on it, upstream first.
    fn below(&self, a: usize) -> Vec<usize> {
        let mut order = vec![a];
        let mut k = 0;
        while k < order.len() {
            for &d in &self.analyses[order[k]].downstream {
                if !order.contains(&d) {
                    order.push(d);
                }
            }
            k += 1;
        }
        order
    }

    /// Checkpoints wire analysis `a` and everything stacked on it, between turns: decoder states,
    /// stores with their open items and sequence counts, queued deliveries, items being
    /// assembled, and frontiers. Outstanding requests are not kept: a restored decoder asks again.
    pub fn checkpoint(&self, a: AnalysisId) -> Result<Checkpoint, CheckpointError> {
        let a = a.index();
        if !matches!(self.analyses[a].input, Input::Wire(_)) {
            return Err(CheckpointError::NotARoot(self.analyses[a].name.clone()));
        }
        let mut snaps = vec![];
        for x in self.below(a) {
            let an = &self.analyses[x];
            let r = &an.run;
            if let Some(carried) = Carried::of(&*r.decoder).filter(|_| r.stopped.is_none()) {
                carried.bytes().map_err(|why| CheckpointError::State {
                    analysis: an.name.clone(),
                    why,
                })?;
            }
            let decoder = match r.on_contract && r.stopped.is_some() {
                // It runs no more, so any state does.
                true => Some((an.factory)(&an.bound, r.local)),
                false => (!r.out).then(|| r.decoder.save()).flatten(),
            };
            let decoder = decoder.ok_or_else(|| CheckpointError::Unsupported(an.name.clone()))?;
            snaps.push(Snapshot {
                analysis: x,
                taken: r.id,
                decoder,
                store: {
                    let mut store = r.store.clone();
                    store.tally = None;
                    store.handed = None;
                    store
                },
                inbox: r.inbox.clone(),
                assembling: r.assembling.clone(),
                recent: r.recent.clone(),
                local: r.local,
                frontier: r.frontier,
                settled: r.settled,
                input: r.input,
                consumed: r.consumed,
                observed: r.observed,
                finished: r.finished,
                lost: r.lost.clone(),
                lost_end: r.lost_end,
                lost_total: r.lost_total,
                lost_input: r.lost_input,
                seen: r.seen.clone(),
                stopped: r.stopped.clone(),
                left_open: r.left_open.clone(),
                left_open_total: r.left_open_total,
            });
        }
        Ok(Checkpoint {
            runs: snaps.iter().map(|s| s.taken).collect(),
            consumed: self.analyses[a].run.consumed,
            observed: self.analyses[a].run.observed,
            chain: self.chain(a),
            snaps,
        })
    }

    /// Analysis `a` and every analysis stacked on it, upstream first, as a checkpoint's key
    /// holds them.
    fn chain(&self, a: usize) -> Vec<Link> {
        (self.below(a).into_iter())
            .map(|x| {
                let an = &self.analyses[x];
                Link {
                    name: an.name.clone(),
                    decoder: an.def.name.clone(),
                    version: an.def.version,
                    binding: an.binding.clone(),
                    bound: an.bound.clone(),
                }
            })
            .collect()
    }

    /// Keeps checkpoints of wire analysis `a` and everything stacked on it as its input
    /// advances, as `keeping` says, replacing any keeping set before. Each is taken between
    /// turns, once the wire analysis has taken `every` ticks or `events` observations past the
    /// last one taken, so a replay after a seek takes none.
    pub fn keep_checkpoints(
        &mut self,
        a: AnalysisId,
        keeping: Keeping,
    ) -> Result<(), CheckpointError> {
        let an = &self.analyses[a.index()];
        if !matches!(an.input, Input::Wire(_)) {
            return Err(CheckpointError::NotARoot(an.name.clone()));
        }
        self.keepers.retain(|k| k.root != a);
        self.keepers.push(Keeper {
            root: a,
            keeping,
            next: Tick::MIN,
            next_events: 0,
            held: vec![],
            bytes: 0,
        });
        Ok(())
    }

    /// Holds wire analysis `a`'s forward run and every run stacked on it where they stand, or with
    /// `on` false lets them go on: held, they take no turns, so the forward pass doesn't run over
    /// the chain, as where a decode record gives a view what the pass would. Window chains run as
    /// they would. A run that replaces them, as `rebind`, `replace`, `restore` and `seek` start,
    /// isn't held.
    pub fn hold(&mut self, a: AnalysisId, on: bool) -> Result<(), CheckpointError> {
        let root = self.root(a)?;
        for x in self.below(root) {
            self.analyses[x].run.held = on;
        }
        Ok(())
    }

    /// Whether analysis `a`'s forward run is held (`hold`).
    pub fn held(&self, a: AnalysisId) -> bool {
        self.analyses[a.index()].run.held
    }

    /// Makes analysis `a`'s forward run record each item as it closes, kept or not, for `closed`
    /// to hand over: what a view counts of a pass that keeps no items. Every forward run that
    /// replaces it records too, from its own start, so a count kept of them starts again when
    /// `run_id(a)` changes. Window chains record nothing. What is recorded is held until `closed`
    /// takes it.
    pub fn tally(&mut self, a: AnalysisId) {
        let an = &mut self.analyses[a.index()];
        an.tally = true;
        an.run.store.tally.get_or_insert_with(Vec::new);
    }

    /// The items analysis `a`'s forward run recorded as they closed since the last call, in the
    /// order they closed; none where it does not tally.
    pub fn closed(&mut self, a: AnalysisId) -> Vec<Closed> {
        (self.analyses[a.index()].run.store.tally.as_mut()).map_or_else(Vec::new, std::mem::take)
    }

    /// Has analysis `a`'s forward runs hand each item over whole as it closes, for `handed` to
    /// take, whatever they keep: so a pass that keeps no items can still read each one. An item
    /// holds the elements that meet a kept span. A run that starts again, replaced or restored
    /// from a checkpoint, hands over again what it decodes again.
    pub fn hand_over(&mut self, a: AnalysisId) {
        let an = &mut self.analyses[a.index()];
        an.hand_over = true;
        an.run.store.handed.get_or_insert_with(Vec::new);
    }

    /// Has analysis `a`'s forward runs hand over, as `hand_over` does, only the items of its
    /// schema's summary kinds: what a decode record keeps of a pass that keeps no items.
    pub fn hand_over_summaries(&mut self, a: AnalysisId) {
        let an = &mut self.analyses[a.index()];
        let kinds: Vec<bool> = an.def.schema.kinds.iter().map(|k| k.summary).collect();
        an.hand_over = true;
        an.hand_kinds = Some(kinds.clone());
        an.run.store.handed.get_or_insert_with(Vec::new);
        an.run.store.handed_kinds = Some(kinds);
    }

    /// The items analysis `a`'s forward run handed over since the last call, in the order they
    /// closed; none where it does not hand them over.
    pub fn handed(&mut self, a: AnalysisId) -> Vec<Item> {
        (self.analyses[a.index()].run.store.handed.as_mut()).map_or_else(Vec::new, std::mem::take)
    }

    /// Sets the spans analysis `a` keeps whole items in, for its run under way from its next
    /// batch, and for every run that replaces it, a restored one included.
    pub fn set_keep(&mut self, a: AnalysisId, keep: Vec<Span>) {
        let an = &mut self.analyses[a.index()];
        an.run.store.keep = keep.clone();
        an.keep = keep;
    }

    /// The checkpoints kept for wire analysis `a`, if it has a keeping.
    pub fn kept(&self, a: AnalysisId) -> Option<Kept> {
        let k = self.keepers.iter().find(|k| k.root == a)?;
        let held = || k.held.iter().map(|(c, _)| c);
        let pairs = || held().zip(held().skip(1));
        Some(Kept {
            count: k.held.len(),
            bytes: k.bytes,
            first: k.held.first().map(|(c, _)| c.consumed),
            latest: k.held.last().map(|(c, _)| c.consumed),
            widest: (pairs().map(|(a, b)| b.consumed.saturating_sub(a.consumed)))
                .max()
                .unwrap_or(0),
            widest_observed: (pairs().map(|(a, b)| b.observed.saturating_sub(a.observed)))
                .max()
                .unwrap_or(0),
        })
    }

    fn take_due(&mut self) {
        for k in 0..self.keepers.len() {
            let keeper = &self.keepers[k];
            let r = &self.analyses[keeper.root.index()].run;
            let none_yet = r.consumed == r.local.unwrap_or(Tick::MIN);
            // `next` only moves on, so a replay after a seek takes none. Waiting until everything
            // stacked on it has taken its deliveries keeps them out of the checkpoint.
            let due = r.consumed >= keeper.next
                || (keeper.keeping.events).is_some_and(|_| r.observed >= keeper.next_events);
            if r.out || none_yet || !due || !self.quiet_below(keeper.root) {
                continue;
            }
            let (consumed, observed) = (r.consumed, r.observed);
            let cut = self.checkpoint(keeper.root);
            let keeper = &mut self.keepers[k];
            keeper.next = consumed.saturating_add(keeper.keeping.every);
            keeper.next_events = observed.saturating_add(keeper.keeping.events.unwrap_or(0));
            // A decoder that cannot copy its state is replayed from the start instead.
            if let Ok(mut cut) = cut {
                // Closed items are output, not state: a seek re-derives what it keeps, except
                // those ending past the input taken, which a span starting there meets.
                for s in &mut cut.snaps {
                    s.store.retain(|i| i.end.is_none_or(|e| e > consumed));
                }
                let b = cut.bytes();
                keeper.bytes += b;
                keeper.held.push((cut, b));
                keeper.fit();
            }
        }
    }

    /// Restores the latest checkpoint kept for wire analysis `a` that had taken its input no
    /// further than `t`, or replaces its chain from where its forward run started where there is
    /// none. Running
    /// the host then replays from there. A kept checkpoint holds the items still open at it and
    /// those closed that end past the input it had taken, so the stores afterwards hold those and
    /// what the replay keeps. `t` is the start of the span to re-derive: every item that meets it
    /// is open at the checkpoint, ends past its input, or is emitted by the replay, but a later
    /// checkpoint would leave out what closed between `t` and it. The runs replaced include a
    /// forward pass under way: to carry it on, seek again to the latest checkpoint.
    pub fn seek(&mut self, a: AnalysisId, t: Tick) -> Result<Seek, CheckpointError> {
        let root = self.root(a)?;
        let local = self.analyses[root].run.local;
        let Some(k) = self.keepers.iter().position(|k| k.root == a) else {
            self.replace_chain(root, local);
            return Ok(Seek::FromStart);
        };
        let at = self.keepers[k]
            .held
            .partition_point(|(c, _)| c.consumed <= t);
        if at == 0 {
            self.replace_chain(root, local);
            return Ok(Seek::FromStart);
        }
        let held = std::mem::take(&mut self.keepers[k].held);
        let restored = self.restore(&held[at - 1].0);
        let consumed = held[at - 1].0.consumed;
        self.keepers[k].held = held;
        restored.map(|_| Seek::Restored(consumed))
    }

    fn derive_cut(&self, a: AnalysisId, start: Tick) -> (bool, Option<(usize, usize)>) {
        let run = &self.analyses[a.index()].run;
        if run.finished.is_none() && start > run.consumed {
            return (true, None);
        }
        let cut = self
            .keepers
            .iter()
            .enumerate()
            .find(|(_, k)| k.root == a)
            .and_then(|(k, keeper)| {
                let at = keeper.held.partition_point(|(c, _)| c.consumed <= start);
                at.checked_sub(1).map(|i| (k, i))
            });
        (false, cut)
    }

    /// Where a wire analysis would start reading for `derive` with the current checkpoints.
    pub fn derive_start(&self, a: AnalysisId, start: Tick) -> Tick {
        let (provisional, cut) = self.derive_cut(a, start);
        if provisional {
            start
        } else {
            cut.map_or_else(
                || self.analyses[a.index()].run.local.unwrap_or(Tick::MIN),
                |(k, i)| self.keepers[k].held[i].0.consumed,
            )
        }
    }

    /// Re-derives `window` of wire analysis `a` and everything stacked on it beside their forward
    /// runs, which carry on as they were: a window chain, a run of each analysis of its own,
    /// restored from the latest kept checkpoint at or before the window's start or from the
    /// beginning, reading a fork of the source and keeping the window. A window the forward pass
    /// has not reached starts locally at its start instead, provisional. Its runs take turns
    /// before the forward chain's, the newest chain's first, until none of them will emit an item
    /// starting before the window's end, or each has finished; an item still open across the end
    /// stays open in the chain. Their stores are read until `retire`.
    pub fn derive(&mut self, a: AnalysisId, window: Span) -> Result<Derived, CheckpointError> {
        let root = a.index();
        if !matches!(self.analyses[root].input, Input::Wire(_)) {
            return Err(CheckpointError::NotARoot(self.analyses[root].name.clone()));
        }
        let (provisional, cut) = self.derive_cut(a, window.start);
        let Some((k, i)) = cut else {
            return self.derive_with(a, window, None, provisional);
        };
        let held = std::mem::take(&mut self.keepers[k].held);
        let derived = self.derive_with(a, window, Some(&held[i].0), false);
        self.keepers[k].held = held;
        derived
    }

    /// Re-derives `window` of wire analysis `a` and everything stacked on it from checkpoint
    /// `cut`, as `derive` does from a kept one, wherever the forward pass stands: a checkpoint kept
    /// as data (`Host::checkpoint_from_data`) holds the context the pass would.
    pub fn derive_from(
        &mut self,
        a: AnalysisId,
        window: Span,
        cut: &Checkpoint,
    ) -> Result<Derived, CheckpointError> {
        self.derive_with(a, window, Some(cut), false)
    }

    fn derive_with(
        &mut self,
        a: AnalysisId,
        window: Span,
        kept: Option<&Checkpoint>,
        provisional: bool,
    ) -> Result<Derived, CheckpointError> {
        let root = a.index();
        let name = self.analyses[root].name.clone();
        let Input::Wire(source) = &self.analyses[root].input else {
            return Err(CheckpointError::NotARoot(name));
        };
        let source = source.fork().ok_or(CheckpointError::CannotFork(name))?;
        let order = self.below(root);
        let local = provisional.then_some(window.start);
        if kept.is_some_and(|cut| cut.chain != self.chain(root)) {
            return Err(CheckpointError::Incompatible);
        }
        let generation = self.fresh();
        let mut decoders = Vec::with_capacity(order.len());
        for (k, &x) in order.iter().enumerate() {
            let an = &self.analyses[x];
            let decoder = match kept {
                Some(cut) => (cut.snaps[k].decoder.save())
                    .ok_or_else(|| CheckpointError::Unsupported(an.name.clone()))?,
                None => (an.factory)(&an.bound, local.or(an.run.local)),
            };
            decoders.push(decoder);
        }
        let restored = kept.map(|cut| cut.consumed);
        let id = |x: usize| RunId {
            analysis: AnalysisId(x as u16),
            generation,
        };
        let renamed: HashMap<RunId, RunId> = match kept {
            Some(cut) => (cut.snaps.iter())
                .map(|s| (s.taken, id(s.analysis)))
                .collect(),
            None => HashMap::default(),
        };
        let mut runs = Vec::with_capacity(order.len());
        for (k, (&x, decoder)) in order.iter().zip(decoders).enumerate() {
            let an = &self.analyses[x];
            let bound = match &an.input {
                Input::Upstream { index, .. } => Some(id(*index)),
                Input::Wire(_) => None,
            };
            let mut run = match kept {
                Some(cut) => {
                    Run::restored(&cut.snaps[k], id(x), decoder, bound, vec![window], &renamed)
                }
                None => Run::new(
                    id(x),
                    local.or(an.run.local),
                    decoder,
                    Store::with_keep(vec![window]),
                    bound,
                ),
            };
            run.provisional = provisional;
            runs.push((x, run));
        }
        for (x, run) in runs {
            self.analyses[x].windows.push(run);
        }
        let window_span = window;
        let window = WindowId {
            root: a,
            generation,
        };
        self.chains.push(Chain {
            id: window,
            source,
            window: window_span,
            slots: order,
        });
        Ok(Derived {
            window,
            restored,
            provisional,
        })
    }

    /// Whether `run` is in a window chain that takes no more turns: no run in it will emit an item
    /// starting before the window's end, or it has finished. An item open across the end stays
    /// open in the chain, rather than the chain decoding on until it closes, which for a cJTAG scan
    /// stretch is seconds of input.
    fn window_done(&self, run: RunId) -> bool {
        let Some(c) = (self.chains.iter()).find(|c| c.id.generation == run.generation) else {
            return false;
        };
        (c.slots.iter()).all(|&x| {
            (self.analyses[x].windows.iter())
                .filter(|r| r.id.generation == run.generation)
                .all(|r| r.finished.is_some() || r.stopped.is_some() || r.frontier >= c.window.end)
        })
    }

    /// Whether window chain `w` takes no more turns: none of its runs will emit an item starting
    /// before its window's end, or each has finished. True of a chain retired.
    pub fn window_settled(&self, w: WindowId) -> bool {
        let id = RunId {
            analysis: w.root,
            generation: w.generation,
        };
        !self.chains.iter().any(|c| c.id == w) || self.window_done(id)
    }

    /// The stores of window chain `w`'s runs, each with its analysis, once the chain takes no more
    /// turns; None while it does, or once it is retired.
    #[cfg(feature = "record")]
    pub(crate) fn settled_window_stores(
        &mut self,
        w: WindowId,
    ) -> Option<Vec<(AnalysisId, &mut Store)>> {
        let live = self.chains.iter().any(|c| c.id == w);
        if !live || !self.window_settled(w) {
            return None;
        }
        let stores = (self.analyses.iter_mut().enumerate())
            .filter_map(|(x, an)| {
                let run = an
                    .windows
                    .iter_mut()
                    .find(|r| r.id.generation == w.generation)?;
                Some((AnalysisId(x as u16), &mut run.store))
            })
            .collect();
        Some(stores)
    }

    /// Puts each closed item `closed` gives for an item open in window chain `w`'s stores in its
    /// place, once the chain takes no more turns: a summary item a decode record holds, or the
    /// forward pass has handed over, which the chain holds open across its window's end. One open
    /// from past that end is no item of the window's, and goes. Returns how many it put: none while
    /// the chain runs, or once it is retired.
    #[cfg(feature = "record")]
    pub fn close_open(
        &mut self,
        w: WindowId,
        mut closed: impl FnMut(AnalysisId, Id) -> Option<Item>,
    ) -> usize {
        let end = (self.chains.iter().find(|c| c.id == w)).map_or(Tick::MAX, |c| c.window.end);
        let Some(stores) = self.settled_window_stores(w) else {
            return 0;
        };
        let mut put = 0;
        for (a, store) in stores {
            store.drop_open_from(end);
            for id in store.open_ids() {
                if let Some(item) = closed(a, id) {
                    put += usize::from(store.close_from(item));
                }
            }
        }
        put
    }

    /// Retires window chain `w`: its runs never run again, and their decoders, stores, queues,
    /// reads and forked source are dropped. `window_run` finds none of them afterwards. A chain
    /// retired already is left as it is.
    pub fn retire(&mut self, w: WindowId) {
        let Some(k) = self.chains.iter().position(|c| c.id == w) else {
            return;
        };
        self.chains.swap_remove(k);
        for x in self.below(w.root.index()) {
            (self.analyses[x].windows).retain(|r| r.id.generation != w.generation);
        }
        self.io
            .retain(|(_, id, _)| id.run.generation != w.generation);
    }

    /// Restores a checkpoint as new generations of its runs, each bound to its restored upstream.
    /// The runs it replaces are retired as by `replace`: their late replies, batches and
    /// deliveries are refused. A checkpoint can be restored more than once. Each restored store
    /// keeps items where its analysis keeps them now. Returns the retired runs; refused, nothing
    /// changes.
    pub fn restore(&mut self, cut: &Checkpoint) -> Result<Vec<RunId>, CheckpointError> {
        let root = cut.snaps.first().map_or(0, |s| s.analysis);
        if root >= self.analyses.len() {
            return Err(CheckpointError::Foreign);
        }
        if self.chain(root) != cut.chain {
            return Err(CheckpointError::Incompatible);
        }
        let mut decoders = vec![];
        for snap in &cut.snaps {
            let an = self
                .analyses
                .get(snap.analysis)
                .ok_or(CheckpointError::Foreign)?;
            let decoder = snap
                .decoder
                .save()
                .ok_or_else(|| CheckpointError::Unsupported(an.name.clone()))?;
            decoders.push(decoder);
        }
        let mut retired = vec![];
        let mut renamed: HashMap<RunId, RunId> = HashMap::default();
        for (snap, decoder) in cut.snaps.iter().zip(decoders) {
            let x = snap.analysis;
            let bound = match &self.analyses[x].input {
                Input::Upstream { index, .. } => Some(self.analyses[*index].run.id),
                Input::Wire(_) => None,
            };
            let generation = self.fresh();
            let an = &mut self.analyses[x];
            let old = an.run.id;
            let id = RunId {
                analysis: old.analysis,
                generation,
            };
            renamed.insert(snap.taken, id);
            an.run = Run::restored(snap, id, decoder, bound, an.keep.clone(), &renamed);
            an.run.store.tally = an.tally.then(Vec::new);
            an.run.store.handed = an.hand_over.then(Vec::new);
            an.run.store.handed_kinds = an.hand_kinds.clone();
            retired.push(old);
            self.note(|order| LogEntry::Replaced {
                order,
                old,
                new: id,
            });
        }
        Ok(retired)
    }
}

impl Run {
    /// Snapshot `snap` as run `id`, bound to `bound`, keeping `keep`, its queued deliveries
    /// renamed to the runs that replace their senders.
    fn restored(
        snap: &Snapshot,
        id: RunId,
        decoder: Box<dyn Decoder>,
        bound: Option<RunId>,
        keep: Vec<Span>,
        renamed: &HashMap<RunId, RunId>,
    ) -> Self {
        let mut run = Run::new(id, snap.local, decoder, snap.store.clone(), bound);
        run.store.keep = keep;
        run.inbox = (snap.inbox.iter().cloned())
            .map(|mut d| {
                let from = d.source_mut();
                *from = renamed.get(from).copied().unwrap_or(*from);
                d
            })
            .collect();
        run.assembling = snap.assembling.clone();
        run.recent = snap.recent.clone();
        run.frontier = snap.frontier;
        run.settled = snap.settled;
        run.input = snap.input;
        run.consumed = snap.consumed;
        run.observed = snap.observed;
        run.finished = snap.finished;
        run.lost = snap.lost.clone();
        run.lost_end = snap.lost_end;
        run.lost_total = snap.lost_total;
        run.lost_input = snap.lost_input;
        run.seen = snap.seen.clone();
        run.stopped = snap.stopped.clone();
        run.left_open = snap.left_open.clone();
        run.left_open_total = snap.left_open_total;
        run.fresh = !run.inbox.is_empty();
        run
    }

    fn new(
        id: RunId,
        local: Option<Tick>,
        decoder: Box<dyn Decoder>,
        mut store: Store,
        bound: Option<RunId>,
    ) -> Self {
        // Held for checkpoints from the start; each turn passes it as its chain's input moves on.
        store.pass(Tick::MIN);
        Self {
            on_contract: Carried::of(&*decoder).is_some(),
            provisional: false,
            id,
            local,
            decoder,
            out: false,
            store,
            next_batch: 0,
            next_request: 0,
            outstanding: None,
            ready: None,
            inbox: VecDeque::new(),
            bound,
            assembling: HashMap::default(),
            started: false,
            more: false,
            fresh: false,
            finished: None,
            refused: false,
            stopped: None,
            left_open: vec![],
            left_open_total: 0,
            held: false,
            consumed: local.unwrap_or(Tick::MIN),
            observed: 0,
            frontier: Tick::MIN,
            settled: Tick::MIN,
            input: Tick::MIN,
            recent: BTreeSet::new(),
            seen: Seen::default(),
            peak_recent: 0,
            ops_hint: 0,
            lost: vec![],
            lost_end: Tick::MIN,
            lost_total: 0,
            lost_input: Tick::MIN,
            interrupt: Arc::new(AtomicBool::new(false)),
        }
    }
}
