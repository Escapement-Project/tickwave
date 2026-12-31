//! A UART's line, one direction of it: each byte framed from its start bit's fall, with its start,
//! data, parity and stop bits as fields and its data bits as elements; and an item for each framing
//! error, wrong parity, break and glitch.
//!
//! A bit is an exact fraction of the recording's ticks, from the `baud` setting. Each is sampled at
//! its middle, counted from the start bit's fall, and one and a half stop bits at the first's middle
//! and half a bit before they end; the level there is the one after every edge at or before that
//! tick. Nothing inside a frame moves the samples, as nothing does in a receiver, so what decodes
//! here is what a receiver at that rate takes. Levels are named as an uninverted line has them: it
//! idles high.
//!
//! A frame begins at a fall while none is under way. Where the line is high again at the start bit's
//! middle there was no frame, and the low is a glitch. A frame ends where its last stop bit does, or
//! at the next frame's start where that comes sooner. After a stop bit read low, a framing error,
//! the next frame begins at the next fall. A line low from a fall through the last stop bit's sample
//! is a break, until it rises, in place of the byte that would begin there.
//!
//! Where a break begins inside a byte, a reader sees the byte whole, its `stop` wrong, and the break
//! from that fall on, which stands for the byte's framing error. So a byte that ends with the line
//! low isn't given until the line rises or the low is a break.
//!
//! The fall a frame begins at may be a data bit's, where input begins inside a byte. It is surely a
//! start bit's where the line was high before it for half a bit longer than any high that a fall
//! ends inside a frame, or where the frame before it surely began at one and its stop bits held. Any
//! other byte's `start` is unknown. So where input begins, and after a gap, a break or a framing
//! error, every byte is marked until the line is high for that long.
//!
//! Where a gap or the recording's end cuts a frame, its byte keeps the bits sampled, and is complete
//! once its last stop bit is.
//!
//! With the `measure` setting on, the rate comes from the line (`measure`), which is looked ahead
//! along until its edges give one, and then read from the first. It is measured once, from the recording's
//! start: a rate that changes after that isn't followed. A `rate` item over the first bytes of the
//! input, and over the first after each gap, says what they are read at. It also says what they run
//! at where that isn't the rate given, from the falls inside them. Where no rate can be read, no
//! byte is, and the item covers the whole stretch and says why. A rate given that leaves too few
//! ticks in a bit is refused: the decoder stops where its input begins, and says so there.

use escapement_tickwave_decode::{
    Bound, Cause, Cut, CutBy, Definition, Draft, Element, ElementType, Factory, FieldId, FieldType,
    Id, KindDecl, KindId, Label, Out, PortDecl, Reason, Refusal, Schema, SeqId, SettingDecl,
    SettingId, Span, Status, Stop, Tick, TickLength, Val, Wire, WireDecoder, field, grouped, name,
    seq,
};
use serde::{Deserialize, Serialize};
use std::{ops::RangeInclusive, sync::Arc};

mod measure;

use measure::{EDGES, MORE, TRIES};

pub const LINE: u8 = 0;

/// What a stretch of input is read at, from its start or a gap: one item for each stretch.
pub const RATE: KindId = KindId(0);
pub const BYTE: KindId = KindId(1);
/// A byte's errors: a stop bit read low, and else its parity bit wrong.
pub const FRAMING: KindId = KindId(2);
pub const PARITY_WRONG: KindId = KindId(3);
pub const BREAK: KindId = KindId(4);
pub const GLITCH: KindId = KindId(5);

/// `RATE`'s fields, its rates as text, since one may be a fraction of a baud: the rate its bytes
/// are read at, and where that came from.
pub const RATE_BAUD: FieldId = FieldId(0);
pub const RATE_FROM: FieldId = FieldId(1);
/// The rate the stretch's first bytes run at, where it isn't the one given.
pub const RATE_RUNS_AT: FieldId = FieldId(2);
/// Present where the rate is unknown.
pub const RATE_BYTES: FieldId = FieldId(3);

/// `BYTE`'s fields.
pub const START: FieldId = FieldId(0);
/// The data bits, the lowest eight of nine.
pub const DATA: FieldId = FieldId(1);
/// The data as the character it is in ASCII, where it is one.
pub const CHAR: FieldId = FieldId(2);
/// The highest of nine data bits, which a multidrop bus marks an address with.
pub const NINTH: FieldId = FieldId(3);
pub const PARITY: FieldId = FieldId(4);
pub const STOP: FieldId = FieldId(5);
/// `BREAK`'s field: its span's length as text, for its label.
pub const LASTED: FieldId = FieldId(0);

/// `BYTE`'s data bits, in the order the line has them.
pub const BITS: SeqId = SeqId(0);

/// `RATE_FROM`'s names.
pub const FROM_GIVEN: u16 = 0;
pub const FROM_MEASURED: u16 = 1;
/// `PARITY`'s names.
pub const PARITY_OK: u16 = 0;
pub const PARITY_BAD: u16 = 1;
/// `STOP`'s names.
pub const STOP_OK: u16 = 0;
pub const STOP_BAD: u16 = 1;

/// Why a cut byte's data, parity or stop is unknown.
pub const UNSAMPLED: Reason = Reason(0);
/// Why a byte's start is unknown.
pub const DOUBTFUL: Reason = Reason(1);
/// Why a break's length is unknown.
pub const UNSEEN: Reason = Reason(2);
/// Why no rate reads the line.
pub const NO_TICK: Reason = Reason(3);
/// Why none is measured.
pub const SHORT: Reason = Reason(4);
pub const NO_FIT: Reason = Reason(5);
pub const TOO_LITTLE: Reason = Reason(6);
pub const NOT_YET: Reason = Reason(7);

pub const GAP_CUT: Cause = Cause(0);
pub const END_CUT: Cause = Cause(1);

pub const BAUD: SettingId = SettingId(0);
pub const MEASURE: SettingId = SettingId(1);
pub const DATA_BITS: SettingId = SettingId(2);
pub const PARITY_BIT: SettingId = SettingId(3);
pub const STOP_BITS: SettingId = SettingId(4);
pub const MSB_FIRST: SettingId = SettingId(5);
pub const INVERTED: SettingId = SettingId(6);

/// The baud rates it takes and its default, in hundredths.
const BAUDS: RangeInclusive<i64> = 100..=100_000_000_000;
const BAUD_DEFAULT: i64 = 11_520_000;
/// The fewest ticks in a bit a line is read at: in fewer, not even the exact rate is sure to read it,
/// so a rate given that leaves fewer is refused.
const TICKS: u64 = 2;
/// The bytes, breaks and glitches a `rate` item covers.
const COVERED: u8 = 32;
/// The furthest a place in a frame lies from its start, so that a sum with a tick stays in range.
const TICK_BOUND: Tick = 1 << 60;

pub fn schema() -> Schema {
    // The shorter label fits over a byte where its hex and character do.
    let error = |kind: &'static str, label: &'static str, short: &'static str| {
        KindDecl::error(kind)
            .with_parents(["byte"])
            .with_read_as("byte")
            .with_row(2)
            .with_labels([label, short].map(|t| Label::default().text(t)).to_vec())
    };
    let rate = || (Label::default().field(RATE_BAUD).text(" baud, ")).field(RATE_FROM);
    Schema::new(vec![
        KindDecl::new("rate")
            .as_summary()
            .with_fields(vec![
                field("baud", FieldType::Text { max: 32 }),
                field("from", FieldType::Name(vec![name("given"), name("measured")])),
                field("runs at", FieldType::Text { max: 32 }),
                field("bytes", FieldType::Name(vec![name("not decoded")])),
            ])
            // A box tries every label whose fields an item holds, so none here is text alone, which
            // an item it isn't true of would show too.
            .with_labels(vec![
                rate().text("; line runs at ").field(RATE_RUNS_AT),
                rate(),
                Label::default().text("No usable baud rate: bytes ").field(RATE_BYTES),
            ]),
        KindDecl::new("byte")
            .with_row(1)
            .with_fields(vec![
                field("start", FieldType::Phase),
                field("data", FieldType::Word { bits: 8 }),
                field("char", FieldType::Text { max: 4 }),
                field("bit 9", FieldType::Bool),
                field("parity", FieldType::Name(vec![name("ok"), name("wrong")]))
                    .with_short("P")
                    .with_wrong(PARITY_BAD),
                field("stop", FieldType::Name(vec![name("ok"), name("wrong")]))
                    .with_wrong(STOP_BAD),
            ])
            .with_sequences(vec![seq("data", ElementType::Bit)])
            .with_labels(vec![
                (Label::default().field(DATA).text(" '"))
                    .field(CHAR)
                    .text("'"),
                Label::default().field(CHAR),
                Label::default().field(DATA),
            ])
            .with_text(DATA)
            .with_text_in_row(),
        error("framing", "Framing error", "Framing"),
        error("parity", "Parity wrong", "Parity"),
        KindDecl::new("break")
            .with_row(2)
            .with_fields(vec![field("lasted", FieldType::Text { max: 32 })])
            .with_labels(vec![
                Label::default().text("Break, ").field(LASTED),
                Label::default().text("Break"),
            ]),
        KindDecl::new("glitch")
            .with_row(2)
            .with_labels(vec![Label::default().text("Glitch under half a bit long")]),
    ])
    .with_reasons([
        "a gap or the recording's end comes before its last bit is sampled",
        "this may be a data bit: the line hasn't idled long enough to tell since the decoder \
         started, a gap, a break or a framing error",
        "it had begun already where the decoder started or a gap ended",
        "the recording doesn't say how long a tick is",
        "the line has fewer than 4 ticks a bit, so capture faster or give the rate",
        "no one rate fits the line in this format, so check the format or give the rate",
        "too little of the line comes before a gap or the recording's end to measure it, so give the \
         rate",
        "it is measured from the recording's start, which the decode hasn't reached here yet",
    ])
    .with_causes([
        "a recording gap interrupts it",
        "the recording ends before its stop bit is sampled",
    ])
    .with_rows(["rate", "bytes", "errors"])
    .with_lead(1)
    // The rate, and a byte and its error.
    .with_open_at_most(3)
}

pub fn factory() -> Factory {
    Factory::frames::<Uart>()
}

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

    /// Its length in ticks as a reader is told it, to a hundredth below, so that it never reads as
    /// long as a length it's under.
    fn ticks_text(self) -> String {
        match 100 * self.ticks / self.bits {
            0 => "under 0.01".to_owned(),
            hundredths => hundredths_text(hundredths),
        }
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
        self.bits += bits as u64;
        self.count += 1;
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

    /// Whether they're ones that `frames` frames may hold, each a bit or more after its start.
    fn of_frames(&self, frames: u32) -> bool {
        let count = u64::from(self.count);
        self.count <= frames && (count..=count * 12).contains(&self.bits) && self.ticks >= count
    }
}

/// A number as a label writes it, from its hundredths: 115,200 or 45.45.
fn hundredths_text(hundredths: u128) -> String {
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
    /// The rate the line runs at. It takes no input: the bytes it was found in come next.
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
    cut: Option<CutBy>,
}

impl Byte {
    /// The byte as far as the input goes, where that ended: whole where it's past its last bit.
    fn as_seen(mut self, stop: Stop) -> Result<Frame, Stop> {
        let cut = stop.cut().ok_or(stop)?;
        if cut.at < self.end {
            (self.end, self.cut) = (cut.at, Some(cut.by));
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
    /// It covers so many bytes, breaks and glitches, and the falls inside those bytes that are surely
    /// bytes. No falls once a byte whose start is proven has a framing error: the rate given may
    /// misread the others too, with no error to show for it.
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

/// A UART's line, with its settings.
pub struct Uart {
    format: Format,
    /// The line's level where it idles.
    idle: bool,
    /// The rate given, in hundredths of a baud; None where it's measured.
    given: Option<u64>,
    /// None where the source doesn't say how long a tick is.
    tick: Option<TickLength>,
}

impl WireDecoder for Uart {
    type State = Line;
    type Frame<'a> = Frame;

    fn definition() -> Definition {
        Definition::new("uart", 1, schema())
            .with_versions(1, 1)
            .with_ports([PortDecl::new("line").about(
                "The line one end sends on. The other direction is an analysis of its own.",
            )])
            .with_settings(vec![
                SettingDecl::decimal("baud", 2, BAUDS, BAUD_DEFAULT)
                    .label("Baud rate")
                    .about(
                        "The bits the line carries a second, start, parity and stop bits included.",
                    ),
                SettingDecl::flag("measure", false)
                    .label("Measure the baud rate")
                    .about(
                        "Whether the rate is measured from the line's first bytes. The baud rate \
                         set isn't used then.",
                    ),
                SettingDecl::int("data", 5..=9, 8)
                    .label("Data bits")
                    .about("The data bits of a byte, its parity bit not counted."),
                SettingDecl::choice("parity", ["none", "even", "odd", "mark", "space"], 0)
                    .label("Parity bit")
                    .about(
                        "The bit after the data: none, one that makes the count of ones even or \
                         odd, or one that is always 1 (mark) or 0 (space).",
                    ),
                SettingDecl::choice("stop", ["1", "1.5", "2"], 0)
                    .label("Stop bits")
                    .about("The least time the line idles after a byte, in bits."),
                SettingDecl::flag("msb_first", false)
                    .label("Most significant bit first")
                    .about(
                        "Whether a byte's most significant bit comes first. Most lines send the \
                         least significant first.",
                    ),
                SettingDecl::flag("inverted", false)
                    .label("Inverted line")
                    .about("Whether the line idles low, as at an RS-232 connector."),
            ])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        let format = Format {
            data: b.int(DATA_BITS)?.clamp(5, 9) as usize,
            parity: match b.choice(PARITY_BIT)? {
                1 => Some(Parity::Even),
                2 => Some(Parity::Odd),
                3 => Some(Parity::Mark),
                4 => Some(Parity::Space),
                _ => None,
            },
            stop: b.choice(STOP_BITS)?,
            msb_first: b.flag(MSB_FIRST)?,
        };
        let baud = b.decimal(BAUD)?.clamp(*BAUDS.start(), *BAUDS.end()) as u64;
        let given = (!b.flag(MEASURE)?).then_some(baud);
        let tick = b.tick().filter(|t| t.num > 0);
        if let (Some(baud), Some(tick)) = (given, tick) {
            let bit = Bit::at(baud, tick);
            if bit.under(TICKS) {
                let (rate, long) = (hundredths_text(baud.into()), bit.ticks_text());
                return Err(format!(
                    "at {rate} baud a bit is {long} ticks long, and reading one takes {TICKS}, so \
                     capture faster"
                )
                .into());
            }
        }
        Ok(Self {
            format,
            idle: !b.flag(INVERTED)?,
            given,
            tick,
        })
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
            // Asked only where a frame begins: inside one, a high this long shows that the frame
            // began at a data bit, and proves nothing of the next.
            proven: start - wire.held_from(LINE) > plan.proof,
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
                        true => {
                            let lasted = crate::clock::duration_scaled(at - id.anchor, self.tick);
                            item.set(LASTED, &*lasted);
                        }
                        false => {
                            item.set(LASTED, UNSEEN);
                        }
                    }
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
            out.again(id).cut(cut.at, Status::Complete, cut.by);
        }
        self.close_rate(line, cut.at, Some(cut.by), out);
        (line.proven, line.item) = (false, RateItem::Due);
    }

    fn restore(&self, line: &mut Line) -> Result<(), &'static str> {
        if let Rate::Measured(falls) = line.rate
            && !(falls.count > 0
                && falls.of_frames(EDGES as u32 / 2)
                && !falls.bit().under(measure::TICKS))
        {
            return Err("a rate measured from falls that no frames give");
        }
        if let RateItem::Open {
            covers,
            falls: Some(falls),
            ..
        } = line.item
            && !falls.of_frames(covers.into())
        {
            return Err("a rate item with falls its bytes don't have");
        }
        line.reading = self.reading(&line.rate);
        Ok(())
    }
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
        Reading::By(Arc::new(Plan::new(bit, &self.format)))
    }

    /// Looks ahead along the line for its rate, after so many tries `before`. Where it finds one the
    /// cursor stays where it is, for the line to be read by it, and otherwise it passes the line
    /// looked at.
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
            let found = if edges.len() < measure::FEWEST {
                Err(TOO_LITTLE)
            } else {
                tries = tries.saturating_add(1);
                let latest = edges.len().saturating_sub(EDGES);
                let fall = latest + (latest + first) % 2;
                measure::measure(edges.get(fall..).unwrap_or_default(), upto, &self.format)
            };
            let why = match found {
                Ok(falls) => return Ok(Frame::Measured(falls)),
                Err(_) if !stops && tries < TRIES => continue,
                Err(NO_FIT) if edges.len() < EDGES => TOO_LITTLE,
                Err(why) => why,
            };
            *wire = ahead;
            return Ok(Frame::Unmeasured {
                fall: edges.get(first).copied(),
                why,
                tries,
            });
        }
    }

    /// Opens the `rate` item at `at`, the first fall of a stretch of input: the rate its bytes are
    /// read at, or `why` none are.
    fn open_rate(&self, line: &mut Line, at: Tick, why: Option<Reason>, out: &mut Out<'_>) {
        if !matches!(line.item, RateItem::Due) {
            return;
        }
        let mut item = out.item(RATE, at);
        let read_at = match (why, line.rate) {
            (Some(why), _) => {
                item.set(RATE_BAUD, why).set(RATE_BYTES, Val::Name(0));
                None
            }
            (None, Rate::Measured(falls)) => {
                let measured = self.tick.map(|t| falls.rate(t));
                measured.map(|(rate, off)| (rounded(rate, off), FROM_MEASURED))
            }
            (None, _) => self.given.map(|baud| (baud.into(), FROM_GIVEN)),
        };
        if let Some((baud, from)) = read_at {
            item.set(RATE_BAUD, &*hundredths_text(baud));
            item.set(RATE_FROM, Val::Name(from));
        }
        line.item = RateItem::Open {
            id: item.id(),
            covers: 0,
            falls: Some(Falls::default()),
        };
    }

    /// Counts a byte, break or glitch that ended at `end` towards the `rate` item, and closes it
    /// after enough. Open to the stretch's end, it would hold back what the host counts as settled,
    /// which is how far a view says it has decoded. The item of a stretch nothing is decoded in has
    /// none to count, and lasts as long as the stretch.
    fn covered(&self, line: &mut Line, end: Tick, out: &mut Out<'_>) {
        if let RateItem::Open { covers, .. } = &mut line.item {
            *covers = covers.saturating_add(1);
            if *covers >= COVERED {
                self.close_rate(line, end, None, out);
            }
        }
    }

    /// Closes the `rate` item at `end`, saying what its bytes run at where that isn't the rate
    /// given.
    fn close_rate(&self, line: &mut Line, end: Tick, cut: Option<CutBy>, out: &mut Out<'_>) {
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
                item.set(RATE_RUNS_AT, &*hundredths_text(rounded(rate, off)));
            }
        }
        item.end(end, Status::Complete, cut);
    }

    /// Emits byte `b`, with its error if it has one.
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
        let start = match line.proven {
            true => Val::Phase,
            false => DOUBTFUL.into(),
        };
        item.part(START, start, span(0, 1));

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
                set_character(&mut item, byte);
            }
            if data == 9 {
                item.set(NINTH, ninth == 1);
            }
        }
        let bits = (1..b.sampled.min(after)).map(|k| Element {
            at: b.start + plan.samples[k],
            cell: span(k, k + 1),
            value: bit(k).into(),
        });
        item.elements(BITS, bits);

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
            let error = item.child(kind, b.start);
            error.end(b.end, Status::Complete, b.cut);
        }
        let status = match b.cut {
            Some(CutBy::Gap) if !whole => Status::Incomplete(GAP_CUT),
            Some(_) if !whole => Status::Incomplete(END_CUT),
            _ => Status::Complete,
        };
        item.end(b.end, status, b.cut);

        // A frame that began on a data bit may hold an idle, and its falls lie anywhere after one.
        if let RateItem::Open { falls, .. } = &mut line.item
            && line.proven
        {
            if error == Some(FRAMING) {
                *falls = None;
            }
            if let (Some(falls), Some(after)) = (falls, b.fall)
                && whole
                && !low
                && !wrong
            {
                falls.add(after, plan.taken(after));
            }
        }
        line.proven &= !low;
        if b.cut.is_none() {
            self.covered(line, b.end, out);
        }
    }
}

/// Gives `item` the character `b` is in ASCII, as a label writes it: a control character by its
/// escape.
fn set_character(item: &mut Draft<'_>, b: u8) {
    match b {
        b'\n' => item.set(CHAR, "\\n"),
        b'\r' => item.set(CHAR, "\\r"),
        b'\t' => item.set(CHAR, "\\t"),
        0x20..=0x7E => item.set(CHAR, &*char::from(b).encode_utf8(&mut [0; 4])),
        _ => item.set(CHAR, &*format!("\\x{b:02x}")),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    const N81: Format = Format {
        data: 8,
        parity: None,
        stop: 0,
        msb_first: false,
    };

    /// 30 Mbaud at 100 MS/s, 10/3 ticks a bit: each middle and border rounded down from its own
    /// place, never from the one before it.
    #[test]
    fn a_frames_places_are_counted_from_its_start_in_exact_fractions() {
        let tick = TickLength {
            num: 1,
            den: 100_000_000,
        };
        let p = Plan::new(Bit::at(3_000_000_000, tick), &N81);
        assert_eq!(p.samples, [1, 5, 8, 11, 15, 18, 21, 25, 28, 31]);
        assert_eq!(p.borders, [0, 3, 6, 10, 13, 16, 20, 23, 26, 30, 33]);
        assert_eq!(p.proof, 25, "7.5 bits");
        // A parity bit and 1.5 stop bits: the last sample is half a bit before the end.
        let f = Format {
            data: 5,
            parity: Some(Parity::Even),
            stop: 1,
            ..N81
        };
        let p = Plan::new(Bit::at(1_000_000_000, tick), &f);
        assert_eq!(p.samples, [5, 15, 25, 35, 45, 55, 65, 75, 80]);
        assert_eq!(p.borders, [0, 10, 20, 30, 40, 50, 60, 70, 80, 85]);
        assert_eq!(p.proof, 55, "5.5 bits");
    }

    #[test]
    fn a_bit_of_any_length_keeps_its_places_in_range() {
        let f = Format { stop: 2, ..N81 };
        let longest = TickLength {
            num: 1,
            den: u64::MAX,
        };
        let p = Plan::new(Bit::at(*BAUDS.start() as u64, longest), &f);
        assert!(p.borders.iter().chain(&p.samples).all(|&t| t <= TICK_BOUND));
        let shortest = TickLength {
            num: u64::MAX,
            den: 1,
        };
        let p = Plan::new(Bit::at(*BAUDS.end() as u64, shortest), &f);
        assert_eq!((p.last_sample(), p.end()), (0, 0));
    }

    /// A state's falls are ones its frames may hold, at a bit no shorter than any measured, or adding
    /// and dividing them could go out of range.
    #[test]
    fn a_state_holds_no_falls_that_no_frames_give() {
        let uart = |given| Uart {
            format: N81,
            idle: true,
            given,
            tick: Some(TickLength {
                num: 1,
                den: 1_000_000_000,
            }),
        };
        let restores = |given, rate, item| {
            let mut line = uart(given).start(None);
            (line.rate, line.item) = (rate, item);
            uart(given).restore(&mut line).is_ok()
        };
        // Twelve bits over 120 ticks.
        let falls = |ticks, bits, count| Falls { ticks, bits, count };
        let good = falls(120, 12, 3);
        assert!(restores(None, Rate::Measured(good), RateItem::Due));
        for bad in [
            falls(0, 0, 0),
            falls(47, 12, 3),
            falls(120, 37, 3),
            falls(120, 2, 3),
            falls(9_700, 970, 97),
        ] {
            assert!(!restores(None, Rate::Measured(bad), RateItem::Due));
        }
        let open = |covers, falls| RateItem::Open {
            id: Id::new(RATE, 0),
            covers,
            falls: Some(falls),
        };
        assert!(restores(Some(100), Rate::Given, open(3, good)));
        for item in [open(2, good), open(3, falls(120, 1 << 60, 3))] {
            assert!(!restores(Some(100), Rate::Given, item));
        }
    }

    #[test]
    fn a_rate_is_written_to_the_last_place_it_may_be_off_by() {
        for (rate, off, text) in [
            (11_876_249, 1, "118,762.49"),
            (11_876_249, 9, "118,762.5"),
            (11_876_249, 190, "118,762"),
            (11_876_249, 201, "118,760"),
            (11_520_737_300, 193_000_000, "116,000,000"),
            (4_545, 1, "45.45"),
            (11_520_000, 1, "115,200"),
        ] {
            assert_eq!(
                hundredths_text(rounded(rate, off)),
                text,
                "{rate}, {off} off"
            );
        }
    }
}
