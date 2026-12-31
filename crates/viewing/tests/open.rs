//! A recording handed to a viewer that's open: which one gets it, what becomes of one that can't
//! answer, and what a viewer refuses.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant, SystemTime};

use escapement_tickwave_viewing::open::{
    Answer, Ask, FORMAT, MAX_REQUEST, Request, Stands, WITHIN, hand_over_in, listen,
};
use escapement_tickwave_viewing::{Listener, Places, Reply, ask_in};

/// How much longer than it should a slow machine may take.
const SLACK: Duration = Duration::from_secs(1);

/// A folder of a test's own that isn't there yet. On Windows its name alone tells it from another
/// test's.
fn folder_in(dir: &tempfile::TempDir) -> PathBuf {
    let name = dir.path().file_name().unwrap().to_str().unwrap();
    dir.path().join(format!("open{name}"))
}

fn request() -> Request {
    Request {
        recording: "/captures/it's \"one\".tickwave".into(),
        sidecar: Some("https://e.org/notes.toml".into()),
        at: Some("swd/read/377094557".into()),
        window: Some("-5us..5us".into()),
        cursors: vec!["-1us".into(), "2us".into()],
        persistence: Some("rails".into()),
        modules: vec!["/decoders/one_wire.wasm".into()],
    }
}

/// A viewer that stands as it's told to, and keeps what it took.
struct Window {
    took: Arc<Mutex<Vec<Request>>>,
    looks: Arc<AtomicUsize>,
    _listener: Listener,
}

impl Window {
    /// Used last `used` seconds after the epoch.
    fn new(places: &Places, stands: Stands, used: u64) -> Self {
        let (took, looks) = (
            Arc::<Mutex<Vec<_>>>::default(),
            Arc::<AtomicUsize>::default(),
        );
        let (taken, looked) = (Arc::clone(&took), Arc::clone(&looks));
        let used = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(used));
        let answer = move |ask, request| {
            match ask {
                Ask::Look => _ = looked.fetch_add(1, Ordering::Relaxed),
                Ask::Take => taken.lock().unwrap().push(request),
            }
            Some(Answer { stands, used })
        };
        Self {
            took,
            looks,
            _listener: listen(places, answer).unwrap(),
        }
    }

    fn took(&self) -> Vec<Request> {
        self.took.lock().unwrap().clone()
    }
}

#[test]
fn it_goes_to_the_viewer_that_has_it_and_arrives_as_it_was_given() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::only(&folder_in(&dir));
    let empty = Window::new(&places, Stands::Empty, 9);
    let has_it = Window::new(&places, Stands::HasIt, 1);
    let apart = Window::new(&places, Stands::Apart, 9);
    assert!(hand_over_in(&places, &request()));
    assert_eq!(has_it.took(), [request()]);
    assert!(empty.took().is_empty() && apart.took().is_empty());
    let bare = Request {
        recording: "/captures".into(),
        ..Request::default()
    };
    assert!(hand_over_in(&places, &bare));
    assert_eq!(has_it.took(), [request(), bare]);
}

#[test]
fn else_it_goes_to_the_empty_one_used_last() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::only(&folder_in(&dir));
    let _apart = Window::new(&places, Stands::Apart, 9);
    let windows = [3, 5, 4].map(|used| Window::new(&places, Stands::Empty, used));
    assert!(hand_over_in(&places, &request()));
    assert_eq!(windows.map(|w| w.took().len()), [0, 1, 0]);
}

#[test]
fn where_none_takes_it_nobody_is_asked_to() {
    let dir = tempfile::tempdir().unwrap();
    let folder = folder_in(&dir);
    let places = Places::only(&folder);
    assert!(!hand_over_in(&places, &request()));
    assert!(!folder.exists(), "looking makes no folder");
    let apart = Window::new(&places, Stands::Apart, 9);
    assert!(!hand_over_in(&places, &request()));
    assert_eq!(apart.looks.load(Ordering::Relaxed), 1);
    assert!(apart.took().is_empty());
}

/// A viewer that hangs costs no more than the second, and doesn't keep the recording from one that
/// answers.
#[test]
fn one_that_hangs_costs_a_second_at_the_most() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::only(&folder_in(&dir));
    let hang = |_, _| {
        std::thread::sleep(3 * WITHIN);
        None
    };
    let _hangs = listen(&places, hang).unwrap();
    let began = Instant::now();
    assert!(!hand_over_in(&places, &request()));
    assert!(began.elapsed() < WITHIN + SLACK);
    let empty = Window::new(&places, Stands::Empty, 1);
    let began = Instant::now();
    assert!(hand_over_in(&places, &request()));
    assert!(began.elapsed() < WITHIN + SLACK);
    assert_eq!(empty.took().len(), 1);
}

/// One that answers how it stands and then hangs, as its window can.
#[test]
fn one_that_hangs_as_it_takes_it_costs_a_second_at_the_most() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::only(&folder_in(&dir));
    let hang = |ask, _| {
        if ask == Ask::Take {
            std::thread::sleep(3 * WITHIN);
        }
        Some(Answer {
            stands: Stands::HasIt,
            used: None,
        })
    };
    let _hangs = listen(&places, hang).unwrap();
    let began = Instant::now();
    assert!(!hand_over_in(&places, &request()));
    assert!(began.elapsed() < WITHIN + SLACK);
}

/// Two programs started at once both find the one empty viewer: it takes one recording, and the
/// other program is told that nobody took its own.
#[test]
fn of_two_at_once_one_empty_viewer_takes_one() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::only(&folder_in(&dir));
    let looked = Arc::new(Barrier::new(2));
    let full = AtomicBool::new(false);
    let answer = move |ask, _| {
        let stands = match ask {
            Ask::Look => {
                looked.wait();
                Stands::Empty
            }
            Ask::Take if full.swap(true, Ordering::Relaxed) => Stands::Apart,
            Ask::Take => Stands::Empty,
        };
        Some(Answer { stands, used: None })
    };
    let _one = listen(&places, answer).unwrap();
    let programs = [0, 1].map(|_| {
        let places = places.clone();
        std::thread::spawn(move || hand_over_in(&places, &request()))
    });
    let took = programs.map(|p| p.join().unwrap());
    assert_eq!(took.iter().filter(|&&took| took).count(), 1, "{took:?}");
}

/// What asks finds no viewer at the socket recordings come in at, and a recording goes to none at
/// the socket questions do.
#[test]
fn neither_way_in_leads_to_the_other() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::only(&folder_in(&dir));
    let window = Window::new(&places, Stands::Empty, 1);
    let found = ask_in(&places).unwrap();
    assert!(found.replies.is_empty() && found.silent.is_empty());
    assert_eq!(window.looks.load(Ordering::Relaxed), 0);
    drop(window);
    #[cfg(windows)]
    std::thread::sleep(Duration::from_millis(200));
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let _viewing = Listener::start(&places, move || {
        count.fetch_add(1, Ordering::Relaxed);
        Reply::empty()
    })
    .unwrap();
    assert!(!hand_over_in(&places, &request()));
    assert_eq!(asked.load(Ordering::Relaxed), 0);
}

/// A connection to the one viewer in `folder`, for a test to send it what it likes.
#[cfg(unix)]
fn connect(folder: &Path) -> std::os::unix::net::UnixStream {
    let mut doors = std::fs::read_dir(folder).unwrap();
    std::os::unix::net::UnixStream::connect(doors.next().unwrap().unwrap().path()).unwrap()
}

#[cfg(windows)]
fn connect(folder: &Path) -> std::fs::File {
    const ERROR_PIPE_BUSY: i32 = 231;
    let name = folder.file_name().unwrap().to_str().unwrap();
    let path = format!(r"\\.\pipe\{name}-open-0");
    loop {
        match std::fs::File::options().read(true).write(true).open(&path) {
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                std::thread::sleep(Duration::from_millis(5));
            }
            pipe => return pipe.unwrap(),
        }
    }
}

/// What isn't a request as `Request` has it is refused whole: anything more a program might want of
/// a viewer, and anything too long. The viewer's program hears of none of it.
#[test]
fn what_is_no_request_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let folder = folder_in(&dir);
    let window = Window::new(&Places::only(&folder), Stands::Empty, 1);
    let send = |line: &str| {
        let mut program = connect(&folder);
        // It may have hung up before the last of them.
        let _ = program.write_all(line.as_bytes());
        let mut said = String::new();
        let _ = program.read_to_string(&mut said);
        said
    };
    let asked = |ask: &str, open: &str| {
        format!("{{\"format\":\"{FORMAT}\",\"ask\":\"{ask}\",\"open\":{open}}}\n")
    };
    for refused in [
        "\n".into(),
        "GET / HTTP/1.1\r\n\r\n".into(),
        format!("{}\n", "[".repeat(MAX_REQUEST - 1)),
        "{\"format\":\"tickwave-viewing/1\"}\n".into(),
        asked("take", r#"{"recording":"/a"}"#).replace(FORMAT, "tickwave-open/9"),
        asked("save", r#"{"recording":"/a"}"#),
        asked("take", "{}"),
        asked("take", r#"{"recording":"/a","save":true}"#),
        asked("take", r#"{"recording":["/a","/b"]}"#),
        asked("take", r#"{"recording":"/a"}"#).replace("\"ask\"", "\"close\":true,\"ask\""),
        asked(
            "take",
            &format!("{{\"recording\":\"/{}\"}}", "a".repeat(MAX_REQUEST)),
        ),
    ] {
        assert_eq!(send(&refused), "", "{:.80}", refused);
    }
    assert_eq!(window.looks.load(Ordering::Relaxed), 0);
    assert!(window.took().is_empty());
    let said = send(&asked("take", r#"{"recording":"/a"}"#));
    assert!(said.contains("\"stands\":\"empty\""), "{said}");
    assert_eq!(window.took().len(), 1);
}

/// A viewer that was killed leaves its socket: a recording passes it by at once, and the next viewer
/// to listen there removes it.
#[test]
#[cfg(unix)]
fn a_viewer_that_was_killed_is_passed_by() {
    let dir = tempfile::tempdir().unwrap();
    let folder = folder_in(&dir);
    let places = Places::only(&folder);
    let mut child = std::process::Command::new("true").spawn().unwrap();
    child.wait().unwrap();
    std::fs::create_dir(&folder).unwrap();
    let left = folder.join(format!("{}-00000000.open", child.id()));
    drop(std::os::unix::net::UnixListener::bind(&left).unwrap());
    let began = Instant::now();
    assert!(!hand_over_in(&places, &request()));
    assert!(began.elapsed() < WITHIN / 2, "{:?}", began.elapsed());
    assert!(left.exists());
    let window = Window::new(&places, Stands::Empty, 1);
    assert!(!left.exists());
    assert!(hand_over_in(&places, &request()));
    assert_eq!(window.took().len(), 1);
}
