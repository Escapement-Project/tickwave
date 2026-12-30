//! One small trace: what was read for it, and its shapes, kept while nothing they are drawn by changes.

use egui::{Pos2, Rect, Shape, Ui, Vec2};
use escapement_tickwave_view::Answer;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::scale::Rounded;

use crate::draw::{Pen, small_trace};
use crate::palette::Palette;
use crate::viewer::Small;

/// A trace that was read, and its shapes from `at`, the corner of its rect, once it was drawn.
pub(crate) struct Read {
    pub small: Small,
    pub drawn: Option<(Pos2, Vec<Shape>)>,
}

/// How a trace is drawn, of whatever it is.
#[derive(Clone, PartialEq)]
pub(crate) struct Look {
    size: Vec2,
    per_point: f32,
    scale: Option<Rounded>,
    palette: Palette,
}

impl Look {
    /// Has `look` be of a trace as large as `rect`. Whether it was another.
    pub fn takes(
        look: &mut Option<Self>,
        ui: &Ui,
        rect: Rect,
        (scale, p): (Option<Rounded>, &Palette),
    ) -> bool {
        let per_point = ui.ctx().pixels_per_point();
        let same = |l: &Self| {
            // Rows lie at places that round apart.
            (l.size - rect.size()).abs().max_elem() < 1e-2
                && (l.per_point, l.scale) == (per_point, scale)
                && l.palette == *p
        };
        if look.as_ref().is_some_and(same) {
            return false;
        }
        *look = Some(Self {
            size: rect.size(),
            per_point,
            scale,
            palette: p.clone(),
        });
        true
    }
}

impl From<Small> for Read {
    fn from(small: Small) -> Self {
        Self { small, drawn: None }
    }
}

impl Read {
    pub fn of(answer: Option<Answer>) -> Self {
        Self::from(Small {
            answer,
            value: None,
        })
    }

    /// Its shapes in `rect`: those of the last frame, moved, where it moved by whole pixels.
    pub fn shapes(&mut self, ui: &Ui, rect: Rect, look: &Look, timebase: Ratio) -> Vec<Shape> {
        let Some(answer) = &self.small.answer else {
            return Vec::new();
        };
        let by = |from: Pos2| rect.min - from;
        let whole = |v: f32| (v * look.per_point - (v * look.per_point).round()).abs() < 1e-3;
        let stands = |from| whole(by(from).x) && whole(by(from).y);
        match &mut self.drawn {
            Some((from, shapes)) if stands(*from) => {
                if *from != rect.min {
                    (shapes.iter_mut()).for_each(|s| s.translate(by(*from)));
                    *from = rect.min;
                }
                shapes.clone()
            }
            drawn => {
                let of = (look.scale.map(|s| (s.lo, s.hi)), timebase);
                let p = &look.palette;
                let pen = Pen::plain(p.ink, p.line_weight);
                let shapes = small_trace(ui, rect, (answer, 0), of, (&pen, p));
                drawn.insert((rect.min, shapes)).1.clone()
            }
        }
    }
}
