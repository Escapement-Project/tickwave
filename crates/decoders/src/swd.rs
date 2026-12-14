//! Serial Wire Debug (ADIv5.2, B4): each transfer framed from SWDIO sampled at SWCLK's rise, with
//! its request, acknowledge, data and parity as fields and their bits as elements, its parts as
//! items of their own, and an item for each WAIT, FAULT, missing or invalid acknowledge, and wrong
//! data parity; and an item for each run of WAITs to one request.
//!
//! Rise k is the one that samples bit k, counted from the request's start bit, and bit k is on the
//! line from rise k − 1 to rise k: the fields, their bits and who drives the line (the fields'
//! drivers) use those stretches. The parts are the rises they take, from the first's tick to one
//! past the last's, so a part's measure reads exactly those rises' periods: the request (rises 0
//! to 7), the turnaround and acknowledge (8 to the acknowledge's last, which holds the
//! acknowledge), the period after the acknowledge where a read checks it or a write turns the line
//! around (the longer of the two periods that follow the acknowledge's last rise), and the data and
//! parity (a read's 12 to 44, a write's 13 to 45, with one turnaround cycle). Each part is anchored
//! at its first rise. The transfer takes SWCLK's rate over its whole span, as the sessions'
//! transfer does.
//!
//! The probe drives the line until rise 7, which samples the park bit; nobody drives it through
//! the turnaround; the target drives from then until the rise that samples its last bit (a read's
//! parity, else the acknowledge's last). Nobody drives it again until the probe takes it back: at
//! SWDIO's first change after that rise, where the change comes before SWCLK falls after the rise
//! that ends the turnaround, which only the probe can make; else at that rise. Then the probe.
//!
//! A transfer is recognised by its request's start, stop and park bits and its parity, outside
//! the line resets and JTAG-to-SWD selection sequences, which are masked. Recognition looks a
//! bounded number of rises ahead, so a transfer is emitted once the rises after it are held, or at
//! a gap or the end of input, where what the lookahead holds is framed before the rest is dropped.
//!
//! The DP's link state is followed from its own writes (ADIv5.2, B2.2 and B4.2): SELECT's
//! DPBANKSEL (bits 3:0), then at DP address 0x4 under bank 0 CTRL/STAT's ORUNDETECT (bit 0) and
//! under bank 1 DLCR's TURNROUND (bits 9:8, one to four cycles), each from the transfer after the
//! write. A line reset sets the turnaround back to one cycle. With ORUNDETECT set, a WAIT or FAULT
//! keeps an OK transfer's timing (B4.2.6): a read's 33 data cycles are undriven, then a
//! turnaround; a write's turnaround, then 33 the host drives and the target ignores. Until a
//! SELECT write the bank is not known, and a write at 0x4 then changes neither. The settings
//! `turnaround` and `orundetect` give the state at the start.
//!
//! A transfer retries the one before it where that one was a WAIT to the same request, and links
//! to it. A run of WAITs is the WAIT'd transfers so linked: an item from its first's anchor to the
//! anchor of the retry that ends it, taking that retry's acknowledge, or where the next transfer is
//! another request, to its last's end, not retried. Each WAIT and WAIT'd transfer links to its run.
//! A gap ends a run, cut short, and so does the recording's end. Where a run's first WAIT is the
//! first transfer since the decoder's start, a gap or a transfer it dropped, the run may have begun
//! unseen: how many WAITs it holds and how long it lasted are unknown. Its label then keeps its
//! request, and what ended it where something did.

use crate::state;
use escapement_tickwave_decode::{
    Cause, Cut, Decoder, Definition, Element, ElementType, Exchange, Factory, FieldDecl, FieldId,
    FieldType, Id, KindDecl, KindId, Label, LinkDecl, LinkId, LinkTo, Measure, Notation,
    Observation, Observed, Out, Pause, PortDecl, Reason, Ref, Request, Restorer, Role, Schema,
    SeqId, Setting, SettingDecl, SettingId, Span, StateError, Status, Tick, TickLength, Value,
    field, name, seq,
};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, sync::Arc};

pub const SWCLK: u8 = 0;
pub const SWDIO: u8 = 1;

pub const TRANSFER: KindId = KindId(0);
/// The parts: rises 0 to 7; the turnaround and acknowledge; the data and parity.
pub const REQUEST_PART: KindId = KindId(1);
pub const ACK_PART: KindId = KindId(2);
pub const DATA_PART: KindId = KindId(3);
/// The longer of the two periods after the acknowledge: a read's acknowledge check, a write's
/// turnaround.
pub const ACK_CHECK: KindId = KindId(4);
pub const TURNAROUND_PART: KindId = KindId(5);
/// The protocol's errors: an acknowledge other than OK, and an OK transfer's data parity wrong.
pub const WAIT: KindId = KindId(6);
pub const FAULT: KindId = KindId(7);
pub const NO_ACK: KindId = KindId(8);
pub const BAD_ACK: KindId = KindId(9);
pub const PARITY_WRONG: KindId = KindId(10);
/// A run of WAITs to one request.
pub const WAIT_RUN: KindId = KindId(11);

pub const PORT: FieldId = FieldId(0);
pub const DIR: FieldId = FieldId(1);
pub const A: FieldId = FieldId(2);
pub const REQUEST: FieldId = FieldId(3);
pub const TRN: FieldId = FieldId(4);
pub const ACK: FieldId = FieldId(5);
pub const TRN2: FieldId = FieldId(6);
pub const DATA: FieldId = FieldId(7);
pub const PARITY: FieldId = FieldId(8);
/// The line after the probe takes it back, to the transfer's end.
pub const IDLE: FieldId = FieldId(9);

/// The data part's field: present where the clock changes mid-word.
pub const CLOCK: FieldId = FieldId(0);
/// The acknowledge part's field: the acknowledge, as `ACK` names it.
pub const ACKNOWLEDGE: FieldId = FieldId(0);

/// An error's fields: its transfer's request, and an invalid acknowledge's bits.
pub const ERROR_DIR: FieldId = FieldId(0);
pub const ERROR_PORT: FieldId = FieldId(1);
pub const ERROR_A: FieldId = FieldId(2);
pub const ERROR_ACK: FieldId = FieldId(3);

/// A WAIT run's fields after its request's, which it holds as an error does: how many WAITs, how
/// long it lasted, and what came of it, as `THENS` names it.
pub const WAITS: FieldId = FieldId(3);
/// Its span's length as text, for its labels alone: the span itself says as much, as a stretch's
/// span says what the sessions' `period` does.
pub const LASTED: FieldId = FieldId(4);
pub const THEN: FieldId = FieldId(5);

pub const REQUEST_BITS: SeqId = SeqId(0);
pub const ACK_BITS: SeqId = SeqId(1);
pub const DATA_BITS: SeqId = SeqId(2);
pub const PARITY_BITS: SeqId = SeqId(3);

pub const RETRY_OF: LinkId = LinkId(0);
/// A WAIT'd transfer's link to its run.
pub const RUN: LinkId = LinkId(1);
/// A WAIT's link to its run.
pub const IN_RUN: LinkId = LinkId(0);
/// A WAIT run's links: its first WAIT'd transfer, and the retry that ended it.
pub const FIRST: LinkId = LinkId(0);
pub const RETRY: LinkId = LinkId(1);

pub const PROBE: Role = Role(0);
pub const TARGET: Role = Role(1);
pub const NEITHER: Role = Role(2);

/// `PORT`'s names.
pub const AP: u16 = 0;
pub const DP: u16 = 1;
/// `DIR`'s names.
pub const READ: u16 = 0;
pub const WRITE: u16 = 1;
/// `PARITY`'s names: whether the data's parity bit matched it.
pub const PARITY_OK: u16 = 0;
pub const PARITY_BAD: u16 = 1;
/// `ACK`'s names, in this order.
pub const ACKS: [&str; 5] = ["OK", "WAIT", "FAULT", "no response", "invalid"];
/// `THEN`'s names: the acknowledge of the retry that ended a run, or another request after it.
pub const THENS: [&str; 5] = ["OK", "FAULT", "no response", "invalid", "not retried"];
pub const NOT_RETRIED: u16 = 4;
/// A transfer framed whose rises the decoder no longer held: a fault in the decoder, never in
/// the capture, closed incomplete so it shows rather than going missing.
pub const DROPPED: Cause = Cause(0);
/// Why a WAIT run closes incomplete: the recording ends, a gap, or a transfer after it dropped.
pub const RUN_ENDS: Cause = Cause(1);
pub const RUN_GAP: Cause = Cause(2);
pub const RUN_DROPPED: Cause = Cause(3);

/// A transfer's fields, in the order `PORT` to `PARITY` index them: a decoder whose transfers ADIv5
/// reads as it reads SWD's declares these.
pub fn transfer_fields() -> Vec<FieldDecl> {
    vec![
        field("port", FieldType::Name(vec![name("AP"), name("DP")])),
        field("dir", FieldType::Name(vec![name("Read"), name("Write")])),
        field("a", FieldType::Word { bits: 8 }),
        field("request", FieldType::Word { bits: 8 }),
        field("trn", FieldType::Phase),
        field("ack", FieldType::Name(ACKS.map(name).to_vec())),
        field("trn2", FieldType::Phase),
        field("data", FieldType::Word { bits: 32 }),
        field("parity", FieldType::Name(vec![name("ok"), name("bad")])).with_short("P"),
    ]
}

/// A transfer's labels, fullest first: "Read AP 0x0C: OK, 0x00080027".
pub fn transfer_labels() -> Vec<Label> {
    let head = || {
        Label::default()
            .field(DIR)
            .text(" ")
            .field(PORT)
            .text(" ")
            .field(A)
            .text(": ")
            .field(ACK)
    };
    vec![
        head().text(", ").field(DATA),
        head(),
        Label::default().field(PORT),
    ]
}

/// An error over its transfer's request: "WAIT to a read DP 0x0C".
fn error(kind: &'static str, head: &'static str) -> KindDecl {
    KindDecl::new(kind)
        .with_parents(["transfer"])
        .with_row(3)
        .with_fields(error_fields(vec![name("read"), name("write")]))
        .with_labels(vec![
            (Label::default().text(head).text(" to a "))
                .field(ERROR_DIR)
                .text(" ")
                .field(ERROR_PORT)
                .text(" ")
                .field(ERROR_A),
            Label::default().text(head),
        ])
}

fn error_fields(dir: Vec<escapement_tickwave_decode::Name>) -> Vec<FieldDecl> {
    vec![
        field("dir", FieldType::Name(dir)),
        field("port", FieldType::Name(vec![name("AP"), name("DP")])),
        field("a", FieldType::Word { bits: 8 }),
    ]
}

/// A part of a transfer: its rises, labelled `label`, taking `what` on SWCLK.
fn part(kind: &'static str, label: &'static str, what: Measure, row: usize) -> KindDecl {
    KindDecl::new(kind)
        .with_parents(["transfer"])
        .with_row(row)
        .with_labels(vec![Label::default().text(label)])
        .with_measure(what, "SWCLK")
}

pub fn schema() -> Schema {
    let bit = || ElementType::Bit;
    let mut fields = transfer_fields();
    fields.push(field("idle", FieldType::Phase));
    let mut bad_ack = error("bad-ack", "Invalid acknowledge");
    (bad_ack.fields).push(field("ack", FieldType::Bits { max: 3 }).in_notation(Notation::Binary));
    bad_ack.labels.insert(
        0,
        (Label::default()
            .text("Invalid acknowledge ")
            .field(ERROR_ACK))
        .text(" to a ")
        .field(ERROR_DIR)
        .text(" ")
        .field(ERROR_PORT)
        .text(" ")
        .field(ERROR_A),
    );
    let parity = KindDecl::new("parity")
        .with_parents(["transfer"])
        .with_row(3)
        .with_fields(error_fields(vec![name("Read"), name("Write")]))
        .with_labels(vec![
            Label::default().field(ERROR_DIR).text(" data parity wrong"),
            Label::default().text("Data parity wrong"),
        ]);
    let ending = |l: Label| {
        (l.field(WAITS).text(" WAIT in "))
            .field(LASTED)
            .text(", then ")
            .field(THEN)
    };
    let request = || {
        (Label::default().field(ERROR_DIR).text(" "))
            .field(ERROR_PORT)
            .text(" ")
            .field(ERROR_A)
            .text(": ")
    };
    let mut run_fields = error_fields(vec![name("Read"), name("Write")]);
    run_fields.extend([
        field("waits", FieldType::Word { bits: 64 }).in_notation(Notation::Grouped),
        field("lasted", FieldType::Text { max: 32 }),
        field("then", FieldType::Name(THENS.map(name).to_vec())),
    ]);
    // A run's WAIT items lie inside it, so it draws in a row of its own.
    let run = KindDecl::new("wait-run")
        .with_row(4)
        .with_fields(run_fields)
        .with_links(vec![
            LinkDecl::new("first", vec![LinkTo::Own(name("transfer"))]),
            LinkDecl::new("retry", vec![LinkTo::Own(name("transfer"))]),
        ])
        .with_labels(vec![
            ending(request()),
            ending(Label::default()),
            Label::default()
                .field(WAITS)
                .text(" WAIT, then ")
                .field(THEN),
            request().field(WAITS).text(" WAIT"),
            Label::default().field(WAITS).text(" WAIT"),
            // An unseen run's labels come after every label naming the count, so a known
            // run's box draws what it would without them.
            request().text("WAIT run, then ").field(THEN),
            request().text("WAIT run"),
            Label::default().text("WAIT run"),
        ]);
    let in_run = || LinkDecl::new("run", vec![LinkTo::Own(name("wait-run"))]);
    let data = part("data", "Data and parity", Measure::Rate, 1)
        .with_fields(vec![field(
            "clock",
            FieldType::Name(vec![name("changes mid-word")]),
        )])
        .with_labels(vec![
            Label::default()
                .text("Data and parity; the clock ")
                .field(CLOCK),
            Label::default().text("Data and parity"),
        ]);
    Schema::new(vec![
        KindDecl::new("transfer")
            .with_fields(fields)
            .with_sequences(vec![
                seq("request", bit()),
                seq("ack", bit()),
                seq("data", bit()),
                seq("parity", bit()),
            ])
            .with_links(vec![
                LinkDecl::new("retry of", vec![LinkTo::Own(name("transfer"))]),
                in_run(),
            ])
            .with_labels(transfer_labels())
            .with_measure(Measure::Rate, "SWCLK"),
        part("request", "Request", Measure::Rate, 1),
        part("ack", "Turnaround and acknowledge", Measure::Rate, 1)
            .with_fields(vec![field("ack", FieldType::Name(ACKS.map(name).to_vec()))])
            .with_labels(vec![
                Label::default()
                    .text("Turnaround and acknowledge: ")
                    .field(ACKNOWLEDGE),
                Label::default().text("Acknowledge ").field(ACKNOWLEDGE),
                Label::default().field(ACKNOWLEDGE),
                Label::default().text("Turnaround and acknowledge"),
            ]),
        data,
        part("ack-check", "Acknowledge check", Measure::Period, 2),
        part("turnaround", "Turnaround", Measure::Period, 2),
        error("wait", "WAIT").with_links(vec![in_run()]),
        error("fault", "FAULT"),
        error("no-ack", "No acknowledge"),
        bad_ack,
        parity,
        run,
    ])
    .with_roles(["probe", "target", "neither"])
    .with_reasons([
        "with overrun detection on, nothing drives a WAIT or FAULT read's data cycles",
        "its first WAIT is the first transfer since the decoder's start, a gap or a transfer it \
         dropped, so the run may have begun before it",
    ])
    .with_causes([
        "the decoder no longer held the clock rises the transfer spans",
        "the recording ends before a retry or another request ends it",
        "a gap in the recording cuts it",
        "the decoder no longer held the clock rises of the transfer after it",
    ])
    .with_rows(["transfers", "parts", "after ack", "errors", "WAIT runs"])
    // A transfer, one of its parts, and the run it is in.
    .with_open_at_most(3)
}

/// The turnaround at the start, in cycles.
pub const TURNAROUND: SettingId = SettingId(0);
/// CTRL/STAT.ORUNDETECT at the start.
pub const ORUNDETECT: SettingId = SettingId(1);
/// A WAIT or FAULT read's undriven data cycles.
pub const UNDRIVEN: Reason = Reason(0);
/// A WAIT run's count and length where it may have begun before the decoder's input.
pub const UNSEEN: Reason = Reason(1);

/// The ORUNDETECT setting, as a binding gives it: overrun detection on at the start.
pub fn orundetect(on: bool) -> (&'static str, Setting) {
    ("orundetect", Setting::Flag(on))
}

/// The turnaround setting, as a binding gives it.
pub fn turnaround(cycles: u8) -> (&'static str, Setting) {
    ("turnaround", Setting::Int(cycles.into()))
}

pub fn definition() -> Arc<Definition> {
    Arc::new(
        Definition::new("swd", 1, schema())
            .with_versions(3, 2)
            .with_ports([
                PortDecl::new("SWCLK").about("The clock. SWDIO is read at each of its rises."),
                PortDecl::new("SWDIO")
                    .about("The data line, which the probe and the target take turns to drive.")
                    .shared(),
            ])
            .with_settings(vec![
                SettingDecl::int("turnaround", 1..=4, 1).label("Turnaround cycles").about(
                    "The turnaround in cycles where the recording starts, until a DLCR write or \
                     a line reset changes it.",
                ),
                SettingDecl::flag("orundetect", false).label("Overrun detection").about(
                    "Whether overrun detection is on where the recording starts, until a \
                     CTRL/STAT write changes it.",
                ),
            ]),
    )
}

/// Rises the recogniser holds past a candidate before framing it, and the most it holds.
const LOOKAHEAD: usize = 160;
const HELD: usize = LOOKAHEAD + 52;

/// A transfer as the recogniser frames it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub anchor: Tick,
    pub ap: bool,
    pub read: bool,
    pub address: u8,
    pub ack: u8,
    pub word: Option<u32>,
    pub parity: Option<bool>,
    /// Its turnaround, in cycles.
    pub turnaround: usize,
    /// Whether it carries a data phase: an OK one does, and a WAIT or FAULT one with ORUNDETECT
    /// set.
    pub data_phase: bool,
}

impl Transfer {
    /// The rises it spans.
    pub fn rises(&self) -> usize {
        rises(self.data_phase, self.turnaround)
    }
}

fn rises(data_phase: bool, turnaround: usize) -> usize {
    if data_phase {
        44 + 2 * turnaround
    } else {
        11 + 2 * turnaround
    }
}

/// A setting a decoder cannot run with.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BadSetting {
    #[error("a turnaround of {0} cycles: SWD's is 1 to 4")]
    Turnaround(u8),
}

#[derive(Clone, Copy, Debug)]
struct Bit {
    at: Tick,
    value: bool,
    run: u8,
    prior_run: u8,
    masked: bool,
}

/// Transfers framed from bits sampled at the clock's rises.
#[derive(Clone, Debug)]
pub struct Recogniser {
    turnaround: usize,
    /// CTRL/STAT.ORUNDETECT, as the last write to it left it.
    orundetect: bool,
    /// SELECT.DPBANKSEL, as the last SELECT write left it; None before one.
    bank: Option<u8>,
    bits: VecDeque<Bit>,
    /// The last 128 bits pushed, the newest in the top bit.
    recent: u128,
    high: u8,
    after: usize,
    out: VecDeque<Transfer>,
    /// How often each masked sequence was seen: line reset, JTAG-to-SWD, and two selection
    /// sequences.
    pub masks: [u64; 4],
}

/// Masked sequences: the bits, their length, how many bits before and after they mask, and
/// whether they follow a line reset.
const MASKED: [(u128, usize, usize, usize, bool); 4] = [
    (0x19BC0EA2E3DDAFE986852D956209F392, 128, 8, 12, false),
    (0x33BBBBBA, 31, 5, 0, false),
    (0xE3BC, 16, 0, 0, true),
    (0xE79E, 16, 0, 0, true),
];

impl Recogniser {
    /// A recogniser for a turnaround of `cycles`, 1 to 4.
    pub fn new(cycles: u8) -> Result<Self, BadSetting> {
        if !(1..=4).contains(&cycles) {
            return Err(BadSetting::Turnaround(cycles));
        }
        Ok(Self::of(cycles))
    }

    fn of(cycles: u8) -> Self {
        Self {
            turnaround: usize::from(cycles),
            orundetect: false,
            bank: None,
            bits: VecDeque::new(),
            recent: 0,
            high: 0,
            after: 0,
            out: VecDeque::new(),
            masks: [0; 4],
        }
    }

    /// ORUNDETECT set or clear at the start.
    pub fn orundetect(mut self, on: bool) -> Self {
        self.orundetect = on;
        self
    }

    /// A bit the search for a request passes over: one of a line reset's ones, where it is,
    /// sets the turnaround back to one cycle (DLCR.TURNROUND resets to 0b00).
    fn passed(&mut self, b: Option<Bit>) {
        if b.is_some_and(|b| b.run >= 50) {
            self.turnaround = 1;
        }
    }

    /// The DP's link state after OK transfer `t`, a DP write whose data's parity held, wrote it.
    fn follow(&mut self, t: &Transfer) {
        let (1, false, false, Some(w), Some(true)) = (t.ack, t.ap, t.read, t.word, t.parity) else {
            return;
        };
        match (t.address, self.bank) {
            (0x8, _) => self.bank = Some((w & 0xF) as u8),
            (0x4, Some(0)) => self.orundetect = w & 1 == 1,
            (0x4, Some(1)) => self.turnaround = ((w >> 8) & 3) as usize + 1,
            _ => {}
        }
    }

    /// A gap in the input: what the lookahead holds is framed as at the end of input, then the
    /// rest is dropped. A transfer the gap cuts is lost with it. Gives the start of a request the
    /// gap cuts part-way, where the bits held can still begin one.
    fn flush_gap(&mut self) -> Option<Tick> {
        let partial = self.pump(true);
        self.high = 0;
        self.after = 0;
        partial
    }

    pub fn push(&mut self, at: Tick, value: bool) {
        let prior_run = self.high;
        self.high = if value {
            self.high.saturating_add(1)
        } else {
            0
        };
        let masked = self.after > 0;
        self.after = self.after.saturating_sub(1);
        self.bits.push_back(Bit {
            at,
            value,
            run: self.high,
            prior_run,
            masked,
        });
        self.recent = (self.recent >> 1) | (u128::from(value) << 127);
        let n = self.bits.len();
        for (kind, &(pattern, len, before, after, reset)) in MASKED.iter().enumerate() {
            // The deque holds the latest pushes, so where it holds `len` they are `recent`'s top.
            if n < len {
                continue;
            }
            let start = n - len;
            if reset && self.bits[start].prior_run < 50 {
                continue;
            }
            let last = self.recent >> (128 - len);
            let mask = u128::MAX >> (128 - len);
            if last & mask == pattern {
                self.masks[kind] += 1;
                for b in self.bits.range_mut(start.saturating_sub(before)..n) {
                    b.masked = true;
                }
                self.after = self.after.max(after);
            }
        }
        self.pump(false);
    }

    pub fn poll(&mut self) -> Option<Transfer> {
        self.out.pop_front()
    }

    /// The rises it holds.
    pub fn retained(&self) -> usize {
        self.bits.len()
    }

    fn pump(&mut self, flush: bool) -> Option<Tick> {
        let mut partial = None;
        loop {
            if !flush && self.bits.len() < HELD {
                return None;
            }
            let trn = self.turnaround;
            let ack_at = 8 + trn;
            let header = ack_at + 3;
            if self.bits.len() < header {
                if flush {
                    while let Some(first) = self.bits.front() {
                        let b = &self.bits;
                        if first.value
                            && b.iter().take(8).all(|x| x.run < 50)
                            && !b.iter().any(|x| x.masked)
                            && (b.len() < 6
                                || (b[1].value ^ b[2].value ^ b[3].value ^ b[4].value)
                                    == b[5].value)
                            && b.get(6).is_none_or(|x| !x.value)
                            && b.get(7).is_none_or(|x| x.value)
                        {
                            partial.get_or_insert(first.at);
                            break;
                        }
                        self.bits.pop_front();
                    }
                    self.bits.clear();
                }
                return partial;
            }
            let b = &self.bits;
            let valid = b[0].value
                && !b[6].value
                && b[7].value
                && (b[1].value ^ b[2].value ^ b[3].value ^ b[4].value) == b[5].value
                && (0..8).all(|i| b[i].run < 50)
                && (0..header).all(|i| !b[i].masked);
            if !valid {
                let b = self.bits.pop_front();
                self.passed(b);
                continue;
            }
            let ack = (0..3).fold(0, |v, k| v | (u8::from(b[ack_at + k].value) << k));
            let data_phase = ack == 1 || (self.orundetect && matches!(ack, 2 | 4));
            let needed = rises(data_phase, trn);
            if b.len() < needed {
                if flush {
                    partial.get_or_insert(b[0].at);
                    let b = self.bits.pop_front();
                    self.passed(b);
                    continue;
                }
                return None;
            }
            // A later frame consumes any earlier candidate found during resynchronisation.
            partial = None;
            let read = b[2].value;
            let data_at = header + if read { 0 } else { trn };
            // A WAIT or FAULT read's data cycles are undriven, so they hold no word.
            let word = (ack == 1 || (data_phase && !read))
                .then(|| (0..32).fold(0u32, |v, k| v | (u32::from(b[data_at + k].value) << k)));
            let parity = word.map(|word| (word.count_ones() % 2 == 1) == b[data_at + 32].value);
            let t = Transfer {
                anchor: b[0].at,
                ap: b[1].value,
                read,
                address: (u8::from(b[3].value) | u8::from(b[4].value) << 1) * 4,
                ack,
                word,
                parity,
                turnaround: trn,
                data_phase,
            };
            self.follow(&t);
            self.out.push_back(t);
            self.bits.drain(..needed);
            if !flush {
                return None;
            }
        }
    }
}

/// The earliest a transfer whose first rise is `first` can start: the midpoint with the rise
/// before it, or `floor` (the start of input or a gap's end) where none was seen since.
pub fn start_bound(prev: Option<Tick>, floor: Tick, first: Tick) -> Tick {
    prev.map_or(floor, |q| q + (first - q) / 2)
}

/// A clock rise as SWD holds it: its tick, the level it sampled, and where SWCLK next fell, None
/// until seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rise {
    pub at: Tick,
    pub level: bool,
    pub fall: Option<Tick>,
}

impl Rise {
    pub fn new(at: Tick, level: bool) -> Self {
        Self {
            at,
            level,
            fall: None,
        }
    }
}

/// Where the probe has the line back after the target's last bit, sampled at rise `last`: at
/// SWDIO's first change after it, where that comes before SWCLK falls after rise `next`, the one
/// that ends the turnaround; else at `next`. Only the probe can make that change. `changes` are
/// SWDIO's, in order; one at the rise's own tick counts after it. A fall not seen came after
/// every change seen.
fn take_back(r: &[Rise], changes: &[Tick], last: usize, next: usize) -> Tick {
    let moved = changes.get(changes.partition_point(|&c| c < r[last].at));
    match (moved, r[next].fall) {
        (Some(&m), Some(f)) if m < f => m,
        (Some(&m), None) => m,
        _ => r[next].at,
    }
}

/// Whether the clock changes within the periods between rises `a` and `z`: one of the periods
/// inside the quartile fences, as a measure keeps them, is over 1.5 times another.
fn changes_mid_word(r: &[Rise], a: usize, z: usize) -> bool {
    let mut q = [0 as Tick; 32];
    let n = (z - a).min(q.len());
    if n == 0 {
        return false;
    }
    for (k, x) in q[..n].iter_mut().enumerate() {
        *x = r[a + k + 1].at - r[a + k].at;
    }
    let q = &mut q[..n];
    // The fences keep a subset, so where every period passes, the ones kept do too.
    let (lo, hi) = (q.iter().min(), q.iter().max());
    if let (Some(&lo), Some(&hi)) = (lo, hi)
        && 2 * hi <= 3 * lo
    {
        return false;
    }
    q.sort_unstable();
    let (q1, q3) = (q[(n - 1) / 4], q[(3 * (n - 1)).div_ceil(4)]);
    let iqr = (q3 - q1).max(1);
    // Within q1 - 1.5 iqr and q3 + 1.5 iqr, doubled to stay in whole ticks.
    let kept = || {
        q.iter()
            .filter(|&&p| 2 * p >= 2 * q1 - 3 * iqr && 2 * p <= 2 * q3 + 3 * iqr)
    };
    match (kept().min(), kept().max()) {
        (Some(&lo), Some(&hi)) => 2 * hi > 3 * lo,
        _ => false,
    }
}

/// Emits transfers as items: their fields and bits over the stretches the bits are on the line,
/// their parts and errors as items within them.
#[derive(Clone, Debug, Default)]
pub struct Track {
    /// The run of WAITs open: the last transfer was a WAIT.
    run: Option<Run>,
    /// Whether a transfer was framed since the start, the last gap or the last transfer dropped.
    framed: bool,
    /// How long a tick is, for a run's `LASTED`; None writes it in ticks.
    tick: Option<TickLength>,
    /// Transfers whose start `start_bound` moved later than the mirrored half-period.
    pub clamped: u64,
    /// A part's elements, kept to reuse.
    elements: Vec<Element>,
}

/// A run of WAITs to one request, while it is open.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Run {
    /// Its first WAIT'd transfer's anchor, its own.
    first: Tick,
    /// Its last WAIT'd transfer's anchor, which a retry links to, and that transfer's end.
    last: Tick,
    end: Tick,
    request: u8,
    waits: u64,
    /// Its first WAIT was the first transfer since the start, a gap or a transfer dropped.
    unseen: bool,
}

impl Run {
    fn id(&self) -> Id {
        Id::new(WAIT_RUN, self.first)
    }
}

impl Track {
    /// Emits transfer `t`. `rises` start at its anchor and hold its clocks, and `changes` are
    /// SWDIO's, in order, from its first rise on at least. `prev` is the rise before the anchor,
    /// if one was seen since `floor`. The transfer starts half its first period
    /// before its first rise but never before `start_bound`: it must not depend on later rises
    /// alone, or no start frontier could bound where the next transfer starts. It ends half its
    /// last period after its last rise.
    pub fn emit(
        &mut self,
        t: &Transfer,
        prev: Option<Tick>,
        floor: Tick,
        rises: &[Rise],
        changes: &[Tick],
        out: &mut Out,
    ) {
        let n = t.rises();
        if rises.len() < n {
            self.dropped(t.anchor, out);
            return;
        }
        let r = &rises[..n];
        let p = |j: usize| r[j].at;
        let mirrored = p(0) - (p(1) - p(0)) / 2;
        let bound = start_bound(prev, floor, p(0));
        if bound > mirrored {
            self.clamped += 1;
        }
        let start = mirrored.max(bound);
        let last = p(n - 1) - p(n - 2);
        let end = (p(n - 1) + last - last / 2).max(p(n - 1) + 1);
        // Bit j is on the line from rise j - 1 to rise j, the first from the transfer's start.
        let from = |j: usize| if j == 0 { start } else { p(j - 1) };
        let span = |a: Tick, b: Tick| Span { start: a, end: b };
        let bits_of = |a: usize, b: usize| span(from(a), from(b));
        let mut buf = std::mem::take(&mut self.elements);
        let mut bits = |out: &mut Out, id: Id, seq: SeqId, a: usize, b: usize| {
            buf.clear();
            buf.extend((a..b).map(|j| {
                let cell = span(from(j), p(j));
                Element::new(u8::from(r[j].level), Observation::Wire(p(j)), cell)
            }));
            out.extend(id, seq, 0, &buf);
        };
        let request = (0..8).fold(0u64, |v, j| v | (u64::from(r[j].level) << j));
        let id = Id::new(TRANSFER, t.anchor);
        out.open(id, None, start);
        let port = Value::Name(if t.ap { AP } else { DP });
        let dir = if t.read { READ } else { WRITE };
        let a = Value::Word {
            value: u64::from(t.address),
            bits: 8,
        };
        out.set(id, PORT, port.clone());
        out.set(id, DIR, Value::Name(dir));
        out.set(id, A, a.clone());
        let word = |value, bits| Value::Word { value, bits };
        out.part(id, REQUEST, word(request, 8), bits_of(0, 8), Some(PROBE));
        bits(out, id, REQUEST_BITS, 0, 8);
        let tr = t.turnaround;
        let ack_at = 8 + tr;
        let ack_end = ack_at + 2;
        out.part(id, TRN, Value::Phase, bits_of(8, ack_at), Some(NEITHER));
        let ack = match t.ack {
            1 => 0,
            2 => 1,
            4 => 2,
            7 => 3,
            _ => 4,
        };
        out.part(
            id,
            ACK,
            Value::Name(ack),
            bits_of(ack_at, ack_at + 3),
            Some(TARGET),
        );
        bits(out, id, ACK_BITS, ack_at, ack_at + 3);
        // The data's first rise, and the rise of the last bit the target drives.
        let d = if t.read { ack_at + 3 } else { ack_at + 3 + tr };
        let target_last = match (t.data_phase, t.read) {
            (true, true) => d + 32,
            _ => ack_end,
        };
        let back = take_back(r, changes, target_last, target_last + tr);
        let turn2 = |out: &mut Out| {
            let s = span(p(target_last), back.min(end).max(p(target_last)));
            out.part(id, TRN2, Value::Phase, s, Some(NEITHER));
        };
        let idle = |out: &mut Out, from: Tick| {
            if from < end {
                out.part(id, IDLE, Value::Phase, span(from, end), Some(PROBE));
            }
        };
        match (t.data_phase, t.word) {
            (true, Some(w)) if t.read => {
                out.part(
                    id,
                    DATA,
                    word(u64::from(w), 32),
                    bits_of(d, d + 32),
                    Some(TARGET),
                );
                bits(out, id, DATA_BITS, d, d + 32);
                out.part(id, PARITY, parity(t), bits_of(d + 32, d + 33), Some(TARGET));
                bits(out, id, PARITY_BITS, d + 32, d + 33);
                turn2(out);
                idle(out, back);
            }
            (true, Some(w)) => {
                turn2(out);
                let data = span(back.min(p(d + 31)), p(d + 31));
                out.part(id, DATA, word(u64::from(w), 32), data, Some(PROBE));
                bits(out, id, DATA_BITS, d, d + 32);
                out.part(id, PARITY, parity(t), bits_of(d + 32, d + 33), Some(PROBE));
                bits(out, id, PARITY_BITS, d + 32, d + 33);
                idle(out, p(d + 32));
            }
            // A WAIT or FAULT read under ORUNDETECT: 33 cycles nobody drives.
            (true, None) => {
                let undriven = Value::Unknown {
                    reason: UNDRIVEN,
                    needs: None,
                };
                out.part(id, DATA, undriven, bits_of(d, d + 33), Some(NEITHER));
                turn2(out);
                idle(out, back);
            }
            (false, _) => {
                turn2(out);
                idle(out, back);
            }
        }
        // Its parts and errors, each over the rises it takes.
        let child = |out: &mut Out,
                     kind: KindId,
                     a: usize,
                     z: usize,
                     fields: &[(FieldId, Value)],
                     links: &[(LinkId, Ref)]| {
            let c = Id::new(kind, p(a));
            out.open(c, Some(id), p(a));
            for (f, v) in fields {
                out.set(c, *f, v.clone());
            }
            for &(l, r) in links {
                out.link(c, l, r);
            }
            out.close(c, p(z) + 1, Status::Complete);
        };
        child(out, REQUEST_PART, 0, 7, &[], &[]);
        let acknowledge = [(ACKNOWLEDGE, Value::Name(ack))];
        child(out, ACK_PART, 8, ack_end, &acknowledge, &[]);
        if t.data_phase {
            // The longer of the two periods after the acknowledge's last rise.
            let at = if p(ack_end + 1) - p(ack_end) > p(ack_end + 2) - p(ack_end + 1) {
                ack_end
            } else {
                ack_end + 1
            };
            let check = if t.read { ACK_CHECK } else { TURNAROUND_PART };
            child(out, check, at, at + 1, &[], &[]);
            let clock = changes_mid_word(r, d, d + 32).then_some((CLOCK, Value::Name(0)));
            child(out, DATA_PART, d, d + 32, clock.as_slice(), &[]);
        }
        let request_of = [
            (ERROR_DIR, Value::Name(dir)),
            (ERROR_PORT, port),
            (ERROR_A, a),
        ];
        let wrong = match t.ack {
            1 => None,
            2 => Some(WAIT),
            4 => Some(FAULT),
            7 => Some(NO_ACK),
            _ => Some(BAD_ACK),
        };
        let retried = self.run.filter(|w| u64::from(w.request) == request);
        let run = self.follow(t, id, request as u8, end, &request_of, out);
        if let Some(kind) = wrong {
            let mut fields = request_of.to_vec();
            if kind == BAD_ACK {
                let bits = Value::Bits {
                    bytes: [t.ack & 7][..].into(),
                    bits: 3,
                };
                fields.push((ERROR_ACK, bits));
            }
            let in_run = run.map(|r| (IN_RUN, Ref::Own(r)));
            child(out, kind, 0, ack_end, &fields, in_run.as_slice());
        }
        if t.ack == 1 && t.parity == Some(false) {
            child(out, PARITY_WRONG, d, d + 32, &request_of, &[]);
        }
        if let Some(w) = retried {
            out.link(id, RETRY_OF, Ref::Own(Id::new(TRANSFER, w.last)));
        }
        if let Some(r) = run {
            out.link(id, RUN, Ref::Own(r));
        }
        out.close(id, end, Status::Complete);
        self.framed = true;
        self.elements = buf;
    }

    /// Ends or carries on the run of WAITs open before transfer `t`, by the retry rule, and opens
    /// one where `t` is a WAIT that starts one. `t` is `id`, of request `request`, ends at `end`,
    /// and has `request_of` as an error's request fields. The run `t` is in, where it is a WAIT.
    fn follow(
        &mut self,
        t: &Transfer,
        id: Id,
        request: u8,
        end: Tick,
        request_of: &[(FieldId, Value)],
        out: &mut Out,
    ) -> Option<Id> {
        let wait = t.ack == 2;
        match self.run.take() {
            Some(mut r) if r.request == request && wait => {
                r.waits += 1;
                r.last = t.anchor;
                r.end = end;
                self.run = Some(r);
                return Some(r.id());
            }
            Some(r) if r.request == request => {
                let then = match t.ack {
                    1 => 0,
                    4 => 1,
                    7 => 2,
                    _ => 3,
                };
                self.close_run(r, Some(id), then, t.anchor, out);
            }
            Some(r) => self.close_run(r, None, NOT_RETRIED, r.end, out),
            None => {}
        }
        if !wait {
            return None;
        }
        let r = Run {
            first: t.anchor,
            last: t.anchor,
            end,
            request,
            waits: 1,
            unseen: !self.framed,
        };
        out.open(r.id(), None, r.first);
        for (f, v) in request_of {
            out.set(r.id(), *f, v.clone());
        }
        out.link(r.id(), FIRST, Ref::Own(id));
        self.run = Some(r);
        Some(r.id())
    }

    /// A run's count of WAITs, unknown where it may have begun unseen.
    fn waits(&self, r: &Run, out: &mut Out) {
        let waits = match r.unseen {
            true => unseen(),
            false => Value::Word {
                value: r.waits,
                bits: 64,
            },
        };
        out.set(r.id(), WAITS, waits);
    }

    /// Closes run `r` at `end`, ended by `retry` or not retried, as `then` names it.
    fn close_run(&self, r: Run, retry: Option<Id>, then: u16, end: Tick, out: &mut Out) {
        self.waits(&r, out);
        let lasted = match r.unseen {
            true => unseen(),
            false => Value::Text(crate::clock::duration_scaled(end - r.first, self.tick)),
        };
        out.set(r.id(), LASTED, lasted);
        out.set(r.id(), THEN, Value::Name(then));
        if let Some(retry) = retry {
            out.link(r.id(), RETRY, Ref::Own(retry));
        }
        out.close(r.id(), end, Status::Complete);
    }

    /// Closes the run open, cut short for `cause` at its last WAIT'd transfer's end: it holds the
    /// WAITs seen, and neither how long it lasted nor what came of it.
    fn cut(&mut self, cause: Cause, cut: Option<Cut>, out: &mut Out) {
        if let Some(r) = self.run.take() {
            self.waits(&r, out);
            out.close_with(r.id(), r.end, Status::Incomplete(cause), cut);
        }
    }

    /// A gap: it ends the run open, and a run after it may begin unseen.
    pub fn gap(&mut self, out: &mut Out) {
        self.cut(RUN_GAP, Some(Cut::Gap), out);
        self.framed = false;
    }

    /// The end of the input: it ends the run open.
    pub fn finish(&mut self, out: &mut Out) {
        self.cut(RUN_ENDS, Some(Cut::RecordingEnd), out);
    }

    /// Closes the transfer framed at `anchor` incomplete, its rises no longer held: it ends the
    /// run open, and a run after it may have begun with it.
    pub fn dropped(&mut self, anchor: Tick, out: &mut Out) {
        self.cut(RUN_DROPPED, None, out);
        self.framed = false;
        let id = Id::new(TRANSFER, anchor);
        out.open(id, None, anchor);
        out.close(id, anchor + 1, Status::Incomplete(DROPPED));
    }
}

/// A WAIT run's count or length where it may have begun before the decoder's input.
fn unseen() -> Value {
    Value::Unknown {
        reason: UNSEEN,
        needs: None,
    }
}

/// Whether a transfer's data parity matched, as `PARITY` names it.
fn parity(t: &Transfer) -> Value {
    Value::Name(if t.parity == Some(true) {
        PARITY_OK
    } else {
        PARITY_BAD
    })
}

/// SWD under the host: SWCLK and SWDIO in windows of `window` ticks, a window a turn. SWDIO is
/// sampled at each SWCLK rise: an SWDIO change at the rise's own tick counts after it. A stretch
/// where either line is unknown is lost input.
#[derive(Clone, Debug)]
pub struct Swd {
    recogniser: Recogniser,
    track: Track,
    /// The rises the recogniser holds, and up to a transfer's worth before them; and SWDIO's
    /// changes from the first of them on.
    ring: VecDeque<Rise>,
    changes: VecDeque<Tick>,
    next: Tick,
    window: Tick,
    eof: Option<Tick>,
    /// Where the rises in `ring` start being continuous: the run's start or a gap's end.
    floor: Tick,
    /// Each line's level, None where it is not known.
    clock: Option<bool>,
    data: Option<bool>,
    /// SWDIO's level before its last change, and where that change was.
    data_before: Option<(Tick, Option<bool>)>,
    /// Where input became unknown, while it is.
    gap: Option<Tick>,
    unfinished: Option<Tick>,
    /// A framed transfer's rises, kept to reuse.
    held: Vec<Rise>,
}

impl Swd {
    /// SWD from `local` (None: the recording's start), in windows of `window` ticks, with a
    /// turnaround of `turnaround` cycles.
    pub fn new(local: Option<Tick>, window: Tick, turnaround: u8) -> Result<Self, BadSetting> {
        Ok(Self::with(
            local,
            window,
            Recogniser::new(turnaround)?,
            None,
        ))
    }

    fn with(
        local: Option<Tick>,
        window: Tick,
        recogniser: Recogniser,
        tick: Option<TickLength>,
    ) -> Self {
        let at = local.unwrap_or(0);
        Self {
            recogniser,
            track: Track {
                tick,
                ..Track::default()
            },
            ring: VecDeque::new(),
            changes: VecDeque::new(),
            next: at,
            window: window.max(1),
            eof: None,
            floor: at,
            clock: None,
            data: None,
            data_before: None,
            gap: None,
            unfinished: None,
            held: Vec::new(),
        }
    }

    /// Makes runs of SWD in windows of `window` ticks, with the turnaround bound.
    pub fn factory(window: Tick) -> Factory {
        Box::new(move |b, local| {
            // The host checked the turnaround against its declaration, 1 to 4.
            let cycles = b.int(TURNAROUND).map_or(1, |t| t.clamp(1, 4) as u8);
            let orun = b.flag(ORUNDETECT).unwrap_or(false);
            Box::new(Self::with(
                local,
                window,
                Recogniser::of(cycles).orundetect(orun),
                b.tick(),
            ))
        })
    }

    pub fn masks(&self) -> [u64; 4] {
        self.recogniser.masks
    }

    /// Where the next transfer can start at the earliest: at the first cell of the oldest rise the
    /// lookahead still holds, or of a rise still to come, bounded as `Track::emit` bounds it.
    fn frontier(&self) -> Tick {
        let held = self.recogniser.retained();
        let k = self.ring.len() - held.min(self.ring.len());
        match (held, k) {
            (0, _) => self.ring.back().map_or(self.floor, |r| r.at),
            (_, 0) => self.floor,
            _ => start_bound(Some(self.ring[k - 1].at), self.floor, self.ring[k].at),
        }
    }

    fn drain(&mut self, out: &mut Out) {
        while let Some(t) = self.recogniser.poll() {
            let k = self.ring.partition_point(|r| r.at < t.anchor);
            if self.ring.get(k).map(|r| r.at) != Some(t.anchor) {
                self.track.dropped(t.anchor, out);
                continue;
            }
            let n = t.rises();
            let mut rises = std::mem::take(&mut self.held);
            rises.clear();
            rises.extend(self.ring.range(k..(k + n).min(self.ring.len())));
            let prev = k.checked_sub(1).map(|j| self.ring[j].at);
            let changes = self.changes.make_contiguous();
            self.track.emit(&t, prev, self.floor, &rises, changes, out);
            self.held = rises;
        }
    }

    fn known(&self) -> bool {
        self.clock.is_some() && self.data.is_some()
    }

    fn partial_start(&self, first: Tick) -> Tick {
        let k = self.ring.partition_point(|r| r.at < first);
        let prev = k.checked_sub(1).map(|j| self.ring[j].at);
        let bound = start_bound(prev, self.floor, first);
        self.ring
            .get(k + 1)
            .map_or(bound, |r| bound.max(first - (r.at - first) / 2))
    }

    /// Input became unknown at `at`.
    fn lose(&mut self, at: Tick, out: &mut Out) {
        if self.gap.is_none() {
            self.gap = Some(at);
            self.unfinished = self.recogniser.flush_gap().map(|t| self.partial_start(t));
            self.drain(out);
            self.track.gap(out);
            self.ring.clear();
            self.changes.clear();
        }
    }

    /// Input became known again at `at`, after a gap.
    fn regain(&mut self, at: Tick, ex: &mut Exchange<'_>) {
        if let Some(from) = self.gap.take() {
            let unfinished = self.unfinished.take();
            if from < at {
                ex.lost_with(from, at, unfinished);
            }
            self.floor = at;
        }
    }

    fn rise(&mut self, at: Tick, out: &mut Out) {
        let level = match self.data_before {
            Some((t, before)) if t == at => before,
            _ => self.data,
        };
        let Some(level) = level else {
            return;
        };
        self.ring.push_back(Rise::new(at, level));
        self.recogniser.push(at, level);
        self.drain(out);
    }
}

impl Decoder for Swd {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
        if let Some(end) = self.eof {
            let partial = self.recogniser.pump(true).map(|t| self.partial_start(t));
            self.drain(&mut ex.out);
            self.track.finish(&mut ex.out);
            if let Some(from) = self.gap.take()
                && from < end
            {
                ex.lost_with(from, end, self.unfinished.take());
            }
            ex.finish_with(end, partial);
            return Pause::Finished;
        }
        let Some(w) = ex.reply() else {
            ex.request(Request::Window {
                from: self.next,
                upto: self.next.saturating_add(self.window),
            });
            return Pause::Input;
        };
        for e in &w.events {
            match *e {
                Observed::Start { port, level } => {
                    let line = match port {
                        SWCLK => &mut self.clock,
                        SWDIO => &mut self.data,
                        _ => continue,
                    };
                    *line = level;
                    if level.is_none() {
                        self.lose(w.from, &mut ex.out);
                    }
                }
                Observed::Edge { at, port, level } => match port {
                    SWCLK => {
                        self.clock = Some(level);
                        if level {
                            if self.known() {
                                self.rise(at, &mut ex.out);
                            }
                        } else if let Some(r) = self.ring.back_mut()
                            && r.fall.is_none()
                        {
                            r.fall = Some(at);
                        }
                    }
                    SWDIO => {
                        self.data_before = Some((at, self.data));
                        self.data = Some(level);
                        self.changes.push_back(at);
                    }
                    _ => {}
                },
                Observed::Known { at, port, level } => {
                    match port {
                        SWCLK => self.clock = Some(level),
                        SWDIO => self.data = Some(level),
                        _ => continue,
                    }
                    if self.known() {
                        self.regain(at, ex);
                    }
                }
                Observed::Unknown { at, port } => {
                    match port {
                        SWCLK => self.clock = None,
                        SWDIO => self.data = None,
                        _ => continue,
                    }
                    if w.end != Some(at) {
                        self.lose(at, &mut ex.out);
                    }
                }
                _ => {}
            }
        }
        // Whatever the lookahead still holds, plus the longest transfer it has already framed.
        let keep = self.recogniser.retained() + 64;
        while self.ring.len() > keep {
            self.ring.pop_front();
        }
        let oldest = self.ring.front().map_or(w.upto, |r| r.at);
        while self.changes.front().is_some_and(|&c| c < oldest) {
            self.changes.pop_front();
        }
        // In a gap, nothing new starts before the gap did.
        let frontier = self.gap.unwrap_or_else(|| self.frontier());
        ex.frontier(frontier.min(w.upto));
        if let Some(end) = w.end {
            self.eof = Some(end);
            return Pause::Work;
        }
        self.next = w.upto;
        ex.request(Request::Window {
            from: self.next,
            upto: self.next.saturating_add(self.window),
        });
        Pause::Input
    }

    fn save(&self) -> Option<Box<dyn Decoder>> {
        Some(Box::new(self.clone()))
    }

    fn heap_bytes(&self) -> usize {
        let r = &self.recogniser;
        crate::held::<Bit>(r.bits.capacity())
            + crate::held::<Transfer>(r.out.capacity())
            + crate::held::<Element>(self.track.elements.capacity())
            + crate::held::<Rise>(self.ring.capacity())
            + crate::held::<Tick>(self.changes.capacity())
            + crate::held::<Rise>(self.held.capacity())
    }

    fn write_state(&self, out: &mut Vec<u8>) -> bool {
        self.state().is_some_and(|s| state::write(&s, out))
    }
}

/// SWD's state as it writes it: the recogniser's held bits and the DP's link state, the
/// tracker's run of WAITs, and the lines. The turnaround and ORUNDETECT the recogniser holds are
/// the input's by now: a binding's settings only start them. Ticks in lists are differences, the
/// first from `next`.
#[derive(Serialize, Deserialize)]
struct State {
    turnaround: u8,
    orundetect: bool,
    bank: Option<u8>,
    /// The held bits, one for each of the ring's last rises, which give their ticks and values.
    held: Vec<HeldBit>,
    recent: u128,
    high: u8,
    after: u32,
    masks: [u64; 4],
    run: Option<Run>,
    framed: bool,
    clamped: u64,
    ring: Vec<RingRise>,
    changes: Vec<i64>,
    next: Tick,
    eof: Option<Tick>,
    floor: Tick,
    clock: Option<bool>,
    data: Option<bool>,
    data_before: Option<(Tick, Option<bool>)>,
    gap: Option<Tick>,
}

#[derive(Serialize, Deserialize)]
struct HeldBit {
    run: u8,
    prior_run: u8,
    masked: bool,
}

/// A rise, its tick from the one before it and its fall from its own tick.
#[derive(Serialize, Deserialize)]
struct RingRise {
    at: i64,
    level: bool,
    fall: Option<i64>,
}

impl Swd {
    /// Its state; None where the recogniser holds a transfer not yet taken or bits the ring
    /// doesn't, which a turn's end never leaves, or while a loss's unfinished start waits to be
    /// delivered with it.
    fn state(&self) -> Option<State> {
        // A loss spanning turns owes its subscriber a tick absent from state version 2.
        if self.unfinished.is_some() {
            return None;
        }
        let r = &self.recogniser;
        let tail = self.ring.len().checked_sub(r.bits.len())?;
        let ring = self.ring.range(tail..);
        if !r.out.is_empty()
            || !(ring.zip(&r.bits)).all(|(x, b)| x.at == b.at && x.level == b.value)
        {
            return None;
        }
        let mut last = self.next;
        let ring = (self.ring.iter())
            .map(|x| {
                let at = x.at.saturating_sub(last);
                last = x.at;
                RingRise {
                    at,
                    level: x.level,
                    fall: x.fall.map(|f| f.saturating_sub(x.at)),
                }
            })
            .collect();
        Some(State {
            turnaround: r.turnaround as u8,
            orundetect: r.orundetect,
            bank: r.bank,
            held: (r.bits.iter())
                .map(|b| HeldBit {
                    run: b.run,
                    prior_run: b.prior_run,
                    masked: b.masked,
                })
                .collect(),
            recent: r.recent,
            high: r.high,
            after: u32::try_from(r.after).ok()?,
            masks: r.masks,
            run: self.track.run,
            framed: self.track.framed,
            clamped: self.track.clamped,
            ring,
            changes: state::deltas(self.next, self.changes.iter().copied()),
            next: self.next,
            eof: self.eof,
            floor: self.floor,
            clock: self.clock,
            data: self.data,
            data_before: self.data_before,
            gap: self.gap,
        })
    }

    /// SWD from its state's bytes, reading windows of `window` ticks `tick` long.
    fn restore(window: Tick, tick: Option<TickLength>, bytes: &[u8]) -> Result<Self, StateError> {
        let s: State = state::read(bytes)?;
        state::check(
            (1..=4).contains(&s.turnaround),
            "a turnaround outside 1 to 4",
        )?;
        state::check(s.ring.len() <= HELD + 64, "more rises than it holds")?;
        state::check(
            s.held.len() <= HELD.min(s.ring.len()),
            "more held bits than it holds",
        )?;
        // Each counts on by one: a masked sequence seen, a start clamped, a WAIT in a run.
        let waits = s.run.map(|r| r.waits);
        state::counts(s.masks.into_iter().chain([s.clamped]).chain(waits))?;
        if let Some(r) = &s.run {
            state::check(
                r.waits >= 1 && r.first <= r.last && r.last < r.end,
                "a WAIT run of no WAITs, or out of order",
            )?;
        }
        let scalars = [s.next, s.floor].into_iter().chain(s.eof).chain(s.gap);
        let before = s.data_before.map(|(t, _)| t);
        let run = s.run.iter().flat_map(|r| [r.first, r.last, r.end]);
        state::ticks(scalars.chain(before).chain(run))?;
        let ats = state::undeltas(s.next, &s.ring.iter().map(|x| x.at).collect::<Vec<_>>())?;
        let mut ring = VecDeque::with_capacity(s.ring.len());
        for (x, &at) in s.ring.iter().zip(&ats) {
            let fall = match x.fall {
                Some(f) => Some(state::undeltas(at, &[f])?[0]),
                None => None,
            };
            ring.push_back(Rise {
                at,
                level: x.level,
                fall,
            });
        }
        let tail = ring.len() - s.held.len();
        let bits = (ring.range(tail..).zip(&s.held))
            .map(|(x, h)| Bit {
                at: x.at,
                value: x.level,
                run: h.run,
                prior_run: h.prior_run,
                masked: h.masked,
            })
            .collect();
        let mut r = Recogniser::of(s.turnaround).orundetect(s.orundetect);
        r.bank = s.bank;
        r.bits = bits;
        r.recent = s.recent;
        r.high = s.high;
        r.after = s.after as usize;
        r.masks = s.masks;
        let mut d = Self::with(None, window, r, tick);
        d.track.run = s.run;
        d.track.framed = s.framed;
        d.track.clamped = s.clamped;
        d.ring = ring;
        d.changes = state::undeltas(s.next, &s.changes)?.into();
        d.next = s.next;
        d.eof = s.eof;
        d.floor = s.floor;
        d.clock = s.clock;
        d.data = s.data;
        d.data_before = s.data_before;
        d.gap = s.gap;
        Ok(d)
    }

    /// Makes runs of SWD from their state's bytes, in windows of `window` ticks. What the
    /// binding sets, the turnaround and ORUNDETECT at the start, the state already holds.
    pub fn restorer(window: Tick) -> Restorer {
        Box::new(move |b, bytes| Ok(Box::new(Self::restore(window, b.tick(), bytes)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle(masks: [u64; 4], clamped: u64) -> State {
        State {
            turnaround: 1,
            orundetect: false,
            bank: None,
            held: vec![],
            recent: 0,
            high: 0,
            after: 0,
            masks,
            run: None,
            framed: false,
            clamped,
            ring: vec![],
            changes: vec![],
            next: 0,
            eof: None,
            floor: 0,
            clock: None,
            data: None,
            data_before: None,
            gap: None,
        }
    }

    fn restored(s: &State) -> Result<Swd, StateError> {
        let mut bytes = vec![];
        assert!(state::write(s, &mut bytes));
        Swd::restore(64, None, &bytes)
    }

    /// The masked sequences' counts and the clamped starts each count on by one: a state at their
    /// bound restores, and one past it is refused.
    #[test]
    fn counts_that_count_on_are_held_to_their_bound() {
        let bound = state::COUNT_BOUND;
        restored(&idle([bound; 4], bound)).unwrap();
        for (masks, clamped) in [
            ([u64::MAX, 0, 0, 0], 0),
            ([0, 0, 0, bound + 1], 0),
            ([0; 4], u64::MAX),
        ] {
            let Err(e) = restored(&idle(masks, clamped)) else {
                panic!("restored");
            };
            assert!(e.to_string().contains("a count past its bound"), "{e}");
        }
    }

    /// A run open in a state holds at least one WAIT and no more than the count bound, and its
    /// first WAIT'd transfer's anchor, its last's and that one's end in order: a state past any of
    /// them is refused.
    #[test]
    fn a_run_in_a_state_is_held_to_what_its_steps_leave() {
        let open = |waits, first, last, end| {
            let mut s = idle([0; 4], 0);
            s.run = Some(Run {
                first,
                last,
                end,
                request: 0xB1,
                waits,
                unseen: false,
            });
            s
        };
        let bound = state::COUNT_BOUND;
        restored(&open(1, 10, 10, 20)).unwrap();
        restored(&open(bound, 10, 30, 40)).unwrap();
        for (s, why) in [
            (open(0, 10, 10, 20), "a WAIT run of no WAITs"),
            (open(2, 30, 10, 40), "out of order"),
            (open(2, 10, 20, 20), "out of order"),
            (open(bound + 1, 10, 20, 30), "a count past its bound"),
            (open(1, 10, 20, 1 << 61), "a tick past its bound"),
        ] {
            let Err(e) = restored(&s) else {
                panic!("restored: {why}");
            };
            assert!(e.to_string().contains(why), "{e}, not {why}");
        }
    }
}

#[cfg(test)]
#[test]
fn flushing_holds_only_a_request_prefix_that_can_still_be_valid() {
    let flush = |bits: &[u8]| {
        let mut r = Recogniser::new(1).unwrap();
        for (i, &v) in bits.iter().enumerate() {
            r.push(i as Tick, v == 1);
        }
        r.pump(true)
    };
    let request = [1, 0, 1, 0, 0, 1, 0, 1, 1, 1, 0, 0];
    for n in 1..=request.len() {
        assert_eq!(flush(&request[..n]), Some(0));
    }
    for k in [0, 5, 6, 7] {
        let mut bad = request;
        bad[k] ^= 1;
        assert_ne!(flush(&bad), Some(0));
    }
    assert_eq!(flush(&[0; 16]), None);
    assert_eq!(flush(&[1; 55]), None);
    let mut resync = request.to_vec();
    resync.extend([1, 0, 1, 0, 0, 1, 0, 1, 1, 0, 1, 0, 1]);
    assert_eq!(flush(&resync), None);
}
