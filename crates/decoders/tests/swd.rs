//! SWD, ADIv5 and MEM-AP on synthetic wires.

mod common;

use common::*;
use escapement_tickwave_decode::{
    AnalysisId, BindError, CutBy, FieldId, Host, Id, InputSpec, Item, KindId, Ref, Span, Status,
    Tick, Value, name,
};
use escapement_tickwave_decoders::{adiv5, swd};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

const P: Tick = 10;

fn all() -> Vec<Span> {
    vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }]
}

/// SWD, ADIv5 and MEM-AP on `w`, at most `most` ticks of its edges a read.
fn host(w: Wires, most: usize, local: Option<Tick>) -> (Host, [AnalysisId; 3]) {
    host_adi(w, most, local, &[])
}

/// As `host`, with ADIv5 bound with `adi`.
fn host_adi(
    w: Wires,
    most: usize,
    local: Option<Tick>,
    adi: &[(&str, escapement_tickwave_decode::Setting)],
) -> (Host, [AnalysisId; 3]) {
    let mut h = Host::default();
    let input = wire(Few { of: w, most }, local);
    let s = add(&mut h, "swd", swd::factory(), input, &[]);
    let on = InputSpec::Upstream(s);
    let a = add(&mut h, "adi", adiv5::adi_factory(), on, adi);
    let on = InputSpec::Upstream(a);
    let m = add(&mut h, "mem", adiv5::mem_factory(), on, &[]);
    (h, [s, a, m])
}

fn finish(h: &mut Host) {
    h.run_until(|_| false).unwrap();
}

fn decoded(w: Wires) -> Vec<String> {
    let (mut h, a) = host(w, usize::MAX, None);
    finish(&mut h);
    all_items(&h, &a)
}

fn of(h: &Host, a: AnalysisId, kind: KindId) -> Vec<Item> {
    let mut items: Vec<Item> = (h.store(a).items().values())
        .filter(|i| i.id.kind == kind)
        .cloned()
        .collect();
    items.sort_by_key(|i| i.start);
    items
}

fn value(i: &Item, f: FieldId) -> Option<Value> {
    i.field(f).map(|f| f.value.clone())
}

fn word(i: &Item, f: FieldId) -> Option<u64> {
    match value(i, f)? {
        Value::Word { value, .. } => Some(value),
        _ => None,
    }
}

/// A memory access's value, its bytes read as a little-endian number, where it is known.
fn mem(i: &Item) -> Option<u64> {
    match value(i, adiv5::MEM_VALUE)? {
        Value::Bits { bytes, .. } => {
            Some(bytes.iter().rev().fold(0, |n, &b| n << 8 | u64::from(b)))
        }
        _ => None,
    }
}

/// A memory access's value as its bytes, lowest address first, and its width in bits.
fn mem_bytes(i: &Item) -> Option<(Vec<u8>, u32)> {
    match value(i, adiv5::MEM_VALUE)? {
        Value::Bits { bytes, bits } => Some((bytes.to_vec(), bits)),
        _ => None,
    }
}

fn named(i: &Item, f: FieldId) -> Option<u16> {
    match value(i, f)? {
        Value::Name(n) => Some(n),
        _ => None,
    }
}

const DPIDR: u32 = 0x0BC1_1477;
const IDR: u32 = 0x2477_0011;

fn session() -> Vec<T> {
    let wait = T {
        ack: 2,
        ..ap_read(0xC, 0)
    };
    vec![
        dp_read(0x0, DPIDR),
        dp_write(0x8, 0x0000_00F0),
        ap_read(0xC, 0),
        dp_read(0xC, IDR),
        wait,
        ap_read(0xC, 0),
    ]
}

#[test]
fn transfers_decode_as_encoded() {
    let ts = session();
    let (b, _) = bits(&ts);
    let (mut h, [s, a, m]) = host(wires(&b, P), 100, None);
    finish(&mut h);
    for x in [s, a, m] {
        fits_its_rows(&h, x);
    }
    let got = of(&h, s, swd::TRANSFER);
    assert_eq!(got.len(), ts.len());
    for (i, t) in got.iter().zip(&ts) {
        let port = if t.ap { swd::AP } else { swd::DP };
        let dir = if t.read { swd::READ } else { swd::WRITE };
        assert_eq!(named(i, swd::PORT), Some(port));
        assert_eq!(named(i, swd::DIR), Some(dir));
        assert_eq!(word(i, swd::A), Some(u64::from(t.addr)));
        let ack = if t.ack == 1 { 0 } else { 1 };
        assert_eq!(named(i, swd::ACK), Some(ack));
        if t.ack == 1 {
            assert_eq!(word(i, swd::DATA), Some(u64::from(t.data)));
            assert_eq!(value(i, swd::PARITY), Some(Value::Name(swd::PARITY_OK)));
            assert_eq!(i.seq(swd::DATA_BITS).len(), 32);
        }
        assert_eq!(i.status, Some(Status::Complete));
    }
    assert_eq!(
        got[5].links,
        vec![(swd::RETRY_OF, Ref::Own(got[4].id))],
        "the retry links to the WAIT it repeats"
    );
    let dp = of(&h, a, adiv5::DP_READ);
    assert_eq!(named(&dp[0], adiv5::DP_REG), Some(0), "DPIDR");
    assert_eq!(word(&dp[0], adiv5::DP_VALUE), Some(u64::from(DPIDR)));
    let reads = of(&h, a, adiv5::AP_READ);
    assert_eq!(reads.len(), 2);
    let idr = &reads[0];
    assert_eq!(word(idr, adiv5::AP_REG), Some(0xFC));
    assert_eq!(named(idr, adiv5::AP_NAME), Some(10), "IDR");
    assert_eq!(
        word(idr, adiv5::AP_VALUE),
        Some(u64::from(IDR)),
        "from RDBUFF"
    );
    assert_eq!(
        idr.links,
        vec![
            (adiv5::R_REQUEST, Ref::Upstream(got[2].id)),
            (adiv5::R_CONTEXT, Ref::Own(of(&h, a, adiv5::DP_WRITE)[0].id)),
            (adiv5::R_DATA, Ref::Upstream(got[3].id)),
        ]
    );
    assert_eq!(
        named(idr, adiv5::AP_CLASS),
        Some(adiv5::MEM_AP),
        "its own IDR"
    );
    assert_eq!(
        reads[1].cut,
        Some(escapement_tickwave_decode::CutBy::RecordingEnd)
    );
    assert_eq!(
        reads[1].status,
        Some(Status::Incomplete(adiv5::ENDS_UNREAD)),
        "the last read is never read back"
    );
    assert_eq!(
        named(&reads[1], adiv5::AP_CLASS),
        Some(adiv5::MEM_AP),
        "an IDR read never read back has the class known before it"
    );
}

/// An Arm JTAG-AP's IDR: revision 2, Arm, no class, variant 1, type 0.
const JTAG_AP_IDR: u32 = 0x2476_0010;

#[test]
fn ap_registers_are_named_by_the_class_an_idr_read_gives() {
    let ts = vec![
        dp_write(0x8, 0x0000_0000),
        ap_write(0x4, 0x0000_0001),
        dp_write(0x8, 0x0000_00F0),
        ap_read(0xC, 0),
        dp_read(0xC, JTAG_AP_IDR),
        dp_write(0x8, 0x0000_0000),
        ap_write(0x4, 0x0000_0001),
        ap_write(0xC, 0x0000_0002),
        dp_write(0x8, 0x0100_00F0),
        ap_read(0xC, 0),
        dp_read(0xC, IDR),
        dp_write(0x8, 0x0100_0000),
        ap_write(0x4, 0x2000_0000),
        ap_write(0xC, 0x0000_0003),
        dp_write(0x8, 0x0200_00F0),
        ap_read(0xC, 0),
        dp_read(0xC, 0x2477_0111),
    ];
    let (b, _) = bits(&ts);
    let (mut h, [_, a, m]) = host(wires(&b, P), 100, None);
    finish(&mut h);
    let writes = of(&h, a, adiv5::AP_WRITE);
    let got: Vec<_> = (writes.iter())
        .map(|i| (named(i, adiv5::AP_NAME), value(i, adiv5::AP_CLASS)))
        .collect();
    let class = |n| Some(Value::Name(n));
    assert_eq!(
        got,
        [
            (
                None,
                Some(Value::Unknown {
                    reason: adiv5::NO_IDR,
                    needs: Some(adiv5::NEEDS_IDR),
                })
            ),
            (Some(11), class(adiv5::JTAG_AP)),
            (None, class(adiv5::JTAG_AP)),
            (Some(1), class(adiv5::MEM_AP)),
            (Some(3), class(adiv5::MEM_AP)),
        ],
        "PSEL, a JTAG-AP's reserved 0x0C, then a MEM-AP's TAR and DRW"
    );
    let reads = of(&h, a, adiv5::AP_READ);
    let classes: Vec<_> = reads.iter().map(|i| value(i, adiv5::AP_CLASS)).collect();
    let unidentifiable = Some(Value::Unknown {
        reason: adiv5::UNIDENTIFIABLE,
        needs: None,
    });
    assert_eq!(
        classes,
        [class(adiv5::JTAG_AP), class(adiv5::MEM_AP), unidentifiable],
        "an IDR with reserved bits set leaves AP 2 unidentifiable"
    );
    let got: Vec<_> = (of(&h, m, adiv5::MEM_WRITE).iter())
        .map(|i| word(i, adiv5::ADDRESS))
        .collect();
    assert_eq!(
        got,
        [Some(0x2000_0000)],
        "MEM-AP skips the JTAG-AP, and an AP not yet identified writes at no TAR"
    );
}

#[test]
fn the_idr_setting_identifies_aps_from_the_start_until_an_idr_read() {
    let ts = vec![
        dp_write(0x8, 0x0000_0000),
        ap_write(0x4, 0x2000_0000),
        ap_write(0xC, 0x0000_0001),
        dp_write(0x8, 0x0100_0000),
        ap_write(0x4, 0x0000_0001),
        ap_write(0xC, 0x0000_0002),
        dp_write(0x8, 0x0200_0000),
        ap_write(0x0, 0x0000_0000),
        // AP 1's own IDR read: a MEM-AP after all.
        dp_write(0x8, 0x0100_00F0),
        ap_read(0xC, 0),
        dp_read(0xC, IDR),
        dp_write(0x8, 0x0100_0000),
        ap_write(0x4, 0x2000_0010),
    ];
    let (b, _) = bits(&ts);
    let idr = adiv5::idr(&[IDR.into(), JTAG_AP_IDR.into(), adiv5::IDR_NOT_GIVEN]);
    let (mut h, [_, a, m]) = host_adi(wires(&b, P), 100, None, &[idr]);
    finish(&mut h);
    let class = |n| Some(Value::Name(n));
    let got: Vec<_> = (of(&h, a, adiv5::AP_WRITE).iter())
        .map(|i| (named(i, adiv5::AP_NAME), value(i, adiv5::AP_CLASS)))
        .collect();
    assert_eq!(
        got,
        [
            (Some(1), class(adiv5::MEM_AP)),
            (Some(3), class(adiv5::MEM_AP)),
            (Some(11), class(adiv5::JTAG_AP)),
            (None, class(adiv5::JTAG_AP)),
            (
                None,
                Some(Value::Unknown {
                    reason: adiv5::NO_IDR,
                    needs: Some(adiv5::NEEDS_IDR),
                })
            ),
            (Some(1), class(adiv5::MEM_AP)),
        ],
        "AP 0 a MEM-AP and AP 1 a JTAG-AP from the start, AP 2 left out, then AP 1's IDR read"
    );
    let mem: Vec<_> = (of(&h, m, adiv5::MEM_WRITE).iter())
        .map(|i| word(i, adiv5::ADDRESS))
        .collect();
    assert_eq!(mem, [Some(0x2000_0000)], "MEM-AP skips AP 1 as a JTAG-AP");
}

#[test]
fn an_aps_class_outlasts_a_gap() {
    let ts = vec![
        dp_write(0x8, 0x0000_00F0),
        ap_read(0xC, 0),
        dp_read(0xC, JTAG_AP_IDR),
        dp_write(0x8, 0x0000_0000),
        dp_write(0x8, 0x0000_0000),
        ap_write(0x4, 0x0000_0001),
    ];
    let (b, starts) = bits(&ts);
    // Through the first SELECT write after the IDR comes back.
    let gap = Span {
        start: rise(starts[3] + 20, P),
        end: rise(starts[4] - 1, P),
    };
    let mut w = wires(&b, P);
    w.lines[1].gaps.push(gap);
    let (mut h, [_, a, _]) = host(w, 64, None);
    finish(&mut h);
    let writes = of(&h, a, adiv5::AP_WRITE);
    assert_eq!(writes.len(), 1);
    assert_eq!(named(&writes[0], adiv5::AP_CLASS), Some(adiv5::JTAG_AP));
    assert_eq!(named(&writes[0], adiv5::AP_NAME), Some(11), "PSEL");
}

/// From the recording's start nothing says that SELECT isn't known. After a gap an item does, until
/// SELECT is written, and each access says why it knows neither its bank nor its AP.
#[test]
fn a_gap_loses_select_until_it_is_written_again() {
    let ts = [
        dp_write(0x8, 0),
        dp_read(0x4, 0xF000_0040),
        dp_read(0x0, DPIDR),
        dp_read(0x4, 0xF000_0040),
        ap_write(0x0, 0x2300_0012),
        dp_write(0x8, 0),
        ap_write(0x0, 0x2300_0012),
    ];
    let (b, starts) = bits(&ts);
    let gap = Span {
        start: rise(starts[2] + 5, P),
        end: rise(starts[3] - 2, P),
    };
    let mut w = wires(&b, P);
    w.lines.iter_mut().for_each(|l| l.gaps.push(gap));
    let (mut h, [_, a, _]) = host(w, 64, None);
    finish(&mut h);
    let needs = |reason| {
        Some(Value::Unknown {
            reason,
            needs: Some(adiv5::NEEDS_SELECT),
        })
    };
    let contexts = of(&h, a, adiv5::CONTEXT);
    let writes = of(&h, a, adiv5::DP_WRITE);
    assert_eq!((contexts.len(), writes.len()), (1, 2));
    let lost = &contexts[0];
    assert_eq!((lost.start, lost.end), (gap.end, Some(writes[1].start)));
    assert_eq!(value(lost, adiv5::SELECT), needs(adiv5::LOST_SELECT));
    assert_eq!(
        lost.links,
        [(adiv5::RESOLVED_BY, Ref::Own(writes[1].id))],
        "the write that says it again"
    );
    let regs: Vec<_> = (of(&h, a, adiv5::DP_READ).iter())
        .map(|i| value(i, adiv5::DP_REG))
        .collect();
    assert_eq!(regs, [Some(Value::Name(6)), needs(adiv5::LOST_BANK)]);
    let aps: Vec<_> = (of(&h, a, adiv5::AP_WRITE).iter())
        .map(|i| value(i, adiv5::AP))
        .collect();
    let ap = Some(Value::Word { value: 0, bits: 8 });
    assert_eq!(aps, [needs(adiv5::LOST_SELECT), ap]);
}

#[test]
fn an_idr_gives_the_class_table_c1_3_does() {
    let cases = [
        (0x0000_0000, Ok(adiv5::ABSENT)),
        (IDR, Ok(adiv5::MEM_AP)),
        (0x8477_0001, Ok(adiv5::MEM_AP)),
        (JTAG_AP_IDR, Ok(adiv5::JTAG_AP)),
        (0x2476_2000, Ok(adiv5::COM_AP)),
        // Arm, no class, but variant zero: not a JTAG-AP.
        (0x2476_0000, Ok(adiv5::OTHER)),
        // Another designer's AP of no class.
        (0x002E_0010, Ok(adiv5::OTHER)),
        // An early Arm DAP: no designer, CLASS reads as zero, TYPE says AHB or JTAG.
        (0x0000_0001, Ok(adiv5::MEM_AP)),
        (0x0000_0010, Ok(adiv5::JTAG_AP)),
        // Reserved bits 12:8 set.
        (0x2477_0111, Err(adiv5::UNIDENTIFIABLE)),
    ];
    for (idr, want) in cases {
        assert_eq!(adiv5::ap_class(idr), want, "IDR 0x{idr:08X}");
    }
}

#[test]
fn a_data_change_at_a_rise_counts_after_it_in_either_order() {
    let ts = session();
    let (b, starts) = bits(&ts);
    // A data bit of the IDR read that differs from the bit before it.
    let first = starts[3] + 12;
    let k = (first + 1..first + 32).find(|&k| b[k] != b[k - 1]).unwrap();
    let mut moved = wires(&b, P);
    let at = rise(k, P) - P / 2;
    let e = moved.lines[1].edges.iter().position(|&x| x == at).unwrap();
    moved.lines[1].edges[e] = rise(k, P);
    let mut held = b.clone();
    held[k] = b[k - 1];
    let want = decoded(wires(&held, P));
    assert_eq!(decoded(moved.clone()), want);
    moved.reversed = true;
    let same = "the order of coincident changes does not matter";
    assert_eq!(decoded(moved), want, "{same}");
}

#[test]
fn a_gap_is_lost_input_that_every_stacked_analysis_declares_again() {
    let mut ts = session();
    ts[2].data = 0;
    let (b, starts) = bits(&ts);
    let gap = Span {
        start: rise(starts[2] + 20, P),
        end: rise(starts[3] - 1, P),
    };
    let mut w = wires(&b, P);
    w.lines[1].gaps.push(gap);
    let (mut h, [s, a, m]) = host(w, 64, None);
    finish(&mut h);
    for x in [s, a, m] {
        assert_eq!(h.lost(x), &[gap], "{}", h.name(x));
    }
    let got = of(&h, s, swd::TRANSFER);
    assert_eq!(
        got.len(),
        ts.len() - 1,
        "the transfer the gap cuts is not framed"
    );
    assert!(
        got.iter()
            .all(|i| i.end.unwrap() <= gap.start || i.start >= gap.end)
    );
    let contexts = of(&h, a, adiv5::CONTEXT);
    let after = contexts.iter().find(|c| c.start == gap.end).unwrap();
    assert_eq!(
        value(after, adiv5::SELECT),
        Some(Value::Unknown {
            reason: adiv5::LOST_SELECT,
            needs: Some(adiv5::NEEDS_SELECT),
        })
    );
}

#[test]
fn mem_ap_follows_tar_and_csw_through_posted_reads() {
    let ts = vec![
        dp_write(0x8, 0x0000_0000),
        ap_write(0x0, 0x2300_0012),
        ap_write(0x4, 0x2000_0000),
        ap_read(0xC, 0),
        ap_read(0xC, 0x1111_1111),
        dp_read(0xC, 0x2222_2222),
        ap_write(0xC, 0x3333_3333),
    ];
    let (b, _) = bits(&ts);
    let (mut h, [_, a, m]) = host(wires(&b, P), 100, None);
    finish(&mut h);
    let writes = of(&h, a, adiv5::AP_WRITE);
    let (csw, tar) = (writes[0].id, writes[1].id);
    let reads = of(&h, m, adiv5::MEM_READ);
    let got: Vec<_> = (reads.iter())
        .map(|i| (word(i, adiv5::ADDRESS), mem(i)))
        .collect();
    assert_eq!(
        got,
        [
            (Some(0x2000_0000), Some(0x1111_1111)),
            (Some(0x2000_0004), Some(0x2222_2222)),
        ]
    );
    assert!(
        reads[0]
            .links
            .contains(&(adiv5::ADDRESS_FROM, Ref::Upstream(tar)))
    );
    assert!(
        reads[1]
            .links
            .contains(&(adiv5::ADDRESS_FROM, Ref::Own(reads[0].id)))
    );
    assert!(
        reads[1]
            .links
            .contains(&(adiv5::INCREMENT_FROM, Ref::Upstream(csw)))
    );
    let w = of(&h, m, adiv5::MEM_WRITE);
    assert_eq!(word(&w[0], adiv5::ADDRESS), Some(0x2000_0008));
    assert_eq!(mem(&w[0]), Some(0x3333_3333));
}

#[test]
fn a_local_start_says_what_it_cannot_know_yet() {
    let ts = vec![
        dp_write(0x8, 0x0000_0000),
        ap_write(0x4, 0x2000_0000),
        ap_read(0xC, 0),
        dp_read(0xC, 0x1111_1111),
    ];
    let (b, starts) = bits(&ts);
    let local = rise(starts[1], P) - P;
    let (mut h, [s, a, m]) = host(wires(&b, P), 64, Some(local));
    finish(&mut h);
    assert_eq!(
        of(&h, s, swd::TRANSFER).len(),
        3,
        "the SELECT write is before the start"
    );
    let context = &of(&h, a, adiv5::CONTEXT)[0];
    assert_eq!(context.start, local);
    assert_eq!(
        value(context, adiv5::SELECT),
        Some(Value::Unknown {
            reason: adiv5::NO_SELECT,
            needs: Some(adiv5::NEEDS_SELECT),
        })
    );
    let write = &of(&h, a, adiv5::AP_WRITE)[0];
    assert!(matches!(
        value(write, adiv5::AP),
        Some(Value::Unknown { .. })
    ));
    assert_eq!(
        value(write, adiv5::AP_CLASS),
        Some(Value::Unknown {
            reason: adiv5::NO_SELECT,
            needs: Some(adiv5::NEEDS_SELECT),
        }),
        "no AP, so no class"
    );
    let mem = of(&h, m, adiv5::MEM_CONTEXT);
    assert_eq!(mem.len(), 1, "MEM-AP says the AP register is unknown");
    assert_eq!(
        value(&mem[0], adiv5::ACCESS),
        Some(Value::Unknown {
            reason: adiv5::AP_UNKNOWN,
            needs: Some(adiv5::MEM_NEEDS_SELECT),
        })
    );
}

/// Dormant to SWD: the selection alert, four idle bits and SWD's activation code, then a line reset;
/// and JTAG to SWD after another.
fn selection() -> Vec<bool> {
    let reset = || {
        let mut r = vec![true; 56];
        r.extend([false; 2]);
        r
    };
    let lsb = |v: u128, n: usize| -> Vec<bool> { (0..n).map(|k| v >> k & 1 != 0).collect() };
    let mut head = vec![true; 8];
    head.extend(lsb(0x19BC_0EA2_E3DD_AFE9_8685_2D95_6209_F392, 128));
    head.extend([false; 4]);
    head.extend(lsb(0x1A, 8));
    head.extend(reset());
    head.extend(lsb(0xE79E, 16));
    head.extend(reset());
    head
}

#[test]
fn line_resets_and_selection_sequences_are_masked() {
    let ts = session();
    let head = [selection(), bits(&ts).0].concat();
    let (mut h, [s, _, _]) = host(wires(&head, P), 100, None);
    finish(&mut h);
    assert_eq!(of(&h, s, swd::TRANSFER).len(), ts.len());
}

/// A gap that loses no bit still parts a sequence: what follows decodes as where a recording starts
/// there.
#[test]
fn a_sequence_a_gap_parts_is_not_one() {
    let b = [selection(), bits(&session()).0].concat();
    let words = |ts: &[Item]| -> Vec<_> { ts.iter().map(|t| word(t, swd::DATA)).collect() };
    // Halfway through the selection alert, and through the switch from JTAG.
    for part in [8 + 64, 8 + 128 + 4 + 8 + 58 + 8] {
        let mut w = wires(&b, P);
        let at = rise(part - 1, P);
        let (start, end) = (at + 1, at + 3);
        w.lines[1].gaps.push(Span { start, end });
        let (mut h, [s, _, _]) = host(w, 100, None);
        finish(&mut h);
        let mut got = of(&h, s, swd::TRANSFER);
        got.retain(|t| t.start >= end);
        let want = swd_of(&b[part..], &[]);
        assert_eq!(words(&got), words(&want), "from bit {part}");
    }
}

/// A write's last bits, the idle ones and the next request can spell a 16-bit switch, which is one
/// only after a line reset.
#[test]
fn a_switchs_bits_with_no_line_reset_before_them_are_transfers() {
    for (switch, data) in [(0xE79E_u32, 0xE780_0000), (0xE3BC, 0xEF00_0001)] {
        let ts = [ap_write(0x4, data), ap_read(0xC, 0), dp_read(0xC, IDR)];
        let (b, starts) = bits(&ts);
        let at = starts[1] + 3 - 16;
        assert!((0..16).all(|k| b[at + k] == (switch >> k & 1 != 0)));
        let (mut h, [s, _, _]) = host(wires(&b, P), 100, None);
        finish(&mut h);
        assert_eq!(of(&h, s, swd::TRANSFER).len(), ts.len(), "{switch:X}");
    }
}

#[test]
fn mem_ap_does_not_increment_past_a_1_kib_boundary() {
    let ts = vec![
        dp_write(0x8, 0x0000_0000),
        ap_write(0x0, 0x2300_0012),
        ap_write(0x4, 0x2000_03FC),
        ap_write(0xC, 1),
        ap_write(0xC, 2),
    ];
    let (b, _) = bits(&ts);
    let (mut h, [_, _, m]) = host(wires(&b, P), 100, None);
    finish(&mut h);
    let w = of(&h, m, adiv5::MEM_WRITE);
    assert_eq!(word(&w[0], adiv5::ADDRESS), Some(0x2000_03FC));
    assert_eq!(
        value(&w[1], adiv5::ADDRESS),
        Some(Value::Unknown {
            reason: adiv5::PAST_1K,
            needs: Some(adiv5::NEEDS_TAR),
        })
    );
}

/// MEM-AP's addresses for `ts`'s memory writes.
fn write_addresses(ts: &[T]) -> Vec<Option<Value>> {
    let (b, _) = bits(ts);
    let (mut h, [_, _, m]) = host(wires(&b, P), 100, None);
    finish(&mut h);
    (of(&h, m, adiv5::MEM_WRITE).iter())
        .map(|i| value(i, adiv5::ADDRESS))
        .collect()
}

/// Two DRW writes after a CSW write of `csw` and a TAR write of `tar`.
fn two_writes(csw: u32, tar: u32) -> Vec<T> {
    vec![
        dp_write(0x8, 0x0000_0000),
        ap_write(0x0, csw),
        ap_write(0x4, tar),
        ap_write(0xC, 1),
        ap_write(0xC, 2),
    ]
}

fn at(a: u64) -> Option<Value> {
    Some(Value::Word { value: a, bits: 32 })
}

fn no_address(reason: escapement_tickwave_decode::Reason) -> Option<Value> {
    Some(Value::Unknown {
        reason,
        needs: Some(adiv5::NEEDS_TAR),
    })
}

#[test]
fn mem_ap_increments_as_csw_says_singly_or_packed() {
    // CSW's AddrInc (bits 5:4) and Size (bits 2:0), and the second write's address.
    let cases = [
        (0x02, at(0x2000_0000)),
        (0x10, at(0x2000_0001)),
        (0x11, at(0x2000_0002)),
        (0x12, at(0x2000_0004)),
        (0x20, at(0x2000_0004)),
        (0x21, at(0x2000_0004)),
        (0x22, no_address(adiv5::PACKED_WORD)),
        (0x23, no_address(adiv5::PACKED_WIDE)),
        (0x32, no_address(adiv5::CSW_RESERVED)),
        (0x16, no_address(adiv5::CSW_RESERVED)),
    ];
    for (csw, want) in cases {
        let got = write_addresses(&two_writes(0x2300_0000 | csw, 0x2000_0000));
        assert_eq!(got, [at(0x2000_0000), want], "CSW 0x{csw:02X}");
    }
    let packed = |tar| write_addresses(&two_writes(0x2300_0020, tar))[1].clone();
    assert_eq!(
        packed(0x2000_03FA),
        at(0x2000_03FE),
        "from off a word boundary"
    );
    assert_eq!(packed(0x2000_03FE), no_address(adiv5::PAST_1K));
}

#[test]
fn a_csw_read_shows_whether_the_mem_ap_took_packed_word_accesses() {
    // A MEM-AP that takes only words reads AddrInc back as off.
    for (held, second) in [
        (0x2300_0022, at(0x2000_0004)),
        (0x2300_0002, at(0x2000_0000)),
    ] {
        let mut ts = two_writes(0x2300_0022, 0x2000_0000);
        ts.splice(2..2, [ap_read(0x0, 0), dp_read(0xC, held)]);
        assert_eq!(
            write_addresses(&ts),
            [at(0x2000_0000), second],
            "CSW read back as 0x{held:08X}"
        );
    }
}

/// An item says that SELECT isn't known after a gap. Another gap leaves it incomplete, and the
/// recording's end doesn't.
#[test]
fn what_says_select_is_not_known_is_incomplete_where_a_gap_cuts_it() {
    let ts = [0, 1, 2, 3, 4].map(|_| ap_read(0xC, 0));
    let (b, starts) = bits(&ts);
    let mut w = wires(&b, P);
    for k in [0, 2] {
        w.lines[1].gaps.push(Span {
            start: rise(starts[k] + 20, P),
            end: rise(starts[k + 1] - 1, P),
        });
    }
    let (mut h, [_, a, m]) = host(w, 64, None);
    finish(&mut h);
    for (x, context, gap) in [
        (a, adiv5::CONTEXT, adiv5::GAP_CUT),
        (m, adiv5::MEM_CONTEXT, adiv5::MEM_GAP_CUT),
    ] {
        let cut: Vec<_> = (of(&h, x, context).iter())
            .filter_map(|i| Some((i.cut?, i.status?)))
            .collect();
        let want = [
            (CutBy::Gap, Status::Incomplete(gap)),
            (CutBy::RecordingEnd, Status::Complete),
        ];
        assert_eq!(cut, want, "{}", h.name(x));
    }
}

#[test]
fn mem_ap_forgets_tar_across_a_gap() {
    let ts = vec![
        dp_write(0x8, 0x0000_0000),
        ap_write(0x4, 0x2000_0000),
        ap_read(0xC, 0),
        dp_write(0x8, 0x0000_0000),
        ap_read(0xC, 0),
        dp_read(0xC, 0x1111_1111),
    ];
    let (b, starts) = bits(&ts);
    let gap = Span {
        start: rise(starts[2] + 20, P),
        end: rise(starts[3] - 1, P),
    };
    let mut w = wires(&b, P);
    w.lines[1].gaps.push(gap);
    let (mut h, [_, _, m]) = host(w, 64, None);
    finish(&mut h);
    let reads = of(&h, m, adiv5::MEM_READ);
    assert_eq!(reads.len(), 1);
    assert_eq!(
        value(&reads[0], adiv5::ADDRESS),
        Some(Value::Unknown {
            reason: adiv5::LOST_TAR,
            needs: Some(adiv5::NEEDS_TAR),
        })
    );
}

/// MEM-AP's memory accesses for `ts`, reads and writes in order.
fn accesses(ts: &[T]) -> Vec<Item> {
    let (b, _) = bits(ts);
    let (mut h, [_, _, m]) = host(wires(&b, P), 100, None);
    finish(&mut h);
    let mut all = of(&h, m, adiv5::MEM_READ);
    all.extend(of(&h, m, adiv5::MEM_WRITE));
    all.sort_by_key(|i| i.start);
    all
}

/// SELECT AP 0 bank 0, CSW `csw` and TAR `tar`, then `then`.
fn at_csw(csw: u32, tar: u32, then: &[T]) -> Vec<T> {
    let mut ts = vec![
        dp_write(0x8, 0x0000_0000),
        ap_write(0x0, 0x2300_0000 | csw),
        ap_write(0x4, tar),
    ];
    ts.extend_from_slice(then);
    ts
}

fn why(reason: escapement_tickwave_decode::Reason) -> Option<Value> {
    Some(Value::Unknown {
        reason,
        needs: None,
    })
}

#[test]
fn a_narrow_access_takes_the_byte_lanes_its_address_gives() {
    // Table C2-3: a byte at TAR[1:0], a halfword at TAR[1]; little-endian lanes.
    let drw = 0xAABB_CCDD;
    let cases = [
        (0x10, 0x2000_0001, Some((vec![0xCC], 8))),
        (0x10, 0x2000_0003, Some((vec![0xAA], 8))),
        (0x11, 0x2000_0002, Some((vec![0xBB, 0xAA], 16))),
        (0x11, 0x2000_0000, Some((vec![0xDD, 0xCC], 16))),
        (0x12, 0x2000_0000, Some((vec![0xDD, 0xCC, 0xBB, 0xAA], 32))),
        // Packed bytes and halfwords: a word's worth, from TAR up, each in its address's lane.
        (0x20, 0x2000_0002, Some((vec![0xBB, 0xAA, 0xDD, 0xCC], 32))),
        (0x21, 0x2000_0002, Some((vec![0xBB, 0xAA, 0xDD, 0xCC], 32))),
        (0x22, 0x2000_0000, Some((vec![0xDD, 0xCC, 0xBB, 0xAA], 32))),
    ];
    for (csw, tar, want) in cases {
        let got = accesses(&at_csw(csw, tar, &[ap_write(0xC, drw)]));
        assert_eq!(got.len(), 1);
        assert_eq!(mem_bytes(&got[0]), want, "CSW 0x{csw:02X} at 0x{tar:08X}");
    }
}

#[test]
fn an_access_off_its_alignment_or_a_1_kib_boundary_has_no_value() {
    let cases = [
        (0x11, 0x2000_0001, adiv5::UNALIGNED),
        (0x12, 0x2000_0002, adiv5::UNALIGNED),
        (0x21, 0x2000_0003, adiv5::UNALIGNED),
        (0x20, 0x2000_03FE, adiv5::PAST_1K),
    ];
    for (csw, tar, reason) in cases {
        let got = accesses(&at_csw(csw, tar, &[ap_write(0xC, 1)]));
        assert_eq!(
            value(&got[0], adiv5::MEM_VALUE),
            why(reason),
            "CSW 0x{csw:02X} at 0x{tar:08X}"
        );
        assert_eq!(word(&got[0], adiv5::ADDRESS), Some(tar.into()));
    }
}

#[test]
fn without_csw_the_size_is_unknown_and_without_tar_a_narrow_lane_is() {
    let ts = [
        dp_write(0x8, 0x0000_0000),
        ap_write(0x4, 0x2000_0000),
        ap_write(0xC, 1),
    ];
    let got = accesses(&ts);
    assert_eq!(
        value(&got[0], adiv5::MEM_VALUE),
        Some(Value::Unknown {
            reason: adiv5::NO_CSW,
            needs: Some(adiv5::NEEDS_CSW),
        })
    );
    let no_tar = |csw: u32| {
        let ts = [
            dp_write(0x8, 0x0000_0000),
            ap_write(0x0, 0x2300_0000 | csw),
            ap_write(0xC, 0x1122_3344),
        ];
        accesses(&ts)[0].clone()
    };
    assert_eq!(
        mem(&no_tar(0x12)),
        Some(0x1122_3344),
        "a word's lanes need no address"
    );
    assert_eq!(
        value(&no_tar(0x10), adiv5::MEM_VALUE),
        Some(Value::Unknown {
            reason: adiv5::NO_TAR,
            needs: Some(adiv5::NEEDS_TAR),
        })
    );
}

#[test]
fn a_wide_access_is_one_memory_access_over_its_drw_words() {
    // Table C2-20: 64, 128 and 256 bits in 2, 4 and 8 DRW accesses, least significant word
    // first; TAR moves by the whole size after the last.
    for (csw, words) in [(0x13u32, 2u32), (0x14, 4), (0x15, 8)] {
        let mut drw: Vec<T> = (0..2 * words)
            .map(|k| ap_write(0xC, 0x1000_0000 + k))
            .collect();
        drw.push(ap_write(0x0, 0x2300_0002));
        drw.push(ap_write(0xC, 0xAAAA_AAAA));
        let got = accesses(&at_csw(csw, 0x2000_0000, &drw));
        assert_eq!(got.len(), 3, "CSW 0x{csw:02X}");
        let size = 4 * words;
        let want = |first: u32| -> Vec<u8> {
            (first..first + words)
                .flat_map(|k| (0x1000_0000 + k).to_le_bytes())
                .collect()
        };
        assert_eq!(mem_bytes(&got[0]), Some((want(0), 32 * words)));
        assert_eq!(mem_bytes(&got[1]), Some((want(words), 32 * words)));
        let addresses: Vec<_> = got.iter().map(|i| word(i, adiv5::ADDRESS)).collect();
        let base = 0x2000_0000u64;
        assert_eq!(
            addresses,
            [
                Some(base),
                Some(base + u64::from(size)),
                Some(base + 2 * u64::from(size))
            ],
            "CSW 0x{csw:02X}"
        );
        let access = got[0]
            .links
            .iter()
            .filter(|(l, _)| *l == adiv5::ACCESS_LINK)
            .count();
        assert_eq!(
            access, words as usize,
            "one access link for each DRW access"
        );
        assert!(got.iter().all(|i| i.status == Some(Status::Complete)));
    }
    // Auto-increment off: both doublewords at TAR.
    let drw: Vec<T> = (0..4).map(|k| ap_write(0xC, k)).collect();
    let got = accesses(&at_csw(0x03, 0x2000_0008, &drw));
    let addresses: Vec<_> = got.iter().map(|i| word(i, adiv5::ADDRESS)).collect();
    assert_eq!(addresses, [Some(0x2000_0008), Some(0x2000_0008)]);
}

#[test]
fn a_wide_read_takes_its_words_from_posted_reads() {
    let then = [
        ap_read(0xC, 0),
        ap_read(0xC, 0x1111_1111),
        dp_read(0xC, 0x2222_2222),
    ];
    let got = accesses(&at_csw(0x13, 0x2000_0000, &then));
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].id.kind, adiv5::MEM_READ);
    assert_eq!(mem(&got[0]), Some(0x2222_2222_1111_1111));
}

#[test]
fn a_wide_access_cut_short_says_why_and_what_tar_is_after_it() {
    // A CSW access ends the sequence: a written one makes no memory access, and TAR after it is
    // unknown where it increments.
    for (csw, after) in [(0x13, no_address(adiv5::WIDE_CUT)), (0x03, at(0x2000_0000))] {
        let then = [
            ap_write(0xC, 1),
            ap_write(0x0, 0x2300_0002),
            ap_write(0xC, 2),
        ];
        let got = accesses(&at_csw(csw, 0x2000_0000, &then));
        assert_eq!(got[0].cut, None);
        assert_eq!(got[0].status, Some(Status::Incomplete(adiv5::CSW_ENDS)));
        assert_eq!(value(&got[1], adiv5::ADDRESS), after, "CSW 0x{csw:02X}");
        assert_eq!(mem(&got[1]), Some(2));
    }
    // Any other register, or the other direction, is unpredictable: the access that interrupts
    // is dropped, and TAR is unknown until written again.
    for interrupt in [ap_write(0x4, 0x2000_0100), ap_read(0xC, 0)] {
        let then = [
            ap_write(0xC, 1),
            interrupt,
            dp_read(0xC, 0),
            ap_write(0x0, 0x2300_0012),
            ap_write(0xC, 2),
            ap_write(0x4, 0x2000_0200),
            ap_write(0xC, 3),
        ];
        let got = accesses(&at_csw(0x13, 0x2000_0000, &then));
        assert_eq!(got.len(), 3, "{interrupt:?}");
        assert_eq!(got[0].status, Some(Status::Incomplete(adiv5::INTERRUPTED)));
        assert_eq!(
            value(&got[1], adiv5::ADDRESS),
            no_address(adiv5::UNPREDICTABLE)
        );
        assert_eq!(value(&got[2], adiv5::ADDRESS), at(0x2000_0200));
    }
    // The recording ends first.
    let got = accesses(&at_csw(0x14, 0x2000_0000, &[ap_write(0xC, 1)]));
    assert_eq!(
        got[0].cut,
        Some(escapement_tickwave_decode::CutBy::RecordingEnd)
    );
    assert_eq!(got[0].status, Some(Status::Incomplete(adiv5::MEM_ENDS)));
}

#[test]
fn a_gap_cuts_a_wide_access_short() {
    let ts = at_csw(0x13, 0x2000_0000, &[ap_write(0xC, 1), ap_write(0xC, 2)]);
    let (b, starts) = bits(&ts);
    let gap = Span {
        start: rise(starts[3] + 50, P),
        end: rise(starts[4] - 1, P),
    };
    let mut w = wires(&b, P);
    w.lines[1].gaps.push(gap);
    let (mut h, [_, _, m]) = host(w, 64, None);
    finish(&mut h);
    let got = of(&h, m, adiv5::MEM_WRITE);
    assert_eq!(got[0].cut, Some(escapement_tickwave_decode::CutBy::Gap));
    assert_eq!(got[0].status, Some(Status::Incomplete(adiv5::MEM_GAP_CUT)));
}

#[test]
fn banked_data_accesses_reach_tars_16_byte_block_and_leave_tar() {
    // AP register bank 1 holds BD0 to BD3.
    let then = [
        dp_write(0x8, 0x0000_0010),
        ap_read(0x0, 0),
        dp_read(0xC, 0x1111_1111),
        ap_write(0xC, 0x2222_2222),
        dp_write(0x8, 0x0000_0000),
        ap_write(0xC, 0x3333_3333),
    ];
    let got = accesses(&at_csw(0x12, 0x2000_0014, &then));
    let seen: Vec<_> = got
        .iter()
        .map(|i| (word(i, adiv5::ADDRESS), mem(i)))
        .collect();
    assert_eq!(
        seen,
        [
            (Some(0x2000_0010), Some(0x1111_1111)),
            (Some(0x2000_001C), Some(0x2222_2222)),
            (Some(0x2000_0014), Some(0x3333_3333)),
        ],
        "BD0 and BD3 in TAR's block, then DRW at TAR, unmoved"
    );
    assert!(
        got[0]
            .links
            .iter()
            .all(|(l, _)| *l != adiv5::INCREMENT_FROM)
    );
}

#[test]
fn a_doubleword_through_banked_data_takes_a_register_pair() {
    // Table C2-11: BD2 then BD3 make the doubleword at the block's + 8. TAR stays in the block, for
    // BD0 and BD1 after them, though a DRW access of the size would move it to the next.
    let then = [
        dp_write(0x8, 0x0000_0010),
        ap_write(0x8, 0x1111_1111),
        ap_write(0xC, 0x2222_2222),
        ap_write(0x0, 0x3333_3333),
        ap_write(0x4, 0x4444_4444),
    ];
    let got = accesses(&at_csw(0x13, 0x2000_000C, &then));
    let seen: Vec<_> = (got.iter())
        .map(|i| (word(i, adiv5::ADDRESS), mem(i)))
        .collect();
    assert_eq!(
        seen,
        [
            (Some(0x2000_0008), Some(0x2222_2222_1111_1111)),
            (Some(0x2000_0000), Some(0x4444_4444_3333_3333)),
        ]
    );
    // The pair's second register first, or a size other than word or doubleword: unpredictable.
    let bank1 = |reg| [dp_write(0x8, 0x0000_0010), ap_write(reg, 1)];
    let got = accesses(&at_csw(0x13, 0x2000_0000, &bank1(0x4)));
    assert_eq!(value(&got[0], adiv5::MEM_VALUE), why(adiv5::BD_ORDER));
    let got = accesses(&at_csw(0x10, 0x2000_0000, &bank1(0x0)));
    assert_eq!(value(&got[0], adiv5::MEM_VALUE), why(adiv5::BD_SIZE));
}

#[test]
fn a_read_never_read_back_still_moves_tar() {
    // The AP write ends the posted read before RDBUFF returns its data.
    let then = [ap_read(0xC, 0), ap_write(0xC, 2)];
    let got = accesses(&at_csw(0x12, 0x2000_0000, &then));
    assert_eq!(value(&got[0], adiv5::MEM_VALUE), why(adiv5::UNREAD));
    assert_eq!(word(&got[1], adiv5::ADDRESS), Some(0x2000_0004));
    // A wide read whose last word never comes back: made, its value unknown, TAR moved.
    let then = [
        ap_read(0xC, 0),
        ap_read(0xC, 0x1111_1111),
        ap_write(0x4, 0x2000_0000),
        ap_write(0x0, 0x2300_0003),
        ap_write(0xC, 2),
    ];
    let got = accesses(&at_csw(0x13, 0x2000_0000, &then));
    assert_eq!(got[0].status, Some(Status::Complete));
    assert_eq!(value(&got[0], adiv5::MEM_VALUE), why(adiv5::UNREAD));
}

#[test]
fn a_parity_failure_drops_a_write_and_leaves_a_reads_value_unknown() {
    let then = [
        ap_write(0xC, 1),
        ap_read(0xC, 0),
        dp_read(0xC, 2),
        ap_write(0xC, 3),
    ];
    let ts = at_csw(0x12, 0x2000_0000, &then);
    let (mut b, starts) = bits(&ts);
    // Each data phase's parity bit: request 8, turnaround 1, ack 3, then a write's turnaround.
    b[starts[3] + 8 + 1 + 3 + 1 + 32] ^= true;
    b[starts[5] + 8 + 1 + 3 + 32] ^= true;
    let (mut h, [_, _, m]) = host(wires(&b, P), 100, None);
    finish(&mut h);
    let mut got = of(&h, m, adiv5::MEM_READ);
    got.extend(of(&h, m, adiv5::MEM_WRITE));
    got.sort_by_key(|i| i.start);
    let seen: Vec<_> = got
        .iter()
        .map(|i| (word(i, adiv5::ADDRESS), value(i, adiv5::MEM_VALUE)))
        .collect();
    assert_eq!(
        seen,
        [
            (Some(0x2000_0000), why(adiv5::MEM_PARITY)),
            (
                Some(0x2000_0004),
                Some(Value::Bits {
                    bytes: vec![3, 0, 0, 0].into(),
                    bits: 32
                })
            ),
        ],
        "the dropped write moves nothing; the read does"
    );
}

/// `bits` with a turnaround of `trn` cycles.
fn bits_turnaround(transfers: &[T], trn: usize) -> Vec<bool> {
    let mut out = vec![false; 8];
    for t in transfers {
        let a2 = t.addr & 4 != 0;
        let a3 = t.addr & 8 != 0;
        let parity = t.ap ^ t.read ^ a2 ^ a3;
        out.extend([true, t.ap, t.read, a2, a3, parity, false, true]);
        out.extend(vec![true; trn]);
        out.extend((0..3).map(|k| t.ack >> k & 1 != 0));
        if t.ack == 1 {
            if !t.read {
                out.extend(vec![true; trn]);
            }
            out.extend((0..32).map(|k| t.data >> k & 1 != 0));
            out.push(t.data.count_ones() % 2 == 1);
            if t.read {
                out.extend(vec![true; trn]);
            }
        } else {
            out.extend(vec![true; trn]);
        }
        out.extend([false, false]);
    }
    out.extend([false; 8]);
    out
}

#[test]
fn the_turnaround_is_a_setting_of_one_to_four_cycles() {
    let ts = session();
    for trn in 1..=4u8 {
        let b = bits_turnaround(&ts, usize::from(trn));
        let mut h = Host::default();
        let s = h
            .add(
                name("swd"),
                swd::factory(),
                InputSpec::Wire {
                    source: Box::new(wires(&b, P)),
                    local: None,
                },
                &[swd::turnaround(trn)],
                all(),
            )
            .unwrap();
        finish(&mut h);
        let got = of(&h, s, swd::TRANSFER);
        assert_eq!(got.len(), ts.len(), "turnaround {trn}");
        let data: Vec<_> = got.iter().map(|i| word(i, swd::DATA)).collect();
        let want: Vec<_> = (ts.iter())
            .map(|t| (t.ack == 1).then_some(u64::from(t.data)))
            .collect();
        assert_eq!(data, want, "turnaround {trn}");
        assert_eq!(
            turnarounds(&got[..2]),
            [Tick::from(trn); 2],
            "the first turnaround spans its cycles"
        );
        let trn2 = got[1].field(swd::TRN2).and_then(|f| f.span).unwrap();
        let data = got[1].field(swd::DATA).and_then(|f| f.span).unwrap();
        assert_eq!(
            data.start, trn2.end,
            "a write's data follows its second turnaround"
        );
        let bits = got[1].seq(swd::DATA_BITS);
        // After 8 idle bits and a read of 46 bits and two turnarounds.
        let tr = usize::from(trn);
        let first = rise(8 + 46 + 2 * tr + 11 + 2 * tr, P);
        assert_eq!(
            bits.first().map(|e| (e.cell.end, e.at)),
            Some((first, first)),
            "the data's first bit is on the line up to the rise that samples it"
        );
        let read = got[0].field(swd::TRN2).and_then(|f| f.span).unwrap();
        let parity = got[0].field(swd::PARITY).and_then(|f| f.span).unwrap();
        assert_eq!(
            read.start, parity.end,
            "a read's second turnaround follows its parity"
        );
    }
    for bad in [0, 5] {
        let refused = Host::default().add(
            name("swd"),
            swd::factory(),
            InputSpec::Wire {
                source: Box::new(wires(&[], P)),
                local: None,
            },
            &[swd::turnaround(bad)],
            all(),
        );
        assert_eq!(
            refused.err(),
            Some(BindError::SettingValue(name("turnaround")))
        );
    }
}

/// `transfers` onto `out` with a turnaround of `trn` cycles, a WAIT or FAULT carrying a data
/// phase where `orun` (ADIv5.2, B4.2.6): a read's 33 cycles undriven, here alternating.
fn link_bits(out: &mut Vec<bool>, transfers: &[T], trn: usize, orun: bool) {
    for t in transfers {
        let a2 = t.addr & 4 != 0;
        let a3 = t.addr & 8 != 0;
        let parity = t.ap ^ t.read ^ a2 ^ a3;
        out.extend([true, t.ap, t.read, a2, a3, parity, false, true]);
        out.extend(vec![true; trn]);
        out.extend((0..3).map(|k| t.ack >> k & 1 != 0));
        if t.ack == 1 || orun {
            if !t.read {
                out.extend(vec![true; trn]);
            }
            if t.ack == 1 || !t.read {
                out.extend((0..32).map(|k| t.data >> k & 1 != 0));
                out.push(t.data.count_ones() % 2 == 1);
            } else {
                out.extend((0..33).map(|k| k % 2 == 0));
            }
            if t.read {
                out.extend(vec![true; trn]);
            }
        } else {
            out.extend(vec![true; trn]);
        }
        out.extend([false, false]);
    }
}

fn swd_of(b: &[bool], settings: &[(&str, escapement_tickwave_decode::Setting)]) -> Vec<Item> {
    let mut h = Host::default();
    let s = h
        .add(
            name("swd"),
            swd::factory(),
            InputSpec::Wire {
                source: Box::new(wires(b, P)),
                local: None,
            },
            settings,
            all(),
        )
        .unwrap();
    finish(&mut h);
    of(&h, s, swd::TRANSFER)
}

/// Each transfer's first turnaround, in cycles.
fn turnarounds(ts: &[Item]) -> Vec<Tick> {
    (ts.iter())
        .map(|t| {
            t.field(swd::TRN)
                .and_then(|f| f.span)
                .map_or(0, |s| (s.end - s.start) / P)
        })
        .collect()
}

/// A DLCR write sets the turnaround of the transfers after it, under SELECT's bank 1; a line
/// reset sets it back to one cycle.
#[test]
fn a_dlcr_write_sets_the_turnaround_and_a_line_reset_sets_it_back() {
    let wait = T {
        ack: 2,
        ..ap_read(0xC, 0)
    };
    let mut b = vec![false; 8];
    // Bank 1, then DLCR: two cycles, its bit 0 set as CTRL/STAT's ORUNDETECT would be.
    link_bits(
        &mut b,
        &[dp_write(0x8, 1), dp_write(0x4, 1 << 8 | 1)],
        1,
        false,
    );
    link_bits(
        &mut b,
        &[dp_read(0x0, DPIDR), wait, ap_read(0xC, IDR)],
        2,
        false,
    );
    b.extend([true; 60]);
    b.extend([false; 2]);
    link_bits(&mut b, &[dp_read(0x0, DPIDR)], 1, false);
    // Still bank 1: a DLCR write whose data's parity fails changes nothing.
    let mut bad = vec![];
    link_bits(&mut bad, &[dp_write(0x4, 3 << 8)], 1, false);
    bad[8 + 1 + 3 + 1 + 32] ^= true;
    b.extend(bad);
    link_bits(&mut b, &[dp_read(0x0, DPIDR)], 1, false);
    b.extend([false; 8]);
    let ts = swd_of(&b, &[]);
    assert_eq!(turnarounds(&ts), [1, 1, 2, 2, 2, 1, 1, 1]);
    let data: Vec<_> = ts.iter().map(|t| word(t, swd::DATA)).collect();
    let (dpidr, idr) = (Some(u64::from(DPIDR)), Some(u64::from(IDR)));
    assert_eq!(
        data,
        [
            Some(1),
            Some(0x101),
            dpidr,
            None,
            idr,
            dpidr,
            Some(0x300),
            dpidr
        ]
    );
}

/// The line reset is at least 50 clocks with SWDIO high (ADIv5.2, B4.3.3).
#[test]
fn a_line_reset_is_fifty_ones_and_no_fewer() {
    let read = [dp_read(0x0, DPIDR)];
    for (ones, trn) in [(49, 2), (50, 1)] {
        let mut b = vec![false; 8];
        link_bits(&mut b, &read, 2, false);
        b.push(false);
        b.extend(vec![true; ones]);
        b.extend([false; 12]);
        link_bits(&mut b, &read, trn, false);
        b.extend([false; 8]);
        let whole: Vec<Item> = (swd_of(&b, &[swd::turnaround(2)]).into_iter())
            .filter(|t| word(t, swd::DATA) == Some(DPIDR.into()))
            .collect();
        assert_eq!(turnarounds(&whole), [2, trn as Tick], "{ones} ones");
    }
}

/// 50 ones in a row are a line reset, but not where a gap parts them: what the line did in it isn't
/// known.
#[test]
fn ones_a_gap_parts_are_no_line_reset() {
    let read = [dp_read(0x0, DPIDR)];
    let mut b = vec![false; 8];
    link_bits(&mut b, &read, 2, false);
    let ones = b.len();
    b.extend([true; 60]);
    b.extend([false; 12]);
    link_bits(&mut b, &read, 2, false);
    b.extend([false; 8]);
    for (gap, cycles) in [(false, vec![2]), (true, vec![2, 2])] {
        let mut w = wires(&b, P);
        if gap {
            let at = rise(ones + 40, P);
            let (start, end) = (at + 1, at + 3);
            w.lines[1].gaps.push(Span { start, end });
        }
        let mut h = Host::default();
        let turn = [swd::turnaround(2)];
        let s = add(&mut h, "swd", swd::factory(), wire(w, None), &turn);
        finish(&mut h);
        let ts = of(&h, s, swd::TRANSFER);
        let whole: Vec<Item> = (ts.into_iter())
            .filter(|t| word(t, swd::DATA) == Some(DPIDR.into()))
            .collect();
        assert_eq!(turnarounds(&whole), cycles, "a gap {gap}");
    }
}

/// Input that ends, or a gap that begins, anywhere in a session leaves the transfers and the errors
/// whose rises all came before, and no others: a transfer cut there is no transfer, and neither is
/// anything its bits look like. In each turnaround, with overrun detection off and on.
#[test]
fn an_input_cut_anywhere_gives_the_transfers_it_holds_whole_and_no_others() {
    let mut r = fastrand::Rng::with_seed(1);
    for (trn, orun) in [(1, false), (2, false), (4, false), (1, true), (3, true)] {
        let sent: Vec<T> = (0..12)
            .map(|_| {
                let make = [dp_read, ap_write, ap_read][r.usize(..3)];
                // `link_bits` has no missing acknowledge under overrun detection.
                let ack = [1, 1, 1, 2, 4, 7][r.usize(..if orun { 5 } else { 6 })];
                T {
                    ack,
                    ..make(r.u8(0..4) * 4, r.u32(..))
                }
            })
            .collect();
        let mut b = vec![false; 8];
        link_bits(&mut b, &sent, trn, orun);
        b.extend([false; 8]);
        let settings = [swd::turnaround(trn as u8), swd::orundetect(orun)];
        // Of the kinds that a request's bits alone could give.
        let given = |w: Wires| -> Vec<Id> {
            let mut h = Host::default();
            let s = add(&mut h, "swd", swd::factory(), wire(w, None), &settings);
            finish(&mut h);
            let items = h.store(s).items().keys();
            items.filter(|i| i.kind != swd::WAIT_RUN).copied().collect()
        };
        let whole = wires(&b, P);
        let all = given(whole.clone());
        let rises = |t: &T| 2 * trn + if t.ack == 1 || orun { 44 } else { 11 };
        // Each transfer's first and last rise.
        let mut taken = vec![];
        let mut at = 8;
        for t in &sent {
            taken.push((rise(at, P), rise(at + rises(t) - 1, P)));
            at += rises(t) + 2;
        }
        let of_kind = |k| all.iter().filter(move |i| i.kind == k).count();
        assert_eq!(of_kind(swd::TRANSFER), sent.len());
        for bit in 0..b.len() {
            let cut = rise(bit, P) + 1;
            let held = taken.iter().filter(|(_, last)| *last < cut).count();
            let from = taken.get(held).map_or(Tick::MAX, |s| s.0);
            let want: Vec<Id> = all.iter().filter(|i| i.anchor < from).copied().collect();
            let mut ends = whole.clone();
            ends.end = cut;
            let mut gap = whole.clone();
            gap.lines[0].gaps.push(Span {
                start: cut,
                end: whole.end - 1,
            });
            for (w, by) in [(ends, "end"), (gap, "gap")] {
                let what = format!("turnaround {trn}, overrun {orun}, {by} after bit {bit}");
                assert_eq!(given(w), want, "{what}");
            }
        }
    }
}

/// Nor do the bits of a selection cut part-way begin a transfer.
#[test]
fn a_selection_cut_anywhere_gives_no_transfer() {
    let lsb_first = |of: u128, n: usize| (0..n).map(move |k| of >> k & 1 != 0);
    let ones = || [true; 60].into_iter();
    // A selection from JTAG, the way to dormant from SWD and from JTAG, and the way out of dormant.
    let alert = 0x19BC_0EA2_E3DD_AFE9_8685_2D95_6209_F392;
    let sequences: [Vec<bool>; 4] = [
        ones().chain(lsb_first(0xE79E, 16)).chain(ones()).collect(),
        ones().chain(lsb_first(0xE3BC, 16)).collect(),
        ([true; 5].into_iter())
            .chain(lsb_first(0x33BB_BBBA, 31))
            .collect(),
        ([true; 8].into_iter())
            .chain(lsb_first(alert, 128))
            .chain([false; 4])
            .chain(lsb_first(0x1A, 8))
            .chain(ones())
            .collect(),
    ];
    for (k, b) in sequences.iter().enumerate() {
        for (trn, orun) in [(1, false), (2, false), (3, true), (4, false)] {
            let settings = [swd::turnaround(trn), swd::orundetect(orun)];
            let gives: Vec<usize> = (1..=b.len())
                .filter(|&n| !swd_of(&b[..n], &settings).is_empty())
                .collect();
            let what = format!("sequence {k}, turnaround {trn}, overrun {orun}");
            assert!(gives.is_empty(), "{what}, cut to {gives:?} bits");
        }
    }
}

/// A recording still being written shows each transfer once its last rise is in, or where the target
/// drove last, once the clock falls or SWDIO changes after it: the probe may take the line back until
/// then. So one stays hidden no longer where the clock stops.
#[test]
fn a_live_recording_shows_each_transfer_as_soon_as_the_lines_tell_it() {
    let mut r = fastrand::Rng::with_seed(2);
    for (trn, orun) in [(1, false), (2, false), (4, false), (1, true)] {
        let sent: Vec<T> = (0..12)
            .map(|k| {
                let make = [dp_read, ap_write, ap_read][r.usize(..3)];
                let ack = [1, 1, 1, 2, 4, 7][r.usize(..if orun { 5 } else { 6 })];
                let ack = if k == 0 { 1 } else { ack };
                T {
                    ack,
                    ..make(r.u8(0..4) * 4, r.u32(..))
                }
            })
            .collect();
        let mut b = vec![false; 8];
        link_bits(&mut b, &sent, trn, orun);
        b.extend([false; 8]);
        let w = wires(&b, P);
        let settings = [swd::turnaround(trn as u8), swd::orundetect(orun)];
        let settled = Arc::new(AtomicI64::new(0));
        let live = Live {
            of: w.clone(),
            settled: settled.clone(),
        };
        let mut h = Host::default();
        let s = add(&mut h, "swd", swd::factory(), wire(live, None), &settings);
        // When each transfer is told.
        let mut told = vec![];
        let mut at = 8;
        for t in &sent {
            let carries = t.ack == 1 || orun;
            at += 2 * trn + if carries { 44 } else { 11 };
            let last = rise(at - 1, P);
            // The wires change SWDIO as the clock falls, not before.
            told.push(if carries && !t.read {
                last
            } else {
                last + P / 2
            });
            at += 2;
        }
        for tick in 1..w.end {
            settle(&mut h, s, &settled, tick);
            let shown = of(&h, s, swd::TRANSFER).len();
            // What happens at a tick is in once the recording is settled past it.
            let want = told.iter().filter(|&&t| t < tick).count();
            assert_eq!(shown, want, "turnaround {trn}, overrun {orun}, at {tick}");
        }
    }
}

/// Nor does a recording that has got part-way through a selection show a transfer in it.
#[test]
fn a_selection_still_being_recorded_shows_no_transfer() {
    let b = [selection(), bits(&session()).0].concat();
    let w = wires(&b, P);
    let settled = Arc::new(AtomicI64::new(0));
    let live = Live {
        of: w.clone(),
        settled: settled.clone(),
    };
    let (mut h, end) = (Host::default(), rise(selection().len(), P));
    let s = add(&mut h, "swd", swd::factory(), wire(live, None), &[]);
    for tick in 1..end {
        settle(&mut h, s, &settled, tick);
        assert!(h.store(s).items().is_empty(), "at {tick}");
    }
    settled.store(Tick::MAX, Ordering::Relaxed);
    finish(&mut h);
    assert_eq!(of(&h, s, swd::TRANSFER).len(), session().len());
}

/// A capture that starts inside a transfer: the rest of its bits seldom read as another. The bound is
/// loose: 40% of these starts gave a false one where the first that reads as a request was taken for
/// one, and 6% do now.
#[test]
fn a_capture_that_starts_inside_a_transfer_seldom_shows_a_false_one() {
    let mut r = fastrand::Rng::with_seed(3);
    let (mut starts, mut falsely, mut missed) = (0, 0, 0);
    for _ in 0..20 {
        let sent: Vec<T> = (0..8)
            .map(|_| {
                let make = [dp_read, ap_write, ap_read][r.usize(..3)];
                let data =
                    [r.u32(..), r.u32(..256), 0x2000_0000 | r.u32(..0x4000), 0][r.usize(..4)];
                let ack = if r.u8(..10) == 0 { 2 } else { 1 };
                T {
                    ack,
                    ..make(r.u8(0..4) * 4, data)
                }
            })
            .collect();
        let (b, at) = bits(&sent);
        for from in at[0] + 1..at[3] {
            let got: Vec<Tick> = (swd_of(&b[from..], &[]).iter())
                .map(|t| t.id.anchor)
                .collect();
            let real: Vec<Tick> = (at.iter().filter(|&&a| a >= from))
                .map(|a| rise(a - from, P))
                .collect();
            starts += 1;
            falsely += usize::from(got.iter().any(|a| !real.contains(a)));
            missed += usize::from(real.iter().any(|a| !got.contains(a)));
        }
    }
    let share = |n: usize| n * 100 / starts;
    assert!(share(falsely) < 9, "{falsely} of {starts}");
    assert!(share(missed) < 5, "{missed} of {starts}");
}

/// A capture that starts between transfers loses none: not one with an error, and not where too few
/// follow it to tell.
#[test]
fn a_capture_that_starts_between_transfers_shows_its_first_even_with_an_error() {
    let read = dp_read(0x0, DPIDR);
    let (fault, garbled) = (T { ack: 4, ..read }, T { ack: 3, ..read });
    for idle in [0, 1, 3, 8, 20] {
        for after in 0..4 {
            for (first, wrong) in [
                (read, false),
                (read, true),
                (fault, false),
                (garbled, false),
            ] {
                let mut b = vec![false; idle];
                link_bits(&mut b, &[first], 1, false);
                if wrong {
                    // Its parity bit, before the turnaround and two idle bits.
                    let k = b.len() - 4;
                    b[k] ^= true;
                }
                link_bits(&mut b, &vec![ap_read(0xC, 0x1234_5678); after], 1, false);
                b.extend([false; 8]);
                let got = swd_of(&b, &[]);
                let what = format!("{idle} idle, {after} after, {first:?}, parity wrong: {wrong}");
                assert_eq!(got.len(), 1 + after, "{what}");
                assert_eq!(got[0].id.anchor, rise(idle, P), "{what}");
            }
        }
    }
}

/// A line reset that a gap follows at once still sets the turnaround back.
#[test]
fn a_line_reset_that_ends_at_a_gap_sets_the_turnaround_back() {
    let read = [dp_read(0x0, DPIDR)];
    for (ones, trn) in [(49, 2), (50, 1), (55, 1), (62, 1)] {
        let mut b = vec![false; 8];
        link_bits(&mut b, &read, 2, false);
        b.extend(vec![true; ones]);
        let gap = b.len();
        b.extend([false; 12]);
        link_bits(&mut b, &read, trn, false);
        b.extend([false; 8]);
        let mut w = wires(&b, P);
        w.lines[0].gaps.push(Span {
            start: rise(gap - 1, P) + 1,
            end: rise(gap, P) + P / 2 + 1,
        });
        let mut h = Host::default();
        let turn = [swd::turnaround(2)];
        let s = add(&mut h, "swd", swd::factory(), wire(w, None), &turn);
        finish(&mut h);
        let whole: Vec<Item> = (of(&h, s, swd::TRANSFER).into_iter())
            .filter(|t| word(t, swd::DATA) == Some(DPIDR.into()))
            .collect();
        assert_eq!(turnarounds(&whole), [2, trn as Tick], "{ones} ones");
    }
}

/// With CTRL/STAT.ORUNDETECT written under bank 0, or set at the start, a WAIT or FAULT keeps an
/// OK transfer's timing: a read's data cycles undriven, a write's data the target ignores.
#[test]
fn with_orundetect_a_wait_or_fault_carries_a_data_phase() {
    let wait = T {
        ack: 2,
        ..ap_read(0xC, 0)
    };
    let fault = T {
        ack: 4,
        ..ap_write(0x4, 0x1234)
    };
    let after = [wait, fault, dp_read(0x4, 0xF000_0001)];
    let mut b = vec![false; 8];
    link_bits(&mut b, &[dp_write(0x8, 0), dp_write(0x4, 1)], 1, false);
    link_bits(&mut b, &after, 1, true);
    b.extend([false; 8]);
    let ts = swd_of(&b, &[]);
    assert_eq!(ts.len(), 5);
    let undriven = Some(Value::Unknown {
        reason: swd::UNDRIVEN,
        needs: None,
    });
    assert_eq!(value(&ts[2], swd::DATA), undriven);
    // The read's second turnaround follows its 33 undriven cycles.
    let span = |t: &Item, f| t.field(f).and_then(|f| f.span).unwrap();
    assert_eq!(span(&ts[2], swd::TRN2).start, span(&ts[2], swd::DATA).end);
    assert_eq!(
        span(&ts[2], swd::DATA).end - span(&ts[2], swd::DATA).start,
        33 * P
    );
    assert_eq!(word(&ts[3], swd::DATA), Some(0x1234));
    assert_eq!(word(&ts[4], swd::DATA), Some(0xF000_0001));
    // Set at the start instead, without the writes.
    let mut b = vec![false; 8];
    link_bits(&mut b, &after, 1, true);
    b.extend([false; 8]);
    let ts = swd_of(&b, &[swd::orundetect(true)]);
    assert_eq!(ts.len(), 3);
    assert_eq!(value(&ts[0], swd::DATA), undriven);
    assert_eq!(word(&ts[2], swd::DATA), Some(0xF000_0001));
}

/// Restores a run of `b` after every step, or every few, with a few edges to a step: at every phase
/// of a transfer. Each ends as an unbroken run does. Gives the states of the finest, by decoder.
fn restored_anywhere(b: &[bool]) -> Vec<Vec<Vec<u8>>> {
    let want = decoded(wires(b, P));
    let states = [(1, 1), (5, 1), (5, 3), (200, 1)].map(|(most, every)| {
        let (mut h, a) = host(wires(b, P), most, None);
        let states = run_restored(&mut h, a[0], every);
        let same = all_items(&h, &a) == want;
        assert!(same, "{most} ticks a read, every {every}");
        states
    });
    let [finest, ..] = states;
    finest
}

/// Each decoder's restorer, as `refuses_broken_states` asks of it, on the states it wrote.
fn broken_states_are_refused(ts: &[T], states: &[Vec<Vec<u8>>]) {
    let (h, a) = host(wires(&bits(ts).0, P), 1, None);
    let restorers = [swd::factory(), adiv5::adi_factory(), adiv5::mem_factory()];
    for ((restorer, a), written) in restorers.iter().zip(a).zip(states) {
        refuses_broken_states(restorer, h.settings(a), written);
    }
}

#[test]
fn a_state_restored_at_any_step_decodes_the_rest_as_an_unbroken_run_does() {
    let ts = session();
    let states = restored_anywhere(&bits(&ts).0);
    assert!(states[0].len() > 40 * ts.len(), "{}", states[0].len());
    broken_states_are_refused(&ts, &states);
}

/// A line reset and a selection are told by bits the state doesn't hold as such, so each is restored
/// part-way too.
#[test]
fn a_state_restored_inside_a_line_reset_or_a_selection_still_tells_it() {
    let read = [dp_read(0x0, DPIDR)];
    let mut b = selection();
    // Bank 1, then DLCR: two cycles, until the reset.
    let two = [dp_write(0x8, 1), dp_write(0x4, 1 << 8)];
    link_bits(&mut b, &two, 1, false);
    link_bits(&mut b, &read, 2, false);
    b.extend([true; 60]);
    b.extend([false; 2]);
    link_bits(&mut b, &read, 1, false);
    b.extend([false; 8]);
    assert_eq!(turnarounds(&swd_of(&b, &[])), [1, 1, 2, 1]);
    restored_anywhere(&b);
}

// WAIT runs: each run of WAITs to one request is an item, from its first WAIT'd transfer's anchor
// to the retry's, found here by the names a citation and a label use.

fn wait_to(t: T) -> T {
    T { ack: 2, ..t }
}

fn kind(name: &str) -> KindId {
    (swd::schema().kind_id(name)).unwrap_or_else(|| panic!("SWD has no kind {name}"))
}

/// Field `field` of kind `kind`, by their names.
fn field_of(kind: &str, field: &str) -> FieldId {
    let schema = swd::schema();
    let k = schema.kind(self::kind(kind)).unwrap();
    let f = (k.fields.iter()).position(|f| f.name == field);
    FieldId(f.unwrap_or_else(|| panic!("{kind} has no field {field}")) as u16)
}

/// Link `link` of kind `kind`, by their names.
fn link_of(kind: &str, link: &str) -> escapement_tickwave_decode::LinkId {
    let schema = swd::schema();
    let k = schema.kind(self::kind(kind)).unwrap();
    let l = (k.links.iter()).position(|l| l.role == link);
    escapement_tickwave_decode::LinkId(
        l.unwrap_or_else(|| panic!("{kind} has no link {link}")) as u16
    )
}

/// The cause or reason whose sentence holds `words`.
fn named_in(list: &[escapement_tickwave_decode::Name], words: &str) -> u16 {
    let at = list.iter().position(|c| c.contains(words));
    at.unwrap_or_else(|| panic!("none says {words:?}")) as u16
}

/// SWD's items of every kind from `w`, read from `local`.
fn swd_items(w: Wires, local: Option<Tick>) -> Vec<Item> {
    let (mut h, [s, ..]) = host(w, 100, local);
    finish(&mut h);
    fits_its_rows(&h, s);
    let mut items: Vec<Item> = h.store(s).items().values().cloned().collect();
    items.sort_by_key(|i| (i.start, i.id));
    items
}

fn kind_of<'a>(items: &'a [Item], name: &str) -> Vec<&'a Item> {
    let k = kind(name);
    items.iter().filter(|i| i.id.kind == k).collect()
}

fn link_to(i: &Item, link: escapement_tickwave_decode::LinkId) -> Option<Ref> {
    i.links.iter().find(|(l, _)| *l == link).map(|(_, r)| *r)
}

/// A run's fields: how many WAITs, how long, and what came of it, as its label writes each.
fn run_fields(r: &Item) -> [Option<String>; 3] {
    let schema = swd::schema();
    ["waits", "lasted", "then"].map(|f| {
        let f = field_of("wait-run", f);
        r.field(f)
            .map(|x| schema.value_text(r.id.kind, f, &x.value))
    })
}

fn text(s: &str) -> Option<String> {
    Some(s.to_owned())
}

#[test]
fn a_run_of_waits_is_one_item_from_its_first_request_to_its_retry() {
    let w = wait_to(ap_read(0xC, 0));
    let ts = [
        dp_read(0x0, DPIDR),
        w,
        w,
        ap_read(0xC, IDR),
        dp_read(0xC, 0),
    ];
    let (b, starts) = bits(&ts);
    let items = swd_items(wires(&b, P), None);
    let transfers = kind_of(&items, "transfer");
    let runs = kind_of(&items, "wait-run");
    assert_eq!(runs.len(), 1, "one run");
    let r = runs[0];
    let (first, retry) = (rise(starts[1], P), rise(starts[3], P));
    assert_eq!((r.id.anchor, r.start, r.end), (first, first, Some(retry)));
    assert_eq!(r.status, Some(Status::Complete));
    let lasted = format!("{} ns", retry - first);
    assert_eq!(lasted, "300 ns", "two WAITs of 15 bits, 10 ns each");
    assert_eq!(run_fields(r), [text("2"), Some(lasted.clone()), text("OK")]);
    assert_eq!(
        swd::schema().heading(r),
        format!("Read AP 0x0C: 2 WAIT in {lasted}, then OK")
    );
    assert_eq!(
        r.links,
        [
            (link_of("wait-run", "first"), Ref::Own(transfers[1].id)),
            (link_of("wait-run", "retry"), Ref::Own(transfers[3].id)),
        ]
    );
    // Each WAIT, and each WAIT'd transfer, links to its run; the retries as before.
    let (in_run, of_transfer) = (link_of("wait", "run"), link_of("transfer", "run"));
    let waits = kind_of(&items, "wait");
    assert_eq!(waits.len(), 2);
    for x in &waits {
        assert_eq!(x.links, [(in_run, Ref::Own(r.id))], "{:?}", x.id);
    }
    assert_eq!(transfers[1].links, [(of_transfer, Ref::Own(r.id))]);
    assert_eq!(
        transfers[2].links,
        [
            (swd::RETRY_OF, Ref::Own(transfers[1].id)),
            (of_transfer, Ref::Own(r.id))
        ]
    );
    assert_eq!(
        transfers[3].links,
        [(swd::RETRY_OF, Ref::Own(transfers[2].id))]
    );
    assert!(transfers[0].links.is_empty() && transfers[4].links.is_empty());
}

/// A run ends at its retry's first rise, taking that retry's acknowledge, or where the next
/// transfer is another request, at its last WAIT'd transfer's end, not retried.
#[test]
fn a_run_ends_as_its_retry_does_or_not_retried() {
    let read = ap_read(0xC, 0);
    let write = ap_write(0x4, 0);
    // Each case: the transfers after a DPIDR read, and each run's label (its time left out) and
    // whether a retry ended it.
    type Runs = Vec<(&'static str, bool)>;
    let cases: [(Vec<T>, Runs); 4] = [
        (
            vec![wait_to(write), T { ack: 4, ..write }],
            vec![("Write AP 0x04: 1 WAIT in {}, then FAULT", true)],
        ),
        (
            vec![wait_to(read), T { ack: 7, ..read }],
            vec![("Read AP 0x0C: 1 WAIT in {}, then no response", true)],
        ),
        (
            vec![wait_to(read), dp_read(0x0, DPIDR)],
            vec![("Read AP 0x0C: 1 WAIT in {}, then not retried", false)],
        ),
        (
            vec![wait_to(read), wait_to(dp_read(0xC, 0)), dp_read(0xC, 0)],
            vec![
                ("Read AP 0x0C: 1 WAIT in {}, then not retried", false),
                ("Read DP 0x0C: 1 WAIT in {}, then OK", true),
            ],
        ),
    ];
    for (then, want) in cases {
        let mut ts = vec![dp_read(0x0, DPIDR)];
        ts.extend(then);
        let (b, starts) = bits(&ts);
        let items = swd_items(wires(&b, P), None);
        let transfers = kind_of(&items, "transfer");
        let runs = kind_of(&items, "wait-run");
        assert_eq!(runs.len(), want.len(), "{want:?}");
        for (k, (r, &(label, retried))) in runs.iter().zip(&want).enumerate() {
            let t = k + 1;
            assert_eq!(r.start, rise(starts[t], P), "{label}");
            let end = if retried {
                rise(starts[t + 1], P)
            } else {
                transfers[t].end.unwrap()
            };
            assert_eq!(r.end, Some(end), "{label}");
            let label = label.replace("{}", &format!("{} ns", end - r.start));
            assert_eq!(swd::schema().heading(r), label);
            let retry = link_to(r, link_of("wait-run", "retry"));
            let next = Ref::Own(transfers[t + 1].id);
            assert_eq!(retry, retried.then_some(next), "{label}");
            let linked = link_to(transfers[t + 1], swd::RETRY_OF);
            assert_eq!(linked.is_some(), retried, "{label}");
        }
    }
}

#[test]
fn a_run_the_recording_ends_in_is_cut_short() {
    let w = wait_to(ap_read(0xC, 0));
    let (b, starts) = bits(&[dp_read(0x0, DPIDR), w, w]);
    let items = swd_items(wires(&b, P), None);
    let transfers = kind_of(&items, "transfer");
    let runs = kind_of(&items, "wait-run");
    assert_eq!(runs.len(), 1);
    let r = runs[0];
    assert_eq!(r.cut, Some(escapement_tickwave_decode::CutBy::RecordingEnd));
    let cause = named_in(&swd::schema().causes, "recording ends");
    assert_eq!(
        r.status,
        Some(Status::Incomplete(escapement_tickwave_decode::Cause(cause)))
    );
    assert_eq!((r.start, r.end), (rise(starts[1], P), transfers[2].end));
    assert_eq!(
        run_fields(r),
        [text("2"), None, None],
        "how long, or how it ended, unknown"
    );
    assert_eq!(swd::schema().heading(r), "Read AP 0x0C: 2 WAIT");
}

/// A gap ends a run, cut short: the transfer after it isn't linked as its retry, since the gap may
/// hold others.
#[test]
fn a_gap_ends_a_run_and_no_retry_is_linked_across_it() {
    let w = wait_to(ap_read(0xC, 0));
    let (mut b, starts) = bits(&[dp_read(0x0, DPIDR), w]);
    let resume = b.len();
    b.extend(bits(&[ap_read(0xC, IDR)]).0);
    let gap = Span {
        start: rise(resume - 4, P),
        end: rise(resume + 4, P),
    };
    let mut wire = wires(&b, P);
    wire.lines[1].gaps.push(gap);
    let items = swd_items(wire, None);
    let transfers: Vec<&Item> = items
        .iter()
        .filter(|i| i.id.kind == swd::TRANSFER)
        .collect();
    assert_eq!(transfers.len(), 3);
    assert_eq!(
        link_to(transfers[2], swd::RETRY_OF),
        None,
        "a transfer after a gap is linked as the retry of a WAIT before it"
    );
    let runs = kind_of(&items, "wait-run");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].cut, Some(escapement_tickwave_decode::CutBy::Gap));
    let cause = named_in(&swd::schema().causes, "gap");
    assert_eq!(
        runs[0].status,
        Some(Status::Incomplete(escapement_tickwave_decode::Cause(cause)))
    );
    assert_eq!(
        (runs[0].start, runs[0].end),
        (rise(starts[1], P), transfers[1].end)
    );
    assert_eq!(run_fields(runs[0]), [text("1"), None, None]);
}

/// A run whose first WAIT is the first transfer since the decoder's start, or since a gap, may have
/// begun before it: how many WAITs it holds and how long it lasted are unknown, and why.
#[test]
fn a_run_whose_first_wait_is_the_first_transfer_seen_may_have_begun_unseen() {
    let w = wait_to(ap_read(0xC, 0));
    let unseen = |r: &Item| {
        let schema = swd::schema();
        let why = named_in(&schema.reasons, "may have begun");
        let unknown = Some(Value::Unknown {
            reason: escapement_tickwave_decode::Reason(why),
            needs: None,
        });
        let then = schema.value_text(
            r.id.kind,
            field_of("wait-run", "then"),
            &value(r, field_of("wait-run", "then")).unwrap(),
        );
        (value(r, field_of("wait-run", "waits")) == unknown)
            && (value(r, field_of("wait-run", "lasted")) == unknown)
            && then == "OK"
    };
    // From the recording's start.
    let (b, _) = bits(&[w, w, ap_read(0xC, IDR)]);
    let runs: Vec<Item> = (kind_of(&swd_items(wires(&b, P), None), "wait-run").into_iter())
        .cloned()
        .collect();
    assert!(runs.len() == 1 && unseen(&runs[0]), "{runs:?}");
    // From a start inside the recording, as a window ahead of the pass reads it.
    let ts = [dp_read(0x0, DPIDR), w, w, ap_read(0xC, IDR)];
    let (b, starts) = bits(&ts);
    let local = rise(starts[2], P) - P;
    let runs: Vec<Item> = (kind_of(&swd_items(wires(&b, P), Some(local)), "wait-run").into_iter())
        .cloned()
        .collect();
    assert!(runs.len() == 1 && unseen(&runs[0]), "{runs:?}");
    assert_eq!(runs[0].start, rise(starts[2], P), "the first WAIT it saw");
    // After a gap.
    let (mut b, _) = bits(&[dp_read(0x0, DPIDR)]);
    let resume = b.len();
    b.extend(bits(&[w, ap_read(0xC, IDR)]).0);
    let mut wire = wires(&b, P);
    wire.lines[1].gaps.push(Span {
        start: rise(resume - 4, P),
        end: rise(resume + 4, P),
    });
    let runs: Vec<Item> = (kind_of(&swd_items(wire, None), "wait-run").into_iter())
        .cloned()
        .collect();
    assert!(runs.len() == 1 && unseen(&runs[0]), "{runs:?}");
}

/// Runs retried, failed, not retried and cut short by the recording's end.
fn runs() -> Vec<T> {
    let (read, write) = (ap_read(0xC, 0), ap_write(0x4, 0x2000_0000));
    vec![
        dp_read(0x0, DPIDR),
        wait_to(read),
        wait_to(read),
        wait_to(read),
        ap_read(0xC, IDR),
        wait_to(write),
        T { ack: 4, ..write },
        wait_to(read),
        dp_read(0x0, DPIDR),
        wait_to(read),
        wait_to(read),
    ]
}

#[test]
fn a_state_restored_inside_a_run_decodes_the_rest_as_an_unbroken_run_does() {
    let ts = runs();
    let states = restored_anywhere(&bits(&ts).0);
    broken_states_are_refused(&ts, &states);
}

/// A run's length reads in the unit its size takes, its digits exact.
#[test]
fn a_runs_length_reads_in_the_unit_its_size_takes() {
    let w = wait_to(ap_read(0xC, 0));
    // Each WAIT is 15 bits: a period, how many WAITs, and the label's middle.
    for (period, waits, want) in [
        (10, 1, "1 WAIT in 150 ns"),
        (100, 1, "1 WAIT in 1.5 µs"),
        (1000, 70, "70 WAIT in 1.05 ms"),
    ] {
        let mut ts = vec![dp_read(0x0, DPIDR)];
        ts.extend(vec![w; waits]);
        ts.push(ap_read(0xC, IDR));
        let (b, _) = bits(&ts);
        let items = swd_items(wires(&b, period), None);
        let runs = kind_of(&items, "wait-run");
        assert_eq!(runs.len(), 1);
        let want = format!("Read AP 0x0C: {want}, then OK");
        assert_eq!(swd::schema().heading(runs[0]), want);
    }
}

/// An unseen run's heading keeps its request, and how it ended where it did, though its count
/// and length are unknown.
#[test]
fn an_unseen_runs_heading_keeps_its_request_and_how_it_ended() {
    let w = wait_to(ap_read(0xC, 0));
    for (ts, want) in [
        (
            vec![w, w, ap_read(0xC, IDR)],
            "Read AP 0x0C: WAIT run, then OK",
        ),
        (vec![w, w], "Read AP 0x0C: WAIT run"),
    ] {
        let (b, _) = bits(&ts);
        let items = swd_items(wires(&b, P), None);
        let runs = kind_of(&items, "wait-run");
        assert_eq!(runs.len(), 1);
        assert_eq!(swd::schema().heading(runs[0]), want);
    }
}

/// A known run's box draws, at each width, the label its count's labels give: the labels that
/// keep an unseen run's request and outcome come after those, so a known run whose count label
/// doesn't fit doesn't reach them either. Widths in characters stand in for a view's.
#[test]
fn a_known_runs_label_at_each_width_is_one_its_count_gives() {
    use escapement_tickwave_decode::{Label, LabelPiece};
    let w = wait_to(ap_read(0xC, 0));
    let (b, _) = bits(&[dp_read(0x0, DPIDR), w, w, ap_read(0xC, IDR)]);
    let items = swd_items(wires(&b, P), None);
    let mut run = kind_of(&items, "wait-run")[0].clone();
    let schema = swd::schema();
    let waits = field_of("wait-run", "waits");
    // A known run's labels: those naming its count, and the bare fallback.
    let counted = |l: &Label| {
        l.0.contains(&LabelPiece::Field(waits))
            || (l.0.iter()).all(|p| matches!(p, LabelPiece::Text(_)))
    };
    for count in [2, 999, 999_999, 999_999_999] {
        let f = run.fields.iter_mut().find(|f| f.field == waits).unwrap();
        f.value = Value::Word {
            value: count,
            bits: 64,
        };
        let texts = |keep: &dyn Fn(&Label) -> bool| -> Vec<String> {
            (schema.labels(run.id.kind).iter())
                .filter(|l| l.applies(&run) && keep(l))
                .map(|l| schema.label_text(l, &run))
                .collect()
        };
        let (all, known) = (texts(&|_| true), texts(&counted));
        assert!(all.len() > known.len(), "{all:?}");
        for width in 0..=80 {
            let fit = |t: &[String]| t.iter().find(|x| x.chars().count() <= width).cloned();
            assert_eq!(fit(&all), fit(&known), "{count} WAIT at {width} characters");
        }
    }
}

#[test]
fn a_posted_read_holds_the_provisional_memory_frontier_until_its_data_arrives() {
    let (mut b, starts) = bits(&[
        dp_write(8, 0),
        ap_write(0, 0x2300_0012),
        ap_write(4, 0x2000_0000),
        ap_read(12, 0),
        dp_read(12, 0x1234),
    ]);
    b.splice(starts[4]..starts[4], std::iter::repeat_n(false, 200));
    let (mut h, [s, a, m]) = host(wires(&b, P), 50, None);
    let end = rise(starts[3] + 8, P);
    let d = h.derive(s, Span { start: 1, end }).unwrap();
    assert!(d.provisional);
    let mut pending = false;
    while !h.window_settled(d.window) {
        assert!(h.step().unwrap());
        let adi = h.window_run(d.window, a).unwrap();
        if let Some(read) = adi
            .store()
            .items()
            .values()
            .find(|i| i.id.kind == adiv5::AP_READ && i.end.is_none())
        {
            let mem = h.window_run(d.window, m).unwrap();
            assert!(mem.start_frontier() <= read.start);
            pending |= adi.start_frontier() >= end;
        }
    }
    assert!(pending);
    let mem = h.window_run(d.window, m).unwrap();
    assert!(
        mem.store()
            .items()
            .values()
            .any(|i| i.id.kind == adiv5::MEM_READ && i.end.is_some_and(|t| t > end))
    );
}
