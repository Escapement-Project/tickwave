//! The day and night switch of the project's pages, for a window's bar.

use std::f32::consts::PI;

use egui::emath::Rot2;
use egui::{
    Color32, Painter, Rect, Response, Role, Sense, Stroke, StrokeKind, Theme, Ui, Vec2, WidgetInfo,
    pos2, vec2,
};

use crate::style::ring;
use crate::tokens::Face;
use crate::turn::Turn;
use crate::{FaceChoice, KeptFace, desktop_face, face, motion};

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
const TALL: f32 = 28.0;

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

impl KeptFace {
    /// The day and night switch of the project's pages, on a bar of the colour `ground`. Pressed,
    /// it turns the window to the other face. Where the desktop wears that one, the window follows
    /// the desktop from then on, and a small screen beside the switch shows that it does. The
    /// other is the user's own choice. Its tooltip says which.
    pub fn switch(&mut self, ui: &mut Ui, ground: Color32) -> Response {
        let size = vec2(SCREEN + GAP + TRACK.x, TALL);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let ctx = ui.ctx();
        let desktop = desktop_face(ctx).or_else(|| ctx.system_theme());
        let now = ctx.input(|i| i.time);
        let turned = (ctx.with_plugin(|turn: &mut Turn| turn.turned(now))).flatten();
        if response.clicked() && turned.is_none() {
            self.choose(other(ctx.theme(), desktop));
            ctx.request_repaint();
        }
        let choice = self.choice();
        let night = match choice {
            FaceChoice::Day => false,
            FaceChoice::Night => true,
            FaceChoice::Desktop => desktop.unwrap_or(ctx.theme()) == Theme::Dark,
        };
        let follows = choice == FaceChoice::Desktop && desktop.is_some();
        let screen = match motion(ctx) {
            true => ctx.animate_bool_with_time(response.id, follows, 0.2),
            false => f32::from(u8::from(follows)),
        };
        let face = face(ctx);
        let inside = match response.hovered() {
            true => face.washed(ground),
            false => ground,
        };
        let at = turned.unwrap_or(f32::from(u8::from(ctx.theme() == Theme::Dark)));
        draw(ui.painter(), rect, (face, inside), (at, screen));
        let shown = Shown {
            rect,
            ground,
            screen,
            ringed: response.has_focus() && crate::style::rings(ctx),
        };
        ctx.with_plugin(|turn: &mut Turn| turn.switch = Some(shown));
        response.widget_info(|| WidgetInfo::selected(Role::Switch, true, night, "Night"));
        response.on_hover_text(says(night, choice, desktop))
    }
}

/// What a press chooses in a window that wears `now`: the other face, as the desktop's where that
/// is what it wears.
fn other(now: Theme, desktop: Option<Theme>) -> FaceChoice {
    match now {
        Theme::Light if desktop == Some(Theme::Dark) => FaceChoice::Desktop,
        Theme::Dark if desktop == Some(Theme::Light) => FaceChoice::Desktop,
        Theme::Light => FaceChoice::Night,
        Theme::Dark => FaceChoice::Day,
    }
}

fn says(night: bool, choice: FaceChoice, desktop: Option<Theme>) -> String {
    let now = if night { "Night" } else { "Day" };
    match (choice, desktop) {
        (FaceChoice::Desktop, Some(_)) => format!("{now}, as the desktop has it"),
        (FaceChoice::Desktop, None) => now.to_owned(),
        (_, Some(theme)) if (theme == Theme::Dark) != night => {
            let has = if night { "day" } else { "night" };
            format!("{now}, your own choice. Press for {has}, as the desktop has it")
        }
        _ => format!("{now}, your own choice"),
    }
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
