//! `render` on the synthetic fixtures, written as SVG: each held to its expected file in
//! `tests/expected/`, and read back to check what a reader would see: the lanes' order, an edge's
//! place, the axis marks, the colours' fallbacks, and an analog row's bands, marks and washes.
//!
//! `TICKWAVE_EXPECTED=write` writes the expected files again. They hold each SVG with its fonts'
//! data left out (`without_fonts`): a subset's bytes are skera's, and a test of their own holds
//! them.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_render::{Ask, render};
use escapement_tickwave_view::{Cache, Oversample, Recording};

static NEVER: AtomicBool = AtomicBool::new(false);

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn open(path: &str) -> Recording {
    let bytes = std::fs::read(root().join(path)).unwrap();
    Recording::open(Arc::new(bytes), Cache::new(64 << 20)).unwrap()
}

fn channels(rec: &Recording, names: &[&str]) -> Vec<usize> {
    names.iter().map(|n| rec.channel(n).unwrap()).collect()
}

fn svg(rec: &Recording, ask: &Ask) -> String {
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

/// Each case: its file, channels, window (None for the whole recording), width and oversampling.
struct Case {
    name: &'static str,
    file: &'static str,
    channels: &'static [&'static str],
    window: Option<Range<i64>>,
    width: f64,
    oversample: Oversample,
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
        },
        // A short window: lone edges where they sit.
        Case {
            name: "jtag-dap-short",
            file: "testdata/decoders/jtag-dap.tickwave",
            channels: &["TCK", "TMS", "TDI", "TDO"],
            window: Some(100_000..120_000),
            width: 480.0,
            oversample: Oversample::default(),
        },
        // Crowded columns: runs shaded.
        Case {
            name: "identify-swd",
            file: "web/fixtures/identify-swd.tickwave",
            channels: &["SWCLK", "SWDIO"],
            window: None,
            width: 960.0,
            oversample: Oversample::default(),
        },
        // Twenty million edges an hour: read from an overview level.
        Case {
            name: "burst-overview",
            file: "web/fixtures/burst.tickwave",
            channels: &["D", "Q"],
            window: None,
            width: 480.0,
            oversample: by(4),
        },
        // A gap in the middle, washed.
        Case {
            name: "middle-gap",
            file: "web/fixtures/middle-gap.tickwave",
            channels: &["A", "B"],
            window: None,
            width: 480.0,
            oversample: Oversample::default(),
        },
        // Analog rows over a lane: the columns' bands, lost samples washed, a pause a break.
        Case {
            name: "energy",
            file: "web/fixtures/energy.tickwave",
            channels: &["I", "P", "DIO0"],
            window: None,
            width: 480.0,
            oversample: Oversample::default(),
        },
        // A line through the samples, a dot on each.
        Case {
            name: "energy-samples",
            file: "web/fixtures/energy.tickwave",
            channels: &["V", "I"],
            window: Some(0..30_000),
            width: 640.0,
            oversample: Oversample::default(),
        },
    ]
}

fn case_svg(c: &Case) -> (Recording, Ask, String) {
    let rec = open(c.file);
    let window = c.window.clone().unwrap_or(0..rec.length());
    let ask = Ask::new(window, channels(&rec, c.channels))
        .width(c.width)
        .oversample(c.oversample);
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

#[test]
fn the_lanes_come_in_the_order_asked() {
    let rec = open("testdata/decoders/jtag-dap.tickwave");
    for order in [["TCK", "TMS", "TDI", "TDO"], ["TDO", "TCK", "TDI", "TMS"]] {
        let ask = Ask::new(0..rec.length(), channels(&rec, &order)).width(480.0);
        let out = svg(&rec, &ask);
        let doc = roxmltree::Document::parse(&out).unwrap();
        let names: Vec<(String, f64)> = (doc.descendants())
            .filter(|n| n.has_tag_name("text") && n.attribute("class") == Some("f-ink-2 t500"))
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
        // The axis's labels are under its hairline; an analog row's marks, in the same face, above.
        let axis = axis_y(&doc);
        let labels: Vec<f64> = (doc.descendants())
            .filter(|n| n.has_tag_name("text") && n.attribute("class") == Some("f-ink-2 t400"))
            .filter(|n| attr(*n, "y") > axis)
            .map(|n| seconds(n.text().unwrap()))
            .collect();
        let ticks = (doc.descendants())
            .find(|n| n.attribute("class") == Some("s-ink-2"))
            .map(|n| runs(n.attribute("d").unwrap()))
            .unwrap_or_default();
        assert!(labels.len() >= 2, "{}: {labels:?}", c.name);
        assert_eq!(ticks.len(), labels.len(), "{}", c.name);
        let step = labels[1] - labels[0];
        for (k, (&secs, tick)) in labels.iter().zip(&ticks).enumerate() {
            assert!(
                ((secs - labels[0]) - step * k as f64).abs() < step * 1e-9,
                "{}: {labels:?}",
                c.name
            );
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
    let trace = |ink: &str| format!(".s-trace{{stroke:var(--series-verge,var(--ink,{ink}))}}");
    assert!(light.contains(&trace(&day["ink"])), "{light}");
    assert!(dark.contains(&trace(&night["ink"])), "{dark}");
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
fn the_svg_embeds_a_subset_of_each_face_it_uses() {
    let c = &cases()[0];
    let (_, _, out) = case_svg(c);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let style = (doc.descendants())
        .find(|n| n.has_tag_name("style"))
        .and_then(|n| n.text())
        .unwrap();
    for family in ["tickwave-text-400", "tickwave-text-500"] {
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
fn a_name_wider_than_its_room_is_squeezed_into_it_or_cut() {
    use escapement_tickwave_bench::{digital_declaration, digital_file};
    // The names column takes at most 30 % of the width: 60 px of 200, 50 of them for the name.
    let names = ["Clock", "A rather long channel name", "Twelve chars"];
    let d = digital_declaration(&names, 1_000_000_000, "test", 6);
    let lines: Vec<Vec<i64>> = (0..3)
        .map(|k| (1..50).map(|t| t * 100 + k).collect())
        .collect();
    let file = digital_file(d, &lines, 10_000);
    let rec = Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap();
    let ask = Ask::new(0..10_000, vec![0, 1, 2]).width(200.0);
    let out = svg(&rec, &ask);
    let doc = roxmltree::Document::parse(&out).unwrap();
    let shown: Vec<(String, Option<String>)> = (doc.descendants())
        .filter(|n| n.has_tag_name("text") && n.attribute("class") == Some("f-ink-2 t500"))
        .map(|n| {
            (
                n.text().unwrap().to_owned(),
                n.attribute("textLength").map(str::to_owned),
            )
        })
        .collect();
    assert_eq!(shown.len(), 3, "{shown:?}");
    // Fits whole.
    assert_eq!(shown[0], ("Clock".to_owned(), None));
    // Cut to fit 50 px at its least squeeze, then squeezed into the room.
    assert!(
        shown[1].0.ends_with('…') && shown[1].0.len() < names[1].len(),
        "{shown:?}"
    );
    // Wider than the room, but within its squeeze: whole, squeezed into 50 px, 100 device px.
    assert_eq!(shown[2].0, "Twelve chars");
    assert_eq!(shown[2].1.as_deref(), Some("100"));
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

/// A recording of one analog channel, A, in V, a sample a tick at 1 MHz from tick 0, a code a mV:
/// `codes`.
fn analog_file(codes: &[u64]) -> Vec<u8> {
    use escapement_tickwave_view::format::header::{
        AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Exact, IntCoding, SourceFormat,
        SourceHeader,
    };
    use escapement_tickwave_view::format::model::Ratio;
    use escapement_tickwave_view::format::writer::{Finish, WriteOptions, Writer};
    let timebase = Ratio::integer(1_000_000).unwrap();
    let coding = AnalogCoding::Int(IntCoding::new(16, false).with_scale(Exact::new(1, 1000)));
    let a = DeclaredKind::analog("V".into(), Ratio::integer(1).unwrap(), coding);
    let d = Declaration::new(
        timebase,
        vec![DeclaredChannel::new("A".into(), a)],
        vec![SourceHeader::new(
            SourceFormat::Other("test".into()),
            timebase,
        )],
    );
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    w.run(0, 0, 0).unwrap();
    for &code in codes {
        w.sample(0, code).unwrap();
    }
    let mut out = w.take_output();
    let length = codes.len() as i64;
    out.extend(w.finish(length, &[], Finish::default()).unwrap().tail);
    out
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
    let rec = Recording::open(Arc::new(analog_file(&codes)), Cache::new(64 << 20)).unwrap();
    let out = svg(&rec, &Ask::new(0..3000, vec![0]).width(200.0));
    let doc = roxmltree::Document::parse(&out).unwrap();
    // The whole range is 1 V to 2 V, in steps of a quarter of its spread. The row is 72 px from 6
    // px down, its range 6 px inside it either end: 2 V at 12 px, 1.5 V at 42, 1 V at 72; at 2
    // device px each, a line 3 device px wide.
    let ys = band_ys(&doc);
    for want in [22.5, 25.5, 82.5, 85.5, 142.5, 145.5] {
        assert!(ys.contains(&want), "{want} not among {ys:?}");
    }
    assert_eq!((ys[0], ys[ys.len() - 1]), (22.5, 145.5), "{ys:?}");
}

/// Each analog mark's label and its y, in device px, in the order drawn.
fn marks(doc: &roxmltree::Document) -> Vec<(String, f64)> {
    let axis = axis_y(doc);
    (doc.descendants())
        .filter(|n| n.has_tag_name("text") && n.attribute("class") == Some("f-ink-2 t400"))
        .filter(|n| attr(*n, "y") < axis)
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
    // The top label under its rule, the bottom one over it. V's row starts at 6 px, 72 tall, and
    // its range's edges sit 6 px inside it: its top at 12 px, the label 7 px under that, and its
    // bottom at 72 px, the label 2 px over that; at 2 device px a px.
    let (_, top) = &marks(&doc)[0];
    let (_, bottom) = &marks(&doc)[1];
    assert_eq!((*top, *bottom), (38.0, 148.0));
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
