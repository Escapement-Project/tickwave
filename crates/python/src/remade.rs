//! A new recording made of open ones, by the code `tickwave trim` and `tickwave merge` run: a part of
//! one, or several on one time axis. Each brings its annotations and decoders as it was opened with
//! them.

use std::fs::File;
use std::io;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use escapement_tickwave_files::Staged;
use escapement_tickwave_import::merge::trim::trim;
use escapement_tickwave_import::merge::{
    Anchor, Error, Input, InputSettings, Note, Settings, merge,
};
use escapement_tickwave_view::format::encode::EncodeError;
use pyo3::prelude::*;

use crate::error::{Failed, tell, warn};
use crate::held::{Held, Stop, look_now, released};

/// A path's file name without its extension.
fn stem_of(path: Option<&Path>) -> String {
    let stem = path.and_then(Path::file_stem);
    stem.map_or_else(|| "recording".into(), |s| s.to_string_lossy().into_owned())
}

fn input(held: &Held) -> Result<Input, Error> {
    let stem = stem_of(held.path());
    // Which of several it is, as a script that made them all in one go can't tell.
    let named = |e| {
        let path = held.path().map(|p| p.display().to_string());
        Error::Io(path.unwrap_or_else(|| stem.clone()), e)
    };
    let bytes = held.input().map_err(named)?;
    let mut input = Input::read(bytes, stem.clone()).map_err(|e| named(io::Error::other(e)))?;
    input.beside = held.sidecar().map(|files| files.iter().cloned().collect());
    Ok(input)
}

/// Has `write` write the new recording at `to`, and says on `py` what of the old ones it leaves out.
fn written(
    py: Python<'_>,
    from: &[Arc<Held>],
    to: &Path,
    write: impl FnOnce(&Stop, &mut File) -> Result<Vec<Note>, Error> + Send,
) -> PyResult<()> {
    let notes = released(py, None, || {
        let failed = |e| Failed::File(to.to_owned(), e);
        let mut staged = Staged::creating(to).map_err(failed)?;
        let notes = write(&Stop::default(), staged.file()).map_err(|e| match e {
            Error::Encode(EncodeError::Io(e)) => failed(e),
            e => Failed::Said(e.to_string()),
        })?;
        let placed = staged.place_if(|| look_now().map(|()| true));
        placed.map_err(failed)?;
        Ok(notes)
    })?;
    for why in from.iter().flat_map(|held| held.beside()) {
        warn(py, why)?;
    }
    for note in notes {
        let say = if note.warns() { warn } else { tell };
        say(py, &note.to_string())?;
    }
    Ok(())
}

/// Writes the ticks `stretch` of `held` at `to`.
pub fn cut(py: Python<'_>, held: &Arc<Held>, stretch: Range<i64>, to: &Path) -> PyResult<()> {
    written(py, std::slice::from_ref(held), to, |stop, file| {
        let name = to.file_name().unwrap_or_default().to_string_lossy();
        Ok(trim(&|| input(held), stretch, &name, stop, file)?.notes)
    })
}

/// Writes all of `held` at `to`, on one time axis: from one start, or moved so that the tick of each
/// in `align` falls together with the first's.
pub fn joined(py: Python<'_>, held: &[Arc<Held>], align: &[i64], to: &Path) -> PyResult<()> {
    let placed = align.iter().map(|&start| InputSettings {
        anchor: Some(Anchor::Annotation {
            start,
            channels: vec![],
            measure: None,
        }),
        ..InputSettings::default()
    });
    let settings = Settings {
        inputs: placed.collect(),
        stem: stem_of(Some(to)),
        ..Settings::default()
    };
    written(py, held, to, |stop, file| {
        let open = || held.iter().map(|held| input(held)).collect();
        Ok(merge(&open, &settings, stop, file)?.notes)
    })
}
