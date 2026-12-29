//! A channel's stretches of edges and the pauses between them, and which stretches are alike.
//!
//! [`pause_of`] finds in a channel's classes how long a pause is, and says nothing where no length
//! stands out from the rest. [`Cutter`] then cuts the channel there on a second read.

use std::ops::Range;

use escapement_tickwave_view::spans::Tick;

use crate::lengths::{Class, Lengths};
use crate::pieces::Piece;

/// The shortest pause is this many times longer than the longest length that isn't one.
const STANDS_OUT: f64 = 3.0;
/// How many lengths a channel has at least, before a pause among them says anything.
const FEWEST: u64 = 8;
/// How many kinds of stretch are told apart.
const KINDS: usize = 32;
/// How many of a kind's classes are kept.
const CLASSES: usize = 12;

/// A channel's stretches of edges, between pauses that stand out from its other lengths. Lengths are
/// in the channel's source's ticks, and places in the recording's.
#[derive(Clone, Debug, PartialEq)]
pub struct Stretches {
    pub count: u64,
    /// The shortest pause and the longest.
    pub pauses: (i64, i64),
    /// Each kind of stretch, in the order of their first ones, 32 at most.
    pub kinds: Vec<Stretch>,
    /// How many stretches are like none of `kinds`.
    pub others: u64,
}

/// Stretches alike: about as many edges in each, and about as long, to 3 %.
#[derive(Clone, Debug, PartialEq)]
pub struct Stretch {
    pub count: u64,
    /// The first one, from its first edge to its last.
    pub first: Range<i64>,
    /// The first one's edges, and how long it is.
    pub edges: u64,
    pub length: i64,
    /// Whether a pause was seen on each side of each. If not, each may be part of a longer one: the
    /// recording begins or ends there, or samples were lost.
    pub whole: bool,
    /// The lengths in all of them, those that take the most time first, 12 at most.
    pub classes: Vec<Class>,
}

/// What parts a channel's stretches.
#[derive(Clone, Debug)]
pub struct Pause {
    /// The longest length that isn't one.
    under: i64,
    /// The shortest and the longest.
    pauses: (i64, i64),
}

impl Pause {
    pub fn shortest(&self) -> i64 {
        self.pauses.0
    }
}

/// The widest step from one class to the next, past the shortest three quarters of the lengths. A
/// stretch has more lengths in it than pauses beside it, so a clock that is high for a hundredth of
/// its period has no pauses.
pub fn pause_of(classes: &[Class]) -> Option<Pause> {
    let count: u64 = classes.iter().map(|c| c.count).sum();
    let longest = classes.last().filter(|_| count >= FEWEST)?.most;
    let mut below = 0;
    let mut widest = (STANDS_OUT, None);
    for w in classes.windows(2) {
        below += w[0].count;
        let step = w[1].least as f64 / w[0].most.max(1) as f64;
        if 4 * below >= 3 * count && step >= widest.0 {
            let pause = Pause {
                under: w[0].most,
                pauses: (w[1].least, longest),
            };
            widest = (step, Some(pause));
        }
    }
    widest.1
}

/// The stretch under way.
struct Open {
    from: Tick,
    to: Tick,
    edges: u64,
    /// Whether a pause came before it.
    paused: bool,
}

/// Cuts a channel into stretches, given its pieces in order.
pub struct Cutter {
    pause: Pause,
    open: Option<Open>,
    /// The lengths in the stretch under way.
    lengths: Lengths,
    count: u64,
    /// How many stretches are one edge.
    single: u64,
    kinds: Vec<(Stretch, Lengths)>,
    others: u64,
}

impl Cutter {
    pub fn new(pause: Pause) -> Self {
        Self {
            pause,
            open: None,
            lengths: Lengths::default(),
            count: 0,
            single: 0,
            kinds: Vec::new(),
            others: 0,
        }
    }

    #[inline]
    pub fn add(&mut self, p: &Piece) {
        let paused = p.length() > self.pause.under;
        if let Some(open) = &mut self.open
            && p.is_pulse()
            && !paused
        {
            open.to = p.to;
            open.edges += 1;
            self.lengths.add(p.length(), p.from.axis);
            return;
        }
        self.close(paused);
        self.open = p.edge_ends.then_some(Open {
            from: p.to,
            to: p.to,
            edges: 1,
            paused,
        });
    }

    fn close(&mut self, paused: bool) {
        let Some(open) = self.open.take() else {
            return;
        };
        let edges = open.edges;
        let length = open.to.source.saturating_sub(open.from.source);
        let whole = open.paused && paused;
        self.count += 1;
        self.single += u64::from(edges == 1);
        let like = |k: &&mut (Stretch, Lengths)| {
            let k = &k.0;
            k.whole == whole
                && alike(k.edges as f64, edges as f64, 0.03)
                && alike(k.length as f64, length as f64, 0.03)
        };
        if let Some((kind, lengths)) = self.kinds.iter_mut().find(like) {
            kind.count += 1;
            lengths.merge(&self.lengths);
        } else if self.kinds.len() < KINDS {
            let kind = Stretch {
                count: 1,
                first: open.from.axis..open.to.axis,
                edges,
                length,
                whole,
                classes: Vec::new(),
            };
            self.kinds.push((kind, self.lengths.clone()));
        } else {
            self.others += 1;
        }
        self.lengths.clear();
    }

    /// What it found, once the channel's last piece is in. A clock that slows down has long lengths
    /// one after another, not pauses: then many a stretch would be one edge, and nothing is said.
    pub fn finish(self) -> Option<Stretches> {
        if self.count < 2 || 4 * self.single > self.count {
            return None;
        }
        let kinds = self.kinds.into_iter().map(|(kind, lengths)| {
            let mut classes = lengths.classes();
            classes.sort_by_key(|c| std::cmp::Reverse(c.total));
            classes.truncate(CLASSES);
            Stretch { classes, ..kind }
        });
        Some(Stretches {
            count: self.count,
            pauses: self.pause.pauses,
            kinds: kinds.collect(),
            others: self.others,
        })
    }
}

/// Whether two sizes differ by a share `by` of the larger or less.
pub(crate) fn alike(a: f64, b: f64, by: f64) -> bool {
    (a - b).abs() <= by * a.abs().max(b.abs())
}
