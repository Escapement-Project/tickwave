//! What a query reads of a recording: a finished file's index pages, a page at a time for the
//! span asked for, and its decoded blocks, through the cache, and from them a channel's edges and
//! sample values; overview buckets at a level.

use std::io;
use std::ops::{ControlFlow, Range};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use escapement_tickwave_format::decode::{
    Block, BlockChannel, BlockRef, DecodeError, LevelRef, OverviewBlock,
};
use escapement_tickwave_format::header::ChannelKind as HeaderKind;
use escapement_tickwave_format::index::{Located, Table, TableIndex};
use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::{Gap, Sample};
use escapement_tickwave_format::overview::{
    AnalogOverview, BLOCK_BUCKETS, ChannelOverview, DigitalBucket, Level,
};
use escapement_tickwave_format::samples::{self, Values};

use crate::bytes::read;
use crate::cache::{Entry, Key, Reading, block_size, list_size};
use crate::cursor::DigitalCursor;
use crate::readouts::SourceEdges;
use crate::recording::{BlockAt, BlockFrom, Error, Finished, Part, Place, Recording, Rule, Store};
use crate::runs::index_at_or_after;

/// The most samples `values` takes room for before any block decodes: 128 MB of them.
const SAMPLES_UP_FRONT: u64 = 1 << 24;

/// The level before a span's first edge, its edges on the axis, and each one's source tick where
/// the read gives them.
pub type Sourced = (bool, Vec<i64>, Option<Vec<i64>>);

pub(crate) fn check(cancel: &AtomicBool) -> Result<(), Error> {
    if cancel.load(Ordering::Relaxed) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

/// Passes over reads whose bytes aren't here yet (`Held::planning`), so that a read which fails for
/// want of them has asked for every one it could reach, and the plan it was made in names them all.
#[derive(Default)]
pub(crate) struct NotHere(Option<Error>);

impl NotHere {
    /// What `read` gave, or None where its bytes aren't here yet; any other failure is passed on.
    pub fn take<T>(&mut self, read: Result<T, Error>) -> Result<Option<T>, Error> {
        match read {
            Ok(v) => Ok(Some(v)),
            Err(e) if not_here(&e) => {
                self.0.get_or_insert(e);
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    /// Whether none was passed over so far.
    pub fn none(&self) -> bool {
        self.0.is_none()
    }

    /// Fails where a read was passed over.
    pub fn done(self) -> Result<(), Error> {
        self.0.map_or(Ok(()), Err)
    }
}

fn not_here(e: &Error) -> bool {
    matches!(e, Error::Io(e) if e.kind() == io::ErrorKind::WouldBlock)
}

/// What two reads gave, or why one failed, a refusal before bytes that aren't here yet. Both were
/// made by then, so a plan names what either lacks.
fn both<A, B>(a: Result<A, Error>, b: Result<B, Error>) -> Result<(A, B), Error> {
    match (a, b) {
        (Ok(a), Ok(b)) => Ok((a, b)),
        (Err(a), Err(b)) if not_here(&a) => Err(b),
        (Err(e), _) | (_, Err(e)) => Err(e),
    }
}

/// The blocks of a page, in order, that hold any tick of [from, to).
fn meeting(refs: &[BlockRef], from: i64, to: i64) -> impl Iterator<Item = &BlockRef> {
    let first = refs.partition_point(|x| x.end <= from);
    refs[first..].iter().take_while(move |b| b.start < to)
}

/// A level's buckets from one source: bucket `first` of the level is `level`'s bucket 0.
pub(crate) enum Piece<'a> {
    Borrowed(&'a Level),
    #[cfg(feature = "live")]
    Shared(Arc<Level>),
    Block(Arc<OverviewBlock>),
}

impl Piece<'_> {
    pub fn level(&self) -> &Level {
        match self {
            Self::Borrowed(l) => l,
            #[cfg(feature = "live")]
            Self::Shared(l) => l,
            Self::Block(b) => &b.level,
        }
    }
}

/// One analog channel's buckets over a range, as values: the smallest and largest of each, +∞ and
/// −∞ where a bucket holds none, and the sum of each bucket's codes where they are integers.
pub(crate) struct AnalogBuckets {
    pub min: Vec<f64>,
    pub max: Vec<f64>,
    pub sums: Option<Vec<i128>>,
}

/// An entry of a kind its key doesn't hold, which a file can make by listing one record in two
/// tables.
fn misplaced(what: &str) -> Error {
    DecodeError::Corrupt(format!("{what} is listed where another kind of record is")).into()
}

impl Recording {
    /// Channel `c`'s blocks holding any tick of [from, to). A finished file's come from the pages
    /// of its index that hold them, each read once and kept in the cache.
    pub(crate) fn blocks_covering(
        &self,
        r: &Reading,
        c: usize,
        from: i64,
        to: i64,
    ) -> Result<Vec<BlockAt>, Error> {
        let mut out = vec![];
        let Some(f) = self.finished() else {
            self.visit_covering(r, c, from, to, |block| {
                out.push(block);
                ControlFlow::Continue(())
            })?;
            return Ok(out);
        };
        let table = self.block_table(f, c)?;
        let mut lacking = NotHere::default();
        self.visit_pages(r, &table, c, from..to.max(from.saturating_add(1)), |at| {
            if let Some(refs) = lacking.take(self.block_page(r, f, &table, c, &at))? {
                out.extend(meeting(&refs, from, to).map(|b| BlockAt {
                    start: b.start,
                    end: b.end,
                    from: BlockFrom::Frame(*b),
                }));
            }
            Ok(ControlFlow::Continue(()))
        })?;
        lacking.done()?;
        Ok(out)
    }

    /// Finished channel `c`'s block table.
    fn block_table(&self, f: &Finished, c: usize) -> Result<TableIndex, Error> {
        (f.footer().channels.get(c))
            .and_then(|ch| ch.blocks.clone())
            .ok_or(Error::NoChannel(c))
    }

    /// The first of channel `c`'s blocks that holds any tick of [from, to), the rest unread.
    pub(crate) fn first_block_covering(
        &self,
        r: &Reading,
        c: usize,
        from: i64,
        to: i64,
    ) -> Result<Option<BlockAt>, Error> {
        let mut first = None;
        self.visit_covering(r, c, from, to, |block| {
            first = Some(block);
            ControlFlow::Break(())
        })?;
        Ok(first)
    }

    fn visit_covering(
        &self,
        r: &Reading,
        c: usize,
        from: i64,
        to: i64,
        mut visit: impl FnMut(BlockAt) -> ControlFlow<()>,
    ) -> Result<(), Error> {
        #[cfg_attr(
            not(feature = "live"),
            expect(
                clippy::infallible_destructuring_match,
                reason = "a live store is the other arm"
            )
        )]
        let f = match &self.store {
            Store::Finished(f) => f,
            #[cfg(feature = "live")]
            Store::Live(_) => {
                let b = self.blocks.get(c).ok_or(Error::NoChannel(c))?;
                let first = b.partition_point(|x| x.end <= from);
                let last = b.partition_point(|x| x.start < to).max(first);
                for &block in &b[first..last] {
                    if visit(block).is_break() {
                        break;
                    }
                }
                return Ok(());
            }
        };
        let table = self.block_table(f, c)?;
        self.visit_pages(r, &table, c, from..to.max(from.saturating_add(1)), |at| {
            let refs = self.block_page(r, f, &table, c, &at)?;
            for b in meeting(&refs, from, to) {
                if visit(BlockAt {
                    start: b.start,
                    end: b.end,
                    from: BlockFrom::Frame(*b),
                })
                .is_break()
                {
                    return Ok(ControlFlow::Break(()));
                }
            }
            Ok(ControlFlow::Continue(()))
        })
    }

    /// Where channel `c`'s blocks holding any axis tick of [from, to) lie in the file, each its
    /// offset and length: for a reader that fetches them ahead of reading them. Reads the index
    /// pages that list them, as reading the blocks would. A trimmed channel's are those that meet
    /// its kept span.
    pub fn block_ranges(&self, c: usize, from: i64, to: i64) -> Result<Vec<(u64, u32)>, Error> {
        let Some((axis, _)) = self.kept_back(c, from..to) else {
            return Ok(vec![]);
        };
        let mut out = vec![];
        for b in self.blocks_covering(&Reading::new(&NEVER), c, axis.start, axis.end)? {
            match b.from {
                BlockFrom::Frame(f) => out.push((f.row.offset, f.row.length)),
                #[cfg(feature = "live")]
                BlockFrom::Unwritten(_) => {}
            }
        }
        Ok(out)
    }

    /// `span` moved back by channel `c`'s move and held to what its trim keeps, and the move; None
    /// where that is nothing.
    fn kept_back(&self, c: usize, span: Range<i64>) -> Option<(Range<i64>, i64)> {
        let (mut axis, d) = self.back(c, span);
        if let Some(cut) = self.cut(c) {
            let kept = self.kept_axis(c, cut);
            axis = axis.start.max(kept.start)..axis.end.min(kept.end);
            if axis.is_empty() {
                return None;
            }
        }
        Some((axis, d))
    }

    /// `span` moved back by channel `c`'s move: the ticks it asks of the channel's data.
    #[inline]
    pub(crate) fn back(&self, c: usize, span: Range<i64>) -> (Range<i64>, i64) {
        match self.shift(c) {
            0 => (span, 0),
            d => (span.start.saturating_sub(d)..span.end.saturating_sub(d), d),
        }
    }

    /// Visits the stored blocks meeting the axis range in order. Breaking skips the rest
    /// of the index walk. Unwritten blocks of a live recording need no fetch.
    pub fn visit_frames(
        &self,
        c: usize,
        axis: Range<i64>,
        mut visit: impl FnMut(BlockRef) -> ControlFlow<()>,
    ) -> Result<(), Error> {
        let Some((axis, d)) = self.kept_back(c, axis) else {
            return Ok(());
        };
        self.visit_covering(
            &Reading::new(&NEVER),
            c,
            axis.start,
            axis.end,
            |b| match b.from {
                BlockFrom::Frame(mut f) => {
                    f.start = f.start.saturating_add(d);
                    f.end = f.end.saturating_add(d);
                    visit(f)
                }
                #[cfg(feature = "live")]
                BlockFrom::Unwritten(_) => ControlFlow::Continue(()),
            },
        )
    }

    /// The pages at depth 0 of channel `o`'s `table` that hold entries of `keys`, its directory
    /// pages on the way read through the cache.
    pub(crate) fn pages(
        &self,
        r: &Reading,
        table: &TableIndex,
        o: usize,
        keys: Range<i64>,
    ) -> Result<Vec<Located>, Error> {
        let mut out = vec![];
        self.visit_pages(r, table, o, keys, |at| {
            out.push(at);
            Ok(ControlFlow::Continue(()))
        })?;
        Ok(out)
    }

    fn visit_pages(
        &self,
        r: &Reading,
        table: &TableIndex,
        o: usize,
        keys: Range<i64>,
        visit: impl FnMut(Located) -> Result<ControlFlow<()>, Error>,
    ) -> Result<(), Error> {
        let mut fetch = |offset: u64, len: u32| -> Result<Vec<u8>, Error> {
            let key = Key::Page(o, table.table, offset);
            let entry = r.get_or_make(&self.cache, key, || {
                let _span = tracing::debug_span!("read directory", channel = o, offset).entered();
                let bytes = read(&*self.bytes, offset, len as usize)?;
                let size = list_size(&bytes);
                Ok::<_, Error>((Entry::Bytes(Arc::new(bytes)), size))
            })?;
            match entry {
                Entry::Bytes(b) if b.len() == len as usize => Ok(b.to_vec()),
                _ => Err(misplaced("a directory page")),
            }
        };
        table.locate(keys, &mut fetch, visit)
    }

    /// The blocks on page `at` of finished channel `c`'s block table. Where the channel's list
    /// is in pages not read whole, they are not checked against it here: a page's ticks can span
    /// the whole list. `block` checks each block it decodes against the entries its own ticks
    /// need instead.
    fn block_page(
        &self,
        r: &Reading,
        f: &Finished,
        table: &TableIndex,
        c: usize,
        at: &Located,
    ) -> Result<Arc<Vec<BlockRef>>, Error> {
        let key = Key::Leaf(c, Table::Blocks, at.j);
        let entry = r.get_or_make(&self.cache, key, || {
            let _span = tracing::debug_span!("read page", channel = c, page = at.j).entered();
            let bytes = read(&*self.bytes, at.entry.offset, at.entry.length as usize)?;
            let page = table.parse_page(0, at.j, &at.entry, &bytes)?;
            let refs = f.footer().block_page(c, at, &page, None)?;
            let size = list_size(&refs);
            Ok::<_, Error>((Entry::Blocks(Arc::new(refs)), size))
        })?;
        match entry {
            Entry::Blocks(b) => Ok(b),
            _ => Err(misplaced("a page of blocks")),
        }
    }

    /// Finished overview channel `o`'s level `li`'s rows standing for any of its blocks `b0..b1`.
    fn rows_covering(
        &self,
        r: &Reading,
        f: &Finished,
        o: usize,
        li: usize,
        b0: u64,
        b1: u64,
    ) -> Result<Vec<LevelRef>, Error> {
        let footer = f.footer();
        let (level, table) = footer
            .channels
            .get(o)
            .and_then(|ch| ch.levels.get(li))
            .ok_or(Error::NoChannel(o))?;
        let keys = i64::try_from(b0).unwrap_or(i64::MAX)..i64::try_from(b1).unwrap_or(i64::MAX);
        let mut out = Vec::new();
        let mut lacking = NotHere::default();
        for at in self.pages(r, table, o, keys)? {
            let key = Key::Leaf(o, Table::Level(level.shift), at.j);
            let entry = lacking.take(r.get_or_make(&self.cache, key, || {
                let _span = tracing::debug_span!("read page", channel = o, page = at.j).entered();
                let bytes = read(&*self.bytes, at.entry.offset, at.entry.length as usize)?;
                let page = table.parse_page(0, at.j, &at.entry, &bytes)?;
                let rows = footer.level_page(o, li, &at, &page)?;
                let size = list_size(&rows);
                Ok::<_, Error>((Entry::Rows(Arc::new(rows)), size))
            }))?;
            let rows = match entry {
                Some(Entry::Rows(rows)) => rows,
                Some(_) => return Err(misplaced("a page of overview rows")),
                None => continue,
            };
            let first = rows.partition_point(|x| x.k + u64::from(x.row.n) <= b0);
            let last = rows.partition_point(|x| x.k < b1).max(first);
            out.extend_from_slice(&rows[first..last]);
        }
        lacking.done()?;
        Ok(out)
    }

    /// Finished overview channel `o`'s strip, decoded the first time it is asked for.
    fn strip<'s>(&'s self, f: &'s Finished, o: usize) -> Result<&'s Level, Error> {
        let cell = f.strips.get(o).ok_or(Error::NoChannel(o))?;
        if let Some(strip) = cell.get() {
            return Ok(strip);
        }
        let strip = {
            let _span = tracing::debug_span!("decode strip", channel = o).entered();
            f.footer().strip_with(o, |f, len| self.inflate(f, len))?
        };
        Ok(cell.get_or_init(|| strip))
    }

    /// Channel `c`'s block `at`, decoded.
    pub(crate) fn block(&self, r: &Reading, c: usize, at: &BlockAt) -> Result<Arc<Block>, Error> {
        check(r.cancel)?;
        match at.from {
            #[cfg(feature = "live")]
            BlockFrom::Unwritten(j) => match &self.store {
                Store::Live(live) => live
                    .unwritten
                    .get(c)
                    .and_then(|u| u.get(j))
                    .cloned()
                    .ok_or(Error::NoChannel(c)),
                Store::Finished(_) => unreachable!("a finished file's blocks are written {j}"),
            },
            BlockFrom::Frame(b) => {
                let entry = r.get_or_make(&self.cache, Key::Block(b.row.offset), || {
                    let _span = tracing::debug_span!(
                        "decode block",
                        channel = c,
                        start = b.start,
                        length = b.row.length
                    )
                    .entered();
                    let frame = read(&*self.bytes, b.row.offset, b.row.length as usize);
                    // A list in pages not read whole: the entries the block's ticks need.
                    let list = match &self.store {
                        Store::Finished(f) if self.paged(c) => {
                            Some(self.list_over(r, f, c, b.start..b.end))
                        }
                        _ => None,
                    };
                    let (frame, list) = both(frame.map_err(Error::from), list.transpose())?;
                    let inflate = |f: &[u8], len| self.inflate(f, len);
                    let block =
                        match (&self.store, list) {
                            (Store::Finished(f), Some(slice)) => (f.footer())
                                .decode_block_in_with(c, &b, &frame, &slice.list, inflate)?,
                            (Store::Finished(f), None) => {
                                f.footer().decode_block_with(c, &b, &frame, inflate)?
                            }
                            #[cfg(feature = "live")]
                            (Store::Live(live), _) => live.snapshot.decode_block(c, &b, &frame)?,
                        };
                    let size = block_size(&block);
                    Ok::<_, Error>((Entry::Block(Arc::new(block)), size))
                })?;
                match entry {
                    Entry::Block(b) => Ok(b),
                    _ => Err(misplaced("a block")),
                }
            }
        }
    }

    /// Stored analog channel `c`'s samples `i0..i1` as it stores them, from the blocks that
    /// hold them; `place` is the channel's, exact over those samples.
    fn stored_values(
        &self,
        r: &Reading,
        c: usize,
        place: &Place,
        i0: u64,
        i1: u64,
    ) -> Result<Values, Error> {
        let runs = place.runs().ok_or(Error::NoChannel(c))?;
        let (from, to) = (runs.tick(i0), runs.tick(i1 - 1) + 1);
        let mut out: Option<Values> = None;
        let mut lacking = NotHere::default();
        for at in self.blocks_covering(r, c, from, to)? {
            let Some(block) = lacking.take(self.block(r, c, &at))? else {
                continue;
            };
            let BlockChannel::Analog {
                first_index,
                values,
            } = &block.data
            else {
                return Err(Error::NoChannel(c));
            };
            let lo = i0.max(*first_index);
            let hi = i1.min(first_index + values.len() as u64);
            if hi <= lo {
                continue;
            }
            let (a, z) = ((lo - first_index) as usize, (hi - first_index) as usize);
            match (out.get_or_insert_with(|| empty_like(values)), values) {
                (Values::F32(o), Values::F32(v)) => o.extend_from_slice(&v[a..z]),
                (Values::F64(o), Values::F64(v)) => o.extend_from_slice(&v[a..z]),
                (Values::U64(o), Values::U64(v)) => o.extend_from_slice(&v[a..z]),
                (Values::I64(o), Values::I64(v)) => o.extend_from_slice(&v[a..z]),
                _ => unreachable!("a channel's blocks store its samples alike"),
            }
        }
        lacking.done()?;
        Ok(out.unwrap_or(Values::F64(Vec::new())))
    }

    /// Digital channel `channel`'s level at `from` and its edges in [from, to), within the
    /// recording. Past a gap's end the level is the gap's.
    pub fn edges(
        &self,
        channel: usize,
        from: i64,
        to: i64,
        cancel: &AtomicBool,
    ) -> Result<(bool, Vec<i64>), Error> {
        let (span, d) = self.back(channel, from..to);
        let (level, mut ticks, _) =
            self.edges_at(channel, span.start, span.end, cancel, |_| false)?;
        if d != 0 {
            ticks.iter_mut().for_each(|t| *t = t.saturating_add(d));
        }
        Ok((level, ticks))
    }

    /// `edges`, and each edge's source tick: None where those are the axis's own.
    pub fn edges_and_source(
        &self,
        channel: usize,
        from: i64,
        to: i64,
        cancel: &AtomicBool,
    ) -> Result<Sourced, Error> {
        let (span, d) = self.back(channel, from..to);
        let own = |map: &Mapping| !map.is_identity();
        let (level, ticks, source) = self.edges_at(channel, span.start, span.end, cancel, own)?;
        if d == 0 {
            return Ok((level, ticks, source));
        }
        let moved = ticks.iter().map(|t| t.saturating_add(d)).collect();
        Ok((level, moved, Some(source.unwrap_or(ticks))))
    }

    /// Digital channel `channel`'s edges and gap ends over axis ticks [from, to) in its source's
    /// ticks, as a `measure` reads them. A move leaves them as they are.
    pub fn source_edges(
        &self,
        channel: usize,
        span: Range<i64>,
        cancel: &AtomicBool,
    ) -> Result<SourceEdges, Error> {
        self.digital(channel)?;
        let (from, to) = (span.start, span.end);
        let ((level, on_axis, source), ends) = both(
            self.edges_and_source(channel, from, to, cancel),
            self.source_gap_ends(channel, span, cancel),
        )?;
        let m = self.stored_mapping(channel)?.m();
        Ok(SourceEdges::new(level, source.unwrap_or(on_axis), ends, m))
    }

    /// `source_edges` over `span` of a timeline that `map` places on the axis, as a decoded item's
    /// is (`cursor::timeline_map`). Where that is the channel's own source's, an edge is in the span
    /// by its source tick: on a shortened source, the span's end can map to its last edge's axis
    /// tick.
    pub fn source_edges_along(
        &self,
        channel: usize,
        map: &Mapping,
        span: Range<i64>,
        cancel: &AtomicBool,
    ) -> Result<SourceEdges, Error> {
        let own = self.moved_mapping(channel, self.stored_mapping(channel)?);
        let to = map.axis_saturating(span.end);
        let on_axis = map.axis_saturating(span.start)..to;
        if !own.shares_ticks() || (own.m(), own.origin()) != (map.m(), map.origin()) {
            return self.source_edges(channel, on_axis, cancel);
        }
        let mut e = self.source_edges(channel, on_axis.start..to.saturating_add(1), cancel)?;
        let source = |t: i64| t.saturating_add(map.offset()).saturating_sub(own.offset());
        let (from, to) = (source(span.start), source(span.end));
        // Two of the source's ticks at most share an axis tick, so only an edge, or a gap's end, on
        // the one before the span's first is read with it. The level read has the gap's already.
        let before = e.ticks.partition_point(|&t| t < from);
        e.level ^= before % 2 == 1;
        e.ticks.truncate(e.ticks.partition_point(|&t| t < to));
        e.ticks.drain(..before.min(e.ticks.len()));
        e.gap_ends.retain(|g| (from..to).contains(&g.0));
        Ok(e)
    }

    /// `edges` read unmoved, with each edge's source tick where the channel's mapping `wants` them.
    pub(crate) fn edges_at(
        &self,
        channel: usize,
        from: i64,
        to: i64,
        cancel: &AtomicBool,
        wants: impl Fn(&Mapping) -> bool,
    ) -> Result<Sourced, Error> {
        let r = Reading::new(cancel);
        let (place, blocks) = both(
            self.place_over(&r, channel, from..to.max(from.saturating_add(1))),
            self.edge_blocks(&r, channel, from, to),
        )?;
        self.edges_of(&r, channel, &place, &blocks, from, to, wants)
    }

    /// How many edges digital channel `channel` has in [from, to), within the recording. A
    /// finished file's are counted from its index, its page numbers and block words, with only
    /// the blocks holding `from` and `to` decoded; a live recording's edges are read.
    pub fn edge_count(
        &self,
        channel: usize,
        from: i64,
        to: i64,
        cancel: &AtomicBool,
    ) -> Result<u64, Error> {
        let r = Reading::new(cancel);
        match self.places.get(channel) {
            Some(Place::Digital { .. }) => {}
            Some(Place::Unavailable(why)) => {
                return Err(Error::Unavailable {
                    channel,
                    why: why.clone(),
                });
            }
            _ => return Err(Error::NoChannel(channel)),
        }
        let (span, _) = self.back(channel, from..to);
        self.edges_between(&r, channel, span.start, span.end)
    }

    /// `edge_count` of digital channel `channel`, within `r`.
    pub(crate) fn edges_between(
        &self,
        r: &Reading,
        channel: usize,
        from: i64,
        to: i64,
    ) -> Result<u64, Error> {
        self.untrimmed(channel)?;
        let (from, to) = (from.max(0), to.min(self.length));
        if to <= from {
            return Ok(0);
        }
        if self.finished().is_none() {
            let place = self.place_over(r, channel, from..to)?;
            return Ok(self.edges_in(r, channel, &place, from, to)?.1.len() as u64);
        }
        let (before, up_to) = both(
            self.edges_before(r, channel, from),
            self.edges_before(r, channel, to),
        )?;
        Ok(up_to - before)
    }

    /// How many edges digital channel `channel` has in all, from a finished file's header, with
    /// nothing read; None while live, and for a channel the header counts none for. A trimmed
    /// channel's are those it keeps, which the blocks its kept span starts and ends in give the
    /// first time; None where they don't read.
    pub fn edge_total(&self, channel: usize) -> Option<u64> {
        if let Some(cut) = self.cut(channel) {
            return DigitalCursor::kept_edges(self, channel, cut).ok();
        }
        match &self.finished()?.footer().header.channels.get(channel)?.data {
            HeaderKind::Digital { edges, .. } => Some(*edges),
            _ => None,
        }
    }

    /// How many of finished digital channel `c`'s edges lie before tick `t`.
    pub(crate) fn edges_before(&self, r: &Reading, c: usize, t: i64) -> Result<u64, Error> {
        if t <= 0 {
            return Ok(0);
        }
        let f = self.finished().ok_or(Error::NoChannel(c))?;
        let all = match f.footer().header.channels.get(c).map(|ch| &ch.data) {
            Some(HeaderKind::Digital { edges, .. }) => *edges,
            _ => return Err(Error::NoChannel(c)),
        };
        if t >= self.length || all == 0 {
            return Ok(all);
        }
        let covering = self.blocks_covering(r, c, t, t + 1)?;
        let Some(at) = covering.first() else {
            return Err(
                DecodeError::Corrupt(format!("channel {c}: no block holds tick {t}")).into(),
            );
        };
        // A finished file's blocks are all in it.
        #[cfg(feature = "live")]
        let BlockFrom::Frame(b) = at.from else {
            return Err(Error::NoChannel(c));
        };
        #[cfg(not(feature = "live"))]
        let BlockFrom::Frame(b) = at.from;
        if b.start == t {
            return Ok(b.first_index);
        }
        let block = self.block(r, c, at)?;
        let BlockChannel::Digital { edges, .. } = &block.data else {
            return Err(Error::NoChannel(c));
        };
        Ok(b.first_index + edges.partition_point(|&e| e < t) as u64)
    }

    /// `edges`, `place` the channel's, exact over [from, to).
    pub(crate) fn edges_in(
        &self,
        r: &Reading,
        channel: usize,
        place: &Place,
        from: i64,
        to: i64,
    ) -> Result<(bool, Vec<i64>), Error> {
        let blocks = self.edge_blocks(r, channel, from, to)?;
        let (level, ticks, _) = self.edges_of(r, channel, place, &blocks, from, to, |_| false)?;
        Ok((level, ticks))
    }

    /// `edges_in`, with each edge's source tick where two of those can share an axis tick.
    pub(crate) fn edges_sourced(
        &self,
        r: &Reading,
        channel: usize,
        place: &Place,
        from: i64,
        to: i64,
    ) -> Result<Sourced, Error> {
        let blocks = self.edge_blocks(r, channel, from, to)?;
        let shares = Mapping::shares_ticks;
        self.edges_of(r, channel, place, &blocks, from, to, shares)
    }

    /// `from` held within the recording: its last tick for one past it.
    fn first_within(&self, from: i64) -> i64 {
        from.clamp(0, self.length.max(1) - 1)
    }

    /// The blocks `edges_of` reads over [from, to): the one that holds `from` at the least.
    fn edge_blocks(
        &self,
        r: &Reading,
        channel: usize,
        from: i64,
        to: i64,
    ) -> Result<Vec<BlockAt>, Error> {
        let from = self.first_within(from);
        self.blocks_covering(r, channel, from, to.min(self.length).max(from + 1))
    }

    /// `edges_in`, from the blocks `edge_blocks` gives, with each edge's source tick where the
    /// channel's mapping `wants` them.
    #[expect(
        clippy::too_many_arguments,
        reason = "a channel's span, its place and blocks, and what it wants of them"
    )]
    fn edges_of(
        &self,
        r: &Reading,
        channel: usize,
        place: &Place,
        blocks: &[BlockAt],
        from: i64,
        to: i64,
        wants: impl Fn(&Mapping) -> bool,
    ) -> Result<Sourced, Error> {
        let Place::Digital {
            gaps,
            leading,
            initial,
            map,
            ..
        } = place
        else {
            return Err(Error::NoChannel(channel));
        };
        let (from, to) = (self.first_within(from), to.min(self.length));
        let mut level = *initial;
        let mut out = Vec::new();
        let mut source = wants(map).then(Vec::new);
        let mut lacking = NotHere::default();
        for (k, at) in blocks.iter().enumerate() {
            let Some(block) = lacking.take(self.block(r, channel, at))? else {
                continue;
            };
            let BlockChannel::Digital {
                initial,
                edges,
                source: stored,
            } = &block.data
            else {
                return Err(Error::NoChannel(channel));
            };
            let lo = edges.partition_point(|&t| t < from);
            if k == 0 {
                level = level_at(
                    block.start,
                    *initial,
                    edges,
                    lo,
                    from,
                    gaps,
                    leading.as_ref(),
                );
            }
            let hi = lo + edges[lo..].partition_point(|&t| t < to);
            out.extend_from_slice(&edges[lo..hi]);
            if let Some(source) = &mut source {
                source.extend_from_slice(&stored.as_ref().unwrap_or(edges)[lo..hi]);
            }
        }
        lacking.done()?;
        Ok((level, out, source))
    }

    /// Analog or derived channel `channel`'s sample values, samples `i0..i1`, as far as the
    /// blocks that hold them decode; `place` the channel's, exact over them.
    pub(crate) fn values(
        &self,
        r: &Reading,
        channel: usize,
        place: &Place,
        i0: u64,
        i1: u64,
    ) -> Result<Vec<f64>, Error> {
        let Place::Analog { rule, .. } = place else {
            return Err(Error::NoChannel(channel));
        };
        let rule = *rule;
        self.gathered(r, channel, place, i0..i1, f64::NAN, |out, values, range| {
            fill(out, values, range, rule);
        })
    }

    /// Samples `range` of analog or derived channel `channel`, each stretch of them as it is stored
    /// put in its place by `put`, and `none` for one the blocks skip; `place` the channel's, exact
    /// over them.
    pub(crate) fn gathered<T: Copy>(
        &self,
        r: &Reading,
        channel: usize,
        place: &Place,
        range: Range<u64>,
        none: T,
        mut put: impl FnMut(&mut [T], &Values, Range<usize>),
    ) -> Result<Vec<T>, Error> {
        // The count is the header's, which a block that does not decode can't back: with the first
        // block here it costs at most 128 MB before the blocks refuse it, and past that the values
        // grow with what the blocks give. A view's samples are fewer than that by far.
        let n = range.end.saturating_sub(range.start);
        let room = if n <= SAMPLES_UP_FRONT { n as usize } else { 0 };
        let mut out = Vec::new();
        self.each_stored(
            r,
            channel,
            place,
            range.start,
            range.end,
            |first, values, of| {
                // Stretches come in index order.
                let at = (first - range.start) as usize;
                if out.len() < at + of.len() {
                    out.resize(room.max(at + of.len()), none);
                }
                put(&mut out[at..], values, of);
                Ok(())
            },
        )?;
        if out.is_empty() {
            out.resize(room, none);
        }
        Ok(out)
    }

    /// Calls `f` with each of samples `i0..i1` of analog or derived channel `channel`: its index,
    /// its value, and its code where the channel stores integer codes. Stops at `f`'s first
    /// error. Blocks come through the cache, and cancel is checked between them.
    pub fn each_sample(
        &self,
        channel: usize,
        i0: u64,
        i1: u64,
        cancel: &AtomicBool,
        f: impl FnMut(u64, f64, Option<i128>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let place = self.place(channel)?;
        self.each_sample_in(&Reading::new(cancel), channel, place, i0, i1, f)
    }

    /// `each_sample`, `place` the channel's, exact over samples `i0..i1`.
    pub(crate) fn each_sample_in(
        &self,
        r: &Reading,
        channel: usize,
        place: &Place,
        i0: u64,
        i1: u64,
        mut f: impl FnMut(u64, f64, Option<i128>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let Place::Analog { rule, .. } = place else {
            return Err(Error::NoChannel(channel));
        };
        let rule = *rule;
        self.each_stored(r, channel, place, i0, i1, |first, values, range| {
            each_value(values, range, first, rule, &mut f)
        })
    }

    /// Calls `f` with each stretch of samples `i0..i1` of analog or derived channel `channel` as
    /// it is stored, in index order: the index of its first sample, the samples that hold it, and
    /// where in them it lies. A stored channel's stretches are its blocks' samples, not copied.
    fn each_stored(
        &self,
        r: &Reading,
        channel: usize,
        place: &Place,
        i0: u64,
        i1: u64,
        mut f: impl FnMut(u64, &Values, Range<usize>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let Place::Analog { count, .. } = place else {
            return Err(Error::NoChannel(channel));
        };
        let i1 = i1.min(*count);
        if i1 <= i0 {
            return Ok(());
        }
        let stored = self.places.len() - self.products.len();
        if channel < stored {
            let runs = place.runs().ok_or(Error::NoChannel(channel))?;
            let (from, to) = (runs.tick(i0), runs.tick(i1 - 1) + 1);
            let mut lacking = NotHere::default();
            for at in self.blocks_covering(r, channel, from, to)? {
                let Some(block) = lacking.take(self.block(r, channel, &at))? else {
                    continue;
                };
                let BlockChannel::Analog {
                    first_index,
                    values,
                } = &block.data
                else {
                    return Err(Error::NoChannel(channel));
                };
                let lo = i0.max(*first_index);
                let hi = i1.min(first_index + values.len() as u64);
                // Nothing past a block that isn't here, whose samples come first.
                if hi > lo && lacking.none() {
                    f(
                        lo,
                        values,
                        (lo - first_index) as usize..(hi - first_index) as usize,
                    )?;
                }
            }
            return lacking.done();
        }
        let values = {
            // A derived channel's samples are its operands' at the same indices, which share its
            // breaks: their places over the samples' ticks.
            let (a, b, product) = self.product(channel - stored)?;
            let runs = place.runs().ok_or(Error::NoChannel(channel))?;
            let ticks = runs.tick(i0)..runs.tick(i1 - 1).saturating_add(1);
            let (pa, pb) = both(
                self.place_over(r, a, ticks.clone()),
                self.place_over(r, b, ticks),
            )?;
            let (va, vb) = both(
                self.stored_values(r, a, &pa, i0, i1),
                self.stored_values(r, b, &pb, i0, i1),
            )?;
            samples::product_values(product, va.as_batch(), vb.as_batch()).map_err(|what| {
                DecodeError::Corrupt(format!(
                    "derived channel {}: {what}",
                    self.channels[channel].name
                ))
            })?
        };
        f(i0, &values, 0..values.len())
    }

    /// Channel `c`'s coarsest level whose buckets are no wider than `ticks`, of those with any
    /// bucket.
    pub(crate) fn level_for(&self, c: usize, ticks: f64) -> Option<usize> {
        self.levels
            .get(c)?
            .iter()
            .rposition(|l| ((1u64 << l.shift) as f64) <= ticks && l.covered > 0)
    }

    /// Channel `c`'s level `level`'s buckets that hold any of `k0..k1`, from each place that
    /// holds them, in order: each with the level's index of its first bucket.
    pub(crate) fn pieces(
        &self,
        r: &Reading,
        c: usize,
        level: usize,
        k0: u64,
        k1: u64,
    ) -> Result<Vec<(u64, Piece<'_>)>, Error> {
        let l = &self.levels[c][level];
        let k1 = k1.min(l.covered);
        let mut out = Vec::new();
        if k1 <= k0 {
            return Ok(out);
        }
        // A run's block stands for each of its `n` blocks: those that hold any of `k0..k1`.
        let push = |block: Arc<OverviewBlock>, out: &mut Vec<(u64, Piece<'_>)>| {
            let (first, n) = (block.first, u64::from(block.n));
            let a = k0.saturating_sub(first) / BLOCK_BUCKETS;
            let z = (k1.saturating_sub(first)).div_ceil(BLOCK_BUCKETS).min(n);
            for j in a..z {
                out.push((first + j * BLOCK_BUCKETS, Piece::Block(Arc::clone(&block))));
            }
        };
        let (b0, b1) = (k0 / BLOCK_BUCKETS, (k1 - 1) / BLOCK_BUCKETS);
        for part in &l.parts {
            match (*part, &self.store) {
                (Part::Strip, Store::Finished(f)) => {
                    out.push((0, Piece::Borrowed(self.strip(f, c)?)));
                }
                (Part::Blocks(li), Store::Finished(f)) => {
                    let mut lacking = NotHere::default();
                    for row in self.rows_covering(r, f, c, li, b0, b1 + 1)? {
                        let block = self.overview_block(r, &row, |frame| {
                            let inflate = |f: &[u8], len| self.inflate(f, len);
                            Ok(f.footer()
                                .decode_overview_with(c, li, &row, frame, inflate)?)
                        });
                        if let Some(block) = lacking.take(block)? {
                            push(block, &mut out);
                        }
                    }
                    lacking.done()?;
                }
                #[cfg(feature = "live")]
                (Part::LiveBlocks(li), Store::Live(live)) => {
                    let rows = &live.rows[c][li];
                    let first = rows.partition_point(|r| r.k + u64::from(r.row.n) <= b0);
                    let last = rows.partition_point(|r| r.k <= b1).max(first);
                    for row in &rows[first..last] {
                        let block = self.overview_block(r, row, |frame| {
                            Ok(live.snapshot.decode_overview(c, li, row, frame)?)
                        })?;
                        push(block, &mut out);
                    }
                    for block in &live.unwritten_overview[c][li] {
                        let end = block.first + u64::from(block.n) * BLOCK_BUCKETS;
                        if block.first < k1 && end > k0 {
                            push(Arc::clone(block), &mut out);
                        }
                    }
                }
                #[cfg(feature = "live")]
                (Part::Held(li), Store::Live(live)) => {
                    let ladder = live
                        .snapshot
                        .overview(c)
                        .expect("an overview for every channel");
                    let held = &ladder.levels[li].held;
                    let mut first = held.first;
                    for chunk in &held.chunks {
                        if first < k1 && first + chunk.buckets > k0 {
                            out.push((first, Piece::Shared(Arc::clone(chunk))));
                        }
                        first += chunk.buckets;
                    }
                }
                #[allow(unreachable_patterns)]
                _ => unreachable!("a level's parts follow its store"),
            }
        }
        Ok(out)
    }

    fn overview_block(
        &self,
        r: &Reading,
        row: &LevelRef,
        decode: impl FnOnce(&[u8]) -> Result<OverviewBlock, Error>,
    ) -> Result<Arc<OverviewBlock>, Error> {
        check(r.cancel)?;
        let (offset, length) = (row.row.offset, row.row.length);
        let entry = r.get_or_make(&self.cache, Key::Overview(offset), || {
            let _span = tracing::debug_span!("decode overview block", offset, length).entered();
            let frame = read(&*self.bytes, offset, length as usize)?;
            let block = decode(&frame)?;
            let size = format_size(&block.level);
            Ok::<_, Error>((Entry::Overview(Arc::new(block)), size))
        })?;
        match entry {
            Entry::Overview(b) => Ok(b),
            _ => Err(misplaced("an overview block")),
        }
    }

    /// Analog or derived channel `channel`'s buckets `k0..k1` of level `level`, as values.
    /// Buckets past what the level holds read as empty.
    pub(crate) fn analog_buckets(
        &self,
        r: &Reading,
        channel: usize,
        level: usize,
        k0: u64,
        k1: u64,
    ) -> Result<AnalogBuckets, Error> {
        self.untrimmed(channel)?;
        // The rule alone, which a place holds whether or not its list is read.
        let Some(Place::Analog { rule, .. }) = self.places.get(channel) else {
            return Err(Error::NoChannel(channel));
        };
        let n = k1.saturating_sub(k0) as usize;
        let mut out = AnalogBuckets {
            min: vec![f64::INFINITY; n],
            max: vec![f64::NEG_INFINITY; n],
            sums: rule.exact().map(|_| vec![0; n]),
        };
        for (first, piece) in self.pieces(r, channel, level, k0, k1)? {
            let level = piece.level();
            let Some(a) = level.data.analog() else {
                return Err(Error::NoChannel(channel));
            };
            let from = k0.max(first);
            let to = k1.min(first + level.buckets);
            for k in from..to {
                let (i, o) = ((k - first) as usize, (k - k0) as usize);
                let (lo, hi, sum) = bucket(a, i, *rule);
                out.min[o] = lo;
                out.max[o] = hi;
                if let (Some(sums), Some(sum)) = (&mut out.sums, sum) {
                    sums[o] = sum;
                }
            }
        }
        Ok(out)
    }

    /// Digital channel `channel`'s buckets `k0..k1` of level `level`: each one's density and duty.
    /// Buckets past what the level holds read as quiet and outside the kept span.
    pub(crate) fn digital_buckets(
        &self,
        r: &Reading,
        channel: usize,
        level: usize,
        k0: u64,
        k1: u64,
    ) -> Result<(Vec<u8>, Vec<u8>), Error> {
        self.untrimmed(channel)?;
        let Some(Place::Digital { .. }) = self.places.get(channel) else {
            return Err(Error::NoChannel(channel));
        };
        let n = k1.saturating_sub(k0) as usize;
        let (mut density, mut duty) = (vec![0; n], vec![DigitalBucket::OUTSIDE; n]);
        for (first, piece) in self.pieces(r, channel, level, k0, k1)? {
            let level = piece.level();
            let c = &level.data;
            if !matches!(c, ChannelOverview::Digital { .. }) {
                return Err(Error::NoChannel(channel));
            }
            for k in k0.max(first)..k1.min(first + level.buckets) {
                let b = c.digital(k - first).expect("digital");
                density[(k - k0) as usize] = b.density;
                duty[(k - k0) as usize] = b.duty;
            }
        }
        Ok((density, duty))
    }

    /// The index of the first sample at or after `tick` of analog or derived channel `channel`.
    pub fn index_at(&self, channel: usize, tick: i64) -> Result<u64, Error> {
        let tick = tick.saturating_sub(self.shift(channel));
        let r = Reading::new(&NEVER);
        let place = self.place_over(&r, channel, tick..tick.saturating_add(1))?;
        index_in(channel, &place, tick)
    }
}

/// A cancel flag nothing raises.
pub(crate) static NEVER: AtomicBool = AtomicBool::new(false);

/// A digital channel's level at `from`, from the first block a read from `from` takes: the block
/// starts at `start` at level `initial` with `edges`, of which `lo` is the first at or past
/// `from`. `gaps` and `leading` are the channel's place's.
pub(crate) fn level_at(
    start: i64,
    initial: bool,
    edges: &[i64],
    lo: usize,
    from: i64,
    gaps: &[Gap],
    leading: Option<&Gap>,
) -> bool {
    // A block's level bit carries the level from before a gap until the gap's end, which sets
    // it: the last gap ending in the block, at or before `from`. A gap ending at the block's start
    // is in the block. The gap from tick 0 comes before the others.
    let last_ended = match gaps.partition_point(|g| g.to <= from) {
        0 => leading.filter(|g| g.to <= from),
        n => Some(&gaps[n - 1]),
    };
    match last_ended.filter(|g| start <= g.to) {
        Some(g) => {
            let after = edges.partition_point(|&t| t < g.to);
            g.level ^ ((lo - after) % 2 == 1)
        }
        None => initial ^ (lo % 2 == 1),
    }
}

/// The index of the first sample at or after `tick` of analog or derived channel `channel`,
/// `place` its place, exact at `tick`.
pub(crate) fn index_in(channel: usize, place: &Place, tick: i64) -> Result<u64, Error> {
    let runs = place.runs().ok_or(Error::NoChannel(channel))?;
    Ok(index_at_or_after(&runs, tick as f64))
}

/// Bucket `i`'s smallest and largest value and its codes' sum. A code's value through a negative
/// scale turns the order over, so its largest code gives the smallest value.
fn bucket(a: &AnalogOverview, i: usize, rule: Rule) -> (f64, f64, Option<i128>) {
    use escapement_tickwave_format::model::Sample;
    let codes = |lo: Sample, hi: Sample, empty: bool, sum: i128| {
        if empty {
            return (f64::INFINITY, f64::NEG_INFINITY, Some(0));
        }
        let (a, b) = (rule.value(lo), rule.value(hi));
        (a.min(b), a.max(b), Some(sum))
    };
    match a {
        AnalogOverview::F32(c) => {
            let b = c.bucket(i);
            (f64::from(b.min), f64::from(b.max), None)
        }
        AnalogOverview::F64(c) => {
            let b = c.bucket(i);
            (b.min, b.max, None)
        }
        AnalogOverview::U64(c) => {
            let b = c.bucket(i);
            codes(Sample::U64(b.min), Sample::U64(b.max), b.min > b.max, b.sum)
        }
        AnalogOverview::I64(c) => {
            let b = c.bucket(i);
            codes(Sample::I64(b.min), Sample::I64(b.max), b.min > b.max, b.sum)
        }
    }
}

/// About the bytes a decoded overview level holds.
fn format_size(level: &Level) -> usize {
    64 + match &level.data {
        ChannelOverview::Digital { density, duty } => density.len() + duty.len(),
        ChannelOverview::Analog(a) => {
            a.len()
                * match a {
                    AnalogOverview::F32(_) => 16,
                    AnalogOverview::F64(_) => 24,
                    AnalogOverview::U64(_) | AnalogOverview::I64(_) => 32,
                }
        }
    }
}

/// An empty list of samples stored as `like`'s are.
fn empty_like(like: &Values) -> Values {
    match like {
        Values::F32(_) => Values::F32(Vec::new()),
        Values::F64(_) => Values::F64(Vec::new()),
        Values::U64(_) => Values::U64(Vec::new()),
        Values::I64(_) => Values::I64(Vec::new()),
    }
}

/// `values[range]` under `rule` into `out`, as many as both hold. One match on how the samples are
/// stored, rather than one a sample, and a loop the compiler can vectorise.
fn fill(out: &mut [f64], values: &Values, range: Range<usize>, rule: Rule) {
    match values {
        Values::F32(v) => {
            for (o, &x) in out.iter_mut().zip(&v[range]) {
                *o = rule.value(Sample::F32(x));
            }
        }
        Values::F64(v) => {
            for (o, &x) in out.iter_mut().zip(&v[range]) {
                *o = rule.value(Sample::F64(x));
            }
        }
        Values::U64(v) => {
            for (o, &x) in out.iter_mut().zip(&v[range]) {
                *o = rule.value(Sample::U64(x));
            }
        }
        Values::I64(v) => {
            for (o, &x) in out.iter_mut().zip(&v[range]) {
                *o = rule.value(Sample::I64(x));
            }
        }
    }
}

/// Calls `f` with each of `values[range]`, the first sample `first`: its index, its value under
/// `rule`, and its code where it is an integer. One match on how the samples are stored, rather
/// than one a sample.
fn each_value(
    values: &Values,
    range: Range<usize>,
    first: u64,
    rule: Rule,
    mut f: impl FnMut(u64, f64, Option<i128>) -> Result<(), Error>,
) -> Result<(), Error> {
    match values {
        Values::F32(v) => (first..)
            .zip(&v[range])
            .try_for_each(|(i, &x)| f(i, rule.value(Sample::F32(x)), None)),
        Values::F64(v) => (first..)
            .zip(&v[range])
            .try_for_each(|(i, &x)| f(i, rule.value(Sample::F64(x)), None)),
        Values::U64(v) => (first..)
            .zip(&v[range])
            .try_for_each(|(i, &x)| f(i, rule.value(Sample::U64(x)), Some(i128::from(x)))),
        Values::I64(v) => (first..)
            .zip(&v[range])
            .try_for_each(|(i, &x)| f(i, rule.value(Sample::I64(x)), Some(i128::from(x)))),
    }
}
