//! The edges that met as a drag put a group of channels where it lies.

use std::fmt::Display;

use escapement_tickwave_words::tr;

/// An edge of a channel, by its tick as the channel's own clock has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeOf {
    pub channel: usize,
    pub tick: i64,
    pub rises: bool,
}

/// An edge that a drag put on another channel's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Met {
    pub moved: EdgeOf,
    pub onto: EdgeOf,
}

impl Met {
    /// `PGOOD ↑ on nRESET ↑`, each channel by the name `called` gives it.
    pub fn words<N: Display>(&self, called: impl Fn(usize) -> N) -> String {
        let [moved, onto] = [self.moved, self.onto].map(|e| {
            let way = if e.rises { '\u{2191}' } else { '\u{2193}' };
            format!("{} {way}", called(e.channel))
        });
        tr!("{label} on {name}", label = moved, name = onto)
    }
}
