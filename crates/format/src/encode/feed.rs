//! A recording's channels on their way to a `Writer`. Each holds some of its items. In each round,
//! they give the writer all that lies before one axis tick, a channel at a time, and that tick is
//! promised: the first of those up to which each channel has read, before which no more can come.
//!
//! A block closes between two rounds, so what a round holds is a small part of one, and depends on
//! the recording alone.

use std::collections::VecDeque;
use std::io::Write;

use super::{CopiedBlock, CopiedBlocks, EncodeError, copied_block, drain};
use crate::mapping::Mapping;
use crate::model::{Batch, Break, Gap, Grid, Samples};
use crate::writer::{WriteError, Writer};

/// The most items all the channels hold together. Each has a share by its count, so that what they
/// hold covers about the same time.
const ALL_HELD: u64 = 1 << 18;
/// No channel holds more than a block's size over this, at a byte an edge: a block closes between
/// two rounds, a little past its size.
const BLOCK_PART: usize = 16;
/// The most gaps a channel gives in a round: the writer keeps them until a promise.
const MOST_GAPS: usize = 1 << 16;

/// What a channel's iterator gives, and those of it that are read and haven't gone in.
pub(super) struct Held<T> {
    from: Box<dyn Iterator<Item = T> + Send>,
    items: Vec<T>,
}

impl<T> Held<T> {
    pub fn new(from: Box<dyn Iterator<Item = T> + Send>) -> Self {
        let items = Vec::new();
        Self { from, items }
    }
}

/// `Held` of samples, whichever type a channel's are.
pub(super) trait HeldSamples: Send {
    /// Reads until it holds `room`, or there are no more: how many it read.
    fn read(&mut self, room: usize) -> usize;
    fn batch(&self) -> Batch<'_>;
    fn let_go(&mut self, n: usize);
    /// How many the iterator still gives.
    fn rest(&mut self) -> usize;
}

impl<T: Send> HeldSamples for Held<T>
where
    for<'a> &'a [T]: Into<Batch<'a>>,
{
    fn read(&mut self, room: usize) -> usize {
        let before = self.items.len();
        self.items.extend(self.from.by_ref().take(room - before));
        self.items.len() - before
    }

    fn batch(&self) -> Batch<'_> {
        self.items.as_slice().into()
    }

    fn let_go(&mut self, n: usize) {
        self.items.drain(..n);
    }

    fn rest(&mut self) -> usize {
        self.from.by_ref().count()
    }
}

pub(super) fn held(samples: Samples) -> Box<dyn HeldSamples> {
    match samples {
        Samples::F32(s) => Box::new(Held::new(s)),
        Samples::F64(s) => Box::new(Held::new(s)),
        Samples::U64(_, s) => Box::new(Held::new(s)),
        Samples::I64(_, s) => Box::new(Held::new(s)),
    }
}

/// A channel's items, some of them held, and what goes in between them.
pub(super) enum Items {
    Digital {
        edges: Held<i64>,
        gaps: VecDeque<Gap>,
    },
    Analog {
        samples: Box<dyn HeldSamples>,
        grid: Grid,
        runs: Runs,
    },
    Copied {
        blocks: CopiedBlocks,
        /// The next block, and the number of the one after it.
        next: Option<CopiedBlock>,
        b: usize,
        /// A digital channel's gaps.
        gaps: VecDeque<Gap>,
        /// An analog channel's runs.
        runs: Option<Runs>,
    },
}

impl Items {
    /// A copied channel's, from its first block on.
    pub fn copied(
        blocks: CopiedBlocks,
        next: Option<CopiedBlock>,
        gaps: VecDeque<Gap>,
        runs: Option<Runs>,
    ) -> Self {
        Self::Copied {
            blocks,
            next,
            b: 1,
            gaps,
            runs,
        }
    }
}

/// An analog channel's runs, and the bytes a sample takes in its coding.
pub(super) struct Runs {
    pub first: i64,
    pub lost_before: u64,
    pub breaks: Vec<Break>,
    pub sample_len: usize,
}

struct Stream {
    name: String,
    map: Mapping,
    items: Items,
    /// The items read, and how many the channel promised.
    index: u64,
    count: u64,
    /// The most it holds.
    room: usize,
    /// There are no more to read.
    ended: bool,
}

pub(super) struct Feed {
    channels: Vec<Stream>,
}

impl Feed {
    /// Each channel by its name, its place on the axis, its items and how many it promises.
    pub fn new(
        channels: impl IntoIterator<Item = (String, Mapping, Items, u64)>,
        block_bytes: usize,
    ) -> Self {
        let stream = |(name, map, items, count)| Stream {
            name,
            map,
            items,
            index: 0,
            count,
            room: 0,
            ended: false,
        };
        let mut channels: Vec<_> = channels.into_iter().map(stream).collect();
        let all = channels.iter().map(|s| u128::from(s.count)).sum::<u128>();
        for s in &mut channels {
            // An edge takes a byte at least.
            let len = match &s.items {
                Items::Analog { runs, .. } => runs.sample_len,
                _ => 1,
            };
            let most = (block_bytes / BLOCK_PART / len).clamp(1, 1 << 16);
            let share = u128::from(s.count) * u128::from(ALL_HELD) / all.max(1);
            s.room = (share as usize).clamp(most.min(64), most);
        }
        Self { channels }
    }

    /// Gives `writer` every item, and `out` what it writes.
    pub fn run(mut self, writer: &mut Writer, out: &mut impl Write) -> Result<(), EncodeError> {
        loop {
            self.channels.iter_mut().for_each(Stream::read);
            let ends = self.channels.iter().filter_map(Stream::reach);
            let to = ends.min().unwrap_or(i64::MAX);
            for (c, s) in self.channels.iter_mut().enumerate() {
                s.give(writer, c, to)?;
                s.check_count()?;
            }
            if to == i64::MAX {
                return Ok(drain(writer, out)?);
            }
            writer.promise(to)?;
            drain(writer, out)?;
        }
    }
}

impl Stream {
    /// Reads as many items as there is room for.
    fn read(&mut self) {
        let (held, room): (&mut dyn HeldSamples, _) = match &mut self.items {
            Items::Digital { edges, .. } => (edges, self.room),
            Items::Analog { samples, .. } => (&mut **samples, self.room),
            Items::Copied { .. } => return,
        };
        self.index += held.read(room) as u64;
        self.ended = held.batch().len() < room;
    }

    /// The axis tick before which every item is held; None where that is all of them. The channel
    /// with the first of them gives something, whatever its items are, so the feed gets further.
    fn reach(&self) -> Option<i64> {
        match &self.items {
            Items::Digital { edges, gaps } => {
                let at = |k| self.map.axis_saturating(k);
                let edge = edges.items.last().filter(|_| !self.ended).map(|&k| at(k));
                let gap = gaps.get(MOST_GAPS).map(|g| at(g.from));
                // Not where the first of those lies there too.
                let gap = gap.filter(|&to| at(gaps[0].from) < to);
                edge.into_iter().chain(gap).min()
            }
            Items::Analog { samples, .. } => {
                (!self.ended).then(|| self.sample_tick(samples.batch().len() - 1))
            }
            // The next block goes in whole. The writer refuses a span that is empty.
            Items::Copied { next, .. } => {
                let next = next.as_ref().map(|b| &b.span);
                next.map(|span| span.end.max(span.start.saturating_add(1)))
            }
        }
    }

    /// The axis tick of an analog channel's held sample `i`.
    fn sample_tick(&self, i: usize) -> i64 {
        let Items::Analog {
            samples,
            grid,
            runs,
        } = &self.items
        else {
            unreachable!("only an analog channel holds samples")
        };
        let index = self.index - samples.batch().len() as u64 + i as u64;
        let place = grid.sample_place(runs.first, &runs.breaks, index);
        self.map.axis_place(place, grid.d()).unwrap_or(i64::MAX)
    }

    /// How many of the items held go in before a promise of axis tick `to`: those before it. Where
    /// all that a channel holds lie on `to`, none would, and it would never get further: then all.
    fn before(&self, to: i64) -> usize {
        let (held, tick): (usize, &dyn Fn(usize) -> i64) = match &self.items {
            Items::Digital { edges, .. } => {
                let held = &edges.items;
                (held.len(), &|i| self.map.axis_saturating(held[i]))
            }
            Items::Analog { samples, .. } => (samples.batch().len(), &|i| self.sample_tick(i)),
            Items::Copied { .. } => return 0,
        };
        if to == i64::MAX || held == 0 {
            return held;
        }
        let (mut n, mut past) = (0, held);
        while n < past {
            let mid = (n + past) / 2;
            match tick(mid) < to {
                true => n = mid + 1,
                false => past = mid,
            }
        }
        if n == 0 && tick(held - 1) <= to {
            held
        } else {
            n
        }
    }

    /// Gives `writer` what lies before axis tick `to`, as channel `c`'s: items, with the gaps and
    /// runs that start there, or copied blocks.
    fn give(&mut self, writer: &mut Writer, c: usize, to: i64) -> Result<(), EncodeError> {
        let (n, map) = (self.before(to), &self.map);
        match &mut self.items {
            Items::Digital { edges, gaps } => {
                let mut ready = &edges.items[..n];
                while let Some(g) = gaps.pop_front_if(|g| map.axis_saturating(g.from) < to) {
                    let (before, after) = ready.split_at(ready.partition_point(|&k| k <= g.from));
                    writer.edges(c, before)?;
                    writer.gap(c, g)?;
                    ready = after;
                }
                writer.edges(c, ready)?;
                edges.let_go(n);
            }
            Items::Analog { samples, runs, .. } => {
                let mut index = self.index - samples.batch().len() as u64;
                let mut ready = samples.batch().split_at(n).0;
                while !ready.is_empty() {
                    runs.start(writer, c, index)?;
                    let left = runs.end(index).map_or(u64::MAX, |end| end - index);
                    let (run, after) = ready.split_at(left.min(ready.len() as u64) as usize);
                    writer.samples(c, run)?;
                    index += run.len() as u64;
                    ready = after;
                }
                samples.let_go(n);
            }
            Items::Copied {
                blocks,
                next,
                b,
                gaps,
                runs,
            } => {
                while let Some(block) = next.take_if(|b| b.span.start < to) {
                    // The gaps it lists: each that ends before it does.
                    let end = block.span.end;
                    let listed = |g: &mut Gap| map.axis(g.to).is_none_or(|to| to < end);
                    while let Some(g) = gaps.pop_front_if(listed) {
                        writer.gap(c, g)?;
                    }
                    if let Some(runs) = runs {
                        runs.start_block(writer, c, self.index, &block)?;
                    }
                    writer.copy_block(c, block.span, &block.frame, block.decoded_length)?;
                    self.index = writer.taken(c);
                    *next = copied_block(blocks, *b)?;
                    *b += 1;
                }
                // Those that start in the last block copied, or past it.
                while let Some(g) = gaps.pop_front_if(|g| map.axis_saturating(g.from) < to) {
                    writer.gap(c, g)?;
                }
                self.ended = next.is_none();
            }
        }
        Ok(())
    }

    /// Refuses a channel that has given more items than it promised, or fewer once it has ended.
    fn check_count(&mut self) -> Result<(), EncodeError> {
        if self.index == self.count || self.index < self.count && !self.ended {
            return Ok(());
        }
        let left = match &mut self.items {
            Items::Digital { edges, .. } => edges.rest(),
            Items::Analog { samples, .. } => samples.rest(),
            Items::Copied { .. } => 0,
        };
        Err(EncodeError::Count {
            channel: std::mem::take(&mut self.name),
            promised: self.count,
            delivered: self.index + left as u64,
        })
    }
}

impl Runs {
    /// Starts the run that sample `index` of channel `c` is the first of, if it is.
    fn start(&self, writer: &mut Writer, c: usize, index: u64) -> Result<(), WriteError> {
        if index == 0 {
            return writer.run(c, self.first, self.lost_before);
        }
        match self.breaks.binary_search_by_key(&index, |b| b.index) {
            Ok(b) => {
                let b = self.breaks[b];
                writer.run_at(c, b.tick, b.phase, b.lost)
            }
            Err(_) => Ok(()),
        }
    }

    /// The first sample past `index` that starts a run.
    fn end(&self, index: u64) -> Option<u64> {
        let after = self.breaks.partition_point(|b| b.index <= index);
        self.breaks.get(after).map(|b| b.index)
    }

    /// `start` for the first sample of a copied `block`, which can't hold samples of two runs.
    fn start_block(
        &self,
        writer: &mut Writer,
        c: usize,
        index: u64,
        block: &CopiedBlock,
    ) -> Result<(), WriteError> {
        let n = u64::from(block.decoded_length) / self.sample_len as u64;
        // The block that holds a run's first sample starts it, not an empty one before.
        if n > 0 {
            self.start(writer, c, index)?;
        }
        match self.end(index).filter(|&end| end < index + n) {
            Some(end) => Err(WriteError::Copied {
                channel: writer.declaration().channels[c].name.clone(),
                why: format!("holds samples of two runs, the second from sample {end}"),
            }),
            None => Ok(()),
        }
    }
}
