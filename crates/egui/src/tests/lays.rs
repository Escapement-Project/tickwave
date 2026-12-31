//! The persistence views a reader sets up (`Lays`) where nothing is decoded, drawn by a graph and a
//! shelf of the host's own: when the foot offers one, and one of a recording still being written.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_present::persistence::{Anchor, By};
use escapement_tickwave_view::format::annotations::persistence::{Edge, SpanOf};

use super::live::Live;
use super::persistence::pictures;
use super::{Capture, DIO3, Gate, Opens, flat, gated, palette};
use crate::shelf::{Shelf, ShelfState};
use crate::{
    Cursors, Folded, Graph, Lays, Overview, Shown, ViewState, Viewer, ViewerOptions, Wheel,
};

struct Host {
    viewer: Option<Viewer>,
    state: ViewState,
    shelf: ShelfState,
    lays: Lays,
    cursors: Cursors,
    lanes: Vec<usize>,
    wheel: Wheel,
    /// `Overview::quiet`.
    quiet: Option<Duration>,
    shown: Option<Shown>,
    /// A menu of the host's on C, asked for at this tick, and the stretch from A to B.
    menu: Option<(i64, Option<Range<i64>>)>,
    /// How many frames said that they changed something.
    changes: usize,
}

type H = Harness<'static, Host>;

fn host(lanes: &[usize]) -> H {
    host_of(lanes, vec2(1000.0, 600.0), false)
}

fn host_of(lanes: &[usize], size: egui::Vec2, drawn: bool) -> H {
    let state = Host {
        viewer: None,
        state: ViewState::default(),
        shelf: ShelfState::default(),
        lays: Lays::default(),
        cursors: Cursors::default(),
        lanes: lanes.to_vec(),
        wheel: Wheel::Zooms,
        quiet: None,
        shown: None,
        menu: None,
        changes: 0,
    };
    let builder = Harness::builder().with_size(size);
    let builder = if drawn { builder.wgpu() } else { builder };
    builder.with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, v: &mut Host| {
            let Some(viewer) = &v.viewer else { return };
            let palette = palette();
            let overview = Overview {
                quiet: v.quiet,
                ..Overview::default()
            };
            let room = v.shelf.room(ui.available_rect_before_wrap());
            let graph = Graph::lanes_only(viewer, &mut v.state, &palette)
                .lanes(&v.lanes)
                .names_column(true)
                .wheel(v.wheel)
                .motion(false)
                .overview(overview)
                .cursors(&mut v.cursors)
                .height(room.above.height())
                .lays(&mut v.lays);
            let response = ui.add(graph);
            v.changes += usize::from(response.changed());
            v.shown = Graph::shown(&response);
            if let Some(shown) = &v.shown {
                let shelf = Shelf::new(&palette, &mut v.shelf, viewer, shown, response.id);
                shelf.lays(&mut v.lays).show(ui, room);
            }
            if let Some((tick, within)) = v.menu.clone() {
                egui::Window::new("menu").show(ui.ctx(), |ui| {
                    let at = v.lays.near(viewer, "C", Some(tick));
                    v.lays.entry(ui, viewer, None, &at, within);
                });
            }
        },
        state,
    )
}

fn folded(h: &H) -> Option<Folded> {
    h.state().shown.as_ref()?.persistence.clone()
}

fn until(h: &mut H, what: &str, done: impl Fn(&H) -> bool) {
    let t = Instant::now();
    while !done(h) {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "{what}: {:?}",
            folded(h)
        );
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Steps until the view that shows has folded all there is.
fn full(h: &mut H) -> Folded {
    h.run_steps(2);
    until(h, "folded", |h| folded(h).is_some_and(|f| f.complete));
    h.run_steps(2);
    folded(h).unwrap()
}

/// Presses the button called `name`.
fn press(h: &mut H, name: &str) {
    h.get_by_role_and_label(Role::Button, name).click();
    h.run_steps(3);
}

/// A finished recording of one analog channel, `notes` notes of a kind over it.
fn analog(notes: usize) -> Viewer {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let kind = DeclaredKind::analog("V".into(), Ratio::integer(1).unwrap(), AnalogCoding::F32);
    let channels = vec![DeclaredChannel::new("rail".into(), kind)];
    let source = SourceHeader::new(SourceFormat::Other("t".into()), timebase);
    let declared = Declaration::new(timebase, channels, vec![source]);
    let mut w = Writer::new(declared, WriteOptions::default()).unwrap();
    w.run(0, 0, 0).unwrap();
    for i in 0..4_000 {
        w.sample(0, (i % 100) as f32).unwrap();
    }
    let mut file = w.take_output();
    file.extend(w.finish(4_000, &[], Finish::default()).unwrap().tail);
    let id = escapement_tickwave_format::decode::Footer::parse_file(&file);
    let id = id.unwrap().header.content_id;
    let mut sidecar = format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n");
    for n in 0..notes {
        let at = 500 + 900 * n;
        sidecar += &format!("[[annotation]]\nid = \"dip-{n}\"\nkind = \"dip\"\nstart = {at}\n\n");
    }
    let file: Arc<[u8]> = file.into();
    let open = move || Ok(Arc::new(Arc::clone(&file)) as _);
    let ctx = egui::Context::default();
    let options = ViewerOptions::default();
    Viewer::open_bytes(&ctx, open, options, Some((&sidecar, &[]))).unwrap()
}

/// There is no entry where there is nothing to lay over itself, and there is one as soon as a note
/// has a kind.
#[test]
fn a_recording_with_nothing_to_lay_over_itself_has_no_entry() {
    let mut h = host(&[]);
    h.state_mut().viewer = Some(analog(0));
    h.run_steps(3);
    let entry = |h: &H| {
        h.query_by_role_and_label(Role::Button, "persistence")
            .is_some()
    };
    assert!(!entry(&h));
    let spans = [500..500, 1400..1400, 2300..2300];
    let none: &[String] = &[];
    let notes = spans.into_iter().map(|at| ("dip", none, at));
    h.state_mut().lays.noted(notes);
    h.run_steps(2);
    assert!(entry(&h));
}

/// Notes of a kind over an analog channel: the view is of the three of them.
#[test]
fn a_kind_of_note_is_laid_over_itself() {
    let mut h = host(&[]);
    h.state_mut().viewer = Some(analog(3));
    let none: &[String] = &[];
    let notes = [500..500, 1400..1400, 2300..2300].map(|at| ("dip", none, at));
    h.state_mut().lays.noted(notes.clone());
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "persistence").click();
    until(&mut h, "folded", |h| folded(h).is_some_and(|f| f.complete));
    let f = folded(&h).unwrap();
    assert_eq!((f.anchors[0].folded, f.window), (3, -360..1440));
    assert_eq!(h.state().lays.shown(), Some("dip"));

    // Left, the foot has how many until there are others.
    h.run_steps(2);
    let lays = &mut h.state_mut().lays;
    lays.show(None);
    assert_eq!(lays.named(By::Shown).unwrap().1, Some(3));
    lays.noted(notes[1..].to_vec());
    assert_eq!(lays.named(By::Shown).unwrap().1, None);
}

/// A host's place beside the strip goes with the strip while such a view is there.
#[test]
fn the_corner_stays_by_the_strip_over_a_view() {
    let mut h = host(&[]);
    h.state_mut().viewer = Some(analog(3));
    let none: &[String] = &[];
    let notes = [500..500, 1400..1400, 2300..2300].map(|at| ("dip", none, at));
    h.state_mut().lays.noted(notes);
    h.run_steps(2);
    let corner = |h: &H| h.state().shown.as_ref().unwrap().corner.unwrap();
    let rows = corner(&h);
    h.get_by_role_and_label(Role::Button, "persistence").click();
    until(&mut h, "folded", |h| folded(h).is_some());
    assert_eq!(corner(&h), rows);
    h.set_size(vec2(420.0, 700.0));
    h.run_steps(3);
    assert_eq!(corner(&h).name.right(), strip(&h).left());
    assert!(corner(&h).name.right() < rows.name.right());
}

/// The strip stays over a view that is opened before the first answer.
#[test]
fn a_view_opened_before_the_first_answer_has_the_strip() {
    let mut h = host(&[0, 1]);
    let gate = Arc::new(Gate::default());
    let _opens = Opens(Arc::clone(&gate));
    let viewer = gated(&h.ctx, clocked(300, &[]), &gate, false);
    gate.close();
    viewer.no_sketch();
    h.state_mut().viewer = Some(viewer);
    h.run_steps(2);
    let was = strip(&h);
    press(&mut h, "persistence");
    assert!(h.state().lays.shown().is_some());
    assert_eq!(strip(&h), was);
    let viewer = h.state().viewer.as_ref().unwrap();
    assert!(viewer.answer().is_none(), "all before the first answer");
}

/// A view of a recording being written takes in what comes, its picture there all along and its
/// window where it was.
#[test]
fn a_view_of_a_recording_being_written_grows_with_it() {
    let mut cap = Capture::new(1000, 10_000, |i| if i / 5 % 2 == 1 { 2_000_000 } else { 0 });
    cap.dio = true;
    let mut live = Live::new(cap);
    let snapshot = live.write(4000);
    let mut h = host(&[DIO3]);
    let viewer = Viewer::live(&h.ctx, &live.path, snapshot).unwrap();
    h.state_mut().viewer = Some(viewer);
    h.run_steps(3);
    let at = Anchor::Edge {
        channel: "DIO3".into(),
        edge: Edge::Rise,
    };
    h.state_mut().lays.lay(&at, None);
    until(&mut h, "folded", |h| folded(h).is_some_and(|f| f.complete));
    // Ten milliseconds a turn, five low and then five high.
    let f = folded(&h).unwrap();
    assert_eq!(
        (f.anchors[0].folded, f.window.clone()),
        (400, -4_000..16_000)
    );
    let snapshot = live.write(8000);
    h.state().viewer.as_ref().unwrap().update(snapshot);
    let t = Instant::now();
    while folded(&h).is_none_or(|f| f.anchors[0].folded < 800) {
        h.step();
        assert!(!pictures(&h).is_empty(), "went blank");
        assert!(t.elapsed() < Duration::from_secs(20), "{:?}", folded(&h));
        std::thread::sleep(Duration::from_millis(1));
    }
    let now = folded(&h).unwrap();
    assert_eq!((now.window, now.id), (f.window, f.id));

    // Left, the foot has its count until more comes.
    until(&mut h, "folded", |h| folded(h).is_some_and(|f| f.complete));
    let foot = |h: &H| h.state().lays.named(By::Shown).unwrap();
    h.state_mut().lays.show(None);
    h.run_steps(2);
    assert_eq!(foot(&h), ("DIO3 rises".to_owned(), Some(800)));
    let length = |h: &H| h.state().viewer.as_ref().unwrap().facts().length;
    let was = length(&h);
    let snapshot = live.write(12_000);
    h.state().viewer.as_ref().unwrap().update(snapshot);
    until(&mut h, "grown", |h| length(h) > was);
    h.run_steps(2);
    assert_eq!(foot(&h), ("DIO3 rises".to_owned(), None));
}

/// Over a view too, the strip's end says how long nothing has come, with a line under it for the host,
/// and a press there leaves the view's window as it was. There is nothing to follow.
#[test]
fn a_view_of_one_being_written_says_that_nothing_comes() {
    let mut cap = Capture::new(1000, 10_000, |i| if i / 5 % 2 == 1 { 2_000_000 } else { 0 });
    cap.dio = true;
    let mut live = Live::new(cap);
    let snapshot = live.write(4000);
    let mut h = host(&[DIO3]);
    h.state_mut().viewer = Some(Viewer::live(&h.ctx, &live.path, snapshot).unwrap());
    h.run_steps(3);
    let follow = |h: &H| h.query_by_label("Follow").is_some();
    assert!(follow(&h));
    let at = Anchor::Edge {
        channel: "DIO3".into(),
        edge: Edge::Rise,
    };
    h.state_mut().lays.lay(&at, None);
    until(&mut h, "folded", |h| folded(h).is_some_and(|f| f.complete));
    let dots = |h: &H, ring: bool| {
        let strip = strip(h);
        let shapes = flat(&h.output().shapes);
        let circles = shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Circle(c) if strip.contains(c.center) => Some(c),
            _ => None,
        });
        circles.filter(|c| (c.stroke.width > 0.0) == ring).count()
    };
    assert_eq!((dots(&h, false), dots(&h, true)), (1, 0));
    assert!(!follow(&h));
    h.state_mut().quiet = Some(Duration::from_secs(15));
    h.run_steps(3);
    assert_eq!((dots(&h, false), dots(&h, true)), (0, 1));
    let said = h.get_by_label("Nothing more is being written").rect();
    let corner = h.state().shown.as_ref().unwrap().corner.unwrap();
    assert!(said.contains_rect(corner.quiet.expect("a line for the host")));
    drag(&mut h, 0.002, 0.3);
    let window = span(&h);
    assert!(window.is_some());
    button(&mut h, said.center(), true);
    button(&mut h, said.center(), false);
    h.run_steps(3);
    assert_eq!(span(&h), window);
}

/// Taken at something else, a view has no count until that's counted, and the count of what it was
/// taken at before is none of its.
#[test]
fn a_view_taken_at_something_else_has_no_count_of_what_it_was_taken_at() {
    let mut h = host(&[DIO3]);
    h.state_mut().viewer = Some(switched(&h.ctx));
    h.run_steps(3);
    let at = |edge| {
        let channel = "DIO3".into();
        Anchor::Edge { channel, edge }
    };
    h.state_mut().lays.lay(&at(Edge::Rise), None);
    let n = full(&mut h).anchors[0].folded;
    let lays = &mut h.state_mut().lays;
    assert_eq!(
        lays.named(By::Shown),
        Some(("DIO3 rises".to_owned(), Some(n)))
    );
    lays.take_at(&at(Edge::Either));
    assert_eq!(
        lays.named(By::Shown),
        Some(("DIO3 changes".to_owned(), None))
    );
    full(&mut h);
    let now = h.state().lays.named(By::Shown).unwrap().1;
    assert!(now.is_some_and(|now| now > n), "{now:?}, {n} rises");
}

/// A finished capture of a supply and a load that switches, whose DIO3 is high while it draws.
fn switched(ctx: &egui::Context) -> Viewer {
    let mut cap = Capture::new(1000, 10_000, |i| if i / 5 % 2 == 1 { 2_000_000 } else { 0 });
    cap.dio = true;
    let file: Arc<[u8]> = cap.write().into();
    let open = move || Ok(Arc::new(Arc::clone(&file)) as _);
    Viewer::open_bytes(ctx, open, ViewerOptions::default(), None).unwrap()
}

/// "+ Row" lists the channels that have none, each with its picture, and lays the one taken under the
/// others; the cross beside a row takes it away. The last has no cross.
#[test]
fn a_row_is_added_under_the_others_and_taken_away() {
    let mut h = host(&[DIO3]);
    let viewer = switched(&h.ctx);
    h.state_mut().viewer = Some(viewer);
    h.run_steps(2);
    press(&mut h, "persistence");
    let first = full(&mut h);
    let rows = |h: &H| -> Vec<String> {
        let table = &h.state().lays.views().shown().unwrap().table;
        table.traces.iter().map(|t| t.channel.clone()).collect()
    };
    assert_eq!(rows(&h), ["DIO3"]);
    let has = |h: &H, name: &str| h.query_by_role_and_label(Role::Button, name).is_some();
    let away = |name: &str| format!("Take the row of {name} away");
    assert!(!has(&h, &away("DIO3")), "the last row stays");
    press(&mut h, "+ Row");
    for channel in ["V", "I", "under_range", "DIO0", "DIO1", "DIO2", "P"] {
        assert!(has(&h, channel), "{channel}");
    }
    assert!(!has(&h, "DIO3"));
    until(&mut h, "the pictures", |h| {
        h.state().lays.pictured()[0] == 7
    });
    assert_eq!(h.state().changes, 0, "opened, and a list looked at");
    press(&mut h, "I");
    assert!(!has(&h, "P"), "the list has closed");
    assert!(!pictures(&h).is_empty(), "went blank");
    assert_eq!(rows(&h), ["DIO3", "I"]);
    let both = full(&mut h);
    assert_eq!((both.anchors, both.window), (first.anchors, first.window));
    assert!(h.state().lays.unsaved());
    assert_eq!(h.state().changes, 1, "in the one frame that added it");
    press(&mut h, &away("DIO3"));
    assert_eq!(rows(&h), ["I"]);
    assert!(!has(&h, &away("I")));
    press(&mut h, "+ Row");
    press(&mut h, "DIO3");
    press(&mut h, &away("I"));
    assert_eq!(rows(&h), ["DIO3"]);
    assert!(!h.state().lays.unsaved(), "as it opened");
}

/// The list under "+ Row" has names that differ only at their end whole, on a second row where they're
/// long, and the pictures start past the widest.
#[test]
fn the_list_of_rows_to_add_tells_long_names_apart() {
    let long = ["scl_io", "sda_io"].map(|wire| format!("testbench.board.i2c_master_core.{wire}"));
    let long = long.each_ref().map(String::as_str);
    for names in [["digital_1", "digital_2"], long] {
        let mut h = over(wired(&["C", names[0], names[1]], 20, &[]));
        h.state_mut().lanes = vec![0];
        h.run_steps(2);
        press(&mut h, "persistence");
        full(&mut h);
        press(&mut h, "+ Row");
        until(&mut h, "the pictures", |h| {
            h.state().lays.pictured()[0] == 2
        });
        h.run_steps(3);
        let shapes = flat(&h.output().shapes);
        for name in names {
            let row = h.get_by_role_and_label(Role::Button, name).rect();
            let inside = |at: egui::Rect| row.contains_rect(at.shrink(0.5));
            let words = shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == name => {
                    let at = t.galley.rect.translate(t.pos.to_vec2());
                    inside(at).then_some((at, t.galley.elided))
                }
                _ => None,
            });
            let (words, cut) = words.expect(name);
            assert!(!cut, "{name}");
            let picture = shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Mesh(m) => Some(m.calc_bounds()).filter(|at| inside(*at)),
                _ => None,
            });
            let picture = picture.expect(name);
            assert!(words.right() < picture.left(), "{words:?} {picture:?}");
            assert!(picture.width() > 100.0, "{picture:?}");
        }
    }
}

/// A finished file of C, which rises at 10 and every 20 after and falls 5 after each, `rises` times,
/// and of D, high for 50 from each of `pulses`.
fn clocked(rises: i64, pulses: &[i64]) -> Vec<u8> {
    wired(&["C", "D"], rises, pulses)
}

/// `clocked`, its wires called `names`, those after the second low throughout.
pub fn wired(names: &[&str], rises: i64, pulses: &[i64]) -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let wire = |name: &str| DeclaredChannel::new(name.into(), DeclaredKind::digital(false));
    let source = SourceHeader::new(SourceFormat::Other("t".into()), timebase);
    let wires = names.iter().map(|name| wire(name)).collect();
    let declared = Declaration::new(timebase, wires, vec![source]);
    let mut w = Writer::new(declared, WriteOptions::default()).unwrap();
    for k in 0..rises {
        w.edge(0, 10 + 20 * k).unwrap();
        w.edge(0, 15 + 20 * k).unwrap();
    }
    for &at in pulses {
        w.edge(1, at).unwrap();
        w.edge(1, at + 50).unwrap();
    }
    let mut file = w.take_output();
    let end = 20 * rises;
    let ends = vec![end; names.len()];
    file.extend(w.finish(end, &ends, Finish::default()).unwrap().tail);
    file
}

/// A host of both channels of `file`.
fn over(file: Vec<u8>) -> H {
    let mut h = host(&[0, 1]);
    let file: Arc<[u8]> = file.into();
    let open = move || Ok(Arc::new(Arc::clone(&file)) as _);
    let viewer = Viewer::open_bytes(&h.ctx, open, ViewerOptions::default(), None).unwrap();
    h.state_mut().viewer = Some(viewer);
    h.run_steps(2);
    h
}

/// Where the strip is.
fn strip(h: &H) -> egui::Rect {
    let group = h.get_by_role_and_label(Role::Group, "The whole capture");
    group.rect()
}

fn pointer(h: &mut H, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.step();
}

fn button(h: &mut H, at: egui::Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
}

/// Drags the strip from one share of it across to the other.
fn drag(h: &mut H, from: f32, to: f32) {
    let r = strip(h);
    let at = |share: f32| egui::pos2(r.left() + r.width() * share, r.center().y);
    pointer(h, at(from));
    button(h, at(from), true);
    pointer(h, at(from.midpoint(to)));
    pointer(h, at(to));
    button(h, at(to), false);
}

fn span(h: &H) -> Option<(i64, i64)> {
    match h.state().lays.views().shown()?.table.span {
        Some(SpanOf::Ticks { start, end }) => Some((start, end)),
        _ => None,
    }
}

/// The wheel over a view does what the host has it do over the rows.
#[test]
fn the_wheel_over_a_view_does_as_the_host_says() {
    let mut h = over(clocked(20, &[]));
    press(&mut h, "persistence");
    let at = full(&mut h).window;
    let over = strip(&h).center_bottom() + vec2(0.0, 150.0);
    pointer(&mut h, over);
    let mut turned = |wheel, modifiers| {
        h.state_mut().wheel = wheel;
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, 40.0),
            modifiers,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        });
        h.run_steps(20);
        folded(&h).unwrap().window
    };
    let none = egui::Modifiers::NONE;
    for wheel in [Wheel::Scrolls, Wheel::ZoomsAfterPress] {
        assert_eq!(turned(wheel, none), at, "{wheel:?}");
    }
    let closer = turned(Wheel::Scrolls, egui::Modifiers::COMMAND);
    assert!(closer.end - closer.start < at.end - at.start, "{closer:?}");
    let again = turned(Wheel::Zooms, none);
    assert!(again.end - again.start < closer.end - closer.start);
}

/// The lines across the plot, a cursor's and the one at 0, stop at the words over the rows: those
/// stand on the plot's ground, painted over the lines, and on the wash where it goes on under them.
#[test]
fn the_lines_across_the_plot_stop_at_the_words_over_the_rows() {
    let mut h = over(clocked(2_000, &[]));
    press(&mut h, "persistence");
    full(&mut h);
    // Ticks across: no more than the view reaches before 0.
    let long = 240;
    let p = palette();
    let shapes = |h: &H| flat(&h.output().shapes);
    let written = |s: &egui::epaint::ClippedShape, words: &str| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == words => Some(t.visual_bounding_rect()),
        _ => None,
    };
    let filled = |s: &egui::epaint::ClippedShape, with| match &s.shape {
        egui::Shape::Rect(r) if r.fill == with => Some(r.rect),
        _ => None,
    };
    let plot = h.state().shown.as_ref().unwrap().plot.clone();
    for words in ["At", "of", "1", "2,000"] {
        let at = (shapes(&h).iter()).find_map(|s| written(s, words));
        let at = at.expect(words);
        let share = f64::from((at.center().x - plot.start) / (plot.end - plot.start));
        let along = (share * long as f64).round() as i64;
        for zero in [false, true] {
            let start = if zero { -along } else { -long / 2 };
            h.state_mut().lays.change(|_, table| {
                let mut table = table.clone();
                table.around = (start, start + long);
                Some(table)
            });
            // The other cursor off the words, to the side with room.
            let other = start + if along < long / 2 { long / 2 } else { long / 3 };
            let cursors = &mut h.state_mut().lays.cursors;
            cursors.place_a_at(if zero {
                start + long / 4
            } else {
                start + along
            });
            cursors.place_b_at(other);
            full(&mut h);
            let shapes = shapes(&h);
            let line = shapes.iter().rposition(|s| match &s.shape {
                egui::Shape::LineSegment { points: [a, b], .. } => {
                    let down = a.x == b.x && a.y.min(b.y) < at.bottom() && a.y.max(b.y) > at.top();
                    down && at.x_range().contains(a.x)
                }
                _ => false,
            });
            let ground = shapes.iter().rposition(|s| {
                let ground = filled(s, p.surface);
                ground.is_some_and(|r| r.contains_rect(at) && r.width() < 300.0)
            });
            let text = shapes.iter().rposition(|s| written(s, words) == Some(at));
            let line = line.unwrap_or_else(|| panic!("no line at {words}, {zero}"));
            assert!(Some(line) < ground && ground < text, "{words}, {zero}");
            let wash = shapes.iter().rposition(|s| {
                let washed = filled(s, p.wash).map(|r| r.intersect(at));
                washed.is_some_and(|r| r.is_positive())
            });
            assert!(
                zero || ground < wash && wash < text,
                "{words}: the wash stops"
            );
        }
    }
}

/// The strip's window is the part of the recording that the view looks at: dragged by an end it
/// takes in less, by its middle it looks elsewhere, and what is counted is what lies in it, while
/// the marks along the strip go on saying where the rest is.
#[test]
fn the_strips_window_is_the_part_the_view_looks_at() {
    let mut h = over(clocked(2_000, &[]));
    press(&mut h, "persistence");
    assert_eq!(full(&mut h).anchors[0].total, Some(2_000));
    until(&mut h, "marked", |h| h.state().lays.marks().len() > 1_900);
    let counts = |h: &mut H| {
        let (from, to) = span(h).unwrap();
        let rises = (from..to).filter(|t| t % 20 == 10).count() as u64;
        let f = full(h);
        assert_eq!(
            (f.anchors[0].folded, f.anchors[0].total),
            (rises, Some(rises))
        );
        (from, to)
    };
    drag(&mut h, 0.002, 0.5);
    let (from, to) = counts(&mut h);
    assert!((19_800..20_200).contains(&from) && to == 40_000, "{from}");
    drag(&mut h, 0.75, 0.5);
    let moved = counts(&mut h);
    assert_eq!(moved.1 - moved.0, to - from);
    assert!((9_900..10_100).contains(&moved.0), "{moved:?}");
    assert!(h.state().lays.unsaved());
    let marks = h.state().lays.marks();
    assert!(marks.len() > 1_900 && marks[0] < 40 && *marks.last().unwrap() > 39_900);
    // No drag makes it so narrow that it can't be widened again.
    drag(&mut h, 0.25, 0.9);
    let narrow = counts(&mut h);
    assert_eq!(narrow.1 - narrow.0, 40_000 / 200);
    drag(&mut h, 0.737, 0.25);
    let wide = counts(&mut h);
    assert!(wide.0 < 10_500 && wide.1 == narrow.1, "{wide:?}");
}

/// What a wire is taken at is marked along the strip where each lies.
#[test]
fn a_few_edges_are_marked_where_they_are() {
    let pulses = [1_234, 1_400, 25_000, 39_900];
    let mut h = over(clocked(2_000, &pulses));
    for (edge, by) in [(Edge::Rise, 0), (Edge::Fall, 50)] {
        let channel = "D".into();
        h.state_mut()
            .lays
            .lay(&Anchor::Edge { channel, edge }, None);
        let at = pulses.map(|t| t + by);
        until(&mut h, "marked", |h| h.state().lays.marks() == at);
    }
}

/// Set up while the file can't be read for a moment, a view has the window and the marks of one set up
/// before, once it can be. Until then it asks for no more of it.
#[test]
fn a_view_set_up_while_nothing_reads_comes_right() {
    let pulses = [1_234, 1_400, 25_000, 39_900];
    let view = |fails: bool| {
        let mut h = host(&[0, 1]);
        let gate = Arc::new(Gate::default());
        let _opens = Opens(Arc::clone(&gate));
        let file = clocked(2_000, &pulses);
        h.state_mut().viewer = Some(gated(&h.ctx, file, &gate, false));
        h.run_steps(2);
        gate.fail(fails);
        let (channel, edge) = ("D".into(), Edge::Rise);
        h.state_mut()
            .lays
            .lay(&Anchor::Edge { channel, edge }, None);
        if fails {
            until(&mut h, "a read that fails", |_| gate.failed() > 0);
            for _ in 0..100 {
                h.step();
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(h.state().lays.marks().is_empty());
            assert!(gate.failed() < 30, "{} reads", gate.failed());
            gate.fail(false);
        }
        until(&mut h, "marked", |h| h.state().lays.marks() == pulses);
        until(&mut h, "all of it", |h| {
            folded(h).is_some_and(|f| f.complete)
        });
        h.state().lays.views().shown().unwrap().home()
    };
    assert_eq!(view(true), view(false));
}

/// While the lens is dragged the fold is asked for another part only once the last one asked for has
/// something to show, so the picture and its count go on with the drag however long that takes.
#[test]
fn a_drag_along_the_strip_shows_each_part_it_asks_for() {
    let mut h = host(&[0, 1]);
    let gate = Arc::new(Gate::default());
    let _opens = Opens(Arc::clone(&gate));
    h.state_mut().viewer = Some(gated(&h.ctx, clocked(300, &[]), &gate, false));
    h.run_steps(2);
    press(&mut h, "persistence");
    full(&mut h);
    let r = strip(&h);
    let at = |share: f32| egui::pos2(r.left() + r.width() * share, r.center().y);
    let asked = |h: &H| h.state().viewer.as_ref().unwrap().fold_shown().generation;
    pointer(&mut h, at(0.002));
    button(&mut h, at(0.002), true);
    let mut share = 0.05;
    for _ in 0..3 {
        full(&mut h);
        let before = asked(&h);
        gate.close();
        for _ in 0..5 {
            share += 0.01;
            pointer(&mut h, at(share));
            assert!(!pictures(&h).is_empty(), "went blank");
        }
        assert_eq!(asked(&h), before + 1, "asked once");
        gate.open();
    }
    button(&mut h, at(share), false);
    let (from, to) = span(&h).unwrap();
    let rises = (from..to).filter(|t| t % 20 == 10).count() as u64;
    assert_eq!(full(&mut h).anchors[0].folded, rises);
}

/// A menu's entry lays the edge nearest the pointer over the others, with a picture of that. Pressed
/// again it goes to the view there is; from A to B it makes one of that part.
#[test]
fn an_entry_lays_the_edge_nearest_the_pointer_over_the_others() {
    let mut h = over(clocked(300, &[]));
    let of = |edge: &str| format!("Lay every {edge} of C over the others");
    let has = |h: &H, edge: &str| h.query_by_role_and_label(Role::Button, &of(edge)).is_some();
    let press = |h: &mut H, tick: i64, edge: &str, within: Option<Range<i64>>| {
        h.state_mut().menu = Some((tick, within));
        h.run_steps(1);
        until(h, "the edge found", |h| has(h, edge));
        until(h, "its picture", |h| h.state().lays.pictured()[1] == 1);
        press(h, &of(edge));
        h.state_mut().menu = None;
        full(h);
        let table = &h.state().lays.views().shown().unwrap().table;
        (table.anchor.to_string(), table.span.clone())
    };
    assert_eq!(press(&mut h, 1_016, "fall", None), ("C:fall".into(), None));
    h.state_mut().lays.show(None);
    assert_eq!(press(&mut h, 1_009, "rise", None), ("C:rise".into(), None));
    h.state_mut().lays.show(None);
    assert_eq!(press(&mut h, 999, "fall", None).0, "C:fall");
    assert_eq!(h.state().lays.views().list().len(), 2, "gone to, not made");
    h.state_mut().lays.show(None);
    let part = SpanOf::Ticks {
        start: 1_000,
        end: 3_000,
    };
    let made = press(&mut h, 999, "fall", Some(1_000..3_000));
    assert_eq!(made, ("C:fall".into(), Some(part)));
    assert_eq!(h.state().lays.views().list().len(), 3);
    assert_eq!(full(&mut h).anchors[0].folded, 100);
}

/// A view of a stretch that runs past the recording's ends is of what lies in it, as a file holds no
/// other: of a stretch all outside, or of it all, there is only the whole.
#[test]
fn a_stretch_past_the_recordings_end_is_held_to_it() {
    let mut h = over(clocked(300, &[]));
    h.run_steps(2);
    let length = h.state().viewer.as_ref().unwrap().facts().length;
    let mut of = |within: Range<i64>| {
        let lays = &mut h.state_mut().lays;
        lays.lay(&Anchor::parse("C:fall").unwrap(), Some(within));
        let span = lays.views().shown().unwrap().table.span.clone();
        lays.take_away();
        span
    };
    let part = |start, end| Some(SpanOf::Ticks { start, end });
    assert_eq!(of(1_000..length + 9), part(1_000, length));
    assert_eq!(of(-7..2_000), part(0, 2_000));
    assert_eq!(of(-7..length + 9), None);
    assert_eq!(of(length + 1..length + 9), None);
}

/// With sixteen rows, or a row for every channel, there is no more to add, and the button says why.
#[test]
fn there_is_no_adding_a_row_past_the_last_channel() {
    let mut h = host(&[]);
    h.state_mut().viewer = Some(analog(3));
    let none: &[String] = &[];
    let notes = [500..500, 1400..1400, 2300..2300].map(|at| ("dip", none, at));
    h.state_mut().lays.noted(notes);
    h.run_steps(2);
    press(&mut h, "persistence");
    let button = h.get_by_role_and_label(Role::Button, "+ Row");
    assert!(button.accesskit_node().is_disabled());
}

#[test]
#[ignore = "writes pictures where TICKWAVE_SHOTS says"]
fn shots() {
    let Some(dir) = std::env::var_os("TICKWAVE_SHOTS").map(std::path::PathBuf::from) else {
        return;
    };
    let mut h = host_of(&[DIO3], vec2(1200.0, 800.0), true);
    h.ctx.set_visuals(egui::Visuals::light());
    let viewer = switched(&h.ctx);
    h.state_mut().viewer = Some(viewer);
    h.run_steps(2);
    let shot = |h: &mut H, name: &str| h.render().unwrap().save(dir.join(name)).unwrap();
    press(&mut h, "persistence");
    full(&mut h);
    press(&mut h, "+ Row");
    until(&mut h, "the pictures", |h| {
        h.state().lays.pictured()[0] == 6
    });
    h.run_steps(3);
    shot(&mut h, "add.png");
    press(&mut h, "V");
    full(&mut h);
    shot(&mut h, "one-more.png");
    for more in ["I", "DIO0"] {
        press(&mut h, "+ Row");
        press(&mut h, more);
    }
    full(&mut h);
    h.hover_at(egui::pos2(700.0, 300.0));
    h.run_steps(20);
    shot(&mut h, "four.png");
}
