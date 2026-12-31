//! How a tab goes between the list of a set of recordings and the one of them it has open.

use escapement_tickwave_words::tr;

use super::Tab;

impl Tab {
    /// Whether it shows the list of a set to choose from, over the one of them it has open.
    pub fn lists(&self) -> bool {
        self.set.as_ref().is_some_and(|set| set.listed)
    }

    /// Which of the list it has open, as it was chosen.
    pub fn listed(&self) -> Option<usize> {
        let open = self.capture.as_ref()?.source.path();
        let mut members = self.set.as_ref()?.members.iter();
        members.position(|member| member.source.path() == open)
    }

    /// Shows the list, over the recording it has open.
    pub fn list(&mut self) {
        let Some(set) = &mut self.set else { return };
        (set.listed, set.focus) = (true, true);
        (self.error, self.repairable) = (None, None);
    }

    /// What it can step back to by itself: the list from one that didn't open, or from the list the
    /// recording it has open.
    pub fn step(&self) -> Option<String> {
        if !self.lists() {
            return None;
        }
        match (&self.error, &self.capture) {
            (Some(_), _) => Some(tr!("Back to the list").into()),
            (None, Some(capture)) => Some(tr!("Back to {name}", name = capture.name())),
            (None, None) => None,
        }
    }

    /// Takes that step, and gives whether there was one.
    pub fn step_back(&mut self) -> bool {
        if self.step().is_none() {
            return false;
        }
        match (self.error.is_some(), &mut self.set) {
            (false, Some(set)) => set.listed = false,
            _ => self.list(),
        }
        true
    }
}
