//! A graph that is read in a page of an app's own (`article::Article`): the window's buttons, the
//! cursors' flags and the time axis on one line over the rows, no recording small over them, no grips,
//! and a lane of notes only as tall as the recording's own need.

use escapement_tickwave_view::format::annotations::Annotation;
use escapement_tickwave_view::notes::{self as lanes, NoteIn};

use super::*;
use crate::notes::GAP;

/// The most lines the notes have here.
const LINES: usize = 2;
/// The notes are counted into lines while the recording has at most this many.
const COUNTED: usize = 256;

/// The lines the notes take, kept until what they were counted from is another.
#[derive(Clone, Debug)]
pub(super) struct Lines {
    of: Counted,
    lines: usize,
}

/// What they are counted from: the viewer, the channels shown, the plot's width, and how many notes
/// were read and how many a decode resolves.
#[derive(Clone, Debug, PartialEq)]
struct Counted {
    viewer: u64,
    names: Vec<String>,
    width: u32,
    notes: [usize; 2],
}

impl Graph<'_> {
    /// Has the graph read and not worked on, the buttons back and forward as `leads` has them
    /// (`Overview::leads`). Its rows take the height they need.
    #[cfg_attr(
        not(feature = "article"),
        expect(dead_code, reason = "only an article's graph is one")
    )]
    pub(crate) fn for_reading(self, leads: [bool; 2]) -> Self {
        let mut graph = self.overview(Overview {
            leads,
            ..Overview::default()
        });
        graph.extras.marker_list = Some((None, COUNTED));
        graph.bare = true;
        graph
    }

    /// The most lines the lane of notes has.
    pub(super) fn most_lines(&self) -> usize {
        if self.bare { LINES } else { NOTE_LANES }
    }

    /// Whether a page of notes is asked for: one that is read asks before it has a lane too, to know
    /// whether any lies on the channels shown.
    pub(super) fn asks_notes(&self, layout: &Layout, facts: &Facts) -> bool {
        layout.notes.is_some() || (self.bare && facts.markers)
    }

    /// The buttons and the flags on the axis's line, where they have none of their own.
    pub(super) fn on_axis_line(&self, layout: &mut Layout) {
        if self.bare {
            let (across, axis) = (layout.plot.x_range(), layout.axis.y_range());
            layout.overview = Some(Rect::from_x_y_ranges(across, axis.min..=axis.min));
            layout.strip = Some(Rect::from_x_y_ranges(layout.rect.x_range(), axis));
        }
    }

    /// How many lines the notes on the channels shown take: none where there are none, one where they
    /// clear each other from the whole recording down to a tick a point, else two; and two until they
    /// are all read.
    pub(super) fn lines_read(
        &self,
        facts: &Facts,
        held: Option<&Held>,
        memory: &mut Memory,
    ) -> usize {
        if !facts.markers && self.decoded.cited.is_empty() {
            return 0;
        }
        let Some(answer) = held.map(|h| &h.answer) else {
            return LINES;
        };
        let markers = &answer.markers;
        if markers.notes_anywhere == Some(false) && self.decoded.cited.is_empty() {
            return 0;
        }
        let whole = markers.list.as_ref().filter(|l| l.entries.len() == l.total);
        let Some((list, extent)) = whole.zip(answer.extent.as_ref()) else {
            return LINES;
        };
        let width =
            (memory.shown.as_ref()).map_or(0.0, |s| (s.plot.end - s.plot.start).round()) as u32;
        let of = Counted {
            viewer: self.viewer.id(),
            names: self.noted(facts),
            width,
            notes: [list.total, self.decoded.cited.len()],
        };
        if let Some(kept) = memory.lines.as_ref().filter(|kept| kept.of == of) {
            return kept.lines;
        }
        let none = Default::default();
        let taken = |a: &Annotation| lanes::takes(a, &of.names, &none);
        let own = list.entries.iter().map(|m| (&m.annotation, None));
        let cited = (self.decoded.cited.iter()).map(|c| (&c.annotation, Some(c.anchor)));
        let mut notes: Vec<_> = own.chain(cited).filter(|n| taken(n.0)).collect();
        notes.sort_by(|a, b| lanes::by_time(a.0, b.0));
        let lines = lines_of(&notes, extent, width);
        memory.lines = Some(Lines { of, lines });
        lines
    }
}

/// How many lines `notes`, each with the tick it is anchored at where it has one, take over `extent`,
/// `width` points wide.
fn lines_of(notes: &[(&Annotation, Option<i64>)], extent: &Range<i64>, width: u32) -> usize {
    let ins: Vec<NoteIn<'_>> = (notes.iter())
        .map(|&(a, at)| NoteIn {
            start: a.start,
            end: a.end,
            text: "",
            at,
        })
        .collect();
    let one = |window: &Range<i64>, width: u32| {
        let at = lanes::lane_x(window, width);
        lanes::layout(&ins, at, 0.0..f64::from(width), 1, |_| 0.0, GAP).len() == ins.len()
    };
    let span = u32::try_from(extent.end - extent.start).unwrap_or(u32::MAX);
    match ins.is_empty() {
        true => 0,
        false if one(extent, width) && one(extent, span) => 1,
        false => LINES,
    }
}
