//! How the host runs a decoder on `contract`, beside those that take turns. It reads a wire
//! decoder's input for it, and hands what that emits to those stacked on it as it comes, so a chain
//! of them has nothing waiting between two steps.

use super::{
    AnalysisId, Bound, Decoder, Delivery, Exchange, Factory, Host, Input, Pause, Refusal, Restorer,
    Run, RunId, StateError, Taken, Window,
    lines::{Fed, Lines},
    turns,
};
use crate::{
    contract::{
        Breach, Broke, Cut, EdgeDecoder, StackedDecoder, WireDecoder,
        run::{Batch, ItemRun, OnEdges, OnFrames, OnItems, Reads, WireRun},
    },
    output::{Id, KindId, Span, Tick},
    schema::Time,
    store::ItemFault,
};
use std::{
    any::Any,
    sync::{Arc, atomic::Ordering::Relaxed},
};

/// A decoder on `contract`, in the place of one that takes turns.
pub(super) struct Carried {
    pub hand: Hand,
    make: Make,
}

pub(super) enum Hand {
    Wire(Box<Lines>),
    Items(Box<dyn ItemRun>),
}

type Make = Arc<dyn Fn(Option<Tick>) -> Hand + Send + Sync>;

/// What puts a decoder on `contract` in a host: `Host::add` takes the factory, and
/// `Host::set_restorer` the restorer.
#[non_exhaustive]
pub struct Makes {
    pub factory: Factory,
    pub restorer: Restorer,
}

/// What makes runs of a [`WireDecoder`].
pub fn frames<D: WireDecoder>() -> Makes {
    makes(|bound| {
        on_wire(bound, |bound, from| {
            Box::new(OnFrames::<D>::new(bound, from))
        })
    })
}

/// What makes runs of an [`EdgeDecoder`].
pub fn edges<D: EdgeDecoder>() -> Makes {
    makes(|bound| {
        on_wire(bound, |bound, from| {
            Box::new(OnEdges::<D>::new(bound, from))
        })
    })
}

/// What makes runs of a [`StackedDecoder`].
pub fn items<D: StackedDecoder>() -> Makes {
    makes(|bound| {
        let bound = bound.clone();
        Arc::new(move |from| Hand::Items(Box::new(OnItems::<D>::new(&bound, from))))
    })
}

fn on_wire(bound: &Bound, run: fn(&Bound, Option<Tick>) -> Box<dyn WireRun>) -> Make {
    let bound = bound.clone();
    Arc::new(move |from| {
        let lines = bound.ports.iter().copied();
        Hand::Wire(Box::new(Lines::new(
            run(&bound, from),
            lines,
            from.unwrap_or(0),
        )))
    })
}

fn makes(make: fn(&Bound) -> Make) -> Makes {
    Makes {
        factory: Box::new(move |bound, from| Box::new(Carried::new(make(bound), from))),
        restorer: Box::new(move |bound, bytes| {
            let made = Carried::restored(make(bound), bytes).map_err(StateError::new)?;
            Ok(Box::new(made))
        }),
    }
}

impl Carried {
    fn new(make: Make, from: Option<Tick>) -> Self {
        Self {
            hand: make(from),
            make,
        }
    }

    fn restored(make: Make, bytes: &[u8]) -> Result<Self, String> {
        let mut made = Self::new(make, None);
        match &mut made.hand {
            Hand::Wire(lines) => lines.load(bytes)?,
            Hand::Items(run) => run.load(bytes)?,
        }
        Ok(made)
    }

    /// Its state's bytes, which hold where its input stands too, or why they wouldn't be read back.
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        let mut out = vec![];
        match &self.hand {
            Hand::Wire(lines) => lines.save(&mut out)?,
            Hand::Items(run) => run.save(&mut out)?,
        }
        Ok(out)
    }

    /// How far a wire decoder took its input.
    #[cfg(feature = "record")]
    pub fn taken(&self) -> Option<Tick> {
        match &self.hand {
            Hand::Wire(lines) => Some(lines.taken()),
            Hand::Items(_) => None,
        }
    }

    pub fn of(decoder: &dyn Decoder) -> Option<&Self> {
        (decoder as &dyn Any).downcast_ref()
    }

    fn of_mut(decoder: &mut dyn Decoder) -> Option<&mut Self> {
        (decoder as &mut dyn Any).downcast_mut()
    }
}

impl Decoder for Carried {
    /// The host never asks for one.
    fn turn(&mut self, _: &mut Exchange<'_>) -> Pause {
        Pause::Input
    }

    fn save(&self) -> Option<Box<dyn Decoder>> {
        let copy = Self::restored(self.make.clone(), &self.bytes().ok()?).ok()?;
        Some(Box::new(copy))
    }

    fn heap_bytes(&self) -> usize {
        self.bytes().map_or(0, |b| b.len())
    }

    fn write_state(&self, out: &mut Vec<u8>) -> bool {
        self.bytes().is_ok_and(|b| {
            out.extend_from_slice(&b);
            true
        })
    }
}

/// Where the host stopped a decoder on `contract`, and why. What it gave before then stands. What
/// is stacked on it stops too, and the rest of its chain goes on.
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
    /// It gives items on and on without its start frontier moving. Where this stops it depends on
    /// how the host cut its input into reads.
    #[error("{held} ids held ahead of its start frontier, past the host's {at_most}")]
    TooManyIds { held: usize, at_most: usize },
    /// It holds back what it loses, on and on: its start frontier stays behind each gap.
    #[error("{held} losses held unsettled, past the host's {at_most}")]
    TooManyLosses { held: usize, at_most: usize },
    #[error("the analysis it's stacked on stopped")]
    Upstream,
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

/// How far past its window's end a window chain reads at first, where the source doesn't say how
/// long its ticks are, and how long that is where it does.
const PAST: Tick = 1 << 16;
const PAST_TIME: Time = Time::us(100);

impl Host {
    /// Where the host stopped analysis `a`'s forward run, and why, where it's one of a decoder on
    /// `contract` that broke a rule, or is stacked on one.
    pub fn stopped(&self, a: AnalysisId) -> Option<&StoppedAt> {
        self.analyses[a.index()].run.stopped.as_ref()
    }

    /// The items analysis `a`'s decoder left open where its input ended, which the host closed
    /// there: the first of them, and how many there were. It's a mistake of the decoder's, which
    /// should have closed them.
    pub fn left_open(&self, a: AnalysisId) -> (&[LeftOpen], u64) {
        let run = &self.analyses[a.index()].run;
        (&run.left_open, run.left_open_total)
    }

    /// How far a window chain over `window` reads on past its end, before it shows that it needs
    /// more.
    pub(super) fn reads_past(&self, root: usize) -> Tick {
        let tick = self.analyses[root].bound.tick();
        tick.and_then(|t| PAST_TIME.ticks(t))
            .map_or(PAST, |t| t.max(1))
    }

    /// Reads on for wire run `id`, and has it and every run stacked on it take what that gives.
    pub(super) fn read_on(&mut self, id: RunId) -> Result<Pause, Refusal> {
        let Some(r) = self.run_of_mut(id) else {
            let current = self.analyses[id.analysis.index()].run.id;
            return Err(self.refuse(Refusal::StaleRun { got: id, current }));
        };
        r.started = true;
        let mut decoder = std::mem::replace(&mut r.decoder, Box::new(Taken));
        let read = match Carried::of_mut(&mut *decoder).map(|c| &mut c.hand) {
            Some(Hand::Wire(lines)) => self.read_window(id, lines).map(|window| {
                if let Some(w) = window {
                    lines.read(w);
                    self.feed(id, lines);
                }
            }),
            _ => Ok(()),
        };
        if let Some(r) = self.run_of_mut(id) {
            r.decoder = decoder;
        }
        read.map_err(|why| self.refuse(why))?;
        Ok(match self.run_of(id).and_then(|r| r.finished) {
            Some(_) => Pause::Finished,
            None => Pause::Input,
        })
    }

    /// Reads the next window of run `id`'s input. None where an interrupt stopped it.
    fn read_window(&mut self, id: RunId, lines: &Lines) -> Result<Option<Window>, Refusal> {
        let a = id.analysis.index();
        let (from, most) = lines.wants();
        let chain = (self.chains.iter()).position(|c| c.id.generation == id.generation);
        let far = chain.map_or(Tick::MAX, |k| {
            // Twice as far past the window's end each time, for an item that ends far beyond it.
            let end = self.chains[k].window.end;
            let past = from.saturating_sub(end).max(self.reads_past(a));
            from.max(end).saturating_add(past)
        });
        let Some(interrupt) = self.run_of(id).map(|r| r.interrupt.clone()) else {
            return Ok(None);
        };
        let source = match (chain, &mut self.analyses[a].input) {
            (Some(k), _) => &mut self.chains[k].source,
            (None, Input::Wire(source)) => source,
            (None, Input::Upstream { .. }) => return Ok(None),
        };
        match source.window(from, far, most, &interrupt) {
            Ok(Some(mut w)) => {
                w.end = w.end.map(|e| e.max(from));
                Ok(Some(w))
            }
            Ok(None) => {
                interrupt.store(false, Relaxed);
                self.stats.cancelled_reads += 1;
                Ok(None)
            }
            Err(e) => {
                let why = format!("{e}: {}", e.inner());
                Err(Refusal::Read { run: id, why })
            }
        }
    }

    /// Has run `id` take what `lines` was given.
    fn feed(&mut self, id: RunId, lines: &mut Lines) {
        let mut batch = self.batches.pop().unwrap_or_default();
        loop {
            let fed = lines.step(&mut batch);
            let Some(r) = self.run_of_mut(id) else { break };
            r.consumed = r.consumed.max(lines.taken());
            if let Ok(Fed::Reads { taken, .. }) = fed {
                r.observed += taken as u64;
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
        let ends = matches!(fed, Fed::Ends { .. });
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
            Fed::Lost { span, .. } => {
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
            Fed::Ends { end, .. } => {
                r.finished = Some(end);
                r.frontier = r.frontier.max(end);
                r.settle();
            }
            _ => {}
        }
        for d in self.analyses[id.analysis.index()].downstream.clone() {
            let Some((below, on_contract)) = self.bound_to(d, id).map(|r| (r.id, r.on_contract))
            else {
                continue;
            };
            if on_contract {
                self.pass_down(below, fed);
                continue;
            }
            // One that takes turns hears of a stretch's end where input is lost after it.
            let unfinished = |clear: Tick, at: Tick| (clear < at).then_some(clear);
            let told = match fed {
                Fed::Lost { span, clear } => Delivery::Lost {
                    from: id,
                    batch: 0,
                    span,
                    unfinished: unfinished(clear, span.start),
                },
                Fed::Ends { end, clear } => Delivery::End {
                    from: id,
                    end,
                    unfinished: unfinished(clear, end),
                },
                _ => continue,
            };
            // Its run was bound to this one a moment ago.
            let _ = self.deliver(d, told);
        }
    }

    /// Tells stacked run `id` what its upstream's input came to.
    fn pass_down(&mut self, id: RunId, fed: Fed) {
        let Some(r) = self.run_of_mut(id).filter(|r| r.stopped.is_none()) else {
            return;
        };
        let mut decoder = std::mem::replace(&mut r.decoder, Box::new(Taken));
        let mut batch = self.batches.pop().unwrap_or_default();
        batch.clear();
        let mut told = Ok(());
        if let Some(Hand::Items(run)) = Carried::of_mut(&mut *decoder).map(|c| &mut c.hand) {
            told = match fed {
                Fed::Begins { at } => run.begin(at, &mut batch),
                Fed::Cuts { cut, clear } => run.cut(cut, clear, &mut batch),
                _ => Ok(()),
            };
        }
        if let Some(r) = self.run_of_mut(id) {
            r.decoder = decoder;
        }
        match told {
            Ok(()) => self.took(id, &mut batch, fed),
            Err(broke) => self.stop(id, broke.into()),
        }
        self.batches.push(batch);
    }

    /// Admits what run `id` emitted, the last of it where it `ends`, moves its start frontier to
    /// `floor`, and has what is stacked on it take the items. It's stopped at the first that breaks a
    /// rule.
    fn admit_items(&mut self, id: RunId, batch: &mut Batch, floor: Option<Tick>, ends: bool) {
        let a = id.analysis.index();
        // The store holds an item that ends past the input taken, for a checkpoint.
        let to = match ends {
            true => Tick::MAX,
            false => self.chain_consumed(id),
        };
        let below: Vec<(usize, RunId, bool)> = (self.analyses[a].downstream.iter())
            .filter_map(|&d| self.bound_to(d, id).map(|r| (d, r.id, r.on_contract)))
            .collect();
        let at_most = self.options.recent_at_most;
        let slot = &mut self.analyses[a];
        let Some(r) = std::iter::once(&mut slot.run)
            .chain(&mut slot.windows)
            .find(|r| r.id == id)
        else {
            return;
        };
        let before = (r.frontier, r.settled);
        let (mut n, mut refused) = (0, None);
        r.store.pass(to);
        let seq = r.next_batch;
        if !batch.items.is_empty() {
            let whole = below.iter().any(|b| b.2);
            let schema = &slot.def.schema;
            (n, refused) = (r.store).admit(schema, &slot.resolved, batch, &mut r.seen, whole);
            batch.items.truncate(n);
            r.next_batch += 1;
            self.stats.admitted += 1;
            self.stats.peak_batch = self.stats.peak_batch.max(n);
        }
        if let Some(floor) = floor.filter(|_| refused.is_none()) {
            r.frontier = r.frontier.max(floor);
            r.seen.forget(r.frontier);
        }
        r.peak_recent = r.peak_recent.max(r.seen.len());
        r.settle();
        let held = r.seen.len();
        let (after, provisional) = ((r.frontier, r.settled), r.provisional);
        for &(_, d, on_contract) in &below {
            if on_contract {
                self.hand_items(id, d, batch);
            }
        }
        if below.iter().any(|b| !b.2) {
            let mut closed = false;
            if n > 0 {
                let ops = turns::ops(batch, &self.analyses[a].def.schema);
                closed = self.fan_out(a, id, seq, ops, &[], &[]).unwrap_or(false);
            }
            let _ = self.tell_frontier(id, before, after, provisional, closed);
        }
        if let Some((item, why)) = refused {
            let at = item.anchor;
            let why = StopReason::Item { id: item, why };
            self.stop(id, StoppedAt { at, why });
        } else if held > at_most {
            let at = after.0;
            let why = StopReason::TooManyIds { held, at_most };
            self.stop(id, StoppedAt { at, why });
        }
    }

    /// Hands run `up`'s batch to run `id`, stacked on it, in as many calls as that takes.
    fn hand_items(&mut self, up: RunId, id: RunId, items: &Batch) {
        let reads = self.analyses[id.analysis.index()].reads.clone();
        let Some(r) = self.run_of_mut(id).filter(|r| r.stopped.is_none()) else {
            return;
        };
        let mut decoder = std::mem::replace(&mut r.decoder, Box::new(Taken));
        let mut batch = self.batches.pop().unwrap_or_default();
        if let Some(Hand::Items(run)) = Carried::of_mut(&mut *decoder).map(|c| &mut c.hand) {
            let mut from = 0;
            loop {
                batch.clear();
                let took = run.items(&reads, items, from, &mut batch);
                let last = took.is_ok_and(|to| to >= items.items.len());
                // An item it has yet to take may start before its upstream's frontier.
                let floor = last.then(|| self.floor_on(up, &reads, run.holds()));
                self.admit_items(id, &mut batch, floor, false);
                match took {
                    Ok(to) if to > from || last => from = to,
                    Ok(_) => {
                        let (at, why) = (items.items[from].start, Breach::Lied);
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
        let input = self.run_of(up).map_or(Tick::MIN, |u| u.frontier);
        if let Some(r) = self.run_of_mut(id) {
            r.decoder = decoder;
            r.input = r.input.max(input);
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
        for d in self.analyses[id.analysis.index()].downstream.clone() {
            if let Some(d) = self.bound_to(d, id).map(|r| r.id) {
                let why = StopReason::Upstream;
                self.stop(d, StoppedAt { at, why });
            }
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
        self.lost_end = span.end;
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
