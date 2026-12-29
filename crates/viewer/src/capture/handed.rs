//! Whether the capture shown is the recording that another program would have a window open.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::Capture;
use crate::handed::{Given, Place};
use crate::navigation::OpenAt;
use crate::recent;
use crate::source::Source;

impl Capture {
    /// Whether this is the recording `given` names, with the sidecar where it names one. It isn't
    /// where the recording or its sidecar was written since they were read: whoever wrote it would
    /// be shown what it no longer says. One followed shows what is written, and reads its sidecar
    /// once it's finished.
    pub fn is(&self, given: &Given) -> bool {
        let read_from = self.source.read_from();
        let at = match &self.source {
            Source::Url(http) => Some(Place::Address(http.url().into())),
            _ => read_from.and_then(Place::file),
        };
        let sidecar = self.sidecar_file();
        let followed = self.stage.followed();
        let keeps_up = followed.is_some_and(|f| f.stopped().is_none());
        let has = |ours: Option<Place>, wanted: &Option<Place>| ours.is_some() && ours == *wanted;
        has(at, &given.at)
            && (given.sidecar_at.as_ref()).is_none_or(|wanted| {
                let file = sidecar.as_deref().and_then(Place::file);
                has(self.sidecar_address().or(file), wanted)
            })
            && (keeps_up
                || !(read_from.map(Path::to_path_buf).into_iter())
                    .chain(self.includes())
                    .chain(sidecar)
                    .any(|path| self.written_since(&path)))
    }

    /// The file of the sidecar shown, or refused for its problems, or where one would be.
    fn sidecar_file(&self) -> Option<PathBuf> {
        if let Some(followed) = self.stage.followed() {
            return followed.sidecar(&self.source);
        }
        let annotating = &self.annotating;
        match (&annotating.sidecar, &annotating.problems) {
            (Some(sidecar), _) => annotating.placed.then(|| sidecar.path.clone()),
            (None, Some(problems)) => Some(problems.path.clone()),
            (None, None) => self.source.beside(),
        }
    }

    /// Its sidecar's path or address, where it isn't the one that opens with the recording.
    pub fn sidecar_kept(&self) -> Option<String> {
        if let Some(reworked) = self.stage.reworked() {
            return reworked.sidecar().cloned();
        }
        match self.sidecar_address() {
            Some(Place::Address(url)) => recent::address(&url),
            _ => {
                let file = self.sidecar_file()?;
                (self.source.beside().as_ref() != Some(&file)).then(|| recent::file(&file))?
            }
        }
    }

    /// The files the sidecar shown includes.
    fn includes(&self) -> impl Iterator<Item = PathBuf> {
        let placed = (self.annotating.sidecar.iter()).filter(|_| self.annotating.placed);
        placed.flat_map(|s| s.files.iter().map(|(name, _)| s.path.with_file_name(name)))
    }

    /// Where the sidecar shown was read, where that was an address and it hasn't been saved since.
    fn sidecar_address(&self) -> Option<Place> {
        self.sidecar_url().map(Place::Address)
    }

    pub(super) fn sidecar_url(&self) -> Option<String> {
        let (url, had) = self.annotating.address.as_ref()?;
        let same = match (had, &self.annotating.sidecar) {
            (Some(had), Some(now)) => Arc::ptr_eq(had, now),
            (had, now) => had.is_none() && now.is_none(),
        };
        same.then(|| url.clone())
    }

    fn written_since(&self, path: &Path) -> bool {
        let written = path.metadata().and_then(|meta| meta.modified());
        written.is_ok_and(|at| at > self.read_at)
    }

    /// Goes where another program asks, `target`, in place of anywhere asked for before: on the
    /// plot, unless it is a persistence view.
    pub fn go_to(&mut self, target: OpenAt) {
        let navigating = &mut self.navigating;
        navigating.target = None;
        navigating.citation = None;
        navigating.problem = None;
        navigating.keep_window = false;
        if target.persistence.is_none() {
            self.folding.show_table(None);
        }
        self.open_at(target);
    }
}
