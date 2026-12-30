//! Which decoders are open, each with its every row and its wires.

use super::DecodeState;

/// Those open, by their analyses' ids.
#[derive(Clone, Debug, Default)]
pub(super) struct Opened {
    /// As the reader or the host left them; None where neither has touched them.
    left: Option<Vec<String>>,
    /// The one that opens by itself or none, once the first with a row have come.
    first: Option<Vec<String>>,
}

impl Opened {
    pub(super) fn now(&self) -> &[String] {
        let now = self.left.as_deref().or(self.first.as_deref());
        now.unwrap_or_default()
    }

    pub(super) fn has(&self, id: &str) -> bool {
        self.now().iter().any(|open| open == id)
    }

    /// Opens the decoder `id`, or with `on` false shuts it.
    pub(super) fn turn(&mut self, id: &str, on: bool) {
        let others = self.now().iter().filter(|open| *open != id).cloned();
        self.left = Some(others.chain(on.then(|| id.to_owned())).collect());
    }

    /// The decoders are bound: `ids`, but for the `hidden`. `first` finds the one that opens by itself.
    pub(super) fn bound<'a>(
        &mut self,
        mut ids: impl Iterator<Item = &'a str>,
        hidden: &[String],
        first: impl FnOnce() -> Option<String>,
    ) {
        if self.first.is_none() {
            let seen = ids.any(|id| !hidden.iter().any(|h| h == id));
            self.first = seen.then(|| first().into_iter().collect());
        } else if ids.next().is_none() {
            // Those added once the reader has taken out every one are the first again.
            *self = Self::default();
        }
    }
}

impl DecodeState {
    /// The decoders open, by their analyses' ids: each shows its every row and its wires, one shut the
    /// row that stands for it.
    pub fn opened(&self) -> &[String] {
        self.opened.now()
    }

    /// `opened`, for a host to keep, or None where they are as they open by themselves: all shut, but
    /// for the topmost of the first to come where no trace is in sight without its wires.
    pub fn left_open(&self) -> Option<&[String]> {
        let left = self.opened.left.as_deref();
        left.filter(|left| self.opened.first.as_deref() != Some(left))
    }

    /// Opens the decoders whose analyses' ids are in `open`, and shuts the others; with None they are as
    /// they open by themselves.
    pub fn open(&mut self, open: Option<Vec<String>>) {
        self.opened.left = open;
    }

    /// Opens the decoder of this analysis's `id`, or with `on` false shuts it, and leaves the others as
    /// they are (`open`).
    pub fn unfold(&mut self, id: &str, on: bool) {
        self.opened.turn(id, on);
    }
}
