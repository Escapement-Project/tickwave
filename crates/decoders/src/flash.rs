//! Serial NOR flash stacked on SPI: each transaction as the command it is, with its address, what it
//! moves and what a status it reads says; how long the flash is busy after a program or an erase; and
//! notes where it ignores a command or writes elsewhere than its address says.
//!
//! From two parts' documents: the W25Q128JV's, revision F, and the MX25U51245G's, revision 1.1. No
//! capture of a real flash has been read with this.
//!
//! **Which command** the first byte says. Three bytes stand for two commands, told apart by whether
//! anything follows: 0xAB releases the flash from power-down or reads its ID, 0x35 enters the
//! four-line mode of Macronix's and reads a status of Winbond's, and 0x38 enters Winbond's and
//! programs a page of Macronix's.
//!
//! **What follows it** is an address, a mode byte, dummy clocks and data, each as `COMMANDS` has them.
//! SPI gives dummy clocks as words like any others, so they are counted by the lines they came on.
//! Which words come on several lines is SPI's to say, by its setting for flash.
//!
//! **An address** has 3 bytes, or 4 after 0xB7 (up to 0xE9 or a reset), or 4 by the command itself. A
//! flash may have been set to 4 before the recording began: an erase shows it, since nothing but its
//! address follows it, and a setting says it otherwise.
//!
//! **Write Enable.** Every program, erase and write of a status needs 0x06 before it, and takes it
//! back once it's done (7.1.2 of the W25Q128JV's). Where neither the commands nor a status said which
//! it is, nothing is said of it.
//!
//! **Busy.** A program, an erase or a write of a status goes on after its select ends, for as long as
//! the status says so (7.1.1). The flash doesn't tell when it is done, so what is known is between the
//! last status that says busy and the first that doesn't.

use crate::{clock::duration_scaled, i2c, spi};
use escapement_tickwave_decode::{
    Bound, Cause, Cut, CutBy, Definition, Draft, Factory, FieldId, FieldType, Got, Id, KindDecl,
    KindId, Label, Measure, Mode, Notation, Out, Refusal, Schema, SettingDecl, SettingId,
    StackedDecoder, Status, Tick, TickLength, UpstreamDecl, Val, field, name,
};
use serde::{Deserialize, Serialize};

pub const COMMAND: KindId = KindId(0);
/// What follows a command's first byte: its address, its mode byte, its dummy clocks, up to 32 bytes
/// of data, and a status.
pub const ADDRESS: KindId = KindId(1);
pub const MODE: KindId = KindId(2);
pub const DUMMY: KindId = KindId(3);
pub const DATA: KindId = KindId(4);
pub const STATUS: KindId = KindId(5);
/// From the end of a program, an erase or a write of a status until the flash says it's done.
pub const BUSY: KindId = KindId(6);
/// The notes: a command that the flash ignores, for either reason; one sent while it may be busy; and a
/// program past its page's end.
pub const NOT_ENABLED: KindId = KindId(7);
pub const WRONG_END: KindId = KindId(8);
pub const WHILE_BUSY: KindId = KindId(9);
pub const WRAPPED: KindId = KindId(10);

/// `COMMAND`'s fields: which it is, its first byte, its address, and what it moves and what a status
/// it reads says, as its labels write them.
pub const WHICH: FieldId = FieldId(0);
pub const CODE: FieldId = FieldId(1);
pub const AT: FieldId = FieldId(2);
pub const MOVED: FieldId = FieldId(3);
pub const TOLD: FieldId = FieldId(4);

/// The one field of `ADDRESS`, `MODE` and `STATUS`, and the first of `DATA`.
pub const VALUE: FieldId = FieldId(0);
/// `DATA`'s bytes as its labels write them, and the address of the first.
pub const SHOWN: FieldId = FieldId(1);
pub const FROM: FieldId = FieldId(2);
/// What a status says, as its labels write it.
pub const SAYS: FieldId = FieldId(1);
/// How long the flash was busy, as `BUSY`'s labels write it.
pub const TOOK: FieldId = FieldId(0);
/// How many bytes a program goes past its page's end.
pub const PAST: FieldId = FieldId(0);

/// Why a busy flash isn't seen to be done, and why a command is cut.
pub const NEVER_ASKED: Cause = Cause(0);

pub const SETTING_ADDRESS: SettingId = SettingId(0);
pub const SETTING_PAGE: SettingId = SettingId(1);
const BY_COMMANDS: usize = 0;
const FOUR: usize = 2;

/// The most bytes of data in one item.
const AT_ONCE: usize = 32;

/// How long a command's address is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Address {
    None,
    /// As the flash is set.
    Set,
    Three,
    Four,
}

/// Which way a command's data goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Data {
    None,
    Sent,
    Answered,
    /// A status, each byte of it anew.
    Status,
}

/// What a command does to what is known of the flash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    Nothing,
    Enables,
    Disables,
    /// Programs, erases or writes a status: it needs Write Enable, and the flash is busy after it.
    Writes,
    /// The same, with nothing but its address after it.
    Erases,
    /// The same for a page of the array.
    Programs,
    Addresses(bool),
    Resets,
}

struct Command {
    code: u8,
    name: &'static str,
    /// What it is where nothing follows its code.
    alone: Option<&'static str>,
    address: Address,
    /// Whether a mode byte follows the address, and the dummy clocks after that.
    mode: bool,
    dummy: u8,
    data: Data,
    does: Does,
}

const fn command(
    code: u8,
    name: &'static str,
    address: Address,
    dummy: u8,
    data: Data,
    does: Does,
) -> Command {
    Command {
        code,
        name,
        alone: None,
        address,
        mode: false,
        dummy,
        data,
        does,
    }
}

impl Command {
    const fn or(self, alone: &'static str) -> Self {
        Self {
            alone: Some(alone),
            ..self
        }
    }

    const fn moded(self) -> Self {
        Self { mode: true, ..self }
    }
}

/// The commands, by the W25Q128JV's 8.1.2 and 8.1.3 and the MX25U51245G's tables 5 to 8, with the
/// dummy clocks each has unless the flash is set otherwise.
const COMMANDS: [Command; 58] = {
    use Address as A;
    use Data as D;
    use Does::*;
    [
        command(0x06, "Write Enable", A::None, 0, D::None, Enables),
        command(0x04, "Write Disable", A::None, 0, D::None, Disables),
        command(
            0x50,
            "Volatile Status Write Enable",
            A::None,
            0,
            D::None,
            Nothing,
        ),
        command(0x05, "Read Status", A::None, 0, D::Status, Nothing),
        command(0x35, "Read Status 2", A::None, 0, D::Answered, Nothing).or("Enter four-line mode"),
        command(0x15, "Read Status 3", A::None, 0, D::Answered, Nothing),
        command(0x01, "Write Status", A::None, 0, D::Sent, Writes),
        command(0x31, "Write Status 2", A::None, 0, D::Sent, Writes),
        command(0x11, "Write Status 3", A::None, 0, D::Sent, Writes),
        command(0x9F, "Read JEDEC ID", A::None, 0, D::Answered, Nothing),
        command(
            0x90,
            "Read Maker and Device ID",
            A::Three,
            0,
            D::Answered,
            Nothing,
        ),
        command(
            0x92,
            "Read Maker and Device ID",
            A::Three,
            0,
            D::Answered,
            Nothing,
        )
        .moded(),
        command(
            0x94,
            "Read Maker and Device ID",
            A::Three,
            4,
            D::Answered,
            Nothing,
        )
        .moded(),
        command(0xAB, "Read Device ID", A::Three, 0, D::Answered, Nothing).or("Release Power-down"),
        command(0x4B, "Read Unique ID", A::None, 32, D::Answered, Nothing),
        command(0x5A, "Read SFDP", A::Three, 8, D::Answered, Nothing),
        command(0x03, "Read", A::Set, 0, D::Answered, Nothing),
        command(0x13, "Read", A::Four, 0, D::Answered, Nothing),
        command(0x0B, "Fast Read", A::Set, 8, D::Answered, Nothing),
        command(0x0C, "Fast Read", A::Four, 8, D::Answered, Nothing),
        command(0x3B, "Dual Output Read", A::Set, 8, D::Answered, Nothing),
        command(0x3C, "Dual Output Read", A::Four, 8, D::Answered, Nothing),
        command(0xBB, "Dual I/O Read", A::Set, 0, D::Answered, Nothing).moded(),
        command(0xBC, "Dual I/O Read", A::Four, 0, D::Answered, Nothing).moded(),
        command(0x6B, "Quad Output Read", A::Set, 8, D::Answered, Nothing),
        command(0x6C, "Quad Output Read", A::Four, 8, D::Answered, Nothing),
        command(0xEB, "Quad I/O Read", A::Set, 4, D::Answered, Nothing).moded(),
        command(0xEC, "Quad I/O Read", A::Four, 4, D::Answered, Nothing).moded(),
        command(0x02, "Page Program", A::Set, 0, D::Sent, Programs),
        command(0x12, "Page Program", A::Four, 0, D::Sent, Programs),
        command(0x32, "Quad Page Program", A::Set, 0, D::Sent, Programs),
        command(0x38, "Quad Page Program", A::Set, 0, D::Sent, Programs).or("Enter four-line mode"),
        command(0x3E, "Quad Page Program", A::Four, 0, D::Sent, Programs),
        command(0x20, "Erase 4 KiB", A::Set, 0, D::None, Erases),
        command(0x21, "Erase 4 KiB", A::Four, 0, D::None, Erases),
        command(0x52, "Erase 32 KiB", A::Set, 0, D::None, Erases),
        command(0x5C, "Erase 32 KiB", A::Four, 0, D::None, Erases),
        command(0xD8, "Erase 64 KiB", A::Set, 0, D::None, Erases),
        command(0xDC, "Erase 64 KiB", A::Four, 0, D::None, Erases),
        command(0xC7, "Erase Chip", A::None, 0, D::None, Writes),
        command(0x60, "Erase Chip", A::None, 0, D::None, Writes),
        command(0x44, "Erase Security Register", A::Set, 0, D::None, Erases),
        command(
            0x42,
            "Program Security Register",
            A::Set,
            0,
            D::Sent,
            Programs,
        ),
        command(
            0x48,
            "Read Security Register",
            A::Set,
            8,
            D::Answered,
            Nothing,
        ),
        command(0x75, "Suspend", A::None, 0, D::None, Nothing),
        command(0xB0, "Suspend", A::None, 0, D::None, Nothing),
        command(0x7A, "Resume", A::None, 0, D::None, Nothing),
        command(0x30, "Resume", A::None, 0, D::None, Nothing),
        command(0xB9, "Power-down", A::None, 0, D::None, Nothing),
        command(0x66, "Enable Reset", A::None, 0, D::None, Nothing),
        command(0x99, "Reset", A::None, 0, D::None, Resets),
        command(
            0xB7,
            "Enter 4-byte addresses",
            A::None,
            0,
            D::None,
            Addresses(true),
        ),
        command(
            0xE9,
            "Exit 4-byte addresses",
            A::None,
            0,
            D::None,
            Addresses(false),
        ),
        command(0x77, "Set Burst with Wrap", A::Three, 0, D::Sent, Nothing),
        command(0x7E, "Lock All Blocks", A::None, 0, D::None, Nothing),
        command(0x98, "Unlock All Blocks", A::None, 0, D::None, Nothing),
        command(0x36, "Lock Block", A::Set, 0, D::None, Nothing),
        command(0x39, "Unlock Block", A::Set, 0, D::None, Nothing),
    ]
};

/// Those a busy flash takes: it reads its status and can be suspended (7.1.1).
const TAKEN_BUSY: [u8; 8] = [0x05, 0x35, 0x15, 0x75, 0xB0, 0x66, 0x99, 0x7A];

/// The names of `COMMANDS`, each once, in their order.
fn names() -> Vec<&'static str> {
    let mut all: Vec<&'static str> = vec![];
    for name in COMMANDS.iter().flat_map(|c| [Some(c.name), c.alone]) {
        if let Some(name) = name.filter(|n| !all.contains(n)) {
            all.push(name);
        }
    }
    all
}

pub fn schema() -> Schema {
    let label = Label::default;
    let word = |bits| FieldType::Word { bits };
    let part = |kind| KindDecl::new(kind).with_parents(["command"]).with_row(1);
    let noted = |kind: &'static str, says: [&'static str; 2]| {
        KindDecl::error(kind)
            .with_parents(["command"])
            .with_read_as("command")
            .with_row(3)
            .with_lanes(3)
            .with_labels(says.map(|s| label().text(s)).to_vec())
    };
    let which = || label().field(WHICH);
    // Of 3 bytes or of 4.
    let address = || FieldType::Bits { max: 32 };
    Schema::new(vec![
        KindDecl::new("command")
            .with_fields(vec![
                field(
                    "command",
                    FieldType::Name(names().into_iter().map(name).collect()),
                ),
                field("code", word(8)),
                field("address", address()),
                field("moved", FieldType::Text { max: 96 }),
                field("says", FieldType::Text { max: 64 }),
            ])
            .with_labels(vec![
                which().text(": ").field(TOLD),
                label().field(TOLD),
                which().text(" 0x").field(AT).text(", ").field(MOVED),
                which().text(" 0x").field(AT),
                which().text(", ").field(MOVED),
                which(),
                label().text("Command ").field(CODE).text(", ").field(MOVED),
                label().text("Command ").field(CODE),
            ]),
        part("address")
            .with_fields(vec![field("address", address())])
            .with_labels(vec![
                label().text("address 0x").field(VALUE),
                label().text("0x").field(VALUE),
            ]),
        part("mode")
            .with_fields(vec![field("mode", word(8))])
            .with_labels(vec![
                label().text("mode ").field(VALUE),
                label().field(VALUE),
            ]),
        part("dummy").with_labels(vec![label().text("dummy clocks"), label().text("dummy")]),
        part("data")
            .with_fields(vec![
                field("bytes", FieldType::Bits { max: 256 }),
                field("shown", FieldType::Text { max: 128 }),
                field("from", address()),
            ])
            .with_labels(vec![
                label().text("0x").field(FROM).text(": ").field(SHOWN),
                label().field(SHOWN),
            ])
            .with_text(VALUE),
        part("status")
            .with_fields(vec![
                field("status", word(8)),
                field("says", FieldType::Text { max: 64 }),
            ])
            .with_labels(vec![
                label().field(VALUE).text(": ").field(SAYS),
                label().field(SAYS),
                label().field(VALUE),
            ]),
        KindDecl::new("busy")
            .with_row(2)
            .with_fields(vec![field("took", FieldType::Text { max: 64 })])
            .with_measure(Measure::Duration, "CS")
            .with_labels(vec![
                label().text("Busy ").field(TOOK),
                label().text("Busy"),
            ]),
        noted(
            "not-enabled",
            ["Ignored: no Write Enable before it", "No Write Enable"],
        ),
        noted(
            "wrong-end",
            [
                "Ignored: its select doesn't end with its last byte",
                "Select ends wrong",
            ],
        ),
        noted(
            "while-busy",
            ["Sent though the last status said busy", "Sent while busy"],
        ),
        KindDecl::new("wrapped")
            .with_parents(["command"])
            .with_row(3)
            .with_fields(vec![field("past", word(32)).in_notation(Notation::Grouped)])
            .with_labels(vec![
                label()
                    .text("Past the page's end by ")
                    .field(PAST)
                    .text(", written from its start"),
                label().text("Past the page's end by ").field(PAST),
                label().text("Past the page's end"),
            ]),
    ])
    .with_causes(["no status that says it's done was read before the next command"])
    .with_rows(["commands", "parts", "busy", "notes"])
    // A command, and what one before it left going on.
    .with_open_at_most(2)
}

pub fn factory() -> Factory {
    Factory::items::<Flash>()
}

/// A byte of a transaction, on whichever lines.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Byte {
    value: u8,
    start: Tick,
    /// The clock edge that samples its first bit.
    first: Tick,
    end: Tick,
    cut: Option<CutBy>,
}

impl Byte {
    fn of(item: &Got<'_>) -> Option<Self> {
        Some(Self {
            value: item.word(WORD_DATA)? as u8,
            start: item.start(),
            first: item.id().anchor,
            end: item.end()?,
            cut: item.cut(),
        })
    }
}

/// A command under way.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Open {
    id: Id,
    start: Tick,
    /// Its place in `COMMANDS`, or none that is known here.
    which: Option<usize>,
    /// The bytes of its head since the last part given, the address's all along.
    head: Vec<Byte>,
    /// The words that its head takes, once a word after the address says on how many lines.
    until: Option<u64>,
    /// And how many bytes it has.
    address: Option<(u32, usize)>,
    /// Bytes of data not given yet, how many there were in all, and the first of them.
    data: Vec<Byte>,
    moved: u64,
    first: Vec<u8>,
    /// What the last status read in it says.
    status: Option<u8>,
    /// Its select ends inside a byte, or after bytes that are none of it.
    left: bool,
}

/// What a program, an erase or a write of a status left going on.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Going {
    id: Id,
    since: Tick,
    /// The end of the last status that said busy.
    busy: Option<Tick>,
}

/// What is known of the flash.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Known {
    /// A transaction whose first word isn't there yet.
    waits: Option<Tick>,
    open: Option<Open>,
    enabled: Option<bool>,
    four: bool,
    going: Option<Going>,
    /// The last status read said busy.
    busy: bool,
}

/// Serial flash, with its settings.
pub struct Flash {
    address: usize,
    page: u32,
    tick: Option<TickLength>,
}

/// What it reads of each of SPI's kinds, each field by its place here.
const WORD_READS: [&str; 2] = ["data", "place"];
const WORD_DATA: usize = 0;
const WORD_PLACE: usize = 1;
const WIDE_READS: [&str; 3] = ["data", "place", "lines"];
const WIDE_LINES: usize = 2;

impl StackedDecoder for Flash {
    type State = Known;

    fn definition() -> Definition {
        Definition::new("flash", 1, schema())
            .with_versions(1, 1)
            .with_inputs([UpstreamDecl::new("transactions", Mode::Parts)
                .from(["spi"])
                .with_kinds(["transaction", "mosi", "miso", "wide", "left-over"])
                .with_fields("transaction", [""; 0])
                .with_fields("mosi", WORD_READS)
                .with_fields("miso", WORD_READS)
                .with_fields("wide", WIDE_READS)
                .with_fields("left-over", [""; 0])
                .about("SPI's transactions, with the words on each line.")])
            .with_settings(vec![
                SettingDecl::choice(
                    "address",
                    ["by the commands", "3 bytes", "4 bytes"],
                    BY_COMMANDS,
                )
                .label("Addresses")
                .about(
                    "How long an address is. By the commands it has 3 bytes until the flash is \
                         set to 4, or an erase shows that it was before.",
                ),
                SettingDecl::int("page", 1..=1 << 16, 256)
                    .label("Page")
                    .about(
                        "How many bytes a page has: a program past its end goes on at its start.",
                    ),
            ])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        Ok(Self {
            address: b.choice(SETTING_ADDRESS)?,
            page: b.int(SETTING_PAGE)? as u32,
            tick: b.tick(),
        })
    }

    fn start(&self, _: Option<Tick>) -> Known {
        Known {
            four: self.address == FOUR,
            ..Known::default()
        }
    }

    fn take(&self, k: &mut Known, item: &Got<'_>, out: &mut Out<'_>) {
        match item.id().kind {
            spi::TRANSACTION => {
                let Some(end) = item.end() else {
                    k.waits = Some(item.start());
                    return;
                };
                k.waits = None;
                if let Some(o) = k.open.take() {
                    self.close(k, o, end, item.cut(), out);
                }
            }
            spi::LEFT_OVER => {
                if let Some(o) = &mut k.open {
                    o.left = true;
                }
            }
            kind => {
                let (Some(byte), Some(place)) = (Byte::of(item), item.word(WORD_PLACE)) else {
                    return;
                };
                let lines = match kind {
                    spi::WIDE => item.word(WIDE_LINES).unwrap_or(1),
                    _ => 1,
                };
                if let Some(start) = k.waits.filter(|_| place == 1 && kind != spi::ANSWERED) {
                    k.waits = None;
                    k.open = Some(self.opens(k, start, byte, out));
                    return;
                }
                let four = k.four;
                if let Some(o) = &mut k.open {
                    o.word(kind, byte, place, lines, four, out);
                }
            }
        }
    }

    /// SPI's last transaction closed where its input did, and its command with it.
    fn cut(&self, k: &mut Known, cut: Cut, _: Tick, out: &mut Out<'_>) {
        if let Some(going) = k.going {
            let mut item = out.again(going.id);
            self.at_least(going, &mut item);
            item.end(cut.at, Status::Complete, Some(cut.by));
        }
        *k = self.start(None);
    }

    fn holds(&self, k: &Known) -> Option<Tick> {
        k.open.as_ref().map(|o| o.start).or(k.waits)
    }
}

impl Command {
    /// How many bytes its address has, where the flash is set to `four` or not.
    fn address(&self, four: bool) -> usize {
        match self.address {
            Address::None => 0,
            Address::Set if four => 4,
            Address::Set | Address::Three => 3,
            Address::Four => 4,
        }
    }
}

/// An address of so many bytes, the lowest first in `le`.
fn address(le: &[u8; 4], bytes: usize) -> Val<'_> {
    Val::Bits(&le[..bytes], 8 * bytes as u32)
}

/// Bytes as a reader wants them: as text where they're all printable ASCII, and otherwise in hex.
fn shown(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) if bytes.iter().all(|b| (b' '..=b'~').contains(b)) => format!("\"{text}\""),
        _ => {
            let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02X}")).collect();
            hex.join(" ")
        }
    }
}

/// What the first status says: whether the flash is busy and, where it isn't, takes a write.
fn says(status: u8) -> &'static str {
    match status & 3 {
        0 => "ready",
        2 => "ready, write enabled",
        _ => "busy",
    }
}

impl Open {
    fn is(&self) -> Option<&'static Command> {
        self.which.map(|i| &COMMANDS[i])
    }

    /// A word of it after the first: byte `place` of `kind`, on so many `lines`.
    fn word(
        &mut self,
        kind: KindId,
        byte: Byte,
        place: u64,
        lines: u64,
        four: bool,
        out: &mut Out<'_>,
    ) {
        let Some(c) = self.is() else {
            self.moved = self.moved.max(place - 1);
            return;
        };
        let after = place - 1;
        // An erase's address is all that follows it, however long: it's given once that shows.
        let long = match c.does {
            Does::Erases => u64::MAX,
            _ => c.address(four) as u64,
        };
        if after <= long {
            if kind != spi::ANSWERED && self.head.len() < 5 {
                self.head.push(byte);
                if after == long {
                    self.address(None, out);
                }
            }
            return;
        }
        let modes = u64::from(c.mode);
        if after <= long + modes {
            if kind != spi::ANSWERED {
                let mut item = out.anchored(MODE, byte.start, byte.first).within(self.id);
                item.set(VALUE, Val::Word(byte.value.into()));
                item.end(byte.end, Status::Complete, byte.cut);
            }
            return;
        }
        let until = *self
            .until
            .get_or_insert(long + modes + u64::from(c.dummy) * lines / 8);
        if after <= until {
            if kind != spi::ANSWERED {
                self.head.push(byte);
                if after == until {
                    self.dummy(out);
                }
            }
            return;
        }
        let mine = match c.data {
            Data::None => false,
            Data::Sent => kind != spi::ANSWERED,
            Data::Answered | Data::Status => kind != spi::SENT,
        };
        if mine {
            self.data(c, byte, out);
        }
    }

    /// Gives its address: whole, or what there is of it where input was `cut`.
    fn address(&mut self, cut: Option<CutBy>, out: &mut Out<'_>) {
        let bytes = std::mem::take(&mut self.head);
        let (Some(first), Some(last)) = (bytes.first(), bytes.last()) else {
            return;
        };
        let value = bytes.iter().fold(0, |v, b| v << 8 | u32::from(b.value));
        self.address = Some((value, bytes.len()));
        let mut item = out
            .anchored(ADDRESS, first.start, first.first)
            .within(self.id);
        item.set(VALUE, address(&value.to_le_bytes(), bytes.len()));
        item.end(last.end, Status::Complete, last.cut.or(cut));
        let mut item = out.again(self.id);
        item.set(AT, address(&value.to_le_bytes(), bytes.len()));
    }

    fn dummy(&mut self, out: &mut Out<'_>) {
        let bytes = std::mem::take(&mut self.head);
        if let (Some(first), Some(last)) = (bytes.first(), bytes.last()) {
            let item = out
                .anchored(DUMMY, first.start, first.first)
                .within(self.id);
            item.end(last.end, Status::Complete, last.cut);
        }
    }

    fn data(&mut self, c: &Command, byte: Byte, out: &mut Out<'_>) {
        self.moved += 1;
        if self.first.len() < i2c::SHOWN_AT_MOST {
            self.first.push(byte.value);
        }
        if c.data == Data::Status {
            self.status = Some(byte.value);
            let mut item = out.anchored(STATUS, byte.start, byte.first).within(self.id);
            item.set(VALUE, Val::Word(byte.value.into()));
            item.set(SAYS, says(byte.value));
            item.end(byte.end, Status::Complete, byte.cut);
            return;
        }
        self.data.push(byte);
        if self.data.len() == AT_ONCE {
            self.give(None, out);
        }
    }

    /// Gives the data it has: all there is of it, or up to where input was `cut`.
    fn give(&mut self, cut: Option<CutBy>, out: &mut Out<'_>) {
        let bytes = std::mem::take(&mut self.data);
        let (Some(first), Some(last)) = (bytes.first(), bytes.last()) else {
            return;
        };
        let values: Vec<u8> = bytes.iter().map(|b| b.value).collect();
        let mut item = out.anchored(DATA, first.start, first.first).within(self.id);
        item.set(VALUE, Val::Bits(&values, 8 * values.len() as u32));
        item.set(SHOWN, &*shown(&values));
        if let Some((at, bytes)) = self.address {
            let before = self.moved - values.len() as u64;
            let from = at.wrapping_add(before as u32).to_le_bytes();
            item.set(FROM, address(&from, bytes));
        }
        item.end(last.end, Status::Complete, last.cut.or(cut));
    }
}

impl Flash {
    /// A command begins with its first byte.
    fn opens(&self, k: &mut Known, start: Tick, code: Byte, out: &mut Out<'_>) -> Open {
        let mut item = out.item(COMMAND, start);
        item.set(CODE, Val::Word(code.value.into()));
        let which = COMMANDS.iter().position(|c| c.code == code.value);
        // One that has two names says which once it's told.
        if let Some(c) = which.map(|i| &COMMANDS[i]).filter(|c| c.alone.is_none()) {
            item.set(WHICH, named(c.name));
        }
        // It isn't asked any more whether what went on before is done.
        let asks = TAKEN_BUSY.contains(&code.value);
        let id = item.id();
        drop(item);
        if let Some(going) = k.going.take_if(|_| !asks) {
            self.unasked(going, start, out);
        }
        Open {
            id,
            start,
            which,
            head: vec![],
            until: None,
            address: None,
            data: vec![],
            moved: 0,
            first: vec![],
            status: None,
            left: false,
        }
    }

    /// What went `on` until `at`, as far as anybody asked.
    fn unasked(&self, on: Going, at: Tick, out: &mut Out<'_>) {
        let mut item = out.again(on.id);
        self.at_least(on, &mut item);
        item.end(at, Status::Incomplete(NEVER_ASKED), None);
    }

    fn at_least(&self, on: Going, item: &mut Draft<'_>) {
        if let Some(busy) = on.busy {
            item.set(TOOK, &*format!("over {}", self.long(busy - on.since)));
        }
    }

    fn long(&self, ticks: Tick) -> String {
        duration_scaled(ticks, self.tick).to_string()
    }

    /// Command `o` ends at `end`, with its select or by input's `cut`.
    fn close(&self, k: &mut Known, mut o: Open, end: Tick, cut: Option<CutBy>, out: &mut Out<'_>) {
        let c = o.is();
        if let Some(c) = c.filter(|c| c.does == Does::Erases) {
            if o.head.len() > 4 {
                o.left = true;
                o.head.truncate(c.address(k.four));
            }
            let set = c.address == Address::Set && self.address == BY_COMMANDS;
            k.four |= set && o.head.len() == 4;
            o.address(cut, out);
        }
        o.give(cut, out);
        // Of two names, the one of a command that nothing follows.
        let alone = o.moved == 0 && o.address.is_none() && o.head.is_empty();
        let other = c.and_then(|c| c.alone).filter(|_| alone);
        let mut item = out.again(o.id);
        if let Some(c) = c.filter(|c| c.alone.is_some()) {
            item.set(WHICH, named(other.unwrap_or(c.name)));
        }
        if let Some(status) = o.status {
            item.set(TOLD, &*format!("0x{status:02X}, {}", says(status)));
        } else if o.moved > 0 {
            let s = if o.moved == 1 { "" } else { "s" };
            let mut moved = format!("{} byte{s}", o.moved);
            if !o.first.is_empty() {
                moved += ": ";
                moved += &i2c::shown(o.first.iter().copied(), o.moved);
            }
            item.set(MOVED, &*moved);
        }
        drop(item);
        let starts = match c.filter(|_| cut.is_none() && other.is_none()) {
            Some(c) => self.does(k, c, &o, end, out),
            None => false,
        };
        out.again(o.id).end(end, Status::Complete, cut);
        if starts {
            let id = out.item(BUSY, end).id();
            k.going = Some(Going {
                id,
                since: end,
                busy: None,
            });
        }
    }

    /// What `c`, command `o` whole at `end`, does to the flash, or why it's ignored. Whether the flash
    /// is busy from there.
    fn does(&self, k: &mut Known, c: &Command, o: &Open, end: Tick, out: &mut Out<'_>) -> bool {
        let writes = matches!(c.does, Does::Writes | Does::Erases | Does::Programs);
        if k.busy && !TAKEN_BUSY.contains(&c.code) {
            out.item(WHILE_BUSY, o.start).within(o.id).close(end);
            // It may have become ready since, unasked.
            (k.busy, k.enabled) = (false, None);
        }
        let ignored = if writes && o.left {
            Some(WRONG_END)
        } else if writes && k.enabled == Some(false) {
            Some(NOT_ENABLED)
        } else {
            None
        };
        if let Some(why) = ignored {
            out.item(why, o.start).within(o.id).close(end);
            return false;
        }
        if let Some(status) = o.status {
            self.told(k, status, end, out);
        }
        match c.does {
            Does::Enables => k.enabled = Some(true),
            Does::Disables => k.enabled = Some(false),
            Does::Addresses(four) if self.address == BY_COMMANDS => k.four = four,
            Does::Resets => {
                if let Some(going) = k.going {
                    self.unasked(going, end, out);
                }
                *k = self.start(None);
            }
            _ => {}
        }
        if let (Does::Programs, Some((at, _))) = (c.does, o.address) {
            let past = u64::from(at % self.page) + o.moved;
            if let Some(past @ 1..) = past.checked_sub(self.page.into()) {
                let mut item = out.item(WRAPPED, o.start).within(o.id);
                item.set(PAST, Val::Word(past));
                item.close(end);
            }
        }
        if writes {
            k.enabled = Some(false);
        }
        writes
    }

    /// A `status` was read by `at`.
    fn told(&self, k: &mut Known, status: u8, at: Tick, out: &mut Out<'_>) {
        k.busy = status & 1 == 1;
        if k.busy {
            if let Some(going) = &mut k.going {
                going.busy = Some(at);
            }
            return;
        }
        k.enabled = Some(status & 2 == 2);
        if let Some(going) = k.going.take() {
            let most = self.long(at - going.since);
            let took = match going.busy {
                Some(busy) => format!("{} to {most}", self.long(busy - going.since)),
                None => format!("at most {most}"),
            };
            let mut item = out.again(going.id);
            item.set(TOOK, &*took);
            item.close(at);
        }
    }
}

/// The value of `COMMAND`'s name.
fn named(of: &'static str) -> Val<'static> {
    let at = names().iter().position(|n| *n == of);
    Val::Name(at.unwrap_or(0) as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_command_is_there_once() {
        let mut codes: Vec<u8> = COMMANDS.iter().map(|c| c.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), COMMANDS.len());
    }
}
