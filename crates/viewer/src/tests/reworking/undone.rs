//! Undo in a capture being set up that has a channel made here: it's removed, and made with other levels.

use super::super::converting::settled;
use super::super::deriving::{added, list, rows, shaped};
use super::super::shaping::type_into;
use super::super::undoing::{says, stands, turn, ways};
use super::digital::{at, form_says, levels, press_on};
use super::*;

const MADE: &str = "VDD digital";

/// A capture with VDD, VI and digital_4_0, and with one made from VDD, 2 V and 1 V; Save writes to `to`.
fn with_one_made(to: &Path) -> (Context, App) {
    let (ctx, mut app) = shaped(to);
    make(&mut app, &ctx);
    assert_eq!(rows(&app), ["VDD", MADE, "VI", "digital_4_0"]);
    (ctx, app)
}

fn make(app: &mut App, ctx: &Context) {
    assert!(right_click(app, ctx, "VDD"));
    press(app, ctx, "Digital from VDD…");
    assert_eq!(form_says(app, ctx)[0], MADE);
    typing(app, ctx, "High from", "2 V");
    typing(app, ctx, "Low from", "1 V");
    press_on(app, ctx, "Add the row");
    added(app, ctx);
}

fn remove(app: &mut App, ctx: &Context, name: &str) {
    press_own(app, ctx, name);
    press(app, ctx, &format!("Remove {name}"));
    quiet(app, ctx);
}

/// Removed, it's off the list; Undo brings it back whole, and every other channel keeps what is its own.
#[test]
fn a_channel_removed_comes_back_whole() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("rx.tickwave");
    let (ctx, mut app) = with_one_made(&to);
    let made = stands(&mut app);
    type_into(&mut app, &ctx, "Name for digital_4_0", "SWCLK");
    type_into(&mut app, &ctx, "Unit for analog_1", "A");
    type_into(&mut app, &ctx, &format!("Name for {MADE}"), "RX");
    let named = stands(&mut app);
    remove(&mut app, &ctx, MADE);
    assert_eq!(rows(&app), ["VDD", "VI", "SWCLK"]);
    assert_eq!(ways(&mut app), [Some("channel removed"), None]);
    assert!(says(&mut app, &ctx, "Removed: RX"));
    let without = stands(&mut app);

    turn(&mut app, &ctx, false);
    assert_eq!(stands(&mut app), named);
    assert_eq!(rows(&app), ["VDD", "RX", "VI", "SWCLK"]);
    press_own(&mut app, &ctx, MADE);
    assert!(says(
        &mut app,
        &ctx,
        "from VDD: high from 2 V, low from 1 V"
    ));
    press_own(&mut app, &ctx, MADE);
    for _ in 0..3 {
        turn(&mut app, &ctx, false);
    }
    assert_eq!((stands(&mut app), ways(&mut app)[0]), (made, None));
    for _ in 0..4 {
        turn(&mut app, &ctx, true);
    }
    assert_eq!((stands(&mut app), ways(&mut app)[1]), (without, None));

    press(&mut app, &ctx, "Save");
    saved(&mut app, &ctx);
    let own = capture(&mut app).own_names();
    assert_eq!(own, ["VDD", "VI", "SWCLK"]);
}

/// energy.tickwave of `dir` beside it in a merge.
fn with_energy(app: &mut App, ctx: &Context, dir: &Path) {
    let energy = dir.join("energy.tickwave");
    app.tab.add(&mut app.shared, ctx, vec![energy], None);
    settled(app, ctx, "the merge");
    assert_eq!(app.tab.error, None);
}

/// The capture's channels in the recording that Save makes of the merge.
fn saved_of_the_capture(app: &mut App, ctx: &Context) -> Vec<String> {
    press(app, ctx, "Save");
    saved(app, ctx);
    let mut names = capture(app).own_names();
    names.retain(|n| !["V", "I", "range", "under_range", "DIO0", "P"].contains(&&**n));
    names
}

/// What was removed is in no merge that the capture begins, nor in the capture once that's taken apart,
/// where Undo still brings it back.
#[test]
fn a_channel_removed_stays_out_of_a_merge() {
    let dir = copies(&[("energy.tickwave", "energy.tickwave")]);
    let (ctx, mut app) = with_one_made(&dir.path().join("both.tickwave"));
    form(&mut app, &ctx);
    press(&mut app, &ctx, "Difference");
    typing(&mut app, &ctx, "Name", "DIFF");
    press_on(&mut app, &ctx, "Add the row");
    added(&mut app, &ctx);
    let both = stands(&mut app);
    for name in ["DIFF", MADE] {
        remove(&mut app, &ctx, name);
    }
    let left = ["VDD", "VI", "digital_4_0"];
    assert_eq!(rows(&app), left);
    with_energy(&mut app, &ctx, dir.path());
    let shown = capture(&mut app);
    let names = shown.saved_names();
    let of = shown.rows().into_iter().map(|c| names[c].as_str());
    assert_eq!(of.take(4).collect::<Vec<_>>(), [&left[..], &["V"]].concat());
    press(&mut app, &ctx, "Remove energy.tickwave");
    settled(&mut app, &ctx, "the capture alone");
    assert_eq!(rows(&app), left);
    for _ in 0..2 {
        turn(&mut app, &ctx, false);
    }
    assert_eq!((stands(&mut app), ways(&mut app)[0]), (both, None));
    for _ in 0..2 {
        turn(&mut app, &ctx, true);
    }

    with_energy(&mut app, &ctx, dir.path());
    assert_eq!(saved_of_the_capture(&mut app, &ctx), left);
}

/// A digital one goes into a merge as the capture's list has it, renamed or left out.
#[test]
fn a_digital_channel_made_here_is_in_a_merge_as_the_list_has_it() {
    let dir = copies(&[("energy.tickwave", "energy.tickwave")]);
    let of = |does: &dyn Fn(&mut App, &Context)| {
        let (ctx, mut app) = with_one_made(&dir.path().join("both.tickwave"));
        does(&mut app, &ctx);
        with_energy(&mut app, &ctx, dir.path());
        saved_of_the_capture(&mut app, &ctx)
    };
    let renamed = of(&|app, ctx| type_into(app, ctx, &format!("Name for {MADE}"), "RX"));
    assert_eq!(renamed, ["VDD", "VI", "digital_4_0", "RX"]);
    let left_out = of(&|app, ctx| press(app, ctx, &format!("Take {MADE}")));
    assert_eq!(left_out, ["VDD", "VI", "digital_4_0"]);
}

/// Converted again for a channel made with other levels, or for one that goes by a removed one's name,
/// the capture has nothing to undo: what came before isn't of these channels.
#[test]
fn undo_begins_anew_with_a_channel_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut app) = with_one_made(&dir.path().join("rx.tickwave"));
    type_into(&mut app, &ctx, "Name for digital_4_0", "SWCLK");
    assert_eq!(ways(&mut app)[0], Some("channel renamed"));
    press_own(&mut app, &ctx, MADE);
    press(&mut app, &ctx, &format!("Change the levels of {MADE}"));
    form_says(&mut app, &ctx);
    typing(&mut app, &ctx, "High from", "1.5 V");
    typing(&mut app, &ctx, "Name", "RX");
    press_on(&mut app, &ctx, "Change the row");
    added(&mut app, &ctx);
    assert_eq!(rows(&app), ["VDD", "RX", "VI", "SWCLK"]);
    assert_eq!(levels(capture(&mut app), MADE), at("analog_0", "1", "1.5"));
    assert_eq!(ways(&mut app), [None, None]);

    remove(&mut app, &ctx, MADE);
    assert_eq!(ways(&mut app)[0], Some("channel removed"));
    make(&mut app, &ctx);
    assert_eq!(ways(&mut app), [None, None]);
    let stand = list(&mut app).stand();
    assert_eq!(stand.rows.len(), 4);
}
