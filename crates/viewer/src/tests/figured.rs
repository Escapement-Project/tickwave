//! The figure beside each row of a list, and the list A to B, while a capture is moved and trimmed: what
//! those of the recording say that Save writes of it.

use std::ops::Range;

use egui::accesskit::Role;

use super::converting::settled;
use super::deriving::{added, choose, form, list};
use super::merging::{merging, typed};
use super::saving::problem;
use super::shaping::{nodes, typing};
use super::*;
use crate::testing::{HANGS, Node};

/// The figure at the end of each row in sight, and what they come to together.
type Shows = (Vec<String>, Option<String>);

/// Has the dropdown that reads `now` read as one of its options that ends in `then`.
fn takes(app: &mut App, ctx: &Context, now: &str, then: &str) {
    let buttons = |app: &mut App| {
        let nodes = nodes(app, ctx).into_iter();
        (nodes
            .filter(|n| n.role == Role::Button)
            .map(|n| (n.label, n.rect)))
        .collect::<Vec<_>>()
    };
    // Its spread moves what is over the rows as it comes in.
    let t = std::time::Instant::now();
    while !(buttons(app).iter()).any(|(label, _)| label.starts_with("shortest ")) {
        assert!(t.elapsed() < HANGS, "the spread");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    comes(app, ctx, now);
    let before = buttons(app);
    press(app, ctx, now);
    let options = |app: &mut App| {
        let new = buttons(app).into_iter().filter(|b| !before.contains(b));
        new.collect::<Vec<_>>()
    };
    let t = std::time::Instant::now();
    let mut at = options(app);
    // Once the menu lies still: a figure joins it as it's known that there is one.
    loop {
        let next = options(app);
        if next == at && next.iter().any(|(label, _)| label.ends_with(then)) {
            break;
        }
        assert!(t.elapsed() < HANGS, "{then} under {now}: {next:?}");
        at = next;
    }
    let option = at.iter().rfind(|(label, _)| label.ends_with(then));
    let (_, rect) = option.unwrap_or_else(|| panic!("{then} in {at:?}"));
    click(app, ctx, rect.center());
}

fn shows(app: &mut App, ctx: &Context) -> Shows {
    let nodes = nodes(app, ctx);
    let plain = |says: &str| says.replace('\u{a0}', " ");
    let rows = nodes.iter().filter(|n| n.role == Role::ListBoxOption);
    let figures = rows.map(|n| plain(n.label.split("  ").nth(2).unwrap_or_default()));
    let total = |says: &str| says == "–" || says == "…" || says.ends_with(['C', 'J']);
    let sum = |n: &&Node| n.role == Role::Label && total(&n.value);
    let sum = nodes.iter().find(sum).map(|n| plain(&n.value));
    (figures.collect(), sum)
}

/// Waits for the list to show `want`.
fn comes_to(app: &mut App, ctx: &Context, want: &Shows, what: &str) {
    let t = std::time::Instant::now();
    loop {
        let now = shows(app, ctx);
        if now == *want {
            return;
        }
        assert!(t.elapsed() < HANGS, "{what}: {now:?} for {want:?}");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

fn channel(app: &App, name: &str) -> usize {
    let viewer = app.tab.capture.as_ref().unwrap().viewer();
    let named = viewer.recording(|r| r.channels().iter().position(|c| c.name == name));
    named.unwrap()
}

/// Moves each of `names` by `by` and has it keep `keep` of its own.
fn shape(app: &mut App, names: &[&str], by: i64, keep: Option<Range<i64>>) {
    for name in names {
        let c = channel(app, name);
        let shape = &mut list(app).shape;
        shape.set_offset(c, by);
        shape.set_keep(c, keep.clone());
    }
}

/// Saves, or says why that can't be.
fn saves(app: &mut App, ctx: &Context) -> Option<String> {
    press(app, ctx, "Save");
    run_until(app, ctx, SIZE, "the save", |app| {
        let saved = |c: &Capture| c.stage.saved().is_some();
        problem(app).is_some() || app.tab.capture.as_ref().is_some_and(saved)
    });
    settled(app, ctx, "what was saved");
    problem(app)
}

/// 1.2 ms of a microsecond a tick: V of 2 V, I that goes from 1 mA to 6 mA in steps of 200 µs, D
/// high over every other 100 µs, and P, the power of V and I. The list is of the times D is high.
fn pulses(dir: &tempfile::TempDir) -> (Context, App) {
    let mut text = String::from("Time [s],V [V],I [A],D\n");
    for i in 0..1200 {
        let (amperes, high) = (0.001 * f64::from(1 + i / 200), i / 100 % 2);
        text += &format!("{:.6},2,{amperes},{high}\n", f64::from(i) * 1e-6);
    }
    let path = dir.path().join("pulses.csv");
    std::fs::write(&path, text).unwrap();
    let (ctx, mut app) = (desktop_context(), app(None));
    crate::testing::set_save_to(&ctx, dir.path().join("pulses.tickwave"));
    dropping(&mut app, &ctx, &[path]);
    settled(&mut app, &ctx, "the conversion");
    form(&mut app, &ctx);
    press(&mut app, &ctx, "Power");
    choose(&mut app, &ctx, "Voltage", "V");
    choose(&mut app, &ctx, "Current", "I");
    typing(&mut app, &ctx, "Name", "P");
    press(&mut app, &ctx, "Add the row");
    added(&mut app, &ctx);
    press(&mut app, &ctx, "time between two wires");
    takes(&mut app, &ctx, "To which of its edges: rises", "falls");
    (ctx, app)
}

fn says(figures: [&str; 5], sum: Option<&str>) -> Shows {
    (figures.map(str::to_owned).into(), sum.map(str::to_owned))
}

/// The samples from 350 µs to 950 µs, 30 µs later: 20 µs of the second time D is high have one, and
/// 80 µs of the last.
#[test]
fn a_figure_is_what_the_saved_recording_says_while_the_capture_is_moved_and_trimmed() {
    let starts = |unit: &str, by: i32, cut: usize| {
        let mut reads = [1, 2, 3, 4, 5].map(|v| format!("{} {unit}", v * by));
        reads[..cut].fill(String::new());
        (reads.into(), None)
    };
    let charge = ["–", "40.00 nC", "300.0 nC", "400.0 nC", "400.0 nC"];
    let energy = ["–", "80.00 nJ", "600.0 nJ", "800.0 nJ", "800.0 nJ"];
    let total = says(charge, Some("1.140 µC"));
    let worked = says(energy, Some("2.280 µJ"));
    for (beside, word, (unit, by), total) in [
        ("I", "charge", ("mA", 1), total),
        ("P", "energy", ("mW", 2), worked),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, mut app) = pulses(&dir);
        takes(&mut app, &ctx, "Channel: D", beside);
        // One after the other: what was read is no more use after a trim alone, either.
        shape(&mut app, &["V", "I"], 30, None);
        comes_to(&mut app, &ctx, &starts(unit, by, 0), "as it starts, moved");
        shape(&mut app, &["V", "I"], 30, Some(350..950));
        let read = starts(unit, by, 2);
        comes_to(&mut app, &ctx, &read, "as it starts, shaped");
        takes(&mut app, &ctx, "Figure: as it starts", word);
        comes_to(&mut app, &ctx, &total, "shaped");
        assert_eq!(saves(&mut app, &ctx), None);
        comes_to(&mut app, &ctx, &total, "saved");
        takes(&mut app, &ctx, &format!("Figure: {word}"), "as it starts");
        comes_to(&mut app, &ctx, &read, "as it starts, saved");
    }
}

/// Save has no power to write of two channels that don't keep the same.
#[test]
fn a_power_has_no_figure_while_one_of_its_two_channels_alone_is_trimmed() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = pulses(&dir);
    takes(&mut app, &ctx, "Channel: D", "P");
    takes(&mut app, &ctx, "Figure: as it starts", "energy");
    let whole = ["200.0 nJ", "400.0 nJ", "600.0 nJ", "800.0 nJ", "1.000 µJ"];
    let whole = says(whole, Some("3.000 µJ"));
    for name in ["V", "I"] {
        comes_to(&mut app, &ctx, &whole, "as recorded");
        shape(&mut app, &[name], 0, Some(350..950));
        comes_to(&mut app, &ctx, &says(["–"; 5], Some("–")), name);
        shape(&mut app, &[name], 0, None);
    }
    shape(&mut app, &["I"], 0, Some(350..950));
    let why = saves(&mut app, &ctx).unwrap();
    assert!(
        why.contains("P: V and I weren't sampled at the same times"),
        "{why}"
    );
}

/// A sample every 10 µs beside clock periods of 1 µs: those between the cut and the first sample
/// after it have none.
#[test]
fn a_merges_figures_are_the_merged_recordings() {
    let ctx = desktop_context();
    let (dir, mut app) = merging(&ctx);
    crate::testing::set_save_to(&ctx, dir.path().join("merged.tickwave"));
    typed(&mut app, &ctx, "Align energy.tickwave by", "370.005 ms");
    // Halfway to its sample at 376.725 ms, from before the clock starts at 376.72.
    const SAMPLE: i64 = 120_000;
    let from = 671 * SAMPLE + SAMPLE / 2;
    for name in ["V", "I"] {
        let c = channel(&app, name);
        list(&mut app)
            .shape
            .set_keep(c, Some(from..from + 40 * SAMPLE));
    }
    press(&mut app, &ctx, "time between two wires");
    takes(&mut app, &ctx, "Channel: SWCLK", "P");
    takes(&mut app, &ctx, "Figure: as it starts", "energy");
    let t = std::time::Instant::now();
    let shaped = loop {
        let now = shows(&mut app, &ctx);
        let read = !now.0.is_empty() && now.0.iter().all(|v| !v.is_empty());
        if read && now.1.as_ref().is_some_and(|sum| sum != "…") {
            break now;
        }
        assert!(t.elapsed() < HANGS, "{now:?}");
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    assert!(shaped.0.iter().any(|v| v == "–") && shaped.0.iter().any(|v| v != "–"));
    assert_eq!(saves(&mut app, &ctx), None);
    comes_to(&mut app, &ctx, &shaped, "saved");
}

/// What the list A to B says of each channel with the cursors at each of `at`, and of how I rises and
/// falls.
fn a_to_b(app: &mut App, ctx: &Context, at: &[[i64; 2]]) -> Vec<Vec<String>> {
    open_list(app, List::Cursors);
    let capture = app.tab.capture.as_mut().unwrap();
    capture.place_cursors(at[0]);
    let t = std::time::Instant::now();
    let opens = loop {
        let mut nodes = nodes(app, ctx).into_iter();
        if let Some(found) = nodes.find(|n| n.label == "Rise and fall times of I") {
            break found;
        }
        assert!(t.elapsed() < HANGS, "no list");
    };
    if !opens.on {
        click(app, ctx, opens.rect.center());
    }
    let of = |ends: &[i64; 2]| {
        let capture = app.tab.capture.as_mut().unwrap();
        capture.place_cursors(*ends);
        let t = std::time::Instant::now();
        loop {
            let nodes = nodes(app, ctx);
            let capture = app.tab.capture.as_mut().unwrap();
            let stand = capture.placed() == ends.map(Some);
            if stand && matches!(capture.shelf_mut().waits(), Some((0, 1..))) {
                let rows = nodes.into_iter().filter(|n| n.role == Role::Row);
                // A row worked out from two has another place once saved.
                let mut rows: Vec<String> = rows.map(|n| n.label).collect();
                rows.sort();
                return rows;
            }
            assert!(t.elapsed() < HANGS, "{ends:?}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    at.iter().map(of).collect()
}

/// What the list A to B says at each of `at` is what it says once saved, which this gives, and with
/// nothing trimmed another.
fn as_saved(
    (app, ctx): (&mut App, &Context),
    names: &[&str],
    (by, keep): (i64, Range<i64>),
    at: &[[i64; 2]],
) -> Vec<Vec<String>> {
    // Read whole first: that is of no use once a trim alone is another.
    shape(app, names, by, None);
    let whole = a_to_b(app, ctx, at);
    let last = at.len() - 1;
    shape(app, names, by, Some(keep));
    let cut = a_to_b(app, ctx, &at[last..]);
    assert_ne!(cut[0], whole[last], "{names:?}");
    let shaped = a_to_b(app, ctx, at);
    assert_eq!(saves(app, ctx), None);
    let saved = a_to_b(app, ctx, at);
    for ((at, shaped), saved) in at.iter().zip(&shaped).zip(&saved) {
        assert_eq!(shaped, saved, "{names:?} at {at:?}");
    }
    saved
}

/// D keeps from its rise at 300 µs up to the one at 900, and V and I the same, 30 µs later.
#[test]
fn the_list_a_to_b_says_what_the_saved_recording_says_while_the_capture_is_shaped() {
    // From inside to outside, to where the cut is, inside, outside on either side, and over it all.
    let at = [
        [500, 1000],
        [100, 930],
        [440, 480],
        [929, 931],
        [0, 300],
        [950, 1100],
        [0, 1190],
    ];
    for (names, over_all, outside) in [
        (
            &["D"][..],
            "D, edges 6, rises 3, shortest 200 µs, median 200 µs, longest 200 µs, clock 5.00 kHz, \
             mean of 2 periods",
            "D, edges –, rises –, shortest –, median –, longest –, clock –",
        ),
        (
            &["V", "I"],
            "I, at A –, at B –, least 2 mA, greatest 5 mA, mean 4 mA, of 600 samples, charge 2.100 µC",
            "I, at A –, at B –, least –, greatest –, mean –, of 0 samples, charge –",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, mut app) = pulses(&dir);
        let says = as_saved((&mut app, &ctx), names, (30, 300..900), &at);
        for (at, want) in [(6, over_all), (5, outside), (4, outside)] {
            assert!(says[at].contains(&want.to_owned()), "{:?}", says[at]);
        }
    }
}

/// I reads 2 mA from 200 µs on, and keeps it from 300. D rises at 300 and at 500, 30 µs later.
#[test]
fn a_figure_of_the_list_a_to_b_goes_to_a_place_that_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = pulses(&dir);
    shape(&mut app, &["I"], 0, Some(300..900));
    shape(&mut app, &["D"], 30, Some(300..900));
    a_to_b(&mut app, &ctx, &[[0, 1190]]);
    for (figure, at) in [
        ("2\u{a0}mA, the least value", 250..350),
        ("200\u{a0}µs, the shortest period", 280..580),
    ] {
        app.tab.capture.as_mut().unwrap().set_window(500..600);
        press(&mut app, &ctx, figure);
        run_until(&mut app, &ctx, SIZE, figure, |app| {
            app.tab.capture.as_ref().unwrap().window() == Some(at.clone())
        });
    }
}

/// DIO0 isn't known from 10 ms to 10.5: cut in there, it is known up to that, or from after it. I is cut
/// alike, which rises and falls all along.
#[test]
fn a_wire_cut_in_a_gap_does_what_it_does_in_the_merged_recording() {
    const MS: i64 = 12_000_000;
    let gap = 380 * MS + MS / 200;
    let at = [
        // Up to where it isn't known, there, from there on, over it, and over all of it.
        [gap - MS, gap],
        [gap + MS / 20, gap + MS / 10],
        [gap + MS / 4, gap + 9 * MS],
        [gap - MS, gap + MS],
        [371 * MS, 400 * MS],
    ];
    let none = "DIO0, edges –, rises –, shortest –, median –, longest –, clock –".to_owned();
    for (keep, has) in [
        (2 * MS..10 * MS + MS / 5, [true, false, false, true, true]),
        (10 * MS + MS / 5..20 * MS, [false, false, true, true, true]),
    ] {
        let ctx = desktop_context();
        let (dir, mut app) = merging(&ctx);
        crate::testing::set_save_to(&ctx, dir.path().join("merged.tickwave"));
        typed(&mut app, &ctx, "Align energy.tickwave by", "370.005 ms");
        let says = as_saved((&mut app, &ctx), &["DIO0", "V", "I"], (0, keep), &at);
        let reads: Vec<bool> = says.iter().map(|rows| !rows.contains(&none)).collect();
        assert_eq!(reads, has);
    }
}
