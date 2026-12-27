//! The encoder: a `model::Recording` in, a file out through any `Write`. It hands the channels'
//! items to a `Writer` a batch at a time (`feed`), each in its source's ticks, so a capture larger
//! than memory streams through.

mod feed;

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::ops::Range;
use std::sync::Arc;

use self::feed::{Feed, Items, Runs};
use crate::header::{AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceHeader};
use crate::mapping::{self, Mapping, Spacing};
use crate::model::{ChannelData, Grid, Recording, Samples};
pub use crate::samples::code_of;
use crate::samples::coding_name;
pub use crate::writer::{
    Bundle, Compression, Finish, Finished, WriteError, WriteOptions, Writer, generator_file,
};

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum EncodeError {
    #[error(transparent)]
    Write(#[from] WriteError),
    #[error("{channel}: {promised} items promised, {delivered} delivered")]
    Count {
        channel: String,
        promised: u64,
        delivered: u64,
    },
    #[error("{channel}: an analog coding was given for a digital channel")]
    CodingOnDigital { channel: String },
    #[error("{channel}: its samples are {samples}, which a {coding} coding does not store")]
    CodingMismatch {
        channel: String,
        samples: String,
        coding: String,
    },
    #[error("writing: {0}")]
    Io(#[from] std::io::Error),
}

#[non_exhaustive]
pub struct Options {
    /// The zstd level for blocks and the strips.
    pub level: i32,
    /// The decoded size a channel's block aims for.
    pub block_bytes: usize,
    /// Where frames are compressed: by default other threads, for throughput, and the caller's
    /// in WASM, which has none to give.
    pub compression: Compression,
    pub title: Option<String>,
    pub meta: BTreeMap<String, String>,
    /// The `converter` of every source that doesn't state one.
    pub converter: Option<String>,
    /// A coding for each analog channel, by channel index. Absent or None stores the samples as
    /// their type has them; f32 samples can also go in `codes`.
    pub analog: Vec<Option<AnalogCoding>>,
    /// Every channel's finest overview level's shift; None for the one each channel's own
    /// density gives (`mapping::finest_shift`).
    pub overview_shift: Option<u8>,
    /// Generated annotations to write, each with its generator's name; their times are axis
    /// ticks.
    pub annotations: Vec<(String, serde_json::Map<String, serde_json::Value>)>,
    /// The paint roles each generator declares, by its name, for its file's first line in the
    /// bundle (`Writer::roles`).
    pub roles: Vec<(String, Vec<serde_json::Value>)>,
    /// Whether `annotations` are carried from other recordings' files, as a merge carries them:
    /// a key or a `measure` this version doesn't know is then carried, not refused
    /// (`Writer::carried_annotation`).
    pub carried: bool,
    /// Each carried generator's file's first line's keys, by its name, for its file's first line
    /// in the bundle in place of its roles (`Writer::head`).
    pub heads: Vec<(String, serde_json::Map<String, serde_json::Value>)>,
    /// How to bundle the annotations (`Finish::bundle`).
    pub bundle: Option<Bundle>,
    /// Channels whose blocks are copied rather than encoded from their items, by channel index:
    /// each copied block's frame, its decoded length and its span on this recording's axis, in
    /// order (`Writer::copy_block`). Such a channel's items come from those frames: its iterator
    /// is not read. Its header facts come from the recording as for any channel: its count,
    /// `initial`, `end` and gaps, or `first`, `period`, count, breaks and coding. Before each
    /// block go the gaps it lists and the run its first sample starts, so a gap ending after a
    /// block's first edge, or a run starting after its first sample, is refused. Empty by
    /// default: every channel is encoded from its items.
    pub copied: Vec<(usize, CopiedBlocks)>,
}

/// A copied channel's blocks (`Options::copied`): block `b`, counted from 0, or None past the
/// last. The encoder asks for each block once, in order.
pub type CopiedBlocks =
    Arc<dyn Fn(usize) -> Option<Result<CopiedBlock, EncodeError>> + Send + Sync>;

/// One block of a copied channel (`Options::copied`).
#[non_exhaustive]
pub struct CopiedBlock {
    /// Its span on the recording's axis.
    pub span: Range<i64>,
    /// Its zstd frame, as another recording of the channel's source holds it.
    pub frame: Arc<[u8]>,
    /// What the frame decodes to, as that recording's block row states it.
    pub decoded_length: u32,
}

impl CopiedBlock {
    pub fn new(span: Range<i64>, frame: Arc<[u8]>, decoded_length: u32) -> Self {
        Self {
            span,
            frame,
            decoded_length,
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            level: 19,
            block_bytes: 1 << 20,
            compression: if cfg!(target_family = "wasm") {
                Compression::Spread
            } else {
                Compression::Offload
            },
            title: None,
            meta: BTreeMap::new(),
            converter: None,
            analog: Vec::new(),
            overview_shift: None,
            annotations: Vec::new(),
            roles: Vec::new(),
            carried: false,
            heads: Vec::new(),
            bundle: None,
            copied: Vec::new(),
        }
    }
}

/// Copied block `b` of `blocks`, asked for once.
fn copied_block(blocks: &CopiedBlocks, b: usize) -> Result<Option<CopiedBlock>, EncodeError> {
    blocks(b).transpose()
}

fn drain(writer: &mut Writer, out: &mut impl Write) -> std::io::Result<()> {
    if !writer.output().is_empty() {
        out.write_all(writer.output())?;
        let n = writer.output().len();
        writer.consume(n);
    }
    Ok(())
}

/// Encodes `recording` into `out`, and returns what the writer finished with: its header and
/// generated annotations (a recording from a capture has none).
pub fn encode_to(
    recording: Recording,
    options: &Options,
    mut out: impl Write,
) -> Result<Finished, EncodeError> {
    let Recording {
        timebase,
        length,
        channels,
        derived,
        sources,
    } = recording;
    let mut declared = Vec::with_capacity(channels.len());
    let mut feeds = Vec::with_capacity(channels.len());
    let mut ends = Vec::new();
    let mut lost_after = BTreeMap::new();
    // Each channel's items, a digital one's as its iterator promises them, and a digital
    // channel's end: what the overview's density needs.
    let mut items = Vec::with_capacity(channels.len());
    if let Some(&(c, _)) = options.copied.iter().find(|(c, _)| *c >= channels.len()) {
        return Err(WriteError::NoChannel(c).into());
    }
    let copied = |i: usize| -> Result<Option<(CopiedBlocks, Option<CopiedBlock>)>, EncodeError> {
        let Some((_, blocks)) = options.copied.iter().find(|(c, _)| *c == i) else {
            return Ok(None);
        };
        Ok(Some((Arc::clone(blocks), copied_block(blocks, 0)?)))
    };
    for (i, channel) in channels.into_iter().enumerate() {
        let coding = options.analog.get(i).copied().flatten();
        let data = match channel.data {
            ChannelData::Digital(d) => {
                if coding.is_some() {
                    return Err(EncodeError::CodingOnDigital {
                        channel: channel.name,
                    });
                }
                items.push((d.count, d.end));
                let gaps = d.gaps.into();
                feeds.push(match copied(i)? {
                    Some((blocks, next)) => Items::copied(blocks, next, gaps, None),
                    None => Items::Digital {
                        edges: d.edges,
                        held: Vec::new(),
                        gaps,
                    },
                });
                ends.push(d.end);
                DeclaredKind::Digital { initial: d.initial }
            }
            ChannelData::Analog(a) => {
                let natural = match &a.samples {
                    Samples::F32(_) => AnalogCoding::F32,
                    Samples::F64(_) => AnalogCoding::F64,
                    Samples::U64(int, _) | Samples::I64(int, _) => AnalogCoding::Int(*int),
                };
                let coding = match (coding, natural) {
                    (None, natural) => natural,
                    (Some(c @ AnalogCoding::Codes { .. }), AnalogCoding::F32) => c,
                    (Some(c), natural) if c == natural => c,
                    (Some(c), natural) => {
                        return Err(EncodeError::CodingMismatch {
                            channel: channel.name,
                            samples: coding_name(natural),
                            coding: coding_name(c),
                        });
                    }
                };
                items.push((a.count, 0));
                if a.lost_after > 0 {
                    lost_after.insert(i, a.lost_after);
                }
                let runs = Runs {
                    first: a.first,
                    lost_before: a.lost_before,
                    breaks: a.breaks,
                    sample_len: coding.sample_len(),
                };
                feeds.push(match copied(i)? {
                    Some((blocks, next)) => {
                        Items::copied(blocks, next, VecDeque::new(), Some(runs))
                    }
                    None => Items::Analog {
                        samples: a.samples.into_samples(),
                        held: Vec::new(),
                        // A grid past 2^16 is refused with the declaration.
                        grid: Grid::new(a.period, a.phase).unwrap_or(Grid::WHOLE),
                        runs,
                    },
                });
                DeclaredKind::Analog {
                    unit: a.unit,
                    period: a.period,
                    coding,
                    significant: a.significant,
                    phase: a.phase,
                }
            }
        };
        declared.push(DeclaredChannel {
            name: channel.name,
            source_name: channel.source_name,
            source: channel.source,
            data,
            shaping: channel.shaping,
            overview_shift: None,
            requires: Vec::new(),
            codec: None,
        });
    }
    let mut declaration = Declaration {
        timebase,
        channels: declared,
        derived,
        sources: sources
            .into_iter()
            .map(|source| SourceHeader {
                format: source.format,
                files: source.files,
                timebase: source.timebase,
                origin: source.origin,
                align: source.align,
                stretch: source.stretch,
                instrument: source.instrument,
                software: source.software,
                begin_s: source.begin_s,
                trigger_s: source.trigger_s,
                rate: source.rate,
                extra: source.extra,
                converter: source.converter.or_else(|| options.converter.clone()),
                title: source.title,
                meta: source.meta,
            })
            .collect(),
        title: options.title.clone(),
        meta: options.meta.clone(),
        overview_shift: 0,
        requires: Vec::new(),
    };
    // A channel whose source has no `m` maps nowhere: the writer refuses its declaration.
    let maps: Vec<Mapping> = (0..declaration.channels.len())
        .map(|c| declaration.mapping(c).unwrap_or(Mapping::IDENTITY))
        .collect();
    match options.overview_shift {
        Some(shift) => declaration.overview_shift = shift,
        None => {
            // Each channel's own shift; the recording's is the densest's, and a channel states
            // its own where it differs.
            let shifts: Vec<u8> = (0..declaration.channels.len())
                .map(|c| mapping::finest_shift(spacing(&declaration, &maps, &items, c)))
                .collect();
            declaration.overview_shift = shifts.iter().copied().min().unwrap_or(62);
            for (channel, shift) in declaration.channels.iter_mut().zip(shifts) {
                channel.overview_shift = (shift != declaration.overview_shift).then_some(shift);
            }
        }
    }
    let mut writer = Writer::new(
        declaration,
        WriteOptions {
            level: options.level,
            block_bytes: options.block_bytes,
            promise_with_items: false,
            compression: options.compression,
        },
    )?;
    for (source, roles) in &options.roles {
        writer.roles(source, roles.clone());
    }
    for (source, keys) in &options.heads {
        writer.head(source, keys.clone());
    }
    for (source, annotation) in &options.annotations {
        match options.carried {
            true => writer.carried_annotation(source, annotation.clone())?,
            false => writer.annotation(source, annotation.clone())?,
        }
    }
    drain(&mut writer, &mut out)?;
    let names = (writer.declaration().channels.iter()).map(|c| c.name.clone());
    let channels = names.zip(maps).zip(feeds).zip(&items);
    let channels = channels.map(|(((name, map), feed), &(count, _))| (name, map, feed, count));
    let feed = Feed::new(channels.collect::<Vec<_>>(), options.block_bytes);
    feed.run(&mut writer, &mut out)?;
    let finished = writer.finish(
        length,
        &ends,
        Finish {
            bundle: options.bundle.clone(),
            lost_after,
            ..Finish::default()
        },
    )?;
    out.write_all(&finished.tail)?;
    out.flush()?;
    Ok(finished)
}

/// Channel `c`'s spacing in axis ticks (FORMAT.md, "Overview"): an analog channel's period times
/// its source's `m`, a digital one's span from its start to its end over its edges. `items`
/// holds each channel's count, which the encoder holds it to, and a digital channel's end. None
/// for a channel with no item.
pub fn spacing(
    declaration: &Declaration,
    maps: &[Mapping],
    items: &[(u64, i64)],
    c: usize,
) -> Option<Spacing> {
    let channel = declaration.channels.get(c)?;
    let &(count, end) = items.get(c)?;
    if count == 0 {
        return None;
    }
    match &channel.data {
        DeclaredKind::Analog { period, .. } => {
            let m = declaration.m(channel.source as usize)?;
            Some(Spacing::of_samples(*period, m))
        }
        DeclaredKind::Digital { .. } => {
            let start = declaration.start(c)?;
            let span = maps[c].axis(end)?.checked_sub(maps[c].axis(start)?)?;
            Spacing::of_edges(u64::try_from(span).ok()?.max(1), count)
        }
        DeclaredKind::Other { .. } => None,
    }
}

/// Encodes `recording` into memory.
pub fn encode(recording: Recording, options: &Options) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::new();
    encode_to(recording, options, &mut out)?;
    Ok(out)
}
