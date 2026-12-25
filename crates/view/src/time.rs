//! Times as written in attributes and annotations: an integer tick count, or a decimal with a
//! unit (s, ms, us, ns, ps; also µs). Converted to ticks exactly, rounding to the nearest tick. A
//! port of web/src/time.ts.

use std::ops::Range;

use escapement_tickwave_format::model::Ratio;
use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive};

use crate::js;

/// A decimal number of seconds, mantissa × 10^exp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seconds {
    pub mantissa: BigInt,
    pub exp: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimeSpec {
    Ticks(i64),
    Seconds(Seconds),
}

/// The largest integer an f64 holds with every integer below it: JavaScript's
/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE: u64 = (1 << 53) - 1;

fn unit_exp(unit: &str) -> Option<i32> {
    Some(match unit {
        "s" => 0,
        "ms" => -3,
        "us" | "µs" | "μs" => -6,
        "ns" => -9,
        "ps" => -12,
        _ => return None,
    })
}

/// Parses "1234" (ticks) or "317.85882 ms". None when it is neither, or a tick count is past
/// 2^53 − 1.
pub fn parse_time(text: &str) -> Option<TimeSpec> {
    let t = text.trim_matches(js::is_space);
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if digits(t) {
        let ticks: BigInt = t.parse().ok()?;
        return ticks
            .to_u64()
            .filter(|&n| n <= MAX_SAFE)
            .map(|n| TimeSpec::Ticks(n as i64));
    }
    let (negative, rest) = match t.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, t),
    };
    let number_end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    let (number, unit) = rest.split_at(number_end);
    let (int, frac) = number.split_once('.').unwrap_or((number, ""));
    if !digits(int) || (number.contains('.') && !digits(frac)) {
        return None;
    }
    let exp = unit_exp(unit.trim_start_matches(js::is_space))?;
    let mantissa: BigInt = format!("{int}{frac}").parse().ok()?;
    Some(TimeSpec::Seconds(Seconds {
        mantissa: if negative { -mantissa } else { mantissa },
        exp: exp - frac.len() as i32,
    }))
}

/// A time typed in place of `shown`, a readout's: as `parse_time` reads it, but a number alone is in
/// the unit `shown` has, not in ticks. None too for a number alone where `shown` has none.
pub fn typed_time(text: &str, shown: &str) -> Option<TimeSpec> {
    let t = text.trim_matches(js::is_space).replace('\u{2212}', "-");
    let number = t.strip_prefix('-').unwrap_or(&t);
    if !number.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return parse_time(&t);
    }
    let unit = shown.trim_start_matches(|c: char| !c.is_alphabetic());
    (!unit.is_empty())
        .then(|| parse_time(&format!("{t} {unit}")))
        .flatten()
}

/// Parses a span "START..END", each end as `parse_time` reads it, as both binaries' `--window`
/// takes one. None where either end is missing or unreadable: `START..` and `..END` are refused.
/// None too where one end has a unit and the other is ticks other than 0, as in `1..2ms`, which
/// reads as if both had it.
pub fn parse_span(text: &str) -> Option<Range<TimeSpec>> {
    let (start, end) = text.split_once("..")?;
    let span = parse_time(start)?..parse_time(end)?;
    match (&span.start, &span.end) {
        (TimeSpec::Ticks(n), TimeSpec::Seconds(_)) | (TimeSpec::Seconds(_), TimeSpec::Ticks(n))
            if *n != 0 =>
        {
            None
        }
        _ => Some(span),
    }
}

/// Seconds in ticks, `n / d` of them exactly, with `d` above 0.
fn fraction(s: &Seconds, timebase: Ratio) -> (BigInt, BigInt) {
    // mantissa × 10^exp × num / den
    let mut n = &s.mantissa * BigInt::from(timebase.num());
    let mut d = BigInt::from(timebase.den());
    let scale = BigInt::from(10u8).pow(s.exp.unsigned_abs());
    if s.exp >= 0 {
        n *= scale;
    } else {
        d *= scale;
    }
    (n, d)
}

/// Seconds to ticks, rounded to the nearest tick, halves away from zero. None past an i64.
pub fn seconds_to_ticks(s: &Seconds, timebase: Ratio) -> Option<i64> {
    let (n, d) = fraction(s, timebase);
    let q = (BigInt::from(2u8) * n.abs() + &d) / (BigInt::from(2u8) * d);
    (if n.is_negative() { -q } else { q }).to_i64()
}

pub fn to_ticks(spec: &TimeSpec, timebase: Ratio) -> Option<i64> {
    match spec {
        TimeSpec::Ticks(t) => Some(*t),
        TimeSpec::Seconds(s) => seconds_to_ticks(s, timebase),
    }
}

/// The last whole tick at or before `spec` and the first at or after it, of a source whose ticks
/// last `m` of the recording's; the same tick twice where it falls on one. Past an i64, its end.
pub fn ticks_around(spec: &TimeSpec, timebase: Ratio, m: Ratio) -> (i64, i64) {
    let (n, d) = match spec {
        TimeSpec::Ticks(t) => (BigInt::from(*t), BigInt::from(1u8)),
        TimeSpec::Seconds(s) => fraction(s, timebase),
    };
    let (n, d) = (n * BigInt::from(m.den()), d * BigInt::from(m.num()));
    let mut floor = &n / &d;
    if &floor * &d > n {
        floor -= 1;
    }
    let ceil = if &floor * &d == n {
        floor.clone()
    } else {
        &floor + 1
    };
    let held = |t: BigInt| match t.is_negative() {
        true => t.to_i64().unwrap_or(i64::MIN),
        false => t.to_i64().unwrap_or(i64::MAX),
    };
    (held(floor), held(ceil))
}

/// Seconds as a float, for scales and paddings where a tick's rounding does not matter.
pub fn seconds_value(s: &Seconds) -> f64 {
    js::bigint_to_f64(&s.mantissa) * 10f64.powf(f64::from(s.exp))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_span_needs_both_its_ends() {
        let ms = |n: i64| {
            TimeSpec::Seconds(Seconds {
                mantissa: n.into(),
                exp: -3,
            })
        };
        assert_eq!(parse_span("0ms..5ms"), Some(ms(0)..ms(5)));
        assert_eq!(
            parse_span(" 10 .. 20 "),
            Some(TimeSpec::Ticks(10)..TimeSpec::Ticks(20))
        );
        assert_eq!(parse_span("0ms.."), None);
        assert_eq!(parse_span("..5ms"), None);
        assert_eq!(parse_span("5ms"), None);
        assert_eq!(parse_span("0..5..9"), None);
        assert_eq!(parse_span("1ms...5ms"), None);
    }

    #[test]
    fn a_unit_on_one_end_of_a_span_takes_one_on_the_other_or_0() {
        for refused in ["1..2ms", "1ms..2", "0ms..5", "-1ms..5"] {
            assert_eq!(parse_span(refused), None, "{refused}");
        }
        for taken in ["0..2ms", "-1ms..0", "1..2", "1us..2ms"] {
            assert!(parse_span(taken).is_some(), "{taken}");
        }
    }
}
