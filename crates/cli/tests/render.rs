//! `tickwave render` as a script runs it, on the synthetic SWD fixture: the window each way of
//! asking gives, the channels drawn, the PNG and the formats refused, and how finely a channel is
//! read; and on the synthetic rails, the overlays their sidecar declares, bundled or given, drawn
//! or not, and the values fitted. Each image is held to the render crate's own for the window the
//! test works out by hand.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_render::{Ask, Background, Colours, Values, render};
use escapement_tickwave_view::{Cache, Oversample, Recording};

mod common;

use common::tickwave;

const FIXTURE: &str = "testdata/decoders/swd-wait-runs.tickwave";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The recording at `path`, from the repository's root, in a folder of its own: with no sidecar
/// beside it, which `render` would take.
fn alone(path: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("render-{}", NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&folder).unwrap();
    let from = root().join(path);
    let to = folder.join(from.file_name().unwrap());
    std::fs::copy(from, &to).unwrap();
    to
}

fn recording(path: &Path) -> Recording {
    Recording::open(Arc::new(std::fs::read(path).unwrap()), Cache::new(64 << 20)).unwrap()
}

fn open(path: &Path) -> Arc<Recording> {
    Arc::new(recording(path))
}

/// The render crate's SVG of `ask` over `rec`, as the CLI asks it: with the decoders it carries.
fn drawn(rec: &Arc<Recording>, ask: &Ask) -> String {
    let ask = ask.clone().decoders(registry());
    render(rec, &ask, &AtomicBool::new(false), &|_, _, _| {})
        .unwrap()
        .svg()
        .unwrap()
}

/// The render crate's SVG of `channels` over `window`, as the CLI's defaults ask it.
fn expected(
    path: &Path,
    window: std::ops::Range<i64>,
    channels: &[&str],
    over: Oversample,
) -> String {
    expected_of(&open(path), window, channels, over)
}

/// `expected`, of `rec` as opened.
fn expected_of(
    rec: &Arc<Recording>,
    window: std::ops::Range<i64>,
    channels: &[&str],
    over: Oversample,
) -> String {
    let channels = channels.iter().map(|n| rec.channel(n).unwrap()).collect();
    drawn(rec, &Ask::new(window, channels).oversample(over))
}

/// `expected_of`, as the figure of the annotation `id` from `span.0` to `span.1`.
fn figure_of(
    rec: &Arc<Recording>,
    window: std::ops::Range<i64>,
    channels: &[&str],
    id: &str,
    span: (i64, i64),
) -> String {
    let channels = channels.iter().map(|n| rec.channel(n).unwrap()).collect();
    let ask = Ask::new(window, channels).annotation(id, span.0, Some(span.1));
    drawn(rec, &ask)
}

/// Fails where two SVGs differ, naming the first line that does.
fn same(got: String, want: &str) {
    if got != want {
        let at = (got.lines().zip(want.lines()))
            .position(|(a, b)| a != b)
            .unwrap_or(got.lines().count().min(want.lines().count()));
        let line = |s: &str| {
            s.lines()
                .nth(at)
                .unwrap_or("(none)")
                .chars()
                .take(200)
                .collect::<String>()
        };
        panic!(
            "line {}: got {:?}, want {:?}",
            at + 1,
            line(&got),
            line(want)
        );
    }
}

/// The fixture's SWCLK and SWDIO, written again at `path` with a third channel, EXTRA, an edge
/// every 100,000 ticks, which no SWD item names.
fn with_extra(path: &Path) {
    let src = open(&alone(FIXTURE));
    let len = src.length();
    let never = AtomicBool::new(false);
    let mut edges: Vec<(i64, usize)> = (1..10).map(|k| (k * 100_000, 2)).collect();
    for c in 0..2 {
        let (_, ticks) = src.edges(c, 0, len, &never).unwrap();
        edges.extend(ticks.into_iter().map(|t| (t, c)));
    }
    edges.sort();
    let channel = |name: &str| {
        DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
            .with_source_name(name.to_lowercase())
    };
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let d = Declaration::new(
        timebase,
        vec![channel("SWCLK"), channel("SWDIO"), channel("EXTRA")],
        vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
    )
    .with_overview_shift(6);
    let mut w = Writer::new(d, WriteOptions::default().with_block_bytes(256)).unwrap();
    let mut bytes = w.take_output();
    for (t, c) in edges {
        w.edge(c, t).unwrap();
    }
    bytes.extend(w.take_output());
    bytes.extend(&w.finish(len, &[len; 3], Finish::default()).unwrap().tail);
    std::fs::write(path, bytes).unwrap();
}

const ALL: [&str; 3] = ["SWCLK", "SWDIO", "EXTRA"];

/// The fixture with EXTRA, in a directory of its own, with a sidecar binding SWD over it: a
/// hand-written span on SWDIO, an alias of the second transfer, and the transfer's citation as a
/// page would give it.
struct Fixture {
    dir: tempfile::TempDir,
    rec: PathBuf,
    sidecar: PathBuf,
}

/// The second transfer: `tickwave decode --json` gives it from 23,010 to 69,010.
const TRANSFER: &str = "swd/transfer/23510";
const TRANSFER_SPAN: (i64, i64) = (23_010, 69_010);

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let rec = dir.path().join("swd.tickwave");
    with_extra(&rec);
    let id = open(&rec).content_id().unwrap();
    // Not beside the recording, where `render` would take it unasked.
    let sidecar = dir.path().join("given").join("swd.annotations.toml");
    std::fs::create_dir(dir.path().join("given")).unwrap();
    std::fs::write(
        &sidecar,
        format!(
            "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n\n\
             [[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
             inputs = {{ SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }}\n\n\
             [[annotation]]\nid = \"span\"\nstart = 100000\nend = 200000\nchannels = [\"SWDIO\"]\n\n\
             [[annotation]]\nid = \"second\"\nref = \"{TRANSFER}\"\n"
        ),
    )
    .unwrap();
    Fixture { dir, rec, sidecar }
}

impl Fixture {
    /// `tickwave render` of the fixture with `args`, to a file; its SVG.
    fn render(&self, args: &[&str]) -> String {
        let out = self.dir.path().join("out.svg");
        let mut all = vec![
            "render",
            self.rec.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ];
        all.extend(args);
        let (ok, _, err) = tickwave(&all);
        assert!(ok, "{args:?}: {err}");
        std::fs::read_to_string(out).unwrap()
    }

    fn sidecar(&self) -> &str {
        self.sidecar.to_str().unwrap()
    }

    /// The recording with the sidecar `path`, as `--sidecar` opens it: its decoder's row drawn.
    fn with(&self, path: &Path) -> Arc<Recording> {
        let text = std::fs::read_to_string(path).unwrap();
        Arc::new(recording(&self.rec).with_sidecar(&text, &[]).unwrap())
    }
}

#[test]
fn a_window_is_start_to_end_in_ticks_or_with_units() {
    let f = fixture();
    let want = expected(&f.rec, 100_000..300_000, &ALL, Oversample::default());
    same(f.render(&["--window", "100000..300000"]), &want);
    same(f.render(&["--window", "100us..0.3 ms"]), &want);
    // As the viewers read a time: a micro sign or a Greek mu.
    same(f.render(&["--window", "100\u{3bc}s..300us"]), &want);
    // A tick further is another window: the test tells them apart.
    let later = expected(&f.rec, 100_000..300_001, &ALL, Oversample::default());
    assert_ne!(later, want);
}

#[test]
fn an_annotation_is_shown_over_its_span_with_six_percent_either_side_on_the_views_channels() {
    let f = fixture();
    // The sidecar given draws its decoder's row too.
    let given = f.with(&f.sidecar);
    // 100,000 to 200,000: 6,000 either side. The annotation names SWDIO, but its channels aren't
    // the view's, as an inset doesn't take them: every channel.
    let span = (100_000, 200_000);
    let want = figure_of(&given, 94_000..206_000, &ALL, "span", span);
    same(
        f.render(&["--annotation", "span", "--sidecar", f.sidecar()]),
        &want,
    );
    // A stored view gives its channels.
    let text = std::fs::read_to_string(&f.sidecar).unwrap();
    let viewing = f.dir.path().join("viewing.annotations.toml");
    let view = "[view]\nchannels = [\"EXTRA\", \"SWCLK\"]\n";
    std::fs::write(&viewing, format!("{text}\n{view}")).unwrap();
    let stored = figure_of(&given, 94_000..206_000, &["EXTRA", "SWCLK"], "span", span);
    let viewing = viewing.to_str().unwrap();
    same(
        f.render(&["--annotation", "span", "--sidecar", viewing]),
        &stored,
    );
    // --channel says which channels, whatever the stored view shows.
    let both = figure_of(&given, 94_000..206_000, &["SWCLK", "SWDIO"], "span", span);
    let asked = [
        "--annotation",
        "span",
        "--sidecar",
        f.sidecar(),
        "--channel",
        "SWCLK",
    ];
    let mut all = asked.to_vec();
    all.extend(["--channel", "SWDIO"]);
    same(f.render(&all), &both);
    all[3] = viewing;
    same(f.render(&all), &both);
}

#[test]
fn a_citation_and_an_alias_of_it_are_shown_over_the_items_span() {
    let f = fixture();
    // The sidecar given draws its decoder's row too.
    let given = f.with(&f.sidecar);
    let (start, end) = TRANSFER_SPAN;
    // 46,000 long: 2,760 either side.
    assert_eq!((end - start) * 6 / 100, 2_760);
    let window = start - 2_760..end + 2_760;
    // A citation names no channel: every one.
    let all = figure_of(&given, window.clone(), &ALL, TRANSFER, TRANSFER_SPAN);
    same(
        f.render(&["--annotation", TRANSFER, "--sidecar", f.sidecar()]),
        &all,
    );
    // The alias takes the item's span, and not its channels, the two wires: every channel too.
    let alias = figure_of(&given, window, &ALL, "second", TRANSFER_SPAN);
    same(
        f.render(&["--annotation", "second", "--sidecar", f.sidecar()]),
        &alias,
    );
}

#[test]
fn a_render_says_when_no_current_decode_record_gives_its_decode_and_draws_the_same_with_one() {
    let f = fixture();
    let recorded = f.dir.path().join("recorded.tickwave");
    let recorded = recorded.to_str().unwrap();
    let rec = f.rec.to_str().unwrap();
    let args = [
        "decode",
        rec,
        "--sidecar",
        f.sidecar(),
        "--record",
        "-o",
        recorded,
    ];
    let (ok, _, err) = tickwave(&args);
    assert!(ok, "{err}");
    let out = f.dir.path().join("out.svg");
    let render = |rec: &str, id: &str| {
        let args = ["--annotation", id, "--sidecar", f.sidecar()];
        let mut all = vec!["render", rec, "-o", out.to_str().unwrap()];
        all.extend(args);
        let (ok, _, err) = tickwave(&all);
        assert!(ok, "{args:?}: {err}");
        (std::fs::read_to_string(&out).unwrap(), err)
    };
    let line = format!(
        "`tickwave decode {rec} --record --sidecar {}` writes one",
        f.sidecar()
    );
    // The citation and its alias, which the render's decode finds, and an annotation it doesn't.
    for id in [TRANSFER, "second", "span"] {
        let (without, said) = render(rec, id);
        assert!(said.contains("decoding SWD from the start"), "{id}: {said}");
        assert!(said.contains(&line), "{id}: {said}");
        let (with, said) = render(recorded, id);
        assert!(!said.contains("from the start"), "{id}: {said}");
        same(with, &without);
    }
}

/// Whether `svg` draws each of `words` as a text of its own.
fn labels<const N: usize>(svg: &str, words: [&str; N]) -> [bool; N] {
    words.map(|w| svg.contains(&format!(">{w}</text>")))
}

#[test]
fn an_annotations_figure_labels_it_and_the_spans_inside_it() {
    let f = fixture();
    let text = std::fs::read_to_string(&f.sidecar).unwrap();
    let span =
        "[[annotation]]\nid = \"span\"\nstart = 100000\nend = 200000\nchannels = [\"SWDIO\"]\n";
    assert!(text.contains(span));
    // The span labelled, a span inside it, one across its end, a point inside it clear of the
    // others, and a span inside it on EXTRA.
    let nested = text.replace(span, &format!("{span}label = \"The span\"\n"))
        + concat!(
            "\n[[annotation]]\nid = \"inner\"\nstart = 120000\nend = 150000\nchannels = [\"SWDIO\"]\nlabel = \"Inner\"\n",
            "\n[[annotation]]\nid = \"across\"\nstart = 150000\nend = 250000\nlabel = \"Across\"\n",
            "\n[[annotation]]\nid = \"dot\"\nstart = 196000\nlabel = \"Dot\"\n",
            "\n[[annotation]]\nid = \"extra\"\nstart = 160000\nend = 190000\nchannels = [\"EXTRA\"]\nlabel = \"On EXTRA\"\n",
        );
    let path = f.dir.path().join("nested.annotations.toml");
    std::fs::write(&path, nested).unwrap();
    let sidecar = path.to_str().unwrap();
    let words = ["The span", "Inner", "Across", "Dot", "On EXTRA"];
    let figure = f.render(&["--annotation", "span", "--sidecar", sidecar]);
    assert_eq!(labels(&figure, words), [true, true, false, false, true]);
    let given = f.with(&path);
    let want = figure_of(&given, 94_000..206_000, &ALL, "span", (100_000, 200_000));
    same(figure, &want);
    // EXTRA not shown: its span is left out.
    let mut args = vec!["--annotation", "span", "--sidecar", sidecar];
    args.extend(["--channel", "SWCLK", "--channel", "SWDIO"]);
    let two = f.render(&args);
    assert_eq!(labels(&two, words), [true, true, false, false, false]);
    // The span's own channel not shown: it is the figure's all the same.
    let mut args = vec!["--annotation", "span", "--sidecar", sidecar];
    args.extend(["--channel", "SWCLK"]);
    let one = f.render(&args);
    assert_eq!(labels(&one, words), [true, false, false, false, false]);
    // A point's own label alone, though the span lies around it.
    let point = f.render(&["--annotation", "dot", "--sidecar", sidecar]);
    assert_eq!(labels(&point, words), [false, false, false, true, false]);
    // A view over the same window takes each of them.
    let view = f.render(&["--window", "94000..206000", "--sidecar", sidecar]);
    assert_eq!(labels(&view, words), [true; 5]);
}

#[test]
fn a_figure_of_an_alias_labels_it_with_its_own_words_and_the_items() {
    let f = fixture();
    let text = std::fs::read_to_string(&f.sidecar).unwrap();
    let around =
        "\n[[annotation]]\nid = \"around\"\nstart = 20000\nend = 80000\nlabel = \"Around\"\n";
    let path = f.dir.path().join("labelled.annotations.toml");
    std::fs::write(&path, format!("{text}label = \"The second\"\n{around}")).unwrap();
    let sidecar = path.to_str().unwrap();
    // The alias's label then its item's; and a bracket's own.
    let drawn = |args: &[&str]| {
        let svg = f.render(&[args, &["--sidecar", sidecar]].concat());
        [">The second: ", ">Around<"].map(|w| svg.contains(w))
    };
    assert_eq!(drawn(&["--annotation", "second"]), [true, false]);
    // One over its item takes no alias but itself, as an inset takes none.
    assert_eq!(drawn(&["--annotation", "around"]), [false, true]);
    assert_eq!(drawn(&["--window", "20000..80000"]), [true, true]);
}

/// The PNG's width and height, and its pixels a metre where it says.
fn png_size(png: &[u8]) -> (u32, u32, Option<(u32, u32)>) {
    let u32_at = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    // Chunks from byte 8: a length, a type, the data and a checksum.
    let mut at = 8;
    let mut a_metre = None;
    while at < png.len() {
        if &png[at + 4..at + 8] == b"pHYs" {
            // Its unit is 1, the metre.
            assert_eq!(png[at + 16], 1);
            a_metre = Some((u32_at(at + 8), u32_at(at + 12)));
        }
        at += u32_at(at) as usize + 12;
    }
    (u32_at(16), u32_at(20), a_metre)
}

#[test]
fn a_width_in_mm_is_the_images_size_on_paper_at_as_many_pixels_an_inch_as_asked() {
    let f = fixture();
    let png = |args: &[&str]| {
        let out = f.dir.path().join("out.png");
        let rec = f.rec.to_str().unwrap();
        let mut all = vec!["render", rec, "-o", out.to_str().unwrap()];
        all.extend(["--window", "100000..300000"]);
        all.extend(args);
        let (ok, _, err) = tickwave(&all);
        assert!(ok, "{args:?}: {err}");
        png_size(&std::fs::read(out).unwrap())
    };
    // 85 mm is 3.3465 inches: 1003.9 pixels at 300 an inch, which is 11,811 a metre.
    let (w, h, a_metre) = png(&["--width", "85mm"]);
    assert_eq!((w, a_metre), (1004, Some((11_811, 11_811))));
    assert_eq!(png(&["--width", "85 mm", "--dpi", "300"]), (w, h, a_metre));
    // A width of whole pixels is as many, and not one more for its last bit: 10 a mm here.
    let (w, _, a_metre) = png(&["--width", "26.1mm", "--dpi", "254"]);
    assert_eq!((w, a_metre), (261, Some((10_000, 10_000))));
    // CSS px aren't a size on paper: the PNG says none.
    let (w, _, a_metre) = png(&["--width", "480"]);
    assert_eq!((w, a_metre), (960, None));
    // An SVG says it in mm, whatever the dpi.
    for dpi in ["150", "300"] {
        let svg = f.render(&["--window", "0..1000", "--width", "85mm", "--dpi", dpi]);
        assert!(svg.contains(" width=\"85mm\" height=\""), "{dpi}: {svg}");
    }
}

#[test]
fn a_background_is_drawn_under_the_ink_that_reads_on_it() {
    let f = fixture();
    let window = ["--window", "100000..300000"];
    let on = |colour: &str| f.render(&[&window[..], &["--background", colour]].concat());
    // The surface as asked, and day's ink on white, night's on a dark blue, in plain colours: no
    // page's token and no reader's face changes them.
    for (colour, surface, ink) in [
        ("white", "#ffffff", "#11171d"),
        ("#0b2545", "#0b2545", "#e6ebee"),
    ] {
        let svg = on(colour);
        for rule in [
            format!(".f-surface{{fill:{surface}}}"),
            format!(".s-trace{{stroke:{ink}}}"),
        ] {
            assert!(svg.contains(&rule), "{colour}: no {rule}");
        }
        assert!(!svg.contains("var(") && !svg.contains("@media"), "{colour}");
    }
    let plain = f.render(&window);
    assert!(plain.contains("var(--surface,") && plain.contains("@media"));
}

#[test]
fn a_figure_on_nothing_lets_what_it_lies_on_show_in_the_ink_of_the_face_asked() {
    let f = fixture();
    let rec = open(&f.rec);
    let channels = ALL.iter().map(|n| rec.channel(n).unwrap()).collect();
    let ask = Ask::new(100_000..300_000, channels)
        .decoders(registry())
        .background(Background::Transparent);
    let scene = render(&rec, &ask, &AtomicBool::new(false), &|_, _, _| {}).unwrap();
    let window = ["--window", "100000..300000", "--background", "none"];
    let out = f.dir.path().join("none.png");
    let png = |face: &[&str]| {
        let rec = f.rec.to_str().unwrap();
        let mut all = vec!["render", rec, "-o", out.to_str().unwrap()];
        all.extend(window);
        all.extend(face);
        let (ok, _, err) = tickwave(&all);
        assert!(ok, "{face:?}: {err}");
        std::fs::read(&out).unwrap()
    };
    let (day, night) = (png(&["--face", "day"]), png(&["--face", "night"]));
    // The header's colour type: 6, RGBA.
    assert_eq!((day[25], night[25]), (6, 6));
    assert!(day == scene.png(Colours::Day).unwrap() && day == png(&[]));
    assert!(night == scene.png(Colours::Night).unwrap() && night != day);
    let svg = f.render(&window);
    assert!(!svg.contains("f-surface") && svg.contains("@media"));
}

#[test]
fn a_bundled_sidecar_answers_for_its_annotations() {
    let f = fixture();
    let bundled = f.dir.path().join("bundled.tickwave");
    let (ok, _, err) = tickwave(&[
        "bundle",
        f.rec.to_str().unwrap(),
        "--sidecar",
        f.sidecar(),
        "-o",
        bundled.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    let want = figure_of(
        &open(&bundled),
        94_000..206_000,
        &ALL,
        "span",
        (100_000, 200_000),
    );
    let out = f.dir.path().join("b.svg");
    let (ok, _, err) = tickwave(&[
        "render",
        bundled.to_str().unwrap(),
        "--annotation",
        "span",
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    same(std::fs::read_to_string(out).unwrap(), &want);
}

#[test]
fn what_render_refuses_it_says() {
    let f = fixture();
    let rec = f.rec.to_str().unwrap();
    let png = f.dir.path().join("a.png");
    let jpg = f.dir.path().join("a.jpg");
    for (args, says) in [
        (
            vec!["--window", "0..1000", "-o", jpg.to_str().unwrap()],
            "name the file .svg or .png",
        ),
        (
            vec!["--window", "0..1000", "--face", "night"],
            "--face is a PNG's",
        ),
        (
            vec![
                "--window",
                "0..1000",
                "--face",
                "day",
                "-o",
                png.to_str().unwrap(),
                "--format",
                "svg",
            ],
            "--face is a PNG's",
        ),
        (vec!["--window", "2000..1000"], "ends before it starts"),
        (vec!["--window", "5..5"], "holds no time"),
        (
            vec!["--window", "600s..700s"],
            "none of the recording is in it. It runs from 0 to",
        ),
        (vec!["--window", "5ns..5ns"], "holds no time"),
        (
            vec!["--window", "1..2ms"],
            "both in ticks or both with a unit",
        ),
        (vec!["--window", "0", "1000"], "unexpected argument '1000'"),
        (vec!["--window", "0ms"], "expected START..END"),
        (
            vec!["--window", "0..1000", "--channel", "NOPE"],
            "no channel \"NOPE\"; the recording has [\"SWCLK\", \"SWDIO\", \"EXTRA\"]",
        ),
        (
            vec!["--annotation", "nothing", "--sidecar", f.sidecar()],
            "no annotation or decoded item nothing",
        ),
        (vec!["--annotation", "span"], "bundles no sidecar"),
        (
            vec!["--window", "0..1000", "--oversample", "0"],
            "a whole number from 1",
        ),
        (vec!["--window", "0..1000", "--width", "0"], "--width 0: "),
        (vec!["--width", "0mm"], "--width 0mm: "),
        (vec!["--width", "8.5cm"], "such as 85mm"),
        (vec!["--width", "40000"], "80000 device pixels across"),
        (
            vec!["--width", "480", "--dpi", "300"],
            "give --width in millimetres",
        ),
        (
            vec!["--width", "85mm", "--scale", "2"],
            "give --dpi in place of --scale",
        ),
        (vec!["--width", "85mm", "--dpi", "10"], "at least 24"),
        (
            vec!["--background", "red"],
            "give white, none, or a colour as '#rrggbb'",
        ),
        (
            vec![
                "--background",
                "white",
                "--face",
                "day",
                "-o",
                png.to_str().unwrap(),
            ],
            "leave out --face",
        ),
        (
            vec!["--window", "0..1000", "--annotation", "span"],
            "cannot be used with",
        ),
    ] {
        let mut all = vec!["render", rec];
        all.extend(&args);
        let (ok, _, err) = tickwave(&all);
        assert!(!ok, "{args:?}");
        assert!(err.contains(says), "{args:?}: {err}");
    }
    assert!(!png.exists() && !jpg.exists());
}

#[test]
fn an_svg_is_drawn_at_a_size_whose_png_has_too_many_pixels() {
    let f = fixture();
    // So many that without the refusal the PNG's memory isn't given, rather than taken.
    let drawn = |name: &str| {
        let out = f.dir.path().join(name);
        let (ok, _, err) = tickwave(&[
            "render",
            f.rec.to_str().unwrap(),
            "--width",
            "20",
            "--scale",
            "3276",
            "-o",
            out.to_str().unwrap(),
        ]);
        (ok, out.exists(), err)
    };
    let (ok, written, err) = drawn("a.png");
    assert!(!ok && !written, "{err}");
    assert!(
        err.contains("--width 20 at --scale 3276 is a PNG of 65520 by "),
        "{err}"
    );
    let (ok, written, err) = drawn("a.svg");
    assert!(ok && written, "{err}");
}

#[test]
fn a_time_render_cant_read_is_named_once_beside_its_flag() {
    let f = fixture();
    let (ok, _, err) = tickwave(&["render", f.rec.to_str().unwrap(), "--window", "1.5e3..2"]);
    assert!(!ok);
    assert!(err.contains("--window"), "{err}");
    assert_eq!(err.matches("1.5e3").count(), 1, "{err}");
}

#[test]
fn a_png_is_the_render_crates_by_the_outputs_extension_or_as_asked_on_either_face() {
    let f = fixture();
    let rec = open(&f.rec);
    let channels = ALL.iter().map(|n| rec.channel(n).unwrap()).collect();
    let ask = Ask::new(100_000..300_000, channels).decoders(registry());
    let scene = render(&rec, &ask, &AtomicBool::new(false), &|_, _, _| {}).unwrap();
    let (day, night) = (
        scene.png(Colours::Day).unwrap(),
        scene.png(Colours::Night).unwrap(),
    );
    assert!(day.starts_with(b"\x89PNG\r\n\x1a\n") && day != night);
    let window = ["--window", "100000..300000"];
    let png = f.dir.path().join("a.png");
    let written = |extra: &[&str]| {
        let mut all = vec![
            "render",
            f.rec.to_str().unwrap(),
            "-o",
            png.to_str().unwrap(),
        ];
        all.extend(window);
        all.extend(extra);
        let (ok, _, err) = tickwave(&all);
        assert!(ok, "{extra:?}: {err}");
        std::fs::read(&png).unwrap()
    };
    // By -o's extension, day where no face is asked.
    assert!(written(&[]) == day);
    assert!(written(&["--face", "night"]) == night);
    assert!(written(&["--face", "day"]) == day);
    // As asked, to standard output.
    let mut all = vec!["render", f.rec.to_str().unwrap(), "--format", "png"];
    all.extend(window);
    let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
        .args(&all)
        .output()
        .unwrap();
    assert!(out.status.success() && out.stdout == day);
}

#[test]
fn a_busy_channel_is_read_from_its_edges_up_to_its_budget_and_from_an_overview_past_it() {
    let f = fixture();
    let window = 0..open(&f.rec).length();
    let whole = [
        "--window",
        "0..1040010",
        "--width",
        "196",
        "--scale",
        "0.25",
    ];
    // 196 px wide, the plot 74 to 186, at a quarter of a device px each: 28 columns, so at
    // k = 1 a budget of 1,792 edges, under SWCLK's 2,078; at 64, 114,688, over them.
    let exact = {
        let rec = open(&f.rec);
        let ask = Ask::new(window.clone(), vec![0, 1, 2])
            .width(196.0)
            .scale(0.25)
            .oversample(Oversample::Exact);
        drawn(&rec, &ask)
    };
    let at = |k: &str| {
        let mut all = whole.to_vec();
        all.extend(["--oversample", k]);
        f.render(&all)
    };
    assert!(at("exact") == exact, "exact: not every edge");
    assert!(at("64") == exact, "within the budget: not every edge");
    assert!(at("1") != exact, "past it: not an overview");
}

/// `--unfold` draws every row of the decoder it names, and `--cursor` marks a time or where a note
/// starts. Each says what is wrong with one that isn't there.
#[test]
fn a_decoder_is_unfolded_and_times_are_marked_as_asked() {
    use escapement_tickwave_render::Unfold;
    let f = fixture();
    let given = ["--window", "0..300000", "--sidecar", f.sidecar()];
    let rec = f.with(&f.sidecar);
    let ask = Ask::new(0..300_000, vec![0, 1, 2]);
    let swd = ask.clone().unfold(Unfold::Only(vec!["swd".into()]));
    let all = ask.clone().unfold(Unfold::All);
    let marked = ask.clone().cursors([Some(150_000), Some(100_000)]);
    let with = |more: &[&str]| f.render(&[&given[..], more].concat());
    same(with(&["--unfold", "swd"]), &drawn(&rec, &swd));
    same(with(&["--unfold", "all"]), &drawn(&rec, &all));
    // One that the recording's view hides has no row, unless it's one to unfold.
    let hiding = f.dir.path().join("hiding.annotations.toml");
    let text = std::fs::read_to_string(&f.sidecar).unwrap();
    let text = text.replacen("annotations/1.1", "annotations/1.4", 1);
    std::fs::write(&hiding, text + "\n[view]\nhidden_decoders = [\"swd\"]\n").unwrap();
    let hides = drawn(&f.with(&hiding), &ask);
    assert_ne!(hides, drawn(&rec, &ask));
    let hidden = |more: &[&str]| {
        let given = [
            "--window",
            "0..300000",
            "--sidecar",
            hiding.to_str().unwrap(),
        ];
        f.render(&[&given[..], more].concat())
    };
    same(hidden(&[]), &hides);
    same(hidden(&["--unfold", "swd"]), &drawn(&rec, &swd));
    same(hidden(&["--unfold", "all"]), &drawn(&rec, &all));
    let times = ["--cursor", "150us", "--cursor", "@span"];
    same(with(&times), &drawn(&rec, &marked));
    let refused = |more: &[&str]| {
        let recording = f.rec.to_str().unwrap();
        let (ok, _, err) = tickwave(&[&["render", recording], &given[..], more].concat());
        assert!(!ok, "{more:?}");
        err
    };
    let why = refused(&["--unfold", "i2c"]);
    assert!(
        why.contains("no decoder here has that ID. Those there are: swd"),
        "{why}"
    );
    let why = refused(&["--cursor", "1ms"]);
    assert!(
        why.contains("0.001000000 s is outside the window, which goes from"),
        "{why}"
    );
    let why = refused(&["--cursor", "1us", "--cursor", "2us", "--cursor", "3us"]);
    assert!(why.contains("marks one time or two"), "{why}");
}

#[test]
fn the_overlays_a_bundle_declares_share_rows_unless_asked_not_to() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("overlaid.bundle.tickwave");
    let fixtures = root().join("web/fixtures");
    let (ok, _, err) = tickwave(&[
        "bundle",
        fixtures.join("overlaid.tickwave").to_str().unwrap(),
        "--sidecar",
        fixtures.join("overlaid.annotations.toml").to_str().unwrap(),
        "-o",
        bundle.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    let rec = open(&bundle);
    // Every channel, as the command draws them where none is asked for.
    let ask = |overlays| {
        let channels = (0..rec.channels().len()).collect();
        Ask::new(0..rec.length(), channels).overlays(overlays)
    };
    let (overlaid, apart) = (drawn(&rec, &ask(None)), drawn(&rec, &ask(Some(Vec::new()))));
    assert_ne!(overlaid, apart);
    let out = dir.path().join("out.svg");
    let path = |p: &Path| p.to_str().unwrap().to_owned();
    for (args, want) in [(&[][..], &overlaid), (&["--no-overlays"][..], &apart)] {
        let mut all = vec!["render".to_owned(), path(&bundle), "--window".into()];
        all.extend([format!("0..{}", rec.length()), "-o".into(), path(&out)]);
        all.extend(args.iter().map(|a| a.to_string()));
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        let (ok, _, err) = tickwave(&all);
        assert!(ok, "{args:?}: {err}");
        same(std::fs::read_to_string(&out).unwrap(), want);
    }
}

/// The rails' recording, unbundled, and their sidecar with a stored view's colour added.
fn rails(dir: &Path) -> (PathBuf, PathBuf) {
    let fixtures = root().join("web/fixtures");
    let sidecar = dir.join("overlaid.annotations.toml");
    let text = std::fs::read_to_string(fixtures.join("overlaid.annotations.toml")).unwrap();
    std::fs::write(
        &sidecar,
        format!("{text}\n[view]\ncolour = [\"#d9480f\", \"#ff8a50\"]\n"),
    )
    .unwrap();
    (alone("web/fixtures/overlaid.tickwave"), sidecar)
}

/// `tickwave render` of `rec`'s whole length with `args`; its SVG, or its error.
fn render_all(rec: &Path, length: i64, args: &[&str]) -> Result<String, String> {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.svg");
    let window = format!("0..{length}");
    let mut all = vec!["render", rec.to_str().unwrap(), "--window", &window];
    all.extend(["-o", out.to_str().unwrap()]);
    all.extend(args);
    let (ok, _, err) = tickwave(&all);
    match ok {
        true => Ok(std::fs::read_to_string(&out).unwrap()),
        false => Err(err),
    }
}

/// Every channel of `rec` over its whole length, as the command asks it where none is named.
fn every(rec: &Recording) -> Ask {
    Ask::new(0..rec.length(), (0..rec.channels().len()).collect())
}

#[test]
fn a_sidecar_given_draws_its_overlays_and_stored_colour_without_an_annotation() {
    let dir = tempfile::tempdir().unwrap();
    let (path, sidecar) = rails(dir.path());
    let text = std::fs::read_to_string(&sidecar).unwrap();
    let rec = Arc::new(recording(&path).with_sidecar(&text, &[]).unwrap());
    let want = drawn(&rec, &every(&rec));
    // The overlays' rows and the stored colour, which the recording alone has neither of.
    let alone = drawn(&open(&path), &every(&open(&path)));
    assert!(want.contains("I / P") && want.contains("#d9480f"));
    assert!(!alone.contains("I / P") && !alone.contains("#d9480f"));
    let got = render_all(
        &path,
        rec.length(),
        &["--sidecar", sidecar.to_str().unwrap()],
    );
    same(got.unwrap(), &want);
}

/// The one beside a recording by its name is taken by itself, as `open` takes it, and said; one
/// that is given wins over it, and a capture, whose recording a sidecar names, takes none.
#[test]
fn a_sidecar_beside_the_recording_is_drawn_with() {
    let dir = tempfile::tempdir().unwrap();
    let (kept, sidecar) = rails(dir.path());
    let path = dir.path().join("overlaid.tickwave");
    std::fs::copy(kept, &path).unwrap();
    let given = |file: &Path| render_all(&path, 40_000, &["--sidecar", file.to_str().unwrap()]);
    let beside = render_all(&path, 40_000, &[]).unwrap();
    assert!(beside.contains("I / P"));
    same(beside, &given(&sidecar).unwrap());
    let out = dir.path().join("said.svg");
    let (ok, _, said) = tickwave(&[
        "render",
        path.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(ok && said.contains("overlaid.annotations.toml"), "{said}");

    let plain = dir.path().join("plain.toml");
    let text = std::fs::read_to_string(&sidecar).unwrap();
    std::fs::write(&plain, text.split("[[overlay]]").next().unwrap()).unwrap();
    assert!(!given(&plain).unwrap().contains("I / P"));

    let capture = dir.path().join("wire.vcd");
    let vcd =
        "$timescale 1 ns $end\n$var wire 1 ! a $end\n$enddefinitions $end\n#0\n0!\n#5\n1!\n#9\n";
    std::fs::write(&capture, vcd).unwrap();
    std::fs::write(dir.path().join("wire.annotations.toml"), &text).unwrap();
    let (ok, _, err) = tickwave(&["render", capture.to_str().unwrap()]);
    assert!(ok, "{err}");
}

/// One beside the recording never keeps it from being drawn: what resolves of it is, and the rest
/// is said. Of one for another recording, that is all.
#[test]
fn a_sidecar_beside_the_recording_with_a_problem_leaves_that_out() {
    let dir = tempfile::tempdir().unwrap();
    let (kept, sidecar) = rails(dir.path());
    let path = dir.path().join("overlaid.tickwave");
    std::fs::copy(kept, &path).unwrap();
    let text = std::fs::read_to_string(&sidecar).unwrap();
    let lost = "\n[[annotation]]\nid = \"lost\"\nkind = \"note\"\nref = \"swd/read/1\"\n";
    std::fs::write(&sidecar, format!("{text}{lost}")).unwrap();
    let render = |recording: &Path| tickwave(&["render", recording.to_str().unwrap()]);
    let (ok, svg, said) = render(&path);
    assert!(ok && svg.contains("I / P"), "{said}");
    assert!(said.contains("swd/read/1"), "{said}");
    let given = render_all(&path, 40_000, &["--sidecar", sidecar.to_str().unwrap()]);
    assert!(given.unwrap_err().contains("swd/read/1"));

    let other = alone("web/fixtures/energy.tickwave");
    let bare = render(&other).1;
    std::fs::copy(&sidecar, other.with_extension("annotations.toml")).unwrap();
    let (ok, svg, said) = render(&other);
    assert!(ok && svg == bare, "{said}");
    let why = [
        "the TOML file is for",
        "drawn without the sidecar beside it",
    ];
    assert!(why.iter().all(|w| said.contains(w)), "{said}");
}

#[test]
fn a_sidecar_for_another_recording_is_refused_with_its_problem() {
    let dir = tempfile::tempdir().unwrap();
    let (_, sidecar) = rails(dir.path());
    let other = alone("web/fixtures/energy.tickwave");
    let err = render_all(&other, 1000, &["--sidecar", sidecar.to_str().unwrap()]).unwrap_err();
    // Checked against the recording first, as --annotation's lookup checks it.
    assert!(
        err.contains("overlaid.annotations.toml: the TOML file is for "),
        "{err}"
    );
    assert!(err.contains("problems"), "{err}");
}

#[test]
fn values_fit_draws_each_analog_row_over_the_values_in_the_window() {
    let path = alone("web/fixtures/energy.tickwave");
    let rec = open(&path);
    // The first 10 ms, before the samples were lost.
    let ask = Ask::new(0..960_000, (0..rec.channels().len()).collect());
    let fit = drawn(&rec, &ask.clone().values(Values::Fit));
    assert_ne!(fit, drawn(&rec, &ask));
    let mut all = vec!["render", path.to_str().unwrap(), "--window", "0..960000"];
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.svg");
    all.extend(["--values", "fit", "-o", out.to_str().unwrap()]);
    let (ok, _, err) = tickwave(&all);
    assert!(ok, "{err}");
    same(std::fs::read_to_string(&out).unwrap(), &fit);
    // `whole` is the default.
    let whole = render_all(&path, rec.length(), &["--values", "whole"]).unwrap();
    same(whole, &drawn(&rec, &every(&rec)));
}

/// The rails' sidecar with a stored view of `view`'s fields, written in `dir`.
fn rails_viewing(dir: &Path, view: &str) -> PathBuf {
    let fixtures = root().join("web/fixtures");
    let text = std::fs::read_to_string(fixtures.join("overlaid.annotations.toml")).unwrap();
    let sidecar = dir.join("overlaid.annotations.toml");
    std::fs::write(&sidecar, format!("{text}\n[view]\n{view}")).unwrap();
    sidecar
}

/// `tickwave render` of `rec` with `args` alone, no window asked; its SVG, or its error.
fn render_bare(rec: &Path, args: &[&str]) -> Result<String, String> {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.svg");
    let mut all = vec!["render", rec.to_str().unwrap(), "-o", out.to_str().unwrap()];
    all.extend(args);
    let (ok, _, err) = tickwave(&all);
    match ok {
        true => Ok(std::fs::read_to_string(&out).unwrap()),
        false => Err(err),
    }
}

#[test]
fn without_a_window_or_channels_the_stored_view_gives_them_else_the_whole_and_every_channel() {
    let dir = tempfile::tempdir().unwrap();
    let path = alone("web/fixtures/overlaid.tickwave");
    // The stored view: I, then V5, from 5 ms to 20 ms, the fixture's ticks being microseconds.
    let sidecar = rails_viewing(
        dir.path(),
        "channels = [\"I\", \"V5\"]\nstart = \"5 ms\"\nend = \"20 ms\"\n",
    );
    let text = std::fs::read_to_string(&sidecar).unwrap();
    let rec = Arc::new(recording(&path).with_sidecar(&text, &[]).unwrap());
    let ch =
        |names: &[&str]| -> Vec<usize> { names.iter().map(|n| rec.channel(n).unwrap()).collect() };
    let s = sidecar.to_str().unwrap();
    // Neither given: the stored span and channels.
    let want = drawn(&rec, &Ask::new(5_000..20_000, ch(&["I", "V5"])));
    same(render_bare(&path, &["--sidecar", s]).unwrap(), &want);
    // Channels given: the stored span still, with those channels.
    let want = drawn(&rec, &Ask::new(5_000..20_000, ch(&["EN"])));
    same(
        render_bare(&path, &["--sidecar", s, "--channel", "EN"]).unwrap(),
        &want,
    );
    // A window given: the stored channels over it.
    let want = drawn(&rec, &Ask::new(0..1_000, ch(&["I", "V5"])));
    same(
        render_bare(&path, &["--sidecar", s, "--window", "0..1000"]).unwrap(),
        &want,
    );
    // No stored view: the whole recording and every channel.
    let plain = open(&path);
    let want = drawn(&plain, &every(&plain));
    same(render_bare(&path, &[]).unwrap(), &want);
}

#[test]
fn a_bundled_sidecar_that_doesnt_read_draws_every_channel_in_a_row_of_its_own() {
    use escapement_tickwave_format::bundle::bundle;
    use escapement_tickwave_format::decode::Footer;
    let dir = tempfile::tempdir().unwrap();
    let fixtures = root().join("web/fixtures");
    let plain = std::fs::read(fixtures.join("overlaid.tickwave")).unwrap();
    let text = std::fs::read_to_string(rails_viewing(
        dir.path(),
        "channels = [\"I\"]\nstart = \"5 ms\"\nend = \"20 ms\"\n",
    ))
    .unwrap();
    let files = [("overlaid.annotations.toml".to_owned(), text)].into();
    let bundled = bundle(&plain, &Footer::parse_file(&plain).unwrap(), files, 3).unwrap();
    // Read, the bundle gives the stored view: I alone, 5 ms to 20 ms.
    let good = dir.path().join("good.tickwave");
    std::fs::write(&good, &bundled).unwrap();
    let rec = open(&good);
    let want = drawn(
        &rec,
        &Ask::new(5_000..20_000, vec![rec.channel("I").unwrap()]),
    );
    same(render_bare(&good, &[]).unwrap(), &want);
    // Its bundle record broken in the middle: the recording still opens, its sidecar doesn't read.
    let (at, len) = Footer::parse_file(&bundled).unwrap().bundle.unwrap();
    let mut broken = bundled;
    for b in &mut broken[at as usize + len as usize / 2..][..8] {
        *b ^= 0xff;
    }
    let bad = dir.path().join("bad.tickwave");
    std::fs::write(&bad, &broken).unwrap();
    let rec = open(&bad);
    assert!(rec.stored_view().is_err() && rec.overlays().is_err());
    // The whole recording, every channel in a row of its own, and no failure.
    let got = render_bare(&bad, &[]).unwrap();
    same(got.clone(), &drawn(&rec, &every(&rec)));
    assert!(!got.contains("Rails") && !got.contains("I / P"));
}
