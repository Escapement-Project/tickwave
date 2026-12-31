//! What a capture holds, told in a few statements: what each channel does, which channel follows which,
//! and what is unlike the rest.
//!
//! [`look`] reads a recording's stored channels twice each, an analog one three times, and keeps no list
//! of edges, so its memory doesn't grow with the recording. [`beside`] then tells whose edges a set of
//! places lies beside. [`names`] says what a view calls the channels.
//!
//! [`Crossings`] reads the digital channel that two levels give of an analog one, by the rule in
//! [`thresholds`].
//!
//! A rule that can't tell says nothing: an `Option` is None, or a list leaves the case out. No length is
//! measured across lost samples, nor before a channel's first edge or after its last.

mod beside;
mod crossings;
mod dot_row;
mod edges;
mod extra;
mod follows;
mod lasts;
mod lengths;
mod levels;
pub mod names;
mod pieces;
mod rests;
mod room;
mod side_by_side;
mod stretches;
mod swings;
pub mod thresholds;
mod trace;
mod unit;

pub use beside::{Beside, Place, beside};
pub use crossings::{Crossing, Crossings, Edge, Tails};
pub use dot_row::{DotRow, LengthLabel};
pub use edges::{Edges, Unseen};
pub use extra::ExtraEdge;
pub use follows::{After, Follows};
pub use lasts::{Counted, Dots, Grid, Lasts, Scale, Spot};
pub use lengths::{Class, Figures, Lengths};
pub use levels::{Analog, Between, Burst, Bursts, Level};
pub use pieces::{Piece, pieces, pulses};
pub use rests::rests;
pub use room::{Room, Sizes};
pub use side_by_side::side_by_side;
pub use stretches::{Stretch, Stretches};
pub use swings::{Back, Swings, swings};
pub use trace::Trace;
pub use unit::Unit;

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::{ChannelKind, Error, Recording};

use edges::Tally;
use extra::Extra;
use follows::{Gather, Leader, Picked, Traits};
use levels::analog;
use stretches::{Cutter, Pause};
use unit::Odd;

/// What a recording holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// Each of the recording's channels, by its index.
    pub channels: Vec<Channel>,
    pub follows: Vec<Follows>,
}

/// What one channel does.
#[derive(Clone, Debug, PartialEq)]
pub enum Channel {
    Digital(Digital),
    Analog(Analog),
    /// A channel no rule looks at: one worked out from others, or one this version can't read.
    Untold,
}

/// What a digital channel does. Lengths are its pulses', in its source's ticks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Digital {
    pub edges: Edges,
    pub unseen: Unseen,
    pub low: Vec<Class>,
    pub high: Vec<Class>,
    /// Low and high together.
    pub all: Vec<Class>,
    pub stretches: Option<Stretches>,
    pub unit: Option<Unit>,
    /// The first 256 of them.
    pub extra_edges: Vec<ExtraEdge>,
}

/// What the second pass over a digital channel needs of the first.
struct First {
    channel: usize,
    lengths: Digital,
    pause: Option<Pause>,
    unit: Option<f64>,
}

/// What the first pass over a channel gives.
enum Pass {
    First((First, Traits, Vec<Picked>)),
    Done(Channel),
}

/// Looks at a recording over axis ticks `span`, for `asked` channels, or all where there are none. Of a
/// channel that wasn't asked for, only what tells something of others is there: nothing of an analog
/// one, and no unit or extra edges of a digital one.
pub fn look(
    rec: &Recording,
    asked: &[usize],
    span: &Range<i64>,
    cancel: &AtomicBool,
) -> Result<Look, Error> {
    let is_asked = |c: usize| asked.is_empty() || asked.contains(&c);
    let kinds: Vec<ChannelKind> = rec.channels().iter().map(|info| info.kind).collect();
    let digital = (kinds.iter()).filter(|k| **k == ChannelKind::Digital);
    let gathers = digital.count();
    let read = side_by_side(kinds.len(), |c| match kinds[c] {
        ChannelKind::Digital => {
            first(rec, c, span, cancel, Gather::new(c, gathers)).map(Pass::First)
        }
        ChannelKind::Analog if is_asked(c) => {
            analog(rec, c, span, cancel).map(|a| Pass::Done(Channel::Analog(a)))
        }
        _ => Ok(Pass::Done(Channel::Untold)),
    });
    let mut channels = vec![Channel::Untold; kinds.len()];
    let mut traits = vec![Traits::default(); channels.len()];
    let mut picked = Vec::new();
    let mut firsts = Vec::new();
    for (c, pass) in read.into_iter().enumerate() {
        match pass? {
            Pass::Done(channel) => channels[c] = channel,
            Pass::First((first, of, edges)) => {
                firsts.push(first);
                traits[c] = of;
                picked.extend(edges);
            }
        }
    }
    picked.sort_by_key(Picked::at);
    let read = side_by_side(firsts.len(), |i| -> Result<_, Error> {
        let first = &firsts[i];
        let mut leader = Leader::new(first.channel, &traits[first.channel], &picked);
        let asked = is_asked(first.channel);
        let digital = second(rec, first, asked, span, cancel, &mut leader)?;
        Ok((digital, leader.finish(&traits)))
    });
    let mut best = vec![None; channels.len()];
    for (first, read) in firsts.iter().zip(read) {
        let (digital, followers) = read?;
        channels[first.channel] = Channel::Digital(digital);
        follows::sooner(&mut best, followers);
    }
    Ok(Look {
        channels,
        follows: follows::settle(best),
    })
}

/// The first pass over a digital channel: its edges and lengths, and what the rules make of those.
fn first(
    rec: &Recording,
    channel: usize,
    span: &Range<i64>,
    cancel: &AtomicBool,
    mut gather: Gather,
) -> Result<(First, Traits, Vec<Picked>), Error> {
    let (mut low, mut high) = (Lengths::default(), Lengths::default());
    let mut tally = Tally::new(span.start);
    pieces(rec, channel, span, cancel, |p| {
        tally.add(p);
        if p.is_pulse() {
            let lengths = if p.level { &mut high } else { &mut low };
            lengths.add(p.length(), p.from.axis);
        }
        gather.add(p);
    })?;
    let m = rec.mapping(channel)?.m();
    let scale = m.num() as f64 / m.den() as f64;
    let mut both = low.clone();
    both.merge(&high);
    let (traits, picked) = gather.finish([&low, &high], &both, scale);
    let lengths = Digital {
        edges: tally.finish(),
        unseen: Unseen::of(&rec.known(channel)?, span),
        low: low.classes(),
        high: high.classes(),
        ..Digital::default()
    };
    let all = both.classes();
    let first = First {
        channel,
        pause: stretches::pause_of(&all),
        unit: unit::find(&both, &all),
        lengths: Digital { all, ..lengths },
    };
    Ok((first, traits, picked))
}

/// The second pass over a digital channel: what needs its lengths known.
fn second(
    rec: &Recording,
    first: &First,
    asked: bool,
    span: &Range<i64>,
    cancel: &AtomicBool,
    leader: &mut Leader,
) -> Result<Digital, Error> {
    let mut digital = first.lengths.clone();
    let mut cutter = first.pause.clone().map(Cutter::new);
    let mut odd = first.unit.filter(|_| asked).map(Odd::new);
    let mut extra = asked.then(Extra::default);
    pieces(rec, first.channel, span, cancel, |p| {
        if let Some(cutter) = &mut cutter {
            cutter.add(p);
        }
        if let Some(odd) = &mut odd {
            odd.add(p);
        }
        leader.add(p);
        if let Some(extra) = &mut extra {
            extra.add(p, [&digital.low, &digital.high]);
        }
    })?;
    digital.stretches = cutter.and_then(Cutter::finish);
    digital.unit = odd.and_then(Odd::finish);
    digital.extra_edges = extra.map(Extra::finish).unwrap_or_default();
    Ok(digital)
}
