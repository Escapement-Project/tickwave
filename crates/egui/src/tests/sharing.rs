//! Analog channels that share a row beside the names' column: a name each, the scales at the row's
//! either side, and how the reader puts one in a row and takes it out (`Graph::shares`).

use egui::accesskit::{Role, Toggled};
use egui::{Key, Rangef, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};

use super::column::cell;
use super::*;
use crate::Share;

/// `OVERLAID` with `overlays` in its sidecar, its channels in the recording's order in a column, for a
/// reader who may have them share rows.
fn sharing(overlays: &str) -> Harness<'static, Host> {
    let sidecar = overlaid_sidecar(overlays);
    let mut h = overlaid(
        Some(&sidecar),
        &[V5, V3, V1, LOAD, POWER],
        0..OVERLAID_LENGTH,
    );
    let host = h.state_mut();
    (host.column, host.shares) = (true, true);
    host.order = vec![V5, V3, V1, LOAD, EN, POWER];
    wait(&mut h);
    h.run_steps(2);
    h
}

/// One rail with the load's current and power, a scale each.
const THREE: &str = "[[overlay]]\nscale = \"own\"\n\
     traces = [{ channel = \"V1\" }, { channel = \"I\" }, { channel = \"P\" }]\n";

/// The row of `channel`.
fn row(h: &Harness<'_, Host>, channel: usize) -> Rect {
    let at = drawn(h).row_of(channel).expect("a row").at;
    Rect::from_x_y_ranges(drawn(h).layout.rect.x_range(), at)
}

/// What the names' column says at `row`, left of the scale, from the top.
fn names(h: &Harness<'_, Host>, row: Rect) -> Vec<(String, Rect)> {
    let scale = drawn(h).layout.plot.left() - 50.0;
    let mut said = cell(h, row.y_range());
    said.retain(|(_, at)| at.left() < scale);
    said.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    said
}

fn words(said: &[(String, Rect)]) -> Vec<&str> {
    said.iter().map(|(words, _)| words.as_str()).collect()
}

/// The buttons that give a channel a row of its own, by what they say.
fn outs(h: &Harness<'_, Host>) -> Vec<(String, Rect)> {
    let all = h.query_all_by_role(Role::Button);
    all.filter_map(|n| Some((n.accesskit_node().label()?, n.rect())))
        .filter(|(says, _)| says.ends_with("a row of its own"))
        .collect()
}

/// Whether a line of `width` in the ink lies in `at`.
fn inked(h: &Harness<'_, Host>, at: Rect, width: f32) -> bool {
    let p = palette();
    flat(&shapes(h)).iter().any(|s| match &s.shape {
        Shape::LineSegment { points, stroke } => {
            stroke.width == width
                && [p.ink, p.ink_2].contains(&stroke.color)
                && points.iter().all(|&x| at.contains(x))
        }
        Shape::Path(path) => {
            path.stroke.width == width && path.points.iter().all(|&x| at.contains(x))
        }
        _ => false,
    })
}

/// Each channel has its name on a line of its own, all from one place, under the label where the file
/// gives one; and the row is never lower than they need.
#[test]
fn each_name_has_a_line_under_the_label_the_file_gives() {
    let mut h = sharing(RAILS);
    let rails = names(&h, row(&h, V5));
    assert_eq!(words(&rails), ["Rails", "V5", "V3", "V1"]);
    let load = names(&h, row(&h, LOAD));
    assert_eq!(words(&load), ["I", "P"]);
    for said in [&rails[..], &load] {
        for pair in said.windows(2) {
            let apart = pair[1].1.center().y - pair[0].1.center().y;
            assert!((apart - 20.0).abs() < 0.6, "{said:?}");
        }
    }
    let lefts = |said: &[(String, Rect)]| -> Vec<f32> { said.iter().map(|s| s.1.left()).collect() };
    assert!(lefts(&rails[1..]).iter().all(|&x| x == rails[1].1.left()));
    assert!(rails[0].1.left() < rails[1].1.left());

    let host = h.state_mut();
    host.state.overlay_heights = BTreeMap::from([(V5, 10.0), (LOAD, 10.0)]);
    host.height = Some(1.0);
    h.run_steps(2);
    let heights = [V5, LOAD].map(|c| row(&h, c).height());
    assert_eq!(heights, [84.0, 44.0]);
}

/// All but a row's first channel have a × that asks for a row of its own.
#[test]
fn a_cross_gives_a_channel_its_row_back() {
    let mut h = sharing(RAILS);
    let all = outs(&h);
    let says = |c: &str| format!("Give {c} a row of its own");
    assert_eq!(words(&all), [says("V3"), says("V1"), says("P")]);
    let lines = names(&h, row(&h, V5));
    assert_eq!(all[1].1.center().y.round(), lines[3].1.center().y.round());
    let at = all[1].1.center();
    h.hover_at(at);
    h.step();
    button(&mut h, at, true);
    button(&mut h, at, false);
    h.run_steps(2);
    assert_eq!(h.state().shared, [Share::Split(V1)]);
    h.state_mut().shares = false;
    h.run_steps(2);
    assert_eq!(outs(&h), []);
}

/// A × and what its channel reads take the same room: the readings have it while the pointer is on the
/// plot, the crosses while it is at the names.
#[test]
fn a_cross_gives_way_to_what_the_channel_reads() {
    let mut h = sharing(RAILS);
    let rails = row(&h, V5);
    let (_, out) = outs(&h)[0].clone();
    let reads = |h: &Harness<'_, Host>| {
        let said = cell(h, rails.y_range()).into_iter();
        said.filter(|(w, at)| at.right() > out.left() && w.ends_with('V') && w.contains("to"))
            .count()
    };
    h.hover_at(rails.left_center() + vec2(100.0, 0.0));
    h.run_steps(2);
    assert_eq!((reads(&h), inked(&h, out, 1.5 * 12.0 / 16.0)), (0, true));
    h.hover_at(rails.center());
    h.run_steps(2);
    assert_eq!((reads(&h), inked(&h, out, 1.5 * 12.0 / 16.0)), (3, false));
}

/// In a row with no more height than its names need, what a channel reads stands clear of the scale's
/// figures and of the name, or isn't said there.
#[test]
fn a_reading_never_stands_on_the_scale_or_the_name() {
    let mut h = sharing(RAILS);
    for height in [84.0, 100.0, 120.0, 160.0] {
        for per in [1, 40, 400] {
            let host = h.state_mut();
            host.state.overlay_heights = BTreeMap::from([(V5, height), (LOAD, height)]);
            host.height = Some(1.0);
            let window = 12_000..12_000 + 100 * per;
            host.state.window = crate::Window::At(window.clone());
            answered(&mut h, window);
            for c in [V5, LOAD] {
                h.hover_at(row(&h, c).center());
                h.run_steps(2);
                let said = cell(&h, row(&h, c).y_range());
                assert!(said.len() > 3, "{said:?}");
                let from = said.iter().find(|(w, _)| ["V5", "I"].contains(&w.as_str()));
                let from = from.expect("a name").1.left();
                let past = |(w, at): &&(String, Rect)| w != "Rails" && at.left() < from;
                assert_eq!(said.iter().find(past), None, "in {height} at {per}");
                for (k, (a, at)) in said.iter().enumerate() {
                    for (b, on) in &said[k + 1..] {
                        let meet = at
                            .shrink2(vec2(0.0, 2.0))
                            .intersects(on.shrink2(vec2(0.0, 2.0)));
                        assert!(!meet, "{a} on {b} in {height} at {per}");
                    }
                }
            }
        }
    }
}

/// Where each has a scale of its own, the first's figures stand beside the row, and at the plot's right
/// those of the second, or of the channel whose name was pressed.
#[test]
fn a_name_pressed_has_its_scale_at_the_rows_right() {
    let mut h = sharing(THREE);
    let at = row(&h, V1);
    let ends = |h: &Harness<'_, Host>, right: bool| -> Vec<String> {
        let plot = drawn(h).layout.plot;
        let x = match right {
            true => Rangef::new(plot.right() - 90.0, plot.right()),
            false => Rangef::new(plot.left() - 50.0, plot.left()),
        };
        let within = Rect::from_x_y_ranges(x, at.y_range());
        let said = texts(h)
            .into_iter()
            .filter(|(_, r)| within.contains_rect(*r));
        said.map(|(w, _)| w.rsplit('\u{a0}').next().unwrap().to_owned())
            .collect()
    };
    let pressed = |h: &Harness<'_, Host>| {
        ["V1", "I", "P"].map(|name| {
            let mut all = h.query_all_by_role_and_label(Role::Button, name);
            all.find_map(|n| n.accesskit_node().toggled())
        })
    };
    assert_eq!(ends(&h, false), ["V", "V"]);
    assert_eq!(ends(&h, true), ["mA", "mA"]);
    let (on, off) = (Some(Toggled::True), Some(Toggled::False));
    assert_eq!(pressed(&h), [None, on, off]);
    let name = h.get_by_role_and_label(Role::Button, "P").rect().center();
    button(&mut h, name, true);
    button(&mut h, name, false);
    h.run_steps(2);
    assert_eq!(pressed(&h), [None, off, on]);
    assert_eq!(
        (ends(&h, false), ends(&h, true)),
        (vec!["V".into(); 2], vec!["mW".into(); 2])
    );
    // Of two, the second's is always there, and one scale for all stands beside the row.
    let h = sharing(RAILS);
    assert_eq!(pressed(&h), [None, None, None]);
}

/// Takes the grip of the row called `name` to `share` of the way down the row of `onto`, looks at the
/// last frame of the drag, and lets go of it, or with `escape` puts it back first. Whether a row was
/// marked, and what was asked.
fn dragged(
    h: &mut Harness<'_, Host>,
    name: &str,
    (onto, share): (usize, f32),
    escape: bool,
) -> (bool, Option<Share>) {
    let grip = h.get_by_label(&format!("Move {name}")).rect().center();
    let to = row(h, onto);
    let to = pos2(grip.x, to.top() + share * to.height());
    let mut marked = false;
    drag_with(h, grip, to - grip, 6, |h| {
        // Shorter than a row's side: the dashes of its outline.
        marked = inked(h, drawn(h).layout.rect, 2.0);
        if escape {
            h.key_press(Key::Escape);
            h.step();
            h.step();
        }
    });
    let mut asked = std::mem::take(&mut h.state_mut().shared);
    assert!(asked.len() < 2, "{asked:?}");
    (marked, asked.pop())
}

/// A row let go over the middle of another analog one joins it, which is marked until then; nearer an
/// edge it goes between, and Escape puts it back.
#[test]
fn a_row_let_go_over_the_middle_of_another_joins_it() {
    let all = [V5, V3, V1, LOAD, EN, POWER];
    let mut h = sharing("");
    let joins = Share::Join {
        from: LOAD,
        onto: V1,
    };
    assert_eq!(dragged(&mut h, "I", (V1, 0.5), true), (true, None));
    assert_eq!(h.state().order, all);
    for share in [0.24, 0.5, 0.76] {
        assert_eq!(
            dragged(&mut h, "I", (V1, share), false),
            (true, Some(joins))
        );
        assert_eq!(h.state().order, all);
    }
    assert_eq!(dragged(&mut h, "I", (V1, 0.1), false), (false, None));
    assert_eq!(h.state().order, [V5, V3, LOAD, V1, EN, POWER]);
}

/// One dragged past others on its way joins from where it stood: its place is given back.
#[test]
fn a_row_that_joins_another_goes_from_where_it_was() {
    let mut h = sharing("");
    let grip = h.get_by_label("Move P").rect().center();
    let [en, load] = [EN, LOAD].map(|c| row(&h, c).center());
    drag_with(&mut h, grip, vec2(0.0, en.y - 20.0 - grip.y), 6, |h| {
        assert_eq!(h.state().order, [V5, V3, V1, LOAD, POWER, EN]);
        h.event(egui::Event::PointerMoved(pos2(grip.x, load.y)));
        h.run_steps(2);
        button(h, pos2(grip.x, load.y), false);
        let share = Share::Join {
            from: POWER,
            onto: LOAD,
        };
        assert_eq!(drawn(h).share, Some(share));
        assert_eq!(h.state().order, [V5, V3, V1, LOAD, EN, POWER]);
    });
}

/// A digital row takes none and is taken by none, a row kept at the top takes none of the others, and
/// without `shares` none joins.
#[test]
fn only_analog_rows_of_one_standing_share() {
    let mut h = sharing("");
    assert_eq!(dragged(&mut h, "P", (EN, 0.5), false), (false, None));
    assert_eq!(dragged(&mut h, "EN", (V1, 0.5), false), (false, None));
    let mut h = sharing("");
    h.state_mut().kept = Some(1);
    h.run_steps(2);
    assert_eq!(dragged(&mut h, "I", (V5, 0.5), false), (false, None));
    let mut h = sharing("");
    h.state_mut().shares = false;
    h.run_steps(2);
    assert_eq!(dragged(&mut h, "I", (V1, 0.5), false), (false, None));
}
