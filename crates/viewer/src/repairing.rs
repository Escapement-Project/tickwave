//! A repaired copy of a recording cut off, written on a worker.

use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use eframe::egui::Context;
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_import::repair::{self, Error};

use crate::folders::filename;

/// The zstd level for what a repair writes, as `tickwave repair` takes by default.
const LEVEL: i32 = 19;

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

impl Repairing {
    /// Writes a repaired copy of the recording at `from` to `to`, or says why it can't. `from` is
    /// only read: a `to` that names it is refused.
    pub fn start(ctx: &Context, from: PathBuf, to: PathBuf) -> Result<Self, String> {
        let name = filename(&from);
        if escapement_tickwave_files::same_file(&from, &to) {
            return Err(format!(
                "Choose another file for the copy: {name} stays as it is."
            ));
        }
        let size = std::fs::metadata(&from).map_or(0, |m| m.len());
        let read = Arc::new(AtomicU64::new(0));
        let (worker_from, worker_to) = (from.clone(), to.clone());
        let (worker_read, worker_ctx) = (Arc::clone(&read), ctx.clone());
        let started = Pending::cancellable(ctx, "tickwave repair", move |stop| {
            let mut progress = |n| {
                worker_read.store(n, Ordering::Relaxed);
                worker_ctx.request_repaint();
                match stop.load(Ordering::Relaxed) {
                    true => ControlFlow::Break(()),
                    false => ControlFlow::Continue(()),
                }
            };
            match repair::repair_file(&worker_from, &worker_to, LEVEL, &mut progress) {
                Ok(_) => Ok(()),
                Err(e @ (Error::Shaped | Error::Damaged { .. })) => Err(format!("{name} {e}")),
                Err(Error::Stopped) => {
                    Err(format!("The repair of {name} stopped, and wrote nothing."))
                }
                Err(e) => Err(format!("Could not repair {name}: {e}")),
            }
        });
        Ok(Self {
            from,
            to,
            size,
            read,
            result: started.map_err(|why| format!("Could not start the repair: {why}"))?,
        })
    }

    /// How far it has got.
    pub fn line(&self) -> String {
        let read = self.read.load(Ordering::Relaxed);
        let share = (read * 100).checked_div(self.size).unwrap_or(0);
        format!("Repairing {}: {share} %", filename(&self.from))
    }
}
