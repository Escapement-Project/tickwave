//! Channels a conversion adds, worked out from the capture's own: a sensor's reading from its
//! output, power, or the difference of two channels (FORMAT.md, "Derived channels"), and a digital
//! channel from an analog one's readings.

use escapement_tickwave_format::header::{Derived, Exact, Op, Scale};
use escapement_tickwave_format::model::{ChannelData, Levels, Recording};
use escapement_tickwave_format::units;
use escapement_tickwave_words::tr;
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
    /// A digital channel: high from the reading of `from` at or over `high` until one at or under
    /// `low`. `from` may be worked out too, and a figure may leave out its unit, which is then
    /// `from`'s.
    Levels {
        from: String,
        low: String,
        high: String,
    },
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
/// `has`, which are derived already, in the order asked. `levels` gives the digital ones.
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
            why: tr!("there are two channels by this name").into(),
            no_channel: false,
        });
    }
    let with = Given {
        channels,
        has,
        asked,
    };
    (asked.iter())
        .filter_map(|d| d.over(with).transpose())
        .collect()
}

/// The digital channels `asked` for, by name, each of one of `channels` or of `derived`, all those
/// worked out from them.
pub fn levels(
    channels: &[Offered<'_>],
    derived: &[Derived],
    asked: &[Derive],
) -> Result<Vec<(String, Levels)>, Error> {
    let mut channels = channels.to_vec();
    channels.extend(derived.iter().map(|d| (&*d.name, Some(&*d.unit))));
    let with = Given {
        channels: &channels,
        has: &[],
        asked,
    };
    (asked.iter())
        .filter_map(|d| Some(d.levels(with)?.map(|levels| (d.name.clone(), levels))))
        .collect()
}

fn offered(recording: &Recording) -> Vec<Offered<'_>> {
    (recording.channels.iter())
        .map(|c| match &c.data {
            ChannelData::Digital(_) => (c.name.as_str(), None),
            ChannelData::Analog(a) => (c.name.as_str(), Some(a.unit.as_str())),
        })
        .collect()
}

/// The digital channels `asked` for over `recording`, by name, and the derived channel each is of
/// where it isn't of a stored one.
pub(crate) fn digital(
    recording: &Recording,
    asked: &[Derive],
) -> Result<Vec<(String, Levels, Option<Derived>)>, Error> {
    let channels = offered(recording);
    let mut derived = resolve(&channels, &recording.derived, asked)?;
    derived.extend(recording.derived.iter().cloned());
    (levels(&channels, &derived, asked)?.into_iter())
        .map(|(name, levels)| {
            let of = derived.iter().find(|d| d.name == levels.of);
            if let Some(d) = of {
                in_step(recording, d)?;
                if !d.known() {
                    return Err(Error {
                        why: tr!("this version can't work out {name}", name = d.name),
                        name,
                        no_channel: false,
                    });
                }
            }
            Ok((name, levels, of.cloned()))
        })
        .collect()
}

/// The derived channels `asked` for, over `recording`'s channels and those derived from them, whose
/// operands must hold a sample each at the same times.
pub(crate) fn of_recording(recording: &Recording, asked: &[Derive]) -> Result<Vec<Derived>, Error> {
    let mut asked = asked.to_vec();
    asked.retain(|d| !d.is_digital());
    let derived = resolve(&offered(recording), &recording.derived, &asked)?;
    for d in &derived {
        in_step(recording, d)?;
    }
    Ok(derived)
}

/// Refuses `d` where its operands in `recording` don't hold a sample each at the same times.
fn in_step(recording: &Recording, d: &Derived) -> Result<(), Error> {
    let times = |name: &str| {
        let c = recording.channels.iter().find(|c| c.name == name)?;
        let ChannelData::Analog(a) = &c.data else {
            return None;
        };
        let grid = (a.first, a.phase, a.period, a.count, &a.breaks);
        Some((grid, &c.shaping))
    };
    match d.pair() {
        Some([a, b]) if times(a) != times(b) => Err(Error {
            name: d.name.clone(),
            why: tr!("{a} and {b} weren't sampled at the same times", a, b),
            no_channel: false,
        }),
        _ => Ok(()),
    }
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
                match zero.as_deref() {
                    Some(zero) => tr!(
                        "from {name}: {output} is {reading}, 0 at {zero}",
                        name = from,
                        output,
                        reading,
                        zero = spaced(zero)
                    ),
                    None => tr!(
                        "from {name}: {output} is {reading}",
                        name = from,
                        output,
                        reading
                    ),
                }
            }
            Rule::Power { from: [a, b] } => tr!("from {name} × {other}", name = a, other = b),
            Rule::Difference { from: [a, b] } => tr!("from {name} − {other}", name = a, other = b),
            Rule::Levels { from, low, high } => {
                let (low, high) = (spaced(low), spaced(high));
                match low == high {
                    true => tr!(
                        "from {channel}: high from {high}, low below it",
                        channel = from,
                        high
                    ),
                    false => tr!(
                        "from {channel}: high from {high}, low from {low}",
                        channel = from,
                        high,
                        low
                    ),
                }
            }
        }
    }

    /// Whether it's a digital channel, which a recording stores.
    pub(crate) fn is_digital(&self) -> bool {
        matches!(self.rule, Rule::Levels { .. })
    }

    /// The channels it's worked out from.
    pub fn operands(&self) -> &[String] {
        match &self.rule {
            Rule::Sensor { from, .. } | Rule::Levels { from, .. } => std::slice::from_ref(from),
            Rule::Power { from } | Rule::Difference { from } => from,
        }
    }

    /// The same channel named `name`, each it's worked out from by the name `of` gives it.
    pub fn renamed(&self, name: &str, of: impl Fn(&str) -> String) -> Self {
        let mut rule = self.rule.clone();
        match &mut rule {
            Rule::Sensor { from, .. } | Rule::Levels { from, .. } => *from = of(from),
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

    /// The derived channel it is; None for a digital one.
    fn over(&self, with: Given<'_>) -> Result<Option<Derived>, Error> {
        let name = &self.name;
        Ok(Some(match &self.rule {
            Rule::Levels { .. } => return Ok(None),
            Rule::Sensor { from, .. } => {
                let (unit, scale) = self.sensor(with)?;
                Derived::scale(name, unit, from, scale)
            }
            Rule::Difference { from: [a, b] } => {
                let of = |from| self.unit(from, with);
                let (its, other) = (of(a)?, of(b)?);
                if its != other {
                    return Err(self.refused(tr!(
                        "a difference is of two channels in one unit, and {a} is in {unit}, {b} \
                         in {other}",
                        a,
                        unit = format!("{its:?}"),
                        b,
                        other = format!("{other:?}")
                    )));
                }
                Derived::subtract(name, its, a, b)
            }
            Rule::Power { from: [a, b] } => {
                let (its, a_is) = self.factor(a, with)?;
                let (other, b_is) = self.factor(b, with)?;
                let ((e, base), (f, over)) = (units::split(its), units::split(other));
                let prefix = (units::PREFIXES.iter()).find(|(exp, _)| *exp == e + f);
                let (("V", "A") | ("A", "V"), Some((_, prefix))) = ((base, over), prefix) else {
                    return Err(self.refused(tr!(
                        "power is a voltage times a current, and {a} is in {unit}, {b} in \
                         {other}",
                        a,
                        unit = format!("{its:?}"),
                        b,
                        other = format!("{other:?}")
                    )));
                };
                let unit = format!("{prefix}W");
                match (a_is, b_is) {
                    (None, None) => Derived::multiply(name, &unit, a, b),
                    (None, Some((of, scale))) => {
                        Derived::multiply_scaled(name, &unit, a, of, scale)
                    }
                    (Some((of, scale)), None) => {
                        Derived::multiply_scaled(name, &unit, b, of, scale)
                    }
                    (Some(_), Some(_)) => {
                        return Err(self.refused(tr!(
                            "{a} and {b} are both worked out, and power takes one such channel",
                            a,
                            b
                        )));
                    }
                }
            }
        }))
    }

    /// Its levels in the unit of the channel they are of; None where it isn't a digital one.
    fn levels(&self, with: Given<'_>) -> Option<Result<Levels, Error>> {
        let Rule::Levels { from, low, high } = &self.rule else {
            return None;
        };
        let level = |text| {
            let not = || {
                self.refused(tr!(
                    "{text} isn't a level, such as 0.8 V or 0.8",
                    text = format!("{text:?}")
                ))
            };
            let (value, its) = figure(text).ok_or_else(not)?;
            Ok(decimal(match its {
                "" => value,
                _ => self.in_unit(value, its, text, from, self.unit(from, with)?)?,
            }))
        };
        Some((self.unit(from, with)).and_then(|_| {
            let levels = Levels {
                of: from.clone(),
                low: level(low)?,
                high: level(high)?,
            };
            match levels.figures() {
                Some(_) => Ok(levels),
                None => Err(self.refused(tr!(
                    "its low level, {low}, is over its high, {high}",
                    low,
                    high
                ))),
            }
        }))
    }

    /// `value`, which `text` gives in unit `its`, in `unit`, which channel `from` is in.
    fn in_unit(
        &self,
        value: (i128, i128),
        its: &str,
        text: &str,
        from: &str,
        unit: &str,
    ) -> Result<(i128, i128), Error> {
        if unit.is_empty() {
            return Err(self.refused(tr!("{from} states no unit; give it one first", from)));
        }
        let ((e, base), (has, unit_base)) = (units::split(its), units::split(unit));
        if base != unit_base {
            return Err(self.refused(tr!(
                "{text} isn't in {unit}, as {from} is",
                text = format!("{text:?}"),
                unit,
                from
            )));
        }
        tens(value, e - has).ok_or_else(|| self.past_2_53())
    }

    fn past_2_53(&self) -> Error {
        self.refused(tr!("its figures come to a ratio with a term past 2^53"))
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
            Some((_, None)) => tr!("{name} is digital", name = of),
            None if with.asked.iter().any(|d| d.name == of && d.is_digital()) => {
                tr!("{name} is digital", name = of)
            }
            None if derived.any(|name| name == of) => tr!(
                "{name} is worked out too, and only power takes such a channel, one that is a \
                 sensor's",
                name = of
            ),
            None => {
                let has: Vec<&str> = with.channels.iter().map(|(c, _)| *c).collect();
                let why = tr!(
                    "there's no channel {name} to work it out from; there are {list}",
                    name = format!("{of:?}"),
                    list = format!("{has:?}")
                );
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
        let digits = || self.past_2_53();
        let figure = |text: &'a str| {
            let not = || {
                self.refused(tr!(
                    "{text} isn't a number with a unit, such as 100 mV",
                    text = format!("{text:?}")
                ))
            };
            (figure(text).filter(|(_, unit)| !unit.is_empty())).ok_or_else(not)
        };
        // A figure of the sensor's output, in the channel's unit.
        let out = |text| {
            let (value, its) = figure(text)?;
            self.in_unit(value, its, text, from, unit)
        };
        let not_zero = |value: (i128, i128), text: &str| match value {
            (0, _) => Err(self.refused(tr!(
                "{text} is 0, and a sensor's output and reading can't be",
                text = format!("{text:?}")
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

/// `100mV` as `100 mV`, and `100` as it is.
fn spaced(figure: &str) -> String {
    let figure = figure.trim();
    let sign = figure.strip_prefix(['-', '+', '−']).unwrap_or(figure);
    let unit = sign.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    let number = &figure[..figure.len() - unit.len()];
    match (number, unit) {
        ("", only) | (only, "") => only.to_owned(),
        _ => format!("{number} {}", unit.trim_start()),
    }
}

/// `100mV`, `-1.5 A` or `.5 °C`: a decimal, and the unit after it, empty where there is none.
fn figure(text: &str) -> Option<((i128, i128), &str)> {
    let text = text.trim();
    let (sign, rest) = match text.strip_prefix(['-', '−']) {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.');
    let end = end.unwrap_or(rest.len());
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

/// `n / d`, a whole number of tenths, hundredths or the like, written out.
fn decimal((n, d): (i128, i128)) -> String {
    let places = d.ilog10() as usize;
    let digits = format!("{:0>1$}", n.unsigned_abs(), places + 1);
    let (whole, part) = digits.split_at(digits.len() - places);
    let sign = if n < 0 { "-" } else { "" };
    match part.trim_end_matches('0') {
        "" => format!("{sign}{whole}"),
        part => format!("{sign}{whole}.{part}"),
    }
}
