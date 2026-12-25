//! The in-order reader: a file's bytes in, from its start, and what they hold out, record by
//! record. It does no I/O. It needs no footer, so it reads a file cut off at any byte, or one a
//! recorder is still writing, up to its last whole record. It follows every table as the writer
//! built it, so each page and directory must be the one the records before it give, and the
//! footer's top index the one they all give.

use std::collections::{HashMap, VecDeque};

use crate::decode::{
    BlockChannel, Footer, Section, check_break, check_declaration, decode_section, edge_in_gap,
    level_after, lost_before_start, placed,
};
use crate::error::{DecodeError, corrupt};
use crate::header::{
    BlockRow, ChannelKind, Declaration, DeclaredKind, INLINE_LIST, JSON_SAFE, MAJOR, OverviewRow,
    PREAMBLE_LEN, Preamble, TRAILER_LEN, Trailer,
};
use crate::index::{Due, PageHead, Row, Table, TableWriter};
use crate::inflate::{MAX_DECODED, inflate_limited};
use crate::mapping::Mapping;
use crate::model::{Break, Gap, Grid};
use crate::overview;
use crate::parts::{Part, PartRow, placed_span};
use crate::record::{
    self, BlockHead, Kind, MAX_BUNDLE, MAX_GENERATORS, MAX_PART, Next, OverviewHead,
};

/// One block, decoded, and where its frame sits in the file.
#[derive(Debug, PartialEq)]
pub struct ReadBlock {
    pub head: BlockHead,
    /// Where the block's zstd frame starts in the file, and its length.
    pub frame_offset: u64,
    pub frame_len: u32,
    pub data: BlockChannel,
}

#[derive(Debug)]
pub enum Event {
    Declaration(Box<Declaration>),
    Block(ReadBlock),
    /// A block of a channel this version can't read (FORMAT.md, "Unavailable channels"): placed
    /// in its channel's order, not decoded.
    UnreadBlock(BlockHead),
    /// An overview block of an overview channel this version can't read, in a record longer than
    /// an overview block of this version: placed in its level's order, its frame not held.
    UnreadOverviewBlock(OverviewHead),
    Gap {
        channel: usize,
        gap: Gap,
    },
    /// Sample `run.index` of analog channel `channel` starts a run at `run.tick`, after
    /// `run.lost` samples the instrument lost.
    Run {
        channel: usize,
        run: Break,
    },
    /// Every item before `tick` is in a block record before this one.
    KnownThrough {
        tick: i64,
    },
    /// An overview block's frame, not decoded: its size follows from the length, which the
    /// footer gives.
    OverviewBlock {
        head: OverviewHead,
        frame_offset: u64,
        frame: Vec<u8>,
    },
    /// An index or list page, which the reader has checked against the records before it: its
    /// head and its record's length.
    Page {
        head: PageHead,
        len: u32,
    },
    Annotation(record::Annotation),
    /// An annotation part and its row. `covers` counts its generator's annotation records it
    /// covers, those since the generator's previous part, which the reader has held it to; 0
    /// for a part that stands alone.
    Part {
        part: Part,
        row: PartRow,
        covers: u64,
    },
    /// The annotation bundle record's payload (`decode::parse_bundle` reads it).
    Bundle(Vec<u8>),
    /// The footer, which the trailer has been checked against.
    Footer(Box<Footer>),
    /// A record a later minor version added, skipped.
    Skipped {
        kind: u8,
    },
}

/// How a file read in order ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Ending {
    /// The footer and the trailer were read.
    Complete,
    /// Every record before byte `at` is whole; what follows is cut off, or does not check.
    CutOff { at: u64 },
}

enum Phase {
    Preamble,
    Records,
    /// Inside a record longer than the reader holds: its bytes are hashed as they come, and `left`
    /// of them are still to come, its check included.
    Skipping {
        kind: u8,
        hasher: Box<blake3::Hasher>,
        left: u64,
        check: Vec<u8>,
        start: u64,
        gives: Gives,
    },
    /// The footer was read; the trailer follows. The footer record started at `footer_at`.
    Trailer {
        footer_at: u64,
        footer: Box<Footer>,
    },
    Done,
    /// Stopped at a record that is not whole.
    Stopped,
}

/// What a record the reader doesn't hold gives, once it is whole and its check matches.
enum Gives {
    /// A later minor version's record, skipped.
    Skipped,
    /// A block or overview block record of a channel this version can't read, longer than its
    /// kind's records of this version: the payload's head, which places it.
    Unread(Vec<u8>),
    /// A refusal: the reader needs its payload, of this many bytes. One that isn't whole is
    /// where the file was cut off, whatever length it claims, as what follows a crash can be any
    /// bytes.
    Refused(u64),
}

/// The most entries of `table` that can come behind a page due (FORMAT.md, "Index" and
/// "Limits"). A writer writes a page right after the record of its last entry, but a block's gaps
/// and breaks join their list together when it closes: at most the gaps a writer holds waiting,
/// and a break for each sample a block holds.
fn waiting(table: Table) -> usize {
    match table {
        Table::Gaps => record::MAX_WAITING_GAP_COUNT,
        Table::Breaks => record::MAX_BLOCK,
        Table::Blocks | Table::Level(_) | Table::Parts => 0,
    }
}

/// A table followed through a file in order: the writer's state, and the page record due next,
/// which must come before another entry does. The reader holds a file's entries and pages to it
/// (`admit`, `page`, `top`); repair follows those of the records that stand and writes the rest.
pub(crate) struct Follow<R: Row> {
    channel: u32,
    pub(crate) table: TableWriter<R>,
    pub(crate) due: Option<Due>,
    /// Entries behind the page due: a block's gaps or breaks, listed after it, can fill a page
    /// partway, and the rest follow the page.
    backlog: VecDeque<R>,
    /// The most entries that can wait behind a page due.
    waiting: usize,
    /// Its last pages have begun: no entry comes after.
    finishing: bool,
    /// The table of a channel of a kind this version doesn't know, whose entries it can't weigh:
    /// its pages are held to their layout, and only what a page's entry in a directory or the top
    /// index counts goes unchecked (FORMAT.md, "Unavailable channels").
    unweighed: bool,
}

impl<R: Row> Follow<R> {
    pub(crate) fn new(channel: u32, table: Table, digital: bool) -> Self {
        Self {
            channel,
            table: TableWriter::new(channel, table, digital),
            due: None,
            backlog: VecDeque::new(),
            waiting: waiting(table),
            finishing: false,
            unweighed: false,
        }
    }

    /// `new`, for a table whose entries this version can't weigh.
    fn unweighed(channel: u32, table: Table) -> Self {
        Self {
            unweighed: true,
            ..Self::new(channel, table, false)
        }
    }

    /// The next entry of a file, which waits behind a page due. Past what a writer lists behind
    /// one, or after the last pages have begun, it is refused.
    fn admit(&mut self, row: R) -> Result<(), DecodeError> {
        if self.finishing || (self.due.is_some() && self.backlog.len() >= self.waiting) {
            return Err(corrupt(format!(
                "channel {}'s {}: an entry comes where a page is due",
                self.channel(),
                crate::index::table_name(self.table.table())
            )));
        }
        self.push(row);
        Ok(())
    }

    /// The next entry, behind the page due where one is, with no limit: repair takes the entries
    /// a reader has admitted.
    pub(crate) fn push(&mut self, row: R) {
        if self.due.is_some() {
            self.backlog.push_back(row);
        } else {
            self.due = self.table.push(row);
        }
    }

    /// The entries behind a page once it is placed, until the next page falls due.
    pub(crate) fn drain(&mut self) {
        while self.due.is_none()
            && let Some(row) = self.backlog.pop_front()
        {
            self.due = self.table.push(row);
        }
    }

    fn channel(&self) -> u32 {
        self.channel
    }

    /// The page record `record`, at `at`, of this table: the one due, or the next of its last
    /// pages.
    fn page(&mut self, record: &[u8], at: u64, inline: u64) -> Result<(), DecodeError> {
        let due = match self.due.take() {
            Some(due) => due,
            None => {
                let due = self
                    .table
                    .finish_next(inline)
                    .ok_or_else(|| corrupt("a page record that no table's entries give"))?;
                self.finishing = true;
                due
            }
        };
        if due.record != record && !(self.unweighed && same_but_counts(&due.record, record)) {
            return Err(corrupt(format!(
                "a page of channel {}'s {} differs from the one the records before it give",
                self.channel,
                crate::index::table_name(self.table.table())
            )));
        }
        self.due = self.table.placed(&due, at);
        self.drain();
        Ok(())
    }

    /// The table's top index entry once every page is read: a list of `inline` entries or fewer
    /// has none.
    fn top(&mut self, inline: u64) -> Result<Option<(u8, Vec<crate::index::Entry>)>, DecodeError> {
        if self.due.is_some() || !self.backlog.is_empty() {
            return Err(corrupt("a page is due before the footer"));
        }
        if !self.finishing {
            self.finishing = true;
            if self.table.finish_next(inline).is_some() {
                return Err(corrupt("a table's last page is missing before the footer"));
            }
        } else if self.table.finish_next(inline).is_some() {
            return Err(corrupt(
                "a table's last directory is missing before the footer",
            ));
        }
        Ok(self.table.top())
    }
}

enum Channel {
    Digital {
        /// The level at the next block's start, as far as the blocks read so far say.
        level: bool,
        /// The last edge's source tick, or the channel's start before the first.
        last_edge: i64,
        edges: u64,
        gaps: Vec<Gap>,
        /// Gaps whose `to` no block has passed yet, each with its `to` on the axis.
        pending: VecDeque<(Gap, i64)>,
        map: Mapping,
        /// The channel's start, in its source's ticks.
        start: i64,
        list: Follow<Gap>,
    },
    Analog {
        next_index: u64,
        runs: Vec<Break>,
        coding: crate::header::AnalogCoding,
        grid: Grid,
        map: Mapping,
        list: Follow<Break>,
    },
    /// Of a kind this version doesn't know: its blocks are placed and not read, and it has no
    /// gap or run.
    Other,
}

/// A source tick's place on the axis, where both lie in `0..2^53`.
fn on_axis(map: &Mapping, k: i64) -> Option<i64> {
    let safe = 0..JSON_SAFE as i64;
    map.axis(k)
        .filter(|t| safe.contains(t) && safe.contains(&k))
}

/// A sample's place, in `1/d` ticks of `grid`, on the axis, where its whole tick and the axis
/// tick lie in `0..2^53`.
fn place_on_axis(map: &Mapping, grid: Grid, units: i128) -> Option<i64> {
    let safe = 0..JSON_SAFE as i64;
    map.axis_place(units, grid.d())
        .filter(|t| safe.contains(t) && safe.contains(&grid.floor(units)))
}

/// A generator's annotation records since its previous part, which its next part covers: their
/// lines' bytes hashed as they come, not held.
#[derive(Default)]
struct Covering {
    hasher: blake3::Hasher,
    bytes: u64,
    records: u64,
}

/// One overview channel's levels as the reader follows them: by shift, the next block's `k` and
/// the level's table.
struct Levels {
    finest: u8,
    /// What its buckets hold, and the stored channels it is of, one or a derived channel's two;
    /// None where this version can't read it.
    of: Option<(overview::Column, [usize; 2])>,
    by_shift: HashMap<u8, (u64, Follow<OverviewRow>)>,
}

pub struct Reader {
    max: usize,
    /// The preamble's versions, which the trailer repeats.
    preamble: Option<Preamble>,
    /// The latest end of any block record read: no known-through record comes before it.
    blocks_end: i64,
    /// Each channel's partners: the other operand of each derived channel this version computes
    /// over it, which shares its runs.
    partners: Vec<Vec<usize>>,
    /// Whether each channel is available to this version, whose blocks it decodes.
    available: Vec<bool>,
    buf: Vec<u8>,
    /// Where `buf[0]` sits in the file.
    at: u64,
    /// How far into `buf` the reader has read.
    pos: usize,
    phase: Phase,
    declaration: Option<Declaration>,
    channels: Vec<Channel>,
    /// Each channel's next block's start, its blocks so far and its index.
    next_start: Vec<i64>,
    blocks: Vec<Follow<BlockRow>>,
    levels: Vec<Levels>,
    /// The latest known-through record's tick.
    known: Option<i64>,
    /// The annotation bundle record's place, once read.
    bundle: Option<(u64, u32)>,
    /// Each generator met, in a record or a part, and its records since its last part.
    generators: HashMap<String, Covering>,
    /// The generators of the parts read.
    part_sources: std::collections::BTreeSet<String>,
    parts: Follow<PartRow>,
    /// Where the record the last event came from starts.
    record_at: u64,
    /// Where a skipped record whose check didn't match starts: the file is cut off there.
    cut_at: Option<u64>,
    /// Bytes fed past the trailer.
    after_end: bool,
}

impl Default for Reader {
    fn default() -> Self {
        Self::new(MAX_DECODED)
    }
}

impl Reader {
    /// A reader that holds at most `max` bytes of one record, and decodes at most `max` bytes of
    /// one frame.
    pub fn new(max: usize) -> Self {
        Self {
            max,
            preamble: None,
            blocks_end: 0,
            partners: Vec::new(),
            available: Vec::new(),
            buf: Vec::new(),
            at: 0,
            pos: 0,
            phase: Phase::Preamble,
            declaration: None,
            channels: Vec::new(),
            next_start: Vec::new(),
            blocks: Vec::new(),
            levels: Vec::new(),
            known: None,
            bundle: None,
            generators: HashMap::new(),
            part_sources: std::collections::BTreeSet::new(),
            parts: Follow::new(0, Table::Parts, false),
            record_at: 0,
            cut_at: None,
            after_end: false,
        }
    }

    /// The file's next bytes.
    pub fn feed(&mut self, bytes: &[u8]) {
        if matches!(self.phase, Phase::Done) {
            self.after_end |= !bytes.is_empty();
            return;
        }
        if self.pos > 0 && self.pos >= self.buf.len() / 2 {
            self.buf.drain(..self.pos);
            self.at += self.pos as u64;
            self.pos = 0;
        }
        self.buf.extend_from_slice(bytes);
    }

    /// Where the reader has got to: every byte before this is read.
    pub fn position(&self) -> u64 {
        self.at + self.pos as u64
    }

    /// Where the record the last event came from starts.
    pub fn record_at(&self) -> u64 {
        self.record_at
    }

    /// Where channel `c`'s next block starts: the end of its last one read.
    pub fn next_start(&self, c: usize) -> Option<i64> {
        self.next_start.get(c).copied()
    }

    /// The file's version, once the preamble is read.
    pub fn version(&self) -> Option<Preamble> {
        self.preamble
    }

    /// The latest known-through record's tick.
    pub fn known_through(&self) -> Option<i64> {
        self.known
    }

    pub fn declaration(&self) -> Option<&Declaration> {
        self.declaration.as_ref()
    }

    /// Channel `c`'s mapping from its source's ticks to the axis, once the declaration is read.
    pub fn mapping(&self, c: usize) -> Option<Mapping> {
        match self.channels.get(c)? {
            Channel::Digital { map, .. } | Channel::Analog { map, .. } => Some(*map),
            Channel::Other => None,
        }
    }

    /// The axis tick of sample `index` of analog channel `c`, from the runs read so far.
    pub fn sample_axis_tick(&self, c: usize, index: u64) -> Option<i64> {
        let (grid, place) = self.sample_place(c, index)?;
        place_on_axis(&self.mapping(c)?, grid, place)
    }

    /// The source tick of sample `index` of analog channel `c`, from the runs read so far.
    pub fn sample_tick(&self, c: usize, index: u64) -> Option<i64> {
        let (grid, place) = self.sample_place(c, index)?;
        Some(grid.floor(place))
    }

    /// The place of sample `index` of analog channel `c`, in `1/d` ticks of its grid, from the
    /// runs read so far, and the grid.
    pub fn sample_place(&self, c: usize, index: u64) -> Option<(Grid, i128)> {
        match self.channels.get(c)? {
            Channel::Analog { runs, grid, .. } => {
                let first = runs.first().filter(|r| r.index == 0)?;
                Some((*grid, grid.sample_place(first.tick, &runs[1..], index)))
            }
            Channel::Digital { .. } | Channel::Other => None,
        }
    }

    /// The next event, or None until more bytes come, or after the end or a record that is not
    /// whole. An error is a file that cannot be a recording: a record that checks but holds what
    /// the format forbids.
    pub fn next_event(&mut self) -> Result<Option<Event>, DecodeError> {
        loop {
            let rest = &self.buf[self.pos..];
            match &self.phase {
                Phase::Done | Phase::Stopped => return Ok(None),
                Phase::Preamble => {
                    if rest.len() < PREAMBLE_LEN {
                        if !crate::header::MAGIC.starts_with(&rest[..rest.len().min(8)]) {
                            return Err(DecodeError::NotTickwave);
                        }
                        return Ok(None);
                    }
                    let p = Preamble::parse(rest).ok_or(DecodeError::NotTickwave)?;
                    if p.major != MAJOR {
                        return Err(DecodeError::Version {
                            major: p.major,
                            minor: p.minor,
                        });
                    }
                    self.preamble = Some(p);
                    self.pos += PREAMBLE_LEN;
                    self.phase = Phase::Records;
                }
                Phase::Skipping { .. } => {
                    if rest.is_empty() {
                        return Ok(None);
                    }
                    let Phase::Skipping {
                        kind,
                        mut hasher,
                        mut left,
                        mut check,
                        start,
                        gives,
                    } = std::mem::replace(&mut self.phase, Phase::Stopped)
                    else {
                        unreachable!()
                    };
                    let take = (left as usize).min(rest.len());
                    let payload_left = left.saturating_sub(record::CHECK_LEN as u64) as usize;
                    let into_payload = take.min(payload_left);
                    hasher.update(&rest[..into_payload]);
                    check.extend_from_slice(&rest[into_payload..take]);
                    left -= take as u64;
                    self.pos += take;
                    if left > 0 {
                        self.phase = Phase::Skipping {
                            kind,
                            hasher,
                            left,
                            check,
                            start,
                            gives,
                        };
                        continue;
                    }
                    if check[..] != hasher.finalize().as_bytes()[..record::CHECK_LEN] {
                        // As a record whose check doesn't match: the reader stops at its start.
                        self.cut_at = Some(start);
                        return Ok(None);
                    }
                    self.phase = Phase::Records;
                    return match gives {
                        Gives::Skipped => Ok(Some(Event::Skipped { kind })),
                        Gives::Unread(head) => {
                            let n = self.position() - start - record::FRAMING as u64;
                            self.unread_record(kind, &head, n, start).map(Some)
                        }
                        Gives::Refused(_) if Kind::from_byte(kind).is_none() => {
                            Err(unknown_kind(kind))
                        }
                        Gives::Refused(n) => Err(DecodeError::Resource(format!(
                            "the record at byte {start} holds {n} bytes, more than this reader \
                             holds ({})",
                            self.max
                        ))),
                    };
                }
                Phase::Trailer { footer_at, .. } => {
                    if rest.len() < TRAILER_LEN {
                        return Ok(None);
                    }
                    let footer_at = *footer_at;
                    let trailer = Trailer::parse(&rest[..TRAILER_LEN])
                        .ok_or_else(|| corrupt("the footer is not followed by a trailer"))?;
                    if self
                        .preamble
                        .is_some_and(|p| (p.major, p.minor) != (trailer.major, trailer.minor))
                    {
                        return Err(corrupt("the trailer's versions differ from the preamble's"));
                    }
                    let footer_len = self.position() - footer_at;
                    if trailer.footer_offset != footer_at
                        || u64::from(trailer.footer_len) != footer_len
                    {
                        return Err(corrupt("the trailer does not point at the footer"));
                    }
                    if rest.len() > TRAILER_LEN {
                        return Err(corrupt("bytes follow the trailer"));
                    }
                    self.pos += TRAILER_LEN;
                    let Phase::Trailer { footer, .. } =
                        std::mem::replace(&mut self.phase, Phase::Done)
                    else {
                        unreachable!()
                    };
                    self.record_at = footer_at;
                    return Ok(Some(Event::Footer(footer)));
                }
                Phase::Records => {
                    let (kind, payload, len) = match record::next_checked(rest, self.max) {
                        Next::Need(_) => return Ok(None),
                        Next::Bad => {
                            self.phase = Phase::Stopped;
                            return Ok(None);
                        }
                        // Past what the reader holds: hashed as it comes, never held.
                        Next::TooLarge(n) => {
                            let gives = match record::skippable(rest[0]) {
                                true if self.declaration.is_none() => {
                                    return Err(corrupt("the first record is not the declaration"));
                                }
                                true => Gives::Skipped,
                                false => Gives::Refused(n),
                            };
                            self.skip(n, gives);
                            continue;
                        }
                        // A block or overview block record of a channel this version can't
                        // read, past its kind's length here: a later version's limit for its
                        // channel. Hashed as it comes, its head held.
                        Next::Oversized { kind, n } if self.unread_kind(kind, rest).is_some() => {
                            let Some(Some(held)) = self.unread_kind(kind, rest) else {
                                // Its head is still to come.
                                return Ok(None);
                            };
                            let head = rest[5..5 + held].to_vec();
                            self.skip(n, Gives::Unread(head));
                            continue;
                        }
                        // Not a whole record of its kind: the file is cut off where it starts.
                        Next::Oversized { .. } => {
                            self.phase = Phase::Stopped;
                            return Ok(None);
                        }
                        Next::Record { kind, payload, len } => (kind, payload, len),
                    };
                    let record_at = self.position();
                    let record = rest[..len].to_vec();
                    let payload = payload.to_vec();
                    self.pos += len;
                    self.record_at = record_at;
                    if let Some(event) = self.take(kind, &payload, &record, record_at, len)? {
                        return Ok(Some(event));
                    }
                }
            }
        }
    }

    /// Goes past the record at the reader's place, of an `n`-byte payload, without holding it.
    fn skip(&mut self, n: u64, gives: Gives) {
        let head = &self.buf[self.pos..self.pos + record::PAYLOAD_AT];
        let mut hasher = blake3::Hasher::new();
        hasher.update(head);
        let (kind, start) = (head[0], self.position());
        self.record_at = start;
        self.pos += record::PAYLOAD_AT;
        self.phase = Phase::Skipping {
            kind,
            hasher: Box::new(hasher),
            left: n + record::CHECK_LEN as u64,
            check: Vec::new(),
            start,
            gives,
        };
    }

    /// Ends the reading: no more bytes come.
    pub fn end(&self) -> Result<Ending, DecodeError> {
        if self.after_end {
            return Err(corrupt("bytes follow the trailer"));
        }
        Ok(match &self.phase {
            Phase::Done => Ending::Complete,
            // A footer without its whole trailer goes too: a repair writes both again.
            Phase::Trailer { footer_at, .. } => Ending::CutOff { at: *footer_at },
            Phase::Skipping { start, .. } => Ending::CutOff { at: *start },
            _ => Ending::CutOff {
                at: self.cut_at.unwrap_or(self.position()),
            },
        })
    }

    fn take(
        &mut self,
        kind: u8,
        payload: &[u8],
        record_bytes: &[u8],
        record_at: u64,
        len: usize,
    ) -> Result<Option<Event>, DecodeError> {
        let Some(kind) = Kind::from_byte(kind) else {
            if self.declaration.is_none() {
                return Err(corrupt("the first record is not the declaration"));
            }
            if record::skippable(kind) {
                return Ok(Some(Event::Skipped { kind }));
            }
            return Err(unknown_kind(kind));
        };
        if (kind == Kind::Declaration) == self.declaration.is_some() {
            return Err(corrupt(if kind == Kind::Declaration {
                "a second declaration"
            } else {
                "the first record is not the declaration"
            }));
        }
        if self.bundle.is_some() && kind != Kind::Footer {
            return Err(corrupt(
                "a record comes between the annotation bundle and the footer",
            ));
        }
        let channel_count = self.channels.len();
        let channel = |c: u32| -> Result<usize, DecodeError> {
            let c = c as usize;
            if c < channel_count {
                Ok(c)
            } else {
                Err(corrupt(format!(
                    "a record names channel {c}, past the last"
                )))
            }
        };
        Ok(Some(match kind {
            Kind::Declaration => {
                let scan = crate::json::key_twice(payload);
                if let Ok(Some(key)) = &scan {
                    return Err(corrupt(format!("the declaration names key {key:?} twice")));
                }
                let d: Declaration = serde_json::from_slice(payload)?;
                if let Err(e) = scan {
                    return Err(corrupt(format!("the declaration doesn't parse whole: {e}")));
                }
                check_declaration(&d)?;
                let unmapped = || corrupt("a channel has no mapping to the axis");
                let maps = d.mappings().ok_or_else(unmapped)?;
                let mut channels = Vec::with_capacity(d.channels.len());
                let mut blocks = Vec::with_capacity(d.channels.len());
                for (c, (channel, map)) in d.channels.iter().zip(maps).enumerate() {
                    let digital = matches!(channel.data, DeclaredKind::Digital { .. });
                    blocks.push(match channel.data {
                        DeclaredKind::Other { .. } => Follow::unweighed(c as u32, Table::Blocks),
                        _ => Follow::new(c as u32, Table::Blocks, digital),
                    });
                    channels.push(match &channel.data {
                        DeclaredKind::Digital { initial } => {
                            let start = d.start(c).ok_or_else(unmapped)?;
                            Channel::Digital {
                                level: *initial,
                                last_edge: start,
                                edges: 0,
                                gaps: Vec::new(),
                                pending: VecDeque::new(),
                                map,
                                start,
                                list: Follow::new(c as u32, Table::Gaps, true),
                            }
                        }
                        DeclaredKind::Analog { coding, .. } => Channel::Analog {
                            next_index: 0,
                            runs: Vec::new(),
                            coding: *coding,
                            grid: channel.grid().ok_or_else(unmapped)?,
                            map,
                            list: Follow::new(c as u32, Table::Breaks, false),
                        },
                        DeclaredKind::Other { .. } => Channel::Other,
                    });
                }
                let rules = overview::rules(&d.channels, &d.derived);
                self.levels = (overview::columns(&d.channels, &d.derived)
                    .into_iter()
                    .enumerate())
                .map(|(o, column)| Levels {
                    finest: d.shift(o).expect("a checked declaration's channel"),
                    of: d
                        .available(o)
                        .then(|| match o.checked_sub(d.channels.len()) {
                            None => (column, [o, o]),
                            Some(k) => {
                                let (a, b, _) = rules[k].expect("an available derived channel's");
                                (column, [a, b])
                            }
                        }),
                    by_shift: HashMap::new(),
                })
                .collect();
                self.next_start = vec![0; d.channels.len()];
                self.available = d.channels.iter().map(|c| c.available()).collect();
                let mut partners = vec![Vec::new(); d.channels.len()];
                for (a, b, _) in rules.into_iter().flatten() {
                    if a != b {
                        partners[a].push(b);
                        partners[b].push(a);
                    }
                }
                self.partners = partners;
                self.channels = channels;
                self.blocks = blocks;
                self.declaration = Some(d.clone());
                Event::Declaration(Box::new(d))
            }
            Kind::Gap => {
                let (c, gap) =
                    record::parse_gap(payload).ok_or_else(|| corrupt("a gap record's size"))?;
                let c = channel(c)?;
                let start = self.next_start[c];
                let Channel::Digital {
                    last_edge,
                    edges,
                    gaps,
                    pending,
                    map,
                    start: channel_start,
                    ..
                } = &mut self.channels[c]
                else {
                    return Err(corrupt(format!(
                        "channel {c}: a gap on a channel not digital"
                    )));
                };
                let after = gaps.last().map_or(*last_edge, |g| g.to.max(*last_edge));
                let first = gaps.is_empty() && *edges == 0;
                let to = on_axis(map, gap.to);
                // Its end lies in the channel's open block, and at or after the latest
                // known-through tick, where the overview may already be written.
                let settled = start.max(self.known.unwrap_or(0));
                if gap.to <= gap.from
                    || gap.from < *channel_start
                    || (!first && gap.from <= after)
                    || on_axis(map, gap.from).is_none()
                    || to.is_none_or(|t| t < settled)
                {
                    return Err(corrupt(format!(
                        "channel {c}: a gap from {} to {} is out of place",
                        gap.from, gap.to
                    )));
                }
                // Its list takes it once the block that holds its end is read.
                gaps.push(gap);
                pending.push_back((gap, to.unwrap_or(i64::MAX)));
                Event::Gap { channel: c, gap }
            }
            Kind::Run => {
                let (c, run) =
                    record::parse_run(payload).ok_or_else(|| corrupt("a run record's size"))?;
                let c = channel(c)?;
                self.run_against_partners(c, run)?;
                let Channel::Analog {
                    next_index,
                    runs,
                    map,
                    grid,
                    ..
                } = &mut self.channels[c]
                else {
                    return Err(corrupt(format!(
                        "channel {c}: a run on a channel not analog"
                    )));
                };
                let grid = *grid;
                let in_order = match runs.last() {
                    None => {
                        run.index == 0
                            && run.phase == grid.phase()
                            && (run.lost == 0
                                || lost_before_start(grid, run.tick, run.lost)
                                    .and_then(|u| place_on_axis(map, grid, u))
                                    .is_some())
                    }
                    Some(r) => run.index > r.index,
                };
                if !in_order
                    || run.index < *next_index
                    || run.lost >= JSON_SAFE
                    || u64::from(run.phase) >= grid.d()
                    || on_axis(map, run.tick).is_none()
                    || place_on_axis(map, grid, grid.start(run)).is_none()
                {
                    return Err(corrupt(format!("channel {c}: a run is out of place")));
                }
                if let Some(&r) = runs.last() {
                    check_break(&format!("{c}"), grid, r, run)?;
                }
                // Its list takes it once the block that holds its first sample is read.
                runs.push(run);
                Event::Run { channel: c, run }
            }
            Kind::KnownThrough => {
                let tick = record::parse_known_through(payload)
                    .ok_or_else(|| corrupt("a known-through record's size"))?;
                if tick < 0 || self.known.is_some_and(|k| tick <= k) {
                    return Err(corrupt(format!(
                        "a known-through record at tick {tick} does not come after the last"
                    )));
                }
                if self.blocks_end > tick {
                    return Err(corrupt(format!(
                        "a known-through record at tick {tick} comes after a block that ends at {}",
                        self.blocks_end
                    )));
                }
                self.known = Some(tick);
                Event::KnownThrough { tick }
            }
            Kind::Block => match self.block(payload, record_at)? {
                Ok(block) => Event::Block(block),
                Err(head) => Event::UnreadBlock(head),
            },
            Kind::OverviewBlock => {
                let (head, frame) = OverviewHead::parse(payload)
                    .ok_or_else(|| corrupt("an overview block record's size"))?;
                let frame_offset = self.overview_block(head, frame, frame.len(), record_at)?;
                Event::OverviewBlock {
                    head,
                    frame_offset,
                    frame: frame.to_vec(),
                }
            }
            Kind::IndexPage | Kind::ListPage => {
                let (head, _) =
                    PageHead::parse(payload).ok_or_else(|| corrupt("a page record's size"))?;
                self.page(head, record_bytes, record_at)?;
                Event::Page {
                    head,
                    len: len as u32,
                }
            }
            Kind::Annotation => {
                let a = record::Annotation::parse(payload)
                    .map_err(|e| corrupt(format!("an annotation record: {e}")))?;
                // The part that covers it states its span in a row.
                let timebase = self
                    .declaration
                    .as_ref()
                    .expect("records follow the declaration")
                    .timebase;
                placed_span(&a.line, timebase).map_err(|e| {
                    corrupt(format!(
                        "an annotation record of generator {:?}, which a part can't hold: {e}",
                        a.source
                    ))
                })?;
                crate::parts::record_span(&a.line).map_err(|e| {
                    corrupt(format!(
                        "an annotation record of generator {:?}: {e}",
                        a.source
                    ))
                })?;
                let covering = self.generator(&a.source)?;
                covering.hasher.update(a.line.as_bytes());
                covering.hasher.update(b"\n");
                covering.bytes += a.line.len() as u64 + 1;
                covering.records += 1;
                Event::Annotation(a)
            }
            Kind::Part => self.part(payload, record_at)?,
            Kind::Bundle => {
                self.bundle_generators(payload)?;
                self.bundle = Some((record_at, len as u32));
                Event::Bundle(payload.to_vec())
            }
            Kind::Footer => {
                // The footer parses as a random-access reader parses it: from its own bytes and
                // a trailer made for them, which the real one is checked against next.
                let mut bytes = Vec::with_capacity(len + TRAILER_LEN);
                let version = self.preamble.expect("the preamble comes first");
                record::write_footer(&mut bytes, record_at, payload, version);
                let file_len = record_at + bytes.len() as u64;
                let footer = Footer::parse(&bytes, file_len)?;
                self.check_footer(&footer, record_at)?;
                self.phase = Phase::Trailer {
                    footer_at: record_at,
                    footer: Box::new(footer),
                };
                return Ok(None);
            }
        }))
    }

    /// A page record: the one due in its table, or its next last page.
    fn page(&mut self, head: PageHead, record: &[u8], at: u64) -> Result<(), DecodeError> {
        let c = head.channel as usize;
        let unexpected = || corrupt("a page record that no table's entries give");
        match head.table {
            0 => self
                .blocks
                .get_mut(c)
                .ok_or_else(unexpected)?
                .page(record, at, 0),
            1 => {
                let (_, follow) = self
                    .levels
                    .get_mut(c)
                    .and_then(|l| l.by_shift.get_mut(&head.shift))
                    .ok_or_else(unexpected)?;
                follow.page(record, at, 0)
            }
            2 | 3 => match (self.channels.get_mut(c), head.table) {
                (Some(Channel::Digital { list, .. }), 2) => {
                    list.page(record, at, INLINE_LIST as u64)
                }
                (Some(Channel::Analog { list, .. }), 3) => {
                    list.page(record, at, INLINE_LIST as u64)
                }
                _ => Err(unexpected()),
            },
            4 if c == 0 => self.parts.page(record, at, 0),
            _ => Err(unexpected()),
        }
    }

    /// The footer says what the records said: the declaration, each channel's blocks and its
    /// index, each level's overview blocks and its index, the gaps and runs that lie inside the
    /// recording, and the annotation bundle where it was read.
    fn check_footer(&mut self, footer: &Footer, footer_at: u64) -> Result<(), DecodeError> {
        let h = &footer.header;
        let d = self
            .declaration
            .as_ref()
            .expect("records follow the declaration");
        let mut sources = h.sources.clone();
        for (s, declared) in sources.iter_mut().zip(&d.sources) {
            s.extra.retain(|k, _| declared.extra.contains_key(k));
        }
        let declared = h.timebase == d.timebase
            && h.title == d.title
            && h.meta == d.meta
            && h.overview_shift == d.overview_shift
            && sources == d.sources
            && h.derived.len() == d.derived.len()
            && h.derived
                .iter()
                .zip(&d.derived)
                .all(|(h, d)| h.declared() == *d)
            && h.channels.len() == d.channels.len()
            && h.channels
                .iter()
                .zip(&d.channels)
                .all(|(h, d)| h.declared() == *d);
        if !declared {
            return Err(corrupt("the footer's header differs from the declaration"));
        }
        if self.known.is_some_and(|k| k > h.length) {
            return Err(corrupt("a known-through record lies past the length"));
        }
        if footer.bundle != self.bundle
            || self
                .bundle
                .is_some_and(|(at, len)| at + u64::from(len) != footer_at)
        {
            return Err(corrupt(
                "the footer's annotation bundle differs from the one read",
            ));
        }
        // A reader with random access finds annotations through the parts alone.
        if let Some(source) = self
            .generators
            .iter()
            .filter(|(_, c)| c.records > 0)
            .map(|(source, _)| source)
            .min()
        {
            return Err(corrupt(format!(
                "generator {source:?}: no part covers its annotation records after its last part"
            )));
        }
        let parts_top = self.parts.top(0)?;
        if h.annotation_parts.unwrap_or(0) != self.parts.table.count()
            || parts_top != footer.parts.as_ref().map(top_of)
        {
            return Err(corrupt(
                "the footer's annotation parts differ from the ones read",
            ));
        }
        let differs = |c: usize, what: &str| {
            corrupt(format!(
                "channel {c}: the footer's {what} differs from what was read"
            ))
        };
        for (c, ch) in h.channels.iter().enumerate() {
            if self.next_start[c] != h.length || self.blocks[c].table.count() != ch.blocks {
                return Err(differs(c, "blocks"));
            }
            // The blocks were decoded before the footer gave the end, which every edge lies
            // before.
            if let (
                Channel::Digital {
                    edges, last_edge, ..
                },
                ChannelKind::Digital { end, .. },
            ) = (&self.channels[c], &ch.data)
                && *edges > 0
                && *last_edge >= *end
            {
                return Err(corrupt(format!(
                    "channel {c}: an edge at source tick {last_edge} lies at or past the footer's \
                     end, {end}"
                )));
            }
            // A gap that reaches the end is left out of the header only where its `to` maps at or
            // past the length. Gaps come in order, so those that reach the end come last.
            if let (Channel::Digital { gaps, map, .. }, ChannelKind::Digital { end, .. }) =
                (&self.channels[c], &ch.data)
                && let Some(g) = gaps
                    .iter()
                    .rev()
                    .take_while(|g| g.to >= *end)
                    .find(|g| map.axis(g.to).is_some_and(|t| t < h.length))
            {
                return Err(corrupt(format!(
                    "channel {c}: the gap from {} to {} reaches past the end, {end}, and ends \
                     inside the length, {}",
                    g.from, g.to, h.length
                )));
            }
            let top = self.blocks[c].top(0)?;
            let stated = footer.channels[c].blocks.as_ref().map(top_of);
            let same = match (&top, &stated) {
                (Some((d, a)), Some((e, b))) if self.blocks[c].unweighed => {
                    d == e && a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.same_page(b))
                }
                _ => top == stated,
            };
            if !same {
                return Err(differs(c, "block index"));
            }
            let fits = match (&mut self.channels[c], &ch.data) {
                // A gap left out of the header reaches its channel's end, which is then at its
                // `from` or sooner; a repaired file's can end inside the length its marks gave.
                (
                    Channel::Digital {
                        gaps, edges, list, ..
                    },
                    ChannelKind::Digital {
                        gaps: kept,
                        gap_count,
                        end,
                        edges: e,
                        ..
                    },
                ) => {
                    let n = gap_count.unwrap_or(kept.len() as u64) as usize;
                    // A paged list's pages were each held to the records' gaps as they came.
                    let prefix = gap_count.is_some() || gaps.starts_with(kept);
                    let rest_past = gaps
                        .get(n..)
                        .is_some_and(|r| r.first().is_none_or(|g| g.from >= *end));
                    let top = list.top(INLINE_LIST as u64)?;
                    let stated = footer.channels[c].list.as_ref().map(top_of);
                    *edges == *e && prefix && rest_past && top == stated
                }
                (
                    Channel::Analog {
                        runs,
                        next_index,
                        list,
                        ..
                    },
                    ChannelKind::Analog {
                        first,
                        count,
                        breaks,
                        break_count,
                        lost_before,
                        ..
                    },
                ) => {
                    let kept: Vec<Break> =
                        runs.iter().copied().filter(|r| r.index < *count).collect();
                    let runs_fit = match kept.split_first() {
                        Some((r, rest)) => {
                            r.tick == *first
                                && r.lost == *lost_before
                                && match break_count {
                                    None => rest == breaks.as_slice(),
                                    Some(n) => rest.len() as u64 == *n,
                                }
                        }
                        None => *count == 0 && breaks.is_empty() && break_count.is_none(),
                    };
                    let top = list.top(INLINE_LIST as u64)?;
                    let stated = footer.channels[c].list.as_ref().map(top_of);
                    *next_index == *count && runs_fit && top == stated
                }
                (Channel::Other, ChannelKind::Other { .. }) => true,
                _ => false,
            };
            if !fits {
                return Err(differs(c, "gaps or runs"));
            }
        }
        for (o, index) in footer.channels.iter().enumerate() {
            let levels = &mut self.levels[o];
            if levels.by_shift.len() != index.levels.len() {
                return Err(differs(o, "overview levels"));
            }
            for (level, table) in &index.levels {
                let Some((k, follow)) = levels.by_shift.get_mut(&level.shift) else {
                    return Err(differs(o, "overview levels"));
                };
                let top = follow.top(0)?;
                if *k != level.blocks
                    || follow.table.count() != level.rows
                    || top != Some(top_of(table))
                {
                    return Err(differs(o, "overview levels"));
                }
            }
        }
        Ok(())
    }

    /// A block record, decoded, or its head where its channel is unavailable.
    fn block(
        &mut self,
        payload: &[u8],
        record_at: u64,
    ) -> Result<Result<ReadBlock, BlockHead>, DecodeError> {
        let (head, frame) =
            BlockHead::parse(payload).ok_or_else(|| corrupt("a block record's size"))?;
        let c = self.block_place(&head)?;
        if !self.available[c] {
            self.unread_block(head, frame.len(), record_at)?;
            return Ok(Err(head));
        }
        let raw = inflate_limited(
            frame,
            head.decoded_length as usize,
            self.max.min(record::MAX_BLOCK),
        )?;
        let section = match &self.channels[c] {
            Channel::Digital { start, map, .. } => Section::Digital {
                start: *start,
                end: i64::MAX,
                map: *map,
            },
            Channel::Analog {
                next_index, coding, ..
            } => Section::Analog {
                coding: *coding,
                first_index: *next_index,
            },
            // Unavailable, which returned above.
            Channel::Other => return Err(corrupt(format!("channel {c}: a block of another kind"))),
        };
        let data = decode_section(&raw, &section, head.word, head.start, head.end)
            .map_err(|e| placed(e, || format!("channel {c}, the block at {}", head.start)))?;
        let known = self.known.unwrap_or(i64::MIN);
        let bad = |what: &str| corrupt(format!("channel {c}, the block at {}: {what}", head.start));
        match (&mut self.channels[c], &data) {
            (
                Channel::Digital {
                    level,
                    last_edge,
                    edges: seen,
                    gaps,
                    pending,
                    list,
                    ..
                },
                BlockChannel::Digital { initial, edges, .. },
            ) => {
                let source = data.source_ticks().unwrap_or_default();
                // Gap ends before this block's start have taken effect.
                while let Some(&(g, _)) = pending.front().filter(|&&(_, t)| t < head.start) {
                    *level = g.level;
                    pending.pop_front();
                }
                if *initial != *level {
                    return Err(bad("the block starts at the wrong level"));
                }
                if source.first().is_some_and(|&t| t < *last_edge) {
                    return Err(bad("an edge comes before the last one"));
                }
                if edges.first().is_some_and(|&t| t < known) {
                    return Err(bad("an edge lies before the latest known-through tick"));
                }
                if edge_in_gap(source, gaps).is_some() {
                    return Err(bad("an edge lies inside a gap"));
                }
                let ending: Vec<Gap> = pending
                    .iter()
                    .take_while(|&&(_, t)| t < head.end)
                    .map(|&(g, _)| g)
                    .collect();
                *level = level_after(*initial, source, &ending);
                pending.drain(..ending.len());
                for &g in &ending {
                    list.admit(g)?;
                }
                if let Some(&t) = source.last() {
                    *last_edge = t;
                }
                *seen += source.len() as u64;
            }
            (
                Channel::Analog {
                    next_index,
                    runs,
                    grid,
                    map,
                    list,
                    ..
                },
                BlockChannel::Analog { values, .. },
            ) => {
                let n = values.len() as u64;
                if n > 0 {
                    let (from, to) = (*next_index, *next_index + n - 1);
                    let Some(first) = runs.first().filter(|r| r.index == 0) else {
                        return Err(bad("a sample before the channel's first run"));
                    };
                    let tick = |index| {
                        place_on_axis(map, *grid, grid.sample_place(first.tick, &runs[1..], index))
                    };
                    if tick(from).is_none_or(|t| t < head.start.max(known))
                        || tick(to).is_none_or(|t| t >= head.end)
                    {
                        return Err(bad(
                            "the samples lie outside the block's ticks, or before the latest \
                             known-through tick",
                        ));
                    }
                }
                let from = *next_index;
                *next_index += n;
                list_runs(runs, from, *next_index, list)?;
                let to = *next_index;
                self.samples_against_partners(c, from, to)?;
            }
            _ => unreachable!("sections follow the channels"),
        }
        let frame_offset = self.placed_block(head, frame.len(), record_at)?;
        Ok(Ok(ReadBlock {
            frame_offset,
            frame_len: frame.len() as u32,
            head,
            data,
        }))
    }

    /// The channel a block record's head names, where the block comes next in its channel.
    fn block_place(&self, head: &BlockHead) -> Result<usize, DecodeError> {
        let c = head.channel as usize;
        if c >= self.channels.len() {
            return Err(corrupt(format!("a block names channel {c}, past the last")));
        }
        if head.start != self.next_start[c] || head.end <= head.start {
            return Err(corrupt(format!(
                "channel {c}: a block from {} to {} is out of place",
                head.start, head.end
            )));
        }
        Ok(c)
    }

    /// A block of a channel this version can't read, with a frame of `frame_len` bytes: its layout
    /// is not this version's, so the block is placed, and not decoded. Its word still counts an
    /// analog channel's samples, and its ticks end gaps.
    fn unread_block(
        &mut self,
        head: BlockHead,
        frame_len: usize,
        record_at: u64,
    ) -> Result<(), DecodeError> {
        match &mut self.channels[head.channel as usize] {
            Channel::Digital { pending, list, .. } => {
                while let Some(&(g, _)) = pending.front().filter(|&&(_, t)| t < head.end) {
                    pending.pop_front();
                    list.admit(g)?;
                }
            }
            Channel::Analog {
                next_index,
                runs,
                list,
                ..
            } => {
                let from = *next_index;
                *next_index += u64::from(head.word);
                list_runs(runs, from, *next_index, list)?;
            }
            Channel::Other => {}
        }
        self.placed_block(head, frame_len, record_at)?;
        Ok(())
    }

    /// An overview block record's head and its frame of `frame_len` bytes, `frame_head` its first
    /// bytes or more, placed in its level's order: its row. Its frame's offset.
    fn overview_block(
        &mut self,
        head: OverviewHead,
        frame_head: &[u8],
        frame_len: usize,
        record_at: u64,
    ) -> Result<u64, DecodeError> {
        let o = head.channel as usize;
        let levels = self
            .levels
            .get_mut(o)
            .ok_or_else(|| corrupt("an overview block names a channel past the last"))?;
        let on_ladder = head.shift >= levels.finest
            && head.shift <= overview::MAX_SHIFT
            && (head.shift - levels.finest).is_multiple_of(overview::STEP);
        let (k, follow) = levels
            .by_shift
            .entry(head.shift)
            .or_insert_with(|| (0, Follow::new(o as u32, Table::Level(head.shift), false)));
        if !on_ladder || head.k != *k || head.n == 0 {
            return Err(corrupt(format!(
                "channel {o}: an overview block of level 2^{} at block {} is out of place",
                head.shift, head.k
            )));
        }
        *k += u64::from(head.n);
        let frame_offset = record_at + (record::PAYLOAD_AT + OverviewHead::LEN) as u64;
        // The frame may state its size, and what its buckets take is the same. A level's last block
        // comes once its channel has ended, so how far that is known gives its buckets.
        let known = self.known.unwrap_or(0);
        let next = &self.next_start;
        let worked_out = levels.of.map(|(column, of)| {
            let known = of.iter().map(|&c| next[c].max(known)).min().unwrap_or(0);
            let (_, n) = overview::block_buckets(known, head.shift, head.k);
            column.decoded_len(n)
        });
        let stated = zstd::zstd_safe::get_frame_content_size(frame_head);
        let decoded = (stated.ok().flatten())
            .or(worked_out)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| corrupt("an overview block's frame does not state its size"))?;
        follow.admit(OverviewRow {
            offset: frame_offset,
            length: frame_len as u32,
            decoded_length: decoded,
            n: head.n,
        })?;
        Ok(frame_offset)
    }

    /// For a block or overview block record longer than its kind's records of this version
    /// (`Next::Oversized`), of a channel this version can't read: `Some(Some(n))`, its payload's
    /// first `n` bytes place it, or `Some(None)` while those bytes are still to come. None for any
    /// other record, at which a reader stops.
    fn unread_kind(&self, kind: u8, rest: &[u8]) -> Option<Option<usize>> {
        let d = self.declaration.as_ref()?;
        let held = match Kind::from_byte(kind)? {
            Kind::Block => BlockHead::LEN,
            // And as much of the frame as states its size.
            Kind::OverviewBlock => OverviewHead::LEN + ZSTD_FRAME_HEAD,
            _ => return None,
        };
        let Some(c) = rest.get(record::PAYLOAD_AT..record::PAYLOAD_AT + 4) else {
            return Some(None);
        };
        let c = u32::from_le_bytes(c.try_into().expect("four bytes")) as usize;
        let unavailable = match kind == Kind::Block as u8 {
            true => self.available.get(c) == Some(&false),
            false => c < self.levels.len() && !d.available(c),
        };
        unavailable.then(|| (rest.len() >= record::PAYLOAD_AT + held).then_some(held))
    }

    /// An `unread_kind` record of `n` bytes, which started at `record_at`, once its check is
    /// read: placed by its payload's first bytes, `head`.
    fn unread_record(
        &mut self,
        kind: u8,
        head: &[u8],
        n: u64,
        record_at: u64,
    ) -> Result<Event, DecodeError> {
        if self.bundle.is_some() {
            return Err(corrupt(
                "a record comes between the annotation bundle and the footer",
            ));
        }
        let n = n as usize;
        if kind == Kind::Block as u8 {
            let (head, _) =
                BlockHead::parse(head).ok_or_else(|| corrupt("a block record's size"))?;
            self.block_place(&head)?;
            self.unread_block(head, n - BlockHead::LEN, record_at)?;
            Ok(Event::UnreadBlock(head))
        } else {
            let (head, frame_head) = OverviewHead::parse(head)
                .ok_or_else(|| corrupt("an overview block record's size"))?;
            self.overview_block(head, frame_head, n - OverviewHead::LEN, record_at)?;
            Ok(Event::UnreadOverviewBlock(head))
        }
    }

    /// A block record placed: its channel's next start, the latest block end, and its row. Its
    /// frame's offset.
    fn placed_block(
        &mut self,
        head: BlockHead,
        frame_len: usize,
        record_at: u64,
    ) -> Result<u64, DecodeError> {
        let c = head.channel as usize;
        self.next_start[c] = head.end;
        self.blocks_end = self.blocks_end.max(head.end);
        let frame_offset = record_at + (record::PAYLOAD_AT + BlockHead::LEN) as u64;
        self.blocks[c].admit(BlockRow {
            start: head.start,
            offset: frame_offset,
            length: frame_len as u32,
            decoded_length: head.decoded_length,
            word: head.word,
        })?;
        Ok(frame_offset)
    }
}

fn unknown_kind(kind: u8) -> DecodeError {
    corrupt(format!("a record of unknown kind {kind}"))
}

/// The most a zstd frame's header takes (`ZSTD_FRAMEHEADERSIZE_MAX`): what states its decoded
/// size.
const ZSTD_FRAME_HEAD: usize = 18;

impl Reader {
    /// Generator `source`'s records since its last part, met for the first time or not. Past
    /// the most generators a recording has, refused.
    fn generator(&mut self, source: &str) -> Result<&mut Covering, DecodeError> {
        if !self.generators.contains_key(source) {
            if self.generators.len() == MAX_GENERATORS {
                return Err(corrupt(format!(
                    "generator {source:?}: a recording has at most {MAX_GENERATORS} generators"
                )));
            }
            self.generators
                .insert(source.to_owned(), Covering::default());
        }
        Ok(self.generators.get_mut(source).expect("inserted"))
    }

    /// An annotation part record at `record_at`: decoded, held to the records of its generator
    /// since its previous part where there are any, and its row taken into the table.
    fn part(&mut self, payload: &[u8], record_at: u64) -> Result<Event, DecodeError> {
        let bad = |what: String| corrupt(format!("the annotation part at {record_at}: {what}"));
        let (len, frame) = payload
            .split_first_chunk::<4>()
            .ok_or_else(|| bad("too short for its length".into()))?;
        let decoded = u32::from_le_bytes(*len);
        if decoded as usize > MAX_PART || frame.len() > record::compress_bound(decoded as usize) {
            return Err(bad(format!(
                "{} bytes for {decoded}, past the format's limits",
                frame.len()
            )));
        }
        let raw = inflate_limited(frame, decoded as usize, self.max.min(MAX_PART))?;
        let part = Part::parse_raw(&raw).map_err(bad)?;
        let timebase = self
            .declaration
            .as_ref()
            .expect("records follow the declaration")
            .timebase;
        let span = part.span(timebase).map_err(bad)?;
        if !crate::index::span_in_range(span.0, span.1 as u64) {
            return Err(bad(format!(
                "its annotations cover ticks {} to {}, outside 0 to 2^53",
                span.0, span.1
            )));
        }
        let source = part.source.clone();
        let covering = std::mem::take(self.generator(&source)?);
        if covering.records > 0
            && (covering.bytes != part.lines.len() as u64
                || covering.hasher.finalize() != blake3::hash(part.lines.as_bytes()))
        {
            return Err(bad(format!(
                "it differs from the {} annotation records of generator {source:?} it covers",
                covering.records
            )));
        }
        let row = PartRow {
            offset: record_at + (record::PAYLOAD_AT + 4) as u64,
            length: frame.len() as u32,
            decoded_length: decoded,
            start: span.0,
            end: span.1,
        };
        self.parts.admit(row)?;
        self.part_sources.insert(source);
        Ok(Event::Part {
            part,
            row,
            covers: covering.records,
        })
    }

    /// The annotation bundle's files, each generator's its first line alone (`parse_bundle`),
    /// hold one for each generator whose parts were read (FORMAT.md, "Annotations").
    fn bundle_generators(&self, payload: &[u8]) -> Result<(), DecodeError> {
        let files = crate::decode::parse_bundle(payload, |frame, len| {
            inflate_limited(frame, len, self.max.min(MAX_BUNDLE))
        })?;
        let bundled: std::collections::BTreeSet<String> = files
            .values()
            .filter_map(|text| crate::json::head_source(text))
            .collect();
        if let Some(missing) = self.part_sources.iter().find(|s| !bundled.contains(*s)) {
            return Err(corrupt(format!(
                "generator {missing:?} has annotation parts and no file in the annotation bundle"
            )));
        }
        Ok(())
    }

    /// Channel `c`'s analog runs and the samples its blocks have held; None for a digital one.
    fn runs_of(&self, c: usize) -> Option<(&[Break], u64)> {
        match self.channels.get(c)? {
            Channel::Analog {
                runs, next_index, ..
            } => Some((runs, *next_index)),
            Channel::Digital { .. } | Channel::Other => None,
        }
    }

    fn unpaired(c: usize, p: usize, index: u64) -> DecodeError {
        corrupt(format!(
            "channels {c} and {p}, a derived channel's operands: their runs at sample {index} differ"
        ))
    }

    /// A run record of channel `c` against each partner's (FORMAT.md, "Derived channels": the
    /// operands share their breaks): the partner's run of the same index is the same, and a
    /// partner whose samples have passed that index without a run there has none to share.
    fn run_against_partners(&self, c: usize, run: Break) -> Result<(), DecodeError> {
        for &p in self.partners.get(c).into_iter().flatten() {
            let Some((runs, held)) = self.runs_of(p) else {
                continue;
            };
            match runs.binary_search_by_key(&run.index, |r| r.index) {
                Ok(k) if runs[k] == run => {}
                Err(_) if held <= run.index => {}
                _ => return Err(Self::unpaired(c, p, run.index)),
            }
        }
        Ok(())
    }

    /// Channel `c`'s samples `from..to`, a block's, against each partner's runs among them: `c`
    /// has a run wherever its partner does.
    fn samples_against_partners(&self, c: usize, from: u64, to: u64) -> Result<(), DecodeError> {
        let Some((mine, _)) = self.runs_of(c) else {
            return Ok(());
        };
        for &p in self.partners.get(c).into_iter().flatten() {
            let Some((theirs, _)) = self.runs_of(p) else {
                continue;
            };
            let start = theirs.partition_point(|r| r.index < from);
            for r in theirs[start..].iter().take_while(|r| r.index < to) {
                if mine.binary_search_by_key(&r.index, |m| m.index).is_err() {
                    return Err(Self::unpaired(c, p, r.index));
                }
            }
        }
        Ok(())
    }
}

/// The breaks among `runs` whose first sample is one of `from..to`, a block's, into `list`.
fn list_runs(
    runs: &[Break],
    from: u64,
    to: u64,
    list: &mut Follow<Break>,
) -> Result<(), DecodeError> {
    let start = runs.partition_point(|r| r.index < from.max(1));
    for r in runs[start..].iter().take_while(|r| r.index < to) {
        list.admit(*r)?;
    }
    Ok(())
}

/// Whether two directory page records are alike but for what each entry counts, which only a
/// table's entries' weights give. A data page counts nothing, so it is alike only as itself.
fn same_but_counts(a: &[u8], b: &[u8]) -> bool {
    use crate::index::{Entry, PageHead};
    fn payload(r: &[u8]) -> Option<&[u8]> {
        r.get(record::PAYLOAD_AT..r.len().checked_sub(record::CHECK_LEN)?)
    }
    let (Some(pa), Some(pb)) = (payload(a), payload(b)) else {
        return false;
    };
    let (Some((ha, ea)), Some((hb, eb))) = (PageHead::parse(pa), PageHead::parse(pb)) else {
        return false;
    };
    a[0] == b[0]
        && ha == hb
        && ha.depth > 0
        && ea.len() == eb.len()
        && ea.len().is_multiple_of(Entry::SIZE)
        && ea
            .chunks(Entry::SIZE)
            .zip(eb.chunks(Entry::SIZE))
            .all(|(x, y)| Entry::parse(x).same_page(&Entry::parse(y)))
}

/// A finished table's depth and top-index entries.
fn top_of(t: &crate::index::TableIndex) -> (u8, Vec<crate::index::Entry>) {
    let depth = t.levels.len() - 1;
    (depth as u8, t.levels[depth].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many entries table `table` takes behind its first page due before it refuses one.
    fn behind<R: Row>(table: Table, digital: bool, row: impl Fn(u64) -> R) -> u64 {
        let mut f = Follow::new(0, table, digital);
        let mut k = 0;
        while f.due.is_none() {
            f.admit(row(k)).unwrap();
            k += 1;
        }
        assert_eq!(k, crate::index::PAGE as u64);
        let first = k;
        while f.admit(row(k)).is_ok() {
            k += 1;
        }
        k - first
    }

    /// FORMAT.md, "Index" and "Limits": a block's gaps and breaks join their list together, so
    /// as many as 4 MiB of gaps at 17 bytes each, or a break for each of a block's 2^22 samples,
    /// can follow a page they fill. Any other table's page comes right after the record of its
    /// last entry.
    #[test]
    fn a_table_takes_behind_a_page_due_what_a_block_can_list() {
        let gap = |k: u64| Gap {
            from: 10 * k as i64,
            to: 10 * k as i64 + 5,
            level: false,
        };
        assert_eq!(behind(Table::Gaps, true, gap), 246_723);
        let brk = |k: u64| Break::new(k + 1, 10 * k as i64 + 10, 0);
        assert_eq!(behind(Table::Breaks, false, brk), 1 << 22);
        let block = |k: u64| BlockRow {
            start: k as i64,
            offset: 100 * k,
            length: 10,
            decoded_length: 1,
            word: 1,
        };
        assert_eq!(behind(Table::Blocks, true, block), 0);
        let level = |k: u64| OverviewRow {
            offset: 100 * k,
            length: 10,
            decoded_length: 32,
            n: 1,
        };
        assert_eq!(behind(Table::Level(4), false, level), 0);
        let part = |k: u64| PartRow {
            offset: 100 * k,
            length: 10,
            decoded_length: 10,
            start: k as i64,
            end: k as i64,
        };
        assert_eq!(behind(Table::Parts, false, part), 0);
    }
}
