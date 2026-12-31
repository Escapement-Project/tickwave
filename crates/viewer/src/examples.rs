//! The recordings that come with the program, to try it on.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::Context;
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_egui::view::Error;
use escapement_tickwave_format::bundle::bundle;
use escapement_tickwave_format::writer::WriteOptions;
use escapement_tickwave_words::{Marked, tr_mark};

use crate::annotation_bundle;
use crate::sketch::Sketch;
use crate::source::{Converted, Source};
use crate::spool;

pub struct Example {
    pub says: Marked,
    /// The start of its files' names.
    stem: &'static str,
    recording: &'static [u8],
    sidecar: Option<&'static str>,
}

/// The Open page's.
pub const EXAMPLES: [Example; 2] = [
    Example {
        says: tr_mark!("A debug probe starting an SWD session"),
        stem: "identify-swd",
        recording: include_bytes!("../../../web/fixtures/identify-swd.tickwave"),
        sidecar: Some(include_str!("examples/identify-swd.annotations.toml")),
    },
    Example {
        says: tr_mark!("An SWD bus on a mixed-signal analyser's analog inputs"),
        stem: "session50-cut",
        recording: include_bytes!("../../../web/fixtures/session50-cut.tickwave"),
        sidecar: None,
    },
];

impl Example {
    pub fn name(&self) -> String {
        format!("{}.tickwave", self.stem)
    }

    /// Its recording, with its notes in it, in a spool file in `spools`. It is beside no file of the
    /// reader's, so the first Save asks where.
    pub fn open(&self, spools: &Path) -> Result<Source, Error> {
        let mut spool = spool::create(spools)?;
        match self.sidecar {
            None => spool.write_all(self.recording)?,
            Some(hand) => {
                let footer = annotation_bundle::footer(&self.recording.to_vec())?;
                let files = [(format!("{}.annotations.toml", self.stem), hand.to_owned())];
                let level = WriteOptions::default().level;
                let whole = bundle(self.recording, &footer, files.into(), level);
                spool.write_all(&whole.map_err(io::Error::other)?)?;
            }
        }
        Ok(Source::Converted(Arc::new(Converted {
            spool,
            name: self.name(),
            beside: PathBuf::new(),
        })))
    }
}

/// How many columns each is drawn in, for a card of up to 320 points.
const COLUMNS: u16 = 640;

/// What each looks like, once a tab has shown them.
#[derive(Default)]
pub struct Examples {
    drawn: [Option<Sketch>; EXAMPLES.len()],
    drawing: Option<Pending<[Option<Sketch>; EXAMPLES.len()]>>,
    asked: bool,
}

impl Examples {
    /// Called in each frame that shows them: the first has them drawn, on a worker, which writes
    /// what it reads in `spools`.
    pub fn each(&mut self, ctx: &Context, spools: &Path) -> &mut [Option<Sketch>] {
        if !std::mem::replace(&mut self.asked, true) {
            let spools = spools.to_path_buf();
            let drawing = Pending::cancellable(ctx, "tickwave examples", move |stop| {
                EXAMPLES
                    .each_ref()
                    .map(|example| Sketch::read(&example.open(&spools).ok()?, COLUMNS, stop).ok())
            });
            self.drawing = drawing.ok();
        }
        if let Some(Ok(drawn)) = self.drawing.as_ref().and_then(Pending::poll) {
            (self.drawn, self.drawing) = (drawn, None);
        }
        &mut self.drawn
    }
}
