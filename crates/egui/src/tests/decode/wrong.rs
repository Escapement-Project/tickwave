//! A decoder's errors on the row that stands for it: at the item each happened to, or by itself.

use super::{
    Decode, DecodeOptions, DecodeState, Duration, Graph, Harness, Instant, PathBuf, Recipe,
    ViewState, Viewer, Window, finished, opened, opening, palette, registry,
};
use crate::decode::Change;
use crate::tests::flat;
use egui::{Color32, Rect, Shape, pos2};
use escapement_tickwave_decode::{HostOptions, Item, Setting, Time};
use escapement_tickwave_present as present;
use std::ops::Range;

struct Bus {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    shown: Option<crate::Shown>,
}

const I2C: &str = r#"
[[decode]]
id = "bus"
decoder = "i2c"
version = 1
inputs = { SCL = "SCL", SDA = "SDA" }
"#;

/// SMBus on `I2C`.
const SMBUS: &str = r#"
[[decode]]
id = "s"
decoder = "smbus"
version = 1
inputs = { transfers = { analysis = "bus" } }
"#;

/// The decoders' fixture `name` (testdata/decoders/README.md).
fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../testdata/decoders/{name}.tickwave"))
}

/// Fixture `name` decoded by `recipe`, shut, whole.
fn bus(name: &str, recipe: &str) -> Harness<'static, Bus> {
    let path = fixture(name);
    let ctx = egui::Context::default();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200.0, 500.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, v: &mut Bus| {
                let palette = palette();
                let graph = Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                    .lanes(&[0, 1])
                    .overview(crate::Overview::default())
                    .motion(false)
                    .decoded(&v.decode, &mut v.decoded)
                    .shelved();
                v.shown = Graph::shown(&ui.add(graph));
            },
            Bus {
                viewer: Viewer::open(&ctx, &path).unwrap(),
                state: ViewState::default(),
                decode: Decode::start(
                    &ctx,
                    // However long the machine is at it.
                    DecodeOptions {
                        keeps_drawn: Some(Duration::MAX),
                        ..DecodeOptions::default()
                    },
                    registry(),
                    Recipe::parse(recipe).unwrap(),
                    opening(path),
                ),
                decoded: DecodeState::default(),
                shown: None,
            },
        );
    until(&mut h, "decoded", |v| {
        finished(&v.decode) && v.viewer.answer().is_some()
    });
    h
}

fn until(h: &mut Harness<'_, Bus>, what: &str, done: impl Fn(&Bus) -> bool) {
    let t = Instant::now();
    while !done(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20), "{what}");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    h.run_steps(3);
}

/// The first item of analysis `k` of `recipe` over fixture `name` that has these words, by the
/// ticks of the axis.
fn named(h: &Harness<'_, Bus>, (name, recipe, k): (&str, &str, usize), words: &str) -> Range<i64> {
    let rec = opening(fixture(name))().unwrap();
    let mut host = (Recipe::parse(recipe).unwrap())
        .bind(&registry(), &rec, super::ALL, HostOptions::default())
        .unwrap()
        .host;
    host.run_until(|_| false).unwrap();
    let g = h.state().decode.lock();
    let crate::decode::Phase::Running(r) = &g.phase else {
        panic!("running");
    };
    let lane = &r.lanes[k];
    let items = host
        .store(host.index(r.host.name(lane.id)).unwrap())
        .items();
    let says = |i: &&Item| present::heading(&lane.schema, &lane.labels, items, i) == words;
    let item = (items.values().find(says)).unwrap_or_else(|| {
        let all = items.values();
        let all = all.map(|i| present::heading(&lane.schema, &lane.labels, items, i));
        panic!("no {words:?}: {:?}", all.collect::<Vec<_>>())
    });
    let of = |t| lane.map.axis_saturating(t);
    of(item.start)..of(item.end.unwrap())
}

/// Shows `around` ticks at either side of `item`, once its rows draw items and those are decoded.
fn show(h: &mut Harness<'_, Bus>, item: &Range<i64>, around: i64) {
    let window = item.start - around..item.end + around;
    h.state_mut().state.window = Window::At(window.clone());
    until(h, "the window's items", |v| {
        let shown = v.shown.as_ref().is_some_and(|s| s.window == window);
        let g = v.decode.lock();
        let crate::decode::Phase::Running(r) = &g.phase else {
            return false;
        };
        let mut each = (0..r.lanes.len()).map(|k| r.source(k, &window));
        let settled = each.all(|s| !s.to_counts && s.settled >= window.end);
        drop(g);
        shown && settled && !v.decode.busy()
    });
}

/// Where `ticks` of the window shown lie across.
fn across(h: &Harness<'_, Bus>, ticks: &Range<i64>) -> egui::Rangef {
    let s = h.state().shown.as_ref().unwrap();
    let per = f64::from(s.plot.end - s.plot.start) / (s.window.end - s.window.start) as f64;
    let x = |t: i64| s.plot.start + ((t - s.window.start) as f64 * per) as f32;
    egui::Rangef::new(x(ticks.start), x(ticks.end))
}

/// Row `r` of the decoders', from the top.
fn row(h: &Harness<'_, Bus>, r: usize) -> Rect {
    h.state().shown.as_ref().unwrap().layout.held[r]
}

/// The words the frame drew in row `r` over the plot, with their colour and where they start.
fn words(h: &Harness<'_, Bus>, r: usize) -> Vec<(String, Color32, f32)> {
    let row = row(h, r);
    (flat(&h.output().shapes).iter())
        .filter_map(|s| match &s.shape {
            Shape::Text(t) if row.contains(t.pos) => {
                Some((t.galley.job.text.clone(), t.fallback_color, t.pos.x))
            }
            _ => None,
        })
        .collect()
}

/// The feet in the fault colour the frame drew in row `r`.
fn feet(h: &Harness<'_, Bus>, r: usize) -> Vec<Rect> {
    let (row, fault) = (row(h, r), palette().fault_fill);
    (flat(&h.output().shapes).iter())
        .filter_map(|s| match &s.shape {
            Shape::Rect(f) if f.fill == fault && row.contains_rect(f.rect) => Some(f.rect),
            _ => None,
        })
        .collect()
}

/// The words of row `r` in the names' column with the pointer on it at `x`.
fn read(h: &mut Harness<'_, Bus>, r: usize, x: f32) -> Vec<String> {
    let row = row(h, r);
    h.event(egui::Event::PointerMoved(pos2(x, row.center().y)));
    h.run_steps(3);
    let left = h.state().shown.as_ref().unwrap().plot.start;
    (flat(&h.output().shapes).iter())
        .filter_map(|s| match &s.shape {
            Shape::Text(t) if row.y_range().contains(t.pos.y) && t.pos.x < left => {
                Some(t.galley.job.text.clone())
            }
            _ => None,
        })
        .collect()
}

/// A transfer nobody answered says so in the row that stands for the bus: in its box, with the
/// fault's colour along the foot, whichever fit first of its words with the error's, the error's
/// and its own. The next transfer that went wrong does too, once the window is there, and one that
/// didn't has neither.
#[test]
fn a_transfer_an_error_happened_to_says_it_in_its_box() {
    let mut h = bus("i2c", I2C);
    let p = palette();
    for (own, error) in [
        ("Write 0x2C, 0 bytes", "No answer from 0x2C"),
        ("Write 0x50, 2 bytes: 0x10 0xEE", "Byte refused"),
    ] {
        let at = named(&h, ("i2c", I2C, 0), own);
        show(&mut h, &at, (at.end - at.start) / 4);
        let (x, whole) = (across(&h, &at), format!("{own}: {error}"));
        let of = |h: &Harness<'_, Bus>, x: egui::Rangef| {
            let inside = move |w: &(String, Color32, f32)| x.contains(w.2);
            words(h, 0).into_iter().filter(inside).collect::<Vec<_>>()
        };
        let said = of(&h, x);
        assert!(said.len() == 1 && said[0].0 == whole, "{said:?}");
        assert_eq!(said[0].1, p.fault_ink);
        let feet = feet(&h, 0).into_iter();
        let feet: Vec<Rect> = feet.filter(|f| x.contains(f.center().x)).collect();
        let [foot] = feet[..] else {
            panic!("one foot: {feet:?}");
        };
        assert!(foot.left() >= x.min && foot.right() <= x.max, "{foot:?}");
        assert!((foot.width() - x.span()).abs() < 4.0, "{foot:?} in {x:?}");
        // Narrower than those words together: the error's.
        let wide = |s: &str| {
            let lay = |f: &mut egui::epaint::FontsView<'_>| {
                f.layout_no_wrap(s.into(), p.labels.clone(), p.ink)
            };
            h.ctx.fonts_mut(lay).size().x
        };
        let room = (wide(&whole) + wide(error)) / 2.0;
        let plot = h.state().shown.as_ref().unwrap().plot.clone();
        let long = (at.end - at.start) as f32;
        let window = long * (plot.end - plot.start) / room;
        show(&mut h, &at, ((window - long) / 2.0) as i64);
        let said = of(&h, across(&h, &at));
        assert!(said.len() == 1 && said[0].0 == error, "{said:?}");
    }
    let whole = "Read 0x50, 10 bytes: 0x74 0x69 0x63 0x6B 0x77 0x61 0x76 0x65 …";
    let well = named(&h, ("i2c", I2C, 0), whole);
    show(&mut h, &well, (well.end - well.start) / 4);
    let x = across(&h, &well);
    let said = words(&h, 0);
    let own = said.iter().find(|w| x.contains(w.2)).expect("its words");
    assert_eq!((own.0.as_str(), own.1), (whole, p.ink));
    assert!(!feet(&h, 0).iter().any(|f| x.contains(f.center().x)));
}

/// The names' column reads the error under the pointer before the transfer it happened to, and an
/// opened decoder's first row does and draws as it did shut.
#[test]
fn the_names_column_reads_the_error_and_an_opened_row_draws_as_it_did_shut() {
    let mut h = bus("i2c", I2C);
    let at = named(&h, ("i2c", I2C, 0), "Write 0x2C, 0 bytes");
    show(&mut h, &at, (at.end - at.start) / 4);
    let x = across(&h, &at).center();
    let said = read(&mut h, 0, x);
    assert!(said.iter().any(|w| w.starts_with("No answer")), "{said:?}");
    let drawn = |h: &Harness<'_, Bus>| {
        let top = row(h, 0).top();
        let feet = feet(h, 0).into_iter();
        let feet: Vec<_> = feet.map(|r| r.translate(egui::vec2(0.0, -top))).collect();
        (words(h, 0), feet)
    };
    let shut = drawn(&h);
    h.state_mut().decoded = opened(I2C);
    h.run_steps(3);
    assert!(h.state().shown.as_ref().unwrap().layout.held.len() > 1);
    assert_eq!(drawn(&h), shut);
    let said = read(&mut h, 0, x);
    assert!(said.iter().any(|w| w.starts_with("No answer")), "{said:?}");
}

/// An error that happened to nothing on the row that stands for its decoder is drawn there itself.
/// SMBus's clock held low is in no message and lies over one: it stands along the foot under that,
/// which keeps its box and words, and the names' column reads it first.
#[test]
fn an_error_that_happened_to_nothing_on_the_row_is_drawn_there_itself() {
    let recipe = [I2C, SMBUS].concat();
    let mut h = bus("smbus", &recipe);
    let error = "Clock low past the time-out";
    let at = named(&h, ("smbus", &recipe, 1), error);
    show(&mut h, &at, (at.end - at.start) / 4);
    let x = across(&h, &at);
    // The bus's row, then the messages'.
    let feet: Vec<_> = (feet(&h, 1).iter()).map(|f| f.x_range()).collect();
    assert_eq!(feet, [x]);
    let over = words(&h, 1);
    let over = over.iter().find(|w| w.0.starts_with("0x48, command 0x01"));
    assert_eq!(over.expect("the message").1, palette().ink);
    // Its words stand clear of the foot, higher than those of a message that has none.
    let height = |words: &str| {
        let shapes = flat(&h.output().shapes);
        let at = shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if row(&h, 1).contains(t.pos) && t.galley.text().contains(words) => {
                Some(t.pos.y)
            }
            _ => None,
        });
        at.unwrap_or_else(|| panic!("{words} in {:?}", self::words(&h, 1)))
    };
    assert_eq!(height("command 0x02") - height("command 0x01"), 1.5);
    let said = read(&mut h, 1, x.center());
    assert!(said.iter().any(|w| w == "Time-out"), "{said:?}");
    // Its own row has it, as any item, once that is there.
    h.state_mut().decoded.open(Some(vec!["s".into()]));
    h.run_steps(3);
    let rows = h.state().shown.as_ref().unwrap().layout.held.len();
    let times = (1..rows).filter(|&r| words(&h, r).iter().any(|w| w.0 == error));
    assert_eq!(times.count(), 1);
}

/// The marks at the foot of the strip and at that of the row `r`, across.
fn marks(h: &Harness<'_, Bus>, r: usize) -> [Vec<f32>; 2] {
    let layout = &h.state().shown.as_ref().unwrap().layout;
    let fault = palette().fault_fill;
    [layout.overview.unwrap(), layout.held[r]].map(|area| {
        let shapes = flat(&h.output().shapes);
        let meshes = shapes.iter().filter_map(|s| match &s.shape {
            Shape::Mesh(m) => Some(m),
            _ => None,
        });
        let quads = meshes.flat_map(|m| m.vertices.as_chunks::<4>().0);
        let mut at: Vec<f32> = quads
            .filter(|q| q[0].color == fault && q.iter().all(|v| area.contains(v.pos)))
            .map(|q| (q[0].pos.x + q[3].pos.x) / 2.0)
            .collect();
        at.sort_by(f32::total_cmp);
        at
    })
}

/// Steps until every error is found.
fn searched(h: &mut Harness<'_, Bus>) {
    until(h, "every error", |v| {
        let g = v.decode.lock();
        matches!(&g.phase, crate::decode::Phase::Running(r) if r.search(present::decoding::SearchFor::Errors).is_some_and(|e| e.over()))
    });
}

/// Every error of the capture is marked in the strip and, where the bus's row only counts its
/// items, at its foot; and the marks stay as the recording is read again and that takes its place.
#[test]
fn every_error_of_the_capture_is_marked_and_stays_as_it_is_read_again() {
    let mut h = bus("i2c", I2C);
    // So wide a window that the bus's row counts its items.
    let extent = h.state().viewer.answer().unwrap().extent.clone().unwrap();
    h.state_mut().state.window = Window::At(0..2_000 * extent.end);
    h.run_steps(3);
    let of = |words| named(&h, ("i2c", I2C, 0), words).start;
    // The errors' own items, in their row.
    let at = [of("No answer from 0x2C"), of("Byte refused")];
    searched(&mut h);
    let found = marks(&h, 0);
    let strip = h.state().shown.as_ref().unwrap().layout.overview.unwrap();
    let small = |t: i64| strip.left() + strip.width() * (t as f32 / extent.end as f32);
    // In the row both are in one place.
    let xs = [
        at.map(small).to_vec(),
        vec![across(&h, &(at[0]..at[1])).min],
    ];
    for (places, xs) in found.iter().zip(&xs) {
        assert_eq!(places.len(), xs.len(), "{found:?}");
        for (x, at) in places.iter().zip(xs) {
            assert!((x - at).abs() <= 3.0, "{found:?} for {xs:?}");
        }
    }
    let mut later = Some(h.state().decode.again());
    let t = Instant::now();
    let mut after = 0;
    while after < 20 {
        assert!(t.elapsed() < Duration::from_secs(20), "read again");
        if let Some(l) = later.take() {
            let v = h.state_mut();
            match finished(&l) && v.decode.matched_by(&l) {
                true => assert!(v.decode.take_over(l, &mut v.decoded)),
                false => later = Some(l),
            }
        }
        h.step();
        assert_eq!(marks(&h, 0), found);
        after += usize::from(later.is_none());
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A setting that leaves the errors as they are leaves their marks in every frame while it is made,
/// and one that has none left takes them off.
#[test]
fn the_marks_stay_while_a_setting_changes_that_leaves_the_errors() {
    let mut h = bus("i2c", I2C);
    let extent = h.state().viewer.answer().unwrap().extent.clone().unwrap();
    h.state_mut().state.window = Window::At(0..2_000 * extent.end);
    h.run_steps(3);
    searched(&mut h);
    let found = marks(&h, 0);
    assert_eq!(found[0].len(), 2);
    let asked = |h: &mut Harness<'_, Bus>, change| {
        h.state_mut().decoded.decoders.change = Some(change);
        h.step();
    };
    let held = Setting::Time(Time::us(60));
    asked(&mut h, Change::Settings(0, vec![("held".into(), held)]));
    let t = Instant::now();
    let mut rest = 0;
    while rest < 20 {
        assert!(t.elapsed() < Duration::from_secs(20), "decoded again");
        assert_eq!(marks(&h, 0), found);
        h.step();
        let done = finished(&h.state().decode) && !h.state().decode.busy();
        rest += usize::from(done);
    }
    // Every pulse of the clock is a glitch now.
    let pulse = Setting::Time(Time::ms(1));
    asked(&mut h, Change::Settings(0, vec![("pulse".into(), pulse)]));
    searched(&mut h);
    until(&mut h, "none left", |v| finished(&v.decode));
    assert_ne!(marks(&h, 0), found);
}

/// The marks of a decoder that stays go to its new place with it as the one before it is taken off,
/// and those of that one go with it.
#[test]
fn the_marks_go_with_their_decoder() {
    let swapped = I2C.replace("bus", "swapped");
    let swapped = swapped.replace(r#"SCL = "SCL", SDA = "SDA""#, r#"SCL = "SDA", SDA = "SCL""#);
    let mut h = bus("i2c", &[&swapped, I2C].concat());
    let extent = h.state().viewer.answer().unwrap().extent.clone().unwrap();
    // The row counts its items over a window that has them apart.
    h.state_mut().state.window = Window::At(0..2_000 * extent.end);
    h.run_steps(3);
    searched(&mut h);
    let lanes = |h: &Harness<'_, Bus>| h.state().decoded.errors.lanes.clone();
    let [first, second] = lanes(&h).try_into().expect("two");
    assert!(!second.is_empty() && first != second, "{first:?}");
    h.state_mut().decoded.decoders.change = Some(Change::Remove(0));
    h.step();
    let t = Instant::now();
    let mut rest = 0;
    while rest < 20 {
        assert!(t.elapsed() < Duration::from_secs(20), "bound again");
        let bound = !h.state().decode.lock().rebinding;
        h.step();
        if bound {
            assert_eq!(lanes(&h), std::slice::from_ref(&second));
            assert_eq!(h.state().decoded.errors.all, second);
            assert_eq!(marks(&h, 0)[0].len(), 2);
        }
        rest += usize::from(bound && !h.state().decode.busy());
    }
}

/// Errors that the reader expects have no mark in the strip nor on the row, each error by itself,
/// and have it again once they count. The box of what they happened to is as any other's.
#[test]
fn errors_expected_are_marked_nowhere() {
    let (mut h, p) = (bus("i2c", I2C), palette());
    let expect = |h: &mut Harness<'_, Bus>, says: &[&str]| {
        let says = says.iter().map(|s| crate::Expected::Words((*s).to_owned()));
        h.state_mut().decoded.expect(says.collect());
        h.run_steps(3);
        searched(h);
    };
    let extent = h.state().viewer.answer().unwrap().extent.clone().unwrap();
    h.state_mut().state.window = Window::At(0..2_000 * extent.end);
    h.run_steps(3);
    searched(&mut h);
    let found = marks(&h, 0);
    let [first, last] = found[0][..] else {
        panic!("two errors: {found:?}");
    };
    let (none, refused) = ("No answer from 0x2C", "Byte refused");
    for (expected, left) in [
        (vec![none], vec![last]),
        (vec![refused], vec![first]),
        (vec![none, refused], vec![]),
        (vec![], vec![first, last]),
    ] {
        expect(&mut h, &expected);
        let [strip, row] = marks(&h, 0);
        assert_eq!(strip, left, "{expected:?}");
        assert_eq!(row.is_empty(), left.is_empty(), "{expected:?}");
    }

    let own = "Write 0x2C, 0 bytes";
    let at = named(&h, ("i2c", I2C, 0), own);
    show(&mut h, &at, (at.end - at.start) / 4);
    let x = across(&h, &at);
    let drawn = |h: &Harness<'_, Bus>| {
        let said = words(h, 0).into_iter().find(|w| x.contains(w.2)).unwrap();
        let feet = feet(h, 0);
        let feet = feet.iter().filter(|f| x.contains(f.center().x));
        (said.0, said.1, feet.count())
    };
    let wrong = (format!("{own}: {none}"), p.fault_ink, 1);
    assert_eq!(drawn(&h), wrong);
    expect(&mut h, &[none]);
    assert_eq!(drawn(&h), (own.to_owned(), p.ink, 0));
    expect(&mut h, &[]);
    assert_eq!(drawn(&h), wrong);
}
