//! A UART's line on synthetic wires: the bytes and starts expected are the ones the sender was told
//! to send.

mod common;

use common::uart_wire::{Format, N81, PARITIES, Sender, baud, from_tick};
use common::*;
use escapement_tickwave_decode::{
    AnalysisId, Binding, Cut, Decimal, FieldId, Host, Id, Item, Keeping, KindId, Observation,
    Reason, Setting, Source, SourceError, Span, Status, Tick, TickLength, Value, Window, contract,
};
use escapement_tickwave_decoders::uart::{self, Uart};
use std::sync::atomic::AtomicBool;

/// A UART on `source`, at most `most` ticks of its edges a read.
fn host(
    source: impl Source + Clone + 'static,
    settings: &[(&str, Setting)],
    most: usize,
) -> (Host, AnalysisId) {
    let mut h = Host::default();
    let input = wire(Few { of: source, most }, None);
    let makes = contract::run::frames::<Uart>();
    let a = add(&mut h, "uart", uart::definition(), input, makes, settings);
    (h, a)
}

/// What an analysis gave, in order.
fn items_of(h: &Host, a: AnalysisId) -> Vec<Item> {
    let mut items: Vec<Item> = h.store(a).items().values().cloned().collect();
    items.sort_by_key(|i| (i.start, i.id));
    items
}

/// Every item of a line.
fn read(source: impl Source + Clone + 'static, settings: &[(&str, Setting)]) -> Vec<Item> {
    let (mut h, a) = host(source, settings, usize::MAX);
    h.run_until(|_| false).unwrap();
    fits_its_rows(&h, a);
    items_of(&h, a)
}

/// The items of what a line holds, without those of the rate it's read at.
fn run(source: impl Source + Clone + 'static, settings: &[(&str, Setting)]) -> Vec<Item> {
    let mut items = read(source, settings);
    items.retain(|i| i.id.kind != uart::RATE);
    items
}

/// The line `s` sent, read at 10 ticks a bit: a bit's middle is 5 ticks after its border.
fn run_at_ten(s: &Sender, tail: f64) -> Vec<Item> {
    run(s.wires(tail), &s.f.settings(baud(10.0)))
}

fn of(items: &[Item], kind: KindId) -> Vec<&Item> {
    items.iter().filter(|i| i.id.kind == kind).collect()
}

fn value(i: &Item, f: FieldId) -> Option<&Value> {
    i.field(f).map(|f| &f.value)
}

fn why(i: &Item, f: FieldId) -> Option<Reason> {
    match value(i, f) {
        Some(Value::Unknown { reason, .. }) => Some(*reason),
        _ => None,
    }
}

fn spans(i: &Item, f: FieldId) -> (Tick, Tick) {
    let s = i.field(f).and_then(|f| f.span).unwrap();
    (s.start, s.end)
}

/// A byte's data, its ninth bit with it, where they are known.
fn data(i: &Item) -> Option<u16> {
    let ninth = matches!(value(i, uart::NINTH), Some(Value::Bool(true)));
    match value(i, uart::DATA) {
        Some(Value::Word { value, .. }) => Some(*value as u16 | u16::from(ninth) << 8),
        _ => None,
    }
}

/// Each byte by its start.
fn bytes(items: &[Item]) -> Vec<(Tick, Option<u16>)> {
    (of(items, uart::BYTE).iter())
        .map(|i| (i.start, data(i)))
        .collect()
}

fn sent(s: &Sender) -> Vec<(Tick, Option<u16>)> {
    s.sent.iter().map(|&(at, v)| (at, Some(v))).collect()
}

fn proven(i: &Item) -> bool {
    value(i, uart::START) == Some(&Value::Phase)
}

fn whole(i: &Item) -> bool {
    i.status == Some(Status::Complete) && i.cut.is_none()
}

/// Whether `items` are the bytes `s` sent, each whole, and nothing else.
fn reads(items: &[Item], s: &Sender) -> bool {
    bytes(items) == sent(s) && items.iter().all(|i| i.id.kind == uart::BYTE && whole(i))
}

/// An item as text, all of it.
fn full(items: &[Item]) -> Vec<String> {
    items.iter().map(|i| format!("{i:?}")).collect()
}

#[test]
fn every_format_reads_the_bytes_sent() {
    let mut r = fastrand::Rng::with_seed(5);
    let mut formats = vec![];
    for data in 5..=9 {
        for parity in PARITIES {
            for stop in ["1", "1.5", "2"] {
                for (msb_first, inverted) in
                    [(false, false), (false, true), (true, false), (true, true)]
                {
                    formats.push(Format {
                        data,
                        parity,
                        stop,
                        msb_first,
                        inverted,
                    });
                }
            }
        }
    }
    assert_eq!(formats.len(), 300);
    // 115,200 baud, 30 Mbaud and 115.2 Mbaud.
    for bit in [1e9 / 115_200.0, 1e9 / 30e6, 1e9 / 115.2e6] {
        for &f in &formats {
            let mut s = Sender::new(f, bit, 12.0);
            for k in 0..40 {
                s.byte(r.u16(..1 << f.data));
                if k % 9 == 0 {
                    s.idle(r.f64() * 20.0);
                }
            }
            let items = run(s.wires(20.0), &f.settings(baud(bit)));
            assert!(reads(&items, &s), "{f:?} at {bit} ticks a bit");
            assert!(items.iter().all(proven), "{f:?}: idle before the first");
        }
    }
}

/// How far off a rate may be: a receiver's last sample, half a bit before its frame ends, may move
/// by that half, less the tick two edges' rounding takes.
fn tolerance(f: Format, bit: f64) -> f64 {
    let last = f.bits() - 0.5;
    0.5 / last - 1.0 / (last * bit)
}

/// Whether every value reads, back to back and at 12 phases of the tick, at a rate whose bits are
/// longer than the sender's by `off`.
fn reads_at(f: Format, bit: f64, off: f64) -> bool {
    (0..12).all(|phase| {
        let mut s = Sender::new(f, bit, 40.0);
        s.at += f64::from(phase) / 12.0;
        // 167 is odd, so this gives every value once, in an order that mixes them.
        (0..256u16).for_each(|k| s.byte(k.wrapping_mul(167) & ((1 << f.data) - 1)));
        let settings = f.settings(baud(bit * (1.0 + off)));
        reads(&run(s.wires(20.0), &settings), &s)
    })
}

#[test]
fn a_rate_off_by_less_than_the_frames_tolerance_reads_every_byte() {
    let formats = [
        N81,
        Format {
            data: 7,
            parity: "even",
            ..N81
        },
        Format {
            parity: "odd",
            stop: "2",
            ..N81
        },
        Format { stop: "1.5", ..N81 },
        Format {
            data: 9,
            parity: "odd",
            stop: "2",
            ..N81
        },
    ];
    for f in formats {
        for bit in [1000.3, 86.8, 8.68, 5.33, 10.0 / 3.0] {
            // The setting's hundredths of a baud round the rate by less than this.
            let most = tolerance(f, bit) - 1e-6;
            for off in [most, -most, most / 2.0, -most / 2.0] {
                assert!(reads_at(f, bit, off), "{f:?}, {bit} ticks a bit, {off}");
            }
        }
        // Where a tick is a thousandth of a bit, no more than that either way.
        let past = tolerance(f, 1000.3) + 0.003;
        assert!(!reads_at(f, 1000.3, past), "{f:?}: bits {past} long");
    }
    let at = |bit| (tolerance(N81, bit) * 1000.0).round();
    assert_eq!((at(8.68), at(10.0 / 3.0)), (41.0, 21.0), "4.1% and 2.1%");
    for off in [0.03, -0.03] {
        assert!(reads_at(N81, 8.68, off), "3% off at 8.68 ticks a bit");
    }
}

/// Wires on a timeline of other ticks than a nanosecond, or of ticks nobody knows the length of.
#[derive(Clone)]
struct Ticked(Wires, Option<TickLength>);

impl Source for Ticked {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        cancel: &AtomicBool,
    ) -> Result<Option<Window>, SourceError> {
        self.0.window(from, upto, most, cancel)
    }
    fn binding(&self) -> Binding {
        self.0.binding()
    }
    fn ports(&self) -> Vec<bool> {
        self.0.ports()
    }
    fn tick(&self) -> Option<TickLength> {
        self.1
    }
}

#[test]
fn a_bit_is_as_long_as_the_recordings_ticks_make_it() {
    let mut s = Sender::new(N81, 10.0 / 3.0, 12.0);
    s.text("30 Mbaud at 100 MS/s\n");
    let settings = [("baud", Setting::Int(30_000_000))];
    let at = |num, den| Some(TickLength { num, den });
    let wires = s.wires(20.0);
    assert!(reads(
        &run(Ticked(wires.clone(), at(1, 100_000_000)), &settings),
        &s
    ));
    let thirds = Ticked(wires.clone(), at(3, 300_000_000));
    assert!(reads(&run(thirds, &settings), &s), "the same tick");
    assert!(!reads(
        &run(Ticked(wires, at(1, 50_000_000)), &settings),
        &s
    ));
}

/// 'H' at 115,200 baud, its bits 8,680.56 ticks long: each sample and border counted from the start
/// bit's edge, and rounded down once.
#[test]
fn a_byte_says_where_each_part_and_sample_lies() {
    let bit = 1e9 / 115_200.0;
    let mut s = Sender::new(N81, bit, 0.0);
    s.at = 200_000.0;
    s.byte(b'H'.into());
    let items = run(s.wires(20.0), &[]);
    let [b] = &items[..] else { panic!("{items:?}") };
    assert_eq!(b.id, Id::new(uart::BYTE, 200_000));
    assert_eq!((b.start, b.end), (200_000, Some(286_805)));
    assert_eq!(spans(b, uart::START), (200_000, 208_680));
    assert_eq!(spans(b, uart::DATA), (208_680, 278_125));
    assert_eq!(spans(b, uart::STOP), (278_125, 286_805));
    let bits: Vec<_> = (b.seq(uart::BITS).iter())
        .map(|e| (e.value, e.at, e.cell.start, e.cell.end))
        .collect();
    let at = |t| Observation::Wire(t);
    assert_eq!(
        bits,
        [
            (0, at(213_020), 208_680, 217_361),
            (0, at(221_701), 217_361, 226_041),
            (0, at(230_381), 226_041, 234_722),
            (1, at(239_062), 234_722, 243_402),
            (0, at(247_743), 243_402, 252_083),
            (0, at(256_423), 252_083, 260_763),
            (1, at(265_104), 260_763, 269_444),
            (0, at(273_784), 269_444, 278_125),
        ]
    );
}

#[test]
fn a_byte_ends_where_the_next_start_bit_comes_early() {
    let mut s = Sender::new(N81, 970.0, 12.0);
    s.text("early");
    let items = run(s.wires(20.0), &N81.settings(baud(1000.0)));
    assert!(reads(&items, &s));
    let ends: Vec<Tick> = items.iter().map(|i| i.end.unwrap()).collect();
    let starts: Vec<Tick> = items.iter().map(|i| i.start).collect();
    assert_eq!(ends[..4], starts[1..], "at the next start");
    assert_eq!(ends[4], starts[4] + 10_000, "at its own end before idle");
    for (i, next) in items.iter().zip(&starts[1..]) {
        assert_eq!(spans(i, uart::STOP).1, *next);
    }
}

#[test]
fn no_byte_framed_on_a_data_bit_is_called_proven() {
    // Lines read wrong before the first start proven, and those whose data proved it.
    let (mut wrong, mut by_data) = (0, 0);
    for seed in 0..400 {
        let mut r = fastrand::Rng::with_seed(seed);
        let f = Format {
            data: r.u32(7..=9),
            parity: PARITIES[r.usize(..3)],
            stop: ["1", "2"][r.usize(..2)],
            ..N81
        };
        let bit = [10.0 / 3.0, 8.68, 33.3, 1000.3][r.usize(..4)];
        let off = (tolerance(f, bit) - 1e-6) * (2.0 * r.f64() - 1.0);
        let mut s = Sender::new(f, bit, 0.0);
        // Values of long runs of ones as often as any, and an idle after 150.
        for k in 0..200 {
            let ones = r.u16(..) >> r.u32(..16) << r.u32(..4);
            s.byte([r.u16(..), ones][r.usize(..2)] & ((1 << f.data) - 1));
            if k == 150 {
                s.idle(12.0);
            }
        }
        let from = (r.f64() * 20.0 * f.bits() * bit) as Tick + 1;
        let line = from_tick(&s.wires(20.0), from);
        let items = run(line, &f.settings(baud(bit * (1.0 + off))));
        let read = of(&items, uart::BYTE);
        let first = read.iter().position(|b| proven(b));
        let first = first.unwrap_or_else(|| panic!("seed {seed}: none proven"));
        let real: Vec<_> = (sent(&s).into_iter())
            .map(|(at, v)| (at - from, v))
            .collect();
        let (before, after) = real.split_at(real.partition_point(|b| b.0 < read[first].start));
        let got = bytes(&items);
        assert_eq!(got[first..], *after, "seed {seed}, {f:?}");
        assert!(read[first..].iter().all(|b| proven(b)), "seed {seed}");
        let doubtful = |b: &&Item| why(b, uart::START) == Some(uart::DOUBTFUL);
        assert!(read[..first].iter().all(doubtful), "seed {seed}");
        wrong += usize::from(!got[..first].iter().all(|b| before.contains(b)));
        by_data += usize::from(after.len() > 50);
    }
    assert!(
        wrong > 100 && by_data > 100,
        "{wrong} wrong, {by_data} by data"
    );
}

/// Each byte, and whether its start is known.
fn starts_known(items: &[Item]) -> Vec<(Option<u16>, bool)> {
    (of(items, uart::BYTE).iter())
        .map(|i| (data(i), proven(i)))
        .collect()
}

/// A frame's own highs that end in a fall reach every bit it holds but one: 7 of 8N1's, 8 of 8E1's.
#[test]
fn a_high_longer_than_any_inside_a_frame_proves_the_next_start() {
    for (parity, held) in [("none", 7.0), ("even", 8.0)] {
        let f = Format { parity, ..N81 };
        for (idle, known) in [(held, false), (held + 0.4, false), (held + 0.6, true)] {
            let mut s = Sender::new(f, 1000.0, idle);
            s.text("ab");
            let items = run(s.wires(20.0), &f.settings(baud(1000.0)));
            let want = [(Some(b'a'.into()), known), (Some(b'b'.into()), known)];
            assert_eq!(starts_known(&items), want, "{parity}, idle for {idle}");
        }
    }
    // Inside the traffic: 0x7F's seven ones end in a fall inside it, and 0xFE's meet its stop bit.
    let mut s = Sender::new(N81, 1000.0, 3.0);
    [0x7F, 0x41, 0xFE, 0x42, 0x43]
        .into_iter()
        .for_each(|b| s.byte(b));
    let items = run(s.wires(20.0), &N81.settings(baud(1000.0)));
    assert!(reads(&items, &s));
    let known: Vec<bool> = items.iter().map(proven).collect();
    assert_eq!(known, [false, false, false, true, true]);
}

/// A capture that starts in a byte's last data bits frames from its last fall. The line is then
/// high for 7.53 bits, long enough to prove the start bit after it, but that lies inside the frame
/// under way, whose stop bit is sampled just after it. The next fall is a data bit's.
#[test]
fn a_proven_start_inside_a_doubtful_frame_proves_no_frame_after_it() {
    let mut s = Sender::new(N81, 970.0, 0.0);
    s.byte(0x7F);
    let last_data = (8.5 * 970.0) as Tick - 970;
    s.at = 9.0 * 970.0 + 7530.0;
    s.byte(0b0101_0101);
    s.idle(20.0);
    let line = from_tick(&s.wires(0.0), last_data);
    let items = run(line, &N81.settings(baud(1000.0)));
    let read = of(&items, uart::BYTE);
    let real = s.sent[1].0 - last_data;
    assert!(read.len() > 1 && read.iter().all(|b| b.start != real));
    assert!(read.iter().all(|b| !proven(b)), "{:?}", bytes(&items));
}

#[test]
fn a_framing_error_a_break_and_a_gap_each_leave_the_next_starts_doubtful() {
    // What comes between a byte whose start is proven and three more, then a proof again.
    let after = |between: &dyn Fn(&mut Sender)| {
        let mut s = Sender::new(N81, 10.0, 12.0);
        s.byte(0x11);
        between(&mut s);
        s.idle(3.0);
        s.text("abc");
        s.idle(9.0);
        s.byte(0x22);
        s
    };
    let known = |items: &[Item]| -> Vec<(u16, bool)> {
        (starts_known(items).into_iter())
            .filter_map(|(v, p)| Some((v?, p)))
            .collect()
    };
    let want = |first: &[(u16, bool)], doubted: bool| -> Vec<(u16, bool)> {
        let rest = b"abc".map(|b| (b.into(), !doubted));
        [first, &rest, &[(0x22, true)]].concat()
    };
    let s = after(&|_| {});
    assert_eq!(
        known(&run_at_ten(&s, 20.0)),
        want(&[(0x11, true)], false),
        "nothing between"
    );
    // A stop bit low for one bit.
    let s = after(&|s| {
        s.unstopped(0x81, false);
        s.hold(false, 1.0);
    });
    let items = run_at_ten(&s, 20.0);
    assert_eq!(of(&items, uart::FRAMING).len(), 1);
    assert_eq!(
        known(&items),
        want(&[(0x11, true), (0x81, true)], true),
        "its own start is known"
    );
    let s = after(&|s| s.hold(false, 15.0));
    let items = run_at_ten(&s, 20.0);
    assert_eq!(of(&items, uart::BREAK).len(), 1);
    assert_eq!(known(&items), want(&[(0x11, true)], true));
    // A gap while the line idles, 3 bits before the bytes.
    let s = after(&|s| s.idle(20.0));
    let mut w = s.wires(20.0);
    let gap = Span {
        start: s.sent[1].0 - 40,
        end: s.sent[1].0 - 30,
    };
    w.lines[0].gaps.push(gap);
    let items = run(w, &N81.settings(baud(10.0)));
    assert_eq!(known(&items), want(&[(0x11, true)], true));
    // A glitch begins no frame, so it leaves the starts after it as they were.
    let s = after(&|s| {
        s.idle(3.0);
        s.hold(false, 0.3);
    });
    let items = run_at_ten(&s, 20.0);
    assert_eq!(of(&items, uart::GLITCH).len(), 1);
    assert_eq!(known(&items), want(&[(0x11, true)], false));
}

/// A line that falls at tick 200 and rises some ticks later, at 10 ticks a bit.
#[test]
fn a_low_is_a_glitch_a_byte_or_a_break_by_the_samples_it_reaches() {
    let one = |low, kind| {
        let w = Wires {
            lines: vec![Line {
                initial: true,
                edges: vec![200, 200 + low],
                gaps: vec![],
            }],
            end: 600,
            reversed: false,
        };
        let items = run(w, &N81.settings(baud(10.0)));
        let [i] = &items[..] else {
            panic!("{low}: {items:?}")
        };
        assert_eq!((i.id, i.start), (Id::new(kind, 200), 200), "{low}");
        assert!(whole(i), "{low}");
        i.clone()
    };
    // The start bit's sample is at 205, the level there the one after an edge there.
    for low in [1, 5] {
        assert_eq!(one(low, uart::GLITCH).end, Some(200 + low));
    }
    assert_eq!(data(&one(6, uart::BYTE)), Some(0xFF));
    // Data bit k's sample is at 215 + 10 k, and the stop bit's at 295.
    assert_eq!(data(&one(35, uart::BYTE)), Some(0xFC));
    assert_eq!(data(&one(36, uart::BYTE)), Some(0xF8));
    let zero = one(95, uart::BYTE);
    assert_eq!((data(&zero), zero.end), (Some(0), Some(300)));
    let b = one(96, uart::BREAK);
    assert_eq!(b.end, Some(296));
    assert_eq!(value(&b, uart::LASTED), Some(&Value::Text("96 ns".into())));
    assert_eq!(uart::schema().heading(&b), "Break, 96 ns");
}

#[test]
fn a_stop_bit_read_low_is_a_framing_error_and_the_byte_keeps_its_data() {
    for (stop, lows) in [("1", vec![1.0]), ("2", vec![1.0, 2.0])] {
        for low in lows {
            let mut s = Sender::new(Format { stop, ..N81 }, 10.0, 12.0);
            s.unstopped(0xE9, false);
            s.hold(false, low);
            s.idle(12.0);
            s.byte(0x55);
            let items = run_at_ten(&s, 20.0);
            assert_eq!(bytes(&items), sent(&s), "{stop}, low for {low}");
            let b = of(&items, uart::BYTE)[0];
            assert_eq!(value(b, uart::STOP), Some(&Value::Name(uart::STOP_BAD)));
            assert!(whole(b));
            let errors: Vec<_> = items.iter().filter(|i| i.id.kind != uart::BYTE).collect();
            let [e] = errors[..] else {
                panic!("{errors:?}")
            };
            assert_eq!(e.id, Id::new(uart::FRAMING, b.start));
            assert_eq!((e.parent, e.start, e.end), (Some(b.id), b.start, b.end));
        }
    }
}

#[test]
fn a_wrong_parity_bit_is_its_own_error_unless_the_stop_bit_is_low_too() {
    for parity in &PARITIES[1..] {
        let mut s = Sender::new(Format { parity, ..N81 }, 10.0, 12.0);
        s.unstopped(0x63, true);
        s.idle(1.0);
        s.byte(0x63);
        s.unstopped(0x63, true);
        s.hold(false, 1.0);
        s.idle(1.0);
        let items = run_at_ten(&s, 20.0);
        let parities: Vec<_> = (of(&items, uart::BYTE).iter())
            .map(|b| value(b, uart::PARITY).cloned())
            .collect();
        let named = |n| Some(Value::Name(n));
        assert_eq!(
            parities,
            [uart::PARITY_BAD, uart::PARITY_OK, uart::PARITY_BAD].map(named),
            "{parity}"
        );
        let errors: Vec<_> = (items.iter())
            .filter(|i| i.id.kind != uart::BYTE)
            .map(|i| (i.id, i.parent))
            .collect();
        let error = |kind, at| (Id::new(kind, at), Some(Id::new(uart::BYTE, at)));
        assert_eq!(
            errors,
            [
                error(uart::PARITY_WRONG, s.sent[0].0),
                error(uart::FRAMING, s.sent[2].0),
            ],
            "{parity}"
        );
    }
}

/// Each item's kind, start, end and cut.
fn outline(items: &[Item]) -> Vec<(KindId, Tick, Option<Tick>, Option<Cut>)> {
    (items.iter())
        .map(|i| (i.id.kind, i.start, i.end, i.cut))
        .collect()
}

/// A line held low from inside a byte: the byte, its stop bit wrong, and a break from its last fall
/// in place of its error, whether its parity bit held or not.
#[test]
fn a_break_that_begins_inside_a_byte_stands_for_the_bytes_error() {
    for (parity, end) in [("none", 220), ("even", 230), ("odd", 230)] {
        let mut s = Sender::new(Format { parity, ..N81 }, 10.0, 12.0);
        // Four ones, then low: the parity bit too, which is even's own and odd's flipped.
        s.unstopped(0x0F, parity == "odd");
        s.hold(false, 20.0);
        s.idle(12.0);
        let items = run_at_ten(&s, 0.0);
        assert_eq!(
            outline(&items),
            [
                (uart::BYTE, 120, Some(end), None),
                (uart::BREAK, 170, Some(end + 190), None),
            ],
            "{parity}"
        );
        let b = &items[0];
        assert_eq!(data(b), Some(0x0F));
        assert_eq!(value(b, uart::STOP), Some(&Value::Name(uart::STOP_BAD)));
        let held = (parity != "none").then_some(match parity {
            "odd" => uart::PARITY_BAD,
            _ => uart::PARITY_OK,
        });
        assert_eq!(value(b, uart::PARITY), held.map(Value::Name).as_ref());
    }
}

/// A byte from tick 100 to 200, at 10 ticks a bit, low from its fall at 150 until tick `rise`. The
/// low reaches a frame's last sample, 95 ticks on, where it goes past tick 245.
fn low_from_inside_a_byte(rise: Tick) -> Wires {
    Wires {
        lines: vec![Line {
            initial: true,
            edges: vec![100, 110, 150, rise],
            gaps: vec![],
        }],
        end: 600,
        reversed: false,
    }
}

#[test]
fn a_low_from_inside_a_byte_is_its_framing_error_until_it_is_a_breaks_length() {
    for rise in [199, 200, 201, 245, 246] {
        let w = low_from_inside_a_byte(rise);
        let items = run(w, &N81.settings(baud(10.0)));
        let item = |kind, start, end| (kind, start, Some(end), None);
        let error = match rise > 245 {
            false => item(uart::FRAMING, 100, 200),
            true => item(uart::BREAK, 150, rise),
        };
        let want = [item(uart::BYTE, 100, 200), error];
        assert_eq!(outline(&items), want, "high from {rise}");
    }
    // Low from inside the start bit, it reaches that length at 199, before the byte's end.
    for (rise, kind, start, end) in [(199, uart::FRAMING, 100, 200), (201, uart::BREAK, 103, 201)] {
        let mut w = low_from_inside_a_byte(rise);
        w.lines[0].edges[..3].copy_from_slice(&[100, 101, 103]);
        let items = run(w, &N81.settings(baud(10.0)));
        let want = [
            (uart::BYTE, 100, Some(200), None),
            (kind, start, Some(end), None),
        ];
        assert_eq!(outline(&items), want, "high from {rise}");
    }
}

/// Where a gap or the recording's end comes before the low is known to be a break, the byte has its
/// framing error: cut with it where the byte hasn't ended, and else whole.
#[test]
fn a_byte_waiting_on_its_low_has_its_framing_error_where_the_input_stops() {
    for gap in [false, true] {
        for at in [196, 199, 200, 201, 245, 246] {
            let mut w = low_from_inside_a_byte(500);
            match gap {
                true => w.lines[0].gaps.push(Span {
                    start: at,
                    end: 560,
                }),
                false => {
                    w.lines[0].edges.pop();
                    w.end = at;
                }
            }
            let items = run(w, &N81.settings(baud(10.0)));
            let stopped = Some(if gap { Cut::Gap } else { Cut::RecordingEnd });
            let (end, cut) = match at < 200 {
                true => (Some(at), stopped),
                false => (Some(200), None),
            };
            let error = match at > 245 {
                false => (uart::FRAMING, 100, end, cut),
                true => (uart::BREAK, 150, Some(at), stopped),
            };
            let case = format!("gap {gap}, at {at}");
            assert_eq!(
                outline(&items),
                [(uart::BYTE, 100, end, cut), error],
                "{case}"
            );
            assert_eq!(items[0].status, Some(Status::Complete), "{case}");
        }
    }
}

/// A fall inside a byte whose stop bit holds, 53 ticks after its start for 5 bits, says what rate
/// it runs at. A break begins wherever it's sent, and a glitch in the start bit begins none, so
/// their falls don't.
#[test]
fn a_fall_that_begins_no_bit_says_nothing_of_the_rate_the_bytes_run_at() {
    for (edges, timed) in [
        ([100, 110, 153, 180], true),
        ([100, 110, 153, 500], false),
        ([100, 101, 103, 110], false),
    ] {
        let w = Wires {
            lines: vec![Line {
                initial: true,
                edges: edges.to_vec(),
                gaps: vec![],
            }],
            end: 600,
            reversed: false,
        };
        let items = read(w, &N81.settings(baud(10.0)));
        assert!(proven(of(&items, uart::BYTE)[0]));
        let rate = of(&items, uart::RATE)[0];
        let said = value(rate, uart::RATE_RUNS_AT).is_some();
        assert_eq!(said, timed, "{edges:?}: {rate:?}");
    }
}

#[test]
fn a_break_whose_beginning_or_end_isnt_recorded_says_so() {
    // Low from the recording's start, and again from a gap's end.
    let mut s = Sender::new(N81, 10.0, 0.0);
    s.hold(false, 20.0);
    s.idle(20.0);
    s.hold(false, 40.0);
    s.idle(20.0);
    s.hold(false, 20.0);
    let mut w = s.wires(0.0);
    let edges = &mut w.lines[0].edges;
    assert_eq!(edges[..], [0, 200, 400, 800, 1000]);
    edges.remove(0);
    w.lines[0].initial = false;
    w.lines[0].gaps.push(Span {
        start: 550,
        end: 560,
    });
    let items = run(w, &N81.settings(baud(10.0)));
    let breaks: Vec<_> = (items.iter())
        .map(|i| (i.id, i.end, i.cut, i.status))
        .collect();
    let complete = Some(Status::Complete);
    let at = |t| Id::new(uart::BREAK, t);
    assert_eq!(
        breaks,
        [
            (at(0), Some(200), None, complete),
            (at(400), Some(550), Some(Cut::Gap), complete),
            (at(560), Some(800), None, complete),
            (at(1000), Some(1200), Some(Cut::RecordingEnd), complete),
        ]
    );
    for (k, seen) in [(0, false), (1, true), (2, false), (3, true)] {
        let unseen = (!seen).then_some(uart::UNSEEN);
        assert_eq!(why(&items[k], uart::LASTED), unseen, "break {k}");
        assert_eq!(uart::schema().heading(&items[k]), "Break");
    }
}

/// Every sample of a frame low, but the line high for 2 ticks between two of them: a byte of zeros
/// with a framing error, since the line wasn't low throughout.
#[test]
fn a_frame_read_all_low_is_a_break_only_where_the_line_stayed_low() {
    let w = Wires {
        lines: vec![Line {
            initial: true,
            edges: vec![200, 261, 263, 300],
            gaps: vec![],
        }],
        end: 600,
        reversed: false,
    };
    let items = run(w, &N81.settings(baud(10.0)));
    let kinds: Vec<_> = items.iter().map(|i| (i.id.kind, i.start)).collect();
    assert_eq!(kinds, [(uart::BYTE, 200), (uart::FRAMING, 200)]);
    assert_eq!(data(&items[0]), Some(0));
}

/// A low whose fall wasn't seen counts from where input begins: through a frame's last sample, at
/// 95 ticks, it's a break.
#[test]
fn a_low_from_where_input_begins_is_a_break_once_it_reaches_a_frames_last_sample() {
    let low = |ticks| {
        let w = Wires {
            lines: vec![Line {
                initial: false,
                edges: vec![ticks],
                gaps: vec![],
            }],
            end: 400,
            reversed: false,
        };
        run(w, &N81.settings(baud(10.0)))
    };
    assert!(low(95).is_empty(), "the rest of a byte, or of a low");
    let ids: Vec<Id> = low(96).iter().map(|i| i.id).collect();
    assert_eq!(ids, [Id::new(uart::BREAK, 0)]);
}

/// A byte that a gap or the recording's end cuts `at` ticks after its start, at 10 ticks a bit.
/// Bit k's sample is at 5 + 10 k, and is taken where the input goes past it.
#[test]
fn a_byte_cut_at_any_tick_keeps_what_was_sampled() {
    for parity in ["none", "odd"] {
        let f = Format { parity, ..N81 };
        let after_data = if parity == "none" { 90 } else { 100 };
        let end = after_data + 10;
        for gap in [false, true] {
            for at in 1..end + 20 {
                let mut s = Sender::new(f, 10.0, 12.0);
                s.byte(0xA5);
                let start = s.sent[0].0;
                let mut w = s.wires(60.0);
                if gap {
                    w.lines[0].gaps.push(Span {
                        start: start + at,
                        end: start + at + 200,
                    });
                } else {
                    w.end = start + at;
                }
                let items = run(w, &f.settings(baud(10.0)));
                let case = format!("{parity}, gap {gap}, cut at {at}");
                let [b] = &items[..] else {
                    panic!("{case}: {items:?}")
                };
                let taken = |bit_ends: Tick| at > bit_ends - 5;
                assert_eq!(
                    (b.start, b.end),
                    (start, Some(start + at.min(end))),
                    "{case}"
                );
                assert_eq!(data(b), taken(90).then_some(0xA5), "{case}");
                let bits: Vec<u8> = b.seq(uart::BITS).iter().map(|e| e.value).collect();
                let sampled = (1..=8).filter(|k| taken(10 * k + 10)).count();
                assert_eq!(bits, [1, 0, 1, 0, 0, 1, 0, 1][..sampled], "{case}");
                let unsampled = |ends| (!taken(ends)).then_some(uart::UNSAMPLED);
                assert_eq!(why(b, uart::DATA), unsampled(90), "{case}");
                assert_eq!(why(b, uart::STOP), unsampled(end), "{case}");
                if parity != "none" {
                    assert_eq!(why(b, uart::PARITY), unsampled(after_data), "{case}");
                }
                let (cut, cause) = match gap {
                    true => (Cut::Gap, uart::GAP_CUT),
                    false => (Cut::RecordingEnd, uart::END_CUT),
                };
                assert_eq!(b.cut, (at < end).then_some(cut), "{case}");
                let status = match taken(end) {
                    true => Status::Complete,
                    false => Status::Incomplete(cause),
                };
                assert_eq!(b.status, Some(status), "{case}");
            }
        }
    }
}

/// One stop bit of two read low is a framing error, whether or not the other is recorded.
#[test]
fn a_byte_cut_after_a_low_stop_bit_has_its_framing_error() {
    let mut s = Sender::new(Format { stop: "2", ..N81 }, 10.0, 12.0);
    s.unstopped(0xE9, false);
    s.hold(false, 0.8);
    let items = run_at_ten(&s, 0.0);
    let [b, e] = &items[..] else {
        panic!("{items:?}")
    };
    assert_eq!(value(b, uart::STOP), Some(&Value::Name(uart::STOP_BAD)));
    assert_eq!(b.status, Some(Status::Incomplete(uart::END_CUT)));
    assert_eq!((e.id.kind, e.end, e.cut), (uart::FRAMING, b.end, b.cut));
}

#[test]
fn a_bytes_labels_give_its_character_its_hex_or_both() {
    let schema = uart::schema();
    let labels = |f: Format, v: u16| -> Vec<String> {
        let mut s = Sender::new(f, 10.0, 12.0);
        s.byte(v);
        let i = &run_at_ten(&s, 20.0)[0];
        (schema.labels(i.id.kind).iter())
            .filter(|l| l.applies(i))
            .map(|l| schema.label_text(l, i))
            .collect()
    };
    assert_eq!(labels(N81, 0x68), ["0x68 'h'", "h", "0x68"]);
    assert_eq!(labels(N81, 0x0A)[..2], ["0x0A '\\n'", "\\n"]);
    assert_eq!(labels(N81, 0x0D)[1], "\\r");
    assert_eq!(labels(N81, 0x09)[1], "\\t");
    assert_eq!(labels(N81, 0x1B)[1], "\\x1b");
    assert_eq!(labels(N81, 0x7F)[1], "\\x7f");
    assert_eq!(labels(N81, 0xE9), ["0xE9"], "past ASCII");
    let nine = Format { data: 9, ..N81 };
    assert_eq!(labels(nine, 0x068)[0], "0x68 'h'");
    assert_eq!(labels(nine, 0x168), ["0x68"], "its ninth bit set");
}

/// A byte is often too narrow for an error's two words.
#[test]
fn an_error_has_a_one_word_label_too() {
    let schema = uart::schema();
    let f = Format {
        parity: "even",
        ..N81
    };
    let mut s = Sender::new(f, 10.0, 12.0);
    s.unstopped(0x63, true);
    s.idle(12.0);
    s.unstopped(0x63, false);
    s.hold(false, 1.0);
    s.idle(12.0);
    let items = run_at_ten(&s, 20.0);
    for (kind, want) in [
        (uart::PARITY_WRONG, ["Parity wrong", "Parity"]),
        (uart::FRAMING, ["Framing error", "Framing"]),
    ] {
        let [e] = of(&items, kind)[..] else {
            panic!("{:#?}", full(&items));
        };
        let labels: Vec<String> = (schema.labels(kind).iter())
            .map(|l| schema.label_text(l, e))
            .collect();
        assert_eq!(labels, want);
    }
}

/// Everything a line can hold, at 8.68 ticks a bit: bytes spaced, back to back and early; framing
/// and parity errors, one framing error with the line low past its byte's end; glitches; breaks, one
/// from inside a byte; gaps in a byte, in a break and in an idle; and an end inside a byte. Enough
/// comes before the first gap to measure it.
fn session() -> (Format, Wires) {
    let f = Format {
        parity: "even",
        ..N81
    };
    let mut s = Sender::new(f, 8.68, 3.0);
    s.text("doubtful");
    s.idle(14.0);
    s.text("known\n");
    s.text(&words(&mut fastrand::Rng::with_seed(7), 30));
    s.idle(1.7);
    s.unstopped(0x63, true);
    s.idle(1.0);
    s.unstopped(0x0F, false);
    s.hold(false, 25.0);
    s.idle(2.0);
    s.hold(false, 0.4);
    s.idle(0.3);
    s.text("after");
    let in_byte = s.at as Tick - 40;
    s.idle(12.0);
    s.bit *= 0.97;
    s.text("early early");
    s.bit = 8.68;
    s.hold(false, 40.0);
    let in_break = s.at as Tick - 100;
    s.idle(30.0);
    let in_idle = s.at as Tick - 60;
    s.unstopped(0x81, false);
    s.hold(false, 3.0);
    s.idle(9.0);
    s.text("end");
    let mut w = s.wires(-3.0);
    w.lines[0].gaps = [(in_byte, 25), (in_break, 30), (in_idle, 5)]
        .map(|(start, n)| Span {
            start,
            end: start + n,
        })
        .to_vec();
    (f, w)
}

/// The settings a line of `f` is measured with.
fn measuring(f: Format) -> Vec<(&'static str, Setting)> {
    // A rate no line here runs at, as it isn't used.
    let mut settings = f.settings(Setting::Int(9_600));
    settings.push(("measure", Setting::Flag(true)));
    settings
}

/// The settings the session is read with: its rate given, or measured.
fn session_settings(f: Format, measured: bool) -> Vec<(&'static str, Setting)> {
    match measured {
        true => measuring(f),
        false => f.settings(baud(8.68)),
    }
}

/// Every item and loss of the session, at most `most` ticks of its edges a read.
fn session_read(measured: bool, most: usize) -> (Vec<String>, Vec<Span>) {
    let (f, w) = session();
    let (mut h, a) = host(w, &session_settings(f, measured), most);
    h.run_until(|_| false).unwrap();
    fits_its_rows(&h, a);
    (full(&items_of(&h, a)), h.lost(a).to_vec())
}

#[test]
fn how_much_is_read_at_a_time_does_not_change_the_output() {
    for measured in [false, true] {
        let want = session_read(measured, usize::MAX);
        assert_eq!(want.1.len(), 3, "each gap is lost input");
        for kind in 0..6 {
            let of_kind = format!("kind: KindId({kind})");
            assert!(want.0.iter().any(|i| i.contains(&of_kind)), "kind {kind}");
        }
        for most in [1, 2, 3, 7, 40, 100] {
            let got = session_read(measured, most);
            assert_eq!(got, want, "{most} ticks a read, measured {measured}");
        }
    }
}

/// `w` read at most `most` ticks of its edges at a time, and restored from its state after every
/// `every`th step; and the states it wrote.
fn restored(
    w: Wires,
    settings: &[(&str, Setting)],
    most: usize,
    every: usize,
) -> (Host, AnalysisId, Vec<Vec<u8>>) {
    let (mut h, a) = host(w, settings, most);
    let written = run_restored(&mut h, a, every).remove(0);
    (h, a, written)
}

#[test]
fn a_state_restored_at_any_step_decodes_the_rest_as_an_unbroken_run_does() {
    for measured in [false, true] {
        let (want, _) = session_read(measured, usize::MAX);
        let (f, w) = session();
        let settings = session_settings(f, measured);
        for (most, every) in [(1, 1), (3, 1), (20, 1), (20, 3), (256, 1)] {
            let (h, a, written) = restored(w.clone(), &settings, most, every);
            let case = format!("{most} ticks a read, every {every}, measured {measured}");
            assert_eq!(full(&items_of(&h, a)), want, "{case}");
            let longest = written.iter().map(Vec::len).max();
            assert!(longest.is_some_and(|n| n < 80), "{case}: {longest:?} bytes");
        }
    }
}

#[test]
fn a_cut_short_long_or_changed_state_is_refused_or_restores_without_a_panic() {
    for measured in [false, true] {
        let (f, w) = session();
        let (h, a, written) = restored(w, &session_settings(f, measured), 1, 1);
        // Picks among them that hold a break and a rate being found as well as those at the ends.
        for some in written.chunks(written.len() / 12) {
            let restorer = contract::run::frames::<Uart>().restorer;
            refuses_broken_states(&restorer, h.settings(a), some);
        }
    }
}

/// Traffic with an idle now and then, a few breaks among it, over about 1.6 million ticks.
fn long_line() -> (Sender, Wires) {
    let mut r = fastrand::Rng::with_seed(3);
    let mut s = Sender::new(N81, 86.8, 20.0);
    for k in 1..=1500 {
        s.byte(r.u16(..256));
        if k % 40 == 0 {
            s.idle(12.0 + r.f64() * 9.0);
        }
        if k % 500 == 0 {
            s.hold(false, 25.0);
            s.idle(15.0);
        }
    }
    let w = s.wires(5.0);
    (s, w)
}

fn meets(i: &Item, s: Span) -> bool {
    i.start < s.end && i.end.is_none_or(|e| e > s.start)
}

/// An item but for its elements, of which a store keeps those that meet its window.
fn bare(i: &Item) -> String {
    let mut i = i.clone();
    i.seqs.clear();
    format!("{i:?}")
}

#[test]
fn an_exact_window_gives_the_items_the_pass_does() {
    let (_, w) = long_line();
    for settings in [N81.settings(baud(86.8)), measuring(N81)] {
        let whole = read(w.clone(), &settings);
        let (mut h, a) = host(w.clone(), &settings, 100);
        h.keep_checkpoints(a, Keeping::new(60_000, 16 << 20))
            .unwrap();
        h.run_until(|_| false).unwrap();
        let mut r = fastrand::Rng::with_seed(4);
        for _ in 0..60 {
            let start = r.i64(0..w.end);
            let window = Span {
                start,
                end: start + r.i64(1..20_000),
            };
            let d = h.derive(a, window).unwrap();
            assert!(!d.provisional);
            assert!(d.restored.is_some() || start < 60_000, "{window:?}");
            h.run_until(|_| false).unwrap();
            let run = h.window_run(d.window, a).unwrap();
            let got: Vec<String> = (run.store().items().values())
                .filter(|i| i.end.is_some() && meets(i, window))
                .map(bare)
                .collect();
            // A break still open at the window's end closes in the pass alone.
            let open: Vec<Id> = (run.store().items().values())
                .filter(|i| i.end.is_none())
                .map(|i| i.id)
                .collect();
            let mut want: Vec<&Item> = (whole.iter())
                .filter(|i| meets(i, window) && !open.contains(&i.id))
                .collect();
            want.sort_by_key(|i| i.id);
            let want: Vec<String> = want.into_iter().map(bare).collect();
            assert_eq!(got, want, "{window:?}");
            h.retire(d.window);
        }
    }
}

/// A line idle but for a byte, with a gap, and one the recording ends in.
fn gapped() -> (Wires, [Span; 2]) {
    let mut s = Sender::new(N81, 10.0, 12.0);
    s.byte(0x55);
    let mut w = s.wires(200.0);
    let gaps = [(500, 1500), (2000, 2500)].map(|(start, end)| Span { start, end });
    w.lines[0].gaps = gaps.to_vec();
    w.end = 2400;
    let to_its_end = Span {
        end: w.end,
        ..gaps[1]
    };
    (w, [gaps[0], to_its_end])
}

#[test]
fn a_gap_is_lost_input_as_far_as_the_recording_goes() {
    let (w, lost) = gapped();
    for most in [1, 3, usize::MAX] {
        let settings = N81.settings(baud(10.0));
        let (mut h, a) = host(w.clone(), &settings, most);
        h.run_until(|_| false).unwrap();
        assert_eq!(h.lost(a), lost, "{most} ticks a read");
    }
}

/// A window that ends inside a gap decodes on to where the gap does, which is where it's declared:
/// settled before, the window would show the gap as an idle line.
#[test]
fn a_window_inside_a_gap_settles_with_the_gap_declared() {
    let (w, lost) = gapped();
    let settings = N81.settings(baud(10.0));
    let (mut h, a) = host(w, &settings, 1);
    h.keep_checkpoints(a, Keeping::new(100, 1 << 20)).unwrap();
    h.run_until(|_| false).unwrap();
    let window = Span {
        start: 700,
        end: 800,
    };
    let d = h.derive(a, window).unwrap();
    h.run_until(|_| false).unwrap();
    let run = h.window_run(d.window, a).unwrap();
    assert_eq!(run.lost(), &lost[..1]);
}

#[test]
fn a_provisional_window_reads_as_the_pass_does_from_its_first_known_start() {
    let (s, w) = long_line();
    let settings = N81.settings(baud(86.8));
    let mut r = fastrand::Rng::with_seed(6);
    for _ in 0..60 {
        let (mut h, a) = host(w.clone(), &settings, 100);
        let start = r.i64(10_000..w.end - 200_000);
        let window = Span {
            start,
            end: start + 200_000,
        };
        let d = h.derive(a, window).unwrap();
        assert!(d.provisional);
        while !h.window_settled(d.window) {
            h.step().unwrap();
        }
        let run = h.window_run(d.window, a).unwrap();
        let items: Vec<Item> = (run.store().items().values())
            .filter(|i| i.start < window.end)
            .cloned()
            .collect();
        let known = (of(&items, uart::BYTE).iter())
            .find(|i| proven(i))
            .map(|i| i.start)
            .expect("an idle in 200,000 ticks");
        let from = |all: Vec<(Tick, Option<u16>)>| -> Vec<(Tick, Option<u16>)> {
            (all.into_iter())
                .filter(|&(at, _)| (known..window.end).contains(&at))
                .collect()
        };
        assert_eq!(from(bytes(&items)), from(sent(&s)), "{window:?}");
    }
}

/// Edges anywhere, gaps among them and an end anywhere, read at rates from far too fast to far too
/// slow for them.
#[test]
fn random_wires_read_the_same_however_much_is_read_at_a_time() {
    let mut kinds = [0; 6];
    for seed in 0..3_000 {
        let mut r = fastrand::Rng::with_seed(seed);
        let mut at = r.i64(1..60);
        let mut edges = vec![];
        for _ in 0..r.usize(0..120) {
            edges.push(at);
            at += match r.u8(..) {
                0..20 => r.i64(1..900),
                _ => r.i64(1..40),
            };
        }
        let end = at + r.i64(0..200);
        let (mut gaps, mut after) = (vec![], 0);
        for _ in 0..r.usize(..3) {
            let start = after + r.i64(0..end);
            let gap = Span {
                start,
                end: start + r.i64(1..200),
            };
            after = gap.end + 1;
            gaps.push(gap);
        }
        let w = Wires {
            lines: vec![Line {
                initial: r.bool(),
                edges,
                gaps,
            }],
            end,
            reversed: false,
        };
        let f = Format {
            data: r.u32(5..=9),
            parity: PARITIES[r.usize(..5)],
            stop: ["1", "1.5", "2"][r.usize(..3)],
            msb_first: r.bool(),
            inverted: r.bool(),
        };
        let rate = match r.u8(0..8) {
            0 => Setting::Int(1),
            1 => Setting::Int(1_000_000_000),
            _ => baud([1.7, 3.33, 8.68, 20.0][r.usize(..4)]),
        };
        let mut settings = f.settings(rate);
        settings.push(("measure", Setting::Flag(r.u8(0..4) == 0)));
        let read = |most| {
            let (mut h, a) = host(w.clone(), &settings, most);
            h.run_until(|_| false).unwrap();
            assert_eq!(h.stopped(a), None, "seed {seed}, {most} ticks a read");
            fits_its_rows(&h, a);
            (items_of(&h, a), h.lost(a).to_vec())
        };
        let (items, lost) = read(usize::MAX);
        let most = r.usize(1..30);
        let (got, got_lost) = read(most);
        assert_eq!(full(&got), full(&items), "seed {seed}, {most} ticks a read");
        assert_eq!(got_lost, lost, "seed {seed}");
        items
            .iter()
            .for_each(|i| kinds[usize::from(i.id.kind.0)] += 1);
    }
    assert!(kinds.iter().all(|&n| n > 100), "{kinds:?}");
}

/// What each `rate` item reads as: its heading, and why its rate is unknown where it is.
fn rates(items: &[Item]) -> Vec<(String, Option<String>)> {
    let schema = uart::schema();
    (of(items, uart::RATE).iter())
        .map(|i| {
            let why = why(i, uart::RATE_BAUD);
            let why = why.map(|r| schema.reasons[usize::from(r.0)].to_string());
            (schema.heading(i), why)
        })
        .collect()
}

const WORDS: [&str; 11] = [
    "boot",
    "ok",
    "error:",
    "adc=1234",
    "temp 23.5",
    "\r\n",
    "AT+CGMI",
    "[INFO]",
    " ",
    "0x00FF",
    ", ",
];

/// `n` bytes of a console's words.
fn words(r: &mut fastrand::Rng, n: usize) -> String {
    let mut text = String::new();
    while text.len() < n {
        text += WORDS[r.usize(..WORDS.len())];
        text.push(' ');
    }
    text.truncate(n);
    text
}

/// `n` bytes of words sent in `f`, `bit` ticks a bit, after an idle.
fn console(f: Format, bit: f64, n: usize) -> Sender {
    let mut s = Sender::new(f, bit, 12.0);
    s.text(&words(&mut fastrand::Rng::with_seed(1), n));
    s
}

#[test]
fn a_rate_item_says_what_its_bytes_are_read_at_or_why_none_are() {
    let slow = 1e9 / 115_200.0;
    let given = |rate: Setting| N81.settings(rate);
    let say = |s: &Sender, settings: &[(&str, Setting)]| {
        let said = rates(&read(s.wires(20.0), settings));
        let [one] = &said[..] else { panic!("{said:?}") };
        one.clone()
    };
    let known = |s: &Sender, settings: &[(&str, Setting)], want: &str| {
        assert_eq!(say(s, settings), (want.to_owned(), None));
    };
    let console = |bit, n| console(N81, bit, n);
    let whole = Setting::Int(115_200);
    known(
        &console(slow, 40),
        &given(whole.clone()),
        "115,200 baud, given",
    );
    // The line's own rate, 3% above and below the one given.
    known(
        &console(1e9 / 118_656.0, 40),
        &given(whole.clone()),
        "115,200 baud, given; line runs at 118,656",
    );
    known(
        &console(1e9 / 111_744.0, 40),
        &given(whole.clone()),
        "115,200 baud, given; line runs at 111,744",
    );
    // A line read at a rate that isn't its own gives bytes with framing errors, and others that look
    // right, in the falls of which it would seem to run at a third rate.
    for (own, rate) in [(1_000_000, 921_600), (125_000, 115_200), (250_000, 230_400)] {
        for seed in 0..20 {
            let mut r = fastrand::Rng::with_seed(seed);
            let mut s = Sender::new(N81, 1e9 / f64::from(own), 12.0);
            for _ in 0..60 {
                s.byte(r.u8(..).into());
                s.idle(r.u8(..3).into());
            }
            let items = read(s.wires(20.0), &given(Setting::Int(rate)));
            assert!(!of(&items, uart::FRAMING).is_empty());
            let said = &rates(&items)[0].0;
            assert!(said.ends_with(" baud, given"), "{said}");
        }
    }
    // Recorded from inside a byte, at about its rate, its first bytes can have framing errors too,
    // before one's start is certain.
    let bit = 1e9 / 118_656.0;
    let mut late = Sender::new(N81, bit, 0.0);
    late.text("boot ok ");
    late.idle(20.0);
    late.text(&words(&mut fastrand::Rng::with_seed(1), 40));
    let late = late.wires(20.0);
    let mut misframed = 0;
    for k in 0..10 {
        let from = ((f64::from(k) + 0.5) * bit) as Tick;
        let items = read(from_tick(&late, from), &given(whole.clone()));
        misframed += usize::from(!of(&items, uart::FRAMING).is_empty());
        let said = &rates(&items)[0].0;
        assert_eq!(said, "115,200 baud, given; line runs at 118,656");
    }
    assert!(misframed > 0);
    let teletype = Setting::Decimal(Decimal::parse("45.45").unwrap());
    known(
        &console(1e9 / 45.45, 40),
        &given(teletype),
        "45.45 baud, given",
    );
    known(
        &console(slow, 60),
        &measuring(N81),
        "115,200 baud, measured",
    );
    // At 8.68 ticks a bit, a byte's falls say its rate to 2%.
    known(
        &console(8.68, 60),
        &measuring(N81),
        "116,000,000 baud, measured",
    );

    let unread = |s: &Sender, settings: &[(&str, Setting)], reason: &str| {
        let want = "No usable baud rate: bytes not decoded".to_owned();
        assert_eq!(say(s, settings), (want, Some(reason.to_owned())));
        assert!(run(s.wires(20.0), settings).is_empty(), "{reason}");
    };
    unread(
        &console(1.9, 40),
        &given(baud(1.9)),
        "the rate given leaves fewer than 2 ticks a bit, so capture faster",
    );
    // 30 Mbaud at 100 MS/s.
    unread(
        &console(10.0 / 3.0, 60),
        &measuring(N81),
        "the line has fewer than 4 ticks a bit, so capture faster or give the rate",
    );
    let mut same = Sender::new(N81, slow, 12.0);
    (0..60).for_each(|_| same.byte(0x55));
    unread(
        &same,
        &measuring(N81),
        "no one rate fits the line in this format, so check the format or give the rate",
    );
    unread(
        &console(slow, 7),
        &measuring(N81),
        "too little of the line comes before a gap or the recording's end to measure it, so give the \
         rate",
    );
    for settings in [given(Setting::Int(115_200)), measuring(N81)] {
        let items = read(Ticked(console(slow, 40).wires(20.0), None), &settings);
        let why = "the recording doesn't say how long a tick is".to_owned();
        assert_eq!(rates(&items)[0].1, Some(why));
        assert_eq!(items.len(), 1, "and nothing is decoded");
    }
}

/// A source that gives no more than 1,000 ticks a read, though nothing happens in them.
#[derive(Clone)]
struct Slow(Wires);

impl Source for Slow {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        cancel: &AtomicBool,
    ) -> Result<Option<Window>, SourceError> {
        self.0.window(from, upto.min(from + 1_000), most, cancel)
    }
    fn binding(&self) -> Binding {
        self.0.binding()
    }
    fn ports(&self) -> Vec<bool> {
        self.0.ports()
    }
    fn tick(&self) -> Option<TickLength> {
        self.0.tick()
    }
}

/// A fall is surely a start bit's after a high longer than 7.5 bits: inside a frame of 8 data bits,
/// a fall ends one of 7 at most.
#[test]
fn a_start_is_proven_by_a_high_longer_than_any_inside_a_frame() {
    for (high, proven) in [(75, false), (76, true)] {
        let fall = 40 + high;
        let line = Line {
            edges: vec![40, fall, fall + 90],
            ..Line::default()
        };
        let w = Wires {
            lines: vec![line],
            end: fall + 200,
            reversed: false,
        };
        let items = run(w, &N81.settings(baud(10.0)));
        let start = why(of(&items, uart::BYTE)[0], uart::START);
        let doubt = (!proven).then_some(uart::DOUBTFUL);
        assert_eq!(start, doubt, "high for {high} ticks");
    }
}

/// How far a view says it has decoded goes on over a line nothing is read from, though it's low.
#[test]
fn a_line_not_read_settles_as_it_goes() {
    let w = Slow(Wires {
        lines: vec![Line::default()],
        end: 100_000,
        reversed: false,
    });
    let (mut h, a) = host(w, &N81.settings(baud(1.0)), usize::MAX);
    h.run_until(|h| h.settled(a) > 50_000).unwrap();
    assert!((50_000..60_000).contains(&h.settled(a)), "{}", h.settled(a));
}

/// A line sent on whole ticks at two ticks a bit reads at exactly that rate, and none does at any
/// fewer.
#[test]
fn a_rate_is_read_at_two_ticks_a_bit_and_no_fewer() {
    let s = console(N81, 2.0, 40);
    let at = |rate| read(s.wires(20.0), &N81.settings(Setting::Int(rate)));
    assert!(reads(
        &run(s.wires(20.0), &N81.settings(Setting::Int(500_000_000))),
        &s
    ));
    let too_fast = at(505_000_000);
    assert_eq!(why(&too_fast[0], uart::RATE_BAUD), Some(uart::TOO_FAST));
}

#[test]
fn a_rate_item_closes_after_32_bytes_breaks_and_glitches_and_one_comes_after_each_gap() {
    let mut s = Sender::new(N81, 10.0, 12.0);
    s.hold(false, 20.0);
    s.idle(12.0);
    s.hold(false, 0.3);
    s.idle(12.0);
    s.text(&"x".repeat(29));
    let last = s.at as Tick;
    s.byte(b'y'.into());
    s.text(&"x".repeat(10));
    s.idle(12.0);
    let gap = s.at as Tick;
    s.idle(12.0);
    s.text("after");
    let mut w = s.wires(20.0);
    w.lines[0].gaps.push(Span {
        start: gap,
        end: gap + 30,
    });
    let after = s.sent[40].0;
    let items = read(w.clone(), &N81.settings(baud(10.0)));
    let spans: Vec<_> = (of(&items, uart::RATE).iter())
        .map(|i| (i.id, i.end, i.cut))
        .collect();
    assert_eq!(
        spans,
        [
            // A break, a glitch and 30 bytes: to the end of the last of them.
            (Id::new(uart::RATE, 120), Some(last + 100), None),
            (
                Id::new(uart::RATE, after),
                Some(w.end),
                Some(Cut::RecordingEnd)
            ),
        ]
    );
    // Where nothing is decoded, each covers all its stretch that has edges.
    let items = read(w.clone(), &N81.settings(Setting::Int(1_000_000_000)));
    let spans: Vec<_> = items.iter().map(|i| (i.id, i.end, i.cut)).collect();
    assert_eq!(
        spans,
        [
            (Id::new(uart::RATE, 120), Some(gap), Some(Cut::Gap)),
            (
                Id::new(uart::RATE, after),
                Some(w.end),
                Some(Cut::RecordingEnd)
            ),
        ]
    );
}

/// A rate as an item says it, and the size of the last place it's given to: the largest of 1, 2, 5,
/// 10 and so on it's a multiple of.
fn said(i: &Item, f: FieldId) -> Option<(f64, f64)> {
    let Some(Value::Text(t)) = value(i, f) else {
        return None;
    };
    let rate: f64 = t.replace(',', "").parse().unwrap();
    let hundredths = (rate * 100.0).round() as u64;
    let steps = (0..14).flat_map(|k| [1, 2, 5].map(|n| n * 10u64.pow(k)));
    let step = steps.filter(|&n| hundredths.is_multiple_of(n)).max()?;
    Some((rate, step as f64 / 100.0))
}

/// The rate the bytes run at shows where they surely run at another than the one given, and it and a
/// measured one are as far off as their last place at the most, and half as much again. Bytes sent on
/// whole ticks have every edge rounded the same way.
#[test]
fn a_rate_said_is_right_to_its_last_place() {
    let mut said_elsewhere = 0;
    for bit in [
        2.17,
        10.0 / 3.0,
        4.34,
        8.68,
        10.0,
        26.04,
        86.8,
        868.05,
        8680.56,
        104_166.7,
    ] {
        for off in [0.0, 0.0001, 0.001, 0.01, -0.03] {
            if f64::abs(off) >= tolerance(N81, bit) {
                continue;
            }
            for (seed, on_ticks) in [(0, false), (1, false), (2, true), (3, true)] {
                let mut r = fastrand::Rng::with_seed(seed);
                let mut s = Sender::new(N81, bit * (1.0 + off), 12.0);
                s.at += r.f64();
                for b in words(&mut r, 60).bytes() {
                    s.byte(b.into());
                    if on_ticks {
                        s.at = s.at.ceil();
                    }
                }
                let real = 1e9 / s.bit;
                let case = format!("{bit} ticks a bit, {off} off, on ticks {on_ticks}");
                let right = |(rate, step): (f64, f64)| {
                    assert!(
                        (rate - real).abs() <= 1.5 * step,
                        "{case}: {rate}, not {real}"
                    );
                };
                let items = read(s.wires(20.0), &N81.settings(baud(bit)));
                let elsewhere = said(of(&items, uart::RATE)[0], uart::RATE_RUNS_AT);
                assert!(off != 0.0 || elsewhere.is_none(), "{case}: {elsewhere:?}");
                if f64::abs(off) == 0.03 {
                    assert!(elsewhere.is_some(), "{case}");
                }
                said_elsewhere += usize::from(elsewhere.is_some());
                elsewhere.into_iter().for_each(right);
                if s.bit >= 4.0 {
                    let items = read(s.wires(20.0), &measuring(N81));
                    right(said(of(&items, uart::RATE)[0], uart::RATE_BAUD).expect(&case));
                }
            }
        }
    }
    assert!(said_elsewhere > 50, "{said_elsewhere}");
}

/// A frame that begins on a data bit runs on into the idle after its byte and the byte after that,
/// whose falls lie at no whole number of bits: they say nothing of the rate.
#[test]
fn bytes_framed_on_a_data_bit_say_nothing_of_the_rate() {
    let mut s = Sender::new(N81, 1000.0, 0.0);
    for b in words(&mut fastrand::Rng::with_seed(8), 45).bytes() {
        s.byte(b.into());
        s.idle(0.4);
    }
    let line = s.wires(0.0);
    let mut wrong = 0;
    for from in (100..20_000).step_by(300) {
        let line = from_tick(&line, from);
        let items = read(line, &N81.settings(baud(1000.0)));
        wrong += usize::from(bytes(&items)[0].0 + from != s.sent[(from / 10_400 + 1) as usize].0);
        let rate = of(&items, uart::RATE)[0];
        assert_eq!(value(rate, uart::RATE_RUNS_AT), None, "from {from}");
    }
    assert!(wrong > 30, "{wrong} begin on a data bit");
}

/// A line measured reads as at its rate given, from its first byte: those held to measure it too.
#[test]
fn a_measured_line_reads_as_it_does_at_its_rate_given() {
    let mut formats = vec![N81];
    for (data, parity, stop) in [
        (7, "even", "1"),
        (7, "odd", "2"),
        (8, "even", "2"),
        (9, "none", "1"),
    ] {
        formats.push(Format {
            data,
            parity,
            stop,
            ..N81
        });
    }
    formats.push(Format {
        parity: "mark",
        msb_first: true,
        inverted: true,
        ..N81
    });
    for f in formats {
        for bit in [1e9 / 115_200.0, 86.8, 8.68, 4.34] {
            let s = console(f, bit, 80);
            let measured = run(s.wires(20.0), &measuring(f));
            assert!(reads(&measured, &s), "{f:?} at {bit} ticks a bit");
            assert!(measured.iter().all(proven), "{f:?}");
        }
    }
    // And one that starts inside a byte, at a low and at a high, a break and a glitch among its first
    // bytes.
    let mut s = Sender::new(N81, 1000.0, 0.0);
    s.text("mid");
    s.hold(false, 20.0);
    s.idle(3.0);
    s.hold(false, 0.3);
    s.idle(9.0);
    s.text(&words(&mut fastrand::Rng::with_seed(2), 90));
    for from in [2_500, 3_500] {
        let w = from_tick(&s.wires(20.0), from);
        let given = run(w.clone(), &N81.settings(baud(1000.0)));
        assert_eq!(of(&given, uart::BREAK).len(), 1);
        assert_eq!(full(&run(w, &measuring(N81))), full(&given), "from {from}");
    }
}

/// 0x55 over and over is a square wave, which 0x1C three times as fast is too. A whole line of it is
/// tried several times, wherever its idles lie, and never comes out as the other.
#[test]
fn a_line_of_0x55_over_and_over_isnt_measured_as_another() {
    let mut right = 0;
    for seed in 0..100 {
        let mut r = fastrand::Rng::with_seed(seed);
        let mut s = Sender::new(N81, 26.04, 12.0);
        s.at += r.f64();
        for _ in 0..60 {
            s.byte(0x55);
            if r.u8(..) < 60 {
                s.idle(r.f64() * 6.0);
            }
        }
        let items = read(s.wires(20.0), &measuring(N81));
        match said(of(&items, uart::RATE)[0], uart::RATE_BAUD) {
            None => assert_eq!(items.len(), 1),
            Some(_) => {
                assert!(
                    reads(&run(s.wires(20.0), &measuring(N81)), &s),
                    "seed {seed}"
                );
                right += 1;
            }
        }
    }
    assert!((1..100).contains(&right), "{right} of 100 measured");
}

#[test]
fn a_gap_before_a_line_is_measured_starts_measuring_again() {
    // Too few bytes, then enough of them; and enough of them before the gap as well.
    for before in [6, 80] {
        let mut s = console(N81, 86.8, before);
        s.idle(12.0);
        let gap = s.at as Tick;
        s.idle(12.0);
        s.text(&words(&mut fastrand::Rng::with_seed(3), 80));
        let mut w = s.wires(20.0);
        w.lines[0].gaps.push(Span {
            start: gap,
            end: gap + 100,
        });
        let items = read(w, &measuring(N81));
        let said = of(&items, uart::RATE);
        assert_eq!(said.len(), 2, "{before} bytes");
        let first = (before < 8).then_some(uart::TOO_LITTLE);
        assert_eq!(why(said[0], uart::RATE_BAUD), first);
        assert_eq!(why(said[1], uart::RATE_BAUD), None);
        let read = if before < 8 { before } else { 0 };
        assert_eq!(bytes(&items), sent(&s)[read..], "{before} bytes");
    }
}

/// Its first bytes are at another rate, so its first try finds none. A later one does wherever the
/// input stops, after a rise as after a fall, and whichever the line's first edge is.
#[test]
fn a_line_is_measured_at_whichever_edge_it_stops() {
    let mut s = console(N81, 40.0, 12);
    s.idle(3.0);
    s.bit = 86.8;
    s.text(&words(&mut fastrand::Rng::with_seed(7), 60));
    // Before the first start bit, at 480, and inside it.
    for from in [100, 500] {
        for edges in 230..260 {
            let mut w = from_tick(&s.wires(0.0), from);
            w.end = w.lines[0].edges[edges];
            w.lines[0].edges.truncate(edges);
            let items = read(w, &measuring(N81));
            let rate = of(&items, uart::RATE)[0];
            let why = why(rate, uart::RATE_BAUD);
            assert_eq!(why, None, "from {from}, after {edges} edges");
        }
    }
}

#[test]
fn a_rate_that_changes_once_measured_isnt_measured_again() {
    let mut s = console(N81, 86.8, 80);
    let measured = s.sent.len();
    s.bit = 40.0;
    s.text(&words(&mut fastrand::Rng::with_seed(4), 80));
    let items = read(s.wires(20.0), &measuring(N81));
    assert_eq!(of(&items, uart::RATE).len(), 1);
    assert_eq!(bytes(&items)[..measured], sent(&s)[..measured]);
    let errors = of(&items, uart::FRAMING);
    assert!(errors.len() > 5, "{} framing errors", errors.len());
    assert!(errors.iter().all(|e| e.start >= s.sent[measured].0));
}

/// 7E1's frames are as long as 8N1's, so they measure right and read as the 8 bits on the line, the
/// parity bit the highest. 8E1's are longer, and no rate frames them.
#[test]
fn a_line_of_another_format_measures_right_or_not_at_all() {
    for bit in [86.8, 8.68] {
        let s = console(
            Format {
                data: 7,
                parity: "even",
                ..N81
            },
            bit,
            80,
        );
        let items = read(s.wires(20.0), &measuring(N81));
        assert_eq!(why(of(&items, uart::RATE)[0], uart::RATE_BAUD), None);
        let with_parity: Vec<_> = (s.sent.iter())
            .map(|&(at, v)| (at, Some(v | (v.count_ones() as u16 % 2) << 7)))
            .collect();
        assert_eq!(bytes(&items), with_parity);
        let s = console(
            Format {
                parity: "even",
                ..N81
            },
            bit,
            80,
        );
        let items = read(s.wires(20.0), &measuring(N81));
        assert_eq!(why(&items[0], uart::RATE_BAUD), Some(uart::NO_FIT));
        assert_eq!(items.len(), 1);
    }
}

/// A line no rate fits, over 1,632 edges and more: the 16th try is the last, and bytes a rate would
/// fit after it aren't read. None of the edges it looks at are its state's to hold.
#[test]
fn measuring_gives_up_after_its_last_try_and_holds_none_of_its_edges() {
    let odd = Format {
        parity: "even",
        ..N81
    };
    let edges = |n| console(odd, 8680.56, n).edges.len();
    let fewest = (1..).find(|&n| edges(n) >= 1632).unwrap();
    for (bytes_before, given_up) in [(fewest + 1, true), (fewest / 2, false)] {
        let mut s = console(odd, 8680.56, bytes_before);
        s.idle(20.0);
        s.f = N81;
        s.text(&words(&mut fastrand::Rng::with_seed(5), 300));
        let (h, a, written) = restored(s.wires(20.0), &measuring(N81), 100, 1);
        let items = items_of(&h, a);
        let longest = written.iter().map(Vec::len).max().unwrap();
        assert!(longest < 80, "{longest} bytes");
        let rate = of(&items, uart::RATE)[0];
        match given_up {
            true => {
                assert_eq!(why(rate, uart::RATE_BAUD), Some(uart::NO_FIT));
                assert_eq!((items.len(), rate.cut), (1, Some(Cut::RecordingEnd)));
            }
            false => {
                assert_eq!(why(rate, uart::RATE_BAUD), None);
                assert_eq!(bytes(&items)[bytes_before + 20..].len(), 280);
            }
        }
    }
}

/// No decoder leaves a state of more tries than it makes, but a file may hold one: it gives up at its
/// next.
#[test]
fn a_state_of_more_tries_than_it_makes_gives_up() {
    let odd = Format {
        parity: "even",
        ..N81
    };
    let (mut h, a) = host(console(odd, 86.8, 300).wires(20.0), &measuring(N81), 30);
    let (at, observed, mut state) = loop {
        h.step().unwrap();
        if let Ok(state) = h.checkpoint_data(a) {
            break state;
        }
    };
    // It ends with no break, a rate sought after no tries yet, and a rate item still to come.
    let bytes = &mut state.analyses[0].decoder;
    let n = bytes.len();
    assert_eq!(bytes[n - 4..], [0, 1, 0, 0]);
    bytes[n - 2] = u8::MAX;
    let cut = h.checkpoint_from_data(a, at, observed, &state).unwrap();
    h.restore(&cut).unwrap();
    h.run_until(|_| false).unwrap();
    assert_eq!(h.stopped(a), None);
    let items = items_of(&h, a);
    assert_eq!(why(&items[0], uart::RATE_BAUD), Some(uart::NO_FIT));
}

/// A window ahead of the pass can't measure what the recording's start would: it says so, and
/// decodes nothing.
#[test]
fn a_window_ahead_of_the_pass_isnt_measured_yet() {
    let (_, w) = long_line();
    let (mut h, a) = host(w, &measuring(N81), 100);
    let window = Span {
        start: 400_000,
        end: 500_000,
    };
    let d = h.derive(a, window).unwrap();
    assert!(d.provisional);
    while !h.window_settled(d.window) {
        h.step().unwrap();
    }
    let run = h.window_run(d.window, a).unwrap();
    let items: Vec<Item> = run.store().items().values().cloned().collect();
    assert_eq!(items.len(), 1);
    assert_eq!(why(&items[0], uart::RATE_BAUD), Some(uart::NOT_YET));
}

/// A window at a given rate starts at no start of the line's, so only the gaps in it have an item.
#[test]
fn a_window_ahead_of_the_pass_has_the_passs_rate_items_alone() {
    let (_, mut w) = long_line();
    let gap = Span {
        start: 450_000,
        end: 450_500,
    };
    w.lines[0].gaps.push(gap);
    let settings = N81.settings(baud(86.8));
    let of_pass = read(w.clone(), &settings);
    let (mut h, a) = host(w, &settings, 100);
    let window = Span {
        start: 400_000,
        end: 500_000,
    };
    let d = h.derive(a, window).unwrap();
    while !h.window_settled(d.window) {
        h.step().unwrap();
    }
    let run = h.window_run(d.window, a).unwrap();
    let ids: Vec<Id> = (run.store().items().keys())
        .filter(|id| id.kind == uart::RATE)
        .copied()
        .collect();
    let [_, after] = of(&of_pass, uart::RATE)[..] else {
        panic!("one from the start and one after the gap")
    };
    assert_eq!(ids, [after.id]);
}
