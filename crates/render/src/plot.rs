//! A window drawn as the web view draws it (web/src/render/plot.ts): a row a channel with its
//! name in the column left of the plot, and the time axis under the rows. Positions are the web
//! view's: its CSS pixels times the scale, and a row's trace in device pixels, column for column,
//! as the canvas draws it at that device pixel ratio.

use std::ops::Range;

use escapement_tickwave_view::axis::time_axis;
use escapement_tickwave_view::columns::{DigitalColumns, State};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::shade::{self, Look};

use crate::scene::{Item, Paint};
use crate::text::{Face, Text, fit_name};

/// The names' size, `labelPx`, and the axis labels', `AXIS_PX`, in CSS px.
pub(crate) const LABEL_PX: f64 = 12.0;
pub(crate) const AXIS_PX: f64 = 11.0;
/// A digital row's height in a view, its levels this far inside it (`valueY`'s 6 px).
pub(crate) const ROW: f64 = 28.0;
pub(crate) const LEVEL_INSET: f64 = 6.0;
const AXIS_HEIGHT: f64 = 24.0;
const RIGHT_PAD: f64 = 10.0;
/// Between a lane of notes and the row it lies over.
pub(crate) const LANE_GAP: f64 = 2.0;
/// Between axis labels, as the web's `timeAxis` keeps them.
const AXIS_GAP: f64 = 16.0;
/// The traces' line where the page sets no `--tickwave-line-weight`, in CSS px.
pub(crate) const LINE_WEIGHT: f64 = 1.5;
/// The wash over a lost span: ink at this opacity (`--wash`).
pub(crate) const WASH: f64 = 0.12;
/// What the row of a channel this version can't read says.
pub(crate) const UNAVAILABLE: &str = "unavailable to this version";
/// The opacities a trace fills at, in steps of 1 / SHADES (web/src/render/trace.ts).
const SHADES: f64 = 64.0;

/// Where the plot's parts sit, in CSS px: the plot from `left` to `right`, each row's top and
/// height, each decoded track's under them, the axis band from `axis_top`, and the whole `height`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layout {
    pub width: f64,
    pub left: f64,
    pub right: f64,
    pub rows: Vec<(f64, f64)>,
    pub tracks: Vec<(f64, f64)>,
    pub axis_top: f64,
    pub height: f64,
}

/// The most of a figure's width its names column takes: the plot stays the larger part, wide enough
/// at a paper's column for more than one time on its axis.
const NAMES: f64 = 0.4;

/// The layout at `width` of rows each `(above, height)`, the room above it and its own, `head` px
/// kept over the first, and under them decoded tracks `tracks` high, their names column as wide as
/// the `gutter` they need, up to `NAMES` of the width: plot.ts's `resize` with no heads, but for that
/// limit, which a view has at 30 %. What draws over the first row is two px under the top.
pub(crate) fn layout(
    width: f64,
    gutter: f64,
    head: f64,
    rows: &[(f64, f64)],
    tracks: &[f64],
) -> Layout {
    let left = (gutter + 14.0)
        .max(40.0)
        .min((width * NAMES).max(40.0))
        .ceil();
    let mut top = 2.0 + if head > 0.0 { head } else { 4.0 };
    let rows = (rows.iter())
        .map(|&(above, height)| {
            top += above;
            let row = (top, height);
            top += height;
            row
        })
        .collect();
    if !tracks.is_empty() {
        top += crate::decoded::TRACKS_GAP;
    }
    let tracks = (tracks.iter())
        .map(|&height| {
            let track = (top, height);
            top += height;
            track
        })
        .collect();
    let axis_top = top + 2.0;
    Layout {
        width,
        left,
        right: (left + 1.0).max(width - RIGHT_PAD),
        rows,
        tracks,
        axis_top,
        height: (axis_top + AXIS_HEIGHT).ceil(),
    }
}

/// The plot's view of the window: where a tick lands, in CSS px.
pub(crate) struct View<'a> {
    pub layout: &'a Layout,
    pub window: &'a Range<i64>,
}

impl View<'_> {
    pub fn x(&self, tick: f64) -> f64 {
        let l = self.layout;
        let w = self.window;
        l.left + (tick - w.start as f64) / (w.end - w.start) as f64 * (l.right - l.left)
    }

    /// Where `ticks` lies across the plot, in CSS px: cut to the plot, so its left can pass its
    /// right where none of it shows.
    pub fn clipped(&self, ticks: &Range<i64>) -> (f64, f64) {
        let l = self.layout;
        let (a, b) = (self.x(ticks.start as f64), self.x(ticks.end as f64));
        (l.left.max(a), l.right.min(b))
    }

    /// Where `ticks` lies within `x`, CSS px from `clipped`, in device px at scale `s`, each end
    /// on a device px; None where nothing of it is left.
    pub fn across(&self, x: (f64, f64), ticks: &Range<i64>, s: f64) -> Option<(f64, f64)> {
        let a = (x.0.max(self.x(ticks.start as f64)) * s).round();
        let b = (x.1.min(self.x(ticks.end as f64)) * s).round();
        (b > a).then_some((a, b))
    }
}

/// The name of a row, as plot.ts's `#drawRow` writes it: left of the plot, in the row's middle,
/// fitted to the room there.
pub(crate) fn name(
    text: &Text,
    l: &Layout,
    row: (f64, f64),
    name: &str,
    s: f64,
    out: &mut Vec<Item>,
) {
    name_in(text, l.left - 10.0, row, name, s, out);
}

/// `name`, fitted to `room` CSS px, of a row `height` tall.
pub(crate) fn name_in(
    text: &Text,
    room: f64,
    (top, height): (f64, f64),
    name: &str,
    s: f64,
    out: &mut Vec<Item>,
) {
    let measure = |t: &str| f64::from(text.width(Face::Text500, LABEL_PX as f32, t));
    let Some(shown) = fit_name(name, room as f32, |t| measure(t) as f32) else {
        return;
    };
    text.draw(Face::Text500, &shown);
    out.push(Item::Text {
        x: 6.0 * s,
        y: (top + height / 2.0 + 4.0) * s,
        face: Face::Text500,
        size: LABEL_PX * s,
        paint: Paint::Role("ink-2"),
        squeeze: (measure(&shown) > room).then_some(room * s),
        text: shown,
    });
}

/// What a row of a channel this version can't read says, where its trace would be.
pub(crate) fn unavailable(text: &Text, l: &Layout, top: f64, s: f64, out: &mut Vec<Item>) {
    let room = l.right - l.left - 12.0;
    let width = f64::from(text.width(Face::Text500, LABEL_PX as f32, UNAVAILABLE));
    text.draw(Face::Text500, UNAVAILABLE);
    out.push(Item::Text {
        x: (l.left + 6.0) * s,
        y: (top + ROW / 2.0 + 4.0) * s,
        face: Face::Text500,
        size: LABEL_PX * s,
        paint: Paint::Role("ink-2"),
        squeeze: (width > room).then_some(room * s),
        text: UNAVAILABLE.to_owned(),
    });
}

/// A digital channel's row, from `cols` on a grid of a column a device pixel across the plot,
/// `per` ticks each: its trace, clipped to the channel's `known` spans, and its `gaps` washed.
#[expect(
    clippy::too_many_arguments,
    reason = "a row's place, its columns, spans and gaps, and the list it adds to"
)]
pub(crate) fn lane(
    v: &View,
    top: f64,
    cols: &DigitalColumns,
    per: f64,
    timebase: Ratio,
    known: &[Range<i64>],
    extent: Range<i64>,
    gaps: &[Range<i64>],
    s: f64,
    out: &mut Vec<Item>,
) {
    let l = v.layout;
    let (x0, x1) = v.clipped(&extent);
    if x1 > x0 {
        let lw = (LINE_WEIGHT * s).round().max(1.0);
        let snap = |y: f64| match lw as i64 % 2 {
            1 => y.floor() + 0.5,
            _ => y.round(),
        };
        let band = Band {
            left: (l.left * s).round(),
            high: snap((top + LEVEL_INSET) * s),
            low: snap((top + ROW - LEVEL_INSET) * s),
            lw,
        };
        let count = cols.state.len();
        let looks = shade::looks(cols, 0..count, lw, per, timebase);
        let mut line = Pen::default();
        let fills = trace(cols, &looks, &band, &mut line);
        let rects: Vec<(f64, f64, f64, f64)> = (known.iter())
            .filter_map(|k| v.across((x0, x1), k, s))
            .map(|(a, b)| (a, top * s, b - a, ROW * s))
            .collect();
        let mut drawn = Vec::new();
        if let Some(fills) = fills {
            let h = lw / 2.0;
            let layers = [
                (band.high + h, band.low - band.high - lw, &fills.band),
                (band.high - h, lw, &fills.high),
                (band.low - h, lw, &fills.low),
            ];
            for (y, depth, alpha) in layers {
                if depth > 0.0 && alpha.iter().any(|&a| a > 0) {
                    drawn.push(Item::Strip {
                        left: band.left,
                        y,
                        depth,
                        alpha: alpha.clone(),
                        paint: Paint::Trace,
                    });
                }
            }
        }
        drawn.push(Item::Path {
            runs: line.runs,
            width: lw,
            paint: Paint::Trace,
            dash: None,
        });
        if !rects.is_empty() {
            out.push(Item::Clip {
                rects,
                items: drawn,
            });
        }
    }
    // Where the level wasn't known, inside the channel's extent.
    for g in gaps {
        let a = x0.max(v.x(g.start as f64));
        let b = x1.min(v.x(g.end as f64));
        if b > a {
            out.push(Item::Rect {
                x: a * s,
                y: top * s,
                w: (b - a).max(1.0) * s,
                h: ROW * s,
                paint: Paint::Role("ink"),
                alpha: WASH,
            });
        }
    }
}

/// Where a trace sits, in device px: column 0 at `left`, the high level at `high`, the low at
/// `low`, its line `lw` wide.
struct Band {
    left: f64,
    high: f64,
    low: f64,
    lw: f64,
}

/// A trace's line as runs of points.
#[derive(Default)]
struct Pen {
    runs: Vec<Vec<(f64, f64)>>,
}

impl Pen {
    fn move_to(&mut self, x: f64, y: f64) {
        self.runs.push(vec![(x, y)]);
    }

    fn line_to(&mut self, x: f64, y: f64) {
        match self.runs.last_mut() {
            Some(run) => run.push((x, y)),
            None => self.runs.push(vec![(x, y)]),
        }
    }
}

/// Each column's fill opacity from 0 to 255: the band between the levels and each level's rail.
struct Fills {
    band: Vec<u8>,
    high: Vec<u8>,
    low: Vec<u8>,
}

impl Fills {
    fn new(count: usize) -> Self {
        Self {
            band: vec![0; count],
            high: vec![0; count],
            low: vec![0; count],
        }
    }
}

/// `alpha` in steps of 1 / SHADES; at least one step for any opacity above none.
fn shade_step(alpha: f64) -> f64 {
    #[expect(
        clippy::neg_cmp_op_on_partial_ord,
        reason = "not `alpha <= 0.0`: a NaN is none"
    )]
    if !(alpha > 0.0) {
        return 0.0;
    }
    (alpha * SHADES).round().clamp(1.0, SHADES)
}

fn alpha_of(q: f64) -> u8 {
    (255.0 * q / SHADES).round() as u8
}

/// A digital row's trace from its columns and their looks, in device px: trace.ts's
/// `digitalTrace`, line for line. Flat columns and edges at full ink are the line; an edge the
/// model fades and a pulse are a rectangle across the band a line's width wide at its opacity, an
/// edge where it sits and a pulse at its centre; a run's columns are its band and rails. The fills
/// come back, None where there are none.
fn trace(cols: &DigitalColumns, looks: &[Look], band: &Band, line: &mut Pen) -> Option<Fills> {
    let Band {
        left,
        high: y_h,
        low: y_l,
        lw,
    } = *band;
    let h = lw / 2.0;
    let count = cols.state.len();
    let mut fills: Option<Fills> = None;
    // A stroke across the band at `x`, at step `q`: strokes never share a column.
    let stroke = |fills: &mut Option<Fills>, x: f64, q: f64| {
        if q == 0.0 {
            return;
        }
        let f = fills.get_or_insert_with(|| Fills::new(count));
        let (x0, x1) = (x - h - left, x + h - left);
        let c0 = x0.floor().max(0.0) as usize;
        let c1 = (x1.ceil().max(0.0) as usize).min(count);
        for c in c0..c1 {
            let cover = (x1.min(c as f64 + 1.0) - x0.max(c as f64)).max(0.0);
            let a = (255.0 * q * cover / SHADES).round().clamp(0.0, 255.0) as u8;
            let m = f.band[c].max(a);
            (f.band[c], f.high[c], f.low[c]) = (m, m, m);
        }
    };
    // The level the line is at, None where it is lifted, and where a horizontal along it ends
    // that the line hasn't been given yet.
    let mut pen: Option<f64> = None;
    let mut to: Option<f64> = None;
    let flush = |line: &mut Pen, pen: Option<f64>, to: &mut Option<f64>| {
        if let (Some(x), Some(y)) = (to.take(), pen) {
            line.line_to(x, y);
        }
    };
    let along =
        |line: &mut Pen, pen: &mut Option<f64>, to: &mut Option<f64>, x0: f64, x1: f64, y: f64| {
            if *pen != Some(y) {
                if let (Some(x), Some(py)) = (to.take(), *pen) {
                    line.line_to(x, py);
                }
                line.move_to(x0, y);
            }
            (*pen, *to) = (Some(y), Some(x1));
        };
    let mut c = 0;
    while c < count {
        let x = left + c as f64;
        let st = cols.state[c];
        match looks[c] {
            Look::Shade {
                band: b,
                high: hi,
                low: lo,
            } => {
                let f = fills.get_or_insert_with(|| Fills::new(count));
                f.band[c] = alpha_of(shade_step(b));
                f.high[c] = alpha_of(shade_step(hi));
                f.low[c] = alpha_of(shade_step(lo));
                flush(line, pen, &mut to);
                pen = None;
                c += 1;
                continue;
            }
            _ if st == State::None => {
                flush(line, pen, &mut to);
                pen = None;
                c += 1;
                continue;
            }
            Look::Held(a) => {
                let f = fills.get_or_insert_with(|| Fills::new(count));
                let rail = if st == State::High {
                    &mut f.high
                } else {
                    &mut f.low
                };
                rail[c] = alpha_of(shade_step(a));
                flush(line, pen, &mut to);
                pen = None;
                c += 1;
                continue;
            }
            _ if st == State::Low || st == State::High => {
                let y = if st == State::High { y_h } else { y_l };
                along(line, &mut pen, &mut to, x, x + 1.0, y);
                c += 1;
                continue;
            }
            Look::Pulse { alpha, at } => {
                // As a lone edge: in at the level before its first column to its centre, a
                // stroke across the band, and out at the level after its last column.
                let mid = left + at;
                let mut last = c;
                while last + 1 < count
                    && matches!(looks[last + 1], Look::Pulse { at: a, .. } if a == at)
                {
                    last += 1;
                }
                let before = match st {
                    State::Rise => Some(y_l),
                    State::Fall => Some(y_h),
                    _ => pen,
                };
                if let Some(y) = before {
                    along(line, &mut pen, &mut to, x, mid, y);
                }
                stroke(&mut fills, mid, shade_step(alpha));
                let next = cols.state.get(last + 1).copied();
                let after = match (cols.state[last], next) {
                    (State::Rise, _) => Some(y_h),
                    (State::Fall, _) => Some(y_l),
                    (_, Some(State::High | State::Fall)) => Some(y_h),
                    (_, Some(State::Low | State::Rise)) => Some(y_l),
                    _ => before,
                };
                flush(line, pen, &mut to);
                pen = None;
                if let Some(y) = after {
                    along(line, &mut pen, &mut to, mid, left + last as f64 + 1.0, y);
                }
                c = last + 1;
                continue;
            }
            _ => {}
        }
        let q = match looks[c] {
            Look::Stroke(a) => shade_step(a),
            _ => SHADES,
        };
        let (ya, yb) = if st == State::Rise {
            (y_l, y_h)
        } else {
            (y_h, y_l)
        };
        let ex = x + cols.at[c];
        along(line, &mut pen, &mut to, x, ex, ya);
        flush(line, pen, &mut to);
        if q >= SHADES {
            line.line_to(ex, yb);
        } else {
            // Its levels at full ink, the edge itself at the opacity the model gives it.
            stroke(&mut fills, ex, q);
            line.move_to(ex, yb);
        }
        (pen, to) = (Some(yb), Some(x + 1.0));
        c += 1;
    }
    flush(line, pen, &mut to);
    fills
}

/// The time axis under the rows, as plot.ts's `#drawAxis` draws it with no selection or flags: a
/// hairline along its top, a tick at each mark and the mark's label centred under it.
pub(crate) fn axis(text: &Text, v: &View, timebase: Ratio, s: f64, out: &mut Vec<Item>) {
    let l = v.layout;
    let w = v.window;
    let measure = |t: &str| text.width(Face::Text400, AXIS_PX as f32, t);
    let axis = time_axis(
        w.start as f64,
        w.end as f64,
        l.right - l.left,
        timebase,
        measure,
        AXIS_GAP,
    );
    let y = l.axis_top + 0.5;
    out.push(Item::Path {
        runs: vec![vec![(l.left * s, y * s), (l.right * s, y * s)]],
        width: s,
        paint: Paint::Role("hair"),
        dash: None,
    });
    let ticks: Vec<Vec<(f64, f64)>> = (axis.ticks.iter())
        .map(|t| {
            let x = ((l.left + t.x).round() + 0.5) * s;
            vec![(x, l.axis_top * s), (x, (l.axis_top + 4.0) * s)]
        })
        .collect();
    if !ticks.is_empty() {
        out.push(Item::Path {
            runs: ticks,
            width: s,
            paint: Paint::Role("ink-2"),
            dash: None,
        });
    }
    for t in &axis.ticks {
        text.draw(Face::Text400, &t.label);
        out.push(Item::Text {
            x: (l.left + t.x - f64::from(t.width) / 2.0) * s,
            y: (l.axis_top + 16.0) * s,
            face: Face::Text400,
            size: AXIS_PX * s,
            paint: Paint::Role("ink-2"),
            text: t.label.clone(),
            squeeze: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plot_starts_past_the_widest_name_and_no_further_than_two_fifths_of_the_width() {
        let two = [(0.0, ROW), (0.0, ROW)];
        assert_eq!(layout(960.0, 40.0, 0.0, &two, &[]).left, 54.0);
        assert_eq!(layout(960.0, 10.0, 0.0, &two, &[]).left, 40.0);
        assert_eq!(layout(200.0, 100.0, 0.0, &two, &[]).left, 80.0);
        let l = layout(960.0, 40.0, 0.0, &two, &[]);
        assert_eq!(
            (l.right, l.rows[0].0, l.axis_top, l.height),
            (950.0, 6.0, 64.0, 88.0)
        );
    }

    #[test]
    fn rows_stack_at_their_own_heights_with_the_room_above_each() {
        // A lane, then an analog row with room above it for its top mark.
        let l = layout(960.0, 40.0, 0.0, &[(0.0, 28.0), (8.0, 72.0)], &[]);
        assert_eq!(l.rows, vec![(6.0, 28.0), (42.0, 72.0)]);
        assert_eq!((l.axis_top, l.height), (116.0, 140.0));
    }

    #[test]
    fn decoded_tracks_stack_under_the_rows_four_px_below_them() {
        // A lane ending at 34, then tracks of two lanes and one lane with its parts row.
        let l = layout(960.0, 40.0, 0.0, &[(0.0, 28.0)], &[48.0, 48.0]);
        assert_eq!(l.tracks, vec![(38.0, 48.0), (86.0, 48.0)]);
        assert_eq!((l.axis_top, l.height), (136.0, 160.0));
    }

    #[test]
    fn what_draws_over_the_first_row_sits_two_px_under_the_top() {
        // A lane of three sub-lanes of 18 px and 4 px about them, and the gap under it: 60 px,
        // from 2, the row from 62.
        let l = layout(960.0, 40.0, 58.0 + LANE_GAP, &[(0.0, 28.0)], &[]);
        assert_eq!(l.rows, vec![(62.0, 28.0)]);
        assert_eq!((l.axis_top, l.height), (92.0, 116.0));
    }

    #[test]
    fn a_lone_edge_is_a_line_through_its_place() {
        // Low, then a rise a quarter into column 1, then high.
        let cols = DigitalColumns {
            state: vec![State::Low, State::Rise, State::High],
            at: vec![0.0, 0.25, 0.0],
            edges: vec![0.0, 1.0, 0.0],
            high: vec![0.0, 0.75, 1.0],
            known: vec![1.0, 1.0, 1.0],
        };
        let looks = vec![Look::Flat, Look::Stroke(1.0), Look::Flat];
        let band = Band {
            left: 10.0,
            high: 4.0,
            low: 20.0,
            lw: 3.0,
        };
        let mut pen = Pen::default();
        assert!(trace(&cols, &looks, &band, &mut pen).is_none());
        assert_eq!(
            pen.runs,
            vec![vec![(10.0, 20.0), (11.25, 20.0), (11.25, 4.0), (13.0, 4.0)]]
        );
    }
}
