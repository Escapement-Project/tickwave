//! What a change made of the document, for a step of Undo to hold; and the document taken back to a text
//! it had.

use super::*;
use crate::undo::{
    CHANGES_DISCARDED, Changed, Cut, Said, agents_said, decoder_called, decoders_said, notes_said,
    opens_said,
};
use escapement_tickwave_words::of;

/// What a change of the reader's made of the document.
pub struct Made {
    /// The press that it was asked with.
    pub press: u64,
    pub said: Said,
    /// The text, and the notes of agents.
    pub changed: Changed,
}

/// The document as a change finds it, for the worker that makes it.
pub(super) struct Was {
    pub viewer: Arc<Viewer>,
    pub header: Arc<Header>,
    pub standing: Arc<Sidecar>,
    pub hand: String,
    entries: Arc<Vec<Fields>>,
    registry: Arc<Registry>,
    press: u64,
}

impl Was {
    /// What it was that made `is` of it, with `agents` in what it includes: `said` in words, or what the
    /// notes tell, or else the decoders and what the recording opens with.
    fn made(&self, is: &Applied, agents: Agents, said: Option<Said>) -> Made {
        let said = said
            .or_else(|| notes_said(&self.entries, &is.entries))
            .unwrap_or_else(|| self.else_said(&is.hand));
        Made {
            press: self.press,
            said,
            changed: Changed {
                file: Cut::of(&self.hand, &is.hand),
                agents,
                ..Changed::default()
            },
        }
    }

    fn else_said(&self, hand: &str) -> Said {
        let included = self.standing.included();
        let tables = |hand| annotations::analyses(hand, &included, &self.header).0;
        let called = |table: &Analysis| decoder_called(table, &self.registry);
        decoders_said(&tables(&self.hand), &tables(hand), called).unwrap_or_else(|| {
            let view = |hand| annotations::view(hand, &self.header).ok().flatten();
            let [was, is] = [&self.hand, hand].map(|hand| view(hand).unwrap_or_default());
            opens_said(&was, &is)
        })
    }

    /// The text `hand` in its place, checked, `brief` as `check` has it, and in the plot.
    pub fn becomes(
        &self,
        hand: String,
        said: Option<Said>,
        brief: bool,
    ) -> Result<Outcome, String> {
        let viewer = (&*self.viewer, &*self.header);
        let mut applied = applied(hand, &self.standing, viewer, brief)?;
        applied.made = Some(self.made(&applied, Agents::default(), said));
        Ok(Outcome::Applied(Some(applied)))
    }

    /// It without the agent's note `id`, `called` so, in what it includes, from which `all` were taken
    /// before.
    pub fn without(self, id: &str, called: String, all: Agents) -> Result<Outcome, String> {
        let mut without = Sidecar::clone(&self.standing);
        let taken = Agents::taken(&mut without.files, id).ok_or_else(|| of(GONE))?;
        let without = Arc::new(without);
        let viewer = (&*self.viewer, &*self.header);
        let mut applied = applied(self.hand.clone(), &without, viewer, false)?;
        let said = agents_said(&taken, |_| called.clone());
        applied.made = Some(self.made(&applied, taken.clone(), said));
        applied.agents = Some((all.then(taken), without));
        Ok(Outcome::Applied(Some(applied)))
    }
}

impl Document {
    pub(super) fn was(&self) -> Was {
        Was {
            viewer: Arc::clone(&self.viewer),
            header: Arc::clone(&self.header),
            standing: Arc::clone(&self.standing),
            hand: self.hand.clone(),
            entries: Arc::clone(&self.entries),
            registry: Arc::clone(&self.decoded.registry),
            press: self.press,
        }
    }

    /// What is changed from here on comes of `press`.
    pub fn pressed(&mut self, press: u64) {
        self.press = press;
    }

    /// Takes `changed` back, or with `forth` makes it again. `take_turned` says how it went.
    pub fn turn(&mut self, ctx: &egui::Context, changed: &Changed, forth: bool) {
        let agents = match forth {
            true => changed.agents.clone(),
            false => changed.agents.back(),
        };
        let file = changed.file.clone();
        self.back(ctx, (After::Turn, None), agents, move |hand| match file {
            None => Ok(hand.to_owned()),
            Some(cut) if forth => cut.within(hand),
            Some(cut) => cut.without(hand),
        });
    }

    /// How the last `turn` went, once it has landed.
    pub fn take_turned(&mut self) -> Option<Result<(), String>> {
        self.turned.take()
    }

    /// Puts the baseline back, in the document and, on a worker, in the viewer: the notes as last
    /// saved, else those the recording opened with.
    pub(super) fn discard(&mut self, ctx: &egui::Context) {
        self.confirm_discard = false;
        let baseline = Arc::clone(&self.baseline);
        let of = (After::Other, Some(CHANGES_DISCARDED.said()));
        self.back(ctx, of, self.agents.back(), move |_| {
            Ok(baseline.hand.clone())
        });
    }

    /// Has the text be what `to` makes of it, one it had, with `agents` in what it includes: `after`'s,
    /// and `said` in words where that is a change of the reader's.
    fn back(
        &mut self,
        ctx: &egui::Context,
        (after, said): (After, Option<Said>),
        agents: Agents,
        to: impl FnOnce(&str) -> Result<String, String> + Send + 'static,
    ) {
        let was = self.was();
        let baseline = Arc::clone(&self.baseline);
        let all = self.agents.clone().then(agents.clone());
        let own = !matches!(self.home, Home::Recording { has, .. } if has != Has::Saved);
        self.run(ctx, "take annotations back", after, move || {
            let hand = to(&was.hand)?;
            let standing = match (all.is_empty(), agents.is_empty()) {
                (true, _) => Arc::clone(&baseline),
                (_, true) => Arc::clone(&was.standing),
                _ => Arc::new(Sidecar::clone(&was.standing).with(&agents)),
            };
            standing.check_size(&hand)?;
            let included = standing.included();
            let entries = edit::fields(&hand).map_err(message)?;
            let list = List::read(&entries, &hand, &included, &was.header);
            let (overlays, _) = annotations::overlays(&hand, &was.header);
            let (tables, _) = annotations::analyses(&hand, &included, &was.header);
            let view = annotations::view(&hand, &was.header).ok().flatten();
            // As it was saved, a recording shows what it holds itself.
            let own = own || !all.is_empty() || hand != baseline.hand;
            let sidecar = own.then(|| (hand.as_str(), &included[..]));
            let aliases = preview(&was.viewer, sidecar)?;
            let mut applied = Applied {
                hand,
                entries: Arc::new(entries),
                list,
                overlays,
                aliases,
                agents: Some((all, Arc::clone(&standing))),
                made: None,
            };
            applied.made = said.map(|said| was.made(&applied, agents, Some(said)));
            Ok(Outcome::Back {
                applied,
                tables,
                expected: carry::expected_in(view.as_ref()),
            })
        });
    }
}
