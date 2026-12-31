//! The probe, as web/e2e/probe.spec.ts holds the web's: the reading beside the row under the
//! pointer, read from the answer held. Expected values come from the fixtures' own edges:
//! identify-swd's SWCLK starts high and falls at 376,719,436 ns, rises at 376,720,063 and falls
//! at 376,720,710 (crates/import/tests/saleae.rs), and its SWDIO rises at 376,846,682 and falls at
//! 376,851,176.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use egui::Pos2;
use escapement_tickwave_view::readouts::format_value;

use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, Kept, Shaping, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::{Gap, Ratio};
use escapement_tickwave_format::writer::{Bundle, Finish, WriteOptions, Writer};

use super::*;
use crate::{Flag, Reading, Window};
use escapement_tickwave_view::Drawn;
use escapement_tickwave_view::columns::State;
use escapement_tickwave_view::format::snapshot::Snapshot;
use escapement_tickwave_view::probe::AnalogAt;

/// A fixture of the web's, as the e2e tests open it.
fn file(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/fixtures")
        .join(name);
    std::fs::read(path).unwrap()
}

/// A graph of a recording's digital channels, lanes alone, over `window`, its answer landed.
fn lanes(name: &str, window: Range<i64>) -> (Harness<'static, Host>, Arc<Gate>) {
    lanes_kept(name, window, true)
}

/// `lanes`, keeping decoded data where `keep`, else reading through the gate every time.
fn lanes_kept(name: &str, window: Range<i64>, keep: bool) -> (Harness<'static, Host>, Arc<Gate>) {
    lanes_of(file(name), window, keep)
}

fn lanes_of(file: Vec<u8>, window: Range<i64>, keep: bool) -> (Harness<'static, Host>, Arc<Gate>) {
    let state = ViewState {
        window: Window::At(window.clone()),
        ..ViewState::default()
    };
    let (mut h, gate) = showing(file, state, keep);
    let n = viewer(&h).recording(|r| r.channels().len());
    let host = h.state_mut();
    (host.trace, host.flags, host.lanes) = (None, vec![], (0..n).collect());
    answered(&mut h, window);
    (h, gate)
}

/// The x of a tick's middle across the plot drawn.
fn x_of(h: &Harness<'_, Host>, tick: i64) -> f32 {
    let s = drawn(h);
    let (w, plot) = (s.window, s.layout.traced());
    plot.left()
        + ((tick as f64 + 0.5 - w.start as f64) / (w.end - w.start) as f64) as f32 * plot.width()
}

/// The pointer at `p`, a frame drawn with it there, and what the probe read.
fn point(h: &mut Harness<'_, Host>, p: Pos2) -> Option<Reading> {
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.step();
    drawn(h).reading
}

/// The pointer at `tick` in lane `lane`, and what the probe read there.
fn at(h: &mut Harness<'_, Host>, tick: i64, lane: usize) -> Option<Reading> {
    let p = Pos2::new(x_of(h, tick), lane_y(h, lane));
    point(h, p)
}

/// The middle of lane `i`.
fn lane_y(h: &Harness<'_, Host>, i: usize) -> f32 {
    drawn(h).layout.lanes[i].center().y
}

const NB: char = '\u{a0}';

fn lines(r: &Option<Reading>) -> Vec<String> {
    r.as_ref().map_or_else(Vec::new, |r| {
        r.lines.iter().map(|l| l.replace(NB, " ")).collect()
    })
}

#[test]
fn a_digital_pulse_reads_its_level_and_width_period_frequency_and_duty() {
    let (mut h, _gate) = lanes("identify-swd.tickwave", 376_719_200..376_721_000);
    let x = x_of(&h, 376_719_700);
    let y = lane_y(&h, 0);
    let r = point(&mut h, Pos2::new(x, y));
    assert_eq!(
        lines(&r),
        [
            "low 627 ns",
            "period 1.274 µs",
            "duty 50.78 %",
            "784.9 kHz",
            "1/width 1.595 MHz"
        ]
    );
    h.event(egui::Event::PointerGone);
    h.step();
    assert_eq!(drawn(&h).reading, None);
}

/// D at 1 GHz, each of its source's ticks lengthened to `stretch` of the axis's, `edges` in those
/// ticks, its data ending at `end`. No overview level is as fine as a column.
fn stretched(stretch: Ratio, edges: impl Iterator<Item = i64>, end: i64) -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let kept = Shaping::default().with_kept(Some(Kept { from: 0, to: end }));
    let channel = DeclaredChannel::new("D".into(), DeclaredKind::digital(false)).with_shaping(kept);
    let mut source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
    source.stretch = Some(stretch);
    let d = Declaration::new(timebase, vec![channel], vec![source]).with_overview_shift(30);
    let length = d.mapping(0).unwrap().axis(end).unwrap();
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    for t in edges {
        w.edge(0, t).unwrap();
    }
    let mut file = w.take_output();
    file.extend(w.finish(length, &[end], Finish::default()).unwrap().tail);
    file
}

/// A clock of 1,000 of its source's ticks, high for 250 from 1,000, stretched 100 ppm either way.
/// Slower, ticks 9,000, 9,250, 10,000 and 10,250 lie at 9,000, 9,250, 10,001 and 10,251, and the
/// period is 1,000.1 ns; faster, it is 999.9 ns.
#[test]
fn a_pulse_of_a_stretched_channel_reads_its_sources_ticks() {
    let clock = |ppm: u64| {
        let edges = (1..60).flat_map(|k| [1_000 * k, 1_000 * k + 250]);
        stretched(Ratio::new(ppm, 10_000).unwrap(), edges, 60_000)
    };
    let (mut h, _gate) = lanes_of(clock(10_001), 8_900..11_200, true);
    let slow = [
        "high 250 ns",
        "period 1.000 µs",
        "duty 25.0 %",
        "999.9 kHz",
        "1/width 4.00 MHz",
    ];
    assert_eq!(lines(&at(&mut h, 9_100, 0)), slow);
    // Its edges past the answer, found by a search.
    let window = 9_500..9_520;
    h.state_mut().state.window = Window::At(window.clone());
    answered(&mut h, window);
    assert_eq!(lines(&at(&mut h, 9_510, 0)), ["low", "measuring…"]);
    let read = until_read(&mut h, "measured", |l| l.len() == 5);
    let low = [
        "low 750 ns",
        "period 1.000 µs",
        "duty 25.0 %",
        "999.9 kHz",
        "1/width 1.333 MHz",
    ];
    assert_eq!(read, low);
    let (mut h, _gate) = lanes_of(clock(9_999), 8_900..11_200, true);
    let fast = [
        "high 250.0 ns",
        "period 999.9 ns",
        "duty 25.0 %",
        "1.000 MHz",
        "1/width 4.00 MHz",
    ];
    assert_eq!(lines(&at(&mut h, 9_100, 0)), fast);
}

/// High every other tick, each 3/2 of the axis's: half of every 3 ticks. On the axis its edges lie
/// at 1, 3, 4, 6, 7, high for 2 ticks and low for 1.
#[test]
fn a_crowded_pixel_of_a_stretched_channel_reads_its_edges_at_their_own_times() {
    let file = stretched(Ratio::new(3, 2).unwrap(), 1..200_000, 200_000);
    let (mut h, _gate) = lanes_of(file, 0..30, true);
    let columns = i64::from(viewer(&h).answer().unwrap().grid.count as u32 / 3);
    for per in [3, 30] {
        let window = 90_000..90_000 + per * columns;
        h.state_mut().state.window = Window::At(window.clone());
        let answer = answered(&mut h, window.clone());
        // More edges than columns, so the answer lists none: the column's own figures.
        let own = matches!(&answer.channels[0], Drawn::Digital { edges: None, .. });
        assert!(own && answer.grid.per == per as f64);
        let read = lines(&at(&mut h, window.start + 100 * per + per / 2, 0));
        let edges = format!("{} edges in {per} ns", per * 2 / 3);
        // Of 2 or 20 of the source's ticks: no tenth of a percent.
        assert_eq!(read, [edges.as_str(), "high 50 %", "zoom in to measure"]);
    }
}

/// The reading's box, as AccessKit gives it: the label naming the row, as verge's tests find it.
fn reading_rect(h: &Harness<'_, Host>, name: &str) -> Rect {
    use egui_kittest::kittest::Queryable;
    h.get_by_label_contains(&format!("{name}: ")).rect()
}

/// Steps at the pointer, ten seconds at most, until the reading is `done`.
fn until_read(
    h: &mut Harness<'_, Host>,
    what: &str,
    done: impl Fn(&[String]) -> bool,
) -> Vec<String> {
    let t = Instant::now();
    loop {
        h.step();
        let l = lines(&drawn(h).reading);
        if done(&l) {
            return l;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "{what}: {l:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Under a menu over the graph, the pointer reads nothing of the row there; past the menu's edge it
/// reads again.
#[test]
fn a_menu_over_the_graph_keeps_the_pointer_from_reading_it() {
    let (mut h, _gate) = lanes("identify-swd.tickwave", 376_719_200..376_721_000);
    let p = Pos2::new(x_of(&h, 376_719_700), lane_y(&h, 0));
    assert!(point(&mut h, p).is_some());
    h.state_mut().covered = Some(Rect::from_center_size(p, egui::vec2(60.0, 60.0)));
    // The menu is known to lie there from the frame after its first.
    h.step();
    assert!(point(&mut h, p).is_none());
    assert!(point(&mut h, p + egui::vec2(80.0, 0.0)).is_some());
}

/// A graph only as tall as its two lanes and the time axis has no room beside either for a
/// reading's lines: on one line, it goes over the axis and covers neither lane.
#[test]
fn a_reading_with_no_room_beside_its_lane_goes_over_the_axis_and_covers_no_lane() {
    // SWCLK, the upper lane: its low pulse from 376,719,436 to 376,720,063.
    let (mut h, _gate) = lanes("identify-swd.tickwave", 376_719_200..376_721_000);
    let layout = drawn(&h).layout;
    let (lanes, field) = (layout.lanes.clone(), layout.rect);
    let over_axis = |r: Rect| {
        assert!(
            r.top() >= lanes[1].bottom() && field.contains_rect(r),
            "{r:?} over the axis {:?}",
            layout.axis
        );
    };
    at(&mut h, 376_719_700, 0);
    let r = reading_rect(&h, "SWCLK");
    over_axis(r);
    // Centred under the pulse, from its start to the edge closing its period, within the plot.
    let middle = (x_of(&h, 376_719_436) + x_of(&h, 376_720_710)) / 2.0;
    let plot = layout.traced();
    let want = middle.clamp(
        plot.left() + r.width() / 2.0,
        plot.right() - r.width() / 2.0,
    );
    assert!(
        (r.center().x - want).abs() < 1.5,
        "{} against {want}",
        r.center().x
    );
    // SWDIO, the lower lane, its high pulse from 376,846,682 to 376,851,176.
    let window = 376_845_000..376_853_000;
    h.state_mut().state.window = Window::At(window.clone());
    answered(&mut h, window);
    let l = lines(&at(&mut h, 376_848_000, 1));
    assert!(l[0].starts_with("high 4.494 µs"), "{l:?}");
    over_axis(reading_rect(&h, "SWDIO"));
}

#[test]
fn a_pulse_whose_edges_lie_past_the_answer_is_measured_once_the_pointer_rests() {
    // 100 ns of SWDIO's 4.494 µs high pulse: its edges are far outside the answer.
    let (mut h, _gate) = lanes("identify-swd.tickwave", 376_848_000..376_848_100);
    let p = Pos2::new(x_of(&h, 376_848_050), lane_y(&h, 1));
    let r = point(&mut h, p);
    assert_eq!(lines(&r), ["high", "measuring…"]);
    assert!(r.unwrap().measuring);
    let read = until_read(&mut h, "measured", |l| {
        l.first().is_some_and(|l| l.starts_with("high 4.494 µs"))
    });
    assert!(read[1].starts_with("period "), "{read:?}");
    // Before SWCLK's first edge the pulse runs from the capture's start: no period to give.
    let window = 100_000_000..100_001_000;
    h.state_mut().state.window = Window::At(window.clone());
    answered(&mut h, window);
    let p = Pos2::new(x_of(&h, 100_000_500), lane_y(&h, 0));
    point(&mut h, p);
    let read = until_read(&mut h, "SWCLK measured", |l| {
        l.first().is_some_and(|l| l != "high")
    });
    assert_eq!(read, ["high at least 376.719436 ms"]);
}

#[test]
fn a_pulse_measuring_goes_on_as_the_pointer_moves_within_it_and_once_measured_reads_at_once() {
    let (mut h, _gate) = lanes("identify-swd.tickwave", 376_848_000..376_848_100);
    let y = lane_y(&h, 1);
    let x0 = x_of(&h, 376_848_020);
    // A step every frame, under the 150 ms rest: still within the one pulse, the rest goes on.
    let mut seen = Vec::new();
    for i in 0..40 {
        seen = lines(&point(&mut h, Pos2::new(x0 + (i % 20) as f32 * 2.0, y)));
        if seen.first().is_some_and(|l| l.starts_with("high 4.494 µs")) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(seen[0].starts_with("high 4.494 µs"), "{seen:?}");
    let runs = viewer(&h).measure_runs();
    // Elsewhere in the same pulse it reads at once, measuring nothing more.
    let p = Pos2::new(x_of(&h, 376_848_080), y);
    let r = point(&mut h, p);
    assert!(lines(&r)[0].starts_with("high 4.494 µs"), "{r:?}");
    assert_eq!(viewer(&h).measure_runs(), runs);
}

#[test]
fn zoomed_out_a_pixel_with_several_edges_reads_their_count_and_its_time_high() {
    let (mut h, _gate) = lanes("identify-swd.tickwave", 0..523_583_070);
    for i in 0..2 {
        let l = lines(&at(&mut h, 380_000_000, i));
        assert_eq!(l.len(), 3, "lane {i}: {l:?}");
        assert!(
            l[0].contains(" edges in ")
                && l[1].starts_with("high ")
                && l[2] == "zoom in to measure",
            "lane {i}: {l:?}"
        );
    }
}

#[test]
fn zoomed_out_over_an_overview_a_crowded_pixel_reads_its_buckets_bounds() {
    // The JTAG capture's whole view draws each channel from its 2^16 level, a few buckets a
    // column; 475 ms is in its busiest stretch.
    let (mut h, _gate) = lanes("identify-jtag.tickwave", 0..1_000_000_000);
    let n = drawn(&h).layout.lanes.len();
    let mut dense = Vec::new();
    for i in 0..n {
        let l = lines(&at(&mut h, 475_000_000, i));
        if l.last().is_some_and(|l| l == "zoom in to measure") {
            dense.push(l);
        }
    }
    assert!(!dense.is_empty());
    for l in &dense {
        assert!(l[0].contains(" edges in "), "{l:?}");
        assert!(
            l[1].starts_with("high under ")
                || l[1].starts_with("high over ")
                || l[1].contains(" to "),
            "{l:?}"
        );
    }
}

#[test]
fn a_channel_known_only_from_part_way_reads_from_there() {
    // crates/format/examples/gaps.rs: A, the upper lane, is not known until 300 µs, high there,
    // and falls at 400 µs; B, the lower lane, is high from 100 to 200 µs.
    let (mut h, _gate) = lanes("leading-gap.tickwave", 0..1_000_000);
    assert_eq!(at(&mut h, 150_000, 0), None, "A is not known yet");
    let b = lines(&at(&mut h, 150_000, 1));
    assert!(b[0].starts_with("high 100.000 µs"), "{b:?}");
    let a = lines(&at(&mut h, 350_000, 0));
    assert!(a[0].starts_with("high at least 100.000 µs"), "{a:?}");
}

/// An energy capture shown over `window`, its trace I, its flag under_range, its lanes DIO0 to
/// DIO3, its answer landed.
fn energy(cap: Capture, window: Range<i64>) -> (Harness<'static, Host>, Arc<Gate>) {
    let state = ViewState {
        window: Window::At(window.clone()),
        ..ViewState::default()
    };
    let (mut h, gate) = showing(cap.write(), state, true);
    answered(&mut h, window);
    (h, gate)
}

/// The pointer at `tick` in the trace's row, `up` of its height from its bottom.
fn trace_at(h: &mut Harness<'_, Host>, tick: i64, up: f32) -> Option<Reading> {
    let plot = drawn(h).layout.traced();
    let p = Pos2::new(x_of(h, tick), plot.bottom() - up * plot.height());
    point(h, p)
}

#[test]
fn an_analog_row_reads_one_samples_value_and_zoomed_out_the_range_its_pixel_draws() {
    let (mut h, _gate) = energy(
        Capture::new(1000, 20_000, noisy),
        4 * SECOND..4 * SECOND + 50 * MS,
    );
    // Pair 4,025 at 4.025 s: 340,000 nA and its noise, 2,654,435,761 × 4025 >> 24 of a byte.
    let code = noisy(4025);
    let want = format_value(code as f64 / 1e9, Some(1e-9), "A", Some(4)).unwrap();
    let r = trace_at(&mut h, 4025 * MS, 0.5);
    assert_eq!(r.map(|r| r.lines), Some(vec![want]));
    // The whole 20 s in about a thousand columns: a pixel draws both levels' range.
    h.state_mut().state.window = Window::At(0..20 * SECOND);
    answered(&mut h, 0..20 * SECOND);
    let l = lines(&trace_at(&mut h, 10 * SECOND, 0.5));
    assert!(
        l.len() == 1 && l[0].contains(" to ") && l[0].ends_with('A'),
        "{l:?}"
    );
}

/// 340.000 µA and 340.010 µA in turn: alike to the channel's four significant digits.
fn alike(i: u64) -> u64 {
    340_000 + (i % 2) * 10
}

#[test]
fn a_range_whose_ends_read_alike_reads_as_one_value() {
    let (mut h, _gate) = energy(Capture::new(1000, 20_000, alike), 0..20 * SECOND);
    let l = lines(&trace_at(&mut h, 10 * SECOND, 0.5));
    assert_eq!(l, ["340.0 µA"]);
}

#[test]
fn an_analog_row_reads_unmeasured_over_lost_samples() {
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.lost = std::iter::once(4020..4030).collect();
    let (mut h, _gate) = energy(cap, 4 * SECOND..4 * SECOND + 50 * MS);
    assert_eq!(lines(&trace_at(&mut h, 4025 * MS, 0.5)), ["unmeasured"]);
    assert_ne!(lines(&trace_at(&mut h, 4035 * MS, 0.5)), ["unmeasured"]);
}

#[test]
fn a_flagged_sample_reads_the_hosts_word_under_its_value_and_a_range_over_any_flagged_one() {
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.under = |i| i % 10 == 3;
    let (mut h, _gate) = energy(cap, 4 * SECOND..4 * SECOND + 50 * MS);
    h.state_mut().flags[0].word = Some("under range");
    let flagged = lines(&trace_at(&mut h, 4023 * MS, 0.5));
    assert_eq!(flagged.len(), 2, "{flagged:?}");
    assert_eq!(flagged[1], "under range");
    assert_eq!(lines(&trace_at(&mut h, 4025 * MS, 0.5)).len(), 1);
    // Without the host's word, no line: nothing in the recording names what the flag means.
    h.state_mut().flags[0].word = None;
    assert_eq!(lines(&trace_at(&mut h, 4023 * MS, 0.5)).len(), 1);
    // Zoomed out to two pairs a column: a column holding a flagged sample reads the word.
    let w = 4 * SECOND..4 * SECOND + 2 * drawn(&h).layout.traced().width() as i64 * MS;
    h.state_mut().flags[0].word = Some("under range");
    h.state_mut().state.window = Window::At(w.clone());
    answered(&mut h, w);
    let l = lines(&trace_at(&mut h, 4023 * MS, 0.5));
    assert!(
        l.len() == 2 && l[0].contains(" to ") && l[1] == "under range",
        "{l:?}"
    );
}

/// Every twentieth pair from the 13th over 1 mA, which DIO3 marks.
fn spiked(i: u64) -> u64 {
    if i % 20 == 13 { 2_000_000 } else { 340_000 }
}

#[test]
fn each_trace_reads_the_word_of_its_own_flag() {
    let mut cap = Capture::new(1000, 20_000, spiked);
    (cap.dio, cap.under) = (true, |i| i % 20 == 3);
    let window = 4 * SECOND..4 * SECOND + 50 * MS;
    let (mut h, _gate) = showing(
        cap.write(),
        ViewState {
            window: Window::At(window.clone()),
            ..ViewState::default()
        },
        true,
    );
    let flag = |trace, channel, word| Flag {
        trace,
        channel,
        word: Some(word),
    };
    // No lane shows, so the flags' columns come to the answer for the probe alone.
    h.state_mut().lanes.clear();
    let power = viewer(&h).recording(|r| r.channel("P").unwrap());
    h.state_mut().traces = [0, I, power].map(TraceState::new).into();
    h.state_mut().flags = vec![flag(I, UNDER, "under range"), flag(0, DIO3, "clipped")];
    answered(&mut h, window);
    let said = |h: &mut Harness<'_, Host>, i: usize, tick: i64| {
        let p = Pos2::new(x_of(h, tick), drawn(h).layout.traces[i].center().y);
        lines(&point(h, p)).split_off(1)
    };
    // V, I and P, over a sample under range, one of the spikes, and one neither marks.
    let samples = [4023, 4033, 4028].map(|ms| ms * MS);
    let words = |h: &mut Harness<'_, Host>| [0, 1, 2].map(|i| samples.map(|t| said(h, i, t)));
    let (none, under, clipped) = (vec![], vec!["under range"], vec!["clipped"]);
    let each = [
        [none.clone(), clipped.clone(), none.clone()],
        [under.clone(), none.clone(), none.clone()],
        [none.clone(), none.clone(), none.clone()],
    ];
    assert_eq!(words(&mut h), each);
    // Two pairs a column, where the word comes from the flag's columns.
    let w = 4 * SECOND..4 * SECOND + 2 * drawn(&h).layout.traced().width() as i64 * MS;
    h.state_mut().state.window = Window::At(w.clone());
    answered(&mut h, w);
    assert_eq!(words(&mut h), each);
}

#[test]
fn a_pulse_at_a_gap_of_lost_edges_reads_at_least_up_to_it_and_the_gap_reads_edges_lost() {
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.dio = true;
    // DIO3's edges lost from 4,025.5 to 4,045.5 ms: the high from 4,020 ms meets none of it, the
    // low from 4,022 runs into it.
    cap.dio_gaps = std::iter::once(4_025_500..4_045_500).collect();
    let (mut h, _gate) = energy(cap, 4 * SECOND..4 * SECOND + 60 * MS);
    assert_eq!(lines(&at(&mut h, 4030 * MS, 3)), ["edges lost"]);
    let l = lines(&at(&mut h, 4024 * MS, 3));
    assert_eq!(l, ["low at least 3.500 ms", "edges lost after"]);
    // Past the gap DIO3 is low until 4,050 ms: from the gap's end, 4.5 ms.
    let l = lines(&at(&mut h, 4047 * MS, 3));
    assert_eq!(l, ["low at least 4.500 ms", "edges lost before"]);
    let l = lines(&at(&mut h, 4050 * MS, 3));
    assert!(
        l[0].starts_with("high 2.000 ms") || l[0].starts_with("low "),
        "{l:?}"
    );
    // The low running into the gap, zoomed in past its edges: measured, the gap says so too.
    let window = 4_023_000..4_023_100;
    h.state_mut().state.window = Window::At(window.clone());
    answered(&mut h, window);
    assert!(at(&mut h, 4_023_050, 3).is_some_and(|r| r.measuring));
    let l = until_read(&mut h, "measured", |l| {
        l.first().is_some_and(|l| l != "low")
    });
    assert_eq!(l, ["low at least 3.500 ms", "edges lost after"]);
}

#[test]
fn a_pulse_measured_to_a_gap_of_lost_edges_doesnt_read_past_the_gap() {
    // DIO3's edges lost from 4,025.5 to 4,045.5 ms: the low from 4,022 ms runs into the gap, and
    // past it DIO3 is low again, from the gap's end to 4,050 ms.
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.dio = true;
    cap.dio_gaps = std::iter::once(4_025_500..4_045_500).collect();
    let window = 4_023_000..4_023_100;
    let (mut h, _gate) = energy(cap, window);
    assert!(at(&mut h, 4_023_050, 3).is_some_and(|r| r.measuring));
    let l = until_read(&mut h, "measured", |l| {
        l.first().is_some_and(|l| l != "low")
    });
    assert_eq!(l, ["low at least 3.500 ms", "edges lost after"]);
    let window = 4_047_000..4_047_100;
    h.state_mut().state.window = Window::At(window.clone());
    answered(&mut h, window);
    let r = at(&mut h, 4_047_050, 3).expect("a reading");
    assert!(r.measuring, "not the pulse before the gap: {:?}", r.lines);
    let l = until_read(&mut h, "measured", |l| {
        l.first().is_some_and(|l| l != "low")
    });
    assert_eq!(l, ["low at least 4.500 ms", "edges lost before"]);
    // Back before the gap: not the pulse past it.
    let window = 4_023_000..4_023_100;
    h.state_mut().state.window = Window::At(window.clone());
    answered(&mut h, window);
    let r = at(&mut h, 4_023_050, 3).expect("a reading");
    assert!(r.measuring, "not the pulse past the gap: {:?}", r.lines);
}

#[test]
fn a_pointer_outside_the_data_its_column_holds_measures_nothing() {
    // D is known from 1,004,000 ns, high, to a loss from 1,100,000 to 9,000,000, and high again to
    // 9,500,000. A column of the whole is about 10,000 ns.
    const LENGTH: i64 = 10_000_000;
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let channel = |name: &str, from, to, high| {
        let kept = Shaping::default().with_kept(Some(Kept { from, to }));
        DeclaredChannel::new(name.into(), DeclaredKind::digital(high)).with_shaping(kept)
    };
    let channels = vec![
        channel("D", 1_004_000, 9_500_000, true),
        channel("E", 0, LENGTH, false),
    ];
    let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
    let d = Declaration::new(timebase, channels, vec![source]).with_overview_shift(10);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    let gap = Gap {
        from: 1_100_000,
        to: 9_000_000,
        level: true,
    };
    w.gap(0, gap).unwrap();
    let mut file = w.take_output();
    let ends = [9_500_000, LENGTH];
    file.extend(w.finish(LENGTH, &ends, Finish::default()).unwrap().tail);
    let (mut h, _gate) = lanes_of(file, 0..LENGTH, true);
    let per = LENGTH / drawn(&h).layout.traced().width() as i64;
    let outside = 1_004_000 / per * per + per / 4;
    assert!((outside - per / 4..1_004_000).contains(&outside), "{per}");
    let r = at(&mut h, outside, 0).expect("the column holds data");
    assert!(r.measuring && r.tick < 1_004_000, "{r:?}");
    let l = until_read(&mut h, "failed", |l| l.len() == 1);
    assert_eq!(l, ["high"]);
    // Each span its own pulse, before the loss and after it.
    for (tick, want) in [
        (1_050_000, ["high at least 96.000 µs", "edges lost after"]),
        (9_300_000, ["high at least 500.000 µs", "edges lost before"]),
    ] {
        assert!(at(&mut h, tick, 0).is_some_and(|r| r.measuring), "{tick}");
        let l = until_read(&mut h, "measured", |l| {
            l.first().is_some_and(|l| l != "high")
        });
        assert_eq!(l, want);
    }
}

/// The line segments of `colour` a frame painted inside `clip`.
fn segments_of(h: &Harness<'_, Host>, clip: Rect, colour: egui::Color32) -> Vec<[Pos2; 2]> {
    shapes(h)
        .into_iter()
        .filter_map(|c| match c.shape {
            Shape::LineSegment { points, stroke } if stroke.color == colour => Some(points),
            _ => None,
        })
        .filter(|[a, b]| clip.contains(*a) && clip.contains(*b))
        .collect()
}

#[test]
fn a_measured_pulse_is_marked_on_its_lane_from_edge_to_edge_and_over_its_period() {
    let (mut h, _gate) = lanes("identify-swd.tickwave", 376_719_200..376_721_000);
    let lane = drawn(&h).layout.lanes[0];
    at(&mut h, 376_719_700, 0);
    let marks: Vec<[Pos2; 2]> = segments_of(&h, lane, palette().ink)
        .into_iter()
        .filter(|[a, b]| a.y == b.y)
        .collect();
    let (start, end, next) = (
        x_of(&h, 376_719_436),
        x_of(&h, 376_720_063),
        x_of(&h, 376_720_710),
    );
    // The low pulse's span near the low level, from edge to edge; its period's near the high.
    let span = |a: f32, b: f32| {
        marks
            .iter()
            .find(|[p, q]| (p.x - a).abs() < 2.0 && (q.x - b).abs() < 2.0)
            .copied()
    };
    let width = span(start, end).expect("the width's span");
    let period = span(start, next).expect("the period's span");
    assert!(width[0].y > period[0].y, "{width:?} under {period:?}");
    // Each 3 points inside its level, as drawn: the width's over the low line, the period's under
    // the high one, as the web's sit.
    let levels = vertices_of(&h, lane, palette().trace.unwrap());
    let mean = |upper: bool| {
        let ys: Vec<f32> = (levels.iter().map(|v| v.y))
            .filter(|&y| (y < lane.center().y) == upper)
            .collect();
        ys.iter().sum::<f32>() / ys.len() as f32
    };
    let (high, low) = (mean(true), mean(false));
    assert!(
        (width[0].y - (low - 3.0)).abs() < 0.5 && (period[0].y - (high + 3.0)).abs() < 0.5,
        "the width's span at {}, the low line at {low}; the period's at {}, the high line at {high}",
        width[0].y,
        period[0].y
    );
    // Gone with the pointer.
    h.event(egui::Event::PointerGone);
    h.step();
    assert!(
        segments_of(&h, lane, palette().ink)
            .iter()
            .all(|[a, b]| a.y != b.y || (a.x - start).abs() > 2.0)
    );
}

#[test]
fn with_the_probe_off_nothing_is_read_drawn_or_named_and_the_graph_keeps_its_rect() {
    let (mut h, _gate) = lanes("identify-swd.tickwave", 376_719_200..376_721_000);
    at(&mut h, 376_719_700, 0);
    let (on, rows) = (drawn(&h).layout.rect, drawn(&h).layout.rows());
    assert!(drawn(&h).reading.is_some());
    assert!(
        !rects_of(&h, rows, palette().wash).is_empty(),
        "the row is washed"
    );
    h.state_mut().probe = false;
    let r = at(&mut h, 376_719_700, 0);
    assert_eq!(r, None);
    assert_eq!(drawn(&h).layout.rect, on);
    assert!(rects_of(&h, rows, palette().wash).is_empty());
    use egui_kittest::kittest::Queryable;
    assert!(h.query_by_label_contains("SWCLK: ").is_none());
    // Nor is a marker under the pointer lit, though its tooltip shows.
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.markers = vec![(4_025 * MS, 7, "breakpoint".into())];
    let (mut h, _gate) = energy(cap, 4 * SECOND..4 * SECOND + 50 * MS);
    h.state_mut().probe = false;
    let plot = drawn(&h).layout.traced();
    let p = Pos2::new(x_of(&h, 4_025 * MS) + 1.0, plot.center().y);
    point(&mut h, p);
    assert!(
        rects_of(&h, plot, palette().wash).is_empty(),
        "no marker lit"
    );
}

#[test]
fn the_reading_hides_while_a_drag_sets_both_cursors() {
    let (mut h, _gate) = lanes("identify-swd.tickwave", 376_719_200..376_721_000);
    h.state_mut().cursors = Some(crate::Cursors::default());
    h.run_steps(2);
    assert!(at(&mut h, 376_719_700, 0).is_some());
    let from = Pos2::new(x_of(&h, 376_719_700), lane_y(&h, 0));
    let mut during = None;
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    drag_with(&mut h, from, egui::vec2(40.0, 0.0), 3, |h| {
        during = Some(drawn(h).reading)
    });
    assert_eq!(during, Some(None), "hidden while the drag holds the graph");
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    assert!(stretch(&h).is_some());
    h.step();
    assert!(drawn(&h).reading.is_some(), "read again once it ends");
}

#[test]
fn a_pan_hides_the_reading_while_it_holds_the_graph() {
    let (mut h, _gate) = lanes("identify-swd.tickwave", 376_719_200..376_721_000);
    assert!(at(&mut h, 376_719_700, 0).is_some());
    let from = Pos2::new(x_of(&h, 376_719_700), lane_y(&h, 0));
    let mut during = None;
    drag_with(&mut h, from, egui::vec2(-40.0, 0.0), 3, |h| {
        during = Some(drawn(h).reading)
    });
    assert_eq!(during, Some(None));
}

#[test]
fn an_ease_under_a_still_pointer_reads_the_tick_under_it_in_every_frame() {
    let (mut h, _gate) = lanes("identify-swd.tickwave", 376_719_200..376_721_000);
    h.state_mut().motion = true;
    let p = Pos2::new(x_of(&h, 376_719_700), lane_y(&h, 0));
    point(&mut h, p);
    h.event(egui::Event::Zoom(1.5));
    let mut frames = 0;
    for _ in 0..20 {
        h.step();
        let s = drawn(&h);
        let tick = (s.window.start as f64
            + f64::from(p.x - s.layout.traced().left()) * (s.window.end - s.window.start) as f64
                / f64::from(s.layout.traced().width()))
        .floor() as i64;
        if let Some(r) = &s.reading {
            assert_eq!(r.tick, tick, "frame {frames}: {:?}", s.window);
            frames += 1;
        }
    }
    assert!(frames > 5, "{frames} frames read");
}

/// `window` answered with the pointer off the plot: what rests there meanwhile would be measured before
/// the gate closes.
fn pointed_away(h: &mut Harness<'_, Host>, window: Range<i64>) {
    h.event(egui::Event::PointerGone);
    h.state_mut().state.window = Window::At(window.clone());
    answered(h, window);
}

/// A measurement held at its first read: the rest's ask, the gate closed on it.
fn held_measuring(h: &mut Harness<'_, Host>, gate: &Gate, p: Pos2) {
    // Before the pointer comes, or a quick measurement is through the gate as it closes.
    gate.close();
    point(h, p);
    let t = Instant::now();
    while gate.holding() == 0 {
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "no measurement asked"
        );
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(drawn(h).reading.is_some_and(|r| r.measuring));
}

#[test]
fn a_measurement_landing_mid_drag_mid_ease_or_after_the_pointer_left_draws_nothing_stale() {
    // 100 ns of SWDIO's 4.494 µs high pulse, its edges past the answer.
    let window = 376_848_000..376_848_100;
    let (mut h, gate) = lanes_kept("identify-swd.tickwave", window.clone(), false);
    let p = Pos2::new(x_of(&h, 376_848_050), lane_y(&h, 1));
    // Mid-drag: hidden while the drag holds the graph, whatever lands.
    held_measuring(&mut h, &gate, p);
    let mut seen = Vec::new();
    drag_with(&mut h, p, egui::vec2(-30.0, 0.0), 6, |h| {
        gate.open();
        for _ in 0..30 {
            h.step();
            seen.push(drawn(h).reading);
            std::thread::sleep(Duration::from_millis(2));
        }
    });
    assert!(seen.iter().all(Option::is_none), "{seen:?}");
    // Mid-ease: each frame reads the tick under the pointer, the measured pulse only where it
    // holds that tick.
    pointed_away(&mut h, window);
    h.state_mut().motion = true;
    held_measuring(&mut h, &gate, p);
    h.event(egui::Event::Zoom(1.2));
    gate.open();
    for _ in 0..20 {
        h.step();
        let s = drawn(&h);
        if let Some(r) = &s.reading {
            let tick = (s.window.start as f64
                + f64::from(p.x - s.layout.traced().left())
                    * (s.window.end - s.window.start) as f64
                    / f64::from(s.layout.traced().width()))
            .floor() as i64;
            assert_eq!(r.tick, tick);
            assert!(
                r.measuring || (376_846_682..376_851_176).contains(&r.tick),
                "{r:?}"
            );
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    // After the pointer left: nothing.
    h.state_mut().motion = false;
    pointed_away(&mut h, 376_852_000..376_852_100);
    let q = Pos2::new(x_of(&h, 376_852_050), lane_y(&h, 1));
    held_measuring(&mut h, &gate, q);
    let (ask, runs) = (viewer(&h).measure_asks(), viewer(&h).measure_runs());
    h.event(egui::Event::PointerGone);
    h.step();
    gate.open();
    for _ in 0..30 {
        h.step();
        assert_eq!(drawn(&h).reading, None);
        std::thread::sleep(Duration::from_millis(2));
    }
    stepped(&mut h, "the measurement ended", |h| {
        viewer(h).measure_runs() > runs
    });
    assert_ne!(
        viewer(&h).measure_landed().map(|l| l.0),
        Some(ask),
        "cancelled, it lands nothing"
    );
}

/// DIO3 high for 1.5 s and low for 1.5 s: the current above 1 mA while high.
fn slow(i: u64) -> u64 {
    if (i / 1500) % 2 == 1 {
        3_000_000
    } else {
        350_000
    }
}

/// A live harness at `window` over a recording written to `snapshot`, its answer to `end` landed.
fn live_at(
    live: &super::live::Live,
    snapshot: Snapshot,
    window: Window,
    end: i64,
) -> Harness<'static, Host> {
    let mut h = harness(ViewState {
        window,
        ..ViewState::default()
    });
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    stepped(&mut h, "the first answer", |h| {
        viewer(h)
            .answer()
            .is_some_and(|a| a.extent.as_ref().is_some_and(|e| e.end == end))
            && !viewer(h).busy()
    });
    h
}

/// The tick under `p` in the window the last frame drew.
fn tick_at(h: &Harness<'_, Host>, p: Pos2) -> i64 {
    let s = drawn(h);
    (s.window.start as f64
        + f64::from(p.x - s.layout.traced().left()) * (s.window.end - s.window.start) as f64
            / f64::from(s.layout.traced().width()))
    .floor() as i64
}

#[test]
fn following_a_live_recording_under_a_still_pointer_reads_each_frame_and_measures_a_slow_pulse() {
    let mut cap = Capture::new(1000, 60_000, slow);
    cap.dio = true;
    let mut live = super::live::Live::new(cap);
    let snapshot = live.write(10_000);
    let mut h = live_at(
        &live,
        snapshot,
        Window::Follow { span: 100 * MS },
        10 * SECOND,
    );
    let plot = drawn(&h).layout.traced();
    let p = Pos2::new(plot.center().x, lane_y(&h, 3));
    point(&mut h, p);
    // A snapshot of 10 pairs a frame: the window follows under the still pointer.
    let mut pairs = 10_000;
    let (mut measured, mut at_least) = (false, false);
    for _ in 0..200 {
        pairs += 10;
        viewer(&h).update(live.write(pairs));
        h.step();
        let Some(r) = drawn(&h).reading else { continue };
        assert_eq!(r.tick, tick_at(&h, p), "the reading is of the frame drawn");
        let first = r.lines[0].replace(NB, " ");
        measured |= !r.measuring;
        at_least |= first.starts_with("low at least ");
        if measured && at_least {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        measured && at_least,
        "a slow pulse is measured, its end not yet recorded"
    );
}

#[test]
fn following_a_narrow_window_a_still_pointer_rests_though_the_tick_it_rested_on_leaves_the_answer()
{
    let mut cap = Capture::new(1000, 60_000, slow);
    cap.dio = true;
    let mut live = super::live::Live::new(cap);
    let snapshot = live.write(10_000);
    // 20 ms followed, 10 ms of pairs a frame: the answer moves past the tick a rest starts on
    // before the rest is out.
    let mut h = live_at(
        &live,
        snapshot,
        Window::Follow { span: 20 * MS },
        10 * SECOND,
    );
    let plot = drawn(&h).layout.traced();
    let p = Pos2::new(plot.center().x, lane_y(&h, 3));
    assert!(point(&mut h, p).is_some_and(|r| r.measuring));
    let mut pairs = 10_000;
    for frame in 0.. {
        pairs += 10;
        viewer(&h).update(live.write(pairs));
        // Each frame has its snapshot, however long that takes.
        super::until("the snapshot is in", || !viewer(&h).busy());
        h.step();
        if drawn(&h).reading.is_some_and(|r| !r.measuring) {
            break;
        }
        assert!(frame < 100, "measured under a still pointer");
    }
    let r = drawn(&h).reading.unwrap();
    // Past 10.5 s DIO3 is high from an edge in the answer, which reads at once.
    let l = lines(&Some(r));
    assert!(
        l[0].starts_with("low at least "),
        "measured before the pulse under the pointer ends: {l:?}"
    );
}

#[test]
fn a_rest_is_measured_while_snapshots_keep_coming_and_a_follow_up_landing_neither_drops_nor_repeats_it()
 {
    let mut cap = Capture::new(1000, 60_000, slow);
    cap.dio = true;
    let mut live = super::live::Live::new(cap);
    let snapshot = live.write(13_000);
    // A window of its own, asked again after every snapshot: the low pulse from 9 s to 10.5 s
    // is under the pointer, its edges and the one closing its period, at 12 s, past the answer.
    let window = 9_500 * MS..9_600 * MS;
    let mut h = live_at(&live, snapshot, Window::At(window.clone()), 13 * SECOND);
    let p = Pos2::new(x_of(&h, 9_550 * MS), lane_y(&h, 3));
    assert!(point(&mut h, p).is_some_and(|r| r.measuring));
    let snapshots = viewer(&h).snapshots();
    let mut pairs = 13_000;
    let mut frame = |h: &mut Harness<'_, Host>| {
        pairs += 10;
        viewer(h).update(live.write(pairs));
        h.step();
        std::thread::sleep(Duration::from_millis(2));
        drawn(h).reading.expect("a reading every frame")
    };
    let mut frames = 0;
    while frame(&mut h).measuring {
        frames += 1;
        assert!(frames < 300, "measured while snapshots keep coming");
    }
    let r = drawn(&h).reading.unwrap();
    assert_eq!(lines(&Some(r.clone()))[0], "low 1.500000 s");
    let runs = viewer(&h).measure_runs();
    for _ in 0..30 {
        assert_eq!(
            frame(&mut h).lines,
            r.lines,
            "neither dropped nor read again"
        );
    }
    assert_eq!(viewer(&h).measure_runs(), runs, "not measured again");
    // The snapshots went on: a frame's may replace one not yet applied, but the last is applied.
    assert!(viewer(&h).snapshots() > snapshots, "the snapshots went on");
    let end = pairs as i64 * MS;
    stepped(&mut h, "the last snapshot applied", |h| {
        !viewer(h).busy()
            && (viewer(h).answer()).is_some_and(|a| a.extent.as_ref().is_some_and(|e| e.end == end))
    });
}

#[test]
fn written_as_verge_writes_a_pulse_whose_end_isnt_known_reads_at_least_and_a_channel_from_part_way()
{
    let mut cap = Capture::new(1000, 60_000, slow);
    cap.dio = true;
    cap.promise_with_items = false;
    // DIO3 known only from 300 ms, where a message starts.
    cap.dio_gaps = std::iter::once(0..300 * MS).collect();
    let mut live = super::live::Live::new(cap);
    let snapshot = live.messages(10_000, 10);
    // No flush after the last message: the last pair's time is a tick.
    let end = 9_999 * MS + 1;
    let mut h = live_at(&live, snapshot, Window::Follow { span: 100 * MS }, end);
    let plot = drawn(&h).layout.traced();
    let p = Pos2::new(plot.center().x, lane_y(&h, 3));
    point(&mut h, p);
    let l = until_read(&mut h, "measured", |l| {
        l.first().is_some_and(|l| l != "low")
    });
    assert!(l[0].starts_with("low at least "), "{l:?}");
    // From 300 ms, where DIO3 is first known, low to 1.5 s.
    let window = 250 * MS..450 * MS;
    h.state_mut().state.window = Window::At(window.clone());
    answered(&mut h, window);
    let p = Pos2::new(x_of(&h, 350 * MS), lane_y(&h, 3));
    point(&mut h, p);
    let l = until_read(&mut h, "measured from part way", |l| {
        l.first().is_some_and(|l| l != "low")
    });
    assert_eq!(l[0], "low at least 1.200000 s");
}

#[test]
fn in_a_tall_row_the_reading_sits_beside_the_pointer_at_its_height_clear_of_the_trace() {
    let (mut h, _gate) = energy(
        Capture::new(1000, 20_000, noisy),
        4 * SECOND..4 * SECOND + 50 * MS,
    );
    let plot = drawn(&h).layout.traced();
    let trace = palette().trace.unwrap();
    for (tick, up) in [
        (4025 * MS, 0.5),
        (4012 * MS, 0.9),
        (4021 * MS, 0.15),
        (4023 * MS, 0.45),
    ] {
        let p = Pos2::new(x_of(&h, tick), plot.bottom() - up * plot.height());
        point(&mut h, p);
        let r = reading_rect(&h, "I");
        assert!(plot.contains_rect(r), "{r:?} in {plot:?}");
        assert!(r.right() <= p.x || r.left() >= p.x, "{r:?} beside {p:?}");
        if tick == 4023 * MS {
            // Halfway up, a millisecond past the pulse from 4,020 to 4,022 ms: to the left its
            // edges cross the pointer's height, to the right the trace keeps low. The nearer
            // place clear of it is to the right, at the pointer's height.
            assert!(
                r.left() >= p.x && (r.center().y - p.y).abs() < 1.0,
                "{r:?} right of {p:?}, at its height"
            );
        }
        let inside: Vec<Pos2> = vertices_of(&h, plot, trace)
            .into_iter()
            .filter(|v| r.shrink(1.0).contains(*v))
            .collect();
        assert!(
            inside.is_empty(),
            "{tick}: the trace under the reading {inside:?}"
        );
    }
}

/// Where the label `words` lies in the last frame.
fn label_of(h: &Harness<'_, Host>, words: &str) -> Rect {
    (texts(h).into_iter())
        .find(|(t, _)| t == words)
        .unwrap_or_else(|| panic!("{words} drawn"))
        .1
}

/// What the pointer reads of a note: the tooltips that say a time and a note's words.
fn note_said(h: &Harness<'_, Host>) -> Vec<String> {
    (texts(h).into_iter())
        .map(|(t, _)| t)
        .filter(|t| t.contains("\u{a0}s · ") || t.contains("\u{a0}µs · "))
        .collect()
}

#[test]
fn a_notes_tooltip_reads_to_the_finest_sources_tick() {
    // Sources at 1 GHz and 96 MHz on an axis of 12 GHz, and a marker at 10.00058 µs.
    let source = |hz| {
        let hz = Ratio::integer(hz).unwrap();
        SourceHeader::new(SourceFormat::Other("test".into()), hz)
    };
    let channel = |name: &str, source, to| {
        let kept = Shaping::default().with_kept(Some(Kept { from: 0, to }));
        DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
            .with_source(source)
            .with_shaping(kept)
    };
    let d = Declaration::new(
        Ratio::integer(12_000_000_000).unwrap(),
        vec![channel("D", 0, 40_000), channel("E", 1, 3_840)],
        vec![source(1_000_000_000), source(96_000_000)],
    );
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    marker(&mut w, &(120_007, 1, "one".into()));
    let mut file = w.take_output();
    let finish = Finish::default().with_bundle(Some(Bundle::generated("test".into())));
    file.extend(w.finish(480_000, &[40_000, 3_840], finish).unwrap().tail);
    let (mut h, _gate) = lanes_of(file, 0..480_000, true);
    let on = label_of(&h, "1 one").center();
    h.event(egui::Event::PointerMoved(on));
    for _ in 0..60 {
        h.step();
    }
    assert_eq!(note_said(&h), ["10.001\u{a0}µs · 1 one"]);
}

/// A note's text, which its label leaves out, is said under its time and label.
#[test]
fn a_notes_tooltip_gives_its_text() {
    let note = r#"
[[annotation]]
id = "held"
start = "5 s"
end = "5.2 s"
label = "held"
text = """
The sensor holds the clock.
The master waits."""
"#;
    let mut h = super::notes::annotated(&fixture(), note, 4 * SECOND..6 * SECOND);
    h.event(egui::Event::PointerMoved(label_of(&h, "held").center()));
    for _ in 0..60 {
        h.step();
    }
    assert_eq!(
        note_said(&h),
        [
            "5.000000\u{a0}s to 5.200000\u{a0}s · held\nThe sensor holds the clock.\nThe master waits."
        ]
    );
}

#[test]
fn the_note_under_the_pointer_is_washed_the_one_its_tooltip_names() {
    let mut cap = Capture::new(1000, 20_000, noisy);
    // Two markers 0.1 ms apart, under a point at this zoom: in sub-lanes of their own.
    cap.markers = vec![
        (4_025 * MS, 7, "breakpoint".into()),
        (4_025 * MS + 100, 8, "next".into()),
    ];
    let (mut h, _gate) = energy(cap, 4 * SECOND..4 * SECOND + 50 * MS);
    let lane = drawn(&h).layout.notes.expect("the lane of notes");
    let x = x_of(&h, 4_025 * MS);
    let (first, second) = (label_of(&h, "7 breakpoint"), label_of(&h, "8 next"));
    assert!(first.bottom() <= second.top(), "{first:?} over {second:?}");
    for (on, off, words) in [(second, first, "8 next"), (first, second, "7 breakpoint")] {
        h.event(egui::Event::PointerMoved(Pos2::new(x + 1.0, on.center().y)));
        for _ in 0..60 {
            h.step();
        }
        let washes = rects_of(&h, lane, palette().wash);
        assert!(
            washes.len() == 1
                && washes[0].contains(on.center())
                && !washes[0].contains(off.center()),
            "{washes:?} over {words}"
        );
        let said = note_said(&h);
        assert!(said.len() == 1 && said[0].ends_with(words), "{said:?}");
    }
    // Over the rows, or off in the lane, nothing is washed.
    let plot = drawn(&h).layout.traced();
    point(&mut h, Pos2::new(x + 1.0, plot.center().y));
    assert!(rects_of(&h, lane, palette().wash).is_empty());
    point(&mut h, Pos2::new(x - 30.0, first.center().y));
    assert!(rects_of(&h, lane, palette().wash).is_empty());
    // Nor while a drag from the note holds the graph.
    let at = Pos2::new(x + 1.0, first.center().y);
    drag_with(&mut h, at, egui::vec2(-40.0, 0.0), 4, |h| {
        assert!(
            rects_of(h, lane, palette().wash).is_empty(),
            "washed in a drag"
        );
    });
}

#[test]
fn in_a_graph_of_one_short_lane_the_reading_goes_over_the_time_axis_clear_of_live() {
    let mut cap = Capture::new(1000, 60_000, slow);
    cap.dio = true;
    let mut live = super::live::Live::new(cap);
    let snapshot = live.write(10_000);
    let mut h = harness(ViewState {
        window: Window::Follow { span: 5 * SECOND },
        ..ViewState::default()
    });
    (h.state_mut().trace, h.state_mut().lanes) = (None, vec![DIO3]);
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    stepped(&mut h, "the first answer", |h| {
        viewer(h).answer().is_some() && !viewer(h).busy()
    });
    let layout = drawn(&h).layout;
    // Near the right end, where the reading would reach the toggle.
    let p = Pos2::new(layout.traced().right() - 20.0, layout.lanes[0].center().y);
    let r = point(&mut h, p).expect("a reading");
    assert!(!r.lines.is_empty());
    let rect = reading_rect(&h, "DIO3");
    use egui_kittest::kittest::Queryable;
    let toggle = h.get_by_label("Live").rect();
    assert!(
        rect.top() >= layout.lanes[0].bottom() && layout.rect.contains_rect(rect),
        "{rect:?}"
    );
    assert!(!rect.intersects(toggle), "{rect:?} clear of {toggle:?}");
}

#[test]
fn the_reading_is_one_accesskit_label_the_rows_name_then_its_lines() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let (mut h, _gate) = lanes("identify-swd.tickwave", 376_719_200..376_721_000);
    at(&mut h, 376_719_700, 0);
    let node = h.get_by_label_contains("SWCLK: low 627");
    let label = node.accesskit_node().value().map(|v| v.replace(NB, " "));
    assert_eq!(
        label.as_deref(),
        Some("SWCLK: low 627 ns, period 1.274 µs, duty 50.78 %, 784.9 kHz, 1/width 1.595 MHz")
    );
}

#[test]
fn a_lane_in_the_lower_half_reads_above_it_over_its_neighbours() {
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.dio = true;
    let (mut h, _gate) = energy(cap, 4 * SECOND..4 * SECOND + 50 * MS);
    let lanes = drawn(&h).layout.lanes.clone();
    let l = lines(&at(&mut h, 4021 * MS, 3));
    assert_eq!(l[0], "high 2.000 ms", "{l:?}");
    let r = reading_rect(&h, "DIO3");
    assert!(r.bottom() <= lanes[3].top(), "{r:?} over {:?}", lanes[3]);
}

/// A host whose graph sits in a scroll area shorter than it.
struct Scrolled {
    viewer: Option<Viewer>,
    state: ViewState,
    reading: Option<Reading>,
    placed: Option<Rect>,
    clip: Rect,
}

#[test]
fn in_a_scroll_area_the_reading_stays_in_the_part_of_the_graph_on_screen() {
    let cap = Capture::new(1000, 20_000, noisy);
    let window = 4 * SECOND..4 * SECOND + 50 * MS;
    let host = Scrolled {
        viewer: None,
        state: ViewState {
            window: Window::At(window.clone()),
            ..ViewState::default()
        },
        reading: None,
        placed: None,
        clip: Rect::NOTHING,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1080.0, 700.0))
        .build_ui_state(
            |ui, host: &mut Scrolled| {
                let Some(viewer) = &host.viewer else { return };
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        host.clip = ui.clip_rect();
                        let p = palette();
                        let response = ui.add(
                            Graph::new(viewer, &mut host.state, &p, I)
                                .lanes(&LANES)
                                .height(900.0)
                                .motion(false),
                        );
                        let shown = Graph::shown(&response);
                        host.placed = shown.as_ref().and_then(|s| s.placed);
                        host.reading = shown.and_then(|s| s.reading);
                    });
            },
            host,
        );
    h.state_mut().viewer = Some(gated(&h.ctx, cap.write(), &Arc::new(Gate::default()), true));
    stepped_scrolled(&mut h, &window);
    // Near the bottom of what shows, in the trace's row, which runs on under the time axis there.
    let clip = h.state().clip;
    let p = Pos2::new(clip.center().x, clip.bottom() - 28.0);
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.step();
    assert!(h.state().reading.is_some());
    // As painted, not as the clip cuts it.
    let r = h.state().placed.unwrap();
    assert!(clip.contains_rect(r), "{r:?} in {clip:?}");
}

fn stepped_scrolled(h: &mut Harness<'_, Scrolled>, window: &Range<i64>) {
    let t = Instant::now();
    loop {
        h.step();
        let a = h.state().viewer.as_ref().unwrap().answer();
        if a.is_some_and(|a| a.window == *window) {
            h.step();
            return;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "no answer");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_lane_reads_on_the_side_toward_the_rows_middle_where_both_sides_have_room() {
    // SWDIO in ten lanes, inside its 4.494 µs high pulse: "high", "measuring…" fits above and
    // below the fourth lane and the seventh.
    let (mut h, _gate) = lanes("identify-swd.tickwave", 376_848_000..376_848_100);
    h.state_mut().lanes = vec![1; 10];
    answered(&mut h, 376_848_000..376_848_100);
    let lanes = drawn(&h).layout.lanes.clone();
    for (i, below) in [(3, true), (6, false)] {
        let p = Pos2::new(x_of(&h, 376_848_050), lanes[i].center().y);
        assert!(point(&mut h, p).is_some_and(|r| r.measuring));
        let r = drawn(&h).placed.unwrap();
        assert!(
            r.height() + 4.0 <= lanes[i].top() - lanes[0].top()
                && r.height() + 4.0 <= lanes[9].bottom() - lanes[i].bottom(),
            "room both sides of lane {i} for {r:?}"
        );
        match below {
            true => assert!(r.top() >= lanes[i].bottom(), "{r:?} under lane {i}"),
            false => assert!(r.bottom() <= lanes[i].top(), "{r:?} over lane {i}"),
        }
        h.event(egui::Event::PointerGone);
        h.step();
    }
}

#[test]
fn a_level_word_is_set_as_wide_as_high() {
    let ctx = egui::Context::default();
    let palette = palette();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let width = |line: &str, level| {
            let lines = [line.to_owned()];
            crate::probe::lay_out(ui, (&lines, level), &palette, false, false)[0]
                .size()
                .x
        };
        let [low, high] = [Some(false), Some(true)];
        assert_eq!(width("low 627 ns", low), width("high 627 ns", high));
        assert_eq!(width("low", low), width("high", high));
        // A line that no level is told of is as it stands.
        assert!(width("low", None) < width("high", None));
    });
    out.textures_delta.clear();
}

#[test]
fn a_column_holding_several_samples_is_flagged_where_any_of_them_is() {
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.under = |i| i % 10 == 3;
    let (h, _gate) = energy(cap, 4 * SECOND..4 * SECOND + 50 * MS);
    let answer = viewer(&h).answer().unwrap();
    let Drawn::Analog {
        samples: Some(points),
        ..
    } = &answer.channels[0]
    else {
        panic!("the trace's samples");
    };
    // 4,023 ms flagged, then 4,024 not; then 4,024 and 4,025, neither.
    let column = |from: i64| {
        let (c0, c1) = ((from * MS) as f64, ((from + 2) * MS) as f64);
        crate::probe::from_points(points, c0, c1, (from + 1) * MS)
    };
    let (at, flagged) = column(4023);
    assert!(
        matches!(at, AnalogAt::Range { .. } | AnalogAt::Value(_)),
        "{at:?}"
    );
    assert!(flagged, "the first of the column's samples is flagged");
    assert!(!column(4024).1);
}

/// DIO3 high from 1 s to 5 s but for 2 ms low at 3 s.
fn blip(i: u64) -> u64 {
    if (1000..5000).contains(&i) && !(3000..3002).contains(&i) {
        3_000_000
    } else {
        350_000
    }
}

#[test]
fn a_rest_starts_again_in_another_pulse_of_its_level_after_the_reader_moves_the_window_and_while_a_zoom_eases()
 {
    let mut cap = Capture::new(1000, 8_000, blip);
    cap.dio = true;
    let window = 2_950 * MS..3_050 * MS;
    let (mut h, _gate) = energy(cap, window.clone());
    let asks = |h: &Harness<'_, Host>| viewer(h).measure_asks();
    let steps = |h: &mut Harness<'_, Host>, n: usize| {
        for _ in 0..n {
            h.step();
        }
    };
    // Both high pulses run past the answer. A frame is a 60th of a second: the rest, 9 frames.
    let a = Pos2::new(x_of(&h, 2_960 * MS), lane_y(&h, 3));
    let c = Pos2::new(x_of(&h, 3_040 * MS), lane_y(&h, 3));
    assert!(point(&mut h, a).is_some_and(|r| r.measuring));
    steps(&mut h, 4);
    assert!(point(&mut h, c).is_some_and(|r| r.measuring));
    steps(&mut h, 5);
    assert_eq!(
        asks(&h),
        0,
        "the pulse after the blip rests from its own start"
    );
    steps(&mut h, 5);
    assert_eq!(asks(&h), 1);
    until_read(&mut h, "measured", |l| {
        l.first().is_some_and(|l| l != "high")
    });
    // A pan by the reader, the pointer still in the pulse before the blip.
    assert!(point(&mut h, a).is_some_and(|r| r.measuring));
    steps(&mut h, 4);
    h.state_mut().state.window = Window::At(2_951 * MS..3_051 * MS);
    steps(&mut h, 7);
    assert_eq!(asks(&h), 1, "the reader's pan starts the rest again");
    until_read(&mut h, "measured", |l| {
        l.first().is_some_and(|l| l != "high")
    });
    // A zoom step that eases, the pointer in the pulse after the blip again.
    h.state_mut().motion = true;
    assert!(point(&mut h, c).is_some_and(|r| r.measuring));
    let before = asks(&h);
    h.event(egui::Event::Zoom(1.2));
    steps(&mut h, 12);
    assert_eq!(asks(&h), before, "no rest while the zoom eases");
}

#[test]
fn a_measured_pulse_still_being_written_is_measured_again_after_a_rest_once_the_recording_grows() {
    let mut cap = Capture::new(1000, 60_000, slow);
    cap.dio = true;
    let mut live = super::live::Live::new(cap);
    let snapshot = live.write(10_000);
    // A window of its own in DIO3's low pulse from 9 s, its end not written yet.
    let window = 9_500 * MS..9_600 * MS;
    let mut h = live_at(&live, snapshot, Window::At(window), 10 * SECOND);
    let p = Pos2::new(x_of(&h, 9_550 * MS), lane_y(&h, 3));
    assert!(point(&mut h, p).is_some_and(|r| r.measuring));
    let first = until_read(&mut h, "measured", |l| {
        l.first().is_some_and(|l| l != "low")
    });
    assert!(first[0].starts_with("low at least "), "{first:?}");
    let asks = viewer(&h).measure_asks();
    // Nothing written: nothing to measure again, however long the pointer rests.
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        viewer(&h).measure_asks(),
        asks,
        "not measured again unwritten"
    );
    // Written on: measured again after each rest, its figures read meanwhile.
    let mut pairs = 10_000;
    let mut last = first.clone();
    for _ in 0..60 {
        pairs += 10;
        viewer(&h).update(live.write(pairs));
        h.step();
        std::thread::sleep(Duration::from_millis(2));
        let r = drawn(&h).reading.expect("a reading every frame");
        assert!(!r.measuring, "its figures read meanwhile: {r:?}");
        last = lines(&Some(r));
    }
    // A rest is 9 frames: measured again every rest or so, and not more often.
    let again = viewer(&h).measure_asks() - asks;
    assert!(
        (2..=7).contains(&again),
        "measured again {again} times in 60 frames"
    );
    assert_ne!(last, first, "its figures grow with the recording");
}

#[test]
fn a_measurement_asked_goes_before_a_waiting_snapshot_however_fast_snapshots_come() {
    let mut cap = Capture::new(1000, 60_000, slow);
    cap.dio = true;
    let mut live = super::live::Live::new(cap);
    let snapshot = live.write(13_000);
    let gate = Arc::new(Gate::default());
    let window = 9_500 * MS..9_600 * MS;
    let mut h = harness(ViewState {
        window: Window::At(window),
        ..ViewState::default()
    });
    h.state_mut().viewer = Some(gated_live(&h.ctx, &live.path, snapshot, &gate));
    stepped(&mut h, "the first answer", |h| {
        viewer(h).answer().is_some() && !viewer(h).busy()
    });
    let p = Pos2::new(x_of(&h, 9_550 * MS), lane_y(&h, 3));
    assert!(point(&mut h, p).is_some_and(|r| r.measuring));
    // Each read slower than a frame: once a follow-up ends, a snapshot is waiting.
    gate.slow(4_000);
    let mut pairs = 13_000;
    for frame in 0.. {
        pairs += 10;
        viewer(&h).update(live.write(pairs));
        h.step();
        std::thread::sleep(Duration::from_millis(2));
        if drawn(&h).reading.is_some_and(|r| !r.measuring) {
            break;
        }
        assert!(frame < 500, "measured while snapshots keep waiting");
    }
    assert_eq!(lines(&drawn(&h).reading)[0], "low 1.500000 s");
}

/// DIO3 high at every other pair to 8 s, so a wide window holds more edges than columns, then low
/// to 10.5 s and high to 12 s.
fn busy_then_slow(i: u64) -> u64 {
    let high = if i < 8000 {
        i.is_multiple_of(2)
    } else {
        (10_500..12_000).contains(&i)
    };
    if high { 3_000_000 } else { 350_000 }
}

#[test]
fn a_measured_pulse_running_to_the_end_reads_no_further_than_an_edge_written_since() {
    let mut cap = Capture::new(1000, 60_000, busy_then_slow);
    cap.dio = true;
    let mut live = super::live::Live::new(cap);
    let snapshot = live.write(10_000);
    // 20 s across: DIO3 read from overview columns, its low from 8 s measured to the end.
    let window = 0..20 * SECOND;
    let mut h = live_at(&live, snapshot, Window::At(window), 10 * SECOND);
    let p = Pos2::new(x_of(&h, 9_900 * MS), lane_y(&h, 3));
    point(&mut h, p);
    let first = until_read(&mut h, "measured", |l| {
        l.first().is_some_and(|l| l != "low")
    });
    assert!(first[0].starts_with("low at least "), "{first:?}");
    // Written on to 11 s, high from 10.5 s: at 10.8 s the column says high, at once and after
    // each rest.
    viewer(&h).update(live.write(11_000));
    stepped(&mut h, "the snapshot applied", |h| {
        !viewer(h).busy()
            && (viewer(h).answer())
                .is_some_and(|a| a.extent.as_ref().is_some_and(|e| e.end == 11 * SECOND))
    });
    let q = Pos2::new(x_of(&h, 10_800 * MS), lane_y(&h, 3));
    let at_once = lines(&point(&mut h, q));
    for _ in 0..60 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    let later = lines(&drawn(&h).reading);
    assert!(
        at_once[0].starts_with("high") && later[0].starts_with("high"),
        "{at_once:?} then {later:?}"
    );
}

#[test]
fn a_measurement_that_fails_reads_the_level_alone_and_asks_no_more_until_the_rest_ends() {
    let window = 376_848_000..376_848_100;
    let (mut h, gate) = lanes_kept("identify-swd.tickwave", window, false);
    let p = Pos2::new(x_of(&h, 376_848_050), lane_y(&h, 1));
    assert!(point(&mut h, p).is_some_and(|r| r.measuring));
    gate.fail(true);
    let runs = viewer(&h).measure_runs();
    stepped(&mut h, "the measurement ran", |h| {
        viewer(h).measure_runs() > runs
    });
    let asks = viewer(&h).measure_asks();
    for _ in 0..60 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    let r = drawn(&h).reading.expect("a reading");
    assert!(
        !r.measuring && lines(&Some(r.clone())) == ["high"],
        "the level alone: {r:?}"
    );
    assert_eq!(
        viewer(&h).measure_asks(),
        asks,
        "not asked again while it rests"
    );
    // The rest over, the pulse is asked again, and read.
    h.event(egui::Event::PointerGone);
    h.step();
    gate.fail(false);
    assert!(point(&mut h, p).is_some_and(|r| r.measuring));
    let l = until_read(&mut h, "measured", |l| {
        l.first().is_some_and(|l| l != "high")
    });
    assert!(l[0].starts_with("high 4.494 µs"), "{l:?}");
}

/// Lane `lane`'s columns in the answer held, with their grid: the trace's channel first.
fn lane_columns(
    h: &Harness<'_, Host>,
    lane: usize,
) -> (
    escapement_tickwave_view::columns::Grid,
    escapement_tickwave_view::columns::DigitalColumns,
) {
    let answer = viewer(h).answer().unwrap();
    let Drawn::Digital { columns, .. } = &answer.channels[1 + lane] else {
        panic!("lane {lane} drawn");
    };
    (answer.grid, columns.clone())
}

#[test]
fn a_measured_pulse_measured_again_finds_an_edge_written_before_the_pointer() {
    let mut cap = Capture::new(1000, 60_000, busy_then_slow);
    cap.dio = true;
    let mut live = super::live::Live::new(cap);
    let snapshot = live.write(10_000);
    let window = 0..20 * SECOND;
    let mut h = live_at(&live, snapshot, Window::At(window), 10 * SECOND);
    let p = Pos2::new(x_of(&h, 9_900 * MS), lane_y(&h, 3));
    point(&mut h, p);
    until_read(&mut h, "measured", |l| {
        l.first().is_some_and(|l| l != "low")
    });
    // Away while it is written on, so nothing is measured again from 9.9 s.
    h.event(egui::Event::PointerGone);
    h.step();
    viewer(&h).update(live.write(11_000));
    stepped(&mut h, "the snapshot applied", |h| {
        !viewer(h).busy()
            && (viewer(h).answer())
                .is_some_and(|a| a.extent.as_ref().is_some_and(|e| e.end == 11 * SECOND))
    });
    // In the column DIO3 rises in at 10.5 s, past its edge: the column can't say which level the
    // tick is at, so the low measured to 10 s reads there, then is measured again from 10 s.
    let (g, columns) = lane_columns(&h, 3);
    let edge = 10_500 * MS;
    let k = ((edge as f64 - g.x0) / g.per).floor() as usize;
    assert_eq!(columns.state[k], State::Rise, "one edge in column {k}");
    let past = (edge + (g.x0 + (k + 1) as f64 * g.per) as i64) / 2;
    let q = Pos2::new(x_of(&h, past), lane_y(&h, 3));
    let at_once = lines(&point(&mut h, q));
    assert!(at_once[0].starts_with("low at least "), "{at_once:?}");
    // Measured again: the low ends at 10.5 s, so the tick reads high, and is measured.
    let later = until_read(&mut h, "measured again", |l| {
        l.first().is_some_and(|l| l.starts_with("high "))
    });
    assert!(later[0].starts_with("high at least "), "{later:?}");
}

#[test]
fn a_graph_handed_another_viewer_reads_neither_the_old_ones_measurement_nor_its_ask() {
    // A's DIO3 low from 9 s to 10.5 s; B's low from 5 s to its end, 60 s: both low at 9.55 s.
    let window = 9_500 * MS..9_600 * MS;
    let file = |code: fn(u64) -> u64| {
        let mut cap = Capture::new(1000, 60_000, code);
        cap.dio = true;
        cap.write()
    };
    let state = ViewState {
        window: Window::At(window.clone()),
        ..ViewState::default()
    };
    let (mut h, gate_a) = showing(file(slow), state, false);
    answered(&mut h, window.clone());
    let p = Pos2::new(x_of(&h, 9_550 * MS), lane_y(&h, 3));
    // A's measurement asked and held; under the same id, B's own is asked and read.
    held_measuring(&mut h, &gate_a, p);
    let a = h.state_mut().viewer.take();
    // Its read let go at once, so a failing assertion's unwinding doesn't wait on it.
    gate_a.open();
    let gate_b = Arc::new(Gate::default());
    h.state_mut().viewer = Some(gated(&h.ctx, file(blip), &gate_b, false));
    answered(&mut h, window.clone());
    let from_b = until_read(&mut h, "B measured", |l| {
        l.first().is_some_and(|l| l != "low")
    });
    assert_eq!(from_b, ["low at least 55.000000 s"]);
    // Back to A: B's pulse holds the tick and agrees with A's level there, and isn't read.
    h.state_mut().viewer = a;
    answered(&mut h, window);
    let t = Instant::now();
    loop {
        h.step();
        let l = lines(&drawn(&h).reading);
        assert_ne!(l, from_b, "A reads B's measurement");
        if l.first().is_some_and(|l| l != "low") {
            assert_eq!(l[0], "low 1.500000 s");
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "A measured: {l:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn the_note_lit_is_the_one_whose_tooltip_shows_coming_from_another() {
    use egui_kittest::kittest::Queryable;
    let mut cap = Capture::new(1000, 20_000, noisy);
    // A quarter of a millisecond apart, about 4.5 points at this zoom: in sub-lanes of their own,
    // the second under the first.
    cap.markers = vec![
        (4_025 * MS, 7, "breakpoint".into()),
        (4_025 * MS + 250, 8, "next".into()),
    ];
    let (mut h, _gate) = energy(cap, 4 * SECOND..4 * SECOND + 50 * MS);
    let lane = drawn(&h).layout.notes.expect("the lane of notes");
    let (x7, x8) = (x_of(&h, 4_025 * MS), x_of(&h, 4_025 * MS + 250));
    assert!((4.0..6.0).contains(&(x8 - x7)), "{x7} {x8}");
    let (first, second) = (label_of(&h, "7 breakpoint"), label_of(&h, "8 next"));
    let shown = |h: &Harness<'_, Host>, label: &str| h.query_by_label_contains(label).is_some();
    // On the second, until its tooltip shows.
    h.event(egui::Event::PointerMoved(Pos2::new(
        x8 + 2.5,
        second.center().y,
    )));
    for _ in 0..60 {
        h.step();
    }
    assert!(shown(&h, " · 8 next"), "the second's tooltip");
    // Up to the first, between their ticks: lit, and its tooltip the one showing.
    h.event(egui::Event::PointerMoved(Pos2::new(
        (x7 + x8) / 2.0,
        first.center().y,
    )));
    for _ in 0..60 {
        h.step();
    }
    let washes = rects_of(&h, lane, palette().wash);
    assert!(
        washes.len() == 1 && washes[0].contains(first.center()),
        "{washes:?} over {first:?}"
    );
    assert!(
        shown(&h, " · 7 breakpoint") && !shown(&h, " · 8 next"),
        "the first's tooltip alone"
    );
}

/// The flag channel's columns in the answer held: asked last, after the lanes, undrawn.
fn flag_columns(h: &Harness<'_, Host>) -> escapement_tickwave_view::columns::DigitalColumns {
    let answer = viewer(h).answer().unwrap();
    let Some(Drawn::Digital { columns, .. }) = answer.channels.last() else {
        panic!("the flag's columns asked");
    };
    columns.clone()
}

#[test]
fn a_pixel_holding_two_edges_in_hand_reads_them_not_a_pulse() {
    // DIO3 low for 2 ms at 3 s, inside a high from 1 s to 5 s: four edges, held in the answer.
    for start in [0, 3, 5] {
        let mut cap = Capture::new(1000, 8_000, blip);
        cap.dio = true;
        let window = start * MS..8 * SECOND + start * MS;
        let (mut h, _gate) = energy(cap, window);
        let answer = viewer(&h).answer().unwrap();
        let held = matches!(&answer.channels[4], Drawn::Digital { edges: Some(_), .. });
        assert!(held, "DIO3's edges in the answer");
        let (g, columns) = lane_columns(&h, 3);
        let k = ((3_001 * MS) as f64 - g.x0) / g.per;
        if columns.edges[k as usize] != 2.0 {
            continue;
        }
        let l = lines(&at(&mut h, 3_001 * MS, 3));
        assert!(
            l[0].starts_with("2 edges in ") && l.last().is_some_and(|l| l == "zoom in to measure"),
            "{l:?}"
        );
        return;
    }
    panic!("no window put both edges in one column");
}

#[test]
fn a_range_over_a_flag_column_with_several_edges_is_flagged() {
    // Each tenth sample flagged: the flag rises and falls within a column of five pairs.
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.under = |i| i % 10 == 3;
    let state = ViewState::default();
    let (mut h, _gate) = showing(cap.write(), state, true);
    h.state_mut().flags[0].word = Some("under range");
    let w = 4 * SECOND..4 * SECOND + 5 * drawn_width(&mut h) * MS;
    h.state_mut().state.window = Window::At(w.clone());
    answered(&mut h, w);
    let flags = flag_columns(&h);
    let g = viewer(&h).answer().unwrap().grid;
    let k = (((4_023 * MS) as f64 - g.x0) / g.per) as usize;
    assert_eq!(
        flags.state[k],
        State::Busy,
        "the flag's rise and fall in one column"
    );
    let l = lines(&trace_at(&mut h, 4_023 * MS, 0.5));
    assert!(l.len() == 2 && l[1] == "under range", "{l:?}");
}

/// The plot's width in points, once a frame has drawn.
fn drawn_width(h: &mut Harness<'_, Host>) -> i64 {
    wait(h);
    drawn(h).layout.traced().width() as i64
}

#[test]
fn a_column_holding_one_edge_reads_the_level_on_the_pointers_side_of_it() {
    // 20 s across, more edges than columns: DIO3 read from overview columns, its rise at 10.5 s
    // alone in one.
    let mut cap = Capture::new(1000, 20_000, busy_then_slow);
    cap.dio = true;
    let (mut h, _gate) = energy(cap, 0..20 * SECOND);
    let (g, columns) = lane_columns(&h, 3);
    let edge = 10_500 * MS;
    let k = ((edge as f64 - g.x0) / g.per) as usize;
    assert_eq!(columns.state[k], State::Rise);
    let (c0, c1) = (g.x0 + k as f64 * g.per, g.x0 + (k + 1) as f64 * g.per);
    for (tick, level) in [
        ((c0 as i64 + edge) / 2, "low"),
        ((edge + c1 as i64) / 2, "high"),
    ] {
        let l = lines(&at(&mut h, tick, 3));
        assert_eq!(l, [level, "measuring…"], "at {tick}, the edge at {edge}");
    }
}

/// DIO3 high at every other pair to 4 s, so a wide window holds more edges than columns, then
/// low to 10 s, high to 10.2 s, low to 15 s, and high after.
fn busy_then_two_lows(i: u64) -> u64 {
    let high = if i < 4000 {
        i.is_multiple_of(2)
    } else {
        (10_000..10_200).contains(&i) || i >= 15_000
    };
    if high { 3_000_000 } else { 350_000 }
}

#[test]
fn a_rest_starts_again_across_a_pulse_of_the_other_level_in_overview_columns() {
    let mut cap = Capture::new(1000, 20_000, busy_then_two_lows);
    cap.dio = true;
    let (mut h, _gate) = energy(cap, 0..20 * SECOND);
    let (_, columns) = lane_columns(&h, 3);
    assert!(
        columns.state.contains(&State::High),
        "the high between the lows in columns of its own"
    );
    let asks = |h: &Harness<'_, Host>| viewer(h).measure_asks();
    let a = Pos2::new(x_of(&h, 8 * SECOND), lane_y(&h, 3));
    let c = Pos2::new(x_of(&h, 12 * SECOND), lane_y(&h, 3));
    assert!(point(&mut h, a).is_some_and(|r| r.measuring));
    for _ in 0..4 {
        h.step();
    }
    assert!(point(&mut h, c).is_some_and(|r| r.measuring));
    for _ in 0..5 {
        h.step();
    }
    assert_eq!(
        asks(&h),
        0,
        "the low after the high rests from its own start"
    );
    for _ in 0..5 {
        h.step();
    }
    assert_eq!(asks(&h), 1);
}

/// The reads a measurement of SWDIO's 4.494 µs high pulse makes with nothing kept, from 100 ns
/// of it: those the gate let through while the measurement ran.
fn measurement_reads() -> u64 {
    let window = 376_848_000..376_848_100;
    let (mut h, gate) = lanes_kept("identify-swd.tickwave", window, false);
    let _opens = Opens(Arc::clone(&gate));
    let p = Pos2::new(x_of(&h, 376_848_050), lane_y(&h, 1));
    assert!(point(&mut h, p).is_some_and(|r| r.measuring));
    gate.pass(10_000);
    until_read(&mut h, "measured", |l| {
        l.first().is_some_and(|l| l != "high")
    });
    10_000 - gate.left().unwrap()
}

#[test]
fn a_measurement_cancelled_during_its_last_read_lands_nothing() {
    let n = measurement_reads();
    assert_eq!(measurement_reads(), n, "the same reads each time");
    let window = 376_848_000..376_848_100;
    let (mut h, gate) = lanes_kept("identify-swd.tickwave", window, false);
    let _opens = Opens(Arc::clone(&gate));
    let p = Pos2::new(x_of(&h, 376_848_050), lane_y(&h, 1));
    assert!(point(&mut h, p).is_some_and(|r| r.measuring));
    // All but its last read let through, then that one held while the pointer leaves.
    gate.pass(n - 1);
    stepped(&mut h, "the last read held", |_| gate.holding() == 1);
    let (ask, runs) = (viewer(&h).measure_asks(), viewer(&h).measure_runs());
    h.event(egui::Event::PointerGone);
    h.step();
    gate.open();
    stepped(&mut h, "the measurement ended", |h| {
        viewer(h).measure_runs() > runs
    });
    assert_ne!(
        viewer(&h).measure_landed().map(|l| l.0),
        Some(ask),
        "cancelled after its last read began, it lands nothing"
    );
}

/// A live recording of `busy_then_slow` written to 11 s, the graph 20 s across: DIO3's low from
/// 8 s measured to 10 s, "low at least", while written to 10 s, and the pointer away since; and
/// the column holding DIO3's rise at 10.5 s, with a tick either side of the rise in it.
fn measured_low_then_written_on() -> (Harness<'static, Host>, [i64; 2]) {
    let mut cap = Capture::new(1000, 60_000, busy_then_slow);
    cap.dio = true;
    let mut live = super::live::Live::new(cap);
    let snapshot = live.write(10_000);
    let mut h = live_at(&live, snapshot, Window::At(0..20 * SECOND), 10 * SECOND);
    at(&mut h, 9_900 * MS, 3);
    until_read(&mut h, "measured", |l| {
        l.first().is_some_and(|l| l != "low")
    });
    h.event(egui::Event::PointerGone);
    h.step();
    viewer(&h).update(live.write(11_000));
    stepped(&mut h, "the snapshot applied", |h| {
        !viewer(h).busy()
            && (viewer(h).answer())
                .is_some_and(|a| a.extent.as_ref().is_some_and(|e| e.end == 11 * SECOND))
    });
    let (g, columns) = lane_columns(&h, 3);
    let edge = 10_500 * MS;
    let k = ((edge as f64 - g.x0) / g.per) as usize;
    assert_eq!(columns.state[k], State::Rise);
    let (c0, c1) = (g.x0 + k as f64 * g.per, g.x0 + (k + 1) as f64 * g.per);
    (h, [(c0 as i64 + edge) / 2, (edge + c1 as i64) / 2])
}

#[test]
fn a_rest_starts_again_across_the_edge_of_a_column_its_measured_pulse_reads_over() {
    let (mut h, [before, past]) = measured_low_then_written_on();
    let asks = viewer(&h).measure_asks();
    // Either side of the rise, in its column, the low measured to 10 s reads: the column can't
    // say which level either tick is at. But the column's edge lies between them.
    let low = |l: &[String]| l.first().is_some_and(|l| l.starts_with("low at least "));
    assert!(low(&lines(&at(&mut h, before, 3))));
    for _ in 0..4 {
        h.step();
    }
    assert!(low(&lines(&at(&mut h, past, 3))));
    for _ in 0..5 {
        h.step();
    }
    assert_eq!(
        viewer(&h).measure_asks(),
        asks,
        "the rest starts again past the edge"
    );
}

#[test]
fn a_rest_starts_again_where_the_answer_overrules_its_measured_pulse() {
    let (mut h, [_, past]) = measured_low_then_written_on();
    let asks = viewer(&h).measure_asks();
    // Past the rise, in its column, the low measured to 10 s reads; at 10.8 s the column says
    // high, so the pulse there is another, though no edge in the columns lies between them.
    assert!(lines(&at(&mut h, past, 3))[0].starts_with("low at least "));
    for _ in 0..4 {
        h.step();
    }
    assert!(at(&mut h, 10_800 * MS, 3).is_some_and(|r| r.measuring));
    for _ in 0..5 {
        h.step();
    }
    assert_eq!(
        viewer(&h).measure_asks(),
        asks,
        "the high rests from its own start"
    );
    for _ in 0..5 {
        h.step();
    }
    assert_eq!(viewer(&h).measure_asks(), asks + 1);
}

/// DIO3 high at every other pair to 4 s, so a wide window holds more edges than columns, then
/// low but for 15 ms high from 10 s, and high from 15 s.
fn busy_then_short_high(i: u64) -> u64 {
    let high = if i < 4000 {
        i.is_multiple_of(2)
    } else {
        (10_000..10_015).contains(&i) || i >= 15_000
    };
    if high { 3_000_000 } else { 350_000 }
}

#[test]
fn a_rest_starts_again_across_a_pulse_whose_edges_fall_in_neighbouring_columns() {
    // 20 s across, about 21 ms a column: the 15 ms high's rise in one column, its fall in the
    // next, at one of these starts.
    let (rise, fall) = (10_000 * MS, 10_015 * MS);
    for start in (0..20).map(|k| k * MS) {
        let mut cap = Capture::new(1000, 20_000, busy_then_short_high);
        cap.dio = true;
        let (mut h, _gate) = energy(cap, start..20 * SECOND + start);
        let (g, columns) = lane_columns(&h, 3);
        let column = |t: i64| ((t as f64 - g.x0) / g.per) as usize;
        let (k, edge) = (column(rise), |k: usize| (g.x0 + k as f64 * g.per) as i64);
        let apart = column(fall) == k + 1 && edge(k) + 2 < rise && fall + 2 < edge(k + 2);
        if !apart || columns.state[k] != State::Rise || columns.state[k + 1] != State::Fall {
            continue;
        }
        // In the low before the rise and in the low after the fall: another pulse.
        let (before, after) = ((edge(k) + rise) / 2, (fall + edge(k + 2)) / 2);
        assert!(at(&mut h, before, 3).is_some_and(|r| r.measuring));
        for _ in 0..4 {
            h.step();
        }
        assert!(at(&mut h, after, 3).is_some_and(|r| r.measuring));
        for _ in 0..5 {
            h.step();
        }
        assert_eq!(
            viewer(&h).measure_asks(),
            0,
            "the low after the high rests afresh"
        );
        return;
    }
    panic!("no start put the rise and the fall in neighbouring columns");
}

/// The filled circles of `colour` clipped to `clip`: their centres and radii.
fn circles_of(h: &Harness<'_, Host>, clip: Rect, colour: egui::Color32) -> Vec<(Pos2, f32)> {
    shapes(h)
        .iter()
        .filter(|s| s.clip_rect == clip)
        .filter_map(|s| match &s.shape {
            Shape::Circle(c) if c.fill == colour => Some((c.center, c.radius)),
            _ => None,
        })
        .collect()
}

/// The y of value `v` in the trace's row as drawn.
fn value_y(h: &Harness<'_, Host>, v: f64) -> f32 {
    let s = drawn(h);
    let (plot, (lo, hi)) = (s.layout.traced(), s.y);
    plot.bottom() - ((v - lo) / (hi - lo)) as f32 * plot.height()
}

#[test]
fn a_tall_row_isnt_washed_while_it_is_read_and_a_lane_is() {
    let (mut h, _gate) = energy(
        Capture::new(1000, 20_000, noisy),
        4 * SECOND..4 * SECOND + 50 * MS,
    );
    let (plot, rect) = (drawn(&h).layout.traced(), drawn(&h).layout.rows());
    assert!(trace_at(&mut h, 4025 * MS, 0.5).is_some());
    let washed = |h: &Harness<'_, Host>, row: Rect| {
        (rects_of(h, rect, palette().wash).into_iter()).any(|r| r == row)
    };
    assert!(
        !washed(&h, plot),
        "the trace's row washed while the reading sits in it"
    );
    let lane = drawn(&h).layout.lanes[0];
    let x = x_of(&h, 4025 * MS);
    assert!(point(&mut h, Pos2::new(x, lane.center().y)).is_some());
    assert!(washed(&h, lane), "the lane read is washed");
}

#[test]
fn an_analog_reading_marks_its_spot_a_dot_on_one_value_a_bar_over_a_range_and_nothing_unmeasured() {
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.lost = std::iter::once(4040..4045).collect();
    let (mut h, _gate) = energy(cap, 4 * SECOND..4 * SECOND + 50 * MS);
    let plot = drawn(&h).layout.traced();
    let ink = palette().ink;
    // Pair 4,025, one sample a column: a dot on its value at the pointer's x.
    let r = trace_at(&mut h, 4025 * MS, 0.5).expect("a reading");
    let x = x_of(&h, 4025 * MS);
    let y = value_y(&h, noisy(4025) as f64 / 1e9);
    let dots = circles_of(&h, plot, ink);
    assert_eq!(dots.len(), 1, "{dots:?} for {:?}", r.lines);
    assert!(
        (dots[0].0.x - x).abs() < 0.5 && (dots[0].0.y - y).abs() < 0.5,
        "the dot at {:?}, the value at ({x}, {y})",
        dots[0].0
    );
    assert!(rects_of(&h, plot, ink).is_empty(), "no bar on one value");
    // Over lost samples, nothing.
    assert_eq!(lines(&trace_at(&mut h, 4042 * MS, 0.5)), ["unmeasured"]);
    assert!(circles_of(&h, plot, ink).is_empty() && rects_of(&h, plot, ink).is_empty());
    // Gone with the pointer.
    trace_at(&mut h, 4025 * MS, 0.5);
    h.event(egui::Event::PointerGone);
    h.step();
    assert!(circles_of(&h, plot, ink).is_empty());
    // The whole 20 s: a pixel's range, a bar over both levels at the pointer's x.
    h.state_mut().state.window = Window::At(0..20 * SECOND);
    answered(&mut h, 0..20 * SECOND);
    let r = trace_at(&mut h, 10 * SECOND, 0.5).expect("a reading");
    assert!(r.lines[0].contains(" to "), "{:?}", r.lines);
    let bars = rects_of(&h, plot, ink);
    let x = x_of(&h, 10 * SECOND);
    assert_eq!(bars.len(), 1, "{bars:?}");
    assert!(
        (bars[0].center().x - x).abs() < 1.0 && bars[0].height() > 20.0,
        "a bar at {x} over the range: {:?}",
        bars[0]
    );
    assert!(circles_of(&h, plot, ink).is_empty(), "no dot on a range");
}

/// Every other pair at 3 mA, the rest at nothing: zoomed out, every column spans the row.
fn spiky(i: u64) -> u64 {
    if i.is_multiple_of(2) { 0 } else { 3_000_000 }
}

#[test]
fn in_a_tall_row_with_no_place_clear_of_the_trace_the_reading_goes_beside_the_row() {
    let (mut h, _gate) = energy(Capture::new(1000, 20_000, spiky), 0..20 * SECOND);
    let (plot, rect) = (drawn(&h).layout.traced(), drawn(&h).layout.rect);
    trace_at(&mut h, 10 * SECOND, 0.5).expect("a reading");
    let r = reading_rect(&h, "I");
    assert!(
        r.top() >= plot.bottom(),
        "{r:?} under the trace's row {plot:?}"
    );
    assert!(
        !(rects_of(&h, rect, palette().wash).into_iter()).any(|r| r == plot),
        "a tall row is washed with its reading beside it"
    );
}

#[test]
fn a_graph_of_one_tall_row_with_no_place_clear_of_the_trace_reads_over_the_time_axis_clear_of_live()
{
    let mut live = super::live::Live::new(Capture::new(1000, 60_000, spiky));
    let snapshot = live.write(10_000);
    let mut h = harness(ViewState {
        window: Window::Follow { span: 5 * SECOND },
        ..ViewState::default()
    });
    (h.state_mut().flags, h.state_mut().lanes) = (vec![], Vec::new());
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    stepped(&mut h, "the first answer", |h| {
        viewer(h).answer().is_some() && !viewer(h).busy()
    });
    let layout = drawn(&h).layout;
    // Near the right end, where the reading would reach the toggle.
    let p = Pos2::new(layout.traced().right() - 20.0, layout.traced().center().y);
    let r = point(&mut h, p).expect("a reading");
    assert!(r.lines[0].contains(" to "), "{:?}", r.lines);
    let rect = reading_rect(&h, "I");
    use egui_kittest::kittest::Queryable;
    let toggle = h.get_by_label("Live").rect();
    assert!(
        rect.top() >= layout.traced().bottom() && layout.rect.contains_rect(rect),
        "{rect:?} over the axis under {:?}",
        layout.traced()
    );
    assert!(!rect.intersects(toggle), "{rect:?} clear of {toggle:?}");
}

/// A host whose graph sits in a horizontal scroll area narrower than it, scrolled right.
struct Sideways {
    viewer: Option<Viewer>,
    state: ViewState,
    reading: Option<Reading>,
    placed: Option<Rect>,
    clip: Rect,
}

#[test]
fn in_a_tall_row_clipped_sideways_the_reading_beside_the_pointer_takes_the_side_on_screen() {
    let cap = Capture::new(1000, 20_000, noisy);
    let window = 4 * SECOND..4 * SECOND + 50 * MS;
    let host = Sideways {
        viewer: None,
        state: ViewState {
            window: Window::At(window.clone()),
            ..ViewState::default()
        },
        reading: None,
        placed: None,
        clip: Rect::NOTHING,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1080.0, 700.0))
        .build_ui_state(
            |ui, host: &mut Sideways| {
                let Some(viewer) = &host.viewer else { return };
                egui::ScrollArea::horizontal()
                    .max_width(600.0)
                    .horizontal_scroll_offset(500.0)
                    .show(ui, |ui| {
                        host.clip = ui.clip_rect();
                        ui.set_width(1400.0);
                        let p = palette();
                        let response = ui.add(
                            Graph::new(viewer, &mut host.state, &p, I)
                                .lanes(&LANES)
                                .motion(false),
                        );
                        let shown = Graph::shown(&response);
                        host.placed = shown.as_ref().and_then(|s| s.placed);
                        host.reading = shown.and_then(|s| s.reading);
                    });
            },
            host,
        );
    h.state_mut().viewer = Some(gated(&h.ctx, cap.write(), &Arc::new(Gate::default()), true));
    let t = Instant::now();
    loop {
        h.step();
        let a = h.state().viewer.as_ref().unwrap().answer();
        if a.is_some_and(|a| a.window == window) {
            h.step();
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "no answer");
        std::thread::sleep(Duration::from_millis(2));
    }
    // Near the left edge of what shows, low in the trace's row, clear of its pulses: the plot
    // runs on to the left, off screen, where the reading would sit.
    let clip = h.state().clip;
    let p = Pos2::new(clip.left() + 40.0, clip.center().y);
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.step();
    assert!(h.state().reading.is_some());
    let r = h.state().placed.unwrap();
    assert!(clip.contains_rect(r), "{r:?} in {clip:?}");
    assert!(r.left() >= p.x, "{r:?} right of the pointer at {p:?}");
}

/// The energy capture, every tenth pair from the fourth under range, in a window 226 points high:
/// its trace between three 1-line readings and three 2-line ones. The host names the word for a
/// flagged sample; `flag` says whether it gives the graph the flag channel too.
fn short_trace(flag: bool) -> Harness<'static, Host> {
    let mut cap = Capture::new(1000, 20_000, noisy);
    cap.under = |i| i % 10 == 3;
    let window = 4 * SECOND..4 * SECOND + 50 * MS;
    let mut h = harness_sized(
        ViewState {
            window: Window::At(window.clone()),
            ..ViewState::default()
        },
        egui::vec2(1080.0, 226.0),
        1.0,
        false,
    );
    h.state_mut().viewer = Some(gated(&h.ctx, cap.write(), &Arc::new(Gate::default()), true));
    h.state_mut().flags[0].word = Some("under range");
    if !flag {
        h.state_mut().flags.clear();
    }
    answered(&mut h, window);
    h
}

#[test]
fn a_trace_between_its_readings_heights_keeps_its_wash_and_its_readings_side_as_the_lines_change() {
    // Its tallest reading, a value and the host's word, is 2 lines: a trace shorter than three of
    // those is short for every reading, the 1-line ones too.
    let mut h = short_trace(true);
    let (plot, rect) = (drawn(&h).layout.traced(), drawn(&h).layout.rows());
    let washed =
        |h: &Harness<'_, Host>| (rects_of(h, rect, palette().wash).into_iter()).any(|r| r == plot);
    // Pair 4,025, a value; pair 4,023, under range, a value and the word.
    let one = trace_at(&mut h, 4025 * MS, 0.5).expect("a reading");
    let (one_rect, one_washed) = (drawn(&h).placed.unwrap(), washed(&h));
    let two = trace_at(&mut h, 4023 * MS, 0.5).expect("a reading");
    let (two_rect, two_washed) = (drawn(&h).placed.unwrap(), washed(&h));
    assert_eq!(
        (one.lines.len(), two.lines.len()),
        (1, 2),
        "{one:?} {two:?}"
    );
    // Between the two: three of the 1-line readings fit, three of the 2-line ones don't.
    assert!(
        plot.height() >= 3.0 * one_rect.height() && plot.height() < 3.0 * two_rect.height(),
        "{} against {} and {}",
        plot.height(),
        one_rect.height(),
        two_rect.height()
    );
    assert!(
        one_washed && two_washed,
        "washed: {one_washed}, {two_washed}"
    );
    for r in [one_rect, two_rect] {
        assert!(r.top() >= plot.bottom(), "{r:?} beside {plot:?}");
    }
}

#[test]
fn a_hosts_word_for_a_flag_without_the_flag_channel_leaves_the_trace_tall_for_one_line() {
    // No reading carries the word without the channel, so the tallest is a value alone: the trace,
    // three 1-line readings tall, is tall, unwashed and read inside.
    let mut h = short_trace(false);
    let (plot, rect) = (drawn(&h).layout.traced(), drawn(&h).layout.rows());
    let r = trace_at(&mut h, 4023 * MS, 0.5).expect("a reading");
    assert_eq!(r.lines.len(), 1, "{r:?}");
    let placed = drawn(&h).placed.unwrap();
    assert!(
        plot.height() >= 3.0 * placed.height(),
        "{plot:?} for {placed:?}"
    );
    assert!(
        !(rects_of(&h, rect, palette().wash).into_iter()).any(|w| w == plot),
        "the trace washed"
    );
    assert!(plot.contains_rect(placed), "{placed:?} inside {plot:?}");
}

#[test]
fn a_range_whose_ends_read_alike_is_marked_with_a_dot() {
    // The whole 20 s, about twenty pairs a pixel, 340.000 and 340.010 µA: one value to four digits.
    let (mut h, _gate) = energy(Capture::new(1000, 20_000, alike), 0..20 * SECOND);
    let plot = drawn(&h).layout.traced();
    assert_eq!(lines(&trace_at(&mut h, 10 * SECOND, 0.5)), ["340.0 µA"]);
    assert_eq!(circles_of(&h, plot, palette().ink).len(), 1, "a dot");
    assert!(rects_of(&h, plot, palette().ink).is_empty(), "no bar");
}

#[test]
fn under_a_short_trace_an_analog_reading_sits_beside_the_pointer_clear_of_the_lane_at_its_x() {
    // The trace short, its reading under it over DIO0: beside the pointer's x, to its left, so
    // the lane's columns at that x stay uncovered.
    let mut h = short_trace(true);
    let plot = drawn(&h).layout.traced();
    let p = Pos2::new(x_of(&h, 4025 * MS), plot.bottom() - 0.5 * plot.height());
    point(&mut h, p).expect("a reading");
    let r = drawn(&h).placed.unwrap();
    assert!(r.top() >= plot.bottom(), "{r:?} under the trace {plot:?}");
    assert!(r.right() < p.x, "{r:?} left of the pointer at {p:?}");
}

/// A reading beside the pointer goes to its left, or to its right where the left has no room; a
/// marked pulse's is centred under the pulse.
#[test]
fn a_reading_beside_the_pointer_goes_left_unless_the_left_has_no_room() {
    let (h, _gate) = energy(
        Capture::new(1000, 20_000, noisy),
        4 * SECOND..4 * SECOND + 50 * MS,
    );
    let layout = drawn(&h).layout;
    let (plot, lane) = (layout.traced(), layout.lanes[0]);
    let p = Pos2::new(plot.center().x, lane.center().y);
    let mut probed = crate::probe::Probed {
        row: crate::rows::Row::Lane(0),
        rect: lane,
        name: "DIO0".into(),
        reading: Reading {
            channel: 3,
            traces: vec![3],
            tick: 0,
            lines: vec!["high".into(), "measuring…".into()],
            level: Some(true),
            measuring: true,
        },
        mark: None,
        spots: Vec::new(),
        swatches: Vec::new(),
        under: p.x,
        wants: None,
        stale: None,
    };
    let place = |probed: &crate::probe::Probed, p: Pos2| {
        let (size, one) = (egui::vec2(100.0, 40.0), egui::vec2(200.0, 20.0));
        let none = |_: f32, _: f32| Vec::new();
        crate::probe::place(
            size,
            one,
            probed,
            false,
            p,
            &layout,
            layout.rect,
            None,
            none,
        )
        .0
    };
    let r = place(&probed, p);
    assert!(r.right() < p.x, "{r:?} left of {p:?}");
    // Near the plot's left edge, no room to the left: to the right.
    let near = Pos2::new(plot.left() + 20.0, p.y);
    probed.under = near.x;
    assert!(place(&probed, near).left() > near.x);
    // A marked pulse's reading, centred under the pulse.
    probed.mark = Some(crate::draw::Mark {
        level: true,
        start: 4_010 * MS,
        end: 4_020 * MS,
        next: None,
    });
    probed.under = plot.center().x - 100.0;
    let r = place(&probed, p);
    assert!(
        (r.center().x - probed.under).abs() < 0.5,
        "{r:?} under {}",
        probed.under
    );
}

/// A graph's parts for `probe::place` alone, in points: a trace 300 tall over two lanes of 30 and
/// the time axis, the plot from x 100 to 1000 beside a gutter.
fn placing() -> crate::layout::Layout {
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
    };
    crate::layout::Layout {
        made: Rect::NOTHING,
        rect: r(0.0, 0.0, 1000.0, 384.0),
        gutter: r(0.0, 0.0, 100.0, 384.0),
        plot: r(100.0, 0.0, 1000.0, 300.0),
        traces: vec![r(100.0, 0.0, 1000.0, 300.0)],
        lanes: vec![
            r(100.0, 300.0, 1000.0, 330.0),
            r(100.0, 330.0, 1000.0, 360.0),
        ],
        held: vec![],
        under: vec![],
        order: vec![
            crate::rows::Row::Trace(0),
            crate::rows::Row::Lane(0),
            crate::rows::Row::Lane(1),
        ],
        overview: None,
        strip: None,
        axis: r(100.0, 360.0, 1000.0, 384.0),
        room: None,
        label_row: 0.0,
        figure_row: 0.0,
        notes: None,
        key: None,
        overlaid: Vec::new(),
        heads: Vec::new(),
        column: None,
        keys: Vec::new(),
        stays: None,
    }
}

/// What the pointer read in `rect`, a reading of the trace or of lane `lane`, beside `under`.
fn probed_in(row: crate::rows::Row, rect: Rect, under: f32) -> crate::probe::Probed {
    crate::probe::Probed {
        row,
        rect,
        name: "row".into(),
        reading: Reading {
            channel: 0,
            traces: vec![0],
            tick: 0,
            lines: vec!["high".into(), "1.000 µs".into()],
            level: Some(true),
            measuring: false,
        },
        mark: None,
        spots: Vec::new(),
        swatches: Vec::new(),
        under,
        wants: None,
        stale: None,
    }
}

/// `probe::place` for a reading 100 by 40 points, 200 by 20 on one line: its rect.
fn placed_in(
    probed: &crate::probe::Probed,
    tall: bool,
    p: Pos2,
    layout: &crate::layout::Layout,
    visible: Rect,
    trace: &[(f32, f32)],
) -> Rect {
    let (size, one) = (egui::vec2(100.0, 40.0), egui::vec2(200.0, 20.0));
    crate::probe::place(size, one, probed, tall, p, layout, visible, None, |_, _| {
        trace.to_vec()
    })
    .0
}

/// Beside a row that isn't tall, a reading goes on the side toward the rows' middle, 4 points off.
#[test]
fn a_reading_sits_beside_its_row_on_the_side_toward_the_rows_middle() {
    use crate::rows::Row;
    let layout = placing();
    let (plot, lane) = (layout.traced(), layout.lanes[0]);
    let p = |rect: Rect| Pos2::new(500.0, rect.center().y);
    let r = placed_in(
        &probed_in(Row::Trace(0), plot, 500.0),
        false,
        p(plot),
        &layout,
        layout.rect,
        &[],
    );
    assert_eq!(r.top(), plot.bottom() + 4.0, "under the first of three");
    let r = placed_in(
        &probed_in(Row::Lane(0), lane, 500.0),
        false,
        p(lane),
        &layout,
        layout.rect,
        &[],
    );
    assert_eq!(r.bottom(), lane.top() - 4.0, "over the second");
}

/// Beside the row of a digital channel being made, one goes elsewhere than over it.
#[test]
fn a_reading_leaves_the_row_being_made_clear() {
    use crate::rows::Row;
    let mut layout = placing();
    layout.made = layout.lanes.remove(0);
    layout.order = vec![Row::Trace(0), Row::Made(None), Row::Lane(0)];
    for (row, rect) in [
        (Row::Trace(0), layout.traces[0]),
        (Row::Lane(0), layout.lanes[0]),
    ] {
        let p = Pos2::new(500.0, rect.center().y);
        let probed = probed_in(row, rect, p.x);
        let r = placed_in(&probed, false, p, &layout, layout.rect, &[]);
        assert!(!r.intersects(layout.made), "{r:?} over {:?}", layout.made);
    }
}

/// A reading beside the pointer keeps 16 points from it, its cursor's 12 and the gap's 4, whichever
/// side it takes, in a tall row and beside a lane alike.
#[test]
fn a_reading_beside_the_pointer_keeps_the_cursors_room_on_either_side() {
    use crate::rows::Row;
    let layout = placing();
    let (plot, lane) = (layout.traced(), layout.lanes[0]);
    for (row, rect, tall) in [(Row::Trace(0), plot, true), (Row::Lane(0), lane, false)] {
        let y = rect.center().y;
        // Mid-plot: to the left. By the plot's left edge, with no room there: to the right.
        let mid = Pos2::new(500.0, y);
        let r = placed_in(
            &probed_in(row, rect, mid.x),
            tall,
            mid,
            &layout,
            layout.rect,
            &[],
        );
        assert_eq!(
            mid.x - r.right(),
            16.0,
            "{r:?} left of {mid:?}, tall {tall}"
        );
        let edge = Pos2::new(plot.left() + 20.0, y);
        let r = placed_in(
            &probed_in(row, rect, edge.x),
            tall,
            edge,
            &layout,
            layout.rect,
            &[],
        );
        assert_eq!(
            r.left() - edge.x,
            16.0,
            "{r:?} right of {edge:?}, tall {tall}"
        );
    }
}

/// A tall row scrolled half off screen: its reading stays in the part of the row on screen, clear
/// of the trace there, rather than placed clear of it off screen and moved onto it.
#[test]
fn a_tall_rows_reading_keeps_to_the_part_of_the_row_on_screen() {
    use crate::rows::Row;
    let layout = placing();
    let plot = layout.traced();
    let visible = Rect::from_min_max(Pos2::new(0.0, 100.0), Pos2::new(1000.0, 384.0));
    // The trace from 100 to 130 across the reading's width; the pointer just under it.
    let band = Rect::from_min_max(
        Pos2::new(plot.left(), 100.0),
        Pos2::new(plot.right(), 130.0),
    );
    let p = Pos2::new(500.0, 110.0);
    let r = placed_in(
        &probed_in(Row::Trace(0), plot, p.x),
        true,
        p,
        &layout,
        visible,
        &[(100.0, 130.0)],
    );
    assert!(visible.contains_rect(r), "{r:?} on screen, {visible:?}");
    assert!(!r.intersects(band), "{r:?} clear of the trace {band:?}");
}

/// Every reading stays on screen: beside a lane, under a marked pulse whose middle is off screen,
/// over a time axis off screen, and pinned at the left of what shows where wider than it.
#[test]
fn every_reading_stays_inside_what_shows_of_the_graph() {
    use crate::rows::Row;
    let layout = placing();
    let lane = layout.lanes[0];
    // A marked pulse whose middle, at x 150, is left of what shows from x 400.
    let mut marked = probed_in(Row::Lane(0), lane, 150.0);
    marked.mark = Some(crate::draw::Mark {
        level: true,
        start: 0,
        end: 1,
        next: None,
    });
    let right = Rect::from_min_max(Pos2::new(400.0, 0.0), Pos2::new(1000.0, 384.0));
    let p = Pos2::new(450.0, lane.center().y);
    let r = placed_in(&marked, false, p, &layout, right, &[]);
    assert!(
        right.contains_rect(r),
        "{r:?} under the pulse, in {right:?}"
    );
    // One lane and its axis, the axis cut off at the foot of the screen: over it, on screen.
    let one = crate::layout::Layout {
        made: Rect::NOTHING,
        rect: Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1000.0, 54.0)),
        gutter: Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(100.0, 54.0)),
        plot: Rect::from_min_max(Pos2::new(100.0, 0.0), Pos2::new(1000.0, 0.0)),
        traces: vec![],
        lanes: vec![Rect::from_min_max(
            Pos2::new(100.0, 0.0),
            Pos2::new(1000.0, 30.0),
        )],
        held: vec![],
        under: vec![],
        order: vec![Row::Lane(0)],
        overview: None,
        strip: None,
        axis: Rect::from_min_max(Pos2::new(100.0, 30.0), Pos2::new(1000.0, 54.0)),
        room: None,
        label_row: 0.0,
        figure_row: 0.0,
        notes: None,
        key: None,
        overlaid: Vec::new(),
        heads: Vec::new(),
        column: None,
        keys: Vec::new(),
        stays: None,
    };
    let cut = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1000.0, 40.0));
    let p = Pos2::new(500.0, 15.0);
    let probed = probed_in(Row::Lane(0), one.lanes[0], p.x);
    let (size, wide) = (egui::vec2(100.0, 40.0), egui::vec2(200.0, 20.0));
    let none = |_: f32, _: f32| Vec::new();
    let (r, on_one) = crate::probe::place(size, wide, &probed, false, p, &one, cut, None, none);
    assert!(on_one, "over the axis, on one line");
    assert!(cut.contains_rect(r), "{r:?} in {cut:?}");
    // Wider than what shows: its left edge on what shows's.
    let narrow = Rect::from_min_max(Pos2::new(300.0, 0.0), Pos2::new(380.0, 384.0));
    let p = Pos2::new(340.0, lane.center().y);
    let r = placed_in(
        &probed_in(Row::Lane(0), lane, p.x),
        false,
        p,
        &layout,
        narrow,
        &[],
    );
    assert_eq!(r.left(), narrow.left(), "{r:?} in {narrow:?}");
}

// Overlaid rows (ANNOTATIONS.md, "Overlays"): a line a trace, a spot on each.

/// Two rails, A and B, in volts, a sample every 10 ticks of a microsecond to 40,000; A from the
/// start at 3.3 V, B from 20,000 at 1.8 V; with a sidecar overlaying them on one scale bundled.
fn late_second() -> Vec<u8> {
    use escapement_tickwave_format::header::{
        AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Exact, IntCoding, SourceFormat,
        SourceHeader,
    };
    let write = |files: Option<BTreeMap<String, String>>| {
        let timebase = Ratio::integer(1_000_000).unwrap();
        let coding = AnalogCoding::Int(IntCoding::new(16, false).with_scale(Exact::new(1, 1000)));
        let rail = |name: &str| {
            let kind = DeclaredKind::analog("V".into(), Ratio::integer(10).unwrap(), coding);
            DeclaredChannel::new(name.into(), kind).with_source_name(name.to_lowercase())
        };
        let source = SourceHeader::new(SourceFormat::Other("synthetic".into()), timebase);
        let declaration = Declaration::new(timebase, vec![rail("A"), rail("B")], vec![source]);
        let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
        w.run(0, 0, 0).unwrap();
        w.run(1, 20_000, 0).unwrap();
        for i in 0..4000 {
            w.sample(0, 3300u64).unwrap();
            if i >= 2000 {
                w.sample(1, 1800u64).unwrap();
            }
        }
        let mut out = w.take_output();
        let finish = Finish::default().with_bundle(files.map(Bundle::Files));
        out.extend(w.finish(40_000, &[], finish).unwrap().tail);
        out
    };
    let id = Footer::parse_file(&write(None)).unwrap().header.content_id;
    let toml = escapement_tickwave_bench::overlay_sidecar(&id.to_string(), "shared", &["A", "B"]);
    write(Some(BTreeMap::from([(
        "late.annotations.toml".to_owned(),
        toml,
    )])))
}

/// The probe's point at tick `t` in the middle of the first row, as last drawn.
fn at_tick(h: &Harness<'_, Host>, t: i64) -> Pos2 {
    let s = drawn(h);
    let row = s.layout.traces[0];
    let w = &s.window;
    let x = row.left() + ((t - w.start) as f64 / (w.end - w.start) as f64) as f32 * row.width();
    Pos2::new(x, row.center().y)
}

#[test]
fn an_overlaid_rows_reading_reads_each_trace_in_its_lists_order() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let sidecar = overlaid_sidecar(RAILS);
    // The host's traces in an order of its own: the list sets the reading's. Close enough that a
    // column holds a sample at most.
    let mut h = overlaid(Some(&sidecar), &[V1, V5, V3, LOAD, POWER], 4_000..6_000);
    h.event(egui::Event::PointerMoved(at_tick(&h, 5_000)));
    h.step();
    let reading = drawn(&h).reading.expect("a reading");
    assert_eq!(reading.channel, V5);
    assert_eq!(reading.traces, [V5, V3, V1]);
    let names: Vec<&str> = (reading.lines.iter())
        .map(|l| l.split(' ').next().unwrap())
        .collect();
    assert_eq!(names, ["V5", "V3", "V1"], "{:?}", reading.lines);
    // Each its value, 5.0, 3.3 and 1.8 V or so, with a little ripple.
    for (line, volts) in reading.lines.iter().zip([5.0, 3.3, 1.8]) {
        let value = line
            .split(' ')
            .nth(1)
            .unwrap()
            .split('\u{a0}')
            .next()
            .unwrap();
        let value: f64 = value.parse().unwrap();
        assert!(
            (value - volts).abs() < 0.02 && line.ends_with('V'),
            "{line}"
        );
    }
    let said = (h.query_all_by_label_contains("Rails: "))
        .filter_map(|n| n.accesskit_node().value())
        .collect::<Vec<_>>();
    assert_eq!(said, [format!("Rails: {}", reading.lines.join(", "))]);
    // A lane reads its own channel.
    let lane = drawn(&h).layout.lanes[0];
    h.event(egui::Event::PointerMoved(lane.center()));
    h.step();
    assert_eq!(drawn(&h).reading.unwrap().traces, [EN]);
}

#[test]
fn a_trace_of_an_overlaid_row_with_no_value_reads_a_dash() {
    let state = ViewState {
        window: Window::At(0..40_000),
        ..ViewState::default()
    };
    let (mut h, gate) = showing(late_second(), state, true);
    gate.open();
    let host = h.state_mut();
    (host.trace, host.flags, host.lanes) = (None, vec![], Vec::new());
    host.traces = [0, 1].map(TraceState::new).into();
    wait(&mut h);
    h.step();
    h.event(egui::Event::PointerMoved(at_tick(&h, 10_000)));
    h.step();
    let reading = drawn(&h).reading.expect("a reading");
    assert_eq!(reading.lines, ["A 3.300\u{a0}V", "B –"]);
    h.event(egui::Event::PointerMoved(at_tick(&h, 30_000)));
    h.step();
    assert_eq!(
        drawn(&h).reading.unwrap().lines,
        ["A 3.300\u{a0}V", "B 1.800\u{a0}V"]
    );
}

#[test]
fn an_overlaid_rows_reading_marks_each_trace_in_ink() {
    let sidecar = overlaid_sidecar(RAILS);
    // Close enough that each reads a sample's value, marked by a dot.
    let mut h = overlaid(Some(&sidecar), &[V5, V3, V1, LOAD, POWER], 4_000..6_000);
    let p = at_tick(&h, 5_000);
    h.event(egui::Event::PointerMoved(p));
    h.step();
    let s = drawn(&h);
    let row = s.layout.traces[0];
    let ink = palette().ink;
    let spots: Vec<Pos2> = (shapes(&h).iter())
        .filter(|c| c.clip_rect == row)
        .filter_map(|c| match &c.shape {
            egui::Shape::Circle(dot) if dot.fill == ink => Some(dot.center),
            _ => None,
        })
        .collect();
    assert_eq!(spots.len(), 3, "{spots:?}");
    assert!(spots.iter().all(|q| (q.x - p.x).abs() < 0.01));
    // On each trace: at its value on the rails' shared range, V5's highest.
    let (lo, hi) = s.traces[0].1;
    let y = |v: f64| row.bottom() - ((v - lo) / (hi - lo)) as f32 * row.height();
    let mut ys: Vec<f32> = spots.iter().map(|q| q.y).collect();
    ys.sort_by(f32::total_cmp);
    for (got, volts) in ys.iter().zip([5.0, 3.3, 1.8]) {
        assert!((got - y(volts)).abs() < 3.0, "{got} against {}", y(volts));
    }
}

#[test]
fn an_overlaid_rows_reading_puts_each_traces_swatch_before_its_line() {
    let sidecar = overlaid_sidecar(RAILS);
    let mut h = overlaid(
        Some(&sidecar),
        &[V5, V3, V1, LOAD, POWER],
        0..OVERLAID_LENGTH,
    );
    // At a line weight of 2 the second's swatch is 20 long, the others' 18.
    h.state_mut().palette.line_weight = 2.0;
    h.step();
    let p = at_tick(&h, 5_000);
    h.event(egui::Event::PointerMoved(p));
    h.step();
    let s = drawn(&h);
    let placed = s.placed.expect("a reading placed");
    let lines = s.reading.unwrap().lines;
    let mut boxes: Vec<(String, Rect)> = texts(&h)
        .into_iter()
        .filter(|(_, r)| placed.contains_rect(*r))
        .collect();
    boxes.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    assert_eq!(
        boxes.iter().map(|(t, _)| t.clone()).collect::<Vec<_>>(),
        lines
    );
    let lefts: Vec<f32> = boxes
        .iter()
        .map(|(_, r)| r.left() - placed.left())
        .collect();
    assert!((lefts[1] - lefts[0] - 2.0).abs() < 0.01, "{lefts:?}");
    assert!((lefts[2] - lefts[0]).abs() < 0.01, "{lefts:?}");
    let first = lefts[0] - 18.0 - crate::layout::KEY_GAP;
    assert!((0.0..=8.0).contains(&first), "{lefts:?}");
    let swatches = (shapes(&h).iter())
        .filter_map(|c| match &c.shape {
            egui::Shape::Path(path) => Some(path.points.clone()),
            _ => None,
        })
        .filter(|q| q.len() == 2 && placed.contains(q[0]) && placed.contains(q[1]))
        .count();
    assert!(swatches >= 3, "{swatches} swatches in the reading");
}

#[test]
fn an_overlaid_rows_reading_on_one_line_keeps_each_swatch_before_its_part() {
    let sidecar = overlaid_sidecar(RAILS);
    let mut h = overlaid(Some(&sidecar), &[V5, V3, V1], 0..OVERLAID_LENGTH);
    // One short row and no lane: no room above or below it, so the reading goes over the time
    // axis on one line.
    h.state_mut().lanes = Vec::new();
    h.state_mut().height = Some(120.0);
    h.step();
    h.step();
    h.event(egui::Event::PointerMoved(at_tick(&h, 5_000)));
    h.step();
    let s = drawn(&h);
    assert_eq!(s.layout.order.len(), 1);
    let placed = s.placed.expect("a reading placed");
    // The reading's parts, over the axis's labels.
    let parts: Vec<(String, Rect)> = texts(&h)
        .into_iter()
        .filter(|(t, r)| placed.contains_rect(*r) && t.starts_with('V'))
        .collect();
    assert_eq!(parts.len(), 3, "{parts:?}");
    assert!(
        parts
            .iter()
            .all(|(_, r)| (r.top() - parts[0].1.top()).abs() < 0.01)
    );
    assert!(parts[0].0.starts_with("V5 ") && parts[0].0.ends_with(", "));
    assert!(parts[2].0.starts_with("V1 ") && !parts[2].0.ends_with(", "));
    // Each after its swatch: 18 and the gap after the part before it.
    for w in parts.windows(2) {
        let gap = w[1].1.left() - w[0].1.right();
        assert!((gap - 18.0 - crate::layout::KEY_GAP).abs() < 0.01, "{gap}");
    }
}

#[test]
fn an_overlaid_rows_tallest_reading_is_a_line_a_trace() {
    use crate::probe::tallest;
    use crate::rows::Row;
    let ctx = egui::Context::default();
    let palette = palette();
    let mut heights = (0.0, 0.0, 0.0);
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let row = Row::Trace(0);
        heights = (
            tallest(ui, row, 1, None, &palette),
            tallest(ui, row, 3, None, &palette),
            tallest(ui, row, 3, Some("under range"), &palette),
        );
    });
    out.textures_delta.clear();
    let (one, three, worded) = heights;
    let line = (three - one) / 2.0;
    assert!(line > 5.0, "{one} and {three}");
    // The host's word goes on its trace's line, not one of its own.
    assert_eq!(worded, three);
}

#[test]
fn a_reading_inside_an_overlaid_row_keeps_clear_of_each_of_its_traces() {
    const GREEN: egui::Color32 = egui::Color32::from_rgb(0, 200, 0);
    const MAGENTA: egui::Color32 = egui::Color32::from_rgb(230, 0, 230);
    let sidecar = overlaid_sidecar(
        "[[overlay]]\nscale = \"shared\"\ntraces = [{ channel = \"V5\", colour = \"#0000e6\" }, \
         { channel = \"V3\", colour = \"#00c800\" }, { channel = \"V1\", colour = \"#e600e6\" }]\n",
    );
    let h0 = overlaid(Some(&sidecar), &[V5, V3, V1], 4_000..6_000);
    let s = drawn(&h0);
    let row = s.layout.traces[0];
    let (lo, hi) = s.traces[0].1;
    let y = |v: f64| row.bottom() - ((v - lo) / (hi - lo)) as f32 * row.height();
    // The pointer on V3: a reading at its height would cover V3, so it moves clear of all three.
    for volts in [3.3, 1.8] {
        let mut h = overlaid(Some(&sidecar), &[V5, V3, V1], 4_000..6_000);
        let p = Pos2::new(row.center().x, y(volts));
        h.event(egui::Event::PointerMoved(p));
        h.step();
        let placed = drawn(&h).placed.expect("a reading placed").shrink(1.0);
        assert!(row.contains_rect(placed), "inside the row");
        for colour in [egui::Color32::from_rgb(0, 0, 230), GREEN, MAGENTA] {
            let over = vertices_of(&h, row, colour)
                .into_iter()
                .any(|q| placed.contains(q));
            assert!(!over, "{volts} V: {placed:?} over a trace");
        }
    }
}
