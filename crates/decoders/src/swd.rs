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
//! a gap or the end of input, where the whole transfers the lookahead holds are framed. One that is
//! cut there is dropped, with the rest: its bits begin no other transfer. Nor do those of a selection
//! sequence that is cut there.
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
//! first transfer since the decoder's start or a gap, the run may have begun unseen: how many WAITs
//! it holds and how long it lasted are unknown. Its label then keeps its request, and what ended it
//! where something did.

use escapement_tickwave_decode::{
    Bound, Cause, Cut, CutBy, Definition, Draft, Edge, EdgeDecoder, Element, ElementType, Factory,
    FieldDecl, FieldId, FieldType, Id, KindDecl, KindId, Label, LinkDecl, LinkId, LinkTo, Measure,
    Notation, Out, PortDecl, Reason, Ref, Role, Schema, SeqId, Setting, SettingDecl, SettingId,
    Span, Status, Tick, TickLength, Val, field, name, seq,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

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
/// A transfer whose rises the decoder no longer held. It holds them all now, so it gives this no
/// more, nor `RUN_DROPPED`: they stay until the schema next changes.
pub const DROPPED: Cause = Cause(0);
/// Why a WAIT run closes incomplete: the recording ends, or a gap.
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

pub fn factory() -> Factory {
    Factory::edges::<Swd>()
}

/// Rises held past a candidate before it is framed, and the most held.
const LOOKAHEAD: usize = 160;
const HELD: usize = LOOKAHEAD + 52;
/// The rises of the longest transfer, at a turnaround of four cycles.
const RISES_AT_MOST: usize = 52;

/// Masked sequences: the bits, their length, how many bits before and after they mask, and
/// whether they follow a line reset. A line reset itself is told by its ones.
const MASKED: [(u128, usize, usize, u8, bool); 4] = [
    (0x19BC0EA2E3DDAFE986852D956209F392, 128, 8, 12, false),
    (0x33BBBBBA, 31, 5, 0, false),
    (0xE3BC, 16, 0, 0, true),
    (0xE79E, 16, 0, 0, true),
];

/// The fewest bits of a masked sequence that tell it where the input's end cuts it.
const TELLS_A_CUT_ONE: usize = 9;

/// A clock's rise: the bit it samples, and what the lines did before the next.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Rise {
    at: Tick,
    level: bool,
    /// Whether it is part of a masked sequence.
    masked: bool,
    /// Where SWDIO first changed, and whether SWCLK had fallen by then.
    change: Option<Tick>,
    late: bool,
    /// The high bits in a row it ends.
    #[serde(skip)]
    run: u8,
}

const NO_RISE: Rise = Rise {
    at: 0,
    level: false,
    masked: false,
    change: None,
    late: false,
    run: 0,
};

/// A transfer as framed: its rises are the first of those held.
#[derive(Clone, Copy, Debug)]
struct Transfer {
    ap: bool,
    read: bool,
    address: u8,
    ack: u8,
    word: Option<u32>,
    parity: Option<bool>,
    /// Its turnaround, in cycles.
    turnaround: usize,
    /// Whether it carries a data phase: an OK one does, and a WAIT or FAULT one with ORUNDETECT
    /// set.
    data_phase: bool,
}

impl Transfer {
    fn rises(&self) -> usize {
        rises(self.data_phase, self.turnaround)
    }
}

fn rises(data_phase: bool, turnaround: usize) -> usize {
    2 * turnaround + if data_phase { 44 } else { 11 }
}

/// A run of WAITs to one request, while it is open.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Run {
    id: Id,
    /// Its last WAIT'd transfer, which a retry links to, and that transfer's end.
    last: Id,
    end: Tick,
    request: u8,
    waits: u64,
    /// Its first WAIT was the first transfer since the start or a gap.
    unseen: bool,
}

/// What the wire so far leaves SWD: the rises it has still to frame, and the DP's link state.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Link {
    /// The rises no transfer has taken, the one before them, and the high bits in a row that one
    /// ends.
    rises: VecDeque<Rise>,
    before: Option<Tick>,
    high: u8,
    /// Where the rises start being continuous: the run's start or a gap's end.
    floor: Tick,
    /// The last bits held, the newest in the top bit, and how many bits to come are masked.
    #[serde(skip)]
    recent: u128,
    after: u8,
    turnaround: u8,
    /// CTRL/STAT.ORUNDETECT, as the last write to it left it.
    orundetect: bool,
    /// SELECT.DPBANKSEL, as the last SELECT write left it; None before one.
    bank: Option<u8>,
    /// The run of WAITs open: the last transfer was a WAIT.
    run: Option<Run>,
    /// Whether a transfer was framed since the start or the last gap.
    framed: bool,
}

/// SWD on SWCLK and SWDIO, with its settings. A change of SWDIO at a rise's own tick counts after
/// it.
pub struct Swd {
    turnaround: u8,
    orundetect: bool,
    /// How long a tick is, for a run's `LASTED`; None writes it in ticks.
    tick: Option<TickLength>,
}

impl EdgeDecoder for Swd {
    type State = Link;

    fn definition() -> Definition {
        Definition::new("swd", 1, schema())
            .with_versions(5, 5)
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
            ])
    }

    fn bind(b: &Bound) -> Self {
        Self {
            turnaround: b.int(TURNAROUND).map_or(1, |t| t.clamp(1, 4) as u8),
            orundetect: b.flag(ORUNDETECT).unwrap_or(false),
            tick: b.tick(),
        }
    }

    fn start(&self, from: Option<Tick>) -> Link {
        Link {
            rises: VecDeque::new(),
            before: None,
            high: 0,
            floor: from.unwrap_or(0),
            recent: 0,
            after: 0,
            turnaround: self.turnaround,
            orundetect: self.orundetect,
            bank: None,
            run: None,
            framed: false,
        }
    }

    fn begin(&self, s: &mut Link, at: Tick, _: &mut Out<'_>) {
        s.floor = at;
    }

    #[inline]
    fn edge(&self, s: &mut Link, e: &Edge, out: &mut Out<'_>) {
        if e.rose(SWCLK) {
            s.push(e.at, e.before(SWDIO));
            if s.rises.len() >= HELD
                && let Some(t) = s.next(false)
            {
                self.transfer(s, &t, out);
            }
        }
        // Of a tick's changes, SWCLK's come first.
        if e.changed(SWDIO)
            && let Some(r) = s.rises.back_mut()
            && r.change.is_none()
        {
            (r.change, r.late) = (Some(e.at), !e.after(SWCLK));
        }
    }

    /// The whole transfers the lookahead holds are framed, and one the end cuts is dropped. Gives
    /// where that one starts, or a request cut part-way that the bits held can still begin.
    fn cut(&self, s: &mut Link, cut: Cut, out: &mut Out<'_>) -> Option<Tick> {
        s.mask_a_cut_one();
        while let Some(t) = s.next(true) {
            self.transfer(s, &t, out);
        }
        let partial = (!s.rises.is_empty()).then(|| s.partial_start());
        if let Some(r) = s.run.take() {
            let mut item = out.again(r.id);
            set_waits(&mut item, &r);
            let cause = match cut.by {
                CutBy::Gap => RUN_GAP,
                _ => RUN_ENDS,
            };
            item.cut(r.end, Status::Incomplete(cause), cut.by);
        }
        s.rises.clear();
        (s.before, s.high, s.after, s.framed) = (None, 0, 0, false);
        partial
    }

    #[inline]
    fn holds(&self, s: &Link) -> Option<Tick> {
        match (s.rises.is_empty(), s.before) {
            (true, Some(t)) => Some(t),
            _ => Some(s.start_bound()),
        }
    }

    fn restore(&self, s: &mut Link) -> Result<(), &'static str> {
        if !(1..=4).contains(&s.turnaround) {
            return Err("a turnaround outside 1 to 4");
        }
        // The periods between rises are added and multiplied, which only their order bounds.
        if !s.rises.iter().is_sorted_by_key(|r| r.at) {
            return Err("clock rises out of order");
        }
        let mut high = s.high;
        for r in &mut s.rises {
            high = run_of(high, r.level);
            r.run = high;
            s.recent = recent(s.recent, r.level);
        }
        Ok(())
    }
}

/// The last bits, `level` the newest.
fn recent(before: u128, level: bool) -> u128 {
    before >> 1 | u128::from(level) << 127
}

/// The high bits in a row that a bit at `level` ends, after a bit that ended `before` of them.
fn run_of(before: u8, level: bool) -> u8 {
    match level {
        true => before.saturating_add(1),
        false => 0,
    }
}

impl Link {
    /// The high bits in a row that end just before the `k`th rise held.
    fn high_before(&self, k: usize) -> u8 {
        match k.checked_sub(1) {
            Some(k) => self.rises[k].run,
            None => self.high,
        }
    }

    fn push(&mut self, at: Tick, level: bool) {
        self.rises.push_back(Rise {
            at,
            level,
            masked: self.after > 0,
            change: None,
            late: false,
            run: run_of(self.high_before(self.rises.len()), level),
        });
        self.after = self.after.saturating_sub(1);
        self.recent = recent(self.recent, level);
        // The newest 16 bits tell the four apart, so at most one is there.
        let found = (MASKED.iter()).find(|m| self.recent >> (128 - m.1) == m.0);
        if let Some(&sequence) = found {
            self.mask(sequence);
        }
    }

    /// Masks a sequence the last bits end, where the rises held have it whole.
    #[cold]
    fn mask(&mut self, (_, len, before, after, reset): (u128, usize, usize, u8, bool)) {
        let n = self.rises.len();
        if n < len || reset && self.high_before(n - len) < 50 {
            return;
        }
        let from = (n - len).saturating_sub(before);
        self.rises.range_mut(from..n).for_each(|b| b.masked = true);
        self.after = self.after.max(after);
    }

    /// Masks what the rises held have of a sequence that the input's end cuts, where the ones that
    /// come before it are there. Whole, it would be masked, but a part can read as a transfer.
    #[cold]
    fn mask_a_cut_one(&mut self) {
        let held = self.rises.len();
        for (bits, len, before, _, reset) in MASKED {
            let part = (TELLS_A_CUT_ONE..len.min(held + 1)).rev().find(|&n| {
                self.recent >> (128 - n) == bits & ((1 << n) - 1)
                    && usize::from(self.high_before(held - n)) >= before
            });
            if let Some(n) = part {
                self.mask((bits, n, before, 0, reset));
            }
        }
    }

    /// Lets the first rise go, which begins no request. One of a line reset's ones sets the
    /// turnaround back to one cycle (DLCR.TURNROUND resets to 0b00).
    fn pass(&mut self) {
        self.let_go(1);
        if self.high >= 50 {
            self.turnaround = 1;
        }
    }

    /// Lets the first `n` of the rises held go.
    fn let_go(&mut self, n: usize) {
        if let Some(r) = self.rises.drain(..n).next_back() {
            (self.before, self.high) = (Some(r.at), r.run);
        }
    }

    /// The first transfer among the rises held, which then begin with its own: once enough are held
    /// to be sure of it, or where the input `ends`. None there where they hold no whole one: they
    /// then begin with the transfer or the request that the end cuts, or none are left.
    fn next(&mut self, ends: bool) -> Option<Transfer> {
        loop {
            if !ends && self.rises.len() < HELD {
                return None;
            }
            let trn = usize::from(self.turnaround);
            let (ack_at, header) = (8 + trn, 11 + trn);
            let b = &self.rises;
            if b.len() < header {
                while !self.rises.is_empty() && !self.may_begin_a_request() {
                    self.pass();
                }
                return None;
            }
            let valid = b[0].level
                && !b[6].level
                && b[7].level
                && (b[1].level ^ b[2].level ^ b[3].level ^ b[4].level) == b[5].level
                && (0..8).all(|i| b[i].run < 50)
                && (0..header).all(|i| !b[i].masked);
            if !valid {
                self.pass();
                continue;
            }
            let ack = (0..3).fold(0, |v, k| v | u8::from(b[ack_at + k].level) << k);
            let data_phase = ack == 1 || self.orundetect && matches!(ack, 2 | 4);
            // The rises after its header are its own, as they are where the rest of it is held: a
            // request among them is data.
            if b.len() < rises(data_phase, trn) {
                return None;
            }
            let read = b[2].level;
            let data_at = header + if read { 0 } else { trn };
            // A WAIT or FAULT read's data cycles are undriven, so they hold no word.
            let word = (ack == 1 || data_phase && !read)
                .then(|| (0..32).fold(0u32, |v, k| v | u32::from(b[data_at + k].level) << k));
            let parity = word.map(|w| (w.count_ones() % 2 == 1) == b[data_at + 32].level);
            return Some(Transfer {
                ap: b[1].level,
                read,
                address: (u8::from(b[3].level) | u8::from(b[4].level) << 1) * 4,
                ack,
                word,
                parity,
                turnaround: trn,
                data_phase,
            });
        }
    }

    /// Whether the rises held, fewer than a request and its acknowledge take, can still begin one.
    fn may_begin_a_request(&self) -> bool {
        let b = &self.rises;
        b.front().is_some_and(|r| r.level)
            && b.iter().take(8).all(|r| r.run < 50)
            && !b.iter().any(|r| r.masked)
            && (b.len() < 6 || (b[1].level ^ b[2].level ^ b[3].level ^ b[4].level) == b[5].level)
            && b.get(6).is_none_or(|r| !r.level)
            && b.get(7).is_none_or(|r| r.level)
    }

    /// Lets go of the rises transfer `t` took, and follows the DP's link state where it is an OK
    /// write to the DP whose data's parity held.
    fn take(&mut self, t: &Transfer) {
        self.let_go(t.rises());
        let (1, false, false, Some(w), Some(true)) = (t.ack, t.ap, t.read, t.word, t.parity) else {
            return;
        };
        match (t.address, self.bank) {
            (0x8, _) => self.bank = Some((w & 0xF) as u8),
            (0x4, Some(0)) => self.orundetect = w & 1 == 1,
            (0x4, Some(1)) => self.turnaround = (w >> 8 & 3) as u8 + 1,
            _ => {}
        }
    }

    /// The earliest a transfer from the first rise held can start: the midpoint with the rise
    /// before it, or `floor` where none was seen since.
    #[inline]
    fn start_bound(&self) -> Tick {
        match (self.before, self.rises.front()) {
            (Some(q), Some(r)) => q + (r.at - q) / 2,
            _ => self.floor,
        }
    }

    fn partial_start(&self) -> Tick {
        let bound = self.start_bound();
        match (self.rises.front(), self.rises.get(1)) {
            (Some(a), Some(b)) => bound.max(a.at - (b.at - a.at) / 2),
            _ => bound,
        }
    }
}

impl Swd {
    /// Emits transfer `t` from the rises it takes, and lets them go. It starts half its first period
    /// before its first rise but never before `start_bound`: it must not depend on later rises
    /// alone, or nothing held could say where the next transfer starts. It ends half its last period
    /// after its last rise.
    fn transfer(&self, s: &mut Link, t: &Transfer, out: &mut Out<'_>) {
        let bound = s.start_bound();
        let n = t.rises();
        let mut taken = [NO_RISE; RISES_AT_MOST];
        for (to, r) in taken.iter_mut().zip(s.rises.range(..n)) {
            *to = *r;
        }
        s.take(t);
        let r = &taken[..n];
        let p = |j: usize| r[j].at;
        let start = (p(0) - (p(1) - p(0)) / 2).max(bound);
        let last = p(n - 1) - p(n - 2);
        let end = (p(n - 1) + last - last / 2).max(p(n - 1) + 1);
        // Bit j is on the line from rise j - 1 to rise j, the first from the transfer's start.
        let from = |j: usize| if j == 0 { start } else { p(j - 1) };
        let span = |start: Tick, end: Tick| Span { start, end };
        let bits_of = |a: usize, b: usize| span(from(a), from(b));
        let bits = |i: &mut Draft<'_>, seq: SeqId, a: usize, b: usize| {
            let bit = |j: usize| Element {
                at: p(j),
                cell: span(from(j), p(j)),
                value: r[j].level.into(),
            };
            i.elements(seq, (a..b).map(bit));
        };
        let request = (0..8).fold(0u8, |v, j| v | u8::from(r[j].level) << j);
        let port = Val::Name(if t.ap { AP } else { DP });
        let dir = Val::Name(if t.read { READ } else { WRITE });
        let a = Val::Word(t.address.into());
        let request_of = [(ERROR_DIR, dir), (ERROR_PORT, port), (ERROR_A, a)];

        // The transfer it retries, and the run of WAITs it is in.
        let id = Id::new(TRANSFER, p(0));
        let retried = (s.run).filter(|w| w.request == request).map(|w| w.last);
        let run = self.follow_run(s, (t.ack, request), (id, end), &request_of, out);
        s.framed = true;

        let mut item = out.anchored(TRANSFER, start, p(0));
        item.set(PORT, port).set(DIR, dir).set(A, a);
        item.driven(REQUEST, Val::Word(request.into()), bits_of(0, 8), PROBE);
        bits(&mut item, REQUEST_BITS, 0, 8);
        let tr = t.turnaround;
        let (ack_at, ack_end) = (8 + tr, 10 + tr);
        item.driven(TRN, Val::Phase, bits_of(8, ack_at), NEITHER);
        let ack = Val::Name(match t.ack {
            1 => 0,
            2 => 1,
            4 => 2,
            7 => 3,
            _ => 4,
        });
        item.driven(ACK, ack, bits_of(ack_at, ack_at + 3), TARGET);
        bits(&mut item, ACK_BITS, ack_at, ack_at + 3);
        // The data's first rise, and the rise of the last bit the target drives.
        let d = ack_at + 3 + if t.read { 0 } else { tr };
        let target_last = match (t.data_phase, t.read) {
            (true, true) => d + 32,
            _ => ack_end,
        };
        let back = take_back(r, target_last, target_last + tr);
        let turned = span(p(target_last), back.min(end).max(p(target_last)));
        let turn = |i: &mut Draft<'_>| {
            i.driven(TRN2, Val::Phase, turned, NEITHER);
        };
        let parity = Val::Name(match t.parity {
            Some(true) => PARITY_OK,
            _ => PARITY_BAD,
        });
        let data = |i: &mut Draft<'_>, word: u32, over: Span, driver: Role| {
            i.driven(DATA, Val::Word(word.into()), over, driver);
            bits(i, DATA_BITS, d, d + 32);
            i.driven(PARITY, parity, bits_of(d + 32, d + 33), driver);
            bits(i, PARITY_BITS, d + 32, d + 33);
        };
        let mut idle_from = back;
        match (t.data_phase, t.word) {
            (true, Some(w)) if t.read => {
                data(&mut item, w, bits_of(d, d + 32), TARGET);
                turn(&mut item);
            }
            (true, Some(w)) => {
                turn(&mut item);
                let over = span(back.min(p(d + 31)), p(d + 31));
                data(&mut item, w, over, PROBE);
                idle_from = p(d + 32);
            }
            // A WAIT or FAULT read under ORUNDETECT: 33 cycles nobody drives.
            (true, None) => {
                item.driven(DATA, UNDRIVEN, bits_of(d, d + 33), NEITHER);
                turn(&mut item);
            }
            (false, _) => turn(&mut item),
        }
        if idle_from < end {
            item.driven(IDLE, Val::Phase, span(idle_from, end), PROBE);
        }

        // Its parts and errors, each over the rises it takes.
        let child = |i: &mut Draft<'_>,
                     kind: KindId,
                     (a, z): (usize, usize),
                     fields: &[(FieldId, Val<'_>)],
                     link: Option<(LinkId, Id)>| {
            let mut c = i.child(kind, p(a));
            for &(f, v) in fields {
                c.set(f, v);
            }
            if let Some((l, to)) = link {
                c.link(l, Ref::Own(to));
            }
            c.close(p(z) + 1);
        };
        child(&mut item, REQUEST_PART, (0, 7), &[], None);
        let acknowledge = [(ACKNOWLEDGE, ack)];
        child(&mut item, ACK_PART, (8, ack_end), &acknowledge, None);
        if t.data_phase {
            // The longer of the two periods after the acknowledge's last rise.
            let first = p(ack_end + 1) - p(ack_end) > p(ack_end + 2) - p(ack_end + 1);
            let at = ack_end + usize::from(!first);
            let check = if t.read { ACK_CHECK } else { TURNAROUND_PART };
            child(&mut item, check, (at, at + 1), &[], None);
            let clock = changes_mid_word(&r[d..=d + 32]).then_some((CLOCK, Val::Name(0)));
            child(&mut item, DATA_PART, (d, d + 32), clock.as_slice(), None);
        }
        let in_run = run.map(|r| (IN_RUN, r));
        let whole = (0, ack_end);
        match t.ack {
            1 if t.parity == Some(false) => {
                child(&mut item, PARITY_WRONG, (d, d + 32), &request_of, None);
            }
            1 => {}
            2 => child(&mut item, WAIT, whole, &request_of, in_run),
            4 => child(&mut item, FAULT, whole, &request_of, None),
            7 => child(&mut item, NO_ACK, whole, &request_of, None),
            _ => {
                let [dir, port, a] = request_of;
                let bad = [t.ack & 7];
                let fields = [dir, port, a, (ERROR_ACK, Val::Bits(&bad, 3))];
                child(&mut item, BAD_ACK, whole, &fields, None);
            }
        }
        if let Some(was) = retried {
            item.link(RETRY_OF, Ref::Own(was));
        }
        if let Some(run) = run {
            item.link(RUN, Ref::Own(run));
        }
        item.close(end);
    }

    /// Ends or carries on the run of WAITs open before a transfer of acknowledge `ack` to `request`,
    /// by the retry rule, and opens one where it is a WAIT that starts one. The transfer is `id`,
    /// ends at `end`, and has `request_of` as an error's request fields. The run it is in, where it
    /// is a WAIT.
    fn follow_run(
        &self,
        s: &mut Link,
        (ack, request): (u8, u8),
        (id, end): (Id, Tick),
        request_of: &[(FieldId, Val<'_>)],
        out: &mut Out<'_>,
    ) -> Option<Id> {
        let wait = ack == 2;
        match &mut s.run {
            Some(r) if r.request == request && wait => {
                r.waits += 1;
                (r.last, r.end) = (id, end);
                return Some(r.id);
            }
            Some(r) => {
                let (then, retry, at) = match (r.request == request, ack) {
                    (false, _) => (NOT_RETRIED, None, r.end),
                    (_, 1) => (0, Some(id), id.anchor),
                    (_, 4) => (1, Some(id), id.anchor),
                    (_, 7) => (2, Some(id), id.anchor),
                    _ => (3, Some(id), id.anchor),
                };
                let mut item = out.again(r.id);
                set_waits(&mut item, r);
                let lasted = crate::clock::duration_scaled(at - r.id.anchor, self.tick);
                item.set(
                    LASTED,
                    match r.unseen {
                        true => UNSEEN.into(),
                        false => Val::Text(&lasted),
                    },
                );
                item.set(THEN, Val::Name(then));
                if let Some(retry) = retry {
                    item.link(RETRY, Ref::Own(retry));
                }
                item.close(at);
                s.run = None;
            }
            None => {}
        }
        if !wait {
            return None;
        }
        let mut item = out.item(WAIT_RUN, id.anchor);
        for &(f, v) in request_of {
            item.set(f, v);
        }
        item.link(FIRST, Ref::Own(id));
        let run = item.id();
        s.run = Some(Run {
            id: run,
            last: id,
            end,
            request,
            waits: 1,
            unseen: !s.framed,
        });
        Some(run)
    }
}

/// Gives run `r`'s item its count of WAITs, unknown where it may have begun unseen.
fn set_waits(item: &mut Draft<'_>, r: &Run) {
    item.set(
        WAITS,
        match r.unseen {
            true => UNSEEN.into(),
            false => Val::Word(r.waits),
        },
    );
}

/// Where the probe has the line back after the target's last bit, sampled at rise `last`: at
/// SWDIO's first change after it, where that comes before SWCLK falls after rise `next`, the one
/// that ends the turnaround; else at `next`. Only the probe can make that change.
fn take_back(r: &[Rise], last: usize, next: usize) -> Tick {
    let before = r[last..next].iter().find_map(|r| r.change);
    let early = r[next].change.filter(|_| !r[next].late);
    before.or(early).unwrap_or(r[next].at)
}

/// Whether the clock changes within the periods between these rises: one of the periods inside the
/// quartile fences, as a measure keeps them, is over 1.5 times another.
fn changes_mid_word(r: &[Rise]) -> bool {
    let mut q = [0 as Tick; 32];
    let n = (r.len() - 1).min(q.len());
    for (x, w) in q.iter_mut().zip(r.windows(2)) {
        *x = w[1].at - w[0].at;
    }
    let q = &mut q[..n];
    // The fences keep a subset, so where every period passes, the ones kept do too.
    if let (Some(&lo), Some(&hi)) = (q.iter().min(), q.iter().max())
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

#[cfg(test)]
mod tests {
    use super::*;

    const SWD: Swd = Swd {
        turnaround: 1,
        orundetect: false,
        tick: None,
    };

    #[test]
    fn a_state_holds_a_turnaround_swd_has_and_its_rises_in_order() {
        let restores = |turnaround, ats: &[Tick]| {
            let mut link = SWD.start(None);
            link.turnaround = turnaround;
            ats.iter().for_each(|&at| link.push(at, true));
            SWD.restore(&mut link).is_ok()
        };
        assert!(restores(1, &[]) && restores(4, &[5, 5, 9]));
        assert!(!restores(0, &[]) && !restores(5, &[]) && !restores(1, &[5, 9, 8]));
    }

    #[test]
    fn an_input_that_ends_holds_only_a_request_that_can_still_be_valid() {
        let ends = |bits: &[u8]| {
            let mut link = SWD.start(None);
            for (i, &v) in bits.iter().enumerate() {
                link.push(i as Tick, v == 1);
            }
            let mut whole = 0;
            while let Some(t) = link.next(true) {
                link.take(&t);
                whole += 1;
            }
            let partial = (!link.rises.is_empty()).then(|| link.partial_start());
            (whole, partial)
        };
        let request = [1, 0, 1, 0, 0, 1, 0, 1, 1, 1, 0, 0];
        for n in 1..=request.len() {
            assert_eq!(ends(&request[..n]), (0, Some(0)));
        }
        for k in [0, 5, 6, 7] {
            let mut bad = request;
            bad[k] ^= 1;
            assert_ne!(ends(&bad), (0, Some(0)));
        }
        assert_eq!(ends(&[0; 16]), (0, None));
        assert_eq!(ends(&[1; 55]), (0, None));
        // A read whose data so far reads as a transfer of its own, a WAIT.
        let wait = [1, 0, 1, 0, 0, 1, 0, 1, 1, 0, 1, 0, 1];
        assert_eq!(ends(&wait), (1, None));
        assert_eq!(ends(&[&request[..], &wait].concat()), (0, Some(0)));
    }
}
