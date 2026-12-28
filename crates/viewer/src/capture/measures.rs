//! The figures that notes measure, read on a worker: all that a frame shows are asked for together,
//! and one read of the recording gives them.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use eframe::egui;
use escapement_tickwave_egui::Viewer;
use escapement_tickwave_egui::view::readouts::{Measure, Reading, measure_reading};
use escapement_tickwave_egui::view::{Error, Recording};

use crate::read;

/// The most edges a figure is read from as the ends of the note being written move.
const WHILE_WRITING: u64 = 200_000;

/// A digital channel's edges over a span, and what to read of them.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Ask {
    pub(super) channel: usize,
    pub(super) span: Range<i64>,
    pub(super) what: Measure,
    /// The span's ends are being moved: nothing is read of one with too many edges for that.
    pub(super) moves: bool,
}

/// None where the span has too few edges to say anything.
pub(super) type Answer = Result<Option<Reading>, String>;

#[derive(Default)]
pub(super) struct Measures {
    /// What this frame has asked for so far.
    wanted: Vec<Ask>,
    read: read::Read<Vec<Ask>, Vec<(Ask, Answer)>>,
}

impl Measures {
    /// The recording has grown: what was read is read again.
    pub(super) fn grew(&mut self) {
        self.read.grew();
    }

    /// What `ask` reads, once that is there. It is read for as long as each frame asks for it.
    pub(super) fn of(&mut self, ask: Ask) -> Option<Answer> {
        let read = (self.read.answer.iter().flatten()).find_map(|(of, says)| {
            let same = *of == ask;
            same.then(|| says.clone())
        });
        let stopped = || self.read.problem.clone().map(Err);
        let answer = read.or_else(stopped);
        if !self.wanted.contains(&ask) {
            self.wanted.push(ask);
        }
        answer
    }

    /// Reads what was asked for since the last call.
    pub(super) fn read(&mut self, ctx: &egui::Context, viewer: &Arc<Viewer>) {
        let wanted = std::mem::take(&mut self.wanted);
        let ask = (!wanted.is_empty()).then_some(wanted);
        // One read before stays until the next is in: most of what it says is asked for again.
        (self.read).ask(
            ctx,
            viewer,
            (ask, true),
            "tickwave measure",
            |r, asks, cancel| read_all(r, asks, cancel),
        );
    }
}

fn read_all(r: &Recording, asks: &[Ask], cancel: &AtomicBool) -> Vec<(Ask, Answer)> {
    let of = |ask: &Ask| (ask.clone(), one(r, ask, cancel).map_err(|e| e.to_string()));
    asks.iter().map(of).collect()
}

/// `ask`'s reading, as the web's insets read it: the span's edges and gaps, to the digit of the
/// channel's source's tick.
fn one(r: &Recording, ask: &Ask, cancel: &AtomicBool) -> Result<Option<Reading>, Error> {
    let (from, to) = (ask.span.start, ask.span.end);
    if ask.moves && r.edge_count(ask.channel, from, to, cancel)? > WHILE_WRITING {
        return Ok(None);
    }
    let edges = r.source_edges(ask.channel, ask.span.clone(), cancel)?;
    Ok(measure_reading(ask.what, &edges, r.timebase()))
}
