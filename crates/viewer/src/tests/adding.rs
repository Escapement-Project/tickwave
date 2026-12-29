//! Add: a recording or a capture added to the one shown merges with it, as the Open page's Add
//! does. The preview is `tickwave merge`'s recording with every channel of each (merged.json),
//! with no annotations; each recording is named in the merge as the page names it; a capture
//! converts whole first; Cancel leaves what was shown and no spool; what can't be added says why,
//! leaving what was shown. Add stands in what `+ Row` lists, off where nothing can take another,
//! and what edits notes is off on a merge being made, saying why.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::model::{
    ChannelData, Digital, Ratio, Recording, Shaping, Source as Made, SourceFormat,
};
use serde_json::Value;

use super::converting::{data, settled};
use super::shaping::node;
use super::*;
use crate::capture::{BY_ADDRESS, SAVING};
use crate::testing::Gate;

/// The app showing the recording at `path`, settled.
pub(super) fn showing(ctx: &Context, path: &Path) -> App {
    let mut app = app(Some(Capture::open(ctx, path.to_owned(), None).unwrap()));
    settled(&mut app, ctx, "the recording shown");
    app
}

/// What the app shows merges, each recording's name in the merge and stem; empty where it shows
/// no merge.
pub(super) fn merged(app: &App) -> Vec<(String, String)> {
    let merging = app.tab.capture.as_ref().and_then(|c| c.stage.merging());
    (merging.iter().flat_map(|m| &m.inputs))
        .map(|i| (i.name.clone(), i.stem.clone()))
        .collect()
}

pub(super) fn named(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    (pairs.iter())
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

/// The channels of the recording shown, by name, in its order.
fn channels(app: &App) -> Vec<String> {
    let capture = app.tab.capture.as_ref().unwrap();
    (capture.viewer()).recording(|r| r.channels().iter().map(|c| c.name.clone()).collect())
}

/// The content id merged.json gives the merge of the case named `name`.
fn content_id(name: &str) -> String {
    let path = data().join("import/merged.json");
    let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let case = (table["cases"].as_array().unwrap().iter())
        .find(|c| c["name"] == name)
        .unwrap();
    case["expect"]["contentId"].as_str().unwrap().to_owned()
}

/// A recording added to the one shown merges with it: the preview is the CLI's merge of every
/// channel of both (merged.json), with none of their annotations, named for both; a third, of a
/// name the merge has, comes in as `name (2)`, its channels named apart by its stem. No note can be
/// written on the preview, and a drop opens what it drops, as before.
#[test]
fn a_recording_added_merges_with_the_one_shown() {
    let ctx = desktop_context();
    let dir = copies(&[
        ("identify-swd.tickwave", "identify-swd.tickwave"),
        ("energy.tickwave", "energy.tickwave"),
    ]);
    let mut app = showing(&ctx, &dir.path().join("identify-swd.tickwave"));
    app.tab.add(
        &mut app.shared,
        &ctx,
        vec![dir.path().join("energy.tickwave")],
        None,
    );
    settled(&mut app, &ctx, "the merge");
    assert_eq!(app.tab.error, None);
    assert_eq!(
        merged(&app),
        named(&[
            ("identify-swd.tickwave", "identify-swd"),
            ("energy.tickwave", "energy")
        ])
    );
    let capture = app.tab.capture.as_ref().unwrap();
    assert_eq!(capture.source.name(), "identify-swd+energy.tickwave");
    let id = capture
        .viewer()
        .recording(|r| r.content_id().unwrap().to_string());
    assert_eq!(id, content_id("every channel of both"));
    let bundled = (capture.viewer()).recording(|r| r.bundled_sidecar(1 << 20).unwrap());
    assert!(bundled.is_none(), "the preview carries no annotations");

    // The foot has no notes to open: there are none, and none can be written on it.
    open_list(&mut app, List::Notes);
    let said = quiet(&mut app, &ctx);
    assert!(
        !app.tab.capture.as_mut().unwrap().shelf_mut().shows(),
        "{said:?}"
    );
    assert!(
        !said
            .iter()
            .any(|(l, _)| l == "New…" || l.ends_with("notes")),
        "{said:?}"
    );
    // Nor does a right click offer a note.
    let capture = app.tab.capture.as_mut().unwrap();
    let all = capture.extent().unwrap();
    capture.place_cursors([all.start, all.end]);
    let nodes = quiet(&mut app, &ctx);
    let plot = nodes
        .iter()
        .find(|(l, _)| l.starts_with("Plot."))
        .unwrap()
        .1;
    for events in crate::testing::right_click(plot.center()) {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    let out = frame(&mut app, &ctx, vec![], false, None);
    let nodes = crate::testing::nodes_of(&out);
    out.drop_without_applying_deltas();
    let off = |label| nodes.iter().find(|n| n.label == label).unwrap().off;
    assert_eq!((off("Zoom to it"), off("Note this…")), (false, true));
    let escape = super::shaping::key(egui::Key::Escape);
    frame(&mut app, &ctx, vec![escape], false, None).drop_without_applying_deltas();

    app.tab.add(
        &mut app.shared,
        &ctx,
        vec![dir.path().join("identify-swd.tickwave")],
        None,
    );
    settled(&mut app, &ctx, "the third");
    assert_eq!(app.tab.error, None);
    assert_eq!(
        merged(&app),
        named(&[
            ("identify-swd.tickwave", "identify-swd"),
            ("energy.tickwave", "energy"),
            ("identify-swd.tickwave (2)", "identify-swd"),
        ])
    );
    let names = channels(&app);
    for name in ["SWCLK", "DIO0", "identify-swd/SWCLK", "identify-swd/SWDIO"] {
        assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
    }
    let capture = app.tab.capture.as_ref().unwrap();
    assert_eq!(
        capture.source.name(),
        "identify-swd+energy+identify-swd.tickwave"
    );

    dropping(&mut app, &ctx, &[dir.path().join("energy.tickwave")]);
    settled(&mut app, &ctx, "the drop");
    let capture = app.tab.capture.as_ref().unwrap();
    assert_eq!(capture.source.name(), "energy.tickwave");
    assert!(capture.stage.merging().is_none(), "a drop opens");
}

/// A capture shaped joins a merge as its capture's name, and a capture added converts whole
/// first and joins after the recordings added with it: their names, stems and channels.
#[test]
fn a_capture_added_converts_whole_first() {
    let ctx = desktop_context();
    let mut app = app(None);
    dropping(&mut app, &ctx, &[data().join("import/demo-logic.vcd")]);
    settled(&mut app, &ctx, "demo-logic.vcd");
    assert!(app.tab.capture.as_ref().unwrap().stage.shaping().is_some());
    let own = channels(&app);
    app.tab.add(
        &mut app.shared,
        &ctx,
        vec![
            data().join("import/marker.vcd"),
            crate::testing::fixture("middle-gap.tickwave"),
        ],
        None,
    );
    settled(&mut app, &ctx, "the merge");
    assert_eq!(app.tab.error, None);
    assert_eq!(
        merged(&app),
        named(&[
            ("demo-logic.vcd", "demo-logic"),
            ("middle-gap.tickwave", "middle-gap"),
            ("marker.vcd", "marker"),
        ])
    );
    let names = channels(&app);
    assert!(
        own.iter().all(|c| names.contains(c)),
        "{own:?} in {names:?}"
    );
    assert_eq!(
        app.tab.capture.as_ref().unwrap().source.name(),
        "demo-logic+middle-gap+marker.tickwave"
    );
}

/// What an added capture's reader left out is in the merge's list, by the capture's name.
#[test]
fn a_merge_lists_what_an_added_capture_left_out() {
    let ctx = desktop_context();
    ctx.enable_accesskit();
    let dir = tempfile::tempdir().unwrap();
    let table = dir.path().join("scope.csv");
    let rows = "Time [s],A,D\n0,1.5,0\n1,2.5,1\n5,1.5,1\n9,2.5,0\n";
    std::fs::write(&table, rows).unwrap();
    let mut app = showing(&ctx, &crate::testing::fixture("middle-gap.tickwave"));
    app.tab.add(&mut app.shared, &ctx, vec![table], None);
    settled(&mut app, &ctx, "the merge");
    assert_eq!(app.tab.error, None);
    let out = frame(&mut app, &ctx, vec![], false, None);
    let nodes = crate::testing::nodes_of(&out);
    out.drop_without_applying_deltas();
    let left = "Left out: A in scope.csv: its samples do not lie evenly in time, and an analog \
                channel's have to.";
    let labels: Vec<&str> = nodes.iter().map(|n| n.label.as_str()).collect();
    assert!(
        nodes.iter().any(|n| n.label == left || n.value == left),
        "{labels:?}"
    );
}

/// An added capture's notes are in the merge's list too, by the capture's name.
#[test]
fn a_merge_says_that_an_added_captures_files_start_apart() {
    let ctx = desktop_context();
    ctx.enable_accesskit();
    let mut app = showing(&ctx, &crate::testing::fixture("middle-gap.tickwave"));
    let export = data().join("saleae/two-starts");
    let files = ["digital_3_0.bin", "digital_4_0.bin"].map(|f| export.join(f));
    app.tab.add(&mut app.shared, &ctx, files.to_vec(), None);
    settled(&mut app, &ctx, "the merge");
    assert_eq!(app.tab.error, None);
    let out = frame(&mut app, &ctx, vec![], false, None);
    let nodes = crate::testing::nodes_of(&out);
    out.drop_without_applying_deltas();
    let said: Vec<&str> = nodes.iter().map(|n| n.value.as_str()).collect();
    let says = "In capture, the files start at different times: digital_4_0.bin \
                30.809 ms after digital_3_0.bin.";
    assert!(said.iter().any(|s| s.starts_with(says)), "{said:?}");
}

/// The recording at `path`, one digital channel `length` ticks long at `rate` ticks a second.
pub(super) fn ticking(path: &Path, rate: u64, length: i64) {
    let timebase = Ratio::integer(rate).unwrap();
    let recording = Recording {
        timebase,
        length,
        channels: vec![escapement_tickwave_format::model::Channel {
            name: "D".into(),
            source_name: "D".into(),
            source: 0,
            data: ChannelData::Digital(Digital {
                initial: false,
                end: length,
                count: 1,
                edges: Box::new([1].into_iter()),
                gaps: Vec::new(),
            }),
            shaping: Shaping::default(),
        }],
        derived: Vec::new(),
        sources: vec![Made::new(SourceFormat::Other("test".into()), timebase)],
    };
    std::fs::write(path, encode(recording, &Options::default()).unwrap()).unwrap();
}

/// What can't be added says why in the Open page's words, and leaves what was shown: nothing to
/// add, two captures, a capture its reader refuses or with nothing to take, a recording that
/// won't read, and recordings with no time axis to share, one at 1 GHz long enough that at 3 GHz
/// it runs past 2^53 ticks.
#[test]
fn what_cant_be_added_says_why() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    let broken = file("broken.sr", "not a sigrok session");
    let empty = file(
        "empty.vcd",
        "$timescale 1ns $end\n$scope module top $end\n$upscope $end\n$enddefinitions $end\n#0\n",
    );
    let uneven = file("uneven.csv", "Time [s],A\n0,1.5\n1,2.5\n5,1.5\n9,2.5\n");
    let unread = file("unread.tickwave", "not a recording");
    let notes = file("notes.txt", "");
    let sidecar = file("a.annotations.toml", "");
    let (long, short) = (
        dir.path().join("long.tickwave"),
        dir.path().join("short.tickwave"),
    );
    ticking(&long, 1_000_000_000, 4_000_000_000_000_000);
    ticking(&short, 3_000_000_000, 10);
    let fixture = crate::testing::fixture("identify-swd.tickwave");
    for (shown, add, says) in [
        (&fixture, vec![notes], files::NOTHING_TO_ADD.to_owned()),
        (&fixture, vec![sidecar], files::NOTHING_TO_ADD.to_owned()),
        (
            &fixture,
            vec![
                data().join("import/demo-logic.vcd"),
                data().join("import/demo-mixed.sr"),
            ],
            files::ONE_CAPTURE_TO_ADD.to_owned(),
        ),
        (
            &fixture,
            vec![broken],
            "broken.sr couldn't be read: ".into(),
        ),
        (
            &fixture,
            vec![empty],
            "empty.vcd has no channels tickwave can take.".into(),
        ),
        (
            &fixture,
            vec![uneven],
            "uneven.csv has no channels tickwave can take. Left out: A: its samples do not lie \
             evenly in time"
                .into(),
        ),
        (&fixture, vec![unread], "That can't be added: ".into()),
        (
            &long,
            vec![short],
            "These recordings can't be merged: the merged recording would run to tick \
             12000000000000000, past 2^53"
                .into(),
        ),
    ] {
        let mut app = showing(&ctx, shown);
        let before = app.tab.capture.as_ref().unwrap().source.name();
        app.tab.add(&mut app.shared, &ctx, add.clone(), None);
        settled(&mut app, &ctx, &says);
        let error = app.tab.error.clone().unwrap_or_default();
        assert!(error.starts_with(&says), "{add:?}: {error}");
        let capture = app.tab.capture.as_ref().unwrap();
        assert_eq!(capture.source.name(), before, "{add:?}");
        assert!(capture.stage.merging().is_none(), "{add:?}");
    }
}

/// An Add says each pass beside the recording's name, a capture's conversion's then the merge's, with
/// Cancel; Cancel puts it away, leaving what was shown, nothing said of it, and no spool once its
/// worker ends. Then an Add runs as the first would have.
#[test]
fn a_cancelled_add_leaves_what_was_shown() {
    let ctx = desktop_context();
    let spools = tempfile::tempdir().unwrap();
    let left = || {
        (std::fs::read_dir(spools.path()).unwrap())
            .filter(|e| {
                (e.as_ref().unwrap().file_name().to_string_lossy()).starts_with(spool::PREFIX)
            })
            .count()
    };
    for (add, said) in [
        (crate::testing::fixture("energy.tickwave"), "Merging"),
        (data().join("import/demo-logic.vcd"), "Encoding"),
    ] {
        let mut app = showing(&ctx, &crate::testing::fixture("identify-swd.tickwave"));
        app.shared.spools = spools.path().to_owned();
        let gate = Gate::shut();
        crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
        app.tab.add(&mut app.shared, &ctx, vec![add.clone()], None);
        run_until(&mut app, &ctx, SIZE, "the first pass", |_| {
            gate.reached.load(Ordering::Relaxed) > 0
        });
        comes(&mut app, &ctx, said);
        press(&mut app, &ctx, "Cancel");
        assert!(app.tab.opening.is_none(), "put away");
        let after = quiet(&mut app, &ctx);
        assert!(
            !after.iter().any(|(l, _)| l == said || l == "Cancel"),
            "{after:?}"
        );
        assert_eq!(app.tab.error, None);
        let capture = app.tab.capture.as_ref().unwrap();
        assert_eq!(capture.source.name(), "identify-swd.tickwave");
        assert!(capture.stage.merging().is_none());
        gate.open();
        let t = std::time::Instant::now();
        while left() > 0 {
            assert!(
                t.elapsed() < std::time::Duration::from_secs(20),
                "{add:?}'s spool stays"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        crate::testing::hold_passes(&ctx, None);
        app.tab.add(&mut app.shared, &ctx, vec![add.clone()], None);
        settled(&mut app, &ctx, "the Add again");
        assert_eq!(app.tab.error, None, "{add:?}");
        assert_eq!(merged(&app).len(), 2, "{add:?}");
    }
}

/// Add a recording to this one… is off on a recording read by its address, on for one from this
/// computer; off while Save converts a capture. With annotations not saved, it asks first in Open's
/// words, and Keep editing adds nothing.
#[test]
fn a_recording_is_added_to_one_of_this_computer_and_asks_where_it_loses_notes() {
    let ctx = desktop_context();
    let off = |app: &mut App| {
        press(app, &ctx, "+ Row");
        // Its first frame only measures it.
        quiet(app, &ctx);
        let out = frame(app, &ctx, vec![], false, None);
        let nodes = crate::testing::nodes_of(&out);
        out.drop_without_applying_deltas();
        press(app, &ctx, "+ Row");
        [
            "Add a recording to this one…",
            "Add a Logic 2 export to this one…",
        ]
        .map(|entry| node(&nodes, entry))
        .map(|n| n.off.then(|| n.says.clone()))
    };
    let why = |why: &str| Some(why.to_owned());
    let here = crate::testing::fixture("identify-swd.tickwave");
    assert_eq!(off(&mut showing(&ctx, &here)), [None, None], "a file");
    let server = site(vec![(
        "identify-swd.tickwave".into(),
        crate::testing::fixture_bytes("identify-swd.tickwave"),
    )]);
    let mut linked = app(None);
    linked.tab.open_address(
        &mut linked.shared,
        &ctx,
        server.url("/f/identify-swd.tickwave"),
        None,
        OpenAt::default(),
    );
    settled(&mut linked, &ctx, "the address");
    assert_eq!(
        off(&mut linked),
        [why(BY_ADDRESS), why(BY_ADDRESS)],
        "an address"
    );

    // Off while Save converts a capture shaped.
    let mut shaped = app(None);
    dropping(&mut shaped, &ctx, &[data().join("saleae/swd50-cut")]);
    settled(&mut shaped, &ctx, "swd50-cut");
    press(&mut shaped, &ctx, "Take analog_0");
    let to = tempfile::tempdir().unwrap();
    crate::testing::set_save_to(&ctx, to.path().join("saved.tickwave"));
    let gate = Gate::shut();
    crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
    press(&mut shaped, &ctx, "Save");
    run_until(&mut shaped, &ctx, SIZE, "the Save's first pass", |_| {
        gate.reached.load(Ordering::Relaxed) > 0
    });
    assert_eq!(
        off(&mut shaped),
        [why(SAVING), why(SAVING)],
        "while Save runs"
    );
    comes(&mut shaped, &ctx, "Cancel");
    press(&mut shaped, &ctx, "Cancel");
    gate.open();
    assert_eq!(off(&mut shaped), [None, None], "once Save is cancelled");

    let (_dir, ctx, mut app) = shown(true);
    press(&mut app, &ctx, "+ Row");
    press(&mut app, &ctx, "Add a recording to this one…");
    assert!(matches!(
        app.tab.leaving,
        Some(Leave::Open(Next::Add { folder: false }))
    ));
    let said = quiet(&mut app, &ctx);
    assert!(said.iter().any(|(l, _)| l == LOSE_ON_OPEN), "{said:?}");
    assert!(
        said.iter().any(|(l, _)| l == "Add without saving"),
        "{said:?}"
    );
    assert!(app.tab.dialog.is_none(), "no file dialog");
    press(&mut app, &ctx, "Keep editing");
    assert!(app.tab.leaving.is_none() && app.tab.dialog.is_none() && app.tab.opening.is_none());
}

/// A zip added is unzipped first and its files added as they would be: a recording it stores,
/// read in place, or deflates, read from its spool, joins; a capture in it converts and joins;
/// one holding nothing says so in the unzip's words, as the page's does for Add and Open alike,
/// leaving what was shown.
#[test]
fn a_zip_added_is_unzipped_first() {
    let ctx = desktop_context();
    let zips = crate::testing::fixtures().join("zip");
    let mut app = showing(&ctx, &crate::testing::fixture("energy.tickwave"));
    app.tab
        .add(&mut app.shared, &ctx, vec![zips.join("nothing.zip")], None);
    settled(&mut app, &ctx, "nothing.zip");
    let error = app.tab.error.clone().unwrap_or_default();
    assert!(
        error.starts_with("nothing.zip holds nothing to open or convert: "),
        "{error}"
    );
    assert!(app.tab.capture.as_ref().unwrap().stage.merging().is_none());
    app.tab
        .add(&mut app.shared, &ctx, vec![zips.join("capture.zip")], None);
    settled(&mut app, &ctx, "capture.zip");
    assert_eq!(app.tab.error, None);
    assert_eq!(
        merged(&app),
        named(&[
            ("energy.tickwave", "energy"),
            ("demo-logic.vcd", "demo-logic")
        ])
    );
    for zip in ["stored.zip", "deflated.zip"] {
        let mut app = showing(&ctx, &crate::testing::fixture("energy.tickwave"));
        app.tab
            .add(&mut app.shared, &ctx, vec![zips.join(zip)], None);
        settled(&mut app, &ctx, zip);
        assert_eq!(app.tab.error, None, "{zip}");
        assert_eq!(
            merged(&app),
            named(&[
                ("energy.tickwave", "energy"),
                ("identify-swd.tickwave", "identify-swd")
            ]),
            "{zip}"
        );
    }
}
