//! A UART's line on synthetic wires: the bytes and starts expected are the ones the sender was told
//! to send.

mod common;

use common::uart_wire::{Format, N81, PARITIES, Sender, baud, from_tick};
use common::*;
use escapement_tickwave_decode::{
    AnalysisId, Binding, Cut, FieldId, Host, HostOptions, Id, InputSpec, Item, Keeping, KindId,
    Observation, Reason, Setting, Source, SourceError, Span, Status, Tick, TickLength, Value,
    Window, name,
};
use escapement_tickwave_decoders::uart::{self, Uart};
use std::sync::atomic::AtomicBool;

const ALL: Span = Span {
    start: Tick::MIN,
    end: Tick::MAX,
};

fn host(
    options: HostOptions,
    source: impl Source + 'static,
    settings: &[(&str, Setting)],
    window: Tick,
) -> (Host, AnalysisId) {
    let mut h = Host::new(options);
    let source = InputSpec::Wire {
        source: Box::new(source),
        local: None,
    };
    let a = (h.add(
        name("uart"),
        uart::definition(),
        source,
        Uart::factory(window),
        settings,
        vec![ALL],
    ))
    .unwrap();
    (h, a)
}

/// What an analysis gave, in order.
fn items_of(h: &Host, a: AnalysisId) -> Vec<Item> {
    let mut items: Vec<Item> = h.store(a).items().values().cloned().collect();
    items.sort_by_key(|i| (i.start, i.id));
    items
}

fn run(source: impl Source + 'static, settings: &[(&str, Setting)]) -> Vec<Item> {
    let (mut h, a) = host(HostOptions::default(), source, settings, 1 << 20);
    h.run_until(|_| false).unwrap();
    fits_its_rows(&h, a);
    items_of(&h, a)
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
        &run(Ticked(wires.clone(), at(1, 50_000_000)), &settings),
        &s
    ));
    assert!(
        run(Ticked(wires, None), &settings).is_empty(),
        "nothing where the source doesn't say how long a tick is"
    );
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

/// Back-to-back text has a low bit in every byte, its last data bit, so no high in it is as long as
/// a byte's data: wherever a capture starts in it, what's read may be framed on a data bit.
#[test]
fn a_capture_from_inside_a_line_that_never_idles_marks_every_byte() {
    let text = "ITM on SWO, one 8N1 line with no pause: 0123456789 abcdefg.\n".repeat(3);
    for (bit, off) in [
        (1e9 / 30e6, 0.0),
        (8.68, 0.03),
        (8.68, -0.03),
        (10.0 / 3.0, 0.0),
    ] {
        let mut s = Sender::new(N81, bit, 0.0);
        s.text(&text);
        let line = s.wires(0.0);
        let settings = N81.settings(baud(bit * (1.0 + off)));
        let mut wrong = 0;
        for from in 1..(20.0 * bit) as Tick {
            let items = run(from_tick(&line, from), &settings);
            let read = of(&items, uart::BYTE);
            assert!(read.len() > 150, "{} bytes from {from}", read.len());
            for b in &read {
                assert_eq!(why(b, uart::START), Some(uart::DOUBTFUL), "from {from}");
            }
            let real = sent(&s);
            wrong += (bytes(&items).iter())
                .filter(|&&(at, v)| v.is_some() && !real.contains(&(at + from, v)))
                .count();
        }
        assert!(wrong > 0, "some start framed bytes on a data bit");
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

/// A line that falls at tick 200 and rises `low` ticks later, at 10 ticks a bit.
fn one_low(low: Tick) -> Vec<Item> {
    let w = Wires {
        lines: vec![Line {
            initial: true,
            edges: vec![200, 200 + low],
            gaps: vec![],
        }],
        end: 600,
        reversed: false,
    };
    run(w, &N81.settings(baud(10.0)))
}

#[test]
fn a_low_is_a_glitch_a_byte_or_a_break_by_the_samples_it_reaches() {
    let one = |low, kind| {
        let items = one_low(low);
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

/// A line held low from inside a byte: the byte with its framing error, and once the low has
/// lasted through a frame's last sample, a break from the byte's last fall.
#[test]
fn a_break_that_begins_inside_a_byte_starts_at_its_last_fall() {
    let mut s = Sender::new(N81, 10.0, 12.0);
    s.unstopped(0x0F, false);
    s.hold(false, 20.0);
    s.idle(12.0);
    let items = run_at_ten(&s, 0.0);
    let kinds: Vec<_> = items.iter().map(|i| (i.id.kind, i.start, i.end)).collect();
    // From the end of the fourth data bit, for the other four and 20 more.
    assert_eq!(
        kinds,
        [
            (uart::BYTE, 120, Some(220)),
            (uart::FRAMING, 120, Some(220)),
            (uart::BREAK, 170, Some(410)),
        ]
    );
    assert_eq!(data(&items[0]), Some(0x0F));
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
    assert_eq!(labels(N81, 0x68), ["0x68 'h'", "'h'", "h", "0x68"]);
    assert_eq!(labels(N81, 0x0A)[1..3], ["'\\n'", "\\n"]);
    assert_eq!(labels(N81, 0x0D)[2], "\\r");
    assert_eq!(labels(N81, 0x09)[2], "\\t");
    assert_eq!(labels(N81, 0x1B)[2], "\\x1b");
    assert_eq!(labels(N81, 0x7F)[2], "\\x7f");
    assert_eq!(labels(N81, 0xE9), ["0xE9"], "past ASCII");
    let nine = Format { data: 9, ..N81 };
    assert_eq!(labels(nine, 0x068)[0], "0x68 'h'");
    assert_eq!(labels(nine, 0x168), ["0x68"], "its ninth bit set");
}

/// Everything a line can hold, at 8.68 ticks a bit: bytes spaced, back to back and early; framing
/// and parity errors; glitches; breaks, one from inside a byte; gaps in a byte, in a break and in
/// an idle; and an end inside a byte.
fn session() -> (Format, Wires) {
    let f = Format {
        parity: "even",
        ..N81
    };
    let mut s = Sender::new(f, 8.68, 3.0);
    s.text("doubtful");
    s.idle(14.0);
    s.text("known\n");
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
    s.hold(false, 1.0);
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

/// Every item and loss of the session with these options, in windows of `window` ticks.
fn session_read(options: HostOptions, window: Tick) -> (Vec<String>, Vec<Span>) {
    let (f, w) = session();
    let (mut h, a) = host(options, w, &f.settings(baud(8.68)), window);
    h.run_until(|_| false).unwrap();
    fits_its_rows(&h, a);
    (full(&items_of(&h, a)), h.lost(a).to_vec())
}

#[test]
fn window_size_does_not_change_the_output() {
    let want = session_read(HostOptions::default(), 1 << 20);
    assert_eq!(want.1.len(), 3, "each gap is lost input");
    for kind in 0..5 {
        let of_kind = format!("kind: KindId({kind})");
        assert!(want.0.iter().any(|i| i.contains(&of_kind)), "kind {kind}");
    }
    for window in [1, 2, 7, 40, 100, 900] {
        let got = session_read(HostOptions::default(), window);
        assert_eq!(got, want, "windows of {window}");
    }
    // Windows the host ends before or after where they were asked to.
    for (ticks, fill, window) in [(1, 0, 900), (3, 0, 900), (1 << 17, 1, 7), (1 << 17, 20, 7)] {
        let mut options = HostOptions::default();
        (options.window_ticks, options.window_fill) = (ticks, fill);
        let got = session_read(options, window);
        assert_eq!(got, want, "{ticks} ticks a read, filled to {fill}");
    }
}

/// The session in windows of `window` ticks, the decoder swapped every `every`th turn for one
/// restored from its state; and the states it wrote.
fn swapped(window: Tick, every: usize) -> (Host, AnalysisId, Written) {
    let (f, w) = session();
    let written = Written::default();
    let mut h = Host::default();
    let source = InputSpec::Wire {
        source: Box::new(w),
        local: None,
    };
    let factory = swapping(
        Uart::factory(window),
        Uart::restorer(window),
        every,
        &written,
    );
    let settings = f.settings(baud(8.68));
    let a = (h.add(
        name("uart"),
        uart::definition(),
        source,
        factory,
        &settings,
        vec![ALL],
    ))
    .unwrap();
    h.run_until(|_| false).unwrap();
    (h, a, written)
}

#[test]
fn a_state_restored_at_any_turn_decodes_the_rest_as_an_unbroken_run_does() {
    let (want, _) = session_read(HostOptions::default(), 1 << 20);
    for (window, every) in [(1, 1), (3, 1), (40, 1), (40, 3), (1 << 20, 1)] {
        let (h, a, written) = swapped(window, every);
        let case = format!("windows of {window}, every {every}");
        assert_eq!(full(&items_of(&h, a)), want, "{case}");
        let most = written.lock().unwrap().iter().map(Vec::len).max();
        assert!(most.is_some_and(|n| n < 50), "{case}: {most:?} bytes");
    }
}

#[test]
fn a_cut_short_long_or_changed_state_is_refused_or_restores_without_a_panic() {
    let (h, a, written) = swapped(20, 1);
    let written = written.lock().unwrap();
    // Picks among them that hold a frame and a break as well as those at the ends.
    for some in written.chunks(written.len() / 12) {
        refuses_broken_states(&Uart::restorer(20), h.settings(a), some);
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
    let settings = N81.settings(baud(86.8));
    let whole = run(w.clone(), &settings);
    let (mut h, a) = host(HostOptions::default(), w.clone(), &settings, 5_000);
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
    for window in [1, 70, 1 << 20] {
        let settings = N81.settings(baud(10.0));
        let (mut h, a) = host(HostOptions::default(), w.clone(), &settings, window);
        h.run_until(|_| false).unwrap();
        assert_eq!(h.lost(a), lost, "windows of {window}");
    }
}

/// A window that ends inside a gap decodes on to where the gap does, which is where it's declared:
/// settled before, the window would show the gap as an idle line.
#[test]
fn a_window_inside_a_gap_settles_with_the_gap_declared() {
    let (w, lost) = gapped();
    let settings = N81.settings(baud(10.0));
    let (mut h, a) = host(HostOptions::default(), w, &settings, 70);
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
        let (mut h, a) = host(HostOptions::default(), w.clone(), &settings, 5_000);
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
fn random_wires_read_the_same_in_any_window() {
    let mut kinds = [0; 5];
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
        let settings = f.settings(rate);
        let read = |window| {
            let (mut h, a) = host(HostOptions::default(), w.clone(), &settings, window);
            if let Err(e) = h.run_until(|_| false) {
                panic!("seed {seed}, windows of {window}: {e:?}");
            }
            fits_its_rows(&h, a);
            (items_of(&h, a), h.lost(a).to_vec())
        };
        let (items, lost) = read(1 << 20);
        let window = r.i64(1..300);
        let (got, got_lost) = read(window);
        assert_eq!(full(&got), full(&items), "seed {seed}, windows of {window}");
        assert_eq!(got_lost, lost, "seed {seed}");
        items
            .iter()
            .for_each(|i| kinds[usize::from(i.id.kind.0)] += 1);
    }
    assert!(kinds.iter().all(|&n| n > 100), "{kinds:?}");
}
