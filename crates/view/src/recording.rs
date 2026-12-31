//! A recording a view reads: a finished file, through its footer, or one a writer in this process
//! is still writing, through the writer's snapshot.

use std::borrow::Cow;
#[cfg(feature = "live")]
use std::collections::VecDeque;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock, RwLockReadGuard};

use escapement_tickwave_format::annotations::{self, Annotation, Included};
#[cfg(feature = "live")]
use escapement_tickwave_format::decode::LevelRef;
use escapement_tickwave_format::decode::{self, BlockRef, DecodeError, Footer, List, MAX_DECODED};
use escapement_tickwave_format::header::{
    AnalogCoding, ChannelKind as HeaderKind, Exact, MAGIC, PREAMBLE_LEN, Shaping, SourceHeader,
};
use escapement_tickwave_format::index::{Located, TableIndex};
use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::{Break, Gap, Grid, Kept, Ratio, Sample};
use escapement_tickwave_format::overview::{self as format_overview, Level};
use escapement_tickwave_format::samples::{self, Product};
use once_cell::sync::OnceCell;

use crate::bytes::{Bytes, read};
use crate::cache::{Cache, Entry, Key, Reading, list_size};
use crate::cursor::Cut;
use crate::markers::{Marker, MarkerCursor, alike, by_cursor, moved_with};
use crate::read::NotHere;
use crate::runs::{Runs, data_end, lost_after_time, lost_before_time};
use crate::shape::ChannelShape;
use crate::spans::{ChannelPlace, SourcePlace};
#[cfg(feature = "live")]
use escapement_tickwave_format::decode::{Block, BlockChannel, OverviewBlock};
#[cfg(feature = "live")]
use escapement_tickwave_format::header::DeclaredKind;
#[cfg(feature = "live")]
#[cfg(feature = "live")]
use escapement_tickwave_format::snapshot::{LevelSnapshot, Snapshot};

/// Why a read failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Decode(#[from] DecodeError),
    /// The file has no trailer: cut off by a crash, or still being written. The Recutter's repair
    /// makes it whole; opening it never repairs it in memory.
    #[error("the recording has no footer: it was cut off, or is still being written")]
    Unfinished,
    #[error("cancelled")]
    Cancelled,
    #[error("a sum is past what 128 bits hold")]
    Overflow,
    #[error("no channel {0}")]
    NoChannel(usize),
    #[error("the annotations: {0}")]
    Annotations(String),
    /// `update` on a finished recording, which takes no snapshot.
    #[error("the recording is finished: it takes no snapshot")]
    NotLive,
    /// A channel this version can't read (FORMAT.md, "Unavailable channels"), and why.
    #[error("channel {channel} is unavailable to this version: {why}")]
    Unavailable { channel: usize, why: String },
    /// The block holding a cursor's next observation, channel `channel`'s at axis tick `at`,
    /// decodes to `block_bytes`, more than the cursor's budget allows. The cursor has not moved:
    /// it needs a larger budget, not a retry.
    #[error(
        "channel {channel}: the block at tick {at} decodes to {block_bytes} bytes, past the budget"
    )]
    NeedsBudget {
        channel: usize,
        at: i64,
        block_bytes: u32,
    },
    /// A live recording's channel is settled only to axis tick `settled`: its writer can still
    /// add an observation there, so a cursor can't start at `at`, past it.
    #[error("channel {channel} is settled to tick {settled}: a cursor can't start at {at}")]
    Unsettled {
        channel: usize,
        at: i64,
        settled: i64,
    },
    /// A cursor was given another recording than the one it was made from, a copy of it
    /// included.
    #[error("a cursor reads only the recording it was made from")]
    OtherRecording,
    /// A merge bounded on a source's timeline whose ports aren't all on that one source.
    #[error("a bound on a source's timeline needs every port on that source")]
    Timeline,
    /// A read that doesn't follow a trim (`Recording::shaped`), of a channel read trimmed or of one
    /// derived from it.
    #[error("channel {0} is read trimmed, and this read would show what the trim leaves out")]
    Trimmed(usize),
    /// A trim of a recording still being written.
    #[error("a recording still being written can't be read trimmed")]
    TrimLive,
    /// A grid a persistence view's fold refuses (`persistence::Fold::new`).
    #[error("the persistence view's grid: {0}")]
    Grid(String),
}

/// What a channel holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelKind {
    Digital,
    Analog,
    /// Worked out from two analog channels, by index, or from one, which is then both (FORMAT.md,
    /// "Derived channels").
    Derived {
        operands: (usize, usize),
    },
    /// A channel this version can't read (FORMAT.md, "Unavailable channels"): kept in its place
    /// by its name, with nothing of its data; `ChannelInfo::unavailable` says why.
    Unavailable,
}

/// The finest a channel's readings show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Resolution {
    /// An `int` channel, or a derived channel of `int` operands (`Product::step`): a value is
    /// `code × scale + offset` for a whole code, exactly where it is stored as an integer, and
    /// one code step is |scale|. `readouts::format_code` reads it.
    Code { scale: Exact, offset: Exact },
    /// A `codes` channel's step, in its unit, or that of a channel scaled from one.
    Step(f64),
}

impl Resolution {
    /// The magnitude of one code step, in the channel's unit.
    pub fn step(self) -> f64 {
        match self {
            Self::Code { scale, .. } => (scale.num() as f64 / scale.den() as f64).abs(),
            Self::Step(step) => step.abs(),
        }
    }
}

/// A channel as a view names and reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelInfo {
    pub name: String,
    pub kind: ChannelKind,
    /// Empty for a digital channel, and for an analog one whose source names none.
    pub unit: String,
    /// None for a digital channel and a float one.
    pub resolution: Option<Resolution>,
    pub significant: Option<u8>,
    /// Why this version can't read the channel, where it can't.
    pub unavailable: Option<String>,
}

/// How a channel's stored samples become values.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Rule {
    Coding(AnalogCoding),
    Product(Product),
}

impl Rule {
    #[inline]
    pub fn value(self, s: Sample) -> f64 {
        match self {
            Self::Coding(c) => samples::value_f64(s, c),
            Self::Product(p) => p.value(s),
        }
    }

    /// Whether every value is an integer code, so its sums are exact.
    pub fn exact(self) -> Option<(Exact, Exact)> {
        match self {
            Self::Coding(AnalogCoding::Int(int)) => Some((int.scale(), int.offset())),
            Self::Product(Product::Int { num, den, .. }) => {
                Some((Exact::new(num as i64, den as i64)?, Exact::ZERO))
            }
            Self::Product(Product::Difference {
                num,
                den,
                onum,
                oden,
                ..
            }) => Some((
                Exact::new(num as i64, den as i64)?,
                Exact::new(onum as i64, oden as i64)?,
            )),
            Self::Product(Product::Scaled(int)) => Some((int.scale(), int.offset())),
            _ => None,
        }
    }
}

/// Where a channel's data lies, and for an analog one where its samples sit. A digital channel's
/// ticks are axis ticks; an analog channel's runs are its source's, which `map` places.
#[derive(Clone, Debug)]
pub(crate) enum Place {
    /// A channel this version can't read, and why.
    Unavailable(String),
    Digital {
        initial: bool,
        /// Where the level is first known: the channel's start, or past a gap from there.
        start: i64,
        end: i64,
        /// The gap from the channel's start, if there is one: its level is the level at `start`.
        leading: Option<Gap>,
        /// The gaps after `start`.
        gaps: Vec<Gap>,
        /// Every gap the header states, one from the start included.
        gap_count: usize,
        /// The channel's start in its source's ticks, and its mapping, for a live channel's gaps.
        source_start: i64,
        map: Mapping,
        /// `start`, `end` and `gaps` in the source's ticks, where two of those can share an axis
        /// tick, which `map` can't work back.
        source: Option<Box<SourcePlace>>,
    },
    Analog {
        /// The first run's whole source tick; its first sample lies the grid's phase past it.
        first: i64,
        /// The period and the declared phase, places in `1/d` source ticks.
        grid: Grid,
        count: u64,
        breaks: Vec<Break>,
        /// The samples the breaks say were lost, summed.
        lost: u64,
        /// The samples lost before the first and after the last (FORMAT.md, "Gaps").
        lost_before: u64,
        lost_after: u64,
        /// The channel's kept span, where it states one.
        kept: Option<Kept>,
        /// Where the last sample's time ends on the axis, or the first sample's tick with none.
        end: i64,
        rule: Rule,
        map: Mapping,
    },
}

impl Place {
    pub fn runs(&self) -> Option<Runs<'_>> {
        match self {
            Self::Analog {
                first,
                grid,
                count,
                breaks,
                map,
                ..
            } => Some(Runs {
                first: *first,
                grid: *grid,
                count: *count,
                breaks,
                map: *map,
            }),
            Self::Digital { .. } | Self::Unavailable(_) => None,
        }
    }

    pub fn known(&self) -> ChannelPlace<'_> {
        match self {
            // No data: its known span is empty.
            Self::Unavailable(_) => ChannelPlace::Digital {
                start: 0,
                end: 0,
                gaps: &[],
                map: Mapping::IDENTITY,
                source: None,
            },
            Self::Digital {
                start,
                end,
                gaps,
                map,
                source,
                ..
            } => ChannelPlace::Digital {
                start: *start,
                end: *end,
                gaps,
                map: *map,
                source: source.as_deref(),
            },
            Self::Analog { end, .. } => ChannelPlace::Analog {
                runs: self.runs().expect("analog"),
                end: *end,
            },
        }
    }

    /// Whether a digital channel's level is known at axis tick `tick`.
    pub fn knows(&self, tick: i64) -> bool {
        let Self::Digital {
            start, end, gaps, ..
        } = self
        else {
            return false;
        };
        let k = gaps.partition_point(|g| g.to <= tick);
        (*start..*end).contains(&tick) && gaps.get(k).is_none_or(|g| tick < g.from)
    }

    /// Where an analog channel's samples lost before its first and after its last sit on the
    /// axis (FORMAT.md, "Gaps"), each where there are any inside its kept span: before, from the
    /// place of `-lost` on the first run's grid to the first sample; after, from the place after
    /// the last sample to the place of `count + lost` on the last run's grid.
    pub fn end_losses(&self) -> [Option<Range<i64>>; 2] {
        let Self::Analog {
            first,
            grid,
            count,
            breaks,
            lost_before,
            lost_after,
            kept,
            map,
            ..
        } = self
        else {
            return [None, None];
        };
        let grid = *grid;
        let at = |u: i128| map.axis_place(u, grid.d()).unwrap_or(i64::MAX);
        let last = breaks.last().copied().unwrap_or(grid.first_run(*first, 0));
        let before = lost_before_time(grid, *first, *lost_before, *kept);
        let after = lost_after_time(grid, last, *count, *lost_after, *kept);
        [before, after].map(|lost| lost.map(|t| at(t.start)..at(t.end)))
    }
}

/// One channel's block, and where its decoded items come from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BlockAt {
    pub start: i64,
    pub end: i64,
    pub from: BlockFrom,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum BlockFrom {
    /// A block in the file, as its channel's index places it.
    Frame(BlockRef),
    /// Block `j` of the channel's blocks the writer has not written, decoded when the recording
    /// was made.
    #[cfg(feature = "live")]
    Unwritten(usize),
}

/// One level of a channel's overview: its shift, and where its buckets come from, in bucket
/// order.
#[derive(Clone, Debug)]
pub(crate) struct LevelAt {
    pub shift: u8,
    pub parts: Vec<Part>,
    /// Buckets `0..covered` are in it; a live recording's later ones haven't settled.
    pub covered: u64,
}

impl LevelAt {
    /// The tick where its buckets end, saturated where it passes an i64.
    pub fn end(&self) -> i64 {
        i64::try_from(u128::from(self.covered) << self.shift).unwrap_or(i64::MAX)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Part {
    /// The footer's strip of the channel, every bucket.
    Strip,
    /// The footer's level `li` of the channel's levels in overview blocks, every block.
    Blocks(usize),
    /// The snapshot's level `li` of the channel's ladder: its blocks in the file, then those not
    /// yet written.
    #[cfg(feature = "live")]
    LiveBlocks(usize),
    /// The snapshot's level `li`: the buckets the writer holds after its blocks.
    #[cfg(feature = "live")]
    Held(usize),
}

pub(crate) enum Store {
    Finished(Arc<Finished>),
    #[cfg(feature = "live")]
    Live(Box<Live>),
}

impl Store {
    /// The store for a moved copy: a finished file's shared, so each list and strip is read once
    /// for both; a live one's copied, since each takes its own updates.
    fn shared(&self) -> Self {
        match self {
            Self::Finished(f) => Self::Finished(Arc::clone(f)),
            #[cfg(feature = "live")]
            Self::Live(live) => Self::Live(live.clone()),
        }
    }
}

/// A finished file as far as a view has read it: its footer, and what it read since, each part
/// once a query first asks for it. Its blocks and overview rows are read a page at a time, for
/// the span a query covers, into the cache.
pub(crate) struct Finished {
    /// The footer, a channel's gaps or breaks read into it from their pages when the channel is
    /// first asked for.
    footer: RwLock<Footer>,
    /// Each channel's strip, then each derived channel's, decoded when first asked for.
    pub strips: Vec<OnceLock<Level>>,
    /// Each channel's place where its list, or its first operand's, is in pages: set once they
    /// are read. The recording's `places` hold such a channel with an empty list.
    listed: Vec<Option<OnceLock<Place>>>,
}

impl Finished {
    /// The footer, read-locked. Call nothing that can reach `Recording::place` while holding it:
    /// that takes the write lock to read a list, and would wait on this guard forever.
    pub fn footer(&self) -> RwLockReadGuard<'_, Footer> {
        // A thread that panicked holding the lock left the footer whole: a list goes in at the
        // end of its read, once checked.
        self.footer.read().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(feature = "live")]
#[derive(Clone)]
pub(crate) struct Live {
    pub snapshot: Snapshot,
    /// Each channel's blocks in the file.
    refs: Vec<Vec<BlockRef>>,
    /// Each channel's blocks not yet written, then its open one, decoded.
    pub unwritten: Vec<Vec<Arc<Block>>>,
    /// Each channel's ladder, then each derived channel's: each level's rows in the file, and its
    /// overview blocks not yet written and its open run, decoded. Empty for a level not in
    /// blocks.
    pub rows: Vec<Vec<Vec<LevelRef>>>,
    pub unwritten_overview: Vec<Vec<Vec<Arc<OverviewBlock>>>>,
    seen: Seen,
    /// What the latest snapshots changed, oldest first, at most `CHANGES` of them.
    changes: VecDeque<Change>,
    /// Each channel's promise in the snapshot before: its items before it were all in then.
    promises: Vec<i64>,
}

#[cfg(feature = "live")]
impl Live {
    /// The gaps and runs since the last snapshot, each channel's count, and the length. A
    /// channel's items since then are at or after its promise then, and it was known only to
    /// the length, so it changes from the earlier of the two, and from each new gap's start:
    /// a gap can be reported after the time it starts. A channel behind the others has its
    /// promise before the length. Gives, by channel, the first axis tick whose data can differ.
    fn place_since(
        &mut self,
        places: &mut [Place],
        length: &mut i64,
        opens: &[Open],
        new_gaps: &[Vec<Gap>],
        new_runs: &[Vec<Break>],
    ) -> Vec<i64> {
        let Self {
            snapshot,
            seen,
            promises,
            ..
        } = self;
        let stored = snapshot.declaration().channels.len();
        let settled = (*length).saturating_sub(1);
        let mut changed = vec![settled; places.len()];
        for (c, promise) in promises.iter_mut().enumerate() {
            changed[c] = settled.min(*promise);
            *promise = snapshot.channel(c).map_or(0, |ch| ch.promise);
        }
        let mut new_length = 0i64;
        for (c, place) in places[..stored].iter_mut().enumerate() {
            let open = &opens[c];
            let mut last = open.start() - 1;
            match (place, open.data()) {
                (
                    Place::Digital {
                        start,
                        leading,
                        gaps,
                        gap_count,
                        source_start,
                        map,
                        source,
                        ..
                    },
                    BlockChannel::Digital { edges, .. },
                ) => {
                    last = last.max(edges.last().copied().unwrap_or(i64::MIN));
                    for g in &new_gaps[c] {
                        // A gap from the channel's start says where its level is first known;
                        // the others are gaps in it.
                        let on_axis = gap_on_axis(map, g);
                        changed[c] = changed[c].min(on_axis.from);
                        if *gap_count == 0 && g.from == *source_start {
                            *start = on_axis.to;
                            *leading = Some(on_axis);
                            if let Some(s) = source {
                                s.start = g.to;
                            }
                        } else {
                            gaps.push(on_axis);
                            if let Some(s) = source {
                                s.gaps.push(*g);
                            }
                        }
                        *gap_count += 1;
                    }
                    seen.gaps[c] = *gap_count;
                }
                (
                    Place::Analog {
                        first,
                        grid,
                        count,
                        breaks,
                        lost,
                        lost_before,
                        map,
                        ..
                    },
                    BlockChannel::Analog {
                        first_index,
                        values,
                    },
                ) => {
                    for r in &new_runs[c] {
                        if seen.runs[c] == 0 {
                            *first = r.tick;
                            *lost_before = r.lost;
                        } else {
                            breaks.push(*r);
                            *lost += r.lost;
                        }
                        seen.runs[c] += 1;
                    }
                    let n = values.len() + open.gained();
                    *count = first_index + n as u64;
                    if n > 0 {
                        let place = grid.sample_place(*first, breaks, *count - 1);
                        last = last.max(map.axis_place(place, grid.d()).unwrap_or(i64::MAX));
                    }
                }
                _ => unreachable!("a block's channel follows the declaration"),
            }
            new_length = new_length.max(open.start()).max(last + 1);
        }
        // Every item before the promise is in the snapshot, so the recording is known to it
        // past its data, as a file cut after a known-through record there is.
        *length = new_length.max(snapshot.promise()).max(0);
        changed
    }

    /// Each channel's written blocks, then those not yet written, the open one to the length.
    /// A channel's table starts with an entry for each of its refs.
    fn blocks_since(
        &mut self,
        blocks: &mut [Vec<BlockAt>],
        fresh_refs: Vec<(usize, Vec<BlockRef>)>,
        mut fresh: Vec<Vec<Arc<Block>>>,
        opens: Vec<Open>,
        length: i64,
    ) {
        let Self {
            refs, unwritten, ..
        } = self;
        for (c, ((keep, after), open)) in fresh_refs.into_iter().zip(opens).enumerate() {
            let mut open = match open {
                Open::Whole(block) => block,
                // The tables' own hold on it goes first, so it is grown where it lies.
                Open::Grown { held, gained } => {
                    unwritten[c].pop();
                    let mut block = Arc::try_unwrap(held).unwrap_or_else(|b| match &b.data {
                        BlockChannel::Analog {
                            first_index,
                            values,
                        } => Block {
                            channel: b.channel,
                            start: b.start,
                            end: b.end,
                            data: BlockChannel::Analog {
                                first_index: *first_index,
                                values: values.clone(),
                            },
                        },
                        BlockChannel::Digital { .. } => unreachable!("only an analog block grows"),
                    });
                    if let BlockChannel::Analog { values, .. } = &mut block.data {
                        let joined = values.append(gained);
                        debug_assert!(joined, "a channel's blocks store its samples alike");
                    }
                    block
                }
            };
            let at = |start: i64, end: i64, j: usize| {
                (end > start).then_some(BlockAt {
                    start,
                    end,
                    from: BlockFrom::Unwritten(j),
                })
            };
            blocks[c].truncate(keep);
            blocks[c].extend(
                after
                    .iter()
                    .map(|b| BlockAt {
                        start: b.start,
                        end: b.end,
                        from: BlockFrom::Frame(*b),
                    })
                    .chain(
                        fresh[c]
                            .iter()
                            .enumerate()
                            .filter_map(|(j, u)| at(u.start, u.end, j)),
                    )
                    .chain(at(open.start, length, fresh[c].len())),
            );
            refs[c].truncate(keep);
            refs[c].extend(after);
            open.end = length.max(open.start);
            fresh[c].push(Arc::new(open));
        }
        *unwritten = fresh;
    }

    /// Each channel's levels a file finished at this length would keep, so a live view
    /// chooses as that file's would. A few a channel, built again. Gives, by channel, each level
    /// whose settled buckets moved, by shift, and the first tick read from a different one.
    fn levels_since(
        &mut self,
        levels: &mut [Vec<LevelAt>],
        fresh_rows: Vec<Vec<Vec<LevelRef>>>,
        fresh_overview: Vec<Vec<Vec<Arc<OverviewBlock>>>>,
        length: i64,
    ) -> Vec<Vec<(u8, i64)>> {
        let Self {
            snapshot,
            rows,
            unwritten_overview,
            ..
        } = self;
        let d = snapshot.declaration();
        let before: Vec<Vec<(u8, i64)>> = levels
            .iter()
            .map(|ls| ls.iter().map(|l| (l.shift, l.end())).collect())
            .collect();
        for (o, channel_levels) in levels.iter_mut().enumerate() {
            channel_levels.clear();
            let finest = d.shift(o).expect("a shift for every channel");
            let kept = format_overview::ladder(length.max(1), finest);
            let ladder = snapshot.overview(o).expect("an overview for every channel");
            for (li, level) in ladder.levels.iter().enumerate() {
                let covered = level.held.first + level.held.buckets();
                if covered == 0 || !kept.contains(&level.shift) {
                    continue;
                }
                let mut parts = Vec::new();
                if level.in_blocks {
                    parts.push(Part::LiveBlocks(li));
                }
                parts.push(Part::Held(li));
                channel_levels.push(LevelAt {
                    shift: level.shift,
                    parts,
                    covered,
                });
            }
        }
        *rows = fresh_rows;
        *unwritten_overview = fresh_overview;
        // A tick is read from the coarsest level a column fits whose buckets reach it, so where
        // a level's settled buckets end moves the source of the ticks between its old end and
        // its new one. A level not kept ends at 0.
        let end_of =
            |ls: &[(u8, i64)], shift: u8| ls.iter().find(|l| l.0 == shift).map_or(0, |l| l.1);
        let mut moved = Vec::with_capacity(levels.len());
        for (o, channel_levels) in levels.iter().enumerate() {
            let before = &before[o];
            let after: Vec<(u8, i64)> = channel_levels.iter().map(|l| (l.shift, l.end())).collect();
            let mut channel_moved: Vec<(u8, i64)> = Vec::new();
            for &(shift, _) in before.iter().chain(&after) {
                let (old, new) = (end_of(before, shift), end_of(&after, shift));
                if old != new && !channel_moved.iter().any(|m| m.0 == shift) {
                    channel_moved.push((shift, old.min(new)));
                }
            }
            moved.push(channel_moved);
        }
        moved
    }

    /// What this snapshot changed, kept with the latest `CHANGES`.
    fn record_change(
        &mut self,
        revision: &mut Revision,
        changed: Vec<i64>,
        moved: Vec<Vec<(u8, i64)>>,
    ) {
        let changes = &mut self.changes;
        revision.snapshots += 1;
        if changes.len() == CHANGES {
            changes.pop_front();
        }
        changes.push_back(Change {
            snapshots: revision.snapshots,
            channels: changed,
            levels: moved,
        });
    }

    /// The markers of the parts written since the last snapshot, and of those not yet written.
    /// Each line's arrival is the one it has in the finished file, but for a part not yet
    /// written, whose row comes after the written ones'. A recorder's come in order of their
    /// ticks, so each goes in at the end, as a rule.
    fn markers_since(
        &mut self,
        markers: &mut Markers,
        written_parts: &[escapement_tickwave_format::parts::Part],
        unwritten_parts: &[escapement_tickwave_format::parts::Part],
    ) {
        let Self { snapshot, seen, .. } = self;
        let Markers {
            list: markers,
            span: marker_span,
            ..
        } = markers;
        // A part not yet written keeps the markers read of it while its generator and row stay
        // the same: the snapshot gives parts cut from a generator's lines before every
        // generator's lines since its last part, so a part cut from them moves those after it to
        // a later row, and lines at one row only grow. Only the lines past those read are read.
        // The markers of a part read before that keeps no place go.
        let first = seen.parts;
        let unwritten_from = first + written_parts.len() as u64;
        let mut before = std::mem::take(&mut seen.unwritten);
        let mut pending = Vec::with_capacity(unwritten_parts.len());
        for (j, part) in unwritten_parts.iter().enumerate() {
            let row = unwritten_from + j as u64;
            let kept = before.iter().position(|p| {
                p.row == row && p.source == part.source && part.lines.get(p.read..).is_some()
            });
            pending.push(match kept {
                Some(i) => before.swap_remove(i),
                None => Pending {
                    source: part.source.clone(),
                    row,
                    read: 0,
                    cursors: Vec::new(),
                },
            });
        }
        let gone: std::collections::HashSet<MarkerCursor> = before
            .iter()
            .flat_map(|p| p.cursors.iter().copied())
            .collect();
        if let Some(&earliest) = gone.iter().min() {
            let from = markers.partition_point(|m| m.cursor < earliest);
            let tail = markers.split_off(from);
            markers.extend(tail.into_iter().filter(|m| !gone.contains(&m.cursor)));
        }
        let ranks: BTreeMap<&str, usize> = snapshot
            .generators()
            .enumerate()
            .map(|(i, s)| (s, i + 1))
            .collect();
        let mut take = |source: &str, lines: &str, row: u64, from: usize| {
            let rank = ranks.get(source).copied().unwrap_or(0);
            let mut cursors = Vec::new();
            for (n, line) in (from..).zip(lines.split_terminator('\n')) {
                // A writer's line is a JSON object.
                let fields = serde_json::from_str(line).unwrap_or_default();
                let annotation = crate::markers::generated(source, &fields, n);
                let cursor = MarkerCursor {
                    tick: annotation.start,
                    arrival: crate::markers::arrival(rank, row, n),
                };
                cursors.push(cursor);
                widen(marker_span, marked(&annotation));
                let at = markers.partition_point(|m| m.cursor <= cursor);
                markers.insert(at, Marker { cursor, annotation });
            }
            cursors
        };
        for (k, part) in written_parts.iter().enumerate() {
            take(&part.source, &part.lines, first + k as u64, 0);
        }
        for (part, p) in unwritten_parts.iter().zip(&mut pending) {
            let read = &part.lines[p.read..];
            let mut cursors = take(&part.source, read, p.row, p.cursors.len());
            p.cursors.append(&mut cursors);
            p.read = part.lines.len();
        }
        seen.unwritten = pending;
        seen.parts = snapshot.part_count();
    }
}

/// Each channel's end once the recording is `length` long: a digital channel's as far as it's known
/// inside that, an analog one's after its last sample (`data_end`).
#[cfg(feature = "live")]
fn end_places(places: &mut [Place], snapshot: &Snapshot, opens: &[Open], length: i64) {
    for (c, place) in places.iter_mut().enumerate() {
        match place {
            // A writer writes no channel this version can't read.
            Place::Unavailable(_) => {}
            Place::Digital {
                start,
                end,
                leading,
                gaps,
                map,
                source,
                ..
            } => {
                // One behind the others holds no level past what its writer gave of it. An edge and a
                // gap's end say the level at their tick.
                let promise = snapshot.channel(c).map_or(0, |ch| ch.promise);
                let edge = match opens[c].data() {
                    BlockChannel::Digital { edges, .. } => edges.last().map(|&t| t + 1),
                    BlockChannel::Analog { .. } => None,
                };
                let gap = gaps.last().or(leading.as_ref()).map(|g| g.to + 1);
                let known = promise.max(opens[c].start()).max(*start);
                *end = known.max(edge.max(gap).unwrap_or(0)).min(length);
                if let Some(s) = source {
                    s.end = map.first_at(*end);
                }
            }
            Place::Analog {
                first,
                grid,
                count,
                breaks,
                kept,
                end,
                map,
                ..
            } => {
                let runs = Runs {
                    first: *first,
                    grid: *grid,
                    count: *count,
                    breaks,
                    map: *map,
                };
                *end = data_end(&runs, kept.map(|k| k.to), length);
            }
        }
    }
}

/// A derived channel's samples sit where its operands' do, as many as both hold.
#[cfg(feature = "live")]
fn derive_places(
    places: &mut [Place],
    products: &[Option<(usize, usize, Product)>],
    stored: usize,
    changed: &mut [i64],
    length: i64,
) {
    for (k, &(a, b, _)) in products.iter().flatten().enumerate() {
        changed[stored + k] = changed[a].min(changed[b]);
        let (operands, derived) = places.split_at_mut(stored);
        let (
            Place::Analog {
                first,
                grid,
                count,
                breaks,
                lost,
                lost_before,
                kept,
                map,
                ..
            },
            Place::Analog { count: other, .. },
            Place::Analog {
                first: d_first,
                count: d_count,
                breaks: d_breaks,
                lost: d_lost,
                lost_before: d_lost_before,
                end: d_end,
                ..
            },
        ) = (&operands[a], &operands[b], &mut derived[k])
        else {
            unreachable!("a checked declaration's operands are analog");
        };
        let n = (*count).min(*other);
        let runs = Runs {
            first: *first,
            grid: *grid,
            count: n,
            breaks,
            map: *map,
        };
        let end = data_end(&runs, kept.map(|k| k.to), length);
        (*d_first, *d_count, *d_lost, *d_lost_before, *d_end) =
            (*first, n, *lost, *lost_before, end);
        d_breaks.extend_from_slice(&breaks[d_breaks.len()..]);
    }
}

/// The snapshots whose changes a live recording keeps: an answer older than these is not
/// extended.
#[cfg(feature = "live")]
const CHANGES: usize = 64;

/// Which recording an answer was made from, and how many of its writer's snapshots it had taken
/// then: what `Recording::extend` reads to know what changed since.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Revision {
    recording: u64,
    snapshots: u64,
}

/// A cancel flag nothing raises: the extent's reads run to their end.
static NEVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Each recording's own number, so an answer is never extended by another's changes.
static RECORDINGS: AtomicU64 = AtomicU64::new(0);

impl Revision {
    /// Whether `other` is a revision of the same recording.
    pub(crate) fn same_recording(self, other: Revision) -> bool {
        self.recording == other.recording
    }

    fn new() -> Self {
        Self {
            recording: RECORDINGS.fetch_add(1, Ordering::Relaxed),
            snapshots: 0,
        }
    }

    /// Another recording's, at the snapshots this one counts: a live copy's changes keep their
    /// numbers.
    fn another(self) -> Self {
        Self {
            snapshots: self.snapshots,
            ..Self::new()
        }
    }
}

/// What snapshot `snapshots` changed: by channel index, the first axis tick whose data can
/// differ; and by channel index, each overview level whose settled buckets moved, by shift, the
/// first tick read from a different level.
#[cfg(feature = "live")]
#[derive(Clone)]
struct Change {
    snapshots: u64,
    channels: Vec<i64>,
    levels: Vec<Vec<(u8, i64)>>,
}

/// What the snapshots since an answer changed, together.
pub(crate) struct Changed {
    channels: Vec<i64>,
    levels: Vec<Vec<(u8, i64)>>,
}

impl Changed {
    /// The first axis tick where channel `c`'s columns of `per` ticks can differ: its data's,
    /// or that of one of its levels whose buckets fit in a column.
    pub fn from(&self, c: usize, per: f64) -> i64 {
        let fits = |shift: u8| {
            1u64.checked_shl(u32::from(shift))
                .map_or(f64::MAX, |b| b as f64)
                <= per
        };
        let levels = self.levels.get(c).into_iter().flatten();
        let data = self.channels.get(c).copied().unwrap_or(i64::MIN);
        levels
            .filter(|l| fits(l.0))
            .map(|l| l.1)
            .fold(data, i64::min)
    }
}

/// A snapshot, and what an update reads of it past what the tables hold: everything it does that
/// can fail, so that bringing the tables up to the snapshot cannot.
#[cfg(feature = "live")]
struct Fresh {
    snapshot: Snapshot,
    /// Each channel's refs: how many of those the tables hold it keeps, and the refs after them.
    refs: Vec<(usize, Vec<BlockRef>)>,
    /// Each channel's closed blocks not yet written, and its open block.
    unwritten: Vec<Vec<Arc<Block>>>,
    opens: Vec<Open>,
    /// Each channel's gaps and runs since.
    gaps: Vec<Vec<Gap>>,
    runs: Vec<Vec<Break>>,
    /// Each ladder's level rows, and its overview blocks not yet written, as `Live` holds them.
    rows: Vec<Vec<Vec<LevelRef>>>,
    overview: Vec<Vec<Vec<Arc<OverviewBlock>>>>,
    /// The annotation parts written since, and those not yet written.
    written_parts: Vec<escapement_tickwave_format::parts::Part>,
    unwritten_parts: Vec<escapement_tickwave_format::parts::Part>,
}

/// A channel's open block as an update takes it: decoded whole, or the one the snapshot before
/// held and the samples it gained since, joined once nothing can fail.
#[cfg(feature = "live")]
enum Open {
    Whole(Block),
    Grown {
        held: Arc<Block>,
        gained: samples::Values,
    },
}

#[cfg(feature = "live")]
impl Open {
    fn start(&self) -> i64 {
        match self {
            Self::Whole(b) => b.start,
            Self::Grown { held, .. } => held.start,
        }
    }

    /// Its items before it grew, where it grew.
    fn data(&self) -> &BlockChannel {
        match self {
            Self::Whole(b) => &b.data,
            Self::Grown { held, .. } => &held.data,
        }
    }

    /// How many samples it gained.
    fn gained(&self) -> usize {
        match self {
            Self::Whole(_) => 0,
            Self::Grown { gained, .. } => gained.len(),
        }
    }
}

/// How much of the writer's append-only lists the tables hold: each channel's gaps or runs, and
/// the annotation parts in the file.
#[cfg(feature = "live")]
#[derive(Clone)]
struct Seen {
    gaps: Vec<usize>,
    runs: Vec<usize>,
    parts: u64,
    /// The parts not yet in the file whose markers the list holds, in the snapshot's order.
    unwritten: Vec<Pending>,
}

/// A part not yet in the file, as far as the markers read it: its generator, its row, the bytes
/// of its lines read, and each line's cursor.
#[cfg(feature = "live")]
#[derive(Clone)]
struct Pending {
    source: String,
    row: u64,
    read: usize,
    cursors: Vec<MarkerCursor>,
}

/// A recording a view reads.
pub struct Recording {
    pub(crate) bytes: Arc<dyn Bytes>,
    pub(crate) cache: Cache,
    /// The most a finished file's frame may decode to.
    max_decoded: usize,
    pub(crate) store: Store,
    pub(crate) timebase: Ratio,
    /// The ticks it covers: a finished file's length, or, live, the later of the end of what a
    /// writer holds and its promise.
    pub(crate) length: i64,
    pub(crate) channels: Vec<ChannelInfo>,
    /// A finished file's channel whose list is in pages holds an empty list here until it is
    /// read: `place` gives the channel's place, reading it.
    pub(crate) places: Vec<Place>,
    /// A live recording's blocks of each channel; a finished file's are read a page at a time.
    /// A derived channel's samples come from its operands'.
    #[cfg(feature = "live")]
    pub(crate) blocks: Vec<Vec<BlockAt>>,
    /// Each channel's overview levels, then each derived channel's, finest first.
    pub(crate) levels: Vec<Vec<LevelAt>>,
    /// A finished file's are read from its bundle when first asked for; what went wrong, where
    /// that failed.
    pub(crate) markers: ReadOnce<Markers>,
    /// A finished file's bundle as markers read a range of it need it, read when first asked
    /// for.
    pub(crate) bundle: ReadOnce<crate::markers::FileAnnotations>,
    /// Whether a finished file's footer places an annotation bundle; None once its markers come
    /// from elsewhere, a sidecar or a writer.
    pub(crate) bundled: Option<bool>,
    /// The roles and the view its sidecar declares: a host's sidecar's, set with it, else a
    /// finished file's bundle's, read when first asked for.
    pub(crate) declared: OnceLock<crate::markers::Declared>,
    /// The persistence views a host gave, with its sidecar or alone, in place of the bundle's.
    pub(crate) given_persistences: Option<Vec<annotations::Persistence>>,
    pub(crate) sources: Vec<SourceHeader>,
    /// The header's title and metadata, or a writer's declaration's.
    title: Option<String>,
    meta: BTreeMap<String, String>,
    /// Each stored channel's move and kept span, as the header or the declaration states them.
    shaping: Vec<Shaping>,
    /// Each derived channel's operands and rule; None for one this version can't compute.
    pub(crate) products: Vec<Option<(usize, usize, Product)>>,
    /// The data's extent, markers aside: worked out when first asked for, since a finished
    /// file's places can need their lists read.
    extent: OnceLock<Option<Range<i64>>>,
    /// The extent a sketch takes, from what the header and the footer state.
    sketch_extent: OnceLock<Option<Range<i64>>>,
    /// A finished file's columns over the extent that queries asked for last.
    pub(crate) wholes: crate::query::Wholes,
    pub(crate) revision: Revision,
    /// A shaped copy's moves and trims; none where no channel is moved or trimmed. Every field
    /// above holds the recording as the file has it, and each public read moves its channel at its
    /// boundary.
    shaped: Option<Box<Shaped>>,
    /// The length with the shape: `length` without one.
    shaped_length: i64,
}

/// A shaped copy's moves and trims, and what it works out from them the first time it is asked.
struct Shaped {
    /// Each channel's move along the axis, in ticks.
    moves: Vec<i64>,
    /// The part of each channel's move its mapping takes by its origin (`parts_by_origin`): the
    /// rest is a whole number of its source's ticks, which it takes on its source's timeline.
    /// Empty where no channel's mapping takes any by its origin.
    along: Vec<i64>,
    /// Each moved digital channel's gaps, moved, made the first time `known` asks.
    gaps: Vec<OnceLock<Vec<Gap>>>,
    /// Every marker, each moved with its channels, read the first time it is asked for.
    markers: ReadOnce<Markers>,
    /// Each trimmed channel's cut, in channel order. A derived channel has none of its own.
    cuts: Vec<(usize, Cut)>,
    /// The derived channels with a trimmed operand.
    over_cut: Vec<usize>,
}

/// A recording's markers in order, and from the first's start to the latest any reaches: what
/// they add to the extent.
#[derive(Clone, Default)]
pub(crate) struct Markers {
    pub list: Vec<Marker>,
    pub span: Option<Range<i64>>,
    /// What reading them left out, and why.
    pub left_out: Vec<String>,
    /// The sidecar's aliases of decoded items, each with its place in sidecar order: no marker
    /// until a decode resolves it.
    pub decoded: Vec<(usize, annotations::Pending)>,
    /// The ids of the generated annotations a hand-written alias among them names.
    pub named: HashSet<String>,
}

impl Markers {
    /// Each moved by the ticks `by` gives.
    fn moved(&self, by: impl Fn(&Annotation) -> i64) -> Self {
        let mut list = self.list.clone();
        for x in &mut list {
            let d = by(&x.annotation);
            if d != 0 {
                let a = &mut x.annotation;
                a.start = a.start.saturating_add(d);
                a.end = a.end.map(|e| e.saturating_add(d));
                x.cursor.tick = x.cursor.tick.saturating_add(d);
            }
        }
        list.sort_unstable_by_key(by_cursor);
        Markers {
            span: span_of(&list),
            list,
            left_out: self.left_out.clone(),
            decoded: self.decoded.clone(),
            named: self.named.clone(),
        }
    }

    pub(crate) fn of(list: Vec<Marker>) -> Self {
        let named = (list.iter())
            .filter_map(|m| m.annotation.target.clone())
            .collect();
        Self {
            span: span_of(&list),
            list,
            left_out: Vec::new(),
            decoded: Vec::new(),
            named,
        }
    }
}

/// Each channel's info and place, then each derived channel's, from what a header or a
/// declaration states.
struct Built {
    channels: Vec<ChannelInfo>,
    places: Vec<Place>,
}

fn analog_info(
    name: &str,
    unit: &str,
    coding: AnalogCoding,
    significant: Option<u8>,
) -> ChannelInfo {
    ChannelInfo {
        name: name.into(),
        kind: ChannelKind::Analog,
        unit: unit.into(),
        unavailable: None,
        resolution: match coding {
            AnalogCoding::Int(int) => Some(Resolution::Code {
                scale: int.scale(),
                offset: int.offset(),
            }),
            AnalogCoding::Codes { scale, .. } => Some(Resolution::Step(scale)),
            AnalogCoding::F32 | AnalogCoding::F64 => None,
        },
        significant,
    }
}

/// A gap's source ticks on the axis.
fn gap_on_axis(map: &Mapping, g: &Gap) -> Gap {
    Gap {
        from: map.axis_saturating(g.from),
        to: map.axis_saturating(g.to),
        level: g.level,
    }
}

/// A digital channel's place from its start, end and gaps, all source ticks.
fn digital_place(initial: bool, start: i64, end: i64, gaps: &[Gap], map: Mapping) -> Place {
    // A gap from the channel's start says where its level is first known; the others are gaps in
    // it.
    let first = gaps.first().filter(|g| g.from == start);
    let leading = first.map(|g| gap_on_axis(&map, g));
    let after = &gaps[usize::from(leading.is_some())..];
    Place::Digital {
        initial,
        start: leading.map_or(map.axis_saturating(start), |g| g.to),
        end: map.axis_saturating(end),
        leading,
        gaps: after.iter().map(|g| gap_on_axis(&map, g)).collect(),
        gap_count: gaps.len(),
        source_start: start,
        map,
        source: map.shares_ticks().then(|| {
            Box::new(SourcePlace {
                start: first.map_or(start, |g| g.to),
                end,
                gaps: after.to_vec(),
            })
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn analog_place(
    first: i64,
    grid: Grid,
    count: u64,
    breaks: Vec<Break>,
    lost_before: u64,
    lost_after: u64,
    kept: Option<Kept>,
    length: i64,
    rule: Rule,
    map: Mapping,
) -> Place {
    let runs = Runs {
        first,
        grid,
        count,
        breaks: &breaks,
        map,
    };
    let end = data_end(&runs, kept.map(|k| k.to), length);
    let lost = breaks.iter().map(|b| b.lost).sum();
    Place::Analog {
        first,
        grid,
        count,
        breaks,
        lost,
        lost_before,
        lost_after,
        kept,
        end,
        rule,
        map,
    }
}

/// A derived channel's place: its first operand's samples, valued by its product.
fn derived_place(operand: &Place, product: Product) -> Place {
    let Place::Analog {
        first,
        grid,
        count,
        breaks,
        lost,
        lost_before,
        lost_after,
        kept,
        end,
        map,
        ..
    } = operand
    else {
        unreachable!("a checked header's operands are analog")
    };
    Place::Analog {
        first: *first,
        grid: *grid,
        count: *count,
        breaks: breaks.clone(),
        lost: *lost,
        lost_before: *lost_before,
        lost_after: *lost_after,
        kept: *kept,
        end: *end,
        rule: Rule::Product(product),
        map: *map,
    }
}

fn derived_info(
    d: &escapement_tickwave_format::header::Derived,
    operands: (usize, usize),
    product: Product,
    channels: &[ChannelInfo],
) -> ChannelInfo {
    let (a, b) = operands;
    ChannelInfo {
        name: d.name.clone(),
        kind: ChannelKind::Derived { operands },
        unit: d.unit.clone(),
        unavailable: None,
        resolution: match product.step() {
            Some((scale, offset)) => Some(Resolution::Code { scale, offset }),
            None => product.step_size().map(Resolution::Step),
        },
        significant: product.figures(
            d.significant,
            channels[a].significant,
            channels[b].significant,
        ),
    }
}

/// Adds the derived channels, placed as their first operand's samples are.
#[cfg(feature = "live")]
fn add_derived(
    built: &mut Built,
    derived: &[escapement_tickwave_format::header::Derived],
    products: &[(usize, usize, Product)],
) {
    for (d, &(a, b, product)) in derived.iter().zip(products) {
        built.places.push(derived_place(&built.places[a], product));
        let info = derived_info(d, (a, b), product, &built.channels);
        built.channels.push(info);
    }
}

/// The grid of an analog channel of `period` and `phase`, which a checked header or declaration
/// gives every analog channel.
fn grid_of(period: Ratio, phase: Option<Ratio>) -> Grid {
    Grid::new(period, phase).unwrap_or(Grid::WHOLE)
}

/// Stored channel `i` of `footer`, with its gaps or breaks as the footer holds them: none for a
/// list in pages not yet read.
fn stored_place(footer: &Footer, i: usize) -> Place {
    let h = &footer.header;
    let c = &h.channels[i];
    // A checked header maps every channel.
    let map = h.mapping(i).unwrap_or(Mapping::IDENTITY);
    match &c.data {
        HeaderKind::Digital { initial, end, .. } => {
            let gaps = footer.gaps(i).unwrap_or_default();
            let start = h.start(i).unwrap_or(0);
            let mut place = digital_place(*initial, start, *end, gaps, map);
            if let Place::Digital { gap_count, .. } = &mut place {
                *gap_count = c.data.list_len() as usize;
            }
            place
        }
        HeaderKind::Analog {
            first,
            period,
            phase,
            count,
            coding,
            lost_before,
            lost_after,
            ..
        } => analog_place(
            *first,
            grid_of(*period, *phase),
            *count,
            footer.breaks(i).unwrap_or_default().to_vec(),
            *lost_before,
            *lost_after,
            c.shaping.kept,
            h.length,
            Rule::Coding(*coding),
            map,
        ),
        HeaderKind::Other { .. } => unavailable_info(footer, i).1,
    }
}

/// What a span of a finished channel's ticks needs of its gaps or breaks in pages (see `List`),
/// and whether those reach the list's last page. A digital channel's gap from its start is among
/// them where the span reaches the list's first page; past that page the gap ends before the
/// span, so it changes nothing there.
pub(crate) struct Slice {
    pub list: List,
    pub to_end: bool,
    /// Whether the pages read start at the list's first.
    pub first: bool,
    /// The first key and the place of the page after the last read; None where that is the
    /// list's last.
    pub next: Option<(i64, u64)>,
}

/// The keys of a channel's list that axis ticks `span` need, by its mapping: source ticks, one
/// either way of the span's, so no rounding leaves out an entry it needs.
pub(crate) fn list_keys(map: &Mapping, span: &Range<i64>) -> (i64, i64) {
    (
        map.first_at(span.start).saturating_sub(1),
        map.first_at(span.end).saturating_add(1),
    )
}

/// Stored channel `i` of `footer` from `slice` of its list. A span's place: exact for the ticks
/// of the span the slice was read for, and the sample either side of it. Where the slice holds
/// the list's last run its data's end is the channel's, else the length, past every span, and
/// no samples lost after its last: only the last run places those, and the slice doesn't hold it.
pub(crate) fn sliced_place(footer: &Footer, i: usize, slice: Slice) -> Place {
    let h = &footer.header;
    let c = &h.channels[i];
    let map = h.mapping(i).unwrap_or(Mapping::IDENTITY);
    let mut place = match (&c.data, slice.list) {
        (HeaderKind::Digital { initial, end, .. }, List::Gaps(gaps)) => {
            let start = h.start(i).unwrap_or(0);
            digital_place(*initial, start, *end, &gaps, map)
        }
        (
            HeaderKind::Analog {
                first,
                period,
                phase,
                count,
                coding,
                lost_before,
                lost_after,
                ..
            },
            List::Breaks(breaks),
        ) => analog_place(
            *first,
            grid_of(*period, *phase),
            *count,
            breaks,
            *lost_before,
            *lost_after,
            c.shaping.kept,
            h.length,
            Rule::Coding(*coding),
            map,
        ),
        _ => stored_place(footer, i),
    };
    match &mut place {
        Place::Unavailable(_) => {}
        Place::Digital { gap_count, .. } => *gap_count = c.data.list_len() as usize,
        Place::Analog {
            end, lost_after, ..
        } if !slice.to_end => {
            *end = h.length;
            *lost_after = 0;
        }
        Place::Analog { .. } => {}
    }
    place
}

/// A channel's place from its header alone, for a sketch: no gap or break, and an analog
/// channel's data running to the length, which bounds wherever its last run ends. The samples
/// lost after its last are left out, since only its last run places them.
fn header_place(place: &Place, length: i64) -> Place {
    let mut place = place.clone();
    if let Place::Analog {
        end, lost_after, ..
    } = &mut place
    {
        *end = length;
        *lost_after = 0;
    }
    place
}

/// Channel `o` of `footer`, one this version can't read, kept in its place by its name.
fn unavailable_info(footer: &Footer, o: usize) -> (ChannelInfo, Place) {
    let h = &footer.header;
    let (name, unit) = match h.channels.get(o) {
        Some(c) => (c.name.clone(), String::new()),
        None => {
            let d = &h.derived[o - h.channels.len()];
            (d.name.clone(), d.unit.clone())
        }
    };
    let why = match footer.check_available(o) {
        Err(e) => e.to_string(),
        Ok(()) => "an operand is unavailable".into(),
    };
    let info = ChannelInfo {
        name,
        kind: ChannelKind::Unavailable,
        unit,
        resolution: None,
        significant: None,
        unavailable: Some(why.clone()),
    };
    (info, Place::Unavailable(why))
}

/// The channels of `footer`, those whose lists are in pages not yet read with none, and those
/// this version can't read kept in their places.
fn header_channels(footer: &Footer, products: &[Option<(usize, usize, Product)>]) -> Built {
    let h = &footer.header;
    let mut built = Built {
        channels: Vec::new(),
        places: Vec::new(),
    };
    for (i, c) in h.channels.iter().enumerate() {
        if !footer.available(i) {
            let (info, place) = unavailable_info(footer, i);
            built.channels.push(info);
            built.places.push(place);
            continue;
        }
        built.channels.push(match &c.data {
            HeaderKind::Digital { .. } => ChannelInfo {
                name: c.name.clone(),
                kind: ChannelKind::Digital,
                unit: String::new(),
                resolution: None,
                significant: None,
                unavailable: None,
            },
            HeaderKind::Analog {
                unit,
                coding,
                significant,
                ..
            } => analog_info(&c.name, unit, *coding, *significant),
            // Unavailable, which went on above.
            HeaderKind::Other { .. } => unavailable_info(footer, i).0,
        });
        built.places.push(stored_place(footer, i));
    }
    let stored = h.channels.len();
    for (k, (d, product)) in h.derived.iter().zip(products).enumerate() {
        match product {
            Some((a, b, product)) if footer.available(stored + k) => {
                built
                    .places
                    .push(derived_place(&built.places[*a], *product));
                let info = derived_info(&d.declared(), (*a, *b), *product, &built.channels);
                built.channels.push(info);
            }
            _ => {
                let (info, place) = unavailable_info(footer, stored + k);
                built.channels.push(info);
                built.places.push(place);
            }
        }
    }
    built
}

/// The ticks `a` marks: its span, or one tick for a point.
pub(crate) fn marked(a: &Annotation) -> Range<i64> {
    a.start..a.end.unwrap_or(a.start).max(a.start + 1)
}

pub(crate) fn widen(extent: &mut Option<Range<i64>>, r: Range<i64>) {
    if r.end > r.start {
        *extent = Some(match extent.take() {
            None => r,
            Some(e) => e.start.min(r.start)..e.end.max(r.end),
        });
    }
}

/// Why a reader ignores the decode record of a recording read shaped.
const SHAPED_RECORD: &str = "the recording is read with channels moved or trimmed, and its decode record holds them as the file has them";

/// `m` with its source's ticks placed `d` axis ticks later: `along` of them by its origin, and the
/// rest, which `Recording::moved` keeps to a whole number of its source's ticks, on its source's
/// timeline, by its offset.
fn moved_map(m: Mapping, d: i64, along: i64) -> Mapping {
    if d == 0 {
        return m;
    }
    let r = m.m();
    let rest = i128::from(d) - i128::from(along);
    let n = rest * i128::from(r.den()) / i128::from(r.num());
    Mapping::new(
        m.origin().saturating_add(along),
        m.offset().saturating_add(n as i64),
        r,
    )
}

/// Whether `d` axis ticks are a whole number of ticks of a source whose `m` is `m`, and a number
/// an offset holds.
fn whole(d: i128, m: Ratio) -> bool {
    let x = d * i128::from(m.den());
    let num = i128::from(m.num());
    x % num == 0 && i64::try_from(x / num).is_ok()
}

/// The part of each of `moves` a channel's mapping takes by its origin (`moved_map`); the rest
/// goes on its source's timeline. A source's moves go wholly on its timeline where each is a
/// whole number of its ticks. Else, where they differ from each other by whole ticks, as a
/// merge's alignment of part of a tick and its channels' own moves do, each takes the least by
/// its origin. Else a move of part of a tick goes wholly by its origin and a whole one stays on
/// the timeline, so channels moved apart by part of a tick share no timeline. Empty where every
/// part is none.
fn parts_by_origin(rec: &Recording, moves: &[i64]) -> Vec<i64> {
    let m_of = |c: usize| match &rec.places[c] {
        Place::Digital { map, .. } | Place::Analog { map, .. } => Some(map.m()),
        Place::Unavailable(_) => None,
    };
    let part = |(c, &d): (usize, &i64)| match m_of(c) {
        Some(m) if whole(d.into(), m) => 0,
        _ => d,
    };
    if moves.iter().enumerate().all(|cd| part(cd) == 0) {
        return Vec::new();
    }
    let mut along: Vec<i64> = moves.iter().enumerate().map(part).collect();
    let stored = rec.places.len() - rec.products.len();
    let by_source: BinaryHeap<(u32, usize)> = (0..stored)
        .filter(|&c| m_of(c).is_some())
        .map(|c| (crate::cursor::source_of(rec, c), c))
        .collect();
    // A heap's sort, a few hundred bytes of the page's module where a slice's is 7 kB.
    let by_source = by_source.into_sorted_vec();
    for one in by_source.chunk_by(|a, b| a.0 == b.0) {
        let Some(m) = m_of(one[0].1) else { continue };
        if one.iter().all(|&(_, c)| along[c] == 0) {
            continue;
        }
        let least = one.iter().map(|&(_, c)| moves[c]).min().unwrap_or(0);
        let apart = |c: usize| i128::from(moves[c]) - i128::from(least);
        if one.iter().all(|&(_, c)| whole(apart(c), m)) {
            one.iter().for_each(|&(_, c)| along[c] = least);
        }
    }
    along
}

fn span_of(markers: &[Marker]) -> Option<Range<i64>> {
    let mut span = None;
    for m in markers {
        widen(&mut span, marked(&m.annotation));
    }
    span
}

/// A level's blocks not yet written, then its run, as `Snapshot::unwritten_overview` lists
/// them: each one's `k`, `n` and bytes.
#[cfg(feature = "live")]
fn unwritten_keys(level: &LevelSnapshot) -> Vec<(u64, u64, &Arc<Vec<u8>>)> {
    level
        .queued
        .iter()
        .map(|s| (s.k, u64::from(s.n), &s.raw))
        .chain(level.run.iter().map(|r| (r.k, r.n, &r.raw)))
        .collect()
}

/// Markers from a sidecar, in the order it gives them, which is their arrival.
fn markers_of(annotations: Vec<Annotation>) -> Vec<Marker> {
    let mut markers: Vec<Marker> = annotations
        .into_iter()
        .enumerate()
        .map(|(arrival, annotation)| Marker {
            cursor: MarkerCursor {
                tick: annotation.start,
                arrival: arrival as u64,
            },
            annotation,
        })
        .collect();
    markers.sort_unstable_by_key(by_cursor);
    markers
}

/// What a read of a file's annotations gave, or why they don't hold, which reading them again
/// doesn't change.
pub(crate) type ReadOnce<T> = OnceCell<Result<T, String>>;

/// What `cell` keeps, read with `read` the first time, once for threads that ask at once. A read
/// whose bytes didn't come is not kept: the next call makes it again.
pub(crate) fn read_once<T>(
    cell: &ReadOnce<T>,
    read: impl FnOnce() -> Result<T, Error>,
) -> Result<&T, Error> {
    let kept = cell.get_or_try_init(|| match read() {
        Err(e @ Error::Io(_)) => Err(e),
        read => Ok(read.map_err(annotations_cause)),
    })?;
    (kept.as_ref()).map_err(|e| Error::Annotations(e.clone()))
}

/// What `read_once` keeps of `e`, which every read of it wraps in `Error::Annotations` again: an
/// annotations error's own text, so that the prefix shows once.
fn annotations_cause(e: Error) -> String {
    match e {
        Error::Annotations(cause) => cause,
        e => e.to_string(),
    }
}

/// The hand-written file of a bundle, its one TOML file, and the files it includes; or how many
/// TOML files the bundle holds, where that isn't one.
pub(crate) fn bundled(
    files: &BTreeMap<String, String>,
) -> Result<(&str, Vec<Included<'_>>), usize> {
    let hand = annotations::hand_written(files.keys().map(String::as_str))?;
    let included = files
        .iter()
        .filter(|(name, _)| name.as_str() != hand)
        .map(|(name, text)| Included { name, text })
        .collect();
    Ok((&files[hand], included))
}

impl Recording {
    /// A finished file, from its trailer and footer: nothing else is read until asked for. Its
    /// bundled annotations are its markers, read when first asked for. `Error::Unfinished` for a
    /// file with no trailer (cut off by a crash), so the host can offer the Recutter's repair;
    /// `open` never repairs in memory.
    #[tracing::instrument(level = "debug", name = "open", skip_all)]
    pub fn open(bytes: Arc<dyn Bytes>, cache: Cache) -> Result<Self, Error> {
        let size = bytes.size()?;
        if size < PREAMBLE_LEN as u64 || read(&*bytes, 0, MAGIC.len())? != MAGIC {
            return Err(DecodeError::NotTickwave.into());
        }
        let footer = Footer::read(size, |at, len| Ok(read(&*bytes, at, len as usize)?));
        let footer = footer.map_err(|e| match e {
            Error::Decode(DecodeError::Unfinished) => Error::Unfinished,
            e => e,
        })?;
        Ok(Self::from_footer(footer, bytes, cache, MAX_DECODED))
    }

    /// The finished file `bytes` holds, whose footer the caller has read, as a reader that fetches
    /// the file's end first has: `open` without a read. A block, overview block or strip that
    /// decodes to more than `max_decoded` bytes is refused where it is asked for.
    pub fn from_footer(
        footer: Footer,
        bytes: Arc<dyn Bytes>,
        cache: Cache,
        max_decoded: usize,
    ) -> Self {
        let products = footer.products.clone();
        let Built { channels, places } = header_channels(&footer, &products);
        let h = &footer.header;
        let stored = h.channels.len();
        // A channel's list in pages, or its first operand's, is read when it is first asked for.
        // A channel this version can't read, or a derived one it can't compute, has none to read.
        let listed = (0..places.len())
            .map(|o| {
                if matches!(places[o], Place::Unavailable(_)) {
                    return None;
                }
                let c = match o.checked_sub(stored) {
                    Some(k) => products.get(k).copied().flatten()?.0,
                    None => o,
                };
                (!footer.list_known(c)).then(OnceLock::new)
            })
            .collect();
        let levels = footer
            .channels
            .iter()
            .map(|ch| {
                // Nothing of an unavailable channel's overview is read.
                if !ch.available {
                    return Vec::new();
                }
                let in_blocks = ch.levels.iter().enumerate().map(|(li, (l, _))| LevelAt {
                    shift: l.shift,
                    parts: vec![Part::Blocks(li)],
                    covered: format_overview::buckets(h.length, l.shift),
                });
                in_blocks
                    .chain([LevelAt {
                        shift: ch.strip_shift,
                        parts: vec![Part::Strip],
                        covered: format_overview::buckets(h.length, ch.strip_shift),
                    }])
                    .collect()
            })
            .collect();
        let length = h.length;
        Self {
            timebase: h.timebase,
            length,
            sources: h.sources.clone(),
            title: h.title.clone(),
            meta: h.meta.clone(),
            shaping: h.channels.iter().map(|c| c.shaping.clone()).collect(),
            products,
            bytes,
            cache,
            max_decoded,
            channels,
            places,
            #[cfg(feature = "live")]
            blocks: vec![Vec::new(); stored],
            levels,
            markers: ReadOnce::new(),
            bundle: ReadOnce::new(),
            bundled: Some(footer.bundle.is_some()),
            declared: OnceLock::new(),
            given_persistences: None,
            extent: OnceLock::new(),
            sketch_extent: OnceLock::new(),
            wholes: Default::default(),
            store: Store::Finished(Arc::new(Finished {
                strips: (0..footer.channels.len())
                    .map(|_| OnceLock::new())
                    .collect(),
                footer: RwLock::new(footer),
                listed,
            })),
            revision: Revision::new(),
            shaped: None,
            shaped_length: length,
        }
    }

    /// `frame` decoded to `len` bytes, refused past the most this recording decodes.
    pub(crate) fn inflate(&self, frame: &[u8], len: usize) -> Result<Vec<u8>, DecodeError> {
        decode::inflate_limited(frame, len, self.max_decoded)
    }

    /// Markers from a sidecar the host passes, in place of the file's bundled ones: `hand` the
    /// hand-written file's TOML, and the files it includes. What breaks a rule is left out and
    /// named among `markers_left_out`, as in a bundle, and `check_sidecar` gives those alone. Err
    /// with every problem, joined, where none of it is this recording's to show
    /// (`annotations::Resolved::refused`).
    pub fn with_sidecar(mut self, hand: &str, included: &[Included<'_>]) -> Result<Self, Error> {
        let (resolved, declared) = match &self.store {
            Store::Finished(f) => {
                let header = &f.footer().header;
                let mut declared = crate::markers::Declared::from_sidecar(hand, included, header);
                declared.external_analyses = Some(annotations::analyses(hand, included, header));
                self.given_persistences = Some(annotations::persistences(hand, included, header).0);
                (
                    annotations::resolve_lenient(hand, included, header, None),
                    declared,
                )
            }
            #[cfg(feature = "live")]
            Store::Live(_) => {
                return Err(Error::Annotations(
                    "a recording still being written takes its writer's annotations".into(),
                ));
            }
        };
        // An alias of a decoded item waits for a decode (ANNOTATIONS.md, "Decoded items"), and is
        // no marker until one resolves it.
        if resolved.refused {
            return Err(Error::Annotations(resolved.problems.join("; ")));
        }
        let mut list = markers_of(resolved.annotations);
        self.declared = OnceLock::from(declared);
        // With what a later minor version holds that this one leaves out, as the bundled reading
        // names both (`every_marker`).
        let mut left_out = resolved.problems;
        left_out.extend(annotations::notes(hand, included));
        self.keep_available(&mut list, &mut left_out);
        let mut markers = Markers::of(list);
        markers.left_out = left_out;
        markers.decoded = resolved.pending;
        self.markers = ReadOnce::from(Ok(markers));
        if let Some(shaped) = &mut self.shaped {
            shaped.markers = ReadOnce::new();
        }
        self.bundled = None;
        Ok(self)
    }

    /// The persistence views `tables`, as a host reads them from a sidecar apart from the recording
    /// (`annotations::persistences_json`), in place of those the recording declares. They replace
    /// the tables an earlier `with_sidecar` or `with_persistences` declared, as `with_sidecar`
    /// replaces a bundle's: whichever is called last wins. `persistences` holds them to the
    /// recording's channels.
    pub fn with_persistences(
        mut self,
        tables: Vec<annotations::Persistence>,
    ) -> Result<Self, Error> {
        #[cfg(feature = "live")]
        if let Store::Live(_) = &self.store {
            return Err(Error::Annotations(
                "a recording still being written takes its writer's annotations".into(),
            ));
        }
        self.given_persistences = Some(tables);
        Ok(self)
    }

    /// The analyses `tables`, in place of the `[[decode]]` tables the recording's sidecar holds.
    pub fn with_analyses(mut self, tables: Vec<annotations::Analysis>) -> Result<Self, Error> {
        let mut declared = self.declared()?.clone();
        declared.external_analyses = Some((tables, vec![]));
        self.declared = OnceLock::from(declared);
        Ok(self)
    }

    /// Check external annotations against the finished recording.
    pub fn check_sidecar(&self, hand: &str, included: &[Included<'_>]) -> Result<(), Error> {
        let finished = self.finished().ok_or(Error::Unfinished)?;
        annotations::resolve(hand, included, &finished.footer().header, None)
            .map(|_| ())
            .map_err(|problems| Error::Annotations(problems.join("\n")))
    }

    /// Read the bundled sidecar's TOML and JSONL files, with a bound on decoded text.
    pub fn bundled_sidecar(
        &self,
        max_bytes: usize,
    ) -> Result<Option<escapement_tickwave_format::parts::Sidecar>, Error> {
        let finished = self.finished().ok_or(Error::Unfinished)?;
        finished
            .footer()
            .read_sidecar_limited(|offset, len| self.stored(offset, len as usize), max_bytes)
    }

    /// A file a writer in this process writes. `snapshot` is `Writer::snapshot()` taken after the
    /// bytes it covers are in the file (writer.rs:1009-1010); give it each newer one through
    /// `update`. Keep the same cache across a recording's snapshots: written blocks don't change.
    /// The recording ends where what the writer holds does, and so do its digital channels.
    #[cfg(feature = "live")]
    #[tracing::instrument(level = "debug", name = "live", skip_all)]
    pub fn live(snapshot: Snapshot, bytes: Arc<dyn Bytes>, cache: Cache) -> Result<Self, Error> {
        let d = snapshot.declaration();
        let products = format_overview::products(&d.channels, &d.derived);
        let mut built = Built {
            channels: Vec::new(),
            places: Vec::new(),
        };
        for (i, ch) in d.channels.iter().enumerate() {
            // A writer takes only a declaration that maps every channel.
            let map = d.mapping(i).unwrap_or(Mapping::IDENTITY);
            match &ch.data {
                DeclaredKind::Digital { initial, .. } => {
                    built.channels.push(ChannelInfo {
                        name: ch.name.clone(),
                        kind: ChannelKind::Digital,
                        unit: String::new(),
                        resolution: None,
                        significant: None,
                        unavailable: None,
                    });
                    let start = d.start(i).unwrap_or(0);
                    built
                        .places
                        .push(digital_place(*initial, start, start, &[], map));
                }
                DeclaredKind::Analog {
                    unit,
                    period,
                    phase,
                    coding,
                    significant,
                    ..
                } => {
                    built
                        .channels
                        .push(analog_info(&ch.name, unit, *coding, *significant));
                    built.places.push(analog_place(
                        0,
                        grid_of(*period, *phase),
                        0,
                        Vec::new(),
                        0,
                        0,
                        ch.shaping.kept,
                        0,
                        Rule::Coding(*coding),
                        map,
                    ));
                }
                DeclaredKind::Other { .. } => {
                    unreachable!("a writer takes no channel of another kind")
                }
            }
        }
        add_derived(&mut built, &d.derived, &products);
        let n = d.channels.len();
        let overviews = built.places.len();
        let mut rec = Self {
            timebase: d.timebase,
            length: 0,
            sources: d.sources.clone(),
            title: d.title.clone(),
            meta: d.meta.clone(),
            shaping: d.channels.iter().map(|c| c.shaping.clone()).collect(),
            products: products.into_iter().map(Some).collect(),
            bytes,
            cache,
            max_decoded: MAX_DECODED,
            channels: built.channels,
            places: built.places,
            blocks: vec![Vec::new(); n],
            levels: vec![Vec::new(); overviews],
            markers: ReadOnce::from(Ok(Markers::default())),
            bundle: ReadOnce::new(),
            bundled: None,
            declared: OnceLock::from(crate::markers::Declared::default()),
            given_persistences: None,
            extent: OnceLock::new(),
            sketch_extent: OnceLock::new(),
            wholes: Default::default(),
            store: Store::Live(Box::new(Live {
                // Until the first snapshot is applied: the tables are brought up to none yet.
                snapshot: snapshot.clone(),
                refs: vec![Vec::new(); n],
                unwritten: vec![Vec::new(); n],
                rows: vec![Vec::new(); overviews],
                unwritten_overview: vec![Vec::new(); overviews],
                seen: Seen {
                    gaps: vec![0; n],
                    runs: vec![0; n],
                    parts: 0,
                    unwritten: Default::default(),
                },
                changes: VecDeque::new(),
                promises: vec![0; n],
            })),
            revision: Revision::new(),
            shaped: None,
            shaped_length: 0,
        };
        let fresh = rec.read_since(snapshot)?;
        rec.apply(fresh);
        Ok(rec)
    }

    /// Takes a newer snapshot of the writer this recording was made live from. Its work is what
    /// the writer added since the last one: the blocks written, gaps, runs and annotations since,
    /// the blocks not yet written that the last one didn't hold, and the open block, decoded. On
    /// an error the recording keeps the last snapshot.
    #[cfg(feature = "live")]
    #[tracing::instrument(level = "debug", name = "update", skip_all)]
    pub fn update(&mut self, snapshot: Snapshot) -> Result<(), Error> {
        if !matches!(self.store, Store::Live(_)) {
            return Err(Error::NotLive);
        }
        let fresh = self.read_since(snapshot)?;
        self.apply(fresh);
        Ok(())
    }

    /// Reads what `snapshot` holds past what `seen` counts: each channel's pages past those it
    /// has, the blocks and overview blocks not yet written that the snapshot the tables were
    /// last brought up to didn't hold, and the annotation parts since.
    #[cfg(feature = "live")]
    fn read_since(&self, snapshot: Snapshot) -> Result<Fresh, Error> {
        let Store::Live(live) = &self.store else {
            unreachable!("an update is for a live recording");
        };
        let Live {
            refs,
            unwritten,
            rows,
            unwritten_overview,
            seen,
            ..
        } = &**live;
        // The tables hold the snapshots they took; a recording just made live has taken none.
        let previous = (self.revision.snapshots > 0).then_some(&live.snapshot);
        let stored = snapshot.declaration().channels.len();
        let mut fetch = |offset: u64, len: u32| -> Result<Vec<u8>, Error> {
            Ok(read(&*self.bytes, offset, len as usize)?)
        };
        let mut fresh_refs = Vec::with_capacity(stored);
        let mut fresh = Vec::with_capacity(stored);
        let mut opens = Vec::with_capacity(stored);
        let mut new_gaps = Vec::with_capacity(stored);
        let mut new_runs = Vec::with_capacity(stored);
        for (c, known) in refs.iter().enumerate() {
            fresh_refs.push(snapshot.block_refs_from(c, known, &mut fetch)?);
            new_gaps.push(snapshot.gaps_from(c, seen.gaps[c] as u64, &mut fetch)?);
            new_runs.push(snapshot.runs_from(c, seen.runs[c] as u64, &mut fetch)?);
            let now = snapshot.channel(c).map_or(&[][..], |ch| &ch.unwritten);
            let before = previous
                .and_then(|p| p.channel(c))
                .map_or(&[][..], |p| &p.unwritten);
            // The open block, last, is new in every snapshot.
            let closed = now.len().saturating_sub(1);
            let mut blocks = Vec::with_capacity(now.len());
            for (j, u) in now[..closed].iter().enumerate() {
                let held = before
                    .iter()
                    .position(|b| {
                        Arc::ptr_eq(&b.raw, &u.raw)
                            && b.head == u.head
                            && b.first_index == u.first_index
                    })
                    .and_then(|i| unwritten.get(c)?.get(i));
                blocks.push(match held {
                    Some(b) => Arc::clone(b),
                    None => Arc::new(snapshot.unwritten_block(c, j)?),
                });
            }
            fresh.push(blocks);
            // The open block of the snapshot before, where this one is it grown: only what it
            // gained is decoded, and joined to it once nothing can fail.
            let held = unwritten.get(c).and_then(|u| u.last());
            let gained = match held {
                Some(h) => snapshot.gained(c, closed, h)?,
                None => None,
            };
            opens.push(match (held, gained) {
                (Some(h), Some(gained)) => Open::Grown {
                    held: Arc::clone(h),
                    gained,
                },
                _ => Open::Whole(snapshot.unwritten_block(c, closed)?),
            });
        }
        let mut fresh_rows = Vec::with_capacity(self.places.len());
        let mut fresh_overview = Vec::with_capacity(self.places.len());
        for (o, known_rows) in rows.iter().enumerate() {
            let ladder = snapshot.overview(o).expect("an overview for every channel");
            let (mut level_rows, mut level_blocks) = (Vec::new(), Vec::new());
            for (li, level) in ladder.levels.iter().enumerate() {
                if level.in_blocks {
                    let known = known_rows.get(li).map_or(&[][..], |r| &r[..]);
                    level_rows.push(snapshot.level_refs(o, li, known, &mut fetch)?);
                    // The previous snapshot's blocks of this level, each with what the tables
                    // hold of it decoded: none where the level wasn't in blocks.
                    let before: Vec<_> = previous
                        .and_then(|p| p.overview(o)?.levels.get(li))
                        .map(unwritten_keys)
                        .unwrap_or_default();
                    let decoded = unwritten_overview
                        .get(o)
                        .and_then(|l| l.get(li))
                        .map_or(&[][..], |b| &b[..]);
                    let mut blocks = Vec::new();
                    for (j, (k, n, raw)) in unwritten_keys(level).into_iter().enumerate() {
                        let held = before
                            .iter()
                            .zip(decoded)
                            .find(|(b, _)| (b.0, b.1) == (k, n) && Arc::ptr_eq(b.2, raw));
                        blocks.push(match held {
                            Some((_, d)) => Arc::clone(d),
                            None => Arc::new(snapshot.unwritten_overview_block(o, li, j)?),
                        });
                    }
                    level_blocks.push(blocks);
                } else {
                    level_rows.push(Vec::new());
                    level_blocks.push(Vec::new());
                }
            }
            fresh_rows.push(level_rows);
            fresh_overview.push(level_blocks);
        }
        // The annotation parts written since, and those not yet written.
        let mut written_parts = Vec::new();
        for row in snapshot.part_rows_from(seen.parts, &mut fetch)? {
            let frame = fetch(row.offset, row.length)?;
            written_parts.push(snapshot.decode_part(&row, &frame)?);
        }
        let unwritten_parts = snapshot.unwritten_parts()?;
        Ok(Fresh {
            snapshot,
            refs: fresh_refs,
            unwritten: fresh,
            opens,
            gaps: new_gaps,
            runs: new_runs,
            rows: fresh_rows,
            overview: fresh_overview,
            written_parts,
            unwritten_parts,
        })
    }

    /// Brings the tables up to the snapshot `read_since` read, and holds it.
    #[cfg(feature = "live")]
    fn apply(&mut self, read: Fresh) {
        let Fresh {
            snapshot,
            refs,
            unwritten,
            opens,
            gaps,
            runs,
            rows,
            overview,
            written_parts,
            unwritten_parts,
        } = read;
        let Self {
            store,
            places,
            blocks,
            levels,
            markers,
            products,
            length,
            revision,
            ..
        } = self;
        let Store::Live(live) = store else {
            unreachable!("an update is for a live recording");
        };
        live.snapshot = snapshot;
        let stored = live.snapshot.declaration().channels.len();
        let mut changed = live.place_since(places, length, &opens, &gaps, &runs);
        end_places(&mut places[..stored], &live.snapshot, &opens, *length);
        derive_places(places, products, stored, &mut changed, *length);
        live.blocks_since(blocks, refs, unwritten, opens, *length);
        let moved = live.levels_since(levels, rows, overview, *length);
        live.record_change(revision, changed, moved);
        let Some(Ok(markers)) = markers.get_mut() else {
            unreachable!("a live recording's markers are its writer's")
        };
        live.markers_since(markers, &written_parts, &unwritten_parts);
        self.extent = OnceLock::new();
        self.sketch_extent = OnceLock::new();
        if let Some(shaped) = &mut self.shaped {
            shaped.gaps.iter_mut().for_each(|g| *g = OnceLock::new());
            shaped.markers = ReadOnce::new();
        }
        self.shaped_length = self.length_shaped();
    }

    /// Ticks a second.
    pub fn timebase(&self) -> Ratio {
        self.timebase
    }

    /// The ticks the recording covers, `0..length`: a finished file's length, or, live, the later
    /// of where what its writer holds ends and the writer's promise. Moved, the later of that and
    /// each moved channel's end as its footer places it: an analog channel whose list is in pages
    /// ends at the length. Trimmed, where the last of the channels' kept spans ends, each moved
    /// with its channel, an untrimmed channel's the span the file states or the length.
    #[expect(
        clippy::misnamed_getters,
        reason = "the `length` field is the recording's own, unshaped, which its readers work in"
    )]
    pub fn length(&self) -> i64 {
        self.shaped_length
    }

    /// `length`, worked out from the places a sketch reads, which read nothing past the footer.
    /// Kept in a field so that `length` stays a bare field read: a caller's loop that reads it each
    /// time keeps its registers.
    fn length_shaped(&self) -> i64 {
        let Some(shaped) = &self.shaped else {
            return self.length;
        };
        if !shaped.cuts.is_empty() {
            let stored = self.places.len() - self.products.len();
            return (0..stored)
                .map(|c| self.kept_end(c).saturating_add(self.shift(c)))
                .fold(1, i64::max);
        }
        let end = |c: usize| {
            let place = self.sketch_place(c).ok()?;
            Some(place.known().end().saturating_add(self.shift(c)))
        };
        (0..self.places.len())
            .filter(|&c| self.shift(c) != 0)
            .filter_map(end)
            .fold(self.length, i64::max)
    }

    /// The span channel `channel` is trimmed to (`shaped`), in its source's ticks; None for one
    /// read whole.
    pub fn trim(&self, channel: usize) -> Option<Range<i64>> {
        self.cut(channel).map(|cut| cut.from..cut.to)
    }

    /// The axis tick where stored channel `c`'s kept span ends, unmoved: its trim's, else the one
    /// the file states, else the length.
    fn kept_end(&self, c: usize) -> i64 {
        let map = match &self.places[c] {
            Place::Digital { map, .. } | Place::Analog { map, .. } => map,
            Place::Unavailable(_) => return self.length,
        };
        match (self.cut(c), self.shaping.get(c).and_then(|s| s.kept)) {
            (Some(cut), _) => map.axis_saturating(cut.to),
            (None, Some(kept)) => map.axis_saturating(kept.to),
            (None, None) => self.length,
        }
    }

    /// The axis ticks channel `c`'s cut keeps, unmoved, one at least: source ticks can share one.
    pub(crate) fn kept_axis(&self, c: usize, cut: &Cut) -> Range<i64> {
        let (Some(Place::Digital { map, .. }) | Some(Place::Analog { map, .. })) =
            self.places.get(c)
        else {
            return 0..0;
        };
        let from = map.axis_saturating(cut.from);
        from..map.axis_saturating(cut.to).max(from.saturating_add(1))
    }

    /// Whether any channel is moved or trimmed.
    pub(crate) fn is_shaped(&self) -> bool {
        self.shaped.is_some()
    }

    /// Stored channel `c`'s cut, where it is trimmed.
    #[inline]
    pub(crate) fn cut(&self, c: usize) -> Option<&Cut> {
        let cuts = &self.shaped.as_ref()?.cuts;
        let at = cuts.binary_search_by_key(&c, |x| x.0).ok()?;
        Some(&cuts[at].1)
    }

    /// `Error::Trimmed` where channel `c` is trimmed, or derived from one that is: what a read that
    /// doesn't follow a trim asks first.
    #[inline]
    pub(crate) fn untrimmed(&self, c: usize) -> Result<(), Error> {
        match &self.shaped {
            Some(s) if self.cut(c).is_some() || s.over_cut.contains(&c) => Err(Error::Trimmed(c)),
            _ => Ok(()),
        }
    }

    /// Channel `c`'s move along the axis, in ticks: 0 for one not moved.
    #[inline]
    pub(crate) fn shift(&self, c: usize) -> i64 {
        (self.shaped.as_ref())
            .and_then(|m| m.moves.get(c).copied())
            .unwrap_or(0)
    }

    /// Channel `c`'s stored mapping `m`, moved: a whole number of its source's ticks of its move
    /// on its source's timeline.
    pub(crate) fn moved_mapping(&self, c: usize, m: Mapping) -> Mapping {
        let along = (self.shaped.as_ref()).and_then(|m| m.along.get(c).copied());
        moved_map(m, self.shift(c), along.unwrap_or(0))
    }

    /// Each stored channel, then each derived one; a channel's index here is the one a query
    /// names.
    pub fn channels(&self) -> &[ChannelInfo] {
        &self.channels
    }

    pub fn channel(&self, name: &str) -> Option<usize> {
        self.channels.iter().position(|c| c.name == name)
    }

    /// The sources with their `extra`: the declaration's while live, the footer's once finished.
    pub fn sources(&self) -> &[SourceHeader] {
        &self.sources
    }

    /// The title the recording states, if any.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// The metadata the recording states, by key.
    pub fn meta(&self) -> &BTreeMap<String, String> {
        &self.meta
    }

    /// How stored channel `channel` was moved and where it keeps its source's data, in its
    /// source's ticks (FORMAT.md, "Moved and trimmed channels"); None for a derived channel or one
    /// past the last.
    pub fn shaping(&self, channel: usize) -> Option<&Shaping> {
        self.shaping.get(channel)
    }

    /// Where channel `channel`'s source ticks lie on the axis (FORMAT.md, "Times"): its source's
    /// `m`, origin and its own offset, for a readout exact to the source's tick. A derived
    /// channel's is its operands'. On a recording read moved it holds the channel's move, split
    /// between its origin and its offset as `moved` says.
    pub fn mapping(&self, channel: usize) -> Result<Mapping, Error> {
        match self.place_whole(channel)? {
            Place::Digital { map, .. } | Place::Analog { map, .. } => {
                Ok(self.moved_mapping(channel, *map))
            }
            Place::Unavailable(why) => Err(Error::Unavailable {
                channel,
                why: why.clone(),
            }),
        }
    }

    /// `mapping`, unmoved.
    pub(crate) fn stored_mapping(&self, channel: usize) -> Result<Mapping, Error> {
        match self.places.get(channel) {
            Some(Place::Digital { map, .. } | Place::Analog { map, .. }) => Ok(*map),
            _ => Err(Error::NoChannel(channel)),
        }
    }

    /// An analog or derived channel's samples the instrument lost between runs, its breaks'
    /// `lost` summed; 0 for a digital channel, one past the last, or one whose breaks don't read
    /// or that is read trimmed (its queries say why).
    pub fn lost(&self, channel: usize) -> u64 {
        match self.place(channel).ok() {
            Some(Place::Analog { lost, .. }) => *lost,
            _ => 0,
        }
    }

    /// An analog or derived channel's samples the instrument lost before its first sample
    /// (FORMAT.md, "Gaps"); 0 for a digital channel, one past the last or one read trimmed.
    pub fn lost_before(&self, channel: usize) -> u64 {
        if self.untrimmed(channel).is_err() {
            return 0;
        }
        match self.places.get(channel) {
            Some(Place::Analog { lost_before, .. }) => *lost_before,
            _ => 0,
        }
    }

    /// An analog or derived channel's samples the instrument lost after its last sample; 0 for a
    /// digital channel, one past the last or one read trimmed. A live recording's is 0: only the
    /// writer's finish states it.
    pub fn lost_after(&self, channel: usize) -> u64 {
        if self.untrimmed(channel).is_err() {
            return 0;
        }
        match self.places.get(channel) {
            Some(Place::Analog { lost_after, .. }) => *lost_after,
            _ => 0,
        }
    }

    /// A digital channel's gaps, one from tick 0 included; 0 for an analog channel or one read
    /// trimmed. A finished file's header states the count, so it reads nothing.
    pub fn gaps(&self, channel: usize) -> usize {
        if self.untrimmed(channel).is_err() {
            return 0;
        }
        match self.places.get(channel) {
            Some(Place::Digital { gap_count, .. }) => *gap_count,
            _ => 0,
        }
    }

    /// How many markers there are, a finished file's every one read if they aren't yet; 0 where
    /// they don't read (a query asking for markers says why).
    pub fn marker_count(&self) -> usize {
        self.read_markers().map_or(0, |m| m.list.len())
    }

    /// The annotations reading a finished file's markers left out, each with why: one that breaks
    /// a rule of ANNOTATIONS.md, one past the length, a second of an id its generator gave
    /// already (FORMAT.md, "Annotations"), or one naming a channel this version can't read
    /// ("Unavailable channels"), and what a sidecar of a later minor version holds that this
    /// version doesn't know (ANNOTATIONS.md, "Versions"). The rest are its markers. Reads every
    /// marker; empty where they don't read.
    pub fn markers_left_out(&self) -> &[String] {
        self.read_markers().map_or(&[], |m| &m.left_out)
    }

    /// Reads every one of a finished file's markers, from its bundle and every annotation part,
    /// if they aren't read yet: `Error::Annotations` on every call while they don't read, where
    /// `marker_count`, `markers` and `extent` give none. Threads that ask at once read the bundle
    /// once.
    pub fn load_markers(&self) -> Result<(), Error> {
        self.read_markers().map(|_| ())
    }

    /// The sidecar's aliases of decoded items (ANNOTATIONS.md, "Decoded items"), each with its
    /// place in sidecar order: a decode resolves each into a marker, and none is one until then.
    /// Reads the markers as `load_markers` does.
    pub fn decoded_aliases(&self) -> Result<Vec<(usize, annotations::Pending)>, Error> {
        Ok(self.read_markers()?.decoded.clone())
    }

    /// Whether the recording has markers, reading nothing: a finished file whose footer places an
    /// annotation bundle, whatever it holds and whether or not it resolves, or one given a
    /// sidecar with any; a live one whose writer has taken any. So a file whose bundle doesn't
    /// resolve has markers, lost: `load_markers` says why.
    pub fn has_markers(&self) -> bool {
        match self.bundled {
            Some(bundled) => bundled,
            None => self.read_markers().is_ok_and(|m| !m.list.is_empty()),
        }
    }

    /// Whether there is an annotation to show, an alias of a decoded item among them: what a view
    /// takes room for its notes by. Unlike `has_markers`, it is false for a bundle with none in it,
    /// as a recorder leaves that writes its notes' file before it has any. It reads the bundle
    /// where the file has no annotation parts, and one that doesn't resolve counts as annotated.
    pub fn annotated(&self) -> bool {
        let parts = (self.finished()).and_then(|f| f.footer().header.annotation_parts);
        if self.bundled == Some(true) && parts.is_some_and(|n| n > 0) {
            return true;
        }
        match self.read_markers() {
            Ok(m) => !m.list.is_empty() || !m.decoded.is_empty(),
            Err(_) => self.has_markers(),
        }
    }

    /// The markers where they are read whole: a finished file's once every one is read, or a
    /// sidecar's or a writer's. Moved, they are read whole the first time, so that one whose
    /// channel moved reads at its moved tick wherever it lies in the file.
    pub(crate) fn markers_held(&self) -> Option<Result<&Markers, Error>> {
        (self.shaped.is_some() || self.markers.get().is_some()).then(|| self.read_markers())
    }

    /// Every marker, a finished file's read from its bundle and parts the first time; moved,
    /// each with its channels (`moved_with`).
    pub(crate) fn read_markers(&self) -> Result<&Markers, Error> {
        let unmoved = || read_once(&self.markers, || self.bundled_markers());
        let Some(shaped) = &self.shaped else {
            return unmoved();
        };
        read_once(&shaped.markers, || {
            let index: HashMap<&str, usize> = (self.channels.iter().enumerate())
                .map(|(c, info)| (info.name.as_str(), c))
                .collect();
            let every = alike((0..self.channels.len()).map(|c| self.shift(c)));
            let by = |a: &Annotation| {
                let measured = a.measure.as_ref().map(|m| m.channel.as_str());
                let of = |c: &str| index.get(c).map(|&c| self.shift(c));
                moved_with(&a.channels, measured, of, every).unwrap_or(0)
            };
            Ok(unmoved()?.moved(by))
        })
    }

    /// This recording, read moved, with each annotation moved by the ticks `by` gives for it as the
    /// file has it, in place of its channels' moves: a preview of a merge moves whole recordings,
    /// and leaves channels out. It reads every annotation. One read unmoved stays as it is.
    pub fn with_annotations_moved(
        mut self,
        by: impl Fn(&Annotation) -> i64,
    ) -> Result<Recording, Error> {
        if let Some(mut shaped) = self.shaped.take() {
            let moved = read_once(&self.markers, || self.bundled_markers())?.moved(by);
            shaped.markers = OnceCell::with_value(Ok(moved));
            self.shaped = Some(shaped);
        }
        Ok(self)
    }

    /// What identifies a finished file's data, which a recompressed or compacted copy keeps; None
    /// while it is being written.
    pub fn content_id(&self) -> Option<escapement_tickwave_format::header::ContentId> {
        self.finished().map(|f| f.footer().header.content_id)
    }

    /// Where a finished file's header places its decode record (FORMAT.md, "Decode record"), for
    /// a reader to fetch with `stored`, its head first: None where it places none, or while the
    /// file is being written, and why a reader ignores it where the place lies outside the records
    /// between the preamble and the footer (`auxiliary::decode_place`), or where the recording is
    /// read shaped: the record holds a decode of its channels as the file has them.
    pub fn decode_place(
        &self,
    ) -> Option<Result<escapement_tickwave_format::decode_record::Place, String>> {
        let f = self.finished()?;
        let place = escapement_tickwave_format::auxiliary::decode_place(&f.footer())?;
        match self.is_shaped() {
            true => Some(Err(SHAPED_RECORD.into())),
            false => Some(place),
        }
    }

    /// Where the top index places the pages of channel `c`'s block table, as offset and length:
    /// what a read of its blocks fetches first. None while the file is being written, or for a
    /// channel without blocks of its own.
    pub fn block_pages(&self, c: usize) -> Option<Vec<(u64, u32)>> {
        let footer = self.finished()?.footer();
        let blocks = footer.channels.get(c)?.blocks.as_ref()?;
        let top = blocks.levels.last()?;
        Some(top.iter().map(|e| (e.offset, e.length)).collect())
    }

    /// `len` of the file's bytes from `offset`, as stored: for a record the view doesn't read
    /// itself, such as the decode record.
    pub fn stored(&self, offset: u64, len: usize) -> Result<Vec<u8>, Error> {
        Ok(read(&*self.bytes, offset, len)?)
    }

    /// Its number in this process, which no other recording shares, the same file opened again
    /// included.
    pub fn identity(&self) -> u64 {
        self.revision.recording
    }

    /// The store of a finished file; None for a live recording.
    pub(crate) fn finished(&self) -> Option<&Finished> {
        match &self.store {
            Store::Finished(f) => Some(f),
            #[cfg(feature = "live")]
            Store::Live(_) => None,
        }
    }

    /// A finished file's markers whole: every part's lines and the hand-written file's
    /// annotations, its refs followed (FORMAT.md, "Annotations").
    fn bundled_markers(&self) -> Result<Markers, Error> {
        if self.finished().is_none() {
            return Ok(Markers::default());
        }
        let _span = tracing::debug_span!("read markers").entered();
        self.every_marker()
    }

    /// From the first sample to the end of the last sample's time, over every analog channel,
    /// widened by the samples lost before the first and after the last, and by the markers. A
    /// finished file's markers' span comes from its parts table and its bundle, no part read,
    /// until every marker is read. The digital channels' known spans count in a finished recording,
    /// and in one still written where no analog channel has a sample. A channel read trimmed is left
    /// out, and its queries say why. None before any data and any marker.
    pub fn extent(&self) -> Option<Range<i64>> {
        let mut extent = self.data_extent();
        if let Some(span) = self.markers_span() {
            widen(&mut extent, span);
        }
        extent
    }

    /// `extent`, the markers aside. An analog channel whose list is in pages reads the pages its
    /// last run needs; a digital one, where `extent` counts it, the pages its start needs.
    pub(crate) fn data_extent(&self) -> Option<Range<i64>> {
        let reading = Reading::new(&NEVER);
        let place = |c: usize| {
            let span = match self.places.get(c) {
                Some(Place::Analog { .. }) => self.length.saturating_sub(1)..self.length,
                _ => 0..1,
            };
            self.place_over(&reading, c, span).ok()
        };
        self.extent.get_or_init(|| self.find_extent(place)).clone()
    }

    /// `data_extent` from what the header and the footer state, reading nothing: a channel whose
    /// list is in pages has its data run to the length (`header_place`).
    pub(crate) fn sketch_extent(&self) -> Option<Range<i64>> {
        let place = |c: usize| self.sketch_place(c).ok();
        self.sketch_extent
            .get_or_init(|| self.find_extent(place))
            .clone()
    }

    /// The extent of the channels whose places `place` gives: one whose list doesn't read is
    /// left out, and its queries say why.
    fn find_extent<'a>(
        &'a self,
        place: impl Fn(usize) -> Option<Cow<'a, Place>>,
    ) -> Option<Range<i64>> {
        let mut extent: Option<Range<i64>> = None;
        let stored = self.places.len() - self.products.len();
        let analog = |c: &usize| matches!(self.places[*c], Place::Analog { .. });
        // Each channel's place with its move.
        let moved = |c: usize| Some((self.shift(c), place(c)?));
        let by = |r: Range<i64>, d: i64| r.start.saturating_add(d)..r.end.saturating_add(d);
        let places: Vec<(i64, Cow<'a, Place>)> =
            (0..stored).filter(analog).filter_map(moved).collect();
        for (d, place) in &places {
            // From the first sample to where the last one's time ends, which a place from the
            // header alone puts at the length.
            if let Place::Analog { count, end, .. } = &**place
                && *count > 0
                && let Some(runs) = place.runs()
            {
                widen(&mut extent, by(runs.start()..*end, *d));
            }
        }
        // While it is written, a digital channel is known for as long as its recorder has run, sampling
        // or paused, and a view that follows it stays at the last sample.
        if extent.is_none() || self.finished().is_some() {
            for (d, place) in (0..stored).filter(|c| !analog(c)).filter_map(moved) {
                if let Place::Digital { start, end, .. } = &*place {
                    widen(&mut extent, by(*start..*end, d));
                }
            }
        }
        for (d, place) in &places {
            for lost in place.end_losses().into_iter().flatten() {
                widen(&mut extent, by(lost, *d));
            }
        }
        extent
    }

    /// Analog or derived channel `channel`'s runs: its first sample's tick, period, count and
    /// breaks, as the recording holds them now, in its source's ticks, and its mapping to the
    /// axis, which the runs' methods apply.
    pub fn runs(&self, channel: usize) -> Result<Runs<'_>, Error> {
        let mut runs = self
            .place(channel)?
            .runs()
            .ok_or(Error::NoChannel(channel))?;
        runs.map = self.moved_mapping(channel, runs.map);
        Ok(runs)
    }

    /// Where channel `channel`'s data lies: a digital channel's known span and gaps, an analog
    /// one's runs and the end of its last sample's time.
    pub fn known(&self, channel: usize) -> Result<ChannelPlace<'_>, Error> {
        let known = self.place(channel)?.known();
        let d = self.shift(channel);
        let Some(moved) = self.shaped.as_ref().filter(|_| d != 0) else {
            return Ok(known);
        };
        Ok(match known {
            ChannelPlace::Digital {
                start,
                end,
                gaps,
                map,
                source,
            } => ChannelPlace::Digital {
                start: start.saturating_add(d),
                end: end.saturating_add(d),
                map: self.moved_mapping(channel, map),
                source,
                gaps: moved.gaps[channel].get_or_init(|| {
                    let by = |t: i64| t.saturating_add(d);
                    (gaps.iter())
                        .map(|g| Gap {
                            from: by(g.from),
                            to: by(g.to),
                            level: g.level,
                        })
                        .collect()
                }),
            },
            ChannelPlace::Analog { mut runs, end } => {
                runs.map = self.moved_mapping(channel, runs.map);
                ChannelPlace::Analog {
                    runs,
                    end: end.saturating_add(d),
                }
            }
        })
    }

    /// This recording with each listed channel moved along the axis by its ticks, later where
    /// positive, read through the same bytes and cache: the convert flow's preview of a move
    /// (web/src/shaped-source.ts). Every per-channel read answers at the moved ticks — a query's
    /// columns, edges, gaps, lost spans and samples, `edges`, `edge_count`, `gap_ends`, `known`,
    /// `runs`, `mapping`, the statistics, the probe's and the cursors' reads — and a read of a span
    /// asks the channel's data over the span moved back. Nothing is resampled. A channel moved
    /// before tick 0 reaches below it; `length` and `extent` reach the latest moved end. An
    /// annotation moves with its channels where they all move alike, one on none with every
    /// channel (`moved_with`). A move replaces the one the recording had, so `moved(&[])` reads it
    /// unmoved again.
    /// `Error::NoChannel` for a channel past the last.
    ///
    /// A move of a whole number of a channel's source's ticks is on the source's timeline, as the
    /// recording Save writes holds it: `mapping` gives it in the channel's offset, and the cursors'
    /// timeline moves with it, so channels of one source moved apart by whole ticks still share
    /// one, and a decoder over them gives the citations Save's recording gives. Where a source's
    /// moves aren't all whole ticks but lie whole ticks apart, as a merge's alignment of part of a
    /// tick puts them, the least of them goes in each channel's origin and the rest on the
    /// timeline. Save puts the alignment alone in the origin, so where the channel moved least
    /// also has a move of its own of `k` of the source's ticks, each tick on the timeline, a
    /// citation's anchor included, is Save's less `k`. Channels of one source moved apart by part
    /// of its tick share no timeline, and a decoder over them is refused. A recording read moved
    /// places no decode record (`decode_place`).
    pub fn moved(&self, moves: &[(usize, i64)]) -> Result<Recording, Error> {
        let whole = |&(channel, by)| ChannelShape {
            channel,
            by,
            keep: None,
        };
        self.shaped(&moves.iter().map(whole).collect::<Vec<_>>())
    }

    /// `moved`, with each listed channel trimmed to the span it keeps too: the capture as its view
    /// shapes it, read as the recording Save writes holds it (FORMAT.md, "Moved and trimmed
    /// channels"). A kept span's ends are the first of the channel's source's ticks at or past
    /// them, as a merge's keep has them, held inside the channel's data. One that keeps all of it
    /// trims nothing, nor does a derived channel's, which has the samples its operands keep.
    ///
    /// What a decoder reads follows the trims: a digital channel's cursors and `whole_line`,
    /// `mapping`, `length`, `edge_total`, and `visit_frames` and `block_ranges`, which give only
    /// the blocks that meet the kept span. An edge keeps its ordinal in the file. Every other read
    /// of a trimmed channel, or of one derived from it, is `Error::Trimmed`. A recording still
    /// being written takes moves alone: `Error::TrimLive`.
    pub fn shaped(&self, shape: &[ChannelShape]) -> Result<Recording, Error> {
        let mut by = vec![0; self.places.len()];
        let mut keeps = vec![None; self.places.len()];
        for s in shape {
            let c = s.channel;
            *by.get_mut(c).ok_or(Error::NoChannel(c))? = s.by;
            keeps[c] = s.keep.as_ref();
        }
        let mut cuts = Vec::new();
        for (c, keep) in keeps.into_iter().enumerate() {
            if let Some(keep) = keep
                && let Some(cut) = self.cut_of(c, keep)?
            {
                cuts.push((c, cut));
            }
        }
        let trimmed = |c: usize| cuts.iter().any(|x| x.0 == c);
        let stored = self.places.len() - self.products.len();
        let over_cut: Vec<usize> = (self.products.iter().enumerate())
            .filter(|(_, p)| p.is_some_and(|(a, b, _)| trimmed(a) || trimmed(b)))
            .map(|(k, _)| stored + k)
            .collect();
        // A channel this version can't read has nothing to move.
        for (d, place) in by.iter_mut().zip(&self.places) {
            if matches!(place, Place::Unavailable(_)) {
                *d = 0;
            }
        }
        let any = by.iter().any(|&d| d != 0) || !cuts.is_empty();
        // The extent this recording found holds for a copy only where neither is shaped.
        let fresh = |extent: &OnceLock<Option<Range<i64>>>| match any || self.is_shaped() {
            true => OnceLock::new(),
            false => extent.clone(),
        };
        let mut copy = Recording {
            bytes: Arc::clone(&self.bytes),
            cache: self.cache.clone(),
            max_decoded: self.max_decoded,
            store: self.store.shared(),
            timebase: self.timebase,
            length: self.length,
            channels: self.channels.clone(),
            places: self.places.clone(),
            #[cfg(feature = "live")]
            blocks: self.blocks.clone(),
            levels: self.levels.clone(),
            markers: self.markers.clone(),
            given_persistences: self.given_persistences.clone(),
            bundle: self.bundle.clone(),
            bundled: self.bundled,
            declared: self.declared.clone(),
            sources: self.sources.clone(),
            title: self.title.clone(),
            meta: self.meta.clone(),
            shaping: self.shaping.clone(),
            products: self.products.clone(),
            extent: fresh(&self.extent),
            sketch_extent: fresh(&self.sketch_extent),
            wholes: Default::default(),
            revision: self.revision.another(),
            shaped: any.then(|| {
                Box::new(Shaped {
                    gaps: by.iter().map(|_| OnceLock::new()).collect(),
                    along: parts_by_origin(self, &by),
                    moves: by,
                    markers: ReadOnce::new(),
                    cuts,
                    over_cut,
                })
            }),
            shaped_length: self.length,
        };
        copy.shaped_length = copy.length_shaped();
        Ok(copy)
    }

    /// Channel `c` cut to `keep`, axis ticks unmoved; None where that keeps all of it, and for a
    /// channel with no data of its own to cut.
    fn cut_of(&self, c: usize, keep: &Range<i64>) -> Result<Option<Cut>, Error> {
        let stored = self.places.len() - self.products.len();
        let map = match &self.places[c] {
            Place::Digital { map, .. } | Place::Analog { map, .. } if c < stored => map,
            _ => return Ok(None),
        };
        if self.finished().is_none() {
            return Err(Error::TrimLive);
        }
        // The channel's own span, as a merge takes an input's channel (import's `own_span`).
        let own = match self.shaping.get(c).and_then(|s| s.kept) {
            Some(kept) => kept.from..kept.to,
            None => map.first_at(0)..map.first_at(self.length),
        };
        let from = map.first_at(keep.start).max(own.start).min(own.end);
        let to = map.first_at(keep.end).min(own.end).max(from);
        Ok(((from, to) != (own.start, own.end)).then(|| Cut::new(from, to)))
    }

    /// Derived channel `k`'s operands and rule; `Error::Unavailable` for one this version can't
    /// compute.
    pub(crate) fn product(&self, k: usize) -> Result<(usize, usize, Product), Error> {
        let channel = self.places.len() - self.products.len() + k;
        self.products[k].ok_or_else(|| Error::Unavailable {
            channel,
            why: self.channels[channel]
                .unavailable
                .clone()
                .unwrap_or_default(),
        })
    }

    /// Channel `channel`'s place. A finished file's channel whose list, or first operand's, is
    /// in pages reads it the first time. A place says what the file holds, so one read trimmed has
    /// none to give: `Error::Trimmed`.
    pub(crate) fn place(&self, channel: usize) -> Result<&Place, Error> {
        self.untrimmed(channel)?;
        self.place_whole(channel)
    }

    /// `place` as the file has it, whatever the shape.
    fn place_whole(&self, channel: usize) -> Result<&Place, Error> {
        let place = self.places.get(channel).ok_or(Error::NoChannel(channel))?;
        let Some(f) = self.finished() else {
            return Ok(place);
        };
        let Some(cell) = f.listed.get(channel).and_then(Option::as_ref) else {
            return Ok(place);
        };
        if let Some(listed) = cell.get() {
            return Ok(listed);
        }
        let stored = self.places.len() - self.products.len();
        let listed = match channel.checked_sub(stored) {
            Some(k) => {
                let (a, _, product) = self.product(k)?;
                derived_place(self.place_whole(a)?, product)
            }
            None => {
                let bytes = &self.bytes;
                let mut fetch = |offset: u64, len: u32| -> Result<Vec<u8>, Error> {
                    Ok(read(&**bytes, offset, len as usize)?)
                };
                let mut footer = f.footer.write().unwrap_or_else(|e| e.into_inner());
                let _span = tracing::debug_span!("read list", channel).entered();
                footer.load_list(channel, &mut fetch)?;
                stored_place(&footer, channel)
            }
        };
        Ok(cell.get_or_init(|| listed))
    }

    /// Whether channel `channel` is a finished file's whose list, or first operand's, is in pages
    /// not read whole: its `places` entry holds no gap or break.
    pub(crate) fn paged(&self, channel: usize) -> bool {
        match &self.store {
            Store::Finished(f) => f
                .listed
                .get(channel)
                .and_then(Option::as_ref)
                .is_some_and(|cell| cell.get().is_none()),
            #[cfg(feature = "live")]
            Store::Live(_) => false,
        }
    }

    /// Channel `channel`'s place, exact over the axis ticks of `span` and the sample either side
    /// of it. A channel whose list is in pages, and not read whole, reads only the pages of its
    /// list that `span` needs (see `List`), through `r`.
    pub(crate) fn place_over(
        &self,
        r: &Reading,
        channel: usize,
        span: Range<i64>,
    ) -> Result<Cow<'_, Place>, Error> {
        if !self.paged(channel) {
            return Ok(Cow::Borrowed(self.place(channel)?));
        }
        self.untrimmed(channel)?;
        let Some(f) = self.finished() else {
            unreachable!("only a finished file's lists are in pages");
        };
        let stored = self.places.len() - self.products.len();
        if let Some(k) = channel.checked_sub(stored) {
            let (a, _, product) = self.product(k)?;
            let operand = self.place_over(r, a, span)?;
            return Ok(Cow::Owned(derived_place(&operand, product)));
        }
        let slice = self.list_over(r, f, channel, span)?;
        Ok(Cow::Owned(sliced_place(&f.footer(), channel, slice)))
    }

    /// The digital place around a pulse, including the first gap after the cursor.
    pub(crate) fn place_at_pulse(
        &self,
        r: &Reading,
        channel: usize,
        span: Range<i64>,
    ) -> Result<Cow<'_, Place>, Error> {
        if self.paged(channel)
            && let Some(f) = self.finished()
        {
            self.untrimmed(channel)?;
            let slice = self.list_slice(r, f, channel, span, true)?;
            return Ok(Cow::Owned(sliced_place(&f.footer(), channel, slice)));
        }
        self.place_over(r, channel, span)
    }

    /// Channel `channel`'s place for a sketch, which reads nothing past the footer: a channel
    /// whose list is in pages not read whole is its header's alone (`header_place`).
    pub(crate) fn sketch_place(&self, channel: usize) -> Result<Cow<'_, Place>, Error> {
        if !self.paged(channel) {
            return Ok(Cow::Borrowed(self.place(channel)?));
        }
        self.untrimmed(channel)?;
        let place = self.places.get(channel).ok_or(Error::NoChannel(channel))?;
        Ok(Cow::Owned(header_place(place, self.length)))
    }

    /// Stored channel `c`'s gaps or breaks in pages that the axis ticks of `span` need (see
    /// `List`), each page read once into the cache and checked by `Footer::list_page`.
    pub(crate) fn list_over(
        &self,
        r: &Reading,
        f: &Finished,
        c: usize,
        span: Range<i64>,
    ) -> Result<Slice, Error> {
        self.list_slice(r, f, c, span, false)
    }

    /// `list_over`; where `next_gap`, with the first gap that starts at or past the span's end too.
    pub(crate) fn list_slice(
        &self,
        r: &Reading,
        f: &Finished,
        c: usize,
        span: Range<i64>,
        next_gap: bool,
    ) -> Result<Slice, Error> {
        let (table, map) = {
            let footer = f.footer();
            let table = footer
                .channels
                .get(c)
                .and_then(|ch| ch.list.clone())
                .ok_or(Error::NoChannel(c))?;
            (table, footer.mapping(c).ok_or(Error::NoChannel(c))?)
        };
        let gaps = table.table == escapement_tickwave_format::index::Table::Gaps;
        let (lo, hi) = list_keys(&map, &span);
        let first_entry = table.levels.last().and_then(|l| l.first()).copied();
        // The page that starts at or holds key `k`.
        let page_at = |k: i64| -> Result<Option<Located>, Error> {
            Ok(self
                .pages(r, &table, c, k..k.saturating_add(1))?
                .into_iter()
                .next())
        };
        let mut pages = self.pages(r, &table, c, lo..hi)?;
        if pages.is_empty()
            && let Some(e) = first_entry
            && let Some(at) = page_at(e.first)?
        {
            // A span before the list's first entry: the first page bounds its run.
            pages.push(at);
        }
        let mut lists: Vec<(u64, Arc<List>)> = Vec::with_capacity(pages.len() + 2);
        let mut lacking = NotHere::default();
        for at in &pages {
            if let Some(list) = lacking.take(self.list_page(r, f, &table, c, at))? {
                lists.push((at.j, list));
            }
        }
        lacking.done()?;
        let key = |l: &List, i: usize| match l {
            List::Gaps(g) => g[i].from,
            List::Breaks(b) => b[i].tick,
        };
        let len = |l: &List| match l {
            List::Gaps(g) => g.len(),
            List::Breaks(b) => b.len(),
        };
        // Two entries at or before the span's start: the page before the first where it holds
        // fewer. It and the page after the last are noted together where neither is here yet.
        let mut lacking = NotHere::default();
        let mut before_first = None;
        if let Some((j, first)) = lists.first().cloned() {
            let before = (0..len(&first)).filter(|&i| key(&first, i) <= lo).count();
            if before < 2
                && j > 0
                && let Some(e) = pages.first().map(|p| p.entry)
                && let Some(Some(at)) = lacking.take(page_at(e.first.saturating_sub(1)))?
                && at.j + 1 == j
                && let Some(list) = lacking.take(self.list_page(r, f, &table, c, &at))?
            {
                before_first = Some((at.j, list));
            }
        }
        // A sample's support and a pulse's known span need the next list entry.
        if (!gaps || next_gap)
            && let Some(last) = pages.last()
            && let Some((next, _)) = last.next
            && lists
                .last()
                .is_some_and(|(_, l)| (0..len(l)).all(|i| key(l, i) < hi))
            && let Some(Some(at)) = lacking.take(page_at(next))?
            && at.j == last.j + 1
            && let Some(list) = lacking.take(self.list_page(r, f, &table, c, &at))?
        {
            lists.push((at.j, list));
            pages.push(at);
        }
        lacking.done()?;
        if let Some(before) = before_first {
            lists.insert(0, before);
        }
        let to_end = pages.iter().any(|p| p.next.is_none());
        let first = lists.first().is_none_or(|(j, _)| *j == 0);
        let next = pages
            .last()
            .and_then(|p| Some((p.next?.0, p.j.checked_add(1)?)));
        // Each page was checked against where the next starts, so they follow on.
        let list = if gaps {
            let mut out: Vec<Gap> = Vec::new();
            for (_, l) in &lists {
                if let List::Gaps(g) = &**l {
                    out.extend_from_slice(g);
                }
            }
            List::Gaps(out)
        } else {
            let mut out: Vec<Break> = Vec::new();
            for (_, l) in &lists {
                if let List::Breaks(b) = &**l {
                    out.extend_from_slice(b);
                }
            }
            List::Breaks(out)
        };
        Ok(Slice {
            list,
            to_end,
            first,
            next,
        })
    }

    /// Page `at` of stored channel `c`'s list, read once into the cache and checked.
    pub(crate) fn list_page(
        &self,
        r: &Reading,
        f: &Finished,
        table: &TableIndex,
        c: usize,
        at: &Located,
    ) -> Result<Arc<List>, Error> {
        let key = Key::Leaf(c, table.table, at.j);
        let entry = r.get_or_make(&self.cache, key, || {
            let _span = tracing::debug_span!("read list page", channel = c, page = at.j).entered();
            let bytes = read(&*self.bytes, at.entry.offset, at.entry.length as usize)?;
            let page = table.parse_page(0, at.j, &at.entry, &bytes)?;
            let list = f.footer().list_page(c, at, &page)?;
            let size = match &list {
                List::Gaps(g) => list_size(g),
                List::Breaks(b) => list_size(b),
            };
            Ok::<_, Error>((Entry::List(Arc::new(list)), size))
        })?;
        match entry {
            Entry::List(l) => Ok(l),
            _ => Err(DecodeError::Corrupt(format!(
                "channel {c}: a list page is listed where another kind of record is"
            ))
            .into()),
        }
    }

    /// What changed since revision `r` of this recording; None for another recording's, a later
    /// one, or one older than the changes kept.
    pub(crate) fn changed_since(&self, r: Revision) -> Option<Changed> {
        let now = self.revision;
        if r.recording != now.recording || r.snapshots > now.snapshots {
            return None;
        }
        let changed = Changed {
            channels: vec![i64::MAX; self.places.len()],
            levels: vec![Vec::new(); self.places.len()],
        };
        if r.snapshots == now.snapshots {
            return Some(changed);
        }
        match &self.store {
            Store::Finished(_) => None,
            #[cfg(feature = "live")]
            Store::Live(live) => {
                if live
                    .changes
                    .front()
                    .is_none_or(|c| c.snapshots > r.snapshots + 1)
                {
                    return None;
                }
                let mut changed = changed;
                for c in live.changes.iter().filter(|c| c.snapshots > r.snapshots) {
                    for (x, &y) in changed.channels.iter_mut().zip(&c.channels) {
                        *x = (*x).min(y);
                    }
                    for (mine, theirs) in changed.levels.iter_mut().zip(&c.levels) {
                        for &(shift, at) in theirs {
                            match mine.iter_mut().find(|l| l.0 == shift) {
                                Some(l) => l.1 = l.1.min(at),
                                None => mine.push((shift, at)),
                            }
                        }
                    }
                }
                Some(changed)
            }
        }
    }
}

#[cfg(all(test, feature = "live"))]
mod tests {
    use std::sync::{Arc, Mutex};

    use escapement_tickwave_format::decode::{Block, OverviewBlock};
    use escapement_tickwave_format::header::{
        AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, IntCoding, SourceFormat,
        SourceHeader,
    };
    use escapement_tickwave_format::model::{Gap, Ratio};
    use escapement_tickwave_format::writer::{WriteOptions, Writer};

    use super::{Recording, Store};
    use crate::Cache;

    /// An update reads past what the recording holds, not the whole writer's lists again.
    #[test]
    fn an_update_takes_only_what_came_since() {
        let timebase = Ratio::integer(1000).unwrap();
        let d = Declaration::new(
            timebase,
            vec![
                DeclaredChannel::new("D".into(), DeclaredKind::digital(false))
                    .with_source_name("d".into()),
            ],
            vec![SourceHeader::new(
                SourceFormat::Other("crafted".into()),
                timebase,
            )],
        )
        .with_overview_shift(4);
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        let mut file = w.take_output();
        let mut rec: Option<Recording> = None;
        for k in 0..50i64 {
            w.edge(0, 10 * k).unwrap();
            if k % 10 == 9 {
                w.gap(
                    0,
                    Gap {
                        from: 10 * k + 1,
                        to: 10 * k + 5,
                        level: k % 2 == 0,
                    },
                )
                .unwrap();
            }
            w.flush(10 * k + 6).unwrap();
            let snapshot = w.snapshot();
            file.extend(w.take_output());
            match &mut rec {
                None => {
                    rec = Some(
                        Recording::live(snapshot, Arc::new(file.clone()), Cache::new(1 << 20))
                            .unwrap(),
                    )
                }
                Some(r) => {
                    r.bytes = Arc::new(file.clone());
                    r.update(snapshot).unwrap();
                }
            }
            let r = rec.as_ref().unwrap();
            let Store::Live(live) = &r.store else {
                unreachable!()
            };
            let ch = live.snapshot.channel(0).unwrap();
            assert_eq!(
                live.refs[0].len(),
                ch.blocks.rows as usize + ch.rows.len(),
                "after edge {k}"
            );
            assert_eq!(
                live.seen.gaps[0],
                live.snapshot
                    .gaps_from(0, 0, |at, len| {
                        Ok::<_, escapement_tickwave_format::decode::DecodeError>(
                            file[at as usize..][..len as usize].to_vec(),
                        )
                    })
                    .unwrap()
                    .len(),
                "after edge {k}"
            );
            // The written blocks, those not yet written, then the open one where it holds
            // anything: an empty one has no ticks.
            assert_eq!(
                r.blocks[0].len(),
                live.refs[0].len() + live.unwritten[0].len() - 1,
                "after edge {k}"
            );
        }
    }

    /// Where a finished file's header places its decode record between the preamble and the
    /// footer, its bytes as stored; where it places none, none; and where the place runs past
    /// the footer or into the preamble, why a reader ignores it.
    #[test]
    fn a_decode_record_is_placed_and_its_bytes_read_as_stored() {
        use escapement_tickwave_format::auxiliary;
        use escapement_tickwave_format::decode::{DecodeError, Footer};
        use escapement_tickwave_format::decode_record::{self, Place};
        use escapement_tickwave_format::header::Auxiliary;
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../web/fixtures/identify-swd.tickwave");
        let plain = std::fs::read(path).unwrap();
        let mut payload = decode_record::VERSION.to_le_bytes().to_vec();
        payload.extend([0; 20]);
        payload.extend([7; 40]);
        let record = decode_record::record(&payload);
        let f = Footer::parse(&plain, plain.len() as u64).unwrap();
        let at = f.trailer.footer_offset as usize;
        let footer = &plain[at..at + f.trailer.footer_len as usize];
        let fetch = |at: u64, len: u32| -> Result<Vec<u8>, DecodeError> {
            Ok(plain[at as usize..at as usize + len as usize].to_vec())
        };
        let p = auxiliary::place_decode_record(footer, &f, Some(&record), fetch).unwrap();
        let file = [&plain[..p.keep as usize], &p.tail].concat();
        let open = |b: &[u8]| Recording::open(Arc::new(b.to_vec()), Cache::new(1 << 20)).unwrap();
        assert!(open(&plain).decode_place().is_none());
        let rec = open(&file);
        let place = rec.decode_place().unwrap().unwrap();
        assert_eq!(place.offset, p.keep);
        let stored = rec.stored(place.offset, place.length as usize).unwrap();
        assert_eq!(stored, record);
        let start = rec.finished().unwrap().footer().trailer.footer_offset;
        for bad in [
            Place::new(start - place.length + 1, place.length, place.head),
            Place::new(3, place.length, place.head),
            Place::new(u64::MAX - 1, place.length, place.head),
        ] {
            let f = rec.finished().unwrap();
            f.footer.write().unwrap().header.auxiliary =
                Some(Auxiliary::default().with_decode(Some(bad)));
            let why = rec.decode_place().unwrap().unwrap_err();
            assert!(why.contains("outside the records"), "{bad:?}: {why}");
        }
        assert!(rec.stored(file.len() as u64 - 2, 4).is_err());
    }

    /// A block or overview block not yet written is decoded once, however many snapshots hold
    /// it, and the open block, which changes, in each.
    #[test]
    fn an_update_decodes_a_block_not_yet_written_once() {
        let timebase = Ratio::integer(1000).unwrap();
        let d = Declaration::new(
            timebase,
            vec![
                DeclaredChannel::new(
                    "V".into(),
                    DeclaredKind::analog(
                        "V".into(),
                        Ratio::integer(10).unwrap(),
                        AnalogCoding::Int(IntCoding::new(32, false)),
                    ),
                )
                .with_source_name("v".into()),
            ],
            vec![SourceHeader::new(
                SourceFormat::Other("crafted".into()),
                timebase,
            )],
        )
        .with_overview_shift(4);
        // A 64 KiB block of 16,384 samples takes eight calls to compress, at 8 KiB a call.
        let options = WriteOptions::default()
            .with_level(1)
            .with_block_bytes(1 << 16)
            .with_promise_with_items(true);
        let mut w = Writer::new(d, options).unwrap();
        let file = Arc::new(Mutex::new(w.take_output()));
        w.run(0, 0, 0).unwrap();
        let mut rec: Option<Recording> = None;
        // Each block's bytes, held so no other block's take their address, and what decoded it;
        // an overview block's with its `k` and `n`.
        let mut blocks: Vec<(Arc<Vec<u8>>, Arc<Block>)> = Vec::new();
        type Key = (Arc<Vec<u8>>, u64, u64);
        let mut overview: Vec<(Key, Arc<OverviewBlock>)> = Vec::new();
        let (mut held_again, mut level_held_again) = (0, 0);
        for i in 0..70_000u64 {
            w.sample(0, 3300 + i * 7 % 13).unwrap();
            // Every call while a block closes and compresses, and every 500 otherwise.
            if !(i % 16_384 < 32 || i % 500 == 499) {
                continue;
            }
            let snapshot = w.snapshot();
            file.lock().unwrap().extend(w.take_output());
            match &mut rec {
                None => {
                    let bytes = Arc::new(Shared(Arc::clone(&file)));
                    rec = Some(Recording::live(snapshot, bytes, Cache::new(1 << 20)).unwrap());
                }
                Some(r) => r.update(snapshot).unwrap(),
            }
            let Store::Live(live) = &rec.as_ref().unwrap().store else {
                unreachable!()
            };
            let now = &live.snapshot.channel(0).unwrap().unwritten;
            for (u, b) in now.iter().zip(&live.unwritten[0]).take(now.len() - 1) {
                match blocks.iter().find(|(raw, _)| Arc::ptr_eq(raw, &u.raw)) {
                    Some((_, before)) => {
                        assert!(Arc::ptr_eq(before, b), "after sample {i}");
                        held_again += 1;
                    }
                    None => blocks.push((Arc::clone(&u.raw), Arc::clone(b))),
                }
            }
            let open = live.unwritten[0].last().unwrap();
            assert!(!blocks.iter().any(|(_, b)| Arc::ptr_eq(b, open)));
            for (li, level) in live.snapshot.overview(0).unwrap().levels.iter().enumerate() {
                if !level.in_blocks {
                    continue;
                }
                let decoded = &live.unwritten_overview[0][li];
                assert_eq!(decoded.len(), super::unwritten_keys(level).len());
                for ((k, n, raw), b) in super::unwritten_keys(level).into_iter().zip(decoded) {
                    match overview
                        .iter()
                        .find(|((r, kk, nn), _)| Arc::ptr_eq(r, raw) && (*kk, *nn) == (k, n))
                    {
                        Some((_, before)) => {
                            assert!(Arc::ptr_eq(before, b), "after sample {i}, level {li}");
                            level_held_again += 1;
                        }
                        None => overview.push(((Arc::clone(raw), k, n), Arc::clone(b))),
                    }
                }
            }
        }
        assert!(held_again > 8, "{held_again} blocks held again");
        assert!(
            level_held_again > 100,
            "{level_held_again} overview blocks held again"
        );
    }

    /// A file a writer appends to, read as it is now.
    struct Shared(Arc<Mutex<Vec<u8>>>);

    impl crate::Bytes for Shared {
        fn size(&self) -> std::io::Result<u64> {
            Ok(self.0.lock().unwrap().len() as u64)
        }

        fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
            let file = self.0.lock().unwrap();
            let at = offset as usize;
            buf.copy_from_slice(&file[at..at + buf.len()]);
            Ok(())
        }
    }
}
