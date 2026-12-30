//! A double click on what opens a recording. Its first click does it, and by its second the recording may
//! lie under the pointer, which that isn't meant for.

use eframe::egui::{Context, Event, PointerButton, Pos2, RawInput};

use crate::tab::Tab;
use crate::tabs::TabId;

/// What the window has under its row of tabs: the tab, its name, which what is opening gives an empty
/// one, and whether it lists a set.
type Shows = (TabId, String, bool);

/// The reader's last click, which one more in the same place soon after goes with.
#[derive(Default)]
pub struct Spent {
    /// What there was to click.
    on: Option<Shows>,
    /// Where it was let go of, and when in input time.
    last: Option<(Pos2, f64)>,
    /// The press under way was taken out, and its release is to be.
    taken: bool,
    /// The bottom of the row of tabs, where tabs come and go under the pointer and each click counts.
    pub tabs: f32,
}

impl Spent {
    /// Before every frame: takes out of `raw` the clicks that go with one before them, where that
    /// changed what `front`, the tab in front, shows.
    pub fn before(&mut self, ctx: &Context, raw: &mut RawInput, front: &Tab) {
        let next = |i: &eframe::egui::InputState| i.time + f64::from(raw.predicted_dt);
        let now = raw.time.unwrap_or_else(|| ctx.input(next));
        let of = ctx.options(|o| o.input_options);
        raw.events.retain(|event| {
            let &Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                ..
            } = event
            else {
                return true;
            };
            if !pressed {
                self.last = Some((pos, now));
                return !std::mem::take(&mut self.taken);
            }
            let again = self.last.is_some_and(|(at, then)| {
                now - then < of.max_double_click_delay && at.distance(pos) < of.max_click_dist
            });
            let shows = (front.id, front.name(), front.lists());
            let changed = self.on.as_ref().is_some_and(|on| *on != shows);
            self.taken = again && changed && pos.y > self.tabs;
            if !self.taken {
                self.on = Some(shows);
            }
            !self.taken
        });
    }
}
