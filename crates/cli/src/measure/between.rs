//! The two values of `--between`: as they're typed, and in a channel's unit.

use escapement_tickwave_format::units::split;

/// The two values as they're typed, before there is a channel to read them against.
#[derive(Clone, Debug, PartialEq)]
pub struct Between {
    low: Typed,
    high: Typed,
}

#[derive(Clone, Debug, PartialEq)]
struct Typed {
    number: String,
    unit: String,
}

const FORM: &str = "expected LOW..HIGH, each with its unit, such as 0.5V..2.8V";

pub fn parse(text: &str) -> Result<Between, String> {
    // A third dot would read as the point of a value below 1.
    if text.contains("...") {
        return Err(
            "there are two dots between the values, and one below 1 takes its 0, as 0V..0.5V"
                .into(),
        );
    }
    let (low, high) = text.split_once("..").ok_or(FORM)?;
    let (low, high) = (Typed::read(low), Typed::read(high));
    let (low, high) = low.zip(high).ok_or(FORM)?;
    Ok(Between { low, high })
}

impl Typed {
    fn read(text: &str) -> Option<Self> {
        // The sign that the viewers' readouts have.
        let text = text.trim().replace('\u{2212}', "-");
        let of_number = |c: char| c.is_ascii_digit() || c == '.';
        let size = text.strip_prefix(['+', '-']).unwrap_or(&text);
        let unit = size.trim_start_matches(of_number);
        let number = &text[..text.len() - unit.len()];
        number.parse::<f64>().ok()?;
        Some(Self {
            number: number.into(),
            unit: unit.trim().into(),
        })
    }

    /// In `unit`, or None where it's of another.
    fn of(&self, unit: &str) -> Option<f64> {
        let ((typed, base), (wanted, of)) = (split(&self.unit), split(unit));
        let value = format!("{}e{}", self.number, typed - wanted);
        value.parse().ok().filter(|_| base == of)
    }
}

impl Between {
    /// Both in `unit`, that of the channel they're for. Else why not.
    pub fn of(&self, unit: &str) -> Result<[f64; 2], String> {
        let low = self.low.of(unit);
        let both = low.zip(self.high.of(unit));
        let (low, high) = both.ok_or_else(|| match unit {
            "" => "its values have no unit: give --between two bare numbers, as 0.5..2.8".into(),
            unit => format!("its values are in {unit}: give both of --between with that unit, as 0.5{unit}..2.8{unit}"),
        })?;
        // As the samples are compared.
        let compared = [low, high].map(|v| v as f32);
        if compared.iter().any(|v| v.is_infinite()) {
            return Err("no sample gets to a value as far out as --between has".into());
        }
        match compared[0] < compared[1] {
            true => Ok([low, high]),
            false => Err("the first value of --between has to be below the second".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_read_in_the_channels_unit() {
        for (text, unit, values) in [
            ("0.5V..2.8V", "V", Ok([0.5, 2.8])),
            (" 500 mV .. 2.8 V ", "V", Ok([0.5, 2.8])),
            (".3V..2.8V", "V", Ok([0.3, 2.8])),
            ("300mV..2800mV", "V", Ok([0.3, 2.8])),
            ("0.5V..2.8V", "mV", Ok([500.0, 2800.0])),
            ("-1.5V..+2V", "V", Ok([-1.5, 2.0])),
            ("\u{2212}1.5V..2V", "V", Ok([-1.5, 2.0])),
            ("5uA..5µA", "A", Err("below")),
            ("5uA..6\u{3bc}A", "µA", Ok([5.0, 6.0])),
            ("1mm/s..2m/s", "m/s", Ok([0.001, 2.0])),
            ("0.5..2.8", "", Ok([0.5, 2.8])),
            // A bare number could be of any prefix.
            ("0.5..2.8", "V", Err("0.5V..2.8V")),
            ("0.5..2.8V", "V", Err("0.5V..2.8V")),
            ("0.5A..2.8A", "V", Err("in V")),
            ("0.5V..2.8V", "", Err("no unit")),
            // The m of mol is no prefix.
            ("0.5ol..1ol", "mol", Err("in mol")),
            ("2.8V..0.5V", "V", Err("below")),
            ("2.8V..2.8V", "V", Err("below")),
            // Apart by less than a sample can tell.
            ("2.8V..2.80000001V", "V", Err("below")),
            ("0V..1e", "V", Err("in V")),
        ] {
            let got = parse(text).unwrap().of(unit);
            match (&got, &values) {
                (Ok(got), Ok(want)) => assert_eq!(got, want, "{text} in {unit:?}"),
                (Err(got), Err(want)) => assert!(got.contains(want), "{text} in {unit:?}: {got}"),
                _ => panic!("{text} in {unit:?}: {got:?}"),
            }
        }
        let long = format!("0V..{}V", "9".repeat(400));
        let refused = parse(&long).unwrap().of("V").unwrap_err();
        assert!(refused.contains("as far out"), "{refused}");
    }

    #[test]
    fn what_isnt_two_values_is_refused() {
        for text in [
            "",
            "..",
            "0.5V",
            "0.5V..",
            "..2.8V",
            "V..2V",
            "1.2.3V..4V",
            "--1V..2V",
            "1V-2V",
            "nan..infV",
            "-..1V",
        ] {
            assert_eq!(parse(text), Err(FORM.into()), "{text:?}");
        }
        assert!(parse("0V...5V").unwrap_err().contains("takes its 0"));
    }
}
