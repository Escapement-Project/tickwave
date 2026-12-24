//! A finished tickwave recording read back into the model, so it can be shaped and merged as a
//! capture is. `read` decodes every block once when the recording is opened, so a damaged one is
//! refused there. `open` decodes none: its `Check` decodes the channels a caller is about to read.
//! Each channel then decodes its blocks again as it is read, and ends at a block that no longer
//! decodes, short of the count its header states, which the encoder refuses.

use std::collections::BTreeMap;
use std::sync::Arc;

use escapement_tickwave_format::decode::{BlockChannel, BlockRef, DecodeError, Footer};
use escapement_tickwave_format::header::{
    AnalogCoding, ChannelKind, Header, PREAMBLE_LEN, Preamble,
};
use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Digital, Recording, Samples, Source,
};
use escapement_tickwave_format::record::Rewrite;
use escapement_tickwave_format::samples::Values;

use crate::input::Input;

/// The bytes read first for the footer: as many as the web reader takes.
const TAIL: u64 = 32 << 10;

// The decode error is in the message, not the source too: a chained report would say it twice.
#[derive(Debug, thiserror::Error)]
#[error("the recording can't be read: {0}")]
pub struct Error(DecodeError);

impl From<DecodeError> for Error {
    fn from(e: DecodeError) -> Self {
        Self(e)
    }
}

/// The recording `input` holds, with the footer's header, which says what the model doesn't: its
/// title, meta and content id.
pub fn read(input: Arc<dyn Input>) -> Result<(Header, Recording), Error> {
    let (header, _, recording) = read_bundled(input)?;
    Ok((header, recording))
}

/// Annotation files by name, as a recording bundles them.
pub type Files = BTreeMap<String, String>;

/// `read`, with the annotation files the recording bundles.
pub fn read_bundled(input: Arc<dyn Input>) -> Result<(Header, Option<Files>, Recording), Error> {
    let opened = open(input)?;
    for c in 0..opened.header.channels.len() {
        opened.check.channel(c)?;
    }
    Ok((opened.header, opened.bundled, opened.recording))
}

/// A recording opened with no block decoded.
pub struct Opened {
    pub header: Header,
    pub bundled: Option<Files>,
    /// Each annotation the reading of `bundled` left out, and why.
    pub left_out: Vec<String>,
    pub recording: Recording,
    pub check: Check,
}

/// Decodes an opened recording's channels before they are read, so a damaged block is refused
/// before the work that reads it starts.
#[derive(Clone)]
pub struct Check(Arc<Blocks>);

impl Check {
    /// Decodes every block of channel `c`.
    pub fn channel(&self, c: usize) -> Result<(), Error> {
        for b in self.0.refs.get(c).into_iter().flatten() {
            self.0.decode(c, b)?;
        }
        Ok(())
    }

    /// Decodes every block of channel `c`, `stopped` asked before each.
    pub(crate) fn channel_until<E: From<Error>>(
        &self,
        c: usize,
        stopped: impl Fn() -> Result<(), E>,
    ) -> Result<(), E> {
        for b in self.0.refs.get(c).into_iter().flatten() {
            stopped()?;
            self.0.decode(c, b)?;
        }
        Ok(())
    }

    /// Channel `c`'s blocks, as the index places them on the recording's axis.
    pub(crate) fn blocks(&self, c: usize) -> &[BlockRef] {
        &self.0.refs[c]
    }

    /// Block `b`'s zstd frame, its bytes as the file holds them.
    pub(crate) fn frame(&self, b: &BlockRef) -> Result<Vec<u8>, Error> {
        Ok(fetch(&*self.0.input)(b.row.offset, b.row.length)?)
    }

    /// Digital channel `c`'s first edge at axis tick `from` or later that rises, or falls where
    /// `rise` is false, as its source tick; None where it has none. The index finds the block that
    /// holds `from`, and no block before it is decoded.
    pub(crate) fn first_edge(&self, c: usize, from: i64, rise: bool) -> Result<Option<i64>, Error> {
        let blocks = &*self.0;
        let refs = &blocks.refs[c];
        for b in &refs[refs.partition_point(|b| b.end <= from)..] {
            if b.row.items(true) == 0 {
                continue;
            }
            let block = blocks.decode(c, b)?;
            let (BlockChannel::Digital { edges, .. }, Some(directed)) =
                (&block, blocks.footer.directed_edges(c, b, &block))
            else {
                unreachable!("a block decodes each channel as the header has it, its gaps read")
            };
            // Decoded edges are in order: those before `from` only move the level.
            let before = edges.partition_point(|&t| t < from);
            if let Some((k, _)) = directed.skip(before).find(|&(_, rises)| rises == rise) {
                return Ok(Some(k));
            }
        }
        Ok(None)
    }
}

/// The recording `input` holds: its footer, lists, bundle and every channel's index pages read,
/// and no block.
pub fn open(input: Arc<dyn Input>) -> Result<Opened, Error> {
    let mut footer = footer(&*input)?;
    for c in 0..footer.header.channels.len() {
        footer.check_available(c)?;
    }
    footer.load_lists(fetch(&*input))?;
    // The sidecar's files whole: the bundle holds each generator file's first line, its parts
    // the rest.
    let sidecar = footer.read_sidecar(fetch(&*input))?;
    let (bundled, left_out) = sidecar.map(|s| (s.files, s.left_out)).unzip();
    let refs = (0..footer.header.channels.len())
        .map(|c| footer.block_refs(c, fetch(&*input)))
        .collect::<Result<Vec<_>, DecodeError>>()?;
    let blocks = Arc::new(Blocks {
        input,
        footer,
        refs,
    });
    let header = blocks.footer.header.clone();
    let listed = "every list read when the recording was opened";
    let channels = header
        .channels
        .iter()
        .enumerate()
        .map(|(c, ch)| Channel {
            name: ch.name.clone(),
            source_name: ch.source_name.clone(),
            source: ch.source,
            shaping: ch.shaping.clone(),
            data: match &ch.data {
                ChannelKind::Digital {
                    initial,
                    end,
                    edges,
                    ..
                } => ChannelData::Digital(Digital {
                    initial: *initial,
                    end: *end,
                    gaps: blocks.footer.gaps(c).expect(listed).to_vec(),
                    count: *edges,
                    // The model holds a channel's source ticks, as the file stores them.
                    edges: Box::new(blocks.clone().items(c, |data| match data {
                        BlockChannel::Digital { edges, source, .. } => source.unwrap_or(edges),
                        BlockChannel::Analog { .. } => {
                            unreachable!("a block decodes each channel as the header has it")
                        }
                    })),
                }),
                ChannelKind::Analog {
                    unit,
                    first,
                    period,
                    phase,
                    count,
                    coding,
                    significant,
                    lost_before,
                    lost_after,
                    ..
                } => ChannelData::Analog(Analog {
                    unit: unit.clone(),
                    first: *first,
                    phase: *phase,
                    period: *period,
                    count: *count,
                    breaks: blocks.footer.breaks(c).expect(listed).to_vec(),
                    significant: *significant,
                    samples: samples(&blocks, c, *coding),
                    lost_before: *lost_before,
                    lost_after: *lost_after,
                }),
                ChannelKind::Other { .. } => unreachable!("an unavailable channel is refused"),
            },
        })
        .collect();
    let sources = header
        .sources
        .iter()
        .map(|s| Source {
            format: s.format.clone(),
            files: s.files.clone(),
            timebase: s.timebase,
            origin: s.origin,
            align: s.align,
            stretch: s.stretch,
            instrument: s.instrument.clone(),
            software: s.software.clone(),
            begin_s: s.begin_s,
            trigger_s: s.trigger_s,
            rate: s.rate,
            extra: s.extra.clone(),
            converter: s.converter.clone(),
            title: s.title.clone(),
            meta: s.meta.clone(),
        })
        .collect();
    let recording = Recording {
        timebase: header.timebase,
        length: header.length,
        channels,
        derived: header.derived.iter().map(|d| d.declared()).collect(),
        sources,
    };
    Ok(Opened {
        header,
        bundled,
        left_out: left_out.unwrap_or_default(),
        recording,
        check: Check(blocks),
    })
}

/// Analog channel `c`'s samples, block after block, in the type its coding stores.
fn samples(blocks: &Arc<Blocks>, c: usize, coding: AnalogCoding) -> Samples {
    const KIND: &str = "a block decodes each channel as the header has it";
    fn values(data: BlockChannel) -> Values {
        match data {
            BlockChannel::Analog { values, .. } => values,
            BlockChannel::Digital { .. } => unreachable!("{KIND}"),
        }
    }
    match coding {
        AnalogCoding::F32 | AnalogCoding::Codes { .. } => {
            Samples::F32(Box::new(blocks.clone().items(c, |d| match values(d) {
                Values::F32(v) => v,
                _ => unreachable!("{KIND}"),
            })))
        }
        AnalogCoding::F64 => Samples::F64(Box::new(blocks.clone().items(c, |d| match values(d) {
            Values::F64(v) => v,
            _ => unreachable!("{KIND}"),
        }))),
        AnalogCoding::Int(int) if int.signed => Samples::I64(
            int,
            Box::new(blocks.clone().items(c, |d| match values(d) {
                Values::I64(v) => v,
                _ => unreachable!("{KIND}"),
            })),
        ),
        AnalogCoding::Int(int) => Samples::U64(
            int,
            Box::new(blocks.clone().items(c, |d| match values(d) {
                Values::U64(v) => v,
                _ => unreachable!("{KIND}"),
            })),
        ),
    }
}

/// Why a tool `doing` what it does ("merging") can't write the recording `input` holds again: a
/// minor version, in its preamble or its trailer, later than this version's, or an optional record
/// (`Rewrite`). None where it can; its auxiliary records it drops.
pub fn rewrite_check(input: &dyn Input, doing: &'static str) -> Result<Option<Rewrite>, Error> {
    let footer = footer(input)?;
    let mut preamble = [0; PREAMBLE_LEN];
    input.read_at(0, &mut preamble);
    let minor = Preamble::parse(&preamble).map_or(0, |p| p.minor);
    if let Some(why) = Rewrite::of_minor(minor.max(footer.trailer.minor), doing) {
        return Ok(Some(why));
    }
    Ok(footer
        .records_from_128(fetch(input))?
        .into_iter()
        .find_map(|(_, kind)| Rewrite::of_kind(kind, doing)))
}

/// The footer of the recording `input` holds, read from its end.
pub fn footer(input: &dyn Input) -> Result<Footer, Error> {
    let size = input.size();
    let from = size.saturating_sub(TAIL);
    Ok(match Footer::parse(&tail(input, from), size) {
        Err(DecodeError::NeedFrom(at)) if at < from => Footer::parse(&tail(input, at), size)?,
        footer => footer?,
    })
}

/// `input`'s bytes as `Footer`'s readers fetch them, refused where they run past its end.
pub fn fetch(input: &dyn Input) -> impl FnMut(u64, u32) -> Result<Vec<u8>, DecodeError> + '_ {
    move |offset, len| {
        if offset
            .checked_add(u64::from(len))
            .is_none_or(|end| end > input.size())
        {
            return Err(DecodeError::Corrupt(format!(
                "{len} bytes at byte {offset} run past the end of the file"
            )));
        }
        let mut bytes = vec![0; len as usize];
        input.read_at(offset, &mut bytes);
        Ok(bytes)
    }
}

/// Channel `c`'s block `b` of the recording `input` holds, decoded, `footer` its footer.
pub fn block(
    input: &dyn Input,
    footer: &Footer,
    c: usize,
    b: &BlockRef,
) -> Result<BlockChannel, Error> {
    let frame = fetch(input)(b.row.offset, b.row.length)?;
    Ok(footer.decode_block(c, b, &frame)?.data)
}

fn tail(input: &dyn Input, from: u64) -> Vec<u8> {
    let mut bytes = vec![0; (input.size() - from) as usize];
    input.read_at(from, &mut bytes);
    bytes
}

struct Blocks {
    input: Arc<dyn Input>,
    footer: Footer,
    /// Each channel's blocks.
    refs: Vec<Vec<BlockRef>>,
}

impl Blocks {
    fn decode(&self, c: usize, b: &BlockRef) -> Result<BlockChannel, Error> {
        block(&*self.input, &self.footer, c, b)
    }

    /// Channel `c`'s items, block after block, as `take` finds them in its data, up to a block
    /// that doesn't decode.
    fn items<T>(
        self: Arc<Self>,
        c: usize,
        take: fn(BlockChannel) -> Vec<T>,
    ) -> impl Iterator<Item = T> + Send
    where
        T: Send,
    {
        (0..self.refs[c].len())
            .map_while(move |i| self.decode(c, &self.refs[c][i]).ok().map(take))
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_format::encode::{Options, encode};
    use escapement_tickwave_format::model::{Gap, Ratio, Shaping, SourceFormat};
    use std::ops::Range;
    use std::sync::Mutex;

    /// A recording's bytes as an input that keeps the spans it reads.
    struct Counted {
        bytes: Vec<u8>,
        reads: Mutex<Vec<Range<u64>>>,
    }

    impl Input for Counted {
        fn size(&self) -> u64 {
            self.bytes.len() as u64
        }
        fn read_at(&self, offset: u64, buf: &mut [u8]) {
            let span = offset..offset + buf.len() as u64;
            self.reads.lock().unwrap().push(span);
            buf.copy_from_slice(&self.bytes[offset as usize..][..buf.len()]);
        }
    }

    /// A line high for 10 ticks every 100 over 1,000,000 ticks, in blocks of about 1 KiB. From
    /// 500,015 to 500,050 its level isn't known, and after that it is high: the edge at 500,100
    /// falls, and the pulses are low from then on.
    fn pulses() -> Vec<u8> {
        let edges: Vec<i64> = (1..10_000).flat_map(|k| [100 * k, 100 * k + 10]).collect();
        let timebase = Ratio::integer(1_000_000).unwrap();
        let digital = Digital {
            initial: false,
            end: 1_000_000,
            count: edges.len() as u64,
            edges: Box::new(edges.into_iter()),
            gaps: vec![Gap {
                from: 500_015,
                to: 500_050,
                level: true,
            }],
        };
        let recording = Recording {
            timebase,
            length: 1_000_000,
            channels: vec![Channel {
                name: "M".into(),
                source_name: "m".into(),
                source: 0,
                data: ChannelData::Digital(digital),
                shaping: Shaping::default(),
            }],
            derived: Vec::new(),
            sources: vec![Source::new(SourceFormat::Other("pulses".into()), timebase)],
        };
        let mut options = Options::default();
        options.level = 3;
        options.block_bytes = 1 << 10;
        encode(recording, &options).unwrap()
    }

    #[test]
    fn an_edge_is_found_from_the_block_holding_its_time_and_by_the_level_a_gap_leaves() {
        let input = Arc::new(Counted {
            bytes: pulses(),
            reads: Mutex::default(),
        });
        let opened = open(input.clone()).unwrap();
        let refs = &opened.check.0.refs[0];
        let frames: Vec<Range<u64>> = (refs.iter())
            .map(|b| b.row.offset..b.row.offset + u64::from(b.row.length))
            .collect();
        let holding = |t: i64| refs.iter().position(|b| b.start <= t && t < b.end).unwrap();
        // The gap ends in the block the search starts in, so the search takes its level there.
        assert_eq!(holding(500_020), holding(500_110));
        assert!(holding(500_020) >= 5, "{} blocks", refs.len());
        for (from, rise, found) in [
            (500_020, true, Some(500_110)),
            (500_020, false, Some(500_100)),
            (500_105, true, Some(500_110)),
            (500_111, false, Some(500_200)),
            (500_000, true, Some(500_000)),
            (i64::MIN, true, Some(100)),
            (0, false, Some(110)),
            (999_901, true, Some(999_910)),
            (999_911, false, None),
        ] {
            input.reads.lock().unwrap().clear();
            let edge = opened.check.first_edge(0, from, rise).unwrap();
            assert_eq!(edge, found, "from {from}, rising {rise}");
            let first = holding(from.max(0));
            for read in input.reads.lock().unwrap().iter() {
                let b = (frames.iter())
                    .position(|f| read.start < f.end && f.start < read.end)
                    .expect("a block's bytes");
                assert!(b >= first, "from {from}: block {b} read, before {first}");
            }
        }
    }
}
