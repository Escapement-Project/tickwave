//! What the commands make of a sidecar with a decoder this tickwave lacks (ANNOTATIONS.md,
//! "Decoding"): its table is left out alone and named, and the rest gives what it gives without it.

use std::path::Path;

mod common;

use common::tickwave;

const SWD: &str = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
                   inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
const LACKING: &str = "[[decode]]\nid = \"later\"\ndecoder = \"a-later-one\"\nversion = 1\n\
                       inputs = { SCL = \"SWCLK\" }\n";
const WHY: &str = "decode \"later\" does not bind: later: no decoder a-later-one of major version 1; \
                   this tickwave has no decoder of that name";

fn alias(id: &str, citation: &str) -> String {
    format!(
        "[[annotation]]\nid = \"{id}\"\nref = \"{citation}\"\n\
         values = {{ asked = \"10 MHz\", got = \"9 V\" }}\n"
    )
}

/// A folder of identify-swd's recording, and `name`.annotations.toml of `body` for each of
/// `sidecars`, with `name`.tickwave a copy of the recording beside it.
fn case(sidecars: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let fixture = "../../web/fixtures/identify-swd.tickwave";
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join(fixture);
    for (name, body) in sidecars {
        let recording = dir.path().join(format!("{name}.tickwave"));
        std::fs::copy(&fixture, &recording).unwrap();
        let (_, info, _) = tickwave(&["info", "--json", recording.to_str().unwrap()]);
        let info: serde_json::Value = serde_json::from_str(&info).unwrap();
        let id = info["header"]["content_id"].as_str().unwrap();
        let head = format!("format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n");
        std::fs::write(
            dir.path().join(format!("{name}.annotations.toml")),
            head + body,
        )
        .unwrap();
    }
    dir
}

/// `tickwave` run in effect in `dir`: each of `args` that names a file there by its whole path.
fn run(dir: &Path, args: &[&str]) -> (bool, String, String) {
    let args: Vec<String> = (args.iter())
        .map(
            |a| match [".tickwave", ".toml"].iter().any(|e| a.ends_with(e)) {
                true => dir.join(a).to_str().unwrap().to_owned(),
                false => (*a).to_owned(),
            },
        )
        .collect();
    tickwave(&args.iter().map(String::as_str).collect::<Vec<_>>())
}

#[test]
fn render_and_decode_give_what_they_give_without_the_table() {
    let both = format!("{LACKING}{SWD}");
    let dir = case(&[("both", &both), ("swd", SWD), ("none", LACKING)]);
    let dir = dir.path();
    let window = "377ms..377.2ms";
    let commands: [&[&str]; 2] = [
        &[
            "render",
            "X",
            "--sidecar",
            "X.annotations.toml",
            "--window",
            window,
        ],
        &[
            "decode",
            "X",
            "--sidecar",
            "X.annotations.toml",
            "--json",
            "--from",
            "377ms",
            "--to",
            "377.2ms",
        ],
    ];
    for command in commands {
        let of = |name: &str| {
            let args: Vec<String> = (command.iter())
                .map(|a| match *a {
                    "X" => format!("{name}.tickwave"),
                    a => a.replace("X.", &format!("{name}.")),
                })
                .collect();
            run(dir, &args.iter().map(String::as_str).collect::<Vec<_>>())
        };
        let (ok, out, said) = of("both");
        assert!(ok, "{said}");
        assert!(said.contains(WHY), "{said}");
        let (alone_ok, alone, quiet) = of("swd");
        assert!(alone_ok && !alone.is_empty());
        assert!(!quiet.contains("does not bind"), "{quiet}");
        assert_eq!(out, alone, "{command:?}");
    }
    // Nothing left to decode, or a kind of the decoder it lacks asked for, is an error; a recipe,
    // asked for by name, still binds whole or not at all.
    let sidecar = ["--sidecar", "none.annotations.toml"];
    let (ok, _, said) = run(dir, &["decode", "none.tickwave", sidecar[0], sidecar[1]]);
    assert!(
        !ok && said.contains(WHY) && said.contains("none of its"),
        "{said}"
    );
    let both = ["both.tickwave", "--sidecar", "both.annotations.toml"];
    let (ok, ..) = run(
        dir,
        &["decode", both[0], both[1], both[2], "--kinds", "later/byte"],
    );
    assert!(!ok);
    std::fs::write(dir.join("r.toml"), format!("{LACKING}{SWD}")).unwrap();
    let (ok, _, said) = run(dir, &["decode", "both.tickwave", "--recipe", "r.toml"]);
    assert!(!ok && said.contains("no decoder a-later-one"), "{said}");
    // So does a decode record, which another tickwave may have written whole.
    let (ok, _, said) = run(dir, &["decode", both[0], both[1], both[2], "--record"]);
    assert!(!ok && said.contains("no decoder a-later-one"), "{said}");
}

/// `check --decode` fails and names the table and its aliases, and resolves the rest. A chart and
/// a merge's anchor, which take only what resolves, name them and go on.
#[test]
fn a_check_fails_naming_the_table_and_a_chart_and_an_anchor_go_on() {
    let read = alias("read", "swd/transfer/377536228");
    let lost = alias("lost", "later/byte/5");
    let whole = format!("{LACKING}{SWD}{read}{lost}");
    let dir = case(&[("a", &whole), ("b", &format!("{SWD}{read}"))]);
    let dir = dir.path();
    let gone = "annotation \"lost\": ref later/byte/5: its analysis \"later\" is left out";
    let check = |name: &str| {
        let (recording, sidecar) = (
            format!("{name}.tickwave"),
            format!("{name}.annotations.toml"),
        );
        run(
            dir,
            &[
                "annotations",
                "check",
                &recording,
                "--sidecar",
                &sidecar,
                "--decode",
                "--json",
            ],
        )
    };
    let (ok, out, said) = check("a");
    assert!(!ok && said.contains(WHY) && said.contains(gone), "{said}");
    assert!(!said.contains("annotation \"read\""), "{said}");
    let resolved: serde_json::Value = serde_json::from_str(&out).unwrap();
    let start = resolved[0]["start"].as_i64().expect("the other resolves");
    let chart = |name: &str, analysis: &str, kind: &str| {
        let recipe = format!(
            "format = \"tickwave-chart-recipe/1\"\nsource = \"a test\"\n\
             [x]\nname = \"x\"\nunit = \"MHz\"\nscale = \"log\"\nkey = \"asked\"\n\
             [pick]\nanalysis = \"{analysis}\"\nkind = \"{kind}\"\n\
             [[chart]]\nfile = \"{name}.chart.json\"\n\
             y = {{ name = \"y\", unit = \"V\", scale = \"linear\", key = \"got\" }}\n\
             [[series]]\nrecording = \"{name}.tickwave\"\nid = \"s\"\nname = \"S\"\nshort = \"S\"\n\
             colour = \"verge\"\npattern = \"solid\"\nmarker = \"circle\"\n"
        );
        std::fs::write(dir.join("r.chart.toml"), recipe).unwrap();
        let (ok, _, said) = run(dir, &["chart", "r.chart.toml"]);
        let written = std::fs::read_to_string(dir.join(format!("{name}.chart.json")));
        (
            ok,
            said,
            written
                .unwrap_or_default()
                .replace(&format!("{name}."), "X."),
        )
    };
    let (ok, said, with) = chart("a", "swd", "transfer");
    assert!(ok, "{said}");
    assert!(said.contains(WHY) && said.contains(gone), "{said}");
    assert_eq!(with, chart("b", "swd", "transfer").2);
    let (ok, said, _) = chart("a", "later", "byte");
    assert!(!ok && said.contains(WHY), "a series with no point: {said}");
    // The second moved so that its item lands on the first's: each by its own sidecar.
    let merge = |anchor: &str| {
        run(
            dir,
            &[
                "merge",
                "a.tickwave",
                "b.tickwave",
                "-o",
                "m.tickwave",
                "--anchor",
                anchor,
            ],
        )
    };
    let (ok, _, said) = merge("@read");
    assert!(ok && said.contains(WHY), "{start}: {said}");
    let (ok, _, said) = merge("@lost");
    assert!(!ok && said.contains("has no annotation \"lost\""), "{said}");
}
