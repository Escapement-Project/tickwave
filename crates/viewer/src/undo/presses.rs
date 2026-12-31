//! Which press of the reader's a change comes of: a drag is one, and so is a run of arrow keys at one
//! thing, or of the wheel.

use eframe::egui::{Context, Event, Id, Key};

/// What the reader has pressed nothing for: how it opened, which is no step.
pub const NO_PRESS: u64 = 0;

#[derive(Default)]
pub struct Presses {
    /// The one that whatever changes now comes of.
    pub now: u64,
    run: Option<Run>,
}

/// What it was, where more of the same goes on with it.
#[derive(PartialEq)]
enum Run {
    /// Arrow keys along one axis, at what has the focus.
    Along {
        across: bool,
        at: Option<Id>,
    },
    Wheel,
}

impl Presses {
    /// Takes in what the reader has pressed since the last frame.
    pub fn heed(&mut self, ctx: &Context) {
        let at = ctx.memory(|m| m.focused());
        ctx.input(|i| {
            for event in &i.events {
                match event {
                    Event::Key {
                        key,
                        pressed: true,
                        repeat: false,
                        ..
                    } => self.next(match key {
                        Key::ArrowLeft | Key::ArrowRight => Some(Run::Along { across: true, at }),
                        Key::ArrowUp | Key::ArrowDown => Some(Run::Along { across: false, at }),
                        _ => None,
                    }),
                    Event::MouseWheel { .. } | Event::Zoom(_) => self.next(Some(Run::Wheel)),
                    Event::PointerButton { pressed: true, .. }
                    | Event::Cut
                    | Event::Paste(_)
                    | Event::AccessKitActionRequest(_) => self.next(None),
                    _ => {}
                }
            }
        });
    }

    /// One that nothing before it goes on with.
    pub fn another(&mut self) -> u64 {
        self.next(None);
        self.now
    }

    fn next(&mut self, run: Option<Run>) {
        if run.is_none() || self.run != run {
            self.now += 1;
        }
        self.run = run;
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{
        Event, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, RawInput, TouchPhase,
        pos2, vec2,
    };

    use super::*;

    fn key(key: Key, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    /// Each of `keys` pressed and let go.
    fn typed(keys: &[Key]) -> impl Iterator<Item = Event> {
        keys.iter().flat_map(|k| [key(*k, true), key(*k, false)])
    }

    fn wheel() -> Event {
        Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: vec2(0., 1.),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        }
    }

    fn button(pressed: bool) -> Event {
        Event::PointerButton {
            pos: pos2(1., 1.),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// `presses` with `event` in a frame of its own, where `at` has the focus.
    fn heed(ctx: &Context, presses: &mut Presses, event: Event, at: Option<Id>) {
        let input = RawInput {
            events: vec![event],
            ..RawInput::default()
        };
        let out = ctx.run_ui(input, |ui| {
            if let Some(at) = at {
                ui.memory_mut(|m| m.request_focus(at));
            }
            presses.heed(ui.ctx());
        });
        out.drop_without_applying_deltas();
    }

    /// How many presses `events` are.
    fn presses(events: impl IntoIterator<Item = Event>) -> u64 {
        let (ctx, mut presses) = (Context::default(), Presses::default());
        for event in events {
            heed(&ctx, &mut presses, event, None);
        }
        presses.now
    }

    #[test]
    fn a_run_of_arrow_keys_along_one_axis_is_one_press() {
        use Key::{ArrowLeft, ArrowRight, ArrowUp, Enter};
        assert_eq!(presses(typed(&[ArrowLeft, ArrowRight, ArrowLeft])), 1);
        assert_eq!(presses(typed(&[ArrowLeft, ArrowUp])), 2);
        assert_eq!(presses(typed(&[ArrowLeft, Enter, ArrowLeft])), 3);
    }

    #[test]
    fn a_key_held_down_is_one_press() {
        assert_eq!(presses([key(Key::Enter, true), key(Key::Enter, true)]), 1);
    }

    #[test]
    fn a_run_of_arrow_keys_ends_where_the_focus_goes_elsewhere() {
        let (ctx, mut presses) = (Context::default(), Presses::default());
        for at in ["one", "one", "other"].map(Id::unique) {
            for event in typed(&[Key::ArrowLeft]) {
                heed(&ctx, &mut presses, event, Some(at));
            }
        }
        assert_eq!(presses.now, 2);
    }

    #[test]
    fn a_drag_is_one_press_and_so_is_a_run_of_the_wheel() {
        let to = |x: f32| Event::PointerMoved(pos2(x, 1.));
        let drag = [button(true), to(5.), to(9.), button(false)];
        assert_eq!(presses(drag.clone()), 1);
        assert_eq!(presses([wheel(), to(5.), wheel(), Event::Zoom(1.2)]), 1);
        assert_eq!(
            presses([wheel()].into_iter().chain(drag).chain([wheel()])),
            3
        );
    }
}
