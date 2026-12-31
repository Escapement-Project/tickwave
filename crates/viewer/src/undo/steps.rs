//! The steps that Undo goes back by. One holds each part that a press of the reader's changed, as it was
//! and as it became, so putting it back leaves every other part as it is by then.

use std::sync::Arc;

use escapement_tickwave_present::persistence::View;
use escapement_tickwave_words::{Marked, of, tr_mark};

use super::RowsStand;
use crate::setup_stand::SetupStand;
use crate::sidecar::Agents;

const CHANGED_SINCE: Marked = tr_mark!("the sidecar has changed since");

/// What comes into sight once a step is undone, or made again.
#[derive(Clone, Debug, PartialEq)]
pub enum Sight {
    Note(String),
    Decoder(String),
    Channel(usize),
    /// A tick, and the channel whose row it's at.
    Tick(usize, i64),
}

/// A change in words.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    /// As Undo names it: "note taken out".
    pub says: Marked,
    /// What is said of it beside an Undo of its own, None for nothing.
    pub away: Option<String>,
    /// What to show once it's undone, and once it's made again.
    pub back: Option<Sight>,
    pub forth: Option<Sight>,
}

/// Where two texts differ: at `at`, `was` in the one and `is` in the other.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    at: usize,
    was: Box<str>,
    is: Box<str>,
}

impl Cut {
    /// None where they don't.
    pub fn of(was: &str, is: &str) -> Option<Self> {
        let alike = |(a, b): &(u8, u8)| a == b;
        let at = was.bytes().zip(is.bytes()).take_while(alike).count();
        let at = was.floor_char_boundary(at);
        let (was, is) = (&was[at..], &is[at..]);
        let ends = was.bytes().rev().zip(is.bytes().rev());
        let end = ends.take_while(alike).count();
        let end = was.len() - was.ceil_char_boundary(was.len() - end);
        let [was, is] = [was, is].map(|text| text[..text.len() - end].into());
        (was != is).then_some(Self { at, was, is })
    }

    /// `text` with this taken back.
    pub fn without(&self, text: &str) -> Result<String, String> {
        self.put(text, &self.is, &self.was)
    }

    /// `text` with this made in it again.
    pub fn within(&self, text: &str) -> Result<String, String> {
        self.put(text, &self.was, &self.is)
    }

    fn put(&self, text: &str, out: &str, into: &str) -> Result<String, String> {
        let there = text.get(self.at..).and_then(|t| t.strip_prefix(out));
        let after = there.ok_or_else(|| of(CHANGED_SINCE))?;
        Ok([&text[..self.at], into, after].concat())
    }
}

/// A part as it was, and as it became.
pub type Turn<T> = [Arc<T>; 2];

/// What a press changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changed {
    /// The sidecar's text.
    pub file: Option<Cut>,
    pub agents: Agents,
    /// The persistence views.
    pub laid: Option<Turn<Vec<View>>>,
    pub rows: Option<Turn<RowsStand>>,
    /// What Save makes of a capture or a merge.
    pub setup: Option<Turn<SetupStand>>,
}

impl Changed {
    /// This and then `next`, which left the sidecar's text as `text`.
    fn then(self, next: Self, text: &str) -> Self {
        let file = match (self.file, next.file) {
            (Some(one), Some(next)) => {
                let was = next.without(text).and_then(|between| one.without(&between));
                was.map_or(Some(next), |was| Cut::of(&was, text))
            }
            (one, next) => next.or(one),
        };
        Self {
            file,
            agents: self.agents.then(next.agents),
            laid: both(self.laid, next.laid),
            rows: both(self.rows, next.rows),
            setup: both(self.setup, next.setup),
        }
    }

    /// Whether the document has a part in it.
    pub fn of_file(&self) -> bool {
        self.file.is_some() || !self.agents.is_empty()
    }
}

fn both<T: PartialEq>(one: Option<Turn<T>>, next: Option<Turn<T>>) -> Option<Turn<T>> {
    let turn = match (one, next) {
        (Some([was, _]), Some([_, is])) => Some([was, is]),
        (one, next) => next.or(one),
    };
    turn.filter(|[was, is]| was != is)
}

#[derive(Clone, Debug)]
pub struct Step {
    /// The press it came of, which whatever else that changes joins.
    press: u64,
    pub said: Said,
    pub changed: Changed,
}

/// Those done, and those taken back.
#[derive(Default)]
pub struct Steps {
    done: Vec<Arc<Step>>,
    undone: Vec<Arc<Step>>,
}

impl Steps {
    /// The step that Undo takes back, or with `forth` the one that Redo makes again.
    pub fn next(&self, forth: bool) -> Option<&Arc<Step>> {
        if forth { &self.undone } else { &self.done }.last()
    }

    /// What `press` changed, `said` in words, which left the sidecar's text as `text`: a step of its own,
    /// or more of the one that it made. The step, where there is anything in it.
    pub fn note(
        &mut self,
        press: u64,
        said: Said,
        changed: Changed,
        text: &str,
    ) -> Option<&Arc<Step>> {
        self.undone.clear();
        let step = match self.done.pop_if(|top| top.press == press) {
            Some(top) => {
                let top = Arc::unwrap_or_clone(top);
                Step {
                    changed: top.changed.then(changed, text),
                    ..top
                }
            }
            None => Step {
                press,
                said,
                changed,
            },
        };
        if step.changed == Changed::default() {
            return None;
        }
        self.done.push(Arc::new(step));
        self.done.last()
    }

    /// Takes back the step that Undo does, or with `forth` makes again the one that Redo does.
    pub fn turn(&mut self, forth: bool) -> Option<Arc<Step>> {
        let (from, to) = match forth {
            true => (&mut self.undone, &mut self.done),
            false => (&mut self.done, &mut self.undone),
        };
        let step = from.pop()?;
        to.push(Arc::clone(&step));
        Some(step)
    }

    /// `step`, turned with `forth`, couldn't be: it's to turn again, unless something came after it.
    /// Whether it is.
    pub fn unturn(&mut self, step: &Arc<Step>, forth: bool) -> bool {
        let last = self.next(!forth).is_some_and(|top| Arc::ptr_eq(top, step));
        last && self.turn(!forth).is_some()
    }

    /// The sidecar's text went from `was` to `is` by no change of the reader's, as Save does: the steps
    /// next to it lead from there.
    pub fn rewritten(&mut self, was: &str, is: &str) {
        let next = |steps: &mut Vec<Arc<Step>>, cut: &dyn Fn(&Cut) -> Option<Cut>| {
            let step = steps.iter_mut().rfind(|step| step.changed.file.is_some());
            if let Some(step) = step {
                let file = &mut Arc::make_mut(step).changed.file;
                *file = file.as_ref().and_then(cut);
            }
        };
        next(&mut self.done, &|cut| Cut::of(&cut.without(was).ok()?, is));
        next(&mut self.undone, &|cut| Cut::of(is, &cut.within(was).ok()?));
        self.drop_empty();
    }

    /// The notes are in another sidecar now, whose text the steps don't lead to.
    pub fn refiled(&mut self) {
        for steps in [&mut self.done, &mut self.undone] {
            for step in steps.iter_mut().filter(|step| step.changed.of_file()) {
                let changed = &mut Arc::make_mut(step).changed;
                (changed.file, changed.agents) = Default::default();
            }
        }
        self.drop_empty();
    }

    fn drop_empty(&mut self) {
        for steps in [&mut self.done, &mut self.undone] {
            steps.retain(|step| step.changed != Changed::default());
        }
    }
}

#[cfg(test)]
mod tests;
