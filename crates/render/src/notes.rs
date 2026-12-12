//! The lane of notes over the rows, as the web view draws it (plot.ts's `#drawLane`): each
//! annotation the lane takes over the window as a bracket over its span or a tick at its point,
//! with its label where `notes::layout` finds it room, in three sub-lanes. The view crate lays the
//! window's page out as a view asks for it (`MarkerQuery::notes`); a decode's aliases of decoded
//! items join it at their anchors, dashed in the attention ink where the item is missing. An
//! inset's lane (inset.ts) has one sub-lane, of the annotations inside its own.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_present::decoding::cite::{Aliased, Look};
use escapement_tickwave_view::format::annotations::Annotation;
use escapement_tickwave_view::notes::{self, NoteIn, NoteOut};
use escapement_tickwave_view::{MarkerQuery, NoteLane, Query, Recording};

use crate::Error;
use crate::plot::{LABEL_PX, Layout};
use crate::scene::{Dash, Item, Paint};
use crate::text::{Face, Text};

/// A sub-lane's height, and how many a view's lane and an inset's have (plot.ts's `LANE_ROW`, the
/// elements' `lanes`).
const ROW: f64 = 18.0;
const SUB_LANES: usize = 3;
const INSET_LANES: usize = 1;
/// Room kept between two labels in a sub-lane.
const GAP: f64 = 8.0;
/// A missing alias's dash and gap, in CSS px. A pending alias draws as a current one: none is left
/// pending once the decode has run to the recording's end.
const DASH: [f64; 2] = [3.0, 2.0];
/// What an empty lane says.
const EMPTY: &str = "No annotations on the channels shown";

/// A view's lane's height, its sub-lanes and two px over and under them.
pub(crate) const HEIGHT: f64 = SUB_LANES as f64 * ROW + 4.0;
/// An inset's.
pub(crate) const INSET_HEIGHT: f64 = INSET_LANES as f64 * ROW + 4.0;

/// The annotation an inset is drawn over: its span, and its id and the id it refers to, which its
/// lane leaves out.
#[derive(Clone, Debug)]
pub(crate) struct Inset {
    pub start: i64,
    pub end: Option<i64>,
    pub own: Vec<String>,
}

/// A note the lane takes: its span, its text, an alias's anchor, and how it draws.
struct Note {
    start: i64,
    end: Option<i64>,
    text: String,
    anchor: Option<i64>,
    look: Look,
}

/// The lane laid out over the plot: its notes, where each lies in CSS px, and whether it says it
/// has none.
pub(crate) struct Lane {
    notes: Vec<Note>,
    out: Vec<NoteOut>,
    says: bool,
}

/// The lane over `window` across `l`'s plot, for `channels` shown, by name: the page the view lays
/// out at the plot's width in whole px, and each of `aliases` the lane takes whose anchor lies in
/// the window, in the lane's order (`notes::by_time`, then sidecar order).
pub(crate) fn lay_out(
    rec: &Recording,
    channels: &[String],
    window: &Range<i64>,
    l: &Layout,
    aliases: &[Aliased],
    text: &Text,
    cancel: &AtomicBool,
) -> Result<Lane, Error> {
    // A bundle that doesn't read places no note, and the lane says nothing of it, as a view's
    // lane says nothing where its annotations have errors.
    if rec.load_markers().is_err() {
        return Ok(Lane {
            notes: vec![],
            out: vec![],
            says: false,
        });
    }
    let width = (l.right - l.left).round().max(1.0) as u32;
    let mut q = Query::new(window.clone(), width);
    let mut markers = MarkerQuery::default();
    markers.limit = SUB_LANES * (width as usize + 3);
    markers.notes = Some(NoteLane::new(channels.to_vec(), width, SUB_LANES));
    q.markers = markers;
    let answer = rec.query(&q, cancel)?;
    let page = answer.markers.window;
    let own = (page.entries.into_iter()).map(|m| {
        let note = Note {
            start: m.annotation.start,
            end: m.annotation.end,
            text: notes::text(&m.annotation),
            anchor: None,
            look: Look::Current,
        };
        (m.annotation, m.cursor.arrival, note)
    });
    let none = HashSet::new();
    let cited = (aliases.iter())
        .filter(|a| window.contains(&a.anchor))
        .filter(|a| notes::takes(&a.annotation, channels, &none))
        .map(|a| {
            let note = Note {
                start: a.annotation.start,
                end: a.annotation.end,
                text: notes::text(&a.annotation),
                anchor: Some(a.anchor),
                look: a.look,
            };
            (a.annotation.clone(), a.place as u64, note)
        });
    let mut list: Vec<_> = own.chain(cited).collect();
    list.sort_by(|a, b| notes::by_time(&a.0, &b.0).then(a.1.cmp(&b.1)));
    let notes: Vec<Note> = list.into_iter().map(|(_, _, n)| n).collect();
    let out = place(&notes, window, l, SUB_LANES, text);
    // An alias naming no channel lies on every one, as an annotation does.
    let shown = |a: &Aliased| {
        let c = &a.annotation.channels;
        c.is_empty() || c.iter().any(|c| channels.contains(c))
    };
    let says = answer.markers.notes_anywhere == Some(false) && !aliases.iter().any(shown);
    Ok(Lane { notes, out, says })
}

/// The annotations an inset's lane takes (inset.ts's `#inside`): each span wholly inside the
/// inset's own, on one of `channels` or on every channel, but the inset's own annotation and the
/// one it refers to, by the lane's rule (`notes::takes`), in the lane's order. None in a point's
/// inset, or where the recording's annotations don't read.
pub(crate) fn inside(rec: &Recording, channels: &[String], inset: &Inset) -> Vec<Annotation> {
    let Some(end) = inset.end else {
        return vec![];
    };
    if rec.load_markers().is_err() {
        return vec![];
    }
    let mut list = vec![];
    let mut after = None;
    loop {
        let page = rec.markers(inset.start..end.saturating_add(1), after, 4096);
        list.extend(page.entries);
        match page.next {
            Some(next) => after = Some(next),
            None => break,
        }
    }
    // The generated annotations a hand-written one refers to, which it stands for.
    let named: HashSet<&str> = (list.iter())
        .filter_map(|m| m.annotation.target.as_deref())
        .collect();
    let mut taken: Vec<Annotation> = (list.iter())
        .map(|m| &m.annotation)
        .filter(|a| a.end.is_some_and(|e| e <= end) && !inset.own.contains(&a.id))
        .filter(|a| notes::takes(a, channels, &named))
        .cloned()
        .collect();
    taken.sort_by(notes::by_time);
    taken
}

/// An inset's lane over `window` across `l`'s plot: `taken`, from `inside`, in its one sub-lane.
pub(crate) fn lay_out_inset(
    taken: &[Annotation],
    window: &Range<i64>,
    l: &Layout,
    text: &Text,
) -> Lane {
    let notes: Vec<Note> = (taken.iter())
        .map(|a| Note {
            start: a.start,
            end: a.end,
            text: notes::text(a),
            anchor: None,
            look: Look::Current,
        })
        .collect();
    let out = place(&notes, window, l, INSET_LANES, text);
    Lane {
        notes,
        out,
        says: false,
    }
}

/// Where `notes` lie on the plot, in `sub_lanes`, as `notes::layout` lays them out across the
/// plot's width in whole px.
fn place(
    notes: &[Note],
    window: &Range<i64>,
    l: &Layout,
    sub_lanes: usize,
    text: &Text,
) -> Vec<NoteOut> {
    let width = (l.right - l.left).round().max(1.0) as u32;
    let ins: Vec<NoteIn<'_>> = (notes.iter())
        .map(|n| NoteIn {
            start: n.start,
            end: n.end,
            text: &n.text,
            at: n.anchor,
        })
        .collect();
    let measure = |s: &str| f64::from(text.width(Face::Text400, LABEL_PX as f32, s));
    let x_at = notes::lane_x(window, width);
    let mut out = notes::layout(&ins, x_at, 0.0..f64::from(width), sub_lanes, measure, GAP);
    // Onto the plot, by its scale: the ticks then lie on the traces' x.
    let per = (l.right - l.left) / f64::from(width);
    for o in &mut out {
        let on = |x: f64| l.left + x * per;
        (o.x0, o.x1, o.label_x) = (on(o.x0), on(o.x1), on(o.label_x));
        (o.left, o.right) = (on(o.left), on(o.right));
    }
    out
}

/// The lane at `top`: each note's bracket or tick and its label, an alias whose item is missing
/// dashed in the attention ink, and where no annotation lies on the channels shown, the lane saying
/// so in its first sub-lane.
pub(crate) fn draw(text: &Text, l: &Layout, top: f64, lane: &Lane, s: f64, out: &mut Vec<Item>) {
    let label = |x: f64, y: f64, t: &str, paint| {
        text.draw(Face::Text400, t);
        Item::Text {
            x: x * s,
            y: y * s,
            face: Face::Text400,
            size: LABEL_PX * s,
            paint,
            text: t.to_owned(),
            squeeze: None,
        }
    };
    for o in &lane.out {
        let n = &lane.notes[o.note];
        let y = top + 2.0 + o.lane as f64 * ROW;
        let ink = match n.look {
            Look::Missing => Paint::Role("attention-ink"),
            _ => Paint::Role("ink-2"),
        };
        let run = match o.point {
            true => {
                let x = o.x0.round() + 0.5;
                vec![(x, y + 3.0), (x, y + ROW)]
            }
            false => {
                let by = (y + ROW - 4.0).round() + 0.5;
                let a = o.x0.round() + 0.5;
                let b = (o.x1.round() - 0.5).max(a);
                vec![(a, by + 3.0), (a, by), (b, by), (b, by + 3.0)]
            }
        };
        let dash = (n.look == Look::Missing).then(|| Dash {
            pattern: DASH.iter().map(|d| d * s).collect(),
            offset: 0.0,
        });
        out.push(Item::Path {
            runs: vec![run.into_iter().map(|(x, y)| (x * s, y * s)).collect()],
            width: s,
            paint: ink,
            dash,
        });
        if let Some(t) = &o.label {
            out.push(label(o.label_x, y + ROW - 7.0, t, ink));
        }
    }
    if lane.says {
        let y = top + 2.0 + ROW - 7.0;
        out.push(label(l.left + 4.0, y, EMPTY, Paint::Role("ink-2")));
    }
}
