//! A recording's content, independent of how a file stores it. Readers produce it, the encoder
//! consumes it, and the decoder gives it back.
//!
//! Channel data are single-pass iterators so a reader can stream a capture larger than memory. A
//! reader must validate its source when it opens it: the iterators cannot fail. To read a source
//! twice (the converter verifies its output against the source), open it twice.

use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

/// Every integer in the header stays below this, so a JavaScript reader parses it exactly.
pub const JSON_SAFE: u64 = 1 << 53;

/// The most significant figures a channel states: the digits an f64 holds.
pub const MAX_SIGNIFICANT: u8 = 17;

/// A `significant` read as an integer of any size a u64 holds, so a value past
/// `MAX_SIGNIFICANT` is refused for what it is rather than for its type.
pub(crate) fn significant<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u8>, D::Error> {
    match Option::<u64>::deserialize(d)? {
        Some(n) if n > u64::from(MAX_SIGNIFICANT) => Err(serde::de::Error::custom(format!(
            "{n} significant figures; a channel states at most {MAX_SIGNIFICANT}"
        ))),
        n => Ok(n.map(|n| n as u8)),
    }
}

/// An exact ratio of positive integers. It reads and writes as `[num, den]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "[NonZeroU64; 2]", into = "[NonZeroU64; 2]")]
pub struct Ratio {
    num: NonZeroU64,
    den: NonZeroU64,
}

impl Ratio {
    pub const ONE: Ratio = Ratio::whole(NonZeroU64::MIN);

    /// None when a term is zero.
    pub const fn new(num: u64, den: u64) -> Option<Self> {
        match (NonZeroU64::new(num), NonZeroU64::new(den)) {
            (Some(num), Some(den)) => Some(Self { num, den }),
            _ => None,
        }
    }

    /// `n`/1; None for zero.
    pub const fn integer(n: u64) -> Option<Self> {
        Self::new(n, 1)
    }

    /// `n`/1.
    pub const fn whole(n: NonZeroU64) -> Self {
        Self {
            num: n,
            den: NonZeroU64::MIN,
        }
    }

    #[inline]
    pub const fn num(self) -> u64 {
        self.num.get()
    }

    #[inline]
    pub const fn den(self) -> u64 {
        self.den.get()
    }

    /// Whether it is in lowest terms, as the header holds every ratio.
    pub fn is_lowest(self) -> bool {
        gcd(self.num(), self.den()) == 1
    }

    /// The same ratio in lowest terms.
    pub fn lowest(self) -> Self {
        let g = gcd(self.num(), self.den());
        Self::new(self.num() / g, self.den() / g).expect("positive terms")
    }

    /// Whether it is less than `other`, exactly.
    pub fn less_than(self, other: Ratio) -> bool {
        u128::from(self.num()) * u128::from(other.den())
            < u128::from(other.num()) * u128::from(self.den())
    }
}

impl From<[NonZeroU64; 2]> for Ratio {
    fn from([num, den]: [NonZeroU64; 2]) -> Self {
        Self { num, den }
    }
}

impl From<Ratio> for [NonZeroU64; 2] {
    fn from(r: Ratio) -> Self {
        [r.num, r.den]
    }
}

/// An exact ratio of signed integers with a positive denominator: an `int` coding's scale and
/// offset. It reads and writes as `[num, den]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "[i64; 2]", into = "[i64; 2]")]
pub struct Exact {
    num: i64,
    den: i64,
}

impl Exact {
    pub const ONE: Exact = Exact { num: 1, den: 1 };
    pub const ZERO: Exact = Exact { num: 0, den: 1 };

    /// None unless `den` is positive.
    pub const fn new(num: i64, den: i64) -> Option<Self> {
        if den > 0 {
            Some(Self { num, den })
        } else {
            None
        }
    }

    pub const fn num(self) -> i64 {
        self.num
    }

    /// Positive.
    pub const fn den(self) -> i64 {
        self.den
    }

    /// Whether it is in lowest terms, as the header holds every ratio: 0 only as `[0, 1]`.
    pub fn is_lowest(self) -> bool {
        gcd(self.num.unsigned_abs(), self.den as u64) == 1
    }

    /// `num / den` in lowest terms; None unless `den` is positive and both terms' magnitudes are
    /// below 2^53.
    pub fn lowest(num: i128, den: i128) -> Option<Self> {
        if den <= 0 {
            return None;
        }
        let (num, den) = lowest(num, den);
        let safe = |t: i128| t.unsigned_abs() < u128::from(JSON_SAFE);
        (safe(num) && safe(den)).then_some(Self {
            num: num as i64,
            den: den as i64,
        })
    }

    /// A ratio as `params` hold one, `"p/q"`: decimal integers in lowest terms and below 2^53,
    /// neither 0 nor with a leading zero, and no sign but `p`'s `-`.
    fn read(text: &str) -> Option<Self> {
        let (p, q) = text.split_once('/')?;
        let term = |t: &str| {
            let digits = t.bytes().all(|b| b.is_ascii_digit()) && !t.starts_with('0');
            digits.then(|| t.parse::<i64>().ok()).flatten()
        };
        let num = match p.strip_prefix('-') {
            Some(p) => -term(p)?,
            None => term(p)?,
        };
        let read = Self::new(num, term(q)?)?;
        (Self::lowest(num.into(), read.den.into()) == Some(read)).then_some(read)
    }

    /// `x × num / den` in f64, each step rounded once: multiplied by the numerator, then divided
    /// by the denominator.
    #[inline]
    pub fn times(self, x: f64) -> f64 {
        (x * self.num as f64) / self.den as f64
    }
}

impl TryFrom<[i64; 2]> for Exact {
    type Error = String;

    fn try_from([num, den]: [i64; 2]) -> Result<Self, String> {
        Self::new(num, den)
            .ok_or_else(|| format!("[{num}, {den}]: the denominator is not positive"))
    }
}

impl From<Exact> for [i64; 2] {
    fn from(e: Exact) -> Self {
        [e.num, e.den]
    }
}

/// `num / den`, `den` positive, in lowest terms.
fn lowest(num: i128, den: i128) -> (i128, i128) {
    let (mut a, mut b) = (num.unsigned_abs(), den.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    (num / a as i128, den / a as i128)
}

/// The product of two ratios, reduced across before it is multiplied, since the terms' own product
/// can pass 128 bits; None where a term of the result passes 2^53.
fn times((a, b): (i128, i128), (c, d): (i128, i128)) -> Option<Exact> {
    let ((a, d), (c, b)) = (lowest(a, d), lowest(c, b));
    Exact::lowest(a.checked_mul(c)?, b.checked_mul(d)?)
}

/// An `int` coding: integer samples, each a value exactly, `offset + code × scale`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct IntCoding {
    /// 1 to 64.
    pub bits: u8,
    pub signed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<Exact>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<Exact>,
}

impl IntCoding {
    /// `bits` wide, with no scale or offset.
    pub const fn new(bits: u8, signed: bool) -> Self {
        Self {
            bits,
            signed,
            scale: None,
            offset: None,
        }
    }

    /// Its codes scaled by `scale`; None for 1.
    #[must_use]
    pub const fn with_scale(mut self, scale: Option<Exact>) -> Self {
        self.scale = scale;
        self
    }

    /// Its codes offset by `offset`; None for 0.
    #[must_use]
    pub const fn with_offset(mut self, offset: Option<Exact>) -> Self {
        self.offset = offset;
        self
    }

    #[inline]
    pub fn scale(&self) -> Exact {
        self.scale.unwrap_or(Exact::ONE)
    }

    pub fn offset(&self) -> Exact {
        self.offset.unwrap_or(Exact::ZERO)
    }

    /// Whether `code` lies in the coding's range: `0..2^bits`, or `−2^(bits−1)..2^(bits−1)`.
    pub fn holds(&self, code: i128) -> bool {
        let bits = u32::from(self.bits);
        if self.signed {
            let half = 1i128 << (bits - 1);
            (-half..half).contains(&code)
        } else {
            (0..1i128 << bits).contains(&code)
        }
    }

    /// The bytes each code is stored in.
    pub fn planes(&self) -> usize {
        usize::from(self.bits).div_ceil(8)
    }

    /// A code's value in f64 (FORMAT.md, "Codings"): the code as an f64, times the scale's
    /// numerator, over its denominator, plus the offset's numerator over its denominator where
    /// there is one, each step rounded once. For an ADC's counts this is the f64 nearest the
    /// value: 3300 at a scale of 1/1000 is 3.3. The browser draws with these, and the f64 product
    /// of a derived channel multiplies them.
    #[inline]
    pub fn value(&self, code: i128) -> f64 {
        self.scaled(code as f64)
    }

    /// `x`, a code or a mean of them, as `value` takes a code.
    #[inline]
    pub fn scaled(&self, x: f64) -> f64 {
        let scaled = self.scale().times(x);
        match self.offset {
            Some(o) => scaled + o.num as f64 / o.den as f64,
            None => scaled,
        }
    }
}

/// A span of a digital channel where the level is not known: ticks `from..to`. From `to` on the
/// level is `level`. It reads and writes as `[from, to, level]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "(i64, i64, bool)", into = "(i64, i64, bool)")]
pub struct Gap {
    pub from: i64,
    pub to: i64,
    pub level: bool,
}

impl From<(i64, i64, bool)> for Gap {
    fn from((from, to, level): (i64, i64, bool)) -> Self {
        Self { from, to, level }
    }
}

impl From<Gap> for (i64, i64, bool) {
    fn from(g: Gap) -> Self {
        (g.from, g.to, g.level)
    }
}

/// Where an analog channel's samples start again after a stop: sample `index` starts a run at
/// source tick `tick` plus `phase / D`, `D` the channel's grid (`Grid`), and the samples after it
/// follow at the channel's period. The instrument lost `lost` samples before it, 0 when it only
/// paused. It reads and writes as `[index, tick, lost]`, or `[index, tick, lost, phase]` where
/// the phase is not 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Break {
    pub index: u64,
    pub tick: i64,
    pub lost: u64,
    pub phase: u32,
}

impl Break {
    /// A run at a whole tick: phase 0.
    pub const fn new(index: u64, tick: i64, lost: u64) -> Self {
        Self {
            index,
            tick,
            lost,
            phase: 0,
        }
    }
}

impl From<(u64, i64, u64)> for Break {
    fn from((index, tick, lost): (u64, i64, u64)) -> Self {
        Self::new(index, tick, lost)
    }
}

impl Serialize for Break {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeTuple;
        let n = if self.phase == 0 { 3 } else { 4 };
        let mut t = s.serialize_tuple(n)?;
        t.serialize_element(&self.index)?;
        t.serialize_element(&self.tick)?;
        t.serialize_element(&self.lost)?;
        if self.phase != 0 {
            t.serialize_element(&self.phase)?;
        }
        t.end()
    }
}

impl<'de> Deserialize<'de> for Break {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visit;
        impl<'de> serde::de::Visitor<'de> for Visit {
            type Value = Break;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("[index, tick, lost] or [index, tick, lost, phase]")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut s: A) -> Result<Break, A::Error> {
                let short = || serde::de::Error::custom("a break is [index, tick, lost, phase?]");
                let index = s.next_element()?.ok_or_else(short)?;
                let tick = s.next_element()?.ok_or_else(short)?;
                let lost = s.next_element()?.ok_or_else(short)?;
                let phase = s.next_element()?.unwrap_or(0);
                if s.next_element::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(short());
                }
                Ok(Break {
                    index,
                    tick,
                    lost,
                    phase,
                })
            }
        }
        d.deserialize_seq(Visit)
    }
}

/// The most a channel's grid can be: `D` is below 2^16 (FORMAT.md, "Header").
pub const GRID_LIMIT: u64 = 1 << 16;

pub(crate) fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// An analog channel's grid (FORMAT.md, "Header"): every place of its samples is a whole number
/// of `1/d` source ticks, where `d` is the least common multiple of its phase's and its period's
/// denominators in lowest terms. Places are counted in those units, exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    d: u64,
    /// The period, in `1/d` ticks.
    step: u128,
    /// The declared phase, the first run's, in `1/d` ticks.
    phase: u32,
}

impl Grid {
    /// The grid of a channel of `period` and declared `phase` (None for 0). None where `d`
    /// reaches 2^16, or the phase is not below one tick.
    pub fn new(period: Ratio, phase: Option<Ratio>) -> Option<Self> {
        let (pn, pd) = {
            let g = gcd(period.num(), period.den());
            (period.num() / g, period.den() / g)
        };
        let (fnum, fden) = match phase {
            None => (0, 1),
            Some(f) => {
                let g = gcd(f.num(), f.den());
                (f.num() / g, f.den() / g)
            }
        };
        if fnum >= fden {
            return None;
        }
        let d = (pd / gcd(pd, fden)).checked_mul(fden)?;
        if d >= GRID_LIMIT {
            return None;
        }
        Some(Self {
            d,
            step: u128::from(pn) * u128::from(d / pd),
            phase: (fnum * (d / fden)) as u32,
        })
    }

    /// A whole grid: places at whole ticks, a period of one tick.
    pub const WHOLE: Grid = Grid {
        d: 1,
        step: 1,
        phase: 0,
    };

    #[inline]
    pub fn d(self) -> u64 {
        self.d
    }

    /// The period in `1/d` ticks.
    #[inline]
    pub fn step(self) -> u128 {
        self.step
    }

    /// The declared phase, in `1/d` ticks.
    #[inline]
    pub fn phase(self) -> u32 {
        self.phase
    }

    /// The channel's first run, the one at sample 0, starting at `first`.
    #[inline]
    pub fn first_run(self, first: i64, lost_before: u64) -> Break {
        Break {
            index: 0,
            tick: first,
            lost: lost_before,
            phase: self.phase,
        }
    }

    /// Where `run` starts, in `1/d` ticks.
    #[inline]
    pub fn start(self, run: Break) -> i128 {
        i128::from(run.tick) * i128::from(self.d) + i128::from(run.phase)
    }

    /// The place of sample `index` on the grid of `run`, in `1/d` ticks, exactly; saturating for
    /// an index no header allows. An index before the run's counts back from it.
    #[inline]
    pub fn place(self, run: Break, index: u64) -> i128 {
        // A step that fits a u64, as nearly every one does, multiplies with no overflow to check.
        let steps = |n: u64| {
            let p = match u64::try_from(self.step) {
                Ok(s) => u128::from(n) * u128::from(s),
                Err(_) => u128::from(n).saturating_mul(self.step),
            };
            i128::try_from(p).unwrap_or(i128::MAX)
        };
        let start = self.start(run);
        if index >= run.index {
            start.saturating_add(steps(index - run.index))
        } else {
            start.saturating_sub(steps(run.index - index))
        }
    }

    /// The whole source tick at or before a place of `units / d` ticks, saturating.
    #[inline]
    pub fn floor(self, units: i128) -> i64 {
        // Nearly every grid is whole, and a division of 128 bits is a call.
        let t = match self.d {
            1 => units,
            d => units.div_euclid(i128::from(d)),
        };
        t.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
    }

    /// A place of `units / d` ticks as a whole tick and a phase below `d`.
    pub fn split(self, units: i128) -> (i64, u32) {
        (
            self.floor(units),
            units.rem_euclid(i128::from(self.d)) as u32,
        )
    }

    /// The run that holds sample `index` of a channel whose first run starts at `first` and
    /// whose later runs are `breaks`.
    #[inline]
    pub fn run_of(self, first: i64, breaks: &[Break], index: u64) -> Break {
        match breaks.partition_point(|b| b.index <= index) {
            0 => self.first_run(first, 0),
            n => breaks[n - 1],
        }
    }

    /// The place of sample `index` of such a channel, in `1/d` ticks.
    #[inline]
    pub fn sample_place(self, first: i64, breaks: &[Break], index: u64) -> i128 {
        self.place(self.run_of(first, breaks, index), index)
    }

    /// The whole source tick at or before the place of sample `index` of such a channel: the
    /// tick a sample lies in, where its phase puts it a fraction of a tick after that tick.
    #[inline]
    pub fn sample_tick(self, first: i64, breaks: &[Break], index: u64) -> i64 {
        self.floor(self.sample_place(first, breaks, index))
    }

    /// The time sample `index` of a channel of `count` samples covers (FORMAT.md, "Gaps"), in
    /// `1/d` ticks: from its place to the next place on its run's grid, or the next run's start
    /// if that comes sooner, and `cap` if that comes sooner still (a kept span's `to`, in `1/d`
    /// ticks). The source time the length maps back to, which needn't be a whole number of
    /// `1/d` ticks, is the caller's to cut at. None past the last sample.
    pub fn sample_time(
        self,
        first: i64,
        breaks: &[Break],
        count: u64,
        index: u64,
        cap: Option<i128>,
    ) -> Option<std::ops::Range<i128>> {
        if index >= count {
            return None;
        }
        let run = self.run_of(first, breaks, index);
        let from = self.place(run, index);
        let mut to = self.place(run, index + 1);
        if let Some(next) = breaks.get(breaks.partition_point(|b| b.index <= index))
            && next.index == index + 1
        {
            to = to.min(self.start(*next));
        }
        if let Some(cap) = cap {
            to = to.min(cap);
        }
        Some(from..to.max(from))
    }

    /// The time the samples lost before `breaks[k]` would have covered, in `1/d` ticks: from
    /// place `index` to place `index + lost` on the grid of the run before the break, ending at
    /// the break's start if that comes sooner. None for a pause, and for no break `k`.
    pub fn lost_time(
        self,
        first: i64,
        breaks: &[Break],
        k: usize,
    ) -> Option<std::ops::Range<i128>> {
        let b = *breaks.get(k)?;
        if b.lost == 0 {
            return None;
        }
        let run = match k {
            0 => self.first_run(first, 0),
            _ => breaks[k - 1],
        };
        let end = self.start(b);
        let from = self.place(run, b.index).min(end);
        Some(from..self.place(run, b.index.saturating_add(b.lost)).min(end))
    }
}

/// A derived channel's operation. It reads and writes as its name, and keeps a name this
/// version doesn't know, which makes the channel unavailable.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Op {
    /// `a × b`, or `a ×` what `Scale` makes of `b`.
    Multiply,
    /// `a − b`.
    Subtract,
    /// `(a − zero) × factor`, of `Scale`'s terms.
    Scale,
    Other(String),
}

impl Op {
    pub fn as_str(&self) -> &str {
        match self {
            Op::Multiply => "multiply",
            Op::Subtract => "subtract",
            Op::Scale => "scale",
            Op::Other(name) => name,
        }
    }

    /// How many operands it takes, for one this version defines.
    pub fn takes(&self) -> Option<usize> {
        match self {
            Op::Scale => Some(1),
            Op::Multiply | Op::Subtract => Some(2),
            Op::Other(_) => None,
        }
    }
}

impl From<String> for Op {
    fn from(name: String) -> Self {
        match name.as_str() {
            "multiply" => Op::Multiply,
            "subtract" => Op::Subtract,
            "scale" => Op::Scale,
            _ => Op::Other(name),
        }
    }
}

impl From<Op> for String {
    fn from(op: Op) -> Self {
        match op {
            Op::Other(name) => name,
            known => known.as_str().to_owned(),
        }
    }
}

impl fmt::Display for Op {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What `"scale"` does to an operand: `(x − zero) × factor`, as a sensor's output in volts gives
/// the current it measures. Both are in lowest terms of magnitudes below 2^53, and neither is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale {
    factor: Exact,
    zero: Option<Exact>,
}

const FACTOR: &str = "factor";

const ZERO: &str = "zero";

impl Scale {
    /// None where `factor` is 0, or a term passes 2^53 in lowest terms. A `zero` of 0 is none.
    pub fn new(factor: Exact, zero: Exact) -> Option<Self> {
        let of = |e: Exact| Exact::lowest(e.num.into(), e.den.into());
        let (factor, zero) = (of(factor)?, of(zero)?);
        (factor.num != 0).then_some(Self {
            factor,
            zero: (zero.num != 0).then_some(zero),
        })
    }

    /// The result's unit for one of the operand's; negative where they run opposite ways.
    pub fn factor(&self) -> Exact {
        self.factor
    }

    /// The operand's value that gives 0, in its unit.
    pub fn zero(&self) -> Exact {
        self.zero.unwrap_or(Exact::ZERO)
    }

    /// The terms `params` state; None where one is missing, malformed or not `"scale"`'s.
    fn read(params: &BTreeMap<String, String>) -> Option<Self> {
        let known = params.keys().all(|k| k == FACTOR || k == ZERO);
        let factor = Exact::read(params.get(FACTOR)?)?;
        let zero = params.get(ZERO).map(|z| Exact::read(z).ok_or(()));
        known.then_some(Self {
            factor,
            zero: zero.transpose().ok()?,
        })
    }

    fn params(&self) -> BTreeMap<String, String> {
        let text = |e: Exact| format!("{}/{}", e.num, e.den);
        let zero = self.zero.map(|z| (ZERO.to_owned(), text(z)));
        ([(FACTOR.to_owned(), text(self.factor))]
            .into_iter()
            .chain(zero))
        .collect()
    }

    /// `x`, an operand's value, scaled: each step in f64, rounded once.
    #[inline]
    pub fn value(&self, x: f64) -> f64 {
        self.factor.times(match self.zero {
            Some(z) => x - z.num as f64 / z.den as f64,
            None => x,
        })
    }

    /// An `int` channel's codes under the scaled channel's scale and offset, exactly; None where a
    /// term passes 2^53.
    pub fn of_codes(&self, int: IntCoding) -> Option<IntCoding> {
        let wide = |e: Exact| (i128::from(e.num), i128::from(e.den));
        let ((p, q), (o, od), (z, zd)) = (wide(self.factor), wide(int.offset()), wide(self.zero()));
        let (s, sd) = wide(int.scale());
        let from_zero = lowest(o * zd - z * od, od * zd);
        let offset = times((from_zero.0, from_zero.1), (p, q))?;
        Some(IntCoding {
            scale: Some(times((s, sd), (p, q))?),
            offset: (offset.num != 0).then_some(offset),
            ..int
        })
    }
}

/// A channel computed from analog channels, which blocks do not store: FORMAT.md's derived
/// channels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Derived {
    pub name: String,
    #[serde(default)]
    pub unit: String,
    pub op: Op,
    /// The channels it is computed from, by name, in order: as many as `Op::takes`.
    pub operands: Vec<String>,
    /// An operation's further terms: `Scale`'s, which `Op::Scale` needs and `Op::Multiply` can take
    /// for its second operand.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
    #[serde(
        default,
        deserialize_with = "significant",
        skip_serializing_if = "Option::is_none"
    )]
    pub significant: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
}

impl Derived {
    /// `a × b`, as power is current times voltage.
    pub fn multiply(name: &str, unit: &str, a: &str, b: &str) -> Self {
        Self::of(Op::Multiply, name, unit, &[a, b])
    }

    /// `a − b`, as a differential probe's two inputs give one signal.
    pub fn subtract(name: &str, unit: &str, a: &str, b: &str) -> Self {
        Self::of(Op::Subtract, name, unit, &[a, b])
    }

    /// `a` through `scale`, as a sensor's output gives what it measures.
    pub fn scale(name: &str, unit: &str, a: &str, scale: Scale) -> Self {
        Self {
            params: scale.params(),
            ..Self::of(Op::Scale, name, unit, &[a])
        }
    }

    /// `a × b` with `b` through `scale` first, as power is a voltage times the current a sensor
    /// gives as another voltage.
    pub fn multiply_scaled(name: &str, unit: &str, a: &str, b: &str, scale: Scale) -> Self {
        Self {
            params: scale.params(),
            ..Self::multiply(name, unit, a, b)
        }
    }

    fn of(op: Op, name: &str, unit: &str, operands: &[&str]) -> Self {
        Self {
            name: name.into(),
            unit: unit.into(),
            op,
            operands: operands.iter().map(|&o| o.into()).collect(),
            params: BTreeMap::new(),
            significant: None,
            requires: Vec::new(),
        }
    }

    /// At most `significant` significant figures in a reading.
    #[must_use]
    pub fn with_significant(mut self, significant: Option<u8>) -> Self {
        self.significant = significant;
        self
    }

    /// The minor version that defines it; 0 for an operation this version doesn't know.
    pub(crate) fn minor(&self) -> u16 {
        match self.op {
            Op::Scale => 1,
            Op::Multiply => u16::from(!self.params.is_empty()),
            Op::Subtract | Op::Other(_) => 0,
        }
    }

    /// Whether this version knows how to compute it, from its own entry: an operation it
    /// defines, given the `params` it takes and no other, and no `requires`. Its operands must be
    /// available too.
    pub fn known(&self) -> bool {
        self.requires.is_empty()
            && match self.op {
                Op::Multiply => self.params.is_empty() || self.terms().is_some(),
                Op::Subtract => self.params.is_empty(),
                Op::Scale => self.terms().is_some(),
                Op::Other(_) => false,
            }
    }

    /// `Scale`'s terms, where its `params` state them for an operation that takes them.
    pub fn terms(&self) -> Option<Scale> {
        match self.op {
            Op::Scale | Op::Multiply => Scale::read(&self.params),
            Op::Subtract | Op::Other(_) => None,
        }
    }

    /// Its operands, for an operation this version defines: one alone is both, as a channel
    /// multiplied by itself is.
    pub fn pair(&self) -> Option<[&str; 2]> {
        pair(&self.op, &self.operands)
    }
}

pub(crate) fn pair<'a>(op: &Op, operands: &'a [String]) -> Option<[&'a str; 2]> {
    match (op.takes()?, operands) {
        (1, [a]) => Some([a, a]),
        (2, [a, b]) => Some([a, b]),
        _ => None,
    }
}

/// What a converter did to a channel that the instrument did not. A channel as the source recorded
/// it states none of these, and its entry has no key for them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Shaping {
    #[serde(flatten)]
    pub offset: Option<Offset>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept: Option<Kept>,
    /// A digital channel's alone: a reader leaves out another's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub levels: Option<Levels>,
}

impl Shaping {
    /// The ticks it was moved by, and why.
    #[must_use]
    pub fn with_offset(mut self, offset: Option<Offset>) -> Self {
        self.offset = offset;
        self
    }

    /// Where it holds what the source recorded.
    #[must_use]
    pub fn with_kept(mut self, kept: Option<Kept>) -> Self {
        self.kept = kept;
        self
    }

    /// What it was worked out from.
    #[must_use]
    pub fn with_levels(mut self, levels: Option<Levels>) -> Self {
        self.levels = levels;
        self
    }

    /// Whether the channel was neither moved nor cut.
    pub fn is_whole(&self) -> bool {
        self.offset.is_none() && self.kept.is_none()
    }
}

/// The ticks a channel was moved by, positive later, and why: `offset` and `offset_kind`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Offset {
    #[serde(rename = "offset")]
    pub ticks: i64,
    #[serde(rename = "offset_kind")]
    pub kind: String,
}

impl Offset {
    /// A move of `ticks`, positive later, for the reason `kind` names.
    pub fn new(ticks: i64, kind: String) -> Self {
        Self { ticks, kind }
    }

    /// A known delay in the channel's path.
    pub const DELAY: &str = "delay";
}

/// The source ticks `from..to` where a channel holds what the source recorded, before its move:
/// the ticks its items are stored in. It reads
/// and writes as `[from, to]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "(i64, i64)", into = "(i64, i64)")]
pub struct Kept {
    pub from: i64,
    pub to: i64,
}

impl From<(i64, i64)> for Kept {
    fn from((from, to): (i64, i64)) -> Self {
        Self { from, to }
    }
}

impl From<Kept> for (i64, i64) {
    fn from(k: Kept) -> Self {
        (k.from, k.to)
    }
}

/// The channel a digital one was worked out from and the levels it turned at, as decimals in that
/// channel's unit: a claim, which nothing checks the edges against.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Levels {
    pub of: String,
    pub low: String,
    pub high: String,
}

impl Levels {
    /// `low` and `high`; None where either is no decimal an f64 holds, or `low` is over `high`.
    pub fn figures(&self) -> Option<(f64, f64)> {
        let figure = |text: &str| {
            let value: f64 = decimal(text).then(|| text.parse().ok())??;
            value.is_finite().then_some(value)
        };
        let (low, high) = (figure(&self.low)?, figure(&self.high)?);
        (low <= high).then_some((low, high))
    }
}

/// Whether `text` is digits, with a `-` before them or a `.` among them where it has one.
pub(crate) fn decimal(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, fraction) = match digits.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (digits, None),
    };
    let all_digits = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit());
    all_digits(whole) && fraction.is_none_or(all_digits)
}

#[derive(Debug)]
pub struct Recording {
    /// Ticks a second. One tick is the source's time resolution: every time in the recording is a
    /// whole number of ticks.
    pub timebase: Ratio,
    /// How many ticks the capture covers: ticks `0..length`, at least one.
    pub length: i64,
    pub channels: Vec<Channel>,
    /// Channels computed from the others, which a file does not store.
    pub derived: Vec<Derived>,
    /// Where the channels came from; each channel names one by its index.
    pub sources: Vec<Source>,
}

#[derive(Debug)]
pub struct Channel {
    /// The name shown and used by annotations.
    pub name: String,
    /// The source's own name for the channel: `digital_3_0`, a sigrok probe name, a VCD signal's
    /// full scope path.
    pub source_name: String,
    /// Its source's index in `sources`.
    pub source: u32,
    pub data: ChannelData,
    /// How the converter moved and cut the channel; nothing for a channel as the source has it.
    pub shaping: Shaping,
}

#[derive(Debug)]
pub enum ChannelData {
    Digital(Digital),
    Analog(Analog),
}

pub struct Digital {
    /// The level at the channel's start, before any edge there: its kept span's `from`, or the
    /// source tick at the axis's tick 0.
    pub initial: bool,
    /// A source tick: the level is known from the channel's start to `end`, which maps to the
    /// recording's length or before it. A source can stop knowing one channel before another. At
    /// the start the level is never known, and `initial` is the declaration's, which says nothing
    /// of the level.
    pub end: i64,
    /// Source ticks at which the level flips, in order, each in the channel's start to `end`. Two
    /// can share a tick: a pulse the source stamped with one time. The VCD reader collapses
    /// changes at one time to their net change, and the Saleae reader refuses edges out of order.
    pub edges: Edges,
    /// How many edges `edges` gives: the encoder takes the channel's density from it before it
    /// reads any, and refuses a channel that gives another number.
    pub count: u64,
    /// Spans where the level is not known, in source ticks and in order. No edge lies in a gap's
    /// `from..=to`, and a gap from the channel's start needs `initial` false.
    pub gaps: Vec<Gap>,
}

pub type Edges = Box<dyn Iterator<Item = i64> + Send>;

pub struct Analog {
    /// The unit of the values, as the source names it ("V", "mA"); empty when it names none.
    pub unit: String,
    /// The tick the first run starts at: its first sample sits at `first + phase`.
    pub first: i64,
    /// The first run's place past `first`, a fraction of a tick; None for 0 (FORMAT.md,
    /// "Header").
    pub phase: Option<Ratio>,
    /// Ticks from one sample to the next, at least 1.
    pub period: Ratio,
    pub count: u64,
    /// Where the samples start again after a stop, in order, each index in `1..count`.
    pub breaks: Vec<Break>,
    /// Samples the instrument lost before the first and after the last, 0 for none
    /// (FORMAT.md, "Gaps").
    pub lost_before: u64,
    pub lost_after: u64,
    /// At most this many significant figures in a reading, where the source says so.
    pub significant: Option<u8>,
    pub samples: Samples,
}

/// An analog channel's samples, in the type the source stored them.
pub enum Samples {
    /// The values exactly as the source stored them.
    F32(Box<dyn Iterator<Item = f32> + Send>),
    F64(Box<dyn Iterator<Item = f64> + Send>),
    /// Unsigned codes of an `int` coding, whose `signed` is false.
    U64(IntCoding, Box<dyn Iterator<Item = u64> + Send>),
    /// Signed codes of an `int` coding, whose `signed` is true.
    I64(IntCoding, Box<dyn Iterator<Item = i64> + Send>),
}

impl Samples {
    /// Each sample as a `Sample`.
    pub fn into_samples(self) -> Box<dyn Iterator<Item = Sample> + Send> {
        match self {
            Self::F32(s) => Box::new(s.map(Sample::F32)),
            Self::F64(s) => Box::new(s.map(Sample::F64)),
            Self::U64(_, s) => Box::new(s.map(Sample::U64)),
            Self::I64(_, s) => Box::new(s.map(Sample::I64)),
        }
    }

    /// The `int` coding the codes are in; None for floats.
    pub fn int_coding(&self) -> Option<IntCoding> {
        match self {
            Self::U64(c, _) | Self::I64(c, _) => Some(*c),
            Self::F32(_) | Self::F64(_) => None,
        }
    }

    /// The samples with `f` around each iterator, as a pass counts or cuts them.
    pub fn map<F: Wrap>(self, f: F) -> Self {
        match self {
            Self::F32(s) => Self::F32(f.wrap(s)),
            Self::F64(s) => Self::F64(f.wrap(s)),
            Self::U64(c, s) => Self::U64(c, f.wrap(s)),
            Self::I64(c, s) => Self::I64(c, f.wrap(s)),
        }
    }
}

/// Wraps a samples iterator whatever its item type, for `Samples::map`.
pub trait Wrap {
    fn wrap<T: Send + 'static>(
        self,
        samples: Box<dyn Iterator<Item = T> + Send>,
    ) -> Box<dyn Iterator<Item = T> + Send>;
}

/// One analog sample in the type its channel stores: an f32 for an `f32` or `codes` channel, an
/// f64 for an `f64` one, and a code for an `int` one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sample {
    F32(f32),
    F64(f64),
    U64(u64),
    I64(i64),
}

impl From<f32> for Sample {
    fn from(v: f32) -> Self {
        Self::F32(v)
    }
}

impl From<f64> for Sample {
    fn from(v: f64) -> Self {
        Self::F64(v)
    }
}

impl From<u64> for Sample {
    fn from(v: u64) -> Self {
        Self::U64(v)
    }
}

impl From<i64> for Sample {
    fn from(v: i64) -> Self {
        Self::I64(v)
    }
}

impl Sample {
    /// The type's name, for a message.
    pub fn type_name(self) -> &'static str {
        match self {
            Self::F32(_) => "f32",
            Self::F64(_) => "f64",
            Self::U64(_) => "u64",
            Self::I64(_) => "i64",
        }
    }
}

/// Several of a channel's samples in a row, in the type it stores them (`Sample`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Batch<'a> {
    F32(&'a [f32]),
    F64(&'a [f64]),
    U64(&'a [u64]),
    I64(&'a [i64]),
}

/// `$make` of what `$batch` holds, whichever type that is, as a batch of the same type.
macro_rules! same_type {
    ($batch:expr, $v:ident => $make:expr) => {
        match $batch {
            Batch::F32($v) => Batch::F32($make),
            Batch::F64($v) => Batch::F64($make),
            Batch::U64($v) => Batch::U64($make),
            Batch::I64($v) => Batch::I64($make),
        }
    };
}

impl<'a> Batch<'a> {
    pub fn len(self) -> usize {
        match self {
            Self::F32(v) => v.len(),
            Self::F64(v) => v.len(),
            Self::U64(v) => v.len(),
            Self::I64(v) => v.len(),
        }
    }

    pub fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// The first `n`, and the rest.
    pub fn split_at(self, n: usize) -> (Self, Self) {
        (
            same_type!(self, v => &v[..n]),
            same_type!(self, v => &v[n..]),
        )
    }

    pub fn iter(self) -> impl Iterator<Item = Sample> + use<'a> {
        (0..self.len()).map(move |i| match self {
            Self::F32(v) => Sample::F32(v[i]),
            Self::F64(v) => Sample::F64(v[i]),
            Self::U64(v) => Sample::U64(v[i]),
            Self::I64(v) => Sample::I64(v[i]),
        })
    }
}

impl<'a> From<&'a [f32]> for Batch<'a> {
    fn from(v: &'a [f32]) -> Self {
        Self::F32(v)
    }
}

impl<'a> From<&'a [f64]> for Batch<'a> {
    fn from(v: &'a [f64]) -> Self {
        Self::F64(v)
    }
}

impl<'a> From<&'a [u64]> for Batch<'a> {
    fn from(v: &'a [u64]) -> Self {
        Self::U64(v)
    }
}

impl<'a> From<&'a [i64]> for Batch<'a> {
    fn from(v: &'a [i64]) -> Self {
        Self::I64(v)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub format: SourceFormat,
    /// File names read, without directories.
    pub files: Vec<String>,
    /// The source's tick rate, any exact ratio. One of its ticks lasts `m` axis ticks.
    pub timebase: Ratio,
    /// The axis tick where the source's tick 0 lies, before any channel's offset.
    pub origin: i64,
    /// Axis ticks the source was moved by to line it up with others.
    pub align: Option<i64>,
    /// How much the source's ticks were lengthened to line its clock up with others'; None is 1.
    pub stretch: Option<Ratio>,
    pub instrument: Option<String>,
    pub software: Option<String>,
    /// The source's own time at its tick 0 in seconds, where it has one (Saleae's `begin`).
    /// Scripts that work from the source map their times to ticks with it.
    pub begin_s: Option<f64>,
    /// The trigger's time in the source's own seconds, as `begin_s` is.
    pub trigger_s: Option<f64>,
    /// How the sample rate was come by, where the source doesn't record it.
    pub rate: Option<RateOrigin>,
    /// Anything else the source states about the capture.
    pub extra: BTreeMap<String, String>,
    /// What converted it, where a recording read back says: an encoder states its own only for a
    /// source that has none.
    pub converter: Option<String>,
    /// The title of the recording a merge took the source from.
    pub title: Option<String>,
    /// The metadata of the recording a merge took the source from.
    pub meta: BTreeMap<String, String>,
}

impl Source {
    /// A source of `format` ticking at `timebase`, its tick 0 at the axis's, that states
    /// nothing else.
    pub fn new(format: SourceFormat, timebase: Ratio) -> Self {
        Self {
            format,
            files: Vec::new(),
            timebase,
            origin: 0,
            align: None,
            stretch: None,
            instrument: None,
            software: None,
            begin_s: None,
            trigger_s: None,
            rate: None,
            extra: BTreeMap::new(),
            converter: None,
            title: None,
            meta: BTreeMap::new(),
        }
    }
}

/// The kind of capture a recording was converted from. It reads and writes as its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum SourceFormat {
    /// `saleae-binary-0`: Saleae Logic 2's binary export, version 0.
    SaleaeBinary0,
    /// `saleae-binary-1`: the same, version 1.
    SaleaeBinary1,
    /// `sigrok-sr`: a sigrok session file.
    SigrokSr,
    /// `vcd`: a value change dump.
    Vcd,
    /// A name this version doesn't know, as a newer converter may write.
    Other(String),
}

impl SourceFormat {
    pub fn as_str(&self) -> &str {
        match self {
            SourceFormat::SaleaeBinary0 => "saleae-binary-0",
            SourceFormat::SaleaeBinary1 => "saleae-binary-1",
            SourceFormat::SigrokSr => "sigrok-sr",
            SourceFormat::Vcd => "vcd",
            SourceFormat::Other(name) => name,
        }
    }
}

impl From<String> for SourceFormat {
    fn from(name: String) -> Self {
        match name.as_str() {
            "saleae-binary-0" => SourceFormat::SaleaeBinary0,
            "saleae-binary-1" => SourceFormat::SaleaeBinary1,
            "sigrok-sr" => SourceFormat::SigrokSr,
            "vcd" => SourceFormat::Vcd,
            _ => SourceFormat::Other(name),
        }
    }
}

impl From<SourceFormat> for String {
    fn from(format: SourceFormat) -> Self {
        match format {
            SourceFormat::Other(name) => name,
            known => known.as_str().to_owned(),
        }
    }
}

impl fmt::Display for SourceFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How the converter came by the sample rate, where the source doesn't record it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RateOrigin {
    /// The lowest rate on whose grid all the source's edges sit.
    Inferred,
    /// Given to the converter.
    Given,
}

impl fmt::Debug for Digital {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Digital")
            .field("initial", &self.initial)
            .field("end", &self.end)
            .field("count", &self.count)
            .field("gaps", &self.gaps)
            .finish()
    }
}

impl fmt::Debug for Analog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Analog")
            .field("unit", &self.unit)
            .field("first", &self.first)
            .field("phase", &self.phase)
            .field("period", &self.period)
            .field("count", &self.count)
            .field("breaks", &self.breaks)
            .field("lost_before", &self.lost_before)
            .field("lost_after", &self.lost_after)
            .field("significant", &self.significant)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ratio_reads_and_writes_as_two_positive_integers() {
        let r = Ratio::new(3, 2).unwrap();
        assert_eq!(serde_json::to_string(&r).unwrap(), "[3,2]");
        assert_eq!(serde_json::from_str::<Ratio>("[3,2]").unwrap(), r);
        for bad in ["[0,1]", "[1,0]", "[1]", "[1,2,3]"] {
            assert!(serde_json::from_str::<Ratio>(bad).is_err(), "{bad}");
        }
        assert_eq!(Ratio::new(1, 0), None);
    }

    #[test]
    fn a_source_format_reads_and_writes_as_its_name_and_keeps_one_it_does_not_know() {
        for name in [
            "saleae-binary-0",
            "saleae-binary-1",
            "sigrok-sr",
            "vcd",
            "logic-99",
        ] {
            let json = format!("\"{name}\"");
            let format: SourceFormat = serde_json::from_str(&json).unwrap();
            assert_eq!(serde_json::to_string(&format).unwrap(), json);
        }
        let read = |json| serde_json::from_str::<SourceFormat>(json).unwrap();
        assert_eq!(read("\"vcd\""), SourceFormat::Vcd);
        assert_eq!(read("\"logic-99\""), SourceFormat::Other("logic-99".into()));
    }
}
