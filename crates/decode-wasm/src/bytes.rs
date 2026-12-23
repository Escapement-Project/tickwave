//! The bounds on what the decode worker keeps of a recording's bytes (`Held`).

pub use escapement_tickwave_view::{Fetch, Held};

/// The most the held ranges keep, past the decode record's, unless a session asks for another
/// bound: as much as the view crate's cache of decoded blocks.
pub const KEEP_AT_MOST: usize = 64 << 20;

/// The least a session's bound may be: below it, the ranges an open reads first would be let go
/// before the open had read them.
pub const KEEP_AT_LEAST: usize = 1 << 20;
