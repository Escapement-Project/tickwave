//! Where a view has been, for its back and forward. A place is a window the view rested on: a pan
//! or a run of zooms is one move, however many windows it goes through. The web's
//! (`web/src/trail.ts`) is held to the same table, testdata/view/trail.json.

use std::ops::Range;

/// How long a window stays to be a place, in milliseconds.
pub const RESTS: f64 = 450.0;
/// The most places behind.
pub const PLACES_AT_MOST: usize = 60;

#[derive(Clone, Debug, Default)]
pub struct Trail {
    behind: Vec<Range<i64>>,
    ahead: Vec<Range<i64>>,
    /// The window shown last, and since when: None where it is a place however short it stays.
    last: Option<(Range<i64>, Option<f64>)>,
}

impl Trail {
    /// The view shows `window` at `now`, in milliseconds of any clock: called for every window it
    /// shows, or for each frame.
    pub fn shows(&mut self, window: Range<i64>, now: f64) {
        let Some((last, since)) = &self.last else {
            self.last = Some((window, None));
            return;
        };
        if *last == window {
            return;
        }
        if since.is_none_or(|since| now - since >= RESTS) {
            self.behind.push(last.clone());
            let over = self.behind.len().saturating_sub(PLACES_AT_MOST);
            self.behind.drain(..over);
            self.ahead.clear();
        }
        self.last = Some((window, Some(now)));
    }

    /// The view shows `window` for following a recording as it grows, which is no move of a
    /// reader's: the one it lets go at is a place.
    pub fn follows(&mut self, window: Range<i64>) {
        self.last = Some((window, None));
    }

    /// The window to go back to.
    pub fn back(&mut self) -> Option<Range<i64>> {
        Self::go(&mut self.behind, &mut self.ahead, &mut self.last)
    }

    pub fn forward(&mut self) -> Option<Range<i64>> {
        Self::go(&mut self.ahead, &mut self.behind, &mut self.last)
    }

    fn go(
        from: &mut Vec<Range<i64>>,
        to: &mut Vec<Range<i64>>,
        last: &mut Option<(Range<i64>, Option<f64>)>,
    ) -> Option<Range<i64>> {
        let window = from.pop()?;
        to.extend(last.take().map(|(window, _)| window));
        *last = Some((window.clone(), None));
        Some(window)
    }

    /// Whether there is anywhere to go back to, and forward.
    pub fn leads(&self) -> [bool; 2] {
        [&self.behind, &self.ahead].map(|places| !places.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// What a view goes back and forward to as testdata/view/trail.json gives it, which the web's
    /// is held to too.
    #[test]
    fn a_view_goes_back_as_the_shared_table_says() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/trail.json"
        );
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(table["rests"], RESTS);
        assert_eq!(table["most"], PLACES_AT_MOST);
        for case in table["cases"].as_array().unwrap() {
            let mut trail = Trail::default();
            for step in case["steps"].as_array().unwrap() {
                let window = || step[1].as_i64().unwrap()..step[2].as_i64().unwrap();
                let went =
                    |to: Option<Range<i64>>| to.map_or(Value::Null, |w| json!([w.start, w.end]));
                let (got, expected) = match step[0].as_str().unwrap() {
                    "shows" => {
                        trail.shows(window(), step[3].as_f64().unwrap());
                        (json!(trail.leads()), &step[4])
                    }
                    "follows" => {
                        trail.follows(window());
                        (json!(trail.leads()), &step[3])
                    }
                    "back" => (went(trail.back()), &step[1]),
                    "forward" => (went(trail.forward()), &step[1]),
                    other => panic!("trail.json has no {other}"),
                };
                assert_eq!(got, *expected, "{}: {step}", case["name"]);
            }
        }
    }

    #[test]
    fn the_places_behind_are_the_last_ones() {
        let mut trail = Trail::default();
        for k in 0..100 {
            trail.shows(k..k + 10, k as f64 * 1e3);
        }
        let back: Vec<i64> = std::iter::from_fn(|| trail.back().map(|w| w.start)).collect();
        assert_eq!(back, (39..99).rev().collect::<Vec<_>>());
    }
}
