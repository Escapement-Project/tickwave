//! The two levels that an analog channel's rises and falls are timed between, as a reader types
//! them and as they read on a channel. `escapement_tickwave_look::swings` then does the timing.

use escapement_tickwave_view::ChannelInfo;
use escapement_tickwave_view::readouts::{MINUS, NBSP, format_value, prefixed_units};
use escapement_tickwave_words::{Marked, of, tr_mark};

/// Why a level can't be taken as it was typed.
pub const NO_LEVEL: Marked = tr_mark!("Not a level, such as 10 % or 0.8 V");
/// Why there is nothing to time.
const NOTHING: Marked = tr_mark!("no samples here");
const STILL: Marked = tr_mark!("stays at one value");
const SAME: Marked = tr_mark!("both levels are the same");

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

/// Reads a decimal, with an exponent or without, to the nearest `f64`; None for any other text.
pub type Number = fn(&str) -> Option<f64>;

/// A value of a channel as a readout says it, `format_value` or the page's own `formatValue`.
pub type Says<'a> = &'a dyn Fn(f64) -> Option<String>;

fn parsed(number: &str) -> Option<f64> {
    number.parse().ok()
}

impl Default for Levels {
    fn default() -> Self {
        Self([Level::Share(10.0), Level::Share(90.0)])
    }
}

impl Level {
    /// The level `text` in a channel of `unit`. A number alone is a value where the channel has no
    /// unit, and else of what `shown`, the level it takes the place of, is in.
    pub fn typed(text: &str, unit: &str, shown: &Self) -> Option<Self> {
        Self::typed_by(text, unit, shown, parsed)
    }

    /// `typed`, `number` reading its decimals. A browser's module has JavaScript read them, as it
    /// needn't carry `str::parse` for this alone.
    pub fn typed_by(text: &str, unit: &str, shown: &Self, number: Number) -> Option<Self> {
        let read = number;
        let text = text.trim().replace(MINUS, "-");
        let of_number = |c: char| c.is_ascii_digit() || c == '.';
        let size = text.strip_prefix(['+', '-']).unwrap_or(&text);
        let typed = size.trim_start_matches(of_number);
        let number = &text[..text.len() - typed.len()];
        let plain = read(number)?;
        let share = || (0.0..=100.0).contains(&plain).then_some(Self::Share(plain));
        let typed = match (typed.trim(), shown) {
            ("%", _) => return share(),
            ("", Self::Share(_)) if !unit.is_empty() => return share(),
            ("", Self::Value(shown)) => shown.says.split_once(NBSP).map_or("", |(_, of)| of),
            (typed, _) => typed,
        };
        // As a readout writes it: with a prefix on any unit, and on none.
        let units = prefixed_units(unit);
        let micro = (typed.strip_prefix(['u', '\u{3bc}'])).map(|base| format!("µ{base}"));
        let named = |name: &str| units.iter().find(|u| u.name == name);
        let of = named(typed).or_else(|| named(micro.as_deref()?))?;
        let value = read(&format!("{number}e{}", of.exp))?;
        // As the samples are compared.
        if (value as f32).is_infinite() {
            return None;
        }
        let number = number.trim_start_matches('+').replace('-', "\u{2212}");
        let says = match &*of.name {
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
    fn on(
        &self,
        [least, greatest]: [f64; 2],
        unit: &str,
        number: Number,
        says: Says,
    ) -> Option<Value> {
        let share = match self {
            Self::Value(value) => return Some(value.clone()),
            Self::Share(share) => share / 100.0,
        };
        let value = least + (greatest - least) * share;
        let says = says(value)?.trim_end().to_owned();
        let none = Value {
            value,
            says: String::new(),
        };
        match Self::typed_by(&says.replace(',', ""), unit, &Self::Value(none), number)? {
            Self::Value(Value { value, .. }) => Some(Value { value, says }),
            Self::Share(_) => None,
        }
    }
}

impl Levels {
    /// The two values to time channel `c` between, the lower first, where it goes over `range`.
    /// Else why there are none.
    pub fn on(&self, range: Option<[f64; 2]>, c: &ChannelInfo) -> Result<[Value; 2], &'static str> {
        let step = c.resolution.map(|r| r.step());
        let says = |v| format_value(v, step, &c.unit, c.significant.map(u32::from));
        self.on_by(range, &c.unit, parsed, &says)
    }

    /// `on` for a channel of `unit` whose values read as `says` has them, `number` reading decimals
    /// as in [`Level::typed_by`].
    pub fn on_by(
        &self,
        range: Option<[f64; 2]>,
        unit: &str,
        number: Number,
        says: Says,
    ) -> Result<[Value; 2], &'static str> {
        let range = range.ok_or_else(|| of(NOTHING))?;
        if range[0] >= range[1] {
            return Err(of(STILL));
        }
        let [a, b] = [&self.0[0], &self.0[1]].map(|level| {
            level
                .on(range, unit, number, says)
                .ok_or_else(|| of(NO_LEVEL))
        });
        let (a, b) = (a?, b?);
        // As the samples are compared.
        match (a.value as f32).total_cmp(&(b.value as f32)) {
            std::cmp::Ordering::Less => Ok([a, b]),
            std::cmp::Ordering::Equal => Err(of(SAME)),
            std::cmp::Ordering::Greater => Ok([b, a]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_view::{ChannelKind, Resolution};
    use serde_json::json;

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

    /// What testdata/view/levels.json has, which the page's module is held to too.
    #[test]
    fn levels_are_as_the_shared_table_has_them() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/levels.json"
        );
        let table: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let share = Level::Share(0.0);
        let tests = table["tests"].as_array().unwrap();
        for row in tests.iter().flat_map(|t| t["rows"].as_array().unwrap()) {
            let args = &row["args"];
            let got = match row["fn"].as_str().unwrap() {
                "typed" => {
                    let unit = args["unit"].as_str().unwrap();
                    let shown = level(&args["shown"], unit, &share).unwrap();
                    json!(level(&args["text"], unit, &shown).map(|l| l.says()))
                }
                "on" => {
                    let unit = args["unit"].as_str().unwrap_or("V");
                    let [a, b] = [0, 1].map(|n| level(&args["levels"][n], unit, &share).unwrap());
                    let range = ["least", "greatest"].map(|of| args[of].as_f64().unwrap());
                    match Levels([a, b]).on(Some(range), &channel(unit, args["step"].as_f64())) {
                        Ok(values) => json!(values.map(|v| json!([v.says, v.value]))),
                        Err(why) => json!(why),
                    }
                }
                other => panic!("levels.json has no {other}"),
            };
            assert_eq!(numbers(got), numbers(row["expect"].clone()), "{args}");
        }
    }

    fn level(text: &serde_json::Value, unit: &str, shown: &Level) -> Option<Level> {
        Level::typed(text.as_str().unwrap(), unit, shown)
    }

    /// `v` with its numbers as `f64`s: 2 and 2.0 are one value.
    fn numbers(v: serde_json::Value) -> serde_json::Value {
        match v {
            serde_json::Value::Array(all) => all.into_iter().map(numbers).collect(),
            serde_json::Value::Number(n) => json!(n.as_f64()),
            other => other,
        }
    }

    #[test]
    fn a_channel_that_goes_nowhere_has_nothing_to_time() {
        let c = channel("V", None);
        let levels = Levels::default();
        assert_eq!(levels.on(None, &c), Err(NOTHING.english()));
        assert_eq!(levels.on(Some([3.3, 3.3]), &c), Err(STILL.english()));
        let same = Levels([Level::Share(50.0), Level::Share(50.0)]);
        assert_eq!(same.on(Some([0.0, 1.0]), &c), Err(SAME.english()));
    }
}
