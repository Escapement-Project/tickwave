//! The row of how long each pulse of a channel lasts, asked for in the channel's menu: of a clock
//! whose pulses are a whole number of µs long, so that each figure is worked out by hand.

use egui::accesskit::Role;
use egui::{Event, pos2};
use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

use super::*;
use crate::testing::Recorder;

const SIZE: egui::Vec2 = egui::vec2(1440.0, 700.0);
const ROW: &str = "A row of how long each pulse lasts";
const GONE: &str = "Take away the row of how long each pulse lasts";
const CROSS: &str = "Take away the row of how long CLK's pulses last";
const US: i64 = 1_000;
/// Where the short pulse begins, and the end.
const SHORT: i64 = 30_000 * US;
const END: i64 = 60_000 * US;

/// CLK, high for 100 µs of every ms but for one pulse of 10 µs; LOW, which never changes; and BEAT, high
/// for 10 µs of every ms but for five in a row.
fn clock(dir: &tempfile::TempDir) -> PathBuf {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let digital = |name: &str| DeclaredChannel::new(name.into(), DeclaredKind::digital(false));
    let source = SourceHeader::new(SourceFormat::Other("made".into()), timebase);
    let channels = vec![digital("CLK"), digital("LOW"), digital("BEAT")];
    let declared = Declaration::new(timebase, channels, vec![source]);
    let mut writer = Writer::new(declared, WriteOptions::default()).unwrap();
    for at in (1..60).map(|k| k * 1_000 * US) {
        let high = if at == SHORT { 10 * US } else { 100 * US };
        writer.edge(0, at).unwrap();
        writer.edge(0, at + high).unwrap();
    }
    for at in (1..20).chain(25..60).map(|k| k * 1_000 * US) {
        writer.edge(2, at).unwrap();
        writer.edge(2, at + 10 * US).unwrap();
    }
    let mut file = writer.take_output();
    let done = writer.finish(END, &[END, END, END], Finish::default());
    file.extend(done.unwrap().tail);
    let path = dir.path().join("clock.tickwave");
    std::fs::write(&path, file).unwrap();
    path
}

impl Scene {
    /// Whole frames until each row of pulses is painted: what the first is said to be, and where.
    #[track_caller]
    fn painted(&mut self) -> Node {
        let t = Instant::now();
        loop {
            let row = |n: &Node| n.role == Role::Image && n.label.starts_with("How long each");
            let mut rows: Vec<Node> = self.seen().0.into_iter().filter(row).collect();
            if !rows.is_empty() && rows.iter().all(|n| n.label.ends_with("the rest")) {
                return rows.swap_remove(0);
            }
            assert!(t.elapsed() < HANGS, "the pulses painted");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Where the row of channel `name` is, on the plot.
    fn lane(&mut self, name: &str) -> egui::Pos2 {
        let nodes = self.whole(vec![]);
        let handle = at(&nodes, &format!("Height of {name}"));
        pos2(700.0, handle.top() - 6.0)
    }
}

fn button(pos: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

/// `t` across `row`, which shows the whole recording, at the height of the label `mark` of its scale.
fn dot(scene: &mut Scene, row: egui::Rect, t: i64, mark: &str) -> egui::Pos2 {
    let across = t as f32 / END as f32;
    let down = scene.drawn(mark).y;
    pos2(row.left() + across * row.width(), down)
}

/// A dot for each pulse, on a scale from the shortest to the longest, the odd one with how long it is
/// beside it. The pointer on that reads it, and a press puts the cursors on its edges. The menu takes
/// the row away again, and so does its own cross.
#[test]
fn a_channels_menu_gives_it_a_row_of_how_long_each_pulse_lasts() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = Scene::open(clock(&dir), None, SIZE);
    scene.quiet();
    let clk = scene.lane("CLK");
    let menu = scene.right_click(clk);
    scene.click(menu[ROW].0.center());
    let row = scene.painted();
    assert_eq!(
        row.label,
        "How long each pulse of CLK lasts, 1 here unlike the rest"
    );
    assert!(
        row.rect.top() > clk.y && row.rect.top() < clk.y + 20.0,
        "under CLK's own"
    );
    let short = dot(&mut scene, row.rect, SHORT, "10\u{a0}µs");
    let long = scene.drawn("10.0\u{a0}µs");
    assert!(
        long.x > short.x && (long.y - short.y).abs() < 10.0,
        "{long} at {short}"
    );
    let usual = scene.drawn("100\u{a0}µs");
    assert!(usual.y < short.y - 20.0, "longer is higher");

    scene.whole(vec![Event::PointerMoved(short)]);
    scene.drawn("high for 10.000\u{a0}µs, from 30.000000\u{a0}ms");
    scene.click(short);
    scene.until("the cursors", |s| {
        s.cursors.ticks() == [Some(SHORT), Some(SHORT + 10 * US)]
    });
    // Where there is no dot, a press does nothing.
    scene.click(pos2(short.x, (short.y + usual.y) / 2.0));
    scene.quiet();
    assert_eq!(scene.cursors.ticks(), [Some(SHORT), Some(SHORT + 10 * US)]);

    let menu = scene.right_click(clk);
    assert!(!menu.contains_key(ROW));
    scene.click(menu[GONE].0.center());
    scene.quiet();
    assert!(!scene.lengths.shows(0));
    let menu = scene.right_click(clk);
    scene.click(menu[ROW].0.center());
    scene.painted();
    scene.press(CROSS);
    scene.quiet();
    assert!(!scene.seen().0.iter().any(|n| n.label == CROSS));
    assert!(!scene.lengths.shows(0));
}

/// A finger is gone as it lifts, and a mouse may move on before the pulse is found, into another such
/// row too: the one pressed is taken all the same.
#[test]
fn a_press_is_of_the_dot_it_was_on() {
    let dir = tempfile::tempdir().unwrap();
    let file = clock(&dir);
    // Each has a pulse of 10 µs then.
    for (of, to) in [
        ("CLK", None),
        ("CLK", Some("LOW")),
        ("CLK", Some("BEAT")),
        ("BEAT", Some("CLK")),
    ] {
        let mut scene = Scene::open(file.clone(), None, SIZE);
        scene.quiet();
        scene.lengths.show(0, true);
        scene.lengths.show(2, true);
        scene.painted();
        let nodes = scene.whole(vec![]);
        let row = |of: &str| {
            let of = format!("How long each pulse of {of} lasts, 1 here unlike the rest");
            at(&nodes, &of)
        };
        // The shortest are at the foot of either row's dots.
        let x = row(of).left() + row(of).width() * SHORT as f32 / END as f32;
        let short = pos2(x, row(of).bottom() - 6.0);
        let to = to.map(|to| match to {
            "LOW" => pos2(900.0, at(&nodes, "Height of LOW").top() - 10.0),
            of => pos2(900.0, row(of).center().y),
        });
        let (on, down, up) = (
            Event::PointerMoved(short),
            button(short, true),
            button(short, false),
        );
        match to {
            None => _ = scene.whole(vec![on, down, up, Event::PointerGone]),
            Some(to) => {
                scene.whole(vec![on, down, up]);
                scene.whole(vec![Event::PointerMoved(to)]);
            }
        }
        scene.until("the cursors", |s| {
            s.cursors.ticks() == [Some(SHORT), Some(SHORT + 10 * US)]
        });
    }
}

/// The row's own edge sets its height, and the dots keep to it. The scale has each power of ten where
/// they have the room, and else the first and the last, clear of the row's name.
#[test]
fn a_row_of_pulse_lengths_has_a_height_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = Scene::open(clock(&dir), None, SIZE);
    scene.quiet();
    let above = scene.lane("LOW").y;
    scene.lengths.show(2, true);
    let marks = |scene: &mut Scene| -> Vec<String> {
        let texts = scene.seen().1;
        let found = |words: &str| (texts.iter()).find(|(t, _)| t == words).map(|(_, r)| *r);
        let name = found("how long each lasts")
            .unwrap()
            .shrink2(egui::vec2(0.0, 2.0));
        let marks = ["1\u{a0}ms", "100\u{a0}µs", "10\u{a0}µs"].iter();
        let drawn = marks.filter(|mark| {
            found(mark).is_some_and(|at| {
                assert!(!at.shrink2(egui::vec2(0.0, 2.0)).intersects(name), "{mark}");
                true
            })
        });
        drawn.map(|mark| mark.replace('\u{a0}', " ")).collect()
    };
    let row = scene.painted().rect;
    assert_eq!(row.height(), 76.0);
    assert_eq!(marks(&mut scene), ["1 ms", "100 µs", "10 µs"]);
    scene.quiet();
    assert!(scene.lane("LOW").y <= above, "it is BEAT's");
    let nodes = scene.whole(vec![]);
    let edge = at(&nodes, "Height of BEAT's pulse lengths").center();
    for (by, tall) in [(40.0, 116.0), (-68.0, 48.0)] {
        let from = egui::pos2(edge.x, scene.painted().rect.bottom());
        let to = from + egui::vec2(0.0, by);
        scene.whole(vec![Event::PointerMoved(from)]);
        scene.whole(vec![button(from, true)]);
        scene.whole(vec![Event::PointerMoved(to)]);
        scene.whole(vec![button(to, false)]);
        assert_eq!(scene.painted().rect.height(), tall);
        let short = scene.drawn("10\u{a0}µs");
        let row = scene.painted().rect;
        assert!(row.bottom() - short.y < 12.0, "{short} in {row}");
    }
    assert_eq!(marks(&mut scene), ["1 ms", "10 µs"]);
}

/// In a narrow window the row's name is cut at its column's edge, and a label it would run into goes.
#[test]
fn a_narrow_column_keeps_the_ends_of_the_scale() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = Scene::open(clock(&dir), None, egui::vec2(420.0, 700.0));
    scene.quiet();
    scene.lengths.show(2, true);
    let row = scene.painted().rect;
    let texts = scene.seen().1;
    let found = |starts: &str| (texts.iter()).find(|(t, _)| t.starts_with(starts));
    let name = found("how long").unwrap().1;
    assert!(name.right() < row.left(), "{name} beside {row}");
    let marks = ["1\u{a0}ms", "100\u{a0}µs", "10\u{a0}µs"].map(|mark| found(mark).is_some());
    assert_eq!(marks, [true, false, true]);
}

/// All of it is gone over again now and then.
#[test]
fn a_recording_still_written_has_its_pulses_gone_over_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::new(dir.path().join("growing.tickwave"));
    recorder.write(2000);
    let ctx = context();
    let source = super::Source::File(recorder.path.clone());
    let mut scene = Scene {
        capture: Capture::open_or_follow(&ctx, source, None, dir.path()).unwrap(),
        menus: Menus::default(),
        panel: Size::default(),
        ctx,
        size: SIZE,
    };
    scene.lengths.show(0, true);
    scene.heard_until("the clock's pulses, all alike", |says| {
        says.iter().any(|s| s == "How long each pulse of CLK lasts")
    });
    scene.drawn("1\u{a0}µs");
    // The clock stops for 50 µs.
    recorder.at += 50 * US;
    recorder.write(1000);
    scene.heard_until("the pulse that is new", |says| {
        let new = "How long each pulse of CLK lasts, 1 here unlike the rest";
        says.iter().any(|s| s == new)
    });
}

/// A channel that never changes has none to show, and says so.
#[test]
fn a_channel_without_a_pulse_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = Scene::open(clock(&dir), None, SIZE);
    scene.lengths.show(1, true);
    scene.drawn("no pulses");
}
