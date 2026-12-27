use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;

use egui::{Galley, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_interval;

use crate::layout::{Layout, View};
use crate::viewer::{Found, PendingSeek, Seek};
use crate::{Palette, Viewer};

/// The strip over the rows that the cursors' flags lie in, clear of every label, and a flag's
/// height and the room each side of its word.
pub(crate) const STRIP: f32 = 20.0;
const FLAG: f32 = 18.0;
pub(crate) const FLAG_PAD: f32 = 6.0;
/// A flag's height that carries its time (`Graph::overview`), the room its chevron takes where the
/// cursor is out of sight, how far two flags stay apart, and the length between them from each.
const TIMED: f32 = 22.0;
const CHEVRON: f32 = 9.0;
const APART: f32 = 2.0;
const CLEAR: f32 = 8.0;
/// How far from where it is put a cursor snaps to an edge, in points.
const SNAP_REACH: f32 = 6.0;
/// How near a cursor's line or its flag a pointer takes hold of it, and a finger its flag, in points.
const HOLD: f32 = 4.0;
const FINGER: f32 = 14.0;
/// The most steps from edge to edge under way and waiting, so a key held down stops soon after it
/// is let go.
const STEPS: usize = 8;

/// Two marks in recording ticks, placed A, B, then a new A. In a graph (`Graph::cursors`) the
/// reader also drags them, and steps them from edge to edge.
#[derive(Default)]
pub struct Cursors {
    marks: [Option<Mark>; 2],
    /// The cursor a drag holds, until its last edge search after the release has finished.
    held: Option<Held>,
    /// The digital channel a cursor was last placed or dragged on, or a step last went along.
    along: Option<usize>,
    /// The channel the plot last said a step went along.
    said: Option<usize>,
    waiting: VecDeque<Step>,
    stepping: Option<Stepping>,
    /// The tick the graph brings into view in its next frame.
    showing: Option<i64>,
    /// The viewer, by its id, that `along`, `said` and the steps belong to.
    viewer: u64,
}

#[derive(Debug)]
struct Mark {
    /// Where it shows: during a drag, perhaps the edge it was on until the search is done.
    tick: i64,
    /// Where it goes if the search finds no edge.
    put: i64,
    /// The digital channel of the edge it was put on.
    channel: Option<usize>,
    pending: Option<PendingSeek>,
}

impl Mark {
    fn at(tick: i64) -> Self {
        Self {
            tick,
            put: tick,
            channel: None,
            pending: None,
        }
    }
}

struct Held {
    which: usize,
    /// Where it was before the drag.
    was: i64,
    was_on: Option<usize>,
    /// Where it was drawn then, in points from the plot's left, and where the press was.
    from: f64,
    press: Pos2,
    /// How far under the strip the pointer still counts as on its flag, where it is held by that.
    flag: Option<f32>,
    /// The last search asked for: the tick it is put at, the ticks a point, and the channels. None
    /// until the pointer has moved.
    asked: Option<(i64, f64, Vec<usize>)>,
    /// Where its last finished search left it, and whether on an edge.
    resolved: i64,
    snapped: bool,
    released: bool,
}

/// What a pointer takes hold of: cursor `which`, and by its flag, how far under the strip that
/// reaches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hold {
    pub which: usize,
    pub flag: Option<f32>,
}

/// A step asked for: cursor B's or A's, to the next edge or the one before, along `row`, the
/// channel of the row whose handle has the focus, or else where the cursors were last.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Step {
    pub b: bool,
    pub forward: bool,
    pub row: Option<usize>,
}

/// The step under way: the cursor it moves, where that was, and the channel it goes along.
struct Stepping {
    which: usize,
    was: Option<i64>,
    channel: usize,
    forward: bool,
    pending: PendingSeek,
}

/// How a step ended.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Stepped {
    /// The cursor went to an edge, along another channel than the last step where `new`.
    To {
        channel: usize,
        new: bool,
    },
    NoEdge {
        channel: usize,
        forward: bool,
    },
    Failed(String),
}

impl Cursors {
    /// The two positions, including any placement awaiting its edge search.
    pub fn ticks(&self) -> [Option<i64>; 2] {
        self.marks.each_ref().map(|m| m.as_ref().map(|m| m.tick))
    }

    /// Positions whose edge search, if any, has finished. A cursor being dragged gives the last
    /// place its search finished for.
    pub fn resolved_ticks(&self) -> [Option<i64>; 2] {
        std::array::from_fn(|i| match self.held.as_ref().filter(|h| h.which == i) {
            Some(held) => Some(held.resolved),
            None => (self.marks[i].as_ref())
                .filter(|m| m.pending.is_none())
                .map(|m| m.tick),
        })
    }

    /// The digital channel of the edge each was put on by a click, a drag or a step; None for one put
    /// elsewhere, or by `place_at`.
    pub fn channels(&self) -> [Option<usize>; 2] {
        (self.marks.each_ref()).map(|m| m.as_ref().and_then(|m| m.channel))
    }

    /// Whether the reader is dragging one, or its last edge search after the release has yet to
    /// finish.
    pub fn moving(&self) -> bool {
        self.held.is_some()
    }

    /// The one the reader is dragging.
    pub(crate) fn dragged(&self) -> Option<usize> {
        (self.held.as_ref())
            .filter(|h| !h.released)
            .map(|h| h.which)
    }

    /// Whether no search is under way and no step waits.
    #[cfg(test)]
    pub(crate) fn idle(&self) -> bool {
        let moving = self.marks.iter().flatten().any(|m| m.pending.is_some());
        !moving && self.stepping.is_none() && self.waiting.is_empty()
    }

    /// Takes both away, and the steps not yet taken.
    pub fn clear(&mut self) {
        self.marks = [None, None];
        self.held = None;
        self.showing = None;
        self.drop_steps();
    }

    fn drop_steps(&mut self) {
        self.waiting.clear();
        self.stepping = None;
    }

    /// From one to the other where they differ and both are resolved; a cursor being dragged counts
    /// where it was.
    pub(crate) fn span(&self) -> Option<Range<i64>> {
        let mut at = self.resolved_ticks();
        if let Some(held) = &self.held {
            at[held.which] = Some(held.was);
        }
        let [a, b] = at;
        a.zip(b)
            .and_then(|(a, b)| (a != b).then(|| a.min(b)..a.max(b)))
    }

    /// Places the next mark at `tick`, as a click on the plot does but snapping to no edge: A, then
    /// B, then a new A with B cleared.
    pub fn place_at(&mut self, tick: i64) {
        let i = self.next();
        self.put(i, Mark::at(tick));
    }

    /// Places A at `tick`, keeping B.
    pub fn place_a_at(&mut self, tick: i64) {
        self.put(0, Mark::at(tick));
    }

    /// Places B at `tick`, keeping A, or A where none is placed.
    pub fn place_b_at(&mut self, tick: i64) {
        self.put(usize::from(self.marks[0].is_some()), Mark::at(tick));
    }

    /// Puts cursor `which` at `tick`, keeping the other.
    pub(crate) fn put_at(&mut self, which: usize, tick: i64) {
        self.put(which, Mark::at(tick));
    }

    /// Has the graph pan to `tick` in its next frame, as a step does: until it is in the window's
    /// middle, where it is outside the window.
    pub fn bring_into_view(&mut self, tick: i64) {
        self.showing = Some(tick);
    }

    pub(crate) fn take_showing(&mut self) -> Option<i64> {
        self.showing.take()
    }

    fn put(&mut self, i: usize, mark: Mark) {
        self.marks[i] = Some(mark);
        self.held.take_if(|h| h.which == i);
    }

    /// The mark a placement sets: B after a lone A, else A, the pair cleared.
    fn next(&mut self) -> usize {
        let i = usize::from(self.marks[0].is_some() && self.marks[1].is_none());
        if i == 0 {
            (self.marks, self.held) = ([None, None], None);
        }
        i
    }

    /// Places the next mark at `x`, snapped to an edge of `lane`, a digital channel.
    pub(crate) fn place(&mut self, x: f32, view: &View, lane: Option<usize>, viewer: &Viewer) {
        let i = self.next();
        self.along = lane.or(self.along);
        let x = f64::from(x - view.left);
        let mark = near(i, x, view, lane.as_slice(), viewer);
        self.put(i, mark);
    }

    /// The cursor a pointer at `at` takes hold of: by its line, over the rows or the decode's
    /// `tracks`, or by its flag; the nearer, or B where both are as near. A finger takes it by its
    /// flag alone, as it pans over the rows.
    pub(crate) fn hold(
        &self,
        ui: &Ui,
        (view, layout): (&View, &Layout),
        (p, clock): (&Palette, (Ratio, Ratio)),
        at: Pos2,
        finger: bool,
    ) -> Option<Hold> {
        let lined = !finger && layout.plot.y_range().contains(at.y);
        let reach = if finger { FINGER } else { HOLD };
        let flags = self.flags(ui, view, layout, clock, p);
        (flags.into_iter().flatten())
            .map(|f| {
                let flag = f.rect.distance_to_pos(at);
                let line = (f.x.filter(|_| lined)).map_or(f32::INFINITY, |x| (x - at.x).abs());
                let hold = Hold {
                    which: f.which,
                    flag: (flag <= reach).then_some(reach),
                };
                (flag.min(line), hold)
            })
            .filter(|(away, _)| *away <= reach)
            .min_by(|(a, h), (b, i)| a.total_cmp(b).then(i.which.cmp(&h.which)))
            .map(|(_, hold)| hold)
    }

    /// Takes hold of a cursor for a drag from `press`.
    pub(crate) fn take(&mut self, hold: Hold, press: Pos2, view: &View) {
        let Some(mark) = &mut self.marks[hold.which] else {
            return;
        };
        // The search a click asked for goes on no longer: the drag's own come in its place.
        mark.pending = None;
        self.held = Some(Held {
            which: hold.which,
            was: mark.tick,
            was_on: mark.channel,
            from: ((mark.tick - view.window.start) as f64 / view.per)
                .clamp(0.0, f64::from(view.width)),
            press,
            flag: hold.flag,
            asked: None,
            resolved: mark.tick,
            snapped: false,
            released: false,
        });
    }

    /// The drag has brought the pointer to `at`: the held cursor keeps its distance from it, inside
    /// the plot, and snaps to an edge of the lane there; held by its flag, over the rows, to one of
    /// any of `digital`, the digital channels in the order drawn. `lanes` are the lanes' channels.
    pub(crate) fn drag(
        &mut self,
        at: Pos2,
        view: &View,
        layout: &Layout,
        (lanes, digital): (&[usize], &[usize]),
        viewer: &Viewer,
    ) {
        let Some(held) = &mut self.held else { return };
        let Some(mark) = &mut self.marks[held.which] else {
            return;
        };
        if held.asked.is_none() && at == held.press {
            return;
        }
        let x = held.from + f64::from(at.x - held.press.x);
        let x = x.clamp(0.0, f64::from(view.width));
        let top = layout.notes.map_or(layout.plot.top(), |lane| lane.bottom());
        let over = held.flag.is_some_and(|h| at.y <= top + h);
        let channels = match over {
            true => digital.to_vec(),
            false => at_lane(at, layout, lanes, digital),
        };
        if !over {
            self.along = channels.first().copied().or(self.along);
        }
        // Asked once for each place: every answer draws a frame, which would ask again.
        let put = view
            .window
            .start
            .saturating_add((x * view.per).round() as i64);
        let ask = (put, view.per, channels);
        if held.asked.as_ref() == Some(&ask) {
            return;
        }
        let mut to = near(held.which, x, view, &ask.2, viewer);
        held.asked = Some(ask);
        // Until the search is done it stays on the edge it was on, while that is within reach:
        // else it would go to the pointer and back at every move.
        let away = (mark.tick - view.window.start) as f64 / view.per - x;
        if to.pending.is_some() && held.snapped && away.abs() <= f64::from(SNAP_REACH) {
            to.tick = mark.tick;
        }
        if to.pending.is_none() {
            (held.resolved, held.snapped) = (to.tick, false);
        }
        *mark = to;
    }

    /// Ends the drag, its last search still to finish.
    pub(crate) fn let_go(&mut self) {
        if let Some(held) = &mut self.held {
            held.released = true;
            let pending = |m: &Mark| m.pending.is_some();
            if !self.marks[held.which].as_ref().is_some_and(pending) {
                self.held = None;
            }
        }
    }

    /// Ends the drag with the cursor where it was before.
    pub(crate) fn put_back(&mut self) {
        if let Some(held) = self.held.take() {
            self.marks[held.which] = Some(Mark {
                channel: held.was_on,
                ..Mark::at(held.was)
            });
        }
    }

    /// Asks for a step after those waiting, at most `STEPS` in all.
    pub(crate) fn step(&mut self, step: Step) {
        if self.waiting.len() + usize::from(self.stepping.is_some()) < STEPS {
            self.waiting.push_back(step);
        }
    }

    /// Forgets the channel stepped along and drops the steps where `viewer` isn't the one they
    /// were asked of.
    pub(crate) fn of(&mut self, viewer: &Viewer) {
        if self.viewer != viewer.id() {
            self.viewer = viewer.id();
            (self.along, self.said) = (None, None);
            self.drop_steps();
        }
    }

    /// Takes the step under way once its edge is found. Its cursor stays where the reader has put
    /// it since, if they have.
    pub(crate) fn stepped(&mut self) -> Option<Stepped> {
        let found = self.stepping.as_ref()?.pending.poll()?;
        let s = self.stepping.take()?;
        let (tick, channel) = match found {
            Found::Edge(tick, channel) => (tick, channel),
            Found::None => {
                return Some(Stepped::NoEdge {
                    channel: s.channel,
                    forward: s.forward,
                });
            }
            Found::Failed(why) => return Some(Stepped::Failed(why)),
            Found::Dropped => return None,
        };
        if self.ticks()[s.which] != s.was {
            return None;
        }
        let channel = Some(channel);
        self.put(
            s.which,
            Mark {
                channel,
                ..Mark::at(tick)
            },
        );
        self.bring_into_view(tick);
        self.along = channel;
        let new = std::mem::replace(&mut self.said, channel) != channel;
        Some(Stepped::To {
            channel: channel?,
            new,
        })
    }

    /// Starts the next step waiting, unless one is under way or a cursor has yet to come to rest:
    /// from its cursor, B from A where B isn't placed, or from `window`'s middle where that is
    /// outside it. B's keys place A where that isn't placed. False where `digital`, the digital
    /// channels drawn, has none to go along.
    pub(crate) fn start_step(
        &mut self,
        digital: &[usize],
        window: &Range<i64>,
        viewer: &Viewer,
    ) -> bool {
        let moving = |m: &Mark| m.pending.is_some();
        if self.stepping.is_some() || self.held.is_some() || self.marks.iter().flatten().any(moving)
        {
            return true;
        }
        let Some(step) = self.waiting.pop_front() else {
            return true;
        };
        let shown = |c: &usize| digital.contains(c);
        self.along = step.row.filter(shown).or(self.along);
        let Some(channel) = self.along.filter(shown).or(digital.first().copied()) else {
            self.waiting.clear();
            return false;
        };
        let [a, b] = self.ticks();
        let which = usize::from(step.b && a.is_some());
        let at = if which == 0 { a } else { b.or(a) };
        let from = at
            .filter(|t| (window.start..=window.end).contains(t))
            .unwrap_or(window.start + (window.end - window.start) / 2);
        let seek = Seek::Next {
            channel,
            from,
            forward: step.forward,
        };
        self.stepping = Some(Stepping {
            which,
            was: [a, b][which],
            channel,
            forward: step.forward,
            pending: viewer.seek(STEP, seek),
        });
        true
    }

    /// Apply completed snap results. The graph calls this while it is showing.
    pub fn poll(&mut self) {
        for (i, mark) in self.marks.iter_mut().enumerate() {
            let Some(mark) = mark else { continue };
            let Some(found) = mark.pending.as_ref().and_then(PendingSeek::poll) else {
                continue;
            };
            let edge = match found {
                Found::Edge(tick, channel) => {
                    self.along = Some(channel);
                    *mark = Mark {
                        channel: Some(channel),
                        ..Mark::at(tick)
                    };
                    Some(tick)
                }
                _ => {
                    *mark = Mark::at(mark.put);
                    None
                }
            };
            if let Some(held) = self.held.as_mut().filter(|h| h.which == i) {
                (held.resolved, held.snapped) = (mark.tick, edge.is_some());
                if held.released {
                    self.held = None;
                }
            }
        }
    }

    /// The flags as `layout` has them: with their times under the recording small, else alone.
    pub(crate) fn flags(
        &self,
        ui: &Ui,
        view: &View,
        layout: &Layout,
        clock: (Ratio, Ratio),
        p: &Palette,
    ) -> [Option<Flag>; 2] {
        match (layout.strip, layout.overview) {
            (None, _) => [None, None],
            (Some(strip), None) => flags(ui, self.ticks(), view, strip, p),
            (Some(lane), Some(over)) => {
                let lane = Rect::from_x_y_ranges(over.x_range(), lane.y_range());
                timed(ui, self.ticks(), view, lane, clock, p)
            }
        }
    }

    /// The cursors over `layout`'s rows, `lit` the one the pointer is on or drags.
    pub(crate) fn paint(
        &self,
        ui: &Ui,
        view: &View,
        layout: &Layout,
        clock: (Ratio, Ratio),
        lit: Option<usize>,
        p: &Palette,
    ) {
        let Some(strip) = layout.strip else { return };
        let flags = self.flags(ui, view, layout, clock, p);
        let painter = ui.painter_at(Rect::from_min_max(
            strip.min,
            pos2(strip.right(), layout.foot()),
        ));
        if layout.overview.is_some()
            && let [Some(a), Some(b)] = self.ticks()
        {
            let length = (a.max(b)).saturating_sub(a.min(b));
            let words = format!("\u{394} {}", format_interval(length, clock.0, clock.1));
            between(&painter, &flags, layout.plot.x_range(), words, p);
        }
        paint_flags(&painter, flags, layout.foot(), lit, p);
    }
}

/// The digital channel, one of `digital`, of the lane at `at`, whose channels are `lanes`.
fn at_lane(at: Pos2, layout: &Layout, lanes: &[usize], digital: &[usize]) -> Vec<usize> {
    let on = (layout.lanes.iter()).position(|r| layout.on_rows(at) && r.y_range().contains(at.y));
    let lane = on.map(|k| lanes[k]).filter(|c| digital.contains(c));
    lane.into_iter().collect()
}

/// The span a drag selects. Each end goes to a cursor near it, or to an edge: one of the lane it is
/// on, or below the rows, of any.
#[derive(Debug)]
pub(crate) struct Span {
    ends: [Mark; 2],
    /// What the end that moves was last put by.
    asked: Option<Put>,
    /// The span it gave last.
    given: Option<Range<i64>>,
}

/// What a place on the plot puts an end by: its tick, the ticks a point, the channels whose edges it
/// goes to, and the cursors.
type Put = (i64, f64, Vec<usize>, [Option<i64>; 2]);

/// What the ends of a `Span` go to: the lanes' channels, the digital channels in the order drawn, and
/// the cursors.
#[derive(Clone, Copy)]
pub(crate) struct Near<'a> {
    pub lanes: &'a [usize],
    pub digital: &'a [usize],
    pub cursors: [Option<i64>; 2],
}

impl Span {
    /// From a press at `at`.
    pub(crate) fn from(
        at: Pos2,
        view: &View,
        layout: &Layout,
        near: Near,
        viewer: &Viewer,
    ) -> Self {
        let from = end(FROM, &put(at, view, layout, near), view, viewer);
        let to = Mark::at(from.put);
        Self {
            ends: [from, to],
            asked: None,
            given: None,
        }
    }

    /// The drag has brought the pointer to `at`.
    pub(crate) fn to(
        &mut self,
        at: Pos2,
        view: &View,
        layout: &Layout,
        near: Near,
        viewer: &Viewer,
    ) {
        // Asked once for each place, as a cursor's drag asks.
        let put = put(at, view, layout, near);
        if self.asked.as_ref() == Some(&put) {
            return;
        }
        let was = &self.ends[1];
        let mut to = end(TO, &put, view, viewer);
        // On the edge it was on until the search is done, while that is within reach.
        let away = (was.tick - to.put) as f64 / view.per;
        if to.pending.is_some() && was.tick != was.put && away.abs() <= f64::from(SNAP_REACH) {
            to.tick = was.tick;
        }
        (self.ends[1], self.asked) = (to, Some(put));
    }

    /// The span as it is, its searches' answers taken; None where it has no length.
    pub(crate) fn span(&mut self) -> Option<Range<i64>> {
        for mark in &mut self.ends {
            if let Some(found) = mark.pending.as_ref().and_then(PendingSeek::poll) {
                mark.pending = None;
                mark.tick = match found {
                    Found::Edge(tick, _) => tick,
                    _ => mark.put,
                };
            }
        }
        let [a, b] = self.ends.each_ref().map(|m| m.tick);
        // Both by one edge make no span: the end goes with the pointer until it is past it.
        let b = if a == b { self.ends[1].put } else { b };
        self.given = (a != b).then(|| a.min(b)..a.max(b));
        self.given.clone()
    }

    /// The span it gave last: another there since is no longer this one's.
    pub(crate) fn given(&self) -> Option<&Range<i64>> {
        self.given.as_ref()
    }

    /// Whether an end has yet to come to rest.
    pub(crate) fn landing(&self) -> bool {
        self.ends.iter().any(|m| m.pending.is_some())
    }
}

/// What a pointer at `at` puts an end of a span by.
fn put(at: Pos2, view: &View, layout: &Layout, near: Near) -> Put {
    let x = f64::from((at.x - view.left).clamp(0.0, view.width));
    let tick = (view.window.start).saturating_add((x * view.per).round() as i64);
    let channels = match layout.past_rows(at.y) {
        true => near.digital.to_vec(),
        false => at_lane(at, layout, near.lanes, near.digital),
    };
    (tick, view.per, channels, near.cursors)
}

/// An end of a span `put` there: on the nearest cursor within reach, else searching for an edge as
/// search `index`.
fn end(index: usize, (tick, per, channels, cursors): &Put, view: &View, viewer: &Viewer) -> Mark {
    let away = |cursor: &i64| ((cursor - tick) as f64 / per).abs();
    let cursor = (cursors.iter().flatten().copied())
        .filter(|c| away(c) <= f64::from(SNAP_REACH))
        .min_by(|a, b| away(a).total_cmp(&away(b)));
    match cursor {
        Some(cursor) => Mark {
            tick: cursor,
            ..Mark::at(*tick)
        },
        None => {
            let x = (tick - view.window.start) as f64 / per;
            near(index, x, view, channels, viewer)
        }
    }
}

/// A mark put `x` points from the plot's left, and its search for the nearest edge of `channels`
/// within reach there. `index` is the cursor's: its search takes the place of its last one.
fn near(index: usize, x: f64, view: &View, channels: &[usize], viewer: &Viewer) -> Mark {
    let offset = |x: f64| x * view.per;
    let (origin, reach) = (view.window.start, f64::from(SNAP_REACH));
    let at = offset(x);
    let first = origin.saturating_add(offset(x - reach).ceil() as i64);
    let last = origin.saturating_add(offset(x + reach).floor() as i64);
    let range = first.max(origin)..last.min(view.window.end).saturating_add(1);
    let seek = (!channels.is_empty() && !range.is_empty()).then(|| Seek::Near {
        channels: channels.to_vec(),
        range,
        origin,
        at,
    });
    Mark {
        pending: seek.map(|s| viewer.seek(index, s)),
        ..Mark::at(origin.saturating_add(at.round() as i64))
    }
}

/// Cursor `which` as drawn: its line's x, None where it is out of sight, and its flag.
pub(crate) struct Flag {
    pub which: usize,
    pub x: Option<f32>,
    pub rect: Rect,
    /// Out of sight to the left, or to the right.
    out: Option<bool>,
    word: Arc<Galley>,
}

/// The cursors at `ticks` that `view` shows, from the left: each flag in `strip` centred over its
/// line, but the left one gives way where the two would meet, and neither leaves the strip. Two at
/// one tick share a flag, and are B's.
fn flags(
    ui: &Ui,
    ticks: [Option<i64>; 2],
    view: &View,
    strip: Rect,
    p: &Palette,
) -> [Option<Flag>; 2] {
    let [Some(a), b] = ticks else {
        return [None, None];
    };
    let named = match b {
        Some(b) if a == b => [(1, Some(a), "A/B"), (0, None, "")],
        Some(b) if b < a => [(1, Some(b), "B"), (0, Some(a), "A")],
        _ => [(0, Some(a), "A"), (1, b, "B")],
    };
    let mut flags = named.map(|(which, tick, word)| {
        let tick = tick.filter(|t| view.window.start <= *t && *t <= view.window.end)?;
        let x = view.x(tick as f64);
        let word = (ui.painter()).layout_no_wrap(word.into(), p.figures.clone(), p.surface);
        let size = vec2(word.size().x + 2.0 * FLAG_PAD, FLAG);
        let rect = Rect::from_center_size(pos2(x, strip.center().y), size);
        Some(Flag {
            which,
            x: Some(x),
            rect,
            out: None,
            word,
        })
    });
    let mut right = strip.right();
    for f in flags.iter_mut().rev().flatten() {
        let by = (right - f.rect.right()).min(0.0);
        f.rect = f.rect.translate(vec2(by, 0.0));
        right = f.rect.left() - 1.0;
    }
    flags
}

/// The cursors at `ticks` with their times, in `lane`, from the left. Each flag stands at its line:
/// two outside what is between them, one alone right of it, or left of it where there is no room. One
/// whose cursor `view` doesn't show stands at the lane's end that way. None leaves the lane, and they
/// stay `APART`: where they have no room for the times they have their names alone.
fn timed(
    ui: &Ui,
    ticks: [Option<i64>; 2],
    view: &View,
    lane: Rect,
    clock: (Ratio, Ratio),
    p: &Palette,
) -> [Option<Flag>; 2] {
    let mut named = [(0, ticks[0], "A"), (1, ticks[1], "B")];
    let both = ticks[0].is_some() && ticks[1].is_some();
    if both && ticks[1] < ticks[0] {
        named.swap(0, 1);
    }
    let out = |t: i64| match t {
        t if t < view.window.start => Some(true),
        t if t > view.window.end => Some(false),
        _ => None,
    };
    let laid = |short: bool| {
        named.map(|(_, tick, name)| {
            let time = format_interval(tick?, clock.0, clock.1);
            let words = if short {
                name.to_owned()
            } else {
                format!("{name} {time}")
            };
            let word = (ui.painter()).layout_no_wrap(words, p.figures.clone(), p.surface);
            let chevron = out(tick?).map_or(0.0, |_| CHEVRON);
            Some((word.size().x + 2.0 * FLAG_PAD + chevron, word))
        })
    };
    let wide = |laid: &[Option<(f32, Arc<Galley>)>; 2]| {
        laid.iter().flatten().map(|l| l.0 + APART).sum::<f32>() - APART
    };
    let mut words = laid(false);
    if wide(&words) > lane.width() {
        words = laid(true);
    }
    let mut words = words.into_iter();
    let mut flags = named.map(|(which, tick, _)| {
        let first = words.len() == 2;
        let ((width, word), tick) = words.next()?.zip(tick)?;
        let x = view.x(tick as f64);
        let left = match (out(tick), both) {
            (Some(true), _) => lane.left(),
            (Some(false), _) => lane.right() - width,
            (None, true) if first => x - width,
            (None, false) if x + width > lane.right() => x - width,
            (None, _) => x,
        };
        let left = left.min(lane.right() - width).max(lane.left());
        let top = lane.center().y - TIMED / 2.0;
        Some(Flag {
            which,
            x: out(tick).is_none().then_some(x),
            out: out(tick),
            rect: Rect::from_min_size(pos2(left, top), vec2(width, TIMED)),
            word,
        })
    });
    if let [Some(a), Some(b)] = &mut flags {
        let over = (a.rect.right() + APART - b.rect.left()).max(0.0);
        let room = (lane.right() - b.rect.right()).max(0.0);
        b.rect = b.rect.translate(vec2(over.min(room), 0.0));
        a.rect = a.rect.translate(vec2(-(over - room).max(0.0), 0.0));
    }
    flags
}

/// `words`, the length between the cursors of `flags`: between the two flags, or where it has no room
/// there, right of the right one, or left of the left one, inside `across`.
fn between(
    painter: &egui::Painter,
    flags: &[Option<Flag>; 2],
    across: egui::Rangef,
    words: String,
    p: &Palette,
) {
    let [Some(a), Some(b)] = flags else { return };
    let words = painter.layout_no_wrap(words, p.figures.clone(), p.ink);
    let wide = words.size().x;
    let (from, to) = (a.rect.right(), b.rect.left());
    let left = if to - from >= wide + 2.0 * CLEAR {
        (from + to - wide) / 2.0
    } else if b.rect.right() + CLEAR + wide <= across.max {
        b.rect.right() + CLEAR
    } else if a.rect.left() - CLEAR - wide >= across.min {
        a.rect.left() - CLEAR - wide
    } else {
        return;
    };
    let at = pos2(left, a.rect.center().y - words.size().y / 2.0);
    let ground = Rect::from_min_size(at, words.size()).expand2(vec2(4.0, 1.0));
    painter.rect_filled(ground, 2.0, p.surface);
    painter.galley(at, words, p.ink);
}

/// Cursors at `ticks` across `view`: each a flag in `strip`, and under it a dashed line down to
/// `axis`, the time axis's top; `lit`'s flag ringed.
pub(crate) fn paint_ticks(
    ui: &Ui,
    ticks: [Option<i64>; 2],
    view: &View,
    strip: Rect,
    axis: f32,
    lit: Option<usize>,
    p: &Palette,
) {
    let painter = ui.painter_at(Rect::from_min_max(strip.min, pos2(strip.right(), axis)));
    paint_flags(&painter, flags(ui, ticks, view, strip, p), axis, lit, p);
}

/// `flags`, and under each a dashed line down to `foot`, or where its cursor is out of sight a
/// chevron that way; `lit`'s ringed.
fn paint_flags(
    painter: &egui::Painter,
    flags: [Option<Flag>; 2],
    foot: f32,
    lit: Option<usize>,
    p: &Palette,
) {
    for f in flags.into_iter().flatten() {
        if let Some(x) = f.x {
            rule(painter, x, f.rect.bottom()..foot, p);
        }
        painter.rect_filled(f.rect, 2.0, p.ink);
        let mut at = f.rect.center() - f.word.size() / 2.0;
        if let Some(left) = f.out {
            at.x += if left { CHEVRON } else { -CHEVRON } / 2.0;
            let (x, to) = match left {
                true => (f.rect.left() + FLAG_PAD, 4.0),
                false => (f.rect.right() - FLAG_PAD, -4.0),
            };
            let y = f.rect.center().y;
            let chevron = [(x + to, y - 4.0), (x, y), (x + to, y + 4.0)];
            let line = chevron.map(|(x, y)| pos2(x, y)).to_vec();
            painter.add(egui::Shape::line(line, Stroke::new(1.5, p.surface)));
        }
        painter.galley(at, f.word, p.surface);
        if lit == Some(f.which) {
            let ring = Stroke::new(1.0, p.ink_2);
            painter.rect_stroke(f.rect, 2.0, ring, StrokeKind::Outside);
        }
    }
}

/// A cursor's line at `x`, dashed in ink over the page's ground.
fn rule(painter: &egui::Painter, x: f32, y: Range<f32>, p: &Palette) {
    let line = [pos2(x, y.start), pos2(x, y.end)];
    painter.line_segment(line, Stroke::new(3.0, p.surface));
    let ink = Stroke::new(1.0, p.ink);
    painter.extend(egui::Shape::dashed_line(&line, ink, 5.0, 3.0));
}

const STEP: usize = 2;
const FROM: usize = 3;
const TO: usize = 4;
