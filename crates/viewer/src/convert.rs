//! A capture converted as it opens, as the Open page converts one at once: described, then every
//! channel it offers taken under its own name with the converter's defaults, written into a spool
//! file on a worker with each pass's progress, and opened from there. Cancel stops the pass at its
//! next run of items, and the spool goes with the worker's end. A capture added to a merge is
//! converted the same way.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui;
use escapement_tickwave_import::capture::Capture as Captured;
use escapement_tickwave_import::convert::{self, Pass, Settings, Step};

use crate::capture::Capture;
use crate::capture_list::First;
use crate::capture_words::{
    capture_name, failed, left_out, no_channels, pass_count, pass_label, unread,
};
use crate::explain::Failure;
use crate::files::{CaptureFiles, Kind};
use crate::save::Origin;
use crate::source::{self, Item, Source};
use crate::spool;

/// How far a conversion has got, which the toolbar's line says, and the flag Cancel sets.
pub struct Progress {
    ctx: egui::Context,
    stop: Arc<AtomicBool>,
    /// The pass under way, in words, once one has started.
    pass: Mutex<Option<String>>,
    /// The passes are a merge's, whose Encode says "Merging".
    merging: AtomicBool,
    taken: Arc<AtomicU64>,
    total: AtomicU64,
    /// Where a test holds each pass once it has said what it is, and how many passes started.
    #[cfg(test)]
    gate: Option<Arc<crate::testing::Gate>>,
    #[cfg(test)]
    pub started: std::sync::atomic::AtomicUsize,
}

impl Progress {
    pub fn new(ctx: &egui::Context) -> Arc<Self> {
        Arc::new(Self {
            ctx: ctx.clone(),
            stop: Arc::new(AtomicBool::new(false)),
            pass: Mutex::new(None),
            merging: AtomicBool::new(false),
            taken: Arc::new(AtomicU64::new(0)),
            total: AtomicU64::new(0),
            #[cfg(test)]
            gate: None,
            #[cfg(test)]
            started: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    /// A conversion whose every pass waits at `gate` once it has started.
    #[cfg(test)]
    pub fn gated(ctx: &egui::Context, gate: Option<Arc<crate::testing::Gate>>) -> Arc<Self> {
        let mut progress = Arc::into_inner(Self::new(ctx)).expect("held once");
        progress.gate = gate;
        Arc::new(progress)
    }

    /// The passes from here on are a merge's.
    pub fn merging(&self) {
        self.merging.store(true, Ordering::Relaxed);
    }

    /// Stops the conversion at the pass's next run of items.
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// What the toolbar's line says: the pass under way and, once it has taken items, how many of
    /// how many; "Starting" before the first pass.
    pub fn line(&self) -> String {
        let pass = self.pass.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let taken = self.taken.load(Ordering::Relaxed);
        match pass {
            None => "Starting".into(),
            Some(pass) if taken == 0 => pass,
            Some(pass) => {
                let total = self.total.load(Ordering::Relaxed);
                format!("{pass} {}", pass_count(taken, total))
            }
        }
    }
}

impl convert::Progress for Progress {
    fn start(&self, pass: Pass<'_>, total: u64) -> Step {
        let merging = self.merging.load(Ordering::Relaxed);
        *self.pass.lock().unwrap_or_else(|e| e.into_inner()) = Some(pass_label(pass, merging));
        self.total.store(total, Ordering::Relaxed);
        self.taken.store(0, Ordering::Relaxed);
        self.ctx.request_repaint();
        #[cfg(test)]
        {
            self.started.fetch_add(1, Ordering::Relaxed);
            if let Some(gate) = &self.gate {
                gate.pass();
            }
        }
        let (taken, ctx) = (Arc::clone(&self.taken), self.ctx.clone());
        Arc::new(move |n| {
            taken.fetch_add(n, Ordering::Relaxed);
            ctx.request_repaint();
        })
    }

    fn stop(&self) -> Option<Arc<AtomicBool>> {
        Some(Arc::clone(&self.stop))
    }
}

/// Stops the conversion it holds when it is dropped: with the open it belongs to, put away by
/// Cancel or by another open.
pub struct Converting(pub Arc<Progress>);

impl Drop for Converting {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// Why a capture wasn't converted, which the Open page and Add each say in their words.
pub enum Unconverted {
    /// Its reader refused it, saying why.
    Unread(String),
    /// It offers no channel tickwave can take: what its reader left out, and why.
    Empty(Vec<(String, String)>),
    /// The conversion failed or was stopped, saying why.
    Failed(String),
}

/// The capture `chosen` names among `items`, converted into a spool file in `spools`: the
/// recording's source, and what the capture offered and its conversion found. `cancelled` is the
/// open's own flag, which Cancel sets too.
pub fn convert(
    chosen: &CaptureFiles,
    items: &[Item],
    spools: &Path,
    progress: &Progress,
    cancelled: &AtomicBool,
) -> Result<(Source, First), Unconverted> {
    let files: Vec<&Item> = chosen.files.iter().map(|&i| &items[i]).collect();
    let first = files.first().map_or("", |f| f.name.as_str());
    let Some(lead) = files.first() else {
        return Err(Unconverted::Empty(Vec::new()));
    };
    let unread = |why: &dyn std::fmt::Display| Unconverted::Unread(why.to_string());
    let mut inputs = Vec::with_capacity(files.len());
    for file in &files {
        inputs.push(file.input().map_err(|e| unread(&e))?);
    }
    let captured = match chosen.kind {
        Kind::Saleae => Captured::Saleae(inputs),
        Kind::Sigrok | Kind::Vcd => {
            let (_, input) = inputs.swap_remove(0);
            let name = first.to_owned();
            match chosen.kind {
                Kind::Sigrok => Captured::Sigrok { name, input },
                _ => Captured::Vcd { name, input },
            }
        }
    };
    let described = captured.describe().map_err(|e| unread(&e))?;
    if described.channels.is_empty() {
        let skipped = (described.skipped.iter())
            .map(|s| (s.name.clone(), s.reason.clone()))
            .collect();
        return Err(Unconverted::Empty(skipped));
    }
    if cancelled.load(Ordering::Relaxed) {
        return Err(Unconverted::Failed("the conversion was stopped".into()));
    }
    let channels: Vec<(String, String)> = (described.channels.iter())
        .map(|c| (c.name.clone(), c.name.clone()))
        .collect();
    let failed = |e: &dyn std::fmt::Display| Unconverted::Failed(e.to_string());
    let mut spool = spool::create(spools).map_err(|e| failed(&e))?;
    let started = Instant::now();
    let converted = captured
        .convert(
            &channels,
            None,
            &Settings::default(),
            progress,
            spool.as_file_mut(),
        )
        .map_err(|e| failed(&e))?;
    let seconds = started.elapsed().as_secs_f64();
    let size = (spool.as_file().metadata()).map_or(0, |m| m.len());
    let recording = format!("{}.tickwave", chosen.stem);
    let converted_source = source::Converted {
        spool,
        name: recording.clone(),
        beside: lead.beside(chosen.kind == Kind::Saleae),
    };
    let first = First {
        kind: chosen.kind,
        name: capture_name(chosen.kind, &chosen.stem, first),
        recording,
        described,
        found: (converted.codes, size, seconds),
        origin: Arc::new(Origin {
            captured,
            _files: items.to_vec(),
        }),
    };
    Ok((Source::Converted(Arc::new(converted_source)), first))
}

/// The capture `chosen` names among `items`, converted into a spool file in `spools` and opened,
/// with what it offered and what its conversion found; or why not, in the Open page's words.
/// `cancelled` is the open's own flag, which Cancel sets too.
pub fn open(
    ctx: &egui::Context,
    chosen: &CaptureFiles,
    items: &[Item],
    spools: &Path,
    progress: &Progress,
    cancelled: &AtomicBool,
) -> Result<Capture, Failure> {
    let first = chosen.files.first().map_or("", |&i| items[i].name.as_str());
    let name = capture_name(chosen.kind, &chosen.stem, first);
    let message = match convert(chosen, items, spools, progress, cancelled) {
        Ok((source, first)) => {
            let mut capture = Capture::open_source(ctx, source, None)?;
            capture.start_shaping(first);
            return Ok(capture);
        }
        Err(Unconverted::Unread(why)) => unread(chosen.kind, first, &why),
        Err(Unconverted::Empty(skipped)) => {
            let words = [no_channels(&name), left_out(&skipped)];
            words.join(" ").trim_end().to_owned()
        }
        Err(Unconverted::Failed(why)) => failed(&why, false),
    };
    Err(Failure::Other { message })
}

#[cfg(test)]
mod tests {
    use escapement_tickwave_import::convert::{Pass, Progress as _};

    use super::Progress;

    /// The toolbar's line: "Starting", then each pass in the Open page's words, with how far it
    /// has got once it has taken items, counted afresh for each pass.
    #[test]
    fn the_line_says_each_pass_and_how_far_it_has_got() {
        let progress = Progress::new(&eframe::egui::Context::default());
        assert_eq!(progress.line(), "Starting");
        let step = progress.start(Pass::Codes("VTREF"), 50_000);
        assert_eq!(progress.line(), "Looking for exact codes in VTREF");
        step(12_000);
        step(345);
        assert_eq!(
            progress.line(),
            "Looking for exact codes in VTREF 12,345 of 50,000"
        );
        let step = progress.start(Pass::Encode, 3);
        assert_eq!(progress.line(), "Encoding");
        step(1);
        assert_eq!(progress.line(), "Encoding 1 of 3");
        assert!(
            progress
                .stop()
                .is_some_and(|s| !s.load(std::sync::atomic::Ordering::Relaxed))
        );
        progress.cancel();
        assert!(
            progress
                .stop()
                .is_some_and(|s| s.load(std::sync::atomic::Ordering::Relaxed))
        );
    }
}
