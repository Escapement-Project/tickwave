//! SWD in `crates/decoders/src/swd.rs`, which takes turns, as a decoder that is given its edges: it
//! looks 160 rises ahead, and holds them in its state. The protocol and the schema are that file's,
//! whose words on them hold here too.

use escapement_tickwave_decode::contract::{Cut, Edge, EdgeDecoder, Element, Item, Out, Val, Why};
use escapement_tickwave_decode::{
    Bound, Definition, FieldId, Id, KindId, LinkId, Ref, SeqId, Span, Status, Tick, TickLength,
};
use escapement_tickwave_decoders::swd::{
    A, ACK, ACK_BITS, ACK_CHECK, ACK_PART, ACKNOWLEDGE, AP, BAD_ACK, CLOCK, DATA, DATA_BITS,
    DATA_PART, DIR, DP, ERROR_A, ERROR_ACK, ERROR_DIR, ERROR_PORT, FAULT, FIRST, IDLE, IN_RUN,
    LASTED, NEITHER, NO_ACK, NOT_RETRIED, ORUNDETECT, PARITY, PARITY_BAD, PARITY_BITS, PARITY_OK,
    PARITY_WRONG, PORT, PROBE, READ, REQUEST, REQUEST_BITS, REQUEST_PART, RETRY, RETRY_OF, RUN,
    RUN_ENDS, RUN_GAP, SWCLK, SWDIO, TARGET, THEN, TRANSFER, TRN, TRN2, TURNAROUND,
    TURNAROUND_PART, UNDRIVEN, UNSEEN, WAIT, WAIT_RUN, WAITS, WRITE, definition,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Rises held past a candidate before it is framed, and the most held.
const LOOKAHEAD: usize = 160;
const HELD: usize = LOOKAHEAD + 52;

/// A clock's rise: the bit it samples, and what the lines did before the next.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Rise {
    at: Tick,
    level: bool,
    /// Where SWCLK next fell, and where SWDIO first changed.
    fall: Option<Tick>,
    change: Option<Tick>,
    /// The high bits in a row it ends, and those before it.
    run: u8,
    prior_run: u8,
    /// Whether it is part of a masked sequence.
    masked: bool,
}

const NO_RISE: Rise = Rise {
    at: 0,
    level: false,
    fall: None,
    change: None,
    run: 0,
    prior_run: 0,
    masked: false,
};

/// The rises of the longest transfer, at a turnaround of 4 cycles.
const RISES_AT_MOST: usize = 52;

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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Link {
    /// The rises no transfer has taken, and the one before them.
    rises: VecDeque<Rise>,
    before: Option<Tick>,
    /// Where the rises start being continuous: the run's start or a gap's end.
    floor: Tick,
    /// The last 128 bits, the newest in the top bit; the high bits in a row; and how many bits to
    /// come are masked.
    recent: u128,
    high: u8,
    after: u8,
    /// The DP's link state, as its own writes left it.
    turnaround: u8,
    orundetect: bool,
    bank: Option<u8>,
    run: Option<Run>,
    /// Whether a transfer was framed since the start or the last gap.
    framed: bool,
}

/// Masked sequences: the bits, their length, how many bits before and after they mask, and whether
/// they follow a line reset.
const MASKED: [(u128, usize, usize, u8, bool); 4] = [
    (0x19BC0EA2E3DDAFE986852D956209F392, 128, 8, 12, false),
    (0x33BBBBBA, 31, 5, 0, false),
    (0xE3BC, 16, 0, 0, true),
    (0xE79E, 16, 0, 0, true),
];

/// A transfer as framed: its rises are the first of those held.
struct Transfer {
    ap: bool,
    read: bool,
    address: u8,
    ack: u8,
    word: Option<u32>,
    parity: Option<bool>,
    turnaround: usize,
    data_phase: bool,
}

fn rises(data_phase: bool, turnaround: usize) -> usize {
    2 * turnaround + if data_phase { 44 } else { 11 }
}

pub struct Swd {
    turnaround: u8,
    orundetect: bool,
    tick: Option<TickLength>,
}

impl Link {
    fn push(&mut self, at: Tick, level: bool) {
        let prior_run = self.high;
        self.high = if level {
            self.high.saturating_add(1)
        } else {
            0
        };
        let masked = self.after > 0;
        self.after = self.after.saturating_sub(1);
        self.rises.push_back(Rise {
            at,
            level,
            fall: None,
            change: None,
            run: self.high,
            prior_run,
            masked,
        });
        self.recent = self.recent >> 1 | u128::from(level) << 127;
        let n = self.rises.len();
        for &(pattern, len, before, after, reset) in &MASKED {
            if n < len || reset && self.rises[n - len].prior_run < 50 {
                continue;
            }
            if self.recent >> (128 - len) == pattern {
                let from = (n - len).saturating_sub(before);
                self.rises.range_mut(from..n).for_each(|b| b.masked = true);
                self.after = self.after.max(after);
            }
        }
    }

    /// Lets the first rise go: it begins no request. One of a line reset's ones sets the turnaround
    /// back to a cycle.
    fn pass(&mut self) {
        if let Some(b) = self.rises.pop_front() {
            self.before = Some(b.at);
            if b.run >= 50 {
                self.turnaround = 1;
            }
        }
    }

    /// The first transfer among the rises held, once enough are held to be sure of it, or where
    /// the input ends. `partial` takes where a request cut part-way may have started.
    fn next(&mut self, ends: bool, partial: &mut Option<Tick>) -> Option<Transfer> {
        loop {
            if !ends && self.rises.len() < HELD {
                return None;
            }
            let trn = usize::from(self.turnaround);
            let (ack_at, header) = (8 + trn, 11 + trn);
            let b = &self.rises;
            if b.len() < header {
                while let Some(first) = self.rises.front() {
                    let b = &self.rises;
                    if first.level
                        && b.iter().take(8).all(|x| x.run < 50)
                        && !b.iter().any(|x| x.masked)
                        && (b.len() < 6
                            || (b[1].level ^ b[2].level ^ b[3].level ^ b[4].level) == b[5].level)
                        && b.get(6).is_none_or(|x| !x.level)
                        && b.get(7).is_none_or(|x| x.level)
                    {
                        partial.get_or_insert(self.partial_start());
                        break;
                    }
                    let b = self.rises.pop_front();
                    self.before = b.map(|b| b.at);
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
            if b.len() < rises(data_phase, trn) {
                if !ends {
                    return None;
                }
                partial.get_or_insert(self.partial_start());
                self.pass();
                continue;
            }
            // A later frame takes any candidate found while resynchronising.
            *partial = None;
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

    /// The DP's link state after OK transfer `t`, a DP write whose data's parity held, wrote it.
    fn follow(&mut self, t: &Transfer) {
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
    /// before it, or where the rises begin.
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
    fn frame(&self, s: &mut Link, ends: bool, out: &mut Out<'_>) -> Option<Tick> {
        let mut partial = None;
        while let Some(t) = s.next(ends, &mut partial) {
            self.emit(s, &t, out);
            let n = rises(t.data_phase, t.turnaround);
            s.before = s.rises.get(n - 1).map(|r| r.at);
            s.rises.drain(..n);
            s.follow(&t);
            if !ends {
                break;
            }
        }
        partial
    }

    /// Emits transfer `t` from the rises it takes. It starts half its first period before its first
    /// rise but never before `start_bound`, and ends half its last period after its last rise.
    fn emit(&self, s: &mut Link, t: &Transfer, out: &mut Out<'_>) {
        let bound = s.start_bound();
        let n = rises(t.data_phase, t.turnaround);
        let mut taken = [NO_RISE; RISES_AT_MOST];
        for (to, r) in taken.iter_mut().zip(s.rises.range(..n)) {
            *to = *r;
        }
        let r = &taken[..n];
        let p = |j: usize| r[j].at;
        let start = (p(0) - (p(1) - p(0)) / 2).max(bound);
        let last = p(n - 1) - p(n - 2);
        let end = (p(n - 1) + last - last / 2).max(p(n - 1) + 1);
        // Bit j is on the line from rise j - 1 to rise j, the first from the transfer's start.
        let from = |j: usize| if j == 0 { start } else { p(j - 1) };
        let span = |start: Tick, end: Tick| Span { start, end };
        let bits_of = |a: usize, b: usize| span(from(a), from(b));
        let bits = |i: &mut Item<'_>, seq: SeqId, a: usize, b: usize| {
            i.elements(
                seq,
                (a..b).map(|j| Element {
                    at: p(j),
                    cell: span(from(j), p(j)),
                    value: r[j].level.into(),
                }),
            );
        };
        let request = (0..8).fold(0u64, |v, j| v | u64::from(r[j].level) << j);
        let id = Id::new(TRANSFER, p(0));
        let port = Val::Name(if t.ap { AP } else { DP });
        let dir = Val::Name(if t.read { READ } else { WRITE });
        let a = Val::Word(t.address.into());
        let request_of = [(ERROR_DIR, dir), (ERROR_PORT, port), (ERROR_A, a)];
        let retry_of = (s.run)
            .filter(|w| u64::from(w.request) == request)
            .map(|w| w.last);
        let run = self.follow_run(
            &mut s.run,
            !s.framed,
            (t.ack, request as u8),
            (id, end),
            &request_of,
            out,
        );
        s.framed = true;

        let mut item = out.anchored(TRANSFER, start, p(0));
        item.set(PORT, port).set(DIR, dir).set(A, a);
        item.driven(REQUEST, Val::Word(request), bits_of(0, 8), PROBE);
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
        let parity = Val::Name(match t.parity {
            Some(true) => PARITY_OK,
            _ => PARITY_BAD,
        });
        let mut idle_from = back;
        match (t.data_phase, t.word) {
            (true, Some(w)) => {
                let (over, driver) = match t.read {
                    true => (bits_of(d, d + 32), TARGET),
                    false => (span(back.min(p(d + 31)), p(d + 31)), PROBE),
                };
                if !t.read {
                    item.driven(TRN2, Val::Phase, turned, NEITHER);
                    idle_from = p(d + 32);
                }
                item.driven(DATA, Val::Word(w.into()), over, driver);
                bits(&mut item, DATA_BITS, d, d + 32);
                item.driven(PARITY, parity, bits_of(d + 32, d + 33), driver);
                bits(&mut item, PARITY_BITS, d + 32, d + 33);
                if t.read {
                    item.driven(TRN2, Val::Phase, turned, NEITHER);
                }
            }
            // A WAIT or FAULT read under ORUNDETECT: 33 cycles nobody drives.
            (true, None) => {
                item.driven(DATA, UNDRIVEN, bits_of(d, d + 33), NEITHER);
                item.driven(TRN2, Val::Phase, turned, NEITHER);
            }
            (false, _) => {
                item.driven(TRN2, Val::Phase, turned, NEITHER);
            }
        }
        if idle_from < end {
            item.driven(IDLE, Val::Phase, span(idle_from, end), PROBE);
        }

        // Its parts and errors, each over the rises it takes.
        let child = |i: &mut Item<'_>,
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
        child(
            &mut item,
            ACK_PART,
            (8, ack_end),
            &[(ACKNOWLEDGE, ack)],
            None,
        );
        if t.data_phase {
            // The longer of the two periods after the acknowledge's last rise.
            let first = p(ack_end + 1) - p(ack_end) > p(ack_end + 2) - p(ack_end + 1);
            let at = ack_end + usize::from(!first);
            let check = if t.read { ACK_CHECK } else { TURNAROUND_PART };
            child(&mut item, check, (at, at + 1), &[], None);
            let clock = changes_mid_word(&r[d..=d + 32]).then_some((CLOCK, Val::Name(0)));
            child(&mut item, DATA_PART, (d, d + 32), clock.as_slice(), None);
        }
        let wrong = match t.ack {
            1 => None,
            2 => Some(WAIT),
            4 => Some(FAULT),
            7 => Some(NO_ACK),
            _ => Some(BAD_ACK),
        };
        let bad = [t.ack & 7];
        let [dir, port, a] = request_of;
        let bad = [dir, port, a, (ERROR_ACK, Val::Bits(&bad, 3))];
        if let Some(kind) = wrong {
            let fields = &bad[..if kind == BAD_ACK { 4 } else { 3 }];
            child(
                &mut item,
                kind,
                (0, ack_end),
                fields,
                run.map(|r| (IN_RUN, r)),
            );
        }
        if t.ack == 1 && t.parity == Some(false) {
            child(&mut item, PARITY_WRONG, (d, d + 32), &request_of, None);
        }
        if let Some(was) = retry_of {
            item.link(RETRY_OF, Ref::Own(was));
        }
        if let Some(run) = run {
            item.link(RUN, Ref::Own(run));
        }
        item.close(end);
    }

    /// Ends or carries on the run of WAITs open before a transfer of acknowledge `ack` to `request`,
    /// and opens one where it is a WAIT that starts one. The run it is in, where it is a WAIT.
    fn follow_run(
        &self,
        open: &mut Option<Run>,
        unseen: bool,
        (ack, request): (u8, u8),
        (id, end): (Id, Tick),
        request_of: &[(FieldId, Val<'_>)],
        out: &mut Out<'_>,
    ) -> Option<Id> {
        let wait = ack == 2;
        if let Some(r) = open {
            if r.request == request && wait {
                r.waits += 1;
                (r.last, r.end) = (id, end);
                return Some(r.id);
            }
            let (then, retry, at) = match (r.request == request, ack) {
                (false, _) => (NOT_RETRIED, None, r.end),
                (_, 1) => (0, Some(id), id.anchor),
                (_, 4) => (1, Some(id), id.anchor),
                (_, 7) => (2, Some(id), id.anchor),
                _ => (3, Some(id), id.anchor),
            };
            let mut item = out.again(r.id);
            waits(&mut item, r);
            match r.unseen {
                true => item.set(LASTED, UNSEEN),
                false => item.set(LASTED, &*super::uart::lasted(at - r.id.anchor, self.tick)),
            };
            item.set(THEN, Val::Name(then));
            if let Some(retry) = retry {
                item.link(RETRY, Ref::Own(retry));
            }
            item.close(at);
            *open = None;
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
        *open = Some(Run {
            id: run,
            last: id,
            end,
            request,
            waits: 1,
            unseen,
        });
        Some(run)
    }
}

fn waits(item: &mut Item<'_>, r: &Run) {
    match r.unseen {
        true => item.set(WAITS, UNSEEN),
        false => item.set(WAITS, Val::Word(r.waits)),
    };
}

/// Where the probe has the line back after the target's last bit, sampled at rise `last`: at
/// SWDIO's first change after it, where that comes before SWCLK falls after rise `next`, the one
/// that ends the turnaround; else at `next`. Only the probe can make that change.
fn take_back(r: &[Rise], last: usize, next: usize) -> Tick {
    let moved = r[last..=next].iter().find_map(|r| r.change);
    match (moved, r[next].fall) {
        (Some(m), Some(f)) if m < f => m,
        (Some(m), None) => m,
        _ => r[next].at,
    }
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
    let kept = || {
        q.iter()
            .filter(|&&p| 2 * p >= 2 * q1 - 3 * iqr && 2 * p <= 2 * q3 + 3 * iqr)
    };
    match (kept().min(), kept().max()) {
        (Some(&lo), Some(&hi)) => 2 * hi > 3 * lo,
        _ => false,
    }
}

impl EdgeDecoder for Swd {
    type State = Link;

    fn definition() -> Definition {
        (*definition()).clone()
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
            floor: from.unwrap_or(0),
            recent: 0,
            high: 0,
            after: 0,
            turnaround: self.turnaround,
            orundetect: self.orundetect,
            bank: None,
            run: None,
            framed: false,
        }
    }

    #[inline]
    fn edge(&self, s: &mut Link, e: &Edge, out: &mut Out<'_>) {
        if e.rose(SWCLK) {
            s.push(e.at, e.before(SWDIO));
            self.frame(s, false, out);
        }
        // A change of SWDIO at the rise's own tick counts after it.
        if let Some(r) = s.rises.back_mut() {
            if e.fell(SWCLK) {
                r.fall.get_or_insert(e.at);
            }
            if e.changed(SWDIO) {
                r.change.get_or_insert(e.at);
            }
        }
    }

    fn begin(&self, s: &mut Link, at: Tick, _: &mut Out<'_>) {
        s.floor = at;
    }

    fn cut(&self, s: &mut Link, cut: Cut, out: &mut Out<'_>) -> Option<Tick> {
        // A transfer the input ends just after is whole: the lookahead holds it.
        let partial = self.frame(s, true, out);
        if let Some(r) = s.run.take() {
            let mut item = out.again(r.id);
            waits(&mut item, &r);
            let cause = match cut.why {
                Why::Gap => RUN_GAP,
                _ => RUN_ENDS,
            };
            item.cut(r.end, Status::Incomplete(cause), cut.why);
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
        match (1..=4).contains(&s.turnaround) {
            true => Ok(()),
            false => Err("a turnaround outside 1 to 4"),
        }
    }
}
