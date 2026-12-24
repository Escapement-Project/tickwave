//! SWD's parts, who drives the line, its labels and its errors, on synthetic wires.

mod common;

use common::*;
use escapement_tickwave_decode::contract::run;
use escapement_tickwave_decode::{
    Host, Id, InputSpec, Item, KindId, Measure, Role, Setting, Span, Tick, Value, name,
};
use escapement_tickwave_decoders::swd;

/// A period of the clock, and how long it is high in each.
const P: Tick = 20;
const HIGH: Tick = 10;

/// SWCLK rising at `rises[k]` for bit k and falling `HIGH` later; SWDIO taking bit k at
/// `set(k)`.
fn wire(bits: &[bool], rises: &[Tick], set: &dyn Fn(usize) -> Tick) -> Wires {
    let (mut clock, mut data) = (Line::default(), Line::default());
    let mut level = false;
    for (k, &b) in bits.iter().enumerate() {
        if b != level {
            data.edges.push(set(k));
            level = b;
        }
        clock.edges.extend([rises[k], rises[k] + HIGH]);
    }
    Wires {
        lines: vec![clock, data],
        end: rises.last().map_or(0, |r| r + P),
        reversed: false,
    }
}

/// Rises `P` apart from tick 100, but `stretch(k)` for the period after rise k where it says.
fn rises(n: usize, stretch: impl Fn(usize) -> Option<Tick>) -> Vec<Tick> {
    let mut at = 100;
    (0..n)
        .map(|k| {
            let r = at;
            at += stretch(k).unwrap_or(P);
            r
        })
        .collect()
}

/// SWDIO set 5 ticks before each rise, after the fall before it.
fn early(r: &[Tick]) -> impl Fn(usize) -> Tick + '_ {
    |k| r[k] - 5
}

/// Every item SWD decodes from `w`.
fn decode(w: Wires, settings: &[(&str, Setting)]) -> Vec<Item> {
    let mut h = Host::default();
    let all = vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }];
    let s = h
        .add(
            name("swd"),
            swd::definition(),
            InputSpec::Wire {
                source: Box::new(w),
                local: None,
            },
            run::edges::<swd::Swd>().factory,
            settings,
            all,
        )
        .unwrap();
    h.run_until(|_| false).unwrap();
    fits_its_rows(&h, s);
    h.store(s).items().values().cloned().collect()
}

fn of(items: &[Item], kind: KindId) -> Vec<&Item> {
    items.iter().filter(|i| i.id.kind == kind).collect()
}

fn heading(i: &Item) -> String {
    swd::schema().heading(i)
}

/// Who drives SWDIO across a transfer, adjacent stretches of one role joined.
fn paint(t: &Item) -> Vec<(Role, Tick, Tick)> {
    let mut p: Vec<(Role, Tick, Tick)> = (t.fields.iter())
        .filter_map(|f| Some((f.driver?, f.span?)))
        .filter(|(_, s)| s.start < s.end)
        .map(|(d, s)| (d, s.start, s.end))
        .collect();
    p.sort_by_key(|x| (x.1, x.2));
    p.dedup_by(|next, prev| {
        let joined = prev.0 == next.0 && prev.2 == next.1;
        if joined {
            prev.2 = next.2;
        }
        joined
    });
    p
}

#[test]
fn a_transfers_parts_take_its_rises_each_anchored_at_its_first() {
    let ts = [dp_read(0xC, 0x1234_5678), ap_write(0x4, 0xE000_EDF0)];
    let (b, starts) = bits(&ts);
    let r = rises(b.len(), |_| None);
    let items = decode(wire(&b, &r, &early(&r)), &[]);
    let transfers = of(&items, swd::TRANSFER);
    assert_eq!(transfers.len(), 2);
    let rise = |t: usize, k: usize| r[starts[t] + k];
    // The part of `kind` whose first rise is a, which must lie in transfer t.
    let part = |kind, t: usize, a: usize| {
        let id = Id::new(kind, rise(t, a));
        let i = (items.iter()).find(|i| i.id == id).unwrap_or_else(|| {
            panic!("no {kind:?} at rise {a} of transfer {t}");
        });
        assert_eq!(i.parent, Some(transfers[t].id), "{kind:?} of transfer {t}");
        (i.start, i.end)
    };
    // Rises a to z, from the first's tick to one past the last's.
    let span = |t, a, z| (rise(t, a), Some(rise(t, z) + 1));
    for t in 0..2 {
        assert_eq!(part(swd::REQUEST_PART, t, 0), span(t, 0, 7));
        assert_eq!(part(swd::ACK_PART, t, 8), span(t, 8, 11));
    }
    // Periods 11 and 12 tie, so the check is the later.
    assert_eq!(part(swd::ACK_CHECK, 0, 12), span(0, 12, 13));
    assert_eq!(part(swd::DATA_PART, 0, 12), span(0, 12, 44));
    assert_eq!(part(swd::TURNAROUND_PART, 1, 12), span(1, 12, 13));
    assert_eq!(part(swd::DATA_PART, 1, 13), span(1, 13, 45));
    assert_eq!(of(&items, swd::ACK_CHECK).len(), 1, "a read's check only");
    assert_eq!(of(&items, swd::TURNAROUND_PART).len(), 1, "a write's only");

    let schema = swd::schema();
    let measure = |k: KindId| {
        let m = schema.kind(k).unwrap().measure.as_ref().unwrap();
        (m.what, m.port.to_string())
    };
    let swclk = |what| (what, "SWCLK".to_owned());
    assert_eq!(measure(swd::REQUEST_PART), swclk(Measure::Rate));
    assert_eq!(measure(swd::ACK_PART), swclk(Measure::Rate));
    assert_eq!(measure(swd::ACK_CHECK), swclk(Measure::Period));
    assert_eq!(measure(swd::TURNAROUND_PART), swclk(Measure::Period));
    assert_eq!(measure(swd::DATA_PART), swclk(Measure::Rate));
    assert_eq!(measure(swd::TRANSFER), swclk(Measure::Rate));
}

#[test]
fn the_period_after_the_acknowledge_is_the_longer_of_its_two() {
    // A read and a write, each with period `p11` after rise 11 and `p12` after rise 12.
    for (p11, p12, at) in [(30, 20, 11), (20, 30, 12), (25, 25, 12)] {
        let ts = [dp_read(0x0, 0x0BC1_1477), dp_write(0x8, 0xF0)];
        let (b, starts) = bits(&ts);
        let stretch = |k: usize| {
            let at = |t: usize, j: usize| starts[t] + j == k;
            match () {
                _ if at(0, 11) || at(1, 11) => Some(p11),
                _ if at(0, 12) || at(1, 12) => Some(p12),
                _ => None,
            }
        };
        let r = rises(b.len(), stretch);
        let items = decode(wire(&b, &r, &early(&r)), &[]);
        let anchors =
            |kind| -> Vec<Tick> { of(&items, kind).iter().map(|i| i.id.anchor).collect() };
        let case = format!("periods {p11} and {p12}");
        assert_eq!(anchors(swd::ACK_CHECK), [r[starts[0] + at]], "{case}");
        assert_eq!(anchors(swd::TURNAROUND_PART), [r[starts[1] + at]], "{case}");
    }
}

#[test]
fn a_data_part_says_where_its_clock_changes_mid_word() {
    // A read's data periods are those after rises 12 to 43.
    // Each case: a name, the period after data rise j where it isn't `P`, and whether the clock
    // changes mid-word.
    type Stretch = fn(usize) -> Option<Tick>;
    let cases: [(&str, Stretch, bool); 4] = [
        ("steady", |_| None, false),
        ("one stall, fenced out", |j| (j == 30).then_some(60), false),
        ("two clocks", |j| (j >= 28).then_some(32), true),
        (
            "two clocks only 1.5 apart",
            |j| (j >= 28).then_some(30),
            false,
        ),
    ];
    for (case, data, changes) in cases {
        let ts = [dp_read(0x0, 0x0BC1_1477)];
        let (b, starts) = bits(&ts);
        let first = starts[0];
        let r = rises(b.len(), |k| {
            let j = k.checked_sub(first)?;
            (12..44).contains(&j).then(|| data(j)).flatten()
        });
        let items = decode(wire(&b, &r, &early(&r)), &[]);
        let part = of(&items, swd::DATA_PART)[0];
        assert_eq!(part.field(swd::CLOCK).is_some(), changes, "{case}");
        let label = heading(part);
        let want = if changes {
            "Data and parity; the clock changes mid-word"
        } else {
            "Data and parity"
        };
        assert_eq!(label, want, "{case}");
    }
}

#[test]
fn the_probe_the_target_and_nobody_drive_the_line_by_turns() {
    let (probe, target, neither) = (swd::PROBE, swd::TARGET, swd::NEITHER);
    // A read whose parity bit is 0, so the probe moves SWDIO for the turnaround bit after it;
    // one whose parity bit is 1, so SWDIO first moves after the fall that follows rise 45.
    for data in [0x0BC1_1477u32, 0x0BC1_1476] {
        let ts = [dp_read(0x0, data)];
        let (b, starts) = bits(&ts);
        let r = rises(b.len(), |_| None);
        let items = decode(wire(&b, &r, &early(&r)), &[]);
        let t = of(&items, swd::TRANSFER)[0];
        let rise = |k: usize| r[starts[0] + k];
        let end = t.end.unwrap();
        assert_eq!(end, rise(45) + P / 2, "half a period past its last rise");
        let back = if data.count_ones() % 2 == 0 {
            rise(45) - 5
        } else {
            rise(45)
        };
        assert_eq!(
            paint(t),
            [
                (probe, t.start, rise(7)),
                (neither, rise(7), rise(8)),
                (target, rise(8), rise(44)),
                (neither, rise(44), back),
                (probe, back, end),
            ],
            "data {data:#X}"
        );
    }

    // A write: the target drives its acknowledge only, and the probe takes the line back for
    // the turnaround bit, or at rise 12 where SWDIO doesn't move before the fall after it, or
    // only moves at that fall.
    for (trn, set_13) in [(true, None), (false, None), (false, Some(HIGH))] {
        let ts = [dp_write(0x8, 0xF1)];
        let (mut b, starts) = bits(&ts);
        let s = starts[0];
        b[s + 12] = trn;
        let r = rises(b.len(), |_| None);
        let set = |k: usize| match set_13 {
            Some(after) if k == s + 13 => r[s + 12] + after,
            _ => r[k] - 5,
        };
        let items = decode(wire(&b, &r, &set), &[]);
        let t = of(&items, swd::TRANSFER)[0];
        let rise = |k: usize| r[s + k];
        let back = if trn { rise(12) - 5 } else { rise(12) };
        let case = format!("turnaround bit {trn}, data set {set_13:?}");
        assert_eq!(
            paint(t),
            [
                (probe, t.start, rise(7)),
                (neither, rise(7), rise(8)),
                (target, rise(8), rise(11)),
                (neither, rise(11), back),
                (probe, back, t.end.unwrap()),
            ],
            "{case}"
        );
    }

    // A change at rise 11's own tick counts after it, whichever line the wire gives first: the
    // probe has the line back as the target's last bit is sampled.
    for reversed in [false, true] {
        let (b, starts) = bits(&[dp_write(0x8, 0xF1)]);
        let s = starts[0];
        let r = rises(b.len(), |_| None);
        let set = |k: usize| if k == s + 12 { r[s + 11] } else { r[k] - 5 };
        let mut w = wire(&b, &r, &set);
        w.reversed = reversed;
        let items = decode(w, &[]);
        let t = of(&items, swd::TRANSFER)[0];
        assert_eq!(t.field(swd::ACK).map(|f| &f.value), Some(&Value::Name(0)));
        let rise = |k: usize| r[s + k];
        assert_eq!(
            paint(t)[2..],
            [
                (target, rise(8), rise(11)),
                (probe, rise(11), t.end.unwrap())
            ],
            "reversed {reversed}"
        );
    }

    // A WAIT, and with ORUNDETECT a WAIT read whose 33 data cycles nobody drives.
    let wait = T {
        ack: 2,
        ..dp_read(0xC, 0)
    };
    let (b, starts) = bits(&[wait]);
    let r = rises(b.len(), |_| None);
    let items = decode(wire(&b, &r, &early(&r)), &[]);
    let t = of(&items, swd::TRANSFER)[0];
    let rise = |k: usize| r[starts[0] + k];
    let p = paint(t);
    assert_eq!(
        p[..3],
        [
            (probe, t.start, rise(7)),
            (neither, rise(7), rise(8)),
            (target, rise(8), rise(11)),
        ]
    );
    assert_eq!(p[3], (neither, rise(11), rise(12) - 5));
    assert_eq!(p[4], (probe, rise(12) - 5, t.end.unwrap()));

    let mut b = vec![false; 8];
    let s = b.len();
    b.extend([true, false, true, false, false, true, false, true, true]);
    b.extend([false, true, false]);
    b.extend((0..33).map(|k| k % 2 == 0));
    b.extend([true, true, false, false]);
    b.extend([false; 8]);
    let r = rises(b.len(), |_| None);
    let items = decode(wire(&b, &r, &early(&r)), &[swd::orundetect(true)]);
    let t = of(&items, swd::TRANSFER)[0];
    let rise = |k: usize| r[s + k];
    assert!(matches!(
        t.field(swd::DATA).map(|f| &f.value),
        Some(Value::Unknown { .. })
    ));
    assert_eq!(
        paint(t)[2..4],
        [(target, rise(8), rise(11)), (neither, rise(11), rise(45))],
        "nobody drives the data cycles, then the turnaround up to rise 45"
    );
}

#[test]
fn a_transfer_reads_as_its_request_acknowledge_and_data() {
    let wait = T {
        ack: 2,
        ..ap_read(0xC, 0)
    };
    let ts = [dp_read(0xC, 0x1234_5678), ap_write(0x4, 0xE000_EDF0), wait];
    let (b, _) = bits(&ts);
    let r = rises(b.len(), |_| None);
    let items = decode(wire(&b, &r, &early(&r)), &[]);
    let labels: Vec<String> = of(&items, swd::TRANSFER).into_iter().map(heading).collect();
    assert_eq!(
        labels,
        [
            "Read DP 0x0C: OK, 0x12345678",
            "Write AP 0x04: OK, 0xE000EDF0",
            "Read AP 0x0C: WAIT",
        ]
    );
}

/// The acknowledge part holds the acknowledge its transfer took, as the transfer's `ack` names
/// it, and says it in its label.
#[test]
fn the_acknowledge_part_holds_its_transfers_acknowledge() {
    let t = |ack| T {
        ack,
        ..dp_read(0xC, 0x1234_5678)
    };
    let ts = [t(1), t(2), t(4), t(7), t(3)];
    let (b, _) = bits(&ts);
    let r = rises(b.len(), |_| None);
    let items = decode(wire(&b, &r, &early(&r)), &[]);
    let schema = swd::schema();
    let fields = &schema.kind(swd::ACK_PART).unwrap().fields;
    let field = (fields.iter()).position(|f| &*f.name == "ack");
    let field =
        escapement_tickwave_decode::FieldId(field.expect("the ack part has a field ack") as u16);
    let transfers = of(&items, swd::TRANSFER);
    let parts = of(&items, swd::ACK_PART);
    assert_eq!(parts.len(), ts.len());
    let mut labels = vec![];
    for (t, p) in transfers.iter().zip(&parts) {
        assert_eq!(p.parent, Some(t.id));
        let ack = t.field(swd::ACK).map(|f| &f.value);
        assert_eq!(p.field(field).map(|f| &f.value), ack, "{:?}", t.id);
        assert!(
            p.field(field).is_some_and(|f| f.span.is_none()),
            "not spanned"
        );
        labels.push(heading(p));
    }
    assert_eq!(
        labels,
        [
            "Turnaround and acknowledge: OK",
            "Turnaround and acknowledge: WAIT",
            "Turnaround and acknowledge: FAULT",
            "Turnaround and acknowledge: no response",
            "Turnaround and acknowledge: invalid",
        ]
    );
}

#[test]
fn each_error_is_an_item_over_the_rises_it_concerns() {
    let t = |ack, read, addr| T {
        ack,
        ..if read {
            dp_read(addr, 0)
        } else {
            dp_write(addr, 0)
        }
    };
    let ts = [
        t(2, true, 0xC),
        t(4, false, 0x8),
        t(7, true, 0x0),
        t(3, true, 0x4),
        dp_read(0x0, 0x0BC1_1477),
        dp_write(0x4, 0x5000_0000),
        dp_read(0x0, 0x0BC1_1477),
    ];
    let (mut b, starts) = bits(&ts);
    // Each OK transfer's parity bit flipped but the last.
    b[starts[4] + 44] = !b[starts[4] + 44];
    b[starts[5] + 45] = !b[starts[5] + 45];
    let r = rises(b.len(), |_| None);
    let items = decode(wire(&b, &r, &early(&r)), &[]);
    let transfers = of(&items, swd::TRANSFER);
    assert_eq!(transfers.len(), ts.len());
    let errors: Vec<(KindId, Tick, Tick, String)> = (items.iter())
        .filter(|i| (swd::WAIT.0..=swd::PARITY_WRONG.0).contains(&i.id.kind.0))
        .map(|i| (i.id.kind, i.start, i.end.unwrap(), heading(i)))
        .collect();
    let rise = |t: usize, k: usize| r[starts[t] + k];
    let over = |kind, t: usize, a: usize, z: usize, label: &str| {
        (kind, rise(t, a), rise(t, z) + 1, label.to_owned())
    };
    assert_eq!(
        errors,
        [
            over(swd::WAIT, 0, 0, 11, "WAIT to a read DP 0x0C"),
            over(swd::FAULT, 1, 0, 11, "FAULT to a write DP 0x08"),
            over(swd::NO_ACK, 2, 0, 11, "No acknowledge to a read DP 0x00"),
            over(
                swd::BAD_ACK,
                3,
                0,
                11,
                "Invalid acknowledge 011 to a read DP 0x04"
            ),
            over(swd::PARITY_WRONG, 4, 12, 44, "Read data parity wrong"),
            over(swd::PARITY_WRONG, 5, 13, 45, "Write data parity wrong"),
        ]
    );
    for e in items
        .iter()
        .filter(|i| (swd::WAIT.0..=swd::PARITY_WRONG.0).contains(&i.id.kind.0))
    {
        let parent = (transfers.iter()).find(|t| Some(t.id) == e.parent);
        assert!(parent.is_some(), "{:?} lies in its transfer", e.id);
    }
    let schema = swd::schema();
    for (kind, name) in [
        (swd::WAIT, "wait"),
        (swd::FAULT, "fault"),
        (swd::NO_ACK, "no-ack"),
        (swd::BAD_ACK, "bad-ack"),
        (swd::PARITY_WRONG, "parity"),
    ] {
        assert_eq!(schema.kind_id(name), Some(kind));
    }
}
