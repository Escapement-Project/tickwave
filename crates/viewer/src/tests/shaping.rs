//! A converted capture shaped at its rows, whose fields and the view edit one shape: a channel's
//! sheet takes its move and trim and shows those the view's grips and bars make, a channel not taken
//! keeps its row, a name typed names it, and the scissors beside the cursors trim every channel.
//!
//! swd50-cut ticks a nanosecond. Its analog channels hold 50,000 samples from tick 0, and
//! digital_4_0 is known to 11,031,886 (`tickwave info`).

use egui::accesskit;
use escapement_tickwave_egui::Progress;

use super::converting::{data, settled};
use super::*;
use crate::capture_words::ticks_of;
use crate::picture::Taken;
use crate::testing::asks_for_picture;

/// The scissors beside the cursors, in a capture being shaped.
const SCISSORS: &str = "Keep only A to B of every channel";

/// swd50-cut dropped on the window and converted.
fn shaped() -> (Context, App) {
    shaped_from("swd50-cut")
}

fn shaped_from(name: &str) -> (Context, App) {
    let ctx = desktop_context();
    let mut app = app(None);
    dropping(&mut app, &ctx, &[data().join("saleae").join(name)]);
    settled(&mut app, &ctx, name);
    assert!(
        app.tab
            .capture
            .as_ref()
            .is_some_and(|c| c.stage.shaping().is_some())
    );
    (ctx, app)
}

fn shape(app: &App) -> &escapement_tickwave_egui::ShapeState {
    &app.tab
        .capture
        .as_ref()
        .unwrap()
        .stage
        .shaping()
        .unwrap()
        .shape
}

/// The recording's channel named `name`.
fn channel(app: &App, name: &str) -> usize {
    let capture = app.tab.capture.as_ref().unwrap();
    (capture.viewer())
        .recording(|r| r.channels().iter().position(|c| c.name == name))
        .unwrap()
}

/// The frame's nodes, each with its role, words and place.
pub(super) fn nodes(app: &mut App, ctx: &Context) -> Vec<crate::testing::Node> {
    let out = frame(app, ctx, vec![], false, None);
    let nodes = crate::testing::nodes_of(&out);
    out.drop_without_applying_deltas();
    nodes
}

/// The node labelled `label`.
pub(super) fn node<'a>(nodes: &'a [crate::testing::Node], label: &str) -> &'a crate::testing::Node {
    (nodes.iter())
        .find(|n| n.label == label)
        .unwrap_or_else(|| {
            panic!(
                "{label} in {:?}",
                nodes.iter().map(|n| &n.label).collect::<Vec<_>>()
            )
        })
}

/// Hides each of `channels`, by the names shown, from its row's menu, or where it is hidden shows it
/// from `+ Row`.
pub(super) fn tick(app: &mut App, ctx: &Context, channels: &[&str]) {
    for name in channels {
        match right_click(app, ctx, name) {
            true => press(app, ctx, "Hide it"),
            false => {
                press(app, ctx, "+ Row");
                press(app, ctx, &format!("{name}, hidden now"));
            }
        }
    }
}

/// Opens the menu of the row of the channel shown as `name`, where it has one.
pub(super) fn right_click(app: &mut App, ctx: &Context, name: &str) -> bool {
    let (row, grip) = (format!("Move {name}"), format!("Move {name},"));
    // One that a merge's recording works out has its name alone.
    let is = |n: &crate::testing::Node| {
        let named = n.value == name && n.rect.left() < SIZE.x / 8.0 && n.rect.top() > 60.0;
        n.label == row || n.label.starts_with(&grip) || named
    };
    let Some(row) = place(app, ctx, is) else {
        return false;
    };
    let at = egui::pos2(SIZE.x / 2.0, row.center().y);
    for events in crate::testing::right_click(at) {
        frame(app, ctx, events, false, None).drop_without_applying_deltas();
    }
    true
}

/// Presses the capture's own name for a channel, at its row: its sheet drops down, or goes.
pub(super) fn press_own(app: &mut App, ctx: &Context, own: &str) {
    let at = place(app, ctx, |n| {
        n.role == accesskit::Role::Button && n.label == own
    });
    click(app, ctx, at.unwrap_or_else(|| panic!("{own}")).center());
    // It stands where its size, which its first frame gives, has room.
    for _ in 0..3 {
        quiet(app, ctx);
    }
}

/// Where the node lies that `is` finds, where there is one, once it lies still: the rows move with the
/// window's size, and as the shelf opens under them.
pub(super) fn place(
    app: &mut App,
    ctx: &Context,
    is: impl Fn(&crate::testing::Node) -> bool,
) -> Option<egui::Rect> {
    let mut last = None;
    loop {
        let now = nodes(app, ctx).iter().find(|n| is(n)).map(|n| n.rect);
        if now == last {
            return now;
        }
        last = now;
    }
}

/// The top of the node whose label starts `start`, where one shows.
fn top(nodes: &[(String, egui::Rect)], start: &str) -> Option<f32> {
    nodes
        .iter()
        .find(|(l, _)| l.starts_with(start))
        .map(|(_, r)| r.top())
}

pub(super) fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

/// `text` typed into the field labelled `label` in place of what it held, then Enter.
pub(super) fn type_into(app: &mut App, ctx: &Context, label: &str, text: &str) {
    typing(app, ctx, label, text);
    frame(app, ctx, vec![key(egui::Key::Enter)], false, None).drop_without_applying_deltas();
    quiet(app, ctx);
}

/// A click on the control labelled `label`, not on the words beside it that read the same.
pub(super) fn control(app: &mut App, ctx: &Context, label: &str) {
    let at = node(&nodes(app, ctx), label).rect.center();
    click(app, ctx, at);
    quiet(app, ctx);
}

/// `text` typed into the field labelled `label` in place of what it held, the field still focused.
pub(super) fn typing(app: &mut App, ctx: &Context, label: &str, text: &str) {
    control(app, ctx, label);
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
    for events in [vec![all], vec![typed]] {
        frame(app, ctx, events, false, None).drop_without_applying_deltas();
    }
}

/// Tab until the focus is on the node whose label starts `start`.
pub(super) fn focus(app: &mut App, ctx: &Context, start: &str) {
    focus_where(app, ctx, start, |l| l.starts_with(start));
}

/// Tab until the focus is on a node whose label `is` the one wanted, `what`, unless it is.
pub(super) fn focus_where(app: &mut App, ctx: &Context, what: &str, is: impl Fn(&str) -> bool) {
    if (nodes(app, ctx).iter()).any(|n| n.focused && is(&n.label)) {
        return;
    }
    for _ in 0..160 {
        let out = frame(app, ctx, vec![key(egui::Key::Tab)], false, None);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let focused = (update.nodes.iter())
            .find(|(id, _)| *id == update.focus)
            .and_then(|(_, n)| n.label().map(str::to_owned));
        out.drop_without_applying_deltas();
        if focused.is_some_and(|l| is(&l)) {
            return;
        }
    }
    panic!("{what} never focused");
}

/// Whether `said` is said, beside the capture's name or in its list, among whatever else.
fn says(app: &mut App, ctx: &Context, said: &str) -> bool {
    quiet(app, ctx).iter().any(|(l, _)| l.contains(said))
}

/// A channel's own name drops its sheet down and puts it away again, and no row moves for it. A move
/// and a trim typed there go into the view's shape, the trim held inside the channel's data, and the
/// fields show them as the shape has them. A time that reads as no time leaves the shape as it was,
/// marks its field and says why; one that reads clears that.
#[test]
fn a_channels_time_fields_take_its_move_and_trim() {
    let (ctx, mut app) = shaped();
    let analog = channel(&app, "analog_0");
    let rows = |nodes: &[crate::testing::Node]| -> Vec<(String, egui::Rect)> {
        let at_rows = ["Take ", "Name for ", "Unit for ", "Move analog_1,"];
        (nodes.iter())
            .filter(|n| at_rows.iter().any(|w| n.label.starts_with(w)))
            .map(|n| (n.label.clone(), n.rect))
            .collect()
    };
    let before = rows(&nodes(&mut app, &ctx));
    press_own(&mut app, &ctx, "analog_0");
    let after = nodes(&mut app, &ctx);
    assert_eq!(rows(&after), before, "the rows stay");
    for field in ["Move analog_0 by", "Keep analog_0 from", "Keep analog_0 to"] {
        assert_eq!(
            node(&after, field).value,
            "",
            "{field}: a move of none, all of it kept"
        );
    }
    let expanded = |app: &mut App| {
        let out = frame(app, &ctx, vec![], false, None);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let open = (update.nodes.iter())
            .filter(|(_, n)| n.role() == accesskit::Role::Button)
            .find(|(_, n)| n.label() == Some("analog_0"))
            .and_then(|(_, n)| n.is_expanded());
        out.drop_without_applying_deltas();
        open
    };
    assert_eq!(expanded(&mut app), Some(true));

    // As typed, a field changes nothing; Enter, or leaving it, does.
    typing(&mut app, &ctx, "Move analog_0 by", "12 parsecs");
    assert_eq!(shape(&app).offset(analog), 0);
    let said = "analog_0: a time is ticks, or a decimal with a unit, such as -40 ns or 1.2 ms.";
    assert!(!says(&mut app, &ctx, said));

    type_into(&mut app, &ctx, "Move analog_0 by", "-40 ns");
    assert_eq!(shape(&app).offset(analog), -40);
    let value = |app: &mut App, label: &str| node(&nodes(app, &ctx), label).value.clone();
    assert_eq!(value(&mut app, "Move analog_0 by"), "-40 ns");

    type_into(&mut app, &ctx, "Keep analog_0 from", "10 µs");
    assert_eq!(shape(&app).keep(analog), Some(10_000..50_000));
    assert_eq!(value(&mut app, "Keep analog_0 from"), "10.000 µs");
    assert_eq!(value(&mut app, "Keep analog_0 to"), "50.000 µs");
    assert_eq!(shape(&app).offset(analog), -40, "the move stays");

    type_into(&mut app, &ctx, "Keep analog_0 to", "12 parsecs");
    assert_eq!(shape(&app).keep(analog), Some(10_000..50_000));
    assert!(says(&mut app, &ctx, said));
    let invalid = |app: &mut App, label: &str| {
        let out = frame(app, &ctx, vec![], false, None);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let bad = (update.nodes.iter())
            .find(|(_, n)| n.label() == Some(label))
            .is_some_and(|(_, n)| n.invalid() == Some(accesskit::Invalid::True));
        out.drop_without_applying_deltas();
        bad
    };
    assert!(invalid(&mut app, "Keep analog_0 to"));
    assert!(!invalid(&mut app, "Keep analog_0 from"));

    // Before the data's start and past its end: all of it, so no trim.
    type_into(&mut app, &ctx, "Keep analog_0 to", "20 ms");
    type_into(&mut app, &ctx, "Keep analog_0 from", "-5");
    assert_eq!(shape(&app).keep(analog), None);
    assert!(!says(&mut app, &ctx, said));
    assert!(!invalid(&mut app, "Keep analog_0 to"));
    assert_eq!(value(&mut app, "Keep analog_0 from"), "");
    type_into(&mut app, &ctx, "Move analog_0 by", "0");
    assert_eq!(shape(&app).offset(analog), 0);
    assert_eq!(value(&mut app, "Move analog_0 by"), "", "a move of none");

    press_own(&mut app, &ctx, "analog_0");
    assert_eq!(expanded(&mut app), Some(false));
    let shut = nodes(&mut app, &ctx);
    assert!(!shut.iter().any(|n| n.label == "Move analog_0 by"));
    assert_eq!(rows(&shut), before);
}

/// Escape in a channel's sheet puts back a time that was typed and not taken, and what shuts it
/// otherwise takes it.
#[test]
fn a_time_typed_is_taken_as_its_sheet_shuts_but_for_escape() {
    let (ctx, mut app) = shaped();
    let analog = channel(&app, "analog_0");
    for (shuts, typed, taken) in [
        ("Escape", "-20", 0),
        ("the name", "-40", -40),
        ("another name", "-80", -80),
    ] {
        press_own(&mut app, &ctx, "analog_0");
        typing(&mut app, &ctx, "Move analog_0 by", typed);
        match shuts {
            "Escape" => {
                let escape = super::entries::tapped(egui::Key::Escape, egui::Modifiers::NONE);
                frame(&mut app, &ctx, escape, false, None).drop_without_applying_deltas();
            }
            "the name" => press_own(&mut app, &ctx, "analog_0"),
            _ => {
                press_own(&mut app, &ctx, "analog_1");
                press_own(&mut app, &ctx, "analog_1");
            }
        }
        let shut = nodes(&mut app, &ctx);
        assert!(
            !shut.iter().any(|n| n.label == "Move analog_0 by"),
            "{shuts}"
        );
        assert_eq!(shape(&app).offset(analog), taken, "{shuts}");
    }
}

/// The rows follow the view: a channel moved by its grip's keys shows its move in its sheet and at
/// its row, and a row moved up has its fields go with it.
#[test]
fn the_list_follows_the_view() {
    let (ctx, mut app) = shaped();
    let digital = channel(&app, "digital_4_0");
    press_own(&mut app, &ctx, "digital_4_0");
    focus(&mut app, &ctx, "Move digital_4_0,");
    for events in [vec![key(egui::Key::ArrowRight)], vec![]] {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    let moved = shape(&app).offset(digital);
    assert!(moved > 0, "{moved}");
    let shown = node(&nodes(&mut app, &ctx), "Move digital_4_0 by")
        .value
        .clone();
    let tb = (app.tab.capture.as_ref().unwrap().viewer()).recording(|r| r.timebase());
    assert_eq!(ticks_of(&shown, tb), Ok(Some(moved)), "{shown}");
    let capture = app.tab.capture.as_ref().unwrap();
    let said = capture.stage.shaping().unwrap().says();
    let said = said.iter().find(|s| s.channel == digital).unwrap();
    assert_eq!(
        said.words[0],
        escapement_tickwave_present::taking::moved_said(moved, tb)
    );

    let order = |app: &mut App| {
        let seen = quiet(app, &ctx);
        let list = [top(&seen, "Take analog_1"), top(&seen, "Take digital_4_0")];
        let view = [
            top(&seen, "Move analog_1,"),
            top(&seen, "Move digital_4_0,"),
        ];
        (list.map(Option::unwrap), view.map(Option::unwrap))
    };
    let (list, view) = order(&mut app);
    assert!(list[0] < list[1] && view[0] < view[1]);
    frame(&mut app, &ctx, vec![key(egui::Key::ArrowUp)], false, None)
        .drop_without_applying_deltas();
    // The rows slide to their places.
    for _ in 0..30 {
        quiet(&mut app, &ctx);
    }
    let (list, view) = order(&mut app);
    assert!(list[1] < list[0], "the fields: {list:?}");
    assert!(view[1] < view[0], "the view: {view:?}");
}

/// A channel not taken keeps its row, its fields and its grip, drawn in a paler ink, as Save leaves
/// it out; and naming one takes it. The tick over the rows takes every one, or none where all are,
/// and says how many.
#[test]
fn a_channel_not_taken_keeps_its_row() {
    let (ctx, mut app) = shaped();
    let every = ["analog_0", "analog_1", "digital_4_0"];
    let [a0, a1, d] = every.map(|c| channel(&app, c));
    let taken = |app: &App| {
        let list = app.tab.capture.as_ref().unwrap().stage.shaping().unwrap();
        [a0, a1, d].map(|c| list.taken(c) == Some(true))
    };
    let rows = |app: &mut App| {
        let seen = nodes(app, &ctx);
        let of = |c: &str| {
            let row = [format!("Take {c}"), format!("Name for {c}")];
            let grip = |n: &&crate::testing::Node| n.label.starts_with(&format!("Move {c},"));
            let grip = seen.iter().find(grip).unwrap().rect;
            (row.map(|l| node(&seen, &l).rect), grip)
        };
        every.map(of)
    };
    let before = rows(&mut app);
    assert_eq!(taken(&app), [true; 3]);
    press(&mut app, &ctx, "3 of 3 kept");
    assert_eq!(taken(&app), [false; 3]);
    assert_eq!(rows(&mut app), before);
    type_into(&mut app, &ctx, "Name for analog_1", "");
    assert_eq!(taken(&app), [false; 3], "an empty name is none");
    type_into(&mut app, &ctx, "Name for analog_1", "VDD");
    assert_eq!(taken(&app), [false, true, false]);
    press(&mut app, &ctx, "1 of 3 kept");
    assert_eq!(taken(&app), [true; 3], "the rest too");
    press(&mut app, &ctx, "Take analog_0");
    assert_eq!(taken(&app), [false, true, true]);
    node(&nodes(&mut app, &ctx), "2 of 3 kept");
    let order = app.tab.capture.as_ref().unwrap().trace_order();
    assert_eq!(order, [a0, a1], "both traces drawn");
}

/// Enter in a row's field puts the reader in the next channel's name with the whole of it to type
/// over, past a unit, and from the last one nowhere; Escape puts them back at the plot.
#[test]
fn enter_goes_to_the_next_name_and_escape_to_the_plot() {
    let (ctx, mut app) = shaped();
    let on = |app: &mut App| {
        let seen = nodes(app, &ctx);
        let on = seen.iter().find(|n| n.focused);
        on.map(|n| n.label.clone()).unwrap_or_default()
    };
    let entered = |app: &mut App, text: &str| {
        for events in [
            vec![egui::Event::Text(text.into())],
            vec![key(egui::Key::Enter)],
            vec![],
        ] {
            frame(app, &ctx, events, false, None).drop_without_applying_deltas();
        }
    };
    press(&mut app, &ctx, "Unit for analog_0");
    entered(&mut app, "mV");
    assert_eq!(on(&mut app), "Name for analog_1");
    entered(&mut app, "VDD");
    assert_eq!(on(&mut app), "Name for digital_4_0");
    entered(&mut app, "CLK");
    assert!(!on(&mut app).starts_with("Name for"));
    let list = app.tab.capture.as_ref().unwrap().stage.shaping().unwrap();
    let names: Vec<String> = list.names().into_iter().map(|(_, n)| n).collect();
    assert_eq!(names, ["VDD", "CLK"], "each typed over");
    press(&mut app, &ctx, "Name for analog_1");
    let escape = super::entries::tapped(egui::Key::Escape, egui::Modifiers::NONE);
    frame(&mut app, &ctx, escape, false, None).drop_without_applying_deltas();
    let at = on(&mut app);
    assert!(at.starts_with("Plot."), "{at}");
}

/// A name typed for a channel shows in the view as it is typed; emptied, the channel's own.
#[test]
fn a_name_typed_shows_in_the_view() {
    let (ctx, mut app) = shaped();
    type_into(&mut app, &ctx, "Name for analog_0", "VTREF");
    let seen = quiet(&mut app, &ctx);
    assert!(top(&seen, "Move VTREF").is_some(), "{seen:?}");
    assert_eq!(top(&seen, "Move analog_0"), None);
    type_into(&mut app, &ctx, "Name for analog_0", "");
    assert!(top(&quiet(&mut app, &ctx), "Move analog_0").is_some());
}

/// The frame that the window gives where a picture of what shows is asked for, and the picture.
fn pictured(app: &mut App, ctx: &Context) -> (egui::FullOutput, Taken) {
    app.tab.capture.as_mut().unwrap().picture.ask(ctx);
    let out = frame(app, ctx, vec![], false, None);
    let window = asks_for_picture(&out).expect("a picture asked for");
    out.drop_without_applying_deltas();
    let out = frame(app, ctx, vec![], false, None);
    window.complete(Arc::new(egui::ColorImage::default()));
    // As the next frame begins, before the app asks where it goes.
    let picture = &mut app.tab.capture.as_mut().unwrap().picture;
    picture.before(ctx, &mut egui::RawInput::default());
    (out, picture.take().expect("a picture"))
}

/// The SVG saved of what shows.
pub(super) fn svg(app: &mut App, ctx: &Context) -> String {
    let (out, taken) = pictured(app, ctx);
    out.drop_without_applying_deltas();
    taken.figure.unwrap().svg().unwrap()
}

/// The words that frame `out` wrote, and how far down each is.
fn written(out: egui::FullOutput) -> Vec<(String, i32)> {
    let texts = out.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) => {
            let y = t.visual_bounding_rect().center().y;
            Some((t.galley.text().replace('\u{a0}', " "), y.round() as i32))
        }
        _ => None,
    });
    let texts = texts.collect();
    out.drop_without_applying_deltas();
    texts
}

/// The rows under a channel left out lie under each other in a picture, which hasn't it, as tall as
/// the window has them, and in the window they are where they were. Nothing in the picture is there to
/// set the capture up with.
#[test]
fn a_picture_slides_no_row() {
    let (ctx, mut app) = shaped();
    press(&mut app, &ctx, "Take analog_0");
    let rows = |mut texts: Vec<(String, i32)>| {
        texts.retain(|(n, _)| ["analog_0", "analog_1", "digital_4_0"].contains(&&**n));
        texts
    };
    for _ in 0..30 {
        quiet(&mut app, &ctx);
    }
    let all = written(frame(&mut app, &ctx, vec![], false, None));
    let edits = |(says, _): &(String, i32)| says.contains(" edges") || says.contains(" kept");
    assert!(all.iter().any(edits), "{all:?}");
    let window = rows(all);
    let [_, above, under] = &window[..] else {
        panic!("{window:?}");
    };
    let (out, _) = pictured(&mut app, &ctx);
    let all = written(out);
    assert!(!all.iter().any(edits), "{all:?}");
    let picture = rows(all);
    let [of_above, of_under] = &picture[..] else {
        panic!("{picture:?}");
    };
    assert_eq!((&of_above.0, &of_under.0), (&above.0, &under.0));
    assert!(of_above.1 < above.1, "in the place of the one left out");
    assert_eq!(of_under.1 - of_above.1, under.1 - above.1, "as tall");
    let out = frame(&mut app, &ctx, vec![], false, None);
    assert_eq!(rows(written(out)), window);
}

/// A persistence view's rows are drawn a texel to a pixel, in a picture of a capture being set up as
/// in its window: over any other width a line one texel wide can fall between two pixels.
#[test]
fn a_picture_has_every_line_of_a_persistence_view() {
    let (ctx, mut app) = shaped();
    press(&mut app, &ctx, "persistence");
    until(&mut app, &ctx, "the fold", |app| {
        (app.tab.capture.as_ref().unwrap().folded()).is_some_and(|f| f.complete)
    });
    let drawn = |out: egui::FullOutput| -> Vec<(egui::TextureId, egui::Rect)> {
        // What isn't in the fonts' own is a trace.
        let traces = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => {
                Some((m.texture_id, m.calc_bounds()))
            }
            _ => None,
        });
        let drawn = traces.collect();
        out.drop_without_applying_deltas();
        drawn
    };
    let window = drawn(frame(&mut app, &ctx, vec![], false, None));
    assert!(!window.is_empty());
    let (out, _) = pictured(&mut app, &ctx);
    assert_eq!(drawn(out), window);
}

/// A picture of a persistence view says in words what the window has controls for, under the names
/// typed, with the key to its shades, and an SVG the same.
#[test]
fn a_picture_says_what_a_persistence_view_is_of() {
    let (ctx, mut app) = shaped_from("identify-swd");
    type_into(&mut app, &ctx, "Name for digital_3_0", "CLK");
    press(&mut app, &ctx, "persistence");
    until(&mut app, &ctx, "the fold", |app| {
        (app.tab.capture.as_ref().unwrap().folded()).is_some_and(|f| f.complete)
    });
    let is = "At every rise of CLK";
    let window = written(frame(&mut app, &ctx, vec![], false, None));
    let says = |all: &[(String, i32)], words: &str| all.iter().any(|(t, _)| t == words);
    assert!(says(&window, "every rise") && says(&window, "+ Row") && !says(&window, is));
    let (out, taken) = pictured(&mut app, &ctx);
    let picture = written(out);
    assert!(says(&picture, is) && says(&picture, "CLK"), "{picture:?}");
    assert!(!says(&picture, "every rise") && !says(&picture, "+ Row"));
    let count = |all: &[(String, i32)]| {
        let one = all
            .iter()
            .position(|(t, _)| t == "1")
            .unwrap_or_else(|| panic!("{all:?}"));
        [one - 1, one].map(|k| all[k].clone())
    };
    assert_eq!(count(&picture), count(&window), "the key as it was");
    let svg = taken.figure.unwrap().svg().unwrap();
    assert!(svg.contains(&format!(">{is}<")) && svg.contains(">CLK<"));
    assert!(svg.contains("share of ") && !svg.contains(">digital_3_0<"));
}

/// What a row says of its channel lies clear of its fields, set in under a decoder as at a row of its
/// own: the count of its edges without the word, or how far it is moved without its sign.
#[test]
fn what_a_row_says_is_never_cut_by_its_fields() {
    let (ctx, mut app) = shaped_from("identify-swd");
    // What a row says as its rows have come to rest, some frames after a decoder is put on.
    let comes = |app: &mut App, channel: &str, words: &str| {
        let t = std::time::Instant::now();
        loop {
            let fields = node(&nodes(app, &ctx), &format!("Name for {channel}")).rect;
            let out = frame(app, &ctx, vec![], false, None);
            let said: Vec<_> = (out.shapes.iter())
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .filter(|(_, r)| fields.y_range().contains(r.center().y))
                .filter(|(_, r)| (0.0..90.0).contains(&(r.right() - fields.right())))
                .collect();
            out.drop_without_applying_deltas();
            if let [(is, at)] = &said[..]
                && is == words
            {
                assert!(at.left() > fields.right(), "{words} is over its fields");
                return;
            }
            assert!(t.elapsed() < crate::testing::HANGS, "{words}: {said:?}");
        }
    };
    comes(&mut app, "digital_3_0", "15,286 edges");
    let swd = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
               inputs = { SWCLK = \"digital_3_0\", SWDIO = \"digital_3_1\" }\n";
    let recipe = escapement_tickwave_decode::recipe::Recipe::parse(swd).unwrap();
    (app.tab.capture.as_mut().unwrap()).decode_with(&ctx, recipe);
    comes(&mut app, "digital_3_0", "15,286");
    let c = channel(&app, "digital_3_2");
    let shaping = app.tab.capture.as_mut().unwrap().stage.shaping_mut();
    shaping.unwrap().shape.set_offset(c, 2857);
    comes(&mut app, "digital_3_2", "+2.857\u{a0}\u{b5}s");
}

/// The names' column has room for its widest name, which isn't the one with the most letters.
#[test]
fn a_name_of_few_wide_letters_shows_whole() {
    let (long, wide) = ("i".repeat(12), "W".repeat(8));
    let dir = tempfile::tempdir().unwrap();
    let vcd = dir.path().join("names.vcd");
    let vars = format!("$var wire 1 ! {long} $end\n$var wire 1 \" {wide} $end\n");
    let edges = "#0\n0!\n0\"\n#10\n1!\n1\"\n#20\n0!\n0\"\n";
    let whole = format!("$timescale 1 ns $end\n{vars}$enddefinitions $end\n{edges}");
    std::fs::write(&vcd, whole).unwrap();
    let ctx = desktop_context();
    let mut app = app(None);
    dropping(&mut app, &ctx, &[vcd]);
    settled(&mut app, &ctx, "names");
    let out = frame(&mut app, &ctx, vec![], false, None);
    let said: Vec<_> = (out.shapes.iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.galley.elided)),
            _ => None,
        })
        .collect();
    out.drop_without_applying_deltas();
    for name in [long, wide] {
        assert!(said.contains(&(name.clone(), false)), "{name} in {said:?}");
    }
}

/// An SVG of a capture not yet saved has the rows that Save writes: the names typed, and no row for a
/// channel left out, though the window has one.
#[test]
fn an_svg_has_the_capture_as_it_is_shaped() {
    let (ctx, mut app) = shaped();
    type_into(&mut app, &ctx, "Name for analog_0", "VTREF");
    press(&mut app, &ctx, "Take analog_1");
    quiet(&mut app, &ctx);
    let svg = svg(&mut app, &ctx);
    assert!(svg.contains(">VTREF<") && svg.contains(">digital_4_0<"));
    assert!(!svg.contains("analog_"), "the typed name, and one left out");
}

/// A right click on a row, or on the channel's own name at it, opens a menu: Rename… puts the reader
/// in its Name with the name there to type over, and the current opens its sheet with the channel
/// chosen, its shunt to type. "Hide it" takes the row away, and Save writes the channel all the same.
#[test]
fn a_right_click_on_a_row_does_what_the_list_does() {
    let (ctx, mut app) = shaped();
    let menu = |app: &mut App, row: &str| -> Vec<String> {
        let grip = nodes(app, &ctx);
        let grip = grip.iter().find(|n| n.label.starts_with(row)).unwrap().rect;
        let at = egui::pos2(SIZE.x / 2.0, grip.center().y);
        for events in crate::testing::right_click(at) {
            frame(app, &ctx, events, false, None).drop_without_applying_deltas();
        }
        let items = [
            "Rename…",
            "Work out a current from it…",
            "Fit its values to the window",
            "Hide it",
        ];
        let nodes = nodes(app, &ctx);
        let offered = |i: &&str| nodes.iter().any(|n| n.label == *i && !n.off);
        (items.into_iter().filter(offered))
            .map(str::to_owned)
            .collect()
    };
    let typed = |app: &mut App, text: &str| {
        frame(app, &ctx, vec![egui::Event::Text(text.into())], false, None)
            .drop_without_applying_deltas();
    };

    let offered = menu(&mut app, "Move analog_1,");
    assert_eq!(
        offered,
        [
            "Rename…",
            "Work out a current from it…",
            "Fit its values to the window",
            "Hide it"
        ]
    );
    press(&mut app, &ctx, "Rename…");
    quiet(&mut app, &ctx);
    typed(&mut app, "VBUS");
    let seen = quiet(&mut app, &ctx);
    assert!(top(&seen, "Move VBUS,").is_some(), "{seen:?}");
    assert_eq!(top(&seen, "Hide it"), None, "the menu closed");

    // A move from there is the list's too, which Save goes by.
    let bus = channel(&app, "analog_1");
    let place = |app: &App| {
        let shaping = app.tab.capture.as_ref().unwrap().stage.shaping();
        let order = shaping.unwrap().order();
        order.iter().position(|c| *c == bus).unwrap()
    };
    let was = place(&app);
    for (way, is) in [("Move up", was - 1), ("Move down", was)] {
        menu(&mut app, "Move VBUS,");
        press(&mut app, &ctx, way);
        assert_eq!(place(&app), is, "{way}");
        // The rows slide to their places.
        for _ in 0..30 {
            quiet(&mut app, &ctx);
        }
    }

    menu(&mut app, "Move VBUS,");
    press(&mut app, &ctx, "Work out a current from it…");
    quiet(&mut app, &ctx);
    quiet(&mut app, &ctx);
    typed(&mut app, "0.5");
    let seen = nodes(&mut app, &ctx);
    assert_eq!(node(&seen, "Shunt, Ω").value, "0.5");
    assert_eq!(node(&seen, "Sensor").value, "VBUS");

    assert_eq!(menu(&mut app, "Move digital_4_0,"), ["Rename…", "Hide it"]);
    press(&mut app, &ctx, "Hide it");
    let seen = quiet(&mut app, &ctx);
    assert_eq!(top(&seen, "Move digital_4_0,"), None);
    let taken = app.tab.capture.as_ref().unwrap().stage.shaping().unwrap();
    assert_eq!(taken.taken(channel(&app, "digital_4_0")), Some(true));

    press(&mut app, &ctx, "+ Row");
    press(&mut app, &ctx, "digital_4_0, hidden now");
    let seen = nodes(&mut app, &ctx);
    let own = seen.iter().find(|n| n.label == "digital_4_0").unwrap();
    for events in crate::testing::right_click(own.rect.center()) {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    press(&mut app, &ctx, "Hide it");
    let seen = quiet(&mut app, &ctx);
    assert_eq!(top(&seen, "Move digital_4_0,"), None);
}

/// Before Save, no row can go into one with another, by its sheet or its menu: there is no sidecar yet.
#[test]
fn a_capture_not_saved_has_no_rows_to_share() {
    let (ctx, mut app) = shaped();
    let sheet = |app: &mut App| press_own(app, &ctx, "analog_1");
    let menu = |app: &mut App| assert!(right_click(app, &ctx, "analog_1"));
    for (opens, has) in [
        (&sheet as &dyn Fn(&mut App), "Take analog_1"),
        (&menu, "Hide it"),
    ] {
        opens(&mut app);
        let nodes = nodes(&mut app, &ctx);
        let said: Vec<&str> = nodes.iter().map(|n| &*n.label).collect();
        assert!(said.contains(&has), "{said:?}");
        assert!(
            !said.iter().any(|l| l.contains("in one row with")),
            "{said:?}"
        );
        frame(&mut app, &ctx, vec![key(egui::Key::Escape)], false, None)
            .drop_without_applying_deltas();
    }
}

/// Before Save, the list A to B calls a channel by the name typed for it, as its row does: its own
/// may be another row's new one.
#[test]
fn the_list_a_to_b_has_the_names_the_rows_show() {
    let (ctx, mut app) = shaped();
    let list = app
        .tab
        .capture
        .as_mut()
        .unwrap()
        .stage
        .shaping_mut()
        .unwrap();
    let names = [("analog_0", "analog_1"), ("analog_1", "VDD")];
    list.take_as(&names.map(|(c, n)| (c.to_owned(), n.to_owned())));
    let plot = (quiet(&mut app, &ctx).into_iter())
        .find(|(l, _)| l.starts_with("Plot."))
        .unwrap()
        .1;
    click(&mut app, &ctx, plot.center());
    run_until(&mut app, &ctx, SIZE, "the cursor", |app| {
        app.tab.capture.as_ref().unwrap().placed()[0].is_some()
    });
    open_list(&mut app, List::Cursors);
    nodes(&mut app, &ctx);
    let mut rows = nodes(&mut app, &ctx);
    rows.retain(|n| n.role == egui::accesskit::Role::Row);
    let said: Vec<&str> = (rows.iter())
        .filter_map(|n| n.label.split(", ").next())
        .collect();
    assert_eq!(said[..2], ["analog_1", "VDD"], "{said:?}");
}

/// The scissors beside the cursors have every channel keep A to B where the view draws it, a moved
/// channel's moved with it, and its sheet shows it.
#[test]
fn the_scissors_trim_every_channel_to_a_to_b() {
    let (ctx, mut app) = shaped();
    press_own(&mut app, &ctx, "analog_1");
    type_into(&mut app, &ctx, "Move analog_1 by", "-40");
    let capture = app.tab.capture.as_mut().unwrap();
    capture.set_window(0..50_000);
    capture.place_cursors([20_000, 10_000]);
    press(&mut app, &ctx, SCISSORS);
    let [a0, a1, d] = ["analog_0", "analog_1", "digital_4_0"].map(|c| channel(&app, c));
    assert_eq!(shape(&app).keep(a0), Some(10_000..20_000));
    assert_eq!(shape(&app).keep(a1), Some(10_040..20_040), "moved with it");
    assert_eq!(shape(&app).keep(d), Some(10_000..20_000));
    let seen = nodes(&mut app, &ctx);
    assert_eq!(node(&seen, "Keep analog_1 from").value, "10.040 µs");
    assert_eq!(node(&seen, "Keep analog_1 to").value, "20.040 µs");
    // Beside Save, how much of the capture that leaves, in the place of its size.
    let beside = |seen: &[crate::testing::Node]| {
        let mut said = seen.iter().map(|n| n.value.clone());
        said.find(|v| v.starts_with("Save writes "))
    };
    let of = beside(&seen).expect("how much Save writes");
    assert!(of.starts_with("Save writes 10.000 µs of "), "{of}");

    // The menu between the cursors has the same entry.
    for (words, kept) in [
        ("Put back what each channel kept", None),
        (SCISSORS, Some(10_000..20_000)),
    ] {
        let seen = quiet(&mut app, &ctx);
        let on = |name: &str| (seen.iter()).find(|(l, _)| l.starts_with(name)).unwrap().1;
        let across = f32::midpoint(on("Cursor A").center().x, on("Cursor B").center().x);
        for events in crate::testing::right_click(egui::pos2(across, on("Plot.").center().y)) {
            frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
        }
        let entries = quiet(&mut app, &ctx);
        // Beside the button of the same name.
        let entry = (entries.iter())
            .find(|(l, r)| l == words && r.center().distance(on(words).center()) > 1.0)
            .unwrap_or_else(|| panic!("{words} in {entries:?}"));
        click(&mut app, &ctx, entry.1.center());
        quiet(&mut app, &ctx);
        assert_eq!(shape(&app).keep(d), kept, "{words}");
    }

    // Past the analog channels' 50,000 samples: their last tick.
    app.tab
        .capture
        .as_mut()
        .unwrap()
        .place_cursors([2_000_000, 3_000_000]);
    press(&mut app, &ctx, SCISSORS);
    assert_eq!(shape(&app).keep(a0), Some(49_999..50_000));
    assert_eq!(shape(&app).keep(a1), Some(49_999..50_000));
    assert_eq!(shape(&app).keep(d), Some(2_000_000..3_000_000));
}

/// While a capture is shaped, Open annotations from a file… is off, and a sidecar dropped alone is refused at
/// once in its words, the capture changed or not, which stays as it was: no ask comes first. Nor
/// for files that can't open at all, which have a tab of their own to say so.
#[test]
fn a_shaped_capture_takes_no_sidecar() {
    use crate::capture::CAPTURE_SIDECAR;
    use crate::files::NOTHING_HERE;
    let (ctx, mut app) = shaped();
    let clk = channel(&app, "digital_4_0");
    let shaping = app
        .tab
        .capture
        .as_mut()
        .unwrap()
        .stage
        .shaping_mut()
        .unwrap();
    shaping.shape.set_offset(clk, 1000);
    assert!(
        app.tab.capture.as_ref().unwrap().unsaved(),
        "a change to lose"
    );
    press_name(&mut app, &ctx);
    let entries = nodes(&mut app, &ctx);
    node(&entries, "Take names and decoders from a recording…");
    let annotations = "Open annotations from a file…";
    assert!(entries.iter().all(|n| n.label != annotations));
    press_name(&mut app, &ctx);
    let dir = tempfile::tempdir().unwrap();
    let notes = dir.path().join("notes.annotations.toml");
    std::fs::write(&notes, "format = \"tickwave-annotations/1\"\n").unwrap();
    let other = dir.path().join("notes.txt");
    std::fs::write(&other, "words\n").unwrap();
    for (dropped, said, tab) in [(&notes, CAPTURE_SIDECAR, 0), (&other, NOTHING_HERE, 1)] {
        frame(&mut app, &ctx, vec![], false, Some(dropped)).drop_without_applying_deltas();
        quiet(&mut app, &ctx);
        assert!(app.tab.leaving.is_none(), "no ask for {dropped:?}");
        assert_eq!(app.behind.place(), tab);
        assert_eq!(app.tab.error.as_deref(), Some(said.english()));
        app.tabs_do(&ctx, Do::Show(0));
        let capture = app.tab.capture.as_ref().unwrap();
        assert!(capture.stage.shaping().is_some(), "the capture stays");
        assert!(capture.unsaved(), "as it was");
    }
}

/// What the shelf says where a move leaves no item where the one selected was.
const GONE: &str = "The change leaves no such item here.";

/// identify-swd's Saleae export dropped and converted, SWD decoding it: SWCLK is digital_3_0 and
/// SWDIO digital_3_1 in the capture, which keeps the export's names.
pub(super) fn decoding_swd(ctx: &Context) -> App {
    let mut app = app(None);
    dropping(&mut app, ctx, &[data().join("saleae/identify-swd")]);
    settled(&mut app, ctx, "identify-swd");
    app.tab.capture.as_mut().unwrap().decode_with(ctx, swd());
    app
}

/// SWD over the channels identify-swd's export names.
fn swd() -> escapement_tickwave_decode::recipe::Recipe {
    let swd = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
               inputs = { SWCLK = \"digital_3_0\", SWDIO = \"digital_3_1\" }\n";
    escapement_tickwave_decode::recipe::Recipe::parse(swd).unwrap()
}

/// The process ends with the app, so a capture's spool file goes before it does, though a thread
/// still holds what it reads: a converted capture's, a merge's and its recordings', that of the
/// capture a Save was made from, and an address's file sent whole.
#[test]
fn closing_the_app_leaves_no_spool() {
    use crate::http::tests::{Reply, head, serve};
    let ctx = desktop_context();
    let gone = |app: App, held: source::Source, what: &str| {
        let spool = held.spool().expect(what);
        assert!(spool.exists(), "{what}");
        drop(app);
        assert!(!spool.exists(), "{what}");
    };
    let mut app = decoding_swd(&ctx);
    quiet(&mut app, &ctx);
    let held = app.tab.capture.as_ref().unwrap().source.clone();
    gone(app, held, "converted");

    let mut app = decoding_swd(&ctx);
    let other = crate::testing::fixtures().join("energy.tickwave");
    app.tab.add(&mut app.shared, &ctx, vec![other], None);
    settled(&mut app, &ctx, "the merge");
    let capture = app.tab.capture.as_ref().unwrap();
    let held = capture.source.clone();
    let input = capture.merged_so_far().remove(0).source;
    gone(app, held, "a merge");
    assert!(!input.spool().unwrap().exists(), "its first recording's");

    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("saved.tickwave");
    let mut app = decoding_swd(&ctx);
    crate::testing::set_save_to(&ctx, to.clone());
    press(&mut app, &ctx, "Save");
    super::saving::saved(&mut app, &ctx);
    let Stage::Saved(saved) = &app.tab.capture.as_ref().unwrap().stage else {
        panic!("saved");
    };
    let held = saved.again.source.clone();
    gone(app, held, "saved");
    assert!(to.exists(), "what Save wrote stays");

    let file = crate::testing::fixture_bytes("energy.tickwave");
    let server = serve(move |_| Reply::Answer {
        head: head("200 OK", &[("Content-Length", file.len().to_string())]),
        body: file.clone(),
    });
    let spools = tempfile::tempdir().unwrap();
    let mut app = super::app(None);
    app.shared.spools = spools.path().to_owned();
    let url = server.url("/f/energy.tickwave");
    app.tab
        .open_address(&mut app.shared, &ctx, url, None, OpenAt::default());
    settled(&mut app, &ctx, "the address");
    let held = app.tab.capture.as_ref().unwrap().source.clone();
    gone(app, held, "an address's");
}

/// Where the span starts that the decode gives the item `citation` names, selected, once it
/// finds it; why not where it refused.
pub(super) fn decoded(app: &mut App, ctx: &Context, citation: &str) -> Result<i64, String> {
    let t = std::time::Instant::now();
    loop {
        quiet(app, ctx);
        match app.tab.capture.as_mut().unwrap().decoded_span(citation) {
            Ok(Some(span)) => return Ok(span.start),
            Ok(None) => {}
            Err(why) => return Err(why),
        }
        assert!(
            t.elapsed() < std::time::Duration::from_secs(20),
            "{citation}"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// Frames until the decode has started `n` times.
pub(super) fn started(app: &mut App, ctx: &Context, n: usize) {
    until(app, ctx, "the decode started again", |app| {
        app.tab.capture.as_ref().unwrap().starts() == n
    });
}

/// The time of what is selected and how many channels are kept share a line, and neither is written over
/// the other.
#[test]
fn an_items_time_leaves_room_for_how_many_are_kept() {
    let ctx = desktop_context();
    let mut app = decoding_swd(&ctx);
    decoded(&mut app, &ctx, "swd/transfer/377095057").unwrap();
    let nodes = comes(&mut app, &ctx, "3 of 3 kept");
    let kept = nodes.iter().find(|(l, _)| l == "3 of 3 kept").unwrap().1;
    let t = std::time::Instant::now();
    let (line, time) = loop {
        let out = frame(&mut app, &ctx, vec![], false, None);
        let mut line = Vec::new();
        for shape in &out.shapes {
            let mut each = |s: &egui::Shape| {
                let at = s.visual_bounding_rect();
                if let egui::Shape::Text(t) = s
                    && at.y_range().contains(kept.center().y)
                    && at.right() < 310.0
                {
                    line.push((t.galley.text().to_owned(), at));
                }
            };
            match &shape.shape {
                egui::Shape::Vec(all) => all.iter().for_each(&mut each),
                one => each(one),
            }
        }
        out.drop_without_applying_deltas();
        // It comes with the item, which is still being read.
        if let Some(&(_, at)) = line.iter().find(|(t, _)| t.starts_with("377.09")) {
            break (line, at);
        }
        assert!(t.elapsed() < std::time::Duration::from_secs(20), "{line:?}");
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    assert!(time.left() > kept.right(), "{line:?} {kept:?}");
    let over = |(t, at): &&(String, egui::Rect)| t != "3 of 3 kept" && at.left() < kept.right();
    assert_eq!(line.iter().find(over), None);
}

/// Decoders on a shaped capture read it as the plot does, the moves testdata/view/decode-moved.json
/// holds to Save's recording: as recorded, SWD's first transfer at 377,095,057; both channels
/// 1000 later, it is 1000 later and its citation follows its tick; SWCLK alone 1000 later, the
/// first item is the one Save's recording decodes, a transfer at 377,141,060. Each citation selects
/// a span starting the same way before its item's tick, and the item selected goes as its tick
/// moves. Moved, what the sheet says of the decode record is as unmoved. A time typed starts
/// the decode again as it lands. A name typed for SWCLK at its row renames nothing the decode
/// reads, which takes the moves by channel index: the move stays, and the decode doesn't start
/// again.
#[test]
fn decoders_read_the_capture_moved_as_the_plot_does() {
    let ctx = desktop_context();
    let mut app = decoding_swd(&ctx);
    // The span a citation selects starts a little before its item's tick, the same way each time.
    let lead = 377_095_057 - decoded(&mut app, &ctx, "swd/transfer/377095057").unwrap();
    let at = |tick: i64| Ok(tick - lead);
    let (clk, dio) = (channel(&app, "digital_3_0"), channel(&app, "digital_3_1"));
    let offset = |app: &mut App, c: usize, d: i64| {
        let shaping = app
            .tab
            .capture
            .as_mut()
            .unwrap()
            .stage
            .shaping_mut()
            .unwrap();
        shaping.shape.set_offset(c, d);
    };
    let n = app.tab.capture.as_ref().unwrap().starts();
    offset(&mut app, clk, 1000);
    offset(&mut app, dio, 1000);
    started(&mut app, &ctx, n + 1);
    // The item selected, at its tick unmoved, is gone, and the shelf says so.
    until(&mut app, &ctx, "the selection read again", |app| {
        let decoding = app.tab.capture.as_ref().unwrap().decoding();
        decoding.is_some_and(|(_, state, _)| state.chosen.selected.is_none())
    });
    assert!(quiet(&mut app, &ctx).iter().any(|(l, _)| l == GONE));
    assert_eq!(
        decoded(&mut app, &ctx, "swd/transfer/377096057"),
        at(377_096_057)
    );
    // A time typed lands on Enter, not as it is typed.
    press_own(&mut app, &ctx, "digital_3_1");
    typing(&mut app, &ctx, "Move digital_3_1 by", "0");
    for _ in 0..4 {
        quiet(&mut app, &ctx);
    }
    assert_eq!(
        app.tab.capture.as_ref().unwrap().starts(),
        n + 1,
        "as typed"
    );
    type_into(&mut app, &ctx, "Move digital_3_1 by", "0");
    assert_eq!(shape(&app).offset(dio), 0);
    started(&mut app, &ctx, n + 2);
    assert_eq!(
        decoded(&mut app, &ctx, "swd/transfer/377141060"),
        at(377_141_060)
    );
    // "Decoded from the start, as ...", or "Decoding from the start, 72 %, as ..." while it runs.
    let own =
        |l: &str| l.starts_with("Decod") && l.ends_with("as the recording has no decode record");
    let line = (app.tab.capture.as_ref()).and_then(|c| c.decoded_from());
    assert!(line.as_ref().is_some_and(|l| own(&l.said)), "moved");
    type_into(&mut app, &ctx, "Name for digital_3_0", "CLK");
    for _ in 0..4 {
        quiet(&mut app, &ctx);
    }
    assert_eq!(
        app.tab.capture.as_ref().unwrap().starts(),
        n + 2,
        "renamed, not started again"
    );
    assert_eq!(shape(&app).offset(clk), 1000);
    assert_eq!(
        decoded(&mut app, &ctx, "swd/transfer/377141060"),
        at(377_141_060)
    );
}

/// A move starts the decode again in place: the shelf keeps the item selected, and the decoders
/// stay as the reader has them and as they were bound. digital_3_2, which SWD doesn't read, is
/// moved, so the item stays where it was.
#[test]
fn a_move_restart_keeps_the_item_and_the_started_recipe() {
    let ctx = desktop_context();
    let mut app = decoding_swd(&ctx);
    let first = decoded(&mut app, &ctx, "swd/transfer/377095057");
    assert!(first.is_ok(), "{first:?}");
    let capture = app.tab.capture.as_ref().unwrap();
    let (decode, state, recipe) = capture.decoding().unwrap();
    let (selected, recipes, n) = (
        state.chosen.selected,
        (decode.recipe(), recipe.clone()),
        capture.starts(),
    );
    assert!(selected.is_some());
    let other = channel(&app, "digital_3_2");
    let shaping = app
        .tab
        .capture
        .as_mut()
        .unwrap()
        .stage
        .shaping_mut()
        .unwrap();
    shaping.shape.set_offset(other, 500);
    started(&mut app, &ctx, n + 1);
    // Until the decode bound again has finished its pass, by when it has read the selection
    // again, and a frame more.
    until(&mut app, &ctx, "the pass finished", |app| {
        let decoding = app.tab.capture.as_ref().unwrap().decoding();
        decoding.is_some_and(|(decode, ..)| match decode.progress() {
            Progress::Running(reached) => reached.iter().all(|r| r.finished.is_some()),
            _ => false,
        })
    });
    for _ in 0..2 {
        assert!(!quiet(&mut app, &ctx).iter().any(|(l, _)| l == GONE));
    }
    let (decode, state, recipe) = app.tab.capture.as_ref().unwrap().decoding().unwrap();
    let shown = decode.selected(state).map(|s| s.citation);
    assert_eq!(
        shown.as_deref(),
        Some("swd/transfer/377095057"),
        "the item shown still"
    );
    assert_eq!(state.chosen.selected, selected);
    assert_eq!((decode.recipe(), recipe.clone()), recipes);
    assert_eq!(decoded(&mut app, &ctx, "swd/transfer/377095057"), first);
}

/// A drag of a grip moves the plot's channel every frame and starts the decode again once, at its
/// let-go, with the move it ends at.
#[test]
fn a_drag_starts_the_decode_again_once_at_its_let_go() {
    let ctx = desktop_context();
    let mut app = decoding_swd(&ctx);
    let first = decoded(&mut app, &ctx, "swd/transfer/377095057");
    assert!(first.is_ok(), "{first:?}");
    let n = app.tab.capture.as_ref().unwrap().starts();
    let clk = channel(&app, "digital_3_0");
    let grip = (nodes(&mut app, &ctx).into_iter())
        .find(|n| n.label.starts_with("Move digital_3_0,"))
        .unwrap()
        .rect
        .center();
    let button = |at, pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let mut events = vec![
        vec![egui::Event::PointerMoved(grip)],
        vec![button(grip, true)],
    ];
    events.extend((1..=12).map(|k| {
        vec![egui::Event::PointerMoved(
            grip + egui::vec2(k as f32 * 5.0, 0.0),
        )]
    }));
    let mut moves = Vec::new();
    for e in events {
        frame(&mut app, &ctx, e, false, None).drop_without_applying_deltas();
        moves.push(shape(&app).offset(clk));
        assert_eq!(
            app.tab.capture.as_ref().unwrap().starts(),
            n,
            "while the drag holds"
        );
    }
    moves.dedup();
    assert!(moves.len() > 3, "the plot follows the drag: {moves:?}");
    let end = grip + egui::vec2(60.0, 0.0);
    frame(&mut app, &ctx, vec![button(end, false)], false, None).drop_without_applying_deltas();
    started(&mut app, &ctx, n + 1);
    for _ in 0..8 {
        quiet(&mut app, &ctx);
    }
    assert_eq!(app.tab.capture.as_ref().unwrap().starts(), n + 1, "once");
    assert_eq!(shape(&app).offset(clk), *moves.last().unwrap());
}

/// A grip's arrow key held moves the plot's channel at each repeat and starts the decode again
/// once, at its release, with the move it ends at.
#[test]
fn a_held_key_starts_the_decode_again_once_at_its_release() {
    let ctx = desktop_context();
    let mut app = decoding_swd(&ctx);
    assert!(decoded(&mut app, &ctx, "swd/transfer/377095057").is_ok());
    let clk = channel(&app, "digital_3_0");
    focus(&mut app, &ctx, "Move digital_3_0,");
    let n = app.tab.capture.as_ref().unwrap().starts();
    let arrow = |pressed, repeat| egui::Event::Key {
        key: egui::Key::ArrowRight,
        physical_key: None,
        pressed,
        repeat,
        modifiers: egui::Modifiers::NONE,
    };
    let mut moves = Vec::new();
    for repeat in [false, true, true, true] {
        frame(&mut app, &ctx, vec![arrow(true, repeat)], false, None)
            .drop_without_applying_deltas();
        moves.push(shape(&app).offset(clk));
        assert_eq!(
            app.tab.capture.as_ref().unwrap().starts(),
            n,
            "while it is held"
        );
    }
    moves.dedup();
    assert_eq!(moves.len(), 4, "each repeat moves the plot: {moves:?}");
    frame(&mut app, &ctx, vec![arrow(false, false)], false, None).drop_without_applying_deltas();
    started(&mut app, &ctx, n + 1);
    for _ in 0..8 {
        quiet(&mut app, &ctx);
    }
    assert_eq!(app.tab.capture.as_ref().unwrap().starts(), n + 1, "once");
    assert_eq!(shape(&app).offset(clk), moves[3]);
}

/// Frames until the item selected is gone, which the shelf says.
fn gone(app: &mut App, ctx: &Context) {
    until(app, ctx, "the selection read again", |app| {
        let decoding = app.tab.capture.as_ref().unwrap().decoding();
        decoding.is_some_and(|(_, state, _)| state.chosen.selected.is_none())
    });
    assert!(quiet(app, ctx).iter().any(|(l, _)| l == GONE));
}

/// Decoders on a shaped capture read each channel over what its trim keeps, as
/// testdata/view/decode-moved.json holds them to Save's recording: SWCLK kept from inside the first
/// transfers, typed in its sheet, the first item is the one at 377,230,978, and the transfer selected
/// before it goes; the time emptied, it is back; and every channel trimmed to A to B from there
/// on, gone again. Each starts the decode once.
#[test]
fn decoders_read_the_capture_trimmed_as_save_writes_it() {
    let ctx = desktop_context();
    let mut app = decoding_swd(&ctx);
    let (first, kept) = ("swd/transfer/377095057", "swd/transfer/377230978");
    assert!(decoded(&mut app, &ctx, first).is_ok());
    let clk = channel(&app, "digital_3_0");
    let n = app.tab.capture.as_ref().unwrap().starts();
    press_own(&mut app, &ctx, "digital_3_0");
    type_into(&mut app, &ctx, "Keep digital_3_0 from", "377.145057 ms");
    let end = shape(&app).keep(clk).unwrap().end;
    assert_eq!(shape(&app).keep(clk), Some(377_145_057..end));
    started(&mut app, &ctx, n + 1);
    gone(&mut app, &ctx);
    node(&nodes(&mut app, &ctx), "Keep digital_3_0 from");
    assert!(decoded(&mut app, &ctx, kept).is_ok());
    node(&nodes(&mut app, &ctx), "Keep digital_3_0 from");
    type_into(&mut app, &ctx, "Keep digital_3_0 from", "");
    assert_eq!(shape(&app).keep(clk), None);
    started(&mut app, &ctx, n + 2);
    assert!(decoded(&mut app, &ctx, first).is_ok());
    let capture = app.tab.capture.as_mut().unwrap();
    capture.place_cursors([377_145_057, 400_000_000]);
    press(&mut app, &ctx, SCISSORS);
    started(&mut app, &ctx, n + 3);
    gone(&mut app, &ctx);
    assert!(decoded(&mut app, &ctx, kept).is_ok());
    for _ in 0..8 {
        quiet(&mut app, &ctx);
    }
    assert_eq!(
        app.tab.capture.as_ref().unwrap().starts(),
        n + 3,
        "once each"
    );
}

/// Frames of `events` on a capture whose decode has started `n` times and starts no more while they
/// last: digital_3_0's kept span after each.
fn trimming(
    app: &mut App,
    ctx: &Context,
    n: usize,
    events: Vec<Vec<egui::Event>>,
) -> Vec<Option<std::ops::Range<i64>>> {
    let clk = channel(app, "digital_3_0");
    let mut kept = Vec::new();
    for e in events {
        frame(app, ctx, e, false, None).drop_without_applying_deltas();
        kept.push(shape(app).keep(clk));
        assert_eq!(
            app.tab.capture.as_ref().unwrap().starts(),
            n,
            "while it is held"
        );
    }
    kept.dedup();
    kept
}

/// Escape takes back the trim a bar just made, and the time in the channel's sheet with it.
#[test]
fn escape_takes_back_the_trim_just_made() {
    const BAR: &str = "Start of what is kept of digital_4_0";
    let (ctx, mut app) = shaped();
    let c = channel(&app, "digital_4_0");
    press_own(&mut app, &ctx, "digital_4_0");
    quiet(&mut app, &ctx);
    let bar = node(&nodes(&mut app, &ctx), BAR).rect.center();
    let button = |at, pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let to = bar + egui::vec2(80.0, 0.0);
    for events in [
        vec![egui::Event::PointerMoved(bar)],
        vec![button(bar, true)],
        vec![egui::Event::PointerMoved(to)],
        vec![button(to, false)],
    ] {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    assert!(shape(&app).keep(c).is_some());
    let escape = super::entries::tapped(egui::Key::Escape, egui::Modifiers::NONE);
    frame(&mut app, &ctx, escape, false, None).drop_without_applying_deltas();
    quiet(&mut app, &ctx);
    assert_eq!(shape(&app).keep(c), None);
}

/// A trim bar's drag starts the decode again once, at its let-go, and its keys held once, at their
/// release: an arrow key, whose repeats trim on, an item the trim keeps staying selected; and Home,
/// which keeps the start again and so takes the bar out of the window, and the focus with it.
#[test]
fn a_trim_bar_starts_the_decode_again_once_let_go() {
    const BAR: &str = "Start of what is kept of digital_3_0";
    let ctx = desktop_context();
    let mut app = decoding_swd(&ctx);
    let kept = "swd/transfer/377230978";
    let clk = channel(&app, "digital_3_0");
    press_own(&mut app, &ctx, "digital_3_0");
    let n = app.tab.capture.as_ref().unwrap().starts();
    let end = 523_583_070;
    let shaping = app
        .tab
        .capture
        .as_mut()
        .unwrap()
        .stage
        .shaping_mut()
        .unwrap();
    shaping.shape.set_keep(clk, Some(377_050_000..end));
    started(&mut app, &ctx, n + 1);
    assert!(decoded(&mut app, &ctx, kept).is_ok());
    let window = |app: &mut App| {
        let capture = app.tab.capture.as_mut().unwrap();
        capture.set_window(377_000_000..377_300_000);
        quiet(app, &ctx);
    };
    window(&mut app);
    let bar = node(&nodes(&mut app, &ctx), BAR).rect.center();
    let button = |at, pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let at = |k: f32| bar + egui::vec2(k * 8.0, 0.0);
    let mut drag = vec![
        vec![egui::Event::PointerMoved(bar)],
        vec![button(bar, true)],
    ];
    drag.extend((1..=6).map(|k| vec![egui::Event::PointerMoved(at(k as f32))]));
    let seen = trimming(&mut app, &ctx, n + 1, drag);
    assert!(seen.len() > 3, "the bar follows the drag: {seen:?}");
    frame(&mut app, &ctx, vec![button(at(6.0), false)], false, None).drop_without_applying_deltas();
    started(&mut app, &ctx, n + 2);
    // The arrow held.
    assert!(decoded(&mut app, &ctx, kept).is_ok());
    window(&mut app);
    focus(&mut app, &ctx, BAR);
    let held = |key, pressed, repeat| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat,
        modifiers: egui::Modifiers::NONE,
    };
    let right = |repeat| vec![held(egui::Key::ArrowRight, true, repeat)];
    let repeats = vec![right(false), right(true), right(true), right(true)];
    let seen = trimming(&mut app, &ctx, n + 2, repeats);
    assert_eq!(seen.len(), 4, "each repeat trims on: {seen:?}");
    let up = |key| vec![held(key, false, false)];
    frame(&mut app, &ctx, up(egui::Key::ArrowRight), false, None).drop_without_applying_deltas();
    started(&mut app, &ctx, n + 3);
    assert_eq!(shape(&app).keep(clk), seen[3]);
    assert!(decoded(&mut app, &ctx, kept).is_ok());
    let shown = |app: &App| {
        let (decode, state, _) = app.tab.capture.as_ref().unwrap().decoding().unwrap();
        decode.selected(state).map(|s| s.citation)
    };
    assert_eq!(
        shown(&app).as_deref(),
        Some(kept),
        "kept, so selected still"
    );
    // Home held.
    window(&mut app);
    focus(&mut app, &ctx, BAR);
    let home = vec![vec![held(egui::Key::Home, true, false)], vec![], vec![]];
    assert_eq!(trimming(&mut app, &ctx, n + 3, home), [None]);
    let bars = nodes(&mut app, &ctx);
    assert!(!bars.iter().any(|b| b.label == BAR), "out of the window");
    assert_eq!(
        app.tab.capture.as_ref().unwrap().starts(),
        n + 3,
        "held still"
    );
    frame(&mut app, &ctx, up(egui::Key::Home), false, None).drop_without_applying_deltas();
    started(&mut app, &ctx, n + 4);
    assert!(decoded(&mut app, &ctx, "swd/transfer/377095057").is_ok());
    for _ in 0..8 {
        quiet(&mut app, &ctx);
    }
    assert_eq!(
        app.tab.capture.as_ref().unwrap().starts(),
        n + 4,
        "once each"
    );
}

/// A page can't be given an item of a capture that isn't saved as a recording: Copy for a page is
/// off, and the rest of the item's menu isn't.
#[test]
fn a_captures_item_is_for_no_page() {
    let ctx = desktop_context();
    let mut app = decoding_swd(&ctx);
    decoded(&mut app, &ctx, "swd/transfer/377095057").unwrap();
    (app.tab.capture.as_mut().unwrap()).set_window(377_100_000..377_135_000);
    // A frame asks for the window; before it, nothing is under way.
    quiet(&mut app, &ctx);
    until(&mut app, &ctx, "the window's items", |app| {
        !app.tab.capture.as_ref().unwrap().viewer_busy()
    });
    let nodes = quiet(&mut app, &ctx);
    let named = |starts: &str| {
        let found = nodes.iter().find(|(l, _)| l.starts_with(starts));
        found.unwrap_or_else(|| panic!("{starts} in {nodes:?}")).1
    };
    let on = egui::pos2(named("Plot.").center().x, named("SWD").center().y);
    for events in crate::testing::right_click(on) {
        frame(&mut app, &ctx, events, false, None).drop_without_applying_deltas();
    }
    let out = frame(&mut app, &ctx, vec![], false, None);
    let nodes = crate::testing::nodes_of(&out);
    out.drop_without_applying_deltas();
    let off = |label| nodes.iter().find(|n| n.label == label).unwrap().off;
    assert_eq!(
        (off("Copy its value"), off("Copy for a page")),
        (false, true)
    );
}
