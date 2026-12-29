//! JTAG on synthetic wires, with JTAG-DP, ADIv5 and MEM-AP stacked on it.

mod common;

use common::jtag_wire::bits;
use common::jtag_wire::*;
use common::*;
use escapement_tickwave_decode::{
    AnalysisId, Bound, Cut, Definition, Edge, EdgeDecoder, Element, Factory, Host, InputSpec, Item,
    KindId, Out, Refusal, Setting, Source, Span, Status, Tick, Val, Value, name,
};
use escapement_tickwave_decoders::jtag::{self, TdoEdge};
use escapement_tickwave_decoders::{adiv5, jtagdp, swd, tap};

fn byte_bits(bytes: &[u8]) -> Vec<bool> {
    (bytes.iter())
        .flat_map(|b| (0..8).map(move |k| b >> k & 1 == 1))
        .collect()
}

/// What a synthetic session holds.
struct Info {
    payload_tdi: Vec<u8>,
    payload_tdo: Vec<u8>,
    gap: Span,
    /// The clock that starts the long scan's payload.
    long_from: usize,
}

/// The sizes a session is built with: the long scan's bytes, the gap-cut scan's bits and where the
/// gap cuts it, the bits before the end cuts the last scan, and the idle stretches between scans.
#[derive(Clone, Copy)]
struct Sizes {
    long_bytes: usize,
    cut_bits: usize,
    gap_after: usize,
    last_bits: usize,
    idle: Tick,
}

/// The full-size session: a 16,384-bit DR scan paused halfway, a gap after 1,500 bits of a
/// 4,096-bit scan, and the end of the recording 3,000 bits into the last.
const FULL: Sizes = Sizes {
    long_bytes: 2048,
    cut_bits: 4096,
    gap_after: 1500,
    last_bits: 3000,
    idle: 20_000,
};
/// The same session, small enough to read a tick at a time.
const SMALL: Sizes = Sizes {
    long_bytes: 40,
    cut_bits: 512,
    gap_after: 150,
    last_bits: 300,
    idle: 2_000,
};

fn long_text(n: usize) -> Vec<u8> {
    let mut s = String::new();
    let mut line = 0;
    while s.len() < n {
        s.push_str(&format!(
            "{line:04} tickwave: a long DR scan, read in chunks.\n"
        ));
        line += 1;
    }
    s.into_bytes()[..n].to_vec()
}

/// At 10 MHz with 1 ns ticks: mid-session, then a reset, IDCODE through IR and DR, a long DR scan
/// paused halfway, a DR scan a gap cuts, a reset, and a DR scan the end of the recording cuts.
fn session(z: Sizes) -> (Session, Info) {
    let mut s = Session::new(5_000, 100);
    // Mid-session: the TAP state is not known yet.
    s.tms(&[0, 0, 1, 0, 1, 1, 0, 0, 0, 1, 0]);
    s.tms(&[1, 1, 1, 1, 1, 0, 0, 0]);
    s.tms(&[1, 1, 0, 0]);
    s.shift(&bits(0b1110, 4), &bits(0b0001, 4), None, None);
    s.tms(&[1, 0, 1, 0, 0]);
    s.shift(&bits(0, 32), &bits(IDCODE.into(), 32), None, None);
    s.tms(&[1, 0, 0, 0]);
    s.t += z.idle;
    let payload_tdi = long_text(z.long_bytes);
    let payload_tdo: Vec<u8> = (0..z.long_bytes as u32)
        .map(|i| (i * 37 + 11) as u8)
        .collect();
    s.tms(&[1, 1, 0, 0]);
    s.shift(&bits(0b1010, 4), &bits(0b0001, 4), None, None);
    s.tms(&[1, 0, 1, 0, 0]);
    let long_from = s.clocks.len();
    let half = z.long_bytes * 4 - 1;
    s.shift(
        &byte_bits(&payload_tdi),
        &byte_bits(&payload_tdo),
        Some(half),
        None,
    );
    s.tms(&[1, 0, 0, 0]);
    s.t += z.idle;
    s.tms(&[1, 0, 0]);
    let g0 = s.t + z.gap_after as Tick * s.period + 30;
    let gap = Span {
        start: g0,
        end: g0 + z.idle,
    };
    s.gaps.push(gap);
    let zeros = vec![false; z.cut_bits];
    s.shift(&zeros, &vec![true; z.cut_bits], None, None);
    s.tms(&[1, 0, 0, 0]);
    s.t += z.idle;
    s.tms(&[1, 1, 1, 1, 1, 0]);
    s.tms(&[1, 1, 0, 0]);
    s.shift(&bits(0b1010, 4), &bits(0b0001, 4), None, None);
    s.tms(&[1, 0, 1, 0, 0]);
    let last = byte_bits(&payload_tdo);
    s.shift(&last, &last, None, Some(z.last_bits));
    s.end = s.t + 20;
    (
        s,
        Info {
            payload_tdi,
            payload_tdo,
            gap,
            long_from,
        },
    )
}

/// JTAG on `source` from `local`, not run yet.
fn jtag_on(
    source: impl Source + 'static,
    local: Option<Tick>,
    settings: &[(&str, Setting)],
) -> (Host, AnalysisId) {
    let mut h = Host::default();
    let (factory, input) = (jtag::factory(), wire(source, local));
    let j = add(&mut h, "jtag", factory, input, settings);
    (h, j)
}

fn finish(h: &mut Host, a: AnalysisId) {
    h.run_until(|_| false).unwrap();
    assert!(h.finished(a).is_some());
    assert_eq!((h.stopped(a), h.left_open(a).1), (None, 0));
    fits_its_rows(h, a);
}

/// JTAG's items on `w`, with `settings`.
fn decoded(w: impl Source + 'static, settings: &[(&str, Setting)]) -> (Host, AnalysisId) {
    let (mut h, j) = jtag_on(w, None, settings);
    finish(&mut h, j);
    (h, j)
}

fn of(h: &Host, a: AnalysisId, kinds: &[KindId]) -> Vec<Item> {
    let mut items: Vec<Item> = (h.store(a).items().values())
        .filter(|i| kinds.contains(&i.id.kind))
        .cloned()
        .collect();
    items.sort_by_key(|i| i.start);
    items
}

fn value(i: &Item, f: escapement_tickwave_decode::FieldId) -> Option<Value> {
    i.field(f).map(|f| f.value.clone())
}

fn bytes_of(els: &[Element]) -> Vec<u8> {
    els.chunks(8)
        .map(|c| (c.iter().enumerate()).fold(0, |b, (k, e)| b | e.value << k))
        .collect()
}

fn word32(n: u64) -> Option<Value> {
    Some(Value::Word { value: n, bits: 32 })
}

const SCANS: [KindId; 2] = [jtag::IR_SCAN, jtag::DR_SCAN];

#[test]
fn five_tms_highs_reach_reset_from_anywhere() {
    let mut set = 0xFFFF;
    for _ in 0..5 {
        set = tap::step(set, true);
    }
    assert_eq!(set, 1, "Test-Logic-Reset alone");
    assert_ne!(tap::step(0xFFFF, false).count_ones(), 1);
}

#[test]
fn the_session_decodes_its_scans_states_and_paths() {
    let (s, info) = session(FULL);
    let (h, j) = decoded(s.wires(), &[]);
    assert_eq!(h.finished(j), Some(s.end));
    let scans = of(&h, j, &SCANS);
    use escapement_tickwave_decode::CutBy::*;
    assert_eq!(
        scans.iter().map(|i| i.cut).collect::<Vec<_>>(),
        [None, None, None, None, Some(Gap), None, Some(RecordingEnd)]
    );
    let got: Vec<_> = (scans.iter())
        .map(|i| (i.id.kind, value(i, jtag::LENGTH), i.status))
        .collect();
    let complete = Some(Status::Complete);
    assert_eq!(
        got,
        vec![
            (jtag::IR_SCAN, word32(4), complete),
            (jtag::DR_SCAN, word32(32), complete),
            (jtag::IR_SCAN, word32(4), complete),
            (jtag::DR_SCAN, word32(16_384), complete),
            (
                jtag::DR_SCAN,
                word32(1_500),
                Some(Status::Incomplete(jtag::GAP_CUT))
            ),
            (jtag::IR_SCAN, word32(4), complete),
            (
                jtag::DR_SCAN,
                word32(3_000),
                Some(Status::Incomplete(jtag::ENDS_MID_SCAN))
            ),
        ]
    );
    assert_eq!(
        value(&scans[1], jtag::TDO_VALUE),
        Some(Value::Bits {
            bytes: IDCODE.to_le_bytes().to_vec().into(),
            bits: 32
        })
    );
    assert_eq!(scans[4].end, Some(info.gap.start), "the gap cuts it");
    let long = &scans[3];
    assert_eq!(bytes_of(long.seq(jtag::TDI_BITS)), info.payload_tdi);
    assert_eq!(bytes_of(long.seq(jtag::TDO_BITS)), info.payload_tdo);
    assert_eq!(
        value(long, jtag::TDI_HEAD),
        Some(Value::Bits {
            bytes: info.payload_tdi[..16].to_vec().into(),
            bits: 128
        })
    );
    assert_eq!(value(long, jtag::TDI_VALUE), None, "too long to be a field");
    // The pause leaves a hole between bits 8191 and 8192; the cells either side are contiguous.
    let tdi = long.seq(jtag::TDI_BITS);
    assert!(tdi[8192].cell.start - tdi[8191].cell.end > 2_000);
    assert_eq!(tdi[100].cell.end, tdi[101].cell.start);
    assert_eq!(tdi[100].at, s.rise(info.long_from + 100));
    // The state is unknown at the start and again after the gap, until a reset.
    let states = of(&h, j, &[jtag::STATE]);
    let unknown: Vec<_> = (states.iter())
        .filter_map(|i| match value(i, jtag::TAP_STATE) {
            Some(Value::Unknown { reason, .. }) => Some((i.start, reason)),
            _ => None,
        })
        .collect();
    assert_eq!(
        unknown,
        vec![(0, jtag::MID_SESSION), (info.gap.end, jtag::LOST_STATE)]
    );
    // One-clock states travel as paths: no known state item lasts one clock but Shift and
    // Test-Logic-Reset.
    let one_clock: Vec<_> = (states.iter())
        .filter(|i| i.end.unwrap() - i.start <= 100)
        .filter(|i| !matches!(value(i, jtag::TAP_STATE), Some(Value::Name(0 | 4 | 11))))
        .map(|i| i.start)
        .collect();
    assert_eq!(one_clock, Vec::<Tick>::new());
    let to_shift_ir: Vec<Vec<u8>> = (of(&h, j, &[jtag::PATH]).iter())
        .filter(|i| value(i, jtag::TO) == Some(Value::Name(11)))
        .map(|i| i.seq(jtag::VIA).iter().map(|e| e.value).collect())
        .collect();
    assert!(to_shift_ir.contains(&vec![2, 9, 10]), "{to_shift_ir:?}");
    assert!(h.lost(j).contains(&info.gap));
}

/// The session decoded with TDO read at `edge`.
fn with_edge(w: Wires, edge: TdoEdge) -> (Host, AnalysisId) {
    decoded(w, &[jtag::tdo_edge(edge)])
}

/// Each IR scan's captured TDO: whether it ends in binary 01.
fn captures(h: &Host, j: AnalysisId) -> Vec<bool> {
    (of(h, j, &[jtag::IR_SCAN]).iter())
        .map(|i| matches!(value(i, jtag::TDO_VALUE), Some(Value::Bits { bytes, .. }) if bytes[0] & 3 == 1))
        .collect()
}

#[test]
fn where_both_edges_read_tdo_the_ir_captures_keep_the_fall() {
    let (s, _) = session(SMALL);
    // TDO settled through each clock, changing at each fall: both edges read it.
    let fall = with_edge(s.wires(), TdoEdge::Fall);
    let follow = with_edge(s.wires(), TdoEdge::IrCapture);
    let items = |(h, j): &(Host, AnalysisId)| all_items(h, &[*j]);
    assert_eq!(items(&follow), items(&fall));
}

/// From Run-Test/Idle, `n` IR scans each followed by an IDCODE read, and where each starts.
fn ir_and_idcode(n: usize) -> (Session, Vec<Tick>) {
    let mut s = Session::new(5_000, 100);
    s.tms(&[1, 1, 1, 1, 1, 0]);
    let mut starts = vec![];
    for _ in 0..n {
        starts.push(s.t);
        s.tms(&[1, 1, 0, 0]);
        s.shift(&bits(0b1110, 4), &bits(0b0001, 4), None, None);
        s.tms(&[1, 0, 1, 0, 0]);
        s.shift(&bits(0, 32), &bits(IDCODE.into(), 32), None, None);
        s.tms(&[1, 0, 0, 0]);
    }
    s.end = s.t + 20;
    (s, starts)
}

/// The session's wires with TDO's edges in pair `k` moved by `by(k)`.
fn tdo_moved(s: &Session, starts: &[Tick], by: impl Fn(usize) -> Tick) -> Wires {
    let mut w = s.wires();
    for e in &mut w.lines[3].edges {
        *e += by(starts.partition_point(|&t| t <= *e).saturating_sub(1));
    }
    w
}

/// Each IR scan's capture, whether it ends in 01, and each IDCODE read, whether it reads IDCODE.
fn reads(h: &Host, j: AnalysisId) -> Vec<(bool, bool)> {
    let idcode = Some(Value::Bits {
        bytes: IDCODE.to_le_bytes().to_vec().into(),
        bits: 32,
    });
    let dr = of(h, j, &[jtag::DR_SCAN]);
    (captures(h, j).into_iter().zip(dr))
        .map(|(ir, dr)| (ir, value(&dr, jtag::TDO_VALUE) == idcode))
        .collect()
}

#[test]
fn two_ir_captures_in_a_row_read_only_at_the_other_edge_move_it_there() {
    let (s, starts) = ir_and_idcode(6);
    // TDO changing just before each fall in the first three pairs, so only the rise reads it; then
    // just after each rise, as a target with a long output delay drives it, so only the fall does.
    let w = tdo_moved(&s, &starts, |k| if k < 3 { -1 } else { s.period / 2 + 1 });
    let (h, j) = with_edge(w.clone(), TdoEdge::Rise);
    assert_eq!(
        reads(&h, j),
        [[(true, true); 3], [(false, false); 3]].concat()
    );
    let (h, j) = with_edge(w.clone(), TdoEdge::Fall);
    assert_eq!(
        reads(&h, j),
        [[(false, false); 3], [(true, true); 3]].concat()
    );
    // From the fall, the second IR scan read only at the rise moves the edge there, and the second
    // read only at the fall moves it back; the first of each is read where the edge was.
    let (h, j) = with_edge(w.clone(), TdoEdge::IrCapture);
    let moved = [(false, false), (true, true), (true, true)];
    assert_eq!(reads(&h, j), [moved; 2].concat());
    // And so does a binding that leaves the edge to its default.
    let (d, dj) = decoded(w, &[]);
    assert_eq!(reads(&d, dj), [moved; 2].concat());
    // Each bit is placed at the edge it was read at, a moving scan's own bits too.
    let ir = of(&h, j, &[jtag::IR_SCAN]);
    let at = |i: &Item| -> Vec<Tick> { i.seq(jtag::TDO_BITS).iter().map(|e| e.at).collect() };
    let shifts = |k: usize, fall: bool| -> Vec<Tick> {
        let first = (s.clocks.iter()).position(|c| c.0 >= ir[k].start).unwrap();
        (first..first + 4)
            .map(|c| s.rise(c) + if fall { s.period / 2 } else { 0 })
            .collect()
    };
    assert_eq!(at(&ir[0]), shifts(0, true));
    assert_eq!(at(&ir[1]), shifts(1, false));
    assert_eq!(at(&ir[3]), shifts(3, false));
    assert_eq!(at(&ir[4]), shifts(4, true));
}

#[test]
fn an_ir_capture_read_only_at_the_other_edge_does_not_move_it_alone_or_unshifted() {
    let (s, starts) = ir_and_idcode(6);
    let same = |w: Wires| {
        let (h, j) = with_edge(w.clone(), TdoEdge::Fall);
        let want = reads(&h, j);
        let (h, j) = with_edge(w, TdoEdge::IrCapture);
        assert_eq!(reads(&h, j), want);
        want
    };
    // The second and fourth pairs' TDO changes just before each fall, as a TDO no TAP drives can:
    // each is read only at the rise, but the pair between them is read at the fall.
    let w = tdo_moved(&s, &starts, |k| if k == 1 || k == 3 { -1 } else { 0 });
    assert_eq!(same(w)[1], (false, false));
    // The second and third IR scans read 1 then 0 at the rise and 1 then 1 at the fall, the
    // second bit's TDO pulsing high across its fall: read only at the rise, but not one place
    // later than at the fall.
    let mut w = s.wires();
    for k in [1, 2] {
        let first = (s.clocks.iter()).position(|c| c.0 >= starts[k]).unwrap() + 4;
        let fall = s.rise(first + 1) + s.period / 2;
        w.lines[3].edges.extend([fall - 10, fall + 10]);
    }
    w.lines[3].edges.sort_unstable();
    assert!(!same(w)[1].0, "its capture is read at the fall");
}

/// The session with the edge that starts clock `k` on line `port` moved to the clock's rise, and
/// the session as it would be had that line held its level through clock `k`.
fn moved_and_held(s: &Session, k: usize, port: usize) -> (Wires, Wires) {
    let mut moved = s.wires();
    let edges = &mut moved.lines[port].edges;
    let e = edges.iter().position(|&x| x == s.clocks[k].0).unwrap();
    edges[e] = s.rise(k);
    let mut held = s.clone();
    held.clocks[k].1[port - 1] = s.clocks[k - 1].1[port - 1];
    (moved, held.wires())
}

#[test]
fn a_change_at_a_rise_counts_after_it_in_either_order() {
    let (s, info) = session(SMALL);
    let k0 = info.long_from;
    // A TDI and a TDO bit of the long scan that differ from the bits before them, and the TMS
    // high that leaves the scan.
    let differs = |port: usize| {
        (k0 + 1..k0 + 300)
            .find(|&k| s.clocks[k].1[port - 1] != s.clocks[k - 1].1[port - 1])
            .unwrap()
    };
    let tms = (k0..).find(|&k| s.clocks[k].1[0]).unwrap();
    // TDO read at the rise, as TMS and TDI are.
    let at_rise = |w: Wires| {
        let (h, j) = with_edge(w, TdoEdge::Rise);
        all_items(&h, &[j])
    };
    for (port, k) in [(2, differs(2)), (3, differs(3)), (1, tms)] {
        let (mut moved, held) = moved_and_held(&s, k, port);
        let want = at_rise(held);
        assert_eq!(at_rise(moved.clone()), want, "port {port}");
        moved.reversed = true;
        assert_eq!(at_rise(moved), want, "port {port}, reversed");
    }
}

fn without_tdo(wires: Wires) -> Without {
    let ports = vec![jtag::TDO];
    Without { wires, ports }
}

#[test]
fn a_gap_is_lost_input_that_cuts_the_scan_and_the_state() {
    let (s, info) = session(SMALL);
    let (h, j) = decoded(s.wires(), &[]);
    assert_eq!(h.lost(j), &[info.gap]);
    let scans = of(&h, j, &SCANS);
    let cut = scans
        .iter()
        .find(|i| i.status == Some(Status::Incomplete(jtag::GAP_CUT)))
        .unwrap();
    assert_eq!(cut.end, Some(info.gap.start));
    assert_eq!(value(cut, jtag::LENGTH), word32(150));
    assert!(
        (of(&h, j, &[jtag::STATE, jtag::PATH]).iter())
            .all(|i| i.end.unwrap() <= info.gap.start || i.start >= info.gap.end),
        "nothing spans the gap"
    );
    let after = of(&h, j, &[jtag::STATE])
        .into_iter()
        .find(|i| i.start == info.gap.end)
        .unwrap();
    assert_eq!(
        value(&after, jtag::TAP_STATE),
        Some(Value::Unknown {
            reason: jtag::LOST_STATE,
            needs: None
        })
    );
    // Only TDO lost: without a TDO channel nothing is.
    let mut w = s.wires();
    for l in &mut w.lines[..3] {
        l.gaps.clear();
    }
    let (h, j) = decoded(without_tdo(w), &[]);
    assert_eq!(h.lost(j), &[] as &[Span]);
}

#[test]
fn without_tdo_a_scan_says_why_its_tdo_is_unknown() {
    let (s, _) = session(SMALL);
    let (h, j) = decoded(without_tdo(s.wires()), &[]);
    let scans = of(&h, j, &SCANS);
    assert_eq!(scans.len(), 7);
    for i in &scans {
        assert_eq!(
            value(i, jtag::TDO_VALUE),
            Some(Value::Unknown {
                reason: jtag::NO_TDO,
                needs: Some(jtag::NEEDS_TDO)
            })
        );
        assert!(i.seq(jtag::TDO_BITS).is_empty());
    }
    assert_eq!(
        value(&scans[1], jtag::TDI_VALUE),
        Some(Value::Bits {
            bytes: vec![0; 4].into(),
            bits: 32
        })
    );
}

#[test]
fn a_checkpoint_inside_a_long_scan_restores_to_the_same_output() {
    let (s, info) = session(FULL);
    let (whole, j) = decoded(s.wires(), &[]);
    let want = all_items(&whole, &[j]);
    let (start, end) = (s.rise(info.long_from), s.rise(info.long_from + 16_384));
    let few = Few {
        of: s.wires(),
        most: 100,
    };
    let (mut h, j) = jtag_on(few, None, &[]);
    while h.consumed(j) < start + (end - start) / 2 {
        h.step().unwrap();
    }
    let long = of(&h, j, &[jtag::DR_SCAN])
        .into_iter()
        .find(|i| i.end.is_none())
        .unwrap();
    // The open scan holds settlement at its start; new starts are already far past it.
    assert!(h.settled(j) <= long.start);
    assert!(h.start_frontier(j) >= start + (end - start) / 3);
    let cut = h.checkpoint(j).unwrap();
    h.run_until(|_| false).unwrap();
    assert!(all_items(&h, &[j]) == want, "forward");
    h.restore(&cut).unwrap();
    h.run_until(|_| false).unwrap();
    assert!(all_items(&h, &[j]) == want, "restored");
}

#[test]
fn a_local_start_does_not_know_the_state_until_a_reset() {
    let (s, info) = session(SMALL);
    let local = s.rise(info.long_from + 50);
    let (mut h, j) = jtag_on(s.wires(), Some(local), &[]);
    finish(&mut h, j);
    let states = of(&h, j, &[jtag::STATE]);
    assert_eq!(states[0].start, local);
    assert_eq!(
        value(&states[0], jtag::TAP_STATE),
        Some(Value::Unknown {
            reason: jtag::MID_SESSION,
            needs: None
        })
    );
    // The long scan began before the start; the last two scans follow a reset.
    let scans: Vec<_> = (of(&h, j, &SCANS).iter())
        .map(|i| (i.id.kind, value(i, jtag::LENGTH)))
        .collect();
    assert!(scans.iter().all(|s| s.1 != word32(320)), "{scans:?}");
    assert!(
        scans.ends_with(&[(jtag::IR_SCAN, word32(4)), (jtag::DR_SCAN, word32(300))]),
        "{scans:?}"
    );
}

#[test]
fn a_tms_cycle_of_one_clock_states_is_cut_into_bounded_paths() {
    let mut s = Session::new(1_000, 100);
    // Five highs reach Test-Logic-Reset, a low Run-Test/Idle, a high Select-DR; then Select-IR,
    // Capture-IR, Exit1-IR, Update-IR, Select-DR and round again, one clock each.
    s.tms(&[1, 1, 1, 1, 1, 0, 1]);
    for _ in 0..60 {
        s.tms(&[1, 0, 1, 1, 1]);
    }
    s.end = s.t + 20;
    let (h, j) = decoded(s.wires(), &[]);
    let paths: Vec<usize> = (of(&h, j, &[jtag::PATH]).iter())
        .map(|i| i.seq(jtag::VIA).len())
        .collect();
    assert!(paths.iter().all(|&n| n <= jtag::PATH_AT_MOST), "{paths:?}");
    assert!(paths.contains(&jtag::PATH_AT_MOST), "{paths:?}");
    assert!(paths.iter().sum::<usize>() >= 300, "{paths:?}");
    assert!(h.store(j).counts.peak_open <= 2);
    // Each begins where the last one's states end.
    let paths = of(&h, j, &[jtag::PATH]);
    for pair in paths.windows(2) {
        let last = pair[0].seq(jtag::VIA).last().unwrap().value;
        let name = Some(Value::Name(last.into()));
        assert_eq!(value(&pair[1], jtag::FROM), name);
    }
}

fn with_chain(w: Wires, chain: &[u8]) -> (Host, AnalysisId) {
    decoded(w, &[jtag::chain(chain)])
}

fn bits_value(v: u64, n: u32) -> Option<Value> {
    Some(Value::Bits {
        bytes: v.to_le_bytes()[..n.div_ceil(8) as usize].to_vec().into(),
        bits: n,
    })
}

/// A DAP's 4-bit TAP nearest TDO and a 6-bit one nearest TDI, as TI's ICEPick and its DAP: each
/// IR scan of the chain's 10 bits is cut into each TAP's instruction, and each DR scan into the
/// part of the one TAP out of BYPASS, the TAPs nearer TDO shifting their bypass bits first. A
/// scan that can't be cut says why.
#[test]
fn a_chains_scans_are_cut_into_each_taps_part_or_say_why_not() {
    let mut s = Session::new(5_000, 100);
    s.tms(&[1, 1, 1, 1, 1, 0]);
    let ir = |s: &mut Session, tdi: u64, n: usize, tdo: u64| {
        s.tms(&[1, 1, 0, 0]);
        s.shift(&bits(tdi, n), &bits(tdo, n), None, None);
        s.tms(&[1, 0]);
    };
    let dr = |s: &mut Session, tdi: u64, n: usize, tdo: u64| {
        s.tms(&[1, 0, 0]);
        s.shift(&bits(tdi, n), &bits(tdo, n), None, None);
        s.tms(&[1, 0]);
    };
    // ICEPick alone: another chain.
    ir(&mut s, 0x3F, 6, 0b000001);
    dr(&mut s, 0, 1, 0);
    // The chain: the DAP's IDCODE and ICEPick's BYPASS, both captures ending in 01.
    ir(&mut s, 0x3FE, 10, 0b00_0001 << 4 | 0b0001);
    dr(&mut s, 0, 33, u64::from(IDCODE));
    // Both out of BYPASS: the DAP's DPACC and ICEPick's ROUTER.
    ir(&mut s, 0b00_0010 << 4 | 0b1010, 10, 0b00_0001 << 4 | 0b0001);
    dr(&mut s, 0, 36, 0);
    // Both in BYPASS: nothing to cut out.
    ir(&mut s, 0x3FF, 10, 0b00_0001 << 4 | 0b0001);
    dr(&mut s, 0, 2, 0);
    // ICEPick alone out of BYPASS: the DAP's bypass bit comes out first.
    ir(&mut s, 0b00_0010 << 4 | 0b1111, 10, 0b00_0001 << 4 | 0b0001);
    dr(&mut s, 0, 33, 0x1_0020_0086 << 1);
    // Test-Logic-Reset loads IDCODE or BYPASS: no instruction is known.
    s.tms(&[1, 1, 1, 1, 1, 0]);
    dr(&mut s, 0, 33, 0);
    s.end = s.t + 20;
    let (h, j) = with_chain(s.wires(), &[4, 6]);
    let scans = of(&h, j, &SCANS);
    let split = |i: &Item| match value(i, jtag::SPLIT) {
        Some(Value::Unknown { reason, .. }) => Some(reason),
        _ => None,
    };
    assert_eq!(
        scans.iter().map(split).collect::<Vec<_>>(),
        [
            Some(jtag::SPLIT_LENGTH),
            Some(jtag::SPLIT_UNKNOWN),
            None,
            None,
            None,
            Some(jtag::SPLIT_BYPASS),
            None,
            None,
            None,
            None,
            Some(jtag::SPLIT_UNKNOWN),
        ]
    );
    let parts = of(&h, j, &[jtag::INSTRUCTION, jtag::DATA]);
    let part = |i: &Item| {
        let w = |f| match value(i, f) {
            Some(Value::Word { value, .. }) => value,
            v => panic!("{v:?}"),
        };
        (i.id.kind, w(jtag::TAP_INDEX), w(jtag::PART_LENGTH))
    };
    let (ins, data) = (jtag::INSTRUCTION, jtag::DATA);
    assert_eq!(
        parts.iter().map(part).collect::<Vec<_>>(),
        [
            (ins, 0, 4),
            (ins, 1, 6),
            (data, 0, 32),
            (ins, 0, 4),
            (ins, 1, 6),
            (ins, 0, 4),
            (ins, 1, 6),
            (ins, 0, 4),
            (ins, 1, 6),
            (data, 1, 32),
        ]
    );
    // Each part's bits, and its scan as its parent.
    let tdi = |i: &Item| value(i, jtag::PART_TDI);
    let tdo = |i: &Item| value(i, jtag::PART_TDO);
    assert_eq!(
        (tdi(&parts[0]), tdo(&parts[0])),
        (bits_value(0xE, 4), bits_value(1, 4))
    );
    assert_eq!(
        (tdi(&parts[1]), tdo(&parts[1])),
        (bits_value(0x3F, 6), bits_value(1, 6))
    );
    assert_eq!(tdo(&parts[2]), bits_value(IDCODE.into(), 32));
    assert_eq!(tdo(&parts[9]), bits_value(0x1_0020_0086 & 0xFFFF_FFFF, 32));
    assert_eq!(parts[2].parent, Some(scans[3].id));
    assert!(parts[2].start >= scans[3].start && parts[2].end <= scans[3].end);
    assert!(
        parts[9].start > scans[9].start,
        "after the DAP's bypass bit"
    );
}

/// A scan's first 128 bits are a field once it's longer, and all of it is one up to 256 bits. A part
/// is cut from the first 256, and a scan no longer than the bypass bits in it holds none.
#[test]
fn a_scans_bits_are_fields_and_parts_up_to_their_bounds() {
    let mut s = Session::new(5_000, 100);
    s.tms(&[1, 1, 1, 1, 1, 0]);
    // The DAP's DPACC, and ICEPick's BYPASS: one bit of each DR scan, its last.
    dap_ir(&mut s, 0xA);
    let lengths = [1, 2, 128, 129, 256, 257, 258];
    let tdi: Vec<bool> = (0..258).map(|k| k % 3 == 0).collect();
    let tdo: Vec<bool> = tdi.iter().map(|b| !b).collect();
    for n in lengths {
        s.tms(&[1, 0, 0]);
        s.shift(&tdi[..n], &tdo[..n], None, None);
        s.tms(&[1, 0]);
    }
    s.end = s.t + 20;
    let (h, j) = with_chain(s.wires(), &[4, 6]);
    let packed = |bits: &[bool]| {
        let byte = |c: &[bool]| (c.iter().rev()).fold(0, |v, &b| v << 1 | u8::from(b));
        Some(Value::Bits {
            bytes: bits.chunks(8).map(byte).collect::<Vec<u8>>().into(),
            bits: bits.len() as u32,
        })
    };
    let parts = of(&h, j, &[jtag::DATA]);
    for (scan, n) in of(&h, j, &[jtag::DR_SCAN]).iter().zip(lengths) {
        assert_eq!(value(scan, jtag::LENGTH), word32(n as u64));
        for (head, whole, bits) in [
            (jtag::TDI_HEAD, jtag::TDI_VALUE, &tdi),
            (jtag::TDO_HEAD, jtag::TDO_VALUE, &tdo),
        ] {
            let want = (n > 128).then(|| packed(&bits[..128])).flatten();
            assert_eq!(value(scan, head), want, "the head of {n}");
            let want = (n <= 256).then(|| packed(&bits[..n])).flatten();
            assert_eq!(value(scan, whole), want, "all of {n}");
        }
        let part = parts.iter().find(|p| p.parent == Some(scan.id));
        let (want, why) = match n {
            1 => (None, Some(jtag::SPLIT_LENGTH)),
            258 => (None, Some(jtag::SPLIT_LONG)),
            _ => (packed(&tdi[..n - 1]), None),
        };
        assert_eq!(part.and_then(|p| value(p, jtag::PART_TDI)), want, "{n}");
        let unknown = why.map(|reason| Value::Unknown {
            reason,
            needs: None,
        });
        assert_eq!(value(scan, jtag::SPLIT), unknown, "{n}");
    }
}

/// A bit's cell runs from the fall before its rise to the fall after it, each side at most twice as
/// long as the other, and no further than the recording. One that no fall follows is as long after its
/// rise as before it.
#[test]
fn a_bits_cell_is_at_most_twice_as_long_on_one_side_as_on_the_other() {
    // Each bit's low and high, and its cell's.
    let bits = [
        ((50, 50), (50, 50)),
        ((99, 50), (99, 50)),
        ((101, 50), (100, 50)),
        ((50, 99), (50, 99)),
        ((50, 101), (50, 100)),
        ((3_000, 20), (40, 20)),
        ((20, 3_000), (20, 40)),
    ];
    for (last, after) in [(70, 70), (70, 60)] {
        let mut s = Session::new(5_000, 100);
        s.tms(&[1, 1, 1, 1, 1, 0, 1, 0, 0]);
        let mut w = s.wires();
        let mut t = s.t;
        let mut cells = vec![];
        for ((low, high), (l, h)) in bits {
            let rise = t + low;
            t = rise + high;
            w.lines[0].edges.extend([rise, t]);
            let (start, end) = (rise - l, rise + h);
            cells.push(Span { start, end });
        }
        let rise = t + last;
        w.lines[0].edges.push(rise);
        w.end = rise + after;
        cells.push(Span {
            start: rise - last,
            end: rise + after,
        });
        let (h, j) = decoded(w, &[]);
        let scan = &of(&h, j, &[jtag::DR_SCAN])[0];
        let got: Vec<Span> = scan.seq(jtag::TDI_BITS).iter().map(|e| e.cell).collect();
        assert_eq!(got, cells);
    }
}

/// Without a chain, scans are whole and say nothing of a split.
#[test]
fn without_a_chain_no_scan_is_cut() {
    let (s, _) = ir_and_idcode(3);
    let (h, j) = with_chain(s.wires(), &[]);
    assert!(of(&h, j, &[jtag::INSTRUCTION, jtag::DATA]).is_empty());
    assert!(
        of(&h, j, &SCANS)
            .iter()
            .all(|i| value(i, jtag::SPLIT).is_none())
    );
}

/// JTAG-DP over the DAP's parts of a chain's scans, and ADIv5 over JTAG-DP taking each read's
/// data from its own transfer: an AP read's result comes back in the next scan, a WAIT scan's
/// request is ignored and returns nothing, and a read the recording ends before has no result.
#[test]
fn jtag_dp_reads_the_daps_parts_of_a_chain_as_transfers_adiv5_reads() {
    let s = dap_session();
    let (mut h, ids) = dap_stack(s.wires());
    h.run_until(|_| false).unwrap();
    let (dp, adi) = (ids[1], ids[2]);
    let w = |i: &Item, f| match value(i, f) {
        Some(Value::Word { value, .. }) => Some(value),
        Some(Value::Name(n)) => Some(u64::from(n)),
        _ => None,
    };
    let ids = of(&h, dp, &[jtagdp::IDCODE]);
    assert_eq!(w(&ids[0], jtagdp::IDCODE_VALUE), Some(u64::from(IDCODE)));
    let transfers: Vec<_> = (of(&h, dp, &[jtagdp::TRANSFER]).iter())
        .map(|t| {
            (
                w(t, swd::PORT),
                w(t, swd::DIR),
                w(t, swd::A),
                w(t, swd::ACK),
                w(t, swd::DATA),
                t.status,
            )
        })
        .collect();
    let (dp_, ap, r, wr) = (Some(1), Some(0), Some(0), Some(1));
    let (ok, wait) = (Some(0), Some(1));
    let done = Some(Status::Complete);
    assert_eq!(
        transfers,
        [
            (dp_, wr, Some(0x8), ok, Some(0xF0), done),
            (ap, r, Some(0xC), ok, Some(0x2477_0011), done),
            (dp_, r, Some(0xC), ok, Some(0), done),
            (dp_, r, Some(0x4), wait, None, done),
            (dp_, r, Some(0x4), ok, Some(0xF000_0040), done),
            (
                dp_,
                r,
                Some(0xC),
                ok,
                None,
                Some(Status::Incomplete(jtagdp::ENDS_UNREAD))
            ),
        ]
    );
    // A read open across the next access: two transfers at once, as many as the kind's lanes.
    assert_eq!(
        of(&h, dp, &[jtagdp::TRANSFER]).last().unwrap().cut,
        Some(escapement_tickwave_decode::CutBy::RecordingEnd)
    );
    let spans: Vec<(Tick, Tick)> = (of(&h, dp, &[jtagdp::TRANSFER]).iter())
        .map(|t| (t.start, t.end.unwrap()))
        .collect();
    let most = (spans.iter())
        .map(|&(s, _)| spans.iter().filter(|&&(a, b)| a <= s && s < b).count())
        .max()
        .unwrap();
    assert_eq!(most, 2);
    assert!(jtagdp::schema().kinds[0].lanes >= most);
    // ADIv5: SELECT, then the AP read of IDR with its own data, RDBUFF and CTRL/STAT reads.
    let reads = of(&h, adi, &[adiv5::AP_READ]);
    assert_eq!(reads.len(), 1);
    assert_eq!(w(&reads[0], adiv5::AP_REG), Some(0xFC));
    assert_eq!(w(&reads[0], adiv5::AP_VALUE), Some(0x2477_0011));
    assert_eq!(
        value(&reads[0], adiv5::AP_CLASS),
        Some(Value::Name(adiv5::MEM_AP))
    );
    assert_eq!(reads[0].status, Some(Status::Complete));
    let dp_reads = of(&h, adi, &[adiv5::DP_READ]);
    let names: Vec<_> = dp_reads.iter().map(|d| w(d, adiv5::DP_REG)).collect();
    assert_eq!(&names[..2], [Some(4), Some(6)], "RDBUFF, CTRL/STAT");
    assert_eq!(w(&dp_reads[1], adiv5::DP_VALUE), Some(0xF000_0040));
}

/// JTAG-DP reads a DR scan as long as the register its instruction selects: 35 bits of DPACC, APACC
/// and ABORT, and 32 of IDCODE. One of another length, or under another instruction, gives nothing.
#[test]
fn jtag_dp_reads_only_scans_as_long_as_the_register_selected() {
    let mut s = Session::new(5_000, 100);
    s.tms(&[1, 1, 1, 1, 1, 0]);
    let mut want = vec![];
    for (ir, length) in [
        (0xA, 35),
        (0xB, 35),
        (0x8, 35),
        (0xE, 32),
        (0xF, 1),
        (0x3, 0),
    ] {
        s.tms(&[1, 1, 0, 0]);
        s.shift(&bits(ir, 4), &bits(1, 4), None, None);
        s.tms(&[1, 0]);
        for n in [31, 32, 33, 34, 35, 36] {
            let at = s.t + 350;
            dr_scan(&mut s, n, 0b010);
            if n == length {
                want.push((ir == 0xE, at));
            }
        }
    }
    s.end = s.t + 20;
    let (mut h, j) = jtag_on(s.wires(), None, &[jtag::chain(&[4])]);
    let (factory, input) = (jtagdp::factory(), InputSpec::Upstream(j));
    let dp = add(&mut h, "dp", factory, input, &[]);
    h.run_until(|_| false).unwrap();
    let items = of(&h, dp, &[jtagdp::TRANSFER, jtagdp::IDCODE]);
    let got: Vec<_> = (items.iter())
        .map(|i| (i.id.kind == jtagdp::IDCODE, i.start + 50))
        .collect();
    assert_eq!(got, want);
}

/// An acknowledge that is neither OK nor WAIT is an error under its transfer, as every one is where
/// TDO is stuck, high or low.
#[test]
fn jtag_dp_gives_an_error_for_each_acknowledge_it_cannot_be() {
    let session = |acks: &[u64]| {
        let mut s = Session::new(5_000, 100);
        s.tms(&[1, 1, 1, 1, 1, 0]);
        s.tms(&[1, 1, 0, 0]);
        s.shift(&bits(0xA, 4), &bits(1, 4), None, None);
        s.tms(&[1, 0]);
        for &ack in acks {
            dr_scan(&mut s, 35, ack);
        }
        s.end = s.t + 20;
        s
    };
    let errors = |wires| {
        let (mut h, j) = jtag_on(wires, None, &[jtag::chain(&[4])]);
        let dp = add(&mut h, "dp", jtagdp::factory(), InputSpec::Upstream(j), &[]);
        h.run_until(|_| false).unwrap();
        let transfers = of(&h, dp, &[jtagdp::TRANSFER]);
        let place = |i: &Item| transfers.iter().position(|t| Some(t.id) == i.parent);
        let says = |i: &Item| match value(i, swd::ERROR_ACK) {
            Some(Value::Bits { bytes, bits }) => (bytes[0], bits),
            other => panic!("{other:?}"),
        };
        (of(&h, dp, &[jtagdp::BAD_ACK]).iter())
            .map(|i| {
                (
                    place(i).unwrap(),
                    says(i),
                    i.start == transfers[place(i).unwrap()].start,
                )
            })
            .collect::<Vec<_>>()
    };
    let s = session(&[0b010, 0b111, 0b001, 0b000, 0b010]);
    let (high, low) = ((1, (0b111, 3), true), (3, (0, 3), true));
    assert_eq!(errors(s.wires()), [high, low]);
}

/// Of two debug ports in one chain, each is read by the JTAG-DP whose setting names its TAP.
#[test]
fn jtag_dp_reads_the_tap_its_setting_names() {
    let mut s = Session::new(5_000, 100);
    s.tms(&[1, 1, 1, 1, 1, 0]);
    // DPACC in one TAP and BYPASS in the other, then a write to the first: its 35 bits, with the
    // other's bypass bit before them where that TAP is nearer TDO.
    for (tap, data) in [(0, 0x10), (1, 0x20)] {
        s.tms(&[1, 1, 0, 0]);
        let ir = [0xFA, 0xAF][tap];
        s.shift(&bits(ir, 8), &bits(0x11, 8), None, None);
        s.tms(&[1, 0, 1, 0, 0]);
        s.shift(
            &bits(data << 3 << tap, 36),
            &bits(0b010 << tap, 36),
            None,
            None,
        );
        s.tms(&[1, 0]);
    }
    s.end = s.t + 20;
    let (mut h, j) = jtag_on(s.wires(), None, &[jtag::chain(&[4, 4])]);
    let dps = [0, 1, 2].map(|tap| {
        let (factory, input) = (jtagdp::factory(), InputSpec::Upstream(j));
        let set = [("tap", Setting::Int(tap))];
        add(&mut h, ["a", "b", "c"][tap as usize], factory, input, &set)
    });
    h.run_until(|_| false).unwrap();
    let written = dps.map(|dp| {
        let transfers = of(&h, dp, &[jtagdp::TRANSFER]);
        transfers
            .iter()
            .map(|t| value(t, swd::DATA))
            .collect::<Vec<_>>()
    });
    assert_eq!(written, [vec![word32(0x10)], vec![word32(0x20)], vec![]]);
}

/// ADIv5 takes SWD's or JTAG-DP's transfers; JTAG's scans are neither.
#[test]
fn adiv5_is_refused_on_jtag_without_jtag_dp() {
    use escapement_tickwave_decode::BindError;
    let (mut h, j) = jtag_on(dap_session().wires(), None, &[]);
    let adi = h.add(
        name("adi"),
        adiv5::adi_factory(),
        InputSpec::Upstream(j),
        &[],
        vec![],
    );
    assert_eq!(
        adi.err(),
        Some(BindError::NotAnInput {
            upstream: name("jtag"),
            definition: name("jtag"),
        })
    );
}

/// An IR scan of another chain forgets what each TAP held, and a TAP's part longer than the bits
/// a scan emits at once still opens at its first bit.
#[test]
fn another_chains_ir_scan_forgets_the_instructions_and_a_long_part_opens_at_its_first_bit() {
    let mut s = Session::new(5_000, 100);
    s.tms(&[1, 1, 1, 1, 1, 0]);
    dap_ir(&mut s, 0xA);
    let long = s.t;
    s.tms(&[1, 0, 0]);
    s.shift(&[false; 101], &[false; 101], None, None);
    s.tms(&[1, 0]);
    // ICEPick alone, then a DR scan: no instruction known.
    s.tms(&[1, 1, 0, 0]);
    s.shift(&bits(0x3F, 6), &bits(1, 6), None, None);
    s.tms(&[1, 0]);
    dr_scan(&mut s, 36, 0);
    s.end = s.t + 20;
    let (h, j) = with_chain(s.wires(), &[4, 6]);
    let parts = of(&h, j, &[jtag::DATA]);
    assert_eq!(parts.len(), 1);
    assert_eq!(
        value(&parts[0], jtag::PART_LENGTH),
        Some(Value::Word {
            value: 100,
            bits: 32
        })
    );
    // Its first bit's clock starts a TMS clock and the two to Shift-DR after the scan's start.
    assert_eq!(parts[0].start, long + 3 * 100);
    let dr = of(&h, j, &[jtag::DR_SCAN]);
    assert!(matches!(
        value(&dr[1], jtag::SPLIT),
        Some(Value::Unknown { reason, .. }) if reason == jtag::SPLIT_UNKNOWN
    ));
}

/// Nor is any known after lost input, though TMS settles the TAP's state with no Test-Logic-Reset.
#[test]
fn a_gap_forgets_the_instructions() {
    for gap in [false, true] {
        let mut s = Session::new(5_000, 100);
        s.tms(&[1, 1, 1, 1, 1, 0]);
        dap_ir(&mut s, 0xA);
        if gap {
            let (start, end) = (s.t + 10, s.t + 500);
            s.gaps.push(Span { start, end });
            s.t = end + 100;
        }
        s.tms(&[0, 1, 0, 1, 1, 0]);
        dr_scan(&mut s, 36, 0);
        s.end = s.t + 20;
        let (h, j) = with_chain(s.wires(), &[4, 6]);
        let scan = of(&h, j, &[jtag::DR_SCAN]).pop().unwrap();
        assert_eq!(value(&scan, jtag::LENGTH), word32(36));
        let unknown = Value::Unknown {
            reason: jtag::SPLIT_UNKNOWN,
            needs: None,
        };
        assert_eq!(value(&scan, jtag::SPLIT), gap.then_some(unknown));
    }
}

/// JTAG on `w` over the chain of a DAP and ICEPick, and JTAG-DP, ADIv5 and MEM-AP on it, in this
/// order, not run yet.
fn dap_stack(w: impl Source + 'static) -> (Host, Vec<AnalysisId>) {
    let (mut h, j) = jtag_on(w, None, &[jtag::chain(&[4, 6])]);
    let mut ids = vec![j];
    for (id, factory) in [
        ("dp", jtagdp::factory()),
        ("adi", adiv5::adi_factory()),
        ("mem", adiv5::mem_factory()),
    ] {
        let input = InputSpec::Upstream(ids[ids.len() - 1]);
        ids.push(add(&mut h, id, factory, input, &[]));
    }
    (h, ids)
}

/// Reads of a few ticks end steps inside every scan, state and path, mid-clock, and between a DR
/// scan's request and the result a later scan brings back.
#[test]
fn a_state_restored_at_any_step_decodes_the_rest_as_an_unbroken_run_does() {
    let (s, _) = session(SMALL);
    let edges = [TdoEdge::Rise, TdoEdge::Fall, TdoEdge::IrCapture];
    let on = |tdo: bool, most: usize, set: &[(&str, Setting)]| match tdo {
        true => jtag_on(
            Few {
                of: s.wires(),
                most,
            },
            None,
            set,
        ),
        false => jtag_on(
            Few {
                of: without_tdo(s.wires()),
                most,
            },
            None,
            set,
        ),
    };
    for edge in edges {
        for tdo in [true, false] {
            let set = [jtag::tdo_edge(edge), jtag::chain(&[4])];
            let (mut want, j) = on(tdo, usize::MAX, &set);
            finish(&mut want, j);
            for (most, every) in [(1, 1), (2, 1), (2, 4), (64, 1)] {
                let (mut got, j) = on(tdo, most, &set);
                let written = run_restored(&mut got, j, every);
                let case = format!("{most} ticks a read, every {every}, {edge:?}, TDO {tdo}");
                assert!(all_items(&got, &[j]) == all_items(&want, &[j]), "{case}");
                assert!(written[0].len() > 10, "{case}: {}", written[0].len());
            }
        }
    }
    let dap = dap_session_then(memory_read);
    let (mut want, ids) = dap_stack(dap.wires());
    want.run_until(|_| false).unwrap();
    for (most, every) in [(1, 1), (3, 1), (3, 3)] {
        let of = dap.wires();
        let (mut got, _) = dap_stack(Few { of, most });
        let written = run_restored(&mut got, ids[0], every);
        assert!(
            all_items(&got, &ids) == all_items(&want, &ids),
            "{most} ticks a read"
        );
        assert_eq!(written.len(), 4);
    }
}

#[test]
fn a_cut_short_long_or_changed_state_is_refused_or_restores_without_a_panic() {
    let of = dap_session_then(memory_read).wires();
    let (mut h, ids) = dap_stack(Few { of, most: 3 });
    let written = run_restored(&mut h, ids[0], 1);
    let restorers = [
        jtag::factory(),
        jtagdp::factory(),
        adiv5::adi_factory(),
        adiv5::mem_factory(),
    ];
    for ((r, &a), w) in restorers.iter().zip(&ids).zip(&written) {
        refuses_broken_states(r, h.settings(a), w);
    }
}

#[test]
fn the_unanswered_dap_read_passes_its_cut_through_adi_to_memory() {
    use escapement_tickwave_decode::CutBy;
    for cut in [CutBy::Gap, CutBy::RecordingEnd] {
        let s = dap_session_then(|s| {
            access(s, false, 8, 0, 2, 0);
            dap_ir(s, 0xb);
            access(s, false, 0, 0x2300_0052, 2, 0);
            access(s, false, 4, 0x2000_0000, 2, 0);
            access(s, true, 12, 0, 2, 0);
        });
        let mut wires = s.wires();
        if cut == CutBy::Gap {
            wires.lines[0].gaps.push(Span {
                start: wires.end,
                end: wires.end + 500,
            });
            wires.end += 500;
        }
        let (mut h, ids) = dap_stack(wires);
        h.run_until(|_| false).unwrap();
        let (dp, adi, mem) = (ids[1], ids[2], ids[3]);
        for (a, kind) in [
            (dp, jtagdp::TRANSFER),
            (adi, adiv5::AP_READ),
            (mem, adiv5::MEM_READ),
        ] {
            let items = of(&h, a, &[kind]);
            let (last, earlier) = items.split_last().unwrap();
            assert!(earlier.iter().all(|i| i.cut.is_none()));
            assert_eq!(last.cut, Some(cut), "{}", h.name(a));
            assert_eq!(last.recorded_end(), None);
        }
    }
}

/// JTAG's parts of a DAP's scans, whose TDO is of another length than its TDI: a DPACC instruction,
/// then a read whose TDO gives an OK, and one whose TDO is `tdo` bits long.
struct Uneven;

impl EdgeDecoder for Uneven {
    type State = u64;

    fn definition() -> Definition {
        Definition::new("jtag", 1, jtag::schema()).with_ports(["n"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) -> u64 {
        0
    }

    fn edge(&self, n: &mut u64, e: &Edge, out: &mut Out<'_>) {
        // An IR scan of DPACC, a scan of a whole TDO, and then of the lengths a chain can't give.
        let (kind, part, tdi, tdo) = match *n {
            0 => (jtag::IR_SCAN, jtag::INSTRUCTION, 4, 4),
            1 => (jtag::DR_SCAN, jtag::DATA, 35, 35),
            n => (
                jtag::DR_SCAN,
                jtag::DATA,
                35,
                [0, 2, 20, 34, 36][n as usize - 2],
            ),
        };
        let low = |v: u64, n: u32| (v & ((1 << n) - 1)).to_le_bytes();
        let mut scan = out.item(kind, e.at);
        let mut item = scan.child(part, e.at);
        item.set(jtag::TAP_INDEX, Val::Word(0));
        // DPACC, then reads; and an OK, where the TDO is long enough for one.
        let shifted = if tdi == 4 { 0b1010 } else { u64::MAX };
        item.set(jtag::PART_TDI, Val::Bits(&low(shifted, tdi), tdi));
        item.set(jtag::PART_TDO, Val::Bits(&low(0b010, tdo), tdo));
        item.close(e.at + 5);
        scan.close(e.at + 5);
        *n += 1;
    }

    fn cut(&self, _: &mut u64, _: Cut, _: &mut Out<'_>) -> Option<Tick> {
        None
    }

    fn holds(&self, _: &u64) -> Option<Tick> {
        None
    }
}

/// JTAG-DP on `Uneven` on `w`.
fn uneven_dp(w: Wires) -> (Host, AnalysisId) {
    let mut h = Host::default();
    let j = add(
        &mut h,
        "jtag",
        Factory::edges::<Uneven>(),
        wire(w, None),
        &[],
    );
    let (factory, input) = (jtagdp::factory(), InputSpec::Upstream(j));
    let dp = add(&mut h, "dp", factory, input, &[]);
    h.run_until(|_| false).unwrap();
    (h, dp)
}

/// A TDO shorter or longer than its scan, which an upstream may give, reads as not known, and
/// returns no result.
#[test]
fn a_tdo_not_the_scans_length_is_not_known() {
    let w = Wires {
        lines: vec![Line {
            edges: (1..8).map(|k| k * 10).collect(),
            ..Line::default()
        }],
        end: 100,
        reversed: false,
    };
    let (h, dp) = uneven_dp(w);
    let acks: Vec<_> = (of(&h, dp, &[jtagdp::TRANSFER]).iter())
        .map(|t| (value(t, swd::ACK), value(t, swd::DATA), t.status))
        .collect();
    let unread = Some(Status::Incomplete(jtagdp::ENDS_UNREAD));
    let (taken, rest) = acks.split_first().unwrap();
    assert_eq!(*taken, (Some(Value::Name(0)), None, unread));
    let unknown = Some(Value::Unknown {
        reason: jtagdp::NO_TDO,
        needs: None,
    });
    assert_eq!(rest, vec![(unknown, None, Some(Status::Complete)); 5]);
    let wrong = of(&h, dp, &[jtagdp::BAD_ACK]);
    assert!(wrong.is_empty(), "one not known isn't wrong");
}

/// After a gap the DP's instruction isn't known, whatever its upstream gives.
#[test]
fn a_gap_forgets_the_debug_ports_instruction() {
    for gap in [false, true] {
        let (start, end) = (17, 18);
        let line = Line {
            edges: vec![10, 20],
            gaps: gap.then_some(Span { start, end }).into_iter().collect(),
            ..Line::default()
        };
        let w = Wires {
            lines: vec![line],
            end: 100,
            reversed: false,
        };
        let (h, dp) = uneven_dp(w);
        assert_eq!(of(&h, dp, &[jtagdp::TRANSFER]).len(), usize::from(!gap));
    }
}
