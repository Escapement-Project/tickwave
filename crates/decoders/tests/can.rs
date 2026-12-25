//! CAN on synthetic buses: the frames expected are the ones the sender was told to send.

mod common;

use common::can_wire::{Bit, Bus, Sent, classic, fd, random, rates};
use common::*;
use escapement_tickwave_decode::{
    AnalysisId, Binding, CutBy, FieldId, Host, Item, KindId, Setting, Source, SourceError, Span,
    Status, Tick, TickLength, Value, Window,
};
use escapement_tickwave_decoders::can::{self, *};

/// 500 kbit/s and 2 Mbit/s in nanoseconds, the settings' defaults.
const USUAL: [f64; 2] = [2000.0, 500.0];

fn decode(w: impl Source + 'static, s: &[(&str, Setting)]) -> (Host, AnalysisId) {
    let mut h = Host::default();
    let a = add(&mut h, "can", can::factory(), wire(w, None), s);
    while h.step().unwrap() {}
    assert_eq!(h.stopped(a), None);
    assert_eq!(h.left_open(a), (&[][..], 0));
    fits_its_rows(&h, a);
    (h, a)
}

fn of(h: &Host, a: AnalysisId, kind: KindId) -> Vec<Item> {
    let items = h.store(a).items().values();
    items.filter(|i| i.id.kind == kind).cloned().collect()
}

fn value(i: &Item, f: FieldId) -> Option<&Value> {
    i.fields.iter().find(|x| x.field == f).map(|x| &x.value)
}

fn word(i: &Item, f: FieldId) -> Option<u64> {
    match value(i, f)? {
        Value::Word { value, .. } => Some(*value),
        _ => None,
    }
}

fn named(i: &Item, f: FieldId) -> Option<u16> {
    match value(i, f)? {
        Value::Name(n) => Some(*n),
        _ => None,
    }
}

fn flag(i: &Item, f: FieldId) -> bool {
    matches!(value(i, f), Some(Value::Bool(true)))
}

/// The frame an item says was sent.
fn sent(h: &Host, a: AnalysisId, i: &Item) -> Sent {
    let bytes = of(h, a, BYTE).into_iter();
    let format = named(i, FORMAT).unwrap();
    Sent {
        id: word(i, BASE_ID).or(word(i, EXTENDED_ID)).unwrap() as u32,
        extended: word(i, EXTENDED_ID).is_some(),
        remote: format == REMOTE,
        fd: format == FD,
        switch: flag(i, BIT_RATE_SWITCH),
        passive: flag(i, ERROR_PASSIVE),
        dlc: word(i, DLC).unwrap() as u8,
        data: (bytes.filter(|b| b.parent == Some(i.id)))
            .map(|b| word(&b, VALUE).unwrap() as u8)
            .collect(),
    }
}

/// The frames that hold all through, by their starts.
fn good(h: &Host, a: AnalysisId) -> Vec<(Tick, Sent)> {
    let whole = |i: &Item| {
        i.status == Some(Status::Complete)
            && named(i, CRC_CHECK) == Some(CRC_OK)
            && named(i, can::ACK) == Some(ACKED)
    };
    let frames = of(h, a, FRAME).into_iter().filter(whole);
    frames.map(|i| (i.start, sent(h, a, &i))).collect()
}

fn faults(h: &Host, a: AnalysisId) -> Vec<u16> {
    let faults = of(h, a, FAULT).into_iter();
    faults.map(|i| named(&i, WHAT).unwrap()).collect()
}

fn spans(h: &Host, a: AnalysisId, kind: KindId) -> Vec<(Tick, Tick)> {
    let items = of(h, a, kind).into_iter();
    items.map(|i| (i.start, i.end.unwrap())).collect()
}

/// Frames of every format, length and identifier, back to back and apart, read as sent, at many
/// ticks a bit and at about 5.
#[test]
fn frames_read_as_they_were_sent() {
    let buses = [
        ([2000.0, 500.0], 1),
        ([1000.0, 125.0], 1),
        ([2003.7, 200.9], 1),
        ([20.0, 5.0], 10),
        ([16.6, 5.3], 10),
    ];
    for (seed, (bit, tick)) in (0..).zip(buses) {
        let mut r = fastrand::Rng::with_seed(seed);
        let mut bus = Bus::new(bit, 12.0);
        for _ in 0..400 {
            bus.send(&random(&mut r, true));
            bus.idle([0.0, 0.0, r.f64() * 30.0][r.usize(..3)]);
        }
        let length = TickLength {
            num: tick,
            den: 1_000_000_000,
        };
        let w = Slow(bus.wires(5.0), Some(length));
        let (h, a) = decode(w, &rates(bit.map(|b| b * tick as f64)));
        assert_eq!(good(&h, a), bus.sent, "{bit:?}");
        assert_eq!(of(&h, a, FRAME).len(), bus.sent.len());
        assert!(faults(&h, a).is_empty(), "{bit:?}");
        assert!(spans(&h, a, ERROR_FLAG).is_empty() && spans(&h, a, OVERLOAD).is_empty());
    }
}

/// The longest stretch between two falls that move the bits is ten bits, so half of what's after
/// the sample point, over ten bits, is what a rate may be off by: 1.25 % at 75 %.
#[test]
fn a_rate_off_by_a_hundredth_still_reads() {
    let mut r = fastrand::Rng::with_seed(7);
    for off in [0.99, 1.01] {
        let bit = USUAL.map(|b| b * off);
        let mut bus = Bus::new(bit, 12.0);
        (0..300).for_each(|_| bus.send(&random(&mut r, true)));
        let (h, a) = decode(bus.wires(5.0), &rates(USUAL));
        assert_eq!(good(&h, a), bus.sent, "{off}");
    }
}

/// Where the rate switches depends on the bus's own sample point, which the setting may miss.
#[test]
fn a_sample_point_a_little_off_the_buss_still_reads() {
    for point in [0.7, 0.8, 0.875] {
        let mut r = fastrand::Rng::with_seed(8);
        let mut bus = Bus::new(USUAL, 12.0);
        bus.point = [point, 0.75];
        for _ in 0..300 {
            bus.send(&Sent {
                passive: false,
                ..random(&mut r, true)
            });
        }
        let (h, a) = decode(bus.wires(5.0), &rates(USUAL));
        assert_eq!(good(&h, a), bus.sent, "{point}");
    }
}

#[test]
fn a_heading_gives_the_identifier_the_length_and_the_data() {
    let mut bus = Bus::new(USUAL, 12.0);
    bus.send(&classic(0x123, &[0xDE, 0xAD]));
    bus.send(&Sent {
        id: 0x18DA_F110,
        extended: true,
        ..classic(0, &[1])
    });
    bus.send(&Sent {
        remote: true,
        dlc: 8,
        ..classic(0x7, &[])
    });
    let (h, a) = decode(bus.wires(5.0), &[]);
    let schema = &h.definition(a).schema;
    let heads: Vec<_> = of(&h, a, FRAME).iter().map(|i| schema.heading(i)).collect();
    assert_eq!(
        heads,
        ["0x123 [2] DE AD", "0x18DAF110 [1] 01", "0x007 remote"]
    );
}

/// Six bits at one level end a frame, and what's sent after its error flag reads.
#[test]
fn a_frame_broken_by_an_error_flag_says_so() {
    for flag in [6.0, 9.0, 12.0] {
        let mut bus = Bus::new(USUAL, 12.0);
        let f = classic(0x555, &[0x55; 8]);
        let at = bus.now();
        // Broken off after a recessive bit, so that the flag's six are all its own.
        let n = (30..).find(|&n| f.bits(true).0[n - 1].0).unwrap();
        bus.broken(&f, n, flag);
        bus.send(&f);
        let (h, a) = decode(bus.wires(5.0), &[]);
        let first = &of(&h, a, FRAME)[0];
        assert_eq!(
            (first.start, first.status),
            (at, Some(Status::Incomplete(STUFF_CAUSE)))
        );
        assert_eq!(good(&h, a), bus.sent);
        assert_eq!(faults(&h, a), [STUFF]);
        let from = at + 2000 * n as Tick;
        assert_eq!(
            spans(&h, a, ERROR_FLAG),
            [(from, from + 2000 * flag as Tick)]
        );
    }
}

/// Which of `bits` end five or more at one level.
fn stuffed(bits: &[Bit]) -> Vec<usize> {
    let (mut run, mut last, mut at) = (0, true, vec![]);
    for (k, &(one, _)) in bits.iter().enumerate() {
        run = if one == last { run + 1 } else { 1 };
        last = one;
        if run >= 5 {
            at.push(k);
        }
    }
    at
}

#[test]
fn a_wrong_crc_a_missing_acknowledge_and_a_form_error_are_told_apart() {
    let f = classic(0x2A5, &[1, 2, 3]);
    let (bits, delimiter) = f.bits(true);
    let run = |change: &dyn Fn(&mut Vec<Bit>), flag: bool| {
        let mut bus = Bus::new(USUAL, 12.0);
        let mut b = bits.clone();
        change(&mut b);
        bus.bits(&b);
        if flag {
            bus.hold(false, 6.0);
        }
        bus.idle(14.0);
        bus.send(&f);
        let (h, a) = decode(bus.wires(5.0), &[]);
        assert_eq!(good(&h, a).last(), bus.sent.last());
        (
            faults(&h, a),
            of(&h, a, FRAME)[0].status,
            spans(&h, a, ERROR_FLAG).len(),
        )
    };
    // A data bit flipped where the stuffing stays as it was: receivers send no acknowledge, and a
    // flag after its delimiter.
    let flipped = |k: usize| {
        let mut b = bits.clone();
        b[k].0 ^= true;
        b
    };
    let k = (25..45).find(|&k| stuffed(&flipped(k)[..delimiter]) == stuffed(&bits[..delimiter]));
    let wrong = run(
        &|b| {
            b[k.unwrap()].0 ^= true;
            b[delimiter + 1].0 = true;
            b.truncate(delimiter + 3);
        },
        true,
    );
    let form = Some(Status::Incomplete(FORM_CAUSE));
    assert_eq!(wrong, (vec![BAD_CRC, NO_ACK, FORM], form, 1));
    let alone = run(&|b| b[delimiter + 1].0 = true, false);
    assert_eq!(alone, (vec![NO_ACK], Some(Status::Complete), 0));
    let form_error = run(
        &|b| {
            b[delimiter].0 = false;
            b.truncate(delimiter + 1);
        },
        true,
    );
    assert_eq!(form_error, (vec![FORM], form, 1));
}

/// Frames with bits flipped anywhere: no two of a row's items overlap (`decode` holds each run to
/// its rows), and every frame sent whole after one still reads.
#[test]
fn a_damaged_frame_shows_no_two_faults_over_one_bit() {
    let mut r = fastrand::Rng::with_seed(11);
    for _ in 0..80 {
        let mut bus = Bus::new(USUAL, 12.0);
        let mut whole = vec![];
        for _ in 0..50 {
            let mut bits = random(&mut r, true).bits(true).0;
            for _ in 0..r.usize(1..4) {
                let k = r.usize(1..bits.len());
                bits[k].0 ^= true;
            }
            bus.bits(&bits);
            bus.idle(14.0);
            // The damaged one's length may have grown past its end, so this one is let go.
            bus.bits(&classic(0x2A5, &[0x55; 8]).bits(true).0);
            bus.idle(14.0);
            bus.send(&classic(0x123, &[1, 2, 3]));
            whole.push(bus.sent.last().unwrap().clone());
            bus.idle(14.0);
        }
        let (h, a) = decode(bus.wires(5.0), &[]);
        let read = good(&h, a);
        assert!(whole.iter().all(|f| read.contains(f)));
    }
}

/// A classic frame whose CRC ends in five bits at one level, with a sixth in place of the stuffed
/// one: that's a stuff error, and the CRC, wrong too, isn't a second fault over the same bits.
#[test]
fn a_stuff_error_at_a_wrong_crcs_end_is_the_one_fault() {
    let (f, delimiter) = (0..=u8::MAX)
        .map(|d| classic(0x2A5, &[d]))
        .find_map(|f| {
            let (bits, delimiter) = f.bits(true);
            let last = &bits[delimiter - 6..delimiter];
            let stuffed = last[..5].iter().all(|b| b.0 == last[0].0) && last[5].0 != last[0].0;
            stuffed.then_some((f, delimiter))
        })
        .expect("a CRC that ends in a stuffed bit");
    let mut bits = f.bits(true).0;
    bits[delimiter - 1].0 ^= true;
    // A data bit flipped too, where the stuffing before the CRC's end stays as it was.
    let flipped = |k: usize| {
        let mut b = bits.clone();
        b[k].0 ^= true;
        b
    };
    let stuffing = stuffed(&bits[..delimiter - 1]);
    let k = (20..delimiter - 16).find(|&k| stuffed(&flipped(k)[..delimiter - 1]) == stuffing);
    let mut bits = flipped(k.expect("a bit that stuffs nothing"));
    bits.truncate(delimiter);
    let mut bus = Bus::new(USUAL, 12.0);
    bus.bits(&bits);
    bus.hold(false, 6.0);
    bus.idle(11.0);
    let (h, a) = decode(bus.wires(5.0), &[]);
    let frame = &of(&h, a, FRAME)[0];
    assert_eq!(named(frame, CRC_CHECK), Some(CRC_WRONG));
    assert_eq!(frame.status, Some(Status::Incomplete(STUFF_CAUSE)));
    assert_eq!(faults(&h, a), [STUFF]);
}

/// An overload flag begins at a frame's last bit, or at either of the two after it.
#[test]
fn an_overload_flag_breaks_no_frame() {
    for after in [-1.0, 0.0, 1.0] {
        let mut bus = Bus::new(USUAL, 12.0);
        let f = classic(0x111, &[9]);
        let mut bits = f.bits(true).0;
        bus.sent.push((bus.now(), f.clone()));
        if after < 0.0 {
            bits.pop();
        }
        bus.bits(&bits);
        bus.idle(f64::max(after, 0.0));
        let at = bus.now();
        bus.hold(false, 6.0);
        bus.idle(11.0);
        bus.send(&f);
        let (h, a) = decode(bus.wires(5.0), &[]);
        assert_eq!(good(&h, a), bus.sent, "{after}");
        assert!(faults(&h, a).is_empty());
        assert_eq!(spans(&h, a, OVERLOAD), [(at, at + 12_000)]);
    }
}

/// Begun anywhere, the decoder gives every frame that begins later, and nothing made up.
#[test]
fn a_recording_begun_inside_a_frame_gives_the_ones_after_it() {
    let mut bus = Bus::new(USUAL, 12.0);
    let mut r = fastrand::Rng::with_seed(3);
    (0..6).for_each(|_| bus.send(&random(&mut r, true)));
    let whole = bus.wires(5.0);
    for from in (0..bus.sent[3].0).step_by(3_331) {
        let w = common::uart_wire::from_tick(&whole, from);
        let (h, a) = decode(w, &[]);
        let later = bus.sent.iter().filter(|s| s.0 > from);
        let later: Vec<_> = later.map(|(t, s)| (t - from, s.clone())).collect();
        assert_eq!(good(&h, a), later, "from {from}");
        assert_eq!(of(&h, a, FRAME).len(), later.len());
    }
}

/// Cut by the recording's end or a gap at any place, a frame says what it had come to.
#[test]
fn a_cut_frame_keeps_what_was_read() {
    let mut bus = Bus::new(USUAL, 12.0);
    let f = fd(0x3C1, &[0xF0; 12]);
    bus.send(&f);
    let (start, end) = (bus.sent[0].0, bus.now() - 6_000);
    let mut w = bus.wires(5.0);
    for at in (start + 1..end).step_by(777) {
        for gap in [false, true] {
            match gap {
                true => {
                    w.lines[0].gaps = vec![Span {
                        start: at,
                        end: at + 100,
                    }]
                }
                false => w.end = at,
            }
            let (h, a) = decode(w.clone(), &[]);
            let frames = of(&h, a, FRAME);
            let by = if gap { CutBy::Gap } else { CutBy::RecordingEnd };
            assert_eq!(frames.len(), 1, "cut at {at}");
            assert_eq!((frames[0].end, frames[0].cut), (Some(at), Some(by)));
            // Which identifier it is shows only two bits after the first eleven.
            let id = word(&frames[0], BASE_ID);
            match (at - start) / 2_000 {
                0..14 => assert_eq!(id, None, "cut at {at}"),
                16.. => assert_eq!(id, Some(0x3C1), "cut at {at}"),
                _ => {}
            }
            (w.end, w.lines[0].gaps) = (bus.wires(5.0).end, vec![]);
        }
    }
}

#[test]
fn a_later_format_is_named_and_not_read() {
    let mut bus = Bus::new(USUAL, 12.0);
    let f = fd(0x100, &[]);
    // SOF, the identifier, RRS and IDE, FDF, then the bit FD keeps dominant.
    let mut bits = f.bits(true).0;
    let fdf = (0..bits.len())
        .find(|&k| k > 14 && bits[k].0 && !bits[k + 1].0)
        .unwrap();
    bits[fdf + 1].0 = true;
    bits.truncate(fdf + 2);
    bus.bits(&bits);
    for _ in 0..40 {
        bus.hold(false, 1.0);
        bus.hold(true, 1.0);
    }
    bus.idle(11.0);
    bus.send(&f);
    let (h, a) = decode(bus.wires(5.0), &[]);
    assert_eq!(faults(&h, a), [LATER_FORMAT]);
    assert_eq!(good(&h, a), bus.sent);
}

#[test]
fn an_inverted_line_reads_the_same() {
    let mut bus = Bus::new(USUAL, 12.0);
    bus.send(&classic(0x42, &[1, 2, 3, 4]));
    let mut w = bus.wires(5.0);
    w.lines[0].initial = false;
    let (h, a) = decode(w, &[("inverted", Setting::Flag(true))]);
    assert_eq!(good(&h, a), bus.sent);
}

/// `Wires` whose ticks are microseconds, or of no known length.
#[derive(Clone)]
struct Slow(Wires, Option<TickLength>);

impl Source for Slow {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        self.0.window(from, upto, most, w)
    }
    fn binding(&self) -> Binding {
        self.0.binding()
    }
    fn ports(&self) -> Vec<bool> {
        self.0.ports()
    }
    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }
    fn tick(&self) -> Option<TickLength> {
        self.1
    }
}

/// At under 4 ticks a bit, or in ticks of no known length, it says why it reads nothing.
#[test]
fn a_line_no_rate_reads_is_refused() {
    let mut bus = Bus::new([2.0, 0.5], 12.0);
    (0..5).for_each(|_| bus.send(&classic(0x42, &[1])));
    let slow = TickLength {
        num: 1,
        den: 1_000_000,
    };
    let few = "a rate given leaves fewer than 4 ticks a bit, so capture faster";
    let none = "the recording doesn't say how long a tick is";
    for (tick, why) in [(Some(slow), few), (None, none)] {
        let mut h = Host::default();
        let on = wire(Slow(bus.wires(5.0), tick), None);
        let a = add(&mut h, "can", can::factory(), on, &[]);
        h.run_until(|_| false).unwrap();
        assert_eq!(h.store(a).items().len(), 0);
        let stopped = h.stopped(a).unwrap();
        assert_eq!((stopped.at, &*stopped.why.to_string()), (0, why));
    }
}

/// The sender drives a frame from its start to its ACK slot, and the fields say so of each bit.
#[test]
fn every_bit_up_to_the_acknowledge_says_that_the_sender_drives_it() {
    let mut r = fastrand::Rng::with_seed(8);
    let mut bus = Bus::new(USUAL, 12.0);
    (0..300).for_each(|_| bus.send(&random(&mut r, true)));
    let (h, a) = decode(bus.wires(5.0), &[]);
    let mut frames = 0;
    for i in h.store(a).items().values().filter(|i| i.id.kind == FRAME) {
        let spans = |by| {
            let of = i.fields.iter().filter(move |f| f.driver == Some(by));
            of.filter_map(|f| f.span).collect::<Vec<Span>>()
        };
        let mut sent = spans(SENDER);
        sent.sort_by_key(|s| s.start);
        let ack = i.field(ACK).unwrap().span.unwrap();
        assert_eq!(
            (sent[0].start, sent.last().unwrap().end),
            (i.start, ack.start)
        );
        for w in sent.windows(2) {
            assert_eq!(w[0].end, w[1].start, "{i:?}");
        }
        frames += 1;
    }
    assert_eq!(frames, 300);
}

/// Restored from its state after every step, whatever a read gives, it decodes the rest as an
/// unbroken run does; and a state changed or cut short is refused, or restores without a panic.
#[test]
fn a_state_restored_at_any_step_decodes_the_rest_as_an_unbroken_run_does() {
    let mut r = fastrand::Rng::with_seed(5);
    let mut bus = Bus::new(USUAL, 5.0);
    for _ in 0..10 {
        bus.send(&random(&mut r, true));
        bus.broken(&classic(0x555, &[0x55]), 20, 7.0);
    }
    let w = bus.wires(-20.0);
    let (whole, a) = decode(w.clone(), &[]);
    let want = all_items(&whole, &[a]);
    for (most, every) in [(1, 1), (3, 1), (20, 3), (256, 1)] {
        let mut h = Host::default();
        let few = Few {
            of: w.clone(),
            most,
        };
        let a = add(&mut h, "can", can::factory(), wire(few, None), &[]);
        let written = run_restored(&mut h, a, every).remove(0);
        assert_eq!(all_items(&h, &[a]), want, "{most} ticks a read");
        refuses_broken_states(&can::factory(), h.settings(a), &written);
    }
}
