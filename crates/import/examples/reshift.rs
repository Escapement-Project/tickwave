//! A recording written again with a finest overview level of its caller's choosing for every
//! channel, its content unchanged: for a fixture whose finest level sits in overview blocks, which
//! the converter's density rule would not give it.
//!
//!     cargo run -p escapement-tickwave-import --example reshift -- IN OUT SHIFT

use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use escapement_tickwave_format::encode::{Bundle, Options, encode};
use escapement_tickwave_import::recording::{read_bundled, rewrite_check};

#[derive(Parser)]
struct Args {
    input: PathBuf,
    output: PathBuf,
    /// The finest overview level's shift, for every channel.
    shift: u8,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let input: Arc<dyn escapement_tickwave_import::input::Input> =
        Arc::new(std::fs::read(&args.input)?);
    if let Some(why) = rewrite_check(&*input, "reshifting")? {
        return Err(why.into());
    }
    let (header, bundled, recording) = read_bundled(input)?;
    let out = encode(recording, &{
        let mut o = Options::default();
        o.title = header.title.clone();
        o.meta = header.meta.clone();
        o.analog = header.channels.iter().map(|c| c.coding()).collect();
        o.overview_shift = Some(args.shift);
        o.bundle = bundled.map(Bundle::Files);
        o
    })?;
    std::fs::write(&args.output, out)?;
    Ok(())
}
