//! The card of a pair of edges, or of one that is in no pair: both edges with their times, how long
//! it is from one to the other, and what else happened meanwhile.

use std::ops::Range;

use egui::{FontId, Rect, Ui, pos2, vec2};
use escapement_tickwave_decode::Span;
use escapement_tickwave_present::cells;
use escapement_tickwave_present::pairs::{alone, arrow, heading};
use escapement_tickwave_view::pairs::{EdgeKind, PairEnd, PairUnit};
use escapement_tickwave_view::readouts::format_interval;
use escapement_tickwave_words::tr;

use super::cells::{Cells, Held};
use super::sheet::{APART, Parts, Sheet};
use super::{Beam, HEADING, How, View, ZOOM, note_on};
use crate::decode::about::Cell;
use crate::graph::Shown;
use crate::shelf::act::Act;
use crate::shelf::icons::{self, Mark};
use crate::shelf::pairs::{Does, One as Of, Pairs};
use crate::shelf::{Did, Scene, Writes};

/// The card of the pair or the edge `one`.
pub(in crate::shelf) struct PairOn<'s> {
    pub scene: &'s Scene<'s>,
    pub shown: &'s Shown,
    pub one: Of,
    pub ends: [PairEnd; 2],
    pub unit: PairUnit,
    /// What it is under or over, where it lasts as the reader's limit doesn't allow.
    pub past: Option<String>,
    /// Whether there is one before it and a next.
    pub steps: [bool; 2],
    pub how: How,
}

impl<'s> PairOn<'s> {
    /// Of what is selected among `pairs`.
    pub fn of(pairs: &Pairs, (scene, shown): (&'s Scene<'s>, &'s Shown), how: How) -> Option<Self> {
        let one = pairs.selected?;
        let (ends, unit) = pairs.read()?;
        let past = match &one {
            Of::Pair(pair) => pairs.past(pair, scene.timebase),
            Of::Edge { .. } => None,
        };
        Some(Self {
            scene,
            shown,
            one,
            ends,
            unit,
            past,
            steps: [false, true].map(|next| pairs.beside(next).is_some()),
            how,
        })
    }

    /// Draws it in `at`. How tall what it holds is, and what joins it to the plot.
    pub fn show(
        &self,
        ui: &mut Ui,
        at: Rect,
        view: &mut View,
        did: &mut Did,
    ) -> (f32, Option<Beam>) {
        view.of = None;
        let names = self.ends.map(|end| self.scene.named(end.channel));
        let words = |names: [&str; 2]| match self.one {
            Of::Pair(_) => heading(&self.ends, names),
            Of::Edge { end, sure, .. } => alone(names[end], self.ends[end].kind, sure),
        };
        let whole = words(names.map(|name| name.whole));
        let mut one = One {
            sheet: &Sheet::new(ui, self.scene, self.shown, (self.how, at.width())),
            of: self,
            words: &words(names.map(|name| name.shown)),
            whole: &whole,
            cells: self.cells(ui),
        };
        one.sheet.show(ui, (at, &whole), &mut one, view, did)
    }

    /// When the edge at `at` is, one of end `end`.
    fn time(&self, end: usize, at: i64) -> String {
        let step = self.scene.step(self.ends[end].channel);
        format_interval(at, self.scene.timebase, step)
    }

    /// The first edge, how long it is to the second, and that.
    fn cells(&self, ui: &Ui) -> Vec<Cell> {
        let font = &self.scene.p.figures;
        let kind = |kind: EdgeKind| match ui.fonts_mut(|f| f.has_glyphs(font, arrow(kind))) {
            true => arrow(kind).to_owned(),
            false => escapement_tickwave_words::of(kind.word()).to_owned(),
        };
        let edge = |end: usize, at: i64| {
            let PairEnd { channel, kind: of } = self.ends[end];
            let name = self.scene.named(channel);
            let says = |name: &str| format!("{name} {}", kind(of));
            Cell {
                whole: name.is_short().then(|| says(name.whole)),
                ..cell(self.time(end, at), says(name.shown), at..at)
            }
        };
        match self.one {
            Of::Edge { at, end, .. } => vec![edge(end, at)],
            Of::Pair(pair) => {
                let long = self.unit.format(pair.ticks, self.scene.timebase);
                let name = self
                    .past
                    .clone()
                    .unwrap_or_else(|| tr!("to the next").into());
                let long = Cell {
                    past: self.past.is_some(),
                    ..cell(name, long, pair.from..pair.to)
                };
                vec![edge(0, pair.from), long, edge(1, pair.to)]
            }
        }
    }
}

fn cell(name: String, says: String, at: Range<i64>) -> Cell {
    let cell = cells::Cell {
        name,
        texts: vec![says],
        span: Span { start: 0, end: 0 },
        driver: None,
        part: None,
        line: 0,
    };
    Cell {
        cell,
        whole: None,
        at,
        driver: None,
        fault: None,
        past: false,
        elements: Vec::new(),
        rest: 0,
    }
}

struct One<'s> {
    sheet: &'s Sheet<'s>,
    of: &'s PairOn<'s>,
    /// The heading as it is drawn, and with the channels' whole names.
    words: &'s str,
    whole: &'s str,
    cells: Vec<Cell>,
}

impl Parts for One<'_> {
    fn who(&mut self, ui: &mut Ui, room: Rect, did: &mut Did) {
        let (s, of) = (self.sheet, self.of);
        let (p, at) = (s.inks.p, of.one.span());
        s.row(ui, room, &mut |ui| {
            let font = FontId::new(p.figures.size * HEADING, p.labels.family.clone());
            let (r, room) = s.heading(ui, (Mark::Stopwatch, p.ink_2), &font, did);
            // It has no menu.
            _ = s.headed(ui, (&r, self.words), (room, room.width()), &font);
            icons::named(&r, self.whole);
            r.on_hover_text(self.whole);
        });
        s.row(ui, room, &mut |ui| {
            let long = match of.one {
                Of::Pair(pair) => of.unit.format(pair.ticks, of.scene.timebase),
                Of::Edge { .. } => String::new(),
            };
            let first = match of.one {
                Of::Pair(_) => 0,
                Of::Edge { end, .. } => end,
            };
            if s.when(
                ui,
                (&of.time(first, at.start), &long),
                escapement_tickwave_words::of(ZOOM),
            ) {
                did.acts.push(Act::Pairs(Does::Zoom));
            }
        });
        let called = match of.one {
            Of::Pair(_) => tr!("pair"),
            Of::Edge { .. } => tr!("edge"),
        };
        let place = s.how.listed.map(|(k, n)| (k as u64 + 1, n as u64));
        s.row(ui, room, &mut |ui| s.steps(ui, (place, of.steps, called)));
        s.row(ui, room, &mut |ui| {
            ui.horizontal(|ui| {
                if let Some(may) = of.scene.notes.may_write {
                    note_on(
                        ui,
                        may,
                        tr!("Write a note about it"),
                        Writes::AboutPair,
                        did,
                    );
                }
                s.measure(ui, &at, did);
            });
        });
    }

    fn what(
        &mut self,
        ui: &mut Ui,
        (room, foot): (Rect, f32),
        view: &mut View,
        did: &mut Did,
    ) -> (f32, Option<Beam>) {
        let (s, span) = (self.sheet, self.of.one.span());
        let (from, wide) = (room.top(), room.width());
        let at = pos2(room.left(), ui.cursor().top());
        let cells = Cells {
            inks: &s.inks,
            of: self.of.one.key(),
            held: Held {
                at: span.clone(),
                cells: &self.cells,
                more: 0,
                after: None,
                stamp: None,
            },
        };
        let drawn = cells.show(ui, (at, wide), &mut view.cells, did);
        let rect = Rect::from_min_size(at, vec2(wide, drawn.tall));
        ui.advance_cursor_after_rect(rect);
        ui.add_space(APART);
        let lit = (drawn.lit).and_then(|k| drawn.edges.into_iter().find(|e| e.cell == k));
        let needs = ui.cursor().top() - from;
        let zoom = || Act::Pairs(Does::Zoom);
        let of = (s.scene.chosen.meanwhile(), &zoom as &dyn Fn() -> Act);
        let needs = needs + s.moment(ui, (room, foot), of, view, did);
        let beam = Beam {
            read: span.clone(),
            item: span,
            cells: Some(rect),
            lit,
        };
        (needs, Some(beam))
    }
}
