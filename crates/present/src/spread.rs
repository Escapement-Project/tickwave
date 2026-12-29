//! How the times between pairs of edges spread: the scale they are drawn on, the bars that count
//! them, the marks along it, and the round time a limit dragged along it takes. The cases both
//! viewers keep to are in testdata/view/spread.json.

use std::ops::Range;

use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_interval;

/// The room beside the shortest and the longest: this power of the ratio between them, and no less
/// than `ROOM`.
const POWER: f64 = 0.15;
const ROOM: f64 = 1.02;
/// Where all are as long, a limit still wants somewhere to go.
const ALONE: f64 = 1.5;
/// A dragged limit is as round as moves of this share of the scale allow.
const STEPS: f64 = 60.0;
/// Below this ratio between its ends a scale is marked in even steps, above it by 1, 2 and 5.
const EVEN: f64 = 4.0;
/// A bar of one is seen beside one of as many as there are: a tenth as high, at the least.
const SEEN: f64 = 10.0;

/// A scale of times in ticks, as long for each doubling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spread {
    from: f64,
    to: f64,
}

impl Spread {
    /// The scale for times from `shortest` to `longest`, and to `limit` where there is one.
    pub fn of(shortest: i64, longest: i64, limit: Option<i64>) -> Self {
        // Two edges at one tick have no place on it: they stand at its start.
        let (a, b) = (shortest.max(1) as f64, longest.max(1) as f64);
        let room = match a < b {
            true => (b / a).powf(POWER).max(ROOM),
            false => ALONE,
        };
        let limit = limit.map(|l| l.max(1) as f64);
        Self {
            from: limit.map_or(a, |l| l.min(a)) / room,
            to: limit.map_or(b, |l| l.max(b)) * room,
        }
    }

    /// Where along it `ticks` lies, from 0 to 1.
    pub fn at(&self, ticks: f64) -> f64 {
        let at = (ticks / self.from).ln() / (self.to / self.from).ln();
        at.clamp(0.0, 1.0)
    }

    /// The time at `at`, in ticks.
    pub fn ticks(&self, at: f64) -> f64 {
        self.from * (self.to / self.from).powf(at.clamp(0.0, 1.0))
    }

    /// Its bars, `most` at most, each the times from a whole tick up to another: none is narrower
    /// than a tick, so that none stays empty only because no time can lie in it.
    pub fn bars(&self, most: usize) -> Vec<Range<i64>> {
        let bound = |i: usize| self.ticks(i as f64 / most as f64).ceil() as i64;
        let mut bounds: Vec<i64> = (0..=most).map(bound).collect();
        bounds.dedup();
        if let Some(first) = bounds.first_mut().filter(|first| **first <= 1) {
            *first = 0;
        }
        bounds.windows(2).map(|b| b[0]..b[1]).collect()
    }

    /// Round times along it, `most` at most, with where each lies.
    pub fn marks(&self, timebase: Ratio, most: usize) -> Vec<(f64, String)> {
        let second = timebase.num() as f64 / timebase.den() as f64;
        let (from, to) = (self.from / second, self.to / second);
        // None is finer than a tick, as no time lies between two; a tick may be a round time.
        let tick = (1.0 - 1e-9) / second;
        let mark = |n: i64, e: i32| (self.at(n as f64 * 10f64.powi(e) * second), round(n, e));
        if to / from < EVEN {
            let steps = (-18..18).flat_map(|e| [1, 2, 5].map(|k| (k, e)));
            let within = |&(k, e): &(i64, i32)| {
                let step = k as f64 * 10f64.powi(e);
                ((from / step).ceil() as i64, (to / step).floor() as i64)
            };
            let step = steps.into_iter().find(|s| {
                let (a, b) = within(s);
                b - a < most as i64 && s.0 as f64 * 10f64.powi(s.1) >= tick
            });
            let Some((k, e)) = step else { return vec![] };
            let (a, b) = within(&(k, e));
            return (a..=b).map(|n| mark(n * k, e)).collect();
        }
        let decades = from.log10().floor() as i32..=to.log10().floor() as i32;
        let each = |ks: &'static [i64]| {
            let all = decades
                .clone()
                .flat_map(|e| ks.iter().map(move |&k| (k, e)));
            all.filter(|&(k, e)| (from.max(tick)..=to).contains(&(k as f64 * 10f64.powi(e))))
                .collect::<Vec<_>>()
        };
        let marks = [&[1, 2, 5][..], &[1]].map(each);
        let fits = marks.iter().find(|m| m.len() <= most).unwrap_or(&marks[1]);
        let every = fits.len().div_ceil(most.max(1)).max(1);
        fits.iter()
            .step_by(every)
            .map(|&(k, e)| mark(k, e))
            .collect()
    }

    /// The limit that a pointer at `at` drags to, as a reader would type it; `by` steps on from it,
    /// each the least that such a drag moves it by. It is never 0.
    pub fn limit(&self, at: f64, timebase: Ratio, by: i64) -> String {
        let second = timebase.num() as f64 / timebase.den() as f64;
        let time = self.ticks(at) / second;
        let e = (time * (self.to / self.from).ln() / STEPS).log10().floor() as i32;
        let n = (time / 10f64.powi(e)).round() as i64;
        round(n.saturating_add(by).max(1), e)
    }
}

/// How high the bar of `n` is, of the highest's, which is of `most`: as they are to one another
/// while the bar of one can be seen, and beside more the closer to it, so that it still can.
pub fn height(n: u64, most: u64) -> f64 {
    if n == 0 || most <= 1 {
        return if n == 0 { 0.0 } else { 1.0 };
    }
    let power = SEEN.ln() / (most as f64).ln();
    (n as f64 / most as f64).powf(power.min(1.0))
}

/// `n` times ten to the power of `e` seconds, as readouts say it, without the zeros a round time
/// doesn't need.
fn round(n: i64, e: i32) -> String {
    let (mut n, mut e) = (n, e);
    while n != 0 && n % 10 == 0 {
        (n, e) = (n / 10, e + 1);
    }
    let power = 10u64.saturating_pow(e.unsigned_abs().min(19));
    let (ticks, base) = match e {
        0.. => (n.saturating_mul(power as i64), 1),
        _ => (n, power),
    };
    let base = Ratio::integer(base).unwrap_or(Ratio::ONE);
    format_interval(ticks, base, Ratio::ONE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// As testdata/view/spread.json gives it.
    #[test]
    fn a_spread_is_as_the_shared_table_says() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/spread.json"
        );
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for row in table["tests"][0]["rows"].as_array().unwrap() {
            let (args, expect) = (&row["args"], &row["expect"]);
            let int = |name: &str| args[name].as_i64();
            let most = |name: &str| args[name].as_u64().unwrap() as usize;
            let rate = Ratio::integer(args["rate"].as_u64().unwrap()).unwrap();
            let s = Spread::of(
                int("shortest").unwrap(),
                int("longest").unwrap(),
                int("limit"),
            );
            let bars: Vec<_> = s.bars(most("bars")).iter().map(|b| b.start).collect();
            assert_eq!(json!(bars), expect["bars"], "{args}");
            let (at, says): (Vec<f64>, Vec<String>) =
                s.marks(rate, most("marks")).into_iter().unzip();
            assert_eq!(json!(says), expect["marks"], "{args}");
            for (at, says) in at.iter().zip(expect["at"].as_array().unwrap()) {
                assert!(
                    (at - says.as_f64().unwrap()).abs() < 1e-3,
                    "{args}: {at} for {says}"
                );
            }
            let drags = args["drags"].as_array().unwrap().iter();
            let limits: Vec<_> = drags
                .map(|at| s.limit(at.as_f64().unwrap(), rate, 0))
                .collect();
            assert_eq!(json!(limits), expect["limits"], "{args}");
        }
    }

    /// Every time has a bar, the bars leave no gap, and a place on the scale and its time agree.
    #[test]
    fn every_time_has_its_bar() {
        for (shortest, longest) in [
            (0, 3),
            (1, 1),
            (36, 1791),
            (998, 1002),
            (10, 9_000_000),
            (0, i64::MAX),
        ] {
            let s = Spread::of(shortest, longest, None);
            let bars = s.bars(40);
            assert!(
                !bars.is_empty() && bars.len() <= 40,
                "{shortest} to {longest}: {bars:?}"
            );
            assert!(bars.windows(2).all(|b| b[0].end == b[1].start));
            assert!(bars[0].start <= shortest && longest <= bars.last().unwrap().end);
            for at in [0.0, 0.25, 1.0] {
                assert!((s.at(s.ticks(at)) - at).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn a_step_moves_a_limit_by_what_a_drag_does_and_never_to_nothing() {
        let micros = Ratio::integer(1_000_000).unwrap();
        let s = Spread::of(36, 1791, None);
        let steps = [-1, 0, 1].map(|by| s.limit(s.at(250.0), micros, by));
        assert_eq!(steps, ["240\u{a0}µs", "250\u{a0}µs", "260\u{a0}µs"]);
        let one = Spread::of(1, 1, None);
        assert_eq!(one.limit(0.0, micros, -1_000_000), "1\u{a0}ns");
    }

    #[test]
    fn a_bar_is_as_high_as_it_counts_while_the_least_is_seen() {
        assert_eq!([0, 1, 5, 10].map(|n| height(n, 10)), [0.0, 0.1, 0.5, 1.0]);
        assert_eq!(height(1, 1), 1.0);
        let least = height(1, 1_000_000);
        assert!((least - 0.1).abs() < 1e-9, "{least}");
        assert!(height(1000, 1_000_000) > least);
    }
}
