//! I2C (NXP UM10204 Rev. 7.0, whose sections are given): each transfer from its START to its STOP or
//! the next START, with its address and data bytes, and a note where a device doesn't acknowledge,
//! where SCL is held low and where short pulses were passed over.
//!
//! **Which edges count.** A line's level counts once the line has held it for the `pulse` setting,
//! and from the edge it began at. A shorter pulse is passed over, so a run of chatter comes to one
//! edge or none. That goes for both lines, before anything else is made of an edge. The level a line
//! has where input begins counts, since nothing shows how long it was held; one that input ends in
//! before it was held long enough doesn't.
//!
//! **Conditions and bits.** SDA falling while SCL is high is a START, and rising a STOP (3.1.4).
//! Where both lines change at one tick, SDA changed while SCL was low. A bit is SDA's level at SCL's
//! rise, and lies between SCL's falls either side. It is one once SCL has fallen: until then its
//! clock may be a START's or a STOP's.
//!
//! **Bytes.** A byte is eight bits, the highest first, and an acknowledge, low where it's given. A
//! transfer's first is an address of 7 bits and the direction. One of 11110 and two bits begins a
//! 10-bit address (3.1.11). A write sends the other eight in a second byte. A read sends the first
//! byte alone, on a repeated START, so its address is the one written just before.
//!
//! **Who drives SDA** is who should by the protocol, not who does: the lines don't show it.
//!
//! Nothing is decoded before the first START of the input, or of what follows a gap, because nothing
//! says where a byte begins.
//!
//! A short pulse belongs before an edge that counts where it began before it or with it. So it's
//! noted in a transfer that ends inside it, as far as that goes, and not in one that begins inside
//! it.

use escapement_tickwave_decode::{
    Bound, Cause, Cut, CutBy, Definition, Edge, Element, ElementType, Factory, FieldId, FieldType,
    Id, KindDecl, KindId, Label, Measure, Notation, Out, PortDecl, Reason, Refusal, Role, Schema,
    SeqId, SettingDecl, SettingId, Span, Status, Stop, Tick, Time, Val, Wire, WireDecoder, field,
    grouped, name, seq,
};
use serde::{Deserialize, Serialize};

pub const SCL: u8 = 0;
pub const SDA: u8 = 1;

pub const TRANSFER: KindId = KindId(0);
/// A transfer's bytes: one of its address, or of its data.
pub const ADDRESS: KindId = KindId(1);
pub const BYTE: KindId = KindId(2);
/// The notes: an address no device acknowledges, a written byte the device doesn't, SCL low for
/// long, and short pulses passed over.
pub const NO_ANSWER: KindId = KindId(3);
pub const REFUSED: KindId = KindId(4);
pub const HELD: KindId = KindId(5);
pub const SHORT_PULSES: KindId = KindId(6);

/// `TRANSFER`'s fields. SDA low after the START, until SCL falls.
pub const START: FieldId = FieldId(0);
/// Its address, in the field of its length, and its direction, as `DIRECTIONS` names it.
pub const TO: FieldId = FieldId(1);
pub const TO_10: FieldId = FieldId(2);
pub const DIR: FieldId = FieldId(3);
/// What its address is reserved for, where it is, as `RESERVED` names it.
pub const TO_RESERVED: FieldId = FieldId(4);
/// How many whole data bytes it has and the first of them, as its labels write them. Its last byte's
/// `PLACE` is the number.
pub const MOVED: FieldId = FieldId(5);
/// What ended it, from its last bit on, as `ENDS` names it. A gap or the recording's end is its cut.
pub const ENDED_BY: FieldId = FieldId(6);

/// `ADDRESS`'s first field, the address's 7 bits as sent, and `BYTE`'s, its value.
pub const SENT: FieldId = FieldId(0);
pub const DATA: FieldId = FieldId(0);
/// The acknowledge of either, as `ACKS` names it.
pub const ACK: FieldId = FieldId(1);
pub const ADDRESS_DIR: FieldId = FieldId(2);
/// A 10-bit address's low bits, in place of `SENT` in its second byte.
pub const LOW_BITS: FieldId = FieldId(3);
pub const ADDRESS_RESERVED: FieldId = FieldId(4);
/// Which of its transfer's data bytes a `BYTE` is, the first 1.
pub const PLACE: FieldId = FieldId(2);

/// `NO_ANSWER`'s fields: the address, where all of it is known.
pub const FROM: FieldId = FieldId(0);
pub const FROM_10: FieldId = FieldId(1);

/// The bits of `SENT` and `LOW_BITS`, and `BYTE`'s of `DATA`.
pub const SENT_BITS: SeqId = SeqId(0);
pub const LOW_BITS_BITS: SeqId = SeqId(1);
pub const DATA_BITS: SeqId = SeqId(0);

pub const CONTROLLER: Role = Role(0);
pub const DEVICE: Role = Role(1);

pub const DIRECTIONS: [&str; 2] = ["Write", "Read"];
pub const ACKS: [&str; 2] = ["ACK", "NACK"];
pub const ACKED: u16 = 0;
pub const NOT_ACKED: u16 = 1;
pub const ENDS: [&str; 2] = ["STOP", "repeated START"];
pub const BY_STOP: u16 = 0;
pub const BY_START: u16 = 1;

/// What table 4 reserves addresses for.
pub const RESERVED: [&str; 8] = [
    "General call",
    "START byte",
    "CBUS",
    "Another bus format",
    "Reserved address",
    "High-speed controller code",
    "10-bit address",
    "Device ID",
];
pub const GENERAL_CALL: u16 = 0;
pub const START_BYTE: u16 = 1;
pub const CBUS: u16 = 2;
pub const OTHER_BUS: u16 = 3;
pub const FUTURE: u16 = 4;
pub const HIGH_SPEED: u16 = 5;
pub const TEN_BITS: u16 = 6;
pub const DEVICE_ID: u16 = 7;

/// Why an address or a byte's value is unknown.
pub const UNSENT: Reason = Reason(0);
/// Why a 10-bit read's address is.
pub const NOT_WRITTEN: Reason = Reason(1);

pub const START_CUT: Cause = Cause(0);
pub const STOP_CUT: Cause = Cause(1);
pub const GAP_CUT: Cause = Cause(2);
pub const END_CUT: Cause = Cause(3);
pub const DENSE_CUT: Cause = Cause(4);

pub const PULSE: SettingId = SettingId(0);
pub const HELD_FOR: SettingId = SettingId(1);

/// The longest a setting makes a wait, so that a sum with a tick stays in range.
const TICK_BOUND: Tick = 1 << 60;

pub fn schema() -> Schema {
    let names = |of: &[&'static str]| FieldType::Name(of.iter().copied().map(name).collect());
    let label = Label::default;
    let to = |address| label().field(DIR).text(" ").field(address);
    let moved = |l: Label| l.text(", ").field(MOVED);
    let acked = |l: Label| [l.clone().text(", ").field(ACK), l];
    let address = [
        &acked(label().text("low bits ").field(LOW_BITS))[..],
        &acked(label().field(ADDRESS_RESERVED)),
        &acked(label().field(ADDRESS_DIR).text(" ").field(SENT)),
        // The narrowest says it's an address, as the next box's value alone is a data byte's.
        &[label().text("low ").field(LOW_BITS)],
        &[label().text("to ").field(SENT)],
    ];
    let note = |kind: KindDecl, labels: [&'static str; 2]| {
        kind.with_parents(["transfer"])
            .with_row(2)
            // One of each byte, one of the clock and one of short pulses.
            .with_lanes(3)
            .with_labels(labels.map(|t| label().text(t)).to_vec())
    };
    let mut no_answer =
        note(KindDecl::error("no-answer"), ["No answer", "NACK"]).with_fields(vec![
            field("from", FieldType::Word { bits: 7 }),
            field("from 10-bit", FieldType::Word { bits: 10 }),
        ]);
    let from = |f| label().text("No answer from ").field(f);
    no_answer.labels.splice(0..0, [from(FROM_10), from(FROM)]);
    Schema::new(vec![
        KindDecl::new("transfer")
            .with_fields(vec![
                field("start", FieldType::Phase).with_short("S"),
                field("address", FieldType::Word { bits: 7 }),
                field("10-bit address", FieldType::Word { bits: 10 }),
                field("direction", names(&DIRECTIONS)),
                field("reserved", names(&RESERVED)),
                field("moved", FieldType::Text { max: 80 }),
                field("ended by", names(&ENDS)),
            ])
            // A box tries every label whose fields an item holds, so one of text alone would have to
            // be true of every transfer.
            .with_labels(vec![
                moved(label().field(TO_RESERVED)),
                label().field(TO_RESERVED),
                moved(to(TO_10)),
                moved(to(TO)),
                to(TO_10),
                to(TO),
                label().field(TO_10),
                label().field(TO),
            ]),
        KindDecl::new("address")
            .with_parents(["transfer"])
            .with_row(1)
            .with_fields(vec![
                field("address", FieldType::Word { bits: 7 }),
                field("ack", names(&ACKS)),
                field("direction", names(&DIRECTIONS)).with_short("R/W"),
                field("low bits", FieldType::Word { bits: 8 }),
                field("reserved", names(&RESERVED)),
            ])
            .with_sequences(vec![
                seq("address", ElementType::Bit).with_names(crate::HIGHEST_FIRST[1..].to_vec()),
                seq("low bits", ElementType::Bit).with_names(crate::HIGHEST_FIRST),
            ])
            .with_measure(Measure::Rate, "SCL")
            .with_labels(address.concat()),
        KindDecl::new("byte")
            .with_parents(["transfer"])
            .with_row(1)
            .with_fields(vec![
                field("data", FieldType::Word { bits: 8 }),
                field("ack", names(&ACKS)),
                field("place", FieldType::Word { bits: 64 }).in_notation(Notation::Grouped),
            ])
            .with_sequences(vec![seq("data", ElementType::Bit).with_names(crate::HIGHEST_FIRST)])
            .with_measure(Measure::Rate, "SCL")
            .with_labels(acked(label().field(DATA)).to_vec())
            .with_text(DATA),
        no_answer.with_read_as("address"),
        note(KindDecl::error("refused"), ["Byte refused", "Refused"]).with_read_as("byte"),
        note(KindDecl::new("held"), ["SCL held low", "Held"]),
        note(KindDecl::new("short-pulses"), ["Short pulses ignored", "Ignored"]),
    ])
    .with_roles(["controller", "device"])
    .with_reasons([
        "a START, a STOP, a gap or the recording's end comes before its eighth bit",
        "a 10-bit read sends only the address's two high bits, and no write just before it gave the \
         rest",
    ])
    .with_causes([
        "a START comes before its ninth bit",
        "a STOP comes before its ninth bit",
        "a recording gap interrupts it",
        "the recording ends before its ninth bit",
        "the lines change too often in it to be read",
    ])
    .with_rows(["transfers", "bytes", "notes"])
}

pub fn factory() -> Factory {
    Factory::frames::<I2c>()
}

/// The most bytes that a label writes out.
pub(crate) const SHOWN_AT_MOST: usize = 8;

/// The `first` of `of` bytes as a label writes them: "0x20 0x03", and that there are more.
pub(crate) fn shown(first: impl IntoIterator<Item = u8>, of: u64) -> String {
    let mut out = String::with_capacity(5 * SHOWN_AT_MOST + 4);
    let mut n = 0;
    for b in first.into_iter().take(SHOWN_AT_MOST) {
        out.push_str(if n > 0 { " 0x" } else { "0x" });
        out.extend(digits(b));
        n += 1;
    }
    if of > n {
        out.push_str(" …");
    }
    out
}

/// A byte's two hex digits. Every transfer has some written: by `format!` a byte costs as much as
/// decoding one.
fn digits(b: u8) -> [char; 2] {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    [b >> 4, b & 0xF].map(|d| DIGITS[usize::from(d)].into())
}

/// A block's bytes as a reader wants them: as text where they're all printable ASCII, and otherwise
/// in hex, in the order they're sent.
pub(crate) fn as_read(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) if bytes.iter().all(|b| (b' '..=b'~').contains(b)) => format!("\"{text}\""),
        _ => {
            let mut out = String::with_capacity(3 * bytes.len());
            for (i, &b) in bytes.iter().enumerate() {
                out.extend((i > 0).then_some(' '));
                out.extend(digits(b));
            }
            out
        }
    }
}

/// What table 4 reserves `address` for, as `RESERVED` names it. It lists the device ID's read alone,
/// but the controller writes the same address before that.
fn reserved(address: u8, read: bool) -> Option<u16> {
    Some(match address {
        0x00 if read => START_BYTE,
        0x00 => GENERAL_CALL,
        0x01 => CBUS,
        0x02 => OTHER_BUS,
        0x03 => FUTURE,
        0x04..=0x07 => HIGH_SPEED,
        0x78..=0x7B => TEN_BITS,
        0x7C..=0x7F => DEVICE_ID,
        _ => return None,
    })
}

/// Whether the specification has no device acknowledge an address reserved for `what`.
fn unanswered(what: u16) -> bool {
    matches!(what, START_BYTE | CBUS | HIGH_SPEED)
}

/// SCL's fall before a bit, its rise, where SDA is read, and its fall after.
#[derive(Clone, Copy, Debug, Default)]
struct Bit {
    from: Tick,
    rise: Tick,
    to: Tick,
    high: bool,
}

/// The next byte of a transfer, or as much of it as comes before the transfer ends. Outside one, an
/// edge.
#[derive(Debug)]
pub struct Frame {
    bits: [Bit; 9],
    n: usize,
    /// SCL's last fall, and its rise after that with the level it samples.
    low: Option<Tick>,
    rise: Option<(Tick, bool)>,
    /// Each run of short pulses, and whether an edge that counts came since the last.
    passed: Vec<Span>,
    parted: bool,
    /// The level of SCL and SDA that counts where it ends.
    levels: [bool; 2],
    at: Tick,
    ends: Ends,
}

/// What a frame ends with, at its `at`.
#[derive(Clone, Copy, Debug)]
enum Ends {
    /// A byte's last fall, or an edge outside any transfer.
    Edge,
    Start,
    Stop,
    Input(CutBy),
}

impl Frame {
    /// One with no bit yet, SCL low since `low`.
    fn new(levels: [bool; 2], low: Option<Tick>) -> Self {
        Self {
            bits: [Bit::default(); 9],
            n: 0,
            low,
            rise: None,
            passed: vec![],
            parted: false,
            levels,
            at: 0,
            ends: Ends::Edge,
        }
    }

    fn pass_over(&mut self, pulse: Span) {
        match self.passed.last_mut().filter(|_| !self.parted) {
            Some(run) => run.end = run.end.max(pulse.end),
            None => self.passed.push(pulse),
        }
        self.parted = false;
    }

    fn bits(&self) -> &[Bit] {
        &self.bits[..self.n]
    }

    /// The first eight bits, the first of them the highest.
    fn value(&self) -> Option<u8> {
        let eight = self.bits().get(..8)?;
        Some(eight.iter().fold(0, |v, b| v << 1 | u8::from(b.high)))
    }

    /// The address and direction an address byte holds.
    fn address(&self) -> Option<(u8, bool)> {
        self.value().map(|v| (v >> 1, v & 1 == 1))
    }

    /// Whether its transfer ends with it.
    fn last(&self) -> bool {
        !matches!(self.ends, Ends::Edge)
    }

    /// Bits `a..z`, as far as they go. There is one at `a`.
    fn over(&self, a: usize, z: usize) -> Span {
        Span {
            start: self.bits[a].from,
            end: self.bits[z.min(self.n) - 1].to,
        }
    }
}

/// What a transfer's next byte is.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum Next {
    Address,
    /// The second byte of a 10-bit address, after these two bits.
    LowBits(u8),
    /// Data, after so many bytes of it.
    Data {
        read: bool,
        moved: u64,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Transfer {
    /// It is anchored at its START.
    id: Id,
    next: Next,
    /// The 10-bit address last written since the STOP before it, which a read on a repeated START
    /// means.
    long: Option<u16>,
    /// Its first data bytes, as many as it has.
    first: [u8; SHOWN_AT_MOST],
}

/// What the bus so far leaves for the next frame.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Bus {
    /// The level of SCL and SDA that counts, which a short pulse under way is not at. None where
    /// input begins.
    levels: Option<[bool; 2]>,
    transfer: Option<Transfer>,
}

/// An I2C bus, with its settings in ticks.
pub struct I2c {
    pulse: Tick,
    held: Tick,
}

impl WireDecoder for I2c {
    type State = Bus;
    type Frame<'a> = Frame;

    fn definition() -> Definition {
        Definition::new("i2c", 1, schema())
            .with_versions(3, 2)
            .with_ports([
                PortDecl::new("SCL").about("The clock. SDA is read at each of its rises."),
                PortDecl::new("SDA")
                    .about(
                        "The data line, which the controller and the devices take turns to drive.",
                    )
                    .shared(),
            ])
            .judging_pulses()
            .with_settings(vec![
                SettingDecl::time("pulse", Time::ns(50))
                    .at_least()
                    .label("Ignore pulses shorter than")
                    .about(
                        "How long a line holds a level before it counts. Fast-mode devices don't \
                         see pulses under 50 ns. 0 ns ignores none.",
                    ),
                SettingDecl::time("held", Time::us(50))
                    .at_least()
                    .label("Clock held for")
                    .about(
                        "How long SCL stays low inside a transfer before a note says so. A device \
                         that needs time and a controller that pauses look the same.",
                    ),
            ])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        let ticks = |s| b.time(s).map(|t| t.clamp(0, TICK_BOUND));
        Ok(Self {
            // A tick as long as the setting leaves nothing to pass over, not even two changes at one.
            pulse: match ticks(PULSE)? {
                1 => 0,
                n => n,
            },
            held: ticks(HELD_FOR)?,
        })
    }

    fn start(&self, _: Option<Tick>) -> Bus {
        Bus::default()
    }

    fn read(&self, bus: &Bus, wire: &mut Wire<'_>) -> Result<Frame, Stop> {
        let levels = (bus.levels).unwrap_or_else(|| [SCL, SDA].map(|line| wire.high(line)));
        if bus.transfer.is_none() {
            // A find, to let go of a quiet line.
            let e = wire.find(|_| true)?;
            let mut f = Frame::new(levels, None);
            f.at = e.at;
            if self.turns(e, &mut f, wire)? == [false, true] && f.levels == [true, false] {
                f.ends = Ends::Start;
            }
            return Ok(f);
        }
        // Asked first and always, for the frame to begin at the edge that the last one ended at.
        let since = wire.since(SCL);
        let begun = || Frame::new(levels, (!levels[0]).then_some(since));
        // Most frames hold no short pulse, and are read without looking ahead from every edge. One
        // under way as the frame begins makes no bit, as it's over before SCL's next edge that counts.
        let mut plain = wire.clone();
        let f = self.next_byte(begun(), false, &mut plain)?;
        if self.all_count(&plain)? {
            *wire = plain;
            return Ok(f);
        }
        self.next_byte(begun(), true, wire)
    }

    fn take(&self, bus: &mut Bus, f: Frame, out: &mut Out<'_>) {
        bus.levels = Some(f.levels);
        if let Some(t) = &mut bus.transfer {
            self.goes_on(t, &f, out);
        }
        bus.transfer = match f.ends {
            Ends::Edge => bus.transfer,
            Ends::Start => Some(Transfer {
                id: out.item(TRANSFER, f.at).id(),
                next: Next::Address,
                long: bus.transfer.and_then(|t| t.long),
                first: [0; SHOWN_AT_MOST],
            }),
            Ends::Stop | Ends::Input(_) => None,
        };
    }

    /// The last frame closed the transfer it cut.
    fn cut(&self, bus: &mut Bus, _: Cut, _: &mut Out<'_>) {
        *bus = Bus::default();
    }

    fn restore(&self, bus: &mut Bus) -> Result<(), &'static str> {
        match bus.transfer {
            Some(Transfer {
                next: Next::LowBits(4..),
                ..
            })
            | Some(Transfer {
                long: Some(0x400..),
                ..
            }) => Err("a 10-bit address of more bits"),
            _ => Ok(()),
        }
    }
}

impl I2c {
    /// Reads `f` on, to a byte's end or its transfer's: by the edges that count where `filtered`, and
    /// by all of them otherwise.
    fn next_byte(&self, mut f: Frame, filtered: bool, wire: &mut Wire<'_>) -> Result<Frame, Stop> {
        while f.n < f.bits.len() {
            let e = match wire.next() {
                Ok(e) => e,
                Err(stop) => {
                    let cut = stop.cut().ok_or(stop)?;
                    (f.at, f.ends) = (cut.at, Ends::Input(cut.by));
                    return Ok(f);
                }
            };
            f.at = e.at;
            let turned = if filtered {
                self.turns(e, &mut f, wire)?
            } else {
                f.levels = [SCL, SDA].map(|line| e.after(line));
                [SCL, SDA].map(|line| e.changed(line))
            };
            match (turned, f.levels) {
                ([true, _], [true, high]) => f.rise = Some((e.at, high)),
                ([true, _], [false, _]) => {
                    if let (Some(from), Some((rise, high))) = (f.low, f.rise.take()) {
                        f.bits[f.n] = Bit {
                            from,
                            rise,
                            to: e.at,
                            high,
                        };
                        f.n += 1;
                    }
                    f.low = Some(e.at);
                }
                ([false, true], [true, high]) => {
                    f.ends = if high { Ends::Stop } else { Ends::Start };
                    return Ok(f);
                }
                _ => {}
            }
        }
        Ok(f)
    }

    /// Whether every edge that `wire` has passed counts: neither line changes twice within the
    /// setting, the first change after them included.
    fn all_count(&self, wire: &Wire<'_>) -> Result<bool, Stop> {
        // Two changes at one tick come as two edges, which only `turns` puts together.
        let least = self.pulse.max(1);
        for line in [SCL, SDA] {
            let mut last = None;
            for e in wire.passed().iter().filter(|e| e.changed(line)) {
                if last.is_some_and(|last| e.at - last < least) {
                    return Ok(false);
                }
                last = Some(e.at);
            }
            let Some(last) = last else { continue };
            match wire.clone().change_before(line, last + least) {
                Ok(None) => {}
                Err(stop) if stop.cut().is_none() => return Err(stop),
                _ => return Ok(false),
            }
        }
        Ok(true)
    }

    /// Which of SCL and SDA edge `e` turns, by the levels that count, with whatever else SDA does at a
    /// tick where SCL turns.
    fn turns(&self, mut e: Edge, f: &mut Frame, wire: &mut Wire<'_>) -> Result<[bool; 2], Stop> {
        let mut turned = [false; 2];
        loop {
            for line in [SCL, SDA] {
                let k = usize::from(line);
                if !e.changed(line) || e.after(line) == f.levels[k] {
                    continue;
                }
                // Looked ahead for here, so that everything comes in the order it began in.
                match wire.clone().change_before(line, e.at + self.pulse) {
                    Ok(None) => (f.levels[k], turned[k]) = (!f.levels[k], true),
                    Ok(Some(back)) => f.pass_over(Span {
                        start: e.at,
                        end: back.at,
                    }),
                    Err(stop) if stop.cut().is_some() => {}
                    Err(stop) => return Err(stop),
                }
            }
            // A tick's changes of SCL all come before SDA's.
            if !turned[0] || wire.change_before(SDA, e.at + 1)?.is_none() {
                f.parted |= turned != [false; 2];
                return Ok(turned);
            }
            e = wire.next()?;
        }
    }

    /// What `f`, transfer `t`'s next frame, gives of it.
    fn goes_on(&self, t: &mut Transfer, f: &Frame, out: &mut Out<'_>) {
        let last = f.last();
        let (by, cut) = match f.ends {
            Ends::Edge => (None, None),
            Ends::Start => (Some(BY_START), None),
            Ends::Stop => (Some(BY_STOP), None),
            Ends::Input(why) => (None, Some(why)),
        };
        if f.n > 0 {
            t.byte(f, cut, out);
        }
        let note = t.follow(f, out);
        if f.bits().get(8).is_some_and(|ack| ack.high)
            && let Some((kind, from)) = note
        {
            // Its byte's bits are what it's of, so it has its byte's anchor.
            let Bit {
                from: start, rise, ..
            } = f.bits[0];
            let mut item = out.anchored(kind, start, rise).within(t.id);
            if let Some((field, address)) = from {
                item.set(field, Val::Word(address.into()));
            }
            item.close(f.at);
        }

        let lows = f.bits().iter().map(|b| (b.from, b.rise, None));
        let low = f.low.filter(|_| last).map(|from| match f.rise {
            Some((rise, _)) => (from, rise, None),
            None => (from, f.at, cut),
        });
        for (from, to, cut) in lows.chain(low) {
            if to - from >= self.held {
                let item = out.item(HELD, from).within(t.id);
                item.end(to, Status::Complete, cut);
            }
        }
        for run in &f.passed {
            let end = if last { run.end.min(f.at) } else { run.end };
            out.item(SHORT_PULSES, run.start).within(t.id).close(end);
        }
        if !last {
            return;
        }

        let mut item = out.again(t.id);
        let moved = match t.next {
            Next::Data { moved, .. } => moved,
            _ => 0,
        };
        let mut says = grouped(moved);
        says.push_str(if moved == 1 { " byte" } else { " bytes" });
        if moved > 0 {
            let held = usize::try_from(moved).unwrap_or(usize::MAX);
            says.push_str(": ");
            says.push_str(&shown(t.first.into_iter().take(held), moved));
        }
        item.set(MOVED, &*says);
        if let Some(by) = by {
            let over = Span {
                start: f.low.unwrap_or(f.at),
                end: f.at,
            };
            item.driven(ENDED_BY, Val::Name(by), over, CONTROLLER);
        }
        item.end(f.at, Status::Complete, cut);
    }
}

fn known(value: Option<u16>, why: Reason) -> Val<'static> {
    value.map_or(why.into(), |v| Val::Word(v.into()))
}

impl Transfer {
    /// Emits the bits `f` holds as its next byte, as far as they go.
    fn byte(&self, f: &Frame, cut: Option<CutBy>, out: &mut Out<'_>) {
        let (kind, field, seq, wide) = match self.next {
            Next::Address => (ADDRESS, SENT, SENT_BITS, 7),
            Next::LowBits(_) => (ADDRESS, LOW_BITS, LOW_BITS_BITS, 8),
            Next::Data { .. } => (BYTE, DATA, DATA_BITS, 8),
        };
        let (sends, acknowledges) = match self.next {
            Next::Data { read: true, .. } => (DEVICE, CONTROLLER),
            _ => (CONTROLLER, DEVICE),
        };
        let Bit { from, rise, .. } = f.bits[0];
        let mut item = out.anchored(kind, from, rise).within(self.id);
        let value = f.value().map(|v| u16::from(v) >> (8 - wide));
        item.driven(field, known(value, UNSENT), f.over(0, wide), sends);
        let bits = f.bits().iter().take(wide).map(|b| Element {
            at: b.rise,
            cell: Span {
                start: b.from,
                end: b.to,
            },
            value: b.high.into(),
        });
        item.elements(seq, bits);
        match (self.next, f.address()) {
            (Next::Address, Some((address, read))) => {
                item.driven(ADDRESS_DIR, Val::Name(read.into()), f.over(7, 8), sends);
                if let Some(what) = reserved(address, read) {
                    item.set(ADDRESS_RESERVED, Val::Name(what));
                }
            }
            (Next::Data { moved, .. }, _) => {
                item.set(PLACE, Val::Word(moved + 1));
            }
            _ => {}
        }
        if let Some(ack) = f.bits().get(8) {
            item.driven(ACK, Val::Name(ack.high.into()), f.over(8, 9), acknowledges);
        }
        let status = match f.ends {
            Ends::Edge => Status::Complete,
            Ends::Start => Status::Incomplete(START_CUT),
            Ends::Stop => Status::Incomplete(STOP_CUT),
            Ends::Input(CutBy::Gap) => Status::Incomplete(GAP_CUT),
            Ends::Input(CutBy::RecordingEnd) => Status::Incomplete(END_CUT),
            Ends::Input(_) => Status::Incomplete(DENSE_CUT),
        };
        item.end(f.at, status, cut);
    }

    /// Gives its item what `f` says of its address, and moves on to the byte after. The note to give
    /// where nothing acknowledges the byte in `f`, with the address to name in it.
    fn follow(&mut self, f: &Frame, out: &mut Out<'_>) -> Option<(KindId, Option<(FieldId, u16)>)> {
        match self.next {
            Next::Data { read, moved } => {
                if !f.last() {
                    let at = usize::try_from(moved).unwrap_or(usize::MAX);
                    if let (Some(of), Some(byte)) = (self.first.get_mut(at), f.value()) {
                        *of = byte;
                    }
                    let moved = moved + 1;
                    self.next = Next::Data { read, moved };
                }
                (!read).then_some((REFUSED, None))
            }
            Next::LowBits(high) => {
                self.long = (f.value()).map(|low| u16::from(high) << 8 | u16::from(low));
                out.again(self.id).set(TO_10, known(self.long, UNSENT));
                self.next = Next::Data {
                    read: false,
                    moved: 0,
                };
                Some((NO_ANSWER, self.long.map(|a| (FROM_10, a))))
            }
            Next::Address => {
                let mut item = out.again(self.id);
                let falls = f.bits().first().map(|b| b.from).or(f.low);
                let over = Span {
                    start: self.id.anchor,
                    end: falls.unwrap_or(f.at),
                };
                item.driven(START, Val::Phase, over, CONTROLLER);
                let Some((address, read)) = f.address() else {
                    item.set(TO, UNSENT);
                    return None;
                };
                item.set(DIR, Val::Name(read.into()));
                self.next = Next::Data { read, moved: 0 };
                let what = reserved(address, read);
                if what == Some(TEN_BITS) {
                    let high = address & 0b11;
                    self.long = (self.long).filter(|a| read && a >> 8 == u16::from(high));
                    if read {
                        item.set(TO_10, known(self.long, NOT_WRITTEN));
                    } else if f.last() {
                        item.set(TO_10, UNSENT);
                    } else {
                        self.next = Next::LowBits(high);
                    }
                    return Some((NO_ANSWER, self.long.map(|a| (FROM_10, a))));
                }
                self.long = None;
                item.set(TO, Val::Word(address.into()));
                if let Some(what) = what {
                    item.set(TO_RESERVED, Val::Name(what));
                }
                let from = Some((FROM, address.into()));
                (!what.is_some_and(unanswered)).then_some((NO_ANSWER, from))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_holds_no_10_bit_address_of_more_bits() {
        let i2c = I2c { pulse: 0, held: 0 };
        let restores = |next, long| {
            let mut bus = Bus {
                levels: None,
                transfer: Some(Transfer {
                    id: Id::new(TRANSFER, 0),
                    next,
                    long,
                    first: [0; SHOWN_AT_MOST],
                }),
            };
            i2c.restore(&mut bus).is_ok()
        };
        assert!(restores(Next::LowBits(3), Some(0x3FF)));
        assert!(!restores(Next::LowBits(4), None));
        assert!(!restores(Next::Address, Some(0x400)));
    }
}
