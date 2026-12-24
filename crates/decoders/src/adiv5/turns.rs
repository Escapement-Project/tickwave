//! ADIv5 and MEM-AP as decoders that take turns, for JTAG-DP, which takes them too: a decoder on
//! `contract` can't be stacked on one that takes turns. They give what those above this module give,
//! and a context item of no length where two gaps meet besides. They go once JTAG-DP has moved.

use super::*;
use crate::state;
use escapement_tickwave_decode::{
    Completed, Cut, Decoder, Delivery, Exchange, Factory, InputDecl, Op, Out, Pause, Restorer,
    StateError, Value,
};
use foldhash::HashMap;

/// `d` as it was before its decoder moved.
fn taking_turns(d: Arc<Definition>, mode: Mode) -> Arc<Definition> {
    let mut d = Arc::unwrap_or_clone(d).with_versions(2, 1);
    for input in &mut d.inputs {
        if let InputDecl::Upstream(up) = input {
            up.mode = mode;
            up.fields.clear();
        }
    }
    Arc::new(d)
}

pub fn adi_definition() -> Arc<Definition> {
    taking_turns(super::adi_definition(), Mode::Pieces)
}

pub fn mem_definition() -> Arc<Definition> {
    taking_turns(super::mem_definition(), Mode::Completed)
}

fn unknown(reason: Reason) -> Value {
    Value::Unknown {
        reason,
        needs: Some(NEEDS_SELECT),
    }
}

fn word(value: u64, bits: u8) -> Value {
    Value::Word { value, bits }
}

/// A DP register's name, or why it is unknown.
fn dp_name(read: bool, addr: u8, bank: Option<u32>) -> Value {
    super::dp_name(read, addr, bank).map_or(unknown(BANK_UNKNOWN), Value::Name)
}

/// A closed SWD transfer as ADIv5 reads it.
#[derive(Clone, Debug)]
pub struct Closed {
    pub cut: Option<Cut>,
    pub id: Id,
    pub start: Tick,
    pub end: Tick,
    pub ap: bool,
    pub read: bool,
    pub addr: u8,
    pub ack: u8,
    pub data: Option<(Value, Span)>,
}

/// An AP read waiting for its data.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Pending {
    id: Id,
    /// The AP an IDR read identifies, whose class the read takes from its own value.
    idr: Option<u8>,
}

/// What ADIv5 needs of an SWD transfer, gathered from its pieces.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Partial {
    start: Tick,
    ap: bool,
    read: bool,
    addr: u8,
    ack: u8,
    data: Option<(u64, Span)>,
    parity: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct Adi {
    select: Option<(u32, Id)>,
    /// Why `select` is None: nothing decoded yet, or a recording gap.
    unknown: Reason,
    pending: Option<Pending>,
    context: Option<Id>,
    local: Option<Tick>,
    started: bool,
    building: HashMap<Id, Partial>,
    up: Option<Tick>,
    /// Each read carries its own data, as JTAG-DP's do.
    own_reads: bool,
    /// Each AP's class from its last IDR read with a known value, else from the `idr` setting, or
    /// why it has none. An AP's IDR is read-only and fixed, so a recording gap forgets SELECT but
    /// not these.
    classes: HashMap<u8, Result<u16, Reason>>,
}

impl Adi {
    pub fn new(local: Option<Tick>) -> Self {
        Self {
            select: None,
            unknown: NO_SELECT,
            pending: None,
            context: None,
            local,
            started: false,
            building: HashMap::default(),
            up: None,
            own_reads: false,
            classes: HashMap::default(),
        }
    }

    pub fn factory() -> Factory {
        Box::new(|b, local| {
            let mut adi = Self::new(local);
            adi.own_reads = b.input() == FROM_JTAG_DP;
            // Bound, each entry is a 32-bit IDR or `IDR_NOT_GIVEN`, and there are at most 256.
            for (ap, &v) in b.list(IDR).unwrap_or(&[]).iter().enumerate() {
                if v != IDR_NOT_GIVEN {
                    adi.classes.insert(ap as u8, ap_class(v as u32));
                }
            }
            Box::new(adi)
        })
    }

    /// A decode that starts without earlier context opens a context item where it starts.
    fn start(&mut self, out: &mut Out) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        if let Some(at) = self.local {
            let id = Id::new(CONTEXT, at);
            out.open(id, None, at);
            out.set(id, SELECT, unknown(NO_SELECT));
            self.context = Some(id);
        }
    }

    /// Input lost from `from` to `to`: a read awaiting its result is cut short, and SELECT is
    /// unknown from `to` until a SELECT write, in a context item there.
    fn gap(&mut self, from: Tick, to: Tick, out: &mut Out) {
        if let Some(p) = self.pending.take() {
            self.unread(p, from, GAP_CUT, Some(Cut::Gap), out);
        }
        if let Some(ctx) = self.context.take() {
            out.close_with(ctx, from, Status::Incomplete(GAP_CUT), Some(Cut::Gap));
        }
        self.select = None;
        self.unknown = LOST_SELECT;
        let id = Id::new(CONTEXT, to);
        out.open(id, None, to);
        out.set(id, SELECT, unknown(LOST_SELECT));
        self.context = Some(id);
    }

    /// AP `ap`'s class as an access to it carries it.
    fn class(&self, ap: u8) -> Value {
        match self.classes.get(&ap) {
            Some(&Ok(n)) => Value::Name(n),
            Some(&Err(reason)) => Value::Unknown {
                reason,
                needs: None,
            },
            None => Value::Unknown {
                reason: NO_IDR,
                needs: Some(NEEDS_IDR),
            },
        }
    }

    /// A read closed before its data came back: an IDR read takes the class known before it.
    fn unread(&self, p: Pending, at: Tick, cause: Cause, cut: Option<Cut>, out: &mut Out) {
        if let Some(ap) = p.idr {
            out.set(p.id, AP_CLASS, self.class(ap));
        }
        out.close_with(p.id, at, Status::Incomplete(cause), cut);
    }

    fn context_link(&self, id: Id, link: LinkId, out: &mut Out) {
        if let Some((_, s)) = &self.select {
            out.link(id, link, Ref::Own(*s));
        }
    }

    fn value(out: &mut Out, id: Id, field: FieldId, c: &Closed) -> Option<(u32, Span)> {
        let (v, span) = c.data.clone()?;
        let known = match v {
            Value::Word { value, .. } => Some((value as u32, span)),
            _ => None,
        };
        out.part(id, field, v, span, None);
        known
    }

    fn consume(&mut self, c: &Closed, out: &mut Out) {
        if c.ack != 1 {
            return;
        }
        let bank = self.select.as_ref().map(|(s, _)| s & 0xF);
        if !c.ap
            && c.read
            && c.addr == 0xC
            && let Some(p) = self.pending.take()
        {
            self.complete(p, c, out);
            return;
        }
        if !c.ap {
            let kind = if c.read { DP_READ } else { DP_WRITE };
            let id = Id::new(kind, c.id.anchor);
            out.open(id, None, c.start);
            let reg = match dp_name(c.read, c.addr, bank) {
                Value::Unknown { .. } if self.unknown == LOST_SELECT => unknown(LOST_BANK),
                known => known,
            };
            out.set(id, DP_REG, reg);
            let v = Self::value(out, id, DP_VALUE, c);
            out.link(id, DP_TRANSFER, Ref::Upstream(c.id));
            if c.addr == 0x4 {
                self.context_link(id, DP_CONTEXT, out);
            }
            out.close_with(id, c.end, Status::Complete, c.cut);
            if !c.read
                && c.addr == 0x8
                && let Some((s, _)) = v
            {
                self.select = Some((s, id));
                self.unknown = NO_SELECT;
                if let Some(ctx) = self.context.take() {
                    out.link(ctx, RESOLVED_BY, Ref::Own(id));
                    out.close(ctx, c.start, Status::Complete);
                }
            }
            return;
        }
        let ap = self.select.as_ref().map(|(s, _)| (s >> 24) as u8);
        let reg = self
            .select
            .as_ref()
            .map(|(s, _)| ((s >> 4) & 0xF) * 16 + u32::from(c.addr));
        let why = self.unknown;
        let class = ap.map_or(unknown(why), |a| self.class(a));
        let named = match class {
            Value::Name(n) => Some(n),
            _ => None,
        };
        // An IDR read's class comes with its value.
        let idr = ap.filter(|_| c.read && reg == Some(0xFC));
        let fields = |out: &mut Out, id: Id| {
            out.set(id, AP, ap.map_or(unknown(why), |a| word(a.into(), 8)));
            out.set(id, AP_REG, reg.map_or(unknown(why), |r| word(r.into(), 8)));
            if let Some(n) = reg.and_then(|r| ap_name(named, r)) {
                out.set(id, AP_NAME, Value::Name(n));
            }
            out.set(id, AP_A, word(c.addr.into(), 4));
            if idr.is_none() {
                out.set(id, AP_CLASS, class);
            }
        };
        if !c.read {
            if let Some(p) = self.pending.take() {
                self.unread(p, c.start, NEVER_READ, None, out);
            }
            let id = Id::new(AP_WRITE, c.id.anchor);
            out.open(id, None, c.start);
            fields(out, id);
            Self::value(out, id, AP_VALUE, c);
            out.link(id, W_TRANSFER, Ref::Upstream(c.id));
            self.context_link(id, W_CONTEXT, out);
            out.close_with(id, c.end, Status::Complete, c.cut);
            return;
        }
        if let Some(p) = self.pending.take() {
            self.complete(p, c, out);
        }
        let id = Id::new(AP_READ, c.id.anchor);
        out.open(id, None, c.start);
        fields(out, id);
        out.link(id, R_REQUEST, Ref::Upstream(c.id));
        self.context_link(id, R_CONTEXT, out);
        let p = Pending { id, idr };
        if self.own_reads {
            self.complete(p, c, out);
        } else {
            self.pending = Some(p);
        }
    }

    fn finish(&mut self, end: Tick, out: &mut Out) {
        if let Some(p) = self.pending.take() {
            self.unread(p, end, ENDS_UNREAD, Some(Cut::RecordingEnd), out);
        }
        if let Some(ctx) = self.context.take() {
            out.close_with(ctx, end, Status::Complete, Some(Cut::RecordingEnd));
        }
    }

    fn complete(&mut self, p: Pending, c: &Closed, out: &mut Out) {
        let v = Self::value(out, p.id, AP_VALUE, c);
        if let Some(ap) = p.idr {
            if let Some((idr, _)) = v {
                self.classes.insert(ap, ap_class(idr));
            }
            out.set(p.id, AP_CLASS, self.class(ap));
        }
        out.link(p.id, R_DATA, Ref::Upstream(c.id));
        out.close_with(p.id, c.end, Status::Complete, c.cut);
    }

    fn piece(&mut self, op: &Op, out: &mut Out) {
        match *op {
            Op::Open { id, start, .. } => {
                self.building.insert(
                    id,
                    Partial {
                        start,
                        ..Partial::default()
                    },
                );
            }
            Op::Set {
                id,
                field,
                ref value,
                span,
                ..
            } => {
                let Some(p) = self.building.get_mut(&id) else {
                    return;
                };
                match (field, value) {
                    (swd::PORT, &Value::Name(n)) => p.ap = n == swd::AP,
                    (swd::DIR, &Value::Name(n)) => p.read = n == swd::READ,
                    (swd::A, &Value::Word { value, .. }) => p.addr = value as u8,
                    (swd::ACK, &Value::Name(n)) => {
                        p.ack = [1, 2, 4, 7, 0].get(usize::from(n)).copied().unwrap_or(0);
                    }
                    (swd::DATA, &Value::Word { value, .. }) => {
                        if let Some(span) = span {
                            p.data = Some((value, span));
                        }
                    }
                    (swd::PARITY, &Value::Name(n)) => p.parity = Some(n == swd::PARITY_OK),
                    _ => {}
                }
            }
            Op::Close { id, end, cut, .. } => {
                let Some(p) = self.building.remove(&id) else {
                    return;
                };
                let data = p.data.map(|(w, span)| {
                    // A transfer with no parity, as JTAG-DP's, has none to fail.
                    let v = if p.parity != Some(false) {
                        word(w, 32)
                    } else {
                        Value::Unknown {
                            reason: PARITY_FAILED,
                            needs: None,
                        }
                    };
                    (v, span)
                });
                let c = Closed {
                    cut,
                    id,
                    start: p.start,
                    end,
                    ap: p.ap,
                    read: p.read,
                    addr: p.addr,
                    ack: p.ack,
                    data,
                };
                self.consume(&c, out);
            }
            _ => {}
        }
    }
}

impl Decoder for Adi {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
        self.start(&mut ex.out);
        while let Some(d) = ex.receive() {
            match d {
                Delivery::Piece { piece, .. } => self.piece(piece.op(), &mut ex.out),
                Delivery::Frontier { start, .. } => self.up = Some(start),
                Delivery::End { end, .. } => {
                    self.finish(end, &mut ex.out);
                    ex.finish(end);
                    return Pause::Finished;
                }
                Delivery::Lost { span, .. } => {
                    self.building.clear();
                    self.gap(span.start, span.end, &mut ex.out);
                    ex.lost(span.start, span.end);
                }
                _ => {}
            }
        }
        // Its items start where SWD transfers start, so SWD's start frontier is its own.
        if let Some(up) = self.up {
            ex.frontier(up);
        }
        Pause::Input
    }

    fn save(&self) -> Option<Box<dyn Decoder>> {
        Some(Box::new(self.clone()))
    }

    fn heap_bytes(&self) -> usize {
        crate::held::<(Id, Partial)>(self.building.capacity())
            + crate::held::<(u8, Result<u16, Reason>)>(self.classes.capacity())
    }

    fn write_state(&self, out: &mut Vec<u8>) -> bool {
        let mut building: Vec<(Id, Partial)> = (self.building.iter())
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        building.sort_unstable_by_key(|(k, _)| *k);
        let mut classes: Vec<(u8, Result<u16, Reason>)> =
            self.classes.iter().map(|(k, v)| (*k, *v)).collect();
        classes.sort_unstable_by_key(|(k, _)| *k);
        let s = AdiState {
            select: self.select,
            unknown: self.unknown,
            pending: self.pending,
            context: self.context,
            local: self.local,
            started: self.started,
            building,
            up: self.up,
            classes,
        };
        state::write(&s, out)
    }
}

/// The most SWD or JTAG-DP transfers ADIv5 reads at once.
const BUILDING_AT_MOST: usize = 64;

/// ADIv5's state as it writes it, its maps in key order. Each AP's class is the input's by now:
/// the `idr` setting only gives it before an IDR read.
#[derive(Serialize, Deserialize)]
struct AdiState {
    select: Option<(u32, Id)>,
    unknown: Reason,
    pending: Option<Pending>,
    context: Option<Id>,
    local: Option<Tick>,
    started: bool,
    building: Vec<(Id, Partial)>,
    up: Option<Tick>,
    classes: Vec<(u8, Result<u16, Reason>)>,
}

impl Adi {
    /// Makes runs of ADIv5 from their state's bytes, reading what the binding's input gives.
    pub fn restorer() -> Restorer {
        Box::new(|b, bytes| {
            let s: AdiState = state::read(bytes)?;
            state::check(
                s.building.len() <= BUILDING_AT_MOST,
                "more transfers than it reads at once",
            )?;
            let ids = |v: &[(Id, Partial)]| v.windows(2).all(|w| w[0].0 < w[1].0);
            state::check(ids(&s.building), "transfers out of order")?;
            state::check(
                s.classes.windows(2).all(|w| w[0].0 < w[1].0),
                "APs out of order",
            )?;
            let mut ticks: Vec<Tick> = s.local.into_iter().chain(s.up).collect();
            ticks.extend(s.select.map(|(_, id)| id.anchor));
            ticks.extend(s.pending.map(|p| p.id.anchor));
            ticks.extend(s.context.map(|id| id.anchor));
            for (id, p) in &s.building {
                ticks.extend([id.anchor, p.start]);
                ticks.extend(p.data.iter().flat_map(|(_, sp)| state::span_ticks(sp)));
            }
            state::ticks(ticks)?;
            let mut adi = Self::new(s.local);
            adi.own_reads = b.input() == FROM_JTAG_DP;
            adi.select = s.select;
            adi.unknown = s.unknown;
            adi.pending = s.pending;
            adi.context = s.context;
            adi.started = s.started;
            adi.building = s.building.into_iter().collect();
            adi.up = s.up;
            adi.classes = s.classes.into_iter().collect();
            Ok(Box::new(adi) as Box<dyn Decoder>)
        })
    }
}

/// A completed ADIv5 AP access as MEM-AP reads it.
#[derive(Clone, Debug)]
pub struct Access {
    pub cut: Option<Cut>,
    pub id: Id,
    pub span: Span,
    pub write: bool,
    pub ap: Option<u8>,
    pub reg: Option<u32>,
    pub value: Option<(u32, Span)>,
    /// The AP's class, where ADIv5 knows it.
    pub class: Option<u16>,
    /// The value's parity failed: for a write, the target ignores it; for a read, the access was
    /// made but its value is unknown.
    pub parity_failed: bool,
}

impl Access {
    pub fn of(item: &Completed) -> Self {
        let word = |f| match item.field(f).map(|f| &f.value) {
            Some(Value::Word { value, .. }) => Some(*value),
            _ => None,
        };
        let value = item.field(AP_VALUE).and_then(|f| match (&f.value, f.span) {
            (Value::Word { value, .. }, Some(s)) => Some((*value as u32, s)),
            _ => None,
        });
        Self {
            id: item.id,
            cut: item.cut,
            span: Span {
                start: item.start,
                end: item.end,
            },
            write: item.id.kind == AP_WRITE,
            ap: word(AP).map(|v| v as u8),
            reg: word(AP_REG).map(|v| v as u32),
            value,
            class: match item.field(AP_CLASS).map(|f| &f.value) {
                Some(&Value::Name(n)) => Some(n),
                _ => None,
            },
            parity_failed: matches!(
                item.field(AP_VALUE).map(|f| &f.value),
                Some(Value::Unknown {
                    reason: PARITY_FAILED,
                    ..
                })
            ),
        }
    }

    /// The access's data, or why it is unknown.
    fn data(&self) -> Result<(u32, Span), Reason> {
        match self.value {
            Some(v) => Ok(v),
            None if self.parity_failed => Err(MEM_PARITY),
            // A read closed incomplete: made, but its result never came back.
            None => Err(UNREAD),
        }
    }
}

/// The bytes one DRW or banked data word moved, lowest address first: `n` bytes from address
/// `from`, each from the byte lane its address gives (table C2-3, C2.2.7).
fn lanes(word: u32, from: u32, n: u32) -> Value {
    let bytes = std::array::from_fn::<u8, 4, _>(|k| {
        (word >> (8 * (from.wrapping_add(k as u32) & 3))) as u8
    });
    Value::Bits {
        bytes: bytes[..n.min(4) as usize].into(),
        bits: 8 * n,
    }
}

fn unknown_value(reason: Reason, needs: Option<Need>) -> Value {
    Value::Unknown { reason, needs }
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
    /// The register the next word goes through: DRW, or the pair's second banked data register.
    next: u32,
    /// Each word and its span, or why it is unknown.
    words: Vec<Result<(u32, Span), Reason>>,
    #[serde(with = "state::small")]
    need: usize,
    /// TAR at the first word, for a DRW access; a banked data access leaves TAR as it is.
    tar: Option<Tar>,
    csw: Csw,
}

/// MEM-AP over completed AP accesses. An access to an AP ADIv5 knows is of another class is
/// skipped. An access completed later starts no earlier than ADIv5's settlement frontier, so that
/// is its start frontier.
#[derive(Clone, Debug)]
pub struct Mem {
    csw: HashMap<u8, Csw>,
    tar: HashMap<u8, Tar>,
    /// Why an AP's TAR is not in `tar`: nothing decoded yet, or a recording gap.
    no_tar: Reason,
    wide: HashMap<u8, Wide>,
    context: Option<Id>,
    up: Option<Tick>,
}

impl Default for Mem {
    fn default() -> Self {
        Self {
            csw: HashMap::default(),
            tar: HashMap::default(),
            no_tar: NO_TAR,
            wide: HashMap::default(),
            context: None,
            up: None,
        }
    }
}

impl Mem {
    pub fn factory() -> Factory {
        Box::new(|_, _| Box::new(Self::default()))
    }

    fn finish(&mut self, end: Tick, out: &mut Out) {
        for (_, w) in self.wide.drain() {
            out.close_with(
                w.id,
                end,
                Status::Incomplete(MEM_ENDS),
                Some(Cut::RecordingEnd),
            );
        }
        if let Some(ctx) = self.context.take() {
            out.close_with(ctx, end, Status::Complete, Some(Cut::RecordingEnd));
        }
    }

    /// Input lost from `from`: every AP's TAR and CSW are unknown after it.
    fn gap(&mut self, from: Tick, out: &mut Out) {
        for (_, w) in self.wide.drain() {
            out.close_with(w.id, from, Status::Incomplete(MEM_GAP_CUT), Some(Cut::Gap));
        }
        if let Some(ctx) = self.context.take() {
            out.close_with(ctx, from, Status::Incomplete(MEM_GAP_CUT), Some(Cut::Gap));
        }
        self.csw.clear();
        self.tar.clear();
        self.no_tar = LOST_TAR;
    }

    fn consume(&mut self, a: &Access, out: &mut Out) {
        let (Some(ap), Some(reg)) = (a.ap, a.reg) else {
            if self.context.is_none() {
                let id = Id::new(MEM_CONTEXT, a.id.anchor);
                out.open(id, None, a.span.start);
                let why = Value::Unknown {
                    reason: AP_UNKNOWN,
                    needs: Some(MEM_NEEDS_SELECT),
                };
                out.set(id, ACCESS, why);
                self.context = Some(id);
            }
            return;
        };
        if let Some(ctx) = self.context.take() {
            out.close(ctx, a.span.start, Status::Complete);
        }
        // A write whose data fails parity is dropped, and WDATAERR set (B4.2.8.3).
        if a.class.is_some_and(|c| c != MEM_AP) || a.write && a.value.is_none() {
            return;
        }
        if let Some(w) = self.wide.remove(&ap) {
            if reg == w.next && a.write == w.write {
                return self.word(ap, w, a, out);
            }
            let cause = if reg == 0x00 { CSW_ENDS } else { INTERRUPTED };
            out.close(w.id, a.span.start, Status::Incomplete(cause));
            if cause == INTERRUPTED {
                // The access that interrupts it, and TAR after it, are unpredictable.
                let at = (Err(UNPREDICTABLE), Ref::Upstream(a.id));
                self.tar.insert(ap, at);
                return;
            }
            if w.next == 0x0C
                && matches!(w.tar, Some((Ok(_), _)))
                && increment(w.csw.value, w.csw.read) != Ok(0)
            {
                self.tar.insert(ap, (Err(WIDE_CUT), Ref::Own(w.id)));
            }
        }
        match reg {
            0x00 => {
                if let Some((v, _)) = a.value {
                    let csw = Csw {
                        value: v,
                        from: a.id,
                        read: !a.write,
                    };
                    self.csw.insert(ap, csw);
                }
            }
            0x04 => {
                if let Some((v, _)) = a.value {
                    self.tar.insert(ap, (Ok(v), Ref::Upstream(a.id)));
                }
            }
            0x0C | 0x10..=0x1C => self.memory(ap, reg, a, out),
            _ => {}
        }
    }

    /// The address a DRW or banked data access to `reg` reaches with TAR at `tar`. A doubleword
    /// starts at its pair's first register's (table C2-11).
    fn address(&self, reg: u32, tar: Option<&Tar>) -> Result<u32, Reason> {
        let t = match tar {
            Some((t, _)) => *t,
            None => Err(self.no_tar),
        }?;
        Ok(match reg {
            0x0C => t,
            _ => (t & !0xF) + (reg - 0x10),
        })
    }

    /// A DRW or banked data access: a memory access, or the first word of a wide one.
    fn memory(&mut self, ap: u8, reg: u32, a: &Access, out: &mut Out) {
        let drw = reg == 0x0C;
        let csw = self.csw.get(&ap).copied();
        let tar = self.tar.get(&ap).copied();
        let size = csw.map(|c| c.value & 7);
        let packed = csw.is_some_and(|c| c.value >> 4 & 3 == 0b10);
        let wide = match size {
            Some(s @ 3..=5) if drw && !packed => Some(1 << (s - 2)),
            Some(3) if !drw && reg & 4 == 0 => Some(2),
            _ => None,
        };
        let address = self.address(reg, tar.as_ref());
        let id = Id::new(if a.write { MEM_WRITE } else { MEM_READ }, a.id.anchor);
        out.open(id, None, a.span.start);
        out.set(
            id,
            ADDRESS,
            address.map_or_else(
                |why| unknown_value(why, Some(NEEDS_TAR)),
                |t| word(t.into(), 32),
            ),
        );
        if let Some(n) = address.ok().and_then(scs_name) {
            out.set(id, MEM_NAME, Value::Name(n));
        }
        out.link(id, ACCESS_LINK, Ref::Upstream(a.id));
        if let Some((_, src)) = &tar {
            out.link(id, ADDRESS_FROM, *src);
        }
        if drw && let Some(c) = &csw {
            out.link(id, INCREMENT_FROM, Ref::Upstream(c.from));
        }
        if let (Some(need), Some(c)) = (wide, csw) {
            let w = Wide {
                id,
                write: a.write,
                next: reg,
                words: Vec::with_capacity(need),
                need,
                tar: drw.then_some(tar).flatten(),
                csw: c,
            };
            return self.word(ap, w, a, out);
        }
        let value = match (size, a.data()) {
            (_, Err(why)) => unknown_value(why, None),
            (None, _) => unknown_value(NO_CSW, Some(NEEDS_CSW)),
            (Some(6 | 7), _) => unknown_value(CSW_RESERVED, None),
            (Some(3..=5), _) if drw => unknown_value(PACKED_WIDE, None),
            (Some(3), _) => unknown_value(BD_ORDER, None),
            (Some(s), _) if !drw && s != 2 => unknown_value(BD_SIZE, None),
            (Some(s), Ok((v, _))) => {
                let (each, n) = (1 << s, if packed { 4 } else { 1 << s });
                match address {
                    Ok(t) if t % each != 0 => unknown_value(UNALIGNED, None),
                    // A packed access whose later bytes are past a 1 KiB boundary.
                    Ok(t) if (t ^ t.wrapping_add(n - 1)) & !0x3FF != 0 => {
                        unknown_value(PAST_1K, None)
                    }
                    Ok(t) => lanes(v, t, n),
                    // TAR unknown: a word's bytes in lane order, as an aligned access holds them.
                    Err(_) if s == 2 => lanes(v, 0, 4),
                    Err(why) => unknown_value(why, Some(NEEDS_TAR)),
                }
            }
        };
        match a.value {
            Some((_, span)) => out.part(id, MEM_VALUE, value, span, None),
            None => out.set(id, MEM_VALUE, value),
        }
        out.close_with(id, a.span.end, Status::Complete, a.cut);
        if drw {
            self.moved(ap, tar, csw, id);
        }
    }

    /// TAR after a DRW access, or after a wide one's last word.
    fn moved(&mut self, ap: u8, tar: Option<Tar>, csw: Option<Csw>, id: Id) {
        let next = match (tar.map(|t| t.0), csw) {
            (Some(Ok(t)), Some(csw)) => increment(csw.value, csw.read).and_then(|step| {
                let n = t.wrapping_add(step);
                if (n ^ t) & !0x3FF != 0 {
                    Err(PAST_1K)
                } else {
                    Ok(n)
                }
            }),
            (Some(Ok(_)), None) => Err(NO_CSW),
            (Some(Err(e)), _) => Err(e),
            (None, _) => return,
        };
        self.tar.insert(ap, (next, Ref::Own(id)));
    }

    /// One word of the wide access `w`; its last closes it.
    fn word(&mut self, ap: u8, mut w: Wide, a: &Access, out: &mut Out) {
        if !w.words.is_empty() {
            out.link(w.id, ACCESS_LINK, Ref::Upstream(a.id));
        }
        w.words.push(a.data());
        if w.words.len() < w.need {
            if w.next != 0x0C {
                w.next += 4;
            }
            self.wide.insert(ap, w);
            return;
        }
        let words: Result<Vec<_>, _> = w.words.iter().copied().collect();
        match words {
            Ok(words) => {
                let span = Span {
                    start: words[0].1.start,
                    end: words[words.len() - 1].1.end,
                };
                let bytes = words.iter().flat_map(|(x, _)| x.to_le_bytes()).collect();
                let bits = 32 * w.need as u32;
                out.part(w.id, MEM_VALUE, Value::Bits { bytes, bits }, span, None);
            }
            Err(why) => out.set(w.id, MEM_VALUE, unknown_value(why, None)),
        }
        out.close_with(w.id, a.span.end, Status::Complete, a.cut);
        if let Some(tar) = w.tar {
            self.moved(ap, Some(tar), Some(w.csw), w.id);
        }
    }
}

impl Decoder for Mem {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
        while let Some(d) = ex.receive() {
            match d {
                Delivery::Item { item, .. } => self.consume(&Access::of(&item), &mut ex.out),
                Delivery::Frontier { settled, .. } => self.up = Some(settled),
                Delivery::End { end, .. } => {
                    self.finish(end, &mut ex.out);
                    ex.finish(end);
                    return Pause::Finished;
                }
                Delivery::Lost { span, .. } => {
                    self.gap(span.start, &mut ex.out);
                    ex.lost(span.start, span.end);
                }
                _ => {}
            }
        }
        if let Some(up) = self.up {
            // A wide access's value is set at its last word and spans back to its first.
            let held = (self.wide.values())
                .filter_map(|w| Some(w.words.first()?.ok()?.1.start))
                .min();
            ex.frontier(held.map_or(up, |h| h.min(up)));
        }
        Pause::Input
    }

    fn save(&self) -> Option<Box<dyn Decoder>> {
        Some(Box::new(self.clone()))
    }

    fn heap_bytes(&self) -> usize {
        crate::held::<(u8, Csw)>(self.csw.capacity())
            + crate::held::<(u8, Tar)>(self.tar.capacity())
            + crate::held::<(u8, Wide)>(self.wide.capacity())
            + (self.wide.values())
                .map(|w| w.words.capacity() * size_of::<Result<(u32, Span), Reason>>())
                .sum::<usize>()
    }

    fn write_state(&self, out: &mut Vec<u8>) -> bool {
        fn sorted<V: Clone>(m: &HashMap<u8, V>) -> Vec<(u8, V)> {
            let mut v: Vec<(u8, V)> = m.iter().map(|(k, v)| (*k, v.clone())).collect();
            v.sort_unstable_by_key(|(k, _)| *k);
            v
        }
        let s = MemState {
            csw: sorted(&self.csw),
            tar: sorted(&self.tar),
            no_tar: self.no_tar,
            wide: sorted(&self.wide),
            context: self.context,
            up: self.up,
        };
        state::write(&s, out)
    }
}

/// The most words a wide access takes.
const WIDE_AT_MOST: usize = 8;

/// MEM-AP's state as it writes it, each AP's CSW, TAR and wide access in order of the AP.
#[derive(Serialize, Deserialize)]
struct MemState {
    csw: Vec<(u8, Csw)>,
    tar: Vec<(u8, Tar)>,
    no_tar: Reason,
    wide: Vec<(u8, Wide)>,
    context: Option<Id>,
    up: Option<Tick>,
}

impl Mem {
    /// Makes runs of MEM-AP from their state's bytes.
    pub fn restorer() -> Restorer {
        Box::new(|_, bytes| Ok(Box::new(Self::restore(bytes)?) as Box<dyn Decoder>))
    }

    fn restore(bytes: &[u8]) -> Result<Self, StateError> {
        let s: MemState = state::read(bytes)?;
        let ordered = |keys: &mut dyn Iterator<Item = u8>| {
            let keys: Vec<u8> = keys.collect();
            keys.windows(2).all(|w| w[0] < w[1])
        };
        state::check(ordered(&mut s.csw.iter().map(|x| x.0)), "CSWs out of order")?;
        state::check(ordered(&mut s.tar.iter().map(|x| x.0)), "TARs out of order")?;
        state::check(
            ordered(&mut s.wide.iter().map(|x| x.0)),
            "wide accesses out of order",
        )?;
        let ref_tick = |r: &Ref| match r {
            Ref::Own(id) | Ref::Upstream(id) => id.anchor,
            _ => 0,
        };
        let mut ticks: Vec<Tick> = s.up.into_iter().collect();
        ticks.extend(s.context.map(|id| id.anchor));
        ticks.extend(s.csw.iter().map(|(_, c)| c.from.anchor));
        ticks.extend(s.tar.iter().map(|(_, (_, r))| ref_tick(r)));
        for (_, w) in &s.wide {
            state::check(
                (1..=WIDE_AT_MOST).contains(&w.need) && w.words.len() < w.need,
                "a wide access past the words it takes",
            )?;
            // Its next word's register moves on by 4 from a banked data register.
            state::check(
                matches!(w.next, 0x0C | 0x10 | 0x14 | 0x18 | 0x1C),
                "a wide access's next register is neither DRW nor a banked data register",
            )?;
            ticks.extend([w.id.anchor, w.csw.from.anchor]);
            ticks.extend(w.tar.iter().map(|(_, r)| ref_tick(r)));
            ticks.extend(
                w.words
                    .iter()
                    .flatten()
                    .flat_map(|(_, sp)| state::span_ticks(sp)),
            );
        }
        state::ticks(ticks)?;
        Ok(Self {
            csw: s.csw.into_iter().collect(),
            tar: s.tar.into_iter().collect(),
            no_tar: s.no_tar,
            wide: s.wide.into_iter().collect(),
            context: s.context,
            up: s.up,
        })
    }
}
