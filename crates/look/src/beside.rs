//! Where places lie among a channel's edges, and whether they lie nearer to them than chance would put
//! them.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::{ChannelKind, Error, Recording};

use crate::pieces::{Piece, pieces};

/// How surprising a finding has to be to be said, as [`surprise`] counts: chance does as well once in
/// 22,000 tries.
pub(crate) const SURE: f64 = 10.0;
/// Chance does as well as a finding this surprising or less once in 20 tries.
const UNSURPRISING: f64 = 3.0;
/// How many places it takes to say that they are no nearer than chance would have them.
const FEWEST: usize = 5;

/// Where something lies, in the recording's ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub at: i64,
    /// Whether it surely begins there. Where it may not, what set it off may lie elsewhere.
    pub sure: bool,
}

/// The chance that a place put anywhere in two pieces of these lengths lies in some `ticks` of each.
pub(crate) fn chance(lengths: [i64; 2], ticks: i64) -> f64 {
    let sum = |most: i64| -> f64 { lengths.iter().map(|&l| l.min(most) as f64).sum() };
    sum(ticks) / sum(i64::MAX).max(1.0)
}

/// Walks places in order beside a channel's pieces.
pub(crate) struct Walk<'a, P> {
    places: &'a [P],
    at: fn(&P) -> i64,
    before: i64,
}

impl<'a, P> Walk<'a, P> {
    /// `places` in the order of their ticks, which `at` gives.
    pub fn new(places: &'a [P], at: fn(&P) -> i64) -> Self {
        Self {
            places,
            at,
            before: 0,
        }
    }

    /// Gives `each` every place in the next piece, with how long the piece before is and this one, in the
    /// recording's ticks.
    #[inline]
    pub fn add(&mut self, piece: &Piece, mut each: impl FnMut(&'a P, [i64; 2])) {
        let length = piece.to.axis.saturating_sub(piece.from.axis);
        while let Some((place, rest)) = self.places.split_first()
            && (self.at)(place) < piece.to.axis
        {
            self.places = rest;
            if (self.at)(place) >= piece.from.axis {
                each(place, [self.before, length]);
            }
        }
        self.before = length;
    }
}

/// How surprising it is that `seen` places lie where chance would put `expected`: chance does as well
/// less than once in e to this many tries (Chernoff's bound).
pub(crate) fn surprise(seen: f64, expected: f64) -> f64 {
    if seen <= expected {
        return 0.0;
    }
    seen * (seen / expected).ln() - (seen - expected)
}

/// How a set of places lies to a channel's edges.
#[derive(Clone, Debug, PartialEq)]
pub enum Beside {
    /// `near` of the `of` places lie within `within` ticks of an edge, far more than chance would put
    /// there. `median` is how far after the edge they lie, negative before it. In the recording's ticks.
    Edges {
        near: u64,
        of: u64,
        within: i64,
        median: i64,
    },
    /// They lie no nearer to its edges than chance would put them, nor do the sure ones among them.
    Chance,
}

/// How each set of places lies to each digital channel's edges in `span`, for the channels where that
/// can be told, as a channel's index and the answer. A set taken from a channel's own edges lies beside
/// them, and beside those of a channel it follows.
pub fn beside(
    rec: &Recording,
    sets: &[Vec<Place>],
    span: &Range<i64>,
    cancel: &AtomicBool,
) -> Result<Vec<Vec<(usize, Beside)>>, Error> {
    let mut places: Vec<(usize, Place)> = Vec::new();
    for (set, of) in sets.iter().enumerate() {
        places.extend(of.iter().map(|&place| (set, place)));
    }
    places.sort_by_key(|(_, p)| p.at);
    let mut told = vec![Vec::new(); sets.len()];
    for (c, info) in rec.channels().iter().enumerate() {
        if info.kind != ChannelKind::Digital {
            continue;
        }
        let mut found: Vec<Vec<Found>> = vec![Vec::new(); sets.len()];
        let mut walk = Walk::new(&places, |(_, p): &(usize, Place)| p.at);
        pieces(rec, c, span, cancel, |p| {
            walk.add(p, |&(set, place), lengths| {
                found[set].push(Found {
                    after: after(p, place.at),
                    lengths,
                    sure: place.sure,
                });
            });
        })?;
        for (told, found) in told.iter_mut().zip(found) {
            told.extend(judge(found).map(|b| (c, b)));
        }
    }
    Ok(told)
}

/// How far place `at` lies after the nearest edge of the piece around it, negative before it.
fn after(piece: &Piece, at: i64) -> Option<i64> {
    let (since, until) = (at - piece.from.axis, piece.to.axis - at);
    match (piece.edge_begins, piece.edge_ends) {
        (true, true) if until < since => Some(-until),
        (true, _) => Some(since),
        (false, true) => Some(-until),
        (false, false) => None,
    }
}

/// A place beside a channel's edges.
#[derive(Clone, Copy)]
struct Found {
    after: Option<i64>,
    lengths: [i64; 2],
    sure: bool,
}

impl Found {
    fn distance(&self) -> i64 {
        self.after.map_or(i64::MAX, i64::abs)
    }
}

/// How all the places lie. A channel is cleared only where the sure ones by themselves clear it too.
fn judge(found: Vec<Found>) -> Option<Beside> {
    let sure = found.iter().copied().filter(|f| f.sure).collect();
    match lie(found) {
        Some(Beside::Chance) if lie(sure) != Some(Beside::Chance) => None,
        told => told,
    }
}

/// How surprising it is that the nearest quarter of the places lie as near as they do, the nearest
/// three eighths, and so on to all of them.
fn lie(mut found: Vec<Found>) -> Option<Beside> {
    let of = found.len();
    found.sort_by_key(Found::distance);
    let look = |eighths: usize| {
        let near = (of * eighths).div_ceil(8);
        let within = found.get(near.checked_sub(1)?)?.after?.abs();
        let either_side = within.saturating_mul(2).saturating_add(1);
        let expected = found.iter().map(|f| chance(f.lengths, either_side)).sum();
        Some((surprise(near as f64, expected), near, within, expected))
    };
    let (few, most): (Vec<_>, Vec<_>) = (2..=8)
        .filter_map(look)
        .partition(|(_, near, ..)| 2 * near < of);
    let best =
        |looks: &[(f64, usize, i64, f64)]| looks.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0));
    let (sure, near, within, expected) = best(&most)?;
    if sure >= SURE && near as f64 >= 4.0 * expected {
        let mut after: Vec<i64> = found[..near].iter().filter_map(|f| f.after).collect();
        after.sort_unstable();
        return Some(Beside::Edges {
            near: near as u64,
            of: of as u64,
            within,
            median: after[after.len() / 2],
        });
    }
    let surest = best(&few).map_or(sure, |f| f.0.max(sure));
    (of >= FEWEST && surest < UNSURPRISING).then_some(Beside::Chance)
}
