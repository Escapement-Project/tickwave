//! `render` on the synthetic fixtures, written as SVG: each held to its expected file in
//! `tests/expected/`, and read back to check what a reader would see: the lanes' order, an edge's
//! place, the axis marks, the colours' fallbacks, and an analog row's bands, marks and washes.
//!
//! `TICKWAVE_EXPECTED=write` writes the expected files again. They hold each SVG with its fonts'
//! data left out (`without_fonts`): a subset's bytes are skera's, and a test of their own holds
//! them.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_bench as bench;
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_render::{
    Ask, Background, Decode, Error, Unfold, Values, render, render_with,
};
use escapement_tickwave_view::{Cache, Oversample, Recording};

static NEVER: AtomicBool = AtomicBool::new(false);

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn recording(path: &str) -> Recording {
    let bytes = std::fs::read(root().join(path)).unwrap();
    Recording::open(Arc::new(bytes), Cache::new(64 << 20)).unwrap()
}

fn open(path: &str) -> Arc<Recording> {
    Arc::new(recording(path))
}

fn channels(rec: &Recording, names: &[&str]) -> Vec<usize> {
    names.iter().map(|n| rec.channel(n).unwrap()).collect()
}

fn svg(rec: &Arc<Recording>, ask: &Ask) -> String {
    render(rec, ask, &NEVER, &|_, _, _| {})
        .unwrap()
        .svg()
        .unwrap()
}

/// The SVG with each data URI's bytes left out.
fn without_fonts(svg: &str) -> String {
    let mut out = String::new();
    let mut rest = svg;
    while let Some(at) = rest.find("base64,") {
        out.push_str(&rest[..at + 7]);
        rest = &rest[at + 7..];
        let end = rest.find(')').unwrap_or(rest.len());
        out.push_str(&format!("…{} bytes…", end));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Each case: its file, channels, window (None for the whole recording), width, oversampling, the
/// hand-written sidecar it is opened with, where it is, and where its decode is drawn, the decoders
/// unfolded.
struct Case {
    name: &'static str,
    file: &'static str,
    channels: &'static [&'static str],
    window: Option<Range<i64>>,
    width: f64,
    oversample: Oversample,
    sidecar: Option<&'static str>,
    decode: Option<&'static [&'static str]>,
}

fn cases() -> Vec<Case> {
    let by = |k| Oversample::By(NonZeroU32::new(k).unwrap());
    vec![
        // Every edge, columns of 866 ticks.
        Case {
            name: "swd-wait-runs",
            file: "testdata/decoders/swd-wait-runs.tickwave",
            channels: &["SWCLK", "SWDIO"],
            window: None,
            width: 600.0,
            oversample: Oversample::default(),
            sidecar: None,
            decode: None,
        },
        // A short window: lone edges where they sit.
        Case {
            name: "jtag-dap-short",
            file: "testdata/decoders/jtag-dap.tickwave",
            channels: &["TCK", "TMS", "TDI", "TDO"],
            window: Some(100_000..120_000),
            width: 480.0,
            oversample: Oversample::default(),
            sidecar: None,
            decode: None,
        },
        // Crowded columns: runs shaded.
        Case {
            name: "identify-swd",
            file: "web/fixtures/identify-swd.tickwave",
            channels: &["SWCLK", "SWDIO"],
            window: None,
            width: 960.0,
            oversample: Oversample::default(),
            sidecar: None,
            decode: None,
        },
        // Twenty million edges an hour: read from an overview level.
        Case {
            name: "burst-overview",
            file: "web/fixtures/burst.tickwave",
            channels: &["D", "Q"],
            window: None,
            width: 480.0,
            oversample: by(4),
            sidecar: None,
            decode: None,
        },
        // A gap in the middle, washed.
        Case {
            name: "middle-gap",
            file: "web/fixtures/middle-gap.tickwave",
            channels: &["A", "B"],
            window: None,
            width: 480.0,
            oversample: Oversample::default(),
            sidecar: None,
            decode: None,
        },
        // Analog rows over a lane: the columns' bands, lost samples washed, a pause a break.
        Case {
            name: "energy",
            file: "web/fixtures/energy.tickwave",
            channels: &["I", "P", "DIO0"],
            window: None,
            width: 480.0,
            oversample: Oversample::default(),
            sidecar: None,
            decode: None,
        },
        // A line through the samples, a dot on each.
        Case {
            name: "energy-samples",
            file: "web/fixtures/energy.tickwave",
            channels: &["V", "I"],
            window: Some(0..30_000),
            width: 640.0,
            oversample: Oversample::default(),
            sidecar: None,
            decode: None,
        },
        // The rails overlaid on one scale and the load's current and power each on its own:
        // bands cut along x where dashed, the load's steps whole.
        Case {
            name: "overlaid-bands",
            file: OVERLAID,
            channels: &["V5", "V3", "V1", "I", "P", "EN"],
            window: Some(5_000..15_000),
            width: 360.0,
            oversample: Oversample::default(),
            sidecar: Some(OVERLAID_SIDECAR),
            decode: None,
        },
        // Lines through the samples, dashed along their length.
        Case {
            name: "overlaid-samples",
            file: OVERLAID,
            channels: &["V5", "V3", "V1", "I", "P", "EN"],
            window: Some(9_500..10_500),
            width: 480.0,
            oversample: Oversample::default(),
            sidecar: Some(OVERLAID_SIDECAR),
            decode: None,
        },
        // Decoders stacked on one another as a tree under the wires, JTAG-DP's every row, its items
        // and ADIv5's sharing their rows' height where they overlap.
        Case {
            name: "jtag-dap-decoded",
            file: "testdata/decoders/jtag-dap.tickwave",
            channels: &["TCK", "TMS", "TDI", "TDO"],
            window: None,
            width: 960.0,
            oversample: Oversample::default(),
            sidecar: Some(JTAG_DECODED),
            decode: Some(&["dp"]),
        },
        // One SWD transfer: its parts in the bits row, their bits where every cell holds one.
        Case {
            name: "swd-decoded-transfer",
            file: SWD,
            channels: &["SWCLK", "SWDIO"],
            window: Some(23_000..70_000),
            width: 640.0,
            oversample: Oversample::default(),
            sidecar: Some(SWD_DECODED),
            decode: Some(&["swd"]),
        },
        // Every transfer, crowded: each row's counts, and its WAIT runs' conditions marked.
        Case {
            name: "swd-decoded-crowded",
            file: SWD,
            channels: &["SWCLK", "SWDIO"],
            window: None,
            width: 200.0,
            oversample: Oversample::default(),
            sidecar: Some(SWD_DECODED),
            decode: Some(&["swd"]),
        },
        // Two UARTs: the bytes of the faster are too narrow for a letter, so its row says its text a
        // stretch at a time, and the slower's row says letters.
        Case {
            name: "uart-lines",
            file: UART,
            channels: &["TX", "RX"],
            window: Some(0..5_000_000),
            width: 580.0,
            oversample: Oversample::default(),
            sidecar: Some(UART_DECODED),
            decode: Some(&[]),
        },
        // The lane of notes over a decode's row: a hand-written span's bracket, an alias's
        // bracket with its item's label after its own, and a missing alias's point, dashed.
        Case {
            name: "notes-aliases",
            file: "web/fixtures/identify-swd.tickwave",
            channels: &["SWCLK", "SWDIO"],
            window: Some(377_040_000..377_140_000),
            width: 640.0,
            oversample: Oversample::default(),
            sidecar: Some(ALIASES),
            decode: Some(&[]),
        },
    ]
}

/// identify-swd decoded, with a hand-written annotation and two aliases of its items.
const ALIASES: &str = "crates/render/tests/sidecars/identify-swd-aliases.annotations.toml";

/// The synthetic SWD fixture, and the sidecars that decode it and the synthetic JTAG-DP fixture.
const SWD: &str = "testdata/decoders/swd-wait-runs.tickwave";
const SWD_DECODED: &str = "crates/render/tests/sidecars/swd-wait-runs.annotations.toml";
const JTAG_DECODED: &str = "crates/render/tests/sidecars/jtag-dap.annotations.toml";

/// The synthetic UART lines, and the sidecar that decodes them.
const UART: &str = "testdata/decoders/uart.tickwave";
const UART_DECODED: &str = "crates/render/tests/sidecars/uart.annotations.toml";

/// The synthetic rails and load, and the sidecar that overlays them, as
/// fixtures/overlaid.bundle.tickwave bundles them.
const OVERLAID: &str = "web/fixtures/overlaid.tickwave";
const OVERLAID_SIDECAR: &str = "web/fixtures/overlaid.annotations.toml";

/// `path` with the hand-written sidecar `sidecar` as a host gives it.
fn open_with(path: &str, sidecar: &str) -> Arc<Recording> {
    Arc::new(recording(path).with_sidecar(sidecar, &[]).unwrap())
}

fn case_svg(c: &Case) -> (Arc<Recording>, Ask, String) {
    let rec = match c.sidecar {
        Some(s) => open_with(c.file, &std::fs::read_to_string(root().join(s)).unwrap()),
        None => open(c.file),
    };
    let window = c.window.clone().unwrap_or(0..rec.length());
    let mut ask = Ask::new(window, channels(&rec, c.channels))
        .width(c.width)
        .oversample(c.oversample);
    if let Some(ids) = c.decode {
        let ids = ids.iter().map(|id| id.to_string()).collect();
        ask = ask.decoders(registry()).unfold(Unfold::Only(ids));
    }
    let out = svg(&rec, &ask);
    (rec, ask, out)
}

#[test]
fn each_case_is_its_expected_svg() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/expected");
    let write = match std::env::var("TICKWAVE_EXPECTED")
        .unwrap_or_default()
        .as_str()
    {
        "" => false,
        "write" => true,
        other => panic!("TICKWAVE_EXPECTED={other}: write"),
    };
    let mut problems = Vec::new();
    for c in cases() {
        let (_, _, out) = case_svg(&c);
        let ours = without_fonts(&out);
        let path = dir.join(format!("{}.svg", c.name));
        if write {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, &ours).unwrap();
            continue;
        }
        let held = std::fs::read_to_string(&path).unwrap_or_default();
        if held != ours {
            let line = (held.lines().zip(ours.lines()))
                .position(|(a, b)| a != b)
                .unwrap_or(held.lines().count().min(ours.lines().count()));
            problems.push(format!(
                "{}: differs from its expected file at line {}: {:?}; write it with TICKWAVE_EXPECTED=write",
                c.name,
                line + 1,
                ours.lines().nth(line).unwrap_or("(no line)")
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The axis's hairline, the last drawn: an analog row's rules come before it.
fn axis_hair<'a>(doc: &'a roxmltree::Document) -> roxmltree::Node<'a, 'a> {
    (doc.descendants())
        .rfind(|n| n.attribute("class") == Some("s-hair"))
        .expect("the axis's hairline")
}

/// The plot's left and right, in device px: the axis's hairline runs between them.
fn plot_edges(doc: &roxmltree::Document) -> (f64, f64) {
    let line = &runs(axis_hair(doc).attribute("d").unwrap())[0];
    (line[0].0, line[1].0)
}

/// The axis's hairline's y, in device px.
fn axis_y(doc: &roxmltree::Document) -> f64 {
    runs(axis_hair(doc).attribute("d").unwrap())[0][0].1
}

fn attr(n: roxmltree::Node, a: &str) -> f64 {
    n.attribute(a).unwrap().parse().unwrap()
}

/// A path's points, run by run.
fn runs(d: &str) -> Vec<Vec<(f64, f64)>> {
    let mut out: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut i = 0;
    let b = d.as_bytes();
    while i < b.len() {
        let op = b[i] as char;
        i += 1;
        if op == 'Z' {
            continue;
        }
        let end = (i..b.len())
            .find(|&k| matches!(b[k], b'M' | b'L' | b'Z'))
            .unwrap_or(b.len());
        let (x, y) = d[i..end].split_once(' ').unwrap();
        let p = (x.parse().unwrap(), y.parse().unwrap());
        match op {
            'M' => out.push(vec![p]),
            _ => out.last_mut().unwrap().push(p),
        }
        i = end;
    }
    out
}

/// A render's decode counts its items over the window and its own width either side, and draws
/// what a count of the whole recording draws: in the early, middle and late windows, the reads'
/// one and the whole recording. The middle one is crowded, its edge columns reaching past it.
#[test]
fn a_decodes_count_kept_to_the_window_draws_as_the_whole_recordings_does() {
    let (lines, end) = bench::swd_long_lines();
    let declared = bench::digital_declaration(&["SWCLK", "SWDIO"], 1_000_000_000, "swd", 6);
    let bytes = bench::digital_file(declared, &lines, end);
    let rec = Recording::open(Arc::new(bytes), Cache::new(64 << 20)).unwrap();
    let sidecar = format!(
        "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{}\"\n\n\
         [[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
         inputs = {{ SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }}\n",
        rec.content_id().unwrap()
    );
    let rec = Arc::new(rec.with_sidecar(&sidecar, &[]).unwrap());
    let length = rec.length();
    for window in [
        0..5_000_000,
        10_000_000..30_000_000,
        2_389_697..2_402_654,
        40_000_000..length,
        0..length,
    ] {
        let ask =
            Ask::new(window.clone(), channels(&rec, &["SWCLK", "SWDIO"])).decoders(registry());
        let kept = svg(&rec, &ask);
        let whole = Decode::bind(&rec, &registry(), None, None).unwrap();
        let counted = render_with(&rec, &ask, whole, &NEVER, &|_, _, _| {})
            .unwrap()
            .svg()
            .unwrap();
        let at = (kept.lines().zip(counted.lines())).position(|(a, b)| a != b);
        assert!(
            kept == counted,
            "{window:?}: line {at:?} differs from the whole recording's count"
        );
    }
}

/// Each channel's read reports its progress under its place in the ask, as the CLI's bars name
/// them: SWDIO before SWCLK, the recording's order turned around.
#[test]
fn each_channels_read_reports_under_its_place_in_the_ask() {
    let rec = open(SWD);
    let ask = |channels: Vec<usize>| {
        Ask::new(0..rec.length(), channels)
            .width(640.0)
            .oversample(Oversample::Exact)
    };
    // Each place's last total, of edges read one by one.
    let totals = |ask: &Ask| {
        let told = std::cell::RefCell::new(BTreeMap::new());
        render(&rec, ask, &NEVER, &|place, _, total| {
            told.borrow_mut().insert(place, total);
        })
        .unwrap();
        told.into_inner()
    };
    let asked = channels(&rec, &["SWDIO", "SWCLK"]);
    assert_eq!(asked, [1, 0]);
    // Each channel alone: its read's one total.
    let alone: Vec<u64> = (asked.iter())
        .map(|&c| *totals(&ask(vec![c])).values().last().unwrap())
        .collect();
    assert_ne!(alone[0], alone[1], "the two reads tell apart");
    let want = BTreeMap::from([(0, alone[0]), (1, alone[1])]);
    assert_eq!(totals(&ask(asked)), want);
}

#[test]
fn the_lanes_come_in_the_order_asked() {
    let rec = open("testdata/decoders/jtag-dap.tickwave");
    for order in [["TCK", "TMS", "TDI", "TDO"], ["TDO", "TCK", "TDI", "TMS"]] {
        let ask = Ask::new(0..rec.length(), channels(&rec, &order)).width(480.0);
        let out = svg(&rec, &ask);
        let doc = roxmltree::Document::parse(&out).unwrap();
        let names: Vec<(String, f64)> = (doc.descendants())
            .filter(|n| n.has_tag_name("text") && n.attribute("class") == Some(NAME))
            .map(|n| {
                let y: f64 = n.attribute("y").unwrap().parse().unwrap();
                (n.text().unwrap().to_owned(), y)
            })
            .collect();
        let shown: Vec<&str> = names.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(shown, order);
        assert!(names.windows(2).all(|w| w[0].1 < w[1].1), "{names:?}");
    }
}

#[test]
fn an_edge_is_drawn_at_its_tick() {
    let rec = open("testdata/decoders/jtag-dap.tickwave");
    let window = 100_000..120_000;
    let tck = rec.channel("TCK").unwrap();
    let ask = Ask::new(window.clone(), vec![tck]).width(480.0);
    let out = svg(&rec, &ask);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let (left, right) = plot_edges(&doc);
    let columns = (right - left).round();
    let per = (window.end - window.start) as f64 / columns;
    let trace = (doc.descendants())
        .find(|n| n.attribute("class") == Some("s-trace"))
        .unwrap();
    // The trace's uprights: each run's points whose x the next one shares.
    let uprights: Vec<f64> = runs(trace.attribute("d").unwrap())
        .iter()
        .flat_map(|r| {
            (r.windows(2))
                .filter(|w| w[0].0 == w[1].0 && w[0].1 != w[1].1)
                .map(|w| w[0].0)
                .collect::<Vec<_>>()
        })
        .collect();
    let (_, edges) = rec.edges(tck, window.start, window.end, &NEVER).unwrap();
    assert!(edges.len() > 10, "{} edges", edges.len());
    assert_eq!(uprights.len(), edges.len());
    for (&t, &x) in edges.iter().zip(&uprights) {
        let at = left.round() + (t - window.start) as f64 / per;
        assert!(
            (x - at).abs() < 1e-3,
            "edge at {t}: drawn at {x}, its place {at}"
        );
        // A tick later is a twentieth of a device pixel further: told apart.
        let later = left.round() + (t + 1 - window.start) as f64 / per;
        assert!((x - later).abs() > 1e-2, "edge at {t}: {x} against {later}");
    }
}

/// A label's value in seconds: "200 µs".
fn seconds(label: &str) -> f64 {
    let (n, unit) = label
        .split_once('\u{a0}')
        .or_else(|| label.split_once(' '))
        .unwrap();
    let n: f64 = n.replace('\u{2212}', "-").parse().unwrap();
    let scale = match unit {
        "s" => 1.0,
        "ms" => 1e-3,
        "µs" => 1e-6,
        "ns" => 1e-9,
        "ps" => 1e-12,
        other => panic!("unit {other}"),
    };
    n * scale
}

#[test]
fn each_axis_mark_sits_at_its_time() {
    for c in cases() {
        let (rec, _, out) = case_svg(&c);
        let doc = roxmltree::Document::parse(&out).unwrap();
        let (left, right) = plot_edges(&doc);
        let window = c.window.clone().unwrap_or(0..rec.length());
        let tb = rec.timebase();
        // The axis's labels are over its hairline; an analog row's marks, in the same face, under.
        let axis = axis_y(&doc);
        let labels: Vec<f64> = (doc.descendants())
            .filter(|n| n.has_tag_name("text") && n.attribute("class") == Some("f-ink-2 t400"))
            .filter(|n| attr(*n, "y") < axis)
            .map(|n| seconds(n.text().unwrap()))
            .collect();
        // The ticks, drawn last in the second ink: a decoded row's outlines come before them.
        let ticks = (doc.descendants())
            .filter(|n| n.has_tag_name("path"))
            .rfind(|n| n.attribute("class") == Some("s-ink-2"))
            .map(|n| runs(n.attribute("d").unwrap()))
            .unwrap_or_default();
        // A plot as narrow as a crowded decode's holds one label.
        assert!(!labels.is_empty(), "{}: {labels:?}", c.name);
        assert_eq!(ticks.len(), labels.len(), "{}", c.name);
        let step = labels.get(1).map(|second| second - labels[0]);
        for (k, (&secs, tick)) in labels.iter().zip(&ticks).enumerate() {
            if let Some(step) = step {
                assert!(
                    ((secs - labels[0]) - step * k as f64).abs() < step * 1e-9,
                    "{}: {labels:?}",
                    c.name
                );
            }
            let t = secs * tb.num() as f64 / tb.den() as f64;
            let at = left
                + (t - window.start as f64) / (window.end - window.start) as f64 * (right - left);
            // Rounded to a CSS px's middle, at 2 device px each.
            assert!(
                (tick[0].0 - at).abs() <= 2.0,
                "{}: {secs} s at {}, its place {at}",
                c.name,
                tick[0].0
            );
        }
    }
}

/// tokens.css's `:root` values, and those of its night block, read here on their own.
fn tokens() -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let css = std::fs::read_to_string(root().join("site/tokens.css")).unwrap();
    let read = |from: &str| -> BTreeMap<String, String> {
        let at = css.find(from).unwrap();
        let body = &css[at..];
        let body = &body[body.find('{').unwrap() + 1..];
        let body = &body[body
            .find(":root")
            .map_or(0, |r| body[r..].find('{').unwrap() + r + 1)..];
        let body = &body[..body.find('}').unwrap()];
        body.split(';')
            .filter_map(|d| {
                let (n, v) = d.split_once(':')?;
                Some((
                    n.trim().trim_start_matches("--").to_owned(),
                    v.trim().to_owned(),
                ))
            })
            .collect()
    };
    let day = {
        let at = css.find(":root {").unwrap();
        let body = &css[at + 7..];
        let body = &body[..body.find('}').unwrap()];
        body.split(';')
            .filter_map(|d| {
                let (n, v) = d.split_once(':')?;
                Some((
                    n.trim().trim_start_matches("--").to_owned(),
                    v.trim().to_owned(),
                ))
            })
            .collect()
    };
    (day, read("@media (prefers-color-scheme: dark)"))
}

#[test]
fn each_colour_is_the_pages_token_with_the_design_systems_value_after_it() {
    let (day, night) = tokens();
    let rec = open("testdata/decoders/swd-wait-runs.tickwave");
    let ask = Ask::new(0..rec.length(), channels(&rec, &["SWCLK"])).series(Some("verge".into()));
    let out = svg(&rec, &ask);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let style = (doc.descendants())
        .find(|n| n.has_tag_name("style"))
        .and_then(|n| n.text())
        .unwrap();
    let (light, dark) = style
        .split_once("@media (prefers-color-scheme: dark)")
        .unwrap();
    for (class, prop, role) in [
        ("f-surface", "fill", "surface"),
        ("f-ink-2", "fill", "ink-2"),
        ("s-ink-2", "stroke", "ink-2"),
        ("s-hair", "stroke", "hair"),
    ] {
        assert!(day[role] != night[role], "{role} is alike by day and night");
        let rule = |v: &str| format!(".{class}{{{prop}:var(--{role},{v})}}");
        assert!(
            light.contains(&rule(&day[role])),
            "{class} by day:\n{light}"
        );
        assert!(
            dark.contains(&rule(&night[role])),
            "{class} by night:\n{dark}"
        );
        assert!(
            !light.contains(&rule(&night[role])),
            "{class}: night's value by day"
        );
    }
    // A program that reads no `var()`, as Inkscape doesn't, takes the day's values alone.
    let (plain, browsers) = light.split_once("@supports").unwrap();
    assert!(!plain.contains("var("), "{plain}");
    let bare = |css: &str| {
        (css.lines())
            .filter(|l| l.contains("fill:") || l.contains("stroke:"))
            .count()
    };
    assert_eq!(bare(plain), bare(browsers), "a rule for each");
    let surface = format!(".f-surface{{fill:{}}}", day["surface"]);
    assert!(plain.contains(&surface), "{plain}");
    // The series under the page's token, then the design system's value of it.
    let trace = |v: &str| format!(".s-trace{{stroke:var(--series-verge,{v})}}");
    assert!(day["series-verge"] != night["series-verge"]);
    assert!(light.contains(&trace(&day["series-verge"])), "{light}");
    assert!(dark.contains(&trace(&night["series-verge"])), "{dark}");
    // Every class an element takes has a rule.
    for n in doc.descendants() {
        for class in n
            .attribute("class")
            .unwrap_or("")
            .split(' ')
            .filter(|c| !c.is_empty())
        {
            assert!(
                light.contains(&format!(".{class}{{")),
                "no rule for {class}"
            );
        }
    }
}

#[test]
fn a_background_takes_the_face_whose_ink_stands_out_more_on_it() {
    // WCAG's contrast of two colours, from their relative luminances.
    let luminance = |hex: &str| {
        let of = |at: usize| {
            let c = f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap()) / 255.0;
            match c <= 0.04045 {
                true => c / 12.92,
                false => ((c + 0.055) / 1.055).powf(2.4),
            }
        };
        0.2126 * of(1) + 0.7152 * of(3) + 0.0722 * of(5)
    };
    let contrast = |a: &str, b: &str| {
        let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
        a.max(b) / a.min(b)
    };
    let (day, night) = tokens();
    let (day, night) = (&day["ink"], &night["ink"]);
    let rec = open("web/fixtures/middle-gap.tickwave");
    let mut taken = BTreeSet::new();
    for (hex, rgb) in [
        ("#ffffff", [255; 3]),
        ("#000000", [0; 3]),
        ("#0b2545", [11, 37, 69]),
        ("#ffd43b", [255, 212, 59]),
        ("#d9480f", [217, 72, 15]),
        ("#606060", [96; 3]),
        ("#909090", [144; 3]),
    ] {
        let ask =
            Ask::new(0..rec.length(), channels(&rec, &["A"])).background(Background::Colour(rgb));
        let out = svg(&rec, &ask);
        let ink = (out.split_once(".s-trace{stroke:"))
            .and_then(|(_, rest)| rest.split_once('}'))
            .unwrap()
            .0;
        let best = match contrast(hex, day) > contrast(hex, night) {
            true => day,
            false => night,
        };
        assert_eq!(ink, best, "on {hex}");
        taken.insert(ink.to_owned());
    }
    assert_eq!(taken.len(), 2);
}

#[test]
fn a_figure_on_nothing_is_the_same_without_its_ground_and_still_follows_its_reader() {
    let rec = open("web/fixtures/middle-gap.tickwave");
    let ask = Ask::new(0..rec.length(), channels(&rec, &["A", "B"]));
    let on_the_page = svg(&rec, &ask);
    let ground = |l: &&str| l.contains("f-surface");
    // The rect, and the class's rule by day, with a page's token and by night.
    assert_eq!(on_the_page.lines().filter(ground).count(), 4);
    let without: Vec<&str> = on_the_page.lines().filter(|l| !ground(l)).collect();
    let on_nothing = svg(&rec, &ask.background(Background::Transparent));
    assert_eq!(on_nothing.lines().collect::<Vec<_>>(), without);
}

#[test]
fn a_figure_on_paper_states_its_size_in_mm_and_sets_its_text_by_the_inch() {
    let rec = open("web/fixtures/middle-gap.tickwave");
    let ask = Ask::new(0..rec.length(), channels(&rec, &["A", "B"]));
    let read = |ask: Ask| {
        let out = svg(&rec, &ask);
        let doc = roxmltree::Document::parse(&out).unwrap();
        let of = |a: &str| doc.root_element().attribute(a).unwrap().to_owned();
        let sizes: BTreeSet<String> = (doc.descendants())
            .filter_map(|n| n.attribute("font-size").map(str::to_owned))
            .collect();
        let view_box = of("viewBox");
        let ends: Vec<f64> = (view_box.split(' ').skip(2))
            .map(|n| n.parse().unwrap())
            .collect();
        (of("width"), of("height"), (ends[0], ends[1]), sizes)
    };
    for dpi in [300.0, 600.0] {
        let (width, height, (w, h), sizes) = read(ask.clone().paper(85.0, dpi));
        assert_eq!(width, "85mm");
        // As tall as its coordinates are, at the same mm a device px as across.
        let tall: f64 = height.strip_suffix("mm").unwrap().parse().unwrap();
        assert!((tall - 85.0 * h / w).abs() < 1e-3, "{tall} mm, {w} by {h}");
        assert!((w - 85.0 / 25.4 * dpi).abs() < 1e-3, "{w}");
        // 9.75 pt names and 8.25 pt axis labels, 72 points an inch.
        let want = [9.75, 8.25].map(|pt| (pt / 72.0 * dpi * 1e3).round() / 1e3);
        assert_eq!(sizes, want.map(|px: f64| px.to_string()).into());
    }
    // One for a screen: CSS px, under no unit.
    let (width, ..) = read(ask.width(480.0));
    assert_eq!(width, "480");
}

#[test]
fn the_svg_embeds_a_subset_of_each_face_it_uses() {
    let c = &cases()[0];
    let (_, _, out) = case_svg(c);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let style = (doc.descendants())
        .find(|n| n.has_tag_name("style"))
        .and_then(|n| n.text())
        .unwrap();
    for family in ["tickwave-text-400", "tickwave-text-600"] {
        let at = style
            .find(&format!("@font-face{{font-family:\"{family}\""))
            .unwrap_or_else(|| panic!("{family}"));
        let data = &style[at..];
        let data = &data[data.find("base64,").unwrap() + 7..];
        let data = &data[..data.find(')').unwrap()];
        // A subset of a face of about 68 KB.
        assert!(
            data.len() > 1_000 && data.len() < 20_000,
            "{family}: {} bytes",
            data.len()
        );
    }
    assert_eq!(style.matches("@font-face").count(), 2);
}

#[test]
fn a_name_wider_than_its_room_is_cut() {
    use escapement_tickwave_bench::{digital_declaration, digital_file};
    // The names column takes at most 40 % of the width: 60 px of 150, 46 of them for the name.
    let names = ["Clock", "A rather long channel name", "Twelve"];
    let d = digital_declaration(&names, 1_000_000_000, "test", 6);
    let lines: Vec<Vec<i64>> = (0..3)
        .map(|k| (1..50).map(|t| t * 100 + k).collect())
        .collect();
    let file = digital_file(d, &lines, 10_000);
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap());
    let ask = Ask::new(0..10_000, vec![0, 1, 2]).width(150.0);
    let out = svg(&rec, &ask);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let shown: Vec<String> = texts(&doc, NAME).into_iter().map(|t| t.0).collect();
    assert_eq!(shown.len(), 3, "{shown:?}");
    assert_eq!((&*shown[0], &*shown[2]), ("Clock", "Twelve"));
    let cut = shown[1].strip_suffix('…').expect("a cut name");
    assert!(cut.len() > 3 && names[1].starts_with(cut), "{shown:?}");
}

#[test]
fn a_gap_is_washed_and_the_trace_kept_off_it() {
    let rec = open("web/fixtures/middle-gap.tickwave");
    let a = rec.channel("A").unwrap();
    let window = 0..rec.length();
    let out = svg(&rec, &Ask::new(window.clone(), vec![a]).width(480.0));
    let doc = roxmltree::Document::parse(&out).unwrap();
    let (left, right) = plot_edges(&doc);
    let x = |t: i64| {
        left + (t - window.start) as f64 / (window.end - window.start) as f64 * (right - left)
    };
    let escapement_tickwave_view::spans::ChannelPlace::Digital { gaps, .. } = rec.known(a).unwrap()
    else {
        panic!("digital")
    };
    assert_eq!(gaps.len(), 1);
    let (from, to) = (x(gaps[0].from), x(gaps[0].to));
    let attr = |n: roxmltree::Node, a: &str| -> f64 { n.attribute(a).unwrap().parse().unwrap() };
    let wash: Vec<_> = (doc.descendants())
        .filter(|n| n.has_tag_name("rect") && n.attribute("class") == Some("f-ink"))
        .collect();
    assert_eq!(wash.len(), 1);
    assert_eq!(wash[0].attribute("fill-opacity"), Some("0.12"));
    assert!(
        (attr(wash[0], "x") - from).abs() < 1e-6,
        "{} against {from}",
        attr(wash[0], "x")
    );
    assert!((attr(wash[0], "width") - (to - from)).abs() < 1e-6);
    // The trace is clipped to the spans either side: two rects, apart over the gap.
    let clip = (doc.descendants())
        .find(|n| n.has_tag_name("clipPath"))
        .unwrap();
    let rects: Vec<(f64, f64)> = (clip.children())
        .filter(|n| n.has_tag_name("rect"))
        .map(|n| (attr(n, "x"), attr(n, "x") + attr(n, "width")))
        .collect();
    assert_eq!(rects.len(), 2, "{rects:?}");
    assert!(
        (rects[0].1 - from.round()).abs() <= 1.0 && (rects[1].0 - to.round()).abs() <= 1.0,
        "{rects:?} against {from}..{to}"
    );
}

/// The y of each corner of the trace's bands, in device px.
fn band_ys(doc: &roxmltree::Document) -> Vec<f64> {
    let area = (doc.descendants())
        .find(|n| n.has_tag_name("path") && n.attribute("class") == Some("f-trace"))
        .expect("the bands");
    let mut ys: Vec<f64> = (runs(area.attribute("d").unwrap()).iter())
        .flat_map(|r| r.iter().map(|p| p.1))
        .collect();
    ys.sort_by(f64::total_cmp);
    ys.dedup();
    ys
}

#[test]
fn a_band_spans_its_values_a_lines_width_beyond_them_on_the_whole_range() {
    // 1 V, 1.5 V, then 2 V, a thousand samples each: far more than the columns, so bands.
    let codes: Vec<u64> = (0..3000).map(|i| 1000 + 500 * (i / 1000)).collect();
    let bytes = bench::analog_file(&[("A", 1000)], &[(0, 0, &[&codes])]);
    let rec = Arc::new(Recording::open(Arc::new(bytes), Cache::new(64 << 20)).unwrap());
    let out = svg(&rec, &Ask::new(0..3000, vec![0]).width(200.0));
    let doc = roxmltree::Document::parse(&out).unwrap();
    // The whole range is 1 V to 2 V, in steps of a quarter of its spread. The row is 72 px from 26
    // px down, its range 6 px inside it either end: 2 V at 32 px, 1.5 V at 62, 1 V at 92; at 2
    // device px each, a line 3 device px wide.
    let ys = band_ys(&doc);
    for want in [62.5, 65.5, 122.5, 125.5, 182.5, 185.5] {
        assert!(ys.contains(&want), "{want} not among {ys:?}");
    }
    assert_eq!((ys[0], ys[ys.len() - 1]), (62.5, 185.5), "{ys:?}");
}

/// Each analog mark's label and its y, in device px, in the order drawn: the texts in the axis's
/// face under it with a unit after a no-break space, which no key's channel name here has.
fn marks(doc: &roxmltree::Document) -> Vec<(String, f64)> {
    let axis = axis_y(doc);
    (doc.descendants())
        .filter(|n| n.has_tag_name("text") && n.attribute("class") == Some("f-ink-2 t400"))
        .filter(|n| attr(*n, "y") > axis && n.text().unwrap().contains('\u{a0}'))
        .map(|n| (n.text().unwrap().to_owned(), attr(n, "y")))
        .collect()
}

#[test]
fn a_mark_labels_a_whole_range_edge_in_its_unit_with_the_digits_its_step_carries() {
    let rec = open("web/fixtures/energy.tickwave");
    let ask = Ask::new(0..rec.length(), channels(&rec, &["V", "I", "P"])).width(640.0);
    let out = svg(&rec, &ask);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let labels: Vec<String> = marks(&doc).into_iter().map(|(t, _)| t).collect();
    // V from 3.285 V to 3.302 V, out to steps of 5 mV; I from 1.0 mA to 1.75 mA, steps of 0.2
    // mA; P from 3.3 mW to 5.8 mW, steps of 1 mW. Never finer than a channel's resolution: 1 mV,
    // 1 nA.
    let nb = |s: &str| s.replace(' ', "\u{a0}");
    assert_eq!(
        labels,
        ["3.305 V", "3.285 V", "1.8 mA", "1.0 mA", "6 mW", "3 mW"].map(nb)
    );
    // The top label under its rule, the bottom one over it. V's row starts at 66 px, under the axis
    // and the two sub-lanes the notes of the recording's bundle take, 72 tall, and its range's edges
    // sit 6 px inside it: its top at 72 px, the label 7 px under that, and its bottom at 132 px, the
    // label's baseline 2 px under that; at 2 device px a px.
    let (_, top) = &marks(&doc)[0];
    let (_, bottom) = &marks(&doc)[1];
    assert_eq!((*top, *bottom), (158.0, 268.0));
}

#[test]
fn lost_samples_are_washed_and_a_pause_breaks_the_trace() {
    let rec = open("web/fixtures/energy.tickwave");
    let v = rec.channel("V").unwrap();
    let window = 0..rec.length();
    let out = svg(&rec, &Ask::new(window.clone(), vec![v]).width(640.0));
    let doc = roxmltree::Document::parse(&out).unwrap();
    let (left, right) = plot_edges(&doc);
    let x = |t: i64| {
        left + (t - window.start) as f64 / (window.end - window.start) as f64 * (right - left)
    };
    // 1,000 samples from tick 0, 960 ticks apart, then 50 lost, then 800 from 1,008,000; then a
    // pause after the 800th, and 800 from 2,000,000.
    let wash: Vec<_> = (doc.descendants())
        .filter(|n| n.has_tag_name("rect") && n.attribute("class") == Some("f-ink"))
        .collect();
    assert_eq!(wash.len(), 1, "one wash, the lost samples'");
    let (a, b) = (
        attr(wash[0], "x"),
        attr(wash[0], "x") + attr(wash[0], "width"),
    );
    assert!(
        (a - x(960_000)).abs() <= 2.0 && (b - x(1_008_000)).abs() <= 2.0,
        "washed {a}..{b}, lost {}..{}",
        x(960_000),
        x(1_008_000)
    );
    // The trace is clipped to its three runs: apart at the loss and at the pause.
    let clip = (doc.descendants())
        .find(|n| n.has_tag_name("clipPath"))
        .unwrap();
    let rects: Vec<(f64, f64)> = (clip.children())
        .filter(|n| n.has_tag_name("rect"))
        .map(|n| (attr(n, "x"), attr(n, "x") + attr(n, "width")))
        .collect();
    assert_eq!(rects.len(), 3, "{rects:?}");
    let pause = (x(1_008_000 + 800 * 960), x(2_000_000));
    assert!(
        (rects[1].1 - pause.0).abs() <= 2.0 && (rects[2].0 - pause.1).abs() <= 2.0,
        "{rects:?} against the pause {pause:?}"
    );
}

#[test]
fn a_pause_breaks_the_line_through_the_samples() {
    let rec = open("web/fixtures/energy.tickwave");
    let v = rec.channel("V").unwrap();
    // The second run's last 80 samples, the pause after them, and the third run's first 100.
    let window = 1_700_000..2_096_000;
    let out = svg(&rec, &Ask::new(window.clone(), vec![v]).width(640.0));
    let doc = roxmltree::Document::parse(&out).unwrap();
    let (left, right) = plot_edges(&doc);
    let x = |t: i64| {
        left + (t - window.start) as f64 / (window.end - window.start) as f64 * (right - left)
    };
    let line = (doc.descendants())
        .find(|n| n.has_tag_name("path") && n.attribute("class") == Some("s-trace"))
        .expect("a line through the samples");
    let lines = runs(line.attribute("d").unwrap());
    assert_eq!(lines.len(), 2, "one a run");
    let last = lines[0][lines[0].len() - 1].0;
    let first = lines[1][0].0;
    assert!((last - x(1_008_000 + 799 * 960)).abs() < 1e-3, "{last}");
    assert!((first - x(2_000_000)).abs() < 1e-3, "{first}");
}

/// The overlaid fixture's whole window at 480 px with `sidecar`, as text.
fn overlaid_svg(sidecar: &str, ask: impl Fn(&Recording) -> Ask) -> String {
    let rec = open_with(OVERLAID, sidecar);
    svg(&rec, &ask(&rec))
}

fn overlaid_sidecar() -> String {
    std::fs::read_to_string(root().join(OVERLAID_SIDECAR)).unwrap()
}

fn every_channel(rec: &Recording) -> Ask {
    let all = channels(rec, &["V5", "V3", "V1", "I", "P", "EN"]);
    Ask::new(0..rec.length(), all).width(480.0)
}

/// The class of a row's name.
const NAME: &str = "f-ink t600";

/// The text of each element of `class`, in the order drawn, with its x and y.
fn texts(doc: &roxmltree::Document, class: &str) -> Vec<(String, f64, f64)> {
    (doc.descendants())
        .filter(|n| n.has_tag_name("text") && n.attribute("class") == Some(class))
        .map(|n| (n.text().unwrap().to_owned(), attr(n, "x"), attr(n, "y")))
        .collect()
}

#[test]
fn an_overlaid_row_names_its_traces_in_a_key_each_after_its_dashed_swatch() {
    let out = overlaid_svg(&overlaid_sidecar(), every_channel);
    let doc = roxmltree::Document::parse(&out).unwrap();
    // The overlays' rows: the rails under their label, the load's two joined.
    let names: Vec<String> = texts(&doc, "f-ink-2 t500")
        .into_iter()
        .map(|t| t.0)
        .collect();
    assert_eq!(names, ["Rails", "I / P"]);
    assert_eq!(texts(&doc, NAME).len(), 1, "EN's alone");
    let keys = texts(&doc, "f-ink-2 t400");
    let shown: Vec<&str> = (keys.iter())
        .filter(|t| t.1 < 100.0)
        .map(|t| t.0.as_str())
        .collect();
    assert_eq!(shown, ["V5", "V3", "V1", "I", "P"]);
    // Each name after its swatch, which is a period of its dash and at least 18 px: 6 + 18 + 4
    // px from the left, at 2 device px a px.
    assert!(
        keys.iter().filter(|t| t.1 < 100.0).all(|t| t.1 == 56.0),
        "{keys:?}"
    );
    // The swatches, in the order the key draws them: solid; then --dash-overlay-2, 6 2 6 6 px at a
    // 2 px line, so 4.5 1.5 4.5 4.5 at the trace's 1.5, in device px; then --dash-overlay-3.
    let swatches: Vec<(Option<String>, f64)> = (doc.descendants())
        .filter(|n| {
            n.has_tag_name("path")
                && n.attribute("class")
                    .is_some_and(|c| c.starts_with("s-overlaid"))
        })
        .filter_map(|n| {
            let r = runs(n.attribute("d").unwrap());
            (r.len() == 1 && r[0].len() == 2 && r[0][0].0 == 12.0).then(|| {
                (
                    n.attribute("stroke-dasharray").map(str::to_owned),
                    r[0][1].0 - r[0][0].0,
                )
            })
        })
        .collect();
    let want = |d: Option<&str>| (d.map(str::to_owned), 36.0);
    assert_eq!(
        swatches,
        [
            want(None),
            want(Some("9 3 9 9")),
            want(Some("9 3 3 3 3 3")),
            want(None),
            want(Some("9 3 9 9"))
        ]
    );
}

#[test]
fn a_key_too_wide_for_its_room_takes_that_of_the_line_samples_beside_the_marks() {
    let labelled = |label: &str| {
        let own = format!("{label}\nscale = \"own\"");
        let sidecar = overlaid_sidecar().replacen("scale = \"own\"", &own, 1);
        let rec = open_with(OVERLAID, &sidecar);
        let ask = Ask::new(0..rec.length(), channels(&rec, &["I", "P"]));
        (rec, ask)
    };
    // The names shown, how many line samples lie beside them and the marks, and how much of the
    // width is left of the plot.
    let drawn = |(rec, ask): (Arc<Recording>, Ask)| {
        let out = svg(&rec, &ask);
        let doc = roxmltree::Document::parse(&out).unwrap();
        let (left, _) = plot_edges(&doc);
        let names: Vec<String> = (texts(&doc, "f-ink-2 t500").into_iter())
            .chain(texts(&doc, "f-ink-2 t400"))
            .filter(|t| t.1 < left && !t.0.contains('\u{a0}'))
            .map(|t| t.0)
            .collect();
        let samples = (doc.descendants())
            .filter(|n| n.has_tag_name("path"))
            .filter(|n| (n.attribute("class")).is_some_and(|c| c.starts_with("s-overlaid")))
            .flat_map(|n| runs(n.attribute("d").unwrap()))
            .filter(|r| r.iter().all(|p| p.0 < left))
            .count();
        let across: f64 = (doc.root_element().attribute("viewBox").unwrap())
            .split(' ')
            .nth(2)
            .unwrap()
            .parse()
            .unwrap();
        (names, samples, left / across)
    };
    let at_85_mm = |label: &str| {
        let (rec, ask) = labelled(label);
        drawn((rec, ask.paper(85.0, 300.0)))
    };
    // A journal's column: every name, and a line sample beside each in the key and each mark.
    let (names, samples, left) = at_85_mm("");
    assert_eq!((names.join(", "), samples), ("I / P, I, P".into(), 6));
    assert!(left < 0.41, "{left}");
    // Narrower, the names stay, and the marks' samples go.
    let (rec, ask) = labelled("");
    let (names, samples, _) = drawn((rec, ask.width(270.0)));
    assert_eq!((names.join(", "), samples), ("I / P, I, P".into(), 2));
    // A label is squeezed for the samples, but not cut for them.
    let (names, samples, _) = at_85_mm("label = \"Battery load\"");
    assert_eq!(
        (names.join(", "), samples),
        ("Battery load, I, P".into(), 6)
    );
    let (names, samples, _) = at_85_mm("label = \"Load at the battery\"");
    assert_eq!(
        (names.join(", "), samples),
        ("Load at the battery, I, P".into(), 2)
    );
}

/// The y of each corner or point of the trace drawn in `class`, in device px.
fn drawn_ys(doc: &roxmltree::Document, class: &str) -> Vec<f64> {
    (doc.descendants())
        .filter(|n| n.has_tag_name("path") && n.attribute("class") == Some(class))
        .flat_map(|n| runs(n.attribute("d").unwrap()))
        .flatten()
        .map(|p| p.1)
        .collect()
}

#[test]
fn a_shared_scale_draws_every_trace_over_one_range_and_each_its_own_over_its_own() {
    let out = overlaid_svg(&overlaid_sidecar(), every_channel);
    let doc = roxmltree::Document::parse(&out).unwrap();
    // The rails' range is 1 V to 6 V, over the row from 48 px, under the axis and the lane of one
    // note, 72 tall, less 6 px either end: V5's 5 V at 66 px, V1's 1.8 V at 104.4, at 2 device px a
    // px, a line's half width either side.
    let near = |ys: &[f64], y: f64| ys.iter().any(|&v| (v - y).abs() <= 2.0);
    let (v5, v1) = (drawn_ys(&doc, "f-overlaid0"), drawn_ys(&doc, "f-overlaid2"));
    assert!(
        near(&v5, 132.0) && v5.iter().all(|&y| (y - 132.0).abs() < 6.0),
        "{v5:?}"
    );
    assert!(
        near(&v1, 208.8) && v1.iter().all(|&y| (y - 208.8).abs() < 6.0),
        "{v1:?}"
    );
    // The load's row: I from 0 to 150 mA, P from 0 to 400 mW, each its own. Its row is right
    // under the rails', from 120 px, 72 tall: I at 120 mA is 4/5 up from 186 px to 126, at 138; P at
    // about 392 mW, near its top, at 127.
    let marks = marks(&doc);
    let labels: Vec<&str> = marks.iter().map(|(t, _)| t.as_str()).collect();
    let nb = |s: &'static str| s.replace(' ', "\u{a0}");
    assert_eq!(
        labels,
        ["6 V", "1 V", "150 mA", "0 mA", "400 mW", "0 mW"]
            .map(nb)
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
    );
    let (i, p) = (drawn_ys(&doc, "f-overlaid3"), drawn_ys(&doc, "f-overlaid4"));
    assert!(near(&i, 276.0), "I: {i:?}");
    assert!(!near(&i, 254.0) && near(&p, 254.0), "P: {p:?}");
    // The rails' marks at their values, as a channel's: 6 V's rule at 54 px, its label 7 px under
    // it; 1 V's at 114 px, its label's baseline 2 px under it. The load's stacked from the row's top
    // and bottom in the traces' order, 13 px apart, I's outermost: from 120 + 13 px down, and from
    // 120 + 72 - 4 up.
    let ys: Vec<f64> = marks.iter().map(|m| m.1).collect();
    assert_eq!(ys, [122.0, 232.0, 266.0, 376.0, 292.0, 350.0], "{marks:?}");
}

#[test]
fn a_dashed_bands_steep_column_draws_whole_and_its_flat_columns_take_the_dash() {
    // A thousand samples over 400 columns: bands.
    let rec = open_with(OVERLAID, &overlaid_sidecar());
    let window = 5_000..15_000;
    let ask = Ask::new(window.clone(), channels(&rec, &["I", "P"])).width(360.0);
    let out = svg(&rec, &ask);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let (left, right) = plot_edges(&doc);
    let x = |t: i64| {
        left + (t - window.start) as f64 / (window.end - window.start) as f64 * (right - left)
    };
    // P is second: dashed. The group drawing its bands, and the rects it is clipped to.
    let group = (doc.descendants())
        .find(|n| {
            n.has_tag_name("g")
                && n.children()
                    .any(|c| c.attribute("class") == Some("f-overlaid1"))
        })
        .expect("P's bands");
    let id = group.attribute("clip-path").unwrap();
    let id = &id["url(#".len()..id.len() - 1];
    let clip = (doc.descendants())
        .find(|n| n.has_tag_name("clipPath") && n.attribute("id") == Some(id))
        .unwrap();
    let rects: Vec<(f64, f64)> = (clip.children())
        .filter(|n| n.has_tag_name("rect"))
        .map(|n| (attr(n, "x"), attr(n, "x") + attr(n, "width")))
        .collect();
    assert!(rects.len() > 20, "the dash cuts the band: {rects:?}");
    // The dash from the plot's left, where the data starts: --dash-overlay-2's first dash, 6 px at
    // a 2 px line, at a line 3 device px wide.
    let start = left.round();
    assert_eq!(rects[0], (start, start + 9.0));
    // The load's step at 10 ms is steep, whatever the dash: a rect holds it.
    let step = x(10_000);
    assert!(
        rects.iter().any(|&(a, b)| a <= step && step < b),
        "the step at {step} in a gap: {rects:?}"
    );
    // I is first: solid, its bands clipped to its data alone.
    let solid = (doc.descendants())
        .find(|n| {
            n.has_tag_name("g")
                && n.children()
                    .any(|c| c.attribute("class") == Some("f-overlaid0"))
        })
        .expect("I's bands");
    let id = solid.attribute("clip-path").unwrap();
    let id = &id["url(#".len()..id.len() - 1];
    let n = (doc.descendants())
        .find(|n| n.has_tag_name("clipPath") && n.attribute("id") == Some(id))
        .unwrap()
        .children()
        .filter(|n| n.has_tag_name("rect"))
        .count();
    assert_eq!(n, 1);
}

#[test]
fn an_overlaid_traces_colour_is_its_series_then_the_design_systems_value_of_it_then_its_place() {
    let out = overlaid_svg(&overlaid_sidecar(), every_channel);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let style = (doc.descendants())
        .find(|n| n.has_tag_name("style"))
        .and_then(|n| n.text())
        .unwrap();
    let (day, night) = tokens();
    let (light, dark) = style
        .split_once("@media (prefers-color-scheme: dark)")
        .unwrap();
    // V5 first: the trace's colour, ink here; V3 second: the second ink; I names the series
    // verge, which a page sets, the design system's value of it under it.
    for (faces, values) in [(light, &day), (dark, &night)] {
        let ink = format!("var(--ink,{})", values["ink"]);
        let ink2 = format!("var(--ink-2,{})", values["ink-2"]);
        let verge = &values["series-verge"];
        let fills: Vec<&str> = (faces.lines())
            .filter(|l| l.starts_with(".f-overlaid"))
            .collect();
        for want in [
            format!(".f-overlaid0{{fill:{ink}}}"),
            format!(".f-overlaid1{{fill:{ink2}}}"),
            format!(".f-overlaid3{{fill:var(--series-verge,{verge})}}"),
        ] {
            assert!(
                fills.contains(&want.as_str()),
                "{want} not among {fills:#?}"
            );
        }
    }
}

#[test]
fn an_overlaid_rows_own_scales_make_it_as_tall_as_its_names_column_needs() {
    // The rails each on its own scale: six marks stacked, 13 px each, and 12 px more.
    let own = overlaid_sidecar().replace("scale = \"shared\"", "scale = \"own\"");
    let out = overlaid_svg(&own, |rec| {
        Ask::new(0..rec.length(), channels(rec, &["V5", "V3", "V1"])).width(480.0)
    });
    let doc = roxmltree::Document::parse(&out).unwrap();
    // The row from 26 px, the sidecar's one annotation being on I, 90 tall, and 4 px under it.
    assert_eq!(doc.root_element().attribute("height"), Some("120"));
}

#[test]
fn an_empty_choice_of_overlays_draws_each_channel_in_a_row_of_its_own() {
    let out = overlaid_svg(&overlaid_sidecar(), |rec| {
        every_channel(rec).overlays(Some(Vec::new()))
    });
    let doc = roxmltree::Document::parse(&out).unwrap();
    let named = |doc: &roxmltree::Document, class: &str| -> Vec<String> {
        texts(doc, class).into_iter().map(|t| t.0).collect()
    };
    assert_eq!(named(&doc, NAME), ["V5", "V3", "V1", "I", "P", "EN"]);
    assert!(!out.contains("overlaid"), "no overlaid trace");
    // Some of the declared: the rails alone.
    let rec = open_with(OVERLAID, &overlaid_sidecar());
    let rails = rec.overlays().unwrap()[..1].to_vec();
    let out = svg(&rec, &every_channel(&rec).overlays(Some(rails)));
    let doc = roxmltree::Document::parse(&out).unwrap();
    assert_eq!(named(&doc, "f-ink-2 t500"), ["Rails"]);
    assert_eq!(named(&doc, NAME), ["I", "P", "EN"]);
}

#[test]
fn an_overlay_of_another_recordings_channels_is_an_error_not_a_panic() {
    // The rails' and the load's overlays name channels 0 to 4: energy's 3 and 4 are digital.
    let theirs = open_with(OVERLAID, &overlaid_sidecar()).overlays().unwrap();
    let rec = open("web/fixtures/energy.tickwave");
    let ask = Ask::new(0..rec.length(), (0..rec.channels().len()).collect()).overlays(Some(theirs));
    let got = render(&rec, &ask, &AtomicBool::new(false), &|_, _, _| {}).map(|_| ());
    assert!(
        matches!(&got, Err(escapement_tickwave_render::Error::Channel(name, _)) if name == "range"),
        "{got:?}"
    );
}

#[test]
fn a_swatch_is_a_whole_period_of_its_dash_where_that_is_longer_than_18_px() {
    // P's own dash, 10 line widths on and 4 off: 21 px at the trace's 1.5 px.
    let long =
        overlaid_sidecar().replace("{ channel = \"P\" }", "{ channel = \"P\", dash = [10, 4] }");
    let out = overlaid_svg(&long, every_channel);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let key: Vec<(Option<&str>, f64)> = (doc.descendants())
        .filter(|n| n.has_tag_name("path") && n.attribute("class") == Some("s-overlaid4"))
        .map(|n| {
            let r = runs(n.attribute("d").unwrap());
            let length = r[0][1].0 - r[0][0].0;
            (
                n.attribute("stroke-dasharray"),
                (length * 1e6).round() / 1e6,
            )
        })
        .filter(|(_, length)| *length < 100.0)
        .collect();
    // The key's, then the two before its marks, each as long, at 2 device px a px.
    assert_eq!(key, [(Some("30 12"), 42.0); 3]);
}

#[test]
fn an_overlaid_row_washes_where_any_trace_lost_data_once() {
    // A and B, each losing the same 20 samples between two runs.
    let first: Vec<u64> = vec![1000; 100];
    let second: Vec<u64> = vec![2000; 100];
    let runs: [(i64, u64, &[&[u64]]); 2] =
        [(0, 0, &[&first, &first]), (120, 20, &[&second, &second])];
    let bytes = bench::analog_file(&[("A", 1000), ("B", 1000)], &runs);
    let rec = Recording::open(Arc::new(bytes), Cache::new(64 << 20)).unwrap();
    let id = rec.content_id().unwrap().to_string();
    let sidecar = bench::overlay_sidecar(&id, "shared", &["A", "B"]);
    let rec = Arc::new(rec.with_sidecar(&sidecar, &[]).unwrap());
    // Each wash's span, in ticks, and its top, in device px.
    let washes = |ask: Ask| {
        let out = svg(&rec, &ask.width(200.0));
        let doc = roxmltree::Document::parse(&out).unwrap();
        let (left, right) = plot_edges(&doc);
        let tick = |x: f64| (x - left) / (right - left) * 220.0;
        (doc.descendants())
            .filter(|n| n.has_tag_name("rect") && n.attribute("class") == Some("f-ink"))
            .map(|n| {
                let x = attr(n, "x");
                let span = (tick(x).round(), tick(x + attr(n, "width")).round());
                (span, attr(n, "y"))
            })
            .collect::<Vec<_>>()
    };
    let overlaid = washes(Ask::new(0..220, vec![0, 1]));
    assert_eq!(overlaid, [((100.0, 120.0), 52.0)]);
    // Apart, each row its own.
    let apart = washes(Ask::new(0..220, vec![0, 1]).overlays(Some(Vec::new())));
    assert_eq!(apart, [((100.0, 120.0), 52.0), ((100.0, 120.0), 196.0)]);
}

#[test]
fn a_flat_channels_row_is_one_resolution_step_its_marks_in_the_channels_digits() {
    // 100 mV throughout, a code a mV: no spread, so the range is one step of the resolution, 100
    // mV to 101 mV, never a finer one.
    let bytes = bench::analog_file(&[("A", 1000)], &[(0, 0, &[&[100; 1000]])]);
    let rec = Arc::new(Recording::open(Arc::new(bytes), Cache::new(64 << 20)).unwrap());
    let out = svg(&rec, &Ask::new(0..1000, vec![0]).width(200.0));
    let doc = roxmltree::Document::parse(&out).unwrap();
    let labels: Vec<String> = marks(&doc).into_iter().map(|(t, _)| t).collect();
    assert_eq!(labels, ["101\u{a0}mV", "100\u{a0}mV"]);
}

/// A recording of two channels in V at 1 MHz, a sample a tick from tick 0, A a code a mV with
/// codes `a` and B a code each 10 mV with codes `b`, overlaid on one scale, B first.
fn shared_by_two_resolutions(a: &[u64], b: &[u64]) -> Arc<Recording> {
    let bytes = bench::analog_file(&[("A", 1000), ("B", 100)], &[(0, 0, &[a, b])]);
    let rec = Recording::open(Arc::new(bytes), Cache::new(64 << 20)).unwrap();
    let id = rec.content_id().unwrap().to_string();
    let sidecar = bench::overlay_sidecar(&id, "shared", &["B", "A"]);
    Arc::new(rec.with_sidecar(&sidecar, &[]).unwrap())
}

#[test]
fn a_shared_scale_is_out_to_round_steps_by_its_finest_resolution() {
    // Both at 100 mV throughout.
    let rec = shared_by_two_resolutions(&[100; 1000], &[10; 1000]);
    let out = svg(&rec, &Ask::new(0..1000, vec![0, 1]).width(200.0));
    let doc = roxmltree::Document::parse(&out).unwrap();
    // No spread: the range spans A's 1 mV, the finer, one step of it: 100 mV to 101 mV, in whole
    // millivolts. By B's 10 mV it would be 100 mV to 110 mV.
    let labels: Vec<String> = marks(&doc).into_iter().map(|(t, _)| t).collect();
    assert_eq!(labels, ["101\u{a0}mV", "100\u{a0}mV"]);
    // Both traces flat at the range's bottom, 6 px over the row's: (26 + 72 - 6) px at 2 device
    // px a px.
    for k in 0..2 {
        let ys = drawn_ys(&doc, &format!("f-overlaid{k}"));
        assert!(
            !ys.is_empty() && ys.iter().all(|&y| (y - 184.0).abs() <= 2.0),
            "{k}: {ys:?}"
        );
    }
}

#[test]
fn a_shared_fitted_row_marks_by_its_finest_resolution() {
    // A climbs a millivolt a tick from 100 mV; B holds 100 mV. Over ticks 0 to 3 they show 100 to
    // 103 mV, fitted to 99.5 to 103.5 mV, four of A's steps. Marked by A's millivolt, the finer:
    // 103 mV and 100 mV. By B's 10 mV, the first trace's, it would be 100 mV alone.
    let a: Vec<u64> = (100..1100).collect();
    let rec = shared_by_two_resolutions(&a, &[10; 1000]);
    let ask = Ask::new(0..3, vec![0, 1]).width(300.0).values(Values::Fit);
    assert_eq!(
        mark_labels(&rec, &ask),
        ["103\u{a0}mV".to_owned(), "100\u{a0}mV".to_owned()]
    );
}

/// A recording of analog channels in V at 1 MHz, a code a mV, a sample a tick from tick 0:
/// channel k's codes `codes[k]`; and with `overlay`, a sidecar overlaying all of them on that
/// scale.
fn ramps(codes: &[Vec<u64>], overlay: Option<&str>) -> Arc<Recording> {
    let names: Vec<String> = (0..codes.len()).map(|k| format!("A{k}")).collect();
    let channels: Vec<(&str, i64)> = names.iter().map(|n| (n.as_str(), 1000)).collect();
    let codes: Vec<&[u64]> = codes.iter().map(Vec::as_slice).collect();
    let bytes = bench::analog_file(&channels, &[(0, 0, &codes)]);
    let rec = Recording::open(Arc::new(bytes), Cache::new(64 << 20)).unwrap();
    let Some(scale) = overlay else {
        return Arc::new(rec);
    };
    let traces: Vec<&str> = names.iter().map(String::as_str).collect();
    let sidecar = bench::overlay_sidecar(&rec.content_id().unwrap().to_string(), scale, &traces);
    Arc::new(rec.with_sidecar(&sidecar, &[]).unwrap())
}

/// The marks' labels of `ask` over `rec`, in the order drawn.
fn mark_labels(rec: &Arc<Recording>, ask: &Ask) -> Vec<String> {
    let out = svg(rec, ask);
    let doc = roxmltree::Document::parse(&out).unwrap();
    marks(&doc).into_iter().map(|(t, _)| t).collect()
}

/// A0 from 1 V up a mV a sample to 2 V; A1 from 2 V up 2 mV a sample to 4 V.
fn two_ramps() -> Vec<Vec<u64>> {
    vec![
        (0..=1000).map(|k| 1000 + k).collect(),
        (0..=1000).map(|k| 2000 + 2 * k).collect(),
    ]
}

#[test]
fn fitted_values_follow_the_window_and_mark_a_set_ranges_round_values() {
    let rec = ramps(&two_ramps()[..1], None);
    let nb = |s: &str| s.replace(' ', "\u{a0}");
    // Whole: 1 V to 2 V, out to steps of a quarter of its spread, 0.5 V.
    let whole = Ask::new(0..250, vec![0]).width(240.0);
    assert_eq!(mark_labels(&rec, &whole), [nb("2.0 V"), nb("1.0 V")]);
    // Fitted, the first 250 µs show 1 V to 1.25 V: inside the row's limits, so that is the range,
    // and its marks are round values a tenth of it apart, 0.05 V, the highest and lowest inside.
    let fit = whole.clone().values(Values::Fit);
    assert_eq!(mark_labels(&rec, &fit), [nb("1.25 V"), nb("1.00 V")]);
    // Where the window shows nothing, the whole range stays.
    let past = Ask::new(2000..3000, vec![0])
        .width(240.0)
        .values(Values::Fit);
    assert_eq!(mark_labels(&rec, &past), [nb("2.0 V"), nb("1.0 V")]);
    // Four samples, 1 V to 1.003 V: narrower than the row's limit, four resolution steps, so the
    // range is 4 mV about their middle, 0.9995 V to 1.0035 V. The row's values span 60 px from
    // 92 px up: 1 V sits an eighth of it up, at 84.5 px, and each mV 15 px higher; at 2 device px
    // a px.
    let narrow = svg(
        &rec,
        &Ask::new(0..3, vec![0]).width(400.0).values(Values::Fit),
    );
    let doc = roxmltree::Document::parse(&narrow).unwrap();
    assert_eq!(drawn_ys(&doc, "s-trace"), [169.0, 139.0, 109.0, 79.0]);
    // The read holds the sample before the window too, 1.099 V at tick 99, which the line runs
    // from; the fit is the window's, 1.1 V to 1.25 V, so that sample sits 0.4 px under the row's
    // values, and 1.25 V at their top, 32 px.
    let mid = svg(
        &rec,
        &Ask::new(100..250, vec![0]).width(400.0).values(Values::Fit),
    );
    let doc = roxmltree::Document::parse(&mid).unwrap();
    let ys = drawn_ys(&doc, "s-trace");
    assert_eq!((ys[0], ys[ys.len() - 1]), (184.8, 64.0), "{ys:?}");
}

#[test]
fn the_names_column_holds_room_for_the_widest_mark_fitted_or_not() {
    let rec = ramps(&two_ramps()[..1], None);
    let left = |ask: Ask| plot_edges(&roxmltree::Document::parse(&svg(&rec, &ask)).unwrap()).0;
    let fit = |w: Range<i64>| Ask::new(w, vec![0]).width(400.0).values(Values::Fit);
    // Marks of different widths, 1.25 V's and those of the four samples' 3 mV, and the whole
    // range's, the plot in one place: the room of the widest label V's unit can take.
    let whole = left(Ask::new(0..250, vec![0]).width(400.0));
    assert_eq!(left(fit(0..250)), left(fit(0..3)));
    assert_eq!(left(fit(0..250)), whole);
}

#[test]
fn fitted_an_overlaid_row_shares_one_range_or_marks_each_traces_edges() {
    let nb = |s: &str| s.replace(' ', "\u{a0}");
    let ask = Ask::new(0..250, vec![0, 1])
        .width(300.0)
        .values(Values::Fit);
    // Shared: the two show 1 V to 1.25 V and 2 V to 2.5 V; the row fits 1 V to 2.5 V, its marks
    // round values a tenth of it apart, 0.2 V: 2.4 V and 1.0 V.
    let shared = ramps(&two_ramps(), Some("shared"));
    assert_eq!(mark_labels(&shared, &ask), [nb("2.4 V"), nb("1.0 V")]);
    // Each its own: each trace's range, its marks at its edges a place finer than a set range's,
    // the thousandths.
    let own = ramps(&two_ramps(), Some("own"));
    assert_eq!(
        mark_labels(&own, &ask),
        [nb("1.250 V"), nb("1.000 V"), nb("2.500 V"), nb("2.000 V")]
    );
}

#[test]
fn fitted_marks_keep_to_the_channels_digits_one_where_its_steps_leave_one_inside() {
    let nb = |s: &str| s.replace(' ', "\u{a0}");
    // Four samples of the 1 mV ramp fit 0.9995 V to 1.0035 V: a tenth of it is finer than the
    // resolution, so the marks step by 1 mV, 1.003 V and 1.000 V.
    let rec = ramps(&two_ramps()[..1], None);
    let narrow = Ask::new(0..3, vec![0]).width(400.0).values(Values::Fit);
    assert_eq!(mark_labels(&rec, &narrow), [nb("1.003 V"), nb("1.000 V")]);
    // 100 mV, then 101 mV: the whole range is those two. The first half's one value fits the
    // least span, 1 mV, about it, 99.5 mV to 100.5 mV, where 100 mV is the one step inside: one
    // mark, in the middle of the row, its label under its rule, 7 px under 62 px.
    let step: Vec<u64> = (0..2000)
        .map(|k| if k < 1000 { 100 } else { 101 })
        .collect();
    let rec = ramps(&[step], None);
    let one = Ask::new(0..1000, vec![0]).width(400.0).values(Values::Fit);
    let out = svg(&rec, &one);
    let doc = roxmltree::Document::parse(&out).unwrap();
    assert_eq!(marks(&doc), [(nb("100 mV"), 138.0)]);
    // Each on its own scale, the ends of each fitted range to the channel's millivolts.
    let own = ramps(&two_ramps(), Some("own"));
    let ask = Ask::new(0..3, vec![0, 1]).width(300.0).values(Values::Fit);
    assert_eq!(
        mark_labels(&own, &ask),
        [nb("1.004 V"), nb("1.000 V"), nb("2.006 V"), nb("2.000 V")]
    );
}

#[test]
fn a_bundled_sidecar_that_doesnt_read_draws_every_channel_in_a_row_of_its_own() {
    use escapement_tickwave_view::format::bundle::bundle;
    use escapement_tickwave_view::format::decode::Footer;
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures");
    let plain = std::fs::read(path.join("overlaid.tickwave")).unwrap();
    let text = std::fs::read_to_string(path.join("overlaid.annotations.toml")).unwrap();
    let files = BTreeMap::from([("overlaid.annotations.toml".to_owned(), text)]);
    let bundled = bundle(&plain, &Footer::parse_file(&plain).unwrap(), files, 3).unwrap();
    let open =
        |b: &[u8]| Arc::new(Recording::open(Arc::new(b.to_vec()), Cache::new(64 << 20)).unwrap());
    let every = |rec: &Recording| Ask::new(0..rec.length(), (0..rec.channels().len()).collect());
    // Read, the bundle overlays the rails in one row.
    let good = open(&bundled);
    assert!(svg(&good, &every(&good)).contains(">Rails<"));
    // Its bundle record broken in the middle: the recording opens, its sidecar doesn't read.
    let (at, len) = Footer::parse_file(&bundled).unwrap().bundle.unwrap();
    let mut broken = bundled;
    for b in &mut broken[at as usize + len as usize / 2..][..8] {
        *b ^= 0xff;
    }
    let bad = open(&broken);
    assert!(bad.overlays().is_err());
    // Every channel in a row of its own, drawn without failing, with the same words as the plain
    // recording: the lane keeps its room, as a bundle is expected to annotate, and says nothing.
    let plain = open(&plain);
    let words = |out: String| {
        let doc = roxmltree::Document::parse(&out).unwrap();
        (texts_at(&doc).into_iter())
            .map(|(t, _)| t)
            .collect::<Vec<_>>()
    };
    let (bad, plain) = (
        words(svg(&bad, &every(&bad))),
        words(svg(&plain, &every(&plain))),
    );
    assert_eq!(bad, plain);
    assert!(
        !bad.iter()
            .any(|t| t == "Rails" || t.starts_with("No annotations"))
    );
}

/// A sidecar with no annotation in it, as one that stores a view alone, moves no row.
#[test]
fn a_bundled_sidecar_with_no_annotation_draws_as_the_plain_recording_does() {
    use escapement_tickwave_view::format::bundle::bundle;
    use escapement_tickwave_view::format::decode::Footer;
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures");
    let plain = std::fs::read(path.join("overlaid.tickwave")).unwrap();
    let footer = Footer::parse_file(&plain).unwrap();
    let text = format!(
        "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{}\"\n",
        footer.header.content_id
    );
    let files = BTreeMap::from([("overlaid.annotations.toml".to_owned(), text)]);
    let bundled = bundle(&plain, &footer, files, 3).unwrap();
    let drawn = |b: Vec<u8>| {
        let rec = Arc::new(Recording::open(Arc::new(b), Cache::new(64 << 20)).unwrap());
        svg(&rec, &Ask::new(0..rec.length(), vec![0]))
    };
    assert_eq!(drawn(bundled), drawn(plain));
}

/// The case named `name`'s SVG, parsed.
fn case_doc(name: &str) -> String {
    let c = cases().into_iter().find(|c| c.name == name).unwrap();
    case_svg(&c).2
}

/// Each text drawn and its baseline's y, in device px, in document order.
fn texts_at(doc: &roxmltree::Document) -> Vec<(String, f64)> {
    (doc.descendants())
        .filter(|n| n.has_tag_name("text"))
        .map(|n| (n.text().unwrap_or("").to_owned(), attr(n, "y")))
        .collect()
}

/// The SWD fixture over its whole length at `width`, decoded.
fn swd_whole(width: f64) -> String {
    let rec = open_with(
        SWD,
        &std::fs::read_to_string(root().join(SWD_DECODED)).unwrap(),
    );
    let ask = Ask::new(0..rec.length(), channels(&rec, &["SWCLK", "SWDIO"]))
        .width(width)
        .decoders(registry())
        .unfold(Unfold::All);
    svg(&rec, &ask)
}

#[test]
fn a_box_shows_the_fullest_label_its_room_holds_and_none_where_none_fits() {
    let out = case_doc("jtag-dap-decoded");
    let doc = roxmltree::Document::parse(&out).unwrap();
    let texts: Vec<String> = texts_at(&doc).into_iter().map(|(t, _)| t).collect();
    let has = |t: &str| texts.iter().any(|x| x == t);
    // ADIv5's SELECT, CSW and TAR boxes leave 41.1 px for a label: "SELECT", 42.07 px, doesn't
    // fit, so neither of their two boxes has one; "CSW" and "TAR" do. AP read IDR's box holds
    // 117.7 px: "AP read IDR 0x24770011" and "AP read 0xFC 0x24770011" are wider, "AP read IDR"
    // is the fullest that fits.
    assert!(!has("SELECT"), "{texts:?}");
    assert!(has("CSW") && has("TAR") && has("AP read IDR"), "{texts:?}");
    assert!(
        !has("AP read IDR 0x24770011") && !has("AP read"),
        "{texts:?}"
    );
    // One transfer across the plot: its fullest label.
    let out = case_doc("swd-decoded-transfer");
    let doc = roxmltree::Document::parse(&out).unwrap();
    let texts: Vec<String> = texts_at(&doc).into_iter().map(|(t, _)| t).collect();
    assert!(
        texts.iter().any(|t| t == "Read AP 0x0C: OK, 0x24770011"),
        "{texts:?}"
    );
}

/// JTAG-DP's read of DP 0x0C overlaps the read of AP 0x0C before it, and ADIv5's RDBUFF read AP read
/// IDR: each pair shares its row, 20 px to an item. Where none overlap, the row that stands for a
/// decoder is 32 px and one of its others 24.
#[test]
fn a_decoded_row_is_as_tall_as_what_it_holds() {
    // How far each name lies under the one before it, in CSS px, each in its row's middle.
    let steps = |window: Range<i64>| {
        let sidecar = std::fs::read_to_string(root().join(JTAG_DECODED)).unwrap();
        let rec = open_with("testdata/decoders/jtag-dap.tickwave", &sidecar);
        let ask = Ask::new(window, channels(&rec, &["TCK"]))
            .decoders(registry())
            .unfold(Unfold::All);
        let out = svg(&rec, &ask);
        let doc = roxmltree::Document::parse(&out).unwrap();
        let names = [
            "JTAG", "states", "TAPs", "bits", "JTAG-DP", "ADIv5", "MEM-AP",
        ];
        let at = names.map(|n| text_y(&doc, n).unwrap() / 2.0);
        at.windows(2).map(|w| w[1] - w[0]).collect::<Vec<f64>>()
    };
    let whole = [28.0, 24.0, 24.0, 32.0, 40.0, 36.0];
    assert_eq!(steps(0..641_200), whole);
    let apart = [28.0, 24.0, 24.0, 28.0, 32.0, 32.0];
    assert_eq!(steps(60_000..160_000), apart);
    let out = case_doc("jtag-dap-decoded");
    let doc = roxmltree::Document::parse(&out).unwrap();
    let y = |label: &str| text_y(&doc, label).unwrap_or_else(|| panic!("no {label}"));
    assert_eq!(y("Read DP 0x0C: OK") - y("Read AP 0x0C: OK"), 40.0);
    assert_eq!(y("DP read RDBUFF") - y("AP read IDR"), 40.0);
}

#[test]
fn a_window_too_crowded_for_its_items_draws_each_rows_counts_instead() {
    let outlines = |out: &str| {
        let doc = roxmltree::Document::parse(out).unwrap();
        (doc.descendants())
            .filter(|n| n.has_tag_name("rect") && n.attribute("fill") == Some("none"))
            .count()
    };
    // At 282 px the plot is too narrow to draw the transfers apart, at 284 not: the plot's width,
    // not the figure's or its device px, decides.
    let (crowded, apart) = (swd_whole(282.0), swd_whole(284.0));
    assert_eq!(outlines(&crowded), 0);
    assert!(outlines(&apart) > 100, "{}", outlines(&apart));
    // Crowded, the counts: ink at the band's opacities.
    let doc = roxmltree::Document::parse(&crowded).unwrap();
    let counts = (doc.descendants())
        .filter(|n| n.has_tag_name("rect") && n.attribute("class") == Some("f-ink"))
        .filter(|n| n.attribute("fill-opacity").is_some())
        .count();
    assert!(counts > 100, "{counts}");
}

#[test]
fn a_box_too_narrow_to_outline_draws_as_a_line() {
    // Over the whole recording at 640 px, each "after ack" item is a px wide.
    let out = swd_whole(640.0);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let row = (texts_at(&doc).into_iter())
        .find(|(t, _)| t == "after ack")
        .unwrap()
        .1;
    // Its row: from 32 px above the name's baseline to 16 under it, in device px.
    let lines = (doc.descendants())
        .filter(|n| n.has_tag_name("path") && n.attribute("class") == Some("s-ink-2"))
        .flat_map(|n| runs(n.attribute("d").unwrap()))
        .filter(|r| r.len() == 2 && r[0].0 == r[1].0)
        .filter(|r| r[0].1 > row - 32.0 && r[1].1 < row + 16.0)
        .count();
    assert_eq!(lines, 6);
}

#[test]
fn a_transfers_parts_show_their_bits_where_every_cell_holds_one() {
    let out = case_doc("swd-decoded-transfer");
    let doc = roxmltree::Document::parse(&out).unwrap();
    let figures: Vec<&str> = (doc.descendants())
        .filter(|n| n.has_tag_name("text"))
        .filter(|n| n.attribute("class").is_some_and(|c| c.ends_with("f500")))
        .filter_map(|n| n.text())
        .collect();
    // The request's value, then the data's bits, a digit each.
    assert_eq!(figures.first(), Some(&"0x9F"), "{figures:?}");
    assert!(
        figures[1..].iter().all(|t| *t == "0" || *t == "1"),
        "{figures:?}"
    );
    assert_eq!(figures.len(), 1 + 36, "{figures:?}");
}

#[test]
fn a_label_fits_where_its_shaped_width_is_at_most_its_boxs_room() {
    // "Read AP 0x0C: OK, 0x24770011" shaped in Hanken Grotesk at 12 px is 170.892 px wide at 400,
    // as HarfBuzz shapes it, and 171.420 at 500. The transfer's box less 3 px either side: at 282
    // px, 171.149 px, which holds it; at 281, 170.170, which holds "Read AP 0x0C: OK" alone.
    let at = |width: f64| {
        let rec = open_with(
            SWD,
            &std::fs::read_to_string(root().join(SWD_DECODED)).unwrap(),
        );
        let ask = Ask::new(23_000..70_000, channels(&rec, &["SWCLK", "SWDIO"]))
            .width(width)
            .decoders(registry())
            .unfold(Unfold::All);
        let out = svg(&rec, &ask);
        let doc = roxmltree::Document::parse(&out).unwrap();
        // The transfer's box, the widest outlined: inset half a px, at 2 device px a px.
        let widest = (doc.descendants())
            .filter(|n| n.has_tag_name("rect") && n.attribute("class") == Some("s-ink-2"))
            .map(|n| attr(n, "width"))
            .fold(0.0, f64::max);
        let room = widest / 2.0 + 1.0 - 6.0;
        let label = (texts_at(&doc).into_iter())
            .map(|(t, _)| t)
            .find(|t| t.starts_with("Read AP"));
        (room, label)
    };
    let (room, label) = at(282.0);
    assert!((room - 171.149).abs() < 1e-3, "{room}");
    assert_eq!(label.as_deref(), Some("Read AP 0x0C: OK, 0x24770011"));
    let (room, label) = at(281.0);
    assert!((room - 170.170).abs() < 1e-3, "{room}");
    assert_eq!(label.as_deref(), Some("Read AP 0x0C: OK"));
}

#[test]
fn a_parts_bits_show_where_every_cell_holds_a_digits_ink_and_a_px() {
    // The fixture's clock is 1 µs, 1,000 ticks a cell. Martian Mono's "0" has 644 units of ink in
    // 1,000, 7.084 px at 11 px, so a cell takes 8.084 px for its bit to show. Over 47,000 ticks a
    // plot 380 px wide gives cells of 8.085 px, at a figure 481 px wide; at 480, 379 px gives 8.064.
    let bits = |width: f64| {
        let rec = open_with(
            SWD,
            &std::fs::read_to_string(root().join(SWD_DECODED)).unwrap(),
        );
        let ask = Ask::new(23_000..70_000, channels(&rec, &["SWCLK", "SWDIO"]))
            .width(width)
            .decoders(registry())
            .unfold(Unfold::All);
        let out = svg(&rec, &ask);
        let doc = roxmltree::Document::parse(&out).unwrap();
        let (left, right) = plot_edges(&doc);
        let digits = (doc.descendants())
            .filter(|n| n.has_tag_name("text"))
            .filter(|n| n.attribute("class").is_some_and(|c| c.ends_with("f500")))
            .filter(|n| matches!(n.text(), Some("0" | "1")))
            .count();
        ((right - left) / 2.0, digits)
    };
    assert_eq!(bits(481.0), (380.0, 36));
    assert_eq!(bits(480.0), (379.0, 0));
}

#[test]
fn a_parts_fill_takes_its_drivers_look_as_a_role_paint_does() {
    // roles.ts's `roleLook`: the page's token for the role, else the colour the sidecar declares
    // for it, else the first role without one the trace's colour and every later one ink. SWD's roles, none
    // declared, in the decoder's order: probe, the first, takes the trace's series.
    let swd = std::fs::read_to_string(root().join(SWD_DECODED)).unwrap();
    let drawn = |sidecar: &str| {
        let rec = open_with(SWD, sidecar);
        let ask = Ask::new(23_000..70_000, channels(&rec, &["SWCLK", "SWDIO"]))
            .width(640.0)
            .series(Some("verge".to_owned()))
            .decoders(registry())
            .unfold(Unfold::All);
        svg(&rec, &ask)
    };
    let out = drawn(&swd);
    for rule in [
        ".f-driver0{fill:var(--tickwave-role-probe,var(--series-verge,#0f8a6c))}",
        ".f-driver1{fill:var(--tickwave-role-target,var(--ink,#11171d))}",
        ".f-driver2{fill:var(--tickwave-role-neither,var(--ink,#11171d))}",
    ] {
        assert!(out.contains(rule), "{rule}");
    }
    // The request's part filled in the probe's, the turnaround in neither's, the acknowledge in
    // the target's, each at 0.18.
    let parts = |out: &str| -> Vec<(String, String)> {
        let doc = roxmltree::Document::parse(out).unwrap();
        (doc.descendants())
            .filter(|n| {
                n.attribute("class")
                    .is_some_and(|c| c.starts_with("f-driver"))
            })
            .map(|n| {
                let class = n.attribute("class").unwrap().to_owned();
                (class, n.attribute("fill-opacity").unwrap_or("1").to_owned())
            })
            .take(3)
            .collect()
    };
    let at = |k: [usize; 3]| k.map(|k| (format!("f-driver{k}"), "0.18".to_owned()));
    assert_eq!(parts(&out), at([0, 2, 1]));
    // The target declared, in a colour of its own by day and by night: it comes first, and the
    // probe after it keeps the trace's.
    let out = drawn(&format!(
        "{swd}\n[[role]]\nname = \"target\"\ncolour = [\"#aa0000\", \"#550000\"]\n"
    ));
    for rule in [
        ".f-driver0{fill:var(--tickwave-role-target,#aa0000)}",
        ".f-driver0{fill:var(--tickwave-role-target,#550000)}",
        ".f-driver1{fill:var(--tickwave-role-probe,var(--series-verge,#0f8a6c))}",
    ] {
        assert!(out.contains(rule), "{rule}");
    }
    // Each part by its driver's place among them all: the probe's request second, the target's
    // acknowledge first.
    assert_eq!(parts(&out), at([1, 2, 0]));
}

/// A stroked path: its runs, and its dash where it has one.
type Stroke = (Vec<Vec<(f64, f64)>>, Option<String>);

/// Each stroked path of `class`.
fn strokes(doc: &roxmltree::Document, class: &str) -> Vec<Stroke> {
    (doc.descendants())
        .filter(|n| n.has_tag_name("path") && n.attribute("class") == Some(class))
        .map(|n| {
            let dash = n.attribute("stroke-dasharray").map(str::to_owned);
            (runs(n.attribute("d").unwrap()), dash)
        })
        .collect()
}

#[test]
fn the_lane_of_notes_draws_each_note_in_its_sub_lane_as_a_view_does() {
    let out = case_doc("notes-aliases");
    let doc = roxmltree::Document::parse(&out).unwrap();
    let texts = texts_at(&doc);
    let at = |label: &str| texts.iter().find(|(t, _)| t == label).map(|(_, y)| *y);
    // The lane two px under the axis, each sub-lane 18 px: a label's baseline 11 px under its
    // sub-lane's top, at 26 + 18 k + 11 px, at 2 device px a px. By start: the span first, then the
    // missing alias's point, then, in the same sub-lane clear of it, the transfer the read cites,
    // its own label before the item's.
    assert_eq!(at("Hand-written"), Some(74.0));
    assert_eq!(at("Nothing"), Some(110.0));
    assert_eq!(at("The read: Read DP 0x00: OK, 0x6BA02477"), Some(110.0));
    // A span's bracket 14 px down its sub-lane, its ends 3 px under that; a point's tick from 3 px
    // down to the sub-lane's foot, its x on a px's middle.
    let (left, right) = plot_edges(&doc);
    let x = |ms: f64| (left + (ms - 377.04) / 0.1 * (right - left)) / 2.0;
    let mid = |x: f64| (x.round() + 0.5) * 2.0;
    let brackets = strokes(&doc, "s-ink-2");
    let span = vec![
        (mid(x(377.05)), 87.0),
        (mid(x(377.05)), 81.0),
        ((x(377.12).round() - 0.5) * 2.0, 81.0),
        ((x(377.12).round() - 0.5) * 2.0, 87.0),
    ];
    assert!(
        brackets
            .iter()
            .any(|(r, d)| r == std::slice::from_ref(&span) && d.is_none()),
        "{brackets:?}"
    );
    // The alias whose anchor holds no transfer: its tick dashed 3 px on and 2 off, it and its
    // label in the attention ink.
    let missing = strokes(&doc, "s-attention-ink");
    let tick = vec![(mid(x(377.06)), 94.0), (mid(x(377.06)), 124.0)];
    assert_eq!(missing, [(vec![tick], Some("6 4".to_owned()))]);
    let label = (doc.descendants())
        .find(|n| n.text() == Some("Nothing"))
        .unwrap();
    assert_eq!(label.attribute("class"), Some("f-attention-ink t400"));
}

/// The y of the text `label`'s baseline in `doc`, in device px; None where it isn't drawn.
fn text_y(doc: &roxmltree::Document, label: &str) -> Option<f64> {
    (texts_at(doc).into_iter())
        .find(|(t, _)| t == label)
        .map(|(_, y)| y)
}

/// The notes about any of the rows, in one lane over them all, and no room for one where there is
/// none.
#[test]
fn the_notes_of_the_rows_shown_lie_in_one_lane_over_them() {
    let at = |names: &[&str], labels: &[&str]| {
        let out = overlaid_svg(&overlaid_sidecar(), |rec| {
            Ask::new(0..rec.length(), channels(rec, names)).width(480.0)
        });
        let doc = roxmltree::Document::parse(&out).unwrap();
        (labels.iter()).map(|l| text_y(&doc, l)).collect::<Vec<_>>()
    };
    // The sidecar's one note is on I. A name's baseline is 4.5 px under its row's middle, at 2 device
    // px a px.
    let (name, label) = (|top: f64| Some((top + 36.0 + 4.5) * 2.0), "The load is on");
    let all = at(&["V5", "I"], &[label, "V5", "I"]);
    assert_eq!(all, [Some(74.0), name(48.0), name(120.0)]);
    assert_eq!(at(&["V5"], &[label, "V5"]), [None, name(26.0)]);
}

#[test]
fn a_lane_has_as_many_sub_lanes_as_its_notes_need() {
    // Spans of the synthetic SWD fixture, 640 px for 1,040,010 ticks, a letter each: the first
    // two and the first three over one another, and as many side by side.
    let swclk = |spans: &[(u32, u32)]| {
        let notes = (spans.iter().enumerate()).map(|(k, (start, end))| {
            format!(
                "\n[[annotation]]\nid = \"n{k}\"\nstart = {start}\nend = {end}\nlabel = \"N{k}\"\n"
            )
        });
        let id = open(SWD).content_id().unwrap();
        let head = format!("format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n");
        let rec = open_with(SWD, &notes.fold(head, |all, n| all + &n));
        let ask = Ask::new(0..rec.length(), channels(&rec, &["SWCLK"])).width(640.0);
        let out = svg(&rec, &ask);
        let doc = roxmltree::Document::parse(&out).unwrap();
        let labels = (0..spans.len()).filter(|k| text_y(&doc, &format!("N{k}")).is_some());
        (text_y(&doc, "SWCLK").unwrap(), labels.count())
    };
    // SWCLK's row starts 30 px and 18 px a sub-lane down, its name's baseline 18.5 px under that.
    let row = |sub_lanes: f64| (30.0 + 18.0 * sub_lanes + 18.5) * 2.0;
    let apart = [(0, 200_000), (300_000, 500_000), (600_000, 800_000)];
    assert_eq!(swclk(&apart), (row(1.0), 3));
    let two = [(0, 500_000), (100_000, 600_000), (700_000, 900_000)];
    assert_eq!(swclk(&two), (row(2.0), 3));
    let three = [(0, 500_000), (100_000, 600_000), (200_000, 700_000)];
    assert_eq!(swclk(&three), (row(3.0), 3));
    // A view's three at the most.
    let four = [
        (0, 500_000),
        (50_000, 600_000),
        (99_000, 700_000),
        (150_000, 800_000),
    ];
    assert_eq!(swclk(&four).0, row(3.0));
}

#[test]
fn a_sidecar_whose_only_annotations_alias_decoded_items_takes_the_lane() {
    let aliases = std::fs::read_to_string(root().join(ALIASES)).unwrap();
    let only = &aliases[..aliases.find("[[annotation]]\nid = \"none\"").unwrap()];
    assert!(!only.contains("start ="), "{only}");
    let rec = open_with("web/fixtures/identify-swd.tickwave", only);
    let ask = Ask::new(
        377_040_000..377_140_000,
        channels(&rec, &["SWCLK", "SWDIO"]),
    )
    .width(640.0)
    .decoders(registry());
    let out = svg(&rec, &ask);
    let doc = roxmltree::Document::parse(&out).unwrap();
    // The alias in the lane's one sub-lane, and the rows under the lane: SWCLK's from 48 px, its
    // name's baseline 4.5 px under the row's middle, 14 px down.
    let texts = texts_at(&doc);
    let at = |label: &str| texts.iter().find(|(t, _)| t == label).map(|(_, y)| *y);
    assert_eq!(at("The read: Read DP 0x00: OK, 0x6BA02477"), Some(74.0));
    assert_eq!(at("SWCLK"), Some((48.0 + 14.0 + 4.5) * 2.0));
}

/// middle-gap decoded as a clock on A, and `more` after its `[[decode]]` table.
fn clock_over_the_gap(more: &str) -> Arc<Recording> {
    let path = "web/fixtures/middle-gap.tickwave";
    let id = open(path).content_id().unwrap();
    let sidecar = format!(
        "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n\n[[decode]]\nid = \
         \"clock\"\ndecoder = \"clock\"\nversion = 1\ninputs = {{ clock = \"A\" }}\n{more}"
    );
    open_with(path, &sidecar)
}

/// Each wash of lost input: its x, y, width and height, in device px.
fn washes(out: &str) -> Vec<(f64, f64, f64, f64)> {
    let doc = roxmltree::Document::parse(out).unwrap();
    (doc.descendants())
        .filter(|n| {
            n.attribute("class") == Some("f-ink") && n.attribute("fill-opacity") == Some("0.12")
        })
        .map(|n| {
            (
                attr(n, "x"),
                attr(n, "y"),
                attr(n, "width"),
                attr(n, "height"),
            )
        })
        .collect()
}

#[test]
fn lost_input_a_citation_keeps_is_washed_across_its_decoders_row() {
    // middle-gap's A, a 10 µs clock from 400 µs, isn't known from 600 to 700 µs, and the clock
    // decoder declares that stretch lost. Decoded to the end, the decode keeps a stretch only
    // where it keeps items: alone, its row draws no wash, only A's does.
    let draw = |rec: &Arc<Recording>| {
        let ask = Ask::new(0..rec.length(), channels(rec, &["A", "B"]))
            .width(640.0)
            .decoders(registry());
        svg(rec, &ask)
    };
    let alone = draw(&clock_over_the_gap(""));
    assert_eq!(washes(&alone).len(), 1, "{:?}", washes(&alone));
    // An alias anchored in the gap keeps it, as a citation keeps its anchor's items.
    let cited = clock_over_the_gap(
        "\n[[annotation]]\nid = \"gap\"\nref = \"clock/session/650000\"\nlabel = \"In the gap\"\n",
    );
    let out = draw(&cited);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let (left, right) = plot_edges(&doc);
    let w = right - left;
    // A's row's wash and the decoder's, each from 0.6 to 0.7 of the plot: right under A's, from 76
    // px, 32 px tall, at 2 device px a px. Written to a thousandth of a device px.
    let near = |(a, b, c, d): (f64, f64, f64, f64), (e, f, g, h): (f64, f64, f64, f64)| {
        [a - e, b - f, c - g, d - h].iter().all(|x| x.abs() < 1e-3)
    };
    let want = (left + 0.6 * w, 152.0, 0.1 * w, 64.0);
    let all = washes(&out);
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(all.iter().any(|&t| near(t, want)), "{all:?}, want {want:?}");
}

/// A table its registry can't bind draws no row, and the rest of the render is as it is without
/// the table; the decode names it, for the caller to say.
#[test]
fn a_table_its_registry_cant_bind_is_left_out_of_the_render() {
    let rec = clock_over_the_gap("");
    let none = escapement_tickwave_decode::recipe::Registry {
        decoders: vec![],
        presets: vec![],
    };
    let decode = Decode::bind(&rec, &none, None, None).unwrap().unwrap();
    let why: Vec<&str> = decode.left_out().collect();
    assert_eq!(why.len(), 1);
    assert!(
        why[0].contains("does not bind") && why[0].contains("clock"),
        "{why:?}"
    );
    let ask = Ask::new(0..rec.length(), channels(&rec, &["A"]));
    let svg = |ask: &Ask| {
        render(&rec, ask, &NEVER, &|_, _, _| {})
            .unwrap()
            .svg()
            .unwrap()
    };
    assert_eq!(svg(&ask.clone().decoders(none)), svg(&ask));
}

#[test]
fn a_cancel_stops_the_decode() {
    // No channel drawn, so nothing but the decode reads the recording.
    let rec = clock_over_the_gap("");
    let ask = Ask::new(0..rec.length(), vec![]).decoders(registry());
    assert!(render(&rec, &ask, &NEVER, &|_, _, _| {}).is_ok());
    match render(&rec, &ask, &AtomicBool::new(true), &|_, _, _| {}) {
        Err(Error::View(escapement_tickwave_view::Error::Cancelled)) => {}
        other => panic!("{:?}", other.map(|_| ())),
    }
}

/// A render draws from a decode bound over the recording it is given, and refuses one bound over
/// another, though it is of the same file.
#[test]
fn a_render_refuses_a_decode_bound_over_another_recording() {
    let text = std::fs::read_to_string(root().join(SWD_DECODED)).unwrap();
    let (rec, other) = (open_with(SWD, &text), open_with(SWD, &text));
    let ask = Ask::new(0..rec.length(), channels(&rec, &["SWCLK", "SWDIO"]));
    let bound = |over: &Arc<Recording>| Decode::bind(over, &registry(), None, None).unwrap();
    assert!(render_with(&rec, &ask, bound(&rec), &NEVER, &|_, _, _| {}).is_ok());
    match render_with(&rec, &ask, bound(&other), &NEVER, &|_, _, _| {}) {
        Err(Error::Decode(why)) => assert!(why.contains("another recording"), "{why}"),
        other => panic!("{:?}", other.map(|_| ())),
    }
}

/// A recording of one analog channel, A, in V at 1 MHz: `values` a sample every `period` ticks
/// from tick 0, stored as f32 so a sample can be NaN.
fn analog_f32(values: &[f32], period: u64) -> Arc<Recording> {
    use escapement_tickwave_view::format::header::{
        AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_view::format::model::Ratio;
    use escapement_tickwave_view::format::writer::{Finish, WriteOptions, Writer};
    let timebase = Ratio::integer(1_000_000).unwrap();
    let kind = DeclaredKind::analog(
        "V".into(),
        Ratio::integer(period).unwrap(),
        AnalogCoding::F32,
    );
    let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
    let channels = vec![DeclaredChannel::new("A".into(), kind)];
    let mut w = Writer::new(
        Declaration::new(timebase, channels, vec![source]),
        WriteOptions::default(),
    )
    .unwrap();
    w.run(0, 0, 0).unwrap();
    for &v in values {
        w.sample(0, v).unwrap();
    }
    let length = (values.len() as u64 * period) as i64;
    let mut file = w.take_output();
    file.extend((w.finish(length, &[], Finish::default()).unwrap()).tail);
    Arc::new(Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap())
}

#[test]
fn an_analog_line_leaves_a_gap_at_a_nan_sample_and_a_sample_between_two_draws_alone() {
    // 300 samples a tick apart, closer than dots stand: NaN at 100, at 150 to 152, and at 199 and
    // 201, so 200 stands alone.
    let values: Vec<f32> = (0..300)
        .map(|k| match k {
            100 | 150..=152 | 199 | 201 => f32::NAN,
            _ => (k % 7) as f32,
        })
        .collect();
    let rec = analog_f32(&values, 1);
    let out = svg(&rec, &Ask::new(0..300, vec![0]).width(400.0));
    let doc = roxmltree::Document::parse(&out).unwrap();
    let line = (doc.descendants())
        .find(|n| n.has_tag_name("path") && n.attribute("class") == Some("s-trace"))
        .expect("the trace");
    let lines: Vec<usize> = runs(line.attribute("d").unwrap())
        .iter()
        .map(Vec::len)
        .collect();
    // The samples before 100, from 101 to 149, from 153 to 198, and from 202.
    assert_eq!(lines, [100, 49, 46, 98]);
    // 200 a dot, of the trace's fill.
    let dots = (doc.descendants())
        .filter(|n| n.has_tag_name("path") && n.attribute("class") == Some("f-trace"))
        .map(|n| n.attribute("d").unwrap().matches('M').count())
        .sum::<usize>();
    assert_eq!(dots, 1);
}

#[test]
fn fitted_values_take_what_the_line_draws_over_the_window() {
    // k volts at tick 10 k. Over 95 µs to 125 µs the line runs from 9.5 V, where it crosses 95,
    // to 12.5 V, where it crosses 125: the row's values, over 120 device px up from 184. The
    // samples drawn, 90 to 130, one either side, sit 40 px a volt apart from 9.5 V's 184.
    let values: Vec<f32> = (0..20).map(|k| k as f32).collect();
    let rec = analog_f32(&values, 10);
    let out = svg(
        &rec,
        &Ask::new(95..125, vec![0]).width(400.0).values(Values::Fit),
    );
    let doc = roxmltree::Document::parse(&out).unwrap();
    assert_eq!(drawn_ys(&doc, "s-trace"), [204.0, 164.0, 124.0, 84.0, 44.0]);
}

/// Each row's name with what stands beside it, from the top, as a figure of `rec` that `ask` makes
/// writes them: those left of the plot but for an analog row's marks.
fn rows(rec: &Arc<Recording>, ask: &Ask) -> Vec<String> {
    let out = svg(rec, ask);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let left = plot_edges(&doc).0;
    let mut rows: Vec<(f64, String)> = vec![];
    for n in (doc.descendants()).filter(|n| n.has_tag_name("text") && attr(*n, "x") < left) {
        let (y, words) = (attr(n, "y"), n.text().unwrap());
        match rows.iter_mut().find(|(at, _)| *at == y) {
            Some((_, row)) => row.extend([" ", words]),
            None => rows.push((y, words.to_owned())),
        }
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, row)| row).collect()
}

/// A decoder has one row, at the place of its first wire and under its wires, which stand in its
/// ports' order; those stacked on it follow, each saying what it reads. A wire not asked for is beside
/// its decoder's name where none of them is, and every row shows where the ask unfolds it.
#[test]
fn decoders_have_their_rows_among_the_channels() {
    let text = std::fs::read_to_string(root().join(JTAG_DECODED)).unwrap();
    let rec = open_with("testdata/decoders/jtag-dap.tickwave", &text);
    let ask =
        |names: &[&str]| Ask::new(0..rec.length(), channels(&rec, names)).decoders(registry());
    let stacked = [
        "JTAG",
        "JTAG-DP on JTAG",
        "ADIv5 on JTAG-DP",
        "MEM-AP on ADIv5",
    ];
    let all = ask(&["TDO", "TDI", "TMS", "TCK"]);
    let wires = ["TCK", "TMS", "TDI", "TDO"];
    assert_eq!(rows(&rec, &all), [&wires[..], &stacked].concat());
    assert_eq!(
        rows(&rec, &ask(&["TMS"])),
        [&["TMS"][..], &stacked].concat()
    );
    let none = [&["JTAG TCK TMS TDI TDO"][..], &stacked[1..]].concat();
    assert_eq!(rows(&rec, &ask(&[])), none);
    // Nothing went wrong here, so the DP's row of errors is left out, and JTAG has something in each.
    // A window has it all the same.
    let open = |id: &str| ask(&["TCK"]).unfold(Unfold::Only(vec![id.into()]));
    assert_eq!(rows(&rec, &open("dp")), [&["TCK"][..], &stacked].concat());
    let unfolded = ["TCK", "JTAG", "states", "TAPs", "bits"];
    assert_eq!(
        rows(&rec, &open("jtag")),
        [&unfolded[..], &stacked[1..]].concat()
    );
    let window = rows(&rec, &open("dp").as_window());
    assert_eq!(window[2..4], ["JTAG-DP on JTAG", "errors"]);

    // A channel no decoder reads keeps its place before or after the decoder's.
    let rec = clock_over_the_gap("");
    let ask =
        |names: &[&str]| Ask::new(0..rec.length(), channels(&rec, names)).decoders(registry());
    assert_eq!(rows(&rec, &ask(&["A", "B"])), ["A", "Clock", "B"]);
    assert_eq!(rows(&rec, &ask(&["B", "A"])), ["B", "A", "Clock"]);
}

/// The figure of a decoded item has the row it is in, its bits and the wires it was read from, by its
/// citation or by an alias of it.
#[test]
fn a_decoded_items_figure_leaves_out_the_other_decoders_on_its_wires() {
    let text = std::fs::read_to_string(root().join(JTAG_DECODED)).unwrap();
    let alias = "\n[[annotation]]\nid = \"scan\"\nref = \"jtag/dr-scan/75500\"\n";
    let rec = open_with("testdata/decoders/jtag-dap.tickwave", &(text + alias));
    for id in ["jtag/dr-scan/75500", "scan"] {
        let ask = Ask::new(
            60_000..160_000,
            channels(&rec, &["TCK", "TMS", "TDI", "TDO"]),
        )
        .decoders(registry())
        .annotation(id, 75_000, Some(108_500));
        let shown = rows(&rec, &ask);
        assert_eq!(shown, ["TCK", "TMS", "TDI", "TDO", "JTAG", "bits"], "{id}");
    }
}

/// Each rect of what went wrong, in the fault's colour: its x and its size, in CSS px.
fn faults(out: &str) -> Vec<(f64, f64, f64)> {
    let doc = roxmltree::Document::parse(out).unwrap();
    (doc.descendants())
        .filter(|n| n.attribute("class") == Some("f-fault-fill"))
        .map(|n| {
            let css = |a: &str| attr(n, a) / 2.0;
            (css("x"), css("width"), css("height"))
        })
        .collect()
}

/// One transfer of the SWD fixture is answered with a FAULT. Its box has a foot in the fault's colour
/// and its words are in the fault's ink; where the transfers are only counted, the row's foot is marked
/// where it starts. An error the recording says its reader expects is neither.
#[test]
fn what_went_wrong_is_marked_and_what_is_expected_isnt() {
    let text = std::fs::read_to_string(root().join(SWD_DECODED)).unwrap();
    let drawn = |sidecar: &str, window: Range<i64>, width: f64| {
        let rec = open_with(SWD, sidecar);
        let ask = Ask::new(window, channels(&rec, &["SWCLK", "SWDIO"])).width(width);
        svg(&rec, &ask.decoders(registry()))
    };
    let near = 225_000..245_000;
    let out = drawn(&text, near.clone(), 640.0);
    let [(_, width, height)] = faults(&out)[..] else {
        panic!("{:?}", faults(&out));
    };
    assert!(width > 100.0 && height == 3.0, "{width} by {height}");
    let doc = roxmltree::Document::parse(&out).unwrap();
    let says: Vec<String> = texts(&doc, "f-fault-ink t400")
        .into_iter()
        .map(|t| t.0)
        .collect();
    assert_eq!(says, ["Write AP 0x04: FAULT: FAULT to a write AP 0x04"]);
    let crowded = faults(&drawn(&text, 0..1_040_010, 200.0));
    assert_eq!(crowded.len(), 1, "{crowded:?}");
    assert_eq!((crowded[0].1, crowded[0].2), (3.0, 3.0));

    let view = "\n[view]\nexpected = [\"FAULT to a write AP 0x04\"]\n";
    let expected = text.replacen("annotations/1.1", "annotations/1.4", 1) + view;
    assert_eq!(faults(&drawn(&expected, near, 640.0)), []);
    assert_eq!(faults(&drawn(&expected, 0..1_040_010, 200.0)), []);
}

/// A stretch of text has nothing upright over its box: the box's own top and bottom edges are in the
/// attention ink over the bytes in doubt, and the byte with a framing error has its foot there.
#[test]
fn a_stretch_of_text_is_marked_over_its_bytes_and_not_across_its_words() {
    let both = std::fs::read_to_string(root().join(UART_DECODED)).unwrap();
    let (tx, _) = both.split_once("\n[[decode]]\nid = \"rx\"").unwrap();
    let rec = open_with(UART, tx);
    // TX up to its first long idle: every byte in doubt, and the seventh's stop bit wrong, after which the
    // line idles for two bits.
    let ask = Ask::new(0..1_500_000, channels(&rec, &["TX"])).width(320.0);
    let out = svg(&rec, &ask.decoders(registry()));
    let doc = roxmltree::Document::parse(&out).unwrap();
    let of = |class: &str| -> Vec<[f64; 4]> {
        let rects = (doc.descendants()).filter(|n| n.has_tag_name("rect"));
        let rects = rects.filter(|n| n.attribute("class") == Some(class));
        let at = |n| ["x", "y", "width", "height"].map(|a| attr(n, a) / 2.0);
        rects.map(at).collect()
    };
    let boxes = of("s-ink-2");
    let [[x, y, _, height]] = boxes[..] else {
        panic!("{boxes:?}");
    };
    let (left, right) = plot_edges(&doc);
    let at = |tick: f64| (left + (right - left) * tick / 1.5e6) / 2.0;
    assert!((x - at(30_383.0) - 0.5).abs() < 0.02);
    let mut marked = vec![];
    for (from, to) in [(30_383.0, 638_021.0), (655_383.0, 1_349_827.0)] {
        let edge = |y| [at(from), y, at(to) - at(from), 1.0];
        marked.extend([y - 0.5, y + height - 0.5].map(edge));
    }
    let edges = of("f-attention-ink");
    assert_eq!(edges.len(), marked.len(), "{edges:?}");
    for (edge, marked) in edges.iter().flatten().zip(marked.iter().flatten()) {
        assert!((edge - marked).abs() < 0.02, "{edges:?}, {marked:?}");
    }
    assert_eq!(of("s-attention-ink"), [] as [[f64; 4]; 0]);
    let [(x, width, height)] = faults(&out)[..] else {
        panic!("{:?}", faults(&out));
    };
    let foot = [x - at(551_216.0), width - (at(638_021.0) - at(551_216.0))];
    assert!(
        foot.iter().all(|by| by.abs() < 0.02) && height == 3.0,
        "{foot:?}, {height}"
    );
}

/// A decoder that the recording's stored view hides has no row, its wires stand as any channels do, and
/// one that reads it stands on them in its place; but a figure of one of its items has it, and so has one
/// told to hide none.
#[test]
fn a_hidden_decoder_has_no_row_but_in_a_figure_of_its_item() {
    let text = std::fs::read_to_string(root().join(SWD_DECODED)).unwrap();
    let view = "\n[view]\nhidden_decoders = [\"swd\"]\n";
    let hiding = text.replacen("annotations/1.1", "annotations/1.4", 1) + view;
    let rows = |sidecar: &str, cites: Option<&str>, hides: Option<Vec<String>>| {
        let rec = Arc::new(open_with(SWD, sidecar));
        let ask = Ask::new(60_000..125_000, channels(&rec, &["SWCLK", "SWDIO"])).width(640.0);
        let ask = match cites {
            Some(id) => ask.annotation(id, 75_000, Some(108_500)),
            None => ask,
        };
        let mut decode = Decode::bind(&rec, &registry(), None, cites)
            .unwrap()
            .unwrap();
        if let Some(ids) = hides {
            decode.hide(ids);
        }
        let never = AtomicBool::new(false);
        let scene = render_with(&rec, &ask, Some(decode), &never, &|_, _, _| {}).unwrap();
        let out = scene.svg().unwrap();
        let doc = roxmltree::Document::parse(&out).unwrap();
        let names = texts(&doc, "f-ink t600").into_iter();
        // Two of its px to a CSS px.
        names.map(|t| (t.0, t.1 / 2.0)).collect::<Vec<_>>()
    };
    let named = |rows: &[(&str, f64)]| -> Vec<(String, f64)> {
        rows.iter().map(|&(name, x)| (name.into(), x)).collect()
    };
    // One alone starts further left than a tree, and each in a tree further right than what it's on.
    let wires = named(&[("SWCLK", 6.0), ("SWDIO", 6.0)]);
    let all = named(&[("SWCLK", 22.0), ("SWDIO", 22.0), ("SWD", 22.0)]);
    assert_eq!(rows(&text, None, None), all);
    assert_eq!(rows(&hiding, None, None), wires);
    assert_eq!(rows(&hiding, Some("swd/transfer/75000"), None), all);
    assert_eq!(rows(&hiding, None, Some(vec![])), all);
    assert_eq!(rows(&text, None, Some(vec!["swd".into()])), wires);

    let sessions = "\n[[decode]]\nid = \"sessions\"\ndecoder = \"swd-sessions\"\nversion = 1\n\
                    inputs = { transfers = { analysis = \"swd\" } }\n";
    let on = |x| [all.clone(), named(&[("SWD sessions", x)])].concat();
    assert_eq!(rows(&(text.clone() + sessions), None, None), on(31.0));
    let mut without = on(22.0);
    without.remove(2);
    assert_eq!(rows(&(hiding + sessions), None, None), without);
}

/// Two cursors: a line at each, a flag with its time over the axis, and the length between them. The
/// axis leaves out a label that a line would run through, and a cursor outside the window isn't drawn.
#[test]
fn cursors_say_their_times_and_how_long_it_is_between_them() {
    let rec = open(SWD);
    let ask = Ask::new(0..100_000, channels(&rec, &["SWCLK"])).width(640.0);
    let read = |ask: &Ask| {
        let out = svg(&rec, ask);
        let doc = roxmltree::Document::parse(&out).unwrap();
        let (left, right) = plot_edges(&doc);
        let lines: Vec<f64> = strokes(&doc, "s-ink")
            .iter()
            .flat_map(|(runs, _)| runs.iter().map(|r| r[0].0))
            .map(|x| ((x - left) / (right - left) * 1000.0).round() / 10.0)
            .collect();
        let says = |class: &str| -> Vec<String> {
            let texts = texts(&doc, class).into_iter();
            texts.map(|t| t.0.replace('\u{a0}', " ")).collect()
        };
        let axis = says("f-ink-2 t400");
        (lines, says("f-surface f500"), says("f-ink f500"), axis)
    };
    let (lines, flags, length, axis) = read(&ask.clone().cursors([Some(20_000), Some(65_000)]));
    assert_eq!(lines, [20.0, 65.1]);
    assert_eq!(flags, ["A 20.000 µs", "B 65.000 µs"]);
    assert_eq!(length, ["45.000 µs"]);
    assert!(
        axis.contains(&"30 µs".into()) && !axis.contains(&"20 µs".into()),
        "{axis:?}"
    );
    let (lines, flags, length, _) = read(&ask.clone().cursors([Some(20_000), Some(100_001)]));
    assert_eq!(
        (lines.len(), &flags[..], length.len()),
        (1, &["A 20.000 µs".to_owned()][..], 0)
    );
    // B before A.
    let (_, flags, length, _) = read(&ask.cursors([Some(65_000), Some(20_000)]));
    assert_eq!(
        (flags, length),
        (
            vec!["B 20.000 µs".into(), "A 65.000 µs".into()],
            vec!["45.000 µs".into()]
        )
    );
}

const DRIVEN: &str = r#"
[[role]]
name = "host"
label = "host drives"

[[role]]
name = "chip"
label = "chip drives"
weight = 1

[[role]]
name = "none"
label = "nobody"
dash = [2, 1]
"#;

/// A sidecar of `SWD` that says nothing yet.
fn quiet_sidecar() -> String {
    let id = recording(SWD).content_id().expect("a finished recording's");
    format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n")
}

/// An annotation that paints `channel` with `role` from tick to tick.
fn painted(role: &str, channel: &str, (start, end): (i64, i64)) -> String {
    format!(
        "\n[[annotation]]\nid = \"{role}-{start}\"\nlabel = \"\"\nstart = {start}\nend = {end}\n\
         channels = [\"{channel}\"]\npaint = \"{role}\"\n"
    )
}

/// A wire's line is in the look of who drives it, stretch by stretch, and under its name is a key of
/// those that drive it in the window. The row is tall enough for it. A wire that nothing drives has none.
#[test]
fn a_wire_is_drawn_by_who_drives_it() {
    let quiet = || open_with(SWD, &(quiet_sidecar() + DRIVEN));
    let ask =
        |rec: &Recording| Ask::new(0..100_000, channels(rec, &["SWCLK", "SWDIO"])).width(640.0);
    let sidecar = quiet_sidecar()
        + DRIVEN
        + &painted("chip", "SWDIO", (20_000, 40_000))
        + &painted("none", "SWDIO", (40_000, 60_000));
    let rec = open_with(SWD, &sidecar);
    let out = svg(&rec, &ask(&rec));
    let doc = roxmltree::Document::parse(&out).unwrap();
    let (left, right) = plot_edges(&doc);
    let widths = |class: &str| -> Vec<f64> {
        let of = doc
            .descendants()
            .filter(|n| n.attribute("class") == Some(class));
        of.map(|n| attr(n, "stroke-width")).collect()
    };
    // The wire's line, then the key's.
    assert_eq!(widths("s-driver1"), [5.0, 5.0], "a px heavier than a trace");
    assert!(
        widths("s-driver0").is_empty(),
        "the host drives nothing here"
    );
    let wire = &strokes(&doc, "s-driver1")[0].0;
    let across = |x: f64| (x - left) / (right - left) * 100_000.0;
    let (from, to) = (wire[0][0].0, wire.last().unwrap().last().unwrap().0);
    assert!(
        (across(from) - 20_000.0).abs() < 1_000.0,
        "{}",
        across(from)
    );
    assert!((across(to) - 40_000.0).abs() < 1_000.0, "{}", across(to));
    let dashed = strokes(&doc, "s-driver2");
    assert!(
        dashed
            .iter()
            .all(|(_, dash)| dash.as_deref() == Some("6 3")),
        "{dashed:?}"
    );
    // The dash starts where the stretch does, though the path reaches past it for its corners.
    let first = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("s-driver2"));
    let offset = attr(first.unwrap(), "stroke-dashoffset");
    let starts = dashed[0].0[0][0].0 - offset;
    assert!(
        (across(starts) - 40_000.0).abs() < 100.0,
        "{}",
        across(starts)
    );
    let names = |doc: &roxmltree::Document| -> Vec<(String, f64)> {
        let names = ["f-ink t600", "f-ink-2 t400"]
            .iter()
            .flat_map(|c| texts(doc, c));
        let mut names: Vec<_> = names
            .filter(|t| t.1 < plot_edges(doc).0)
            .map(|t| (t.0, t.2))
            .collect();
        names.sort_by(|a, b| a.1.total_cmp(&b.1));
        names
    };
    let said: Vec<String> = names(&doc).into_iter().map(|n| n.0).collect();
    assert_eq!(said, ["SWCLK", "SWDIO", "chip drives", "nobody"]);
    let rec = quiet();
    let plain = svg(&rec, &ask(&rec));
    assert!(!plain.contains("driver"), "nothing says who drives it");
    let plain = roxmltree::Document::parse(&plain).unwrap();
    assert_eq!(names(&plain).len(), 2);
    let tall = |doc: &roxmltree::Document| attr(doc.root_element(), "height");
    assert!(
        tall(&doc) > tall(&plain) + 25.0,
        "{} and {}",
        tall(&doc),
        tall(&plain)
    );
}

/// Roles whose lines look the same have nothing to tell apart, so no key says them: the SWD decoder's
/// own, say, where no sidecar gives them a look.
#[test]
fn drivers_that_draw_alike_have_no_key() {
    let rec = open_with(
        SWD,
        &std::fs::read_to_string(root().join(SWD_DECODED)).unwrap(),
    );
    let ask = Ask::new(20_000..70_000, channels(&rec, &["SWDIO"])).width(640.0);
    let out = svg(&rec, &ask.clone().decoders(registry()));
    assert!(out.contains("s-driver1"), "the target drives some of it");
    let doc = roxmltree::Document::parse(&out).unwrap();
    let said = texts(&doc, "f-ink-2 t400");
    assert!(
        said.iter()
            .all(|t| !["probe", "target", "neither"].contains(&&*t.0)),
        "{said:?}"
    );
    // In a series' colour the first role's line is, and the others' are in ink.
    let coloured = svg(&rec, &ask.decoders(registry()).series(Some("verge".into())));
    let doc = roxmltree::Document::parse(&coloured).unwrap();
    let said = texts(&doc, "f-ink-2 t400");
    assert!(said.iter().any(|t| t.0 == "target"), "{said:?}");
}

/// What a viewer's window has in place of a figure's own: its rows' heights, a trace's values, the names
/// typed for channels, and a folded decoder's wires away, the decoder's row saying them.
#[test]
fn a_viewers_rows_are_drawn_as_it_has_them() {
    let rec = open("web/fixtures/energy.tickwave");
    let c = channels(&rec, &["range", "I"]);
    let (en, i) = (c[0], c[1]);
    let own = Ask::new(0..rec.length(), c).width(640.0);
    let given = own
        .clone()
        .names([(i, "Supply".into())])
        .heights([(i, 120.0), (en, 40.0)]);
    let given = given.ranges([(i, (0.1, 0.2))]);
    let [own, given] = [own, given].map(|ask| svg(&rec, &ask));
    let [own, given] = [&own, &given].map(|svg| roxmltree::Document::parse(svg).unwrap());
    let names = |doc: &roxmltree::Document| texts(doc, "f-ink t600");
    let said: Vec<String> = names(&given).into_iter().map(|t| t.0).collect();
    assert_eq!(said, ["range", "Supply"]);
    // A name is in the middle of its row: 28 and 72 px tall, then 40 and 120.
    let apart = |doc: &roxmltree::Document| (names(doc)[1].2 - names(doc)[0].2) / 2.0;
    assert_eq!((apart(&own), apart(&given)), (50.0, 80.0));
    assert_ne!(marks(&own), marks(&given));
    let labels: Vec<String> = marks(&given).into_iter().map(|m| m.0).collect();
    assert!(labels.iter().any(|l| l.starts_with("200")), "{labels:?}");
    // Too low for a trace: its own height.
    let low = Ask::new(0..rec.length(), vec![en, i])
        .width(640.0)
        .heights([(i, 3.0)]);
    let low = svg(&rec, &low);
    assert_eq!(apart(&roxmltree::Document::parse(&low).unwrap()), 50.0);

    let rec = open_with(
        SWD,
        &std::fs::read_to_string(root().join(SWD_DECODED)).unwrap(),
    );
    let ask = Ask::new(20_000..70_000, channels(&rec, &["SWCLK", "SWDIO"])).width(640.0);
    let out = svg(&rec, &ask.decoders(registry()).as_window());
    let doc = roxmltree::Document::parse(&out).unwrap();
    let said: Vec<String> = names(&doc).into_iter().map(|t| t.0).collect();
    assert_eq!(said, ["SWD"]);
    assert!(
        texts(&doc, "f-ink-2 t400")
            .iter()
            .any(|t| t.0 == "SWCLK SWDIO")
    );
}

/// Each spike that the relay puts on the line stands out in the row of pulse lengths, with the two
/// pulses it makes of the bit it falls in, and says how long it is.
#[test]
fn a_pulse_unlike_the_rest_stands_out_and_says_how_long_it_is() {
    let rec = open("testdata/look/relay.tickwave");
    let log = channels(&rec, &["LOG"]);
    let ask = Ask::new(0..rec.length(), log.clone())
        .width(720.0)
        .lengths(log);
    let out = svg(&rec, &ask);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let paths = |class: &str| -> Vec<String> {
        let of =
            |n: &roxmltree::Node| n.has_tag_name("path") && n.attribute("class") == Some(class);
        let of = doc.descendants().filter(of);
        of.map(|n| n.attribute("d").unwrap().to_owned()).collect()
    };
    let [odd] = &paths("f-attention-fill")[..] else {
        panic!("{:?}", paths("f-attention-fill"));
    };
    // Each circle begins at its right.
    let at: Vec<(f64, f64)> = (odd.split('M').skip(1))
        .map(|circle| {
            let (x, y) = circle.split_once('a').unwrap().0.split_once(' ').unwrap();
            (x.parse::<f64>().unwrap() - 7.0, y.parse().unwrap())
        })
        .collect();
    let lowest = at.iter().map(|p| p.1).fold(0.0, f64::max);
    let spikes: Vec<f64> = at.iter().filter(|p| p.1 == lowest).map(|p| p.0).collect();
    assert_eq!((spikes.len(), at.len()), (8, 24));
    let (left, right) = plot_edges(&doc);
    let first = left + (right - left) * 10_715_161.0 / rec.length() as f64;
    assert!((spikes[0] - first).abs() <= 3.0, "{} at {first}", spikes[0]);
    let says = texts(&doc, "f-ink f500");
    let says: Vec<_> = (says.iter())
        .map(|(says, x, _)| (says.replace('\u{a0}', " "), *x))
        .collect();
    // Where the plot ends there's no room at the last one's right.
    let expected: Vec<_> = (spikes[..7].iter())
        .map(|x| ("300 ns".to_owned(), x + 15.0))
        .collect();
    assert_eq!(says.len(), 7, "{says:?}");
    for ((words, x), (is, near)) in says.iter().zip(&expected) {
        assert!(
            words == is && (x - near).abs() <= 3.0,
            "{words} at {x}, not {near}"
        );
    }
    assert!(
        !paths("f-trace").is_empty() && !paths("f-ink-2").is_empty(),
        "high and low"
    );
}
