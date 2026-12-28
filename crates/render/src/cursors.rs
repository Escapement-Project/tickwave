//! Cursors A and B over a figure's rows, as the native viewer draws them (crates/egui's cursors.rs):
//! a line each down the rows, a flag over the axis with its time, and between the two how long it is
//! from one to the other.

use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_interval;

use crate::plot::{AXIS_PX, View, WASH};
use crate::scene::{Item, Paint};
use crate::text::{Face, Text};

/// The band over the axis that the flags stand in, and a flag's height and the room about its words,
/// in CSS px.
const BAND: f64 = 22.0;
const FLAG: f64 = 18.0;
const PAD: f64 = 6.0;
/// How far two flags stay apart, and the length between them from each.
const APART: f64 = 2.0;
const CLEAR: f64 = 8.0;
const DELTA: &str = "\u{394}";

/// How much room `cursors` take over the axis.
pub(crate) fn height(cursors: &[Option<i64>; 2]) -> f64 {
    match cursors {
        [None, None] => 0.0,
        _ => BAND,
    }
}

/// Cursors at two ticks, or at one. The times are said in a `clock`'s: the recording's ticks a second,
/// and the ticks its sources tell apart.
pub(crate) struct Cursors<'a> {
    at: Vec<(&'static str, i64)>,
    v: &'a View<'a>,
    clock: (Ratio, Ratio),
    s: f64,
}

impl<'a> Cursors<'a> {
    /// Those of `ticks`, A and then B, that lie in the window.
    pub fn new(ticks: [Option<i64>; 2], v: &'a View<'a>, clock: (Ratio, Ratio), s: f64) -> Self {
        let w = v.window;
        let named = ["A", "B"].into_iter().zip(ticks);
        let named = named.filter_map(|(name, t)| Some((name, t?)));
        let mut at: Vec<_> = named
            .filter(|(_, t)| w.start <= *t && *t <= w.end)
            .collect();
        at.sort_by_key(|&(_, t)| t);
        Self { at, v, clock, s }
    }

    /// Where their lines run, in CSS px.
    pub fn lines(&self) -> Vec<f64> {
        let line = |&(_, t): &(_, i64)| self.v.x(t as f64).round() + 0.5;
        self.at.iter().map(line).collect()
    }

    fn rect(&self, (x0, x1): (f64, f64), (y0, y1): (f64, f64), ink: &'static str) -> Item {
        let s = self.s;
        Item::Rect {
            x: x0 * s,
            y: y0 * s,
            w: (x1 - x0) * s,
            h: (y1 - y0) * s,
            paint: Paint::Role(ink),
            alpha: 1.0,
        }
    }

    /// What lies between the two, washed under the rows.
    pub fn wash(&self, out: &mut Vec<Item>) {
        let l = self.v.layout;
        if let [from, to] = self.lines()[..] {
            let mut wash = self.rect((from, to), (l.rows_top(), l.foot()), "ink");
            if let Item::Rect { alpha, .. } = &mut wash {
                *alpha = WASH / 2.0;
            }
            out.push(wash);
        }
    }

    /// The lines and the flags, over everything.
    pub fn draw(&self, text: &Text, out: &mut Vec<Item>) {
        let (l, s) = (self.v.layout, self.s);
        let lines = self.lines();
        if lines.is_empty() {
            return;
        }
        let foot = l.foot() * s;
        out.push(Item::Path {
            runs: (lines.iter())
                .map(|x| vec![(x * s, BAND / 2.0 * s), (x * s, foot)])
                .collect(),
            width: s,
            paint: Paint::Role("ink"),
            dash: None,
        });
        let time = |t| format_interval(t, self.clock.0, self.clock.1);
        let width = |t: &str| f64::from(text.width(Face::Figures, AXIS_PX as f32, t));
        let flags = |timed: bool| -> Vec<(String, f64)> {
            (self.at.iter())
                .map(|&(name, t)| match timed {
                    true => format!("{name} {}", time(t)),
                    false => name.to_owned(),
                })
                .map(|words| (width(&words) + 2.0 * PAD, words))
                .map(|(wide, words)| (words, wide))
                .collect()
        };
        let mut words = flags(true);
        let wide = words.iter().map(|w| w.1 + APART).sum::<f64>() - APART;
        if wide > l.right - l.left {
            words = flags(false);
        }
        let lefts = lefts(&lines, &words, (l.left, l.right));
        let y = (BAND - FLAG) / 2.0;
        let say = |x: f64, words: &str, face, ink| {
            text.draw(face, words);
            Item::Text {
                x: x * s,
                y: (y + FLAG / 2.0 + 4.0) * s,
                face,
                size: AXIS_PX * s,
                paint: Paint::Role(ink),
                text: words.to_owned(),
                squeeze: None,
            }
        };
        for ((words, wide), &x) in words.iter().zip(&lefts) {
            out.push(self.rect((x, x + wide), (y, y + FLAG), "ink"));
            out.push(say(x + PAD, words, Face::Figures, "surface"));
        }
        if let ([(_, from), (_, to)], [a, b]) = (&self.at[..], &lefts[..]) {
            // The figures' face has no delta.
            let delta = f64::from(text.width(Face::Text400, AXIS_PX as f32, DELTA)) + PAD;
            let length = time(to - from);
            let wide = delta + width(&length);
            let (from, to) = (a + words[0].1, b + words[1].1);
            // Between the two, else right of both, else left of them.
            let x = if b - from >= wide + 2.0 * CLEAR {
                Some((from + b - wide) / 2.0)
            } else if to + CLEAR + wide <= l.right {
                Some(to + CLEAR)
            } else {
                Some(a - CLEAR - wide).filter(|x| *x >= 0.0)
            };
            if let Some(x) = x {
                out.push(say(x, DELTA, Face::Text400, "ink-2"));
                out.push(say(x + delta, &length, Face::Figures, "ink"));
            }
        }
    }
}

/// The left edge of each flag at `lines`, by its words' widths, between `from` and `to`: of two, outside
/// what is between them; of one alone, right of its line, or left of it where there is no room.
fn lefts(lines: &[f64], words: &[(String, f64)], (from, to): (f64, f64)) -> Vec<f64> {
    let kept = |x: f64, wide: f64| x.min(to - wide).max(from);
    match (lines, words) {
        ([a, b], [(_, first), (_, last)]) => {
            let (mut a, mut b) = (kept(a + 0.5 - first, *first), kept(b - 0.5, *last));
            let over = (a + first + APART - b).max(0.0);
            let room = (to - b - last).max(0.0);
            b += over.min(room);
            a -= (over - room).max(0.0);
            vec![a, b]
        }
        ([x], [(_, wide)]) if x + wide > to => vec![kept(x + 0.5 - wide, *wide)],
        ([x], [(_, wide)]) => vec![kept(x - 0.5, *wide)],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_flags_stand_outside_what_is_between_them_and_never_meet() {
        let words = [("A".to_owned(), 40.0), ("B".to_owned(), 40.0)];
        let at = |a, b| lefts(&[a, b], &words, (100.0, 300.0));
        assert_eq!(at(180.5, 220.5), [141.0, 220.0]);
        // At the plot's left the first can't, so the second gives way, and at its right the first.
        assert_eq!(at(110.5, 115.5), [100.0, 142.0]);
        assert_eq!(at(290.5, 295.5), [218.0, 260.0]);
    }

    #[test]
    fn one_flag_stands_right_of_its_line_where_it_has_room() {
        let words = [("A".to_owned(), 40.0)];
        let at = |x| lefts(&[x], &words, (100.0, 300.0));
        assert_eq!((at(180.5), at(280.5)), (vec![180.0], vec![241.0]));
    }
}
