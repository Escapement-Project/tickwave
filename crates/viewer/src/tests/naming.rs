//! The names of a simulator's wires in the app: the list, the rows and what is said of them go without
//! the scopes that all share, and what is read out or saved has the whole path.

use super::converting::settled;
use super::merging::typed;
use super::shaping::{node, nodes, press_own, svg};
use super::*;

const WIRES: [&str; 3] = [
    "testbench.board.i2c.scl",
    "testbench.board.i2c.sda",
    "testbench.board.spi.scl",
];

/// A simulator's dump of `wires`, opened. The first has the most edges, as a clock does.
fn simulated(wires: &[&str]) -> (tempfile::TempDir, Context, App) {
    let dir = tempfile::tempdir().unwrap();
    let mut dump = String::from("$timescale 1 ns $end\n");
    for (id, wire) in ('a'..).zip(wires) {
        let (scopes, name) = wire.rsplit_once('.').unwrap_or(("", wire));
        let scopes: Vec<&str> = scopes.split_terminator('.').collect();
        dump.extend(scopes.iter().map(|s| format!("$scope module {s} $end\n")));
        dump += &format!("$var wire 1 {id} {name} $end\n");
        dump += &"$upscope $end\n".repeat(scopes.len());
    }
    dump += "$enddefinitions $end\n";
    for k in 0..=20 {
        dump += &format!("#{}\n", k * 1000);
        let ids = ('a'..).zip(1..).take(wires.len());
        dump.extend(ids.map(|(id, each)| format!("{}{id}\n", k / each % 2)));
    }
    let path = dir.path().join("bench.vcd");
    std::fs::write(&path, dump).unwrap();
    let ctx = desktop_context();
    let mut app = app(None);
    dropping(&mut app, &ctx, &[path]);
    settled(&mut app, &ctx, "bench.vcd");
    (dir, ctx, app)
}

/// Every text a frame draws.
fn drawn(app: &mut App, ctx: &Context) -> Vec<String> {
    fn texts(shape: &egui::Shape, to: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => to.push(t.galley.text().to_owned()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| texts(s, to)),
            _ => {}
        }
    }
    let (out, mut said) = (frame(app, ctx, vec![], false, None), Vec::new());
    out.shapes.iter().for_each(|s| texts(&s.shape, &mut said));
    out.drop_without_applying_deltas();
    said
}

#[test]
fn a_dumps_wires_are_listed_without_the_scopes_they_share() {
    let (_dir, ctx, mut app) = simulated(&WIRES);
    let seen = drawn(&mut app, &ctx);
    let has = |seen: &[String], name: &str| seen.iter().any(|t| t == name);
    assert!(
        ["i2c.scl", "i2c.sda", "spi.scl"]
            .iter()
            .all(|n| has(&seen, n)),
        "{seen:?}"
    );
    assert!(!seen.iter().any(|t| t.contains("testbench")), "{seen:?}");
    // A screen reader has the whole of each, and so has its sheet.
    let read = nodes(&mut app, &ctx);
    WIRES
        .iter()
        .for_each(|w| assert_eq!(node(&read, w).label, *w));
    press_own(&mut app, &ctx, WIRES[2]);
    let seen = drawn(&mut app, &ctx);
    assert!(seen.iter().any(|t| t.contains(WIRES[2])), "{seen:?}");
}

/// Two rows never read the same: the one whose short name is typed for another is whole again, cut at
/// its start where the column, which stays as wide as it was, has no room for it.
#[test]
fn a_name_typed_that_is_anothers_short_one_leaves_it_whole() {
    let (_dir, ctx, mut app) = simulated(&WIRES);
    typed(&mut app, &ctx, &format!("Name for {}", WIRES[2]), "i2c.scl");
    let seen = drawn(&mut app, &ctx);
    let count = |is: &dyn Fn(&str) -> bool| seen.iter().filter(|t| is(t)).count();
    // The field alone has it.
    assert_eq!(count(&|t| t == "i2c.scl"), 1, "{seen:?}");
    let whole = |t: &str| t == WIRES[0] || t.starts_with('…') && WIRES[0].ends_with(&t[3..]);
    assert_eq!(count(&whole), 1, "{seen:?}");
    assert_eq!(count(&|t| t == "i2c.sda"), 1, "{seen:?}");
}

/// A picture shows what the window does: the short names and the one typed, over the rows and in what
/// a persistence view is of.
#[test]
fn an_svg_has_the_names_that_the_window_shows() {
    let (_dir, ctx, mut app) = simulated(&WIRES);
    typed(&mut app, &ctx, &format!("Name for {}", WIRES[2]), "CLK");
    let of_rows = svg(&mut app, &ctx);
    press(&mut app, &ctx, "persistence");
    until(&mut app, &ctx, "the fold", |app| {
        (app.tab.capture.as_ref().unwrap().folded()).is_some_and(|f| f.complete)
    });
    let of_view = svg(&mut app, &ctx);
    let says = |svg: &str, words: &str| assert!(svg.contains(&format!(">{words}<")), "{words}");
    for name in ["i2c.scl", "i2c.sda", "CLK"] {
        says(&of_rows, name);
    }
    says(&of_view, "At every rise of i2c.scl");
    for svg in [of_rows, of_view] {
        assert!(!svg.contains("testbench"), "{svg}");
    }
}

/// Wires of long paths have the ends of their names in a decoder's form, which is as wide for them as
/// for any others, and the whole of each for a screen reader.
#[test]
fn a_decoders_form_has_the_end_of_a_long_path() {
    let form = |wires: &[&str]| {
        let (_dir, ctx, mut app) = simulated(wires);
        press(&mut app, &ctx, "+ Row");
        press_listed(&mut app, &ctx, "I2C");
        comes(&mut app, &ctx, "Put it on");
        let read = nodes(&mut app, &ctx);
        let sheet = |n: &&crate::testing::Node| n.role == egui::accesskit::Role::Dialog;
        let wide = read.iter().find(sheet).expect("the form").rect.width();
        let scl = node(&read, "I2C: SCL").value.clone();
        (wide, scl, drawn(&mut app, &ctx))
    };
    let long = ["scl_io", "sda_io"]
        .map(|w| format!("bench.{w}_side_of_the_bus_synchronizer.first_stage.{w}"));
    let (wide, scl, seen) = form(&[&long[0], &long[1]]);
    assert_eq!(scl, long[0]);
    let end = |t: &&String| t.starts_with('…') && t.ends_with("scl_io");
    assert!(
        seen.iter().filter(end).count() > 1,
        "at its row and in the form: {seen:?}"
    );
    assert_eq!(wide, form(&["a", "b"]).0);
}
