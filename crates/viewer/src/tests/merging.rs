//! A merge being made, shaped from its list and its view: a head row a recording, with its
//! channels' rows under it keyed by their names in the merge, and a head band a recording in the
//! view; the merge's heading and facts, and the merge note; Aligned by and the
//! head's grip setting one alignment; a derived channel shown while its operands are taken;
//! Remove merging what is left, or showing the one left alone; the list's fields kept across it.
//! Save merges the recordings with their sidecars and the list's settings, as merged.json's
//! Open page merge has them, put in place whole, with Cancel in its place meanwhile, and Shape
//! again shows the merge's list as it was.

use escapement_tickwave_egui::view::format::annotations::persistence::Edge;
use escapement_tickwave_egui::{Progress, ShapeState};

use super::adding::{merged, named, showing, ticking};
use super::carrying::{counted, laid, lay, says_its_size};
use super::converting::{Quiet, data, settled};
use super::shaping::{decoded, focus, key, node, nodes, press_own, started};
use super::*;
use crate::capture_words::{setting_time, ticks_of, time_of};
use crate::testing::Gate;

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
pub(super) fn typed(app: &mut App, ctx: &Context, label: &str, text: &str) {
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
    let capture = app.tab.capture.as_ref().unwrap();
    capture.stage.shaping()?.taken(channel(app, name))
}

/// How the band over a recording's rows writes that it is moved by `ticks`.
fn aligned(ticks: i64, timebase: escapement_tickwave_format::model::Ratio) -> String {
    let sign = if ticks > 0 { "+" } else { "" };
    format!("{sign}{}", time_of(ticks, timebase).replace('\u{a0}', " "))
}

fn shape(app: &App) -> &ShapeState {
    let capture = app.tab.capture.as_ref().unwrap();
    &capture.stage.shaping().unwrap().shape
}

/// The recording shown's channel named `name`.
fn channel(app: &App, name: &str) -> usize {
    let capture = app.tab.capture.as_ref().unwrap();
    (capture.viewer())
        .recording(|r| r.channels().iter().position(|c| c.name == name))
        .unwrap()
}

/// Copies of identify-swd and the energy fixture, identify-swd shown and the energy fixture added.
pub(super) fn merging(ctx: &Context) -> (tempfile::TempDir, App) {
    let dir = copies(&[
        ("identify-swd.tickwave", "identify-swd.tickwave"),
        ("energy.tickwave", "energy.tickwave"),
    ]);
    let mut app = showing(ctx, &dir.path().join("identify-swd.tickwave"));
    app.tab.add(
        &mut app.shared,
        ctx,
        vec![dir.path().join("energy.tickwave")],
        None,
    );
    settled(&mut app, ctx, "the merge");
    assert_eq!(app.tab.error, None);
    (dir, app)
}

/// The merge's list: its heading and facts, each recording's head row over its channels' rows,
/// their Aligned by fields and Removes standing under each other, a tick alone for
/// the energy fixture's derived P, the page's merge note; the view's groups, a recording's
/// channels, derived ones among them; and Save on. A recording whose channels' names clash is
/// named apart in the merge, its rows by those names, with its own under each; and each
/// recording's rows stay under one head where the merged file lists a derived channel later.
#[test]
fn the_list_heads_each_recordings_rows() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    let all = nodes(&mut app, &ctx);
    let top = |label: &str| node(&all, label).rect.top();
    let words = "Merging 2 recordings. On one time axis, each at its own tick: identify-swd.tickwave, \
                 1 ns; energy.tickwave, 10 ns.";
    assert!(all.iter().any(|n| n.value == words), "{words}");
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
    let along = "Those written by hand don't, and nor do its decoders.";
    assert!(all.iter().any(|n| n.value.ends_with(along)), "{along}");
    let save = node(&all, "Save");
    assert!(!save.off && save.says == "Save identify-swd+energy.tickwave");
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
    app.tab.add(
        &mut app.shared,
        &ctx,
        vec![dir.path().join("copy.tickwave")],
        None,
    );
    settled(&mut app, &ctx, "the copy");
    let merging = app.tab.capture.as_ref().unwrap().stage.merging().unwrap();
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
    let capture = app.tab.capture.as_ref().unwrap();
    for (name, channels) in capture.stage.shaping().unwrap().shape.groups() {
        let places: Vec<usize> = (channels.iter())
            .map(|c| capture.order().iter().position(|o| o == c).unwrap())
            .collect();
        let (first, last) = (places.iter().min().unwrap(), places.iter().max().unwrap());
        assert_eq!(last - first + 1, places.len(), "{name}'s rows together");
    }
    let row = node(&all, "Take copy/DIO0").rect;
    let own = (all.iter()).find(|n| n.label == "DIO0" && n.rect.y_range().contains(row.center().y));
    let own = own.expect("its own name, at its row").rect.x_range();
    let name = node(&all, "Name for copy/DIO0");
    assert!(row.right() < own.min && own.max < name.rect.left());
}

/// A recording's name puts its rows away and brings them back, which leaves what is taken as it was; a
/// picture is without them too. With every recording's away, their names stay to bring them back.
#[test]
fn a_heads_name_puts_its_rows_away() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    let has = |app: &mut App, label: &str| nodes(app, &ctx).iter().any(|n| n.label == label);
    let kept = |app: &App| app.tab.capture.as_ref().unwrap().takes().unwrap().0;
    let before = kept(&app);
    let (swd, energy) = (
        "identify-swd.tickwave: its rows",
        "energy.tickwave: its rows",
    );
    press(&mut app, &ctx, energy);
    assert!(has(&mut app, "Name for SWCLK") && !has(&mut app, "Name for V"));
    assert_eq!(kept(&app), before);
    let svg = super::shaping::svg(&mut app, &ctx);
    assert!(svg.contains(">SWCLK<") && !svg.contains(">under_range<"));
    press(&mut app, &ctx, swd);
    assert!(!has(&mut app, "Name for SWCLK"));
    for name in [swd, energy] {
        press(&mut app, &ctx, name);
    }
    assert!(has(&mut app, "Name for SWCLK") && has(&mut app, "Name for V"));
}

/// Aligned by and the head's grip set one alignment: 1 ms typed is 12,000,000 ticks at the
/// merge's 12 GHz, and the field writes it back to the merge's tick, whole in the field; a time
/// that doesn't read says so in the page's words, marks the field, and leaves the alignment; the
/// grip's arrow moves it, and the field follows; Escape in it puts back what it said.
#[test]
fn aligned_by_and_the_heads_grip_set_one_alignment() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    let field = "Align energy.tickwave by";
    typed(&mut app, &ctx, field, "1ms");
    assert_eq!(shape(&app).align(1), 12_000_000);
    assert_eq!(node(&nodes(&mut app, &ctx), field).value, "+1.00000000 ms");
    // Held whole in its field while it is typed in: the text's run ends inside the field's box.
    press(&mut app, &ctx, field);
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
        app.tab.capture.as_ref().unwrap().failure().as_deref(),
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
    let timebase = (app.tab.capture.as_ref().unwrap().viewer()).recording(|r| r.timebase());
    let written = node(&nodes(&mut app, &ctx), field).value.clone();
    assert_eq!(written, aligned(moved, timebase));

    super::shaping::typing(&mut app, &ctx, field, "3 ms");
    for events in [vec![key(egui::Key::Escape)], vec![]] {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    let node = node(&nodes(&mut app, &ctx), field).value.clone();
    assert_eq!((shape(&app).align(1), node), (moved, written), "Escape");
}

/// In a merge a channel's own move lands on whole ticks of its source, as Save writes it, and its
/// Time field shows it landed: identify-swd's SWCLK ticks at 1 GHz, 12 of the merge's 12 GHz ticks,
/// so 1.5 ns typed, 18 merged ticks, is 1.5 of its ticks and lands on 2, a half going later; its
/// grip's arrow moves it by one of its ticks at least. energy's I ticks at 96 MHz, 125 merged
/// ticks (`save_takes_each_time_on_its_own_ticks` lands a move of it). An alignment takes any
/// merged tick.
#[test]
fn a_channels_own_move_in_a_merge_lands_on_its_sources_ticks() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    let (clk, i) = (channel(&app, "SWCLK"), channel(&app, "I"));
    let ticks = |n| escapement_tickwave_format::model::Ratio::integer(n).unwrap();
    assert_eq!(
        (shape(&app).step(clk), shape(&app).step(i)),
        (ticks(12), ticks(125))
    );
    let timebase = (app.tab.capture.as_ref().unwrap().viewer()).recording(|r| r.timebase());
    let value = |app: &mut App, label: &str| node(&nodes(app, &ctx), label).value.clone();
    press_own(&mut app, &ctx, "SWCLK");
    typed(&mut app, &ctx, "Move SWCLK by", "1.5 ns");
    assert_eq!(shape(&app).offset(clk), 24);
    assert_eq!(
        value(&mut app, "Move SWCLK by"),
        time_of(24, timebase).replace('\u{a0}', " ")
    );
    focus(&mut app, &ctx, "Move SWCLK,");
    for events in [vec![key(egui::Key::ArrowRight)], vec![]] {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    let moved = shape(&app).offset(clk);
    assert!(moved > 24 && moved % 12 == 0, "the arrow: {moved}");
    typed(&mut app, &ctx, "Align energy.tickwave by", "7");
    assert_eq!(shape(&app).align(1), 7);
}

/// A recording that is itself a merge is one tick of its finest source in the facts: identify-swd
/// and the energy fixture merged tick at 12 GHz, and identify-swd's 1 GHz source gives the digit,
/// as capture.json's row has it. Its channels are one recording's, by its run of two sources in
/// the merge's header, which holds `merge::channels` to what the merge wrote.
#[test]
fn the_facts_give_a_merged_recordings_finest_tick() {
    use escapement_tickwave_import::merge;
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
    let mut out = std::fs::File::create_new(&merged_file).unwrap();
    merge::merge(&open, &merge::Settings::default(), &Quiet, &mut out).unwrap();
    let mut app = showing(&ctx, &merged_file);
    app.tab.add(
        &mut app.shared,
        &ctx,
        vec![dir.path().join("energy.tickwave")],
        None,
    );
    settled(&mut app, &ctx, "the merge of a merge");
    assert_eq!(app.tab.error, None);
    let facts = "Merging 2 recordings. On one time axis, each at its own tick: \
                 identify-swd+energy.tickwave, 1 ns; energy.tickwave, 10 ns.";
    let all = nodes(&mut app, &ctx);
    assert!(all.iter().any(|n| n.value == facts), "{facts}");
    // The merged file's two sources make one recording's run: its channels are the first
    // recording's, the energy fixture's after them named apart by its stem, by their own names.
    let merging = app.tab.capture.as_ref().unwrap().stage.merging().unwrap();
    let got: Vec<(String, usize, String, bool)> = (merging.channels.iter())
        .map(|c| (c.name.clone(), c.input, c.own.clone(), c.derived))
        .collect();
    let stored = ["V", "I", "range", "under_range", "DIO0"];
    let first = ["SWCLK", "SWDIO"]
        .iter()
        .chain(&stored)
        .map(|n| (n.to_string(), 0, n.to_string(), false));
    let second = stored.map(|n| (format!("energy/{n}"), 1, n.to_owned(), false));
    let derived = [
        ("P".to_owned(), 0, "P".to_owned(), true),
        ("energy/P".to_owned(), 1, "P".to_owned(), true),
    ];
    let want: Vec<_> = first.chain(second).chain(derived).collect();
    assert_eq!(got, want);
}

/// A derived channel is taken while both its operands are, and keeps its row all the same.
#[test]
fn a_derived_channel_is_taken_while_its_operands_are() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    let p = channel(&app, "P");
    let shown = |app: &App| app.tab.capture.as_ref().unwrap().trace_order().contains(&p);
    let taken = |app: &App| app.tab.capture.as_ref().unwrap().takes().unwrap().0;
    assert!(taken(&app).contains(&p));
    keyed(&mut app, &ctx, "Take V", egui::Key::Space);
    assert!(!taken(&app).contains(&p) && shown(&app));
    keyed(&mut app, &ctx, "Take V", egui::Key::Space);
    assert!(taken(&app).contains(&p));
}

/// A derived channel's row has its name alone, and is hidden and shown again as any is, which leaves
/// what is taken as it was.
#[test]
fn a_merges_derived_channel_hides_as_any_does() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    let p = channel(&app, "P");
    let shown = |app: &App| app.tab.capture.as_ref().unwrap().trace_order().contains(&p);
    assert!(shown(&app));
    for on in [false, true] {
        super::shaping::tick(&mut app, &ctx, &["P"]);
        assert_eq!(shown(&app), on);
        assert_eq!(taken(&app, "V"), Some(true), "its operands stay");
    }
}

/// What the reader does to the list while another recording is being added, or one taken out, stays as
/// that lands.
#[test]
fn the_list_goes_on_while_the_merge_is_made() {
    let ctx = desktop_context();
    let dir = copies(&[("energy.tickwave", "energy.tickwave")]);
    let seven = dir.path().join("seven.tickwave");
    ticking(&seven, 7_000_000, 1000);
    let mut app = super::app(None);
    dropping(&mut app, &ctx, &[data().join("import/demo-logic.vcd")]);
    settled(&mut app, &ctx, "the capture");
    let energy = dir.path().join("energy.tickwave");
    (app.tab).add(&mut app.shared, &ctx, vec![energy], None);
    settled(&mut app, &ctx, "two");
    let meanwhile = |app: &mut App, does: &dyn Fn(&mut App), name: &str| {
        let gate = Gate::shut();
        crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
        does(app);
        run_until(app, &ctx, SIZE, "its first pass", |_| {
            gate.reached.load(Ordering::Relaxed) > 0
        });
        typed(app, &ctx, "Name for libsigrok.D0", name);
        keyed(app, &ctx, "Take libsigrok.D1", egui::Key::Space);
        gate.open();
        crate::testing::hold_passes(&ctx, None);
        settled(app, &ctx, "it");
        let said = node(&nodes(app, &ctx), "Name for libsigrok.D0")
            .value
            .clone();
        assert_eq!(said, name);
        taken(app, "libsigrok.D1")
    };
    let adds = |app: &mut App| {
        app.tab
            .add(&mut app.shared, &ctx, vec![seven.clone()], None);
    };
    assert_eq!(meanwhile(&mut app, &adds, "CS"), Some(false));
    assert_eq!(merged(&app).len(), 3);
    let removes = |app: &mut App| {
        keyed(app, &ctx, "Remove seven.tickwave", egui::Key::Space);
    };
    assert_eq!(meanwhile(&mut app, &removes, "CK"), Some(true));
    assert_eq!(merged(&app).len(), 2);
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
    app.tab.add(
        &mut app.shared,
        &ctx,
        vec![dir.path().join("energy.tickwave")],
        None,
    );
    settled(&mut app, &ctx, "two");
    keyed(&mut app, &ctx, "Take under_range", egui::Key::Space);
    typed(&mut app, &ctx, "Name for DIO0", "D0");
    typed(&mut app, &ctx, "Align energy.tickwave by", "1 ms");
    assert_eq!(shape(&app).align(1), 12_000_000);
    app.tab.add(&mut app.shared, &ctx, vec![seven], None);
    settled(&mut app, &ctx, "three");
    assert_eq!(merged(&app).len(), 3);
    // Each field as the merge writes it, at its own ticks.
    let kept = |app: &mut App| {
        let all = nodes(app, &ctx);
        let timebase = (app.tab.capture.as_ref().unwrap().viewer()).recording(|r| r.timebase());
        let align = node(&all, "Align energy.tickwave by").value.clone();
        let written = match shape(app).align(1) {
            0 => String::new(),
            ticks => aligned(ticks, timebase),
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
    let capture = app.tab.capture.as_ref().unwrap();
    assert!(capture.stage.merging().is_none() && capture.stage.shaping().is_none());
    assert_eq!(capture.source.name(), "identify-swd.tickwave");
    assert_eq!(capture.sidecar_path(), Some(sidecar.as_path()));

    let mut app = super::app(None);
    dropping(&mut app, &ctx, &[data().join("import/demo-logic.vcd")]);
    settled(&mut app, &ctx, "demo-logic.vcd");
    let first = channels_of(&app)[0].clone();
    typed(&mut app, &ctx, &format!("Name for {first}"), "RENAMED");
    let middle = crate::testing::fixture("middle-gap.tickwave");
    app.tab.add(&mut app.shared, &ctx, vec![middle], None);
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
    let capture = app.tab.capture.as_ref().unwrap();
    assert!(capture.stage.merging().is_none());
    assert!(capture.stage.shaping().is_some_and(|s| s.first().is_some()));
    let all = nodes(&mut app, &ctx);
    assert_eq!(node(&all, &format!("Name for {first}")).value, "AGAIN");
}

/// The channels of the recording shown, by name, in its order.
fn channels_of(app: &App) -> Vec<String> {
    let capture = app.tab.capture.as_ref().unwrap();
    (capture.viewer()).recording(|r| r.channels().iter().map(|c| c.name.clone()).collect())
}

/// Each recording of merged.json's case `name` copied into a folder of its own under `dir` with
/// its sidecar's files, as the table's readers put them; None where a sidecar file is one
/// web/scripts/generate.ts writes and hasn't.
fn inputs_of(case: &serde_json::Value, dir: &std::path::Path) -> Option<Vec<std::path::PathBuf>> {
    let mut paths = Vec::new();
    for (k, input) in case["inputs"].as_array().unwrap().iter().enumerate() {
        let folder = dir.join(k.to_string());
        std::fs::create_dir(&folder).unwrap();
        let file = data().join("..").join(input["file"].as_str().unwrap());
        let to = folder.join(file.file_name().unwrap());
        std::fs::copy(&file, &to).unwrap();
        for name in input["sidecar"].as_array().unwrap() {
            let name = name.as_str().unwrap();
            if !crate::testing::generated(name) {
                return None;
            }
            std::fs::copy(crate::testing::fixture(name), folder.join(name)).unwrap();
        }
        paths.push(to);
    }
    Some(paths)
}

/// The case of merged.json named `name`.
fn merged_case(name: &str) -> serde_json::Value {
    let path = data().join("import/merged.json");
    let table: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    (table["cases"].as_array().unwrap().iter())
        .find(|c| c["name"] == name)
        .unwrap()
        .clone()
}

/// Save writes the merge merged.json's Open page merge gives, the list set as the case says:
/// identify-swd shown with its sidecar, the energy capture added, under_range not taken, the
/// energy capture 1 ms later and its DIO0 1 µs earlier. Save offers the merge's name beside the
/// first recording. The list gives the case's settings, each time at the ticks the case's reads
/// as; the recording Save writes has the facts the CLI's has, bundling the generated annotations;
/// "merged in" is said then, and what came along. Shape again shows the merge's list as it was.
#[test]
fn save_writes_the_merge_the_cli_writes() {
    use super::saving::{names as files, saved};
    let case = merged_case("the Open page's merge");
    let dir = tempfile::tempdir().unwrap();
    let Some(paths) = inputs_of(&case, dir.path()) else {
        return;
    };
    let ctx = desktop_context();
    let mut app = showing(&ctx, &paths[0]);
    app.tab
        .add(&mut app.shared, &ctx, vec![paths[1].clone()], None);
    settled(&mut app, &ctx, "the merge");
    assert_eq!(app.tab.error, None);
    let stem = case["stem"].as_str().unwrap();
    let capture = app.tab.capture.as_ref().unwrap();
    assert_eq!(
        capture.save_destination(),
        paths[0].with_file_name(format!("{stem}.tickwave")),
        "the stems joined by +, beside the first"
    );
    let to = dir.path().join(format!("{stem}.tickwave"));
    crate::testing::set_save_to(&ctx, to.clone());

    let inputs = case["inputs"].as_array().unwrap();
    let pairs = |v: &serde_json::Value| -> Vec<(String, String)> {
        (v.as_array().unwrap().iter())
            .map(|p| (p[0].as_str().unwrap().into(), p[1].as_str().unwrap().into()))
            .collect()
    };
    // Each channel taken by its name in the merge, which the list's rows go by.
    let merging = app.tab.capture.as_ref().unwrap().stage.merging().unwrap();
    let names: Vec<String> = merging.inputs.iter().map(|i| i.name.clone()).collect();
    let taking: Vec<(String, String)> = (inputs.iter().enumerate())
        .flat_map(|(k, i)| pairs(&i["channels"]).into_iter().map(move |p| (k, p)))
        .map(|(k, (own, to))| {
            let c = (merging.channels.iter())
                .find(|c| c.input == k && c.own == own)
                .unwrap();
            (c.name.clone(), to)
        })
        .collect();
    let list = app
        .tab
        .capture
        .as_mut()
        .unwrap()
        .stage
        .shaping_mut()
        .unwrap();
    list.take_as(&taking);
    for (k, input) in inputs.iter().enumerate() {
        if let Some(by) = input["align"].as_str() {
            typed(&mut app, &ctx, &format!("Align {} by", names[k]), by);
        }
    }
    let tb = (app.tab.capture.as_ref().unwrap().viewer()).recording(|r| r.timebase());
    let at = |t: &str, tb| ticks_of(t, tb).unwrap().unwrap();
    for (name, by) in pairs(&case["settings"]["offsets"]) {
        let c = channel(&app, &name);
        let list = app
            .tab
            .capture
            .as_mut()
            .unwrap()
            .stage
            .shaping_mut()
            .unwrap();
        list.shape.set_offset(c, at(&by, tb));
    }

    // The list gives the case's settings: a move at its source's ticks, an alignment at the
    // merge's.
    let capture = app.tab.capture.as_ref().unwrap();
    let merging = capture.stage.merging().unwrap();
    let list = capture.stage.shaping().unwrap();
    let settings = list.merge_settings(merging, stem.into()).unwrap();
    for (k, input) in inputs.iter().enumerate() {
        let got = &settings.inputs[k];
        let want = input["align"].as_str().map(|a| at(a, tb));
        assert_eq!(got.align.as_deref().map(|a| at(a, tb)), want, "input {k}");
        let channels: Vec<(String, Option<String>)> = (pairs(&input["channels"]).into_iter())
            .map(|(own, to)| (own, Some(to)))
            .collect();
        assert_eq!(got.channels, channels, "input {k}");
    }
    let source = |name: &str| {
        let c = merging.channels.iter().find(|c| c.name == name).unwrap();
        c.source.unwrap().0
    };
    let offsets: Vec<(String, i64)> = (settings.offsets.iter())
        .map(|(n, t)| (n.clone(), at(t, source(n))))
        .collect();
    let want: Vec<(String, i64)> = (pairs(&case["settings"]["offsets"]).into_iter())
        .map(|(n, t)| (n.clone(), at(&t, source(&n))))
        .collect();
    assert_eq!(offsets, want);
    let s = &case["settings"];
    assert_eq!(settings.units, pairs(&s["units"]));
    assert!(settings.keeps.is_empty() && s["keeps"].as_array().unwrap().is_empty());
    assert_eq!(settings.title.as_deref(), s["title"].as_str());
    assert_eq!(
        settings.meta.into_iter().collect::<Vec<_>>(),
        pairs(&s["meta"])
    );
    assert_eq!(settings.stem, stem);

    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let mut left: Vec<String> = (0..paths.len()).map(|k| k.to_string()).collect();
    left.push(format!("{stem}.tickwave"));
    assert_eq!(files(dir.path()), left);
    let bytes = std::fs::read(&to).unwrap();
    let footer = escapement_tickwave_format::decode::Footer::parse_file(&bytes).unwrap();
    let bundled: Vec<String> = (footer
        .read_sidecar(escapement_tickwave_format::decode::from_memory(&bytes)))
    .unwrap()
    .map(|s| s.files.into_keys().collect())
    .unwrap_or_default();
    let h = footer.header;
    let expect = &case["expect"];
    assert_eq!(
        h.content_id.to_string(),
        expect["contentId"].as_str().unwrap(),
        "the CLI's content"
    );
    assert_eq!(h.title.as_deref(), expect["title"].as_str());
    let meta: std::collections::BTreeMap<String, String> =
        serde_json::from_value(expect["meta"].clone()).unwrap();
    assert_eq!(h.meta, meta);
    let sources = expect["sources"].as_array().unwrap();
    assert_eq!(h.sources.len(), sources.len());
    for (got, want) in h.sources.iter().zip(sources) {
        let files: Vec<String> = serde_json::from_value(want["files"].clone()).unwrap();
        assert_eq!(got.files, files);
        assert_eq!(got.title.as_deref(), want["title"].as_str());
        let converter = got.converter.as_deref().unwrap_or_default();
        assert_eq!(converter.splitn(3, ' ').nth(2), want["converter"].as_str());
        assert_eq!(Some(got.origin), want["origin"].as_i64());
        assert_eq!(got.align, want["align"].as_i64());
    }
    let want: Vec<String> = serde_json::from_value(expect["bundled"].clone()).unwrap();
    assert_eq!(bundled, want);

    let shown = app.tab.capture.as_ref().unwrap();
    assert!(shown.stage.merging().is_none() && shown.stage.shaping().is_none());
    assert_eq!(shown.source.file(), Some(to.as_path()));
    let saved = shown.stage.saved().unwrap();
    let (took, report) = (saved.written.took.clone(), saved.written.stored.clone());
    assert!(took.contains(", merged in "), "{took}");
    let programs = "Input 1 (identify-swd): 687 generated annotations carried. Input 2 (energy): ";
    assert!(
        report.starts_with(programs),
        "what the merge carried, each note a sentence: {report}"
    );
    let along = saved.written.carried.clone().unwrap_or_default();
    assert_eq!(
        along,
        "The recording holds 8 notes from identify-swd.tickwave."
    );
    quiet(&mut app, &ctx);
    let said = quiet(&mut app, &ctx);
    assert!(said.iter().any(|(l, _)| l.contains(&took)), "{said:?}");
    assert!(said.iter().any(|(l, _)| l.contains(&report)), "{said:?}");

    in_sheet(&mut app, &ctx, "Shape again");
    let capture = app.tab.capture.as_ref().unwrap();
    assert!(capture.stage.merging().is_some() && capture.stage.saved().is_none());
    assert_eq!(taken(&app, "under_range"), Some(false));
    assert_eq!(shape(&app).align(1), at("1ms", tb));
    assert_eq!(shape(&app).offset(channel(&app, "DIO0")), at("-1us", tb));
    let all = nodes(&mut app, &ctx);
    assert_eq!(
        ticks_of(
            node(&all, "Align energy.tickwave by")
                .value
                .trim_start_matches('+'),
            tb
        ),
        Ok(Some(at("1ms", tb)))
    );
    let save = node(&all, "Save");
    assert!(!save.off && save.says == format!("Save {stem}.tickwave"));
}

/// While a merge's Save runs, its pass is said beside the merge's name, as a live region, with Cancel,
/// and Save stays where it is, off. Cancel leaves the merge's list as it was and nothing new in the
/// destination's folder; the next Save writes it.
#[test]
fn a_merges_save_cancelled_leaves_the_list_and_no_file() {
    use super::saving::{names, save, saved};
    let ctx = desktop_context();
    let (dir, mut app) = merging(&ctx);
    let inputs = names(dir.path());
    let to = dir.path().join("cancelled.tickwave");
    crate::testing::set_save_to(&ctx, to.clone());
    let gate = crate::testing::Gate::shut();
    crate::testing::hold_passes(&ctx, Some(std::sync::Arc::clone(&gate)));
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
    comes(&mut app, &ctx, "Merging");
    let out = frame(&mut app, &ctx, vec![], false, None);
    let during = crate::testing::nodes_of(&out);
    let live = (out
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter())
    .any(|(_, n)| n.value() == Some("Merging") && n.live() == Some(egui::accesskit::Live::Polite));
    out.drop_without_applying_deltas();
    assert!(live, "the pass, read out");
    let held = node(&during, "Save");
    assert_eq!((held.rect, held.off), (before.rect, true));
    assert!(
        node(&during, "Take SWCLK").off,
        "the list off while Save runs"
    );

    press(&mut app, &ctx, "Cancel");
    gate.open();
    let capture = app.tab.capture.as_ref().unwrap();
    assert!(
        capture.stage.merging().is_some() && capture.stage.saved().is_none(),
        "the merge stays"
    );
    let t = std::time::Instant::now();
    while names(dir.path()) != inputs {
        assert!(
            t.elapsed() < std::time::Duration::from_secs(20),
            "left: {:?}",
            names(dir.path())
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let after = save(&mut app, &ctx);
    assert_eq!((after.rect, after.off), (before.rect, false));

    crate::testing::hold_passes(&ctx, None);
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    assert_eq!(names(dir.path()).len(), inputs.len() + 1);
    assert!(to.exists());
}

/// What a merge's list can't save is said beside its name in the Open page's words, and
/// Save writes nothing: a recording with no channel taken, two channels under one
/// name, a field left empty giving its channel's own, and a metadata line that isn't one.
#[test]
fn save_says_what_a_merges_list_cant_save() {
    let ctx = desktop_context();
    let (dir, mut app) = merging(&ctx);
    let to = dir.path().join("refused.tickwave");
    crate::testing::set_save_to(&ctx, to.clone());
    let refused = |app: &mut App, said: &str| {
        assert!(
            !app.tab.capture.as_mut().unwrap().save_check(),
            "Save asks nothing"
        );
        press(app, &ctx, "Save");
        let capture = app.tab.capture.as_ref().unwrap();
        assert_eq!(capture.failure().as_deref(), Some(said));
        assert!(!capture.saving() && !to.exists());
    };
    for name in ["SWCLK", "SWDIO"] {
        keyed(&mut app, &ctx, &format!("Take {name}"), egui::Key::Space);
    }
    refused(
        &mut app,
        "Take at least one channel of identify-swd.tickwave, or remove it.",
    );
    for name in ["SWCLK", "SWDIO"] {
        keyed(&mut app, &ctx, &format!("Take {name}"), egui::Key::Space);
    }
    typed(&mut app, &ctx, "Name for V", "");
    typed(&mut app, &ctx, "Name for I", "V");
    refused(
        &mut app,
        "Two channels are named V: each needs its own name.",
    );
    typed(&mut app, &ctx, "Name for I", "I");
    let list = app
        .tab
        .capture
        .as_mut()
        .unwrap()
        .stage
        .shaping_mut()
        .unwrap();
    list.fields_as("", "", "not a line", 19, 1024);
    let said = crate::capture_words::meta_of("not a line").unwrap_err();
    refused(&mut app, &said);
}

/// Save's settings put each time from the merge's list on the ticks `tickwave merge` reads it in: a
/// channel's move on its source's nearest tick, a kept span on its recording's nearest ticks, and
/// an alignment at the merge's tick, each written close enough to its tick for the merge, which
/// holds a move and an alignment to within 0.01 of one; and the merge takes them. 130 merged ticks
/// at 12 GHz is 1.04 of the energy capture's ticks at 96 MHz, which the shape lands on one, 125
/// merged ticks, and Save writes as 10 ns; and 7 is 583.3 ps, which it writes as 580 ps.
#[test]
fn save_takes_each_time_on_its_own_ticks() {
    let ctx = desktop_context();
    let (dir, mut app) = merging(&ctx);
    let i = channel(&app, "I");
    let capture = app.tab.capture.as_mut().unwrap();
    let list = capture.stage.shaping_mut().unwrap();
    let (v, span) = list.channel_named("V").unwrap();
    list.shape.set_offset(i, 130);
    assert_eq!(list.shape.offset(i), 125, "landed on the source's tick");
    list.shape
        .set_keep(v, Some(span.start + 130..span.start + 260));
    list.shape.set_align(1, 7);
    let settings = list
        .merge_settings(list.merged().unwrap(), "m".into())
        .unwrap();
    let energy = escapement_tickwave_format::model::Ratio::integer(96_000_000).unwrap();
    let merged = escapement_tickwave_format::model::Ratio::integer(12_000_000_000).unwrap();
    let at = |t: &str, tb| ticks_of(t, tb).unwrap().unwrap();
    let [(name, by)] = settings.offsets.as_slice() else {
        panic!("{:?}", settings.offsets)
    };
    assert_eq!(
        (name.as_str(), by.as_str()),
        ("I", setting_time(1, energy).as_str())
    );
    let [(name, Some(from), Some(to))] = settings.keeps.as_slice() else {
        panic!("{:?}", settings.keeps)
    };
    let start = span.start / 125;
    assert_eq!(
        [name, from, to].map(String::as_str),
        [
            "V",
            &setting_time(start + 1, energy),
            &setting_time(start + 2, energy)
        ]
    );
    assert_eq!(settings.inputs[0].align, None);
    let align = settings.inputs[1].align.as_deref().unwrap();
    assert_eq!(at(align, merged), 7, "{align}");
    let plan = crate::save::MergePlan {
        inputs: list.merged().unwrap().inputs.clone(),
        settings,
        first: None,
        decoders: Default::default(),
        opens: crate::carry::Opens::default(),
        destination: dir.path().join("moved.tickwave"),
    };
    let progress = crate::convert::Progress::new(&ctx);
    let still = std::sync::atomic::AtomicBool::new(false);
    let saved = crate::save::Plan::Merge(plan).write(&progress, &still);
    assert_eq!(saved.err(), None, "the merge takes them");
}

/// A merge's Save keeps how its view stands, its first recording aligned later and an earlier
/// window's axis with it: the merged recording opens on the same data, its hidden channels hidden,
/// a derived one among them, beside the notes its second recording brings.
#[test]
fn a_saved_merge_opens_as_the_view_stood() {
    let ctx = desktop_context();
    let (dir, mut app) = merging(&ctx);
    crate::testing::set_save_to(&ctx, dir.path().join("opens.tickwave"));
    typed(&mut app, &ctx, "Align identify-swd.tickwave by", "2 ms");
    let align = shape(&app).align(0);
    assert_eq!(align, 24_000_000);
    let start = |app: &App, name: &str| {
        (app.tab.capture.as_ref().unwrap().viewer())
            .recording(|r| r.known(r.channel(name).unwrap()).unwrap().start())
    };
    let clk = start(&app, "SWCLK");
    assert_eq!(clk, align, "where it's drawn, moved");
    super::shaping::tick(&mut app, &ctx, &["SWDIO", "P"]);
    let window = clk..clk + 6_000_000;
    app.tab.capture.as_mut().unwrap().set_window(window);
    press(&mut app, &ctx, "Save");
    run_until(&mut app, &ctx, SIZE, "the save", |app| {
        app.tab.capture.as_ref().unwrap().stage.saved().is_some()
    });
    settled(&mut app, &ctx, "the saved merge");
    let capture = app.tab.capture.as_ref().unwrap();
    let names = channels_of(&app);
    let shown: Vec<&str> = capture.rows().iter().map(|&c| names[c].as_str()).collect();
    assert_eq!(shown, ["SWCLK", "V", "I", "range", "under_range", "DIO0"]);
    let now = start(&app, "SWCLK");
    assert_eq!(capture.window(), Some(now..now + 6_000_000));
    let bundle = (capture.viewer()).recording(|r| r.bundled_sidecar(1 << 20).unwrap());
    let files: Vec<String> = bundle.unwrap().files.into_keys().collect();
    assert_eq!(files, ["opens.annotations.toml", "opens.verge.jsonl"]);
    let said = "It opens on the window shown, with 2 channels hidden.";
    let nodes = quiet(&mut app, &ctx);
    assert!(nodes.iter().any(|(l, _)| l.contains(said)), "{nodes:?}");
}

/// A merge's Save keeps the persistence views set up on it, the part each looks at where it stood on
/// the plot, though the recording under it was aligned later since.
#[test]
fn a_merges_save_keeps_the_persistence_views() {
    let ctx = desktop_context();
    let (dir, mut app) = merging(&ctx);
    crate::testing::set_save_to(&ctx, dir.path().join("laid.tickwave"));
    typed(&mut app, &ctx, "Name for SWCLK", "clk");
    let start = |app: &App, name: &str| {
        (app.tab.capture.as_ref().unwrap().viewer())
            .recording(|r| r.known(r.channel(name).unwrap()).unwrap().start())
    };
    // Its first rises come 377 ms after its start.
    let clk = start(&app, "SWCLK");
    let part = Some(clk + 4_520_000_000..clk + 4_600_000_000);
    let rises = lay((&mut app, &ctx), ("SWCLK", Edge::Rise), part, true);
    assert!(rises > 0);
    // It stands where the rows do, whose fields are gone meanwhile.
    let lays = |app: &mut App, show: Option<&str>| {
        let lays = app.tab.capture.as_mut().unwrap().lays();
        let was = lays.shown().map(str::to_owned);
        assert!(lays.show(show));
        quiet(app, &ctx);
        was
    };
    let shown = lays(&mut app, None);
    typed(&mut app, &ctx, "Align identify-swd.tickwave by", "2 ms");
    assert_eq!(shape(&app).align(0), 24_000_000);
    press(&mut app, &ctx, "Take SWDIO");
    lays(&mut app, shown.as_deref());
    press(&mut app, &ctx, "Save");
    run_until(&mut app, &ctx, SIZE, "the save", |app| {
        app.tab.capture.as_ref().unwrap().stage.saved().is_some()
    });
    settled(&mut app, &ctx, "the saved merge");
    let now = start(&app, "clk");
    let part = format!("{}..{}", now + 4_496_000_000, now + 4_576_000_000);
    let kept = laid(&mut app);
    let is = format!("clk:rise {part} on clk");
    assert!(
        kept.len() == 1 && kept[0].starts_with(&is),
        "{is}: {kept:?}"
    );
    assert!(!kept[0].contains("SWDIO"), "{kept:?}");
    assert!(counted(&mut app, &ctx) > 0);
    let nodes = quiet(&mut app, &ctx);
    let said = "It keeps your persistence views.";
    assert!(nodes.iter().any(|(l, _)| l.contains(said)), "{nodes:?}");
}

/// A merge's Save keeps the decoders on it, each reading its channels by the names Save gives them,
/// but one whose channel Save leaves out.
#[test]
fn a_merges_save_keeps_the_decoders_on_it() {
    let ctx = desktop_context();
    let (dir, mut app) = merging(&ctx);
    let to = dir.path().join("decoded.tickwave");
    crate::testing::set_save_to(&ctx, to.clone());
    typed(&mut app, &ctx, "Name for SWCLK", "clk");
    let clock = |channel: &str| {
        format!(
            "[[decode]]\nid = \"{channel}\"\ndecoder = \"clock\"\nversion = 1\ninputs = {{ clock = \"{channel}\" }}\n"
        )
    };
    let recipe = clock("SWCLK") + &clock("SWDIO");
    let recipe = escapement_tickwave_decode::recipe::Recipe::parse(&recipe).unwrap();
    (app.tab.capture.as_mut().unwrap()).decode_with(&ctx, recipe);
    press(&mut app, &ctx, "Take SWDIO");
    press(&mut app, &ctx, "Save");
    run_until(&mut app, &ctx, SIZE, "the save", |app| {
        app.tab.capture.as_ref().unwrap().stage.saved().is_some()
    });
    settled(&mut app, &ctx, "the saved merge");
    let capture = app.tab.capture.as_ref().unwrap();
    let (decode, ..) = capture.decoding().expect("the saved merge decodes");
    let tables = decode.recipe().to_tables();
    let read: Vec<_> = (tables.iter())
        .map(|t| (&*t.id, serde_json::to_value(&t.inputs).unwrap()))
        .collect();
    assert_eq!(read, [("SWCLK", serde_json::json!({ "clock": "clk" }))]);
    let said =
        "The recording holds 1 decoder from the merge. Left out: 1 decoder on channels not kept.";
    let nodes = quiet(&mut app, &ctx);
    assert!(nodes.iter().any(|(l, _)| l.contains(said)), "{nodes:?}");
    says_its_size(&mut app, &to);
}

/// A merge's Save over one of its recordings is refused in words, and they stay.
#[test]
fn a_merges_save_over_an_input_is_refused() {
    use super::saving::{names, problem};
    let ctx = desktop_context();
    let (dir, mut app) = merging(&ctx);
    let inputs = names(dir.path());
    let to = dir.path().join("energy.tickwave");
    let held = std::fs::read(&to).unwrap();
    crate::testing::set_save_to(&ctx, to.clone());
    press(&mut app, &ctx, "Save");
    run_until(&mut app, &ctx, SIZE, "the refusal", |app| {
        problem(app).is_some()
    });
    let said = "Choose another file to save to: energy.tickwave stays as it is.";
    assert_eq!(problem(&app).as_deref(), Some(said));
    assert!(std::fs::read(&to).unwrap() == held);
    assert_eq!(names(dir.path()), inputs);
}

/// A merge's Save cancelled once the merge is written puts nothing at the destination and leaves
/// nothing beside it.
#[test]
fn a_merges_save_cancelled_at_its_end_places_nothing() {
    use super::saving::names;
    let ctx = desktop_context();
    let (dir, app) = merging(&ctx);
    let inputs = names(dir.path());
    let capture = app.tab.capture.as_ref().unwrap();
    let merging = capture.stage.merging().unwrap();
    let to = dir.path().join("cancelled.tickwave");
    let settings = (capture.stage.shaping().unwrap())
        .merge_settings(merging, "cancelled".into())
        .unwrap();
    let plan = crate::save::MergePlan {
        inputs: merging.inputs.clone(),
        settings,
        first: None,
        decoders: Default::default(),
        opens: crate::carry::Opens::default(),
        destination: to.clone(),
    };
    let progress = crate::convert::Progress::new(&ctx);
    let cancelled = std::sync::atomic::AtomicBool::new(true);
    let saved = crate::save::Plan::Merge(plan).write(&progress, &cancelled);
    assert_eq!(saved.err().as_deref(), Some("the merge was stopped"));
    assert_eq!(names(dir.path()), inputs);
}

/// A merge's decode reads a trim where Save cuts it. A tick of SWCLK and SWDIO spans twelve merged
/// ones, and their first transfer needs both from 377,095,056 of their ticks, the one before its
/// first clock edge, at the latest. Kept from five merged ticks past that one, which Save rounds
/// back to it, the transfer is decoded; from seven past, which Save rounds on to the edge, it isn't.
#[test]
fn a_merges_decode_reads_a_trim_where_save_cuts_it() {
    let ctx = desktop_context();
    let (_dir, mut app) = merging(&ctx);
    let swd = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
               inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
    let recipe = escapement_tickwave_decode::recipe::Recipe::parse(swd).unwrap();
    let capture = app.tab.capture.as_mut().unwrap();
    capture.decode_with(&ctx, recipe);
    let first = "swd/transfer/377095057";
    assert!(decoded(&mut app, &ctx, first).is_ok());
    let (clk, dio) = (channel(&app, "SWCLK"), channel(&app, "SWDIO"));
    let n = app.tab.capture.as_ref().unwrap().starts();
    for (past, there) in [(5, true), (7, false)] {
        let list = app
            .tab
            .capture
            .as_mut()
            .unwrap()
            .stage
            .shaping_mut()
            .unwrap();
        for c in [clk, dio] {
            list.shape
                .set_keep(c, Some(377_095_056 * 12 + past..500_000_000 * 12));
        }
        let starts = n + 1 + usize::from(!there);
        started(&mut app, &ctx, starts);
        until(&mut app, &ctx, "the pass finished", |app| {
            let decoding = app.tab.capture.as_ref().unwrap().decoding();
            decoding.is_some_and(|(decode, ..)| match decode.progress() {
                Progress::Running(reached) => reached.iter().all(|r| r.finished.is_some()),
                _ => false,
            })
        });
        let found = decoded(&mut app, &ctx, first);
        assert_eq!(
            found.is_ok(),
            there,
            "kept from {past} merged ticks past: {found:?}"
        );
    }
}
