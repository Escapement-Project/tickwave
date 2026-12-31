//! What the recordings of the list look like, kept in a file of its own beside the settings, so that
//! listing them reads none of them.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use eframe::egui::Context;
use escapement_tickwave_desktop::{self as desktop, Pending};
use escapement_tickwave_egui::SmallRecording;
use serde::{Deserialize, Serialize};

use crate::facts::Brief;
use crate::jobs::landed;
use crate::sketch::Sketch;
use crate::source::Source;

const FILE: &str = "tickwave-viewer-recent.json";
/// How many columns each is drawn in, about two for each point of its picture.
const COLUMNS: u16 = 208;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct File {
    /// By the place in the list.
    sketches: BTreeMap<String, Entry>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Entry {
    brief: Brief,
    /// What `SmallRecording::to_bytes` gives, in base64.
    picture: Option<String>,
}

#[derive(Default)]
pub struct Sketches {
    all: HashMap<String, Sketch>,
    drawing: Option<(String, Pending<Option<Sketch>>)>,
}

impl Sketches {
    /// Reads those kept beside the settings' file.
    pub fn read(&mut self, settings: &Path) {
        let kept: File = desktop::kept(&settings.with_file_name(FILE)).unwrap_or_default();
        let sketch = |(place, Entry { brief, picture })| {
            let facts = brief.says();
            let bytes = picture.and_then(|text: String| STANDARD.decode(text).ok());
            let small = bytes.and_then(|bytes| SmallRecording::from_bytes(&bytes));
            (place, Sketch { facts, small })
        };
        self.all = kept.sketches.into_iter().map(sketch).collect();
    }

    pub fn of(&mut self, place: &str) -> Option<&mut Sketch> {
        self.all.get_mut(place)
    }

    /// Whether one is being drawn.
    pub fn drawing(&self) -> bool {
        self.drawing.is_some()
    }

    /// Draws the recording at `place`, which `source` holds, on a worker, and keeps it where the list
    /// in the settings' file still has it then.
    pub fn draw(&mut self, ctx: &Context, place: &str, source: Source, settings: Option<PathBuf>) {
        let at = place.to_owned();
        let drawing = Pending::cancellable(ctx, "tickwave small", move |stop| {
            let (brief, small) = Sketch::parts(&source, COLUMNS, stop).ok()?;
            let facts = brief.says();
            if let Some(settings) = settings {
                let encoded = |small: &SmallRecording| STANDARD.encode(small.to_bytes());
                let picture = small.as_ref().map(encoded);
                // Without it, it is drawn again at the next open.
                let _ = keep(&settings, Some((at, Entry { brief, picture })));
            }
            Some(Sketch { facts, small })
        });
        self.drawing = drawing.ok().map(|drawing| (place.to_owned(), drawing));
    }

    /// Takes in what has been drawn.
    pub fn go_on(&mut self) {
        if let Some(((place, _), Ok(Some(sketch)))) = landed(&mut self.drawing, |(_, d)| d) {
            self.all.insert(place, sketch);
        }
    }
}

/// Keeps `drawn`, and none that the list in the `settings`' file has let go.
pub(super) fn keep(settings: &Path, drawn: Option<(String, Entry)>) -> io::Result<()> {
    desktop::change_spare(&settings.with_file_name(FILE), |file: &mut File| {
        let had = file.sketches.len();
        let more = drawn.is_some();
        file.sketches.extend(drawn);
        let listed = desktop::kept::<super::Kept>(settings)?.recent;
        file.sketches.retain(|place, _| listed.contains(place));
        Ok(more || file.sketches.len() < had)
    })
}
