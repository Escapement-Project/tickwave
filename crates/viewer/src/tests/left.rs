//! Where the reader left off: what a recording opens again as, what wins over it, and what clears it.

use std::ops::Range;

use super::carrying::{capture, lay, view};
use super::converting::data;
use super::entries::{WIDE, after, dropped, find};
use super::shaping::tick;
use super::*;
use crate::testing::{click as clicked, fixture};
use escapement_tickwave_egui::Y;
use escapement_tickwave_egui::view::format::annotations::persistence::{
    Edge, Persistence as Table,
};

/// energy.tickwave's content id.
const ENERGY: &str = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326";

/// identify-swd.tickwave's.
pub(super) const SWD: &str =
    "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697";

/// An app with nothing open, which keeps where the reader left off in `dir`.
fn keeping(dir: &Path) -> App {
    let mut app = app(None);
    app.shared.left = Memory::new(Some(dir.join(LEFT_OFF)));
    app
}

/// `path` open in a window of its own, at `target`.
fn opened(ctx: &Context, dir: &Path, path: &Path, target: OpenAt) -> App {
    open_in(keeping(dir), ctx, path, target)
}

fn open_in(mut app: App, ctx: &Context, path: &Path, target: OpenAt) -> App {
    app.tab
        .open(&mut app.shared, ctx, path.to_owned(), None, target);
    landed(&mut app, ctx);
    app
}

fn landed(app: &mut App, ctx: &Context) {
    run_until(app, ctx, WIDE, "the open", |app| app.tab.opening.is_none());
    assert!(app.tab.capture.is_some(), "{:?}", app.tab.error);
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
        app.tab.capture.as_ref().unwrap().placed()[0].is_some()
    });
    let placed = capture(&mut app).placed();
    // Opened again in its place, it stands as it did.
    app.tab
        .open(&mut app.shared, &ctx, path.clone(), None, OpenAt::default());
    landed(&mut app, &ctx);
    let left = (names(&["I", "DIO0"]), Some(2_000..5_000));
    assert_eq!(view(&mut app), left);
    // Another opened in its place keeps what was done until it came.
    let swd = fixture("identify-swd.tickwave");
    app.tab
        .open(&mut app.shared, &ctx, swd, None, OpenAt::default());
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
    // A scale of the whole recording is how one opens, and one fitted to the window is kept.
    let (_, traces) = capture(&mut again).rows_mut();
    assert_eq!(traces[0].y, Y::Whole);
    traces[1].y = Y::Fit;
    capture(&mut again).set_window(3_000..4_000);
    drop(again);
    let mut third = opened(&ctx, dir.path(), &copy, OpenAt::default());
    let left = (names(&["V", "I", "DIO0"]), Some(3_000..4_000));
    assert_eq!(view(&mut third), left, "as the window's end left it");
    let ys = |app: &mut App| -> Vec<Y> {
        let (_, traces) = capture(app).rows_mut();
        traces.iter().map(|t| t.y).collect()
    };
    assert_eq!(ys(&mut third), [Y::Whole, Y::Fit]);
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
        app.tab.capture.as_ref().unwrap().window() != Some(2_000..5_000)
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
                "heights": {{"I": 1e30, "V": -5}}, "lengths": {{"range": 1e30, "V": 3, "gone": null}}, "scales": {{"I": [-1e308, 1e308]}},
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

/// identify-swd in `dir`, with no annotations.
fn swd(dir: &Path) -> PathBuf {
    let path = dir.join("swd.tickwave");
    std::fs::copy(fixture("identify-swd.tickwave"), &path).unwrap();
    path
}

/// The decoder that `+ Row` offers as `named` added, and in the document.
pub(super) fn add_decoder(app: &mut App, ctx: &Context, named: &str) {
    let before = capture(app).decoders().len();
    press(app, ctx, "+ Row");
    quiet(app, ctx);
    // The channels named for a decoder stand after its name.
    let typed = egui::Event::Text(named.split(", ").next().unwrap().into());
    frame(app, ctx, vec![typed], false, None).drop_without_applying_deltas();
    let t = std::time::Instant::now();
    while !quiet(app, ctx).iter().any(|(l, _)| l == named) {
        assert!(t.elapsed() < crate::testing::HANGS, "{named} in the list");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    press(app, ctx, named);
    press(app, ctx, "Put it on");
    until(app, ctx, "the decoder", |app| {
        (app.tab.capture.as_ref()).is_some_and(|c| c.decoders().len() == before + 1)
    });
    unsaved(app, ctx);
}

fn unsaved(app: &mut App, ctx: &Context) {
    until(app, ctx, "the decoders in the document", |app| {
        app.tab.capture.as_ref().unwrap().editing_changed()
    });
}

/// Whether the window's close asks first, the ask then put away.
fn asks(app: &mut App, ctx: &Context) -> bool {
    let out = frame(app, ctx, vec![], true, None);
    let stays = commands(out).contains(&egui::ViewportCommand::CancelClose);
    assert_eq!(stays, matches!(app.tab.leaving, Some(Leave::Close)));
    app.tab.leaving = None;
    stays
}

/// A decoder added and not saved is kept without asking, as the window closes and as another opens.
/// The recording opens with it, not saved still, and Save puts it in the recording, which then opens
/// so by itself.
#[test]
fn a_decoder_added_is_kept_without_asking() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = swd(dir.path());
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    add_decoder(&mut app, &ctx, "SWD, SWCLK SWDIO");
    // On both channels, it is open until it is shut.
    let open = |app: &mut App| {
        quiet(app, &ctx);
        capture(app).decoding().unwrap().1.opened().to_vec()
    };
    until(&mut app, &ctx, "its rows", |app| {
        !app.tab
            .capture
            .as_ref()
            .unwrap()
            .decoding()
            .unwrap()
            .1
            .opened()
            .is_empty()
    });
    press(&mut app, &ctx, "SWD's rows");
    assert_eq!(open(&mut app), names(&[]));
    assert!(!asks(&mut app, &ctx));
    drop(app);

    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(capture(&mut app).decoders(), names(&["swd"]));
    assert_eq!(open(&mut app), names(&[]));
    unsaved(&mut app, &ctx);
    assert!(quiet(&mut app, &ctx).iter().any(|(l, _)| l == "Save"));
    // One added as another opens in its place, as one of a set's list does, is kept too.
    let other = fixture("energy.tickwave");
    let at = OpenAt::default();
    (app.tab).open(&mut app.shared, &ctx, other.clone(), None, at);
    assert!(app.tab.opening.is_some() && app.tab.leaving.is_none());
    add_decoder(&mut app, &ctx, "Clock");
    landed(&mut app, &ctx);
    assert!(app.tab.leaving.is_none());
    assert_eq!(capture(&mut app).path(), other);
    drop(app);

    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(capture(&mut app).decoders(), names(&["swd", "clock"]));
    unsaved(&mut app, &ctx);
    capture(&mut app).set_window(500..900);
    press(&mut app, &ctx, "Save");
    until(&mut app, &ctx, "the save", |app| {
        !app.tab.capture.as_ref().unwrap().editing_changed()
    });
    assert!(!asks(&mut app, &ctx));
    drop(app);
    assert!(!file(dir.path()).contains("decoders"));
    assert!(!file(dir.path()).contains("view"), "{}", file(dir.path()));
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(capture(&mut app).decoders(), names(&["swd", "clock"]));
    assert_eq!(capture(&mut app).window(), Some(500..900));
    assert!(!capture(&mut app).editing_changed());
}

/// Where the reader doesn't have a recording open where they left it, it opens as it was saved, with
/// the decoders they added and the persistence views they set up, and haven't saved.
#[test]
fn opened_as_it_was_saved_it_has_what_isnt() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = swd(dir.path());
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    add_decoder(&mut app, &ctx, "SWD, SWCLK SWDIO");
    lay((&mut app, &ctx), ("SWCLK", Edge::Fall), None, true);
    let mine = capture(&mut app).lays().written();
    capture(&mut app).set_window(500..900);
    drop(app);
    for (as_left, window) in [(false, None), (true, Some(500..900))] {
        let mut app = keeping(dir.path());
        app.shared.settings.open_as_left = as_left;
        let mut app = open_in(app, &ctx, &path, OpenAt::default());
        assert_eq!(capture(&mut app).decoders(), names(&["swd"]));
        assert_eq!(capture(&mut app).lays().written(), mine);
        assert!(capture(&mut app).lays().unsaved());
        assert_eq!(capture(&mut app).window(), window);
        // As it was, for the next.
        capture(&mut app).set_window(500..900);
    }
}

/// A recording left with its notes open opens with them open, and has them read.
#[test]
fn a_recording_opens_on_the_list_it_was_left_with() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = swd(dir.path());
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(capture(&mut app).shelf_mut().opened(), None);
    annotations(&mut app, &ctx);
    drop(app);
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(capture(&mut app).shelf_mut().opened(), Some(&List::Notes));
    until(&mut app, &ctx, "the notes' document", |app| {
        app.tab.capture.as_ref().unwrap().document().is_some()
    });
}

/// So does one left with the list A to B open, its cursors with it.
#[test]
fn a_recording_opens_on_the_list_a_to_b() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = swd(dir.path());
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    let ends = [376_000_000, 390_000_000];
    capture(&mut app).place_cursors(ends);
    after(&mut app, &ctx, WIDE, vec![vec![]; 3]);
    open_list(&mut app, List::Cursors);
    after(&mut app, &ctx, WIDE, vec![vec![]; 3]);
    drop(app);
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    after(&mut app, &ctx, WIDE, vec![vec![]; 3]);
    let shown = capture(&mut app);
    assert_eq!(shown.shelf_mut().opened(), Some(&List::Cursors));
    assert_eq!(shown.placed(), ends.map(Some));
}

/// The errors a reader expects are kept with how the recording was left, and are of it alone. They
/// stay as the view is put back to how it was saved, which takes their decoder away, and are
/// expected again once that is back.
#[test]
fn errors_expected_are_kept_for_the_recording() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bus.tickwave");
    let bus = "../../testdata/decoders/i2c.tickwave";
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join(bus), &path).unwrap();
    let says = |app: &mut App, foot: &str| {
        let t = std::time::Instant::now();
        let mut nodes = quiet(app, &ctx);
        while !nodes.iter().any(|(l, _)| l == foot) {
            assert!(t.elapsed() < crate::testing::HANGS, "{foot} in {nodes:?}");
            std::thread::sleep(std::time::Duration::from_millis(2));
            nodes = quiet(app, &ctx);
        }
    };
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    add_decoder(&mut app, &ctx, "I2C, SCL SDA");
    open_list(&mut app, List::Errors);
    says(&mut app, "2 errors");
    press(&mut app, &ctx, "Expect these: No answer from 0x2C");
    let expected = "1 error, 1 more that you expect";
    says(&mut app, expected);

    let reset = "Reset the view to how it was saved";
    assert_eq!(from_sheet(&mut app, &ctx, reset), None);
    assert_eq!(capture(&mut app).decoders(), names(&[]));
    let back = "Go back to how I had the view";
    assert_eq!(from_sheet(&mut app, &ctx, back), None);
    open_list(&mut app, List::Errors);
    says(&mut app, expected);
    drop(app);

    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    open_list(&mut app, List::Errors);
    says(&mut app, expected);
    drop(app);

    let mut app = keeping(dir.path());
    app.shared.settings.open_as_left = false;
    let mut app = open_in(app, &ctx, &path, OpenAt::default());
    open_list(&mut app, List::Errors);
    says(&mut app, expected);
    // Nothing differs from how it was saved but what is expected, which is kept alone too.
    assert_eq!(from_sheet(&mut app, &ctx, reset), None);
    drop(app);
    let kept = file(dir.path());
    assert!(
        !kept.contains("decoders") && kept.contains("No answer from 0x2C"),
        "{kept}"
    );
    let other = swd(dir.path());
    let mut app = opened(&ctx, dir.path(), &other, OpenAt::default());
    add_decoder(&mut app, &ctx, "SWD, SWCLK SWDIO");
    let (_, state, ..) = capture(&mut app).decoding().unwrap();
    assert_eq!(state.expected(), []);
}

/// A sidecar with SWD on its two wires.
fn hand() -> String {
    format!(
        "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{SWD}\"\n\n[[decode]]\nid = \"swd\"\n\
         decoder = \"swd\"\nversion = 1\ninputs = {{ SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }}\n"
    )
}

/// With the decoders as the recording has them, the sheet says so in place of putting them back; with
/// no decoders, it has nothing of them.
#[test]
fn the_recordings_settings_are_off_where_the_decoders_are_as_it_has_them() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = swd(dir.path());
    let offered = |app: &mut App| {
        let nodes = dropped(app, &ctx, SIZE);
        let mut entry = nodes
            .into_iter()
            .filter(|n| n.label == "Use the recording's settings");
        entry.next().map(|n| (n.off, n.says))
    };
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(offered(&mut app), None);
    std::fs::write(dir.path().join("swd.annotations.toml"), hand()).unwrap();
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    until(&mut app, &ctx, "the decoder", |app| {
        let capture = app.tab.capture.as_ref().unwrap();
        capture.decoder_settings().is_some()
    });
    let alike = "The decoders are as the recording has them";
    assert_eq!(offered(&mut app), Some((true, alike.to_owned())));
}

/// A decoder the reader changed, kept without a Save: the recording opens with it, its form shows the
/// recording's own setting beside it, and the recording's sheet puts the recording's back.
#[test]
fn a_decoder_kept_is_marked_against_the_recordings() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = swd(dir.path());
    let table = |settings: &str| {
        format!(
            r#"{{"id": "swd", "decoder": "swd", "version": 1, "label": null,
                "inputs": {{"SWCLK": "SWCLK", "SWDIO": "SWDIO"}}, "settings": {{{settings}}}}}"#
        )
    };
    std::fs::write(dir.path().join("swd.annotations.toml"), hand()).unwrap();
    let left = format!(
        r#"{{"version": 1, "recordings": [{{"id": "{SWD}", "cursors": [null, null],
            "decoders": {{"saved": [{}], "mine": [{}]}}}}]}}"#,
        table(""),
        table(r#""turnaround": 2"#)
    );
    std::fs::write(dir.path().join(LEFT_OFF), left).unwrap();
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    unsaved(&mut app, &ctx);
    let shows = |app: &mut App, words: &str| {
        let started = std::time::Instant::now();
        while !quiet(app, &ctx).iter().any(|(l, _)| l == words) {
            assert!(started.elapsed() < crate::testing::HANGS, "no {words}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    shows(&mut app, "SWD");
    press(&mut app, &ctx, "SWD");
    shows(&mut app, "recording's: 1");
    press(&mut app, &ctx, "SWD");
    in_sheet(&mut app, &ctx, "Use the recording's settings");
    until(&mut app, &ctx, "the recording's", |app| {
        !app.tab.capture.as_ref().unwrap().editing_changed()
    });
    in_sheet(&mut app, &ctx, "Use my settings");
    unsaved(&mut app, &ctx);
}

/// A note is asked about as ever, with a decoder added beside it, and the decoder is kept whatever
/// the answer.
#[test]
fn a_note_is_asked_about_and_the_decoder_beside_it_kept() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = swd(dir.path());
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    add_decoder(&mut app, &ctx, "SWD, SWCLK SWDIO");
    assert!(!asks(&mut app, &ctx));
    add_a_note(&mut app, &ctx);
    until(&mut app, &ctx, "the note", |app| {
        (app.tab.capture.as_ref().unwrap().document()).is_some_and(|d| d.notes() == 1)
    });
    assert!(asks(&mut app, &ctx));
    drop(app);
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(capture(&mut app).decoders(), names(&["swd"]));
    unsaved(&mut app, &ctx);
    assert_eq!(capture(&mut app).document().unwrap().notes(), 0);
    // One added while another opens in its place is asked about when that has opened, though the decoder wasn't
    // as it began.
    let other = fixture("energy.tickwave");
    let at = OpenAt::default();
    (app.tab).open(&mut app.shared, &ctx, other.clone(), None, at);
    assert!(app.tab.opening.is_some() && app.tab.leaving.is_none());
    add_a_note(&mut app, &ctx);
    until(&mut app, &ctx, "the note", |app| {
        (app.tab.capture.as_ref().unwrap().document()).is_some_and(|d| d.notes() == 1)
    });
    landed(&mut app, &ctx);
    assert!(matches!(app.tab.leaving, Some(Leave::Place { .. })));
}

/// A decoder added on one of the sidecar's stays with it in a copy without the sidecar, and goes once
/// the sidecar no longer has the one it reads.
#[test]
fn a_decoder_goes_with_the_one_it_reads() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = swd(dir.path());
    let sidecar = dir.path().join("swd.annotations.toml");
    let head = format!("format = \"tickwave-annotations/1.1\"\nrecording_id = \"{SWD}\"\n");
    let table = "\n[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
                 inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
    std::fs::write(&sidecar, format!("{head}{table}")).unwrap();
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    add_decoder(&mut app, &ctx, "ADIv5 on SWD");
    drop(app);
    let left = file(dir.path());
    let copy = dir.path().join("copy.tickwave");
    std::fs::copy(&path, &copy).unwrap();
    let mut app = opened(&ctx, dir.path(), &copy, OpenAt::default());
    assert_eq!(capture(&mut app).decoders(), names(&["wire", "adiv5"]));
    drop(app);
    std::fs::write(dir.path().join(LEFT_OFF), left).unwrap();
    std::fs::write(&sidecar, head).unwrap();
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(capture(&mut app).decoders(), names(&[]));
}

/// Decoders that can't be kept are asked about as they were: with nowhere to keep them, in a file
/// that a later version wrote, where another window has others on the recording, and on the
/// recording open once the reader has cleared the list.
#[test]
fn decoders_that_cannot_be_kept_are_asked_about() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = swd(dir.path());
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    let mut other = opened(&ctx, dir.path(), &path, OpenAt::default());
    add_decoder(&mut app, &ctx, "SWD, SWCLK SWDIO");
    add_decoder(&mut other, &ctx, "Clock");
    assert!(!asks(&mut app, &ctx));
    assert!(asks(&mut other, &ctx), "this window's are kept");
    drop(other);

    let kept = file(dir.path());
    assert!(
        kept.contains("\"swd\"") && !kept.contains("clock"),
        "{kept}"
    );
    std::fs::write(dir.path().join(LEFT_OFF), "{\"version\": 2}").unwrap();
    assert!(asks(&mut app, &ctx), "a later version's file");
    std::fs::write(dir.path().join(LEFT_OFF), kept).unwrap();
    assert!(!asks(&mut app, &ctx));
    app.tab.forget(&mut app.shared);
    assert!(asks(&mut app, &ctx), "cleared");
    app.shared.left = Memory::default();
    assert!(asks(&mut app, &ctx), "nowhere");
}

/// Persistence views that can't be kept are asked about too: where another window has others on the
/// recording, and once the reader has cleared the list. A window that changed none leaves those of
/// another as they are.
#[test]
fn views_that_cannot_be_kept_are_asked_about() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = swd(dir.path());
    let window = || opened(&ctx, dir.path(), &path, OpenAt::default());
    let [mut app, mut other, mut third] = [window(), window(), window()];
    lay((&mut app, &ctx), ("SWCLK", Edge::Fall), None, false);
    app.tab.forget(&mut app.shared);
    assert!(!asks(&mut app, &ctx), "only opened");
    drop(app);

    let mut app = window();
    lay((&mut app, &ctx), ("SWCLK", Edge::Fall), None, true);
    lay((&mut other, &ctx), ("SWDIO", Edge::Fall), None, true);
    assert!(!asks(&mut app, &ctx));
    assert!(asks(&mut other, &ctx), "the first's are kept");
    capture(&mut third).set_window(500..900);
    drop(third);
    let kept = file(dir.path());
    let has = |of: &str| kept.contains(of);
    assert!(
        has("SWCLK-falls") && !has("SWDIO-falls") && has("500"),
        "{kept}"
    );
    app.tab.forget(&mut app.shared);
    assert!(asks(&mut app, &ctx), "cleared");
}

/// What `entry` in the recording's sheet says where it's off; none where it's on, and is then pressed.
fn from_sheet(app: &mut App, ctx: &Context, entry: &str) -> Option<String> {
    press_name(app, ctx);
    let nodes = after(app, ctx, SIZE, vec![]);
    let at = find(&nodes, entry);
    if at.off {
        let says = at.says.clone();
        press_name(app, ctx);
        return Some(says);
    }
    let place = at.rect.center();
    after(app, ctx, SIZE, clicked(place));
    None
}

/// Reset the view to how it was saved puts the stretch, the channels and the decoders back, with the
/// notes and the cursors where they are, and nothing is unsaved then; pressed again, as I had it. It
/// says why it's off where nothing differs, and on a capture.
#[test]
fn as_it_was_saved_goes_back_and_again() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = swd(dir.path());
    let sidecar = dir.path().join("swd.annotations.toml");
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{SWD}\"\n\n\
         [view]\nchannels = [\"SWDIO\"]\nstart = 1000\nend = 9000\n"
    );
    std::fs::write(&sidecar, hand).unwrap();
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    let nothing = Some("Nothing differs from how it was saved".to_owned());
    assert_eq!(
        from_sheet(&mut app, &ctx, "Reset the view to how it was saved"),
        nothing
    );

    add_decoder(&mut app, &ctx, "Clock");
    tick(&mut app, &ctx, &["SWCLK"]);
    let shown = capture(&mut app);
    shown.set_window(2_000..5_000);
    let row = shown.rows()[0];
    shown.rows_mut().0.insert(row, 80.0);
    let mine = view(&mut app);
    assert_eq!(
        from_sheet(&mut app, &ctx, "Reset the view to how it was saved"),
        None
    );
    assert_eq!(view(&mut app), (names(&["SWDIO"]), Some(1_000..9_000)));
    let shown = capture(&mut app);
    assert!(shown.rows_mut().0.is_empty());
    assert_eq!(shown.decoders(), names(&[]));
    until(&mut app, &ctx, "the text as saved", |app| {
        !app.tab.capture.as_ref().unwrap().editing_changed()
    });

    assert_eq!(
        from_sheet(&mut app, &ctx, "Go back to how I had the view"),
        None
    );
    assert_eq!(view(&mut app), mine);
    let shown = capture(&mut app);
    assert_eq!(shown.rows_mut().0.get(&row), Some(&80.0));
    assert_eq!(shown.decoders(), names(&["clock"]));
    unsaved(&mut app, &ctx);
    add_a_note(&mut app, &ctx);
    until(&mut app, &ctx, "the note", |app| {
        (app.tab.capture.as_ref().unwrap().document()).is_some_and(|d| d.notes() == 1)
    });
    let placed = capture(&mut app).placed();
    assert_eq!(
        from_sheet(&mut app, &ctx, "Reset the view to how it was saved"),
        None
    );
    until(&mut app, &ctx, "the decoder gone", |app| {
        let document = app.tab.capture.as_ref().unwrap().document().unwrap();
        !document.carrying().0.contains("[[decode]]")
    });
    let shown = capture(&mut app);
    assert_eq!(shown.document().unwrap().notes(), 1);
    assert!(shown.editing_changed(), "the note");
    assert_eq!(shown.placed(), placed);
    drop(app);
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(view(&mut app), (names(&["SWDIO"]), Some(1_000..9_000)));
    assert_eq!(
        from_sheet(&mut app, &ctx, "Reset the view to how it was saved"),
        nothing
    );

    // Saved as it is, there is nothing to go back to.
    capture(&mut app).set_window(3_000..4_000);
    assert_eq!(
        from_sheet(&mut app, &ctx, "Reset the view to how it was saved"),
        None
    );
    add_decoder(&mut app, &ctx, "SWD, SWCLK SWDIO");
    press(&mut app, &ctx, "Save");
    until(&mut app, &ctx, "the save", |app| {
        !app.tab.capture.as_ref().unwrap().editing_changed()
    });
    assert_eq!(
        from_sheet(&mut app, &ctx, "Reset the view to how it was saved"),
        nothing
    );

    let mut app = keeping(dir.path());
    dropping(&mut app, &ctx, &[data().join("import/demo-logic.vcd")]);
    super::converting::settled(&mut app, &ctx, "the conversion");
    let first = Some("Save it as a recording first".to_owned());
    assert_eq!(
        from_sheet(&mut app, &ctx, "Reset the view to how it was saved"),
        first
    );
}

/// A persistence view the reader changed, and one taken away, are kept without asking and come back as
/// they were; the recording's file stays as it is. Reset puts back those the file has, and pressed
/// again the reader's.
#[test]
fn persistence_views_are_as_they_were_left() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let path = swd(dir.path());
    let sidecar = dir.path().join("swd.annotations.toml");
    let table = |id: &str, at: &str| {
        format!(
            "\n[[persistence]]\nid = \"{id}\"\nanchor = \"{at}\"\naround = \"-1us..2us\"\n\
             traces = [{{ channel = \"SWDIO\" }}]\n"
        )
    };
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{SWD}\"\n{}{}",
        table("own", "SWCLK:rise"),
        table("gone", "SWDIO:edge")
    );
    std::fs::write(&sidecar, &hand).unwrap();
    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    let filed = capture(&mut app).lays().filed().to_vec();
    assert_eq!(filed.len(), 2);
    let falls = ("SWCLK", Edge::Fall);
    lay((&mut app, &ctx), falls, Some(1_000..9_000), true);
    capture(&mut app).lays().show(Some("gone"));
    capture(&mut app).lays().take_away();
    let mine = capture(&mut app).lays().written();
    let ids = |tables: &[Table]| tables.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&mine), ["own", "SWCLK-falls"]);
    assert!(!asks(&mut app, &ctx));
    drop(app);

    let mut app = opened(&ctx, dir.path(), &path, OpenAt::default());
    assert_eq!(capture(&mut app).lays().written(), mine);
    assert!(capture(&mut app).lays().unsaved());
    assert_eq!(std::fs::read_to_string(&sidecar).unwrap(), hand);
    let reset = "Reset the view to how it was saved";
    assert_eq!(from_sheet(&mut app, &ctx, reset), None);
    assert_eq!(capture(&mut app).lays().written(), filed);
    let back = "Go back to how I had the view";
    assert_eq!(from_sheet(&mut app, &ctx, back), None);
    assert_eq!(capture(&mut app).lays().written(), mine);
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
    app.shared.recent.add("/a/b.tickwave");
    ctx.global_style_mut(|s| {
        s.interaction.tooltip_delay = 0.0;
        s.interaction.show_tooltips_only_when_still = false;
    });
    capture(&mut app).set_window(2_000..5_000);
    app.tab.keep_left(&mut app.shared);
    assert!(file(dir.path()).contains("2000"));

    app.tabs_do(&ctx, crate::tabs::Do::New);
    let nodes = after(&mut app, &ctx, WIDE, vec![]);
    let clear = find(&nodes, "Clear the list").rect.center();
    // egui shows no hover text within 0.1 s of a press.
    let mut over = vec![vec![]; 10];
    over.push(vec![egui::Event::PointerMoved(clear)]);
    let nodes = after(&mut app, &ctx, WIDE, over);
    let says = "Also forgets where you left off in each recording";
    assert!(nodes.iter().any(|n| n.value == says), "its hover text");
    after(&mut app, &ctx, WIDE, clicked(clear));
    assert!(!file(dir.path()).contains("2000"), "{}", file(dir.path()));
    app.tabs_do(&ctx, crate::tabs::Do::Show(0));
    capture(&mut app).set_window(6_000..7_000);
    drop(app);
    assert!(!file(dir.path()).contains("6000"), "{}", file(dir.path()));

    let mut again = opened(&ctx, dir.path(), &one, OpenAt::default());
    assert_eq!(view(&mut again).1, Some(1_000..9_000));
    capture(&mut again).set_window(6_000..7_000);
    drop(again);
    assert!(file(dir.path()).contains("6000"));
}
