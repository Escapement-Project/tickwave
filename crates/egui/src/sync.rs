//! What the threads of a viewer and a decode share.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LockResult, PoisonError};

/// The guard, also where a thread panicked with the lock held: a frame draws what there is.
pub(crate) fn unpoisoned<G>(guard: LockResult<G>) -> G {
    guard.unwrap_or_else(PoisonError::into_inner)
}

/// Raises the flag that cancels the job `running`, if one is.
pub(crate) fn cancel(running: Option<&Arc<AtomicBool>>) {
    if let Some(cancel) = running {
        cancel.store(true, Ordering::Relaxed);
    }
}
