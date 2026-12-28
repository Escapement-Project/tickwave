//! Saleae Logic 2's binary export: a directory with one file a channel, as Logic 2 and its headless
//! server write them. Logic 8, Logic Pro 8 and Logic Pro 16 write version 0; the Logic MSO writes
//! version 1.
//!
//! Every file, little-endian: `<SALEAE>`, i32 version, i32 type (0 digital, 1 analog).
//! - Version 0, digital: u32 initial level, f64 begin, f64 end, u64 count, then `count` f64
//!   transition times in seconds. The file records no sample rate: see [`Headers::read`].
//! - Version 0, analog: f64 begin, u64 sample rate, u64 downsample, u64 count, then `count` f32
//!   volts.
//! - Version 1: i64 chunk count, then the chunks. Digital: u32 initial level, f64 sample rate, f64
//!   begin, f64 end, i64 count, then the times. Analog: f64 begin, f64 trigger, f64 sample rate, u64
//!   downsample, u64 count, then the volts.
//!
//! Saleae documents a digital file's chunks as stretches of a capture with data missing between
//! them, so what lies between two is a gap. An analog file of more than one is refused. It
//! documents an analog sample as `downsample / rate` seconds after the one before it, and the
//! begin as the first one's time. No export from a device with more than one chunk, or with a
//! downsample other than 1, has been checked.
//!
//! The files of one export all begin at the latest start among them. Files of one capture exported
//! apart keep their own: a Logic MSO's two ports start tens of milliseconds apart.

use std::fmt;
use std::num::NonZeroU64;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Digital, Gap, RateOrigin, Ratio, Recording, Samples, Source,
    SourceFormat,
};
use serde::Deserialize;

use crate::input::{self, Input, Items, Open};

const MAGIC: &[u8; 8] = b"<SALEAE>";
/// The longest header, read whole before the version is known.
const LONGEST_HEADER: usize = 64;

/// How far an edge, or a digital file's begin, may sit from the tick grid, in ticks, before the
/// source is refused. The recordings measured so far sit within 6.4e-4.
pub const GRID_TOLERANCE: f64 = 0.01;

/// An analog file's begin, off the digital channels' grid, is stated to a thousandth of a tick.
const PHASE_DEN: i64 = 1000;

/// The highest sample rate a version 0 export's rate is inferred as, in hertz.
const MOST_INFERRED: u64 = 1_000_000_000;

/// How far from a tick of a candidate rate an edge may sit, in seconds: `GRID_TOLERANCE` of the
/// fastest candidate's tick. In ticks alone a slow rate's hundredth is long, and an edge or two
/// fit a rate that would move them. Ticks of two rates that divide 1 GHz are the same or at least
/// 1 ns apart, so an edge on the capture's tick is never this close to another.
const INFERRED_TOLERANCE: f64 = GRID_TOLERANCE / MOST_INFERRED as f64;

/// How far rounding alone can put an edge from its tick, in steps of an `f64` as large as the file's
/// begin or end, whichever is further from zero. The end counts for an early edge too: Logic 2's
/// times carry the rounding of the whole capture, not of their own size. With what `tick_of` rounds,
/// its version 0 exports come to 1.7 steps, and to 2.7 in captures under a millisecond. From 4.5
/// hours on, this is more than `INFERRED_TOLERANCE`.
const ROUNDING_STEPS: f64 = 4.0;

/// Edges from the start of each file that every candidate rate is tried on before it gets a pass
/// over all of them.
const PROBE: u64 = 256;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path}: not a Saleae binary export")]
    NotSaleae { path: PathBuf },
    #[error("{path}: {what} is not supported")]
    Unsupported { path: PathBuf, what: String },
    #[error("{path}: {len} bytes, but the header promises {expected}")]
    Length {
        path: PathBuf,
        len: u64,
        expected: u128,
    },
    #[error("{path}: sample rate {rate} is not a whole number of hertz")]
    Rate { path: PathBuf, rate: f64 },
    #[error("{path}: records a sample rate of {recorded}, which does not divide the {given} given")]
    RateDiffers {
        path: PathBuf,
        recorded: SampleRate,
        given: SampleRate,
    },
    #[error(
        "{path}: records a sample rate of {rate}, which does not divide {fastest}'s \
         {fastest_rate}: convert them separately and join them with `tickwave merge --align`"
    )]
    RatesApart {
        path: PathBuf,
        rate: SampleRate,
        fastest: PathBuf,
        fastest_rate: SampleRate,
    },
    #[error(
        "the export's digital files don't record their sample rate, and {0}: give the rate the \
         capture ran at"
    )]
    NoRate(&'static str),
    #[error("{path}: its begin, {begin}, is no time")]
    AnalogNoBegin { path: PathBuf, begin: f64 },
    #[error(
        "{path}: its start lies {residual:.4} samples off {first}'s sample grid. Files of two \
         captures don't belong in one folder"
    )]
    StartOffGrid {
        path: PathBuf,
        first: PathBuf,
        residual: f64,
    },
    #[error("{path}: edge {index} lies {residual:.3} samples off the sample grid")]
    OffGrid {
        path: PathBuf,
        index: u64,
        residual: f64,
    },
    #[error("{path}: edge {index} at tick {tick} does not follow tick {previous}")]
    NotIncreasing {
        path: PathBuf,
        index: u64,
        tick: i64,
        previous: i64,
    },
    #[error("{path}: edge {index} at tick {tick} lies outside the capture, ticks {start}..{end}")]
    OutOfCapture {
        path: PathBuf,
        index: u64,
        tick: i64,
        start: i64,
        end: i64,
    },
    #[error("{path}: {what} differs from {first}'s")]
    Mismatch {
        path: PathBuf,
        first: PathBuf,
        what: &'static str,
    },
    #[error("no {0} in the export")]
    NoFile(String),
    #[error("no channels named")]
    NoChannels,
}

/// A Saleae export's version, which sets its files' layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Version {
    V0,
    V1,
}

/// A sample rate in whole hertz, from 1 Hz to below 2^53 Hz, as a recording's timebase holds it.
/// It reads from text as a number with an optional fraction and a `k`, `M` or `G` suffix, such as
/// `50M` or `12.5M`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct SampleRate(NonZeroU64);

impl SampleRate {
    pub fn new(hz: u64) -> Option<Self> {
        NonZeroU64::new(hz).filter(|n| n.get() < 1 << 53).map(Self)
    }

    pub fn hz(self) -> u64 {
        self.0.get()
    }

    /// The rate a timebase of whole ticks a second holds, as a Saleae recording's does.
    pub fn of_timebase(timebase: Ratio) -> Option<Self> {
        (timebase.den() == 1)
            .then(|| Self::new(timebase.num()))
            .flatten()
    }

    /// A rate a file records as a float, if it is a whole number of hertz in range.
    fn from_f64(rate: f64) -> Option<Self> {
        (rate.fract() == 0.0 && rate >= 1.0 && rate < 2f64.powi(53))
            .then(|| Self::new(rate as u64))
            .flatten()
    }
}

impl From<SampleRate> for Ratio {
    fn from(rate: SampleRate) -> Self {
        Ratio::whole(rate.0)
    }
}

impl fmt::Display for SampleRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} Hz", self.hz())
    }
}

impl TryFrom<String> for SampleRate {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

impl FromStr for SampleRate {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let wrong =
            || format!("expected a rate in hertz, such as 50000000, 50M or 12.5M; got {s:?}");
        let t = s.trim();
        let (number, scale) = match t.char_indices().last() {
            Some((at, 'k')) => (&t[..at], 1_000u64),
            Some((at, 'M')) => (&t[..at], 1_000_000),
            Some((at, 'G')) => (&t[..at], 1_000_000_000),
            _ => (t, 1),
        };
        let number = number.trim_end();
        let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
        let digits = |d: &str| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit());
        if !digits(whole) || !(fraction.is_empty() || digits(fraction)) {
            return Err(wrong());
        }
        let fraction = fraction.trim_end_matches('0');
        let denominator = u32::try_from(fraction.len())
            .ok()
            .and_then(|n| 10u64.checked_pow(n))
            .ok_or_else(wrong)?;
        let whole: u64 = whole.parse().map_err(|_| wrong())?;
        let part: u64 = if fraction.is_empty() {
            0
        } else {
            fraction.parse().map_err(|_| wrong())?
        };
        let scaled_part = part.checked_mul(scale).ok_or_else(wrong)?;
        if scaled_part % denominator != 0 {
            return Err(format!("{s:?} is not a whole number of hertz"));
        }
        let hz = whole
            .checked_mul(scale)
            .and_then(|w| w.checked_add(scaled_part / denominator))
            .ok_or_else(wrong)?;
        Self::new(hz).ok_or_else(|| format!("{s:?}: a rate is from 1 Hz to below 2^53 Hz"))
    }
}

/// A file whose header has been read.
struct File {
    path: PathBuf,
    input: Arc<dyn Input>,
    size: u64,
    /// The file's first bytes, as many as the longest header.
    head: Vec<u8>,
}

impl File {
    fn open(path: PathBuf, input: Arc<dyn Input>) -> Result<(Self, Version, i32), Error> {
        let size = input.size();
        let mut head = vec![0; size.min(LONGEST_HEADER as u64) as usize];
        input.read_at(0, &mut head);
        if head.len() < 16 || &head[..8] != MAGIC {
            return Err(Error::NotSaleae { path });
        }
        let file = Self {
            path,
            input,
            size,
            head,
        };
        let kind = file.i32_at(12);
        let version = match file.i32_at(8) {
            0 => Version::V0,
            1 => {
                file.need(24)?;
                Version::V1
            }
            v => return Err(file.unsupported(format!("export version {v}"))),
        };
        Ok((file, version, kind))
    }

    fn i32_at(&self, at: usize) -> i32 {
        i32::from_le_bytes(self.head[at..at + 4].try_into().unwrap())
    }

    fn i64_at(&self, at: usize) -> i64 {
        i64::from_le_bytes(self.head[at..at + 8].try_into().unwrap())
    }

    fn f64_at(&self, at: usize) -> f64 {
        f64::from_le_bytes(self.head[at..at + 8].try_into().unwrap())
    }

    fn unsupported(&self, what: String) -> Error {
        Error::Unsupported {
            path: self.path.clone(),
            what,
        }
    }

    fn need(&self, header: usize) -> Result<(), Error> {
        if self.size < header as u64 {
            return Err(Error::Length {
                path: self.path.clone(),
                len: self.size,
                expected: header as u128,
            });
        }
        Ok(())
    }

    /// Checks the file holds its header and exactly `count` items of `size` bytes after it.
    fn check_length(&self, header: usize, count: i64, size: u128) -> Result<u64, Error> {
        let expected = header as u128 + size * count.max(0) as u128;
        if count < 0 || u128::from(self.size) != expected {
            return Err(Error::Length {
                path: self.path.clone(),
                len: self.size,
                expected,
            });
        }
        Ok(count as u64)
    }

    /// The file's `N`-byte items after its header.
    fn items<const N: usize>(&self, header: usize, count: u64) -> Items<N> {
        Items::new(Arc::clone(&self.input), header as u64, count)
    }

    fn check_rate(&self, rate: f64) -> Result<SampleRate, Error> {
        SampleRate::from_f64(rate).ok_or_else(|| Error::Rate {
            path: self.path.clone(),
            rate,
        })
    }
}

/// One digital file, its headers checked.
struct DigitalFile {
    file: File,
    version: Version,
    /// None in version 0, which records none.
    rate: Option<SampleRate>,
    /// The first chunk's.
    begin: f64,
    /// Edges in every chunk.
    count: u64,
    /// One at least; a version 0 file is one.
    chunks: Vec<Chunk>,
}

/// A stretch of a digital channel.
#[derive(Clone, Copy)]
struct Chunk {
    initial: bool,
    begin: f64,
    end: f64,
    count: u64,
    /// Where its times start in the file.
    at: u64,
}

impl Chunk {
    /// The level after its last edge.
    fn last(&self) -> bool {
        self.initial ^ (self.count % 2 == 1)
    }
}

/// What a digital file's chunks say of its channel, in ticks from its begin.
struct Known {
    initial: bool,
    end: i64,
    gaps: Vec<Gap>,
    /// Chunks that start where the one before them ends, at another level: an edge there, of no
    /// chunk's, before chunk `.0`'s own.
    joins: Vec<(usize, i64)>,
}

/// One analog file, its header checked.
struct AnalogFile {
    file: File,
    version: Version,
    begin: f64,
    /// None in version 0, which records none.
    trigger: Option<f64>,
    rate: SampleRate,
    /// Periods of `rate` from one sample to the next.
    downsample: u64,
    count: u64,
    header: usize,
}

enum Opened {
    Digital(DigitalFile),
    Analog(AnalogFile),
}

impl Opened {
    fn digital(&self) -> Option<&DigitalFile> {
        match self {
            Opened::Digital(d) => Some(d),
            Opened::Analog(_) => None,
        }
    }

    fn begin(&self) -> f64 {
        match self {
            Opened::Digital(d) => d.begin,
            Opened::Analog(a) => a.begin,
        }
    }

    fn file(&self) -> &File {
        match self {
            Opened::Digital(d) => &d.file,
            Opened::Analog(a) => &a.file,
        }
    }

    fn version(&self) -> Version {
        match self {
            Opened::Digital(d) => d.version,
            Opened::Analog(a) => a.version,
        }
    }

    fn rate(&self) -> Option<SampleRate> {
        match self {
            Opened::Digital(d) => d.rate,
            Opened::Analog(a) => Some(a.rate),
        }
    }
}

fn tick_of(t: f64, begin: f64, rate: SampleRate) -> f64 {
    (t - begin) * rate.hz() as f64
}

fn open(path: PathBuf, input: Arc<dyn Input>) -> Result<Opened, Error> {
    let (file, version, kind) = File::open(path, input)?;
    match (version, kind) {
        (Version::V0, 0) => {
            const HEADER: usize = 44;
            file.need(HEADER)?;
            let initial = u32::from_le_bytes(file.head[16..20].try_into().unwrap());
            let chunk = Chunk {
                initial: level(&file, initial)?,
                begin: file.f64_at(20),
                end: file.f64_at(28),
                count: file.check_length(HEADER, file.i64_at(36), 8)?,
                at: HEADER as u64,
            };
            Ok(Opened::Digital(DigitalFile {
                file,
                version,
                rate: None,
                begin: chunk.begin,
                count: chunk.count,
                chunks: vec![chunk],
            }))
        }
        (Version::V1, 0) => chunked(file),
        (Version::V0, 1) => {
            const HEADER: usize = 48;
            file.need(HEADER)?;
            let (begin, rate) = (file.f64_at(16), file.i64_at(24) as f64);
            let downsample = file.i64_at(32);
            let count = file.check_length(HEADER, file.i64_at(40), 4)?;
            analog(file, version, begin, None, rate, downsample, count, HEADER)
        }
        (Version::V1, 1) => {
            const HEADER: usize = 64;
            let chunks = file.i64_at(16);
            if chunks != 1 {
                return Err(file.unsupported(format!("{chunks} analog chunks")));
            }
            file.need(HEADER)?;
            let (begin, trigger, rate) = (file.f64_at(24), file.f64_at(32), file.f64_at(40));
            let downsample = file.i64_at(48);
            let count = file.check_length(HEADER, file.i64_at(56), 4)?;
            analog(
                file,
                version,
                begin,
                Some(trigger),
                rate,
                downsample,
                count,
                HEADER,
            )
        }
        (_, kind) => Err(file.unsupported(format!("channel type {kind}"))),
    }
}

fn level(file: &File, initial: u32) -> Result<bool, Error> {
    match initial {
        0 => Ok(false),
        1 => Ok(true),
        n => Err(file.unsupported(format!("initial state {n}"))),
    }
}

/// A version 1 digital file, its chunks' headers read one after another.
fn chunked(file: File) -> Result<Opened, Error> {
    const START: u64 = 24;
    const HEADER: u64 = 36;
    let stated = file.i64_at(16);
    if stated < 1 {
        return Err(file.unsupported(format!("{stated} chunks")));
    }
    let length = |expected: u128| Error::Length {
        path: file.path.clone(),
        len: file.size,
        expected,
    };
    let mut chunks: Vec<Chunk> = Vec::new();
    let mut rate: Option<SampleRate> = None;
    let mut count = 0;
    let mut at = START;
    for _ in 0..stated {
        if file.size - at < HEADER {
            return Err(length(u128::from(at + HEADER)));
        }
        let mut header = [0; HEADER as usize];
        file.input.read_at(at, &mut header);
        let eight = |i: usize| <[u8; 8]>::try_from(&header[i..i + 8]).unwrap();
        at += HEADER;
        let edges = i64::from_le_bytes(eight(28));
        let bytes = 8 * edges.max(0) as u128;
        if edges < 0 || bytes > u128::from(file.size - at) {
            return Err(length(u128::from(at) + bytes));
        }
        let recorded = file.check_rate(f64::from_le_bytes(eight(4)))?;
        if *rate.get_or_insert(recorded) != recorded {
            return Err(file.unsupported("chunks at different sample rates".to_owned()));
        }
        chunks.push(Chunk {
            initial: level(&file, u32::from_le_bytes(header[..4].try_into().unwrap()))?,
            begin: f64::from_le_bytes(eight(12)),
            end: f64::from_le_bytes(eight(20)),
            count: edges as u64,
            at,
        });
        count += edges as u64;
        at += bytes as u64;
    }
    if at != file.size {
        return Err(length(u128::from(at)));
    }
    Ok(Opened::Digital(DigitalFile {
        file,
        version: Version::V1,
        rate,
        begin: chunks[0].begin,
        count,
        chunks,
    }))
}

#[allow(clippy::too_many_arguments)]
fn analog(
    file: File,
    version: Version,
    begin: f64,
    trigger: Option<f64>,
    rate: f64,
    downsample: i64,
    count: u64,
    header: usize,
) -> Result<Opened, Error> {
    let rate = file.check_rate(rate)?;
    let downsample = (u64::try_from(downsample).ok().filter(|&d| d > 0))
        .ok_or_else(|| file.unsupported(format!("analog downsample {downsample}")))?;
    Ok(Opened::Analog(AnalogFile {
        file,
        version,
        begin,
        trigger,
        rate,
        downsample,
        count,
        header,
    }))
}

impl DigitalFile {
    /// The ticks chunk `chunk` covers, from the file's begin: its level is known from the first to
    /// the last.
    fn span(&self, chunk: &Chunk, rate: SampleRate) -> (i64, i64) {
        let tick = |t| tick_of(t, self.begin, rate).round() as i64;
        (tick(chunk.begin), tick(chunk.end))
    }

    /// What the chunks say of the channel. A chunk that covers no tick says nothing.
    fn known(&self, rate: SampleRate) -> Known {
        let mut known = Known {
            initial: false,
            end: 0,
            gaps: Vec::new(),
            joins: Vec::new(),
        };
        let mut last = None;
        for (i, chunk) in self.chunks.iter().enumerate() {
            let (from, to) = self.span(chunk, rate);
            if to <= from {
                continue;
            }
            match last {
                None if from == 0 => known.initial = chunk.initial,
                Some(level) if from == known.end => {
                    if level != chunk.initial {
                        known.joins.push((i, from));
                    }
                }
                _ => known.gaps.push(Gap {
                    from: known.end,
                    to: from,
                    level: chunk.initial,
                }),
            }
            known.end = to;
            last = Some(chunk.last());
        }
        known
    }

    /// `known` with tick 0 `shift` ticks before the file's begin, or None where the end passes
    /// what a tick holds. The level is not known before the file begins: a gap to its begin, or,
    /// where the file ends there, never (FORMAT.md, "Header").
    fn known_from(&self, rate: SampleRate, shift: i64) -> Option<Known> {
        let mut known = self.known(rate);
        if shift == 0 || known.end < 1 {
            return Some(known);
        }
        known.end = known.end.checked_add(shift)?;
        for gap in &mut known.gaps {
            gap.from += shift;
            gap.to += shift;
        }
        for (_, tick) in &mut known.joins {
            *tick += shift;
        }
        match known.gaps.first_mut() {
            // Its first chunks cover no tick, so it starts with a gap already.
            Some(gap) if gap.from == shift => gap.from = 0,
            _ => known.gaps.insert(
                0,
                Gap {
                    from: 0,
                    to: shift,
                    level: known.initial,
                },
            ),
        }
        known.initial = false;
        Some(known)
    }

    /// Every edge's time, in the file's order.
    fn times(&self) -> impl Iterator<Item = f64> + Send + use<> {
        let input = Arc::clone(&self.file.input);
        (self.chunks.clone().into_iter())
            .flat_map(move |c| Items::<8>::new(Arc::clone(&input), c.at, c.count))
            .map(f64::from_le_bytes)
    }

    /// Checks that the chunks follow one another on the grid, and every edge: on the grid,
    /// strictly increasing, inside its chunk. `step` hears of each run of `STEP` edges checked,
    /// and where it breaks, the check stops there.
    fn check(
        &self,
        rate: SampleRate,
        step: &mut dyn FnMut(u64) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, Error> {
        let mut index = 0;
        let mut covered = 0;
        let mut raw = Vec::new();
        for (n, chunk) in self.chunks.iter().enumerate() {
            let (start, end) = self.span(chunk, rate);
            // The first begins the grid. NaN is on no grid.
            let exact = tick_of(chunk.begin, self.begin, rate);
            let on_grid = (exact - exact.round()).abs() <= GRID_TOLERANCE;
            if n > 0 && (!on_grid || start < covered) {
                return Err(self.file.unsupported(format!(
                    "chunk {n}'s begin, {}, {},",
                    chunk.begin,
                    if on_grid {
                        "before the end of the one before it"
                    } else {
                        "off the sample grid"
                    }
                )));
            }
            if end < start {
                return Err(self.file.unsupported("an end before its begin".to_owned()));
            }
            covered = end;
            let mut previous = start;
            let (mut at, mut left) = (chunk.at, chunk.count);
            while left > 0 {
                // To where `step` next hears of a run.
                let n = left.min(STEP - index % STEP);
                raw.resize(n as usize * 8, 0);
                self.file.input.read_at(at, &mut raw);
                at += raw.len() as u64;
                left -= n;
                let mut on = previous as f64;
                let sound = times(&raw).fold(true, |sound, time| {
                    let exact = tick_of(time, self.begin, rate);
                    let tick = exact.round_ties_even();
                    let follows = tick > std::mem::replace(&mut on, tick);
                    sound & ((exact - tick).abs() <= GRID_TOLERANCE) & follows
                });
                if !(sound && on < end as f64)
                    && let Some(fault) = self.fault(rate, &raw, index, (start, end), previous)
                {
                    return Err(fault);
                }
                index += n;
                previous = on as i64;
                if index % STEP == 0 && step(STEP).is_break() {
                    return Ok(ControlFlow::Break(()));
                }
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    /// The first thing wrong among the edges in `raw`, all of a chunk over the ticks from `start` to
    /// `end`. The first of them is edge `index`, and the one before it lies at `previous`.
    fn fault(
        &self,
        rate: SampleRate,
        raw: &[u8],
        index: u64,
        (start, end): (i64, i64),
        mut previous: i64,
    ) -> Option<Error> {
        for (index, time) in (index..).zip(times(raw)) {
            let path = self.file.path.clone();
            let exact = tick_of(time, self.begin, rate);
            let residual = (exact - exact.round()).abs();
            if residual.is_nan() || residual > GRID_TOLERANCE {
                return Some(Error::OffGrid {
                    path,
                    index,
                    residual,
                });
            }
            let tick = exact.round() as i64;
            if tick <= start || tick >= end {
                return Some(Error::OutOfCapture {
                    path,
                    index,
                    tick,
                    start: start.saturating_add(1),
                    end,
                });
            }
            if tick <= previous {
                return Some(Error::NotIncreasing {
                    path,
                    index,
                    tick,
                    previous,
                });
            }
            previous = tick;
        }
        None
    }

    /// The edges `shift` ticks after the file's begin, those of `joins` among them. `check` has
    /// passed them.
    fn edges(&self, rate: SampleRate, shift: i64, joins: Vec<(usize, i64)>) -> Edges {
        Edges {
            input: Arc::clone(&self.file.input),
            begin: self.begin,
            rate,
            shift,
            chunks: self.chunks.clone().into_iter().enumerate(),
            joins: joins.into_iter().peekable(),
            at: 0,
            left: 0,
            raw: Vec::new(),
            ticks: Vec::new(),
            taken: 0,
        }
    }
}

/// The times in `raw`, a file's bytes.
fn times(raw: &[u8]) -> impl Iterator<Item = f64> + '_ {
    let (eights, _) = raw.as_chunks::<8>();
    eights.iter().map(|&t| f64::from_le_bytes(t))
}

/// A digital file's edges, their ticks worked out a run at a time.
struct Edges {
    input: Arc<dyn Input>,
    begin: f64,
    rate: SampleRate,
    shift: i64,
    chunks: std::iter::Enumerate<std::vec::IntoIter<Chunk>>,
    joins: std::iter::Peekable<std::vec::IntoIter<(usize, i64)>>,
    /// Where the chunk's next times are in the file, and how many it still has.
    at: u64,
    left: u64,
    raw: Vec<u8>,
    ticks: Vec<i64>,
    taken: usize,
}

impl Edges {
    const RUN: u64 = 1 << 15;

    #[inline(never)]
    fn next_run(&mut self) -> Option<i64> {
        while self.left == 0 {
            let (i, chunk) = self.chunks.next()?;
            (self.at, self.left) = (chunk.at, chunk.count);
            if let Some((_, join)) = self.joins.next_if(|j| j.0 == i) {
                return Some(join);
            }
        }
        let n = self.left.min(Self::RUN);
        self.raw.resize(n as usize * 8, 0);
        self.input.read_at(self.at, &mut self.raw);
        self.at += self.raw.len() as u64;
        self.left -= n;
        let (begin, rate, shift) = (self.begin, self.rate, self.shift);
        let tick = |t| tick_of(t, begin, rate).round_ties_even() as i64 + shift;
        self.ticks.clear();
        self.ticks.extend(times(&self.raw).map(tick));
        self.taken = 1;
        self.ticks.first().copied()
    }
}

impl Iterator for Edges {
    type Item = i64;

    #[inline]
    fn next(&mut self) -> Option<i64> {
        match self.ticks.get(self.taken) {
            Some(&tick) => {
                self.taken += 1;
                Some(tick)
            }
            None => self.next_run(),
        }
    }
}

/// How far from a tick `fits` lets an edge of a file from `begin` to `end` sit, in ticks: as far as
/// `DigitalFile::check` does, and no further than `INFERRED_TOLERANCE` in time, or the rounding of
/// the times themselves.
fn inferred_tolerance(begin: f64, end: f64, rate: SampleRate) -> f64 {
    let furthest = begin.abs().max(end.abs());
    let rounding = ROUNDING_STEPS * (furthest.next_up() - furthest);
    GRID_TOLERANCE.min(INFERRED_TOLERANCE.max(rounding) * rate.hz() as f64)
}

/// Whether `times`, of a file that ends at `end`, all sit on `rate`'s grid from `begin`, as
/// `DigitalFile::check` wants them, each on a tick of its own, from tick 1, in order, and close
/// enough in time that none moves.
fn fits(times: impl Iterator<Item = f64>, begin: f64, end: f64, rate: SampleRate) -> bool {
    let tolerance = inferred_tolerance(begin, end, rate);
    let mut previous = 0.0;
    for t in times {
        let exact = tick_of(t, begin, rate);
        let tick = exact.round();
        if (exact - tick).abs() > tolerance || tick < 1.0 || tick <= previous {
            return false;
        }
        previous = tick;
    }
    true
}

/// The lowest divisor of 1 GHz on whose grid every edge of `pool` sits, from `begin`. A rate
/// below the capture's puts some edge off its grid or two edges on one tick, and one above it
/// fits as well as the capture's own, so the lowest that fits is the capture's rate or a divisor
/// of it. With a `floor`, the rate the export's analog files record, only it and the divisors of
/// 1 GHz it divides are tried, so the analog samples stay a whole number of ticks apart. `step`
/// hears of each run of edges read in full passes, and where it breaks, the search stops there.
fn infer_rate(
    pool: &[&DigitalFile],
    begin: f64,
    floor: Option<SampleRate>,
    step: &mut dyn FnMut(u64) -> ControlFlow<()>,
) -> Result<ControlFlow<(), SampleRate>, Error> {
    if pool.iter().all(|d| d.count == 0) {
        return floor
            .map(ControlFlow::Continue)
            .ok_or(Error::NoRate("the export has no edges to infer it from"));
    }
    let mut candidates: Vec<SampleRate> = (0..10)
        .flat_map(|a| (0..10).map(move |b| 2u64.pow(a) * 5u64.pow(b)))
        .filter(|&r| r <= MOST_INFERRED)
        .filter_map(SampleRate::new)
        .chain(floor)
        .filter(|r| floor.is_none_or(|f| r.hz() % f.hz() == 0))
        .collect();
    candidates.sort_unstable_by_key(|r| r.hz());
    candidates.dedup();
    // A wrong rate fails within the first few edges, so each is tried on the first edges of
    // every file before it is tried on all of them.
    let probes: Vec<Vec<f64>> = pool
        .iter()
        .map(|d| {
            Items::<8>::with_chunk(
                Arc::clone(&d.file.input),
                d.chunks[0].at,
                d.count.min(PROBE),
                PROBE as usize,
            )
            .map(f64::from_le_bytes)
            .collect()
        })
        .collect();
    for rate in candidates {
        let mut probed = pool.iter().zip(&probes);
        if !probed.all(|(d, p)| fits(p.iter().copied(), begin, d.chunks[0].end, rate)) {
            continue;
        }
        let mut read = 0;
        let mut halted = false;
        // The edges end where the step breaks, and the search with them.
        let mut counted = |t| {
            if halted {
                return None;
            }
            read += 1;
            if read % STEP == 0 && step(STEP).is_break() {
                halted = true;
                return None;
            }
            Some(t)
        };
        let fit = (pool.iter()).all(|d| {
            let times = d.times().map_while(&mut counted);
            fits(times, begin, d.chunks[0].end, rate)
        });
        if halted {
            return Ok(ControlFlow::Break(()));
        }
        if fit {
            return Ok(ControlFlow::Continue(rate));
        }
    }
    Err(Error::NoRate(match floor {
        None => "its edges sit on no grid whose rate divides 1 GHz",
        Some(_) => {
            "its edges sit on no grid whose rate divides 1 GHz and is a multiple of the analog \
             files' rate"
        }
    }))
}

/// What one file of an export holds, from its header.
#[derive(Clone, Debug)]
pub struct FileInfo {
    pub analog: bool,
    /// Edges in a digital file, samples in an analog one.
    pub count: u64,
    /// Where the file records it: a version 0 digital file does not.
    pub rate: Option<SampleRate>,
    /// When it starts, in seconds.
    pub begin: f64,
}

/// Reads one file's header and checks it as `read` does, without reading its edges or samples.
pub fn file_info(path: PathBuf, input: Arc<dyn Input>) -> Result<FileInfo, Error> {
    Ok(match open(path, input)? {
        Opened::Digital(d) => FileInfo {
            analog: false,
            count: d.count,
            rate: d.rate,
            begin: d.begin,
        },
        Opened::Analog(a) => FileInfo {
            analog: true,
            count: a.count,
            rate: Some(a.rate),
            begin: a.begin,
        },
    })
}

/// Edges checked between two reports.
const STEP: u64 = 1 << 16;

/// The name of a channel's file in an export, from its stem: `digital_3_0.bin`.
pub fn file_name(stem: &str) -> String {
    format!("{stem}.bin")
}

/// Reads the named channels of the export in `dir`. Each entry is the file's stem
/// (`digital_3_0`, `analog_0`) and the name to give the channel. `rate` is the tick rate in
/// hertz, if given (see [`Headers::read`]). Every file is checked whole before this returns, so
/// the iterators cannot fail.
pub fn read(
    dir: &Path,
    channels: &[(String, String)],
    rate: Option<SampleRate>,
) -> Result<Recording, Error> {
    read_files(export_files(dir)?, channels, rate)
}

/// A file of an export, opened, with the path its errors show.
pub type ExportFile = (PathBuf, Arc<dyn Input>);

/// The `.bin` files in `dir`, each opened.
pub fn export_files(dir: &Path) -> Result<Vec<ExportFile>, Error> {
    export_files_by(dir, &input::map)
}

/// `export_files`, each opened by `open`.
pub(crate) fn export_files_by(dir: &Path, open: &Open) -> Result<Vec<ExportFile>, Error> {
    let io = |source| Error::Io {
        path: dir.to_owned(),
        source,
    };
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(io)? {
        let path = entry.map_err(io)?.path();
        if path.extension().is_some_and(|e| e == "bin") && path.is_file() {
            match open(&path) {
                Ok(input) => files.push((path, input)),
                Err(source) => return Err(Error::Io { path, source }),
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

/// Whether `input` starts as a file of an export does.
pub(crate) fn is_export(input: &dyn Input) -> bool {
    let mut magic = [0; MAGIC.len()];
    input.size() >= magic.len() as u64 && {
        input.read_at(0, &mut magic);
        magic == *MAGIC
    }
}

/// Reads the named channels, as `read` does, from the export's files already opened: each with
/// the path errors show, named as `file_name` names it.
pub fn read_files(
    files: Vec<ExportFile>,
    channels: &[(String, String)],
    rate: Option<SampleRate>,
) -> Result<Recording, Error> {
    Ok(Headers::read(files, channels, rate)?
        .check(&mut |_| {})?
        .recording())
}

/// Where the sample rate came from, when no file the recording takes records it.
#[derive(Clone, Copy)]
enum RateFrom {
    File,
    Given,
    Inferred,
}

/// An export's named channels, their headers read and checked against each other. Its edges are
/// not read yet: `check` reads them all, and gives the `Export` that recordings come from.
pub struct Headers {
    files: Vec<Opened>,
    channels: Vec<(String, String)>,
    /// The export's other version 0 digital files, from the same begin: their edges count when a
    /// rate is inferred.
    others: Vec<DigitalFile>,
    version: Version,
    /// The tick rate, known unless it is to be inferred.
    rate: Option<SampleRate>,
    /// The fastest rate a named file records, which an inferred rate is a multiple of.
    fastest: Option<SampleRate>,
    from: RateFrom,
    /// Where the tick grid starts: the earliest digital file's begin, or the first analog one's.
    begin: f64,
}

impl Headers {
    /// Opens the named channels' files among `files`, every `.bin` file of the export, opened as
    /// for `read_files`. The tick grid runs from the earliest digital channel's `begin`, or the
    /// first analog channel's when there are no digital ones. Tick 0 is the latest tick of that
    /// grid at or before every analog channel's first sample. A digital channel that begins later
    /// is unknown until it does, and has to begin on the grid. Each analog channel samples a whole
    /// number of ticks apart, at its own offset from the tick grid: its phase, to a thousandth of a
    /// tick.
    ///
    /// The tick rate is `rate`, if given, which every rate a file records must divide. Without
    /// it, it is the fastest rate a named file records, which every other must divide. A version
    /// 0 digital file records none, so where a named file is one, `check` infers it from the
    /// edges of every version 0 digital file in the export: the lowest divisor of 1 GHz on whose
    /// grid they all sit, and, with analog files named, the lowest of those and their rate that
    /// their rate divides. The named ones have to begin at one time for that: a divisor of the
    /// capture's rate can fit the edges, and then a later begin isn't on its grid.
    pub fn read(
        files: Vec<ExportFile>,
        channels: &[(String, String)],
        rate: Option<SampleRate>,
    ) -> Result<Self, Error> {
        if channels.is_empty() {
            return Err(Error::NoChannels);
        }
        let mut rest = files;
        let mut named = Vec::with_capacity(channels.len());
        for (stem, _) in channels {
            let name = file_name(stem);
            let at = rest
                .iter()
                .position(|(p, _)| p.file_name().is_some_and(|n| *n == *name))
                .ok_or(Error::NoFile(name))?;
            let (path, input) = rest.swap_remove(at);
            named.push(open(path, input)?);
        }
        let files = named;
        let version = files[0].version();
        let begins = || files.iter().filter_map(Opened::digital).map(|d| d.begin);
        let begin = (begins().min_by(f64::total_cmp)).unwrap_or_else(|| files[0].begin());
        let mismatch = |path: &PathBuf, first: &PathBuf, what| Error::Mismatch {
            path: path.clone(),
            first: first.clone(),
            what,
        };
        let mut fastest: Option<(SampleRate, &PathBuf)> = None;
        for f in &files {
            if f.version() != version {
                return Err(mismatch(
                    &f.file().path,
                    &files[0].file().path,
                    "export version",
                ));
            }
            if let Some(r) = f.rate()
                && fastest.is_none_or(|(most, _)| r.hz() > most.hz())
            {
                fastest = Some((r, &f.file().path));
            }
        }
        // Every rate a file records is a whole number of ticks: of the given rate, or else of
        // the fastest recorded.
        for f in &files {
            let Some(r) = f.rate() else { continue };
            match (rate, fastest) {
                (Some(given), _) if given.hz() % r.hz() != 0 => {
                    return Err(Error::RateDiffers {
                        path: f.file().path.clone(),
                        recorded: r,
                        given,
                    });
                }
                (None, Some((most, path))) if most.hz() % r.hz() != 0 => {
                    return Err(Error::RatesApart {
                        path: f.file().path.clone(),
                        rate: r,
                        fastest: path.clone(),
                        fastest_rate: most,
                    });
                }
                _ => {}
            }
        }
        let fastest = fastest.map(|(r, _)| r);
        // Only a version 0 digital file records no rate.
        let infer = files.iter().any(|f| f.rate().is_none());
        let (rate, from) = match (rate, fastest) {
            (Some(given), _) => (Some(given), RateFrom::Given),
            (None, Some(r)) if !infer => (Some(r), RateFrom::File),
            // Settled in `check`, by whether the edges need a rate faster than the files record.
            (None, _) => (None, RateFrom::Inferred),
        };
        if rate.is_none() && begins().any(|b| b.to_bits() != begin.to_bits()) {
            return Err(Error::NoRate("they start at different times"));
        }
        // Only a rate to infer reads the rest of the export: its version 0 digital files from the
        // same begin. Any other file, Saleae's or not, is no channel of this recording.
        let others = if rate.is_none() {
            rest.into_iter()
                .filter_map(|(path, input)| match open(path, input) {
                    Ok(Opened::Digital(d))
                        if d.version == Version::V0 && d.begin.to_bits() == begin.to_bits() =>
                    {
                        Some(d)
                    }
                    _ => None,
                })
                .collect()
        } else {
            Vec::new()
        };
        Ok(Self {
            files,
            channels: channels.to_vec(),
            others,
            version,
            rate,
            fastest,
            from,
            begin,
        })
    }

    fn digital(&self) -> impl Iterator<Item = &DigitalFile> {
        self.files.iter().filter_map(Opened::digital)
    }

    /// The edges `check` reads: every named digital file's, and, when the rate is inferred, every
    /// version 0 digital file's in the export.
    pub fn edges(&self) -> u64 {
        let named: u64 = self.digital().map(|d| d.count).sum();
        match self.rate {
            Some(_) => named,
            None => named * 2 + self.others.iter().map(|d| d.count).sum::<u64>(),
        }
    }

    /// The tick digital file `d` begins at, from the tick grid's start.
    fn begins(&self, d: &DigitalFile, rate: SampleRate) -> Result<i64, Error> {
        if d.begin.to_bits() == self.begin.to_bits() {
            return Ok(0);
        }
        let exact = tick_of(d.begin, self.begin, rate);
        let residual = (exact - exact.round()).abs();
        if residual.is_nan() || residual > GRID_TOLERANCE {
            let first = (self.digital()).find(|f| f.begin.to_bits() == self.begin.to_bits());
            return Err(Error::StartOffGrid {
                path: d.file.path.clone(),
                first: first.unwrap_or(d).file.path.clone(),
                residual,
            });
        }
        Ok(exact.round() as i64)
    }

    /// Where analog file `a`'s first sample sits from the tick grid's start, in thousandths of a
    /// tick (its phase, FORMAT.md, "Times"), with its period in ticks and its begin in its own
    /// samples.
    fn start(&self, a: &AnalogFile, rate: SampleRate) -> Result<(i64, u64, f64), Error> {
        if !a.begin.is_finite() {
            return Err(Error::AnalogNoBegin {
                path: a.file.path.clone(),
                begin: a.begin,
            });
        }
        // Whole: `read` and `infer_rate` hold every rate a file records to dividing the tick rate.
        let period = (rate.hz() / a.rate.hz())
            .checked_mul(a.downsample)
            .ok_or_else(|| {
                a.file
                    .unsupported(format!("analog downsample {}", a.downsample))
            })?;
        let exact = tick_of(a.begin, self.begin, rate);
        let samples = exact / period as f64;
        let thousandths = (exact * PHASE_DEN as f64).round();
        // Past an i64 either way, or no number where the digital channels' begin is none.
        if thousandths.is_nan() || thousandths.abs() >= i64::MAX as f64 {
            return Err(far(a, samples));
        }
        Ok((thousandths as i64, period, samples))
    }

    /// Infers the tick rate if no file records it and none was given, then reads and checks
    /// every edge. `step` hears of each run of edges read.
    pub fn check(self, step: &mut dyn FnMut(u64)) -> Result<Export, Error> {
        let checked = self.check_until(&mut |n| {
            step(n);
            ControlFlow::Continue(())
        })?;
        Ok(checked.unwrap_or_else(|| unreachable!("a step that never breaks never stops it")))
    }

    /// `check`, stopped where `step` breaks: None then.
    pub(crate) fn check_until(
        self,
        step: &mut dyn FnMut(u64) -> ControlFlow<()>,
    ) -> Result<Option<Export>, Error> {
        let (rate, from) = match self.rate {
            Some(rate) => (rate, self.from),
            None => {
                let pool: Vec<&DigitalFile> = self.digital().chain(&self.others).collect();
                let ControlFlow::Continue(rate) =
                    infer_rate(&pool, self.begin, self.fastest, step)?
                else {
                    return Ok(None);
                };
                // The edges fit the rate an analog file records: the rate is that file's.
                match self.fastest {
                    Some(r) if r == rate => (rate, RateFrom::File),
                    _ => (rate, RateFrom::Inferred),
                }
            }
        };
        // Tick 0 moves back the fewest whole ticks that put every analog file's first sample at
        // or after it.
        let mut shift = 0;
        for opened in &self.files {
            if let Opened::Analog(a) = opened {
                let (thousandths, ..) = self.start(a, rate)?;
                if thousandths < 0 {
                    let back = thousandths.unsigned_abs().div_ceil(PHASE_DEN as u64) as i64;
                    shift = shift.max(back);
                }
            }
        }
        let mut length = 0;
        let mut places: Vec<Place> = Vec::with_capacity(self.files.len());
        let mut trigger: Option<(f64, &PathBuf)> = None;
        for opened in &self.files {
            match opened {
                Opened::Digital(d) => {
                    let begins = self.begins(d, rate)?;
                    let first = begins.saturating_add(shift);
                    let known = d.known_from(rate, first).ok_or_else(|| {
                        d.file.unsupported(format!(
                            "an end past what a tick holds, {first} ticks after the recording's \
                             start"
                        ))
                    })?;
                    length = length.max(known.end);
                    places.push(Place {
                        first,
                        phase: None,
                        period: Ratio::ONE,
                    });
                }
                Opened::Analog(a) => {
                    let (thousandths, period, samples) = self.start(a, rate)?;
                    if let Some(t) = a.trigger {
                        match trigger {
                            Some((first, path)) if first.to_bits() != t.to_bits() => {
                                return Err(Error::Mismatch {
                                    path: a.file.path.clone(),
                                    first: path.clone(),
                                    what: "trigger time",
                                });
                            }
                            Some(_) => {}
                            None => trigger = Some((t, &a.file.path)),
                        }
                    }
                    let far = || far(a, samples);
                    let thousandths = shift
                        .checked_mul(PHASE_DEN)
                        .and_then(|s| thousandths.checked_add(s))
                        .ok_or_else(far)?;
                    let (first, phase) = (
                        thousandths.div_euclid(PHASE_DEN),
                        thousandths.rem_euclid(PHASE_DEN) as u64,
                    );
                    // Past the last sample's time: the count's periods after the first sample's
                    // tick, and one more tick where its phase puts it past that tick.
                    let end = (a.count as i64)
                        .checked_mul(i64::try_from(period).unwrap_or(i64::MAX))
                        .and_then(|span| span.checked_add(first + i64::from(phase > 0)))
                        .ok_or_else(far)?;
                    length = length.max(end);
                    places.push(Place {
                        first,
                        phase: Ratio::new(phase, PHASE_DEN as u64).map(Ratio::lowest),
                        period: Ratio::integer(period).expect(
                            "a rate divides one at least as fast, and a downsample is 1 or more",
                        ),
                    });
                }
            }
        }
        let trigger = trigger.map(|(t, _)| t);
        for d in self.digital() {
            if d.check(rate, step)?.is_break() {
                return Ok(None);
            }
        }
        Ok(Some(Export {
            headers: Headers { from, ..self },
            rate,
            shift,
            places,
            trigger,
            length: length.max(1),
        }))
    }
}

/// An analog file that begins so far from the digital channels that its first sample's tick, or
/// its samples' end, passes what a tick holds.
fn far(a: &AnalogFile, samples: f64) -> Error {
    a.file.unsupported(format!(
        "an analog file beginning {samples:e} samples from the export's start"
    ))
}

/// Where a file's samples sit, in ticks: an analog file's first sample's tick, its phase and the
/// ticks from one sample to the next. A digital file's are the tick it begins at, none and 1.
struct Place {
    first: i64,
    phase: Option<Ratio>,
    period: Ratio,
}

/// An export whose every edge has been checked, so the iterators of the recordings it gives
/// cannot fail. It gives a fresh recording for each pass of a conversion.
pub struct Export {
    headers: Headers,
    rate: SampleRate,
    /// Ticks from tick 0 to the tick grid's start.
    shift: i64,
    places: Vec<Place>,
    trigger: Option<f64>,
    length: i64,
}

impl Export {
    pub fn recording(&self) -> Recording {
        let h = &self.headers;
        let (rate, shift) = (self.rate, self.shift);
        let channels = h
            .files
            .iter()
            .zip(&h.channels)
            .zip(&self.places)
            .map(|((opened, (stem, name)), place)| Channel {
                name: name.clone(),
                source_name: stem.clone(),
                source: 0,
                data: match opened {
                    Opened::Digital(d) => {
                        let known = (d.known_from(rate, place.first))
                            .expect("`check` held the end to an i64");
                        ChannelData::Digital(Digital {
                            initial: known.initial,
                            end: known.end,
                            count: d.count + known.joins.len() as u64,
                            edges: Box::new(d.edges(rate, place.first, known.joins)),
                            gaps: known.gaps,
                        })
                    }
                    Opened::Analog(a) => ChannelData::Analog(Analog {
                        unit: "V".into(),
                        first: place.first,
                        phase: place.phase,
                        period: place.period,
                        count: a.count,
                        breaks: Vec::new(),
                        significant: None,
                        samples: Samples::F32(Box::new(
                            a.file.items::<4>(a.header, a.count).map(f32::from_le_bytes),
                        )),
                        lost_before: 0,
                        lost_after: 0,
                    }),
                },
                shaping: Default::default(),
            })
            .collect();
        let format = match h.version {
            Version::V0 => SourceFormat::SaleaeBinary0,
            Version::V1 => SourceFormat::SaleaeBinary1,
        };
        let source = Source {
            files: h
                .files
                .iter()
                .filter_map(|f| f.file().path.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .collect(),
            begin_s: Some(if shift == 0 {
                h.begin
            } else {
                h.begin - shift as f64 / rate.hz() as f64
            }),
            trigger_s: self.trigger,
            rate: match h.from {
                RateFrom::File => None,
                RateFrom::Given => Some(RateOrigin::Given),
                RateFrom::Inferred => Some(RateOrigin::Inferred),
            },
            ..Source::new(format, Ratio::from(rate))
        };
        Recording {
            timebase: Ratio::from(rate),
            length: self.length,
            channels,
            derived: Vec::new(),
            sources: vec![source],
        }
    }
}
