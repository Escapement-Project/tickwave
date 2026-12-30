//! Asking a viewer, through a real socket: what comes back, what's said where nothing does, and
//! what either end does with bytes the other shouldn't send.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_viewing::{
    ASKED_WITHIN, ASKERS, At, Channel, Cursors, Decoder, FORMAT, Item, Listener, MAX_ANSWER,
    MAX_QUESTION, Persistence, Places, Reply, Seen, Shown, Times, Viewer, Viewing, ask_in, stamp,
};
use serde_json::json;

/// A view with something in every field.
fn viewing() -> Viewing {
    let times = Times {
        timebase: Ratio::integer(1_000_000).unwrap(),
        step: Ratio::ONE,
    };
    Viewing {
        viewer: Viewer::Native,
        behind: false,
        at: stamp(std::time::SystemTime::now()),
        last_used: Some(stamp(std::time::UNIX_EPOCH)),
        recording: Shown {
            name: "a.tickwave".into(),
            path: Some("/tmp/a.tickwave".into()),
            from: Some("a.zip".into()),
            id: Some("b3:00".into()),
            saved: true,
            made_of: vec!["a.sr".into()],
        },
        window: times.span(-5, 1_500_000),
        selection: Some(times.span(10, 20)),
        item: Some(Item {
            citation: Some("swd/transfer/10".into()),
            label: Some("read \u{1b}[31m IDCODE".into()),
            start: Some(times.at(10)),
            end: Some(times.at(20)),
        }),
        cursors: times.cursors([Some(7), None]),
        channels: vec![Channel {
            name: "SWCLK".into(),
            shown_as: Some("clock".into()),
            moved: Some(times.at(3)),
            kept: Some(times.span(0, 9)),
        }],
        decoders: vec![Decoder {
            id: "swd".into(),
            decoder: "swd".into(),
            saved: false,
            changed: [(
                "settings.baud".to_owned(),
                Seen {
                    shown: Some(json!(57600)),
                    saved: None,
                },
            )]
            .into(),
            stopped: Some("no channel".into()),
        }],
        recipe: Some("[[decode]]\n".into()),
        persistence: Some(Persistence {
            id: "eye".into(),
            label: Some("Eye".into()),
            window: Some(times.span(-3, 3)),
            selection: None,
            cursors: Cursors::default(),
        }),
        unsaved_notes: 2,
        removed_notes: 1,
    }
}

/// A folder of a test's own that isn't there yet. On Windows its name alone tells it from another
/// test's.
fn folder_in(dir: &tempfile::TempDir) -> std::path::PathBuf {
    let name = dir.path().file_name().unwrap().to_str().unwrap();
    dir.path().join(format!("viewing{name}"))
}

fn listen(places: &Places, reply: Reply) -> Listener {
    Listener::start(places, move || reply.clone()).unwrap()
}

/// What the viewers in `places` say. A test's places hold no more than it put there.
fn replies(places: &Places) -> Vec<Reply> {
    let found = ask_in(places).unwrap();
    assert!(found.silent.is_empty(), "{:?}", found.silent);
    found.replies
}

/// The sockets in `folder`.
#[cfg(unix)]
fn doors(folder: &Path) -> Vec<std::path::PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten();
    entries.map(|e| e.unwrap().path()).collect()
}

/// A connection to the one viewer in `folder`, for a test to send it what it likes.
#[cfg(unix)]
fn connect(folder: &Path) -> std::os::unix::net::UnixStream {
    std::os::unix::net::UnixStream::connect(&doors(folder)[0]).unwrap()
}

#[cfg(windows)]
fn connect(folder: &Path) -> std::fs::File {
    const ERROR_PIPE_BUSY: i32 = 231;
    let name = folder.file_name().unwrap().to_str().unwrap();
    let path = format!(r"\\.\pipe\{name}-0");
    loop {
        match std::fs::File::options().read(true).write(true).open(&path) {
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                std::thread::sleep(Duration::from_millis(5));
            }
            pipe => return pipe.unwrap(),
        }
    }
}

#[test]
fn an_answer_arrives_as_it_was_given() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::only(&folder_in(&dir));
    let given = Reply::of(vec![viewing(), viewing()], vec![]);
    let _listener = listen(&places, given.clone());
    let found = ask_in(&places).unwrap();
    assert_eq!(given.pid, std::process::id());
    assert_eq!(found.replies, [given]);
}

#[test]
fn every_viewer_answers_each_with_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::only(&folder_in(&dir));
    let _listeners: Vec<_> = (0..6)
        .map(|n| listen(&places, Reply::nothing(n.to_string())))
        .collect();
    let mut said: Vec<_> = (replies(&places).iter())
        .map(|r| r.nothing[0].why.clone())
        .collect();
    said.sort();
    assert_eq!(said, ["0", "1", "2", "3", "4", "5"]);
}

/// The answer is made when it's asked for, and not before.
#[test]
fn nothing_is_said_until_it_is_asked() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::only(&folder_in(&dir));
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let _listener = Listener::start(&places, move || {
        Reply::nothing(count.fetch_add(1, Ordering::Relaxed).to_string())
    })
    .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(asked.load(Ordering::Relaxed), 0);
    assert_eq!(replies(&places)[0].nothing[0].why, "0");
    assert_eq!(replies(&places)[0].nothing[0].why, "1");
}

#[test]
fn with_no_viewer_there_is_nothing_and_no_folder_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let folder = folder_in(&dir);
    assert!(replies(&Places::only(&folder)).is_empty());
    assert!(!folder.exists());
}

#[test]
fn a_viewer_that_closed_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let folder = folder_in(&dir);
    let places = Places::only(&folder);
    drop(listen(&places, Reply::nothing("here")));
    #[cfg(unix)]
    assert!(folder.exists() && doors(&folder).is_empty());
    // A pipe goes with its last instance, which a thread on its way out may still hold.
    #[cfg(windows)]
    std::thread::sleep(Duration::from_millis(200));
    assert!(replies(&places).is_empty());
}

/// Whatever an asker sends, the viewer reads no more than a question holds, and goes on answering.
#[test]
fn bytes_that_are_no_question_get_no_answer() {
    let dir = tempfile::tempdir().unwrap();
    let folder = folder_in(&dir);
    let places = Places::only(&folder);
    let _listener = listen(&places, Reply::nothing("here"));
    let long = vec![b' '; MAX_QUESTION + 1];
    let deep = [vec![b'['; MAX_QUESTION - 1], vec![b'\n']].concat();
    let sent: [&[u8]; 7] = [
        b"",
        b"\n",
        b"GET / HTTP/1.1\r\n\r\n",
        b"\xff\xfe\x00\n",
        b"{\"format\":7}\n",
        &deep,
        &long,
    ];
    for bytes in sent {
        let mut asker = connect(&folder);
        // It may have hung up before the last of them.
        let _ = asker.write_all(bytes);
        #[cfg(unix)]
        let _ = asker.shutdown(std::net::Shutdown::Write);
        #[cfg(windows)]
        if !bytes.contains(&b'\n') && bytes.len() <= MAX_QUESTION {
            // A pipe closes both ways, or not at all.
            continue;
        }
        let mut said = Vec::new();
        let _ = asker.read_to_end(&mut said);
        assert_eq!(said, b"", "{:?}", String::from_utf8_lossy(bytes));
        assert_eq!(replies(&places).len(), 1);
    }
}

/// Askers that say nothing hold every place there is to be answered at, and lose it soon enough for
/// the next to be heard.
#[test]
fn askers_that_stall_hold_up_no_one_for_long() {
    let dir = tempfile::tempdir().unwrap();
    let folder = folder_in(&dir);
    let places = Places::only(&folder);
    let _listener = listen(&places, Reply::nothing("here"));
    let stalled: Vec<_> = (0..ASKERS).map(|_| connect(&folder)).collect();
    std::thread::sleep(Duration::from_millis(50));
    let began = Instant::now();
    assert_eq!(replies(&places).len(), 1);
    assert!(
        began.elapsed() > Duration::from_millis(500),
        "they held none"
    );
    drop(stalled);
}

#[test]
fn a_question_for_another_format_is_told_so() {
    let dir = tempfile::tempdir().unwrap();
    let folder = folder_in(&dir);
    let places = Places::only(&folder);
    let _listener = listen(&places, Reply::of(vec![viewing()], vec![]));
    let mut asker = connect(&folder);
    asker
        .write_all(b"{\"format\":\"tickwave-viewing/9\"}\n")
        .unwrap();
    let mut said = String::new();
    let _ = asker.read_to_string(&mut said);
    let reply: Reply = serde_json::from_str(&said).unwrap();
    assert!(reply.viewing.is_empty());
    assert!(reply.nothing[0].why.contains(FORMAT), "{said}");
}

/// More than an answer holds isn't sent: the answer says so instead.
#[test]
fn an_answer_too_long_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::only(&folder_in(&dir));
    let mut long = viewing();
    long.recipe = Some("#".repeat(MAX_ANSWER));
    let _listener = listen(&places, Reply::of(vec![long], vec![]));
    let said = replies(&places);
    assert!(said[0].viewing.is_empty());
    assert!(said[0].nothing[0].why.contains("bytes"), "{said:?}");
}

/// One nearly as long as an answer may be arrives whole.
#[test]
fn a_long_answer_arrives_whole() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::only(&folder_in(&dir));
    let mut long = viewing();
    long.recipe = Some("#".repeat(MAX_ANSWER - 4096));
    let given = Reply::of(vec![long], vec![]);
    let _listener = listen(&places, given.clone());
    assert_eq!(replies(&places), [given]);
}

#[test]
fn a_viewer_that_takes_too_long_is_said_to_be_silent() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::only(&folder_in(&dir));
    let _listener = Listener::start(&places, || {
        std::thread::sleep(2 * ASKED_WITHIN);
        Reply::nothing("late")
    })
    .unwrap();
    let began = Instant::now();
    let found = ask_in(&places).unwrap();
    assert!(began.elapsed() < ASKED_WITHIN + Duration::from_secs(1));
    assert!(found.replies.is_empty());
    assert_eq!(found.silent.len(), 1);
    assert!(
        found.silent[0].why.contains("no answer"),
        "{:?}",
        found.silent
    );
}

#[test]
fn a_time_is_written_to_its_sources_tick() {
    let times = Times {
        timebase: Ratio::integer(1_000_000).unwrap(),
        step: Ratio::ONE,
    };
    let time = |tick| times.at(tick).time;
    assert_eq!(time(1_234_567), "1.234567 s");
    assert_eq!(time(-5), "−5 µs");
    let ends = times.span(i64::MIN, i64::MAX);
    assert_eq!(ends.length.tick, i64::MAX);
    let at = At {
        tick: 5,
        time: times.at(5).time,
    };
    assert_eq!(times.cursors([None, Some(5)]).b, Some(at));
}

#[cfg(unix)]
mod unix {
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, chown, symlink};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Mutex;

    use super::*;

    /// A process id that was in use and no longer is.
    fn gone() -> u32 {
        let mut child = Command::new("true").spawn().unwrap();
        child.wait().unwrap();
        child.id()
    }

    /// A viewer that died without tidying up: its socket stays, and nobody listens on it.
    fn dead(folder: &Path, pid: u32) -> PathBuf {
        fs::create_dir_all(folder).unwrap();
        let path = folder.join(format!("{pid}-00000000.sock"));
        drop(UnixListener::bind(&path).unwrap());
        // A process that another test starts meanwhile has a copy of the socket until it runs.
        while UnixStream::connect(&path).is_ok() {
            std::thread::yield_now();
        }
        assert!(path.exists());
        path
    }

    /// A command passes over a dead viewer's socket and leaves it. The next viewer to start
    /// removes it.
    #[test]
    fn a_viewer_that_died_is_passed_over_and_tidied_by_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let folder = folder_in(&dir);
        let places = Places::only(&folder);
        let left = dead(&folder, gone());
        assert!(replies(&places).is_empty());
        assert!(left.exists());
        let _listener = listen(&places, Reply::nothing("here"));
        assert!(!left.exists());
        assert_eq!(replies(&places).len(), 1);
    }

    /// A socket that only looks dead stays: one whose process is there, and one somebody listens
    /// on, whose process may be in a container.
    #[test]
    fn a_viewer_that_may_live_is_left() {
        let dir = tempfile::tempdir().unwrap();
        let folder = folder_in(&dir);
        let starting = dead(&folder, std::process::id());
        let elsewhere = folder.join(format!("{}-1.sock", gone()));
        let _listening = UnixListener::bind(&elsewhere).unwrap();
        let other = folder.join("notes.txt");
        fs::write(&other, "").unwrap();
        let _listener = listen(&Places::only(&folder), Reply::nothing("here"));
        assert!(starting.exists() && elsewhere.exists() && other.exists());
    }

    /// While another viewer is starting, its socket may look dead: nothing is swept, and this one
    /// listens all the same.
    #[test]
    fn nothing_is_swept_while_another_viewer_starts() {
        let dir = tempfile::tempdir().unwrap();
        let folder = folder_in(&dir);
        let places = Places::only(&folder);
        let left = dead(&folder, gone());
        let held = fs::File::open(&folder).unwrap();
        held.lock().unwrap();
        let _listener = listen(&places, Reply::nothing("here"));
        assert!(left.exists());
        assert_eq!(replies(&places).len(), 1);
    }

    #[test]
    fn the_folder_lets_no_other_user_in() {
        let dir = tempfile::tempdir().unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().mode() & 0o777;
        let made = dir.path().join("made");
        let _listener = listen(&Places::only(&made), Reply::nothing("here"));
        assert_eq!(mode(&made), 0o700);
        assert_eq!(mode(&doors(&made)[0]), 0o600);

        let open = dir.path().join("open");
        fs::create_dir(&open).unwrap();
        fs::set_permissions(&open, fs::Permissions::from_mode(0o777)).unwrap();
        let _listener = listen(&Places::only(&open), Reply::nothing("here"));
        assert_eq!(mode(&open), 0o700);
    }

    #[test]
    fn a_place_that_wont_do_is_refused_and_named() {
        let dir = tempfile::tempdir().unwrap();
        let refused = |folder: &Path| {
            let listener = Listener::start(&Places::only(folder), || Reply::nothing("here"));
            let why = listener.err().expect("refused").to_string();
            assert!(why.contains(folder.to_str().unwrap()), "{why}");
        };
        let link = dir.path().join("link");
        symlink(dir.path(), &link).unwrap();
        refused(&link);
        let file = dir.path().join("file");
        fs::write(&file, "").unwrap();
        refused(&file);
        // Another user's, which only root can make.
        let others = dir.path().join("others");
        fs::create_dir(&others).unwrap();
        if chown(&others, Some(1), None).is_ok() {
            refused(&others);
        }
        // A socket's path holds about a hundred bytes.
        refused(&dir.path().join("long".repeat(30)));
    }

    /// Looking somewhere it can't isn't finding nothing there.
    #[test]
    fn a_place_that_cant_be_read_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        fs::write(&file, "").unwrap();
        let why = ask_in(&Places::only(&file)).unwrap_err();
        assert!(why.to_string().contains(file.to_str().unwrap()), "{why}");
        assert!(!why.refused);
    }

    /// The user's own places come from the system's record of them, whatever the environment says.
    #[test]
    fn the_places_come_from_no_variable() {
        let places = Places::of_user().listed();
        let tests = std::env::current_exe().unwrap();
        let out = Command::new(tests)
            .args(["--exact", "unix::places_as_this_process_has_them"])
            .args(["--ignored", "--nocapture"])
            .env("HOME", "/nowhere")
            .env("TMPDIR", "/nowhere")
            .env("XDG_RUNTIME_DIR", "/nowhere")
            .env("XDG_STATE_HOME", "/nowhere")
            .output()
            .unwrap();
        let out = String::from_utf8(out.stdout).unwrap();
        assert!(out.contains(&places), "{places} in {out}");
        assert!(!places.is_empty() && !places.contains("nowhere"));
    }

    #[test]
    #[ignore = "the_places_come_from_no_variable runs it"]
    fn places_as_this_process_has_them() {
        println!("{}", Places::of_user().listed());
    }

    /// Whatever listens in a viewer's place, the asker reads no more than an answer holds, and says
    /// it had none.
    #[test]
    fn bytes_that_are_no_answer_are_told_from_one() {
        let said: [(&str, Vec<u8>); 7] = [
            ("nothing", vec![]),
            ("a line of none", b"\n".to_vec()),
            ("text", b"HTTP/1.1 400 Bad Request\r\n".to_vec()),
            ("no text", b"\xff\x00\xfe\n".to_vec()),
            ("cut off", b"{\"format\":\"tickwave-viewing/1\"".to_vec()),
            (
                "another format",
                b"{\"format\":\"x\",\"pid\":7,\"viewing\":[]}\n".to_vec(),
            ),
            ("deep", [vec![b'['; 100_000], vec![b'\n']].concat()),
        ];
        for (what, bytes) in said {
            let dir = tempfile::tempdir().unwrap();
            let listener = UnixListener::bind(dir.path().join("7-0.sock")).unwrap();
            let viewer = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = stream.read(&mut [0; 4096]);
                let _ = stream.write_all(&bytes);
            });
            let found = ask_in(&Places::only(dir.path())).unwrap();
            viewer.join().unwrap();
            assert!(found.replies.is_empty(), "{what}");
            assert_eq!(found.silent.len(), 1, "{what}");
            assert_eq!(found.silent[0].pid, Some(7), "{what}");
        }
    }

    #[test]
    fn an_answer_without_an_end_is_cut_off() {
        let dir = tempfile::tempdir().unwrap();
        let listener = UnixListener::bind(dir.path().join("7-0.sock")).unwrap();
        let sent = Arc::new(Mutex::new(0));
        let count = Arc::clone(&sent);
        let viewer = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            while let Ok(n) = stream.write(&[b' '; 65536]) {
                *count.lock().unwrap() += n;
            }
        });
        let found = ask_in(&Places::only(dir.path())).unwrap();
        viewer.join().unwrap();
        assert!(found.silent[0].why.contains("more than"), "{found:?}");
        // What a socket holds unread is on top of what was read.
        assert!(*sent.lock().unwrap() < 4 * MAX_ANSWER);
    }
}
