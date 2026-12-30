//! The decoders' rows among a graph's own: opened and shut, a tree where decoders share wires,
//! moved by their grips, and what the names' column reads of them.

use super::{
    Decode, DecodeOptions, DecodeState, Duration, Graph, Harness, Instant, Queryable, Recipe,
    SESSIONS_CLOCK, SWD_TABLE, ViewState, Viewer, Window, finished, opening, palette, registry,
    two_sources,
};
use crate::decode::Change;
use crate::tests::{SHEET_STEPS, flat, open_form, record};
use crate::{Placing, RowAsk};
use egui::{Pos2, Rect};
use egui_kittest::kittest::NodeT;
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_view::Bytes;

use std::sync::Arc;

mod hidden;
mod menu;

/// A host of four digital channels that keeps their order, as tickwave's viewer does.
struct Arranged {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    lanes: Vec<usize>,
    order: Vec<usize>,
    /// How many of those are kept at the top (`Graph::kept`).
    kept: usize,
    /// Where the graph begins to show, as in a scroll area.
    from: f32,
    names: Vec<(usize, &'static str)>,
    motion: bool,
    shape: Option<crate::ShapeState>,
    /// Whether a decoder's sheet moves its rows and hides them (`OtherRows`).
    places: bool,
    /// Whether it has the whole recording over the rows (`Graph::overview`).
    over: bool,
    shown: Option<crate::Shown>,
    palette: crate::Palette,
    /// The recording's directory, there as long as it is read.
    _dir: tempfile::TempDir,
}

impl Arranged {
    fn moved(&mut self, m: crate::RowsMoved) {
        self.order.retain(|c| !m.channels.contains(c));
        let at = m.before;
        let at = at.and_then(|b| self.order.iter().position(|&c| c == b));
        let at = at.unwrap_or(self.order.len());
        self.order.splice(at..at, m.channels);
    }
}

/// SWCLK, SWDIO, CLK2 and DIO2, a wire's four transfers and the same later on another, over their
/// first 40,000 ticks, decoded by `recipe`, every decoder shut.
fn arranged(recipe: &str) -> Harness<'static, Arranged> {
    annotated(recipe, "")
}

/// `arranged`, with `annotations`, TOML tables, as the recording's sidecar.
fn annotated(recipe: &str, annotations: &str) -> Harness<'static, Arranged> {
    arranged_from(two_sources(), recipe, annotations)
}

/// `annotated`, of the recording `file`.
fn arranged_from(file: Vec<u8>, recipe: &str, annotations: &str) -> Harness<'static, Arranged> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("two.tickwave");
    let id = Footer::parse_file(&file).unwrap().header.content_id;
    let hand =
        format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n{annotations}");
    std::fs::write(&path, file).unwrap();
    let read = path.clone();
    let open = move || Ok(Arc::new(std::fs::File::open(&read)?) as Arc<dyn Bytes>);
    let ctx = egui::Context::default();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200.0, 700.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, v: &mut Arranged| {
                let palette = v.palette.clone();
                let others = crate::OtherRows::new().places(v.places).hides(v.places);
                let asked =
                    (v.decode).sheet(ui.ctx(), &palette, &v.viewer, &mut v.decoded, &others);
                match asked {
                    Some(RowAsk::Placed(Placing::Move(m))) => v.moved(m),
                    Some(RowAsk::Placed(Placing::Keep(rows, on))) => {
                        assert_eq!(v.order[..rows.len()], rows);
                        v.kept = if on { rows.len() } else { 0 };
                    }
                    asked => assert!(asked.is_none(), "{asked:?}"),
                }
                let mut graph = Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                    .lanes(&v.lanes)
                    .order(&v.order)
                    .kept(v.kept)
                    .names(&v.names)
                    .motion(v.motion);
                if let Some(shape) = &mut v.shape {
                    graph = graph.shaping(shape);
                }
                if v.over {
                    graph = graph.overview(crate::Overview::default());
                }
                let graph = (graph.decoded(&v.decode, &mut v.decoded)).shelved();
                let whole = ui.clip_rect();
                ui.set_clip_rect(whole.with_min_y(v.from));
                v.shown = Graph::shown(&ui.add(graph));
                ui.set_clip_rect(whole);
                if let Some(m) = v.shown.as_ref().and_then(|s| s.rows_moved.clone()) {
                    v.moved(m);
                }
            },
            Arranged {
                viewer: Viewer::annotated_with_opener(&ctx, Box::new(open), 64 << 20, &hand)
                    .unwrap(),
                state: ViewState {
                    window: Window::At(0..40_000),
                    ..ViewState::default()
                },
                decode: Decode::start(
                    &ctx,
                    DecodeOptions::default(),
                    registry(),
                    Recipe::parse(recipe).unwrap(),
                    opening(path),
                ),
                decoded: DecodeState::default(),
                lanes: vec![0, 1, 2, 3],
                order: vec![0, 1, 2, 3],
                kept: 0,
                from: 0.0,
                names: vec![],
                motion: false,
                shape: None,
                places: false,
                over: false,
                shown: None,
                palette: palette(),
                _dir: dir,
            },
        );
    still(&mut h);
    h
}

/// Steps until five frames in a row wait for nothing: what they draw is the whole answer.
fn still(h: &mut Harness<'_, Arranged>) {
    let t = Instant::now();
    let mut frames = 0;
    while frames < 5 {
        assert!(t.elapsed() < Duration::from_secs(20), "decoded and drawn");
        h.step();
        let Arranged { decode, viewer, .. } = h.state();
        let waits = !finished(decode) || decode.busy() || viewer.busy();
        frames = match waits || viewer.answer().is_none() {
            true => 0,
            false => frames + 1,
        };
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The words the last frame drew in the names' column over the rows, a row at a time from the top.
fn column(h: &Harness<'_, Arranged>) -> Vec<(f32, Vec<(String, Rect)>)> {
    let shown = h.state().shown.as_ref().expect("a frame drawn");
    let (left, top) = (shown.plot.start, shown.layout.plot.top());
    let mut words: Vec<(String, Rect)> = (flat(&h.output().shapes).iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => {
                let at = Rect::from_min_size(t.pos, t.galley.size());
                let shows = s.clip_rect.contains(at.center());
                (shows && at.left() < left && at.top() > top).then(|| {
                    let said: String = t.galley.rows.iter().map(|r| r.text()).collect();
                    (said, at)
                })
            }
            _ => None,
        })
        .collect();
    words.sort_by(|a, b| a.1.center().y.total_cmp(&b.1.center().y));
    let mut rows: Vec<(f32, Vec<(String, Rect)>)> = vec![];
    for (word, at) in words {
        match rows.last_mut() {
            Some((y, row)) if (at.center().y - *y).abs() < 2.0 => row.push((word, at)),
            _ => rows.push((at.center().y, vec![(word, at)])),
        }
    }
    for (_, row) in &mut rows {
        row.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    }
    rows
}

/// The first words of each row, from the top.
fn names(h: &Harness<'_, Arranged>) -> Vec<String> {
    (column(h).into_iter())
        .map(|(_, row)| row[0].0.clone())
        .collect()
}

/// The words of the row named `name` after its name, and where they lie.
fn beside(h: &Harness<'_, Arranged>, name: &str) -> Vec<(String, Rect)> {
    let mut rows = column(h).into_iter().map(|(_, row)| row);
    let row = rows.find(|row| row[0].0 == name);
    row.unwrap_or_else(|| panic!("no row named {name}"))
        .split_off(1)
}

fn said(h: &Harness<'_, Arranged>, name: &str) -> Vec<String> {
    beside(h, name).into_iter().map(|(word, _)| word).collect()
}

/// A frame's rows, as the graph laid them out.
fn rows(h: &Harness<'_, Arranged>) -> Vec<f32> {
    let layout = &h.state().shown.as_ref().expect("a frame drawn").layout;
    layout.order.iter().map(|&r| layout.row(r).top()).collect()
}

/// The items the decode has let out, and its tables: another after something decoded again.
fn decoded(h: &Harness<'_, Arranged>) -> (u64, Recipe) {
    let d = &h.state().decode;
    let run = d.lock().run;
    (run, d.recipe())
}

/// Presses at `from` and moves to `y` down the screen in steps, the button held.
fn hold(h: &mut Harness<'_, Arranged>, from: Pos2, y: f32) {
    h.event(egui::Event::PointerMoved(from));
    h.step();
    crate::tests::button(h, from, true);
    h.step();
    for k in 1..=6 {
        let y = from.y + (y - from.y) * k as f32 / 6.0;
        h.event(egui::Event::PointerMoved(Pos2::new(from.x, y)));
        h.step();
    }
}

/// While the rows are shaped every decoder is open, without a chevron, and its rows stand in a
/// group with its wires: a group has one head, over the decoder.
#[test]
fn shaped_a_decoder_is_open_under_its_groups_one_head() {
    let mut h = arranged(SWD_TABLE);
    let mut shape = crate::ShapeState::default();
    let both = (0..4).map(|c| h.state().lanes[c]).collect();
    shape.set_groups(vec![("both".into(), both), ("none".into(), vec![])]);
    h.state_mut().shape = Some(shape);
    h.run_steps(3);
    let layout = &h.state().shown.as_ref().unwrap().layout;
    assert_eq!((layout.lanes.len(), layout.held.len()), (4, 6));
    let [head] = &layout.heads[..] else {
        panic!("{:?}", layout.heads);
    };
    assert_eq!(head.rect.bottom(), layout.held[0].top());
    assert!(h.query_by_label("SWD's rows").is_none());
}

/// What a screen reader is told of SWD's chevron, which kittest's nodes don't say.
#[derive(Default)]
struct Expanded(Option<bool>);

impl egui::Plugin for Expanded {
    fn debug_name(&self) -> &'static str {
        "expanded"
    }

    fn output_hook(&mut self, _: &egui::Context, output: &mut egui::FullOutput) {
        let nodes = (output.platform_output.accesskit_update.iter()).flat_map(|u| &u.nodes);
        self.0 = (nodes.map(|(_, node)| node))
            .find(|n| n.label() == Some("SWD's rows"))
            .and_then(|n| n.is_expanded());
    }
}

/// Shut, a decoder is one row in its wires' place, named before them. Its chevron opens its wires
/// and its other rows under it, and shuts them again; open, it has its own row's name after it.
#[test]
fn a_chevron_opens_a_decoders_rows_and_shuts_them_again() {
    let mut h = arranged(SWD_TABLE);
    h.ctx.add_plugin(Expanded::default());
    h.step();
    let expanded = |h: &Harness<'_, Arranged>| h.ctx.plugin::<Expanded>().lock().0;
    let shut = ["SWD", "CLK2", "DIO2"];
    let state = |h: &Harness<'_, Arranged>| (names(h), expanded(h));
    let is = |rows: &[&str], on| (rows.iter().map(|r| r.to_string()).collect(), Some(on));
    assert_eq!(state(&h), is(&shut, false));
    assert_eq!(said(&h, "SWD"), ["SWCLK SWDIO"]);
    assert!(h.state().decoded.opened().is_empty());
    h.get_by_label("SWD's rows").click();
    h.run_steps(2);
    let open = [
        "SWD",
        "SWCLK",
        "SWDIO",
        // The key of who drives it, on two lines.
        "probe",
        "neither",
        "parts",
        "after ack",
        "errors",
        "WAIT runs",
        "bits",
        "CLK2",
        "DIO2",
    ];
    assert_eq!(state(&h), is(&open, true));
    assert_eq!(h.state().decoded.opened(), ["swd"]);
    assert_eq!(said(&h, "SWD"), ["transfers"]);
    h.get_by_label("SWD's rows").click();
    h.run_steps(2);
    assert_eq!(state(&h), is(&shut, false));
}

/// The key of who drives a wire stands under its name where one of them has a look of its own, and is
/// left out where all draw alike. A note that paints no channel by name paints every one.
#[test]
fn a_wire_has_a_key_where_who_drives_it_draw_apart() {
    const TARGET: &str = "[[role]]\nname = \"target\"\nlabel = \"chip\"\ndash = [2, 1]\n";
    const PAINT: &str = "[[annotation]]\nid = \"p\"\nstart = 0\nend = 40000\npaint = \"target\"\n";
    let rows = |annotations: &str| {
        let mut h = annotated(SWD_TABLE, annotations);
        let palette = &mut h.state_mut().palette;
        palette.roles.clear();
        palette.trace = Some(palette.ink);
        h.state_mut().decoded.unfold("swd", true);
        still(&mut h);
        let all = names(&h);
        let after = |name: &str| {
            let at = all.iter().position(|n| n == name).unwrap() + 1;
            all.get(at).cloned().unwrap_or_default()
        };
        ["SWCLK", "SWDIO", "CLK2", "DIO2"].map(after)
    };
    assert_eq!(rows(""), ["SWDIO", "parts", "DIO2", ""]);
    assert_eq!(rows(TARGET), ["SWDIO", "chip", "DIO2", ""]);
    let painted = rows(&format!("{TARGET}{PAINT}"));
    assert_eq!(painted, ["chip", "chip", "chip", "chip"]);
}

/// On every channel, the first decoder to come is open with its wires; folded it stays so while the
/// decoders change, and once every one is out the next is the first again. A host is told what is open
/// only where that isn't as it opens by itself.
#[test]
fn the_first_decoder_opens_by_itself_where_no_trace_is_in_sight() {
    let two = arranged(super::TWO);
    assert_eq!(two.state().decoded.opened().len(), 1);
    assert_eq!(names(&two)[..3], ["SWD", "SWCLK", "SWDIO"]);

    let mut h = arranged("");
    h.state_mut().lanes = vec![0, 1];
    still(&mut h);
    assert_eq!(names(&h), ["SWCLK", "SWDIO"]);
    let change = |h: &mut Harness<'_, Arranged>, change: Change| {
        h.state_mut().decoded.decoders.change = Some(change);
        still(h);
    };
    let swd = || Change::Add(Recipe::parse(SWD_TABLE).unwrap());
    change(&mut h, swd());
    let is_open = |h: &Harness<'_, Arranged>| {
        let state = &h.state().decoded;
        assert_eq!(
            state.opened() == ["swd"],
            names(h).len() > 1,
            "{:?}",
            names(h)
        );
        (
            !state.opened().is_empty(),
            state.left_open().map(<[_]>::len),
        )
    };
    assert_eq!(is_open(&h), (true, None));
    for now in [(false, Some(0)), (true, None), (false, Some(0))] {
        h.get_by_label("SWD's rows").click();
        h.run_steps(2);
        assert_eq!(is_open(&h), now);
    }
    let clock = "[[decode]]\nid = \"clock\"\ndecoder = \"clock\"\nversion = 1\ninputs = { clock = \"CLK2\" }\n";
    change(&mut h, Change::Add(Recipe::parse(clock).unwrap()));
    change(&mut h, Change::Remove(1));
    assert_eq!(is_open(&h), (false, Some(0)));
    h.state_mut().decoded.open(None);
    h.run_steps(2);
    assert_eq!(is_open(&h), (true, None));

    h.state_mut().decoded.unfold("swd", false);
    change(&mut h, Change::Remove(0));
    change(&mut h, swd());
    assert_eq!(is_open(&h), (true, None));
}

/// Hidden as it comes, it opens by itself once it has a row.
#[test]
fn a_hidden_decoder_opens_by_itself_as_it_is_shown() {
    let mut h = arranged(SWD_TABLE);
    h.state_mut().lanes = vec![0, 1];
    h.state_mut().decoded = DecodeState::default();
    h.state_mut().decoded.hide(vec!["swd".into()]);
    still(&mut h);
    assert_eq!(names(&h)[..2], ["SWCLK", "SWDIO"]);
    h.state_mut().decoded.hide_rows("swd", false);
    h.run_steps(2);
    assert_eq!(names(&h)[..3], ["SWD", "SWCLK", "SWDIO"]);
}

/// The ends of the lines beside the names, those of the trees of decoders.
fn tree_lines(h: &Harness<'_, Arranged>) -> Vec<[Pos2; 2]> {
    let rule = palette().rule;
    (flat(&h.output().shapes).iter())
        .filter_map(|s| match s.shape {
            egui::Shape::LineSegment { points, stroke } if stroke.color == rule => Some(points),
            _ => None,
        })
        .filter(|[a, _]| a.x < 40.0)
        .collect()
}

/// Decoders that share a wire stand under one set of wires, joined to them by lines, and one that
/// reads another under that one. A decoder alone on its wires has no lines, open or shut.
#[test]
fn decoders_that_share_wires_are_a_tree_under_them() {
    let mut h = arranged(SESSIONS_CLOCK);
    let tree = [
        "SWCLK",
        "SWDIO",
        "probe",
        "SWD",
        "SWD sessions",
        "Clock",
        "CLK2",
        "DIO2",
    ];
    assert_eq!(names(&h), tree);
    assert_eq!(said(&h, "SWD sessions"), ["on SWD"]);
    assert_eq!(said(&h, "SWD"), [""; 0], "its wires are over it");
    // Down from the wires and from SWD, and where each ends.
    let middle = |h: &Harness<'_, Arranged>, name: &str| {
        let rows = column(h);
        rows.iter().find(|(_, row)| row[0].0 == name).unwrap().0
    };
    let drawn = tree_lines(&h);
    let (down, across): (Vec<_>, Vec<_>) = drawn.iter().partition(|[a, b]| a.x == b.x);
    let to = |[_, b]: &[Pos2; 2]| b.y;
    let clock = middle(&h, "Clock");
    let sessions = middle(&h, "SWD sessions");
    assert_eq!(
        down.iter().copied().map(to).collect::<Vec<_>>(),
        [clock, sessions]
    );
    let ends: Vec<f32> = across.iter().copied().map(to).collect();
    // The wire's row has its key under its name: the line goes to the row's middle.
    assert_eq!(ends.len(), 4);
    assert_eq!(ends[1..], [middle(&h, "SWD"), clock, sessions]);
    for k in [2, 1] {
        h.state_mut().decoded.decoders.change = Some(crate::decode::Change::Remove(k));
        still(&mut h);
    }
    assert_eq!(names(&h), ["SWD", "CLK2", "DIO2"]);
    assert_eq!(tree_lines(&h), [[Pos2::ZERO; 2]; 0]);
}

/// A decoder's grip takes it and its wires past another decoder as the pointer passes that one's
/// middle, and the host is told of both wires. Nothing decodes again, and the recipe stays.
#[test]
fn a_decoders_grip_moves_it_with_its_wires_and_decodes_nothing_again() {
    let mut h = arranged(super::TWO);
    h.state_mut().decoded.open(Some(vec![]));
    still(&mut h);
    assert_eq!(names(&h), ["SWD", "SWD"]);
    assert_eq!(said(&h, "SWD"), ["SWCLK SWDIO"]);
    let before = decoded(&h);
    let grips: Vec<Rect> = h.get_all_by_label("Move SWD").map(|n| n.rect()).collect();
    // Short of the second's middle, then past it.
    hold(&mut h, grips[0].center(), grips[1].center().y - 2.0);
    assert_eq!(h.state().order, [0, 1, 2, 3]);
    h.event(egui::Event::PointerMoved(
        grips[1].center() + egui::vec2(0.0, 2.0),
    ));
    h.run_steps(2);
    assert_eq!(h.state().order, [2, 3, 0, 1]);
    crate::tests::button(&mut h, grips[1].center(), false);
    h.run_steps(2);
    assert_eq!(said(&h, "SWD"), ["CLK2 DIO2"]);
    assert_eq!(decoded(&h), before);
}

/// Escape while a grip is held puts its decoder back where the drag began, and the rest of the
/// drag moves nothing.
#[test]
fn escape_while_a_grip_is_held_puts_its_rows_back() {
    let mut h = arranged(SWD_TABLE);
    let grip = h.get_by_label("Move SWD").rect().center();
    let last = *rows(&h).last().unwrap() + 20.0;
    hold(&mut h, grip, last);
    assert_eq!(h.state().order, [2, 3, 0, 1]);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().order, [0, 1, 2, 3]);
    h.event(egui::Event::PointerMoved(Pos2::new(grip.x, last - 1.0)));
    h.run_steps(2);
    assert_eq!(h.state().order, [0, 1, 2, 3]);
    crate::tests::button(&mut h, Pos2::new(grip.x, last), false);
    h.run_steps(2);
    assert_eq!(h.state().order, [0, 1, 2, 3]);
}

/// With the focus on a grip ↓ and ↑ move its rows one place and the focus stays on it, and at the
/// list's ends they move nothing.
#[test]
fn the_arrows_move_the_rows_of_the_grip_with_the_focus() {
    let mut h = arranged(SWD_TABLE);
    h.get_by_label("Move SWD").focus();
    h.run_steps(2);
    let mut seen = vec![];
    for key in [
        egui::Key::ArrowUp,
        egui::Key::ArrowDown,
        egui::Key::ArrowDown,
    ] {
        h.key_press(key);
        h.run_steps(2);
        seen.push(h.state().order.clone());
    }
    assert_eq!(seen, [[0, 1, 2, 3], [2, 0, 1, 3], [2, 3, 0, 1]]);
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(h.state().order, [2, 3, 0, 1]);
    h.key_press(egui::Key::ArrowUp);
    h.run_steps(2);
    assert_eq!(h.state().order, [2, 0, 1, 3]);
}

/// A decoder's sheet moves its rows with their wires a place at a time, off where they have nowhere to
/// go, and keeps them at the top. It stays open, and the entry pressed has the focus still, though it
/// then says the other thing. It has none of them where the host doesn't ask for them.
#[test]
fn a_decoders_sheet_moves_its_rows_and_keeps_them_at_the_top() {
    const UP: &str = "Move up";
    const DOWN: &str = "Move down";
    const KEEP: &str = "Keep it at the top";
    const LET: &str = "Let it scroll with the rest";
    let mut h = arranged(SWD_TABLE);
    open_form(&mut h, "SWD");
    assert!(h.query_by_label("Take it off").is_some());
    assert!(
        [UP, DOWN, KEEP]
            .iter()
            .all(|w| h.query_by_label(w).is_none())
    );
    h.state_mut().places = true;
    h.run_steps(SHEET_STEPS);
    let off =
        |h: &Harness<'_, Arranged>, words| h.get_by_label(words).accesskit_node().is_disabled();
    let place = |h: &Harness<'_, Arranged>, words| h.get_by_label(words).rect();
    let press = |h: &mut Harness<'_, Arranged>, words| {
        let was = place(h, "Take it off");
        h.get_by_label(words).click();
        h.run_steps(SHEET_STEPS);
        assert_eq!(
            place(h, "Take it off"),
            was,
            "the sheet stays as its row goes"
        );
        (h.state().order.clone(), h.state().kept)
    };
    assert!(off(&h, UP) && !off(&h, DOWN));
    assert_eq!(press(&mut h, DOWN), (vec![2, 0, 1, 3], 0));
    assert!(!off(&h, UP) && !off(&h, DOWN));
    assert_eq!(press(&mut h, DOWN), (vec![2, 3, 0, 1], 0));
    assert!(!off(&h, UP) && off(&h, DOWN));
    for _ in 0..2 {
        press(&mut h, UP);
    }
    assert_eq!(press(&mut h, KEEP), (vec![0, 1, 2, 3], 2));
    assert!(off(&h, UP) && off(&h, DOWN), "it is alone at the top");
    assert!(h.get_by_label(LET).accesskit_node().is_focused());
    assert_eq!(press(&mut h, LET), (vec![0, 1, 2, 3], 0));
    assert!(h.get_by_label(KEEP).accesskit_node().is_focused());
}

/// While the rows are shaped each channel's has a place of its own among its group's, a decoder's
/// wires too, and none can be kept.
#[test]
fn shaped_each_channel_has_a_place_among_its_groups() {
    let mut h = arranged(SWD_TABLE);
    let whole = |h: &Harness<'_, Arranged>, c| {
        let place = h.state().shown.as_ref().unwrap().place_of(c);
        place.expect("a row").clone()
    };
    let of = |h: &Harness<'_, Arranged>, c| {
        let place = whole(h, c);
        let to = |m: Option<crate::RowsMoved>| m.map(|m| (m.channels, m.before));
        (place.channels, place.kept, to(place.up), to(place.down))
    };
    let swd = vec![0, 1];
    let down = Some((swd.clone(), Some(3)));
    assert_eq!(of(&h, 1), (swd, Some(false), None, down));
    let mut shape = crate::ShapeState::default();
    shape.set_groups(vec![("a".into(), vec![0, 1, 2]), ("b".into(), vec![3])]);
    h.state_mut().shape = Some(shape);
    h.run_steps(3);
    let to = |c, before| Some((vec![c], Some(before)));
    assert_eq!(of(&h, 0), (vec![0], None, None, to(0, 2)));
    assert_eq!(of(&h, 1), (vec![1], None, to(1, 0), to(1, 3)));
    assert_eq!(of(&h, 2), (vec![2], None, to(2, 1), None));
    assert_eq!(of(&h, 3), (vec![3], None, None, None));
}

/// Moved, a row slides to its place, quick at first, each frame on the way asking for the next;
/// with motion off it is there at once.
#[test]
fn a_moved_row_slides_to_its_place_and_with_motion_off_is_there_at_once() {
    let mut h = arranged(SWD_TABLE);
    let top = |h: &Harness<'_, Arranged>| {
        let layout = &h.state().shown.as_ref().unwrap().layout;
        layout.held[0].top()
    };
    let asked = |h: &Harness<'_, Arranged>| {
        (h.output().viewport_output.get(&egui::ViewportId::ROOT))
            .is_some_and(|v| v.repaint_delay.is_zero())
    };
    h.get_by_label("Move SWD").focus();
    h.run_steps(2);
    let mut run = |motion: bool, key: egui::Key| {
        h.state_mut().motion = motion;
        let mut tops = vec![top(&h)];
        let mut quiet = vec![];
        h.key_press(key);
        for _ in 0..30 {
            h.step();
            if tops.last() != Some(&top(&h)) {
                tops.push(top(&h));
                if !asked(&h) {
                    quiet.push(top(&h));
                }
            }
        }
        (tops, quiet)
    };
    let (tops, quiet) = run(true, egui::Key::ArrowDown);
    let (first, last) = (tops[0], *tops.last().unwrap());
    assert!(tops.len() > 4 && tops.is_sorted(), "{tops:?}");
    assert!(quiet.iter().all(|&q| q == last), "{quiet:?} of {tops:?}");
    let third = tops[tops.len() / 3];
    assert!(third - first > (last - first) / 2.0, "{tops:?}");
    let (tops, _) = run(false, egui::Key::ArrowUp);
    assert_eq!(tops, [last, first]);
}

/// The pointer on CLK2's grip until its tooltip shows.
fn grip_said(face: bool) -> Harness<'static, Arranged> {
    let mut h = arranged(SWD_TABLE);
    #[cfg(feature = "face")]
    if face {
        escapement_tickwave_desktop::install(&h.ctx);
        h.run_steps(2);
    }
    #[cfg(not(feature = "face"))]
    let _ = face;
    let grip = h.get_by_label("Move CLK2").rect();
    h.hover_at(grip.center());
    h.run_steps(60);
    h
}

#[test]
fn a_grips_tooltip_names_its_keys_in_words_where_the_font_lacks_arrows() {
    let h = grip_said(false);
    h.get_by_label("Move CLK2: drag it up or down, or press the up or down arrow");
}

#[cfg(feature = "face")]
#[test]
fn in_the_desktop_face_a_grips_tooltip_names_its_keys_by_arrows() {
    let h = grip_said(true);
    h.get_by_label("Move CLK2: drag it up or down, or press \u{2191} or \u{2193}");
}

/// A decoder kept at the top is drawn there over the rows that pass under it, takes the pointer, and
/// opens and shuts; and one that passes under a kept row neither shows there nor takes a press.
#[test]
fn a_decoder_kept_at_the_top_is_whole_there_and_one_under_a_kept_row_is_not() {
    // Where its items' words are drawn, clipped.
    let words = |h: &Harness<'_, Arranged>| -> Vec<Rect> {
        let left = h.state().shown.as_ref().unwrap().plot.start;
        (flat(&h.output().shapes).iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with("Write DP") => {
                    let at = Rect::from_min_size(t.pos, t.galley.size()).intersect(s.clip_rect);
                    (at.left() > left && at.is_positive()).then_some(at)
                }
                _ => None,
            })
            .collect()
    };
    let mut h = arranged(SWD_TABLE);
    let (row, lane) = (over(&h, 2_110.0), rows(&h)[1]);
    let there = words(&h);
    assert!(!there.is_empty() && lane > row.y);
    let host = h.state_mut();
    (host.kept, host.from) = (1, 40.0);
    h.run_steps(3);
    let at = over(&h, 2_110.0);
    assert!(
        at.y > row.y + 20.0 && rows(&h)[1] < at.y,
        "the clock passes under it"
    );
    let by = egui::vec2(0.0, at.y - row.y);
    let moved: Vec<Rect> = there.iter().map(|r| r.translate(by)).collect();
    assert_eq!(words(&h), moved);
    assert_eq!(names(&h)[0], "SWD");
    crate::tests::click(&mut h, at);
    h.run_steps(2);
    let id = first_write(&h).id;
    let chosen = &h.state().decoded.chosen;
    assert_eq!(chosen.selected, Some((0, id)));
    assert!(chosen.row.is_some_and(|row| row.kept));
    h.get_by_label("SWD's rows").click();
    h.run_steps(2);
    assert_eq!(h.state().decoded.opened(), ["swd"]);

    // CLK2 kept, and the decoder under it.
    let mut h = arranged(SWD_TABLE);
    let host = h.state_mut();
    (host.order, host.kept, host.from) = (vec![2, 0, 1, 3], 1, 40.0);
    h.run_steps(3);
    let (l, at) = (&h.state().shown.as_ref().unwrap().layout, over(&h, 2_110.0));
    let kept = l.lanes[l.lanes.len() - 2];
    assert!(kept.contains(at), "the decoder's middle is under the clock");
    let foot = kept.bottom();
    assert!(words(&h).iter().all(|r| r.top() >= foot));
    assert_eq!(names(&h)[0], "CLK2");
    crate::tests::click(&mut h, at);
    h.run_steps(2);
    assert_eq!(h.state().decoded.chosen.selected, None);
}

/// Where the pointer is over tick `t`, on the first decoder's row.
fn over(h: &Harness<'_, Arranged>, t: f64) -> Pos2 {
    let shown = h.state().shown.as_ref().unwrap();
    let across = (t / 40_000.0) as f32 * (shown.plot.end - shown.plot.start);
    Pos2::new(shown.plot.start + across, shown.layout.held[0].center().y)
}

/// What the corner over the names says, from the left.
fn corner(h: &Harness<'_, Arranged>) -> Vec<String> {
    let shown = h.state().shown.as_ref().expect("a frame drawn");
    let (left, top) = (shown.plot.start - 20.0, shown.layout.plot.top());
    let mut said: Vec<(f32, String)> = (flat(&h.output().shapes).iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if t.pos.y < top && t.pos.x < left && s.clip_rect.contains(t.pos) =>
            {
                Some((t.pos.x, t.galley.text().replace('\u{a0}', " ")))
            }
            _ => None,
        })
        .collect();
    said.sort_by(|a, b| a.0.total_cmp(&b.0));
    said.into_iter().map(|s| s.1).collect()
}

/// The first of SWD's items over its line, a write from 2,010 to 13,510 ns.
fn first_write(h: &Harness<'_, Arranged>) -> escapement_tickwave_decode::Item {
    let g = h.state().decode.lock();
    let crate::decode::Phase::Running(r) = &g.phase else {
        panic!("running");
    };
    let items = r.source(0, &(0..40_000)).items;
    let ends = items.values().find(|i| i.end.is_some());
    ends.expect("an item").clone()
}

/// Under the pointer a decoder reads its item and a wire its level, and the corner says when. A
/// decoder without an item there reads nothing, and its wires' names stand in the reading's place.
#[test]
fn the_names_read_what_is_under_the_pointer() {
    let mut h = arranged(SWD_TABLE);
    let read = |h: &mut Harness<'_, Arranged>, t: f64| {
        let at = over(h, t);
        h.hover_at(at);
        h.run_steps(3);
        [said(h, "SWD"), said(h, "CLK2"), corner(h)]
    };
    let words = |w: [&str; 3]| w.map(|w| vec![w.to_owned()]);
    assert_eq!(
        read(&mut h, 2_110.0),
        words(["Write DP 0x08: OK", "low", "2.109 µs"])
    );
    assert_eq!(
        read(&mut h, 39_000.0),
        words(["Read AP 0x0C: OK", "high", "38.999 µs"])
    );
    assert_eq!(
        read(&mut h, 1_000.0),
        words(["SWCLK SWDIO", "low", "999 ns"])
    );
}

/// With the pointer off the plot the names read the selected item: its words, a wire's level where
/// it starts, and in the corner when it was and for how long. Its span is washed down every row.
#[test]
fn the_names_read_the_selected_item_while_the_pointer_is_elsewhere() {
    let mut h = arranged(SWD_TABLE);
    let item = first_write(&h);
    h.hover_at(Pos2::new(5.0, 690.0));
    h.run_steps(3);
    assert_eq!((said(&h, "CLK2"), corner(&h)), (vec![], vec![]));
    let washed = |h: &Harness<'_, Arranged>| -> Vec<Rect> {
        let shown = h.state().shown.as_ref().unwrap();
        let x = |t: i64| {
            let width = shown.plot.end - shown.plot.start;
            shown.plot.start + t as f32 / 40_000.0 * width
        };
        let (from, to) = (x(item.start), x(item.end.unwrap()));
        (flat(&h.output().shapes).iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if (r.rect.left() - from).abs() < 1.0 && (r.rect.right() - to).abs() < 1.0 =>
                {
                    Some(r.rect.intersect(s.clip_rect))
                }
                _ => None,
            })
            .filter(|r| r.height() > 60.0)
            .collect()
    };
    assert_eq!(washed(&h), []);
    h.state_mut().decoded.chosen.selected = Some((0, item.id));
    h.run_steps(3);
    assert_eq!(said(&h, "SWD"), ["Write DP 0x08: OK"]);
    assert_eq!(
        (said(&h, "CLK2"), said(&h, "DIO2")),
        (vec!["low".into()], vec!["low".into()])
    );
    assert_eq!(corner(&h), ["2.010 µs", "for", "11.500 µs"]);
    let layout = &h.state().shown.as_ref().unwrap().layout;
    let [wash] = washed(&h)[..] else {
        panic!("{:?}", washed(&h));
    };
    let last = *layout.order.last().unwrap();
    assert!(wash.top() <= layout.held[0].top() && wash.bottom() >= layout.row(last).bottom());
    // The pointer's reading takes its place, and the wash stays.
    let at = over(&h, 39_000.0);
    h.hover_at(at);
    h.run_steps(3);
    assert_eq!(
        (said(&h, "SWD"), washed(&h).len()),
        (vec!["Read AP 0x0C: OK".into()], 1)
    );
}

/// The whole recording over the rows has a mark of what is selected along its top, wherever the
/// window is, and none of nothing.
#[test]
fn what_is_selected_is_marked_in_the_whole_recording() {
    let mut h = arranged(SWD_TABLE);
    h.state_mut().over = true;
    h.run_steps(3);
    let item = first_write(&h);
    let marks = |h: &Harness<'_, Arranged>| -> Vec<Rect> {
        let layout = &h.state().shown.as_ref().unwrap().layout;
        let strip = layout.overview.expect("the strip");
        (flat(&h.output().shapes).iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == palette().ink && strip.contains_rect(r.rect) => {
                    Some(r.rect.translate(-strip.min.to_vec2()))
                }
                _ => None,
            })
            .collect()
    };
    assert_eq!(marks(&h), []);
    h.state_mut().decoded.chosen.selected = Some((0, item.id));
    h.run_steps(3);
    let layout = &h.state().shown.as_ref().unwrap().layout;
    let width = f64::from(layout.overview.unwrap().width());
    let extent = h.state().viewer.answer().unwrap().extent.clone().unwrap();
    let middle = (item.start + item.end.unwrap()) / 2 - extent.start;
    let x = (middle as f64 / (extent.end - extent.start) as f64 * width) as f32;
    let [mark] = marks(&h)[..] else {
        panic!("one mark: {:?}", marks(&h));
    };
    assert!(
        (mark.center().x - x.max(1.5)).abs() < 0.5,
        "{mark:?} at {x}"
    );
    assert_eq!(mark.top(), 0.0);
    h.state_mut().state.window = Window::At(30_000..40_000);
    h.run_steps(3);
    assert_eq!(marks(&h), [mark]);
}

/// A name too long for its cell is cut before what the row reads is, and shown whole where the
/// pointer rests on it.
#[test]
fn a_long_name_is_cut_before_its_reading_and_whole_under_the_pointer() {
    const NAME: &str = "a second clock with a very long name indeed";
    let mut h = arranged(SWD_TABLE);
    h.state_mut().names = vec![(2, NAME)];
    let at = over(&h, 39_000.0);
    h.hover_at(at);
    h.run_steps(3);
    let rows = column(&h);
    let (_, row) = &rows[1];
    let [(name, name_at), (reading, reading_at)] = &row[..] else {
        panic!("{row:?}");
    };
    assert!(
        name.starts_with("a second") && name.ends_with('\u{2026}'),
        "{name}"
    );
    assert_eq!(reading, "high");
    assert!(
        name_at.right() < reading_at.left(),
        "{name_at} {reading_at}"
    );
    assert!(h.query_by_label(NAME).is_none());
    h.hover_at(name_at.center());
    h.run_steps(60);
    h.get_by_label(NAME);
}

/// A decoder's name says on hover where its items come from while that isn't the decode record
/// alone, and how far the pass is.
#[test]
fn a_decoders_name_says_what_the_decode_record_leaves_to_the_pass() {
    let named = |h: &mut Harness<'_, Arranged>| {
        let at = h.get_by_label("SWD").rect().center();
        h.hover_at(at);
        h.run_steps(60);
    };
    let mut h = arranged(SWD_TABLE);
    named(&mut h);
    let said = h.get_by_label_contains("its ports and settings");
    let said = said.accesskit_node().value().unwrap_or_default();
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(lines[0], "SWD: its ports and settings");
    assert!(lines[1].starts_with("From the pass, as "), "{lines:?}");
    assert!(lines[2].starts_with("decoded: "), "{lines:?}");
    assert_eq!(lines.len(), 3, "{lines:?}");

    let file = record::decoded(&two_sources(), SWD_TABLE, 1 << 12);
    let mut h = arranged_from(file, SWD_TABLE, "");
    named(&mut h);
    h.get_by_label("SWD: its ports and settings");
}

/// A decoder's wires have no row while it is shut, and the lane of notes still has what is noted on
/// them, since the host shows them.
#[test]
fn a_shut_decoders_wires_have_no_row_and_keep_their_notes() {
    let note = "[[annotation]]\nid = \"a\"\nstart = 20_000\nlabel = \"on the wire\"\n\
                channels = [\"SWDIO\"]\n";
    let mut h = annotated(SWD_TABLE, note);
    let shown = |h: &Harness<'_, Arranged>| {
        let layout = &h.state().shown.as_ref().unwrap().layout;
        let lane = layout.notes.expect("the lane of notes");
        let noted = (flat(&h.output().shapes).iter()).any(|s| match &s.shape {
            egui::Shape::Text(t) => t.galley.text() == "on the wire" && lane.contains(t.pos),
            _ => false,
        });
        (layout.lanes.len(), noted)
    };
    assert_eq!(shown(&h), (2, true));
    h.state_mut().decoded.open(Some(vec!["swd".into()]));
    h.run_steps(3);
    assert_eq!(shown(&h), (4, true));
    h.state_mut().decoded.open(Some(vec![]));
    h.state_mut().lanes = vec![0, 2, 3];
    let t = Instant::now();
    while shown(&h) != (2, false) {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "SWDIO hidden by the host: {:?}",
            shown(&h)
        );
        h.step();
    }
}
