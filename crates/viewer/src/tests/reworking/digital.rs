//! A digital channel made from an analog one, in a recording and in a capture being set up: the ways to
//! the form for its levels, what its Add does, and how it's changed and taken out again.

use std::sync::atomic::AtomicBool;

use egui::accesskit::Role;
use escapement_tickwave_format::model::Levels;

use super::super::deriving::{added, list, rows, shaped};
use super::super::following;
use super::super::shaping::type_into;
use super::*;
use crate::testing::HANGS;

/// What `is` finds among what shows, once it's there.
pub(super) fn comes_to<T>(
    app: &mut App,
    ctx: &Context,
    what: &str,
    is: impl Fn(&[Node]) -> Option<T>,
) -> T {
    let started = std::time::Instant::now();
    loop {
        run_until(app, ctx, SIZE, what, |_| true);
        let nodes = nodes(app, ctx);
        if let Some(found) = is(&nodes) {
            return found;
        }
        let words = |n: &Node| format!("{:?} {} {}", n.role, n.label, n.value);
        assert!(
            started.elapsed() < HANGS,
            "{what} in {:#?}",
            nodes.iter().map(words).collect::<Vec<_>>()
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The form as it stands once its edges are counted: its name, its levels as their fields read, and
/// how many edges there are.
pub(super) fn form_says(app: &mut App, ctx: &Context) -> [String; 4] {
    comes_to(app, ctx, "the form", |nodes| {
        let field = |label| {
            let is = |n: &&Node| n.role == Role::TextInput && n.label == label;
            nodes.iter().find(is).map(|n| n.value.clone())
        };
        let count = nodes.iter().find_map(|n| n.value.strip_suffix(" edges"));
        let count = count.filter(|count| *count != "\u{2026}");
        Some([
            field("Name")?,
            field("High from")?,
            field("Low from")?,
            count?.to_owned(),
        ])
    })
}

/// A field's level in thousandths of its unit: how many zeros it has is its row's to say.
fn milli(field: &str) -> f64 {
    let (figure, unit) = field.split_once(' ').unwrap();
    let figure: f64 = figure.parse().unwrap();
    match unit.starts_with('m') {
        true => figure,
        false => figure * 1000.0,
    }
}

fn has_form(app: &mut App, ctx: &Context) -> bool {
    nodes(app, ctx).iter().any(|n| n.label == "High from")
}

fn escape(app: &mut App, ctx: &Context) {
    let escape = vec![super::super::shaping::key(egui::Key::Escape)];
    frame(app, ctx, escape, false, None).drop_without_applying_deltas();
    quiet(app, ctx);
}

/// Has the form's button do what it says once that can be pressed.
pub(super) fn press_on(app: &mut App, ctx: &Context, button: &str) {
    comes_to(app, ctx, button, |nodes| {
        nodes
            .iter()
            .any(|n| n.label == button && !n.off)
            .then_some(())
    });
    press(app, ctx, button);
}

/// The levels that the recording shown keeps of its channel `name`.
pub(super) fn levels(capture: &Capture, name: &str) -> Option<Levels> {
    capture.viewer().recording(|r| {
        let channel = r.channels().iter().position(|c| c.name == name)?;
        r.shaping(channel)?.levels.clone()
    })
}

pub(super) fn at(of: &str, low: &str, high: &str) -> Option<Levels> {
    Some(Levels {
        of: of.into(),
        low: low.into(),
        high: high.into(),
    })
}

/// Each time the channel `name` goes from one level to the other.
fn edges(capture: &Capture, name: &str) -> Vec<i64> {
    let read = |r: &escapement_tickwave_egui::view::Recording| {
        let channel = r.channels().iter().position(|c| c.name == name).unwrap();
        r.edges(channel, 0, r.length(), &AtomicBool::new(false))
            .unwrap()
            .1
    };
    capture.viewer().recording(read)
}

impl Shown {
    fn form_says(&mut self) -> [String; 4] {
        form_says(&mut self.app, &self.ctx)
    }

    fn has_form(&mut self) -> bool {
        has_form(&mut self.app, &self.ctx)
    }

    /// Opens the form from the menu of the row `name`.
    fn digital_from(&mut self, name: &str) {
        self.entries(name);
        self.press(&format!("Digital from {name}…"));
    }

    /// Opens the form for other levels of `name` from the menu of its row.
    fn form_after_change(&mut self, name: &str) -> [String; 4] {
        self.entries(name);
        self.press("Change its levels…");
        self.form_says()
    }

    fn types(&mut self, field: &str, text: &str) {
        typing(&mut self.app, &self.ctx, field, text);
    }

    /// Has the form's `button` make the recording anew.
    fn makes(&mut self, button: &str) {
        press_on(&mut self.app, &self.ctx, button);
        comes_to(&mut self.app, &self.ctx, "the form gone", |nodes| {
            (!nodes.iter().any(|n| n.label == "High from")).then_some(())
        });
        assert_eq!(self.app.tab.error, None);
        self.settled();
    }

    /// Whether the sheet of the channel `name` says `says`; it shuts it again.
    fn sheet_says(&mut self, name: &str, says: &str) -> bool {
        press_own(&mut self.app, &self.ctx, name);
        let there = self.says(says);
        press_own(&mut self.app, &self.ctx, name);
        there
    }

    /// Adds a digital channel `name` from I.
    fn digital(&mut self, name: &str, high: &str, low: &str) {
        self.digital_from("I");
        self.form_says();
        self.types("Low from", low);
        self.types("High from", high);
        self.types("Name", name);
        self.makes("Add the row");
    }
}

const FROM: &str = "from I: high from 1.6 mA, low from 1.2 mA";

/// The menu of an analog row has the form on its trace, with a free name and a count of the edges its
/// levels give; its Add puts the channel under the one it's from, with all else as it stood; its sheet
/// says its levels, and so does that of the one in the file that Save makes, which can be taken out.
#[test]
fn one_from_a_traces_menu_joins_the_recording_and_says_its_levels() {
    let mut s = Shown::new("energy.tickwave", "energy-Up.tickwave");
    let all = s.rows();
    s.capture().set_window(480_000..960_000);
    s.digital_from("V");
    assert_eq!(s.form_says()[0], "V digital");
    s.digital_from("I");
    assert_eq!(
        s.form_says()[0],
        "I digital",
        "one form, where it was last asked for"
    );
    s.types("Low from", "1.2 mA");
    s.types("High from", "1.6 mA");
    s.types("Name", "Up");
    let [.., count] = s.form_says();
    s.makes("Add the row");

    let under = |all: &[String]| {
        let mut rows = all.to_vec();
        rows.insert(2, "Up".into());
        rows
    };
    assert_eq!(
        (&all[..2], s.rows()),
        (&["V".into(), "I".into()][..], under(&all))
    );
    assert_eq!(s.capture().window(), Some(480_000..960_000));
    assert_eq!(levels(s.capture(), "Up"), at("I", "0.0012", "0.0016"));
    assert_eq!(edges(s.capture(), "Up").len().to_string(), count);
    assert!(s.sheet_says("Up", FROM));
    let entries = s.entries("Up");
    assert!(entries.iter().all(|n| !n.label.starts_with("Digital from")));
    escape(&mut s.app, &s.ctx);

    s.save();
    let to = s.at("energy-Up.tickwave");
    s.app = showing(&s.ctx, &to);
    assert_eq!(s.rows(), under(&all));
    assert!(s.sheet_says("Up", FROM));
    s.take_out("Up");
    assert_eq!(s.rows(), all);
}

/// Its menu opens the form again as it was, in the place of its row, for other levels or another name;
/// it stays where it stood, and is in the recording once.
#[test]
fn its_levels_and_its_name_change_in_its_place() {
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    s.digital("Up", "1.6 mA", "1.2 mA");
    s.entries("Up");
    s.press("Move down");
    escape(&mut s.app, &s.ctx);
    let stood = s.rows();
    let below = stood.iter().position(|n| n == "Up").unwrap();
    assert!(below > 2, "not where a new one goes: {stood:?}");
    let id = s.id();
    let [name, high, low, _] = s.form_after_change("Up");
    assert_eq!((&*name, milli(&high), milli(&low)), ("Up", 1.6, 1.2));
    assert!(!s.says("Add the row"));
    s.press("Change the row");
    quiet(&mut s.app, &s.ctx);
    assert!(!s.has_form() && s.id() == id, "nothing to change");

    s.form_after_change("Up");
    s.types("High from", "1.7 mA");
    s.makes("Change the row");
    assert_eq!(s.rows(), stood);
    assert_eq!(levels(s.capture(), "Up"), at("I", "0.0012", "0.0017"));

    s.form_after_change("Up");
    s.types("Name", "Down");
    s.makes("Change the row");
    let mut now = stood;
    now[below] = "Down".into();
    assert_eq!(s.rows(), now);
    assert_eq!(levels(s.capture(), "Down"), at("I", "0.0012", "0.0017"));
}

/// Why a channel can't be made is said in the form, which stays; Escape puts that away, and leaves the
/// recording as it was.
#[test]
fn the_form_says_why_it_cant_be_made_and_escape_leaves_all_as_it_was() {
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    let (all, id) = (s.rows(), s.id());
    s.digital_from("I");
    s.form_says();
    s.types("Name", "V");
    press_on(&mut s.app, &s.ctx, "Add the row");
    let why = "V: there are two channels by this name";
    comes_to(&mut s.app, &s.ctx, why, |nodes| {
        nodes.iter().any(|n| n.value == why).then_some(())
    });
    assert!(s.has_form());
    assert_eq!(s.app.tab.error, None, "once");
    s.types("Name", "Free");
    assert!(!s.says(why));
    // Out of the field, then out of the form.
    for _ in 0..2 {
        escape(&mut s.app, &s.ctx);
    }
    assert!(!s.has_form());
    assert_eq!((s.rows(), s.id()), (all, id));
    assert!(s.capture().stage.reworked().is_none());
}

/// The sheet beside `+ Row` has a digital one as its fourth kind, with the channel it's from alone; one
/// without a row gets that, and keeps it.
#[test]
fn the_sheet_leads_to_the_form_on_the_channel_chosen() {
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    tick(&mut s.app, &s.ctx, &["I"]);
    assert!(!s.rows().contains(&"I".into()));
    form(&mut s.app, &s.ctx);
    s.press("Digital");
    let sheet = nodes(&mut s.app, &s.ctx);
    assert!(
        !sheet
            .iter()
            .any(|n| n.label == "Add the row" || n.label == "Name")
    );
    choose(&mut s.app, &s.ctx, "From", "I");
    s.press("Set its levels");
    let now = nodes(&mut s.app, &s.ctx);
    assert!(
        !now.iter().any(|n| n.label == "Set its levels"),
        "the sheet shuts at once"
    );
    assert_eq!(s.form_says()[0], "I digital");
    assert!(s.rows().contains(&"I".into()));
    escape(&mut s.app, &s.ctx);
    escape(&mut s.app, &s.ctx);
    assert!(!s.has_form() && s.rows().contains(&"I".into()));
}

/// One from a channel that shares a row stands under that row, wherever the channel is in the list.
#[test]
fn one_from_a_shared_row_stands_under_it() {
    let mut s = Shown::new("overlaid.tickwave", "never.tickwave");
    assert_eq!(s.rows(), ["V5", "V3", "V1", "I", "EN", "P"]);
    form(&mut s.app, &s.ctx);
    s.press("Digital");
    choose(&mut s.app, &s.ctx, "From", "P");
    s.press("Set its levels");
    s.form_says();
    s.makes("Add the row");
    assert_eq!(s.rows(), ["V5", "V3", "V1", "I", "P digital", "EN", "P"]);
}

/// The form stays as it stands while another channel is added, on the same trace, and goes with that
/// one's row.
#[test]
fn the_form_stays_on_its_trace_as_another_channel_joins() {
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    s.digital("Up", "1.6 mA", "1.2 mA");
    s.form_after_change("Up");
    s.types("High from", "1.7 mA");
    let count = s.form_says()[3].clone();
    form(&mut s.app, &s.ctx);
    s.press("Power");
    s.press("Add the row");
    run_until(&mut s.app, &s.ctx, SIZE, "the power", |app| {
        let capture = app.tab.capture.as_ref().unwrap();
        capture
            .viewer()
            .recording(|r| r.channels().iter().any(|c| c.name == "P 2"))
    });
    s.settled();
    let [name, high, low, now] = s.form_says();
    assert_eq!((&*name, milli(&high), milli(&low)), ("Up", 1.7, 1.2));
    assert_eq!(now, count);
    s.makes("Change the row");
    assert_eq!(levels(s.capture(), "Up"), at("I", "0.0012", "0.0017"));
    s.digital_from("I");
    s.form_says();
    // Nor does it come back with that.
    for _ in 0..2 {
        tick(&mut s.app, &s.ctx, &["I"]);
        assert!(!s.has_form());
    }
}

/// Under another name it keeps what its row had: its place at the top, its height and the row of how
/// long its pulses last.
#[test]
fn another_name_leaves_its_row_as_it_was() {
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    s.digital("Up", "1.6 mA", "1.2 mA");
    s.entries("Up");
    s.press("Keep it at the top");
    s.entries("Up");
    s.press("A row of how long each pulse lasts");
    let at = |s: &mut Shown, name: &str| {
        let channel = |r: &escapement_tickwave_egui::view::Recording| r.channel(name).unwrap();
        s.capture().viewer().recording(channel)
    };
    let up = at(&mut s, "Up");
    s.capture().rows_mut().0.insert(up, 91.5);
    s.form_after_change("Up");
    s.types("Name", "Down");
    s.makes("Change the row");
    let down = at(&mut s, "Down");
    assert_eq!(s.capture().rows_mut().0.get(&down), Some(&91.5));
    let entries = s.entries("Down");
    for words in [
        "Let it scroll with the rest",
        "Take away the row of how long each pulse lasts",
    ] {
        assert!(entries.iter().any(|n| n.label == words), "{words}");
    }
}

/// A note on it stays on it as its levels change; its name can't change while the note has it.
#[test]
fn a_note_on_it_keeps_its_name() {
    let mut s = Shown::new("energy.tickwave", "never.tickwave");
    s.digital("Up", "1.6 mA", "1.2 mA");
    edit(
        &mut s.app,
        &s.ctx,
        note(0, "on-it", (510_000, 520_000), &["Up"]),
    );
    s.settled();
    s.form_after_change("Up");
    s.types("High from", "1.7 mA");
    s.makes("Change the row");
    assert!(s.capture().document().unwrap().has("on-it"));
    s.form_after_change("Up");
    s.types("Name", "Down");
    press_on(&mut s.app, &s.ctx, "Change the row");
    comes_to(&mut s.app, &s.ctx, "why not", |nodes| {
        let says = |n: &Node| n.value.contains("notes still name Up");
        nodes.iter().any(says).then_some(())
    });
    assert!(s.has_form() && s.app.tab.error.is_none());
}

/// Of a recording that is still being written the entry says why not.
#[test]
fn a_recording_being_written_says_why_not() {
    let mut growing = following::Window::new();
    assert!(right_click(&mut growing.app, &growing.ctx, "V"));
    quiet(&mut growing.app, &growing.ctx);
    let nodes = nodes(&mut growing.app, &growing.ctx);
    let entry = node(&nodes, "Digital from V…");
    assert_eq!((entry.off, &*entry.says), (true, UNFINISHED.english()));
}

/// A table with a column of voltages, 0.2 V and 3 V by turns for 20 rows of a microsecond each, and one
/// of 0 and 1.
fn table(dir: &Path) -> PathBuf {
    let mut text = "Time [s],V [V],D\n".to_owned();
    for i in 0..200 {
        let on = i / 20 % 2;
        let volts = ["0.2", "3.0"][on];
        text += &format!("{:.6},{volts},{on}\n", i as f64 * 1e-6);
    }
    let path = dir.join("one.csv");
    std::fs::write(&path, text).unwrap();
    path
}

/// In a capture being set up, whose one analog channel the sheet needn't ask for, the new channel lies
/// where that one does, moved and trimmed, and Save writes it so.
#[test]
fn one_in_a_capture_being_set_up_lies_as_its_channel_does() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("one.tickwave");
    let (ctx, mut app) = (desktop_context(), app(None));
    crate::testing::set_save_to(&ctx, to.clone());
    dropping(&mut app, &ctx, &[table(dir.path())]);
    settled(&mut app, &ctx, "the conversion");
    let (v, _) = list(&mut app).channel_named("V").unwrap();
    list(&mut app).shape.set_offset(v, 7);
    list(&mut app).shape.set_keep(v, Some(30..150));

    form(&mut app, &ctx);
    press(&mut app, &ctx, "Digital");
    let [name, .., count] = form_says(&mut app, &ctx);
    assert_eq!(
        [&*name, &*count],
        ["V digital", "9"],
        "edges of the whole of V"
    );
    let beside = nodes(&mut app, &ctx);
    let flags = beside.iter().filter(|n| n.role == Role::Slider);
    let left = flags.map(|n| n.rect.left()).fold(f32::INFINITY, f32::min);
    let field = |name: &str| beside.iter().find(|n| n.label == name).map(|n| n.rect);
    assert!(
        field("Name for V").unwrap().right() < left,
        "clear of the flags"
    );
    assert_eq!(field("Unit for V"), None);
    typing(&mut app, &ctx, "High from", "2 V");
    typing(&mut app, &ctx, "Low from", "1 V");
    typing(&mut app, &ctx, "Name", "RX");
    press_on(&mut app, &ctx, "Add the row");
    added(&mut app, &ctx);
    assert!(!has_form(&mut app, &ctx));
    assert_eq!(rows(&app), ["V", "RX", "D"]);
    let (rx, _) = list(&mut app).channel_named("RX").unwrap();
    let shape = &list(&mut app).shape;
    assert_eq!((shape.offset(rx), shape.keep(rx)), (7, Some(30..150)));
    let stand = list(&mut app).stand();
    let names = app.tab.capture.as_ref().unwrap().own_names();
    let rows = stand.rows.iter();
    let own = rows.map(|r| (&*names[r.channel], r.offset, r.keep.clone()));
    let own: Vec<_> = own.collect();
    // So that Undo has the one channel to say.
    let alone = [("V", 7, Some(30..150)), ("RX", 0, None), ("D", 0, None)];
    assert_eq!(own, alone);
    let grips = nodes(&mut app, &ctx);
    let grip = |name: &str| {
        grips
            .iter()
            .any(|n| n.label.starts_with(&format!("Move {name},")))
    };
    assert_eq!((grip("V"), grip("RX")), (true, false));

    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let shown = app.tab.capture.as_ref().unwrap();
    assert_eq!(levels(shown, "RX"), at("V", "1", "2"));
    // Where it turns is as the whole capture has it.
    let turns: Vec<i64> = (2..=7).map(|turn| turn * 20 + 7).collect();
    assert_eq!(edges(shown, "RX"), turns);
}

/// There its sheet has the way to its levels beside Remove; it keeps its place under another name, and
/// goes by the name typed for the channel it's from.
#[test]
fn one_in_a_capture_being_set_up_changes_in_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = shaped(&dir.path().join("rx.tickwave"));
    assert!(right_click(&mut app, &ctx, "VI"));
    press(&mut app, &ctx, "Digital from VI…");
    assert_eq!(form_says(&mut app, &ctx)[0], "VI digital");
    typing(&mut app, &ctx, "Low from", "10 mV");
    typing(&mut app, &ctx, "High from", "20 mV");
    press_on(&mut app, &ctx, "Add the row");
    added(&mut app, &ctx);
    assert_eq!(rows(&app), ["VDD", "VI", "VI digital", "digital_4_0"]);
    // To the end, by the menu of its name.
    let own = |nodes: &[Node]| {
        let is = |n: &&Node| n.role == Role::Button && n.label == "VI digital";
        nodes.iter().find(is).map(|n| n.rect.center())
    };
    let name = comes_to(&mut app, &ctx, "its name", own);
    for events in crate::testing::right_click(name) {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    press(&mut app, &ctx, "Move down");
    escape(&mut app, &ctx);
    assert_eq!(rows(&app), ["VDD", "VI", "digital_4_0", "VI digital"]);

    press_own(&mut app, &ctx, "VI digital");
    let says = "from VI: high from 20 mV, low from 10 mV";
    comes(&mut app, &ctx, says);
    press(&mut app, &ctx, "Change the levels of VI digital");
    let [name, high, low, _] = form_says(&mut app, &ctx);
    assert_eq!(
        (&*name, milli(&high), milli(&low)),
        ("VI digital", 20.0, 10.0)
    );
    typing(&mut app, &ctx, "High from", "30 mV");
    typing(&mut app, &ctx, "Name", "RX");
    press_on(&mut app, &ctx, "Change the row");
    added(&mut app, &ctx);
    assert!(!has_form(&mut app, &ctx));
    assert_eq!(rows(&app), ["VDD", "VI", "digital_4_0", "RX"]);

    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let shown = app.tab.capture.as_ref().unwrap();
    assert_eq!(levels(shown, "RX"), at("VI", "0.01", "0.03"));
    assert_eq!(levels(shown, "VI digital"), None);
}

/// A unit typed later for its channel says what that one's numbers are in: its edges stay, and its levels
/// are the same numbers in that unit, here and in the recording Save writes.
#[test]
fn a_unit_typed_later_leaves_its_edges() {
    for (unit, says) in [
        ("mV", "from V: high from 2 mV, low from 1 mV"),
        ("A", "from V: high from 2 A, low from 1 A"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, mut app) = (desktop_context(), app(None));
        crate::testing::set_save_to(&ctx, dir.path().join("one.tickwave"));
        dropping(&mut app, &ctx, &[table(dir.path())]);
        settled(&mut app, &ctx, "the conversion");
        form(&mut app, &ctx);
        press(&mut app, &ctx, "Digital");
        form_says(&mut app, &ctx);
        typing(&mut app, &ctx, "High from", "2 V");
        typing(&mut app, &ctx, "Low from", "1 V");
        typing(&mut app, &ctx, "Name", "RX");
        press_on(&mut app, &ctx, "Add the row");
        added(&mut app, &ctx);
        let turns = edges(app.tab.capture.as_ref().unwrap(), "RX");
        assert_eq!(turns.len(), 9);
        type_into(&mut app, &ctx, "Unit for V", unit);
        press_own(&mut app, &ctx, "RX");
        comes(&mut app, &ctx, says);
        assert!(app.tab.opening.is_none(), "nothing to convert again");
        press(&mut app, &ctx, "Save");
        saved(&mut app, &ctx);
        let shown = app.tab.capture.as_ref().unwrap();
        assert_eq!(edges(shown, "RX"), turns, "in {unit}");
        assert_eq!(levels(shown, "RX"), at("V", "1", "2"));
    }
}
