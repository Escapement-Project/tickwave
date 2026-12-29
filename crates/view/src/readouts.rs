//! Readouts: times, rates and values shown with the digits their source supports and no more.
//! A port of web/src/readouts.ts, with the same inputs and outputs.
//!
//! Arithmetic is exact (rationals of i128), so a digit count never depends on how a float
//! happened to round. A number is shown by rounding it at a "place", a power of ten; the place is
//! chosen from the number's resolution, and the unit from the rounded number's magnitude. An f64
//! goes in as the decimal it prints as, its shortest round-trip digits, as the web's `String(x)`
//! gives them.
//!
//! Every number on the way is held to i128: a figure whose arithmetic would pass it reads `PAST`.
//! The web's readouts refuse at the same steps: an f64's numerator or denominator, a rounding's
//! scaled numerator or denominator, and the products a rate or a mean period places its digits
//! by. A rounding's quotient, at most its scaled numerator, never passes it.

use std::borrow::Cow;
use std::cmp::Ordering;

use escapement_tickwave_format::header::SourceHeader;
use escapement_tickwave_format::mapping::axis_ratio;
use escapement_tickwave_format::model::{Exact, Ratio};
use escapement_tickwave_format::units;

use crate::js;

pub const NBSP: char = '\u{a0}';
pub const MINUS: char = '\u{2212}';

/// A unit and the power of ten it stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit {
    pub exp: i32,
    pub name: Cow<'static, str>,
}

const fn unit(exp: i32, name: &'static str) -> Unit {
    Unit {
        exp,
        name: Cow::Borrowed(name),
    }
}

pub const TIME_UNITS: &[Unit] = &[
    unit(0, "s"),
    unit(-3, "ms"),
    unit(-6, "µs"),
    unit(-9, "ns"),
    unit(-12, "ps"),
];

pub const RATE_UNITS: &[Unit] = &[
    unit(9, "GHz"),
    unit(6, "MHz"),
    unit(3, "kHz"),
    unit(0, "Hz"),
];

/// A value's unit under each SI prefix, largest first. One that has a prefix already gives it up:
/// thousandths of `mA` are `µA`.
pub fn prefixed_units(unit: &str) -> Vec<Unit> {
    let (has, base) = units::split(unit);
    (units::PREFIXES.iter())
        .map(|(exp, prefix)| Unit {
            exp: exp - has,
            name: format!("{prefix}{base}").into(),
        })
        .collect()
}

/// What a figure reads where a step of its arithmetic would pass i128.
pub const PAST: &str = "\u{2013}";

fn pow10(e: u32) -> Option<i128> {
    10i128.checked_pow(e)
}

/// `x` × 10^e; None past i128.
fn scaled(x: i128, e: u32) -> Option<i128> {
    match x {
        0 => Some(0),
        _ => x.checked_mul(pow10(e)?),
    }
}

/// Exactly the decimal a finite number prints as, as a fraction n / d with d > 0. None for a
/// number that isn't finite, or whose numerator or denominator passes i128.
pub fn rational(x: f64) -> Option<(i128, i128)> {
    if !x.is_finite() {
        return None;
    }
    if x == 0.0 {
        return Some((0, 1));
    }
    let (digits, n) = js::shortest(x);
    let num: i128 = digits.parse().expect("decimal digits");
    let e = n - digits.len() as i32;
    let (num, den) = match e >= 0 {
        true => (scaled(num, e.unsigned_abs())?, 1),
        false => (num, scaled(1, e.unsigned_abs())?),
    };
    Some((if x < 0.0 { -num } else { num }, den))
}

/// Whether n/d is below 10^p, for n, d > 0. Divided, never multiplied, so nothing passes u128:
/// for whole numbers, n < d × 10^p exactly when ⌊n / 10^p⌋ < d, and n × 10^q < d when
/// n < ⌈d / 10^q⌉.
fn below_pow10(n: u128, d: u128, p: i32) -> bool {
    let t = 10u128.pow(p.unsigned_abs());
    if p >= 0 { n / t < d } else { n < d.div_ceil(t) }
}

/// The exponent of the largest power of ten not larger than n/d, for n/d > 0.
///
/// # Panics
///
/// If n or d is not positive.
pub fn place_of(n: u128, d: u128) -> i32 {
    assert!(n > 0 && d > 0, "place_of needs a positive ratio");
    // The difference in digit counts is the place or one above it, never below.
    let mut p = n.ilog10() as i32 - d.ilog10() as i32;
    if below_pow10(n, d, p) {
        p -= 1;
    }
    p
}

/// n / (d × 10^p), rounded to an integer, halves away from zero. Requires d > 0. None where
/// d × 10^p or n × 10^-p passes i128.
pub fn round_at(n: i128, d: i128, p: i32) -> Option<i128> {
    let (a, b) = match p >= 0 {
        true => (n, scaled(d, p.unsigned_abs())?),
        false => (scaled(n, p.unsigned_abs())?, d),
    };
    let (abs, b) = (a.unsigned_abs(), b.unsigned_abs());
    let r = abs % b;
    let q = abs / b + u128::from(r >= b - r);
    match a < 0 {
        true => 0i128.checked_sub_unsigned(q),
        false => i128::try_from(q).ok(),
    }
}

fn digits_at(scaled: i128, p: i32, unit: &Unit) -> String {
    let mut s = scaled.unsigned_abs().to_string();
    if p >= unit.exp {
        if s != "0" {
            s.push_str(&"0".repeat((p - unit.exp) as usize));
        }
    } else {
        let decimals = (unit.exp - p) as usize;
        if s.len() < decimals + 1 {
            s = format!("{}{s}", "0".repeat(decimals + 1 - s.len()));
        }
        s.insert(s.len() - decimals, '.');
    }
    let sign = if scaled < 0 {
        MINUS.to_string()
    } else {
        String::new()
    };
    format!("{sign}{s}{NBSP}{}", unit.name)
}

/// The unit for `scaled` × 10^p: the largest not above its magnitude.
pub fn unit_for(scaled: i128, p: i32, units: &[Unit]) -> &Unit {
    let last = units.last().expect("at least one unit");
    if scaled == 0 {
        return units.iter().find(|u| u.exp <= p).unwrap_or(last);
    }
    let abs = scaled.unsigned_abs();
    units
        .iter()
        .find(|u| {
            let step = u.exp - p;
            // A power past i128 is past every magnitude.
            step <= 0 || pow10(step.unsigned_abs()).is_some_and(|t| abs >= t.unsigned_abs())
        })
        .unwrap_or(last)
}

/// `scaled` × 10^p, in `unit` or the unit its magnitude picks.
pub fn format_scaled(scaled: i128, p: i32, units: &[Unit], unit: Option<&Unit>) -> String {
    digits_at(
        scaled,
        p,
        unit.unwrap_or_else(|| unit_for(scaled, p, units)),
    )
}

fn big(x: impl Into<i128>) -> i128 {
    x.into()
}

/// The product of `factors`, each at least 1; None past i128.
fn product(factors: &[i128]) -> Option<i128> {
    (factors.iter()).try_fold(1i128, |p, &f| p.checked_mul(f))
}

/// `place_of` the product of `n` over that of `d`; None where either passes i128.
fn place_by(n: &[i128], d: &[i128]) -> Option<i32> {
    Some(place_of(
        product(n)?.unsigned_abs(),
        product(d)?.unsigned_abs(),
    ))
}

/// The place of one tick: the largest power of ten not larger than a tick's length. An interval
/// is a whole number of ticks, so its last digit sits here. At 1 GS/s that is 1 ns; at 200 kS/s
/// (5 us) it is 1 us, and every interval is then exact at that place. `step` is the ticks one
/// tick of the reading's source spans, its `m` (FORMAT.md, "Times"): 1 for a recording of one
/// source, a ratio where a source's tick is not a whole number of the recording's.
pub fn tick_place(timebase: Ratio, step: Ratio) -> i32 {
    let wide = |a: u64, b: u64| u128::from(a) * u128::from(b);
    place_of(
        wide(timebase.den(), step.num()),
        wide(timebase.num(), step.den()),
    )
}

/// The step of a time tied to no channel, `tick_place`'s: the finest of `sources`' ticks, in ticks of
/// the recording at `timebase`. The web's `readingStep` over no channels.
pub fn finest_step(timebase: Ratio, sources: &[SourceHeader]) -> Ratio {
    (sources.iter())
        .filter_map(|s| axis_ratio(s.stretch.unwrap_or(Ratio::ONE), timebase, s.timebase))
        .reduce(|a, b| if b.less_than(a) { b } else { a })
        .unwrap_or(Ratio::ONE)
}

/// An interval of a whole number of ticks: 1234567 ticks at 1 GS/s is 1.234567 ms. `step` is
/// the ticks one tick of the reading's source spans, where a merged recording ticks finer than
/// its sources: the last digit sits at the source's tick.
pub fn format_interval(ticks: i64, timebase: Ratio, step: Ratio) -> String {
    let p = tick_place(timebase, step);
    match round_at(big(ticks) * big(timebase.den()), big(timebase.num()), p) {
        Some(scaled) => format_scaled(scaled, p, TIME_UNITS, None),
        None => PAST.into(),
    }
}

/// `format_interval` of a number of ticks that need not be whole, as a crowded pixel's time is
/// where an end of the channel's data cuts it.
pub fn format_part_interval(ticks: f64, timebase: Ratio, step: Ratio) -> String {
    let p = tick_place(timebase, step);
    let scaled = rational(ticks).and_then(|(n, d)| {
        let n = n.checked_mul(big(timebase.den()))?;
        round_at(n, d.checked_mul(big(timebase.num()))?, p)
    });
    match scaled {
        Some(scaled) => format_scaled(scaled, p, TIME_UNITS, None),
        None => PAST.into(),
    }
}

/// An interval of `ticks` of a source's own ticks, each `m` of the recording's, to the digit of
/// the source's tick: a channel's move or kept span, which its header states in its source's
/// ticks.
pub fn format_source_interval(ticks: i64, timebase: Ratio, m: Ratio) -> String {
    let p = tick_place(timebase, m);
    let n = big(ticks)
        .checked_mul(big(m.num()))
        .and_then(|n| n.checked_mul(big(timebase.den())));
    let d = big(m.den()).checked_mul(big(timebase.num()));
    match n.zip(d).and_then(|(n, d)| round_at(n, d, p)) {
        Some(scaled) => format_scaled(scaled, p, TIME_UNITS, None),
        None => PAST.into(),
    }
}

/// How long one of a source's ticks lasts, `m` of the recording's. The header states it as a ratio,
/// so it isn't read to a tick: four figures, or fewer where those say it exactly, 2.5 ns at 400 MHz.
pub fn format_tick(timebase: Ratio, m: Ratio) -> String {
    let digits = || {
        let n = big(m.num()).checked_mul(big(timebase.den()))?;
        let d = big(m.den()).checked_mul(big(timebase.num()))?;
        let mut p = value_place(n, d, None, None)?;
        let mut scaled = round_at(n, d, p)?;
        while scaled % 10 == 0 {
            (scaled, p) = (scaled / 10, p + 1);
        }
        Some(format_scaled(scaled, p, TIME_UNITS, None))
    };
    digits().unwrap_or_else(|| PAST.into())
}

/// A size in bytes, as the web's `formatBytes` writes it: "1023 bytes", "4.6 KiB", "373 KiB",
/// one decimal under 10 of a unit, GiB the largest. A half rounds up, as the web's `toFixed` and
/// `Math.round` take it.
pub fn format_bytes(n: u64) -> String {
    const UNITS: [&str; 3] = ["KiB", "MiB", "GiB"];
    let n = u128::from(n);
    let Some(u) = (0..UNITS.len()).rev().find(|&u| n >= 1 << (10 * (u + 1))) else {
        return format!("{n} bytes");
    };
    let unit = 1u128 << (10 * (u + 1));
    let unit_name = UNITS[u];
    if n < 10 * unit {
        let tenths = (20 * n + unit) / (2 * unit);
        format!("{}.{}{NBSP}{unit_name}", tenths / 10, tenths % 10)
    } else {
        format!("{}{NBSP}{unit_name}", (2 * n + unit) / (2 * unit))
    }
}

/// An interval of a whole number of ticks as a plain decimal in `unit`, one of `TIME_UNITS`'
/// names, to the digit `format_interval` writes, in ASCII: for a file a spreadsheet reads as a
/// number. None for a unit `TIME_UNITS` doesn't name.
pub fn plain_interval(ticks: i64, timebase: Ratio, step: Ratio, unit: &str) -> Option<String> {
    let u = TIME_UNITS.iter().find(|u| u.name == unit)?;
    let p = tick_place(timebase, step);
    let Some(scaled) = round_at(big(ticks) * big(timebase.den()), big(timebase.num()), p) else {
        return Some(PAST.into());
    };
    let text = format_scaled(scaled, p, TIME_UNITS, Some(u));
    Some((text.trim_end_matches(unit).trim_end_matches(NBSP)).replace(MINUS, "-"))
}

/// An interval to three significant figures, for a summary line: 927888190 ticks at 1 GS/s is
/// 928 ms. Never finer than one tick.
pub fn format_brief(ticks: i64, timebase: Ratio, step: Ratio) -> String {
    let n = big(ticks.unsigned_abs()) * big(timebase.den());
    let d = big(timebase.num());
    let tick = tick_place(timebase, step);
    if n == 0 {
        return format_scaled(0, tick, TIME_UNITS, None);
    }
    let mut p = (place_of(n.unsigned_abs(), d.unsigned_abs()) - 2).max(tick);
    let Some(mut scaled) = round_at(n, d, p) else {
        return PAST.into();
    };
    // Rounding up can add a digit (999.6 ms to 1000 ms): one place coarser then.
    if scaled >= 1000 {
        p += 1;
        let Some(again) = round_at(n, d, p) else {
            return PAST.into();
        };
        scaled = again;
    }
    let scaled = if ticks < 0 { -scaled } else { scaled };
    format_scaled(scaled, p, TIME_UNITS, None)
}

/// The mean rate over `periods` periods that together span `span` ticks, in Hz with an SI
/// prefix. None unless all three counts are positive.
///
/// The digits: each edge is recorded at the first sample after it, so an edge's tick is late by
/// less than one tick, and a span between two edges is wrong by less than one tick. Over `runs`
/// separate runs of periods the total is wrong by less than `runs` ticks, so the rate
/// f = periods / span is uncertain by about f × runs / span. The last digit shown is at the
/// largest power of ten not larger than that uncertainty.
pub fn format_rate(
    periods: u64,
    span: i64,
    timebase: Ratio,
    runs: u64,
    step: Ratio,
) -> Option<String> {
    if periods == 0 || span <= 0 || runs == 0 {
        return None;
    }
    let digits = || {
        let n = big(periods).checked_mul(big(timebase.num()))?;
        let d = big(span) * big(timebase.den());
        // Each run's span is wrong by less than one tick of the source: `step` of these ticks.
        let p = place_by(
            &[n, big(runs), big(step.num())],
            &[d, big(span), big(step.den())],
        )?;
        Some(format_scaled(round_at(n, d, p)?, p, RATE_UNITS, None))
    };
    Some(digits().unwrap_or_else(|| PAST.into()))
}

/// `format_rate` over `span` of a source's own ticks, each `m` of the recording's: a rate read
/// within one channel. The span is wrong by less than `runs` of the source's ticks.
pub fn format_source_rate(
    periods: u64,
    span: i64,
    timebase: Ratio,
    runs: u64,
    m: Ratio,
) -> Option<String> {
    if periods == 0 || span <= 0 || runs == 0 {
        return None;
    }
    let digits = || {
        let n = product(&[big(periods), big(timebase.num()), big(m.den())])?;
        let d = product(&[big(span), big(timebase.den()), big(m.num())])?;
        let p = place_by(&[n, big(runs)], &[d, big(span)])?;
        Some(format_scaled(round_at(n, d, p)?, p, RATE_UNITS, None))
    };
    Some(digits().unwrap_or_else(|| PAST.into()))
}

/// The mean of `periods` periods that together span `span` of a source's own ticks, each `m` of
/// the recording's. By `format_rate`'s rule the span is wrong by less than `runs` ticks, so the
/// mean is uncertain by runs / periods ticks, and may carry digits finer than one tick.
pub fn format_source_mean_period(
    periods: u64,
    span: i64,
    timebase: Ratio,
    runs: u64,
    m: Ratio,
) -> Option<String> {
    if periods == 0 || span <= 0 || runs == 0 {
        return None;
    }
    let digits = || {
        let n = product(&[big(span), big(timebase.den()), big(m.num())])?;
        let d = product(&[big(periods), big(timebase.num()), big(m.den())])?;
        let p = place_by(&[big(runs), big(m.num()), big(timebase.den())], &[d])?;
        Some(format_scaled(round_at(n, d, p)?, p, TIME_UNITS, None))
    };
    Some(digits().unwrap_or_else(|| PAST.into()))
}

/// The place the value n/d reads to: that of one code step, step_n/step_d where there is one, or of
/// the last of its `significant` figures, whichever is coarser. Without a step it gets four figures
/// unless it states otherwise. Zero has no leading digit to count figures from: it keeps to the
/// code step where there is one. None past i128.
fn value_place(
    n: i128,
    d: i128,
    step: Option<(i128, i128)>,
    significant: Option<u32>,
) -> Option<i32> {
    let step = step.map(|(sn, sd)| place_of(sn.unsigned_abs(), sd.unsigned_abs()));
    let figures = significant.or(step.is_none().then_some(4));
    let Some(figures) = figures.filter(|_| n != 0) else {
        return Some(step.unwrap_or(0));
    };
    let p = place_of(n.unsigned_abs(), d.unsigned_abs()) - (figures as i32 - 1);
    if let Some(step) = step.filter(|&s| s > p) {
        return Some(step);
    }
    // Rounding up can add a figure (0.99996 to 1.0000): one place coarser then.
    let more = pow10(figures)
        .is_some_and(|t| round_at(n, d, p).is_some_and(|x| x.unsigned_abs() >= t.unsigned_abs()));
    Some(p + i32::from(more))
}

/// The value n/d to its place (`value_place`).
fn format_exact(
    n: i128,
    d: i128,
    step: Option<(i128, i128)>,
    unit: &str,
    significant: Option<u32>,
) -> Option<String> {
    let p = value_place(n, d, step, significant)?;
    Some(format_scaled(
        round_at(n, d, p)?,
        p,
        &prefixed_units(unit),
        None,
    ))
}

/// A value of an analog channel, to the digit of one code step (`resolution`), and to
/// `significant` figures where the channel states them, whichever is coarser. A source that
/// stored floating-point values states no resolution, and gets four significant figures unless
/// it states otherwise. None for a value or a resolution that isn't finite.
pub fn format_value(
    value: f64,
    resolution: Option<f64>,
    unit: &str,
    significant: Option<u32>,
) -> Option<String> {
    let resolution = resolution.filter(|&r| r > 0.0);
    if !value.is_finite() || resolution.is_some_and(|r| !r.is_finite()) {
        return None;
    }
    let digits = || {
        let (n, d) = rational(value)?;
        let step = match resolution {
            Some(r) => Some(rational(r)?),
            None => None,
        };
        format_exact(n, d, step, unit, significant)
    };
    Some(digits().unwrap_or_else(|| PAST.into()))
}

/// How far `b` lies from `a`, two values of an analog channel, to no finer a place than either reads
/// to (`format_value`, whose arguments the others are). None where `format_value` gives none for
/// one of them.
pub fn format_difference(
    a: f64,
    b: f64,
    resolution: Option<f64>,
    unit: &str,
    significant: Option<u32>,
) -> Option<String> {
    let resolution = resolution.filter(|&r| r > 0.0);
    if !(a.is_finite() && b.is_finite()) || resolution.is_some_and(|r| !r.is_finite()) {
        return None;
    }
    let digits = || {
        let step = match resolution {
            Some(r) => Some(rational(r)?),
            None => None,
        };
        let mut p = step.map(|(sn, sd)| place_of(sn.unsigned_abs(), sd.unsigned_abs()));
        for x in [a, b] {
            let (n, d) = rational(x)?;
            // A zero without a step has no place of its own.
            if n != 0 {
                let own = value_place(n, d, step, significant)?;
                p = Some(p.map_or(own, |p| p.max(own)));
            }
        }
        let (n, d) = rational(b - a)?;
        let p = p.unwrap_or(0);
        let scaled = round_at(n, d, p)?;
        Some(format_scaled(scaled, p, &prefixed_units(unit), None))
    };
    Some(digits().unwrap_or_else(|| PAST.into()))
}

/// The value of `code` on an `int` channel, `code × scale + offset`, exactly, with no f64 on the
/// way: to the digit of one code step, |scale|, and to `significant` figures where the channel
/// states them, whichever is coarser. An integer product's code and scale read the same way.
pub fn format_code(
    code: i128,
    scale: Exact,
    offset: Exact,
    unit: &str,
    significant: Option<u32>,
) -> String {
    let (sn, sd) = (big(scale.num()), big(scale.den()));
    let (on, od) = (big(offset.num()), big(offset.den()));
    let exact = || {
        let n = code
            .checked_mul(sn)?
            .checked_mul(od)?
            .checked_add(on * sd)?;
        let step = (sn != 0).then(|| (sn.abs(), sd));
        format_exact(n, sd * od, step, unit, significant)
    };
    exact().unwrap_or_else(|| PAST.into())
}

/// `n` with its digits grouped in threes, as `Intl.NumberFormat("en")` writes an integer.
pub fn format_count(n: i64) -> String {
    match n < 0 {
        true => format!("-{}", grouped(n.unsigned_abs())),
        false => grouped(n.unsigned_abs()),
    }
}

/// `format_count` of a count no sign can come with.
pub(crate) fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The most distinct periods a span's figures count, each value with how many times it occurs:
/// past it they keep a few numbers, however many periods the span holds. A clock's periods take
/// few values, so this is far past any clock's.
pub const DISTINCT_AT_MOST: usize = 1 << 21;

/// The edges a span's periods take from a recording before they let a group of blocks go, so the
/// memory they hold stays bounded however long the span.
pub(crate) const PIECE_EDGES: usize = 1 << 20;

/// The periods of a digital channel's running clock (ANNOTATIONS.md, "Measures"), its times in
/// the channel's source's ticks, each `m` of the recording's (FORMAT.md, "Sources"):
/// `format_source_interval` writes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PeriodStats {
    /// Periods between consecutive rising edges.
    pub count: u64,
    /// The median of an even count is the lower middle, so it is a period that occurred. None
    /// past `DISTINCT_AT_MOST` distinct periods (`PeriodCounter`).
    pub source_median: Option<i64>,
    pub source_min: i64,
    pub source_max: i64,
    /// The rising edges that the first of the shortest periods starts at, and the first of the
    /// longest.
    pub source_min_at: i64,
    pub source_max_at: i64,
    /// The running clock: the periods inside Tukey's fences. The fences keep a clock's jitter
    /// and quantisation, and drop pauses and stretched cycles that occur in fewer than a quarter
    /// of the periods. `used` periods, in `runs` runs of consecutive periods, summing to
    /// `source_span` ticks; a gap ends a run. Past `DISTINCT_AT_MOST` distinct periods no fence is
    /// set: every period, in a run between each two gaps.
    pub used: u64,
    pub runs: u64,
    pub source_span: i64,
}

/// The distinct values a tally counts as they come, before any batch: a clock's few periods.
const HOT: usize = 8;

/// The values a tally takes in a batch before its first merge.
const BATCH: usize = 1 << 16;

/// A sorted list of distinct values and how many times each occurs.
#[derive(Clone, Debug, Default)]
pub(crate) struct Counts {
    values: Vec<i64>,
    counts: Vec<u64>,
}

impl Counts {
    /// `values`, sorted in place, each distinct one and its count.
    fn of(values: &mut [i64]) -> Self {
        values.sort_unstable();
        let mut out = Self::default();
        for &p in values.iter() {
            match out.values.last() {
                Some(&v) if v == p => *out.counts.last_mut().expect("a count per value") += 1,
                _ => {
                    out.values.push(p);
                    out.counts.push(1);
                }
            }
        }
        out
    }

    /// Two as one.
    fn merged(a: &Self, b: &Self) -> Self {
        let n = a.values.len() + b.values.len();
        let mut out = Self {
            values: Vec::with_capacity(n),
            counts: Vec::with_capacity(n),
        };
        let (mut i, mut j) = (0, 0);
        while i < a.values.len() && j < b.values.len() {
            let (x, y) = (a.values[i], b.values[j]);
            let (value, count) = match x.cmp(&y) {
                Ordering::Less => {
                    i += 1;
                    (x, a.counts[i - 1])
                }
                Ordering::Greater => {
                    j += 1;
                    (y, b.counts[j - 1])
                }
                Ordering::Equal => {
                    (i, j) = (i + 1, j + 1);
                    (x, a.counts[i - 1] + b.counts[j - 1])
                }
            };
            out.values.push(value);
            out.counts.push(count);
        }
        for (rest, k) in [(a, i), (b, j)] {
            out.values.extend_from_slice(&rest.values[k..]);
            out.counts.extend_from_slice(&rest.counts[k..]);
        }
        out
    }

    /// How many distinct values there are.
    pub(crate) fn len(&self) -> usize {
        self.values.len()
    }

    /// How many values there are.
    pub(crate) fn total(&self) -> u64 {
        self.counts.iter().sum()
    }

    /// How many of the values are below `v`.
    pub(crate) fn below(&self, v: i64) -> u64 {
        let k = self.values.partition_point(|&x| x < v);
        self.counts[..k].iter().sum()
    }

    /// The sorted value at index `i`.
    pub(crate) fn at(&self, i: u64) -> i64 {
        let mut seen = 0;
        for (&value, &count) in self.values.iter().zip(&self.counts) {
            seen += count;
            if seen > i {
                return value;
            }
        }
        self.values.last().copied().unwrap_or_default()
    }
}

/// How many times each distinct value of a long list occurs, the values given in any order: a batch
/// at a time, sorted and merged. Past `at_most` distinct values it lets the counts go.
#[derive(Clone, Debug)]
pub(crate) struct Tally {
    at_most: usize,
    /// The values since the last merge, merged once it holds `batch_size`.
    batch: Vec<i64>,
    batch_size: usize,
    /// Up to `HOT` distinct values since the last merge, each with its count, kept out of the
    /// batch; `hit` the one the last value was.
    hot: [(i64, u64); HOT],
    hot_len: usize,
    hit: usize,
    /// The counts merged so far: None past the cap.
    counts: Option<Counts>,
}

impl Tally {
    pub(crate) fn new(at_most: usize) -> Self {
        Self {
            at_most,
            batch: Vec::new(),
            batch_size: BATCH,
            hot: [(0, 0); HOT],
            hot_len: 0,
            hit: 0,
            counts: Some(Counts::default()),
        }
    }

    #[inline]
    pub(crate) fn add(&mut self, v: i64) {
        if self.counts.is_none() {
            return;
        }
        if self.hit < self.hot_len && self.hot[self.hit].0 == v {
            self.hot[self.hit].1 += 1;
            return;
        }
        self.other(v);
    }

    /// Value `v` counted where it isn't the hot one the last value was: another hot one, a new hot
    /// one, or the batch's.
    #[inline(never)]
    fn other(&mut self, v: i64) {
        if let Some(k) = self.hot[..self.hot_len].iter().position(|h| h.0 == v) {
            self.hot[k].1 += 1;
            self.hit = k;
            return;
        }
        if self.hot_len < HOT {
            self.hot[self.hot_len] = (v, 1);
            self.hit = self.hot_len;
            self.hot_len += 1;
            return;
        }
        if self.batch.len() == self.batch_size {
            self.merge();
            if self.counts.is_none() {
                return;
            }
        }
        self.batch.push(v);
    }

    /// The batch and the hot values merged into the counts; a batch at least as long as the counts
    /// after.
    fn merge(&mut self) {
        let Some(counts) = &self.counts else {
            return;
        };
        let mut hot = self.hot[..self.hot_len].to_vec();
        hot.sort_unstable_by_key(|h| h.0);
        let hot = Counts {
            values: hot.iter().map(|h| h.0).collect(),
            counts: hot.iter().map(|h| h.1).collect(),
        };
        let all = Counts::merged(&Counts::merged(counts, &hot), &Counts::of(&mut self.batch));
        self.batch.clear();
        (self.hot_len, self.hit) = (0, 0);
        if all.values.len() > self.at_most {
            (self.counts, self.batch) = (None, Vec::new());
            return;
        }
        self.batch_size = self.batch_size.max(all.values.len().next_power_of_two());
        self.counts = Some(all);
    }

    /// The counts of every value so far; None past `at_most` distinct ones.
    pub(crate) fn counts(&mut self) -> Option<&Counts> {
        self.merge();
        self.counts.as_ref()
    }
}

/// The second pass's state, once `PeriodCounter::fences` set the fences.
#[derive(Clone, Debug)]
struct Fence {
    lo: f64,
    hi: f64,
    rising: bool,
    last: Option<i64>,
    in_run: bool,
    used: u64,
    runs: u64,
    span: i64,
}

/// A span's periods, rising edge to rising edge, in two passes over its edges in order, as a
/// reader that walks a span's blocks without joining their edges takes them. The first pass
/// (`edge`) counts each distinct period, a batch at a time, sorted and merged: from the counts
/// come the median and Tukey's fences, at their indices among the periods sorted. The second
/// (`again`), once `fences` has set them, finds the periods inside them in order: how many, in how
/// many runs, and their sum. Past `distinct_at_most` distinct periods the counts are dropped, no
/// second pass is wanted, and only the count, least, most, sum and runs are kept. Each gap's end
/// in the span goes to `gap`, in order with the edges, in both passes: no period spans a gap.
/// Edges are given in the channel's source's ticks.
#[derive(Clone, Debug)]
pub struct PeriodCounter {
    level: bool,
    rising: bool,
    last: Option<i64>,
    count: u64,
    /// The first shortest period and the first longest, each with where it starts.
    min: (i64, i64),
    max: (i64, i64),
    /// The periods' sum, and how many runs between gaps they came in: a period since the last
    /// gap when `in_run`.
    sum: i64,
    runs: u64,
    in_run: bool,
    tally: Tally,
    fence: Option<Fence>,
}

impl PeriodCounter {
    /// A counter whose first edge leaves `level`, keeping each distinct period's count up to
    /// `distinct_at_most` distinct periods (`DISTINCT_AT_MOST` for a readout's).
    pub fn new(level: bool, distinct_at_most: usize) -> Self {
        Self {
            level,
            rising: !level,
            last: None,
            count: 0,
            min: (i64::MAX, 0),
            max: (i64::MIN, 0),
            sum: 0,
            runs: 0,
            in_run: false,
            tally: Tally::new(distinct_at_most),
            fence: None,
        }
    }

    /// The first pass's next edge.
    #[inline]
    pub fn edge(&mut self, tick: i64) {
        if self.rising {
            if let Some(last) = self.last {
                self.period(last, tick - last);
            }
            self.last = Some(tick);
        }
        self.rising = !self.rising;
    }

    /// A gap's end, in order with the edges, at the same place in both passes: the level is
    /// `level` from there, and the last rising edge before the gap starts no period. A gap end and
    /// an edge never share a tick: no edge lies at a gap's end (FORMAT.md, "Gaps").
    pub fn gap(&mut self, level: bool) {
        let (last, rising, in_run) = match &mut self.fence {
            Some(f) => (&mut f.last, &mut f.rising, &mut f.in_run),
            None => (&mut self.last, &mut self.rising, &mut self.in_run),
        };
        (*last, *rising, *in_run) = (None, !level, false);
    }

    /// The next period, `p` long from `at`.
    fn period(&mut self, at: i64, p: i64) {
        self.count += 1;
        if p < self.min.0 {
            self.min = (p, at);
        }
        if p > self.max.0 {
            self.max = (p, at);
        }
        self.sum += p;
        if !self.in_run {
            self.runs += 1;
        }
        self.in_run = true;
        self.tally.add(p);
    }

    /// Ends the first pass. Whether a second pass over the same edges is wanted, with `again`:
    /// not where the span has fewer than two rising edges, nor past `distinct_at_most` distinct
    /// periods.
    pub fn fences(&mut self) -> bool {
        let n = self.count;
        let Some(counts) = self.tally.counts().filter(|_| n > 0) else {
            return false;
        };
        // Tukey's fences: Q1 = p[⌊(n − 1)/4⌋], Q3 = p[⌈3(n − 1)/4⌉], IQR at least one tick, the
        // source's.
        let q1 = counts.at((n - 1) / 4);
        let q3 = counts.at((3 * u128::from(n - 1)).div_ceil(4) as u64);
        let iqr = (q3 - q1).max(1);
        self.fence = Some(Fence {
            lo: q1 as f64 - 1.5 * iqr as f64,
            hi: q3 as f64 + 1.5 * iqr as f64,
            rising: !self.level,
            last: None,
            in_run: false,
            used: 0,
            runs: 0,
            span: 0,
        });
        true
    }

    /// The second pass's next edge, once `fences` gave true; nothing before.
    pub fn again(&mut self, tick: i64) {
        let Some(f) = &mut self.fence else {
            return;
        };
        if f.rising {
            if let Some(last) = f.last {
                let p = tick - last;
                if p as f64 >= f.lo && p as f64 <= f.hi {
                    f.used += 1;
                    f.span += p;
                    if !f.in_run {
                        f.runs += 1;
                    }
                    f.in_run = true;
                } else {
                    f.in_run = false;
                }
            }
            f.last = Some(tick);
        }
        f.rising = !f.rising;
    }

    /// The figures, once `fences` and any second pass are done. Past the cap, or before `fences`,
    /// they have no median and no fence. None where the edges held fewer than two rising edges.
    pub fn stats(&self) -> Option<PeriodStats> {
        let count = self.count;
        if count == 0 {
            return None;
        }
        let ((min, min_at), (max, max_at)) = (self.min, self.max);
        let (Some(counts), Some(f)) = (&self.tally.counts, &self.fence) else {
            return Some(PeriodStats {
                count,
                source_median: None,
                source_min: min,
                source_max: max,
                source_min_at: min_at,
                source_max_at: max_at,
                used: count,
                runs: self.runs,
                source_span: self.sum,
            });
        };
        Some(PeriodStats {
            count,
            source_median: Some(counts.at((count - 1) / 2)),
            source_min: min,
            source_max: max,
            source_min_at: min_at,
            source_max_at: max_at,
            used: f.used,
            runs: f.runs,
            source_span: f.span,
        })
    }
}

/// A digital channel's edges over a span in its source's ticks, as `Recording::source_edges`
/// reads them.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SourceEdges {
    /// The level before the first edge.
    pub level: bool,
    pub ticks: Vec<i64>,
    /// The ends of the span's gaps, each its tick and the level from there, in order.
    pub gap_ends: Vec<(i64, bool)>,
    /// How many of the recording's ticks one of the source's lasts.
    pub m: Ratio,
}

impl SourceEdges {
    pub fn new(level: bool, ticks: Vec<i64>, gap_ends: Vec<(i64, bool)>, m: Ratio) -> Self {
        Self {
            level,
            ticks,
            gap_ends,
            m,
        }
    }
}

/// Periods measured rising edge to rising edge: no period spans a gap. None when there are fewer
/// than two rising edges with no gap between them. Past `DISTINCT_AT_MOST` distinct periods
/// (`PeriodCounter`) the median is None and no fence is set.
pub fn period_stats(edges: &SourceEdges) -> Option<PeriodStats> {
    let SourceEdges {
        level,
        ticks,
        gap_ends,
        ..
    } = edges;
    let mut counter = PeriodCounter::new(*level, DISTINCT_AT_MOST);
    let rest = feed(&mut counter, ticks, gap_ends, PeriodCounter::edge);
    rest.for_each(|&(_, level)| counter.gap(level));
    if counter.fences() {
        let rest = feed(&mut counter, ticks, gap_ends, PeriodCounter::again);
        rest.for_each(|&(_, level)| counter.gap(level));
    }
    counter.stats()
}

/// `ticks` to `counter` through `pass`, and each of `gap_ends` before the first edge past it.
/// Gives the gap ends after the last edge.
pub(crate) fn feed<'a>(
    counter: &mut PeriodCounter,
    ticks: &[i64],
    gap_ends: &'a [(i64, bool)],
    mut pass: impl FnMut(&mut PeriodCounter, i64),
) -> std::slice::Iter<'a, (i64, bool)> {
    let (mut rest, mut next) = (ticks, 0);
    // The edges up to each gap end, then the gap end where an edge comes after it.
    while let Some(&(at, level)) = gap_ends.get(next) {
        let (before, after) = rest.split_at(rest.partition_point(|&t| t < at));
        before.iter().for_each(|&t| pass(counter, t));
        rest = after;
        if rest.is_empty() {
            break;
        }
        counter.gap(level);
        next += 1;
    }
    rest.iter().for_each(|&t| pass(counter, t));
    gap_ends[next..].iter()
}

/// The running clock's rate, with its digits, `m` the channel's source's. None where the periods it
/// keeps span no time.
pub fn format_clock_rate(s: &PeriodStats, timebase: Ratio, m: Ratio) -> Option<String> {
    format_source_rate(s.used, s.source_span, timebase, s.runs, m)
}

/// The running clock's period, as `format_clock_rate`.
pub fn format_clock_period(s: &PeriodStats, timebase: Ratio, m: Ratio) -> Option<String> {
    format_source_mean_period(s.used, s.source_span, timebase, s.runs, m)
}

/// "mean of 31 of 32 periods", "mean of 7 periods" when it kept them all, "one of 7 periods",
/// "one period"; past `DISTINCT_AT_MOST` distinct periods, "mean of 3,000,000 periods: no median,
/// and pauses not set aside, past 2,097,152 distinct periods".
pub fn clock_note(s: &PeriodStats) -> String {
    let count = |n: u64| format_count(n as i64);
    if s.source_median.is_none() {
        return format!(
            "mean of {} periods: no median, and pauses not set aside, past {} distinct periods",
            count(s.count),
            count(DISTINCT_AT_MOST as u64)
        );
    }
    if s.used == 1 {
        return if s.count == 1 {
            "one period".into()
        } else {
            format!("one of {} periods", count(s.count))
        };
    }
    if s.used == s.count {
        format!("mean of {} periods", count(s.count))
    } else {
        format!("mean of {} of {} periods", count(s.used), count(s.count))
    }
}

/// Edges in [start, end) of an ascending tick array.
pub fn count_edges(ticks: &[i64], start: i64, end: i64) -> usize {
    let lower = |x: i64| ticks.partition_point(|&t| t < x);
    lower(end).saturating_sub(lower(start))
}

/// A value known to be a multiple of 10^place (an axis label), in `unit` with an SI prefix.
/// None for a value that isn't finite.
pub fn format_at(value: f64, place: i32, unit: &str) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    let scaled = rational(value).and_then(|(n, d)| round_at(n, d, place));
    Some(match scaled {
        Some(s) => format_scaled(s, place, &prefixed_units(unit), None),
        None => PAST.into(),
    })
}

/// A value range's two marks, each a multiple of 10^place (an axis's labels), in the one unit the
/// larger magnitude picks, so both read alike: 0 to 2.0 mA is "2.0 mA" and "0.0 mA". None for a
/// mark that isn't finite; both read `PAST` where either one's arithmetic passes i128.
pub fn format_marks(top: f64, bottom: f64, place: i32, unit: &str) -> Option<(String, String)> {
    if !top.is_finite() || !bottom.is_finite() {
        return None;
    }
    let scaled = |v: f64| rational(v).and_then(|(n, d)| round_at(n, d, place));
    let (Some(t), Some(b)) = (scaled(top), scaled(bottom)) else {
        return Some((PAST.into(), PAST.into()));
    };
    let units = prefixed_units(unit);
    let larger = t.unsigned_abs().max(b.unsigned_abs());
    let larger = if t.unsigned_abs() == larger { t } else { b };
    let u = unit_for(larger, place, &units);
    Some((
        format_scaled(t, place, &units, Some(u)),
        format_scaled(b, place, &units, Some(u)),
    ))
}

/// The widest a scale's mark in `unit` reads, which a names column keeps room for whatever range
/// the scale shows, so a zoom, a move or a fit of it leaves the plot where it is.
pub fn widest_mark(unit: &str) -> String {
    format!("{MINUS}888.888{NBSP}M{unit}")
}

/// What a scale's marks say, as its accessible name reads them: "{bottom} to {top}", each as
/// `format_marks` reads it, or the one value where the two meet. None where `format_marks` gives
/// none.
pub fn format_marks_said(top: f64, bottom: f64, place: i32, unit: &str) -> Option<String> {
    let (t, b) = format_marks(top, bottom, place, unit)?;
    Some(match top == bottom {
        true => t,
        false => format!("{b} to {t}"),
    })
}

/// 1, 2 or 5 times a power of ten, and that power's exponent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NiceStep {
    pub step: f64,
    pub place: i32,
}

/// The smallest of 1, 2 or 5 times a power of ten not below `x`. None unless `x` is finite and
/// positive.
pub fn nice_step(x: f64) -> Option<NiceStep> {
    if !(x.is_finite() && x > 0.0) {
        return None;
    }
    let mut place = x.log10().floor() as i32;
    loop {
        for m in [1, 2, 5] {
            let step: f64 = format!("{m}e{place}").parse().expect("a decimal parses");
            if step >= x * (1.0 - 1e-12) {
                return Some(NiceStep { step, place });
            }
        }
        place += 1;
    }
}

/// What a `measure` annotation reads (ANNOTATIONS.md, "Measures").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    Rate,
    Period,
    Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub value: String,
    pub note: String,
}

/// A `measure` reading over a span's edges. `Rate` and `Period` read the running clock; `Duration`
/// the time from the first edge to the last, of either polarity. None when the span has too few
/// edges to say anything.
pub fn measure_reading(what: Measure, edges: &SourceEdges, timebase: Ratio) -> Option<Reading> {
    let m = edges.m;
    if what == Measure::Duration {
        let [first, .., last] = edges.ticks.as_slice() else {
            return None;
        };
        return Some(Reading {
            value: format_source_interval(last - first, timebase, m),
            note: "first edge to last".into(),
        });
    }
    let Some(stats) = period_stats(edges) else {
        return Some(Reading {
            value: "\u{2013}".into(),
            note: "no full period".into(),
        });
    };
    let value = match what {
        Measure::Rate => format_clock_rate(&stats, timebase, m),
        _ => format_clock_period(&stats, timebase, m),
    };
    Some(Reading {
        value: value.unwrap_or_else(|| "\u{2013}".into()),
        note: clock_note(&stats),
    })
}

#[cfg(test)]
mod tests {
    use super::{BATCH, PeriodCounter};

    /// A counter holds a batch and the counts, neither longer than the distinct periods it keeps
    /// call for, and past its cap neither, however many periods it takes.
    #[test]
    fn a_counters_batch_and_counts_stay_bounded_and_go_past_its_cap() {
        let cap = 1 << 17;
        let mut counter = PeriodCounter::new(false, cap);
        let mut t = 0;
        // 2^17 distinct periods, twice: the cap holds them; then 2^17 more, past it.
        for k in 0..3 * cap as i64 {
            counter.edge(t);
            counter.edge(t + 1);
            t += 10 + k % cap as i64 + (k / (2 * cap as i64)) * cap as i64;
            let distinct = counter.tally.counts.as_ref().map(|c| c.values.len());
            assert!(
                distinct.is_none_or(|n| n <= cap),
                "{k}: {distinct:?} distinct"
            );
            assert!(counter.tally.batch.len() <= counter.tally.batch_size, "{k}");
            assert!(
                counter.tally.batch_size <= cap.max(BATCH),
                "{k}: {}",
                counter.tally.batch_size
            );
        }
        assert!(!counter.fences());
        assert!(counter.tally.counts.is_none() && counter.tally.batch.capacity() == 0);
        let s = counter.stats().unwrap();
        assert_eq!((s.count, s.source_median), (3 * cap as u64 - 1, None));
    }
}
