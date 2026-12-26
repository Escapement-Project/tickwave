//! A recording written as a VCD (value change dump) file, IEEE 1364-2005 clause 18, which `vcd`
//! reads back. Start at `write`. It merges the channels by time, and each channel gives its changes
//! from one block at a time (`Wire`, `Trace`), so it holds a block of each and never the recording.
//!
//! A level that isn't known is `x`: where samples were lost, and outside the span a channel holds.
//! A real that isn't is `nan`, which is what the standard's `%.16g` prints for one.
//!
//! A sample goes at the tick it lies in, as a view draws it, also where its exact place is a part of
//! a tick later.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};
use std::io::{self, BufWriter, Write};
use std::ops::{ControlFlow, Range};
use std::vec;

use escapement_tickwave_format::decode::{BlockChannel, BlockRef, Footer};
use escapement_tickwave_format::header::{AnalogCoding, ChannelKind};
use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::{Grid, Ratio, Sample};
use escapement_tickwave_format::samples::{Values, value_f64};

use crate::input::Input;
use crate::recording;
use crate::vcd::UNITS;

pub use crate::sigrok::Skipped;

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
    /// `progress` asked to stop.
    #[error("the export was stopped")]
    Stopped,
}

fn reasons(left_out: &[Skipped]) -> String {
    (left_out.iter())
        .map(|s| format!("; {}: {}", s.name, s.reason))
        .collect()
}

/// What `write` wrote, and what a VCD couldn't hold of it.
#[derive(Debug)]
#[non_exhaustive]
pub struct Written {
    /// The ticks written.
    pub window: Range<i64>,
    pub channels: usize,
    /// The `$timescale`: 1, 10 or 100, and its unit.
    pub timescale: (u64, &'static str),
    /// The furthest a time lies from its tick, in thousandths of the timescale's unit, rounded up:
    /// 0 where every time is exact.
    pub error: u64,
    /// Channels written under another name, each with that name.
    pub renamed: Vec<(String, String)>,
    pub left_out: Vec<Skipped>,
    /// Changes not written, as the same channel changes again at the same time. Both edges of a
    /// pulse without width are.
    pub hidden: u64,
}

/// Changes written between two calls of `progress`, at the most.
const STEP: u64 = 1 << 16;

/// Writes `channels` of the recording `input` holds, in that order, or every one where there are
/// none, over `window`, in ticks and cut to the recording, or all of it. Times are the recording's
/// own. The first gives each channel's value there, and the last is where the window ends.
///
/// `progress` gets how many ticks of how many are written, and stops the run with `Break`.
pub fn write(
    input: &dyn Input,
    channels: &[String],
    window: Option<Range<i64>>,
    out: impl Write,
    progress: &mut dyn FnMut(i64, i64) -> ControlFlow<()>,
) -> Result<Written, Error> {
    let mut footer = recording::footer(input)?;
    let (picked, left_out) = pick(&footer, channels)?;
    for &c in &picked {
        (footer.load_list(c, &mut recording::fetch(input))).map_err(recording::Error::from)?;
    }
    let length = footer.header.length;
    let window = window.map_or(0..length, |w| w.start.max(0)..w.end.min(length));
    if window.is_empty() {
        return Err(Error::NoTime);
    }
    let mut scale = Scale::new(footer.header.timebase, window.end).ok_or(Error::TooLong)?;
    let given: Vec<&str> = (picked.iter())
        .map(|&c| footer.header.channels[c].name.as_str())
        .collect();
    let names = held(&given);
    let renamed = (given.iter().zip(&names))
        .filter(|(from, to)| from != to)
        .map(|(from, to)| ((*from).to_owned(), to.clone()))
        .collect();
    let mut blocks = Blocks {
        input,
        footer: &footer,
        written: 0,
        total: window.end - window.start,
        progress,
    };
    let mut vars = (picked.iter().zip(names).enumerate())
        .map(|(i, (&c, name))| Var::new(i, name, c, &mut blocks, &window))
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = BufWriter::with_capacity(1 << 16, out);
    declare(&mut out, scale.timescale, &vars)?;
    let hidden = dump(&mut out, &mut vars, &mut blocks, &mut scale, &window)?;
    out.flush()?;
    Ok(Written {
        window,
        channels: vars.len(),
        timescale: scale.timescale,
        error: scale.error(),
        renamed,
        left_out,
        hidden,
    })
}

/// The channels `asked` names, every one where it names none, but for those a VCD can't be given.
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
            Some(d) => format!(
                "it is worked out from {}, not recorded",
                h.derived[d].operands.join(" and ")
            ),
            None if footer.available(c) => return true,
            None => "it needs a later version of tickwave to read it".to_owned(),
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

/// `names` as a VCD can hold them, each still its own. A dot parts a scope from what it holds, and
/// each part is an identifier of printable ASCII, so any other character in one is a `_`.
fn held(names: &[&str]) -> Vec<String> {
    let part = |part: &str| {
        let part: String = (part.chars())
            .map(|c| if c.is_ascii_graphic() { c } else { '_' })
            .collect();
        match part.strip_suffix("$end") {
            _ if part.is_empty() => "_".to_owned(),
            // It would end the command that declares it.
            Some(start) => format!("{start}_end"),
            None => part,
        }
    };
    let held: Vec<String> = (names.iter())
        .map(|name| name.split('.').map(part).collect::<Vec<_>>().join("."))
        .collect();
    let same = names.iter().zip(&held).filter(|(name, held)| name == held);
    let mut taken: HashSet<String> = same.map(|(_, held)| held.clone()).collect();
    (names.iter().zip(held))
        .map(|(name, held)| {
            if *name == held {
                return held;
            }
            let mut own = held.clone();
            for n in 2.. {
                if taken.insert(own.clone()) {
                    break;
                }
                own = format!("{held}_{n}");
            }
            own
        })
        .collect()
}

/// Ticks as a VCD's times: whole numbers of its timescale.
struct Scale {
    timescale: (u64, &'static str),
    /// A tick lasts `num / den` of the timescale.
    num: u128,
    den: u128,
    /// The most a time was rounded by, in `1 / den` of the timescale.
    most: u128,
}

impl Scale {
    /// The coarsest timescale that every tick is a whole number of. Where there is none, the finest
    /// that keeps `end` below 2^53, the most ticks a recording has, so that the VCD converts back.
    /// None where no timescale can count to `end`.
    fn new(timebase: Ratio, end: i64) -> Option<Self> {
        let all = || {
            UNITS.iter().flat_map(|&(unit, a_second)| {
                [100, 10, 1].map(|n| Self {
                    timescale: (n, unit),
                    num: u128::from(timebase.den()) * u128::from(a_second),
                    den: u128::from(timebase.num()) * u128::from(n),
                    most: 0,
                })
            })
        };
        let counts = |s: &Self, most: u128| {
            (end as u128)
                .checked_mul(s.num)
                .is_some_and(|p| p / s.den < most)
        };
        all()
            .find(|s| s.num.is_multiple_of(s.den) && counts(s, 1 << 63))
            .or_else(|| all().rfind(|s| counts(s, 1 << 53)))
    }

    /// The time of `tick`, which isn't past the end `new` was given, to the nearest.
    fn at(&mut self, tick: i64) -> u64 {
        let place = tick as u128 * self.num;
        let (whole, past) = (place / self.den, place % self.den);
        let up = 2 * past >= self.den;
        self.most = self.most.max(if up { self.den - past } else { past });
        whole as u64 + u64::from(up)
    }

    /// `Written::error`.
    fn error(&self) -> u64 {
        (self.most * u128::from(self.timescale.0) * 1000).div_ceil(self.den) as u64
    }
}

/// What a channel holds from a tick on.
#[derive(Clone, Copy, PartialEq)]
enum Value {
    Unknown,
    Level(bool),
    /// Of an `int` channel, a code that is itself the value.
    Real(Sample),
}

/// Where a channel changes, and to what.
type Change = (i64, Value);

/// A channel in the VCD.
struct Var {
    id: String,
    name: String,
    /// The last value written.
    shown: Value,
    /// The first change not yet taken.
    next: Option<Change>,
    track: Track,
}

enum Track {
    Wire(Wire),
    Trace(Trace),
}

impl Var {
    /// The `i`th variable: channel `c`, with its value at the window's start taken.
    fn new(
        i: usize,
        name: String,
        c: usize,
        blocks: &mut Blocks<'_>,
        window: &Range<i64>,
    ) -> Result<Self, Error> {
        let track = match blocks.footer.header.channels[c].data {
            ChannelKind::Analog { .. } => Track::Trace(Trace::new(c, blocks, window)?),
            _ => Track::Wire(Wire::new(c, blocks, window)?),
        };
        let mut var = Self {
            id: id(i),
            name,
            shown: Value::Unknown,
            next: None,
            track,
        };
        var.advance(blocks)?;
        while let Some((tick, value)) = var.next
            && tick <= window.start
        {
            var.shown = value;
            var.advance(blocks)?;
        }
        Ok(var)
    }

    fn advance(&mut self, blocks: &mut Blocks<'_>) -> Result<(), Error> {
        self.next = match &mut self.track {
            Track::Wire(w) => w.next(blocks)?,
            Track::Trace(t) => t.next(blocks)?,
        };
        Ok(())
    }

    /// Writes the value shown.
    fn put(&self, out: &mut impl Write) -> io::Result<()> {
        let id = &self.id;
        match (self.shown, &self.track) {
            (Value::Level(level), _) => writeln!(out, "{}{id}", u8::from(level)),
            (Value::Unknown, Track::Wire(_)) => writeln!(out, "x{id}"),
            (Value::Unknown, Track::Trace(_)) => writeln!(out, "rnan {id}"),
            (Value::Real(Sample::U64(v)), _) => writeln!(out, "r{v} {id}"),
            (Value::Real(Sample::I64(v)), _) => writeln!(out, "r{v} {id}"),
            // An exponent where `Display` would write a row of zeros. Each gives the fewest digits
            // that read back to the value in the type it has.
            (Value::Real(Sample::F32(v)), _) => match plain(v.into()) {
                true => writeln!(out, "r{v} {id}"),
                false => writeln!(out, "r{v:e} {id}"),
            },
            (Value::Real(Sample::F64(v)), _) => match plain(v) {
                true => writeln!(out, "r{v} {id}"),
                false => writeln!(out, "r{v:e} {id}"),
            },
        }
    }
}

fn plain(v: f64) -> bool {
    v == 0.0 || (1e-5..1e16).contains(&v.abs())
}

/// The `i`th identifier code: the numbers from 1 in the 94 printable characters.
fn id(i: usize) -> String {
    let mut id = String::new();
    let mut n = i + 1;
    while n > 0 {
        n -= 1;
        id.push(char::from(b'!' + (n % 94) as u8));
        n /= 94;
    }
    id
}

/// Writes the header: the timescale and each variable in its scopes, which open and close as the
/// order of the channels has it.
fn declare(out: &mut impl Write, (n, unit): (u64, &str), vars: &[Var]) -> io::Result<()> {
    writeln!(out, "$version tickwave {} $end", env!("CARGO_PKG_VERSION"))?;
    writeln!(out, "$timescale {n} {unit} $end")?;
    let mut open: Vec<&str> = Vec::new();
    for var in vars {
        let mut scopes: Vec<&str> = var.name.split('.').collect();
        let name = scopes.pop().unwrap_or_default();
        let shared = (open.iter().zip(&scopes))
            .take_while(|(a, b)| a == b)
            .count();
        for _ in shared..open.len() {
            writeln!(out, "$upscope $end")?;
        }
        for scope in &scopes[shared..] {
            writeln!(out, "$scope module {scope} $end")?;
        }
        open = scopes;
        let kind = match var.track {
            Track::Wire(_) => "wire 1",
            Track::Trace(_) => "real 64",
        };
        writeln!(out, "$var {kind} {} {name} $end", var.id)?;
    }
    for _ in open {
        writeln!(out, "$upscope $end")?;
    }
    writeln!(out, "$enddefinitions $end")
}

/// Writes every channel's value at the window's start, then its changes to the window's end, merged
/// by time. How many changes another at the same time hides.
fn dump(
    out: &mut impl Write,
    vars: &mut [Var],
    blocks: &mut Blocks<'_>,
    scale: &mut Scale,
    window: &Range<i64>,
) -> Result<u64, Error> {
    let mut now = scale.at(window.start);
    writeln!(out, "#{now}\n$dumpvars")?;
    let mut queue = BinaryHeap::with_capacity(vars.len());
    for (i, var) in vars.iter().enumerate() {
        var.put(out)?;
        queue.extend(var.next.map(|(tick, _)| Reverse((tick, i))));
    }
    writeln!(out, "$end")?;
    let (mut taken, mut hidden) = (0u64, 0);
    while let Some(Reverse((first, i))) = queue.pop()
        && first < window.end
    {
        blocks.written = first - window.start;
        taken += 1;
        if taken.is_multiple_of(STEP) {
            blocks.go_on()?;
        }
        let var = &mut vars[i];
        let time = scale.at(first);
        let before = var.shown;
        let mut changes = 0;
        while let Some((tick, value)) = var.next
            && tick < window.end
            && scale.at(tick) == time
        {
            var.shown = value;
            changes += 1;
            var.advance(blocks)?;
        }
        queue.extend(var.next.map(|(tick, _)| Reverse((tick, i))));
        if var.shown == before {
            hidden += changes;
            continue;
        }
        hidden += changes - 1;
        if time != now {
            now = time;
            writeln!(out, "#{now}")?;
        }
        var.put(out)?;
    }
    writeln!(out, "#{}", scale.at(window.end))?;
    Ok(hidden)
}

/// The recording's blocks, as the channels ask for them.
struct Blocks<'a> {
    input: &'a dyn Input,
    footer: &'a Footer,
    /// `progress`'s ticks.
    written: i64,
    total: i64,
    progress: &'a mut dyn FnMut(i64, i64) -> ControlFlow<()>,
}

impl Blocks<'_> {
    fn go_on(&mut self) -> Result<(), Error> {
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

const LISTED: &str = "an available channel's mapping and lists, read before its blocks";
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
