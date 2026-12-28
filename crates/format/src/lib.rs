//! tickwave's recording format: the model of a recording's content, the file's records, footer
//! and paged index, the sans-io writer and readers, and the encoder, verifier, repairer and
//! re-cutter over them.
//!
//! No module needs one that needs it, so the crate reads from the bottom up:
//!
//! 1. `model`: what a recording holds, whatever file it's in. `mapping` puts a channel's own ticks
//!    on the recording's axis.
//! 2. `header`: what a file says about itself. `record`: how it frames everything else.
//! 3. `index`: where each block is. `samples` and `overview`: what's in one.
//! 4. `decode`: reading any part of a finished file. `reader`: reading one in order, as it's
//!    written. `parts`: its annotations.
//! 5. `writer`, then what's built on it: `encode`, `repair`, `recut` and `bundle`. `cut` makes a
//!    recorder's samples the edges a writer takes.

#[cfg(feature = "annotations")]
pub mod annotations;
pub mod auxiliary;
#[cfg(feature = "encode")]
pub mod bundle;
pub mod codec;
pub mod compress;
#[cfg(feature = "encode")]
pub mod cut;
pub mod decode;
pub mod decode_record;
#[cfg(feature = "edit")]
pub mod edit;
#[cfg(feature = "encode")]
pub mod encode;
pub mod error;
pub mod hash;
pub mod header;
pub mod index;
pub mod inflate;
mod json;
pub mod mapping;
pub mod model;
pub mod overview;
pub mod parts;
pub mod reader;
pub mod record;
#[cfg(feature = "encode")]
pub mod recut;
#[cfg(feature = "encode")]
pub mod repair;
pub mod samples;
pub mod shared;
#[cfg(feature = "encode")]
pub mod snapshot;
pub mod times;
pub mod units;
pub mod verify;
#[cfg(feature = "encode")]
pub mod writer;

// Its first example writes a recording.
#[cfg(all(doctest, feature = "encode"))]
#[doc = include_str!("../README.md")]
pub struct Readme;
