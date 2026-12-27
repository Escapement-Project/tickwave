//! What the reader did to a recording while another program wrote it, brought to the finished one:
//! the notes, the decoders and the form.

use std::collections::HashSet;
use std::sync::Arc;

use escapement_tickwave_format::edit::{self, Fields, Op};

use super::{Document, List, Shows, message, preview, unwritten, with_decoders};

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
    /// The notes written by hand; none while one is being changed, or a question about them waits.
    pub fn settled(&self) -> Option<&[Fields]> {
        let asks = self.asking.is_some() || self.confirm_discard || self.confirm_remove;
        (self.idle() && self.queued.is_none() && !asks).then_some(&self.entries)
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
            Some(Err(why)) => self.unwritten = Some(unwritten(&why)),
            None => {}
        }
        if hand == self.hand {
            return Ok(false);
        }
        self.entries = edit::fields(&hand).map_err(message)?;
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

    /// Takes the form as the reader has it in `was`, whose notes this one has last.
    pub fn take_form(&mut self, was: Self) {
        let before = self.entries.len() - was.entries.len();
        self.problem = was.problem;
        let Some(mut draft) = was.draft else { return };
        let kept = draft.edited.id == draft.original.id;
        match &mut draft.shows {
            Shows::New if !draft.id_typed => {
                draft.suggest_id(&self.entries);
                if kept {
                    draft.original.id.clone_from(&draft.edited.id);
                }
            }
            Shows::New => {}
            Shows::Own(at) => {
                *at += before;
                draft.original.id.clone_from(&self.entries[*at].id);
                if kept {
                    draft.edited.id.clone_from(&draft.original.id);
                }
            }
            // The recording followed has none of its own there.
            Shows::Generated(_) => return,
        }
        self.draft = Some(draft);
    }
}
