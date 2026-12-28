//! The window turning from day to night or back as the project's pages do: it dips to the new
//! face's page colour, changes while that covers it, and comes back up.

use egui::plugin::Plugin;
use egui::{Context, CornerRadius, Event, RawInput, Theme, ThemePreference, Ui};

use crate::switch::{self, Shown};
use crate::tokens::{DAY, Face, NIGHT};

/// How long the whole turn takes, in seconds, as the pages' `--face-turn`.
const TURN: f64 = 0.26;
/// How long the cover stays full once the face has changed: a fifth of the turn, as theirs does.
const HOLD: f64 = TURN * 0.2;
/// How long the cover takes to come, and to go.
const RISE: f64 = (TURN - HOLD) / 2.0;

/// The turn under way, if any. [`crate::install`] adds it, and [`crate::KeptFace::wear`] begins one.
#[derive(Default)]
pub(crate) struct Turn {
    turning: Option<Turning>,
    /// The day and night switch, where this frame has it: it rides over the cover, as the pages'
    /// does.
    pub switch: Option<Shown>,
}

struct Turning {
    to: Theme,
    preference: ThemePreference,
    /// In egui's time, as `since` is.
    began: f64,
    /// When it began, and then when the face changed.
    since: f64,
    changed: bool,
}

/// Turns the window to `preference`, which is `theme`. False where nothing draws the turn, as in a
/// host that called no `install`: the caller sets the theme.
pub(crate) fn turn(ctx: &Context, preference: ThemePreference, theme: Theme) -> bool {
    let now = ctx.input(|i| i.time);
    let turning = Turning {
        to: theme,
        preference,
        began: now,
        since: now,
        changed: false,
    };
    ctx.with_plugin(|turn: &mut Turn| turn.turning = Some(turning))
        .is_some()
}

pub(crate) fn turning(ctx: &Context) -> bool {
    ctx.with_plugin(|turn: &mut Turn| turn.turning.is_some())
        .unwrap_or(false)
}

fn face(theme: Theme) -> &'static Face {
    match theme {
        Theme::Light => &DAY,
        Theme::Dark => &NIGHT,
    }
}

/// How far the switch's thumb is at `part` of the turn, as the pages' `cubic-bezier(.4, 0, .2, 1)`
/// has it.
fn travel(part: f32) -> f32 {
    let along = |a: f32, b: f32, t: f32| {
        let rest = 1.0 - t;
        3.0 * rest * t * (rest * a + t * b) + t * t * t
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..12 {
        let t = (low + high) / 2.0;
        match along(0.4, 0.2, t) < part {
            true => low = t,
            false => high = t,
        }
    }
    along(0.0, 1.0, (low + high) / 2.0)
}

impl Turn {
    /// How far the turn under way has come from day to night at `now`, from 0 to 1.
    pub fn turned(&self, now: f64) -> Option<f32> {
        self.turning.as_ref().map(|turning| turning.at(now))
    }
}

impl Turning {
    /// How far it has come from day to night at `now`, from 0 to 1.
    fn at(&self, now: f64) -> f32 {
        let at = travel(((now - self.began) / TURN).clamp(0.0, 1.0) as f32);
        match self.to {
            Theme::Light => 1.0 - at,
            Theme::Dark => at,
        }
    }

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
        if self.turning.is_some() {
            let press = |e: &Event| matches!(e, Event::PointerButton { pressed: true, .. });
            input.events.retain(|e| !press(e));
        }
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let switch = self.switch.take();
        let Some(turning) = &mut self.turning else {
            return;
        };
        let ctx = ui.ctx();
        let now = ctx.input(|i| i.time);
        let cover = turning.cover(now);
        if turning.changed && cover <= 0.0 {
            self.turning = None;
            return;
        }
        let page = face(turning.to).page.gamma_multiply(cover);
        let all = ctx.viewport_rect();
        let painter = ctx.debug_painter().with_clip_rect(all);
        painter.rect_filled(all, CornerRadius::ZERO, page);
        if let Some(shown) = switch {
            // In the old face until the cover passes half-way: its thumb is ink, and would vanish
            // against a page turning under it.
            let wears = match (turning.changed || cover >= 0.5, turning.to) {
                (true, to) => to,
                (false, Theme::Light) => Theme::Dark,
                (false, Theme::Dark) => Theme::Light,
            };
            switch::again(&painter, &shown, face(wears), page, turning.at(now));
        }
        // This frame shows nothing but the cover, so the next can be drawn whole in the new face.
        if !turning.changed && cover >= 1.0 {
            ctx.set_theme(turning.preference);
            (turning.changed, turning.since) = (true, now);
        }
        ctx.request_repaint();
    }
}
