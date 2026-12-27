//! A repaired copy of a recording cut off, written on a worker.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use escapement_tickwave_desktop::Pending;

/// The zstd level for what a repair writes, as `tickwave repair` takes by default.
pub const REPAIR_LEVEL: i32 = 19;

/// A repaired copy being written: of the file at `from`, `size` bytes, into `to`, `read` the bytes
/// of `from` read so far in the pass under way.
pub struct Repairing {
    pub from: PathBuf,
    pub to: PathBuf,
    pub size: u64,
    pub read: Arc<AtomicU64>,
    /// The words to show where it fails.
    pub result: Pending<Result<(), String>>,
}
