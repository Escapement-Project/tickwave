//! Which analog channels share a row, in the document's `[[overlay]]` tables.

use escapement_tickwave_format::annotations::Overlay;
use escapement_tickwave_format::header::ChannelKind;
use escapement_tickwave_present::one_row::{Edit, Rows};

use super::*;
use crate::left::Changed;

const CHANGED_SINCE: &str = "That can't be undone: the sidecar has changed since.";

/// A change to the rows that channels share, each channel by its name.
#[derive(Clone, Debug, PartialEq)]
pub enum Sharing {
    /// The row of `from` goes into that of `onto`.
    Join { from: String, onto: String },
    /// The channel gets a row of its own.
    Split(String),
    /// The last of these, taken back.
    Undo,
}

/// The tables, and the last change of them.
#[derive(Default)]
pub(super) struct Shared {
    /// As last saved, and as the text has them.
    pub saved: Vec<Overlay>,
    pub now: Vec<Overlay>,
    /// What to say of the change under way once it lands, and of the one that has.
    says: Option<String>,
    said: Option<String>,
    /// The text before that one and after it.
    back: Option<(String, String)>,
}

impl Shared {
    pub fn of(hand: &str, header: &Header) -> Self {
        let (now, _) = annotations::overlays(hand, header);
        Self {
            saved: now.clone(),
            now,
            ..Self::default()
        }
    }

    /// A change of them made `after` of the text `before`.
    pub fn landed(&mut self, before: &str, after: &str) {
        self.said = self.says.take();
        let back = || (before.to_owned(), after.to_owned());
        self.back = self.said.is_some().then(back);
    }
}

impl Document {
    /// `sharing` into the file (`take`).
    pub(super) fn share(&mut self, ctx: &egui::Context, sharing: Sharing) {
        self.shared.says = match &sharing {
            Sharing::Join { from, onto } => Some(format!("{from} is in one row with {onto}")),
            Sharing::Split(channel) => Some(format!("{channel} has a row of its own")),
            Sharing::Undo => None,
        };
        if sharing == Sharing::Undo {
            let back = self.shared.back.take();
            return match back.filter(|(_, now)| *now == self.hand) {
                Some((was, _)) => self.start(ctx, After::Rows, move |_, _, _| Ok(was)),
                None => self.unwritten = Some(CHANGED_SINCE.into()),
            };
        }
        self.start(ctx, After::Rows, move |hand, _, header| {
            edited(hand, header, |rows| match &sharing {
                Sharing::Join { from, onto } => rows.join(from, onto),
                Sharing::Split(channel) => rows.split(channel).into_iter().collect(),
                Sharing::Undo => Vec::new(),
            })
        });
    }

    /// What the last change of the shared rows did, in words, once.
    pub fn take_shared(&mut self) -> Option<String> {
        self.shared.said.take()
    }

    /// The channels that share rows, where they aren't as they were saved.
    pub fn shares(&self) -> Option<Changed<Vec<Overlay>>> {
        let Shared { saved, now, .. } = &self.shared;
        (saved != now).then(|| Changed {
            saved: saved.clone(),
            mine: now.clone(),
        })
    }

    /// Has channels share rows as the reader `left` them, where the sidecar says of that what it said
    /// then, or nothing. It waits for the viewer, so it runs on a worker.
    pub fn share_as(&mut self, left: &Changed<Vec<Overlay>>) -> Result<(), String> {
        let now = &self.shared.now;
        if !now.is_empty() && *now != left.saved {
            return Ok(());
        }
        let hand = edited(&self.hand, &self.header, |rows| rows.replaced(&left.mine))?;
        let applied = applied(hand, &self.standing, (&self.viewer, &self.header), true)?;
        self.became(applied);
        Ok(())
    }
}

/// `hand` with the edits that `of` gives of its tables.
fn edited(
    hand: &str,
    header: &Header,
    of: impl FnOnce(&Rows<'_>) -> Vec<Edit>,
) -> Result<String, String> {
    let (overlays, _) = annotations::overlays(hand, header);
    let edits = of(&Rows {
        overlays: &overlays,
        unit: &|channel| unit(header, channel),
    });
    edits.into_iter().try_fold(hand.to_owned(), |hand, edit| {
        let Edit { of, fields } = edit;
        edit::edit(&hand, &Op::Overlay { of, fields }).map_err(message)
    })
}

/// The unit of `channel`, where its values have one.
fn unit<'h>(header: &'h Header, channel: &str) -> Option<&'h str> {
    let stored = header.channels.iter().find(|c| c.name == channel);
    let unit = match stored.map(|c| &c.data) {
        Some(ChannelKind::Analog { unit, .. }) => unit,
        Some(_) => return None,
        None => &header.derived.iter().find(|d| d.name == channel)?.unit,
    };
    (!unit.is_empty()).then_some(unit)
}
