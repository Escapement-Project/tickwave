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

use crate::swd;
use escapement_tickwave_decode::contract::{Cut, Got, Out, StackedDecoder, Val, Why};
use escapement_tickwave_decode::{
    Bound, Cause, Definition, FieldId, FieldType, Id, KindDecl, KindId, Label, LinkDecl, LinkId,
    LinkTo, Measure, Mode, Notation, Ref, Schema, SettingDecl, SettingId, Span, Status, Tick,
    TickLength, Time, UpstreamDecl, field, grouped, name,
};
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

/// What it reads of SWD's items, each field and sequence by its place here.
const READS: [&str; 5] = ["port", "dir", "a", "ack", "data"];
const SWD_DIR: usize = 1;
const SWD_ACK: usize = 3;
const READS_BITS: [&str; 3] = ["request", "data", "parity"];
const REQUEST_BITS: usize = 0;
const DATA_BITS: usize = 1;
const PARITY_BITS: usize = 2;

pub fn definition() -> Arc<Definition> {
    let mut transfers = UpstreamDecl::new("transfers", Mode::Pieces)
        .from(["swd"])
        .with_kinds(["transfer", "wait", "fault", "no-ack", "bad-ack", "parity"])
        .with_fields("transfer", READS)
        .with_fields("bad-ack", ["dir", "port", "a", "ack"])
        .with_sequences(READS_BITS)
        .about("SWD's transfers, with their bits, and their errors.");
    for error in ["wait", "fault", "no-ack", "parity"] {
        transfers = transfers.with_fields(error, ["dir", "port", "a"]);
    }
    Arc::new(
        Definition::new("swd-sessions", 1, schema())
            .with_versions(3, 2)
            .with_inputs([transfers])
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

/// What SWD's items so far leave: the session open, and the errors of the transfer to come, which SWD
/// gives before it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Open {
    session: Option<Session>,
    errors: Vec<Error>,
}

/// An error of SWD's: its place in `ERRORS`, and its label there.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Error {
    of: Id,
    kind: u8,
    span: Span,
    text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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
    /// By whether they are writes, and typical data period.
    groups: BTreeMap<(bool, Tick), Group>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Group {
    id: Id,
    count: u64,
    stretched: u64,
    end: Tick,
}

/// SWD's sessions, with their settings.
pub struct Sessions {
    pause: Tick,
    stretch: Tick,
    tick: Option<TickLength>,
    /// SWD's, which its items' labels are in.
    swd: Schema,
}

impl StackedDecoder for Sessions {
    type State = Open;

    fn definition() -> Definition {
        Arc::unwrap_or_clone(definition())
    }

    fn bind(b: &Bound) -> Self {
        Self {
            pause: b.time(PAUSE).unwrap_or(0),
            stretch: b.time(STRETCH_BY).unwrap_or(0).max(1),
            tick: b.tick(),
            swd: swd::schema(),
        }
    }

    fn start(&self, _: Option<Tick>) -> Open {
        Open {
            session: None,
            errors: vec![],
        }
    }

    fn take(&self, s: &mut Open, item: &Got<'_>, out: &mut Out<'_>) {
        let (Some(end), Some(Status::Complete)) = (item.end(), item.status()) else {
            return;
        };
        let (of, start) = (item.id(), item.start());
        if of.kind == swd::TRANSFER {
            self.transfer(s, item, end, out);
        } else if let Some(k) = ERRORS.iter().position(|(kind, ..)| *kind == of.kind) {
            s.errors.push(Error {
                of,
                kind: k as u8,
                span: Span { start, end },
                text: self.text(item),
            });
        }
    }

    fn cut(&self, s: &mut Open, cut: Cut, clear: Tick, out: &mut Out<'_>) {
        let Some(open) = &s.session else {
            return;
        };
        // A pause the input proves before it ends closes the session as a later transfer would.
        let (status, why) = match cut.why {
            _ if clear.saturating_sub(open.end) > self.pause => (Status::Complete, None),
            Why::Gap => (Status::Incomplete(GAP_CUT), Some(cut.why)),
            why => (Status::Complete, Some(why)),
        };
        self.close(s, status, why, out);
    }
}

impl Sessions {
    /// SWD's label for one of its items.
    fn text(&self, item: &Got<'_>) -> String {
        let mut text = item.heading(&self.swd);
        text.truncate(TEXT_MAX);
        text
    }

    /// Counts transfer `item`, which ends at `end`, in its session, and gives its errors, and an OK
    /// one, with its group and its stretches.
    fn transfer(&self, s: &mut Open, item: &Got<'_>, end: Tick, out: &mut Out<'_>) {
        let (Some(ack), Some(dir)) = (item.name(SWD_ACK), item.name(SWD_DIR)) else {
            return;
        };
        let (id, start) = (item.id(), item.start());
        // A new session where the pause since the last transfer is long enough.
        if (s.session.as_ref()).is_some_and(|s| start.saturating_sub(s.end) > self.pause) {
            self.close(s, Status::Complete, None, out);
        }
        let open = s.session.get_or_insert_with(|| Session {
            id: out.anchored(SESSION, start, id.anchor).id(),
            end,
            transfers: 0,
            acks: [0; 5],
            errors: [0; 5],
            request: BTreeMap::new(),
            read: BTreeMap::new(),
            write: BTreeMap::new(),
            groups: BTreeMap::new(),
        });
        open.transfers += 1;
        open.end = open.end.max(end);
        if let Some(a) = open.acks.get_mut(usize::from(ack)) {
            *a += 1;
        }
        if ack == 0 {
            self.timed(open, item, dir == swd::WRITE, end, out);
        }
        // Its errors, each numbered among the session's of its kind.
        for e in s.errors.drain(..) {
            let Some(&(_, kind, _)) = ERRORS.get(usize::from(e.kind)) else {
                continue;
            };
            let n = &mut open.errors[usize::from(e.kind)];
            *n += 1;
            let mut item = out
                .anchored(kind, e.span.start, e.of.anchor)
                .within(open.id);
            item.set(TEXT, &*e.text).set(NTH, Val::Word(*n));
            item.link(OF, Ref::Upstream(e.of));
            item.link(ERROR_SESSION, Ref::Own(open.id));
            item.close(e.span.end);
        }
    }

    /// An OK read or `write`: its clocks, its group and its stretches.
    fn timed(&self, s: &mut Session, of: &Got<'_>, write: bool, end: Tick, out: &mut Out<'_>) {
        let rises = |bits: usize| of.elements(bits).map(|e| e.at);
        let mut request = rises(REQUEST_BITS);
        let (Some(first), Some(last)) = (request.next(), request.last()) else {
            return;
        };
        // A read's data bits 1 to 31 and its parity, a write's data bits.
        let mut points = [0 as Tick; 32];
        let data = rises(DATA_BITS).chain(rises(PARITY_BITS));
        let mut taken = 0;
        for (to, at) in points.iter_mut().zip(data.skip(usize::from(!write))) {
            *to = at;
            taken += 1;
        }
        if taken < points.len() {
            return;
        }
        let add = |m: &mut BTreeMap<Tick, u64>, t: Tick| {
            let full = m.len() >= SPANS_AT_MOST;
            crate::tally(m, t, 1, full);
        };
        add(&mut s.request, last - first);
        let lengths = if write { &mut s.write } else { &mut s.read };
        add(lengths, points[31] - points[0]);
        let periods: [Tick; 31] = std::array::from_fn(|k| points[k + 1] - points[k]);
        let mut sorted = periods;
        sorted.sort_unstable();
        let typical = sorted[15];

        let (id, start, key) = (of.id(), of.start(), (write, typical));
        if s.groups.len() >= GROUPS_AT_MOST && !s.groups.contains_key(&key) {
            return;
        }
        let group = s.groups.entry(key).or_insert_with(|| {
            let mut item = out.anchored(GROUP, start, id.anchor).within(s.id);
            item.set(TYPICAL, &*crate::clock::duration(typical, self.tick));
            Group {
                id: item.id(),
                count: 0,
                stretched: 0,
                end,
            }
        });
        group.count += 1;
        group.end = group.end.max(end);
        let links = [
            (OF, Ref::Upstream(id)),
            (IN_GROUP, Ref::Own(group.id)),
            (IN_SESSION, Ref::Own(s.id)),
        ];
        let mut item = out.anchored(TRANSFER, start, id.anchor).within(group.id);
        item.set(TEXT, &*self.text(of));
        let mut stretched = false;
        for (&period, ends) in periods.iter().zip(points.windows(2)) {
            if period < typical.saturating_add(self.stretch) {
                continue;
            }
            stretched = true;
            let mut stretch = item.child(STRETCH, ends[0]);
            stretch.set(DATA, Val::Name(write.into()));
            stretch.set(PERIOD, &*crate::clock::duration(period, self.tick));
            for (link, to) in links {
                stretch.link(link, to);
            }
            stretch.close(ends[1].saturating_add(1));
        }
        for (link, to) in links {
            item.link(link, to);
        }
        item.close(end);
        group.stretched += u64::from(stretched);
    }

    /// Closes the session open and its groups, with their counts and clocks.
    fn close(&self, s: &mut Open, status: Status, cut: Option<Why>, out: &mut Out<'_>) {
        let Some(s) = s.session.take() else {
            return;
        };
        let mut groups: Vec<(bool, &Group)> = s.groups.iter().map(|(k, g)| (k.0, g)).collect();
        groups.sort_unstable_by_key(|(_, g)| g.id);
        for (write, g) in groups {
            let one = g.count == 1;
            let mut item = out.again(g.id);
            item.set(KIND, Val::Name(u16::from(write) + 2 * u16::from(one)));
            item.set(VERB, Val::Name(one.into()));
            item.set(COUNT, Val::Word(g.count));
            item.set(STRETCHED, Val::Word(g.stretched));
            item.end(g.end, status, cut);
        }
        let mut item = out.again(s.id);
        item.set(TRANSFERS, Val::Word(s.transfers));
        item.set(ACKS, &*acknowledged(&s.acks));
        for (f, spans, periods) in [
            (REQUEST, &s.request, 7.0),
            (READ_DATA, &s.read, 31.0),
            (WRITE_DATA, &s.write, 31.0),
        ] {
            if let (Some(m), Some(tick)) = (median(spans), self.tick) {
                item.set(f, &*mhz(m / periods, tick));
            }
        }
        for (&(.., f), n) in ERRORS.iter().zip(s.errors) {
            item.set(f, Val::Word(n));
        }
        item.end(s.end, status, cut);
    }
}

/// A session's transfers by acknowledge, the most first: "all OK", or "990 OK, 10 WAIT".
fn acknowledged(acks: &[u64; 5]) -> String {
    if acks[1..].iter().all(|&n| n == 0) {
        return "all OK".to_owned();
    }
    let names = [
        "OK",
        "WAIT",
        "FAULT",
        "no acknowledge",
        "invalid acknowledge",
    ];
    let mut by: Vec<(u64, &str)> = acks.iter().copied().zip(names).collect();
    by.retain(|&(n, _)| n > 0);
    by.sort_by_key(|&(n, _)| std::cmp::Reverse(n));
    let texts: Vec<String> = by
        .iter()
        .map(|&(n, name)| format!("{} {name}", grouped(n)))
        .collect();
    texts.join(", ")
}

/// The median of the lengths `counts` counts, the mean of the middle two where there are two.
fn median(counts: &BTreeMap<Tick, u64>) -> Option<f64> {
    // Wider than a count, which a restored state may give any of.
    let n: u128 = counts.values().map(|&c| u128::from(c)).sum();
    // The `k`th length, from 0, in order.
    let nth = |k: u128| {
        let mut seen = 0;
        counts.iter().find_map(|(&t, &c)| {
            seen += u128::from(c);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A restored state may give each length any count.
    #[test]
    fn a_median_of_any_counts_is_in_range() {
        let of = |counts: &[(Tick, u64)]| median(&counts.iter().copied().collect());
        assert_eq!(of(&[]), None);
        assert_eq!(of(&[(70, 1), (72, 1)]), Some(71.0));
        assert_eq!(of(&[(70, 1), (72, 2)]), Some(72.0));
        assert_eq!(of(&[(70, u64::MAX), (72, u64::MAX)]), Some(71.0));
    }
}
