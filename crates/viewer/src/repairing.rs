//! A repaired copy of a recording cut off, written on a worker.

use std::fs::File;
use std::io::{self, Cursor};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use eframe::egui::Context;
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_format::writer::WriteOptions;
use escapement_tickwave_import::repair::{self, Error};
use escapement_tickwave_words::tr;

use crate::folders::filename;

/// The zstd level for what a repair writes, as `tickwave repair` takes by default.
const LEVEL: i32 = 19;

/// Why no copy of the recording at `path` can be repaired, where none can, after "It can't be
/// repaired: ". Writes nothing.
pub fn unrepairable(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let written_again = || Err::<Cursor<Vec<u8>>, _>(io::Error::other("it can be"));
    let mut on = |_| ControlFlow::Continue(());
    let options = WriteOptions::default();
    match repair::mend(&mut file, "", options, written_again, &mut on) {
        Ok(_) | Err(Error::Io(_) | Error::Stopped) => None,
        Err(Error::Repair(e)) => Some(e.to_string()),
        Err(e @ (Error::Shaped | Error::Damaged { .. })) => Some(format!("it {e}")),
        Err(e) => Some(e.to_string()),
    }
}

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
            return Err(tr!(
                "Choose another file for the copy: {name} stays as it is.",
                name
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
                Err(Error::Stopped) => Err(tr!(
                    "The repair of {name} stopped, and wrote nothing.",
                    name
                )),
                Err(e) => Err(tr!("Could not repair {name}: {why}", name, why = e)),
            }
        });
        Ok(Self {
            from,
            to,
            size,
            read,
            result: started.map_err(|why| tr!("Could not start the repair: {why}", why))?,
        })
    }

    /// How far it has got.
    pub fn line(&self) -> String {
        let read = self.read.load(Ordering::Relaxed);
        let share = (read * 100).checked_div(self.size).unwrap_or(0);
        tr!(
            "Repairing {name}: {share} %",
            name = filename(&self.from),
            share
        )
    }
}
