//! Channels read side by side.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;

/// How many threads there are at most. Each holds the blocks it reads, and more than four gain little.
const MOST: usize = 4;

/// What `each` gives for every number under `count`, in their order.
pub fn side_by_side<T: Send>(count: usize, each: impl Fn(usize) -> T + Sync) -> Vec<T> {
    // One where there are no threads to be had.
    let cores = thread::available_parallelism().map_or(1, usize::from);
    let threads = cores.min(MOST).min(count);
    if threads < 2 {
        return (0..count).map(each).collect();
    }
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::with_capacity(count));
    let work = || {
        while let i = next.fetch_add(1, Ordering::Relaxed)
            && i < count
        {
            let one = each(i);
            let mut done = done.lock().unwrap_or_else(PoisonError::into_inner);
            done.push((i, one));
        }
    };
    thread::scope(|scope| {
        for _ in 1..threads {
            // Without it the others do its part.
            let _ = thread::Builder::new().spawn_scoped(scope, work);
        }
        work();
    });
    let mut done = done.into_inner().unwrap_or_else(PoisonError::into_inner);
    done.sort_unstable_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}
