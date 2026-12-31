//! The decoders' sheet over a decode (`crate::decoders`): what it shows of the decode, and the changes
//! that it and its host ask for made. A setting changed decodes the analysis's chain again, a decoder
//! added joins the host, and one taken off binds the recipe again without it.

use egui::{Context, Response};
use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_present::decoding::{Change, Lane};
use escapement_tickwave_words::tr;

use super::{
    Decode, DecodeState, Inner, Phase, Reselect, Running, carry, tab_added, why_none_shown,
};
use crate::decoders::{Configured, Decoders, OtherRows, RowAsk, ShownNames, Stack};
use crate::palette::Palette;
use crate::viewer::Viewer;

impl DecodeState {
    /// Opens the sheet for a new row by `by`, a host's `+ Row`, or shuts it where `by` has it open: a
    /// list of the decoders that can be added, and of what `Decode::sheet` is given besides. The host
    /// may start a decode with no analyses in the same press: the list has them once it is bound.
    pub fn add_row(&mut self, by: &Response) {
        self.decoders.add(by);
        by.ctx.request_repaint();
    }

    /// Opens the sheet on the settings of the analysis of this `id` by `by`, or shuts it where it is
    /// open on them, as a press on its track's name does: for a control of the host's own.
    pub fn edit_decoder(&mut self, id: &str, by: &Response) {
        self.decoders.edit(id, by);
        by.ctx.request_repaint();
    }

    /// Whether the decoders' sheet is open, or has a change of the reader's still to make.
    pub fn has_sheet(&self) -> bool {
        self.decoders.shows()
    }

    /// Has the sheet that `was` has open over the decode `of`, with what is typed in it, and whatever
    /// else the reader asked for there: for a host that puts another decode in that one's place, one
    /// started with its `Decode::recipe`, as for a capture converted again. The sheet goes on with what
    /// `of` has until the new decode is bound, so that nothing in it moves or loses the focus. What the
    /// reader asks for meanwhile is made then.
    pub fn carry_sheet(&mut self, of: Decode, was: Self) {
        self.decoders = was.decoders;
        // Of two in a row, the first alone may have been bound.
        self.before = Some(was.before.unwrap_or(of));
    }

    /// With `on`, the list of what can have a row offers a decoder from a module, for a host that loads
    /// them: it reads `take_module_asked`.
    pub fn enable_modules(&mut self, on: bool) {
        self.decoders.list.modules = on;
    }

    /// Whether the reader asked for a decoder from a module since the last call. The host asks for the
    /// file, gives its decoders to `Decode::set_registry`, and says what came of it with
    /// `module_loaded`.
    pub fn take_module_asked(&mut self) -> bool {
        std::mem::take(&mut self.decoders.list.module_asked)
    }

    /// Takes in what came of the module named `file`: its decoders' names, whose forms then say where
    /// they are from, or why it gives none. The list says it where it is open, and leads with them.
    pub fn module_loaded(&mut self, file: &str, gave: Result<Vec<String>, String>) {
        self.decoders.module_loaded(file, gave);
    }
}

impl Decode {
    /// Shows the sheet for a decoder's settings or a new row, where `state` has it open, and has the
    /// decode make what the reader changes in it; `others` can have a row, too. The row the reader
    /// asked for that is the host's to make. A host that has `others` calls it in every frame, before
    /// the graph is drawn, which would take its Escape; else the decoded graph shows it.
    pub fn sheet(
        &self,
        ctx: &Context,
        palette: &Palette,
        viewer: &Viewer,
        state: &mut DecodeState,
        others: &OtherRows<'_>,
    ) -> Option<RowAsk> {
        state.decoders.pass = ctx.cumulative_pass_nr();
        state.decoders.back.give(ctx);
        let made = self.make_asked(state);
        if !state.decoders.shows() {
            state.before = None;
            return None;
        }
        let window = state.shown.as_ref().map(|shown| shown.window.clone());
        let window = window.unwrap_or_else(|| 0..viewer.recording(|r| r.length()));
        let before = state.before.take();
        let mut g = self.lock();
        let binding = matches!(g.phase, Phase::Binding);
        let mut was = before.as_ref().filter(|_| binding).map(Self::lock);
        let stands_in = was.is_some();
        let settled = !stands_in && !g.rebinding && !made;
        let registry = self.registry();
        let graph = state.shown.as_ref().filter(|_| others.places);
        let decoders = &mut state.decoders;
        let mut show =
            |of: &Decoders<'_>| decoders.show(ctx, palette, of, (viewer, window.clone()), others);
        let asks = match &mut **was.as_mut().unwrap_or(&mut g) {
            Inner {
                phase: Phase::Running(r),
                recipe,
                recorded,
                refused,
                ..
            } => {
                let facts = viewer.facts();
                let names = ShownNames::new(others.names, &facts);
                let stack = Stack {
                    analyses: configured(r, recipe, recorded, &names),
                    registry: &registry,
                    channels: &r.channels,
                    names: &names,
                    settled,
                    refused: refused.as_deref(),
                    cited: r.cited_lines(),
                    running: r,
                    recipe,
                    graph: graph.map(|shown| (shown, &facts.channels[..])),
                    hidden: &state.hidden,
                };
                show(&Decoders::Some(&stack))
            }
            Inner {
                phase: Phase::Refused(why),
                ..
            } => show(&Decoders::None(why)),
            _ => show(&Decoders::Waits),
        };
        drop((was, g));
        state.before = before.filter(|_| stands_in);
        match asks.change {
            Some(change) if stands_in => state.decoders.change = Some(change),
            Some(change) => self.make(state, change),
            None => {}
        }
        if let Some((id, hides)) = asks.hides {
            state.hide_rows(&id, hides);
        }
        asks.row
    }

    /// Makes what a host asked for outside the sheet, once the change before is bound and a form has
    /// read what came of its own. Whether it did.
    fn make_asked(&self, state: &mut DecodeState) -> bool {
        let decoders = &mut state.decoders;
        if (decoders.switch.is_none() && decoders.change.is_none()) || decoders.awaits() {
            return false;
        }
        if self.lock().settled().is_none() {
            return false;
        }
        if let Some(on) = decoders.switch.take() {
            self.switch(state, on);
        } else if let Some(change) = decoders.change.take() {
            self.make(state, change);
        }
        true
    }

    /// The recording's tables in place of the reader's analyses, or with `on` false the reader's back.
    fn switch(&self, state: &mut DecodeState, on: bool) {
        let mut g = self.lock();
        let Inner {
            phase: Phase::Running(r),
            recipe,
            recorded,
            mine,
            refused,
            ..
        } = &mut *g
        else {
            return;
        };
        let carried = carry(r, &state.chosen);
        let recorded = on.then_some(&*recorded);
        let registry = self.registry();
        if let Some((afresh, made)) = switched(r, (recipe, mine), recorded, refused, &registry) {
            drop(g);
            self.changed(state, afresh, carried, made);
        }
    }

    /// Has the decode have the analyses of `to` in place of its own, for a host that takes a change of
    /// the reader's back. One that is alike in both goes on as it is; one that can't be bound leaves them
    /// all as they are, and the sheet says why.
    pub fn take_recipe(&self, state: &mut DecodeState, to: &Recipe) {
        let mut g = self.lock();
        if !matches!(g.phase, Phase::Running(_)) {
            drop(g);
            return self.rebuild(to.clone(), false);
        }
        let Inner {
            phase: Phase::Running(r),
            rebinding,
            recipe,
            refused,
            ..
        } = &mut *g
        else {
            return;
        };
        let carried = carry(r, &state.chosen);
        let had = recipe.clone();
        // While a change binds, `r` is the decode before it, which nothing can be changed in.
        let afresh = match *rebinding {
            true => Some(to.clone()),
            false => r.take_recipe(recipe, to, refused, &self.registry()),
        };
        let made = refused.is_none() && afresh.is_none() && *recipe != had;
        if made {
            g.mine = None;
            g.shown = None;
        }
        drop(g);
        self.changed(state, afresh, carried, made);
    }

    /// Has the decode make `change`; why it was refused is in `Inner::refused`.
    pub(super) fn make(&self, state: &mut DecodeState, change: Change) {
        let mut g = self.lock();
        let Inner {
            phase: Phase::Running(r),
            recipe,
            refused,
            ..
        } = &mut *g
        else {
            return;
        };
        let registry = self.registry();
        let change = match change {
            Change::Add(added) => match tab_added(recipe, r.generators(), &added, &registry) {
                Ok(rest) => Change::Add(rest),
                Err(why) => {
                    *refused = Some(why);
                    self.ctx.request_repaint();
                    return;
                }
            },
            other => other,
        };
        let carried = carry(r, &state.chosen);
        let unchanged = r.unchanged(&change);
        let had = |recipe: &Recipe, id: &String| recipe.analyses.iter().any(|a| a.id == *id);
        let was: Vec<bool> = state.hidden.iter().map(|id| had(recipe, id)).collect();
        let rebound = r.apply(change, recipe, refused, &registry);
        // One put on has its rows, and one taken off leaves nothing hidden for the next of its id.
        let mut was = was.into_iter();
        let now = rebound.as_ref().unwrap_or(recipe);
        (state.hidden).retain(|id| was.next() == Some(had(now, id)));
        let made = refused.is_none() && !unchanged;
        // A change of the reader's own lets go of what "Use the recording's settings" kept.
        if made {
            g.mine = None;
            // Until the worker takes the window again, the pass alone says how far a lane has decoded,
            // and holds none of its items.
            g.shown = None;
        }
        drop(g);
        self.changed(state, rebound, carried, made);
    }

    /// After a change of the analyses: they are bound `afresh`, the selection `carried` over by its
    /// analysis's id, or stay bound, the selection held where the change was `made`.
    fn changed(
        &self,
        state: &mut DecodeState,
        afresh: Option<Recipe>,
        carried: Option<Reselect>,
        made: bool,
    ) {
        (state.errors).change(self.options.keeps_drawn.unwrap_or_default());
        if let Some(recipe) = afresh {
            state.rebound = Some(carried);
            self.rebuild(recipe, true);
        } else {
            if made {
                state.hold_selection();
            }
            self.wake();
        }
        self.ctx.request_repaint();
    }

    /// Whose settings the decoders have, for a control of the host's own that switches between them.
    /// None while nothing is bound.
    pub fn settings(&self) -> Option<Settings> {
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return None;
        };
        let theirs = || !g.recorded.analyses.is_empty() && r.recipe_differs(&g.recorded, &g.recipe);
        Some(match g.mine.is_some() {
            true => Settings {
                switch: tr!("Use my settings"),
                can_switch: true,
            },
            false => Settings {
                switch: tr!("Use the recording's settings"),
                can_switch: theirs(),
            },
        })
    }

    /// Puts the recording's settings in place of the reader's, or the reader's back, as the decode view
    /// next draws.
    pub fn switch_settings(&self, state: &mut DecodeState) {
        let mine = self.lock().mine.is_some();
        state.decoders.switch = Some(!mine);
        self.ctx.request_repaint();
    }
}

/// Whose settings the decoders have (`Decode::settings`): what a control that switches them says, and
/// whether there are others to switch to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Settings {
    pub switch: &'static str,
    /// The reader's analyses differ from the recording's tables, their order included: a recording
    /// without tables has none to go back to.
    pub can_switch: bool,
}

/// The analyses of `r`, bound from `recipe`, as a form shows them, their channels under `names`.
fn configured<'a>(
    r: &'a Running,
    recipe: &'a Recipe,
    recorded: &Recipe,
    names: &ShownNames<'_>,
) -> Vec<Configured<'a>> {
    let one = |(k, lane): (usize, &'a Lane)| {
        let id = r.host.name(lane.id);
        let table = recipe.analyses.iter().find(|a| a.id == id);
        let inputs = table.map_or(&[][..], |a| &a.inputs);
        Configured {
            id,
            inputs,
            label: &lane.name,
            named: table.and_then(|a| a.label.as_deref()),
            definition: r.host.definition(lane.id),
            bound: r.host.settings(lane.id),
            reads: lane.reads,
            pass: r.pass_says(k),
            stopped: r.host.stopped(lane.id).is_some(),
            items: r.items(k),
            record: r.recorded(k),
            record_said: r.recorded_plainly(k),
            why_none: why_none_shown(
                inputs,
                &r.channels,
                |c| names.of(c).shown,
                |c| r.edges_of(c),
            ),
            recorded: r.settings_in_bound(k, recorded),
        }
    };
    r.lanes.iter().enumerate().map(one).collect()
}

/// Takes the tables `recorded` in place of the reader's analyses in `recipe`, which `mine` keeps,
/// or without them the reader's back: what to bind afresh, and whether anything changed. None where
/// there is nothing to go back to.
fn switched(
    r: &mut Running,
    (recipe, mine): (&mut Recipe, &mut Option<Recipe>),
    recorded: Option<&Recipe>,
    refused: &mut Option<String>,
    registry: &Registry,
) -> Option<(Option<Recipe>, bool)> {
    let to = recorded.or(mine.as_ref())?.clone();
    let theirs = recipe.clone();
    let afresh = r.take_recipe(recipe, &to, refused, registry);
    let made = refused.is_none() && afresh.is_none() && *recipe != theirs;
    if refused.is_none() {
        *mine = recorded.map(|_| mine.take().unwrap_or(theirs));
    }
    Some((afresh, made))
}
