//! CAN on one line, as a transceiver gives it to a controller: classic frames and CAN FD's, each
//! with its identifier, length, data, CRC and acknowledge as fields, its bits as elements and its
//! data as bytes; and an item for each fault, error flag and overload flag.
//!
//! It follows ISO 11898-1. The line is recessive (1) where it idles, high unless `inverted` is set,
//! and dominant (0) wins where nodes send both. A frame begins at a fall to dominant once the bus
//! has idled, and what each of its bits is shows only from those before it: whether the identifier
//! goes on, which of the two formats it is, how long its data and its CRC are.
//!
//! **Timing.** A bit is an exact fraction of the recording's ticks to 2^-16 of one, from the rates
//! given, and is sampled at its sample point. As a receiver does, the decoder moves its bits onto
//! each fall to dominant, one between two samples, by the part of a bit after the sample point at
//! most: the furthest a controller with that sample point may. In CAN FD, a frame whose BRS bit is
//! recessive runs at the data rate from that bit's sample point to the CRC delimiter's. At the first
//! fall after either, and at the one from FDF to the bit after it, the bits move the whole way. So
//! the sample point given needn't be quite the bus's own.
//!
//! **Stuffing.** After five bits at one level the sender adds one at the other. A CAN FD frame's CRC
//! has one at fixed places instead: before its first bit, and after every fourth.
//!
//! **What follows a fault.** Six bits in a row at one level, or a bit that isn't the level its place
//! fixes, ends the frame there. The error flag after it is an item of its own, and the next frame
//! begins only after the bus has idled for long enough that no frame, delimiter or intermission can
//! hold it.
//!
//! **Where input begins.** The first fall may be any bit's, or an error flag's. It's surely a
//! frame's start where the line was recessive before it for over 9½ bits. A frame that begins at any
//! other fall, after a gap, an error or the recording's start, is given only where it holds all
//! through, its CRC and its end included, and otherwise nothing is said of it.
//!
//! **What this rests on.** The standard alone. No capture of a real bus has been read, and the tests'
//! wires come of the same reading of it.

use escapement_tickwave_decode::{
    Bound, Cause, Cut, CutBy, Definition, Element, ElementType, Factory, FieldDecl, FieldId,
    FieldType, KindDecl, KindId, Label, Measure, Notation, Out, PortDecl, Reason, Refusal, Role,
    Schema, SeqId, SettingDecl, SettingId, Span, Status, Stop, Tick, TickLength, Val, Wire,
    WireDecoder, field, name, seq,
};
use serde::{Deserialize, Serialize};
use std::{fmt::Write, ops::RangeInclusive};

pub const LINE: u8 = 0;

pub const FRAME: KindId = KindId(0);
/// One byte of a frame's data.
pub const BYTE: KindId = KindId(1);
/// What is wrong with a frame, over the bits that show it.
pub const FAULT: KindId = KindId(2);
/// The dominant bits a node sends once it finds a fault, with those of the nodes that find it so.
pub const ERROR_FLAG: KindId = KindId(3);
/// Those that ask for a pause between two frames.
pub const OVERLOAD: KindId = KindId(4);

/// `FRAME`'s fields. A frame has one of the identifiers.
pub const BASE_ID: FieldId = FieldId(0);
pub const EXTENDED_ID: FieldId = FieldId(1);
pub const FORMAT: FieldId = FieldId(2);
/// Whether an FD frame's data runs at the data rate, and whether its sender is error passive.
pub const BIT_RATE_SWITCH: FieldId = FieldId(3);
pub const ERROR_PASSIVE: FieldId = FieldId(4);
/// The length code. An FD frame's codes over 8 stand for 12 to 64 bytes.
pub const DLC: FieldId = FieldId(5);
/// The data bytes the frame carries: none in a remote frame, whatever its length code.
pub const LENGTH: FieldId = FieldId(6);
pub const DATA: FieldId = FieldId(7);
pub const CRC: FieldId = FieldId(8);
pub const CRC_CHECK: FieldId = FieldId(9);
pub const ACK: FieldId = FieldId(10);
/// The bits that carry no value of their own: the first; those from the identifier to the length
/// code, but for an FD frame's switch and error state; an FD frame's stuff count; and the bit after
/// the CRC. A view paints who drives them.
pub const START: FieldId = FieldId(11);
pub const CONTROL: FieldId = FieldId(12);
pub const COUNT: FieldId = FieldId(13);
pub const DELIMITER: FieldId = FieldId(14);
/// `BYTE`'s fields.
pub const VALUE: FieldId = FieldId(0);
/// `FAULT`'s fields.
pub const WHAT: FieldId = FieldId(0);

/// `FRAME`'s bits, by `BIT_NAMES`.
pub const BITS: SeqId = SeqId(0);
const BIT_NAMES: [&str; 4] = ["0", "1", "stuffed 0", "stuffed 1"];

/// `FORMAT`'s names.
pub const CLASSIC: u16 = 0;
pub const REMOTE: u16 = 1;
pub const FD: u16 = 2;
/// `CRC_CHECK`'s names.
pub const CRC_OK: u16 = 0;
pub const CRC_WRONG: u16 = 1;
/// `ACK`'s names.
pub const ACKED: u16 = 0;
pub const NOT_ACKED: u16 = 1;
/// `WHAT`'s names.
pub const STUFF: u16 = 0;
pub const FORM: u16 = 1;
pub const BAD_CRC: u16 = 2;
pub const NO_ACK: u16 = 3;
pub const LATER_FORMAT: u16 = 4;

/// Why a field is unknown.
pub const UNSAMPLED: Reason = Reason(0);

pub const GAP_CUT: Cause = Cause(0);
pub const END_CUT: Cause = Cause(1);
pub const STUFF_CAUSE: Cause = Cause(2);
pub const FORM_CAUSE: Cause = Cause(3);
pub const FORMAT_CAUSE: Cause = Cause(4);

/// Who drives the line: a frame's sender, and the nodes that receive it, in its ACK slot.
pub const SENDER: Role = Role(0);
pub const RECEIVERS: Role = Role(1);

pub const BITRATE: SettingId = SettingId(0);
pub const DATA_BITRATE: SettingId = SettingId(1);
pub const SAMPLE_POINT: SettingId = SettingId(2);
pub const DATA_SAMPLE_POINT: SettingId = SettingId(3);
pub const INVERTED: SettingId = SettingId(4);

const RATES: RangeInclusive<i64> = 1_000..=20_000_000;
/// The sample points it takes and their default, in tenths of a percent.
const POINTS: RangeInclusive<i64> = 500..=900;
const POINT: i64 = 750;

/// The CRCs' polynomials, without their highest power: a classic frame's, and those of a CAN FD
/// frame of up to 16 bytes and of more.
const CRC_15: u32 = 0x4599;
const CRC_17: u32 = 0x1_685B;
const CRC_21: u32 = 0x10_2899;

/// A place on the line, in 2^-16 ticks after a frame's start.
type Place = i64;
const PLACES: u32 = 16;
/// A bit's length that can be read, in ticks. A shorter one leaves under a tick after its sample
/// point to resynchronise by; with a longer one a frame's places could go out of range.
const TICKS: RangeInclusive<i128> = 4..=1 << 30;

pub fn schema() -> Schema {
    let hex = |name, bits| field(name, FieldType::Word { bits });
    let id = |id| Label::default().field(id);
    let names = |names: &[&'static str]| FieldType::Name(names.iter().map(|n| name(n)).collect());
    let labels = |ids: [FieldId; 2]| {
        let data = ids.map(|i| id(i).text(" [").field(LENGTH).text("] ").field(DATA));
        let short = ids.map(|i| id(i).text(" ").field(FORMAT));
        data.into_iter().chain(short).chain(ids.map(id)).collect()
    };
    Schema::new(vec![
        KindDecl::new("frame")
            .with_fields(vec![
                hex("id", 11),
                hex("extended id", 29).with_short("id"),
                field("format", names(&["data", "remote", "FD"])),
                field("bit rate switch", FieldType::Bool).with_short("BRS"),
                field("error passive", FieldType::Bool).with_short("ESI"),
                hex("length code", 4)
                    .with_short("DLC")
                    .in_notation(Notation::Decimal),
                hex("length", 7).in_notation(Notation::Decimal),
                field("data", FieldType::Text { max: 3 * 64 }),
                hex("crc", 21).with_short("CRC"),
                field("crc check", names(&["ok", "wrong"])),
                field("ack", names(&["ok", "none"])).with_short("ACK"),
                field("start", FieldType::Phase),
                field("control", FieldType::Phase).with_short("ctl"),
                field("stuff count", FieldType::Phase).with_short("cnt"),
                field("delimiter", FieldType::Phase),
            ])
            .with_sequences(vec![seq(
                "bits",
                ElementType::Name(BIT_NAMES.map(name).to_vec()),
            )])
            .with_measure(Measure::Duration, "RX")
            .with_labels(labels([BASE_ID, EXTENDED_ID])),
        KindDecl::new("byte")
            .with_parents(["frame"])
            .with_row(1)
            .with_fields(vec![hex("value", 8)])
            .with_labels(vec![Label::default().field(VALUE)])
            .with_text(VALUE),
        KindDecl::error("fault")
            .with_parents(["frame"])
            .with_read_as("frame")
            .with_row(2)
            .with_fields(vec![FieldDecl::new(
                "what",
                names(&[
                    "stuff error",
                    "form error",
                    "CRC wrong",
                    "no acknowledge",
                    "a later format than CAN FD",
                ]),
            )])
            .with_labels(vec![Label::default().field(WHAT)]),
        KindDecl::new("error-flag")
            .with_row(3)
            .with_labels(vec![Label::default().text("Error flag")]),
        KindDecl::new("overload")
            .with_row(3)
            .with_labels(vec![Label::default().text("Overload flag")]),
    ])
    .with_roles(["sender", "receivers"])
    .with_reasons(["the frame ends before its last bit is sampled"])
    .with_causes([
        "a recording gap interrupts it",
        "the recording ends before it does",
        "six bits in a row are at one level, where the sixth should be at the other",
        "a bit whose level is fixed is at the other",
        "the bit after FDF is recessive, which only a later format than CAN FD sends",
    ])
    .with_rows(["frames", "data", "faults", "flags"])
}

pub fn factory() -> Factory {
    Factory::frames::<Can>()
}

/// One of the two rates a frame runs at.
#[derive(Clone, Copy, Debug)]
struct Timing {
    bit: Place,
    /// How far into a bit it's sampled.
    sample: Place,
}

impl Timing {
    fn new(rate: i64, point: i64, tick: TickLength) -> Option<Self> {
        // 1 / rate s over num / den s.
        let ticks = i128::from(tick.den) << PLACES;
        let bit = ticks / (i128::from(rate) * i128::from(tick.num));
        let least = *TICKS.start() << PLACES;
        (least..=*TICKS.end() << PLACES)
            .contains(&bit)
            .then_some(Self {
                bit: bit as Place,
                sample: (bit * i128::from(point) / 1000) as Place,
            })
    }

    /// The part after the sample point, which is as far as a fall moves the bits.
    fn after(&self) -> Place {
        self.bit - self.sample
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Is {
    /// A bit the frame's fields hold.
    Held,
    /// One added after five at one level.
    Stuffed,
    /// One a CAN FD frame's CRC has at its fixed place.
    Fixed,
}

/// A bit as sampled.
#[derive(Clone, Copy, Debug)]
struct Bit {
    start: Tick,
    at: Tick,
    one: bool,
    is: Is,
}

/// Bits of a frame, by their index: from one up to another.
type Range = std::ops::Range<usize>;

/// A frame as far as it was read. A part the read didn't come to the end of is None.
#[derive(Clone, Debug, Default)]
pub struct Reading {
    start: Tick,
    end: Tick,
    bits: Vec<Bit>,
    id: Option<Range>,
    extended: bool,
    fd: bool,
    remote: Option<Range>,
    switch: Option<usize>,
    passive: Option<usize>,
    dlc: Option<Range>,
    data: Vec<Range>,
    data_whole: bool,
    /// The stuff count before a CAN FD frame's CRC, and the CRC.
    count: Option<Range>,
    crc: Option<Range>,
    crc_ok: bool,
    ack: Option<Range>,
    acked: bool,
    fault: Option<(Fault, Range)>,
    /// The flag after it, whether it's an overload flag, and what cut it off.
    flag: Option<(Span, bool, Option<CutBy>)>,
    cut: Option<CutBy>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    Stuff,
    Form,
    LaterFormat,
}

/// Why a frame's read ends early.
enum Halt {
    Stop(Stop),
    /// Over so many of its last bits. None where it's an overload flag that ends it, whole.
    Fault(Option<Fault>, usize),
}

impl From<Stop> for Halt {
    fn from(stop: Stop) -> Self {
        Halt::Stop(stop)
    }
}

/// What a read of the line gives.
#[derive(Debug)]
pub enum Frame {
    Can(Box<Reading>),
    /// A dominant stretch too soon after a frame for another to begin.
    Overload(Span, Option<CutBy>),
    /// A fall that no frame is known to begin at.
    Other,
}

/// What the line so far leaves for the next frame.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Bus {
    /// The last read was a frame that ended as it should.
    after_frame: bool,
}

/// CAN on one line, with its settings.
pub struct Can {
    /// The line's level where it's recessive.
    recessive: bool,
    timing: [Timing; 2],
}

impl WireDecoder for Can {
    type State = Bus;
    type Frame<'a> = Frame;

    fn definition() -> Definition {
        let rate = |key, default| SettingDecl::int(key, RATES, default).notation(Notation::Grouped);
        let point = |key| SettingDecl::decimal(key, 1, POINTS, POINT);
        Definition::new("can", 1, schema())
            .with_versions(1, 1)
            .with_ports([PortDecl::new("RX")
                .shared()
                .about("The bus as a transceiver gives it to its controller, on its RXD pin.")])
            .with_settings(vec![
                rate("bitrate", 500_000)
                    .label("Bit rate")
                    .about("The bits the bus carries a second, or in CAN FD its nominal rate."),
                rate("data_bitrate", 2_000_000).label("CAN FD data rate").about(
                    "The bits a second in the data of a CAN FD frame that switches its rate.",
                ),
                point("sample_point").label("Sample point, %").about(
                    "How far into a bit the bus's nodes sample it, in percent.",
                ),
                point("data_sample_point").label("CAN FD data sample point, %").about(
                    "How far into a bit the bus's nodes sample it at the data rate, in percent.",
                ),
                SettingDecl::flag("inverted", false).label("Inverted line").about(
                    "Whether the line is low where the bus idles, as CANH alone is.",
                ),
            ])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        let tick = b.tick().filter(|t| t.num > 0);
        let tick = tick.ok_or("the recording doesn't say how long a tick is")?;
        let timing = |rate, point| -> Result<Timing, Refusal> {
            let timing = Timing::new(b.int(rate)?, b.decimal(point)?, tick);
            Ok(timing.ok_or("a rate given leaves fewer than 4 ticks a bit, so capture faster")?)
        };
        Ok(Self {
            recessive: !b.flag(INVERTED)?,
            timing: [
                timing(BITRATE, SAMPLE_POINT)?,
                timing(DATA_BITRATE, DATA_SAMPLE_POINT)?,
            ],
        })
    }

    fn start(&self, _: Option<Tick>) -> Bus {
        Bus::default()
    }

    fn read(&self, bus: &Bus, wire: &mut Wire<'_>) -> Result<Frame, Stop> {
        let start = wire.turn(LINE, !self.recessive)?.at;
        let timing = &self.timing;
        let idle = (start - wire.held_from(LINE)) << PLACES;
        // In half bits: a frame's end and the least pause after it take 10 bits, and its end and the
        // latest place for an overload flag 9.
        if 2 * idle > 19 * timing[0].bit {
            return self.frame(timing, start, wire).map(Frame::Can);
        }
        if bus.after_frame {
            let (end, cut) = self.flag_end(wire)?;
            return Ok(Frame::Overload(Span { start, end }, cut));
        }
        let mut ahead = wire.clone();
        match self.frame(timing, start, &mut ahead) {
            Err(stop) if stop.cut().is_none() => Err(stop),
            Ok(r) if r.holds() => {
                *wire = ahead;
                Ok(Frame::Can(r))
            }
            _ => Ok(Frame::Other),
        }
    }

    fn take(&self, bus: &mut Bus, frame: Frame, out: &mut Out<'_>) {
        bus.after_frame = false;
        match frame {
            Frame::Can(r) => {
                bus.after_frame = r.fault.is_none() && r.flag.is_none();
                r.emit(out);
            }
            Frame::Overload(at, cut) => {
                out.item(OVERLOAD, at.start)
                    .end(at.end, Status::Complete, cut);
            }
            Frame::Other => {}
        }
    }

    fn cut(&self, bus: &mut Bus, _: Cut, _: &mut Out<'_>) {
        bus.after_frame = false;
    }
}

impl Can {
    /// The frame that begins at `start`, whose fall was just passed.
    fn frame(
        &self,
        timing: &[Timing; 2],
        start: Tick,
        wire: &mut Wire<'_>,
    ) -> Result<Box<Reading>, Stop> {
        let mut bits = Bits {
            wire,
            recessive: self.recessive,
            timing,
            now: timing[0],
            next: 0,
            whole: false,
            run: 0,
            read: Box::new(Reading {
                start,
                ..Reading::default()
            }),
        };
        let halt = bits.frame();
        let (next, mut r) = (start + (bits.next >> PLACES), bits.read);
        let sampled = r.bits.last().map_or(start, |b| b.at);
        r.end = next;
        let stop = match halt {
            // It ends where its last bit does, or at a fall that comes sooner.
            Ok(()) => match wire.change_before(LINE, next) {
                Ok(change) => {
                    r.end = change.map_or(next, |e| e.at);
                    return Ok(r);
                }
                Err(stop) => stop,
            },
            Err(Halt::Stop(stop)) => {
                r.end = Tick::MAX;
                stop
            }
            Err(Halt::Fault(fault, over)) => {
                let n = r.bits.len();
                r.fault = fault.map(|f| (f, n - over..n));
                // A node that finds it sends its flag from the next bit on, or this is one.
                let mut fell = None;
                if wire.high(LINE) == self.recessive {
                    let upto = sampled + ((2 * timing[0].bit) >> PLACES);
                    match wire.change_before(LINE, upto) {
                        Ok(None) => return Ok(r),
                        Ok(Some(_)) => fell = Some(wire.next()?.at),
                        Err(stop) => return r.cut_off(stop),
                    }
                }
                let start = wire.since(LINE);
                let (end, cut) = self.flag_end(wire)?;
                r.end = r.end.min(fell.unwrap_or(end));
                r.flag = Some((Span { start, end }, fault.is_none(), cut));
                return Ok(r);
            }
        };
        r.cut_off(stop)
    }

    /// Where the dominant stretch the line is in ends.
    fn flag_end(&self, wire: &mut Wire<'_>) -> Result<(Tick, Option<CutBy>), Stop> {
        match wire.turn(LINE, self.recessive) {
            Ok(e) => Ok((e.at, None)),
            Err(stop) => {
                let cut = stop.cut().ok_or(stop)?;
                Ok((cut.at, Some(cut.by)))
            }
        }
    }
}

/// A frame's bits off the line, each at its place.
struct Bits<'w, 'a> {
    wire: &'w mut Wire<'a>,
    recessive: bool,
    timing: &'w [Timing; 2],
    now: Timing,
    /// Where the next bit starts.
    next: Place,
    /// The next fall moves the bits the whole way.
    whole: bool,
    /// The bits at one level up to here.
    run: u8,
    read: Box<Reading>,
}

impl Bits<'_, '_> {
    fn last(&self) -> bool {
        self.read.bits.last().is_none_or(|b| b.one)
    }

    /// The next bit, whatever it is.
    fn sample(&mut self, is: Is) -> Result<bool, Stop> {
        let from = self.read.start;
        // Only a fall after a recessive sample moves the bits, and one between two samples.
        let mut moves = self.last() && !self.read.bits.is_empty();
        loop {
            let at = from + ((self.next + self.now.sample) >> PLACES);
            let Some(e) = self.wire.change_before(LINE, at + 1)? else {
                break;
            };
            self.wire.next()?;
            if moves && e.after(LINE) != self.recessive {
                let off = ((e.at - from) << PLACES) - self.next;
                let most = if self.whole {
                    self.now.bit
                } else {
                    self.now.after()
                };
                self.next += off.clamp(-most, most);
                (moves, self.whole) = (false, false);
            }
        }
        let one = self.wire.high(LINE) == self.recessive;
        self.run = if one == self.last() { self.run + 1 } else { 1 };
        self.read.bits.push(Bit {
            start: from + (self.next >> PLACES),
            at: from + ((self.next + self.now.sample) >> PLACES),
            one,
            is,
        });
        self.next += self.now.bit;
        Ok(one)
    }

    /// Changes the rate from the sample point of the bit just read.
    fn switch(&mut self, to: Timing) {
        self.next += to.after() - self.now.after();
        (self.now, self.whole) = (to, true);
    }

    /// The bit added after five at one level, where one is due.
    fn stuffing(&mut self) -> Result<(), Halt> {
        if self.run >= 5 {
            let was = self.last();
            if self.sample(Is::Stuffed)? == was {
                return Err(Halt::Fault(Some(Fault::Stuff), 6));
            }
        }
        Ok(())
    }

    fn bit(&mut self) -> Result<bool, Halt> {
        self.stuffing()?;
        Ok(self.sample(Is::Held)?)
    }

    /// So many bits, stuffed ones among them left out by their mark.
    fn bits(&mut self, n: usize) -> Result<Range, Halt> {
        self.stuffing()?;
        let from = self.read.bits.len();
        for _ in 0..n {
            self.bit()?;
        }
        Ok(from..self.read.bits.len())
    }

    /// A bit whose level the format fixes.
    fn fixed(&mut self, one: bool, is: Is) -> Result<(), Halt> {
        match self.sample(is)? == one {
            true => Ok(()),
            false => Err(Halt::Fault(Some(Fault::Form), 1)),
        }
    }

    fn frame(&mut self) -> Result<(), Halt> {
        self.fixed(false, Is::Held)?;
        let mut id = self.bits(11)?;
        // RTR, or SRR where the identifier goes on.
        let mut remote = self.bits(1)?;
        self.read.extended = self.bit()?;
        if self.read.extended {
            id.end = self.bits(18)?.end;
        }
        self.read.id = Some(id);
        if self.read.extended {
            remote = self.bits(1)?;
        }
        // FDF, which ISO 11898-1 before CAN FD called reserved.
        self.read.fd = match (self.bit()?, self.read.extended) {
            (true, _) => true,
            (false, true) => {
                self.bit()?;
                false
            }
            (false, false) => false,
        };
        let mut length = 0;
        if self.read.fd {
            self.whole = true;
            if self.bit()? {
                return Err(Halt::Fault(Some(Fault::LaterFormat), 1));
            }
            let switch = self.bit()?;
            self.read.switch = Some(self.read.bits.len() - 1);
            if switch {
                self.switch(self.timing[1]);
            }
            self.bit()?;
            self.read.passive = Some(self.read.bits.len() - 1);
        } else {
            self.read.remote = Some(remote.clone());
        }
        let dlc = self.bits(4)?;
        let code = self.read.value(&dlc) as usize;
        self.read.dlc = Some(dlc);
        if self.read.fd {
            length = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 16, 20, 24, 32, 48, 64][code & 15];
        } else if !self.read.bits[remote.end - 1].one {
            length = code.min(8);
        }
        for _ in 0..length {
            let byte = self.bits(8)?;
            self.read.data.push(byte);
        }
        self.read.data_whole = true;
        match self.read.fd {
            true => self.fd_crc(length)?,
            false => {
                let of = self.read.bits.len();
                let crc = self.bits(15)?;
                self.read.crc_ok = self.read.crc_of(of, 15, CRC_15, 0) == self.read.value(&crc);
                self.read.crc = Some(crc);
                self.stuffing()?;
            }
        }
        self.fixed(true, Is::Held)?;
        if self.now.bit != self.timing[0].bit || self.whole {
            self.switch(self.timing[0]);
        }
        self.whole = true;
        self.end()
    }

    /// A CAN FD frame's stuff count and CRC, with their fixed stuff bits.
    fn fd_crc(&mut self, length: usize) -> Result<(), Halt> {
        let stuffed = |b: &&Bit| b.is == Is::Stuffed;
        let sent = self.read.bits.iter().filter(stuffed).count() as u32 % 8;
        let (width, poly) = if length > 16 {
            (21, CRC_21)
        } else {
            (17, CRC_17)
        };
        let mut of = 0;
        let from = self.read.bits.len();
        for k in 0..4 + width {
            if k % 4 == 0 {
                self.fixed(!self.last(), Is::Fixed)?;
            }
            self.sample(Is::Held)?;
            if k == 3 {
                of = self.read.bits.len();
                self.read.count = Some(from + 1..of);
            }
        }
        let crc = of..self.read.bits.len();
        // The count's three bits are in Gray code, and the fourth makes its ones even.
        let gray = sent ^ sent >> 1;
        let count = (gray << 1) | (gray.count_ones() % 2);
        let holds = self.read.crc_of(of, width as u32, poly, 1 << (width - 1));
        self.read.crc_ok =
            holds == self.read.value(&crc) && count == self.read.value(&(from + 1..of));
        self.read.crc = Some(crc);
        Ok(())
    }

    /// The acknowledge and the end of the frame.
    fn end(&mut self) -> Result<(), Halt> {
        let mut dominant = !self.sample(Is::Held)?;
        let from = self.read.bits.len() - 1;
        self.read.acked = dominant;
        self.read.ack = Some(from..from + 1);
        let mut delimiter = self.sample(Is::Held)?;
        // At a data rate the nodes' delays are bits long, so an FD receiver takes a slot of two.
        if self.read.fd && !delimiter {
            dominant = true;
            self.read.ack = Some(from..from + 2);
            delimiter = self.sample(Is::Held)?;
        }
        self.read.acked = dominant;
        if !delimiter {
            return Err(Halt::Fault(Some(Fault::Form), 1));
        }
        for _ in 0..6 {
            self.fixed(true, Is::Held)?;
        }
        // To its receivers a frame is whole by its last bit, so one read dominant asks for a pause.
        match self.sample(Is::Held)? {
            true => Ok(()),
            false => Err(Halt::Fault(None, 1)),
        }
    }
}

impl Reading {
    /// The frame as far as the input goes, where that ended.
    fn cut_off(mut self: Box<Self>, stop: Stop) -> Result<Box<Self>, Stop> {
        let cut = stop.cut().ok_or(stop)?;
        self.end = self.end.min(cut.at);
        self.cut = Some(cut.by);
        Ok(self)
    }

    /// Whether every bit of it came and is as it should be.
    fn holds(&self) -> bool {
        self.crc_ok && self.fault.is_none() && self.cut.is_none()
    }

    /// The bits of `r` that the frame's fields hold, the first the highest.
    fn value(&self, r: &Range) -> u32 {
        (self.bits[r.clone()].iter())
            .filter(|b| b.is == Is::Held)
            .fold(0, |v, b| v << 1 | u32::from(b.one))
    }

    /// The CRC of the bits before `end`: a CAN FD frame's takes in those stuffed after five too.
    fn crc_of(&self, end: usize, width: u32, poly: u32, init: u32) -> u32 {
        let counts = |b: &&Bit| b.is == Is::Held || self.fd && b.is == Is::Stuffed;
        crc(
            self.bits[..end].iter().filter(counts).map(|b| b.one),
            width,
            poly,
            init,
        )
    }

    fn span(&self, r: &Range) -> Span {
        let start = |k: usize| self.bits.get(k).map_or(self.end, |b| b.start.min(self.end));
        Span {
            start: start(r.start),
            end: start(r.end),
        }
    }

    /// The parts that no other field holds, as far as it was read.
    fn phases(&self) -> [(FieldId, Range); 4] {
        let n = self.bits.len();
        // Each from the end of the part before it and any bit stuffed there.
        let after = |k: usize| {
            k + self.bits[k..]
                .iter()
                .take_while(|b| b.is != Is::Held)
                .count()
        };
        let from = |r: &Option<Range>| r.as_ref().map_or(n, |r| after(r.end));
        let upto = |r: &Option<Range>| r.as_ref().map_or(n, |r| r.start);
        let control = self.switch.unwrap_or(upto(&self.dlc));
        let counted = if self.fd && self.data_whole {
            self.data.last().cloned().or(self.dlc.clone())
        } else {
            None
        };
        [
            (START, 0..upto(&self.id).min(1)),
            (CONTROL, from(&self.id)..control),
            (COUNT, from(&counted)..upto(&self.crc)),
            (DELIMITER, from(&self.crc)..upto(&self.ack)),
        ]
    }

    /// The span of a part's bits, with any bit stuffed after the last.
    fn part(&self, r: &Range) -> Span {
        let after = self.bits[r.end..].iter();
        let stuffed = after.take_while(|b| b.is != Is::Held).count();
        self.span(&(r.start..r.end + stuffed))
    }

    fn emit(&self, out: &mut Out<'_>) {
        if let Some((at, overload, cut)) = self.flag {
            let kind = if overload { OVERLOAD } else { ERROR_FLAG };
            // It may begin before the frame's last bits end.
            out.item(kind, at.start).end(at.end, Status::Complete, cut);
        }
        let mut item = out.item(FRAME, self.start);
        for (field, r) in self.phases() {
            if r.start < r.end {
                item.driven(field, Val::Phase, self.span(&r), SENDER);
            }
        }
        if let Some(r) = &self.id {
            // SRR and IDE lie inside an extended identifier.
            let bits = self.bits[r.clone()].iter().filter(|b| b.is == Is::Held);
            let held = bits.enumerate().filter(|(k, _)| !matches!(k, 11 | 12));
            let id = held.fold(0, |v, (_, b)| v << 1 | u64::from(b.one));
            let field = if self.extended { EXTENDED_ID } else { BASE_ID };
            item.driven(field, Val::Word(id), self.part(r), SENDER);
        }
        let format = match &self.remote {
            _ if self.fd => Some(FD),
            Some(r) if self.value(r) == 1 => Some(REMOTE),
            Some(_) => Some(CLASSIC),
            None => None,
        };
        if let Some(format) = format {
            item.set(FORMAT, Val::Name(format));
        }
        for (field, at) in [
            (BIT_RATE_SWITCH, self.switch),
            (ERROR_PASSIVE, self.passive),
        ] {
            if let Some(k) = at {
                item.driven(field, self.bits[k].one, self.part(&(k..k + 1)), SENDER);
            }
        }
        if let Some(r) = &self.dlc {
            item.driven(DLC, Val::Word(self.value(r).into()), self.part(r), SENDER);
        }
        if self.data_whole {
            item.set(LENGTH, Val::Word(self.data.len() as u64));
        }
        if let (Some(a), Some(z)) = (self.data.first(), self.data.last()) {
            let mut text = String::with_capacity(3 * self.data.len());
            for (k, r) in self.data.iter().enumerate() {
                let space = if k == 0 { "" } else { " " };
                let _ = write!(text, "{space}{:02X}", self.value(r));
            }
            let span = self.part(&(a.start..z.end));
            match self.data_whole {
                true => item.driven(DATA, &*text, span, SENDER),
                false => item.driven(DATA, UNSAMPLED, span, SENDER),
            };
        }
        if let Some(r) = &self.crc {
            item.driven(CRC, Val::Word(self.value(r).into()), self.part(r), SENDER);
            let check = if self.crc_ok { CRC_OK } else { CRC_WRONG };
            item.set(CRC_CHECK, Val::Name(check));
        }
        if let Some(r) = &self.ack {
            let (value, span) = (
                Val::Name(if self.acked { ACKED } else { NOT_ACKED }),
                self.span(r),
            );
            match self.acked {
                true => item.driven(ACK, value, span, RECEIVERS),
                false => item.part(ACK, value, span),
            };
        }
        item.elements(
            BITS,
            self.bits.iter().enumerate().map(|(k, b)| Element {
                at: b.at,
                cell: self.span(&(k..k + 1)),
                value: u8::from(b.one) + if b.is == Is::Held { 0 } else { 2 },
            }),
        );
        // Where the input stops after the last bit read, how long that one lasts isn't told.
        let cut = |r: &Range| self.cut.filter(|_| r.end >= self.bits.len());
        for r in &self.data {
            let at = self.span(r);
            let mut byte = item.child(BYTE, at.start);
            byte.set(VALUE, Val::Word(self.value(r).into()));
            byte.end(at.end, Status::Complete, cut(r));
        }
        let mut fault = |what, r: &Range| {
            let at = self.span(r);
            let mut fault = item.child(FAULT, at.start);
            fault.set(WHAT, Val::Name(what));
            fault.end(at.end, Status::Complete, cut(r));
        };
        // A stuff error can take in the CRC's last bits, and it alone ended the frame then.
        let over = |r: &Range| (self.fault.as_ref()).is_some_and(|(_, f)| f.start < r.end);
        if let (Some(r), false) = (&self.crc, self.crc_ok)
            && !over(r)
        {
            fault(BAD_CRC, r);
        }
        if let (Some(r), false) = (&self.ack, self.acked) {
            fault(NO_ACK, r);
        }
        let mut status = Status::Complete;
        if let Some((f, r)) = &self.fault {
            let (what, cause) = match f {
                Fault::Stuff => (STUFF, STUFF_CAUSE),
                Fault::Form => (FORM, FORM_CAUSE),
                Fault::LaterFormat => (LATER_FORMAT, FORMAT_CAUSE),
            };
            fault(what, r);
            status = Status::Incomplete(cause);
        }
        // Whole, it may still end with the input before its last bit does.
        status = match self.cut {
            Some(_) if self.whole() => status,
            Some(CutBy::Gap) => Status::Incomplete(GAP_CUT),
            Some(_) => Status::Incomplete(END_CUT),
            None => status,
        };
        item.end(self.end, status, self.cut);
    }

    /// Whether its last bit was sampled.
    fn whole(&self) -> bool {
        self.fault.is_some() || (self.ack.as_ref()).is_some_and(|a| self.bits.len() == a.end + 8)
    }
}

/// The remainder of `bits`, the first the highest, in a register of `width` bits begun at `init`.
fn crc(bits: impl Iterator<Item = bool>, width: u32, poly: u32, init: u32) -> u32 {
    let crc = bits.fold(init, |crc, one| {
        let top = crc >> (width - 1) & 1 == 1;
        crc << 1 ^ if top != one { poly } else { 0 }
    });
    crc & ((1 << width) - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The check values the CRC catalogue gives, of "123456789" from a register of zeros.
    #[test]
    fn the_crcs_are_the_catalogues() {
        let bits =
            || (b"123456789".iter()).flat_map(|b| (0..8).rev().map(move |k| b >> k & 1 == 1));
        assert_eq!(crc(bits(), 15, CRC_15, 0), 0x059E);
        assert_eq!(crc(bits(), 17, CRC_17, 0), 0x0_4F03);
        assert_eq!(crc(bits(), 21, CRC_21, 0), 0x0E_D841);
    }
}
