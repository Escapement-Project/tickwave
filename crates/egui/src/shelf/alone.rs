//! The card of an item or of a note on its own, as an article has it under its rows
//! (`article::Article`): a shelf's card, joined to the plot over it, with no list beside it, no foot
//! under it, and only what is read of it.

use std::ops::Range;

use egui::{Label, Pos2, Rect, RichText, Shape, Ui, vec2};
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_present::decoding::{Running, bring};
use escapement_tickwave_words::tr;

use super::act::{Act, go};
use super::card::{self, Beam, Card, How, NoteOn};
use super::rows::Key;
use super::{Did, EDGE, Note, NoteCard, Notes, Scene, analyses, ends, join, roles};
use crate::decode::about::Of;
use crate::decode::{Chosen, Decode, DecodeState, rebound_since};
use crate::graph::Shown;
use crate::icons::Mark;
use crate::palette::Palette;
use crate::viewer::Viewer;

/// How far what it says of nothing is from its left and its top, and the least it is tall.
const LEFT: f32 = 14.0;
const LEAST: f32 = 60.0;

/// What a card alone keeps between frames.
#[derive(Default)]
pub(crate) struct Alone {
    view: card::View,
    /// How tall what it held last was.
    tall: f32,
}

/// What it is of: the item that the decode's state has selected, or this note.
pub(crate) enum Stands<'a> {
    Item,
    Note(&'a Note, &'a NoteCard),
    /// Nothing, of a citation that names nothing, and why.
    Nowhere(&'a str),
}

/// What it is drawn from.
pub(crate) struct Drawn<'a> {
    pub palette: &'a Palette,
    pub viewer: &'a Viewer,
    pub shown: &'a Shown,
    /// The recording's, of which an item's card has those that lie in it, and what those measure, by
    /// their places (`Asked::reads`).
    pub notes: &'a [Note],
    pub figures: &'a [(usize, String)],
    /// The rows over it, which it is joined to.
    pub over: Rect,
    /// The most it is tall, and scrolls in.
    pub most: f32,
}

/// What was asked on it that its host does.
#[derive(Default)]
pub(crate) struct Asked {
    pub shut: bool,
    /// Has this stretch framed.
    pub frame: Option<Range<i64>>,
    /// Has this window shown.
    pub window: Option<Range<i64>>,
    /// Has the card of this one of the notes in place of the item's.
    pub note: Option<usize>,
    /// The menu of the note.
    pub menu: Option<Pos2>,
    /// The notes that an item's card has, by their places, whose measures it is to have next.
    pub reads: Vec<usize>,
}

impl Alone {
    /// How tall it last was, with what joins it to the rows.
    pub fn tall(&self) -> f32 {
        EDGE + self.tall.ceil()
    }

    /// Draws it from the cursor of `ui` down, as wide as that has room, and does what is asked on it.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        of: &Drawn<'_>,
        decoded: Option<(&Decode, &mut DecodeState)>,
        stands: &Stands<'_>,
    ) -> Asked {
        let top = ui.cursor().top();
        let size = vec2(ui.available_width(), self.tall().min(of.most));
        let (at, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let mut asked = Asked::default();
        let mut did = Did::default();
        let reads = decoded.as_ref().is_some_and(|(decode, _)| decode.busy());
        let (mut state, mut held) = match decoded {
            Some((decode, state)) => {
                let g = decode.lock();
                rebound_since(ui.ctx(), &g, state);
                (Some(state), Some(g))
            }
            None => (None, None),
        };
        let mut bound = held.as_mut().and_then(|g| g.bound());
        let r = bound.as_ref().map(|(r, recipe)| (&**r, *recipe));
        let under = ui.painter().add(Shape::Noop);
        let chosen = state.as_deref_mut().map(|state| &mut state.chosen);
        let (needs, beam) = self.card(ui, (of, at), (r, chosen, reads), stands, &mut did);
        if let Some(beam) = &beam {
            let above = (of.over, top);
            join(ui, of.palette, (of.shown, above), (under, beam));
        }
        if needs != self.tall {
            self.tall = needs;
            ui.ctx()
                .request_discard("the card is as tall as what it holds");
        }
        if let Some(state) = &mut state {
            state.chosen.lit = did.lit;
        }
        asked.reads = std::mem::take(&mut did.reads);
        if !did.acts.is_empty() {
            let r = bound.as_mut().map(|(r, _)| &mut **r);
            let notes = matches!(stands, Stands::Note(..));
            act(
                did.acts,
                (of.shown, notes),
                (r.as_deref(), state),
                &mut asked,
            );
            // Drawn again, for what this frame drew is what was there before.
            ui.ctx().request_discard("the card was pressed");
            ui.ctx().request_repaint();
        }
        asked
    }

    /// Draws it in `at`. How tall what it holds is, and what joins it to the plot. The decode may have
    /// more to read (`reads`) before it has the item.
    fn card(
        &mut self,
        ui: &mut Ui,
        (of, at): (&Drawn<'_>, Rect),
        (held, chosen, reads): (Option<(&Running, &Recipe)>, Option<&mut Chosen>, bool),
        stands: &Stands<'_>,
        did: &mut Did,
    ) -> (f32, Option<Beam>) {
        let at_top = at.with_min_y(at.top() + EDGE);
        if let Stands::Nowhere(why) = stands {
            ends(ui, of.palette, at_top, false, did);
            return (nowhere(ui, of.palette, at_top, why), None);
        }
        let r = held.map(|(r, _)| r);
        let window = &of.shown.window;
        let analyses = r.map_or_else(Vec::new, |r| analyses(r, window));
        let none = Chosen::default();
        let chosen = match chosen {
            Some(chosen) => {
                if let Some((r, recipe)) = held {
                    keep(ui.ctx(), chosen, &analyses, (r, recipe, window));
                }
                &*chosen
            }
            None => &none,
        };
        let facts = &of.viewer.facts();
        let width = of.shown.plot.end - of.shown.plot.start;
        let counted = |k| r.is_some_and(|r| r.source(k, window).counted(window, width));
        let (rows, card) = match stands {
            Stands::Note(note, card) => (std::slice::from_ref(*note), Some(*card)),
            Stands::Item | Stands::Nowhere(_) => (of.notes, None),
        };
        let scene = Scene {
            p: of.palette,
            counted: (0..analyses.len()).map(counted).collect(),
            marks: vec![Mark::Decoder; analyses.len()],
            analyses,
            chosen,
            r,
            recipe: held.map(|(_, recipe)| recipe),
            facts,
            names: &[],
            timebase: facts.timebase,
            length: r.map_or(facts.length, |r| r.recording.length()),
            window: window.clone(),
            notes: Notes {
                rows,
                chosen: card.map(|_| 0),
                card,
                figures: of.figures,
                ..Notes::default()
            },
            cursors: None,
            session: None,
            steps: [false; 2],
            called: String::new(),
            exports: false,
            roles: roles(facts, r),
        };
        let drawn = self.draw(ui, (at_top, of.shown), &scene, reads, did);
        ends(ui, of.palette, at_top, false, did);
        drawn
    }

    fn draw(
        &mut self,
        ui: &mut Ui,
        (at, shown): (Rect, &Shown),
        scene: &Scene<'_>,
        reads: bool,
        did: &mut Did,
    ) -> (f32, Option<Beam>) {
        let how = How {
            kept: false,
            alone: true,
            shuts: true,
            back: false,
            pinned: false,
            pins: false,
            measures: false,
            listed: None,
            counted: false,
            left: false,
            steps: ["before", "next"].map(|to| ui.unique_id().with(to)),
            focus: None,
        };
        if let Some(note) = scene.notes.card {
            let card = NoteOn {
                scene,
                shown,
                note,
                n: 0,
                nth: None,
                steps: [false; 2],
                how,
            };
            return (card.show(ui, at, &mut self.view, did), None);
        }
        let here = scene.chosen.shown();
        match here.filter(|kept| kept.at.0 < scene.analyses.len()) {
            Some(kept) => {
                let card = Card {
                    scene,
                    shown,
                    kept,
                    how,
                };
                card.show(ui, at, &mut self.view, did)
            }
            // It keeps its height until what it was read for has come.
            None if reads && !scene.chosen.gone => (self.tall.max(LEAST), None),
            None => (card::empty(ui, at, scene, true), None),
        }
    }
}

/// The card of a citation that names nothing, which says `why`. How tall it is.
fn nowhere(ui: &mut Ui, p: &Palette, at: Rect, why: &str) -> f32 {
    let ui = &mut super::within(ui, at.shrink2(vec2(LEFT, 0.0)), "nowhere");
    ui.add_space(LEFT);
    ui.label(RichText::new(tr!("Not here")).strong().color(p.ink));
    ui.add_space(4.0);
    ui.add(Label::new(RichText::new(why).color(p.ink_2)).wrap());
    (ui.min_rect().bottom() - at.top() + LEFT).max(LEAST)
}

/// Reads on in what the window holds, and keeps the item that `chosen` has selected.
fn keep(
    ctx: &egui::Context,
    chosen: &mut Chosen,
    analyses: &[super::Analysis<'_>],
    (r, recipe, window): (&Running, &Recipe, &Range<i64>),
) {
    let (_, behind) = chosen.read(ctx.cumulative_frame_nr(), analyses);
    if behind {
        ctx.request_repaint();
    }
    let at = chosen.selected.filter(|(k, _)| *k < analyses.len());
    let held = at.and_then(|(k, id)| r.item_in(k, window, &id));
    let of = Of {
        r,
        recipe,
        window,
        moment: false,
    };
    chosen.keep(analyses, held, &of);
}

/// Does what was asked on the card, a note's or an item's, or tells its host.
fn act(
    acts: Vec<Act>,
    (shown, notes): (&Shown, bool),
    (r, mut state): (Option<&Running>, Option<&mut DecodeState>),
    asked: &mut Asked,
) {
    for act in acts {
        match act {
            Act::Unselect => asked.shut = true,
            Act::Link(k, id) | Act::Rest(k, Some(id)) => {
                if let Some(state) = &mut state {
                    go(state, shown, r, ((k, id), None));
                }
            }
            Act::Go(Key::Item(k, id), at) => {
                if let Some(state) = &mut state {
                    go(state, shown, r, ((k, id), Some(at)));
                }
            }
            Act::Go(Key::Note(_), at) if notes => asked.frame = Some(at),
            Act::Go(Key::Note(n), _) => asked.note = Some(n),
            Act::Frame => {
                if let Some((state, r)) = state.as_deref_mut().zip(r) {
                    state.frame_selected(r, &shown.window);
                }
            }
            Act::Bring(at) => asked.window = bring(&shown.target, at).or(asked.window.take()),
            Act::Menu(at, Key::Item(k, id), Some(told)) => {
                if let Some((state, r)) = state.as_deref_mut().zip(r) {
                    state.ask_menu(r, at, (k, id), told);
                }
            }
            Act::Menu(at, ..) => asked.menu = Some(at),
            // Of what a card alone has nothing to press for.
            _ => {}
        }
    }
}
