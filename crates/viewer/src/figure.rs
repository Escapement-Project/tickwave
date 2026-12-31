//! The plot as an SVG: drawn again from the recording by `tickwave render`'s own renderer, with what the
//! window has in the frame its picture is taken from.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_egui::view::Recording;
use escapement_tickwave_egui::view::format::annotations::Persistence;
use escapement_tickwave_egui::{BindFailure, Expected};
use escapement_tickwave_render::{Ask, Decode, Error, render_with};
use escapement_tickwave_words::in_english;

type Opens = dyn FnOnce() -> Result<Recording, BindFailure> + Send;

/// What the plot shows, to be drawn once the reader has said where.
pub struct Figure {
    /// The recording as it is shown, with the reader's notes and in the shape they gave it.
    pub open: Box<Opens>,
    pub registry: Arc<Registry>,
    pub decoders: Recipe,
    pub expected: Vec<Expected>,
    /// The ids of the decoders without rows.
    pub hidden: Vec<String>,
    pub shows: Shows,
    /// In points, which a figure's CSS px are.
    pub width: f64,
}

pub enum Shows {
    /// The rows, over this window.
    Rows(Range<i64>, Box<Ask>),
    /// This persistence view, in their place, with the words for what it is of and the names that the
    /// channels show under.
    Persistence(Box<Persistence>, String, Vec<(usize, String)>),
}

impl Figure {
    /// Reads the recording, and decodes it from its start where no record holds the decode.
    pub fn svg(self) -> Result<String, BindFailure> {
        in_english(|| self.drawn())
    }

    fn drawn(self) -> Result<String, BindFailure> {
        let tables = self.decoders.to_tables();
        let mut recording = (self.open)()?.with_analyses(tables)?;
        let (window, ask) = match self.shows {
            Shows::Rows(window, ask) => (Some(window), *ask),
            Shows::Persistence(table, says, names) => {
                recording = recording.with_persistences(vec![*table])?;
                let view = recording.persistences()?.into_iter().next();
                let gone = || Error::Persistence("the recording has nothing to lay over".into());
                let ask = Ask::fold(view.ok_or_else(gone)?).says(says);
                (None, ask.names(names))
            }
        };
        let recording = Arc::new(recording);
        let ask = ask.width(self.width);
        let mut decode = Decode::bind(&recording, &self.registry, window.as_ref(), None)?;
        if let Some(decode) = &mut decode {
            let (mut words, mut kinds) = (vec![], vec![]);
            for of in self.expected {
                match of {
                    Expected::Words(says) => words.push(says),
                    Expected::Kind { analysis, kind } => kinds.push((analysis, kind)),
                }
            }
            decode.expect(words, &kinds);
            decode.hide(self.hidden);
        }
        let never = AtomicBool::new(false);
        Ok(render_with(&recording, &ask, decode, &never, &|_, _, _| {})?.svg()?)
    }
}
