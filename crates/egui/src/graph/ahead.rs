//! The room ahead of a recording still being written, at the end of its strip: a dot that breathes
//! while it grows and Follow, or how long nothing has come (`Overview::quiet`).

use std::f64::consts::TAU;
use std::sync::Arc;
use std::time::Duration;

use egui::{Color32, FontId, Galley, TextStyle};
use escapement_tickwave_words::{Marked, either_side, of, tr, tr_parts};

use super::overview::{Icon, Lies, paint_icon};
use super::*;

/// The room is this much of the strip's width, but at least and at most so wide.
const SHARE: f32 = 0.3;
const ROOM: (f32, f32) = (122.0, 172.0);
/// How far the dot is past the recording's end, and how wide; and from the strip's end what stands
/// there.
const PAST: f32 = 8.0;
const DOT: f32 = 9.0;
const APART: f32 = 6.0;
/// How long the dot takes from full to faint and back, in seconds, and how often it is drawn.
const BREATH: f64 = 1.4;
const DRAWN_EVERY: Duration = Duration::from_millis(66);

const FOLLOW: Marked = tr_mark!("Follow");
const STAYS: Marked = tr_mark!("Stay at the end as it grows (End)");
/// Follow's height, and the room left of its mark, between that and its word, and after it.
const TALL: f32 = 28.0;
const PAD: (f32, f32, f32) = (6.0, 5.0, 10.0);
const MARK: f32 = 16.0;
const ROUND: f32 = 6.0;

/// The size of the words for how long nothing has come, and the heights of their line and of the
/// one under it.
const WORDS: f32 = 13.0;
const LINES: (f32, f32) = (17.0, 18.0);

/// How long nothing has come, in whole ones of the unit that takes two figures at the most, and how
/// long until that is one more.
fn counted(quiet: Duration) -> (u64, &'static str, Duration) {
    let (unit, words) = match quiet.as_secs() {
        0..100 => (1, "s"),
        100..6000 => (60, "min"),
        _ => (3600, "h"),
    };
    let count = quiet.as_secs() / unit;
    let next = Duration::from_secs((count + 1) * unit);
    (count, words, next.saturating_sub(quiet))
}

/// How opaque the dot is at `time`.
fn breath(time: f64) -> f32 {
    (0.625 + 0.375 * (TAU * time / BREATH).cos()) as f32
}

impl Graph<'_> {
    /// The room at the strip's end.
    pub(super) fn end_room(&self, layout: &Layout) -> Option<Rect> {
        let strip = layout.overview?;
        let room = (strip.width() * SHARE).clamp(ROOM.0, ROOM.1);
        Some(strip.with_min_x(strip.right() - room.min(strip.width() / 2.0)))
    }

    pub(super) fn quiet(&self) -> Option<Duration> {
        self.overview.as_ref()?.quiet
    }

    /// Where Follow stands on the strip, one size whichever its state, or how long nothing has come.
    pub(super) fn ahead(&self, ui: &Ui, layout: &Layout) -> Option<Rect> {
        let room = self.end_room(layout)?;
        let to = room.right() - APART;
        if let Some(quiet) = self.quiet() {
            let now = NothingFor::of(ui, self.palette, counted(quiet)).wide();
            // Wide enough for any count, where there is room for that and the ring.
            let widest = NothingFor::of(ui, self.palette, (88, "min", quiet)).wide();
            let fits = widest + APART + 2.0 * PAST + DOT <= room.width();
            let wide = if fits { widest } else { now };
            let size = vec2(wide, LINES.0 + LINES.1);
            let middle = pos2(to - wide / 2.0, room.center().y);
            return Some(Rect::from_center_size(middle, size));
        }
        let word = follow_word(ui, Color32::PLACEHOLDER);
        let wide = PAD.0 + MARK + PAD.1 + word.size().x + PAD.2;
        let at = pos2(to - wide, room.center().y - TALL / 2.0);
        Some(Rect::from_min_size(at, vec2(wide, TALL)))
    }

    /// The line under how long nothing has come, for what the host does about that.
    pub(super) fn under_quiet(&self, ui: &Ui, layout: &Layout) -> Option<Rect> {
        self.quiet().filter(|_| self.grips)?;
        let at = self.ahead(ui, layout)?;
        Some(at.with_min_y(at.bottom() - LINES.1))
    }

    /// Says that nothing comes, once, however long that lasts; whether nothing does.
    pub(super) fn say_quiet(&self, ui: &Ui, id: egui::Id, rect: Rect) -> bool {
        if self.quiet().is_none() {
            return false;
        }
        let r = ui.interact(rect, id.with("quiet"), Sense::hover());
        r.widget_info(|| {
            WidgetInfo::labeled(
                egui::Role::Label,
                true,
                tr!("Nothing more is being written"),
            )
        });
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_live(egui::accesskit::Live::Polite);
        });
        true
    }

    /// What the toggle is called, and says under the pointer where it `follows` or not.
    pub(super) fn live_words(&self, follows: bool) -> (&'static str, Option<&'static str>) {
        match self.overview {
            Some(_) => (of(FOLLOW), Some(of(STAYS))),
            None => (of(LIVE), (!follows).then_some(tr!("End follows it again"))),
        }
    }

    /// The strip's end of a recording that goes as far as `lies` has it, with how long nothing has
    /// come at `rect`, or Follow, the widget `follow`; a persistence view has none. Nor has a
    /// picture any of it.
    pub(super) fn paint_ahead(
        &self,
        ui: &Ui,
        follow: Option<egui::Id>,
        rect: Rect,
        lies: Option<&Lies>,
    ) {
        if !self.grips {
            return;
        }
        let p = self.palette;
        let painter = ui.painter();
        let end = lies.map(|l| pos2(l.x(l.extent.end) + PAST + DOT / 2.0, rect.center().y));
        // Where a narrow strip has no room for it, what stands there says enough.
        let dot = end.filter(|at| at.x + DOT / 2.0 < rect.left());
        if let Some(quiet) = self.quiet() {
            let count = counted(quiet);
            ui.ctx().request_repaint_after(count.2);
            if let Some(at) = dot {
                painter.circle_stroke(at, DOT / 2.0 - 0.75, Stroke::new(1.5, p.ink_2));
            }
            NothingFor::of(ui, p, count).paint(painter, rect.min, p.ink);
            return;
        }
        if let Some(at) = dot {
            let mut ink = p.ink;
            if self.motion {
                ink = ink.gamma_multiply(breath(ui.input(|i| i.time)));
                ui.ctx().request_repaint_after(DRAWN_EVERY);
            }
            painter.circle_filled(at, DOT / 2.0, ink);
        }
        if let Some(id) = follow {
            self.paint_follow(ui, id, rect);
        }
    }

    fn paint_follow(&self, ui: &Ui, id: egui::Id, rect: Rect) {
        let (p, painter) = (self.palette, ui.painter());
        let follows = matches!(self.state.window, Window::Follow { .. });
        let (fill, edge, ink) = match follows {
            true => (p.ink, p.ink, p.surface),
            false => (p.raised, p.rule, p.ink),
        };
        painter.rect(
            rect,
            ROUND,
            fill,
            Stroke::new(1.0, edge),
            StrokeKind::Inside,
        );
        let r = ui.ctx().read_response(id);
        if !follows && r.as_ref().is_some_and(|r| r.hovered()) {
            painter.rect_filled(rect, ROUND, p.wash);
        }
        let middle = rect.center().y;
        let mark = pos2(rect.left() + PAD.0 + MARK / 2.0, middle);
        paint_icon(painter, mark, &icon_end(), ink);
        let word = follow_word(ui, ink);
        let at = pos2(mark.x + MARK / 2.0 + PAD.1, middle - word.size().y / 2.0);
        painter.galley(at, word, ink);
        if r.is_some_and(|r| r.has_focus()) {
            let ring = Stroke::new(2.0, p.ink);
            painter.rect_stroke(rect.expand(2.0), ROUND + 2.0, ring, StrokeKind::Outside);
        }
    }
}

fn follow_word(ui: &Ui, ink: Color32) -> Arc<Galley> {
    let font = TextStyle::Button.resolve(ui.style());
    ui.painter().layout_no_wrap(of(FOLLOW).into(), font, ink)
}

/// "nothing for 15 s", the figure in a font of its own.
struct NothingFor(Vec<Arc<Galley>>);

impl NothingFor {
    fn of(ui: &Ui, p: &Palette, (count, unit, _): (u64, &str, Duration)) -> Self {
        let words = FontId::new(WORDS, TextStyle::Body.resolve(ui.style()).family);
        let laid = |text: String, font: &FontId| {
            let painter = ui.painter();
            painter.layout_no_wrap(text, font.clone(), p.ink)
        };
        let parts = tr_parts!("nothing for {count} {unit}");
        let (before, after) = either_side(parts, "count", &[("unit", &unit)]);
        let three = [
            (before, &words),
            (count.to_string(), &p.figures),
            (after, &words),
        ];
        let some = three.into_iter().filter(|(text, _)| !text.is_empty());
        Self(some.map(|(text, font)| laid(text, font)).collect())
    }

    fn wide(&self) -> f32 {
        self.0.iter().map(|part| part.size().x).sum()
    }

    /// At `at`, its parts on one baseline.
    fn paint(self, painter: &egui::Painter, at: Pos2, ink: Color32) {
        let baseline = |part: &Galley| part.rows[0].glyphs[0].pos.y;
        let first = baseline(&self.0[0]);
        let mut x = at.x;
        for part in self.0 {
            let (y, wide) = (at.y + first - baseline(&part), part.size().x);
            painter.galley(pos2(x, y), part, ink);
            x += wide;
        }
    }
}

/// The end's: an arrow to it.
fn icon_end() -> Icon {
    let line = |points: &[(f32, f32)]| points.iter().map(|&(x, y)| pos2(x, y)).collect();
    vec![
        line(&[(12.5, 3.5), (12.5, 12.5)]),
        line(&[(3.0, 8.0), (10.0, 8.0)]),
        line(&[(7.0, 5.0), (10.0, 8.0), (7.0, 11.0)]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A count has two figures at the most, up to 100 hours, and stands until it is one more.
    #[test]
    fn a_wait_is_counted_in_seconds_then_minutes_then_hours() {
        let of = |millis| {
            let (count, unit, next) = counted(Duration::from_millis(millis));
            (count, unit, next.as_millis())
        };
        assert_eq!(of(15_300), (15, "s", 700));
        assert_eq!(of(99_999), (99, "s", 1));
        assert_eq!(of(100_000), (1, "min", 20_000));
        assert_eq!(of(5_999_000), (99, "min", 1_000));
        assert_eq!(of(6_000_000), (1, "h", 1_200_000));
    }

    #[test]
    fn the_dot_breathes_from_full_to_a_quarter() {
        for (time, opaque) in [(0.0, 1.0), (0.35, 0.625), (0.7, 0.25), (1.4, 1.0)] {
            assert!((breath(time) - opaque).abs() < 1e-6, "{time}");
        }
    }
}
