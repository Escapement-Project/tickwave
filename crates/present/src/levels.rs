//! The two levels that an analog channel's rises and falls are timed between, as a reader types
//! them and as they read on a channel. `escapement_tickwave_look::swings` then does the timing.

use escapement_tickwave_view::ChannelInfo;
use escapement_tickwave_view::format::units::split;
use escapement_tickwave_view::readouts::{MINUS, NBSP, format_value};

/// Why a level can't be taken as it was typed.
pub const NO_LEVEL: &str = "Not a level, such as 10 % or 0.8 V";
/// Why there is nothing to time.
const NOTHING: &str = "no samples here";
const STILL: &str = "stays at one value";
const SAME: &str = "both levels are the same";

/// Where a rise begins and a fall ends, or the other way round.
#[derive(Clone, Debug, PartialEq)]
pub enum Level {
    /// So many percent of the way from the channel's least value to its greatest.
    Share(f64),
    Value(Value),
}

/// A value of a channel, in its unit, as it reads: what is measured at is what is said.
#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub value: f64,
    pub says: String,
}

/// The lower one and the higher one, whichever way round they were typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Levels(pub [Level; 2]);

impl Default for Levels {
    fn default() -> Self {
        Self([Level::Share(10.0), Level::Share(90.0)])
    }
}

impl Level {
    /// The level `text` in a channel of `unit`. A number alone is a value where the channel has no
    /// unit, and else of what `shown`, the level it takes the place of, is in.
    pub fn typed(text: &str, unit: &str, shown: &Self) -> Option<Self> {
        let text = text.trim().replace(MINUS, "-");
        let of_number = |c: char| c.is_ascii_digit() || c == '.';
        let size = text.strip_prefix(['+', '-']).unwrap_or(&text);
        let typed = size.trim_start_matches(of_number);
        let number = &text[..text.len() - typed.len()];
        let plain: f64 = number.parse().ok()?;
        let share = || (0.0..=100.0).contains(&plain).then_some(Self::Share(plain));
        let typed = match (typed.trim(), shown) {
            ("%", _) => return share(),
            ("", Self::Share(_)) if !unit.is_empty() => return share(),
            ("", Self::Value(shown)) => shown.says.split_once(NBSP).map_or("", |(_, of)| of),
            (typed, _) => typed,
        };
        let ((by, base), (wanted, of)) = (split(typed), split(unit));
        // As the samples are compared.
        let value: f64 = format!("{number}e{}", by - wanted).parse().ok()?;
        if base != of || (value as f32).is_infinite() {
            return None;
        }
        let number = number.trim_start_matches('+').replace('-', "\u{2212}");
        let micro = typed.strip_prefix(['u', '\u{3bc}']).filter(|_| by == -6);
        let typed = micro.map_or(typed.to_owned(), |base| format!("µ{base}"));
        let says = match &*typed {
            "" => number,
            unit => format!("{number}{NBSP}{unit}"),
        };
        Some(Self::Value(Value { value, says }))
    }

    /// As its field has it.
    pub fn says(&self) -> String {
        match self {
            Self::Share(share) => format!("{share}{NBSP}%"),
            Self::Value(value) => value.says.clone(),
        }
    }

    /// The value it is on channel `c`, which goes from `least` to `greatest`: a share of the way is
    /// rounded to what a readout says.
    fn on(&self, [least, greatest]: [f64; 2], c: &ChannelInfo) -> Option<Value> {
        let share = match self {
            Self::Value(value) => return Some(value.clone()),
            Self::Share(share) => share / 100.0,
        };
        let value = least + (greatest - least) * share;
        let step = c.resolution.map(|r| r.step());
        let says = format_value(value, step, &c.unit, c.significant.map(u32::from))?;
        let says = says.trim_end().to_owned();
        let none = Value {
            value,
            says: String::new(),
        };
        match Self::typed(&says.replace(',', ""), &c.unit, &Self::Value(none))? {
            Self::Value(Value { value, .. }) => Some(Value { value, says }),
            Self::Share(_) => None,
        }
    }
}

impl Levels {
    /// The two values to time channel `c` between, the lower first, where it goes over `range`.
    /// Else why there are none.
    pub fn on(&self, range: Option<[f64; 2]>, c: &ChannelInfo) -> Result<[Value; 2], &'static str> {
        let range = range.ok_or(NOTHING)?;
        if range[0] >= range[1] {
            return Err(STILL);
        }
        let [a, b] = [&self.0[0], &self.0[1]].map(|level| level.on(range, c).ok_or(NO_LEVEL));
        let (a, b) = (a?, b?);
        // As the samples are compared.
        match (a.value as f32).total_cmp(&(b.value as f32)) {
            std::cmp::Ordering::Less => Ok([a, b]),
            std::cmp::Ordering::Equal => Err(SAME),
            std::cmp::Ordering::Greater => Ok([b, a]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_view::{ChannelKind, Resolution};

    fn channel(unit: &str, step: Option<f64>) -> ChannelInfo {
        ChannelInfo {
            name: "V".into(),
            kind: ChannelKind::Analog,
            unit: unit.into(),
            resolution: step.map(Resolution::Step),
            significant: None,
            unavailable: None,
        }
    }

    #[test]
    fn a_level_is_typed_in_percent_or_in_the_channels_unit() {
        let share = Level::Share(10.0);
        let volts = Level::typed("0.8 V", "V", &share).unwrap();
        for (text, unit, shown, says) in [
            (" 20 % ", "V", &share, Some("20\u{a0}%")),
            ("20", "V", &share, Some("20\u{a0}%")),
            ("12.5%", "V", &volts, Some("12.5\u{a0}%")),
            ("0.8V", "V", &share, Some("0.8\u{a0}V")),
            ("800 mV", "V", &share, Some("800\u{a0}mV")),
            ("0.9", "V", &volts, Some("0.9\u{a0}V")),
            ("-1.5 V", "V", &share, Some("\u{2212}1.5\u{a0}V")),
            ("5uA", "A", &share, Some("5\u{a0}µA")),
            // Without a unit a number alone is the value.
            ("0.5", "", &share, Some("0.5")),
            ("120 %", "V", &share, None),
            ("-1", "V", &share, None),
            ("0.8 A", "V", &share, None),
            ("1.2.3 V", "V", &share, None),
            ("half", "V", &share, None),
            ("", "V", &share, None),
        ] {
            let got = Level::typed(text, unit, shown).map(|l| l.says());
            assert_eq!(got.as_deref(), says, "{text:?} in {unit:?}");
        }
        let Some(Level::Value(milli)) = Level::typed("800 mV", "V", &share) else {
            panic!("no value");
        };
        assert_eq!(milli.value, 0.8);
    }

    /// 10 % of the way from 0 V to 3.217 V is 0.3217 V, which 10 mV steps don't tell.
    #[test]
    fn a_share_is_the_value_that_is_said() {
        let on = |levels: &Levels, step| levels.on(Some([0.0, 3.217]), &channel("V", step));
        let [low, high] = on(&Levels::default(), Some(0.01)).unwrap();
        assert_eq!((&*low.says, low.value), ("320\u{a0}mV", 0.32));
        assert_eq!((&*high.says, high.value), ("2.90\u{a0}V", 2.9));
        let [low, _] = on(&Levels::default(), None).unwrap();
        assert_eq!((&*low.says, low.value), ("321.7\u{a0}mV", 0.3217));
        let typed = |text| Level::typed(text, "V", &Level::Share(0.0)).unwrap();
        let crossed = Levels([typed("2 V"), typed("0.8 V")]);
        let values = on(&crossed, None).unwrap().map(|v| v.value);
        assert_eq!(values, [0.8, 2.0]);
    }

    #[test]
    fn a_channel_that_goes_nowhere_has_nothing_to_time() {
        let c = channel("V", None);
        let levels = Levels::default();
        assert_eq!(levels.on(None, &c), Err(NOTHING));
        assert_eq!(levels.on(Some([3.3, 3.3]), &c), Err(STILL));
        let same = Levels([Level::Share(50.0), Level::Share(50.0)]);
        assert_eq!(same.on(Some([0.0, 1.0]), &c), Err(SAME));
    }
}
