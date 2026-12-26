//! Where the reader left off: what a recording opens again as, what wins over it, and what clears it.

use std::ops::Range;

use super::carrying::{capture, view};
use super::converting::data;
use super::menus::{WIDE, after, find};
use super::shaping::tick;
use super::*;
use crate::testing::{click as clicked, fixture};
use escapement_tickwave_egui::Y;

/// energy.tickwave's content id.
const ENERGY: &str = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326";

/// An app with nothing open, which keeps where the reader left off in `dir`.
fn keeping(dir: &Path) -> App {
    let mut app = app(None);
    app.left = Memory::new(Some(dir.join(LEFT_OFF)));
    app
}

/// `path` open in a window of its own, at `target`.
fn opened(ctx: &Context, dir: &Path, path: &Path, target: OpenAt) -> App {
    let mut app = keeping(dir);
    app.open(ctx, path.to_owned(), None, target);
    landed(&mut app, ctx);
    app
}

fn landed(app: &mut App, ctx: &Context) {
    run_until(app, ctx, WIDE, "the open", |app| app.opening.is_none());
    assert!(app.capture.is_some(), "{:?}", app.error);
}

/// The energy recording in `dir`, with a sidecar that has it open on two channels and `stretch`.
fn energy(dir: &Path, name: &str, stretch: Range<i64>) -> PathBuf {
    let path = dir.join(format!("{name}.tickwave"));
    std::fs::copy(fixture("energy.tickwave"), &path).unwrap();
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{ENERGY}\"\n\n[view]\nchannels = [\"I\", \"V\"]\nstart = {}\nend = {}\n",
        stretch.start, stretch.end
    );
    std::fs::write(dir.join(format!("{name}.annotations.toml")), hand).unwrap();
    path
}

fn names(of: &[&str]) -> Vec<String> {
    of.iter().map(|&n| n.to_owned()).collect()
}

/// The file where the reader left off is kept in, as text; nothing where there is none.
fn file(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(LEFT_OFF)).unwrap_or_default()
}

/// The first time, a recording opens as it was saved. A copy of it by another name, without its
/// sidecar, then opens as it was left: the stretch, the rows, their heights and scales, and the
/// cursors. Another recording under the first one's name opens as that was saved.
#[test]
fn a_recording_opens_as_it_was_left() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = energy(dir.path(), "one", 1_000..9_000);
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(view(&mut app), (names(&["I", "V"]), Some(1_000..9_000)));
    tick(&mut app, &ctx, &["DIO0", "V"]);
    let shown = capture(&mut app);
    shown.set_window(2_000..5_000);
    let (heights, traces) = shown.rows_mut();
    let current = traces[0].channel;
    traces[0].y = Y::Fixed {
        low: -0.25,
        high: 0.1,
    };
    heights.insert(current, 91.5);
    let plot = (quiet(&mut app, &ctx).into_iter())
        .find(|(l, _)| l.starts_with("Plot."))
        .unwrap();
    click(&mut app, &ctx, plot.1.center());
    until(&mut app, &ctx, "cursor A", |app| {
        app.capture.as_ref().unwrap().placed()[0].is_some()
    });
    let placed = capture(&mut app).placed();
    // Opened again in its place, it stands as it did.
    app.open(&ctx, path.clone(), None, OpenAt::default());
    landed(&mut app, &ctx);
    let left = (names(&["I", "DIO0"]), Some(2_000..5_000));
    assert_eq!(view(&mut app), left);
    // Another opened in its place keeps what was done until it came.
    let swd = fixture("identify-swd.tickwave");
    app.open(&ctx, swd, None, OpenAt::default());
    capture(&mut app).set_window(2_500..5_500);
    landed(&mut app, &ctx);
    drop(app);

    let copy = dir.path().join("copy.tickwave");
    std::fs::copy(&path, &copy).unwrap();
    let mut again = opened(&ctx, dir.path(), &copy, OpenAt::default());
    let left = (names(&["I", "DIO0"]), Some(2_500..5_500));
    assert_eq!(view(&mut again), left);
    let shown = capture(&mut again);
    assert_eq!(shown.placed(), placed);
    let (heights, traces) = shown.rows_mut();
    assert_eq!(heights.get(&current), Some(&91.5));
    assert_eq!(
        (traces[0].channel, traces[0].y),
        (
            current,
            Y::Fixed {
                low: -0.25,
                high: 0.1
            }
        )
    );
    // A hidden channel comes back in the recording's own place for it: the copy has no sidecar.
    tick(&mut again, &ctx, &["V"]);
    assert_eq!(view(&mut again).0, names(&["V", "I", "DIO0"]));
    capture(&mut again).set_window(3_000..4_000);
    drop(again);
    let mut third = opened(&ctx, dir.path(), &copy, OpenAt::default());
    let left = (names(&["V", "I", "DIO0"]), Some(3_000..4_000));
    assert_eq!(view(&mut third), left, "as the window's end left it");
    drop(third);

    std::fs::copy(fixture("identify-swd.tickwave"), &path).unwrap();
    std::fs::remove_file(dir.path().join("one.annotations.toml")).unwrap();
    let mut other = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(view(&mut other), (names(&["SWCLK", "SWDIO"]), None));
}

/// `--window` and `--at` win for the stretch, and the rest is as it was left.
#[test]
fn what_is_asked_for_wins_for_the_stretch() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = energy(dir.path(), "one", 1_000..9_000);
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    tick(&mut app, &ctx, &["V"]);
    capture(&mut app).set_window(2_000..5_000);
    drop(app);
    let note = "\n[[annotation]]\nid = \"here\"\nstart = 7000\nend = 7400\n";
    let sidecar = dir.path().join("one.annotations.toml");
    let hand = std::fs::read_to_string(&sidecar).unwrap() + note;
    std::fs::write(&sidecar, hand).unwrap();
    let window = OpenAt {
        window: Some(parse_window("100..200").unwrap()),
        ..OpenAt::default()
    };
    let mut asked = opened(&ctx, dir.path(), &path, window);
    assert_eq!(view(&mut asked), (names(&["I"]), Some(100..200)));
    capture(&mut asked).set_window(2_000..5_000);
    drop(asked);
    let at = OpenAt {
        id: Some("here".into()),
        ..OpenAt::default()
    };
    let mut asked = opened(&ctx, dir.path(), &path, at);
    until(&mut asked, &ctx, "the note", |app| {
        app.capture.as_ref().unwrap().window() != Some(2_000..5_000)
    });
    assert_eq!(view(&mut asked), (names(&["I"]), Some(6_900..7_500)));
}

/// An entry damaged into what no window writes still opens, with a row for each channel.
#[test]
fn a_damaged_entry_opens() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = energy(dir.path(), "one", 1_000..9_000);
    let saved = r#"{"channels": ["I", "V"], "start": 1000, "end": 9000}"#;
    let every = ["V", "I", "range", "under_range", "DIO0", "P"];
    let (low, high) = (i64::MIN, i64::MAX);
    let mines: [(String, &[&str]); 4] = [
        (
            r#""channels": ["I", "I", "V"], "start": 2000"#.into(),
            &["I", "V"],
        ),
        (r#""channels": [], "start": 9000, "end": 1000"#.into(), &[]),
        (format!(r#""start": {low}, "end": {high}"#), &every),
        (format!(r#""start": {}, "end": {high}"#, high - 1), &every),
    ];
    for (mine, rows) in mines {
        let entry = format!(
            r#"{{"version": 1, "recordings": [{{"id": "{ENERGY}",
                "view": {{"saved": {saved}, "mine": {{{mine}}}}},
                "heights": {{"I": 1e30, "V": -5}}, "scales": {{"I": [-1e308, 1e308]}},
                "cursors": [{low}, {high}]}}]}}"#
        );
        std::fs::write(dir.path().join(LEFT_OFF), entry).unwrap();
        let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
        for _ in 0..3 {
            quiet(&mut app, &ctx);
        }
        assert_eq!(view(&mut app).0, names(rows), "{mine}");
    }
}

/// A recording looked at and left as it was saved leaves nothing behind, so what its author saves
/// next shows; nor does a capture that isn't saved, or a file whose own annotations are read again.
#[test]
fn what_was_not_changed_is_not_kept() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = energy(dir.path(), "one", 1_000..9_000);
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    tick(&mut app, &ctx, &["DIO0"]);
    tick(&mut app, &ctx, &["DIO0"]);
    drop(app);
    assert_eq!(file(dir.path()), "");
    energy(dir.path(), "one", 3_000..4_000);
    let mut again = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(view(&mut again), (names(&["I", "V"]), Some(3_000..4_000)));
    drop(again);

    let mut app = keeping(dir.path());
    dropping(&mut app, &ctx, &[data().join("import/demo-logic.vcd")]);
    super::converting::settled(&mut app, &ctx, "the conversion");
    capture(&mut app).set_window(10..20);
    drop(app);
    assert_eq!(file(dir.path()), "");
}

/// A sidecar that says otherwise since wins where it does: a stretch saved since shows, with the
/// channels as they were left, and so the other way round.
#[test]
fn a_view_saved_since_wins_where_it_differs() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = energy(dir.path(), "one", 1_000..9_000);
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    tick(&mut app, &ctx, &["V"]);
    capture(&mut app).set_window(2_000..5_000);
    drop(app);
    energy(dir.path(), "one", 3_000..4_000);
    let mut again = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(view(&mut again), (names(&["I"]), Some(3_000..4_000)));
    capture(&mut again).set_window(5_000..6_000);
    drop(again);
    let sidecar = dir.path().join("one.annotations.toml");
    let hand = std::fs::read_to_string(&sidecar).unwrap();
    std::fs::write(&sidecar, hand.replace("\"I\", \"V\"", "\"P\"")).unwrap();
    let mut again = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(view(&mut again), (names(&["P"]), Some(5_000..6_000)));
}

/// Two windows on one recording: the last to write has it, and each leaves the other's recordings.
#[test]
fn two_windows_keep_each_others() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let one = energy(dir.path(), "one", 1_000..9_000);
    let two = fixture("identify-swd.tickwave");
    let mut first = opened(&ctx, dir.path(), &one, OpenAt::default());
    let mut second = opened(&ctx, dir.path(), &two, OpenAt::default());
    capture(&mut first).set_window(2_000..5_000);
    capture(&mut second).set_window(400..700);
    drop(second);
    drop(first);
    let mut first = opened(&ctx, dir.path(), &one, OpenAt::default());
    let mut second = opened(&ctx, dir.path(), &two, OpenAt::default());
    assert_eq!(view(&mut first).1, Some(2_000..5_000));
    assert_eq!(view(&mut second).1, Some(400..700));

    // One that changed nothing since it opened leaves what the other wrote.
    let mut also = opened(&ctx, dir.path(), &one, OpenAt::default());
    capture(&mut also).set_window(6_000..7_000);
    drop(also);
    drop(first);
    let mut first = opened(&ctx, dir.path(), &one, OpenAt::default());
    assert_eq!(view(&mut first).1, Some(6_000..7_000));
}

/// Clear the list says that it forgets this too, and does: every recording opens as it was saved, and
/// the one open is not kept again until it is opened again.
#[test]
fn clearing_the_list_forgets_where_the_reader_left_off() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let one = energy(dir.path(), "one", 1_000..9_000);
    let mut app = opened(&ctx, dir.path(), &one, OpenAt::default());
    app.recent.add("/a/b.tickwave");
    ctx.global_style_mut(|s| {
        s.interaction.tooltip_delay = 0.0;
        s.interaction.show_tooltips_only_when_still = false;
    });
    capture(&mut app).set_window(2_000..5_000);
    app.keep_left();
    assert!(file(dir.path()).contains("2000"));

    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let nodes = after(
        &mut app,
        &ctx,
        WIDE,
        clicked(find(&nodes, "File").rect.center()),
    );
    let recent = find(&nodes, "Open recent").rect.center();
    let nodes = after(&mut app, &ctx, WIDE, clicked(recent));
    let clear = find(&nodes, "Clear the list").rect.center();
    // egui shows no hover text within 0.1 s of a press.
    let mut over = vec![vec![]; 10];
    over.push(vec![egui::Event::PointerMoved(clear)]);
    let nodes = after(&mut app, &ctx, WIDE, over);
    let says = "Also forgets where you left off in each recording";
    assert!(nodes.iter().any(|n| n.value == says), "its hover text");
    after(&mut app, &ctx, WIDE, clicked(clear));
    assert!(!file(dir.path()).contains("2000"), "{}", file(dir.path()));
    capture(&mut app).set_window(6_000..7_000);
    drop(app);
    assert!(!file(dir.path()).contains("6000"), "{}", file(dir.path()));

    let mut again = opened(&ctx, dir.path(), &one, OpenAt::default());
    assert_eq!(view(&mut again).1, Some(1_000..9_000));
    capture(&mut again).set_window(6_000..7_000);
    drop(again);
    assert!(file(dir.path()).contains("6000"));
}
