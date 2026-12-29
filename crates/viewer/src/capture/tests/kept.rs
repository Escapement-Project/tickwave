//! Rows kept at the top while the others scroll.

use super::*;
use crate::left::Left;

/// Where row `name` is down the window, by its grip, once it has slid there.
fn down(scene: &mut Scene, name: &str) -> f32 {
    at(&scene.eased(vec![]), &format!("Move {name}")).top()
}

/// The channels of these names.
fn of(scene: &Scene, names: &[&str]) -> Vec<usize> {
    let channel = |name: &&str| scene.named().iter().position(|c| c.name == *name);
    names.iter().map(|name| channel(name).unwrap()).collect()
}

/// A decoder's sheet keeps its rows at the top with their wires, and lets them go. Kept, they are as
/// the recording is left, which isn't a change to save, and as it opens again.
#[test]
fn a_decoder_kept_from_its_sheet_is_kept_as_the_recording_opens_again() {
    let (dir, mut scene) = super::right_click::decoded();
    let plot = at(&scene.whole(vec![]), "The whole capture").left();
    let name = (scene.seen().0.into_iter())
        .find(|n| n.label == "SWD" && n.rect.left() < plot && n.rect.top() < 400.0)
        .expect("its name in the column");
    scene.click(name.rect.center());
    scene.press("Keep it at the top");
    let kept = |scene: &Scene| scene.leaving().unwrap().now.kept;
    assert_eq!(kept(&scene), ["SWCLK", "SWDIO"]);
    assert!(!scene.unsaved());
    let left: Left = scene.leaving().unwrap().now;
    scene.press("Let it scroll with the rest");
    assert_eq!(kept(&scene), Vec::<String>::new());

    let sidecar = dir.path().join("swd.annotations.toml");
    let recording = fixture("identify-swd.tickwave");
    let mut again = Scene::open(recording, Some(sidecar), scene.size);
    again.capture.open_as(&scene.ctx, left);
    again.quiet();
    assert_eq!(again.rows.drawn(), (of(&again, &["SWCLK", "SWDIO"]), 2));
}

/// A row kept is drawn first and stays where it is as another is brought into sight, and is in sight
/// itself without the rows scrolled. A picture has it first too, and let go it is back in its place.
#[test]
fn a_kept_row_stays_as_another_is_brought_into_sight() {
    let size = egui::vec2(1440.0, 420.0);
    let mut scene = Scene::open(fixture("energy.tickwave"), None, size);
    scene.quiet();
    let all: Vec<String> = scene.named().iter().map(|c| c.name.clone()).collect();
    let [first, last] = [all[0].as_str(), "DIO0"];
    let was = down(&mut scene, first);
    let [dio] = of(&scene, &[last])[..] else {
        panic!("{last}")
    };
    scene.rows.keep(&[dio], true);
    scene.quiet();
    let kept = down(&mut scene, last);
    assert!(kept < down(&mut scene, first), "it is over the first");
    let foot = size.y - 80.0;
    assert!(down(&mut scene, "P") > foot, "P is out of sight");
    let after = of(&scene, &["P"]);
    let ctx = scene.ctx.clone();
    scene.show_rows(&ctx, after);
    scene.quiet();
    let scrolled = down(&mut scene, "P");
    assert!(scrolled < foot, "P is in sight at {scrolled}");
    assert_eq!(down(&mut scene, last), kept);
    scene.show_rows(&ctx, vec![dio]);
    scene.quiet();
    assert_eq!(down(&mut scene, "P"), scrolled, "nothing scrolls for it");

    let names = picture::names(&picture::taken(&mut scene).svg());
    let names: Vec<&str> = names.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names[..2], [last, first]);

    scene.rows.keep(&[dio], false);
    scene.scroll = Some(0.0);
    scene.quiet();
    assert_eq!(down(&mut scene, first), was);
    assert!(down(&mut scene, last) > was);
}
