//! ADIv5 register accesses stacked on SWD's or JTAG-DP's transfers, and MEM-AP memory accesses
//! stacked on those, with context carried across transfers, and values unknown for a stated reason.
//!
//! A SELECT write sets the DP bank and the AP and its register bank. Over SWD an AP read's data
//! arrives in the next AP read or RDBUFF read, so an AP read stays open until then; over JTAG-DP
//! each read carries its own. ADIv5 takes either as its input `transfers`, and knows which from the
//! input it is bound to.
//!
//! Each AP's class comes from its IDR reads (ADIv5.2 C1.3.2), and an AP access carries the class
//! known when it was made; an IDR read carries the class its own value gives. A register's name
//! follows the class: IDR for any AP, the only register every AP has (C1.3.1); a MEM-AP's and a
//! JTAG-AP's registers once an IDR read shows the AP is one. The setting `idr` gives APs' IDRs
//! from the start, for a recording that begins after the debugger read them; a later IDR read
//! takes over. MEM-AP skips an AP known to be of another class and takes one not yet identified
//! for a MEM-AP.
//!
//! MEM-AP reads ADIv5's AP accesses: TAR and CSW, then DRW and banked data accesses. A DRW access
//! is at the address TAR holds, auto-incremented as CSW says, singly or packed (C2.2.2, C2.2.7).
//! A banked data access is in TAR's 16-byte block and leaves TAR as it is (C2.6.2). A memory
//! access's value is the bytes it moved, lowest address first, each from the byte lane its address
//! gives (table C2-3). A wide access, of 64 to 256 bits, is one memory access over its several DRW
//! or banked data accesses, least significant word first (table C2-20). After the last, TAR has
//! moved by its size. A read whose result never came back still made its access and moved TAR. A
//! CSW write is taken as the MEM-AP took it, until a CSW read shows otherwise.

use crate::swd;
use escapement_tickwave_decode::contract::{Cut, Got, Item, Out, StackedDecoder, Val, Why};
use escapement_tickwave_decode::{
    Bound, Cause, Definition, FieldId, FieldType, Id, InputId, KindDecl, KindId, Label, LinkDecl,
    LinkId, LinkTo, Mode, Need, Notation, Reason, Ref, Schema, Setting, SettingDecl, SettingId,
    Span, Status, Tick, UpstreamDecl, field, name,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Those that take turns, which JTAG-DP needs until it moves.
pub mod turns;

// ---- ADIv5 -------------------------------------------------------------------------------------

pub const CONTEXT: KindId = KindId(0);
pub const DP_READ: KindId = KindId(1);
pub const DP_WRITE: KindId = KindId(2);
pub const AP_WRITE: KindId = KindId(3);
pub const AP_READ: KindId = KindId(4);

/// `CONTEXT`'s field and link.
pub const SELECT: FieldId = FieldId(0);
pub const RESOLVED_BY: LinkId = LinkId(0);
/// A DP access's fields and links.
pub const DP_REG: FieldId = FieldId(0);
pub const DP_VALUE: FieldId = FieldId(1);
pub const DP_TRANSFER: LinkId = LinkId(0);
pub const DP_CONTEXT: LinkId = LinkId(1);
/// An AP access's fields.
pub const AP: FieldId = FieldId(0);
pub const AP_REG: FieldId = FieldId(1);
pub const AP_NAME: FieldId = FieldId(2);
pub const AP_A: FieldId = FieldId(3);
pub const AP_VALUE: FieldId = FieldId(4);
pub const AP_CLASS: FieldId = FieldId(5);
/// An AP write's links.
pub const W_TRANSFER: LinkId = LinkId(0);
pub const W_CONTEXT: LinkId = LinkId(1);
/// An AP read's links: the transfer that requested it, the one that returned its data.
pub const R_REQUEST: LinkId = LinkId(0);
pub const R_DATA: LinkId = LinkId(1);
pub const R_CONTEXT: LinkId = LinkId(2);

pub const DP_NAMES: [&str; 12] = [
    "DPIDR",
    "ABORT",
    "RESEND",
    "SELECT",
    "RDBUFF",
    "TARGETSEL",
    "CTRL/STAT",
    "DLCR",
    "TARGETID",
    "DLPIDR",
    "EVENTSTAT",
    "reserved",
];
pub const AP_NAMES: [&str; 17] = [
    "CSW",
    "TAR",
    "TAR[63:32]",
    "DRW",
    "BD0",
    "BD1",
    "BD2",
    "BD3",
    "CFG",
    "BASE",
    "IDR",
    "PSEL",
    "PSTA",
    "BRFIFO1",
    "BRFIFO2",
    "BRFIFO3",
    "BRFIFO4",
];

/// An AP's class, as its IDR gives it: by its index in `CLASS_NAMES`. `ABSENT` is an IDR of zero,
/// no AP present; `OTHER` a class this decoder names no registers of.
pub const CLASS_NAMES: [&str; 5] = ["MEM-AP", "JTAG-AP", "COM-AP", "other", "absent"];
pub const MEM_AP: u16 = 0;
pub const JTAG_AP: u16 = 1;
pub const COM_AP: u16 = 2;
pub const OTHER: u16 = 3;
pub const ABSENT: u16 = 4;
/// Arm's JEP106 code as IDR.DESIGNER holds it: continuation 4, identity 0x3B.
const ARM: u32 = 0x23B;

pub const BANK_UNKNOWN: Reason = Reason(0);
pub const NO_SELECT: Reason = Reason(1);
pub const PARITY_FAILED: Reason = Reason(2);
pub const LOST_SELECT: Reason = Reason(3);
pub const LOST_BANK: Reason = Reason(4);
pub const NO_IDR: Reason = Reason(5);
pub const UNIDENTIFIABLE: Reason = Reason(6);
pub const NEEDS_SELECT: Need = Need(0);
pub const NEEDS_IDR: Need = Need(1);

pub const NEVER_READ: Cause = Cause(0);
pub const ENDS_UNREAD: Cause = Cause(1);
pub const GAP_CUT: Cause = Cause(2);

const GAP_CUT_TEXT: &str = "a recording gap interrupts it";

pub fn adi_schema() -> Schema {
    let w = |bits| FieldType::Word { bits };
    let transfer = || LinkTo::Upstream(name("transfer"));
    let dp_write = || LinkTo::Own(name("dp-write"));
    // Each access says whether it reads or writes: "DP read CTRL/STAT 0x...", "AP write DRW 0x...".
    let dp = |kind: &'static str, verb: &'static str| {
        let head = || Label::default().text("DP ").text(verb).text(" ");
        KindDecl::new(kind)
            .with_fields(vec![
                field("reg", FieldType::Name(DP_NAMES.map(name).to_vec())),
                field("value", w(32)),
            ])
            .with_links(vec![
                LinkDecl::new("transfer", vec![transfer()]),
                LinkDecl::new("context", vec![dp_write()]),
            ])
            .with_labels(vec![
                head().field(DP_REG).text(" ").field(DP_VALUE),
                head().field(DP_REG),
                Label::default().field(DP_REG),
            ])
    };
    // A register without a name, on an AP whose class is not known, by its address.
    let ap = |kind: &'static str, verb: &'static str, links| {
        let head = || Label::default().text("AP ").text(verb).text(" ");
        KindDecl::new(kind)
            .with_fields(vec![
                field("ap", w(8)).in_notation(Notation::Decimal),
                field("reg", w(8)),
                field("name", FieldType::Name(AP_NAMES.map(name).to_vec())),
                field("a", w(4)),
                field("value", w(32)),
                field("class", FieldType::Name(CLASS_NAMES.map(name).to_vec())),
            ])
            .with_links(links)
            .with_labels(vec![
                head().field(AP_NAME).text(" ").field(AP_VALUE),
                head().field(AP_REG).text(" ").field(AP_VALUE),
                head().field(AP_NAME),
                Label::default().field(AP_NAME),
                Label::default().text("AP ").text(verb),
            ])
    };
    Schema::new(vec![
        KindDecl::new("context")
            .with_fields(vec![field("select", w(32))])
            .with_links(vec![LinkDecl::new("resolved by", vec![dp_write()])]),
        dp("dp-read", "read"),
        dp("dp-write", "write"),
        ap(
            "ap-write",
            "write",
            vec![
                LinkDecl::new("transfer", vec![transfer()]),
                LinkDecl::new("context", vec![dp_write()]),
            ],
        ),
        // An AP read stays open until its data comes back, in the next read: two may overlap.
        ap(
            "ap-read",
            "read",
            vec![
                LinkDecl::new("request", vec![transfer()]),
                LinkDecl::new("data", vec![transfer()]),
                LinkDecl::new("context", vec![dp_write()]),
            ],
        )
        .with_lanes(2),
    ])
    .with_reasons([
        "DP bank unknown: no SELECT write decoded before this access",
        "no SELECT write decoded before this access",
        "data parity failed",
        "the SELECT value is lost in a recording gap",
        "DP bank unknown: the SELECT value is lost in a recording gap",
        "no IDR read of this AP decoded before this access",
        "the AP's IDR sets reserved bits, so the AP is unidentifiable",
    ])
    .with_needs(["SELECT", "IDR"])
    .with_causes([
        "result never read back",
        "the recording ends before the result is read back",
        GAP_CUT_TEXT,
    ])
    .with_open_at_most(3)
}

/// ADIv5's inputs: SWD's transfers, whose AP reads are posted, and JTAG-DP's, each read carrying
/// its own data.
pub const FROM_SWD: InputId = InputId(0);
pub const FROM_JTAG_DP: InputId = InputId(1);
/// Each AP's IDR from the start, AP 0 first, `IDR_NOT_GIVEN` for an AP left out. Empty, the
/// default, gives none.
pub const IDR: SettingId = SettingId(0);
pub const IDR_NOT_GIVEN: i64 = -1;

pub fn adi_definition() -> Arc<Definition> {
    Arc::new(
        Definition::new("adiv5", 1, adi_schema())
            .with_versions(3, 2)
            .with_inputs([
                ("swd", "SWD's transfers, an AP read's data arriving in the next AP or RDBUFF read."),
                ("jtag-dp", "JTAG-DP's transfers, each read carrying its own data."),
            ]
            .map(|(from, about)| {
                UpstreamDecl::new("transfers", Mode::Completed)
                    .from([from])
                    .with_kinds(["transfer"])
                    .with_fields("transfer", TRANSFER_READS)
                    .about(about)
            }))
            .with_settings(vec![
                SettingDecl::list("idr", IDR_NOT_GIVEN..=0xFFFF_FFFF, 256, vec![])
                    .label("APs' IDRs")
                    .about(
                        "Each AP's IDR where the recording starts, AP 0 first, until an IDR read \
                         gives it; -1 for an AP left out.",
                    )
                    .notation(Notation::Hex)
                    .entries("AP"),
            ]),
    )
}

/// ADIv5's IDR setting, as a binding gives it: each AP's IDR from the start, AP 0 first.
pub fn idr(by_ap: &[i64]) -> (&'static str, Setting) {
    ("idr", Setting::List(by_ap.to_vec()))
}

/// A DP register's name, by its index in `DP_NAMES`. None where that depends on the DP bank, which
/// isn't known.
pub fn dp_name(read: bool, addr: u8, bank: Option<u32>) -> Option<u16> {
    Some(match (read, addr) {
        (true, 0x0) => 0,
        (false, 0x0) => 1,
        (true, 0x8) => 2,
        (false, 0x8) => 3,
        (true, 0xC) => 4,
        (false, 0xC) => 5,
        (_, 0x4) => match bank {
            None => return None,
            Some(0) => 6,
            Some(1) => 7,
            Some(2) if read => 8,
            Some(3) if read => 9,
            Some(4) if read => 10,
            Some(_) => 11,
        },
        _ => 11,
    })
}

/// An AP's class from its IDR (C1.3.2, table C1-3), by its index in `CLASS_NAMES`, or why it has
/// none.
pub fn ap_class(idr: u32) -> Result<u16, Reason> {
    let designer = idr >> 17 & 0x7FF;
    let (variant, ty) = (idr >> 4 & 0xF, idr & 0xF);
    // A designer of zero is an early Arm DAP, whose CLASS reads as zero whatever the AP is.
    let arm = designer == ARM || designer == 0;
    Ok(match idr >> 13 & 0xF {
        _ if idr == 0 => ABSENT,
        _ if idr >> 8 & 0x1F != 0 => return Err(UNIDENTIFIABLE),
        0b1000 => MEM_AP,
        0b0001 => COM_AP,
        0b0000 if arm && ty == 0 && variant != 0 => JTAG_AP,
        0b0000 if designer == 0 && matches!(ty, 0x1 | 0x2 | 0x4..=0x8) => MEM_AP,
        _ => OTHER,
    })
}

/// An AP register's name, by its index in `AP_NAMES`, for an AP of `class` (None where it is not
/// known): IDR for any AP, the others by the class's register map (C2.6, table C3-10).
pub fn ap_name(class: Option<u16>, reg: u32) -> Option<u16> {
    Some(match (class, reg) {
        (_, 0xFC) => 10,
        (Some(MEM_AP), _) => match reg {
            0x00 => 0,
            0x04 => 1,
            0x08 => 2,
            0x0C => 3,
            0x10 => 4,
            0x14 => 5,
            0x18 => 6,
            0x1C => 7,
            0xF4 => 8,
            0xF8 => 9,
            _ => return None,
        },
        (Some(JTAG_AP), _) => match reg {
            0x00 => 0,
            0x04 => 11,
            0x08 => 12,
            0x10 => 13,
            0x14 => 14,
            0x18 => 15,
            0x1C => 16,
            _ => return None,
        },
        _ => return None,
    })
}

/// What it reads of a transfer, each field by its place here.
const TRANSFER_READS: [&str; 6] = ["port", "dir", "a", "ack", "data", "parity"];

/// An OK transfer as ADIv5 reads it.
struct Transfer {
    id: Id,
    start: Tick,
    end: Tick,
    cut: Option<Why>,
    ap: bool,
    read: bool,
    a: u8,
    /// Its data and where that is, the data None where its parity failed.
    data: Option<(Option<u32>, Span)>,
}

impl Transfer {
    /// None where the transfer wasn't answered OK, so nothing came of it.
    fn of(item: &Got<'_>) -> Option<Self> {
        // The places in `TRANSFER_READS`.
        let [port, dir, a, ack, data, parity] = std::array::from_fn(|k| k);
        if item.name(ack) != Some(0) {
            return None;
        }
        // A transfer with no parity, as JTAG-DP's, has none to fail.
        let good = item.name(parity).is_none_or(|p| p == swd::PARITY_OK);
        let word = |w: u64| good.then_some(w as u32);
        Some(Self {
            id: item.id(),
            start: item.start(),
            end: item.end()?,
            cut: item.cut(),
            ap: item.name(port)? == swd::AP,
            read: item.name(dir)? == swd::READ,
            a: item.word(a)? as u8,
            data: (item.word(data).map(word)).zip(item.span(data)),
        })
    }

    /// Sets `field` of `item` to its data, and gives the data where it is known.
    fn give(&self, item: &mut Item<'_>, field: FieldId) -> Option<u32> {
        let (word, span) = self.data?;
        match word {
            Some(w) => item.part(field, Val::Word(w.into()), span),
            None => item.part(field, PARITY_FAILED, span),
        };
        word
    }
}

/// Each AP's class, or why it has none.
type Classes = BTreeMap<u8, Result<u16, Reason>>;

/// An AP read waiting for its data.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Pending {
    id: Id,
    /// The AP an IDR read identifies, whose class the read takes from its own value.
    idr: Option<u8>,
}

/// What the transfers so far leave of the DP.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Dp {
    /// SELECT's value, and the write that gave it.
    select: Option<(u32, Id)>,
    /// Why SELECT isn't known, where input came before that this run has none of.
    blind: Option<Reason>,
    /// The item that says so, until a SELECT write.
    context: Option<Id>,
    pending: Option<Pending>,
    /// By each AP's last IDR read with a known value, else by the `idr` setting. An AP's IDR is
    /// read-only and fixed, so a recording gap forgets SELECT but not these.
    classes: Classes,
}

/// ADIv5's register accesses, with its settings.
pub struct Adi {
    /// Each read carries its own data, as JTAG-DP's do.
    own_reads: bool,
    /// The classes that the setting `idr` gives.
    given: Classes,
}

impl StackedDecoder for Adi {
    type State = Dp;

    fn definition() -> Definition {
        Arc::unwrap_or_clone(adi_definition())
    }

    fn bind(b: &Bound) -> Self {
        // Bound, each entry is a 32-bit IDR or `IDR_NOT_GIVEN`, and there are at most 256.
        let given = (b.list(IDR).unwrap_or(&[]).iter().enumerate())
            .filter(|&(_, &v)| v != IDR_NOT_GIVEN)
            .map(|(ap, &v)| (ap as u8, ap_class(v as u32)));
        Self {
            own_reads: b.input() == FROM_JTAG_DP,
            given: given.collect(),
        }
    }

    fn start(&self, from: Option<Tick>) -> Dp {
        Dp {
            select: None,
            blind: from.map(|_| NO_SELECT),
            context: None,
            pending: None,
            classes: self.given.clone(),
        }
    }

    fn begin(&self, s: &mut Dp, at: Tick, out: &mut Out<'_>) {
        if let Some(why) = s.blind {
            let mut item = out.item(CONTEXT, at);
            item.set(SELECT, needs_select(why));
            s.context = Some(item.id());
        }
    }

    fn take(&self, s: &mut Dp, item: &Got<'_>, out: &mut Out<'_>) {
        let Some(t) = Transfer::of(item) else {
            return;
        };
        if t.ap {
            return self.ap_access(s, &t, out);
        }
        if t.read
            && t.a == 0xC
            && let Some(p) = s.pending.take()
        {
            return complete(&mut s.classes, out.again(p.id), p.idr, &t);
        }
        dp_access(s, &t, out);
    }

    /// A read awaiting its result is cut short, and SELECT isn't known in what comes next, until a
    /// SELECT write.
    fn cut(&self, s: &mut Dp, cut: Cut, _: Tick, out: &mut Out<'_>) {
        let gap = cut.why == Why::Gap;
        if let Some(p) = s.pending.take() {
            let cause = if gap { GAP_CUT } else { ENDS_UNREAD };
            let item = unread(&s.classes, p, out);
            item.cut(cut.at, Status::Incomplete(cause), cut.why);
        }
        if let Some(id) = s.context.take() {
            let status = match gap {
                true => Status::Incomplete(GAP_CUT),
                false => Status::Complete,
            };
            out.again(id).cut(cut.at, status, cut.why);
        }
        (s.select, s.blind) = (None, Some(LOST_SELECT));
    }
}

impl Adi {
    fn ap_access(&self, s: &mut Dp, t: &Transfer, out: &mut Out<'_>) {
        // The AP and its register's address, or why they aren't known.
        let on = match s.select {
            Some((v, _)) => Ok(((v >> 24) as u8, (v >> 4 & 0xF) * 16 + u32::from(t.a))),
            None => Err(s.blind.unwrap_or(NO_SELECT)),
        };
        let class = match on {
            Ok((ap, _)) => class(&s.classes, ap),
            Err(why) => needs_select(why),
        };
        // The access before it, which this one may give its data to.
        if let Some(p) = s.pending.take() {
            match t.read {
                true => complete(&mut s.classes, out.again(p.id), p.idr, t),
                false => {
                    let item = unread(&s.classes, p, out);
                    item.incomplete(t.start, NEVER_READ);
                }
            }
        }

        let kind = if t.read { AP_READ } else { AP_WRITE };
        let mut item = out.anchored(kind, t.start, t.id.anchor);
        match on {
            Ok((ap, reg)) => {
                item.set(AP, Val::Word(ap.into()));
                item.set(AP_REG, Val::Word(reg.into()));
                let named = match class {
                    Val::Name(n) => Some(n),
                    _ => None,
                };
                if let Some(n) = ap_name(named, reg) {
                    item.set(AP_NAME, Val::Name(n));
                }
            }
            Err(why) => {
                item.set(AP, needs_select(why));
                item.set(AP_REG, needs_select(why));
            }
        }
        item.set(AP_A, Val::Word(t.a.into()));
        // An IDR read's class comes with its value.
        let idr = on.ok().filter(|&(_, reg)| t.read && reg == 0xFC);
        let idr = idr.map(|(ap, _)| ap);
        if idr.is_none() {
            item.set(AP_CLASS, class);
        }
        if !t.read {
            t.give(&mut item, AP_VALUE);
            item.link(W_TRANSFER, Ref::Upstream(t.id));
            context_link(s, &mut item, W_CONTEXT);
            item.end(t.end, Status::Complete, t.cut);
            return;
        }
        item.link(R_REQUEST, Ref::Upstream(t.id));
        context_link(s, &mut item, R_CONTEXT);
        if self.own_reads {
            return complete(&mut s.classes, item, idr, t);
        }
        let id = item.id();
        s.pending = Some(Pending { id, idr });
    }
}

fn dp_access(s: &mut Dp, t: &Transfer, out: &mut Out<'_>) {
    let kind = if t.read { DP_READ } else { DP_WRITE };
    let mut item = out.anchored(kind, t.start, t.id.anchor);
    let reg = match dp_name(t.read, t.a, s.select.map(|(v, _)| v & 0xF)) {
        Some(n) => Val::Name(n),
        None if s.blind == Some(LOST_SELECT) => needs_select(LOST_BANK),
        None => needs_select(BANK_UNKNOWN),
    };
    item.set(DP_REG, reg);
    let value = t.give(&mut item, DP_VALUE);
    item.link(DP_TRANSFER, Ref::Upstream(t.id));
    if t.a == 0x4 {
        context_link(s, &mut item, DP_CONTEXT);
    }
    let id = item.end(t.end, Status::Complete, t.cut);
    if !t.read
        && t.a == 0x8
        && let Some(v) = value
    {
        (s.select, s.blind) = (Some((v, id)), None);
        if let Some(context) = s.context.take() {
            let mut item = out.again(context);
            item.link(RESOLVED_BY, Ref::Own(id));
            item.close(t.start);
        }
    }
}

/// Closes a read with the data that `t` brought back. An IDR read of AP `idr` gives its class.
fn complete(classes: &mut Classes, mut item: Item<'_>, idr: Option<u8>, t: &Transfer) {
    let value = t.give(&mut item, AP_VALUE);
    if let Some(ap) = idr {
        if let Some(v) = value {
            classes.insert(ap, ap_class(v));
        }
        item.set(AP_CLASS, class(classes, ap));
    }
    item.link(R_DATA, Ref::Upstream(t.id));
    item.end(t.end, Status::Complete, t.cut);
}

/// Read `p`, to close before its data came back: an IDR read takes the class known before it.
fn unread<'a>(classes: &Classes, p: Pending, out: &'a mut Out<'_>) -> Item<'a> {
    let mut item = out.again(p.id);
    if let Some(ap) = p.idr {
        item.set(AP_CLASS, class(classes, ap));
    }
    item
}

/// AP `ap`'s class as an access to it carries it.
fn class(classes: &Classes, ap: u8) -> Val<'static> {
    match classes.get(&ap) {
        Some(&Ok(n)) => Val::Name(n),
        Some(&Err(why)) => why.into(),
        None => Val::Unknown(NO_IDR, Some(NEEDS_IDR)),
    }
}

/// Links `item` to the SELECT write that its register's bank or AP is by.
fn context_link(s: &Dp, item: &mut Item<'_>, link: LinkId) {
    if let Some((_, by)) = s.select {
        item.link(link, Ref::Own(by));
    }
}

fn needs_select(why: Reason) -> Val<'static> {
    Val::Unknown(why, Some(NEEDS_SELECT))
}

// ---- MEM-AP ------------------------------------------------------------------------------------

pub const MEM_CONTEXT: KindId = KindId(0);
pub const MEM_READ: KindId = KindId(1);
pub const MEM_WRITE: KindId = KindId(2);

pub const ACCESS: FieldId = FieldId(0);
pub const ADDRESS: FieldId = FieldId(0);
pub const MEM_NAME: FieldId = FieldId(1);
pub const MEM_VALUE: FieldId = FieldId(2);

pub const ACCESS_LINK: LinkId = LinkId(0);
pub const ADDRESS_FROM: LinkId = LinkId(1);
pub const INCREMENT_FROM: LinkId = LinkId(2);

pub const SCS_NAMES: [&str; 9] = [
    "CPUID", "DFSR", "DHCSR", "DCRSR", "DCRDR", "DEMCR", "DWT_CTRL", "FP_CTRL", "FP_COMP",
];

pub const AP_UNKNOWN: Reason = Reason(0);
pub const NO_TAR: Reason = Reason(1);
pub const PAST_1K: Reason = Reason(2);
pub const PACKED_WORD: Reason = Reason(3);
pub const NO_CSW: Reason = Reason(4);
pub const LOST_TAR: Reason = Reason(5);
pub const PACKED_WIDE: Reason = Reason(6);
pub const WIDE_CUT: Reason = Reason(7);
pub const CSW_RESERVED: Reason = Reason(8);
pub const UNALIGNED: Reason = Reason(9);
pub const UNPREDICTABLE: Reason = Reason(10);
pub const BD_SIZE: Reason = Reason(11);
pub const BD_ORDER: Reason = Reason(12);
pub const UNREAD: Reason = Reason(13);
pub const MEM_PARITY: Reason = Reason(14);
pub const MEM_NEEDS_SELECT: Need = Need(0);
pub const NEEDS_TAR: Need = Need(1);
pub const NEEDS_CSW: Need = Need(2);
pub const MEM_GAP_CUT: Cause = Cause(0);
pub const CSW_ENDS: Cause = Cause(1);
pub const INTERRUPTED: Cause = Cause(2);
pub const MEM_ENDS: Cause = Cause(3);

pub fn mem_schema() -> Schema {
    let w = |bits| FieldType::Word { bits };
    let access = || {
        vec![
            LinkTo::Upstream(name("ap-read")),
            LinkTo::Upstream(name("ap-write")),
        ]
    };
    // "read 0xE000EDF0 DHCSR = 0x...", or without a register's name, "write 0x20000040 = 0x...".
    let mem = |kind: &'static str, verb: &'static str| {
        let head = || Label::default().text(verb).text(" ");
        KindDecl::new(kind)
            .with_fields(vec![
                field("address", w(32)),
                field("name", FieldType::Name(SCS_NAMES.map(name).to_vec())),
                field("value", FieldType::Bits { max: 256 }),
            ])
            .with_links(vec![
                LinkDecl::new("access", access()),
                LinkDecl::new(
                    "address from",
                    vec![
                        LinkTo::Upstream(name("ap-read")),
                        LinkTo::Upstream(name("ap-write")),
                        LinkTo::Own(name("mem-read")),
                        LinkTo::Own(name("mem-write")),
                    ],
                ),
                LinkDecl::new("increment from", access()),
            ])
            .with_labels(vec![
                (head().field(ADDRESS).text(" ").field(MEM_NAME))
                    .text(" = ")
                    .field(MEM_VALUE),
                head().field(ADDRESS).text(" = ").field(MEM_VALUE),
                head().field(MEM_NAME),
                head().field(ADDRESS),
                Label::default().text(verb),
            ])
    };
    Schema::new(vec![
        KindDecl::new("context")
            .with_fields(vec![field("access", FieldType::Name(vec![name("DRW")]))]),
        // A read's bytes are what a log or a string in the target's memory says: its text.
        mem("mem-read", "read").with_text(MEM_VALUE),
        mem("mem-write", "write"),
    ])
    .with_reasons([
        "AP register unknown, so memory accesses cannot be told apart",
        "no TAR write decoded before this access",
        "auto-increment past a 1 KiB boundary is implementation defined",
        "packed word accesses increment only on a MEM-AP that takes packed transfers, which a CSW \
         write does not show",
        "CSW unknown, so the access size and auto-increment are unknown",
        "the TAR value is lost in a recording gap",
        "packed transfers wider than a word are unpredictable",
        "a wide access cut short leaves TAR unknown",
        "CSW holds a reserved AddrInc or Size, so the access is unknown",
        "an access not aligned to its size is implementation defined",
        "another register access in the middle of a wide access is unpredictable",
        "banked data accesses other than word or doubleword are unpredictable",
        "a doubleword's banked data access that starts with its pair's second register is \
         unpredictable",
        "the AP read closed before its result came back",
        "data parity failed",
    ])
    .with_needs(["SELECT", "TAR", "CSW"])
    .with_causes([
        GAP_CUT_TEXT,
        "a CSW access ends it before its last word, and a write ended so makes no memory access",
        "another register access interrupts it, which is unpredictable",
        "the recording ends before its last word",
    ])
    // A wide access stays open over its words, at most one on each AP, and the context item.
    .with_open_at_most(257)
}

pub fn mem_definition() -> Arc<Definition> {
    Arc::new(
        Definition::new("mem-ap", 1, mem_schema())
            .with_versions(2, 2)
            .with_inputs([UpstreamDecl::new("accesses", Mode::Completed)
                .from(["adiv5"])
                .with_kinds(["ap-read", "ap-write"])
                .with_fields("ap-read", ACCESS_READS)
                .with_fields("ap-write", ACCESS_READS)
                .about("ADIv5's AP reads and writes.")]),
    )
}

/// A System Control Space register's name, by its index in `SCS_NAMES`.
pub fn scs_name(addr: u32) -> Option<u16> {
    Some(match addr {
        0xE000_ED00 => 0,
        0xE000_ED30 => 1,
        0xE000_EDF0 => 2,
        0xE000_EDF4 => 3,
        0xE000_EDF8 => 4,
        0xE000_EDFC => 5,
        0xE000_1000 => 6,
        0xE000_2000 => 7,
        0xE000_2008..=0xE000_2024 => 8,
        _ => return None,
    })
}

/// What it reads of an AP access, each field by its place here.
const ACCESS_READS: [&str; 4] = ["ap", "reg", "value", "class"];

/// An AP access whose AP and register are known.
struct Access {
    id: Id,
    start: Tick,
    end: Tick,
    cut: Option<Why>,
    write: bool,
    reg: u32,
    /// Its data and where that is, or why the data is unknown.
    data: Result<(u32, Span), Reason>,
}

/// How far a DRW access moves TAR under CSW `csw`, `read` back from the MEM-AP or as written. A
/// wide access moves it once, after its last DRW access.
fn increment(csw: u32, read: bool) -> Result<u32, Reason> {
    match (csw >> 4 & 3, csw & 7) {
        (0b00, _) => Ok(0),
        (0b11, _) | (_, 0b110 | 0b111) => Err(CSW_RESERVED),
        (0b01, size) => Ok(1 << size),
        // Packed: a word's bytes in accesses of the size, so four.
        (0b10, 0b000 | 0b001) => Ok(4),
        // A MEM-AP that takes only words takes packed for off, and a read of CSW says so.
        (0b10, 0b010) if read => Ok(4),
        (0b10, 0b010) => Err(PACKED_WORD),
        _ => Err(PACKED_WIDE),
    }
}

/// The bytes one DRW or banked data word moved, lowest address first, from address `from`: each
/// from the byte lane its address gives (table C2-3, C2.2.7).
fn lanes(word: u32, from: u32) -> [u8; 4] {
    std::array::from_fn(|k| (word >> (8 * (from.wrapping_add(k as u32) & 3))) as u8)
}

/// An AP's CSW as MEM-AP last saw it.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Csw {
    value: u32,
    from: Id,
    /// Read back from the MEM-AP, so what it took rather than what a write asked for.
    read: bool,
}

/// An AP's TAR as MEM-AP knows it, and the item it came from.
type Tar = (Result<u32, Reason>, Ref);

/// A memory access wider than a word, open over the DRW or banked data accesses it takes, the
/// least significant word first (table C2-20, C2.6.2.2).
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Wide {
    id: Id,
    write: bool,
    /// The register its next word goes through: DRW, or the pair's second banked data register.
    next: u32,
    /// Each word and its span, or why it is unknown; and how many it takes.
    words: Vec<Result<(u32, Span), Reason>>,
    need: u8,
    /// TAR at the first word, for a DRW access; a banked data access leaves TAR as it is.
    tar: Option<Tar>,
    csw: Csw,
}

/// What the accesses so far leave of one AP.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct MemAp {
    csw: Option<Csw>,
    /// None where nothing says what it holds: `Memory::no_tar` says why.
    tar: Option<Tar>,
    wide: Option<Wide>,
}

/// What the accesses so far leave of each AP.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Memory {
    aps: BTreeMap<u8, MemAp>,
    /// Why an AP's TAR isn't known: nothing decoded yet, or a recording gap.
    no_tar: Reason,
    /// The item that says no access can be told apart, until one whose AP and register are known.
    context: Option<Id>,
}

/// MEM-AP over ADIv5's AP accesses. An access to an AP that ADIv5 knows is of another class is
/// skipped.
pub struct Mem;

impl StackedDecoder for Mem {
    type State = Memory;

    fn definition() -> Definition {
        Arc::unwrap_or_clone(mem_definition())
    }

    fn bind(_: &Bound) -> Self {
        Self
    }

    fn start(&self, _: Option<Tick>) -> Memory {
        Memory {
            aps: BTreeMap::new(),
            no_tar: NO_TAR,
            context: None,
        }
    }

    fn take(&self, s: &mut Memory, item: &Got<'_>, out: &mut Out<'_>) {
        // The places in `ACCESS_READS`.
        let [ap, reg, value, class] = std::array::from_fn(|k| k);
        let start = item.start();
        let (Some(ap), Some(reg)) = (item.word(ap), item.word(reg)) else {
            if s.context.is_none() {
                let mut context = out.anchored(MEM_CONTEXT, start, item.id().anchor);
                context.set(ACCESS, Val::Unknown(AP_UNKNOWN, Some(MEM_NEEDS_SELECT)));
                s.context = Some(context.id());
            }
            return;
        };
        if let Some(id) = s.context.take() {
            out.again(id).close(start);
        }
        let write = item.id().kind == AP_WRITE;
        let data = match (item.word(value).zip(item.span(value)), item.field(value)) {
            (Some((w, span)), _) => Ok((w as u32, span)),
            (None, Some(Val::Unknown(PARITY_FAILED, _))) => Err(MEM_PARITY),
            // A read closed incomplete: made, but its result never came back.
            (None, _) => Err(UNREAD),
        };
        // A write whose data fails parity is dropped, and WDATAERR set (B4.2.8.3).
        if item.name(class).is_some_and(|c| c != MEM_AP) || write && data.is_err() {
            return;
        }
        let a = Access {
            id: item.id(),
            start,
            end: item.end().unwrap_or(start),
            cut: item.cut(),
            write,
            reg: reg as u32,
            data,
        };
        let no_tar = s.no_tar;
        s.aps.entry(ap as u8).or_default().take(&a, no_tar, out);
    }

    /// Every AP's TAR and CSW are unknown after it.
    fn cut(&self, s: &mut Memory, cut: Cut, _: Tick, out: &mut Out<'_>) {
        let gap = cut.why == Why::Gap;
        for w in std::mem::take(&mut s.aps)
            .into_values()
            .filter_map(|ap| ap.wide)
        {
            let cause = if gap { MEM_GAP_CUT } else { MEM_ENDS };
            let status = Status::Incomplete(cause);
            out.again(w.id).cut(cut.at, status, cut.why);
        }
        if let Some(id) = s.context.take() {
            let status = match gap {
                true => Status::Incomplete(MEM_GAP_CUT),
                false => Status::Complete,
            };
            out.again(id).cut(cut.at, status, cut.why);
        }
        s.no_tar = LOST_TAR;
    }

    /// A wide access's value is set at its last word and spans back to its first.
    fn holds(&self, s: &Memory) -> Option<Tick> {
        let wides = s.aps.values().filter_map(|ap| ap.wide.as_ref());
        let firsts = wides.filter_map(|w| w.words.first()?.ok());
        firsts.map(|(_, span)| span.start).min()
    }
}

impl MemAp {
    /// An access to this AP, whose TAR is unknown for `no_tar` where nothing says what it holds.
    fn take(&mut self, a: &Access, no_tar: Reason, out: &mut Out<'_>) {
        if let Some(w) = self.wide.take() {
            if a.reg == w.next && a.write == w.write {
                return self.word(w, a, out);
            }
            if a.reg != 0x00 {
                out.again(w.id).incomplete(a.start, INTERRUPTED);
                // The access that interrupts it, and TAR after it, are unpredictable.
                self.tar = Some((Err(UNPREDICTABLE), Ref::Upstream(a.id)));
                return;
            }
            out.again(w.id).incomplete(a.start, CSW_ENDS);
            if matches!(w.tar, Some((Ok(_), _))) && increment(w.csw.value, w.csw.read) != Ok(0) {
                self.tar = Some((Err(WIDE_CUT), Ref::Own(w.id)));
            }
        }
        match (a.reg, a.data) {
            (0x00, Ok((value, _))) => {
                self.csw = Some(Csw {
                    value,
                    from: a.id,
                    read: !a.write,
                });
            }
            (0x04, Ok((value, _))) => self.tar = Some((Ok(value), Ref::Upstream(a.id))),
            (0x0C | 0x10..=0x1C, _) => self.memory(a, no_tar, out),
            _ => {}
        }
    }

    /// A DRW or banked data access: a memory access, or the first word of a wide one.
    fn memory(&mut self, a: &Access, no_tar: Reason, out: &mut Out<'_>) {
        let drw = a.reg == 0x0C;
        let (csw, tar) = (self.csw, self.tar);
        let size = csw.map(|c| c.value & 7);
        let packed = csw.is_some_and(|c| c.value >> 4 & 3 == 0b10);
        // A doubleword's banked data accesses start at its pair's first register's (table C2-11).
        let address = tar.map_or(Err(no_tar), |(t, _)| t).map(|t| match drw {
            true => t,
            false => (t & !0xF) + (a.reg - 0x10),
        });
        let kind = if a.write { MEM_WRITE } else { MEM_READ };
        let mut item = out.anchored(kind, a.start, a.id.anchor);
        item.set(
            ADDRESS,
            match address {
                Ok(t) => Val::Word(t.into()),
                Err(why) => Val::Unknown(why, Some(NEEDS_TAR)),
            },
        );
        if let Some(n) = address.ok().and_then(scs_name) {
            item.set(MEM_NAME, Val::Name(n));
        }
        item.link(ACCESS_LINK, Ref::Upstream(a.id));
        if let Some((_, from)) = tar {
            item.link(ADDRESS_FROM, from);
        }
        if drw && let Some(c) = csw {
            item.link(INCREMENT_FROM, Ref::Upstream(c.from));
        }
        let id = item.id();
        let need = match size {
            Some(s @ 3..=5) if drw && !packed => Some(1 << (s - 2)),
            Some(3) if !drw && a.reg & 4 == 0 => Some(2),
            _ => None,
        };
        if let (Some(need), Some(csw)) = (need, csw) {
            self.wide = Some(Wide {
                id,
                write: a.write,
                next: if drw { a.reg } else { a.reg + 4 },
                words: vec![a.data],
                need,
                tar: tar.filter(|_| drw),
                csw,
            });
            return;
        }
        let bytes: [u8; 4];
        let value = match (size, a.data) {
            (_, Err(why)) => why.into(),
            (None, _) => Val::Unknown(NO_CSW, Some(NEEDS_CSW)),
            (Some(6 | 7), _) => CSW_RESERVED.into(),
            (Some(3..=5), _) if drw => PACKED_WIDE.into(),
            (Some(3), _) => BD_ORDER.into(),
            (Some(s), _) if !drw && s != 2 => BD_SIZE.into(),
            (Some(s), Ok((v, _))) => {
                let (each, n) = (1 << s, if packed { 4 } else { 1 << s });
                match address {
                    Ok(t) if t % each != 0 => UNALIGNED.into(),
                    // A packed access whose later bytes are past a 1 KiB boundary.
                    Ok(t) if (t ^ t.wrapping_add(n - 1)) & !0x3FF != 0 => PAST_1K.into(),
                    Ok(t) => {
                        bytes = lanes(v, t);
                        Val::Bits(&bytes, 8 * n)
                    }
                    // TAR unknown: a word's bytes in lane order, as an aligned access holds them.
                    Err(_) if s == 2 => {
                        bytes = lanes(v, 0);
                        Val::Bits(&bytes, 32)
                    }
                    Err(why) => Val::Unknown(why, Some(NEEDS_TAR)),
                }
            }
        };
        match a.data {
            Ok((_, span)) => item.part(MEM_VALUE, value, span),
            Err(_) => item.set(MEM_VALUE, value),
        };
        item.end(a.end, Status::Complete, a.cut);
        if drw {
            self.moved(tar, csw, id);
        }
    }

    /// TAR, `tar` before it, after DRW access `id` or a wide one's last word.
    fn moved(&mut self, tar: Option<Tar>, csw: Option<Csw>, id: Id) {
        let Some((tar, _)) = tar else {
            return;
        };
        let step = csw.map_or(Err(NO_CSW), |c| increment(c.value, c.read));
        let next = tar.and_then(|t| {
            let n = t.wrapping_add(step?);
            match (n ^ t) & !0x3FF {
                0 => Ok(n),
                _ => Err(PAST_1K),
            }
        });
        self.tar = Some((next, Ref::Own(id)));
    }

    /// One more word of the wide access `w`; its last closes it.
    fn word(&mut self, mut w: Wide, a: &Access, out: &mut Out<'_>) {
        let mut item = out.again(w.id);
        item.link(ACCESS_LINK, Ref::Upstream(a.id));
        w.words.push(a.data);
        if w.words.len() < usize::from(w.need) {
            self.wide = Some(w);
            return;
        }
        let words: Result<Vec<(u32, Span)>, Reason> = w.words.iter().copied().collect();
        match words.as_deref() {
            Ok([first, .., last]) => {
                let span = Span {
                    start: first.1.start,
                    end: last.1.end,
                };
                let words = words.iter().flatten();
                let bytes: Vec<u8> = words.flat_map(|(x, _)| x.to_le_bytes()).collect();
                let bits = 8 * bytes.len() as u32;
                item.part(MEM_VALUE, Val::Bits(&bytes, bits), span);
            }
            Ok(_) => {}
            Err(&why) => {
                item.set(MEM_VALUE, why);
            }
        }
        item.end(a.end, Status::Complete, a.cut);
        if w.tar.is_some() {
            self.moved(w.tar, Some(w.csw), w.id);
        }
    }
}
