//! Decoders from WASM modules: `escapement_tickwave_decode::external` over a runtime.
//!
//! A module is untrusted. It's checked, and rewritten to count what it spends ([`meter`]), before
//! any runtime sees it, so the same modules load everywhere and a stuck call ends at the same
//! place everywhere.
//!
//! ```no_run
//! # let bytes = vec![];
//! let mut registry = escapement_tickwave_decode::recipe::Registry::default();
//! let hear = std::sync::Arc::new(|decoder: &str, words: &str| eprintln!("{decoder}: {words}"));
//! escapement_tickwave_external::add(&mut registry, &bytes, hear)?;
//! # Ok::<(), escapement_tickwave_external::Error>(())
//! ```

mod meter;
#[cfg(feature = "native")]
mod native;

use escapement_tickwave_decode::{
    Factory,
    external::{self, ABI, Hear, LoadError, Module},
    recipe::{Entry, Registry},
};
use std::sync::Arc;

pub use meter::{FUEL, FUEL_GLOBAL, MEMORY_AT_MOST, meter};
#[cfg(feature = "native")]
pub use native::Compiled;

/// The largest module read.
pub const MODULE_AT_MOST: usize = 16 << 20;

/// Why a module gives no decoders.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("the module is larger than {} MiB", MODULE_AT_MOST >> 20)]
    TooLarge,
    #[error("it is no module of WebAssembly 2.0: {0}")]
    Compile(String),
    #[error("it imports {module}.{name}. A decoder is given its input and nothing else")]
    Imports { module: String, name: String },
    #[error("it lacks {0}, which a tickwave decoder exports")]
    Lacks(&'static str),
    #[error("it is built for boundary {0}, not {ABI}")]
    Boundary(u32),
    #[error(transparent)]
    Load(#[from] LoadError),
    #[error("the registry has a decoder {0} of major version {1} already")]
    There(String, u32),
}

/// Adds the decoders of the module `bytes` hold to `registry`, each under its own name, to run
/// natively. `hear` is told what one that fails said last. Where any can't be added, none is.
#[cfg(feature = "native")]
pub fn add(registry: &mut Registry, bytes: &[u8], hear: Hear) -> Result<(), Error> {
    add_through(registry, bytes, hear, |metered| {
        Ok(Arc::new(Compiled::new(metered)?))
    })
}

/// As `add`, to run in the runtime that `compile` readies the metered module for.
pub fn add_through(
    registry: &mut Registry,
    bytes: &[u8],
    hear: Hear,
    compile: impl FnOnce(&[u8]) -> Result<Arc<dyn Module>, Error>,
) -> Result<(), Error> {
    let module = compile(&meter(bytes)?)?;
    let decoders = external::decoders(module, &build(bytes), hear)?;
    for d in decoders.iter().map(Factory::definition) {
        if registry.find(&d.name, d.version).is_some() {
            return Err(Error::There(d.name.to_string(), d.version));
        }
    }
    let entry = |f: Factory| Entry::new(f.definition().name.clone(), f);
    registry.decoders.extend(decoders.into_iter().map(entry));
    Ok(())
}

/// What tells a module from any other in a decode record: 64 bits of its digest.
fn build(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex()[..16].to_owned()
}
