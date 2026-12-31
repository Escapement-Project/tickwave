//! The small trace beside each row: what one channel did around its item. All the rows of a list
//! share one stretch of time and one scale, the item at the same place in each, so that one row
//! compares with the next.
//!
//! Only the rows in sight are read, all of a frame's in one go on the viewer's own thread
//! (`Viewer::smalls`), and drawn with what draws the plot's rows. One not read yet has its room.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use egui::{Rect, Stroke, StrokeKind, Ui};
use escapement_tickwave_present::stretch::Stretch;
use escapement_tickwave_view::scale::{Rounded, ValueRange, rounded};
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::{ChannelInfo, ChannelKind, Resolution};
use escapement_tickwave_words::tr;

use super::Scene;
use super::rows::Rows;
use super::table::{is_wire, widest_total};
use crate::small::{Look, Read};
use crate::viewer::{Pending, ReadAs, SmallAsk, Smalls, Value, Viewer, valued};

/// How wide a trace is, where its list has the room, and at most.
pub(super) const WIDE: f32 = 240.0;
pub(super) const WIDEST: f32 = 720.0;
/// It is a multiple of this wide, so that few of the widths a list is dragged through read them
/// anew.
pub(super) const STEP: f32 = 24.0;
/// The room over and under it in its row.
const PAD: f32 = 4.0;
/// With more traces read than this, those of the rows out of sight go before others are asked for.
const KEPT: usize = 512;

/// The traces of the open list.
#[derive(Default)]
pub(super) struct Traces {
    /// The channel they are of.
    channel: Option<usize>,
    /// What they were read as, and how the host shapes that.
    of: Option<ReadAs>,
    shape: Arc<[ChannelShape]>,
    stretch: Option<Stretch>,
    /// The least and greatest value the channel takes, once read; None in it where it takes none.
    whole: Option<Option<(f64, f64)>>,
    /// That range rounded, as the channel's own row on the plot has it.
    scale: Option<Rounded>,
    /// With each, what the channel was where its item starts.
    read: HashMap<i64, (Read, Option<Value>)>,
    /// What those drawn were drawn as.
    look: Option<Look>,
    /// In how many columns.
    columns: u32,
    /// The rows the frame draws, by where they start.
    sight: Vec<i64>,
    pending: Option<Pending<Smalls>>,
}

impl Traces {
    /// Takes the channel the traces are of, and what stretch they reach over, which `rows` settle
    /// once there are any.
    pub fn begin(
        &mut self,
        channel: Option<usize>,
        (rows, settled): (Option<&Rows<'_>>, Option<Stretch>),
        scene: &Scene<'_>,
    ) {
        if self.channel != channel {
            *self = Self {
                channel,
                stretch: self.stretch,
                ..Self::default()
            };
        }
        self.sight.clear();
        self.scale = self.whole.flatten().and_then(|(lo, hi)| {
            let channel = scene.facts.channels.get(channel?)?;
            rounded(ValueRange { lo, hi }, step(channel))
        });
        if self.stretch.is_some() {
            return;
        }
        let some = rows.filter(|rows| rows.len() > 0);
        self.stretch = settled.or_else(|| {
            let lengths = some?.lengths(0..100, scene);
            Some(Stretch::of(lengths, scene.length))
        });
    }

    /// Reads no more.
    pub fn let_go(&mut self) {
        self.sight.clear();
        self.pending = None;
    }

    /// The channel they are of.
    pub fn of(&self) -> Option<usize> {
        self.channel
    }

    /// Whether there is a channel to draw them of.
    pub fn scaled(&self, scene: &Scene<'_>) -> bool {
        self.channel.is_some_and(|c| c < scene.facts.channels.len())
    }

    /// Their stretch is settled again by the rows that come: for a list whose rows are others.
    pub fn settle_again(&mut self) {
        self.stretch = None;
        self.read.clear();
        self.pending = None;
    }

    /// The scale they share, where the channel has one.
    pub fn scale(&self) -> Option<Rounded> {
        self.scale
    }

    /// Draws the trace of the row whose item lies at `at`, in `rect`.
    fn draw(&mut self, ui: &Ui, rect: Rect, at: &Range<i64>, scene: &Scene<'_>) {
        let Some(stretch) = self.stretch else { return };
        let p = scene.p;
        let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
        painter.rect_filled(rect, 0.0, ui.visuals().panel_fill);
        // One to a pixel: more of them would lie over one another, and darken an even clock there.
        let columns = rect.width() * ui.ctx().pixels_per_point();
        let columns = columns.round().max(1.0) as u32;
        if self.columns != columns {
            (self.columns, self.pending) = (columns, None);
            self.read.clear();
        }
        let around = stretch.around(at.start);
        let per = rect.width() / (around.end - around.start).max(1) as f32;
        let x = |t: i64| rect.left() + (t - around.start) as f32 * per;
        let item = Rect::from_x_y_ranges(
            x(at.start)..=x(at.end).max(x(at.start) + 1.0),
            rect.y_range(),
        );
        painter.rect_filled(item, 0.0, p.wash);
        let scale = self.scale.map(|s| (s.lo, s.hi));
        if Look::takes(&mut self.look, ui, rect, (scale, p)) {
            (self.read.values_mut()).for_each(|(read, _)| read.drawn = None);
        }
        self.sight.push(at.start);
        if let (Some((read, _)), Some(look)) = (self.read.get_mut(&at.start), &self.look) {
            painter.extend(read.shapes(ui, rect, look, scene.timebase));
        }
    }

    /// What the channel was where the item that starts at `at` does.
    pub fn value(&self, at: i64, scene: &Scene<'_>) -> Option<String> {
        self.says(self.read.get(&at)?.1?, scene)
    }

    fn says(&self, value: Value, scene: &Scene<'_>) -> Option<String> {
        let channel = scene.facts.channels.get(self.channel?)?;
        match value {
            Value::Level(high) => Some(if high { tr!("high") } else { tr!("low") }.to_owned()),
            Value::Of(v) => valued(channel, v),
        }
    }

    /// The widest a figure beside them gets, whichever the reader chooses, so that none of them moves
    /// what is beside it.
    pub fn widest(&self, scene: &Scene<'_>) -> Vec<String> {
        let ends = (self.whole.flatten()).map(|(lo, hi)| [Value::Of(lo), Value::Of(hi)]);
        let ends = ends.unwrap_or([Value::Level(true), Value::Level(false)]);
        (ends.into_iter())
            .filter_map(|v| self.says(v, scene))
            .chain(self.widest_total(scene))
            .collect()
    }

    /// The widest that gets which an analog channel comes to over time.
    pub fn widest_total(&self, scene: &Scene<'_>) -> Option<String> {
        let channel = scene.facts.channels.get(self.channel?);
        let below = self.scale.is_none_or(|scale| scale.lo < 0.0);
        channel
            .filter(|c| !is_wire(c))
            .map(|c| widest_total(c, below))
    }

    /// Takes in what `viewer` read, and asks it for the rows in sight that have none. Whether it
    /// waits for some.
    pub fn ask(&mut self, viewer: &Viewer, shape: &[ChannelShape]) -> bool {
        let of = viewer.read_as();
        if self.of.as_ref() != Some(&of) || *self.shape != *shape {
            (self.of, self.whole, self.pending) = (Some(of), None, None);
            self.shape = shape.into();
            self.read.clear();
        }
        if let Some(read) = self.pending.as_ref().and_then(Pending::poll) {
            self.pending = None;
            if let Some(read) = read {
                self.whole = self.whole.or(read.whole);
                let rows = read.rows.into_iter();
                self.read
                    .extend(rows.map(|(at, small)| (at, (Read::of(small.answer), small.value))));
            }
        }
        let (Some(channel), Some(stretch)) = (self.channel, self.stretch) else {
            return false;
        };
        let rows: Vec<_> = (self.sight.iter())
            .filter(|at| !self.read.contains_key(at))
            .map(|&at| (at, stretch.around(at)))
            .collect();
        let whole = self.whole.is_none() && !self.sight.is_empty();
        if rows.is_empty() && !whole || self.pending.is_some() {
            return self.pending.is_some();
        }
        if self.read.len() > KEPT {
            self.read.retain(|at, _| self.sight.contains(at));
        }
        self.pending = Some(viewer.aside(SmallAsk {
            channel,
            whole: self.whole.is_none(),
            rows,
            columns: self.columns,
            shape: Arc::clone(&self.shape),
        }));
        true
    }
}

/// Draws in `rect` a row's traces, one over the other, of what lies at `at`.
pub(super) fn draw(
    ui: &Ui,
    rect: Rect,
    traces: &mut [Traces],
    (at, scene): (&Range<i64>, &Scene<'_>),
) {
    let rect = rect.shrink2(egui::vec2(0.0, PAD));
    let tall = rect.height() / traces.len().max(1) as f32;
    for (k, traces) in traces.iter_mut().enumerate() {
        let top = rect.top() + (k as f32 * tall).round();
        let bottom = rect.top() + ((k + 1) as f32 * tall).round();
        traces.draw(ui, rect.with_min_y(top).with_max_y(bottom), at, scene);
    }
    let edge = Stroke::new(1.0, scene.p.hair);
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
    painter.rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
}

/// The instrument's step of `channel`, where it has one.
pub(crate) fn step(channel: &ChannelInfo) -> Option<f64> {
    channel.resolution.map(Resolution::step)
}

/// The channel a list's traces are of until the reader chooses one: the first analog channel, else
/// the first wire that analysis `lane` reads but for its clock, else the first there is.
pub(super) fn first(scene: &Scene<'_>, lane: Option<usize>) -> Option<usize> {
    let channels = &scene.facts.channels;
    let read = |c: &usize| channels[*c].unavailable.is_none();
    let analog = |c: &usize| !matches!(channels[*c].kind, ChannelKind::Digital);
    let wire = || {
        let (r, recipe) = scene.r.zip(scene.recipe)?;
        let root = r.lanes.get(lane?)?.root;
        crate::decode::data_wire(r, recipe, scene.facts, root)
    };
    (0..channels.len())
        .filter(read)
        .find(analog)
        .or_else(wire)
        .or_else(|| (0..channels.len()).find(read))
}
