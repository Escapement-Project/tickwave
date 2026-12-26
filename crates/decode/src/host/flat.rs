//! What a decoder is bound with, as the bytes a module of its own is given.

use super::{Bound, Held};
#[cfg(feature = "guest")]
use crate::{
    contract::{LineSet, flat::From},
    schema::InputId,
};
use crate::{output::Tick, schema::TickLength};

impl Bound {
    /// Appends the binding of the module's `decoder`th, whose run begins at `from`.
    pub(crate) fn put(&self, decoder: u32, from: Option<Tick>, out: &mut Vec<u8>) {
        let mut n = |v: u64| out.extend_from_slice(&v.to_le_bytes());
        n(decoder.into());
        n(self.input.0.into());
        n(from.is_some().into());
        n(from.unwrap_or(0) as u64);
        let tick = self.tick.unwrap_or(TickLength { num: 0, den: 0 });
        n(tick.num);
        n(tick.den);
        n(self.ports.len() as u64);
        self.ports.iter().for_each(|&p| n(p.into()));
        n(self.lines.len() as u64);
        for l in &self.lines {
            let (first, count, given) = l.parts();
            n(first.into());
            n(count.into());
            n(given);
        }
        n(self.settings.len() as u64);
        for s in &self.settings {
            let (tag, v) = match *s {
                Held::Flag(f) => (0, f.into()),
                Held::Int(i) => (1, i),
                Held::Choice(c) => (2, c as i64),
                Held::List(ref l) => (3, l.len() as i64),
                Held::Ticks(t) => (4, t),
                Held::Decimal(d) => (5, d),
            };
            n(tag);
            n(v as u64);
            if let Held::List(l) = s {
                l.iter().for_each(|&i| n(i as u64));
            }
        }
    }

    /// What `put` wrote: the decoder, its binding and where its run begins.
    #[cfg(feature = "guest")]
    pub(crate) fn get(bytes: &[u8]) -> Option<(usize, Self, Option<Tick>)> {
        let mut from = From(bytes);
        let decoder = usize::try_from(from.u64()?).ok()?;
        let input = InputId(from.u64()?.try_into().ok()?);
        let begins = from.u64()? != 0;
        let at = from.i64()?;
        let (num, den) = (from.u64()?, from.u64()?);
        let ports = (0..from.u64()?).map(|_| from.u64().map(|p| p != 0));
        let ports = ports.collect::<Option<_>>()?;
        let mut lines = vec![];
        for _ in 0..from.u64()? {
            let (first, count) = (from.u64()?.try_into().ok()?, from.u64()?.try_into().ok()?);
            lines.push(LineSet::new(first, count, from.u64()?));
        }
        let mut settings = vec![];
        for _ in 0..from.u64()? {
            let (tag, v) = (from.u64()?, from.i64()?);
            settings.push(match tag {
                0 => Held::Flag(v != 0),
                1 => Held::Int(v),
                2 => Held::Choice(usize::try_from(v).ok()?),
                3 => Held::List(from.ticks(usize::try_from(v).ok()?)?),
                4 => Held::Ticks(v),
                5 => Held::Decimal(v),
                _ => return None,
            });
        }
        // Bytes left over are another version's.
        from.0.is_empty().then_some(())?;
        let bound = Self {
            settings,
            ports,
            lines,
            input,
            tick: (den != 0).then_some(TickLength { num, den }),
            // The host leaves short pulses out of what it gives the module.
            pulse_at_least: 0,
        };
        Some((decoder, bound, begins.then_some(at)))
    }
}
