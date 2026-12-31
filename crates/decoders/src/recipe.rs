//! This crate's decoders as a registry that binds recipes (`escapement_tickwave_decode::recipe`),
//! with recipes in `recipes/` as its presets.

use crate::{adiv5, can, cjtag, clock, flash, i2c, jtag, jtagdp, sessions, smbus, spi, swd, uart};
use escapement_tickwave_decode::recipe::{Entry, Preset, Recipe, Registry};

/// The presets: each `recipes/` file a whole stack, or a UART's two directions side by side, by the
/// name it is offered under.
const PRESETS: [(&str, &str); 6] = [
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
    ("I2C, SMBus", include_str!("../recipes/smbus.toml")),
    ("SPI, Flash", include_str!("../recipes/flash.toml")),
];

/// This crate's decoders, and its presets.
pub fn registry() -> Registry {
    Registry {
        decoders: vec![
            Entry::new("SWD", swd::factory()),
            Entry::new("JTAG", jtag::factory()),
            Entry::new("cJTAG", cjtag::factory()),
            Entry::new("JTAG-DP", jtagdp::factory()),
            Entry::new("ADIv5", adiv5::adi_factory()),
            Entry::new("MEM-AP", adiv5::mem_factory()),
            Entry::new("SWD sessions", sessions::factory()),
            Entry::new("UART", uart::factory()),
            Entry::new("I2C", i2c::factory()),
            Entry::new("SMBus", smbus::factory()),
            Entry::new("CAN", can::factory()),
            Entry::new("SPI", spi::factory()),
            Entry::new("Serial flash", flash::factory()),
            Entry::new("Clock", clock::factory()),
        ],
        presets: (PRESETS.iter())
            .map(|&(name, text)| Preset {
                name: name.to_owned(),
                recipe: Recipe::parse(text).expect("a shipped recipe reads"),
            })
            .collect(),
    }
}
