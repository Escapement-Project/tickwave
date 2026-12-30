//! SPI: a clock, a select or none, and one to eight data lines. Each transaction from its select's
//! start to its end, or each run of clocks where there's no select, with the words on each line in
//! it, and a note where one ends inside a word or a clock isn't like the others.
//!
//! What a bus's parts do is from their documents alone, named where it matters. No capture of a real
//! bus has been read with this.
//!
//! **Which edge.** A bit is a data line's level at the clock edge that samples it. The four modes
//! come to two edges: 0 and 3 sample at the rise, 1 and 2 at the fall. The clock's level at rest
//! tells the two of a pair apart. Where no mode is given, the edge comes from the first changes of
//! the data, which the other edge launches (`Votes`). The controller's line decides, and a device's
//! only where that one doesn't say, since a device answers late. Where neither says, the rise is
//! assumed. That's settled once, where input begins, looking ahead along the first transactions, and
//! again after a gap.
//!
//! **Words.** A word is so many bits of a line, and comes over as many clocks. A bit lies from the
//! edge that launches it to the next. In modes 0 and 2 nothing launches a transaction's first bit but
//! the select, so it begins as long before its sample as the clock then keeps its level. A word there
//! ends at the clock's return to rest, and in modes 1 and 3 at its last sample.
//!
//! **Without a select**, a pause of 8 clocks ends a run of words. Where input begins without one, it
//! may begin inside a word, so the words up to the first pause are marked: their `start` is unknown.
//! A longer pause inside a word cuts it short, and what follows is a run of its own.
//!
//! **Several lines.** A bus of four or eight lines carries some words on one line and some on all of
//! them, and nothing on it says which (`Together`). Where they are read together, a clock gives a
//! bit of each line, the first line's the lowest, as serial flash has them (W25Q128JV, 8.2). A read
//! takes as many clocks as a word has bits either way, which hold one word of each line or as many
//! words as there are lines.
//!
//! **The lines past MISO** say where that changes, by `Together::Measured`: a controller holds them
//! still while it uses one or two (STM32H7, RM0433 23.3.4). A change before a transaction's first
//! sample is the bus being taken up, and one after a word's last is the next word's.
//!
//! Nothing is decoded before the select's first start, because nothing says where a word begins.

use escapement_tickwave_decode::{
    Bound, Cause, Cut, CutBy, Definition, Edge, Element, ElementType, Factory, FieldId, FieldType,
    Id, KindDecl, KindId, Label, LineSet, LinesDecl, LinesId, Measure, Notation, Out, PortDecl,
    Reason, Refusal, Role, Schema, SeqDecl, SeqId, SettingDecl, SettingId, Span, Status, Stop,
    Tick, Val, Wire, WireDecoder, field, grouped, name, seq,
};
use serde::{Deserialize, Serialize};

pub const SCK: u8 = 0;
pub const CS: u8 = 1;
/// The data lines, which are its next ports: MOSI, MISO, and IO2 to IO7.
pub const DATA_LINES: LinesId = LinesId(0);
pub const MOSI: u8 = 2;
pub const MISO: u8 = 3;

pub const TRANSACTION: KindId = KindId(0);
/// A word on MOSI, one on MISO, and one on several lines together.
pub const SENT: KindId = KindId(1);
pub const ANSWERED: KindId = KindId(2);
pub const WIDE: KindId = KindId(3);
/// The notes: bits left over where a transaction ends, and a clock unlike the others.
pub const LEFT_OVER: KindId = KindId(4);
pub const ODD_CLOCK: KindId = KindId(5);
/// The mode the bus is read in, over the first transaction read in it.
pub const MODE: KindId = KindId(6);

/// `TRANSACTION`'s first word, in the field of its size: the controller's, or the one on several
/// lines.
pub const FIRST: FieldId = FieldId(0);
pub const FIRST_SIZED: FieldId = FieldId(1);
/// How many whole words it has, as its labels write it. Its last word's `PLACE` is the number.
pub const MOVED: FieldId = FieldId(2);

/// A word's value: of 8 bits, or of any other size.
pub const DATA: FieldId = FieldId(0);
pub const SIZED: FieldId = FieldId(1);
/// Which of its transaction's words it is, the first 1.
pub const PLACE: FieldId = FieldId(2);
/// Given, and unknown, only where the word may begin inside one.
pub const START: FieldId = FieldId(3);
/// How many lines a `WIDE` word came on.
pub const ON_LINES: FieldId = FieldId(4);

/// A word's bits, or what its lines held at each clock.
pub const DATA_BITS: SeqId = SeqId(0);

pub const BITS_LEFT: FieldId = FieldId(0);
pub const HOW: FieldId = FieldId(0);
pub const SHORT: u16 = 0;
pub const PAUSED: u16 = 1;

/// `MODE`'s fields: the mode's number, where it's from, and the one the data fits, where that isn't
/// the one given.
pub const MODE_IS: FieldId = FieldId(0);
pub const MODE_FROM: FieldId = FieldId(1);
pub const MODE_FITS: FieldId = FieldId(2);
pub const GIVEN: u16 = 0;
pub const MEASURED: u16 = 1;
pub const ASSUMED: u16 = 2;
/// Given, and the data fits another.
pub const MISFIT: u16 = 3;

pub const CONTROLLER: Role = Role(0);
pub const DEVICE: Role = Role(1);

/// Why a word's value is unknown, and why its start is.
pub const CUT_SHORT: Reason = Reason(0);
pub const DOUBTFUL: Reason = Reason(1);

pub const SELECT_CUT: Cause = Cause(0);
pub const PAUSE_CUT: Cause = Cause(1);
pub const GAP_CUT: Cause = Cause(2);
pub const END_CUT: Cause = Cause(3);
pub const DENSE_CUT: Cause = Cause(4);

pub const SETTING_MODE: SettingId = SettingId(0);
pub const SETTING_TOGETHER: SettingId = SettingId(1);
pub const SETTING_BITS: SettingId = SettingId(2);
pub const SETTING_LSB_FIRST: SettingId = SettingId(3);
pub const SETTING_ACTIVE_HIGH: SettingId = SettingId(4);

/// The most bits in a word, and so the most clocks in a read.
const BITS_AT_MOST: usize = 32;

/// The commands of serial flash that go on to several lines: how many bytes come on MOSI alone, the
/// command the first of them, and how many lines the rest take. Their dummy clocks come out as words
/// like any others. From the W25Q128JV's (rev. C, 8.1), the MX25U51245G's (rev. 1.0, tables 5 and 6)
/// for addresses of 4 bytes, and the W25N01GV's (rev. G) for 0x34, which has 2. The last gives 0x32
/// 2 as well, where the first has 3, which are used here. A line past MISO that moves sooner says
/// more than the command does.
const COMMANDS: [(u8, u8, u8); 15] = [
    (0x3B, 4, 2),
    (0x3C, 5, 2),
    (0xBB, 1, 2),
    (0xBC, 1, 2),
    (0x92, 1, 2),
    (0x6B, 4, 4),
    (0x6C, 5, 4),
    (0x32, 4, 4),
    (0x34, 3, 4),
    (0xEB, 1, 4),
    (0xEC, 1, 4),
    (0x38, 1, 4),
    (0x3E, 1, 4),
    (0x94, 1, 4),
    (0x77, 1, 4),
];

/// Those that keep to one line each way, whatever the lines past MISO do.
const ONE_LINE: [u8; 12] = [
    0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x0B, 0x0C, 0x13, 0x15, 0x35, 0x9F,
];

/// The clocks without which a run ends, and the levels of one clock, for a run that has had no
/// whole clock yet.
const PAUSE: Tick = 8;
const LEVELS: Tick = 2;

/// The votes on the controller's line that settle the edge, and how far they are looked for: that
/// many on a device's, clocks, and edges of any line, which are fewer than a read may hold.
const ENOUGH: u32 = 16;
const ENOUGH_ANSWERED: u32 = 64;
const CLOCKS_AT_MOST: u32 = 1 << 12;
const EDGES_AT_MOST: u32 = 1 << 15;
/// The votes without which the data is not said to fit a mode other than the one given.
const TO_CONTRADICT: u32 = 4;

/// The bits of a word, called as they come with the highest first. With the lowest first, by the
/// setting, a word's value says so.
fn bits() -> SeqDecl {
    seq("data", ElementType::Bit).with_names(crate::HIGHEST_FIRST)
}

pub fn schema() -> Schema {
    let label = Label::default;
    let names = |of: &[&'static str]| FieldType::Name(of.iter().copied().map(name).collect());
    let sized = || FieldType::Bits {
        max: BITS_AT_MOST as u32,
    };
    let word = |kind: &'static str, row, data: SeqDecl| {
        KindDecl::new(kind)
            .with_parents(["transaction"])
            .with_row(row)
            .with_fields(vec![
                field("data", FieldType::Word { bits: 8 }),
                field("sized data", sized()),
                field("place", FieldType::Word { bits: 64 }).in_notation(Notation::Grouped),
                field("start", FieldType::Phase),
            ])
            .with_sequences(vec![data])
            .with_measure(Measure::Rate, "SCK")
            .with_labels(vec![label().field(DATA), label().text("0x").field(SIZED)])
            .with_text(DATA)
    };
    let mut wide = word("wide", 1, seq("data", ElementType::Lines(8)));
    (wide.fields).push(field("lines", FieldType::Word { bits: 8 }).in_notation(Notation::Decimal));
    wide.labels = [label().field(DATA), label().text("0x").field(SIZED)]
        .into_iter()
        .flat_map(|l| [l.clone().text(", on ").field(ON_LINES).text(" lines"), l])
        .collect();
    let note = |kind: &'static str, of, labels| {
        KindDecl::new(kind)
            .with_parents(["transaction"])
            .with_row(3)
            // The bits left over, and an odd clock among them.
            .with_lanes(2)
            .with_fields(vec![of])
            .with_labels(labels)
    };
    let mode = || label().text("Mode ").field(MODE_IS);
    Schema::new(vec![
        KindDecl::new("transaction")
            .with_fields(vec![
                field("first", FieldType::Word { bits: 8 }),
                field("sized first", sized()),
                field("moved", FieldType::Text { max: 32 }),
            ])
            .with_labels(vec![
                label().field(FIRST).text(", ").field(MOVED),
                label()
                    .text("0x")
                    .field(FIRST_SIZED)
                    .text(", ")
                    .field(MOVED),
                label().field(MOVED),
                label().field(FIRST),
                label().text("0x").field(FIRST_SIZED),
            ]),
        word("mosi", 1, bits()),
        word("miso", 2, bits()),
        wide,
        note(
            "left-over",
            field("bits", FieldType::Text { max: 16 }),
            vec![
                label().field(BITS_LEFT).text(" left over"),
                label().field(BITS_LEFT),
            ],
        ),
        note(
            "odd-clock",
            field("how", names(&["Short clock", "Clock paused"])),
            vec![label().field(HOW)],
        ),
        KindDecl::new("mode")
            .as_summary()
            .with_row(4)
            .with_fields(vec![
                field("mode", names(&["0", "1", "2", "3"])),
                field(
                    "from",
                    names(&["given", "measured", "assumed", "against the data"]),
                )
                .with_wrong(MISFIT),
                field("fits", names(&["0", "1", "2", "3"])),
            ])
            .with_labels(vec![
                (mode().text(", given; the data fits mode ")).field(MODE_FITS),
                mode().text(", ").field(MODE_FROM),
                mode(),
            ]),
    ])
    .with_roles(["controller", "device"])
    .with_reasons([
        "the word is cut short",
        "this may be the middle of a word: the clock hasn't paused for 8 clocks since the decoder \
         started or a gap, so connect the select or start the capture before the first clock",
    ])
    .with_causes([
        "the select ends inside it",
        "the clock pauses for over 8 clocks inside it",
        "a recording gap interrupts it",
        "the recording ends before its last bit",
        "the lines change too often in it to be read",
    ])
    .with_rows(["transactions", "MOSI", "MISO", "notes", "mode"])
    .with_bits_row("MOSI bits", [1])
    .with_bits_row("MISO bits", [2])
    // A transaction, the mode over the first, and a word with its note.
    .with_open_at_most(4)
}

pub fn factory() -> Factory {
    Factory::frames::<Spi>()
}

/// Which words use the data lines together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Together {
    /// Those from the word in which a line past MISO first moves, up to the transaction's end.
    Measured,
    /// Those the transaction's first byte says, by `COMMANDS` and `ONE_LINE`, or sooner as `Measured`
    /// where it says 4. After any other byte, as `Measured`.
    Commands,
    Always,
}

/// The lines a transaction's words come on from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Lines {
    /// MOSI and MISO, each on its own, to its end.
    Apart,
    /// Those, until a line past them moves.
    Seek,
    /// So many together, from the word after so many.
    Together { after: u64, on: u8 },
}

/// The clock edge data comes with: each change of a data line inside a run of clocks counts for the
/// edge that launched it.
#[derive(Clone, Copy, Debug, Default)]
struct Votes {
    rise: u32,
    fall: u32,
}

impl Votes {
    fn all(self) -> u32 {
        self.rise + self.fall
    }

    /// Whether data is sampled at the rise, the edge that doesn't launch it. None where the changes
    /// don't say: fewer than `few` of them, or more than one in five for the other edge.
    fn at_rise(self, few: u32) -> Option<bool> {
        let (most, least) = (self.rise.max(self.fall), self.rise.min(self.fall));
        (most >= few && most >= 4 * least).then_some(self.fall > self.rise)
    }
}

/// Counts the votes of MOSI and MISO along the edges it's given.
#[derive(Clone, Debug, Default)]
struct Count {
    /// The clock edge before the last, and the last with the level it brought.
    before: Option<Tick>,
    last: Option<(Tick, bool)>,
    /// When each line first changed since.
    since: [Option<Tick>; 2],
    votes: [Votes; 2],
}

impl Count {
    fn edge(&mut self, e: &Edge) {
        if e.changed(SCK) {
            self.clock(e.at, e.after(SCK));
        }
        for (since, line) in self.since.iter_mut().zip([MOSI, MISO]) {
            if e.changed(line) {
                since.get_or_insert(e.at);
            }
        }
    }

    fn clock(&mut self, at: Tick, up: bool) {
        if let Some((last, was)) = self.last {
            // What a line does while the clock pauses says nothing of its edges.
            let paused = self.before.is_none_or(|b| at - last > 2 * (last - b) + 1);
            for (k, since) in self.since.iter_mut().enumerate() {
                let Some(changed) = since.take().filter(|_| !paused) else {
                    continue;
                };
                // The controller changes its line as it moves the clock, so a change is the nearer
                // edge's, whichever side of it the channels' skew puts it. A device follows an edge it
                // has seen.
                let next = k == 0 && at - changed < changed - last;
                match was != next {
                    true => self.votes[k].rise += 1,
                    false => self.votes[k].fall += 1,
                }
            }
            self.before = Some(last);
        }
        self.since = [None; 2];
        self.last = Some((at, up));
    }

    /// The select ended: what came before belongs to no clock after it.
    fn part(&mut self) {
        (self.before, self.last, self.since) = (None, None, [None; 2]);
    }

    /// Whether data is sampled at the rise, by MOSI where `few` of its changes say, and else by twice
    /// as many of MISO's.
    fn at_rise(&self, few: u32) -> Option<bool> {
        let [sent, answered] = self.votes;
        (sent.at_rise(few)).or_else(|| answered.at_rise(2 * few))
    }
}

/// How the bus is read, settled once for a stretch of input.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Reading {
    /// Whether the clock is high after the edge that samples.
    rise: bool,
    /// `GIVEN`, `MEASURED` or `ASSUMED`.
    from: u16,
    /// The edge the data says, where a mode is given and enough of it does.
    data: Option<bool>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Open {
    id: Id,
    /// How many whole words it has had.
    words: u64,
    lines: Lines,
    /// The clock's level at rest: at the select's start, or before the run's first edge.
    rest: bool,
    /// A clock's length, where there's no select and it has had a whole one.
    clock: Option<Tick>,
    /// Whether a clock of it has been noted.
    odd: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Bus {
    reading: Option<Reading>,
    /// Whether the mode has been said, and its item until the transaction it's over ends.
    said: bool,
    mode: Option<Id>,
    /// Whether a word surely begins where a run does: a pause has come before it.
    sure: bool,
    open: Option<Open>,
}

/// What a frame ends with.
#[derive(Clone, Copy, Debug)]
enum Ends {
    /// A word's last clock.
    Whole,
    Select(Tick),
    /// The clock's last edge before a pause, and the level it rests at.
    Pause(Tick, bool),
    Input(Cut),
}

/// The next clocks of a transaction, as many as a word has bits or as come before it ends.
#[derive(Debug)]
pub struct Clocks<'a> {
    edges: &'a [Edge],
    /// The first tick an item of it may start at: the transaction's start, or the clock's last edge.
    from: Tick,
    /// Set where the frame begins a run, for a bus with no select: how it's read, and whether it
    /// surely begins a word.
    begins: Option<(Reading, bool)>,
    /// How many of them were sampled.
    n: usize,
    /// How many lines they're read on together, 0 for MOSI and MISO each on its own.
    on: u8,
    /// Whether a line past MISO moved after the last sample, which is the next word's.
    next_wide: bool,
    ends: Ends,
}

#[derive(Debug)]
pub enum Frame<'a> {
    /// The select begins at this tick, the clock at this level. The reading comes with the first.
    Begins(Tick, bool, Option<Reading>),
    Clocks(Clocks<'a>),
}

/// An SPI bus, with its settings.
pub struct Spi {
    /// The mode given.
    given: Option<u8>,
    bits: usize,
    lsb_first: bool,
    active: bool,
    together: Together,
    select: bool,
    data: LineSet,
    /// Whether MOSI and MISO have channels.
    has: [bool; 2],
}

/// The number of the mode with the clock at `rest` that samples at the rise, or at the fall.
fn mode(rest: bool, rise: bool) -> u16 {
    match (rest, rise) {
        (false, true) => 0,
        (false, false) => 1,
        (true, false) => 2,
        (true, true) => 3,
    }
}

impl WireDecoder for Spi {
    type State = Bus;
    type Frame<'a> = Frame<'a>;

    fn definition() -> Definition {
        let io =
            |k: u8| PortDecl::new(format!("IO{k}")).about(format!("The data line numbered {k}."));
        let lines = LinesDecl::new(
            "Data lines",
            [2, 4, 8],
            [
                PortDecl::new("MOSI")
                    .also("IO0")
                    .about("What the controller sends. A three-wire bus's one data line goes here.")
                    .optional(),
                PortDecl::new("MISO")
                    .also("IO1")
                    .about("What the device sends.")
                    .optional(),
            ]
            .into_iter()
            .chain((2..8).map(io)),
        );
        Definition::new("spi", 1, schema())
            .with_versions(2, 1)
            .with_ports([PortDecl::new("SCK").about("The clock.")])
            .with_optional_ports([PortDecl::new("CS").about(
                "The select of one device. Without it, a pause of 8 clocks ends a run of words.",
            )])
            .with_lines(lines)
            .with_settings(vec![
                SettingDecl::choice("mode", ["measured", "0", "1", "2", "3"], 0)
                    .label("Mode")
                    .about(
                        "The clock's level at rest and the edge a bit is read at. It's measured from \
                         where the data changes.",
                    ),
                SettingDecl::choice("together", ["measured", "flash commands", "always"], 0)
                    .label("Lines used together")
                    .about(
                        "Which words come on all the data lines at once: those from where IO2 or a \
                         later line first moves, those a serial flash's command says, or every one.",
                    ),
                SettingDecl::int("bits", 4..=BITS_AT_MOST as i64, 8)
                    .label("Bits in a word")
                    .about("How many bits a word has. The Text reads words of 8."),
                SettingDecl::flag("lsb_first", false)
                    .label("Least significant bit first")
                    .about("Whether a word's lowest bit comes first."),
                SettingDecl::flag("active_high", false)
                    .label("Select is active high")
                    .about("Whether the select is high while the device is selected."),
            ])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        let spi = Self {
            given: b.choice(SETTING_MODE)?.checked_sub(1).map(|m| m as u8),
            bits: b.int(SETTING_BITS)?.clamp(1, BITS_AT_MOST as i64) as usize,
            lsb_first: b.flag(SETTING_LSB_FIRST)?,
            active: b.flag(SETTING_ACTIVE_HIGH)?,
            together: match b.choice(SETTING_TOGETHER)? {
                1 => Together::Commands,
                2 => Together::Always,
                _ => Together::Measured,
            },
            select: b.port(CS),
            data: b.lines(DATA_LINES)?,
            has: [MOSI, MISO].map(|line| b.port(line)),
        };
        spi.fits()?;
        Ok(spi)
    }

    fn start(&self, _: Option<Tick>) -> Bus {
        Bus::default()
    }

    fn read<'a>(&self, bus: &Bus, wire: &mut Wire<'a>) -> Result<Frame<'a>, Stop> {
        if let (Some(open), Some(reading)) = (&bus.open, bus.reading) {
            // Asked first, for the frame to begin at the edge that ended the last one.
            let last = wire.since(SCK);
            return self.clocks(open, reading.rise, last, wire);
        }
        if self.select {
            let e = wire.find(|e| e.changed(CS) && e.after(CS) == self.active)?;
            let reading = match bus.reading {
                Some(_) => None,
                None => Some(self.look(Count::default(), wire.clone())?),
            };
            return Ok(Frame::Begins(e.at, e.after(SCK), reading));
        }
        self.run(bus, wire)
    }

    fn take(&self, bus: &mut Bus, frame: Frame<'_>, out: &mut Out<'_>) {
        match frame {
            Frame::Begins(at, rest, reading) => {
                bus.reading = bus.reading.or(reading);
                self.open(bus, at, rest, out);
                self.say(bus, at, rest, out);
            }
            Frame::Clocks(f) => self.goes_on(bus, &f, out),
        }
    }

    /// The last frame closed the transaction it cut.
    fn cut(&self, bus: &mut Bus, _: Cut, _: &mut Out<'_>) {
        *bus = Bus::default();
    }

    fn restore(&self, bus: &mut Bus) -> Result<(), &'static str> {
        let Some(open) = &bus.open else { return Ok(()) };
        if bus.reading.is_none() {
            return Err("a transaction with no mode");
        }
        if open.clock.is_some_and(|c| c < 0) {
            return Err("a clock of no length");
        }
        match open.lines {
            Lines::Together { on, .. } if on < 2 || on > self.wide() => Err("words on more lines"),
            _ => Ok(()),
        }
    }
}

/// Where a read of clocks begins: a transaction as it stands, or a run's first edge.
struct From {
    /// The first tick an item of it may start at.
    at: Tick,
    rise: bool,
    rest: bool,
    words: u64,
    lines: Lines,
    /// The clocks sampled already: that first edge, where it samples.
    n: usize,
    pace: Pace,
}

/// The clock's pace, for a bus with no select: when it has paused.
#[derive(Clone, Copy)]
struct Pace {
    /// How long it may keep a level: by the word before this one, or else by the shortest clock so
    /// far.
    most: Option<Tick>,
    settled: bool,
    /// Whether `most` comes of a whole clock.
    whole: bool,
    /// The clock's edge before the last, and the last.
    before: Option<Tick>,
    last: Tick,
}

impl Pace {
    fn new(clock: Option<Tick>, last: Tick) -> Self {
        Self {
            most: clock.map(|c| PAUSE.saturating_mul(c)),
            settled: clock.is_some(),
            whole: false,
            before: None,
            last,
        }
    }

    /// Whether the clock has kept its level for too long by `at`.
    fn paused(&self, at: Tick) -> bool {
        self.most.is_some_and(|most| at - self.last > most)
    }

    /// The clock changes at `at`.
    fn edge(&mut self, at: Tick) {
        if !self.settled {
            // Two levels are a clock, and until there are two, one is taken for half of it.
            let clock = match self.before {
                Some(b) => at - b,
                None => LEVELS.saturating_mul(at - self.last),
            };
            let long = PAUSE.saturating_mul(clock);
            self.most = Some(match self.most {
                Some(most) if self.whole => most.min(long),
                _ => long,
            });
            self.whole = self.before.is_some();
        }
        self.before = Some(self.last);
        self.last = at;
    }
}

impl Spi {
    /// How many lines words may come on together: the bus's, where each has a channel.
    fn wide(&self) -> u8 {
        match self.has {
            [true, true] => self.data.count(),
            _ => 0,
        }
    }

    /// Refuses settings that no word on several lines goes with.
    fn fits(&self) -> Result<(), Refusal> {
        let (bits, on) = (self.bits, self.wide());
        if self.together == Together::Commands && bits != 8 {
            return Err(format!(
                "flash commands have 8 bits, and a word is set to {bits}: give words 8 bits, or \
                 choose measured for the lines used together"
            )
            .into());
        }
        if self.together == Together::Always && on == 0 {
            let none = if self.has[0] { "MISO" } else { "MOSI" };
            return Err(format!(
                "its data lines are always used together, and {none} has no channel: give it one, or \
                 choose measured for the lines used together"
            )
            .into());
        }
        let together = on > 2 || on == 2 && self.together != Together::Measured;
        if together && bits % usize::from(on) != 0 {
            return Err(format!(
                "a word of {bits} bits doesn't come out even on {on} lines: give words a multiple of \
                 {on} bits, or give channels to MOSI and MISO alone"
            )
            .into());
        }
        Ok(())
    }

    /// The lines a transaction begins on.
    fn begins_on(&self) -> Lines {
        match self.together {
            Together::Always => Lines::Together {
                after: 0,
                on: self.wide(),
            },
            _ if self.data.count() > 2 => Lines::Seek,
            _ => Lines::Apart,
        }
    }

    /// Settles how the bus is read, from the edges to come after those in `count`.
    fn look(&self, mut count: Count, mut wire: Wire<'_>) -> Result<Reading, Stop> {
        let (mut on, mut clocks) = (true, 0);
        for _ in 0..EDGES_AT_MOST {
            let [sent, answered] = count.votes.map(Votes::all);
            if sent >= ENOUGH || answered >= ENOUGH_ANSWERED || clocks >= CLOCKS_AT_MOST {
                break;
            }
            let e = match wire.next() {
                Ok(e) => e,
                Err(stop) if stop.cut().is_some() => break,
                Err(stop) => return Err(stop),
            };
            if self.select && e.changed(CS) {
                on = e.after(CS) == self.active;
                count.part();
            } else if on {
                clocks += u32::from(e.changed(SCK));
                count.edge(&e);
            }
        }
        Ok(match (self.given, count.at_rise(1)) {
            (Some(m), _) => Reading {
                rise: matches!(m, 0 | 3),
                from: GIVEN,
                data: count.at_rise(TO_CONTRADICT),
            },
            (None, Some(rise)) => Reading {
                rise,
                from: MEASURED,
                data: None,
            },
            (None, None) => Reading {
                rise: true,
                from: ASSUMED,
                data: None,
            },
        })
    }

    /// A run's first clocks, where there's no select.
    fn run<'a>(&self, bus: &Bus, wire: &mut Wire<'a>) -> Result<Frame<'a>, Stop> {
        let e = wire.find(|e| e.changed(SCK))?;
        let quiet = e.at - wire.held_from(SCK);
        let reading = match bus.reading {
            Some(reading) => reading,
            None => {
                let mut count = Count::default();
                count.edge(&e);
                self.look(count, wire.clone())?
            }
        };
        let mut from = From {
            at: e.at,
            rise: reading.rise,
            rest: e.before(SCK),
            words: 0,
            lines: self.begins_on(),
            n: usize::from(e.after(SCK) == reading.rise),
            pace: Pace::new(None, e.at),
        };
        let mut clocks = self.along(&mut from, wire)?;
        clocks.begins = Some((reading, from.pace.most.is_some_and(|most| quiet > most)));
        Ok(Frame::Clocks(clocks))
    }

    /// The next clocks of `open`, the clock's last edge at `last`.
    fn clocks<'a>(
        &self,
        open: &Open,
        rise: bool,
        last: Tick,
        wire: &mut Wire<'a>,
    ) -> Result<Frame<'a>, Stop> {
        let mut from = From {
            at: last.max(open.id.anchor),
            rise,
            rest: open.rest,
            words: open.words,
            lines: open.lines,
            n: 0,
            pace: Pace::new(open.clock, last),
        };
        // Asked for here too, so that a run ends once its pause is long enough, not at the next edge.
        if let Some(most) = from.pace.most {
            match wire
                .clone()
                .change_before(SCK, last.saturating_add(most).saturating_add(1))
            {
                Ok(None) => {
                    return Ok(Frame::Clocks(Clocks {
                        edges: wire.passed(),
                        from: last,
                        begins: None,
                        n: 0,
                        on: 0,
                        next_wide: false,
                        ends: Ends::Pause(last, wire.high(SCK)),
                    }));
                }
                Err(stop) if stop.cut().is_none() => return Err(stop),
                _ => {}
            }
        }
        self.along(&mut from, wire).map(Frame::Clocks)
    }

    fn along<'a>(&self, from: &mut From, wire: &mut Wire<'a>) -> Result<Clocks<'a>, Stop> {
        // In modes 0 and 2 a word ends at the edge after its last sample.
        let returns = from.rest != from.rise;
        let mut n = from.n;
        let ends = loop {
            let next = match self.select {
                true => wire.next(),
                false => wire.peek(),
            };
            let e = match next {
                Ok(e) => e,
                Err(stop) => match stop.cut().ok_or(stop)? {
                    // The input ends too, but the clock had paused by then.
                    cut if !self.select && from.pace.paused(cut.at) => {
                        break Ends::Pause(from.pace.last, wire.high(SCK));
                    }
                    cut => break Ends::Input(cut),
                },
            };
            if !self.select {
                if from.pace.paused(e.at) {
                    break Ends::Pause(from.pace.last, wire.high(SCK));
                }
                wire.next()?;
                if e.changed(SCK) {
                    from.pace.edge(e.at);
                }
            }
            // A clock at the tick the select ends comes before that.
            let mut whole = false;
            if e.changed(SCK) {
                let samples = e.after(SCK) == from.rise;
                n += usize::from(samples);
                whole = n == self.bits && samples != returns;
            }
            if self.select && e.changed(CS) {
                break Ends::Select(e.at);
            }
            if whole {
                break Ends::Whole;
            }
        };
        let edges = wire.passed();
        let (on, next_wide) = match from.lines {
            Lines::Together { after, on } if from.words >= after => (on, false),
            // A part whose address is shorter than its command's is on several lines sooner.
            Lines::Together { on: on @ 3.., .. } => self.moved(from, edges, on),
            Lines::Seek => self.moved(from, edges, self.data.count()),
            _ => (0, false),
        };
        Ok(Clocks {
            edges,
            from: from.at,
            begins: None,
            n,
            on,
            next_wide,
            ends,
        })
    }

    /// Whether a line past MISO moves for the word in `edges`, as `on`, the lines it then comes on, and
    /// whether one does for the next. Asked once a word, since asking at every edge would cost a bus
    /// without those lines too.
    #[inline(never)]
    fn moved(&self, from: &From, edges: &[Edge], on: u8) -> (u8, bool) {
        let more = self.data.past(2);
        let (mut n, mut now, mut next) = (0, false, false);
        for e in edges {
            // What changes at a sample's own tick comes after it.
            n += usize::from(e.changed(SCK) && e.after(SCK) == from.rise);
            if e.any_changed(more) && !(self.select && e.changed(CS)) {
                next |= n == self.bits;
                now |= n < self.bits && (n > 0 || from.words > 0);
            }
        }
        (if now { on } else { 0 }, next && !now)
    }

    fn open(&self, bus: &mut Bus, at: Tick, rest: bool, out: &mut Out<'_>) {
        bus.open = Some(Open {
            id: out.item(TRANSACTION, at).id(),
            words: 0,
            lines: self.begins_on(),
            rest,
            clock: None,
            odd: false,
        });
    }

    /// Says the mode over the transaction that begins at `at`, the clock known to rest at `rest`.
    fn say(&self, bus: &mut Bus, at: Tick, rest: bool, out: &mut Out<'_>) {
        let Some(reading) = bus.reading.filter(|_| !bus.said) else {
            return;
        };
        bus.said = true;
        let mut item = match bus.mode {
            Some(id) => out.again(id),
            None => out.item(MODE, at),
        };
        let measured = mode(rest, reading.rise);
        item.set(MODE_IS, Val::Name(self.given.map_or(measured, u16::from)));
        let fits = (reading.data.map(|rise| mode(rest, rise)))
            .filter(|&fits| self.given.is_some_and(|m| u16::from(m) != fits));
        item.set(
            MODE_FROM,
            Val::Name(if fits.is_some() { MISFIT } else { reading.from }),
        );
        if let Some(fits) = fits {
            item.set(MODE_FITS, Val::Name(fits));
        }
        bus.mode = Some(item.id());
    }

    fn goes_on(&self, bus: &mut Bus, f: &Clocks<'_>, out: &mut Out<'_>) {
        if let (Some((reading, sure)), Some(e)) = (f.begins, f.edges.first()) {
            bus.reading = Some(reading);
            bus.sure |= sure;
            self.open(bus, e.at, e.before(SCK), out);
            if bus.sure {
                self.say(bus, e.at, e.before(SCK), out);
            } else if !bus.said {
                // The clock may be anywhere in a run, so its rest is known once that ends.
                bus.mode = Some(out.item(MODE, e.at).id());
            }
        }
        let (Some(open), Some(reading)) = (&mut bus.open, bus.reading) else {
            return;
        };
        let clocked = open.words > 0 || f.n > 0;
        if f.n > 0 {
            self.words(open, self.select || bus.sure, reading.rise, f, out);
        }
        let (at, by) = match f.ends {
            Ends::Whole => return,
            Ends::Select(at) | Ends::Pause(at, _) => (at, None),
            Ends::Input(cut) => (cut.at, Some(cut.by)),
        };
        let one = if open.words == 1 { "" } else { "s" };
        let of = if self.bits == 8 { "byte" } else { "word" };
        let moved = match clocked {
            true => format!("{} {of}{one}", grouped(open.words)),
            false => "no clock".to_owned(),
        };
        let mut item = out.again(open.id);
        item.set(MOVED, &*moved);
        item.end(at, Status::Complete, by);
        let rest = open.rest;
        bus.open = None;
        match f.ends {
            Ends::Pause(_, rest) => {
                bus.sure = true;
                self.say(bus, at, rest, out);
            }
            // Nothing showed where the clock rests, so the pair the mode is of is a guess.
            _ if !bus.said => {
                let guessed = bus.reading.map(|r| Reading { from: ASSUMED, ..r });
                bus.reading = guessed.filter(|_| self.given.is_none()).or(bus.reading);
                self.say(bus, at, self.given.map_or(rest, |m| m > 1), out);
            }
            _ => {}
        }
        if let Some(id) = bus.mode.take() {
            out.again(id).end(at, Status::Complete, by);
        }
    }

    /// Gives the words that `f`'s clocks hold, as far as they go.
    fn words(&self, open: &mut Open, sure: bool, rise: bool, f: &Clocks<'_>, out: &mut Out<'_>) {
        let mut all = [Element {
            at: 0,
            cell: Span { start: 0, end: 0 },
            value: 0,
        }; BITS_AT_MOST];
        let clocks = &mut all[..f.n.min(BITS_AT_MOST)];
        self.sample(open, rise, f, clocks);
        if !self.select {
            open.clock = middle(clocks.windows(2).map(|c| c[1].at - c[0].at)).or(open.clock);
        }
        let sooner = match open.lines {
            Lines::Seek => Some(self.data.count()),
            Lines::Together { after, on } if open.words < after => Some(on),
            _ => None,
        };
        if let Some(on) = sooner.filter(|_| f.on > 0 || f.next_wide) {
            let after = open.words + u64::from(f.on == 0);
            open.lines = Lines::Together { after, on };
        }
        let give = Giving {
            within: open.id,
            sure,
            ends: f.ends,
            lsb_first: self.lsb_first,
            bits: self.bits,
        };
        if f.on == 0 {
            let whole = clocks.len() == self.bits;
            let place = open.words + 1;
            for (k, kind) in [SENT, ANSWERED].into_iter().enumerate() {
                if self.has[k] {
                    let value = give.word(kind, clocks, (k as u8, 1), place, out);
                    if k == 0 && whole && open.words == 0 {
                        give.first(value, out);
                        self.command(open, value);
                    }
                }
            }
            open.words += u64::from(whole);
            if !whole {
                give.left_over(clocks, clocks.len(), out);
            }
        } else {
            for word in clocks.chunks(self.bits / usize::from(f.on)) {
                let whole = word.len() * usize::from(f.on) == self.bits;
                let value = give.word(WIDE, word, (0, f.on), open.words + 1, out);
                if whole && open.words == 0 {
                    give.first(value, out);
                }
                open.words += u64::from(whole);
                if !whole {
                    give.left_over(word, word.len() * usize::from(f.on), out);
                }
            }
        }
        if !open.odd
            && let Some((over, how)) = odd(f.edges)
        {
            open.odd = true;
            let mut item = out.item(ODD_CLOCK, over.start).within(open.id);
            item.set(HOW, Val::Name(how));
            item.close(over.end);
        }
    }

    /// Fills `clocks` with what the data lines held at each of `f`'s samples, and from where to where.
    fn sample(&self, open: &Open, rise: bool, f: &Clocks<'_>, clocks: &mut [Element]) {
        let mut ticks = f.edges.iter().filter(|e| e.changed(SCK)).peekable();
        let (mut launched, mut n) = (None, 0);
        while let Some(e) = ticks.next() {
            let Some(c) = clocks.get_mut(n) else { break };
            if e.after(SCK) != rise {
                launched = Some(e.at);
                continue;
            }
            let next = ticks.peek().map(|n| n.at);
            let end = next.unwrap_or(match f.ends {
                Ends::Select(at) if open.rest != rise => at,
                _ => e.at,
            });
            let start = launched.unwrap_or_else(|| (e.at - (end - e.at)).max(f.from));
            *c = Element {
                at: e.at,
                cell: Span { start, end },
                value: e.all_before(self.data) as u8,
            };
            n += 1;
        }
    }

    /// Where the lines go after a transaction's first byte, `byte`, by the command it is.
    fn command(&self, open: &mut Open, byte: u32) {
        if self.together != Together::Commands {
            return;
        }
        if let Some(&(_, after, on)) = COMMANDS.iter().find(|c| u32::from(c.0) == byte) {
            if on <= self.wide() {
                let after = after.into();
                open.lines = Lines::Together { after, on };
            }
        } else if ONE_LINE.iter().any(|&c| u32::from(c) == byte) {
            open.lines = Lines::Apart;
        }
    }
}

/// What the words of a frame share.
struct Giving {
    within: Id,
    /// Whether they surely begin where one does.
    sure: bool,
    ends: Ends,
    lsb_first: bool,
    bits: usize,
}

impl Giving {
    /// Gives a word of `kind` read at `clocks`, on `on` lines from line `line`, and its value.
    fn word(
        &self,
        kind: KindId,
        clocks: &[Element],
        (line, on): (u8, u8),
        place: u64,
        out: &mut Out<'_>,
    ) -> u32 {
        let held = |c: &Element| u32::from(c.value) >> line & ((1 << on) - 1);
        let on = u32::from(on);
        let value = match self.lsb_first {
            true => (clocks.iter().rev()).fold(0, |v, c| v << on | held(c)),
            false => clocks.iter().fold(0, |v, c| v << on | held(c)),
        };
        let (Some(first), Some(last)) = (clocks.first(), clocks.last()) else {
            return value;
        };
        let over = Span {
            start: first.cell.start,
            end: last.cell.end,
        };
        let whole = clocks.len() as u32 * on == self.bits as u32;
        let (status, cut) = match self.ends {
            // One whose last clock the input's end cuts has its bits, and may go on.
            Ends::Input(cut) if whole && over.end == last.at => (Status::Complete, Some(cut.by)),
            _ if whole => (Status::Complete, None),
            Ends::Input(cut) => {
                let cause = match cut.by {
                    CutBy::Gap => GAP_CUT,
                    CutBy::RecordingEnd => END_CUT,
                    _ => DENSE_CUT,
                };
                (Status::Incomplete(cause), Some(cut.by))
            }
            Ends::Pause(..) => (Status::Incomplete(PAUSE_CUT), None),
            _ => (Status::Incomplete(SELECT_CUT), None),
        };
        let mut item = out.anchored(kind, over.start, first.at).within(self.within);
        let bytes = value.to_le_bytes();
        let (field, value_is) = match self.bits {
            8 => (DATA, Val::Word(value.into())),
            bits => (SIZED, Val::Bits(&bytes[..bits.div_ceil(8)], bits as u32)),
        };
        let value_is = if whole { value_is } else { CUT_SHORT.into() };
        match kind {
            SENT => item.driven(field, value_is, over, CONTROLLER),
            ANSWERED => item.driven(field, value_is, over, DEVICE),
            // Who drives them, nothing on the bus says.
            _ => item.part(field, value_is, over),
        };
        let bits = clocks.iter().map(|c| Element {
            value: held(c) as u8,
            ..*c
        });
        item.elements(DATA_BITS, bits);
        item.set(PLACE, Val::Word(place));
        if !self.sure {
            item.set(START, DOUBTFUL);
        }
        if kind == WIDE {
            item.set(ON_LINES, Val::Word(on.into()));
        }
        item.end(over.end, status, cut);
        value
    }

    /// Gives the transaction its first word, `value`.
    fn first(&self, value: u32, out: &mut Out<'_>) {
        let bytes = value.to_le_bytes();
        let mut item = out.again(self.within);
        match self.bits {
            8 => item.set(FIRST, Val::Word(value.into())),
            bits => item.set(
                FIRST_SIZED,
                Val::Bits(&bytes[..bits.div_ceil(8)], bits as u32),
            ),
        };
    }

    /// Notes the `bits` read at `clocks`, which make no word, where the transaction ends with them.
    fn left_over(&self, clocks: &[Element], bits: usize, out: &mut Out<'_>) {
        let (Some(first), Some(last)) = (clocks.first(), clocks.last()) else {
            return;
        };
        if matches!(self.ends, Ends::Input(_)) {
            return;
        }
        let mut item = out.item(LEFT_OVER, first.cell.start).within(self.within);
        let s = if bits == 1 { "" } else { "s" };
        item.set(BITS_LEFT, &*format!("{bits} bit{s}"));
        item.close(last.cell.end);
    }
}

/// The middle one of some lengths, of which there are fewer than a word may have bits.
fn middle(lengths: impl Iterator<Item = Tick>) -> Option<Tick> {
    let (mut all, mut n) = ([0; BITS_AT_MOST + 1], 0);
    for (to, length) in all.iter_mut().zip(lengths) {
        *to = length;
        n += 1;
    }
    let all = &mut all[..n];
    all.sort_unstable();
    all.get(n / 2).copied()
}

/// The first of a word's clock levels under half as long as its like, or over two and a half times:
/// a glitch, or a pause where a clock may be missing. None of a word with fewer than four.
fn odd(edges: &[Edge]) -> Option<(Span, u16)> {
    let levels = || {
        let mut clocks = edges.iter().filter(|e| e.changed(SCK));
        let mut last = clocks.next();
        clocks.filter_map(move |e| {
            let was = last.replace(e)?;
            let over = Span {
                start: was.at,
                end: e.at,
            };
            Some((over, usize::from(was.after(SCK))))
        })
    };
    let (mut least, mut most, mut n) = ([Tick::MAX; 2], [0; 2], 0);
    for (over, up) in levels() {
        let long = over.end - over.start;
        least[up] = least[up].min(long);
        most[up] = most[up].max(long);
        n += 1;
    }
    // Nothing is odd where the longest is near the shortest, as in most words.
    let near = |up: usize| most[up] <= least[up].saturating_mul(2);
    if n < 4 || near(0) && near(1) {
        return None;
    }
    let of = |like| levels().filter(move |&(_, up)| up == like);
    let like = [0, 1].map(|up| middle(of(up).map(|(over, _)| over.end - over.start)));
    levels().find_map(|(over, up)| {
        let (long, like) = (over.end - over.start, like[up]?);
        // Each edge is within a tick of where the clock was.
        if 2 * (long + 1) <= like {
            Some((over, SHORT))
        } else if 2 * long >= 5 * like {
            Some((over, PAUSED))
        } else {
            None
        }
    })
}
