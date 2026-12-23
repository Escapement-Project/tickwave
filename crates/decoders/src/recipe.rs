//! This crate's decoders as a registry that binds recipes (`escapement_tickwave_decode::recipe`),
//! with recipes in `recipes/` as its presets.

use crate::{adiv5, cjtag, clock, jtag, jtagdp, sessions, swd, uart};
use escapement_tickwave_decode::recipe::{Entry, Preset, Recipe, Registry};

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

/// This crate's decoders, and its presets.
pub fn registry() -> Registry {
    Registry {
        decoders: vec![
            Entry::new(swd::definition(), "SWD", swd::Swd::factory)
                .with_restorer(swd::Swd::restorer),
            Entry::new(jtag::definition(), "JTAG", jtag::Jtag::factory)
                .with_restorer(jtag::Jtag::restorer),
            Entry::new(cjtag::definition(), "cJTAG", cjtag::Cjtag::factory)
                .with_restorer(cjtag::Cjtag::restorer),
            Entry::new(jtagdp::definition(), "JTAG-DP", |_| {
                jtagdp::JtagDp::factory()
            })
            .with_restorer(|_| jtagdp::JtagDp::restorer()),
            Entry::new(adiv5::adi_definition(), "ADIv5", |_| adiv5::Adi::factory())
                .with_restorer(|_| adiv5::Adi::restorer()),
            Entry::new(adiv5::mem_definition(), "MEM-AP", |_| adiv5::Mem::factory())
                .with_restorer(|_| adiv5::Mem::restorer()),
            Entry::new(sessions::definition(), "SWD sessions", |_| {
                sessions::Sessions::factory()
            })
            .with_restorer(|_| sessions::Sessions::restorer()),
            Entry::new(uart::definition(), "UART", uart::Uart::factory)
                .with_restorer(uart::Uart::restorer),
            Entry::new(clock::definition(), "Clock", clock::Clock::factory)
                .with_restorer(clock::Clock::restorer),
        ],
        presets: (PRESETS.iter())
            .map(|&(name, text)| Preset {
                name: name.to_owned(),
                recipe: Recipe::parse(text).expect("a shipped recipe reads"),
            })
            .collect(),
    }
}
