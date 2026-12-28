//! A digital channel's cursor.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use escapement_tickwave_format::decode::BlockChannel;
use escapement_tickwave_format::header::ChannelKind as HeaderKind;
use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::Gap;

use super::cut::{Cut, CutPos, Stage};
use super::lists::{self, More};
use super::{
    Batch, Budget, Edge, Exact, Held, Seen, Settled, Until, block_at, corrupt, hold, items_of,
    last_block, moved_batch, moved_error, place_of, promise_of, source_of, walk,
};
use crate::read::{NEVER, check};
use crate::recording::{Error, Place, Recording, Revision, Store};

#[derive(Clone, Copy, Debug)]
struct Boundary {
    source_tick: i64,
    axis: i64,
    level: Option<bool>,
}

/// What the recording states of a digital channel, apart from its gaps: its start and a finished
/// file's end in source ticks, and a finished file's count of edges.
struct Facts {
    initial: bool,
    start: i64,
    map: Mapping,
    end: Option<i64>,
    edges: Option<u64>,
}

fn facts(rec: &Recording, c: usize) -> Result<Facts, Error> {
    let Place::Digital {
        initial,
        source_start,
        map,
        ..
    } = place_of(rec, c)?
    else {
        return Err(Error::NoChannel(c));
    };
    let (end, edges) = match &rec.store {
        Store::Finished(f) => match f.footer().header.channels.get(c).map(|ch| &ch.data) {
            Some(HeaderKind::Digital { end, edges, .. }) => (Some(*end), Some(*edges)),
            _ => return Err(Error::NoChannel(c)),
        },
        #[cfg(feature = "live")]
        Store::Live(_) => (None, None),
    };
    Ok(Facts {
        initial: *initial,
        start: *source_start,
        map: *map,
        end,
        edges,
    })
}

/// Where digital channel `c`, starting at source tick `start`, is settled to; None for a
/// finished file's. A writer takes an edge at its promise or later and at the last edge's source
/// tick or later, past the last gap, and a gap from past the last edge and the last gap's end,
/// or from the channel's start before either.
#[cfg_attr(
    not(feature = "live"),
    expect(
        unused_variables,
        reason = "only a live recording's blocks are read for it"
    )
)]
fn settled(
    rec: &Recording,
    c: usize,
    start: i64,
    map: &Mapping,
    cancel: &AtomicBool,
) -> Result<Option<Settled>, Error> {
    let Some(promise) = promise_of(rec, c)? else {
        return Ok(None);
    };
    let (edge, gap): (Option<i64>, Option<i64>) = match &rec.store {
        Store::Finished(_) => (None, None),
        #[cfg(feature = "live")]
        Store::Live(live) => (
            last_edge(rec, c, cancel)?,
            lists::live_last_gap(rec, live, c)?.map(|g| g.to),
        ),
    };
    let edges_from = map
        .first_at(promise)
        .max(edge.unwrap_or(start))
        .max(gap.map_or(i64::MIN, |to| to.saturating_add(1)));
    let gaps_from = edge.max(gap).map_or(start, |t| t.saturating_add(1));
    let source = edges_from.min(gaps_from);
    Ok(Some(Settled {
        source,
        axis: map.axis_saturating(source),
    }))
}

/// Live channel `c`'s last edge's source tick, from the last of its blocks that holds any.
#[cfg(feature = "live")]
fn last_edge(rec: &Recording, c: usize, cancel: &AtomicBool) -> Result<Option<i64>, Error> {
    for at in rec.blocks.get(c).into_iter().flatten().rev() {
        let items = items_of(rec, c, at, true, cancel)?;
        if items.1 > 0 {
            let h = hold(rec, c, at, items, true, &Budget::LARGE, cancel)?;
            return Ok(h.block.data.source_ticks().and_then(|s| s.last().copied()));
        }
    }
    Ok(None)
}

#[derive(Clone)]
struct DigitalPos {
    next: u64,
    /// The boundaries read so far and not yet passed; `boundary` is the next.
    bounds: Arc<Vec<Boundary>>,
    boundary: usize,
    /// Where the gaps after those read come from.
    more: More,
    level: Option<bool>,
    /// The block holding edge `next`, where the cursor holds it.
    held: Option<Held>,
    /// A tick at or before the block holding edge `next`, where a walk to it starts.
    from: i64,
    /// The recording's revision the held block is of: a live recording's open block grows.
    revision: Revision,
}

/// A digital channel's observations from a place on, resumable by ordinal. Its gaps come a list
/// page at a time.
#[derive(Clone)]
pub struct DigitalCursor {
    channel: usize,
    source: u32,
    /// The channel's mapping, which it reads its ticks by.
    unmoved: Mapping,
    /// The channel's start, in source ticks.
    start: i64,
    /// A finished file's channel's end.
    end: Option<Boundary>,
    pos: DigitalPos,
    /// The channel's move: the cursor reads the channel's ticks unmoved, and gives them moved.
    shift: i64,
    /// The channel's mapping, with the move: what the cursor gives times and its timeline by.
    map: Mapping,
    /// Where it stands in the channel's cut, where that is trimmed.
    cut: Option<CutPos>,
}

fn gap_bounds(gaps: &[Gap], map: &Mapping, out: &mut Vec<Boundary>) {
    for g in gaps {
        out.push(Boundary {
            source_tick: g.from,
            axis: map.axis_saturating(g.from),
            level: None,
        });
        out.push(Boundary {
            source_tick: g.to,
            axis: map.axis_saturating(g.to),
            level: Some(g.level),
        });
    }
}

/// A bound's tick on the timeline, and the level from there; None where it isn't known.
pub(super) type At = (i64, Option<bool>);

impl DigitalCursor {
    /// Digital channel `channel`'s source, and where a finished file's channel ends on the source's
    /// timeline: what `source` and `end` say of a cursor on it, read from the header alone.
    pub fn bounds(rec: &Recording, channel: usize) -> Result<(u32, Option<i64>), Error> {
        let f = facts(rec, channel)?;
        let offset = rec.moved_mapping(channel, f.map).offset();
        let end = match rec.cut(channel) {
            Some(cut) => Some(Self::cut_end(rec, channel, cut, &f, &NEVER)?),
            None => f.end,
        };
        let end = end.map(|e| e.saturating_add(offset));
        Ok((source_of(rec, channel), end))
    }

    /// Where trimmed channel `c`'s level is last known: where its cut or its own data ends, or at
    /// the start of a gap that reaches that.
    fn cut_end(
        rec: &Recording,
        c: usize,
        cut: &Cut,
        f: &Facts,
        cancel: &AtomicBool,
    ) -> Result<i64, Error> {
        if let Some(&end) = cut.end.get() {
            return Ok(end);
        }
        let known = f.end.unwrap_or(cut.to).min(cut.to).max(cut.from);
        let gaps = lists::gaps_at(rec, c, f.map.axis_saturating(known), &f.map, cancel)?.list;
        let last = gaps.partition_point(|g| g.from < known).checked_sub(1);
        let end = match last.map(|k| gaps[k]).filter(|g| g.to >= known) {
            Some(g) => g.from.max(cut.from),
            None => known,
        };
        Ok(*cut.end.get_or_init(|| end))
    }

    /// How many edges digital channel `c`'s cut keeps, counted by the ordinals at its ends.
    pub(crate) fn kept_edges(rec: &Recording, c: usize, cut: &Cut) -> Result<u64, Error> {
        if let Some(&n) = cut.edges.get() {
            return Ok(n);
        }
        let end = Self::cut_end(rec, c, cut, &facts(rec, c)?, &NEVER)?;
        let at = |k: i64| -> Result<u64, Error> {
            Ok(Self::seek_source(rec, c, k, &Budget::LARGE, &NEVER)?
                .pos
                .next)
        };
        let n = at(end)?.saturating_sub(at(cut.from)?);
        Ok(*cut.edges.get_or_init(|| n))
    }

    /// A cursor at the first observation at or after axis tick `t`, and the level there. On a
    /// live recording `t` must be settled, else `Error::Unsettled`.
    pub fn seek(
        rec: &Recording,
        channel: usize,
        t: i64,
        budget: &Budget,
        cancel: &AtomicBool,
    ) -> Result<Self, Error> {
        let d = rec.shift(channel);
        let cur = Self::seek_at(rec, channel, t.saturating_sub(d), budget, cancel);
        Ok(cur.map_err(|e| moved_error(e, d))?.moved_by(rec))
    }

    /// `seek` to axis tick `t` of the channel's data unmoved, on a cursor that gives its ticks
    /// unmoved.
    fn seek_at(
        rec: &Recording,
        channel: usize,
        t: i64,
        budget: &Budget,
        cancel: &AtomicBool,
    ) -> Result<Self, Error> {
        match rec.cut(channel) {
            Some(cut) => Self::seek_cut(rec, channel, cut, t, budget, cancel),
            None => Self::seek_whole(rec, channel, t, budget, cancel),
        }
    }

    /// `seek_at` in the channel's cut.
    #[cold]
    #[inline(never)]
    fn seek_cut(
        rec: &Recording,
        channel: usize,
        cut: &Cut,
        t: i64,
        budget: &Budget,
        cancel: &AtomicBool,
    ) -> Result<Self, Error> {
        let f = facts(rec, channel)?;
        let end = Self::cut_end(rec, channel, cut, &f, cancel)?;
        let axis = |k: i64| f.map.axis_saturating(k);
        let (mut cur, stage) = if t <= axis(cut.from) {
            let mut cur = Self::seek_source(rec, channel, cut.from, budget, cancel)?;
            let level = cur.pos.level.take();
            (cur, Stage::Before(level))
        } else if t <= axis(end) {
            let cur = Self::seek_whole(rec, channel, t, budget, cancel)?;
            (cur, Stage::Inside)
        } else {
            let mut cur = Self::seek_source(rec, channel, end, budget, cancel)?;
            cur.pos.level = None;
            (cur, Stage::After)
        };
        cur.cut = Some(CutPos {
            from: cut.from,
            end,
            stage,
        });
        Ok(cur)
    }

    /// A cursor on the channel as the file has it, unmoved, at the first observation at or after
    /// source tick `k`.
    fn seek_source(
        rec: &Recording,
        channel: usize,
        k: i64,
        budget: &Budget,
        cancel: &AtomicBool,
    ) -> Result<Self, Error> {
        let map = facts(rec, channel)?.map;
        let mut cur = Self::seek_whole(rec, channel, map.axis_saturating(k), budget, cancel)?;
        // Source ticks before `k` can share its axis tick.
        let u = Until::Source(k.saturating_add(map.offset()));
        loop {
            let b = cur.run(rec, u, budget, cancel, &mut Vec::new())?;
            if b.reached >= u.limit() || b.taken == 0 {
                return Ok(cur);
            }
        }
    }

    /// `seek_at` on the channel as the file has it.
    fn seek_whole(
        rec: &Recording,
        channel: usize,
        t: i64,
        budget: &Budget,
        cancel: &AtomicBool,
    ) -> Result<Self, Error> {
        check(cancel)?;
        let c = channel;
        let f = facts(rec, c)?;
        let t = t.max(0);
        if let Some(s) = settled(rec, c, f.start, &f.map, cancel)?
            && t > s.axis
        {
            return Err(Error::Unsettled {
                channel: c,
                at: t,
                settled: s.axis,
            });
        }
        let map = f.map;
        let window = lists::gaps_at(rec, c, t, &map, cancel)?;
        let end = f.end.map(|e| Boundary {
            source_tick: e,
            axis: map.axis_saturating(e),
            level: None,
        });
        // The channel's start comes before any gap. Where a gap starts there, the level is
        // unknown from the start.
        let mut bounds = Vec::with_capacity(2 * window.list.len() + 2);
        if window.first && !window.list.first().is_some_and(|g| g.from == f.start) {
            bounds.push(Boundary {
                source_tick: f.start,
                axis: map.axis_saturating(f.start),
                level: Some(f.initial),
            });
        }
        gap_bounds(&window.list, &map, &mut bounds);
        if window.more == More::Done
            && let Some(end) = end
        {
            bounds.push(end);
        }
        let passed = bounds.partition_point(|b| b.axis < t);
        let last = passed.checked_sub(1).and_then(|i| bounds.get(i)).copied();
        let mut pos = DigitalPos {
            next: f.edges.unwrap_or(0),
            bounds: Arc::new(bounds),
            boundary: passed,
            more: window.more,
            level: last.and_then(|b| b.level),
            held: None,
            from: t,
            revision: rec.revision,
        };
        // The block holding `t`; on a live recording past its blocks, its last, and on a finished
        // one at its length, where a channel known to there ends, the last too.
        let at = match block_at(rec, c, t, cancel)? {
            None if t == rec.length && f.end.is_some() && pos.level.is_some() => {
                block_at(rec, c, t - 1, cancel)?
            }
            at => at.or_else(|| last_block(rec, c)),
        };
        if let Some(at) = at {
            let items = items_of(rec, c, &at, true, cancel)?;
            let held = hold(rec, c, &at, items, true, budget, cancel)?;
            let BlockChannel::Digital {
                initial: level_at_start,
                edges: axes,
                source,
            } = &held.block.data
            else {
                return Err(Error::NoChannel(c));
            };
            let sources = source.as_deref().unwrap_or(axes);
            let lo = axes.partition_point(|&a| a < t);
            let before = sources.get(..lo).unwrap_or_default();
            pos.next = held.first.saturating_add(lo as u64);
            // A block's level bit carries the level from before a gap to the gap's end, which
            // sets it: a boundary in the block, before `t`, overrides it. Edges at a boundary's
            // tick come after it: the channel's start, where edges can lie, comes first.
            pos.level = match last {
                None | Some(Boundary { level: None, .. }) => None,
                Some(Boundary {
                    level: Some(l),
                    source_tick,
                    axis,
                }) if axis >= at.start => {
                    let after = before.iter().filter(|&&s| s >= source_tick).count();
                    Some(l ^ (after % 2 == 1))
                }
                Some(_) => Some(*level_at_start ^ (lo % 2 == 1)),
            };
            pos.from = held.start;
            pos.held = Some(held);
        }
        Ok(Self {
            channel: c,
            source: source_of(rec, c),
            unmoved: map,
            start: f.start,
            end,
            pos,
            shift: 0,
            map,
            cut: None,
        })
    }

    /// It, giving its ticks moved as `rec` moves its channel.
    fn moved_by(mut self, rec: &Recording) -> Self {
        self.shift = rec.shift(self.channel);
        self.map = rec.moved_mapping(self.channel, self.unmoved);
        self
    }

    /// A cursor at the first observation at or after `u` on the source's timeline. On a live
    /// recording `u` must be settled, else `Error::Unsettled`.
    pub fn seek_timeline(
        rec: &Recording,
        channel: usize,
        u: i64,
        budget: &Budget,
        cancel: &AtomicBool,
    ) -> Result<Self, Error> {
        let f = facts(rec, channel)?;
        let d = rec.shift(channel);
        let k = u.saturating_sub(rec.moved_mapping(channel, f.map).offset());
        let t = f.map.axis_saturating(k);
        if let Some(s) = settled(rec, channel, f.start, &f.map, cancel)?
            && k > s.source
        {
            return Err(moved_error(
                Error::Unsettled {
                    channel,
                    at: t,
                    settled: s.axis,
                },
                d,
            ));
        }
        let cur = Self::seek_at(rec, channel, t, budget, cancel);
        let mut cur = cur.map_err(|e| moved_error(e, d))?.moved_by(rec);
        // Seeking by axis tick can land on an earlier source tick that shares it.
        let mut skipped = Vec::new();
        loop {
            skipped.clear();
            let b = cur.next_in(rec, Until::Source(u), budget, cancel, &mut skipped)?;
            if b.reached >= u || b.taken == 0 {
                return Ok(cur);
            }
        }
    }

    pub fn channel(&self) -> usize {
        self.channel
    }

    /// The revision of the recording it was made from that it last read.
    pub(crate) fn revision(&self) -> crate::recording::Revision {
        self.pos.revision
    }

    /// The channel's source, by its index among the recording's sources.
    pub fn source(&self) -> u32 {
        self.source
    }

    pub fn map(&self) -> Mapping {
        self.map
    }

    /// Where a finished file's channel ends, on the source's timeline; None on a live
    /// recording, whose writer states it only when it finishes.
    pub fn end(&self) -> Option<i64> {
        let end = match self.cut {
            Some(cut) => Some(cut.end),
            None => self.end.map(|b| b.source_tick),
        };
        end.map(|k| self.timeline(k))
    }

    /// The level after the last observation reported; None where it is not known.
    pub fn level(&self) -> Option<bool> {
        self.pos.level
    }

    /// The ordinal of the next edge, among the file's.
    pub fn next_ordinal(&self) -> u64 {
        self.pos.next
    }

    /// Edge `e`'s exact axis time.
    pub fn exact(&self, e: &Edge) -> Exact {
        self.exact_tick(e.source_tick)
    }

    /// Source tick `k`'s exact axis time.
    pub fn exact_tick(&self, k: i64) -> Exact {
        let den = u128::from(self.map.m().den());
        // Any source tick's fits 128 bits under a mapping a header allows.
        let num = self.map.axis_time(i128::from(k), 1).unwrap_or(if k < 0 {
            i128::MIN
        } else {
            i128::MAX
        });
        Exact::new(num, den).unwrap_or(Exact::whole(self.map.axis_saturating(k)))
    }

    /// The exact axis time of a place `units / d` of the source's ticks; None for `d` 0, or a
    /// time past 128 bits.
    pub fn exact_place(&self, units: i128, d: u64) -> Option<Exact> {
        let num = self.map.axis_time(units, d)?;
        Exact::new(num, u128::from(d) * u128::from(self.map.m().den()))
    }

    /// Source tick `k` on the source's timeline: moved by the channel's offset, and by its move
    /// where that is on the timeline (`Recording::moved`).
    pub fn timeline(&self, k: i64) -> i64 {
        k.saturating_add(self.map.offset())
    }

    /// Observations before axis tick `until`, at most the budget's, appended to `out`.
    pub fn next(
        &mut self,
        rec: &Recording,
        until: i64,
        budget: &Budget,
        cancel: &AtomicBool,
        out: &mut Vec<Seen>,
    ) -> Result<Batch, Error> {
        self.next_in(rec, Until::Axis(until), budget, cancel, out)
    }

    /// Observations before `until`, at most the budget's, appended to `out`; `reached` is in
    /// `until`'s terms. Cancelled or refused, the cursor stays where it was and `out` as it was.
    pub fn next_in(
        &mut self,
        rec: &Recording,
        until: Until,
        budget: &Budget,
        cancel: &AtomicBool,
        out: &mut Vec<Seen>,
    ) -> Result<Batch, Error> {
        if self.shift != 0 || self.cut.is_some() {
            return self.next_shaped(rec, until, budget, cancel, out);
        }
        let mark = out.len();
        let r = self.run(rec, until, budget, cancel, out);
        if r.is_err() {
            out.truncate(mark);
        }
        r
    }

    /// `next_in` on a moved or trimmed channel: read unmoved, in its cut where it has one, then
    /// moved. Out of line, so the read that `Merge::run` inlines carries none of the shape's work.
    #[cold]
    #[inline(never)]
    fn next_shaped(
        &mut self,
        rec: &Recording,
        until: Until,
        budget: &Budget,
        cancel: &AtomicBool,
        out: &mut Vec<Seen>,
    ) -> Result<Batch, Error> {
        let mark = out.len();
        let back = until.back(self.shift);
        let r = match self.cut {
            None => self.run(rec, back, budget, cancel, out),
            Some(cut) => {
                let pos = self.pos.clone();
                let r = self.run_cut(rec, cut, back, budget, cancel, out);
                if r.is_err() {
                    (self.pos, self.cut) = (pos, Some(cut));
                }
                r
            }
        };
        if r.is_err() {
            out.truncate(mark);
        }
        moved_batch(r, until, out, mark, self.shift)
    }

    /// `run` in the channel's cut: its start with the level there, the file's observations up to
    /// its end, then its end. On an error the caller puts back `pos` and `cut`.
    fn run_cut(
        &mut self,
        rec: &Recording,
        mut cut: CutPos,
        until: Until,
        budget: &Budget,
        cancel: &AtomicBool,
        out: &mut Vec<Seen>,
    ) -> Result<Batch, Error> {
        let (map, offset, limit) = (self.unmoved, self.map.offset(), until.limit());
        let key = |k: i64| until.key(map.axis_saturating(k), k, offset);
        let mut taken = 0;
        // The level at source tick `$k`, reported; or the batch ends before it, at the bound or with
        // its budget spent.
        macro_rules! offer {
            ($k:expr, $level:expr) => {{
                let (source_tick, level): (i64, Option<bool>) = ($k, $level);
                let axis = map.axis_saturating(source_tick);
                if key(source_tick) >= limit {
                    let reached = limit;
                    return Ok(Batch { taken, reached });
                }
                if taken >= budget.items {
                    let reached = key(source_tick);
                    return Ok(Batch { taken, reached });
                }
                out.push(match level {
                    Some(level) => Seen::Known {
                        source_tick,
                        axis,
                        level,
                    },
                    None => Seen::Unknown { source_tick, axis },
                });
                self.pos.level = level;
                taken += 1;
            }};
        }
        if let Stage::Before(level) = cut.stage {
            // A gap's own bound at the cut's start says the level there; one known nowhere is
            // known, low, up to its end, as a channel the instrument never knew is.
            let at_start = self.bound_at(rec, cut.from, cancel)?;
            match cut.end == cut.from {
                true => offer!(cut.from, Some(false)),
                false if !at_start => offer!(cut.from, level),
                false => {}
            }
            cut.stage = Stage::Inside;
            self.cut = Some(cut);
        }
        if cut.stage == Stage::Inside {
            // Past the cut's end, the read stops there. By source ticks: some before it can share
            // its axis tick.
            let end = Until::Source(cut.end.saturating_add(offset));
            let past = key(cut.end) < limit;
            let inner = Budget {
                items: budget.items.saturating_sub(taken),
                ..*budget
            };
            let until = if past { end } else { until };
            let b = self.run(rec, until, &inner, cancel, out)?;
            taken += b.taken;
            if !past {
                return Ok(Batch {
                    taken,
                    reached: b.reached,
                });
            }
            if b.reached < end.limit() {
                let reached = key(b.reached.saturating_sub(offset));
                return Ok(Batch { taken, reached });
            }
            offer!(cut.end, None);
            cut.stage = Stage::After;
            self.cut = Some(cut);
        }
        Ok(Batch {
            taken,
            reached: limit,
        })
    }

    /// Whether the next of the file's own bounds lies at source tick `k`.
    fn bound_at(&mut self, rec: &Recording, k: i64, cancel: &AtomicBool) -> Result<bool, Error> {
        let mut p = self.pos.clone();
        let next = self.bound(rec, &mut p, &mut false, cancel)?;
        self.pos = p;
        Ok(next.is_some_and(|b| b.source_tick == k))
    }

    fn run(
        &mut self,
        rec: &Recording,
        until: Until,
        budget: &Budget,
        cancel: &AtomicBool,
        out: &mut Vec<Seen>,
    ) -> Result<Batch, Error> {
        let c = self.channel;
        let settled = settled(rec, c, self.start, &self.unmoved, cancel)?;
        let offset = self.map.offset();
        let limit = until.cap(settled, offset);
        let mut p = self.pos.clone();
        if !p.revision.same_recording(rec.revision) {
            return Err(Error::OtherRecording);
        }
        if p.revision != rec.revision {
            if let Some(h) = p.held.take() {
                p.from = h.start;
            }
            p.revision = rec.revision;
        }
        // Once a call finds no next edge, or no gap past those read, it doesn't look again.
        let (mut edges_done, mut gaps_done) = (false, false);
        let mut taken = 0;
        let reached = loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let edge = match edges_done {
                true => None,
                false => self.peek(rec, &mut p, budget, cancel)?,
            };
            edges_done = edge.is_none();
            let bound = self.bound(rec, &mut p, &mut gaps_done, cancel)?;
            // The channel's start at an edge's tick comes first: the edge changes the level the
            // start states. No edge lies at a gap's ticks (FORMAT.md, "Gaps").
            let (boundary, axis, s) = match (edge, bound) {
                (Some((s, _)), Some(b)) if b.source_tick <= s => (Some(b), b.axis, b.source_tick),
                (Some((s, a)), _) => (None, a, s),
                (None, Some(b)) => (Some(b), b.axis, b.source_tick),
                (None, None) => break limit,
            };
            let at = until.key(axis, s, offset);
            if at >= limit {
                break limit;
            }
            if taken >= budget.items {
                break at;
            }
            let Some(b) = boundary else {
                let level = p.level.ok_or_else(|| {
                    corrupt(format!(
                        "channel {c}: an edge at source tick {s} where the level is not known"
                    ))
                })?;
                // This edge, and those after it that its block holds, up to the next bound.
                let within = |s: i64, axis: i64| {
                    bound.is_none_or(|b| s < b.source_tick) && until.key(axis, s, offset) < limit
                };
                let most = budget.items - taken;
                let held = p.held.as_ref().expect("the block `peek` found the edge in");
                let n = held.edges(p.next, most, level, within, out);
                p.level = Some(level ^ (n % 2 == 1));
                p.next += n as u64;
                taken += n;
                continue;
            };
            out.push(match b.level {
                Some(level) => Seen::Known {
                    source_tick: s,
                    axis,
                    level,
                },
                None => Seen::Unknown {
                    source_tick: s,
                    axis,
                },
            });
            p.level = b.level;
            p.boundary += 1;
            taken += 1;
        };
        self.pos = p;
        Ok(Batch { taken, reached })
    }

    /// Whether its channel is as the file has it, and the file is finished: neither moved, trimmed
    /// nor still written.
    pub(super) fn is_plain(&self, rec: &Recording) -> bool {
        self.shift == 0 && self.cut.is_none() && matches!(rec.store, Store::Finished(_))
    }

    /// Holds the block with its next edge. False where there is none.
    pub(super) fn hold_next(
        &mut self,
        rec: &Recording,
        budget: &Budget,
        cancel: &AtomicBool,
    ) -> Result<bool, Error> {
        if !self.pos.revision.same_recording(rec.revision) {
            return Err(Error::OtherRecording);
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        if (self.pos.held.as_ref()).is_some_and(|h| edge_in(h, self.pos.next).is_some()) {
            return Ok(true);
        }
        let mut p = self.pos.clone();
        let next = self.peek(rec, &mut p, budget, cancel)?;
        self.pos = p;
        Ok(next.is_some())
    }

    /// The source ticks of its next edges, those of the block it holds that come before its next
    /// bound, and that bound on the source's timeline with the level from there. No bound where the
    /// next block's edges may come before it. `done` says there is no next edge.
    pub(super) fn held_edges(
        &mut self,
        rec: &Recording,
        done: bool,
        cancel: &AtomicBool,
    ) -> Result<(&[i64], Option<At>), Error> {
        let mut p = self.pos.clone();
        let bound = self.bound(rec, &mut p, &mut false, cancel)?;
        self.pos = p;
        let ticks = match (&self.pos.held, done) {
            (Some(h), false) => ticks_from(h, self.pos.next).0,
            _ => &[],
        };
        let before = bound.map_or(ticks.len(), |b| {
            ticks.partition_point(|&s| s < b.source_tick)
        });
        let known = done || before < ticks.len();
        let bound = bound.filter(|_| known);
        Ok((
            &ticks[..before],
            bound.map(|b| (self.timeline(b.source_tick), b.level)),
        ))
    }

    /// Goes past so many edges, and its next bound where `bound`, to where its level is `level`.
    pub(super) fn pass(&mut self, edges: usize, level: Option<bool>, bound: bool) {
        self.pos.next += edges as u64;
        self.pos.level = level;
        self.pos.boundary += usize::from(bound);
    }

    /// Edge `p.next`'s source tick and axis tick, moving `p` to its block; None past the last.
    fn peek(
        &self,
        rec: &Recording,
        p: &mut DigitalPos,
        budget: &Budget,
        cancel: &AtomicBool,
    ) -> Result<Option<(i64, i64)>, Error> {
        loop {
            if let Some(h) = &p.held {
                if let Some(e) = edge_in(h, p.next) {
                    return Ok(Some(e));
                }
                let (start, end) = (h.start, h.end);
                p.held = walk(rec, self.channel, true, end, p.next, budget, cancel)?;
                // With none past it, a live recording's walk starts again at this block, which
                // can grow.
                p.from = p.held.as_ref().map_or(start, |h| h.start);
            } else {
                p.held = walk(rec, self.channel, true, p.from, p.next, budget, cancel)?;
                if let Some(h) = &p.held {
                    p.from = h.start;
                }
            }
            if p.held.is_none() {
                return Ok(None);
            }
        }
    }

    /// The next boundary, reading the next window of gaps once those read are passed. Inlined for
    /// `run`, which asks it at every edge.
    #[inline(always)]
    fn bound(
        &self,
        rec: &Recording,
        p: &mut DigitalPos,
        gaps_done: &mut bool,
        cancel: &AtomicBool,
    ) -> Result<Option<Boundary>, Error> {
        while p.boundary >= p.bounds.len() {
            if *gaps_done || p.more == More::Done {
                return Ok(None);
            }
            let w = lists::gaps_after(rec, self.channel, p.more, cancel)?;
            if w.list.is_empty() && w.more == p.more {
                // A live recording's list holds no gap past those read yet.
                *gaps_done = true;
                return Ok(None);
            }
            let bounds = Arc::make_mut(&mut p.bounds);
            bounds.clear();
            gap_bounds(&w.list, &self.unmoved, bounds);
            if w.more == More::Done
                && let Some(end) = self.end
            {
                bounds.push(end);
            }
            p.boundary = 0;
            p.more = w.more;
        }
        Ok(p.bounds.get(p.boundary).copied())
    }
}

/// The source ticks and the axis ticks of the edges `h` holds from edge `next` on.
fn ticks_from(h: &Held, next: u64) -> (&[i64], &[i64]) {
    let BlockChannel::Digital { edges, source, .. } = &h.block.data else {
        return (&[], &[]);
    };
    let from = next
        .checked_sub(h.first)
        .and_then(|k| usize::try_from(k).ok());
    let ticks = |of| from.and_then(|k| <[i64]>::get(of, k..)).unwrap_or_default();
    (ticks(source.as_deref().unwrap_or(edges)), ticks(edges))
}

/// Edge `next`'s source tick and axis tick, where `h` holds it.
fn edge_in(h: &Held, next: u64) -> Option<(i64, i64)> {
    let (source, axis) = ticks_from(h, next);
    Some((*source.first()?, *axis.first()?))
}

impl Held {
    /// Gives `out` edge `next`, which it holds and which leaves `level`, and those after it that it
    /// holds and that are `within` by their source and axis ticks: `most` in all, and how many.
    fn edges(
        &self,
        next: u64,
        most: usize,
        level: bool,
        within: impl Fn(i64, i64) -> bool,
        out: &mut Vec<Seen>,
    ) -> usize {
        let (source, axis) = ticks_from(self, next);
        let held = source.len().min(axis.len()).min(most);
        let is_in = |k: &usize| *k == 0 || within(source[*k], axis[*k]);
        // They are in order, so the last tells of them all.
        let n = match (0..held).last().is_none_or(|k| is_in(&k)) {
            true => held,
            false => (0..held).take_while(is_in).count(),
        };
        let edges = source[..n].iter().zip(&axis[..n]).enumerate();
        out.extend(edges.map(|(k, (&source_tick, &axis))| {
            Seen::Edge(Edge {
                ordinal: next + k as u64,
                source_tick,
                axis,
                level: level ^ (k % 2 == 0),
            })
        }));
        n
    }
}

/// A stretch of a digital channel where its level is known, on its source's timeline: from, to,
/// the level at `from`, and the edges inside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stretch {
    pub from: i64,
    pub to: i64,
    pub level: bool,
    pub edges: Vec<i64>,
}

impl Stretch {
    /// The level just before `t`, inside the stretch: an edge at `t` does not count.
    pub fn before(&self, t: i64) -> bool {
        self.level ^ (self.edges.partition_point(|&e| e < t) % 2 == 1)
    }
}

/// Channel `c` before `until` on its source's timeline, as known stretches: for a reader that
/// holds a whole capture, or its prefix. On a live recording, the last stretch ends where the
/// channel is settled to, where that comes first.
pub fn whole_line(
    rec: &Recording,
    c: usize,
    until: i64,
    cancel: &AtomicBool,
) -> Result<Vec<Stretch>, Error> {
    let budget = Budget {
        items: 4096,
        ..Budget::LARGE
    };
    // From the start of the channel's data, wherever its move puts it.
    let mut cur = DigitalCursor::seek(rec, c, i64::MIN, &budget, cancel)?;
    let mut out: Vec<Stretch> = Vec::new();
    let mut open: Option<Stretch> = None;
    let mut seen = Vec::new();
    let reached = loop {
        seen.clear();
        let b = cur.next_in(rec, Until::Source(until), &budget, cancel, &mut seen)?;
        for s in &seen {
            let u = cur.timeline(s.source_tick());
            match s {
                Seen::Known { level, .. } => {
                    open = Some(Stretch {
                        from: u,
                        to: u,
                        level: *level,
                        edges: Vec::new(),
                    })
                }
                Seen::Unknown { .. } => {
                    if let Some(mut st) = open.take() {
                        st.to = u;
                        out.push(st);
                    }
                }
                Seen::Edge(_) => {
                    if let Some(st) = &mut open {
                        st.edges.push(u);
                    }
                }
                Seen::Sample(_) | Seen::Break { .. } | Seen::Lost { .. } => {}
            }
        }
        if b.reached >= until || b.taken == 0 {
            break b.reached;
        }
    };
    if let Some(mut st) = open {
        st.to = reached.min(until);
        out.push(st);
    }
    Ok(out)
}

/// The mapping from channel `c`'s source's timeline to the axis: its own (`Recording::mapping`),
/// without its offset, so a move the recording puts on the timeline isn't in it.
pub fn timeline_map(rec: &Recording, c: usize) -> Result<Mapping, Error> {
    let m = match place_of(rec, c)? {
        Place::Digital { map, .. } | Place::Analog { map, .. } => *map,
        Place::Unavailable(_) => return Err(Error::NoChannel(c)),
    };
    let m = rec.moved_mapping(c, m);
    Ok(Mapping::new(m.origin(), 0, m.m()))
}
