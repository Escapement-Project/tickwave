//! SPI on synthetic buses: what's expected is what the controller and the devices were told to send.
//! No capture of a real bus is among them.

mod common;

use common::spi_wire::{Bus, CS, IO, SCK, mixed, past};
use common::*;
use escapement_tickwave_decode::testing::Checks;
use escapement_tickwave_decode::{
    AnalysisId, CutBy, FieldId, Host, Id, Item, KindId, Measure, Reason, Setting, Source, Span,
    Status, Tick, Value,
};
use escapement_tickwave_decoders::spi;

fn choice(setting: &'static str, of: &str) -> (&'static str, Setting) {
    (setting, Setting::Name(of.to_owned().into()))
}

fn mode(m: u8) -> (&'static str, Setting) {
    choice("mode", &m.to_string())
}

fn flash() -> (&'static str, Setting) {
    choice("together", "flash commands")
}

fn always() -> (&'static str, Setting) {
    choice("together", "always")
}

fn host(source: impl Source + 'static, settings: &[(&str, Setting)]) -> (Host, AnalysisId) {
    let mut h = Host::default();
    let a = add(&mut h, "spi", spi::factory(), wire(source, None), settings);
    (h, a)
}

/// Every item of a bus, in order.
fn read(source: impl Source + 'static, settings: &[(&str, Setting)]) -> Vec<Item> {
    let (mut h, a) = host(source, settings);
    h.run_until(|_| false).unwrap();
    assert_eq!(h.stopped(a), None);
    assert_eq!(h.left_open(a).1, 0);
    fits_its_rows(&h, a);
    let mut items: Vec<Item> = h.store(a).items().values().cloned().collect();
    items.sort_by_key(|i| (i.start, i.id));
    items
}

/// `wires` with a select, a clock and so many data lines.
fn on(lines: u8, wires: Wires) -> Without {
    let ports = past(lines);
    Without { wires, ports }
}

/// `wires` of a bus with two data lines, and no channel on `left`.
fn without(wires: Wires, left: &[u8]) -> Without {
    let ports = left.iter().copied().chain(past(2)).collect();
    Without { wires, ports }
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

/// The items of `kind` as a view heads them, with why one is incomplete and what cut it.
fn said(items: &[Item], kind: KindId) -> Vec<String> {
    let schema = spi::schema();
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
    items
        .iter()
        .filter(|i| i.id.kind == kind)
        .map(say)
        .collect()
}

/// Everything said of a bus, by kind.
fn all_said(items: &[Item]) -> Vec<(KindId, Vec<String>)> {
    (0..7)
        .map(|k| (KindId(k), said(items, KindId(k))))
        .filter(|(_, said)| !said.is_empty())
        .collect()
}

type Cell = (u8, Tick, Tick, Tick);

fn cells(i: &Item) -> Vec<Cell> {
    (i.seq(spi::DATA_BITS).iter())
        .map(|e| (e.value, e.at, e.cell.start, e.cell.end))
        .collect()
}

/// A JEDEC ID read in each mode, by hand: the select at 1,000, and a clock of 100 ticks. In modes 0
/// and 2 a bit is launched half a clock before its sample and the last one's clock returns to rest;
/// in 1 and 3 the clock's first edge launches it and nothing follows its sample.
#[test]
fn a_transaction_says_where_each_word_and_bit_lies_and_who_drives_it() {
    for m in 0..4 {
        let mut b = Bus::new(m, 1_000, 50);
        b.select();
        b.byte(0x9F, 0xFF);
        b.wait(400);
        b.byte(0x00, 0xEF);
        b.release();
        let items = read(on(2, b.wires(500)), &[]);
        let want = [
            (spi::TRANSACTION, vec!["0x9F, 2 bytes".into()]),
            (spi::SENT, vec!["0x9F".into(), "0x00".into()]),
            (spi::ANSWERED, vec!["0xFF".into(), "0xEF".into()]),
            (spi::MODE, vec![format!("Mode {m}, measured")]),
        ];
        assert_eq!(all_said(&items), want);
        let of = |kind| {
            items
                .iter()
                .filter(|i| i.id.kind == kind)
                .collect::<Vec<_>>()
        };
        let (transaction, sent, back) = (of(spi::TRANSACTION)[0], of(spi::SENT), of(spi::ANSWERED));
        assert_eq!(span(transaction), (1_000, 3_050));
        // Its first sample, and its first bit's cell, which leaves the pause out.
        let late = if m % 2 == 0 { 0 } else { 50 };
        let samples = [1_050 + late, 2_250 + late];
        for (k, start) in samples.iter().map(|at| at - 50).enumerate() {
            let end = start + 800 - late;
            for (word, driver) in [(sent[k], spi::CONTROLLER), (back[k], spi::DEVICE)] {
                assert_eq!(word.id.anchor, samples[k]);
                assert_eq!(span(word), (start, end), "mode {m}");
                assert_eq!(word.parent, Some(transaction.id));
                let data = word.field(spi::DATA).unwrap();
                let over = Span { start, end };
                assert_eq!((data.span, data.driver), (Some(over), Some(driver)));
                assert_eq!(self::word(word, spi::PLACE), Some(k as u64 + 1));
                assert!(word.field(spi::START).is_none());
            }
        }
        let bits = [1, 0, 0, 1, 1, 1, 1, 1].iter().zip(0..);
        let first: Vec<Cell> = bits
            .map(|(&v, n)| {
                let start = samples[0] - 50 + 100 * n;
                (v, start + 50, start, (start + 100).min(1_800))
            })
            .collect();
        assert_eq!(cells(sent[0]), first, "mode {m}");
    }
}

/// What a random bus sends, and what's said of it.
struct Traffic {
    wires: Wires,
    settings: Vec<(&'static str, Setting)>,
    transactions: Vec<String>,
    sent: Vec<String>,
    answered: Vec<String>,
    left: Vec<String>,
}

/// A word as it's written, in whole bytes.
fn value(bits: u32, v: u32) -> String {
    let digits = 2 * bits.div_ceil(8) as usize;
    format!("0x{v:0digits$X}")
}

/// Words of `bits` in mode `m`. The device answers up to a quarter of a clock late.
fn traffic(r: &mut fastrand::Rng, m: u8, bits: u32) -> Traffic {
    let half = if r.bool() {
        r.i64(4..12)
    } else {
        r.i64(12..400)
    };
    let mut b = Bus::new(m, r.i64(0..500), half);
    b.sends = r.i64(0..=half / 4);
    b.answers = r.i64(0..=half / 2);
    b.lsb_first = r.bool();
    let settings = vec![
        ("bits", Setting::Int(bits.into())),
        ("lsb_first", Setting::Flag(b.lsb_first)),
    ];
    let mask = u32::MAX >> (32 - bits);
    let (mut transactions, mut sent, mut answered, mut left) = (vec![], vec![], vec![], vec![]);
    for _ in 0..r.usize(4..9) {
        b.select();
        let n = r.usize(0..6);
        let mut first = None;
        for _ in 0..n {
            let (out, back) = (r.u32(..) & mask, r.u32(..) & mask);
            b.word(bits, out, back);
            // A pause between words is nobody's business.
            if r.u8(..) < 60 {
                b.wait(half * r.i64(1..200));
            }
            first.get_or_insert(value(bits, out));
            sent.push(value(bits, out));
            answered.push(value(bits, back));
        }
        let over = if r.u8(..) < 60 { r.u32(1..bits) } else { 0 };
        if over > 0 {
            b.part(bits, 0..over, r.u32(..), r.u32(..));
            left.push(format!(
                "{over} bit{} left over",
                if over == 1 { "" } else { "s" }
            ));
            for (to, kind) in [(&mut sent, "mosi"), (&mut answered, "miso")] {
                to.push(format!("{kind}; the select ends inside it"));
            }
        }
        b.release();
        let what = if bits == 8 { "byte" } else { "word" };
        let count = match (n, over) {
            (0, 0) => "no clock".to_owned(),
            (1, _) => format!("1 {what}"),
            _ => format!("{n} {what}s"),
        };
        transactions.push(match first {
            Some(first) => format!("{first}, {count}"),
            None => count,
        });
        // Another device's traffic.
        if r.bool() {
            b.word(bits, r.u32(..), r.u32(..));
        }
    }
    Traffic {
        wires: b.wires(half),
        settings,
        transactions,
        sent,
        answered,
        left,
    }
}

/// In each mode, given, with words of each size either way round, bits left over, pauses between
/// words, and clocks while the select is off.
#[test]
fn what_a_bus_sends_decodes() {
    for seed in 0..600 {
        let mut r = fastrand::Rng::with_seed(seed);
        let (m, bits) = (r.u8(..4), if r.bool() { 8 } else { r.u32(4..=32) });
        let mut t = traffic(&mut r, m, bits);
        t.settings.push(mode(m));
        let items = read(on(2, t.wires), &t.settings);
        let case = format!("seed {seed}, mode {m}, {bits} bits");
        assert_eq!(said(&items, spi::TRANSACTION), t.transactions, "{case}");
        assert_eq!(said(&items, spi::SENT), t.sent, "{case}");
        assert_eq!(said(&items, spi::ANSWERED), t.answered, "{case}");
        assert_eq!(said(&items, spi::LEFT_OVER), t.left, "{case}");
        assert_eq!(said(&items, spi::ODD_CLOCK), [""; 0], "{case}");
        assert_eq!(
            said(&items, spi::MODE),
            [format!("Mode {m}, given")],
            "{case}"
        );
    }
}

/// The mode, measured where the data changes enough to say, in each mode and with each line alone.
#[test]
fn the_mode_is_measured_from_where_the_data_changes() {
    for seed in 0..200 {
        let mut r = fastrand::Rng::with_seed(seed);
        let m = r.u8(..4);
        let mut b = Bus::new(m, 500, r.i64(5..100));
        b.sends = r.i64(0..=b.half / 4);
        b.answers = r.i64(0..=b.half / 2);
        let words: Vec<(u8, u8)> = (0..12).map(|_| (r.u8(..), r.u8(..))).collect();
        for w in words.chunks(4) {
            b.select();
            w.iter().for_each(|&(out, back)| b.byte(out, back));
            b.release();
        }
        let want = |v: fn(&(u8, u8)) -> u8| -> Vec<String> {
            words.iter().map(|w| format!("0x{:02X}", v(w))).collect()
        };
        for left in [vec![], vec![MISO], vec![MOSI]] {
            let items = read(without(b.wires(100), &left), &[]);
            let case = format!("seed {seed}, mode {m}, without {left:?}");
            assert_eq!(
                said(&items, spi::MODE),
                [format!("Mode {m}, measured")],
                "{case}"
            );
            let sent = if left == [MOSI] {
                vec![]
            } else {
                want(|w| w.0)
            };
            let back = if left == [MISO] {
                vec![]
            } else {
                want(|w| w.1)
            };
            assert_eq!(said(&items, spi::SENT), sent, "{case}");
            assert_eq!(said(&items, spi::ANSWERED), back, "{case}");
            // The first byte sent, where there is one to say.
            let head = if left == [MOSI] { "4 bytes" } else { "0x" };
            assert!(said(&items, spi::TRANSACTION)[0].starts_with(head));
        }
    }
}

const MOSI: u8 = spi::MOSI;
const MISO: u8 = spi::MISO;

/// Data that never changes says no mode, so the rise is assumed. A given mode is used whatever the
/// data says, and its row names the one that fits.
#[test]
fn a_mode_says_where_it_is_from_and_what_the_data_fits() {
    let bus = |m, bytes: &[u8]| {
        let mut b = Bus::new(m, 100, 50);
        b.select();
        b.bytes(bytes);
        b.release();
        on(2, b.wires(100))
    };
    let modes = |w, settings: &[_]| said(&read(w, settings), spi::MODE);
    assert_eq!(modes(bus(1, &[0; 4]), &[]), ["Mode 0, assumed"]);
    assert_eq!(modes(bus(2, &[0; 4]), &[]), ["Mode 3, assumed"]);
    let data = [0x9F, 0x35, 0xA6];
    let fits = "Mode 1, given; the data fits mode 0";
    assert_eq!(modes(bus(0, &data), &[mode(1)]), [fits]);
    // Read where it changes, each bit comes out as the next one.
    let items = read(bus(1, &data), &[mode(0)]);
    assert_eq!(
        said(&items, spi::MODE),
        ["Mode 0, given; the data fits mode 1"]
    );
    assert_eq!(said(&items, spi::SENT), ["0x4F", "0x9A", "0xD3"]);
    // A row that stands out.
    let from = spi::schema().kinds[usize::from(spi::MODE.0)].fields[1].wrong;
    assert_eq!(from, Some(spi::MISFIT));
    // The same edge, and the clock at the other rest.
    assert_eq!(
        modes(bus(3, &data), &[mode(0)]),
        ["Mode 0, given; the data fits mode 3"]
    );
    assert_eq!(modes(bus(2, &data), &[mode(2)]), ["Mode 2, given"]);
    // Too few changes to contradict it by.
    assert_eq!(modes(bus(0, &[0, 0x0F]), &[mode(1)]), ["Mode 1, given"]);
}

/// Runs of words with no select: a pause of over 8 clocks parts them. Those before the first are
/// marked, unless the clock was quiet for as long where the recording begins.
#[test]
fn a_pause_ends_a_run_where_there_is_no_select() {
    for m in 0..4 {
        for quiet in [30, 900] {
            let mut b = Bus::new(m, quiet, 50);
            b.bytes(&[0x9F, 0x12]);
            b.wait(700);
            b.byte(0x34, 0);
            b.wait(801);
            b.bytes(&[0x56, 0x78]);
            b.wait(5_000);
            let w = b.wires(0);
            let items = read(without(w, &[CS as u8]), &[]);
            let case = format!("mode {m}, quiet for {quiet}");
            let runs = ["0x9F, 3 bytes", "0x56, 2 bytes"];
            assert_eq!(said(&items, spi::TRANSACTION), runs, "{case}");
            let sent = ["0x9F", "0x12", "0x34", "0x56", "0x78"];
            assert_eq!(said(&items, spi::SENT), sent, "{case}");
            assert_eq!(
                said(&items, spi::MODE),
                [format!("Mode {m}, measured")],
                "{case}"
            );
            let doubted: Vec<bool> = (items.iter().filter(|i| i.id.kind == spi::SENT))
                .map(|i| why(i, spi::START) == Some(spi::DOUBTFUL))
                .collect();
            let first = quiet == 30;
            assert_eq!(doubted, [first, first, first, false, false], "{case}");
        }
    }
}

/// A run is over once its pause is long enough, whether or not a clock follows.
#[test]
fn a_run_ends_before_the_next_clock_comes() {
    let mut b = Bus::new(0, 2_000, 50);
    b.byte(0x9F, 0);
    let last = b.at;
    let (mut h, a) = host(without(b.wires(100_000), &[CS as u8]), &[]);
    h.run_until(|_| false).unwrap();
    let run = Id::new(spi::TRANSACTION, 2_050);
    let run = &h.store(a).items()[&run];
    assert_eq!((run.end, run.cut), (Some(last), None));
}

/// A pause of 8 clocks inside a word cuts it, and what follows is a run of its own, a word of which
/// is short in turn.
#[test]
fn a_pause_inside_a_word_cuts_it_short() {
    let mut b = Bus::new(0, 2_000, 50);
    b.byte(0x9F, 0);
    b.part(8, 0..3, 0xA5, 0);
    b.hold = 800;
    b.part(8, 3..8, 0xA5, 0);
    b.wait(2_000);
    let items = read(without(b.wires(0), &[CS as u8]), &[mode(0)]);
    let short = "mosi; the clock pauses for over 8 clocks inside it";
    assert_eq!(said(&items, spi::SENT), ["0x9F", short, short]);
    assert_eq!(
        said(&items, spi::LEFT_OVER),
        ["3 bits left over", "5 bits left over"]
    );
    assert_eq!(said(&items, spi::TRANSACTION), ["0x9F, 1 byte", "0 bytes"]);
}

/// A clock under half as long as its like is noted, and one over two and a half times as long, once
/// a transaction. None is noted between words, nor on a clock that keeps an uneven pace.
#[test]
fn a_transactions_first_odd_clock_is_noted() {
    let bus = |hold: [Tick; 2]| {
        let mut b = Bus::new(0, 100, 50);
        b.select();
        for long in hold {
            b.part(8, 0..4, 0xA5, 0x3C);
            b.hold = long;
            b.part(8, 4..8, 0xA5, 0x3C);
            b.wait(1_000);
        }
        b.release();
        read(on(2, b.wires(100)), &[mode(0)])
    };
    let notes = |hold| said(&bus(hold), spi::ODD_CLOCK);
    assert_eq!(notes([75, 0]), ["Clock paused"]);
    assert_eq!(notes([74, 0]), [""; 0]);
    assert_eq!(notes([-26, 0]), ["Short clock"]);
    assert_eq!(notes([-25, 0]), [""; 0]);
    assert_eq!(notes([0, 200]), ["Clock paused"]);
    assert_eq!(notes([-40, 200]), ["Short clock"], "the first alone");
    let items = bus([75, 0]);
    let note = items.iter().find(|i| i.id.kind == spi::ODD_CLOCK).unwrap();
    assert_eq!(span(note), (500, 625), "the fourth clock's low");
}

/// Clocks with the select off are another device's, and a card's to wake with: they give nothing.
#[test]
fn clocks_outside_a_select_give_nothing_and_a_select_with_no_clock_says_so() {
    let mut b = Bus::new(0, 100, 50);
    b.bytes(&[0xFF; 10]);
    b.wait(100);
    b.select();
    b.release();
    let items = read(on(2, b.wires(100)), &[]);
    assert_eq!(said(&items, spi::TRANSACTION), ["no clock"]);
    assert_eq!(said(&items, spi::MODE), ["Mode 0, assumed"]);
    assert_eq!(items.len(), 2);
    // Active high, the same lines hold the other transactions.
    let items = read(on(2, b.wires(100)), &[("active_high", Setting::Flag(true))]);
    assert_eq!(said(&items, spi::TRANSACTION)[0], "no clock; RecordingEnd");
}

/// A flash's reads and writes on four lines, `answers` ticks after the clock, and what comes of them.
fn flash_reads(answers: Tick) -> (Bus, Vec<u8>) {
    let mut b = Bus::new(0, 100, 50);
    b.answers = answers;
    let data: Vec<u8> = (0..6).map(|k: u8| 0x5A ^ k.wrapping_mul(0x37)).collect();
    // Status on one line. A quad output read: its command, address and dummy byte on MOSI. A quad
    // I/O read: all but its command on four, with 4 dummy clocks.
    b.select();
    b.byte(0x05, 0);
    b.byte(0, 0x02);
    b.release();
    b.select();
    b.bytes(&[0x6B, 0x01, 0x23, 0x45, 0x00]);
    data.iter().for_each(|&v| b.wide(4, v, true));
    b.release();
    b.select();
    b.byte(0xEB, 0);
    [0x01, 0x23, 0x45, 0xF0, 0x00, 0x00]
        .iter()
        .for_each(|&v| b.wide(4, v, false));
    data.iter().for_each(|&v| b.wide(4, v, true));
    b.release();
    (b, data)
}

/// On four lines the words switch where IO2 or IO3 first moves, or where the command says, and a
/// clock gives a hex digit. Data that changes at the clock's own tick is the next word's.
#[test]
fn a_flashs_words_come_on_the_lines_its_command_uses() {
    for (answers, settings) in [
        (0, vec![]),
        (20, vec![]),
        (0, vec![flash()]),
        (20, vec![flash()]),
    ] {
        let (b, data) = flash_reads(answers);
        let items = read(on(4, b.wires(100)), &settings);
        let case = format!("{answers} late, {settings:?}");
        // The 8 dummy clocks are a byte on one line until something moves, and by the command four
        // on four, of the lines as the controller holds them.
        let by_command = !settings.is_empty();
        let read = if by_command {
            "0x6B, 14 bytes"
        } else {
            "0x6B, 11 bytes"
        };
        let transactions = ["0x05, 2 bytes", read, "0xEB, 13 bytes"];
        assert_eq!(said(&items, spi::TRANSACTION), transactions, "{case}");
        let mut wide = vec![];
        let mut sent = vec![
            "0x05", "0x00", "0x6B", "0x01", "0x23", "0x45", "0x00", "0xEB",
        ];
        if by_command {
            sent.remove(6);
            wide = vec!["0x88, on 4 lines".to_owned(); 4];
        }
        assert_eq!(said(&items, spi::SENT), sent, "{case}");
        let on_4 = |v: &u8| format!("0x{v:02X}, on 4 lines");
        wide.extend(data.iter().map(on_4));
        wide.extend([0x01, 0x23, 0x45, 0xF0, 0, 0].iter().map(on_4));
        wide.extend(data.iter().map(on_4));
        assert_eq!(said(&items, spi::WIDE), wide, "{case}");
        let mut of = items.iter().filter(|i| i.id.kind == spi::WIDE);
        let first = of.nth(if by_command { 4 } else { 0 }).unwrap();
        assert_eq!(
            word(first, spi::PLACE),
            Some(if by_command { 9 } else { 6 })
        );
        let digits: Vec<u8> = cells(first).iter().map(|c| c.0).collect();
        assert_eq!(digits, [data[0] >> 4, data[0] & 0xF]);
        let driver = first.field(spi::DATA).unwrap().driver;
        assert_eq!(driver, None, "nothing on the bus says who drives it");
    }
}

/// Blank flash on lines pulled high moves none, so only the command says it came on four.
#[test]
fn blank_data_on_four_lines_reads_right_by_the_command_alone() {
    let mut b = Bus::new(0, 100, 50);
    b.put(IO + 2, true, 0);
    b.select();
    b.bytes(&[0x6B, 0, 0, 0, 0]);
    (0..8).for_each(|_| b.wide(4, 0xFF, true));
    b.release();
    let count = |settings: &[_]| said(&read(on(4, b.wires(100)), settings), spi::TRANSACTION);
    assert_eq!(count(&[flash()]), ["0x6B, 16 bytes"]);
    assert_eq!(
        count(&[]),
        ["0x6B, 7 bytes"],
        "two for eight: it looks like one line"
    );
}

/// A NAND's quad load has a shorter address than the NOR's that the table goes by, and its data shows.
#[test]
fn a_line_that_moves_before_its_command_says_so_is_believed() {
    let mut b = Bus::new(0, 100, 50);
    b.select();
    b.bytes(&[0x32, 0x01, 0x20]);
    [0x5A, 0xC3, 0x0F].iter().for_each(|&v| b.wide(4, v, false));
    b.release();
    let items = read(on(4, b.wires(100)), &[flash()]);
    assert_eq!(said(&items, spi::SENT), ["0x32", "0x01", "0x20"]);
    let wide = ["0x5A", "0xC3", "0x0F"].map(|v| format!("{v}, on 4 lines"));
    assert_eq!(said(&items, spi::WIDE), wide);
}

/// Dual reads on a bus of two lines, which looks like plain SPI to `Measured`.
#[test]
fn a_dual_read_on_two_lines_goes_by_its_command() {
    let mut b = Bus::new(0, 100, 50);
    b.select();
    b.byte(0xBB, 0);
    [0x01, 0x23, 0x45, 0xF0, 0x5A, 0xC3]
        .iter()
        .for_each(|&v| b.wide(2, v, true));
    b.release();
    b.select();
    b.bytes(&[0x03, 0, 0, 0, 0]);
    b.release();
    let items = read(on(2, b.wires(100)), &[flash()]);
    assert_eq!(
        said(&items, spi::TRANSACTION),
        ["0xBB, 7 bytes", "0x03, 5 bytes"]
    );
    assert_eq!(said(&items, spi::WIDE)[4], "0x5A, on 2 lines");
    assert_eq!(said(&items, spi::WIDE).len(), 6);
    let items = read(on(2, b.wires(100)), &[]);
    assert_eq!(said(&items, spi::WIDE), [""; 0]);
}

/// A converter that sends on all its lines from the first clock, on 2, 4 and 8 of them, and one that
/// `Measured` reads from the clock in which a line past MISO moves.
#[test]
fn every_word_may_come_on_all_the_lines() {
    for lines in [2, 4, 8] {
        let mut b = Bus::new(1, 100, 50);
        b.select();
        [0x5A, 0xC3, 0x0F]
            .iter()
            .for_each(|&v| b.wide(lines, v, true));
        // Half a byte at the end, where a clock isn't a whole one.
        if lines < 8 {
            b.clock(&[(0, true), (1, false)], true);
        }
        b.release();
        let items = read(on(lines as u8, b.wires(100)), &[always(), mode(1)]);
        assert_eq!(
            said(&items, spi::TRANSACTION),
            ["0x5A, 3 bytes"],
            "{lines} lines"
        );
        let on_all = |v: &str| format!("{v}, on {lines} lines");
        let mut words: Vec<String> = ["0x5A", "0xC3", "0x0F"].iter().map(|v| on_all(v)).collect();
        if lines < 8 {
            words.push("wide; the select ends inside it".into());
            let left = [format!("{lines} bits left over")];
            assert_eq!(said(&items, spi::LEFT_OVER), left);
        }
        assert_eq!(said(&items, spi::WIDE), words);
        if lines > 2 {
            let items = read(on(lines as u8, b.wires(100)), &[mode(1)]);
            assert_eq!(said(&items, spi::WIDE), words, "measured");
        }
    }
}

/// Words of 16 bits on four lines, and the lowest bits first.
#[test]
fn a_word_on_several_lines_has_the_size_and_order_given() {
    let mut b = Bus::new(0, 100, 50);
    b.select();
    [0x12, 0x34, 0x56, 0x78]
        .iter()
        .for_each(|&v| b.wide(4, v, false));
    b.release();
    let read = |settings: &[_]| said(&read(on(4, b.wires(100)), settings), spi::WIDE);
    let sixteen = ("bits", Setting::Int(16));
    let words = ["0x1234, on 4 lines", "0x5678, on 4 lines"];
    assert_eq!(read(&[always(), sixteen.clone()]), words);
    let low = ("lsb_first", Setting::Flag(true));
    let words = ["0x4321, on 4 lines", "0x8765, on 4 lines"];
    assert_eq!(read(&[always(), sixteen, low]), words);
}

/// Why a bus isn't read as it's bound.
#[test]
fn settings_and_channels_that_make_no_bus_are_refused() {
    let mut b = Bus::new(0, 100, 50);
    b.select();
    b.byte(0x9F, 0);
    b.release();
    let refused = |left: Vec<u8>, settings: &[(&'static str, Setting)]| -> String {
        let source = Without {
            wires: b.wires(100),
            ports: left,
        };
        let mut h = Host::default();
        let of = escapement_tickwave_decode::name("spi");
        match h.add(of, spi::factory(), wire(source, None), settings, vec![]) {
            Err(e) => e.to_string(),
            Ok(a) => {
                h.run_until(|_| false).unwrap();
                let why = h.stopped(a).map(|s| s.why.to_string());
                why.unwrap_or_default()
            }
        }
    };
    let bits = |n| ("bits", Setting::Int(n));
    assert_eq!(refused(past(2), &[bits(9)]), "");
    let cases = [
        (
            refused(past(0), &[]),
            "Data lines needs a channel for MOSI or MISO",
        ),
        (
            refused(past(3), &[]),
            "Data lines takes 2, 4 or 8 lines: for 4, IO3 needs a channel",
        ),
        (
            refused(past(4), &[bits(9)]),
            "a word of 9 bits doesn't come out even on 4 lines: give words a multiple of 4 bits, or \
             give channels to MOSI and MISO alone",
        ),
        (
            refused(past(2), &[flash(), bits(16)]),
            "flash commands have 8 bits, and a word is set to 16: give words 8 bits, or choose \
             measured for the lines used together",
        ),
        (
            refused([vec![MISO], past(2)].concat(), &[always()]),
            "its data lines are always used together, and MISO has no channel: give it one, or choose \
             measured for the lines used together",
        ),
    ];
    for (said, want) in cases {
        assert!(said.contains(want), "{said}\nfor {want}");
    }
}

/// Whatever is bound, the decoder gives the same from a checkpoint and over a window, and after a
/// gap what it would from a recording's start. With its mode given, it gives nothing whole that an
/// early end hides: a measured one is of what the input holds.
#[test]
fn it_holds_to_itself_however_it_is_bound() {
    let given = |m| vec![mode(m)];
    type Bound = (&'static [u8], u8, Vec<(&'static str, Setting)>);
    let bound: [Bound; 9] = [
        (&[], 2, vec![]),
        (&[], 4, vec![]),
        (&[], 8, given(0)),
        (&[], 4, [given(1), vec![flash()]].concat()),
        (&[], 8, [given(3), vec![always()]].concat()),
        (&[CS as u8], 2, vec![]),
        (&[CS as u8], 4, given(2)),
        (&[MISO], 2, given(3)),
        (&[MOSI], 2, vec![("bits", Setting::Int(5))]),
    ];
    for (k, (left, lines, settings)) in bound.into_iter().enumerate() {
        let measured = !settings.iter().any(|s| s.0 == "mode");
        let ports = left.iter().copied().chain(past(lines));
        let checks = Checks::new(spi::factory(), &settings).without(ports);
        for seed in 0..6 {
            let mut r = fastrand::Rng::with_seed(seed);
            let w = mixed(&mut r);
            let at: Vec<Tick> = (0..16).map(|_| r.i64(1..w.end)).collect();
            let over = |n| {
                move |&start: &Tick| Span {
                    start,
                    end: start + n,
                }
            };
            let run = || {
                checks.restored(&w, 5)?;
                checks.undeclared(&w)?;
                checks.windows(
                    &w,
                    &at.iter().take(4).map(over(w.end / 4)).collect::<Vec<_>>(),
                )?;
                checks.after_a_gap(&w, &at.iter().map(over(90)).collect::<Vec<_>>())?;
                match measured {
                    true => Ok(()),
                    false => checks.ended_early(&w, &at),
                }
            };
            run().unwrap_or_else(|e| panic!("case {k}, seed {seed}: {e}"));
        }
    }
}

/// A transaction that the recording's end or a gap cuts keeps what it had, and says what cut it.
#[test]
fn what_cuts_a_word_is_said() {
    let mut b = Bus::new(0, 100, 50);
    b.select();
    b.byte(0x9F, 0);
    b.part(8, 0..5, 0xA5, 0);
    let mut w = b.wires(10);
    let items = read(on(2, w.clone()), &[mode(0)]);
    assert_eq!(
        said(&items, spi::TRANSACTION),
        ["0x9F, 1 byte; RecordingEnd"]
    );
    let cut = "mosi; the recording ends before its last bit; RecordingEnd";
    assert_eq!(said(&items, spi::SENT), ["0x9F", cut]);
    assert_eq!(said(&items, spi::LEFT_OVER), [""; 0], "more may have come");
    w.lines[SCK].gaps.push(Span {
        start: b.at + 2,
        end: b.at + 5,
    });
    let items = read(on(2, w), &[mode(0)]);
    assert_eq!(items[0].cut, Some(CutBy::Gap));
    assert_eq!(
        said(&items, spi::SENT)[1],
        "mosi; a recording gap interrupts it; Gap"
    );
}

#[test]
fn a_changed_state_is_refused_or_restores_without_a_panic() {
    let mut r = fastrand::Rng::with_seed(3);
    for (settings, lines) in [(vec![], 4), (vec![flash()], 2)] {
        let source = on(lines, mixed(&mut r));
        let (mut h, a) = host(
            Few {
                of: source,
                most: 5,
            },
            &settings,
        );
        let written = run_restored(&mut h, a, 1).remove(0);
        for some in written.chunks(written.len().div_ceil(8)) {
            refuses_broken_states(&spi::factory(), h.settings(a), some);
        }
    }
}

/// Words of 8 bits read as text, each line's apart, and every word measures the clock.
#[test]
fn each_lines_words_are_a_text_and_measure_the_clock() {
    let schema = spi::schema();
    for kind in [spi::SENT, spi::ANSWERED, spi::WIDE] {
        let k = &schema.kinds[usize::from(kind.0)];
        assert_eq!(k.text, Some(spi::DATA), "{}", k.name);
        assert_eq!(k.measure.as_ref().unwrap().what, Measure::Rate);
    }
    let rows: Vec<&str> = schema.bits_rows().collect();
    assert_eq!(rows, ["MOSI bits", "MISO bits"]);
}
