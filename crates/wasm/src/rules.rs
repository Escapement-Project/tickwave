//! The view's rules for the page itself: how a figure reads, an analog row's scale and the time axis.
//! The worker hands the page its compiled module, and the page keeps one instance for these. Each
//! answers at once and holds nothing between calls.

use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_view::axis;
use escapement_tickwave_view::readouts::{self, Measure, SourceEdges};
use escapement_tickwave_view::scale::{self, Marks, ScaleLimits, ValueRange};
use js_sys::{Array, Function};
use wasm_bindgen::prelude::*;

type Answer<T> = Result<T, JsError>;

fn ratio(num: f64, den: f64) -> Answer<Ratio> {
    Ratio::new(num as u64, den as u64).ok_or_else(|| JsError::new("a ratio with a term of 0"))
}

fn finite<T>(figure: Option<T>) -> Answer<T> {
    figure.ok_or_else(|| JsError::new("a value that isn't finite"))
}

#[wasm_bindgen(js_name = formatInterval)]
pub fn format_interval(ticks: f64, tn: f64, td: f64, sn: f64, sd: f64) -> Answer<String> {
    let (timebase, step) = (ratio(tn, td)?, ratio(sn, sd)?);
    Ok(readouts::format_interval(ticks as i64, timebase, step))
}

#[wasm_bindgen(js_name = formatPartInterval)]
pub fn format_part_interval(ticks: f64, tn: f64, td: f64, sn: f64, sd: f64) -> Answer<String> {
    let (timebase, step) = (ratio(tn, td)?, ratio(sn, sd)?);
    Ok(readouts::format_part_interval(ticks, timebase, step))
}

#[wasm_bindgen(js_name = formatSourceInterval)]
pub fn format_source_interval(ticks: f64, tn: f64, td: f64, mn: f64, md: f64) -> Answer<String> {
    let (timebase, m) = (ratio(tn, td)?, ratio(mn, md)?);
    Ok(readouts::format_source_interval(ticks as i64, timebase, m))
}

#[wasm_bindgen(js_name = formatBrief)]
pub fn format_brief(ticks: f64, tn: f64, td: f64, sn: f64, sd: f64) -> Answer<String> {
    let (timebase, step) = (ratio(tn, td)?, ratio(sn, sd)?);
    Ok(readouts::format_brief(ticks as i64, timebase, step))
}

#[wasm_bindgen(js_name = formatRate)]
pub fn format_rate(
    periods: f64,
    span: f64,
    tn: f64,
    td: f64,
    runs: f64,
    sn: f64,
    sd: f64,
) -> Answer<Option<String>> {
    let (timebase, step) = (ratio(tn, td)?, ratio(sn, sd)?);
    let (periods, runs) = (periods as u64, runs as u64);
    Ok(readouts::format_rate(
        periods,
        span as i64,
        timebase,
        runs,
        step,
    ))
}

#[wasm_bindgen(js_name = formatSourceRate)]
pub fn format_source_rate(
    periods: f64,
    span: f64,
    tn: f64,
    td: f64,
    runs: f64,
    mn: f64,
    md: f64,
) -> Answer<Option<String>> {
    let (timebase, m) = (ratio(tn, td)?, ratio(mn, md)?);
    let (periods, runs) = (periods as u64, runs as u64);
    Ok(readouts::format_source_rate(
        periods,
        span as i64,
        timebase,
        runs,
        m,
    ))
}

#[wasm_bindgen(js_name = formatSourceMeanPeriod)]
pub fn format_source_mean_period(
    periods: f64,
    span: f64,
    tn: f64,
    td: f64,
    runs: f64,
    mn: f64,
    md: f64,
) -> Answer<Option<String>> {
    let (timebase, m) = (ratio(tn, td)?, ratio(mn, md)?);
    let (periods, runs) = (periods as u64, runs as u64);
    Ok(readouts::format_source_mean_period(
        periods,
        span as i64,
        timebase,
        runs,
        m,
    ))
}

#[wasm_bindgen(js_name = formatValue)]
pub fn format_value(
    value: f64,
    resolution: Option<f64>,
    unit: &str,
    significant: Option<u32>,
) -> Answer<String> {
    finite(readouts::format_value(value, resolution, unit, significant))
}

#[wasm_bindgen(js_name = formatDifference)]
pub fn format_difference(
    a: f64,
    b: f64,
    resolution: Option<f64>,
    unit: &str,
    significant: Option<u32>,
) -> Answer<String> {
    finite(readouts::format_difference(
        a,
        b,
        resolution,
        unit,
        significant,
    ))
}

#[wasm_bindgen(js_name = formatTick)]
pub fn format_tick(tn: f64, td: f64, mn: f64, md: f64) -> Answer<String> {
    Ok(readouts::format_tick(ratio(tn, td)?, ratio(mn, md)?))
}

/// The place of a tick's leading digit (`readouts::tick_place`).
#[wasm_bindgen(js_name = tickPlace)]
pub fn tick_place(tn: f64, td: f64, sn: f64, sd: f64) -> Answer<i32> {
    Ok(readouts::tick_place(ratio(tn, td)?, ratio(sn, sd)?))
}

/// `n / d` in units of 10^`p`, rounded; none past an i128.
#[wasm_bindgen(js_name = roundAt)]
pub fn round_at(n: i128, d: i128, p: i32) -> Option<i128> {
    readouts::round_at(n, d, p)
}

/// `scaled` × 10^`p` seconds, in the unit `like` × 10^`place` reads in.
#[wasm_bindgen(js_name = formatTimeLike)]
pub fn format_time_like(scaled: i128, p: i32, like: i128, place: i32) -> String {
    let unit = readouts::unit_for(like, place, readouts::TIME_UNITS);
    readouts::format_scaled(scaled, p, readouts::TIME_UNITS, Some(unit))
}

#[wasm_bindgen(js_name = formatCount)]
pub fn format_count(n: f64) -> String {
    readouts::format_count(n as i64)
}

#[wasm_bindgen(js_name = formatBytes)]
pub fn format_bytes(n: f64) -> String {
    readouts::format_bytes(n as u64)
}

/// The top mark's text, then the bottom's.
#[wasm_bindgen(js_name = formatMarks)]
pub fn format_marks(top: f64, bottom: f64, place: i32, unit: &str) -> Answer<Vec<String>> {
    let (top, bottom) = finite(readouts::format_marks(top, bottom, place, unit))?;
    Ok(vec![top, bottom])
}

#[wasm_bindgen(js_name = formatMarksSaid)]
pub fn format_marks_said(top: f64, bottom: f64, place: i32, unit: &str) -> Answer<String> {
    finite(readouts::format_marks_said(top, bottom, place, unit))
}

#[wasm_bindgen(js_name = widestMark)]
pub fn widest_mark(unit: &str) -> String {
    readouts::widest_mark(unit)
}

/// `ticks` and the gaps' ends, each a tick and the level from there, as a channel's edges.
fn edges(level: bool, ticks: &[f64], gap_ends: &[f64], m: Ratio) -> SourceEdges {
    let ticks = ticks.iter().map(|&t| t as i64).collect();
    let gap_ends = (gap_ends.as_chunks::<2>().0.iter())
        .map(|&[at, level]| (at as i64, level != 0.0))
        .collect();
    SourceEdges::new(level, ticks, gap_ends, m)
}

/// The count, the median (NaN for none), the least and the most, then the running clock's periods,
/// runs and span. None where there's no full period.
#[wasm_bindgen(js_name = periodStats)]
pub fn period_stats(level: bool, ticks: &[f64], gap_ends: &[f64]) -> Option<Vec<f64>> {
    readouts::period_stats(&edges(level, ticks, gap_ends, Ratio::ONE)).map(|s| {
        vec![
            s.count as f64,
            s.source_median.map_or(f64::NAN, |t| t as f64),
            s.source_min as f64,
            s.source_max as f64,
            s.used as f64,
            s.runs as f64,
            s.source_span as f64,
        ]
    })
}

/// The reading's value, then its note. None where the span has too few edges to say anything.
#[wasm_bindgen(js_name = measureReading)]
pub fn measure_reading(
    what: &str,
    level: bool,
    ticks: &[f64],
    gap_ends: &[f64],
    timebase: &[f64],
    m: &[f64],
) -> Answer<Option<Vec<String>>> {
    let what = match what {
        "rate" => Measure::Rate,
        "period" => Measure::Period,
        _ => Measure::Duration,
    };
    let (&[tn, td], &[mn, md]) = (timebase, m) else {
        return Err(JsError::new("a ratio has two terms"));
    };
    let edges = edges(level, ticks, gap_ends, ratio(mn, md)?);
    let read = readouts::measure_reading(what, &edges, ratio(tn, td)?);
    Ok(read.map(|r| vec![r.value, r.note]))
}

/// `clockNote` of a clock that kept `used` of `count` periods, `median` whether it has one.
#[wasm_bindgen(js_name = clockNote)]
pub fn clock_note(count: f64, used: f64, median: bool) -> String {
    readouts::periods_note(count as u64, used as u64, median)
}

fn range(lo: f64, hi: f64) -> ValueRange {
    ValueRange { lo, hi }
}

fn pair(r: ValueRange) -> Vec<f64> {
    vec![r.lo, r.hi]
}

fn limits(lim: &[f64]) -> Answer<ScaleLimits> {
    let &[lo, hi, min_span, max_span] = lim else {
        return Err(JsError::new("a scale's limits are four numbers"));
    };
    Ok(ScaleLimits {
        whole: range(lo, hi),
        min_span,
        max_span,
    })
}

/// The least and the most a scale may span.
#[wasm_bindgen(js_name = scaleLimits)]
pub fn scale_limits(lo: f64, hi: f64, resolution: Option<f64>) -> Vec<f64> {
    let lim = scale::scale_limits(range(lo, hi), resolution);
    vec![lim.min_span, lim.max_span]
}

#[wasm_bindgen(js_name = clampRange)]
pub fn clamp_range(lo: f64, hi: f64, lim: &[f64]) -> Answer<Vec<f64>> {
    Ok(pair(scale::clamp_range(range(lo, hi), &limits(lim)?)))
}

#[wasm_bindgen(js_name = zoomRange)]
pub fn zoom_range(lo: f64, hi: f64, at: f64, factor: f64, lim: &[f64]) -> Answer<Vec<f64>> {
    let r = scale::zoom_range(range(lo, hi), at, factor, &limits(lim)?);
    Ok(pair(r))
}

#[wasm_bindgen(js_name = moveRange)]
pub fn move_range(lo: f64, hi: f64, by: f64, lim: &[f64]) -> Answer<Vec<f64>> {
    Ok(pair(scale::move_range(range(lo, hi), by, &limits(lim)?)))
}

#[wasm_bindgen(js_name = fitRange)]
pub fn fit_range(min: f64, max: f64, lim: &[f64]) -> Answer<Option<Vec<f64>>> {
    Ok(scale::fit_range(min, max, &limits(lim)?).map(pair))
}

/// The low end, the high end and the marks' decimal place.
#[wasm_bindgen]
pub fn rounded(lo: f64, hi: f64, resolution: Option<f64>) -> Option<Vec<f64>> {
    scale::rounded(range(lo, hi), resolution).map(|r| vec![r.lo, r.hi, f64::from(r.place)])
}

/// The top mark, the bottom one and their decimal place.
#[wasm_bindgen(js_name = rangeMarks)]
pub fn range_marks(lo: f64, hi: f64, resolution: Option<f64>) -> Option<Vec<f64>> {
    scale::range_marks(range(lo, hi), resolution).map(|m| vec![m.top, m.bottom, f64::from(m.place)])
}

#[wasm_bindgen(js_name = edgePlace)]
pub fn edge_place(lo: f64, hi: f64, resolution: Option<f64>) -> Option<i32> {
    scale::edge_place(range(lo, hi), resolution)
}

/// Each mark's value, then 1 where its label goes under its rule.
#[wasm_bindgen(js_name = markPlaces)]
pub fn mark_places(lo: f64, hi: f64, top: f64, bottom: f64) -> Vec<f64> {
    let marks = Marks {
        top,
        bottom,
        place: 0,
    };
    (scale::mark_places(range(lo, hi), &marks).into_iter())
        .flat_map(|(value, under)| [value, f64::from(u8::from(under))])
        .collect()
}

/// Each of the axis's marks: its tick, its place, its label and the label's width, one after another.
#[wasm_bindgen(js_name = timeAxis)]
pub fn time_axis(
    start: f64,
    end: f64,
    width: f64,
    tn: f64,
    td: f64,
    measure: &Function,
    gap: f64,
) -> Answer<Array> {
    let measured = |label: &str| {
        let w = measure.call1(&JsValue::NULL, &label.into());
        w.ok().and_then(|w| w.as_f64()).unwrap_or(0.0) as f32
    };
    let axis = axis::time_axis(start, end, width, ratio(tn, td)?, measured, gap);
    let out = Array::new();
    for t in axis.ticks {
        out.push(&t.tick.into());
        out.push(&t.x.into());
        out.push(&t.label.into());
        out.push(&f64::from(t.width).into());
    }
    Ok(out)
}
