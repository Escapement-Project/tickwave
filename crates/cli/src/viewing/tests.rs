#[path = "../../../look/tests/drawn/mod.rs"]
mod drawn;

use std::fs;

use escapement_tickwave_viewing::{Listener, Reply, Silent, Viewer};

use super::*;

fn t(tick: i64) -> At {
    At {
        tick,
        time: format!("{tick} ns"),
    }
}

fn over(start: i64, end: i64) -> Span {
    Span {
        start: t(start),
        end: t(end),
        length: t(end - start),
    }
}

/// uart.tickwave in the native viewer, a decoder's setting changed, nothing selected.
fn shows() -> Viewing {
    Viewing {
        viewer: Viewer::Native,
        behind: false,
        at: "2026-12-25T14:03:22.000+01:00".into(),
        last_used: Some("2026-12-25T14:03:10.000+01:00".into()),
        recording: Shown {
            name: "uart.tickwave".into(),
            path: Some("/r/uart.tickwave".into()),
            from: None,
            id: Some(format!("blake3:{}", "0".repeat(64))),
            saved: true,
            made_of: vec![],
        },
        window: over(0, 5_000),
        selection: None,
        item: None,
        cursors: Cursors {
            a: Some(t(1_500)),
            b: None,
        },
        channels: ["TX", "RX"]
            .map(|name| Channel {
                name: name.into(),
                shown_as: None,
                moved: None,
                kept: None,
            })
            .into(),
        decoders: vec![Decoder {
            id: "tx".into(),
            decoder: "uart".into(),
            saved: false,
            changed: [(
                "settings.baud".to_owned(),
                Seen {
                    shown: Some(57600.into()),
                    saved: Some(115200.into()),
                },
            )]
            .into(),
            stopped: None,
        }],
        recipe: Some("[[decode]]\nid = \"tx\"\n".into()),
        persistence: None,
        unsaved_notes: 0,
        removed_notes: 0,
    }
}

fn selected() -> Viewing {
    Viewing {
        selection: Some(over(1_000, 2_000)),
        ..shows()
    }
}

fn args() -> ViewingArgs {
    ViewingArgs {
        recording: None,
        json: false,
        recipe: false,
    }
}

fn places() -> Places {
    Places::only(Path::new("/nowhere/viewing"))
}

fn said(replies: Vec<Reply>, silent: Vec<Silent>, wanted: Option<&Wanted>) -> Told {
    let found = Found { replies, silent };
    tell(Ok(found), &places(), wanted, &args())
}

fn of(viewing: Viewing) -> Reply {
    Reply::of(vec![viewing], vec![])
}

fn wanted(path: Option<&Path>, id: Option<&str>) -> Wanted {
    Wanted {
        given: "uart.tickwave".into(),
        path: path.map(|p| p.canonicalize().unwrap()),
        id: id.map(str::to_owned),
    }
}

#[test]
fn a_viewer_with_a_selection_is_all_that_status_0_says() {
    let told = said(vec![of(selected())], vec![], None);
    assert_eq!((told.status, &*told.err), (0, ""));
    let item = Item {
        citation: Some("tx/byte/1000".into()),
        label: Some("0x65 'e'".into()),
        start: Some(t(1_000)),
        end: None,
    };
    let of_item = Viewing {
        item: Some(item),
        ..shows()
    };
    let told = said(vec![of(of_item)], vec![], None);
    assert_eq!(told.status, 0);
    let line = "tx/byte/1000, 0x65 'e', from 1000 ns (tick 1000), with no end";
    assert!(told.out.contains(line), "{}", told.out);
}

#[test]
fn each_thing_missing_has_its_own_status_and_words() {
    let told = said(vec![], vec![], None);
    assert_eq!((told.status, &*told.out), (NONE_OPEN, ""));
    assert!(told.err.starts_with("No viewer is open"), "{}", told.err);
    assert!(told.err.contains("/nowhere/viewing"), "{}", told.err);

    let told = said(vec![of(shows())], vec![], None);
    assert_eq!(told.status, NOTHING_SELECTED);
    assert!(told.out.contains("uart.tickwave"));
    assert_eq!(told.err, "Nothing is selected in it.\n");

    let told = said(vec![Reply::empty()], vec![], None);
    assert_eq!((told.status, &*told.out), (NOTHING_SAID, ""));
    assert!(told.err.contains("No recording is open in it"));

    let silent = Silent {
        pid: Some(12),
        why: "gave no answer within 2 seconds".into(),
    };
    let told = said(vec![], vec![silent], None);
    assert_eq!(told.status, NOTHING_SAID);
    let line = "The viewer of process 12: It gave no answer within 2 seconds.\n";
    assert!(told.err.ends_with(line), "{}", told.err);
}

#[test]
fn where_it_cant_look_it_doesnt_say_that_none_is_open() {
    for refused in [true, false] {
        let why = CantLook {
            what: "making a socket: Operation not permitted".into(),
            refused,
        };
        let told = tell(Err(why), &places(), None, &args());
        assert_eq!((told.status, &*told.out), (CANT_LOOK, ""));
        assert!(told.err.starts_with("Can't look"), "{}", told.err);
        assert!(told.err.contains("making a socket"), "{}", told.err);
        assert_eq!(told.err.contains("sandbox"), refused);
    }
}

#[test]
fn of_several_the_one_last_used_is_first() {
    let used = |name: &str, used: Option<&str>| {
        let mut v = selected();
        v.recording.name = name.into();
        v.last_used = used.map(str::to_owned);
        of(v)
    };
    let replies = vec![
        used("never", None),
        used("first", Some("2026-12-25T14:00:00.000+01:00")),
        // Later, though its hour is less: the clock changed between them.
        used("last", Some("2026-12-25T13:30:00.000+00:00")),
    ];
    let told = said(replies, vec![], None);
    assert_eq!(told.status, SEVERAL);
    let place = |name: &str| told.out.find(&format!("{name}, in")).unwrap();
    assert!(place("last") < place("first") && place("first") < place("never"));
}

/// A viewer's tabs count as one: the one in front is what its reader sees, and those behind are named.
/// Asked for by name, or by a program, one behind is given whole.
#[test]
fn a_tab_behind_is_named_and_given_whole_where_asked_for() {
    let tab = |name: &str, behind| {
        let mut v = if behind { shows() } else { selected() };
        v.recording = Shown {
            name: name.into(),
            id: Some(format!("blake3:{name}")),
            ..Shown::default()
        };
        v.behind = behind;
        if name == "c" {
            v.last_used = Some("2026-12-25T14:03:05.000+01:00".into());
        } else if behind {
            v.last_used = None;
        }
        v
    };
    let tabs = || vec![tab("a", true), tab("b", false), tab("c", true)];
    let one = || Reply::of(tabs(), vec![]);
    let told = said(vec![one()], vec![], None);
    assert_eq!((told.status, &*told.err), (0, ""));
    let heads: Vec<_> = told.out.lines().filter(|l| !l.starts_with(' ')).collect();
    assert!(heads[0].starts_with("b, in tickwave-viewer"), "{heads:?}");
    assert!(
        told.out.ends_with("\n  Also open in it: a, c\n"),
        "{}",
        told.out
    );

    let told = said(vec![one()], vec![], Some(&wanted(None, Some("blake3:c"))));
    assert_eq!(told.status, NOTHING_SELECTED);
    assert!(told.out.starts_with("c, in"), "{}", told.out);
    assert!(
        told.out.contains("  Tab         behind the one"),
        "{}",
        told.out
    );
    assert!(!told.out.contains("Also open"));
    let told = said(vec![one()], vec![], Some(&wanted(None, Some("blake3:d"))));
    assert_eq!(told.status, NONE_OPEN);
    assert!(told.err.contains(") shows b."), "{}", told.err);
    assert!(
        told.err.contains(") has c in a tab behind."),
        "{}",
        told.err
    );

    let args = ViewingArgs {
        json: true,
        ..args()
    };
    let found = Found {
        replies: vec![one()],
        silent: vec![],
    };
    let told = tell(Ok(found), &places(), None, &args);
    assert_eq!(told.status, 0);
    let all: Value = serde_json::from_str(&told.out).unwrap();
    let viewers = all["viewers"].as_array().unwrap().iter();
    let viewers: Vec<_> = viewers
        .map(|v| (&v["recording"]["name"], &v["behind"]))
        .collect();
    let (a, b, c) = (json!("a"), json!("b"), json!("c"));
    let (front, behind) = (json!(false), json!(true));
    assert_eq!(viewers, [(&b, &front), (&a, &behind), (&c, &behind)]);

    // With an empty tab in front there is nothing to show, but what is behind it.
    let empty = Reply::of(vec![tab("a", true)], Reply::empty().nothing);
    let told = said(vec![empty], vec![], None);
    assert_eq!((told.status, &*told.out), (NOTHING_SAID, ""));
    assert!(
        told.err
            .ends_with("No recording is open in it.\nAlso open in it: a\n"),
        "{}",
        told.err
    );
}

#[test]
fn a_recording_named_is_found_by_its_file_a_copy_or_its_id() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("uart.tickwave");
    let other = dir.path().join("other.tickwave");
    for f in [&file, &other] {
        fs::write(f, "").unwrap();
    }
    let mut here = selected();
    here.recording.path = Some(file.display().to_string());
    let mut there = selected();
    there.recording.path = Some(other.display().to_string());
    there.recording.id = Some("blake3:other".into());
    let id = here.recording.id.clone();
    // The same file by another way to it.
    let round = dir.path().join(".").join("uart.tickwave");
    for wanted in [
        wanted(Some(&round), None),
        wanted(Some(&other), id.as_deref()),
        wanted(None, id.as_deref()),
    ] {
        let replies = vec![of(here.clone()), of(there.clone())];
        let told = said(replies, vec![], Some(&wanted));
        let both = wanted.path == Some(other.canonicalize().unwrap());
        assert_eq!(told.status, if both { SEVERAL } else { 0 });
        assert!(told.out.contains(&file.display().to_string()));
    }
    // A capture that isn't saved is known by the files it's made of.
    let mut made = selected();
    made.recording = Shown {
        name: "capture".into(),
        made_of: vec![file.display().to_string()],
        ..Shown::default()
    };
    let told = said(vec![of(made)], vec![], Some(&wanted(Some(&file), None)));
    assert_eq!(told.status, 0);
}

#[test]
fn a_recording_no_viewer_shows_is_told_from_one_that_may_be_shown() {
    let id = format!("blake3:{}", "1".repeat(64));
    let wanted = wanted(None, Some(&id));
    let told = said(vec![of(selected()), Reply::empty()], vec![], Some(&wanted));
    assert_eq!((told.status, &*told.out), (NONE_OPEN, ""));
    let shown = "tickwave-viewer (process";
    assert!(told.err.contains("No open viewer shows uart.tickwave."));
    assert!(told.err.contains(shown), "{}", told.err);

    // One that gave no answer may have it.
    let silent = Reply::nothing("Its window gave no answer within 1.5 seconds");
    let told = said(vec![of(selected()), silent], vec![], Some(&wanted));
    assert_eq!(told.status, NOTHING_SAID);

    // One whose page is closed says whose it was.
    let closed = |id: &str| {
        let mut shown = shows().recording;
        shown.id = Some(id.into());
        let asked = Asked {
            why: "No page has it open".into(),
            recording: Some(shown),
            empty: false,
        };
        Reply::of(vec![], vec![asked])
    };
    let told = said(vec![closed(&id)], vec![], Some(&wanted));
    assert_eq!(told.status, NOTHING_SAID);
    let told = said(vec![closed("blake3:other")], vec![], Some(&wanted));
    assert_eq!(told.status, NONE_OPEN);
}

#[test]
fn the_words_give_each_thing_and_the_commands_that_decode_it() {
    let mut v = selected();
    v.unsaved_notes = 2;
    v.removed_notes = 1;
    v.channels[1].shown_as = Some("reset".into());
    let told = said(vec![of(v)], vec![], None);
    let pid = std::process::id();
    let wanted = format!(
        "uart.tickwave, in tickwave-viewer (process {pid})
  Asked       2026-12-25T14:03:22.000+01:00
  Last used   2026-12-25T14:03:10.000+01:00
  Path        /r/uart.tickwave
  Content id  blake3:{}
  Window      0 ns to 5000 ns, 5000 ns long (ticks 0 to 5000)
  Selection   1000 ns to 2000 ns, 1000 ns long (ticks 1000 to 2000)
  Cursors     A at 1500 ns (tick 1500), B not placed
  Channels    TX, RX shown as reset
  Decoders    tx (uart), changed and not saved: settings.baud 57600, saved 115200
  Notes       2 not saved, and 1 removed

  To decode what it shows:
    tickwave viewing --recipe /r/uart.tickwave > shown.toml
    tickwave decode --json --recipe shown.toml --from=1000 --to=2000 /r/uart.tickwave
",
        "0".repeat(64)
    );
    assert_eq!(told.out, wanted);
}

#[test]
fn the_commands_take_what_is_selected_else_the_window() {
    let from = |v: &Viewing| {
        let said = commands(v);
        let decode = said.lines().last().unwrap_or_default().trim().to_owned();
        decode
            .strip_prefix("tickwave decode --json --recipe shown.toml")
            .map(|rest| rest.trim_end_matches("/r/uart.tickwave").trim().to_owned())
    };
    let item = |start, end: Option<i64>| Viewing {
        item: Some(Item {
            citation: Some("tx/byte/1000".into()),
            label: None,
            start: Some(t(start)),
            end: end.map(t),
        }),
        ..shows()
    };
    assert_eq!(from(&shows()).unwrap(), "--from=0 --to=5000");
    assert_eq!(from(&item(7, Some(9))).unwrap(), "--from=7 --to=9");
    assert_eq!(from(&item(7, None)).unwrap(), "--from=7");
    // A point: what ends after the tick before it and starts before the one after.
    assert_eq!(from(&item(7, Some(7))).unwrap(), "--from=6 --to=8");
    let mut v = selected();
    v.persistence = Some(Persistence {
        id: "eye".into(),
        label: None,
        window: Some(over(-50, 50)),
        selection: None,
        cursors: Cursors::default(),
    });
    assert_eq!(from(&v).unwrap(), "");

    // Nothing a command could take: no decoders, no file, and one not saved yet.
    let mut none = selected();
    none.recipe = None;
    let mut address = selected();
    address.recording.path = None;
    let mut unsaved = selected();
    unsaved.recording.saved = false;
    let mut odd = selected();
    odd.recording.path = Some("/r/a\nb".into());
    for v in [none, address, unsaved, odd] {
        assert_eq!(commands(&v), "");
    }
}

/// A view of `channels` of the recording at `path`, over ticks 100 to 900.
fn view_of(path: &Path, channels: &[&str]) -> Viewing {
    let id = read_footer(path).unwrap().2.header.content_id;
    let mut v = shows();
    v.recording.path = Some(path.display().to_string());
    v.recording.id = Some(id.to_string());
    v.window = over(100, 900);
    v.recipe = None;
    v.channels = vec![v.channels[0].clone(); channels.len()];
    for (channel, name) in v.channels.iter_mut().zip(channels) {
        channel.name = (*name).into();
    }
    v
}

#[test]
fn the_commands_ask_more_of_the_channels_shown() {
    let energy = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/energy.tickwave");
    let path = energy.canonicalize().unwrap();
    let at = path.display();
    let mut v = view_of(&path, &["DIO0", "V", "P"]);
    assert_eq!(
        commands(&v),
        format!(
            "
  To ask more of ticks 100 to 900:
    tickwave look --window 100..900 {at} DIO0 V P
    tickwave edges --window 100..900 {at} DIO0
    tickwave measure --window 100..900 {at} DIO0
    tickwave render --window 100..900 --channel=DIO0 --channel=V --channel=P -o shown.svg {at}
"
        )
    );
    // What's selected goes before the window, and a point is a tick wide either side.
    v.selection = Some(over(300, 300));
    assert!(commands(&v).contains("ticks 299 to 301:\n    tickwave look --window 299..301 "));
    // Every channel is what `look` has without a name.
    let every = view_of(&path, &["P", "DIO0", "range", "under_range", "I", "V"]);
    let said = commands(&every);
    assert!(
        said.contains(&format!("look --window 100..900 {at}\n")),
        "{said}"
    );
    assert!(
        said.contains(&format!(
            "edges --window 100..900 {at} DIO0 range under_range\n"
        )),
        "{said}"
    );
    // Of analog channels alone there are no edges to list.
    let analog = commands(&view_of(&path, &["V"]));
    assert!(
        !analog.contains("edges") && !analog.contains("measure"),
        "{analog}"
    );
    assert_eq!(analog.lines().count(), 4, "{analog}");
}

#[test]
fn no_command_asks_what_has_no_answer() {
    let energy = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/energy.tickwave");
    let shown = view_of(&energy, &["DIO0", "V"]);
    assert_ne!(commands(&shown), "");
    // Another recording lies there by now.
    let mut other = shown.clone();
    other.recording.id = Some("blake3:other".into());
    let mut past = shown.clone();
    past.window = over(2_880_000, 2_890_000);
    let mut before = shown.clone();
    before.window = over(-900, 0);
    let mut unknown = shown.clone();
    unknown.channels.truncate(1);
    unknown.channels[0].name = "gone".into();
    // Its times are of each occurrence.
    let mut eye = shown.clone();
    eye.persistence = Some(Persistence {
        id: "eye".into(),
        label: None,
        window: None,
        selection: None,
        cursors: Cursors::default(),
    });
    let mut unsaved = shown.clone();
    unsaved.recording.saved = false;
    for v in [other, past, before, unknown, eye, unsaved] {
        assert_eq!(commands(&v), "");
    }
    // Two of these need something that this version doesn't know.
    let unavailable = energy.with_file_name("unavailable.tickwave");
    let said = commands(&view_of(&unavailable, &["V", "I", "E", "D"]));
    assert!(said.contains(".tickwave I D\n"), "{said}");
    // One moved or trimmed is elsewhere in the file than in the view.
    let mut shaped = view_of(&energy, &["DIO0", "V", "I"]);
    shaped.channels[0].moved = Some(t(5));
    shaped.channels[2].kept = Some(over(0, 50));
    let said = commands(&shaped);
    assert!(!said.contains("DIO0") && !said.contains(" I"), "{said}");
    assert!(said.contains(" V\n"), "{said}");
}

#[test]
fn eight_channels_edges_are_enough() {
    let names: Vec<String> = (1..=9).map(|k| format!("D{k}")).collect();
    let wave = json!({"wave": [100, 100]});
    let channels: serde_json::Map<_, _> = names.iter().map(|n| (n.clone(), wave.clone())).collect();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nine.tickwave");
    fs::write(&path, drawn::recording(&json!({"channels": channels}))).unwrap();
    let names: Vec<&str> = names.iter().map(|n| &**n).collect();
    let said = commands(&view_of(&path, &names));
    let edges = said.lines().find(|l| l.contains("tickwave edges")).unwrap();
    assert!(edges.ends_with(" D1 D2 D3 D4 D5 D6 D7 D8"), "{edges}");
}

/// Each command, as a shell and then `tickwave` read it, names the channels it's of.
#[cfg(unix)]
#[test]
fn the_commands_name_a_channel_however_its_called() {
    use clap::Parser as _;

    let wave = json!({"wave": [100, 100, 100, 100, 100]});
    let names = ["-x", "two words", "A:rise", "it's", "é", "a\u{1b}[2J"];
    let channels: serde_json::Map<_, _> = names
        .iter()
        .map(|n| (n.to_string(), wave.clone()))
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("two words.tickwave");
    fs::write(&path, drawn::recording(&json!({"channels": channels}))).unwrap();
    let said = commands(&view_of(&path, &names));
    assert!(!said.contains('\u{1b}'), "{said:?}");
    let mut read = Vec::new();
    for line in said.lines().filter_map(|l| l.strip_prefix("    ")) {
        let split = format!("for word in {line}; do printf '%s\\0' \"$word\"; done");
        let split = std::process::Command::new("sh")
            .args(["-c", &split])
            .output()
            .unwrap();
        let split = String::from_utf8(split.stdout).unwrap();
        let cli = crate::Cli::try_parse_from(split.trim_end_matches('\0').split('\0'));
        let (recording, channels) = match cli.unwrap().command {
            crate::Command::Look(a) => (a.recording, a.channels),
            crate::Command::Edges(a) => (a.recording, a.channels),
            crate::Command::Measure(a) => (a.recording, vec![a.channel]),
            crate::Command::Render(a) => (a.recording, a.channels),
            _ => panic!("{line}"),
        };
        assert_eq!(recording, path);
        read.push(channels);
    }
    let shown: Vec<String> = names[..5].iter().map(|n| n.to_string()).collect();
    let edges = ["-x", "two words", "A:rise:edge", "it's", "é"].map(String::from);
    assert_eq!(
        read,
        [shown.clone(), edges.to_vec(), vec!["-x".into()], shown]
    );
    let first = commands(&view_of(&path, &["A:rise"]));
    assert!(first.contains(" A:rise:rise\n"), "{first}");
}

#[cfg(unix)]
#[test]
fn a_path_is_quoted_as_the_shell_takes_it() {
    for path in ["/r/uart.tickwave", "/r/two words", "/r/it's $HOME; `x`"] {
        let echo = std::process::Command::new("sh")
            .args(["-c", &format!("printf %s {}", crate::words::quoted(path))])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(echo.stdout).unwrap(), path);
    }
}

#[test]
fn a_persistence_view_is_said_with_its_own_marks_and_selection() {
    let mut v = selected();
    v.persistence = Some(Persistence {
        id: "eye".into(),
        label: Some("Bits".into()),
        window: Some(over(-50, 50)),
        selection: None,
        cursors: Cursors {
            a: None,
            b: Some(t(7)),
        },
    });
    // The timeline's selection is out of sight.
    let told = said(vec![of(v.clone())], vec![], None);
    assert_eq!(told.status, NOTHING_SELECTED);
    for line in [
        "Persistence eye, Bits, in the timeline's place",
        "window -50 ns to 50 ns, 100 ns long (ticks -50 to 50)",
        "selection none",
        "cursors A not placed, B at 7 ns (tick 7)",
    ] {
        assert!(told.out.contains(line), "{line}: {}", told.out);
    }
    v.persistence.as_mut().unwrap().selection = Some(over(-5, 5));
    assert_eq!(said(vec![of(v)], vec![], None).status, 0);
}

#[test]
fn a_capture_not_saved_says_what_its_made_of_and_how_its_channels_are_shaped() {
    let mut v = shows();
    v.recording = Shown {
        name: "capture".into(),
        made_of: vec!["/c/a.sr".into(), "/c/b.vcd".into()],
        ..Shown::default()
    };
    v.channels[0].moved = Some(t(40));
    v.channels[0].kept = Some(over(10, 90));
    let told = said(vec![of(v)], vec![], None);
    for line in [
        "Saved       no",
        "/c/a.sr\n",
        "/c/b.vcd\n",
        "TX moved by 40 ns (tick 40) trimmed to 10 ns to 90 ns",
    ] {
        assert!(told.out.contains(line), "{line}: {}", told.out);
    }
}

#[test]
fn a_decoder_added_as_saved_or_stopped_is_said_to_be() {
    let mut one = shows().decoders.remove(0);
    one.changed.clear();
    assert_eq!(decoder(&one), "tx (uart), added and not saved");
    one.saved = true;
    assert_eq!(decoder(&one), "tx (uart), as saved");
    one.stopped = Some("no channel TX".into());
    let said = "tx (uart), as saved. It doesn't run: no channel TX";
    assert_eq!(decoder(&one), said);
}

#[test]
fn json_gives_each_viewer_whole_and_those_with_nothing_to_say() {
    let mut json = args();
    json.json = true;
    let found = Found {
        replies: vec![of(selected()), Reply::empty()],
        silent: vec![],
    };
    let told = tell(Ok(found), &places(), None, &json);
    assert_eq!((told.status, &*told.err), (0, ""));
    let mut all: Value = serde_json::from_str(&told.out).unwrap();
    let pid = std::process::id();
    assert_eq!(all["format"], "tickwave-viewing/1");
    assert_eq!(
        all["unanswered"],
        json!([{"pid": pid, "why": "No recording is open in it", "recording": null}])
    );
    let one = all["viewers"][0].as_object_mut().unwrap();
    assert_eq!(one.remove("pid"), Some(json!(pid)));
    assert_eq!(one.remove("selected"), Some(json!(true)));
    assert_eq!(all["viewers"][0], serde_json::to_value(selected()).unwrap());
    // With none open it's still an object, whose lists are empty.
    let told = tell(Ok(Found::default()), &places(), None, &json);
    assert_eq!(told.status, NONE_OPEN);
    let all: Value = serde_json::from_str(&told.out).unwrap();
    assert_eq!(all["viewers"], json!([]));
}

#[test]
fn the_recipe_is_printed_alone_of_one_viewer() {
    let mut recipe = args();
    recipe.recipe = true;
    let ask = |replies: Vec<Reply>| {
        let silent = vec![];
        tell(Ok(Found { replies, silent }), &places(), None, &recipe)
    };
    let told = ask(vec![of(shows())]);
    assert_eq!((told.status, &*told.err), (0, ""));
    assert_eq!(Some(told.out), shows().recipe);
    let mut bare = shows();
    bare.recipe = None;
    let told = ask(vec![of(bare)]);
    assert_eq!((told.status, &*told.out), (0, ""));
    assert!(told.err.contains("runs no decoders"));
    let told = ask(vec![of(shows()), of(shows())]);
    assert_eq!((told.status, &*told.out), (SEVERAL, ""));
    assert!(told.err.contains("/r/uart.tickwave"), "{}", told.err);
}

#[test]
fn what_a_viewer_says_cant_drive_the_terminal() {
    let bad = "a\u{1b}[2J\n\u{202e}b\u{9b}";
    let mut v = selected();
    v.recording.name = bad.into();
    v.recording.path = Some(bad.into());
    v.recording.id = Some(bad.into());
    v.channels[0].name = bad.into();
    v.decoders[0].id = bad.into();
    v.decoders[0].stopped = Some(bad.into());
    v.at = bad.into();
    v.last_used = Some(bad.into());
    v.window.start.time = bad.into();
    v.item = Some(Item {
        citation: Some(bad.into()),
        label: Some(bad.into()),
        start: Some(t(0)),
        end: None,
    });
    let nothing = Asked {
        why: bad.into(),
        recording: Some(v.recording.clone()),
        empty: false,
    };
    let told = said(vec![Reply::of(vec![v], vec![nothing])], vec![], None);
    for text in [&told.out, &told.err] {
        let acts = |c: char| c.is_control() && c != '\n' || c == '\u{202e}';
        assert!(!text.contains(acts), "{text:?}");
        assert!(
            text.contains("a\\u{1b}[2J\\u{a}\\u{202e}b\\u{9b}"),
            "{text}"
        );
    }
}

/// Asked over a socket, as the command asks: a viewer answers, and once it's gone there's none.
#[test]
fn a_viewer_listening_is_asked() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::only(&dir.path().join("viewing"));
    let listener = Listener::start(&places, || of(selected())).unwrap();
    let told = tell(ask_in(&places), &places, None, &args());
    assert_eq!(told.status, 0, "{}", told.err);
    assert!(told.out.starts_with("uart.tickwave, in tickwave-viewer"));
    drop(listener);
    let told = tell(ask_in(&places), &places, None, &args());
    assert_eq!(told.status, NONE_OPEN, "{}", told.err);
}

#[test]
fn a_recording_is_named_by_a_file_that_is_there_or_an_id() {
    let id = format!("blake3:{}", "0".repeat(64));
    let by_id = Wanted::read(Path::new(&id)).unwrap();
    assert_eq!((by_id.path, by_id.id), (None, Some(id)));
    let uart = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/energy.tickwave");
    let by_file = Wanted::read(&uart).unwrap();
    assert!(by_file.path.is_some() && by_file.id.unwrap().starts_with("blake3:"));
    let why = Wanted::read(Path::new("/nowhere/x.tickwave"))
        .err()
        .unwrap();
    assert!(why.to_string().contains("/nowhere/x.tickwave"));
}
