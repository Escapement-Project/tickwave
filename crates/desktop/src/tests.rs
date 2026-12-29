use std::path::Path;

use egui::accesskit::Toggled;
use egui::{Context, Shape, Theme, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use crate::style::contrast;
use crate::{
    DAY, FOCUS_WIDTH, Face, FaceChoice, KeptFace, NIGHT, focus_ring, install, set_desktop_face,
    set_motion,
};

/// The face installed and held still: what a test sees must not depend on the frame it looks.
fn still(ctx: &Context) {
    install(ctx);
    set_motion(ctx, false);
}

/// Focus is a ring of ink just outside the widget, drawn over everything on its layer, so it shows
/// on a chosen button's ink fill as well as on an outline.
#[test]
fn the_focused_widget_has_an_ink_ring_outside_it() {
    let mut h = Harness::builder()
        .with_size(vec2(400.0, 200.0))
        .with_context_setup(still)
        .build_ui(|ui| {
            ui.horizontal(|ui| {
                let _ = ui.add(egui::Button::selectable(true, "Chosen"));
                let _ = ui.button("Outline");
            });
            focus_ring(ui.ctx());
        });
    h.run_steps(2);
    assert_eq!(h.ctx.theme(), Theme::Dark, "the harness starts at night");
    let ink = NIGHT.ink;
    let rings = |h: &Harness<'_>, around: egui::Rect| {
        h.output()
            .shapes
            .iter()
            .filter(|clipped| {
                matches!(&clipped.shape, egui::Shape::Rect(rect)
                    if rect.stroke.width == FOCUS_WIDTH
                        && rect.stroke.color == ink
                        && rect.rect.contains_rect(around)
                        && rect.rect != around)
            })
            .count()
    };
    for label in ["Chosen", "Outline"] {
        let around = h.get_by_label(label).rect();
        assert_eq!(
            rings(&h, around),
            0,
            "{label} has a ring before it has focus"
        );
        h.get_by_label(label).focus();
        h.step();
        h.step();
        assert_eq!(rings(&h, around), 1, "{label} has no ring with focus");
    }
}

/// Three widgets that take the focus on a press, and the host moving the focus to the one its
/// state names, as Verge moves it to Confirm when a question opens.
fn three() -> Harness<'static, Option<&'static str>> {
    Harness::builder()
        .with_size(vec2(400.0, 200.0))
        .with_context_setup(still)
        .build_ui_state(
            |ui, host: &mut Option<&'static str>| {
                ui.horizontal(|ui| {
                    for name in ["First", "Second", "Third"] {
                        let (_, r) = ui.allocate_exact_size(vec2(80.0, 40.0), egui::Sense::click());
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                        if r.clicked() || host.take_if(|n| *n == name).is_some() {
                            r.request_focus();
                        }
                    }
                });
                focus_ring(ui.ctx());
            },
            None,
        )
}

/// The ring follows the last input, as `:focus-visible` does: Tab rings the widget it reaches, a
/// click on a widget that takes the focus on a press doesn't, and Tab on from there rings the
/// next.
#[test]
fn the_ring_shows_for_the_keyboards_focus_not_a_clicks() {
    let mut h = three();
    h.run_steps(2);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert!(h.get_by_label("First").is_focused());
    assert!(ringed(&h, "First"), "Tab");
    h.get_by_label("Second").click();
    h.run_steps(2);
    assert!(h.get_by_label("Second").is_focused());
    assert!(!ringed(&h, "Second"), "a click");
    h.run_steps(3);
    assert!(!ringed(&h, "Second"), "frames after a click");
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert!(h.get_by_label("Third").is_focused());
    assert!(ringed(&h, "Third"), "Tab after a click");
}

/// Whether the widget `label` names has the night's ink ring just outside it.
fn ringed<S>(h: &Harness<'_, S>, label: &str) -> bool {
    ringed_at(h, h.get_by_label(label).rect())
}

/// Whether the night's ink ring lies just outside `around`.
fn ringed_at<S>(h: &Harness<'_, S>, around: egui::Rect) -> bool {
    h.output().shapes.iter().any(|clipped| {
        matches!(&clipped.shape, egui::Shape::Rect(rect)
            if rect.stroke.width == FOCUS_WIDTH
                && rect.stroke.color == NIGHT.ink
                && rect.rect.contains_rect(around)
                && rect.rect != around)
    })
}

/// Where the host moves the focus frames after the last input, the ring follows that input: shown
/// after a key press or an AccessKit action, as a keyboard reader's Enter opening a question, and
/// hidden after a pointer press, though the focus stays where it was.
#[test]
fn the_ring_follows_the_last_input_whichever_frame_the_focus_moves_in() {
    let mut h = three();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    *h.state_mut() = Some("Second");
    h.run_steps(2);
    assert!(h.get_by_label("Second").is_focused());
    assert!(ringed(&h, "Second"), "after a key press");

    let p = h.get_by_label("First").rect().right_bottom() + vec2(20.0, 40.0);
    h.event(egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(3);
    *h.state_mut() = Some("Third");
    h.run_steps(2);
    assert!(h.get_by_label("Third").is_focused());
    assert!(!ringed(&h, "Third"), "after a pointer press");

    h.get_by_label("First").focus();
    h.run_steps(2);
    assert!(ringed(&h, "First"), "after an AccessKit action");
}

/// A text edit a click focuses has the ring, as a page's text input does, and a button a click
/// focuses doesn't; the ring leaves the text edit with the focus.
#[test]
fn a_clicked_text_edit_has_the_ring_and_a_clicked_button_not() {
    let mut h = Harness::builder()
        .with_size(vec2(400.0, 200.0))
        .with_context_setup(still)
        .build_ui_state(
            |ui, text: &mut String| {
                ui.horizontal(|ui| {
                    let r = ui.button("Button");
                    if r.clicked() {
                        r.request_focus();
                    }
                    let name = ui.label("Name").id;
                    ui.add(egui::TextEdit::singleline(text)).labelled_by(name);
                });
                focus_ring(ui.ctx());
            },
            String::new(),
        );
    h.run_steps(2);
    h.get_by_label("Button").click();
    h.run_steps(2);
    assert!(h.get_by_label("Button").is_focused());
    assert!(!ringed(&h, "Button"), "a clicked button");

    let field = egui::Role::TextInput;
    h.get_by_role(field).click();
    h.run_steps(2);
    assert!(h.get_by_role(field).is_focused());
    assert!(
        ringed_at(&h, h.get_by_role(field).rect()),
        "a clicked text edit"
    );
    h.run_steps(3);
    let around = h.get_by_role(field).rect();
    assert!(ringed_at(&h, around), "frames after the click");

    h.get_by_label("Button").click();
    h.run_steps(2);
    assert!(h.get_by_label("Button").is_focused());
    assert!(
        !ringed(&h, "Button"),
        "a button clicked after the text edit"
    );
}

/// A text edit that opens on a click elsewhere, asking for the focus in that frame, keeps it: the
/// ring only reads where the focus is.
#[test]
fn a_text_edit_that_opens_on_a_click_keeps_the_focus() {
    let mut h = Harness::builder()
        .with_size(vec2(400.0, 200.0))
        .with_context_setup(still)
        .build_ui_state(
            |ui, (open, text): &mut (bool, String)| {
                let opens = ui.button("Open").clicked();
                *open |= opens;
                if *open {
                    let field = ui.text_edit_singleline(text);
                    if opens {
                        field.request_focus();
                    }
                }
                focus_ring(ui.ctx());
            },
            (false, String::new()),
        );
    h.run_steps(2);
    h.get_by_label("Open").click();
    h.run_steps(3);
    let field = h.get_by_role(egui::Role::TextInput);
    assert!(field.is_focused());
    assert!(ringed_at(&h, field.rect()));
}

#[test]
fn every_colour_reads_on_what_it_is_drawn_on() {
    for (face_name, face) in [("day", &DAY), ("night", &NIGHT)] {
        // Words on a fill: an identity, the two statuses, an action, and something not ours.
        for (name, on, ground) in [
            ("lume's", face.on_lume, face.lume),
            ("attention's", face.on_status, face.attention_fill),
            ("fault's", face.on_status, face.fault_fill),
            ("an action's", face.page, face.ink),
            ("other firmware's", face.page, face.ink_2),
        ] {
            let ratio = contrast(on, ground);
            assert!(
                ratio >= 4.5,
                "{face_name}: words on {name} fill are {ratio:.2}:1"
            );
        }
        let pairs = [
            // Page text on an ink fill: a selected row or choice.
            ("page on ink", face.page, face.ink, 4.5),
            // Text on the grounds: the page, the panels, notices and fields.
            ("ink on page", face.ink, face.page, 7.0),
            ("ink on surface", face.ink, face.surface, 7.0),
            ("ink on raised", face.ink, face.raised, 7.0),
            ("ink on sunken", face.ink, face.sunken, 7.0),
            ("ink_2 on page", face.ink_2, face.page, 4.5),
            ("ink_2 on surface", face.ink_2, face.surface, 4.5),
            ("ink_2 on raised", face.ink_2, face.raised, 4.5),
            // Status words in the panels and the log.
            (
                "attention_ink on surface",
                face.attention_ink,
                face.surface,
                4.5,
            ),
            ("fault_ink on surface", face.fault_ink, face.surface, 4.5),
            // Control outlines and the trace, against the panels and the plot.
            ("rule on surface", face.rule, face.surface, 3.0),
            ("rule on raised", face.rule, face.raised, 3.0),
            (
                "series_verge on surface",
                face.series_verge,
                face.surface,
                3.0,
            ),
        ];
        for (name, fore, back, least) in pairs {
            let ratio = contrast(fore, back);
            assert!(
                ratio >= least,
                "{face_name}: {name} is {ratio:.2}:1, under {least}:1"
            );
        }
    }
}

/// A window that wears the face kept at `path`.
fn kept(path: &Path) -> Harness<'static, KeptFace> {
    Harness::builder().with_context_setup(still).build_ui_state(
        |ui, kept: &mut KeptFace| {
            kept.wear(ui.ctx());
            ui.label("A face");
        },
        KeptFace::load(Some(path.to_owned())),
    )
}

/// A face the user picks is worn at once and is the next window's, whatever the desktop says.
/// Desktop hands the face back to the desktop.
#[test]
fn a_chosen_face_is_worn_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app").join("face.json");
    let mut h = kept(&path);
    h.run_steps(2);
    assert_eq!(h.ctx.theme(), Theme::Dark, "the harness starts at night");
    h.state_mut().choose(FaceChoice::Day);
    h.run_steps(2);
    assert_eq!(h.ctx.theme(), Theme::Light);

    let mut next = kept(&path);
    set_desktop_face(&next.ctx, Some(Theme::Dark));
    next.run_steps(2);
    assert_eq!(next.ctx.theme(), Theme::Light);

    next.state_mut().choose(FaceChoice::Desktop);
    next.run_steps(2);
    assert_eq!(next.ctx.theme(), Theme::Dark);
    set_desktop_face(&next.ctx, Some(Theme::Light));
    next.run_steps(2);
    assert_eq!(next.ctx.theme(), Theme::Light);
}

/// How much of the window a rectangle over all of it in `colour` hides; None where there is none.
fn covered<S>(h: &Harness<'_, S>, colour: egui::Color32) -> Option<f32> {
    let all = h.ctx.viewport_rect();
    h.output().shapes.iter().rev().find_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.rect == all => {
            (0..=20u8).map(|n| f32::from(n) / 20.0).find(|a| {
                let (is, would) = (r.fill, colour.gamma_multiply(*a));
                (is.a().abs_diff(would.a()) <= 7) && (is.r().abs_diff(would.r()) <= 7)
            })
        }
        _ => None,
    })
}

/// A face the user picks comes under a cover in its own page colour: the old face until that is
/// full, the new one from then on, and a press while it lasts lands on nothing.
#[test]
fn the_window_turns_to_a_chosen_face_under_a_cover() {
    let mut h = Harness::builder()
        .with_step_dt(0.02)
        .with_context_setup(install)
        .build_ui_state(
            |ui, (kept, pressed): &mut (KeptFace, u32)| {
                kept.wear(ui.ctx());
                *pressed += u32::from(ui.button("Press").clicked());
            },
            (KeptFace::load(None), 0),
        );
    h.run_steps(2);
    assert_eq!(covered(&h, DAY.page), None);
    h.state_mut().0.choose(FaceChoice::Day);
    let mut seen = vec![];
    for _ in 0..20 {
        h.step();
        seen.push((h.ctx.theme(), covered(&h, DAY.page)));
        if seen.len() == 3 {
            h.get_by_label("Press").click();
        }
    }
    // The theme read after a frame is the next one's.
    let changed = seen.iter().position(|s| s.0 == Theme::Light).unwrap();
    assert_eq!(seen[changed].1, Some(1.0), "{seen:?}");
    assert_eq!(seen[changed + 1].1, Some(1.0), "{seen:?}");
    let some = |s: &[(Theme, Option<f32>)]| s.iter().filter_map(|s| s.1).collect::<Vec<_>>();
    assert!(some(&seen[..=changed]).is_sorted(), "{seen:?}");
    assert!(
        some(&seen[changed..]).is_sorted_by(|a, b| a >= b),
        "{seen:?}"
    );
    let last = seen.iter().rposition(|s| s.1.is_some()).unwrap();
    assert!((11..=15).contains(&last), "a quarter of a second: {seen:?}");
    assert_eq!(h.state().1, 0, "pressed under the cover");
    h.get_by_label("Press").click();
    h.run_steps(2);
    assert_eq!(h.state().1, 1);
}

/// It opens in the face it keeps, and takes one the desktop changes to, without turning, as it does
/// any where the desktop asks for reduced motion.
#[test]
fn only_a_choice_turns_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("face.json");
    KeptFace::load(Some(path.clone())).choose(FaceChoice::Day);
    let mut h = Harness::builder()
        .with_step_dt(0.02)
        .with_context_setup(install)
        .build_ui_state(
            |ui, kept: &mut KeptFace| kept.wear(ui.ctx()),
            KeptFace::load(Some(path)),
        );
    assert_eq!(h.ctx.theme(), Theme::Light);
    h.state_mut().choose(FaceChoice::Desktop);
    set_desktop_face(&h.ctx, Some(Theme::Light));
    h.step();
    assert_eq!(covered(&h, NIGHT.page), None, "the same face");
    set_desktop_face(&h.ctx, Some(Theme::Dark));
    h.step();
    assert_eq!(
        (h.ctx.theme(), covered(&h, NIGHT.page)),
        (Theme::Dark, None)
    );
    // Nor does a choice, where the window holds still.
    set_motion(&h.ctx, false);
    h.state_mut().choose(FaceChoice::Day);
    h.step();
    let now = (h.ctx.theme(), covered(&h, DAY.page));
    assert_eq!(now, (Theme::Light, None));
}

/// A window with the switch alone, on a desktop that wears `desktop`, in the face `kept` keeps.
fn switched(desktop: Option<Theme>, choice: FaceChoice) -> Harness<'static, KeptFace> {
    let mut kept = KeptFace::load(None);
    kept.choose(choice);
    let mut h = Harness::builder()
        .with_step_dt(0.02)
        .with_context_setup(move |ctx| {
            install(ctx);
            set_desktop_face(ctx, desktop);
        })
        .build_ui_state(
            |ui, kept: &mut KeptFace| {
                kept.wear(ui.ctx());
                let ground = ui.visuals().panel_fill;
                kept.switch(ui, ground);
                focus_ring(ui.ctx());
            },
            kept,
        );
    h.run_steps(3);
    h
}

/// The switch goes to the other face: to following the desktop where that wears it, else to the
/// user's own. Its tooltip says which decides, and what a press goes back to.
#[test]
fn the_switch_follows_the_desktop_in_the_face_it_wears() {
    use FaceChoice::{Day, Desktop, Night};
    let (dark, light) = (Some(Theme::Dark), Some(Theme::Light));
    for (desktop, choice, says, next) in [
        (dark, Desktop, "Night, as the desktop has it", Day),
        (
            dark,
            Day,
            "Day, your own choice. Press for night, as the desktop has it",
            Desktop,
        ),
        (light, Desktop, "Day, as the desktop has it", Night),
        (light, Day, "Day, your own choice", Night),
        (None, Day, "Day, your own choice", Night),
        (None, Night, "Night, your own choice", Day),
    ] {
        let mut h = switched(desktop, choice);
        let night = says.starts_with("Night");
        let toggled = |h: &Harness<'_, KeptFace>| {
            h.get_by_label("Night").accesskit_node().toggled() == Some(Toggled::True)
        };
        assert_eq!(toggled(&h), night, "{desktop:?} {choice:?}");
        h.get_by_label("Night").hover();
        h.run_steps(60);
        assert!(h.query_by_label(says).is_some(), "{says}");
        h.get_by_label("Night").click();
        h.step();
        assert_eq!(h.state().choice(), next, "{desktop:?} {choice:?}");
        h.run_steps(20);
        assert_eq!(h.ctx.theme() == Theme::Dark, !night);
        assert_eq!(toggled(&h), !night);
    }
}

/// While the window turns, the switch rides over the cover: its thumb goes from one end to the
/// other, in the old face until the cover hides half of the window.
#[test]
fn the_switch_rides_over_the_turn() {
    rides(FaceChoice::Day, (&DAY, -33.0), (&NIGHT, -13.0));
    rides(FaceChoice::Night, (&NIGHT, -13.0), (&DAY, -33.0));
}

fn rides(choice: FaceChoice, (from, starts): (&Face, f32), (to, ends): (&Face, f32)) {
    let mut h = switched(None, choice);
    let track = h.get_by_label("Night").rect();
    // The last disc as wide as the thumb: how far its centre is from the track's end, its ink, and
    // whether the cover lies under it.
    let thumb = |h: &Harness<'_, KeptFace>| {
        let shapes = h.output().shapes.iter().rev().map(|s| &s.shape);
        let all = h.ctx.viewport_rect();
        let mut over = true;
        for shape in shapes {
            match shape {
                Shape::Circle(c) if c.radius == 9.5 && c.fill.is_opaque() => {
                    return (c.center.x - track.right(), c.fill, over);
                }
                Shape::Rect(r) if r.rect == all && r.fill.a() > 0 => over = false,
                _ => {}
            }
        }
        panic!("no thumb")
    };
    assert_eq!(thumb(&h), (starts, from.ink, true));
    h.get_by_label("Night").click();
    let mut seen = vec![];
    for _ in 0..20 {
        h.step();
        seen.push((thumb(&h), covered(&h, to.page)));
    }
    let way: Vec<f32> = (seen.iter())
        .map(|((x, ..), _)| (x - starts).abs())
        .collect();
    assert!(way.is_sorted(), "{way:?}");
    assert_eq!((way[0], way[19]), (0.0, (ends - starts).abs()));
    assert!(way.iter().filter(|x| (1.0..19.0).contains(*x)).count() > 5);
    assert!(seen.iter().all(|((.., over), _)| *over), "{seen:?}");
    let turned = (seen.iter()).position(|((_, ink, _), _)| *ink == to.ink);
    let (old, new) = seen.split_at(turned.unwrap());
    assert!(old.iter().all(|((_, ink, _), _)| *ink == from.ink));
    assert!(old.iter().all(|(_, cover)| cover.is_none_or(|c| c < 0.5)));
    assert!(new[0].1 >= Some(0.5), "{seen:?}");
    assert!(new.iter().all(|((_, ink, _), _)| *ink == to.ink));
}

/// A kept face is read from the file Verge's window has always written, and a file the window
/// cannot read gives way to the desktop's face rather than keep the window from opening.
#[test]
fn a_kept_face_reads_back_and_an_unreadable_one_gives_the_desktops() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("face.json");
    std::fs::write(&path, "{\n  \"face\": \"night\"\n}").unwrap();
    assert_eq!(
        KeptFace::load(Some(path.clone())).choice(),
        FaceChoice::Night
    );
    std::fs::write(&path, r#"{"face": "dusk"}"#).unwrap();
    assert_eq!(KeptFace::load(Some(path)).choice(), FaceChoice::Desktop);
}

/// The face is one key of the app's settings file: keeping it leaves the others, and a file that
/// isn't a JSON object is not overwritten.
#[test]
fn keeping_a_face_leaves_the_files_other_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, r#"{"face": "night", "window": {"width": 800}}"#).unwrap();
    let mut kept = KeptFace::load(Some(path.clone()));
    kept.choose(FaceChoice::Day);
    let settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        settings,
        serde_json::json!({"face": "day", "window": {"width": 800}})
    );

    std::fs::write(&path, "[1, 2]").unwrap();
    let mut kept = KeptFace::load(Some(path.clone()));
    kept.choose(FaceChoice::Night);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[1, 2]");
    assert_eq!(
        kept.choice(),
        FaceChoice::Night,
        "worn until the window closes"
    );
}

/// An app's settings, two of its keys: `kept` and `keep` read and write them alone.
#[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Mine {
    width: u32,
    fitted: bool,
}

/// `keep` sets its keys in the settings file and leaves the file's other keys, making the file and
/// its folder where there are none; `kept` reads them back, the defaults where there is no file or
/// the file lacks a key. Neither takes a file that isn't JSON, and `keep` leaves a file that isn't a
/// JSON object as it is.
#[test]
fn kept_settings_leave_the_files_other_keys() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app").join("settings.json");
    assert_eq!(crate::kept::<Mine>(&path).unwrap(), Mine::default());
    let mine = Mine {
        width: 800,
        fitted: true,
    };
    crate::keep(&path, &mine).unwrap();
    assert_eq!(crate::kept::<Mine>(&path).unwrap(), mine);

    std::fs::write(&path, r#"{"face": "night", "width": 640}"#).unwrap();
    assert_eq!(
        crate::kept::<Mine>(&path).unwrap(),
        Mine {
            width: 640,
            fitted: false
        }
    );
    crate::keep(&path, &mine).unwrap();
    let file: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::json!({"face": "night", "width": 800, "fitted": true})
    );

    for not in ["not json", "[1, 2]"] {
        std::fs::write(&path, not).unwrap();
        assert!(crate::keep(&path, &mine).is_err(), "{not}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), not);
    }
    std::fs::write(&path, "not json").unwrap();
    assert!(crate::kept::<Mine>(&path).is_err());
}

/// `change_spare` begins a file that isn't a JSON object again, and leaves any file as it is where
/// the change says there is nothing to write, or refuses.
#[test]
fn a_file_the_program_can_do_without_is_begun_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spare.json");
    let read = || std::fs::read_to_string(&path).unwrap();
    for broken in ["not json", "", "[1, 2]", "{\"width\": 6"] {
        std::fs::write(&path, broken).unwrap();
        crate::change_spare(&path, |_: &mut Mine| Ok(false)).unwrap();
        let no = crate::change_spare(&path, |_: &mut Mine| Err(std::io::Error::other("no")));
        assert_eq!(no.unwrap_err().to_string(), "no");
        assert_eq!(read(), broken, "nothing to write");
        let widen = |mine: &mut Mine| {
            mine.width = 7;
            Ok(true)
        };
        crate::change_spare(&path, widen).unwrap();
        assert_eq!(crate::kept::<Mine>(&path).unwrap().width, 7, "{broken}");
    }
    std::fs::write(&path, r#"{"face": "night"}"#).unwrap();
    crate::change_spare(&path, |_: &mut Mine| Ok(true)).unwrap();
    assert!(read().contains("night"), "the other keys stay: {}", read());
}

/// A settings file that is a link, as a dotfiles folder makes it, stays one: the file it leads to
/// takes the keys, beside the keys it held.
#[cfg(unix)]
#[test]
fn keeping_through_a_link_keeps_the_link() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("dotfiles").join("settings.json");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, r#"{"face": "night"}"#).unwrap();
    let mode = |path: &std::path::Path| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode()
    };
    let was = mode(&target);
    let link = dir.path().join("config").join("settings.json");
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let mine = Mine {
        width: 800,
        fitted: true,
    };
    crate::keep(&link, &mine).unwrap();
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    let file: serde_json::Value = serde_json::from_slice(&std::fs::read(&target).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::json!({"face": "night", "width": 800, "fitted": true})
    );
    assert_eq!(crate::kept::<Mine>(&link).unwrap(), mine);
    assert_eq!(mode(&target), was, "its permissions stay");
}

/// Held still, egui's own animations finish at once as well as the window's.
#[test]
fn reduced_motion_stops_egui_animating_too() {
    let ctx = Context::default();
    set_motion(&ctx, false);
    for theme in [Theme::Dark, Theme::Light] {
        assert_eq!(ctx.style_of(theme).animation_time, 0.0);
    }
    assert!(!crate::motion(&ctx));
    set_motion(&ctx, true);
    assert!(ctx.global_style().animation_time > 0.0);
    assert!(crate::motion(&ctx));
}

/// The face watches the input from `install` on: a pointer press in the window's very first frame
/// already keeps the ring off the widget the host focuses there.
#[test]
fn the_ring_follows_the_input_from_the_first_frame() {
    let ctx = Context::default();
    still(&ctx);
    let input = egui::RawInput {
        events: vec![egui::Event::PointerButton {
            pos: egui::pos2(390.0, 190.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
        ..Default::default()
    };
    let mut around = egui::Rect::NOTHING;
    let output = ctx.run_ui(input, |ui| {
        let (rect, r) = ui.allocate_exact_size(vec2(80.0, 40.0), egui::Sense::click());
        r.request_focus();
        around = rect;
        focus_ring(ui.ctx());
    });
    let ringed = (output.shapes.iter()).any(|clipped| {
        matches!(&clipped.shape, egui::Shape::Rect(rect)
            if rect.stroke.width == FOCUS_WIDTH && rect.rect.contains_rect(around))
    });
    output.drop_without_applying_deltas();
    assert!(!ringed);
}
