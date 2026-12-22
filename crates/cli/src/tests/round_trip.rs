//! Captures converted, merged, and the merge verified against them, each through its own command.

use super::*;
use crate::convert::convert;
use crate::convert::tests::{common, sigrok_at, vcd_at};
use crate::recording::read_footer;
use crate::verify::verify_file;

#[test]
fn a_merge_of_conversions_verifies_against_their_captures_and_their_recordings() {
    let dir = tempfile::tempdir().unwrap();
    let testdata = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import");
    let (logic, mixed) = (
        testdata.join("demo-logic.sr"),
        testdata.join("demo-mixed.vcd"),
    );
    let (a, b, m) = (
        dir.path().join("a.tickwave"),
        dir.path().join("b.tickwave"),
        dir.path().join("m.tickwave"),
    );
    // A conversion moved and cut, and one whole.
    let logic_session = sigrok_at(&logic);
    let common_a = common(&[
        "sigrok",
        "x.sr",
        "-o",
        "x",
        "--offset",
        "D0=-5",
        "--keep",
        "D1=10..100",
    ]);
    convert(&logic_session, &[], None, &a, &common_a).unwrap();
    let mixed_vcd = vcd_at(&mixed);
    convert(
        &mixed_vcd,
        &[],
        None,
        &b,
        &common(&["vcd", "x.vcd", "-o", "x"]),
    )
    .unwrap();
    let os = |s: &Path| s.as_os_str().to_owned();
    let arg = |s: &str| std::ffi::OsString::from(s);
    cli(&[
        &arg("merge"),
        &os(&a),
        &os(&b),
        &arg("-o"),
        &os(&m),
        &arg("--align"),
        &arg("2=100"),
    ])
    .unwrap();
    let (_, _, head) = read_footer(&m).unwrap();
    let h = &head.header;
    // 2.5 MHz and 10 MHz: an m of 4 and of 1. The conversion's source tick 0, 5 of its ticks
    // in, is 20 merged ticks in; the VCD's, aligned by 100, at 100.
    assert_eq!(
        h.timebase,
        escapement_tickwave_format::model::Ratio::integer(10_000_000).unwrap()
    );
    assert_eq!(
        h.sources
            .iter()
            .map(|s| (s.origin, s.align))
            .collect::<Vec<_>>(),
        [(20, None), (100, Some(100))]
    );
    let verify = |against: &[&Path]| {
        let mut args = vec![arg("verify"), os(&m)];
        for path in against {
            args.push(arg("--against"));
            args.push(os(path));
        }
        let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
        cli(&args)
    };
    // Against the captures themselves: the conversion's offset and cut fold into the merge's.
    verify(&[&logic, &mixed]).unwrap();
    verify(&[&a, &b]).unwrap();
    verify(&[&a, &mixed]).unwrap();
    // Swapped: the order check names both.
    let err = format!("{:#}", verify(&[&b, &a]).unwrap_err());
    assert!(
        err.ends_with(
            "input 1's source 0 is vcd [demo-mixed.vcd], its tick 0 at 0 s, but the merged \
             recording's source 0 is sigrok-sr [demo-logic.sr]: the recordings are given in \
             another order than the merge's, or another recording"
        ),
        "{err}"
    );
    // Tampered, in its declaration and its footer: an origin, an align, a kept span.
    let bytes = fs::read(&m).unwrap();
    let tampered = dir.path().join("t.tickwave");
    for (from, to, why) in [
        // The VCD's channels end at the length: a tick later, they pass it.
        (
            r#""origin":100,"align":100"#,
            r#""origin":101,"align":100"#,
            "channel libsigrok.D0 is kept from source tick 0 to 952381, which is empty or \
             maps outside the axis's 0 to 952481",
        ),
        (
            r#""origin":100,"align":100"#,
            r#""origin":100,"align":101"#,
            "the content id does not match the content",
        ),
        // A kept span the reader takes and the inputs rebuild: the id pins it.
        (
            r#""kept":[10,100]"#,
            r#""kept":[10,101]"#,
            "the content id does not match the content",
        ),
    ] {
        fs::write(&tampered, rewritten(&bytes, from, to)).unwrap();
        let args = [
            arg("verify"),
            os(&tampered),
            arg("--against"),
            os(&a),
            arg("--against"),
            os(&b),
        ];
        let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
        let err = format!("{:#}", cli(&args).unwrap_err());
        assert!(err.contains(why), "{to}: {err}");
    }
    // More recordings than the merged one has sources.
    let err = format!("{:#}", verify(&[&logic, &mixed, &mixed]).unwrap_err());
    assert!(
        err.ends_with("the recording has 2 sources, and the recordings before cover them"),
        "{err}"
    );
    // A recording of one source checks against a .tickwave too, as a merge of one.
    let args = [arg("verify"), os(&a), arg("--against"), os(&a)];
    let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
    cli(&args).unwrap();
    // Inputs count from 1: input 1's D1, renamed, and nothing else of it.
    let m2 = dir.path().join("m2.tickwave");
    cli(&[
        &arg("merge"),
        &os(&a),
        &os(&b),
        &arg("-o"),
        &os(&m2),
        &arg("--channel"),
        &arg("1:D1=clock"),
    ])
    .unwrap();
    let (_, _, head) = read_footer(&m2).unwrap();
    assert_eq!(head.header.channels[0].name, "clock");
    verify_file(&m2, &[a.clone(), b.clone()], 64 << 20).unwrap();
    assert_eq!(
        head.header
            .channels
            .iter()
            .filter(|c| c.source == 0)
            .count(),
        1
    );
    let err = cli(&[
        &arg("merge"),
        &os(&a),
        &os(&b),
        &arg("-o"),
        &os(&m2),
        &arg("--align"),
        &arg("2=1"),
        &arg("--align"),
        &arg("2=2"),
    ])
    .unwrap_err();
    assert_eq!(err.to_string(), "input 2 is given an alignment twice");
    for (flag, value) in [("--channel", "0:D1"), ("--align", "0=1")] {
        let parsed = Cli::try_parse_from([
            "tickwave",
            "merge",
            "a.tickwave",
            "b.tickwave",
            "-o",
            "m.tickwave",
            flag,
            value,
        ]);
        assert!(parsed.is_err(), "{flag} {value}");
    }
    // A merge takes two inputs at least.
    let one = Cli::try_parse_from(["tickwave", "merge", "a.tickwave", "-o", "m.tickwave"]);
    assert!(one.is_err());
}
