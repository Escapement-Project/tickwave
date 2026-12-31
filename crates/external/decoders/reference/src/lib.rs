//! tickwave's own decoders as a module, each named `ref/<its name>`: what the tests and the bench
//! hold to the same decoders built in.

use escapement_tickwave_decode::{Factory, InputDecl, export_decoders};
use escapement_tickwave_decoders::{
    adiv5, can, cjtag, clock, flash, i2c, jtag, jtagdp, sessions, smbus, spi, swd, uart,
};

/// `f` under a name of its own. It reads what it did, and what this module has of the same.
fn renamed(f: Factory) -> Factory {
    let mut d = (**f.definition()).clone();
    d.name = format!("ref/{}", d.name).into();
    for i in &mut d.inputs {
        if let InputDecl::Upstream(u) = i {
            let ours: Vec<_> = u.from.iter().map(|n| format!("ref/{n}").into()).collect();
            u.from.extend(ours);
        }
    }
    Factory::by_input(d, move |_| f.clone())
}

export_decoders!(
    renamed(swd::factory()),
    renamed(adiv5::adi_factory()),
    renamed(adiv5::mem_factory()),
    renamed(sessions::factory()),
    renamed(jtag::factory()),
    renamed(jtagdp::factory()),
    renamed(cjtag::factory()),
    renamed(uart::factory()),
    renamed(i2c::factory()),
    renamed(smbus::factory()),
    renamed(can::factory()),
    renamed(spi::factory()),
    renamed(flash::factory()),
    renamed(clock::factory()),
);
