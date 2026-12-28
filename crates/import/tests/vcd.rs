mod common;

use std::collections::HashSet;

use common::{Oracle, drain, testdata};
use escapement_tickwave_format::model::{ChannelData, Ratio, Recording};
use escapement_tickwave_import::sigrok;
use escapement_tickwave_import::vcd::{self, Dump, Import, Skipped, Take};

/// sigrok-cli's VCD of each fixture, read by this reader, against the `.sr` read by the sigrok
/// reader and against sigrok-cli's own reading. sigrok-cli writes a time of
/// `round(sample / samplerate × timescale)`, so a VCD tick is that, not a sample number.
#[test]
fn sigrok_cli_vcd_matches_sr() {
    for (name, vcd_rate) in [
        ("marker", 1_000),
        ("markers-1000", 1_000),
        ("demo-mixed", 10_000_000),
        ("demo-logic", 10_000_000),
    ] {
        let oracle = Oracle::load(name);
        let to_vcd = |sample: i64| {
            let (num, den) = (sample as i128 * vcd_rate as i128, oracle.samplerate as i128);
            ((2 * num + den) / (2 * den)) as i64
        };
        let import = vcd::read(&testdata(&format!("{name}.vcd"))).unwrap();
        assert!(import.skipped.is_empty(), "{name}: {:?}", import.skipped);
        assert_eq!(
            import.recording.timebase,
            Ratio::integer(vcd_rate).unwrap(),
            "{name}"
        );
        assert_eq!(
            import.recording.length,
            to_vcd(oracle.logic_samples),
            "{name}"
        );
        assert_eq!(import.recording.sources[0].begin_s, Some(0.0));
        let from_vcd = drain(import.recording).digital;
        let from_sr = drain(
            sigrok::read(&testdata(&format!("{name}.sr")))
                .unwrap()
                .recording,
        )
        .digital;
        assert_eq!(from_vcd.len(), oracle.digital.len(), "{name}");
        for ((vcd_name, initial, end, edges), (sr_name, sr_initial, sr_end, sr_edges)) in
            from_vcd.iter().zip(&from_sr)
        {
            assert_eq!(*vcd_name, format!("libsigrok.{sr_name}"));
            assert_eq!(initial, sr_initial, "{vcd_name}");
            assert_eq!(*end, to_vcd(*sr_end), "{vcd_name}");
            let mapped: Vec<i64> = sr_edges.iter().map(|&e| to_vcd(e)).collect();
            assert_eq!(*edges, mapped, "{name} {vcd_name}: against the .sr");
        }
        for ((vcd_name, _, _, edges), (_, _, oracle_edges)) in from_vcd.iter().zip(&oracle.digital)
        {
            let mapped: Vec<i64> = oracle_edges.iter().map(|&e| to_vcd(e)).collect();
            assert_eq!(
                *edges, mapped,
                "{name} {vcd_name}: against sigrok-cli -O bits"
            );
        }
    }
}

fn read(text: &str) -> Import {
    vcd::read_from(text.as_bytes(), "test.vcd").unwrap()
}

fn error(text: &str) -> String {
    match vcd::read_from(text.as_bytes(), "test.vcd") {
        Ok(_) => panic!("accepted"),
        Err(e) => e.to_string(),
    }
}

fn header(timescale: &str, vars: &str) -> String {
    format!(
        "$timescale {timescale} $end\n$scope module top $end\n{vars}$upscope $end\n$enddefinitions $end\n"
    )
}

const TWO: &str = "$var wire 1 ! a $end\n$var reg 1 \" b $end\n";

fn digital(import: Import) -> Vec<(String, bool, i64, Vec<i64>)> {
    drain(import.recording).digital
}

#[test]
fn timescales() {
    for (timescale, ratio) in [
        ("1 ns", Ratio::new(1_000_000_000, 1).unwrap()),
        ("10 ps", Ratio::new(100_000_000_000, 1).unwrap()),
        ("100 us", Ratio::new(10_000, 1).unwrap()),
        ("1 s", Ratio::new(1, 1).unwrap()),
        ("100 s", Ratio::new(1, 100).unwrap()),
        ("10fs", Ratio::new(100_000_000_000_000, 1).unwrap()),
    ] {
        let import = read(&format!("{}#0 0! 1\"\n#5\n", header(timescale, TWO)));
        assert_eq!(import.recording.timebase, ratio, "{timescale}");
    }
    assert!(
        error("$scope module top $end\n$upscope $end\n$enddefinitions $end\n#0\n")
            .contains("no $timescale")
    );
}

#[test]
fn edges_and_collapse() {
    let text = format!(
        "{}#0 0! 1\"\n#3 1!\n#7 0! 1! 0!\n#9 1! 0\" 1\"\n#12 0!\n#20\n",
        header("1 ns", TWO)
    );
    // a: 0, up at 3, three changes at 7 net down, up at 9, down at 12. b: 1, unchanged.
    assert_eq!(
        digital(read(&text)),
        [
            ("top.a".to_owned(), false, 20, vec![3, 7, 9, 12]),
            ("top.b".to_owned(), true, 20, vec![]),
        ]
    );
}

fn skipped(name: &str, reason: &str) -> Skipped {
    Skipped {
        name: name.to_owned(),
        reason: reason.to_owned(),
    }
}

/// Each digital channel's name, initial level, end, edges and gaps.
type Known = (String, bool, i64, Vec<i64>, Vec<(i64, i64, bool)>);

fn known(recording: Recording) -> Vec<Known> {
    (recording.channels.into_iter())
        .map(|c| {
            let ChannelData::Digital(d) = c.data else {
                panic!("a VCD has no analog channel")
            };
            let edges: Vec<i64> = d.edges.collect();
            assert_eq!(d.count, edges.len() as u64, "{}", c.name);
            let gaps = d.gaps.into_iter().map(Into::into).collect();
            (c.name, d.initial, d.end, edges, gaps)
        })
        .collect()
}

#[test]
fn x_and_z_are_gaps() {
    let vars = format!("{TWO}$var wire 1 # c $end\n$var wire 1 $ d $end\n");
    let text = format!(
        "{}#0 x! 0! x\" $dumpvars 1# z# 0$ $end\n#4 1\"\n#5 0\"\n#6 z$\n#7 x$\n\
         #8 0$ 1! x\"\n#9 1$\n#10\n",
        header("1 ns", &vars)
    );
    let import = read(&text);
    assert_eq!(import.skipped, [skipped("top.c", "never 0 or 1")]);
    assert_eq!(
        known(import.recording),
        [
            // The x collapses into the 0 at the same time.
            ("top.a".to_owned(), false, 10, vec![8], vec![]),
            // Unknown to 4, and from 8 on: known no further.
            ("top.b".to_owned(), false, 8, vec![5], vec![(0, 4, true)]),
            // z, then x: one span not known. The level after it is the gap's own.
            ("top.d".to_owned(), false, 10, vec![9], vec![(6, 8, false)]),
        ]
    );
}

/// VHDL's nine values, as GHDL writes them: L and H are weak drives of 0 and 1, and U, W and - are
/// no level.
#[test]
fn vhdl_values() {
    let text = format!(
        "{}#0 U! H\"\n#3 L!\n#5 1!\n#6 W!\n#8 h!\n#9 -!\n#10 l!\n#11 L\"\n#20\n",
        header("1 fs", TWO)
    );
    assert_eq!(
        known(read(&text).recording),
        [
            (
                "top.a".to_owned(),
                false,
                20,
                vec![5],
                vec![(0, 3, false), (6, 8, true), (9, 10, false)]
            ),
            ("top.b".to_owned(), true, 20, vec![11], vec![]),
        ]
    );
}

/// The gaps go through a conversion and match the source again.
#[test]
fn a_conversion_keeps_the_gaps() {
    use escapement_tickwave_format::verify::verify;
    use escapement_tickwave_import::convert::{Pass, Progress, Settings, Step, convert};
    struct Quiet;
    impl Progress for Quiet {
        fn start(&self, _: Pass<'_>, _: u64) -> Step {
            std::sync::Arc::new(|_| {})
        }
    }
    let mut text = header("1 ns", TWO);
    for t in 0..30_000 {
        let level = ["0", "x", "1", "z", "z", "1", "0"][t % 7];
        text.push_str(&format!("#{t} {level}! {}\"\n", t % 2));
    }
    let open = || Ok(read(&text).recording);
    let mut out = std::io::Cursor::new(Vec::new());
    convert(&open, &Settings::default(), &Quiet, &mut out).unwrap();
    verify(&out.get_ref()[..], open().unwrap()).unwrap();

    let none = || Ok(read(&format!("{}#0 x!\n#5\n", header("1 ns", TWO))).recording);
    let Err(err) = convert(&none, &Settings::default(), &Quiet, &mut out) else {
        panic!("a recording of no channels")
    };
    assert_eq!(err.to_string(), "the source has no channel to convert");
}

#[test]
fn late_values_and_offsets() {
    // Values before the first timestamp happen at time 0; b first gets a value at 15.
    let text = format!("{}0!\n#10 1!\n#15 1\"\n#30\n", header("1 us", TWO));
    let import = read(&text);
    assert_eq!(import.skipped, []);
    assert_eq!(import.recording.length, 30);
    assert_eq!(
        known(import.recording),
        [
            ("top.a".to_owned(), false, 30, vec![10], vec![]),
            ("top.b".to_owned(), false, 30, vec![], vec![(0, 15, true)]),
        ]
    );

    // A dump starting at 100 starts tick 0 there.
    let text = format!("{}#100 1! 1\"\n#110 0!\n#130\n", header("10 ns", TWO));
    let import = read(&text);
    assert_eq!(import.recording.length, 30);
    let begin = import.recording.sources[0].begin_s.unwrap();
    assert!((begin - 1e-6).abs() < 1e-20, "{begin}");
    assert_eq!(import.recording.sources[0].extra["start time"], "100");
    assert_eq!(digital(import)[0], ("top.a".to_owned(), true, 30, vec![10]));

    let text = format!("{}#0 1!\n", header("1 ns", TWO));
    assert_eq!(
        read(&text).skipped,
        [skipped("top.b", "never given a value")]
    );
}

#[test]
fn a_bus_is_a_channel_for_each_bit() {
    let vars = "$var wire 4 # up [0:3] $end\n$var reg 3 % down[5:3] $end\n\
                $var logic 2 & bare $end\n$var reg 3 ( odd [1:0] $end\n\
                $var wire 4 ) dead [3:0] $end\n$var wire 1 ' bit [3] $end\n";
    let text = format!(
        "{}#0 b0011 # b1 % bx1 & bz ( bx ) 1'\n#2 bz1 % b1 & b10z (\n#4 b1011 # 1%\n#6\n",
        header("1 ns", vars)
    );
    let import = read(&text);
    assert_eq!(
        import.skipped,
        [
            skipped("top.odd[1:0][0]", "never 0 or 1"),
            // Every bit of a bus is one line where none is ever known.
            skipped("top.dead[3:0]", "never 0 or 1"),
        ]
    );
    let bit = |name: &str, initial, end, edges: &[i64], gaps: &[(i64, i64, bool)]| {
        (
            format!("top.{name}"),
            initial,
            end,
            edges.to_vec(),
            gaps.to_vec(),
        )
    };
    assert_eq!(
        known(import.recording),
        [
            bit("up[0]", false, 6, &[4], &[]),
            bit("up[1]", false, 6, &[], &[]),
            bit("up[2]", true, 6, &[], &[]),
            bit("up[3]", true, 6, &[], &[]),
            // A shorter value is extended: with 0 past a 0 or a 1, and with z or x past itself.
            bit("down[5]", false, 6, &[], &[(2, 4, false)]),
            bit("down[4]", false, 6, &[], &[(2, 4, false)]),
            bit("down[3]", true, 6, &[], &[]),
            bit("bare[1]", false, 6, &[], &[(0, 2, false)]),
            bit("bare[0]", true, 6, &[], &[]),
            // A range that isn't of its size says nothing of its bits' numbers.
            bit("odd[1:0][2]", false, 6, &[], &[(0, 2, true)]),
            bit("odd[1:0][1]", false, 6, &[], &[(0, 2, false)]),
            bit("bit[3]", true, 6, &[], &[]),
        ]
    );
}

#[test]
fn what_is_no_net_or_reg_is_skipped() {
    let vars = "$var real 64 % volts $end\n$var integer 32 & count $end\n\
                $var string 1 # state $end\n$var wire 1025 - wide $end\n\
                $var wire 2 ! other $end\n\
                $scope module inner $end\n$var wire 1 ( deep $end\n$var wire 1 ! alias $end\n\
                $upscope $end\n";
    let text = format!(
        "{}#0 0! 1( r1.5 % b0 & s # b0 -\n#2 1! r2.25 % sidle #\n#4\n",
        header("1 ns", &format!("{TWO}{vars}"))
    );
    let import = read(&text);
    let reasons: Vec<_> = (import.skipped.iter())
        .map(|s| (s.name.as_str(), s.reason.split([':', ',']).next().unwrap()))
        .collect();
    assert_eq!(
        reasons,
        [
            ("top.volts", "real"),
            ("top.count", "integer"),
            ("top.state", "string"),
            ("top.wide", "1025 bits wide"),
            ("top.other", "2 bits wide"),
            ("top.b", "never given a value"),
        ]
    );
    assert_eq!(
        digital(import),
        [
            ("top.a".to_owned(), false, 4, vec![2]),
            ("top.inner.deep".to_owned(), true, 4, vec![]),
            ("top.inner.alias".to_owned(), false, 4, vec![2]),
        ]
    );
}

/// What tools write past the standard: GTKWave's attributes and its scope and variable types,
/// sigrok's channel names with blanks in them, and a header in another encoding.
#[test]
fn what_tools_write_is_read() {
    let mut text = b"$date 24. Dez, K\xf6ln $end $version \n\tGHDL v0 $end\n$timescale\n 100ps\n\
        $end\n$attrbegin misc 07 st 2 idle run 0 1 1 $end\n\
        $scope vhdl_architecture my$end_unit $end\n$var wire 1 ! CS 1 $end\n\
        $var logic 1 long-id \\a+b[2] $end\n$var wire 1 \" clk [0:0] $end\n$upscope $end\n\
        $enddefinitions $end\n"
        .to_vec();
    text.extend_from_slice(b"#0\n$dumpvars\n0!\n1long-id\nb0 \"\n$end\n#7\n1!\n#9\n");
    let import = vcd::read_from(&text[..], "x.vcd").unwrap();
    let source = &import.recording.sources[0];
    assert_eq!(source.software.as_deref(), Some("GHDL v0"));
    assert_eq!(source.extra["date"], "24. Dez, K\u{fffd}ln");
    assert_eq!(source.extra["timescale"], "100 ps");
    let names: Vec<_> = digital(import).into_iter().map(|c| (c.0, c.3)).collect();
    let name = |n: &str| format!("my$end_unit.{n}");
    assert_eq!(
        names,
        [
            (name("CS 1"), vec![7]),
            (name("\\a+b[2]"), vec![]),
            (name("clk[0:0]"), vec![]),
        ]
    );
}

/// The channels named are read alone, and are what a read of every channel gives for them, to the
/// dump's length.
#[test]
fn a_read_of_named_channels_gives_those() {
    let vars = format!("{TWO}$var wire 8 # bus [7:0] $end\n$var wire 8 # again [7:0] $end\n");
    let text = format!(
        "{}#0 0! b0 #\n#3 b101 #\n#5 1! x\"\n#7 b100 #\n#9 1\"\n",
        header("1 ns", &vars)
    );
    let every = known(read(&text).recording);
    let wanted = HashSet::from([
        "top.bus[2]",
        "top.bus[0]",
        "top.again[0]",
        "top.b",
        "top.no",
    ]);
    let dump = Dump::read(text.as_bytes(), "test.vcd", Take::Named(&wanted)).unwrap();
    assert_eq!(dump.recording().length, 10);
    for _ in 0..2 {
        let named = known(dump.recording());
        let of_every: Vec<_> = (every.iter())
            .filter(|c| wanted.contains(c.0.as_str()))
            .cloned()
            .collect();
        assert_eq!(named, of_every);
        assert_eq!(named.len(), 4);
    }
    let counts = Dump::read(text.as_bytes(), "test.vcd", Take::Counts).unwrap();
    let counts: Vec<_> = (counts.channels())
        .map(|(name, count)| (name.to_owned(), count))
        .collect();
    let of_every: Vec<_> = (every.iter())
        .map(|c| (c.0.clone(), c.3.len() as u64))
        .collect();
    assert_eq!(counts, of_every);
}

#[test]
fn refuses_malformed_dumps() {
    let h = header("1 ns", TWO);
    assert!(error(&format!("{h}#5 0!\n#3 1!\n")).contains("time 3 after time 5"));
    assert!(error(&format!("{h}#0 0#\n")).contains("undeclared id `#`"));
    assert!(error(&format!("{h}#0 b01 !\n")).contains("2-bit value for 1-bit id `!`"));
    assert!(error(&format!("{h}#0 r1.0 !\n")).contains("non-binary value"));
    assert!(error(&format!("{h}#0 $var wire 1 # c $end\n")).contains("after $enddefinitions"));
    let line = h.lines().count() + 4;
    let err = error(&format!("{h}#0 0!\n#1 1!\n#2\n0! q!\n"));
    assert!(err.contains(&format!("line {line}")), "{err}");
    assert!(error(&format!("{h}#0 $dumpports 0! $end\n")).contains("$dumpports after"));
    assert!(error(&format!("{h}#0 b2 !\n")).contains("'2' in a value"));
    assert!(error("$var wire 1 ! a $end\n$timescale 1 ks $end\n").contains("$timescale \"1 ks\""));
    // Cut off: a time or a value the file ends straight after may have lost its end.
    for cut in [
        "#0 0!\n#12",
        "#0 0!\n#3 1",
        "#0 0!\n#3 1!",
        "#0 $comment so",
    ] {
        let err = error(&format!("{h}{cut}"));
        assert!(err.contains("the file ends inside"), "{cut:?}: {err}");
    }
    let zero = header("0 ns", TWO);
    assert!(error(&format!("{zero}#0 0!\n")).contains("$timescale of 0"));
}

/// sigrok-cli's VCD of each of verge's exports, read here, against the `.sr` read by the sigrok
/// reader, edge for edge. Their rates are decades, so a VCD tick is a sample. The exports are
/// outside the repository: `TICKWAVE_MARKER_EVIDENCE` names a folder whose `hardware-final`,
/// `hardware`, `hardware-gui` and `shots` hold them.
#[test]
#[ignore = "reads exports outside the repository and runs sigrok-cli"]
fn verge_exports_through_sigrok_cli_vcd() {
    let root = common::outside("TICKWAVE_MARKER_EVIDENCE");
    let mut files = Vec::new();
    for dir in ["hardware-final", "hardware", "hardware-gui", "shots"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "sr") {
                files.push(path);
            }
        }
    }
    files.sort();
    let bar = indicatif::ProgressBar::new(files.len() as u64);
    for path in files {
        let label = path.strip_prefix(&root).unwrap().display().to_string();
        let out = std::process::Command::new("sigrok-cli")
            .args(["-i", path.to_str().unwrap(), "-O", "vcd"])
            .output()
            .expect("sigrok-cli runs");
        // sigrok-cli writes analog samples into the VCD as text lines, which are not VCD.
        let text: String = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .filter(|line| !line.ends_with(" V DC"))
            .map(|line| format!("{line}\n"))
            .collect();
        let import = vcd::read_from(text.as_bytes(), "x.vcd").unwrap();
        assert!(import.skipped.is_empty(), "{label}: {:?}", import.skipped);
        let sr = sigrok::read(&path).unwrap().recording;
        assert_eq!(import.recording.timebase, sr.timebase, "{label}");
        let from_vcd = drain(import.recording).digital;
        let from_sr = drain(sr).digital;
        assert_eq!(from_vcd.len(), from_sr.len(), "{label}");
        let mut edges = 0;
        for (v, s) in from_vcd.iter().zip(&from_sr) {
            assert_eq!(v.0, format!("libsigrok.{}", s.0), "{label}");
            assert_eq!((v.1, v.2, &v.3), (s.1, s.2, &s.3), "{label} {}", s.0);
            edges += v.3.len();
        }
        bar.suspend(|| println!("{label}: {} channels, {edges} edges agree", from_vcd.len()));
        bar.inc(1);
    }
    bar.finish_and_clear();
}

#[test]
fn a_change_at_the_last_timestamp_is_inside_the_capture() {
    let import = read(&format!("{}#0 0! 1\"\n#3 1!\n", header("1 ns", TWO)));
    assert_eq!(import.recording.length, 4);
    assert_eq!(
        digital(import),
        [
            ("top.a".to_owned(), false, 4, vec![3]),
            ("top.b".to_owned(), true, 4, vec![]),
        ]
    );
}

/// A header of scopes nested 100,000 deep: read without recursing for each, which overflowed the
/// stack, and the variable named by its whole path.
#[test]
fn a_deeply_nested_header_is_read_without_overflowing_the_stack() {
    const DEPTH: usize = 100_000;
    let mut text = String::from("$timescale 1 ns $end\n");
    text.push_str(&"$scope module s $end\n".repeat(DEPTH));
    text.push_str("$var wire 1 ! a $end\n");
    text.push_str(&"$upscope $end\n".repeat(DEPTH));
    text.push_str("$enddefinitions $end\n#0 0!\n#2 1!\n");
    let channels = digital(read(&text));
    assert_eq!(channels.len(), 1);
    let (name, _, _, edges) = &channels[0];
    assert_eq!(name.len(), 2 * DEPTH + 1);
    assert!(name.ends_with("s.a"), "{}", &name[name.len() - 8..]);
    assert_eq!(edges, &[2]);
}

/// A change at the last timestamp a u64 holds: one past it is the length, which a u64 no longer
/// holds, and the dump is refused, not added past it.
#[test]
fn a_change_at_the_last_u64_timestamp_is_refused() {
    let h = header("1 ns", TWO);
    let err = error(&format!("{h}#0 0! 0\"\n#18446744073709551615 1!\n"));
    assert!(
        err.contains("18446744073709551615 ticks and one past them is too long"),
        "{err}"
    );
}
