//! The lanes of notes over the rows: each annotation as a bracket over its span or a tick at its
//! point, with its label where `notes::layout` finds it room, drawn as the web view draws it
//! (plot.ts's `#drawLane`). A view keeps three sub-lanes over all its rows, so that nothing moves
//! under a reader who pans; a figure is still, so its notes lie over the first row they are about,
//! in as few sub-lanes as they need. The view crate lays the window's page out as a view asks for
//! it (`MarkerQuery::notes`); a decode's aliases of decoded items join it at their anchors, dashed
//! in the attention ink where the item is missing.

use std::collections::HashSet;
use std::ops::Range;

use escapement_tickwave_present::decoding::cite::{Aliased, Look};
use escapement_tickwave_view::format::annotations::Annotation;
use escapement_tickwave_view::notes::{self, NoteIn, NoteOut};
use escapement_tickwave_view::{Marker, NoteLane, Recording};

use crate::Error;
use crate::plot::{LABEL_PX, Layout};
use crate::scene::{Dash, Item, Paint};
use crate::text::{Face, Text};

/// A sub-lane's height, and the most a lane has: a view's (plot.ts's `LANE_ROW`, the element's
/// `lanes`).
const ROW: f64 = 18.0;
const SUB_LANES: usize = 3;
/// Room kept between two labels in a sub-lane.
const GAP: f64 = 8.0;
/// A missing alias's dash and gap, in CSS px. A pending alias draws as a current one: none is left
/// pending once the decode has run to the recording's end.
const DASH: [f64; 2] = [3.0, 2.0];

/// The annotation a figure is drawn over (`Ask::annotation`).
#[derive(Clone, Debug)]
pub(crate) struct Of {
    pub id: String,
    pub start: i64,
    pub end: Option<i64>,
}

/// An annotation a lane takes: its place among those that tie with it in time, the anchor of an
/// alias of a decoded item, and how it draws.
struct Taken {
    annotation: Annotation,
    arrival: u64,
    anchor: Option<i64>,
    look: Look,
}

/// The lane of the notes about row `row`, laid out over the plot: how each draws, and where it
/// lies in CSS px.
pub(crate) struct Lane {
    pub row: usize,
    sub_lanes: usize,
    looks: Vec<Look>,
    out: Vec<NoteOut>,
}

impl Lane {
    /// Its sub-lanes, and two px over and under them.
    pub fn height(&self) -> f64 {
        self.sub_lanes as f64 * ROW + 4.0
    }
}

/// The lanes over `rows`, each the names of its channels: of the annotation `of` and those inside
/// it where a figure is one's, else of those a view takes over `window`. A note lies over the first
/// row that holds a channel of its, one on every channel over them all; a row no note is about has
/// no lane.
pub(crate) fn lay_out(
    rec: &Recording,
    of: Option<&Of>,
    rows: &[Vec<&str>],
    window: &Range<i64>,
    l: &Layout,
    aliases: &[Aliased],
    text: &Text,
) -> Result<Vec<Lane>, Error> {
    // A bundle that doesn't read places no note, as a view's lane places none.
    if rec.load_markers().is_err() {
        return Ok(vec![]);
    }
    let channels: Vec<String> = (rows.iter().flatten()).map(|c| (*c).to_owned()).collect();
    let mut taken = match of {
        Some(of) => inside(rec, &channels, of),
        None => {
            let sub_lanes = SUB_LANES * rows.len().max(1);
            let width = across(l);
            let lane = NoteLane::new(channels.clone(), width, sub_lanes);
            let page = rec.try_notes(window.clone(), &lane, sub_lanes * (width as usize + 3))?;
            page.entries
        }
    }
    .into_iter()
    .map(|m| Taken {
        annotation: m.annotation,
        arrival: m.cursor.arrival,
        anchor: None,
        look: Look::Current,
    })
    .collect::<Vec<_>>();
    let none = HashSet::new();
    let cited = aliases.iter().filter(|a| match of {
        Some(of) => a.annotation.id == of.id,
        None => window.contains(&a.anchor) && notes::takes(&a.annotation, &channels, &none),
    });
    taken.extend(cited.map(|a| Taken {
        annotation: a.annotation.clone(),
        arrival: a.place as u64,
        anchor: Some(a.anchor),
        look: a.look,
    }));
    taken.sort_by(|a, b| {
        notes::by_time(&a.annotation, &b.annotation).then(a.arrival.cmp(&b.arrival))
    });
    let mut by_row: Vec<Vec<Taken>> = Vec::new();
    by_row.resize_with(rows.len().max(1), Vec::new);
    for t in taken {
        let about = |r: &Vec<&str>| (t.annotation.channels.iter()).any(|c| r.contains(&c.as_str()));
        by_row[rows.iter().position(about).unwrap_or(0)].push(t);
    }
    Ok((by_row.iter().enumerate())
        .map(|(row, taken)| place(row, taken, window, l, text))
        .filter(|lane| !lane.out.is_empty())
        .collect())
}

/// The annotation `of`, and where it has a span the ones wholly inside it that a lane over
/// `channels` takes (`notes::takes`).
fn inside(rec: &Recording, channels: &[String], of: &Of) -> Vec<Marker> {
    let mut list = vec![];
    let mut after = None;
    let last = of.end.unwrap_or(of.start);
    loop {
        let page = rec.markers(of.start..last.saturating_add(1), after, 4096);
        list.extend(page.entries);
        match page.next {
            Some(next) => after = Some(next),
            None => break,
        }
    }
    // The generated annotations a hand-written one refers to, which it stands for.
    let named: HashSet<String> = (list.iter())
        .filter_map(|m| m.annotation.target.clone())
        .collect();
    let named: HashSet<&str> = named.iter().map(String::as_str).collect();
    list.retain(|m| {
        let a = &m.annotation;
        let within = of.end.is_some() && a.end.is_some_and(|e| e <= last);
        a.id == of.id || (within && notes::takes(a, channels, &named))
    });
    list
}

/// The plot's width in whole px, which notes are laid out over.
fn across(l: &Layout) -> u32 {
    (l.right - l.left).round().max(1.0) as u32
}

/// `taken`, in the lane's order, laid out over `l`'s plot for row `row`: in the fewest sub-lanes
/// that give each note the place and the label it has in `SUB_LANES`.
fn place(row: usize, taken: &[Taken], window: &Range<i64>, l: &Layout, text: &Text) -> Lane {
    let width = across(l);
    let texts: Vec<String> = taken.iter().map(|t| notes::text(&t.annotation)).collect();
    let ins: Vec<NoteIn<'_>> = (taken.iter().zip(&texts))
        .map(|(t, text)| NoteIn {
            start: t.annotation.start,
            end: t.annotation.end,
            text,
            at: t.anchor,
        })
        .collect();
    let laid = |sub_lanes: usize| {
        let measure = |s: &str| f64::from(text.width(Face::Text400, LABEL_PX as f32, s));
        let x_at = notes::lane_x(window, width);
        let mut out = notes::layout(&ins, x_at, 0.0..f64::from(width), sub_lanes, measure, GAP);
        out.sort_by_key(|o| o.note);
        out
    };
    let most = laid(SUB_LANES);
    let alike = |out: &[NoteOut]| {
        let at = |o: &NoteOut| (o.note, o.label_x);
        out.len() == most.len()
            && (out.iter().zip(&most)).all(|(a, b)| at(a) == at(b) && a.label == b.label)
    };
    let fewer = (1..SUB_LANES)
        .map(|n| (n, laid(n)))
        .find(|(_, out)| alike(out));
    let (sub_lanes, mut out) = fewer.unwrap_or((SUB_LANES, most));
    // Onto the plot, by its scale: the ticks then lie on the traces' x.
    let per = (l.right - l.left) / f64::from(width);
    for o in &mut out {
        let on = |x: f64| l.left + x * per;
        (o.x0, o.x1, o.label_x) = (on(o.x0), on(o.x1), on(o.label_x));
        (o.left, o.right) = (on(o.left), on(o.right));
    }
    Lane {
        row,
        sub_lanes,
        looks: taken.iter().map(|t| t.look).collect(),
        out,
    }
}

/// The lane at `top`: each note's bracket or tick and its label, an alias whose item is missing
/// dashed in the attention ink.
pub(crate) fn draw(text: &Text, top: f64, lane: &Lane, s: f64, out: &mut Vec<Item>) {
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
        let look = lane.looks[o.note];
        let y = top + 2.0 + o.lane as f64 * ROW;
        let ink = match look {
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
        let dash = (look == Look::Missing).then(|| Dash {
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
}
