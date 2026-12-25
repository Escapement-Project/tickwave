//! A wire analysis's input from a recording: the channels bound to its ports, read through the
//! view's exact cursors and merged in exact order on their source's timeline. Blocks come through
//! the recording's cache, so the waveform and a decoder share what either decoded.

use crate::{
    Binding, TickLength,
    host::{Source, SourceError, Window},
    output::Tick,
};
use escapement_tickwave_view::{
    Error, Recording,
    cursor::{Budget, DigitalCursor, Groups, Lanes, Merge, Seen, Told, Until},
    readouts::format_source_interval,
};
use std::sync::{Arc, atomic::AtomicBool};

/// Why channels cannot be bound to a wire analysis's ports.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BindWire {
    #[error("{0}")]
    Read(#[from] Error),
    /// A decoder reads one source's timeline; ports on several sources need exact axis time.
    #[error("channels {0} and {1} come from different sources")]
    Sources(usize, usize),
    /// Two channels of one source moved apart by part of its tick (`Recording::moved`): they
    /// share no timeline, which a decoder reads its ports on.
    #[error(
        "{first} and {second} are moved apart by part of a {tick} tick of their source: a decoder \
         reads them together only moved apart by whole ticks"
    )]
    Apart {
        first: String,
        second: String,
        /// The source's tick, as a readout says it.
        tick: String,
    },
    #[error("more channels than a window numbers ports")]
    TooMany,
    /// Every port left out: a source with nothing to read never ends.
    #[error("no port is bound to a channel")]
    NoChannel,
}

/// How it reads its channels: by the source's own ticks where they are as a finished file has them,
/// and otherwise in exact order.
enum Reads {
    Lanes(Lanes),
    Merge(Merge),
}

/// Channels of one source as a wire analysis's ports, in port order.
pub struct WireSource {
    recording: Arc<Recording>,
    /// Each port's channel, None for a port left out; then the channels read, and each one's port.
    ports: Vec<Option<usize>>,
    channels: Vec<usize>,
    numbers: Vec<u8>,
    reads_by: Option<Reads>,
    /// Where the merge stands: a window that starts elsewhere seeks.
    at: Tick,
    /// Where the first channel to finish ends, on the timeline; None while live.
    end: Option<Tick>,
    groups: Groups,
    seeks: u64,
    reads: u64,
    /// Whether the blocks it reads are kept in the recording's cache: a fork's are, as a window
    /// is read again; the source's own, which a forward pass reads once each, are not, so the
    /// pass leaves the windows' blocks where they are.
    keep: bool,
}

impl WireSource {
    /// A channel for every port.
    pub fn new(recording: Arc<Recording>, channels: Vec<usize>) -> Result<Self, BindWire> {
        Self::with_ports(recording, channels.into_iter().map(Some).collect())
    }

    /// Each port's channel, None for an optional port left out.
    pub fn with_ports(
        recording: Arc<Recording>,
        ports: Vec<Option<usize>>,
    ) -> Result<Self, BindWire> {
        if ports.len() > usize::from(u8::MAX) + 1 {
            return Err(BindWire::TooMany);
        }
        let (numbers, channels): (Vec<u8>, Vec<usize>) = (ports.iter().enumerate())
            .filter_map(|(p, c)| Some((p as u8, (*c)?)))
            .unzip();
        if channels.is_empty() {
            return Err(BindWire::NoChannel);
        }
        // From the header alone: a pass the decode record holds, or one that never runs, reads
        // nothing of the channels.
        let mut end: Option<Tick> = None;
        let mut first: Option<(usize, u32)> = None;
        for &c in &channels {
            let (source, ends) = DigitalCursor::bounds(&recording, c)?;
            match first {
                Some((f, s)) if s != source => {
                    return Err(BindWire::Sources(f, c));
                }
                None => first = Some((c, source)),
                _ => {}
            }
            if let Some(e) = ends {
                end = Some(end.map_or(e, |x| x.min(e)));
            }
        }
        // One timeline: every port mapped from one origin at one rate.
        let first = channels[0];
        let map = recording.mapping(first)?;
        for &c in &channels[1..] {
            let other = recording.mapping(c)?;
            if (other.origin(), other.m()) != (map.origin(), map.m()) {
                let name = |c: usize| recording.channels()[c].name.clone();
                return Err(BindWire::Apart {
                    first: name(first),
                    second: name(c),
                    tick: format_source_interval(1, recording.timebase(), map.m()),
                });
            }
        }
        Ok(Self {
            recording,
            ports,
            channels,
            numbers,
            reads_by: None,
            at: Tick::MIN,
            end,
            groups: Groups::new(),
            seeks: 0,
            reads: 0,
            keep: false,
        })
    }

    /// Where its input ends, for a finished recording.
    pub fn end(&self) -> Option<Tick> {
        self.end
    }

    /// How many reads have not carried on from the last, so that its cursors sought.
    pub fn seeks(&self) -> u64 {
        self.seeks
    }

    /// How many reads it has done.
    pub fn reads(&self) -> u64 {
        self.reads
    }
}

/// Tells `w` of what a merge gave.
fn tell_groups(merge: &Merge, groups: &Groups, numbers: &[u8], w: &mut Window) {
    for g in groups.iter() {
        let Some(at) = merge.timeline(&g) else {
            continue;
        };
        for &(p, seen) in g.seen {
            let Some(&port) = numbers.get(p) else {
                continue;
            };
            match seen {
                Seen::Edge(e) => w.change(at, port, e.level),
                Seen::Known { level, .. } => w.found(at, port, level),
                Seen::Unknown { .. } => w.lost(at, port),
                _ => {}
            }
        }
    }
}

/// A read here runs to its end: a host reads no more at a time than a step takes.
static NEVER: AtomicBool = AtomicBool::new(false);

impl Source for WireSource {
    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(Self {
            recording: self.recording.clone(),
            ports: self.ports.clone(),
            channels: self.channels.clone(),
            numbers: self.numbers.clone(),
            reads_by: None,
            at: Tick::MIN,
            end: self.end,
            groups: self.groups.clone(),
            seeks: 0,
            reads: 0,
            keep: true,
        }))
    }

    /// A finished recording's content id, which a recompressed or compacted copy keeps, and the
    /// channels, each with where it lies on the axis and what it is trimmed to: a copy read shaped
    /// shares the content id. A live recording's identity in this process, since what it holds is
    /// still growing.
    fn binding(&self) -> Binding {
        let rec = &*self.recording;
        // A finished recording by its content's 32 bytes, each below 256; one still being written
        // by its reader's identity after `u64::MAX`. The ports follow either, then each port's
        // mapping's origin and offset, then its trim's ends, the last below the first where it
        // has none: four words for every port, one left out included.
        let id: Vec<u64> = match rec.content_id() {
            Some(c) => c.as_bytes().iter().map(|&b| u64::from(b)).collect(),
            None => vec![u64::MAX, rec.identity()],
        };
        let ports = self.ports.iter().map(|c| c.map_or(u64::MAX, |c| c as u64));
        let placed = self.ports.iter().flat_map(|c| {
            let map = c.and_then(|c| rec.mapping(c).ok());
            map.map_or([u64::MAX; 2], |m| [m.origin() as u64, m.offset() as u64])
        });
        let trims = self.ports.iter().flat_map(|c| {
            let kept = c.and_then(|c| rec.trim(c));
            kept.map_or([1, 0], |k| [k.start as u64, k.end as u64])
        });
        Binding::new(id.into_iter().chain(ports).chain(placed).chain(trims))
    }

    fn ports(&self) -> Vec<bool> {
        self.ports.iter().map(Option::is_some).collect()
    }

    /// Its source's tick: `m` axis ticks, each the reciprocal of the recording's timebase.
    fn tick(&self) -> Option<TickLength> {
        let tb = self.recording.timebase();
        let m = self.recording.mapping(*self.channels.first()?).ok()?.m();
        let (n, d) = (
            u128::from(m.num()) * u128::from(tb.den()),
            u128::from(m.den()) * u128::from(tb.num()),
        );
        let (mut a, mut b) = (n, d);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let g = a.max(1);
        Some(TickLength {
            num: u64::try_from(n / g).ok()?,
            den: u64::try_from(d / g).ok()?,
        })
    }

    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        let rec = &*self.recording;
        let keep = self.keep;
        let reads_by = match &mut self.reads_by {
            Some(r) if self.at == from => r,
            sought => {
                let budget = Budget {
                    keep,
                    ..Budget::LARGE
                };
                let seek = |&c| DigitalCursor::seek_timeline(rec, c, from, &budget, &NEVER);
                let cursors: Result<Vec<_>, _> = self.channels.iter().map(seek).collect();
                let cursors = cursors.map_err(SourceError::new)?;
                self.at = from;
                self.seeks += 1;
                sought.insert(match Lanes::of_plain(rec, &cursors) {
                    Some(lanes) => Reads::Lanes(lanes),
                    None => Reads::Merge(Merge::new(cursors)),
                })
            }
        };
        // Nothing after the first channel's end: the analysis's input ends there.
        let limit = self.end.map_or(upto, |e| upto.min(e.saturating_add(1)));
        // The merge has only the ports with a channel, in their order.
        let mut merged = 0..;
        let level = |c: &Option<usize>| {
            c.and_then(|_| match reads_by {
                Reads::Lanes(l) => l.level(merged.next()?),
                Reads::Merge(m) => m.level(merged.next()?),
            })
        };
        w.begin(upto, self.ports.iter().map(level));
        // A group is what happens at a tick.
        let budget = Budget {
            items: most.max(1),
            block_bytes: u32::MAX,
            keep,
        };
        let reached = match reads_by {
            Reads::Lanes(lanes) => {
                let numbers = &self.numbers;
                let tell = |at, p: usize, told| match told {
                    Told::Change(level) => w.change(at, numbers[p], level),
                    Told::Found(level) => w.found(at, numbers[p], level),
                    Told::Lost => w.lost(at, numbers[p]),
                };
                let reached = lanes.next(rec, limit, budget.items, &budget, &NEVER, tell);
                if reached.is_err() {
                    // Part of it is told: the next read seeks.
                    self.reads_by = None;
                }
                reached
            }
            Reads::Merge(merge) => {
                self.groups.clear();
                let until = Until::Source(limit);
                let b = merge.next_in(rec, until, &budget, &NEVER, &mut self.groups);
                if b.is_ok() {
                    tell_groups(merge, &self.groups, &self.numbers, w);
                }
                b.map(|b| b.reached)
            }
        };
        let reached = reached.map_err(SourceError::new)?;
        self.reads += 1;
        // Past the budget, or a live recording settled short of the window: the window ends
        // where it stopped, and the input's end only where the window reaches it.
        if reached < limit {
            w.upto = reached.max(from);
        }
        self.at = w.upto;
        w.end = self.end.filter(|&e| e < w.upto);
        Ok(())
    }
}
