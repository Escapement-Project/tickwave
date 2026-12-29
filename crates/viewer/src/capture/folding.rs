//! The persistence views over a capture: those its sidecar declares and those the reader sets up, the
//! one shown in the graph's place, and what is said of the one taken away last.

use std::sync::Arc;

use eframe::egui::{self, Align2, Button, Id, Margin, Rect, vec2};
use escapement_tickwave_egui::view::format::annotations::{self, Persistence};
use escapement_tickwave_egui::{Folded, LaySaid, Lays, Palette};

use super::{Capture, bundled};
use crate::annotation_bundle;
use crate::left::Changed;
use crate::navigation::Navigation;

/// Seconds that what is said stays: longer where it can be undone.
const UNDONE: f64 = 8.0;
const SAID: f64 = 5.0;
/// How far over the foot it stands.
const OVER_FOOT: f32 = 14.0;
const FULL: &str = "A recording holds no more persistence views: take one away first";

#[derive(Default)]
pub(super) struct Folding {
    /// Boxed, as a capture is moved about by value.
    pub(super) lays: Box<Lays>,
    /// Why the persistence view asked for doesn't show: the sidecar has no such table.
    pub(super) problem: Option<String>,
    /// What the persistence view drew last.
    pub(super) folded: Option<Folded>,
    /// The notes `lays` was given, by their generation.
    noted: u64,
    said: Option<Said>,
}

/// Words over the foot, until input time `until`, where that is set.
struct Said {
    words: String,
    undoes: bool,
    until: Option<f64>,
}

impl Folding {
    /// The persistence view shown in the graph's place, by its id.
    pub(super) fn shown(&self) -> Option<&str> {
        self.lays.shown()
    }

    /// Takes in the views the sidecar declares now. Where the one shown is gone, the rows show again
    /// and the toolbar's line says why.
    pub(super) fn read(&mut self, filed: Vec<Persistence>) {
        let was = self.shown().map(str::to_owned);
        self.lays.read(filed);
        if self.shown().is_none() {
            self.show_table(was);
        }
    }

    /// Goes on from the views `was` has, over the sidecar's own.
    pub(super) fn carry(&mut self, was: &Self) {
        self.lays.carry(&was.lays);
        self.show_table(was.shown().map(str::to_owned));
    }

    /// Goes on with the views as they were `left`, or else as the sidecar has them.
    pub(super) fn stand(&mut self, left: Option<&Changed<Vec<Persistence>>>) {
        let filed = || self.lays.filed().to_vec();
        let (then, mine) = match left {
            Some(Changed { saved, mine }) => (saved.clone(), mine.clone()),
            None => (filed(), filed()),
        };
        self.lays.resume(then, mine);
    }

    /// Takes in the views that the recording followed has now that it's finished, in `opened`.
    pub(super) fn finish(&mut self, opened: Self) {
        self.read(opened.lays.written());
        self.problem = self.problem.take().or(opened.problem);
    }

    /// Shows the persistence view `id` in the graph's place, or the rows with None; one there isn't
    /// shows the rows, and the toolbar's line says so.
    pub(super) fn show_table(&mut self, id: Option<String>) {
        let there = self.lays.show(id.as_deref());
        self.problem = id
            .filter(|_| !there)
            .map(|id| format!("Persistence: the sidecar has no [[persistence]] table {id:?}"));
    }

    /// Takes in the notes there are, where they are others than it has.
    pub(super) fn take_notes(&mut self, navigation: &Navigation) {
        let generation = navigation.generation();
        if std::mem::replace(&mut self.noted, generation) != generation {
            self.lays.noted(navigation.kinds());
        }
    }

    /// Says what the reader's last press did to the views, over the foot, whose top is at `foot`'s;
    /// one taken away comes back by Undo there.
    pub(super) fn say(&mut self, ctx: &egui::Context, palette: &Palette, foot: Rect) {
        let new = self.lays.take_said().map(|said| match said {
            LaySaid::TakenAway(name) => (format!("{name}: taken away"), true),
            _ => (FULL.to_owned(), false),
        });
        if let Some((words, undoes)) = new {
            let until = None;
            self.said = Some(Said {
                words,
                undoes,
                until,
            });
        }
        // Another view in its place: there is no going back to before.
        if (self.said.as_ref()).is_some_and(|s| s.undoes && self.shown().is_some()) {
            self.said = None;
        }
        let Some(said) = &mut self.said else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let stays = if said.undoes { UNDONE } else { SAID };
        let until = *said.until.get_or_insert(now + stays);
        if now >= until {
            self.said = None;
            return;
        }
        ctx.request_repaint_after_secs((until - now) as f32);
        if over_foot(ctx, palette, foot, (&said.words, said.undoes)) {
            self.said = None;
            self.lays.undo();
            ctx.request_repaint();
        }
    }
}

/// Draws `words` in the middle over `foot`, with Undo where that is to be had. Whether it was
/// pressed.
fn over_foot(
    ctx: &egui::Context,
    palette: &Palette,
    foot: Rect,
    (words, undoes): (&str, bool),
) -> bool {
    let up = ctx.content_rect().bottom() - foot.top() + OVER_FOOT;
    let area = egui::Area::new(Id::unique("said of a persistence view"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -up));
    let frame = egui::Frame::new()
        .fill(palette.ink)
        .corner_radius(7)
        .inner_margin(Margin::symmetric(14, 9));
    let shown = area.show(ctx, |ui| {
        let (page, ink) = (ui.visuals().panel_fill, palette.ink);
        let inside = |ui: &mut egui::Ui| {
            ui.colored_label(page, words);
            let undo = Button::new(egui::RichText::new("Undo").color(page));
            let undo = undo.fill(ink).stroke(egui::Stroke::new(1.0, page));
            undoes && ui.add(undo).clicked()
        };
        frame.show(ui, |ui| ui.horizontal(inside).inner).inner
    });
    shown.inner
}

impl Capture {
    /// Takes in the persistence views that the sidecar the capture opened with declares.
    pub(super) fn read_views(&mut self) {
        let views = self.declared_views();
        self.folding.read(views);
    }

    fn declared_views(&self) -> Vec<Persistence> {
        let any = |r: &escapement_tickwave_egui::view::Recording| {
            r.persistences().is_ok_and(|tables| !tables.is_empty())
        };
        if !self.viewer.recording(any) {
            return Vec::new();
        }
        let sidecar = self.annotating.sidecar.clone();
        let sidecar = sidecar.or_else(|| self.viewer.recording(bundled).map(Arc::new));
        let read = self.source.bytes().ok();
        let footer = read.and_then(|bytes| annotation_bundle::footer(&*bytes).ok());
        let (Some(sidecar), Some(footer)) = (sidecar, footer) else {
            return Vec::new();
        };
        annotations::persistences(&sidecar.hand, &sidecar.included(), &footer.header).0
    }
}

#[cfg(test)]
impl Capture {
    pub fn lays(&mut self) -> &mut Lays {
        &mut self.folding.lays
    }

    /// What the persistence view that shows drew last.
    pub fn folded(&self) -> Option<&Folded> {
        self.folding.folded.as_ref()
    }
}
