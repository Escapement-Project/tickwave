//! This crate's decoders as a registry that binds recipes (`escapement_tickwave_decode::recipe`),
//! with recipes in `recipes/` as its presets.

use crate::{adiv5, cjtag, clock, jtag, jtagdp, sessions, swd, uart};
use escapement_tickwave_decode::Definition;
use escapement_tickwave_decode::contract::run::{self, Makes};
use escapement_tickwave_decode::recipe::{Entry, Preset, Recipe, Registry};
use std::sync::Arc;

/// The presets: each `recipes/` file a whole stack, or a UART's two directions side by side, by the
/// name it is offered under.
const PRESETS: [(&str, &str); 4] = [
    ("SWD, ADIv5, MEM-AP", include_str!("../recipes/swd.toml")),
    (
        "JTAG, JTAG-DP, ADIv5, MEM-AP",
        include_str!("../recipes/jtag-adi.toml"),
    ),
    (
        "cJTAG, JTAG, JTAG-DP, ADIv5, MEM-AP",
        include_str!("../recipes/cjtag-adi.toml"),
    ),
    (
        "UART, both directions",
        include_str!("../recipes/uart.toml"),
    ),
];

/// A decoder, which needs no window: the host reads its input for it.
fn entry(definition: Arc<Definition>, label: &str, makes: fn() -> Makes) -> Entry {
    Entry::new(definition, label, move |_| makes().factory).with_restorer(move |_| makes().restorer)
}

/// This crate's decoders, and its presets.
pub fn registry() -> Registry {
    Registry {
        decoders: vec![
            entry(swd::definition(), "SWD", run::edges::<swd::Swd>),
            entry(jtag::definition(), "JTAG", jtag::makes),
            entry(cjtag::definition(), "cJTAG", run::edges::<cjtag::Cjtag>),
            entry(
                jtagdp::definition(),
                "JTAG-DP",
                run::items::<jtagdp::JtagDp>,
            ),
            entry(adiv5::adi_definition(), "ADIv5", run::items::<adiv5::Adi>),
            entry(adiv5::mem_definition(), "MEM-AP", run::items::<adiv5::Mem>),
            entry(
                sessions::definition(),
                "SWD sessions",
                run::items::<sessions::Sessions>,
            ),
            entry(uart::definition(), "UART", run::frames::<uart::Uart>),
            entry(clock::definition(), "Clock", run::edges::<clock::Clock>),
        ],
        presets: (PRESETS.iter())
            .map(|&(name, text)| Preset {
                name: name.to_owned(),
                recipe: Recipe::parse(text).expect("a shipped recipe reads"),
            })
            .collect(),
    }
}
