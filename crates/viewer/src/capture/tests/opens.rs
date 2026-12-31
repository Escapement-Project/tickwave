//! How a recording opens, saved with it.

use super::*;
use crate::capture::off::Saves;

const NOTHING: Result<Saves, Marked> = Err(annotation_edit::NOTHING_TO_SAVE);
const PART: std::ops::Range<i64> = 376_900_000..377_300_000;

fn open(recording: &Path) -> Scene {
    Scene::open(recording.to_owned(), None, egui::vec2(1600.0, 900.0))
}

/// Saves, and gives what is said of it.
fn save(scene: &mut Scene) -> Option<String> {
    assert_eq!(scene.to_save(), Ok(Saves::Notes));
    let Scene { capture, ctx, .. } = &mut *scene;
    capture.save_notes(ctx, None, None);
    scene.until("the save", |s| s.to_save() == NOTHING);
    scene.saved()
}

/// The stretch shown, a row moved or one hidden is something to save, where the notes go, and no
/// change the reader is asked about. The recording opens so then, and once it is as captured
/// again, Save has nothing of it kept.
#[test]
fn how_it_stands_is_something_to_save() {
    for beside in [false, true] {
        if beside && !generated("identify-swd.swd.jsonl") {
            continue;
        }
        let (_dir, recording) = identify_copy(beside);
        let mut scene = open(&recording);
        scene.quiet();
        assert_eq!(scene.to_save(), NOTHING);
        scene.state.window = Window::At(PART);
        assert!(
            !scene.unsaved() && !scene.editing_changed(),
            "a pan is none"
        );
        let file = match beside {
            true => "identify-swd.annotations.toml",
            false => "identify-swd.tickwave",
        };
        let said = format!("Saved {file}. It opens on the window shown.");
        assert_eq!(save(&mut scene), Some(said));
        scene.state.window = Window::At(PART.start..PART.end + 1);
        let wrote = format!("Saved {file}");
        assert_eq!(scene.saved(), Some(wrote), "it isn't what opens");

        let mut scene = open(&recording);
        assert_eq!(scene.state.window, Window::At(PART));
        assert_eq!((scene.rows(), scene.to_save()), (vec![0, 1], NOTHING));
        scene.rows.put_first(vec![1]);
        assert_eq!(scene.rows(), [1, 0]);
        let said = "It opens on the window shown, with the rows in this order.";
        assert_eq!(save(&mut scene), Some(format!("Saved {file}. {said}")));

        let mut scene = open(&recording);
        assert_eq!((scene.rows(), scene.to_save()), (vec![1, 0], NOTHING));
        scene.rows.set(0, false);
        let said = "It opens on the window shown, with 1 channel hidden.";
        assert_eq!(save(&mut scene), Some(format!("Saved {file}. {said}")));

        let mut scene = open(&recording);
        assert_eq!((scene.rows(), scene.to_save()), (vec![1], NOTHING));
        scene.rows.set(0, true);
        scene.rows.put_first(vec![0]);
        scene.state.window = Window::Follow { span: i64::MAX };
        let said = format!("Saved {file}. It opens on all of it.");
        assert_eq!(save(&mut scene), Some(said));
        let scene = open(&recording);
        assert_eq!(scene.rows(), [0, 1]);
        assert_eq!(scene.stored.window(), Window::Follow { span: i64::MAX });
    }
}
