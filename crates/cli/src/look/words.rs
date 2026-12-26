//! Ticks, shares, values and names as `look` writes them.

use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_view::ChannelInfo;
use escapement_tickwave_view::readouts::{
    MINUS, NBSP, TIME_UNITS, Unit, format_count, format_scaled, format_value, rational, round_at,
    tick_place,
};

/// How the times of a recording read. A place is in one unit throughout, so two of them compare at a
/// glance, and a length is in the unit that suits it.
#[derive(Clone, Debug)]
pub struct Clock {
    timebase: Ratio,
    unit: &'static Unit,
}

impl Clock {
    /// For a recording `length` ticks long: its places are in the largest unit it holds ten of.
    pub fn new(timebase: Ratio, length: i64) -> Self {
        let seconds = length as f64 * timebase.den() as f64 / timebase.num() as f64;
        let holds_ten = |u: &&Unit| seconds >= 10.0 * 10f64.powi(u.exp);
        let unit = TIME_UNITS.iter().find(holds_ten);
        let unit = unit.or(TIME_UNITS.last().filter(|_| length > 0));
        Self {
            timebase,
            unit: unit.unwrap_or(&TIME_UNITS[0]),
        }
    }

    /// `ticks` in seconds, to the digit at `place`, a 0 there too.
    fn write(&self, ticks: f64, place: i32, unit: Option<&Unit>) -> String {
        let scaled = rational(ticks).and_then(|(n, d)| {
            let n = n.checked_mul(self.timebase.den().into())?;
            round_at(n, d.checked_mul(self.timebase.num().into())?, place)
        });
        match scaled {
            Some(scaled) => typed(&format_scaled(scaled, place, TIME_UNITS, unit)),
            None => format!("{ticks} ticks"),
        }
    }

    /// A place, to the digit of one tick of its source, `step` of the recording's. `--window` and `--at`
    /// take it as it is.
    pub fn at(&self, tick: i64, step: Ratio) -> String {
        trimmed(&self.write(
            tick as f64,
            tick_place(self.timebase, step),
            Some(self.unit),
        ))
    }

    /// `at`, to as many digits as every other place, for a column.
    pub fn column(&self, tick: i64) -> String {
        let place = tick_place(self.timebase, Ratio::ONE);
        self.write(tick as f64, place, Some(self.unit))
    }

    /// A window as `--window` takes it, with nothing a shell would part.
    pub fn window(&self, from: i64, to: i64) -> String {
        let at = |tick| self.at(tick, Ratio::ONE).replace(' ', "");
        format!("{}..{}", at(from), at(to))
    }

    /// How long something lasts, to four figures and no finer than one tick of its source.
    pub fn long(&self, ticks: f64, step: Ratio) -> String {
        let place = self.four_figures(ticks);
        trimmed(&self.write(ticks, place.max(tick_place(self.timebase, step)), None))
    }

    /// How long one of the recording's ticks is, to four figures.
    pub fn tick(&self) -> String {
        trimmed(&self.write(1.0, self.four_figures(1.0), None))
    }

    /// The place of the fourth figure of `ticks` in seconds.
    fn four_figures(&self, ticks: f64) -> i32 {
        let seconds = ticks * self.timebase.den() as f64 / self.timebase.num() as f64;
        match seconds == 0.0 {
            true => i32::MIN,
            false => seconds.abs().log10().floor() as i32 - 3,
        }
    }

    /// From one length to another, or the one where they read the same.
    pub fn between(&self, least: f64, most: f64, step: Ratio) -> String {
        let (a, b) = (self.long(least, step), self.long(most, step));
        match a == b {
            true => a,
            false => format!("{a} to {b}"),
        }
    }
}

/// The tick from `least` to `most` that reads the shortest: a multiple of the largest power of ten there.
pub fn roundest(least: i64, most: i64) -> i64 {
    let powers = (0..=18).rev().map(|p| 10i64.pow(p));
    let above = powers.filter_map(|p| match least.rem_euclid(p) {
        0 => Some(least),
        past => least.checked_add(p - past),
    });
    let mut above = above.filter(|t| (least..=most).contains(t));
    above.next().unwrap_or(least)
}

/// `x` to `n` figures.
pub fn figures(x: f64, n: i32) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let by = 10f64.powi(n - 1 - x.abs().log10().floor() as i32);
    (x * by).round() / by
}

/// A readout as text to paste: spaces and signs a keyboard has, and no zeros that say nothing.
fn plain(readout: &str) -> String {
    trimmed(&typed(readout))
}

/// A readout with the spaces and signs a keyboard has.
fn typed(readout: &str) -> String {
    readout
        .replace(NBSP, " ")
        .replace(MINUS, "-")
        .replace(['µ', 'μ'], "u")
}

/// A number and its unit with no zeros that say nothing.
fn trimmed(text: &str) -> String {
    let (number, unit) = text.split_once(' ').unwrap_or((text, ""));
    let number = match number.contains('.') {
        true => number.trim_end_matches('0').trim_end_matches('.'),
        false => number,
    };
    match unit {
        "" => number.to_owned(),
        unit => format!("{number} {unit}"),
    }
}

/// A channel's values: the unit, the step from one to the next, and the figures it states.
#[derive(Clone, Debug, Default)]
pub struct Values {
    pub unit: String,
    pub step: Option<f64>,
    pub significant: Option<u32>,
}

impl Values {
    pub fn of(channel: &ChannelInfo) -> Self {
        Self {
            unit: channel.unit.clone(),
            step: channel.resolution.map(|r| r.step()),
            significant: channel.significant.map(u32::from),
        }
    }

    pub fn say(&self, value: f64) -> String {
        if self.unit.is_empty() {
            return format!("{}", figures(value, 4));
        }
        let said = format_value(value, self.step, &self.unit, self.significant);
        said.map_or("no number".into(), |v| shown(&plain(&v)))
    }
}

pub fn count(n: u64) -> String {
    format_count(i64::try_from(n).unwrap_or(i64::MAX))
}

/// `n` of `what`, which takes an s where there are more: "1 edge", "2 edges".
pub fn many(n: u64, what: &str) -> String {
    match n {
        1 => format!("1 {what}"),
        n => format!("{} {what}s", count(n)),
    }
}

/// A share of 1, to three figures. Only all of it reads as 100 %, and only none as 0 %.
pub fn percent(share: f64) -> String {
    let percent = 100.0 * share;
    if percent > 0.0 && percent < 0.01 {
        return "under 0.01 %".into();
    }
    if (99.995..100.0).contains(&percent) {
        return "over 99.99 %".into();
    }
    let near_all = percent > 99.0 && percent < 100.0;
    format!("{} %", figures(percent, if near_all { 4 } else { 3 }))
}

/// Whether a terminal takes `c` for more than a character to show: a control character, or one that
/// changes the order of what's beside it.
pub fn acts(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// `text` with every character that `acts` written as an escape.
pub fn shown(text: &str) -> String {
    text.chars()
        .map(|c| match acts(c) {
            true => format!("\\u{{{:x}}}", u32::from(c)),
            false => c.into(),
        })
        .collect()
}

/// Names as a line lists them: "A", "A and B", "A, B and C", at most `most` of them.
pub fn all_of(names: &[String], most: usize) -> String {
    let left = names.len().saturating_sub(most);
    let (last, rest) = match (&names[..names.len() - left], left) {
        ([], _) => return String::new(),
        (shown, 0) => shown
            .split_last()
            .map(|(l, r)| (l.clone(), r.to_vec()))
            .unwrap(),
        (shown, left) => (format!("{left} more"), shown.to_vec()),
    };
    match rest.is_empty() {
        true => last,
        false => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use escapement_tickwave_view::time::{parse_time, to_ticks};

    use super::*;

    fn hz(n: u64, d: u64) -> Ratio {
        Ratio::new(n, d).unwrap()
    }

    /// Whatever the timebase, a place reads back as the tick it was written from.
    #[test]
    fn a_place_reads_back_as_its_tick() {
        for timebase in [
            hz(1_000_000_000, 1),
            hz(24_000_000, 1),
            hz(3_000_000, 7),
            hz(1, 1),
        ] {
            for length in [20, 9_999, 10_000_000, 3_000_000_000_000] {
                let clock = Clock::new(timebase, length);
                for tick in [0, 1, 7, length / 3, length - 1, length] {
                    let at = clock.at(tick, Ratio::ONE);
                    let back = to_ticks(&parse_time(&at).unwrap(), timebase);
                    assert_eq!(back, Some(tick), "{at} at {timebase:?}");
                }
            }
        }
    }

    #[test]
    fn a_time_has_the_digits_of_its_source_and_no_more() {
        let clock = Clock::new(hz(1_000_000_000, 1), 8_000_000_000);
        assert_eq!(clock.at(1_039_388_373, Ratio::ONE), "1039.388373 ms");
        assert_eq!(clock.at(1_039_388_373, hz(10, 1)), "1039.38837 ms");
        assert_eq!(clock.at(30_000_000, Ratio::ONE), "30 ms");
        assert_eq!(clock.column(30_000_000), "30.000000 ms");
        assert_eq!(clock.long(8_586.3, Ratio::ONE), "8.586 us");
        assert_eq!(clock.long(8_586.3, hz(10, 1)), "8.59 us");
        assert_eq!(clock.long(1_844_874.0, Ratio::ONE), "1.845 ms");
        assert_eq!(clock.long(0.0, Ratio::ONE), "0 ns");
        assert_eq!(clock.tick(), "1 ns");
        assert_eq!(Clock::new(hz(96_000_000, 1), 1000).tick(), "10.42 ns");
        assert_eq!(clock.between(123.8, 124.2, Ratio::ONE), "124 ns");
        assert_eq!(clock.window(30_000_000, 30_000_500), "30ms..30.0005ms");
    }

    #[test]
    fn a_window_chosen_here_starts_and_ends_at_round_times() {
        assert_eq!(roundest(29_178_259, 29_612_345), 29_200_000);
        assert_eq!(roundest(0, 123), 0);
        assert_eq!(roundest(1_039_217_348, 1_039_217_348), 1_039_217_348);
        assert_eq!(roundest(7, 9), 7);
    }

    #[test]
    fn a_share_reads_as_all_or_none_only_where_it_is() {
        for (share, said) in [
            (0.0, "0 %"),
            (0.00001, "under 0.01 %"),
            (0.0775, "7.75 %"),
            (0.8912, "89.1 %"),
            (0.99934, "99.93 %"),
            (0.99999, "over 99.99 %"),
            (1.0, "100 %"),
        ] {
            assert_eq!(percent(share), said);
        }
    }

    #[test]
    fn a_name_cannot_act_on_the_terminal() {
        assert_eq!(
            shown("A\u{1b}[2J\u{9b}B\u{202e}\n"),
            "A\\u{1b}[2J\\u{9b}B\\u{202e}\\u{a}"
        );
        assert_eq!(shown("Größe µ 温度"), "Größe µ 温度");
    }

    #[test]
    fn names_are_listed_as_a_sentence_has_them() {
        let names = ["A", "B", "C", "D"].map(String::from);
        assert_eq!(all_of(&names[..1], 3), "A");
        assert_eq!(all_of(&names[..2], 3), "A and B");
        assert_eq!(all_of(&names[..3], 3), "A, B and C");
        assert_eq!(all_of(&names, 3), "A, B, C and 1 more");
    }
}
