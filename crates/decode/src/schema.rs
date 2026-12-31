//! What a decoder declares: its name and versions, and the schema its output keeps to. A schema is
//! data: a decoder built into tickwave declares one statically through borrowed names, and one
//! loaded at run time hands one over owned. The host checks it when the decoder is added, then
//! every item against it.

use crate::Mode;
use crate::output::{Element, FieldId, Id, KindId, LinkId, Ref, Value};
use crate::store::Item;
use std::{borrow::Cow, collections::HashSet, fmt};

pub type Name = Cow<'static, str>;

/// The version of the contract between a decoder and this host. A decoder built for another is
/// refused.
pub const CONTRACT: u32 = 2;

/// A decoder as the host adds it.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Definition {
    /// The decoder's name, which a recipe names.
    pub name: Name,
    /// Its major version, which is its output schema's: kinds and fields keep their meaning within
    /// it.
    pub version: u32,
    /// Its output version, within the major: raised each time the items it emits for some input
    /// change, or its schema's kinds, fields, sequences, links, roles, reasons, needs or causes do.
    /// A decode record is keyed to it.
    #[cfg_attr(feature = "external", serde(default))]
    pub output: u32,
    /// Its state version: raised each time the bytes of its state change for some input, or what it
    /// makes of them. A decode record keeps no checkpoint of one at 0.
    #[cfg_attr(feature = "external", serde(default))]
    pub state: u32,
    /// The contract it was built for, `CONTRACT` as it stood then.
    pub contract: u32,
    /// The inputs it takes, each a binding may pick: the wire, or another analysis's output. The
    /// decoder's factory is told which one its binding picked (`Bound::input`).
    #[cfg_attr(feature = "external", serde(default = "the_wire"))]
    pub inputs: Vec<InputDecl>,
    /// The wire ports it reads through its wire input: a window's port numbers index this list,
    /// and a binding names a channel for each, or leaves out one declared optional.
    #[cfg_attr(feature = "external", serde(default))]
    pub ports: Vec<PortDecl>,
    /// The runs of its ports of which a binding gives as many as it has.
    #[cfg_attr(feature = "external", serde(default))]
    pub lines: Vec<LinesDecl>,
    /// What a binding may set, each with its default. The host hands a run's decoder the values
    /// it bound, and keys checkpoints on them.
    #[cfg_attr(feature = "external", serde(default))]
    pub settings: Vec<SettingDecl>,
    /// It tells short pulses from edges itself, so the host adds no setting for that
    /// ([`PULSE_AT_LEAST`]).
    #[cfg_attr(feature = "external", serde(default))]
    pub judges_pulses: bool,
    pub schema: Schema,
    /// What tells this build of it from any other, where it was loaded at run time: nothing holds
    /// such a decoder to its versions, so a decode record names the build that made it. The loader
    /// gives it, never the decoder.
    #[cfg_attr(feature = "external", serde(skip))]
    pub build: Option<Name>,
}

/// What a definition written by hand may leave out.
#[cfg(feature = "external")]
fn the_wire() -> Vec<InputDecl> {
    vec![InputDecl::Wire]
}

#[cfg(feature = "external")]
fn one() -> usize {
    1
}

/// An input a decoder takes.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum InputDecl {
    /// The wire, through the definition's ports.
    Wire,
    /// Another analysis's output.
    Upstream(UpstreamDecl),
}

/// Another analysis's output as an input: the analyses that may give it, by their definition's
/// name, and the kinds it reads of them, whole or a part at a time. One that reads parts names the
/// sequences it reads. It may name the fields it reads of a kind, and reads no other of that kind.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct UpstreamDecl {
    /// The input's name, which a recipe binds an analysis to. Alternatives may share one.
    pub port: Name,
    /// The definitions whose analyses it takes; any analysis's where empty.
    #[cfg_attr(feature = "external", serde(default))]
    pub from: Vec<Name>,
    #[cfg_attr(feature = "external", serde(default))]
    pub kinds: Vec<Name>,
    pub mode: Mode,
    #[cfg_attr(feature = "external", serde(default))]
    pub sequences: Vec<Name>,
    /// The fields it reads of each kind it names here; every field of a kind it doesn't name.
    #[cfg_attr(feature = "external", serde(default))]
    pub fields: Vec<(Name, Vec<Name>)>,
    /// A sentence saying what it is, for a form that binds it.
    pub about: Option<Name>,
}

impl UpstreamDecl {
    /// An input named `port` taking any analysis's items in `mode`, no kinds yet.
    pub fn new(port: impl Into<Name>, mode: Mode) -> Self {
        Self {
            port: port.into(),
            from: vec![],
            kinds: vec![],
            mode,
            sequences: vec![],
            fields: vec![],
            about: None,
        }
    }

    /// Takes only analyses of these definitions.
    pub fn from<N: Into<Name>>(mut self, definitions: impl IntoIterator<Item = N>) -> Self {
        self.from = names(definitions);
        self
    }

    pub fn with_kinds<N: Into<Name>>(mut self, kinds: impl IntoIterator<Item = N>) -> Self {
        self.kinds = names(kinds);
        self
    }

    /// The sequences whose elements it reads. Only an input that reads parts may name any: the host
    /// doesn't hold an open item's elements, so a whole item would come with its last frame's
    /// alone.
    pub fn with_sequences<N: Into<Name>>(mut self, sequences: impl IntoIterator<Item = N>) -> Self {
        self.sequences = names(sequences);
        self
    }

    /// Reads only these fields of `kind`, one of its kinds, each by its place here.
    pub fn with_fields<N: Into<Name>>(
        mut self,
        kind: impl Into<Name>,
        fields: impl IntoIterator<Item = N>,
    ) -> Self {
        self.fields.push((kind.into(), names(fields)));
        self
    }

    /// Whether it reads field `field` of kind `kind`: a kind it reads, and a field it names of it
    /// or any field of a kind it names none of.
    pub fn reads(&self, kind: &str, field: &str) -> bool {
        self.kinds.iter().any(|k| k == kind)
            && (self.fields.iter())
                .find(|(k, _)| k == kind)
                .is_none_or(|(_, fs)| fs.iter().any(|f| f == field))
    }

    pub fn about(mut self, about: impl Into<Name>) -> Self {
        self.about = Some(about.into());
        self
    }
}

impl From<UpstreamDecl> for InputDecl {
    fn from(u: UpstreamDecl) -> Self {
        InputDecl::Upstream(u)
    }
}

/// A wire port, by name. A binding may leave out an optional one, and the decoder is told which
/// ports it has.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct PortDecl {
    pub name: Name,
    /// A second name, for a form to show beside the first and to find a channel by: SPI's MOSI is IO0
    /// where a word takes four lines. A recipe binds the port by its first name alone.
    #[cfg_attr(feature = "external", serde(default))]
    pub also: Option<Name>,
    #[cfg_attr(feature = "external", serde(default))]
    pub optional: bool,
    /// A sentence saying what it is, for a form that binds it.
    pub about: Option<Name>,
    /// Several drivers take turns on it, as a probe and a target on a data line: a view paints
    /// its channel by who drives each part of the items.
    #[cfg_attr(feature = "external", serde(default))]
    pub shared: bool,
}

impl PortDecl {
    /// A port a binding must give a channel.
    pub fn new(name: impl Into<Name>) -> Self {
        Self {
            name: name.into(),
            also: None,
            optional: false,
            about: None,
            shared: false,
        }
    }

    /// A second name.
    pub fn also(mut self, name: impl Into<Name>) -> Self {
        self.also = Some(name.into());
        self
    }

    pub fn about(mut self, about: impl Into<Name>) -> Self {
        self.about = Some(about.into());
        self
    }

    /// A port a binding may leave out.
    pub fn optional(mut self) -> Self {
        self.optional = true;
        self
    }

    /// A port several drivers take turns on.
    pub fn shared(mut self) -> Self {
        self.shared = true;
        self
    }

    /// What a form calls it: both its names, as `MOSI, IO0`, where it has two.
    pub fn called(&self) -> Name {
        match &self.also {
            Some(also) => format!("{}, {also}", self.name).into(),
            None => self.name.clone(),
        }
    }
}

impl From<&'static str> for PortDecl {
    fn from(name: &'static str) -> Self {
        Self::new(name)
    }
}

/// A run of ports of which a binding gives the first few: the data lines of a bus that comes in
/// several widths. A recipe names a channel for each as for any port. How many have one is the
/// count, and no setting says it again.
///
/// The ports of the least count are each needed or optional as they're declared, so SPI's MOSI may
/// be left out beside its MISO. A greater count needs all of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct LinesDecl {
    /// What they are, as a form and a refusal call them.
    pub name: Name,
    /// How many of them a binding may give, the fewest first. 0 where it may give none at all: a
    /// binding of a run without it gives one at least.
    pub counts: Vec<u8>,
    /// Its ports as declared, as many as its last count.
    pub ports: Vec<PortDecl>,
    /// The place of its first port among the definition's.
    first: usize,
}

impl LinesDecl {
    /// `ports`, of which a binding gives one of `counts`.
    pub fn new<P: Into<PortDecl>>(
        name: impl Into<Name>,
        counts: impl IntoIterator<Item = u8>,
        ports: impl IntoIterator<Item = P>,
    ) -> Self {
        Self {
            name: name.into(),
            counts: counts.into_iter().collect(),
            ports: ports.into_iter().map(Into::into).collect(),
            first: 0,
        }
    }

    /// Ports named after the run, each with its number: `DAT0`, `DAT1` and on.
    pub fn numbered(name: impl Into<Name>, counts: impl IntoIterator<Item = u8>) -> Self {
        let mut lines = Self::new(name, counts, [] as [PortDecl; 0]);
        let most = lines.counts.last().copied().unwrap_or(0);
        lines.ports = (0..most)
            .map(|k| PortDecl::new(format!("{}{k}", lines.name)))
            .collect();
        lines
    }

    /// The places of its ports among the definition's.
    pub fn places(&self) -> std::ops::Range<usize> {
        self.first..self.first + self.ports.len()
    }

    /// Whether its ports are among the `ports` a definition declares, as `with_lines` puts them. One
    /// that came as data may say otherwise.
    #[cfg(feature = "external")]
    pub(crate) fn is_among(&self, ports: usize) -> bool {
        let end = self.first.checked_add(self.ports.len());
        end.is_some_and(|end| end <= ports)
    }

    /// The least count that gives any.
    fn least(&self) -> usize {
        let least = self.counts.iter().find(|&&n| n > 0);
        least.map_or(0, |&n| usize::from(n))
    }

    /// The most of its counts that `has`, whether a port has a channel by its place among its own,
    /// fills. The least where it fills none.
    pub fn filled(&self, has: impl Fn(usize) -> bool) -> usize {
        let fills = |&&n: &&u8| self.count(|k| k < n.into() && has(k)) == Ok(n);
        let most = self.counts.iter().rev().find(fills);
        most.map_or(self.least(), |&n| n.into())
    }

    /// The count of a binding that gives a channel to those of its ports that `has` says, as
    /// `filled` takes it: the least that takes in every one given.
    pub fn count(&self, has: impl Fn(usize) -> bool) -> Result<u8, WrongLines> {
        let wants = self.covering(&has);
        self.check(wants, has).map(|()| wants)
    }

    /// The least of its counts that takes in every port that `has` says has a channel, and so the one
    /// a form starts with. Whether each of its ports has one, `check` says.
    pub fn covering(&self, has: impl Fn(usize) -> bool) -> u8 {
        let given = (0..self.ports.len()).rev().find(|&k| has(k));
        let given = given.map_or(0, |k| k + 1);
        let covers = |&&n: &&u8| usize::from(n) >= given;
        self.counts.iter().find(covers).copied().unwrap_or(0)
    }

    /// Whether the first `wants` of its ports, one of its counts, have the channels that so many need,
    /// as `has` says. A form asks this of the count its reader chose, while some have none yet.
    pub fn check(&self, wants: u8, has: impl Fn(usize) -> bool) -> Result<(), WrongLines> {
        let least = self.least();
        let own = self.ports.iter().enumerate().take(wants.into());
        let mut missing: Vec<Name> = (own
            .filter(|&(k, p)| !has(k) && (usize::from(wants) > least || !p.optional)))
        .map(|(_, p)| p.name.clone())
        .collect();
        let any = wants > 0 && missing.is_empty() && !(0..wants.into()).any(&has);
        if any {
            missing = self.ports[..least.min(self.ports.len())]
                .iter()
                .map(|p| p.name.clone())
                .collect();
        }
        match missing.is_empty() {
            true => Ok(()),
            false => Err(WrongLines {
                lines: self.name.clone(),
                counts: self.counts.clone(),
                wants,
                missing,
                any,
            }),
        }
    }
}

/// The channels given a run of lines are no count that it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct WrongLines {
    pub lines: Name,
    /// The counts it takes.
    pub counts: Vec<u8>,
    /// The least of them that takes in every line given.
    pub wants: u8,
    /// The ports that count needs a channel for.
    pub missing: Vec<Name>,
    /// A channel for any one of those would do.
    pub any: bool,
}

impl std::error::Error for WrongLines {}

impl fmt::Display for WrongLines {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = |of: &[String], and: &str| match of {
            [] => String::new(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} {and} {last}", rest.join(", ")),
        };
        let missing: Vec<String> = self.missing.iter().map(Name::to_string).collect();
        if self.any {
            return write!(
                f,
                "{} needs a channel for {}",
                self.lines,
                list(&missing, "or")
            );
        }
        let counts: Vec<String> = self.counts.iter().map(u8::to_string).collect();
        let each = match missing.len() {
            1 => "needs a channel",
            _ => "need a channel each",
        };
        let noun = match self.counts[..] {
            [1] => "line",
            _ => "lines",
        };
        let (lines, wants) = (&self.lines, self.wants);
        let (counts, missing) = (list(&counts, "or"), list(&missing, "and"));
        write!(
            f,
            "{lines} takes {counts} {noun}: for {wants}, {missing} {each}"
        )
    }
}

/// The setting that the host adds to each decoder of the wire, but for one that judges pulses itself
/// ([`Definition::judges_pulses`]): how long a pulse on one of its lines lasts at least, for the
/// decoder to be given it.
///
/// A line changes level where it then holds the new one at least so long, and a change the decoder
/// is given is at the tick the line made it. A line that goes to and fro, each time for less, keeps
/// the level it had until it holds one. A pulse is short only where the recording shows both its
/// ends: one that a gap or the recording's end cuts is given.
///
/// It's a time, and is held as the fewest ticks that last as long.
pub const PULSE_AT_LEAST: &str = "pulse_at_least";

/// A setting, which a recipe gives by name. A binding that leaves it out takes its default.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct SettingDecl {
    pub name: Name,
    pub ty: SettingType,
    /// The inputs it applies to; every input where empty. A binding to another input that gives it
    /// is refused.
    #[cfg_attr(feature = "external", serde(default))]
    pub inputs: Vec<InputId>,
    /// A sentence saying what it is, for a form that binds it.
    pub about: Option<Name>,
    /// What a form calls it, in words, where the name is a key ("Overrun detection" for
    /// `orundetect`). A recipe, a sidecar and a record give it by its name alone.
    pub label: Option<Name>,
    /// How a form shows a whole number or a list's: decimal where None.
    pub notation: Option<Notation>,
    /// What each entry of a list is, a form numbering them from 0: "AP" for "AP 0", "AP 1".
    pub entries: Option<Name>,
    /// Where it changes only the decoder's output: the fields it may change, by
    /// name, in whichever of the schema's kinds have them, besides who drives. It never reaches
    /// what the decoder saves as its state. None for a setting that may.
    pub output_only: Option<Vec<Name>>,
    /// Whether a time binds to the fewest ticks that last at least as long, rather than to the
    /// nearest whole number of them.
    pub at_least: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum SettingType {
    Flag {
        default: bool,
    },
    /// A whole number from `min` to `max`.
    Int {
        min: i64,
        max: i64,
        default: i64,
    },
    /// One of `names`, given by name; `default` indexes them.
    Choice {
        names: Vec<Name>,
        default: usize,
    },
    /// Whole numbers, each from `min` to `max`, at most `at_most` of them.
    List {
        min: i64,
        max: i64,
        at_most: usize,
        default: Vec<i64>,
    },
    /// A length of time, given with its unit ("20 ms"). A binding converts it to ticks of the
    /// analysis's timeline, which the decoder reads (`Bound::time`): the nearest whole number of
    /// them, or the fewest that last at least as long (`SettingDecl::at_least`).
    Time {
        default: Time,
    },
    /// A number with at most `places` decimal places, held exactly as a whole number of
    /// 10^-`places` units, from `min` to `max` (`Bound::decimal`): with 2 places, 0.5 is 50.
    Decimal {
        places: u8,
        min: i64,
        max: i64,
        default: i64,
    },
}

/// A decimal number, held exactly as a whole number of 10^-places units with no place to spare:
/// 0.5 is 5 tenths, and 2.50 is 2.5. What a decimal setting gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Decimal {
    units: i64,
    places: u8,
}

impl Decimal {
    /// The most places a decimal holds: 10^18 is the largest power of ten an i64 holds.
    pub const PLACES_AT_MOST: u8 = 18;

    /// `units` of 10^-`places`, with as few places as write it; None past `PLACES_AT_MOST`.
    pub fn new(mut units: i64, mut places: u8) -> Option<Self> {
        if places > Self::PLACES_AT_MOST {
            return None;
        }
        while places > 0 && units % 10 == 0 {
            (units, places) = (units / 10, places - 1);
        }
        Some(Self { units, places })
    }

    /// Its whole number of 10^-`places()` units.
    pub fn units(self) -> i64 {
        self.units
    }

    /// The decimal places it takes to write it.
    pub fn places(self) -> u8 {
        self.places
    }

    /// Its whole number of 10^-`places` units: None where it takes more places, or past i64.
    pub fn at(self, places: u8) -> Option<i64> {
        let more = places.checked_sub(self.places)?;
        self.units.checked_mul(10i64.checked_pow(u32::from(more))?)
    }

    /// A decimal as written: an optional minus, digits, and a point with digits after it where it
    /// has places: "2", "0.5", "-1.25". None for anything else, past `PLACES_AT_MOST` places, or
    /// past i64.
    pub fn parse(text: &str) -> Option<Self> {
        let digits = |d: &str| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit());
        let (negative, number) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
        if !digits(whole) || (number.contains('.') && !digits(fraction)) {
            return None;
        }
        let places = u8::try_from(fraction.len()).ok()?;
        if places > Self::PLACES_AT_MOST {
            return None;
        }
        let units: i64 = format!("{whole}{fraction}").parse().ok()?;
        Self::new(if negative { -units } else { units }, places)
    }
}

impl Ord for Decimal {
    /// By number, as `Eq` has it: 2.5 is below 10, and 2.50 is 2.5.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let places = self.places.max(other.places);
        // At most 18 places and an i64 of units: 10^18 times an i64 fits an i128.
        let at = |d: &Self| i128::from(d.units) * 10i128.pow(u32::from(places - d.places));
        at(self).cmp(&at(other))
    }
}

impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Decimal {
    /// In as few places as write it: "0.5", "2", "-0.05".
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let places = usize::from(self.places);
        let digits = self.units.unsigned_abs().to_string();
        let sign = if self.units < 0 { "-" } else { "" };
        if places == 0 {
            return write!(f, "{sign}{digits}");
        }
        let padded = format!("{digits:0>width$}", width = places + 1);
        let (whole, fraction) = padded.split_at(padded.len() - places);
        write!(f, "{sign}{whole}.{fraction}")
    }
}

/// A length of time, held exactly in picoseconds: what a time-valued setting gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
pub struct Time(u64);

impl Time {
    pub const ZERO: Time = Time(0);

    pub const fn ps(ps: u64) -> Self {
        Self(ps)
    }

    pub const fn ns(ns: u64) -> Self {
        Self(ns.saturating_mul(1_000))
    }

    pub const fn us(us: u64) -> Self {
        Self(us.saturating_mul(1_000_000))
    }

    pub const fn ms(ms: u64) -> Self {
        Self(ms.saturating_mul(1_000_000_000))
    }

    pub fn picoseconds(self) -> u64 {
        self.0
    }

    /// A decimal, one space and a unit (s, ms, us or µs, ns, ps), as a recipe gives it: "20 ms",
    /// "1.5 us". None for anything else, a fraction finer than a picosecond, or a time past
    /// 2^64 ps.
    pub fn parse(text: &str) -> Option<Self> {
        let (number, unit) = text.split_once(' ')?;
        let scale: u32 = match unit {
            "s" => 12,
            "ms" => 9,
            "us" | "µs" => 6,
            "ns" => 3,
            "ps" => 0,
            _ => return None,
        };
        let digits = |d: &str| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit());
        let (whole, fraction) = match number.split_once('.') {
            Some((w, f)) if digits(f) => (w, f),
            Some(_) => return None,
            None => (number, ""),
        };
        if !digits(whole) || fraction.len() > scale as usize || whole.len() > 20 {
            return None;
        }
        let mut ps: u128 = whole.parse().ok()?;
        ps = ps.checked_mul(10u128.pow(scale))?;
        if !fraction.is_empty() {
            let f: u128 = fraction.parse().ok()?;
            ps = ps.checked_add(f * 10u128.pow(scale - fraction.len() as u32))?;
        }
        u64::try_from(ps).ok().map(Self)
    }

    /// `ticks` ticks `tick` long, to the nearest picosecond: where a tick is a picosecond or
    /// longer, a time that converts back to them (`ticks`). None for a negative count, or past
    /// 2^64 ps.
    pub fn from_ticks(ticks: i64, tick: TickLength) -> Option<Self> {
        let (n, d) = in_ps(ticks, tick)?;
        u64::try_from(nearest(n, d)?).ok().map(Self)
    }

    /// `ticks` ticks `tick` long, in whole picoseconds rounded down: where a tick is a picosecond
    /// or longer, a time that converts back to them rounded up (`ticks_at_least`). None as
    /// `from_ticks`.
    pub fn from_ticks_at_most(ticks: i64, tick: TickLength) -> Option<Self> {
        let (n, d) = in_ps(ticks, tick)?;
        u64::try_from(n.checked_div(d)?).ok().map(Self)
    }

    /// The nearest whole number of ticks `tick` long, half away from zero; None past `Tick`.
    pub fn ticks(self, tick: TickLength) -> Option<i64> {
        let (n, d) = self.over(tick);
        i64::try_from(nearest(n, d)?).ok()
    }

    /// The fewest whole ticks `tick` long that last at least as long; None past `Tick`.
    pub fn ticks_at_least(self, tick: TickLength) -> Option<i64> {
        let (n, d) = self.over(tick);
        i64::try_from(n.checked_div(d)? + u128::from(n % d > 0)).ok()
    }

    /// It over `tick`, as a fraction.
    fn over(self, tick: TickLength) -> (u128, u128) {
        // ps / (num / den s) = ps * den / (num * 10^12). Each product is of two u64s, and the
        // second's factors are below 2^64 and 2^40: neither overflows.
        let n = u128::from(self.0) * u128::from(tick.den);
        (n, u128::from(tick.num) * 1_000_000_000_000)
    }
}

/// `ticks` ticks `tick` long in picoseconds, as a fraction; None for a negative count.
fn in_ps(ticks: i64, tick: TickLength) -> Option<(u128, u128)> {
    let n = (u128::try_from(ticks).ok()?)
        .checked_mul(u128::from(tick.num))?
        .checked_mul(1_000_000_000_000)?;
    Some((n, u128::from(tick.den)))
}

/// `n / d` to the nearest whole number, half up; None where `d` is zero.
fn nearest(n: u128, d: u128) -> Option<u128> {
    let (q, r) = (n.checked_div(d)?, n % d);
    Some(if r >= d - r { q + 1 } else { q })
}

impl fmt::Display for Time {
    /// In the largest unit that writes it whole, or picoseconds.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let units = [
            (1_000_000_000_000, "s"),
            (1_000_000_000, "ms"),
            (1_000_000, "us"),
            (1_000, "ns"),
        ];
        for (scale, unit) in units {
            if self.0 != 0 && self.0.is_multiple_of(scale) {
                return write!(f, "{} {unit}", self.0 / scale);
            }
        }
        if self.0 == 0 {
            return write!(f, "0 ns");
        }
        write!(f, "{} ps", self.0)
    }
}

/// How long one tick of a timeline is: `num / den` seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TickLength {
    pub num: u64,
    pub den: u64,
}

/// A setting's value as a binding gives it, as a recipe's TOML holds it: a choice by its name, a
/// time as text with its unit or as a `Time`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Setting {
    Flag(bool),
    Int(i64),
    Name(Name),
    List(Vec<i64>),
    Time(Time),
    Decimal(Decimal),
    /// A value of a type no setting takes yet, as its JSON: no binding takes it, and a tool that
    /// writes its table again writes it as it was.
    Other(String),
}

/// A setting, by its index in the definition's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SettingId(pub u16);

/// A run of lines, by its index in the definition's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinesId(pub u16);

/// An input, by its index in the definition's inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
pub struct InputId(pub u16);

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum FieldType {
    /// A spanned part with no value, such as a turnaround.
    Phase,
    Bool,
    Word {
        bits: u8,
    },
    Name(Vec<Name>),
    Text {
        max: usize,
    },
    Bits {
        max: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum ElementType {
    Bit,
    /// What so many lines held at one clock, the first line in the lowest bit, 1 to
    /// [`Self::LINES_AT_MOST`] lines. On a wider bus each clock is a word, and so an item, of its own.
    Lines(u8),
    /// An index into a declared list of at most 256 names, such as TAP states.
    Name(Vec<Name>),
}

impl ElementType {
    /// The most lines an element holds the levels of.
    pub const LINES_AT_MOST: u8 = 8;

    /// The most an element's value may be.
    pub(crate) fn most(&self) -> usize {
        match self {
            Self::Bit => 1,
            Self::Lines(n) => (1 << (*n).min(Self::LINES_AT_MOST)) - 1,
            Self::Name(names) => names.len().saturating_sub(1),
        }
    }

    /// `value` as a view draws it in its cell: in hex for several lines, otherwise in decimal.
    pub fn figure(&self, value: u8) -> String {
        match self {
            Self::Lines(_) => format!("{value:X}"),
            _ => value.to_string(),
        }
    }

    /// How many digits wide a view makes each cell of a sequence: 2 where a figure of several lines
    /// takes two, 1 for anything else.
    pub fn digits(&self, elements: &[Element]) -> u8 {
        let two = matches!(self, Self::Lines(_)) && elements.iter().any(|e| e.value > 0xF);
        1 + u8::from(two)
    }
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct FieldDecl {
    pub name: Name,
    pub ty: FieldType,
    /// What a part too narrow for the field's name shows; None for the name's first three
    /// letters.
    pub short: Option<Name>,
    /// How a view writes a word's or a bit string's value; None for hex.
    pub notation: Option<Notation>,
    /// Of a field that takes a name, the one, by its index, that says something is wrong with its
    /// item, as a parity bit that doesn't fit its byte does: a view marks the item's text.
    pub wrong: Option<u16>,
}

/// How a view writes a word's or a bit string's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Notation {
    /// Hex digits, as many as the bits take: a word's after `0x`, a bit string's alone and the last
    /// bit's first.
    Hex,
    /// A word in decimal, as a length, a count or an index reads.
    Decimal,
    /// A binary digit for each bit: a word's after `0b`, a bit string's alone and the last first.
    Binary,
    /// A word in decimal with its thousands grouped by commas, as a count of many reads: 33,690.
    Grouped,
}

/// A piece of a label: text, one of the item's fields, by its index in its kind's fields, or a
/// field of the item of this analysis that one of its links points to, which the label shows once
/// that item has closed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum LabelPiece {
    Text(Name),
    Field(FieldId),
    Linked { link: LinkId, field: FieldId },
}

/// Finds an item of the same analysis by its id, once it has closed: what a label naming a linked
/// item's field reads. One that finds nothing leaves out every label naming one.
pub type Find<'a> = dyn Fn(&Id) -> Option<&'a Item> + 'a;

/// The closed item `item`'s link `link` points to, where `closed` finds it.
fn linked<'a>(item: &Item, link: LinkId, closed: &Find<'a>) -> Option<&'a Item> {
    let (_, to) = item.links.iter().find(|(l, _)| *l == link)?;
    match to {
        Ref::Own(id) => closed(id),
        Ref::Upstream(_) => None,
    }
}

/// A label over an item's typed values. It applies only to an item holding every field it names: a
/// kind's labels end with one that names fewer, or none, for items that hold less.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
pub struct Label(pub Vec<LabelPiece>);

impl Label {
    pub fn text(mut self, t: impl Into<Name>) -> Self {
        self.0.push(LabelPiece::Text(t.into()));
        self
    }

    /// Field `f` as its notation writes it, a word in hex with its `0x`.
    pub fn field(mut self, f: FieldId) -> Self {
        self.0.push(LabelPiece::Field(f));
        self
    }

    /// Field `field` of the item that link `link` points to.
    pub fn linked(mut self, link: LinkId, field: FieldId) -> Self {
        self.0.push(LabelPiece::Linked { link, field });
        self
    }

    /// Whether `item` holds every field it names; a label naming a linked item's field never
    /// applies here.
    pub fn applies(&self, item: &Item) -> bool {
        self.applies_with(item, &|_| None)
    }

    /// Whether `item` holds every field it names, and `closed` finds every item it links to that
    /// the label reads, holding the field it names.
    pub fn applies_with<'a>(&self, item: &Item, closed: &Find<'a>) -> bool {
        (self.0.iter()).all(|p| match p {
            LabelPiece::Field(f) => item.field(*f).is_some(),
            LabelPiece::Text(_) => true,
            &LabelPiece::Linked { link, field } => {
                linked(item, link, closed).is_some_and(|i| i.field(field).is_some())
            }
        })
    }
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct SeqDecl {
    pub name: Name,
    pub element: ElementType,
    /// What each element is, by its place: the eight bits of an SWD request are `start`, `APnDP`
    /// and so on. One past them has no name of its own.
    #[cfg_attr(feature = "external", serde(default))]
    pub names: Vec<Name>,
}

/// A kind a link may point to, by name: one of this analysis's, or of the analysis it is stacked
/// on.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum LinkTo {
    Own(Name),
    Upstream(Name),
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct LinkDecl {
    pub role: Name,
    pub to: Vec<LinkTo>,
}

/// What a measure reads, as an annotation's `measure` does (ANNOTATIONS.md, "Measures"): the
/// running clock's rate or period, or the time from the first edge to the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Measure {
    Rate,
    Period,
    Duration,
}

impl Measure {
    /// Its name as an annotation's `what` gives it.
    pub fn name(self) -> &'static str {
        match self {
            Measure::Rate => "rate",
            Measure::Period => "period",
            Measure::Duration => "duration",
        }
    }
}

/// The measure a kind's items take: `what`, over an item's span on the channel bound to wire port
/// `port`, by the definition's name for it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct MeasureDecl {
    pub what: Measure,
    pub port: Name,
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct KindDecl {
    pub name: Name,
    #[cfg_attr(feature = "external", serde(default))]
    pub parents: Vec<Name>,
    #[cfg_attr(feature = "external", serde(default))]
    pub fields: Vec<FieldDecl>,
    #[cfg_attr(feature = "external", serde(default))]
    pub sequences: Vec<SeqDecl>,
    #[cfg_attr(feature = "external", serde(default))]
    pub links: Vec<LinkDecl>,
    /// The measure its items take. The decoder computes no figure: whatever reads
    /// the recording takes it, as an inset takes an annotation's.
    pub measure: Option<MeasureDecl>,
    /// How many of its items may overlap, each drawn in a lane of its own, 1 to `MAX_LANES`.
    #[cfg_attr(feature = "external", serde(default = "one"))]
    pub lanes: usize,
    /// The row its items draw in, below `MAX_LANES`. A track stacks its rows in order of their
    /// numbers, each as many lanes high as its kinds' most, and only kinds of one row share
    /// lanes. A child kind goes in a row under its parents', since its items lie inside theirs.
    #[cfg_attr(feature = "external", serde(default))]
    pub row: usize,
    /// Its labels, fullest first: a view shows the first that applies to an item and fits it, else
    /// none.
    #[cfg_attr(feature = "external", serde(default))]
    pub labels: Vec<Label>,
    /// The field whose value reads as text, a byte as a word of 8 bits or bytes as bits: a view
    /// joins the kind's text into lines, each character from its item, apart from other kinds'.
    pub text: Option<FieldId>,
    /// Whether a row says that `text`, in lines, where its items are too narrow for their own words:
    /// for a kind that is read as text, as a UART's bytes are and an I2C's aren't.
    #[cfg_attr(feature = "external", serde(default))]
    pub text_in_row: bool,
    /// Whether it is a summary kind: its items are what the whole pass gives, few, and a view
    /// wants them before it decodes any window, so a decode record keeps every one (contract
    /// 1.1). Its parents are summary kinds too.
    #[cfg_attr(feature = "external", serde(default))]
    pub summary: bool,
    /// Whether it is an error kind: each of its items is one thing that went wrong on the lines,
    /// as a wrong parity is. A view counts and lists them, so nothing a healthy bus does is one,
    /// as an SWD WAIT isn't, nor an item for an error that another item already stands for.
    #[cfg_attr(feature = "external", serde(default))]
    pub error: bool,
    /// The kind whose item a view reads one of these by, instead of by its own fields and parts:
    /// its parent where that is of the kind, else the item of the kind at its anchor. An SWD FAULT
    /// reads as the transfer that met it.
    #[cfg_attr(feature = "external", serde(default))]
    pub read_as: Option<Name>,
}

/// What an analysis may emit.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Schema {
    pub kinds: Vec<KindDecl>,
    /// Who may drive its lines. A spanned field names one.
    #[cfg_attr(feature = "external", serde(default))]
    pub roles: Vec<Name>,
    /// Why a value may be unknown.
    #[cfg_attr(feature = "external", serde(default))]
    pub reasons: Vec<Name>,
    /// What an unknown value may need to be known.
    #[cfg_attr(feature = "external", serde(default))]
    pub needs: Vec<Name>,
    /// Why an item may close incomplete.
    #[cfg_attr(feature = "external", serde(default))]
    pub causes: Vec<Name>,
    /// The most items the analysis holds open at once, its declared bound on protocol state. The
    /// host refuses a batch that leaves more open.
    #[cfg_attr(feature = "external", serde(default = "one"))]
    pub open_at_most: usize,
    /// Its rows' names, row 0's first, which a view shows beside each row; a row past them has
    /// none.
    #[cfg_attr(feature = "external", serde(default))]
    pub rows: Vec<Name>,
    /// The row that stands for the analysis where a view has room for one: what somebody would call
    /// its content, as a UART's bytes are rather than its rate.
    #[cfg_attr(feature = "external", serde(default))]
    pub lead: usize,
    /// The rows a view of a wire analysis draws its items' parts and bits in, under its own rows.
    /// None is one row, [`BITS_ROW`], for every item's.
    #[cfg_attr(feature = "external", serde(default))]
    pub bits: Vec<BitsRow>,
}

/// The name of the row that draws the parts and bits of every item, where a schema declares none.
pub const BITS_ROW: &str = "bits";

/// A row that draws the parts and bits of the items in some of its schema's rows. A decoder of
/// lines that carry data at once declares one for each, since one row would draw them over each
/// other.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct BitsRow {
    pub name: Name,
    /// The rows whose items' parts it draws. No other bits row draws them too.
    pub of: Vec<usize>,
}

fn names<N: Into<Name>>(list: impl IntoIterator<Item = N>) -> Vec<Name> {
    list.into_iter().map(Into::into).collect()
}

impl Definition {
    /// A decoder that reads the wire, with no ports yet.
    pub fn new(name: impl Into<Name>, version: u32, schema: Schema) -> Self {
        Self {
            name: name.into(),
            version,
            output: 0,
            state: 0,
            contract: CONTRACT,
            inputs: vec![InputDecl::Wire],
            ports: vec![],
            lines: vec![],
            settings: vec![],
            judges_pulses: false,
            schema,
            build: None,
        }
    }

    /// Its name as a decode record gives it: with its build, where it has one.
    pub fn recorded(&self) -> String {
        match &self.build {
            Some(build) => format!("{}@{build}", self.name),
            None => self.name.to_string(),
        }
    }

    /// Its output and state versions.
    pub fn with_versions(mut self, output: u32, state: u32) -> Self {
        (self.output, self.state) = (output, state);
        self
    }

    /// Its ports, each one a binding must give a channel.
    pub fn with_ports<P: Into<PortDecl>>(mut self, ports: impl IntoIterator<Item = P>) -> Self {
        self.ports = ports.into_iter().map(Into::into).collect();
        self
    }

    /// Adds ports after those it has, each one a binding may leave out.
    pub fn with_optional_ports<P: Into<PortDecl>>(
        mut self,
        ports: impl IntoIterator<Item = P>,
    ) -> Self {
        let optional = ports.into_iter().map(|p| PortDecl {
            optional: true,
            ..p.into()
        });
        self.ports.extend(optional);
        self
    }

    /// Adds a run of ports after those it has. Those that some count does without become optional
    /// ones here, and the run's counts say when they're needed.
    pub fn with_lines(mut self, mut lines: LinesDecl) -> Self {
        lines.first = self.ports.len();
        let always = match lines.counts.first() {
            Some(&n) => usize::from(n),
            None => 0,
        };
        self.ports
            .extend(lines.ports.iter().enumerate().map(|(k, p)| PortDecl {
                optional: p.optional || k >= always,
                ..p.clone()
            }));
        self.lines.push(lines);
        self
    }

    /// The first of its runs of lines whose channels are no count it takes, `has` saying whether a
    /// port has one.
    pub fn wrong_lines(&self, has: impl Fn(&PortDecl) -> bool) -> Option<WrongLines> {
        let has = |k: usize| self.ports.get(k).is_some_and(&has);
        (self.lines.iter()).find_map(|l| l.count(|k| has(l.first + k)).err())
    }

    /// Reads every pulse on its lines, and judges itself which are too short to be edges.
    pub fn judging_pulses(mut self) -> Self {
        self.judges_pulses = true;
        self
    }

    pub fn with_settings(mut self, settings: Vec<SettingDecl>) -> Self {
        self.settings = settings;
        self
    }

    /// Its inputs, in place of the wire alone.
    pub fn with_inputs<I: Into<InputDecl>>(mut self, inputs: impl IntoIterator<Item = I>) -> Self {
        self.inputs = inputs.into_iter().map(Into::into).collect();
        self
    }

    /// The input an analysis of definition `upstream` binds to: the first that names it, else the
    /// first that takes any.
    pub fn upstream_input(&self, upstream: &str) -> Option<(InputId, &UpstreamDecl)> {
        let ups = || {
            (self.inputs.iter().enumerate()).filter_map(|(k, i)| match i {
                InputDecl::Upstream(u) => Some((InputId(u16::try_from(k).ok()?), u)),
                InputDecl::Wire => None,
            })
        };
        (ups().find(|(_, u)| u.from.iter().any(|f| f == upstream)))
            .or_else(|| ups().find(|(_, u)| u.from.is_empty()))
    }

    /// Its wire input, if it takes the wire.
    pub fn wire_input(&self) -> Option<InputId> {
        let k = self.inputs.iter().position(|i| *i == InputDecl::Wire)?;
        Some(InputId(u16::try_from(k).ok()?))
    }

    /// Whether it reads the wire, leaves short pulses to the host, and is without its setting for them.
    pub(crate) fn wants_pulse_at_least(&self) -> bool {
        let has = self.settings.iter().any(|s| s.name == PULSE_AT_LEAST);
        self.wire_input().is_some() && !self.judges_pulses && !has
    }

    /// Adds the host's setting for its wire input, after its own, which keep their places.
    pub(crate) fn take_pulse_at_least(&mut self) {
        let ignores = SettingDecl::time(PULSE_AT_LEAST, Time::ZERO)
            .label("Ignore pulses under")
            .about(
                "The decoder doesn't see a pulse shorter than this on any of its lines, such as a \
                 glitch. Keep it shorter than half a clock period or a bit; 0 ns ignores none",
            )
            .at_least();
        let input = self.wire_input();
        self.settings.push(ignores.for_inputs(input));
    }

    /// Checks its inputs, ports and settings: their names, none twice, no upstream two inputs
    /// take, and each default among the values its setting takes.
    pub(crate) fn check(&self) -> Result<(), SchemaError> {
        at_most(self.inputs.len(), MAX_LIST, "inputs")?;
        if self.inputs.is_empty() {
            return Err(SchemaError::NoInputs);
        }
        // Alternatives may share a port name, so that one binding reads whichever upstream it is
        // given; but a definition two inputs take would leave the second unreachable.
        let (mut wires, mut any) = (0, 0);
        let mut taken = HashSet::new();
        for i in &self.inputs {
            let InputDecl::Upstream(u) = i else {
                wires += 1;
                continue;
            };
            named(&u.port)?;
            phrase(u.about.as_ref())?;
            at_most(u.from.len(), MAX_LIST, "definitions an input takes")?;
            at_most(u.kinds.len(), MAX_LIST, "kinds an input reads")?;
            at_most(u.sequences.len(), MAX_LIST, "sequences an input reads")?;
            for n in u.from.iter().chain(&u.kinds).chain(&u.sequences) {
                named(n)?;
            }
            if let (Mode::Whole, Some(s)) = (u.mode, u.sequences.first()) {
                return Err(SchemaError::SequenceOfWhole {
                    input: u.port.clone(),
                    sequence: s.clone(),
                });
            }
            at_most(u.fields.len(), MAX_LIST, "kinds an input names fields of")?;
            let mut named_kinds = HashSet::new();
            for (kind, fields) in &u.fields {
                named(kind)?;
                at_most(
                    fields.len(),
                    crate::MAX_FIELDS,
                    "fields an input reads of a kind",
                )?;
                fields.iter().try_for_each(named)?;
                if !u.kinds.contains(kind) || !named_kinds.insert(kind) {
                    return Err(SchemaError::FieldsKind {
                        input: u.port.clone(),
                        kind: kind.clone(),
                    });
                }
            }
            any += usize::from(u.from.is_empty());
            if let Some(f) = u.from.iter().find(|f| !taken.insert(*f)) {
                return Err(SchemaError::TakenTwice(f.clone()));
            }
        }
        if wires > 1 {
            return Err(SchemaError::WireTwice);
        }
        if any > 1 {
            return Err(SchemaError::AnyTwice);
        }
        let mut seen = HashSet::new();
        for p in &self.ports {
            named(&p.name)?;
            phrase(p.about.as_ref())?;
            if let Some(also) = &p.also {
                named(also)?;
            }
            for name in std::iter::once(&p.name).chain(&p.also) {
                if !seen.insert(name) {
                    return Err(SchemaError::DuplicatePort(name.clone()));
                }
            }
        }
        at_most(self.lines.len(), MAX_LIST, "runs of lines")?;
        for l in &self.lines {
            named(&l.name)?;
            let most = l.counts.last().map_or(0, |&n| usize::from(n));
            let rising = l.counts.windows(2).all(|w| w[0] < w[1]);
            // `with_ports` after `with_lines` would take them away.
            let own =
                |(at, p): (usize, &PortDecl)| self.ports.get(at).is_some_and(|q| q.name == p.name);
            let all = l.places().zip(&l.ports).all(own);
            if !rising || most == 0 || most != l.ports.len() || !all {
                return Err(SchemaError::Lines(l.name.clone()));
            }
        }
        at_most(self.settings.len(), MAX_LIST, "settings")?;
        let mut seen = HashSet::new();
        for s in &self.settings {
            named(&s.name)?;
            phrase(s.about.as_ref())?;
            phrase(s.label.as_ref())?;
            if let Some(e) = &s.entries {
                named(e)?;
            }
            if let Some(fields) = &s.output_only {
                at_most(fields.len(), crate::MAX_FIELDS, "fields a setting changes")?;
                for f in fields {
                    named(f)?;
                    if !(self.schema.kinds.iter()).any(|k| k.fields.iter().any(|d| d.name == *f)) {
                        return Err(SchemaError::OutputField {
                            setting: s.name.clone(),
                            field: f.clone(),
                        });
                    }
                }
            }
            if !seen.insert(&s.name) {
                return Err(SchemaError::DuplicateSetting(s.name.clone()));
            }
            at_most(s.inputs.len(), MAX_LIST, "inputs a setting applies to")?;
            if s.inputs
                .iter()
                .any(|i| usize::from(i.0) >= self.inputs.len())
            {
                return Err(SchemaError::SettingInput(s.name.clone()));
            }
            let fits = match &s.ty {
                SettingType::Flag { .. } => true,
                SettingType::Int { min, max, default } => (min..=max).contains(&default),
                SettingType::Choice { names, default } => {
                    at_most(names.len(), MAX_LIST, "choices")?;
                    let mut choices = HashSet::new();
                    for n in names {
                        named(n)?;
                        if !choices.insert(n) {
                            return Err(SchemaError::DuplicateChoice {
                                setting: s.name.clone(),
                                name: n.clone(),
                            });
                        }
                    }
                    *default < names.len()
                }
                SettingType::List {
                    min,
                    max,
                    at_most: most,
                    default,
                } => {
                    at_most(*most, MAX_LIST, "list entries")?;
                    default.len() <= *most && default.iter().all(|d| (min..=max).contains(&d))
                }
                SettingType::Time { .. } => true,
                &SettingType::Decimal {
                    places,
                    min,
                    max,
                    default,
                } => places <= Decimal::PLACES_AT_MOST && (min..=max).contains(&default),
            };
            if !fits {
                return Err(SchemaError::SettingDefault(s.name.clone()));
            }
        }
        for k in &self.schema.kinds {
            let Some(m) = &k.measure else {
                continue;
            };
            // A decoder that reads only another analysis's output measures a port of its chain's
            // wire analysis, which binding it checks.
            let read = self.wire_input().is_none() || self.ports.iter().any(|p| p.name == m.port);
            if !read {
                return Err(SchemaError::MeasurePort {
                    kind: k.name.clone(),
                    port: m.port.clone(),
                });
            }
        }
        Ok(())
    }
}

impl SettingDecl {
    /// Applies only to these inputs.
    pub fn for_inputs(mut self, inputs: impl IntoIterator<Item = InputId>) -> Self {
        self.inputs = inputs.into_iter().collect();
        self
    }

    pub fn about(mut self, about: impl Into<Name>) -> Self {
        self.about = Some(about.into());
        self
    }

    pub fn label(mut self, label: impl Into<Name>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn notation(mut self, notation: Notation) -> Self {
        self.notation = Some(notation);
        self
    }

    /// Names each entry of a list: "AP" for "AP 0", "AP 1".
    pub fn entries(mut self, entries: impl Into<Name>) -> Self {
        self.entries = Some(entries.into());
        self
    }

    /// Changes only the decoder's output: who drives, and `fields`, named as its
    /// schema's kinds name them. A promise the host relies on: whatever its value, the decoder
    /// saves the same state, and opens and closes the same items at the same ticks. So a chain's
    /// checkpoints taken with another value restore with this one.
    pub fn output_only<N: Into<Name>>(mut self, fields: impl IntoIterator<Item = N>) -> Self {
        self.output_only = Some(names(fields));
        self
    }

    /// Binds a time to the fewest ticks that last at least as long, for a decoder that asks whether
    /// something lasted the setting: anything of fewer ticks is shorter.
    pub fn at_least(mut self) -> Self {
        self.at_least = true;
        self
    }

    /// `t` in the ticks `tick` long that a binding gives it as this setting; None past a tick count.
    pub fn ticks(&self, t: Time, tick: TickLength) -> Option<i64> {
        match self.at_least {
            true => t.ticks_at_least(tick),
            false => t.ticks(tick),
        }
    }

    /// `ticks` ticks `tick` long, as a time that this setting binds to as many (`ticks`).
    pub fn time_of(&self, ticks: i64, tick: TickLength) -> Option<Time> {
        match self.at_least {
            true => Time::from_ticks_at_most(ticks, tick),
            false => Time::from_ticks(ticks, tick),
        }
    }

    pub fn applies_to(&self, input: InputId) -> bool {
        self.inputs.is_empty() || self.inputs.contains(&input)
    }

    fn new(name: impl Into<Name>, ty: SettingType) -> Self {
        Self {
            name: name.into(),
            ty,
            inputs: vec![],
            about: None,
            label: None,
            notation: None,
            entries: None,
            output_only: None,
            at_least: false,
        }
    }

    pub fn flag(name: impl Into<Name>, default: bool) -> Self {
        Self::new(name, SettingType::Flag { default })
    }

    pub fn int(name: impl Into<Name>, range: std::ops::RangeInclusive<i64>, default: i64) -> Self {
        let (min, max) = (*range.start(), *range.end());
        Self::new(name, SettingType::Int { min, max, default })
    }

    /// Whole numbers in `range`, at most `at_most` of them; `default` when a binding leaves it out.
    pub fn list(
        name: impl Into<Name>,
        range: std::ops::RangeInclusive<i64>,
        at_most: usize,
        default: Vec<i64>,
    ) -> Self {
        let (min, max) = (*range.start(), *range.end());
        Self::new(
            name,
            SettingType::List {
                min,
                max,
                at_most,
                default,
            },
        )
    }

    /// A length of time, `default` where a binding leaves it out. It binds to the nearest whole number
    /// of ticks, or with `at_least`, to the fewest that last as long.
    pub fn time(name: impl Into<Name>, default: Time) -> Self {
        Self::new(name, SettingType::Time { default })
    }

    /// A number with at most `places` decimal places, in `range` and `default` where a binding
    /// leaves it out, both in 10^-`places` units: `decimal("share", 2, 0..=10_000, 200)` takes 0 to
    /// 100 in hundredths, 2 by default.
    pub fn decimal(
        name: impl Into<Name>,
        places: u8,
        range: std::ops::RangeInclusive<i64>,
        default: i64,
    ) -> Self {
        let (min, max) = (*range.start(), *range.end());
        Self::new(
            name,
            SettingType::Decimal {
                places,
                min,
                max,
                default,
            },
        )
    }

    pub fn choice<N: Into<Name>>(
        name: impl Into<Name>,
        choices: impl IntoIterator<Item = N>,
        default: usize,
    ) -> Self {
        let names = names(choices);
        Self::new(name, SettingType::Choice { names, default })
    }
}

impl Schema {
    /// A schema of these kinds, with no roles, reasons, needs or causes, holding one item open.
    pub fn new(kinds: Vec<KindDecl>) -> Self {
        Self {
            kinds,
            roles: vec![],
            reasons: vec![],
            needs: vec![],
            causes: vec![],
            open_at_most: 1,
            rows: vec![],
            lead: 0,
            bits: vec![],
        }
    }

    pub fn with_roles<N: Into<Name>>(mut self, roles: impl IntoIterator<Item = N>) -> Self {
        self.roles = names(roles);
        self
    }

    pub fn with_reasons<N: Into<Name>>(mut self, reasons: impl IntoIterator<Item = N>) -> Self {
        self.reasons = names(reasons);
        self
    }

    pub fn with_needs<N: Into<Name>>(mut self, needs: impl IntoIterator<Item = N>) -> Self {
        self.needs = names(needs);
        self
    }

    pub fn with_causes<N: Into<Name>>(mut self, causes: impl IntoIterator<Item = N>) -> Self {
        self.causes = names(causes);
        self
    }

    pub fn with_open_at_most(mut self, n: usize) -> Self {
        self.open_at_most = n;
        self
    }

    pub fn with_rows<N: Into<Name>>(mut self, rows: impl IntoIterator<Item = N>) -> Self {
        self.rows = names(rows);
        self
    }

    pub fn with_lead(mut self, row: usize) -> Self {
        self.lead = row;
        self
    }

    /// Adds a row named `name` that draws the parts and bits of the items in rows `of`. A row that
    /// no bits row names draws none.
    pub fn with_bits_row(
        mut self,
        name: impl Into<Name>,
        of: impl IntoIterator<Item = usize>,
    ) -> Self {
        self.bits.push(BitsRow {
            name: name.into(),
            of: of.into_iter().collect(),
        });
        self
    }
}

impl KindDecl {
    /// A kind with no parents, fields, sequences or links.
    pub fn new(name: impl Into<Name>) -> Self {
        Self {
            name: name.into(),
            parents: vec![],
            fields: vec![],
            sequences: vec![],
            links: vec![],
            lanes: 1,
            row: 0,
            labels: vec![],
            text: None,
            text_in_row: false,
            measure: None,
            summary: false,
            error: false,
            read_as: None,
        }
    }

    /// An error kind, else as `new` gives it.
    pub fn error(name: impl Into<Name>) -> Self {
        Self {
            error: true,
            ..Self::new(name)
        }
    }

    pub fn with_read_as(mut self, kind: impl Into<Name>) -> Self {
        self.read_as = Some(kind.into());
        self
    }

    /// A summary kind.
    pub fn as_summary(mut self) -> Self {
        self.summary = true;
        self
    }

    /// Its items take `what` over their span on the channel bound to wire port `port`.
    pub fn with_measure(mut self, what: Measure, port: impl Into<Name>) -> Self {
        self.measure = Some(MeasureDecl {
            what,
            port: port.into(),
        });
        self
    }

    pub fn with_lanes(mut self, lanes: usize) -> Self {
        self.lanes = lanes;
        self
    }

    pub fn with_row(mut self, row: usize) -> Self {
        self.row = row;
        self
    }

    pub fn with_parents<N: Into<Name>>(mut self, parents: impl IntoIterator<Item = N>) -> Self {
        self.parents = names(parents);
        self
    }

    pub fn with_fields(mut self, fields: Vec<FieldDecl>) -> Self {
        self.fields = fields;
        self
    }

    pub fn with_sequences(mut self, sequences: Vec<SeqDecl>) -> Self {
        self.sequences = sequences;
        self
    }

    pub fn with_links(mut self, links: Vec<LinkDecl>) -> Self {
        self.links = links;
        self
    }

    pub fn with_labels(mut self, labels: Vec<Label>) -> Self {
        self.labels = labels;
        self
    }

    pub fn with_text(mut self, field: FieldId) -> Self {
        self.text = Some(field);
        self
    }

    /// Has a row of its items say their text where they are narrow (`Self::text_in_row`).
    pub fn with_text_in_row(mut self) -> Self {
        self.text_in_row = true;
        self
    }
}

impl FieldDecl {
    pub fn new(name: impl Into<Name>, ty: FieldType) -> Self {
        Self {
            name: name.into(),
            ty,
            short: None,
            notation: None,
            wrong: None,
        }
    }

    pub fn with_short(mut self, short: impl Into<Name>) -> Self {
        self.short = Some(short.into());
        self
    }

    pub fn in_notation(mut self, notation: Notation) -> Self {
        self.notation = Some(notation);
        self
    }

    pub fn with_wrong(mut self, name: u16) -> Self {
        self.wrong = Some(name);
        self
    }
}

impl SeqDecl {
    pub fn new(name: impl Into<Name>, element: ElementType) -> Self {
        Self {
            name: name.into(),
            element,
            names: vec![],
        }
    }

    /// Its elements' names, the first's first.
    pub fn with_names<N: Into<Name>>(mut self, list: impl IntoIterator<Item = N>) -> Self {
        self.names = names(list);
        self
    }
}

impl LinkDecl {
    pub fn new(role: impl Into<Name>, to: Vec<LinkTo>) -> Self {
        Self {
            role: role.into(),
            to,
        }
    }
}

pub const fn name(s: &'static str) -> Name {
    Cow::Borrowed(s)
}
pub const fn field(name: &'static str, ty: FieldType) -> FieldDecl {
    FieldDecl {
        name: Cow::Borrowed(name),
        ty,
        short: None,
        notation: None,
        wrong: None,
    }
}
pub const fn seq(name: &'static str, element: ElementType) -> SeqDecl {
    SeqDecl {
        name: Cow::Borrowed(name),
        element,
        names: Vec::new(),
    }
}

/// Bounds on a schema, so one handed over as data cannot make the host's checks unbounded.
pub const MAX_KINDS: usize = 256;
pub const MAX_SEQUENCES: usize = 16;
/// The most lanes a kind may declare, and the most a schema's rows may take together.
pub const MAX_LANES: usize = 8;
pub const MAX_LINK_ROLES: usize = 16;
pub const MAX_LINK_TARGETS: usize = 16;
pub const MAX_ROLES: usize = 64;
pub const MAX_LIST: usize = 256;
/// The most labels a kind declares, and the most pieces in one.
pub const MAX_LABELS: usize = 8;
pub const MAX_LABEL_PIECES: usize = 32;
pub const MAX_FIELD_NAMES: usize = 4096;
pub const MAX_NAME: usize = 64;
/// The longest reason, need or cause: display text a reader is shown, not an identifier.
pub const MAX_PHRASE: usize = crate::MAX_TEXT;

/// A schema that cannot be loaded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SchemaError {
    #[error("kind {kind}: {name} is declared twice")]
    Duplicate { kind: Name, name: Name },
    #[error("kind {kind}: no kind {parent} to be its parent")]
    UnknownParent { kind: Name, parent: Name },
    #[error("kind {kind}: no kind {other} for it to be read as")]
    ReadAs { kind: Name, other: Name },
    #[error("kind {kind} is a summary kind, and its parent {parent} isn't")]
    SummaryParent { kind: Name, parent: Name },
    #[error("kind {kind}: {name} declares no names")]
    EmptyNames { kind: Name, name: Name },
    #[error("kind {kind}: {name} is past the host's bounds")]
    OverBound { kind: Name, name: Name },
    #[error("too many {what}")]
    TooMany { what: &'static str },
    #[error("a name is empty or longer than {MAX_NAME} bytes")]
    BadName,
    #[error("a reason, need, cause or sentence is empty or longer than {MAX_PHRASE} bytes")]
    BadPhrase,
    #[error("kind {kind}: link {role} points to no kind {to}")]
    UnknownLinkTarget { kind: Name, role: Name, to: Name },
    #[error("the open-item bound {0} is not between 1 and the host's")]
    OpenBound(usize),
    #[error("kind {kind}: {lanes} lanes, not between 1 and {MAX_LANES}")]
    Lanes { kind: Name, lanes: usize },
    #[error("kind {kind}: row {row}, not below {MAX_LANES}")]
    Row { kind: Name, row: usize },
    #[error("bits row {name}: row {row} is not below {MAX_LANES}, or a bits row draws it already")]
    BitsRow { name: Name, row: usize },
    #[error("no kind draws in row {0}, which is to stand for it")]
    Lead(usize),
    #[error("its rows take {0} lanes together, more than {MAX_LANES}")]
    RowLanes(usize),
    #[error("role {0} is declared twice")]
    DuplicateRole(Name),
    #[error(
        "kind {kind}'s sequence {sequence} has {lines} lines an element, and an element holds 1 to \
         {}: on a wider bus, give each clock's word an item of its own",
        ElementType::LINES_AT_MOST
    )]
    ElementLines {
        kind: Name,
        sequence: Name,
        lines: u8,
    },
    #[error("port {0} is declared twice")]
    DuplicatePort(Name),
    #[error("lines {0}: its counts don't rise to as many as its ports, or its ports were replaced")]
    Lines(Name),
    #[error("it declares no inputs")]
    NoInputs,
    #[error("two inputs take {0}")]
    TakenTwice(Name),
    #[error("two inputs take any analysis")]
    AnyTwice,
    #[error("the wire input is declared twice")]
    WireTwice,
    #[error("kind {kind}: field {field}'s notation does not write its type")]
    Notation { kind: Name, field: Name },
    #[error("kind {kind}: what field {field} calls wrong is no name it takes")]
    Wrong { kind: Name, field: Name },
    #[error("setting {0} is declared twice")]
    DuplicateSetting(Name),
    #[error("setting {0} applies to an input the definition does not declare")]
    SettingInput(Name),
    #[error("setting {setting}: {name} is declared twice")]
    DuplicateChoice { setting: Name, name: Name },
    #[error("setting {0}'s default is not a value it takes")]
    SettingDefault(Name),
    #[error("kind {0}: a label shows a field it does not declare")]
    LabelField(Name),
    #[error("kind {0}: its text is not a field of 8-bit words or of bits it declares")]
    TextField(Name),
    #[error("kind {kind} measures {port}, which is not a wire port the decoder reads")]
    MeasurePort { kind: Name, port: Name },
    /// The host doesn't hold an open item's elements.
    #[error("input {input} reads whole items, which come without the elements of {sequence}")]
    SequenceOfWhole { input: Name, sequence: Name },
    #[error("input {input} names the fields of {kind}, which it doesn't read or names twice")]
    FieldsKind { input: Name, kind: Name },
    #[error("setting {setting} changes field {field}, which none of its kinds has")]
    OutputField { setting: Name, field: Name },
}

/// What of an item its analysis's schema does not allow.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Mismatch {
    #[error("no kind {0:?}")]
    Kind(KindId),
    #[error("{kind:?} cannot have a {parent:?} for parent")]
    Parent { kind: KindId, parent: KindId },
    #[error("{kind:?} has no field {field}")]
    Field { kind: KindId, field: u16 },
    #[error("{kind:?}'s field {field} does not take that value")]
    Type { kind: KindId, field: u16 },
    #[error("{kind:?} has no sequence {seq}")]
    Sequence { kind: KindId, seq: u16 },
    #[error("{kind:?}'s sequence {seq} has no element {value}")]
    Element { kind: KindId, seq: u16, value: u8 },
    #[error("no role {0}")]
    Role(u16),
    #[error("no reason {0}")]
    Reason(u16),
    #[error("no need {0}")]
    Need(u16),
    #[error("no cause {0}")]
    Cause(u16),
    #[error("{kind:?} has no link {link}")]
    Link { kind: KindId, link: u16 },
    #[error("{kind:?}'s link {link} cannot point to {to:?}")]
    LinkTarget { kind: KindId, link: u16, to: Ref },
    /// A phase, and any value with a driver, needs a span.
    #[error("{kind:?}'s field {field} needs a span")]
    Unspanned { kind: KindId, field: u16 },
}

impl Mismatch {
    /// The same for a person, by the names `schema` declares, which refused it.
    pub fn says(&self, schema: &Schema) -> String {
        let decl = |k: KindId| schema.kind(k);
        let kind = |k| decl(k).map_or("?", |d| d.name.as_ref());
        let field = |k, n: u16| {
            let f = decl(k).and_then(|d| d.fields.get(usize::from(n)));
            f.map_or("?", |f| f.name.as_ref())
        };
        match *self {
            Self::Kind(k) => format!("its decoder declares no kind {}", k.0),
            Self::Parent { kind: k, parent } => {
                format!("a {} can't be part of a {}", kind(k), kind(parent))
            }
            Self::Field { kind: k, field } => format!("a {} has no field {field}", kind(k)),
            Self::Type { kind, field: n } => {
                format!("its {} doesn't take that value", field(kind, n))
            }
            Self::Sequence { kind: k, seq } => format!("a {} has no sequence {seq}", kind(k)),
            Self::Element { kind, seq, value } => {
                let s = decl(kind).and_then(|d| d.sequences.get(usize::from(seq)));
                let s = s.map_or("?", |s| s.name.as_ref());
                format!("its {s} has no element {value}")
            }
            Self::Role(n) => format!("its decoder declares no role {n}"),
            Self::Reason(n) => format!("its decoder declares no reason {n}"),
            Self::Need(n) => format!("its decoder declares no need {n}"),
            Self::Cause(n) => format!("its decoder declares no cause {n}"),
            Self::Link { kind: k, link } => format!("a {} has no link {link}", kind(k)),
            Self::LinkTarget { kind, link, .. } => {
                let l = decl(kind).and_then(|d| d.links.get(usize::from(link)));
                let l = l.map_or("?", |l| l.role.as_ref());
                format!("its {l} can't point to an item of that kind")
            }
            Self::Unspanned { kind, field: n } => format!("its {} needs a span", field(kind, n)),
        }
    }
}

fn phrase(n: Option<&Name>) -> Result<(), SchemaError> {
    match n {
        Some(n) if n.is_empty() || n.len() > MAX_PHRASE => Err(SchemaError::BadPhrase),
        _ => Ok(()),
    }
}

fn named(n: &Name) -> Result<(), SchemaError> {
    if n.is_empty() || n.len() > MAX_NAME {
        return Err(SchemaError::BadName);
    }
    Ok(())
}

/// Checks the names a value or element of kind `kind`'s `name` indexes: some, at most `most`,
/// each a name, none twice, since a recipe or citation matches them by name.
fn name_list(list: &[Name], most: usize, kind: &Name, name: &Name) -> Result<(), SchemaError> {
    let err = |e: fn(Name, Name) -> SchemaError| e(kind.clone(), name.clone());
    if list.is_empty() {
        return Err(err(|kind, name| SchemaError::EmptyNames { kind, name }));
    }
    if list.len() > most {
        return Err(err(|kind, name| SchemaError::OverBound { kind, name }));
    }
    let mut seen = HashSet::new();
    for n in list {
        named(n)?;
        if !seen.insert(n) {
            return Err(SchemaError::Duplicate {
                kind: kind.clone(),
                name: n.clone(),
            });
        }
    }
    Ok(())
}

fn at_most(len: usize, most: usize, what: &'static str) -> Result<(), SchemaError> {
    if len > most {
        return Err(SchemaError::TooMany { what });
    }
    Ok(())
}

/// A schema's names resolved to indices, for checking items without comparing strings.
#[derive(Clone, Debug, Default)]
pub(crate) struct Resolved {
    /// Each kind's allowed parents.
    parents: Vec<Vec<KindId>>,
    /// Each kind's link roles, each with the kinds it may point to.
    links: Vec<Vec<Targets>>,
}

/// The kinds a link role may point to: (upstream, kind).
type Targets = Vec<(bool, KindId)>;

impl Resolved {
    /// Whether an item of `kind` may be a part of one of kind `parent`.
    pub(crate) fn parent(&self, kind: KindId, parent: KindId) -> bool {
        (self.parents.get(usize::from(kind.0))).is_some_and(|p| p.contains(&parent))
    }

    /// The kinds that link `link` of `kind` may point to.
    pub(crate) fn link(&self, kind: KindId, link: LinkId) -> Option<&[(bool, KindId)]> {
        let links = self.links.get(usize::from(kind.0))?;
        links.get(usize::from(link.0)).map(|to| &to[..])
    }
}

impl Schema {
    pub fn kind(&self, k: KindId) -> Option<&KindDecl> {
        self.kinds.get(usize::from(k.0))
    }

    /// Where its kinds' items draw: the lanes its rows take together, and the range of them each
    /// kind's row takes, by kind. A row is as many lanes as the most any of its kinds declares.
    pub fn layout(&self) -> (usize, Vec<std::ops::Range<usize>>) {
        let lanes = |k: &KindDecl| k.lanes.clamp(1, MAX_LANES);
        let mut rows: Vec<(usize, usize)> = vec![];
        for k in &self.kinds {
            match rows.iter_mut().find(|(r, _)| *r == k.row) {
                Some((_, n)) => *n = (*n).max(lanes(k)),
                None => rows.push((k.row, lanes(k))),
            }
        }
        rows.sort_unstable();
        let mut at = 0;
        let mut starts = Vec::with_capacity(rows.len());
        for (row, n) in rows {
            starts.push((row, at..at + n));
            at += n;
        }
        let of = |k: &KindDecl| {
            (starts.iter())
                .find(|(r, _)| *r == k.row)
                .map_or(0..1, |(_, l)| l.clone())
        };
        (at.max(1), self.kinds.iter().map(of).collect())
    }

    /// The names of the rows that draw its items' parts and bits, in order.
    pub fn bits_rows(&self) -> impl ExactSizeIterator<Item = &str> {
        let one = usize::from(self.bits.is_empty());
        (0..self.bits.len() + one).map(|k| self.bits.get(k).map_or(BITS_ROW, |b| b.name.as_ref()))
    }

    /// Which of them draws those of the items in row `row`. None where none does.
    pub fn bits_row(&self, row: usize) -> Option<usize> {
        match self.bits.is_empty() {
            true => Some(0),
            false => self.bits.iter().position(|b| b.of.contains(&row)),
        }
    }

    pub fn kind_id(&self, name: &str) -> Option<KindId> {
        let k = self.kinds.iter().position(|k| k.name == name)?;
        Some(KindId(u16::try_from(k).ok()?))
    }

    /// A field's value as a label shows it: a word in hex as wide as its bits unless its field
    /// declares another notation, a name by its declared name, a bool as 1 or 0, an unknown one
    /// as a question mark.
    pub fn value_text(&self, kind: KindId, field: FieldId, value: &Value) -> String {
        let mut out = String::new();
        self.write_value(&mut out, kind, field, value);
        out
    }

    /// `value_text`, written onto the end of `out`.
    fn write_value(&self, out: &mut String, kind: KindId, field: FieldId, value: &Value) {
        use fmt::Write;
        let decl = (self.kind(kind)).and_then(|k| k.fields.get(usize::from(field.0)));
        let notation = decl.and_then(|d| d.notation).unwrap_or(Notation::Hex);
        // Writing to a String never fails.
        let _ = match value {
            Value::Word { value, bits } => match notation {
                Notation::Decimal => write!(out, "{value}"),
                Notation::Grouped => {
                    out.push_str(&grouped(*value));
                    Ok(())
                }
                Notation::Binary => {
                    write!(out, "0b{value:0width$b}", width = usize::from(*bits).max(1))
                }
                Notation::Hex => {
                    let digits = usize::from(bits.div_ceil(4)).max(1);
                    write!(out, "0x{value:0digits$X}")
                }
            },
            Value::Name(n) => {
                let named = match decl.map(|d| &d.ty) {
                    Some(FieldType::Name(list)) => list.get(usize::from(*n)).map(|s| s.as_ref()),
                    _ => None,
                };
                out.push_str(named.unwrap_or("?"));
                Ok(())
            }
            Value::Bool(b) => write!(out, "{}", u8::from(*b)),
            Value::Text(t) => {
                out.push_str(t);
                Ok(())
            }
            Value::Bits { bytes, bits } if notation == Notation::Binary => {
                out.extend(
                    (0..*bits as usize)
                        .rev()
                        .map(|k| bytes.get(k / 8).is_some_and(|b| b >> (k % 8) & 1 == 1))
                        .map(|bit| if bit { '1' } else { '0' }),
                );
                Ok(())
            }
            Value::Bits { bytes, .. } => {
                bytes.iter().rev().try_for_each(|b| write!(out, "{b:02X}"))
            }
            Value::Phase => Ok(()),
            Value::Unknown { .. } => {
                out.push('?');
                Ok(())
            }
        };
    }

    /// `kind`'s labels, in the order it lists them; none for no such kind.
    pub fn labels(&self, kind: KindId) -> &[Label] {
        self.kind(kind).map_or(&[], |k| &k.labels)
    }

    /// `label` written for `item`: its text, and each field it names as `value_text` writes it,
    /// a field the item lacks left out; trimmed.
    pub fn label_text(&self, label: &Label, item: &Item) -> String {
        self.label_text_with(label, item, &|_| None)
    }

    /// `label_text`, with each linked item's field `closed` finds.
    pub fn label_text_with<'a>(&self, label: &Label, item: &Item, closed: &Find<'a>) -> String {
        let mut out = String::new();
        let write = |out: &mut String, of: &Item, f: FieldId| {
            if let Some(x) = of.field(f) {
                self.write_value(out, of.id.kind, f, &x.value);
            }
        };
        for p in &label.0 {
            match p {
                LabelPiece::Text(s) => out.push_str(s),
                LabelPiece::Field(f) => write(&mut out, item, *f),
                &LabelPiece::Linked { link, field } => {
                    if let Some(of) = linked(item, link, closed) {
                        write(&mut out, of, field);
                    }
                }
            }
        }
        match out.trim() {
            t if t.len() == out.len() => out,
            t => t.to_string(),
        }
    }

    /// What a view heads `item` with: the first of its kind's labels, in the order it lists
    /// them, that applies to the item, shows no value it could not know and is not empty,
    /// written for it; else its kind's name. A kind lists its labels fullest first.
    pub fn heading(&self, item: &Item) -> String {
        self.heading_from(self.labels(item.id.kind), item)
    }

    /// `heading`, from `labels` in place of the kind's.
    pub fn heading_from(&self, labels: &[Label], item: &Item) -> String {
        self.first_label(labels, item, true, &|_| None)
    }

    /// `heading`, reading linked items' fields where `closed` finds them.
    pub fn heading_with<'a>(&self, item: &Item, closed: &Find<'a>) -> String {
        self.first_label(self.labels(item.id.kind), item, true, closed)
    }

    /// `heading_from`, reading linked items' fields where `closed` finds them.
    pub fn heading_from_with<'a>(
        &self,
        labels: &[Label],
        item: &Item,
        closed: &Find<'a>,
    ) -> String {
        self.first_label(labels, item, true, closed)
    }

    /// The first of `labels` that applies to `item` and is not empty, written for it with a
    /// value it could not know as a question mark; else its kind's name.
    pub fn label_from(&self, labels: &[Label], item: &Item) -> String {
        self.first_label(labels, item, false, &|_| None)
    }

    /// `label_from`, reading linked items' fields where `closed` finds them.
    pub fn label_from_with<'a>(&self, labels: &[Label], item: &Item, closed: &Find<'a>) -> String {
        self.first_label(labels, item, false, closed)
    }

    /// The first of `labels` that applies to `item` and is not empty, written for it, passing
    /// over one that shows a value the item could not know where `known`; else its kind's name.
    fn first_label<'a>(
        &self,
        labels: &[Label],
        item: &Item,
        known: bool,
        closed: &Find<'a>,
    ) -> String {
        let unknown = |i: Option<&Item>, f: FieldId| {
            (i.and_then(|i| i.field(f))).is_some_and(|x| matches!(x.value, Value::Unknown { .. }))
        };
        let shows_unknown = |l: &Label| {
            (l.0.iter()).any(|p| match p {
                LabelPiece::Field(f) => unknown(Some(item), *f),
                &LabelPiece::Linked { link, field } => unknown(linked(item, link, closed), field),
                LabelPiece::Text(_) => false,
            })
        };
        (labels.iter())
            .filter(|l| l.applies_with(item, closed) && !(known && shows_unknown(l)))
            .map(|l| self.label_text_with(l, item, closed))
            .find(|t| !t.is_empty())
            .unwrap_or_else(|| (self.kind(item.id.kind)).map_or("?".into(), |k| k.name.to_string()))
    }

    /// Whether any of `kind`'s labels names a linked item's field: a writer that shows its items
    /// as they close may wait for those it links to.
    pub fn reads_links(&self, kind: KindId) -> bool {
        (self.labels(kind).iter())
            .any(|l| l.0.iter().any(|p| matches!(p, LabelPiece::Linked { .. })))
    }

    /// Checks the schema on its own: unique names, bounds within the host's, and parents and links
    /// to its own kinds that resolve. `upstream` resolves links to the analysis it is stacked on;
    /// `open_most` is the host's bound on open items.
    pub(crate) fn resolve(
        &self,
        upstream: Option<&Schema>,
        open_most: usize,
    ) -> Result<Resolved, SchemaError> {
        at_most(self.kinds.len(), MAX_KINDS, "kinds")?;
        at_most(self.roles.len(), MAX_ROLES, "roles")?;
        at_most(self.reasons.len(), MAX_LIST, "reasons")?;
        at_most(self.needs.len(), MAX_LIST, "needs")?;
        at_most(self.causes.len(), MAX_LIST, "causes")?;
        if self.open_at_most == 0 || self.open_at_most > open_most {
            return Err(SchemaError::OpenBound(self.open_at_most));
        }
        let mut roles = HashSet::new();
        for n in self.roles.iter() {
            named(n)?;
            if !roles.insert(n) {
                return Err(SchemaError::DuplicateRole(n.clone()));
            }
        }
        for n in self.reasons.iter().chain(&self.needs).chain(&self.causes) {
            phrase(Some(n))?;
        }
        at_most(self.rows.len(), MAX_LANES, "row names")?;
        for n in &self.rows {
            named(n)?;
        }
        at_most(self.bits.len(), MAX_LANES, "bits rows")?;
        let mut drawn = HashSet::new();
        for b in &self.bits {
            named(&b.name)?;
            if let Some(&row) = (b.of.iter()).find(|&&r| r >= MAX_LANES || !drawn.insert(r)) {
                return Err(SchemaError::BitsRow {
                    name: b.name.clone(),
                    row,
                });
            }
        }
        let mut kinds = HashSet::new();
        for k in self.kinds.iter() {
            named(&k.name)?;
            if k.lanes == 0 || k.lanes > MAX_LANES {
                return Err(SchemaError::Lanes {
                    kind: k.name.clone(),
                    lanes: k.lanes,
                });
            }
            if k.row >= MAX_LANES {
                return Err(SchemaError::Row {
                    kind: k.name.clone(),
                    row: k.row,
                });
            }
            if !kinds.insert(&k.name) {
                return Err(SchemaError::Duplicate {
                    kind: k.name.clone(),
                    name: k.name.clone(),
                });
            }
        }
        if self.lead > 0 && self.kinds.iter().all(|k| k.row != self.lead) {
            return Err(SchemaError::Lead(self.lead));
        }
        let (lanes, _) = self.layout();
        if lanes > MAX_LANES {
            return Err(SchemaError::RowLanes(lanes));
        }
        let mut out = Resolved::default();
        for k in self.kinds.iter() {
            let (parents, links) = self.check_kind(k, upstream)?;
            out.parents.push(parents);
            out.links.push(links);
        }
        Ok(out)
    }

    fn check_sequences(k: &KindDecl) -> Result<(), SchemaError> {
        // A sequence may share its name with a field: a part and its bits.
        let mut seqs = HashSet::new();
        for s in k.sequences.iter() {
            named(&s.name)?;
            if !seqs.insert(&s.name) {
                return Err(SchemaError::Duplicate {
                    kind: k.name.clone(),
                    name: s.name.clone(),
                });
            }
            if let ElementType::Name(list) = &s.element {
                name_list(list, MAX_LIST, &k.name, &s.name)?;
            }
            at_most(s.names.len(), MAX_LIST, "names of a sequence's elements")?;
            s.names.iter().try_for_each(named)?;
            if let ElementType::Lines(lines) = s.element
                && !(1..=ElementType::LINES_AT_MOST).contains(&lines)
            {
                return Err(SchemaError::ElementLines {
                    kind: k.name.clone(),
                    sequence: s.name.clone(),
                    lines,
                });
            }
        }
        Ok(())
    }

    /// Checks kind `k` on its own: its bounds, fields, labels, text field and sequences, and its
    /// parents and links resolved, a link to `upstream`'s kinds through it. Its parents, and each
    /// link's targets with whether each is upstream.
    fn check_kind(
        &self,
        k: &KindDecl,
        upstream: Option<&Schema>,
    ) -> Result<(Vec<KindId>, Vec<Targets>), SchemaError> {
        let dup = |name: &Name| SchemaError::Duplicate {
            kind: k.name.clone(),
            name: name.clone(),
        };
        at_most(k.fields.len(), crate::MAX_FIELDS, "fields")?;
        at_most(k.sequences.len(), MAX_SEQUENCES, "sequences")?;
        at_most(k.links.len(), MAX_LINK_ROLES, "link roles")?;
        at_most(k.parents.len(), MAX_KINDS, "parents")?;
        Self::check_fields(k)?;
        self.check_labels(k)?;
        if let Some(f) = k.text {
            match k.fields.get(usize::from(f.0)).map(|d| &d.ty) {
                Some(FieldType::Word { bits: 8 } | FieldType::Bits { .. }) => {}
                _ => return Err(SchemaError::TextField(k.name.clone())),
            }
        }
        Self::check_sequences(k)?;
        if let Some(other) = k.read_as.as_ref().filter(|o| self.kind_id(o).is_none()) {
            return Err(SchemaError::ReadAs {
                kind: k.name.clone(),
                other: other.clone(),
            });
        }
        let mut parents = vec![];
        for p in k.parents.iter() {
            let id = self.kind_id(p).ok_or_else(|| SchemaError::UnknownParent {
                kind: k.name.clone(),
                parent: p.clone(),
            })?;
            // A decode record keeps a summary item's parent with it.
            if k.summary && !self.kind(id).is_some_and(|parent| parent.summary) {
                return Err(SchemaError::SummaryParent {
                    kind: k.name.clone(),
                    parent: p.clone(),
                });
            }
            parents.push(id);
        }
        let mut roles = HashSet::new();
        let mut links = vec![];
        for l in k.links.iter() {
            named(&l.role)?;
            if !roles.insert(&l.role) {
                return Err(dup(&l.role));
            }
            at_most(l.to.len(), MAX_LINK_TARGETS, "link targets")?;
            let mut to = vec![];
            for t in l.to.iter() {
                let (up, kind) = match t {
                    LinkTo::Own(n) => (false, self.kind_id(n).ok_or(n)),
                    LinkTo::Upstream(n) => (true, upstream.and_then(|u| u.kind_id(n)).ok_or(n)),
                };
                let kind = kind.map_err(|n| SchemaError::UnknownLinkTarget {
                    kind: k.name.clone(),
                    role: l.role.clone(),
                    to: n.clone(),
                })?;
                to.push((up, kind));
            }
            links.push(to);
        }
        Ok((parents, links))
    }

    /// Kind `k`'s labels: no more than the host holds, each piece text that is named, a field of
    /// `k`'s, or a field of the one kind of this analysis's that a link of `k`'s goes to.
    fn check_labels(&self, k: &KindDecl) -> Result<(), SchemaError> {
        at_most(k.labels.len(), MAX_LABELS, "labels")?;
        for l in &k.labels {
            at_most(l.0.len(), MAX_LABEL_PIECES, "label pieces")?;
            for piece in &l.0 {
                match piece {
                    LabelPiece::Text(t) => named(t)?,
                    LabelPiece::Field(f) if usize::from(f.0) >= k.fields.len() => {
                        return Err(SchemaError::LabelField(k.name.clone()));
                    }
                    LabelPiece::Field(_) => {}
                    &LabelPiece::Linked { link, field } => {
                        // A link to one kind of this analysis's, holding the field.
                        let to = k.links.get(usize::from(link.0)).map(|l| &l.to[..]);
                        let fits = match to {
                            Some([LinkTo::Own(n)]) => (self.kind_id(n))
                                .and_then(|t| self.kinds.get(usize::from(t.0)))
                                .is_some_and(|t| usize::from(field.0) < t.fields.len()),
                            _ => false,
                        };
                        if !fits {
                            return Err(SchemaError::LabelField(k.name.clone()));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Kind `k`'s fields: each named and its name its own, a notation only on a type it writes, a
    /// wrong name among its own, and its type within the host's bounds.
    fn check_fields(k: &KindDecl) -> Result<(), SchemaError> {
        let dup = |name: &Name| SchemaError::Duplicate {
            kind: k.name.clone(),
            name: name.clone(),
        };
        let over = |name: &Name| SchemaError::OverBound {
            kind: k.name.clone(),
            name: name.clone(),
        };
        let mut names = HashSet::new();
        for f in k.fields.iter() {
            named(&f.name)?;
            if let Some(short) = &f.short {
                named(short)?;
            }
            if !names.insert(&f.name) {
                return Err(dup(&f.name));
            }
            let written = match (f.notation, &f.ty) {
                (None, _) => true,
                (Some(Notation::Decimal), ty) => matches!(ty, FieldType::Word { .. }),
                (Some(_), ty) => matches!(ty, FieldType::Word { .. } | FieldType::Bits { .. }),
            };
            if !written {
                return Err(SchemaError::Notation {
                    kind: k.name.clone(),
                    field: f.name.clone(),
                });
            }
            let known = |n: u16| matches!(&f.ty, FieldType::Name(l) if usize::from(n) < l.len());
            if f.wrong.is_some_and(|n| !known(n)) {
                return Err(SchemaError::Wrong {
                    kind: k.name.clone(),
                    field: f.name.clone(),
                });
            }
            match &f.ty {
                FieldType::Name(list) => name_list(list, MAX_FIELD_NAMES, &k.name, &f.name)?,
                FieldType::Word { bits } if *bits == 0 || *bits > 64 => {
                    return Err(over(&f.name));
                }
                FieldType::Text { max } if *max > crate::MAX_TEXT => {
                    return Err(over(&f.name));
                }
                FieldType::Bits { max } if *max > crate::MAX_BITS => {
                    return Err(over(&f.name));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// `n` in decimal, its thousands grouped by commas.
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (k, c) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
