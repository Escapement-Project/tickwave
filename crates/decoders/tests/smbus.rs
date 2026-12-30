//! SMBus on synthetic buses, over I2C. What's expected is what the controller and the devices were
//! told to send, by the System Management Bus specification 3.3.1, whose sections are given. No
//! recording of a real SMBus is among the fixtures, so all of this rests on the specification.

mod common;

use common::i2c_wire::{Bus, SCL, SDA, from_tick};
use common::*;
use escapement_tickwave_decode::{
    AnalysisId, CutBy, FieldId, Host, InputSpec, Item, KindId, Measure, Reason, Ref, Setting,
    Source, Span, Status, Tick, TickLength, Value,
    testing::{Checks, Layer},
};
use escapement_tickwave_decoders::{
    i2c,
    smbus::{self, *},
};

/// Ticks of a nanosecond in a microsecond and in a millisecond.
const US: Tick = 1_000;
const MS: Tick = 1_000_000;
/// A quarter of a clock at 100 kHz.
const QUARTER: Tick = 2_500;

type Settings = Vec<(&'static str, Setting)>;

/// I2C as it comes on `source`, at most `most` ticks of its edges a read, and SMBus on it.
fn host(
    source: impl Source + Clone + 'static,
    settings: &[(&str, Setting)],
    most: usize,
) -> (Host, [AnalysisId; 2]) {
    let mut h = Host::default();
    let input = wire(Few { of: source, most }, None);
    let i = add(&mut h, "i2c", i2c::factory(), input, &[]);
    let input = InputSpec::Upstream(i);
    let s = add(&mut h, "smbus", smbus::factory(), input, settings);
    (h, [i, s])
}

fn items_of(h: &Host, a: AnalysisId) -> Vec<Item> {
    let mut items: Vec<Item> = h.store(a).items().values().cloned().collect();
    items.sort_by_key(|i| (i.start, i.id));
    items
}

/// I2C's items and SMBus's.
fn both(source: impl Source + Clone + 'static, settings: &[(&str, Setting)]) -> [Vec<Item>; 2] {
    let (mut h, on) = host(source, settings, usize::MAX);
    h.run_until(|_| false).unwrap();
    for a in on {
        assert_eq!(h.stopped(a), None);
        assert_eq!(h.left_open(a).1, 0);
        fits_its_rows(&h, a);
    }
    on.map(|a| items_of(&h, a))
}

fn read(source: impl Source + Clone + 'static, settings: &[(&str, Setting)]) -> Vec<Item> {
    let [_, items] = both(source, settings);
    items
}

fn of(items: &[Item], kind: KindId) -> Vec<&Item> {
    items.iter().filter(|i| i.id.kind == kind).collect()
}

/// The one item of `kind`.
fn the(items: &[Item], kind: KindId) -> &Item {
    let [one] = of(items, kind)[..] else {
        panic!("{:?} of {kind:?}", said(items))
    };
    one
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

fn text(i: &Item, f: FieldId) -> Option<String> {
    match &i.field(f)?.value {
        Value::Text(t) => Some(t.to_string()),
        _ => None,
    }
}

fn span(i: &Item) -> (Tick, Tick) {
    (i.start, i.end.unwrap())
}

/// Each item as a view heads it.
fn said(items: &[Item]) -> Vec<String> {
    let schema = smbus::schema();
    items.iter().map(|i| schema.heading(i)).collect()
}

fn choice(of: &'static str) -> Setting {
    Setting::Name(of.into())
}

fn list(of: &[i64]) -> Setting {
    Setting::List(of.to_vec())
}

fn pecs(of: &'static str) -> Settings {
    vec![("pec", choice(of))]
}

fn no_blocks(pec: &'static str) -> Settings {
    vec![("pec", choice(pec)), ("blocks", choice("none"))]
}

fn blocks_of(pec: &'static str, commands: &[i64]) -> Settings {
    vec![
        ("pec", choice(pec)),
        ("blocks", choice("listed")),
        ("block_commands", list(commands)),
    ]
}

/// The CRC-8 of 6.4.1.3 a bit at a time, as a shift register rather than as the decoder has it.
fn crc(bytes: &[u8]) -> u8 {
    let mut register = [false; 8];
    for bit in bytes
        .iter()
        .flat_map(|b| (0..8).rev().map(move |k| b >> k & 1 == 1))
    {
        let out = register[7] ^ bit;
        register.copy_within(0..7, 1);
        register[0] = out;
        register[1] ^= out;
        register[2] ^= out;
    }
    (0..8).map(|k| u8::from(register[k]) << k).sum()
}

/// A bus at 100 kHz with one message on it already, a Quick Command (6.5.1), so that the next is seen
/// to begin where it does.
fn bus() -> Bus {
    let mut b = Bus::new(20 * US, QUARTER);
    send(&mut b, 0x33, Some(&[]), None, None);
    b
}

/// Sends what a controller writes to `address` and what it reads, whichever there are, and a PEC
/// after them where `pec` says, `wrong` its bits flipped. A read's last byte isn't acknowledged.
/// Gives where its START and its STOP are.
fn send(
    b: &mut Bus,
    address: u8,
    written: Option<&[u8]>,
    got: Option<&[u8]>,
    pec: Option<u8>,
) -> (Tick, Tick) {
    let mut all = vec![];
    let mut from = None;
    if let Some(bytes) = written {
        from = Some(b.start());
        b.address(address, false);
        b.bytes(bytes);
        all.push(address << 1);
        all.extend(bytes);
    }
    let code = |all: &[u8]| pec.map(|wrong| crc(all) ^ wrong);
    if let Some(bytes) = got {
        let at = b.start();
        from = from.or(Some(at));
        b.address(address, true);
        all.push(address << 1 | 1);
        all.extend(bytes);
        let bytes: Vec<u8> = bytes.iter().copied().chain(code(&all)).collect();
        for (k, &v) in bytes.iter().enumerate() {
            b.byte(v, k + 1 < bytes.len());
        }
    } else if let Some(code) = code(&all) {
        b.byte(code, true);
    }
    (from.unwrap(), b.stop())
}

/// The messages after the bus's first.
fn messages(items: &[Item]) -> Vec<&Item> {
    of(items, MESSAGE).split_off(1)
}

/// How one message on a bus of its own is said, with what's below it.
fn one(
    address: u8,
    written: Option<&[u8]>,
    got: Option<&[u8]>,
    pec: Option<u8>,
    settings: &[(&str, Setting)],
) -> Vec<String> {
    let mut b = bus();
    send(&mut b, address, written, got, pec);
    let items = read(b.wires(20 * US), settings);
    said(&items).split_off(1)
}

/// Every protocol of 6.5 at the lengths it has and no other, without a PEC and with one, by hand.
#[test]
fn each_protocol_is_named_with_what_it_moves() {
    let block: Vec<u8> = [&[6][..], b"tickwa"].concat();
    let written: Vec<u8> = [&[0x21, 6][..], b"tickwa"].concat();
    type Case<'a> = (Option<&'a [u8]>, Option<&'a [u8]>, &'a str, &'a [&'a str]);
    let cases: [Case<'_>; 16] = [
        (Some(&[]), None, "Quick Command 0x0B: Write", &[]),
        (None, Some(&[]), "Quick Command 0x0B: Read", &[]),
        (
            Some(&[0x09]),
            None,
            "Send Byte 0x0B, command 0x09",
            &["command 0x09"],
        ),
        (
            None,
            Some(&[0x5A]),
            "Receive Byte 0x0B: 0x5A",
            &["data 0x5A"],
        ),
        (
            Some(&[0x10, 0x5A]),
            None,
            "Write Byte 0x0B, command 0x10: 0x5A",
            &["command 0x10", "data 0x5A"],
        ),
        (
            Some(&[0x10, 0x34, 0x12]),
            None,
            "Write Word 0x0B, command 0x10: 0x1234",
            &["command 0x10", "data 0x1234"],
        ),
        (
            Some(&[0x10]),
            Some(&[0x5A]),
            "Read Byte 0x0B, command 0x10: 0x5A",
            &["command 0x10", "data 0x5A"],
        ),
        (
            Some(&[0x10]),
            Some(&[0x34, 0x12]),
            "Read Word 0x0B, command 0x10: 0x1234",
            &["command 0x10", "data 0x1234"],
        ),
        (
            Some(&[0x10, 0x34, 0x12]),
            Some(&[0x78, 0x56]),
            "Process Call 0x0B, command 0x10: 0x1234, then 0x5678",
            &["command 0x10", "data 0x1234", "data 0x5678"],
        ),
        (
            Some(&written),
            None,
            "Block Write 0x0B, command 0x21: 6 bytes",
            &["command 0x21", "count 6", "\"tickwa\""],
        ),
        (
            Some(&[0x21]),
            Some(&block),
            "Block Read 0x0B, command 0x21: 6 bytes",
            &["command 0x21", "count 6", "\"tickwa\""],
        ),
        (
            Some(&[0x21, 1, 0x7F]),
            Some(&block),
            "Block Write-Block Read Process Call 0x0B, command 0x21: 1 byte written, 6 bytes read",
            &["command 0x21", "count 1", "7F", "count 6", "\"tickwa\""],
        ),
        (
            Some(&[0x10, 0x44, 0x33, 0x22, 0x11]),
            None,
            "Write 32 0x0B, command 0x10: 0x11223344",
            &["command 0x10", "data 0x11223344"],
        ),
        (
            Some(&[0x10]),
            Some(&[0x44, 0x33, 0x22, 0x11]),
            "Read 32 0x0B, command 0x10: 0x11223344",
            &["command 0x10", "data 0x11223344"],
        ),
        (
            Some(&[0x10, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11]),
            None,
            "Write 64 0x0B, command 0x10: 0x1122334455667788",
            &["command 0x10", "data 0x1122334455667788"],
        ),
        (
            Some(&[0x10]),
            Some(&[0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11]),
            "Read 64 0x0B, command 0x10: 0x1122334455667788",
            &["command 0x10", "data 0x1122334455667788"],
        ),
    ];
    for (w, r, head, parts) in cases {
        let want: Vec<&str> = [head].into_iter().chain(parts.iter().copied()).collect();
        assert_eq!(one(0x0B, w, r, None, &no_blocks("none")), want);
        if head.starts_with("Quick") {
            continue;
        }
        // With a PEC, right and then wrong.
        let got = one(0x0B, w, r, Some(0), &no_blocks("all"));
        assert_eq!(got[..want.len()], want);
        assert_eq!(got.len(), want.len() + 1);
        let code = got[want.len()].strip_prefix("PEC 0x").unwrap();
        let sent = u8::from_str_radix(code, 16).unwrap();
        let got = one(0x0B, w, r, Some(0x40), &no_blocks("all"));
        assert_eq!(got[..want.len()], want);
        let wrong = format!("PEC 0x{:02X}, should be 0x{sent:02X}", sent ^ 0x40);
        assert_eq!(got[want.len()..], [wrong, "Wrong PEC".into()]);
    }
}

/// What a message is said to be, why its protocol isn't known, and whether its last byte is right as
/// a PEC.
type Unsure = (String, Option<Reason>, Option<u64>);

fn unsure(m: &Item) -> Unsure {
    let head = smbus::schema().heading(m);
    (head, why(m, PROTOCOL), word(m, LAST_BYTE))
}

fn unsure_of(w: Option<&[u8]>, r: Option<&[u8]>, settings: &[(&str, Setting)]) -> Unsure {
    let mut b = bus();
    send(&mut b, 0x0B, w, r, None);
    let items = read(b.wires(20 * US), settings);
    unsure(messages(&items)[0])
}

/// A last byte that may be a PEC or data is said to be either, whatever its value, until a setting
/// says which. The settings go by device.
#[test]
fn only_a_setting_says_whether_a_last_byte_is_a_pec() {
    let right = crc(&[0x16, 0x10]);
    for (last, as_pec) in [(right, 0), (right ^ 1, 1)] {
        let w = [0x10, last];
        let either =
            format!("0x0B, command 0x10: 0x{last:02X}, as Write Byte or Send Byte with PEC");
        let got = unsure_of(Some(&w), None, &[]);
        assert_eq!(got, (either, Some(PEC_UNSAID), Some(as_pec)));
        let write = format!("Write Byte 0x0B, command 0x10: 0x{last:02X}");
        let send = "Send Byte 0x0B, command 0x10".to_owned();
        let listed =
            |of: &[i64]| -> Settings { vec![("pec", choice("listed")), ("pec_devices", list(of))] };
        for (settings, want) in [
            (pecs("none"), &write),
            (pecs("all"), &send),
            (listed(&[0x0A, 0x0B]), &send),
            (listed(&[0x0A]), &write),
            (listed(&[]), &write),
        ] {
            let got = unsure_of(Some(&w), None, &settings);
            assert_eq!(got, (want.clone(), None, None), "{settings:?}");
        }
    }
}

/// A count that may be data is said to be either too, until a setting says what the command is.
#[test]
fn only_a_setting_says_whether_a_byte_is_a_count() {
    let none = pecs("none");
    let w: &[u8] = &[0x20, 1, 0x41];
    let either = "0x0B, command 0x20: 0x01 0x41, as Write Word or Block Write";
    let got = unsure_of(Some(w), None, &none);
    assert_eq!(got, (either.into(), Some(COUNT_UNSAID), None));
    let word = "Write Word 0x0B, command 0x20: 0x4101";
    let block = "Block Write 0x0B, command 0x20: 1 byte";
    for (settings, want) in [
        (no_blocks("none"), word),
        (blocks_of("none", &[0x0B20]), block),
        // The same command of another device, and another command of the same.
        (blocks_of("none", &[0x0A20, 0x0B21]), word),
    ] {
        let got = unsure_of(Some(w), None, &settings);
        assert_eq!(got, (want.into(), None, None), "{settings:?}");
    }
    let got = unsure_of(Some(&[0x20]), Some(&[1, 0x41]), &none);
    let either = "0x0B, command 0x20: 0x01 0x41, as Read Word or Block Read";
    assert_eq!(got, (either.into(), Some(COUNT_UNSAID), None));
    let got = unsure_of(Some(&[0x20, 1, 7]), Some(&[1, 8]), &none);
    let either = "0x0B, command 0x20: 0x01 0x07 0x01 0x08, as Process Call or Block Write-Block Read \
                  Process Call";
    assert_eq!(got, (either.into(), Some(COUNT_UNSAID), None));
    // Neither setting, where both matter.
    let got = unsure_of(Some(&[0x20, 1, 0x41]), None, &[]);
    let any = "0x0B, command 0x20: 0x01 0x41, as Write Word, Block Write or Write Byte with PEC";
    assert_eq!(got, (any.into(), Some(PEC_UNSAID), Some(1)));
}

/// A message that fits one protocol follows it, whatever the settings say.
#[test]
fn a_setting_never_rules_out_the_only_protocol_that_fits() {
    for settings in [pecs("all"), pecs("none"), no_blocks("not said")] {
        let quick = unsure_of(Some(&[]), None, &settings).0;
        assert_eq!(quick, "Quick Command 0x0B: Write");
        let block = unsure_of(Some(&[0x20]), Some(&[5, 1, 2, 3, 4, 5]), &settings).0;
        assert_eq!(block, "Block Read 0x0B, command 0x20: 5 bytes");
    }
    let settings = blocks_of("none", &[0x0B10]);
    let got = unsure_of(Some(&[0x10, 0x5A]), None, &settings).0;
    assert_eq!(got, "Write Byte 0x0B, command 0x10: 0x5A");
}

/// A Quick Command has no PEC, so one byte is never both (6.4).
#[test]
fn a_message_of_one_byte_is_never_a_quick_command_with_a_pec() {
    let got = unsure_of(Some(&[0x09]), None, &[]);
    assert_eq!(got, ("Send Byte 0x0B, command 0x09".into(), None, None));
    let got = unsure_of(None, Some(&[0x5A]), &[]);
    assert_eq!(got, ("Receive Byte 0x0B: 0x5A".into(), None, None));
}

/// The address resolution protocol's messages have a PEC whatever `pec` says (6.6.3).
#[test]
fn the_default_address_always_has_a_pec() {
    for settings in [vec![], pecs("none")] {
        let got = one(0x61, Some(&[0x01]), None, Some(0), &settings);
        let sum = crc(&[0xC2, 0x01]);
        let want = ["Send Byte 0x61, command 0x01", "command 0x01"];
        assert_eq!(got[..2], want);
        assert_eq!(got[2..], [format!("PEC 0x{sum:02X}")]);
    }
}

/// A block may be as long as its count can say (6.5.7), its bytes 32 to an item, as text where all of
/// an item's are.
#[test]
fn a_block_is_given_whole_at_any_length() {
    for n in [0_usize, 1, 31, 32, 33, 64, 254, 255] {
        for pec in [None, Some(0)] {
            let data: Vec<u8> = (0..n).map(|k| k as u8).collect();
            let r = [&[n as u8][..], &data].concat();
            let w = [&[0x20][..], &r].concat();
            let all = if pec.is_some() { "all" } else { "none" };
            let settings = blocks_of(all, &[0x0B20]);
            for (w, r, head) in [(&w[..], None, "Write"), (&[0x20], Some(&r[..]), "Read")] {
                let mut b = bus();
                send(&mut b, 0x0B, Some(w), r, pec);
                let items = read(b.wires(20 * US), &settings);
                let bytes = if n == 1 { "byte" } else { "bytes" };
                let want = format!("Block {head} 0x0B, command 0x20: {n} {bytes}");
                assert_eq!(said(&items)[1], want);
                assert_eq!(word(the(&items, COUNT), VALUE), Some(n as u64));
                let mut got = vec![];
                for i in of(&items, BLOCK) {
                    let Value::Bits { bytes, .. } = &i.field(VALUE).unwrap().value else {
                        panic!("{i:?}")
                    };
                    assert!(bytes.len() == 32 || got.len() + bytes.len() == n);
                    got.extend(bytes.iter().copied());
                }
                assert_eq!(got, data);
                assert_eq!(of(&items, PEC).len(), pec.iter().len());
            }
        }
    }
    // A character that isn't printable makes an item hex, and leaves the next as text.
    let text = [&[33][..], b"0123456789abcdefghijklmnopqrst\n!~"].concat();
    let got = one(0x0B, Some(&[0x20]), Some(&text), None, &pecs("none"));
    let hex: Vec<String> = text[1..33].iter().map(|b| format!("{b:02X}")).collect();
    assert_eq!(got[3..], [hex.join(" "), "\"~\"".into()]);
}

/// A process call's two blocks have 255 bytes at most between them (6.5.8).
#[test]
fn a_block_process_call_has_no_more_than_255_bytes() {
    for (m, n, fits) in [
        (100, 155, true),
        (100, 156, false),
        (0, 255, true),
        (255, 1, false),
    ] {
        let block = |n: u8| [vec![n], vec![7; n.into()]].concat();
        let w = [vec![0x20], block(m)].concat();
        let got = one(0x0B, Some(&w), Some(&block(n)), None, &pecs("none"));
        let want = match fits {
            true => format!(
                "Block Write-Block Read Process Call 0x0B, command 0x20: {m} bytes written, {n} bytes read"
            ),
            false => "Not SMBus 0x0B".into(),
        };
        assert_eq!(got[0], want);
    }
}

/// A notification is a write to the host of a device's address and two bytes, never with a PEC (6.5.9),
/// and an alert's answer is a device's address, with one or without (A.2). The bit after each address
/// means nothing.
#[test]
fn the_host_and_alert_addresses_have_one_protocol_each() {
    for low in [0, 1] {
        for settings in [vec![], pecs("all")] {
            let got = one(0x08, Some(&[0x16 | low, 0x34, 0x12]), None, None, &settings);
            let want = [
                "Host Notify 0x08: 0x1234 from 0x0B",
                "device 0x0B",
                "data 0x1234",
            ];
            assert_eq!(got, want);
            let got = one(0x0C, None, Some(&[0x16 | low]), None, &settings);
            assert_eq!(got, ["Alert Response 0x0C: from 0x0B", "device 0x0B"]);
            let got = one(0x0C, None, Some(&[0x16 | low]), Some(0), &settings);
            let sum = crc(&[0x19, 0x16 | low]);
            let want = ["Alert Response 0x0C: from 0x0B", "device 0x0B"];
            assert_eq!(got[..2], want);
            assert_eq!(got[2..], [format!("PEC 0x{sum:02X}")]);
        }
    }
    let got = one(0x0C, None, Some(&[0x16]), Some(2), &[]);
    assert_eq!(got[3], "Wrong PEC");
    for (address, w, r) in [
        // To an alert: a write, a write and a read, three bytes, and no byte.
        (0x0C, Some(&[][..]), None),
        (0x0C, Some(&[1]), None),
        (0x0C, Some(&[1]), Some(&[0x16][..])),
        (0x0C, None, Some(&[1, 2, 3])),
        (0x0C, None, Some(&[])),
        // To a host: a read, a byte too few and one too many.
        (0x08, None, Some(&[0x16])),
        (0x08, Some(&[0x16, 1]), None),
        (0x08, Some(&[0x16, 1, 2, 3]), None),
        (0x08, Some(&[0x16, 1, 2]), Some(&[1])),
    ] {
        let got = one(address, w, r, None, &[]);
        assert_eq!(got, [format!("Not SMBus 0x{address:02X}")]);
    }
}

/// Sends each of `bytes`, address and all, in a transfer of its own that begins with a START, with
/// whether each is acknowledged, and then a STOP.
fn raw(b: &mut Bus, transfers: &[&[(u8, bool)]]) {
    for bytes in transfers {
        b.start();
        bytes.iter().for_each(|&(v, ack)| b.byte(v, ack));
    }
    b.stop();
}

const YES: bool = true;
const NO: bool = false;

fn raw_of(transfers: &[&[(u8, bool)]], settings: &[(&str, Setting)]) -> (Vec<Item>, Unsure) {
    let mut b = bus();
    raw(&mut b, transfers);
    let items = read(b.wires(20 * US), settings);
    let got = unsure(messages(&items)[0]);
    (items, got)
}

/// What a device doesn't acknowledge stops a controller, so the message's protocol isn't known: only
/// what it could be, where its last byte is the one refused.
#[test]
fn a_message_refused_isnt_named_as_if_it_were_whole() {
    let sum = crc(&[0x16, 0x10, 0x5A]);
    type Case<'a> = (&'a [&'a [(u8, bool)]], &'a str, u16);
    let cases: [Case<'_>; 7] = [
        (&[&[(0x16, NO)]], "0x0B: no answer", smbus::NO_ANSWER),
        (&[&[(0x17, NO)]], "0x0B: no answer", smbus::NO_ANSWER),
        (
            &[&[(0x16, YES), (0x10, NO)]],
            "0x0B, command 0x10: Send Byte or a longer message cut short",
            COMMAND_REFUSED,
        ),
        (
            &[&[(0x16, YES), (0x10, YES), (0x5A, NO)]],
            "0x0B, command 0x10: 0x5A, as Write Byte or a longer message cut short",
            DATA_REFUSED,
        ),
        // The controller goes on, which shows nothing more.
        (
            &[&[(0x16, YES), (0x10, NO), (0x5A, YES)]],
            "0x0B, command 0x10: command refused",
            COMMAND_REFUSED,
        ),
        (
            &[&[(0x16, YES), (0x10, YES)], &[(0x17, NO)]],
            "0x0B, command 0x10: no answer to the read",
            READ_UNANSWERED,
        ),
        (
            &[&[(0x16, YES), (0x10, NO)], &[(0x17, YES), (0x5A, NO)]],
            "0x0B, command 0x10: command refused",
            COMMAND_REFUSED,
        ),
    ];
    for (transfers, head, what) in cases {
        let (items, got) = raw_of(transfers, &pecs("none"));
        assert_eq!(got, (head.into(), Some(CUT_SHORT), None));
        assert_eq!(word(messages(&items)[0], REFUSED), Some(what.into()));
        let commands = usize::from(head.contains("command 0x10"));
        assert_eq!(items.len(), 2 + commands, "{:?}", said(&items));
        assert_eq!(of(&items, COMMAND).len(), commands);
    }
    // A device may refuse a PEC (6.4.1.2), so whether that is right shows here.
    for (last, as_pec) in [(sum, 0), (sum ^ 1, 1)] {
        let message: &[(u8, bool)] = &[(0x16, YES), (0x10, YES), (0x5A, YES), (last, NO)];
        let (_, got) = raw_of(&[message], &no_blocks("all"));
        let head = format!(
            "0x0B, command 0x10: 0x5A 0x{last:02X}, as Write Byte with PEC or a longer message cut short"
        );
        assert_eq!(got, (head, Some(CUT_SHORT), Some(as_pec)));
    }
    // A host refuses what a device sends it, a device has no command there, and three bytes are all.
    let (_, got) = raw_of(&[&[(0x10, YES), (0x16, NO)]], &[]);
    assert_eq!(got, ("0x08: data refused".into(), Some(CUT_SHORT), None));
    let all: &[(u8, bool)] = &[(0x10, YES), (0x16, YES), (0x34, YES), (0x12, NO)];
    let (items, _) = raw_of(&[all], &[]);
    assert_eq!(
        word(messages(&items)[0], PROTOCOL),
        Some(HOST_NOTIFY.into())
    );
    let more: &[(u8, bool)] = &[(0x10, YES), (0x16, YES), (0x34, YES), (0x12, YES), (1, NO)];
    assert_eq!(
        raw_of(&[more], &[]).1,
        ("Not SMBus 0x08".into(), None, None)
    );
    // An alert that nobody has is answered by nobody.
    let (items, got) = raw_of(&[&[(0x19, NO)]], &[]);
    assert_eq!(
        got,
        ("Alert Response 0x0C: no device answers".into(), None, None)
    );
    assert_eq!(why(messages(&items)[0], FROM), Some(NO_ALERT));
    assert!(messages(&items)[0].field(REFUSED).is_none());
}

/// What no protocol has.
#[test]
fn what_follows_no_protocol_is_not_smbus() {
    type Case<'a> = (&'a [&'a [(u8, bool)]], &'a str);
    let cases: [Case<'_>; 12] = [
        // A read whose last byte is acknowledged, and one that goes on after a byte that isn't.
        (&[&[(0x17, YES), (0x5A, YES)]], "0x0B"),
        (&[&[(0x17, YES), (0x5A, NO), (0x5A, NO)]], "0x0B"),
        // A write and a read of two devices, a read and then a write, two writes, and three transfers.
        (
            &[&[(0x16, YES), (0x10, YES)], &[(0x19, YES), (1, NO)]],
            "0x0B",
        ),
        (&[&[(0x17, YES), (0x10, NO)], &[(0x16, YES)]], "0x0B"),
        (
            &[&[(0x16, YES), (0x10, YES)], &[(0x16, YES), (1, YES)]],
            "0x0B",
        ),
        (
            &[
                &[(0x16, YES), (0x10, YES)],
                &[(0x17, YES), (1, NO)],
                &[(0x17, YES), (1, NO)],
            ],
            "0x0B",
        ),
        // A write of six bytes after a command, and a read of six that aren't a block.
        (
            &[&[
                (0x16, YES),
                (0x10, YES),
                (1, YES),
                (2, YES),
                (3, YES),
                (4, YES),
                (5, YES),
                (6, YES),
            ]],
            "0x0B",
        ),
        (
            &[
                &[(0x16, YES), (0x10, YES)],
                &[
                    (0x17, YES),
                    (9, YES),
                    (9, YES),
                    (9, YES),
                    (9, YES),
                    (9, YES),
                    (9, NO),
                ],
            ],
            "0x0B",
        ),
        // A read of nothing after a command, and of a byte after nothing.
        (&[&[(0x16, YES), (0x10, YES)], &[(0x17, YES)]], "0x0B"),
        (&[&[(0x16, YES)], &[(0x17, YES), (1, NO)]], "0x0B"),
        // I2C's general call and a 10-bit address.
        (&[&[(0x00, YES), (0x06, YES)]], "0x00"),
        (&[&[(0xF0, YES), (0x50, YES), (1, YES)]], "0x78"),
    ];
    for (transfers, address) in cases {
        let (items, got) = raw_of(transfers, &pecs("none"));
        let head = format!("Not SMBus {address}");
        assert_eq!(got, (head, None, None), "{transfers:?}");
        assert_eq!(items.len(), 2);
    }
    // A byte that a STOP or a START cuts short.
    for repeated in [false, true] {
        let mut b = bus();
        b.start();
        b.address(0x0B, false);
        b.byte(0x10, true);
        b.bits(&[1, 0, 1]);
        if repeated {
            b.start();
            b.address(0x0B, true);
            b.byte(0x5A, false);
        }
        b.stop();
        let items = read(b.wires(20 * US), &[]);
        assert_eq!(said(&items)[1..], ["Not SMBus 0x0B"]);
    }
    // A START and a STOP with nothing between them have no address.
    let mut b = bus();
    b.start();
    b.stop();
    let items = read(b.wires(20 * US), &[]);
    let m = messages(&items)[0];
    assert_eq!(word(m, PROTOCOL), Some(NOT_SMBUS.into()));
    assert_eq!(why(m, TO), Some(NO_ADDRESS));
}

/// A read that input begins with may be the second half of a message, and one after a STOP can't be.
#[test]
fn a_read_that_input_begins_with_may_be_the_end_of_a_message() {
    let mut b = Bus::new(20 * US, QUARTER);
    b.start();
    b.address(0x0B, false);
    b.byte(0x10, true);
    let from = b.at;
    send(&mut b, 0x0B, None, Some(&[0x34, 0x12]), None);
    send(&mut b, 0x0B, None, Some(&[0x34]), None);
    let w = b.wires(20 * US);
    let said_of = |w: Wires| -> Vec<Unsure> {
        let items = read(w, &pecs("none"));
        of(&items, MESSAGE).into_iter().map(unsure).collect()
    };
    let whole = said_of(w.clone());
    assert_eq!(whole[0].0, "Read Word 0x0B, command 0x10: 0x1234");
    let cut = said_of(from_tick(&w, from));
    assert_eq!(
        cut[0],
        (
            "0x0B: 0x34 0x12, the end of an earlier message".into(),
            Some(BEGUN_BEFORE),
            None
        )
    );
    assert_eq!(cut[1], whole[1]);
    assert_eq!(whole[1].0, "Receive Byte 0x0B: 0x34");

    // The first read of a recording, where it fits a protocol, and an alert's answer, which has one.
    let first = |address, w: Option<&[u8]>, r: Option<&[u8]>| {
        let mut b = Bus::new(20 * US, QUARTER);
        send(&mut b, address, w, r, None);
        said_of(b.wires(20 * US)).remove(0)
    };
    let head = "0x0B: 0x34, as Receive Byte or the end of an earlier message";
    let got = first(0x0B, None, Some(&[0x34]));
    assert_eq!(got, (head.into(), Some(BEGUN_BEFORE), None));
    assert_eq!(first(0x0B, Some(&[0x34]), None).1, None);
    assert_eq!(
        first(0x0C, None, Some(&[0x16])).0,
        "Alert Response 0x0C: from 0x0B"
    );
}

/// Both lines high for longer than 50 us leave the bus free (5.1.3), so a START after that begins a
/// message where the last had no STOP. That shows where SCL was held low before.
#[test]
fn a_bus_left_free_ends_a_message_with_no_stop() {
    let after = |low: Tick, high: Tick| {
        let mut b = bus();
        b.start();
        b.address(0x0B, false);
        b.byte(0x10, true);
        let falls = b.at;
        b.put(SDA, true, US);
        b.at += low;
        b.put(SCL, true, 0);
        b.at += high;
        b.put(SDA, false, 0);
        let start = b.at;
        b.at += 5 * US;
        b.put(SCL, false, 0);
        b.address(0x0B, true);
        b.byte(0x5A, false);
        b.stop();
        let items = read(b.wires(20 * US), &pecs("none"));
        let got: Vec<_> = messages(&items).into_iter().cloned().collect();
        (got, falls + low, start)
    };
    for low in [60 * US, 26 * MS] {
        let (got, _, _) = after(low, 50 * US);
        assert_eq!(said(&got), ["Read Byte 0x0B, command 0x10: 0x5A"]);
        let (got, rises, start) = after(low, 50 * US + 1);
        assert_eq!(
            unsure(&got[0]),
            (
                "0x0B, command 0x10: a message cut short".into(),
                Some(LEFT_FREE),
                None
            )
        );
        assert_eq!(got[0].status, Some(Status::Incomplete(NO_STOP)));
        assert_eq!(got[0].end, Some(rises));
        assert_eq!(said(&got[1..]), ["Receive Byte 0x0B: 0x5A"]);
        assert_eq!(got[1].start, start);
    }
    // I2C doesn't say when SCL rose after a short low, so nothing is known of it.
    let (got, _, _) = after(10 * US, 90 * US);
    assert_eq!(said(&got), ["Read Byte 0x0B, command 0x10: 0x5A"]);
}

/// A message that the input's end or a gap cuts says so, and isn't named by what is seen of it.
#[test]
fn a_message_that_input_cuts_has_no_protocol() {
    for gap in [false, true] {
        let mut b = bus();
        let start = b.start();
        b.address(0x0B, false);
        b.byte(0x10, true);
        b.byte(0x5A, true);
        b.bits(&[1, 0]);
        let end = b.at + 700;
        let mut b2 = b;
        b2.bits(&[1; 7]);
        b2.stop();
        send(&mut b2, 0x0B, None, Some(&[0x34]), None);
        let mut w = b2.wires(20 * US);
        if gap {
            w.lines[SDA].gaps.push(Span {
                start: end,
                end: end + 900,
            });
        } else {
            w.end = end;
        }
        let items = read(w, &pecs("none"));
        let got = messages(&items);
        assert_eq!(
            unsure(got[0]),
            (
                "0x0B, command 0x10: 0x5A, a message cut short".into(),
                Some(INPUT_ENDS),
                None
            )
        );
        assert_eq!(span(got[0]), (start, end));
        let by = if gap { CutBy::Gap } else { CutBy::RecordingEnd };
        assert_eq!(got[0].cut, Some(by));
        // After a gap a read is again of a message that may have begun in it.
        let after: Vec<_> = got[1..].iter().map(|m| why(m, PROTOCOL)).collect();
        assert_eq!(
            after,
            if gap {
                vec![Some(BEGUN_BEFORE)]
            } else {
                vec![]
            }
        );
    }
}

/// Every item's place, what it's in, and the transfers a message is.
#[test]
fn each_part_lies_over_its_bytes() {
    let mut b = bus();
    let start = b.start();
    b.address(0x0B, false);
    let mut at = vec![b.at];
    b.byte(0x10, true);
    at.push(b.at);
    let again = b.start();
    b.address(0x0B, true);
    at.push(b.at);
    for (v, ack) in [(0x34, true), (0x12, true), (0x55, false)] {
        b.byte(v, ack);
        at.push(b.at);
    }
    let stop = b.stop();
    let [transfers, items] = both(b.wires(20 * US), &no_blocks("all"));
    let m = messages(&items)[0];
    assert_eq!(span(m), (start, stop));
    let place = |kind| {
        let i = the(&items, kind);
        // Anchored where SCL's rise reads its first bit.
        assert_eq!(i.id.anchor, i.start + 2 * QUARTER);
        assert_eq!(i.parent, Some(m.id));
        span(i)
    };
    assert_eq!(place(COMMAND), (at[0], at[1]));
    assert_eq!(place(DATA), (at[2], at[4]));
    assert_eq!(place(PEC), (at[4], at[5]));
    assert_eq!(place(WRONG_PEC), (at[4], at[5]));
    let ids: Vec<Ref> = of(&transfers, i2c::TRANSFER)[1..]
        .iter()
        .map(|t| Ref::Upstream(t.id))
        .collect();
    let links: Vec<Ref> = m.links.iter().map(|&(_, to)| to).collect();
    assert_eq!(links, ids);
    assert_eq!(ids.len(), 2);
    assert_eq!(of(&transfers, i2c::TRANSFER)[2].start, again);
}

/// A message on a bus where SCL's lows last `lows` ticks, one for each place: before each byte's first
/// bit, the address's included, and before the STOP.
fn stretched(lows: &[Tick]) -> (Bus, [Vec<Tick>; 2]) {
    let mut b = bus();
    let mut at = [vec![b.start()], vec![]];
    let mut hold = |b: &mut Bus, k: usize| {
        at[1].push(b.at);
        b.hold = (lows[k] - 2 * QUARTER).max(0);
    };
    let bytes = lows.len() - 1;
    for k in 0..bytes {
        hold(&mut b, k);
        b.byte([0x16, 0x10, 0x5A, 0x41][k], true);
    }
    hold(&mut b, bytes);
    at[0].push(b.stop());
    (b, at)
}

/// One low past 25 ms is a time-out (4.2.2) and one of 25 ms isn't, wherever it is.
#[test]
fn a_time_out_is_a_low_past_25_ms() {
    for place in 0..4 {
        for (low, noted) in [(25 * MS, false), (25 * MS + 1, true), (40 * MS, true)] {
            let mut lows = [5 * US; 4];
            lows[place] = low;
            let (b, [_, falls]) = stretched(&lows);
            let items = read(b.wires(20 * US), &pecs("none"));
            let got: Vec<_> = of(&items, TIMEOUT).iter().map(|i| span(i)).collect();
            let from = falls[place];
            let want = if noted {
                vec![(from, from + low)]
            } else {
                vec![]
            };
            assert_eq!(got, want, "{low} at {place}");
            // It isn't an extension as well.
            assert_eq!(of(&items, EXTENDED).len(), 0);
            assert_eq!(of(&items, BYTE_EXTENDED).len(), usize::from(!noted));
            // A controller must stop after a time-out, so one in the last byte or before the STOP
            // leaves open what would have followed (4.2.2).
            let m = messages(&items)[0];
            let (head, reason) = match noted && place >= 2 {
                true => (
                    "0x0B, command 0x10: 0x5A, as Write Byte or a longer message cut short",
                    Some(TIMED_OUT),
                ),
                false => ("Write Byte 0x0B, command 0x10: 0x5A", None),
            };
            assert_eq!(unsure(m), (head.into(), reason, None), "{low} at {place}");
        }
    }
    // Inside the last byte.
    let mut b = bus();
    b.start();
    b.address(0x0B, false);
    b.bits(&[0, 0, 0]);
    b.hold = 26 * MS;
    b.bits(&[1, 0, 0, 0, 0, 0]);
    b.stop();
    let items = read(b.wires(20 * US), &pecs("none"));
    let head = "0x0B, command 0x10: Send Byte or a longer message cut short";
    assert_eq!(
        unsure(messages(&items)[0]),
        (head.into(), Some(TIMED_OUT), None)
    );
    // In the last byte, with a low after it that is none.
    let (b, _) = stretched(&[5 * US, 5 * US, 26 * MS, 60 * US]);
    let items = read(b.wires(20 * US), &pecs("none"));
    assert_eq!(why(messages(&items)[0], PROTOCOL), Some(TIMED_OUT));
    // On a host's address, whose one protocol has three bytes.
    let mut b = bus();
    b.start();
    b.address(0x08, false);
    b.byte(0x16, true);
    b.hold = 26 * MS;
    b.stop();
    let items = read(b.wires(20 * US), &[]);
    assert_eq!(why(messages(&items)[0], PROTOCOL), Some(TIMED_OUT));
}

/// A low that the input's end cuts is a time-out once it's past 25 ms, and is cut there.
#[test]
fn a_time_out_that_input_cuts_is_noted() {
    for (low, noted) in [(25 * MS, false), (25 * MS + 1, true)] {
        let mut b = bus();
        b.start();
        b.address(0x0B, false);
        let from = b.at;
        let items = read(b.wires(low), &[]);
        let got: Vec<_> = (of(&items, TIMEOUT).iter())
            .map(|i| (span(i), i.cut))
            .collect();
        let want = ((from, from + low), Some(CutBy::RecordingEnd));
        assert_eq!(got, if noted { vec![want] } else { vec![] });
        assert_eq!(why(messages(&items)[0], PROTOCOL), Some(INPUT_ENDS));
    }
}

/// What lows of SCL last past 100 us adds up over a message, to 25 ms at most (4.2.4), and over each
/// byte with its acknowledge, or from the last to the STOP, to 10 ms at most (4.2.3).
#[test]
fn extensions_add_up_over_a_byte_and_over_a_message() {
    let past = 100 * US;
    type Case<'a> = (&'a [Tick], &'a [usize], Option<&'a str>);
    let cases: [Case<'_>; 7] = [
        (&[10 * MS + past, 5 * US, 5 * US, 10 * MS + past], &[], None),
        (&[10 * MS + past + 1, 5 * US, 5 * US, 5 * US], &[0], None),
        (&[5 * US, 5 * US, 5 * US, 11 * MS + past], &[3], None),
        (
            &[5 * US, 12 * MS + past, 5 * US, 11 * MS + past],
            &[1, 3],
            None,
        ),
        // At 25 ms in all, and past it by a tick.
        (
            &[7 * MS + past, 6 * MS + past, 6 * MS + past, 6 * MS + past],
            &[],
            None,
        ),
        (
            &[
                7 * MS + past + 1,
                6 * MS + past,
                6 * MS + past,
                6 * MS + past,
            ],
            &[],
            Some("25.000001 ms"),
        ),
        // Lows a clock may have count for nothing.
        (&[9 * MS, 9 * MS, past, past], &[], None),
    ];
    for (lows, long, whole) in cases {
        let (b, [ends, falls]) = stretched(lows);
        let stop = ends[1];
        let items = read(b.wires(20 * US), &pecs("none"));
        let bytes = [falls.clone(), vec![stop]].concat();
        let got: Vec<_> = of(&items, BYTE_EXTENDED).iter().map(|i| span(i)).collect();
        let want: Vec<_> = (long.iter())
            .map(|&k| match k == lows.len() - 1 {
                // Its low alone, after the last byte.
                true => (falls[k], falls[k] + lows[k]),
                false => (bytes[k], bytes[k + 1]),
            })
            .collect();
        assert_eq!(got, want, "{lows:?}");
        let noted: Vec<_> = of(&items, EXTENDED).into_iter().collect();
        assert_eq!(noted.len(), usize::from(whole.is_some()), "{lows:?}");
        for (i, by) in noted.iter().zip(whole) {
            assert_eq!(span(i), (ends[0], stop));
            assert_eq!(text(i, BY).as_deref(), Some(by));
        }
        assert_eq!(of(&items, TIMEOUT).len(), 0);
    }
    // Two lows of one byte, neither past 10 ms, and the byte before a repeated START, noted once.
    let mut b = bus();
    b.start();
    b.address(0x0B, false);
    let from = b.at;
    b.hold = 6 * MS;
    b.bits(&[0, 0, 0, 1]);
    b.hold = 6 * MS;
    b.bits(&[0, 0, 0, 0, 0]);
    let to = b.at;
    b.start();
    b.address(0x0B, true);
    b.byte(0x5A, false);
    b.stop();
    let items = read(b.wires(20 * US), &pecs("none"));
    let i = the(&items, BYTE_EXTENDED);
    assert_eq!(span(i), (from, to));
    let head = "Clock stretched by 11.81 ms in this byte: over the 10 ms of a controller";
    assert_eq!(smbus::schema().heading(i), head);
}

/// One message of any protocol: its number, what it writes and reads, and whether a command of it
/// moves blocks.
fn any(r: &mut fastrand::Rng) -> (u16, Option<Vec<u8>>, Option<Vec<u8>>) {
    let mut bytes = |n: usize| -> Vec<u8> { (0..n).map(|_| r.u8(..)).collect() };
    let after = |command: Vec<u8>, data: Vec<u8>| Some([command, data].concat());
    let protocol = bytes(1)[0] % 15;
    let command = bytes(1);
    let [m, n] = [bytes(1)[0] % 9, bytes(1)[0] % 40];
    let mut block = |n: u8| [vec![n], bytes(n.into())].concat();
    let (sent, got) = (block(m), block(n));
    let (w, g) = match protocol.into() {
        QUICK if m % 2 == 0 => (Some(vec![]), None),
        QUICK => (None, Some(vec![])),
        SEND_BYTE => (Some(command), None),
        RECEIVE_BYTE => (None, Some(bytes(1))),
        WRITE_BYTE => (after(command, bytes(1)), None),
        WRITE_WORD => (after(command, bytes(2)), None),
        READ_BYTE => (Some(command), Some(bytes(1))),
        READ_WORD => (Some(command), Some(bytes(2))),
        PROCESS_CALL => (after(command, bytes(2)), Some(bytes(2))),
        BLOCK_WRITE => (after(command, got), None),
        BLOCK_READ => (Some(command), Some(got)),
        BLOCK_CALL => (after(command, sent), Some(got)),
        WRITE_32 => (after(command, bytes(4)), None),
        READ_32 => (Some(command), Some(bytes(4))),
        WRITE_64 => (after(command, bytes(8)), None),
        _ => (Some(command), Some(bytes(8))),
    };
    (protocol.into(), w, g)
}

/// Random messages of every protocol, some with a PEC and some of those wrong. With the settings that
/// say what each device and command does, each is named; with none, each is named or is one of those
/// it's said it could be.
#[test]
fn what_a_bus_sends_is_named_or_among_what_its_said_it_could_be() {
    let mut r = fastrand::Rng::with_seed(0x5B);
    let mut unsure = 0;
    for _ in 0..60 {
        // Devices from 0x20 on send a PEC, and those from 0x40 on move blocks.
        let mut b = bus();
        let mut sent = vec![];
        for _ in 0..12 {
            let (protocol, w, g) = any(&mut r);
            let pec = (r.bool() && protocol != QUICK).then(|| [0, 1 << r.u8(..8)][r.usize(..2)]);
            let block = matches!(protocol, BLOCK_WRITE | BLOCK_READ | BLOCK_CALL);
            let address = 0x10 + 0x10 * u8::from(pec.is_some()) + 0x20 * u8::from(block);
            send(&mut b, address, w.as_deref(), g.as_deref(), pec);
            sent.push((protocol, pec));
        }
        let w = b.wires(20 * US);
        let commands: Vec<i64> = (0x3000..0x3100).collect();
        for with_pecs in [false, true] {
            // The devices' commands are listed in two passes: 256 is the most one list holds.
            let base = if with_pecs { 0x1000 } else { 0 };
            let settings: Settings = vec![
                ("pec", choice("listed")),
                ("pec_devices", list(&[0x20, 0x40])),
                ("blocks", choice("listed")),
                (
                    "block_commands",
                    list(&commands.iter().map(|c| c + base).collect::<Vec<_>>()),
                ),
            ];
            let items = read(w.clone(), &settings);
            for (m, &(protocol, pec)) in messages(&items).iter().zip(&sent) {
                let block = matches!(protocol, BLOCK_WRITE | BLOCK_READ | BLOCK_CALL);
                if block && pec.is_some() != with_pecs {
                    continue;
                }
                assert_eq!(word(m, PROTOCOL), Some(protocol.into()), "{m:?}");
                let check = match pec {
                    None => NO_PEC,
                    Some(0) => PEC_RIGHT,
                    Some(_) => PEC_WRONG,
                };
                assert_eq!(word(m, CHECK), Some(check.into()));
            }
        }
        let items = read(w, &[]);
        assert_eq!(messages(&items).len(), sent.len());
        for (m, &(protocol, pec)) in messages(&items).iter().zip(&sent) {
            let mut name = PROTOCOLS[usize::from(protocol)].to_owned();
            if pec.is_some() {
                name += " with PEC";
            }
            let Some(could_be) = text(m, COULD_BE) else {
                assert_eq!(word(m, PROTOCOL), Some(protocol.into()));
                continue;
            };
            unsure += 1;
            let could_be = could_be.rsplit(", as ").next().unwrap();
            assert!(
                could_be
                    .split(", ")
                    .flat_map(|c| c.split(" or "))
                    .any(|c| c == name)
            );
            let as_pec = word(m, LAST_BYTE);
            if let Some(wrong) = pec {
                assert_eq!(as_pec, Some((wrong != 0).into()));
            }
        }
    }
    assert!(unsure > 100, "{unsure}");
}

/// A bus with each thing a state holds: a message in two transfers, a long block, a time-out, a bus
/// left free, and a cut.
fn session() -> Wires {
    let mut b = bus();
    send(&mut b, 0x0B, Some(&[0x10]), Some(&[0x34, 0x12]), Some(0));
    b.start();
    b.hold = 12 * MS;
    b.address(0x0B, false);
    b.hold = 14 * MS;
    b.bytes(&[0x10, 0x5A]);
    b.stop();
    send(&mut b, 0x0B, Some(&[0x10, 2, 0x41, 0x42]), None, Some(1));
    b.start();
    b.address(0x0B, false);
    b.hold = 26 * MS;
    b.byte(0x10, true);
    b.hold = 60 * US;
    b.start();
    b.address(0x0B, true);
    b.byte(1, false);
    b.stop();
    send(&mut b, 0x0C, None, Some(&[0x16]), None);
    b.start();
    b.address(0x0B, false);
    b.byte(0x10, true);
    b.wires(30 * MS)
}

/// The published checks: restored at any step, in windows, ended early, begun at a gap, and read a
/// few edges at a time, it gives what an unbroken pass does.
#[test]
fn it_holds_to_the_published_checks() {
    let w = session();
    let layer = |factory, settings, on| Layer {
        factory,
        settings,
        on,
    };
    let checks = Checks::stack(vec![
        layer(i2c::factory(), vec![], None),
        layer(smbus::factory(), pecs("all"), Some(0)),
    ]);
    for most in [1, 7, 40] {
        checks.clone().reading(most).all(&w).unwrap();
    }
    checks.clone().reading(3).restored(&w, 1).unwrap();
    let windows: Vec<Span> = (0..w.end)
        .step_by(170_003)
        .flat_map(|start| [1, 300 * US].map(|long| (start, start + long)))
        .map(|(start, end)| Span { start, end })
        .collect();
    checks.reading(3).windows(&w, &windows).unwrap();
}

#[test]
fn a_cut_short_long_or_changed_state_is_refused_or_restores_without_a_panic() {
    let (mut h, [i, s]) = host(session(), &pecs("all"), 1);
    let written = run_restored(&mut h, i, 1).remove(1);
    for some in written.chunks(written.len() / 8) {
        refuses_broken_states(&smbus::factory(), h.settings(s), some);
    }
}

/// Ticks of 50 us are half a period of the slowest clock. Any longer don't show a bus, so they're
/// refused, with figures that say so, and I2C goes on.
#[test]
fn a_recording_too_coarse_for_the_clock_is_refused() {
    let stopped = |num, den| {
        let w = Ticked(session(), Some(TickLength { num, den }));
        let (mut h, [i, s]) = host(w, &[], usize::MAX);
        h.run_until(|_| false).unwrap();
        assert_eq!(h.stopped(i), None);
        h.stopped(s).map(|s| (s.at, s.why.to_string()))
    };
    let says = |long: &str| {
        let why = format!(
            "a tick is {long} long, and SMBus's clock takes ticks of 50 µs or less, so capture \
             faster"
        );
        Some((0, why))
    };
    assert_eq!(stopped(1, 20_000), None);
    assert_eq!(stopped(1, 10_000), says("100 µs"));
    assert_eq!(stopped(51, 1_000_000), says("51 µs"));
    assert_eq!(stopped(1, 1_000), says("1 ms"));
}

/// A message is given at its STOP, without waiting for the next.
#[test]
fn a_quiet_bus_settles_as_it_goes() {
    let mut b = bus();
    let (_, stop) = send(&mut b, 0x0B, Some(&[0x10]), None, None);
    let (mut h, [_, s]) = host(Slow(b.wires(500 * US)), &[], usize::MAX);
    h.run_until(|h| h.settled(s) > stop).unwrap();
    assert!(h.settled(s) < stop + 10 * US, "{}", h.settled(s));
    assert_eq!(of(&items_of(&h, s), MESSAGE).len(), 2);
    assert!(items_of(&h, s).iter().all(|i| i.end.is_some()));
}

/// A block's bytes read as text, and a time-out is measured on the clock it's of.
#[test]
fn a_block_has_text_and_a_time_out_measures_the_clock() {
    let schema = smbus::schema();
    assert_eq!(schema.kind(BLOCK).unwrap().text, Some(VALUE));
    let m = schema.kind(TIMEOUT).unwrap().measure.as_ref().unwrap();
    assert!(m.what == Measure::Duration && &*m.port == "SCL");
}
