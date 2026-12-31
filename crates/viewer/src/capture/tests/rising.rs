//! The rise and fall times of an analog channel, under its row in the list A to B: of a signal
//! whose slopes are a whole number of samples long, so that each figure is worked out by hand.

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, IntCoding, SourceFormat,
    SourceHeader,
};
use escapement_tickwave_format::model::{Exact, Ratio};
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

use super::*;

const SIZE: egui::Vec2 = egui::vec2(1440.0, 1000.0);
const OPENS: &str = "Rise and fall times of OUT";
const LOWER: &str = "Lower level of OUT";
const HIGHER: &str = "Higher level of OUT";
/// A sample's time, in ticks of 1 ns.
const EVERY: i64 = 1_000;

/// 30 samples at 0 V and at 1 V each time, between them these many samples of a slope: up, down
/// and so on. The first is a rise that turns back at 0.6 V.
const SLOPES: [usize; 6] = [40, 5, 10, 10, 20, 5];

/// OUT in mV, and where each of its slopes begins.
fn wave() -> (Vec<u64>, Vec<i64>) {
    let mut out = vec![0; 30];
    out.extend((1..=6).chain((0..6).rev()).map(|k| k * 100));
    let mut starts = Vec::new();
    for (n, samples) in SLOPES.into_iter().enumerate() {
        out.extend([1000 * (n % 2) as u64; 30]);
        starts.push(out.len() as i64 - 1);
        let along = (1..=samples).map(|k| (1000 * k / samples) as u64);
        out.extend(along.map(|v| if n % 2 == 0 { v } else { 1000 - v }));
    }
    out.extend([0; 60]);
    (out, starts)
}

/// OUT, POWER, which is OUT times itself, and CLK, which rises every 100 µs.
fn made(dir: &tempfile::TempDir) -> (PathBuf, Vec<i64>) {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let volts = AnalogCoding::Int(IntCoding::new(16, false).with_scale(Exact::new(1, 1000)));
    let volts = DeclaredKind::analog("V".into(), Ratio::integer(EVERY as u64).unwrap(), volts);
    let channels = vec![
        DeclaredChannel::new("OUT".into(), volts),
        DeclaredChannel::new("CLK".into(), DeclaredKind::digital(false)),
    ];
    let source = SourceHeader::new(SourceFormat::Other("made".into()), timebase);
    let declared = Declaration::new(timebase, channels, vec![source])
        .with_derived(vec![Derived::multiply("POWER", "W", "OUT", "OUT")]);
    let mut writer = Writer::new(declared, WriteOptions::default()).unwrap();
    writer.run(0, 0, 0).unwrap();
    let (wave, starts) = wave();
    for code in &wave {
        writer.sample(0, *code).unwrap();
    }
    let end = wave.len() as i64 * EVERY;
    for k in 1..end / 50_000 {
        writer.edge(1, k * 50_000).unwrap();
    }
    let mut file = writer.take_output();
    let done = writer.finish(end, &[end], Finish::default());
    file.extend(done.unwrap().tail);
    let path = dir.path().join("slopes.tickwave");
    std::fs::write(&path, file).unwrap();
    (path, starts.iter().map(|at| at * EVERY).collect())
}

/// The list A to B over all of the recording but for its first and last µs, and where the slopes
/// begin.
fn listed(dir: &tempfile::TempDir, size: egui::Vec2) -> (Scene, Vec<i64>) {
    let (path, starts) = made(dir);
    let mut scene = Scene::open(path, None, size);
    scene.tall = Some(420.0);
    scene.cursors.place_a_at(EVERY);
    scene
        .cursors
        .place_b_at((wave().0.len() as i64 - 2) * EVERY);
    scene.list_cursors();
    scene.all_measured();
    (scene, starts)
}

impl Scene {
    /// Frames until every row has its figures. What the rows say.
    #[track_caller]
    fn all_measured(&mut self) -> Vec<String> {
        let t = Instant::now();
        loop {
            let rows = self.measures();
            if !rows.is_empty() && !rows.concat().contains(WAITING) {
                return rows;
            }
            assert!(t.elapsed() < HANGS, "{rows:#?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// What is said of the rises and of the falls.
    #[track_caller]
    fn timed(&mut self) -> Vec<String> {
        let mut rows = self.all_measured();
        rows.retain(|row| row.contains(" of OUT"));
        rows
    }

    #[track_caller]
    fn levels(&mut self, field: &str, text: &str) {
        let nodes = self.seen().0;
        let field = nodes.iter().find(|n| n.label == field).unwrap();
        self.click(field.rect.center());
        self.whole(vec![pressed_with(Key::A, Modifiers::COMMAND)]);
        self.whole(vec![Event::Text(text.into())]);
        self.whole(vec![pressed(Key::Enter)]);
        self.whole(vec![]);
    }

    fn figure(&mut self, what: &str) -> Node {
        let mut nodes = self.seen().0;
        nodes.retain(|n| n.role == Role::Button && n.label.ends_with(what));
        assert_eq!(nodes.len(), 1, "{what}: {nodes:#?}");
        nodes.swap_remove(0)
    }

    fn at_window(&self) -> std::ops::Range<i64> {
        match &self.state.window {
            Window::At(window) => window.clone(),
            _ => 0..self.length,
        }
    }
}

const TIMED: [&str; 2] = [
    "3 rises of OUT, shortest 8.000 µs, median 16.000 µs, longest 32.000 µs",
    "3 falls of OUT, shortest 5.000 µs, median 5.000 µs, longest 8.000 µs",
];

/// The heights of the dashed lines drawn in the list, the highest first.
fn lines(scene: &mut Scene) -> Vec<f32> {
    let list = *at(&scene.whole(vec![]), "What each channel does");
    let out = scene.whole_output(vec![]);
    let dashes = out.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::LineSegment { points: [a, b], .. } => {
            let dash = a.y == b.y && (b.x - a.x - 4.0).abs() < 0.1;
            (dash && list.contains(*a)).then_some(a.y)
        }
        _ => None,
    });
    let mut ys: Vec<f32> = dashes.collect();
    out.drop_without_applying_deltas();
    ys.sort_by(f32::total_cmp);
    ys.dedup();
    ys
}

/// From the last sample at 100 mV to the first at 900 mV: 8 of a slope's 10, 16 of 20 and 32 of 40.
/// A fall of 5 has no sample at either level but at its ends. Nothing is said of them before the
/// channel's name is pressed, and pressed again it says no more of them.
#[test]
fn an_analog_channels_rises_and_falls_are_timed_once_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let (mut scene, _) = listed(&dir, SIZE);
    assert_eq!(scene.timed(), [""; 0]);
    let nodes = scene.seen().0;
    let times = nodes.iter().filter(|n| n.label.starts_with("Rise and"));
    assert_eq!(times.count(), 1, "only OUT has samples to time");
    scene.press(OPENS);
    assert_eq!(scene.timed(), TIMED);
    scene.drawn("100\u{a0}mV");
    scene.drawn("900\u{a0}mV");
    // Its trace has a line at either level: a tenth of the way from the ends of its slopes.
    let [high, low] = lines(&mut scene)[..] else {
        panic!("{:?}", lines(&mut scene));
    };
    let nodes = scene.whole(vec![]);
    let row = at(&nodes, OPENS).center().y;
    assert!(
        high > row - 13.0 && low < row + 91.0,
        "{high} and {low} at {row}"
    );
    assert!((60.0..90.0).contains(&(low - high)), "{high} to {low}");
    scene.press(OPENS);
    assert_eq!(lines(&mut scene), [0.0; 0]);
    assert_eq!(scene.timed(), [""; 0]);
}

/// The plot shows the slope from level to level, a quarter as much on either side of it.
#[test]
fn a_press_on_a_time_goes_to_the_slope_it_is_of_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let (mut scene, starts) = listed(&dir, SIZE);
    scene.press(OPENS);
    scene.timed();
    let was = scene.at_window();
    // The slope begins at 0 V, and a tenth of it lies before 100 mV.
    for (what, slope, before, lasts) in [
        ("the longest rise", 0, 4, 32),
        ("the median rise", 4, 2, 16),
        ("the shortest rise", 2, 1, 8),
        ("the median fall", 1, 0, 5),
        ("the longest fall", 3, 1, 8),
    ] {
        let figure = scene.figure(what);
        scene.click(figure.rect.center());
        scene.quiet();
        let from = starts[slope] + before * EVERY;
        let around = lasts * EVERY / 4;
        let to = from + lasts * EVERY;
        assert_eq!(scene.at_window(), from - around..to + around, "{what}");
        assert!(scene.figure(what).on, "{what}");
    }
    let last = scene.figure("the longest fall");
    scene.click(last.rect.center());
    scene.quiet();
    assert_eq!(scene.at_window(), was);
}

/// One that never got to the other level is no rise, and is said beside those that are; and one
/// that B cuts off.
#[test]
fn what_turned_back_or_was_cut_off_is_said_and_not_timed() {
    let dir = tempfile::tempdir().unwrap();
    let (mut scene, starts) = listed(&dir, SIZE);
    // In the midst of the last fall but one.
    scene.cursors.place_b_at(starts[3] + 5 * EVERY);
    scene.press(OPENS);
    let timed = scene.timed();
    assert!(timed[0].starts_with("2 rises of OUT"), "{timed:?}");
    assert!(timed[1].starts_with("1 fall of OUT"), "{timed:?}");
    scene.drawn(" turned back");
    scene.drawn(", 1 cut off");
    let turned = scene.figure("turned back, at 600 mV the farthest");
    assert!(turned.label.starts_with("1 rise "), "{turned:?}");
    let was = scene.at_window();
    scene.click(turned.rect.center());
    scene.quiet();
    let window = scene.at_window();
    assert_eq!((window.start + window.end) / 2, 35 * EVERY, "at 0.6 V");
    assert_eq!(window.end - window.start, was.end - was.start);
}

/// In percent or in the channel's unit; one that can't be read leaves the figures as they are, and
/// Escape takes it away.
#[test]
fn the_levels_are_the_readers_to_set() {
    let dir = tempfile::tempdir().unwrap();
    let (mut scene, _) = listed(&dir, SIZE);
    scene.press(OPENS);
    scene.levels(HIGHER, "0.5 V");
    // The one that turned back at 0.6 V is a rise to there.
    let to_half = "4 rises of OUT, shortest 4.000 µs, median 4.000 µs, longest 16.000 µs";
    assert_eq!(scene.timed()[0], to_half);
    // A number alone is in what the one before was.
    scene.levels(HIGHER, "0.9");
    assert_eq!(scene.timed(), TIMED);
    scene.levels(LOWER, "50");
    let half = "3 rises of OUT, shortest 4.000 µs, median 8.000 µs, longest 16.000 µs";
    assert_eq!(scene.timed()[0], half);
    scene.levels(LOWER, "half");
    assert_eq!(scene.timed()[0], half);
    let field = |scene: &mut Scene| {
        let nodes = scene.seen().0;
        nodes.into_iter().find(|n| n.label == LOWER).unwrap()
    };
    assert_eq!(field(&mut scene).says, "Not a level, such as 10 % or 0.8 V");
    scene.whole(vec![pressed(Key::Escape)]);
    let now = field(&mut scene);
    assert_eq!((&*now.value, &*now.says), ("50 %", ""));
    // Equal, there is nothing to time.
    scene.levels(HIGHER, "500 mV");
    scene.drawn("both levels are the same");
}

/// The levels stay as they are set wherever the cursors go, and when the list is opened again; it
/// times nothing then, before it's asked to.
#[test]
fn the_levels_stay_and_the_times_are_asked_for_again() {
    let dir = tempfile::tempdir().unwrap();
    let (mut scene, starts) = listed(&dir, SIZE);
    scene.press(OPENS);
    scene.levels(HIGHER, "50 %");
    assert_ne!(scene.timed(), TIMED);
    scene.cursors.place_a_at(starts[2] - EVERY);
    let timed = scene.timed();
    let two = "2 rises of OUT, shortest 4.000 µs, median 4.000 µs, longest 8.000 µs";
    assert_eq!(timed[0], two);
    scene.press("Shut the list");
    scene.list_cursors();
    assert_eq!(scene.timed(), [""; 0]);
    scene.press(OPENS);
    assert_eq!(scene.timed(), timed);
}

/// No column gives way, the slim window's row of figures is no wider, and what is under the row
/// only moves down.
#[test]
fn no_figure_moves_aside_for_the_times() {
    for size in [SIZE, egui::vec2(640.0, 1000.0)] {
        let dir = tempfile::tempdir().unwrap();
        let (mut scene, _) = listed(&dir, size);
        let rects = |scene: &mut Scene| -> Vec<(String, egui::Rect)> {
            scene.quiet();
            let (nodes, texts) = scene.seen();
            let is = |n: &&Node| n.role == Role::Row && !n.label.contains(" of OUT");
            let rows: Vec<_> = nodes.iter().filter(is).map(|n| n.rect).collect();
            assert_eq!(rows.len(), 3);
            // The first without what is under it.
            let first = rows[0].with_max_y(rows[0].top() + 26.0);
            let kept = |at: &egui::Rect| {
                let in_row = |row: &egui::Rect| row.contains(at.center());
                in_row(&first) || rows[1..].iter().any(in_row)
            };
            let texts = texts.into_iter().filter(|(_, at)| kept(at));
            texts
                .chain(rows.iter().map(|r| (String::new(), *r)))
                .collect()
        };
        let before = rects(&mut scene);
        scene.press(OPENS);
        scene.timed();
        let opened = rects(&mut scene);
        assert_eq!(opened.len(), before.len());
        for ((says, was), (_, now)) in before.iter().zip(&opened) {
            assert_eq!(
                (was.left(), was.right()),
                (now.left(), now.right()),
                "{says}"
            );
        }
        let nodes = scene.seen().0;
        for what in [
            OPENS,
            LOWER,
            HIGHER,
            "8.000 µs, the shortest rise",
            "32.000 µs, the longest rise",
        ] {
            let node = nodes
                .iter()
                .find(|n| n.label.replace('\u{a0}', " ") == what);
            let rect = node.unwrap_or_else(|| panic!("no {what}")).rect;
            assert!(rect.right() < size.x, "{what} at {rect:?}");
        }
        scene.press(OPENS);
        assert_eq!(rects(&mut scene), before);
    }
}

/// While B is dragged they wait as the statistics do, each where it was, also where the times there
/// may be from A to B have a digit less.
#[test]
fn the_times_wait_in_their_places_while_b_is_dragged() {
    let dir = tempfile::tempdir().unwrap();
    let (mut scene, _) = listed(&dir, SIZE);
    scene.press(OPENS);
    scene.timed();
    let ends = |scene: &mut Scene| -> Vec<f32> {
        let (nodes, texts) = scene.seen();
        let is = |n: &&Node| n.role == Role::Row && n.label.contains(" of OUT");
        let rows: Vec<_> = nodes.iter().filter(is).map(|n| n.rect).collect();
        assert_eq!(rows.len(), 2);
        let within = texts
            .iter()
            .filter(|(_, at)| rows.iter().any(|r| r.contains(at.center())));
        let figures = within.filter(|(t, _)| !t.contains("rise") && !t.contains("fall"));
        figures.map(|(_, at)| at.right()).collect()
    };
    let before = ends(&mut scene);
    let nodes = scene.seen().0;
    let [a, flag] = ["Cursor A, ", "Cursor B, "].map(|name| {
        let flag = nodes.iter().find(|n| n.label.starts_with(name));
        flag.expect(name).rect.center()
    });
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    scene.whole(vec![Event::PointerMoved(flag), button(flag, true)]);
    let mut to = flag;
    for _ in 0..20 {
        to.x -= (flag.x - a.x) * 0.048;
        scene.whole(vec![Event::PointerMoved(to)]);
        // B goes on once the edge it goes to is found.
        scene.heard_until("the times wait", |said| {
            (said.iter()).any(|row| row.starts_with("… of OUT, shortest …"))
        });
        assert!(scene.cursors.moving());
        let now = ends(&mut scene);
        for end in &before {
            let held = now.iter().any(|x| (x - end).abs() < 1.5);
            assert!(held, "{end} in {now:?}");
        }
    }
    scene.whole(vec![button(to, false)]);
    let rows = scene.timed();
    assert!(rows[0].starts_with("1 rise of OUT, "), "{rows:#?}");
}

#[test]
fn a_copy_has_the_times_with_their_levels() {
    let dir = tempfile::tempdir().unwrap();
    let (mut scene, _) = listed(&dir, SIZE);
    scene.press(OPENS);
    scene.timed();
    let nodes = scene.whole(vec![]);
    let copy = at(&nodes, "Copy what it shows").center();
    let mut given = None;
    for events in click(copy).into_iter().chain([vec![], vec![]]) {
        let out = scene.whole_output(events);
        given = given.or(copy_texts(&out).pop());
        out.drop_without_applying_deltas();
    }
    let text = given.expect("a copy");
    let block = text.split("\n\n").nth(2).unwrap();
    let lines: Vec<&str> = block.lines().collect();
    assert_eq!(
        lines,
        [
            "channel\tgoes\tlow (mV)\thigh (mV)\tcount\tshortest (ms)\tmedian (ms)\tlongest (ms)\tturned back\tnote",
            "OUT\trise\t100\t900\t3\t0.008000\t0.016000\t0.032000\t1\t",
            "OUT\tfall\t100\t900\t3\t0.005000\t0.005000\t0.008000\t0\t",
        ],
        "{text}"
    );
}
