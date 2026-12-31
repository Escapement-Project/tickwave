//! The two values an analog channel rests at, for the levels of a digital one to lie between.

use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::{Error, Overview, Recording};

use crate::crossings::{Crossings, Tails};
use crate::thresholds::Thresholds;

/// How many samples it reads on either side of the first change.
const NEAR: u64 = 1 << 14;

/// The value analog channel `channel` rests at in the lower half of its range, and the one in the upper
/// half: None where it has one value alone. It reads the overview, and the samples about the first time
/// it goes from one to the other.
pub fn rests(
    rec: &Recording,
    channel: usize,
    cancel: &AtomicBool,
) -> Result<Option<[f64; 2]>, Error> {
    let whole = i64::MIN..i64::MAX;
    let Some(Overview::Analog { min, max, .. }) =
        rec.overview(channel, whole, f64::INFINITY, cancel)?
    else {
        return Ok(None);
    };
    let ends: Vec<f64> = (min.into_iter().chain(max))
        .filter(|v| v.is_finite())
        .collect();
    let least = ends.iter().copied().fold(f64::INFINITY, f64::min);
    let most = ends.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let half = least / 2.0 + most / 2.0;
    let halves = Thresholds {
        low: half,
        high: half,
    };
    let Some(rough) = medians(&ends, halves) else {
        return Ok(None);
    };

    // The buckets have the farthest the noise gets, and samples where it rests.
    let tails = Tails::default();
    let of = Crossings::new(rec, channel, Thresholds::thirds(rough), &tails, cancel)?;
    let Some(change) = of.both_by()? else {
        return Ok(Some(rough));
    };
    let mut near = Vec::new();
    of.values(change.saturating_sub(NEAR)..change + NEAR, &mut |x| {
        near.push(x)
    })?;
    Ok(medians(&near, of.at).or(Some(rough)))
}

/// The medians of the values that reach the low level, and of those that reach the high one: None
/// without either.
fn medians(values: &[f64], at: Thresholds) -> Option<[f64; 2]> {
    let median = |high: bool| {
        let mut some: Vec<f64> = (values.iter().copied())
            .filter(|&x| at.reached(x) == Some(high))
            .collect();
        let middle = some.len() / 2;
        (!some.is_empty()).then(|| *some.select_nth_unstable_by(middle, f64::total_cmp).1)
    };
    Some([median(false)?, median(true)?])
}
