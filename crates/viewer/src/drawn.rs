//! Small drawings in a sheet, of lines given in the units they were drawn in.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, vec2};

/// Where one lies.
pub struct Drawing<'a> {
    pub painter: &'a Painter,
    from: Pos2,
    pub scale: f32,
}

impl<'a> Drawing<'a> {
    /// One drawn as `size`, as large as it goes in `room` and in its middle.
    pub fn in_room(painter: &'a Painter, room: Rect, size: Vec2) -> Self {
        let scale = (room.width() / size.x).min(room.height() / size.y);
        Self {
            painter,
            from: room.center() - scale * size / 2.0,
            scale,
        }
    }

    pub fn at(&self, [x, y]: [f32; 2]) -> Pos2 {
        self.from + self.scale * vec2(x, y)
    }

    pub fn line(&self, points: &[[f32; 2]], wide: f32, ink: Color32) {
        let on = points.iter().map(|&at| self.at(at)).collect();
        let stroke = Stroke::new(self.scale * wide, ink);
        self.painter.add(Shape::line(on, stroke));
    }
}
