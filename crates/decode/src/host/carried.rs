//! How the host runs a decoder. It reads a wire decoder's input for it, and hands what that emits
//! to those stacked on it as it comes, so a chain has nothing waiting between two steps.

use super::{
    AnalysisId, Bound, Host, Input, ReadError, Run, RunId, Slot, Source, SourceError, Window,
    lines::{Fed, Lines},
};
use crate::{
    contract::{
        Breach, Broke, Cut, EdgeDecoder, Refusal, StackedDecoder, WireDecoder,
        run::{Batch, ItemRun, OnEdges, OnFrames, OnItems, Reads, Unfit, WireRun},
    },
    output::{Id, KindId, Span, Tick},
    schema::{Definition, InputId, Schema, Time},
    store::ItemFault,
};
use std::sync::Arc;

/// A decoder's run as the host holds it.
pub(super) enum Hand {
    Wire(Box<Lines>),
    Items(Box<dyn ItemRun>),
}

impl Hand {
    /// Its state's bytes, which hold where its input stands too, or why they wouldn't be read back.
    pub fn state(&self) -> Result<Vec<u8>, String> {
        let mut out = vec![];
        match self {
            Self::Wire(lines) => lines.save(&mut out)?,
            Self::Items(run) => run.save(&mut out)?,
        }
        Ok(out)
    }

    /// How far a wire decoder took its input.
    #[cfg(feature = "record")]
    pub fn taken(&self) -> Option<Tick> {
        match self {
            Self::Wire(lines) => Some(lines.taken()),
            Self::Items(_) => None,
        }
    }
}

/// A decoder as a host adds it: its definition, and what makes its runs. The definition of one that
/// reads the wire and leaves short pulses to the host has the host's own setting after the decoder's
/// ([`PULSE_AT_LEAST`]).
///
/// [`PULSE_AT_LEAST`]: crate::PULSE_AT_LEAST
#[derive(Clone)]
pub struct Factory {
    definition: Arc<Definition>,
    make: Arc<Make>,
}

/// Makes a run from the recording's start, or from the middle of it.
type Make = dyn Fn(&Bound, Option<Tick>) -> Made + Send + Sync;

/// A decoder's run by itself, or with its state read and its input under way.
pub(crate) enum Made {
    Wire(Box<dyn WireRun>),
    Items(Box<dyn ItemRun>),
    /// None: its `bind` refused.
    Refused(Refusal),
    #[expect(private_interfaces, reason = "only this module makes one")]
    Hand(Hand),
}

type MakeWire = fn(&Bound, Option<Tick>) -> Result<Box<dyn WireRun>, Refusal>;

impl Factory {
    pub fn frames<D: WireDecoder>() -> Self {
        Self::on_wire(D::definition(), |bound, from| {
            Ok(Box::new(OnFrames::<D>::new(bound, from)?))
        })
    }

    pub fn edges<D: EdgeDecoder>() -> Self {
        Self::on_wire(D::definition(), |bound, from| {
            Ok(Box::new(OnEdges::<D>::new(bound, from)?))
        })
    }

    pub fn items<D: StackedDecoder>() -> Self {
        Self::new(D::definition(), |bound, from| {
            match OnItems::<D>::new(bound, from) {
                Ok(run) => Made::Items(Box::new(run)),
                Err(why) => Made::Refused(why),
            }
        })
    }

    /// A decoder defined as `definition`, run as the factory that `pick` gives for the input it's
    /// bound to runs its own: where each input is read by another decoder.
    pub fn by_input(
        definition: impl Into<Arc<Definition>>,
        pick: impl Fn(InputId) -> Factory + Send + Sync + 'static,
    ) -> Self {
        Self::new(definition, move |bound, from| {
            pick(bound.input()).make(bound, from)
        })
    }

    pub(crate) fn new(
        definition: impl Into<Arc<Definition>>,
        make: impl Fn(&Bound, Option<Tick>) -> Made + Send + Sync + 'static,
    ) -> Self {
        let mut definition = definition.into();
        if definition.wants_pulse_at_least() {
            Arc::make_mut(&mut definition).take_pulse_at_least();
        }
        Self {
            definition,
            make: Arc::new(make),
        }
    }

    fn on_wire(definition: Definition, run: MakeWire) -> Self {
        Self::new(definition, move |bound, from| {
            run(bound, from).map_or_else(Made::Refused, Made::Wire)
        })
    }

    pub fn definition(&self) -> &Arc<Definition> {
        &self.definition
    }

    /// Whether `state` spells a state of the decoder bound with `bound`, as a checkpoint's data
    /// holds it, or why it's none. The bytes are untrusted.
    pub fn restores(&self, bound: &Bound, state: &[u8]) -> Result<(), String> {
        self.restore(bound, state)?.state().map(drop)
    }

    /// One whose runs all begin in the state that `state` spells, or as they would where it's none
    /// ([`Self::restores`]).
    pub fn from_state(self, state: Vec<u8>) -> Self {
        Self::new(self.definition.clone(), move |bound, from| {
            let restored = self.restore(bound, &state);
            Made::Hand(restored.unwrap_or_else(|_| self.run(bound, from)))
        })
    }

    pub(crate) fn make(&self, bound: &Bound, from: Option<Tick>) -> Made {
        (self.make)(bound, from)
    }

    pub(super) fn run(&self, bound: &Bound, from: Option<Tick>) -> Hand {
        let on_lines = |run| {
            let least = bound.pulse_at_least();
            Hand::Wire(Box::new(Lines::new(
                run,
                &bound.ports,
                least,
                from.unwrap_or(0),
            )))
        };
        match self.make(bound, from) {
            Made::Wire(run) => on_lines(run),
            Made::Refused(why) if self.definition.wire_input() == Some(bound.input()) => {
                on_lines(Box::new(Unfit(why)))
            }
            Made::Refused(why) => Hand::Items(Box::new(Unfit(why))),
            Made::Items(run) => Hand::Items(run),
            Made::Hand(hand) => hand,
        }
    }

    /// The run whose state `state` spells, or why it's none.
    pub(super) fn restore(&self, bound: &Bound, state: &[u8]) -> Result<Hand, String> {
        let mut hand = self.run(bound, None);
        match &mut hand {
            Hand::Wire(lines) => lines.load(state)?,
            Hand::Items(run) => run.load(state)?,
        }
        Ok(hand)
    }
}

/// Where the host stopped a decoder, and why: the tick at which the frame or edge that broke a rule
/// begins. For a stacked decoder that's the one that gave it the item, however long before the item
/// began. What it gave before then stands. What is stacked on it stops too, and the rest of its
/// chain goes on.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("at tick {at}, {why}")]
#[non_exhaustive]
pub struct StoppedAt {
    pub at: Tick,
    pub why: StopReason,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum StopReason {
    #[error("{0}")]
    Broke(#[from] Breach),
    /// An item it gave isn't one the host takes.
    #[error("item {}:{}: {why}", id.kind.0, id.anchor)]
    Item { id: Id, why: ItemFault },
    /// It gives items on and on without its start frontier moving. This stops it at the last frame
    /// it took, and which one that is depends on how the host cut its input into reads.
    #[error("{held} ids held ahead of its start frontier, past the host's {at_most}")]
    TooManyIds { held: usize, at_most: usize },
    /// It holds back what it loses, on and on: its start frontier stays behind each gap.
    #[error("{held} losses held unsettled, past the host's {at_most}")]
    TooManyLosses { held: usize, at_most: usize },
    #[error("the analysis it's stacked on stopped")]
    Upstream,
}

impl StopReason {
    /// Why, for a person, by the names `schema` declares, its decoder's. It leaves out which item
    /// that was (`item`).
    pub fn says(&self, schema: &Schema) -> String {
        match self {
            Self::Item { why, .. } => match why {
                ItemFault::Schema(why) => why.says(schema),
                why => why.to_string(),
            },
            why => why.to_string(),
        }
    }

    /// The item refused, where it was one.
    pub fn item(&self) -> Option<&Id> {
        match self {
            Self::Item { id, .. } => Some(id),
            _ => None,
        }
    }
}

impl From<Broke> for StoppedAt {
    fn from(broke: Broke) -> Self {
        Self {
            at: broke.at,
            why: broke.why.into(),
        }
    }
}

/// An item that its decoder left open where its input ended, so that the host closed it there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LeftOpen {
    pub id: Id,
    pub at: Tick,
}

/// How many of the items a run left open the host names.
const NAMED_AT_MOST: usize = 1024;

/// How far past its window's end a window chain reads at first, in ticks where the source doesn't
/// say how long they are.
const PAST: Tick = 1 << 16;
const PAST_TIME: Time = Time::us(100);

/// A read of a wire run's input, on its own (`Host::next_read`): its source and the window that
/// fills are here, so making it needs nothing of the host.
pub struct WireRead {
    run: RunId,
    /// Whether the source is a window chain's, which goes with it.
    windowed: bool,
    source: Box<dyn Source>,
    from: Tick,
    upto: Tick,
    most: usize,
    window: Window,
    made: Option<Result<(), SourceError>>,
}

impl WireRead {
    /// The run it's for.
    pub fn run(&self) -> RunId {
        self.run
    }

    /// Makes it: all of a step that waits for the recording.
    pub fn read(&mut self) {
        let w = &mut self.window;
        self.made = Some(self.source.window(self.from, self.upto, self.most, w));
    }
}

impl Host {
    /// Where the host stopped analysis `a`'s forward run, and why, where its decoder broke a rule
    /// or is stacked on one that did.
    pub fn stopped(&self, a: AnalysisId) -> Option<&StoppedAt> {
        self.slot(a).run.stopped.as_ref()
    }

    /// The analysis whose decoder broke the rule that stopped analysis `a`'s forward run: `a`, or
    /// one down its chain. None where nothing stopped it.
    pub fn stopped_by(&self, mut a: AnalysisId) -> Option<AnalysisId> {
        while self.stopped(a)?.why == StopReason::Upstream {
            a = self.bound(a)?.analysis;
        }
        Some(a)
    }

    /// The items analysis `a`'s decoder left open where its input ended, which the host closed
    /// there: the first of them, and how many there were. It's a mistake of the decoder's, which
    /// should have closed them.
    pub fn left_open(&self, a: AnalysisId) -> (&[LeftOpen], u64) {
        let run = &self.slot(a).run;
        (&run.left_open, run.left_open_total)
    }

    /// How far past its end a window derived of analysis `a`'s chain is read at first, in `a`'s
    /// ticks: 100 µs. Where an item needs more, it's read twice as far past each time.
    pub fn reads_past(&self, a: AnalysisId) -> Tick {
        let tick = self.slot(a).bound.tick();
        tick.and_then(|t| PAST_TIME.ticks(t))
            .map_or(PAST, |t| t.max(1))
    }

    /// The next read of wire run `id`'s input, its source and its window's buffer moved into it.
    pub(super) fn lend(&mut self, id: RunId) -> Option<WireRead> {
        let k = (self.chains.iter()).position(|c| c.id.generation == id.generation);
        let far = k.map(|k| (self.chains[k].window.end, self.reads_past(id.analysis)));
        let r = self.run_of_mut(id)?;
        let Some(Hand::Wire(lines)) = &mut r.decoder else {
            return None;
        };
        r.started = true;
        let (from, most) = lines.wants();
        let window = lines.lend();
        // Twice as far past the window's end each time, for an item that ends far beyond it.
        let upto = far.map_or(Tick::MAX, |(end, past)| {
            let past = from.saturating_sub(end).max(past);
            from.max(end).saturating_add(past)
        });
        let source = match (k, &mut self.analyses[id.analysis.index()].input) {
            (Some(k), _) => self.chains[k].source.take(),
            (None, Input::Wire { source, .. }) => source.take(),
            (None, Input::Upstream { .. }) => None,
        };
        Some(WireRead {
            run: id,
            windowed: k.is_some(),
            source: source?,
            from,
            upto,
            most,
            window,
            made: None,
        })
    }

    /// Takes back a read of this host's, and has its run and every run stacked on it take what it
    /// gave. Returns whether they did: not where the run was replaced or retired meanwhile, or is
    /// held, as its id says, for what was read is then of no run. An error is the read's, and the
    /// next one makes it again.
    pub fn take(&mut self, read: WireRead) -> Result<bool, ReadError> {
        let WireRead {
            run: id,
            windowed,
            source,
            window,
            made,
            ..
        } = read;
        if windowed {
            let chain = (self.chains.iter_mut()).find(|c| c.id.generation == id.generation);
            if let Some(c) = chain {
                c.source = Some(source);
            }
        } else if let Input::Wire { source: slot, .. } =
            &mut self.analyses[id.analysis.index()].input
        {
            *slot = Some(source);
        }
        let Some(r) = self.run_of_mut(id) else {
            return Ok(false);
        };
        let held = r.held;
        let Some(Hand::Wire(mut lines)) = r.decoder.take() else {
            return Ok(false);
        };
        let read = match made {
            Some(Ok(())) if !held => Ok(true),
            Some(Err(why)) if !held => Err(ReadError { run: id, why }),
            _ => Ok(false),
        };
        let fed = matches!(read, Ok(true));
        lines.take(window, fed);
        if fed {
            self.feed(id, &mut lines);
        }
        if let Some(r) = self.run_of_mut(id) {
            r.decoder = Some(Hand::Wire(lines));
        }
        if fed {
            self.take_due();
        }
        read
    }

    /// Has run `id` take what `lines` was given.
    fn feed(&mut self, id: RunId, lines: &mut Lines) {
        let mut batch = self.batches.pop().unwrap_or_default();
        loop {
            let fed = lines.step(&mut batch);
            let Some(r) = self.run_of_mut(id) else { break };
            r.consumed = r.consumed.max(lines.taken());
            if let Ok(Fed::Reads { taken, .. }) = fed {
                r.edges += taken as u64;
            }
            match fed {
                Ok(Fed::Wants) => break,
                Ok(fed) => self.took(id, &mut batch, fed),
                Err(broke) => {
                    self.admit_items(id, &mut batch, None, false);
                    self.stop(id, broke.into());
                }
            }
            if self.run_of(id).is_none_or(|r| r.stopped.is_some()) {
                break;
            }
        }
        self.batches.push(batch);
    }

    /// Takes what run `id` emitted, and what its input came to, down its chain.
    fn took(&mut self, id: RunId, batch: &mut Batch, fed: Fed) {
        let ends = matches!(fed, Fed::Ends(_));
        let floor = match fed {
            Fed::Reads { floor, .. } => Some(floor),
            _ => None,
        };
        self.admit_items(id, batch, floor, ends);
        let at_most = self.options.recent_at_most;
        let Some(r) = self.run_of_mut(id).filter(|r| r.stopped.is_none()) else {
            return;
        };
        match fed {
            // Those stacked on it had the items as they were admitted, each with a floor of its own.
            Fed::Reads { .. } => return,
            Fed::Cuts { cut, .. } if r.store.open_count() > 0 => {
                r.store.close_rest(cut, batch);
                r.leave_open(batch, cut);
                self.admit_items(id, batch, None, false);
            }
            Fed::Lost(span) => {
                r.lose(span);
                r.settle();
                let held = (r.lost.iter().rev())
                    .take_while(|l| l.end > r.settled)
                    .count();
                if held > at_most {
                    let (at, why) = (span.start, StopReason::TooManyLosses { held, at_most });
                    return self.stop(id, StoppedAt { at, why });
                }
            }
            Fed::Ends(end) => {
                r.finished = Some(end);
                r.frontier = r.frontier.max(end);
                r.settle();
            }
            _ => {}
        }
        for d in self.runs_on(id) {
            self.pass_down(d, fed);
        }
    }

    /// The runs stacked on run `id`.
    fn runs_on(&self, id: RunId) -> Vec<RunId> {
        let stacked = self.slot(id.analysis).downstream.iter();
        let on = |&d: &usize| self.analyses[d].runs().find(|r| r.bound == Some(id));
        stacked.filter_map(on).map(|r| r.id).collect()
    }

    /// Tells stacked run `id` what its upstream's input came to.
    fn pass_down(&mut self, id: RunId, fed: Fed) {
        let Some(r) = self.run_of_mut(id).filter(|r| r.stopped.is_none()) else {
            return;
        };
        let mut hand = r.decoder.take();
        let mut batch = self.batches.pop().unwrap_or_default();
        batch.clear();
        let mut told = Ok(());
        if let Some(Hand::Items(run)) = &mut hand {
            told = match fed {
                Fed::Begins { at } => run.begin(at, &mut batch),
                Fed::Cuts { cut, clear } => run.cut(cut, clear, &mut batch),
                _ => Ok(()),
            };
        }
        if let Some(r) = self.run_of_mut(id) {
            r.decoder = hand;
        }
        match told {
            Ok(()) => self.took(id, &mut batch, fed),
            Err(broke) => self.stop(id, broke.into()),
        }
        self.batches.push(batch);
    }

    /// Admits what run `id` emitted, the last of it where it `ends`, moves its start frontier to
    /// `floor`, and has what is stacked on it take the items. It's stopped at the first that breaks
    /// a rule.
    fn admit_items(&mut self, id: RunId, batch: &mut Batch, floor: Option<Tick>, ends: bool) {
        let a = id.analysis.index();
        // The store holds an item that ends past the input taken, for a checkpoint.
        let to = match ends {
            true => Tick::MAX,
            false => self.chain_consumed(id),
        };
        let below = self.runs_on(id);
        let at_most = self.options.recent_at_most;
        let Slot {
            def,
            resolved,
            run,
            windows,
            ..
        } = &mut self.analyses[a];
        let Some(r) = std::iter::once(run).chain(windows).find(|r| r.id == id) else {
            return;
        };
        let mut refused = None;
        r.store.pass(to);
        if !batch.items.is_empty() {
            let (schema, whole) = (&def.schema, !below.is_empty());
            let (n, fault) = (r.store).admit(schema, resolved, batch, &mut r.seen, whole);
            refused = fault.map(|(k, why)| (batch.items[k], why));
            batch.items.truncate(n);
        }
        if let Some(floor) = floor.filter(|_| refused.is_none()) {
            r.frontier = r.frontier.max(floor);
            r.seen.forget(r.frontier);
        }
        r.settle();
        let (held, frontier) = (r.seen.len(), r.frontier);
        let last = batch.items.last().map_or(frontier, |i| i.given);
        for d in below {
            self.hand_items(id, d, batch);
        }
        if let Some((item, why)) = refused {
            let (at, why) = (item.given, StopReason::Item { id: item.id, why });
            self.stop(id, StoppedAt { at, why });
        } else if held > at_most {
            let why = StopReason::TooManyIds { held, at_most };
            self.stop(id, StoppedAt { at: last, why });
        }
    }

    /// Hands run `up`'s batch to run `id`, stacked on it, in as many calls as that takes.
    fn hand_items(&mut self, up: RunId, id: RunId, items: &Batch) {
        let Input::Upstream { reads, .. } = &self.analyses[id.analysis.index()].input else {
            return;
        };
        let reads = reads.clone();
        let Some(r) = self.run_of_mut(id).filter(|r| r.stopped.is_none()) else {
            return;
        };
        let mut hand = r.decoder.take();
        let mut batch = self.batches.pop().unwrap_or_default();
        if let Some(Hand::Items(run)) = &mut hand {
            let mut from = 0;
            loop {
                batch.clear();
                let took = run.items(&reads, items, from, &mut batch);
                let last = matches!(took, Ok(to) if to >= items.items.len());
                // An item it has yet to take may start before its upstream's frontier.
                let floor = last.then(|| self.floor_on(up, &reads, run.holds()));
                self.admit_items(id, &mut batch, floor, false);
                match took {
                    Ok(to) if to > from || last => from = to,
                    Ok(_) => {
                        let (at, why) = (items.items[from].given, Breach::Lied);
                        self.stop(id, Broke { at, why }.into());
                    }
                    Err(broke) => self.stop(id, broke.into()),
                }
                if last || self.run_of(id).is_none_or(|r| r.stopped.is_some()) {
                    break;
                }
            }
        }
        self.batches.push(batch);
        if let Some(r) = self.run_of_mut(id) {
            r.decoder = hand;
        }
    }

    /// Where the earliest item still to come of a run that reads `reads` of run `up` may start: one
    /// it `holds`, or one it makes of an item `up` has yet to give it.
    fn floor_on(&self, up: RunId, reads: &[Reads], holds: Option<Tick>) -> Tick {
        let Some(u) = self.run_of(up) else {
            return Tick::MIN;
        };
        let waits = |k: KindId| reads.iter().any(|r| r.kind == k && !r.follows);
        let open = u.store.earliest_open_of(waits).unwrap_or(Tick::MAX);
        u.frontier.min(open).min(holds.unwrap_or(Tick::MAX))
    }

    /// Run `id`'s decoder takes no more, nor does what is stacked on it.
    fn stop(&mut self, id: RunId, stopped: StoppedAt) {
        let Some(r) = self.run_of_mut(id).filter(|r| r.stopped.is_none()) else {
            return;
        };
        let at = stopped.at;
        r.stopped = Some(stopped);
        for d in self.runs_on(id) {
            let why = StopReason::Upstream;
            self.stop(d, StoppedAt { at, why });
        }
    }
}

impl Run {
    /// Moves its settlement frontier on, and lets go of the losses before it that no view keeps.
    pub(super) fn settle(&mut self) {
        // Only open items can change, and new ones start at or after the start frontier.
        let settled = (self.store.earliest_open()).map_or(self.frontier, |o| o.min(self.frontier));
        self.settled = self.settled.max(settled);
        let (settled, keep) = (self.settled, &self.store.keep);
        self.lost
            .retain(|l| l.end > settled || keep.iter().any(|k| l.start < k.end && k.start < l.end));
    }

    pub(super) fn lose(&mut self, span: Span) {
        self.lost_total += 1;
        match self.lost.last_mut() {
            Some(last) if last.end == span.start => last.end = span.end,
            _ => self.lost.push(span),
        }
    }

    /// Notes the items of `batch`, which the host closes at `cut`.
    fn leave_open(&mut self, batch: &Batch, cut: Cut) {
        self.left_open_total += batch.items.len() as u64;
        let room = NAMED_AT_MOST.saturating_sub(self.left_open.len());
        let left = batch.items.iter().take(room);
        self.left_open.extend(left.map(|i| LeftOpen {
            id: i.id,
            at: cut.at,
        }));
    }
}
