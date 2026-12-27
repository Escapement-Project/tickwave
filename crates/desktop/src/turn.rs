//! The window turning from day to night or back as the project's pages do: it dips to the new
//! face's page colour, changes while that covers it, and comes back up.

use egui::plugin::Plugin;
use egui::{Context, CornerRadius, Event, RawInput, Theme, ThemePreference, Ui};

use crate::tokens::{DAY, Face, NIGHT};

/// How long the whole turn takes, in seconds, as the pages' `--face-turn`.
const TURN: f64 = 0.26;
/// How long the cover stays full once the face has changed: a fifth of the turn, as theirs does.
const HOLD: f64 = TURN * 0.2;
/// How long the cover takes to come, and to go.
const RISE: f64 = (TURN - HOLD) / 2.0;

/// The turn under way, if any. [`crate::install`] adds it, and [`crate::KeptFace::wear`] begins one.
#[derive(Default)]
pub(crate) struct Turn(Option<Turning>);

struct Turning {
    to: &'static Face,
    preference: ThemePreference,
    /// When the turn began, and then when the face changed, in egui's time.
    since: f64,
    changed: bool,
}

/// Turns the window to `preference`, which is `theme`. False where nothing draws the turn, as in a
/// host that called no `install`: the caller sets the theme.
pub(crate) fn turn(ctx: &Context, preference: ThemePreference, theme: Theme) -> bool {
    let turning = Turning {
        to: match theme {
            Theme::Light => &DAY,
            Theme::Dark => &NIGHT,
        },
        preference,
        since: ctx.input(|i| i.time),
        changed: false,
    };
    ctx.with_plugin(|turn: &mut Turn| turn.0 = Some(turning))
        .is_some()
}

pub(crate) fn turning(ctx: &Context) -> bool {
    ctx.with_plugin(|turn: &mut Turn| turn.0.is_some())
        .unwrap_or(false)
}

impl Turning {
    /// How much of the window the cover hides at `now`, from 0 to 1.
    fn cover(&self, now: f64) -> f32 {
        let past = now - self.since;
        match self.changed {
            false => egui::emath::easing::quadratic_in((past / RISE).clamp(0.0, 1.0) as f32),
            true => {
                let going = ((past - HOLD) / RISE).clamp(0.0, 1.0) as f32;
                1.0 - egui::emath::easing::quadratic_out(going)
            }
        }
    }
}

impl Plugin for Turn {
    fn debug_name(&self) -> &'static str {
        "escapement turn of the face"
    }

    /// The cover takes the pointer's presses: what they would land on can't be seen.
    fn input_hook(&mut self, _: &Context, input: &mut RawInput) {
        if self.0.is_some() {
            let press = |e: &Event| matches!(e, Event::PointerButton { pressed: true, .. });
            input.events.retain(|e| !press(e));
        }
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let Some(turning) = &mut self.0 else {
            return;
        };
        let ctx = ui.ctx();
        let now = ctx.input(|i| i.time);
        let cover = turning.cover(now);
        if turning.changed && cover <= 0.0 {
            self.0 = None;
            return;
        }
        let page = turning.to.page.gamma_multiply(cover);
        let all = ctx.viewport_rect();
        let painter = ctx.debug_painter().with_clip_rect(all);
        painter.rect_filled(all, CornerRadius::ZERO, page);
        // This frame shows nothing but the cover, so the next can be drawn whole in the new face.
        if !turning.changed && cover >= 1.0 {
            ctx.set_theme(turning.preference);
            (turning.changed, turning.since) = (true, now);
        }
        ctx.request_repaint();
    }
}
