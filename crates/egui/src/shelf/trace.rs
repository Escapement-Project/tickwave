//! The small trace beside each row: what one channel did around its item. All the rows of a list
//! share one stretch of time and one scale, the item at the same place in each, so that one row
//! compares with the next.
//!
//! Only the rows in sight are read, all of a frame's in one go on the viewer's own thread
//! (`Viewer::smalls`), and drawn with what draws the plot's rows. One not read yet has its room.

use std::collections::HashMap;
use std::ops::Range;

use egui::{Pos2, Rect, Shape, Stroke, StrokeKind, Ui, Vec2};
use escapement_tickwave_present::stretch::Stretch;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_value;
use escapement_tickwave_view::scale::{Rounded, ValueRange, rounded};
use escapement_tickwave_view::{Answer, ChannelInfo, ChannelKind, Resolution};

use super::Scene;
use super::rows::Rows;
use crate::draw::small_trace;
use crate::palette::Palette;
use crate::viewer::{Pending, Small, SmallAsk, Smalls, Value, Viewer};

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

/// The recording and the moves traces were read with (`Viewer::read_as`).
type Of = (u64, u64, Vec<(usize, i64)>);

/// The traces of the open list.
#[derive(Default)]
pub(super) struct Traces {
    /// The channel they are of.
    channel: Option<usize>,
    /// The recording they were read of, and the moves it was read with.
    of: Option<Of>,
    stretch: Option<Stretch>,
    /// The least and greatest value the channel takes, once read; None in it where it takes none.
    whole: Option<Option<(f64, f64)>>,
    /// That range rounded, as the channel's own row on the plot has it.
    scale: Option<Rounded>,
    read: HashMap<i64, Read>,
    /// What those drawn were drawn as.
    look: Option<Look>,
    /// In how many columns.
    columns: u32,
    /// The rows the frame draws, by where they start.
    sight: Vec<i64>,
    pending: Option<Pending<Smalls>>,
}

/// A trace that was read, and its shapes from `at`, the corner of its rect, once it was drawn.
pub(super) struct Read {
    small: Small,
    pub drawn: Option<(Pos2, Vec<Shape>)>,
}

/// How a trace is drawn, of whatever it is.
#[derive(Clone, PartialEq)]
pub(super) struct Look {
    size: Vec2,
    per_point: f32,
    scale: Option<Rounded>,
    palette: Palette,
}

impl Look {
    /// Has `look` be of a trace as large as `rect`. Whether it was another.
    pub fn takes(
        look: &mut Option<Self>,
        ui: &Ui,
        rect: Rect,
        (scale, p): (Option<Rounded>, &Palette),
    ) -> bool {
        let per_point = ui.ctx().pixels_per_point();
        let same = |l: &Self| {
            // Rows lie at places that round apart.
            (l.size - rect.size()).abs().max_elem() < 1e-2
                && (l.per_point, l.scale) == (per_point, scale)
                && l.palette == *p
        };
        if look.as_ref().is_some_and(same) {
            return false;
        }
        *look = Some(Self {
            size: rect.size(),
            per_point,
            scale,
            palette: p.clone(),
        });
        true
    }
}

impl Read {
    pub fn of(answer: Option<Answer>) -> Self {
        let small = Small {
            answer,
            value: None,
        };
        Self { small, drawn: None }
    }

    /// Its shapes in `rect`: those of the last frame, moved, where it moved by whole pixels.
    pub fn shapes(&mut self, ui: &Ui, rect: Rect, look: &Look, timebase: Ratio) -> Vec<Shape> {
        let Some(answer) = &self.small.answer else {
            return Vec::new();
        };
        let by = |from: Pos2| rect.min - from;
        let whole = |v: f32| (v * look.per_point - (v * look.per_point).round()).abs() < 1e-3;
        let stands = |from| whole(by(from).x) && whole(by(from).y);
        match &mut self.drawn {
            Some((from, shapes)) if stands(*from) => {
                if *from != rect.min {
                    (shapes.iter_mut()).for_each(|s| s.translate(by(*from)));
                    *from = rect.min;
                }
                shapes.clone()
            }
            drawn => {
                let of = (look.scale.map(|s| (s.lo, s.hi)), timebase);
                let shapes = small_trace(ui, rect, (answer, 0), of, &look.palette);
                drawn.insert((rect.min, shapes)).1.clone()
            }
        }
    }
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
        if Look::takes(&mut self.look, ui, rect, (self.scale, p)) {
            self.read.values_mut().for_each(|read| read.drawn = None);
        }
        self.sight.push(at.start);
        if let (Some(read), Some(look)) = (self.read.get_mut(&at.start), &self.look) {
            painter.extend(read.shapes(ui, rect, look, scene.timebase));
        }
    }

    /// What the channel was where the item that starts at `at` does.
    pub fn value(&self, at: i64, scene: &Scene<'_>) -> Option<String> {
        self.says(self.read.get(&at)?.small.value?, scene)
    }

    fn says(&self, value: Value, scene: &Scene<'_>) -> Option<String> {
        let channel = scene.facts.channels.get(self.channel?)?;
        match value {
            Value::Level(high) => Some(if high { "high" } else { "low" }.to_owned()),
            Value::Of(v) => valued(channel, v),
        }
    }

    /// The widest a value gets, so that none of them moves what is beside it.
    pub fn widest(&self, scene: &Scene<'_>) -> Vec<String> {
        let ends = (self.whole.flatten()).map(|(lo, hi)| [Value::Of(lo), Value::Of(hi)]);
        let ends = ends.unwrap_or([Value::Level(true), Value::Level(false)]);
        (ends.into_iter())
            .filter_map(|v| self.says(v, scene))
            .collect()
    }

    /// Takes in what `viewer` read, and asks it for the rows in sight that have none. Whether it
    /// waits for some.
    pub fn ask(&mut self, viewer: &Viewer) -> bool {
        let of = viewer.read_as();
        if self.of.as_ref() != Some(&of) {
            (self.of, self.whole, self.pending) = (Some(of), None, None);
            self.read.clear();
        }
        if let Some(read) = self.pending.as_ref().and_then(Pending::poll) {
            self.pending = None;
            if let Some(read) = read {
                self.whole.get_or_insert(read.whole);
                let rows = read.rows.into_iter();
                self.read
                    .extend(rows.map(|(at, small)| (at, Read { small, drawn: None })));
            }
        }
        let (Some(channel), Some(stretch)) = (self.channel, self.stretch) else {
            return false;
        };
        let rows: Vec<_> = (self.sight.iter())
            .filter(|at| !self.read.contains_key(at))
            .map(|&at| (at, stretch.around(at)))
            .collect();
        if rows.is_empty() || self.pending.is_some() {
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
pub(super) fn step(channel: &ChannelInfo) -> Option<f64> {
    channel.resolution.map(Resolution::step)
}

/// Value `v` of the analog `channel`, to the digits it carries.
pub(super) fn valued(channel: &ChannelInfo, v: f64) -> Option<String> {
    let digits = channel.significant.map(u32::from);
    format_value(v, step(channel), &channel.unit, digits)
}

/// The channel a list's traces are of until the reader chooses one: the first analog channel, else
/// the first wire that analysis `lane` reads, else the first there is.
pub(super) fn first(scene: &Scene<'_>, lane: Option<usize>) -> Option<usize> {
    let channels = &scene.facts.channels;
    let read = |c: &usize| channels[*c].unavailable.is_none();
    let analog = |c: &usize| !matches!(channels[*c].kind, ChannelKind::Digital);
    let wire = || {
        let (r, recipe) = scene.r.zip(scene.recipe)?;
        let root = r.lanes.get(lane?)?.root;
        let wires = crate::decode::wires(r, recipe, scene.facts, root);
        wires.into_iter().next()
    };
    (0..channels.len())
        .filter(read)
        .find(analog)
        .or_else(wire)
        .or_else(|| (0..channels.len()).find(read))
}
