//! What a view says of the time between two wires: the edges a pair is of, the limit that a reader
//! holds the pairs against, and the names of a pair and of one of its bars (`spread`).

use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::pairs::{EdgeKind, PairEnd, PairUnit};
use escapement_tickwave_view::readouts::format_count;
use escapement_tickwave_view::time::{TimeSpec, parse_time, typed_time};
use escapement_tickwave_words::{Marked, of, tr, tr_mark, tr_n};

use crate::spread::Spread;

/// What a limit's field says of text that is no time.
pub const NO_TIME: Marked = tr_mark!("Write a time as \"10 us\"");

/// The arrow that stands for an edge of `kind`.
pub fn arrow(kind: EdgeKind) -> &'static str {
    match kind {
        EdgeKind::Rise => "↑",
        EdgeKind::Fall => "↓",
        EdgeKind::Edge => "↕",
    }
}

/// "rise", or "rises" of another number of them than one.
pub fn edges(kind: EdgeKind, n: u64) -> &'static str {
    match kind {
        EdgeKind::Rise => tr_n!(n, "rise", "rises"),
        EdgeKind::Fall => tr_n!(n, "fall", "falls"),
        EdgeKind::Edge => tr_n!(n, "edge", "edges"),
    }
}

/// What a pair between `ends` is called, whose channels are called `names`.
pub fn heading(ends: &[PairEnd; 2], names: [&str; 2]) -> String {
    let [a, b] = ends;
    let [first, second] = names;
    match a.channel == b.channel {
        false => tr!("{first} to {second}", first, second),
        true if a.kind == b.kind && a.kind != EdgeKind::Edge => tr!("{first} period", first),
        true => tr!("{first} pulse", first),
    }
}

/// What an edge of `kind` on the channel `name` is called that is in no pair, or where that isn't
/// `sure`, one whose partner may lie where nothing was recorded.
pub fn alone(name: &str, kind: EdgeKind, sure: bool) -> String {
    let edge = of(kind.word());
    match sure {
        true => tr!("{name} {edge}, in no pair", name, edge),
        false => format!("{name} {edge}"),
    }
}

/// "3 pairs", "1 pair".
pub fn counted(n: u64) -> String {
    tr_n!(n, "{n} pair", "{n} pairs", n = format_count(n as i64))
}

/// A bar of `n` pairs that last from `from` ticks of `unit` up to `to`: "3 pairs from 10 µs to
/// 12 µs", or of one time where no other lies in it.
pub fn bar(n: u64, (from, to): (i64, i64), (unit, timebase): (PairUnit, Ratio)) -> String {
    let time = |ticks| unit.format(ticks, timebase);
    let pairs = counted(n);
    match to - from > 1 {
        true => tr!(
            "{pairs} from {from} to {to}",
            pairs,
            from = time(from),
            to = time(to - 1)
        ),
        false => tr_n!(
            n,
            "{n} pair of {time}",
            "{n} pairs of {time}",
            n = format_count(n as i64),
            time = time(from)
        ),
    }
}

/// How many ticks of `unit` make a second.
pub fn rate(unit: PairUnit, timebase: Ratio) -> Ratio {
    let PairUnit::Source(m) = unit else {
        return timebase;
    };
    let exact = (timebase.num().checked_mul(m.den())).zip(timebase.den().checked_mul(m.num()));
    // A spread is drawn by it, and nothing counted.
    exact
        .and_then(|(num, den)| Ratio::new(num, den))
        .unwrap_or(timebase)
}

/// A limit that a reader holds pairs against, and how it reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    pub time: TimeSpec,
    pub says: String,
}

impl Limit {
    /// As typed in place of `shown`, the limit there was or the shortest pair as it reads: a number
    /// alone is in the unit that has. None for what is no time, or lies before 0.
    pub fn typed(text: &str, shown: &str) -> Option<Self> {
        let text = text.trim();
        let time = typed_time(text, shown)?;
        if text.starts_with(['-', '\u{2212}']) {
            return None;
        }
        let unit = |of: &str| {
            let at = of.find(char::is_alphabetic)?;
            Some(of[at..].replace("us", "µs").replace('μ', "µ"))
        };
        let number = text.trim_end_matches(char::is_alphabetic).trim_end();
        let unit = unit(text).or_else(|| unit(shown)).unwrap_or_default();
        Some(Self {
            time,
            says: format!("{number}\u{a0}{unit}"),
        })
    }

    /// The one that a drag to `at` along `spread` sets, of a time of `rate` ticks a second.
    pub fn dragged(spread: &Spread, at: f64, rate: Ratio) -> Option<Self> {
        Self::round(spread.limit(at, rate, 0))
    }

    /// The next one up from `now`, which lies at `at` along `spread`, or the next one down: from
    /// none, the first below the end.
    pub fn stepped(
        spread: &Spread,
        (now, at): (Option<&Self>, f64),
        up: bool,
        rate: Ratio,
    ) -> Option<Self> {
        let by = if up { 1 } else { -1 };
        let to = Self::round(spread.limit(at, rate, by))?;
        // A coarse scale's least step may be no more than the limit was rounded by.
        match now.is_some_and(|now| now.says == to.says) {
            true => Self::round(spread.limit(at, rate, 2 * by)),
            false => Some(to),
        }
    }

    fn round(says: String) -> Option<Self> {
        let time = parse_time(&says.replace('\u{a0}', " "))?;
        Some(Self { time, says })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MHZ: Ratio = Ratio::integer(1_000_000).unwrap();

    fn end(channel: usize, kind: EdgeKind) -> PairEnd {
        PairEnd { channel, kind }
    }

    #[test]
    fn a_pair_is_called_by_its_wires_or_by_what_it_is_of_one() {
        use EdgeKind::{Edge, Fall, Rise};
        let named = |a, b| heading(&[a, b], ["SDA", "SCL"]);
        assert_eq!(named(end(0, Rise), end(1, Rise)), "SDA to SCL");
        assert_eq!(named(end(0, Fall), end(0, Fall)), "SDA period");
        assert_eq!(named(end(0, Rise), end(0, Fall)), "SDA pulse");
        assert_eq!(named(end(0, Edge), end(0, Edge)), "SDA pulse");
    }

    #[test]
    fn one_of_a_kind_is_said_as_one() {
        assert_eq!([counted(1), counted(1200)], ["1 pair", "1,200 pairs"]);
        assert_eq!([1, 2].map(|n| edges(EdgeKind::Rise, n)), ["rise", "rises"]);
        let unit = (PairUnit::Axis(Ratio::ONE), MHZ);
        assert_eq!(bar(1, (36, 37), unit), "1 pair of 36\u{a0}µs");
        assert_eq!(
            bar(3, (10, 13), unit),
            "3 pairs from 10\u{a0}µs to 12\u{a0}µs"
        );
    }

    #[test]
    fn a_limit_reads_as_it_was_typed_with_the_unit_it_is_in() {
        let says = |text, shown| Limit::typed(text, shown).map(|l| l.says);
        assert_eq!(says(" 100us ", ""), Some("100\u{a0}µs".into()));
        assert_eq!(says("0.5", "36\u{a0}µs"), Some("0.5\u{a0}µs".into()));
        assert_eq!(says("1.50 ms", "36\u{a0}µs"), Some("1.50\u{a0}ms".into()));
        for text in ["-3 us", "soon", "", "3"] {
            assert_eq!(says(text, ""), None, "{text}");
        }
        assert_eq!(
            Limit::typed("2", "1\u{a0}ms").unwrap().time,
            parse_time("2 ms").unwrap()
        );
    }

    #[test]
    fn a_step_goes_on_to_another_limit() {
        let s = Spread::of(36, 1791, None);
        let step = |now: Option<&Limit>, at, up| {
            let to = Limit::stepped(&s, (now, at), up, MHZ);
            to.map(|l| l.says).unwrap()
        };
        let now = Limit::typed("250 us", "").unwrap();
        assert_eq!(step(Some(&now), s.at(250.0), true), "260\u{a0}µs");
        // 246 µs is taken as 250 already: the step down passes over what it is called now.
        let odd = Limit {
            says: "240\u{a0}µs".into(),
            ..now
        };
        assert_eq!(step(Some(&odd), s.at(246.0), false), "230\u{a0}µs");
        assert_eq!(step(None, 1.0, false), "3.1\u{a0}ms");
    }

    #[test]
    fn a_source_s_ticks_are_counted_by_the_second() {
        let half = Ratio::new(1, 2).unwrap();
        let rate = |unit| rate(unit, MHZ);
        assert_eq!(rate(PairUnit::Axis(half)), MHZ);
        assert_eq!(
            rate(PairUnit::Source(half)).lowest(),
            Ratio::integer(2_000_000).unwrap()
        );
    }
}
