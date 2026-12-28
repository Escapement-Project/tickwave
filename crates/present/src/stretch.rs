//! The stretch of time that the small traces beside a list's rows share, so that one row compares
//! with the next: as long in each, on one scale, the row's own item at the same place in it. The
//! cases both viewers keep to are in testdata/view/stretch.json.

use std::ops::Range;

/// The rows it is settled by.
const ROWS: usize = 100;
/// How many times as long as a typical item it is, and how much of that lies before the item: the
/// item is 12 points wide in a trace of 200, and one five times as long is seen whole too.
const LONG: i64 = 16;
const BEFORE: i64 = 3;
/// How many times as long as a typical error a list of errors shows: what went on around one, such as
/// a supply that dipped, says more than the error itself, which is 3 points wide in a trace of 200.
const AROUND_ERRORS: i64 = 64;
/// A list of instants shows this share of the recording around each.
const INSTANT: i64 = 200;

/// How far a small trace reaches, in ticks of the axis. A list settles it by its first rows and
/// keeps it for as long as it is open, whatever rows come later: a `decoding::Search` keeps its
/// own, and a host does for any other list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stretch {
    /// How much of it lies before the start of the row's item.
    pub before: i64,
    pub length: i64,
}

impl Stretch {
    /// The one for a list whose items last `lengths`, in the order of its rows, 0 for an instant
    /// and None where the end isn't known, in a recording `whole` ticks long. The first hundred
    /// settle it, by the middle one of those whose end is known.
    pub fn of(lengths: impl IntoIterator<Item = Option<i64>>, whole: i64) -> Self {
        Self::times(LONG, lengths, whole)
    }

    /// The one for a list of errors, settled as `of` settles it, but reaching further around them.
    pub fn around_errors(lengths: impl IntoIterator<Item = Option<i64>>, whole: i64) -> Self {
        Self::times(AROUND_ERRORS, lengths, whole)
    }

    fn times(long: i64, lengths: impl IntoIterator<Item = Option<i64>>, whole: i64) -> Self {
        let mut known: Vec<i64> = lengths.into_iter().take(ROWS).flatten().collect();
        known.sort_unstable();
        let length = match known.get(known.len() / 2) {
            // Longer than the recording only where its items nearly are.
            Some(&typical) if typical > 0 => {
                (typical.saturating_mul(long)).min(whole.max(typical.saturating_mul(2)))
            }
            _ => whole / INSTANT,
        };
        let length = length.max(LONG);
        Self {
            before: length / LONG * BEFORE,
            length,
        }
    }

    /// What the trace of an item that starts at `start` covers. It may reach past the recording's
    /// ends, where there is nothing to draw.
    pub fn around(&self, start: i64) -> Range<i64> {
        let from = start.saturating_sub(self.before);
        from..from.saturating_add(self.length)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// As testdata/view/stretch.json gives it.
    #[test]
    fn a_stretch_is_as_the_shared_table_says() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/stretch.json"
        );
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for row in table["tests"][0]["rows"].as_array().unwrap() {
            let args = &row["args"];
            let runs = args["lengths"].as_array().unwrap().iter();
            let lengths = runs.flat_map(|run| {
                std::iter::repeat_n(run[1].as_i64(), run[0].as_u64().unwrap() as usize)
            });
            let s = Stretch::of(lengths, args["whole"].as_i64().unwrap());
            let got = json!({"before": s.before, "length": s.length});
            assert_eq!(got, row["expect"], "{args}");
        }
    }

    /// Errors show four times as much around them, the item at the same place in it, and as any
    /// list does where that is longer than the recording or no end is known.
    #[test]
    fn errors_show_more_of_what_is_around_them() {
        let errors = |length, whole| {
            let s = Stretch::around_errors([Some(length)], whole);
            (s.before, s.length)
        };
        assert_eq!(errors(100, 1_000_000), (1_200, 6_400));
        assert_eq!(errors(100, 5_000), (936, 5_000));
        assert_eq!(errors(0, 1_000_000), (936, 5_000));
    }

    /// Every item starts at the same place in its trace, at the recording's ends too.
    #[test]
    fn a_trace_reaches_past_the_recordings_ends() {
        let s = Stretch::of([Some(100)], 1_000_000);
        assert_eq!(s.around(5_000), 4_700..6_300);
        assert_eq!(s.around(0), -300..1_300);
        assert_eq!(s.around(i64::MAX - 1).end, i64::MAX);
    }
}
