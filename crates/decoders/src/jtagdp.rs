//! ARM's JTAG-DP (ADIv5, "The JTAG Debug Port") stacked on JTAG's TAP parts: the DP's instruction
//! from its TAP's `instruction` parts, and each access its `data` parts make, as transfers ADIv5
//! reads as it reads SWD's. JTAG needs the chain set (`jtag::chain`) to cut its scans into parts;
//! the setting `tap` names the DP's place in it, nearest TDO first.
//!
//! The DP's instruction is 4 bits: ABORT, DPACC, APACC, IDCODE or BYPASS among them. Under DPACC
//! or APACC a DR scan shifts in 35 bits, RnW then A\[3:2\] then the data written, and captures 3
//! bits of ACK then the 32-bit result of the transaction before. OK (0b010, which JTAG-DP also
//! answers for a fault, kept in CTRL/STAT's sticky flags) says that transaction is done and the
//! DP takes this scan's request; WAIT (0b001) says it is not, and the DP ignores this request.
//! So a transfer opens at its own scan, with the ack its scan captured; a write closes there, and
//! a read when the next scan answering OK returns its result, so that each read carries its own
//! data. An ABORT scan is a DP write to ABORT, and a 32-bit DR scan under IDCODE an `idcode` item.
//! A scan answered with neither, as every one is where TDO is dead, has a `bad-ack` item under its
//! transfer.

use crate::{jtag, swd};
use escapement_tickwave_decode::{
    Bound, Cause, Cut, CutBy, Definition, Draft, Factory, FieldId, FieldType, Got, Id, KindDecl,
    KindId, Label, Mode, Out, Reason, Refusal, Schema, SettingDecl, SettingId, Span,
    StackedDecoder, Status, Tick, UpstreamDecl, Val, field,
};
use serde::{Deserialize, Serialize};

pub const TRANSFER: KindId = KindId(0);
pub const IDCODE: KindId = KindId(1);
/// An acknowledge that is neither OK nor WAIT, with SWD's fields for one.
pub const BAD_ACK: KindId = KindId(2);
/// `IDCODE`'s field.
pub const IDCODE_VALUE: FieldId = FieldId(0);

pub const NO_TDO: Reason = Reason(0);

pub const GAP_CUT: Cause = Cause(0);
pub const ENDS_UNREAD: Cause = Cause(1);

/// The DP's place in JTAG's chain, nearest TDO first.
pub const TAP: SettingId = SettingId(0);

/// JTAG-DP's instructions this decoder reads.
const ABORT: u8 = 0x8;
const DPACC: u8 = 0xA;
const APACC: u8 = 0xB;
const IDCODE_IR: u8 = 0xE;
/// The ACKs a DPACC or APACC scan captures.
const OK: u64 = 0b010;
const WAIT: u64 = 0b001;

pub fn schema() -> Schema {
    Schema::new(vec![
        // A read stays open across the scan that returns its result, which is the next
        // transfer's: two lanes.
        KindDecl::new("transfer")
            .with_fields(swd::transfer_fields())
            .with_labels(swd::transfer_labels())
            .with_lanes(2),
        KindDecl::new("idcode")
            .with_fields(vec![field("idcode", FieldType::Word { bits: 32 })])
            .with_labels(vec![
                Label::default().text("IDCODE ").field(IDCODE_VALUE),
                Label::default().text("IDCODE"),
            ]),
        swd::bad_ack().with_row(1),
    ])
    .with_reasons(["JTAG's TDO is not known, so no ACK or result is"])
    .with_causes([
        "a recording gap interrupts the read before its result",
        "the recording ends before the read's result",
    ])
    .with_rows(["transfers", "errors"])
    .with_open_at_most(3)
}

/// What it reads of a TAP's part, each field by its place here.
const READS: [&str; 3] = ["tap", "tdi", "tdo"];
const TAP_INDEX: usize = 0;
const TDI: usize = 1;
const TDO: usize = 2;

pub fn factory() -> Factory {
    Factory::items::<JtagDp>()
}

/// A part's bits as a number, the first shifted the lowest, where it has `len` of them, at most 64.
fn bits(part: &Got<'_>, field: usize, len: u32) -> Option<u64> {
    let Some(Val::Bits(bytes, n)) = part.field(field) else {
        return None;
    };
    let mut held = [0; 8];
    held.iter_mut().zip(bytes).for_each(|(h, b)| *h = *b);
    (n == len).then(|| u64::from_le_bytes(held))
}

/// The 32 bits after an access's first 3: its data, or a result.
fn data(bits: u64) -> Val<'static> {
    Val::Word(bits >> 3 & 0xFFFF_FFFF)
}

/// What the TAP's scans so far leave of the DP.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Dp {
    /// Its instruction, as its TAP's last instruction part shifted it in.
    ir: Option<u8>,
    /// The read it last took, open until a scan returns its result.
    pending: Option<Id>,
}

/// JTAG-DP on TAP `tap` of JTAG's chain.
pub struct JtagDp {
    tap: u64,
}

impl StackedDecoder for JtagDp {
    type State = Dp;

    fn definition() -> Definition {
        Definition::new("jtag-dp", 1, schema())
            .with_versions(3, 2)
            .with_inputs([UpstreamDecl::new("scans", Mode::Whole)
                .from(["jtag"])
                .with_kinds(["instruction", "data"])
                .with_fields("instruction", READS)
                .with_fields("data", READS)
                .about("JTAG's instructions and data, cut by its chain setting.")])
            .with_settings(vec![
                SettingDecl::int("tap", 0..=7, 0)
                    .label("DP's TAP")
                    .about("The DP's place in JTAG's chain, counting from the TAP nearest TDO."),
            ])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        Ok(Self {
            tap: b.int(TAP)? as u64,
        })
    }

    fn start(&self, _: Option<Tick>) -> Dp {
        Dp::default()
    }

    fn take(&self, s: &mut Dp, part: &Got<'_>, out: &mut Out<'_>) {
        if part.word(TAP_INDEX) != Some(self.tap) {
            return;
        }
        if part.id().kind == jtag::INSTRUCTION {
            s.ir = bits(part, TDI, 4).map(|ir| ir as u8);
            return;
        }
        let start = part.start();
        let end = part.end().unwrap_or(start);
        let whole = Span { start, end };
        match s.ir {
            Some(DPACC) => access(s, swd::DP, part, whole, out),
            Some(APACC) => access(s, swd::AP, part, whole, out),
            Some(ABORT) => {
                if let Some(tdi) = bits(part, TDI, 35) {
                    let ok = Val::Name(0);
                    let mut item = transfer(part, [swd::DP, swd::WRITE], 0, ok, out);
                    item.part(swd::DATA, data(tdi), whole);
                    item.close(end);
                }
            }
            Some(IDCODE_IR) => {
                if let Some(tdo) = bits(part, TDO, 32) {
                    let mut item = out.anchored(IDCODE, start, part.id().anchor);
                    item.part(IDCODE_VALUE, Val::Word(tdo), whole);
                    item.close(end);
                }
            }
            _ => {}
        }
    }

    fn cut(&self, s: &mut Dp, cut: Cut, _: Tick, out: &mut Out<'_>) {
        if let Some(read) = s.pending.take() {
            let cause = match cut.by {
                CutBy::Gap => GAP_CUT,
                _ => ENDS_UNREAD,
            };
            out.again(read)
                .cut(cut.at, Status::Incomplete(cause), cut.by);
        }
        s.ir = None;
    }
}

/// The transfer that scan `part` makes: on `port`, in direction `dir`, at address `a`, answered `ack`.
fn transfer<'a>(
    part: &Got<'_>,
    [port, dir]: [u16; 2],
    a: u64,
    ack: Val<'_>,
    out: &'a mut Out<'_>,
) -> Draft<'a> {
    let mut item = out.anchored(TRANSFER, part.start(), part.id().anchor);
    item.set(swd::PORT, Val::Name(port));
    item.set(swd::DIR, Val::Name(dir));
    item.set(swd::A, Val::Word(a));
    item.set(swd::ACK, ack);
    item
}

/// A DPACC or APACC scan `part`, which is `whole`: it returns the read the DP last took where it
/// answers OK, and makes this scan's request a transfer. A TDO that isn't the scan's length gives
/// neither an ACK nor a result.
fn access(s: &mut Dp, port: u16, part: &Got<'_>, whole: Span, out: &mut Out<'_>) {
    let Some(tdi) = bits(part, TDI, 35) else {
        return;
    };
    let tdo = bits(part, TDO, 35);
    let taken = tdo.filter(|b| b & 7 == OK);
    if let Some(result) = taken
        && let Some(read) = s.pending.take()
    {
        let mut item = out.again(read);
        item.part(swd::DATA, data(result), whole);
        item.close(whole.end);
    }
    let read = tdi & 1 == 1;
    let dir = if read { swd::READ } else { swd::WRITE };
    let a = (tdi >> 1 & 3) << 2;
    let answer = tdo.map(|b| b & 7);
    let ack = match answer {
        Some(OK) => Val::Name(0),
        Some(WAIT) => Val::Name(1),
        Some(_) => Val::Name(4),
        None => NO_TDO.into(),
    };
    let mut item = transfer(part, [port, dir], a, ack, out);
    if !read {
        item.part(swd::DATA, data(tdi), whole);
    }
    if let Some(bad) = answer.filter(|&b| b != OK && b != WAIT) {
        let mut error = item.child(BAD_ACK, whole.start);
        error.set(swd::ERROR_DIR, Val::Name(dir));
        error.set(swd::ERROR_PORT, Val::Name(port));
        error.set(swd::ERROR_A, Val::Word(a));
        error.set(swd::ERROR_ACK, Val::Bits(&[bad as u8], 3));
        error.close(whole.end);
    }
    match read && taken.is_some() {
        true => s.pending = Some(item.id()),
        false => drop(item.close(whole.end)),
    }
}
