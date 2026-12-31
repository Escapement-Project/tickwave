//! What to press in Logic 2 for it to write a capture out, drawn: the Open page's three.

use std::sync::Arc;

use eframe::egui::text::LayoutJob;
use eframe::egui::{
    Align, FontId, Galley, Label, Layout, Painter, Pos2, Rect, Shape, Stroke, TextFormat, Ui,
    UiBuilder, pos2, vec2,
};
use escapement_tickwave_desktop::Role;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_words::{Marked, of, tr_mark};

const OPTIONS: Marked = tr_mark!("Options, at the lower right");
const BINARY: Marked = tr_mark!("Binary, not CSV");
/// Between two of them, and between a drawing and its words.
const BESIDE: f32 = 12.0;
const UNDER: f32 = 6.0;
/// How large they are drawn, the most that one takes across, and how heavy their lines are.
const DRAWN: [f32; 2] = [120.0, 64.0];
const MOST: f32 = 140.0;
const LINE: f32 = 1.5;

/// The words of each, and how tall they all are.
pub struct Steps {
    words: [Arc<Galley>; 3],
    wide: f32,
    pub tall: f32,
}

impl Steps {
    /// To stand side by side in `wide`.
    pub fn new(ui: &Ui, p: &Palette, wide: f32) -> Self {
        let wide = ((wide - 2.0 * BESIDE) / 3.0).floor();
        let mut nth = 0;
        // The middle one is Logic 2's own words, as it shows them.
        let words = [of(OPTIONS), "Export Raw Data", of(BINARY)].map(|words| {
            nth += 1;
            let mut job = LayoutJob::default();
            for (words, role, ink) in [
                (format!("{nth}\u{2002}"), Role::Instruction, p.ink),
                (words.into(), Role::Body, p.ink_2),
            ] {
                let font = FontId::new(14.0, role.font().family);
                job.append(&words, 0.0, TextFormat::simple(font, ink));
            }
            job.halign = Align::Center;
            job.wrap.max_width = wide;
            ui.fonts_mut(|f| f.layout_job(job))
        });
        let tallest = words.iter().map(|words| words.size().y).fold(0.0, f32::max);
        let tall = scale(wide) * DRAWN[1] + UNDER + tallest;
        Self { words, wide, tall }
    }

    pub fn show(self, ui: &mut Ui, p: &Palette) {
        let all = vec2(3.0 * self.wide + 2.0 * BESIDE, self.tall);
        let (_, all) = ui.allocate_space(all);
        for (k, words) in self.words.into_iter().enumerate() {
            let left = all.left() + k as f32 * (self.wide + BESIDE);
            let at = Rect::from_min_size(pos2(left, all.top()), vec2(self.wide, self.tall));
            let build = UiBuilder::new()
                .id_salt(k)
                .max_rect(at)
                .layout(Layout::top_down(Align::Center));
            let ui = &mut ui.new_child(build);
            ui.spacing_mut().item_spacing.y = UNDER;
            let (_, at) = ui.allocate_space(scale(self.wide) * vec2(DRAWN[0], DRAWN[1]));
            drawn(ui.painter(), p, k, at);
            ui.add(Label::new(words));
        }
    }
}

/// How large one is drawn in `wide`.
fn scale(wide: f32) -> f32 {
    wide.min(MOST) / DRAWN[0]
}

/// The `k`th at `place`.
fn drawn(painter: &Painter, p: &Palette, k: usize, place: Rect) {
    let scale = place.width() / DRAWN[0];
    let at = |x: f32, y: f32| place.min + scale * vec2(x, y);
    let area = |x, y, wide, tall| Rect::from_min_size(at(x, y), scale * vec2(wide, tall));
    let (ink, faint) = (Stroke::new(LINE, p.ink), Stroke::new(LINE, p.rule));
    let line = |from: Pos2, long: f32, stroke| {
        painter.line_segment([from, from + vec2(scale * long, 0.0)], stroke);
    };
    let framed = |corner: Rect| {
        painter.add(Shape::closed_line(
            vec![
                corner.left_top(),
                corner.right_top(),
                corner.right_bottom(),
                corner.left_bottom(),
            ],
            ink,
        ));
    };
    match k {
        0 => {
            line(at(3.0, 12.0), 114.0, faint);
            for y in [24.0, 34.0, 44.0] {
                line(at(12.0, y), 70.0, faint);
            }
            framed(area(3.0, 3.0, 114.0, 58.0));
            painter.rect_filled(area(88.0, 47.0, 25.0, 10.0), 3.0 * scale, p.ink);
        }
        1 => {
            for (y, long) in [(14.0, 40.0), (24.0, 46.0), (50.0, 32.0)] {
                line(at(34.0, y), long, faint);
            }
            framed(area(26.0, 4.0, 68.0, 56.0));
            painter.rect_filled(area(29.0, 31.0, 62.0, 12.0), 2.0 * scale, p.ink);
        }
        _ => {
            for y in [20.0, 44.0] {
                painter.circle_stroke(at(26.0, y), 6.5 * scale, ink);
            }
            painter.circle_filled(at(26.0, 20.0), 3.0 * scale, p.ink);
            line(at(40.0, 20.0), 36.0, ink);
            line(at(40.0, 44.0), 24.0, faint);
        }
    }
}
