//! What runs on a worker, in the place that waits for it.

use escapement_tickwave_desktop::{Pending, Stopped};

/// Puts a job that has `started` in `slot`, or gives why it hasn't.
pub fn start<J>(slot: &mut Option<J>, started: Result<J, String>) -> Option<String> {
    match started {
        Ok(job) => {
            *slot = Some(job);
            None
        }
        Err(why) => Some(why),
    }
}

/// What the job in `slot` gave, once it has, the job taken out of the slot with it.
pub fn landed<J, T>(
    slot: &mut Option<J>,
    pending: impl Fn(&J) -> &Pending<T>,
) -> Option<(J, Result<T, Stopped>)> {
    let done = pending(slot.as_ref()?).poll()?;
    slot.take().map(|job| (job, done))
}
