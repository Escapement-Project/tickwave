//! A merge being made, shaped from its list and its view: a head row a recording, with its
//! channels' rows under it keyed by their names in the merge, and a head band a recording in the
//! view; the merge's heading and facts, In its recording and the merge note; Aligned by and the
//! head's grip setting one alignment; a derived channel shown while its operands are taken;
//! Remove merging what is left, or showing the one left alone; the list's fields kept across it.

use escapement_tickwave_egui::ShapeState;

use super::adding::{merged, named, showing, ticking};
use super::converting::{data, settled};
use super::shaping::{focus, key, node, nodes};
use super::*;
use crate::capture_words::time_of;

/// `key` pressed on the control labelled `label`, the keyboard's focus taken there with Tab: the
/// list's rows past its height take no click.
fn keyed(app: &mut App, ctx: &Context, label: &str, key: egui::Key) {
    focus(app, ctx, label);
    let pressed = |pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    for events in [vec![pressed(true)], vec![pressed(false)], vec![]] {
        frame(app, ctx, events, false, None).drop_without_applying_deltas();
    }
}

/// `text` typed into the field labelled `label` in place of what it held, then Enter, the
/// keyboard's focus taken there with Tab.
fn typed(app: &mut App, ctx: &Context, label: &str, text: &str) {
    focus(app, ctx, label);
    let all = egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    let typed = match text {
        "" => key(egui::Key::Backspace),
        text => egui::Event::Text(text.into()),
    };
    for events in [vec![all], vec![typed], vec![key(egui::Key::Enter)], vec![]] {
        frame(app, ctx, events, false, None).drop_without_applying_deltas();
    }
}

/// Whether the list takes the recording's channel named `name`.
fn taken(app: &App, name: &str) -> Option<bool> {
    let capture = app.capture.as_ref().unwrap();
    capture.shaping.as_ref()?.taken(channel(app, name))
}

fn shape(app: &App) -> &ShapeState {
    let capture = app.capture.as_ref().unwrap();
    &capture.shaping.as_ref().unwrap().shape
}

/// The recording shown's channel named `name`.
fn channel(app: &App, name: &str) -> usize {
    let capture = app.capture.as_ref().unwrap();
    (capture.viewer())
        .recording(|r| r.channels().iter().position(|c| c.name == name))
        .unwrap()
}

/// Copies of identify-swd and the energy fixture, identify-swd shown and the energy fixture added.
fn merging(ctx: &Context) -> (tempfile::TempDir, App) {
    let dir = copies(&[
        ("identify-swd.tickwave", "identify-swd.tickwave"),
        ("energy.tickwave", "energy.tickwave"),
    ]);
    let mut app = showing(ctx, &dir.path().join("identify-swd.tickwave"));
    app.add(ctx, vec![dir.path().join("energy.tickwave")], None);
    settled(&mut app, ctx, "the merge");
    assert_eq!(app.error, None);
    (dir, app)
}

/// The merge's list: its heading and facts, each recording's head row over its channels' rows,
/// their Aligned by fields and Removes standing under each other, In its recording, no row for
/// the energy fixture's derived P, the page's merge note; the view's groups, a recording's
/// channels, derived ones among them; and Save off. A recording whose channels' names clash is
/// named apart in the merge, its rows by those names, In its recording by its own; and each
/// recording's rows stay under one head where the merged file lists a derived channel later.
#[test]
fn the_list_heads_each_recordings_rows() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    let all = nodes(&mut app, &ctx);
    let top = |label: &str| node(&all, label).rect.top();
    for words in [
        "Merging 2 recordings",
        "On one time axis, each at its own tick: identify-swd.tickwave, 1 ns; energy.tickwave, \
         10 ns.",
        "In its recording",
    ] {
        assert!(
            all.iter().any(|n| n.value == words || n.label == words),
            "{words}"
        );
    }
    let order = [
        "Align identify-swd.tickwave by",
        "Take SWCLK",
        "Take SWDIO",
        "Align energy.tickwave by",
        "Take V",
        "Take I",
        "Take range",
        "Take under_range",
        "Take DIO0",
    ];
    for pair in order.windows(2) {
        assert!(top(pair[0]) < top(pair[1]), "{pair:?}");
    }
    let takes = (all.iter())
        .filter(|n| n.role == egui::accesskit::Role::CheckBox && n.label.starts_with("Take "))
        .count();
    assert_eq!(takes, 7, "a row a stored channel");
    let removes: Vec<f32> = ["identify-swd.tickwave", "energy.tickwave"]
        .map(|n| node(&all, &format!("Remove {n}")).rect.left())
        .to_vec();
    assert_eq!(removes[0], removes[1], "the Removes stand under each other");
    let aligns: Vec<egui::Rect> = ["identify-swd.tickwave", "energy.tickwave"]
        .map(|n| node(&all, &format!("Align {n} by")).rect)
        .to_vec();
    assert_eq!(aligns[0].x_range(), aligns[1].x_range());
    // The page's merge note, its code marks aside.
    let page = std::fs::read_to_string(data().join("../site/pages/open.html")).unwrap();
    let (_, note) = page.split_once("<p id=\"merge-note\"").unwrap();
    let (_, note) = note.split_once('>').unwrap();
    let (note, _) = note.split_once("</p>").unwrap();
    let note = note.replace("<code>", "").replace("</code>", "");
    assert!(all.iter().any(|n| n.value == note), "{note}");
    assert!(node(&all, "Save identify-swd+energy.tickwave").off);
    let groups: Vec<(String, Vec<usize>)> = shape(&app).groups().to_vec();
    let of = |names: &[&str]| names.iter().map(|n| channel(&app, n)).collect::<Vec<_>>();
    assert_eq!(
        groups,
        [
            ("identify-swd.tickwave".into(), of(&["SWCLK", "SWDIO"])),
            (
                "energy.tickwave".into(),
                of(&["V", "I", "range", "under_range", "DIO0", "P"])
            ),
        ]
    );

    let dir = copies(&[
        ("energy.tickwave", "energy.tickwave"),
        ("energy.tickwave", "copy.tickwave"),
    ]);
    let mut app = showing(&ctx, &dir.path().join("energy.tickwave"));
    app.add(&ctx, vec![dir.path().join("copy.tickwave")], None);
    settled(&mut app, &ctx, "the copy");
    let merging = app.capture.as_ref().unwrap().merging.as_ref().unwrap();
    let copied: Vec<(String, usize, String, bool)> = (merging.channels.iter())
        .filter(|c| c.input == 1)
        .map(|c| (c.name.clone(), c.input, c.own.clone(), c.derived))
        .collect();
    let own = ["V", "I", "range", "under_range", "DIO0"]
        .map(|n| (format!("copy/{n}"), 1, n.to_owned(), false))
        .into_iter()
        .chain([("copy/P".to_owned(), 1, "P".to_owned(), true)]);
    assert_eq!(copied, own.collect::<Vec<_>>());
    let all = nodes(&mut app, &ctx);
    // The merged file lists the energy fixture's P after the copy's stored channels: its
    // recording's rows stay together, under one head band, all the same.
    let capture = app.capture.as_ref().unwrap();
    for (name, channels) in capture.shaping.as_ref().unwrap().shape.groups() {
        let places: Vec<usize> = (channels.iter())
            .map(|c| capture.order().iter().position(|o| o == c).unwrap())
            .collect();
        let (first, last) = (places.iter().min().unwrap(), places.iter().max().unwrap());
        assert_eq!(last - first + 1, places.len(), "{name}'s rows together");
    }
    let row = node(&all, "Take copy/DIO0").rect;
    let shown = (all.iter())
        .find(|n| n.value == "DIO0" && (n.rect.center().y - row.center().y).abs() < 1.0);
    assert!(shown.is_some(), "In its recording: its own name");
}

/// Aligned by and the head's grip set one alignment: 1 ms typed is 12,000,000 ticks at the
/// merge's 12 GHz, and the field writes it back to the merge's tick, whole in the field; a time
/// that doesn't read says so in the page's words, marks the field, and leaves the alignment; the
/// grip's arrow moves it, and the field follows.
#[test]
fn aligned_by_and_the_heads_grip_set_one_alignment() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    let field = "Align energy.tickwave by";
    typed(&mut app, &ctx, field, "1ms");
    assert_eq!(shape(&app).align(1), 12_000_000);
    assert_eq!(node(&nodes(&mut app, &ctx), field).value, "1.00000000 ms");
    // Held whole in its field: the text's run ends inside the field's box.
    let out = frame(&mut app, &ctx, vec![], false, None);
    let update = out.platform_output.accesskit_update.as_ref().unwrap();
    let of = |id: &egui::accesskit::NodeId| update.nodes.iter().find(|(i, _)| i == id);
    let (_, edit) = (update.nodes.iter())
        .find(|(_, n)| n.label() == Some(field))
        .unwrap();
    let run = (edit.children().iter().filter_map(of))
        .find(|(_, n)| n.role() == egui::accesskit::Role::TextRun)
        .and_then(|(_, n)| n.bounds())
        .unwrap();
    let boxed = edit.bounds().unwrap();
    out.drop_without_applying_deltas();
    assert!(
        run.x1 <= boxed.x1,
        "the text ends at {}, the field at {}",
        run.x1,
        boxed.x1
    );
    typed(&mut app, &ctx, field, "soon");
    assert_eq!(shape(&app).align(1), 12_000_000, "kept");
    assert_eq!(
        app.capture.as_ref().unwrap().failure().as_deref(),
        Some(
            "energy.tickwave: a time is ticks, or a decimal with a unit, such as -40 ns or 1.2 ms."
        )
    );
    let out = frame(&mut app, &ctx, vec![], false, None);
    let invalid = (out
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter())
    .find(|(_, n)| n.label() == Some(field))
    .map(|(_, n)| n.invalid() == Some(egui::accesskit::Invalid::True));
    out.drop_without_applying_deltas();
    assert_eq!(invalid, Some(true));
    typed(&mut app, &ctx, field, "");
    assert_eq!(shape(&app).align(1), 0, "an empty field aligns by none");

    focus(&mut app, &ctx, "Move energy.tickwave,");
    for events in [vec![key(egui::Key::ArrowRight)], vec![]] {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    let moved = shape(&app).align(1);
    assert_ne!(moved, 0, "the grip's arrow moves it");
    let timebase = (app.capture.as_ref().unwrap().viewer()).recording(|r| r.timebase());
    let written = node(&nodes(&mut app, &ctx), field).value.clone();
    assert_eq!(written, time_of(moved, timebase).replace('\u{a0}', " "));
}

/// A recording that is itself a merge is one tick of its finest source in the facts: identify-swd
/// and the energy fixture merged tick at 12 GHz, and identify-swd's 1 GHz source gives the digit,
/// as capture.json's row has it.
#[test]
fn the_facts_give_a_merged_recordings_finest_tick() {
    use escapement_tickwave_import::convert::{Pass, Progress, Step};
    use escapement_tickwave_import::merge;
    struct Quiet;
    impl Progress for Quiet {
        fn start(&self, _: Pass<'_>, _: u64) -> Step {
            std::sync::Arc::new(|_| {})
        }
    }
    let ctx = desktop_context();
    let dir = copies(&[("energy.tickwave", "energy.tickwave")]);
    let merged_file = dir.path().join("identify-swd+energy.tickwave");
    let open = || {
        (["identify-swd", "energy"].iter())
            .map(|stem| {
                let bytes = crate::testing::fixture_bytes(&format!("{stem}.tickwave"));
                merge::Input::read(std::sync::Arc::new(bytes), *stem)
            })
            .collect()
    };
    let mut out = std::fs::File::create(&merged_file).unwrap();
    merge::merge(&open, &merge::Settings::default(), &Quiet, &mut out).unwrap();
    let mut app = showing(&ctx, &merged_file);
    app.add(&ctx, vec![dir.path().join("energy.tickwave")], None);
    settled(&mut app, &ctx, "the merge of a merge");
    assert_eq!(app.error, None);
    let facts = "On one time axis, each at its own tick: identify-swd+energy.tickwave, 1 ns; \
                 energy.tickwave, 10 ns.";
    let all = nodes(&mut app, &ctx);
    assert!(all.iter().any(|n| n.value == facts), "{facts}");
}

/// A derived channel shows while both its operands are taken, as the page shows P: taking V out
/// hides P with it, and taking V again shows it after V's own row's place.
#[test]
fn a_derived_channel_shows_while_its_operands_are_taken() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    let p = channel(&app, "P");
    let shown = |app: &App| app.capture.as_ref().unwrap().trace_order().contains(&p);
    assert!(shown(&app));
    keyed(&mut app, &ctx, "Take V", egui::Key::Space);
    assert!(!shown(&app), "P goes with V");
    keyed(&mut app, &ctx, "Take V", egui::Key::Space);
    assert!(shown(&app), "and comes back with it");
}

/// Remove merges what is left again, the list's fields kept by row and by recording, times as
/// times: 1 ms aligned at the merge's 12 GHz stays 1 ms at the 84 GHz a 7 MHz recording added
/// brings, and again once it is removed. With one left, a recording opens alone with the sidecar
/// it was shown with, which isn't the one beside it; a capture is shaped alone again from its first
/// conversion, its list's fields as the merge left them. Add keeps the fields too.
#[test]
fn remove_merges_whats_left_or_shows_the_one_left() {
    let ctx = desktop_context();
    let dir = copies(&[
        ("identify-swd.tickwave", "identify-swd.tickwave"),
        ("energy.tickwave", "energy.tickwave"),
    ]);
    let seven = dir.path().join("seven.tickwave");
    ticking(&seven, 7_000_000, 1000);
    let recording = dir.path().join("identify-swd.tickwave");
    let id = (Capture::open(&ctx, recording.clone(), None)
        .unwrap()
        .viewer())
    .recording(|r| r.content_id().unwrap().to_string());
    let notes = dir.path().join("notes");
    std::fs::create_dir(&notes).unwrap();
    let sidecar = notes.join("chosen.annotations.toml");
    std::fs::write(
        &sidecar,
        format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n[[annotation]]\n\
             id = \"kept\"\nstart = 1000\n"
        ),
    )
    .unwrap();
    let shown = Capture::open(&ctx, recording, Some(sidecar.clone())).unwrap();
    let mut app = super::app(Some(shown));
    settled(&mut app, &ctx, "the recording shown");
    app.add(&ctx, vec![dir.path().join("energy.tickwave")], None);
    settled(&mut app, &ctx, "two");
    keyed(&mut app, &ctx, "Take under_range", egui::Key::Space);
    typed(&mut app, &ctx, "Name for DIO0", "D0");
    typed(&mut app, &ctx, "Align energy.tickwave by", "1 ms");
    assert_eq!(shape(&app).align(1), 12_000_000);
    app.add(&ctx, vec![seven], None);
    settled(&mut app, &ctx, "three");
    assert_eq!(merged(&app).len(), 3);
    // Each field as the merge writes it, at its own ticks.
    let kept = |app: &mut App| {
        let all = nodes(app, &ctx);
        let timebase = (app.capture.as_ref().unwrap().viewer()).recording(|r| r.timebase());
        let align = node(&all, "Align energy.tickwave by").value.clone();
        let written = match shape(app).align(1) {
            0 => String::new(),
            ticks => time_of(ticks, timebase).replace('\u{a0}', " "),
        };
        assert_eq!(align, written);
        let name = node(&all, "Name for DIO0").value.clone();
        (taken(app, "under_range"), name, shape(app).align(1))
    };
    assert_eq!(
        kept(&mut app),
        (Some(false), "D0".into(), 84_000_000),
        "Add keeps the fields"
    );
    let before = node(&nodes(&mut app, &ctx), "Remove seven.tickwave").rect;
    keyed(&mut app, &ctx, "Remove seven.tickwave", egui::Key::Space);
    settled(&mut app, &ctx, "two again");
    assert_eq!(
        merged(&app),
        named(&[
            ("identify-swd.tickwave", "identify-swd"),
            ("energy.tickwave", "energy")
        ])
    );
    assert_eq!(kept(&mut app), (Some(false), "D0".into(), 12_000_000));
    let after = node(&nodes(&mut app, &ctx), "Remove energy.tickwave").rect;
    assert_eq!(after.left(), before.left(), "Remove stands where it did");

    keyed(&mut app, &ctx, "Remove energy.tickwave", egui::Key::Space);
    settled(&mut app, &ctx, "one");
    let capture = app.capture.as_ref().unwrap();
    assert!(capture.merging.is_none() && capture.shaping.is_none());
    assert_eq!(capture.source.name(), "identify-swd.tickwave");
    assert_eq!(capture.sidecar_path(), Some(sidecar.as_path()));

    let mut app = super::app(None);
    dropping(&mut app, &ctx, &[data().join("import/demo-logic.vcd")]);
    settled(&mut app, &ctx, "demo-logic.vcd");
    let first = channels_of(&app)[0].clone();
    typed(&mut app, &ctx, &format!("Name for {first}"), "RENAMED");
    let middle = crate::testing::fixture("middle-gap.tickwave");
    app.add(&ctx, vec![middle], None);
    settled(&mut app, &ctx, "the capture and a recording");
    let all = nodes(&mut app, &ctx);
    assert_eq!(node(&all, &format!("Name for {first}")).value, "RENAMED");
    typed(&mut app, &ctx, &format!("Name for {first}"), "AGAIN");
    keyed(
        &mut app,
        &ctx,
        "Remove middle-gap.tickwave",
        egui::Key::Space,
    );
    settled(&mut app, &ctx, "the capture alone");
    let capture = app.capture.as_ref().unwrap();
    assert!(capture.merging.is_none());
    assert!(
        capture
            .shaping
            .as_ref()
            .is_some_and(|s| s.first().is_some())
    );
    let all = nodes(&mut app, &ctx);
    assert_eq!(node(&all, &format!("Name for {first}")).value, "AGAIN");
    assert!(
        all.iter()
            .any(|n| n.value == "In the capture" || n.label == "In the capture")
    );
}

/// The channels of the recording shown, by name, in its order.
fn channels_of(app: &App) -> Vec<String> {
    let capture = app.capture.as_ref().unwrap();
    (capture.viewer()).recording(|r| r.channels().iter().map(|c| c.name.clone()).collect())
}
