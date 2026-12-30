//! SMBus (System Management Bus specification 3.3.1, whose sections are given) stacked on I2C: each
//! message from its START to its STOP by the protocol it follows (6.5), with its command, what it
//! moved and its packet error code, and notes where the code is wrong or SCL stays low for too long.
//!
//! **A message** is a write, a read, or a write and a read of the same device joined by a repeated
//! START. Its protocol shows in no byte: it's told by how many bytes go each way. Some lengths fit
//! more than one, and then the message says which, unless a setting chooses:
//!
//! - The last byte may be data or a packet error code (PEC), which `pec` says by device. The message
//!   says whether that byte would be right as a PEC, but isn't told by it: a wrong PEC is what a PEC
//!   is for, and one byte in 256 is right by chance.
//! - The first byte moved may be a block's count or data, which `blocks` says by command.
//!
//! A setting only chooses among the protocols that a message fits. One that fits a single protocol
//! follows it, whatever the settings say. The address resolution protocol always sends a PEC (6.6.3),
//! and Host Notify never does (6.4).
//!
//! **What may be missing** leaves the protocol unknown too: what a refused byte or a time-out stopped
//! a controller from sending, and what came before a read that input begins with, since that may be
//! a message's second half.
//!
//! **The PEC** is a CRC-8 by x^8 + x^2 + x + 1 of every byte before it, the addresses and directions
//! included (6.4.1.3).
//!
//! **SCL's lows** are those I2C hands on, each as long as its setting `held` or longer. One past
//! 25 ms is a time-out (4.2.2). The others count as extensions for what they last past 100 us, a
//! clock's period at the lowest rate (table 2): 25 ms of that in a message is the most a target may
//! take (4.2.4), and 10 ms in a byte the most a controller may (4.2.3). The lines don't show who
//! holds SCL, so the notes don't say.
//!
//! **A bus left free.** Both lines high for over 50 us end a message with no STOP (5.1.3). I2C gives
//! SCL's rise before a START only where its low was held, so that is where this can be told.
//!
//! **A recording too coarse** for SMBus is refused: one whose ticks are longer than 50 us, half a
//! period of the slowest clock, shows neither the clock nor a bus left free.

use crate::{clock::duration_scaled, i2c};
use escapement_tickwave_decode::{
    Bound, Cause, Cut, CutBy, Definition, Factory, FieldId, FieldType, Got, Id, KindDecl, KindId,
    Label, LinkDecl, LinkId, LinkTo, Measure, Mode, Notation, Out, Reason, Ref, Refusal, Schema,
    SettingDecl, SettingId, StackedDecoder, Status, Tick, TickLength, Time, UpstreamDecl, Val,
    field, name,
};
use serde::{Deserialize, Serialize};

pub const MESSAGE: KindId = KindId(0);
/// What a message's bytes are, where its protocol is known: its command, a block's count, a value, up
/// to 32 of a block's bytes, the address a device gives of itself, and the PEC.
pub const COMMAND: KindId = KindId(1);
pub const COUNT: KindId = KindId(2);
pub const DATA: KindId = KindId(3);
pub const BLOCK: KindId = KindId(4);
pub const DEVICE: KindId = KindId(5);
pub const PEC: KindId = KindId(6);
/// The notes: a wrong PEC, one low of SCL too long, and too much of them in a message or in a byte.
pub const WRONG_PEC: KindId = KindId(7);
pub const TIMEOUT: KindId = KindId(8);
pub const EXTENDED: KindId = KindId(9);
pub const BYTE_EXTENDED: KindId = KindId(10);

/// `MESSAGE`'s fields: the address it's sent to, and its protocol, as `PROTOCOLS` names it.
pub const TO: FieldId = FieldId(0);
pub const PROTOCOL: FieldId = FieldId(1);
/// The protocols it may follow, where that isn't known, as its labels write them, after the first of
/// its bytes that aren't its command.
pub const COULD_BE: FieldId = FieldId(2);
pub const SENT_COMMAND: FieldId = FieldId(3);
/// The value written and the value read, the lowest byte first, and what the message moves as its
/// labels write it: those, how long its blocks are, a Quick Command's bit, or whom it's from.
pub const WRITTEN: FieldId = FieldId(4);
pub const READ: FieldId = FieldId(5);
pub const MOVED: FieldId = FieldId(6);
/// The device that an alert or a notification is from.
pub const FROM: FieldId = FieldId(7);
/// Whether its PEC is right, as `CHECKS` names it, and where its last byte may be one and its protocol
/// isn't known, whether that would be, as `LAST_BYTES` does.
pub const CHECK: FieldId = FieldId(8);
pub const LAST_BYTE: FieldId = FieldId(9);
/// What a device doesn't acknowledge of it first, as `REFUSALS` names it.
pub const REFUSED: FieldId = FieldId(10);
/// A Quick Command's one bit, as I2C's `DIRECTIONS` names it.
pub const DIR: FieldId = FieldId(11);
/// `MESSAGE`'s link: the I2C transfers it is, at most two.
pub const TRANSFERS: LinkId = LinkId(0);

/// The one field of `COMMAND`, `COUNT`, `DATA` and `DEVICE`, and the first of `BLOCK` and `PEC`.
pub const VALUE: FieldId = FieldId(0);
/// `BLOCK`'s bytes as its labels write them: text in quotes where all of it is, hex otherwise.
pub const SHOWN: FieldId = FieldId(1);
/// What a wrong `PEC` should be.
pub const RIGHT: FieldId = FieldId(1);
/// How long SCL is held past what a clock needs, in `EXTENDED` and `BYTE_EXTENDED`.
pub const BY: FieldId = FieldId(0);

/// 6.3's fifteen protocols, Host Notify (6.5.9) and the answer to an alert (A.2).
pub const PROTOCOLS: [&str; 18] = [
    "Quick Command",
    "Send Byte",
    "Receive Byte",
    "Write Byte",
    "Write Word",
    "Read Byte",
    "Read Word",
    "Process Call",
    "Block Write",
    "Block Read",
    "Block Write-Block Read Process Call",
    "Write 32",
    "Read 32",
    "Write 64",
    "Read 64",
    "Host Notify",
    "Alert Response",
    "Not SMBus",
];
pub const QUICK: u16 = 0;
pub const SEND_BYTE: u16 = 1;
pub const RECEIVE_BYTE: u16 = 2;
pub const WRITE_BYTE: u16 = 3;
pub const WRITE_WORD: u16 = 4;
pub const READ_BYTE: u16 = 5;
pub const READ_WORD: u16 = 6;
pub const PROCESS_CALL: u16 = 7;
pub const BLOCK_WRITE: u16 = 8;
pub const BLOCK_READ: u16 = 9;
pub const BLOCK_CALL: u16 = 10;
pub const WRITE_32: u16 = 11;
pub const READ_32: u16 = 12;
pub const WRITE_64: u16 = 13;
pub const READ_64: u16 = 14;
pub const HOST_NOTIFY: u16 = 15;
pub const ALERT_RESPONSE: u16 = 16;
pub const NOT_SMBUS: u16 = 17;

pub const CHECKS: [&str; 3] = ["right", "wrong", "none"];
pub const PEC_RIGHT: u16 = 0;
pub const PEC_WRONG: u16 = 1;
pub const NO_PEC: u16 = 2;
pub const LAST_BYTES: [&str; 2] = ["right as a PEC", "wrong as a PEC"];
pub const REFUSALS: [&str; 4] = [
    "no answer",
    "command refused",
    "data refused",
    "no answer to the read",
];
pub const NO_ANSWER: u16 = 0;
pub const COMMAND_REFUSED: u16 = 1;
pub const DATA_REFUSED: u16 = 2;
pub const READ_UNANSWERED: u16 = 3;

/// Why a message's protocol is unknown.
pub const PEC_UNSAID: Reason = Reason(0);
pub const COUNT_UNSAID: Reason = Reason(1);
pub const CUT_SHORT: Reason = Reason(2);
pub const TIMED_OUT: Reason = Reason(3);
pub const BEGUN_BEFORE: Reason = Reason(4);
pub const INPUT_ENDS: Reason = Reason(5);
pub const LEFT_FREE: Reason = Reason(6);
/// Why the device that an alert is from is, and why its address is.
pub const NO_ALERT: Reason = Reason(7);
pub const NO_ADDRESS: Reason = Reason(8);

/// The bus goes free with no STOP.
pub const NO_STOP: Cause = Cause(0);

pub const PECS: SettingId = SettingId(0);
pub const PEC_DEVICES: SettingId = SettingId(1);
pub const BLOCKS: SettingId = SettingId(2);
pub const BLOCK_COMMANDS: SettingId = SettingId(3);
/// What `pec` and `blocks` may be, by their places in their choices.
const UNSAID: usize = 0;
const NONE: usize = 1;
const LISTED: usize = 2;
const ALL: usize = 3;

/// The addresses that name a purpose: table 17's host and alert response, and the default address
/// that the address resolution protocol uses (6.6.3).
const HOST: u8 = 0b000_1000;
const ALERT: u8 = 0b000_1100;
const DEFAULT: u8 = 0b110_0001;

/// The most bytes a transfer of any protocol has after its address: a block write's command, count,
/// data and PEC (6.5.7).
const MOST: usize = 1 + 1 + 255 + 1;
/// The most bytes of a block in one item, as many as a field holds.
const AT_ONCE: usize = 32;

pub fn schema() -> Schema {
    let names = |of: &[&'static str]| FieldType::Name(of.iter().copied().map(name).collect());
    let word = |bits| FieldType::Word { bits };
    let label = Label::default;
    let to = || label().field(TO);
    let by = || label().field(PROTOCOL).text(" ").field(TO);
    let command = |after: Label| after.text(", command ").field(SENT_COMMAND);
    let in_message = |kind| KindDecl::new(kind).with_parents(["message"]).with_row(1);
    let part = |kind: &'static str, short: &'static str, bits| {
        in_message(kind)
            .with_fields(vec![field(kind, word(bits))])
            .with_labels(vec![
                label().text(short).text(" ").field(VALUE),
                label().field(VALUE),
            ])
    };
    let note = |kind: KindDecl| {
        kind.with_row(2)
            // A PEC, a low, a byte and a message.
            .with_lanes(4)
    };
    let extended = |kind: &'static str, wide: [&'static str; 2]| {
        note(KindDecl::new(kind))
            .with_fields(vec![field("by", FieldType::Text { max: 32 })])
            .with_labels(vec![
                label().text(wide[0]).field(BY).text(wide[1]),
                label().text("Clock stretched by ").field(BY),
                label().text("Clock stretched"),
                label().text("Stretched"),
            ])
    };
    let mut count = part("count", "count", 8);
    count.fields[0].notation = Some(Notation::Decimal);
    let mut pec = part("pec", "PEC", 8);
    pec.fields.push(field("should be", word(8)));
    let wrong = label().text("PEC ").field(VALUE);
    pec.labels
        .insert(0, wrong.text(", should be ").field(RIGHT));
    Schema::new(vec![
        KindDecl::new("message")
            .with_fields(vec![
                field("address", word(7)),
                field("protocol", names(&PROTOCOLS)),
                field("could be", FieldType::Text { max: 256 }),
                field("command", word(8)),
                field("written", FieldType::Bits { max: 64 }),
                field("read", FieldType::Bits { max: 64 }),
                field("moved", FieldType::Text { max: 64 }),
                field("from", word(7)),
                field("PEC", names(&CHECKS)),
                field("last byte", names(&LAST_BYTES)),
                field("refused", names(&REFUSALS)),
                field("direction", names(&i2c::DIRECTIONS)),
            ])
            .with_links(vec![LinkDecl::new(
                "transfers",
                vec![LinkTo::Upstream(name("transfer"))],
            )])
            // Where the protocol isn't known, what the message could be or where it's refused comes
            // before any label that names the protocol.
            .with_labels(vec![
                command(to()).text(": ").field(COULD_BE),
                to().text(": ").field(COULD_BE),
                command(to()).text(": ").field(REFUSED),
                to().text(": ").field(REFUSED),
                command(by()).text(": ").field(MOVED),
                by().text(": ").field(MOVED),
                command(by()),
                by(),
            ]),
        part("command", "command", 8),
        count,
        in_message("data")
            .with_fields(vec![field("data", FieldType::Bits { max: 64 })])
            .with_labels(vec![
                label().text("data 0x").field(VALUE),
                label().text("0x").field(VALUE),
            ]),
        in_message("block")
            .with_fields(vec![
                field("bytes", FieldType::Bits { max: 256 }),
                field("shown", FieldType::Text { max: 128 }),
            ])
            .with_labels(vec![label().field(SHOWN)])
            .with_text(VALUE),
        part("device", "device", 7),
        pec,
        note(KindDecl::error("wrong-pec"))
            .with_parents(["message"])
            .with_read_as("message")
            .with_labels(vec![label().text("Wrong PEC")]),
        note(KindDecl::error("timeout"))
            .with_measure(Measure::Duration, "SCL")
            .with_labels(vec![
                label().text("Clock low past the time-out"),
                label().text("Time-out"),
            ]),
        extended(
            "extended",
            [
                "Clock stretched by ",
                " in this message: over the 25 ms of a target",
            ],
        ),
        extended(
            "byte-extended",
            [
                "Clock stretched by ",
                " in this byte: over the 10 ms of a controller",
            ],
        ),
    ])
    .with_reasons([
        "its last byte may be a packet error code or data, which the setting pec says",
        "its first byte moved may be a block's count or data, which the setting blocks says",
        "a device doesn't acknowledge it to its end, so more may have been to come",
        "SCL stays low past the time-out in its last byte, so more may have been to come",
        "it may be the end of a message that began before the input did",
        "what is known of the lines ends before its STOP, so more may have been to come",
        "the bus goes free with no STOP, so more may have been to come",
        "no device answers the alert response address",
        "it has no whole address",
    ])
    .with_causes(["the bus goes free with no STOP"])
    .with_rows(["messages", "parts", "notes"])
}

pub fn factory() -> Factory {
    Factory::items::<Smbus>()
}

/// The CRC-8 of a PEC, `crc` so far and then `byte` (6.4.1.3).
fn pec(crc: u8, byte: u8) -> u8 {
    (0..8).fold(crc ^ byte, |c, _| {
        c << 1 ^ if c >> 7 == 1 { 0x07 } else { 0 }
    })
}

/// A byte after an address, by where I2C has it and the rise that reads its first bit.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Byte {
    value: u8,
    start: Tick,
    rise: Tick,
    end: Tick,
}

/// One of a message's transfers.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Half {
    read: bool,
    bytes: Vec<Byte>,
    /// How many bytes come before the first that isn't acknowledged, the address among them. That
    /// refuses a write, and ends a read where it's a byte after the address.
    nack: Option<usize>,
}

/// A stretch whose extensions count together: a byte with its acknowledge, or from the last
/// acknowledge to what ends the transfer (4.2.3).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Stretch {
    start: Tick,
    end: Tick,
    extended: Tick,
    /// What cut it or a low of it.
    cut: Option<CutBy>,
    /// Whether a low of it is a time-out, or of the byte just before it: a controller may end that
    /// byte before it stops (4.2.2).
    timed_out: bool,
}

impl Stretch {
    fn new(item: &Got<'_>, timed_out: bool) -> Self {
        Self {
            start: item.start(),
            end: item.end().unwrap_or(item.start()),
            extended: 0,
            cut: item.cut(),
            timed_out,
        }
    }
}

/// A message under way.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Message {
    /// Its START.
    start: Tick,
    /// Whether a message surely begins there: the bus was free before it.
    first: bool,
    address: Option<u8>,
    halves: Vec<Half>,
    transfers: Vec<Id>,
    /// Something in it is in no protocol. Its bytes aren't kept from there on.
    foreign: bool,
    extended: Tick,
    stretch: Option<Stretch>,
}

/// What the bus so far leaves.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Bus {
    /// Whether the last message was seen to end.
    free: bool,
    message: Option<Message>,
}

/// The time both lines are high past which the bus is free (5.1.3).
const IDLE: Time = Time::us(50);

/// The lengths that SCL's lows are held to, in ticks.
struct Limits {
    timeout: Tick,
    target: Tick,
    controller: Tick,
    period: Tick,
    idle: Tick,
}

/// A setting that names a choice, and what it lists.
struct Chosen {
    choice: usize,
    listed: Vec<i64>,
}

impl Chosen {
    /// Whether it says so of `what`. None where it says nothing.
    fn of(&self, what: i64) -> Option<bool> {
        match self.choice {
            NONE => Some(false),
            LISTED => Some(self.listed.contains(&what)),
            ALL => Some(true),
            _ => None,
        }
    }
}

/// SMBus, with its settings.
pub struct Smbus {
    pecs: Chosen,
    blocks: Chosen,
    tick: TickLength,
    limits: Limits,
}

/// A protocol a message fits, with a PEC or without.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fit {
    protocol: u16,
    pec: bool,
}

/// What is known of a message's protocol.
enum Known {
    Follows(Fit),
    /// It doesn't show, for this reason, and these are those it fits.
    Unsaid(Reason, Vec<Fit>),
}

impl StackedDecoder for Smbus {
    type State = Bus;

    fn definition() -> Definition {
        Definition::new("smbus", 1, schema())
            .with_versions(2, 1)
            .with_inputs([UpstreamDecl::new("transfers", Mode::Parts)
                .from(["i2c"])
                .with_kinds(["transfer", "address", "byte", "held"])
                .with_fields("transfer", TRANSFER_READS)
                .with_fields("address", ADDRESS_READS)
                .with_fields("byte", BYTE_READS)
                .about("I2C's transfers, with their bytes and where SCL is held low.")])
            .with_settings(vec![
                SettingDecl::choice("pec", ["not said", "none", "listed", "all"], UNSAID)
                    .label("Packet error codes")
                    .about(
                        "Which devices' messages end in a packet error code, where a message reads \
                         either way. Not said names both ways.",
                    ),
                SettingDecl::list("pec_devices", 0..=0x7F, 128, vec![])
                    .label("Devices with codes")
                    .about(
                        "The 7-bit addresses of the devices whose messages end in a packet error \
                         code, where those are listed.",
                    )
                    .notation(Notation::Hex)
                    .entries("Device"),
                SettingDecl::choice("blocks", ["not said", "none", "listed"], UNSAID)
                    .label("Block commands")
                    .about(
                        "Which commands move a block after its count, where a message reads either \
                         way. Not said names both ways.",
                    ),
                SettingDecl::list("block_commands", 0..=0x7FFF, 256, vec![])
                    .label("Commands with blocks")
                    .about(
                        "The commands that move a block, where those are listed, each after its \
                         device's address: 0x0B20 is command 0x20 of device 0x0B.",
                    )
                    .notation(Notation::Hex)
                    .entries("Command"),
            ])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        let chosen = |choice, list| -> Result<Chosen, Refusal> {
            Ok(Chosen {
                choice: b.choice(choice)?,
                listed: b.list(list)?.to_vec(),
            })
        };
        let untold = "the recording doesn't say how long a tick is";
        let tick = b.tick().ok_or(untold)?;
        // Half a period of the slowest clock (table 2): longer ticks don't show it, nor a bus left free.
        if Time::from_ticks(1, tick).is_none_or(|t| t > IDLE) {
            let long = duration_scaled(1, Some(tick));
            return Err(format!(
                "a tick is {long} long, and SMBus's clock takes ticks of 50 µs or less, so capture \
                 faster"
            )
            .into());
        }
        let ticks = |t: Time| t.ticks(tick).ok_or(untold);
        Ok(Self {
            pecs: chosen(PECS, PEC_DEVICES)?,
            blocks: chosen(BLOCKS, BLOCK_COMMANDS)?,
            tick,
            limits: Limits {
                timeout: ticks(Time::ms(25))?,
                target: ticks(Time::ms(25))?,
                controller: ticks(Time::ms(10))?,
                period: ticks(Time::us(100))?,
                idle: ticks(IDLE)?,
            },
        })
    }

    fn start(&self, _: Option<Tick>) -> Bus {
        Bus::default()
    }

    fn take(&self, bus: &mut Bus, item: &Got<'_>, out: &mut Out<'_>) {
        let kind = item.id().kind;
        // A transfer comes as it opens, so that a message is held back from its START, before the
        // first byte. All else comes whole.
        if bus.message.is_none() && kind == i2c::TRANSFER {
            bus.message = Some(Message::new(item.start(), bus.free));
        }
        let Some(m) = &mut bus.message else { return };
        match kind {
            i2c::ADDRESS => {
                self.begins(m, item, out);
                m.address(item);
            }
            i2c::BYTE => {
                self.begins(m, item, out);
                m.byte(item);
            }
            i2c::HELD => self.held(m, item, out),
            _ => {}
        }
        let Some(end) = item.end().filter(|_| kind == i2c::TRANSFER) else {
            return;
        };
        self.stretched(m, out);
        if m.transfers.len() < 2 {
            m.transfers.push(item.id());
        }
        let left = self.left_free(m, item);
        let repeated = item.name(ENDED_BY) == Some(i2c::BY_START);
        if repeated && left.is_none() {
            return;
        }
        // Unless what is known of the lines ends here, which `cut` is told of next.
        bus.free = true;
        if let Some(m) = bus.message.take() {
            self.give(&m, left.unwrap_or(end), left.is_some(), item.cut(), out);
        }
    }

    /// I2C's last transfer closed where its input did, and its message with it.
    fn cut(&self, bus: &mut Bus, _: Cut, _: Tick, _: &mut Out<'_>) {
        *bus = Bus::default();
    }

    /// A message is given whole once it ends.
    fn holds(&self, bus: &Bus) -> Option<Tick> {
        bus.message.as_ref().map(|m| m.start)
    }
}

/// What it reads of each of I2C's kinds, each field by its place here.
const TRANSFER_READS: [&str; 1] = ["ended by"];
const ENDED_BY: usize = 0;
const ADDRESS_READS: [&str; 4] = ["address", "ack", "direction", "reserved"];
const ADDRESS: usize = 0;
const DIRECTION: usize = 2;
const RESERVED: usize = 3;
const BYTE_READS: [&str; 2] = ["data", "ack"];
const BYTE_DATA: usize = 0;
/// In both.
const ACK: usize = 1;

impl Message {
    fn new(start: Tick, first: bool) -> Self {
        Self {
            start,
            first,
            address: None,
            halves: vec![],
            transfers: vec![],
            foreign: false,
            extended: 0,
            stretch: None,
        }
    }

    /// An address: its first, or that of a read after a write to the same device. One that I2C has a
    /// use of its own for is none of SMBus's.
    fn address(&mut self, item: &Got<'_>) {
        // What input cuts short says nothing, and its transfer is cut as well.
        if item.cut().is_some() {
            return;
        }
        let address = item.word(ADDRESS).map(|a| a as u8);
        self.address = self.address.or(address);
        let read = item.name(DIRECTION) == Some(1);
        let goes_on = match &self.halves[..] {
            [] => true,
            [before] => !before.read && read && address == self.address,
            _ => false,
        };
        let Some(ack) = item.name(ACK) else {
            self.foreign = true;
            return;
        };
        if address.is_none() || item.name(RESERVED).is_some() || !goes_on {
            self.foreign = true;
            return;
        }
        self.halves.push(Half {
            read,
            bytes: vec![],
            nack: (ack == i2c::NOT_ACKED).then_some(0),
        });
    }

    fn byte(&mut self, item: &Got<'_>) {
        if item.cut().is_some() || self.foreign {
            return;
        }
        let byte = (item.word(BYTE_DATA), item.name(ACK), item.end());
        let (Some(half), (Some(value), Some(ack), Some(end))) = (self.halves.last_mut(), byte)
        else {
            // A START or a STOP before its ninth bit.
            self.foreign = true;
            return;
        };
        // A read goes no further than the byte that isn't acknowledged.
        if half.bytes.len() == MOST || half.read && half.nack.is_some() {
            self.foreign = true;
            return;
        }
        half.bytes.push(Byte {
            value: value as u8,
            start: item.start(),
            rise: item.id().anchor,
            end,
        });
        if ack == i2c::NOT_ACKED {
            half.nack.get_or_insert(half.bytes.len());
        }
    }

    /// Its bytes written and read, each None where it has no such transfer, without the last of all
    /// where that is a PEC, and the PEC. None where a PEC has no byte to be.
    fn moved(&self, pec: bool) -> Option<Moved<'_>> {
        let of = |read| {
            let half = self.halves.iter().find(|h| h.read == read);
            half.map(|h| &h.bytes[..])
        };
        let mut m = Moved {
            written: of(false),
            read: of(true),
            pec: None,
        };
        if pec {
            let last = m.read.as_mut().or(m.written.as_mut())?;
            let (sent, rest) = last.split_last()?;
            (*last, m.pec) = (rest, Some(sent));
        }
        Some(m)
    }

    /// The values of its bytes as they went, without the first where that is its `command`.
    fn after(&self, command: bool) -> Vec<u8> {
        let bytes = self.halves.iter().flat_map(|h| &h.bytes);
        bytes.skip(command.into()).map(|b| b.value).collect()
    }

    /// What its last byte should be to be right as a PEC.
    fn right(&self) -> u8 {
        let address = self.address.unwrap_or(0);
        let bytes = self.halves.iter().flat_map(|h| {
            let to = address << 1 | u8::from(h.read);
            std::iter::once(to).chain(h.bytes.iter().map(|b| b.value))
        });
        // The CRC before the last of them.
        let (before, _) = bytes.fold((0, 0), |(_, crc), b| (crc, pec(crc, b)));
        before
    }

    /// The first byte written to a device. One written to the host is none.
    fn command(&self) -> Option<&Byte> {
        let first = self.halves.first()?;
        first
            .bytes
            .first()
            .filter(|_| !first.read && self.address != Some(HOST))
    }

    fn last(&self) -> Option<&Byte> {
        self.halves.last()?.bytes.last()
    }
}

/// A message's bytes after its addresses.
#[derive(Clone, Copy)]
struct Moved<'a> {
    written: Option<&'a [Byte]>,
    read: Option<&'a [Byte]>,
    pec: Option<&'a Byte>,
}

/// Whether `bytes` are a count and as many bytes.
fn counted(bytes: &[Byte]) -> bool {
    matches!(bytes, [count, block @ ..] if usize::from(count.value) == block.len())
}

impl Moved<'_> {
    /// Each protocol of 6.5 with these lengths, and with this count where it has one.
    fn fits(&self) -> impl Iterator<Item = u16> + use<> {
        let sized = |n: usize, [byte, word, w32, w64]: [u16; 4]| match n {
            1 => Some(byte),
            2 => Some(word),
            4 => Some(w32),
            8 => Some(w64),
            _ => None,
        };
        let (plain, block) = match (self.written, self.read) {
            (Some([]), None) | (None, Some([])) => (self.pec.is_none().then_some(QUICK), None),
            (Some([_]), None) => (Some(SEND_BYTE), None),
            (None, Some([_])) => (Some(RECEIVE_BYTE), None),
            (Some([_, data @ ..]), None) => (
                sized(data.len(), [WRITE_BYTE, WRITE_WORD, WRITE_32, WRITE_64]),
                counted(data).then_some(BLOCK_WRITE),
            ),
            (Some([_]), Some(data)) => (
                sized(data.len(), [READ_BYTE, READ_WORD, READ_32, READ_64]),
                counted(data).then_some(BLOCK_READ),
            ),
            (Some([_, sent @ ..]), Some(got)) => (
                (sent.len() == 2 && got.len() == 2).then_some(PROCESS_CALL),
                // Their counts aside, 255 bytes at most (6.5.8).
                (counted(sent) && counted(got) && sent.len() + got.len() <= 2 + 255)
                    .then_some(BLOCK_CALL),
            ),
            _ => (None, None),
        };
        plain.into_iter().chain(block)
    }
}

/// Whether `protocol` moves blocks, each after its count.
fn blocks(protocol: u16) -> bool {
    matches!(protocol, BLOCK_WRITE | BLOCK_READ | BLOCK_CALL)
}

impl Smbus {
    /// A byte of `m` begins with `item`, and what came before it has all its lows.
    fn begins(&self, m: &mut Message, item: &Got<'_>, out: &mut Out<'_>) {
        self.stretched(m, out);
        m.stretch = Some(Stretch::new(item, false));
    }

    /// A low of SCL. I2C gives a byte's after the byte, and the one after the last byte last.
    fn held(&self, m: &mut Message, item: &Got<'_>, out: &mut Out<'_>) {
        let (start, end) = (item.start(), item.end().unwrap_or(item.start()));
        if m.stretch.is_none_or(|s| s.end <= start) {
            self.stretched(m, out);
            let timed_out = m.stretch.is_some_and(|s| s.timed_out);
            m.stretch = Some(Stretch::new(item, timed_out));
        }
        let Some(s) = &mut m.stretch else { return };
        s.cut = s.cut.or(item.cut());
        let limits = &self.limits;
        if end - start > limits.timeout {
            s.timed_out = true;
            out.item(TIMEOUT, start)
                .end(end, Status::Complete, item.cut());
            return;
        }
        let past = (end - start - limits.period).max(0);
        s.extended += past;
        m.extended += past;
    }

    /// Notes the stretch under way where its lows take too long, now that it has them all.
    fn stretched(&self, m: &mut Message, out: &mut Out<'_>) {
        if let Some(s) = &mut m.stretch
            && s.extended > self.limits.controller
        {
            let mut item = out.item(BYTE_EXTENDED, s.start);
            item.set(BY, &*duration_scaled(s.extended, Some(self.tick)));
            item.end(s.end, Status::Complete, s.cut);
            s.extended = 0;
        }
    }

    /// Where the bus was left free before the START that ends `transfer`, where that shows: SCL's
    /// rise at the end of a low held until then.
    fn left_free(&self, m: &Message, transfer: &Got<'_>) -> Option<Tick> {
        let low = m.stretch?;
        let falls = transfer.span(ENDED_BY)?.start;
        let repeated = transfer.name(ENDED_BY) == Some(i2c::BY_START);
        let rises = (repeated && low.start == falls).then_some(low.end)?;
        (transfer.end()? - rises > self.limits.idle).then_some(rises)
    }

    /// The protocols `m` fits, those that the settings choose where there are such. Where it may not
    /// be `whole`, it's no protocol's if the settings choose none.
    fn fits(&self, m: &Message, whole: bool) -> Vec<Fit> {
        // A read ends at a byte that isn't acknowledged (6.5.3).
        let unended = |h: &Half| h.read && !h.bytes.is_empty() && h.nack.is_none();
        if m.halves.iter().any(unended) {
            return vec![];
        }
        let mut fits: Vec<Fit> = [false, true]
            .into_iter()
            .filter_map(|pec| Some((pec, m.moved(pec)?)))
            .flat_map(|(pec, moved)| moved.fits().map(move |protocol| Fit { protocol, pec }))
            .collect();
        let mut choose = |said: Option<bool>, of: fn(&Fit) -> bool| {
            if let Some(said) = said
                && (!whole || fits.iter().any(|f| of(f) == said))
            {
                fits.retain(|f| of(f) == said);
            }
        };
        let address = m.address.unwrap_or(0);
        let coded = match address {
            DEFAULT => Some(true),
            _ => self.pecs.of(address.into()),
        };
        choose(coded, |f| f.pec);
        if let Some(command) = m.command() {
            let of = i64::from(address) << 8 | i64::from(command.value);
            choose(self.blocks.of(of), |f| blocks(f.protocol));
        }
        fits
    }

    /// What `m` follows, `short` saying why it may not be whole, where it may not.
    fn known(&self, m: &Message, short: Option<Reason>) -> Known {
        let follows = |protocol, pec| Known::Follows(Fit { protocol, pec });
        let not = follows(NOT_SMBUS, false);
        if m.foreign {
            return not;
        }
        if let Some(why) = short {
            return Known::Unsaid(why, vec![]);
        }
        let Some(first) = m.halves.first() else {
            return not;
        };
        // These two addresses have one protocol each, whose length says all.
        match (m.address, first.read, first.bytes.len(), first.nack) {
            (Some(ALERT), true, 0, Some(0)) | (Some(ALERT), true, 1, Some(1)) => {
                return follows(ALERT_RESPONSE, false);
            }
            (Some(ALERT), true, 2, Some(2)) => return follows(ALERT_RESPONSE, true),
            (Some(ALERT), ..) => return not,
            (Some(HOST), false, 3, None | Some(3)) if m.halves.len() == 1 => {
                return follows(HOST_NOTIFY, false);
            }
            (Some(HOST), false, 0..3, _) if m.halves.len() == 1 => {}
            (Some(HOST), ..) => return not,
            _ => {}
        }
        let refused = |h: &&Half| h.nack.is_some_and(|n| !h.read || n == 0);
        let refused = m.halves.iter().find(refused);
        let why = if refused.is_some() {
            Some(CUT_SHORT)
        } else if m.stretch.is_some_and(|s| s.timed_out) {
            Some(TIMED_OUT)
        } else {
            (first.read && !m.first).then_some(BEGUN_BEFORE)
        };
        // A write refused before its last byte is longer than what the device took.
        let last = |h: &Half| m.halves.len() == 1 && h.nack == Some(h.bytes.len());
        let fits =
            if m.address == Some(HOST) || refused.is_some_and(|h| !last(h) || h.bytes.is_empty()) {
                vec![]
            } else {
                self.fits(m, why.is_none())
            };
        if let Some(why) = why {
            return Known::Unsaid(why, fits);
        }
        match fits[..] {
            [] => not,
            [only] => Known::Follows(only),
            [one, ..] => {
                let same = fits.iter().all(|f| f.pec == one.pec);
                Known::Unsaid(if same { COUNT_UNSAID } else { PEC_UNSAID }, fits)
            }
        }
    }

    /// Gives `m`, which ends at `end`: with a STOP, by input's `cut`, or with the bus `left` free.
    fn give(&self, m: &Message, end: Tick, left: bool, cut: Option<CutBy>, out: &mut Out<'_>) {
        let short = match cut {
            Some(_) => Some(INPUT_ENDS),
            None => left.then_some(LEFT_FREE),
        };
        let known = self.known(m, short);
        let mut item = out.item(MESSAGE, m.start);
        let id = item.id();
        for &transfer in &m.transfers {
            item.link(TRANSFERS, Ref::Upstream(transfer));
        }
        match m.address {
            Some(address) => item.set(TO, Val::Word(address.into())),
            None => item.set(TO, NO_ADDRESS),
        };
        let refused = match known {
            Known::Follows(fit) if matches!(fit.protocol, ALERT_RESPONSE | NOT_SMBUS) => None,
            _ => refusal(m),
        };
        if let Some(what) = refused {
            item.set(REFUSED, Val::Name(what));
        }
        let command = match known {
            Known::Follows(Fit {
                protocol: NOT_SMBUS,
                ..
            }) => None,
            _ => m.command(),
        };
        if let Some(command) = command {
            item.set(SENT_COMMAND, Val::Word(command.value.into()));
        }
        match known {
            Known::Unsaid(why, fits) => {
                item.set(PROTOCOL, why);
                if let Some(text) = could_be(why, &fits) {
                    let after = m.after(command.is_some());
                    let joined = if fits.is_empty() { ", " } else { ", as " };
                    let bytes = match after.len() {
                        0 => String::new(),
                        of => i2c::shown(after, of as u64) + joined,
                    };
                    item.set(COULD_BE, &*(bytes + &text));
                }
                if fits.iter().any(|f| f.pec) {
                    let right = m.last().is_some_and(|b| b.value == m.right());
                    item.set(LAST_BYTE, Val::Name((!right).into()));
                }
                drop(item);
                // What input cut may go on as nothing of SMBus's, and then has no command.
                if let Some(command) = command.filter(|_| cut.is_none()) {
                    word(COMMAND, command, command.value, id, out);
                }
            }
            Known::Follows(fit) => {
                item.set(PROTOCOL, Val::Name(fit.protocol));
                drop(item);
                if fit.protocol != NOT_SMBUS {
                    follow(m, fit, command, id, out);
                }
            }
        }
        self.end(m, id, end, left, cut, out);
    }

    /// Closes message `id` at `end`, noting its clock where that's stretched for too long in all.
    fn end(
        &self,
        m: &Message,
        id: Id,
        end: Tick,
        left: bool,
        cut: Option<CutBy>,
        out: &mut Out<'_>,
    ) {
        if m.extended > self.limits.target {
            let mut item = out.item(EXTENDED, m.start);
            item.set(BY, &*duration_scaled(m.extended, Some(self.tick)));
            item.end(end, Status::Complete, cut);
        }
        let status = match left {
            true => Status::Incomplete(NO_STOP),
            false => Status::Complete,
        };
        out.again(id).end(end, status, cut);
    }
}

/// What `m`, message `id`, moves by the protocol `fit`: the message's fields for it, and its parts.
fn follow(m: &Message, fit: Fit, command: Option<&Byte>, id: Id, out: &mut Out<'_>) {
    let Some(moved) = m.moved(fit.pec) else {
        return;
    };
    let (written, read) = (moved.written.unwrap_or(&[]), moved.read.unwrap_or(&[]));
    // What a device says it is, in place of a command or of data.
    let (device, written, read) = match (fit.protocol, written, read) {
        (HOST_NOTIFY, [from, status @ ..], _) => (Some(from), status, read),
        (ALERT_RESPONSE, _, [from, ..]) => (Some(from), written, &[][..]),
        (_, [_, data @ ..], _) => (None, data, read),
        _ => (None, written, read),
    };
    // The bit after its address says nothing (6.5.9, A.2).
    let device = device.map(|byte| (byte, byte.value >> 1));
    let right = m.right();

    let mut item = out.again(id);
    let check = match moved.pec {
        Some(sent) if sent.value == right => PEC_RIGHT,
        Some(_) => PEC_WRONG,
        None => NO_PEC,
    };
    item.set(CHECK, Val::Name(check));
    for (field, bytes) in [(WRITTEN, written), (READ, read)] {
        if !bytes.is_empty() && !blocks(fit.protocol) {
            let of: Vec<u8> = bytes.iter().map(|b| b.value).collect();
            item.set(field, Val::Bits(&of, 8 * of.len() as u32));
        }
    }
    if let Some((_, from)) = device {
        item.set(FROM, Val::Word(from.into()));
    }
    let from = device.map_or(String::new(), |(_, from)| format!("from 0x{from:02X}"));
    let said = match fit.protocol {
        QUICK => {
            let read = m.halves.first().is_some_and(|h| h.read);
            item.set(DIR, Val::Name(read.into()));
            i2c::DIRECTIONS[usize::from(read)].to_owned()
        }
        ALERT_RESPONSE if device.is_none() => {
            item.set(FROM, NO_ALERT);
            "no device answers".to_owned()
        }
        ALERT_RESPONSE => from,
        HOST_NOTIFY => format!("{} {from}", hex(written)),
        BLOCK_WRITE => block_of(written),
        BLOCK_READ => block_of(read),
        BLOCK_CALL => format!("{} written, {} read", block_of(written), block_of(read)),
        PROCESS_CALL => format!("{}, then {}", hex(written), hex(read)),
        _ => hex(if read.is_empty() { written } else { read }),
    };
    // A Send Byte's one byte is its command.
    if !said.is_empty() {
        item.set(MOVED, &*said);
    }
    drop(item);

    if let Some(command) = command {
        word(COMMAND, command, command.value, id, out);
    }
    if let Some((byte, from)) = device {
        word(DEVICE, byte, from, id, out);
    }
    for bytes in [written, read] {
        match bytes {
            [] => {}
            [count, block @ ..] if blocks(fit.protocol) => {
                word(COUNT, count, count.value, id, out);
                for some in block.chunks(AT_ONCE) {
                    run(BLOCK, some, id, out);
                }
            }
            _ => run(DATA, bytes, id, out),
        }
    }
    let Some(sent) = moved.pec else { return };
    let mut item = out.anchored(PEC, sent.start, sent.rise).within(id);
    item.set(VALUE, Val::Word(sent.value.into()));
    if check == PEC_WRONG {
        item.set(RIGHT, Val::Word(right.into()));
    }
    item.close(sent.end);
    if check == PEC_WRONG {
        let note = out.anchored(WRONG_PEC, sent.start, sent.rise);
        note.within(id).close(sent.end);
    }
}

/// What a device doesn't acknowledge first of `m`.
fn refusal(m: &Message) -> Option<u16> {
    m.halves.iter().find_map(|h| match (h.read, h.nack?) {
        (false, 0) => Some(NO_ANSWER),
        (true, 0) if m.halves.len() == 1 => Some(NO_ANSWER),
        (true, 0) => Some(READ_UNANSWERED),
        (true, _) => None,
        (false, 1) if m.address != Some(HOST) => Some(COMMAND_REFUSED),
        (false, _) => Some(DATA_REFUSED),
    })
}

/// The protocols `fits`, and what else a message may be for the reason `why`, as text. None where the
/// labels say what refuses it.
fn could_be(why: Reason, fits: &[Fit]) -> Option<String> {
    let mut names: Vec<String> = (fits.iter())
        .map(|f| {
            let with = if f.pec { " with PEC" } else { "" };
            format!("{}{with}", PROTOCOLS[usize::from(f.protocol)])
        })
        .collect();
    let more = match why {
        PEC_UNSAID | COUNT_UNSAID => None,
        BEGUN_BEFORE => Some("the end of an earlier message"),
        CUT_SHORT if fits.is_empty() => None,
        _ if fits.is_empty() => Some("a message cut short"),
        _ => Some("a longer message cut short"),
    };
    names.extend(more.map(str::to_owned));
    let last = names.pop()?;
    Some(match &names[..] {
        [] => last,
        rest => format!("{} or {last}", rest.join(", ")),
    })
}

/// A value as the labels write it, its lowest byte sent first. Empty where it has none.
fn hex(bytes: &[Byte]) -> String {
    let digits: String = (bytes.iter().rev())
        .map(|b| format!("{:02X}", b.value))
        .collect();
    match bytes {
        [] => digits,
        _ => format!("0x{digits}"),
    }
}

/// How long a block is, after its count.
fn block_of(bytes: &[Byte]) -> String {
    match bytes.len().saturating_sub(1) {
        1 => "1 byte".to_owned(),
        n => format!("{n} bytes"),
    }
}

/// A part of message `id` that is one byte, whose value is `value`.
fn word(kind: KindId, at: &Byte, value: u8, id: Id, out: &mut Out<'_>) {
    let mut item = out.anchored(kind, at.start, at.rise).within(id);
    item.set(VALUE, Val::Word(value.into()));
    item.close(at.end);
}

/// A part of message `id` that is several.
fn run(kind: KindId, of: &[Byte], id: Id, out: &mut Out<'_>) {
    let [first, ..] = of else { return };
    let bytes: Vec<u8> = of.iter().map(|b| b.value).collect();
    let mut item = out.anchored(kind, first.start, first.rise).within(id);
    item.set(VALUE, Val::Bits(&bytes, 8 * bytes.len() as u32));
    if kind == BLOCK {
        item.set(SHOWN, &*shown(&bytes));
    }
    item.close(of[of.len() - 1].end);
}

/// A block's bytes as a reader wants them: as text where they're all printable ASCII, and otherwise
/// in hex, in the order they're sent.
fn shown(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) if bytes.iter().all(|b| (b' '..=b'~').contains(b)) => format!("\"{text}\""),
        _ => {
            let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02X}")).collect();
            hex.join(" ")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CRC-8's check value for this polynomial, from 0 and not inverted.
    #[test]
    fn a_pec_is_the_crc_8_of_its_polynomial() {
        assert_eq!(b"123456789".iter().fold(0, |c, &b| pec(c, b)), 0xF4);
    }
}
