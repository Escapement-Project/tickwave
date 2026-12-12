//! The annotation lane: which annotations it takes, in what order and with what text, where each
//! note lies across the plot, and the span a view shows an annotation over. A port of the web
//! viewer's `render/notes.ts` and the lane's parts of `annotations.ts`.
//!
//! Spans are brackets and points are ticks. Brackets take sub-lanes first, in order of start, so a
//! long label never pushes a later bracket out. Then each label goes in the room its sub-lane leaves
//! around its bracket: whole if it fits, cut with an ellipsis if not, and left off when fewer than
//! six characters would show. A bracket with no free sub-lane is not laid out.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::ops::Range;

use escapement_tickwave_format::annotations::Annotation;

/// A label cut to fewer characters than this is left off.
const LEAST: usize = 6;
const ELLIPSIS: char = '…';

/// A note the lane lays out: its span in ticks, a point's end None; its text; and for an alias of
/// a decoded item, the anchor where it takes its sub-lane and its label, as a point there, whatever
/// its span. Its bracket is still laid out over its span.
#[derive(Clone, Copy, Debug)]
pub struct NoteIn<'a> {
    pub start: i64,
    pub end: Option<i64>,
    pub text: &'a str,
    pub at: Option<i64>,
}

/// Where a note lies in the lane, in the units `x_at` gives.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct NoteOut {
    /// Its place among the notes given.
    pub note: usize,
    pub lane: usize,
    /// The bracket, held to the plot; `x0 == x1` for a point.
    pub x0: f64,
    pub x1: f64,
    pub point: bool,
    /// The text as laid out, whole or cut with an ellipsis; None where it is left off.
    pub label: Option<String>,
    /// The label's left edge.
    pub label_x: f64,
    /// What the note takes in its sub-lane: bracket and label.
    pub left: f64,
    pub right: f64,
}

/// A note laid into a sub-lane, before its label is.
pub(crate) struct Placed {
    /// Its place among the notes given.
    pub note: usize,
    pub lane: usize,
    x0: f64,
    x1: f64,
    point: bool,
    anchor: Option<f64>,
}

impl Placed {
    /// Where it starts in its sub-lane: at an anchor or a point, two units before it.
    pub(crate) fn start(&self) -> f64 {
        match self.anchor {
            Some(x) => x - 2.0,
            None if self.point => self.x0 - 2.0,
            None => self.x0,
        }
    }

    fn end(&self) -> f64 {
        match self.anchor {
            Some(x) => x + 2.0,
            None if self.point => self.x0 + 2.0,
            None => self.x1,
        }
    }
}

/// Lays `notes`, given in the lane's order (`by_time`), into `lanes` sub-lanes across `plot`, each
/// tick at `x_at` of it, labels `measure`d and kept `gap` apart. A note wholly outside the plot is
/// left out; of the free sub-lanes, a bracket takes the one free longest, so the labels to come
/// get the most room. A point's label sits to its right, or to its left where there is no room
/// there, else cut on its right; a span's is centred over it where its room allows. In order of
/// sub-lane, then of the notes in each.
pub fn layout(
    notes: &[NoteIn<'_>],
    x_at: impl Fn(i64) -> f64,
    plot: Range<f64>,
    lanes: usize,
    mut measure: impl FnMut(&str) -> f64,
    gap: f64,
) -> Vec<NoteOut> {
    let (left, right) = (plot.start, plot.end);
    let placed = place(notes, x_at, plot, lanes);
    let mut out = Vec::with_capacity(placed.len());
    for lane in 0..lanes {
        let row: Vec<&Placed> = placed.iter().filter(|p| p.lane == lane).collect();
        let mut used = left - gap;
        for (i, p) in row.iter().enumerate() {
            let next = row.get(i + 1).map_or(right + gap, |q| q.start());
            let (lo, hi) = ((used + gap).max(left), (next - gap).min(right));
            let x = p.anchor.unwrap_or(p.x0);
            let text = notes[p.note].text;
            let mut label = None;
            let mut label_x = x;
            if !text.is_empty() {
                let room = hi - x - 4.0;
                if p.point || p.anchor.is_some() {
                    // Where no width fits either side, and no cut fits the right, nothing is
                    // measured.
                    if room >= 0.0 || x + 4.0 <= hi || x - 4.0 >= lo {
                        let w = measure(text);
                        if x + 4.0 + w <= hi {
                            (label, label_x) = (Some(text.to_owned()), x + 4.0);
                        } else if x - 4.0 - w >= lo {
                            (label, label_x) = (Some(text.to_owned()), x - 4.0 - w);
                        } else if let Some(cut) = elide(text, room, &mut measure) {
                            (label, label_x) = (Some(cut), x + 4.0);
                        }
                    }
                } else if let Some(cut) = elide(text, hi - lo, &mut measure) {
                    let w = measure(&cut);
                    let centre = (p.x0 + p.x1) / 2.0;
                    label_x = (centre - w / 2.0).max(lo).min(hi - w);
                    label = Some(cut);
                }
            }
            let (l, r) = match &label {
                Some(cut) => {
                    let w = measure(cut);
                    (p.start().min(label_x), p.end().max(label_x + w))
                }
                None => (p.start(), p.end()),
            };
            used = r;
            out.push(NoteOut {
                note: p.note,
                lane,
                x0: p.x0,
                x1: p.x1,
                point: p.point,
                label,
                label_x,
                left: l,
                right: r,
            });
        }
    }
    out
}

/// Where tick `t` lies across a lane `width` units wide over `window`: the scale a query's page of
/// notes is placed at (`NoteLane`). A host that lays the page out again with it, over `0..width`,
/// places what the query placed.
pub fn lane_x(window: &Range<i64>, width: u32) -> impl Fn(i64) -> f64 + use<> {
    let start = window.start;
    let per = f64::from(width) / window.end.saturating_sub(start).max(1) as f64;
    move |t| t.saturating_sub(start) as f64 * per
}

/// The first of `layout`'s passes: each note into the sub-lane it takes, its label not yet
/// measured, in the notes' order; a note with no free sub-lane, or wholly outside the plot, left
/// out. Of the free sub-lanes, a note takes the one free longest.
pub(crate) fn place(
    notes: &[NoteIn<'_>],
    x_at: impl Fn(i64) -> f64,
    plot: Range<f64>,
    lanes: usize,
) -> Vec<Placed> {
    let (left, right) = (plot.start, plot.end);
    let mut last_right = vec![f64::NEG_INFINITY; lanes];
    let mut placed: Vec<Placed> = Vec::new();
    for (note, n) in notes.iter().enumerate() {
        let a = x_at(n.start);
        let b = n.end.map_or(a, &x_at);
        let anchor = n.at.map(&x_at);
        if anchor.unwrap_or(b) < left || anchor.unwrap_or(a) > right {
            continue;
        }
        let mut p = Placed {
            note,
            lane: 0,
            x0: a.max(left),
            x1: b.min(right),
            point: n.end.is_none(),
            anchor,
        };
        // Brackets may touch: one span often ends at the tick the next starts.
        let lo = p.start();
        let mut best: Option<usize> = None;
        for (lane, &r) in last_right.iter().enumerate() {
            if r <= lo + 0.5 && best.is_none_or(|b| r < last_right[b]) {
                best = Some(lane);
            }
        }
        if let Some(lane) = best {
            p.lane = lane;
            // A sub-lane's right edge never moves back: a note tucked into the leeway ends before
            // it. So any of the notes placed, laid out again without the rest, are all placed.
            last_right[lane] = last_right[lane].max(p.end());
            placed.push(p);
        }
    }
    placed
}

/// `text` whole where it fits `room`, else cut, its end trimmed, with an ellipsis, to the most
/// characters that fit; None where fewer than six would.
pub fn elide(text: &str, room: f64, mut measure: impl FnMut(&str) -> f64) -> Option<String> {
    // No width fits under nothing: nothing need be measured to say so.
    if room < 0.0 {
        return None;
    }
    if measure(text) <= room {
        return Some(text.to_owned());
    }
    let cut = |k: usize| {
        let end = text.char_indices().nth(k).map_or(text.len(), |(at, _)| at);
        let mut s = text[..end].trim_end().to_owned();
        s.push(ELLIPSIS);
        s
    };
    let (mut lo, mut hi) = (0, text.chars().count());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if measure(&cut(mid)) <= room {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    (lo >= LEAST).then(|| cut(lo))
}

/// Whether the lane takes `a` with `channels` shown, by name: one on every channel or on one of
/// them, with a label or no paint, and not a generated one in `named`, those a hand-written alias
/// names, which the alias stands for.
pub fn takes(a: &Annotation, channels: &[String], named: &HashSet<&str>) -> bool {
    !named.contains(a.id.as_str())
        && (a.label.is_some() || a.paint.is_none())
        && (a.channels.is_empty() || a.channels.iter().any(|c| channels.contains(c)))
}

/// The lane's order: by start, the longer first, a point as long as nothing. Sorting with it is
/// stable, so annotations that tie keep the order given, as sidecar order gives them.
pub fn by_time(a: &Annotation, b: &Annotation) -> Ordering {
    let end = |x: &Annotation| x.end.unwrap_or(x.start);
    a.start.cmp(&b.start).then_with(|| end(b).cmp(&end(a)))
}

/// A note's text: the annotation's `number` value, then its label, each where it has one that
/// isn't empty, a space between.
pub fn text(a: &Annotation) -> String {
    let number = a.values.as_ref().and_then(|v| v.get("number"));
    let parts: Vec<&str> = [number.map(String::as_str), a.label.as_deref()]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    parts.join(" ")
}

/// The ticks a view shows an annotation over: a quarter of its length either side; a point's, or
/// a span's of no length, the larger of ten of `closest`, the narrowest span the view shows, and
/// a two-thousandth of `length`, the recording's, either side. Out to whole ticks.
pub fn around(start: i64, end: Option<i64>, length: i64, closest: i64) -> Range<i64> {
    let long = end.map_or(0, |e| e.saturating_sub(start));
    let pad = if long > 0 {
        long as f64 * 0.25
    } else {
        (closest as f64 * 10.0).max(length as f64 / 2000.0)
    };
    let from = (start as f64 - pad).floor();
    let to = (end.unwrap_or(start) as f64 + pad).ceil();
    from as i64..to as i64
}

/// The padding an inset keeps either side of its annotation's span: a share of the span, or a
/// time in ticks. A share's default is 6 % (web/src/attributes.ts, `DEFAULT_PAD`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Pad {
    Share(f64),
    Ticks(i64),
}

impl Default for Pad {
    fn default() -> Self {
        Self::Share(0.06)
    }
}

/// The ticks an inset shows an annotation over (web/src/elements/inset.ts, `#window`): its span
/// with `pad` either side. A share of a point, or of a span of no length, is the larger of 1,000
/// ticks and a two-thousandth of `length`, the recording's, either side. Out to whole ticks, and
/// at least one wide.
pub fn inset_window(start: i64, end: Option<i64>, length: i64, pad: Pad) -> Range<i64> {
    let span = end.map_or(0, |e| e.saturating_sub(start)) as f64;
    let pad = match pad {
        Pad::Share(_) if span == 0.0 => (length as f64 / 2000.0).max(1000.0),
        Pad::Share(share) => share * span,
        Pad::Ticks(ticks) => ticks as f64,
    };
    let from = (start as f64 - pad).floor();
    let to = (end.unwrap_or(start) as f64 + pad).ceil().max(from + 1.0);
    from as i64..to as i64
}
