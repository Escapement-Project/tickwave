//! What a reader can add to the analyses, as both viewers' list of decoders has it.

use escapement_tickwave_decode::recipe::{Input, Recipe, Registry};
use escapement_tickwave_words::tr;

use super::{Running, not_bound, on_channels, preset_says, table_of};

/// One of them.
#[derive(Clone, Debug)]
pub struct Offer {
    pub adds: Adds,
    /// What it's called, and what stands beside that: the channels that are named for its wires, or
    /// what a preset holds.
    pub says: String,
    pub hint: Option<String>,
    /// Its tables, on the channels that a form starts them on (`on_channels`).
    pub tables: Recipe,
}

/// Decoders and presets by their places in the registry, an analysis by its lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adds {
    /// A decoder that reads wires.
    Decoder(usize),
    /// A decoder that reads what another here found.
    Reader {
        decoder: usize,
        of: usize,
    },
    Preset(usize),
}

impl Running {
    /// What can be added to `recipe`, the analyses as the reader has them, a channel being called
    /// what `shown` gives: what the channels are named for first, then the decoders that read an
    /// analysis here, then the rest. A preset is offered while it holds a decoder not here already.
    pub fn offers<'a>(
        &'a self,
        registry: &Registry,
        recipe: &Recipe,
        shown: impl Fn(&'a str) -> &'a str + Copy,
    ) -> Vec<Offer> {
        let started =
            |r: &Recipe| on_channels(r, registry, &self.channels, shown, |c| self.edges_of(c));
        let named = |r: &Recipe| self.named_for(r, registry, recipe, shown);
        let (mut first, mut rest) = (vec![], vec![]);
        for (k, entry) in registry.decoders.iter().enumerate() {
            let d = entry.definition();
            if d.wire_input().is_none() {
                continue;
            }
            let alone = Recipe {
                analyses: vec![table_of(d, vec![])],
            };
            let on = named(&alone);
            let offer = Offer {
                adds: Adds::Decoder(k),
                says: entry.label.clone(),
                hint: on.as_ref().map(|on| on.join(" ")),
                tables: started(&alone),
            };
            if on.is_some() { &mut first } else { &mut rest }.push(offer);
        }
        for (k, preset) in registry.presets.iter().enumerate() {
            let tables = started(&preset.recipe);
            if not_bound(recipe, &tables, registry).is_err() {
                continue;
            }
            let offer = Offer {
                adds: Adds::Preset(k),
                says: preset.name.clone(),
                hint: Some(preset_says(&preset.recipe)),
                tables,
            };
            let on = named(&preset.recipe).is_some();
            if on { &mut first } else { &mut rest }.push(offer);
        }
        first.extend(self.readers(registry, recipe));
        first.append(&mut rest);
        first
    }

    fn readers(&self, registry: &Registry, recipe: &Recipe) -> impl Iterator<Item = Offer> {
        (self.fits(registry, recipe).into_iter()).map(|(of, decoder, port)| {
            let (lane, entry) = (&self.lanes[of], &registry.decoders[decoder]);
            let reads = Input::Analysis(self.host.name(lane.id).to_owned());
            Offer {
                adds: Adds::Reader { decoder, of },
                says: tr!("{label} on {name}", label = entry.label, name = lane.name),
                hint: None,
                tables: Recipe {
                    analyses: vec![table_of(entry.definition(), vec![(port, reads)])],
                },
            }
        })
    }

    /// The channels, as `shown` gives them, whose names put them on the wires of `tables`: None
    /// unless every wire it needs has one and nothing in `recipe` reads any of them. One channel
    /// says too little: "RX" is a UART's as much as CAN's.
    fn named_for<'a>(
        &'a self,
        tables: &Recipe,
        registry: &Registry,
        recipe: &Recipe,
        shown: impl Fn(&'a str) -> &'a str + Copy,
    ) -> Option<Vec<&'a str>> {
        let on = tables.on_channels(registry, &self.channels, shown);
        let mut named = vec![];
        for a in &on.analyses {
            let reads = |i: &Input| matches!(i, Input::Analysis(_));
            if a.inputs.iter().any(|(_, i)| reads(i)) {
                continue;
            }
            let d = registry.find(&a.decoder, a.version)?.definition();
            let given = |p: &str| a.inputs.iter().any(|(n, _)| n == p);
            if !(d.ports.iter()).all(|p| p.optional || given(&p.name)) {
                return None;
            }
            for (_, i) in &a.inputs {
                let Input::Channel(c) = i else { continue };
                let c = self.channels.iter().find(|x| *x == c)?;
                named.push(c.as_str());
            }
        }
        let read = |c: &&str| {
            let mut inputs = recipe.analyses.iter().flat_map(|a| &a.inputs);
            inputs.any(|(_, i)| matches!(i, Input::Channel(x) if x == c))
        };
        let free = named.len() > 1 && !named.iter().any(read);
        free.then(|| named.into_iter().map(shown).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::super::DecodeOptions;
    use super::super::tests::{WIRE, swd_open};
    use super::*;
    use escapement_tickwave_decoders::recipe::registry;

    /// What can be added over a recording of these channels, D7 called "sda", and what stands beside
    /// each.
    fn offers(channels: &[&str], recipe: &str) -> Vec<(String, Option<String>)> {
        let (registry, recipe) = (registry(), Recipe::parse(recipe).unwrap());
        let mut r =
            Running::bind(&swd_open, &registry, &recipe, &DecodeOptions::default()).unwrap();
        r.channels = channels.iter().map(|&c| c.to_owned()).collect();
        let shown = |c| if c == "D7" { "sda" } else { c };
        (r.offers(&registry, &recipe, shown).into_iter())
            .map(|o| (o.says, o.hint))
            .collect()
    }

    /// Two channels at least say a decoder is meant, and every wire it needs has one.
    #[test]
    fn what_the_channels_are_named_for_comes_first() {
        let (says, hint) = &offers(&["D0", "bus/SCL", "D7"], "")[0];
        assert_eq!((&**says, hint.as_deref()), ("I2C", Some("bus/SCL sda")));
        assert_eq!(offers(&["TX", "RX"], "")[0].0, "UART, both directions");
        let plain = offers(&["D0", "D1"], "");
        assert_eq!(plain[0].1, None);
        for channels in [["RX", "D1"], ["TCK", "TMS"]] {
            assert_eq!(offers(&channels, ""), plain, "{channels:?}");
        }
    }

    #[test]
    fn then_what_reads_an_analysis_here_and_then_the_rest() {
        let all = offers(&["SWCLK", "SWDIO", "SCL", "SDA"], WIRE);
        let place = |says: &str| all.iter().position(|o| o.0 == says).expect(says);
        assert_eq!(place("I2C"), 0, "{all:?}");
        assert!(place("I2C") < place("ADIv5 on SWD"), "{all:?}");
        // Its wires are read already.
        assert!(place("ADIv5 on SWD") < place("SWD"), "{all:?}");
        assert!(
            place("ADIv5 on SWD") < place("SWD, ADIv5, MEM-AP"),
            "{all:?}"
        );
    }
}
