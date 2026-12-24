//! JTAG (IEEE 1149.1): the TAP controller's state followed from TMS at each TCK rise, and the IR
//! and DR scans it shifts, with their TDI and TDO bits.
//!
//! A state held for more than one clock is an item. States passed in one clock join a path item
//! from the held state before them to the one after, at most `PATH_AT_MOST` long; Shift and
//! Test-Logic-Reset are items even for one clock. The state is unknown from the start, and again
//! after lost input, until TMS forces it. A scan's bits are emitted in chunks as they shift; its
//! first 128 bits are a field once it passes them, and the whole of a scan of at most 256 bits
//! once it closes.
//!
//! JTAG reads the wire, or cJTAG's output as its input `clocks`: a clock for each TMS bit of the
//! Standard Protocol and each Scan Packet that advances the TAP. TDO is an optional port: bound
//! without it, a scan's TDO is unknown. Where TDO is read, at TCK's rise, at the fall after it, or
//! at whichever of them the IR scans' captures read, is a setting, `tdo_edge`.
//!
//! A chain of several TAPs is cut into each TAP's part where the setting `chain` gives each TAP's
//! IR length, the TAP nearest TDO first. An IR scan as long as the chain's IRs has an
//! `instruction` child for each TAP, the bits shifted in being its new instruction. A DR scan has
//! a `data` child for the one TAP whose instruction is not BYPASS (all ones) where every other's
//! is, its DR being the scan less a bit for each TAP in BYPASS; the TAPs nearer TDO shift their
//! bits out first. A scan that can't be cut says why in its `split` field: an IR scan of another
//! length shifts some other chain, as a chain whose TAPs a router adds or removes does, and no
//! TAP's instruction is then known until an IR scan of the chain's length; nor is it from the
//! start, after lost input or after Test-Logic-Reset, which loads IDCODE or BYPASS.

use crate::cjtag;
use escapement_tickwave_decode::contract::run::{self, Makes};
use escapement_tickwave_decode::contract::{
    Cut, Edge, EdgeDecoder, Element, Got, Item, Out, StackedDecoder, Val, Why,
};
use escapement_tickwave_decode::{
    Bound, Cause, Definition, ElementType, FieldId, FieldType, Id, InputDecl, InputId, KindDecl,
    KindId, Label, MAX_BITS, Mode, Need, Notation, PortDecl, Reason, Schema, SeqId, Setting,
    SettingDecl, SettingId, Span, Status, Tick, UpstreamDecl, field, name, seq,
};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::sync::Arc;

pub const TCK: u8 = 0;
pub const TMS: u8 = 1;
pub const TDI: u8 = 2;
pub const TDO: u8 = 3;

pub const STATE: KindId = KindId(0);
pub const PATH: KindId = KindId(1);
pub const IR_SCAN: KindId = KindId(2);
pub const DR_SCAN: KindId = KindId(3);

/// `STATE`'s field.
pub const TAP_STATE: FieldId = FieldId(0);
/// `PATH`'s fields and sequence.
pub const FROM: FieldId = FieldId(0);
pub const TO: FieldId = FieldId(1);
pub const CLOCKS: FieldId = FieldId(2);
pub const VIA: SeqId = SeqId(0);
/// A scan's fields and sequences.
pub const TDI_VALUE: FieldId = FieldId(0);
pub const TDO_VALUE: FieldId = FieldId(1);
pub const TDI_HEAD: FieldId = FieldId(2);
pub const TDO_HEAD: FieldId = FieldId(3);
pub const LENGTH: FieldId = FieldId(4);
pub const TDI_BITS: SeqId = SeqId(0);
pub const TDO_BITS: SeqId = SeqId(1);
/// Why a scan isn't cut into its TAPs' parts, where the chain is set.
pub const SPLIT: FieldId = FieldId(5);
/// A TAP's part of a scan, its instruction or its data.
pub const INSTRUCTION: KindId = KindId(4);
pub const DATA: KindId = KindId(5);
/// A part's fields: its TAP's place in the chain from TDO, its length and its bits.
pub const TAP_INDEX: FieldId = FieldId(0);
pub const PART_LENGTH: FieldId = FieldId(1);
pub const PART_TDI: FieldId = FieldId(2);
pub const PART_TDO: FieldId = FieldId(3);

pub const NO_TDO: Reason = Reason(0);
pub const TWO_WIRE: Reason = Reason(1);
pub const MID_SESSION: Reason = Reason(2);
pub const LOST_STATE: Reason = Reason(3);
pub const NO_STATE_BEFORE: Reason = Reason(4);
pub const SPLIT_LENGTH: Reason = Reason(5);
pub const SPLIT_BYPASS: Reason = Reason(6);
pub const SPLIT_UNKNOWN: Reason = Reason(7);
pub const SPLIT_LONG: Reason = Reason(8);
pub const NEEDS_TDO: Need = Need(0);

pub const GAP_CUT: Cause = Cause(0);
pub const ENDS_MID_SCAN: Cause = Cause(1);
pub const RESET_CUT: Cause = Cause(2);

pub const STATES: [&str; 16] = [
    "Test-Logic-Reset",
    "Run-Test/Idle",
    "Select-DR",
    "Capture-DR",
    "Shift-DR",
    "Exit1-DR",
    "Pause-DR",
    "Exit2-DR",
    "Update-DR",
    "Select-IR",
    "Capture-IR",
    "Shift-IR",
    "Exit1-IR",
    "Pause-IR",
    "Exit2-IR",
    "Update-IR",
];
/// The next state for TMS low and high.
const NEXT: [[u8; 2]; 16] = [
    [1, 0],
    [1, 2],
    [3, 9],
    [4, 5],
    [4, 5],
    [6, 8],
    [6, 7],
    [4, 8],
    [1, 2],
    [10, 0],
    [11, 12],
    [11, 12],
    [13, 15],
    [13, 14],
    [11, 15],
    [1, 2],
];
const RESET: u8 = 0;
const IDLE: u8 = 1;
const SHIFT_DR: u8 = 4;
const UPDATE_DR: u8 = 8;
const SHIFT_IR: u8 = 11;
const UPDATE_IR: u8 = 15;
const ALL: u16 = 0xFFFF;

pub fn schema() -> Schema {
    let state = || FieldType::Name(STATES.map(name).to_vec());
    let scan = |kind: &'static str, head: &'static str| {
        KindDecl::new(kind)
            .with_fields(vec![
                field("tdi", FieldType::Bits { max: MAX_BITS }),
                field("tdo", FieldType::Bits { max: MAX_BITS }),
                field("tdi_head", FieldType::Bits { max: 128 }),
                field("tdo_head", FieldType::Bits { max: 128 }),
                field("length", FieldType::Word { bits: 32 }).in_notation(Notation::Decimal),
                field("split", FieldType::Bool),
            ])
            .with_sequences(vec![
                seq("tdi", ElementType::Bit),
                seq("tdo", ElementType::Bit),
            ])
            .with_labels(vec![
                Label::default().text(head).text(" ").field(TDI_HEAD),
                Label::default().text(head),
            ])
    };
    // A TAP's part of a scan lies within the scan, in a row under the states.
    let part = |kind: &'static str, head: &'static str, parent: &'static str| {
        KindDecl::new(kind)
            .with_row(2)
            .with_parents([parent])
            .with_fields(vec![
                field("tap", FieldType::Word { bits: 8 }).in_notation(Notation::Decimal),
                field("length", FieldType::Word { bits: 32 }).in_notation(Notation::Decimal),
                field("tdi", FieldType::Bits { max: MAX_BITS }),
                field("tdo", FieldType::Bits { max: MAX_BITS }),
            ])
            .with_labels(vec![
                Label::default()
                    .text("TAP ")
                    .field(TAP_INDEX)
                    .text(" ")
                    .text(head)
                    .text(" ")
                    .field(PART_TDI),
                Label::default().text(head).text(" ").field(PART_TDI),
                Label::default().text(head),
            ])
    };
    // A scan spans the states it shifts in, so the states draw in a row under the scans.
    Schema::new(vec![
        KindDecl::new("state")
            .with_row(1)
            .with_fields(vec![field("state", state())])
            .with_labels(vec![Label::default().field(TAP_STATE)]),
        KindDecl::new("path")
            .with_row(1)
            .with_fields(vec![
                field("from", state()),
                field("to", state()),
                field("clocks", FieldType::Word { bits: 32 }).in_notation(Notation::Decimal),
            ])
            .with_sequences(vec![seq(
                "via",
                ElementType::Name(STATES.map(name).to_vec()),
            )])
            .with_labels(vec![
                Label::default().field(FROM).text(" to ").field(TO),
                Label::default().field(TO),
            ]),
        scan("ir-scan", "IR"),
        scan("dr-scan", "DR"),
        part("instruction", "IR", "ir-scan"),
        part("data", "DR", "dr-scan"),
    ])
    .with_reasons([
        "the recording has no TDO channel",
        "cJTAG's Standard Protocol carries only TMS on its two wires",
        "the recording starts mid-session, before anything forces Test-Logic-Reset",
        "the TAP state is lost in a recording gap",
        "no state was decoded before it",
        "its length differs from the chain's",
        "more than one TAP is out of BYPASS, so no TAP's DR length is known",
        "a TAP's instruction is not known: none since the start, lost input, Test-Logic-Reset or an IR scan of another chain",
        "its TAP's part runs past the bits a scan keeps",
    ])
    .with_needs(["a TDO channel"])
    .with_rows(["scans", "states", "TAPs"])
    .with_causes([
        "a recording gap interrupts the scan",
        "the recording ends mid-scan",
        "a cJTAG reset interrupts the scan",
    ])
    .with_open_at_most(3)
}

/// JTAG's inputs: the wire, and cJTAG's output.
pub const FROM_WIRE: InputId = InputId(0);
pub const FROM_CJTAG: InputId = InputId(1);

/// Where TDO is read: `TdoEdge`'s choices, by their names.
pub const TDO_EDGE: SettingId = SettingId(0);
/// Each TAP's IR length, the TAP nearest TDO first; none, the default, leaves scans whole.
pub const CHAIN: SettingId = SettingId(1);
/// The most TAPs a chain names, and the longest IR: together no more bits than a scan keeps.
pub const CHAIN_AT_MOST: usize = 8;
pub const IR_AT_MOST: i64 = 32;

/// The edge of TCK each clock's TDO is read at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TdoEdge {
    /// At the rise, where IEEE 1149.1 has the probe sample it.
    Rise,
    /// At the fall after the rise: a target at a high TCK rate can drive TDO late, and a recording
    /// then shows TDO changing near the rise. A clock with no fall after it, at a gap or the end,
    /// keeps the level at its rise.
    Fall,
    /// At the fall, moved by the IR captures. The fall reads TDO wherever its delay after the fall
    /// that drives it is under one TCK period, and the rise only where it is under half of one, so
    /// a faster TCK cannot make the rise right where the fall is wrong. The fall reads the next
    /// bit instead where TDO is recorded changing at or just before that fall, as skew between a
    /// probe's channels can show it. Either way TDO then changes only between a rise and the
    /// fall after it, and the rise reads each value one clock after the fall does. An IR scan
    /// whose bits show that, and whose first two read 1 then 0, as every IR capture's do, only at
    /// the other edge, counts toward moving the edge there; `MOVED_BY` of them in a row move it, for the
    /// last and every scan after. One alone does not: an IR scan can shift out a TDO no TAP
    /// drives, as a probe's switch from cJTAG to JTAG does.
    IrCapture,
}

impl TdoEdge {
    const NAMES: [&'static str; 3] = ["rise", "fall", "ir-capture"];

    /// The edge a binding's choice names: its index into `NAMES`.
    fn chosen(index: Option<usize>) -> Self {
        match index {
            Some(0) => Self::Rise,
            Some(1) => Self::Fall,
            _ => Self::IrCapture,
        }
    }
}

/// IR scans in a row that read only at the other edge before `TdoEdge::IrCapture` moves to it.
pub const MOVED_BY: u8 = 2;

/// The chain setting, as a binding gives it: each TAP's IR length, the TAP nearest TDO first.
pub fn chain(lengths: &[u8]) -> (&'static str, Setting) {
    (
        "chain",
        Setting::List(lengths.iter().map(|&l| i64::from(l)).collect()),
    )
}

/// The TDO edge setting, as a binding gives it.
pub fn tdo_edge(edge: TdoEdge) -> (&'static str, Setting) {
    let n = match edge {
        TdoEdge::Rise => 0,
        TdoEdge::Fall => 1,
        TdoEdge::IrCapture => 2,
    };
    ("tdo_edge", Setting::Name(name(TdoEdge::NAMES[n])))
}

pub fn definition() -> Arc<Definition> {
    Arc::new(
        Definition::new("jtag", 1, schema())
            .with_versions(3, 2)
            .with_ports([
                PortDecl::new("TCK")
                    .about("The test clock. The TAP reads TMS and TDI at its rise."),
                PortDecl::new("TMS").about("Test mode select, which moves the TAP between states."),
                PortDecl::new("TDI").about("The data shifted into the chain."),
            ])
            .with_optional_ports([PortDecl::new("TDO")
                .about("The data shifted out of the chain. Without it, a scan's TDO is unknown.")])
            .with_inputs([
                InputDecl::Wire,
                // The Standard Protocol's TMS bits, an escape's among them, and the Scan Packets. An
                // escape or a Check Packet that resets the controller resets the TAP, and so does
                // coming up Offline after one.
                UpstreamDecl::new("clocks", Mode::Pieces)
                    .from(["cjtag"])
                    .with_kinds(["jscan", "escape", "packet", "check", "offline"])
                    .with_sequences(["tms", "ntdi", "tdo"])
                    .with_fields("packet", ["tms", "tdi", "tdo", "advance"])
                    .with_fields("escape", ["meaning"])
                    .with_fields("check", ["result"])
                    .with_fields("offline", ["by"])
                    .about("cJTAG's TMS bits and Scan Packets, a JTAG clock each, and its resets.")
                    .into(),
            ])
            .with_settings(vec![
                SettingDecl::choice("tdo_edge", TdoEdge::NAMES, 2)
                    .label("TDO read at")
                    .for_inputs([FROM_WIRE])
                    .about(
                        "The TCK edge TDO is read at: the rise, the fall after it, or whichever \
                         the IR scans' captures show.",
                    ),
                SettingDecl::list("chain", 1..=IR_AT_MOST, CHAIN_AT_MOST, vec![])
                    .label("IR lengths")
                    .about(
                        "Each TAP's IR length, the TAP nearest TDO first, to cut each scan into \
                         its TAPs' parts.",
                    )
                    .entries("TAP"),
            ]),
    )
}

/// The states possible after one TCK rise with `tms`, from a set of possible states.
pub fn step(set: u16, tms: bool) -> u16 {
    NEXT.iter()
        .enumerate()
        .filter(|(s, _)| set & (1 << s) != 0)
        .fold(0, |n, (_, next)| n | 1 << next[usize::from(tms)])
}

pub(crate) fn single(set: u16) -> Option<u8> {
    (set.count_ones() == 1).then(|| set.trailing_zeros() as u8)
}

/// Bits packed as a field holds them, the first `MAX_BITS` of those given.
pub(crate) struct Packed {
    bytes: [u8; Self::BYTES],
    n: u32,
}

impl Packed {
    const BYTES: usize = MAX_BITS as usize / 8;

    pub fn of(bits: impl IntoIterator<Item = bool>) -> Self {
        let mut to = Self {
            bytes: [0; Self::BYTES],
            n: 0,
        };
        for bit in bits.into_iter().take(MAX_BITS as usize) {
            to.bytes[to.n as usize / 8] |= u8::from(bit) << (to.n % 8);
            to.n += 1;
        }
        to
    }

    pub fn val(&self) -> Val<'_> {
        Val::Bits(&self.bytes, self.n)
    }
}

/// A line's level, and the tick it was read at.
type Read = (bool, Tick);

/// One TCK rise with the levels sampled at it, and the cell a view draws for its bit.
#[derive(Clone, Copy, Debug)]
struct Clocked {
    rise: Tick,
    cell: Span,
    tms: bool,
    /// None where the clock carries none: cJTAG's Standard Protocol on two wires.
    tdi: Option<Read>,
    tdo: Option<Read>,
    /// TDO read again at the fall after the rise; None without a fall, and on cJTAG.
    tdo_fall: Option<Read>,
}

impl Clocked {
    /// TDO at the fall after the rise where `fall` and there is one, else at the rise.
    fn tdo_read(&self, fall: bool) -> Option<Read> {
        self.tdo_fall.filter(|_| fall).or(self.tdo)
    }
}

/// The most bits a scan holds before emitting them.
const CHUNK: usize = 64;

/// The most one-clock states a path holds before it is emitted, so TMS cycling through one-clock
/// states cannot grow the decoder's state.
pub const PATH_AT_MOST: usize = 64;

/// A bit shifted: its cell, and TDI and TDO where they are known.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Bit {
    cell: Span,
    tdi: Option<Read>,
    tdo: Option<Read>,
    /// TDO at the edge it isn't read at, while the scan may move the edge.
    other: Option<Read>,
}

/// One of a scan's first `MAX_BITS` bits, a level not known as low. Its cell, for its TAP's part,
/// where the chain is set.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Head {
    tdi: bool,
    tdo: bool,
    cell: Option<Span>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Scan {
    id: Id,
    /// Bits shifted.
    n: u32,
    latest: Tick,
    /// Those not yet emitted.
    held: Vec<Bit>,
    head: Vec<Head>,
    /// Whether the scan's clocks carry TDI and TDO, taken from its first clock.
    tdi_known: bool,
    tdo_known: bool,
    /// It is an IR scan whose capture has still to be counted (`follow_capture`).
    uncounted: bool,
}

/// The current state, None while ambiguous, from the rise or the reset that entered it, and its item
/// once opened. A state's item opens when the state lasts a second clock, at once for Shift and
/// Test-Logic-Reset, and at once for an unknown state.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Held {
    state: Option<u8>,
    start: Tick,
    id: Option<Id>,
}

/// What the clocks so far leave of the TAP controller, and of the scan it shifts.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tap {
    /// The states it may be in, a bit for each.
    set: u16,
    /// None before known input begins.
    now: Option<Held>,
    /// The one-clock states since the last held one, each from the rise that entered it to the one
    /// that left it.
    path: Vec<(u8, Span)>,
    /// The held state before `path`.
    from: Option<u8>,
    scan: Option<Scan>,
    /// Input was lost before here, which is why the state is unknown when it is.
    lost: bool,
    /// Whether TDO is read at the fall, and the IR scans in a row that read only at the other edge.
    at_fall: bool,
    votes: u8,
    /// Whether each TAP is in BYPASS, as the last IR scan of the chain left it, where known.
    bypass: Vec<Option<bool>>,
}

impl Tap {
    fn named(&self, state: Option<u8>) -> Val<'static> {
        match state {
            Some(s) => Val::Name(s.into()),
            None if self.lost => LOST_STATE.into(),
            None => MID_SESSION.into(),
        }
    }

    /// The earliest an item or element still to come can start, where that may be before the next
    /// clock's cell: the current state's item while it has not opened, the pending path, or a scan's
    /// bits not yet emitted. The TAPs' parts of a scan open as it closes, from its first bit.
    fn holds(&self) -> Option<Tick> {
        let now = self.now.filter(|h| h.id.is_none()).map(|h| h.start);
        let path = self.path.first().map(|(_, cell)| cell.start);
        let bits = self.scan.as_ref().and_then(|sc| {
            let held = sc.held.first().map(|b| b.cell);
            let first = sc.head.first().and_then(|h| h.cell);
            held.into_iter().chain(first).map(|c| c.start).min()
        });
        now.into_iter().chain(path).chain(bits).min()
    }

    /// Emits the one-clock states since the last held state as one path to `to`.
    fn flush_path(&mut self, to: Option<u8>, out: &mut Out<'_>) {
        let (Some((_, first)), Some((_, last))) = (self.path.first(), self.path.last()) else {
            return;
        };
        let mut item = out.item(PATH, first.start);
        item.set(FROM, self.named(self.from));
        item.set(TO, self.named(to));
        let via = |&(state, cell): &(u8, Span)| Element {
            at: cell.start,
            cell,
            value: state,
        };
        item.elements(VIA, self.path.iter().map(via));
        item.set(CLOCKS, Val::Word(self.path.len() as u64));
        item.close(last.end);
        self.path.clear();
    }

    /// Opens the current state's item, after the path that led to it.
    fn open(&mut self, out: &mut Out<'_>) {
        let Some(now) = self.now.filter(|h| h.id.is_none()) else {
            return;
        };
        self.flush_path(now.state, out);
        let mut item = out.item(STATE, now.start);
        item.set(TAP_STATE, self.named(now.state));
        self.now = Some(Held {
            id: Some(item.id()),
            ..now
        });
    }

    /// Ends the current state at `at`: its item closes, or a one-clock state joins the path.
    fn leave(&mut self, at: Tick, cut: Option<Why>, out: &mut Out<'_>) {
        match self.now.take() {
            Some(Held {
                state,
                id: Some(id),
                ..
            }) => {
                out.again(id).end(at, Status::Complete, cut);
                self.from = state;
            }
            Some(Held {
                state: Some(s),
                start,
                ..
            }) => self.path.push((s, Span { start, end: at })),
            _ => {}
        }
    }

    /// Goes at `at` from its state to the one that `set` leaves it. A state that acts has an item
    /// however short it was.
    fn enter(&mut self, set: u16, at: Tick, out: &mut Out<'_>) {
        if matches!(single(self.set), Some(SHIFT_DR | SHIFT_IR | RESET)) {
            self.open(out);
        }
        self.leave(at, None, out);
        (self.set, self.now) = (
            set,
            Some(Held {
                state: single(set),
                start: at,
                id: None,
            }),
        );
        if self.path.len() >= PATH_AT_MOST {
            let last = self.path.last().map(|&(s, _)| s);
            self.flush_path(single(set), out);
            self.from = last;
        }
        if single(set) == Some(RESET) {
            self.bypass.fill(None);
        }
    }
}

/// The chain of TAPs, as a binding gives it.
#[derive(Clone, Debug)]
struct Chain {
    has_tdo: bool,
    edge: TdoEdge,
    /// Each TAP's IR length, the TAP nearest TDO first; empty, scans aren't cut.
    irs: Vec<u8>,
}

impl Chain {
    /// `edge` is where TDO is read, where a clock gives it at its fall as well as at its rise.
    fn bind(b: &Bound, has_tdo: bool, edge: TdoEdge) -> Self {
        // Bound, each length is from 1 to `IR_AT_MOST`.
        let irs = b.list(CHAIN).unwrap_or(&[]).iter().map(|&l| l as u8);
        Self {
            has_tdo,
            edge,
            irs: irs.collect(),
        }
    }

    fn start(&self) -> Tap {
        Tap {
            set: ALL,
            now: None,
            path: vec![],
            from: None,
            scan: None,
            lost: false,
            at_fall: self.edge != TdoEdge::Rise,
            votes: 0,
            bypass: vec![None; self.irs.len()],
        }
    }

    /// Known input begins at `at`, the TAP's state not known.
    fn begin(&self, s: &mut Tap, at: Tick, out: &mut Out<'_>) {
        s.now = Some(Held {
            state: None,
            start: at,
            id: None,
        });
        s.open(out);
    }

    /// Input ends: a scan it cuts closes incomplete, and nothing is known of the TAP after it.
    fn cut(&self, s: &mut Tap, cut: Cut, out: &mut Out<'_>) {
        let cause = match cut.why {
            Why::Gap => GAP_CUT,
            _ => ENDS_MID_SCAN,
        };
        self.close_scan(s, cut.at, Status::Incomplete(cause), Some(cut.why), out);
        s.open(out);
        s.leave(cut.at, Some(cut.why), out);
        (s.set, s.lost) = (ALL, true);
        s.bypass.fill(None);
    }

    fn clock(&self, s: &mut Tap, c: &Clocked, out: &mut Out<'_>) {
        if let Some(state @ (SHIFT_DR | SHIFT_IR)) = single(s.set) {
            if s.scan.is_none() {
                s.scan = Some(self.open_scan(state == SHIFT_IR, c, out));
            }
            self.shift(s, c, out);
        }
        let after = step(s.set, c.tms);
        if single(s.set) == single(after) {
            s.set = after;
            s.open(out);
        } else {
            s.enter(after, c.rise, out);
        }
        if matches!(single(after), Some(UPDATE_DR | UPDATE_IR)) {
            self.close_scan(s, c.rise, Status::Complete, None, out);
        }
    }

    /// The TAP goes to Test-Logic-Reset at `at` with no clock, as a cJTAG reset takes it there.
    fn reset(&self, s: &mut Tap, at: Tick, out: &mut Out<'_>) {
        self.close_scan(s, at, Status::Incomplete(RESET_CUT), None, out);
        if single(s.set) != Some(RESET) {
            s.enter(1 << RESET, at, out);
        }
    }

    /// It comes up Offline after a reset that ended at `at`, in Run-Test/Idle.
    fn idle(&self, s: &mut Tap, at: Tick, out: &mut Out<'_>) {
        match &mut s.now {
            // The reset took it through Test-Logic-Reset for no time.
            Some(now) if now.start == at && now.id.is_none() => {
                now.state = Some(IDLE);
                s.set = 1 << IDLE;
            }
            _ => s.enter(1 << IDLE, at, out),
        }
    }

    fn open_scan(&self, ir: bool, c: &Clocked, out: &mut Out<'_>) -> Scan {
        let kind = if ir { IR_SCAN } else { DR_SCAN };
        let mut item = out.anchored(kind, c.cell.start, c.rise);
        let (tdi_known, tdo_known) = (c.tdi.is_some(), self.has_tdo && c.tdo.is_some());
        if !tdi_known {
            item.set(TDI_VALUE, TWO_WIRE);
        }
        if !tdo_known {
            item.set(TDO_VALUE, self.no_tdo());
        }
        Scan {
            id: item.id(),
            n: 0,
            latest: c.cell.start,
            held: Vec::with_capacity(CHUNK),
            head: vec![],
            tdi_known,
            tdo_known,
            uncounted: ir && tdo_known && self.edge == TdoEdge::IrCapture,
        }
    }

    /// Why a scan's TDO isn't known, where it isn't.
    fn no_tdo(&self) -> Val<'static> {
        match self.has_tdo {
            true => TWO_WIRE.into(),
            false => Val::Unknown(NO_TDO, Some(NEEDS_TDO)),
        }
    }

    fn shift(&self, s: &mut Tap, c: &Clocked, out: &mut Out<'_>) {
        let Some(sc) = &mut s.scan else { return };
        let tdi = c.tdi.filter(|_| sc.tdi_known);
        let tdo = c.tdo_read(s.at_fall).filter(|_| sc.tdo_known);
        if tdi.or(tdo).is_some() {
            sc.held.push(Bit {
                cell: c.cell,
                tdi,
                tdo,
                other: c.tdo_read(!s.at_fall).filter(|_| sc.uncounted),
            });
        }
        if sc.head.len() < MAX_BITS as usize {
            let high = |read: Option<Read>| read.is_some_and(|(v, _)| v);
            sc.head.push(Head {
                tdi: high(c.tdi),
                tdo: high(c.tdo_read(s.at_fall)),
                cell: (!self.irs.is_empty()).then_some(c.cell),
            });
        }
        sc.n = sc.n.saturating_add(1);
        sc.latest = sc.latest.max(c.cell.end);
        let heads = sc.n == 129;
        if !heads && sc.held.len() < CHUNK {
            return;
        }
        if sc.held.len() >= CHUNK {
            follow_capture(sc, &mut s.at_fall, &mut s.votes);
        }
        let mut item = out.again(sc.id);
        if heads {
            if sc.tdi_known {
                let head = Packed::of(sc.head.iter().take(128).map(|h| h.tdi));
                item.set(TDI_HEAD, head.val());
            }
            if sc.tdo_known {
                let head = Packed::of(sc.head.iter().take(128).map(|h| h.tdo));
                item.set(TDO_HEAD, head.val());
            }
        }
        if sc.held.len() >= CHUNK {
            sc.give(&mut item);
        }
    }

    fn close_scan(
        &self,
        s: &mut Tap,
        end: Tick,
        status: Status,
        cut: Option<Why>,
        out: &mut Out<'_>,
    ) {
        let Some(mut sc) = s.scan.take() else {
            return;
        };
        follow_capture(&mut sc, &mut s.at_fall, &mut s.votes);
        // A scan cut short updates no register, and its cause says why it is whole.
        let split = match (status, sc.id.kind == IR_SCAN) {
            _ if self.irs.is_empty() => Ok(()),
            (Status::Complete, true) => self.split_ir(&sc, &mut s.bypass, out),
            (Status::Complete, false) => self.split_dr(&sc, &s.bypass, out),
            _ => Ok(()),
        };
        let mut item = out.again(sc.id);
        sc.give(&mut item);
        item.set(LENGTH, Val::Word(sc.n.into()));
        if sc.n <= MAX_BITS {
            if sc.tdi_known {
                item.set(TDI_VALUE, Packed::of(sc.head.iter().map(|h| h.tdi)).val());
            }
            if sc.tdo_known {
                item.set(TDO_VALUE, Packed::of(sc.head.iter().map(|h| h.tdo)).val());
            }
        }
        if let Err(why) = split {
            item.set(SPLIT, why);
        }
        item.end(end.max(sc.latest), status, cut);
    }

    /// An IR scan of the chain's length cut into each TAP's instruction, which each TAP holds
    /// from then. One of another length shifts another chain: no instruction is known after it.
    fn split_ir(
        &self,
        sc: &Scan,
        bypass: &mut [Option<bool>],
        out: &mut Out<'_>,
    ) -> Result<(), Reason> {
        let total: usize = self.irs.iter().map(|&l| usize::from(l)).sum();
        if sc.n as usize != total || !sc.tdi_known {
            bypass.fill(None);
            return Err(if sc.tdi_known {
                SPLIT_LENGTH
            } else {
                SPLIT_UNKNOWN
            });
        }
        let mut at = 0;
        for (k, (&len, bypass)) in self.irs.iter().zip(bypass).enumerate() {
            let bits = at..at + usize::from(len);
            at = bits.end;
            *bypass = Some(sc.head[bits.clone()].iter().all(|h| h.tdi));
            self.part(sc, INSTRUCTION, k, bits, out);
        }
        Ok(())
    }

    /// A DR scan's part for the one TAP out of BYPASS, where every other is in it: each TAP in
    /// BYPASS holds one bit, and those nearer TDO shift theirs first.
    fn split_dr(
        &self,
        sc: &Scan,
        bypass: &[Option<bool>],
        out: &mut Out<'_>,
    ) -> Result<(), Reason> {
        let mut reads = None;
        for (k, bypass) in bypass.iter().enumerate() {
            if bypass.ok_or(SPLIT_UNKNOWN)? {
                continue;
            }
            if reads.replace(k).is_some() {
                return Err(SPLIT_BYPASS);
            }
        }
        let Some(k) = reads else {
            return Ok(());
        };
        let (n, others) = (sc.n as usize, self.irs.len() - 1);
        if n <= others {
            return Err(SPLIT_LENGTH);
        }
        // `k` is at most `others`, so the end never passes `n`; `k + n` could pass a 32-bit usize.
        let bits = k..n - others + k;
        if bits.end > sc.head.len() {
            return Err(SPLIT_LONG);
        }
        self.part(sc, DATA, k, bits, out);
        Ok(())
    }

    /// TAP `tap`'s part of scan `sc`, bits `bits` of it, as a child of the scan.
    fn part(&self, sc: &Scan, kind: KindId, tap: usize, bits: Range<usize>, out: &mut Out<'_>) {
        let bits = &sc.head[bits];
        let cell = |h: Option<&Head>| h.and_then(|h| h.cell);
        let (Some(first), Some(last)) = (cell(bits.first()), cell(bits.last())) else {
            return;
        };
        let mut item = out.item(kind, first.start).within(sc.id);
        item.set(TAP_INDEX, Val::Word(tap as u64));
        item.set(PART_LENGTH, Val::Word(bits.len() as u64));
        if sc.tdi_known {
            item.set(PART_TDI, Packed::of(bits.iter().map(|h| h.tdi)).val());
        }
        match sc.tdo_known {
            true => item.set(PART_TDO, Packed::of(bits.iter().map(|h| h.tdo)).val()),
            false => item.set(PART_TDO, self.no_tdo()),
        };
        item.close(last.end);
    }

    /// Whether a restored state is one of this chain's: a scan's parts are cut from its head, and
    /// each TAP's instruction kept, by their places.
    fn restore(&self, s: &Tap) -> Result<(), &'static str> {
        let fits = |sc: &Scan| sc.head.len() == sc.n.min(MAX_BITS) as usize;
        if !s.scan.as_ref().is_none_or(fits) {
            return Err("a scan's head that doesn't fit its length");
        }
        if s.bypass.len() != self.irs.len() {
            return Err("a TAP that the chain doesn't have");
        }
        Ok(())
    }
}

impl Scan {
    /// Gives `item`, the scan's, the bits held.
    fn give(&mut self, item: &mut Item<'_>) {
        for (seq, read) in [
            (TDI_BITS, (|b| b.tdi) as fn(&Bit) -> _),
            (TDO_BITS, |b| b.tdo),
        ] {
            let bits = self.held.iter().filter_map(|b| {
                let (value, at): Read = read(b)?;
                Some(Element {
                    at,
                    cell: b.cell,
                    value: value.into(),
                })
            });
            item.elements(seq, bits);
        }
        self.held.clear();
    }
}

/// Counts an IR scan whose held bits show it read at the wrong edge (`TdoEdge::IrCapture`), and at
/// `MOVED_BY` in a row moves the edge and reads its bits there; any other IR scan starts the count
/// again. To be called before the scan's first bits are given.
fn follow_capture(sc: &mut Scan, at_fall: &mut bool, votes: &mut u8) {
    if !std::mem::take(&mut sc.uncounted) {
        return;
    }
    let high = |read: Option<Read>| read.is_some_and(|(v, _)| v);
    let here: Vec<bool> = sc.held.iter().map(|b| high(b.tdo)).collect();
    let there: Vec<bool> = sc.held.iter().map(|b| high(b.other)).collect();
    let (rise, fall) = match at_fall {
        true => (&there, &here),
        false => (&here, &there),
    };
    let wrong = !here.starts_with(&[true, false])
        && there.starts_with(&[true, false])
        && rise[1..] == fall[..fall.len() - 1];
    *votes = if wrong { votes.saturating_add(1) } else { 0 };
    if *votes < MOVED_BY {
        return;
    }
    for (b, h) in sc.held.iter_mut().zip(&mut sc.head) {
        b.tdo = b.other;
        h.tdo = high(b.other);
    }
    (*at_fall, *votes) = (!*at_fall, 0);
}

// ---- On the wire --------------------------------------------------------------------------------

/// A rise waiting for the fall after it, which ends its cell, and the levels sampled.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Rise {
    at: Tick,
    tms: bool,
    tdi: bool,
    tdo: bool,
}

/// What the wire so far leaves JTAG.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wired {
    tap: Tap,
    /// Where input became known last: the run's start or a gap's end.
    floor: Tick,
    /// TCK's last fall since.
    fall: Option<Tick>,
    rise: Option<Rise>,
}

/// JTAG on TCK, TMS, TDI and TDO. TMS and TDI are sampled at each TCK rise, and TDO at the edge
/// `tdo_edge` gives: a change at an edge's own tick counts after it.
///
/// A clock's cell runs from the fall before its rise to the fall after it, each side at most twice
/// the other; so a clock is decoded once its next fall is read.
pub struct Jtag {
    chain: Chain,
}

impl EdgeDecoder for Jtag {
    type State = Wired;

    fn definition() -> Definition {
        Arc::unwrap_or_clone(definition())
    }

    fn bind(b: &Bound) -> Self {
        let edge = TdoEdge::chosen(b.choice(TDO_EDGE));
        Self {
            chain: Chain::bind(b, b.port(TDO), edge),
        }
    }

    fn start(&self, from: Option<Tick>) -> Wired {
        Wired {
            tap: self.chain.start(),
            floor: from.unwrap_or(0),
            fall: None,
            rise: None,
        }
    }

    fn begin(&self, s: &mut Wired, at: Tick, out: &mut Out<'_>) {
        s.floor = at;
        self.chain.begin(&mut s.tap, at, out);
    }

    #[inline]
    fn edge(&self, s: &mut Wired, e: &Edge, out: &mut Out<'_>) {
        if e.rose(TCK) {
            s.rise = Some(Rise {
                at: e.at,
                tms: e.before(TMS),
                tdi: e.before(TDI),
                tdo: e.before(TDO),
            });
        }
        if e.fell(TCK) {
            self.clock(s, Some((e.before(TDO), e.at)), Tick::MAX, out);
            s.fall = Some(e.at);
        }
    }

    fn cut(&self, s: &mut Wired, cut: Cut, out: &mut Out<'_>) -> Option<Tick> {
        let end = match cut.why {
            Why::Gap => Tick::MAX,
            _ => cut.at,
        };
        self.clock(s, None, end, out);
        s.fall = None;
        self.chain.cut(&mut s.tap, cut, out);
        None
    }

    #[inline]
    fn holds(&self, s: &Wired) -> Option<Tick> {
        let next = s.fall.unwrap_or(s.floor);
        Some(s.tap.holds().map_or(next, |t| t.min(next)))
    }

    fn restore(&self, s: &mut Wired) -> Result<(), &'static str> {
        self.chain.restore(&s.tap)
    }
}

impl Jtag {
    /// Decodes the rise waiting, whose cell ends by `end` and at `fall`, with TDO there, where one
    /// came.
    fn clock(&self, s: &mut Wired, fall: Option<Read>, end: Tick, out: &mut Out<'_>) {
        let Some(r) = s.rise.take() else { return };
        // With no fall before it, the TAP's state isn't known yet, and nothing shows the clock's cell.
        let low = r.at - s.fall.unwrap_or(r.at);
        let high = fall.map_or(low, |(_, fall)| fall - r.at);
        let clocked = Clocked {
            rise: r.at,
            cell: Span {
                start: r.at - low.min(2 * high),
                end: (r.at + high.min(2 * low)).min(end),
            },
            tms: r.tms,
            tdi: Some((r.tdi, r.at)),
            tdo: self.chain.has_tdo.then_some((r.tdo, r.at)),
            tdo_fall: fall.filter(|_| self.chain.has_tdo),
        };
        self.chain.clock(&mut s.tap, &clocked, out);
    }
}

// ---- On cJTAG -----------------------------------------------------------------------------------

/// JTAG on cJTAG's output: a clock for each TMS bit of the Standard Protocol, and for each Scan
/// Packet that advances the TAP, which cJTAG gives whole. A cJTAG adapter's chain is cut as a
/// four-wire one is.
pub struct OnCjtag {
    chain: Chain,
}

/// The sequences it reads, by their places in its input's declaration.
const TMS_AT: usize = 0;
const NTDI_AT: usize = 1;
const TDO_AT: usize = 2;

impl StackedDecoder for OnCjtag {
    type State = Tap;

    fn definition() -> Definition {
        Arc::unwrap_or_clone(definition())
    }

    fn bind(b: &Bound) -> Self {
        Self {
            chain: Chain::bind(b, true, TdoEdge::Rise),
        }
    }

    fn start(&self, _: Option<Tick>) -> Tap {
        self.chain.start()
    }

    fn begin(&self, s: &mut Tap, at: Tick, out: &mut Out<'_>) {
        self.chain.begin(s, at, out);
    }

    fn take(&self, s: &mut Tap, item: &Got<'_>, out: &mut Out<'_>) {
        let what = item.name(0);
        match item.id().kind {
            cjtag::JSCAN | cjtag::ESCAPE => {
                for tms in item.elements(TMS_AT) {
                    let clocked = Clocked {
                        rise: tms.at,
                        cell: tms.cell,
                        tms: tms.value == 1,
                        tdi: None,
                        tdo: None,
                        tdo_fall: None,
                    };
                    self.chain.clock(s, &clocked, out);
                }
                if item.id().kind == cjtag::ESCAPE && what == Some(cjtag::RESET_ESCAPE) {
                    self.chain.reset(s, item.end().unwrap_or(item.start()), out);
                }
            }
            cjtag::CHECK if what == Some(cjtag::CHECK_RESETS) => {
                self.chain.reset(s, item.end().unwrap_or(item.start()), out);
            }
            cjtag::OFFLINE if what == Some(cjtag::BY_START_UP) => {
                self.chain.idle(s, item.start(), out);
            }
            cjtag::PACKET => self.packet(s, item, out),
            _ => {}
        }
    }

    fn cut(&self, s: &mut Tap, cut: Cut, _: Tick, out: &mut Out<'_>) {
        self.chain.cut(s, cut, out);
    }

    fn holds(&self, s: &Tap) -> Option<Tick> {
        s.holds()
    }

    fn restore(&self, s: &mut Tap) -> Result<(), &'static str> {
        self.chain.restore(s)
    }
}

impl OnCjtag {
    fn packet(&self, s: &mut Tap, item: &Got<'_>, out: &mut Out<'_>) {
        // The places in its fields' declaration.
        let [tms, tdi, tdo, advance] = std::array::from_fn(|k| match item.field(k) {
            Some(Val::Bool(b)) => Some(b),
            _ => None,
        });
        let at = |seq| item.elements(seq).next().map(|e| e.at);
        let ntdi_at = at(NTDI_AT);
        let (Some(tms), Some(rise), Some(end), None | Some(true)) =
            (tms, at(TMS_AT).or(ntdi_at), item.end(), advance)
        else {
            return;
        };
        let clocked = Clocked {
            rise,
            cell: Span {
                start: item.start(),
                end,
            },
            tms,
            tdi: tdi.zip(ntdi_at),
            tdo: tdo.zip(at(TDO_AT)),
            tdo_fall: None,
        };
        self.chain.clock(s, &clocked, out);
    }
}

/// What makes JTAG, on the wire or on cJTAG as its input is bound.
pub fn makes() -> Makes {
    let (wire, mut makes) = (run::edges::<Jtag>(), run::items::<OnCjtag>());
    let (factory, restorer) = (makes.factory, makes.restorer);
    makes.factory = Box::new(move |b, from| match b.input() {
        FROM_CJTAG => factory(b, from),
        _ => (wire.factory)(b, from),
    });
    makes.restorer = Box::new(move |b, bytes| match b.input() {
        FROM_CJTAG => restorer(b, bytes),
        _ => (wire.restorer)(b, bytes),
    });
    makes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scan's parts are cut from its first bits by their places, and an IR scan gives each of the
    /// chain's TAPs its instruction.
    #[test]
    fn a_state_holds_a_scans_first_bits_and_the_chains_taps() {
        let chain = |irs: &[u8]| Chain {
            has_tdo: true,
            edge: TdoEdge::Rise,
            irs: irs.to_vec(),
        };
        let restores = |n, held| {
            let bit = Head {
                tdi: false,
                tdo: false,
                cell: None,
            };
            let mut s = chain(&[4]).start();
            s.scan = Some(Scan {
                id: Id::new(DR_SCAN, 0),
                n,
                latest: 0,
                held: vec![],
                head: vec![bit; held],
                tdi_known: true,
                tdo_known: true,
                uncounted: false,
            });
            chain(&[4]).restore(&s).is_ok()
        };
        assert!(restores(0, 0) && restores(255, 255) && restores(256, 256) && restores(257, 256));
        assert!(!restores(4, 3) && !restores(4, 5));
        assert!(!restores(257, 255) && !restores(257, 257));
        let s = chain(&[4]).start();
        assert!(chain(&[4]).restore(&s).is_ok());
        assert!(chain(&[]).restore(&s).is_err() && chain(&[4, 6]).restore(&s).is_err());
    }
}
