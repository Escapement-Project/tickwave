//! A recording written as a sigrok session file (`.sr`, srzip version 2), which `sigrok` reads back.
//! Start at `write`. Every channel is sampled at one rate from the window's start, and written a
//! member of the zip at a time: the logic channels together, then each analog channel.
//!
//! A session file has no level that isn't known. A logic channel keeps the one before, or takes the
//! one after where there is none. An analog channel holds NaN, which sigrok reads as NaN.

use std::cell::Cell;
use std::fmt::Write as _;
use std::io::{self, Write};
use std::ops::{ControlFlow, Range};

use escapement_tickwave_format::header::{AnalogCoding, ChannelKind};
use escapement_tickwave_format::model::{Ratio, Sample};
use escapement_tickwave_words::{tr, tr_n};
use zip::write::{SimpleFileOptions, StreamWriter, ZipWriter};

use crate::export::{Asked, Blocks, Changes, LISTED, Value, scaled, thousandths};
use crate::input::Input;
use crate::merge::gcd;
use crate::saleae::SampleRate;

pub use crate::export::{Error, Wrote};
pub use crate::sigrok::Skipped;

/// The bytes of samples in a member of the zip, at the most, as `sigrok-cli` splits them.
const MEMBER: usize = 4 << 20;

/// The most bytes of samples a file gets at a rate that wasn't asked for: a minute's work where they
/// are an analog channel's noise.
const MOST: u128 = 4_000_000_000;

/// Deflate's level. The default, 6, takes three times as long for a fifth less of a noisy channel.
const LEVEL: i64 = 3;

/// What `write` wrote, and what a session file couldn't hold of it.
#[derive(Debug)]
#[non_exhaustive]
pub struct Written {
    /// The ticks written. The first sample is at the first.
    pub window: Range<i64>,
    pub channels: usize,
    pub rate: SampleRate,
    /// Of each channel.
    pub samples: u64,
    pub left_out: Vec<Skipped>,
    /// Whether an edge or an analog channel's change lies between two samples. It shows at the
    /// later one.
    pub late: bool,
    /// Pulses that lie between two samples, or after the last, and so aren't in the file.
    pub pulses: u64,
    /// Values of analog channels that no sample falls on.
    pub values: u64,
    /// Values of analog channels with more digits than an f32 holds.
    pub rounded: u64,
    /// Times a channel's level isn't known, for samples lost or not recorded.
    pub unknown: u64,
}

impl From<Written> for Wrote {
    fn from(written: Written) -> Self {
        let mut lost = Vec::new();
        if written.unknown > 0 {
            lost.push(tr_n!(
                written.unknown,
                "samples were lost or not recorded in {n} place: a digital channel holds the level \
                 before, or else the one after, and an analog one is NaN",
                "samples were lost or not recorded in {n} places: a digital channel holds the level \
                 before, or else the one after, and an analog one is NaN",
                n = written.unknown
            ));
        }
        if written.late {
            lost.push(tr!(
                "a change between two samples shows at the later one, up to {time} late",
                time = period(written.rate)
            ));
        }
        let Written {
            pulses,
            values,
            rounded,
            ..
        } = written;
        if pulses > 0 {
            lost.push(tr_n!(
                pulses,
                "between two samples, and so left out: {n} pulse",
                "between two samples, and so left out: {n} pulses",
                n = pulses
            ));
        }
        if values > 0 {
            lost.push(tr_n!(
                values,
                "between two samples, and so left out: {n} analog value",
                "between two samples, and so left out: {n} analog values",
                n = values
            ));
        }
        if rounded > 0 {
            lost.push(tr_n!(
                rounded,
                "rounded to a session file's 32-bit floats: {n} analog value",
                "rounded to a session file's 32-bit floats: {n} analog values",
                n = rounded
            ));
        }
        let (n, prefix) = scaled(written.rate);
        Self {
            left_out: written.left_out,
            lost,
            channels: written.channels,
            window: written.window,
            times: format!("{} at {n} {prefix}Hz", counted(written.samples, "sample")),
        }
    }
}

fn counted(n: u64, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// The time between two samples, to a thousandth of its unit and no less than it is.
fn period(rate: SampleRate) -> String {
    let units = [
        ("s", 1),
        ("ms", 1_000),
        ("us", 1_000_000),
        ("ns", 1_000_000_000),
    ];
    let ps = ("ps", 1_000_000_000_000);
    let (unit, a_second) = (units.into_iter())
        .find(|(_, n)| *n >= rate.hz())
        .unwrap_or(ps);
    format!(
        "{} {unit}",
        thousandths((a_second * 1000).div_ceil(rate.hz()))
    )
}

/// Writes `channels` of the recording `input` holds, in that order, or every one where there are
/// none, over `window`, in ticks and cut to the recording, or all of it. A sample holds what the
/// channel does at its time, and the first is at the window's start.
///
/// Without `rate`, it is the lowest at which every edge and every analog sample falls on a sample,
/// and `Error::TooLarge` where the samples would then take more than 4 GB.
///
/// `progress` gets how many bytes of how many are sampled, and stops the run with `Break`.
pub fn write(
    input: &dyn Input,
    channels: &[String],
    window: Option<Range<i64>>,
    rate: Option<SampleRate>,
    out: impl Write,
    progress: &mut dyn FnMut(i64, i64) -> ControlFlow<()>,
) -> Result<Written, Error> {
    let asked = Asked::of(input, channels, window)?;
    let (traces, wires): (Vec<usize>, Vec<usize>) =
        asked.picked.iter().partition(|&&c| asked.analog(c));
    let window = asked.window.clone();
    let mut blocks = Blocks::new(input, &asked.footer, window.end - window.start, progress);

    let (rate, most) = match rate {
        Some(rate) => (rate, i64::MAX as u128),
        None => (exact(&asked, &mut blocks)?, MOST),
    };
    let width = wires.len().div_ceil(8) + 4 * traces.len();
    let axis = |rate| Axis::new(asked.footer.header.timebase, rate, &window);
    let size = |rate| axis(rate).samples.saturating_mul(width as u128);
    let bytes = size(rate);
    if bytes > most {
        let round = (0..16)
            .rev()
            .flat_map(|e| [5, 2, 1].map(|n| n * 10u64.pow(e)));
        let mut round = round.filter_map(SampleRate::new);
        let fits = round.find(|&r| size(r) <= most).unwrap_or(rate);
        return Err(Error::TooLarge { rate, bytes, fits });
    }
    (blocks.written, blocks.total) = (0, bytes as i64);
    let axis = axis(rate);
    let written = Written {
        window,
        channels: asked.picked.len(),
        rate,
        samples: axis.samples as u64,
        left_out: Vec::new(),
        late: false,
        pulses: 0,
        values: 0,
        rounded: 0,
        unknown: 0,
    };

    let failed = Cell::new(false);
    let mut sampling = Sampling {
        zip: ZipWriter::new_stream(Unfinished {
            out,
            failed: &failed,
        }),
        blocks,
        axis,
        written,
    };
    let done = sampling.all(&wires, &traces);
    failed.set(done.is_err());
    let Sampling { zip, written, .. } = sampling;
    done?;
    zip.finish()
        .map_err(io::Error::from)?
        .into_inner()
        .flush()?;
    Ok(Written {
        left_out: asked.left_out,
        ..written
    })
}

/// The lowest rate that has a sample at every edge and every analog sample of the window. There
/// always is one: ticks are whole, and each lies on a sample at the numerator of the timebase.
fn exact(asked: &Asked, blocks: &mut Blocks<'_>) -> Result<SampleRate, Error> {
    let window = &asked.window;
    let rate = asked.footer.header.timebase.lowest().num();
    // The ticks between two samples, at the most.
    let mut step = u128::from(rate);
    for &c in &asked.picked {
        if asked.analog(c) {
            step = spacing(asked, c, step);
            continue;
        }
        let mut wire = Wire::new(c, blocks, window)?;
        while let Some(tick) = wire.edge
            && step > 1
        {
            step = gcd(step, (tick - window.start) as u128);
            wire.next(blocks, window)?;
        }
    }
    Ok(SampleRate::new(rate / step as u64).expect("a timebase's terms are below 2^53"))
}

/// The most ticks, `step` or a part of it, that every sample of analog channel `c` in the window
/// lies a whole number of from its start.
fn spacing(asked: &Asked, c: usize, mut step: u128) -> u128 {
    let (footer, window) = (&asked.footer, &asked.window);
    let ChannelKind::Analog { count, .. } = footer.header.channels[c].data else {
        return step;
    };
    let tick = |i| footer.sample_axis_tick(c, i).expect(LISTED);
    // The first sample at or after `t`.
    let from = |t: i64| {
        let (mut low, mut high) = (0, count);
        while low < high {
            let middle = low + (high - low) / 2;
            match tick(middle) < t {
                true => low = middle + 1,
                false => high = middle,
            }
        }
        low
    };
    let (first, end) = (from(window.start), from(window.end));
    let breaks = footer.breaks(c).expect(LISTED);
    let mut start = 0;
    for next in breaks.iter().map(|b| b.index).chain([count]) {
        let (a, b) = (start.max(first), next.min(end));
        start = next;
        if a >= b {
            continue;
        }
        step = gcd(step, (tick(a) - window.start) as u128);
        if b - a > 1 {
            let period = (tick(a + 1) - tick(a)) as u128;
            // A period that isn't whole puts some samples a tick nearer each other than others, and
            // then the last isn't where it would be.
            let even = (tick(b - 1) - tick(a)) as u128 == period * u128::from(b - 1 - a);
            step = if even { gcd(step, period) } else { 1 };
        }
    }
    step
}

/// Where a tick lies among the samples.
struct Axis {
    start: i64,
    /// Samples a tick, `num / den`.
    num: u128,
    den: u128,
    /// How many cover the window.
    samples: u128,
}

impl Axis {
    fn new(timebase: Ratio, rate: SampleRate, window: &Range<i64>) -> Self {
        let num = u128::from(rate.hz()) * u128::from(timebase.den());
        let den = u128::from(timebase.num());
        let g = gcd(num, den);
        let (num, den) = (num / g, den / g);
        let ticks = (window.end - window.start) as u128;
        Self {
            start: window.start,
            num,
            den,
            samples: ticks
                .checked_mul(num)
                .map_or(u128::MAX, |n| n.div_ceil(den)),
        }
    }

    /// The first sample at or after `tick`, and whether it is after.
    fn sample(&self, tick: i64) -> (u64, bool) {
        let place = (tick - self.start) as u128 * self.num;
        (
            place.div_ceil(self.den) as u64,
            !place.is_multiple_of(self.den),
        )
    }
}

/// A logic channel's edges.
struct Wire {
    changes: Changes,
    /// The level before `edge`.
    level: bool,
    /// The tick of the next edge in the window.
    edge: Option<i64>,
    unknown: u64,
}

impl Wire {
    fn new(c: usize, blocks: &mut Blocks<'_>, window: &Range<i64>) -> Result<Self, Error> {
        let changes = Changes::new(c, blocks, window)?;
        let level = match (changes.shown, changes.next) {
            (Value::Level(level), _) | (_, Some((_, Value::Level(level)))) => level,
            _ => false,
        };
        let mut wire = Self {
            level,
            unknown: u64::from(changes.shown == Value::Unknown),
            changes,
            edge: None,
        };
        wire.next(blocks, window)?;
        Ok(wire)
    }

    /// Goes past `edge` to the one after.
    fn next(&mut self, blocks: &mut Blocks<'_>, window: &Range<i64>) -> Result<(), Error> {
        self.level ^= self.edge.take().is_some();
        while let Some((tick, value)) = self.changes.next
            && tick < window.end
            && self.edge.is_none()
        {
            self.changes.take(blocks)?;
            match value {
                Value::Level(level) if level != self.level => self.edge = Some(tick),
                Value::Unknown => self.unknown += 1,
                _ => {}
            }
        }
        Ok(())
    }
}

/// What a zip is written to until the export fails, and nothing from then on. Dropping a `ZipWriter`
/// finishes its file, which would then look whole, and prints where it can't.
struct Unfinished<'a, W> {
    out: W,
    failed: &'a Cell<bool>,
}

impl<W: Write> Write for Unfinished<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if !self.failed.get() {
            // All of them, as an interruption would end the export where Deflate finishes a member.
            (self.out.write_all(bytes)).inspect_err(|_| self.failed.set(true))?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.failed.get() {
            true => Ok(()),
            false => self.out.flush(),
        }
    }
}

/// An export under way.
struct Sampling<'a, 'f, W: Write> {
    zip: ZipWriter<StreamWriter<Unfinished<'f, W>>>,
    blocks: Blocks<'a>,
    axis: Axis,
    written: Written,
}

impl<W: Write> Sampling<'_, '_, W> {
    fn all(&mut self, wires: &[usize], traces: &[usize]) -> Result<(), Error> {
        self.member("version", b"2")?;
        let metadata = self.metadata(wires, traces);
        self.member("metadata", metadata.as_bytes())?;
        if !wires.is_empty() {
            self.logic(wires)?;
        }
        for (i, &c) in traces.iter().enumerate() {
            self.analog(c, wires.len() + 1 + i)?;
        }
        Ok(())
    }

    /// Writes a member of the zip, dated as every one is.
    fn member(&mut self, name: &str, bytes: &[u8]) -> Result<(), Error> {
        let options = SimpleFileOptions::default()
            .compression_level(Some(LEVEL))
            .last_modified_time(zip::DateTime::default());
        (self.zip.start_file(name, options)).map_err(io::Error::from)?;
        Ok(self.zip.write_all(bytes)?)
    }

    /// `member`, of samples.
    fn samples(&mut self, name: &str, bytes: &[u8]) -> Result<(), Error> {
        self.blocks.go_on()?;
        self.member(name, bytes)?;
        self.blocks.written += bytes.len() as i64;
        Ok(())
    }

    fn metadata(&self, wires: &[usize], traces: &[usize]) -> String {
        let named = |out: &mut String, kind: &str, from: usize, channels: &[usize]| {
            for (i, &c) in channels.iter().enumerate() {
                let name = held(&self.blocks.footer.header.channels[c].name);
                let _ = writeln!(out, "{kind}{}={name}", from + i);
            }
        };
        let version = env!("CARGO_PKG_VERSION");
        let mut out = format!("[global]\ntickwave version={version}\n\n[device 1]\n");
        if !wires.is_empty() {
            let _ = writeln!(out, "capturefile=logic-1\ntotal probes={}", wires.len());
        }
        let _ = writeln!(out, "samplerate={}", self.written.rate);
        let _ = writeln!(out, "total analog={}", traces.len());
        named(&mut out, "probe", 1, wires);
        named(&mut out, "analog", wires.len() + 1, traces);
        if !wires.is_empty() {
            let _ = writeln!(out, "unitsize={}", wires.len().div_ceil(8));
        }
        out
    }

    /// Writes the logic channels: a bit each, the first in the lowest of a sample's first byte.
    fn logic(&mut self, wires: &[usize]) -> Result<(), Error> {
        let window = self.written.window.clone();
        let unit = wires.len().div_ceil(8);
        let mut wires = (wires.iter())
            .map(|&c| Wire::new(c, &mut self.blocks, &window))
            .collect::<Result<Vec<_>, _>>()?;
        // The sample before the first in hand.
        let mut last = vec![0; unit];
        for (bit, wire) in wires.iter().enumerate() {
            last[bit / 8] |= u8::from(wire.level) << (bit % 8);
        }
        let total = self.written.samples;
        let mut bytes = Vec::new();
        let mut first = 0;
        for n in 1.. {
            let count = (total - first).min((MEMBER / unit) as u64);
            let end = first + count;
            // The bits that change at each sample. After the last there's one more, for the edges
            // that no sample is late enough for.
            let places = count + u64::from(end == total);
            bytes.clear();
            bytes.resize(places as usize * unit, 0u8);
            for (bit, wire) in wires.iter_mut().enumerate() {
                let mask = 1 << (bit % 8);
                while let Some(tick) = wire.edge {
                    let (sample, late) = self.axis.sample(tick);
                    if sample >= first + places {
                        break;
                    }
                    let byte = &mut bytes[(sample - first) as usize * unit + bit / 8];
                    // Two edges at a sample are a pulse that ended before it.
                    self.written.pulses += u64::from(*byte & mask != 0);
                    *byte ^= mask;
                    self.written.late |= late;
                    wire.next(&mut self.blocks, &window)?;
                }
            }
            let after = &bytes[count as usize * unit..];
            self.written.pulses += after.iter().map(|b| u64::from(b.count_ones())).sum::<u64>();
            bytes.truncate(count as usize * unit);
            // Each sample is the one before with those bits changed.
            for (byte, last) in bytes.iter_mut().zip(&last) {
                *byte ^= last;
            }
            for i in unit..bytes.len() {
                bytes[i] ^= bytes[i - unit];
            }
            last.copy_from_slice(&bytes[bytes.len() - unit..]);
            self.samples(&format!("logic-1-{n}"), &bytes)?;
            first = end;
            if first == total {
                break;
            }
        }
        self.written.unknown += wires.iter().map(|w| w.unknown).sum::<u64>();
        Ok(())
    }

    /// Writes analog channel `c` as the file's channel `index`: an f32 a sample, little-endian.
    fn analog(&mut self, c: usize, index: usize) -> Result<(), Error> {
        let window = self.written.window.clone();
        // What a code counts, where the channel has codes.
        let step = match self.blocks.footer.header.channels[c].data {
            ChannelKind::Analog {
                coding: AnalogCoding::Int(int),
                ..
            } => Some(int.scale().times(1.0)),
            _ => None,
        };
        let mut trace = Changes::new(c, &mut self.blocks, &window)?;
        let total = self.written.samples;
        let (mut at, mut members) = (0, 0);
        let mut values: Vec<f32> = Vec::new();
        loop {
            let value = match trace.shown {
                Value::Real(sample) => {
                    let (value, rounded) = narrowed(sample, step);
                    self.written.rounded += u64::from(rounded);
                    value
                }
                _ => {
                    self.written.unknown += 1;
                    f32::NAN
                }
            };
            let next = trace.next.filter(|(tick, _)| *tick < window.end);
            let end = match next {
                Some((tick, next)) => {
                    let (sample, late) = self.axis.sample(tick);
                    self.written.late |= late && next != Value::Unknown;
                    sample
                }
                None => total,
            };
            if at == end && trace.shown != Value::Unknown {
                self.written.values += 1;
            }
            while at < end {
                let more = (end - at).min((MEMBER / 4 - values.len()) as u64);
                values.resize(values.len() + more as usize, value);
                at += more;
                if values.len() == MEMBER / 4 || at == total {
                    members += 1;
                    let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
                    self.samples(&format!("analog-1-{index}-{members}"), &bytes)?;
                    values.clear();
                }
            }
            if next.is_none() {
                return Ok(());
            }
            trace.take(&mut self.blocks)?;
        }
    }
}

/// `sample` as an f32, and whether that has lost digits of it: the code it was, of a channel whose
/// codes are `step` apart, or else the digits it is written with.
fn narrowed(sample: Sample, step: Option<f64>) -> (f32, bool) {
    match sample {
        Sample::F32(v) => (v, false),
        Sample::U64(v) => (v as f32, v as f32 as i128 != i128::from(v)),
        Sample::I64(v) => (v as f32, v as f32 as i128 != i128::from(v)),
        Sample::F64(v) => {
            let near = v as f32;
            let off = (f64::from(near) - v).abs();
            let lost = match step {
                Some(step) => off >= step.abs() / 2.0,
                None => off != 0.0 && near.to_string().parse() != Ok(v),
            };
            (near, lost)
        }
    }
}

/// `name` as a value of the metadata, whose blanks at either end aren't read unless escaped.
fn held(name: &str) -> String {
    let mut held = String::with_capacity(name.len());
    let inner = name.trim_matches(' ');
    let blanks = name.len() - name.trim_start_matches(' ').len();
    held.push_str(&"\\s".repeat(blanks));
    for c in inner.chars() {
        match c {
            '\\' => held.push_str("\\\\"),
            '\n' => held.push_str("\\n"),
            '\r' => held.push_str("\\r"),
            '\t' => held.push_str("\\t"),
            c => held.push(c),
        }
    }
    held.push_str(&"\\s".repeat(name.len() - blanks - inner.len()));
    held
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rate_and_its_period_are_said_in_their_own_units() {
        for (hz, rate, unit, every) in [
            (1, "1", "", "1 s"),
            (999, "999", "", "1.002 ms"),
            (31_500, "31.5", "k", "31.747 us"),
            (50_000_000, "50", "M", "20 ns"),
            (96_000_000, "96", "M", "10.417 ns"),
            (1_000_000_007, "1.000000007", "G", "1000 ps"),
            (2_000_000_000, "2", "G", "500 ps"),
        ] {
            let of = SampleRate::new(hz).unwrap();
            assert_eq!(scaled(of), (rate.to_owned(), unit));
            assert_eq!(format!("{rate}{unit}").parse(), Ok(of));
            assert_eq!(period(of), every);
        }
    }
}
