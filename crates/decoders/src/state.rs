//! Decoders' states as bytes: postcard's encoding of a struct that mirrors each decoder's state,
//! its binding left out, as `Decoder::write_state` writes it and the decoder's restorer reads it
//! back (DECODING.md, "Versions and state as data").

use escapement_tickwave_decode::{Element, Field, Id, Observation, Span, StateError, Tick, Value};
use serde::{Serialize, de::DeserializeOwned};

/// The furthest a restored tick lies from 0, so that a sum or difference of two stays in range.
/// A recording's ticks lie within 2^53, moved by an offset of as much.
pub(crate) const TICK_BOUND: Tick = 1 << 60;

/// Appends `state`'s bytes to `out`.
pub(crate) fn write<T: Serialize>(state: &T, out: &mut Vec<u8>) -> bool {
    match postcard::to_allocvec(state) {
        Ok(bytes) => {
            out.extend_from_slice(&bytes);
            true
        }
        Err(_) => false,
    }
}

/// The state that all of `bytes` spell: none past its end.
pub(crate) fn read<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, StateError> {
    let (state, rest) =
        postcard::take_from_bytes::<T>(bytes).map_err(|e| StateError::new(e.to_string()))?;
    if !rest.is_empty() {
        return Err(StateError::new(format!(
            "{} bytes past its end",
            rest.len()
        )));
    }
    Ok(state)
}

pub(crate) fn refuse<T>(why: &'static str) -> Result<T, StateError> {
    Err(StateError::new(why))
}

/// `Ok` where `holds`, else a refusal saying `why`.
pub(crate) fn check(holds: bool, why: &'static str) -> Result<(), StateError> {
    if holds { Ok(()) } else { refuse(why) }
}

pub(crate) fn tick(t: Tick) -> bool {
    (-TICK_BOUND..=TICK_BOUND).contains(&t)
}

pub(crate) fn ticks(ts: impl IntoIterator<Item = Tick>) -> Result<(), StateError> {
    check(ts.into_iter().all(tick), "a tick past its bound")
}

/// The ticks a restored value of one of the contract's types holds, for `ticks`.
pub(crate) fn id_ticks(id: &Id) -> Tick {
    id.anchor
}

pub(crate) fn span_ticks(s: &Span) -> [Tick; 2] {
    [s.start, s.end]
}

pub(crate) fn observation_ticks(o: &Observation) -> Tick {
    match *o {
        Observation::Wire(t) => t,
        Observation::Upstream { id, .. } => id.anchor,
        // A later contract's observation holds no tick this version knows.
        _ => 0,
    }
}

pub(crate) fn element_ticks(e: &Element) -> [Tick; 3] {
    [observation_ticks(&e.at), e.cell.start, e.cell.end]
}

pub(crate) fn field_ticks(f: &Field) -> [Tick; 2] {
    f.span.map_or([0, 0], |s| span_ticks(&s))
}

/// A restored value's own bounds: a bit string's bytes, as many as its bits fill.
pub(crate) fn value(v: &Value) -> Result<(), StateError> {
    match v {
        Value::Bits { bytes, bits } => check(
            bytes.len() == bits.div_ceil(8) as usize,
            "a bit string's bytes don't fit its length",
        ),
        Value::Text(t) => check(
            t.len() <= escapement_tickwave_decode::MAX_TEXT,
            "a text past its bound",
        ),
        _ => Ok(()),
    }
}

/// `ticks` as differences: each from the one before it, the first from `base`.
pub(crate) fn deltas(base: Tick, ticks: impl IntoIterator<Item = Tick>) -> Vec<i64> {
    let mut last = base;
    (ticks.into_iter())
        .map(|t| {
            let d = t.saturating_sub(last);
            last = t;
            d
        })
        .collect()
}

/// The ticks `deltas` gives from `base`, each held to its bound.
pub(crate) fn undeltas(base: Tick, deltas: &[i64]) -> Result<Vec<Tick>, StateError> {
    let mut last = base;
    let mut out = Vec::with_capacity(deltas.len());
    for &d in deltas {
        last = (last.checked_add(d))
            .filter(|&t| tick(t))
            .ok_or_else(|| StateError::new("a tick past its bound"))?;
        out.push(last);
    }
    Ok(out)
}

/// A `usize` a state holds that never passes 255, as a u8: `#[serde(with = "state::small")]`.
pub(crate) mod small {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::Error};

    pub(crate) fn serialize<S: Serializer>(v: &usize, s: S) -> Result<S::Ok, S::Error> {
        (u8::try_from(*v).map_err(S::Error::custom)?).serialize(s)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<usize, D::Error> {
        u8::deserialize(d).map(usize::from)
    }
}

/// Ticks in order, each as its difference from the one before it:
/// `#[serde(with = "state::differences")]`.
pub(crate) mod differences {
    use escapement_tickwave_decode::Tick;
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

    pub(crate) fn serialize<S: Serializer>(ticks: &[Tick], s: S) -> Result<S::Ok, S::Error> {
        super::deltas(0, ticks.iter().copied()).serialize(s)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Tick>, D::Error> {
        super::undeltas(0, &Vec::deserialize(d)?).map_err(D::Error::custom)
    }
}

/// The most a restored count holds: no recording counts past it, so sums and products of a few
/// stay in range.
pub(crate) const COUNT_BOUND: u64 = 1 << 53;

pub(crate) fn counts(ns: impl IntoIterator<Item = u64>) -> Result<(), StateError> {
    check(
        ns.into_iter().all(|n| n <= COUNT_BOUND),
        "a count past its bound",
    )
}

/// Counts a decoder adds up, as a median over a map of counts does: together no more than
/// `COUNT_BOUND`, so the sum and a few more stay in range.
pub(crate) fn total(ns: impl IntoIterator<Item = u64>) -> Result<(), StateError> {
    let mut sum = Some(0u64);
    for n in ns {
        sum = sum
            .and_then(|s| s.checked_add(n))
            .filter(|&s| s <= COUNT_BOUND);
    }
    check(sum.is_some(), "counts past their bound together")
}
