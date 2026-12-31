//! The commands that take a capture: what they give of the recording `tickwave convert` makes of it, with
//! nothing written beside it, and of the channels a question names, which are all it converts.

use std::fs;
use std::path::{Path, PathBuf};

mod common;

use common::tickwave;

fn data(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(path)
}

/// A copy of testdata's file or folder `from` in `dir`, as `name`.
fn copied(from: &str, dir: &Path, name: &str) -> String {
    let (from, to) = (data(from), dir.join(name));
    if from.is_dir() {
        fs::create_dir(&to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    } else {
        fs::copy(from, &to).unwrap();
    }
    to.to_str().unwrap().to_owned()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = (fs::read_dir(dir).unwrap())
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// The arguments of the `tickwave convert` line `said` ends a line with.
fn line(said: &str) -> Vec<&str> {
    let (_, line) = said.split_once("tickwave convert ").expect(said);
    let words = line.lines().next().unwrap().split(' ');
    ["convert"].into_iter().chain(words).collect()
}

fn succeeds(args: &[&str]) -> (String, String) {
    let (ok, out, err) = tickwave(args);
    assert!(ok, "{args:?}: {err}");
    (out, err)
}

const CLOCK: &str = r#"
[[decode]]
id = "clock"
decoder = "clock"
version = 1
inputs = { clock = "CHANNEL" }
"#;

/// Each kind of capture, one named as another, reads as the recording the `convert` line it is
/// told makes of it does.
#[test]
fn a_capture_reads_as_the_recording_its_convert_line_makes() {
    for (from, name, channel) in [
        ("import/demo-logic.sr", "a.sr", "D1"),
        ("import/demo-logic.vcd", "a.vcd", "libsigrok.D1"),
        ("saleae/identify-swd", "rig.v2", "digital_3_0"),
        ("import/demo-logic.sr", "b.tickwave", "D1"),
        ("import/demo-logic.vcd", "b.sr", "libsigrok.D1"),
        ("import/marker.csv", "c.csv", "dio3"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let capture = copied(from, dir.path(), name);
        let recipe = dir.path().join("recipe.toml");
        fs::write(&recipe, CLOCK.replace("CHANNEL", channel)).unwrap();
        let recipe = recipe.to_str().unwrap();
        let before = names(dir.path());
        let reads: [&[&str]; 5] = [
            &["info", "--json"],
            &["info"],
            &["decode", "--json", "--recipe", recipe],
            &["render", "--channel", channel],
            &["export"],
        ];
        let of = |file: &str| reads.map(|args| succeeds(&[args, &[file]].concat()));
        let converted = of(&capture);
        assert_eq!(names(dir.path()), before, "{name}");
        let said = &converted[0].1;
        assert!(said.contains("not kept"), "{said}");
        let line = line(said);
        succeeds(&line);
        let kept = of(line.last().unwrap());
        for ((args, c), k) in reads.iter().zip(&converted).zip(&kept) {
            assert_eq!(c.0, k.0, "{name}: {args:?}");
            assert!(!c.0.is_empty());
            assert!(!k.1.contains("not kept"), "{}", k.1);
        }
    }
}

/// The line never names a file that is there.
#[test]
fn the_convert_line_replaces_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let capture = copied("import/marker.sr", dir.path(), "a.sr");
    for want in ["a.tickwave", "a-2.tickwave", "a-3.tickwave"] {
        let (_, said) = succeeds(&["info", &capture]);
        let to = PathBuf::from(line(&said).last().unwrap());
        assert_eq!(to, dir.path().join(want));
        fs::write(to, "").unwrap();
    }
}

/// A sidecar written for the recording a capture converts to is taken beside the capture.
#[test]
fn a_sidecar_names_the_recording_a_capture_converts_to() {
    let dir = tempfile::tempdir().unwrap();
    let capture = copied("import/demo-logic.sr", dir.path(), "a.sr");
    let sidecar = dir.path().join("s.toml");
    let (info, _) = succeeds(&["info", "--json", &capture]);
    let info: serde_json::Value = serde_json::from_str(&info).unwrap();
    let id = info["header"]["content_id"].as_str().unwrap();
    let write = |recording: &str| {
        let head = format!(
            "format = \"tickwave-annotations/1.1\"\nrecording = {recording:?}\nrecording_id = {id:?}\n"
        );
        fs::write(&sidecar, head + &CLOCK.replace("CHANNEL", "D1")).unwrap();
        tickwave(&["decode", &capture, "--sidecar", sidecar.to_str().unwrap()])
    };
    let (ok, out, err) = write("a.tickwave");
    assert!(ok && out.starts_with("clock/"), "{out}{err}");
    let sidecar = ["--sidecar", sidecar.to_str().unwrap()];
    succeeds(&[&["render", &capture, "--channel", "D1"], &sidecar[..]].concat());
    let (ok, _, err) = write("b.tickwave");
    assert!(!ok && err.contains("b.tickwave"), "{err}");
}

/// A decode record is part of a recording, so a capture is refused with the line that makes one.
#[test]
fn a_decode_record_needs_a_recording() {
    let dir = tempfile::tempdir().unwrap();
    let capture = copied("import/demo-logic.sr", dir.path(), "a.sr");
    for flag in ["--record", "--check"] {
        let (ok, _, err) = tickwave(&["decode", &capture, flag]);
        assert!(!ok);
        assert!(err.contains("this is a sigrok session"), "{err}");
        assert!(err.contains("Convert it first"), "{err}");
        assert_eq!(line(&err)[..2], ["convert", "sigrok"]);
    }
    assert_eq!(names(dir.path()), ["a.sr"]);
}

/// The commands that work on recordings alone say what a capture is, with the line that converts it,
/// and write nothing.
#[test]
fn a_command_on_recordings_says_how_to_convert_a_capture() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.tickwave");
    let out = out.to_str().unwrap();
    let recording = data("../web/fixtures/swd50-cut.tickwave");
    let recording = recording.to_str().unwrap();
    for (from, name, kind) in [
        ("import/demo-logic.sr", "a.sr", "sigrok"),
        ("saleae/identify-swd", "rig", "saleae"),
    ] {
        let capture = copied(from, dir.path(), name);
        let before = names(dir.path());
        for args in [
            &["verify", &capture][..],
            &["merge", recording, &capture, "-o", out],
            &["recut", &capture, "-o", out],
            &["repair", &capture, "-o", out],
        ] {
            let (ok, _, err) = tickwave(args);
            assert!(!ok, "{args:?}");
            assert!(err.contains("Convert it first"), "{args:?}: {err}");
            assert_eq!(line(&err)[..2], ["convert", kind], "{args:?}");
        }
        assert_eq!(names(dir.path()), before);
    }
}

/// What is neither a recording nor a capture is refused with what it is and what to give.
#[test]
fn what_is_no_capture_is_refused_by_what_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    fs::write(at("notes.sr"), "some notes").unwrap();
    fs::write(at("empty.vcd"), "").unwrap();
    fs::write(at("bench.dsl"), "PK").unwrap();
    fs::write(at("bench.sal"), "PK").unwrap();
    fs::write(
        at("a.zip"),
        b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
    )
    .unwrap();
    fs::create_dir(at("folder")).unwrap();
    let export = copied("saleae/identify-swd", dir.path(), "rig");
    let one = format!("{export}/digital_3_0.bin");
    for (path, why) in [
        (at("notes.sr"), "no recording, and no capture"),
        (at("empty.vcd"), "no recording, and no capture"),
        (at("a.zip"), "unzip it"),
        (at("folder"), "no Saleae binary export"),
        (at("bench.dsl"), "give the .csv or .vcd file it writes"),
        (at("bench.sal"), "choose the binary format"),
        (one, "give the folder it is in"),
        (at("missing.sr"), "reading"),
    ] {
        let (ok, _, err) = tickwave(&["info", &path]);
        assert!(!ok, "{path}");
        assert!(err.contains(&path) && err.contains(why), "{path}: {err}");
    }
}

/// A VCD's and a CSV's readers take only the channels asked for, and a name neither has is refused
/// with all that are there.
#[test]
fn a_name_the_capture_has_not_is_refused_with_those_it_has() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let vcd = "$timescale 1 ns $end\n$scope module top $end\n$var wire 1 ! clk $end\n\
               $var wire 1 \" dio $end\n$upscope $end\n$enddefinitions $end\n\
               #0 0! 0\"\n#10 1!\n#20 0! 1\"\n#30\n";
    fs::write(at("a.vcd"), vcd).unwrap();
    fs::write(at("a.csv"), "Time [s],clk,dio\n0,0,0\n1e-6,1,0\n2e-6,0,1\n").unwrap();
    for (kind, has) in [
        ("vcd", r#"["top.clk", "top.dio"]"#),
        ("csv", r#"["clk", "dio"]"#),
    ] {
        let (from, to) = (at(&format!("a.{kind}")), at("a.tickwave"));
        // One that is there beside it changes nothing.
        let there = if kind == "vcd" { "top.dio=B" } else { "dio=B" };
        let args = ["convert", kind, &from, "--channel", there];
        let (ok, _, err) = tickwave(&[&args[..], &["--channel", "CLOCK=A", "-o", &to]].concat());
        assert!(!ok, "{kind}");
        let said = format!("no channel \"CLOCK\"; the source has {has}");
        assert!(err.contains(&said), "{kind}: {err}");
    }
}

/// A capture, the recording its `convert` line makes of it, and that one's content id.
struct Kept {
    dir: tempfile::TempDir,
    capture: String,
    recording: String,
    id: String,
}

impl Kept {
    fn of(name: &str, write: impl FnOnce(&Path) -> String) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let capture = write(dir.path());
        let (_, said) = succeeds(&["info", &capture]);
        let line = line(&said);
        succeeds(&line);
        let recording = line.last().unwrap().to_string();
        let (info, _) = succeeds(&["info", "--json", &recording]);
        let info: serde_json::Value = serde_json::from_str(&info).expect(name);
        let id = info["header"]["content_id"].as_str().unwrap().to_owned();
        Self {
            dir,
            capture,
            recording,
            id,
        }
    }

    fn copied(from: &str, name: &str) -> Self {
        Self::of(name, |dir| copied(from, dir, name))
    }

    /// What `args` gives of `file`, without its name and its content id: whether it succeeds, its answer,
    /// and what it says after the line that a capture was converted.
    fn told(&self, file: &str, args: &[&str]) -> (bool, String, String) {
        let (ok, out, err) = tickwave(&[&args[..1], &[file], &args[1..]].concat());
        let name = Path::new(file).file_name().unwrap().to_str().unwrap();
        let out = (out.replace(name, "FILE"))
            .replace(&format!("\"{}\"", self.id), "null")
            .replace(&format!(", {}", self.id), "");
        let after = err.rsplit_once(" To keep the recording: ");
        let err = after.map_or(&*err, |(_, line)| line.split_once('\n').unwrap().1);
        // Only a recording can hold a decode record, and is told of it.
        let err = err.lines().filter(|l| !l.contains("decode record"));
        let err: Vec<String> = err.map(|l| l.replace(file, "FILE")).collect();
        (ok, out, err.join("\n"))
    }

    fn answers_as_kept(&self, args: &[&str]) {
        let kept = self.told(&self.recording, args);
        assert_eq!(self.told(&self.capture, args), kept, "{args:?}");
    }
}

/// The recording's length and where its axis starts are the whole capture's: `digital_4_0` alone would
/// start 30 ms later.
#[test]
fn the_channels_a_question_names_answer_as_they_do_among_all() {
    for (from, name, [one, other]) in [
        ("import/demo-mixed.sr", "a.sr", ["D1", "A0"]),
        ("import/demo-mixed.sr", "a.sr", ["A1", "D3"]),
        ("import/demo-logic.vcd", "a.vcd", ["D1", "libsigrok.D3"]),
        ("import/empty-cells.csv", "a.csv", ["rst", "en"]),
        ("import/empty-cells.csv", "a.csv", ["vdd", "clk"]),
        (
            "saleae/identify-swd",
            "rig.v2",
            ["digital_3_2", "digital_3_1"],
        ),
        (
            "saleae/session50-cut",
            "rig.v2",
            ["analog_1", "digital_4_0"],
        ),
        (
            "saleae/two-starts",
            "rig.v2",
            ["digital_4_0", "digital_3_0"],
        ),
    ] {
        let k = Kept::copied(from, name);
        let line = |c: &str| format!("uart:line={c},baud=9600");
        for args in [
            &["edges", one][..],
            &["edges", &format!("{one}:rise"), "--json"],
            &["edges", other, "--level-of", one, "--json"],
            &["measure", one, "--json"],
            &["measure", one, "--between", "0.5..1.5", "--json"],
            &["measure", one, "--after", &format!("{other}:edge")],
            &["measure", one, "--level-of", other],
            &["decode", "-d", &line(one), "--json"],
            &["decode", "-d", "uart:baud=9600", "--list"],
            &["decode", "-d", &line(one), "-d", &line(other)],
            &["render", "--channel", one, "-d", "uart:baud=9600"],
            &["render", "--channel", one, "--lengths", other],
        ] {
            k.answers_as_kept(args);
        }
    }
    let k = Kept::copied("saleae/two-starts", "rig.v2");
    let alone = k.dir.path().join("alone.tickwave");
    let alone = alone.to_str().unwrap();
    let only = ["--channel", "digital_4_0=digital_4_0", "-o", alone];
    succeeds(&[&["convert", "saleae", &k.capture], &only[..]].concat());
    let edges = ["edges", "digital_4_0"];
    assert_ne!(k.told(alone, &edges).1, k.told(&k.capture, &edges).1);
}

/// `$var` lines for each of `names`, with its scope before a dot, and an edge of each.
fn scoped(names: &[&str]) -> String {
    let mut text = "$timescale 1 ns $end\n".to_owned();
    for (code, name) in ('!'..).zip(names) {
        let (scope, name) = name.split_once('.').unwrap_or(("", name));
        let var = format!("$var wire 1 {code} {name} $end\n");
        text += &match scope {
            "" => var,
            _ => format!("$scope module {scope} $end\n{var}$upscope $end\n"),
        };
    }
    text += "$enddefinitions $end\n#0\n";
    for level in 0..2 {
        for (k, code) in ('!'..).take(names.len()).enumerate() {
            text += &format!("#{}\n{level}{code}\n", level * 10 + k);
        }
    }
    text + "#30\n"
}

/// Of the channels taken alone, `X:rise` would be `a.X:rise`, and `a.CS` SPI's.
#[test]
fn a_name_means_the_channel_it_means_among_all() {
    let k = Kept::of("a.vcd", |dir| {
        let path = dir.join("a.vcd");
        let names = [
            "a.X:rise", "b.X:rise", "X", "a.SCL", "b.SCL", "a.TX", "TX", "a.CS", "b.CS",
        ];
        fs::write(&path, scoped(&names)).unwrap();
        path.to_str().unwrap().to_owned()
    });
    for args in [
        &["edges", "X:rise", "--level-of", "a.X:rise"][..],
        &["edges", "TX", "--json"],
        &["edges", "a.TX", "TX"],
        &["edges", "a.SCL:fall"],
        &["edges", "SCL"],
        &["edges", "a.SCL", "--level-of", "SCL"],
        &["edges", "a.X:rise"],
        &["edges", "X", "--level-of", "X:fall"],
        &["measure", "X:rise", "--level-of", "a.X:rise"],
        &["measure", "SCL", "--between", "0..1"],
        &["decode", "-d", "uart:line=a.CS", "-d", "spi:SCK=X,MOSI=TX"],
        &[
            "render",
            "--channel",
            "X",
            "-d",
            "uart:line=a.CS",
            "-d",
            "spi:SCK=X,MOSI=TX",
        ],
    ] {
        k.answers_as_kept(args);
    }
}

#[test]
fn a_name_the_capture_has_not_is_refused_before_it_is_converted() {
    let k = Kept::copied("import/demo-logic.sr", "a.sr");
    for args in [
        &["edges", "NOPE"][..],
        &["edges", "D1", "NOPE:rise"],
        &["edges", "D1", "--level-of", "D1:rise"],
        &["measure", "NOPE"],
        &["measure", "D1", "--after", "NOPE:rise"],
        &["measure", "NOPE", "--between", "0..1"],
        &["decode", "-d", "uart:line=NOPE,baud=9600"],
        &["render", "--channel", "NOPE"],
        &["render", "--channel", "D1", "--lengths", "NOPE"],
        &["render", "--channel", "D1", "-d", "uart:line=NOPE"],
    ] {
        k.answers_as_kept(args);
        let file = [&args[..1], &[&k.capture], &args[1..]].concat();
        let (ok, _, err) = tickwave(&file);
        assert!(!ok && !err.contains("converted"), "{args:?}: {err}");
    }
}

/// It's of the recording `tickwave convert` makes, so it isn't said where only some of its channels were
/// read.
#[test]
fn the_content_id_is_the_whole_recordings_or_none() {
    let k = Kept::copied("saleae/two-starts", "rig");
    let all = ["digital_3_0", "digital_4_0"];
    let sidecar = k.dir.path().join("s.toml");
    let head = format!(
        "format = \"tickwave-annotations/1.1\"\nrecording_id = {:?}\n",
        k.id
    );
    let note = "[[annotation]]\nid = \"here\"\nkind = \"note\"\nstart = 5\nend = 90\n";
    fs::write(&sidecar, head + note).unwrap();
    let noted = ["--window", "@here", "--sidecar", sidecar.to_str().unwrap()];
    for command in ["edges", "measure"] {
        let of = |args: &[&str]| {
            let args = [&[command, &k.capture], args].concat();
            let (json, _) = succeeds(&[&args[..], &["--json"]].concat());
            let first = json.lines().next().unwrap();
            let first: serde_json::Value = serde_json::from_str(first).unwrap();
            let heading = succeeds(&args).0.lines().next().unwrap().to_owned();
            (first["recording"]["content_id"].clone(), heading)
        };
        let (id, heading) = of(&all[..1]);
        assert!(id.is_null(), "{id}");
        assert_eq!(heading, "# rig: 50 ms, ticks of 1 ns");
        for whole in [
            [&all[..1], &["--level-of"], &all[1..]].concat(),
            [&all[..1], &noted].concat(),
        ] {
            let (id, heading) = of(&whole);
            assert_eq!(id, *k.id, "{whole:?}");
            assert!(heading.ends_with(&k.id), "{heading}");
        }
    }
}

/// The encoder refuses two channels of one name, so an answer shows that they weren't converted.
#[test]
fn a_channel_no_question_names_is_not_converted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.vcd");
    let clock = |name| (name, false, vec![10, 20, 30]);
    let channels = [clock("CLK"), clock("DUP"), clock("DUP")];
    fs::write(&path, common::vcd(&channels, 40)).unwrap();
    let path = path.to_str().unwrap();
    for args in [
        &["edges", path, "CLK"][..],
        &["measure", path, "CLK"],
        &["decode", path, "-d", "clock:clock=CLK"],
        &["render", path, "--channel", "CLK"],
    ] {
        succeeds(args);
    }
    for args in [&["edges", path, "top.DUP"][..], &["info", path]] {
        let (ok, _, err) = tickwave(args);
        assert!(!ok && err.contains("another channel has its name"), "{err}");
    }
}
