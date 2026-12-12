//! `tickwave render` as a script runs it, on the synthetic SWD fixture: the window each way of
//! asking gives, the channels drawn, the format refused, and how finely a channel is read; and on
//! the synthetic rails, the overlays their bundled sidecar declares, drawn or not. Each SVG is
//! held to the render crate's own for the window the test works out by hand.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_render::{Ask, render};
use escapement_tickwave_view::{Cache, Oversample, Recording};

const FIXTURE: &str = "testdata/decoders/swd-wait-runs.tickwave";

fn tickwave(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn open(path: &Path) -> Recording {
    Recording::open(Arc::new(std::fs::read(path).unwrap()), Cache::new(64 << 20)).unwrap()
}

/// The render crate's SVG of `channels` over `window`, as the CLI's defaults ask it.
fn expected(
    path: &Path,
    window: std::ops::Range<i64>,
    channels: &[&str],
    over: Oversample,
) -> String {
    let rec = open(path);
    let channels = channels.iter().map(|n| rec.channel(n).unwrap()).collect();
    let ask = Ask::new(window, channels).oversample(over);
    render(&rec, &ask, &AtomicBool::new(false), &|_, _, _| {})
        .unwrap()
        .svg()
        .unwrap()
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
    let src = open(&root().join(FIXTURE));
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
    let sidecar = dir.path().join("swd.annotations.toml");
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
}

#[test]
fn a_window_is_two_times_in_ticks_or_with_units() {
    let f = fixture();
    let want = expected(&f.rec, 100_000..300_000, &ALL, Oversample::default());
    same(f.render(&["--window", "100000", "300000"]), &want);
    same(f.render(&["--window", "100us", "0.3 ms"]), &want);
    // A tick further is another window: the test tells them apart.
    let later = expected(&f.rec, 100_000..300_001, &ALL, Oversample::default());
    assert_ne!(later, want);
}

#[test]
fn an_annotation_is_shown_over_its_span_with_six_percent_either_side_on_its_channels() {
    let f = fixture();
    // 100,000 to 200,000: 6,000 either side.
    let want = expected(&f.rec, 94_000..206_000, &["SWDIO"], Oversample::default());
    same(
        f.render(&["--annotation", "span", "--sidecar", f.sidecar()]),
        &want,
    );
    // --channel says which channels, whatever the annotation names.
    let both = expected(
        &f.rec,
        94_000..206_000,
        &["SWCLK", "SWDIO"],
        Oversample::default(),
    );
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
}

#[test]
fn a_citation_and_an_alias_of_it_are_shown_over_the_items_span() {
    let f = fixture();
    let (start, end) = TRANSFER_SPAN;
    // 46,000 long: 2,760 either side.
    assert_eq!((end - start) * 6 / 100, 2_760);
    let window = start - 2_760..end + 2_760;
    // A citation names no channel: every one.
    let all = expected(&f.rec, window.clone(), &ALL, Oversample::default());
    same(
        f.render(&["--annotation", TRANSFER, "--sidecar", f.sidecar()]),
        &all,
    );
    // The alias takes the item's channels: the two wires, not EXTRA.
    let wires = expected(&f.rec, window, &["SWCLK", "SWDIO"], Oversample::default());
    assert_ne!(wires, all);
    same(
        f.render(&["--annotation", "second", "--sidecar", f.sidecar()]),
        &wires,
    );
}

#[test]
fn a_bundled_sidecar_answers_for_its_annotations() {
    let f = fixture();
    let bundled = f.dir.path().join("bundled.tickwave");
    let (ok, _, err) = tickwave(&[
        "bundle",
        f.rec.to_str().unwrap(),
        f.sidecar(),
        "-o",
        bundled.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    let want = expected(&bundled, 94_000..206_000, &["SWDIO"], Oversample::default());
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
    for (args, says) in [
        (
            vec!["--window", "0", "1000", "-o", png.to_str().unwrap()],
            "SVG only",
        ),
        (vec!["--window", "0", "1000", "--format", "png"], "SVG only"),
        (vec!["--window", "2000", "1000"], "ends before it starts"),
        (
            vec!["--window", "0", "1000", "--channel", "NOPE"],
            "no channel \"NOPE\"",
        ),
        (
            vec!["--annotation", "nothing", "--sidecar", f.sidecar()],
            "no annotation or decoded item nothing",
        ),
        (vec!["--annotation", "span"], "bundles no sidecar"),
        (
            vec!["--window", "0", "1000", "--oversample", "0"],
            "a whole number from 1",
        ),
        (vec!["--window", "0", "1000", "--width", "0"], "--width"),
        (vec![], "--window"),
    ] {
        let mut all = vec!["render", rec];
        all.extend(&args);
        let (ok, _, err) = tickwave(&all);
        assert!(!ok, "{args:?}");
        assert!(err.contains(says), "{args:?}: {err}");
    }
    assert!(!png.exists());
}

#[test]
fn a_busy_channel_is_read_from_its_edges_up_to_its_budget_and_from_an_overview_past_it() {
    let f = fixture();
    let window = 0..open(&f.rec).length();
    let whole = [
        "--window", "0", "1040010", "--width", "160", "--scale", "0.25",
    ];
    // 160 px wide, the plot 48 to 150, at a quarter of a device px each: 26 columns, so at
    // k = 1 a budget of 1,664 edges, under SWCLK's 2,078; at 64, 106,496, over them.
    let exact = {
        let rec = open(&f.rec);
        let ask = Ask::new(window.clone(), vec![0, 1, 2])
            .width(160.0)
            .scale(0.25)
            .oversample(Oversample::Exact);
        render(&rec, &ask, &AtomicBool::new(false), &|_, _, _| {})
            .unwrap()
            .svg()
            .unwrap()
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

#[test]
fn the_overlays_a_bundle_declares_share_rows_unless_asked_not_to() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("overlaid.bundle.tickwave");
    let fixtures = root().join("web/fixtures");
    let (ok, _, err) = tickwave(&[
        "bundle",
        fixtures.join("overlaid.tickwave").to_str().unwrap(),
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
    let drawn = |ask: &Ask| {
        render(&rec, ask, &AtomicBool::new(false), &|_, _, _| {})
            .unwrap()
            .svg()
            .unwrap()
    };
    let (overlaid, apart) = (drawn(&ask(None)), drawn(&ask(Some(Vec::new()))));
    assert_ne!(overlaid, apart);
    let out = dir.path().join("out.svg");
    let path = |p: &Path| p.to_str().unwrap().to_owned();
    for (args, want) in [(&[][..], &overlaid), (&["--no-overlays"][..], &apart)] {
        let mut all = vec!["render".to_owned(), path(&bundle), "--window".into()];
        all.extend([
            "0".into(),
            rec.length().to_string(),
            "-o".into(),
            path(&out),
        ]);
        all.extend(args.iter().map(|a| a.to_string()));
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        let (ok, _, err) = tickwave(&all);
        assert!(ok, "{args:?}: {err}");
        same(std::fs::read_to_string(&out).unwrap(), want);
    }
}
