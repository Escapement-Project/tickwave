//! What the reader did to a recording while another program wrote it, brought to the finished one:
//! the notes and the decoders.

use std::collections::HashSet;
use std::sync::Arc;

use escapement_tickwave_format::edit::{self, Fields, Op};

use super::{Document, List, message, preview, unwritten, with_decoders};
use crate::sidecar::Agents;

/// `text` with `notes` after its own, one whose id it has already under another.
fn with_notes(text: &str, notes: &[Fields]) -> Result<String, edit::Error> {
    let own = edit::fields(text)?;
    let after = own.len();
    let mut taken: HashSet<String> = own.into_iter().filter_map(|note| note.id).collect();
    let mut text = text.to_owned();
    for (index, note) in (after..).zip(notes) {
        let mut fields = note.clone();
        if let Some(id) = &note.id
            && taken.contains(id)
        {
            let mut free = (2..).map(|k| format!("{id}-{k}"));
            fields.id = free.find(|id| !taken.contains(id));
        }
        taken.extend(fields.id.clone());
        text = edit::edit(&text, &Op::Insert { index, fields })?;
    }
    Ok(text)
}

impl Document {
    /// Whether a question about them waits for the reader's answer.
    pub fn asks(&self) -> bool {
        self.confirm_discard
    }

    /// The notes written by hand; none while one is being changed, or a question about them waits.
    pub fn settled(&self) -> Option<&[Fields]> {
        (self.idle() && self.queued.is_empty() && !self.asks()).then_some(&self.entries)
    }

    /// The hand-written file's text, and the notes of agents that the reader has taken out or put back;
    /// none while either changes, as `settled` has it.
    pub fn stands(&self) -> Option<(&str, &Agents)> {
        self.settled()?;
        Some((&self.hand, &self.agents))
    }

    /// Takes `notes` after its own, and the decoders of `recipe`, their tables' TOML, in place of
    /// its own: changes not saved, which the viewer reads, so it's called on a worker. Whether the
    /// decoded items' aliases changed with them.
    pub fn bring(
        &mut self,
        notes: &[Fields],
        recipe: Option<Result<String, String>>,
    ) -> Result<bool, String> {
        let baseline = Arc::clone(&self.baseline);
        let included = baseline.included();
        let mut hand = with_notes(&self.hand, notes).map_err(message)?;
        let put = |recipe: String| with_decoders(&hand, &included, &recipe, &self.header);
        match recipe.map(|recipe| recipe.and_then(put)) {
            Some(Ok(with)) => hand = with,
            Some(Err(why)) => self.unwritten = Some(unwritten(super::DECODERS, &why)),
            None => {}
        }
        if hand == self.hand {
            return Ok(false);
        }
        self.entries = Arc::new(edit::fields(&hand).map_err(message)?);
        self.list = List::read(&self.entries, &hand, &included, &self.header);
        self.hand = hand;
        preview(&self.viewer, Some((&self.hand, &included)))
    }

    /// What this one calls the note that `was`, whose notes it has last, calls `id`, where that's
    /// something else.
    pub fn renamed(&self, was: &Self, id: &str) -> Option<&str> {
        let at = was
            .entries
            .iter()
            .position(|n| n.id.as_deref() == Some(id))?;
        let now = self.brought(was)[at].id.as_deref();
        now.filter(|&now| now != id)
    }

    fn brought(&self, was: &Self) -> &[Fields] {
        &self.entries[self.entries.len() - was.entries.len()..]
    }
}
