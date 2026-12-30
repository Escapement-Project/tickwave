//! Going to a pair: by its row, by what one of the figures over the rows is of, or by its bar. A
//! second press on a figure or a bar goes back.

use std::ops::Range;

use escapement_tickwave_present::decoding::bring;
use escapement_tickwave_view::pairs::Pair;

use super::rows::{One, Order};
use super::{Pairs, Source};
use crate::shelf::act::Act;
use crate::shelf::list::View;
use crate::shelf::table::around;
use crate::shelf::{Asks, List, Shelf, Stands};
use crate::viewer::Alone as Thread;

/// A pair that lies in the window shows as one where it is at least so wide, in points, and takes
/// no more than this share of it.
const LEAST: f64 = 24.0;
const MOST: f64 = 0.8;

/// What a pair is gone to by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shelf) enum By {
    Shortest,
    Median,
    Longest,
    /// The bar of the pairs that last from so many ticks to less than so many.
    Bar(i64, i64),
}

/// What the reader does with pairs that takes more than their list.
#[derive(Clone, Copy, Debug)]
pub(in crate::shelf) enum Does {
    /// Every pair of edges like those the cursors stand on, or no longer.
    Every,
    /// To the pair this stands for, or back from it.
    By(By),
    Found(By, Pair),
    /// To the next pair listed, or the one before.
    Step(bool),
    Zoom,
}

impl Does {
    /// Whether it puts a pair where a note is being written.
    pub fn takes_the_card(self) -> bool {
        matches!(self, Self::By(_) | Self::Found(..) | Self::Step(_))
    }
}

#[derive(Default)]
pub(super) struct Going {
    seen: Option<Seen>,
    /// What stands for a pair that is still looked for.
    sought: Option<(By, Thread<Option<Pair>>)>,
}

/// What was gone to, and from where.
struct Seen {
    by: By,
    from: (Range<i64>, f32),
    /// Where the plot and the list came to: None until they are drawn.
    to: Option<(Range<i64>, f32)>,
}

impl Going {
    /// Whether the pair of `by` was gone to by that.
    pub fn is_at(&self, by: By) -> bool {
        self.seen.as_ref().is_some_and(|seen| seen.by == by)
    }

    /// Takes in where the plot and the list came to, and the pair that was looked for.
    pub fn follow(&mut self, window: &Range<i64>, view: &View) -> Option<Act> {
        if let Some(seen) = &mut self.seen {
            seen.to.get_or_insert_with(|| (window.clone(), view.offset));
        }
        let (by, thread) = self.sought.as_ref()?;
        let (by, (found, ended)) = (*by, thread.take());
        if ended || !found.is_empty() {
            self.sought = None;
        }
        Some(Act::Pairs(Does::Found(by, found.into_iter().next()??)))
    }
}

impl Pairs {
    /// The pair `by` stands for, or has it looked for where the answer doesn't hold it.
    fn sought(&mut self, by: By, from: &Source<'_>) -> Option<Pair> {
        let now = self.now.as_ref()?;
        let pairs = now.pairs.as_ref()?;
        let (least, end) = match by {
            By::Shortest => return pairs.shortest.first().copied(),
            By::Longest => return pairs.longest.first().copied(),
            By::Median => (pairs.median?, pairs.median?.saturating_add(1)),
            By::Bar(least, end) => (least, end),
        };
        let within = |pair: &&Pair| (least..end).contains(&pair.ticks);
        if let Some(pair) = now.first.iter().find(within) {
            return Some(*pair);
        }
        let ask = now.ask.clone();
        let thread = from.viewer.alone(move |recording, cancel, give| {
            let found = ask.within(&(least..end), (Order::Time, 1), recording, cancel);
            give(found.ok().and_then(|found| found.first().copied()));
        });
        self.going.sought = Some((by, thread));
        None
    }
}

impl Shelf<'_> {
    pub(in crate::shelf) fn pairs(&mut self, does: Does, asks: &mut Asks) {
        match does {
            Does::Every => self.every_pair(),
            Does::By(by) => self.pair_by(by, asks),
            Does::Found(by, pair) => self.pair_found(by, pair, asks),
            Does::Step(next) => {
                if let Some(one) = self.state.pairs.beside(next) {
                    self.pair(one, asks);
                }
            }
            Does::Zoom => {
                if let Some(one) = self.state.pairs.selected {
                    asks.window = Some(around(&one.span(), &self.shown.target));
                }
            }
        }
    }

    /// Has the pairs do what `does` with what they are read of.
    fn with_pairs<T>(&mut self, does: impl FnOnce(&mut Pairs, &Source<'_>) -> T) -> T {
        let facts = self.viewer.facts();
        let source = Source {
            viewer: self.viewer,
            shown: self.shown,
            facts: &facts,
            shape: self.shape,
        };
        does(&mut self.state.pairs, &source)
    }

    /// Opens the list on the edges that the cursors stand on, and pressed again gives back what it
    /// was asked before, or shuts it where it wasn't open.
    fn every_pair(&mut self) {
        let open = self.state.open == Some(List::Pairs);
        if !(open && self.state.pairs.every()) {
            self.state.pairs.wants = true;
        } else if !self.state.pairs.back() {
            self.state.open(None);
        }
    }

    fn pair_by(&mut self, by: By, asks: &mut Asks) {
        if let Some((was, _)) = self.state.pairs.going.sought.take()
            && was == by
        {
            return;
        }
        let view = &mut self.state.view;
        if let Some(seen) = (self.state.pairs.going.seen).take_if(|seen| seen.by == by) {
            let (window, offset) = seen.from;
            if let Some((to, stood)) = seen.to {
                asks.window = (to == self.shown.target).then_some(window);
                // Where the reader has scrolled it since, it stays.
                view.back = (stood == view.offset).then_some(offset);
            }
            asks.rows_back = true;
            self.unselect(asks);
            return;
        }
        if let Some(pair) = self.with_pairs(|pairs, from| pairs.sought(by, from)) {
            self.pair_found(by, pair, asks);
        }
    }

    fn pair_found(&mut self, by: By, pair: Pair, asks: &mut Asks) {
        let stands = (self.shown.target.clone(), self.state.view.offset);
        // From one straight to the next, the way back is that of both.
        let from = match self.state.pairs.going.seen.take() {
            Some(seen) if seen.to.as_ref() == Some(&stands) => seen.from,
            _ => stands,
        };
        self.pair(One::Pair(pair), asks);
        self.state.pairs.going.seen = Some(Seen { by, from, to: None });
    }

    /// Selects a pair, or an edge in none, and has the plot show it.
    pub(in crate::shelf) fn pair(&mut self, one: One, asks: &mut Asks) {
        asks.note_shut |= self.state.notes_stand();
        if let Some((_, state)) = &mut self.decoded {
            (state.chosen.selected, state.chosen.gone) = (None, false);
        }
        self.state.stand(Stands::Pair);
        let pairs = &mut self.state.pairs;
        (pairs.selected, pairs.going) = (Some(one), Going::default());
        let (at, window) = (one.span(), &self.shown.target);
        let edge = matches!(one, One::Edge { .. });
        // An edge in no pair needs the room of a pair, or it is a line among all the others.
        let room = match edge.then(|| pairs.usual()).flatten() {
            Some(long) => at.start..at.start.saturating_add(long),
            None => at.clone(),
        };
        let share = (room.end - room.start) as f64 / (window.end - window.start).max(1) as f64;
        let width = f64::from(self.shown.plot.end - self.shown.plot.start);
        let seen = room.is_empty() || (edge || share <= MOST) && share * width >= LEAST;
        asks.window = match seen {
            true => bring(window, at),
            false => Some(around(&room, window)),
        };
        asks.channels = self.state.pairs.channels(&one);
    }
}
