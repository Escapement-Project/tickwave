//! What the exports share: the channels asked for, and each one's changes in order (`Changes`). A
//! channel gives them from one block at a time, so an export holds a block of each and never the
//! recording.
//!
//! A sample goes at the tick it lies in, as a view draws it, also where its exact place is a part of
//! a tick later.

use std::io;
use std::ops::{ControlFlow, Range};
use std::vec;

use escapement_tickwave_format::decode::{BlockChannel, BlockRef, Footer};
use escapement_tickwave_format::header::{AnalogCoding, ChannelKind};
use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::{Grid, Sample};
use escapement_tickwave_format::samples::{Values, value_f64};
use escapement_tickwave_words::tr;

use crate::input::Input;
use crate::merge::listed;
use crate::recording;
use crate::saleae::SampleRate;
use crate::sigrok::Skipped;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Unreadable(#[from] recording::Error),
    #[error("no channel {name:?}; the recording has {has:?}")]
    NoChannel { name: String, has: Vec<String> },
    #[error("channel {0:?} is asked for twice")]
    Twice(String),
    /// Every channel asked for is left out.
    #[error("there is no channel to write{}", reasons(.0))]
    Nothing(Vec<Skipped>),
    #[error("the window holds none of the recording")]
    NoTime,
    #[error("it lasts too long for a VCD's times")]
    TooLong,
    /// Of a session file.
    #[error("at {rate} its samples take {bytes} bytes; {fits} is a rate that would do")]
    TooLarge {
        rate: SampleRate,
        bytes: u128,
        fits: SampleRate,
    },
    /// `progress` asked to stop.
    #[error("the export was stopped")]
    Stopped,
}

impl Error {
    /// Of `TooLarge` for a session file without a rate asked for: that, naming as `field` what
    /// takes a lower one, and a rate that would do as it is typed there.
    pub fn too_large(&self, field: &str) -> Option<(String, String)> {
        let &Self::TooLarge { rate, bytes, fits } = self else {
            return None;
        };
        let ((n, prefix), (fits, k)) = (scaled(rate), scaled(fits));
        let gigabytes = u64::try_from(bytes).unwrap_or(u64::MAX) as f64 / 1e9;
        let why = tr!(
            "it takes {rate} to have a sample at every edge, and that is {size} of samples. Give a \
             lower {field}, such as {fits}",
            rate = format!("{n} {prefix}Hz"),
            size = format!("{gigabytes:.1} GB"),
            field,
            fits = format!("{fits}{k}")
        );
        Some((why, format!("{fits}{k}")))
    }
}

fn reasons(left_out: &[Skipped]) -> String {
    (left_out.iter())
        .map(|s| format!("; {}: {}", s.name, s.reason))
        .collect()
}

/// What was written, in a format's own words.
pub struct Wrote {
    pub left_out: Vec<Skipped>,
    /// What the format couldn't hold, a line each.
    pub lost: Vec<String>,
    pub channels: usize,
    pub window: Range<i64>,
    /// How it counts time.
    pub times: String,
}

impl Wrote {
    /// What isn't in the file, a sentence each, as a form says it: the channels left out, then
    /// `lost`.
    pub fn missing(self) -> Vec<String> {
        let left_out = self.left_out.iter().map(Skipped::to_string);
        (left_out.chain(self.lost))
            .map(|line| {
                // One that starts with a name has it in quotes, and keeps it as it is.
                let mut chars = line.chars();
                let first = chars.next().map(char::to_uppercase);
                first.into_iter().flatten().chain(chars).collect()
            })
            .collect()
    }
}

/// `n` thousandths as a decimal.
pub fn thousandths(n: u64) -> String {
    let decimal = format!("{}.{:03}", n / 1000, n % 1000);
    decimal.trim_end_matches('0').trim_end_matches('.').into()
}

/// A rate as `SampleRate` parses it, in two parts: `12.5` and `M`.
pub fn scaled(rate: SampleRate) -> (String, &'static str) {
    let hz = rate.hz();
    let (places, prefix) = match hz {
        1_000_000_000.. => (9, "G"),
        1_000_000.. => (6, "M"),
        1_000.. => (3, "k"),
        _ => return (hz.to_string(), ""),
    };
    let unit = 10u64.pow(places as u32);
    let decimal = format!("{}.{:0places$}", hz / unit, hz % unit);
    let decimal = decimal.trim_end_matches('0').trim_end_matches('.');
    (decimal.into(), prefix)
}

/// What an export is asked for, as the recording has it.
pub struct Asked {
    /// With the lists of the picked channels read.
    pub footer: Footer,
    pub picked: Vec<usize>,
    pub left_out: Vec<Skipped>,
    pub window: Range<i64>,
}

impl Asked {
    /// `channels` in that order, or every one where there are none, over `window`, in ticks and cut
    /// to the recording, or all of it.
    pub fn of(
        input: &dyn Input,
        channels: &[String],
        window: Option<Range<i64>>,
    ) -> Result<Self, Error> {
        let mut footer = recording::footer(input)?;
        let (picked, left_out) = pick(&footer, channels)?;
        for &c in &picked {
            (footer.load_list(c, &mut recording::fetch(input))).map_err(recording::Error::from)?;
        }
        let length = footer.header.length;
        let window = window.map_or(0..length, |w| w.start.max(0)..w.end.min(length));
        match window.is_empty() {
            true => Err(Error::NoTime),
            false => Ok(Self {
                footer,
                picked,
                left_out,
                window,
            }),
        }
    }

    /// Whether channel `c` is analog.
    pub fn analog(&self, c: usize) -> bool {
        matches!(
            self.footer.header.channels[c].data,
            ChannelKind::Analog { .. }
        )
    }
}

/// The channels `asked` names, every one where it names none, but for those that can't be written.
fn pick(footer: &Footer, asked: &[String]) -> Result<(Vec<usize>, Vec<Skipped>), Error> {
    let h = &footer.header;
    let names: Vec<&String> = (h.channels.iter().map(|c| &c.name))
        .chain(h.derived.iter().map(|d| &d.name))
        .collect();
    let mut picked = Vec::with_capacity(names.len());
    for name in asked {
        let Some(c) = names.iter().position(|n| *n == name) else {
            return Err(Error::NoChannel {
                name: name.clone(),
                has: names.into_iter().cloned().collect(),
            });
        };
        if picked.contains(&c) {
            return Err(Error::Twice(name.clone()));
        }
        picked.push(c);
    }
    if asked.is_empty() {
        picked.extend(0..names.len());
    }
    let mut left_out = Vec::new();
    picked.retain(|&c| {
        let reason = match c.checked_sub(h.channels.len()) {
            Some(d) => tr!(
                "it is worked out from {names}, not recorded",
                names = listed(&h.derived[d].operands)
            ),
            None if footer.available(c) => return true,
            None => tr!("it needs a later version of tickwave to read it").to_owned(),
        };
        let name = names[c].clone();
        left_out.push(Skipped { name, reason });
        false
    });
    match picked.is_empty() {
        true => Err(Error::Nothing(left_out)),
        false => Ok((picked, left_out)),
    }
}

/// What a channel holds from a tick on.
#[derive(Clone, Copy, PartialEq)]
pub enum Value {
    Unknown,
    Level(bool),
    /// Of an `int` channel, a code that is itself the value.
    Real(Sample),
}

/// Where a channel changes, and to what.
pub type Change = (i64, Value);

/// The recording's blocks, as the channels ask for them.
pub struct Blocks<'a> {
    input: &'a dyn Input,
    pub footer: &'a Footer,
    /// What `progress` gets.
    pub written: i64,
    pub total: i64,
    progress: &'a mut dyn FnMut(i64, i64) -> ControlFlow<()>,
}

impl<'a> Blocks<'a> {
    pub fn new(
        input: &'a dyn Input,
        footer: &'a Footer,
        total: i64,
        progress: &'a mut dyn FnMut(i64, i64) -> ControlFlow<()>,
    ) -> Self {
        Self {
            input,
            footer,
            written: 0,
            total,
            progress,
        }
    }

    pub fn go_on(&mut self) -> Result<(), Error> {
        match (self.progress)(self.written, self.total) {
            ControlFlow::Continue(()) => Ok(()),
            ControlFlow::Break(()) => Err(Error::Stopped),
        }
    }

    /// The next of `left`, channel `c`'s, decoded; None where none is left.
    fn next(
        &mut self,
        c: usize,
        left: &mut vec::IntoIter<BlockRef>,
    ) -> Result<Option<BlockChannel>, Error> {
        let Some(b) = left.next() else {
            return Ok(None);
        };
        self.go_on()?;
        Ok(Some(recording::block(self.input, self.footer, c, &b)?))
    }

    /// Where channel `c`'s blocks lie, and which of them hold the window.
    fn covering(
        &self,
        c: usize,
        window: &Range<i64>,
    ) -> Result<(Vec<BlockRef>, Range<usize>), Error> {
        let refs = (self.footer.block_refs(c, recording::fetch(self.input)))
            .map_err(recording::Error::from)?;
        let covering = Footer::blocks_covering(&refs, window.start, window.end);
        Ok((refs, covering))
    }
}

/// A channel's changes in order, the next one looked at but not taken.
pub struct Changes {
    /// What the channel holds before `next`.
    pub shown: Value,
    pub next: Option<Change>,
    track: Track,
}

enum Track {
    Wire(Wire),
    Trace(Trace),
}

impl Changes {
    /// Channel `c`'s, with its value at the window's start taken.
    pub fn new(c: usize, blocks: &mut Blocks<'_>, window: &Range<i64>) -> Result<Self, Error> {
        let track = match blocks.footer.header.channels[c].data {
            ChannelKind::Analog { .. } => Track::Trace(Trace::new(c, blocks, window)?),
            _ => Track::Wire(Wire::new(c, blocks, window)?),
        };
        let mut changes = Self {
            shown: Value::Unknown,
            next: None,
            track,
        };
        changes.take(blocks)?;
        while changes.next.is_some_and(|(tick, _)| tick <= window.start) {
            changes.take(blocks)?;
        }
        Ok(changes)
    }

    /// Takes the next change.
    pub fn take(&mut self, blocks: &mut Blocks<'_>) -> Result<(), Error> {
        if let Some((_, value)) = self.next {
            self.shown = value;
        }
        self.next = match &mut self.track {
            Track::Wire(w) => w.next(blocks)?,
            Track::Trace(t) => t.next(blocks)?,
        };
        Ok(())
    }
}

pub const LISTED: &str = "an available channel's mapping and lists, read before its blocks";
const KIND: &str = "a block decodes each channel as the header has it";

/// A digital channel's changes in order, all by source tick: its start, its edges, each gap's two
/// ends, and its own end.
struct Wire {
    c: usize,
    map: Mapping,
    /// Not yet decoded.
    blocks: vec::IntoIter<BlockRef>,
    /// The edges not yet taken of the block in hand.
    edges: vec::IntoIter<i64>,
    level: bool,
    start: Option<i64>,
    end: Option<i64>,
    /// The next gap, and whether its start was given.
    gap: usize,
    lost: bool,
}

impl Wire {
    /// From the start of the block that holds the window's.
    fn new(c: usize, blocks: &mut Blocks<'_>, window: &Range<i64>) -> Result<Self, Error> {
        let footer = blocks.footer;
        let (mut refs, covering) = blocks.covering(c, window)?;
        let from = refs[covering.start].start;
        let map = footer.mapping(c).expect(LISTED);
        let gaps = footer.gaps(c).expect(LISTED);
        let ChannelKind::Digital { end, .. } = footer.header.channels[c].data else {
            unreachable!("{KIND}")
        };
        refs.truncate(covering.end);
        let mut left = refs.split_off(covering.start).into_iter();
        let Some(BlockChannel::Digital {
            initial,
            edges,
            source,
        }) = blocks.next(c, &mut left)?
        else {
            unreachable!("{KIND}")
        };
        Ok(Self {
            c,
            map,
            blocks: left,
            edges: source.unwrap_or(edges).into_iter(),
            level: initial,
            start: footer.channel_start(c),
            end: Some(end),
            // The block's level already has the gaps that end before it.
            gap: gaps.partition_point(|g| map.axis_saturating(g.to) < from),
            lost: false,
        })
    }

    fn next(&mut self, blocks: &mut Blocks<'_>) -> Result<Option<Change>, Error> {
        let axis = |k| self.map.axis_saturating(k);
        if let Some(start) = self.start.take() {
            return Ok(Some((axis(start), Value::Level(self.level))));
        }
        while self.edges.as_slice().is_empty() {
            match blocks.next(self.c, &mut self.blocks)? {
                Some(BlockChannel::Digital { edges, source, .. }) => {
                    self.edges = source.unwrap_or(edges).into_iter();
                }
                Some(BlockChannel::Analog { .. }) => unreachable!("{KIND}"),
                None => break,
            }
        }
        let gap = blocks.footer.gaps(self.c).expect(LISTED).get(self.gap);
        let turn = match gap {
            Some(g) if self.lost => Some(g.to),
            Some(g) => Some(g.from),
            None => self.end,
        };
        // No edge lies in a gap or at either of its ends, nor at the channel's end.
        if let Some(&edge) = self.edges.as_slice().first()
            && turn.is_none_or(|t| edge < t)
        {
            self.edges.next();
            self.level = !self.level;
            return Ok(Some((axis(edge), Value::Level(self.level))));
        }
        let value = match gap {
            Some(g) if self.lost => {
                self.level = g.level;
                self.lost = false;
                self.gap += 1;
                Value::Level(g.level)
            }
            Some(_) => {
                self.lost = true;
                Value::Unknown
            }
            None => {
                self.end = None;
                Value::Unknown
            }
        };
        Ok(turn.map(|t| (axis(t), value)))
    }
}

/// An analog channel's changes in order: each sample that differs from the one before, and where a
/// run of samples ends with no other to follow it at once.
struct Trace {
    c: usize,
    map: Mapping,
    grid: Grid,
    coding: AnalogCoding,
    first: i64,
    count: u64,
    /// The channel's kept end, in the grid's units.
    cap: Option<i128>,
    blocks: vec::IntoIter<BlockRef>,
    /// The block in hand, its first sample's index, and the next sample's.
    values: Values,
    base: u64,
    index: u64,
    /// The next break.
    run: usize,
    value: Value,
    ended: bool,
}

impl Trace {
    /// From the start of the block that holds the last sample at or before the window's start.
    fn new(c: usize, blocks: &Blocks<'_>, window: &Range<i64>) -> Result<Self, Error> {
        let footer = blocks.footer;
        let channel = &footer.header.channels[c];
        let ChannelKind::Analog {
            first,
            count,
            coding,
            ..
        } = channel.data
        else {
            unreachable!("{KIND}")
        };
        let grid = footer.grid(c).expect(LISTED);
        let (mut refs, covering) = blocks.covering(c, window)?;
        let holds = |b: &BlockRef| {
            b.row.items(false) > 0
                && (footer.sample_axis_tick(c, b.first_index)).is_some_and(|t| t <= window.start)
        };
        let from = (refs[..=covering.start].iter().rposition(holds)).unwrap_or(0);
        let index = refs[from].first_index;
        refs.truncate(covering.end);
        Ok(Self {
            c,
            map: footer.mapping(c).expect(LISTED),
            grid,
            coding,
            first,
            count,
            cap: (channel.shaping.kept).map(|k| i128::from(k.to) * i128::from(grid.d())),
            blocks: refs.split_off(from).into_iter(),
            values: Values::F32(Vec::new()),
            base: index,
            index,
            run: (footer.breaks(c).expect(LISTED)).partition_point(|b| b.index <= index),
            value: Value::Unknown,
            ended: false,
        })
    }

    fn next(&mut self, blocks: &mut Blocks<'_>) -> Result<Option<Change>, Error> {
        let breaks = blocks.footer.breaks(self.c).expect(LISTED);
        loop {
            let i = self.index;
            let last = i == self.count && self.count > 0 && !self.ended;
            if last || breaks.get(self.run).is_some_and(|b| b.index == i) {
                match last {
                    true => self.ended = true,
                    false => self.run += 1,
                }
                let over = (self.grid)
                    .sample_time(self.first, breaks, self.count, i - 1, self.cap)
                    .expect("a sample before the run's end")
                    .end;
                let over = self.axis(over);
                if last || over < self.axis(self.grid.sample_place(self.first, breaks, i)) {
                    self.value = Value::Unknown;
                    return Ok(Some((over, Value::Unknown)));
                }
            }
            let Some(sample) = self.values.get((i - self.base) as usize) else {
                match blocks.next(self.c, &mut self.blocks)? {
                    Some(BlockChannel::Analog {
                        first_index,
                        values,
                    }) => (self.base, self.values) = (first_index, values),
                    Some(BlockChannel::Digital { .. }) => unreachable!("{KIND}"),
                    None => return Ok(None),
                }
                continue;
            };
            self.index += 1;
            let value = self.real(sample);
            if value != self.value {
                self.value = value;
                let place = self.grid.sample_place(self.first, breaks, i);
                return Ok(Some((self.axis(place), value)));
            }
        }
    }

    /// The axis tick of a place on the grid. No sample's passes an i64, but the end of the last
    /// one's time can.
    fn axis(&self, place: i128) -> i64 {
        (self.map.axis_place(place, self.grid.d())).unwrap_or(i64::MAX)
    }

    fn real(&self, sample: Sample) -> Value {
        match self.coding {
            AnalogCoding::Int(int) if int.scale.is_some() || int.offset.is_some() => {
                Value::Real(Sample::F64(value_f64(sample, self.coding)))
            }
            _ => match sample {
                Sample::F32(v) if v.is_nan() => Value::Unknown,
                Sample::F64(v) if v.is_nan() => Value::Unknown,
                sample => Value::Real(sample),
            },
        }
    }
}
