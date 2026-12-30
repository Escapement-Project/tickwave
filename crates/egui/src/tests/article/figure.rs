//! The stretch of a note or an item in an app's page (`Article::figure`).

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use egui::epaint::ClippedShape;
use egui::{Color32, Key, Rangef, Rect, Role, Shape, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use super::view::{Page, WIDE, article, dressed, frames, go_to, page, read, rests, says};
use super::{READ, TABLES, hand, swd};
use crate::decode::Progress;
use crate::tests::record::fixture;
use crate::tests::{Gate, Opens, click, flat, gating, palette, texts_of};
use crate::{Article, Palette};
use escapement_tickwave_view::Bytes;
use escapement_tickwave_view::roles::Host as RoleHost;

/// The SWD fixture under figures of what `cites` names.
fn figured(cites: &[&'static str]) -> Harness<'static, Page> {
    let mut h = read(WIDE);
    h.state_mut().figures = cites.to_vec();
    rests(&mut h);
    h
}

fn at(h: &Harness<'_, Page>, n: usize) -> Rect {
    h.state().figured[n].rect
}

/// What is painted in `rect`.
fn inside(h: &Harness<'_, Page>, rect: Rect) -> Vec<ClippedShape> {
    let within = |s: &ClippedShape| {
        rect.expand(1.0)
            .contains_rect(s.shape.visual_bounding_rect())
    };
    let mut shapes = flat(&h.output().shapes);
    shapes.retain(within);
    shapes
}

/// The ground its rows are drawn on.
fn ground(h: &Harness<'_, Page>, n: usize) -> Rect {
    let surface = |s: &ClippedShape| match &s.shape {
        Shape::Rect(r) => (r.fill == palette().surface).then_some(r.rect),
        _ => None,
    };
    let shapes = inside(h, at(h, n));
    shapes.iter().find_map(surface).unwrap()
}

/// Where in `row` what is drawn in `ink`, or in any, stands upright, from the left.
fn uprights(h: &Harness<'_, Page>, row: Rect, ink: Option<Color32>) -> Vec<Rangef> {
    let middle = row.center().y;
    let mut spans: Vec<Rangef> = Vec::new();
    for s in inside(h, row) {
        let Shape::Mesh(mesh) = &s.shape else {
            continue;
        };
        for t in mesh.indices.as_chunks::<3>().0 {
            let v = t.map(|i| mesh.vertices[i as usize]);
            let ys = v.map(|v| v.pos.y);
            let over = ys.iter().any(|y| *y < middle) && ys.iter().any(|y| *y > middle);
            if over && ink.is_none_or(|ink| v[0].color == ink) {
                let xs = v.map(|v| v.pos.x);
                spans.push(Rangef::new(
                    xs.into_iter().fold(f32::INFINITY, f32::min),
                    xs.into_iter().fold(f32::NEG_INFINITY, f32::max),
                ));
            }
        }
    }
    spans.sort_by(|a, b| a.min.total_cmp(&b.min));
    spans.dedup_by(|b, a| {
        let same = b.min <= a.max + 0.1;
        if same {
            a.max = a.max.max(b.max);
        }
        same
    });
    spans
}

/// Its words, the channels it is on, the item in its decoder's row and what it measures; for a screen
/// reader a link that says them.
#[test]
fn it_has_its_words_its_rows_and_its_measure() {
    let h = figured(&["dpidr-read"]);
    let shapes = inside(&h, at(&h, 0));
    let texts = texts_of(&shapes);
    assert_eq!(
        texts,
        [
            "Reading the ID register",
            "The first thing a probe asks.",
            "SWCLK",
            "SWDIO",
            "SWD",
            "Read DP 0x00: OK, 0x6BA02477",
            "SWCLK 999.93\u{a0}kHz mean of 45 periods",
            "probe",
            "target",
            "neither",
        ]
    );
    let link = h.get_by_role_and_label(Role::Link, "Reading the ID register");
    let words = "The first thing a probe asks. SWCLK 999.93\u{a0}kHz mean of 45 periods";
    assert_eq!(link.accesskit_node().description().as_deref(), Some(words));
}

/// The item's own span and 6 % of it on either side: its clock has 46 periods' edges, the first of them
/// where the item starts.
#[test]
fn it_shows_the_stretch_around_it() {
    let h = figured(&["dpidr-read", "clocked"]);
    for n in [0, 1] {
        let all = ground(&h, n);
        let clock = Rect::from_min_size(all.min, vec2(all.width(), 26.0));
        let edges = uprights(&h, clock, None);
        let mesh = inside(&h, clock).into_iter().find_map(|s| match s.shape {
            Shape::Mesh(mesh) => Some(mesh.calc_bounds()),
            _ => None,
        });
        let off = mesh.unwrap().center().y - clock.center().y;
        assert!(off.abs() < 1.0, "in the middle of its row: {off}");
        assert_eq!(edges.len(), 92, "{n}");
        let from = all.left() + all.width() * 0.06 / 1.12;
        assert!(
            (edges[0].center() - from).abs() < 1.5,
            "{n}: {:?}",
            edges[0]
        );
    }
}

/// What the view does leaves it where it is.
#[test]
fn it_stays_where_it_is() {
    let mut h = figured(&["dpidr-read"]);
    let drawn = |h: &Harness<'_, Page>| {
        let shapes = inside(h, ground(h, 0));
        let bounds = shapes.iter().map(|s| s.shape.visual_bounding_rect());
        bounds.collect::<Vec<_>>()
    };
    let before = drawn(&h);
    assert!(before.len() > 3);
    h.state_mut().articles[0].set_window(0..1000);
    rests(&mut h);
    go_to(&mut h, "clocked");
    assert_eq!(drawn(&h), before);
}

/// It is laid out once with all of its rows, however long those take to read, and keeps its height.
#[test]
fn it_keeps_the_height_it_comes_with() {
    let mut h = read(WIDE);
    h.state_mut().figures = vec!["dpidr-read", "attach", "nowhere"];
    let mut tall: Vec<Vec<f32>> = vec![vec![]; 3];
    for _ in 0..200 {
        h.step();
        for (n, tall) in tall.iter_mut().enumerate() {
            let is = at(&h, n).height();
            if is > 0.0 && tall.last() != Some(&is) {
                tall.push(is);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(tall.iter().all(|tall| tall.len() == 1), "{tall:?}");
    assert_eq!(texts_of(&inside(&h, at(&h, 2))), ["no annotation nowhere"]);
}

/// A press goes there, as one on a link does; so does Enter.
#[test]
fn a_press_on_it_goes_there() {
    for by_key in [false, true] {
        let mut h = figured(&["dpidr-read"]);
        h.state_mut().above = 600.0;
        rests(&mut h);
        let before = article(&h).window();
        match by_key {
            true => {
                h.key_press(Key::Tab);
                h.step();
                assert!(h.state().figured[0].has_focus());
                let around = |s: &ClippedShape| {
                    let at = at(&h, 0);
                    matches!(&s.shape, Shape::Rect(r) if r.rect == at && r.stroke.width > 0.0)
                };
                assert!(h.output().shapes.iter().any(around));
                h.key_press(Key::Enter);
            }
            false => {
                let on = ground(&h, 0).center();
                click(&mut h, on);
            }
        }
        frames(&mut h, 60);
        rests(&mut h);
        assert!(says(&h, "Shut what's selected"));
        assert_ne!(article(&h).window(), before);
        let (own, view) = (at(&h, 0), h.state().at[0]);
        assert!(
            h.state().scrolled > 0.0 && view.bottom() < 701.0,
            "{own:?} {view:?}"
        );
    }
}

/// An analog channel has the ends of its scale beside it, those of the whole recording, so that two
/// figures of it have the same.
#[test]
fn an_analog_channel_has_its_scale() {
    let notes = r#"
[[annotation]]
id = "early"
start = 100000
end = 200000
channels = ["V", "DIO0"]
label = "Early"

[[annotation]]
id = "late"
start = 2000000
end = 2100000
channels = ["V"]
label = "Late"

[[annotation]]
id = "level"
start = 4000
end = 20000
channels = ["I"]
label = "Level"
"#;
    let mut h = page(WIDE, |ctx| {
        let file = fixture("energy.tickwave");
        let notes = hand(&file, notes);
        let article = Article::of_bytes(ctx, "energy", file, Some(&notes)).unwrap();
        vec![dressed(article)]
    });
    h.state_mut().figures = vec!["early", "late", "level"];
    rests(&mut h);
    let [early, late] = [0, 1].map(|n| texts_of(&inside(&h, at(&h, n))));
    assert_eq!(early[0], "Early");
    assert_eq!(early[1], "V");
    let scale = &early[2..4];
    assert!(
        scale.iter().all(|end| end.ends_with("\u{a0}V")),
        "{scale:?}"
    );
    assert_eq!(early[4..], ["DIO0"]);
    assert_eq!(late[1..], [&["V".to_owned()], scale].concat());
    let line = |n| {
        let ground = ground(&h, n);
        // Nothing stands under the rows of a note that measures nothing.
        assert!(at(&h, n).bottom() - ground.bottom() < 5.0);
        let row = Rect::from_min_size(ground.min, vec2(ground.width(), 56.0));
        let lines: Vec<Rect> = (flat(&h.output().shapes).iter())
            .filter(|s| s.clip_rect == row && matches!(s.shape, Shape::Mesh(_)))
            .map(|s| s.shape.visual_bounding_rect())
            .collect();
        let [line] = lines[..] else {
            panic!("{lines:?}");
        };
        assert!(line.left() < row.left() && line.right() > row.right());
        assert!(line.top() > row.top() && line.bottom() < row.bottom());
        line
    };
    assert!(line(0).height() > 20.0);
    let level = line(2);
    assert!(
        level.height() < 10.0,
        "its noise, on the whole's scale: {level:?}"
    );
}

/// The wires are drawn in the pens of who drives them, with those named under them where the page's
/// colours tell them apart.
#[test]
fn it_names_who_drives_the_wires() {
    let (red, blue) = (Color32::from_rgb(200, 0, 0), Color32::from_rgb(0, 0, 200));
    let look = |colour| RoleHost {
        colour: Some(colour),
        ..RoleHost::default()
    };
    let mut roles = palette();
    roles.roles.insert("probe".into(), look(red));
    roles.roles.insert("target".into(), look(blue));
    let of = |p: Palette| {
        let mut h = figured(&["dpidr-read"]);
        h.state_mut().articles[0].palette(p);
        rests(&mut h);
        h
    };
    let h = of(roles);
    let texts = texts_of(&inside(&h, at(&h, 0)));
    assert!(texts.iter().any(|t| t == "probe") && texts.iter().any(|t| t == "target"));
    let all = ground(&h, 0);
    let data = Rect::from_min_size(all.min + vec2(0.0, 26.0), vec2(all.width(), 26.0));
    let last = |ink| uprights(&h, data, Some(ink)).last().unwrap().max;
    let first = |ink| uprights(&h, data, Some(ink))[0].min;
    // The probe asks, and the chip answers.
    assert!(first(red) < first(blue) && last(red) < last(blue));

    let mut alike = palette();
    alike.trace = None;
    let h = of(alike);
    let texts = texts_of(&inside(&h, at(&h, 0)));
    assert!(!texts.iter().any(|t| t == "probe"), "{texts:?}");
}

/// A note that says who drove a wire.
const DRIVEN: &str = r##"
[[role]]
name = "tester"
label = "The tester"
colour = "#00c800"

[[annotation]]
id = "driven"
start = 377094557
end = 377100557
channels = ["SWDIO"]
label = "Driven"
paint = "tester"
"##;

/// What a note of the sidecar says of who drives a wire comes over what the decoder has.
#[test]
fn a_notes_own_drivers_come_first() {
    let mut h = page(WIDE, |ctx| {
        let notes = hand(&swd(), &format!("{}{DRIVEN}", super::decodes()));
        let article = Article::of_bytes(ctx, "swd", swd(), Some(&notes)).unwrap();
        vec![dressed(article)]
    });
    h.state_mut().figures = vec!["dpidr-read", "driven"];
    // What it is laid out with half a second on, it keeps.
    frames(&mut h, 20);
    rests(&mut h);
    let green = Color32::from_rgb(0, 200, 0);
    let all = ground(&h, 0);
    let data = Rect::from_min_size(all.min + vec2(0.0, 26.0), vec2(all.width(), 26.0));
    let (all, own) = (uprights(&h, data, None), uprights(&h, data, Some(green)));
    assert!(!own.is_empty() && own.len() < all.len());
    assert_eq!(own, all[..own.len()], "the first six bits are its");
    let texts = texts_of(&inside(&h, at(&h, 1)));
    assert_eq!(texts, ["Driven", "SWDIO", "The tester"]);
}

/// An item that no decoder here reads has its note's words and why.
#[test]
fn one_that_is_not_decoded_says_why() {
    let tables = TABLES.replace("version = 1", "version = 99");
    let notes = "
[[annotation]]
id = \"read\"
ref = \"swd/transfer/377095057\"
label = \"The read\"
";
    let mut h = page(WIDE, |ctx| {
        let notes = hand(&swd(), &format!("{tables}{notes}"));
        let article = Article::of_bytes(ctx, "swd", swd(), Some(&notes)).unwrap();
        vec![dressed(article)]
    });
    h.state_mut().figures = vec!["read"];
    rests(&mut h);
    let texts = texts_of(&inside(&h, at(&h, 0)));
    assert_eq!(texts[0], "The read", "{texts:?}");
    assert_eq!(texts.len(), 2);
}

/// Whether the decode still reads what its analyses are bound by.
fn binding(h: &Harness<'_, Page>) -> bool {
    let (decode, _) = article(h).decoded.as_ref().unwrap();
    decode.progress() == Progress::Binding
}

/// One whose item isn't decoded by then has its words and what it waits for, and its rows once it is.
#[test]
fn one_that_takes_long_says_what_it_waits_for() {
    let gate: Arc<Gate> = Arc::default();
    gate.close();
    let mut h = page(WIDE, |_| vec![]);
    // An article waits for its worker to end.
    let _opens = Opens(Arc::clone(&gate));
    // The view opens it first, then what decodes.
    let (file, held, opened) = (swd(), Arc::clone(&gate), AtomicU32::new(0));
    let bytes: Arc<dyn Bytes> = Arc::new(Arc::<[u8]>::from(file.clone()));
    let open = move || {
        Ok(match opened.fetch_add(1, Ordering::Relaxed) {
            0 => Arc::clone(&bytes),
            _ => gating(Arc::clone(&bytes), &held),
        })
    };
    let notes = hand(&file, &super::decodes());
    let article = Article::with(&h.ctx, "swd".into(), Arc::new(open), Some(&notes)).unwrap();
    h.state_mut().articles = vec![dressed(article)];
    h.state_mut().figures = vec!["dpidr-read", READ];
    let waits = Instant::now();
    h.step();
    while [0, 1].iter().any(|n| at(&h, *n).height() == 0.0) {
        assert!(waits.elapsed().as_secs() < 30, "they are laid out");
        // What binds it is let through, and none of the pass.
        if gate.holding() > 0 && binding(&h) {
            gate.pass(1);
        }
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    h.step();
    let texts = |h: &Harness<'_, Page>| [0, 1].map(|n| texts_of(&inside(h, at(h, n))));
    let waits = texts(&h);
    for (says, label) in waits.iter().zip(["Reading the ID register", READ]) {
        assert_eq!(says[..4], [label, "SWCLK", "SWDIO", "SWD"]);
        assert!(says[4].starts_with("pending"), "{says:?}");
    }
    let tall = [0, 1].map(|n| at(&h, n).height());
    gate.open();
    rests(&mut h);
    for says in texts(&h) {
        assert!(says[4].starts_with("Read DP"), "{says:?}");
    }
    assert_eq!([0, 1].map(|n| at(&h, n).height()), tall);
}

/// Its page scrolled, it is what it was, and at rest it asks for no frame.
#[test]
fn it_rests() {
    let mut h = figured(&["dpidr-read", READ]);
    let drawn = |h: &Harness<'_, Page>| {
        let ground = ground(h, 0);
        let clock = Rect::from_min_max(ground.min, pos2(ground.right(), ground.top() + 26.0));
        let within = |s: &ClippedShape| ground.contains_rect(s.clip_rect);
        let shapes = inside(h, ground).into_iter().filter(within);
        let clips = shapes.map(|s| s.clip_rect.translate(-ground.min.to_vec2()));
        (uprights(h, clock, None).len(), clips.collect::<Vec<_>>())
    };
    let before = drawn(&h);
    assert_eq!(before.0, 92);
    h.state_mut().links = (vec![("a line", "clocked")], 31.0);
    h.step();
    rests(&mut h);
    assert_eq!(drawn(&h), before);
    assert!(!h.ctx.has_requested_repaint());
}

/// Two of the same are two: each has the focus in its turn.
#[test]
fn one_can_stand_twice() {
    let mut h = figured(&["dpidr-read", "dpidr-read"]);
    for has in [[true, false], [false, true]] {
        h.key_press(Key::Tab);
        h.step();
        assert_eq!([0, 1].map(|n| h.state().figured[n].has_focus()), has);
    }
}

/// One whose channels fail to read has them once they can be.
#[test]
fn one_that_fails_to_read_comes_by_itself() {
    let gate: Arc<Gate> = Arc::default();
    let mut h = page(WIDE, |_| vec![]);
    let (file, held) = (swd(), Arc::clone(&gate));
    let bytes: Arc<dyn Bytes> = Arc::new(Arc::<[u8]>::from(file.clone()));
    let open = move || Ok(gating(Arc::clone(&bytes), &held));
    let notes = hand(&file, DRIVEN);
    let article = Article::with(&h.ctx, "swd".into(), Arc::new(open), Some(&notes)).unwrap();
    gate.fail(true);
    h.state_mut().articles = vec![dressed(article)];
    h.state_mut().figures = vec!["driven"];
    let until = |h: &mut Harness<'_, Page>, done: &dyn Fn(&Harness<'_, Page>) -> bool| {
        let t = Instant::now();
        while !done(h) {
            assert!(t.elapsed().as_secs() < 20, "{} failed", gate.failed());
            // The harness's own frames are a quarter of a second each: what failed would be asked for
            // again before anything else is read.
            frames(h, 1);
        }
    };
    h.step();
    until(&mut h, &|h| at(h, 0).height() > 0.0 && gate.failed() > 3);
    let drawn = |h: &Harness<'_, Page>| uprights(h, ground(h, 0), None).len();
    assert!(drawn(&h) <= 3);
    gate.fail(false);
    until(&mut h, &|h| drawn(h) > 3);
}

/// What turns up after it was laid out doesn't make it taller.
#[test]
fn one_laid_out_too_early_keeps_its_height() {
    let gate: Arc<Gate> = Arc::default();
    let mut h = page(WIDE, |_| vec![]);
    let _opens = Opens(Arc::clone(&gate));
    let (file, held) = (swd(), Arc::clone(&gate));
    let bytes: Arc<dyn Bytes> = Arc::new(Arc::<[u8]>::from(file.clone()));
    let open = move || Ok(gating(Arc::clone(&bytes), &held));
    let notes = hand(&file, DRIVEN);
    let article = Article::with(&h.ctx, "swd".into(), Arc::new(open), Some(&notes)).unwrap();
    gate.close();
    h.state_mut().articles = vec![dressed(article)];
    h.state_mut().figures = vec!["driven"];
    let mut waits = 0..1000;
    h.step();
    while at(&h, 0).height() == 0.0 {
        waits.next().expect("it is laid out");
        gate.pass(1);
        h.step();
    }
    let tall = at(&h, 0).height();
    assert_eq!(texts_of(&inside(&h, at(&h, 0))), ["Driven", "SWDIO"]);
    gate.open();
    rests(&mut h);
    assert!(uprights(&h, ground(&h, 0), None).len() > 3, "it is read");
    assert_eq!(at(&h, 0).height(), tall);
}
