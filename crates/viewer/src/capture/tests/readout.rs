//! The cursor readout and the Measurements panel.

use escapement_tickwave_egui::view::readouts::format_value;

use super::*;

/// The cursor readout's A, B and Δt are polite live regions, as the web view's readout is.
#[test]
fn the_cursor_readout_is_a_live_region() {
    let size = egui::vec2(1000.0, 700.0);
    let mut capture = Scene::energy(size);
    let ctx = capture.ctx.clone();
    let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        ..Default::default()
    };
    let output = ctx.run_ui(input, |ui| capture.show(ui, &palette));
    let update = output.platform_output.accesskit_update.as_ref().unwrap();
    let mut live: Vec<String> = (update.nodes.iter())
        .filter(|(_, n)| n.live() == Some(egui::accesskit::Live::Polite))
        .filter_map(|(_, n)| n.value().or(n.label()).map(str::to_owned))
        .collect();
    output.drop_without_applying_deltas();
    live.sort();
    assert_eq!(live, ["A", "B", "Δt"].map(|name| format!("{name}  {NONE}")));
}

/// A measurement cell with no value reads "–", as every line does: an analog row's B and Δ
/// with B not placed, on energy, and a lane's pulse at A inside a gap, middle-gap's A at
/// 650 µs. No label says "—".
#[test]
fn a_cell_with_no_value_reads_none() {
    let ctx = context(false);
    let labels = |name: &str, a: i64| {
        let mut capture = Scene::new(&ctx, fixture(name), None, egui::vec2(1400.0, 900.0));
        capture.measurements.open = true;
        capture.cursors.place_at(a);
        capture.settled();
        let nodes = capture.drawn(vec![]);
        nodes.into_iter().map(|(l, _)| l).collect::<Vec<_>>()
    };
    let energy = labels("energy.tickwave", 48_000);
    assert!(energy.contains(&format!("Δ  {NONE}")), "{energy:?}");
    let gap = labels("middle-gap.tickwave", 650_000);
    assert!(gap.contains(&format!("A  {NONE}")), "{gap:?}");
    for label in energy.iter().chain(&gap) {
        assert!(!label.contains('—'), "{label:?}");
    }
}

/// SWCLK's periods over identify-swd's every edge, as the readout gives them after a name.
const SWCLK: &str = "count 7,642 min 999\u{a0}ns median 1.000\u{a0}µs max 2.324735\u{a0}ms \
    clock 999.95\u{a0}kHz mean of 7,315 of 7,642 periods";

const SWDIO: &str = "count 936 min 12\u{a0}ns median 5.000\u{a0}µs max 2.331217\u{a0}ms \
    clock 169.767\u{a0}kHz mean of 815 of 936 periods";

/// identify-swd's readout over every edge, each figure read, in the web view's words: the
/// cursor line with Δt's rate, each lane's pulse at A and its periods from A to B, then the
/// selection's span, its edge counts and the first lane's periods. The counts are the export's
/// own, (122348 - 60) / 8 and (15052 - 60) / 8, and SWCLK's 7,643 rising edges make 7,642
/// periods, as the web's test has them; 14 ms is 71.428571 Hz. B before A gives the same
/// periods, and Δt's rate is its length's.
#[test]
fn the_readouts_lines_on_identify_swd() {
    let span = 376_000_000..390_000_000;
    let mut capture = Scene::measured(
        "identify-swd.tickwave",
        [span.start, span.end],
        span,
        egui::vec2(1400.0, 900.0),
    );
    let lines = capture.settled();
    assert_eq!(
        lines,
        [
            "A 376.000000\u{a0}ms B 390.000000\u{a0}ms Δt 14.000000\u{a0}ms (71.428571\u{a0}Hz)",
            "SWCLK high at least 376.719436\u{a0}ms",
            "SWDIO high at least 376.845415\u{a0}ms",
            &format!("SWCLK from A to B {SWCLK}"),
            &format!("SWDIO from A to B {SWDIO}"),
            "Selection 376.000000\u{a0}ms to 390.000000\u{a0}ms Δt 14.000000\u{a0}ms",
            "SWCLK 15,286 edges SWDIO 1,874 edges",
            &format!("Periods of SWCLK {SWCLK}"),
        ]
    );
    capture.cursors.clear();
    capture.cursors.place_at(390_000_000);
    capture.cursors.place_at(376_000_000);
    let back = capture.settled();
    assert_eq!(
        back[0],
        "A 390.000000\u{a0}ms B 376.000000\u{a0}ms Δt −14.000000\u{a0}ms (71.428571\u{a0}Hz)"
    );
    assert_eq!(back[3..5], lines[3..5]);
}

/// Δt gives the rate one period that long makes, B before A too: 14 ms is 71.428571 Hz.
#[test]
fn the_dt_reads_its_rate() {
    let mut capture = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1400.0, 900.0),
    );
    let dt = |capture: &mut Scene| {
        let nodes = capture.drawn(vec![]);
        let label = nodes.into_iter().map(|(l, _)| l);
        label.filter(|l| l.starts_with("Δt")).collect::<Vec<_>>()
    };
    capture.cursors.place_at(376_000_000);
    capture.cursors.place_at(390_000_000);
    assert_eq!(
        dt(&mut capture),
        ["Δt  14.000000\u{a0}ms (71.428571\u{a0}Hz)"]
    );
    capture.cursors.clear();
    capture.cursors.place_at(390_000_000);
    capture.cursors.place_at(376_000_000);
    assert_eq!(
        dt(&mut capture),
        ["Δt  −14.000000\u{a0}ms (71.428571\u{a0}Hz)"]
    );
}

/// The energy example's V and I codes for sample `i`, in mV and nA: the `pair` of
/// crates/format/examples/energy.rs.
fn pair(i: u64) -> (u64, u64) {
    let step = (i / 50) % 4;
    (
        3300 - 5 * step + i % 3,
        1_000_000 + 250_000 * step + (i * 7919) % 1000,
    )
}

/// Channel `c`'s statistics line worked from `codes`, a sample every 10 µs, each `scale` of
/// its unit, and the integral's name and unit.
fn worked(c: &ChannelInfo, codes: &[u128], scale: f64, integral: [&str; 2]) -> String {
    let value = |v: f64, r: Option<f64>, unit: &str| {
        format_value(v, r, unit, c.significant.map(u32::from)).unwrap()
    };
    let resolution = c.resolution.map(|r| r.step());
    let (min, max) = (codes.iter().min().unwrap(), codes.iter().max().unwrap());
    let sum: u128 = codes.iter().sum();
    let mean = sum as f64 / codes.len() as f64 * scale;
    format!(
        "{} samples {} min {} mean {} max {} {} {}",
        c.name,
        codes.len(),
        value(*min as f64 * scale, resolution, &c.unit),
        value(mean, resolution, &c.unit),
        value(*max as f64 * scale, resolution, &c.unit),
        integral[0],
        value(sum as f64 * scale * 1e-5, None, integral[1]),
    )
}

/// The energy fixture's readout: each analog row's values at A and B worked from the
/// example's codes, its lanes' pulses, and over the selection, the first 100 samples, each
/// analog or derived row's statistics worked from the codes, power as V times I; 500 µs is
/// 2 kHz. Then with no channel shown, the selection's line alone.
#[test]
fn the_readouts_lines_on_energy() {
    let mut capture = Scene::energy(egui::vec2(1400.0, 1200.0));
    capture.measurements.open = true;
    // Samples 50 and 100.
    capture.cursors.place_at(48_000);
    capture.cursors.place_at(96_000);
    capture.state.selection = Some(0..96_000);
    let lines = capture.settled();
    // The window's statistics would read a float channel whole as it opens.
    let measured = capture.viewer.answer().unwrap().statistics.clone();
    assert_eq!(measured.len(), 1, "the selection's alone");
    assert_eq!(measured[0].interval, 0..96_000);
    let channel = |name: &str| {
        let c = capture.viewer.recording(|r| r.channel(name)).unwrap();
        capture.channels[c].clone()
    };
    let (v, i, p) = (channel("V"), channel("I"), channel("P"));
    let codes = |f: fn((u64, u64)) -> u128| (0..100).map(|k| f(pair(k))).collect::<Vec<_>>();
    let stats = [
        worked(&v, &codes(|(v, _)| v.into()), 1e-3, ["integral", "V·s"]),
        worked(&i, &codes(|(_, i)| i.into()), 1e-9, ["charge", "C"]),
        worked(
            &p,
            &codes(|(v, i)| u128::from(v * i)),
            1e-12,
            ["energy", "J"],
        ),
    ];
    let (a, b) = (pair(50), pair(100));
    let figure = |v: f64, c: &ChannelInfo| {
        format_value(
            v,
            c.resolution.map(|r| r.step()),
            &c.unit,
            c.significant.map(u32::from),
        )
        .unwrap()
    };
    let analog = |c: &ChannelInfo, at: f64, to: f64, delta: &str| {
        let (fa, fb) = (figure(at, c), figure(to, c));
        format!("{} A {fa} B {fb} Δ {delta}", c.name)
    };
    let power = |(v, i): (u64, u64)| (v * i) as f64 * 1e-12;
    let mut want = vec![
        "A 500.00\u{a0}µs B 1.00000\u{a0}ms Δt 500.00\u{a0}µs (2.00000\u{a0}kHz)".to_owned(),
        // 3,297 and 3,291 mV. 1,250,950 and 1,500,900 nA read to four figures, 1 µA, and so does
        // what lies between them. P states no figures, so it takes its operands' four.
        analog(&v, a.0 as f64 * 1e-3, b.0 as f64 * 1e-3, "−6\u{a0}mV"),
        // From A to B: 1.2506 mA over 500 µs, and 4.122 mW.
        analog(&i, a.1 as f64 * 1e-9, b.1 as f64 * 1e-9, "250\u{a0}µA") + " charge 625.3\u{a0}nC",
        analog(&p, power(a), power(b), "815\u{a0}µW") + " energy 2.061\u{a0}µJ",
        "range low at least 5.00000\u{a0}ms".into(),
        "under_range low at least 3.12500\u{a0}ms".into(),
        // From the second edge of its pulse at tick 0.
        "DIO0 low 1.04167\u{a0}ms 1/width 960.000\u{a0}Hz period 2.08333\u{a0}ms 480.000\u{a0}Hz \
         duty 50.0000\u{a0}%"
            .into(),
        "range from A to B fewer than two rising edges".into(),
        "under_range from A to B fewer than two rising edges".into(),
        "DIO0 from A to B fewer than two rising edges".into(),
        "Selection 0\u{a0}ns to 1.00000\u{a0}ms Δt 1.00000\u{a0}ms".into(),
        "range 0 edges under_range 0 edges DIO0 2 edges".into(),
        "Periods of range fewer than two rising edges".into(),
    ];
    want.extend(stats);
    assert_eq!(lines, want);
    capture.traces.clear();
    capture.lanes.clear();
    assert_eq!(capture.settled(), [want[0].as_str(), want[10].as_str()]);
}

/// A readout overtaken waits again, each figure a "…" in the figures font where it will go,
/// in a panel that keeps the room the first one took: identify-swd's cursors and selection
/// moved from every edge to the first read's.
#[test]
fn each_figure_waits_in_the_figures_font_until_read() {
    let span = 376_000_000..390_000_000;
    let mut capture = Scene::measured(
        "identify-swd.tickwave",
        [span.start, span.end],
        span,
        egui::vec2(1400.0, 900.0),
    );
    capture.settled();
    let room = capture.measurements.height(0.0, f32::INFINITY);
    capture.cursors.clear();
    capture.cursors.place_at(377_090_000);
    capture.cursors.place_at(377_145_000);
    capture.state.selection = Some(377_090_000..377_145_000);
    let output = capture.frame(vec![]);
    let lines = copied(&capture);
    let palette = Palette::from_visuals(&capture.ctx.style_of(egui::Theme::Light).visuals);
    // Each "…" a figure waits as, and whether it is in the figures font.
    let mut waiting = vec![];
    for shape in &output.shapes {
        let egui::Shape::Text(t) = &shape.shape else {
            continue;
        };
        let job = &t.galley.job;
        for section in &job.sections {
            let range = section.byte_range.start.0..section.byte_range.end.0;
            if job.text[range] == *WAITING {
                waiting.push(section.format.font_id == palette.figures);
            }
        }
    }
    output.drop_without_applying_deltas();
    assert_eq!(
        lines[1..],
        [
            "SWCLK …",
            "SWDIO …",
            "SWCLK from A to B …",
            "SWDIO from A to B …",
            "Selection 377.090000\u{a0}ms to 377.145000\u{a0}ms Δt 55.000\u{a0}µs",
            "SWCLK … SWDIO …",
            "Periods of SWCLK …",
        ]
    );
    // The two lanes' periods from A to B, their counts, and the selection's periods.
    assert_eq!(waiting, [true; 5]);
    assert_eq!(capture.measurements.height(0.0, f32::INFINITY), room);
}

/// The Measurements panel keeps the room its lines have taken as they go, so nothing above it
/// moves: Clear leaves one line of energy's fifteen, and the graph's foot stays.
#[test]
fn the_panel_keeps_its_room_as_lines_go() {
    let mut capture = Scene::energy(egui::vec2(1400.0, 1200.0));
    let unmeasured = foot(&capture.drawn(vec![]));
    capture.measurements.open = true;
    capture.cursors.place_at(48_000);
    capture.cursors.place_at(96_000);
    capture.state.selection = Some(0..96_000);
    assert_eq!(capture.settled().len(), 16);
    let nodes = capture.drawn(vec![]);
    let measured = foot(&nodes);
    assert!(
        measured < unmeasured - 100.0,
        "{measured} under {unmeasured}"
    );
    capture.click_drawn(at(&nodes, "Clear").center());
    assert_eq!(capture.settled(), Vec::<String>::new());
    let nodes = capture.drawn(vec![]);
    at(&nodes, "Place cursor A to measure channels.");
    assert_eq!(foot(&nodes), measured);
}

/// The panel leaves the plot the least height its rows take, so that none goes out of sight, up to
/// `MOST` of the view.
#[test]
fn the_panel_leaves_the_plots_rows_in_sight() {
    let room = |height: f32| {
        let mut capture = Scene::energy(egui::vec2(1400.0, height));
        capture.measurements.open = true;
        capture.cursors.place_at(48_000);
        capture.cursors.place_at(96_000);
        capture.state.selection = Some(0..96_000);
        assert_eq!(capture.settled().len(), 16);
        capture.drawn(vec![]);
        (
            capture.measurements_most(height),
            height - capture.plot_least,
        )
    };
    let (most, left) = room(900.0);
    assert!(left < MOST * 900.0, "{left}");
    assert_eq!(most, left);
    let (most, left) = room(2000.0);
    assert!(left > most, "{left}");
    assert_eq!(most, MOST * 2000.0);
}

/// In the app's own type and spacing the plot's time axis shows whole over the panel, in a window of
/// 1440 by 900 and in one too short for the plot's rows, which run on under it.
#[test]
fn the_panel_cuts_nothing_off_the_plots_axis() {
    for height in [900.0, 817.0, 560.0] {
        let size = egui::vec2(1400.0, height);
        let mut capture = Scene::desktop(fixture("energy.tickwave"), None, size);
        capture.measurements.open = true;
        capture.cursors.place_at(48_000);
        capture.cursors.place_at(96_000);
        capture.state.selection = Some(0..96_000);
        for _ in 0..4 {
            capture.settled();
        }
        let output = capture.frame(vec![]);
        let mut labels = 0;
        for s in &output.shapes {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.text().ends_with("\u{a0}ms")
            {
                let label = t.visual_bounding_rect();
                let whole = s.clip_rect.contains_rect(label);
                assert!(whole, "at {height} {label:?} is cut off");
                labels += 1;
            }
        }
        assert!(labels > 10, "at {height} {labels}");
        output.drop_without_applying_deltas();
    }
}

/// In a window too short for the plot's rows and the panel, its lines take `LEAST` of the room
/// under the toolbar, and scroll past it: energy's fifteen lines.
#[test]
fn the_panel_takes_at_most_its_share_of_the_window() {
    let size = egui::vec2(1400.0, 500.0);
    let mut capture = Scene::energy(size);
    capture.measurements.open = true;
    capture.cursors.place_at(48_000);
    capture.cursors.place_at(96_000);
    capture.state.selection = Some(0..96_000);
    assert_eq!(capture.settled().len(), 16);
    capture.drawn(vec![]);
    let ctx = capture.ctx.clone();
    let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
    let mut line = 0.0;
    ctx.run_ui(egui::RawInput::default(), |ui| {
        line = measurements::row_height(ui, &palette);
    })
    .drop_without_applying_deltas();
    let room = capture.measurements.height(0.0, f32::INFINITY);
    assert!(15.0 * line > size.y * LEAST, "the lines fit: {line}");
    assert!(room <= size.y * LEAST, "{room}");
    assert!(room > size.y * LEAST - 2.0 * line, "{room}");
    // In a shorter window it takes no more than its share of that: from its first line, V's
    // cells, to the cursor row's Clear.
    let size = egui::vec2(1400.0, 380.0);
    capture.size = size;
    let nodes = capture.drawn(vec![]);
    let first = (nodes.iter())
        .filter(|(l, _)| l == "V")
        .map(|(_, r)| r.top())
        .fold(f32::NEG_INFINITY, f32::max);
    let panel = at(&nodes, "Clear").top() - first;
    assert!(panel <= size.y * LEAST, "{panel}");
}

/// The periods menu starts on the first lane, and choosing another gives its periods: SWDIO's
/// over the selection are its periods from A to B over the same span.
#[test]
fn the_periods_menu_changes_the_periods_line() {
    let span = 376_000_000..390_000_000;
    let mut capture = Scene::measured(
        "identify-swd.tickwave",
        [span.start, span.end],
        span,
        egui::vec2(1400.0, 900.0),
    );
    let last = |lines: Vec<String>| lines.last().unwrap().clone();
    assert_eq!(last(capture.settled()), format!("Periods of SWCLK {SWCLK}"));
    let shut = capture.drawn(vec![]);
    capture.click_drawn(at(&shut, "Channel for periods").center());
    let open = capture.drawn(vec![]);
    let (_, item) = (open.iter())
        .find(|node| node.0 == "SWDIO" && !shut.contains(node))
        .expect("SWDIO in the menu");
    capture.click_drawn(item.center());
    assert_eq!(last(capture.settled()), format!("Periods of SWDIO {SWDIO}"));
    // With SWDIO hidden, the first lane's again.
    let swdio = capture.viewer.recording(|r| r.channel("SWDIO")).unwrap();
    capture.lanes.retain(|&c| c != swdio);
    assert_eq!(last(capture.settled()), format!("Periods of SWCLK {SWCLK}"));
}

/// Whether Copy is off in `output`.
fn copy_off(output: &egui::FullOutput) -> bool {
    let update = output.platform_output.accesskit_update.as_ref().unwrap();
    let (_, copy) = (update.nodes.iter())
        .find(|(_, n)| n.label() == Some("Copy"))
        .expect("Copy");
    copy.is_disabled()
}

/// Copy is off with nothing to copy, copies the cursor line alone with the panel shut, and
/// with it open, every line it shows, in the web view's words. A span alone has its line to
/// copy with the panel open, and none with it shut. At each step Copy is off exactly where the
/// frame left nothing to copy.
#[test]
fn copy_copies_every_line_shown() {
    let mut capture = Scene::open(
        fixture("identify-swd.tickwave"),
        None,
        egui::vec2(1400.0, 900.0),
    );
    let off = |capture: &mut Scene| {
        let output = capture.frame(vec![]);
        let off = copy_off(&output);
        output.drop_without_applying_deltas();
        let lines = copied(capture);
        assert_eq!(off, lines.is_empty(), "{lines:?}");
        off
    };
    assert!(off(&mut capture));
    let copy = |capture: &mut Scene| {
        let nodes = capture.drawn(vec![]);
        let mut texts = vec![];
        for events in click(at(&nodes, "Copy").center()) {
            let output = capture.frame(events);
            texts.extend(copy_texts(&output));
            output.drop_without_applying_deltas();
        }
        texts
    };
    capture.cursors.place_at(376_000_000);
    capture.drawn(vec![]);
    assert!(!off(&mut capture));
    assert_eq!(copy(&mut capture), ["A 376.000000\u{a0}ms"]);
    capture.measurements.open = true;
    capture.cursors.place_at(390_000_000);
    capture.state.selection = Some(376_000_000..390_000_000);
    let lines = capture.settled();
    assert_eq!(lines.len(), 8);
    assert!(!off(&mut capture));
    assert_eq!(copy(&mut capture), [lines.join("\n")]);
    capture.cursors.clear();
    assert!(!off(&mut capture));
    capture.measurements.open = false;
    assert!(off(&mut capture));
}

/// Copy is off in the frame Escape clears the cursors with the panel open, as that frame shows
/// nothing to copy: the cells it showed for A the frame before don't count.
#[test]
fn copy_is_off_in_the_frame_escape_clears_the_cursors() {
    let mut capture = Scene::energy(egui::vec2(1400.0, 1200.0));
    capture.measurements.open = true;
    capture.click_plot();
    let output = capture.frame(vec![pressed(egui::Key::Escape)]);
    let off = copy_off(&output);
    output.drop_without_applying_deltas();
    assert_eq!(capture.cursors.ticks(), [None, None], "Escape cleared them");
    assert!(off);
}

/// A frame in which Enter places B on the focused plot and Copy is clicked copies what that
/// frame shows: A, B and Δt, and each cell waiting for the read of both, not the cells read for
/// A alone.
#[test]
fn copy_in_the_frame_a_key_places_b_copies_what_that_frame_shows() {
    let mut capture = Scene::energy(egui::vec2(1400.0, 1200.0));
    capture.measurements.open = true;
    capture.click_plot();
    let to = at(&capture.drawn(vec![]), "Copy").center();
    let button = |pressed| egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let events = vec![
        pressed(egui::Key::Enter),
        egui::Event::PointerMoved(to),
        button(true),
        button(false),
    ];
    let output = capture.frame(events);
    let texts = copy_texts(&output);
    output.drop_without_applying_deltas();
    assert!(capture.cursors.ticks()[1].is_some(), "Enter placed B");
    assert!(copied(&capture).iter().any(|l| l.contains(WAITING)));
    assert_eq!(texts, [copied(&capture).join("\n")]);
}

/// The timing log's line gives the panel's reads once, after what the graph drew last, and
/// none with the panel shut. Frames that draw no graph, every channel hidden, keep the graph's
/// part and give their own reads.
#[cfg(feature = "figures")]
#[test]
fn the_figures_line_gives_the_panels_reads_once() {
    let mut capture = Scene::energy(egui::vec2(1400.0, 1200.0));
    capture.measurements.open = true;
    capture.state.selection = Some(0..96_000);
    capture.settled();
    let shown = capture.figures_line();
    let parts: Vec<&str> = shown.split(" ; ").collect();
    assert_eq!(parts.len(), 3, "{shown}");
    capture.traces.clear();
    capture.lanes.clear();
    for _ in 0..3 {
        capture.drawn(vec![]);
    }
    let hidden = capture.figures_line();
    assert_eq!(
        hidden.split(" ; ").collect::<Vec<_>>(),
        [parts[0], parts[1], "0 1"]
    );
    capture.measurements.open = false;
    capture.drawn(vec![]);
    assert_eq!(capture.figures_line(), [parts[0], parts[1]].join(" ; "));
}

/// Every line of the readout is a polite live region, as the web view's readout is: each
/// line's own label, and each of a cursor row's cells.
#[test]
fn each_readout_line_is_a_live_region() {
    let mut capture = Scene::energy(egui::vec2(1400.0, 1200.0));
    capture.measurements.open = true;
    capture.cursors.place_at(48_000);
    capture.cursors.place_at(96_000);
    capture.state.selection = Some(0..96_000);
    let lines = capture.settled();
    let output = capture.frame(vec![]);
    let update = output.platform_output.accesskit_update.as_ref().unwrap();
    let live: Vec<String> = (update.nodes.iter())
        .filter(|(_, n)| n.live() == Some(egui::accesskit::Live::Polite))
        .filter_map(|(_, n)| n.value().or(n.label()).map(str::to_owned))
        .collect();
    output.drop_without_applying_deltas();
    let names: Vec<&str> = capture.channels.iter().map(|c| c.name.as_str()).collect();
    for line in &lines[1..] {
        let first = line.split(' ').next().unwrap();
        let periods = line.strip_prefix("Periods of range ");
        let cells = names.contains(&first) && line.split(' ').nth(1) != Some("from");
        match periods {
            Some(figures) => assert!(live.iter().any(|l| l == figures), "{line} in {live:?}"),
            // A row's cells, its name the first, each live.
            None if cells && !line.contains("samples") && !line.contains(" edges") => {
                assert!(live.iter().any(|l| l == first), "{first} in {live:?}");
            }
            None => assert!(live.iter().any(|l| l == line), "{line} in {live:?}"),
        }
    }
}

/// Over a span holding a gap, the readout says so beside the lane's edges, its periods and its
/// periods from A to B: middle-gap's A, a 10 µs clock from 400 µs not known from 600 to
/// 700 µs, holds 20 edges from 500 µs to the gap and 39 from 705 µs to 900 µs, and 9 periods
/// before the gap and 19 after, with the one that ends on cursor B and as the selection does.
#[test]
fn a_gap_in_the_span_is_said() {
    let mut capture = Scene::measured(
        "middle-gap.tickwave",
        [500_000, 900_000],
        500_000..900_000,
        egui::vec2(1400.0, 900.0),
    );
    let a = |n: u32| {
        format!(
            "count {n} min 10.000\u{a0}µs median 10.000\u{a0}µs max 10.000\u{a0}µs clock \
             100.0000\u{a0}kHz mean of {n} periods 1 gap in span"
        )
    };
    let lines = capture.settled();
    assert_eq!(
        lines[3..],
        [
            format!("A from A to B {}", a(28)),
            "B from A to B fewer than two rising edges".into(),
            "Selection 500.000\u{a0}µs to 900.000\u{a0}µs Δt 400.000\u{a0}µs".into(),
            "A 59 edges, 1 gap in span B 0 edges".into(),
            format!("Periods of A {}", a(28)),
        ]
    );
    // Cursors on two rises ten periods apart, then one with B where the gap starts: it isn't
    // between them, and A's last rise before it is at 590 µs.
    let mut between = |a, b| {
        capture.cursors.clear();
        capture.cursors.place_at(a);
        capture.cursors.place_at(b);
        capture.settled().swap_remove(3)
    };
    let line = between(410_000, 510_000);
    assert!(
        line.contains("count 10 min") && line.ends_with("mean of 10 periods"),
        "{line}"
    );
    let line = between(500_000, 600_000);
    assert!(
        line.contains("count 9 min") && line.ends_with("mean of 9 periods"),
        "{line}"
    );
}

/// Over a pause nothing is measured: no charge, energy or integral, as no least or mean.
#[test]
fn an_integral_over_nothing_measured_reads_none() {
    let mut capture = Scene::energy(egui::vec2(1400.0, 1200.0));
    capture.measurements.open = true;
    capture.cursors.clear();
    capture.state.selection = Some(1_800_000..1_900_000);
    let lines = capture.settled();
    let analog: Vec<&String> = lines.iter().filter(|l| l.contains(" samples ")).collect();
    let none = |name: &str, integral: &str| {
        format!("{name} samples 0 min {NONE} mean {NONE} max {NONE} {integral} {NONE}")
    };
    let want = [
        none("V", "integral"),
        none("I", "charge"),
        none("P", "energy"),
    ];
    assert_eq!(analog, want.iter().collect::<Vec<_>>());
}

/// paged-gaps' A has 100 gaps, its list in pages: from 10 µs to 50 µs it rises at 12 µs to
/// 48 µs and falls at 10 µs to 46 µs, 20 edges, and has a gap in each odd cycle, 3 to 11,
/// so 4 periods of the 9 between those rising edges. From 13.5 µs, where cycle 3's gap ends,
/// to 16 µs it falls once and meets no gap.
#[test]
fn a_paged_gap_list_is_counted() {
    let mut capture = Scene::measured(
        "paged-gaps.tickwave",
        [10_000, 50_000],
        10_000..50_000,
        egui::vec2(1400.0, 900.0),
    );
    let a = "count 4 min 4.000\u{a0}µs median 4.000\u{a0}µs max 4.000\u{a0}µs clock \
        250.00\u{a0}kHz mean of 4 periods 5 gaps in span";
    let lines = capture.settled();
    assert_eq!(
        lines[3..],
        [
            format!("A from A to B {a}"),
            "B from A to B fewer than two rising edges".into(),
            "Selection 10.000\u{a0}µs to 50.000\u{a0}µs Δt 40.000\u{a0}µs".into(),
            "A 20 edges, 5 gaps in span B 0 edges".into(),
            format!("Periods of A {a}"),
        ]
    );
    capture.state.selection = Some(13_500..16_000);
    let lines = capture.settled();
    assert_eq!(lines[lines.len() - 2], "A 1 edge B 0 edges");
}

/// The node labelled `label` in a frame's, no-break spaces read as spaces.
fn slot(scene: &mut Scene, label: &str) -> Option<Node> {
    let output = scene.frame(vec![]);
    let nodes = nodes_of(&output);
    output.drop_without_applying_deltas();
    nodes.into_iter().find(|n| n.label == label)
}

/// Clicks the readout's time `label`, and gives the box it opens for cursor `name`.
#[track_caller]
fn open_box(scene: &mut Scene, label: &str, name: &str) -> Node {
    let button = slot(scene, label).expect("the time as a button");
    assert_eq!(button.role, egui::accesskit::Role::Button);
    scene.click_drawn(button.rect.center());
    scene.drawn(vec![]);
    slot(scene, &format!("Time of cursor {name}")).expect("the box")
}

/// Types `text` in place of what the box with the focus holds, and Enter.
fn enter(scene: &mut Scene, text: &str) {
    scene.drawn(vec![pressed_with(egui::Key::A, egui::Modifiers::COMMAND)]);
    scene.drawn(vec![egui::Event::Text(text.into())]);
    scene.drawn(vec![pressed(egui::Key::Enter)]);
}

/// Whether a frame paints `text`, no-break spaces read as spaces.
fn paints(scene: &mut Scene, text: &str) -> bool {
    let output = scene.frame(vec![]);
    let found = output.shapes.iter().any(|s| match &s.shape {
        egui::Shape::Text(t) => t.galley.text().replace('\u{a0}', " ") == text,
        _ => false,
    });
    output.drop_without_applying_deltas();
    found
}

fn focused(scene: &Scene) -> Option<egui::Id> {
    scene.ctx.memory(egui::Memory::focused)
}

/// The energy fixture over 5 ms to 20 ms, A at 10 ms and B at 15 ms: a tick of its
/// clock is a 96th of a microsecond.
fn two_cursors() -> Scene {
    let mut scene = Scene::energy(egui::vec2(1000.0, 700.0));
    scene.cursors.place_at(960_000);
    scene.cursors.place_at(1_440_000);
    scene.drawn(vec![]);
    scene
}

const A: &str = "A  10.00000 ms";
const B: &str = "B  15.00000 ms";

#[test]
fn a_time_typed_over_a_cursors_moves_it_there_and_shows_it() {
    let mut scene = two_cursors();
    let (a, b) = (slot(&mut scene, A).unwrap(), slot(&mut scene, B).unwrap());
    let typed = open_box(&mut scene, A, "A");
    assert_eq!(typed.value, "10.00000 ms");
    // In the place of the time it was, moving nothing beside it.
    assert!(a.rect.contains_rect(typed.rect), "{:?}", typed.rect);
    assert_eq!(typed.rect.right(), a.rect.right());
    assert_eq!(slot(&mut scene, B).unwrap().rect, b.rect);
    let window = scene.state.window.clone();
    enter(&mut scene, "12 ms");
    assert_eq!(scene.cursors.ticks(), [Some(1_152_000), Some(1_440_000)]);
    assert_eq!(scene.state.window, window, "in view already");
    // The plot has the focus: its keys work.
    scene.drawn(vec![pressed(egui::Key::Home)]);
    scene.drawn(vec![]);
    assert_ne!(scene.state.window, window);
    scene.state.window = window;
    // B, a number alone in the unit shown, and out of the window, which goes along.
    // Its text is all chosen, so typing takes its place.
    open_box(&mut scene, B, "B");
    scene.drawn(vec![egui::Event::Text("1".into())]);
    scene.drawn(vec![pressed(egui::Key::Enter)]);
    scene.drawn(vec![]);
    assert_eq!(scene.cursors.ticks(), [Some(1_152_000), Some(96_000)]);
    let Window::At(w) = scene.state.window.clone() else {
        panic!("a window of its own");
    };
    assert!(w.contains(&96_000) && w.end - w.start == 1_440_000, "{w:?}");
}

#[test]
fn text_that_is_no_time_or_outside_the_capture_leaves_the_box_open_and_marked() {
    let mut scene = two_cursors();
    open_box(&mut scene, A, "A");
    let id = focused(&scene);
    enter(&mut scene, "soon");
    assert!(paints(&mut scene, "Write a time as \"12.4 ms\""));
    let invalid = |scene: &mut Scene| {
        let output = scene.frame(vec![]);
        let update = output.platform_output.accesskit_update.as_ref().unwrap();
        let box_ = (update.nodes.iter()).find(|(_, n)| n.label() == Some("Time of cursor A"));
        let invalid = box_.map(|(_, n)| n.invalid().is_some());
        output.drop_without_applying_deltas();
        invalid
    };
    assert_eq!(invalid(&mut scene), Some(true));
    assert_eq!(focused(&scene), id, "to type on");
    scene.drawn(vec![egui::Event::Text("!".into())]);
    assert_eq!(invalid(&mut scene), Some(false), "typed on");
    enter(&mut scene, "9 s");
    let end = format_interval(scene.length, scene.timebase, scene.cursor_step);
    let said = format!("The capture goes from 0 ns to {end}").replace('\u{a0}', " ");
    assert!(paints(&mut scene, &said), "{said}");
    enter(&mut scene, "-1 ms");
    assert!(paints(&mut scene, &said), "before the start");
    assert_eq!(scene.cursors.ticks(), [Some(960_000), Some(1_440_000)]);
}

#[test]
fn escape_or_the_focus_going_elsewhere_leaves_the_cursor() {
    let mut scene = two_cursors();
    let placed = scene.cursors.ticks();
    open_box(&mut scene, A, "A");
    scene.drawn(vec![egui::Event::Text("12".into())]);
    scene.drawn(vec![pressed(egui::Key::Escape)]);
    scene.drawn(vec![]);
    assert_eq!(scene.cursors.ticks(), placed);
    assert!(slot(&mut scene, A).is_some());
    // The focus is the plot's again: Escape there clears.
    scene.drawn(vec![pressed(egui::Key::Escape)]);
    scene.drawn(vec![]);
    assert_eq!(scene.cursors.ticks(), [None, None]);

    let mut scene = two_cursors();
    open_box(&mut scene, A, "A");
    scene.drawn(vec![egui::Event::Text("12".into())]);
    scene.drawn(vec![pressed(egui::Key::Tab)]);
    scene.drawn(vec![]);
    assert_eq!(scene.cursors.ticks(), placed);
    assert!(slot(&mut scene, A).is_some());
    // A click on the plot closes it too, and places a cursor of its own.
    open_box(&mut scene, A, "A");
    scene.drawn(vec![egui::Event::Text("12".into())]);
    let nodes = scene.drawn(vec![]);
    let plot = nodes
        .iter()
        .find(|(l, _)| l.starts_with("Plot."))
        .unwrap()
        .1;
    scene.click_drawn(plot.center());
    scene.drawn(vec![]);
    let [a, b] = scene.cursors.ticks();
    assert!(a.is_some() && a != Some(1_152_000) && b.is_none(), "{a:?}");
}

#[test]
fn enter_on_a_time_opens_its_box_and_enter_there_with_it_as_it_was_closes_it() {
    let mut scene = two_cursors();
    for _ in 0..60 {
        scene.drawn(vec![pressed(egui::Key::Tab)]);
        let output = scene.frame(vec![]);
        let update = output.platform_output.accesskit_update.as_ref().unwrap();
        let on = (update.nodes.iter()).find(|(id, _)| *id == update.focus);
        let on_b = on
            .and_then(|(_, n)| n.label())
            .is_some_and(|l| l.starts_with("B  "));
        output.drop_without_applying_deltas();
        if on_b {
            break;
        }
    }
    scene.drawn(vec![pressed(egui::Key::Enter)]);
    scene.drawn(vec![]);
    assert!(slot(&mut scene, "Time of cursor B").is_some());
    scene.drawn(vec![pressed(egui::Key::Enter)]);
    scene.drawn(vec![]);
    assert!(slot(&mut scene, B).is_some());
    assert_eq!(scene.cursors.ticks(), [Some(960_000), Some(1_440_000)]);
}

/// With none placed, A's slot takes a time, in an empty box: a way to go to a time. B's comes once A
/// is placed.
#[test]
fn an_empty_box_takes_a_time_where_no_cursor_is_placed() {
    let mut scene = Scene::energy(egui::vec2(1000.0, 700.0));
    let dash = format!("B  {NONE}");
    assert!(slot(&mut scene, &dash).is_none_or(|n| n.role != egui::accesskit::Role::Button));
    let typed = open_box(&mut scene, &format!("A  {NONE}"), "A");
    assert_eq!(typed.value, "");
    enter(&mut scene, "1.0");
    assert!(
        paints(&mut scene, "Write a time as \"12.4 ms\""),
        "no unit yet"
    );
    enter(&mut scene, "10 ms");
    assert_eq!(scene.cursors.ticks(), [Some(960_000), None]);
    let typed = open_box(&mut scene, &dash, "B");
    assert_eq!(typed.value, "");
    enter(&mut scene, "15 ms");
    assert_eq!(scene.cursors.ticks(), [Some(960_000), Some(1_440_000)]);
}

/// The readout's parts keep their places as cursors come and go, at any width.
#[test]
fn nothing_of_the_readout_moves_as_cursors_are_placed() {
    for width in 757..=764 {
        let mut scene = Scene::energy(egui::vec2(width as f32, 700.0));
        let mut places = |cursors: &[i64]| {
            scene.cursors.clear();
            for tick in cursors {
                scene.cursors.place_at(*tick);
            }
            let nodes = scene.drawn(vec![]);
            let left = |lead: &str| nodes.iter().find(|(l, _)| l.starts_with(lead)).unwrap();
            let slots = ["A  ", "B  ", "\u{394}t  ", "Clear", "Copy", "Measurements"];
            slots.map(|s| left(s).1.left())
        };
        let none = places(&[]);
        assert_eq!(places(&[960_000]), none, "A placed, {width} wide");
        assert_eq!(places(&[960_000, 1_440_000]), none, "both, {width} wide");
    }
}

/// The panel's cursor rows hold their last figures while a cursor is dragged and until those of
/// where it ends are in, and the cursor line is busy until then.
#[test]
fn the_panels_figures_stay_until_the_next_are_in_while_a_cursor_is_dragged() {
    let mut scene = Scene::open(fixture("energy.tickwave"), None, egui::vec2(1000.0, 700.0));
    scene.state.window = Window::At(480_000..1_920_000);
    scene.measurements.open = true;
    scene.cursors.place_at(1_200_000);
    let before = scene.settled();
    let nodes = scene.drawn(vec![]);
    let plot = nodes
        .iter()
        .find(|(l, _)| l.starts_with("Plot."))
        .unwrap()
        .1;
    // The window's middle: A's line.
    let shown = scene.frame(vec![]);
    let x = (shown.shapes.iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "A" => {
                Some(t.visual_bounding_rect().center().x)
            }
            _ => None,
        })
        .fold(0.0, f32::max);
    shown.drop_without_applying_deltas();
    let from = egui::pos2(x, plot.center().y);
    let mut waited = vec![];
    let mut events = click(from);
    let release = events.pop().unwrap();
    let moves = (1..=12).map(|i| {
        vec![egui::Event::PointerMoved(
            from + egui::vec2(8.0 * i as f32, 0.0),
        )]
    });
    events.extend(moves);
    let to = from + egui::vec2(120.0, 0.0);
    // The last move and the release come in one frame, so its place is still to be read.
    let mut release = release;
    for e in &mut release {
        if let egui::Event::PointerButton { pos, .. } = e {
            *pos = to;
        }
    }
    release.insert(0, egui::Event::PointerMoved(to));
    let busy = |scene: &mut Scene| {
        let output = scene.frame(vec![]);
        let update = output.platform_output.accesskit_update.as_ref().unwrap();
        let a =
            (update.nodes.iter()).find(|(_, n)| n.label().is_some_and(|l| l.starts_with("A  ")));
        let busy = a.is_some_and(|(_, n)| n.is_busy());
        output.drop_without_applying_deltas();
        busy
    };
    let mut dragged = false;
    for events in events
        .into_iter()
        .chain([release])
        .chain([(); 20].map(|()| vec![]))
    {
        let nodes = scene.drawn(events);
        if scene.cursors.moving() {
            dragged |= busy(&mut scene);
        }
        waited.extend(
            nodes
                .into_iter()
                .map(|(l, _)| l)
                .filter(|l| l.contains(WAITING)),
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(dragged, "the line is busy while the cursor is dragged");
    assert!(!busy(&mut scene), "and not after");
    assert!(waited.is_empty(), "{waited:?}");
    let after = scene.settled();
    assert_ne!(before, after);
    assert_eq!(before.len(), after.len());
}
