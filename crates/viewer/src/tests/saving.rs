//! Save on a shaped capture: the recording the first conversion wrote where nothing changed, else
//! the capture converted again with the list's settings and the view's moves and trims, put in
//! place whole; Cancel while it runs; Shape again after; what the list can't save, said beside the
//! capture's name; and the ask before a changed capture is lost. Every row of
//! testdata/import/converted.json goes through the list and Save, and the recording saved has the facts
//! the CLI's has. The tests write where `testing::set_save_to` says, so no file dialog opens.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use escapement_tickwave_egui::view::format::annotations::persistence::Edge;
use escapement_tickwave_import::capture::Capture as Captured;
use escapement_tickwave_import::convert::{Pass, Progress, Settings, Step};
use escapement_tickwave_import::derive::Derive;
use serde_json::Value;

use super::carrying::lay;
use super::converting::{data, settled};
use super::*;
use crate::capture_words::{stored, ticks_of};
use crate::source::Source;
use crate::testing::Gate;

/// A capture's conversion nobody watches.
struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

/// `capture` dropped on the window and converted, Save writing to `to`.
pub(super) fn shaped(capture: &Path, to: &Path) -> (Context, App) {
    let ctx = desktop_context();
    let mut app = app(None);
    crate::testing::set_save_to(&ctx, to.to_owned());
    dropping(&mut app, &ctx, &[capture.to_owned()]);
    settled(&mut app, &ctx, "the conversion");
    assert!(
        app.tab
            .capture
            .as_ref()
            .is_some_and(|c| c.stage.shaping().is_some())
    );
    (ctx, app)
}

pub(super) fn shaping(app: &mut App) -> &mut crate::capture_list::Shaping {
    app.tab
        .capture
        .as_mut()
        .unwrap()
        .stage
        .shaping_mut()
        .unwrap()
}

/// Frames until the Save under way has landed: the recording it wrote shown, with the capture
/// kept for Shape again.
pub(super) fn saved(app: &mut App, ctx: &Context) {
    run_until(app, ctx, SIZE, "the save", |app| {
        problem(app).is_some()
            || app
                .tab
                .capture
                .as_ref()
                .is_some_and(|c| c.stage.saved().is_some())
    });
    assert_eq!(problem(app), None);
    settled(app, ctx, "the saved recording");
}

/// What the shaped capture's list last couldn't do.
pub(super) fn problem(app: &App) -> Option<String> {
    app.tab.capture.as_ref()?.stage.shaping()?.problem.clone()
}

/// The names in `dir`, in order.
pub(super) fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = (std::fs::read_dir(dir).unwrap())
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// Whether `said` is said beside the capture's name.
fn says(app: &mut App, ctx: &Context, said: &str) -> bool {
    quiet(app, ctx);
    quiet(app, ctx).iter().any(|(l, _)| l == said)
}

/// Save, beside the capture's name.
pub(super) fn save(app: &mut App, ctx: &Context) -> crate::testing::Node {
    let out = frame(app, ctx, vec![], false, None);
    let nodes = crate::testing::nodes_of(&out);
    out.drop_without_applying_deltas();
    (nodes.into_iter().find(|n| n.label == "Save")).expect("Save")
}

/// With the list and the view as the first conversion left them, Save writes the recording that
/// conversion wrote, byte for byte and with no pass run, where the reader chose, and shows it,
/// with what that came to beside its name. Shape again shows the capture as it was, Save back in its
/// place, and the next Save offers where the last wrote. A capture only converted and looked at asks
/// nothing on leaving.
#[test]
fn save_with_nothing_changed_writes_the_first_conversion() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("kept.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    let capture = app.tab.capture.as_ref().unwrap();
    assert!(!capture.unsaved(), "nothing to lose");
    assert_eq!(
        capture.save_destination(),
        data().join("saleae/swd50-cut.tickwave"),
        "beside the export's folder"
    );
    let first = match &capture.source {
        Source::Converted(c) => std::fs::read(c.spool.path()).unwrap(),
        _ => panic!("not a converted capture"),
    };
    // The size it came to is that of all its channels.
    let said = |app: &mut App| {
        let nodes = quiet(app, &ctx).into_iter();
        let said: Vec<String> = nodes
            .map(|(l, _)| l)
            .filter(|l| l.contains(", converted in "))
            .collect();
        said.concat()
    };
    assert!(!said(&mut app).contains("with every channel"));
    press(&mut app, &ctx, "Take digital_4_0");
    assert!(said(&mut app).contains(" s, with every channel"));
    press(&mut app, &ctx, "Take digital_4_0");
    assert!(!said(&mut app).contains("with every channel"));

    let before = save(&mut app, &ctx);
    assert_eq!(before.says, "Save swd50-cut.tickwave");
    // A conversion would write the same bytes: a pass run would stop here.
    let gate = Gate::shut();
    crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    assert_eq!(gate.reached.load(std::sync::atomic::Ordering::Relaxed), 0);
    gate.open();
    assert_eq!(
        std::fs::read(&to).unwrap(),
        first,
        "the first conversion's bytes"
    );
    assert_eq!(names(dir.path()), ["kept.tickwave"]);
    let shown = app.tab.capture.as_ref().unwrap();
    assert!(shown.stage.shaping().is_none());
    assert_eq!(shown.source.file(), Some(to.as_path()));
    quiet(&mut app, &ctx);
    let after = quiet(&mut app, &ctx);
    assert!(after.iter().any(|(l, _)| l.contains(", converted in ")));
    assert!(!after.iter().any(|(l, _)| l == "Save"), "{after:?}");

    in_sheet(&mut app, &ctx, "Shape again");
    let again = save(&mut app, &ctx);
    assert_eq!(again.rect, before.rect);
    assert_eq!(again.says, "Save kept.tickwave", "as it was called");
    let capture = app.tab.capture.as_ref().unwrap();
    assert!(capture.stage.shaping().is_some() && capture.stage.saved().is_none());
    assert_eq!(capture.save_destination(), to, "where the last Save wrote");
}

/// The name typed is the one Save offers, without what a file's can't have, beside the capture;
/// emptied, it is the capture's own. Enter in its field saves.
#[test]
fn the_name_typed_is_what_save_calls_it() {
    use super::shaping::typing;
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("kept.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    let field = "Save it as";
    for (typed, is) in [("bench/1.tickwave", "bench_1"), ("", "swd50-cut")] {
        typing(&mut app, &ctx, field, typed);
        assert_eq!(save(&mut app, &ctx).says, format!("Save {is}.tickwave"));
        let offered = data().join(format!("saleae/{is}.tickwave"));
        let capture = app.tab.capture.as_ref().unwrap();
        assert_eq!(capture.save_destination(), offered);
    }
    typing(&mut app, &ctx, field, "kept");
    let enter = vec![super::shaping::key(egui::Key::Enter)];
    frame(&mut app, &ctx, enter, false, None).drop_without_applying_deltas();
    saved(&mut app, &ctx);
    assert_eq!(names(dir.path()), ["kept.tickwave"]);
}

/// A change in the list or the view converts the capture again for Save, with the names, the
/// channels taken, a unit, the title and a move as the list and the view give them: the
/// recording saved is the one import converts with those settings.
#[test]
fn save_after_a_change_converts_with_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("shaped.tickwave");
    let export = data().join("saleae/swd50-cut");
    let (ctx, mut app) = shaped(&export, &to);
    let channels = [("analog_1", "I"), ("analog_0", "VTREF")].map(|(c, n)| (c.into(), n.into()));
    let list = shaping(&mut app);
    list.take_as(&channels);
    list.unit_as("I", "mA");
    list.fields_as("", " Bench ", "probe = verge", 19, 1024);
    let (moved, _) = list.channel_named("VTREF").unwrap();
    list.shape.set_offset(moved, -40);
    assert!(
        app.tab.capture.as_ref().unwrap().unsaved(),
        "a change to lose"
    );
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);

    let mut files: Vec<PathBuf> = (std::fs::read_dir(&export).unwrap())
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let inputs = (files.iter())
        .map(|f| {
            (
                f.clone(),
                escapement_tickwave_import::input::map(f).unwrap(),
            )
        })
        .collect();
    let settings = Settings {
        title: Some("Bench".into()),
        meta: [("probe".into(), "verge".into())].into(),
        units: vec![("I".into(), "mA".into())],
        offsets: vec![("VTREF".into(), "-40 ns".into())],
        ..Settings::default()
    };
    let mut out = std::io::Cursor::new(Vec::new());
    let expected = (Captured::Saleae(inputs))
        .convert(&channels, None, &settings, &Quiet, &mut out)
        .unwrap();
    let id = (app.tab.capture.as_ref().unwrap().viewer()).recording(|r| r.content_id());
    assert_eq!(id, Some(expected.header.content_id));
    assert_eq!(
        std::fs::read(&to).unwrap(),
        out.into_inner(),
        "byte for byte"
    );
}

/// While Save converts, each pass is said beside the capture's name, as a live region, with Cancel,
/// and Save stays where it is, off. Cancel leaves the shaped capture as it was and nothing in the
/// destination's folder; the next Save writes it.
#[test]
fn a_save_cancelled_leaves_the_capture_and_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("cancelled.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    shaping(&mut app).fields_as("", "a title", "", 19, 1024);
    let gate = Gate::shut();
    crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
    let before = save(&mut app, &ctx);
    press(&mut app, &ctx, "Save");
    let t = std::time::Instant::now();
    while gate.reached.load(std::sync::atomic::Ordering::Relaxed) == 0 {
        assert!(
            t.elapsed() < std::time::Duration::from_secs(20),
            "the first pass"
        );
        quiet(&mut app, &ctx);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let said = "Checking the export's edges";
    comes(&mut app, &ctx, said);
    let off = |out: &egui::FullOutput, label: &str| {
        (crate::testing::nodes_of(out).into_iter())
            .find(|n| n.label.starts_with(label))
            .map(|n| n.off)
    };
    let fields = ["Take analog_1", "Name for analog_1"];
    let out = frame(&mut app, &ctx, vec![], false, None);
    // The list converts as it said when Save was pressed: its fields are off meanwhile.
    let during_off = fields.map(|l| off(&out, l));
    let during = crate::testing::labelled(&out);
    let live = (out
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter())
    .any(|(_, n)| n.value() == Some(said) && n.live() == Some(egui::accesskit::Live::Polite));
    out.drop_without_applying_deltas();
    assert_eq!(during_off, [Some(true); 2], "off while Save runs");
    assert!(live, "the pass, read out: {during:?}");
    let held = save(&mut app, &ctx);
    assert_eq!((held.rect, held.off), (before.rect, true));
    assert_eq!(held.says, "It's being saved");

    press(&mut app, &ctx, "Cancel");
    gate.open();
    let capture = app.tab.capture.as_ref().unwrap();
    assert!(
        capture.stage.shaping().is_some() && capture.stage.saved().is_none(),
        "the capture stays"
    );
    let t = std::time::Instant::now();
    while !names(dir.path()).is_empty() {
        assert!(
            t.elapsed() < std::time::Duration::from_secs(20),
            "left: {:?}",
            names(dir.path())
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let after = save(&mut app, &ctx);
    assert_eq!((after.rect, after.off), (before.rect, false));
    assert_eq!(after.says, before.says);
    let out = frame(&mut app, &ctx, vec![], false, None);
    let on = fields.map(|l| off(&out, l));
    out.drop_without_applying_deltas();
    assert_eq!(on, [Some(false); 2], "on again");

    crate::testing::hold_passes(&ctx, None);
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    assert_eq!(names(dir.path()), ["cancelled.tickwave"]);
}

/// What the list can't save is said beside its name in the Open page's words, and Save writes
/// nothing: no channel taken, two channels under one name, a field left empty giving its channel's
/// own, a metadata line that isn't one, and a version 0 export's rate that isn't one, which the
/// conversion refuses.
#[test]
fn save_says_what_the_list_cant_save() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("refused.tickwave");
    let export = dir.path().join("identify-swd");
    super::converting::v0_copy(&data().join("saleae/identify-swd"), &export);
    let (ctx, mut app) = shaped(&export, &to);
    let named = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(c, n)| (c.to_string(), n.to_string()))
            .collect()
    };
    let cases = [
        (Vec::new(), "", "Take at least one channel."),
        (
            named(&[("digital_3_0", "digital_3_1"), ("digital_3_1", " ")]),
            "",
            "Two channels are named digital_3_1: each needs its own name.",
        ),
        (
            named(&[("digital_3_0", "SWD"), ("digital_3_1", "SWD")]),
            "",
            "Two channels are named SWD: each needs its own name.",
        ),
        (
            named(&[("digital_3_0", "SWCLK")]),
            "firmware",
            "Each metadata line is key = value; this one isn't: firmware",
        ),
        (
            named(&[("digital_3_0", "SWCLK")]),
            "",
            "The conversion failed: expected a rate in hertz, such as 50000000, 50M or 12.5M; got \"50x\"",
        ),
    ];
    for (taken, meta, said) in cases {
        let list = shaping(&mut app);
        list.take_as(&taken);
        let rate = if said.contains("rate") { "50x" } else { "" };
        list.fields_as(rate, "", meta, 19, 1024);
        press(&mut app, &ctx, "Save");
        run_until(&mut app, &ctx, SIZE, said, |app| problem(app).is_some());
        assert!(says(&mut app, &ctx, said), "{said}: {:?}", problem(&app));
        assert_eq!(names(dir.path()), ["identify-swd"], "{said}");
        assert!(
            app.tab
                .capture
                .as_ref()
                .is_some_and(|c| c.stage.shaping().is_some())
        );
    }
}

/// Leaving a capture that isn't saved as it stands asks first, in words that say what goes:
/// on the window's close and on the tab's, for the list's settings and for notes or a persistence
/// view on it. Once saved it asks nothing, and notes on the saved recording ask in the annotations'
/// words.
#[test]
fn leaving_a_changed_capture_asks_first() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("left.tickwave");
    let (ctx, mut noted) = shaped(&data().join("saleae/swd50-cut"), &to);
    add_a_note(&mut noted, &ctx);
    frame(&mut noted, &ctx, vec![], true, None).drop_without_applying_deltas();
    let said = quiet(&mut noted, &ctx);
    assert!(
        said.iter()
            .any(|(l, _)| l == LOSE_CAPTURE_ON_CLOSE.english()),
        "{said:?}"
    );
    drop(noted);

    let (ctx, mut laid) = shaped(&data().join("saleae/swd50-cut"), &to);
    for (changed, asks) in [(false, false), (true, true)] {
        lay(
            (&mut laid, &ctx),
            ("digital_4_0", Edge::Rise),
            None,
            changed,
        );
        frame(&mut laid, &ctx, vec![], true, None).drop_without_applying_deltas();
        let said = quiet(&mut laid, &ctx);
        let asked = said
            .iter()
            .any(|(l, _)| l == LOSE_CAPTURE_ON_CLOSE.english());
        assert_eq!(asked, asks, "{said:?}");
    }
    drop(laid);

    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    shaping(&mut app).fields_as("", "a title", "", 19, 1024);
    let out = frame(&mut app, &ctx, vec![], true, None);
    out.drop_without_applying_deltas();
    let said = quiet(&mut app, &ctx);
    assert!(
        said.iter()
            .any(|(l, _)| l == LOSE_CAPTURE_ON_CLOSE.english()),
        "{said:?}"
    );
    press(&mut app, &ctx, "Keep editing");
    app.tabs_do(&ctx, Do::Shut(0));
    let said = quiet(&mut app, &ctx);
    let words = "swd50-cut isn't saved: its channels' settings, moves, trims, notes, decoders and \
                 persistence views go with it. Close it and lose them?";
    assert!(said.iter().any(|(l, _)| l == words), "{said:?}");
    press(&mut app, &ctx, "Keep editing");
    // As a recording chosen from a set's list, which opens in its place, asks.
    let items = [Item::path(crate::testing::fixture("energy.tickwave"))];
    app.tab.set = Some(Set::of(&[(0, None)], &[], &items));
    press_listed(&mut app, &ctx, "energy.tickwave, 30.0\u{a0}ms, 6 channels");
    let said = quiet(&mut app, &ctx);
    assert!(
        said.iter()
            .any(|(l, _)| l == LOSE_CAPTURE_ON_OPEN.english()),
        "{said:?}"
    );
    app.tab.set = None;
    press(&mut app, &ctx, "Keep editing");
    assert!(
        app.tab
            .capture
            .as_ref()
            .is_some_and(|c| c.stage.shaping().is_some())
    );

    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    assert!(!app.tab.capture.as_ref().unwrap().unsaved(), "saved");
    let out = frame(&mut app, &ctx, vec![], true, None);
    assert!(commands(out).contains(&egui::ViewportCommand::Close) || app.tab.leaving.is_none());
    assert!(app.tab.leaving.is_none(), "nothing to lose");
    add_a_note(&mut app, &ctx);
    frame(&mut app, &ctx, vec![], true, None).drop_without_applying_deltas();
    let said = quiet(&mut app, &ctx);
    assert!(
        said.iter().any(|(l, _)| l == LOSE_ON_CLOSE.english()),
        "{said:?}"
    );
}

/// A capture with a decoder on it and nothing else changed asks before it goes, in words that
/// name its decoders.
#[test]
fn leaving_a_capture_with_a_decoder_names_decoders() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("decoded.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/identify-swd"), &to);
    super::left::add_decoder(&mut app, &ctx, "Clock");
    // The ask's words, as drawn.
    let asked = |app: &mut App| {
        let said = quiet(app, &ctx);
        let words = said
            .iter()
            .find(|(l, _)| l.starts_with("The capture isn't saved"));
        words.map(|(l, _)| l.clone())
    };
    frame(&mut app, &ctx, vec![], true, None).drop_without_applying_deltas();
    let words = asked(&mut app);
    assert!(
        words.as_ref().is_some_and(|w| w.contains("decoders")),
        "{words:?}"
    );
    press(&mut app, &ctx, "Keep editing");
}

/// Every row of testdata/import/converted.json through the list and Save: the list set as the
/// row's settings say gives those settings, a move and a trim at the ticks the row's times
/// read as, and the recording Save writes has the facts the row has, which are the CLI's.
#[test]
fn every_conversion_the_cli_makes_saves_alike() {
    let table: Value = serde_json::from_str(
        &std::fs::read_to_string(data().join("import/converted.json")).unwrap(),
    )
    .unwrap();
    let cases = table["cases"].as_array().unwrap();
    assert!(cases.len() >= 25, "{} rows", cases.len());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let fixture = data().join(case["source"].as_str().unwrap());
        let source = match case["v0"] == true {
            true => {
                let copy = dir.path().join(filename(&fixture));
                super::converting::v0_copy(&fixture, &copy);
                copy
            }
            false => fixture,
        };
        let to = dir.path().join("saved.tickwave");
        let (ctx, mut app) = shaped(&source, &to);
        let a = &case["settings"];
        let pairs = |v: &Value| -> Vec<(String, String)> {
            (v.as_array().into_iter().flatten())
                .map(|p| (p[0].as_str().unwrap().into(), p[1].as_str().unwrap().into()))
                .collect()
        };
        let text = |k: &str| a[k].as_str().unwrap_or("").to_owned();
        let channels = pairs(&a["channels"]);
        // Channels worked out from others are added first, from the rows by the capture's names.
        let derived: Vec<Derive> = (a["derived"].as_array().into_iter().flatten())
            .map(|d| serde_json::from_value(d.clone()).unwrap())
            .collect();
        if !derived.is_empty() {
            let of = |to: &str| {
                let row = channels.iter().find(|(_, name)| name == to);
                row.map_or(to.to_owned(), |(source, _)| source.clone())
            };
            let rows = derived.iter().map(|d| d.renamed(&d.name, of));
            let adding = crate::convert::Adding {
                units: Vec::new(),
                derived: rows.collect(),
            };
            app.tab.add_channel(&mut app.shared, &ctx, adding);
            run_until(&mut app, &ctx, SIZE, "the channels", |app| {
                app.tab.opening.is_none()
            });
            settled(&mut app, &ctx, "the capture with the channels");
            let capture = app.tab.capture.as_ref().unwrap();
            assert!(capture.capture_changed(), "{name}: a change to lose");
        }
        let list = shaping(&mut app);
        if !channels.is_empty() {
            let added = derived.iter().map(|d| (d.name.clone(), d.name.clone()));
            list.take_as(&(channels.iter().cloned().chain(added)).collect::<Vec<_>>());
        }
        for (n, u) in pairs(&a["units"]) {
            list.unit_as(&n, &u);
        }
        let meta: Vec<String> = pairs(&a["meta"])
            .into_iter()
            .map(|(k, v)| format!("{k} = {v}"))
            .collect();
        let level = a["level"].as_i64().map_or(19, |l| l as i32);
        let block = a["blockKib"].as_u64().map_or(1024, |b| b as u32);
        list.fields_as(
            &text("rate"),
            &text("title"),
            &meta.join("\n"),
            level,
            block,
        );
        let tb = (app.tab.capture.as_ref().unwrap().viewer()).recording(|r| r.timebase());
        let ticks = |t: &Value| t.as_str().map(|t| ticks_of(t, tb).unwrap().unwrap());
        let list = shaping(&mut app);
        for (n, by) in pairs(&a["offsets"]) {
            let (c, _) = list.channel_named(&n).unwrap();
            list.shape
                .set_offset(c, ticks_of(&by, tb).unwrap().unwrap());
        }
        for keep in a["keeps"].as_array().into_iter().flatten() {
            let (c, span) = list.channel_named(keep[0].as_str().unwrap()).unwrap();
            let from = ticks(&keep[1]).unwrap_or(span.start);
            let to = ticks(&keep[2]).unwrap_or(span.end);
            list.shape.set_keep(c, Some(from..to));
        }

        // The list gives the row's settings, its times read at the ticks the row's do.
        let chosen = list.chosen().unwrap();
        let described = channels.is_empty();
        if !described {
            assert_eq!(chosen.channels, channels, "{name}");
        }
        assert_eq!(chosen.derived, derived, "{name}");
        assert_eq!(chosen.units, pairs(&a["units"]), "{name}");
        assert_eq!(chosen.meta, pairs(&a["meta"]), "{name}");
        assert_eq!(
            chosen.title,
            a["title"].as_str().map(str::to_owned),
            "{name}"
        );
        assert_eq!(
            chosen.rate,
            a["rate"].as_str().map(|r| r.trim().to_owned()),
            "{name}"
        );
        assert_eq!((chosen.level, chosen.block_kib), (level, block), "{name}");
        let at = |t: &str| ticks_of(t, tb).unwrap().unwrap();
        let offsets: Vec<(String, i64)> = (chosen.offsets.iter())
            .map(|(n, t)| (n.clone(), at(t)))
            .collect();
        let mut want: Vec<(String, i64)> = (pairs(&a["offsets"]).into_iter())
            .map(|(n, t)| (n, at(&t)))
            .collect();
        want.sort();
        assert_eq!(offsets, want, "{name}");
        for keep in a["keeps"].as_array().into_iter().flatten() {
            let n = keep[0].as_str().unwrap();
            let (_, span) = list.channel_named(n).unwrap();
            let (_, from, to) = chosen.keeps.iter().find(|k| k.0 == n).unwrap();
            let [from, to] = [from, to].map(|t| at(t.as_deref().unwrap()));
            assert_eq!(
                from,
                ticks(&keep[1]).unwrap_or(span.start),
                "{name}: {n}'s start"
            );
            assert_eq!(to, ticks(&keep[2]).unwrap_or(span.end), "{name}: {n}'s end");
        }

        press(&mut app, &ctx, "Save");
        saved(&mut app, &ctx);
        let expect = &case["expect"];
        let capture = app.tab.capture.as_ref().unwrap();
        let (id, files, title, meta, converter, rate) = capture.viewer().recording(|r| {
            let s = &r.sources()[0];
            (
                r.content_id().map(|id| id.to_string()),
                s.files.clone(),
                r.title().map(str::to_owned),
                r.meta().clone(),
                s.converter.clone().unwrap_or_default(),
                s.rate.map(|r| serde_json::to_value(r).unwrap()),
            )
        });
        assert_eq!(
            id.as_deref(),
            expect["contentId"].as_str(),
            "{name}: the CLI's content"
        );
        let want: Vec<String> = serde_json::from_value(expect["files"].clone()).unwrap();
        assert_eq!(files, want, "{name}");
        assert_eq!(title.as_deref(), expect["title"].as_str(), "{name}");
        let want: std::collections::BTreeMap<String, String> =
            serde_json::from_value(expect["meta"].clone()).unwrap();
        assert_eq!(meta, want, "{name}");
        let settings = expect["converter"].as_str().unwrap();
        assert!(
            converter.ends_with(&format!(" ({settings})")),
            "{name}: {converter}"
        );
        assert_eq!(
            rate.as_ref().and_then(Value::as_str),
            expect["rate"].as_str(),
            "{name}"
        );
        let codes: Vec<(String, Option<u8>)> = (expect["codes"].as_array().unwrap().iter())
            .map(|c| {
                (
                    c[0].as_str().unwrap().into(),
                    c[1].as_u64().map(|b| b as u8),
                )
            })
            .collect();
        let saved = capture.stage.saved().unwrap();
        assert_eq!(saved.written.stored, stored(&codes), "{name}: the codes");
    }
}

/// The window closed while Save converts: the Save is cancelled, and what it wrote is gone by the
/// time the app is.
#[test]
fn a_save_under_way_goes_with_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("closed.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    shaping(&mut app).fields_as("", "a title", "", 19, 1024);
    let gate = Gate::shut();
    crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
    press(&mut app, &ctx, "Save");
    run_until(&mut app, &ctx, SIZE, "the first pass", |_| {
        gate.reached.load(std::sync::atomic::Ordering::Relaxed) > 0
    });
    assert_eq!(names(dir.path()).len(), 1, "written meanwhile");
    assert!(!to.exists(), "under a name of its own");
    // The pass is held well past the app's own drop, so that file has gone only where the drop
    // waited for the worker.
    let opener = {
        let gate = Arc::clone(&gate);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(1));
            gate.open();
        })
    };
    drop(app);
    assert!(names(dir.path()).is_empty(), "{:?}", names(dir.path()));
    opener.join().unwrap();
}

/// Save over the capture it converts is refused in words, and the capture stays.
#[test]
fn a_save_over_its_capture_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("demo-mixed.sr");
    std::fs::copy(data().join("import/demo-mixed.sr"), &capture).unwrap();
    let held = std::fs::read(&capture).unwrap();
    let (ctx, mut app) = shaped(&capture, &capture);
    press(&mut app, &ctx, "Save");
    run_until(&mut app, &ctx, SIZE, "the refusal", |app| {
        problem(app).is_some()
    });
    let said = "Choose another file to save to: demo-mixed.sr stays as it is.";
    assert_eq!(problem(&app).as_deref(), Some(said));
    assert!(std::fs::read(&capture).unwrap() == held);
    assert_eq!(names(dir.path()), ["demo-mixed.sr"]);
}

/// A Save cancelled once its recording is written, as a copy is, puts nothing at the
/// destination and leaves nothing beside it.
#[test]
fn a_save_cancelled_at_its_end_places_nothing() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let source = data().join("import/demo-mixed.sr");
    let input = escapement_tickwave_import::input::map(&source).unwrap();
    let captured = Captured::Sigrok {
        name: "demo-mixed.sr".into(),
        input,
    };
    let chosen = crate::save::Chosen::plain(&captured.describe().unwrap());
    let to = dir.path().join("cancelled.tickwave");
    let plan = crate::save::Plan::Capture(crate::save::CapturePlan {
        origin: Arc::new(crate::convert::Origin {
            captured,
            files: Vec::new(),
        }),
        chosen,
        first: Some((std::fs::File::open(&source).unwrap(), 0.0, String::new())),
        carry: crate::save::Carry::default(),
        destination: to.clone(),
    });
    let progress = crate::convert::Progress::new(&ctx);
    let cancelled = std::sync::atomic::AtomicBool::new(true);
    let saved = plan.write(&progress, &cancelled);
    assert_eq!(saved.err().as_deref(), Some("the conversion was stopped"));
    assert!(names(dir.path()).is_empty(), "{:?}", names(dir.path()));
}

/// The first Save offers `<stem>.tickwave` beside the capture: a Saleae export's folder's parent,
/// a sigrok or VCD file's folder, and a zip's folder, never inside the zip.
#[test]
fn save_offers_beside_the_capture() {
    let dir = tempfile::tempdir().unwrap();
    let zips = crate::testing::fixture("zip");
    for (capture, offered) in [
        (
            data().join("saleae/swd50-cut"),
            data().join("saleae/swd50-cut.tickwave"),
        ),
        (
            data().join("import/demo-mixed.sr"),
            data().join("import/demo-mixed.tickwave"),
        ),
        (
            data().join("import/demo-logic.vcd"),
            data().join("import/demo-logic.tickwave"),
        ),
        (zips.join("saleae.zip"), zips.join("saleae.tickwave")),
        (zips.join("sigrok.zip"), zips.join("demo-mixed.tickwave")),
    ] {
        let (_, app) = shaped(&capture, &dir.path().join("unused.tickwave"));
        let capture = app.tab.capture.as_ref().unwrap();
        assert_eq!(capture.save_destination(), offered);
    }
}

/// A capture whose tick isn't a round time saves a move of one tick: at 31.5 kHz a tick is
/// 31.746 µs, which the Time field writes as 30 µs, 0.945 of one, and the converter holds a move
/// to within 0.01 of a tick. Save writes 32 µs, and the recording it writes holds the channel
/// moved by that one tick.
#[test]
fn a_move_off_a_round_time_saves() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("moved.tickwave");
    let (ctx, mut app) = shaped(&data().join("import/demo-mixed.sr"), &to);
    let list = shaping(&mut app);
    let (c, _) = list.channel_named("D0").unwrap();
    list.shape.set_offset(c, 1);
    let chosen = list.chosen().unwrap();
    assert_eq!(chosen.offsets, [("D0".to_owned(), "32 µs".to_owned())]);
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let capture = app.tab.capture.as_ref().unwrap();
    let moved = capture.viewer().recording(|r| {
        let c = r.channel("D0").unwrap();
        r.shaping(c)
            .and_then(|s| s.offset.as_ref())
            .map(|o| o.ticks)
    });
    assert_eq!(moved, Some(1));
}
