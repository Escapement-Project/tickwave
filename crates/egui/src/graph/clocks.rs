//! A group of a graph that shapes its rows, held at one place and stretched about it from another
//! (`ShapeState::hold`), as the web view's shaping editor has it: a recording of a merge whose clock
//! doesn't run as the others' do.

use egui::Shape;
use escapement_tickwave_words::tr;

use super::meets::Edges;
use super::shaping::first_heads;
use super::*;
use crate::met::Met;
use crate::state::Clock;
use crate::two_clocks::{Lie, drift_text};

/// An edge nearer where a group is held than this much of the way to the tick dragged says little of
/// how far its clock is off, so a drag doesn't land there.
const FAR: f64 = 0.5;
/// The line down the rows where a group is held, its dashes and its dot on the group's band.
const LINE: f32 = 1.5;
const DASH: [f32; 2] = [3.0, 3.0];
const DOT: f32 = 4.5;
/// That dot on the strip.
const ON_STRIP: f32 = 4.0;

/// A group held, as a drag or a key stretches it: where it lies now, and how it's held there.
pub(super) struct Stretched {
    pub align: i64,
    pub clock: Clock,
    /// The edge of it that lies on another group's, and that one.
    pub met: Option<Met>,
}

impl Stretched {
    /// What is said of its clock beside the pointer.
    pub fn words(&self) -> String {
        let drift = drift_text(self.clock.stretch);
        if drift.is_empty() {
            return tr!("Both clocks alike").to_owned();
        }
        drift
    }
}

/// What the band of a group held is, for a screen reader.
pub(super) fn held_label(name: &str, clock: &Clock) -> String {
    match (clock.pins.len(), drift_text(clock.stretch)) {
        (..=1, _) => tr!(
            "Stretch {name}, held where it's pinned. Left and right stretch it, with Shift further.",
            name
        ),
        (_, drift) if drift.is_empty() => tr!(
            "Stretch {name}, held where it's pinned, its clock alike. Left and right stretch it, with Shift further.",
            name
        ),
        (_, drift) => tr!(
            "Stretch {name}, held where it's pinned, its clock {drift}. Left and right stretch it, with Shift further.",
            name,
            drift
        ),
    }
}

impl Graph<'_> {
    /// Whether channel `channel` is in group `group`.
    pub(super) fn is_of(&self, channel: usize, group: usize) -> bool {
        let shape = self.shape.as_deref();
        shape.and_then(|s| s.group_of(channel)) == Some(group)
    }

    /// Holds group `group` at the edge it shares with another group's nearest the middle of `view`, else
    /// at that middle; or where it is held, lets go of it.
    pub(super) fn hold_group(
        &mut self,
        group: usize,
        (held, channels): (Option<&Held>, &[usize]),
        view: &View,
    ) -> Option<ShapeChange> {
        let shared = held.and_then(|h| {
            let rows = self.edges_of((h, channels), |c| self.is_of(c, group));
            shared_edge(&rows, &view.window)
        });
        let middle = i64::midpoint(view.window.start, view.window.end);
        let shape = self.shape.as_deref_mut()?;
        shape.hold(group, shared.unwrap_or(middle));
        Some(ShapeChange::Aligned { group })
    }

    /// Group `group`, which lay at `from`, stretched about where it is held so that its tick `at` comes
    /// to `to`. Where an edge of it then lies within `px` points of another group's, that edge comes to
    /// that one. None where it isn't held.
    pub(super) fn stretched(
        &self,
        (group, from): (usize, Lie),
        (at, to): (i64, i64),
        (held, channels): (Option<&Held>, &[usize]),
        (view, px): (&View, f64),
    ) -> Option<Stretched> {
        let shape = self.shape.as_deref()?;
        let pin = *shape.clock(group)?.pins.first()?;
        let steps = shape.groups().get(group)?.1.iter().map(|&c| shape.step(c));
        let term = steps.map(|m| m.num().max(m.den())).max().unwrap_or(1);
        let lie = from.stretched(pin, at, to, term);
        let near = held
            .filter(|_| px > 0.0)
            .and_then(|h| self.near_held(group, (pin, at, lie), (h, channels), (view, px)));
        let (at, lie, met) = match near {
            Some((at, to, met)) => (at, from.stretched(pin, at, to, term), Some(met)),
            None => (at, lie, None),
        };
        let pins = if at == pin { vec![pin] } else { vec![pin, at] };
        Some(Stretched {
            align: lie.align,
            clock: Clock {
                stretch: lie.stretch,
                pins,
            },
            met,
        })
    }

    /// Group `group` stretched by `by` ticks at the place it was stretched at last, or where `view` doesn't
    /// show that, at the middle.
    pub(super) fn stretched_by(&self, group: usize, by: i64, view: &View) -> Option<Stretched> {
        let shape = self.shape.as_deref()?;
        let lie = shape.lie(group);
        let last = shape.clock(group)?.pins.get(1).map(|&t| lie.place(t));
        let at = (last.filter(|t| view.window.contains(t)))
            .unwrap_or_else(|| i64::midpoint(view.window.start, view.window.end));
        let to = at.saturating_add(by);
        self.stretched((group, lie), (lie.tick(at), to), (None, &[]), (view, 0.0))
    }

    /// Group `group` as a drag lets go of it, on the edge within `px` points of one of its own; None where
    /// none is.
    pub(super) fn stretch_let_go(
        &self,
        group: usize,
        drawn: (&Held, &[usize]),
        (view, px): (&View, f64),
    ) -> Option<Stretched> {
        let shape = self.shape.as_deref()?;
        let lie = shape.lie(group);
        let &[pin, at] = &shape.clock(group)?.pins[..] else {
            return None;
        };
        let (at, to, met) = self.near_held(group, (pin, at, lie), drawn, (view, px))?;
        let let_go = self.stretched((group, lie), (at, to), (None, &[]), (view, 0.0))?;
        let met = Some(met);
        Some(Stretched { met, ..let_go })
    }

    /// The edge of group `group`, held at its tick `pin` and to lie at `lie`, that is nearest another
    /// group's within `px` points, by its own tick, the edge it is near, and the two as they meet.
    fn near_held(
        &self,
        group: usize,
        (pin, at, lie): (i64, i64, Lie),
        drawn: (&Held, &[usize]),
        (view, px): (&View, f64),
    ) -> Option<(i64, i64, Met)> {
        let now = self.shape.as_deref()?.lie(group);
        let window = Self::snap_window(view);
        let place = |t: i64| {
            let own = now.tick(t);
            let way = own.saturating_sub(pin) as f64 / at.saturating_sub(pin) as f64;
            let to = lie.place(own);
            (way >= FAR && window.contains(&to)).then_some(to)
        };
        let mine = |c| self.is_of(c, group);
        let (edge, to, met) = self.nearest_edge(drawn, mine, place, px * view.per)?;
        Some((now.tick(edge), to, met))
    }

    /// Where the groups are held, and were stretched to, on the axis, with each one's group.
    fn pinned(&self) -> Vec<(usize, i64)> {
        let Some(shape) = self.shape.as_deref() else {
            return Vec::new();
        };
        let of = |g: usize| {
            let (lie, clock) = (shape.lie(g), shape.clock(g));
            let pins = clock.into_iter().flat_map(|c| &c.pins);
            pins.map(move |&t| (g, lie.place(t)))
        };
        (0..shape.groups().len()).flat_map(of).collect()
    }

    /// A line at each of them that `view` shows, from the first row's top through its group's last row,
    /// with a dot on the group's band.
    pub(super) fn paint_pins(&self, ui: &Ui, layout: &Layout, view: &View) {
        let pinned = self.pinned();
        if pinned.is_empty() {
            return;
        }
        let clip = layout.plot.expand2(vec2(DOT, 0.0)).intersect(layout.rows());
        let painter = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
        let ink = self.palette.ink;
        let heads = first_heads(layout);
        for (g, tick) in pinned {
            let x = view.x(tick as f64);
            let Some(head) = heads.iter().find(|h| h.group == g) else {
                continue;
            };
            if !layout.plot.x_range().contains(x) {
                continue;
            }
            let foot = self.foot_of(layout, g).unwrap_or(head.rect.bottom());
            let line = [pos2(x, layout.rows().top()), pos2(x, foot)];
            let line = Shape::dashed_line(&line, Stroke::new(LINE, ink), DASH[0], DASH[1]);
            painter.extend(line);
            painter.circle_filled(pos2(x, head.rect.center().y), DOT, ink);
        }
    }

    /// Where the last row of group `group` ends.
    fn foot_of(&self, layout: &Layout, group: usize) -> Option<f32> {
        let shape = self.shape.as_deref()?;
        let rows = self.row_channels(layout).into_iter();
        let rows = rows.zip(Self::own_rows(layout));
        let mine = rows.filter(|&(c, _)| shape.group_of(c) == Some(group));
        let (_, (_, last)) = mine.last()?;
        Some(layout.row(last).bottom())
    }

    /// A dot at each of them at the top of the strip that `x` places ticks along.
    pub(super) fn pins_on_strip(&self, painter: &egui::Painter, top: f32, x: impl Fn(i64) -> f32) {
        for (_, tick) in self.pinned() {
            let at = pos2(x(tick), top + ON_STRIP);
            painter.circle_filled(at, ON_STRIP, self.palette.ink);
        }
    }
}

/// Of the edges of the first of `rows` that lie on an edge of the second, the one in `window` nearest
/// its middle.
fn shared_edge([mine, others]: &[Edges; 2], window: &Range<i64>) -> Option<i64> {
    let middle = i64::midpoint(window.start, window.end);
    let shared = |t: &i64| (others.iter()).any(|(_, o)| o.binary_search(t).is_ok());
    let within = (mine.iter().flat_map(|(_, m)| m).copied()).filter(|t| window.contains(t));
    within.filter(shared).min_by_key(|t| t.abs_diff(middle))
}
