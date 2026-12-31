//! Going to an annotation or a decoded item in a capture, from wherever it is asked: `--at`, the
//! shelf, a note's click, the editor.

use escapement_tickwave_egui::view::format::annotations::Citation;
use escapement_tickwave_egui::{Decode, DecodeState, ViewState, Window};
use escapement_tickwave_words::{of, tr};

use crate::navigation::{self, Destination, Navigation, READING};

/// What the shelf is to show at its right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Went {
    Note,
    Item,
}

/// The catalog of what can be gone to, and what was asked for and isn't shown yet.
#[derive(Default)]
pub(super) struct Navigating {
    pub(super) navigation: Navigation,
    /// What was gone to, which the shelf shows from when it is next laid out.
    pub(super) went: Option<Went>,
    /// An annotation or a citation asked for by ID (`--at`), shown once the catalog is read.
    pub(super) target: Option<String>,
    pub(super) citation: Option<String>,
    /// The citation is that of the annotation selected, which shows in place of the item.
    of_note: bool,
    /// `--at`'s target opens in the window `--window` gave: the next framing keeps the window.
    pub(super) keep_window: bool,
    pub(super) problem: Option<String>,
}

impl Navigating {
    pub(super) fn focus(&mut self, state: &mut ViewState, span: std::ops::Range<i64>, length: i64) {
        if !self.keep_window {
            state.window = Window::At(navigation::around(span, length));
        }
        self.keep_window = false;
    }

    /// Shows what was asked for once the catalog, or the decode for a decoded item, has it, or says
    /// why it can't. Called every frame.
    pub(super) fn poll(
        &mut self,
        state: &mut ViewState,
        decode: &mut Option<(Decode, DecodeState)>,
        length: i64,
    ) {
        self.navigation.poll();
        self.navigation
            .sync_aliases(decode.as_ref().map(|(decode, _)| decode));
        if let Some(id) = self.target.take() {
            match self.navigation.locate(&id) {
                // An annotation, which locating selects.
                Some(Ok(to)) if self.navigation.selected_id().as_deref() == Some(id.as_str()) => {
                    // The line holds only this request's own problem, why `--window` couldn't be
                    // taken, and it stays.
                    let problem = self.problem.take();
                    self.show(state, &id, Some(to), length);
                    self.problem = problem;
                }
                // A decoded item's citation that no annotation names.
                Some(Ok(to)) => {
                    if let Destination::Citation(citation) = to {
                        (self.citation, self.of_note) = (Some(citation), false);
                    }
                }
                Some(Err(problem)) => {
                    self.problem = Some(problem);
                    self.keep_window = false;
                }
                None => self.target = Some(id),
            }
        }
        let Some(citation) = &self.citation else {
            return;
        };
        let result = match decode {
            Some((decoder, state)) => {
                let found = decoder.select_citation(state, citation);
                // Asked for by its name, it has a row to be seen in.
                if let (Ok(Some(_)), Ok(of)) = (&found, Citation::parse(citation)) {
                    state.hide_rows(of.analysis, false);
                }
                found
            }
            None => Err(tr!("The capture has no active decoder for this citation.").into()),
        };
        match result {
            Ok(Some(span)) => {
                self.citation = None;
                if !self.of_note {
                    self.went = Some(Went::Item);
                }
                self.focus(state, span, length);
            }
            Err(error) => {
                self.problem = Some(tr!(
                    "Could not find {what}: {why}",
                    what = format!("{citation:?}"),
                    why = error
                ));
                self.citation = None;
                self.keep_window = false;
            }
            Ok(None) => {}
        }
    }

    /// Shows annotation `id`, from wherever it was asked: it is selected, the plot focuses its note,
    /// the problem line clears, and the window goes to `to`, or the decode finds the item an alias
    /// cites there. With no `to` the window stays: a note's click, which the graph has framed.
    pub(super) fn show(
        &mut self,
        state: &mut ViewState,
        id: &str,
        to: Option<Destination>,
        length: i64,
    ) {
        self.navigation.select_id(id);
        state.note = Some(id.to_owned());
        self.went = Some(Went::Note);
        self.problem = None;
        self.citation = None;
        match to {
            Some(Destination::Marker(span)) => self.focus(state, span, length),
            Some(Destination::Citation(citation)) => {
                (self.citation, self.of_note) = (Some(citation), true);
            }
            None => {}
        }
    }

    pub(super) fn status(&self) -> Option<String> {
        if let Some(citation) = &self.citation {
            return Some(tr!("Finding {what}…", what = citation));
        }
        self.target.as_ref().map(|_| of(READING).into())
    }
}
