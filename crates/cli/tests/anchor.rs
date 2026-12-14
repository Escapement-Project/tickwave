//! `tickwave merge --anchor` and `--overlay` run as a user runs them, on recordings written here and
//! the committed chart fixture.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::tickwave;
use std::sync::Arc;

use escapement_tickwave_format::annotations::Included;
use escapement_tickwave_format::decode::{Footer, from_memory};
use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Derived, Digital, Ratio, Recording, Samples, Shaping, Source,
    SourceFormat,
};
use escapement_tickwave_view::{Cache, Recording as View};

fn digital(name: &str, edges: Vec<i64>, end: i64) -> Channel {
    Channel {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data: ChannelData::Digital(Digital {
            initial: false,
            end,
            count: edges.len() as u64,
            edges: Box::new(edges.into_iter()),
            gaps: Vec::new(),
        }),
        shaping: Shaping::default(),
    }
}

/// Ten samples, 0 to 9, every 10 ticks, in `unit`.
fn analog(name: &str, unit: &str) -> Channel {
    Channel {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data: ChannelData::Analog(Analog {
            unit: unit.into(),
            first: 0,
            period: Ratio::integer(10).unwrap(),
            count: 10,
            breaks: Vec::new(),
            significant: None,
            samples: Samples::F32(Box::new((0..10).map(|i| i as f32))),
            lost_before: 0,
            lost_after: 0,
            phase: None,
        }),
        shaping: Shaping::default(),
    }
}

fn recording(rate: u64, length: i64, channels: Vec<Channel>, derived: Vec<Derived>) -> Recording {
    let timebase = Ratio::integer(rate).unwrap();
    Recording {
        timebase,
        length,
        channels,
        derived,
        sources: vec![Source::new(
            SourceFormat::Other("synthetic".into()),
            timebase,
        )],
    }
}

/// The marker line as a run at `rate` Hz sees it over 3,000 ticks, named `name`: high for 20 ticks
/// every 100 from tick 100, and once more, from `pulse`, for 30 ticks between two of those.
fn marker_run(name: &str, rate: u64, pulse: i64) -> Recording {
    let mut edges: Vec<i64> = (1..30).flat_map(|k| [100 * k, 100 * k + 20]).collect();
    edges.extend([pulse, pulse + 30]);
    edges.sort_unstable();
    recording(rate, 3_000, vec![digital(name, edges, 3_000)], Vec::new())
}

fn write(dir: &Path, name: &str, r: Recording) -> PathBuf {
    let mut options = Options::default();
    options.level = 3;
    let path = dir.join(name);
    fs::write(&path, encode(r, &options).unwrap()).unwrap();
    path
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

/// Each source's origin and alignment in the recording at `path`.
fn origins(path: &Path) -> Vec<(i64, Option<i64>)> {
    let header = Footer::parse_file(&fs::read(path).unwrap()).unwrap().header;
    header.sources.iter().map(|s| (s.origin, s.align)).collect()
}

/// Three runs of the marker line, at 96 MHz, 500 MHz and 3 MHz, each naming it otherwise: `DIO3`,
/// `digital 3.0` and `M:0`. Their pulses are at 1,250, 2,751 and 1,650.
fn runs(dir: &Path) -> [PathBuf; 3] {
    [
        write(dir, "a.tickwave", marker_run("DIO3", 96_000_000, 1_250)),
        write(
            dir,
            "b.tickwave",
            marker_run("digital 3.0", 500_000_000, 2_751),
        ),
        write(dir, "c.tickwave", marker_run("M:0", 3_000_000, 1_650)),
    ]
}

#[test]
fn an_inputs_own_anchor_wins_over_every_inputs_and_the_merge_verifies() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, c] = runs(dir.path());
    let m = dir.path().join("m.tickwave");
    let (ok, _, err) = tickwave(&[
        "merge",
        s(&a),
        s(&b),
        s(&c),
        "-o",
        s(&m),
        "--level",
        "3",
        "--anchor",
        "DIO3:rise@1221",
        "--anchor",
        "2=digital 3.0:rise@5.49us",
        "--anchor",
        "3=M:0:rise@1630",
    ]);
    assert!(ok, "{err}");
    // At 12 GHz, 125, 24 and 4,000 merged ticks a tick: a's pulse at 156,250, b's at 66,024 and
    // c's at 6,600,000. b moves by 90,226, and c 6,443,750 earlier, which starts the recording.
    assert_eq!(
        origins(&m),
        [
            (6_443_750, None),
            (6_533_976, Some(90_226)),
            (0, Some(-6_443_750))
        ]
    );
    let against = ["--against", s(&a), "--against", s(&b), "--against", s(&c)];
    let (ok, _, err) = tickwave(&[&["verify", s(&m)][..], &against].concat());
    assert!(ok, "{err}");
}

#[test]
fn an_anchor_that_cant_be_given_is_refused_before_the_merge() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, c] = runs(dir.path());
    let m = dir.path().join("m.tickwave");
    let merge = |anchors: &[&str]| {
        let args = [&["merge", s(&a), s(&b), s(&c), "-o", s(&m)][..], anchors].concat();
        let (ok, _, err) = tickwave(&args);
        assert!(!ok, "{anchors:?}");
        err
    };
    for (anchors, said) in [
        (
            &["--anchor", "4=DIO3:rise"][..],
            "--anchor 4=DIO3:rise: there are 3 inputs".to_owned(),
        ),
        (
            &["--anchor", "2=@one", "--anchor", "2=@two"],
            "input 2 is given an anchor twice".into(),
        ),
        (
            &["--anchor", "DIO3:rise", "--anchor", "DIO3:fall"],
            "every input is given an anchor twice".into(),
        ),
        (
            &["--anchor", "0=DIO3:rise"],
            "\"0=DIO3:rise\": inputs are counted from 1".into(),
        ),
        (
            &["--anchor", "@"],
            "\"@\": an annotation's anchor is @<id>".into(),
        ),
        (
            &["--anchor", "DIO3"],
            "\"DIO3\": an edge is <channel>:rise or <channel>:fall, then @<time> where it has one"
                .into(),
        ),
        (
            &["--anchor", "DIO3:rise", "--align", "2=5"],
            "input 2 (b) is given an anchor and an alignment, which each place it".into(),
        ),
        (
            &["--anchor", "2=digital 3.0:rise"],
            "input 2 (b) is given an anchor, and input 1 none".into(),
        ),
        (
            &["--anchor", "DIO3:rise"],
            "input 2 (b): its anchor DIO3:rise: it has no channel \"DIO3\"; it has [\"digital 3.0\"]"
                .into(),
        ),
        (
            &["--anchor", "1=DIO3:rise", "--anchor", "2=@boot"],
            format!(
                "input 2 (b): its anchor @boot: it bundles no sidecar, and has none beside it, {}",
                dir.path().join("b.annotations.toml").display()
            ),
        ),
    ] {
        let err = merge(anchors);
        assert!(err.contains(&said), "{anchors:?}: {err}");
    }
    assert!(!m.exists());
}

/// The chart fixture's recording and its sidecar, copied into `dir`, under the names its sidecar
/// checks.
fn clock(dir: &Path) -> PathBuf {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/charts");
    fs::create_dir_all(dir).unwrap();
    for name in ["clock.tickwave", "clock.annotations.toml"] {
        fs::copy(fixtures.join(name), dir.join(name)).unwrap();
    }
    dir.join("clock.tickwave")
}

#[test]
fn an_annotation_anchor_is_resolved_as_annotations_check_resolves_it() {
    let dir = tempfile::tempdir().unwrap();
    let (one, two) = (
        clock(&dir.path().join("one")),
        clock(&dir.path().join("two")),
    );
    let m = dir.path().join("m.tickwave");
    let merge = |anchors: &[&str], inputs: &[&Path]| {
        let mut args = vec!["merge"];
        args.extend(inputs.iter().map(|p| s(p)));
        args.extend(["-o", s(&m), "--level", "3"]);
        args.extend(anchors);
        tickwave(&args)
    };
    // Each an alias of a decoded item: asked-10 at 1,000, and session-25 at 4,001,000, so the
    // second moves 4,000,000 earlier. Neither recording holds a decode record: each is decoded
    // around, and says so once.
    let (ok, _, err) = merge(
        &["--anchor", "1=@asked-10", "--anchor", "2=@session-25"],
        &[&one, &two],
    );
    assert!(ok, "{err}");
    assert_eq!(err.matches("no decode record").count(), 2, "{err}");
    assert_eq!(origins(&m), [(4_000_000, None), (0, Some(-4_000_000))]);
    // Written by hand, at 4.001 ms in both.
    let (ok, _, err) = merge(&["--anchor", "@by-hand"], &[&one, &two]);
    assert!(ok, "{err}");
    assert_eq!(origins(&m), [(0, None), (0, None)]);
    // A generator's line, by its full id.
    let three = clock(&dir.path().join("three"));
    let id = &Footer::parse_file(&fs::read(&three).unwrap())
        .unwrap()
        .header
        .content_id;
    fs::write(
        three.with_file_name("clock.annotations.toml"),
        format!(
            "format = \"tickwave-annotations/1\"\nrecording = \"clock.tickwave\"\nrecording_id = \
             \"{id}\"\ninclude = [\"clock.marks.jsonl\"]\n"
        ),
    )
    .unwrap();
    fs::write(
        three.with_file_name("clock.marks.jsonl"),
        format!(
            "{{\"format\": \"tickwave-annotations/1\", \"source\": \"marks\", \"recording_id\": \
             \"{id}\"}}\n{{\"id\": \"boot\", \"start\": 3001000}}\n"
        ),
    )
    .unwrap();
    let (ok, _, err) = merge(
        &["--anchor", "1=@asked-10", "--anchor", "2=@marks/boot"],
        &[&one, &three],
    );
    assert!(ok, "{err}");
    assert_eq!(origins(&m), [(3_000_000, None), (0, Some(-3_000_000))]);
    // A sidecar the recording bundles, and none beside it: asked-20 at 2,001,000.
    let bundled = dir.path().join("bundled.tickwave");
    let (ok, _, err) = tickwave(&[
        "bundle",
        s(&one),
        s(&one.with_file_name("clock.annotations.toml")),
        "-o",
        s(&bundled),
    ]);
    assert!(ok, "{err}");
    let (ok, _, err) = merge(
        &["--anchor", "1=@asked-10", "--anchor", "2=@asked-20"],
        &[&one, &bundled],
    );
    assert!(ok, "{err}");
    assert_eq!(origins(&m), [(2_000_000, None), (0, Some(-2_000_000))]);
    // An id the sidecar doesn't hold.
    let (ok, _, err) = merge(
        &["--anchor", "1=@asked-10", "--anchor", "2=@nope"],
        &[&one, &two],
    );
    assert!(!ok);
    let said = format!(
        "input 2 (clock): its anchor @nope: {} has no annotation \"nope\"",
        two.with_file_name("clock.annotations.toml").display()
    );
    assert!(err.contains(&said), "{err}");
}

/// A run of the rails: I in A, V in `v_unit` where it has one, and P their product, each beside a
/// digital marker M.
fn rails(v_unit: Option<&str>) -> Recording {
    let mut channels = vec![analog("I", "A"), digital("M", vec![10, 20], 100)];
    let mut derived = Vec::new();
    if let Some(unit) = v_unit {
        channels.insert(1, analog("V", unit));
        derived.push(Derived::multiply("P", "W", "V", "I"));
    }
    recording(1_000_000, 100, channels, derived)
}

#[test]
fn overlay_writes_a_new_sidecar_of_the_analog_and_derived_channels_the_inputs_share() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(dir.path(), "a.tickwave", rails(Some("V")));
    let b = write(dir.path(), "b.tickwave", rails(Some("mV")));
    let c = write(dir.path(), "c.tickwave", rails(None));
    let m = dir.path().join("m.tickwave");
    let sidecar = dir.path().join("m.annotations.toml");
    let merge = || {
        tickwave(&[
            "merge",
            s(&a),
            s(&b),
            s(&c),
            "-o",
            s(&m),
            "--level",
            "3",
            "--overlay",
        ])
    };
    let (ok, _, err) = merge();
    assert!(ok, "{err}");
    let id = Footer::parse_file(&fs::read(&m).unwrap())
        .unwrap()
        .header
        .content_id;
    // M is digital in each, which no overlay holds; V is in V in one input and mV in the other.
    assert_eq!(
        fs::read_to_string(&sidecar).unwrap(),
        format!(
            "format = \"tickwave-annotations/1.2\"\nrecording_id = \"{id}\"\n\n\
             [[overlay]]\nlabel = \"I\"\nscale = \"shared\"\ntraces = [\n  {{ channel = \"I\" }},\n  \
             {{ channel = \"b/I\" }},\n  {{ channel = \"c/I\" }},\n]\n\n\
             [[overlay]]\nlabel = \"V\"\nscale = \"own\"\ntraces = [\n  {{ channel = \"V\" }},\n  \
             {{ channel = \"b/V\" }},\n]\n\n\
             [[overlay]]\nlabel = \"P\"\nscale = \"shared\"\ntraces = [\n  {{ channel = \"P\" }},\n  \
             {{ channel = \"b/P\" }},\n]\n"
        )
    );
    let (ok, _, err) = tickwave(&["annotations", "check", s(&m), s(&sidecar)]);
    assert!(ok, "{err}");
    // A second merge to the same place refuses before it writes anything.
    fs::remove_file(&m).unwrap();
    let (ok, _, err) = merge();
    assert!(!ok);
    assert!(
        err.contains(&format!(
            "{} is there already, and --overlay writes the merged recording's sidecar beside it",
            sidecar.display()
        )),
        "{err}"
    );
    assert!(!m.exists());
    // Refused before the merge looks at anything: an anchor it would refuse isn't looked for.
    let (ok, _, err) = tickwave(&[
        "merge",
        s(&a),
        s(&b),
        s(&c),
        "-o",
        s(&m),
        "--overlay",
        "--anchor",
        "NOPE:rise",
    ]);
    assert!(
        !ok && err.contains("is there already") && !err.contains("NOPE"),
        "{err}"
    );
    // Inputs that share only a digital channel's name: no sidecar.
    fs::remove_file(&sidecar).unwrap();
    let (ok, _, err) = tickwave(&[
        "merge",
        s(&write(
            dir.path(),
            "d.tickwave",
            marker_run("M", 1_000_000, 1_250),
        )),
        s(&write(
            dir.path(),
            "e.tickwave",
            marker_run("M", 1_000_000, 1_350),
        )),
        "-o",
        s(&m),
        "--overlay",
    ]);
    assert!(ok, "{err}");
    assert!(
        err.contains("so no overlay is written, and the sidecar is bundled"),
        "{err}"
    );
    assert!(m.exists() && !sidecar.exists());
}

#[test]
fn an_overlay_past_the_fourth_trace_dashes_and_a_sidecar_holds_64() {
    let dir = tempfile::tempdir().unwrap();
    let m = dir.path().join("m.tickwave");
    let sidecar = dir.path().join("m.annotations.toml");
    let five: Vec<PathBuf> = (0..5)
        .map(|n| write(dir.path(), &format!("r{n}.tickwave"), rails(None)))
        .collect();
    let mut args = vec!["merge"];
    args.extend(five.iter().map(|p| s(p)));
    args.extend(["-o", s(&m), "--level", "3", "--overlay"]);
    let (ok, _, err) = tickwave(&args);
    assert!(ok, "{err}");
    let text = fs::read_to_string(&sidecar).unwrap();
    assert!(
        text.contains(
            "traces = [\n  { channel = \"I\" },\n  { channel = \"r1/I\" },\n  { channel = \
             \"r2/I\" },\n  { channel = \"r3/I\" },\n  { channel = \"r4/I\", dash = [1, 2] },\n]\n"
        ),
        "{text}"
    );
    let (ok, _, err) = tickwave(&["annotations", "check", s(&m), s(&sidecar)]);
    assert!(ok, "{err}");
    // 65 names two inputs share: the first 64 are overlaid.
    fs::remove_file(&sidecar).unwrap();
    let many = || {
        let channels = (0..65).map(|n| analog(&format!("A{n}"), "V")).collect();
        recording(1_000_000, 100, channels, Vec::new())
    };
    let (ok, _, err) = tickwave(&[
        "merge",
        s(&write(dir.path(), "x.tickwave", many())),
        s(&write(dir.path(), "y.tickwave", many())),
        "-o",
        s(&m),
        "--level",
        "3",
        "--overlay",
    ]);
    assert!(ok, "{err}");
    assert!(
        err.contains("the inputs share 65 names, and a sidecar holds 64 overlays at most"),
        "{err}"
    );
    let text = fs::read_to_string(&sidecar).unwrap();
    assert_eq!(text.matches("[[overlay]]").count(), 64);
    assert!(text.contains("label = \"A63\"") && !text.contains("\"A64\""));
    let (ok, _, err) = tickwave(&["annotations", "check", s(&m), s(&sidecar)]);
    assert!(ok, "{err}");
}

/// A sidecar beside the recording at `path`: generator `marks`, with one line at `start`, on
/// every channel.
fn marks(path: &Path, start: i64) {
    let id = Footer::parse_file(&fs::read(path).unwrap())
        .unwrap()
        .header
        .content_id;
    let stem = path.file_stem().unwrap().to_str().unwrap();
    fs::write(
        path.with_file_name(format!("{stem}.annotations.toml")),
        format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = \
             [\"{stem}.marks.jsonl\"]\n"
        ),
    )
    .unwrap();
    fs::write(
        path.with_file_name(format!("{stem}.marks.jsonl")),
        format!(
            "{{\"format\": \"tickwave-annotations/1\", \"source\": \"marks\", \"recording_id\": \
             \"{id}\"}}\n{{\"id\": \"at/{start}\", \"start\": {start}}}\n"
        ),
    )
    .unwrap();
}

#[test]
fn overlay_puts_the_whole_sidecar_with_the_carried_annotations_beside_the_merge() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(dir.path(), "a.tickwave", rails(Some("V")));
    let b = write(dir.path(), "b.tickwave", rails(Some("V")));
    marks(&a, 10);
    marks(&b, 20);
    let m = dir.path().join("m.tickwave");
    let beside = |name: &str| dir.path().join(name);
    let merge = |inputs: &[&Path]| {
        let mut args = vec!["merge"];
        args.extend(inputs.iter().map(|p| s(p)));
        args.extend(["-o", s(&m), "--level", "3", "--overlay"]);
        tickwave(&args)
    };
    let (ok, _, err) = merge(&[&a, &b]);
    assert!(ok, "{err}");
    // The merged recording bundles nothing: its sidecar is beside it, the second input's
    // generator named after its stem.
    let footer = Footer::parse_file(&fs::read(&m).unwrap()).unwrap();
    assert!(footer.bundle.is_none());
    let hand = beside("m.annotations.toml");
    for name in ["m.marks.jsonl", "m.b-marks.jsonl"] {
        assert!(beside(name).exists(), "{name}");
    }
    let (ok, _, err) = tickwave(&["annotations", "check", s(&m), s(&hand)]);
    assert!(ok, "{err}");
    // Read as a view reads it: both inputs' annotations, and the overlays of I, V and P.
    let text = |name: &str| fs::read_to_string(beside(name)).unwrap();
    let (jsonl, b_jsonl) = (text("m.marks.jsonl"), text("m.b-marks.jsonl"));
    let included = [
        Included {
            name: "m.marks.jsonl",
            text: &jsonl,
        },
        Included {
            name: "m.b-marks.jsonl",
            text: &b_jsonl,
        },
    ];
    let rec = View::open(Arc::new(fs::File::open(&m).unwrap()), Cache::new(64 << 20))
        .unwrap()
        .with_sidecar(&text("m.annotations.toml"), &included)
        .unwrap();
    assert_eq!(rec.marker_count(), 2);
    let labels: Vec<Option<String>> = (rec.overlays().unwrap().iter())
        .map(|o| o.label().map(str::to_owned))
        .collect();
    assert_eq!(
        labels,
        [Some("I".into()), Some("V".into()), Some("P".into())]
    );
    // A generator file already where one would go: refused, and nothing left behind.
    for name in ["m.tickwave", "m.annotations.toml", "m.b-marks.jsonl"] {
        fs::remove_file(beside(name)).unwrap();
    }
    fs::write(beside("m.marks.jsonl"), "kept").unwrap();
    let (ok, _, err) = merge(&[&a, &b]);
    assert!(!ok);
    let said = format!(
        "{} is there already, and --overlay writes the merged recording's sidecar beside it",
        beside("m.marks.jsonl").display()
    );
    assert!(err.contains(&said), "{err}");
    for name in [
        "m.tickwave",
        "m.tickwave.partial",
        "m.annotations.toml",
        "m.b-marks.jsonl",
    ] {
        assert!(!beside(name).exists(), "{name}");
    }
    assert_eq!(text("m.marks.jsonl"), "kept");
    // No name shared but a digital one's: the carried annotations are bundled, as without
    // --overlay.
    fs::remove_file(beside("m.marks.jsonl")).unwrap();
    let d = write(dir.path(), "d.tickwave", marker_run("M", 1_000_000, 1_250));
    let e = write(dir.path(), "e.tickwave", marker_run("M", 1_000_000, 1_350));
    marks(&d, 30);
    marks(&e, 40);
    let (ok, _, err) = merge(&[&d, &e]);
    assert!(ok, "{err}");
    assert!(
        err.contains("so no overlay is written, and the sidecar is bundled"),
        "{err}"
    );
    let bundled = Footer::parse_file(&fs::read(&m).unwrap())
        .unwrap()
        .read_sidecar(from_memory(&fs::read(&m).unwrap()))
        .unwrap()
        .expect("bundled");
    assert_eq!(
        bundled.files.keys().collect::<Vec<_>>(),
        ["m.annotations.toml", "m.e-marks.jsonl", "m.marks.jsonl"]
    );
    for name in ["m.annotations.toml", "m.marks.jsonl", "m.e-marks.jsonl"] {
        assert!(!beside(name).exists(), "{name}");
    }
}
