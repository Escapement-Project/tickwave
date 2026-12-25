//! An overlaid row's names column, as plot.ts's `#drawOverlay` and `#overlayGutter` lay it out:
//! the row's label and a key of a swatch and a name a trace at its left, and its marks at its
//! right, apart. Under a shared scale the marks are one pair at their values, as a channel's row
//! has them; each its own, each trace's two stack in the traces' order at the row's top and
//! bottom, the first outermost, its swatch before each where the names leave it room.

use crate::analog::{self, Look, Values};
use crate::plot::{AXIS_PX, LABEL_PX, LINE_WEIGHT, Layout};
use crate::scene::{Dash, Item, Paint};
use crate::text::{Face, Text, fit_name};

/// A key's swatch is at least this long, in CSS px.
pub(crate) const KEY_SWATCH: f64 = 18.0;
/// Between a swatch and its text, and between the key and the marks.
const KEY_GAP: f64 = 4.0;
const MARKS_GAP: f64 = 10.0;

/// A trace of an overlaid row as its names column shows it: its channel's name, its look, its
/// swatch's length in CSS px, and its range and unit where it has one.
pub(crate) struct Key<'a> {
    pub name: &'a str,
    pub look: &'a Look,
    pub swatch: f64,
    pub range: Option<(&'a Values, &'a str)>,
}

/// The height an overlaid row of `n` traces takes at least, so its names column's lines don't
/// meet: the label and a key line a trace, and its marks, a line each under a shared scale and two
/// a trace each its own (`#overlayLeast`).
pub(crate) fn least(n: usize, shared: bool) -> f64 {
    let key = (n + 1) as f64 * (LABEL_PX + 3.0);
    let marks = (if shared { 2 } else { 2 * n }) as f64 * (AXIS_PX + 2.0);
    (key.max(marks) + 12.0).ceil()
}

fn width(text: &Text, face: Face, size: f64, s: &str) -> f64 {
    f64::from(text.width(face, size as f32, s))
}

/// The width the names column needs for an overlaid row: its label and key, then its marks, apart,
/// a trace's marks `marks` wide by its range and unit.
pub(crate) fn gutter(
    text: &Text,
    label: &str,
    keys: &[Key],
    shared: bool,
    marks: &dyn Fn(&Values, &str) -> f64,
) -> f64 {
    let mut left = width(text, Face::Text500, LABEL_PX, label);
    for k in keys {
        left = left.max(k.swatch + KEY_GAP + width(text, Face::Text400, LABEL_PX, k.name));
    }
    let mut right: f64 = 0.0;
    for k in keys.iter().take(if shared { 1 } else { keys.len() }) {
        let widest = (k.range).map_or(0.0, |(r, unit)| marks(r, unit));
        right = right.max(widest + if shared { 0.0 } else { k.swatch + KEY_GAP });
    }
    left + MARKS_GAP + right
}

/// Whether `room` holds each key's name at its full width, and the label uncut: most often the
/// names again, it may be squeezed.
fn fits(text: &Text, label: &str, keys: &[Key], room: f64) -> bool {
    let measure = |t: &str| text.width(Face::Text500, LABEL_PX as f32, t);
    fit_name(label, room as f32, measure).as_deref() == Some(label)
        && (keys.iter())
            .all(|k| k.swatch + KEY_GAP + width(text, Face::Text400, LABEL_PX, k.name) <= room)
}

/// A key's swatch from (x, y) along `length` CSS px, in its trace's look at the trace's line
/// weight, unrounded as the names column draws it.
fn swatch(look: &Look, x: f64, y: f64, length: f64, s: f64, out: &mut Vec<Item>) {
    out.push(Item::Path {
        runs: vec![vec![(x * s, y * s), ((x + length) * s, y * s)]],
        width: LINE_WEIGHT * s,
        paint: look.paint,
        dash: (look.dash.as_ref()).map(|d| Dash {
            pattern: d.iter().map(|w| w * LINE_WEIGHT * s).collect(),
            offset: 0.0,
        }),
    });
}

/// An overlaid row's names column: its marks and their rules, then its label and key.
#[expect(
    clippy::too_many_arguments,
    reason = "a row's place, its label and traces, and the list it adds to"
)]
pub(crate) fn names(
    text: &Text,
    l: &Layout,
    row: (f64, f64),
    label: &str,
    keys: &[Key],
    shared: bool,
    s: f64,
    out: &mut Vec<Item>,
) {
    let (top, height) = row;
    let right = l.left - 6.0;
    let marked: Vec<(&Key, (String, String))> = (keys.iter())
        .filter_map(|k| {
            let (r, unit) = k.range?;
            Some((k, analog::labels(r, unit)?))
        })
        .collect();
    let axis = |t: &str| width(text, Face::Text400, AXIS_PX, t);
    // What marks so wide leave the label and the key, at the left.
    let room = |marks: f64| {
        let gap = if marks > 0.0 { MARKS_GAP } else { 0.0 };
        l.left - 10.0 - marks - gap
    };
    let mut marks_width = 0.0;
    if shared && let Some((k, _)) = marked.first() {
        let (r, unit) = k.range.expect("marked");
        analog::marks(text, l, row, r, unit, s, out);
        marks_width = analog::labels_width(text, r, unit);
    } else if !marked.is_empty() {
        let widest = (marked.iter())
            .flat_map(|(_, (t, b))| [axis(t), axis(b)])
            .fold(0.0, f64::max);
        let longest = marked.iter().map(|(k, _)| k.swatch).fold(0.0, f64::max);
        let sampled = widest + KEY_GAP + longest;
        // A name is worth more than a second sample of a trace's line.
        let samples = fits(text, label, keys, room(sampled));
        marks_width = if samples { sampled } else { widest };
        let step = AXIS_PX + 2.0;
        for (line, (k, (top_label, bottom_label))) in marked.iter().enumerate() {
            let yt = top + 13.0 + line as f64 * step;
            let yb = top + height - 4.0 - line as f64 * step;
            analog::right_aligned(text, right, yt, top_label, s, out);
            analog::right_aligned(text, right, yb, bottom_label, s, out);
            if samples {
                let x = right - widest - KEY_GAP - k.swatch;
                swatch(k.look, x, yt - 4.0, k.swatch, s, out);
                swatch(k.look, x, yb - 4.0, k.swatch, s, out);
            }
        }
        analog::rules(
            l,
            &[
                (top + 6.5).round() + 0.5,
                (top + height - 6.5).round() + 0.5,
            ],
            s,
            out,
        );
    }
    // The label and the key, at the left, in the middle of the row.
    let room = room(marks_width);
    let line = LABEL_PX + 3.0;
    let y0 = top + (height - (keys.len() + 1) as f64 * line) / 2.0;
    let x = 6.0;
    let measure = |face: Face| move |t: &str| text.width(face, LABEL_PX as f32, t);
    if let Some(shown) = fit_name(label, room as f32, measure(Face::Text500)) {
        write(
            text,
            Face::Text500,
            shown,
            (x, y0 + line - 3.0),
            room,
            s,
            out,
        );
    }
    for (k, key) in keys.iter().enumerate() {
        let base = y0 + (k + 2) as f64 * line - 3.0;
        swatch(key.look, x, base - 4.0, key.swatch, s, out);
        let room = room - key.swatch - KEY_GAP;
        if let Some(shown) = fit_name(key.name, room as f32, measure(Face::Text400)) {
            let at = (x + key.swatch + KEY_GAP, base);
            write(text, Face::Text400, shown, at, room, s, out);
        }
    }
}

/// `shown` in `face` at the labels' size from `(x, y)`, squeezed into `room` where it is wider, as
/// a canvas's `fillText` with a `maxWidth` draws it.
fn write(
    text: &Text,
    face: Face,
    shown: String,
    (x, y): (f64, f64),
    room: f64,
    s: f64,
    out: &mut Vec<Item>,
) {
    let squeeze = (width(text, face, LABEL_PX, &shown) > room).then_some(room * s);
    text.draw(face, &shown);
    out.push(Item::Text {
        x: x * s,
        y: y * s,
        face,
        size: LABEL_PX * s,
        paint: Paint::Role("ink-2"),
        text: shown,
        squeeze,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overlaid_row_is_as_tall_as_its_names_column_needs() {
        // Three traces: four lines of 15 px for the key, against two or six marks of 13.
        assert_eq!(least(3, true), 72.0);
        assert_eq!(least(3, false), 90.0);
        assert_eq!(least(2, false), 64.0);
    }
}
