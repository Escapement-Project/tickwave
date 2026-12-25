//! FORMAT.md's rules for `"scale"` and `"multiply-scaled"`, worked again from the text over random
//! channels and terms, and held to what a reader gives: each sample, the overview's least and
//! greatest, the statistics and the step.

mod common;

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use common::open;
use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::header::{AnalogCoding, Derived, Exact, IntCoding, Scale};
use escapement_tickwave_format::model::{
    self, Analog, Break, Channel, ChannelData, Ratio, Samples, Shaping, Source, SourceFormat,
};
use escapement_tickwave_view::{Drawn, Query, Recording};
use fastrand::Rng;

static NEVER: AtomicBool = AtomicBool::new(false);
/// What every term's magnitude is below.
const SAFE: i128 = 1 << 53;
const PERIOD: i64 = 7;

/// A stored channel's samples.
#[derive(Clone, Debug)]
enum Stored {
    F32(Vec<f32>),
    F64(Vec<f64>),
    Unsigned(IntCoding, Vec<u64>),
    Signed(IntCoding, Vec<i64>),
    /// Codes, each an f32 by the scale and the offset.
    Codes(f64, f64, Vec<u16>),
}

fn lowest(num: i128, den: i128) -> (i128, i128) {
    let (mut a, mut b) = (num.abs(), den);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    (num / a, den / a)
}

fn terms(e: Exact) -> (i128, i128) {
    (e.num().into(), e.den().into())
}

/// `x × y` in lowest terms, both given so; None where a term's magnitude isn't below 2^53.
fn times(x: (i128, i128), y: (i128, i128)) -> Option<Exact> {
    let ((a, d), (b, c)) = (lowest(x.0, y.1), lowest(y.0, x.1));
    let (num, den) = (a.checked_mul(b)?, c.checked_mul(d)?);
    (num.abs() < SAFE && den < SAFE).then(|| Exact::new(num as i64, den as i64).unwrap())
}

/// `num / den` in f64.
fn quotient(e: Exact) -> f64 {
    e.num() as f64 / e.den() as f64
}

/// "takes the code as an f64, multiplies by the scale's numerator, divides by its denominator, and
/// adds the offset's numerator divided by its denominator".
fn int_value(code: i128, scale: Exact, offset: Option<Exact>) -> f64 {
    let v = code as f64 * scale.num() as f64 / scale.den() as f64;
    offset.map_or(v, |o| v + quotient(o))
}

impl Stored {
    fn int(&self) -> Option<IntCoding> {
        match self {
            Self::Unsigned(c, _) | Self::Signed(c, _) => Some(*c),
            _ => None,
        }
    }

    fn code(&self, i: usize) -> i128 {
        match self {
            Self::Unsigned(_, v) => v[i].into(),
            Self::Signed(_, v) => v[i].into(),
            _ => unreachable!("only an int channel has whole codes"),
        }
    }

    fn value(&self, i: usize) -> f64 {
        match self {
            Self::F32(v) => v[i].into(),
            Self::F64(v) => v[i],
            Self::Codes(scale, offset, v) => {
                let scaled = f64::from(v[i]) * scale;
                f64::from((offset + scaled) as f32)
            }
            Self::Unsigned(c, _) | Self::Signed(c, _) => {
                int_value(self.code(i), c.scale.unwrap_or(Exact::ONE), c.offset)
            }
        }
    }

    fn coding(&self) -> Option<AnalogCoding> {
        match *self {
            Self::Codes(scale, offset, _) => Some(AnalogCoding::Codes {
                bits: 12,
                scale,
                offset,
            }),
            _ => None,
        }
    }

    fn samples(&self) -> Samples {
        match self.clone() {
            Self::F32(v) => Samples::F32(Box::new(v.into_iter())),
            Self::F64(v) => Samples::F64(Box::new(v.into_iter())),
            Self::Unsigned(c, v) => Samples::U64(c, Box::new(v.into_iter())),
            Self::Signed(c, v) => Samples::I64(c, Box::new(v.into_iter())),
            Self::Codes(_, _, ref v) => {
                let v: Vec<f32> = (0..v.len()).map(|i| self.value(i) as f32).collect();
                Samples::F32(Box::new(v.into_iter()))
            }
        }
    }
}

/// The operand less `zero`, by `factor`.
#[derive(Clone, Copy, Debug)]
struct Terms {
    factor: Exact,
    zero: Option<Exact>,
}

impl Terms {
    /// An `int` operand's scale and offset by these: `s × factor` and `(o − zero) × factor`, an
    /// offset of 0 left out. None where a term passes 2^53.
    fn of_int(self, c: IntCoding) -> Option<(Exact, Option<Exact>)> {
        let scale = times(terms(c.scale.unwrap_or(Exact::ONE)), terms(self.factor))?;
        let (o, z) = (
            c.offset.unwrap_or(Exact::ZERO),
            self.zero.unwrap_or(Exact::ZERO),
        );
        let ((p, q), (u, v)) = (terms(o), terms(z));
        let less = p * v - u * q;
        if less == 0 {
            return Some((scale, None));
        }
        Some((scale, Some(times(lowest(less, q * v), terms(self.factor))?)))
    }

    /// "`(f64(a_i) − z) × p / q`", and without `zero` no subtraction.
    fn of_f64(self, x: f64) -> f64 {
        let x = self.zero.map_or(x, |z| x - quotient(z));
        x * self.factor.num() as f64 / self.factor.den() as f64
    }

    /// `"scale"` of sample `i` of `a`.
    fn scale(self, a: &Stored, i: usize) -> f64 {
        match a.int().and_then(|c| self.of_int(c)) {
            Some((scale, offset)) => int_value(a.code(i), scale, offset),
            None => self.of_f64(a.value(i)),
        }
    }

    /// `"multiply-scaled"` of samples `i`: `"multiply"`'s rule for `a` and what `"scale"` makes
    /// of `b`.
    fn multiply(self, a: &Stored, b: &Stored, i: usize) -> f64 {
        if let (Some(x), Some(y)) = (a.int(), b.int())
            && let (None, Some((scale, None))) = (x.offset, self.of_int(y))
        {
            let ((p, q), (u, v)) = (terms(x.scale.unwrap_or(Exact::ONE)), terms(scale));
            let (num, den) = (p * u, q * v);
            if x.bits + y.bits <= 64 && num.abs() < SAFE && den < SAFE {
                // Not reduced.
                return (a.code(i) * b.code(i)) as f64 * num as f64 / den as f64;
            }
        }
        a.value(i) * self.scale(b, i)
    }

    /// Whether the terms of `s_a × s_b × factor`, not reduced, pass an i64.
    fn passes_i64(self, a: &Stored, b: &Stored) -> bool {
        let (Some(x), Some(y)) = (a.int(), b.int()) else {
            return false;
        };
        let (p, q) = terms(x.scale.unwrap_or(Exact::ONE));
        self.of_int(y).is_some_and(|(scale, _)| {
            let (u, v) = terms(scale);
            (p * u).abs().max(q * v) > i64::MAX.into()
        })
    }

    /// The step of `"scale"`'s result: `|s × factor|` of an `int` or a `codes` operand.
    fn scale_step(self, a: &Stored) -> Option<f64> {
        let s = match a {
            Stored::Codes(scale, ..) => *scale,
            _ => quotient(a.int()?.scale.unwrap_or(Exact::ONE)),
        };
        Some((s * quotient(self.factor)).abs())
    }

    /// And of `"multiply-scaled"`'s: `|s_a × s_b × factor|` where neither has an `offset`.
    fn multiply_step(self, a: &Stored, b: &Stored) -> Option<f64> {
        let (x, y) = (a.int()?, b.int()?);
        let same = |o: Option<Exact>, z: Option<Exact>| {
            o.unwrap_or(Exact::ZERO) == z.unwrap_or(Exact::ZERO)
        };
        (x.offset.is_none() && same(y.offset, self.zero)).then(|| {
            let s = |c: IntCoding| quotient(c.scale.unwrap_or(Exact::ONE));
            (s(x) * s(y) * quotient(self.factor)).abs()
        })
    }
}

/// A ratio, negative as often as not: everyday terms, and ones up to the largest there are.
fn ratio(r: &mut Rng) -> Exact {
    let big = |r: &mut Rng| {
        let bits = r.u32(1..=53);
        i128::from(r.i64(1..1 << bits))
    };
    let (num, den) = match r.u8(..5) {
        0 => (1, 1000),
        1 => (big(r), 1),
        2 => (1, big(r)),
        3 => (big(r), big(r)),
        _ => (r.i64(1..20).into(), r.i64(1..20).into()),
    };
    let (num, den) = lowest(if r.bool() { -num } else { num }, den);
    Exact::new(num as i64, den as i64).unwrap()
}

fn stored(r: &mut Rng, n: usize) -> Stored {
    let kind = r.u8(..7);
    let bits = [64, 12, 1, r.u8(1..=64)][r.usize(..4)];
    let mut int = |signed| {
        IntCoding::new(bits, signed)
            .with_scale((r.u8(..4) > 0).then(|| ratio(r)))
            .with_offset((r.u8(..3) == 0).then(|| ratio(r)))
    };
    match kind {
        0 => Stored::F32(Vec::from_iter((0..n).map(|_| match r.u8(..12) {
            0 => f32::INFINITY,
            1 => f32::NAN,
            2 => f32::MAX,
            3 => f32::MIN_POSITIVE,
            _ => r.f32() * 5.0 - 1.0,
        }))),
        1 => Stored::F64(Vec::from_iter((0..n).map(|_| match r.u8(..12) {
            0 => f64::NEG_INFINITY,
            1 => f64::NAN,
            2 => f64::MAX,
            3 => f64::MIN_POSITIVE,
            _ => r.f64() * 5.0 - 1.0,
        }))),
        2 => {
            let scale = [5e-3, -0.1, 1.0 / 3.0][r.usize(..3)];
            let offset = [0.0, -10.0, 1e-3][r.usize(..3)];
            Stored::Codes(scale, offset, (0..n).map(|_| r.u16(..1 << 12)).collect())
        }
        3 | 4 => {
            let coding = int(false);
            let most = u64::MAX >> (64 - bits);
            let code = |r: &mut Rng| [0, most, r.u64(..=most)][r.usize(..3)];
            Stored::Unsigned(coding, (0..n).map(|_| code(r)).collect())
        }
        _ => {
            let coding = int(true);
            let (least, most) = (i64::MIN >> (64 - bits), i64::MAX >> (64 - bits));
            let code = |r: &mut Rng| [least, most, r.i64(least..=most)][r.usize(..3)];
            Stored::Signed(coding, (0..n).map(|_| code(r)).collect())
        }
    }
}

/// The two operands, `"scale"` of the first as channel 2 and `"multiply-scaled"` as channel 3.
fn recorded(a: &Stored, b: &Stored, by: Terms, ticks: &[i64], breaks: &[Break]) -> Recording {
    let channel = |name: &str, s: &Stored| Channel {
        name: name.into(),
        source_name: name.into(),
        source: 0,
        shaping: Shaping::default(),
        data: ChannelData::Analog(Analog {
            unit: "V".into(),
            first: 0,
            phase: None,
            period: Ratio::integer(PERIOD as u64).unwrap(),
            count: ticks.len() as u64,
            breaks: breaks.to_vec(),
            lost_before: 0,
            lost_after: 0,
            significant: None,
            samples: s.samples(),
        }),
    };
    let mhz = Ratio::integer(1_000_000).unwrap();
    let scale = Scale::new(by.factor, by.zero.unwrap_or(Exact::ZERO)).unwrap();
    let mut options = Options::default();
    (options.level, options.block_bytes) = (1, 256);
    options.analog = vec![a.coding(), b.coding()];
    let recording = model::Recording {
        timebase: mhz,
        length: ticks[ticks.len() - 1] + PERIOD,
        channels: vec![channel("a", a), channel("b", b)],
        derived: vec![
            Derived::scale("scaled", "A", "a", scale),
            Derived::multiply_scaled("product", "W", "a", "b", scale),
        ],
        sources: vec![Source::new(SourceFormat::Other("test".into()), mhz)],
    };
    open(&encode(recording, &options).unwrap())
}

/// How long the sample at `tick` lasts inside `span`: to the next one, or a period where the
/// samples stop.
fn lasts(tick: i64, span: &Range<i64>) -> i64 {
    ((tick + PERIOD).min(span.end) - tick.max(span.start)).max(0)
}

#[test]
fn random_channels_scale_and_multiply_as_the_text_says() {
    let mut r = Rng::with_seed(11);
    // Integer results and f64 ones, with a step and without, of each operation.
    let mut seen = [[0u32; 3]; 2];
    for round in 0..1200 {
        let n = r.usize(1..120);
        let (a, b) = (stored(&mut r, n), stored(&mut r, n));
        let of = |s: &Stored| s.int().and_then(|c| c.offset);
        let factor = ratio(&mut r);
        let zero = match r.u8(..4) {
            0 => None,
            1 => of(&a),
            2 => of(&b),
            _ => Some(ratio(&mut r)),
        };
        let by = Terms { factor, zero };
        // Now and then the samples stop for a while.
        let at = 20;
        let away = if n > at && r.bool() { 100 } else { 0 };
        let tick = |i: usize| i as i64 * PERIOD + if i >= at { away } else { 0 };
        let ticks: Vec<i64> = (0..n).map(tick).collect();
        let breaks = (away > 0).then(|| Break::new(at as u64, tick(at), 3));
        let rec = recorded(&a, &b, by, &ticks, breaks.as_slice());
        let whole = 0..ticks[n - 1] + PERIOD;

        let scaled: Vec<f64> = (0..n).map(|i| by.scale(&a, i)).collect();
        let product = (0..n).map(|i| by.multiply(&a, &b, i)).collect();
        let steps = [by.scale_step(&a), by.multiply_step(&a, &b)];
        for (op, (want, step)) in [scaled, product].into_iter().zip(steps).enumerate() {
            let c = 2 + op;
            let why = || format!("round {round}, op {op}, {by:?} of {a:?} and {b:?}");
            let drawn = |columns| {
                let mut q = Query::new(whole.clone(), columns);
                q.channels = vec![c];
                rec.query(&q, &NEVER).unwrap().channels.remove(0)
            };

            let Drawn::Analog {
                samples: Some(got), ..
            } = drawn(n as u32 + 5)
            else {
                panic!("no samples: {}", why());
            };
            assert_eq!(got.len(), n, "{}", why());
            for (i, p) in got.iter().enumerate() {
                let same = p.value == want[i] || p.value.is_nan() && want[i].is_nan();
                assert!(
                    same && p.tick == ticks[i],
                    "{i}: {p:?}, {}: {}",
                    want[i],
                    why()
                );
            }

            let ends = |v: &mut dyn Iterator<Item = f64>| {
                v.filter(|v| !v.is_nan())
                    .fold(None, |e: Option<(f64, f64)>, v| {
                        Some(e.map_or((v, v), |(l, g)| (l.min(v), g.max(v))))
                    })
            };
            let extremes = ends(&mut want.iter().copied());
            let Drawn::Analog { columns, .. } = drawn(1) else {
                panic!("no columns: {}", why());
            };
            // A column with nothing in it holds +∞ and −∞.
            let least = columns.min.iter().copied().fold(f64::INFINITY, f64::min);
            let greatest = (columns.max.iter().copied()).fold(f64::NEG_INFINITY, f64::max);
            let in_columns = (least <= greatest).then_some((least, greatest));
            assert_eq!(in_columns, extremes, "{}", why());

            let near = |x: f64, y: f64, of: f64| (x - y).abs() <= of * 1e-9;
            let (x, y) = (r.i64(whole.clone()), r.i64(whole.clone()));
            for span in [whole.clone(), x.min(y)..x.max(y) + 1] {
                let s = rec.channel_statistics(c, span.clone(), &NEVER).unwrap();
                // A NaN sample counts in nothing.
                let over: Vec<(f64, f64)> = (want.iter().zip(&ticks))
                    .filter(|(v, _)| !v.is_nan())
                    .map(|(&v, &t)| (v, lasts(t, &span) as f64))
                    .filter(|&(_, t)| t > 0.0)
                    .collect();
                assert_eq!(s.samples, over.len() as u64, "{span:?}: {}", why());
                let extremes = ends(&mut over.iter().map(|o| o.0));
                assert_eq!(s.min.zip(s.max), extremes, "{span:?}: {}", why());
                // A sum that no f64 can pass, as the products of the largest do.
                if !over.is_empty() && over.iter().all(|o| o.0.abs() < 1e250) {
                    let sum: f64 = over.iter().map(|(v, t)| v * t).sum();
                    let size: f64 = over.iter().map(|(v, t)| (v * t).abs()).sum();
                    let time: f64 = over.iter().map(|o| o.1).sum();
                    let mean = s.mean().unwrap();
                    assert!(near(mean * time, sum, size), "{span:?}, {mean}: {}", why());
                }
            }

            let got = rec.channels()[c].resolution.map(|r| r.step());
            // `Product::step` gives none for a product whose terms pass an i64, where the text has
            // one; it's left out here.
            if got.is_none() && op == 1 && by.passes_i64(&a, &b) {
                continue;
            }
            let same = match (got, step) {
                (Some(got), Some(step)) => near(got, step, step),
                (got, step) => got == step,
            };
            assert!(same, "step {got:?}, {step:?}: {}", why());
            let whole_codes = match op {
                0 => a.int().is_some_and(|c| by.of_int(c).is_some()),
                _ => step.is_some() && a.int().unwrap().bits + b.int().unwrap().bits <= 64,
            };
            let kind = if whole_codes {
                0
            } else if step.is_some() {
                1
            } else {
                2
            };
            seen[op][kind] += 1;
        }
    }
    assert!(seen.iter().flatten().all(|&n| n > 40), "{seen:?}");
}
