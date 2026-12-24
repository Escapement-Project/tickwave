//! The UART in `crates/decoders/src/uart.rs`, which takes turns, as a decoder that reads frames. The
//! protocol, the schema and the arithmetic are that file's, whose words on them hold here too.

use escapement_tickwave_decode::contract::{Cut, Element, Out, Stop, Val, Why, Wire, WireDecoder};
use escapement_tickwave_decode::{
    Bound, Definition, Id, Reason, Span, Status, Tick, TickLength, grouped,
};
use escapement_tickwave_decoders::uart::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[path = "../../src/uart/measure.rs"]
mod measure;

use measure::{EDGES, MORE, TRIES};

/// The baud rate a binding leaves out, in hundredths, and the least and the most.
const BAUD_DEFAULT: i64 = 11_520_000;
const BAUDS: std::ops::RangeInclusive<i64> = 100..=100_000_000_000;
/// The fewest ticks in a bit a line is read at.
const TICKS: u64 = 2;
/// The bytes, breaks and glitches a `rate` item covers.
const COVERED: u8 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Parity {
    Even,
    Odd,
    Mark,
    Space,
}

impl Parity {
    /// The parity bit of `data`.
    fn of(self, data: u16) -> bool {
        let odd = data.count_ones() % 2 == 1;
        match self {
            Parity::Even => odd,
            Parity::Odd => !odd,
            Parity::Mark => true,
            Parity::Space => false,
        }
    }
}

/// What a frame holds, and how the line sends it.
#[derive(Clone, Copy, Debug)]
struct Format {
    data: usize,
    parity: Option<Parity>,
    /// The `stop` setting's choice.
    stop: usize,
    msb_first: bool,
    inverted: bool,
}

impl Format {
    /// The bits between a frame's start and its stop.
    fn held(&self) -> usize {
        self.data + usize::from(self.parity.is_some())
    }

    /// The data bits of a frame's, as the line sent them.
    fn raw(&self, bits: u16) -> u16 {
        bits >> 1 & ((1 << self.data) - 1)
    }

    /// Whether a frame's bits, all sampled and the start bit lowest, make one with no error.
    fn holds(&self, bits: u16) -> bool {
        let parity = bits >> (1 + self.data) & 1 == 1;
        let stops = if self.stop == 0 { 0b1 } else { 0b11 };
        bits & 1 == 0
            && self.parity.is_none_or(|p| parity == p.of(self.raw(bits)))
            && bits >> (1 + self.held()) == stops
    }
}

/// A bit's length: so many ticks for so many bits, exact.
#[derive(Clone, Copy, Debug)]
struct Bit {
    ticks: u128,
    bits: u128,
}

impl Bit {
    /// A bit at `baud`, in hundredths, in ticks `tick` long: 100 / baud s over num / den s.
    fn at(baud: u64, tick: TickLength) -> Self {
        Self {
            ticks: 100 * u128::from(tick.den),
            bits: u128::from(baud) * u128::from(tick.num),
        }
    }

    /// Whether it's shorter than `ticks` ticks.
    fn under(self, ticks: u64) -> bool {
        self.ticks < u128::from(ticks) * self.bits
    }

    /// Whether it's within a sixteenth of `other`.
    fn near(self, other: Self) -> bool {
        let (a, b) = (self.ticks * other.bits, other.ticks * self.bits);
        16 * a.abs_diff(b) <= b
    }

    /// How far from the border before bit `k` an edge `after` ticks from the start lies, in 256ths
    /// of a bit; None where that's over a quarter of a bit and the tick that rounding two edges
    /// takes.
    fn off_border(self, after: Tick, k: u64) -> Option<u64> {
        let off = (after as u128 * self.bits).abs_diff(u128::from(k) * self.ticks);
        (4 * off <= self.ticks + 4 * self.bits).then(|| (256 * off / self.ticks) as u64)
    }
}

/// Where a frame's samples and the borders between its bits lie, in ticks after its start.
#[derive(Clone, Debug)]
struct Plan {
    /// Each bit's sample: the start's, the data's, the parity's where there is one, the stops'.
    samples: Vec<Tick>,
    /// Each bit's start, and the last one's end.
    borders: Vec<Tick>,
    /// A fall after a high longer than this is a start bit's.
    proof: Tick,
}

impl Plan {
    fn new(bit: Bit, f: &Format) -> Self {
        // `eighths` is below 2^7, and a bit's ticks and bits, at the most a rate given makes them,
        // below 2^71 and 2^101.
        let at = |eighths: u64| {
            let ticks = u128::from(eighths) * bit.ticks / (8 * bit.bits);
            // A bit of any length keeps a sum with a tick of the recording's in range.
            ticks.min(TICK_BOUND as u128) as Tick
        };
        let held = f.held() as u64;
        // The first's middle, and half a bit before the last ends.
        let stops: &[(u64, u64)] = match f.stop {
            0 => &[(4, 8)],
            1 => &[(4, 8), (8, 12)],
            _ => &[(4, 8), (12, 16)],
        };
        let first = 8 * (1 + held);
        let bits = (0..=held)
            .map(|k| (8 * k + 4, 8 * k + 8))
            .chain(stops.iter().map(|&(m, e)| (first + m, first + e)));
        let (samples, ends): (Vec<Tick>, Vec<Tick>) = bits.map(|(m, e)| (at(m), at(e))).unzip();
        Self {
            samples,
            borders: [0].into_iter().chain(ends).collect(),
            // The longest high a fall ends inside a frame is every bit it holds but one.
            proof: at(8 * held - 4),
        }
    }

    fn last_sample(&self) -> Tick {
        self.samples.last().copied().unwrap_or(0)
    }

    fn end(&self) -> Tick {
        self.borders.last().copied().unwrap_or(0)
    }

    /// How many samples come before `after` ticks from a frame's start.
    fn taken(&self, after: Tick) -> usize {
        self.samples.partition_point(|&at| at < after)
    }
}

/// Falls inside frames, after their starts: how far, summed, in ticks and in bits, and how many. A
/// fall is timed against a fall, so a line that rises slower than it falls moves neither.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Falls {
    ticks: u64,
    bits: u64,
    count: u32,
}

impl Falls {
    fn add(&mut self, after: Tick, bits: usize) {
        self.ticks = self.ticks.saturating_add(after as u64);
        self.bits = self.bits.saturating_add(bits as u64);
        self.count = self.count.saturating_add(1);
    }

    /// The bit they give.
    fn bit(&self) -> Bit {
        Bit {
            ticks: self.ticks.into(),
            bits: self.bits.into(),
        }
    }

    /// The rate they give in ticks `tick` long, and how far off it may be, in hundredths of a baud.
    fn rate(&self, tick: TickLength) -> (u128, u128) {
        let (ticks, bits) = (u128::from(self.ticks), u128::from(self.bits));
        let per = (ticks * u128::from(tick.num)).max(1);
        let rate = 100 * bits * u128::from(tick.den) / per;
        // Two edges' rounding puts a distance out by less than a tick, and where a line keeps step
        // with the recording, every one the same way. The division above adds one.
        (rate, rate * u128::from(self.count) / ticks.max(1) + 1)
    }
}

/// A rate as a label writes it, from hundredths of a baud: 115,200 or 45.45.
fn baud_text(hundredths: u128) -> String {
    let whole = grouped(u64::try_from(hundredths / 100).unwrap_or(u64::MAX));
    match hundredths % 100 {
        0 => whole,
        n if n % 10 == 0 => format!("{whole}.{}", n / 10),
        n => format!("{whole}.{n:02}"),
    }
}

/// `rate`, which may be `off` off, to a multiple of the least of 1, 2, 5, 10, 20 and so on that's as
/// much: its last digit is the last it can say anything of.
fn rounded(rate: u128, off: u128) -> u128 {
    let steps = (0..38).flat_map(|k| [1, 2, 5].map(|n| n * 10u128.pow(k)));
    let step = steps.into_iter().find(|&s| s >= off).unwrap_or(1);
    (rate + step / 2) / step * step
}

/// The furthest from 0 a place in a frame lies, so that sums of a few stay in range.
const TICK_BOUND: Tick = 1 << 60;

/// What a frame of this line is: the shortest stretch of it that means something on its own.
#[derive(Debug)]
pub enum Frame {
    Byte(Byte),
    /// A low that ended before the start bit's middle.
    Glitch {
        start: Tick,
        end: Tick,
        proven: bool,
    },
    /// The line has been low since `since` for longer than a byte holds it, from an edge or not.
    Break {
        since: Tick,
        seen: bool,
    },
    /// The break ends.
    Rise(Tick),
    /// A low the input began in ends, too short for a break.
    Nothing,
    /// The rate the line runs at. It passes nothing: the bytes it was found in come next.
    Measured(Falls),
    /// The line no rate was found for, from its first fall.
    Unmeasured {
        fall: Option<Tick>,
        why: Reason,
        tries: u8,
    },
    /// A fall on a line no rate reads.
    Unread(Tick),
}

/// A start bit's fall, and the bits after it as sampled, the start bit lowest.
#[derive(Clone, Copy, Debug, Default)]
pub struct Byte {
    start: Tick,
    end: Tick,
    bits: u16,
    sampled: usize,
    /// Whether the fall is surely a start bit's: the line was high for longer than inside a frame.
    proven: bool,
    /// How far after its start the line last fell, once its start bit was sampled.
    fall: Option<Tick>,
    /// Where the low it ends in began, where that is a break.
    broken: Option<Tick>,
    cut: Option<Why>,
}

impl Byte {
    /// The byte as far as the input goes, where that ended: whole where it's past its last bit.
    fn as_seen(mut self, stop: Stop) -> Result<Frame, Stop> {
        let cut = stop.cut().ok_or(stop)?;
        if cut.at < self.end {
            (self.end, self.cut) = (cut.at, Some(cut.why));
        }
        Ok(Frame::Byte(self))
    }
}

/// Where the line's rate comes from.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum Rate {
    Given,
    /// It is still to be measured, after so many tries.
    Sought(u8),
    Measured(Falls),
    /// None is, for the rest of the run.
    GivenUp(Reason),
}

/// The `rate` item of the input since its start or the last gap.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum RateItem {
    /// It opens at the next fall.
    Due,
    /// It covers so many bytes, breaks and glitches, and the falls inside those bytes that are
    /// surely bytes. No falls once a byte whose start is proven has a framing error.
    Open {
        id: Id,
        covers: u8,
        falls: Option<Falls>,
    },
    Closed,
}

/// What the line is framed by.
#[derive(Clone, Debug, Default)]
enum Reading {
    By(Arc<Plan>),
    /// Nothing yet: its bit is being measured.
    #[default]
    Measuring,
    /// Nothing, for this reason.
    Refused(Reason),
}

/// What the line so far leaves for the next frame.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Line {
    /// The last frame began at a start bit, and its stop bits held.
    proven: bool,
    /// The break open, and whether its fall was seen.
    broken: Option<(Id, bool)>,
    rate: Rate,
    item: RateItem,
    /// What the binding and `rate` make of the line.
    #[serde(skip)]
    reading: Reading,
}

pub struct Uart {
    format: Format,
    /// The rate given, in hundredths of a baud; None where it's measured.
    given: Option<u64>,
    /// None where the source doesn't say how long a tick is.
    tick: Option<TickLength>,
    /// The line's level where it idles.
    idle: bool,
}

impl Uart {
    fn reading(&self, rate: &Rate) -> Reading {
        let Some(tick) = self.tick else {
            return Reading::Refused(NO_TICK);
        };
        let bit = match (self.given, rate) {
            (Some(baud), _) => Bit::at(baud, tick),
            (None, Rate::Measured(falls)) => falls.bit(),
            (None, Rate::GivenUp(why)) => return Reading::Refused(*why),
            (None, _) => return Reading::Measuring,
        };
        match bit.under(TICKS) {
            true => Reading::Refused(TOO_FAST),
            false => Reading::By(Arc::new(Plan::new(bit, &self.format))),
        }
    }

    /// Looks ahead along the line for its rate, and passes nothing where it finds one.
    fn measure(&self, before: u8, wire: &mut Wire<'_>) -> Result<Frame, Stop> {
        wire.peek()?;
        // The first fall ahead, as every second edge from there on is.
        let first = usize::from(wire.high(LINE) != self.idle);
        let mut ahead = wire.clone();
        let (mut edges, mut tries) = (vec![], before);
        loop {
            let (upto, stops) = match ahead.next() {
                Ok(e) => {
                    edges.push(e.at);
                    match edges.len().checked_sub(EDGES) {
                        Some(more) if more.is_multiple_of(MORE) => (e.at, false),
                        _ => continue,
                    }
                }
                Err(stop) => (stop.cut().ok_or(stop)?.at, true),
            };
            let few = edges.len() < EDGES;
            let found = if edges.len() < measure::FEWEST {
                Err(TOO_LITTLE)
            } else {
                tries += 1;
                let latest = edges.len().saturating_sub(EDGES);
                let fall = latest + (latest + first) % 2;
                measure::measure(edges.get(fall..).unwrap_or_default(), upto, &self.format)
            };
            match found {
                Ok(falls) => return Ok(Frame::Measured(falls)),
                Err(_) if !stops && tries < TRIES => {}
                Err(why) => {
                    *wire = ahead;
                    return Ok(Frame::Unmeasured {
                        fall: edges.get(first).copied(),
                        why: if why == NO_FIT && few {
                            TOO_LITTLE
                        } else {
                            why
                        },
                        tries,
                    });
                }
            }
        }
    }

    /// Opens the `rate` item at `at`, the first fall of a stretch of input: the rate its bytes are
    /// read at, or `why` none are.
    fn open_rate(&self, line: &mut Line, at: Tick, why: Option<Reason>, out: &mut Out<'_>) {
        if !matches!(line.item, RateItem::Due) {
            return;
        }
        let mut item = out.item(RATE, at);
        let read_at = match (why, line.rate, self.given) {
            (Some(why), ..) => {
                item.set(RATE_BAUD, why).set(RATE_BYTES, Val::Name(0));
                None
            }
            (_, Rate::Measured(falls), _) => {
                let (rate, off) = self.tick.map_or((0, 1), |t| falls.rate(t));
                Some((rounded(rate, off), FROM_MEASURED))
            }
            (.., given) => given.map(|g| (g.into(), FROM_GIVEN)),
        };
        if let Some((baud, from)) = read_at {
            item.set(RATE_BAUD, &*baud_text(baud));
            item.set(RATE_FROM, Val::Name(from));
        }
        line.item = RateItem::Open {
            id: item.id(),
            covers: 0,
            falls: Some(Falls::default()),
        };
    }

    /// Counts a byte, break or glitch that ended at `end` towards the `rate` item, and closes it
    /// after enough. Open to the stretch's end, it would hold back what the host counts as settled.
    fn covered(&self, line: &mut Line, end: Tick, out: &mut Out<'_>) {
        if let RateItem::Open { covers, .. } = &mut line.item {
            *covers = covers.saturating_add(1);
            if *covers >= COVERED {
                self.close_rate(line, end, None, out);
            }
        }
    }

    /// Closes the `rate` item, saying what its bytes run at where that isn't the rate given.
    fn close_rate(&self, line: &mut Line, end: Tick, cut: Option<Why>, out: &mut Out<'_>) {
        let RateItem::Open { id, falls, .. } = line.item else {
            return;
        };
        line.item = RateItem::Closed;
        let mut item = out.again(id);
        if let (Some(given), Some(tick), Some(falls)) = (self.given, self.tick, falls)
            && falls.count > 0
        {
            let (rate, off) = falls.rate(tick);
            if rate.abs_diff(given.into()) > off {
                item.set(RATE_RUNS_AT, &*baud_text(rounded(rate, off)));
            }
        }
        item.end(end, Status::Complete, cut);
    }

    fn byte(&self, line: &mut Line, plan: &Plan, b: Byte, out: &mut Out<'_>) {
        let Format {
            data, msb_first, ..
        } = self.format;
        // Bits `a..z`, as far as the byte goes.
        let span = |a: usize, z: usize| Span {
            start: (b.start + plan.borders[a]).min(b.end),
            end: (b.start + plan.borders[z]).min(b.end),
        };
        let bit = |k: usize| b.bits >> k & 1 == 1;
        let mut item = out.item(BYTE, b.start);
        match line.proven {
            true => item.part(START, Val::Phase, span(0, 1)),
            false => item.part(START, DOUBTFUL, span(0, 1)),
        };

        let raw = self.format.raw(b.bits);
        let after = 1 + data;
        if b.sampled < after {
            item.part(DATA, UNSAMPLED, span(1, after));
        } else {
            let value = match msb_first {
                true => raw.reverse_bits() >> (16 - data),
                false => raw,
            };
            let [byte, ninth] = value.to_le_bytes();
            item.part(DATA, Val::Word(byte.into()), span(1, after));
            if value < 0x80 {
                character(byte, |c| {
                    item.set(CHAR, c);
                });
            }
            if data == 9 {
                item.set(NINTH, ninth == 1);
            }
        }
        item.elements(
            BITS,
            (1..b.sampled.min(after)).map(|k| Element {
                at: b.start + plan.samples[k],
                cell: span(k, k + 1),
                value: bit(k).into(),
            }),
        );

        let parity = self.format.parity.map(|p| bit(after) == p.of(raw));
        let wrong = parity == Some(false) && b.sampled > after;
        if parity.is_some() {
            let value = match b.sampled > after {
                true => Val::Name(if wrong { PARITY_BAD } else { PARITY_OK }),
                false => UNSAMPLED.into(),
            };
            item.part(PARITY, value, span(after, after + 1));
        }
        let stop_at = 1 + self.format.held();
        let whole = b.sampled == plan.samples.len();
        let low = (stop_at..b.sampled).any(|k| !bit(k));
        let stop = match (low, whole) {
            (true, _) => Val::Name(STOP_BAD),
            (false, true) => Val::Name(STOP_OK),
            (false, false) => UNSAMPLED.into(),
        };
        item.part(STOP, stop, span(stop_at, plan.samples.len()));

        let error = match (low, wrong) {
            // The break it ends in stands for it.
            (true, _) if b.broken.is_some() => None,
            (true, _) => Some(FRAMING),
            (false, true) => Some(PARITY_WRONG),
            (false, false) => None,
        };
        if let Some(kind) = error {
            item.child(kind, b.start)
                .end(b.end, Status::Complete, b.cut);
        }
        if let RateItem::Open { falls, .. } = &mut line.item
            && error == Some(FRAMING)
            && line.proven
        {
            *falls = None;
        }
        let status = match b.cut {
            Some(Why::Gap) if !whole => Status::Incomplete(GAP_CUT),
            Some(_) if !whole => Status::Incomplete(END_CUT),
            _ => Status::Complete,
        };
        item.end(b.end, status, b.cut);
        // A frame that began on a data bit may hold an idle, and its falls lie anywhere after one.
        if let RateItem::Open {
            falls: Some(falls), ..
        } = &mut line.item
            && let Some(after) = b.fall
            && line.proven
            && whole
            && !low
            && !wrong
        {
            falls.add(after, plan.taken(after));
        }
        line.proven &= !low;
        if b.cut.is_none() {
            self.covered(line, b.end, out);
        }
    }
}

impl WireDecoder for Uart {
    type State = Line;
    type Frame<'a> = Frame;

    fn definition() -> Definition {
        (*definition()).clone()
    }

    fn bind(b: &Bound) -> Self {
        let format = Format {
            data: b.int(DATA_BITS).map_or(8, |n| n.clamp(5, 9) as usize),
            parity: match b.choice(PARITY_BIT) {
                Some(1) => Some(Parity::Even),
                Some(2) => Some(Parity::Odd),
                Some(3) => Some(Parity::Mark),
                Some(4) => Some(Parity::Space),
                _ => None,
            },
            stop: b.choice(STOP_BITS).unwrap_or(0),
            msb_first: b.flag(MSB_FIRST).unwrap_or(false),
            inverted: b.flag(INVERTED).unwrap_or(false),
        };
        let baud = b.decimal(BAUD).unwrap_or(BAUD_DEFAULT);
        let baud = baud.clamp(*BAUDS.start(), *BAUDS.end()) as u64;
        Self {
            idle: !format.inverted,
            format,
            given: (!b.flag(MEASURE).unwrap_or(false)).then_some(baud),
            tick: b.tick().filter(|t| t.num > 0),
        }
    }

    fn start(&self, from: Option<Tick>) -> Line {
        // Any rate measured from elsewhere could differ from the one the recording's start gives.
        let rate = match (self.given, from) {
            (Some(_), _) => Rate::Given,
            (None, Some(_)) => Rate::GivenUp(NOT_YET),
            (None, None) => Rate::Sought(0),
        };
        let reading = self.reading(&rate);
        // A window's own start is no start of the line's, for an item that says what it's read at.
        let item = match (from, &reading) {
            (Some(_), Reading::By(_)) => RateItem::Closed,
            _ => RateItem::Due,
        };
        Line {
            proven: false,
            broken: None,
            rate,
            item,
            reading,
        }
    }

    fn read(&self, line: &Line, wire: &mut Wire<'_>) -> Result<Frame, Stop> {
        if line.broken.is_some() {
            return wire.turn(LINE, self.idle).map(|e| Frame::Rise(e.at));
        }
        let plan = match (&line.reading, line.rate) {
            (Reading::By(plan), _) => plan,
            (Reading::Measuring, Rate::Sought(tries)) => return self.measure(tries, wire),
            _ => return wire.turn(LINE, !self.idle).map(|e| Frame::Unread(e.at)),
        };
        // A low the input began in: a break once it has lasted as long as one.
        if wire.high(LINE) != self.idle {
            let since = wire.since(LINE);
            return match wire.change_before(LINE, since + plan.last_sample() + 1)? {
                Some(_) => wire.next().map(|_| Frame::Nothing),
                None => Ok(Frame::Break { since, seen: false }),
            };
        }
        let start = wire.turn(LINE, !self.idle)?.at;
        let mut byte = Byte {
            start,
            end: start + plan.end(),
            proven: start - wire.before(LINE) > plan.proof,
            ..Byte::default()
        };
        for (k, &at) in plan.samples.iter().enumerate() {
            let high = match wire.level_at(LINE, start + at) {
                Err(stop) => return byte.as_seen(stop),
                Ok(level) => level == self.idle,
            };
            if k == 0 && high {
                return Ok(Frame::Glitch {
                    start,
                    end: wire.since(LINE),
                    proven: byte.proven,
                });
            }
            byte.bits |= u16::from(high) << k;
            byte.sampled += 1;
        }
        // Low all through, it is a break in place of a byte.
        if wire.since(LINE) == start {
            return Ok(Frame::Break {
                since: start,
                seen: true,
            });
        }
        byte.fall = (wire.passed().iter().rev())
            .find(|e| e.after(LINE) != self.idle)
            .map(|e| e.at - start)
            .filter(|&after| after > plan.samples[0]);
        // It ends where its last stop bit does, or where the next frame starts if that is sooner.
        // Where it ends with the line low, whether that low is a break is still to be seen.
        loop {
            let high = wire.high(LINE) == self.idle;
            let low_from = wire.since(LINE);
            let upto = match high {
                true => byte.end,
                false => byte.end.max(low_from + plan.last_sample() + 1),
            };
            match (wire.change_before(LINE, upto), high) {
                (Err(stop), _) => return byte.as_seen(stop),
                (Ok(Some(next)), true) => {
                    byte.end = next.at;
                    return Ok(Frame::Byte(byte));
                }
                (Ok(None), true) => return Ok(Frame::Byte(byte)),
                (Ok(None), false) => {
                    byte.broken = Some(low_from);
                    return Ok(Frame::Byte(byte));
                }
                (Ok(Some(rise)), false) => {
                    wire.next()?;
                    if rise.at >= byte.end {
                        return Ok(Frame::Byte(byte));
                    }
                }
            }
        }
    }

    fn take(&self, line: &mut Line, frame: Frame, out: &mut Out<'_>) {
        match frame {
            Frame::Byte(b) => {
                self.open_rate(line, b.start, None, out);
                line.proven |= b.proven;
                if let Reading::By(plan) = line.reading.clone() {
                    self.byte(line, &plan, b, out);
                }
                if let Some(since) = b.broken {
                    line.broken = Some((out.item(BREAK, since).id(), true));
                }
            }
            Frame::Glitch { start, end, proven } => {
                self.open_rate(line, start, None, out);
                line.proven |= proven;
                out.item(GLITCH, start).close(end);
                self.covered(line, end, out);
            }
            Frame::Break { since, seen } => {
                if seen {
                    self.open_rate(line, since, None, out);
                }
                line.broken = Some((out.item(BREAK, since).id(), seen));
            }
            Frame::Rise(at) => {
                if let Some((id, seen)) = line.broken.take() {
                    line.proven = false;
                    let mut item = out.again(id);
                    match seen {
                        true => item.set(LASTED, &*lasted(at - id.anchor, self.tick)),
                        false => item.set(LASTED, UNSEEN),
                    };
                    item.close(at);
                    self.covered(line, at, out);
                }
            }
            Frame::Nothing => {}
            Frame::Measured(falls) => {
                line.rate = Rate::Measured(falls);
                line.reading = self.reading(&line.rate);
            }
            Frame::Unmeasured { fall, why, tries } => {
                if let Some(at) = fall {
                    self.open_rate(line, at, Some(why), out);
                }
                line.rate = match tries < TRIES {
                    true => Rate::Sought(tries),
                    false => Rate::GivenUp(why),
                };
                line.reading = self.reading(&line.rate);
            }
            Frame::Unread(at) => {
                if let Reading::Refused(why) = line.reading {
                    self.open_rate(line, at, Some(why), out);
                }
            }
        }
    }

    fn cut(&self, line: &mut Line, cut: Cut, out: &mut Out<'_>) {
        if let Some((id, _)) = line.broken.take() {
            out.again(id).cut(cut.at, Status::Complete, cut.why);
        }
        self.close_rate(line, cut.at, Some(cut.why), out);
        (line.proven, line.item) = (false, RateItem::Due);
    }

    fn restore(&self, line: &mut Line) -> Result<(), &'static str> {
        if let Rate::Measured(falls) = &line.rate
            && (falls.count == 0 || falls.bits == 0 || falls.bit().under(measure::TICKS))
        {
            return Err("a rate measured from no falls, or faster than any is");
        }
        line.reading = self.reading(&line.rate);
        Ok(())
    }
}

/// `b`, of ASCII, as a label writes it, handed to `put`: a control character by its escape.
fn character(b: u8, put: impl FnOnce(&str)) {
    match b {
        b'\n' => put("\\n"),
        b'\r' => put("\\r"),
        b'\t' => put("\\t"),
        0x20..=0x7E => put(char::from(b).encode_utf8(&mut [0; 4])),
        _ => put(&format!("\\x{b:02x}")),
    }
}

/// `ticks` as a time in the largest unit it holds a whole one of, as the clock's `duration_scaled`
/// writes it.
pub fn lasted(ticks: Tick, tick: Option<TickLength>) -> String {
    let time = tick.and_then(|t| escapement_tickwave_decode::Time::from_ticks(ticks, t));
    let Some(ps) = time.map(|t| t.picoseconds()) else {
        return format!("{ticks} ticks");
    };
    let units = [("s", 12), ("ms", 9), ("µs", 6), ("ns", 3)];
    let (unit, digits) = (units.into_iter())
        .find(|&(_, d)| ps >= 10u64.pow(d))
        .unwrap_or(("ps", 0));
    let per = 10u64.pow(digits);
    if ps % per == 0 {
        return format!("{} {unit}", ps / per);
    }
    let text = format!("{}.{:0w$}", ps / per, ps % per, w = digits as usize);
    format!("{} {unit}", text.trim_end_matches('0'))
}
