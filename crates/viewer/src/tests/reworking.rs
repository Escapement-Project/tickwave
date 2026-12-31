//! A channel worked out from others in a recording that is saved already: it stands in the rows with
//! all else as it stood, in no file until Save makes one; the file that was opened is never written
//! to, and Discard shows that again.

mod digital;
mod linked;
mod undone;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::Viewer;
use escapement_tickwave_egui::view::format::annotations::persistence::Edge;
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind};
use escapement_tickwave_format::header::ContentId;

use super::adding::showing;
use super::asked::{listening, seen};
use super::carrying::{bundled, capture, edit, laid, lay, note};
use super::converting::{data, settled};
use super::deriving::{choose, form, reach};
use super::entries::{CTRL, after, tapped};
use super::preferences::wheel;
use super::saving::{names, save, saved};
use super::shaping::{node, nodes, press_own, right_click, tick, typing};
use super::*;
use crate::capture::{OPENING, UNFINISHED, UNSAVED};
use crate::testing::{Gate, Node};

const LOSE: &str = "The channels have changes that aren't saved.";
const TAKE_OUT: &str = "Take it out";

/// A copy of the fixture `name`, with its sidecar where it has one, shown; Save writes to `to` beside
/// it.
struct Shown {
    dir: tempfile::TempDir,
    ctx: Context,
    app: App,
    opened: PathBuf,
    spools: tempfile::TempDir,
}

impl Shown {
    fn new(name: &str, to: &str) -> Self {
        let sidecar = name.replace(".tickwave", ".annotations.toml");
        let mut files = vec![(name, name)];
        if name != "energy.tickwave" && crate::testing::fixture(&sidecar).is_file() {
            files.push((&sidecar, &sidecar));
        }
        let dir = copies(&files);
        let ctx = desktop_context();
        crate::testing::set_save_to(&ctx, dir.path().join(to));
        let opened = dir.path().join(name);
        let spools = tempfile::tempdir().unwrap();
        let mut app = showing(&ctx, &opened);
        app.shared.spools = spools.path().to_owned();
        let shown = capture(&mut app);
        shown.works.spools = spools.path().to_owned();
        shown.place = crate::recent::file(&opened);
        Self {
            dir,
            ctx,
            app,
            opened,
            spools,
        }
    }

    fn press(&mut self, label: &str) {
        press(&mut self.app, &self.ctx, label);
    }

    fn says(&mut self, words: &str) -> bool {
        quiet(&mut self.app, &self.ctx);
        let nodes = quiet(&mut self.app, &self.ctx);
        nodes.iter().any(|(l, _)| l == words)
    }

    fn capture(&mut self) -> &mut Capture {
        capture(&mut self.app)
    }

    /// The names of the channels shown, in the order of the rows.
    fn rows(&mut self) -> Vec<String> {
        let capture = self.capture();
        let names: Vec<String> =
            (capture.viewer()).recording(|r| r.channels().iter().map(|c| c.name.clone()).collect());
        let rows = capture.rows();
        rows.into_iter().map(|c| names[c].clone()).collect()
    }

    /// Fills in the sheet for what `make` makes of `from`, the words at its two inputs with their
    /// channels, called `name`.
    fn fill(&mut self, make: &str, from: &[(&str, &str)], name: &str) {
        form(&mut self.app, &self.ctx);
        self.press(make);
        for &(word, channel) in from {
            choose(&mut self.app, &self.ctx, word, channel);
        }
        typing(&mut self.app, &self.ctx, "Name", name);
    }

    /// Adds the channel the sheet has.
    fn add(&mut self) {
        let was = self.id();
        self.press("Add the row");
        run_until(&mut self.app, &self.ctx, SIZE, "the row", |app| {
            let capture = app.tab.capture.as_ref().unwrap();
            app.tab.opening.is_none() && capture.viewer().recording(|r| r.content_id()) != was
        });
        assert_eq!(self.app.tab.error, None);
        self.settled();
        assert!(!self.says("Worked out from others"), "the sheet shuts");
    }

    /// The entries of the menu of the row called `name`, which it opens, with all else there is.
    fn entries(&mut self, name: &str) -> Vec<Node> {
        assert!(right_click(&mut self.app, &self.ctx, name), "{name}");
        quiet(&mut self.app, &self.ctx);
        nodes(&mut self.app, &self.ctx)
    }

    /// Presses `entry`, which takes a channel out.
    fn goes(&mut self, entry: &str) {
        let was = self.id();
        self.press(entry);
        run_until(&mut self.app, &self.ctx, SIZE, "it to go", |app| {
            let capture = app.tab.capture.as_ref().unwrap();
            let id = capture.viewer().recording(|r| r.content_id());
            app.tab.error.is_some() || app.tab.opening.is_none() && id != was
        });
        assert_eq!(self.app.tab.error, None);
        self.settled();
    }

    /// Why the window says that a channel stays.
    fn stays(&mut self) -> String {
        run_until(&mut self.app, &self.ctx, SIZE, "why not", |app| {
            app.tab.error.is_some()
        });
        self.app.tab.error.clone().unwrap()
    }

    /// Takes the channel `name` out by the menu of its row.
    fn take_out(&mut self, name: &str) {
        self.entries(name);
        self.goes(TAKE_OUT);
    }

    /// Adds V × I as `name` to energy.
    fn power(&mut self, name: &str) {
        self.fill("Power", &[("Voltage", "V"), ("Current", "I")], name);
        self.add();
    }

    fn id(&mut self) -> Option<ContentId> {
        self.capture().viewer().recording(|r| r.content_id())
    }

    fn settled(&mut self) {
        settled(&mut self.app, &self.ctx, "the recording");
        run_until(&mut self.app, &self.ctx, SIZE, "the notes", |app| {
            let capture = app.tab.capture.as_ref().unwrap();
            !capture.notes_busy() && !capture.reading_notes()
        });
    }

    /// Presses Save, and waits until it has written the file.
    fn save(&mut self) {
        self.press("Save");
        run_until(&mut self.app, &self.ctx, SIZE, "the save", |app| {
            let capture = app.tab.capture.as_ref().unwrap();
            capture.saved().is_some() || capture.document().is_some_and(|d| d.problem().is_some())
        });
        let problem = self.capture().document().unwrap().problem();
        assert_eq!(problem, None);
    }

    /// Presses what discards the changes, which is off until the menu it's in has had the notes read.
    fn ask_discard(&mut self) {
        self.press("More ways to save, and to discard");
        self.settled();
        self.press("Discard the changes");
    }

    fn discard(&mut self, answer: &str) {
        self.ask_discard();
        let asks = format!("{LOSE} Discard the changes and lose them?");
        assert!(self.says(&asks), "{asks}");
        self.press(answer);
        self.settled();
    }

    /// Discards changes that notes are among.
    fn discard_both(&mut self) {
        self.ask_discard();
        self.press("Discard changes");
        self.settled();
        assert!(self.capture().stage.reworked().is_none());
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
}

/// The channels in the file `path`, each with what it is worked out from.
fn in_file(path: &Path) -> Vec<(String, bool)> {
    let viewer = Viewer::open(&Context::default(), path).unwrap();
    viewer.recording(|r| {
        let derived = |c: &ChannelInfo| matches!(c.kind, ChannelKind::Derived { .. });
        (r.channels().iter())
            .map(|c| (c.name.clone(), derived(c)))
            .collect()
    })
}

/// One added shows under what it is worked out from, with the window, the cursors, the rows and the
/// notes as they stood; Save makes a new file of it, with the notes, and leaves the one that was opened
/// as it was.
#[test]
fn one_added_shows_as_the_recording_stood_and_save_writes_it() {
    let mut s = Shown::new("energy.tickwave", "energy-Drawn.tickwave");
    let was = std::fs::read(&s.opened).unwrap();
    s.capture().set_window(480_000..960_000);
    s.capture().place_cursors([500_000, 600_000]);
    tick(&mut s.app, &s.ctx, &["range"]);
    edit(&mut s.app, &s.ctx, note(0, "here", (510_000, 520_000), &[]));

    s.fill("Power", &[("Voltage", "V"), ("Current", "I")], "P");
    let [greatest, least] = reach(&mut s.app, &s.ctx);
    assert!(
        greatest.ends_with('W') && least.ends_with('W'),
        "{greatest} {least}"
    );
    s.press("Add the row");
    run_until(&mut s.app, &s.ctx, SIZE, "why not", |app| {
        app.tab.opening.is_none() && app.tab.capture.as_ref().unwrap().works.asked.is_none()
    });
    assert!(s.says("P: there are two channels by this name"));
    typing(&mut s.app, &s.ctx, "Name", "Drawn");
    s.add();

    assert_eq!(s.rows(), ["V", "Drawn", "I", "under_range", "DIO0", "P"]);
    assert_eq!(s.capture().window(), Some(480_000..960_000));
    assert_eq!(s.capture().placed(), [Some(500_000), Some(600_000)]);
    assert!(s.capture().document().unwrap().has("here"));
    let button = save(&mut s.app, &s.ctx);
    let says = "Save energy-Drawn.tickwave with its channels, its notes and how it opens";
    assert_eq!(button.says, says);
    assert_eq!(names(s.dir.path()), ["energy.tickwave"], "in no file yet");
    let place = crate::recent::file(&s.opened);
    assert_eq!(s.capture().place, place, "what a tab kept opens");

    s.save();
    assert!(s.says("Saved"));
    let to = s.at("energy-Drawn.tickwave");
    assert_eq!(s.capture().source.file(), Some(&*to));
    let place = crate::recent::file(&to).unwrap();
    assert!(s.app.shared.recent.has(&place));
    assert_eq!(s.capture().place, Some(place));
    let there = in_file(&to);
    assert!(there.contains(&("Drawn".into(), true)), "{there:?}");
    assert_eq!(names(s.spools.path()).len(), 1, "what is still read");
    s.capture().remove_spools();
    assert_eq!(
        names(s.spools.path()),
        Vec::<String>::new(),
        "as the app ends"
    );
    s.app = showing(&s.ctx, &to);
    assert_eq!(s.rows(), ["V", "Drawn", "I", "under_range", "DIO0", "P"]);
    let files = bundled(&mut s.app);
    assert!(
        files["energy.annotations.toml"].contains("id = \"here\""),
        "{files:?}"
    );
    assert!(
        files.keys().any(|name| name.ends_with(".jsonl")),
        "its generator's"
    );
    assert_eq!(std::fs::read(&s.opened).unwrap(), was, "the one opened");
}

/// Discard opens the recording as it was opened, its view as it stands since; one whose name was left
/// empty has the next that is free.
#[test]
fn discard_opens_the_one_it_was_made_from() {
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    let (all, id) = (s.rows(), s.id());
    s.power("");
    assert_eq!(s.rows()[..3], ["V", "P 2", "I"], "P is there already");
    s.capture().set_window(480_000..960_000);
    tick(&mut s.app, &s.ctx, &["range"]);
    s.discard("Keep editing");
    assert!(s.capture().stage.reworked().is_some());
    s.discard("Discard changes");
    assert!(s.capture().stage.reworked().is_none() && !s.capture().unsaved());
    assert_eq!((s.id(), s.capture().window()), (id, Some(480_000..960_000)));
    let left: Vec<String> = all.into_iter().filter(|n| n != "range").collect();
    assert_eq!(s.rows(), left);
    let opened = s.opened.clone();
    assert_eq!(s.capture().source.file(), Some(&*opened));
    assert_eq!(names(s.dir.path()), ["energy.tickwave"]);
}

/// The notes of the sidecar beside the recording go into the one that Save makes, and a row under one
/// that is drawn over others comes under them all.
#[test]
fn the_notes_beside_it_go_into_the_recording() {
    let mut s = Shown::new("overlaid.tickwave", "drop.tickwave");
    let was = [&s.opened, &s.at("overlaid.annotations.toml")].map(|p| std::fs::read(p).unwrap());
    let all = s.rows();
    s.fill("Difference", &[("This", "V5"), ("less", "V3")], "Drop");
    s.add();
    let mut now = s.rows();
    let at = now.iter().position(|n| n == "Drop").unwrap();
    now.remove(at);
    assert_eq!(now, all);
    // The rows take a moment to come to their places.
    (0..30).for_each(|_| _ = quiet(&mut s.app, &s.ctx));
    let nodes = nodes(&mut s.app, &s.ctx);
    let top = |row: &str| node(&nodes, &format!("Move {row}")).rect.top();
    assert!(top("Rails") < top("Drop") && top("Drop") < top("I / P"));
    s.save();
    let to = s.at("drop.tickwave");
    assert!(in_file(&to).contains(&("Drop".into(), true)));
    s.app = showing(&s.ctx, &to);
    let files = bundled(&mut s.app);
    assert!(
        files["overlaid.annotations.toml"].contains("The load is on"),
        "{files:?}"
    );
    let now = [&s.opened, &s.at("overlaid.annotations.toml")].map(|p| std::fs::read(p).unwrap());
    assert_eq!(now, was, "those opened");
}

/// Discard shows the notes of the sidecar that the reader had opened over the recording's own.
#[test]
fn discard_opens_the_sidecar_that_was_open() {
    let mut s = Shown::new("overlaid.tickwave", "never.tickwave");
    let id = s.id().unwrap();
    let theirs = s.at("theirs.annotations.toml");
    let text = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n\
         [[annotation]]\nid = \"theirs\"\nstart = 100\n"
    );
    std::fs::write(&theirs, text).unwrap();
    dropping(&mut s.app, &s.ctx, std::slice::from_ref(&theirs));
    s.settled();
    let kept = s.capture().sidecar_kept();
    assert_eq!(kept, Some(theirs.display().to_string()));
    s.fill("Difference", &[("This", "V5"), ("less", "V3")], "Drop");
    s.add();
    assert_eq!(
        s.capture().sidecar_kept(),
        kept,
        "what a tab kept opens it with"
    );
    s.discard("Discard changes");
    assert_eq!(s.capture().sidecar_path(), Some(&*theirs));
    assert_eq!(s.capture().sidecar_kept(), kept);
}

/// Decoders that can't be written into the recording's notes would be in nothing that is made of it:
/// it isn't made, and the sheet, or the window for one taken out, says why.
#[test]
fn decoders_that_no_notes_take_are_not_left_behind() {
    let mut s = Shown::new("overlaid.tickwave", "never.tickwave");
    let id = s.id().unwrap();
    let text = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n\
         [[annotation]]\nid = \"mine\"\nstart = 100\nchannels = [\"NOPE\"]\n"
    );
    std::fs::write(s.at("overlaid.annotations.toml"), text).unwrap();
    let opened = s.opened.clone();
    s.app = showing(&s.ctx, &opened);
    let clock = "[[decode]]\nid = \"ticks\"\ndecoder = \"clock\"\nversion = 1\n\
                 inputs = { clock = \"EN\" }\n";
    annotations(&mut s.app, &s.ctx);
    s.capture().shelf_mut().open(None);
    s.app
        .tab
        .capture
        .as_mut()
        .unwrap()
        .decode_with(&s.ctx, Recipe::parse(clock).unwrap());
    s.settled();
    s.fill("Difference", &[("This", "V5"), ("less", "V3")], "Drop");
    s.press("Add the row");
    run_until(&mut s.app, &s.ctx, SIZE, "why not", |app| {
        app.tab.opening.is_none() && app.tab.capture.as_ref().unwrap().works.asked.is_none()
    });
    let nodes = nodes(&mut s.app, &s.ctx);
    let why = "The decoders' change can't go into the sidecar: ";
    assert!(nodes.iter().any(|n| n.value.starts_with(why)), "{nodes:?}");
    s.entries("P");
    s.press(TAKE_OUT);
    let why = format!("P can't be taken out: {why}");
    let said = s.stays();
    assert!(said.starts_with(&why), "{said}");
    assert_eq!(s.id(), Some(id));
}

/// One taken out leaves the others as they stood, and comes back where it was with Discard; Save makes
/// a new file without it. One that is recorded can't go.
#[test]
fn one_taken_out_comes_back_with_discard_and_is_not_in_what_save_writes() {
    let mut s = Shown::new("energy.tickwave", "less.tickwave");
    let was = std::fs::read(&s.opened).unwrap();
    assert!(!s.entries("V").iter().any(|n| n.label == TAKE_OUT));
    s.press("Hide it");
    s.entries("P");
    s.press("Move up");
    let all = ["I", "range", "under_range", "P", "DIO0"];
    assert_eq!(s.rows(), all);
    s.capture().set_window(480_000..960_000);

    s.take_out("P");
    let rest = ["I", "range", "under_range", "DIO0"];
    assert_eq!(s.rows(), rest);
    assert_eq!(s.capture().window(), Some(480_000..960_000));
    let says = save(&mut s.app, &s.ctx).says;
    let offers = "Save energy-without-P.tickwave with its channels";
    assert!(says.starts_with(offers), "{says}");
    s.power("Drawn");
    let with = ["I", "range", "under_range", "DIO0", "Drawn"];
    assert_eq!(s.rows(), with, "what it's from has no row to be under");
    s.discard("Discard changes");
    assert_eq!(s.rows(), all);

    press_own(&mut s.app, &s.ctx, "P");
    let nodes = nodes(&mut s.app, &s.ctx);
    let of = "It's worked out from other channels, which stay as they are";
    assert_eq!(node(&nodes, TAKE_OUT).says, of);
    s.goes(TAKE_OUT);
    s.save();
    let there = in_file(&s.at("less.tickwave"));
    let names: Vec<&str> = there.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["V", "I", "range", "under_range", "DIO0"]);
    assert_eq!(std::fs::read(&s.opened).unwrap(), was, "the one opened");
}

/// A list's small traces and the time between two wires stay of the channels they were of, though one
/// before those goes; and the traces go back to the list's own once theirs does.
#[test]
fn the_lists_stay_of_their_channels() {
    let mut s = Shown::new("overlaid.tickwave", "more.tickwave");
    for name in ["First", "Second"] {
        s.fill("Difference", &[("This", "V5"), ("less", "V3")], name);
        s.add();
    }
    s.press("1 note");
    let of = |s: &mut Shown| {
        let nodes = nodes(&mut s.app, &s.ctx);
        let of = |n: &Node| n.label.strip_prefix("Channel: ").map(str::to_owned);
        nodes.iter().find_map(of).expect("the traces' channel")
    };
    let own = of(&mut s);
    s.press(&format!("Channel: {own}"));
    let there = nodes(&mut s.app, &s.ctx);
    let second = there.iter().rposition(|n| n.label == "Second").unwrap();
    click(&mut s.app, &s.ctx, there[second].rect.center());
    assert_eq!(of(&mut s), "Second");
    s.take_out("First");
    assert_eq!(of(&mut s), "Second");
    s.take_out("Second");
    assert_eq!(of(&mut s), own);
}

/// The time between two wires is between the same ones in what Save writes, though one before them is
/// left out and one goes by another name, and again as the capture is shaped again.
#[test]
fn the_pairs_stay_between_their_wires() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("x.tickwave");
    let (ctx, mut app) = super::carrying::shaped(&data().join("import/demo-logic.vcd"), &to);
    press(&mut app, &ctx, "time between two wires");
    for end in ["From", "To"] {
        press(&mut app, &ctx, &format!("{end} wire: libsigrok.D0"));
        let there = nodes(&mut app, &ctx);
        let wire = there.iter().rfind(|n| n.label.ends_with("D2")).unwrap();
        click(&mut app, &ctx, wire.rect.center());
    }
    // The two wires, once so many pairs of theirs are read.
    let stands = |app: &mut App, name: &str| {
        comes(app, &ctx, "How long the pairs are: 780 pairs");
        for end in ["From", "To"] {
            comes(app, &ctx, &format!("{end} wire: {name}"));
        }
    };
    stands(&mut app, "libsigrok.D2");
    press(&mut app, &ctx, "Take libsigrok.D1");
    typing(&mut app, &ctx, "Name for libsigrok.D2", "CS");
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    stands(&mut app, "CS");
    in_sheet(&mut app, &ctx, "Shape again");
    stands(&mut app, "CS");
}

/// One that a note names stays, and the window says why, by its name.
#[test]
fn one_that_the_notes_name_stays() {
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    let (all, id) = (s.rows(), s.id());
    let most = note(0, "most", (510_000, 520_000), &["P"]);
    edit(&mut s.app, &s.ctx, most);
    s.entries("P");
    s.press(TAKE_OUT);
    let why =
        "P can't be taken out: the recording's notes still name P: annotation 1: no channel \"P\"";
    assert_eq!(s.stays(), why);
    assert_eq!((s.rows(), s.id()), (all, id));
}

/// Save keeps the order of the rows by the channels' names, which holds none of them there.
#[test]
fn one_in_the_order_that_save_kept_can_go() {
    let mut s = Shown::new("energy.tickwave", "mine.tickwave");
    s.power("Drawn");
    s.save();
    let mine = s.at("mine.tickwave");
    s.app = showing(&s.ctx, &mine);
    let kept = &bundled(&mut s.app)["energy.annotations.toml"];
    assert!(kept.contains("\"V\", \"Drawn\", \"I\""), "{kept}");
    s.take_out("Drawn");
    assert_eq!(s.rows(), ["V", "I", "range", "under_range", "DIO0", "P"]);
}

/// One that shares its row has no such entry, and one that another is worked out from can go alone.
#[test]
fn one_goes_by_itself() {
    let mut s = Shown::new("overlaid.tickwave", "never.tickwave");
    let beside = s.at("overlaid.annotations.toml");
    let text = std::fs::read_to_string(&beside).unwrap();
    let of = "{ channel = \"I\", series = \"verge\" }, { channel = \"P\" }";
    let turned = text.replace(of, "{ channel = \"P\" }, { channel = \"I\" }");
    assert_ne!(turned, text);
    std::fs::write(&beside, turned).unwrap();
    let opened = s.opened.clone();
    s.app = showing(&s.ctx, &opened);
    assert!(!s.entries("P / I").iter().any(|n| n.label == TAKE_OUT));
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    s.fill("Current", &[("Sensor", "V")], "Drawn");
    typing(&mut s.app, &s.ctx, "Shunt, Ω", "2");
    s.add();
    s.fill("Power", &[("Voltage", "V"), ("Current", "Drawn")], "Spent");
    s.add();
    s.take_out("Drawn");
    let rows = s.rows();
    assert!(rows.contains(&"Spent".to_owned()), "{rows:?}");
}

/// One that was over all the others comes back there.
#[test]
fn one_at_the_top_comes_back_there() {
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    for _ in 0..5 {
        s.entries("P");
        s.press("Move up");
    }
    let all = ["P", "V", "I", "range", "under_range", "DIO0"];
    assert_eq!(s.rows(), all);
    s.take_out("P");
    s.discard("Discard changes");
    assert_eq!(s.rows(), all);
}

/// While one is being made no other can go, and says so. After Cancel one can, and the sheet keeps what
/// was typed for the one that wasn't added.
#[test]
fn one_can_go_after_another_was_cancelled() {
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    s.fill("Power", &[("Voltage", "V"), ("Current", "I")], "Drawn");
    let gate = Gate::shut();
    crate::testing::hold_passes(&s.ctx, Some(Arc::clone(&gate)));
    s.press("Add the row");
    comes(&mut s.app, &s.ctx, "Cancel");
    s.press("+ Row");
    let entries = s.entries("P");
    assert!(node(&entries, TAKE_OUT).off);
    assert_eq!(node(&entries, TAKE_OUT).says, OPENING.english());
    s.press("Cancel");
    gate.open();
    quiet(&mut s.app, &s.ctx);
    s.take_out("P");
    form(&mut s.app, &s.ctx);
    let sheet = nodes(&mut s.app, &s.ctx);
    assert_eq!(node(&sheet, "Name").value, "Drawn");
}

/// Rows scrolled down stay there as Save makes the file they are read from another.
#[test]
fn the_rows_stay_as_they_were_scrolled_through_a_save() {
    let mut s = Shown::new("energy.tickwave", "mine.tickwave");
    s.power("Drawn");
    let low = egui::vec2(1280.0, 420.0);
    let mut frames = vec![vec![egui::Event::PointerMoved(egui::pos2(100.0, 300.0))]];
    frames.extend(wheel(egui::vec2(0.0, -200.0)));
    let top = |nodes: &[crate::testing::Node]| node(nodes, "Move V").rect.top();
    let at = top(&after(&mut s.app, &s.ctx, low, vec![vec![]; 30]));
    let scrolled = top(&after(&mut s.app, &s.ctx, low, frames));
    assert!(scrolled < at - 100.0, "{scrolled} from {at}");
    after(&mut s.app, &s.ctx, low, vec![tapped(egui::Key::S, CTRL)]);
    run_until(&mut s.app, &s.ctx, low, "the save", |app| {
        app.tab.capture.as_ref().unwrap().saved().is_some()
    });
    assert_eq!(
        top(&after(&mut s.app, &s.ctx, low, vec![vec![]; 2])),
        scrolled
    );
}

/// The tab, the window and another recording ask before one that no file has is lost, and say whether
/// its notes go with it.
#[test]
fn leaving_one_that_no_file_has_asks_first() {
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    s.power("Drawn");
    let asks = |s: &mut Shown, words: &str| {
        rest(&s.ctx);
        frame(&mut s.app, &s.ctx, vec![], true, None).drop_without_applying_deltas();
        assert!(
            s.says(&format!("{words} Close the window and lose them?")),
            "{words}"
        );
        s.press("Keep editing");
    };
    asks(&mut s, LOSE);
    s.app.tabs_do(&s.ctx, Do::Shut(0));
    let shuts =
        "energy.tickwave has changes to its channels that aren't saved. Close it and lose them?";
    assert!(s.says(shuts));
    s.press("Keep editing");
    let items = [Item::path(crate::testing::fixture("identify-swd.tickwave"))];
    s.app.tab.set = Some(Set::of(&[(0, None)], &[], &items));
    let listed = "identify-swd.tickwave, 524\u{a0}ms, 2 channels";
    press_listed(&mut s.app, &s.ctx, listed);
    assert!(s.says(&format!("{LOSE} Open another recording and lose them?")));
    s.press("Keep editing");
    s.app.tab.set = None;

    edit(&mut s.app, &s.ctx, note(0, "here", (510_000, 520_000), &[]));
    let both = "The channels and the annotations have changes that aren't saved.";
    asks(&mut s, both);
    s.power("Again");
    asks(&mut s, both);
}

/// Cancel leaves the recording as it was and the sheet what was typed; a note put in while one is made
/// is in what is made.
#[test]
fn a_note_made_meanwhile_is_in_it_and_cancel_leaves_all_as_it_was() {
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    let id = s.id();
    let begin = |s: &mut Shown| {
        let gate = Gate::shut();
        crate::testing::hold_passes(&s.ctx, Some(Arc::clone(&gate)));
        s.press("Add the row");
        run_until(&mut s.app, &s.ctx, SIZE, "it to be made", |_| {
            gate.reached.load(std::sync::atomic::Ordering::Relaxed) > 0
        });
        gate
    };
    s.fill("Power", &[("Voltage", "V"), ("Current", "I")], "Drawn");
    let gate = begin(&mut s);
    comes(&mut s.app, &s.ctx, "Cancel");
    s.press("Cancel");
    gate.open();
    assert!(s.app.tab.opening.is_none() && s.id() == id);
    let sheet = nodes(&mut s.app, &s.ctx);
    assert_eq!(node(&sheet, "Name").value, "Drawn");
    assert!(!node(&sheet, "Add the row").off);

    let gate = begin(&mut s);
    edit(&mut s.app, &s.ctx, note(0, "late", (510_000, 520_000), &[]));
    assert!(s.app.tab.opening.is_some(), "it is still being made");
    gate.open();
    run_until(&mut s.app, &s.ctx, SIZE, "the row", |app| {
        let capture = app.tab.capture.as_ref().unwrap();
        capture.stage.reworked().is_some()
    });
    s.settled();
    assert_eq!(s.rows()[..3], ["V", "Drawn", "I"]);
    assert!(s.capture().document().unwrap().has("late"));
    s.discard_both();
    let left = || std::fs::read_dir(s.spools.path()).unwrap().count();
    let t = std::time::Instant::now();
    while left() > 0 {
        assert!(t.elapsed() < crate::testing::HANGS, "{} spools", left());
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The reader types on in the note being written as what is made takes the recording's place.
#[test]
fn the_caret_stays_in_a_note_that_is_being_written() {
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    s.fill("Power", &[("Voltage", "V"), ("Current", "I")], "Drawn");
    let gate = Gate::shut();
    crate::testing::hold_passes(&s.ctx, Some(Arc::clone(&gate)));
    s.press("Add the row");
    run_until(&mut s.app, &s.ctx, SIZE, "it to be made", |_| {
        gate.reached.load(std::sync::atomic::Ordering::Relaxed) > 0
    });
    s.press("Write a note");
    until(&mut s.app, &s.ctx, "the form", |app| {
        app.tab.capture.as_ref().unwrap().editing()
    });
    typing(&mut s.app, &s.ctx, "What happens here", "The supply");
    let field = s.ctx.memory(|m| m.focused());
    assert!(field.is_some(), "the caret is in its words");
    gate.open();
    run_until(&mut s.app, &s.ctx, SIZE, "the row", |app| {
        let capture = app.tab.capture.as_ref().unwrap();
        capture.stage.reworked().is_some()
    });
    s.settled();
    assert_eq!(s.ctx.memory(|m| m.focused()), field);
}

/// Once a Save has made a file of it, the next writes that again without asking where; and not where
/// another program has written it since.
#[test]
fn the_next_save_writes_the_file_that_the_first_made() {
    let mut s = Shown::new("energy.tickwave", "mine.tickwave");
    s.power("Drawn");
    s.save();
    crate::testing::set_save_to(&s.ctx, s.at("another.tickwave"));
    s.power("Again");
    let says = save(&mut s.app, &s.ctx).says;
    assert!(says.starts_with("Save mine.tickwave with"), "{says}");
    s.save();
    assert_eq!(names(s.dir.path()), ["energy.tickwave", "mine.tickwave"]);
    let there = in_file(&s.at("mine.tickwave"));
    assert_eq!(
        there.iter().filter(|(_, derived)| *derived).count(),
        3,
        "{there:?}"
    );

    edit(
        &mut s.app,
        &s.ctx,
        note(0, "after", (510_000, 520_000), &[]),
    );
    s.save();
    assert!(!s.capture().unsaved());

    s.power("Third");
    std::fs::copy(&s.opened, s.at("mine.tickwave")).unwrap();
    s.press("Save");
    run_until(&mut s.app, &s.ctx, SIZE, "why not", |app| {
        let document = app.tab.capture.as_ref().unwrap().document();
        document.is_some_and(|d| d.problem().is_some())
    });
    let why = "mine.tickwave changed on disk since you saved it. Save yours in a copy of the \
               recording.";
    assert_eq!(s.capture().document().unwrap().problem(), Some(why));
    assert_eq!(in_file(&s.at("mine.tickwave")), in_file(&s.opened));
    s.press("More ways to save, and to discard");
    let alone = "Save the notes and decoders on their own…";
    assert!(!s.says(alone), "it has no file for them to be beside");
    s.press("Save a copy of the recording with the notes…");
    let idle = |app: &App| (app.tab.capture.as_ref().unwrap().document()).is_some_and(|d| d.idle());
    run_until(&mut s.app, &s.ctx, SIZE, "the copy", idle);
    let there = in_file(&s.at("another.tickwave"));
    assert!(there.contains(&("Third".into(), true)), "{there:?}");
    assert!(s.capture().unsaved());
}

/// Decoders, persistence views and which channels share a row, set up here and saved nowhere, go into the
/// one that Save makes, and not into the one that Discard opens again. Where the reader left off in one
/// no file has isn't kept.
#[test]
fn what_is_set_up_and_not_saved_goes_with_it() {
    let mut s = Shown::new("overlaid.tickwave", "drop.tickwave");
    let clock = "[[decode]]\nid = \"ticks\"\ndecoder = \"clock\"\nversion = 1\n\
                 inputs = { clock = \"EN\" }\n";
    let recipe = Recipe::parse(clock).unwrap();
    capture(&mut s.app).decode_with(&s.ctx, recipe);
    lay((&mut s.app, &s.ctx), ("EN", Edge::Rise), None, true);
    s.capture().lays().show(None);
    s.settled();
    let had = s.capture().decoders();
    assert_eq!(had.len(), 1);
    s.press("Give P a row of its own");
    s.settled();
    let shared = |app: &mut App| {
        capture(app)
            .viewer()
            .recording(|r| r.overlays().unwrap().len())
    };
    s.fill("Difference", &[("This", "V5"), ("less", "V3")], "Drop");
    s.add();
    assert_eq!(s.capture().decoders(), had);
    assert_eq!((laid(&mut s.app).len(), shared(&mut s.app)), (1, 1));
    assert!(
        s.capture().leaving().is_none(),
        "nothing to keep where he left off by"
    );
    s.save();
    assert!(s.capture().leaving().is_some());
    let mut saved = showing(&s.ctx, &s.at("drop.tickwave"));
    assert_eq!(capture(&mut saved).decoders(), had);
    assert_eq!((laid(&mut saved).len(), shared(&mut saved)), (1, 1));

    let mut s = Shown::new("overlaid.tickwave", "never.tickwave");
    s.fill("Difference", &[("This", "V5"), ("less", "V3")], "Drop");
    s.add();
    let uart = "[[decode]]\nid = \"uart\"\ndecoder = \"uart\"\nversion = 1\n\
                inputs = { line = \"EN\" }\nsettings = { baud = 600, parity = \"even\", inverted = true }\n";
    capture(&mut s.app).decode_with(&s.ctx, Recipe::parse(uart).unwrap());
    lay((&mut s.app, &s.ctx), ("EN", Edge::Rise), None, true);
    s.capture().lays().show(None);
    s.settled();
    open_list(&mut s.app, List::Errors);
    comes(&mut s.app, &s.ctx, "Expect these: Parity wrong");
    s.press("Expect these: Parity wrong");
    let (_, state, _) = s.capture().decoding().unwrap();
    assert_eq!(state.expected().len(), 1);
    s.discard_both();
    assert_eq!(s.capture().decoders(), Vec::<String>::new());
    assert!(!s.capture().unsaved());
    assert_eq!(s.capture().leaving().unwrap().now.expected, None);
}

/// The file that was opened isn't written over, even where the reader chooses it; nor is anything made
/// of it once it has changed.
#[test]
fn the_file_that_was_opened_stays() {
    let mut s = Shown::new("energy.tickwave", "energy.tickwave");
    let was = std::fs::read(&s.opened).unwrap();
    s.power("Drawn");
    s.press("Save");
    run_until(&mut s.app, &s.ctx, SIZE, "why not", |app| {
        let document = app.tab.capture.as_ref().unwrap().document();
        document.is_some_and(|d| d.problem().is_some())
    });
    let why = "Choose another name: energy.tickwave stays as it was opened.";
    assert_eq!(s.capture().document().unwrap().problem(), Some(why));
    assert_eq!(std::fs::read(&s.opened).unwrap(), was);

    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    let id = s.id();
    s.fill("Power", &[("Voltage", "V"), ("Current", "I")], "Drawn");
    // Another file in its place: what is shown still reads the one it opened.
    let other = crate::testing::fixture_bytes("overlaid.tickwave");
    escapement_tickwave_files::write(&s.opened, &other).unwrap();
    s.press("Add the row");
    run_until(&mut s.app, &s.ctx, SIZE, "why not", |app| {
        app.tab.opening.is_none() && app.tab.capture.as_ref().unwrap().works.asked.is_none()
    });
    let nodes = nodes(&mut s.app, &s.ctx);
    let why = "energy.tickwave changed on disk. Open it again first.";
    assert!(nodes.iter().any(|n| n.value == why), "{nodes:?}");
    assert_eq!(s.id(), id);
}

/// A recording that Save made of a capture can be shaped again once Discard has taken a channel out of
/// it, and not while one is in it that no file has.
#[test]
fn one_saved_from_a_capture_can_be_shaped_again_after_discard() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("made.tickwave");
    let (ctx, mut app) = super::saving::shaped(&data().join("saleae/session50-cut"), &to);
    super::saving::shaping(&mut app).unit_as("analog_1", "A");
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let mut s = Shown {
        opened: to,
        spools: tempfile::tempdir().unwrap(),
        dir,
        ctx,
        app,
    };
    let offers = |s: &mut Shown| {
        press_name(&mut s.app, &s.ctx);
        let nodes = nodes(&mut s.app, &s.ctx);
        press_name(&mut s.app, &s.ctx);
        nodes.iter().any(|n| n.label == "Shape again")
    };
    assert!(offers(&mut s));
    s.fill(
        "Power",
        &[("Voltage", "analog_0"), ("Current", "analog_1")],
        "P",
    );
    s.add();
    assert!(!offers(&mut s));
    s.discard("Discard changes");
    assert!(offers(&mut s));
    in_sheet(&mut s.app, &s.ctx, "Shape again");
    assert!(s.capture().stage.shaping().is_some());
}

/// `+ Row` offers one where the recording has an analog channel, wherever it is read from, and says why
/// not of one that is being written. Of channels without units only a digital one can be made.
#[test]
fn it_is_offered_of_a_finished_recording_with_analog_channels() {
    const ENTRY: &str = "A channel worked out from others…";
    let offered = |app: &mut App, ctx: &Context| {
        press(app, ctx, "+ Row");
        quiet(app, ctx);
        let nodes = nodes(app, ctx);
        let entry = nodes.iter().find(|n| n.label == ENTRY);
        entry.map(|n| n.off.then(|| n.says.clone()))
    };
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    assert_eq!(offered(&mut s.app, &s.ctx), Some(None));
    let mut s = Shown::new("identify-swd.tickwave", "never.tickwave");
    assert_eq!(offered(&mut s.app, &s.ctx), None);
    let unitless = tempfile::tempdir().unwrap();
    let to = unitless.path().join("made.tickwave");
    let (ctx, mut made) = super::saving::shaped(&data().join("import/demo-analog.sr"), &to);
    press(&mut made, &ctx, "Save");
    saved(&mut made, &ctx);
    assert_eq!(offered(&mut made, &ctx), Some(None));
    press(&mut made, &ctx, "A channel worked out from others…");
    comes(&mut made, &ctx, "Set its levels");

    let mut growing = super::following::Window::new();
    let why = offered(&mut growing.app, &growing.ctx);
    assert_eq!(why, Some(Some(UNFINISHED.english().to_owned())));

    let bytes = crate::testing::fixture_bytes("energy.tickwave");
    let server = site(vec![("energy.tickwave".into(), bytes)]);
    let (ctx, mut linked) = (desktop_context(), app(None));
    linked.tab.open_address(
        &mut linked.shared,
        &ctx,
        server.url("/f/energy.tickwave"),
        None,
        OpenAt::default(),
    );
    settled(&mut linked, &ctx, "the address");
    assert_eq!(offered(&mut linked, &ctx), Some(None));
}

/// What takes a recording's file, or puts other notes in its place, waits until Save has made one.
#[test]
fn what_takes_its_file_waits_for_save() {
    let mut s = Shown::new("energy.tickwave", "mine.tickwave");
    let off = |s: &mut Shown, by: &str, entries: &[&str]| {
        s.press(by);
        quiet(&mut s.app, &s.ctx);
        let nodes = nodes(&mut s.app, &s.ctx);
        s.press(by);
        let off = |entry: &&str| {
            let node = nodes.iter().find(|n| n.label == *entry).expect(entry);
            node.off && node.says == UNSAVED.english()
        };
        entries.iter().map(off).collect::<Vec<_>>()
    };
    let own = [
        "Open annotations from a file…",
        "Reset the view to how it was saved",
    ];
    let pages = ["Copy for a page", "Open in the browser"];
    let joins = ["Add a recording to this one…"];
    s.power("Drawn");
    assert_eq!(off(&mut s, "energy", &own), [true, true]);
    assert_eq!(off(&mut s, "Send it", &pages), [true, true]);
    assert_eq!(off(&mut s, "+ Row", &joins), [true]);
    s.save();
    assert_eq!(off(&mut s, "mine", &own), [false, false]);
    assert_eq!(off(&mut s, "Send it", &pages), [false, false]);
    assert_eq!(off(&mut s, "+ Row", &joins), [false]);
}

/// A program that asks is told which file it was made from, and that it isn't in that.
#[test]
fn a_program_is_told_that_no_file_has_it() {
    let mut s = Shown::new("energy.tickwave", "mine.tickwave");
    let (_dir, places) = listening(&s.ctx, &mut s.app);
    s.power("Drawn");
    let shown = seen(&mut s.app, &s.ctx, &places);
    assert!(!shown.recording.saved);
    assert_eq!(shown.recording.name, "energy.tickwave");
    assert_eq!(shown.recording.made_of, [s.opened.display().to_string()]);
    assert_eq!((shown.recording.path, shown.recording.id), (None, None));
    assert!(shown.channels.iter().any(|c| c.name == "Drawn"));
    s.save();
    let shown = seen(&mut s.app, &s.ctx, &places);
    assert!(shown.recording.saved && shown.recording.id.is_some());
    let to = s.at("mine.tickwave").display().to_string();
    assert_eq!(shown.recording.path, Some(to));
}
