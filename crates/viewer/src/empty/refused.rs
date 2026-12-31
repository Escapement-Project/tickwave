//! What didn't open, in the place to drop another on: its name, why, and the ways on.

use eframe::egui::{Label, RichText, Ui};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_words::{Marked, tr_mark};

use super::steps::Steps;
use super::ways::{self, First};
use super::words::{WIDE, heads, quiet, set, title};
use crate::command::Command;
use crate::lines;
use crate::said::Way;

const STAYS: Marked = tr_mark!("This file stays as it is.");

pub struct Refused<'a> {
    /// What it is called, where what is wrong is about one.
    pub name: Option<&'a str>,
    pub why: &'a str,
    /// Draws how to have Logic 2 write its capture out.
    pub logic2: bool,
    pub way: Option<Way>,
}

/// Lays it out in the middle of `tall`, or as tall as it takes. It takes a press where the window is
/// `idle`.
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    of: &Refused<'_>,
    (tall, idle): (f32, bool),
    pressed: &mut Vec<Command>,
) {
    let wide = ui.available_width();
    let name = of.name.map(|name| title(ui, p, name, wide));
    let why = RichText::new(escapement_tickwave_words::of(of.why))
        .size(17.0)
        .color(p.ink);
    let why = set(ui, why, wide.min(WIDE));
    let steps = of.logic2.then(|| Steps::new(ui, p, wide));
    let first = match (&steps, of.way) {
        (Some(_), _) => Some(First::Folder),
        (None, way) => way.map(First::Way),
    };
    let stays = matches!(of.way, Some(Way::Repair(_)))
        .then(|| quiet(ui, p, escapement_tickwave_words::of(STAYS), wide));
    let tallest = [
        name.as_ref().map(|name| name.size().y),
        Some(why.size().y),
        steps.as_ref().map(|steps| steps.tall),
        Some(ways::height(ui, first)),
        stays.as_ref().map(|stays| stays.size().y),
    ];
    let apart = ui.spacing().item_spacing.y;
    let takes: f32 = tallest.iter().flatten().map(|tall| tall + apart).sum();
    ui.add_space(((tall + apart - takes) / 2.0).max(0.0));
    if let Some(name) = name {
        heads(ui, name);
    }
    let why = ui.add(Label::new(why));
    lines::live(ui, why.id);
    if let Some(steps) = steps {
        steps.show(ui, p);
    }
    ways::show(ui, p, (first, idle), pressed);
    if let Some(stays) = stays {
        ui.add(Label::new(stays));
    }
}
