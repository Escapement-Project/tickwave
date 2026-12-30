//! Where Tab goes among the rows with the shelf open over some of them.

use egui::{Event, Key, Modifiers, Rect, Vec2, vec2};

use super::adding::showing;
use super::converting::{data, settled};
use super::entries::sent;
use super::*;

const SIZE: Vec2 = vec2(1440.0, 900.0);

/// What has the focus: its label, its place, and as much of that as shows.
fn focused(app: &mut App, ctx: &Context) -> (String, Rect, Rect) {
    let nodes = sent(app, ctx, SIZE, vec![]);
    let label = nodes.iter().find(|n| n.focused).map(|n| n.label.clone());
    let on = ctx.memory(|m| m.focused());
    let places = |w: &egui::WidgetRect| (w.rect, w.interact_rect);
    let places = |on| ctx.viewport(|v| v.prev_pass.widgets.get(on).map(places));
    let (all, shows) = on.and_then(places).expect("something has the focus");
    (label.unwrap_or_default(), all, shows)
}

/// What Tab comes to, once round the window, each in sight.
fn round(app: &mut App, ctx: &Context, modifiers: Modifiers) -> Vec<String> {
    let mut labels: Vec<String> = Vec::new();
    for _ in 0..80 {
        let tab = Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        // Going back, the focus comes a frame after the key, and the rows scroll in the next.
        for events in [vec![tab], vec![], vec![]] {
            sent(app, ctx, SIZE, events);
        }
        let (label, all, shows) = focused(app, ctx);
        assert!(
            shows.height() >= all.height().min(16.0),
            "{label} at {all:?} shows {shows:?}, after {labels:?}"
        );
        if labels.first() == Some(&label) {
            return labels;
        }
        labels.push(label);
    }
    panic!("never round: {labels:?}");
}

/// Where the shelf leaves the rows some room, those of their controls that Tab comes to, `rows` among
/// them, are scrolled into it, forward and back. Where it leaves them none, it passes them by.
fn goes_round(ctx: &Context, mut app: App, rows: &[&str]) {
    open_list(&mut app, List::Pairs);
    for (shelf, reaches) in [(600.0, true), (900.0, false)] {
        app.shared.shelf = Some(shelf);
        for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
            let labels = round(&mut app, ctx, modifiers);
            let comes = |to: &str| labels.iter().any(|l| l.starts_with(to));
            for row in rows {
                let says = format!("{row} of {labels:?}, the shelf {shelf} tall");
                assert_eq!(comes(row), reaches, "{says}");
            }
            for beside in ["Plot.", "The whole capture", "find", "From wire"] {
                assert!(comes(beside), "{beside} of {labels:?}");
            }
        }
    }
}

#[test]
fn tab_comes_to_nothing_that_the_shelf_covers() {
    let ctx = desktop_context();
    let dir = copies(&[("identify-swd.tickwave", "identify-swd.tickwave")]);
    let app = showing(&ctx, &dir.path().join("identify-swd.tickwave"));
    let rows = [
        "Move SWCLK",
        "Move SWDIO",
        "Height of SWDIO",
        "SWCLK",
        "SWDIO",
        "+ Row",
    ];
    goes_round(&ctx, app, &rows);
}

#[test]
fn tab_comes_to_no_field_of_a_capture_that_the_shelf_covers() {
    let ctx = desktop_context();
    let mut app = app(None);
    dropping(&mut app, &ctx, &[data().join("saleae/swd50-cut")]);
    settled(&mut app, &ctx, "the capture");
    let rows = [
        "Move digital_4_0,",
        "Take analog_0",
        "Name for analog_0",
        "Take analog_1",
        "Unit for analog_1",
        "Take digital_4_0",
        "Name for digital_4_0",
    ];
    goes_round(&ctx, app, &rows);
}

#[test]
fn tab_comes_to_no_decoder_that_the_shelf_covers() {
    let ctx = desktop_context();
    let mut app = super::shaping::decoding_swd(&ctx);
    super::shaping::decoded(&mut app, &ctx, "swd/transfer/377095057").unwrap();
    let rows = ["SWD", "Name for digital_3_0", "Name for digital_3_2"];
    goes_round(&ctx, app, &rows);
}
