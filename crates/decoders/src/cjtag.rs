//! cJTAG (IEEE 1149.7, TAP.7) on TCKC and TMSC: escapes, the Standard Protocol's TMS bits,
//! control levels and commands, Check Packets, scan formats, and the OScan1, 2, 5 and 6 Scan
//! Packets with their elements. JTAG (`jtag`) stacks on it: a clock per Standard Protocol bit and per
//! Scan Packet that advances the TAP.
//!
//! A bit is TMSC's level when TCKC falls, and its TMSC edges while TCKC is high make an escape.
//! Activation is followed by command, as the project's probe does it, or by a Selection Sequence
//! after a selection escape or a Selection Alert. A controller Offline at start-up (the `start_up`
//! setting, until a CNFG0 read's DAS bit says) waits for one after each reset escape. Offline
//! stretches after a deselection escape or a Deselection Alert are marked. Test-Logic-Reset brings
//! back the default scan format and the Standard Protocol (table 11-8).
//!
//! A three-part command's CR scan is named by its command and operand (table 9-4), with its TDI and
//! TDO bits and the register value they carry, where the Advanced Protocol puts them on TMSC; where
//! CGM sends it to the EPU bypass bit instead, it is named so. Those scan formats are Star-2
//! operation (13.1), so a string has no other controllers' bits around it (table 9-11 with m and n
//! zero). What is not decoded (ready and delay elements, transport packets, other scan formats)
//! ends what it interrupts, incomplete, with that as the cause; framing resumes at the next reset
//! or selection escape.
//!
//! Who drives each TDO element follows the TDO Bit Drive Policy (14.8), from the group counts the
//! controller keeps of the commands and SSDs it sees: the target, no one, or unknown, for a reason.
//! Until a reset or Test-Logic-Reset makes those counts known, the setting `assume_qualified`
//! assumes the target drives.
//!
//! A Scan Packet with a TDO element is also a frame: its packets, a packet being one TCKC period,
//! carry one JTAG bit, or none before a Check Packet. A frame runs from its first element's rise to
//! the rise after its TDO element, and its TDO packet, a part of it, from the TDO element's rise to
//! that same rise. Each span takes the rise it ends at, so a frame meets the next one's first tick.
//! A Scan Packet whose TDO element runs from fall to fall for less than the setting `tdo_at_least`
//! names no driver at all: the target has not had time to drive TDO. Who drives an element holds
//! from the fall before its rise where the low phase between is inside a burst (`burst_gap`), as
//! after a TDO element, when the probe takes TMSC back at the fall.

mod tap7;

use crate::jtag::Packed;
use escapement_tickwave_decode::contract::{Cut, Edge, EdgeDecoder, Element, Item, Out, Val, Why};
use escapement_tickwave_decode::{
    Bound, Cause, Definition, ElementType, FieldId, FieldType, Id, KindDecl, KindId, Label,
    Measure, Notation, PortDecl, Reason, Role, Schema, SeqId, Setting, SettingDecl, SettingId,
    Span, Status, Tick, Time, field, name, seq,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tap7::{
    Cr, Drive, Driver, Escape, Ev, MNEMONICS, Offline, Outcome, Path, Response, Selection, Ssd,
    SsdKind, Tap7, format_name,
};

pub const TCKC: u8 = 0;
pub const TMSC: u8 = 1;

pub const ESCAPE: KindId = KindId(0);
pub const JSCAN: KindId = KindId(1);
pub const LEVEL: KindId = KindId(2);
pub const CHECK: KindId = KindId(3);
pub const COMMAND: KindId = KindId(4);
pub const FORMAT: KindId = KindId(5);
pub const PACKET: KindId = KindId(6);
pub const SELECTION: KindId = KindId(7);
pub const OFFLINE: KindId = KindId(8);
pub const CR_SCAN: KindId = KindId(9);
pub const ALERT: KindId = KindId(10);
pub const SSD: KindId = KindId(11);
pub const FRAME: KindId = KindId(12);
pub const TDO_PACKET: KindId = KindId(13);

/// `ESCAPE`'s fields and sequences: in the Standard Protocol a selection or deselection escape's
/// bit is a TMS bit.
pub const TOGGLES: FieldId = FieldId(0);
pub const MEANING: FieldId = FieldId(1);
pub const RESPONSE: FieldId = FieldId(2);
pub const TOGGLE_BITS: SeqId = SeqId(0);
pub const ESCAPE_TMS: SeqId = SeqId(1);
/// `JSCAN`'s field and sequence.
pub const PROTOCOL: FieldId = FieldId(0);
pub const JSCAN_TMS: SeqId = SeqId(0);
/// `LEVEL`'s fields.
pub const CONTROL_LEVEL: FieldId = FieldId(0);
pub const LEVEL_USE: FieldId = FieldId(1);
/// `CHECK`'s field and sequence.
pub const RESULT: FieldId = FieldId(0);
pub const CHECK_BITS: SeqId = SeqId(0);
/// `COMMAND`'s fields.
pub const OPCODE: FieldId = FieldId(0);
pub const OPERAND: FieldId = FieldId(1);
pub const EFFECT: FieldId = FieldId(2);
pub const SHIFTS: FieldId = FieldId(3);
/// `FORMAT`'s fields.
pub const SCAN_FORMAT: FieldId = FieldId(0);
pub const SAMPLING: FieldId = FieldId(1);
/// `PACKET`'s fields and sequences.
pub const PACKET_FORMAT: FieldId = FieldId(0);
pub const NTDI: FieldId = FieldId(1);
pub const PACKET_TMS: FieldId = FieldId(2);
pub const PAD: FieldId = FieldId(3);
pub const PACKET_TDO: FieldId = FieldId(4);
pub const PACKET_TDI: FieldId = FieldId(5);
pub const ADVANCE: FieldId = FieldId(6);
pub const DRIVER: FieldId = FieldId(7);
pub const NTDI_BITS: SeqId = SeqId(0);
pub const TMS_BITS: SeqId = SeqId(1);
pub const PAD_BITS: SeqId = SeqId(2);
pub const TDO_BITS: SeqId = SeqId(3);
/// `SELECTION`'s fields and sequence.
pub const BRANCH: FieldId = FieldId(0);
pub const PARKING: FieldId = FieldId(1);
pub const PROTECT: FieldId = FieldId(2);
pub const FORM: FieldId = FieldId(3);
pub const SELECTED_FORMAT: FieldId = FieldId(4);
pub const READY: FieldId = FieldId(5);
pub const DELAY: FieldId = FieldId(6);
pub const TRANSPORT_STATES: FieldId = FieldId(7);
pub const OUTCOME: FieldId = FieldId(8);
pub const SELECTION_BITS: SeqId = SeqId(0);
/// `OFFLINE`'s field.
pub const OFFLINE_BY: FieldId = FieldId(0);
/// `CR_SCAN`'s fields.
pub const REGISTER: FieldId = FieldId(0);
pub const CR_LENGTH: FieldId = FieldId(1);
pub const CR_TDI: FieldId = FieldId(2);
pub const CR_TDO: FieldId = FieldId(3);
pub const CR_VALUE: FieldId = FieldId(4);
pub const CR_MEANING: FieldId = FieldId(5);
/// `ALERT`'s field: which alert, by its index in `ALERTS`.
pub const ALERT_IS: FieldId = FieldId(0);
/// `SSD`'s fields.
pub const DIRECTIVE: FieldId = FieldId(0);
pub const SSD_CID: FieldId = FieldId(1);
pub const SSD_TCA: FieldId = FieldId(2);
pub const SSD_OUTCOME: FieldId = FieldId(3);
pub const SSD_STATE: FieldId = FieldId(4);
/// `FRAME`'s field: how many packets, TCKC periods, it takes.
pub const PACKETS: FieldId = FieldId(0);

pub const PROBE: Role = Role(0);
pub const TARGET: Role = Role(1);

pub const COUNTS_UNKNOWN: Reason = Reason(0);
pub const INHIBITED: Reason = Reason(1);
pub const NOT_ON_TMSC: Reason = Reason(2);
pub const CGM_UNKNOWN: Reason = Reason(3);
pub const SREDGE_UNKNOWN: Reason = Reason(4);
pub const SSD_STATE_UNKNOWN: Reason = Reason(5);
pub const SHORT_TDO: Reason = Reason(6);

pub const GAP_CUT: Cause = Cause(0);
pub const NEEDS_TAP: Cause = Cause(1);
pub const LEVEL_ENDS: Cause = Cause(2);
pub const INTERRUPTED: Cause = Cause(3);
pub const FORMAT_UNFRAMED: Cause = Cause(4);
pub const READY_DELAY: Cause = Cause(5);
pub const TRANSPORT: Cause = Cause(6);
pub const SSD_UNKNOWN: Cause = Cause(7);
pub const RECORDING_ENDS: Cause = Cause(8);

/// `MEANING`'s names, and the first of them, which resets the controller.
pub const MEANINGS: [&str; 4] = ["reset", "selection", "deselection", "custom"];
pub const RESET_ESCAPE: u16 = 0;
/// `RESPONSE`'s names.
pub const RESPONSES: [&str; 4] = [
    "taken",
    "not qualified, ignored",
    "offline, ignored",
    "qualification unknown",
];
/// `RESULT`'s names, and the first of them, which resets the controller.
pub const RESULTS: [&str; 2] = ["reset", "continue"];
pub const CHECK_RESETS: u16 = 0;
/// `BRANCH`'s names: what the Online Activation Code selects (table 11-1).
pub const BRANCHES: [&str; 9] = [
    "every TAP.7 topology",
    "TAP.7 Series",
    "TAP.7 Star-4",
    "TAP.7 Star-2",
    "reserved TAP.7",
    "SlimBus",
    "USB",
    "Arm",
    "reserved technology",
];
/// `PARKING`'s names: the TAPC state the Extension Code requires (table 11-2).
pub const PARKING_STATES: [&str; 4] = [
    "Run-Test/Idle or Test-Logic-Reset",
    "Select-DR-Scan",
    "Pause-IR",
    "Pause-DR",
];
/// `OUTCOME`'s names.
pub const OUTCOMES: [&str; 3] = [
    "candidate",
    "another technology selected",
    "parked in another state",
];
/// `OFFLINE_BY`'s names, and the last of them.
pub const OFFLINE_BYS: [&str; 5] = [
    "a deselection escape",
    "a selection of another technology",
    "a selection needing another parking state",
    "a Deselection Alert",
    "a reset, offline at start-up",
];
pub const BY_START_UP: u16 = 4;
/// `ALERT_IS`'s names.
pub const ALERTS: [&str; 2] = ["Selection", "Deselection"];
/// `DIRECTIVE`'s names (table 20-14).
pub const DIRECTIVES: [&str; 4] = [
    "Deselect All",
    "Select All",
    "Select One by CID",
    "Select One by TCA",
];
/// `SSD_OUTCOME`'s names.
pub const SSD_OUTCOMES: [&str; 2] = ["executed", "aborted"];
/// `SSD_STATE`'s names (table 20-13).
pub const SSD_STATES: [&str; 7] = [
    "SSD_SA",
    "SSD_DA_IR",
    "SSD_DA_DR",
    "SSD_NS_IR",
    "SSD_NS_DR",
    "SSD_IS_IR",
    "SSD_IS_DR",
];
/// `REGISTER`'s names: what a CR scan reaches (table 9-4), and the EPU bypass bit where CGM is 0
/// (table 9-10).
pub const REGISTERS: [&str; 20] = [
    "SGC",
    "CGM",
    "CNFG0[0]",
    "CNFG0[1]",
    "CNFG0[2]",
    "CNFG0[3]",
    "FRESETR",
    "Series detect",
    "reserved bit",
    "private bit",
    "RDBACK0",
    "RDBACK1",
    "CNFG0",
    "CNFG1",
    "CNFG2",
    "CNFG3",
    "reserved string",
    "private string",
    "AT reference",
    "EPU bypass",
];
const BYPASS: u16 = 19;

/// `BRANCH`'s name for an Online Activation Code: OAC[1:0] the technology, OAC[3:2] the branch.
fn branch(oac: u8) -> u16 {
    let (tech, topology) = (u16::from(oac & 3), u16::from(oac >> 2 & 3));
    match (tech, topology) {
        (0, _) => topology,
        (1, _) => 4,
        (2, 0..=2) => 5 + topology,
        _ => 8,
    }
}
/// What a control level is for (5.3.3.3.2): control level 0 and 7's, then 1, 2, 3, 4 and 5, 6.
pub const LEVEL_USES: [&str; 6] = [
    "the debug and test system's",
    "the system test logic's",
    "commands",
    "reserved",
    "custom scan paths",
    "forcing offline",
];

/// What a CR scan reaches (table 9-4): its `REGISTERS` name; whether its value is what the target
/// shifts out (TDO) or what the probe shifts in (TDI), where table 9-4 says; and its width.
fn reached(opcode: u8, operand: u8) -> (u16, Option<bool>, usize) {
    match (opcode, operand) {
        (8, 0 | 1 | 7) => (u16::from(operand), Some(false), 1),
        (8, 2..=6) => (u16::from(operand), Some(true), 1),
        (8, 8..=15) => (8, Some(true), 1),
        (8, _) => (9, None, 1),
        (9, 0..=5) => (10 + u16::from(operand), Some(true), 32),
        (9, 6 | 7) => (16, Some(true), 32),
        (9, _) => (17, None, 32),
        // CIDA's AT reference: TDI in a directed allocation, TDO's wired AND otherwise (9.9.3).
        (_, s) => (18, Some(s & 16 != 0), 36),
    }
}

/// CNFG0's class and revision (table 9-15), from its first eight bits.
fn cnfg0(bits: &[bool]) -> Option<String> {
    let n = |from: usize| {
        (from..from + 4)
            .rev()
            .fold(0u8, |v, k| v << 1 | u8::from(bits[k]))
    };
    if bits.len() < 8 {
        return None;
    }
    let class = match n(0) {
        0 | 15 => "TAP.1 or T0".to_string(),
        c @ 1..=5 => format!("T{c}"),
        _ => "reserved".to_string(),
    };
    Some(format!("class {class}, revision {}", n(4)))
}

fn level_use(level: u8) -> u16 {
    match level {
        1 => 1,
        2 => 2,
        3 => 3,
        4 | 5 => 4,
        6 => 5,
        _ => 0,
    }
}

/// `OPCODE`'s names: TAP.7's command mnemonics, then "reserved" for opcodes past them.
pub fn opcodes() -> Vec<&'static str> {
    MNEMONICS.iter().copied().chain(["reserved"]).collect()
}

pub fn schema() -> Schema {
    let bit = || ElementType::Bit;
    let text = |max| FieldType::Text { max };
    let names = |list: &[&'static str]| FieldType::Name(list.iter().map(|&n| name(n)).collect());
    // Rows, top to bottom: the scan format in force, the control level, what lies inside a level,
    // and the bits on the wire (escapes, Standard Protocol TMS bits and Scan Packets), which every
    // row above spans.
    Schema::new(vec![
        KindDecl::new("escape")
            .with_row(3)
            .with_fields(vec![
                field("toggles", FieldType::Word { bits: 8 }).in_notation(Notation::Decimal),
                field("meaning", names(&MEANINGS)),
                field("response", names(&RESPONSES)),
            ])
            .with_sequences(vec![seq("toggles", bit()), seq("tms", bit())])
            .with_labels(vec![
                Label::default().field(MEANING).text(" escape"),
                Label::default().field(MEANING),
            ]),
        KindDecl::new("jscan")
            .with_row(3)
            .with_fields(vec![field("protocol", names(&["Standard (JScan)"]))])
            .with_sequences(vec![seq("tms", bit())])
            .with_labels(vec![
                Label::default().field(PROTOCOL),
                Label::default().text("JScan"),
            ]),
        KindDecl::new("level")
            .with_row(1)
            .with_fields(vec![
                field("level", FieldType::Word { bits: 3 }).in_notation(Notation::Decimal),
                field("use", names(&LEVEL_USES)),
            ])
            .with_labels(vec![
                Label::default().text("control level ").field(CONTROL_LEVEL),
                Label::default().text("CL ").field(CONTROL_LEVEL),
            ]),
        KindDecl::new("check")
            .with_row(2)
            .with_parents(["level"])
            .with_fields(vec![field("result", names(&RESULTS))])
            .with_sequences(vec![seq("bits", bit())])
            .with_labels(vec![
                Label::default().text("check ").field(RESULT),
                Label::default().field(RESULT),
            ]),
        KindDecl::new("command")
            .with_row(2)
            .with_parents(["level"])
            .with_fields(vec![
                field("opcode", names(&opcodes())),
                field("operand", FieldType::Word { bits: 5 }).in_notation(Notation::Decimal),
                field("effect", text(64)),
                field("shifts", text(32)),
            ])
            .with_labels(vec![
                Label::default().field(OPCODE).text(" ").field(OPERAND),
                Label::default().field(OPCODE),
            ]),
        KindDecl::new("format")
            .with_fields(vec![
                field("format", text(16)),
                field("sampling", names(&["TCKC rise", "TCKC fall"])),
            ])
            .with_labels(vec![
                (Label::default().field(SCAN_FORMAT))
                    .text(", sampled at ")
                    .field(SAMPLING),
                Label::default().field(SCAN_FORMAT),
            ]),
        KindDecl::new("packet")
            .with_row(3)
            .with_fields(vec![
                field("format", text(16)),
                field("ntdi", FieldType::Bool).with_short("n"),
                field("tms", FieldType::Bool),
                field("pad", FieldType::Bool),
                field("tdo", FieldType::Bool),
                field("tdi", FieldType::Bool),
                field("advance", FieldType::Bool),
                field("driver", names(&["probe", "target", "no one"])),
            ])
            .with_sequences(vec![
                seq("ntdi", bit()),
                seq("tms", bit()),
                seq("pad", bit()),
                seq("tdo", bit()),
            ])
            .with_labels(vec![Label::default().field(PACKET_FORMAT)]),
        KindDecl::new("selection")
            .with_row(3)
            .with_fields(vec![
                field("branch", names(&BRANCHES)),
                field("parking state", names(&PARKING_STATES)),
                field("protect", FieldType::Bool),
                field("form", names(&["long", "short"])),
                field("format", text(16)),
                field("RDYC", FieldType::Word { bits: 2 }).in_notation(Notation::Decimal),
                field("DLYC", FieldType::Word { bits: 2 }).in_notation(Notation::Decimal),
                field("TPST", FieldType::Word { bits: 5 }),
                field("outcome", names(&OUTCOMES)),
            ])
            .with_sequences(vec![seq("bits", bit())])
            .with_labels(vec![
                Label::default().text("selection: ").field(OUTCOME),
                Label::default().text("selection"),
            ]),
        KindDecl::new("offline")
            .with_fields(vec![field("by", names(&OFFLINE_BYS))])
            .with_labels(vec![Label::default().text("offline")]),
        KindDecl::new("cr-scan")
            .with_row(2)
            .with_parents(["level"])
            .with_fields(vec![
                field("register", names(&REGISTERS)),
                field("length", FieldType::Word { bits: 32 }).in_notation(Notation::Decimal),
                field(
                    "tdi",
                    FieldType::Bits {
                        max: tap7::CR_KEPT as u32,
                    },
                ),
                field(
                    "tdo",
                    FieldType::Bits {
                        max: tap7::CR_KEPT as u32,
                    },
                ),
                field("value", FieldType::Bits { max: 36 }),
                field("meaning", text(64)),
            ])
            .with_labels(vec![
                Label::default().field(REGISTER).text(" ").field(CR_VALUE),
                Label::default().field(REGISTER),
            ]),
        // On the top row with the Offline stretches alerts begin and end.
        KindDecl::new("alert")
            .with_fields(vec![field("alert", names(&ALERTS))])
            .with_labels(vec![
                Label::default().field(ALERT_IS).text(" Alert"),
                Label::default().text("alert"),
            ]),
        KindDecl::new("ssd")
            .with_row(2)
            .with_fields(vec![
                field("directive", names(&DIRECTIVES)),
                field("CID", FieldType::Word { bits: 4 }),
                field("TCA", FieldType::Word { bits: 35 }),
                field("outcome", names(&SSD_OUTCOMES)),
                field("SSD state", names(&SSD_STATES)),
            ])
            .with_labels(vec![
                Label::default()
                    .field(DIRECTIVE)
                    .text(" ")
                    .field(SSD_OUTCOME),
                Label::default().field(DIRECTIVE),
                Label::default().text("SSD"),
            ]),
        // A frame takes the rise the next one starts at, so two meet: a lane each.
        KindDecl::new("frame")
            .with_row(4)
            .with_lanes(2)
            .with_fields(vec![
                field("packets", FieldType::Word { bits: 2 }).in_notation(Notation::Decimal),
            ])
            .with_labels(vec![Label::default().field(PACKETS).text(" packets")])
            .with_measure(Measure::Duration, "TCKC"),
        KindDecl::new("tdo")
            .with_row(5)
            .with_parents(["frame"])
            .with_labels(vec![Label::default().text("TDO packet")])
            .with_measure(Measure::Period, "TCKC"),
    ])
    .with_roles(["probe", "target"])
    .with_reasons([
        "the controller's group counts are not known, so its drive of TDO is not either",
        "this controller is not the one member its count allows: another may drive it, or none",
        "in the Standard Protocol, TDI and TDO are not on TMSC",
        "CGM unknown, so the scan may reach the EPU bypass bit instead",
        "SREDGE unknown: no reset decoded, or stored conditionally while CGM was unknown",
        "the SSD state is unknown: no reset decoded, a selection by TCA, or SSDs off TMSC",
        "the TDO element runs shorter than tdo_at_least, too short for the target to drive TDO",
    ])
    .with_causes([
        "a recording gap interrupts it",
        "the TAP state is needed to frame scan packets",
        "the control level ends first",
        "an escape interrupts it",
        "a scan format this decoder does not frame",
        "ready or delay elements change the framing",
        "transport packets change the framing",
        "an escape whose qualification the unknown SSD state decides",
        "the recording ends before the rise that ends it",
    ])
    .with_rows([
        "format",
        "control",
        "commands",
        "packets",
        "frames",
        "TDO packets",
    ])
    // One on each row, and a frame with its TDO packet waiting for the next rise.
    .with_open_at_most(6)
}

/// Whether the target is assumed to drive the TDO elements where the controller's group counts
/// are not known: from the start, or after a gap or lost framing, until a reset.
pub const ASSUME_QUALIFIED: SettingId = SettingId(0);

/// The qualification setting, as a binding gives it.
pub fn assume_qualified(on: bool) -> (&'static str, Setting) {
    ("assume_qualified", Setting::Flag(on))
}

/// Whether a reset leaves the controller Online or Offline (11.4.1.5): the names of the setting
/// `start_up`.
pub const START_UP: SettingId = SettingId(1);
pub const START_UPS: [&str; 2] = ["online", "offline"];

/// The start-up setting, as a binding gives it.
pub fn start_up(offline: bool) -> (&'static str, Setting) {
    (
        "start_up",
        Setting::Name(name(START_UPS[usize::from(offline)])),
    )
}

/// The least time a TDO element runs from fall to fall for its Scan Packet to name drivers; 0 for
/// every one.
pub const TDO_AT_LEAST: SettingId = SettingId(2);

/// The TDO setting, as a binding gives it.
pub fn tdo_at_least(t: Time) -> (&'static str, Setting) {
    ("tdo_at_least", Setting::Time(t))
}

/// The longest low phase of TCKC inside a burst; 0 for four times the period before it.
pub const BURST_GAP: SettingId = SettingId(3);

/// The burst setting, as a binding gives it.
pub fn burst_gap(t: Time) -> (&'static str, Setting) {
    ("burst_gap", Setting::Time(t))
}

/// Who drives TMSC through OScan6's PAD element: the names of the setting `pad`. IEEE 1149.7
/// lets the probe drive it to either level or leave TMSC undriven (25.4.1.4), and the wire shows
/// no difference.
pub const PAD_DRIVER: SettingId = SettingId(4);
pub const PAD_DRIVERS: [&str; 2] = ["probe", "nobody"];

/// The PAD setting, as a binding gives it.
pub fn pad(nobody: bool) -> (&'static str, Setting) {
    ("pad", Setting::Name(name(PAD_DRIVERS[usize::from(nobody)])))
}

pub fn definition() -> Arc<Definition> {
    Arc::new(
        Definition::new("cjtag", 1, schema())
            .with_versions(3, 2)
            .with_ports([
                PortDecl::new("TCKC").about("The clock. A bit is TMSC's level at its fall."),
                PortDecl::new("TMSC")
                    .about(
                        "The data line, carrying TMS, TDI and TDO in turn, and the escapes on its \
                         edges while TCKC is high.",
                    )
                    .shared(),
            ])
            .with_settings(vec![
                SettingDecl::flag("assume_qualified", false)
                    .label("TDO driven while unknown")
                    .about(
                        "Whether the target is taken to drive TDO where the controller's counts \
                         are not known, until a reset makes them known.",
                    )
                    .output_only(["driver"]),
                SettingDecl::choice("start_up", START_UPS, 0)
                    .label("After a reset")
                    .about("Whether a reset leaves the controller online or offline."),
                SettingDecl::time("tdo_at_least", Time::ZERO)
                    .label("Least TDO element")
                    .about(
                        "The least time a TDO element runs from fall to fall for the target to \
                         have driven it: a Scan Packet whose TDO element runs shorter names no \
                         driver. 0 takes every one.",
                    )
                    .output_only(["driver"]),
                SettingDecl::time("burst_gap", Time::ZERO).label("Gap inside a burst").about(
                    "The longest low phase of TCKC inside a burst: who drives TMSC through a Scan \
                     Packet element runs from the fall before its rise across a shorter one. 0 \
                     takes one no longer than four times the period before it.",
                ),
                SettingDecl::choice("pad", PAD_DRIVERS, 0)
                    .label("PAD driver")
                    .about(
                        "Who drives TMSC through OScan6's PAD element: the probe, as reference \
                         probes do, or nobody. The standard allows either.",
                    )
                    .output_only::<&str>([]),
            ]),
    )
}

// ---- The decoder ------------------------------------------------------------------------------

/// The most TMSC toggles one TCKC high phase keeps: eight already mean reset.
const TOGGLES_AT_MOST: usize = 16;

/// A Scan Packet's element, until the packet is whole.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Slot {
    format: u8,
    value: bool,
    driver: Driver,
    at: Tick,
    /// The rise its TCKC period starts at.
    rise: Tick,
    cell: Span,
    /// Where its stretch starts for who drives TMSC: the fall before its rise inside a burst,
    /// else its cell's start.
    from: Tick,
}

/// One TCKC high phase, as its fall ends it.
#[derive(Clone, Copy, Debug)]
struct Phase {
    /// Its rise, or where the lines became known.
    rise: Tick,
    /// Where the target samples its bit.
    at: Tick,
    /// The bit's cell, which ends at the fall.
    cell: Span,
}

impl Phase {
    fn element(&self, value: bool) -> Element {
        Element {
            at: self.at,
            cell: self.cell,
            value: value.into(),
        }
    }
}

/// What the wire so far leaves of a cJTAG session.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    tap: Tap7,
    /// Where the lines became known: the start or a gap's end. No cell starts before it.
    floor: Tick,
    /// TCKC's last rise and fall since, and the period from the fall before to the last.
    rise: Option<Tick>,
    fall: Option<Tick>,
    period: Option<Tick>,
    /// TMSC's edges since the rise.
    toggles: Vec<Tick>,
    slots: Vec<Slot>,
    /// The items open.
    jscan: Option<Id>,
    check: Option<Id>,
    selection: Option<Id>,
    offline: Option<Id>,
    level: Option<Id>,
    format: Option<(Id, u8)>,
    /// A frame and its TDO packet, open until the next rise ends them.
    frame: Option<(Id, Id)>,
    /// Where a Selection Alert being matched started: its item opens there once it completes.
    alert_from: Option<Tick>,
    /// Where the last Scan Packet started and ended, where the one before it ended, and where an SSD
    /// under way started.
    packet: Span,
    before_to: Tick,
    ssd_from: Option<Tick>,
    /// The starts of the last two DR scans: a command's two parts.
    dr_begins: [Tick; 2],
    /// One phase's events, empty between two: kept to reuse.
    #[serde(skip)]
    events: Vec<Ev>,
}

/// TAP.7 on TCKC and TMSC, with its settings. TMSC's changes at one of TCKC's edges belong to the
/// phase after it.
pub struct Cjtag {
    /// Whether the target's drive of TDO elements is assumed: nothing on the wire shows it until
    /// decoded TDO data does.
    qualified: bool,
    offline_start: bool,
    tdo_at_least: Tick,
    burst_gap: Tick,
    /// Whether the probe drives OScan6's PAD element.
    pad_probe: bool,
}

impl EdgeDecoder for Cjtag {
    type State = Session;

    fn definition() -> Definition {
        Arc::unwrap_or_clone(definition())
    }

    fn bind(b: &Bound) -> Self {
        Self {
            qualified: b.flag(ASSUME_QUALIFIED).unwrap_or(false),
            offline_start: b.choice(START_UP) == Some(1),
            tdo_at_least: b.time(TDO_AT_LEAST).unwrap_or(0),
            burst_gap: b.time(BURST_GAP).unwrap_or(0),
            pad_probe: b.choice(PAD_DRIVER) != Some(1),
        }
    }

    fn start(&self, from: Option<Tick>) -> Session {
        let floor = from.unwrap_or(0);
        let none = Span {
            start: floor,
            end: floor,
        };
        Session {
            tap: Tap7::new(self.offline_start),
            floor,
            rise: None,
            fall: None,
            period: None,
            toggles: vec![],
            slots: vec![],
            jscan: None,
            check: None,
            selection: None,
            offline: None,
            level: None,
            format: None,
            frame: None,
            alert_from: None,
            packet: none,
            before_to: floor,
            ssd_from: None,
            dr_begins: [floor; 2],
            events: vec![],
        }
    }

    fn begin(&self, s: &mut Session, at: Tick, _: &mut Out<'_>) {
        s.floor = at;
    }

    #[inline]
    fn edge(&self, s: &mut Session, e: &Edge, out: &mut Out<'_>) {
        if e.rose(TCKC) {
            s.close_frame(e.at + 1, Status::Complete, None, out);
            s.rise = Some(e.at);
            s.toggles.clear();
        }
        if e.fell(TCKC) {
            self.fell(s, e.at, e.before(TMSC), out);
        }
        if e.changed(TMSC) && e.after(TCKC) && s.toggles.len() < TOGGLES_AT_MOST {
            s.toggles.push(e.at);
        }
    }

    /// Gives where a Scan Packet or a Selection Alert cut part-way began.
    fn cut(&self, s: &mut Session, cut: Cut, out: &mut Out<'_>) -> Option<Tick> {
        let packet = s.slots.first().map(|slot| slot.cell.start);
        let unread = s.alert_from.take().into_iter().chain(packet).min();
        let (frame, rest) = match cut.why {
            Why::Gap => (GAP_CUT, Status::Incomplete(GAP_CUT)),
            _ => (RECORDING_ENDS, Status::Complete),
        };
        s.close_frame(cut.at, Status::Incomplete(frame), Some(cut.why), out);
        s.close_all(cut.at, rest, Some(cut.why), out);
        s.tap.gap();
        s.toggles.clear();
        (s.rise, s.fall, s.ssd_from) = (None, None, None);
        unread
    }

    /// The next bit's cell, from the last fall or where the lines became known; a Scan Packet's
    /// elements already framed; a control level or command whose DR scans have begun; an SSD; and a
    /// Selection Alert being matched. An escape starts at a rise, after the last fall.
    #[inline]
    fn holds(&self, s: &Session) -> Option<Tick> {
        let scan = s
            .tap
            .pending_scan()
            .map(|back| s.dr_begins[1 - back.min(1)]);
        let slot = s.slots.first().map(|slot| slot.from);
        [s.alert_from, s.ssd_from, scan, slot]
            .into_iter()
            .flatten()
            .chain([s.fall.unwrap_or(s.floor)])
            .min()
    }

    fn restore(&self, s: &mut Session) -> Result<(), &'static str> {
        match s.tap.holds() {
            true => Ok(()),
            false => Err("a TAP.7 controller past its bounds"),
        }
    }
}

/// Closes an item where it is open.
fn close(id: &mut Option<Id>, at: Tick, status: Status, cut: Option<Why>, out: &mut Out<'_>) {
    if let Some(id) = id.take() {
        out.again(id).end(at, status, cut);
    }
}

/// An item of `kind` from `start`, inside the control level open, if any.
fn in_level<'a>(level: Option<Id>, kind: KindId, start: Tick, out: &'a mut Out<'_>) -> Item<'a> {
    let item = out.item(kind, start);
    match level {
        Some(level) => item.within(level),
        None => item,
    }
}

impl Session {
    fn close_frame(&mut self, at: Tick, status: Status, cut: Option<Why>, out: &mut Out<'_>) {
        if let Some((frame, tdo)) = self.frame.take() {
            out.again(tdo).end(at, status, cut);
            out.again(frame).end(at, status, cut);
        }
    }

    /// Closes every item open but a frame, a stretch of TMS bits complete whatever ends it.
    fn close_all(&mut self, at: Tick, status: Status, cut: Option<Why>, out: &mut Out<'_>) {
        close(&mut self.jscan, at, Status::Complete, cut, out);
        for id in [
            &mut self.check,
            &mut self.selection,
            &mut self.offline,
            &mut self.level,
        ] {
            close(id, at, status, cut, out);
        }
        self.close_format(at, status, cut, out);
        self.slots.clear();
    }

    fn close_format(&mut self, at: Tick, status: Status, cut: Option<Why>, out: &mut Out<'_>) {
        if let Some((id, _)) = self.format.take() {
            out.again(id).end(at, status, cut);
        }
    }

    fn go_offline(&mut self, at: Tick, by: u16, out: &mut Out<'_>) {
        if self.offline.is_none() {
            let mut item = out.item(OFFLINE, at);
            item.set(OFFLINE_BY, Val::Name(by));
            self.offline = Some(item.id());
        }
    }

    fn selection(&mut self, sel: &Selection, t: Tick, out: &mut Out<'_>) {
        let Some(id) = self.selection.take() else {
            return;
        };
        let mut item = out.again(id);
        item.set(BRANCH, Val::Name(branch(sel.oac)));
        if let Some(ec) = sel.ec {
            item.set(PARKING, Val::Name(u16::from(ec & 3)));
            item.set(PROTECT, ec & 4 != 0);
            item.set(FORM, Val::Name(u16::from(ec >> 3 & 1)));
        }
        if let Some(r) = sel.registers {
            let bits = |at: u32, mask: u32| Val::Word((r >> at & mask).into());
            item.set(READY, bits(15, 3));
            item.set(DELAY, bits(17, 3));
            item.set(TRANSPORT_STATES, bits(10, 31));
        }
        let outcome = match sel.outcome {
            Outcome::Candidate { format } => {
                item.set(SELECTED_FORMAT, &*format_name(format));
                0
            }
            Outcome::OtherTechnology => 1,
            Outcome::StateDiffers => 2,
        };
        item.set(OUTCOME, Val::Name(outcome));
        item.close(t);
        if outcome != 0 {
            self.go_offline(t, outcome, out);
        }
    }

    fn cr_scan(&self, cr: &Cr, t: Tick, out: &mut Out<'_>) {
        let mut item = in_level(self.level, CR_SCAN, self.dr_begins[1], out);
        let (register, read, width) = match cr.path {
            Path::Register => reached(cr.opcode, cr.operand),
            // The bypass bit holds no register value.
            Path::Bypass | Path::Unknown => (BYPASS, None, 1),
        };
        if cr.path == Path::Unknown {
            item.set(REGISTER, CGM_UNKNOWN);
            item.set(CR_VALUE, CGM_UNKNOWN);
        } else {
            item.set(REGISTER, Val::Name(register));
        }
        item.set(CR_LENGTH, Val::Word(cr.shifts.into()));
        if cr.on_wire {
            let packed = |bits: &[bool]| Packed::of(bits.iter().copied());
            item.set(CR_TDI, packed(&cr.tdi).val());
            item.set(CR_TDO, packed(&cr.tdo).val());
            if let Some(read) = read {
                let bits = if read { &cr.tdo } else { &cr.tdi };
                let value = &bits[..bits.len().min(width)];
                item.set(CR_VALUE, packed(value).val());
                if let Some(m) = (register == 12).then(|| cnfg0(value)).flatten() {
                    item.set(CR_MEANING, &*m);
                }
            }
        } else {
            item.set(CR_TDI, NOT_ON_TMSC);
            item.set(CR_TDO, NOT_ON_TMSC);
            if read.is_some() {
                item.set(CR_VALUE, NOT_ON_TMSC);
            }
        }
        item.close(t);
    }
}

impl Cjtag {
    /// TCKC falls at `t`, TMSC at `line` before it: a bit, or an escape.
    fn fell(&self, s: &mut Session, t: Tick, line: bool, out: &mut Out<'_>) {
        let rise = s.rise.unwrap_or(s.floor);
        let high = (t - rise).max(1);
        // An element runs from the fall before its rise, the stretch TMSC holds it, unless that
        // fall is far back across a pause.
        let start = (s.fall.filter(|f| rise - f <= 4 * high))
            .unwrap_or(rise - high)
            .max(s.floor);
        let phase = Phase {
            rise,
            at: match s.rise {
                Some(rise) if s.tap.sampled_at_rise() => rise,
                _ => t,
            },
            cell: Span { start, end: t },
        };
        let mut events = std::mem::take(&mut s.events);
        s.tap.phase(line, s.toggles.len(), &mut events);
        for ev in events.drain(..) {
            self.event(s, ev, &phase, out);
        }
        s.events = events;
        s.alert_from = match s.tap.alert_matched() {
            0 => None,
            1 => Some(start),
            _ => s.alert_from,
        };
        (s.period, s.fall) = (s.fall.map(|f| t - f), Some(t));
    }

    /// Where the stretch starts that says who drives TMSC through `phase`'s element: the fall
    /// before its rise where the low phase between is inside a burst, else its cell's start.
    fn driven_from(&self, s: &Session, phase: &Phase) -> Tick {
        let inside = |fall: &Tick| {
            let low = phase.rise - fall;
            match self.burst_gap {
                0 => s.period.is_some_and(|p| low <= 4 * p),
                gap => low < gap,
            }
        };
        let fall = s.fall.filter(inside);
        fall.map_or(phase.cell.start, |f| f.min(phase.cell.start))
    }

    fn event(&self, s: &mut Session, ev: Ev, phase: &Phase, out: &mut Out<'_>) {
        let (from, t) = (phase.cell.start, phase.cell.end);
        match ev {
            Ev::Escape {
                kind,
                response,
                tms,
            } => {
                // An escape carrying a TMS bit takes that bit's whole cell.
                let start = match tms {
                    Some(_) => from,
                    None => (s.rise.or(s.toggles.first().copied())).unwrap_or(phase.rise),
                };
                match response {
                    Some(Response::Unqualified | Response::Offline | Response::Unknown) => {
                        close(&mut s.jscan, start, Status::Complete, None, out);
                    }
                    _ => {
                        let interrupted = Status::Incomplete(INTERRUPTED);
                        close(&mut s.selection, start, interrupted, None, out);
                        s.close_all(start, Status::Complete, None, out);
                    }
                }
                let mut item = out.item(ESCAPE, start);
                item.set(TOGGLES, Val::Word(s.toggles.len() as u64));
                item.set(
                    MEANING,
                    Val::Name(match kind {
                        Escape::Reset => RESET_ESCAPE,
                        Escape::Selection => 1,
                        Escape::Deselection => 2,
                        Escape::Custom => 3,
                    }),
                );
                if let Some(r) = response {
                    item.set(
                        RESPONSE,
                        Val::Name(match r {
                            Response::Taken => 0,
                            Response::Unqualified => 1,
                            Response::Offline => 2,
                            Response::Unknown => 3,
                        }),
                    );
                }
                let toggles = s.toggles.iter().enumerate();
                item.elements(
                    TOGGLE_BITS,
                    toggles.map(|(k, &at)| Element {
                        at,
                        cell: Span { start: at, end: at },
                        value: (k % 2 == 1).into(),
                    }),
                );
                if let Some(tms) = tms {
                    item.elements(ESCAPE_TMS, [phase.element(tms)]);
                }
                item.close(t);
            }
            Ev::SelectionBit(v) => {
                close(&mut s.jscan, from, Status::Complete, None, out);
                let mut item = match s.selection {
                    Some(id) => out.again(id),
                    None => out.item(SELECTION, from),
                };
                item.elements(SELECTION_BITS, [phase.element(v)]);
                s.selection = Some(item.id());
            }
            Ev::Selection(sel) => s.selection(&sel, t, out),
            Ev::Offline(by) => {
                let by = match by {
                    Offline::Deselection => 0,
                    Offline::Alert => 3,
                    Offline::StartUp => BY_START_UP,
                };
                s.go_offline(t, by, out);
            }
            Ev::Alert { selection } => {
                // A Selection Alert spans its bits; a Deselection Alert, the bit that parks the
                // TAPC, whose TMS is already in a JScan stretch that ends with it.
                let start = s.alert_from.filter(|_| selection).unwrap_or(from);
                close(&mut s.jscan, t, Status::Complete, None, out);
                s.close_all(start, Status::Complete, None, out);
                let mut item = out.item(ALERT, start);
                item.set(ALERT_IS, Val::Name(u16::from(!selection)));
                item.close(t);
            }
            Ev::SsdStart => s.ssd_from = Some(s.packet.start),
            Ev::Ssd {
                kind,
                payload,
                executed,
                state,
            } => {
                // Its own bits: the packet that executes or aborts it may start the next.
                let start = s.ssd_from.take().unwrap_or(s.packet.start);
                let mut item = out.item(SSD, start);
                if let Some(k) = kind {
                    let (n, field) = match k {
                        SsdKind::DeselectAll => (0, None),
                        SsdKind::SelectAll => (1, None),
                        SsdKind::SelectCid => (2, Some(SSD_CID)),
                        SsdKind::SelectTca => (3, Some(SSD_TCA)),
                    };
                    item.set(DIRECTIVE, Val::Name(n));
                    if let (Some(f), Some(value)) = (field, payload) {
                        item.set(f, Val::Word(value));
                    }
                }
                item.set(SSD_OUTCOME, Val::Name(u16::from(!executed)));
                item.set(
                    SSD_STATE,
                    match state {
                        Some(Ssd::SelectAll) => Val::Name(0),
                        Some(Ssd::DeselectedIr) => Val::Name(1),
                        Some(Ssd::DeselectedDr) => Val::Name(2),
                        Some(Ssd::NotSelectedIr) => Val::Name(3),
                        Some(Ssd::NotSelectedDr) => Val::Name(4),
                        Some(Ssd::SelectedIr) => Val::Name(5),
                        Some(Ssd::SelectedDr) => Val::Name(6),
                        None => SSD_STATE_UNKNOWN.into(),
                    },
                );
                item.close(s.before_to.max(start));
            }
            Ev::DefaultFormat => s.close_format(t, Status::Complete, None, out),
            Ev::CrScan(cr) => s.cr_scan(&cr, t, out),
            Ev::Standard { tms } => {
                let mut item = match s.jscan {
                    Some(id) => out.again(id),
                    None => {
                        let mut item = out.item(JSCAN, from);
                        item.set(PROTOCOL, Val::Name(0));
                        item
                    }
                };
                item.elements(JSCAN_TMS, [phase.element(tms)]);
                s.jscan = Some(item.id());
            }
            Ev::CheckBit { value, resets } => {
                close(&mut s.jscan, from, Status::Complete, None, out);
                let mut item = match s.check.take() {
                    Some(id) => out.again(id),
                    None => in_level(s.level, CHECK, from, out),
                };
                item.elements(CHECK_BITS, [phase.element(value)]);
                let Some(resets) = resets else {
                    s.check = Some(item.id());
                    return;
                };
                item.set(RESULT, Val::Name(if resets { CHECK_RESETS } else { 1 }));
                item.close(t);
                if resets {
                    s.close_all(t, Status::Complete, None, out);
                }
            }
            Ev::Format(f) => {
                if s.format.is_some_and(|(_, g)| g == f) {
                    return;
                }
                s.close_format(t, Status::Complete, None, out);
                let mut item = out.item(FORMAT, t);
                item.set(SCAN_FORMAT, &*format_name(f));
                item.set(
                    SAMPLING,
                    match s.tap.sampling() {
                        Some(rise) => Val::Name(if rise { 0 } else { 1 }),
                        None => SREDGE_UNKNOWN.into(),
                    },
                );
                s.format = Some((item.id(), f));
            }
            Ev::DrBegin => s.dr_begins = [s.dr_begins[1], from],
            Ev::Level(n) => {
                let mut item = out.item(LEVEL, s.dr_begins[1]);
                item.set(CONTROL_LEVEL, Val::Word(n.into()));
                item.set(LEVEL_USE, Val::Name(level_use(n)));
                s.level = Some(item.id());
            }
            Ev::LevelExit => {
                let ends = Status::Incomplete(LEVEL_ENDS);
                close(&mut s.check, t, ends, None, out);
                close(&mut s.level, t, Status::Complete, None, out);
            }
            Ev::Command(c) => {
                let mut item = in_level(s.level, COMMAND, s.dr_begins[0], out);
                let opcode = u16::from(c.opcode).min(MNEMONICS.len() as u16);
                item.set(OPCODE, Val::Name(opcode));
                item.set(OPERAND, Val::Word(c.operand.into()));
                item.set(EFFECT, &*c.effect);
                item.set(SHIFTS, &*format!("{} and {}", c.shifts.0, c.shifts.1));
                item.close(t);
            }
            Ev::Element {
                format,
                driver,
                value,
            } => {
                close(&mut s.jscan, from, Status::Complete, None, out);
                s.slots.push(Slot {
                    format,
                    value,
                    driver,
                    at: phase.at,
                    rise: phase.rise,
                    cell: phase.cell,
                    from: self.driven_from(s, phase),
                });
            }
            Ev::Packet {
                tdi,
                tms,
                advance,
                drive,
            } => self.packet(s, (tdi, tms, advance), drive, out),
            Ev::NeedContext => s.close_all(t, Status::Incomplete(NEEDS_TAP), None, out),
            Ev::Unsupported(why) => s.close_all(t, Status::Incomplete(why), None, out),
        }
    }

    /// The Scan Packet that the slots hold, of these TDI and TMS, which `advance`s the TAP; and the
    /// frame it is in where it has a TDO element.
    fn packet(
        &self,
        s: &mut Session,
        (tdi, tms, advance): (Option<bool>, bool, bool),
        drive: Drive,
        out: &mut Out<'_>,
    ) {
        let slots = std::mem::take(&mut s.slots);
        let (Some(first), Some(last)) = (slots.first(), slots.last()) else {
            return;
        };
        let ntdi = (NTDI, NTDI_BITS);
        let tms_part = (PACKET_TMS, TMS_BITS);
        let pad = (PAD, PAD_BITS);
        let tdo_part = (PACKET_TDO, TDO_BITS);
        let parts: &[(FieldId, SeqId)] = match *slots {
            [_] => &[tms_part],
            [_, _] => &[ntdi, tdo_part],
            [_, second, _] if second.driver == Driver::Padding => &[ntdi, pad, tdo_part],
            _ => &[ntdi, tms_part, tdo_part],
        };
        let mut item = out.anchored(PACKET, first.from, first.at);
        (s.packet, s.before_to) = (
            Span {
                start: first.cell.start,
                end: last.cell.end,
            },
            s.packet.end,
        );
        item.set(PACKET_FORMAT, &*format_name(first.format));
        // Where the counts are not known, the setting decides.
        let drive = match drive {
            Drive::Unknown if self.qualified => Drive::Target,
            d => d,
        };
        // A TDO element too short for the target to have driven: no driver in the packet.
        let short = match *slots {
            [.., before, last] if last.driver == Driver::Target => {
                last.cell.end - before.cell.end < self.tdo_at_least
            }
            _ => false,
        };
        for (slot, &(field, seq)) in slots.iter().zip(parts) {
            let driver = match slot.driver {
                _ if short => None,
                Driver::Host => Some(PROBE),
                Driver::Target if drive == Drive::Target => Some(TARGET),
                Driver::Padding if self.pad_probe => Some(PROBE),
                Driver::Target | Driver::Padding => None,
            };
            let stretch = Span {
                start: slot.from,
                end: slot.cell.end,
            };
            match driver {
                Some(driver) => item.driven(field, slot.value, stretch, driver),
                None => item.part(field, slot.value, stretch),
            };
            item.elements(
                seq,
                [Element {
                    at: slot.at,
                    cell: slot.cell,
                    value: slot.value.into(),
                }],
            );
            if slot.driver == Driver::Target {
                match drive {
                    Drive::Target if short => item.set(DRIVER, SHORT_TDO),
                    Drive::Target => &mut item,
                    Drive::NoOne => item.set(DRIVER, Val::Name(2)),
                    Drive::Inhibited => item.set(DRIVER, INHIBITED),
                    Drive::Unknown => item.set(DRIVER, COUNTS_UNKNOWN),
                };
            }
        }
        if let Some(v) = tdi {
            item.set(PACKET_TDI, v);
        }
        if !parts.contains(&tms_part) {
            item.set(PACKET_TMS, tms);
        }
        if !advance {
            item.set(ADVANCE, false);
        }
        item.close(last.cell.end);
        if last.driver == Driver::Target {
            let mut frame = out.anchored(FRAME, first.rise, first.at);
            frame.set(PACKETS, Val::Word(slots.len() as u64));
            let id = frame.id();
            drop(frame);
            let tdo = out.anchored(TDO_PACKET, last.rise, last.at).within(id);
            s.frame = Some((id, tdo.id()));
        }
        s.slots = slots;
        s.slots.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_past_the_controllers_counts_is_refused() {
        let cjtag = Cjtag {
            qualified: false,
            offline_start: false,
            tdo_at_least: 0,
            burst_gap: 0,
            pad_probe: true,
        };
        let restores = |tap| {
            let mut s = cjtag.start(None);
            s.tap = tap;
            cjtag.restore(&mut s).is_ok()
        };
        assert!(restores(Tap7::with_counts(7, 0)) && !restores(Tap7::with_counts(8, 0)));
    }
}
