//! Going to an annotation or a decoded item in a capture, from wherever it is asked: `--at`, the
//! stepper, the Annotations panel, a note's click, the editor.

use escapement_tickwave_egui::{Decode, DecodeState, ViewState, Window};

use crate::navigation::{self, Destination, Navigation, READING};
use crate::stepper::Stepper;

/// The catalog of what can be gone to, and what was asked for and isn't shown yet.
#[derive(Default)]
pub(super) struct Navigating {
    pub(super) navigation: Navigation,
    /// The annotation chosen has the list's place, where the panel is too low for both: from when
    /// the reader chooses one until they go back.
    pub(super) in_front: bool,
    /// The height of what is over the list, as last drawn.
    pub(super) head: f32,
    /// The toolbar's stepper, through one kind of annotation or the selected decoded item's kind.
    pub(super) stepper: Stepper,
    /// An annotation or a citation asked for by ID (`--at`, the panel's Go), shown once the
    /// catalog is read.
    pub(super) target: Option<String>,
    pub(super) citation: Option<String>,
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
                // An annotation, which locating selects in the panel.
                Some(Ok(to)) if self.navigation.selected_id().as_deref() == Some(id.as_str()) => {
                    // Here the line holds only this request's own problem, why `--window`
                    // couldn't be taken, and it stays; the panel's Go clears the line as it asks.
                    let problem = self.problem.take();
                    self.show(state, &id, Some(to), length);
                    self.problem = problem;
                }
                // A decoded item's citation that no annotation names.
                Some(Ok(to)) => {
                    self.stepper.show(&self.navigation, &id);
                    if let Destination::Citation(citation) = to {
                        self.citation = Some(citation);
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
            Some((decoder, state)) => decoder.select_citation(state, citation),
            None => Err("The capture has no active decoder for this citation.".into()),
        };
        match result {
            Ok(Some(span)) => {
                self.citation = None;
                self.focus(state, span, length);
            }
            Err(error) => {
                self.problem = Some(format!("Could not find {citation:?}: {error}"));
                self.citation = None;
                self.keep_window = false;
            }
            Ok(None) => {}
        }
    }

    /// Shows annotation `id`, as the web view's `show`, from wherever it was asked: the stepper
    /// takes its kind and place, the Annotations panel selects it, the plot focuses its note, the
    /// problem line clears, and the window goes to `to`, or the decode finds the item an alias
    /// cites there. With no `to` the window stays: a note's click, which the graph has framed.
    pub(super) fn show(
        &mut self,
        state: &mut ViewState,
        id: &str,
        to: Option<Destination>,
        length: i64,
    ) {
        self.stepper.show(&self.navigation, id);
        // Selected already where the panel's pick or locating chose it: selecting again would
        // scroll the list to it.
        if self.navigation.selected_id().as_deref() != Some(id) {
            self.navigation.select_id(id);
        }
        state.note = Some(id.to_owned());
        self.in_front = true;
        self.problem = None;
        self.citation = None;
        match to {
            Some(Destination::Marker(span)) => self.focus(state, span, length),
            Some(Destination::Citation(citation)) => self.citation = Some(citation),
            None => {}
        }
    }

    pub(super) fn status(&self) -> Option<String> {
        if let Some(citation) = &self.citation {
            return Some(format!("Finding {citation}…"));
        }
        self.target.as_ref().map(|_| READING.into())
    }

    /// "3 left out of the annotations", once the catalog is read and it left any out.
    pub(super) fn left_out_line(&self) -> Option<String> {
        let n = self.navigation.left_out().len();
        (n > 0).then(|| navigation::left_out_words(n))
    }
}
