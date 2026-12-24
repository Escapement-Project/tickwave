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
//! With the `measure` setting on, the rate comes from the line (`measure`), whose edges are held
//! until they give one, and then read from the first. It is measured once, from the recording's
//! start: a rate that changes after that isn't followed. A `rate` item over the first bytes of the
//! input, and over the first after each gap, says what they are read at. It also says what they run
//! at where that isn't the rate given, from the falls inside them. Where no rate can be read, no
//! byte is, and the item covers the whole stretch and says why.

use crate::state;
use escapement_tickwave_decode::{
    Bound, Cause, Cut, Decoder, Definition, Element, ElementType, Exchange, Factory, FieldId,
    FieldType, Id, KindDecl, KindId, Label, Observation, Observed, Out, Pause, PortDecl, Reason,
    Request, Restorer, Schema, SeqId, SettingDecl, SettingId, Span, StateError, Status, Tick,
    TickLength, Value, field, grouped, name, seq,
};
use serde::{Deserialize, Serialize};
use std::{ops::RangeInclusive, sync::Arc};

mod measure;

use measure::{EDGES, HELD_AT_MOST, MORE, TRIES};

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
/// Why no rate reads the line: the one given, or any.
pub const TOO_FAST: Reason = Reason(3);
pub const NO_TICK: Reason = Reason(4);
/// Why none is measured.
pub const SHORT: Reason = Reason(5);
pub const NO_FIT: Reason = Reason(6);
pub const TOO_LITTLE: Reason = Reason(7);
pub const NOT_YET: Reason = Reason(8);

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
/// The fewest ticks in a bit a line is read at: in fewer, not even the exact rate is sure to read it.
const TICKS: u64 = 2;
/// The bytes, breaks and glitches a `rate` item covers.
const COVERED: u8 = 32;

pub fn schema() -> Schema {
    // The shorter label fits over a byte where its hex and character do.
    let error = |kind: &'static str, label: &'static str, short: &'static str| {
        KindDecl::new(kind)
            .with_parents(["byte"])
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
                field("parity", FieldType::Name(vec![name("ok"), name("wrong")])).with_short("P"),
                field("stop", FieldType::Name(vec![name("ok"), name("wrong")])),
            ])
            .with_sequences(vec![seq("data", ElementType::Bit)])
            .with_labels(vec![
                (Label::default().field(DATA).text(" '"))
                    .field(CHAR)
                    .text("'"),
                Label::default().field(CHAR),
                Label::default().field(DATA),
            ])
            .with_text(DATA),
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
        "the rate given leaves fewer than 2 ticks a bit, so capture faster",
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
    // The rate, and a byte and its error.
    .with_open_at_most(3)
}

pub fn definition() -> Arc<Definition> {
    Arc::new(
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
            ]),
    )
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
            ticks.min(state::TICK_BOUND as u128) as Tick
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
struct Falls {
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

/// A frame under way: its start bit's fall, and its bits as sampled, the start bit lowest.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Frame {
    start: Tick,
    bits: u16,
    /// How far after its start the line last fell, once its start bit was sampled.
    fall: Option<Tick>,
    /// How many of its bits are sampled: those before the tick the line is read to.
    #[serde(skip)]
    sampled: usize,
}

impl Frame {
    /// Takes its samples before `upto`, the line `high` or low since the last one taken.
    fn sample(&mut self, plan: &Plan, high: bool, upto: Tick) {
        while let Some(at) = plan.samples.get(self.sampled)
            && self.start + at < upto
        {
            self.bits |= u16::from(high) << self.sampled;
            self.sampled += 1;
        }
    }
}

/// Where measuring the line's bit has come to.
#[derive(Clone, Debug, Serialize, Deserialize)]
enum Measuring {
    /// The edges no frame has been read from yet, and the tries made. The line's level is the one
    /// before the first of them.
    Holding {
        #[serde(with = "state::differences")]
        edges: Vec<Tick>,
        tries: u8,
    },
    Measured(Falls),
    /// None is, for the rest of the run.
    GivenUp(Reason),
}

impl Measuring {
    /// The edges it holds.
    fn edges(&self) -> &[Tick] {
        match self {
            Measuring::Holding { edges, .. } => edges,
            _ => &[],
        }
    }
}

/// The `rate` item of the input since its start or the last gap.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum RateItem {
    /// It opens at the next fall.
    Due,
    /// It's open from tick `from`, and covers so many bytes, breaks and glitches, and the falls
    /// inside those bytes that are surely bytes. No falls once a byte whose start is proven has a
    /// framing error: the rate given may misread the others too, with no error to show for it.
    Open {
        from: Tick,
        covers: u8,
        falls: Option<Falls>,
    },
    Closed,
}

/// What the line is framed by.
#[derive(Clone, Debug)]
enum Reading {
    By(Plan),
    /// Nothing yet: its bit is being measured.
    Measuring,
    /// Nothing, for this reason.
    Refused(Reason),
}

/// Where the decoder stands on its line: its state, as it writes it. The settings and the
/// recording's tick are the binding's.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Line {
    /// How far it is read, and whether the input ends there.
    next: Tick,
    ended: bool,
    /// Its level, uninverted, None where it is unknown; since when; and whether an edge there was
    /// seen.
    level: Option<bool>,
    since: Tick,
    seen: bool,
    /// The last frame began at a start bit, and its stop bits held if it has ended.
    proven: bool,
    frame: Option<Frame>,
    /// Whether a break is open from `since`. `breaks` says so of the line as far as it is read.
    #[serde(skip)]
    broken: bool,
    rate: RateItem,
    /// None where the rate is given.
    measuring: Option<Measuring>,
}

impl Line {
    /// Whether the low it is at is a break by `upto`: on past a frame's last sample, and past the end
    /// of the byte it began inside.
    fn breaks(&self, plan: &Plan, upto: Tick) -> bool {
        let ends = |f: Frame| f.start == self.since || f.start + plan.end() <= upto;
        self.level == Some(false)
            && self.since + plan.last_sample() < upto
            && self.frame.is_none_or(ends)
    }
}

#[derive(Clone, Debug)]
pub struct Uart {
    format: Format,
    /// The rate given, in hundredths of a baud; None where it's measured.
    given: Option<u64>,
    /// None where the source doesn't say how long a tick is.
    tick: Option<TickLength>,
    window: Tick,
    /// What the binding and `line.measuring` make of the line.
    reading: Reading,
    line: Line,
}

impl Uart {
    /// Makes runs reading windows of `window` ticks.
    pub fn factory(window: Tick) -> Factory {
        Box::new(move |b, local| Box::new(Self::bound(b, local, window)))
    }

    /// Makes runs of the UART from their state's bytes, reading windows of `window` ticks, with
    /// the settings as bound.
    pub fn restorer(window: Tick) -> Restorer {
        Box::new(move |b, bytes| Ok(Box::new(Self::bound(b, None, window).restored(bytes)?)))
    }

    /// A run from `local` with the settings `b` binds, which the host holds to their ranges.
    fn bound(b: &Bound, local: Option<Tick>, window: Tick) -> Self {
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
        let given = (!b.flag(MEASURE).unwrap_or(false)).then_some(baud);
        Self::new(local, window, b.tick(), given, format)
    }

    fn new(
        local: Option<Tick>,
        window: Tick,
        tick: Option<TickLength>,
        given: Option<u64>,
        format: Format,
    ) -> Self {
        let at = local.unwrap_or(0);
        // Any rate measured from elsewhere could differ from the one the recording's start gives.
        let measuring = match (given, local) {
            (Some(_), _) => None,
            (None, Some(_)) => Some(Measuring::GivenUp(NOT_YET)),
            (None, None) => Some(Measuring::Holding {
                edges: vec![],
                tries: 0,
            }),
        };
        let mut uart = Self {
            format,
            given,
            tick: tick.filter(|t| t.num > 0),
            window: window.max(1),
            reading: Reading::Measuring,
            line: Line {
                next: at,
                ended: false,
                level: None,
                since: at,
                seen: false,
                proven: false,
                frame: None,
                broken: false,
                rate: RateItem::Due,
                measuring,
            },
        };
        uart.reading = uart.read_by();
        // A window's own start is no start of the line's, for an item that says what it's read at.
        if local.is_some() && matches!(uart.reading, Reading::By(_)) {
            uart.line.rate = RateItem::Closed;
        }
        uart
    }

    fn read_by(&self) -> Reading {
        let Some(tick) = self.tick else {
            return Reading::Refused(NO_TICK);
        };
        let bit = match (self.given, &self.line.measuring) {
            (Some(baud), _) => Bit::at(baud, tick),
            (None, Some(Measuring::Measured(falls))) => falls.bit(),
            (None, Some(Measuring::GivenUp(why))) => return Reading::Refused(*why),
            (None, _) => return Reading::Measuring,
        };
        match bit.under(TICKS) {
            true => Reading::Refused(TOO_FAST),
            false => Reading::By(Plan::new(bit, &self.format)),
        }
    }

    /// This run, as made with its settings, holding the state `bytes` spell.
    fn restored(mut self, bytes: &[u8]) -> Result<Self, StateError> {
        let l: Line = state::read(bytes)?;
        let start = l.frame.map(|f| f.start);
        state::ticks([l.next, l.since].into_iter().chain(start))?;
        state::check(l.since <= l.next, "a level from past what it has read")?;
        self.line = l;
        state::check(
            self.measuring_holds(),
            "measuring that isn't what its edges leave",
        )?;
        state::check(
            self.rate_holds(),
            "a rate item that isn't what its bytes leave",
        )?;
        self.reading = self.read_by();
        state::check(self.resumes(), "a frame that isn't what its input leaves")?;
        Ok(self)
    }

    fn measuring_holds(&self) -> bool {
        let l = &self.line;
        match &l.measuring {
            None => self.given.is_some(),
            Some(_) if self.given.is_some() => false,
            Some(Measuring::Holding { edges, tries }) => {
                edges.len() < HELD_AT_MOST
                    && *tries < TRIES
                    && edges.is_sorted()
                    && (edges.first()).is_none_or(|&e| l.level.is_some() && l.since <= e)
                    && edges.last().is_none_or(|&e| e <= l.next)
                    // Where no tick's length is known, nothing is held and the item says so.
                    && (self.tick.is_none() || matches!(l.rate, RateItem::Due))
            }
            Some(Measuring::Measured(falls)) => {
                falls.count > 0
                    && falls.of_frames(EDGES as u32 / 2)
                    && !falls.bit().under(measure::TICKS)
            }
            Some(Measuring::GivenUp(why)) => [SHORT, NO_FIT, TOO_LITTLE, NOT_YET].contains(why),
        }
    }

    fn rate_holds(&self) -> bool {
        let l = &self.line;
        match l.rate {
            RateItem::Due | RateItem::Closed => true,
            RateItem::Open {
                from,
                covers,
                falls,
            } => {
                l.level.is_some()
                    && state::tick(from)
                    && from <= l.next
                    && covers < COVERED
                    && falls.is_none_or(|f| f.of_frames(covers.into()))
            }
        }
    }

    /// Works out what a restored state leaves out. False where its frame isn't one under way.
    fn resumes(&mut self) -> bool {
        let l = &mut self.line;
        let (Reading::By(plan), Some(high)) = (&self.reading, l.level) else {
            return l.frame.is_none();
        };
        l.broken = l.breaks(plan, l.next);
        let Some(f) = &mut l.frame else {
            return true;
        };
        // The samples since the line's last turn follow from its level.
        let bits = f.bits;
        f.sampled = plan.taken(l.since - f.start);
        f.bits &= (1 << f.sampled) - 1;
        f.sample(plan, high, l.next);
        let ended = f.start + plan.end() <= l.next;
        f.start <= l.since
            && f.bits == bits
            && bits & 1 == 0
            && !(l.broken || high && ended)
            && f.fall.is_none_or(|after| {
                after <= l.since - f.start && (1..plan.samples.len()).contains(&plan.taken(after))
            })
    }

    /// Carries the line on at its level to `upto`: takes the samples before there, closes the frame
    /// once it ends or proves none, and opens a break once the line has been low for long enough. A
    /// frame that ends with the line low waits until it's known whether that is a break.
    fn advance(&mut self, upto: Tick, out: &mut Out) {
        let l = &mut self.line;
        let (Reading::By(plan), Some(high)) = (&self.reading, l.level) else {
            return;
        };
        let breaks = l.breaks(plan, upto);
        let opens = breaks && !l.broken;
        l.broken = breaks;
        if let Some(f) = &mut l.frame {
            f.sample(plan, high, upto);
            let f = *f;
            if f.bits & 1 == 1 {
                l.frame = None;
                let (id, end) = (Id::new(GLITCH, f.start), l.since);
                out.open(id, None, f.start);
                out.close(id, end, Status::Complete);
                self.covered(end, out);
            } else if breaks && f.start == l.since {
                l.frame = None;
            } else if breaks || high && f.start + plan.end() <= upto {
                self.byte(f, upto, None, out);
            }
        }
        if opens {
            let since = self.line.since;
            out.open(Id::new(BREAK, since), None, since);
        }
    }

    /// The line turned at `at`, to high where `high`, uninverted. Held while its bit is measured.
    fn edge(&mut self, at: Tick, high: bool, out: &mut Out) {
        if let (Reading::Measuring, Some(Measuring::Holding { edges, .. })) =
            (&self.reading, &mut self.line.measuring)
        {
            edges.push(at);
            if (edges.len().checked_sub(EDGES)).is_some_and(|more| more.is_multiple_of(MORE)) {
                self.measure(at, false, out);
            }
            return;
        }
        self.advance(at, out);
        if high {
            self.rise(at, out);
        } else {
            self.fall(at, out);
        }
        self.line.level = Some(high);
        self.line.since = at;
        self.line.seen = true;
    }

    fn rise(&mut self, at: Tick, out: &mut Out) {
        let l = &mut self.line;
        if !std::mem::take(&mut l.broken) {
            return;
        }
        l.proven = false;
        let id = Id::new(BREAK, l.since);
        let lasted = match l.seen {
            true => Value::Text(crate::clock::duration_scaled(at - l.since, self.tick)),
            false => unknown(UNSEEN),
        };
        out.set(id, LASTED, lasted);
        out.close(id, at, Status::Complete);
        self.covered(at, out);
    }

    fn fall(&mut self, at: Tick, out: &mut Out) {
        let plan = match &self.reading {
            Reading::By(plan) => plan,
            Reading::Refused(why) => return self.open_rate(at, Some(*why), out),
            Reading::Measuring => return,
        };
        let proof = plan.proof;
        if let Some(f) = &mut self.line.frame {
            if f.sampled < plan.samples.len() {
                if f.sampled > 0 {
                    f.fall = Some(at - f.start);
                }
                return;
            }
            let f = *f;
            self.byte(f, at, None, out);
        }
        self.open_rate(at, None, out);
        // Asked only where a frame begins: inside one, a high this long shows that the frame began at
        // a data bit, and proves nothing of the next.
        let l = &mut self.line;
        l.proven |= at - l.since > proof;
        l.frame = Some(Frame {
            start: at,
            bits: 0,
            fall: None,
            sampled: 0,
        });
    }

    /// Opens the `rate` item at `at`, the first fall of a stretch of input: the rate its bytes are
    /// read at, or `why` none are.
    fn open_rate(&mut self, at: Tick, why: Option<Reason>, out: &mut Out) {
        if !matches!(self.line.rate, RateItem::Due) {
            return;
        }
        self.line.rate = RateItem::Open {
            from: at,
            covers: 0,
            falls: Some(Falls::default()),
        };
        let id = Id::new(RATE, at);
        out.open(id, None, at);
        if let Some(why) = why {
            out.set(id, RATE_BAUD, unknown(why));
            out.set(id, RATE_BYTES, Value::Name(0));
            return;
        }
        let (baud, from) = match &self.line.measuring {
            Some(Measuring::Measured(falls)) => {
                let measured = self.tick.map(|t| falls.rate(t));
                (measured.map(|(r, off)| rounded(r, off)), FROM_MEASURED)
            }
            _ => (self.given.map(u128::from), FROM_GIVEN),
        };
        if let Some(baud) = baud {
            out.set(id, RATE_BAUD, Value::Text(baud_text(baud)));
            out.set(id, RATE_FROM, Value::Name(from));
        }
    }

    /// Counts a byte, break or glitch that ended at `end` towards the `rate` item, and closes it
    /// after enough. Open to the stretch's end, it would hold back what the host counts as settled,
    /// which is how far a view says it has decoded. The item of a stretch nothing is decoded in has
    /// none to count, and lasts as long as the stretch.
    fn covered(&mut self, end: Tick, out: &mut Out) {
        if let RateItem::Open { covers, .. } = &mut self.line.rate {
            *covers += 1;
            if *covers == COVERED {
                self.close_rate(end, None, out);
            }
        }
    }

    /// Closes the `rate` item at `end`, saying what its bytes run at where that isn't the rate
    /// given.
    fn close_rate(&mut self, end: Tick, cut: Option<Cut>, out: &mut Out) {
        let RateItem::Open { from, falls, .. } = self.line.rate else {
            return;
        };
        self.line.rate = RateItem::Closed;
        let id = Id::new(RATE, from);
        if let (Some(given), Some(tick), Some(falls)) = (self.given, self.tick, falls)
            && falls.count > 0
        {
            let (rate, off) = falls.rate(tick);
            if rate.abs_diff(given.into()) > off {
                let text = baud_text(rounded(rate, off));
                out.set(id, RATE_RUNS_AT, Value::Text(text));
            }
        }
        out.close_with(id, end, Status::Complete, cut);
    }

    /// Emits frame `f` as the byte it holds, which ends with its last bit, or at `at` where the next
    /// frame starts or `cut` comes before that.
    fn byte(&mut self, f: Frame, at: Tick, cut: Option<Cut>, out: &mut Out) {
        self.line.frame = None;
        let Reading::By(plan) = &self.reading else {
            return;
        };
        let end = at.min(f.start + plan.end());
        let cut = cut.filter(|_| at < f.start + plan.end());
        let Format {
            data, msb_first, ..
        } = self.format;
        // Bits `a..z`, as far as the byte goes.
        let span = |a: usize, z: usize| Span {
            start: (f.start + plan.borders[a]).min(end),
            end: (f.start + plan.borders[z]).min(end),
        };
        let bit = |k: usize| f.bits >> k & 1 == 1;
        let sampled = f.sampled;
        let id = Id::new(BYTE, f.start);
        out.open(id, None, f.start);
        let start = match self.line.proven {
            true => Value::Phase,
            false => unknown(DOUBTFUL),
        };
        out.part(id, START, start, span(0, 1), None);

        let raw = self.format.raw(f.bits);
        let after = 1 + data;
        if sampled < after {
            out.part(id, DATA, unknown(UNSAMPLED), span(1, after), None);
        } else {
            let value = match msb_first {
                true => raw.reverse_bits() >> (16 - data),
                false => raw,
            };
            let [byte, ninth] = value.to_le_bytes();
            let word = Value::Word {
                value: byte.into(),
                bits: 8,
            };
            out.part(id, DATA, word, span(1, after), None);
            if value < 0x80 {
                out.set(id, CHAR, Value::Text(character(byte)));
            }
            if data == 9 {
                out.set(id, NINTH, Value::Bool(ninth == 1));
            }
        }
        // Nine data bits at the most.
        let mut bits = [Element::new(0, Observation::Wire(0), span(0, 0)); 9];
        let bits = &mut bits[..sampled.min(after).saturating_sub(1)];
        for (e, k) in bits.iter_mut().zip(1..) {
            let at = Observation::Wire(f.start + plan.samples[k]);
            *e = Element::new(u8::from(bit(k)), at, span(k, k + 1));
        }
        out.extend(id, BITS, 0, bits);

        let parity = self.format.parity.map(|p| bit(after) == p.of(raw));
        let wrong = parity == Some(false) && sampled > after;
        if parity.is_some() {
            let value = match sampled > after {
                true => Value::Name(if wrong { PARITY_BAD } else { PARITY_OK }),
                false => unknown(UNSAMPLED),
            };
            out.part(id, PARITY, value, span(after, after + 1), None);
        }
        let stop_at = 1 + self.format.held();
        let whole = sampled == plan.samples.len();
        let low = (stop_at..sampled).any(|k| !bit(k));
        let stop = match (low, whole) {
            (true, _) => Value::Name(STOP_BAD),
            (false, true) => Value::Name(STOP_OK),
            (false, false) => unknown(UNSAMPLED),
        };
        out.part(id, STOP, stop, span(stop_at, plan.samples.len()), None);

        let error = match (low, wrong) {
            // The break it ends in stands for it.
            (true, _) if self.line.broken => None,
            (true, _) => Some(FRAMING),
            (false, true) => Some(PARITY_WRONG),
            (false, false) => None,
        };
        if let Some(kind) = error {
            let error = Id::new(kind, f.start);
            out.open(error, Some(id), f.start);
            out.close_with(error, end, Status::Complete, cut);
        }
        if let RateItem::Open { falls, .. } = &mut self.line.rate
            && error == Some(FRAMING)
            && self.line.proven
        {
            *falls = None;
        }
        let status = match cut {
            Some(Cut::Gap) if !whole => Status::Incomplete(GAP_CUT),
            Some(_) if !whole => Status::Incomplete(END_CUT),
            _ => Status::Complete,
        };
        out.close_with(id, end, status, cut);
        // A frame that began on a data bit may hold an idle, and its falls lie anywhere after one.
        if let RateItem::Open {
            falls: Some(falls), ..
        } = &mut self.line.rate
            && let Some(after) = f.fall
            && self.line.proven
            && whole
            && !low
            && !wrong
        {
            falls.add(after, plan.taken(after));
        }
        self.line.proven &= !low;
        if cut.is_none() {
            self.covered(end, out);
        }
    }

    /// Measures the bit by the latest edges held, the line keeping its level until `upto`, and reads
    /// them all by it. Where that finds none, and the input `stops` there or it was the last try,
    /// lets them go and says why they aren't read.
    fn measure(&mut self, upto: Tick, stops: bool, out: &mut Out) {
        let l = &mut self.line;
        let Some(Measuring::Holding { edges, tries }) = &mut l.measuring else {
            return;
        };
        // The first fall held, as every second edge from there on is.
        let first = usize::from(l.level == Some(false));
        let found = if edges.len() < measure::FEWEST {
            Err(TOO_LITTLE)
        } else {
            *tries += 1;
            let latest = edges.len().saturating_sub(EDGES);
            let fall = latest + (latest + first) % 2;
            measure::measure(edges.get(fall..).unwrap_or_default(), upto, &self.format)
        };
        let last = *tries == TRIES;
        if found.is_err() && !stops && !last {
            return;
        }
        let few = edges.len() < EDGES;
        let held = std::mem::take(edges);
        let why = match found {
            Ok(falls) => {
                l.measuring = Some(Measuring::Measured(falls));
                self.reading = self.read_by();
                for at in held {
                    self.edge(at, self.line.level == Some(false), out);
                }
                return;
            }
            Err(NO_FIT) if few => TOO_LITTLE,
            Err(why) => why,
        };
        if let Some(&fall) = held.get(first) {
            self.open_rate(fall, Some(why), out);
        }
        if last {
            self.line.measuring = Some(Measuring::GivenUp(why));
            self.reading = Reading::Refused(why);
        }
    }

    /// Closes what is open at `at`, where `cut` ends the input.
    fn cut(&mut self, at: Tick, cut: Cut, out: &mut Out) {
        self.measure(at, true, out);
        self.advance(at, out);
        if let Some(f) = self.line.frame {
            self.byte(f, at, Some(cut), out);
        }
        if std::mem::take(&mut self.line.broken) {
            out.cut(Id::new(BREAK, self.line.since), at, Status::Complete, cut);
        }
        self.close_rate(at, Some(cut), out);
    }

    /// The line is unknown from `at`.
    fn lose(&mut self, at: Tick, out: &mut Out) {
        if self.line.level.is_some() {
            self.cut(at, Cut::Gap, out);
            self.line.level = None;
            self.line.since = at;
        }
        self.line.rate = RateItem::Due;
    }

    /// The line is known from `at`, where no edge was seen: high where `high`, uninverted.
    fn know(&mut self, at: Tick, high: bool, ex: &mut Exchange<'_>) {
        let l = &mut self.line;
        if l.level.is_none() {
            if l.since < at {
                ex.lost(l.since, at);
            }
            (l.level, l.since, l.seen, l.proven) = (Some(high), at, false, false);
        }
    }

    /// Where its next item may start: where a gap did, at the frame under way's start, at the fall
    /// of a low that may yet be a break, or at the first edge held to measure.
    fn frontier(&self, upto: Tick) -> Tick {
        let l = &self.line;
        let read = !matches!(self.reading, Reading::Refused(_));
        let held = (l.measuring.as_ref()).and_then(|m| m.edges().first().copied());
        let from = match (l.level, l.frame) {
            (None, _) => Some(l.since),
            (_, Some(f)) => Some(f.start),
            (Some(false), _) if read && !l.broken => Some(l.since),
            _ => held,
        };
        from.unwrap_or(upto).min(upto)
    }
}

const fn unknown(reason: Reason) -> Value {
    Value::Unknown {
        reason,
        needs: None,
    }
}

/// `b`, of ASCII, as a label writes it: a control character by its escape.
fn character(b: u8) -> String {
    match b {
        b'\n' => "\\n".to_owned(),
        b'\r' => "\\r".to_owned(),
        b'\t' => "\\t".to_owned(),
        0x20..=0x7E => char::from(b).to_string(),
        _ => format!("\\x{b:02x}"),
    }
}

impl Decoder for Uart {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
        if self.line.ended {
            let end = self.line.next;
            self.cut(end, Cut::RecordingEnd, &mut ex.out);
            if self.line.level.is_none() && self.line.since < end {
                ex.lost(self.line.since, end);
            }
            ex.finish(end);
            return Pause::Finished;
        }
        let inverted = self.format.inverted;
        if let Some(w) = ex.reply() {
            for e in &w.events {
                match *e {
                    Observed::Edge {
                        at,
                        port: LINE,
                        level,
                    } if self.line.level.is_some() => self.edge(at, level ^ inverted, &mut ex.out),
                    Observed::Start {
                        port: LINE,
                        level: Some(level),
                    } => self.know(w.from, level ^ inverted, ex),
                    Observed::Known {
                        at,
                        port: LINE,
                        level,
                    } => self.know(at, level ^ inverted, ex),
                    Observed::Start {
                        port: LINE,
                        level: None,
                    } => self.lose(w.from, &mut ex.out),
                    Observed::Unknown { at, port: LINE } if w.end != Some(at) => {
                        self.lose(at, &mut ex.out);
                    }
                    _ => {}
                }
            }
            self.line.next = w.end.unwrap_or(w.upto);
            self.advance(self.line.next, &mut ex.out);
            ex.frontier(self.frontier(w.upto));
            if w.end.is_some() {
                self.line.ended = true;
                return Pause::Work;
            }
        }
        ex.request(Request::Window {
            from: self.line.next,
            upto: self.line.next.saturating_add(self.window),
        });
        Pause::Input
    }

    fn save(&self) -> Option<Box<dyn Decoder>> {
        Some(Box::new(self.clone()))
    }

    fn write_state(&self, out: &mut Vec<u8>) -> bool {
        state::write(&self.line, out)
    }

    fn heap_bytes(&self) -> usize {
        let plan = match &self.reading {
            Reading::By(p) => p.samples.capacity() + p.borders.capacity(),
            _ => 0,
        };
        let edges = match &self.line.measuring {
            Some(Measuring::Holding { edges, .. }) => edges.capacity(),
            _ => 0,
        };
        crate::held::<Tick>(plan + edges)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const N81: Format = Format {
        data: 8,
        parity: None,
        stop: 0,
        msb_first: false,
        inverted: false,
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
        assert!(p.borders.iter().chain(&p.samples).all(|&t| state::tick(t)));
        let shortest = TickLength {
            num: u64::MAX,
            den: 1,
        };
        let p = Plan::new(Bit::at(*BAUDS.end() as u64, shortest), &f);
        assert_eq!((p.last_sample(), p.end()), (0, 0));
    }

    /// 8N1 at 10 ticks a bit, idle since tick 100 and read to 1000.
    fn idle() -> Line {
        Line {
            next: 1000,
            ended: false,
            level: Some(true),
            since: 100,
            seen: true,
            proven: true,
            frame: None,
            broken: false,
            rate: RateItem::Closed,
            measuring: None,
        }
    }

    fn restored(l: &Line, given: Option<u64>) -> Result<Uart, StateError> {
        let mut bytes = vec![];
        assert!(state::write(l, &mut bytes));
        let tick = TickLength {
            num: 1,
            den: 1_000_000_000,
        };
        Uart::new(None, 64, Some(tick), given, N81).restored(&bytes)
    }

    /// `l` restored at 100 Mbaud, or where it is measured.
    fn holds(l: &Line) -> Result<Uart, StateError> {
        restored(l, l.measuring.is_none().then_some(10_000_000_000))
    }

    /// Each of `lines` is refused, `why` saying of what.
    fn refused(why: &str, lines: impl IntoIterator<Item = Line>) {
        for l in lines {
            match holds(&l) {
                Ok(_) => panic!("restored, not {why}: {l:?}"),
                Err(e) => assert!(e.to_string().contains(why), "{e}, not {why}: {l:?}"),
            }
        }
    }

    /// A frame from `start`, its bits as sampled by tick 1000, on a line `high` or low since `since`.
    fn framed(start: Tick, high: bool, since: Tick, bits: u16) -> Line {
        Line {
            level: Some(high),
            since,
            frame: Some(Frame {
                start,
                bits,
                fall: None,
                sampled: 0,
            }),
            ..idle()
        }
    }

    /// A frame is sampled 5 ticks after its start and every 10 from there to 95, and ends at 100. A
    /// low is a break where it goes on for more than 95.
    #[test]
    fn a_frame_in_a_state_is_one_its_input_leaves_under_way() {
        let ones = 0b11_1111_1110;
        for l in [
            framed(970, true, 980, 0b110),
            Line {
                next: 990,
                ended: true,
                ..framed(970, true, 980, 0b10)
            },
            framed(903, true, 910, ones),
            framed(903, false, 940, 0b1110),
            // Past its end, on a low that may be a break.
            framed(890, false, 930, 0b1110),
            framed(890, false, 905, 0),
        ] {
            holds(&l).unwrap();
        }
        refused(
            "a frame",
            [
                // Bits other than those sampled: one missing, one too many, and the start bit high.
                framed(970, true, 980, 0b10),
                framed(970, true, 980, 0b1110),
                framed(970, true, 980, 0b111),
                framed(890, false, 930, 0b10_0000_1110),
                // From after the line's last turn, and on one that isn't known.
                framed(970, false, 960, 0),
                Line {
                    level: None,
                    ..framed(970, true, 980, 0b110)
                },
                // Ended, and a break: from inside it and from its start.
                framed(900, true, 910, ones),
                framed(890, true, 987, 0b1110),
                framed(890, false, 904, 0),
                framed(903, false, 903, 0),
            ],
        );
        let fall = |start, since, bits, after| {
            let mut l = framed(start, false, since, bits);
            l.frame = l.frame.map(|f| Frame {
                fall: Some(after),
                ..f
            });
            l
        };
        holds(&fall(970, 992, 0b010, 22)).unwrap();
        // After the last turn, before the first sample, and after the last.
        let outside = [
            fall(970, 992, 0b010, 23),
            fall(970, 992, 0b010, 5),
            fall(903, 999, ones, 96),
        ];
        refused("a frame", outside);
    }

    /// Twelve bits over 120 ticks, at 10 ticks a bit.
    const FALLS: Falls = Falls {
        ticks: 120,
        bits: 12,
        count: 3,
    };

    #[test]
    fn a_rate_item_in_a_state_is_held_to_the_bytes_it_covers() {
        let open = |from, covers, falls| Line {
            rate: RateItem::Open {
                from,
                covers,
                falls,
            },
            ..idle()
        };
        let falls = |falls| open(200, 31, Some(falls));
        for l in [open(200, 0, None), falls(Falls::default()), falls(FALLS)] {
            holds(&l).unwrap();
        }
        refused(
            "a rate item",
            [
                open(200, 32, None),
                open(200, 32, Some(FALLS)),
                open(200, 2, Some(FALLS)),
                open(200, 3, Some(Falls { bits: 37, ..FALLS })),
                open(200, 3, Some(Falls { bits: 2, ..FALLS })),
                open(1001, 3, Some(FALLS)),
                Line {
                    level: None,
                    ..open(200, 3, Some(FALLS))
                },
            ],
        );
    }

    #[test]
    fn a_state_of_a_line_being_measured_is_held_to_the_edges_it_takes() {
        let with = |measuring| Line {
            rate: RateItem::Due,
            measuring: Some(measuring),
            ..idle()
        };
        let holding = |edges: Vec<Tick>, tries| with(Measuring::Holding { edges, tries });
        let ones = |n| (0..n as Tick).map(|k| 100 + k / 2).collect::<Vec<_>>();
        for l in [
            holding(vec![], 0),
            holding(vec![100, 1000], 15),
            holding(ones(1631), 15),
            with(Measuring::Measured(FALLS)),
            with(Measuring::GivenUp(NO_FIT)),
        ] {
            holds(&l).unwrap();
        }
        let short = Falls { ticks: 47, ..FALLS };
        let many = Falls {
            ticks: 9700,
            bits: 970,
            count: 97,
        };
        refused(
            "measuring",
            [
                holding(ones(1632), 15),
                holding(vec![], 16),
                holding(vec![99], 0),
                holding(vec![1001], 0),
                holding(vec![300, 200], 0),
                Line {
                    level: None,
                    ..holding(vec![200], 0)
                },
                Line {
                    rate: RateItem::Closed,
                    ..holding(vec![200], 0)
                },
                with(Measuring::Measured(Falls::default())),
                with(Measuring::Measured(short)),
                with(Measuring::Measured(many)),
                with(Measuring::GivenUp(DOUBTFUL)),
            ],
        );
        let unread = Line {
            frame: framed(970, false, 970, 0).frame,
            ..holding(vec![], 0)
        };
        refused("a frame", [unread]);
        // A state of a rate given, restored where it is measured, and the other way round.
        for (given, l) in [(None, idle()), (Some(11_520_000), holding(vec![], 0))] {
            let why = restored(&l, given).err().map(|e| e.to_string());
            assert!(why.is_some_and(|w| w.contains("measuring")), "{l:?}");
        }
    }

    #[test]
    fn a_state_holds_no_tick_past_its_bound_or_what_it_has_read() {
        let next = |next| Line { next, ..idle() };
        refused("a tick past its bound", [next((1 << 60) + 1)]);
        refused("a level from past what it has read", [next(99)]);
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
            assert_eq!(baud_text(rounded(rate, off)), text, "{rate}, {off} off");
        }
    }
}
