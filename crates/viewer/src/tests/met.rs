//! Which edges met as a recording of a merge was dragged: said beside the pointer, and beside how far
//! it's moved once it's let go, for as long as the two lie on each other. PGOOD comes on 1.9 ms before
//! nRESET goes, and the two TRIGs are 1.8 ms apart, so a drag can catch on the wrong one.

use egui::{Event, Modifiers, Rect, Vec2, pos2, vec2};
use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::model::{
    Channel, ChannelData, Digital, Ratio, Recording, Shaping, Source as Made, SourceFormat,
};

use super::adding::{showing, ticking};
use super::converting::settled;
use super::entries::drawn;
use super::merging::typed;
use super::*;
use crate::testing::{Node, nodes_of};

const US: i64 = 1_000;
const WHOLE: i64 = 20_000 * US;
const MET: &str = "PGOOD ↑ on nRESET ↓";
const GRIP: &str = "Move supply.tickwave,";
const HOLD: &str = "Hold supply.tickwave where it is";

/// A recording of 20 ms at 1 GHz, of digital channels low at first, each with its edges.
fn recording(path: &Path, channels: &[(&str, &'static [i64])]) {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let digital = |&(name, edges): &(&str, &'static [i64])| Channel {
        name: name.into(),
        source_name: name.into(),
        source: 0,
        data: ChannelData::Digital(Digital {
            initial: false,
            end: WHOLE,
            count: edges.len() as u64,
            edges: Box::new(edges.iter().map(|us| us * US)),
            gaps: Vec::new(),
        }),
        shaping: Shaping::default(),
    };
    let recording = Recording {
        timebase,
        length: WHOLE,
        channels: channels.iter().map(digital).collect(),
        derived: Vec::new(),
        sources: vec![Made::new(SourceFormat::Other("test".into()), timebase)],
    };
    std::fs::write(path, encode(recording, &Options::default()).unwrap()).unwrap();
}

/// The board's recording with the supply's added, whose first channel is `pgood`, in a window of `size`
/// with their first 10 ms in sight.
fn board(ctx: &Context, size: Vec2, pgood: &str) -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let at = |name| dir.path().join(name);
    let channels: [(&str, &[i64]); 2] = [("nRESET", &[2_000, 8_000]), ("TRIG", &[4_800, 5_300])];
    recording(&at("board.tickwave"), &channels);
    let channels: [(&str, &[i64]); 2] = [(pgood, &[6_100]), ("TRIG", &[3_000, 3_500])];
    recording(&at("supply.tickwave"), &channels);
    let mut app = showing(ctx, &at("board.tickwave"));
    let supply = vec![at("supply.tickwave")];
    app.tab.add(&mut app.shared, ctx, supply, None);
    settled(&mut app, ctx, "the merge");
    assert_eq!(app.tab.error, None);
    let capture = app.tab.capture.as_mut().unwrap();
    capture.set_window(0..10_000 * US);
    still(&mut app, ctx, size);
    (dir, app)
}

/// What a frame of `events` shows, its texts too.
fn seen(app: &mut App, ctx: &Context, size: Vec2, events: Vec<Event>) -> (Vec<Node>, Vec<String>) {
    fn texts(shape: &egui::Shape, to: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => to.push(t.galley.text().replace('\u{a0}', " ")),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| texts(s, to)),
            _ => {}
        }
    }
    let out = drawn(app, ctx, size, events);
    let (nodes, mut said) = (nodes_of(&out), Vec::new());
    out.shapes.iter().for_each(|s| texts(&s.shape, &mut said));
    out.drop_without_applying_deltas();
    (nodes, said)
}

/// The nodes once two frames have them in the same places.
fn still(app: &mut App, ctx: &Context, size: Vec2) -> Vec<Node> {
    let mut was = seen(app, ctx, size, vec![]).0;
    let since = std::time::Instant::now();
    while since.elapsed() < crate::testing::HANGS {
        let now = seen(app, ctx, size, vec![]).0;
        let places = |nodes: &[Node]| nodes.iter().map(|n| n.rect).collect::<Vec<_>>();
        if places(&now) == places(&was) {
            return now;
        }
        was = now;
    }
    panic!("the rows never lie still");
}

/// Takes hold of the grip whose label starts so, a quarter of the plot in or on a row's own, goes `us`
/// microseconds to the right and lets go. What is said beside the pointer before that.
fn drag(app: &mut App, ctx: &Context, size: Vec2, grip: &str, us: f32, held: Modifiers) -> String {
    let nodes = still(app, ctx, size);
    let place = |words: &str| {
        let node = nodes.iter().find(|n| n.label.starts_with(words));
        node.unwrap_or_else(|| panic!("{words}")).rect
    };
    let (at, plot) = (place(grip), place("Move board.tickwave,"));
    let x = at.left() + (at.width() / 2.0).min(plot.width() / 4.0);
    let from = pos2(x, at.bottom() - 3.0);
    let by = us / 10_000.0 * plot.width();
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: held,
    };
    let keys = Event::ModifiersChanged(held);
    let mut events = vec![
        vec![keys, Event::PointerMoved(from)],
        vec![button(from, true)],
    ];
    let to = |k: i32| from + vec2(by * k as f32 / 6.0, 0.0);
    events.extend((1..=6).map(|k| vec![Event::PointerMoved(to(k))]));
    let mut said = Vec::new();
    for events in events {
        said = seen(app, ctx, size, events).1;
    }
    seen(app, ctx, size, vec![button(to(6), false)]);
    let keys = Event::ModifiersChanged(Modifiers::NONE);
    seen(app, ctx, size, vec![keys]);
    let begins = ["Aligned by", "Moved by", " slow", " fast"];
    let beside = said
        .into_iter()
        .find(|t| begins.iter().any(|b| t.contains(b)));
    beside.expect("words beside the pointer")
}

/// The edges that met, as the band of the supply says it, and where.
fn met(app: &mut App, ctx: &Context, size: Vec2) -> Option<(String, Rect)> {
    let nodes = still(app, ctx, size);
    let mut said = nodes
        .iter()
        .filter(|n| n.value.contains(" on ") && n.value.contains(['↑', '↓']));
    let first = said.next().map(|n| (n.value.clone(), n.rect));
    assert!(said.next().is_none(), "one band alone says it");
    first
}

fn words(app: &mut App, ctx: &Context) -> String {
    met(app, ctx, SIZE).map_or(String::new(), |(words, _)| words)
}

/// Moves the channel shown as `name` by `ticks`, as its row's Time does.
fn own_move(app: &mut App, name: &str, ticks: i64) {
    let capture = app.tab.capture.as_mut().unwrap();
    let c = (capture.viewer())
        .recording(|r| r.channels().iter().position(|c| c.name == name))
        .unwrap();
    let shaping = capture.stage.shaping_mut().unwrap();
    shaping.shape.set_offset(c, ticks);
}

/// A recording let go of says which edge of it lies on whose, by the names their rows have, until
/// either's recording or channel moves. Held where it is, or another recording added, it hasn't moved.
#[test]
fn a_recording_let_go_of_says_which_edges_met_until_one_of_the_two_moves() {
    let ctx = desktop_context();
    let (dir, mut app) = board(&ctx, SIZE, "PGOOD");
    let app = &mut app;
    assert_eq!(words(app, &ctx), "");
    let said = drag(app, &ctx, SIZE, GRIP, 1_895.0, Modifiers::NONE);
    assert_eq!(said, format!("Aligned by 1.900000 ms, {MET}"));
    assert_eq!(words(app, &ctx), MET);
    typed(app, &ctx, "Name for PGOOD", "3V3_OK");
    let renamed = "3V3_OK ↑ on nRESET ↓";
    assert_eq!(words(app, &ctx), renamed);
    for held in [HOLD, HOLD] {
        press(app, &ctx, held);
        assert_eq!(words(app, &ctx), renamed);
    }
    let other = dir.path().join("other.tickwave");
    ticking(&other, 1_000_000_000, WHOLE);
    app.tab.add(&mut app.shared, &ctx, vec![other], None);
    settled(app, &ctx, "the third");
    assert_eq!(app.tab.error, None);
    assert_eq!(words(app, &ctx), renamed, "with a third");

    // 100 us back, the TRIGs meet.
    let trigs = "supply/TRIG ↑ on TRIG ↑";
    (app.tab.capture.as_mut().unwrap()).set_window(0..10_000 * US);
    let said = drag(app, &ctx, SIZE, GRIP, -105.0, Modifiers::NONE);
    assert_eq!(said, format!("Aligned by 1.800000 ms, {trigs}"));
    assert_eq!(words(app, &ctx), trigs);
    own_move(app, "nRESET", US);
    assert_eq!(words(app, &ctx), trigs, "neither of the two");
    typed(app, &ctx, "Align board.tickwave by", "1 us");
    assert_eq!(words(app, &ctx), "");
}

/// Held at PGOOD on nRESET and stretched from left of it until the TRIGs meet, the merge made again
/// with that says so of the edges as it has them now.
#[test]
fn a_recording_stretched_says_which_edges_met_once_its_merged_again() {
    let ctx = desktop_context();
    let (_dir, mut app) = board(&ctx, SIZE, "PGOOD");
    let app = &mut app;
    drag(app, &ctx, SIZE, GRIP, 1_895.0, Modifiers::NONE);
    press(app, &ctx, HOLD);
    let held = "Stretch supply.tickwave, held";
    let said = drag(app, &ctx, SIZE, held, -175.0, Modifiers::NONE);
    let trigs = "supply/TRIG ↑ on TRIG ↑";
    assert!(said.ends_with(&format!(" slow, {trigs}")), "{said}");
    settled(app, &ctx, "the merge made again");
    assert_eq!(app.tab.error, None);
    assert_eq!(words(app, &ctx), trigs);
}

/// A time typed says nothing of edges, though it puts two on each other, nor does a drag with Alt. A
/// channel's own grip says it beside the pointer alone.
#[test]
fn only_a_recording_that_a_drag_caught_keeps_the_words() {
    let ctx = desktop_context();
    let (_dir, mut app) = board(&ctx, SIZE, "PGOOD");
    let app = &mut app;
    let own = drag(app, &ctx, SIZE, "Move PGOOD,", 1_895.0, Modifiers::NONE);
    assert_eq!(own, format!("Moved by 1.900000 ms, {MET}"));
    assert_eq!(words(app, &ctx), "");
    own_move(app, "PGOOD", 0);
    typed(app, &ctx, "Align supply.tickwave by", "1.9 ms");
    assert_eq!(words(app, &ctx), "");
    let said = drag(app, &ctx, SIZE, GRIP, 1.0, Modifiers::ALT);
    assert!(
        said.starts_with("Aligned by 1.9") && !said.contains(','),
        "{said}"
    );
    assert_eq!(words(app, &ctx), "");
}

/// A drag catches on no edge of a row left out, though it's the nearest, nor does a row left out catch
/// with its own: a recording let go of comes to the next ones, a row's own grip to none.
#[test]
fn a_row_left_out_has_no_edge_to_catch_on() {
    let ctx = desktop_context();
    let trigs = "supply/TRIG ↑ on TRIG ↑";
    for (out, met, own) in [
        (None, MET, Some(MET)),
        (Some("nRESET"), trigs, None),
        (Some("PGOOD"), trigs, None),
    ] {
        let (_dir, mut app) = board(&ctx, SIZE, "PGOOD");
        let app = &mut app;
        if let Some(out) = out {
            press(app, &ctx, &format!("Take {out}"));
        }
        let said = drag(app, &ctx, SIZE, "Move PGOOD,", 1_895.0, Modifiers::NONE);
        let caught = said.split_once(", ").map(|(_, met)| met);
        assert_eq!(caught, own, "PGOOD alone, without {out:?}: {said}");
        own_move(app, "PGOOD", 0);
        drag(app, &ctx, SIZE, GRIP, 1_895.0, Modifiers::NONE);
        assert_eq!(words(app, &ctx), met, "without {out:?}");
    }
}

/// The words come with nothing moved for them, on the band and clear of the pill, both channels' arrows
/// there, however long a name is, and whole for names as short as most.
#[test]
fn the_words_of_two_edges_come_beside_the_alignment_with_nothing_moved() {
    let long = "PWR/U7_power_good_open_drain_from_the_second_regulator";
    for (wide, tall) in [
        (1440.0, 900.0),
        (1080.0, 800.0),
        (1000.0, 800.0),
        (640.0, 900.0),
    ] {
        for name in ["PGOOD", long] {
            let (size, ctx) = (vec2(wide, tall), desktop_context());
            let (_dir, mut app) = board(&ctx, size, name);
            let app = &mut app;
            let others = |nodes: &[Node]| -> Vec<Rect> {
                let others = nodes.iter().filter(|n| !n.value.contains('↑'));
                others.map(|n| n.rect).collect()
            };
            let was = still(app, &ctx, size);
            drag(app, &ctx, size, GRIP, 1_895.0, Modifiers::NONE);
            let (words, at) = met(app, &ctx, size).expect("the edges that met");
            assert_eq!(words, format!("{name} ↑ on nRESET ↓"));
            let nodes = still(app, &ctx, size);
            assert_eq!(others(&nodes), others(&was), "{name} at {size:?}");
            let place = |of: &str| nodes.iter().find(|n| n.label.starts_with(of)).unwrap().rect;
            let (band, hold) = (place(GRIP), place(HOLD));
            assert!(band.contains_rect(at), "{at:?} in {band:?} at {size:?}");
            let clear = at.left() >= hold.right() || at.top() >= hold.bottom();
            assert!(clear, "{at:?} beside {hold:?} at {size:?}");
            let texts = seen(app, &ctx, size, vec![]).1;
            let shown = texts.iter().find(|t| t.ends_with(" ↑ on nRESET ↓"));
            let shown = shown.unwrap_or_else(|| panic!("{texts:?} at {size:?}"));
            assert!(
                shown == MET || name == long && shown.starts_with("PWR"),
                "{shown}"
            );
        }
    }
}
