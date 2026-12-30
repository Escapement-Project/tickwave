//! The decoders' sheet carried over to a decode that takes the place of the one it was open over
//! (`DecodeState::carry_sheet`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::accesskit::Role;
use egui::{Key, Rect};
use egui_kittest::kittest::{NodeT, by};

use super::sheet::{TURNAROUND, turnaround};
use super::{
    Configuring, Decode, DecodeOptions, DecodeState, Duration, Harness, Instant, Progress,
    Queryable, SWD, configuring, fixture, opening, registry, stepped,
};
use crate::tests::{
    ADD, SHEET_STEPS, finished, form_open, from_host, list_open, open_form, shut_sheet,
    type_setting,
};

/// `recipe` decoded, the form of its decoder `label` open.
fn form(recipe: &str, label: &str) -> Harness<'static, Configuring> {
    let mut h = configuring(recipe, 0..1_000_000);
    stepped(&mut h, "decoded", finished);
    h.run_steps(2);
    if !label.is_empty() {
        open_form(&mut h, label);
        assert!(form_open(&h));
    }
    h
}

/// Another decode in the place of `h`'s, its sheet carried over, which is bound once what is returned
/// is set.
fn replaced(h: &mut Harness<'static, Configuring>) -> Arc<AtomicBool> {
    let ready = Arc::new(AtomicBool::new(false));
    let (gate, open) = (Arc::clone(&ready), opening(fixture()));
    let ctx = h.ctx.clone();
    let v = h.state_mut();
    let later = Decode::start(
        &ctx,
        DecodeOptions::default(),
        registry(),
        v.decode.recipe(),
        move || {
            let t = Instant::now();
            while !gate.load(Ordering::Relaxed) {
                assert!(t.elapsed() < Duration::from_secs(20), "opened");
                std::thread::sleep(Duration::from_millis(1));
            }
            open()
        },
    );
    let of = std::mem::replace(&mut v.decode, Arc::new(later));
    let was = std::mem::take(&mut v.decoded);
    v.decoded = DecodeState::default();
    v.decoded.open(Some(was.opened().to_vec()));
    v.decoded.carry_sheet(Arc::into_inner(of).unwrap(), was);
    ready
}

/// Has the decode that `replaced` put there bound, and drawn.
fn bound(h: &mut Harness<'static, Configuring>, ready: &AtomicBool) {
    assert!(matches!(h.state().decode.progress(), Progress::Binding));
    ready.store(true, Ordering::Relaxed);
    stepped(h, "bound", |d| matches!(d.progress(), Progress::Running(_)));
    h.run_steps(4);
    assert!(!h.state().decoded.stands_in(), "the one before is let go");
}

/// What the sheet has that is pressed or typed in, and where.
fn laid(h: &Harness<'_, Configuring>) -> Vec<(Role, Option<String>, Rect)> {
    let sheet = h.get(by().role(Role::Dialog));
    let all = sheet.query_all(by().predicate(|n| {
        let role = n.role();
        [Role::Button, Role::ComboBox, Role::TextInput].contains(&role)
    }));
    all.map(|n| {
        let of = n.accesskit_node();
        (of.role(), of.label(), n.rect())
    })
    .collect()
}

/// A form with a setting half typed goes on over the decode in the place of its own: nothing in it
/// moves while that isn't bound, the field keeps its text and the focus, and Enter there is made once
/// it is bound.
#[test]
fn a_form_half_typed_goes_on_over_the_next_decode() {
    let mut h = form(SWD, "SWD");
    type_setting(&mut h, TURNAROUND, "2");
    let before = laid(&h);
    let typed = |h: &Harness<'_, Configuring>| {
        let field = h.get(by().label(TURNAROUND).role(Role::TextInput));
        (field.value(), field.is_focused())
    };
    assert_eq!(typed(&h), (Some("2".to_owned()), true));
    let first = replaced(&mut h);
    let mut ready = Arc::clone(&first);
    for frame in 0..4 {
        if frame == 2 {
            // One more in its place, before it was ever bound.
            ready = replaced(&mut h);
            first.store(true, Ordering::Relaxed);
        }
        h.step();
        assert_eq!(laid(&h), before, "frame {frame}");
        assert_eq!(typed(&h), (Some("2".to_owned()), true));
    }
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().decoded.stands_in() && form_open(&h));
    assert_eq!(typed(&h).0.as_deref(), Some("2"), "not made yet");
    bound(&mut h, &ready);
    stepped(&mut h, "made", |d| turnaround(d) == Some(2));
    assert!(form_open(&h), "it stays open");
    assert_eq!(typed(&h).0.as_deref(), Some("2"));
}

/// A decoder's form filled in and put on while the next decode isn't bound adds it to that, and Take
/// it off takes one off that.
#[test]
fn what_is_pressed_meanwhile_is_made_of_the_next_decode() {
    let count = |h: &Harness<'_, Configuring>| h.state().decode.recipe().analyses.len();
    let mut h = form(SWD, "");
    let had = count(&h);
    from_host(&mut h, ADD);
    h.get(by().role(Role::TextInput)).type_text("trst");
    h.run_steps(2);
    let ready = replaced(&mut h);
    h.run_steps(2);
    assert!(list_open(&h));
    let field = h.get(by().role(Role::TextInput));
    assert_eq!(
        (field.value().as_deref(), field.is_focused()),
        (Some("trst"), true)
    );
    shut_sheet(&mut h);
    assert!(!h.state().decoded.stands_in(), "nothing shows it");
    bound(&mut h, &ready);

    open_form(&mut h, "SWD");
    let ready = replaced(&mut h);
    h.run_steps(2);
    h.get_by_label("Take it off").click();
    h.run_steps(SHEET_STEPS);
    assert_eq!(count(&h), had, "none is bound");
    bound(&mut h, &ready);
    stepped(&mut h, "taken off", |d| d.recipe().analyses.len() < had);
}
