//! The day and night switch of the project's pages, drawn.

use std::f32::consts::PI;

use egui::emath::Rot2;
use egui::{Color32, Painter, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};

use crate::style::ring;
use crate::tokens::Face;

/// The track, its edge and the thumb in it, as the pages have them (site/base.css, `.switch`): a
/// browser draws the edge's 1.5 px as 1.
const TRACK: Vec2 = vec2(46.0, 26.0);
const EDGE: f32 = 1.0;
const THUMB: f32 = 19.0;
/// The thumb is a window onto a disc with the sun on one half and the moon on the other: how far
/// under the thumb's centre the disc turns, and the size of a drawing on it, 16 across.
const UNDER: f32 = 11.0;
const SCALE: f32 = 0.75;
const RAYS: [[f32; 4]; 8] = [
    [8.0, 1.2, 8.0, 2.8],
    [8.0, 13.2, 8.0, 14.8],
    [1.2, 8.0, 2.8, 8.0],
    [13.2, 8.0, 14.8, 8.0],
    [3.2, 3.2, 4.3, 4.3],
    [11.7, 11.7, 12.8, 12.8],
    [3.2, 12.8, 4.3, 11.7],
    [11.7, 4.3, 12.8, 3.2],
];
/// The small screen, and the room between it and the track.
const SCREEN: f32 = 16.0;
const GAP: f32 = 9.0;

pub(crate) const SIZE: Vec2 = vec2(SCREEN + GAP + TRACK.x, 28.0);

/// The switch as this frame has it, for the turn to draw again over its cover.
pub(crate) struct Shown {
    pub rect: Rect,
    /// What it stands on.
    pub ground: Color32,
    /// How much of the small screen shows, from 0 to 1.
    pub screen: f32,
    /// It has the focus ring.
    pub ringed: bool,
}

/// Draws the switch in `rect` and in `face`, its track filled with `inside`: the thumb `at` of the
/// way from day to night, and `screen` of the small screen.
pub(crate) fn draw(
    painter: &Painter,
    rect: Rect,
    (face, inside): (&Face, Color32),
    (at, screen): (f32, f32),
) {
    let middle = rect.center().y;
    let corner = pos2(rect.left(), middle - SCREEN / 2.0);
    let on = |x: f32, y: f32| corner + vec2(x, y);
    let line = Stroke::new(1.5, face.ink_2.gamma_multiply(screen));
    let glass = Rect::from_min_max(on(1.8, 2.8), on(14.2, 10.8));
    painter.rect_stroke(glass, 0.0, line, StrokeKind::Middle);
    painter.line_segment([on(8.0, 10.8), on(8.0, 13.4)], line);
    painter.line_segment([on(5.4, 13.4), on(10.6, 13.4)], line);

    let track = Rect::from_min_size(pos2(rect.right() - TRACK.x, middle - TRACK.y / 2.0), TRACK);
    let round = TRACK.y / 2.0;
    painter.rect_filled(track, round, inside);
    let thumb = pos2(track.left() + round + (TRACK.x - TRACK.y) * at, middle);
    painter.circle_filled(thumb, THUMB / 2.0, face.ink);
    let window = Rect::from_center_size(thumb, Vec2::splat(THUMB));
    let window = painter.with_clip_rect(window.intersect(painter.clip_rect()));
    let place = |x: f32, y: f32, half: f32| {
        let from = vec2(x - 8.0, y - 8.0) * SCALE - vec2(0.0, UNDER);
        thumb + vec2(0.0, UNDER) + Rot2::from_angle((at + half) * PI) * from
    };
    window.circle_filled(place(8.0, 8.0, 0.0), 3.2 * SCALE, face.page);
    for [x0, y0, x1, y1] in RAYS {
        let ray = [place(x0, y0, 0.0), place(x1, y1, 0.0)];
        window.line_segment(ray, Stroke::new(1.5 * SCALE, face.page));
        for end in ray {
            window.circle_filled(end, 0.75 * SCALE, face.page);
        }
    }
    // The moon is a disc with a bite out of it.
    window.circle_filled(place(9.69, 8.0, 1.0), 6.3 * SCALE, face.page);
    window.circle_filled(place(12.5, 7.1, 1.0), 5.57 * SCALE, face.ink);
    if at > 0.0 && at < 1.0 {
        // On their way both lie partly beside the thumb, which nothing here can clip to.
        let beside = Stroke::new(round - THUMB / 2.0, inside);
        window.circle_stroke(thumb, (round + THUMB / 2.0) / 2.0, beside);
    }
    let edge = Stroke::new(EDGE, face.rule);
    painter.rect_stroke(track, round, edge, StrokeKind::Inside);
}

/// Draws the switch again over the turn's cover, in `face`, on what shows through it.
pub(crate) fn again(painter: &Painter, shown: &Shown, face: &Face, cover: Color32, at: f32) {
    let ground = shown.ground.blend(cover);
    draw(painter, shown.rect, (face, ground), (at, shown.screen));
    if shown.ringed {
        ring(painter, shown.rect, face);
    }
}
