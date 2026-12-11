//! `render` on the synthetic fixtures, written as SVG: each held to its expected file in
//! `tests/expected/`, and read back to check what a reader would see: the lanes' order, an edge's
//! place, the axis marks and the colours' fallbacks.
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

/// The plot's left and right, in device px: the axis's hairline runs between them.
fn plot_edges(doc: &roxmltree::Document) -> (f64, f64) {
    let hair = (doc.descendants())
        .find(|n| n.attribute("class") == Some("s-hair"))
        .expect("the axis's hairline");
    let d = hair.attribute("d").unwrap();
    let nums: Vec<f64> = d
        .split(['M', 'L', ' '])
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap())
        .collect();
    (nums[0], nums[2])
}

/// A path's points, run by run.
fn runs(d: &str) -> Vec<Vec<(f64, f64)>> {
    let mut out: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut i = 0;
    let b = d.as_bytes();
    while i < b.len() {
        let op = b[i] as char;
        i += 1;
        let end = (i..b.len())
            .find(|&k| b[k] == b'M' || b[k] == b'L')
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
        let labels: Vec<f64> = (doc.descendants())
            .filter(|n| n.has_tag_name("text") && n.attribute("class") == Some("f-ink-2 t400"))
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
