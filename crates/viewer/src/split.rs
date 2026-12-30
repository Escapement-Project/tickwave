//! A button filled with ink, or with an edge alone, with others like it behind its ▾.

use eframe::egui::{
    Color32, CornerRadius, FontId, Id, Rect, Response, RichText, Role, Sense, StrokeKind, Ui,
    WidgetInfo, WidgetText, pos2, vec2,
};
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::icons::{self, Mark};

use crate::{lines, look};

const ROUND: u8 = 6;

/// How large one is.
pub struct Size {
    pub tall: f32,
    /// Its words, and the room at their sides.
    pub words: f32,
    pub pad: f32,
    /// How wide its ▾ is, and what is drawn there.
    pub more: f32,
    pub arrow: f32,
    /// It has an edge and no fill: another is filled beside it.
    pub edged: bool,
}

impl Size {
    fn font(&self) -> FontId {
        FontId::new(self.words, desktop::Role::Body.font().family)
    }

    /// How wide the button of `words` is without its ▾.
    pub fn wide(&self, ui: &Ui, words: &str) -> f32 {
        (lines::text_width(ui, words, &self.font()) + 2.0 * self.pad).round()
    }

    /// The button of `words` in the middle of `at`, with its ▾ to come after it where it is `joined`.
    pub fn button(
        &self,
        ui: &Ui,
        p: &Palette,
        (id, at): (Id, Rect),
        words: &str,
        joined: bool,
    ) -> Response {
        let after = if joined { 0 } else { ROUND };
        let round = CornerRadius {
            ne: after,
            se: after,
            ..CornerRadius::same(ROUND)
        };
        let r = self.part(ui, p, (id, at, round), words);
        let ink = self.ink(ui, p);
        let font = self.font();
        let words = WidgetText::from(RichText::new(words).font(font.clone()).color(ink));
        let words = words.into_galley(ui, None, f32::INFINITY, font);
        let corner = at.center() - words.size() / 2.0;
        ui.painter().galley(corner, words, ink);
        r
    }

    /// Its ▾ at `at`, called `name`.
    pub fn arrow(&self, ui: &Ui, p: &Palette, (id, at): (Id, Rect), name: &str) -> Response {
        let round = CornerRadius {
            ne: ROUND,
            se: ROUND,
            ..CornerRadius::ZERO
        };
        // The edge between the two is one of theirs, not two.
        let around = if self.edged {
            at.with_min_x(at.left() - 1.0)
        } else {
            at
        };
        let r = self.part(ui, p, (id, around, round), name);
        let ink = self.ink(ui, p);
        if !self.edged {
            let edge = at.left() + 0.5;
            ui.painter().vline(edge, at.y_range(), (1.0, ink));
        }
        let middle = pos2(at.center().x + 0.5, at.center().y);
        icons::sized(ui.painter(), (Mark::Down, self.arrow), middle, ink);
        r
    }

    fn part(
        &self,
        ui: &Ui,
        p: &Palette,
        (id, at, round): (Id, Rect, CornerRadius),
        name: &str,
    ) -> Response {
        let at = Rect::from_center_size(at.center(), vec2(at.width(), self.tall));
        let r = lines::in_sight(ui.interact(at, id, Sense::click()));
        r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
        let lit = ui.is_enabled() && (r.hovered() || r.is_pointer_button_down_on());
        if self.edged {
            let fill = if lit { p.wash } else { Color32::TRANSPARENT };
            (ui.painter()).rect(at, round, fill, (1.0, p.rule), StrokeKind::Inside);
            return r;
        }
        let fill = if lit { p.ink_2 } else { p.ink };
        ui.painter().rect_filled(at, round, fill);
        r
    }

    /// The ink of what is on it.
    fn ink(&self, ui: &Ui, p: &Palette) -> Color32 {
        match self.edged {
            true => p.ink,
            false => look::face(ui.style()).page,
        }
    }
}
