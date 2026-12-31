//! A whole recording in small, for a host that lists recordings.

use std::cmp::Ordering;
use std::sync::atomic::AtomicBool;

use egui::{Rangef, Rect, Shape, Ui};
use escapement_tickwave_view::columns::{DigitalColumns, Grid, State};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::scale::rounded;
use escapement_tickwave_view::shade::{self, Look};
use escapement_tickwave_view::{
    AnalogColumns, ChannelInfo, ChannelKind, Drawn, Error, Query, Recording, Resolution,
};

use crate::draw::small_columns;
use crate::palette::Palette;
use crate::viewer::finite_range;

/// The most channels it draws, how tall each stands at the most, and the room between two, in
/// points.
const LANES: usize = 6;
const TALLEST: f32 = 30.0;
const GAP: f32 = 4.0;
/// How wide a wire's line is of the columns it is read in, as `shade::looks` takes it: a host reads
/// about two for each point.
const LINE: f64 = 2.0;

/// Some channels of a recording under one another, each from the recording's first tick to its
/// last: how far each reaches in each column. It draws at any size without the recording, and a host
/// can keep it (`to_bytes`), so that listing recordings reads none.
#[derive(Clone, Debug)]
pub struct SmallRecording {
    /// As many columns in each.
    lanes: Vec<Vec<Column>>,
    drawn: Option<(Rect, f32, Palette, Vec<Shape>)>,
}

/// How far down its lane a column starts and ends, 255 the lane's foot, and how much ink it takes: 0
/// where the channel has no data.
type Column = [u8; 3];

const NOTHING: Column = [0, 0, 0];
const HIGH: Column = [0, 0, u8::MAX];
const LOW: Column = [u8::MAX, u8::MAX, u8::MAX];

impl SmallRecording {
    /// Reads the first channels of `recording` in `columns` columns, about two for each point it will
    /// be wide. None where no channel of it can be read.
    pub fn read(
        recording: &Recording,
        columns: u16,
        cancel: &AtomicBool,
    ) -> Result<Option<Self>, Error> {
        let all: Vec<usize> = (0..recording.channels().len()).collect();
        Self::of(recording, &all, columns, cancel)
    }

    /// As `read`, but of these `channels`, by their places in the recording and in this order: the
    /// first six that can be read.
    pub fn of(
        recording: &Recording,
        channels: &[usize],
        columns: u16,
        cancel: &AtomicBool,
    ) -> Result<Option<Self>, Error> {
        let whole = 0..recording.length();
        let mut query = Query::new(whole.clone(), columns.into());
        for &c in channels {
            let channel = recording.channels().get(c);
            let reads = channel.is_some_and(|c| c.kind != ChannelKind::Unavailable);
            if reads && !query.channels.contains(&c) && query.channels.len() < LANES {
                query.channels.push(c);
            }
        }
        if query.channels.is_empty() || columns == 0 || whole.is_empty() {
            return Ok(None);
        }
        let answer = recording.query(&query, cancel)?;
        let ks = answer.grid.columns_over(whole.start, whole.end);
        let lane = |(drawn, &c): (&Drawn, &usize)| {
            let mut lane = match drawn {
                Drawn::Analog { columns, .. } => analog(columns, &recording.channels()[c]),
                Drawn::Digital { columns, .. } => {
                    digital(columns, &answer.grid, recording.timebase())
                }
                _ => Vec::new(),
            };
            lane.resize(answer.grid.count, NOTHING);
            lane[ks.clone()].to_vec()
        };
        let lanes = answer.channels.iter().zip(&query.channels).map(lane);
        Ok(Some(Self {
            lanes: lanes.collect(),
            drawn: None,
        }))
    }

    /// Draws it across `rect`, its lanes in the middle where that is taller than they get.
    pub fn paint(&mut self, ui: &Ui, rect: Rect, p: &Palette) {
        let per_point = ui.ctx().pixels_per_point();
        let same = |(at, density, palette, _): &&(Rect, f32, Palette, Vec<Shape>)| {
            (*at, *density) == (rect, per_point) && palette == p
        };
        let shapes = match self.drawn.as_ref().filter(same) {
            Some((.., shapes)) => shapes.clone(),
            None => {
                let shapes = self.shapes(ui, rect, p);
                self.drawn = Some((rect, per_point, p.clone(), shapes.clone()));
                shapes
            }
        };
        ui.painter().extend(shapes);
    }

    fn shapes(&self, ui: &Ui, rect: Rect, p: &Palette) -> Vec<Shape> {
        let count = self.lanes.len() as f32;
        let each = (TALLEST + GAP).min((rect.height() + GAP) / count);
        let top = rect.center().y - (each * count - GAP) / 2.0;
        let lane = |(i, lane): (usize, &Vec<Column>)| {
            let foot = top + (i + 1) as f32 * each - GAP;
            // Half a line stands over and under what it is drawn along.
            let y = Rangef::new(top + i as f32 * each, foot).shrink(p.line_weight / 2.0);
            let x = |k: usize| rect.left() + rect.width() * k as f32 / lane.len() as f32;
            let down = |of: u8| y.min + y.span() * f32::from(of) / 255.0;
            let columns = lane.iter().enumerate().filter(|(_, c)| **c != NOTHING);
            let columns = columns.map(|(k, &[from, to, ink])| {
                let at = Rect::from_x_y_ranges(x(k)..=x(k + 1), down(from)..=down(to));
                (at, f32::from(ink) / 255.0)
            });
            small_columns(ui, &columns.collect::<Vec<_>>(), p)
        };
        self.lanes.iter().enumerate().filter_map(lane).collect()
    }

    /// It in bytes, for `from_bytes`.
    pub fn to_bytes(&self) -> Vec<u8> {
        let columns = self.lanes[0].len() as u16;
        let mut bytes = vec![self.lanes.len() as u8];
        bytes.extend(columns.to_le_bytes());
        bytes.extend(self.lanes.iter().flatten().flatten());
        bytes
    }

    /// What `to_bytes` gave. None for any other bytes.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (&[lanes, a, b], rest) = bytes.split_first_chunk()?;
        let (lanes, columns) = (usize::from(lanes), usize::from(u16::from_le_bytes([a, b])));
        let (rest, []) = rest.as_chunks() else {
            return None;
        };
        let holds = lanes > 0 && columns > 0 && rest.len() == lanes * columns;
        holds.then(|| Self {
            lanes: rest.chunks(columns).map(<[Column]>::to_vec).collect(),
            drawn: None,
        })
    }
}

/// An analog channel's columns, from the top of its rounded range to its foot. Where it has fewer
/// samples than columns, those between two have the line from one to the other, but not where these
/// stand further apart than the others do.
fn analog(columns: &AnalogColumns, channel: &ChannelInfo) -> Vec<Column> {
    let step = channel.resolution.map(Resolution::step);
    let Some(range) = finite_range(columns).and_then(|r| rounded(r, step)) else {
        return Vec::new();
    };
    let down = |v: f64| ((range.hi - v) / (range.hi - range.lo) * 255.0).round() as u8;
    let of = |(&min, &max): (&f64, &f64)| match min <= max {
        true => [down(max), down(min), u8::MAX],
        false => NOTHING,
    };
    let mut lane: Vec<Column> = columns.min.iter().zip(&columns.max).map(of).collect();
    let full: Vec<usize> = (0..lane.len()).filter(|&k| lane[k] != NOTHING).collect();
    let apart = full.array_windows().map(|[a, b]| b - a).min().unwrap_or(0);
    for &[a, b] in full.array_windows() {
        if b - a > apart + 1 || columns.pale[a..=b].contains(&true) {
            continue;
        }
        let ([_, from, _], [_, to, _]) = (lane[a], lane[b]);
        let at = |k: usize| {
            let along = (k - a) as f32 / (b - a) as f32;
            (f32::from(from) + (f32::from(to) - f32::from(from)) * along).round() as u8
        };
        for (k, column) in (a + 1..).zip(&mut lane[a + 1..b]) {
            let (here, next) = (at(k), at(k + 1));
            *column = [here.min(next), here.max(next), u8::MAX];
        }
    }
    lane
}

/// A wire's columns: its levels, a stroke where it changes, and a paler block where it does so more
/// often than a column shows.
fn digital(columns: &DigitalColumns, grid: &Grid, timebase: Ratio) -> Vec<Column> {
    let looks = shade::looks(columns, 0..grid.count, LINE, grid.per, timebase);
    let whole = |ink: f64| [0, u8::MAX, (ink * 255.0).round() as u8];
    let level = |k: usize| match columns.state.get(k) {
        Some(State::High) => HIGH,
        Some(State::Low) => LOW,
        _ => NOTHING,
    };
    let mut lane = Vec::with_capacity(grid.count);
    while let Some(&look) = looks.get(lane.len()) {
        let k = lane.len();
        match look {
            Look::Pulse { alpha, at } => {
                // One stroke over several columns, which the line comes to and leaves level.
                let to = (k..looks.len()).take_while(|&j| looks[j] == look).count() + k;
                let (before, after) = (lane.last().copied().unwrap_or(NOTHING), level(to));
                lane.extend((k..to).map(|j| match j.cmp(&(at as usize)) {
                    Ordering::Less => before,
                    Ordering::Equal => whole(alpha),
                    Ordering::Greater => after,
                }));
            }
            Look::Stroke(ink) | Look::Shade { band: ink, .. } => lane.push(whole(ink)),
            Look::Held(ink) => {
                let [from, to, _] = level(k);
                lane.push([from, to, whole(ink)[2]]);
            }
            Look::Flat => lane.push(level(k)),
        }
    }
    lane
}
