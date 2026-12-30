//! What the reader's last press did, said over the foot for a while, with Undo where there is a way
//! back.

use eframe::egui::{Align2, Area, Button, Context, Frame, Id, Margin, Order, Rect, RichText};
use eframe::egui::{Stroke, Ui, vec2};
use escapement_tickwave_egui::{LaySaid, Palette};

use super::Capture;
use crate::annotation_edit::Sharing;

/// Seconds that it stays: longer where it can be undone.
const UNDONE: f64 = 8.0;
const SAID: f64 = 5.0;
/// How far over the foot it stands.
const OVER_FOOT: f32 = 14.0;
const FULL: &str = "A recording holds no more persistence views: take one away first";

/// Words over the foot, until input time `until`, where that is set.
pub(super) struct OverFoot {
    words: String,
    undoes: Option<Undoes>,
    until: Option<f64>,
}

/// What Undo takes back.
#[derive(Clone, Copy, PartialEq)]
enum Undoes {
    /// The persistence view taken away.
    View,
    /// The change of which channels share a row.
    Rows,
}

impl OverFoot {
    fn new(words: String, undoes: Option<Undoes>) -> Self {
        Self {
            words,
            undoes,
            until: None,
        }
    }

    /// Draws the words in the middle over `foot`, with Undo where that is to be had. Whether it was
    /// pressed.
    fn draw(&self, ctx: &Context, palette: &Palette, foot: Rect) -> bool {
        let up = ctx.content_rect().bottom() - foot.top() + OVER_FOOT;
        let area = Area::new(Id::unique("said over the foot"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -up));
        let frame = Frame::new()
            .fill(palette.ink)
            .corner_radius(7)
            .inner_margin(Margin::symmetric(14, 9));
        let shown = area.show(ctx, |ui| {
            let (page, ink) = (ui.visuals().panel_fill, palette.ink);
            let inside = |ui: &mut Ui| {
                ui.colored_label(page, &self.words);
                let undo = Button::new(RichText::new("Undo").color(page));
                let undo = undo.fill(ink).stroke(Stroke::new(1.0, page));
                self.undoes.is_some() && ui.add(undo).clicked()
            };
            frame.show(ui, |ui| ui.horizontal(inside).inner).inner
        });
        shown.inner
    }
}

impl Capture {
    /// Says what the reader's last press did to the persistence views, or to which channels share a
    /// row, over the foot, whose top is at `foot`'s.
    pub(super) fn say(&mut self, ctx: &Context, palette: &Palette, foot: Rect) {
        let view = self.folding.lays.take_said().map(|said| match said {
            LaySaid::TakenAway(name) => {
                OverFoot::new(format!("{name}: taken away"), Some(Undoes::View))
            }
            _ => OverFoot::new(FULL.to_owned(), None),
        });
        let document = self.annotating.editing.document_mut();
        let rows = document.and_then(|document| document.take_shared());
        let rows = rows.map(|words| OverFoot::new(words, Some(Undoes::Rows)));
        if let Some(new) = view.or(rows) {
            self.folding.said = Some(new);
        }
        // Another view in its place: there is no going back to before.
        let undoes = self.folding.said.as_ref().and_then(|said| said.undoes);
        if undoes == Some(Undoes::View) && self.folding.shown().is_some() {
            self.folding.said = None;
        }
        let Some(said) = &mut self.folding.said else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let stays = if undoes.is_some() { UNDONE } else { SAID };
        let until = *said.until.get_or_insert(now + stays);
        if now >= until {
            self.folding.said = None;
            return;
        }
        ctx.request_repaint_after_secs((until - now) as f32);
        if said.draw(ctx, palette, foot) {
            self.folding.said = None;
            match undoes {
                Some(Undoes::Rows) => self.change_rows(ctx, Sharing::Undo),
                _ => self.folding.lays.undo(),
            }
            ctx.request_repaint();
        }
    }
}
