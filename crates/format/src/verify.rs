//! Checks a file against the source it was converted from, reading the file in order: every edge
//! and sample, every gap and run, each channel's overview blocks and strip, and the content id.
//! A channel stores its source's ticks, so the two compare directly.

use std::io::Read;

use crate::decode::{BlockChannel, Footer};
use crate::error::DecodeError;
use crate::hash::{self, ChannelHasher};
use crate::header::{
    AnalogCoding, ChannelKind, Declaration, DeclaredKind, Derived, Header, Shaping,
};
use crate::inflate::{HOLD, MAX_DECODED, inflate_limited};
use crate::model::{
    Break, ChannelData, Edges, Gap, Grid, Ratio, Recording, Sample, Samples, Source,
};
use crate::overview::{self, Column, Pair, Tracks};
use crate::reader::{Ending, Event, ReadBlock, Reader};
use crate::record::OverviewHead;

/// Whether two samples are the same stored number: floats by their bits.
fn same(a: Sample, b: Sample) -> bool {
    match (a, b) {
        (Sample::F32(x), Sample::F32(y)) => x.to_bits() == y.to_bits(),
        (Sample::F64(x), Sample::F64(y)) => x.to_bits() == y.to_bits(),
        (Sample::U64(x), Sample::U64(y)) => x == y,
        (Sample::I64(x), Sample::I64(y)) => x == y,
        _ => false,
    }
}

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error(transparent)]
    Decode(#[from] DecodeError),
    #[error("{0}")]
    Mismatch(String),
    #[error("reading: {0}")]
    Io(#[from] std::io::Error),
}

fn mismatch(what: impl Into<String>) -> VerifyError {
    VerifyError::Mismatch(what.into())
}

enum Want {
    Digital {
        edges: Edges,
        initial: bool,
        end: i64,
        gaps: Vec<Gap>,
        next_gap: usize,
        count: u64,
        hasher: Option<ChannelHasher>,
    },
    Analog {
        samples: Box<dyn Iterator<Item = Sample> + Send>,
        unit: String,
        first: i64,
        period: Ratio,
        phase: Option<Ratio>,
        /// The coding the samples' type has: f32 samples may also be stored as codes.
        natural: AnalogCoding,
        significant: Option<u8>,
        count: u64,
        breaks: Vec<Break>,
        lost_before: u64,
        lost_after: u64,
        hasher: Option<ChannelHasher>,
    },
}

/// Checks that `file` holds exactly what `source` holds, and returns its header.
pub fn verify(file: impl Read, source: Recording) -> Result<Header, VerifyError> {
    verify_limited(file, source, MAX_DECODED)
}

/// The overview the content gives: each overview channel's ladder, and the derived channels'
/// pairing.
struct Overview {
    tracks: Tracks,
    columns: Vec<Column>,
    pairs: Vec<Pair>,
    operand_of: Vec<Vec<usize>>,
}

/// `verify`, holding at most `max` decoded bytes a frame.
pub fn verify_limited(
    mut file: impl Read,
    source: Recording,
    max: usize,
) -> Result<Header, VerifyError> {
    let mut v = Verify::new(source, max);
    let mut footer = None;
    let mut chunk = vec![0; 1 << 20];
    let mut eof = false;
    loop {
        let event = match v.reader.next_event()? {
            Some(event) => event,
            None if eof => break,
            None => {
                let n = file.read(&mut chunk)?;
                if n == 0 {
                    eof = true;
                } else {
                    v.reader.feed(&chunk[..n]);
                }
                continue;
            }
        };
        match event {
            Event::Declaration(d) => v.declaration(&d)?,
            Event::Gap { channel, gap } => v.gap(channel, gap)?,
            Event::Run { channel, run } => v.run(channel, run)?,
            Event::KnownThrough { tick } => v.known_through(tick),
            Event::Block(block) => v.block(&block)?,
            Event::UnreadBlock(_) | Event::UnreadOverviewBlock(_) => {
                return Err(mismatch("a block of a channel this version can't read"));
            }
            Event::OverviewBlock { head, frame, .. } => v.overview_block(head, &frame)?,
            Event::Annotation(_)
            | Event::Part { .. }
            | Event::Skipped { .. }
            | Event::Page { .. }
            | Event::Bundle(_) => {}
            Event::Footer(f) => footer = Some(*f),
        }
    }
    v.finish(footer)
}

/// What the source holds of one channel, and how far the file has matched it.
struct Expected {
    name: String,
    source_name: String,
    source: u32,
    shaping: Shaping,
    want: Want,
    /// Its grid, as the file's declaration gives it.
    grid: Option<Grid>,
}

/// A file checked against a recording as it is read in order: a method an event, then `finish`.
struct Verify {
    timebase: Ratio,
    length: i64,
    derived: Vec<Derived>,
    sources: Vec<Source>,
    channels: Vec<Expected>,
    reader: Reader,
    ov: Option<Overview>,
    max: usize,
}

impl Verify {
    fn new(source: Recording, max: usize) -> Self {
        let Recording {
            timebase,
            length,
            channels,
            derived,
            sources,
        } = source;
        let channels = (channels.into_iter())
            .map(|channel| Expected {
                name: channel.name,
                source_name: channel.source_name,
                source: channel.source,
                shaping: channel.shaping,
                want: match channel.data {
                    ChannelData::Digital(d) => Want::Digital {
                        hasher: None,
                        edges: d.edges,
                        initial: d.initial,
                        end: d.end,
                        gaps: d.gaps,
                        next_gap: 0,
                        count: 0,
                    },
                    ChannelData::Analog(a) => Want::Analog {
                        hasher: None,
                        natural: match &a.samples {
                            Samples::F32(_) => AnalogCoding::F32,
                            Samples::F64(_) => AnalogCoding::F64,
                            Samples::U64(int, _) | Samples::I64(int, _) => AnalogCoding::Int(*int),
                        },
                        samples: a.samples.into_samples(),
                        unit: a.unit,
                        first: a.first,
                        period: a.period,
                        phase: a.phase,
                        significant: a.significant,
                        count: a.count,
                        breaks: a.breaks,
                        lost_before: a.lost_before,
                        lost_after: a.lost_after,
                    },
                },
                grid: None,
            })
            .collect();
        Self {
            timebase,
            length,
            derived,
            sources,
            channels,
            reader: Reader::new(max),
            ov: None,
            max,
        }
    }

    /// The file's declaration against the recording's: timebase, channels, derived channels and
    /// sources; then the overview the content will give.
    fn declaration(&mut self, d: &Declaration) -> Result<(), VerifyError> {
        if d.timebase != self.timebase {
            return Err(mismatch("the timebase differs"));
        }
        if d.channels.len() != self.channels.len() {
            return Err(mismatch("the channel count differs"));
        }
        if d.derived != self.derived {
            return Err(mismatch("the derived channels differ"));
        }
        if d.sources.len() != self.sources.len() {
            return Err(mismatch("the number of sources differs"));
        }
        for (i, (file, source)) in d.sources.iter().zip(&self.sources).enumerate() {
            let mapping = |format, timebase, origin, align, stretch| {
                (format, timebase, origin, align, stretch)
            };
            if mapping(
                &file.format,
                file.timebase,
                file.origin,
                file.align,
                file.stretch,
            ) != mapping(
                &source.format,
                source.timebase,
                source.origin,
                source.align,
                source.stretch,
            ) {
                return Err(mismatch(format!(
                    "source {i}: the format, timebase, origin, align or stretch differs"
                )));
            }
        }
        for (c, (declared, e)) in d.channels.iter().zip(&mut self.channels).enumerate() {
            let name = &e.name;
            if declared.name != *name || declared.source_name != e.source_name {
                return Err(mismatch(format!("channel {name}: the names differ")));
            }
            if declared.source != e.source {
                return Err(mismatch(format!("channel {name}: the source differs")));
            }
            if declared.shaping != e.shaping {
                return Err(mismatch(format!(
                    "channel {name}: the offset or the kept span differs"
                )));
            }
            let fits = match (&declared.data, &mut e.want) {
                (
                    DeclaredKind::Digital { initial },
                    Want::Digital {
                        initial: i, hasher, ..
                    },
                ) if initial == i => {
                    *hasher = ChannelHasher::declared(d, c);
                    hasher.is_some()
                }
                (
                    DeclaredKind::Analog {
                        unit,
                        period,
                        coding,
                        significant,
                        phase,
                    },
                    Want::Analog {
                        unit: u,
                        period: p,
                        phase: f,
                        natural,
                        significant: s,
                        hasher,
                        ..
                    },
                ) if unit == u
                    && period == p
                    && phase == f
                    && significant == s
                    && (coding == natural
                        || matches!(
                            (coding, &*natural),
                            (AnalogCoding::Codes { .. }, AnalogCoding::F32)
                        )) =>
                {
                    *hasher = ChannelHasher::declared(d, c);
                    hasher.is_some()
                }
                _ => false,
            };
            if !fits {
                return Err(mismatch(format!(
                    "channel {}: the kind, initial level, sampling or coding differs",
                    e.name
                )));
            }
        }
        if let Some(o) = (0..d.channels.len() + d.derived.len()).find(|&o| !d.available(o)) {
            let name = match d.channels.get(o) {
                Some(c) => &c.name,
                None => &d.derived[o - d.channels.len()].name,
            };
            return Err(mismatch(format!(
                "channel {name} is unavailable to this version, which can't check it"
            )));
        }
        let columns = overview::columns(&d.channels, &d.derived);
        for (e, c) in self.channels.iter_mut().zip(&d.channels) {
            e.grid = c.grid();
        }
        let products = overview::products(&d.channels, &d.derived);
        let mut operand_of = vec![Vec::new(); d.channels.len()];
        for (k, &(a, b, _)) in products.iter().enumerate() {
            operand_of[a].push(k);
            if b != a {
                operand_of[b].push(k);
            }
        }
        self.ov = Some(Overview {
            tracks: Tracks::of(d, &columns),
            columns,
            pairs: Pair::of(&d.channels, &d.derived),
            operand_of,
        });
        Ok(())
    }

    /// A gap of channel `c`, the next the source lists, placed on its ladder.
    fn gap(&mut self, c: usize, gap: Gap) -> Result<(), VerifyError> {
        let e = &mut self.channels[c];
        let Want::Digital { gaps, next_gap, .. } = &mut e.want else {
            unreachable!("the reader checks a gap's channel")
        };
        // Past the source's list, a gap the header leaves out: it is not content, and the reader
        // holds it to the end at the footer.
        if *next_gap == gaps.len() {
            return Ok(());
        }
        if gaps.get(*next_gap) != Some(&gap) {
            return Err(mismatch(format!("channel {}: a gap differs", e.name)));
        }
        *next_gap += 1;
        let to = (self.reader.mapping(c))
            .and_then(|map| map.axis(gap.to))
            .ok_or_else(|| mismatch(format!("channel {}: a gap has no place", e.name)))?;
        let Some(l) = self.ov.as_mut().and_then(|o| o.tracks.ladder(c)) else {
            return Err(mismatch(format!(
                "channel {}: a gap after the block that ends the recording",
                e.name
            )));
        };
        l.gap(gap, to);
        Ok(())
    }

    /// A run of channel `c`: its first, or a break the source lists.
    fn run(&mut self, c: usize, run: Break) -> Result<(), VerifyError> {
        let e = &self.channels[c];
        let Want::Analog {
            first,
            breaks,
            lost_before,
            count,
            ..
        } = &e.want
        else {
            unreachable!("the reader checks a run's channel")
        };
        // A run at or past the count, which the header leaves out.
        if run.index >= *count {
            return Ok(());
        }
        let fits = if run.index == 0 {
            let declared = e.grid.map_or(0, |g| g.phase());
            run.tick == *first && run.lost == *lost_before && run.phase == declared
        } else {
            breaks.contains(&run)
        };
        if !fits {
            return Err(mismatch(format!("channel {}: a run differs", e.name)));
        }
        Ok(())
    }

    /// The file is known through `tick`: every ladder settles to it. The footer refuses one past
    /// the length.
    fn known_through(&mut self, tick: i64) {
        let ov = self.ov.as_mut().expect("records follow the declaration");
        for o in 0..ov.columns.len() {
            ov.tracks.settle(o, tick.min(self.length));
        }
    }

    /// A block's edges or samples against the source's, each put on its ladder, and the derived
    /// channels' products of its samples on theirs; the ladders settled to the block's end.
    fn block(&mut self, block: &ReadBlock) -> Result<(), VerifyError> {
        let c = block.head.channel as usize;
        let length = self.length;
        let ov = self.ov.as_mut().expect("records follow the declaration");
        let e = &mut self.channels[c];
        if ov.tracks.ends_at(c).is_some() || block.head.end > length {
            return Err(mismatch(format!(
                "channel {}: a block ends at tick {}, past the source's length, {length}",
                e.name, block.head.end
            )));
        }
        let name = &e.name;
        let got = &block.data;
        let source = got.source_ticks().unwrap_or_default();
        match (got, &mut e.want) {
            (
                BlockChannel::Digital { edges, .. },
                Want::Digital {
                    edges: want,
                    hasher,
                    count,
                    ..
                },
            ) => {
                let hasher = hasher.as_mut().expect("the declaration came first");
                let l = ov.tracks.ladder(c).expect("a ladder until the length");
                for (&k, &tick) in source.iter().zip(edges) {
                    if want.next() != Some(k) {
                        return Err(mismatch(format!(
                            "channel {name}: edge at source tick {k} differs"
                        )));
                    }
                    hasher.edge(k);
                    l.edge(k, tick);
                    *count += 1;
                }
            }
            (
                BlockChannel::Analog {
                    values,
                    first_index,
                },
                Want::Analog {
                    samples,
                    first,
                    breaks,
                    hasher,
                    ..
                },
            ) => {
                let hasher = hasher.as_mut().expect("the declaration came first");
                let map = self.reader.mapping(c);
                let grid = e.grid.expect("an analog channel's grid");
                let stored = wants_len(&ov.columns, &ov.pairs);
                for (index, value) in (*first_index..).zip(values.iter()) {
                    if !samples.next().is_some_and(|s| same(s, value)) {
                        return Err(mismatch(format!("channel {name}: sample {index} differs")));
                    }
                    hasher.sample(value);
                    let tick = map
                        .and_then(|map| {
                            map.axis_place(grid.sample_place(*first, breaks, index), grid.d())
                        })
                        .ok_or_else(|| {
                            mismatch(format!("channel {name}: sample {index} has no place"))
                        })?;
                    ov.tracks
                        .ladder(c)
                        .expect("a ladder until the length")
                        .sample(tick, value);
                    for i in 0..ov.operand_of[c].len() {
                        let d = ov.operand_of[c][i];
                        if let Some(p) = ov.pairs[d].take(c, value) {
                            ov.tracks
                                .ladder(stored + d)
                                .expect("a ladder until the length")
                                .sample(tick, p);
                        }
                    }
                }
            }
            _ => unreachable!("blocks follow the declaration"),
        }
        ov.tracks.settle(c, block.head.end);
        if block.head.end == length {
            ov.tracks.end(c, length);
        }
        let stored = wants_len(&ov.columns, &ov.pairs);
        for i in 0..ov.operand_of[c].len() {
            let d = ov.operand_of[c][i];
            let (a, b) = (ov.pairs[d].operands[0].0, ov.pairs[d].operands[1].0);
            let to = (self.reader.next_start(a).unwrap_or(0))
                .min(self.reader.next_start(b).unwrap_or(0));
            ov.tracks.settle(stored + d, to);
            if to == length {
                if let Some(e) = ov.pairs[d].unpaired() {
                    return Err(mismatch(e.to_string()));
                }
                ov.tracks.end(stored + d, length);
            }
        }
        Ok(())
    }

    /// An overview block of the file: the next the content settles at its level, and the same.
    fn overview_block(&mut self, head: OverviewHead, frame: &[u8]) -> Result<(), VerifyError> {
        let ov = self.ov.as_mut().expect("records follow the declaration");
        let o = head.channel as usize;
        let (k, shift) = (head.k, head.shift);
        let want = (ov.tracks.next_of(o, shift))
            .map_err(|held| {
                mismatch(format!(
                    "the overview blocks come in an order that holds back {held} bytes of others \
                     before channel {o}'s level 2^{shift}, more than {HOLD}"
                ))
            })?
            .filter(|s| s.k == k && s.n == head.n)
            .ok_or_else(|| {
                mismatch(format!(
                    "channel {o}: overview block {k} of level 2^{shift} is out of place: the \
                     content settles no such block there"
                ))
            })?;
        let raw = inflate_limited(frame, want.raw.len(), self.max)?;
        if !ov.columns[o].alike(&raw, &want.raw) {
            return Err(mismatch(format!(
                "channel {o}: overview level 2^{shift}, block {k}: differs from the content"
            )));
        }
        Ok(())
    }

    /// The file read whole: its footer's length, the overview blocks and strips the content
    /// settles, each channel's footer entry and the rest of its content, and the content id.
    fn finish(self, footer: Option<Footer>) -> Result<Header, VerifyError> {
        if let Ending::CutOff { at } = self.reader.end()? {
            return Err(VerifyError::Decode(DecodeError::Corrupt(format!(
                "the file stops being whole at byte {at}: the record there is cut off or does not check"
            ))));
        }
        let footer = footer.ok_or_else(|| mismatch("the file has no footer"))?;
        let h = &footer.header;
        if h.length != self.length {
            return Err(mismatch("the length differs"));
        }
        let mut ov = self.ov.expect("a footer follows the declaration");
        // Any block a ladder still owes is one the file lacks.
        if (0..ov.columns.len()).any(|o| ov.tracks.next(o).is_some()) {
            return Err(mismatch(
                "the file lacks overview blocks the content settles",
            ));
        }
        for o in 0..ov.columns.len() {
            let (strip, _) = (ov.tracks.take_end(o))
                .ok_or_else(|| mismatch("the blocks don't reach the length"))?;
            let got = footer.strip_bytes(o, |frame, len| inflate_limited(frame, len, self.max))?;
            if !ov.columns[o].alike(&got, &strip.to_bytes(ov.columns[o])) {
                return Err(mismatch(format!(
                    "channel {o}: the footer's strip differs from the content"
                )));
            }
        }
        let mut digests = Vec::with_capacity(self.channels.len());
        for (e, c) in self.channels.into_iter().zip(&h.channels) {
            let name = &e.name;
            let (left, digest) = match (e.want, &c.data) {
                (
                    Want::Digital {
                        mut edges,
                        end,
                        gaps,
                        next_gap,
                        count,
                        hasher,
                        ..
                    },
                    ChannelKind::Digital {
                        end: e,
                        edges: n,
                        gaps: g,
                        gap_count,
                        ..
                    },
                ) => {
                    let listed = match gap_count {
                        Some(k) => *k == gaps.len() as u64,
                        None => gaps == *g,
                    };
                    if end != *e || count != *n || !listed || next_gap != gaps.len() {
                        return Err(mismatch(format!(
                            "channel {name}: the end, count or gaps differ"
                        )));
                    }
                    (
                        edges.next().is_some(),
                        hasher
                            .expect("the declaration came first")
                            .finish_digital(end, hash::gaps_listed(&gaps)),
                    )
                }
                (
                    Want::Analog {
                        mut samples,
                        first,
                        count,
                        breaks,
                        lost_before,
                        lost_after,
                        hasher,
                        ..
                    },
                    ChannelKind::Analog {
                        first: f,
                        count: n,
                        breaks: b,
                        break_count,
                        lost_before: lb,
                        lost_after: la,
                        ..
                    },
                ) => {
                    let first = if count == 0 { 0 } else { first };
                    let listed = match break_count {
                        Some(k) => *k == breaks.len() as u64,
                        None => breaks == *b,
                    };
                    if first != *f
                        || count != *n
                        || !listed
                        || (lost_before, lost_after) != (*lb, *la)
                    {
                        return Err(mismatch(format!(
                            "channel {name}: the first tick, count, breaks or losses differ"
                        )));
                    }
                    (
                        samples.next().is_some(),
                        hasher.expect("the declaration came first").finish_analog(
                            first,
                            count,
                            hash::breaks_listed(&breaks),
                            (lost_before, lost_after),
                        ),
                    )
                }
                _ => return Err(mismatch(format!("channel {name}: the kind differs"))),
            };
            if left {
                return Err(mismatch(format!(
                    "channel {name}: the source holds more than the file"
                )));
            }
            digests.push(digest);
        }
        digests.extend(self.derived.iter().map(hash::derived_digest));
        if hash::content_id(self.timebase, self.length, &digests) != h.content_id {
            return Err(mismatch("the content id does not match the content"));
        }
        Ok(footer.header)
    }
}

/// The stored channels, from every overview channel's column less the derived ones.
fn wants_len(columns: &[Column], pairs: &[Pair]) -> usize {
    columns.len() - pairs.len()
}
