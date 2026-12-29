//! Channels a conversion adds, worked out from the capture's own (FORMAT.md, "Derived channels"):
//! a sensor's reading from its output, power, or the difference of two channels.

use escapement_tickwave_format::header::{Derived, Exact, Op, Scale};
use escapement_tickwave_format::model::{ChannelData, Recording};
use escapement_tickwave_format::units;
use serde::Deserialize;

/// A channel to add.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Derive {
    pub name: String,
    #[serde(flatten)]
    pub rule: Rule,
}

/// What it's worked out from. A channel goes by the name it's stored under, and a figure is a
/// number with its unit, such as `100 mV`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "rule", rename_all = "lowercase")]
pub enum Rule {
    /// What a sensor measures, where channel `from` is its output: `output` stands for `reading`,
    /// and `zero` is its output at 0, nothing where that is 0.
    Sensor {
        from: String,
        output: String,
        reading: String,
        #[serde(default)]
        zero: Option<String>,
    },
    /// A voltage times a current, in either order. One of the two may be a `Sensor` that's added
    /// too.
    Power { from: [String; 2] },
    /// The first less the second.
    Difference { from: [String; 2] },
}

/// Why a channel can't be worked out as asked.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{name}: {why}")]
pub struct Error {
    /// The channel asked for.
    pub name: String,
    pub why: String,
    /// A channel it's worked out from isn't there.
    pub no_channel: bool,
}

/// A channel to work from: its name, and its unit, or None where it's digital.
pub type Offered<'a> = (&'a str, Option<&'a str>);

/// A power's factor: its unit, and for a sensor's reading, the channel it's worked out from and
/// how.
type Factor<'a> = (&'a str, Option<(&'a str, Scale)>);

/// What a channel asked for can be worked out from: the channels, those `derived` from them already,
/// and the others asked for.
#[derive(Clone, Copy)]
struct Given<'a> {
    channels: &'a [Offered<'a>],
    has: &'a [Derived],
    asked: &'a [Derive],
}

/// The derived channels `asked` for, over `channels` and, for a power, the sensors' readings among
/// `has`, which are derived already, in the order asked.
pub fn resolve(
    channels: &[Offered<'_>],
    has: &[Derived],
    asked: &[Derive],
) -> Result<Vec<Derived>, Error> {
    let mut names: Vec<&str> = channels.iter().map(|(name, _)| *name).collect();
    names.extend(has.iter().map(|d| d.name.as_str()));
    names.extend(asked.iter().map(|d| d.name.as_str()));
    names.sort_unstable();
    if let Some(two) = names.windows(2).find(|w| w[0] == w[1]) {
        return Err(Error {
            name: two[0].to_owned(),
            why: "there are two channels by this name".into(),
            no_channel: false,
        });
    }
    let with = Given {
        channels,
        has,
        asked,
    };
    (asked.iter()).map(|d| d.over(with)).collect()
}

/// The derived channels `asked` for, over `recording`'s channels and those derived from them, whose
/// operands must hold a sample each at the same times.
pub(crate) fn of_recording(recording: &Recording, asked: &[Derive]) -> Result<Vec<Derived>, Error> {
    let channels: Vec<Offered<'_>> = (recording.channels.iter())
        .map(|c| match &c.data {
            ChannelData::Digital(_) => (c.name.as_str(), None),
            ChannelData::Analog(a) => (c.name.as_str(), Some(a.unit.as_str())),
        })
        .collect();
    let derived = resolve(&channels, &recording.derived, asked)?;
    let times = |name: &str| {
        let c = recording.channels.iter().find(|c| c.name == name)?;
        let ChannelData::Analog(a) = &c.data else {
            return None;
        };
        let grid = (a.first, a.phase, a.period, a.count, &a.breaks);
        Some((grid, &c.shaping))
    };
    for d in &derived {
        if let Some([a, b]) = d.pair()
            && times(a) != times(b)
        {
            return Err(Error {
                name: d.name.clone(),
                why: format!("{a} and {b} weren't sampled at the same times"),
                no_channel: false,
            });
        }
    }
    Ok(derived)
}

impl Derive {
    /// What it's worked out from, as a list of channels says after its name: `from VSENSE: 100 mV
    /// is 1 mA, 0 at 3 mV`. The Open page says the same, both held to testdata/view/capture.json.
    pub fn about(&self) -> String {
        match &self.rule {
            Rule::Sensor {
                from,
                output,
                reading,
                zero,
            } => {
                let (output, reading) = (spaced(output), spaced(reading));
                let zero = (zero.as_deref()).map(|z| format!(", 0 at {}", spaced(z)));
                let zero = zero.unwrap_or_default();
                format!("from {from}: {output} is {reading}{zero}")
            }
            Rule::Power { from: [a, b] } => format!("from {a} × {b}"),
            Rule::Difference { from: [a, b] } => format!("from {a} − {b}"),
        }
    }

    /// The channels it's worked out from.
    pub fn operands(&self) -> &[String] {
        match &self.rule {
            Rule::Sensor { from, .. } => std::slice::from_ref(from),
            Rule::Power { from } | Rule::Difference { from } => from,
        }
    }

    /// The same channel named `name`, each it's worked out from by the name `of` gives it.
    pub fn renamed(&self, name: &str, of: impl Fn(&str) -> String) -> Self {
        let mut rule = self.rule.clone();
        match &mut rule {
            Rule::Sensor { from, .. } => *from = of(from),
            Rule::Power { from } | Rule::Difference { from } => {
                *from = from.each_ref().map(|c| of(c));
            }
        }
        Self {
            name: name.to_owned(),
            rule,
        }
    }

    fn refused(&self, why: impl Into<String>) -> Error {
        Error {
            name: self.name.clone(),
            why: why.into(),
            no_channel: false,
        }
    }

    fn over(&self, with: Given<'_>) -> Result<Derived, Error> {
        let name = &self.name;
        match &self.rule {
            Rule::Sensor { from, .. } => {
                let (unit, scale) = self.sensor(with)?;
                Ok(Derived::scale(name, unit, from, scale))
            }
            Rule::Difference { from: [a, b] } => {
                let of = |from| self.unit(from, with);
                let (its, other) = (of(a)?, of(b)?);
                if its != other {
                    return Err(self.refused(format!(
                        "a difference is of two channels in one unit, and {a} is in {its:?}, {b} \
                         in {other:?}"
                    )));
                }
                Ok(Derived::subtract(name, its, a, b))
            }
            Rule::Power { from: [a, b] } => {
                let (its, a_is) = self.factor(a, with)?;
                let (other, b_is) = self.factor(b, with)?;
                let ((e, base), (f, over)) = (units::split(its), units::split(other));
                let prefix = (units::PREFIXES.iter()).find(|(exp, _)| *exp == e + f);
                let (("V", "A") | ("A", "V"), Some((_, prefix))) = ((base, over), prefix) else {
                    return Err(self.refused(format!(
                        "power is a voltage times a current, and {a} is in {its:?}, {b} in \
                         {other:?}"
                    )));
                };
                let unit = format!("{prefix}W");
                match (a_is, b_is) {
                    (None, None) => Ok(Derived::multiply(name, &unit, a, b)),
                    (None, Some((of, scale))) => {
                        Ok(Derived::multiply_scaled(name, &unit, a, of, scale))
                    }
                    (Some((of, scale)), None) => {
                        Ok(Derived::multiply_scaled(name, &unit, b, of, scale))
                    }
                    (Some(_), Some(_)) => Err(self.refused(format!(
                        "{a} and {b} are both worked out, and power takes one such channel"
                    ))),
                }
            }
        }
    }

    fn factor<'a>(&self, of: &str, with: Given<'a>) -> Result<Factor<'a>, Error> {
        if let Some(d) = with.asked.iter().find(|d| d.name == of)
            && let Rule::Sensor { from, .. } = &d.rule
        {
            let (unit, scale) = d.sensor(with)?;
            return Ok((unit, Some((from, scale))));
        }
        if let Some(d) = with.has.iter().find(|d| d.name == of)
            && let (Op::Scale, [from], Some(scale)) = (&d.op, &d.operands[..], d.terms())
        {
            return Ok((&d.unit, Some((from, scale))));
        }
        Ok((self.unit(of, with)?, None))
    }

    /// The unit of stored analog channel `of`.
    fn unit<'a>(&self, of: &str, with: Given<'a>) -> Result<&'a str, Error> {
        let derived = with.has.iter().map(|d| &d.name);
        let mut derived = derived.chain(with.asked.iter().map(|d| &d.name));
        let why = match with.channels.iter().find(|(c, _)| *c == of) {
            Some((_, Some(unit))) => return Ok(unit),
            Some((_, None)) => format!("{of} is digital"),
            None if derived.any(|name| name == of) => format!(
                "{of} is worked out too, and only power takes such a channel, one that is a \
                 sensor's"
            ),
            None => {
                let has: Vec<&str> = with.channels.iter().map(|(c, _)| *c).collect();
                let why =
                    format!("there's no channel {of:?} to work it out from; there are {has:?}");
                return Err(Error {
                    no_channel: true,
                    ..self.refused(why)
                });
            }
        };
        Err(self.refused(why))
    }

    /// The unit a sensor's reading is in, without its prefix, and what gives it from the sensor's
    /// output.
    fn sensor<'a>(&'a self, with: Given<'_>) -> Result<(&'a str, Scale), Error> {
        let Rule::Sensor {
            from,
            output,
            reading,
            zero,
        } = &self.rule
        else {
            unreachable!("asked of a sensor's rule")
        };
        let unit = self.unit(from, with)?;
        if unit.is_empty() {
            return Err(self.refused(format!("{from} states no unit; give it one first")));
        }
        let digits = || self.refused("its figures come to a ratio with a term past 2^53");
        let figure = |text: &'a str| {
            let not = || {
                self.refused(format!(
                    "{text:?} isn't a number with a unit, such as 100 mV"
                ))
            };
            figure(text).ok_or_else(not)
        };
        // A figure of the sensor's output, in the channel's unit.
        let out = |text| {
            let (value, its) = figure(text)?;
            let ((e, base), (has, unit_base)) = (units::split(its), units::split(unit));
            if base != unit_base {
                return Err(self.refused(format!("{text:?} isn't in {unit}, as {from} is")));
            }
            tens(value, e - has).ok_or_else(digits)
        };
        let not_zero = |value: (i128, i128), text: &str| match value {
            (0, _) => Err(self.refused(format!(
                "{text:?} is 0, and a sensor's output and reading can't be"
            ))),
            value => Ok(value),
        };
        let (on, od) = not_zero(out(output)?, output)?;
        let zero = zero.as_deref().map(out).transpose()?.unwrap_or((0, 1));
        let (value, its) = figure(reading)?;
        let (e, base) = units::split(its);
        let (rn, rd) = not_zero(tens(value, e).ok_or_else(digits)?, reading)?;
        // The reading over the output, its sign on the numerator.
        let scale = (rn.checked_mul(od))
            .zip(rd.checked_mul(on))
            .and_then(|(n, d)| Exact::lowest(n * d.signum(), d.abs()))
            .zip(Exact::lowest(zero.0, zero.1))
            .and_then(|(factor, zero)| Scale::new(factor, zero))
            .ok_or_else(digits)?;
        Ok((base, scale))
    }
}

/// `100mV` as `100 mV`.
fn spaced(figure: &str) -> String {
    let figure = figure.trim();
    let sign = figure.strip_prefix(['-', '+', '−']).unwrap_or(figure);
    let unit = sign.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    let number = &figure[..figure.len() - unit.len()];
    match number.is_empty() {
        true => unit.to_owned(),
        false => format!("{number} {}", unit.trim_start()),
    }
}

/// `100mV`, `-1.5 A` or `.5 °C`: a decimal, and a unit after it.
fn figure(text: &str) -> Option<((i128, i128), &str)> {
    let text = text.trim();
    let (sign, rest) = match text.strip_prefix(['-', '−']) {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let (number, unit) = (&rest[..end], rest[end..].trim_start());
    let (whole, part) = number.split_once('.').unwrap_or((number, ""));
    if whole.is_empty() && part.is_empty() || unit.contains(char::is_whitespace) {
        return None;
    }
    let digits = format!("{whole}{part}").parse::<i128>().ok()?;
    let den = 10i128.checked_pow(u32::try_from(part.len()).ok()?)?;
    // `1e3 A` is no unit: a number is written out.
    let exponent = unit.strip_prefix(['e', 'E']).is_some_and(|after| {
        after.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '+')
    });
    (!exponent).then_some(((sign * digits, den), unit))
}

/// `n / d` × 10^`e`.
fn tens((n, d): (i128, i128), e: i32) -> Option<(i128, i128)> {
    let by = 10i128.checked_pow(e.unsigned_abs())?;
    Some(match e {
        ..0 => (n, d.checked_mul(by)?),
        _ => (n.checked_mul(by)?, d),
    })
}
