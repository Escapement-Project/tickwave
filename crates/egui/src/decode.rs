//! A decode view's analyses on a worker thread, and the widget that draws them. `Decode` binds a
//! recipe over a recording, as `present`'s `decoding::Running` holds it, and runs its host on a
//! thread of its own, which makes every read with nothing locked, so a frame waits for none of
//! them. `Graph::decoded` draws the analyses in rows among a graph's own, and the decoder dialog
//! changes them, opened from a decoder's name or the host's menu (`Decode::menu`): a setting changed
//! decodes the analysis's chain again, a decoder added joins the host, and one removed binds the
//! recipe again without it. A span the shelf's list asks for is decoded on the same worker, in a
//! chain of its own (`Running::list_span`).

pub(crate) mod about;
mod chosen;
mod errors;
mod expected;
mod lays;
mod rows;
mod seek;

use crate::column::Moment;
use crate::controls::menu_item;
use crate::dialog::{Configured, Dialog, DialogState, Stack};
use crate::draw::DecodedPaint;
use crate::graph::{self as graphs, Graph, Shown};
use crate::notes::{CitedLook, CitedMarker};
use crate::palette::Palette;
use crate::shelf::{Export, Shelf, ShelfState, Told};
use crate::state::{Step, Window};
use crate::sync::unpoisoned;
use crate::track::{Track, Under, decoder_roles, driver_paints};
use crate::viewer::{Facts, Fed, FoldPost, REPLACED, RETRY, Viewer, replaced_under};
use egui::{Button, CursorIcon, Id, Pos2, Rect, Response, Shape, Ui, UiBuilder, Widget};
use escapement_tickwave_decode::recipe::{Input, Recipe, Registry};
use escapement_tickwave_decode::{
    AnalysisId, Id as ItemId, Item, KindDecl, Notation, Schema, Tick, citation,
};
pub use escapement_tickwave_present::decoding::Keeps;
use escapement_tickwave_present::decoding::cite::Marker;
use escapement_tickwave_present::decoding::persist::Feed;
use escapement_tickwave_present::decoding::{Open, Read, ReadOf, Wrongs};
use escapement_tickwave_present::{self as present, Kept};
use escapement_tickwave_view::format::annotations;
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::roles::Driven;
use escapement_tickwave_view::{self as view, Recording};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use errors::Errors;
use rows::{Laid, Listed, Naming, Of, Shows};
use seek::{Ask, Counted, Planner};

pub use chosen::Chosen;
pub(crate) use chosen::{Analysis, KeptItem};
pub use escapement_tickwave_present::decoding::cite::{Aliased, Look};
pub use escapement_tickwave_present::decoding::{
    AHEAD_AT_MOST, BindFailure, DecodeOptions, Reached, WINDOW_ITEMS_AT_MOST,
};
pub(crate) use escapement_tickwave_present::decoding::{
    Asked, Change, Common, Running, SearchFor, bring, tab_added, why_none_shown,
};
#[cfg(test)]
pub(crate) use escapement_tickwave_present::decoding::{Chain, Lane, Listing, Record, cite};
pub use expected::Expected;
pub(crate) use expected::Fault;
pub(crate) use rows::lead_in;

/// Where decoding stands.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Progress {
    /// The worker is binding.
    Binding,
    /// Each analysis's, in the order of their tracks.
    Running(Vec<Reached>),
    /// Why binding was refused, or why the last read failed: until the worker has made it again.
    Refused(String),
    /// Released, until `reopen`.
    Released,
}

/// The line on the decode record, where it doesn't give every analysis whole: `said` in plain
/// words, which analysis the pass decodes, how far it has come and why the record doesn't give it,
/// for the reader; `worker` the same in the worker's own words, for a hover.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RecordLine {
    pub said: String,
    pub worker: String,
}

/// A recording's analyses, as a recipe names them, decoded on a worker thread. Send and Sync: a
/// host keeps it beside its `Viewer`, and may call `release` and `reopen` from another thread.
/// Dropping it waits for nothing: the file closes once a read under way returns. `release` waits.
pub struct Decode {
    shared: Arc<Shared>,
    open: Arc<Open>,
    registry: Mutex<Arc<Registry>>,
    ctx: egui::Context,
    options: DecodeOptions,
    /// The worker whose turn it is, last, and those before it that may not have ended.
    workers: Mutex<Vec<JoinHandle<()>>>,
}

struct Shared {
    inner: Mutex<Inner>,
    /// The UI waits for `inner`: the worker leaves it be between steps.
    wants: AtomicBool,
    /// The worker whose turn it is, by number. One whose turn has passed ends after its step or the
    /// read it makes, which it drops, and writes nothing more to `inner`. It passes under `inner`'s
    /// lock, except at a drop, which doesn't wait for the lock.
    turn: AtomicU64,
    /// The window the view shows, each frame.
    asked: Mutex<Option<Asked>>,
    /// More than that window, to decode once that is: what lies around an item that a card shows.
    around: Mutex<Option<Asked>>,
    /// The persistence view's fold the worker feeds, where the decoded graph shows one that needs
    /// the decode.
    fold: Mutex<Option<Feeding>>,
    /// The feeds started, each walking the decode from its start, for the tests.
    #[cfg(test)]
    feeds: AtomicU64,
}

impl Shared {
    /// Ends the turn of the worker whose it is. The next one's number.
    fn pass_on(&self) -> u64 {
        self.turn.fetch_add(1, Ordering::AcqRel) + 1
    }

    fn is_turn(&self, turn: u64) -> bool {
        self.turn.load(Ordering::Acquire) == turn
    }

    fn asked(&self) -> MutexGuard<'_, Option<Asked>> {
        unpoisoned(self.asked.lock())
    }

    fn around(&self) -> MutexGuard<'_, Option<Asked>> {
        unpoisoned(self.around.lock())
    }

    fn fold(&self) -> MutexGuard<'_, Option<Feeding>> {
        unpoisoned(self.fold.lock())
    }
}

/// A fold the worker feeds: present's feed of its table, where it posts, and the run of the decode
/// whose walk it feeds from (`Inner::run`).
struct Feeding {
    feed: Feed,
    post: FoldPost,
    run: u64,
    /// What the feed said when last posted.
    said: Fed,
    /// Not fed yet: its first feed starts its walk, which the next steps run.
    fresh: bool,
}

pub(crate) struct Inner {
    pub(crate) phase: Phase,
    /// The decode in `phase` is the one before a change, which is drawn until a worker has bound
    /// `recipe` in its place. No worker runs it, and no other change is made to it.
    pub(crate) rebinding: bool,
    /// Why the last read failed, while the worker waits to make it again. The analyses stay as
    /// they were.
    unread: Option<String>,
    /// The window last asked for, kept across a reopen.
    shown: Option<Asked>,
    /// The analyses as the reader has them, which a reopen binds.
    pub(crate) recipe: Recipe,
    /// The recording's tables, as the decode was started with them or `set_recorded` gave them: what
    /// the decoder dialog marks a setting against, and what "Use the recording's settings" takes.
    recorded: Recipe,
    /// The reader's analyses, kept while "Use the recording's settings" has the recording's in
    /// their place, for "Use my settings" to put back. Any other change lets them go.
    mine: Option<Recipe>,
    /// Why the last change the reader asked for was refused.
    refused: Option<String>,
    /// Counts the hosts the worker has run: a new one walks nothing a fold was fed from.
    pub(crate) run: u64,
    /// Whether a graph marks the recording's errors, so the worker looks for them.
    finds: bool,
    /// What the host has said since of how values are written (`write_values`) and of how many items
    /// a list holds (`list_at_most`): for each decode the worker binds.
    values: Notation,
    list_at_most: u64,
    /// Counts the times the recording was asked for again: a `reopen` that another call has
    /// overtaken gives way to it.
    opens: u64,
}

pub(crate) enum Phase {
    Binding,
    Running(Box<Running>),
    Refused(String),
    Released,
}

impl Decode {
    /// Starts a worker that opens the recording with `open`, binds `recipe` over it through
    /// `registry`, and runs the forward pass, and returns at once. A refusal shows in `progress`.
    /// `reopen` opens and binds again, the recipe as the reader has changed it.
    pub fn start(
        ctx: &egui::Context,
        options: DecodeOptions,
        registry: Registry,
        recipe: Recipe,
        open: impl Fn() -> Result<Arc<Recording>, BindFailure> + Send + Sync + 'static,
    ) -> Self {
        let inner = Inner {
            phase: Phase::Binding,
            rebinding: false,
            unread: None,
            shown: None,
            recorded: recipe.clone(),
            recipe,
            mine: None,
            refused: None,
            run: 0,
            finds: false,
            values: Notation::Hex,
            list_at_most: options.list_at_most,
            opens: 0,
        };
        Self::with(ctx, options, Arc::new(registry), inner, Arc::new(open))
    }

    /// Starts a worker on what `inner` asks for.
    fn with(
        ctx: &egui::Context,
        mut options: DecodeOptions,
        registry: Arc<Registry>,
        inner: Inner,
        open: Arc<Open>,
    ) -> Self {
        options.keeps_drawn.get_or_insert(BEFORE_AT_MOST);
        let d = Self {
            shared: Arc::new(Shared {
                inner: Mutex::new(inner),
                wants: AtomicBool::new(false),
                turn: AtomicU64::new(0),
                asked: Mutex::new(None),
                around: Mutex::new(None),
                fold: Mutex::new(None),
                #[cfg(test)]
                feeds: AtomicU64::new(0),
            }),
            open,
            registry: Mutex::new(registry),
            ctx: ctx.clone(),
            options,
            workers: Mutex::new(vec![]),
        };
        d.spawn(&mut d.lock(), None, false);
        d
    }

    /// Runs a worker in place of the one whose turn it is, without waiting for that one to end;
    /// from what a bind made already gave, else binding first. The decode it replaces is drawn
    /// until then where that `goes_on`.
    fn spawn(&self, g: &mut Inner, bound: Option<Result<Running, Unbound>>, goes_on: bool) {
        g.rebinding = goes_on && matches!(g.phase, Phase::Running(_));
        if !g.rebinding {
            g.phase = Phase::Binding;
        }
        g.unread = None;
        let turn = self.shared.pass_on();
        let shared = Arc::clone(&self.shared);
        let (open, registry) = (Arc::clone(&self.open), self.registry());
        let (ctx, options) = (self.ctx.clone(), self.options.clone());
        let handle = std::thread::Builder::new()
            .name("tickwave decode".into())
            .spawn(move || {
                let bind = || {
                    let recipe = lock(&shared).recipe.clone();
                    Running::bind(&*open, &registry, &recipe, &options)
                        .map_err(|why| Unbound::of(&why))
                };
                work(&shared, turn, bound, bind, &ctx, &options);
            })
            .expect("the decode worker starts");
        let mut workers = self.lock_workers();
        workers.retain(|w| !w.is_finished());
        // One parked sees that its turn has passed.
        workers.iter().for_each(|w| w.thread().unpark());
        workers.push(handle);
    }

    fn lock_workers(&self) -> MutexGuard<'_, Vec<JoinHandle<()>>> {
        unpoisoned(self.workers.lock())
    }

    /// Lets go of the file, as `Viewer::release` does: stops the worker after the step under way
    /// and drops the host, its checkpoints with it. The tracks draw nothing until `reopen`.
    pub fn release(&self) {
        let mut g = self.lock();
        self.shared.pass_on();
        (g.phase, g.rebinding, g.unread) = (Phase::Released, false, None);
        let workers = std::mem::take(&mut *self.lock_workers());
        drop(g);
        for worker in workers {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }

    /// Opens the recording and binds the recipe again, on the calling thread, and starts the
    /// pass from the beginning. Where a read failed, the worker goes on trying. Of two calls on
    /// two threads, or one and a `restart`, the last to begin is the one whose recording is
    /// decoded.
    pub fn reopen(&self) -> Result<(), BindFailure> {
        let opens = {
            let mut g = self.lock();
            self.shared.pass_on();
            g.opens += 1;
            g.opens
        };
        self.wake();
        loop {
            let recipe = self.recipe();
            let bound = Running::bind(&*self.open, &self.registry(), &recipe, &self.options);
            let mut g = self.lock();
            if g.opens != opens {
                return bound.map(drop);
            }
            // The reader changed a setting meanwhile.
            if g.recipe != recipe {
                continue;
            }
            return match bound {
                Ok(bound) => {
                    self.spawn(&mut g, Some(Ok(bound)), false);
                    Ok(())
                }
                Err(why) => {
                    self.spawn(&mut g, Some(Err(Unbound::of(&why))), false);
                    g.phase = Phase::Refused(why.to_string());
                    Err(why)
                }
            };
        }
    }

    /// Opens the recording and binds the analyses again, as the reader has them, on the worker,
    /// and starts the pass from the beginning: for an opener that now opens it otherwise, such as
    /// moved. What the decode started with, the reader's analyses kept aside for "Use my
    /// settings", and the window asked for stay, and so does the decode view's `state`. Its
    /// selection is read again as a change of the decoders reads it: where the recording opened
    /// now holds no such item, it goes, and the shelf says so.
    pub fn restart(&self, state: &mut DecodeState) {
        if let Phase::Running(r) = &self.lock().phase
            && let Some(carried) = carry(r, &state.chosen)
        {
            state.reselect = Some(carried);
        }
        self.rebuild(self.recipe(), false);
    }

    /// A second decode, of the recording as the opener gives it now, beside this one, which goes on
    /// being drawn: for a recording that grows. It has this one's analyses, decoders and options,
    /// and decodes the window this one was last asked for. `take_over` puts it in this one's place,
    /// once it has decoded as much as the host wants to show, and draws as much (`matched_by`).
    pub fn again(&self) -> Self {
        let g = self.lock();
        let inner = Inner {
            phase: Phase::Binding,
            rebinding: false,
            unread: None,
            shown: self.shared.asked().clone().or_else(|| g.shown.clone()),
            recipe: g.recipe.clone(),
            recorded: g.recorded.clone(),
            mine: g.mine.clone(),
            refused: None,
            run: 0,
            finds: g.finds,
            values: g.values,
            list_at_most: g.list_at_most,
            opens: 0,
        };
        drop(g);
        let (registry, open) = (self.registry(), Arc::clone(&self.open));
        Self::with(&self.ctx, self.options.clone(), registry, inner, open)
    }

    /// Asks `later`, which `again` made of this decode, for the window this one shows, which may
    /// have moved since. Whether it draws items there wherever this one does, and not the counts it
    /// draws until it has decoded a window. Ask every frame, as the graph asks this one.
    pub fn matched_by(&self, later: &Self) -> bool {
        let g = self.lock();
        let asked = self.shared.asked().clone().or_else(|| g.shown.clone());
        let (Phase::Running(now), Some(asked)) = (&g.phase, asked) else {
            return true;
        };
        later.show(asked.window.clone(), asked.width, asked.per_second);
        let l = later.lock();
        let Phase::Running(then) = &l.phase else {
            return matches!(l.phase, Phase::Refused(_));
        };
        if g.recipe != l.recipe || now.lanes.len() != then.lanes.len() {
            return true;
        }
        // Taken in once its passes were over, and decoded: what it draws there is all it will.
        let settled = l.shown.as_ref() == Some(&asked)
            && (0..then.lanes.len())
                .all(|k| then.waits_for(k).is_none() && !then.deriving(k, &asked.window));
        let counted = |r: &Running, k| {
            r.source(k, &asked.window)
                .counted(&asked.window, asked.width)
        };
        settled || (0..now.lanes.len()).all(|k| counted(now, k) || !counted(then, k))
    }

    /// Puts `later`, which `again` made of this decode, in its place: the next frame draws from it.
    /// What is selected is found again there, as `restart` finds it. False, and nothing changes,
    /// where the reader has changed the analyses since.
    pub fn take_over(&mut self, later: Self, state: &mut DecodeState) -> bool {
        {
            let g = self.lock();
            if g.recipe != later.recipe() || !Arc::ptr_eq(&self.registry(), &later.registry()) {
                return false;
            }
            if let Phase::Running(r) = &g.phase
                && let Some(carried) = carry(r, &state.chosen)
            {
                state.reselect = Some(carried);
            }
            let mut to = later.lock();
            (to.recorded, to.mine) = (g.recorded.clone(), g.mine.clone());
            // A fold fed from the run before is asked for again, from this one's start.
            to.run = g.run + 1;
            let fed = self.shared.fold().take();
            *later.shared.fold() = fed;
        }
        *self = later;
        true
    }

    fn registry(&self) -> Arc<Registry> {
        Arc::clone(&*unpoisoned(self.registry.lock()))
    }

    /// Has the analyses name the decoders of `registry` in place of those they could, such as those a
    /// module gives beside them. Where that changes what they bind, one left out for want of its
    /// decoder say, they bind again as `restart` binds them.
    pub fn set_registry(&self, state: &mut DecodeState, registry: Registry) {
        let registry = Arc::new(registry);
        let afresh = {
            let mut g = self.lock();
            *unpoisoned(self.registry.lock()) = Arc::clone(&registry);
            let Inner {
                phase,
                rebinding,
                recipe,
                ..
            } = &mut *g;
            match phase {
                Phase::Running(r) if !*rebinding => r.take_registry(&registry, recipe),
                Phase::Running(_) | Phase::Binding | Phase::Refused(_) => true,
                Phase::Released => false,
            }
        };
        if afresh {
            self.restart(state);
        }
    }

    /// The recipe as the reader has it: the one started with, as the reader changed it.
    pub fn recipe(&self) -> Recipe {
        self.lock().recipe.clone()
    }

    /// Takes `recorded` as the recording's tables, where the decode was started with the reader's
    /// analyses in their place, kept from another time.
    pub fn set_recorded(&self, recorded: Recipe) {
        self.lock().recorded = recorded;
    }

    /// Binds `recipe` in place of the one bound, on the worker, from the beginning. That one is
    /// drawn meanwhile where it `goes_on`, as a decode of the same recording.
    fn rebuild(&self, recipe: Recipe, goes_on: bool) {
        let mut g = self.lock();
        (g.recipe, g.refused) = (recipe, None);
        g.opens += 1;
        self.spawn(&mut g, None, goes_on);
    }

    /// Has the worker look for every error of the recording, behind what a view shows of it.
    fn find_errors(&self) {
        if !std::mem::replace(&mut self.lock().finds, true) {
            self.wake();
        }
    }

    /// Has the values that a decoder leaves to the view written as `how`, in the rows, the shelf and
    /// what the host is told of an item: hex, unless it says otherwise. Ask every frame.
    pub fn write_values(&self, how: Notation) {
        let mut g = self.lock();
        if std::mem::replace(&mut g.values, how) != how {
            if let Phase::Running(r) = &mut g.phase {
                r.write_values(how);
            }
            self.ctx.request_repaint();
        }
    }

    /// Has the shelf's list hold this many decoded items at most, in place of the
    /// `DecodeOptions::list_at_most` it was started with. Ask every frame.
    pub fn list_at_most(&self, items: u64) {
        let mut g = self.lock();
        if std::mem::replace(&mut g.list_at_most, items) != items {
            if let Phase::Running(r) = &mut g.phase {
                r.set_list_at_most(items);
            }
            self.ctx.request_repaint();
        }
    }

    /// What stays decoded of a list while `window` is in sight, and the name of its decoder: the one of
    /// this `id`, or without one that with the most rows. `columns` as in `Keeps`. None while there is
    /// no decoder to list.
    pub fn list_keeps(
        &self,
        id: Option<&str>,
        window: &Range<i64>,
        columns: usize,
    ) -> Option<(String, Keeps)> {
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return None;
        };
        let lanes = 0..r.lanes.len();
        let asked = id.and_then(|id| lanes.clone().find(|&k| r.host.name(r.lanes[k].id) == id));
        let k = asked.or_else(|| lanes.max_by_key(|&k| r.list_keeps(k, window, 0).all))?;
        Some((r.lanes[k].name.clone(), r.list_keeps(k, window, columns)))
    }

    /// Wakes the worker, parked where it had nothing to run.
    pub(crate) fn wake(&self) {
        if let Some(worker) = self.lock_workers().last() {
            worker.thread().unpark();
        }
    }

    /// Where decoding stands. An analysis whose chain the recording's decode record gives whole
    /// runs no pass, and has finished at the recording's end.
    pub fn progress(&self) -> Progress {
        let g = self.lock();
        if let Some(why) = &g.unread {
            return Progress::Refused(why.clone());
        }
        match &g.phase {
            Phase::Running(_) if g.rebinding => Progress::Binding,
            Phase::Binding => Progress::Binding,
            Phase::Refused(why) => Progress::Refused(why.clone()),
            Phase::Released => Progress::Released,
            Phase::Running(r) => {
                Progress::Running((0..r.lanes.len()).map(|k| r.reached(k)).collect())
            }
        }
    }

    /// The line on the decode record, where it doesn't give every analysis whole, with the
    /// passes' progress. None where it gives every one, and while binding, refused or released.
    pub fn record_line(&self) -> Option<RecordLine> {
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return None;
        };
        Some(RecordLine {
            said: r.record_line_plainly()?,
            worker: r.record_line()?,
        })
    }

    /// Why the worker refused the current recipe, or why its last read failed, until one
    /// succeeds.
    pub fn failure(&self) -> Option<String> {
        let g = self.lock();
        match &g.phase {
            Phase::Refused(why) => Some(why.clone()),
            _ => g.unread.clone(),
        }
    }

    /// Why each analysis of the recipe that doesn't bind was left out, the others decoding, on one
    /// line; None where every one is bound. `recipe` keeps them.
    pub fn left_out(&self) -> Option<String> {
        let inner = self.lock();
        let Phase::Running(r) = &inner.phase else {
            return None;
        };
        let why: Vec<&str> = r.left_out().collect();
        (!why.is_empty()).then(|| why.join("; "))
    }

    /// As `left_out`, each by its analysis's id.
    pub fn left_out_each(&self) -> Vec<(String, String)> {
        let inner = self.lock();
        let Phase::Running(r) = &inner.phase else {
            return Vec::new();
        };
        let each = r.left_out_each();
        each.map(|(id, why)| (id.to_owned(), why.to_owned()))
            .collect()
    }

    /// Annotation aliases that changed since the host last read them. Returns `None` while
    /// there is no bound decode. The first call after each bind includes every alias.
    pub fn take_alias_changes(&self) -> Option<Vec<Aliased>> {
        let mut inner = self.lock();
        let running = inner.settled()?;
        Some(
            running
                .take_changed()
                .into_iter()
                .filter_map(|index| running.aliased_at(index))
                .collect(),
        )
    }

    /// Select a decoded citation once it resolves and return its span on the recording's axis.
    /// `Ok(None)` means the worker is still reading it.
    pub fn select_citation(
        &self,
        state: &mut DecodeState,
        citation: &str,
    ) -> Result<Option<Range<i64>>, String> {
        let mut g = self.lock();
        let rebinding = g.rebinding;
        let (requested, target) = match &mut g.phase {
            Phase::Running(running) if !rebinding => (
                running.request_citation(citation)?,
                running.citation_target(citation)?,
            ),
            Phase::Running(_) | Phase::Binding => return Ok(None),
            Phase::Refused(why) => return Err(why.clone()),
            Phase::Released => return Err("the decoder has been released".into()),
        };
        drop(g);
        if requested {
            self.wake();
        }
        if let Some((span, lane, item)) = target {
            state.chosen.selected = Some((lane, item));
            Ok(Some(span))
        } else {
            Ok(None)
        }
    }

    /// The decoded item selected, as a shelf shows it: None with none selected, or one the
    /// window's decode doesn't hold.
    pub fn selected(&self, state: &DecodeState) -> Option<SelectedItem> {
        let at @ (k, _) = state.chosen.selected?;
        let window = &state.shown.as_ref()?.window;
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return None;
        };
        let item = selected_item(r, &state.chosen, window, at)?;
        let lane = &r.lanes[k];
        let label = present::label(&lane.schema, &lane.labels, r.source(k, window).items, item);
        told(r, at, label, item.start, item.recorded_end())
    }

    /// The selected item's citation, whether or not the window's decode holds it: where `selected`
    /// gives none, one is selected still. None with none selected, and while the decoders bind.
    pub fn cited(&self, state: &DecodeState) -> Option<String> {
        let (k, id) = state.chosen.selected?;
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return None;
        };
        let lane = r.lanes.get(k)?;
        Some(citation(r.host.name(lane.id), &lane.schema, &id))
    }

    /// Selects the item before or after the selected one in its row, of whatever kind, as the decode
    /// view next draws, and shows it, in a shelf where the host has one. One among the window's items is brought
    /// into view. Else the view looks past the window over the frames that follow: one window
    /// after another where its row's counts say items start, 24 at most. The one found is
    /// selected, shown and centred at the window's width. Where none turns up, the window goes
    /// back, the plot says so, and `can_step` is false that way for the item until another is
    /// selected. Another window drawn meanwhile, the reader's or the host's, or another item
    /// selected, ends the look where it is. A step while one is under way does nothing.
    pub fn step(&self, state: &mut DecodeState, step: Step) {
        let g = self.lock();
        if let Phase::Running(r) = &g.phase {
            step_with(r, state, step);
        }
        drop(g);
        self.ctx.request_repaint();
    }

    /// Whether `step` can step that way from the selected item: the window's items hold one of
    /// its row that way, or its row's counts say one may lie past the window and no look there
    /// from it has found none.
    pub fn can_step(&self, state: &DecodeState, step: Step) -> bool {
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return false;
        };
        can_step_with(r, state, step)
    }

    /// What the checkpoints hold now, in bytes.
    pub fn checkpoint_bytes(&self) -> usize {
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return 0;
        };
        (r.lanes.iter())
            .filter(|l| l.reads.is_none())
            .filter_map(|l| r.host.kept(l.id))
            .map(|k| k.bytes)
            .sum()
    }

    /// The window the view shows waits to be decoded, or is being: what is drawn, and what the
    /// panel lists, may be of the one before. False where the analyses were refused.
    pub fn busy(&self) -> bool {
        // Held over both: the worker takes one into the other under it.
        let g = self.lock();
        let asked = self.shared.asked();
        match &g.phase {
            Phase::Running(_) if g.rebinding => true,
            Phase::Binding => true,
            Phase::Refused(_) | Phase::Released => false,
            Phase::Running(r) => {
                asked.is_some() && *asked != g.shown
                    || (g.shown.as_ref())
                        .is_some_and(|a| (0..r.lanes.len()).any(|k| r.deriving(k, &a.window)))
            }
        }
    }

    /// Hands the worker the window the view shows, on the axis, over a plot `width` points wide,
    /// the axis's ticks `per_second` a second.
    pub(crate) fn show(&self, window: Range<i64>, width: f32, per_second: f64) {
        *self.shared.asked() = Some(Asked {
            window,
            width,
            per_second,
        });
        self.wake();
    }

    /// Hands the worker the stretch `around` an item in the window last shown, where one lacks it,
    /// to decode too if that is no more than a window may hold.
    fn show_around(&self, around: Option<Range<i64>>, shown: &Asked) {
        if let Some(around) = around {
            *self.shared.around() = Some(shown.reaching(&around));
            self.wake();
        }
    }

    /// Workers no `release` has let go of yet, for the tests.
    #[cfg(test)]
    pub(crate) fn workers(&self) -> usize {
        self.lock_workers().len()
    }

    /// The window of the last `show` the worker has taken in and asked for, for the tests.
    #[cfg(test)]
    pub(crate) fn shown(&self) -> Option<Range<i64>> {
        self.lock().shown.as_ref().map(|a| a.window.clone())
    }

    /// The analyses as the view draws them, the worker kept off them until the guard drops.
    pub(crate) fn lock(&self) -> InnerGuard<'_> {
        self.shared.wants.store(true, Ordering::Release);
        let g = lock(&self.shared);
        self.shared.wants.store(false, Ordering::Release);
        InnerGuard(g)
    }
}

impl Drop for Decode {
    fn drop(&mut self) {
        self.shared.pass_on();
        self.wake();
    }
}

pub(crate) struct InnerGuard<'a>(MutexGuard<'a, Inner>);

impl Inner {
    /// The decode to draw, and the recipe the reader has: none while there is none bound. While a
    /// change binds, the decode is the one before it.
    pub(crate) fn bound(&mut self) -> Option<(&mut Running, &Recipe)> {
        match &mut self.phase {
            Phase::Running(r) => Some((r, &self.recipe)),
            _ => None,
        }
    }

    /// The decode of `recipe`, for what reads or changes that one alone: none while another's is
    /// drawn in its place.
    fn settled(&mut self) -> Option<&mut Running> {
        match &mut self.phase {
            Phase::Running(r) if !self.rebinding => Some(r),
            _ => None,
        }
    }
}

impl std::ops::Deref for InnerGuard<'_> {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl std::ops::DerefMut for InnerGuard<'_> {
    fn deref_mut(&mut self) -> &mut Inner {
        &mut self.0
    }
}

/// Why a recipe did not bind.
struct Unbound {
    why: String,
    /// The recording didn't read: it may later.
    unread: bool,
}

impl Unbound {
    fn of(why: &BindFailure) -> Self {
        Self {
            why: why.to_string(),
            unread: unread(why),
        }
    }
}

/// Whether a bind failed for a read that may succeed later.
pub(crate) fn unread(why: &BindFailure) -> bool {
    let kind = match (why.downcast_ref(), why.downcast_ref()) {
        (Some(view::Error::Io(e)), _) | (_, Some(e)) => e.kind(),
        _ => return false,
    };
    kind != REPLACED
}

/// A read of the recording that failed, until it's made again and succeeds.
struct Failed {
    of: ReadOf,
    why: String,
    /// When it is made again by itself; never where another file has taken the recording's place.
    due: Option<Instant>,
    /// Whether the decode still needs it.
    needed: bool,
}

impl Failed {
    fn is_due(&self, now: Instant) -> bool {
        self.due.is_some_and(|due| due <= now)
    }
}

/// Has `r` read what the view asks for beside its window, one of which is `shown`: what lies
/// around an item that a card shows, which is asked for again once what it needs is read, and the
/// errors where it `finds` them.
fn read_beside(shared: &Shared, r: &mut Running, (shown, finds): (bool, bool)) {
    let around = shown.then(|| shared.around().take()).flatten();
    if let Some(around) = around.filter(|a| r.derives(a))
        && let Ok(false) = r.take_in(&around)
    {
        shared.around().get_or_insert(around);
    }
    if finds && r.search(SearchFor::Errors).is_none() {
        r.find_errors();
    }
}

/// Puts `running` in the place of what `shared` has, which it goes on drawing until it has decoded
/// the window itself. False where turn `turn` is over.
fn install(shared: &Shared, turn: u64, mut running: Running) -> bool {
    let mut g = lock(shared);
    if !shared.is_turn(turn) {
        return false;
    }
    running.write_values(g.values);
    running.set_list_at_most(g.list_at_most);
    if let Phase::Running(was) = &g.phase {
        running.go_on_from(was);
    }
    let was = std::mem::replace(&mut g.phase, Phase::Running(Box::new(running)));
    (g.rebinding, g.run) = (false, g.run + 1);
    let shown = g.shown.clone();
    drop(g);
    // Dropping a long decode takes a while, which the view would wait for.
    drop(was);
    if let Some(s) = shown {
        shared.asked().get_or_insert(s);
    }
    true
}

/// The worker of turn `turn`: runs the host `bound`, or the one `bind` gives, or shows why there
/// is none, until its turn passes. It makes each read the decode needs without holding `shared`'s
/// lock, and under it hands the read back, takes in the window the view asks for and what the
/// forward pass tallied. It parks while nothing runs. A read that fails is said and made again as
/// the plot asks a failed query again: `RETRY` later, or for another window. What doesn't need it
/// goes on meanwhile.
fn work(
    shared: &Shared,
    turn: u64,
    bound: Option<Result<Running, Unbound>>,
    bind: impl Fn() -> Result<Running, Unbound>,
    ctx: &egui::Context,
    options: &DecodeOptions,
) {
    let Some(mut running) = bound_or_told(shared, turn, bound, bind, ctx) else {
        return;
    };
    running.read_apart();
    if !install(shared, turn, running) {
        return;
    }
    ctx.request_repaint();
    let mut repainted = Instant::now();
    // Parked, the view repainted for where the worker left off, and nothing done since.
    let mut idle = false;
    let mut made: Option<Read> = None;
    let mut failed: Vec<Failed> = vec![];
    let mut before = Before::default();
    // The window last asked for, in or not, and why the decode refused it.
    let mut tried: Option<Asked> = None;
    let mut refused = None;
    loop {
        while shared.wants.load(Ordering::Acquire) {
            std::thread::yield_now();
        }
        let mut g = lock(shared);
        // What was read for a decode another worker's has replaced goes with it.
        if !shared.is_turn(turn) {
            return;
        }
        let Inner {
            phase: Phase::Running(r),
            shown,
            unread,
            run,
            finds,
            ..
        } = &mut *g
        else {
            return;
        };
        let mut ran = false;
        if let Some(read) = made.take() {
            ran = hand_back(r, read, &mut failed);
        }
        let mut moved = false;
        let asked = shared.asked().take();
        if let Some(a) = asked {
            if tried.as_ref() != Some(&a) {
                (failed.iter_mut()).for_each(|f| f.due = Some(Instant::now()));
                tried = Some(a.clone());
            }
            let taken = r.take_in(&a);
            if let Ok(false) = taken {
                // Asked for again once what it needs is read.
                *shown = None;
                shared.asked().get_or_insert(a);
            } else {
                // The view asks for its window every frame; only another needs a new frame.
                moved = shown.as_ref() != Some(&a);
                *shown = Some(a);
            }
            refused = taken.err();
        }
        read_beside(shared, r, (shown.is_some(), *finds));
        let drawn = r.after_step();
        let fed = feed(shared, r, *run);
        let now = Instant::now();
        failed.iter_mut().for_each(|f| f.needed = false);
        let next = r.next_read(|of| {
            let Some(f) = failed.iter_mut().find(|f| f.of == *of) else {
                return true;
            };
            f.needed = true;
            f.is_due(now)
        });
        // The runs weren't asked of where the decode has a read of its own to make first.
        let own = matches!(next.as_ref().map(Read::of), Some(ReadOf::Own(_)));
        failed.retain(|f| f.needed || own && matches!(f.of, ReadOf::Run(_)));
        let said = refused
            .clone()
            .or_else(|| failed.first().map(|f| f.why.clone()));
        let says = *unread != said;
        *unread = said;
        let rests = shown.is_some() && next.is_none() && !(ran || drawn || fed);
        let let_go = before.let_go(r, rests, options);
        drop(g);
        if drawn || says || let_go {
            ctx.request_repaint();
        } else if ran && repainted.elapsed() >= options.repaint_every {
            ctx.request_repaint();
            repainted = Instant::now();
        }
        if let Some(mut read) = next {
            idle = false;
            read.read();
            made = Some(read);
        } else if ran || drawn || fed {
            // Resolving a citation can enqueue a derive after the last read.
            idle = false;
        } else {
            if !idle || moved {
                ctx.request_repaint();
            }
            idle = true;
            match failed.iter().filter_map(|f| f.due).min() {
                Some(due) => std::thread::park_timeout(due.saturating_duration_since(now)),
                None => std::thread::park(),
            }
        }
    }
}

/// `DecodeOptions::keeps_drawn`, unless the host says otherwise: past it, how far the pass has come
/// says more.
const BEFORE_AT_MOST: Duration = Duration::from_millis(250);

/// Since when a decode has drawn from before a change of the decoders.
#[derive(Default)]
pub(crate) struct Before(Option<Instant>);

impl Before {
    /// Has `r` draw what it has decoded by now, where it `rests`, with nothing left to run, or has
    /// drawn from before for long enough. Whether that changes what it draws.
    pub(crate) fn let_go(&mut self, r: &mut Running, rests: bool, options: &DecodeOptions) -> bool {
        if !(0..r.lanes.len()).any(|k| r.keeps(k)) {
            self.0 = None;
            return false;
        }
        let since = self.0.get_or_insert_with(Instant::now).elapsed();
        let long = options.keeps_drawn.is_none_or(|most| since >= most);
        (rests || long) && r.let_go_of_kept()
    }
}

/// The host `bound`, or the one `bind` gives, asked again every `RETRY` where a read of the recording
/// kept it from binding. None once it is told why there is none, or turn `turn` has passed.
fn bound_or_told(
    shared: &Shared,
    turn: u64,
    mut bound: Option<Result<Running, Unbound>>,
    bind: impl Fn() -> Result<Running, Unbound>,
    ctx: &egui::Context,
) -> Option<Running> {
    loop {
        let Unbound { why, unread } = match bound.take().unwrap_or_else(&bind) {
            Ok(r) => return Some(r),
            Err(unbound) => unbound,
        };
        let mut g = lock(shared);
        if !shared.is_turn(turn) {
            return None;
        }
        (g.phase, g.rebinding) = (Phase::Refused(why), false);
        drop(g);
        ctx.request_repaint();
        if !unread {
            return None;
        }
        let due = Instant::now() + Duration::from_secs_f64(RETRY);
        while Instant::now() < due {
            std::thread::park_timeout(due.saturating_duration_since(Instant::now()));
            if !shared.is_turn(turn) {
                return None;
            }
        }
    }
}

/// Hands `read` back to the decode `r`, which it is one of the `failed` reads of while it fails.
/// Whether the decode ran on for it.
fn hand_back(r: &mut Running, read: Read, failed: &mut Vec<Failed>) -> bool {
    let of = read.of();
    let at = failed.iter().position(|f| f.of == of);
    match r.take_read(read) {
        Ok(ran) => {
            if let Some(k) = at {
                failed.remove(k);
            }
            ran
        }
        Err(e) => {
            let gone = e.error.inner().downcast_ref().is_some_and(replaced_under);
            let f = Failed {
                of,
                why: e.why,
                due: (!gone).then(|| Instant::now() + Duration::from_secs_f64(RETRY)),
                needed: true,
            };
            // In its place, so that of several the one said stays.
            match at {
                Some(k) => failed[k] = f,
                None => failed.push(f),
            }
            false
        }
    }
}

/// Feeds the fold of the decoded graph's persistence view what the decode `r`, of run `run`, has
/// given since the last step, where a fold is fed from this run; lets the feed go once the graph
/// asks for another fold. Whether it fed anything, or fed for the first time: either way the
/// worker steps again before it parks.
fn feed(shared: &Shared, r: &mut Running, run: u64) -> bool {
    let mut fold = shared.fold();
    let Some(f) = fold.as_mut().filter(|f| f.run == run) else {
        return false;
    };
    let given = f.feed.feed(r);
    let gave = given.is_some() || std::mem::take(&mut f.fresh);
    let said = Fed {
        refused: f.feed.refused().map(str::to_owned),
        failed: f.feed.failed().map(str::to_owned),
        said: f.feed.said().map(str::to_owned),
        spans: Arc::clone(f.feed.spans()),
    };
    if given.is_none() && said == f.said {
        return gave;
    }
    if f.post.post(given, &said) {
        f.said = said;
    } else {
        *fold = None;
        r.drop_walk();
    }
    true
}

fn lock(shared: &Shared) -> MutexGuard<'_, Inner> {
    unpoisoned(shared.inner.lock())
}

/// A decode view's state, which its host owns, as it owns a graph's `ViewState`.
#[derive(Clone, Debug, Default)]
pub struct DecodeState {
    /// The decoded item selected.
    pub chosen: Chosen,
    /// The decoder dialog, and what a track's name or the host's menu asked of the decode.
    pub(crate) dialog: DialogState,
    /// What the graph drew last frame, where this frame's decoded paint comes from.
    shown: Option<Shown>,
    /// The window a step or the shelf asked for, to bring its item into view: set on the graph's view
    /// state before the graph draws again.
    jump: Option<Range<i64>>,
    /// A decoded item's span on the axis, which the graph zooms to as it draws again: a double
    /// click on its box, or its menu's Zoom to it.
    framing: Option<Range<i64>>,
    /// The menu the reader asked for on a decoded item this frame (`take_menu`).
    menu: Option<ItemMenu>,
    /// The reader went to an item on the tracks since `take_picked` last told.
    picked: bool,
    /// A column a click on a crowded track asked to zoom in on, while it does.
    zoom: Option<Zoom>,
    /// Enter on the plot, while it looks for the decoded item under its tick.
    seek: Option<Seek>,
    /// `Decode::step` looking past the window, while it does.
    stepping: Option<Stepping>,
    /// The item a step looked past the window from and found nothing, and which ways, previous
    /// then next: `can_step` is false that way while it stays selected.
    vain: Option<((usize, ItemId), [bool; 2])>,
    /// The selection across a change of the analyses, until the decode says whether the change
    /// left it.
    reselect: Option<Reselect>,
    /// The analyses are being bound afresh for a change: what is selected, for its place in them.
    rebound: Option<Option<Reselect>>,
    /// The lanes each analysis's items took on its track last frame, by the analysis's id.
    kept: BTreeMap<AnalysisId, Kept>,
    /// What each analysis's errors happened to on the row that stands for it, by its id, as its
    /// store last changed.
    wrong: Wrongs,
    /// The errors found so far.
    pub(crate) errors: Errors,
    /// The decoders opened, by their analyses' ids: each shows its every row and its wires.
    open: Vec<String>,
    /// The errors the reader expects, those of decoders that are gone too.
    expected: Vec<Expected>,
    /// The rows as last listed, which hold their places while the decoders are bound again.
    listed: Option<Listed>,
}

/// Zooming in on the items a crowded track counts in a column, for a click there: the window in
/// which the decode draws them apart, and again while the track still counts them there once its
/// chain has drawn that window, `ZOOM_ROUNDS` windows in all.
#[derive(Clone, Debug)]
struct Zoom {
    /// The analysis's lane, and the column's middle on the axis.
    lane: usize,
    at: i64,
    /// The windows it may still go to.
    left: u8,
    /// The window the graph showed after the last jump: another means the reader moved on. None
    /// until the graph has shown one.
    shown: Option<Range<i64>>,
}

/// The most windows a click on a crowded column zooms through, as the web view's `CITE_ROUNDS`.
const ZOOM_ROUNDS: u8 = 3;

/// Enter on the plot looking for the decoded item under `tick`, once the window's decode has
/// settled, and after zooming in on the column a crowded track counts there.
#[derive(Clone, Debug)]
struct Seek {
    tick: i64,
    /// No zoom has been started for it: one may be.
    fresh: bool,
    /// The window it last looked in: the reader moving it ends the seek.
    seen: Range<i64>,
}

/// The decoded item selected: its citation, its kind's name, its words, and its ticks on the axis.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct SelectedItem {
    pub citation: String,
    pub kind: String,
    /// What the pointer resting on its box shows first.
    pub label: String,
    pub start: i64,
    /// None for an open item or one the recording cuts short.
    pub end: Option<i64>,
}

/// A menu the reader asked for on a decoded item (`DecodeState::take_menu`): the item, and where
/// they asked, for the menu's corner.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ItemMenu {
    pub at: Pos2,
    pub item: SelectedItem,
    /// Where the item is an error, or one happened to it: what to give `DecodeState::expect` for
    /// the reader to expect it, or to take back where `DecodeState::expected` has it.
    pub error: Option<Expected>,
}

/// The ticks on the axis from `start` to `end` on the timeline `map` places, none where it has no
/// end.
fn on_axis(map: &Mapping, start: Tick, end: Option<Tick>) -> Range<i64> {
    map.axis_saturating(start)..map.axis_saturating(end.unwrap_or(start))
}

/// Item `id` of lane `k` as a host is told of it, from its words and its ends on its lane's timeline.
fn told(
    r: &Running,
    (k, id): (usize, ItemId),
    label: String,
    start: i64,
    end: Option<i64>,
) -> Option<SelectedItem> {
    let lane = r.lanes.get(k)?;
    Some(SelectedItem {
        citation: citation(r.host.name(lane.id), &lane.schema, &id),
        kind: lane.schema.kind(id.kind)?.name.to_string(),
        label,
        start: lane.map.axis_saturating(start),
        end: end.map(|tick| lane.map.axis_saturating(tick)),
    })
}

/// A step looking past the window (`Decode::step`): its planner and what it asked last, which a
/// `Show` asks while it waits for the decode to settle on the window it set; the item it steps
/// from, and what its row's are called; the window it started from; and the window it expects drawn, which
/// another ends it.
#[derive(Clone, Debug)]
struct Stepping {
    plan: Planner,
    ask: Ask,
    step: Step,
    item: (usize, ItemId),
    called: String,
    from: Range<i64>,
    seen: Range<i64>,
}

#[cfg(test)]
impl DecodeState {
    /// The windows a look past the window has shown, while one is under way.
    pub(crate) fn stepping(&self) -> Option<u32> {
        self.stepping.as_ref().map(|s| s.plan.moves())
    }
}

/// The selection across a change of the analyses, as the web view's `#reselect` keeps it.
#[derive(Clone, Debug)]
enum Reselect {
    /// The analyses bound afresh: the item, and its analysis's id, for its place once bound.
    Rebinding(String, ItemId),
    /// Its lane decodes again: the item at its place.
    Decoding(usize, ItemId),
}

/// What the plot says where Enter finds no decoded item, without cursors and with them.
const NO_ITEM: [&str; 2] = [
    "No decoded item in the middle",
    "No decoded item at cursor A",
];

impl DecodeState {
    /// Opens the decoder dialog on what can be added, as the decode view next draws with its
    /// decode bound: a host's "Add decoder…" calls it, as `Decode::menu`'s does, and may start a
    /// decode with no analyses and call it in the same press. The focus goes back, as the dialog
    /// closes, to what had it outside the menu `ui` is in.
    pub fn add_decoder(&mut self, ui: &Ui) {
        let opener = self.opener(ui);
        self.dialog.add(opener);
        ui.ctx().request_repaint();
    }

    /// The menu the reader asked for on a decoded item in the frame just drawn, for the host to
    /// open: by a right click on its box, its row in a list or its card's heading, or with the key
    /// for one. The item is selected, and the window stays. Given once.
    pub fn take_menu(&mut self) -> Option<ItemMenu> {
        self.menu.take()
    }

    /// The decoders opened, by their analyses' ids: each shows its every row and its wires, one
    /// shut the row that stands for it.
    pub fn opened(&self) -> &[String] {
        &self.open
    }

    /// Opens the decoders whose analyses' ids are in `open`, and shuts the others: for a host that
    /// keeps `opened` from one session to the next.
    pub fn open(&mut self, open: Vec<String>) {
        self.open = open;
    }

    /// The errors the reader expects, in the order they said so.
    pub fn expected(&self) -> &[Expected] {
        &self.expected
    }

    /// Has the errors in `expected`, and no others, count as none: no list has them and nothing
    /// marks them, from when the decode view next draws. For a host's menu on an error, and for
    /// one that keeps `expected` from one session to the next.
    pub fn expect(&mut self, expected: Vec<Expected>) {
        self.expected = expected;
    }

    /// Expects the errors that `of` holds, or with `on` false, no longer.
    pub(crate) fn turn_expected(&mut self, r: &Running, of: &Common, on: bool) {
        let Some(of) = Expected::named(r, of) else {
            return;
        };
        self.expected.retain(|e| *e != of);
        if on {
            self.expected.push(of);
        }
    }

    /// Whether the reader has gone to an item since the last call, by a click on its box, Enter on
    /// the plot or a step, the one already selected included: a `Shelf` takes it and shows the item,
    /// and a host with none can bring up what it has. A right click isn't one.
    pub fn take_picked(&mut self) -> bool {
        std::mem::take(&mut self.picked)
    }

    /// Opens the decoder dialog on the settings of the analysis of this `id`, as a click on its
    /// track's name does: a control of the host's own calls it, `opener`, which takes the focus
    /// back as the dialog closes.
    pub fn edit_decoder(&mut self, id: &str, opener: &Response) {
        self.dialog.edit(id, opener.id);
        opener.ctx.request_repaint();
    }

    /// With `on`, the decoder dialog's list of what can be added offers "Load a module…", for a
    /// host that loads modules of decoders: it reads `take_module_asked`.
    pub fn enable_modules(&mut self, on: bool) {
        self.dialog.modules = on;
    }

    /// Whether the reader pressed "Load a module…" since the last call. The host asks for the file,
    /// gives its decoders to `Decode::set_registry`, and says what came of it with `module_loaded`.
    pub fn take_module_asked(&mut self) -> bool {
        std::mem::take(&mut self.dialog.module_asked)
    }

    /// Says in the dialog, while its list is open, what came of the module named `file`: its
    /// decoders' names, whose offers then lead the list, or why it gives none.
    pub fn module_loaded(&mut self, file: &str, gave: Result<Vec<String>, String>) {
        self.dialog.module_loaded(file, gave);
    }

    /// What had the focus outside the menu `ui` is in: what `Decode::menu` noted as the menu
    /// opened, where it has shown since, else what has it now outside `ui`'s layer.
    fn opener(&self, ui: &Ui) -> Option<Id> {
        let pass = ui.ctx().cumulative_pass_nr();
        let outside = (ui.memory(|m| m.focused()))
            .filter(|id| (ui.ctx().read_response(*id)).is_none_or(|r| r.layer_id != ui.layer_id()));
        match self.dialog.menu {
            Some((seen, kept)) if seen + 1 >= pass => kept.or(outside),
            _ => outside,
        }
    }

    /// The selection held while a change made in place decodes its lane again (`reselect`).
    fn hold_selection(&mut self) {
        if let Some((k, id)) = self.chosen.selected {
            self.reselect = Some(Reselect::Decoding(k, id));
        }
    }

    /// Whether a panel control's window waits to be set.
    #[cfg(test)]
    pub(crate) fn jumping(&self) -> bool {
        self.jump.is_some()
    }

    /// The lanes analysis `a`'s track laid its items on last frame.
    #[cfg(test)]
    pub(crate) fn kept(&self, a: AnalysisId) -> Option<&Kept> {
        self.kept.get(&a)
    }
}

impl<'a> Graph<'a> {
    /// This graph with `decode`'s rows among its channels', arranged as `names_column` has them.
    pub fn decoded(self, decode: &'a Decode, state: &'a mut DecodeState) -> DecodedGraph<'a> {
        DecodedGraph {
            graph: self,
            decode,
            state,
            shelf: None,
            named: false,
            painted: None,
            cursors: None,
        }
    }
}

/// The channels analysis `k` reads, by their places among `facts`'s, in the order it names them.
pub(crate) fn wires(r: &Running, recipe: &Recipe, facts: &Facts, k: usize) -> Vec<usize> {
    let of = Of {
        r,
        recipe,
        facts,
        names: &[],
    };
    of.wires(k)
}

/// A graph with a recording's decoders among its rows and, with `shelf`, what lists them under it:
/// `Graph::decoded`. Its response is the graph's, so `Graph::shown` reads it.
///
/// A decoder has one row until the chevron before its name opens it, and takes the place of the
/// wires it reads alone, which show under it then. Decoders that share wires stand as a tree under
/// them. A grip moves a decoder's rows as one (`Shown::rows_moved`).
///
/// An item chosen in a shelf that the window does not show whole comes into view in the same
/// frame, drawn in a second pass: the window keeps its span with the item in its middle, or fits
/// an item longer than it with a quarter of the item's length either side. It jumps there,
/// without easing. A click on a track selects what the plot already shows, and moves nothing; a
/// double click zooms to the item, as a shelf's Zoom to it does (`Graph::frame`).
pub struct DecodedGraph<'a> {
    graph: Graph<'a>,
    decode: &'a Decode,
    state: &'a mut DecodeState,
    shelf: Option<&'a mut ShelfState>,
    /// A decoder's name opens its settings.
    named: bool,
    painted: Option<&'a [String]>,
    cursors: Option<Range<i64>>,
}

impl<'a> DecodedGraph<'a> {
    /// With the foot under it and the shelf over that, as `state` has them, in the room `ui` has: for
    /// a view whose host draws no `Shelf` of its own. An open shelf covers the rows under it.
    pub fn shelf(mut self, state: &'a mut ShelfState) -> Self {
        self.shelf = Some(state);
        self.named = true;
        self
    }

    /// For a host that draws a `Shelf` after it: a decoder's name opens its settings, as it does
    /// with `shelf`.
    pub fn shelved(mut self) -> Self {
        self.named = true;
        self
    }

    /// Paints `channels` by who drives each part of the first analysis's items, in place of the
    /// channels the decode paints itself: each bound to a port that several drivers take turns
    /// on, of an analysis that reads the wire, as SWD's SWDIO, by its own analysis's items. None
    /// where `channels` is empty.
    pub fn painted(mut self, channels: &'a [String]) -> Self {
        self.painted = Some(channels);
        self
    }

    /// The host's cursors A and B on the axis, where it has both: a list can be of what lies between
    /// them.
    pub fn cursors(mut self, a: i64, b: i64) -> Self {
        self.cursors = (a != b).then(|| a.min(b)..a.max(b));
        self
    }
}

impl Decode {
    /// Feeds `viewer`'s persistence fold where its graph shows one that needs the decode
    /// (`Folding::feeds`), from the next step on, and stops feeding any other. A fold fed from a
    /// run of the decode before this one is asked again from its start (Q6): the walk it was fed
    /// from went with that run.
    fn feed_fold(&self, viewer: &Viewer, showing: bool) {
        if !showing {
            self.stop_feeding();
            return;
        }
        let folding = viewer.fold_shown();
        let (Some(want), Some(table)) = (folding.feeds.as_ref(), folding.table.as_ref()) else {
            self.stop_feeding();
            return;
        };
        let run = self.lock().run;
        let fold = self.shared.fold();
        let same = (fold.as_ref())
            .filter(|f| f.post.feed == want.feed)
            .map(|f| f.run == run);
        drop(fold);
        match same {
            Some(true) => {}
            Some(false) => {
                *self.shared.fold() = None;
                viewer.refold(want.feed);
            }
            None => {
                // The last feed's walk goes before the new feed is in place, so it can't take
                // the new one's.
                self.stop_feeding();
                let roles = (viewer.facts().roles.iter())
                    .map(|r| r.name.clone())
                    .collect();
                *self.shared.fold() = Some(Feeding {
                    feed: Feed::new(table, want.span.clone(), roles),
                    post: viewer.fold_post(want.feed),
                    run,
                    said: Fed::default(),
                    fresh: true,
                });
                #[cfg(test)]
                self.shared.feeds.fetch_add(1, Ordering::Relaxed);
                self.wake();
            }
        }
    }

    /// The feeds started so far.
    #[cfg(test)]
    pub(crate) fn feeds_started(&self) -> u64 {
        self.shared.feeds.load(Ordering::Relaxed)
    }

    /// Lets the fold's feed go, and the walk it started with it.
    fn stop_feeding(&self) {
        let fed = self.shared.fold().take();
        if fed.is_some()
            && let Phase::Running(r) = &mut self.lock().phase
        {
            r.drop_walk();
        }
    }
}

impl Widget for DecodedGraph<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let DecodedGraph {
            mut graph,
            decode,
            state,
            shelf,
            named,
            painted,
            cursors,
        } = self;
        // One asked for in a pass drawn again stands until the host has had a frame to take it.
        if ui.ctx().current_pass_index() == 0 {
            state.menu = None;
        }
        if let Some(window) = state.jump.take() {
            graph.state_mut().window = Window::At(window);
        }
        if let Some(item) = state.framing.take() {
            graph = graph.frame(item);
        }
        graph.lays_decoded(|| decode.lock().bound().map(|(r, _)| r.laid()));
        let persisting = graph.persisting();
        if persisting {
            graph = graph.fed();
        }
        let (viewer, palette) = graph.borrows();
        let names = graph.shown_names();
        let shape = graph.shaped();
        let mut lays = graph.take_lays();
        let graph = graph.with_lays(lays.as_deref_mut());
        let response = match shelf {
            None => tracked(ui, graph, decode, state, painted, named),
            Some(shelf) => {
                let room = shelf.room(ui.available_rect_before_wrap());
                // Its rows stay where they stood as a shelf opens over them.
                let above = UiBuilder::new().max_rect(room.above.union(room.shelf));
                let graph = |ui: &mut Ui| {
                    ui.shrink_clip_rect(room.above);
                    tracked(ui, graph, decode, state, painted, named)
                };
                let response = ui.scope_builder(above, graph).inner;
                if let Some(shown) = state.shown.clone() {
                    let cursors = cursors.or_else(|| shown.cursor_span.clone());
                    let shelf = Shelf::new(palette, shelf, viewer, &shown, response.id);
                    let shelf = match &shape {
                        Some(shape) => shelf.shaped(shape),
                        None => shelf,
                    };
                    let shelf = match lays {
                        Some(lays) => shelf.lays(lays),
                        None => shelf,
                    };
                    let asks = (shelf.decoded(decode, state).names(names))
                        .marked(cursors)
                        .show(ui, room);
                    state.jump = asks.window.or(asks.time).or(state.jump.take());
                }
                ui.advance_cursor_after_rect(room.shelf.union(room.foot));
                response
            }
        };
        dialog(ui, decode, state, palette, (viewer, names));
        decode.feed_fold(viewer, persisting);
        response
    }
}

/// The graph with the decode's rows among its own, their names opening their settings where `named`.
fn tracked(
    ui: &mut Ui,
    graph: Graph<'_>,
    decode: &Decode,
    state: &mut DecodeState,
    painted: Option<&[String]>,
    named: bool,
) -> Response {
    let persisting = graph.persisting();
    let (viewer, palette) = graph.borrows();
    let (cursors, all) = (graph.has_cursors(), graph.is_shaping());
    if graph.has_overview() {
        decode.find_errors();
    }
    let naming = Naming {
        named,
        folds: !all,
        grips: graph.has_grips(),
    };
    let (facts, names) = (viewer.facts(), graph.shown_names());
    let (traces, lanes, order) = graph.channels();
    let shows = Shows {
        traces,
        lanes,
        order,
    };
    let of = (&facts, names);
    let (painting, at) = listing(decode, of, &shows, all, painted, state);
    let listed = state.listed.clone();
    let graph = graph.erring(&state.errors.all, state.errors.searched);
    let response = add(ui, graph, &painting, listed.as_ref(), at);
    let Some(shown) = Graph::shown(&response).filter(|_| !persisting) else {
        return response;
    };
    let seek_x = start_seek(state, &shown);
    let (tb, length) = viewer.recording(|r| (r.timebase(), r.length()));
    let asked = asks(ui.ctx(), (viewer, decode), state, &shown);
    let g = decode.lock();
    if listed.as_ref().is_some_and(|l| l.run != g.run) {
        // Drawn again, or this frame would have none of their items.
        ui.ctx()
            .request_discard("the decoders were bound as the graph was drawn");
    }
    if let Phase::Running(r) = &g.phase
        && let Some(laid) = laid(listed.as_ref(), &shown, g.run)
    {
        let rows = Rows {
            r,
            shown: &shown,
            length,
            palette,
            tb,
            seek_x,
            response: &response,
        };
        let found = decoded_rows(ui, &rows, &laid, state);
        let of = Of {
            r,
            recipe: &g.recipe,
            facts: &facts,
            names,
        };
        let doing = (&mut state.open, &mut state.dialog, &mut state.wrong);
        rows::names(ui, palette, &of, &laid, &shown.window, naming, doing);
        // A row sets the pointer's shape for what lies under a cursor's line.
        if shown.on_cursor {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        let taken = g.shown.as_ref().is_some_and(|a| a.window == shown.window);
        let none = NO_ITEM[usize::from(cursors)];
        let said = go_on(r, state, &asked, taken, found, none);
        moved_on(ui.ctx(), response.id, state, said);
    }
    drop(g);
    if state.zoom.is_some() {
        decode.wake();
    }
    state.shown = Some(shown);
    response
}

/// Lets go of what was read of the analyses before a change once those it made are bound, and
/// finds what is selected among them: the shelf goes on showing it in the same frame.
fn rebound(g: &Inner, state: &mut DecodeState) {
    match &g.phase {
        Phase::Running(r) if g.rebinding => {
            // Another item selected meanwhile goes across in its place.
            if let Some(carried) = &mut state.rebound {
                *carried = carry(r, &state.chosen);
            }
        }
        Phase::Binding => {}
        phase => {
            let Some(carried) = state.rebound.take() else {
                return;
            };
            state.chosen.forget();
            if let (Phase::Running(r), Some(Reselect::Rebinding(name, id))) = (phase, &carried) {
                let k = (r.lanes.iter()).position(|l| r.host.name(l.id) == name);
                state.chosen.selected = k.map(|k| (k, *id));
            }
            if let Phase::Running(r) = phase {
                state.errors.move_to(r);
            }
            state.reselect = carried;
        }
    }
}

/// Asks `decode` for what `shown` shows, and for what is around the item selected.
fn asks(
    ctx: &egui::Context,
    (viewer, decode): (&Viewer, &Decode),
    state: &mut DecodeState,
    shown: &Shown,
) -> Asked {
    let tb = viewer.recording(|r| r.timebase());
    let asked = Asked {
        window: shown.window.clone(),
        width: shown.plot.end - shown.plot.start,
        per_second: tb.num() as f64 / tb.den() as f64,
    };
    decode.show(asked.window.clone(), asked.width, asked.per_second);
    decode.show_around(state.chosen.lacks(ctx, &asked.window), &asked);
    asked
}

/// Has the graph `id` say what a step or a seek has `said`, and drawn again in the same frame where
/// one of them has moved its window.
fn moved_on(ctx: &egui::Context, id: Id, state: &DecodeState, said: Option<String>) {
    if let Some(said) = said {
        graphs::say(ctx, id, &said, graphs::HINT_SHOWN);
    }
    if state.jump.is_some() {
        ctx.request_discard("a step or a click on a column moved the window");
        ctx.request_repaint();
    }
}

/// Lists the decode's rows in `state` as `shows` has the graph's, every decoder open where `all`:
/// what the graph draws from the decode, `painted` the channels a host paints instead, and what the
/// names read at.
fn listing(
    decode: &Decode,
    (facts, names): (&Facts, &[(usize, &str)]),
    shows: &Shows<'_>,
    all: bool,
    painted: Option<&[String]>,
    state: &mut DecodeState,
) -> (Painting, Option<Moment>) {
    let mut g = decode.lock();
    rebound(&g, state);
    if expected::settle(&mut g.phase, &state.expected) {
        decode.wake();
        decode.ctx.request_repaint();
    }
    match &g.phase {
        Phase::Running(r) => {
            let of = Of {
                r,
                recipe: &g.recipe,
                facts,
                names,
            };
            let mut now = rows::listed(&of, shows, (&state.open, all));
            now.run = g.run;
            if !g.rebinding {
                state.errors.take_in(r, g.run);
            }
            state.listed = Some(now);
            let painting = painting(r, facts, state.shown.as_ref(), painted);
            (painting, moment(r, state))
        }
        // The rows keep their places while the decoders are bound again.
        Phase::Binding => (Painting::default(), None),
        Phase::Refused(_) | Phase::Released => {
            state.listed = None;
            (Painting::default(), None)
        }
    }
}

/// Adds `graph` with what the decode has it draw: its `painting`, the rows `listed`, and what the
/// names read `at`.
fn add(
    ui: &mut Ui,
    graph: Graph<'_>,
    painting: &Painting,
    listed: Option<&Listed>,
    at: Option<Moment>,
) -> Response {
    let paints: Vec<DecodedPaint<'_>> = (painting.sets.iter())
        .map(|set| DecodedPaint {
            paints: &set.paints,
            channels: &set.channels,
            roles: &set.roles,
            provisional: set.provisional,
            counted: set.counted,
        })
        .collect();
    let folded = |c: &usize| (listed.iter()).any(|l| l.listing.folded.contains(c));
    let (_, lanes, _) = graph.channels();
    let lanes: Vec<usize> = lanes.iter().copied().filter(|c| !folded(c)).collect();
    let mut graph = (graph.names_column(true).decoded_paint(&paints)).cited(&painting.cited);
    if let Some(l) = listed {
        graph = graph.listed(&l.listing, &lanes, &painting.keyed, at);
    }
    if painting.tracked {
        graph = graph.items_on_enter();
    }
    ui.add(graph)
}

/// The rows `listed`, where the graph `shown` laid them; none where the decode, in its run `run`,
/// was bound again since they were listed, and the next pass draws in them.
fn laid<'a>(listed: Option<&'a Listed>, shown: &'a Shown, run: u64) -> Option<Laid<'a>> {
    let listed = listed.filter(|l| l.run == run)?;
    let held = shown.held.as_ref()?;
    let plot = Rect::from_x_y_ranges(shown.plot.start..=shown.plot.end, held.clip.y_range());
    Some(Laid {
        listed,
        held,
        plot: held.clip.intersect(plot),
    })
}

/// What the names read at while the pointer is on no row: the item selected.
fn moment(r: &Running, state: &DecodeState) -> Option<Moment> {
    let at = state.chosen.selected?;
    let window = &state.shown.as_ref()?.window;
    let item = selected_item(r, &state.chosen, window, at)?;
    Some(rows::moment(r, at.0, item, r.recording.timebase()))
}

/// What the rows draw under the seek's tick: the topmost decoder's item, and the first column that
/// counts its items there, each with its lane.
#[derive(Clone, Copy, Default)]
struct Found {
    item: Option<(usize, ItemId)>,
    column: Option<(usize, i64)>,
}

/// Each analysis's items in its rows at `laid`.
fn decoded_rows(ui: &mut Ui, rows: &Rows<'_>, laid: &Laid<'_>, state: &mut DecodeState) -> Found {
    let r = rows.r;
    state
        .kept
        .retain(|id, _| r.lanes.iter().any(|l| l.id == *id));
    state.chosen.row = state.chosen.selected.and_then(|(k, id)| {
        let schema = &r.lanes.get(k)?.schema;
        laid.row_of(schema, k, id.kind)
    });
    let mut found = Found::default();
    let mut shapes = Vec::new();
    for k in r.stack_order() {
        match decoder_rows(ui, rows, laid, k, state, &mut shapes) {
            Some(Under::Item(id)) => _ = found.item.get_or_insert((k, id)),
            Some(Under::Counted(at)) => _ = found.column.get_or_insert((k, at)),
            None => {}
        }
    }
    laid.paint(ui, laid.held.plots, shapes);
    found
}

/// Takes what the reader has under way as far as this frame lets it: Enter's seek, of which the
/// tracks have `found` what they draw under its tick; a selection held across a change; a step past
/// the window; and the zoom in on a column. `taken` where the worker has taken in the window shown,
/// `asked`. What the plot then says, `none` where the seek ends finding no item.
fn go_on(
    r: &Running,
    state: &mut DecodeState,
    asked: &Asked,
    taken: bool,
    found: Found,
    none: &str,
) -> Option<String> {
    let window = &asked.window;
    // Until the worker has decoded the window shown, an item may yet come.
    let settled = taken && (0..r.lanes.len()).all(|k| !r.deriving(k, window));
    let vain = resolve_seek(state, window, found, settled).then(|| none.to_owned());
    reselect(r, state, window, settled);
    let said = stepped(r, state, asked, settled);
    if let Some(z) = state.zoom.take() {
        state.zoom = zoomed(r, z, asked, taken, &mut state.jump);
    }
    said.or(vain)
}

/// What `tracked`'s graph draws from the decode (`painting`).
#[derive(Default)]
struct Painting {
    /// The decode has decoders.
    tracked: bool,
    cited: Vec<CitedMarker>,
    sets: Vec<PaintSet>,
    /// The channels painted, by their places in the recording, each with its roles.
    keyed: Vec<(usize, Vec<annotations::Role>)>,
}

/// An analysis's paint, the channels it paints and its roles, and whether it is provisional, or
/// its items only counted.
struct PaintSet {
    paints: Vec<Driven>,
    channels: Vec<String>,
    roles: Vec<annotations::Role>,
    provisional: bool,
    counted: bool,
}

/// What the graph draws from the decode `r`, read under its lock: whether it has decoders, the
/// markers it resolves from decoded items, and each analysis's paint on `shown`, what the graph
/// drew last frame.
fn painting(
    r: &Running,
    facts: &Facts,
    shown: Option<&Shown>,
    painted: Option<&[String]>,
) -> Painting {
    // Both in sidecar order, one an alias.
    let markers = r.cited_markers().into_iter();
    let mut painting = Painting {
        tracked: !r.lanes.is_empty(),
        cited: markers.zip(r.aliased()).map(cited_marker).collect(),
        ..Painting::default()
    };
    // Who paints which channels: the host's from the first analysis, else each analysis the
    // decode paints with, on the channels it paints.
    let mut by: Vec<(usize, Vec<String>)> = vec![];
    match painted {
        Some(on) if !r.lanes.is_empty() => by.push((0, on.to_vec())),
        Some(_) => {}
        None => {
            for (c, k) in r.painted() {
                match by.iter_mut().find(|(a, _)| *a == k) {
                    Some((_, on)) => on.push(c),
                    None => by.push((k, vec![c])),
                }
            }
        }
    }
    // Each one's paint on the window drawn last frame. A set naming no channel would paint
    // every one.
    for (k, on) in by.into_iter().filter(|(_, on)| !on.is_empty()) {
        let lane = &r.lanes[k];
        let roles = decoder_roles(&lane.schema);
        let places = (on.iter()).filter_map(|c| facts.channels.iter().position(|i| i.name == *c));
        (painting.keyed).extend(places.map(|c| (c, roles.clone())));
        let Some(s) = shown else { continue };
        let (src, width) = (r.source(k, &s.window), s.plot.end - s.plot.start);
        painting.sets.push(PaintSet {
            paints: driver_paints(
                &lane.schema,
                src.items,
                src.density,
                &lane.map,
                &s.window,
                width,
            ),
            channels: on,
            roles,
            provisional: src.provisional,
            counted: src.counted(&s.window, width),
        });
    }
    painting
}

/// The seek Enter on the plot starts at `shown.entered`, which the reader moving the window, other
/// than by the seek's own zoom, ends. Where its tick sits on the plot, in points.
fn start_seek(state: &mut DecodeState, shown: &Shown) -> Option<f32> {
    if let Some(tick) = shown.entered {
        let seen = shown.window.clone();
        state.seek = Some(Seek {
            tick,
            fresh: true,
            seen,
        });
    }
    if (state.seek.as_ref()).is_some_and(|s| state.zoom.is_none() && s.seen != shown.window) {
        state.seek = None;
    }
    let w = &shown.window;
    state.seek.as_ref().map(|s| {
        let per = (w.end - w.start) as f64 / f64::from(shown.plot.end - shown.plot.start);
        shown.plot.start + ((s.tick - w.start) as f64 / per) as f32
    })
}

/// The selected item, by its analysis's id, to find at its place once the analyses are bound
/// afresh.
fn carry(r: &Running, chosen: &Chosen) -> Option<Reselect> {
    let (k, id) = chosen.selected?;
    let lane = r.lanes.get(k)?;
    Some(Reselect::Rebinding(r.host.name(lane.id).to_owned(), id))
}

/// The selection across a change of the analyses, as the web view's `#reselect` keeps it. Bound
/// afresh, it goes to the place of the analysis of its id, or is let go where none is bound. Then
/// it is kept while its lane decodes again, until the decode has settled on the window `window`
/// holding the item's anchor, and the lane has decoded past it. Where the item isn't there then,
/// nothing is selected, and the shelf says the change left none (`Chosen::gone`).
fn reselect(r: &Running, state: &mut DecodeState, window: &Range<i64>, settled: bool) {
    let Some(kept) = state.reselect.take() else {
        return;
    };
    let (k, id) = match kept {
        Reselect::Rebinding(name, id) => {
            let Some(k) = (0..r.lanes.len()).find(|&k| r.host.name(r.lanes[k].id) == name) else {
                return;
            };
            state.chosen.selected.get_or_insert((k, id));
            (k, id)
        }
        Reselect::Decoding(k, id) => (k, id),
    };
    // Another item selected meanwhile ends it.
    if state.chosen.selected != Some((k, id)) {
        return;
    }
    let Some(lane) = r.lanes.get(k) else {
        return;
    };
    let src = r.source(k, window);
    let at = lane.map.axis(id.anchor);
    let held = at.is_some_and(|at| window.contains(&at));
    let decoded =
        settled && !(r.keeps(k) || src.provisional || src.to_counts) && src.settled > id.anchor;
    if !(held && decoded) {
        state.reselect = Some(Reselect::Decoding(k, id));
    } else if !src.store.items().contains_key(&id) {
        state.chosen.selected = None;
        state.chosen.gone = true;
    }
}

/// Whether a step may look past the window from item `at`, selected, which starts at `start` in
/// its analysis's ticks, previous then next: its row's counts say one may lie that way
/// (`Running::row_beyond`), and no look that way from it has found none.
fn beyond(r: &Running, state: &DecodeState, at: (usize, ItemId), start: i64) -> [bool; 2] {
    let (before, after) = r.row_beyond(at.0, at.1.kind, start);
    let vain = (state.vain.filter(|(v, _)| *v == at)).map_or([false; 2], |(_, ways)| ways);
    [before && !vain[0], after && !vain[1]]
}

/// The selected item `at` as `window` holds it, else as one last did (`Chosen::kept`).
fn selected_item<'a>(
    r: &'a Running,
    chosen: &'a Chosen,
    window: &Range<i64>,
    at @ (k, id): (usize, ItemId),
) -> Option<&'a Item> {
    r.lanes.get(k)?;
    r.item_in(k, window, &id).or_else(|| chosen.kept(at))
}

/// What an item of a row that holds `kind` is called: by its kind, where the row has no other.
fn called(schema: &Schema, kind: &KindDecl) -> String {
    let alone = schema.kinds.iter().filter(|k| k.row == kind.row).count() == 1;
    if alone { &kind.name } else { "item" }.to_string()
}

/// The items of its row before and after item `at` among those `window` holds, where it holds
/// `at` too: past its ends, others may lie between.
fn neighbours(
    r: &Running,
    chosen: &Chosen,
    window: &Range<i64>,
    at @ (k, id): (usize, ItemId),
) -> [Option<ItemId>; 2] {
    if !r.source(k, window).store.items().contains_key(&id) {
        return [None; 2];
    }
    let (previous, next) = chosen.neighbours(&r.lanes[k].schema, at);
    [previous, next]
}

/// Whether a step can go that way from item `at`, selected, which starts at `start` in its
/// analysis's ticks, previous then next, with `window` drawn.
fn steps(
    r: &Running,
    state: &DecodeState,
    window: &Range<i64>,
    (at, start): ((usize, ItemId), i64),
) -> [bool; 2] {
    let near = neighbours(r, &state.chosen, window, at);
    let beyond = beyond(r, state, at, start);
    [0, 1].map(|way| near[way].is_some() || beyond[way])
}

/// `Decode::can_step` on the decode `r`.
fn can_step_with(r: &Running, state: &DecodeState, step: Step) -> bool {
    let (Some(shown), Some(at)) = (&state.shown, state.chosen.selected) else {
        return false;
    };
    selected_item(r, &state.chosen, &shown.window, at)
        .is_some_and(|item| steps(r, state, &shown.window, (at, item.start))[step.index()])
}

/// Selects item `at`, a step's, as the web view's `select` with `move` does.
fn stepped_to(state: &mut DecodeState, at: (usize, ItemId)) {
    state.picked = true;
    state.chosen.selected = Some(at);
    state.chosen.lit = None;
}

/// `Decode::step` on the decode `r`: the neighbour the window holds, brought into view, else a look
/// past the window, which `stepped` takes on frame by frame.
fn step_with(r: &Running, state: &mut DecodeState, step: Step) {
    let (Some(window), Some(at)) = (
        state.shown.as_ref().map(|s| &s.window),
        state.chosen.selected,
    ) else {
        return;
    };
    if (state.stepping.as_ref()).is_some_and(|s| s.item == at) {
        return;
    }
    state.stepping = None;
    let Some(item) = selected_item(r, &state.chosen, window, at) else {
        return;
    };
    let start = item.start;
    let (k, id) = at;
    let lane = &r.lanes[k];
    if let Some(near) = neighbours(r, &state.chosen, window, at)[step.index()] {
        let items = r.source(k, window).store.items();
        let to = (items.get(&near)).and_then(|i| bring(window, on_axis(&lane.map, i.start, i.end)));
        stepped_to(state, (k, near));
        state.jump = to.or(state.jump.take());
        return;
    }
    let Some(kind) = lane.schema.kind(id.kind) else {
        return;
    };
    if !beyond(r, state, at, start)[step.index()] {
        return;
    }
    let from = (window.start as f64, window.end as f64);
    let length = r.recording.length() as f64;
    let selected = lane.map.axis_saturating(start) as f64;
    let mut plan = Planner::new(step, from, length, selected);
    let ask = plan.begin();
    state.stepping = Some(Stepping {
        plan,
        ask,
        step,
        item: at,
        called: called(&lane.schema, kind),
        from: window.clone(),
        seen: window.clone(),
    });
}

/// A step past the window (`Decode::step`) taken on as far as this frame lets it, `asked` the
/// window drawn and the decode `settled` on it. Another window drawn than the one the step set, as
/// the reader moving it or a host setting one gives, or another item selected, ends it where it
/// is, nothing said. Where it ends finding none, what the plot says.
fn stepped(r: &Running, state: &mut DecodeState, asked: &Asked, settled: bool) -> Option<String> {
    if (state.vain).is_some_and(|(at, _)| state.chosen.selected != Some(at)) {
        state.vain = None;
    }
    let mut s = state.stepping.take()?;
    let (k, id) = s.item;
    let window = &asked.window;
    if state.chosen.selected != Some(s.item) || *window != s.seen || k >= r.lanes.len() {
        return None;
    }
    let map = r.lanes[k].map;
    let schema = &r.lanes[k].schema;
    let row = |id: ItemId| schema.kind(id.kind).map(|kind| kind.row);
    // The window's items of the row, as the last `List` read them.
    let mut listed: Vec<(ItemId, Range<i64>)> = vec![];
    loop {
        s.ask = match s.ask {
            Ask::Show(..) if !settled => break,
            Ask::Show(..) => (s.plan).shown(r.source(k, window).counted(window, asked.width)),
            Ask::Stretch(at) => {
                let next = s.step == Step::Next;
                let (stretch, whole) = r.row_stretch(k, id.kind, at.round() as i64, next);
                let stretch = stretch.map(|r| (r.start as f64, r.end as f64));
                s.plan.stretched(Some(Counted { stretch, whole }))
            }
            Ask::List => {
                let items = r.source(k, window).store.items().values();
                listed = (items.filter(|i| row(i.id) == row(id)))
                    .map(|i| (i.id, on_axis(&map, i.start, i.end)))
                    .collect();
                let rows: Vec<_> = (listed.iter())
                    .map(|(_, w)| (w.start as f64, w.end as f64))
                    .collect();
                s.plan.listed(&rows)
            }
            Ask::Found(i, start, _) => {
                let (found, span) = listed.get(i)?.clone();
                let start = start.round() as i64;
                let centred = start..start.saturating_add(s.from.end - s.from.start);
                state.jump = Some(bring(&centred, span).unwrap_or(centred));
                stepped_to(state, (k, found));
                return None;
            }
            Ask::NotFound(..) => {
                if *window != s.from {
                    state.jump = Some(s.from.clone());
                }
                let way = s.step.index();
                match &mut state.vain {
                    Some((at, ways)) if *at == s.item => ways[way] = true,
                    vain => *vain = Some((s.item, [way == 0, way == 1])),
                }
                return Some(format!(
                    "No {} {} found past this one",
                    s.step.word(),
                    s.called
                ));
            }
        };
        // A window set out to whole ticks, at least one wide, as `Window::At` draws it.
        if let Ask::Show(start, end) = s.ask {
            let start = start.floor() as i64;
            let to = start..(end.ceil() as i64).max(start.saturating_add(1));
            state.jump = Some(to.clone());
            s.seen = to;
            break;
        }
    }
    state.stepping = Some(s);
    None
}

/// What each decoder's rows read that the frame fixes: the decode, the window drawn, how long the
/// recording is by now, the palette and the recording's timebase; where the seek's tick sits on the
/// plot; and the plot's response.
#[derive(Clone, Copy)]
struct Rows<'f> {
    r: &'f Running,
    shown: &'f Shown,
    length: i64,
    palette: &'f Palette,
    tb: Ratio,
    seek_x: Option<f32>,
    response: &'f Response,
}

/// What analysis `k` draws in its rows at `laid`, onto `shapes`: what a click, a double click or a
/// column's zoom on it asks of `state`. What it finds under the seek's tick.
fn decoder_rows(
    ui: &mut Ui,
    rows: &Rows<'_>,
    laid: &Laid<'_>,
    k: usize,
    state: &mut DecodeState,
    shapes: &mut Vec<Shape>,
) -> Option<Under> {
    let Rows {
        r,
        shown,
        length,
        palette,
        tb,
        seek_x,
        response,
    } = *rows;
    let (lane, id) = (&r.lanes[k], r.host.name(r.lanes[k].id));
    let src = r.source(k, &shown.window);
    let settled =
        read_to(r, length).map_or(src.settled, |to| src.settled.min(lane.map.first_at(to)));
    let selected = (state.chosen.selected)
        .filter(|(s, _)| *s == k)
        .map(|(_, id)| id);
    let wrong = state.wrong.of(r, k, src.store);
    let is_error = |item: &Item| r.is_error(k, src.items, item);
    let track = Track::new(
        shown,
        &lane.name,
        &lane.schema,
        src.items,
        src.density,
        &lane.labels,
        palette,
        lane.map,
    )
    .settled(settled)
    .lost(src.lost)
    .stopped(src.stopped.map(|s| (s.at, r.stop_tip(k, s))))
    .parts(lane.reads.is_none())
    .provisional(src.provisional)
    .summaries((r.summaries_drawn(k)).map(|(s, reach)| (s.items(), reach)))
    .to_counts(src.to_counts)
    .wrong(Some(wrong))
    .errs(&is_error)
    .errors(state.errors.lanes.get(k).map_or(&[], Vec::as_slice))
    .selected(selected)
    .lit(state.chosen.lit)
    .timebase(tb)
    .kept(state.kept.entry(lane.id).or_default())
    .under(seek_x);
    let t = laid.respond(ui, k, id)?;
    let places = laid.places(&lane.schema, k);
    let (drawn, said) = track.draw(ui, laid.plot, &places, &t);
    shapes.extend(drawn);
    let t = match said {
        Some(said) => t.on_hover_text_at_pointer(said),
        None => t,
    };
    // The rows are the plot's, as in the web view: a click there gives it the keys.
    if t.clicked() {
        response.request_focus();
    }
    pressed(ui, r, k, (&shown.window, &t), state);
    Track::found(&t)
}

/// What the reader did over the rows of analysis `k`, in `t`, with `window` shown: an item clicked
/// is selected, a double click on one zooms to it, a right click has its menu, and a click on a
/// column that counts items zooms in on it.
fn pressed(
    ui: &Ui,
    r: &Running,
    k: usize,
    (window, t): (&Range<i64>, &Response),
    state: &mut DecodeState,
) {
    let lane = &r.lanes[k];
    let held = |id: ItemId| {
        let summaries = r.summaries_drawn(k).map(|(s, _)| s.items());
        [Some(r.source(k, window).items), summaries]
            .into_iter()
            .flatten()
            .find_map(|items| Some((items, items.get(&id)?)))
    };
    if let Some(id) = Track::clicked(t) {
        state.chosen.selected = Some((k, id));
        state.picked |= !t.secondary_clicked();
        state.menu = (t.interact_pointer_pos().filter(|_| t.secondary_clicked()))
            .zip(held(id))
            .and_then(|(at, (items, item))| {
                let faults = Fault::all(r, k, items, item);
                let error = Fault::common(r, k, &faults);
                let label = present::label(&lane.schema, &lane.labels, items, item);
                let item = told(r, (k, id), label, item.start, item.recorded_end())?;
                let error = error.and_then(|of| Expected::named(r, &of));
                Some(ItemMenu { at, item, error })
            });
    }
    // A double click zooms to the item it selected, as Zoom to it does.
    if let Some((_, item)) = Track::double_clicked(t).and_then(held) {
        state.framing = Some(on_axis(&lane.map, item.start, item.end));
        ui.ctx()
            .request_discard("a double click zoomed to a decoded item");
    }
    if let Some(at) = Track::zoomed(t) {
        state.zoom = Some(Zoom {
            lane: k,
            at,
            left: ZOOM_ROUNDS,
            shown: Some(window.clone()),
        });
    }
}

/// Enter selects the topmost item under its tick, as `found`. Where a crowded track counts items
/// there, it zooms in on them first, as a click on the column does, and selects once one
/// is drawn there. Until the decode has `settled` on `window`, the window shown, an item may yet
/// come. Whether the seek ends finding none, which the plot says.
fn resolve_seek(
    state: &mut DecodeState,
    window: &Range<i64>,
    Found { item, column }: Found,
    settled: bool,
) -> bool {
    if let Some(mut seek) = state.seek.take() {
        seek.seen = window.clone();
        match (item, column) {
            (Some(found), _) => {
                state.chosen.selected = Some(found);
                state.picked = true;
                state.zoom = None;
            }
            (None, _) if state.zoom.is_some() || !settled => state.seek = Some(seek),
            (None, Some((lane, at))) if seek.fresh => {
                let shown = Some(window.clone());
                state.zoom = Some(Zoom {
                    lane,
                    at,
                    left: ZOOM_ROUNDS,
                    shown,
                });
                state.seek = Some(Seek {
                    fresh: false,
                    ..seek
                });
            }
            (None, _) => return true,
        }
    }
    false
}

/// A step of `z` over the window the graph shows, `asked`: once the worker has `taken` it and lane
/// `z.lane`'s chain has drawn it, the next window where its track still counts its items there, set
/// in `jump`; what is left of `z`, none once it is done or the reader has moved on. While finding
/// that window takes a read, the worker makes it.
fn zoomed(
    r: &Running,
    mut z: Zoom,
    asked: &Asked,
    taken: bool,
    jump: &mut Option<Range<i64>>,
) -> Option<Zoom> {
    let window = &asked.window;
    match &z.shown {
        None => z.shown = Some(window.clone()),
        Some(w) if w != window => return None,
        Some(_) => {}
    }
    if !taken || r.deriving(z.lane, window) {
        return Some(z);
    }
    let src = r.source(z.lane, window);
    if !src.counted(window, asked.width) || z.left == 0 {
        return None;
    }
    let Some(to) = r.apart_window(z.lane, z.at, asked) else {
        return Some(z);
    };
    if to == *window {
        return None;
    }
    *jump = Some(to);
    z.left -= 1;
    z.shown = None;
    Some(z)
}

/// Where what `r` decodes ends, of a recording that is `length` long by now: None where that is all
/// of it. One that grows does so while its analyses are decoded (`Decode::again`).
fn read_to(r: &Running, length: i64) -> Option<i64> {
    Some(r.recording.length()).filter(|&to| to < length)
}

/// What there is around the selected item for a shelf.
#[derive(Default)]
pub(crate) struct Around {
    /// The item itself where it is a summary with a length, a session, say: its kind's name, and its
    /// span on the axis.
    pub session: Option<(String, Range<i64>)>,
    /// Whether a step can go to the previous, then to the next.
    pub steps: [bool; 2],
    /// What an item of its row is called.
    pub called: String,
}

/// What a shelf asks of the view, done as the graph next draws.
impl DecodeState {
    pub(crate) fn around(&self, r: &Running, window: &Range<i64>) -> Around {
        let item = self
            .chosen
            .selected
            .and_then(|at| Some((at, selected_item(r, &self.chosen, window, at)?)));
        let Some((at @ (k, id), item)) = item else {
            return Around::default();
        };
        let lane = &r.lanes[k];
        let summary = lane.schema.kind(id.kind).filter(|k| k.summary);
        let span = item
            .recorded_end()
            .map(|end| on_axis(&lane.map, item.start, Some(end)));
        Around {
            session: (summary.zip(span))
                .filter(|(_, span)| span.end > span.start)
                .map(|(kind, span)| (kind.name.to_string(), span)),
            steps: steps(r, self, window, (at, item.start)),
            called: (lane.schema.kind(id.kind)).map_or(String::new(), |k| called(&lane.schema, k)),
        }
    }

    /// Opens the decoder dialog on the analysis of this `id`, for the control `opener`.
    pub(crate) fn set_up(&mut self, id: &str, opener: Id) {
        self.dialog.edit(id, opener);
    }

    pub(crate) fn step_on(&mut self, r: &Running, step: Step) {
        step_with(r, self, step);
    }

    /// Zooms to the selected item, as the graph frames it (`Graph::frame`).
    pub(crate) fn frame_selected(&mut self, r: &Running, window: &Range<i64>) {
        let Some(at) = self.chosen.selected else {
            return;
        };
        if let Some(item) = selected_item(r, &self.chosen, window, at) {
            self.framing = Some(on_axis(&r.lanes[at.0].map, item.start, item.end));
        }
    }

    /// The selected item as text, and the name a file of it takes: its heading, its times, its
    /// citation, its fields and what it links to. None until a shelf has shown it.
    pub fn item_text(&self) -> Option<Export> {
        let kept = self.chosen.shown()?;
        let is = self.chosen.selected == Some(kept.at);
        let id = kept.sel.citation.split('/').next()?;
        is.then(|| Export {
            filename: format!("{id}-item.txt"),
            text: kept.sel.as_text(),
        })
    }

    /// Zooms to the selected item.
    pub fn frame_item(&mut self) {
        self.framing = self.chosen.shown().map(|kept| kept.about.at.clone());
    }

    pub(crate) fn zoom_to(&mut self, item: Range<i64>) {
        self.framing = Some(item);
    }

    pub(crate) fn jump_to(&mut self, window: Range<i64>) {
        self.jump = Some(window);
    }

    /// Asks for the menu of an item, by its words and its ends, at `at` (`take_menu`).
    pub(crate) fn ask_menu(&mut self, r: &Running, at: Pos2, item: (usize, ItemId), of: Told) {
        let error = Fault::common(r, item.0, &of.faults);
        let error = error.and_then(|of| Expected::named(r, &of));
        let item = told(r, item, of.says, of.start, of.end);
        self.menu = item.map(|item| ItemMenu { at, item, error });
    }
}

/// Where item `id` of lane `k`, which a link in a shelf names, lies on the axis: the window or the
/// list may hold it, else its id says where it is.
pub(crate) fn place(
    r: &Running,
    window: &Range<i64>,
    (k, id): (usize, ItemId),
) -> Option<Range<i64>> {
    let lane = r.lanes.get(k)?;
    let item = (r.source(k, window).store.items().get(&id))
        .or_else(|| r.listed_store(k)?.items().get(&id))
        .map(|i| (i.start, i.end));
    let (start, end) = item.unwrap_or((id.anchor, None));
    Some(on_axis(&lane.map, start, end))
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

/// The decoder dialog where open, its channels under the names the graph shows them under,
/// `names` on `viewer`'s channels; then what it, a track's name or the host's menu asked of the
/// decode this frame: the recording's tables in place of the reader's analyses or the reader's
/// back, a change from the dialog, or a move or a removal.
fn dialog(
    ui: &mut Ui,
    decode: &Decode,
    state: &mut DecodeState,
    palette: &Palette,
    (viewer, names): (&Viewer, &[(usize, &str)]),
) {
    let mut g = decode.lock();
    // A change waits for the one that is being bound.
    if g.rebinding {
        return;
    }
    let Inner {
        phase,
        recipe,
        recorded,
        mine,
        refused,
        ..
    } = &mut *g;
    let Phase::Running(r) = phase else {
        return;
    };
    let registry = &*decode.registry();
    let mut change = None;
    state.dialog.refocus(ui.ctx());
    if state.dialog.is_open() {
        let channels = viewer.facts().channels;
        let shown: Vec<(&str, &str)> = (names.iter())
            .filter_map(|&(c, n)| Some((channels.get(c)?.name.as_str(), n)))
            .collect();
        let configured = (r.lanes.iter().enumerate())
            .map(|(k, l)| {
                let id = r.host.name(l.id);
                let inputs =
                    (recipe.analyses.iter().find(|a| a.id == id)).map_or(&[][..], |a| &a.inputs);
                Configured {
                    id,
                    inputs,
                    label: &l.name,
                    definition: r.host.definition(l.id),
                    bound: r.host.settings(l.id),
                    reads: l.reads,
                    pass: r.pass_says(k),
                    items: r.items(k),
                    record: r.recorded(k),
                    record_said: r.recorded_plainly(k),
                    why_none: why_none_shown(inputs, &r.channels, &shown, |c| r.edges_of(c)),
                    recorded: r.settings_in_bound(k, recorded).unwrap_or_default(),
                }
            })
            .collect();
        let stack = Stack {
            analyses: configured,
            registry,
            channels: &r.channels,
            shown: &shown,
            refused: refused.as_deref(),
            cited: r.cited_lines(),
            running: r,
            recipe,
        };
        change = Dialog::new(palette, &mut state.dialog).show(ui, &stack);
    }
    let change = change.or_else(|| state.dialog.change.take());
    if change.is_none() && state.dialog.switch.is_none() {
        return;
    }
    let carried = carry(r, &state.chosen);
    if let Some(on) = state.dialog.switch.take()
        && let recorded = on.then_some(&*recorded)
        && let Some((afresh, made)) = switched(r, (recipe, mine), recorded, refused, registry)
    {
        drop(g);
        decode.changed(state, afresh, carried, made);
        return;
    }
    let Some(change) = change else {
        return;
    };
    let change = match change {
        Change::Add(added) => match tab_added(recipe, r.generators(), &added, registry) {
            Ok(rest) => Change::Add(rest),
            Err(why) => {
                *refused = Some(why);
                drop(g);
                ui.ctx().request_repaint();
                return;
            }
        },
        other => other,
    };
    let unchanged = r.unchanged(&change);
    let rebound = r.apply(change, recipe, refused, registry);
    let made = refused.is_none() && !unchanged;
    // A change of the reader's own lets go of what "Use the recording's settings" kept.
    if made {
        *mine = None;
        // Until the worker takes the window again, the pass alone says how far a lane has decoded,
        // and holds none of its items.
        g.shown = None;
    }
    drop(g);
    decode.changed(state, rebound, carried, made);
}

impl Decode {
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
}

impl Decode {
    /// "Add decoder…", then "Use the recording's settings", or "Use my settings" while the
    /// recording's tables stand in for the reader's analyses: items for a menu the host owns, as a
    /// page's view has them in its toolbar's ⋯ menu. A host must place them, or call
    /// `DecodeState::add_decoder` from a control of its own, for nothing else adds a decoder;
    /// `state` is the decode view's. "Add decoder…" calls `add_decoder`.
    /// "Use the recording's settings" is offered where the reader's analyses differ from the
    /// recording's tables, their order included; a recording without tables has none to go back
    /// to. Each takes effect as the decode view next draws.
    pub fn menu(&self, ui: &mut Ui, state: &mut DecodeState) {
        let Some(settings) = self.settings() else {
            ui.add_enabled(false, Button::new("Add decoder…"));
            return;
        };
        // What had the focus outside the menu as it opened: kept while the menu shows.
        let opener = state.opener(ui);
        state.dialog.menu = Some((ui.ctx().cumulative_pass_nr(), opener));
        if menu_item(ui, true, Button::new("Add decoder…")) {
            state.add_decoder(ui);
        }
        if menu_item(ui, settings.can_switch, Button::new(settings.switch)) {
            self.switch_settings(state);
        }
    }

    /// Whose settings the decoders have, for a control of the host's own that switches between
    /// them as `menu`'s does. None while nothing is bound.
    pub fn settings(&self) -> Option<Settings> {
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return None;
        };
        let theirs = || !g.recorded.analyses.is_empty() && r.recipe_differs(&g.recorded, &g.recipe);
        Some(match g.mine.is_some() {
            true => Settings {
                switch: "Use my settings",
                can_switch: true,
            },
            false => Settings {
                switch: "Use the recording's settings",
                can_switch: theirs(),
            },
        })
    }

    /// Puts the recording's settings in place of the reader's, or the reader's back, as the decode
    /// view next draws.
    pub fn switch_settings(&self, state: &mut DecodeState) {
        let mine = self.lock().mine.is_some();
        state.dialog.switch = Some(!mine);
        self.ctx.request_repaint();
    }

    /// The analyses bound, in the order of their tracks, for a list of the host's own: none until
    /// they are.
    pub fn analyses(&self) -> Vec<Bound> {
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return Vec::new();
        };
        let bound = |k: usize| {
            let lane = &r.lanes[k];
            let id = r.host.name(lane.id);
            let analysis = g.recipe.analyses.iter().find(|a| a.id == id);
            let inputs = analysis.map_or(&[][..], |a| &a.inputs);
            Bound {
                id: id.to_owned(),
                name: lane.name.clone(),
                channels: (inputs.iter())
                    .filter_map(|(_, input)| match input {
                        Input::Channel(name) => Some(name.clone()),
                        Input::Analysis(_) => None,
                    })
                    .collect(),
                on: lane.reads.map(|j| r.lanes[j].name.clone()),
            }
        };
        r.stack_order().into_iter().map(bound).collect()
    }
}

/// Whose settings the decoders have (`Decode::settings`): what a control that switches them says,
/// and whether there are others to switch to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Settings {
    pub switch: &'static str,
    pub can_switch: bool,
}

/// An analysis of the decode (`Decode::analyses`): the channels it reads, by the recording's names,
/// or the name of the analysis whose items it reads.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Bound {
    pub id: String,
    pub name: String,
    pub channels: Vec<String>,
    pub on: Option<String>,
}

/// An alias as the graph's lane of notes draws it: what `aliased` gives, and the hover `marker`'s
/// words and state make.
fn cited_marker((marker, aliased): (Marker, Aliased)) -> CitedMarker {
    CitedMarker {
        annotation: aliased.annotation,
        anchor: aliased.anchor,
        arrival: marker.arrival,
        look: match aliased.look {
            Look::Current => CitedLook::Current,
            Look::Pending => CitedLook::Pending,
            Look::Missing => CitedLook::Missing,
        },
        hover: marker.hover,
    }
}
