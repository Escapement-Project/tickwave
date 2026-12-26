//! What `tickwave measure` would add to an [`Answer`]: nothing to most.

use super::answer::{Answer, Channel, Digital, Does, Odd};
use crate::question::Class;

/// One in this many of a clock's high pulses, and of its low ones, have a second length where it runs at
/// another speed for a while. Pauses and stretched bits leave one of the two as it was.
const OTHER_SPEED: u64 = 10;

/// A channel whose odd pulses come after another's edges, and that other. `measure` times the first edge
/// after each of the other's, so this is only where that's mostly an odd one: they come sooner than the
/// line's own next edge would, and after at least half of the other's edges.
pub fn after(answer: &Answer) -> Option<[&str; 2]> {
    answer.unlike.iter().find_map(|u| {
        let Odd::Pulses {
            pulse_unit_ticks: unit,
            ..
        } = &u.what
        else {
            return None;
        };
        let near = u
            .beside
            .iter()
            .find(|n| n.median > 0 && (n.within as f64) < unit.0 && 2 * n.near >= n.edges)?;
        Some([&*u.channel, &*near.channel])
    })
}

/// The first clock that runs at more speeds than one: one that a protocol was read by, or that another
/// channel follows. A line whose lengths are multiples of a unit has several of them and is no clock.
pub fn clock(answer: &Answer) -> Option<&str> {
    let read_by = |c: &Channel| {
        let mut ports = answer.reads_as.iter().flat_map(|r| &r.channels);
        ports.any(|p| p.channel == c.name && ["swclk", "scl"].contains(&p.port))
    };
    let leads = |c: &Channel| {
        let mut follows = answer.follows.iter();
        follows.any(|f| f.leader == c.name && f.picks_up.is_none())
    };
    let clock = answer.channels.iter().find(|c| match &c.does {
        Does::Digital(d) => speeds(d) && (read_by(c) || (leads(c) && d.pulse_unit.is_none())),
        _ => false,
    });
    clock.map(|c| &*c.name)
}

fn speeds(d: &Digital) -> bool {
    [&d.lengths.high, &d.lengths.low].iter().all(|classes| {
        let all: u64 = classes.iter().map(|c| c.count).sum();
        let common = |c: &&Class| c.count * OTHER_SPEED >= all;
        classes.iter().filter(common).count() > 1
    })
}
