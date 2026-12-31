//! The list A to B: what each row says, where its figures go, and what opens and shuts it. The
//! stretches of the merge and of the recordings with gaps are those of
//! `web/test/measure-rows.test.ts`, and their figures the page's.

use std::sync::Arc;

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, Rect, vec2};
use escapement_tickwave_egui::view::readouts::{format_count, format_value};
use escapement_tickwave_import::{convert, merge};

use super::*;
use crate::lines::NONE;
use crate::merge::Input;
use crate::source::Source;

const SIZE: egui::Vec2 = vec2(1440.0, 1000.0);
const MEASURE: &str = "What each channel does from A to B";
const READS: &str = "What each channel reads at A";
const SHUT: &str = "Shut the list";
const COPY: &str = "Copy what it shows";
const SAVE: &str = "Save what it shows…";

/// `recording` with its cursors placed, and the list as tall as its rows.
fn listed(recording: PathBuf, a: i64, b: Option<i64>) -> Scene {
    let mut scene = Scene::open(recording, None, SIZE);
    scene.tall = Some(420.0);
    place(&mut scene, a, b);
    scene.list_cursors();
    scene
}

/// Frames until the list's `rows` are what is waited for.
#[track_caller]
fn rows_until(scene: &mut Scene, what: &str, done: impl Fn(&[String]) -> bool) {
    let t = Instant::now();
    loop {
        let rows = scene.measures();
        if done(&rows) {
            return;
        }
        assert!(t.elapsed() < HANGS, "{what}: {rows:#?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Whether `rows` have every figure.
fn whole(rows: &[String]) -> bool {
    !rows.is_empty() && !rows.concat().contains(WAITING)
}

fn place(scene: &mut Scene, a: i64, b: Option<i64>) {
    scene.cursors.clear();
    scene.cursors.place_a_at(a);
    b.into_iter().for_each(|b| scene.cursors.place_b_at(b));
}

/// identify-swd and energy in one recording.
fn merged(dir: &tempfile::TempDir) -> PathBuf {
    struct Quiet;
    impl convert::Progress for Quiet {
        fn start(&self, _: convert::Pass<'_>, _: u64) -> convert::Step {
            Arc::new(|_| {})
        }
    }
    let inputs = ["identify-swd", "energy"].map(|name| {
        let path = fixture(&format!("{name}.tickwave"));
        Input::named(name, name.into(), Source::File(path), None, &[])
    });
    let open = || inputs.iter().map(|i| i.with(None)).collect();
    let to = dir.path().join("merged.tickwave");
    let mut out = fs::File::create_new(&to).unwrap();
    merge::merge(&open, &merge::Settings::default(), &Quiet, &mut out).unwrap();
    to
}

#[test]
fn the_rows_of_a_merge_say_what_the_page_does() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(merged(&dir), 72_000_000, Some(312_000_000));
    scene.measures_are(&[
        "V, at A 3.300 V, at B 3.290 V, Δ −10 mV from A, least 3.285 V, greatest 3.302 V, \
         mean 3.294 V, of 1,717 samples",
        "I, at A 1.000 mA, at B 1.500 mA, Δ 500 µA from A, least 1.000 mA, greatest 1.751 mA, \
         mean 1.362 mA, of 1,717 samples, charge 23.38 µC",
        "P, at A 3.301 mW, at B 4.936 mW, Δ 1.635 mW from A, least 3.300 mW, greatest 5.756 mW, \
         mean 4.485 mW, of 1,717 samples, energy 76.99 µJ",
        "SWCLK, stays high",
        "SWDIO, stays high",
        "range, edges 2, rises 1, fewer than two rising edges",
        "under_range, edges 2, rises 1, fewer than two rising edges",
        "DIO0, edges 2, rises 0, fewer than two rising edges, 1 gap in span",
    ]);
    place(&mut scene, 72_000_000, None);
    scene.measures_are(&[
        "V, at A 3.300 V",
        "I, at A 1.000 mA",
        "P, at A 3.301 mW",
        "SWCLK, level high, at least 376.719436 ms",
        "SWDIO, level high, at least 376.845415 ms",
        "range, level high, width 9.58333 ms, 1/width 104.3478 Hz, period 16.87500 ms, \
         frequency 59.25926 Hz, duty 56.79012 %",
        "under_range, level low, width 14.57500 ms, 1/width 68.61063 Hz, period 14.59500 ms, \
         frequency 68.51662 Hz, duty 0.13703 %",
        "DIO0, level high, width 4.16667 ms, 1/width 240.0000 Hz",
    ]);
}

/// The counts are the export's own, (122348 - 60) / 8 and (15052 - 60) / 8, and B before A gives
/// the same but for what is at each.
#[test]
fn the_rows_of_two_wires_are_the_same_with_b_before_a() {
    let (a, b) = (376_000_000, 390_000_000);
    let mut scene = listed(fixture("identify-swd.tickwave"), a, Some(b));
    let rows = [
        "SWCLK, edges 15,286, rises 7,643, shortest 999 ns, median 1.000 µs, \
         longest 2.324735 ms, clock 999.95 kHz, mean of 7,315 of 7,642 periods",
        "SWDIO, edges 1,874, rises 937, shortest 12 ns, median 5.000 µs, \
         longest 2.331217 ms, clock 169.767 kHz, mean of 815 of 936 periods",
    ];
    scene.measures_are(&rows);
    place(&mut scene, 380_000_000, None);
    rows_until(&mut scene, "one cursor's", |r| r[0].contains("level"));
    place(&mut scene, b, Some(a));
    scene.measures_are(&rows);
}

/// middle-gap's A, a 10 µs clock from 400 µs not known from 600 to 700 µs. paged-gaps' has 100,
/// its list in pages.
#[test]
fn a_gap_in_the_stretch_is_said_under_the_name() {
    let mut scene = listed(fixture("middle-gap.tickwave"), 395_000, Some(700_000));
    let clock = "shortest 10.000 µs, median 10.000 µs, longest 10.000 µs, clock 100.0000 kHz";
    let a = format!("A, edges 40, rises 20, {clock}, mean of 19 periods, 1 gap in span");
    scene.measures_are(&[&a, "B, stays low"]);
    // No level is said to stay where samples were lost.
    place(&mut scene, 600_001, Some(611_999));
    let few = "A, edges 0, rises 0, fewer than two rising edges, 1 gap in span";
    scene.measures_are(&[few, "B, stays low"]);
    place(&mut scene, 650_000, None);
    rows_until(&mut scene, "the hole", |r| r[0] == "A, not recorded here");
    // The gap starts where B is, so it isn't between them.
    place(&mut scene, 500_000, Some(600_000));
    let clock = clock.replace("100.0000", "100.000");
    let a = format!("A, edges 20, rises 10, {clock}, mean of 9 periods");
    scene.measures_are(&[&a, "B, stays low"]);

    let mut scene = listed(fixture("paged-gaps.tickwave"), 0, Some(999_999));
    let clock = "shortest 4.000 µs, median 4.000 µs, longest 4.000 µs, clock 250.00 kHz";
    rows_until(&mut scene, "its gaps", |rows| {
        let a = &rows[0];
        a.starts_with("A, edges 498, ") && a.contains(clock) && a.ends_with(", 100 gaps in span")
    });
}

/// The energy example's V and I codes for sample `i`, in mV and nA: the `pair` of
/// crates/format/examples/energy.rs.
fn pair(i: u64) -> (u64, u64) {
    let step = (i / 50) % 4;
    (
        3300 - 5 * step + i % 3,
        1_000_000 + 250_000 * step + (i * 7919) % 1000,
    )
}

/// What channel `c` reads, `codes` a sample every 10 µs, each `scale` of its unit; `ends` the first
/// and the one after the last, which are `delta` apart.
fn worked(c: &ChannelInfo, codes: &[u128], (ends, delta): ([u128; 2], &str), scale: f64) -> String {
    let significant = c.significant.map(u32::from);
    let resolution = c.resolution.map(|r| r.step());
    let value = |code: f64| format_value(code * scale, resolution, &c.unit, significant).unwrap();
    let sum: u128 = codes.iter().sum();
    let mean = sum as f64 / codes.len() as f64;
    let total = |name: &str, unit: &str| {
        let total = format_value(sum as f64 * scale * 1e-5, None, unit, significant);
        format!(", {name} {}", total.unwrap())
    };
    let row = format!(
        "{}, at A {}, at B {}, Δ {} from A, least {}, greatest {}, mean {}, of {} samples{}",
        c.name,
        value(ends[0] as f64),
        value(ends[1] as f64),
        delta,
        value(*codes.iter().min().unwrap() as f64),
        value(*codes.iter().max().unwrap() as f64),
        value(mean),
        codes.len(),
        match &*c.unit {
            "A" => total("charge", "C"),
            "W" => total("energy", "J"),
            _ => String::new(),
        }
    );
    row.replace('\u{a0}', " ")
}

/// Each figure of the example worked out from its codes, power as V times I, and once there is no
/// sample between the cursors, none of them.
#[test]
fn the_figures_are_what_the_samples_make() {
    // Samples 50 and 100.
    let mut scene = listed(fixture("energy.tickwave"), 48_000, Some(96_000));
    let codes = |f: fn((u64, u64)) -> u128| (50..=100).map(|k| f(pair(k))).collect::<Vec<_>>();
    let row = |name: &str, codes: Vec<u128>, scale, delta| {
        let c = scene.viewer.recording(|r| r.channel(name)).unwrap();
        worked(
            &scene.channels[c],
            &codes[..50],
            ([codes[0], codes[50]], delta),
            scale,
        )
    };
    let want = [
        row("V", codes(|(v, _)| v.into()), 1e-3, "−6 mV"),
        row("I", codes(|(_, i)| i.into()), 1e-9, "250 µA"),
        row("P", codes(|(v, i)| u128::from(v * i)), 1e-12, "815 µW"),
    ];
    rows_until(&mut scene, &format!("{want:#?}"), |r| r[..3] == want);
    // Over a pause.
    place(&mut scene, 1_800_000, Some(1_900_000));
    rows_until(&mut scene, "none", |rows| {
        let none =
            format!("least {NONE}, greatest {NONE}, mean {NONE}, of 0 samples, charge {NONE}");
        rows[1].ends_with(&none)
    });
}

/// The channels of a row that lies over another's have each its own, and so does a wire whose row
/// is folded away under a decoder.
#[test]
fn every_channel_shown_has_a_row() {
    let sidecar = fixture("overlaid.annotations.toml");
    let mut scene = Scene::open(fixture("overlaid.tickwave"), Some(sidecar), SIZE);
    scene.tall = Some(420.0);
    place(&mut scene, 1_000, Some(2_000));
    scene.list_cursors();
    let names = |s: &mut Scene| -> Vec<String> {
        let rows = s.measures().into_iter();
        rows.map(|r| r.split(',').next().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names(&mut scene)[..5], ["V5", "V3", "V1", "I", "P"]);

    let (_dir, recording) = identify_copy(false);
    let mut scene = Scene::open(recording, None, SIZE);
    scene.add_swd();
    scene.quiet();
    scene.press("SWD's rows");
    let nodes = scene.whole(vec![]);
    assert!(!nodes.iter().any(|(l, _)| l == "Height of SWCLK"));
    place(&mut scene, 376_000_000, Some(390_000_000));
    scene.list_cursors();
    assert_eq!(names(&mut scene), ["SWCLK", "SWDIO"]);
}

/// `key` pressed and let go: held, it isn't pressed again.
fn tap(key: Key) -> Vec<Event> {
    let up = Event::Key {
        key,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    vec![pressed(key), up]
}

fn opened(scene: &Scene) -> bool {
    scene.shelf.opened() == Some(&List::Cursors)
}

fn has(scene: &mut Scene, label: &str) -> bool {
    scene.seen().0.iter().any(|n| n.label == label)
}

/// Measure beside the flags and M both open it and shut it, and its own × shuts it with the cursors
/// left; it goes with them, and with a persistence view in the rows' place.
#[test]
fn it_opens_and_shuts_where_it_was_opened_and_goes_with_the_cursors() {
    let mut scene = Scene::energy(SIZE);
    scene.whole(tap(Key::M));
    scene.quiet();
    assert!(!opened(&scene), "with no cursor there is nothing to list");
    let (a, b) = (900_000, 1_200_000);
    place(&mut scene, a, Some(b));
    scene.quiet();
    for _ in 0..2 {
        scene.press(MEASURE);
        scene.whole(vec![]);
        assert!(opened(&scene));
        scene.press(MEASURE);
        scene.whole(vec![]);
        assert!(!opened(&scene));
    }
    let plot = |scene: &mut Scene| {
        let nodes = scene.whole(vec![]);
        nodes
            .into_iter()
            .find(|(l, _)| l.starts_with("Plot."))
            .unwrap()
            .1
    };
    let was = plot(&mut scene);
    scene.whole(tap(Key::M));
    scene.whole(vec![]);
    assert!(opened(&scene));
    assert_eq!(
        plot(&mut scene).x_range(),
        was.x_range(),
        "the plot is as wide"
    );
    scene.press(SHUT);
    scene.whole(vec![]);
    assert!(!opened(&scene));
    assert_eq!(scene.cursors.ticks(), [Some(a), Some(b)]);

    scene.press(MEASURE);
    place(&mut scene, a, None);
    scene.quiet();
    assert!(opened(&scene) && has(&mut scene, READS));
    scene.cursors.clear();
    scene.quiet();
    assert!(!opened(&scene), "gone with them");
}

/// Shut with its × or by Escape, the list gives the focus back to the plot, and the arrows go on
/// there.
#[test]
fn it_takes_the_focus_as_it_opens_and_gives_it_back() {
    let mut scene = Scene::energy(SIZE);
    scene.click_plot();
    scene.whole(tap(Key::M));
    scene.quiet();
    let focused = |scene: &mut Scene| scene.ringed(vec![]).1.unwrap_or_default();
    assert_eq!(focused(&mut scene), "What each channel does");
    scene.whole(tap(Key::Escape));
    scene.quiet();
    assert!(focused(&mut scene).starts_with("Plot."));
    assert!(opened(&scene) && scene.cursors.ticks()[0].is_some());
}

/// Every text of the list's rows, and where it is.
fn drawn(scene: &mut Scene) -> Vec<(String, Rect)> {
    let (nodes, mut texts) = scene.seen();
    let rows = nodes.iter().filter(|n| n.role == Role::Row);
    let all = rows
        .map(|n| n.rect)
        .reduce(|a, b| a.union(b))
        .expect("the rows");
    texts.retain(|(_, at)| all.contains(at.center()));
    texts.sort_by(|a, b| {
        (a.1.top(), a.1.right())
            .partial_cmp(&(b.1.top(), b.1.right()))
            .unwrap()
    });
    texts
}

fn held(scene: &mut Scene, at: egui::Pos2, pressed: bool) {
    scene.whole(vec![
        Event::PointerMoved(at),
        Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        },
    ]);
}

/// B dragged through the capture: each row keeps its place, each figure ends where the one before
/// it did, and what waits for the drag to end says so.
#[test]
fn nothing_of_the_list_moves_while_b_is_dragged() {
    let mut scene = listed(fixture("energy.tickwave"), 480_000, Some(960_000));
    rows_until(&mut scene, "the first", whole);
    let nodes = scene.seen().0;
    let flag = nodes
        .iter()
        .find(|n| n.label.starts_with("Cursor B, "))
        .expect("B's flag")
        .rect;
    // Where each figure ends: the names are at the left, and words stand in the place of several.
    let ends = |scene: &mut Scene| -> Vec<f32> {
        let texts = drawn(scene).into_iter();
        let figures = texts.filter(|(t, at)| at.left() > 240.0 && !t.contains("than two"));
        figures.map(|(_, at)| at.right()).collect()
    };
    let (columns, rows) = (ends(&mut scene), scene.measures().len());
    held(&mut scene, flag.center(), true);
    let mut waited = false;
    for k in 1..=60 {
        let to = flag.center() + vec2(9.0 * k as f32, 0.0);
        scene.whole(vec![Event::PointerMoved(to)]);
        assert!(scene.cursors.moving());
        for end in ends(&mut scene) {
            let held = columns.iter().any(|column| (column - end).abs() < 1.5);
            assert!(held, "{end} in {columns:?}");
        }
        assert_eq!(scene.measures().len(), rows);
        waited |= scene.measures().concat().contains(WAITING);
        std::thread::sleep(Duration::from_millis(1));
    }
    if !waited {
        let waits = |rows: &[String]| rows.concat().contains(WAITING);
        rows_until(&mut scene, "statistics wait", waits);
    }
    held(&mut scene, flag.center() + vec2(540.0, 0.0), false);
    rows_until(&mut scene, "the last", whole);
}

fn window(scene: &Scene) -> std::ops::Range<i64> {
    match &scene.state.window {
        Window::At(window) => window.clone(),
        _ => 0..scene.length,
    }
}

/// The figure whose name ends in `what`, of the row that is the `nth` to have one.
fn figure(scene: &mut Scene, what: &str, nth: usize) -> Node {
    let mut nodes = scene.seen().0;
    nodes.retain(|n| n.role == Role::Button && n.label.ends_with(what));
    nodes.swap_remove(nth)
}

/// V is least, 3.285 V, at the first sample of the example's fourth step, and that is where the
/// press goes: its first of many. Pressed again, the plot is as it was, unless the reader has moved
/// it.
#[test]
fn a_figure_goes_to_its_place_and_back() {
    let mut scene = listed(fixture("energy.tickwave"), 96_000, Some(1_440_000));
    scene.state.window = Window::At(90_000..1_500_000);
    rows_until(&mut scene, "the figures", whole);
    let least = figure(&mut scene, "the least value", 0);
    assert_eq!(least.label, "3.285 V, the least value");
    let first = (100..).find(|&k| pair(k).0 == 3285).unwrap() as i64 * 960;
    scene.click(least.rect.center());
    scene.until("the least", |s| window(s) != (90_000..1_500_000));
    let went = window(&scene);
    assert_eq!((went.start + went.end) / 2, first);
    assert_eq!(went.end - went.start, 1_410_000, "a sample says no width");
    scene.quiet();
    let there = figure(&mut scene, "the least value", 0);
    assert_eq!(there.rect, least.rect, "it is where it was");
    scene.click(there.rect.center());
    scene.until("back", |s| window(s) == (90_000..1_500_000));

    // From one to the next, back is where the first was gone from.
    scene.click(least.rect.center());
    scene.until("the least", |s| window(s) == went);
    scene.quiet();
    let greatest = figure(&mut scene, "the greatest value", 0).rect;
    scene.click(greatest.center());
    scene.until("the greatest", |s| window(s) != went);
    scene.quiet();
    scene.click(greatest.center());
    scene.until("back", |s| window(s) == (90_000..1_500_000));

    // The reader has moved on.
    scene.click(least.rect.center());
    scene.until("the least", |s| window(s) == went);
    scene.quiet();
    scene.state.window = Window::At(200_000..400_000);
    scene.quiet();
    scene.click(least.rect.center());
    scene.quiet();
    assert_eq!(window(&scene), 200_000..400_000);
}

/// identify-swd's SWCLK has its longest period, 2.324735 ms, in this stretch: the plot shows it
/// whole, a quarter of it on either side. SWDIO's counted from fall to fall are others, as the
/// wire's own edges have them, and the rises' figures never stand there as the falls'.
#[test]
fn a_period_is_shown_whole_and_turning_counts_from_falls() {
    let (a, b) = (376_000_000, 390_000_000);
    let mut scene = listed(fixture("identify-swd.tickwave"), a, Some(b));
    rows_until(&mut scene, "the figures", whole);
    let edges = |scene: &Scene, wire: &str, from, to| {
        let go = std::sync::atomic::AtomicBool::new(false);
        let read = |r: &escapement_tickwave_egui::view::Recording| {
            r.edges(r.channel(wire).unwrap(), from, to, &go).unwrap()
        };
        scene.viewer.recording(read)
    };
    let longest = figure(&mut scene, "the longest period", 0);
    assert_eq!(longest.label, "2.324735 ms, the longest period");
    scene.click(longest.rect.center());
    let quarter = 2_324_735 / 4;
    scene.until("the period", |s| {
        let w = window(s);
        w.end - w.start == 2_324_735 + 2 * quarter
    });
    let start = window(&scene).start + quarter;
    for end in [start, start + 2_324_735] {
        assert_eq!(
            edges(&scene, "SWCLK", end, end + 1).1,
            [end],
            "an edge at either end"
        );
    }

    let head = |s: &mut Scene, what: &str| {
        let nodes = s.seen().0;
        nodes
            .into_iter()
            .find(|n| n.label.starts_with(what))
            .map(|n| n.rect)
    };
    let rises = head(&mut scene, "rises, ").expect("the head");
    scene.click(rises.center());
    let (t, mut rows) = (Instant::now(), vec![]);
    while rows.len() < 10 {
        assert!(t.elapsed() < HANGS, "the falls: {rows:?}");
        let row = scene.measures().swap_remove(1);
        if row.contains(", falls ") && !row.contains(WAITING) {
            rows.push(row);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let (high, ticks) = edges(&scene, "SWDIO", a, b);
    let falls: Vec<i64> = ticks
        .into_iter()
        .skip(usize::from(!high))
        .step_by(2)
        .collect();
    let lasts = falls.windows(2).map(|w| w[1] - w[0]);
    let (short, long) = (lasts.clone().min().unwrap(), lasts.max().unwrap());
    let longest = format!("longest {}.{:06} ms", long / 1_000_000, long % 1_000_000);
    let says = [format!("shortest {short} ns"), longest];
    let has = |row: &&String| says.iter().all(|says| row.contains(says));
    assert_eq!(rows.iter().find(|row| !has(row)), None, "{says:?}");
    assert!(rows[0].contains(&format!(", falls {}", format_count(falls.len() as i64))));

    let falls = head(&mut scene, "falls, ").expect("the head turned");
    assert_eq!(falls.center().y, rises.center().y);
    scene.click(falls.center());
    rows_until(&mut scene, "the rises", |rows| {
        rows[0].contains("rises 7,643, shortest 999 ns") && rows[0].contains("2.324735 ms")
    });
}

/// Far down in rows that need scrolling, the row a figure is of comes into sight, and a second
/// press puts the rows back.
#[test]
fn a_figures_row_comes_into_sight_and_goes_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(merged(&dir), 0, Some(900_000_000));
    rows_until(&mut scene, "the figures", whole);
    let row = |scene: &mut Scene, name: &str| {
        let nodes = scene.whole(vec![]);
        *at(&nodes, &format!("Height of {name}"))
    };
    let shelf = row(&mut scene, "the shelf");
    let was = row(&mut scene, "DIO0");
    assert!(was.top() > shelf.top(), "{was:?} is under {shelf:?}");
    // DIO0's is the last.
    let nodes = scene.seen().0;
    let periods = nodes
        .iter()
        .filter(|n| n.label.ends_with("the longest period"));
    let last = periods.count() - 1;
    let longest = figure(&mut scene, "the longest period", last).rect;
    scene.click(longest.center());
    scene.quiet();
    let there = row(&mut scene, "DIO0");
    assert!(there.bottom() <= shelf.top() + 1.0, "{there:?}");
    scene.click(longest.center());
    scene.quiet();
    assert_eq!(row(&mut scene, "DIO0"), was);
}

/// Copy gives the cursors and what each row says, units in the heads; Save the same, in a file
/// named for it. Asked for before every figure is in, both wait for the last.
#[test]
fn copy_and_save_give_the_whole_table_once_it_is_read() {
    let mut scene = listed(fixture("energy.tickwave"), 48_000, Some(96_000));
    scene.enable_export(true);
    rows_until(&mut scene, "the figures", whole);
    let (copy, save) = {
        let nodes = scene.whole(vec![]);
        (at(&nodes, COPY).center(), at(&nodes, SAVE).center())
    };
    // The button is let go in the first frame with the cursors elsewhere, which has nothing read
    // of them.
    let press = |scene: &mut Scene, at: egui::Pos2| {
        let mut events = click(at);
        let mut last = events.pop();
        events.into_iter().for_each(|e| _ = scene.whole(e));
        place(scene, 0, Some(960_000));
        let t = Instant::now();
        loop {
            let out = scene.whole_output(last.take().unwrap_or_default());
            let copied = copy_texts(&out).pop();
            out.drop_without_applying_deltas();
            let saved = scene.take_export().map(|e| (e.filename, e.text));
            if let Some(given) = saved.or(copied.map(|text| (String::new(), text))) {
                return given;
            }
            assert!(t.elapsed() < HANGS, "nothing came");
        }
    };
    let (_, text) = press(&mut scene, copy);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "A (ms)\tB (ms)\tlength (ms)\trate (Hz)");
    assert!(!text.contains(WAITING), "{text}");
    let i = lines.iter().find(|l| l.starts_with("I\t")).unwrap();
    assert!(i.contains("\t1000\t"), "of 1,000 samples: {i}");
    place(&mut scene, 0, None);
    scene.quiet();
    assert_eq!(press(&mut scene, save), ("a-to-b.tsv".to_owned(), text));
}
