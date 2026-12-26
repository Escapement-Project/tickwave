//! Repair: a footer and a trailer for a file cut off before them, by a crash, a power cut or a
//! full disk (FORMAT.md, "Repairing a cut-off file"). The file is cut just after its latest
//! known-through record, or, with none, after its last record at which every derived channel's
//! operands hold as many samples, and before the first record only a finish writes; the records
//! before the cut stay as they are. Where they can't, `RepairError::recuts` says so, and a
//! `Recutter` finishes the file instead.

use std::collections::BTreeMap;

use crate::annotations::{self, Carried, Lines, carried_notes};
use crate::compress::compress;
use crate::decode::{BlockChannel, check_header, gaps_ending_in, level_after, parse_bundle};
use crate::error::{DecodeError, corrupt};
use crate::hash::{self, ChannelHasher};
use crate::header::{
    BlockRow, Declaration, DeclaredKind, DerivedHeader, Header, INLINE_LIST, LEVEL_BIT, MAJOR,
    OverviewLevel, OverviewRow, TRAILER_LEN, Trailer,
};
use crate::index::{Row, Table};
use crate::inflate::{MAX_DECODED, inflate_limited};
use crate::mapping::Mapping;
use crate::model::{Break, Gap};
use crate::overview::{self, Column, Level, Pair, Tracks};
use crate::parts::{Part, PartRow, placed_span};
use crate::reader::{Ending, Event, Follow, Reader};
use crate::record::{self, BlockHead, Kind, MAX_PART, OverviewHead, Rewrite};
use crate::samples::Values;
use crate::writer::{
    Bundle, Bundling, ChannelTops, Ended, OVERVIEW_BLOCK_LEVEL, PART_TARGET, Pending, WriteError,
    bundle_payload, bundled_files, channel_entry, footer_payload, generator_head, groups,
    write_part_record,
};

/// A cut-off file's length: the later of `end`, the latest known-through tick or, with none,
/// the latest end of any kept block, 0 with none, and one past the latest start among the
/// annotations kept.
pub fn repaired_length(end: i64, latest_annotation: Option<i64>) -> i64 {
    latest_annotation.map_or(end, |start| end.max(start.saturating_add(1)))
}

/// How far a cut-off file with no known-through record knows each channel, from the end of each
/// one's last whole block: an operand of a derived channel goes no further than its `partners`,
/// so they keep only the samples they all hold (FORMAT.md, "Repairing a cut-off file").
pub(crate) fn kept_ends(ends: &[i64], partners: &[Vec<usize>]) -> Vec<i64> {
    let kept = |(&end, partners): (&i64, &Vec<usize>)| {
        partners.iter().map(|&p| ends[p]).fold(end, i64::min)
    };
    ends.iter().zip(partners).map(kept).collect()
}

/// A note for each operand whose blocks hold more samples than its `partners`' do, of `samples`,
/// each channel's.
pub(crate) fn trimmed_notes(
    d: &Declaration,
    samples: &[u64],
    partners: &[Vec<usize>],
) -> Vec<String> {
    let note = |(c, partners): (usize, &Vec<usize>)| {
        let &p = partners.iter().min_by_key(|&&p| samples[p])?;
        let more = samples[c].checked_sub(samples[p]).filter(|&n| n > 0)?;
        Some(format!(
            "channel {}: {more} {} left out, past the last that channel {} holds",
            d.channels[c].name,
            if more == 1 { "sample" } else { "samples" },
            d.channels[p].name
        ))
    };
    partners.iter().enumerate().filter_map(note).collect()
}

/// What the hand-written file among a bundle's `files` holds of its own.
pub(crate) fn held_by_hand(files: &BTreeMap<String, String>) -> Vec<String> {
    match annotations::hand_written(files.keys().map(String::as_str)) {
        Ok(hand) => annotations::hand_written_holds(&files[hand]),
        Err(_) => Vec::new(),
    }
}

/// The latest start among annotations, with the line `line` taken in.
pub(crate) fn latest_start(latest: Option<i64>, line: &str) -> Option<i64> {
    let start = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(line)
        .ok()?
        .get("start")?
        .as_i64();
    match start {
        Some(start) => Some(latest.map_or(start, |l| l.max(start))),
        None => latest,
    }
}

/// A record only a writer's finish writes (FORMAT.md, "Repairing a cut-off file"): a table's last
/// page, one of fewer than 4,096 entries, or the annotation bundle. A file cut where one lies was
/// cut inside its finish.
fn finish_only(event: &Event) -> bool {
    match event {
        Event::Page { head, .. } => (head.count as usize) < crate::index::PAGE,
        Event::Bundle(_) => true,
        _ => false,
    }
}

pub use crate::inflate::HOLD;

/// The bytes of a file fed so far, and the last `TRAILER_LEN` of them: whether a file a reader in
/// order found cut off ends as a finished one does, so that it is damaged rather than cut off.
#[derive(Debug, Default)]
pub(crate) struct Tail {
    fed: u64,
    last: Vec<u8>,
}

impl Tail {
    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        self.fed += bytes.len() as u64;
        self.last
            .extend_from_slice(&bytes[bytes.len().saturating_sub(TRAILER_LEN)..]);
        self.last
            .drain(..self.last.len().saturating_sub(TRAILER_LEN));
    }

    /// Whether the bytes end with a trailer of this major version whose footer ends where the
    /// trailer starts.
    pub(crate) fn finished(&self) -> bool {
        Trailer::parse(&self.last).is_some_and(|t| {
            t.major == MAJOR
                && t.footer_offset.checked_add(u64::from(t.footer_len))
                    == self.fed.checked_sub(TRAILER_LEN as u64)
        })
    }
}

/// What repair does, for a refusal's words.
const DOING: &str = "repairing";

/// About the bytes a block's `values` take in memory while they are held back.
pub(crate) fn values_size(values: &Values) -> usize {
    64 + match values {
        Values::F32(v) => 4 * v.len(),
        v => 8 * v.len(),
    }
}

/// About the bytes `event` takes in memory once read.
fn held_size(event: &Event) -> usize {
    64 + match event {
        Event::Block(b) => match &b.data {
            BlockChannel::Digital { edges, source, .. } => {
                8 * (edges.len() + source.as_ref().map_or(0, Vec::len))
            }
            BlockChannel::Analog { values, .. } => values_size(values),
        },
        Event::OverviewBlock { frame, .. } => frame.len(),
        Event::Annotation(a) => a.source.len() + a.line.len(),
        Event::Part { part, .. } => part.source.len() + part.lines.len(),
        Event::Bundle(b) => b.len(),
        _ => 0,
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RepairError {
    #[error(transparent)]
    Decode(#[from] DecodeError),
    #[error("the file is finished: it has its footer")]
    Finished,
    #[error("the file holds no whole declaration")]
    NoDeclaration,
    #[error("the file holds no whole block, no known-through record and no annotation record")]
    NoBlock,
    /// Re-cut the file instead (`Recutter`), which computes the overview again.
    #[error(
        "an overview block or page in the file differs from the one its content gives there: \
         re-cut the file instead"
    )]
    Overview,
    /// With no known-through record, the file is cut where every derived channel's operands hold
    /// as many samples, and blocks that stand lie after the last such place. Re-cut it instead
    /// (`Recutter`), which leaves out only what one operand holds past the other.
    #[error(
        "every derived channel's operands last hold as many samples at byte {at}, and blocks to \
         keep lie after it: re-cut the file instead"
    )]
    OperandsApart { at: u64 },
    /// Re-cut the file instead (`Recutter`), which writes the lines in parts of its own.
    #[error(
        "generator {generator:?}: its annotation records since its last part hold more than the \
         part to cover them can, 4 MiB: re-cut the file instead"
    )]
    Uncovered { generator: String },
    #[error(
        "the file holds {0} bytes of decoded records past its latest known-through record, or \
         since its derived channels' operands last held as many samples: more than repair holds \
         back, {HOLD}, before it can tell whether they stand"
    )]
    HeldBack(usize),
    /// Channel `0` states a kept span: it was moved or cut, or the recording merges several
    /// sources. The declaration fixed each kept span before the length was known, and the content
    /// id pins it, so a file cut off before them has no footer that would hold. Its sources make
    /// it again.
    #[error(
        "channel {0} states the span it keeps, as a moved, trimmed or merged recording does, so \
         it isn't repaired: make it again from its sources"
    )]
    Shaped(String),
    /// A gap record in the bytes repair keeps reaches its channel's end and ends inside the
    /// length repair finishes at: the header can't leave it out, and repair can't take the
    /// record out of the bytes it keeps. Re-cut the file instead (`Recutter`), which writes it
    /// again without the record.
    #[error(
        "channel {channel}: the gap from {from} to {to} reaches past the end, {end}, and ends \
         inside the length, {length}, and its record lies before the cut, which repair keeps: \
         re-cut the file instead"
    )]
    GapRecordKept {
        channel: String,
        from: i64,
        to: i64,
        end: i64,
        length: i64,
    },
    /// An auxiliary record lies before the cut, in the bytes repair keeps, and a tool that writes
    /// a recording again drops every one (FORMAT.md, "Records"). Re-cut the file instead
    /// (`Recutter`), which writes it again without the record.
    #[error(
        "an auxiliary record, of kind {kind}, lies at byte {at}, before the cut, which repair \
         keeps: re-cut the file instead"
    )]
    AuxiliaryKept { kind: u8, at: u64 },
    /// The file ends with a trailer of this major version whose footer ends where it starts, as
    /// a finished file does, yet its records stop before its footer: it is finished and damaged,
    /// not cut off, and finishing it again would drop what follows.
    #[error(
        "the file is finished, its footer and trailer whole, but its records stop at byte {at}: \
         it is damaged, not cut off"
    )]
    Damaged { at: u64 },
    #[error(transparent)]
    Rewrite(#[from] Rewrite),
    #[error(transparent)]
    Write(#[from] WriteError),
}

impl RepairError {
    /// Whether what the file holds can still be finished, by a re-cut (`Recutter`): repair keeps
    /// the bytes before its cut, and something in them can't stay in a finished file, or it can't
    /// tell where to cut.
    pub fn recuts(&self) -> bool {
        matches!(
            self,
            Self::Overview
                | Self::OperandsApart { .. }
                | Self::Uncovered { .. }
                | Self::HeldBack(_)
                | Self::GapRecordKept { .. }
                | Self::AuxiliaryKept { .. }
        )
    }
}

/// What repair comes to: keep the file's first `keep` bytes, then append `tail`. The annotations
/// it keeps are in the copy's parts: `Footer::each_generated_line` reads them back a part at a
/// time.
pub struct Repaired {
    pub keep: u64,
    pub tail: Vec<u8>,
    pub header: Header,
    /// The annotation records after the cut whose line breaks a rule ANNOTATIONS.md gives a
    /// generator's line, each as its generator and the rule: repair leaves them out of what it
    /// writes again and of the length the marks set.
    pub left_out: Vec<String>,
    /// For each generator whose lines written again held a key or a `measure` this version
    /// doesn't know, which a later minor version may add, a note naming what repair carried, as
    /// `Recutter::carried` gives them.
    pub carried: Vec<String>,
    /// For each operand of a derived channel that held samples past its partner's last, how many
    /// went with the cut, as `Recutter::trimmed` gives them.
    pub trimmed: Vec<String>,
    /// What the hand-written file of the bundle the file held says of its own, which repair doesn't
    /// carry, as `annotations::hand_written_holds` names it: a cut inside the footer leaves the
    /// bundle whole.
    pub hand_written: Vec<String>,
}

/// The records of a file read in order that a repair or a re-cut may still drop: those after its
/// latest known-through record, or, before any, for a repair, those after the last record at which
/// every derived channel's operands hold as many samples. What it holds back it gives up, in order,
/// once a later record shows it stands. It holds at most `HOLD` bytes of what it decoded: a
/// writer's file holds back a flush interval, or one block of a derived channel's operand.
pub(crate) struct Hold {
    held: Vec<(u64, Event)>,
    /// About the bytes `held` takes in memory.
    bytes: usize,
    known: bool,
    /// Each derived channel's operands, by channel.
    pairs: Vec<(usize, usize)>,
    /// Each channel's samples in the blocks taken, held back or not.
    counts: Vec<u64>,
}

impl Hold {
    pub fn new(d: &Declaration) -> Self {
        Self {
            held: Vec::new(),
            bytes: 0,
            known: false,
            // A derived channel this version can't compute pairs nothing: repair and the
            // re-cutter refuse its file once they come to write it.
            pairs: overview::rules(&d.channels, &d.derived)
                .into_iter()
                .flatten()
                .map(|(a, b, _)| (a, b))
                .collect(),
            counts: vec![0; d.channels.len()],
        }
    }

    /// One that gives up every record until a known-through record comes, for a re-cut, which
    /// itself trims the operands.
    pub fn after_known(d: &Declaration) -> Self {
        Self {
            pairs: Vec::new(),
            ..Self::new(d)
        }
    }

    /// The record at `at` read as `event`: the records that now stand, in order. Past `HOLD`
    /// bytes held back, the bytes held.
    pub fn take(&mut self, at: u64, event: Event) -> Result<Vec<(u64, Event)>, usize> {
        let mut stands = matches!(event, Event::KnownThrough { .. } | Event::Footer(_));
        if let Event::Block(b) = &event
            && let BlockChannel::Analog { values, .. } = &b.data
        {
            self.counts[b.head.channel as usize] += values.len() as u64;
        }
        if matches!(event, Event::KnownThrough { .. }) {
            self.known = true;
        }
        self.bytes += held_size(&event);
        self.held.push((at, event));
        if !self.known {
            stands |= self
                .pairs
                .iter()
                .all(|&(a, b)| self.counts[a] == self.counts[b]);
        }
        if stands {
            self.bytes = 0;
            Ok(std::mem::take(&mut self.held))
        } else if self.bytes > HOLD {
            Err(self.bytes)
        } else {
            Ok(Vec::new())
        }
    }

    /// The records held back when the file ends: they go.
    pub fn dropped(self) -> Vec<(u64, Event)> {
        self.held
    }
}

/// A table as repair keeps it: the page its entries make due waits until the file shows it.
impl<R: Row> Follow<R> {
    /// The file's page record at `at`, `len` bytes, which the reader has held to the one due. A
    /// table's last pages are a finish's, which repair writes again.
    fn page_at(&mut self, at: u64, len: u32) -> Result<(), RepairError> {
        let due = self.due.take().ok_or(RepairError::Overview)?;
        if due.record.len() != len as usize {
            return Err(RepairError::Overview);
        }
        self.due = self.table.placed(&due, at);
        self.drain();
        Ok(())
    }

    /// Writes what is due, then the table's last pages, to `tail` at `keep`.
    fn finish(&mut self, inline: u64, tail: &mut Vec<u8>, keep: u64) {
        self.finish_due(tail, keep);
        let mut due = self.table.finish_next(inline);
        loop {
            while let Some(d) = due {
                let at = keep + tail.len() as u64;
                tail.extend_from_slice(&d.record);
                due = self.table.placed(&d, at);
            }
            due = self.table.finish_next(inline);
            if due.is_none() {
                return;
            }
        }
    }
}

enum Data {
    Digital {
        initial: bool,
        edges: u64,
        gaps: Vec<Gap>,
        /// Each gap's `to` on the axis.
        gap_ends: Vec<i64>,
        /// The gaps the list holds: those whose ends a block read holds.
        listed: usize,
        /// The level after the last block: its start's, through its edges and gap ends.
        level: bool,
        list: Follow<Gap>,
    },
    Analog {
        count: u64,
        runs: Vec<Break>,
        list: Follow<Break>,
    },
}

struct Chan {
    hasher: ChannelHasher,
    map: Mapping,
    start: i64,
    next_start: i64,
    blocks: Follow<BlockRow>,
    blocks_count: u64,
    data: Data,
}

struct OChan {
    column: Column,
    levels: Vec<Option<Follow<OverviewRow>>>,
}

struct State {
    declaration: Declaration,
    chans: Vec<Chan>,
    ochans: Vec<OChan>,
    pairs: Vec<Pair>,
    operand_of: Vec<Vec<usize>>,
    /// Each channel's partners among the derived channels' operands, which end where it does.
    partners: Vec<Vec<usize>>,
    known: Option<i64>,
    /// The overview the content gives, which the file's overview blocks are held to.
    tracks: Tracks,
}

impl State {
    fn new(d: Declaration) -> Result<Self, String> {
        if let Some(o) = (0..d.channels.len() + d.derived.len()).find(|&o| !d.available(o)) {
            return Err(format!(
                "channel {o} is unavailable to this version, which can't write it again"
            ));
        }
        let mut chans = Vec::with_capacity(d.channels.len());
        for (c, channel) in d.channels.iter().enumerate() {
            let (Some(hasher), Some(map), Some(start)) =
                (ChannelHasher::declared(&d, c), d.mapping(c), d.start(c))
            else {
                return Err(format!("channel {c} has no mapping to the axis"));
            };
            let digital = matches!(channel.data, DeclaredKind::Digital { .. });
            chans.push(Chan {
                hasher,
                map,
                start,
                next_start: 0,
                blocks: Follow::new(c as u32, Table::Blocks, digital),
                blocks_count: 0,
                data: match &channel.data {
                    DeclaredKind::Digital { initial } => Data::Digital {
                        initial: *initial,
                        edges: 0,
                        gaps: Vec::new(),
                        gap_ends: Vec::new(),
                        listed: 0,
                        level: *initial,
                        list: Follow::new(c as u32, Table::Gaps, true),
                    },
                    DeclaredKind::Analog { .. } => Data::Analog {
                        count: 0,
                        runs: Vec::new(),
                        list: Follow::new(c as u32, Table::Breaks, false),
                    },
                    // Unavailable, which was refused above.
                    DeclaredKind::Other { .. } => {
                        return Err(format!(
                            "channel {c} is unavailable to this version, which can't write it again"
                        ));
                    }
                },
            });
        }
        let columns = overview::columns(&d.channels, &d.derived);
        let ochans = columns
            .iter()
            .map(|&column| OChan {
                column,
                levels: Vec::new(),
            })
            .collect();
        let products = overview::products(&d.channels, &d.derived);
        let mut operand_of = vec![Vec::new(); d.channels.len()];
        for (k, &(a, b, _)) in products.iter().enumerate() {
            operand_of[a].push(k);
            if b != a {
                operand_of[b].push(k);
            }
        }
        Ok(Self {
            pairs: Pair::of(&d.channels, &d.derived),
            partners: groups(d.channels.len(), &products),
            tracks: Tracks::of(&d, &columns),
            declaration: d,
            chans,
            ochans,
            operand_of,
            known: None,
        })
    }

    /// An overview block record of overview channel `o` comes that the content has settled no
    /// block for: a writer's finish closed the channel where its blocks end and then ended its
    /// ladder, whose last blocks follow. It ends here as it did there.
    fn end_ladder(&mut self, o: usize) {
        let (a, b) = match o.checked_sub(self.chans.len()) {
            None => (o, o),
            Some(d) => {
                let [(a, _), (b, _)] = self.pairs[d].operands;
                (a, b)
            }
        };
        let length = self.chans[a].next_start;
        if length > 0
            && length == self.chans[b].next_start
            && self.known.is_none_or(|k| k <= length)
        {
            self.tracks.end(o, length);
        }
    }

    fn known_of(&self, o: usize) -> i64 {
        let k = self.known.unwrap_or(0);
        match self.chans.get(o) {
            Some(ch) => ch.next_start.max(k),
            None => {
                let [(a, _), (b, _)] = &self.pairs[o - self.chans.len()].operands;
                self.known_of(*a).min(self.known_of(*b))
            }
        }
    }

    /// Overview channel `o` settles to where it is known.
    fn settle(&mut self, o: usize) {
        self.tracks.settle(o, self.known_of(o));
    }

    /// Writes every overview block of overview channel `o` the content settles and the file lacks,
    /// in order, to `tail` at `keep`, each with its row and the pages that come due.
    fn write_expected(
        &mut self,
        o: usize,
        tail: &mut Vec<u8>,
        keep: u64,
    ) -> Result<(), RepairError> {
        while let Some(s) = self.tracks.next(o) {
            let levels = &mut self.ochans[o].levels;
            if levels.len() <= s.li {
                levels.resize_with(s.li + 1, || None);
            }
            let follow = levels[s.li]
                .get_or_insert_with(|| Follow::new(o as u32, Table::Level(s.shift), false));
            // A page the bytes kept made due comes before the level's next overview block.
            follow.finish_due(tail, keep);
            let at = keep + tail.len() as u64;
            let frame = compress(&s.raw, OVERVIEW_BLOCK_LEVEL).map_err(WriteError::from)?;
            let head = OverviewHead {
                channel: o as u32,
                shift: s.shift,
                k: s.k,
                n: s.n,
            };
            record::write(tail, Kind::OverviewBlock, &[&head.to_bytes(), &frame]);
            follow.push(OverviewRow {
                offset: at + (record::PAYLOAD_AT + OverviewHead::LEN) as u64,
                length: frame.len() as u32,
                decoded_length: s.raw.len() as u32,
                n: s.n,
            });
            follow.finish_due(tail, keep);
        }
        Ok(())
    }

    /// Channel `c`'s overview channels: its own, and each derived channel's it is an operand of.
    fn overviews_of(&self, c: usize) -> Vec<usize> {
        let derived = self.operand_of[c].iter().map(|d| self.chans.len() + d);
        std::iter::once(c).chain(derived).collect()
    }
}

/// Reads a cut-off file in order, its bytes fed as they come, and works out its footer.
pub struct Repairer {
    reader: Reader,
    level: i32,
    hold: Option<Hold>,
    state: Option<State>,
    /// Whether any annotation is kept.
    annotated: bool,
    /// The latest start among the annotations kept.
    latest_annotation: Option<i64>,
    /// Held to the declaration's channels once it is read.
    lines: Option<Lines>,
    left_out: Vec<String>,
    /// What the lines written again held that this version doesn't know, by generator.
    carried: BTreeMap<String, Carried>,
    bundle: Option<Bundle>,
    /// A record that does not hold together: a derived channel's operands that don't pair.
    error: Option<RepairError>,
    /// Each generator's lines since its last part kept, in the order of its first annotation.
    generators: Vec<Pending>,
    parts: Follow<PartRow>,
    /// Where the file's finish began, at its first record only a finish writes, and the records
    /// from there on, which go as those after the cut do.
    finishing: Option<u64>,
    after: Vec<(u64, Event)>,
    /// Why the bytes before the cut can't be kept, found on the way: nothing after it is taken in.
    recut: Option<RepairError>,
    /// `Repaired::trimmed` and `Repaired::hand_written`, once the cut is known.
    trimmed: Vec<String>,
    hand_written: Vec<String>,
    /// Whether the file ends as a finished one does.
    tail: Tail,
}

impl Repairer {
    /// `level` is the zstd level for what repair writes.
    pub fn new(level: i32) -> Self {
        Self {
            reader: Reader::new(MAX_DECODED),
            level,
            hold: None,
            state: None,
            annotated: false,
            latest_annotation: None,
            lines: None,
            left_out: Vec::new(),
            carried: BTreeMap::new(),
            bundle: None,
            error: None,
            generators: Vec::new(),
            parts: Follow::new(0, Table::Parts, false),
            finishing: None,
            after: Vec::new(),
            recut: None,
            trimmed: Vec::new(),
            hand_written: Vec::new(),
            tail: Tail::default(),
        }
    }

    /// Bundles the annotations into the file, as the writer would have. A file that holds
    /// annotations needs one: a recording with them ends with them bundled.
    pub fn bundle(&mut self, bundle: Bundle) {
        self.bundle = Some(bundle);
    }

    /// What `Repaired::left_out` will hold: empty until `finish`, which alone knows where the
    /// cut falls. A record before the cut stays where it is, and the part after it covers it
    /// whatever it holds.
    pub fn left_out(&self) -> &[String] {
        &self.left_out
    }

    /// The file's next bytes, from its start. An error is one no re-cut mends: `finish` gives
    /// those one does (`RepairError::recuts`), once the file has shown it is cut off.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), RepairError> {
        self.tail.feed(bytes);
        self.reader.feed(bytes);
        while let Some(event) = self.reader.next_event()? {
            let at = self.reader.record_at();
            if let Event::Declaration(d) = &event {
                let version = self.reader.version().expect("the preamble comes first");
                if let Some(why) = Rewrite::of_minor(version.minor, DOING) {
                    return Err(why.into());
                }
                self.hold = Some(Hold::new(d));
                self.lines = Some(Lines::declared(d).carrying());
                match State::new((**d).clone()) {
                    Ok(state) => self.state = Some(state),
                    Err(e) => {
                        self.error.get_or_insert(RepairError::Decode(corrupt(e)));
                    }
                }
                continue;
            }
            if let Event::Skipped { kind } = event
                && let Some(why) = Rewrite::of_kind(kind, DOING)
            {
                return Err(why.into());
            }
            if self.recut.is_some() {
                continue;
            }
            if self.finishing.is_none() && finish_only(&event) {
                self.finishing = Some(at);
            }
            if self.finishing.is_some() {
                self.after.push((at, event));
                continue;
            }
            let Some(hold) = self.hold.as_mut() else {
                continue;
            };
            let stand = match hold.take(at, event) {
                Ok(stand) => stand,
                Err(held) => {
                    self.hold = None;
                    self.recut = Some(RepairError::HeldBack(held));
                    continue;
                }
            };
            for (at, event) in stand {
                if self.error.is_some() || self.recut.is_some() {
                    break;
                }
                match self.commit(at, event) {
                    Err(e) if e.recuts() => self.recut = Some(e),
                    done => self.error = done.err(),
                }
            }
        }
        match self.error.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// Generator `source`'s lines since its last part, met for the first time or not.
    fn generator(&mut self, source: &str) -> &mut Pending {
        let g = match self.generators.iter().position(|g| g.source == source) {
            Some(g) => g,
            None => {
                self.generators.push(Pending::new(source));
                self.generators.len() - 1
            }
        };
        &mut self.generators[g]
    }

    /// An annotation record kept: its line waits for a part.
    fn annotation(&mut self, a: record::Annotation) -> Result<(), RepairError> {
        let timebase = self.timebase();
        let span = placed_span(&a.line, timebase).map_err(|e| {
            corrupt(format!(
                "an annotation record of generator {:?}, which a part can't hold: {e}",
                a.source
            ))
        })?;
        let pending = self.generator(&a.source);
        if pending.part_len(a.line.len() + 1) > MAX_PART {
            return Err(RepairError::Uncovered {
                generator: a.source,
            });
        }
        pending.push(&a.line, span);
        self.latest_annotation = latest_start(self.latest_annotation, &a.line);
        self.annotated = true;
        Ok(())
    }

    /// A part kept where it lies, or written again after the cut: its row, and its lines where it
    /// stands alone. One that covers records takes the lines its generator held for it.
    fn part(&mut self, part: &Part, row: PartRow, covers: u64) {
        let pending = self.generator(&part.source);
        if covers > 0 {
            pending.take();
        }
        self.parts.push(row);
        for line in part.lines() {
            self.latest_annotation = latest_start(self.latest_annotation, line);
            self.annotated = true;
        }
    }

    fn timebase(&self) -> crate::model::Ratio {
        self.reader
            .declaration()
            .expect("records follow the declaration")
            .timebase
    }

    /// A record that stands: its content counts, and its overview blocks and pages are held to
    /// what that content gives.
    fn commit(&mut self, at: u64, event: Event) -> Result<(), RepairError> {
        match event {
            Event::Annotation(a) => return self.annotation(a),
            Event::Part { part, row, covers } => {
                self.part(&part, row, covers);
                return Ok(());
            }
            Event::Page { head, len } if head.table == Table::Parts.code() => {
                return self.parts.page_at(at, len);
            }
            _ => {}
        }
        let Some(s) = self.state.as_mut() else {
            return Ok(());
        };
        match event {
            Event::Gap { channel, gap } => {
                let ch = &mut s.chans[channel];
                if let Data::Digital { gaps, gap_ends, .. } = &mut ch.data {
                    // The reader holds a gap's ends inside the axis. Its list takes it with the
                    // block that holds its end.
                    let to = ch.map.axis(gap.to).unwrap_or(i64::MAX);
                    gaps.push(gap);
                    gap_ends.push(to);
                    if let Some(l) = s.tracks.ladder(channel) {
                        l.gap(gap, to);
                    }
                }
            }
            Event::Run { channel, run } => {
                // Its list takes it with the block that holds its first sample.
                if let Data::Analog { runs, .. } = &mut s.chans[channel].data {
                    runs.push(run);
                }
            }
            Event::UnreadBlock(_) | Event::UnreadOverviewBlock(_) => {
                return Err(corrupt("a block of a channel this version can't read").into());
            }
            Event::KnownThrough { tick } => {
                s.known = Some(tick);
                for o in 0..s.ochans.len() {
                    s.settle(o);
                }
            }
            Event::Block(block) => {
                let c = block.head.channel as usize;
                // An overview block came before the content settled it, which looked like the
                // channel's last.
                if (s.overviews_of(c).iter()).any(|&o| s.tracks.ends_at(o).is_some()) {
                    return Err(RepairError::Overview);
                }
                let stored = s.chans.len();
                let source = block.data.source_ticks().unwrap_or_default().to_vec();
                let ch = &mut s.chans[c];
                match (&block.data, &mut ch.data) {
                    (
                        BlockChannel::Digital { edges, initial, .. },
                        Data::Digital {
                            edges: n,
                            gaps,
                            gap_ends,
                            listed,
                            level,
                            list,
                            ..
                        },
                    ) => {
                        let l = s.tracks.ladder(c).expect("a ladder until the finish");
                        for (&k, &tick) in source.iter().zip(edges) {
                            ch.hasher.edge(k);
                            l.edge(k, tick);
                            *n += 1;
                        }
                        *level = level_after(
                            *initial,
                            &source,
                            gaps_ending_in(gaps, gap_ends, block.head.start, block.head.end),
                        );
                        while *listed < gaps.len() && gap_ends[*listed] < block.head.end {
                            list.push(gaps[*listed]);
                            *listed += 1;
                        }
                    }
                    (
                        BlockChannel::Analog {
                            values,
                            first_index,
                        },
                        Data::Analog { count, runs, list },
                    ) => {
                        let to = *first_index + values.len() as u64;
                        let from = runs.partition_point(|r| r.index < (*first_index).max(1));
                        for r in runs[from..].iter().take_while(|r| r.index < to) {
                            list.push(*r);
                        }
                        for (index, value) in (*first_index..).zip(values.iter()) {
                            let tick = self.reader.sample_axis_tick(c, index).ok_or_else(|| {
                                corrupt(format!(
                                    "channel {c}: sample {index} has no place on the axis"
                                ))
                            })?;
                            ch.hasher.sample(value);
                            s.tracks
                                .ladder(c)
                                .expect("a ladder until the finish")
                                .sample(tick, value);
                            for i in 0..s.operand_of[c].len() {
                                let d = s.operand_of[c][i];
                                if let Some(p) = s.pairs[d].take(c, value) {
                                    s.tracks
                                        .ladder(stored + d)
                                        .expect("a ladder until the finish")
                                        .sample(tick, p);
                                }
                            }
                            *count += 1;
                        }
                    }
                    _ => unreachable!("blocks follow the declaration"),
                }
                let ch = &mut s.chans[c];
                ch.next_start = block.head.end;
                ch.blocks_count += 1;
                ch.blocks.push(BlockRow {
                    start: block.head.start,
                    offset: block.frame_offset,
                    length: block.frame_len,
                    decoded_length: block.head.decoded_length,
                    word: block.head.word,
                });
                for o in s.overviews_of(c) {
                    s.settle(o);
                }
            }
            Event::OverviewBlock { head, frame, .. } => {
                let o = head.channel as usize;
                let mut next = s.tracks.next_of(o, head.shift);
                if matches!(next, Ok(None)) {
                    s.end_ladder(o);
                    next = s.tracks.next_of(o, head.shift);
                }
                let want = (next.ok().flatten())
                    .filter(|w| (w.k, w.n) == (head.k, head.n))
                    .ok_or(RepairError::Overview)?;
                let oc = &mut s.ochans[o];
                if !inflate_limited(&frame, want.raw.len(), MAX_DECODED)
                    .is_ok_and(|raw| oc.column.alike(&raw, &want.raw))
                {
                    return Err(RepairError::Overview);
                }
                let levels = &mut oc.levels;
                if levels.len() <= want.li {
                    levels.resize_with(want.li + 1, || None);
                }
                levels[want.li]
                    .get_or_insert_with(|| Follow::new(o as u32, Table::Level(head.shift), false))
                    .push(OverviewRow {
                        offset: at + (record::PAYLOAD_AT + OverviewHead::LEN) as u64,
                        length: frame.len() as u32,
                        decoded_length: want.raw.len() as u32,
                        n: head.n,
                    });
            }
            Event::Page { head, len } => {
                let c = head.channel as usize;
                match head.table {
                    0 => s.chans[c].blocks.page_at(at, len)?,
                    1 => {
                        let oc = &mut s.ochans[c];
                        let li = oc
                            .levels
                            .iter()
                            .position(|l| {
                                l.as_ref()
                                    .is_some_and(|l| l.table.table() == Table::Level(head.shift))
                            })
                            .ok_or(RepairError::Overview)?;
                        oc.levels[li].as_mut().expect("found").page_at(at, len)?;
                    }
                    _ => match &mut s.chans[c].data {
                        Data::Digital { list, .. } => list.page_at(at, len)?,
                        Data::Analog { list, .. } => list.page_at(at, len)?,
                    },
                }
            }
            Event::Footer(_) => return Err(RepairError::Finished),
            // An optional record was refused as it came.
            Event::Skipped { kind } => return Err(RepairError::AuxiliaryKept { kind, at }),
            Event::Declaration(_)
            | Event::Annotation(_)
            | Event::Part { .. }
            | Event::Bundle(_) => {}
        }
        Ok(())
    }

    /// No more bytes come: the footer for what was read.
    pub fn finish(mut self) -> Result<Repaired, RepairError> {
        let (mut state, keep, again) = self.after_cut()?;
        let d = state.declaration.clone();
        let kept_records = self.take_again(&mut state, &again);
        let length = self.length(&state, &again)?;
        let mut bundling = self.bundling(&d, &again)?;
        let ends = Self::ends(&state, &d, &kept_records, length)?;
        let mut tail = Appended {
            keep,
            bytes: Vec::new(),
        };
        self.write_again(&mut state, &d, again, &ends, length, &mut tail)?;
        self.close_at(&mut state, &ends, length, &mut tail)?;
        let (strips, ladders) = Self::last_overview(&mut state, length, &mut tail)?;
        self.last_parts(&mut bundling, &mut tail)?;
        let header = self.header(&mut state, &d, length, &ends, &ladders, &mut tail)?;
        self.bundle_and_footer(header, bundling, &state, &strips, &ladders, tail)
    }

    /// Refuses a file that isn't cut off, or whose state the repair can't finish; else the state
    /// read, where the cut falls, and the records after it that stand, to write again.
    fn after_cut(&mut self) -> Result<(State, u64, Vec<Again>), RepairError> {
        let Ending::CutOff { at: end_at } = self.reader.end()? else {
            return Err(RepairError::Finished);
        };
        if self.tail.finished() {
            return Err(RepairError::Damaged { at: end_at });
        }
        let state = self.state.take().ok_or(RepairError::NoDeclaration)?;
        if let Some(c) = state
            .declaration
            .channels
            .iter()
            .find(|c| !c.shaping.is_whole())
        {
            return Err(RepairError::Shaped(c.name.clone()));
        }
        if let Some(e) = self.recut.take() {
            return Err(e);
        }
        let mut dropped = self.hold.take().map(Hold::dropped).unwrap_or_default();
        let keep = dropped
            .first()
            .map(|&(at, _)| at)
            .or(self.finishing)
            .unwrap_or(end_at);
        dropped.append(&mut self.after);
        if state.known.is_none() {
            let kept: Vec<i64> = state.chans.iter().map(|c| c.next_start).collect();
            let mut ends = kept.clone();
            let mut samples: Vec<u64> = (state.chans.iter())
                .map(|c| match c.data {
                    Data::Analog { count, .. } => count,
                    Data::Digital { .. } => 0,
                })
                .collect();
            for (_, event) in &dropped {
                if let Event::Block(b) = event {
                    let c = b.head.channel as usize;
                    ends[c] = b.head.end;
                    if let BlockChannel::Analog { values, .. } = &b.data {
                        samples[c] += values.len() as u64;
                    }
                }
            }
            if kept_ends(&ends, &state.partners) != kept {
                return Err(RepairError::OperandsApart { at: keep });
            }
            self.trimmed = trimmed_notes(&state.declaration, &samples, &state.partners);
        }
        // What stands after the cut, to write again in the order it came: annotation records
        // whose line checks, parts that stand alone, and gap records whose `from` maps before the
        // tick their channel is known through.
        let mut again: Vec<Again> = Vec::new();
        for (_, event) in dropped {
            match event {
                Event::Annotation(a) => {
                    let checked = self
                        .lines
                        .as_mut()
                        .map_or(Ok(Carried::new()), |l| l.take_line(&a.source, &a.line));
                    match checked {
                        Ok(carried) => {
                            if !carried.is_empty() {
                                self.carried
                                    .entry(a.source.clone())
                                    .or_default()
                                    .extend(carried);
                            }
                            again.push(Again::Annotation(a));
                        }
                        Err(why) => self
                            .left_out
                            .push(format!("generator {:?}: {why}", a.source)),
                    }
                }
                Event::Part {
                    part, covers: 0, ..
                } => again.push(Again::Part(part)),
                Event::Bundle(payload) => {
                    let files = parse_bundle(&payload, crate::inflate::inflate)?;
                    self.hand_written = held_by_hand(&files);
                }
                Event::Gap { channel, gap } => {
                    let ch = &state.chans[channel];
                    let known = state.known.unwrap_or(ch.next_start);
                    if ch.map.axis(gap.from).is_some_and(|t| t < known) {
                        again.push(Again::Gap(channel, gap));
                    }
                }
                _ => {}
            }
        }
        Ok((state, keep, again))
    }

    /// Takes in what is written again: each gap after the cut onto its channel, and the latest
    /// annotation's start. Gives each digital channel's count of gap records in the bytes kept,
    /// from before those joined.
    fn take_again(&mut self, state: &mut State, again: &[Again]) -> Vec<usize> {
        let kept_records: Vec<usize> = state
            .chans
            .iter()
            .map(|ch| match &ch.data {
                Data::Digital { gaps, .. } => gaps.len(),
                Data::Analog { .. } => 0,
            })
            .collect();
        for a in again {
            match a {
                Again::Annotation(a) => {
                    self.latest_annotation = latest_start(self.latest_annotation, &a.line)
                }
                Again::Part(p) => {
                    for line in p.lines() {
                        self.latest_annotation = latest_start(self.latest_annotation, line);
                    }
                }
                Again::Gap(c, gap) => {
                    // A loss the recorder had begun to report: its channel ends at its `from`.
                    let to = state.chans[*c].map.axis(gap.to).unwrap_or(i64::MAX);
                    if let Data::Digital { gaps, gap_ends, .. } = &mut state.chans[*c].data {
                        gap_ends.push(to);
                        gaps.push(*gap);
                    }
                }
            }
        }
        kept_records
    }

    /// The length the file is repaired to; refused where nothing gives one.
    fn length(&self, state: &State, again: &[Again]) -> Result<i64, RepairError> {
        let any_block = state.chans.iter().any(|c| c.blocks_count > 0);
        let any_annotation = self.annotated
            || again
                .iter()
                .any(|a| matches!(a, Again::Annotation(_) | Again::Part(_)));
        // FORMAT.md's step 1. With none of the three the length below comes to 0, which refuses
        // the file too.
        if !any_block && state.known.is_none() && !any_annotation {
            return Err(RepairError::NoBlock);
        }
        let last_end = state.chans.iter().map(|c| c.next_start).max().unwrap_or(0);
        let length = repaired_length(state.known.unwrap_or(last_end), self.latest_annotation);
        if length < 1 {
            return Err(RepairError::NoBlock);
        }
        Ok(length)
    }

    fn bundling(&mut self, d: &Declaration, again: &[Again]) -> Result<Bundling, RepairError> {
        // The generators kept, those after the cut among them, which the bundle names.
        let mut generators = self.generators.clone();
        for a in again {
            let source = match a {
                Again::Annotation(a) => &a.source,
                Again::Part(p) => &p.source,
                Again::Gap(..) => continue,
            };
            if !generators.iter().any(|g| &g.source == source) {
                generators.push(Pending::new(source));
            }
        }
        let records = !generators.is_empty();
        Ok(Bundling::of(
            self.bundle.take(),
            &generators,
            records,
            d.timebase,
        )?)
    }

    /// Where each channel ends and the gaps it keeps; refused where a gap record the bytes kept
    /// hold would have to go.
    fn ends(
        state: &State,
        d: &Declaration,
        kept_records: &[usize],
        length: i64,
    ) -> Result<Ends, RepairError> {
        // Each digital channel is known to the source tick at the latest known-through tick, or,
        // with none, at its own last block's end, or its start with no block.
        let known_to: Vec<i64> = state
            .chans
            .iter()
            .map(|ch| match (state.known, ch.blocks_count) {
                (Some(k), _) => ch.map.first_at(k).max(ch.start),
                (None, 0) => ch.start,
                (None, _) => ch.map.first_at(ch.next_start).max(ch.start),
            })
            .collect();
        // The gaps each channel's end keeps: those that end before it.
        let kept_gaps: Vec<usize> = state
            .chans
            .iter()
            .zip(&known_to)
            .map(|(ch, &last)| match &ch.data {
                Data::Digital { gaps, .. } => {
                    gaps.iter().position(|g| g.to >= last).unwrap_or(gaps.len())
                }
                Data::Analog { .. } => 0,
            })
            .collect();
        // A gap the end leaves out whose `to` maps before the length can't stay in the file
        // (FORMAT.md, "Gap and run records"), and one in the bytes kept can't go.
        for (c, ch) in state.chans.iter().enumerate() {
            let Data::Digital { gaps, .. } = &ch.data else {
                continue;
            };
            let Some(first_out) = gaps.get(kept_gaps[c]) else {
                continue;
            };
            let kept_out = gaps.get(kept_gaps[c]..kept_records[c]).unwrap_or_default();
            if let Some(g) = kept_out
                .iter()
                .find(|g| ch.map.axis(g.to).is_some_and(|t| t < length))
            {
                return Err(RepairError::GapRecordKept {
                    channel: d.channels[c].name.clone(),
                    from: g.from,
                    to: g.to,
                    end: first_out.from.min(known_to[c]),
                    length,
                });
            }
        }
        Ok(Ends {
            known_to,
            kept_gaps,
        })
    }

    /// What the content settled and the file lacks, as a writer's queue would hold it; then each
    /// record after the cut that stands.
    fn write_again(
        &mut self,
        state: &mut State,
        d: &Declaration,
        again: Vec<Again>,
        ends: &Ends,
        length: i64,
        tail: &mut Appended,
    ) -> Result<(), RepairError> {
        for o in 0..state.ochans.len() {
            state.write_expected(o, &mut tail.bytes, tail.keep)?;
        }
        for a in again {
            match a {
                // Its generator's part goes where the writer puts one: before a line it can't
                // take, and after the one that fills it.
                Again::Annotation(a) => {
                    let source = a.source.clone();
                    if self.generator(&source).part_len(a.line.len() + 1) > MAX_PART {
                        self.write_pending(&source, &mut tail.bytes, tail.keep)?;
                    }
                    record::write(&mut tail.bytes, Kind::Annotation, &[&a.to_payload()]);
                    self.annotation(a)?;
                    if self.generator(&source).lines.len() >= PART_TARGET {
                        self.write_pending(&source, &mut tail.bytes, tail.keep)?;
                    }
                }
                Again::Part(part) => {
                    // The generator's records since its last part go in a part of their own
                    // first, so this one still covers none.
                    self.write_pending(&part.source, &mut tail.bytes, tail.keep)?;
                    let span = part
                        .span(d.timebase)
                        .map_err(|e| corrupt(format!("an annotation part: {e}")))?;
                    let row = write_part_record(
                        &mut tail.bytes,
                        tail.keep,
                        &part.to_raw(),
                        span,
                        self.level,
                    )?;
                    self.part(&part, row, 0);
                    self.parts.finish_due(&mut tail.bytes, tail.keep);
                }
                Again::Gap(c, gap) => {
                    // A gap that reaches the channel's end ends it at its `from` either way, and
                    // its record stays only where its `to` maps at or past the length (FORMAT.md,
                    // "Gap and run records").
                    let inside = gap.to >= ends.known_to[c]
                        && state.chans[c].map.axis(gap.to).is_some_and(|t| t < length);
                    if !inside {
                        record::write(
                            &mut tail.bytes,
                            Kind::Gap,
                            &[&record::gap_bytes(c as u32, gap)],
                        );
                    }
                }
            }
        }
        Ok(())
    }

    /// Each channel's gaps to the end, its last block to the length and the overview blocks it
    /// settles, then the known-through record a writer's finish writes there.
    fn close_at(
        &self,
        state: &mut State,
        ends: &Ends,
        length: i64,
        tail: &mut Appended,
    ) -> Result<(), RepairError> {
        for (c, &kept) in ends.kept_gaps.iter().enumerate() {
            if let Data::Digital { listed, gaps, .. } = &state.chans[c].data
                && *listed > kept
            {
                return Err(corrupt(format!(
                    "channel {c}: the end leaves out the gap from {}, whose block was written",
                    gaps[kept].from
                ))
                .into());
            }
            if let Data::Digital { gaps, .. } = &state.chans[c].data
                && let Some(g) = gaps.get(kept)
                && let Some(l) = state.tracks.ladder(c)
            {
                l.forget_gaps(g.from);
            }
        }
        // Each channel's block from its last one's end to the length, as a writer's finish closes
        // them, each followed by the overview blocks it settles.
        let level = self.level;
        for c in 0..state.chans.len() {
            let ch = &mut state.chans[c];
            if ch.next_start >= length {
                continue;
            }
            // A page the bytes kept made due comes before the block that closes the channel.
            ch.blocks.finish_due(&mut tail.bytes, tail.keep);
            let word = match &ch.data {
                Data::Digital { level: true, .. } => LEVEL_BIT,
                _ => 0,
            };
            let frame = compress(&[], level).map_err(WriteError::from)?;
            let head = BlockHead {
                channel: c as u32,
                start: ch.next_start,
                end: length,
                word,
                decoded_length: 0,
            };
            let at = tail.at();
            record::write(&mut tail.bytes, Kind::Block, &[&head.to_bytes(), &frame]);
            ch.blocks.push(BlockRow {
                start: head.start,
                offset: at + (record::PAYLOAD_AT + BlockHead::LEN) as u64,
                length: frame.len() as u32,
                decoded_length: 0,
                word,
            });
            ch.blocks.finish_due(&mut tail.bytes, tail.keep);
            ch.blocks_count += 1;
            ch.next_start = length;
            if let Data::Digital {
                gaps, listed, list, ..
            } = &mut ch.data
            {
                list.finish_due(&mut tail.bytes, tail.keep);
                while *listed < ends.kept_gaps[c] {
                    list.push(gaps[*listed]);
                    *listed += 1;
                    list.finish_due(&mut tail.bytes, tail.keep);
                }
            }
            for o in state.overviews_of(c) {
                state.settle(o);
                state.write_expected(o, &mut tail.bytes, tail.keep)?;
            }
        }
        // The known-through record a writer's finish writes at the length, after the closes.
        if state.known.is_some_and(|k| length > k) {
            record::write(
                &mut tail.bytes,
                Kind::KnownThrough,
                &[&record::known_through_bytes(length)],
            );
        }
        Ok(())
    }

    /// Each ladder's strip and its levels in overview blocks.
    fn last_overview(
        state: &mut State,
        length: i64,
        tail: &mut Appended,
    ) -> Result<(Vec<Level>, Vec<Vec<u8>>), RepairError> {
        // Each ladder ends at the length, unless the file holds a finish that ended it elsewhere.
        let mut strips = Vec::with_capacity(state.ochans.len());
        let mut ladders = Vec::with_capacity(state.ochans.len());
        for o in 0..state.ochans.len() {
            if state.tracks.ends_at(o).unwrap_or(length) != length {
                return Err(RepairError::Overview);
            }
            state.tracks.end(o, length);
            state.write_expected(o, &mut tail.bytes, tail.keep)?;
            let (strip, levels) =
                (state.tracks.take_end(o)).expect("every block it owed is written");
            strips.push(strip);
            ladders.push(levels);
        }
        Ok((strips, ladders))
    }

    fn last_parts(
        &mut self,
        bundling: &mut Bundling,
        tail: &mut Appended,
    ) -> Result<(), RepairError> {
        // Each generator's records since its last part, in parts, in the order of its first
        // annotation; then the parts a bundle of given files holds.
        for g in 0..self.generators.len() {
            let source = self.generators[g].source.clone();
            self.write_pending(&source, &mut tail.bytes, tail.keep)?;
        }
        if let Bundling::Files { parts, .. } = bundling {
            for (raw, span) in std::mem::take(parts) {
                let row = write_part_record(&mut tail.bytes, tail.keep, &raw, span, self.level)?;
                self.parts.push(row);
                self.parts.finish_due(&mut tail.bytes, tail.keep);
            }
        }
        Ok(())
    }

    /// The footer's header, each table's last pages written as each channel's entry is built.
    fn header(
        &mut self,
        state: &mut State,
        d: &Declaration,
        length: i64,
        ends: &Ends,
        ladders: &[Vec<u8>],
        tail: &mut Appended,
    ) -> Result<Header, RepairError> {
        // Each channel's end, gaps and runs; each table's last pages.
        let mut digests = Vec::with_capacity(state.chans.len());
        let mut channels = Vec::with_capacity(state.chans.len());
        for (c, (ch, declared)) in state.chans.iter_mut().zip(&d.channels).enumerate() {
            ch.blocks.finish(0, &mut tail.bytes, tail.keep);
            let ended = match (&mut ch.data, &declared.data) {
                (
                    Data::Digital {
                        initial,
                        edges,
                        gaps,
                        list,
                        ..
                    },
                    DeclaredKind::Digital { .. },
                ) => {
                    // A gap that reaches the end ends what is known at its `from`, unless that
                    // lies past the end too: a recorder can learn of a loss before it writes the
                    // block the loss starts in.
                    let last = ends.known_to[c];
                    let kept = ends.kept_gaps[c];
                    let end = gaps.get(kept).map_or(last, |g| g.from.min(last));
                    list.finish(INLINE_LIST as u64, &mut tail.bytes, tail.keep);
                    let gaps = gaps[..kept].to_vec();
                    Ended::Digital {
                        initial: *initial,
                        end,
                        edges: *edges,
                        listed: hash::gaps_listed(&gaps),
                        inline: gaps,
                    }
                }
                (Data::Analog { count, runs, list }, DeclaredKind::Analog { coding, .. }) => {
                    list.finish(INLINE_LIST as u64, &mut tail.bytes, tail.keep);
                    let runs: Vec<Break> =
                        runs.iter().copied().filter(|r| r.index < *count).collect();
                    let breaks = runs.get(1..).unwrap_or_default().to_vec();
                    Ended::Analog {
                        first: runs.first().map_or(0, |r| r.tick),
                        count: *count,
                        lost: (runs.first().map_or(0, |r| r.lost), 0),
                        coding: *coding,
                        listed: hash::breaks_listed(&breaks),
                        inline: breaks,
                    }
                }
                _ => unreachable!("channels follow the declaration"),
            };
            let levels = level_list(&state.ochans[c].levels, &ladders[c], length);
            let (entry, digest) =
                channel_entry(declared, ch.hasher.clone(), ended, ch.blocks_count, levels);
            channels.push(entry);
            digests.push(digest);
        }
        digests.extend(d.derived.iter().map(hash::derived_digest));
        for oc in &mut state.ochans {
            for follow in oc.levels.iter_mut().flatten() {
                follow.finish(0, &mut tail.bytes, tail.keep);
            }
        }
        self.parts.finish(0, &mut tail.bytes, tail.keep);
        let stored = state.chans.len();
        let derived = d
            .derived
            .iter()
            .enumerate()
            .map(|(k, x)| DerivedHeader {
                name: x.name.clone(),
                unit: x.unit.clone(),
                op: x.op.clone(),
                operands: x.operands.clone(),
                params: x.params.clone(),
                significant: x.significant,
                requires: x.requires.clone(),
                overview_blocks: level_list(
                    &state.ochans[stored + k].levels,
                    &ladders[stored + k],
                    length,
                ),
            })
            .collect();
        let header = Header {
            timebase: d.timebase,
            length,
            channels,
            derived,
            sources: d.sources.clone(),
            title: d.title.clone(),
            meta: d.meta.clone(),
            content_id: hash::content_id(d.timebase, length, &digests),
            overview_shift: d.overview_shift,
            requires: Vec::new(),
            annotation_parts: {
                let parts = self.parts.table.count();
                (parts > 0).then_some(parts)
            },
            auxiliary: None,
        };
        check_header(&header)?;
        Ok(header)
    }

    /// The annotation bundle where there is one, then the footer and the trailer.
    fn bundle_and_footer(
        self,
        header: Header,
        bundling: Bundling,
        state: &State,
        strips: &[Level],
        ladders: &[Vec<u8>],
        mut tail: Appended,
    ) -> Result<Repaired, RepairError> {
        let files = match bundling {
            Bundling::None => None,
            Bundling::Generated { stem } => (!self.generators.is_empty()).then(|| {
                bundled_files(
                    &stem,
                    header.content_id,
                    self.generators.iter().map(|g| {
                        let head = generator_head(&g.source, None, header.content_id, &[]);
                        (g.source.as_str(), head)
                    }),
                    None,
                )
            }),
            Bundling::Files { files, .. } => Some(files),
        };
        let bundle = match files {
            None => (0, 0),
            Some(files) => {
                let at = tail.at();
                let payload = bundle_payload(&files, self.level)?;
                record::write(&mut tail.bytes, Kind::Bundle, &[&payload]);
                (at, (tail.at() - at) as u32)
            }
        };
        let tops: Vec<ChannelTops> = (0..state.ochans.len())
            .map(|o| ChannelTops {
                blocks: state.chans.get(o).and_then(|ch| ch.blocks.table.top()),
                levels: state.ochans[o]
                    .levels
                    .iter()
                    .take(ladders[o].len())
                    .map(|t| t.as_ref().and_then(|f| f.table.top()))
                    .collect(),
                list: state.chans.get(o).and_then(|ch| match &ch.data {
                    Data::Digital { list, .. } => list.table.top(),
                    Data::Analog { list, .. } => list.table.top(),
                }),
            })
            .collect();
        let columns: Vec<Column> = state.ochans.iter().map(|o| o.column).collect();
        let footer = footer_payload(
            &header,
            bundle,
            self.parts.table.top(),
            &tops,
            strips,
            &columns,
            self.level,
        )?;
        let at = tail.at();
        let mut end = Vec::new();
        let version = self.reader.version().expect("the preamble comes first");
        record::write_footer(&mut end, at, &footer, version);
        tail.bytes.extend_from_slice(&end);
        Ok(Repaired {
            keep: tail.keep,
            tail: tail.bytes,
            header,
            left_out: self.left_out,
            carried: carried_notes(&self.carried),
            trimmed: self.trimmed,
            hand_written: self.hand_written,
        })
    }
}

/// What a repair writes after the bytes it keeps.
struct Appended {
    /// How many bytes it keeps: where the first of these lies in the file.
    keep: u64,
    bytes: Vec<u8>,
}

impl Appended {
    /// Where the next record goes in the file.
    fn at(&self) -> u64 {
        self.keep + self.bytes.len() as u64
    }
}

/// Each channel's end as a repair settles it: the source tick its data is known to, and how many
/// of its gaps the header keeps.
struct Ends {
    known_to: Vec<i64>,
    kept_gaps: Vec<usize>,
}

/// A record after the cut that stands, to write again.
enum Again {
    Annotation(record::Annotation),
    Part(Part),
    Gap(usize, Gap),
}

impl Repairer {
    /// Generator `source`'s lines since its last part, in a part to `tail` at `keep`, with its row.
    fn write_pending(
        &mut self,
        source: &str,
        tail: &mut Vec<u8>,
        keep: u64,
    ) -> Result<(), RepairError> {
        if let Some((raw, span)) = self.generator(source).take() {
            let row = write_part_record(tail, keep, &raw, span, self.level)?;
            self.parts.push(row);
            self.parts.finish_due(tail, keep);
        }
        Ok(())
    }
}

impl<R: Row> Follow<R> {
    /// Writes the page due, if one is, and the directories it fills.
    fn finish_due(&mut self, tail: &mut Vec<u8>, keep: u64) {
        loop {
            let mut due = self.due.take();
            while let Some(d) = due {
                let at = keep + tail.len() as u64;
                tail.extend_from_slice(&d.record);
                due = self.table.placed(&d, at);
            }
            self.drain();
            if self.due.is_none() {
                return;
            }
        }
    }
}

/// A channel's levels in overview blocks for the header: each one's shift, blocks and rows.
fn level_list(
    levels: &[Option<Follow<OverviewRow>>],
    shifts: &[u8],
    length: i64,
) -> Vec<OverviewLevel> {
    shifts
        .iter()
        .enumerate()
        .map(|(li, &shift)| OverviewLevel {
            shift,
            blocks: overview::block_count(length, shift),
            rows: levels
                .get(li)
                .and_then(Option::as_ref)
                .map_or(0, |f| f.table.count()),
        })
        .collect()
}

/// Repairs a cut-off file held in memory.
pub fn repair(file: &[u8], level: i32) -> Result<Repaired, RepairError> {
    let mut r = Repairer::new(level);
    r.feed(file)?;
    r.finish()
}
