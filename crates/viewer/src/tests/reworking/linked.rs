//! The same of a recording read by its address: all of it is fetched once the sheet draws from it, and
//! Save writes a whole recording.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::super::saving::problem;
use super::*;
use crate::http::tests::{Asked, Reply, Server, head, ranged, serve};
use crate::testing::{HANGS, fixture_bytes};

const DOWNLOADS: &str = "Downloading energy.tickwave";
const ALONE: &str = "Save the notes and decoders on their own…";

/// The recording at `url`, with the sidecar at `sidecar`, opened with little of it kept, and fetched by
/// 4 KiB a request where all of it is needed; Save writes to `to`.
fn linked(url: &str, sidecar: Option<String>, to: &str) -> Shown {
    let dir = tempfile::tempdir().unwrap();
    let ctx = desktop_context();
    crate::testing::set_save_to(&ctx, dir.path().join(to));
    let spools = tempfile::tempdir().unwrap();
    let mut app = app(None);
    app.shared.spools = spools.path().to_owned();
    READING.set(|o| http::Options {
        tail: 1 << 10,
        page: 1 << 10,
        end: 8 << 10,
        piece: 4 << 10,
        ahead: 0..=0,
        ..o
    });
    let (url, at) = (url.to_owned(), OpenAt::default());
    (app.tab).open_address(&mut app.shared, &ctx, url, sidecar, at);
    READING.set(|o| o);
    let opened = PathBuf::new();
    let mut shown = Shown {
        dir,
        ctx,
        app,
        opened,
        spools,
    };
    shown.settled();
    // An empty tab, which stood there before, draws its examples from there.
    let spools = shown.spools.path().to_owned();
    run_until(&mut shown.app, &shown.ctx, SIZE, "no copy yet", |_| {
        names(&spools).is_empty()
    });
    shown
}

/// Serves energy at its address, but where `answers` has another answer for a request once it is open.
struct Energy {
    server: Server,
    opened: Arc<AtomicBool>,
}

impl Energy {
    fn new(answers: impl Fn(&Asked) -> Option<Reply> + Send + Sync + 'static) -> Self {
        let (file, opened) = (
            fixture_bytes("energy.tickwave"),
            Arc::new(AtomicBool::new(false)),
        );
        let is_open = Arc::clone(&opened);
        let server = serve(move |asked| {
            let other = is_open.load(Ordering::SeqCst).then(|| answers(asked));
            other
                .flatten()
                .unwrap_or_else(|| ranged(&file, asked, "\"v1\""))
        });
        Self { server, opened }
    }

    fn open(&self, to: &str) -> Shown {
        let shown = linked(&self.server.url("/f/energy.tickwave"), None, to);
        self.opened.store(true, Ordering::SeqCst);
        shown
    }
}

/// The sheet with what makes a power of energy's two channels, without a name yet.
fn power(s: &mut Shown) {
    form(&mut s.app, &s.ctx);
    s.press("Power");
    choose(&mut s.app, &s.ctx, "Voltage", "V");
    choose(&mut s.app, &s.ctx, "Current", "I");
}

/// Energy, of which the second 4 KiB don't come until the gate opens.
fn slow() -> (Energy, Arc<Gate>) {
    let gate = Gate::shut();
    let holds = Arc::clone(&gate);
    let energy = Energy::new(move |asked| {
        if asked.range.as_deref() == Some("bytes=4096-8191") {
            holds.pass();
        }
        None
    });
    (energy, gate)
}

/// The picture has the whole of it fetched, once, and nothing is fetched for what is made of it. No
/// sidecar alone is offered before Save, which writes the whole recording, and the copy goes.
#[test]
fn all_of_it_is_fetched_for_the_picture_and_save_writes_a_recording() {
    let energy = Energy::new(|_| None);
    let mut s = energy.open("mine.tickwave");
    let ways = |s: &mut Shown| {
        s.press("More ways to save, and to discard");
        let there = s.says(ALONE);
        s.press("More ways to save, and to discard");
        there
    };
    edit(&mut s.app, &s.ctx, note(0, "here", (510_000, 520_000), &[]));
    assert!(ways(&mut s), "of its notes");

    s.fill("Power", &[("Voltage", "V"), ("Current", "I")], "Drawn");
    let [greatest, _] = reach(&mut s.app, &s.ctx);
    assert!(greatest.ends_with('W'), "{greatest}");
    let copy = s.capture().source.spool().unwrap().to_owned();
    assert_eq!(
        std::fs::read(&copy).unwrap(),
        fixture_bytes("energy.tickwave")
    );
    let asked = energy.server.counts();
    s.add();
    assert_eq!(energy.server.counts(), asked);
    assert_eq!(s.rows()[..3], ["V", "Drawn", "I"]);
    assert!(s.capture().document().unwrap().has("here"));
    assert!(!ways(&mut s), "no file has it yet");
    let says = "Save energy-Drawn.tickwave with its channels, its notes and how it opens";
    assert_eq!(save(&mut s.app, &s.ctx).says, says);

    s.save();
    let to = s.at("mine.tickwave");
    assert_eq!(s.capture().source.file(), Some(&*to));
    assert!(in_file(&to).contains(&("Drawn".into(), true)));
    assert!(!copy.exists());
    s.app = showing(&s.ctx, &to);
    assert!(bundled(&mut s.app)["energy.annotations.toml"].contains("id = \"here\""));
}

/// Discard shows the recording at its address again, with the sidecar at its own, from what is here of
/// it; and the sidecar's notes go into what Save writes.
#[test]
fn discard_goes_back_to_the_address() {
    let file = |name: &str| (name.to_owned(), fixture_bytes(name));
    let notes = "overlaid.annotations.toml";
    let server = site(vec![file("overlaid.tickwave"), file(notes)]);
    let [url, beside] = ["overlaid.tickwave", notes].map(|f| server.url(&format!("/f/{f}")));
    let mut s = linked(&url, Some(beside.clone()), "drop.tickwave");
    let (id, rows) = (s.id(), s.rows());
    s.fill("Difference", &[("This", "V5"), ("less", "V3")], "Drop");
    s.add();
    let asked = server.counts();
    s.discard("Discard changes");
    assert_eq!((s.id(), s.rows()), (id, rows));
    assert_eq!(s.capture().at(), Some(url));
    assert_eq!(s.capture().sidecar_kept(), Some(beside));
    assert_eq!(server.counts(), asked);

    s.fill("Difference", &[("This", "V5"), ("less", "V3")], "Drop");
    s.add();
    s.save();
    let to = s.at("drop.tickwave");
    assert!(in_file(&to).contains(&("Drop".into(), true)));
    s.app = showing(&s.ctx, &to);
    assert!(bundled(&mut s.app)[notes].contains("The load is on"));
}

/// One that is there already can be taken out, for which all of the recording is fetched too.
#[test]
fn one_there_already_can_go() {
    let energy = Energy::new(|_| None);
    let mut s = energy.open("less.tickwave");
    s.take_out("P");
    assert!(!s.rows().contains(&"P".to_owned()));
    s.save();
    let there = in_file(&s.at("less.tickwave"));
    let names: Vec<&str> = there.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["V", "I", "range", "under_range", "DIO0"]);
}

/// While it comes the sheet says after a moment how much there is of it, where the picture will be; and
/// what adds the row says so in the window, until Cancel or until all of it is here.
#[test]
fn how_much_has_come_is_said() {
    let (energy, gate) = slow();
    let mut s = energy.open("never.tickwave");
    power(&mut s);
    let time = |s: &Shown| s.ctx.input(|i| i.time);
    let filled = time(&s);
    let count = "4.0\u{a0}KiB of 18\u{a0}KiB";
    comes(&mut s.app, &s.ctx, DOWNLOADS);
    assert!(time(&s) - filled > 0.15, "{}", time(&s) - filled);
    assert!(s.says(count));
    typing(&mut s.app, &s.ctx, "Name", "Drawn");
    let begins = |s: &mut Shown| {
        s.press("Add the row");
        comes(&mut s.app, &s.ctx, &format!("{DOWNLOADS}: {count}"));
    };
    begins(&mut s);
    comes(&mut s.app, &s.ctx, "Cancel");
    s.press("Cancel");
    assert!(s.app.tab.opening.is_none() && s.says("Worked out from others"));

    let encodes = Gate::shut();
    crate::testing::hold_passes(&s.ctx, Some(Arc::clone(&encodes)));
    begins(&mut s);
    gate.open();
    comes(&mut s.app, &s.ctx, "Encoding");
    encodes.open();
    s.settled();
    assert_eq!(s.rows()[..3], ["V", "Drawn", "I"]);
}

/// The sheet shut, no more is asked for than what is under way. What has come goes with the app, even
/// while more comes.
#[test]
fn shutting_the_sheet_stops_it() {
    let (energy, gate) = slow();
    let mut s = energy.open("never.tickwave");
    s.fill("Power", &[("Voltage", "V"), ("Current", "I")], "Drawn");
    comes(&mut s.app, &s.ctx, DOWNLOADS);
    let escape = tapped(egui::Key::Escape, egui::Modifiers::NONE);
    after(&mut s.app, &s.ctx, SIZE, vec![escape]);
    assert!(!s.says("Worked out from others"));
    let copy = s.spools.path().join(&names(s.spools.path())[0]);
    let came = || std::fs::metadata(&copy).unwrap().len();
    assert_eq!(came(), 4096);
    gate.open();
    let began = Instant::now();
    while came() < 8192 {
        assert!(began.elapsed() < HANGS);
        std::thread::sleep(Duration::from_millis(1));
    }
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(came(), 8192);

    let (energy, gate) = slow();
    let mut s = energy.open("never.tickwave");
    s.fill("Power", &[("Voltage", "V"), ("Current", "I")], "Drawn");
    comes(&mut s.app, &s.ctx, DOWNLOADS);
    assert_eq!(names(s.spools.path()).len(), 1);
    drop(s.app);
    assert_eq!(names(s.spools.path()), Vec::<String>::new());
    gate.open();
}

/// One that doesn't come is said in the sheet, which stays as it is, and Add tries again.
#[test]
fn one_that_does_not_come_is_said_and_tried_again() {
    let down = Arc::new(AtomicBool::new(true));
    let energy = {
        let down = Arc::clone(&down);
        Energy::new(move |_| {
            let none = || Reply::Answer {
                head: head("503 Service Unavailable", &[("Content-Length", "0".into())]),
                body: Vec::new(),
            };
            down.load(Ordering::SeqCst).then(none)
        })
    };
    let mut s = energy.open("never.tickwave");
    power(&mut s);
    let url = energy.server.url("/f/energy.tickwave");
    let why = format!("The server answered 503 for {url}.");
    comes(&mut s.app, &s.ctx, &why);
    // Which has it tried again, and the sheet is taller where it says why.
    typing(&mut s.app, &s.ctx, "Name", "Drawn");
    comes(&mut s.app, &s.ctx, &why);
    down.store(false, Ordering::SeqCst);
    s.add();
    assert_eq!(s.rows()[..3], ["V", "Drawn", "I"]);
    assert_eq!(problem(&s.app), None);
}
