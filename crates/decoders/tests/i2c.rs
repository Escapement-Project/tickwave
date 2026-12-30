//! I2C on synthetic buses: what's expected is what the controller and the devices were told to send.

mod common;

use common::i2c_wire::{Bus, SCL, SDA, from_tick};
use common::*;
use escapement_tickwave_decode::{
    AnalysisId, CutBy, FieldId, Host, Id, Item, Keeping, KindId, Measure, Reason, Setting, Source,
    Span, Status, Tick, TickLength, Time, Value,
};
use escapement_tickwave_decoders::i2c::{self};

fn ns(n: u64) -> Setting {
    Setting::Time(Time::ns(n))
}

/// No pulse passed over, and a clock held for 1 ms noted.
fn unfiltered() -> [(&'static str, Setting); 2] {
    [("pulse", ns(0)), ("held", ns(1_000_000))]
}

/// I2C on `source`, at most `most` ticks of its edges a read.
fn host(
    source: impl Source + Clone + 'static,
    settings: &[(&str, Setting)],
    most: usize,
) -> (Host, AnalysisId) {
    let mut h = Host::default();
    let input = wire(Few { of: source, most }, None);
    let a = add(&mut h, "i2c", i2c::factory(), input, settings);
    (h, a)
}

/// What an analysis gave, in order.
fn items_of(h: &Host, a: AnalysisId) -> Vec<Item> {
    let mut items: Vec<Item> = h.store(a).items().values().cloned().collect();
    items.sort_by_key(|i| (i.start, i.id));
    items
}

fn read_by(
    source: impl Source + Clone + 'static,
    settings: &[(&str, Setting)],
    most: usize,
) -> Vec<Item> {
    let (mut h, a) = host(source, settings, most);
    h.run_until(|_| false).unwrap();
    assert_eq!(h.stopped(a), None);
    assert_eq!(h.left_open(a).1, 0);
    fits_its_rows(&h, a);
    items_of(&h, a)
}

/// Every item of a bus.
fn read(source: impl Source + Clone + 'static, settings: &[(&str, Setting)]) -> Vec<Item> {
    read_by(source, settings, usize::MAX)
}

/// Every item of a bus, with the settings as they come.
fn run(source: impl Source + Clone + 'static) -> Vec<Item> {
    read(source, &[])
}

fn of(items: &[Item], kind: KindId) -> Vec<&Item> {
    items.iter().filter(|i| i.id.kind == kind).collect()
}

fn word(i: &Item, f: FieldId) -> Option<u64> {
    match i.field(f)?.value {
        Value::Word { value, .. } => Some(value),
        Value::Name(n) => Some(n.into()),
        _ => None,
    }
}

fn why(i: &Item, f: FieldId) -> Option<Reason> {
    match i.field(f)?.value {
        Value::Unknown { reason, .. } => Some(reason),
        _ => None,
    }
}

fn span(i: &Item) -> (Tick, Tick) {
    (i.start, i.end.unwrap())
}

/// Holds `got` to `want`, all of each item, and shows the first that differs.
#[track_caller]
fn same(got: &[Item], want: &[Item], case: &str) {
    let text = |i: Option<&Item>| i.map(|i| format!("{i:?}"));
    for k in 0..got.len().max(want.len()) {
        assert_eq!(text(got.get(k)), text(want.get(k)), "{case}, item {k}");
    }
}

/// Each item as a view heads it, with why it's incomplete and what cut it.
fn said(items: &[Item]) -> Vec<String> {
    let schema = i2c::schema();
    let say = |i: &Item| {
        let mut text = schema.heading(i);
        if let Some(Status::Incomplete(cause)) = i.status {
            text += &format!("; {}", schema.causes[usize::from(cause.0)]);
        }
        if let Some(cut) = i.cut {
            text += &format!("; {cut:?}");
        }
        text
    };
    items.iter().map(say).collect()
}

/// `read`'s items of the kinds `kinds`, as `said`.
fn said_of(items: &[Item], kinds: &[KindId]) -> Vec<String> {
    let mut items = items.to_vec();
    items.retain(|i| kinds.contains(&i.id.kind));
    said(&items)
}

const NOTES: [KindId; 4] = [i2c::NO_ANSWER, i2c::REFUSED, i2c::HELD, i2c::SHORT_PULSES];

/// Where each of an item's spanned fields lies, by name, and who drives it.
fn parts(i: &Item) -> Vec<(String, Tick, Tick, &'static str)> {
    let schema = i2c::schema();
    let fields = &schema.kind(i.id.kind).unwrap().fields;
    (i.fields.iter())
        .filter_map(|f| {
            let (s, name) = (f.span?, &fields[usize::from(f.field.0)].name);
            let by = ["controller", "device"][usize::from(f.driver.unwrap().0)];
            Some((name.to_string(), s.start, s.end, by))
        })
        .collect()
}

fn part(
    name: &str,
    start: Tick,
    end: Tick,
    by: &'static str,
) -> (String, Tick, Tick, &'static str) {
    (name.into(), start, end, by)
}

/// Every place of a register write and a read back, by hand. A clock is 400 ticks, low first, and SDA
/// changes 50 after SCL falls.
#[test]
fn a_transfer_says_where_each_part_and_bit_lies_and_who_drives_it() {
    let mut b = Bus::new(1_000, 100);
    b.start();
    b.address(0x50, false);
    b.byte(0xA5, true);
    b.start();
    b.address(0x50, true);
    b.byte(0x3C, false);
    b.stop();
    let items = run(b.wires(2_000));
    let headings = [
        "Write 0x50, 1 byte: 0xA5",
        "Write 0x50, ACK",
        "0xA5, ACK",
        "Read 0x50, 1 byte: 0x3C",
        "Read 0x50, ACK",
        "0x3C, NACK",
    ];
    assert_eq!(said(&items), headings);
    let [write, to, data, read, from, back] = &items[..] else {
        unreachable!()
    };
    assert_eq!(write.id, Id::new(i2c::TRANSFER, 1_000));
    assert_eq!(span(write), (1_000, 8_800));
    let ended = [
        part("start", 1_000, 1_200, "controller"),
        part("ended by", 8_400, 8_800, "controller"),
    ];
    assert_eq!(parts(write), ended);
    assert_eq!(word(write, i2c::ENDED_BY), Some(i2c::BY_START.into()));
    assert_eq!(word(read, i2c::ENDED_BY), Some(i2c::BY_STOP.into()));

    // An address and a byte are cited by the rise that reads their first bit.
    assert_eq!(to.id, Id::new(i2c::ADDRESS, 1_400));
    assert_eq!(data.id, Id::new(i2c::BYTE, 5_000));
    assert_eq!(span(to), (1_200, 4_800));
    let sent = [
        part("address", 1_200, 4_000, "controller"),
        part("direction", 4_000, 4_400, "controller"),
        part("ack", 4_400, 4_800, "device"),
    ];
    assert_eq!(parts(to), sent);
    let bits = |i: &Item, seq| -> Vec<(u8, Tick, Tick, Tick)> {
        (i.seq(seq).iter())
            .map(|e| (e.value, e.at, e.cell.start, e.cell.end))
            .collect()
    };
    let cells = |from: Tick, values: &[u8]| -> Vec<(u8, Tick, Tick, Tick)> {
        (values.iter().zip(0..))
            .map(|(&v, k)| {
                let at = from + 400 * k;
                (v, at + 200, at, at + 400)
            })
            .collect()
    };
    let address = cells(1_200, &[1, 0, 1, 0, 0, 0, 0]);
    assert_eq!(bits(to, i2c::SENT_BITS), address);

    assert_eq!(span(data), (4_800, 8_400));
    let written = [
        part("data", 4_800, 8_000, "controller"),
        part("ack", 8_000, 8_400, "device"),
    ];
    assert_eq!(parts(data), written);
    let sent = cells(4_800, &[1, 0, 1, 0, 0, 1, 0, 1]);
    assert_eq!(bits(data, i2c::DATA_BITS), sent);
    assert_eq!((data.parent, back.parent), (Some(write.id), Some(read.id)));

    // The repeated START is 8,800, and SCL falls 200 after it.
    assert_eq!(parts(from)[2], part("ack", 12_200, 12_600, "device"));
    let read_back = [
        part("data", 12_600, 15_800, "device"),
        part("ack", 15_800, 16_200, "controller"),
    ];
    assert_eq!(parts(back), read_back);
}

/// A controller that writes and reads at random, and what the items should say of it.
fn traffic(r: &mut fastrand::Rng, b: &mut Bus, held_for: Tick) -> Vec<String> {
    let mut want = vec![];
    let ack = |acked: bool| if acked { "ACK" } else { "NACK" };
    for _ in 0..r.usize(1..4) {
        // The 10-bit address that a read on a repeated START means.
        let mut long: Option<u16> = None;
        for _ in 0..r.usize(1..4) {
            b.start();
            let (read, acked) = (r.bool(), r.u8(..) > 40);
            let mut notes = vec![];
            let (to, mut bytes) = if r.u8(..) < 80 {
                let to = if read { long } else { Some(r.u16(..0x400)) };
                let high = to.map_or(r.u8(..4), |a| (a >> 8) as u8);
                b.byte(0xF0 | high << 1 | u8::from(read), acked);
                let mut bytes = vec![format!("10-bit address, {}", ack(acked))];
                let named = to.filter(|_| read).map(|a| format!(" from 0x{a:03X}"));
                if !acked {
                    notes.push(format!("No answer{}", named.unwrap_or_default()));
                }
                if let Some(a) = to.filter(|_| !read) {
                    b.byte(a as u8, true);
                    bytes.push(format!("low bits 0x{:02X}, ACK", a & 0xFF));
                }
                long = to;
                (to.map(|a| format!("0x{a:03X}")), bytes)
            } else {
                let a = r.u8(8..0x78);
                b.byte(a << 1 | u8::from(read), acked);
                if !acked {
                    notes.push(format!("No answer from 0x{a:02X}"));
                }
                long = None;
                let way = if read { "Read" } else { "Write" };
                (
                    Some(format!("0x{a:02X}")),
                    vec![format!("{way} 0x{a:02X}, {}", ack(acked))],
                )
            };
            let n = r.usize(0..5) * if r.u8(..) < 20 { 4 } else { 1 };
            let mut data = String::new();
            for k in 0..n {
                let (v, acked) = (r.u8(..), r.u8(..) > 40);
                if r.u8(..) < 30 {
                    b.hold = held_for;
                    notes.push("SCL held low".into());
                }
                b.byte(v, acked);
                bytes.push(format!("0x{v:02X}, {}", ack(acked)));
                data += &match k {
                    0 => format!(": 0x{v:02X}"),
                    1..8 => format!(" 0x{v:02X}"),
                    8 => " …".to_owned(),
                    _ => String::new(),
                };
                if !acked && !read {
                    notes.push("Byte refused".into());
                }
            }
            let way = if read { "Read" } else { "Write" };
            let count = if n == 1 {
                "1 byte".into()
            } else {
                format!("{n} bytes")
            };
            want.push(match to {
                Some(to) => format!("{way} {to}, {count}{data}"),
                None => "transfer".into(),
            });
            want.append(&mut bytes);
            notes.sort();
            want.append(&mut notes);
        }
        b.stop();
    }
    want
}

/// By transfer: it, its bytes, then its notes in the order of the alphabet.
fn in_transfers(items: &[Item]) -> Vec<String> {
    let mut out = vec![];
    for t in of(items, i2c::TRANSFER) {
        let mut own: Vec<Item> = vec![t.clone()];
        let bytes = |i: &&Item| [i2c::ADDRESS, i2c::BYTE].contains(&i.id.kind);
        let (bytes, notes): (Vec<&Item>, Vec<&Item>) =
            (items.iter().filter(|i| i.parent == Some(t.id))).partition(bytes);
        for (k, i) in of(
            &bytes.iter().copied().cloned().collect::<Vec<_>>(),
            i2c::BYTE,
        )
        .iter()
        .enumerate()
        {
            assert_eq!(word(i, i2c::PLACE), Some(k as u64 + 1));
        }
        own.extend(bytes.into_iter().cloned());
        out.extend(said(&own));
        let notes: Vec<Item> = notes.into_iter().cloned().collect();
        let mut notes = said(&notes);
        notes.sort();
        out.append(&mut notes);
    }
    out
}

/// At 100 kHz to 5 MHz with the pulses as they come, and at a few ticks a clock with none passed
/// over, SDA changing at SCL's fall or after it.
#[test]
fn what_a_bus_sends_decodes() {
    for seed in 0..600 {
        let mut r = fastrand::Rng::with_seed(seed);
        let coarse = r.bool();
        let quarter = if coarse {
            r.i64(1..=6)
        } else {
            r.i64(50..=2_500)
        };
        let mut b = Bus::new(100, quarter);
        b.after = r.i64(0..2 * quarter);
        let want = traffic(&mut r, &mut b, 50_000);
        let pulse = if coarse { 0 } else { 50 };
        let items = read(b.wires(1_000), &[("pulse", ns(pulse))]);
        assert_eq!(in_transfers(&items), want, "seed {seed}");
    }
}

/// Table 4 of the specification, each row by the address byte's first seven bits and its last where
/// that matters. Nobody may acknowledge a START byte, a CBUS address or a controller code, so where
/// nobody does there is nothing to say.
#[test]
fn a_reserved_address_reads_by_name() {
    let table = |address: u8, read: bool| match (address >> 2, address & 3, read) {
        (0b00000, 0, false) => Some(("General call", true)),
        (0b00000, 0, true) => Some(("START byte", false)),
        (0b00000, 1, _) => Some(("CBUS", false)),
        (0b00000, 2, _) => Some(("Another bus format", true)),
        (0b00000, 3, _) => Some(("Reserved address", true)),
        (0b00001, ..) => Some(("High-speed controller code", false)),
        (0b11110, ..) => Some(("10-bit address", true)),
        (0b11111, ..) => Some(("Device ID", true)),
        _ => None,
    };
    for address in 0..0x80 {
        for read in [false, true] {
            let mut b = Bus::new(100, 100);
            b.start();
            b.byte(address << 1 | u8::from(read), false);
            b.stop();
            let items = run(b.wires(500));
            let way = if read { "Read" } else { "Write" };
            let own = format!("{way} 0x{address:02X}");
            let from = format!("No answer from 0x{address:02X}");
            let (transfer, byte, note) = match table(address, read) {
                None => (format!("{own}, 0 bytes"), own, Some(from)),
                // Its low bits never came, or no write gave them.
                Some((name @ "10-bit address", _)) => {
                    ("transfer".into(), name.into(), Some("No answer".into()))
                }
                Some((name, noted)) => (
                    format!("{name}, 0 bytes"),
                    name.into(),
                    noted.then_some(from),
                ),
            };
            let mut want = vec![transfer, format!("{byte}, NACK")];
            want.extend(note);
            assert_eq!(said(&items), want);
            assert_eq!(word(&items[0], i2c::DIR), Some(read.into()));
        }
    }
}

/// The address of each 10-bit transfer that `sends` puts on a bus, None for one not known.
fn ten_bits(sends: impl Fn(&mut Bus)) -> Vec<Result<u64, Reason>> {
    let mut b = Bus::new(100, 100);
    sends(&mut b);
    b.stop();
    let items = run(b.wires(500));
    (of(&items, i2c::TRANSFER).iter())
        .filter_map(|t| match word(t, i2c::TO_10) {
            Some(a) => Some(Ok(a)),
            None => why(t, i2c::TO_10).map(Err),
        })
        .collect()
}

/// A read sends 11110 and the two high bits alone, and its next byte is data. It means the address
/// written before the repeated START, and none that a STOP or another address came after.
#[test]
fn a_10_bit_read_has_the_address_written_just_before_it() {
    let write = |b: &mut Bus| {
        b.start();
        b.bytes(&[0b1111_0100, 0xA5, 0x11]);
    };
    let read = |b: &mut Bus, high: u8| {
        b.start();
        b.bytes(&[0b1111_0001 | high << 1, 0x22, 0x33]);
    };
    let mut b = Bus::new(100, 100);
    write(&mut b);
    read(&mut b, 2);
    b.stop();
    let want = [
        "Write 0x2A5, 1 byte: 0x11",
        "10-bit address, ACK",
        "low bits 0xA5, ACK",
        "0x11, ACK",
        "Read 0x2A5, 2 bytes: 0x22 0x33",
        "10-bit address, ACK",
        "0x22, ACK",
        "0x33, ACK",
    ];
    assert_eq!(said(&run(b.wires(500))), want);

    let not = Err(i2c::NOT_WRITTEN);
    let again = ten_bits(|b| {
        write(b);
        read(b, 2);
        read(b, 2);
    });
    assert_eq!(
        again,
        [Ok(0x2A5); 3],
        "it goes on through each repeated START"
    );
    assert_eq!(ten_bits(|b| read(b, 2)), [not], "with no write before");
    let other = ten_bits(|b| {
        write(b);
        read(b, 1);
        read(b, 2);
    });
    assert_eq!(other, [Ok(0x2A5), not, not], "after other high bits");
    let stopped = ten_bits(|b| {
        write(b);
        b.stop();
        read(b, 2);
    });
    assert_eq!(stopped, [Ok(0x2A5), not]);
    let between = ten_bits(|b| {
        write(b);
        b.start();
        b.address(0x50, false);
        read(b, 2);
    });
    assert_eq!(between, [Ok(0x2A5), not], "after a 7-bit address");
    let cut = ten_bits(|b| {
        b.start();
        b.bytes(&[0b1111_0100]);
        b.bits(&[1, 0, 1]);
    });
    assert_eq!(cut, [Err(i2c::UNSENT)]);
    let refused = ten_bits(|b| {
        b.start();
        b.byte(0b1111_0100, false);
    });
    assert_eq!(refused, [Err(i2c::UNSENT)]);
    // Its first byte whole but for the acknowledge.
    for (last, why) in [(0, i2c::UNSENT), (1, i2c::NOT_WRITTEN)] {
        let first = ten_bits(|b| {
            b.start();
            b.bits(&[1, 1, 1, 1, 0, 1, 0, last]);
        });
        assert_eq!(first, [Err(why)]);
    }
}

#[test]
fn a_10_bit_address_nobody_answers_is_named_where_all_of_it_is_known() {
    let mut b = Bus::new(100, 100);
    b.start();
    b.byte(0b1111_0100, false);
    b.byte(0xA5, false);
    b.start();
    b.byte(0b1111_0101, false);
    b.stop();
    let notes = said_of(&run(b.wires(500)), &NOTES);
    let want = ["No answer", "No answer from 0x2A5", "No answer from 0x2A5"];
    assert_eq!(notes, want);
}

/// A NACK of a byte the controller reads is how a read ends, and says nothing.
#[test]
fn a_written_byte_refused_has_a_note_and_a_read_one_has_none() {
    for read in [false, true] {
        let mut b = Bus::new(100, 100);
        b.start();
        b.address(0x50, read);
        b.byte(1, true);
        b.byte(2, false);
        b.stop();
        let items = run(b.wires(500));
        let bytes = of(&items, i2c::BYTE);
        let refused: Vec<_> = of(&items, i2c::REFUSED).iter().map(|i| span(i)).collect();
        match read {
            true => assert_eq!(refused, []),
            false => assert_eq!(refused, [span(bytes[1])]),
        }
    }
}

/// STARTs and STOPs with no bit between them: each ends a transfer, one that says its address isn't
/// known.
#[test]
fn conditions_right_after_one_another_are_transfers_of_no_byte() {
    let mut b = Bus::new(100, 100);
    // START, STOP; START, a clock, START, a clock, STOP.
    b.start();
    b.stop();
    b.start();
    b.start();
    b.stop();
    let items = run(b.wires(500));
    let got: Vec<_> = (items.iter())
        .map(|i| (span(i), word(i, i2c::ENDED_BY), why(i, i2c::TO)))
        .collect();
    let (stop, start) = (Some(i2c::BY_STOP.into()), Some(i2c::BY_START.into()));
    let unsent = Some(i2c::UNSENT);
    let want = [
        ((100, 700), stop, unsent),
        ((1_100, 1_700), start, unsent),
        ((1_700, 2_300), stop, unsent),
    ];
    assert_eq!(got, want);

    // With SCL high all through: START, STOP, START, STOP, the last two at one tick.
    let lines = [vec![], vec![100, 200, 300, 300, 900, 1_000]];
    let w = Wires {
        lines: lines
            .map(|edges| Line {
                initial: true,
                edges,
                gaps: vec![],
            })
            .to_vec(),
        end: 2_000,
        reversed: false,
    };
    let items = read(w, &unfiltered());
    let spans: Vec<_> = items.iter().map(span).collect();
    assert_eq!(spans, [(100, 200), (300, 300), (900, 1_000)]);
    let ends = |i: &Item| parts(i).iter().map(|p| (p.1, p.2)).collect::<Vec<_>>();
    assert_eq!(ends(&items[0]), [(100, 200), (200, 200)]);
}

/// Two STARTs at one tick are two transfers, told apart by their ids.
#[test]
fn conditions_at_one_tick_are_each_their_own() {
    let line = |edges| Line {
        initial: true,
        edges,
        gaps: vec![],
    };
    let w = Wires {
        lines: vec![line(vec![]), line(vec![100, 100, 100, 400])],
        end: 1_000,
        reversed: false,
    };
    let items = read(w, &unfiltered());
    let ids: Vec<_> = items.iter().map(|i| (i.id.disc, span(i))).collect();
    assert_eq!(ids, [(0, (100, 100)), (1, (100, 400))]);
}

/// A byte cut short after `n` of its bits, by each thing that can.
#[test]
fn a_byte_cut_short_keeps_its_bits_and_says_what_cut_it() {
    let sent = [1, 0, 1, 0, 0, 1, 0, 1];
    for n in 1..=8 {
        for (what, cause, cut) in [
            ("start", i2c::START_CUT, None),
            ("stop", i2c::STOP_CUT, None),
            ("gap", i2c::GAP_CUT, Some(CutBy::Gap)),
            ("end", i2c::END_CUT, Some(CutBy::RecordingEnd)),
        ] {
            for in_address in [false, true] {
                let mut b = Bus::new(100, 100);
                b.start();
                if !in_address {
                    b.address(0x50, false);
                }
                let from = b.at;
                b.bits(&sent[..n]);
                let bits_end = b.at;
                let at = match what {
                    "start" => {
                        let at = b.start();
                        b.stop();
                        at
                    }
                    "stop" => b.stop(),
                    // In the next clock, while SCL is high: it isn't a bit yet.
                    _ => bits_end + 300,
                };
                b.at = b.at.max(at);
                let mut w = b.wires(500);
                match what {
                    "gap" => {
                        let gap = Span {
                            start: at,
                            end: at + 100,
                        };
                        w.lines.iter_mut().for_each(|l| l.gaps.push(gap));
                    }
                    "end" => w.end = at,
                    _ => {}
                }
                let case = format!("{n} bits of an address {in_address}, then {what}");
                let items = run(w);
                let kind = if in_address { i2c::ADDRESS } else { i2c::BYTE };
                let byte = *of(&items, kind).last().unwrap();
                assert_eq!(span(byte), (from, at), "{case}");
                assert_eq!(byte.status, Some(Status::Incomplete(cause)), "{case}");
                assert_eq!(byte.cut, cut, "{case}");
                let whole = n == 8;
                let (value, bits) = match in_address {
                    true => (0b101_0010, &sent[..n.min(7)]),
                    false => (0b1010_0101, &sent[..n]),
                };
                assert_eq!(word(byte, i2c::DATA), whole.then_some(value), "{case}");
                let unsent = (!whole).then_some(i2c::UNSENT);
                assert_eq!(why(byte, i2c::DATA), unsent, "{case}");
                let got: Vec<u8> = byte.seq(i2c::DATA_BITS).iter().map(|e| e.value).collect();
                assert_eq!(got, bits, "{case}");
                assert!(byte.field(i2c::ACK).is_none(), "{case}");
                let over = if in_address { 7 } else { 8 };
                let end = from + 400 * n.min(over) as Tick;
                let name = if in_address { "address" } else { "data" };
                assert_eq!(
                    parts(byte)[0],
                    part(name, from, end, "controller"),
                    "{case}"
                );

                let transfer = of(&items, i2c::TRANSFER)[0];
                assert_eq!((transfer.end, transfer.cut), (Some(at), cut), "{case}");
                assert_eq!(transfer.status, Some(Status::Complete), "{case}");
                let ended = parts(transfer).pop().filter(|p| p.0 == "ended by");
                let by = cut
                    .is_none()
                    .then(|| part("ended by", bits_end, at, "controller"));
                assert_eq!(ended, by, "{case}");
                if in_address {
                    assert_eq!(why(transfer, i2c::TO), unsent, "{case}");
                    let sent = whole.then_some(0b101_0010);
                    assert_eq!(word(transfer, i2c::TO), sent, "{case}");
                }
            }
        }
    }
}

/// One of each thing a transfer holds: a repeated START, a clock held, a byte refused, runs of
/// short pulses, one under way at a START, a 10-bit address read back. Where the clock is held and
/// where it chatters.
fn session() -> (Wires, [Span; 2]) {
    let mut b = Bus::new(1_000, 60);
    b.start();
    b.address(0x50, false);
    let held = Span {
        start: b.at,
        end: b.at + 1_620,
    };
    b.hold = 1_500;
    b.byte(0xA5, false);
    b.start();
    b.address(0x50, true);
    let at = b.at;
    b.byte(0x3C, false);
    // Chatter as SCL rises for the third bit, and SDA down as it's high for the fourth.
    let rise = at + 10 * 60;
    for k in 0..4 {
        b.pulse(SCL, rise - 45 + 10 * k, 5);
    }
    b.pulse(SDA, at + 14 * 60 + 40, 30);
    b.stop();
    let start = b.start();
    b.pulse(SCL, start - 10, 20);
    b.bytes(&[0b1111_0100, 0xA5]);
    b.start();
    b.bytes(&[0b1111_0101, 0x22]);
    b.stop();
    let chatter = Span {
        start: rise - 45,
        end: rise - 10,
    };
    (b.wires(500), [held, chatter])
}

/// `session`'s: a clock held for 1,000 ticks is noted.
fn session_settings() -> [(&'static str, Setting); 1] {
    [("held", ns(1_000))]
}

/// What ends before `at` by enough to be sure of it is as it was, and whatever is under way is cut
/// there. Nothing else comes of what's missing.
#[test]
fn a_bus_cut_at_any_tick_keeps_what_was_seen_before() {
    let (w, _) = session();
    let whole = read(w.clone(), &session_settings());
    let heads = said(&whole);
    for note in ["SCL held low", "Byte refused", "Short pulses ignored"] {
        assert!(heads.iter().any(|h| h == note), "{note}: {heads:?}");
    }
    for gap in [false, true] {
        for at in (1..w.end).step_by(3) {
            let mut w = w.clone();
            match gap {
                true => w.lines[at as usize % 2].gaps.push(Span {
                    start: at,
                    end: w.end + 1,
                }),
                false => w.end = at,
            }
            let items = read(w, &session_settings());
            let (cut, kept): (Vec<&Item>, Vec<&Item>) = items.iter().partition(|i| i.cut.is_some());
            // An edge counts once its level has held for 50 ticks. A byte's last does as the next
            // begins, and a run of pulses is over at the edge that parts it from the next.
            let sure: Vec<&Item> = (whole.iter())
                .filter(|i| i.end.unwrap() + 50 <= at)
                .collect();
            let bare = |i: &&Item| i.id.kind != i2c::SHORT_PULSES;
            let text = |of: &[&Item]| -> Vec<String> {
                let of = of.iter().copied().filter(bare);
                of.map(|i| format!("{i:?}")).collect()
            };
            let (of_kept, of_sure) = (text(&kept), text(&sure));
            assert_eq!(of_kept, of_sure, "cut at {at}");
            for i in &cut {
                assert_eq!(i.end, Some(at), "cut at {at}: {i:?}");
                let was = whole.iter().find(|w| w.id == i.id);
                assert!(
                    was.is_some_and(|w| w.start == i.start),
                    "cut at {at}: {i:?}"
                );
            }
            let under_way = |k| {
                let kind = |i: &&&Item| i.id.kind == k;
                (whole.iter().filter(|i| i.id.kind == k))
                    .filter(|i| i.start + 50 <= at && at < i.end.unwrap() + 50)
                    .count()
                    .abs_diff(cut.iter().filter(kind).count())
            };
            assert_eq!(under_way(i2c::TRANSFER), 0, "cut at {at}");
        }
    }
}

/// A gap in one line hides what the other does too: a byte under way ends there, and nothing is
/// decoded after it until a START.
#[test]
fn a_gap_in_one_line_cuts_what_is_under_way() {
    for line in [SCL, SDA] {
        let mut b = Bus::new(100, 100);
        b.start();
        b.address(0x50, false);
        b.byte(1, true);
        let gap = Span {
            start: b.at + 1_050,
            end: b.at + 1_250,
        };
        b.bytes(&[2, 3]);
        b.start();
        b.address(0x51, false);
        b.stop();
        let mut w = b.wires(500);
        w.lines[line].gaps.push(gap);
        let want = [
            "Write 0x50, 1 byte: 0x01; Gap",
            "Write 0x50, ACK",
            "0x01, ACK",
            "byte; a recording gap interrupts it; Gap",
            "Write 0x51, 0 bytes",
            "Write 0x51, ACK",
        ];
        let items = run(w.clone());
        assert_eq!(said(&items), want, "line {line}");
        assert_eq!(items[0].end, Some(gap.start));
        let (mut h, a) = host(w, &[], 1);
        h.run_until(|_| false).unwrap();
        assert_eq!(h.lost(a), [gap]);
    }
}

/// The lines are what they are after a gap, whatever they were before it: a START is one though it's
/// the first thing seen, and both were low as the gap began.
#[test]
fn a_start_right_after_a_gap_is_read() {
    let mut b = Bus::new(100, 100);
    b.start();
    b.address(0x50, false);
    b.bits(&[1]);
    let start = b.at + 150;
    b.stop();
    let again = b.start();
    b.address(0x51, false);
    b.stop();
    let mut w = b.wires(500);
    let end = again - 5;
    w.lines
        .iter_mut()
        .for_each(|l| l.gaps.push(Span { start, end }));
    let want = ["Write 0x50, 0 bytes; Gap", "Write 0x51, 0 bytes"];
    assert_eq!(said_of(&run(w), &[i2c::TRANSFER]), want);
}

/// SDA that changes at the very tick SCL falls or rises changed while SCL was low: neither a START
/// nor a STOP, and the bit is what it changed to.
#[test]
fn sda_changing_at_an_edge_of_scl_changed_while_scl_was_low() {
    let bus = |after: Tick| {
        let mut b = Bus::new(1_000, 100);
        b.after = after;
        b.start();
        b.address(0x55, false);
        b.bytes(&[0xAA, 0x0F]);
        b.start();
        b.address(0x55, true);
        b.byte(0xC3, false);
        b.stop();
        b.wires(500)
    };
    for settings in [vec![], unfiltered().to_vec()] {
        let want = read(bus(50), &settings);
        assert_eq!(want.len(), 7);
        for after in [0, 1, 100, 199, 200] {
            let items = read(bus(after), &settings);
            same(&items, &want, &format!("{after} ticks after SCL falls"));
        }
        // SDA there and back at two of SCL's rises, which takes several edges at the tick to say.
        let mut there_and_back = bus(200);
        let [scl, sda] = &mut there_and_back.lines[..] else {
            unreachable!()
        };
        sda.edges.extend([scl.edges[1]; 4]);
        sda.edges.extend([scl.edges[3]; 4]);
        sda.edges.sort_unstable();
        let mut items = read(there_and_back, &settings);
        items.retain(|i| i.id.kind != i2c::SHORT_PULSES);
        same(&items, &want, "there and back");
    }
}

/// Outside a transfer, both lines falling at one tick is no START, nor is SDA falling as SCL rises.
#[test]
fn both_lines_changing_at_one_tick_begin_no_transfer() {
    for (scl, sda) in [
        (vec![500], vec![500]),
        (vec![500, 900], vec![900]),
        (vec![500, 900], vec![900, 900, 900]),
        (vec![500, 900, 900, 900], vec![900, 900, 900]),
    ] {
        let line = |edges: &[Tick]| Line {
            initial: true,
            edges: edges.to_vec(),
            gaps: vec![],
        };
        let w = Wires {
            lines: vec![line(&scl), line(&sda)],
            end: 2_000,
            reversed: false,
        };
        for settings in [vec![], unfiltered().to_vec()] {
            assert_eq!(said(&read(w.clone(), &settings)), Vec::<String>::new());
        }
    }
}

/// The lows of 400 ticks with one of `long` among them: before a byte's first bit, its fifth, its
/// acknowledge, the STOP, or a repeated START; and after the START.
#[test]
fn a_clock_held_as_long_as_the_setting_is_noted_and_a_tick_less_is_not() {
    for place in 0..6 {
        for long in [49_999, 50_000, 50_001] {
            let mut b = Bus::new(100, 100);
            b.start();
            let hold = |b: &mut Bus, at| {
                if at == place {
                    b.hold = long - 200;
                }
                b.at
            };
            let mut from = [0; 6];
            from[0] = hold(&mut b, 0);
            b.address(0x50, false);
            from[1] = hold(&mut b, 1);
            b.bits(&[1, 0, 1, 0]);
            from[2] = hold(&mut b, 2);
            b.bits(&[0, 1, 0, 1]);
            from[3] = hold(&mut b, 3);
            b.bit(false);
            from[4] = hold(&mut b, 4);
            b.start();
            b.address(0x50, true);
            from[5] = hold(&mut b, 5);
            b.stop();
            let items = run(b.wires(500));
            let held: Vec<_> = of(&items, i2c::HELD).iter().map(|i| span(i)).collect();
            let low = (from[place], from[place] + long);
            let want = if long < 50_000 { vec![] } else { vec![low] };
            assert_eq!(held, want, "held {long} at place {place}");
            assert_eq!(items.len(), 5 + want.len());
        }
    }
}

/// A clock still held where the input ends has its note, cut there, once it was held for long
/// enough. Outside a transfer it has none.
#[test]
fn a_clock_held_until_the_input_ends_is_noted() {
    for (bits, sda_moves) in [(0, false), (3, false), (0, true), (3, true)] {
        for (held, noted) in [(49_999, false), (50_000, true), (70_000, true)] {
            for gap in [false, true] {
                let mut b = Bus::new(100, 100);
                b.start();
                b.address(0x50, false);
                b.bits(&[1, 0, 1][..bits]);
                let from = b.at;
                if sda_moves {
                    b.put(SDA, true, 1_000);
                    b.put(SDA, false, 2_000);
                }
                let mut w = b.wires(held);
                if gap {
                    w.end += 100;
                    w.lines[SDA].gaps.push(Span {
                        start: from + held,
                        end: w.end,
                    });
                }
                let items = run(w);
                let notes: Vec<_> = (of(&items, i2c::HELD).iter())
                    .map(|i| (span(i), i.cut))
                    .collect();
                let cut = if gap { CutBy::Gap } else { CutBy::RecordingEnd };
                let want = ((from, from + held), Some(cut));
                assert_eq!(notes, if noted { vec![want] } else { vec![] });
            }
        }
    }
    let mut b = Bus::new(100, 100);
    b.start();
    b.address(0x50, false);
    b.stop();
    b.put(SCL, false, 0);
    assert_eq!(said(&run(b.wires(90_000))).len(), 2);
}

/// Recorded from any tick on, inside a byte, with SCL or SDA low or both, a bus reads from the next
/// START on.
#[test]
fn a_recording_that_starts_inside_a_transfer_reads_from_the_next_start() {
    for (quarter, pulse) in [(2, 0), (60, 50)] {
        let mut b = Bus::new(1, quarter);
        let mut starts = vec![b.start()];
        b.address(0x2A, false);
        b.bytes(&[0x0F, 0xF0]);
        starts.push(b.start());
        b.address(0x2A, true);
        b.byte(0x81, false);
        b.stop();
        starts.push(b.start());
        b.address(0x2B, false);
        b.stop();
        let w = b.wires(500);
        let settings = [("pulse", ns(pulse))];
        let whole = read(w.clone(), &settings);
        assert_eq!(whole.len(), 9);
        let mut lows = [0; 4];
        for from in 0..starts[2] + 10 {
            let from_here = from_tick(&w, from);
            let level = |l: usize| usize::from(from_here.lines[l].initial);
            lows[level(SCL) * 2 + level(SDA)] += 1;
            let first = starts.iter().find(|&&s| s > from).copied();
            let want: Vec<Item> = (whole.iter())
                .filter(|i| first.is_some_and(|f| i.start >= f))
                .cloned()
                .collect();
            let items = read(from_here, &settings);
            assert_eq!(said(&items), said(&want), "from {from}");
            let starts =
                |items: &[Item], by| items.iter().map(|i| i.start + by).collect::<Vec<_>>();
            assert_eq!(starts(&items, from), starts(&want, 0), "from {from}");
        }
        assert!(lows.iter().all(|&n| n > 10), "{lows:?}");
    }
}

/// Which of a line's edges count at `pulse`, and the pulses passed over, by what the rule says of
/// each stretch between two edges: those too short are taken out, and of what is left an edge is
/// wherever the level changes.
fn counted(line: &Line, end: Tick, pulse: Tick) -> (Vec<Tick>, Vec<Span>) {
    let ends = line.edges.iter().copied().chain([end]);
    let starts = [Tick::MIN].into_iter().chain(line.edges.iter().copied());
    let stretches: Vec<(Tick, Tick, bool)> = (starts.zip(ends).enumerate())
        .map(|(k, (start, to))| (start, to, line.initial ^ (k % 2 == 1)))
        .collect();
    let long: Vec<_> = (stretches.iter())
        .filter(|s| s.1.saturating_sub(s.0) >= pulse)
        .collect();
    let edges = long.windows(2).filter(|w| w[0].2 != w[1].2);
    let passed = (stretches.iter())
        // The last ends only because the input does.
        .filter(|s| s.1 - s.0.max(0) < pulse && s.0 > Tick::MIN && s.1 < end)
        .filter(|s| {
            long.iter()
                .rfind(|l| l.0 < s.0 || l.0 == s.0 && l.1 < s.1)
                .unwrap()
                .2
                != s.2
        });
    (
        edges.map(|w| w[1].0).collect(),
        passed
            .map(|s| Span {
                start: s.0,
                end: s.1,
            })
            .collect(),
    )
}

/// The notes that pulses `passed` over give, by what the rule says of them: those that `transfers`
/// hold, in runs that no edge of `edges` parts.
fn runs(passed: &[Span], edges: &[Tick], transfers: &[Span]) -> Vec<(Tick, Tick)> {
    let mut out: Vec<(Tick, Tick)> = vec![];
    let mut last: Option<Tick> = None;
    for p in passed {
        let Some(t) = (transfers.iter()).find(|t| t.start < p.start && p.start <= t.end) else {
            last = None;
            continue;
        };
        let parted = |last| edges.iter().any(|&e| last <= e && e < p.start);
        let end = p.end.min(t.end);
        match out.last_mut().filter(|_| last.is_some_and(|l| !parted(l))) {
            Some(run) => run.1 = run.1.max(end),
            None => out.push((p.start, end)),
        }
        last = Some(p.start);
    }
    out
}

/// A bus with pulses put anywhere on it, as long as those that count and as those that don't; or no
/// bus at all, two lines that change at random, several times a tick now and then.
fn noisy(r: &mut fastrand::Rng, pulse: Tick) -> Wires {
    let mut b = Bus::new(100, r.i64(pulse..4 * pulse));
    if r.u8(..) < 60 {
        for line in [SCL, SDA] {
            let mut at = 0;
            for _ in 0..r.usize(..400) {
                at += [r.i64(0..3), r.i64(0..2 * pulse), r.i64(0..9 * pulse)][r.usize(..3)];
                b.edges[line].push(at.max(1));
            }
            b.at = b.at.max(at);
        }
        return b.wires(r.i64(1..3 * pulse));
    }
    b.after = r.i64(0..2 * b.quarter);
    traffic(r, &mut b, 9 * pulse);
    for _ in 0..r.usize(..60) {
        let line = r.usize(..2);
        let near = b.edges[r.usize(..2)][..].to_vec();
        let at = match r.bool() {
            true => r.i64(1..b.at),
            false => near[r.usize(..near.len())] + r.i64(-pulse..=pulse),
        };
        for _ in 0..[1, 1, r.usize(1..6)][r.usize(..3)] {
            b.pulse(line, at.max(1) + r.i64(0..pulse), r.i64(0..=pulse + 1));
        }
    }
    b.wires(r.i64(1..3 * pulse))
}

/// The decoder's filter against its rule: what a bus decodes to at a setting is what the same bus
/// decodes to with the pulses taken out of it, and a note over each run of them.
#[test]
fn what_counts_is_what_lasts_as_long_as_the_setting() {
    let (mut notes_in_all, mut items_in_all) = (0, 0);
    for seed in 0..3_000 {
        let mut r = fastrand::Rng::with_seed(seed);
        let pulse = r.i64(2..40);
        let raw = noisy(&mut r, pulse);
        let mut clean = raw.clone();
        let (mut passed, mut edges) = (vec![], vec![]);
        for l in &mut clean.lines {
            let (counts, short) = counted(l, raw.end, pulse);
            passed.extend(short);
            edges.extend(&counts);
            l.edges = counts;
        }
        passed.sort_by_key(|p| p.start);
        let held = ("held", ns(8 * pulse as u64));
        let want = read(clean, &[("pulse", ns(0)), held.clone()]);
        let mut got = read_by(raw, &[("pulse", ns(pulse as u64)), held], r.usize(1..400));
        let notes: Vec<_> = of(&got, i2c::SHORT_PULSES)
            .iter()
            .map(|i| span(i))
            .collect();
        got.retain(|i| i.id.kind != i2c::SHORT_PULSES);
        same(&got, &want, &format!("seed {seed}"));
        let transfers: Vec<Span> = (of(&want, i2c::TRANSFER).iter())
            .map(|t| Span {
                start: t.start,
                end: t.end.unwrap(),
            })
            .collect();
        assert_eq!(notes, runs(&passed, &edges, &transfers), "seed {seed}");
        notes_in_all += notes.len();
        items_in_all += want.len();
    }
    assert!(notes_in_all > 5_000, "{notes_in_all}");
    assert!(items_in_all > 30_000, "{items_in_all}");
}

/// The short pulses noted.
fn noted(items: &[Item]) -> Vec<(Tick, Tick)> {
    of(items, i2c::SHORT_PULSES)
        .iter()
        .map(|i| span(i))
        .collect()
}

/// A pulse at each place where it could be taken for something: a clock, a STOP or a START. A tick
/// under the setting it's none of them, and at the setting it is.
#[test]
fn a_pulse_of_the_setting_counts_and_one_a_tick_shorter_is_passed_over() {
    let mut b = Bus::new(1_000, 100);
    b.start();
    b.address(0x50, false);
    let at = b.at;
    b.bytes(&[0x05, 0x33]);
    b.stop();
    let plain = b.wires(500);
    let want = run(plain.clone());
    let with = |line: usize, from: Tick, length: Tick| {
        let mut w = plain.clone();
        w.lines[line].edges.extend([from, from + length]);
        w.lines[line].edges.sort_unstable();
        w
    };
    // Bit k of 0x05 is on the bus from here, SCL high from 200 ticks after.
    let bit = |k: Tick| at + 400 * k;
    let (clock, stop, start) = (bit(1) + 60, bit(1) + 260, bit(5) + 260);
    for (line, from) in [(SCL, clock), (SDA, stop), (SDA, start)] {
        for length in [1, 49] {
            let mut items = run(with(line, from, length));
            assert_eq!(noted(&items), [(from, from + length)]);
            items.retain(|i| i.id.kind != i2c::SHORT_PULSES);
            same(&items, &want, &format!("{length} ticks at {from}"));
        }
        assert_eq!(noted(&run(with(line, from, 50))), []);
    }
    let one_clock_more = run(with(SCL, clock, 50));
    assert_eq!(said(&one_clock_more)[2], "0x02, NACK");
    for (from, by) in [(stop, i2c::BY_STOP), (start, i2c::BY_START)] {
        let ended = &run(with(SDA, from, 50))[0];
        assert_eq!(
            (ended.end, word(ended, i2c::ENDED_BY)),
            (Some(from), Some(by.into()))
        );
    }
}

/// Chatter as a line changes comes to one edge, at the last change, and chatter as it doesn't to
/// none.
#[test]
fn a_run_of_chatter_comes_to_one_edge_or_none() {
    let mut b = Bus::new(1_000, 100);
    b.start();
    let at = b.at;
    b.address(0x50, false);
    b.stop();
    let w = b.wires(500);
    // At SCL's rise in the second bit, and inside its low in the fifth.
    let (rise, low) = (at + 400 + 200, at + 4 * 400 + 60);
    for more in 1..6 {
        let mut chatters = w.clone();
        let edges = &mut chatters.lines[SCL].edges;
        edges.extend((1..=2 * more).map(|k| rise + 10 * k));
        edges.extend((0..2 * more).map(|k| low + 10 * k));
        edges.sort_unstable();
        let items = run(chatters);
        let bits: Vec<_> = (items[1].seq(i2c::SENT_BITS).iter())
            .map(|e| e.at)
            .collect();
        let mut want: Vec<Tick> = (0..7).map(|k| at + 400 * k + 200).collect();
        want[1] = rise + 20 * more;
        assert_eq!(bits, want);
        let runs = [(rise, rise + 20 * more - 10), (low, low + 20 * more - 10)];
        assert_eq!(noted(&items), runs);
    }
}

/// Pulses are in one note until an edge that counts, of either line, parts them.
#[test]
fn a_run_of_short_pulses_has_one_note_and_an_edge_that_counts_ends_it() {
    let mut b = Bus::new(1_000, 1_000);
    b.start();
    let at = b.at;
    b.address(0x55, false);
    b.stop();
    // In the first bit, SDA rises 500 ticks after SCL falls, and SCL rises 1,500 after that.
    for (pulses, notes) in [
        (vec![(SCL, 100), (SDA, 300)], vec![(100, 320)]),
        (vec![(SCL, 100), (SCL, 600)], vec![(100, 120), (600, 620)]),
        (vec![(SDA, 600), (SCL, 1_900)], vec![(600, 1_920)]),
        (
            vec![(SDA, 600), (SDA, 2_100)],
            vec![(600, 620), (2_100, 2_120)],
        ),
        // One is under way at the edge, and another begins with it.
        (vec![(SCL, 490), (SCL, 600)], vec![(490, 510), (600, 620)]),
        (
            vec![(SCL, 100), (SCL, 500), (SCL, 600)],
            vec![(100, 520), (600, 620)],
        ),
    ] {
        let mut w = b.wires(500);
        for (line, from) in &pulses {
            w.lines[*line].edges.extend([at + from, at + from + 20]);
            w.lines[*line].edges.sort_unstable();
        }
        let notes: Vec<_> = notes.iter().map(|n| (at + n.0, at + n.1)).collect();
        assert_eq!(noted(&run(w)), notes, "{pulses:?}");
    }
}

/// A pulse has a note only inside a transfer. One under way at a STOP or a repeated START has it as
/// far as the transfer goes.
#[test]
fn a_pulse_outside_a_transfer_has_no_note() {
    let mut b = Bus::new(1_000, 1_000);
    let first = b.start();
    b.address(0x50, false);
    let again = b.start();
    b.address(0x51, false);
    let stop = b.stop();
    for (from, note) in [
        (500, None),
        (first - 10, None),
        (first, None),
        (first + 1, Some(first + 21)),
        (again - 10, Some(again)),
        (again, Some(again)),
        (stop - 10, Some(stop)),
        (stop + 1, None),
        (stop + 300, None),
    ] {
        let mut w = b.wires(500);
        w.lines[SCL].edges.extend([from, from + 20]);
        w.lines[SCL].edges.sort_unstable();
        let items = run(w);
        assert_eq!(items.len(), 4 + usize::from(note.is_some()));
        assert_eq!(
            noted(&items),
            Vec::from_iter(note.map(|end| (from, end))),
            "at {from}"
        );
    }
}

/// Where a tick is as long as the setting or longer nothing is passed over, not even two changes at
/// one tick; nor at 0, however short the ticks are.
#[test]
fn nothing_is_passed_over_at_a_tick_as_long_as_the_setting_or_at_0() {
    let tick = |ns| {
        Some(TickLength {
            num: ns,
            den: 1_000_000_000,
        })
    };
    // Pulses of no tick, one and two, at each of which a transfer ends.
    let ends = |tick, settings: &[(&str, Setting)]| -> Vec<Tick> {
        (0..3)
            .filter(|&length| {
                let mut b = Bus::new(100, 10);
                b.start();
                b.address(0x50, false);
                let at = b.at + 25;
                b.byte(0, true);
                b.stop();
                b.pulse(SDA, at, length);
                let items = read(Ticked(b.wires(100), tick), settings);
                assert!(noted(&items).is_empty() || items[0].end != Some(at));
                items[0].end == Some(at)
            })
            .collect()
    };
    for long in [50, 51, 100, 1_000] {
        assert_eq!(ends(tick(long), &[]), [0, 1, 2], "{long} ns");
    }
    // 50 ns is 1.2, 1.25 and 2.4 ticks at 24, 25 and 48 MS/s: a sample or two is shorter.
    let rate = |mhz: u64| {
        Some(TickLength {
            num: 1,
            den: mhz * 1_000_000,
        })
    };
    assert_eq!(ends(rate(20), &[]), [0, 1, 2]);
    assert_eq!(ends(rate(24), &[]), [2]);
    assert_eq!(ends(rate(25), &[]), [2]);
    assert_eq!(ends(rate(48), &[]), [0; 0]);
    assert_eq!(ends(tick(25), &[]), [2]);
    assert_eq!(ends(tick(10), &[]), [0; 0]);
    assert_eq!(ends(tick(10), &[("pulse", ns(0))]), [0, 1, 2]);
    assert_eq!(ends(tick(10), &[("pulse", ns(10))]), [0, 1, 2]);
}

/// How much is read at a time makes no difference, nor does going on from the state after any step.
#[test]
fn a_state_restored_at_any_step_decodes_the_rest_as_an_unbroken_run_does() {
    let (w, _) = session();
    let settings = session_settings();
    let want = read(w.clone(), &settings);
    for most in [1, 2, 3, 7, 40] {
        same(
            &read_by(w.clone(), &settings, most),
            &want,
            &format!("{most} a read"),
        );
        let (mut h, a) = host(w.clone(), &settings, most);
        let written = run_restored(&mut h, a, 1).remove(0);
        same(&items_of(&h, a), &want, &format!("{most} a read, restored"));
        let longest = written.iter().map(Vec::len).max();
        assert!(longest.is_some_and(|n| n < 80), "{longest:?} bytes");
    }
}

#[test]
fn a_cut_short_long_or_changed_state_is_refused_or_restores_without_a_panic() {
    let (mut h, a) = host(session().0, &session_settings(), 1);
    let written = run_restored(&mut h, a, 1).remove(0);
    for some in written.chunks(written.len() / 8) {
        refuses_broken_states(&i2c::factory(), h.settings(a), some);
    }
}

/// A window anywhere, from the checkpoints a pass kept, and so inside a byte, a clock held and a run
/// of chatter.
#[test]
fn an_exact_window_gives_the_items_the_pass_does() {
    let (w, [held, chatter]) = session();
    let settings = session_settings();
    let whole = read(w.clone(), &settings);
    let byte = of(&whole, i2c::BYTE)[1];
    let byte = Span {
        start: byte.start,
        end: byte.end.unwrap(),
    };
    let (mut h, a) = host(w.clone(), &settings, 3);
    h.keep_checkpoints(a, Keeping::new(1, 16 << 20)).unwrap();
    h.run_until(|_| false).unwrap();
    let meets =
        |i: &Item, s: Span| i.start < s.end && i.end.is_none_or(|e| e.max(i.start + 1) > s.start);
    let bare = |i: &Item| {
        let mut i = i.clone();
        i.seqs.clear();
        format!("{i:?}")
    };
    for start in (900..w.end).step_by(7) {
        for length in [1, 40, 700] {
            let window = Span {
                start,
                end: start + length,
            };
            let d = h.derive(a, window).unwrap();
            assert!(!d.provisional);
            // From the last checkpoint before it, which is at a byte's start or a condition.
            let from = d.restored.unwrap_or(0);
            for inside in [held, chatter, byte] {
                if inside.start < start && start < inside.end {
                    assert!(from >= inside.start - 4 * 240, "{window:?} from {from}");
                }
            }
            h.run_until(|h| h.window_settled(d.window)).unwrap();
            let run = h.window_run(d.window, a).unwrap();
            let got: Vec<&Item> = (run.store().items().values())
                .filter(|i| meets(i, window))
                .collect();
            let want: Vec<&Item> = whole.iter().filter(|i| meets(i, window)).collect();
            assert_eq!(got.len(), want.len(), "{window:?}");
            for i in want {
                let g = got.iter().find(|g| g.id == i.id).unwrap();
                assert!(g.end.is_none() || bare(g) == bare(i), "{window:?}: {g:?}");
            }
            h.retire(d.window);
        }
    }
}

/// How far a view says it has decoded goes on over a quiet bus, and a transfer ends without waiting
/// for the next.
#[test]
fn a_quiet_bus_settles_as_it_goes() {
    let mut b = Bus::new(1_000, 100);
    b.start();
    b.address(0x50, false);
    let stop = b.stop();
    let w = Slow(b.wires(100_000));
    let (mut h, a) = host(w, &[], usize::MAX);
    h.run_until(|h| h.settled(a) > stop).unwrap();
    assert!(h.settled(a) < stop + 3_000, "{}", h.settled(a));
    assert!(items_of(&h, a).iter().all(|i| i.end.is_some()));
    h.run_until(|h| h.settled(a) > 50_000).unwrap();
    assert!((50_000..60_000).contains(&h.settled(a)), "{}", h.settled(a));
}

/// Chatter without end inside a byte: the transfer is cut where one frame can hold no more, saying
/// so, and the next is read.
#[test]
fn a_byte_with_too_many_edges_is_cut_there() {
    let mut b = Bus::new(1_000, 100);
    b.start();
    b.address(0x50, false);
    b.bits(&[1, 0, 1]);
    let from = b.at + 20;
    b.edges[SDA].extend((0..70_000).map(|k| from + k));
    b.at += 80_000;
    b.stop();
    b.start();
    b.address(0x51, true);
    b.stop();
    let items = run(b.wires(500));
    let schema = i2c::schema();
    let dense = &schema.causes[usize::from(i2c::DENSE_CUT.0)];
    let byte = of(&items, i2c::BYTE)[0];
    assert_eq!(
        byte.status,
        Some(Status::Incomplete(i2c::DENSE_CUT)),
        "{dense}"
    );
    assert_eq!(
        (items[0].cut, byte.cut),
        (Some(CutBy::TooDense), Some(CutBy::TooDense))
    );
    assert_eq!(items[0].end, byte.end);
    assert_eq!(said_of(&items, &[i2c::TRANSFER])[1], "Read 0x51, 0 bytes");
}

/// What a view takes from the definition alone: a byte's text, which an address has none of, the
/// clock's rate over either, and that SDA is painted by who drives it.
#[test]
fn a_byte_has_text_both_kinds_measure_the_clock_and_sda_is_shared() {
    let schema = i2c::schema();
    let kind = |k| schema.kind(k).unwrap();
    assert_eq!(kind(i2c::BYTE).text, Some(i2c::DATA));
    let texts = schema.kinds.iter().filter(|k| k.text.is_some()).count();
    assert_eq!(texts, 1);
    for k in [i2c::ADDRESS, i2c::BYTE] {
        let m = kind(k).measure.as_ref().unwrap();
        assert_eq!((m.what, &*m.port), (Measure::Rate, "SCL"));
    }
    let shared: Vec<bool> = i2c::factory()
        .definition()
        .ports
        .iter()
        .map(|p| p.shared)
        .collect();
    assert_eq!(shared, [false, true]);
}

/// A box shows the first of these that fits it. An address's narrowest says it is one, beside data
/// bytes that show their value alone.
#[test]
fn an_address_never_reads_as_a_data_byte() {
    let mut b = Bus::new(1_000, 100);
    b.start();
    b.address(0x50, false);
    b.byte(0x51, true);
    b.start();
    b.bytes(&[0b1111_0100, 0xA5]);
    b.stop();
    let items = run(b.wires(500));
    let schema = i2c::schema();
    let boxes = |i: &Item| -> Vec<String> {
        let labels = schema.labels(i.id.kind).iter();
        let applies = labels.filter(|l| l.applies(i));
        applies.map(|l| schema.label_text(l, i)).collect()
    };
    assert_eq!(
        boxes(&items[1]),
        ["Write 0x50, ACK", "Write 0x50", "to 0x50"]
    );
    assert_eq!(boxes(&items[2]), ["0x51, ACK", "0x51"]);
    let low = ["low bits 0xA5, ACK", "low bits 0xA5", "low 0xA5"];
    assert_eq!(boxes(&items[5]), low);
}

/// What a decoder of whole items reads without the elements: of a byte its value, acknowledge and
/// place, and of a transfer its address, direction and how it ended.
#[test]
fn whole_items_hold_what_a_stacked_decoder_reads() {
    let mut b = Bus::new(1_000, 100);
    b.start();
    b.address(0x2C, false);
    b.bytes(&[0x10, 0x20]);
    b.byte(0x30, false);
    b.stop();
    let mut w = b.wires(500);
    let read_of = |items: &[Item]| {
        let bytes: Vec<_> = (of(items, i2c::BYTE).iter())
            .map(|i| [i2c::DATA, i2c::ACK, i2c::PLACE].map(|f| word(i, f)))
            .collect();
        let t = &items[0];
        (
            bytes,
            [i2c::TO, i2c::DIR, i2c::ENDED_BY].map(|f| word(t, f)),
            t.cut,
        )
    };
    let (acked, not) = (i2c::ACKED.into(), i2c::NOT_ACKED.into());
    let bytes = vec![
        [Some(0x10), Some(acked), Some(1)],
        [Some(0x20), Some(acked), Some(2)],
        [Some(0x30), Some(not), Some(3)],
    ];
    let to = Some(0x2C);
    let stopped = (
        bytes.clone(),
        [to, Some(0), Some(i2c::BY_STOP.into())],
        None,
    );
    assert_eq!(read_of(&run(w.clone())), stopped);
    w.end = b.at - 600;
    let cut = (bytes, [to, Some(0), None], Some(CutBy::RecordingEnd));
    assert_eq!(read_of(&run(w)), cut);
}
