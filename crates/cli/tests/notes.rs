//! `tickwave annotations add`, `change` and `remove`, each run as a program of its own, as an agent
//! runs them: what they write, what they leave alone, and that nobody's note is lost.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Child, Command, Stdio};

mod common;

use common::{uart, vcd};

/// The tool's command `args`, to run in `dir`.
fn command(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tickwave"));
    command.args(args).current_dir(dir);
    command
}

/// `tickwave` run in `dir`: its exit status, its output and its lines.
fn run(dir: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let out = common::output(&mut command(dir, args));
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (out.status.code(), text(&out.stdout), text(&out.stderr))
}

/// The same, which succeeds: its output.
fn done(dir: &Path, args: &[&str]) -> String {
    let (status, out, err) = run(dir, args);
    assert_eq!(status, Some(0), "{args:?}: {err}");
    out
}

/// The same, which doesn't: its status and its lines.
fn refused(dir: &Path, args: &[&str]) -> (i32, String) {
    let before = files(dir);
    let (status, out, err) = run(dir, args);
    assert_ne!(status, Some(0), "{args:?}: {out}");
    assert_eq!(files(dir), before, "{args:?} wrote something");
    (status.unwrap(), err)
}

/// Every file in `dir` by its name, with what it holds.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let entries = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap());
    entries
        .filter(|entry| entry.path().is_file())
        .map(|entry| {
            let name = entry.file_name().into_string().unwrap();
            (name, fs::read(entry.path()).unwrap())
        })
        .collect()
}

fn text(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap()
}

/// A folder with the recording `rec.tickwave`, 1 ms with the channels top.TX and top.RX, and its content id.
fn recording() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let line = |at| uart(b"ping", at, 8681);
    let channels = [("TX", true, line(20_000)), ("RX", true, line(500_000))];
    fs::write(dir.path().join("rec.vcd"), vcd(&channels, 1_000_000)).unwrap();
    done(
        dir.path(),
        &["convert", "vcd", "rec.vcd", "-o", "rec.tickwave"],
    );
    let info = done(dir.path(), &["info", "--json", "rec.tickwave"]);
    let info: serde_json::Value = serde_json::from_str(&info).unwrap();
    let id = info["header"]["content_id"].as_str().unwrap().to_owned();
    (dir, id)
}

/// A person's sidecar of the recording `id` that includes `includes`: comments, keys in an order of
/// its own, and no line end after the last line.
fn person(id: &str, includes: &str) -> String {
    format!(
        "# Mine.\nrecording_id = \"{id}\"   # the board on the left\n\
         format = \"tickwave-annotations/1\"\n{includes}\n\
         [[annotation]]\nlabel = 'a dip'\nid = \"dip\"\n  start = 1000 # about\n\n\
         # The rest of the file\n[[annotation]]\nid = \"end\"\nstart = 900000"
    )
}

/// The ids of the sidecar's annotations, once `annotations check` takes it.
fn ids(dir: &Path) -> Vec<String> {
    let list = done(dir, &["annotations", "check", "--json", "rec.tickwave"]);
    let list: Vec<serde_json::Value> = serde_json::from_str(&list).unwrap();
    let id = |note: &serde_json::Value| note["id"].as_str().unwrap().to_owned();
    list.iter().map(id).collect()
}

const ADD: [&str; 7] = [
    "annotations",
    "add",
    "rec.tickwave",
    "--at",
    "8us",
    "--label",
    "runt",
];

#[test]
fn a_persons_file_changes_by_the_line_that_includes_the_agents() {
    let include = "include = [\"rec.agent.jsonl\"]\n";
    for (ends, includes) in [
        ("\n", ""),
        ("\r\n", ""),
        ("\n", "include = [] # none yet\n"),
    ] {
        let (dir, id) = recording();
        let dir = dir.path();
        let before = person(&id, includes).replace('\n', ends);
        fs::write(dir.join("rec.annotations.toml"), &before).unwrap();
        done(dir, &ADD);
        let after = text(dir, "rec.annotations.toml");
        let rest = |text: &str| -> Vec<String> {
            let lines = text.split_inclusive('\n');
            lines
                .filter(|line| !line.starts_with("include"))
                .map(Into::into)
                .collect()
        };
        assert_eq!(rest(&after), rest(&before));
        assert_eq!(after.matches("include").count(), 1);
        if includes.is_empty() {
            assert!(after.contains(&include.replace('\n', ends)), "{after:?}");
        }
        assert_eq!(ids(dir), ["dip", "end", "agent/note/8000"]);
        // From here on their file isn't written at all.
        let with = fs::metadata(dir.join("rec.annotations.toml"))
            .unwrap()
            .modified()
            .unwrap();
        done(dir, &[&ADD[..], &["--kind", "runt"]].concat());
        done(
            dir,
            &["annotations", "remove", "rec.tickwave", "agent/note/8000"],
        );
        let now = fs::metadata(dir.join("rec.annotations.toml"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!((text(dir, "rec.annotations.toml"), now), (after, with));
        assert_eq!(ids(dir), ["dip", "end", "agent/runt/8000"]);
    }
}

#[test]
fn a_note_is_written_whole_and_changed_in_what_is_given() {
    let (dir, _) = recording();
    let dir = dir.path();
    // Quotes, line ends, and what acts on a terminal.
    let label = "A \"6 ns\" low\n\u{1b}[31mred\u{202e}";
    let add = [
        "annotations",
        "add",
        "rec.tickwave",
        "--window",
        "8us..9us",
        "--channel",
        "top.RX",
        "--channel",
        "top.TX",
        "--channel",
        "top.RX",
        "--kind",
        "runt",
        "--label",
        label,
        "--value",
        "low=6 ns",
        "--value",
        // With the quotes that the help has for a shell.
        "high = \"2 ns\"",
        "--source",
        "agent-uart",
    ];
    let out = done(dir, &add);
    assert!(
        out.starts_with("added agent-uart/runt/8000  8000..9000  top.TX, top.RX\n"),
        "{out}"
    );
    let raw = text(dir, "rec.agent-uart.jsonl");
    assert!(!raw.contains(['\u{1b}', '\u{202e}']), "{raw}");
    let note = |dir: &Path| -> serde_json::Value {
        serde_json::from_str(text(dir, "rec.agent-uart.jsonl").lines().nth(1).unwrap()).unwrap()
    };
    let wrote = serde_json::json!({
        "id": "runt/8000", "start": 8000, "end": 9000, "channels": ["top.TX", "top.RX"], "label": label,
        "kind": "runt", "values": {"low": "6 ns", "high": "2 ns"},
    });
    assert_eq!(note(dir), wrote);
    // The same again writes nothing.
    let before = files(dir);
    assert!(done(dir, &add).starts_with("unchanged agent-uart/runt/8000 "));
    assert_eq!(files(dir), before);
    // Another there is refused, and what's said of the one there doesn't act on the terminal.
    let other = [&add[..14], &["other"], &add[15..]].concat();
    let (_, why) = refused(dir, &other);
    assert!(why.contains("is another note there already"), "{why}");
    assert!(!why.contains(['\u{1b}', '\u{202e}']), "{why:?}");

    let change = |more: &[&str]| {
        let id = [
            "annotations",
            "change",
            "rec.tickwave",
            "agent-uart/runt/8000",
        ];
        done(dir, &[&id[..], more].concat())
    };
    change(&[
        "--text",
        "more",
        "--value",
        "low=",
        "--value",
        "rise=1 ns",
        "--channel",
        "top.RX",
    ]);
    change(&["--at", "8100"]);
    let changed = serde_json::json!({
        "id": "runt/8000", "start": 8100, "channels": ["top.RX"], "label": label, "text": "more",
        "kind": "runt", "values": {"high": "2 ns", "rise": "1 ns"},
    });
    assert_eq!(note(dir), changed);
    assert!(change(&["--at", "8100"]).starts_with("unchanged "));
}

#[test]
fn a_persons_note_takes_hand_written_and_another_generators_is_never_changed() {
    let (dir, id) = recording();
    let dir = dir.path();
    let before = person(&id, "include = [\"rec.swd.jsonl\"]\n");
    fs::write(dir.join("rec.annotations.toml"), &before).unwrap();
    let swd = format!(
        "{{\"format\":\"tickwave-annotations/1\",\"source\":\"swd\",\"recording_id\":\"{id}\"}}\n\
         {{\"id\":\"read/1\",\"start\":1}}\n"
    );
    fs::write(dir.join("rec.swd.jsonl"), swd).unwrap();
    for (command, more) in [("change", &["--label", "new"][..]), ("remove", &[])] {
        let args = |id| [&["annotations", command, "rec.tickwave", id], more].concat();
        let (_, why) = refused(dir, &args("dip"));
        assert!(
            why.contains("a person wrote \"dip\"") && why.contains("--hand-written"),
            "{why}"
        );
        for more in [&[][..], &["--hand-written"]] {
            let (_, why) = refused(dir, &[&args("swd/read/1"), more].concat());
            assert!(
                why.contains("writes its notes again each time it runs"),
                "{why}"
            );
        }
        let (status, why) = refused(dir, &args("di"));
        assert_eq!(status, 5, "{why}");
        assert!(why.contains("the nearest are [\"dip\""), "{why}");
        assert_eq!(refused(dir, &args("i2c/transfer/78750")).0, 5);
    }
    let hand = |args: &[&str]| done(dir, &[args, &["--hand-written"]].concat());
    hand(&[
        "annotations",
        "change",
        "rec.tickwave",
        "dip",
        "--label",
        "a runt",
    ]);
    let changed = before.replace("'a dip'", "\"a runt\"");
    assert_eq!(text(dir, "rec.annotations.toml"), changed);
    let value = [
        "annotations",
        "change",
        "rec.tickwave",
        "dip",
        "--value",
        "a=1",
        "--hand-written",
    ];
    assert!(
        refused(dir, &value)
            .1
            .contains("changed in the file itself")
    );
    hand(&["annotations", "remove", "rec.tickwave", "dip"]);
    assert_eq!(ids(dir), ["end", "swd/read/1"]);
}

#[test]
fn a_note_that_does_not_check_is_not_written() {
    let (dir, id) = recording();
    let dir = dir.path();
    fs::write(dir.join("rec.annotations.toml"), person(&id, "")).unwrap();
    let add = |more: &[&str]| refused(dir, &[&ADD[..3], more].concat());
    let (status, why) = add(&["--label", "x", "--window", "8us..9s"]);
    assert_eq!(status, 1);
    assert!(why.contains("fall outside the capture"), "{why}");
    let (status, why) = add(&[
        "--label", "x", "--at", "1", "--value", "a=1", "--value", "a=2",
    ]);
    assert_eq!(status, 2);
    assert!(why.contains("--value a is given twice"), "{why}");
    let twice = ["--value", "a=1", "--value", "a="];
    let change = [
        &["annotations", "change", "rec.tickwave", "dip"][..],
        &twice,
    ]
    .concat();
    assert_eq!(refused(dir, &change).0, 2);
    let (status, why) = add(&["--label", "x", "--at", "1", "--channel", "CTS"]);
    assert_eq!(status, 5);
    assert!(
        why.contains("the recording has [\"top.TX\", \"top.RX\"]"),
        "{why}"
    );
    for more in [
        &["--label", "x"][..],
        &["--at", "1", "--label", " "],
        &["--at", "1", "--label", "x", "--source", "swd"],
        &["--at", "1", "--label", "x", "--kind", "a/b"],
        &["--at", "1", "--label", "x", "--value", "6 ns"],
    ] {
        assert_eq!(add(more).0, 2, "{more:?}");
    }
    // Something a person has wrong already isn't written past either.
    let bad = person(&id, "").replace("900000", "900000000");
    fs::write(dir.join("rec.annotations.toml"), bad).unwrap();
    assert!(add(&ADD[3..]).1.contains("fall outside the capture"));
}

#[test]
fn a_bundled_sidecar_comes_beside_the_recording_with_the_note() {
    let (dir, id) = recording();
    let dir = dir.path();
    let swd = format!(
        "{{\"format\":\"tickwave-annotations/1\",\"source\":\"swd\",\"recording_id\":\"{id}\"}}\n\
         {{\"id\":\"read/1\",\"start\":1}}\n"
    );
    fs::write(dir.join("rec.swd.jsonl"), &swd).unwrap();
    let hand = person(&id, "include = [\"rec.swd.jsonl\"]\n")
        .replace("annotations/1\"", "annotations/1.1\"")
        + "\n\n[[decode]]\nid = \"tx\"\ndecoder = \"uart\"\nversion = 1\n\
           inputs = { line = \"top.TX\" }\nsettings = { baud = 115200 }\n";
    fs::write(dir.join("rec.annotations.toml"), &hand).unwrap();
    done(dir, &["bundle", "rec.tickwave", "-o", "rec.tickwave"]);
    fs::remove_file(dir.join("rec.annotations.toml")).unwrap();
    // Another file where one of the bundle's goes.
    fs::write(dir.join("rec.swd.jsonl"), "mine").unwrap();
    assert!(
        refused(dir, &ADD)
            .1
            .contains("another rec.swd.jsonl is there")
    );
    fs::remove_file(dir.join("rec.swd.jsonl")).unwrap();

    let out = done(dir, &ADD);
    assert!(
        out.contains("with the notes and decoders that the recording bundles"),
        "{out}"
    );
    assert_eq!(ids(dir), ["dip", "end", "swd/read/1", "agent/note/8000"]);
    let beside = text(dir, "rec.annotations.toml");
    assert_eq!(
        beside.replace(
            "\"rec.swd.jsonl\", \"rec.agent.jsonl\"",
            "\"rec.swd.jsonl\""
        ),
        hand
    );
    assert_eq!(text(dir, "rec.swd.jsonl"), swd);
}

/// `add` where a run was killed after the agent's file and before the person's.
#[test]
fn a_file_that_a_stopped_command_left_is_taken_in() {
    let (dir, id) = recording();
    let dir = dir.path();
    let hand = person(&id, "");
    fs::write(dir.join("rec.annotations.toml"), &hand).unwrap();
    done(dir, &ADD);
    fs::write(dir.join("rec.annotations.toml"), &hand).unwrap();
    let out = done(dir, &ADD);
    assert!(out.starts_with("added agent/note/8000 "), "{out}");
    assert_eq!(ids(dir), ["dip", "end", "agent/note/8000"]);
    // One by that name that isn't the agent's stays.
    fs::write(dir.join("rec.annotations.toml"), &hand).unwrap();
    fs::write(dir.join("rec.agent.jsonl"), "mine\n").unwrap();
    assert!(refused(dir, &ADD).1.contains("it holds something else"));
}

#[test]
fn the_sidecar_named_is_the_one_that_takes_the_note() {
    let (dir, id) = recording();
    let dir = dir.path();
    let named = [&ADD[..], &["--sidecar", "bench.toml"]].concat();
    // It is one that's there: a name mistyped starts none.
    assert!(refused(dir, &named).1.contains("bench.toml"));
    fs::write(dir.join("bench.toml"), person(&id, "")).unwrap();
    done(dir, &named);
    assert!(text(dir, "bench.toml").contains("include = [\"bench.agent.jsonl\"]"));
    assert!(text(dir, "bench.agent.jsonl").contains("note/8000"));
    assert!(!dir.join("rec.annotations.toml").exists());
}

/// A recording that was given another name has a sidecar that says the old one.
#[test]
fn a_sidecar_that_names_the_recording_otherwise_takes_a_note_and_is_said() {
    let (dir, id) = recording();
    let dir = dir.path();
    let before = person(&id, "recording = \"old.tickwave\"\n");
    fs::write(dir.join("rec.annotations.toml"), &before).unwrap();
    let out = done(dir, &ADD);
    assert!(
        out.contains("Mend that line: recording = \"rec.tickwave\""),
        "{out}"
    );
    let mended = text(dir, "rec.annotations.toml").replace("old.tickwave", "rec.tickwave");
    fs::write(dir.join("rec.annotations.toml"), mended).unwrap();
    assert_eq!(ids(dir), ["dip", "end", "agent/note/8000"]);
}

#[test]
fn agents_that_write_at_once_all_keep_their_notes() {
    let (dir, id) = recording();
    let dir = dir.path();
    for round in 0..5 {
        fs::write(dir.join("rec.annotations.toml"), person(&id, "")).unwrap();
        let _ = fs::remove_file(dir.join("rec.agent.jsonl"));
        let _ = fs::remove_file(dir.join("rec.agent-b.jsonl"));
        let start = |k: usize| {
            let (at, source) = (k.to_string(), ["agent", "agent-b"][k % 2]);
            let args = [
                "annotations",
                "add",
                "rec.tickwave",
                "--label",
                "n",
                "--at",
                &at,
            ];
            let mut command = command(dir, &[&args[..], &["--source", source]].concat());
            command
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        };
        let running: Vec<Child> = (0..12).map(start).collect();
        for child in running {
            let out = child.wait_with_output().unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        let all = ids(dir);
        assert_eq!(all.len(), 2 + 12, "round {round}: {all:?}");
    }
    let left = files(dir)
        .into_keys()
        .filter(|name| name.ends_with(".partial"));
    assert_eq!(left.count(), 0);
}

#[cfg(unix)]
#[test]
fn a_folder_that_takes_no_file_and_a_recording_that_is_not_there_are_said() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (dir, id) = recording();
    let dir = dir.path();
    let (_, why) = refused(
        dir,
        &[
            "annotations",
            "add",
            "no.tickwave",
            "--at",
            "1",
            "--label",
            "x",
        ],
    );
    assert!(why.contains("no.tickwave"), "{why}");
    fs::write(dir.join("rec.annotations.toml"), person(&id, "")).unwrap();

    // The files beside the link are the link's.
    let other = dir.join("other");
    fs::create_dir(&other).unwrap();
    symlink("../rec.tickwave", other.join("rec.tickwave")).unwrap();
    done(&other, &ADD);
    assert_eq!(ids(&other), ["agent/note/8000"]);
    assert_eq!(ids(dir), ["dip", "end"]);

    let allow = |mode| fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o555);
    // Root writes there all the same.
    if fs::write(dir.join("probe"), "").is_err() {
        let (status, why) = refused(dir, &ADD);
        assert_eq!(status, 1);
        assert!(why.contains("takes no new file"), "{why}");
    }
    allow(0o755);
}

/// The first note's answer gives the command that puts it in a recording, which works as it stands. The
/// next one's doesn't repeat it.
#[test]
fn the_first_note_says_how_to_send_it_with_the_recording() {
    let (dir, _) = recording();
    let dir = dir.path();
    let sends = |out: &str| {
        let line = out.lines().find(|l| l.starts_with("# To send"));
        line.map(|l| l.split_once(": tickwave ").unwrap().1.to_owned())
    };
    let command = sends(&done(dir, &ADD)).expect("the command");
    let args: Vec<&str> = command.split(' ').collect();
    assert_eq!(args[..2], ["bundle", "rec.tickwave"]);
    done(dir, &args);
    let held = ["--sidecar", "rec.annotations.toml", "--agent-notes"];
    let check = ["bundle", "--check", args[args.len() - 1]];
    done(dir, &[&check[..], &held].concat());
    let more = [&ADD[..], &["--kind", "runt"]].concat();
    assert_eq!(sends(&done(dir, &more)), None);
}

#[test]
fn a_bundle_leaves_an_agents_notes_out_unless_asked() {
    let (dir, id) = recording();
    let dir = dir.path();
    fs::write(dir.join("rec.annotations.toml"), person(&id, "")).unwrap();
    done(dir, &["bundle", "rec.tickwave", "-o", "rec.tickwave"]);
    let out = done(dir, &ADD);
    assert!(
        out.contains("# The recording bundles a sidecar too, and it isn't this one"),
        "{out}"
    );
    let bundled = |args: &[&str]| {
        let bundle = ["bundle", "rec.tickwave", "-o", "rec.tickwave"];
        let (status, _, err) = run(dir, &[&bundle[..], args].concat());
        assert_eq!(status, Some(0), "{err}");
        let check = ["bundle", "--check", "rec.tickwave"];
        done(dir, &[&check[..], args].concat());
        // What it bundles is what a recording alone shows.
        let alone = dir.join("alone");
        fs::create_dir_all(&alone).unwrap();
        fs::copy(dir.join("rec.tickwave"), alone.join("rec.tickwave")).unwrap();
        let add = [
            "annotations",
            "add",
            "rec.tickwave",
            "--at",
            "1",
            "--label",
            "x",
        ];
        done(&alone, &add);
        let all = ids(&alone);
        fs::remove_dir_all(&alone).unwrap();
        (all, err)
    };
    let (all, said) = bundled(&[]);
    assert_eq!(all, ["dip", "end", "agent/note/1"]);
    assert!(
        said.contains("without 1 annotation of an agent's, in rec.agent.jsonl"),
        "{said}"
    );
    // It's this sidecar's bundle, without them.
    let more = [&ADD[..], &["--kind", "runt"]].concat();
    assert!(!done(dir, &more).contains("bundles a sidecar too"));
    let (all, said) = bundled(&["--agent-notes"]);
    assert_eq!(
        all,
        [
            "dip",
            "end",
            "agent/note/8000",
            "agent/runt/8000",
            "agent/note/1"
        ]
    );
    assert!(!said.contains("without"), "{said}");

    // A person's name for one of them can't be bundled without it.
    let hand = text(dir, "rec.annotations.toml")
        + "\n\n[[annotation]]\nid = \"mine\"\nref = \"agent/note/8000\"\n";
    fs::write(dir.join("rec.annotations.toml"), hand).unwrap();
    let (_, why) = refused(dir, &["bundle", "rec.tickwave", "-o", "rec.tickwave"]);
    assert!(why.contains("--agent-notes takes them in"), "{why}");
}

/// A sidecar names files in UTF-8, so notes of one that has another name would go elsewhere.
#[cfg(target_os = "linux")]
#[test]
fn a_file_whose_name_is_not_utf_8_takes_no_notes() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let (dir, _) = recording();
    let name = |ends: &str| OsString::from_vec([b"c\xe9", ends.as_bytes()].concat());
    let (rec, sidecar) = (name(".tickwave"), name(".toml"));
    fs::copy(dir.path().join("rec.tickwave"), dir.path().join(&rec)).unwrap();
    let before = fs::read_dir(dir.path()).unwrap().count();
    let plain = OsString::from("rec.tickwave");
    for args in [&[&rec][..], &[&plain, &"--sidecar".into(), &sidecar]] {
        let run = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .current_dir(dir.path())
            .args(["annotations", "add", "--at", "5", "--label", "x"])
            .args(args)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(1), "{args:?}: {err}");
        assert!(err.contains("isn't UTF-8"), "{args:?}: {err}");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), before);
    }
}
