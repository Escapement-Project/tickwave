//! SWD sessions, stacked on SWD's transfers: the runs of transfers between pauses longer than the
//! `pause` setting, each with its transfers by acknowledge, its clocks, and its groups.
//!
//! A session's clocks, its values for a script, are each the median over its OK transfers of
//! each one's mean period across a phase, in MHz to a tenth: `request` over the request's rises 0
//! to 7, `read_data` over a read's and `write_data` over a write's rises 13 to 44. Those are a
//! read's data bits 1 to 31 and its parity, and a write's data bits 0 to 31, so the period where
//! the probe checks the acknowledge, or sets up the parity, is left out.
//!
//! An OK transfer's typical data period is the median of those 31 periods. Its group in the session
//! is its kind and that period; an item of its own links it to the transfer, its group and its
//! session. A data period at least the `stretch` setting past the group's typical is a stretch.
//! Each WAIT, FAULT, missing or invalid acknowledge and wrong data parity has an item numbering it
//! among the session's of its kind. A label gives a group's or a session's count once the group or
//! session has closed.

use crate::{state, swd};
use escapement_tickwave_decode::{
    Cause, Cut, Decoder, Definition, Delivery, Exchange, Factory, Field, FieldId, FieldType, Id,
    Item, KindDecl, KindId, Label, LinkDecl, LinkId, LinkTo, Measure, Mode, Notation, Observation,
    Op, Out, Pause, Ref, Restorer, Schema, SettingDecl, SettingId, StateError, Status, Tick,
    TickLength, Time, UpstreamDecl, Value, field, name,
};
use foldhash::HashMap;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const SESSION: KindId = KindId(0);
pub const GROUP: KindId = KindId(1);
pub const TRANSFER: KindId = KindId(2);
pub const STRETCH: KindId = KindId(3);
pub const WAIT: KindId = KindId(4);
pub const FAULT: KindId = KindId(5);
pub const NO_ACK: KindId = KindId(6);
pub const BAD_ACK: KindId = KindId(7);
pub const PARITY: KindId = KindId(8);

/// `SESSION`'s fields: its counts, its acknowledges, its clocks, and how many of each error.
pub const TRANSFERS: FieldId = FieldId(0);
pub const ACKS: FieldId = FieldId(1);
pub const REQUEST: FieldId = FieldId(2);
pub const READ_DATA: FieldId = FieldId(3);
pub const WRITE_DATA: FieldId = FieldId(4);
pub const WAITS: FieldId = FieldId(5);
pub const FAULTS: FieldId = FieldId(6);
pub const NO_ACKS: FieldId = FieldId(7);
pub const BAD_ACKS: FieldId = FieldId(8);
pub const PARITIES: FieldId = FieldId(9);
/// `GROUP`'s fields.
pub const COUNT: FieldId = FieldId(0);
pub const KIND: FieldId = FieldId(1);
pub const TYPICAL: FieldId = FieldId(2);
pub const STRETCHED: FieldId = FieldId(3);
/// The verb its count takes in a stretch's label: "have", or "has" for a group of one.
pub const VERB: FieldId = FieldId(4);
/// `TRANSFER`'s and an error's field: the SWD item's label.
pub const TEXT: FieldId = FieldId(0);
/// An error's field: its number among the session's of its kind.
pub const NTH: FieldId = FieldId(1);
/// `STRETCH`'s fields.
pub const DATA: FieldId = FieldId(0);
pub const PERIOD: FieldId = FieldId(1);

/// `TRANSFER`'s and `STRETCH`'s links; an error's first is to SWD's error, its second to its
/// session.
pub const OF: LinkId = LinkId(0);
pub const IN_GROUP: LinkId = LinkId(1);
pub const IN_SESSION: LinkId = LinkId(2);
pub const ERROR_SESSION: LinkId = LinkId(1);

pub const GAP_CUT: Cause = Cause(0);

pub const PAUSE: SettingId = SettingId(0);
pub const STRETCH_BY: SettingId = SettingId(1);

/// The most groups a session holds: a transfer past them joins none.
const GROUPS_AT_MOST: usize = 256;
/// The most different phase lengths a session counts for each clock: past them, a length it has
/// not seen counts as the nearest it has.
const SPANS_AT_MOST: usize = 1 << 16;
/// The longest text an SWD label or a list of acknowledges takes.
const TEXT_MAX: usize = 96;

/// The error kinds, SWD's and this analysis's, and the session's field counting them.
const ERRORS: [(KindId, KindId, FieldId); 5] = [
    (swd::WAIT, WAIT, WAITS),
    (swd::FAULT, FAULT, FAULTS),
    (swd::NO_ACK, NO_ACK, NO_ACKS),
    (swd::BAD_ACK, BAD_ACK, BAD_ACKS),
    (swd::PARITY_WRONG, PARITY, PARITIES),
];

pub fn schema() -> Schema {
    let grouped = |n| field(n, FieldType::Word { bits: 64 }).in_notation(Notation::Grouped);
    let text = |n, max| field(n, FieldType::Text { max });
    let session_head = || {
        Label::default()
            .field(TRANSFERS)
            .text(" transfers, ")
            .field(ACKS)
    };
    // An acknowledge's error goes beside the transfers, since its transfer is never an OK one;
    // a data parity error beside the stretches in its data.
    let error = |kind: &'static str, upstream: &'static str, count: FieldId, row: usize| {
        KindDecl::new(kind)
            .with_row(row)
            .with_parents(["session"])
            .with_fields(vec![text("swd", TEXT_MAX), grouped("n")])
            .with_links(vec![
                LinkDecl::new("error", vec![LinkTo::Upstream(name(upstream))]),
                LinkDecl::new("session", vec![LinkTo::Own(name("session"))]),
            ])
            .with_labels(vec![
                (Label::default().field(TEXT).text(" ("))
                    .field(NTH)
                    .text(" of ")
                    .linked(ERROR_SESSION, count)
                    .text(")"),
                Label::default().field(TEXT),
            ])
    };
    let links = || {
        vec![
            LinkDecl::new("transfer", vec![LinkTo::Upstream(name("transfer"))]),
            LinkDecl::new("group", vec![LinkTo::Own(name("group"))]),
            LinkDecl::new("session", vec![LinkTo::Own(name("session"))]),
        ]
    };
    Schema::new(vec![
        KindDecl::new("session")
            .as_summary()
            .with_fields(vec![
                grouped("transfers"),
                text("acks", TEXT_MAX),
                text("request", 16),
                text("read_data", 16),
                text("write_data", 16),
                grouped("waits"),
                grouped("faults"),
                grouped("no_acks"),
                grouped("bad_acks"),
                grouped("parities"),
            ])
            .with_labels(vec![
                session_head()
                    .text("; read data ")
                    .field(READ_DATA)
                    .text(", write data ")
                    .field(WRITE_DATA),
                session_head().text("; read data ").field(READ_DATA),
                session_head().text("; write data ").field(WRITE_DATA),
                session_head(),
            ]),
        // A session's groups run side by side.
        KindDecl::new("group")
            .as_summary()
            .with_row(1)
            .with_lanes(3)
            .with_parents(["session"])
            .with_fields(vec![
                grouped("count"),
                // A group of one is named in the singular.
                field(
                    "kind",
                    FieldType::Name(vec![
                        name("reads"),
                        name("writes"),
                        name("read"),
                        name("write"),
                    ]),
                ),
                text("typical", 32),
                grouped("stretched"),
                field("verb", FieldType::Name(vec![name("have"), name("has")])),
            ])
            .with_labels(vec![
                (Label::default().field(COUNT).text(" ").field(KIND))
                    .text(" whose data periods are mostly ")
                    .field(TYPICAL),
                Label::default().text("Group"),
            ]),
        KindDecl::new("transfer")
            .with_row(2)
            .with_parents(["group"])
            .with_fields(vec![text("swd", TEXT_MAX)])
            .with_links(links())
            .with_labels(vec![
                (Label::default().field(TEXT).text(" (one of "))
                    .linked(IN_GROUP, COUNT)
                    .text(" whose data periods are mostly ")
                    .linked(IN_GROUP, TYPICAL)
                    .text(")"),
                Label::default().field(TEXT),
            ])
            .with_measure(Measure::Rate, "SWCLK"),
        // Two stretches in a row share the rise between them, and a data parity error spans
        // both.
        KindDecl::new("stretch")
            .with_row(3)
            .with_lanes(3)
            .with_parents(["transfer"])
            .with_fields(vec![
                field(
                    "data",
                    FieldType::Name(vec![name("read-data"), name("write-data")]),
                ),
                text("period", 32),
            ])
            .with_links(links())
            .with_labels(vec![
                (Label::default().text("A ").field(DATA).text(" period of "))
                    .field(PERIOD)
                    .text(" among mostly ")
                    .linked(IN_GROUP, TYPICAL)
                    .text(" ones; ")
                    .linked(IN_GROUP, STRETCHED)
                    .text(" of ")
                    .linked(IN_GROUP, COUNT)
                    .text(" ")
                    .linked(IN_GROUP, KIND)
                    .text(" ")
                    .linked(IN_GROUP, VERB)
                    .text(" one"),
                (Label::default().text("A ").field(DATA).text(" period of ")).field(PERIOD),
            ])
            .with_measure(Measure::Period, "SWCLK"),
        error("wait", "wait", WAITS, 2),
        error("fault", "fault", FAULTS, 2),
        error("no-ack", "no-ack", NO_ACKS, 2),
        error("bad-ack", "bad-ack", BAD_ACKS, 2),
        error("parity", "parity", PARITIES, 3),
    ])
    .with_causes(["a recording gap interrupts it"])
    .with_rows(["sessions", "groups", "transfers", "data"])
    // A session and its groups, and a transfer with its stretch.
    .with_open_at_most(GROUPS_AT_MOST + 3)
}

pub fn definition() -> Arc<Definition> {
    Arc::new(
        Definition::new("swd-sessions", 1, schema())
            .with_versions(2, 1)
            .with_inputs([UpstreamDecl::new("transfers", Mode::Pieces)
                .from(["swd"])
                .with_kinds(["transfer", "wait", "fault", "no-ack", "bad-ack", "parity"])
                .with_sequences(["request", "data", "parity"])
                .about("SWD's transfers, with their bits, and their errors.")])
            .with_settings(vec![
                SettingDecl::time("pause", Time::ms(20))
                    .label("Pause between sessions")
                    .about("A pause between transfers longer than this ends a session."),
                SettingDecl::time("stretch", Time::ns(4))
                    .label("Data stretch")
                    .about(
                        "How much longer than its group's typical data period a data period runs \
                         to be a stretch.",
                    ),
            ]),
    )
}

/// An SWD item being read: what its label and its clocks need.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Reading {
    parent: Option<Id>,
    start: Tick,
    fields: Vec<Field>,
    request: Vec<Tick>,
    data: Vec<Tick>,
    parity: Option<Tick>,
    /// Its errors, each SWD's kind, id, span and fields.
    errors: Vec<(KindId, Id, Tick, Tick, Vec<Field>)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Group {
    id: Id,
    /// 0 for reads, 1 for writes.
    kind: u16,
    count: u64,
    stretched: u64,
    end: Tick,
}

#[derive(Clone, Debug)]
struct Session {
    id: Id,
    end: Tick,
    transfers: u64,
    /// By SWD's acknowledge names: OK, WAIT, FAULT, no response, invalid.
    acks: [u64; 5],
    errors: [u64; 5],
    /// How many transfers take each length, in ticks, from a phase's first rise to its last: the
    /// request's, a read's data's and a write's.
    request: BTreeMap<Tick, u64>,
    read: BTreeMap<Tick, u64>,
    write: BTreeMap<Tick, u64>,
    /// By kind (0 a read) and typical data period.
    groups: HashMap<(u16, Tick), Group>,
}

#[derive(Clone)]
pub struct Sessions {
    pause: Tick,
    stretch: Tick,
    tick: Option<TickLength>,
    swd: Arc<Schema>,
    reading: HashMap<Id, Reading>,
    session: Option<Session>,
    up: Option<Tick>,
}

impl Sessions {
    pub fn factory() -> Factory {
        Box::new(|b, _| {
            Box::new(Self {
                pause: b.time(PAUSE).unwrap_or(0),
                stretch: b.time(STRETCH_BY).unwrap_or(0).max(1),
                tick: b.tick(),
                swd: Arc::new(swd::schema()),
                reading: HashMap::default(),
                session: None,
                up: None,
            })
        })
    }

    fn piece(&mut self, op: &Op, out: &mut Out) {
        match op {
            Op::Open { id, parent, start } => {
                let r = Reading {
                    parent: *parent,
                    start: *start,
                    ..Reading::default()
                };
                self.reading.insert(*id, r);
            }
            Op::Set {
                id, field, value, ..
            } => {
                if let Some(r) = self.reading.get_mut(id) {
                    r.fields.push(Field::new(*field, value.clone()));
                }
            }
            Op::Extend {
                id, seq, elements, ..
            } => {
                let Some(r) = self.reading.get_mut(id) else {
                    return;
                };
                let mut at = elements.iter().filter_map(|e| match e.at {
                    Observation::Wire(t) => Some(t),
                    _ => None,
                });
                match *seq {
                    swd::REQUEST_BITS => {
                        r.request.reserve(elements.len());
                        r.request.extend(at);
                    }
                    swd::DATA_BITS => {
                        r.data.reserve(elements.len());
                        r.data.extend(at);
                    }
                    swd::PARITY_BITS => r.parity = at.next_back(),
                    _ => {}
                }
            }
            Op::Close {
                id, end, status, ..
            } => {
                let Some(mut r) = self.reading.remove(id) else {
                    return;
                };
                if *status != Status::Complete {
                    return;
                }
                if id.kind == swd::TRANSFER {
                    self.transfer(*id, *end, &mut r, out);
                } else if let Some(p) = r.parent.and_then(|p| self.reading.get_mut(&p)) {
                    p.errors.push((id.kind, *id, r.start, *end, r.fields));
                }
            }
            _ => {}
        }
    }

    /// SWD's label for an item of kind `kind` with `fields`.
    fn swd_text(&self, id: Id, start: Tick, fields: Vec<Field>) -> String {
        let mut item = Item::new(id, start);
        item.fields = fields;
        let mut text = self.swd.heading(&item);
        text.truncate(TEXT_MAX);
        text
    }

    fn transfer(&mut self, id: Id, end: Tick, r: &mut Reading, out: &mut Out) {
        let name_of = |f: FieldId| {
            r.fields
                .iter()
                .rev()
                .find(|x| x.field == f)
                .and_then(|x| match x.value {
                    Value::Name(n) => Some(n),
                    _ => None,
                })
        };
        let (Some(ack), Some(dir)) = (name_of(swd::ACK), name_of(swd::DIR)) else {
            return;
        };
        // A new session where the pause since the last transfer is long enough.
        if self
            .session
            .as_ref()
            .is_some_and(|s| r.start.saturating_sub(s.end) > self.pause)
        {
            self.close(Status::Complete, None, out);
        }
        let s = match &mut self.session {
            Some(s) => s,
            None => {
                let sid = Id::new(SESSION, id.anchor);
                out.open(sid, None, r.start);
                self.session.insert(Session {
                    id: sid,
                    end,
                    transfers: 0,
                    acks: [0; 5],
                    errors: [0; 5],
                    request: BTreeMap::new(),
                    read: BTreeMap::new(),
                    write: BTreeMap::new(),
                    groups: HashMap::default(),
                })
            }
        };
        s.transfers += 1;
        s.end = s.end.max(end);
        if let Some(a) = s.acks.get_mut(usize::from(ack)) {
            *a += 1;
        }
        let sid = s.id;
        // An OK read or write with every bit: its clocks, group and stretches.
        let read = dir == swd::READ;
        let mut points = [0 as Tick; 32];
        let whole = match r.parity {
            Some(p) if read && r.data.len() == 32 => {
                points[..31].copy_from_slice(&r.data[1..]);
                points[31] = p;
                true
            }
            Some(_) if !read && r.data.len() == 32 => {
                points.copy_from_slice(&r.data);
                true
            }
            _ => false,
        };
        if ack == 0 && r.request.len() == 8 && whole {
            let add = |m: &mut BTreeMap<Tick, u64>, t: Tick| {
                let full = m.len() >= SPANS_AT_MOST;
                crate::tally(m, t, 1, full);
            };
            add(&mut s.request, r.request[7] - r.request[0]);
            add(
                if read { &mut s.read } else { &mut s.write },
                points[31] - points[0],
            );
            let mut periods = [0 as Tick; 31];
            for (k, p) in periods.iter_mut().enumerate() {
                *p = points[k + 1] - points[k];
            }
            let mut sorted = periods;
            sorted.sort_unstable();
            let typical = sorted[15];
            let key = (u16::from(!read), typical);
            let fits = s.groups.len() < GROUPS_AT_MOST || s.groups.contains_key(&key);
            if fits {
                let tick = self.tick;
                let g = s.groups.entry(key).or_insert_with(|| {
                    let gid = Id::new(GROUP, id.anchor);
                    out.open(gid, Some(sid), r.start);
                    let typical = Value::Text(crate::clock::duration(typical, tick));
                    out.set(gid, TYPICAL, typical);
                    Group {
                        id: gid,
                        kind: u16::from(!read),
                        count: 0,
                        stretched: 0,
                        end,
                    }
                });
                g.count += 1;
                g.end = g.end.max(end);
                let gid = g.id;
                let mid = Id::new(TRANSFER, id.anchor);
                out.open(mid, Some(gid), r.start);
                let text = self.swd_text(id, r.start, std::mem::take(&mut r.fields));
                out.set(mid, TEXT, Value::Text(text));
                out.link(mid, OF, Ref::Upstream(id));
                out.link(mid, IN_GROUP, Ref::Own(gid));
                out.link(mid, IN_SESSION, Ref::Own(sid));
                let mut stretched = false;
                for (k, &p) in periods.iter().enumerate() {
                    if p < typical.saturating_add(self.stretch) {
                        continue;
                    }
                    stretched = true;
                    let at = points[k];
                    let st = Id::new(STRETCH, at);
                    out.open(st, Some(mid), at);
                    out.set(st, DATA, Value::Name(u16::from(!read)));
                    out.set(
                        st,
                        PERIOD,
                        Value::Text(crate::clock::duration(p, self.tick)),
                    );
                    out.link(st, OF, Ref::Upstream(id));
                    out.link(st, IN_GROUP, Ref::Own(gid));
                    out.link(st, IN_SESSION, Ref::Own(sid));
                    out.close(st, points[k + 1].saturating_add(1), Status::Complete);
                }
                if stretched
                    && let Some(s) = &mut self.session
                    && let Some(g) = s.groups.get_mut(&key)
                {
                    g.stretched += 1;
                }
                out.close(mid, end, Status::Complete);
            }
        }
        // Its errors, each numbered among the session's of its kind.
        for (kind, eid, start, eend, fields) in std::mem::take(&mut r.errors) {
            let Some(e) = ERRORS.iter().position(|(k, ..)| *k == kind) else {
                continue;
            };
            let Some(s) = &mut self.session else {
                break;
            };
            s.errors[e] += 1;
            let n = s.errors[e];
            let mid = Id::new(ERRORS[e].1, eid.anchor);
            out.open(mid, Some(sid), start);
            let text = self.swd_text(eid, start, fields);
            out.set(mid, TEXT, Value::Text(text));
            out.set(mid, NTH, count(n));
            out.link(mid, OF, Ref::Upstream(eid));
            out.link(mid, ERROR_SESSION, Ref::Own(sid));
            out.close(mid, eend, Status::Complete);
        }
    }

    fn cut(&self, at: Tick, boundary: Cut) -> Option<Cut> {
        let s = self.session.as_ref()?;
        (at.saturating_sub(s.end) <= self.pause).then_some(boundary)
    }

    /// Closes the session open and its groups, with their counts and clocks.
    fn close(&mut self, status: Status, cut: Option<Cut>, out: &mut Out) {
        let Some(s) = self.session.take() else {
            return;
        };
        let mut groups: Vec<&Group> = s.groups.values().collect();
        groups.sort_unstable_by_key(|g| g.id);
        for g in groups {
            let one = g.count == 1;
            out.set(g.id, KIND, Value::Name(g.kind + if one { 2 } else { 0 }));
            out.set(g.id, VERB, Value::Name(u16::from(one)));
            out.set(g.id, COUNT, count(g.count));
            out.set(g.id, STRETCHED, count(g.stretched));
            out.close_with(g.id, g.end, status, cut);
        }
        out.set(s.id, TRANSFERS, count(s.transfers));
        let names = [
            "OK",
            "WAIT",
            "FAULT",
            "no acknowledge",
            "invalid acknowledge",
        ];
        let acks = if s.acks[1..].iter().all(|&n| n == 0) {
            "all OK".to_string()
        } else {
            let mut by: Vec<(u64, usize)> = (s.acks.iter().enumerate())
                .filter(|(_, n)| **n > 0)
                .map(|(k, &n)| (n, k))
                .collect();
            by.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            (by.iter())
                .map(|&(n, k)| format!("{} {}", escapement_tickwave_decode::grouped(n), names[k]))
                .collect::<Vec<_>>()
                .join(", ")
        };
        out.set(s.id, ACKS, Value::Text(acks));
        let tick = self.tick;
        for (f, spans, periods) in [
            (REQUEST, &s.request, 7.0),
            (READ_DATA, &s.read, 31.0),
            (WRITE_DATA, &s.write, 31.0),
        ] {
            if let (Some(m), Some(tick)) = (median(spans), tick) {
                out.set(s.id, f, Value::Text(mhz(m / periods, tick)));
            }
        }
        for (e, (_, _, f)) in ERRORS.iter().enumerate() {
            out.set(s.id, *f, count(s.errors[e]));
        }
        out.close_with(s.id, s.end, status, cut);
    }
}

fn count(n: u64) -> Value {
    Value::Word { value: n, bits: 64 }
}

/// The median of the lengths `counts` counts, the mean of the middle two where there are two.
fn median(counts: &BTreeMap<Tick, u64>) -> Option<f64> {
    let n: u64 = counts.values().sum();
    // The `k`th length, from 0, in order.
    let nth = |k: u64| {
        let mut seen = 0;
        counts.iter().find_map(|(&t, &c)| {
            seen += c;
            (seen > k).then_some(t as f64)
        })
    };
    match n {
        0 => None,
        _ if n % 2 == 1 => nth(n / 2),
        _ => Some((nth(n / 2 - 1)? + nth(n / 2)?) / 2.0),
    }
}

/// A period of `ticks` ticks `tick` long as a rate: "37.5 MHz", to a tenth.
fn mhz(ticks: f64, tick: TickLength) -> String {
    let seconds = ticks * tick.num as f64 / tick.den as f64;
    format!("{:.1} MHz", 1e-6 / seconds)
}

impl Decoder for Sessions {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
        while let Some(d) = ex.receive() {
            match d {
                Delivery::Piece { piece, .. } => self.piece(piece.op(), &mut ex.out),
                Delivery::Frontier { start, .. } => self.up = Some(start),
                Delivery::End {
                    end, unfinished, ..
                } => {
                    self.close(
                        Status::Complete,
                        self.cut(unfinished.unwrap_or(end), Cut::RecordingEnd),
                        &mut ex.out,
                    );
                    ex.finish(end);
                    return Pause::Finished;
                }
                Delivery::Lost {
                    span, unfinished, ..
                } => {
                    self.reading.clear();
                    // A pause the input proves before the loss ends the session as a later
                    // transfer would.
                    let cut = self.cut(unfinished.unwrap_or(span.start), Cut::Gap);
                    let status = match cut {
                        Some(_) => Status::Incomplete(GAP_CUT),
                        None => Status::Complete,
                    };
                    self.close(status, cut, &mut ex.out);
                    ex.lost(span.start, span.end);
                }
                _ => {}
            }
            if ex.interrupted() {
                break;
            }
        }
        // Its items start where SWD's transfers being read started, at the earliest.
        if let Some(up) = self.up {
            let reading = self.reading.values().map(|r| r.start).min();
            ex.frontier(reading.map_or(up, |r| r.min(up)));
        }
        if ex.interrupted() && ex.more() {
            Pause::Work
        } else {
            Pause::Input
        }
    }

    fn save(&self) -> Option<Box<dyn Decoder>> {
        Some(Box::new(self.clone()))
    }

    fn heap_bytes(&self) -> usize {
        let s = self.session.as_ref().map_or(0, |s| {
            (s.request.len() + s.read.len() + s.write.len()) * std::mem::size_of::<(Tick, u64)>()
                + s.groups.len() * std::mem::size_of::<((u16, Tick), Group)>()
        });
        let reading = (self.reading.values()).map(|r| {
            let errors = r
                .errors
                .iter()
                .map(|e| crate::held::<Field>(e.4.capacity()));
            crate::held::<Tick>(r.request.capacity() + r.data.capacity())
                + crate::held::<Field>(r.fields.capacity())
                + crate::held::<(KindId, Id, Tick, Tick, Vec<Field>)>(r.errors.capacity())
                + errors.sum::<usize>()
        });
        s + self.reading.len() * std::mem::size_of::<(Id, Reading)>() + reading.sum::<usize>()
    }

    fn write_state(&self, out: &mut Vec<u8>) -> bool {
        let mut reading: Vec<(Id, Reading)> = (self.reading.iter())
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        reading.sort_unstable_by_key(|(k, _)| *k);
        let session = self.session.as_ref().map(|s| {
            let mut groups: Vec<((u16, Tick), Group)> =
                (s.groups.iter()).map(|(k, v)| (*k, v.clone())).collect();
            groups.sort_unstable_by_key(|(k, _)| *k);
            SessionState {
                id: s.id,
                end: s.end,
                transfers: s.transfers,
                acks: s.acks,
                errors: s.errors,
                request: s.request.clone(),
                read: s.read.clone(),
                write: s.write.clone(),
                groups,
            }
        });
        let s = State {
            reading,
            session,
            up: self.up,
        };
        state::write(&s, out)
    }
}

/// The most SWD items sessions reads at once: a transfer and its parts and errors.
const READING_AT_MOST: usize = 64;
/// The most bits of one of a transfer's phases it holds.
const PHASE_AT_MOST: usize = 64;

/// SWD sessions' state as it writes it, its maps in key order. Its settings, the pause and the
/// stretch, and the recording's tick are the binding's.
#[derive(Serialize, Deserialize)]
struct State {
    reading: Vec<(Id, Reading)>,
    session: Option<SessionState>,
    up: Option<Tick>,
}

#[derive(Serialize, Deserialize)]
struct SessionState {
    id: Id,
    end: Tick,
    transfers: u64,
    acks: [u64; 5],
    errors: [u64; 5],
    request: BTreeMap<Tick, u64>,
    read: BTreeMap<Tick, u64>,
    write: BTreeMap<Tick, u64>,
    groups: Vec<((u16, Tick), Group)>,
}

impl Sessions {
    /// Makes runs of SWD sessions from their state's bytes, with the settings as bound.
    pub fn restorer() -> Restorer {
        Box::new(move |b, bytes| {
            let s: State = state::read(bytes)?;
            let mut d = Self::check(s)?;
            d.pause = b.time(PAUSE).unwrap_or(0);
            d.stretch = b.time(STRETCH_BY).unwrap_or(0).max(1);
            d.tick = b.tick();
            Ok(Box::new(d) as Box<dyn Decoder>)
        })
    }

    /// A run holding state `s`, its bounds held; settings at their defaults.
    fn check(s: State) -> Result<Self, StateError> {
        state::check(
            s.reading.len() <= READING_AT_MOST,
            "more items than it reads at once",
        )?;
        state::check(
            s.reading.windows(2).all(|w| w[0].0 < w[1].0),
            "items out of order",
        )?;
        let mut ticks: Vec<Tick> = s.up.into_iter().collect();
        for (id, r) in &s.reading {
            state::check(
                r.request.len() <= PHASE_AT_MOST
                    && r.data.len() <= PHASE_AT_MOST
                    && r.fields.len() <= escapement_tickwave_decode::MAX_FIELDS
                    && r.errors.len() <= READING_AT_MOST,
                "an item past what it holds",
            )?;
            ticks.extend([id.anchor, r.start]);
            ticks.extend(r.parent.map(|p| p.anchor).into_iter().chain(r.parity));
            ticks.extend(r.request.iter().chain(&r.data).copied());
            let fields = r.fields.iter().chain(r.errors.iter().flat_map(|e| &e.4));
            for f in fields {
                state::value(&f.value)?;
                ticks.extend(state::field_ticks(f));
            }
            for (_, id, start, end, _) in &r.errors {
                ticks.extend([id.anchor, *start, *end]);
            }
        }
        let session = match s.session {
            Some(x) => {
                state::check(
                    x.groups.len() <= GROUPS_AT_MOST,
                    "more groups than it holds",
                )?;
                state::check(
                    x.groups.windows(2).all(|w| w[0].0 < w[1].0),
                    "groups out of order",
                )?;
                let spans = [&x.request, &x.read, &x.write];
                state::check(
                    spans.iter().all(|m| m.len() <= SPANS_AT_MOST),
                    "more lengths than it counts",
                )?;
                // The median of each sums its counts.
                for m in spans {
                    state::total(m.values().copied())?;
                }
                ticks.extend([x.id.anchor, x.end]);
                ticks.extend(spans.iter().flat_map(|m| m.keys().copied()));
                for ((kind, typical), g) in &x.groups {
                    // A group's kind names it at its close, as itself or, for a group of one, 2
                    // past itself.
                    state::check(
                        g.kind <= 1 && g.kind == *kind,
                        "a group's kind is neither a read's nor a write's, or not its key's",
                    )?;
                    ticks.extend([*typical, g.id.anchor, g.end]);
                }
                let groups = x.groups.iter().flat_map(|(_, g)| [g.count, g.stretched]);
                let lengths = spans.iter().flat_map(|m| m.values().copied());
                let all = [x.transfers].into_iter().chain(x.acks).chain(x.errors);
                state::counts(all.chain(groups).chain(lengths))?;
                Some(Session {
                    id: x.id,
                    end: x.end,
                    transfers: x.transfers,
                    acks: x.acks,
                    errors: x.errors,
                    request: x.request,
                    read: x.read,
                    write: x.write,
                    groups: x.groups.into_iter().collect(),
                })
            }
            None => None,
        };
        state::ticks(ticks)?;
        Ok(Self {
            pause: 0,
            stretch: 1,
            tick: None,
            swd: Arc::new(swd::schema()),
            reading: s.reading.into_iter().collect(),
            session,
            up: s.up,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session with one group of one transfer, of `kind` under the key's `key`, and the
    /// request lengths `request` counts.
    fn one_group(key: u16, kind: u16, request: &[(Tick, u64)]) -> State {
        let id = Id::new(SESSION, 0);
        let group = Group {
            id: Id::new(GROUP, 0),
            kind,
            count: 1,
            stretched: 0,
            end: 100,
        };
        State {
            reading: vec![],
            session: Some(SessionState {
                id,
                end: 100,
                transfers: 1,
                acks: [1, 0, 0, 0, 0],
                errors: [0; 5],
                request: request.iter().copied().collect(),
                read: BTreeMap::new(),
                write: BTreeMap::new(),
                groups: vec![((key, 10), group)],
            }),
            up: None,
        }
    }

    fn restored(s: &State) -> Result<Sessions, StateError> {
        let mut bytes = vec![];
        assert!(state::write(s, &mut bytes));
        Sessions::check(state::read(&bytes)?)
    }

    fn refused(s: &State, why: &str) {
        match restored(s) {
            Ok(_) => panic!("restored: {why}"),
            Err(e) => assert!(e.to_string().contains(why), "{e}, not {why}"),
        }
    }

    /// A group's kind takes 2 more at its close where it holds one transfer, and a session's
    /// clocks add up a map's counts: a state past either is refused, and one just within closes.
    #[test]
    fn a_groups_kind_and_a_maps_counts_are_held_to_what_the_close_takes() {
        let bound = state::COUNT_BOUND;
        for ok in [
            one_group(0, 0, &[(70, 1)]),
            one_group(1, 1, &[(70, bound)]),
            one_group(0, 0, &[(70, bound / 2), (71, bound / 2)]),
        ] {
            let mut d = restored(&ok).unwrap();
            d.close(Status::Complete, None, &mut Out::default());
        }
        let kind = "a group's kind is neither a read's nor a write's";
        refused(&one_group(u16::MAX, u16::MAX, &[]), kind);
        refused(&one_group(2, 2, &[]), kind);
        refused(&one_group(0, 1, &[]), kind);
        refused(&one_group(0, 0, &[(70, bound), (71, 1)]), "together");
    }
}
