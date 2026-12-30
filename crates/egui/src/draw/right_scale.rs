//! The scale at the right of a row whose traces have one each: that of another trace than the first,
//! whose scale stands beside the row.

use super::*;

/// How far its figures end from the plot's right, and how far the surface goes round one, over the
/// traces.
const OFF: f32 = 2.0;
const ROUND: f32 = 3.0;

/// Paints overlaid row `o`'s, where it has one: its figures at their values, the first after a stretch
/// of the trace's line.
pub(super) fn paint(f: &Frame, painter: &egui::Painter, o: &Overlaid) {
    let Some((trace, place)) = o.right.map(|k| o.traces[k]) else {
        return;
    };
    let (p, row) = (f.palette, &f.traces[trace]);
    let font = scale_font(f);
    let height = painter.fonts_mut(|fonts| fonts.row_height(&font));
    let words = words_of(f, row);
    let right = f.layout.plot.right() - OFF;
    for (k, figure) in figures(f.layout, row, height).enumerate() {
        let Some(words) = words.as_ref().map(|words| figure.of(words)) else {
            continue;
        };
        let galley = painter.layout_no_wrap(words.clone(), font.clone(), p.ink_2);
        let at = Align2::RIGHT_TOP.anchor_size(pos2(right, figure.top), galley.size());
        let look = (k == 0).then(|| overlay_swatch(f, o, place));
        let from = look.as_ref().map_or(0.0, |(_, length)| length + KEY_GAP);
        let ground = at
            .with_min_x(at.left() - from)
            .expand2(egui::vec2(ROUND, 0.0));
        painter.rect_filled(ground, 0.0, p.surface);
        if let Some((pen, length)) = look {
            swatch(
                painter,
                at.left_center() - egui::vec2(from, 0.0),
                length,
                &pen,
            );
        }
        painter.galley(at.min, galley, p.ink_2);
    }
}
