//! Analog samples as blocks store them, and derived channels' products: the rules every writer
//! and reader here share, so a value, a code's bytes and a product come out the same everywhere.

use crate::header::{AnalogCoding, Derived, Exact, IntCoding, Op, Scale, Stored, code_value};
use crate::model::{Batch, Sample};

/// A block's samples of one analog channel, in the type it stores: f32 values for an `f32` or a
/// `codes` channel, f64 values, or an `int` channel's codes.
#[derive(Clone, Debug, PartialEq)]
pub enum Values {
    F32(Vec<f32>),
    F64(Vec<f64>),
    U64(Vec<u64>),
    I64(Vec<i64>),
}

impl Values {
    pub fn len(&self) -> usize {
        self.as_batch().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, i: usize) -> Option<Sample> {
        Some(match self {
            Self::F32(v) => Sample::F32(*v.get(i)?),
            Self::F64(v) => Sample::F64(*v.get(i)?),
            Self::U64(v) => Sample::U64(*v.get(i)?),
            Self::I64(v) => Sample::I64(*v.get(i)?),
        })
    }

    pub fn iter(&self) -> impl Iterator<Item = Sample> + '_ {
        self.as_batch().iter()
    }

    pub fn as_batch(&self) -> Batch<'_> {
        match self {
            Self::F32(v) => Batch::F32(v),
            Self::F64(v) => Batch::F64(v),
            Self::U64(v) => Batch::U64(v),
            Self::I64(v) => Batch::I64(v),
        }
    }

    /// The f32 values of an `f32` or `codes` channel; None for any other.
    pub fn as_f32(&self) -> Option<&[f32]> {
        match self {
            Self::F32(v) => Some(v),
            _ => None,
        }
    }

    /// `more`'s values after these; false, and these as they were, where it holds another type.
    pub fn append(&mut self, more: Values) -> bool {
        match (self, more) {
            (Self::F32(v), Self::F32(m)) => v.extend(m),
            (Self::F64(v), Self::F64(m)) => v.extend(m),
            (Self::U64(v), Self::U64(m)) => v.extend(m),
            (Self::I64(v), Self::I64(m)) => v.extend(m),
            _ => return false,
        }
        true
    }
}

/// A sample's value in f64 under `coding`: the f32 or f64 itself, or an `int` code through
/// `IntCoding::value`.
#[inline]
pub fn value_f64(sample: Sample, coding: AnalogCoding) -> f64 {
    match (sample, coding) {
        (Sample::F32(v), _) => f64::from(v),
        (Sample::F64(v), _) => v,
        (Sample::U64(c), AnalogCoding::Int(int)) => int.value(i128::from(c)),
        (Sample::I64(c), AnalogCoding::Int(int)) => int.value(i128::from(c)),
        (Sample::U64(c), _) => c as f64,
        (Sample::I64(c), _) => c as f64,
    }
}

/// Why a sample doesn't fit its channel's coding.
#[inline]
pub fn misfit(sample: Sample, coding: AnalogCoding) -> Option<String> {
    match (sample, coding) {
        (Sample::F32(_), AnalogCoding::F32 | AnalogCoding::Codes { .. })
        | (Sample::F64(_), AnalogCoding::F64) => None,
        (Sample::U64(c), AnalogCoding::Int(int)) if !int.signed => {
            (!int.holds(i128::from(c))).then(|| format!("code {c} is wider than {} bits", int.bits))
        }
        (Sample::I64(c), AnalogCoding::Int(int)) if int.signed => (!int.holds(i128::from(c)))
            .then(|| format!("code {c} lies outside {} signed bits", int.bits)),
        (s, coding) => Some(format!(
            "a{} {} sample for a channel stored as {}",
            if matches!(s, Sample::I64(_)) { "n" } else { "" },
            s.type_name(),
            coding_name(coding)
        )),
    }
}

/// A coding's name, for a message.
pub fn coding_name(coding: AnalogCoding) -> String {
    match coding {
        AnalogCoding::F32 => "f32".into(),
        AnalogCoding::F64 => "f64".into(),
        AnalogCoding::Int(int) => format!(
            "{} {}-bit int",
            if int.signed { "signed" } else { "unsigned" },
            int.bits
        ),
        AnalogCoding::Codes { bits, .. } => format!("{bits}-bit codes"),
    }
}

/// Appends a sample's bytes to a section being built: an f32 or f64 whole, a code as its
/// `ceil(bits / 8)` low bytes, little-endian, in two's complement. `to_planes` then splits
/// the codes into byte planes. `code` is the `codes` channel's code for an f32 sample.
#[inline]
pub fn put(section: &mut Vec<u8>, sample: Sample, coding: AnalogCoding, code: Option<u16>) {
    match (sample, coding) {
        (Sample::F32(_), AnalogCoding::Codes { .. }) => {
            let code = code.expect("a codes channel's sample comes with its code");
            section.extend_from_slice(&code.to_le_bytes()[..coding.sample_len()]);
        }
        (Sample::F32(v), _) => section.extend_from_slice(&v.to_le_bytes()),
        (Sample::F64(v), _) => section.extend_from_slice(&v.to_le_bytes()),
        (Sample::U64(c), _) => section.extend_from_slice(&c.to_le_bytes()[..coding.sample_len()]),
        (Sample::I64(c), _) => section.extend_from_slice(&c.to_le_bytes()[..coding.sample_len()]),
    }
}

/// The code for `value` under a `codes` coding below `limit`, and whether it reproduces it exactly.
#[inline]
fn code_at(value: f32, (scale, offset): (f64, f64), limit: f64) -> (u16, bool) {
    let x = (f64::from(value) - offset) / scale;
    let code = (x + 0.5) as i32 as u16;
    let same = code_value(code, scale, offset).to_bits() == value.to_bits();
    (code, (x > -0.5) & (x < limit - 0.5) & same)
}

/// The code for `value` under `coding`, if one reproduces it exactly.
pub fn code_of(value: f32, coding: AnalogCoding) -> Option<u16> {
    let AnalogCoding::Codes {
        bits,
        scale,
        offset,
    } = coding
    else {
        return None;
    };
    let (code, exact) = code_at(value, (scale, offset), f64::from(1u32 << bits));
    exact.then_some(code)
}

/// `$f` for codes of `$width` bytes each, 1 to 8, compiled for each width.
macro_rules! by_width {
    ($width:expr, $f:ident($($arg:expr),*)) => {
        match $width {
            1 => $f::<1>($($arg),*),
            2 => $f::<2>($($arg),*),
            3 => $f::<3>($($arg),*),
            4 => $f::<4>($($arg),*),
            5 => $f::<5>($($arg),*),
            6 => $f::<6>($($arg),*),
            7 => $f::<7>($($arg),*),
            _ => $f::<8>($($arg),*),
        }
    };
}

/// The low `W` bytes of each of `codes`.
fn put_low<const W: usize>(section: &mut Vec<u8>, codes: impl ExactSizeIterator<Item = u64>) {
    let from = section.len();
    section.resize(from + W * codes.len(), 0);
    for (at, code) in section[from..].as_chunks_mut::<W>().0.iter_mut().zip(codes) {
        at.copy_from_slice(&code.to_le_bytes()[..W]);
    }
}

/// The codes `put_low` put, the bytes above their `W` zero.
fn low<const W: usize>(bytes: &[u8]) -> Vec<u64> {
    let code = |b: &[u8; W]| {
        let mut whole = [0; 8];
        whole[..W].copy_from_slice(b);
        u64::from_le_bytes(whole)
    };
    bytes.as_chunks::<W>().0.iter().map(code).collect()
}

/// Each of `samples`' bytes together: a float whole, a code's `width` low bytes.
pub(crate) fn put_bytes(out: &mut Vec<u8>, samples: Batch<'_>, width: usize) {
    match samples {
        Batch::F32(v) => out.extend(v.iter().flat_map(|v| v.to_le_bytes())),
        Batch::F64(v) => out.extend(v.iter().flat_map(|v| v.to_le_bytes())),
        Batch::U64(v) => by_width!(width, put_low(out, v.iter().copied())),
        Batch::I64(v) => by_width!(width, put_low(out, v.iter().map(|&c| c as u64))),
    }
}

/// The samples `put_bytes` put, `width` bytes each.
pub(crate) fn from_bytes(bytes: &[u8], stored: Stored, width: usize) -> Values {
    match stored {
        Stored::F32 => Values::F32(
            low::<4>(bytes)
                .iter()
                .map(|&b| f32::from_bits(b as u32))
                .collect(),
        ),
        Stored::F64 => Values::F64(low::<8>(bytes).iter().map(|&b| f64::from_bits(b)).collect()),
        Stored::U64 => Values::U64(by_width!(width, low(bytes))),
        Stored::I64 => {
            let spare = 64 - 8 * width as u32;
            let codes = by_width!(width, low(bytes));
            Values::I64(
                codes
                    .iter()
                    .map(|&c| ((c << spare) as i64) >> spare)
                    .collect(),
            )
        }
    }
}

/// `put` for each of `samples`: false, and the section as it was, where `misfit` or `code_of`
/// refuses one of them.
pub fn put_batch(section: &mut Vec<u8>, samples: Batch<'_>, coding: AnalogCoding) -> bool {
    let fit = match (samples, coding) {
        (
            Batch::F32(v),
            AnalogCoding::Codes {
                bits,
                scale,
                offset,
            },
        ) => {
            let from = section.len();
            let limit = f64::from(1u32 << bits);
            // A few at a time, their codes apart from their bytes: the compiler vectorises both.
            let mut codes = [0; 64];
            for some in v.chunks(codes.len()) {
                let mut fit = true;
                for (code, &v) in codes.iter_mut().zip(some) {
                    let exact;
                    (*code, exact) = code_at(v, (scale, offset), limit);
                    fit &= exact;
                }
                if !fit {
                    section.truncate(from);
                    return false;
                }
                let codes = codes[..some.len()].iter().map(|&c| u64::from(c));
                by_width!(coding.sample_len(), put_low(section, codes));
            }
            return true;
        }
        (Batch::F32(_), AnalogCoding::F32) | (Batch::F64(_), AnalogCoding::F64) => true,
        (Batch::U64(v), AnalogCoding::Int(int)) if !int.signed => {
            int.holds(i128::from(v.iter().fold(0, |all, &c| all | c)))
        }
        // A negative code's bits turned over: a code fits where that does.
        (Batch::I64(v), AnalogCoding::Int(int)) if int.signed => int.holds(i128::from(
            v.iter().fold(0, |all, &c| all | (c ^ (c >> 63))),
        )),
        _ => false,
    };
    if fit {
        put_bytes(section, samples, coding.sample_len());
    }
    fit
}

/// A section of codes, each `width` bytes together, as byte planes: every code's lowest byte,
/// then every code's next, and so on.
pub fn to_planes(section: &[u8], width: usize, out: &mut Vec<u8>) {
    fn planes<const W: usize>(section: &[u8], out: &mut Vec<u8>) {
        for plane in 0..W {
            out.extend(section.as_chunks::<W>().0.iter().map(|code| code[plane]));
        }
    }
    by_width!(width, planes(section, out));
}

/// An empty list with room for `n` items, or an error starting with `error::CANT_HOLD` where
/// the reader can't allocate it.
fn room<T>(n: usize) -> Result<Vec<T>, String> {
    let mut v = Vec::new();
    v.try_reserve_exact(n)
        .map_err(|_| format!("{} {n} samples", crate::error::CANT_HOLD))?;
    Ok(v)
}

/// The codes in `count` codes' byte planes of `width` bytes each, at most 8, as u64s, each code's
/// bytes in place and the bytes above them zero.
fn from_planes(
    section: &[u8],
    count: usize,
    width: usize,
    from: usize,
) -> Result<Vec<u64>, String> {
    // The codes taken together: enough that the compiler vectorises the loops over them, which it
    // doesn't where it can unroll them, and few enough that they stay in the nearest cache.
    const RUN: usize = 128;
    let mut codes = room(count - from)?;
    // The planes two by two, each pair the codes' next 16 bits. A pair past `width` stays 0.
    let mut pairs = [[0u16; RUN]; 4];
    for at in (from..count).step_by(RUN) {
        let n = (count - at).min(RUN);
        for (p, pair) in pairs[..width.div_ceil(2)].iter_mut().enumerate() {
            let plane = |p: usize| &section[p * count + at..][..n];
            let low = plane(2 * p);
            if 2 * p + 1 < width {
                for ((c, &l), &h) in pair.iter_mut().zip(low).zip(plane(2 * p + 1)) {
                    *c = u16::from_le_bytes([l, h]);
                }
            } else {
                for (c, &l) in pair.iter_mut().zip(low) {
                    *c = u16::from(l);
                }
            }
        }
        let [a, b, c, d] = &pairs;
        let low = a[..n]
            .iter()
            .zip(b)
            .map(|(&a, &b)| u32::from(a) | u32::from(b) << 16);
        match width {
            ..=2 => codes.extend(a[..n].iter().map(|&a| u64::from(a))),
            3..=4 => codes.extend(low.map(u64::from)),
            _ => codes.extend(low.zip(c).zip(d).map(|((low, &c), &d)| {
                u64::from(low) | u64::from(u32::from(c) | u32::from(d) << 16) << 32
            })),
        }
    }
    Ok(codes)
}

/// An analog section's `count` samples in `coding`. A code outside its coding's range is
/// refused. Where the reader can't allocate the samples, the error starts with
/// `error::CANT_HOLD`.
pub fn decode(section: &[u8], count: usize, coding: AnalogCoding) -> Result<Values, String> {
    decode_from(section, count, coding, 0)
}

/// `decode`'s samples from the `from`th on.
pub fn decode_from(
    section: &[u8],
    count: usize,
    coding: AnalogCoding,
    from: usize,
) -> Result<Values, String> {
    if count.checked_mul(coding.sample_len()) != Some(section.len()) {
        return Err("the section does not hold its samples".into());
    }
    if from > count {
        return Err(format!("sample {from} of {count}"));
    }
    Ok(match coding {
        AnalogCoding::F32 => {
            let mut v = room(count - from)?;
            v.extend(
                section[4 * from..]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&b| f32::from_le_bytes(b)),
            );
            Values::F32(v)
        }
        AnalogCoding::F64 => {
            let mut v = room(count - from)?;
            v.extend(
                section[8 * from..]
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|&b| f64::from_le_bytes(b)),
            );
            Values::F64(v)
        }
        AnalogCoding::Codes {
            bits,
            scale,
            offset,
        } => {
            let codes = from_planes(section, count, coding.sample_len(), from)?;
            // One OR over every code, apart from the conversion, so both loops stay vectorised.
            let all = codes.iter().fold(0, |a, &c| a | c);
            if all >> bits != 0 {
                let wide = codes.iter().find(|&&c| c >> bits != 0).unwrap_or(&0);
                return Err(format!("code {wide} is wider than {bits} bits"));
            }
            Values::F32(
                codes
                    .iter()
                    .map(|&c| code_value(c as u16, scale, offset))
                    .collect(),
            )
        }
        AnalogCoding::Int(int) => whole_numbers(section, count, int, from)?,
    })
}

/// `decode_from` where the samples are whole numbers.
fn whole_numbers(
    section: &[u8],
    count: usize,
    int: IntCoding,
    from: usize,
) -> Result<Values, String> {
    let width = int.planes();
    let codes = from_planes(section, count, width, from)?;
    if int.signed {
        // Sign-extended from the top stored bit, then held to the coding's bits.
        let spare = 64 - 8 * width as u32;
        let codes: Vec<i64> = codes
            .into_iter()
            .map(|c| ((c << spare) as i64) >> spare)
            .collect();
        // A code its bits hold has the sign bit's value in every bit above them, so
        // with a negative one's bits turned over none is set from the top bit up.
        let all = codes.iter().fold(0, |a, &c| a | (c ^ (c >> 63)));
        if all >> (int.bits - 1) != 0
            && let Some(c) = codes.iter().find(|&&c| !int.holds(i128::from(c)))
        {
            return Err(format!("code {c} lies outside {} signed bits", int.bits));
        }
        Ok(Values::I64(codes))
    } else {
        let all = codes.iter().fold(0, |a, &c| a | c);
        if all.checked_shr(u32::from(int.bits)).unwrap_or(0) != 0
            && let Some(c) = codes.iter().find(|&&c| !int.holds(i128::from(c)))
        {
            return Err(format!("code {c} is wider than {} bits", int.bits));
        }
        Ok(Values::U64(codes))
    }
}

/// How a derived channel's samples follow from its operands' (FORMAT.md, "Derived channels"):
/// a product, a difference or a scaled channel, as integer codes where the rule allows and as f64
/// otherwise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Product {
    /// The integer product of two `int` channels' codes, neither with an offset, their bits
    /// summing to at most 64, and their scales' numerators' product and denominators' product
    /// each of a magnitude below 2^53: signed if either is. Its scale is the numerators' product
    /// over the denominators', each exact in f64. Its codes are `bits` wide, the operands'
    /// summed.
    Int {
        signed: bool,
        bits: u8,
        num: f64,
        den: f64,
    },
    /// `f64(a) × f64(b)`, rounded once.
    F64 { a: AnalogCoding, b: AnalogCoding },
    /// The difference of two `int` channels as a signed code, `ka × a − kb × b`, `bits` wide,
    /// whose value is `code × num / den + onum / oden`: `num / den` the greatest common divisor
    /// of the operands' scales, and `onum / oden` their offsets' difference, each term of a
    /// magnitude below 2^53.
    Difference {
        ka: i128,
        kb: i128,
        bits: u8,
        num: f64,
        den: f64,
        onum: f64,
        oden: f64,
    },
    /// `f64(a) − f64(b)`, rounded once.
    F64Difference { a: AnalogCoding, b: AnalogCoding },
    /// An `int` channel's own codes, under another scale and offset.
    Scaled(IntCoding),
    /// `f64(a)` through `by`.
    F64Scaled { a: AnalogCoding, by: Scale },
    /// `f64(a)` times `f64(b)` through `by`, the product rounded once.
    F64ByScaled {
        a: AnalogCoding,
        b: AnalogCoding,
        by: Scale,
    },
}

fn gcd128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// The least and greatest code an `int` coding allows.
fn code_range(c: IntCoding) -> (i128, i128) {
    let bits = u32::from(c.bits);
    if c.signed {
        let half = 1i128 << (bits - 1);
        (-half, half - 1)
    } else {
        (0, (1i128 << bits) - 1)
    }
}

/// The least and greatest of `k × c` for `c` in `lo..=hi`; None where it passes 128 bits.
fn scaled_range(k: i128, (lo, hi): (i128, i128)) -> Option<(i128, i128)> {
    let (a, b) = (k.checked_mul(lo)?, k.checked_mul(hi)?);
    Some((a.min(b), a.max(b)))
}

/// The difference rule's terms for two `int` codings (FORMAT.md, "Derived channels").
struct Terms {
    /// `s`, the greatest common divisor of the scales, `snum / sden` in lowest terms.
    snum: i128,
    sden: i128,
    /// Each scale over `s`, whole numbers.
    ka: i128,
    kb: i128,
    /// The offsets' difference, `onum / oden` in lowest terms.
    onum: i128,
    oden: i128,
}

fn difference_terms(x: IntCoding, y: IntCoding) -> Terms {
    let (sx, sy) = (x.scale(), y.scale());
    let (p, q) = (i128::from(sx.num()), i128::from(sx.den()));
    let (u, v) = (i128::from(sy.num()), i128::from(sy.den()));
    // s = gcd(|p| v, |u| q) / (q v): every term is below 2^53, so each product is below 2^106.
    let g = gcd128(p.unsigned_abs() * v as u128, u.unsigned_abs() * q as u128);
    let qv = (q * v) as u128;
    let g2 = gcd128(g, qv);
    let (oa, ob) = (x.offset(), y.offset());
    let (oan, oad) = (i128::from(oa.num()), i128::from(oa.den()));
    let (obn, obd) = (i128::from(ob.num()), i128::from(ob.den()));
    let on = oan * obd - obn * oad;
    let od = oad * obd;
    let og = gcd128(on.unsigned_abs(), od as u128).max(1) as i128;
    Terms {
        snum: (g / g2) as i128,
        sden: (qv / g2) as i128,
        ka: p * v / g as i128,
        kb: u * q / g as i128,
        onum: on / og,
        oden: od / og,
    }
}

/// The fewest bits of a signed code that hold every one of `lo..=hi`.
fn signed_bits(lo: i128, hi: i128) -> u32 {
    (1..=128)
        .find(|&b| {
            let half = 1i128.checked_shl(b - 1).unwrap_or(i128::MAX);
            b == 128 || (lo >= -half && hi < half)
        })
        .unwrap_or(128)
}

impl Product {
    /// The rule of `derived` on operands coded `a` and `b`; None for one this version can't
    /// compute.
    pub fn rule(derived: &Derived, a: AnalogCoding, b: AnalogCoding) -> Option<Self> {
        let scaled = |c: AnalogCoding, by: Scale| match c {
            AnalogCoding::Int(int) => by.of_codes(int),
            _ => None,
        };
        Some(match derived.op {
            Op::Multiply if derived.params.is_empty() => Self::of(a, b),
            Op::Subtract => Self::difference(a, b),
            Op::Scale => {
                let by = derived.terms()?;
                scaled(a, by).map_or(Self::F64Scaled { a, by }, Self::Scaled)
            }
            Op::Multiply => {
                let by = derived.terms()?;
                scaled(b, by).map_or(Self::F64ByScaled { a, b, by }, |int| {
                    Self::of(a, AnalogCoding::Int(int))
                })
            }
            Op::Other(_) => return None,
        })
    }

    /// The difference rule for operands coded `a` and `b` (FORMAT.md, "Derived channels").
    pub fn difference(a: AnalogCoding, b: AnalogCoding) -> Self {
        let f64_rule = Self::F64Difference { a, b };
        let (AnalogCoding::Int(x), AnalogCoding::Int(y)) = (a, b) else {
            return f64_rule;
        };
        let Terms {
            snum,
            sden,
            ka,
            kb,
            onum,
            oden,
        } = difference_terms(x, y);
        let range = scaled_range(ka, code_range(x)).and_then(|(alo, ahi)| {
            let (blo, bhi) = scaled_range(kb, code_range(y))?;
            Some((alo.checked_sub(bhi)?, ahi.checked_sub(blo)?))
        });
        let Some((lo, hi)) = range else {
            return f64_rule;
        };
        let bits = signed_bits(lo, hi);
        let safe = |t: i128| t.unsigned_abs() < 1 << 53;
        if bits > 64 || !safe(snum) || !safe(sden) || !safe(onum) || !safe(oden) {
            return f64_rule;
        }
        Self::Difference {
            ka,
            kb,
            bits: bits as u8,
            num: snum as f64,
            den: sden as f64,
            onum: onum as f64,
            oden: oden as f64,
        }
    }

    /// The result's step and the value its code 0 stands for, `(scale, offset)`, where both
    /// operands are `int` (FORMAT.md, "Derived channels"): an integer result's own; for an f64
    /// one, a product's scales multiplied where neither operand states an offset, and a
    /// difference's `s` from its offsets' difference. Every value the channel takes is then
    /// `offset + k × scale` for a whole `k`, however the format keeps it. A scaled channel's are
    /// its operand's, scaled. None for a float operand, a product with an offset, or a term past
    /// i64.
    pub fn step(&self) -> Option<(Exact, Exact)> {
        let exact = |n: i128, d: i128| Exact::new(i64::try_from(n).ok()?, i64::try_from(d).ok()?);
        match *self {
            Self::Int { num, den, .. } => Some((Exact::new(num as i64, den as i64)?, Exact::ZERO)),
            Self::Difference {
                num,
                den,
                onum,
                oden,
                ..
            } => Some((
                Exact::new(num as i64, den as i64)?,
                Exact::new(onum as i64, oden as i64)?,
            )),
            Self::F64 {
                a: AnalogCoding::Int(x),
                b: AnalogCoding::Int(y),
            } if x.offset.is_none() && y.offset.is_none() => {
                let (sx, sy) = (x.scale(), y.scale());
                let num = i128::from(sx.num()) * i128::from(sy.num());
                let den = i128::from(sx.den()) * i128::from(sy.den());
                Some((exact(num, den)?, Exact::ZERO))
            }
            Self::F64Difference {
                a: AnalogCoding::Int(x),
                b: AnalogCoding::Int(y),
            } => {
                let t = difference_terms(x, y);
                Some((exact(t.snum, t.sden)?, exact(t.onum, t.oden)?))
            }
            Self::Scaled(int) => Some((int.scale(), int.offset())),
            _ => None,
        }
    }

    /// The magnitude of the result's step in f64, a scaled `codes` channel's too, and that of a
    /// scale and an offset whose exact terms pass what `step` holds.
    pub fn step_size(&self) -> Option<f64> {
        let of = |scale: f64, by: Scale| Some(by.factor().times(scale).abs());
        match *self {
            Self::F64Scaled {
                a: AnalogCoding::Codes { scale, .. },
                by,
            } => of(scale, by),
            Self::F64Scaled {
                a: AnalogCoding::Int(int),
                by,
            } => of(int.scale().times(1.0), by),
            // The scaled operand's offset comes to 0 where `zero` is its own.
            Self::F64ByScaled {
                a: AnalogCoding::Int(a),
                b: AnalogCoding::Int(b),
                by,
            } if a.offset.is_none() && b.offset() == by.zero() => {
                of(a.scale().times(b.scale().times(1.0)), by)
            }
            _ => self.step().map(|(scale, _)| scale.times(1.0).abs()),
        }
    }

    /// The most significant figures a reading of the result takes: `stated`, else for a product of
    /// two channels as many as the operand with fewer, `a` and `b` being what each states. One that
    /// states none counts as four, as a float's reading does. Its step alone would give a product
    /// more digits than either operand carries.
    pub fn figures(&self, stated: Option<u8>, a: Option<u8>, b: Option<u8>) -> Option<u8> {
        let of_two = matches!(
            self,
            Self::Int { .. } | Self::F64 { .. } | Self::F64ByScaled { .. }
        );
        stated.or_else(|| of_two.then(|| a.unwrap_or(4).min(b.unwrap_or(4))))
    }

    /// The product rule for operands coded `a` and `b`.
    pub fn of(a: AnalogCoding, b: AnalogCoding) -> Self {
        match (a, b) {
            (AnalogCoding::Int(x), AnalogCoding::Int(y))
                if x.offset.is_none() && y.offset.is_none() && x.bits + y.bits <= 64 =>
            {
                let (sx, sy) = (x.scale(), y.scale());
                let num = i128::from(sx.num()) * i128::from(sy.num());
                let den = i128::from(sx.den()) * i128::from(sy.den());
                let exact = |v: i128| v.unsigned_abs() < 1 << 53;
                if !exact(num) || !exact(den) {
                    return Self::F64 { a, b };
                }
                Self::Int {
                    signed: x.signed || y.signed,
                    bits: x.bits + y.bits,
                    num: num as f64,
                    den: den as f64,
                }
            }
            _ => Self::F64 { a, b },
        }
    }

    pub fn stored(&self) -> Stored {
        match self {
            Self::Int { signed: false, .. } => Stored::U64,
            Self::Int { signed: true, .. } | Self::Difference { .. } => Stored::I64,
            Self::Scaled(int) => AnalogCoding::Int(*int).stored(),
            Self::F64 { .. }
            | Self::F64Difference { .. }
            | Self::F64Scaled { .. }
            | Self::F64ByScaled { .. } => Stored::F64,
        }
    }

    /// An integer result's code width in bits; None for an f64 result.
    pub fn bits(&self) -> Option<u8> {
        match self {
            Self::Int { bits, .. }
            | Self::Difference { bits, .. }
            | Self::Scaled(IntCoding { bits, .. }) => Some(*bits),
            Self::F64 { .. }
            | Self::F64Difference { .. }
            | Self::F64Scaled { .. }
            | Self::F64ByScaled { .. } => None,
        }
    }

    /// Sample i of the derived channel from its operands' sample i, one alone as both.
    pub fn sample(&self, a: Sample, b: Sample) -> Sample {
        match (self, a, b) {
            (Self::Int { signed: false, .. }, Sample::U64(x), Sample::U64(y)) => Sample::U64(x * y),
            (Self::Int { signed: true, .. }, x, y) => {
                let int = |s| match s {
                    Sample::U64(c) => i128::from(c),
                    Sample::I64(c) => i128::from(c),
                    _ => unreachable!("an integer product's operands are int channels"),
                };
                // The bits sum to at most 64, so the product fits an i64.
                Sample::I64((int(x) * int(y)) as i64)
            }
            (Self::F64 { a: ca, b: cb }, x, y) => {
                Sample::F64(value_f64(x, *ca) * value_f64(y, *cb))
            }
            (Self::Difference { ka, kb, .. }, x, y) => {
                // `bits` is at most 64, so the code fits an i64.
                Sample::I64((ka * int_of(x) - kb * int_of(y)) as i64)
            }
            (Self::F64Difference { a: ca, b: cb }, x, y) => {
                Sample::F64(value_f64(x, *ca) - value_f64(y, *cb))
            }
            (Self::Scaled(_), x @ (Sample::U64(_) | Sample::I64(_)), _) => x,
            (Self::F64Scaled { a: ca, by }, x, _) => Sample::F64(by.value(value_f64(x, *ca))),
            (Self::F64ByScaled { a: ca, b: cb, by }, x, y) => {
                Sample::F64(value_f64(x, *ca) * by.value(value_f64(y, *cb)))
            }
            _ => unreachable!("an integer product's operands are int channels"),
        }
    }

    /// A derived sample's value in f64: an integer result's code by the rule for an `int`
    /// channel, `fl(fl(code × num) / den)` and its offset added; an f64 result as it is.
    #[inline]
    pub fn value(&self, sample: Sample) -> f64 {
        match (self, sample) {
            (Self::Int { .. } | Self::Difference { .. }, Sample::U64(c)) => self.scaled(c as f64),
            (Self::Int { .. } | Self::Difference { .. }, Sample::I64(c)) => self.scaled(c as f64),
            (Self::Scaled(int), s) => value_f64(s, AnalogCoding::Int(*int)),
            (_, s) => value_f64(s, AnalogCoding::F64),
        }
    }

    /// `x` through an integer result's scale and offset, as `value` takes a code: times the
    /// numerator, then over the denominator, then the offset added, each in f64. An f64 result's
    /// `x` as it is.
    #[inline]
    pub fn scaled(&self, x: f64) -> f64 {
        match self {
            Self::Int { num, den, .. } => (x * num) / den,
            Self::Difference {
                num,
                den,
                onum,
                oden,
                ..
            } => (x * num) / den + onum / oden,
            Self::Scaled(int) => int.scaled(x),
            Self::F64 { .. }
            | Self::F64Difference { .. }
            | Self::F64Scaled { .. }
            | Self::F64ByScaled { .. } => x,
        }
    }
}

/// An `int` sample's code.
fn int_of(s: Sample) -> i128 {
    match s {
        Sample::U64(c) => i128::from(c),
        Sample::I64(c) => i128::from(c),
        _ => unreachable!("an integer result's operands are int channels"),
    }
}

/// A derived channel's samples in a block, from its operands' values there, which share their
/// first index and their count. One operand alone is both.
pub fn product_values(product: Product, a: Batch<'_>, b: Batch<'_>) -> Result<Values, String> {
    if a.len() != b.len() {
        return Err(format!(
            "its operands hold {} and {} samples in the block",
            a.len(),
            b.len()
        ));
    }
    // Each loop below is `Product::sample` over one pair of stored types, chosen once a block.
    // The bits sum to at most 64, so a signed product fits an i64.
    fn signed<A: Copy + Into<i128>, B: Copy + Into<i128>>(a: &[A], b: &[B]) -> Vec<i64> {
        a.iter()
            .zip(b)
            .map(|(&x, &y)| (x.into() * y.into()) as i64)
            .collect()
    }
    Ok(match (product, a, b) {
        (Product::Int { signed: false, .. }, Batch::U64(x), Batch::U64(y)) => {
            Values::U64(x.iter().zip(y).map(|(&x, &y)| x * y).collect())
        }
        (Product::Int { signed: true, .. }, a, b) => Values::I64(match (a, b) {
            (Batch::U64(x), Batch::U64(y)) => signed(x, y),
            (Batch::U64(x), Batch::I64(y)) => signed(x, y),
            (Batch::I64(x), Batch::U64(y)) => signed(x, y),
            (Batch::I64(x), Batch::I64(y)) => signed(x, y),
            _ => return Err(NOT_INT.into()),
        }),
        (Product::F64 { a: ca, b: cb }, a, b) => {
            let mut out = Vec::with_capacity(a.len());
            each_f64(a, ca, |x| out.push(x));
            let mut slots = out.iter_mut();
            each_f64(b, cb, |y| *slots.next().expect("as many as a's") *= y);
            Values::F64(out)
        }
        (Product::F64Difference { a: ca, b: cb }, a, b) => {
            let mut out = Vec::with_capacity(a.len());
            each_f64(a, ca, |x| out.push(x));
            let mut slots = out.iter_mut();
            each_f64(b, cb, |y| *slots.next().expect("as many as a's") -= y);
            Values::F64(out)
        }
        (Product::Scaled(_), Batch::U64(x), _) => Values::U64(x.to_vec()),
        (Product::Scaled(_), Batch::I64(x), _) => Values::I64(x.to_vec()),
        (Product::F64Scaled { a: ca, by }, a, _) => {
            let mut out = Vec::with_capacity(a.len());
            each_f64(a, ca, |x| out.push(by.value(x)));
            Values::F64(out)
        }
        (Product::F64ByScaled { a: ca, b: cb, by }, a, b) => {
            let mut out = Vec::with_capacity(a.len());
            each_f64(a, ca, |x| out.push(x));
            let mut slots = out.iter_mut();
            each_f64(b, cb, |y| {
                *slots.next().expect("as many as a's") *= by.value(y)
            });
            Values::F64(out)
        }
        (Product::Difference { ka, kb, .. }, a, b) => {
            fn diff<A: Copy + Into<i128>, B: Copy + Into<i128>>(
                a: &[A],
                b: &[B],
                ka: i128,
                kb: i128,
            ) -> Vec<i64> {
                a.iter()
                    .zip(b)
                    .map(|(&x, &y)| (ka * x.into() - kb * y.into()) as i64)
                    .collect()
            }
            Values::I64(match (a, b) {
                (Batch::U64(x), Batch::U64(y)) => diff(x, y, ka, kb),
                (Batch::U64(x), Batch::I64(y)) => diff(x, y, ka, kb),
                (Batch::I64(x), Batch::U64(y)) => diff(x, y, ka, kb),
                (Batch::I64(x), Batch::I64(y)) => diff(x, y, ka, kb),
                _ => return Err(NOT_INT.into()),
            })
        }
        _ => return Err(NOT_INT.into()),
    })
}

const NOT_INT: &str = "an integer product's operands don't hold integer codes";

/// Calls `f` with each of `values`' samples as `value_f64` gives it under `coding`, the match on
/// the samples' type made once rather than for each sample.
fn each_f64(values: Batch<'_>, coding: AnalogCoding, mut f: impl FnMut(f64)) {
    match values {
        Batch::F32(v) => v.iter().for_each(|&x| f(f64::from(x))),
        Batch::F64(v) => v.iter().for_each(|&x| f(x)),
        Batch::U64(v) => v.iter().for_each(|&c| f(value_f64(Sample::U64(c), coding))),
        Batch::I64(v) => v.iter().for_each(|&c| f(value_f64(Sample::I64(c), coding))),
    }
}

#[cfg(all(test, feature = "encode"))]
mod tests {
    use super::*;
    use crate::header::{Exact, IntCoding};

    fn int(bits: u8, signed: bool) -> AnalogCoding {
        AnalogCoding::Int(IntCoding::new(bits, signed))
    }

    /// The bytes the writer stores for `samples`: each one's bytes, codes then split into
    /// planes.
    fn stored(samples: &[Sample], coding: AnalogCoding) -> Vec<u8> {
        let mut section = Vec::new();
        for &s in samples {
            assert_eq!(misfit(s, coding), None, "{s:?}");
            put(&mut section, s, coding, None);
        }
        crate::writer::analog_raw(&section, coding)
    }

    /// Every code comes back from its own value, and a value between two codes, or beyond them, has
    /// none, right up to the f32 beside a code's.
    #[test]
    fn a_value_has_the_code_that_stands_for_it_exactly() {
        let codings = [
            (1, 1.0, 0.0),
            (8, 0.5, 0.0),
            (12, 20.0 / 4096.0, -10.0),
            (12, -0.1, 3.3),
            (16, 1.0 / 3.0, -0.7),
            (16, 0.000_152_587_890_625, -5.0),
            // Codes closer than two f32s are, the first of them more than half a step past one.
            (8, 2f64.powi(-30), 1.0 + 0.7 * 2f64.powi(-30)),
        ];
        for (bits, scale, offset) in codings {
            let coding = AnalogCoding::Codes {
                bits,
                scale,
                offset,
            };
            let codes = 0..1u32 << bits;
            // The rule as it reads: the nearest code, if there is one and it gives this value.
            let plainly = |v: f32| {
                let code = ((f64::from(v) - offset) / scale).round();
                let code = codes
                    .contains(&(code as i64 as u32))
                    .then_some(code as u16)?;
                (code_value(code, scale, offset).to_bits() == v.to_bits()).then_some(code)
            };
            for code in codes.clone() {
                let value = code_value(code as u16, scale, offset);
                if scale.abs() > 1e-6 {
                    let found = code_of(value, coding);
                    assert_eq!(found, Some(code as u16), "{code} of {coding:?}");
                }
                let half = (offset + (f64::from(code) + 0.5) * scale) as f32;
                for v in [value, value.next_up(), value.next_down(), half] {
                    assert_eq!(code_of(v, coding), plainly(v), "{v} of {coding:?}");
                }
            }
            for steps in [-1.0, -0.5, f64::from(codes.end), 1e12] {
                let v = (offset + steps * scale) as f32;
                assert_eq!(
                    code_of(v, coding),
                    plainly(v),
                    "{steps} steps of {coding:?}"
                );
            }
            for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                assert_eq!(code_of(v, coding), None, "{v}");
            }
        }
    }

    #[test]
    fn codes_of_every_width_come_back_from_their_planes() {
        for width in 1..=8 {
            let codes: Vec<u64> = (1..=300u64)
                .map(|i| i.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (64 - 8 * width))
                .collect();
            let bytes: Vec<u8> = (codes.iter())
                .flat_map(|c| c.to_le_bytes().into_iter().take(width))
                .collect();
            let mut planes = Vec::new();
            to_planes(&bytes, width, &mut planes);
            assert_eq!(from_planes(&planes, codes.len(), width, 0), Ok(codes));
        }
    }

    #[test]
    fn a_product_takes_as_many_figures_as_the_operand_with_fewer() {
        let int = AnalogCoding::Int(IntCoding::new(16, true));
        let product = Product::of(int, int);
        let of = |stated, a, b| product.figures(stated, a, b);
        assert_eq!(of(None, None, None), Some(4));
        assert_eq!(of(None, Some(6), Some(5)), Some(5));
        assert_eq!(
            of(None, Some(6), None),
            Some(4),
            "one that states none is four"
        );
        assert_eq!(of(None, None, Some(2)), Some(2));
        assert_eq!(
            of(Some(7), Some(2), None),
            Some(7),
            "its own statement holds"
        );
        // One channel under another scale keeps to its step, as the channel does.
        let scaled = Product::Scaled(IntCoding::new(16, true));
        assert_eq!(scaled.figures(None, Some(3), Some(3)), None);
    }

    #[test]
    fn codes_are_stored_in_byte_planes_lowest_first() {
        // Worked by hand. 12 bits: two planes, every code's low byte, then every high byte.
        let codes = [0x0abc, 0x0123, 0x0fff].map(Sample::U64);
        let bytes = [0xbc, 0x23, 0xff, 0x0a, 0x01, 0x0f];
        assert_eq!(stored(&codes, int(12, false)), bytes);
        assert_eq!(
            decode(&bytes, 3, int(12, false)).unwrap(),
            Values::U64(vec![0x0abc, 0x0123, 0x0fff])
        );
        // 29 bits: four planes.
        let codes = [0x1abc_def0, 1, 0x1fff_ffff].map(Sample::U64);
        let bytes = [
            0xf0, 0x01, 0xff, 0xde, 0x00, 0xff, 0xbc, 0x00, 0xff, 0x1a, 0x00, 0x1f,
        ];
        assert_eq!(stored(&codes, int(29, false)), bytes);
        assert_eq!(
            decode(&bytes, 3, int(29, false)).unwrap(),
            Values::U64(vec![0x1abc_def0, 1, 0x1fff_ffff])
        );
        // A signed 12-bit code in two's complement over its two bytes: -1 is ffff, -2048 f800.
        let codes = [-1, -2048, 2047].map(Sample::I64);
        let bytes = [0xff, 0x00, 0xff, 0xff, 0xf8, 0x07];
        assert_eq!(stored(&codes, int(12, true)), bytes);
        assert_eq!(
            decode(&bytes, 3, int(12, true)).unwrap(),
            Values::I64(vec![-1, -2048, 2047])
        );
        // A codes coding of 8 bits or fewer takes one plane.
        let coding = AnalogCoding::Codes {
            bits: 8,
            scale: 0.5,
            offset: 1.0,
        };
        let mut section = Vec::new();
        for code in [3u16, 200] {
            put(
                &mut section,
                Sample::F32(code_value(code, 0.5, 1.0)),
                coding,
                Some(code),
            );
        }
        assert_eq!(section, [3, 200]);
        assert_eq!(
            decode(&section, 2, coding).unwrap(),
            Values::F32(vec![2.5, 101.0])
        );
    }

    #[test]
    fn a_code_outside_its_coding_is_refused() {
        for (bytes, coding, why) in [
            (
                vec![0x00, 0x10],
                int(12, false),
                "code 4096 is wider than 12 bits",
            ),
            (
                vec![0x00, 0x08],
                int(12, true),
                "code 2048 lies outside 12 signed bits",
            ),
            (
                vec![0xff, 0xf7],
                int(12, true),
                "code -2049 lies outside 12 signed bits",
            ),
            (vec![0x02], int(1, false), "code 2 is wider than 1 bits"),
            (
                vec![0x01],
                int(1, true),
                "code 1 lies outside 1 signed bits",
            ),
        ] {
            assert_eq!(decode(&bytes, 1, coding), Err(why.to_owned()), "{bytes:?}");
        }
        assert_eq!(
            misfit(Sample::U64(1 << 12), int(12, false)).as_deref(),
            Some("code 4096 is wider than 12 bits")
        );
        assert_eq!(
            misfit(Sample::U64(1), int(12, true)).as_deref(),
            Some("a u64 sample for a channel stored as signed 12-bit int")
        );
        assert_eq!(
            misfit(Sample::F32(1.0), AnalogCoding::F64).as_deref(),
            Some("a f32 sample for a channel stored as f64")
        );
    }

    #[test]
    fn the_extremes_round_trip() {
        for (samples, coding) in [
            (vec![Sample::U64(u64::MAX), Sample::U64(0)], int(64, false)),
            (
                vec![Sample::I64(i64::MIN), Sample::I64(i64::MAX)],
                int(64, true),
            ),
            (vec![Sample::U64(0), Sample::U64(1)], int(1, false)),
            (vec![Sample::I64(-1), Sample::I64(0)], int(1, true)),
            (
                vec![
                    Sample::F64(f64::NAN),
                    Sample::F64(f64::INFINITY),
                    Sample::F64(-0.0),
                ],
                AnalogCoding::F64,
            ),
        ] {
            let bytes = stored(&samples, coding);
            let got: Vec<Sample> = decode(&bytes, samples.len(), coding)
                .unwrap()
                .iter()
                .collect();
            let bits = |s: &Sample| match *s {
                Sample::F64(v) => v.to_bits(),
                Sample::U64(c) => c,
                Sample::I64(c) => c as u64,
                Sample::F32(v) => u64::from(v.to_bits()),
            };
            assert_eq!(
                got.iter().map(bits).collect::<Vec<_>>(),
                samples.iter().map(bits).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn products_follow_the_format_rule() {
        let v = AnalogCoding::Int(IntCoding {
            scale: Exact::new(1, 1000),
            ..IntCoding::new(32, false)
        });
        let i = AnalogCoding::Int(IntCoding {
            scale: Exact::new(1, 1_000_000_000),
            ..IntCoding::new(32, false)
        });
        // 32 + 32 bits, no offset: the integer product, scale 1/10^12.
        let p = Product::of(i, v);
        assert_eq!(
            p,
            Product::Int {
                signed: false,
                bits: 64,
                num: 1.0,
                den: 1e12
            }
        );
        // Scales 3/7 and -5/2 make -15/14.
        let a = AnalogCoding::Int(IntCoding {
            scale: Exact::new(3, 7),
            ..IntCoding::new(16, false)
        });
        let b = AnalogCoding::Int(IntCoding {
            scale: Exact::new(-5, 2),
            ..IntCoding::new(16, true)
        });
        assert_eq!(
            Product::of(a, b),
            Product::Int {
                signed: true,
                bits: 32,
                num: -15.0,
                den: 14.0
            }
        );
        let max = u64::from(u32::MAX);
        assert_eq!(
            p.sample(Sample::U64(max), Sample::U64(max)),
            Sample::U64(max * max)
        );
        // Signed if either is: -3 x 5.
        let s = Product::of(int(8, true), int(8, false));
        assert_eq!(s.sample(Sample::I64(-3), Sample::U64(5)), Sample::I64(-15));
        // Two scales of 1/10^9: their denominators multiply to 10^18, past 2^53, so f64 even at
        // 32 + 32 bits. 10^9 at either is then 1 as a value, and their product 1.
        let nano = AnalogCoding::Int(IntCoding {
            scale: Exact::new(1, 1_000_000_000),
            ..IntCoding::new(32, false)
        });
        let n = Product::of(nano, nano);
        assert!(matches!(n, Product::F64 { .. }), "{n:?}");
        assert_eq!(
            n.sample(Sample::U64(1_000_000_000), Sample::U64(1_000_000_000)),
            Sample::F64(1.0)
        );
        // Numerators past 2^53 in magnitude, the same: 2^30 x -2^30 = -2^60.
        let big = |num| {
            AnalogCoding::Int(IntCoding {
                scale: Exact::new(num, 1),
                ..IntCoding::new(16, true)
            })
        };
        assert!(matches!(
            Product::of(big(1 << 30), big(-(1 << 30))),
            Product::F64 { .. }
        ));
        // At 2^26 x 2^26 = 2^52 it is still exact: an integer product.
        assert!(matches!(
            Product::of(big(1 << 26), big(1 << 26)),
            Product::Int { .. }
        ));
        // 33 + 32 bits: past 64, so f64, rounded once: 2^32 x 3.
        let wide = Product::of(int(33, false), int(32, false));
        assert!(matches!(wide, Product::F64 { .. }));
        assert_eq!(
            wide.sample(Sample::U64(1 << 32), Sample::U64(3)),
            Sample::F64(12_884_901_888.0)
        );
        // An offset turns it to f64: (1/2 + 3 x 1/4) x 2 = 2.5.
        let offset = AnalogCoding::Int(IntCoding {
            bits: 8,
            signed: false,
            scale: Exact::new(1, 4),
            offset: Exact::new(1, 2),
        });
        let f = Product::of(offset, int(8, false));
        assert_eq!(f.sample(Sample::U64(3), Sample::U64(2)), Sample::F64(2.5));
        // An f32 times an f64: one rounding of the exact product. 0.1f32 is
        // 0.100000001490116119384765625; times 3 in f64 it rounds once.
        let g = Product::of(AnalogCoding::F32, AnalogCoding::F64);
        assert_eq!(
            g.sample(Sample::F32(0.1), Sample::F64(3.0)),
            Sample::F64(f64::from(0.1f32) * 3.0)
        );
        assert_ne!(f64::from(0.1f32) * 3.0, f64::from(0.1f32 * 3.0));
    }

    /// FORMAT.md, "Derived channels": a result of two `int` operands has a step whether the
    /// format keeps it as an integer or as an f64. Each f64 row is one the old rule gave none.
    #[test]
    fn a_result_of_two_int_operands_steps_by_its_rule_however_it_is_kept() {
        let int = |bits, signed, num, den| {
            AnalogCoding::Int(IntCoding {
                scale: Exact::new(num, den),
                ..IntCoding::new(bits, signed)
            })
        };
        let step = |num, den, onum, oden| Some((Exact::new(num, den)?, Exact::new(onum, oden)?));
        let milli = int(32, false, 1, 1_000);
        let nano = int(32, false, 1, 1_000_000_000);
        // An integer product, 32 + 32 bits: its own scale.
        let p = Product::of(nano, milli);
        assert!(matches!(p, Product::Int { .. }), "{p:?}");
        assert_eq!(p.step(), step(1, 1_000_000_000_000, 0, 1));
        // 33 + 32 bits: f64, stepping by the scales multiplied, not reduced.
        let wide = Product::of(int(33, false, 3, 7), int(32, false, 7, 9));
        assert!(matches!(wide, Product::F64 { .. }), "{wide:?}");
        assert_eq!(wide.step(), step(21, 63, 0, 1));
        // Denominators multiplying to 10^18, past 2^53: f64, and 10^18 still fits.
        let fine = Product::of(nano, nano);
        assert!(matches!(fine, Product::F64 { .. }), "{fine:?}");
        assert_eq!(fine.step(), step(1, 1_000_000_000_000_000_000, 0, 1));
        // Numerators 2^30 and -2^30: -2^60.
        let big = Product::of(int(16, true, 1 << 30, 1), int(16, true, -(1 << 30), 1));
        assert_eq!(big.step(), step(-(1 << 60), 1, 0, 1));
        // 2^40 x 2^40 passes i64: none.
        let past = Product::of(int(16, true, 1 << 40, 1), int(16, true, 1 << 40, 1));
        assert!(matches!(past, Product::F64 { .. }), "{past:?}");
        assert_eq!(past.step(), None);
        // A product with an offset, or of a float: none.
        let offset = AnalogCoding::Int(IntCoding {
            offset: Exact::new(1, 2),
            ..IntCoding::new(8, false)
        });
        assert_eq!(Product::of(offset, milli).step(), None);
        assert_eq!(Product::of(AnalogCoding::F32, milli).step(), None);
        // An integer difference: s = 1/3000 from 1/1000 and 1/1500, less the second's 1/4.
        let quarter = AnalogCoding::Int(IntCoding {
            scale: Exact::new(1, 1_500),
            offset: Exact::new(1, 4),
            ..IntCoding::new(16, false)
        });
        let d = Product::difference(int(16, false, 1, 1_000), quarter);
        assert!(matches!(d, Product::Difference { .. }), "{d:?}");
        assert_eq!(d.step(), step(1, 3_000, -1, 4));
        // 64-bit codes, 2 a - 3 b past 64 bits: f64, stepping by s = 1/6 from -1/7.
        let seventh = AnalogCoding::Int(IntCoding {
            scale: Exact::new(1, 2),
            offset: Exact::new(1, 7),
            ..IntCoding::new(64, false)
        });
        let wide = Product::difference(int(64, false, 1, 3), seventh);
        assert!(matches!(wide, Product::F64Difference { .. }), "{wide:?}");
        assert_eq!(wide.step(), step(1, 6, -1, 7));
        // A difference with a float: none.
        assert_eq!(Product::difference(milli, AnalogCoding::F64).step(), None);
    }

    #[test]
    fn a_blocks_products_are_each_samples_product() {
        let unsigned = Values::U64(vec![0, 1, 255, 7, u64::from(u32::MAX)]);
        let signed = Values::I64(vec![-128, -1, 0, 127, 5]);
        let offset = AnalogCoding::Int(IntCoding {
            bits: 8,
            signed: false,
            scale: Exact::new(1, 4),
            offset: Exact::new(1, 2),
        });
        let cases = [
            (int(32, false), int(32, false), &unsigned, &unsigned),
            (int(8, true), int(8, false), &signed, &unsigned),
            (int(8, false), int(8, true), &unsigned, &signed),
            (int(8, true), int(8, true), &signed, &signed),
            (int(33, false), int(32, false), &unsigned, &unsigned),
            (offset, int(8, true), &unsigned, &signed),
            (int(8, true), offset, &signed, &unsigned),
            (
                AnalogCoding::F32,
                AnalogCoding::F64,
                &Values::F32(vec![0.1, -2.5, 3.0, 0.0, 1e30]),
                &Values::F64(vec![3.0, 0.1, -1e300, 7.0, 1e30]),
            ),
        ];
        let ratio = |n, d| Exact::new(n, d).unwrap();
        let by = Scale::new(ratio(1, 100), ratio(3, 1000)).unwrap();
        // Past 2^53 with any scale but 1's, so in f64.
        let past = Scale::new(ratio(1, (1 << 53) - 1), ratio(1, 7)).unwrap();
        for (ca, cb, a, b) in cases {
            for d in [
                Derived::multiply("P", "", "A", "B"),
                Derived::subtract("P", "", "A", "B"),
                Derived::multiply_scaled("P", "", "A", "B", by),
                Derived::multiply_scaled("P", "", "A", "B", past),
                Derived::scale("P", "", "A", by),
                Derived::scale("P", "", "A", past),
            ] {
                let one = d.op == Op::Scale;
                let (cb, b) = if one { (ca, a) } else { (cb, b) };
                let p = Product::rule(&d, ca, cb).unwrap();
                let each: Vec<Sample> = (a.iter().zip(b.iter()))
                    .map(|(x, y)| p.sample(x, y))
                    .collect();
                let block = product_values(p, a.as_batch(), b.as_batch()).unwrap();
                assert_eq!(block.iter().collect::<Vec<_>>(), each, "{p:?}");
            }
        }
    }

    #[test]
    fn an_integer_product_of_anything_but_codes_is_refused() {
        let empty = Values::F64(Vec::new());
        for p in [
            Product::of(int(32, false), int(32, false)),
            Product::of(int(8, true), int(8, false)),
        ] {
            assert_eq!(
                product_values(p, empty.as_batch(), empty.as_batch()),
                Err(NOT_INT.to_owned()),
                "{p:?}"
            );
            let one = Values::F32(vec![1.0]);
            assert_eq!(
                product_values(p, one.as_batch(), Batch::U64(&[1])),
                Err(NOT_INT.to_owned())
            );
        }
    }

    /// Codes of every width, signed and not, from any of them on, and some their bits don't hold:
    /// each as its own bytes give it.
    #[test]
    fn codes_read_together_are_those_read_one_by_one() {
        let mut x = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let (mut read, mut refused) = (0, 0);
        for round in 0..12_800u32 {
            let (bits, signed) = ((round / 2 % 64) as u8 + 1, round % 2 == 1);
            let coding = IntCoding::new(bits, signed);
            let width = coding.planes();
            let count = (next() % 400) as usize;
            let from = match next() % 3 {
                0 => (next() % (count as u64 + 1)) as usize,
                _ => 0,
            };
            // Inside the coding's range, but in one round of four for a code or so in its bytes.
            let stray = next() % 4 == 0;
            let codes: Vec<u64> = (0..count)
                .map(|_| match stray && next() % 100 == 0 {
                    true => next(),
                    false if signed => ((next() as i64) >> (64 - bits)) as u64,
                    false => next() >> (64 - bits),
                })
                .collect();
            let section: Vec<u8> = (0..width)
                .flat_map(|p| codes.iter().map(move |c| c.to_le_bytes()[p]))
                .collect();
            // Each code from its own stored bytes, extended by its sign where it has one.
            let one = |i: usize| {
                let mut bytes = [0; 16];
                for p in 0..width {
                    bytes[p] = section[p * count + i];
                }
                if signed && bytes[width - 1] >= 0x80 {
                    bytes[width..].fill(0xff);
                }
                i128::from_le_bytes(bytes)
            };
            let want: Vec<i128> = (from..count).map(one).collect();
            let got = decode_from(&section, count, AnalogCoding::Int(coding), from);
            match want.iter().find(|&&c| !coding.holds(c)) {
                Some(c) => {
                    let why = got.unwrap_err();
                    assert!(why.starts_with(&format!("code {c} ")), "{c}: {why}");
                    refused += 1;
                }
                None => {
                    let got: Vec<i128> = got.unwrap().iter().map(int_of).collect();
                    assert_eq!(got, want, "{bits} bits, signed {signed}, {from}..{count}");
                    read += 1;
                }
            }
        }
        assert!(read > 5000 && refused > 1000, "{read} read, {refused} not");
    }
}
