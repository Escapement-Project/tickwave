//! tickwave's reference protocol decoders, written against `escapement-tickwave-decode`'s public
//! contract alone, as a decoder loaded at run time would be: SWD, with ADIv5 and MEM-AP stacked on
//! it and its sessions summarised on it, JTAG, with JTAG-DP stacked on it and ADIv5 on that,
//! cJTAG, one direction of a UART, I2C, with SMBus stacked on it, SPI, and a clock on any channel.
//! With the `recipe` feature, `recipe::registry` holds them, for a host binding `[[decode]]` tables,
//! with presets of whole stacks and of a UART's two directions.

pub mod adiv5;
pub mod can;
pub mod cjtag;
pub mod clock;
pub mod flash;
pub mod i2c;
pub mod jtag;
pub mod jtagdp;
mod packed;
#[cfg(feature = "recipe")]
pub mod recipe;
pub mod sessions;
pub mod smbus;
pub mod spi;
pub mod swd;
pub mod tap;
pub mod uart;

use escapement_tickwave_decode::Tick;
use std::collections::BTreeMap;

/// What the bits of a byte sent highest first are called.
const HIGHEST_FIRST: [&str; 8] = ["7", "6", "5", "4", "3", "2", "1", "0"];

/// Counts `n` at `key` in `map`. Where `full`, a key the map lacks counts at the nearest it holds
/// instead, the lower of two as near, so a map that is full grows no more. Whether it added a key.
fn tally(map: &mut BTreeMap<Tick, u64>, key: Tick, n: u64, full: bool) -> bool {
    if let Some(c) = map.get_mut(&key) {
        *c += n;
        return false;
    }
    if full {
        let below = map.range(..key).next_back().map(|(&k, _)| k);
        let above = map.range(key..).next().map(|(&k, _)| k);
        let at = match (below, above) {
            (Some(b), Some(a)) if key.saturating_sub(b) <= a.saturating_sub(key) => Some(b),
            (_, Some(a)) => Some(a),
            (b, None) => b,
        };
        if let Some(c) = at.and_then(|at| map.get_mut(&at)) {
            *c += n;
            return false;
        }
    }
    map.insert(key, n);
    true
}

/// The median of the lengths `counts` counts in half ticks, exact: twice the middle length, or the
/// sum of the middle two where there are two.
fn half_median(counts: &BTreeMap<Tick, u64>) -> Option<i128> {
    // Wider than a count, which a restored state may give any of.
    let n: u128 = counts.values().map(|&c| u128::from(c)).sum();
    // The `k`th length, from 0, in order.
    let nth = |k: u128| {
        let mut seen = 0;
        counts.iter().find_map(|(&t, &c)| {
            seen += u128::from(c);
            (seen > k).then_some(i128::from(t))
        })
    };
    Some(nth(n.checked_sub(1)? / 2)? + nth(n / 2)?)
}

/// The earliest of `ticks`. Every edge asks it of what its decoder holds back.
#[inline]
fn earliest<const N: usize>(ticks: [Option<Tick>; N]) -> Option<Tick> {
    let held = ticks.map(|t| t.unwrap_or(Tick::MAX)).into_iter().min();
    held.filter(|&t| t < Tick::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_decode::{InputDecl, SettingType};

    /// A full map counts a key it lacks at the nearest it holds, the lower of two as near.
    #[test]
    fn a_full_tally_grows_no_more() {
        let mut m = BTreeMap::new();
        assert!(tally(&mut m, 10, 1, false) && tally(&mut m, 20, 2, false));
        assert!(!tally(&mut m, 10, 1, false), "a key it holds");
        assert!(!tally(&mut m, 14, 1, true), "nearer 10");
        assert!(!tally(&mut m, 15, 1, true), "as near both: the lower");
        assert!(!tally(&mut m, 16, 1, true), "nearer 20");
        assert!(!tally(&mut m, 5, 1, true) && !tally(&mut m, 99, 1, true));
        assert_eq!(m.into_iter().collect::<Vec<_>>(), [(10, 5), (20, 4)]);
        let mut empty = BTreeMap::new();
        assert!(
            tally(&mut empty, 7, 1, true),
            "an empty map takes its first key"
        );
    }

    /// A restored state may give each length any count.
    #[test]
    fn a_median_of_any_counts_is_in_range() {
        let of = |counts: &[(Tick, u64)]| half_median(&counts.iter().copied().collect());
        assert_eq!(of(&[]), None);
        assert_eq!(of(&[(70, 1), (73, 1)]), Some(143));
        assert_eq!(of(&[(70, 1), (72, 2)]), Some(144));
        assert_eq!(of(&[(70, u64::MAX), (72, u64::MAX)]), Some(142));
    }

    /// A form that binds a decoder says what each of its ports, settings and upstream inputs is,
    /// and names a list setting's entries.
    #[test]
    fn every_port_setting_and_input_says_what_it_is() {
        let defs = [
            can::factory(),
            swd::factory(),
            jtag::factory(),
            cjtag::factory(),
            jtagdp::factory(),
            adiv5::adi_factory(),
            adiv5::mem_factory(),
            sessions::factory(),
            uart::factory(),
            i2c::factory(),
            smbus::factory(),
            spi::factory(),
            flash::factory(),
            clock::factory(),
        ];
        #[cfg(feature = "recipe")]
        assert_eq!(defs.len(), recipe::registry().decoders.len());
        for d in defs.iter().map(|f| f.definition()) {
            for p in &d.ports {
                assert!(p.about.is_some(), "{} port {}", d.name, p.name);
            }
            for s in &d.settings {
                assert!(s.about.is_some(), "{} setting {}", d.name, s.name);
                if matches!(s.ty, SettingType::List { .. }) {
                    assert!(s.entries.is_some(), "{} setting {}", d.name, s.name);
                }
            }
            for i in &d.inputs {
                if let InputDecl::Upstream(u) = i {
                    assert!(u.about.is_some(), "{} input {}", d.name, u.port);
                }
            }
        }
    }
}
