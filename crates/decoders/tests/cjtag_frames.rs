//! cJTAG's frames and TDO packets, and the TDO length below which a Scan Packet names no driver,
//! on synthetic wires in each scan format.

mod common;

use common::*;
use escapement_tickwave_decode::contract::run;
use escapement_tickwave_decode::{
    Host, Item, KindId, Measure, Setting, Span, Status, Tick, Time, Value, name,
};
use escapement_tickwave_decoders::{cjtag, jtag};

/// TMS bits that make a DR scan from Run-Test/Idle shifting `n` bits, back to Run-Test/Idle; a
/// zero-bit scan where `n` is 0.
fn dr_scan(n: u32) -> Vec<u8> {
    if n == 0 {
        return vec![1, 0, 1, 1, 0];
    }
    let mut v = vec![1, 0, 0];
    v.extend(std::iter::repeat_n(0, n as usize - 1));
    v.extend([1, 1, 0]);
    v
}

fn command(opcode: u8, operand: u8) -> Vec<u8> {
    let mut v = dr_scan(u32::from(opcode));
    v.extend(dr_scan(u32::from(operand)));
    v
}

const SHIFT_DR: u16 = 1 << 4;
const SHIFT_IR: u16 = 1 << 11;

/// A Scan Packet as sent: its first element's rise and sample tick, its TDO element's (none in a
/// packet of TMS alone), and how many elements it has.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sent {
    first: (Tick, Tick),
    tdo: Option<(Tick, Tick)>,
    elements: u64,
}

/// TCKC and TMSC, 1 ns ticks. A Standard Protocol bit is 25 ticks low and 25 high; a Scan
/// Packet's elements 10 low and 10 high, but `first_low` low for its first element, and
/// `tdo_low` low and `tdo_high` high for its TDO element. TMSC changes halfway through a low
/// phase.
struct Gen {
    t: Tick,
    line: bool,
    edges: [Vec<Tick>; 2],
    /// Every TCKC rise.
    rises: Vec<Tick>,
    sent: Vec<Sent>,
    /// The TAP's possible states, as JTAG's `step` takes them.
    tap: u16,
    format: u8,
    previous_shift: bool,
    /// Whether the bits are read at the rise, as SREDGE says; else at the fall.
    at_rise: bool,
    first_low: Tick,
    tdo_low: Tick,
    tdo_high: Tick,
    /// Where the activation ends.
    activated: Tick,
}

impl Gen {
    fn new(tdo_high: Tick) -> Self {
        Self {
            t: 1_000,
            line: false,
            edges: Default::default(),
            rises: vec![],
            sent: vec![],
            tap: 0xFFFF,
            format: 0,
            previous_shift: false,
            at_rise: false,
            first_low: 10,
            tdo_low: 10,
            tdo_high,
            activated: 0,
        }
    }

    fn line_to(&mut self, v: bool) {
        if self.line != v {
            self.edges[1].push(self.t);
            self.line = v;
        }
    }

    /// One TCKC period holding `value`, with `toggles` TMSC edges while TCKC is high: its rise,
    /// and the tick its bit is read at.
    fn bit(&mut self, value: bool, low: Tick, high: Tick, toggles: usize) -> (Tick, Tick) {
        self.t += low / 2;
        self.line_to(value);
        self.t += low - low / 2;
        let rise = self.t;
        self.edges[0].push(rise);
        self.rises.push(rise);
        for _ in 0..toggles {
            self.t += 2;
            let v = !self.line;
            self.line_to(v);
        }
        self.t += high - 2 * toggles as Tick;
        self.edges[0].push(self.t);
        (rise, if self.at_rise { rise } else { self.t })
    }

    /// A TDO element.
    fn tdo(&mut self, value: bool) -> (Tick, Tick) {
        self.bit(value, self.tdo_low, self.tdo_high, 0)
    }

    fn jscan(&mut self, tms: &[u8]) {
        for &b in tms {
            self.bit(b == 1, 25, 25, 0);
            self.tap = jtag::step(self.tap, b == 1);
        }
    }

    fn check(&mut self) {
        for _ in 0..4 {
            self.bit(false, 25, 25, 0);
        }
    }

    /// The activation in scan format `format` (9 OScan1, 10 OScan2, 13 OScan5, 14 OScan6): a
    /// reset escape; in the Standard Protocol, control level two, SREDGE where `sredge`, STFMT
    /// and a Check Packet; then STMC 4, MSC 0 and ECL in that format, each with the Scan Packet
    /// that does not advance and a Check Packet.
    fn activate(&mut self, format: u8, sredge: bool) {
        self.bit(true, 25, 25, 10);
        let mut jscan = vec![1, 1, 1, 1, 1, 0];
        jscan.extend([1, 0, 1, 1, 0, 1, 0, 1, 1, 0]);
        jscan.extend(dr_scan(1));
        if sredge {
            jscan.extend(command(1, 1));
        }
        jscan.extend(command(3, format));
        self.jscan(&jscan);
        self.check();
        self.format = format;
        self.at_rise = sredge;
        for (opcode, operand) in [(0, 4), (7, 0), (0, 1)] {
            for b in command(opcode, operand) {
                self.clock(b == 1, false, true);
            }
            self.packet(false, false, true);
            self.check();
        }
        self.activated = self.t;
    }

    /// One JTAG clock as a Scan Packet of the format, framed as the TAP's state frames it.
    fn clock(&mut self, tms: bool, tdi: bool, tdo: bool) {
        let shifting = self.packet(tms, tdi, tdo);
        self.previous_shift = shifting;
        self.tap = jtag::step(self.tap, tms);
    }

    /// One Scan Packet, framed as the TAP's state frames it, the TAP left where it is: whether
    /// that state is a Shift state.
    fn packet(&mut self, tms: bool, tdi: bool, tdo: bool) -> bool {
        let shifting = self.tap & (SHIFT_DR | SHIFT_IR) != 0 && self.tap.count_ones() == 1;
        let compact = matches!(self.format, 13 | 14) && shifting;
        let first = |g: &mut Self, v: bool, toggles| g.bit(v, g.first_low, 10, toggles);
        let probe = |g: &mut Self, v: bool| g.bit(v, 10, 10, 0);
        let (first, tdo_at, elements) = match self.format {
            10 | 14 if !shifting => (first(self, tms, 0), None, 1),
            14 if !self.previous_shift => {
                // The PAD bit of the first packet in Shift.
                let first = first(self, !tdi, if tms { 2 } else { 0 });
                probe(self, false);
                (first, Some(self.tdo(tdo)), 3)
            }
            _ if compact => {
                // TMS 1 is an EOT escape on the nTDI element.
                let first = first(self, !tdi, if tms { 2 } else { 0 });
                (first, Some(self.tdo(tdo)), 2)
            }
            _ => {
                let first = first(self, !tdi, 0);
                probe(self, tms);
                (first, Some(self.tdo(tdo)), 3)
            }
        };
        self.sent.push(Sent {
            first,
            tdo: tdo_at,
            elements,
        });
        shifting
    }

    /// A DR scan of `n` bits from Run-Test/Idle, its TDO bits alternating.
    fn scan(&mut self, n: usize) {
        for b in [1, 0, 0] {
            self.clock(b == 1, false, true);
        }
        for k in 0..n {
            self.clock(k == n - 1, k % 3 == 0, k % 2 == 0);
        }
        for b in [1, 0] {
            self.clock(b == 1, false, true);
        }
    }

    fn wires(&self, end: Tick) -> Wires {
        let line = |k: usize| Line {
            edges: self.edges[k].clone(),
            ..Line::default()
        };
        Wires {
            lines: vec![line(0), line(1)],
            end,
            reversed: false,
        }
    }
}

/// Every item cJTAG decodes from `w`, the target taken to drive TDO.
fn decode(w: Wires, settings: &[(&str, Setting)]) -> (Host, Vec<Item>) {
    let mut h = Host::default();
    let mut bound = vec![cjtag::assume_qualified(true)];
    bound.extend(settings.iter().cloned());
    let (def, makes) = (cjtag::definition(), run::edges::<cjtag::Cjtag>());
    let c = add(&mut h, "cjtag", def, wire(w, None), makes, &bound);
    h.run_until(|_| false).unwrap();
    assert_eq!((h.stopped(c), h.left_open(c).1), (None, 0));
    fits_its_rows(&h, c);
    let mut items: Vec<Item> = h.store(c).items().values().cloned().collect();
    items.sort_by_key(|i| (i.start, i.id));
    (h, items)
}

fn of(items: &[Item], kind: KindId) -> Vec<&Item> {
    items.iter().filter(|i| i.id.kind == kind).collect()
}

/// One past the rise after `rise` in `g`, or `end` where none comes before the wires end there.
fn after(g: &Gen, rise: Tick, end: Tick) -> Tick {
    let next = g.rises.get(g.rises.partition_point(|&r| r <= rise));
    next.map_or(end, |r| r + 1)
}

/// Each frame and TDO packet `g` sent, as cJTAG should decode them from wires ending at `end`:
/// (anchor, start, end, packets) and (anchor, start, end, its frame's anchor).
type Frames = (Vec<(Tick, Tick, Tick, u64)>, Vec<(Tick, Tick, Tick, Tick)>);

fn expected(g: &Gen, end: Tick) -> Frames {
    let with_tdo = g.sent.iter().filter_map(|s| Some((s, s.tdo?)));
    let frames = (with_tdo.clone())
        .map(|(s, (rise, _))| (s.first.1, s.first.0, after(g, rise, end), s.elements))
        .collect();
    let tdos = with_tdo
        .map(|(s, (rise, at))| (at, rise, after(g, rise, end), s.first.1))
        .collect();
    (frames, tdos)
}

fn decoded(items: &[Item]) -> Frames {
    let frames = (of(items, cjtag::FRAME).into_iter())
        .map(|i| {
            let Some(Value::Word { value, .. }) = i.field(cjtag::PACKETS).map(|f| &f.value) else {
                panic!("a frame without its count: {i:?}");
            };
            (i.id.anchor, i.start, i.end.unwrap(), *value)
        })
        .collect();
    let tdos = (of(items, cjtag::TDO_PACKET).into_iter())
        .map(|i| {
            (
                i.id.anchor,
                i.start,
                i.end.unwrap(),
                i.parent.unwrap().anchor,
            )
        })
        .collect();
    (frames, tdos)
}

/// A session in `format`: the activation, a 12-bit DR scan, a zero-bit scan and one more clock,
/// TDO elements `tdo_high` ticks high.
fn session(format: u8, sredge: bool, tdo_high: Tick) -> Gen {
    let mut g = Gen::new(tdo_high);
    g.session(format, sredge);
    g
}

impl Gen {
    fn session(&mut self, format: u8, sredge: bool) {
        self.activate(format, sredge);
        self.scan(12);
        for b in dr_scan(0) {
            self.clock(b == 1, false, true);
        }
        self.clock(false, true, false);
    }
}

#[test]
fn every_scan_packet_with_a_tdo_element_is_a_frame_from_its_first_rise_to_the_rise_after() {
    for (format, sredge) in [(9, true), (9, false), (10, true), (13, true), (14, true)] {
        let g = session(format, sredge, 70);
        let end = g.t + 200;
        let (_, items) = decode(g.wires(end), &[]);
        let (frames, tdos) = decoded(&items);
        let want = expected(&g, end);
        assert_eq!(frames, want.0, "format {format}, SREDGE {sredge}");
        assert_eq!(tdos, want.1, "format {format}, SREDGE {sredge}");
        // A frame with no rise after it: the recording's end cuts it. A packet of TMS alone ends
        // some formats' sessions.
        let cut = frames.iter().filter(|f| f.2 == end).count();
        assert_eq!(cut, usize::from(g.sent.last().unwrap().tdo.is_some()));
        assert_eq!(cut, tdos.iter().filter(|t| t.2 == end).count());
        let ends = Some(Status::Incomplete(cjtag::RECORDING_ENDS));
        for i in &items {
            let is_frame = [cjtag::FRAME, cjtag::TDO_PACKET].contains(&i.id.kind);
            let last = is_frame && i.end == Some(end);
            assert_eq!(i.status == ends, last, "{i:?}");
        }
        // Each packet with a TDO element is one frame; a packet of TMS alone is none.
        let counts = |n: u64| g.sent.iter().filter(|s| s.elements == n).count();
        let frames_of = |n: u64| (decoded(&items).0.iter()).filter(|f| f.3 == n).count();
        assert_eq!(of(&items, cjtag::PACKET).len(), g.sent.len());
        assert_eq!((frames_of(2), frames_of(3)), (counts(2), counts(3)));
        let alone = counts(1);
        match format {
            10 | 14 => assert!(alone > 0, "format {format}: no packet of TMS alone"),
            _ => assert_eq!(alone, 0),
        }
        if format == 14 {
            assert!(
                counts(2) > 0 && counts(3) > 0,
                "OScan6: compact and PAD packets"
            );
        }
    }
}

#[test]
fn a_frame_starts_at_its_first_rise_and_is_read_where_its_packet_is() {
    // Read at the fall before SREDGE is set: the frame still starts at the rise, its anchor and
    // its packet's at the fall.
    for sredge in [true, false] {
        let g = session(9, sredge, 70);
        let (_, items) = decode(g.wires(g.t + 200), &[]);
        let packets = of(&items, cjtag::PACKET);
        let frames = of(&items, cjtag::FRAME);
        assert_eq!(frames.len(), packets.len());
        for (f, p) in frames.iter().zip(&packets) {
            assert_eq!(f.id.anchor, p.id.anchor);
            assert!(f.start > p.start);
            assert_eq!(f.id.anchor > f.start, !sredge, "{f:?}");
            assert!(g.rises.binary_search(&f.start).is_ok());
        }
    }
}

#[test]
fn a_frame_meets_the_next_on_one_tick_and_its_tdo_packet_ends_with_it() {
    let g = session(9, true, 70);
    let (_, items) = decode(g.wires(g.t + 200), &[]);
    let frames = of(&items, cjtag::FRAME);
    let tdos = of(&items, cjtag::TDO_PACKET);
    let mut met = 0;
    for (k, pair) in frames.windows(2).enumerate() {
        assert_eq!(tdos[k].end, pair[0].end);
        assert_eq!(tdos[k].parent, Some(pair[0].id));
        if pair[0].end == Some(pair[1].start + 1) {
            met += 1;
        }
    }
    // Inside a scan the frames follow on; Check Packets and the Standard Protocol come between
    // some.
    assert!(met > 20, "{met} of {} frames met the next", frames.len());
    // 20 + 20 + 80 ticks, rise to rise.
    let scan = frames[frames.len() - 10];
    assert_eq!(scan.end.unwrap() - 1 - scan.start, 120);
    let tdo = tdos[tdos.len() - 10];
    assert_eq!(tdo.end.unwrap() - 1 - tdo.start, 80);
}

#[test]
fn a_gap_after_a_tdo_element_cuts_its_frame_and_tdo_packet() {
    let g = session(9, true, 70);
    let (frames, _) = expected(&g, g.t + 200);
    let (_, start, end, _) = frames[frames.len() - 5];
    // TCKC unknown from the TDO element's fall to before the next rise.
    let tdo_fall = end - 1 - 10;
    let mut w = g.wires(g.t + 200);
    w.lines[0].gaps.push(Span {
        start: tdo_fall + 3,
        end: end - 2,
    });
    let (h, items) = decode(w, &[]);
    let frame = of(&items, cjtag::FRAME)
        .into_iter()
        .find(|f| f.start == start)
        .unwrap();
    let cut = Some(Status::Incomplete(cjtag::GAP_CUT));
    assert_eq!((frame.status, frame.end), (cut, Some(tdo_fall + 3)));
    let tdo = of(&items, cjtag::TDO_PACKET)
        .into_iter()
        .find(|t| t.parent == Some(frame.id))
        .unwrap();
    assert_eq!((tdo.status, tdo.end), (cut, Some(tdo_fall + 3)));
    assert!(!h.lost(h.index("cjtag").unwrap()).is_empty());
}

/// The drivers of each Scan Packet's elements after the activation, and its `driver` field, in a
/// session whose TDO elements are `low` low and `high` high, with `tdo_at_least` at `least`.
fn drivers(low: Tick, high: Tick, least: Option<i64>) -> Vec<(Vec<Option<u16>>, Option<Value>)> {
    let mut g = Gen::new(high);
    g.tdo_low = low;
    g.session(9, true);
    let ns = |t: i64| cjtag::tdo_at_least(Time::ns(t as u64));
    let settings: Vec<_> = least.into_iter().map(ns).collect();
    let (_, items) = decode(g.wires(g.t + 200), &settings);
    (of(&items, cjtag::PACKET).into_iter())
        .filter(|p| p.start >= g.activated)
        .map(|p| {
            let roles = (p.fields.iter())
                .filter(|f| f.span.is_some())
                .map(|f| f.driver.map(|d| d.0))
                .collect();
            (roles, p.field(cjtag::DRIVER).map(|f| f.value.clone()))
        })
        .collect()
}

#[test]
fn a_tdo_element_shorter_than_tdo_at_least_leaves_its_packet_without_drivers() {
    let painted = (vec![Some(0), Some(0), Some(1)], None);
    let short = (
        vec![None, None, None],
        Some(Value::Unknown {
            reason: cjtag::SHORT_TDO,
            needs: None,
        }),
    );
    // A TDO element runs `low + high` from fall to fall. One 200 low and 20 high comes after a
    // fall more than four high phases back, so its element starts a high phase before its rise:
    // it still runs 220 from fall to fall.
    for (low, high, least, want) in [
        (10, 43, Some(53), &painted),
        (10, 42, Some(53), &short),
        (10, 37, Some(53), &short),
        (10, 42, None, &painted),
        (10, 42, Some(0), &painted),
        (200, 20, Some(53), &painted),
    ] {
        let got = drivers(low, high, least);
        assert_eq!(got.len(), 23);
        assert!(
            got.iter().all(|d| d == want),
            "TDO {low} low and {high} high, tdo_at_least {least:?}: {:?}",
            got.iter().find(|d| *d != want)
        );
    }
}

#[test]
fn frames_and_tdo_packets_declare_their_measures_and_labels() {
    let schema = cjtag::schema();
    let frame = schema.kind(cjtag::FRAME).unwrap();
    let tdo = schema.kind(cjtag::TDO_PACKET).unwrap();
    assert_eq!((frame.name.as_ref(), tdo.name.as_ref()), ("frame", "tdo"));
    let m = |k: &escapement_tickwave_decode::KindDecl| {
        let m = k.measure.as_ref().unwrap();
        (m.what, m.port.to_string())
    };
    assert_eq!(m(frame), (Measure::Duration, "TCKC".into()));
    assert_eq!(m(tdo), (Measure::Period, "TCKC".into()));
    assert_eq!(tdo.parents, [name("frame")]);
    let g = session(13, true, 70);
    let (_, items) = decode(g.wires(g.t + 200), &[]);
    let label = |i: &Item| schema.label_from(schema.labels(i.id.kind), i);
    let labels: std::collections::BTreeSet<String> = (items.iter())
        .filter(|i| [cjtag::FRAME, cjtag::TDO_PACKET].contains(&i.id.kind))
        .map(label)
        .collect();
    let want = ["2 packets", "3 packets", "TDO packet"].map(String::from);
    assert_eq!(labels, want.into_iter().collect());
}

/// For each Scan Packet that follows another after the activation: where it starts, where its
/// first element's stretch and cell start, and where the packet before it ends, in a session whose
/// packets' first elements are `low` low, with `burst_gap` at `gap`.
fn stretches(low: Tick, gap: Option<i64>) -> Vec<(Tick, Tick, Tick, Tick)> {
    let mut g = Gen::new(70);
    g.first_low = low;
    g.session(9, true);
    let ns = |t: i64| cjtag::burst_gap(Time::ns(t as u64));
    let settings: Vec<_> = gap.into_iter().map(ns).collect();
    let (_, items) = decode(g.wires(g.t + 200), &settings);
    let packets = of(&items, cjtag::PACKET);
    (packets.windows(2))
        .filter(|p| p[0].start >= g.activated)
        .map(|p| {
            let first = p[1].fields.iter().find(|f| f.span.is_some()).unwrap();
            let cell = p[1].seq(cjtag::NTDI_BITS)[0].cell.start;
            (
                p[1].start,
                first.span.unwrap().start,
                cell,
                p[0].end.unwrap(),
            )
        })
        .collect()
}

#[test]
fn inside_a_burst_an_element_is_driven_from_the_fall_before_its_rise() {
    // Each packet's first element comes `low` after the fall that ends the TDO element before it,
    // which runs 80 from fall to fall; every element is 10 high. Past four high phases its cell
    // starts a high phase before its rise; inside a burst its stretch starts at that fall.
    for (low, gap, inside) in [
        (40, None, true),
        (41, None, true),
        (60, None, true),
        (320, None, true),
        (321, None, false),
        (1000, None, false),
        (1000, Some(5000), true),
        (999, Some(1000), true),
        (1000, Some(1000), false),
        (321, Some(5000), true),
        (60, Some(50), false),
    ] {
        let got = stretches(low, gap);
        assert_eq!(got.len(), 22);
        for (packet, stretch, cell, before) in got {
            let want = if inside { before } else { cell };
            let case = format!("low {low}, burst_gap {gap:?}");
            assert_eq!((packet, stretch), (want, want), "{case}");
            let starts = if low > 40 { before + low - 10 } else { before };
            assert_eq!(
                cell, starts,
                "{case}: a high phase before the rise, or the fall"
            );
        }
    }
}

/// The driver of each OScan6 PAD element, with the setting `pad` saying nobody drives it where
/// `nobody`, and left out otherwise.
fn pad_drivers(nobody: Option<bool>) -> Vec<Option<u16>> {
    let g = session(14, true, 70);
    let settings: Vec<_> = nobody.into_iter().map(cjtag::pad).collect();
    let (_, items) = decode(g.wires(g.t + 200), &settings);
    (of(&items, cjtag::PACKET).into_iter())
        .filter_map(|p| p.field(cjtag::PAD).filter(|f| f.span.is_some()))
        .map(|f| f.driver.map(|d| d.0))
        .collect()
}

#[test]
fn the_probe_drives_oscan6_pad_elements_unless_the_setting_says_nobody() {
    let probe = pad_drivers(None);
    assert!(!probe.is_empty(), "no PAD element in the session");
    assert!(probe.iter().all(|&d| d == Some(0)), "{probe:?}");
    assert_eq!(pad_drivers(Some(false)), probe);
    let nobody = pad_drivers(Some(true));
    assert_eq!(nobody.len(), probe.len());
    assert!(nobody.iter().all(|&d| d.is_none()), "{nobody:?}");
}

/// In every scan format, and with the TDO threshold, the burst gap and the PAD driver set.
#[test]
fn a_state_restored_at_any_step_decodes_the_rest_as_an_unbroken_run_does() {
    let ns = |t: u64| Time::ns(t);
    let settings = [
        vec![cjtag::assume_qualified(true)],
        vec![
            cjtag::assume_qualified(true),
            cjtag::tdo_at_least(ns(60)),
            cjtag::burst_gap(ns(500)),
            cjtag::pad(true),
        ],
    ];
    for (format, sredge) in [(9, true), (9, false), (10, true), (13, true), (14, true)] {
        let g = session(format, sredge, 70);
        let end = g.t + 200;
        for set in &settings {
            let (mut want, a) = cjtag_stack(g.wires(end), set);
            want.run_until(|_| false).unwrap();
            for (most, every) in [(1, 1), (7, 2)] {
                let of = g.wires(end);
                let (mut got, _) = cjtag_stack(Few { of, most }, set);
                run_restored(&mut got, a[0], every);
                assert!(
                    all_items(&got, &a) == all_items(&want, &a),
                    "format {format}, SREDGE {sredge}, {most} ticks a read, {set:?}"
                );
            }
        }
    }
}

/// A setting cJTAG marks output-only changes only what it emits, never what it saves: in every
/// scan format, JTAG on it holding a scan, the chain saves the same state at every step whatever
/// the TDO threshold and the PAD driver, while what it emits differs. The burst gap moves where a
/// packet whose first element comes 1000 after a fall starts, which the state holds: it saves
/// another.
#[test]
fn an_output_only_setting_saves_the_same_state_in_every_scan_format() {
    let ns = |t: u64| Time::ns(t);
    let base = [cjtag::assume_qualified(true)];
    for (format, sredge) in [(9, true), (9, false), (10, true), (13, true), (14, true)] {
        let mut g = Gen::new(70);
        g.first_low = 1000;
        g.session(format, sredge);
        let few = || Few {
            of: g.wires(g.t + 200),
            most: 5,
        };
        let (want, items) = chain_states(few(), &base);
        assert!(want.len() > 50, "format {format}: {} states", want.len());
        let with = |s: (&'static str, Setting)| [base[0].clone(), s];
        // TDO elements run 80 from fall to fall: under 100, every packet names no driver.
        let mut cases = vec![(with(cjtag::tdo_at_least(ns(100))), true)];
        cases.push((with(cjtag::pad(true)), format == 14));
        cases.push((with(cjtag::burst_gap(ns(5000))), false));
        for (settings, differs) in cases {
            let (got, emitted) = chain_states(few(), &settings);
            let case = format!("format {format}, SREDGE {sredge}, {:?}", settings[1]);
            if settings[1].0 == "burst_gap" {
                assert!(got != want, "{case}: the burst gap saves another state");
                continue;
            }
            assert_eq!(
                got.keys().collect::<Vec<_>>(),
                want.keys().collect::<Vec<_>>()
            );
            for (at, state) in &got {
                assert!(*state == want[at], "{case}: the state at {at}");
            }
            assert_eq!(emitted != items, differs, "{case}: what it emits");
        }
    }
}
