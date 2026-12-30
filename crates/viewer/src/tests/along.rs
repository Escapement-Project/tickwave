//! What is on the recording shown as another is added to it goes along into the merge, saved or not,
//! with nothing asked, each where its recording lies by then. Taken out again, the other leaves it as
//! it was. The page's own of these are web/e2e/merge-along.spec.ts.

use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::view::format::annotations::persistence::Edge;
use escapement_tickwave_format::model::Ratio;

use super::adding::{merged, showing};
use super::carrying::{bundled, capture, counted, edit, lay, note, saved, says, shaped};
use super::converting::{data, settled};
use super::merging::typed;
use super::sending::{INCLUDE, agents, with};
use super::*;

const OTHERS: &str = "Of a recording you add, the notes a program wrote come along. Those written by \
                      hand don't, and nor do its decoders.";
/// identify-swd with two notes, a decoder and six persistence views in the sidecar beside it.
const SWD: [(&str, &str); 3] = [
    ("identify-swd.tickwave", "identify-swd.tickwave"),
    (
        "persistence.annotations.toml",
        "identify-swd.annotations.toml",
    ),
    ("energy.tickwave", "energy.tickwave"),
];
const TIMES: (i64, i64) = (378_200_000, 378_201_000);

/// `path` added to what is shown, and merged with it.
fn add(app: &mut App, ctx: &Context, path: std::path::PathBuf) {
    app.tab.add(&mut app.shared, ctx, vec![path], None);
    settled(app, ctx, "the merge");
    assert_eq!(app.tab.error, None);
}

/// identify-swd as `SWD` has it with a third note that isn't saved, and energy added.
fn swd_and_energy() -> (tempfile::TempDir, Context, App) {
    let (dir, ctx) = (copies(&SWD), desktop_context());
    let mut app = showing(&ctx, &dir.path().join("identify-swd.tickwave"));
    edit(&mut app, &ctx, note(0, "mine", TIMES, &[]));
    add(&mut app, &ctx, dir.path().join("energy.tickwave"));
    assert!(app.tab.leaving.is_none(), "nothing is asked");
    assert_eq!(merged(&app).len(), 2);
    (dir, ctx, app)
}

/// The hand-written file in the recording that Save makes of the merge.
fn save(app: &mut App, ctx: &Context, dir: &tempfile::TempDir) -> String {
    crate::testing::set_save_to(ctx, dir.path().join("both.tickwave"));
    press(app, ctx, "Save");
    saved(app, ctx);
    let mut files = bundled(app);
    files.remove("both.annotations.toml").expect("its own file")
}

/// The table of `kind` in `hand` that has the line `has`.
fn table<'a>(hand: &'a str, kind: &str, has: &str) -> &'a str {
    let head = format!("[[{kind}]]\n");
    let mut tables = hand.split("\n[").map(|t| t.trim_start_matches('['));
    let head = head.trim_start_matches('[');
    let found = tables.find(|t| t.starts_with(head) && t.lines().any(|l| l == has));
    found.unwrap_or_else(|| panic!("{kind} with {has} in {hand}"))
}

fn has(table: &str, line: &str) {
    assert!(table.lines().any(|l| l == line), "{line} in {table}");
}

/// What Save said it did.
fn carried(app: &mut App) -> String {
    let saved = capture(app).stage.saved().unwrap();
    saved.written.carried.clone().unwrap_or_default()
}

fn decoders(app: &mut App) -> Vec<String> {
    let recipe = capture(app).decoding().map(|(_, _, recipe)| recipe.clone());
    let analyses = recipe.unwrap_or_default().analyses;
    analyses.into_iter().map(|a| a.id).collect()
}

/// The decoder reads the merge at once, and the notes and the persistence views wait for Save, which
/// has each lie where its recording was aligned.
#[test]
fn notes_decoders_and_views_go_along_and_lie_where_their_recording_is_aligned() {
    let (dir, ctx, mut app) = swd_and_energy();
    let words = format!(
        "The 3 notes and 6 persistence views on identify-swd.tickwave come along, and show again \
         once you've saved. {OTHERS}"
    );
    assert!(says(&mut app, &ctx, &words), "{:?}", quiet(&mut app, &ctx));
    assert_eq!(decoders(&mut app), ["swd"]);
    typed(&mut app, &ctx, "Align identify-swd.tickwave by", "1 ms");
    let hand = save(&mut app, &ctx, &dir);
    assert_eq!(
        carried(&mut app),
        "The recording holds 3 notes and 1 decoder from identify-swd.tickwave. It keeps your \
         persistence views."
    );
    let mine = table(&hand, "annotation", "id = \"mine\"");
    has(mine, "start = \"379.20000000 ms\"");
    has(mine, "end = \"379.20100000 ms\"");
    let span = table(&hand, "annotation", "id = \"span\"");
    has(span, "start = \"378.05000000 ms\"");
    has(span, "end = \"378.12000000 ms\"");
    // A name for a decoded item cites it by its wire's own clock, which the merge leaves as it is.
    let read = table(&hand, "annotation", "id = \"read\"");
    has(read, "ref = \"swd/transfer/377095057\"");
    let swd = table(&hand, "decode", "id = \"swd\"");
    has(swd, "inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }");
    assert_eq!(hand.matches("[[persistence]]").count(), 6);
    let times = table(&hand, "persistence", "id = \"times\"");
    has(times, "span = \"378.05000000ms..378.12000000ms\"");
    assert_eq!(decoders(&mut app), ["swd"], "and it decodes on");
    assert!(!capture(&mut app).unsaved(), "nothing is left to save");
}

/// A capture's go along by the new names of its channels, a note on one that is moved with it.
#[test]
fn a_captures_go_along_by_its_channels_new_names() {
    let dir = copies(&[("middle-gap.tickwave", "middle-gap.tickwave")]);
    let to = dir.path().join("alone.tickwave");
    let (ctx, mut app) = shaped(&data().join("import/demo-logic.vcd"), &to);
    let on = capture(&mut app);
    let (clk, rate) = (on.viewer()).recording(|r| (r.channels()[0].name.clone(), r.timebase()));
    let us = |t: i64| crate::carry::rescale(t, Ratio::integer(1_000_000).unwrap(), rate);
    let at = (us(10), us(20));
    edit(&mut app, &ctx, note(0, "on-all", at, &[]));
    edit(&mut app, &ctx, note(1, "on-one", at, &[&clk]));
    let clock = format!(
        "[[decode]]\nid = \"ticks\"\ndecoder = \"clock\"\nversion = 1\ninputs = {{ clock = \"{clk}\" }}\n"
    );
    capture(&mut app).decode_with(&ctx, Recipe::parse(&clock).unwrap());
    add(&mut app, &ctx, dir.path().join("middle-gap.tickwave"));
    typed(&mut app, &ctx, &format!("Name for {clk}"), "CK");
    let list = capture(&mut app).stage.shaping_mut().unwrap();
    let (c, _) = list.channel_named("CK").unwrap();
    let rate = capture(&mut app).viewer().recording(|r| r.timebase());
    let by = crate::carry::rescale(5, Ratio::integer(1_000_000).unwrap(), rate);
    let list = capture(&mut app).stage.shaping_mut().unwrap();
    list.shape.set_offset(c, by);
    let hand = save(&mut app, &ctx, &dir);
    let words = "The recording holds 2 notes and 1 decoder from demo-logic.vcd.";
    assert!(
        carried(&mut app).starts_with(words),
        "{}",
        carried(&mut app)
    );
    let mut ticks = |id: &str| {
        let marked = capture(&mut app).viewer().recording(|r| {
            let page = r.markers(i64::MIN..i64::MAX, None, 100);
            let own = page.entries.iter().find(|m| m.annotation.id == id);
            own.map(|m| (m.annotation.start, m.annotation.end))
        });
        marked.unwrap_or_else(|| panic!("{id} in {hand}"))
    };
    let us = |t: i64| crate::carry::rescale(t, Ratio::integer(1_000_000).unwrap(), rate);
    assert_eq!(ticks("on-all"), (us(10), Some(us(20))));
    assert_eq!(ticks("on-one"), (us(15), Some(us(25))));
    has(
        table(&hand, "annotation", "id = \"on-one\""),
        "channels = [\"CK\"]",
    );
    has(
        table(&hand, "decode", "id = \"ticks\""),
        "inputs = { clock = \"CK\" }",
    );
}

/// What reads a channel left out of the merge stays behind, and Save says so.
#[test]
fn what_reads_a_channel_left_out_stays_behind() {
    let (dir, ctx) = (copies(&SWD), desktop_context());
    let mut app = showing(&ctx, &dir.path().join("identify-swd.tickwave"));
    add(&mut app, &ctx, dir.path().join("energy.tickwave"));
    press(&mut app, &ctx, "Take SWCLK");
    let hand = save(&mut app, &ctx, &dir);
    assert_eq!(
        carried(&mut app),
        "The recording holds 1 note from identify-swd.tickwave. Left out: 1 note naming a decoded \
         item, 1 decoder on channels not kept. Left out: 6 persistence views of what isn't kept."
    );
    assert!(
        !hand.contains("[[decode]]") && !hand.contains("[[persistence]]"),
        "{hand}"
    );
    table(&hand, "annotation", "id = \"span\"");
}

/// The rows that channels share go along without a channel left out.
#[test]
fn shared_rows_go_along() {
    let dir = copies(&[
        ("overlaid.tickwave", "overlaid.tickwave"),
        ("overlaid.annotations.toml", "overlaid.annotations.toml"),
        ("middle-gap.tickwave", "middle-gap.tickwave"),
    ]);
    let ctx = desktop_context();
    let mut app = showing(&ctx, &dir.path().join("overlaid.tickwave"));
    add(&mut app, &ctx, dir.path().join("middle-gap.tickwave"));
    press(&mut app, &ctx, "Take V3");
    press(&mut app, &ctx, "Take I");
    let hand = save(&mut app, &ctx, &dir);
    assert_eq!(hand.matches("[[overlay]]").count(), 1, "{hand}");
    let rails = table(&hand, "overlay", "label = \"Rails\"");
    has(rails, "scale = \"shared\"");
    has(
        rails,
        "traces = [{ channel = \"V5\" }, { channel = \"V1\" }]",
    );
    assert!(carried(&mut app).contains("Left out: 1 note on channels not kept."));
}

/// So do the roles that notes paint with. What a program wrote is the merge's own to bring, once.
#[test]
fn roles_go_along() {
    if !generated("roles.bundle.tickwave") {
        return;
    }
    let dir = copies(&[
        ("roles.bundle.tickwave", "roles.tickwave"),
        ("middle-gap.tickwave", "middle-gap.tickwave"),
    ]);
    let ctx = desktop_context();
    let mut app = showing(&ctx, &dir.path().join("roles.tickwave"));
    add(&mut app, &ctx, dir.path().join("middle-gap.tickwave"));
    let hand = save(&mut app, &ctx, &dir);
    let role = table(&hand, "role", "name = \"neither\"");
    has(role, "colour = [\"#8a8a8a\", \"#5c5c5c\"]");
    has(role, "dash = [2, 1]");
    let painted = table(&hand, "annotation", "id = \"read-request-turnaround\"");
    has(painted, "paint = \"neither\"");
    let ids = capture(&mut app).viewer().recording(|r| {
        let page = r.markers(i64::MIN..i64::MAX, None, 10_000);
        let ids = page.entries.iter().map(|m| m.annotation.id.clone());
        ids.collect::<Vec<_>>()
    });
    let each: std::collections::BTreeSet<_> = ids.iter().collect();
    assert_eq!(each.len(), ids.len());
    assert!(ids.iter().any(|id| id == "swd/reset/376719436"), "{ids:?}");
}

/// The same view set up on the recording and again on the merge is in the file twice, each with an id.
#[test]
fn a_view_set_up_on_both_is_kept_of_each() {
    let (dir, ctx) = (copies(&SWD[2..]), desktop_context());
    let mut app = showing(&ctx, &crate::testing::fixture("identify-swd.tickwave"));
    // From 377.05 ms to 377.12 ms by its ticks, and a millisecond later by the merge's, 12 as fine.
    let own = Some(377_050_000..377_120_000);
    lay((&mut app, &ctx), ("SWCLK", Edge::Rise), own, true);
    capture(&mut app).lays().show(None);
    add(&mut app, &ctx, dir.path().join("energy.tickwave"));
    let later = Some(12 * 378_050_000..12 * 378_120_000);
    lay((&mut app, &ctx), ("SWCLK", Edge::Rise), later, true);
    let hand = save(&mut app, &ctx, &dir);
    let own = table(&hand, "persistence", "id = \"SWCLK-rises\"");
    has(own, "span = \"377.05000000ms..377.12000000ms\"");
    let merges = table(&hand, "persistence", "id = \"SWCLK-rises-2\"");
    has(merges, "span = \"378.05000000ms..378.12000000ms\"");
}

/// A program's note that the reader took out stays out of the merge.
#[test]
fn a_programs_note_taken_out_stays_out() {
    let (dir, ctx) = (copies(&SWD[2..]), desktop_context());
    let agent = dir.path().join("identify-swd.agent.jsonl");
    std::fs::write(agent, agents(&["odd", "late"])).unwrap();
    let mut app = showing(&ctx, &with(dir.path(), INCLUDE));
    let odd = crate::navigation::OpenAt {
        id: Some("agent/odd".into()),
        ..Default::default()
    };
    capture(&mut app).open_at(odd);
    comes(&mut app, &ctx, "Remove the note");
    press(&mut app, &ctx, "Remove the note");
    press(&mut app, &ctx, "Remove it");
    until(&mut app, &ctx, "the note gone", |app| {
        let document = app.tab.capture.as_ref().unwrap().document();
        document.is_some_and(|d| d.idle() && d.agents_gone() == 1)
    });
    add(&mut app, &ctx, dir.path().join("energy.tickwave"));
    save(&mut app, &ctx, &dir);
    let ids = capture(&mut app).viewer().recording(|r| {
        let page = r.markers(0..100, None, 100);
        let ids = page.entries.iter().map(|m| m.annotation.id.clone());
        ids.filter(|id| id.starts_with("agent/"))
            .collect::<Vec<_>>()
    });
    assert_eq!(ids, ["agent/late"]);
}

/// The recording added taken out again leaves the other with all that was on it, still to save, and
/// what it had before that is a press of Discard away.
#[test]
fn taking_the_other_out_again_leaves_all_as_it_was() {
    let (_dir, ctx, mut app) = swd_and_energy();
    press(&mut app, &ctx, "Remove energy.tickwave");
    settled(&mut app, &ctx, "the recording alone");
    assert!(app.tab.leaving.is_none(), "nothing is asked");
    let on = capture(&mut app);
    assert!(on.stage.merging().is_none());
    assert_eq!(on.document().map(|d| d.notes()), Some(3));
    assert!(on.unsaved());
    assert_eq!(on.lays().filed().len(), 6);
    assert_eq!(decoders(&mut app), ["swd"]);
    press(&mut app, &ctx, "More ways to save, and to discard");
    press(&mut app, &ctx, "Discard the changes");
    press(&mut app, &ctx, "Discard changes");
    until(&mut app, &ctx, "the notes put back", |app| {
        !app.tab.capture.as_ref().unwrap().unsaved()
    });
    assert_eq!(capture(&mut app).document().map(|d| d.notes()), Some(2));
}

/// A note being written can't come along: that alone is asked, before the files are chosen and once the
/// merge is made, and the reader can go back to it. One written meanwhile goes along.
#[test]
fn a_note_being_written_is_asked_about_alone() {
    const ASKS: &str = "The note you're writing isn't finished, so it can't come along. Add another \
                        recording and lose it?";
    let (dir, ctx) = (copies(&SWD), desktop_context());
    let mut app = showing(&ctx, &dir.path().join("identify-swd.tickwave"));
    write_a_note(&mut app, &ctx);
    // Low enough for + Row to be in sight over it.
    app.shared.shelf = Some(300.0);
    press(&mut app, &ctx, "+ Row");
    press(&mut app, &ctx, "Add a recording to this one…");
    comes(&mut app, &ctx, ASKS);
    press(&mut app, &ctx, "Keep writing");
    assert!(app.tab.leaving.is_none() && app.tab.dialog.is_none());
    assert!(
        capture(&mut app).unfinished(),
        "the note is there to finish"
    );
    capture(&mut app).drop_form();

    let gate = crate::testing::Gate::shut();
    crate::testing::hold_passes(&ctx, Some(std::sync::Arc::clone(&gate)));
    let energy = dir.path().join("energy.tickwave");
    app.tab.add(&mut app.shared, &ctx, vec![energy], None);
    edit(&mut app, &ctx, note(0, "since", TIMES, &[]));
    write_a_note(&mut app, &ctx);
    gate.open();
    settled(&mut app, &ctx, "the merge");
    comes(&mut app, &ctx, ASKS);
    press(&mut app, &ctx, "Drop it");
    settled(&mut app, &ctx, "the merge placed");
    assert_eq!(merged(&app).len(), 2);
    let since = "The 3 notes and 6 persistence views on identify-swd.tickwave come along";
    assert!(says(&mut app, &ctx, since), "{:?}", quiet(&mut app, &ctx));
}

/// What comes along and isn't saved is asked about before its recording is taken out, or the tab goes.
#[test]
fn what_comes_along_is_asked_about_before_its_recording_goes() {
    let (_dir, ctx, mut app) = swd_and_energy();
    let ask = "The annotations have changes that aren't saved. Take identify-swd.tickwave out and \
               lose them?";
    press(&mut app, &ctx, "Remove identify-swd.tickwave");
    comes(&mut app, &ctx, ask);
    press(&mut app, &ctx, "Keep editing");
    assert_eq!(merged(&app).len(), 2);
    assert!(!app.tab.may_go(&mut app.shared), "the tab's close asks");
    press(&mut app, &ctx, "Keep editing");
    press(&mut app, &ctx, "Remove identify-swd.tickwave");
    press(&mut app, &ctx, "Take it out");
    settled(&mut app, &ctx, "energy alone");
    assert_eq!(capture(&mut app).name(), "energy.tickwave");

    // One with nothing to lose goes at once.
    let (dir, ctx) = (copies(&SWD), desktop_context());
    let mut app = showing(&ctx, &dir.path().join("identify-swd.tickwave"));
    add(&mut app, &ctx, dir.path().join("energy.tickwave"));
    assert!(app.tab.may_go(&mut app.shared));
    app.tab.gone = false;
    press(&mut app, &ctx, "Remove identify-swd.tickwave");
    settled(&mut app, &ctx, "energy alone");
    assert_eq!(capture(&mut app).name(), "energy.tickwave");
}

/// A decoder and a persistence view set up on a merge stay on it as a third recording is added, and as
/// one is taken out while two are left. The last taken out would lose them, and asks.
#[test]
fn what_is_set_up_on_a_merge_stays_as_others_join_and_leave() {
    let (dir, ctx, mut app) = swd_and_energy();
    let clock = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
                 inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n\n\
                 [[decode]]\nid = \"ticks\"\ndecoder = \"clock\"\nversion = 1\n\
                 inputs = { clock = \"SWCLK\" }\n";
    capture(&mut app).decode_with(&ctx, Recipe::parse(clock).unwrap());
    let part = Some(377_050_000..377_120_000);
    let rises = lay((&mut app, &ctx), ("SWCLK", Edge::Rise), part, true);
    let written = capture(&mut app).lays().written();
    let third = copies(&[("middle-gap.tickwave", "middle-gap.tickwave")]);
    add(&mut app, &ctx, third.path().join("middle-gap.tickwave"));
    assert_eq!(merged(&app).len(), 3);
    assert!(app.tab.leaving.is_none(), "nothing is asked");
    let both = ["swd", "ticks"];
    let stays = |app: &mut App| {
        assert_eq!(decoders(app), both);
        assert_eq!(capture(app).lays().written().len(), 1);
        assert_eq!(capture(app).lays().shown(), Some(&*written[0].id));
        assert_eq!(counted(app, &ctx), rises, "over the same part");
        capture(app).lays().show(None);
        quiet(app, &ctx);
    };
    stays(&mut app);
    let on = "The 3 notes and 6 persistence views on identify-swd.tickwave come along";
    assert!(says(&mut app, &ctx, on), "the first is held on");
    capture(&mut app).lays().show(Some(&written[0].id));
    app.tab.remove(&mut app.shared, &ctx, 2);
    settled(&mut app, &ctx, "two left");
    stays(&mut app);
    press(&mut app, &ctx, "Remove energy.tickwave");
    let ask = "The decoders and the persistence views have changes that aren't saved. Take \
               energy.tickwave out and lose them?";
    comes(&mut app, &ctx, ask);
    press(&mut app, &ctx, "Keep editing");
    let hand = save(&mut app, &ctx, &dir);
    let said = carried(&mut app);
    let words = "The recording holds 3 notes and 2 decoders from the merge.";
    assert!(said.starts_with(words), "{said}");
    assert_eq!(hand.matches("[[persistence]]").count(), 7);
}
