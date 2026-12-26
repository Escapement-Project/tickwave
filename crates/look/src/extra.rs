//! One edge too many on a clock: a guess, and made only where the clock's phase turns over.
//!
//! An edge that wasn't on the wire splits a half-period in two, and from there on the clock reads high
//! where it is low. An edge that is missing later runs two half-periods into one, and turns it back.
//! Between the two, the edges keep the clock's own times. A clock that only has a short half-period now
//! and then, or a host that pauses, does one of these things and not the others.

use crate::lengths::Class;
use crate::pieces::Piece;

/// How many are kept.
const KEPT: usize = 256;
/// How many half-periods the clock keeps to its times, turned over, at least.
const FEWEST: u32 = 4;
/// A short half-period that is commoner than this is the clock's own.
const RARE: u64 = 3;

/// An edge that was probably not on the wire. Places are in the recording's ticks.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtraEdge {
    pub at: i64,
    /// The shorter part of the half-period it splits, in the channel's source's ticks.
    pub short: i64,
    /// The start of the long half-period that turns the clock back.
    pub until: i64,
}

/// A clock turned over.
struct Turned {
    edge: ExtraEdge,
    /// The level of the short part.
    level: bool,
    /// How long low and high last now: as long as high and low did.
    halves: [i64; 2],
    /// The part after the edge, and how far the two parts together are from a half-period.
    rest: i64,
    off: u64,
    kept: u32,
}

/// Goes through a channel's pulses in order for extra edges.
#[derive(Default)]
pub struct Extra {
    /// The last five half-periods, the latest last, or zeros.
    last: [i64; 5],
    turned: Option<Turned>,
    found: Vec<ExtraEdge>,
}

/// Whether a half-period lasts as long as it should, to an eighth and a tick.
fn keeps(length: i64, expected: i64) -> bool {
    length.abs_diff(expected) <= expected.unsigned_abs() / 8 + 1
}

impl Extra {
    /// Takes the next piece of the channel, whose lengths low and high have the classes `lengths`.
    #[inline]
    pub fn add(&mut self, p: &Piece, lengths: [&[Class]; 2]) {
        let length = p.length();
        if !p.is_pulse() {
            self.last = [0; 5];
            self.turned = None;
            return;
        }
        if let Some(turned) = &mut self.turned {
            let half = turned.halves[usize::from(p.level)];
            if keeps(length, half) {
                // Either edge of a short part may be the one too many: it's the one whose two parts come
                // nearer to a half-period.
                if turned.kept == 0
                    && turned.rest.saturating_add(length).abs_diff(half) < turned.off
                {
                    turned.edge.at = p.from.axis;
                }
                turned.kept += 1;
            } else {
                self.turn_back(p, lengths);
            }
        } else {
            self.turn(p);
        }
        let [_, a, b, c, d] = self.last;
        self.last = [a, b, c, d, length];
    }

    /// Whether `p` and the half-period before it are one, split. The two of each level before them say
    /// how long it should be.
    #[inline]
    fn turn(&mut self, p: &Piece) {
        let [split, other, split_again, other_again, begin] = self.last;
        let rest = p.length();
        if split >= 4
            && keeps(begin.saturating_add(rest), split_again)
            && keeps(split, split_again)
            && keeps(other, other_again)
        {
            let mut halves = [split_again; 2];
            halves[usize::from(!p.level)] = other_again;
            self.turned = Some(Turned {
                edge: ExtraEdge {
                    at: p.from.axis,
                    short: begin.min(rest),
                    until: 0,
                },
                level: p.level == (rest < begin),
                halves,
                rest,
                off: begin.saturating_add(rest).abs_diff(split_again),
                kept: 0,
            });
        }
    }

    /// The clock no longer keeps its times turned over. It was turned if `p` is two half-periods in one,
    /// which turns it back.
    fn turn_back(&mut self, p: &Piece, lengths: [&[Class]; 2]) {
        let Some(turned) = self.turned.take() else {
            return;
        };
        let edge = turned.edge;
        let rare = lengths[usize::from(turned.level)]
            .iter()
            .any(|c| (c.least..=c.most).contains(&edge.short) && c.count <= RARE);
        let both = turned.halves[0].saturating_add(turned.halves[1]);
        if turned.kept >= FEWEST && keeps(p.length(), both) && rare && self.found.len() < KEPT {
            self.found.push(ExtraEdge {
                until: p.from.axis,
                ..edge
            });
        }
    }

    pub fn finish(self) -> Vec<ExtraEdge> {
        self.found
    }
}
