//! A capture takes the setup of a recording saved before: the names, order and units of its
//! channels, those it hides, and its decoders, reading the capture's own names.

use std::path::{Path, PathBuf};

use escapement_tickwave_format::annotations;
use escapement_tickwave_format::edit::Op;

use super::carrying::{bundled, capture, edit, saved, says, shaped, view};
use super::converting::data;
use super::*;

/// The setup of the recording at `path` read, and taken or refused.
fn using(app: &mut App, ctx: &Context, path: PathBuf) {
    capture(app).read_setup(ctx, path);
    run_until(app, ctx, SIZE, "the setup", |app| {
        let shaping = app.tab.capture.as_ref().unwrap().stage.shaping();
        !shaping.unwrap().reading_setup()
    });
}

/// identify-swd's Saleae export set up and saved at `to`: SWDIO over SWCLK, SWCLK hidden, an SWD
/// decoder reading both, hidden where it `hides` that.
fn set_up(to: &Path, hides: bool) {
    let (ctx, mut app) = shaped(&data().join("saleae/identify-swd"), to);
    let list = capture(&mut app).stage.shaping_mut().unwrap();
    let names = [("digital_3_1", "SWDIO"), ("digital_3_0", "SWCLK")];
    list.take_as(&names.map(|(c, n)| (c.to_owned(), n.to_owned())));
    let swd = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
               inputs = { SWCLK = \"digital_3_0\", SWDIO = \"digital_3_1\" }\n";
    let recipe = escapement_tickwave_decode::recipe::Recipe::parse(swd).unwrap();
    capture(&mut app).decode_with(&ctx, recipe);
    quiet(&mut app, &ctx);
    edit(
        &mut app,
        &ctx,
        Op::Decode {
            recipe: Some(swd.into()),
            tables: None,
        },
    );
    super::shaping::tick(&mut app, &ctx, &["SWCLK"]);
    if hides {
        press(&mut app, &ctx, "SWD");
        press(&mut app, &ctx, "Hide it");
    }
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
}

/// The next capture, taking the setup of the last one's recording, has its names, order, hidden
/// channels and decoder, and says so; what Save writes from it has them too.
#[test]
fn the_next_capture_takes_the_last_ones_setup() {
    let dir = tempfile::tempdir().unwrap();
    let last = dir.path().join("last.tickwave");
    set_up(&last, false);
    let to = dir.path().join("next.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/identify-swd"), &to);
    let own = ["digital_3_0", "digital_3_1", "digital_3_2"];
    assert_eq!(view(&mut app).0, own);
    using(&mut app, &ctx, last);
    let said = "2 of 3 channels set up as in last.tickwave, with 1 decoder. The file Save writes \
                hides 1 of them.";
    assert!(says(&mut app, &ctx, said), "{:?}", quiet(&mut app, &ctx));
    // SWCLK is hidden, and the channel the recording doesn't have comes last.
    assert_eq!(view(&mut app).0, ["digital_3_1", "digital_3_2"]);
    let names = capture(&mut app).stage.shaping().unwrap().names();
    let names: Vec<&str> = names.iter().map(|(_, n)| n.as_str()).collect();
    assert_eq!(names, ["SWDIO", "SWCLK"], "the third keeps its own");
    run_until(&mut app, &ctx, SIZE, "its decoder in the notes", |app| {
        let doc = app.tab.capture.as_ref().unwrap().document();
        doc.is_some_and(|d| d.idle() && d.carrying().0.contains("[[decode]]"))
    });
    let (decode, ..) = capture(&mut app).decoding().unwrap();
    let recipe = annotations::recipe_text(&decode.recipe().to_tables()).unwrap();
    assert!(recipe.contains("SWCLK = \"digital_3_0\""), "{recipe}");

    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    assert_eq!(view(&mut app).0, ["SWDIO", "digital_3_2"]);
    let hand = &bundled(&mut app)["next.annotations.toml"];
    assert!(
        hand.contains("[view]\nchannels = [\"SWDIO\", \"digital_3_2\"]\n"),
        "{hand}"
    );
    assert!(hand.contains("SWCLK = \"SWCLK\""), "{hand}");
}

/// A decoder it hides is hidden in the next capture too, and in what Save writes from it.
#[test]
fn a_setup_hides_the_decoders_it_hid() {
    let dir = tempfile::tempdir().unwrap();
    let last = dir.path().join("last.tickwave");
    set_up(&last, true);
    let to = dir.path().join("next.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/identify-swd"), &to);
    using(&mut app, &ctx, last);
    let said = "2 of 3 channels set up as in last.tickwave, with 1 decoder, hidden.";
    assert!(says(&mut app, &ctx, said), "{:?}", quiet(&mut app, &ctx));
    let hidden = |app: &mut App| capture(app).decoding().unwrap().1.hidden().to_vec();
    assert_eq!(hidden(&mut app), ["swd"]);
    run_until(&mut app, &ctx, SIZE, "its decoder in the notes", |app| {
        let doc = app.tab.capture.as_ref().unwrap().document();
        doc.is_some_and(|d| d.idle() && d.carrying().0.contains("[[decode]]"))
    });
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let hand = &bundled(&mut app)["next.annotations.toml"];
    assert!(hand.contains("hidden_decoders = [\"swd\"]"), "{hand}");
    run_until(&mut app, &ctx, SIZE, "its decoder again", |app| {
        app.tab.capture.as_ref().unwrap().decoding().is_some()
    });
    assert_eq!(hidden(&mut app), ["swd"]);
}

/// Units are taken too, and the order of the plot's rows. The sidecar beside the recording says what
/// it hides, not the one in it, and a channel the reader left out stays out.
#[test]
fn a_setup_gives_units_and_order_and_leaves_out_what_the_reader_did() {
    let dir = tempfile::tempdir().unwrap();
    let last = dir.path().join("last.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &last);
    let own = view(&mut app).0;
    let list = capture(&mut app).stage.shaping_mut().unwrap();
    let turned: Vec<(String, String)> = (own.iter().rev())
        .map(|c| (c.clone(), format!("{c} again")))
        .collect();
    list.take_as(&turned);
    list.unit_as("analog_0 again", "mA");
    super::shaping::tick(&mut app, &ctx, &["analog_1 again"]);
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let inside = bundled(&mut app)["last.annotations.toml"].clone();
    let hides_none = inside.split("[view]").next().unwrap();
    std::fs::write(dir.path().join("last.annotations.toml"), hides_none).unwrap();

    let to = dir.path().join("next.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    press(&mut app, &ctx, "Take digital_4_0");
    using(&mut app, &ctx, last);
    let mut order: Vec<String> = own.iter().rev().cloned().collect();
    let names = capture(&mut app).stage.shaping().unwrap().names();
    let names: Vec<String> = names.into_iter().map(|(_, n)| n).collect();
    let given: Vec<String> = order.iter().map(|c| format!("{c} again")).collect();
    assert_eq!(names, given);
    assert_eq!(view(&mut app).0, order);
    order.retain(|c| c != "digital_4_0");
    let taken = |app: &mut App| {
        let (taken, _) = capture(app).takes().unwrap();
        let rows = capture(app)
            .rows()
            .into_iter()
            .filter(|c| taken.contains(c));
        let rows: Vec<usize> = rows.collect();
        let named =
            |c: &usize| (capture(app).viewer()).recording(|r| r.channels()[*c].name.clone());
        rows.iter().map(named).collect::<Vec<_>>()
    };
    assert_eq!(taken(&mut app), order);
    let shown = super::shaping::nodes(&mut app, &ctx);
    let unit = shown
        .iter()
        .find(|n| n.label == "Unit for analog_0")
        .unwrap();
    assert_eq!(unit.value, "mA");
}

/// A setup that can't be taken says why, and the capture stays as it was: a file that's no
/// recording, and a recording of other channels.
#[test]
fn a_setup_not_taken_says_why_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("out.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    let before = view(&mut app);
    let other = dir.path().join("other.tickwave");
    std::fs::write(&other, "nothing").unwrap();
    using(&mut app, &ctx, other);
    let why = "other.tickwave isn't a tickwave recording. The viewer reads .tickwave files, and \
               converts a capture into one first.";
    assert!(says(&mut app, &ctx, why), "{:?}", quiet(&mut app, &ctx));
    let last = dir.path().join("last.tickwave");
    set_up(&last, false);
    using(&mut app, &ctx, last);
    let why = "last.tickwave has none of this capture's channels, so nothing changed.";
    assert!(says(&mut app, &ctx, why), "{:?}", quiet(&mut app, &ctx));
    assert_eq!(view(&mut app), before);
}

/// The sheet offers a recording's setup while a capture is shaped, not over a recording.
#[test]
fn a_setup_is_offered_while_a_capture_is_shaped() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("out.tickwave");
    let (ctx, mut app) = shaped(&data().join("saleae/swd50-cut"), &to);
    let offered = |app: &mut App| {
        press_name(app, &ctx);
        let entry = (super::shaping::nodes(app, &ctx).into_iter())
            .find(|n| n.label == "Take names and decoders from a recording…");
        press_name(app, &ctx);
        entry.is_some_and(|n| !n.off)
    };
    assert!(offered(&mut app));
    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    assert!(!offered(&mut app));
}
