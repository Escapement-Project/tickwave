//! Save: a shaped capture written as a recording where the reader chose, as the Open page's Save
//! gives one. With the list and the view as the first conversion left them, the recording that
//! conversion wrote; otherwise the capture converted again with the list's settings and the view's
//! moves and trims. It goes to `<destination>.partial` first, which takes its place once whole, so
//! a Save that fails or is cancelled leaves nothing.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use escapement_tickwave_import::capture::{Capture as Captured, Described};
use escapement_tickwave_import::convert::{Error, Keep, Settings};
use escapement_tickwave_import::saleae::SampleRate;

use crate::annotation_bundle;
use crate::capture::Capture;
use crate::capture_words::{failed, stored, took};
use crate::convert::Progress;
use crate::source::{Item, Source};

/// The capture a recording was converted from, kept for Save to convert again: its reader, and
/// the files it reads.
pub struct Origin {
    pub captured: Captured,
    /// Held, never read: a zip's deflated file is the spool file `captured` maps, which goes with
    /// the last item holding it.
    pub _files: Vec<Item>,
}

/// What Save converts the capture with: the list's settings and the view's moves and trims, as the
/// Open page's Save sends them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    /// Each channel taken, its name in the capture and its name as typed, in the list's order.
    pub channels: Vec<(String, String)>,
    /// A Saleae export's sample rate as typed, where it records none.
    pub rate: Option<String>,
    pub title: Option<String>,
    pub meta: Vec<(String, String)>,
    pub level: i32,
    pub block_kib: u32,
    /// A unit typed for an analog channel, by its name as typed, where it isn't the capture's.
    pub units: Vec<(String, String)>,
    /// Each channel moved, by its name as typed, by a time as its Time field writes one.
    pub offsets: Vec<(String, String)>,
    pub keeps: Vec<Keep>,
}

impl Chosen {
    /// As the first conversion took the capture `described` offered: every channel under its own
    /// name, the converter's defaults.
    pub fn first(described: &Described) -> Self {
        let defaults = Settings::default();
        Self {
            channels: (described.channels.iter())
                .map(|c| (c.name.clone(), c.name.clone()))
                .collect(),
            rate: None,
            title: None,
            meta: Vec::new(),
            level: defaults.level,
            block_kib: defaults.block_kib,
            units: Vec::new(),
            offsets: Vec::new(),
            keeps: Vec::new(),
        }
    }

    pub fn settings(&self) -> Settings {
        Settings {
            title: self.title.clone(),
            meta: self.meta.iter().cloned().collect(),
            level: self.level,
            block_kib: self.block_kib,
            units: self.units.clone(),
            offsets: self.offsets.clone(),
            keeps: self.keeps.clone(),
        }
    }
}

/// The recording Save wrote, opened, and what its conversion found.
pub struct Written {
    pub capture: Capture,
    pub took: String,
    pub stored: String,
}

/// `<destination>.partial`, which goes unless the save puts it in place.
struct Partial {
    path: PathBuf,
    placed: bool,
}

impl Partial {
    fn beside(destination: &Path) -> Self {
        let mut path = destination.as_os_str().to_owned();
        path.push(".partial");
        Self {
            path: path.into(),
            placed: false,
        }
    }

    /// Puts it at `destination`, over whatever is there.
    fn place(mut self, destination: &Path) -> std::io::Result<()> {
        fs::rename(&self.path, destination)?;
        self.placed = true;
        Ok(())
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if !self.placed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// What Save writes: `chosen` from `origin`, or, where `first` holds the first conversion's
/// recording and what it found, that recording as it is; with `bundle`'s files bundled in it
/// where it has some.
pub struct Plan {
    pub origin: std::sync::Arc<Origin>,
    pub chosen: Chosen,
    pub first: Option<(File, String, String)>,
    pub bundle: Option<BTreeMap<String, String>>,
    pub destination: PathBuf,
}

/// Writes `plan` and opens what it wrote, saying why not in the Open page's words where the
/// conversion fails. `progress` counts the conversion's passes; `cancelled` is the job's own flag,
/// which Cancel sets with `progress`'s.
pub fn save(
    ctx: &eframe::egui::Context,
    plan: Plan,
    progress: &Progress,
    cancelled: &AtomicBool,
) -> Result<Written, String> {
    let Plan {
        origin,
        chosen,
        first,
        bundle,
        destination,
    } = plan;
    let name = crate::source::filename(&destination);
    let could_not = |why: &dyn std::fmt::Display| format!("Could not save {name}: {why}");
    let partial = Partial::beside(&destination);
    let mut out = File::create(&partial.path).map_err(|e| could_not(&e))?;
    let (took_words, stored_words) = match first {
        Some((mut from, took_words, stored_words)) => {
            std::io::copy(&mut from, &mut out).map_err(|e| could_not(&e))?;
            (took_words, stored_words)
        }
        None => {
            let rate = (chosen.rate.as_deref())
                .map(str::parse::<SampleRate>)
                .transpose()
                .map_err(|why| failed(&why, false))?;
            let started = Instant::now();
            let settings = chosen.settings();
            let converted = (origin.captured)
                .convert(&chosen.channels, rate, &settings, progress, &mut out)
                .map_err(|why| match why {
                    Error::Stopped => why.to_string(),
                    why => failed(&why.to_string(), false),
                })?;
            let size = out.metadata().map_or(0, |m| m.len());
            (
                took(size, started.elapsed().as_secs_f64(), false),
                stored(&converted.codes),
            )
        }
    };
    if cancelled.load(Ordering::Relaxed) {
        return Err(Error::Stopped.to_string());
    }
    out.sync_all().map_err(|e| could_not(&e))?;
    drop(out);
    match bundle {
        None => partial.place(&destination).map_err(|e| could_not(&e))?,
        Some(files) => {
            let written = Source::File(partial.path.clone());
            let bytes = written.bytes().map_err(|e| could_not(&e))?;
            let id = (annotation_bundle::footer(&*bytes).map_err(|e| could_not(&e))?)
                .header
                .content_id;
            let bundled = annotation_bundle::bundled(&written, &destination, id, files)
                .map_err(|e| format!("{name} couldn't be saved with its sidecar: {e}"))?;
            if cancelled.load(Ordering::Relaxed) {
                return Err(Error::Stopped.to_string());
            }
            bundled
                .persist(&destination)
                .map_err(|e| could_not(&e.error))?;
        }
    }
    let capture =
        Capture::open_source(ctx, Source::File(destination), None).map_err(|f| f.words())?;
    Ok(Written {
        capture,
        took: took_words,
        stored: stored_words,
    })
}
