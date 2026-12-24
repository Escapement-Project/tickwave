//! tickwave's reference protocol decoders, written against `escapement-tickwave-decode`'s public
//! contract alone, as a decoder loaded at run time would be: SWD, with ADIv5 and MEM-AP stacked on
//! it and its sessions summarised on it, JTAG, with JTAG-DP stacked on it and ADIv5 on that,
//! cJTAG, one direction of a UART, I2C, and a clock on any channel. With the `recipe` feature,
//! `recipe::registry` holds them, for a host binding `[[decode]]` tables, with presets of whole
//! stacks and of a UART's two directions.

pub mod adiv5;
pub mod cjtag;
pub mod clock;
pub mod i2c;
pub mod jtag;
pub mod jtagdp;
#[cfg(feature = "recipe")]
pub mod recipe;
pub mod sessions;
pub mod swd;
pub mod uart;

/// Counts `n` at `key` in `map`. Where `full`, a key the map lacks counts at the nearest it holds
/// instead, the lower of two as near, so a map that is full grows no more. Whether it added a key.
pub(crate) fn tally(
    map: &mut std::collections::BTreeMap<escapement_tickwave_decode::Tick, u64>,
    key: escapement_tickwave_decode::Tick,
    n: u64,
    full: bool,
) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_decode::{InputDecl, SettingType};

    /// A full map counts a key it lacks at the nearest it holds, the lower of two as near.
    #[test]
    fn a_full_tally_grows_no_more() {
        let mut m = std::collections::BTreeMap::new();
        assert!(tally(&mut m, 10, 1, false) && tally(&mut m, 20, 2, false));
        assert!(!tally(&mut m, 10, 1, false), "a key it holds");
        assert!(!tally(&mut m, 14, 1, true), "nearer 10");
        assert!(!tally(&mut m, 15, 1, true), "as near both: the lower");
        assert!(!tally(&mut m, 16, 1, true), "nearer 20");
        assert!(!tally(&mut m, 5, 1, true) && !tally(&mut m, 99, 1, true));
        assert_eq!(m.into_iter().collect::<Vec<_>>(), [(10, 5), (20, 4)]);
        let mut empty = std::collections::BTreeMap::new();
        assert!(
            tally(&mut empty, 7, 1, true),
            "an empty map takes its first key"
        );
    }

    /// A form that binds a decoder says what each of its ports, settings and upstream inputs is,
    /// and names a list setting's entries.
    #[test]
    fn every_port_setting_and_input_says_what_it_is() {
        let defs = [
            swd::factory(),
            jtag::factory(),
            cjtag::factory(),
            jtagdp::factory(),
            adiv5::adi_factory(),
            adiv5::mem_factory(),
            sessions::factory(),
            uart::factory(),
            i2c::factory(),
            clock::factory(),
        ];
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
