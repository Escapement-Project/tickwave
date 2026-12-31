//! What the reader's last press did, said over the foot for a while, with Undo where it took something
//! away.

use eframe::egui::{Align2, Area, Button, Context, Frame, Id, Margin, Order, Rect, RichText};
use eframe::egui::{Stroke, Ui, vec2};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use super::Capture;

/// Seconds that it stays: longer where it can be undone.
const UNDONE: f64 = 8.0;
const SAID: f64 = 5.0;
/// How far over the foot it stands.
const OVER_FOOT: f32 = 14.0;
const FULL: Marked = tr_mark!("A recording holds no more persistence views: take one away first");

/// Words over the foot, until input time `until`, where that is set.
pub(super) struct OverFoot {
    words: String,
    undoes: bool,
    until: Option<f64>,
}

impl OverFoot {
    /// Words alone.
    pub fn says(words: String) -> Self {
        Self {
            words,
            undoes: false,
            until: None,
        }
    }

    /// With Undo beside them.
    pub fn undoes(words: String) -> Self {
        Self {
            undoes: true,
            ..Self::says(words)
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
                let undo = Button::new(RichText::new(tr!("Undo")).color(page));
                let undo = undo.fill(ink).stroke(Stroke::new(1.0, page));
                self.undoes && ui.add(undo).clicked()
            };
            frame.show(ui, |ui| ui.horizontal(inside).inner).inner
        });
        shown.inner
    }
}

impl Capture {
    /// Says what the reader's last press did over the foot, whose top is at `foot`'s.
    pub(super) fn say(&mut self, ctx: &Context, palette: &Palette, foot: Rect) {
        let full = self.folding.lays.take_said().is_some();
        // Undo stays where it was for as long as it was to.
        let undoes = self.folding.said.as_ref().is_some_and(|said| said.undoes);
        if full && !undoes {
            self.folding.said = Some(OverFoot::says(of(FULL).to_owned()));
        }
        let Some(said) = &mut self.folding.said else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let stays = if said.undoes { UNDONE } else { SAID };
        let until = *said.until.get_or_insert(now + stays);
        if now >= until {
            self.folding.said = None;
            return;
        }
        ctx.request_repaint_after_secs((until - now) as f32);
        if said.draw(ctx, palette, foot) {
            self.undo(ctx, false);
        }
    }
}
