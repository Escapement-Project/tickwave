//! A decode view's analyses on a worker thread, and the widget that draws them. `Decode` binds a
//! recipe over a recording, as `present`'s `decoding::Running` holds it, and runs its host on a
//! thread of its own, which makes every read with nothing locked, so a frame waits for none of
//! them. `Graph::decoded` draws the analyses under a graph, and the decoder dialog changes them,
//! opened from a track's name or the host's menu (`Decode::menu`): a setting changed decodes the
//! analysis's chain again, a decoder added joins the host, and one removed binds the recipe again
//! without it. A track's name also moves its analysis among its siblings, which decodes nothing
//! again. A span the panel's List asks for is decoded on the same worker, in a chain of its own
//! (`Running::list_span`).

mod seek;

use crate::cursors;
use crate::dialog::{Configured, Dialog, DialogState, Stack};
use crate::draw::DecodedPaint;
use crate::graph::{self as graphs, EASE, Graph, Shown};
use crate::grip;
use crate::keyboard;
use crate::keys::{self, KEYS};
use crate::layout::View;
use crate::notes::{CitedLook, CitedMarker};
use crate::palette::Palette;
use crate::panel::{Analysis as PanelAnalysis, Panel, PanelState, Seat, Sought, Spans, menu_item};
use crate::state::{Step, Window};
use crate::track::{self, Track, Under, decoder_roles, driver_paints, track_height};
use crate::viewer::{Fed, FoldPost, REPLACED, RETRY, Viewer, replaced_under};
use egui::emath::TSTransform;
use egui::layers::{GraphicLayers, ShapeIdx};
use egui::{
    Button, CursorIcon, EventFilter, Id, Key, Popup, Pos2, Rect, Response, Role, Sense, Stroke,
    StrokeKind, Ui, Widget, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_decode::recipe::{Input, Recipe, Registry};
use escapement_tickwave_decode::{AnalysisId, Id as ItemId, Item, citation};
use escapement_tickwave_present::decoding::cite::Marker;
use escapement_tickwave_present::decoding::persist::Feed;
use escapement_tickwave_present::decoding::{Open, Read, ReadOf};
use escapement_tickwave_present::{self as present, Kept};
use escapement_tickwave_view::format::annotations;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::roles::Driven;
use escapement_tickwave_view::{self as view, Recording};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use seek::{Ask, Counted, Planner};

pub use escapement_tickwave_present::decoding::cite::{Aliased, Look};
pub use escapement_tickwave_present::decoding::{
    AHEAD_AT_MOST, BindFailure, DecodeOptions, Reached, WINDOW_ITEMS_AT_MOST,
};
pub(crate) use escapement_tickwave_present::decoding::{
    Asked, Change, Running, SpanFor, bring, tab_added, why_none_shown,
};
#[cfg(test)]
pub(crate) use escapement_tickwave_present::decoding::{Chain, Lane, Listing, Record, cite};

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
        self.asked.lock().unwrap_or_else(|e| e.into_inner())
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
    /// Why the last read failed, while the worker waits to make it again. The analyses stay as
    /// they were.
    unread: Option<String>,
    /// The window last asked for, kept across a reopen.
    shown: Option<Asked>,
    /// The analyses as the reader has them, which a reopen binds.
    recipe: Recipe,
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
            unread: None,
            shown: None,
            recorded: recipe.clone(),
            recipe,
            mine: None,
            refused: None,
            run: 0,
            opens: 0,
        };
        Self::with(ctx, options, Arc::new(registry), inner, Arc::new(open))
    }

    /// Starts a worker on what `inner` asks for.
    fn with(
        ctx: &egui::Context,
        options: DecodeOptions,
        registry: Arc<Registry>,
        inner: Inner,
        open: Arc<Open>,
    ) -> Self {
        let d = Self {
            shared: Arc::new(Shared {
                inner: Mutex::new(inner),
                wants: AtomicBool::new(false),
                turn: AtomicU64::new(0),
                asked: Mutex::new(None),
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
        d.spawn(&mut d.lock(), None);
        d
    }

    /// Runs a worker in place of the one whose turn it is, without waiting for that one to end;
    /// from what a bind made already gave, else binding first.
    fn spawn(&self, g: &mut Inner, bound: Option<Result<Running, Unbound>>) {
        (g.phase, g.unread) = (Phase::Binding, None);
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
        self.workers.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Lets go of the file, as `Viewer::release` does: stops the worker after the step under way
    /// and drops the host, its checkpoints with it. The tracks draw nothing until `reopen`.
    pub fn release(&self) {
        let mut g = self.lock();
        self.shared.pass_on();
        (g.phase, g.unread) = (Phase::Released, None);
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
                    self.spawn(&mut g, Some(Ok(bound)));
                    Ok(())
                }
                Err(why) => {
                    self.spawn(&mut g, Some(Err(Unbound::of(&why))));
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
    /// now holds no such item, it goes, and the panel says so.
    pub fn restart(&self, state: &mut DecodeState) {
        if let Phase::Running(r) = &self.lock().phase
            && let Some(carried) = carry(r, &state.panel)
        {
            state.reselect = Some(carried);
        }
        self.rebuild(self.recipe());
    }

    /// A second decode, of the recording as the opener gives it now, beside this one, which goes on
    /// being drawn: for a recording that grows. It has this one's analyses, decoders and options,
    /// and decodes the window this one was last asked for. `take_over` puts it in this one's place,
    /// once it has decoded as much as the host wants to show, and draws as much (`matched_by`).
    pub fn again(&self) -> Self {
        let g = self.lock();
        let inner = Inner {
            phase: Phase::Binding,
            unread: None,
            shown: self.shared.asked().clone().or_else(|| g.shown.clone()),
            recipe: g.recipe.clone(),
            recorded: g.recorded.clone(),
            mine: g.mine.clone(),
            refused: None,
            run: 0,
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
                && let Some(carried) = carry(r, &state.panel)
            {
                state.reselect = Some(carried);
            }
            let mut to = later.lock();
            (to.recorded, to.mine) = (g.recorded.clone(), g.mine.clone());
            // A fold fed from the run before is asked for again, from this one's start.
            to.run = g.run + 1;
            let fed = (self.shared.fold.lock().unwrap_or_else(|e| e.into_inner())).take();
            *later.shared.fold.lock().unwrap_or_else(|e| e.into_inner()) = fed;
        }
        *self = later;
        true
    }

    fn registry(&self) -> Arc<Registry> {
        Arc::clone(&self.registry.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Has the analyses name the decoders of `registry` in place of those they could, such as those a
    /// module gives beside them. Where that changes what they bind, one left out for want of its
    /// decoder say, they bind again as `restart` binds them.
    pub fn set_registry(&self, state: &mut DecodeState, registry: Registry) {
        let registry = Arc::new(registry);
        let afresh = {
            let mut g = self.lock();
            *self.registry.lock().unwrap_or_else(|e| e.into_inner()) = Arc::clone(&registry);
            let Inner { phase, recipe, .. } = &mut *g;
            match phase {
                Phase::Running(r) => r.take_registry(&registry, recipe),
                Phase::Binding | Phase::Refused(_) => true,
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

    /// Binds `recipe` in place of the one bound, on the worker, from the beginning.
    fn rebuild(&self, recipe: Recipe) {
        let mut g = self.lock();
        (g.recipe, g.refused) = (recipe, None);
        g.opens += 1;
        self.spawn(&mut g, None);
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
        let Phase::Running(running) = &mut inner.phase else {
            return None;
        };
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
        let (requested, target) = match &mut self.lock().phase {
            Phase::Running(running) => (
                running.request_citation(citation)?,
                running.citation_target(citation)?,
            ),
            Phase::Binding => return Ok(None),
            Phase::Refused(why) => return Err(why.clone()),
            Phase::Released => return Err("the decoder has been released".into()),
        };
        if requested {
            self.wake();
        }
        if let Some((span, lane, item)) = target {
            state.panel.pick((lane, item));
            state.panel.collapsed = false;
            Ok(Some(span))
        } else {
            Ok(None)
        }
    }

    /// The decoded item selected, as the panel shows it: None with none selected, or one the
    /// window's decode doesn't hold.
    pub fn selected(&self, state: &DecodeState) -> Option<SelectedItem> {
        let at @ (k, _) = state.panel.selected?;
        let window = &state.shown.as_ref()?.window;
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return None;
        };
        let item = selected_item(r, &state.panel, window, at)?;
        let lane = &r.lanes[k];
        let label = present::label(&lane.schema, &lane.labels, r.source(k, window).items, item);
        told(r, at, label, item.start, item.recorded_end())
    }

    /// The selected item's citation, whether or not the window's decode holds it: where `selected`
    /// gives none, one is selected still. None with none selected, and while the decoders bind.
    pub fn cited(&self, state: &DecodeState) -> Option<String> {
        let (k, id) = state.panel.selected?;
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return None;
        };
        let lane = r.lanes.get(k)?;
        Some(citation(r.host.name(lane.id), &lane.schema, &id))
    }

    /// Selects the item before or after the selected one, of its kind, as the decode view next
    /// draws, and shows it: the panel opens. One among the window's items is brought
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
    /// its kind that way, or its row's counts say one may lie past the window and no look there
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
        let g = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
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

/// The worker of turn `turn`: runs the host `bound`, or the one `bind` gives, or shows why there
/// is none, until its turn passes. It makes each read the decode needs without holding `shared`'s
/// lock, and under it hands the read back, takes in the window the view asks for and what the
/// forward pass tallied. It parks while nothing runs. A read that fails is said and made again as
/// the plot asks a failed query again: `RETRY` later, or for another window. What doesn't need it
/// goes on meanwhile.
fn work(
    shared: &Shared,
    turn: u64,
    mut bound: Option<Result<Running, Unbound>>,
    bind: impl Fn() -> Result<Running, Unbound>,
    ctx: &egui::Context,
    options: &DecodeOptions,
) {
    let retry = Duration::from_secs_f64(RETRY);
    let mut running = loop {
        let Unbound { why, unread } = match bound.take().unwrap_or_else(&bind) {
            Ok(r) => break r,
            Err(unbound) => unbound,
        };
        let mut g = lock(shared);
        if !shared.is_turn(turn) {
            return;
        }
        g.phase = Phase::Refused(why);
        drop(g);
        ctx.request_repaint();
        if !unread {
            return;
        }
        let due = Instant::now() + retry;
        while Instant::now() < due {
            std::thread::park_timeout(due.saturating_duration_since(Instant::now()));
            if !shared.is_turn(turn) {
                return;
            }
        }
    };
    running.read_apart();
    let mut g = lock(shared);
    if !shared.is_turn(turn) {
        return;
    }
    g.phase = Phase::Running(Box::new(running));
    g.run += 1;
    let shown = g.shown.clone();
    drop(g);
    if let Some(s) = shown {
        shared.asked().get_or_insert(s);
    }
    ctx.request_repaint();
    let mut repainted = Instant::now();
    // Parked, the view repainted for where the worker left off, and nothing done since.
    let mut idle = false;
    let mut made: Option<Read> = None;
    let mut failed: Vec<Failed> = vec![];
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
            ..
        } = &mut *g
        else {
            return;
        };
        let mut ran = false;
        if let Some(read) = made.take() {
            let of = read.of();
            let at = failed.iter().position(|f| f.of == of);
            match r.take_read(read) {
                Ok(had) => {
                    ran = had;
                    if let Some(k) = at {
                        failed.remove(k);
                    }
                }
                Err(e) => {
                    let gone = e.error.inner().downcast_ref().is_some_and(replaced_under);
                    let f = Failed {
                        of,
                        why: e.why,
                        due: (!gone).then(|| Instant::now() + retry),
                        needed: true,
                    };
                    // In its place, so that of several the one said stays.
                    match at {
                        Some(k) => failed[k] = f,
                        None => failed.push(f),
                    }
                }
            }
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
        drop(g);
        if drawn || says {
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

/// Feeds the fold of the decoded graph's persistence view what the decode `r`, of run `run`, has
/// given since the last step, where a fold is fed from this run; lets the feed go once the graph
/// asks for another fold. Whether it fed anything, or fed for the first time: either way the
/// worker steps again before it parks.
fn feed(shared: &Shared, r: &mut Running, run: u64) -> bool {
    let mut fold = shared.fold.lock().unwrap_or_else(|e| e.into_inner());
    let Some(f) = fold.as_mut().filter(|f| f.run == run) else {
        return false;
    };
    let given = f.feed.feed(r);
    let gave = given.is_some() || std::mem::take(&mut f.fresh);
    let said = Fed {
        refused: f.feed.refused().map(str::to_owned),
        failed: f.feed.failed().map(str::to_owned),
        said: f.feed.said().map(str::to_owned),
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
    shared.inner.lock().unwrap_or_else(|e| e.into_inner())
}

/// A decode view's state, which its host owns, as it owns a graph's `ViewState`.
#[derive(Clone, Debug, Default)]
pub struct DecodeState {
    pub panel: PanelState,
    /// The decoder dialog, and what a track's name or the host's menu asked of the decode.
    pub(crate) dialog: DialogState,
    /// What the graph drew last frame, where this frame's decoded paint comes from.
    shown: Option<Shown>,
    /// The window a panel control asked for, to bring its item into view: set on the graph's view
    /// state before the graph draws again.
    jump: Option<Range<i64>>,
    /// A decoded item's span on the axis, which the graph zooms to as it draws again: a double
    /// click on its box, or the panel's Zoom to it.
    framing: Option<Range<i64>>,
    /// The menu the reader asked for on a decoded item this frame (`take_menu`).
    menu: Option<ItemMenu>,
    /// The reader went to an item on the tracks since `take_picked` last told.
    picked: bool,
    /// What the graph last drew gives a panel in the host's own room (`Place::Host`).
    marks: Marks,
    /// The plot, which Escape in that panel gives the focus.
    back: Option<Id>,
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
    /// The lanes each analysis's items took on its track last frame, by the analysis's id.
    kept: BTreeMap<AnalysisId, Kept>,
    /// Where the tracks were laid out and drawn last frame, and a track the reader moves by its
    /// grip.
    tracks: Tracks,
}

/// The tracks as the last frame laid them out and drew them, each by its analysis's id (its
/// table's, which a rebind keeps), a grip held, and the slides and fades under way. Positions are
/// from the first track's top.
#[derive(Clone, Debug, Default)]
struct Tracks {
    /// Each track in the order the last frame laid them out, with its row's middle.
    laid: Vec<(String, f32)>,
    /// Each track's top as the last frame drew it: on its way to its row while it slides.
    drawn: BTreeMap<String, f32>,
    drag: Option<Drag>,
    preview: Option<Preview>,
    slide: Option<Slide>,
    fades: BTreeMap<String, Fade>,
}

/// A track's grip held: the track, and the middles of its siblings' rows, its own left out, as
/// they were laid out when the drag began.
#[derive(Clone, Debug)]
struct Drag {
    id: String,
    middles: Vec<f32>,
}

/// The order the tracks lay out in, in place of the stack's: while a grip is held, with the
/// track's block where the pointer would land it, the block faded; let go, the same order until
/// the move is made, none faded.
#[derive(Clone, Debug)]
struct Preview {
    order: Vec<String>,
    faded: Vec<String>,
}

/// Tracks sliding to the rows a new order gave them: since when, in egui's input time, and how far
/// each was from its row as it began.
#[derive(Clone, Debug)]
struct Slide {
    since: f64,
    from: BTreeMap<String, f32>,
}

/// A track's opacity easing from one value to another since a time.
#[derive(Clone, Copy, Debug)]
struct Fade {
    from: f32,
    to: f32,
    since: f64,
}

/// The opacity of a track the reader is moving, at the place it would land.
const MOVING: f32 = 0.4;

/// What this frame's tracks move by: the time, and whether they ease or are there at once; their
/// top on the screen; whether they lie in another order than the last frame's, and how far their
/// slide to it has gone; and the tracks that are faded.
struct Motion {
    now: f64,
    eases: bool,
    top: f32,
    reordered: bool,
    slid: Option<f32>,
    faded: Vec<String>,
}

impl Tracks {
    /// Begins a frame that lays out the tracks `ids`, in that order, from `top` on the screen. In
    /// another order than the last frame's, each slides from where that frame drew it.
    fn begin<'a>(
        &mut self,
        ids: impl Iterator<Item = &'a str>,
        now: f64,
        eases: bool,
        top: f32,
    ) -> Motion {
        let reordered =
            !self.laid.is_empty() && !self.laid.iter().map(|(id, _)| id.as_str()).eq(ids);
        if reordered {
            self.slide = Some(Slide {
                since: now,
                from: BTreeMap::new(),
            });
        }
        let slid = (self.slide.as_ref())
            .filter(|s| !done(s.since, now, eases))
            .map(|s| eased(s.since, now));
        if slid.is_none() {
            self.slide = None;
        }
        Motion {
            now,
            eases,
            top,
            reordered,
            slid,
            faded: (self.preview.as_ref()).map_or(vec![], |p| p.faded.clone()),
        }
    }

    /// Adds the `i`th track laid out, `track` of analysis `id`, to `ui`, slid and faded. Its
    /// response, and where it is drawn.
    fn add(
        &mut self,
        ui: &mut Ui,
        motion: &Motion,
        (i, id): (usize, &str),
        track: Track<'_>,
    ) -> (Response, Rect) {
        let top = ui.cursor().top() - motion.top;
        if let Some(s) = &mut self.slide
            && motion.reordered
            && let Some(&drawn) = self.drawn.get(id)
            && drawn != top
        {
            s.from.insert(id.to_owned(), drawn - top);
        }
        let offset = match (&self.slide, motion.slid) {
            (Some(s), Some(f)) => s.from.get(id).map_or(0.0, |d| d * (1.0 - f)),
            _ => 0.0,
        };
        let faded = motion.faded.iter().any(|f| f == id);
        let alpha = self.alpha(id, faded, motion.now, motion.eases);
        let t = shifted(ui, track, offset, alpha);
        // What the last frame kept is updated in place: a frame in the same order allocates none.
        match self.drawn.get_mut(id) {
            Some(drawn) => *drawn = top + offset,
            None => _ = self.drawn.insert(id.to_owned(), top + offset),
        }
        let middle = t.rect.center().y - motion.top;
        match self.laid.get_mut(i) {
            Some((was, m)) if was == id => *m = middle,
            Some(slot) => *slot = (id.to_owned(), middle),
            None => self.laid.push((id.to_owned(), middle)),
        }
        let drawn = t.rect.translate(vec2(0.0, offset));
        (t, drawn)
    }

    /// Ends a frame that laid out `count` tracks: those gone are forgotten, and egui draws again
    /// while one is on its way.
    fn end(&mut self, ctx: &egui::Context, motion: &Motion, count: usize) {
        if (self.slide.as_ref()).is_some_and(|s| s.from.is_empty()) {
            self.slide = None;
        }
        self.laid.truncate(count);
        (self.drawn).retain(|id, _| self.laid.iter().any(|(l, _)| l == id));
        self.fades.retain(|id, _| self.drawn.contains_key(id));
        let fading = (self.fades.values()).any(|f| !done(f.since, motion.now, motion.eases));
        if self.slide.is_some() || fading {
            ctx.request_repaint();
        }
    }

    /// The lanes in the order their tracks lay out this frame where it isn't `stack`, the
    /// decode's. While the reader holds a track's grip, the track and those reading it take the
    /// place among its siblings that the pointer picks by the rows' middles as the drag began,
    /// faded. Let go, they keep it, opaque, the move asked for in `change`, until the frame after,
    /// when the stack shows the move made or refused. Escape puts the stack's order back and asks
    /// for nothing. The tracks start at `origin` on the screen.
    fn order(
        &mut self,
        ui: &Ui,
        r: &Running,
        stack: &[usize],
        named: bool,
        origin: f32,
        change: &mut Option<Change>,
    ) -> Option<Vec<usize>> {
        let name = |k: usize| r.host.name(r.lanes[k].id);
        let lane = |id: &str| (0..r.lanes.len()).find(|&k| name(k) == id);
        let ctx = ui.ctx();
        let (pointer, released) =
            ui.input(|i| (i.pointer.interact_pos(), i.pointer.any_released()));
        let escape = KEYS.pressed(ctx, keys::DRAG, Key::Escape);
        if self.drag.is_none()
            && named
            && let Some(held) = ctx.dragged_id()
            && let Some(k) = (stack.iter().copied()).find(|&k| grip_id(ui, name(k)) == held)
        {
            let middle = |j: usize| {
                (self.laid.iter())
                    .find(|(id, _)| id == name(j))
                    .map_or(f32::INFINITY, |&(_, m)| m)
            };
            let others = siblings(r, stack, k).into_iter().filter(|&j| j != k);
            self.drag = Some(Drag {
                id: name(k).to_owned(),
                middles: others.map(middle).collect(),
            });
        }
        if let Some(d) = &self.drag {
            let held = ctx.is_being_dragged(grip_id(ui, &d.id));
            let to = pointer.map(|p| d.middles.iter().filter(|&&m| m < p.y - origin).count());
            match (lane(&d.id), to) {
                (Some(k), Some(to)) if held || (released && !escape) => {
                    let (order, block) = moved(r, stack, k, to);
                    let ids = |ks: &[usize]| ks.iter().map(|&j| name(j).to_owned()).collect();
                    let faded = if held { ids(&block) } else { vec![] };
                    self.preview = Some(Preview {
                        order: ids(&order),
                        faded,
                    });
                    if !held {
                        self.drag = None;
                        if siblings(r, stack, k).iter().position(|&j| j == k) != Some(to) {
                            *change = Some(Change::Move(k, to));
                        }
                    }
                }
                // Held where the pointer isn't known: as it was.
                (Some(_), None) if held => {}
                // Escape, which ends egui's drag itself, or the track gone.
                _ => (self.drag, self.preview) = (None, None),
            }
        } else if change.is_none() {
            // Let go last frame, and the move since made or refused: the stack shows which.
            self.preview = None;
        }
        // One of analyses the decode holds no longer, after a rebind, is let go.
        let previewed = (self.preview.as_ref())
            .and_then(|p| {
                p.order
                    .iter()
                    .map(|id| lane(id))
                    .collect::<Option<Vec<_>>>()
            })
            .filter(|o| o.len() == stack.len());
        if previewed.is_none() {
            self.preview = None;
        }
        previewed
    }

    /// Track `id`'s opacity at `now`: on its way to `MOVING` where it is `faded`, else to 1.
    fn alpha(&mut self, id: &str, faded: bool, now: f64, motion: bool) -> f32 {
        let to = if faded { MOVING } else { 1.0 };
        let at = |f: &Fade| f.from + (f.to - f.from) * eased(f.since, now);
        let fade = match self.fades.get(id) {
            Some(f) if f.to == to => *f,
            None if to == 1.0 => return 1.0,
            was => {
                let f = Fade {
                    from: was.map_or(1.0, at),
                    to,
                    since: now,
                };
                self.fades.insert(id.to_owned(), f);
                f
            }
        };
        if !done(fade.since, now, motion) {
            return at(&fade);
        }
        if to == 1.0 {
            self.fades.remove(id);
        }
        to
    }
}

/// Whether an ease begun at `since` is over at `now`: at once where `motion` is off.
fn done(since: f64, now: f64, motion: bool) -> bool {
    !motion || now - since >= EASE
}

/// How far an ease begun at `since` has gone at `now`, from 0 to 1: quick at first, settling into
/// place, as the graph's zoom step eases.
fn eased(since: f64, now: f64) -> f32 {
    let k = ((now - since) / EASE).clamp(0.0, 1.0);
    (1.0 - (1.0 - k).powi(3)) as f32
}

/// The lanes in `stack`'s order with lane `k`, and every lane that reads it at any remove, moved as
/// one block to place `to` among `k`'s siblings, and that block: the order `stack_order` gives once
/// `Change::Move(k, to)` is made.
fn moved(r: &Running, stack: &[usize], k: usize, to: usize) -> (Vec<usize>, Vec<usize>) {
    let under =
        |j: usize, k: usize| std::iter::successors(Some(j), |&i| r.lanes[i].reads).any(|i| i == k);
    let (block, mut rest): (Vec<usize>, Vec<usize>) =
        stack.iter().copied().partition(|&j| under(j, k));
    let others: Vec<usize> = (siblings(r, stack, k).into_iter())
        .filter(|&j| j != k)
        .collect();
    // Before the sibling at `to`, or after the last sibling and every lane under it.
    let at = match others.get(to) {
        Some(&s) => rest.iter().position(|&j| j == s),
        None => (others.last())
            .and_then(|&last| rest.iter().rposition(|&j| under(j, last)))
            .map(|i| i + 1),
    };
    let at = at.unwrap_or(rest.len());
    rest.splice(at..at, block.iter().copied());
    (rest, block)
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
/// from and its kind's name; the window it started from; and the window it expects drawn, which
/// another ends it.
#[derive(Clone, Debug)]
struct Stepping {
    plan: Planner,
    ask: Ask,
    step: Step,
    item: (usize, ItemId),
    kind: String,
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
    /// open: by a right click on its box or its row in the List, or with the List's key for one. The
    /// item is selected, and the window stays. Given once.
    pub fn take_menu(&mut self) -> Option<ItemMenu> {
        self.menu.take()
    }

    /// Whether the reader has gone to an item since the last call, by a click on its box, Enter on
    /// the plot or a step, the one already selected included, for a host that brings its own panel
    /// up on it. A right click isn't one.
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
        if let Some((k, id)) = self.panel.selected {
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

/// Where a decode view puts its side panel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Place {
    /// Nowhere: the tracks alone. A click still selects an item.
    #[default]
    Nowhere,
    /// Beside the plot at this width, or under it, `UNDER` tall, where the width does not fit.
    Beside(f32),
    /// Under the plot, this tall.
    Under(f32),
    /// In room of the host's own, which draws it there after the graph with `Decode::panel`, in the
    /// frames where it's `drawn`. In the others it costs a frame nothing until an item is selected,
    /// which is then still read for `Decode::step`.
    Host { drawn: bool },
}

/// How tall a panel that does not fit beside the plot is under it.
pub const UNDER: f32 = 240.0;

impl<'a> Graph<'a> {
    /// This graph with `decode`'s tracks under it, each on the graph's time axis.
    pub fn decoded(self, decode: &'a Decode, state: &'a mut DecodeState) -> DecodedGraph<'a> {
        DecodedGraph {
            graph: self,
            decode,
            state,
            place: Place::Nowhere,
            painted: None,
            cursors: None,
        }
    }
}

/// A graph with a recording's decoded tracks under it and, where the host places it, the side
/// panel: `Graph::decoded`. Its response is the graph's, so `Graph::shown` reads it.
///
/// An item chosen in the panel that the window does not show whole comes into view in the same
/// frame, drawn in a second pass: the window keeps its span with the item in its middle, or fits
/// an item longer than it with a quarter of the item's length either side. It jumps there,
/// without easing. A click on a track selects what the plot already shows, and moves nothing; a
/// double click zooms to the item, as the panel's Zoom to it does (`Graph::frame`).
pub struct DecodedGraph<'a> {
    graph: Graph<'a>,
    decode: &'a Decode,
    state: &'a mut DecodeState,
    place: Place,
    painted: Option<&'a [String]>,
    cursors: Option<Range<i64>>,
}

impl<'a> DecodedGraph<'a> {
    pub fn panel(mut self, place: Place) -> Self {
        self.place = place;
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

    /// The host's cursors A and B on the axis, where it has both: the panel's List offers the span
    /// between them, "A to B", where they are apart.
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
        let fold = self.shared.fold.lock().unwrap_or_else(|e| e.into_inner());
        let same = (fold.as_ref())
            .filter(|f| f.post.feed == want.feed)
            .map(|f| f.run == run);
        drop(fold);
        match same {
            Some(true) => {}
            Some(false) => {
                *self.shared.fold.lock().unwrap_or_else(|e| e.into_inner()) = None;
                viewer.refold(want.feed);
            }
            None => {
                // The last feed's walk goes before the new feed is in place, so it can't take
                // the new one's.
                self.stop_feeding();
                let roles = (viewer.facts().roles.iter())
                    .map(|r| r.name.clone())
                    .collect();
                *self.shared.fold.lock().unwrap_or_else(|e| e.into_inner()) = Some(Feeding {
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
        let fed = (self.shared.fold.lock().unwrap_or_else(|e| e.into_inner())).take();
        if fed.is_some()
            && let Phase::Running(r) = &mut self.lock().phase
        {
            r.drop_walk();
        }
    }

    /// The decoded tracks' height, item spacing included: for a host that lays out before it draws.
    pub fn tracks_height(&self) -> f32 {
        let gap = self.ctx.global_style().spacing.item_spacing.y;
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return 0.0;
        };
        (r.lanes.iter())
            .map(|l| track_height(&l.schema, l.reads.is_none()) + gap)
            .sum()
    }
}

impl Widget for DecodedGraph<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let DecodedGraph {
            mut graph,
            decode,
            state,
            place,
            painted,
            cursors,
        } = self;
        state.menu = None;
        if let Some(window) = state.jump.take() {
            graph.state_mut().window = Window::At(window);
        }
        if let Some(item) = state.framing.take() {
            graph = graph.frame(item);
        }
        let persisting = graph.persisting().is_some();
        if persisting {
            graph = graph.fed();
        }
        // What the panel's List can list besides the window, as the graph had them last frame.
        let selection = graph.state_mut().selection.clone();
        let (viewer, palette) = graph.borrows();
        let marks = Marks {
            selection,
            cursors,
            length: viewer.recording(|r| r.length()),
        };
        let names = graph.shown_names();
        let place = match place {
            Place::Beside(w) if !Panel::fits_beside(ui.available_width(), w) => Place::Under(UNDER),
            p => p,
        };
        // A track's name has its controls where the panel shows: the tracks alone keep it plain.
        let named = place != Place::Nowhere;
        if let Place::Host { drawn: false } = place {
            state.panel.lit = None;
        }
        let response = match place {
            Place::Beside(w) => {
                ui.horizontal_top(|ui| {
                    let reserved = Panel::reserved(&state.panel, w);
                    let gap = ui.spacing().item_spacing.x;
                    let response = (ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - reserved - gap);
                        tracked(ui, graph, decode, state, painted, named)
                    }))
                    .inner;
                    let marks = marks.with_graph_cursors(state.shown.as_ref());
                    let back = response.id;
                    panel(ui, decode, state, palette, Seat::Beside(w), marks, back);
                    response
                })
                .inner
            }
            Place::Under(h) => {
                let response = tracked(ui, graph, decode, state, painted, named);
                let marks = marks.with_graph_cursors(state.shown.as_ref());
                let back = response.id;
                panel(ui, decode, state, palette, Seat::Under(h), marks, back);
                response
            }
            Place::Host { drawn } => {
                let response = tracked(ui, graph, decode, state, painted, named);
                let marks = marks.with_graph_cursors(state.shown.as_ref());
                if drawn {
                    (state.marks, state.back) = (marks, Some(response.id));
                } else if state.panel.selected.is_some() {
                    let back = response.id;
                    panel(ui, decode, state, palette, Seat::Unseen, marks, back);
                }
                response
            }
            Place::Nowhere => tracked(ui, graph, decode, state, painted, named),
        };
        dialog(ui, decode, state, palette, (viewer, names));
        decode.feed_fold(viewer, persisting);
        response
    }
}

/// The graph, then a track for each analysis on its time axis, its name's controls over it where
/// `named`. Where the tracks' order changes from one frame to the next, each slides from where it
/// was drawn to its row, and a track the reader moves fades and comes back, each over `EASE`,
/// unless the graph's `motion` is off (`Tracks::order`).
fn tracked(
    ui: &mut Ui,
    graph: Graph<'_>,
    decode: &Decode,
    state: &mut DecodeState,
    painted: Option<&[String]>,
    named: bool,
) -> Response {
    if graph.persisting().is_some() {
        // A persistence view in the graph's place: the tracks keep their room and draw nothing,
        // and lend the view neither paint nor gutter. Their height counts the spacing before
        // each track, and the space allocated here is spaced once.
        let response = ui.add(graph);
        let gap = ui.spacing().item_spacing.y;
        let room = (decode.tracks_height() - gap).max(0.0);
        if room > 0.0 {
            ui.allocate_space(vec2(ui.available_width(), room));
        }
        return response;
    }
    let (viewer, palette) = graph.borrows();
    let (eases, cursors, grips) = (graph.eases(), graph.has_cursors(), graph.has_grips());
    let painting = painting(ui, palette, decode, state.shown.as_ref(), painted);
    let paints: Vec<DecodedPaint<'_>> = (painting.sets.iter())
        .map(|(paints, channels, roles, provisional)| DecodedPaint {
            paints,
            channels,
            roles,
            provisional: *provisional,
        })
        .collect();
    let mut graph = (graph.decoded_paint(&paints))
        .cited(&painting.cited)
        .gutter(painting.gutter)
        .tracks_under(decode.tracks_height());
    if painting.tracked {
        graph = graph.items_on_enter();
    }
    let response = ui.add(graph);
    let Some(shown) = Graph::shown(&response) else {
        return response;
    };
    let seek_x = start_seek(state, &shown);
    let (tb, length) = viewer.recording(|r| (r.timebase(), r.length()));
    let asked = Asked {
        window: shown.window.clone(),
        width: shown.plot.end - shown.plot.start,
        per_second: tb.num() as f64 / tb.den() as f64,
    };
    decode.show(asked.window.clone(), asked.width, asked.per_second);
    let g = decode.lock();
    if let Phase::Running(r) = &g.phase {
        let rows = Rows {
            r,
            shown: &shown,
            length,
            stack: &r.stack_order(),
            palette,
            tb,
            seek_x,
            response: &response,
            named,
            grips,
        };
        let found = track_rows(ui, &rows, eases, state);
        // A track sets the pointer's shape for what lies under a cursor's line.
        if shown.on_cursor {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        let taken = g.shown.as_ref().is_some_and(|a| a.window == shown.window);
        let none = NO_ITEM[usize::from(cursors)];
        if let Some(said) = go_on(r, state, &asked, taken, found, none) {
            graphs::say(ui.ctx(), response.id, &said, graphs::HINT_SHOWN);
        }
        if state.jump.is_some() {
            ui.ctx()
                .request_discard("a step or a click on a column moved the window");
            ui.ctx().request_repaint();
        }
    }
    drop(g);
    if state.zoom.is_some() {
        decode.wake();
    }
    state.shown = Some(shown);
    response
}

/// What the tracks draw under the seek's tick: the topmost track's item, and the first column that
/// counts its items there, each with its lane.
#[derive(Clone, Copy, Default)]
struct Found {
    item: Option<(usize, ItemId)>,
    column: Option<(usize, i64)>,
}

/// A track for each analysis of `rows`, and the cursors' rules over them.
fn track_rows(ui: &mut Ui, rows: &Rows<'_>, eases: bool, state: &mut DecodeState) -> Found {
    let (r, shown) = (rows.r, rows.shown);
    state
        .kept
        .retain(|id, _| r.lanes.iter().any(|l| l.id == *id));
    let top = ui.cursor().top();
    let (tracks, change) = (&mut state.tracks, &mut state.dialog.change);
    let previewed = tracks.order(ui, r, rows.stack, rows.named, top, change);
    let order = previewed.as_deref().unwrap_or(rows.stack);
    let ids = order.iter().map(|&k| r.host.name(r.lanes[k].id));
    let motion = tracks.begin(ids, ui.input(|i| i.time), eases, top);
    let mut found = Found::default();
    for (i, &k) in order.iter().enumerate() {
        match track_row(ui, rows, &motion, (i, k), state) {
            Some(Under::Item(id)) => _ = found.item.get_or_insert((k, id)),
            Some(Under::Counted(at)) => _ = found.column.get_or_insert((k, at)),
            None => {}
        }
    }
    state.tracks.end(ui.ctx(), &motion, order.len());
    let foot = ui.min_rect().bottom();
    let plot = Rect::from_x_y_ranges(shown.plot.start..=shown.plot.end, top..=foot);
    let view = View::new(shown.window.clone(), plot);
    cursors::paint_rules(ui, shown.marks, &view, plot, rows.palette);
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
struct Painting {
    /// The decode has tracks.
    tracked: bool,
    gutter: f32,
    cited: Vec<CitedMarker>,
    sets: Vec<PaintSet>,
}

/// An analysis's paint, the channels it paints, its roles, and whether it is provisional.
type PaintSet = (Vec<Driven>, Vec<String>, Vec<annotations::Role>, bool);

/// What the graph draws from the decode, read under its lock: whether it has tracks, the gutter
/// its tracks' names take, the markers it resolves from decoded items, and each analysis's paint
/// on `shown`, what the graph drew last frame.
fn painting(
    ui: &Ui,
    palette: &Palette,
    decode: &Decode,
    shown: Option<&Shown>,
    painted: Option<&[String]>,
) -> Painting {
    let (mut gutter, mut cited, mut sets) = (0.0f32, vec![], vec![]);
    let mut tracked = false;
    let g = decode.lock();
    if let Phase::Running(r) = &g.phase {
        tracked = !r.lanes.is_empty();
        for lane in &r.lanes {
            gutter = gutter.max(track::gutter(ui, palette, &lane.name, &lane.schema));
        }
        // Both in sidecar order, one an alias.
        let markers = r.cited_markers().into_iter();
        cited = markers.zip(r.aliased()).map(cited_marker).collect();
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
        if let Some(s) = shown {
            for (k, on) in by.into_iter().filter(|(_, on)| !on.is_empty()) {
                let lane = &r.lanes[k];
                let src = r.source(k, &s.window);
                let paints = driver_paints(
                    &lane.schema,
                    src.items,
                    src.density,
                    &lane.map,
                    &s.window,
                    s.plot.end - s.plot.start,
                );
                sets.push((paints, on, decoder_roles(&lane.schema), src.provisional));
            }
        }
    }
    drop(g);
    Painting {
        tracked,
        gutter,
        cited,
        sets,
    }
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
fn carry(r: &Running, panel: &PanelState) -> Option<Reselect> {
    let (k, id) = panel.selected?;
    let lane = r.lanes.get(k)?;
    Some(Reselect::Rebinding(r.host.name(lane.id).to_owned(), id))
}

/// The selection across a change of the analyses, as the web view's `#reselect` keeps it. Bound
/// afresh, it goes to the place of the analysis of its id, or is let go where none is bound. Then
/// it is kept while its lane decodes again, until the decode has settled on the window `window`
/// holding the item's anchor, and the lane has decoded past it. Where the item isn't there then,
/// nothing is selected, and the panel says the change left none (`PanelState::gone`).
fn reselect(r: &Running, state: &mut DecodeState, window: &Range<i64>, settled: bool) {
    let Some(kept) = state.reselect.take() else {
        return;
    };
    let (k, id) = match kept {
        Reselect::Rebinding(name, id) => {
            let Some(k) = (0..r.lanes.len()).find(|&k| r.host.name(r.lanes[k].id) == name) else {
                return;
            };
            state.panel.selected.get_or_insert((k, id));
            (k, id)
        }
        Reselect::Decoding(k, id) => (k, id),
    };
    // Another item selected meanwhile ends it.
    if state.panel.selected != Some((k, id)) {
        return;
    }
    let Some(lane) = r.lanes.get(k) else {
        return;
    };
    let src = r.source(k, window);
    let at = lane.map.axis(id.anchor);
    let held = at.is_some_and(|at| window.contains(&at));
    let decoded = settled && !src.provisional && !src.to_counts && src.settled > id.anchor;
    if !(held && decoded) {
        state.reselect = Some(Reselect::Decoding(k, id));
    } else if !src.store.items().contains_key(&id) {
        state.panel.selected = None;
        state.panel.gone = true;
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

/// The selected item `at` as `window` holds it, else as the panel last had it.
fn selected_item<'a>(
    r: &'a Running,
    panel: &'a PanelState,
    window: &Range<i64>,
    at @ (k, id): (usize, ItemId),
) -> Option<&'a Item> {
    r.lanes.get(k)?;
    r.item_in(k, window, &id).or_else(|| panel.kept(at))
}

/// The items of its kind before and after item `at` among those `window` holds, where it holds
/// `at` too: past its ends, others may lie between.
fn neighbours(
    r: &Running,
    panel: &PanelState,
    window: &Range<i64>,
    at @ (k, id): (usize, ItemId),
) -> [Option<ItemId>; 2] {
    if !r.source(k, window).store.items().contains_key(&id) {
        return [None; 2];
    }
    let (previous, next) = panel.neighbours(at);
    [previous, next]
}

/// `Decode::can_step` on the decode `r`.
fn can_step_with(r: &Running, state: &DecodeState, step: Step) -> bool {
    let (Some(shown), Some(at)) = (&state.shown, state.panel.selected) else {
        return false;
    };
    let Some(item) = selected_item(r, &state.panel, &shown.window, at) else {
        return false;
    };
    let near = neighbours(r, &state.panel, &shown.window, at);
    near[step.index()].is_some() || beyond(r, state, at, item.start)[step.index()]
}

/// Selects item `at`, a step's, and shows it in the panel, open, as the web view's `select` with
/// `move` does.
fn stepped_to(state: &mut DecodeState, at: (usize, ItemId)) {
    state.picked = true;
    let panel = &mut state.panel;
    panel.pick(at);
    panel.lit = None;
    panel.collapsed = false;
}

/// `Decode::step` on the decode `r`: the neighbour the panel's index holds, brought into view, else
/// a look past the window, which `stepped` takes on frame by frame.
fn step_with(r: &Running, state: &mut DecodeState, step: Step) {
    let (Some(window), Some(at)) = (
        state.shown.as_ref().map(|s| &s.window),
        state.panel.selected,
    ) else {
        return;
    };
    if (state.stepping.as_ref()).is_some_and(|s| s.item == at) {
        return;
    }
    state.stepping = None;
    let Some(item) = selected_item(r, &state.panel, window, at) else {
        return;
    };
    let start = item.start;
    let (k, id) = at;
    let lane = &r.lanes[k];
    let span = |i: &Item| {
        lane.map.axis_saturating(i.start)..lane.map.axis_saturating(i.end.unwrap_or(i.start))
    };
    if let Some(near) = neighbours(r, &state.panel, window, at)[step.index()] {
        let items = r.source(k, window).store.items();
        let to = items.get(&near).and_then(|i| bring(window, span(i)));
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
        kind: kind.name.to_string(),
        from: window.clone(),
        seen: window.clone(),
    });
}

/// A step past the window (`Decode::step`) taken on as far as this frame lets it, `asked` the
/// window drawn and the decode `settled` on it. Another window drawn than the one the step set, as
/// the reader moving it or a host setting one gives, or another item selected, ends it where it
/// is, nothing said. Where it ends finding none, what the plot says.
fn stepped(r: &Running, state: &mut DecodeState, asked: &Asked, settled: bool) -> Option<String> {
    if (state.vain).is_some_and(|(at, _)| state.panel.selected != Some(at)) {
        state.vain = None;
    }
    let mut s = state.stepping.take()?;
    let (k, id) = s.item;
    let window = &asked.window;
    if state.panel.selected != Some(s.item) || *window != s.seen || k >= r.lanes.len() {
        return None;
    }
    let map = r.lanes[k].map;
    // The window's items of the kind, as the last `List` read them.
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
                listed = (items.filter(|i| i.id.kind == id.kind))
                    .map(|i| {
                        let end = i.end.unwrap_or(i.start);
                        (i.id, map.axis_saturating(i.start)..map.axis_saturating(end))
                    })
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
                    s.kind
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

/// What each track's row reads that the frame fixes: the decode, the window drawn, how long the
/// recording is by now, the stack's order, the palette and the recording's timebase; where the
/// seek's tick sits on the plot, and the plot's response; whether the names have their controls,
/// and their grips dots.
#[derive(Clone, Copy)]
struct Rows<'f> {
    r: &'f Running,
    shown: &'f Shown,
    length: i64,
    stack: &'f [usize],
    palette: &'f Palette,
    tb: Ratio,
    seek_x: Option<f32>,
    response: &'f Response,
    named: bool,
    grips: bool,
}

/// Lane `k`'s track, the `i`th laid out: what a click, a double click or a column's zoom on it asks
/// of `state`, and its name's controls where they show. What it finds under the seek's tick.
fn track_row(
    ui: &mut Ui,
    rows: &Rows<'_>,
    motion: &Motion,
    (i, k): (usize, usize),
    state: &mut DecodeState,
) -> Option<Under> {
    let Rows {
        r,
        shown,
        length,
        stack,
        palette,
        tb,
        seek_x,
        response,
        named,
        grips,
    } = *rows;
    let (lane, id) = (&r.lanes[k], r.host.name(r.lanes[k].id));
    let src = r.source(k, &shown.window);
    let settled =
        read_to(r, length).map_or(src.settled, |to| src.settled.min(lane.map.first_at(to)));
    let selected = (state.panel.selected)
        .filter(|(s, _)| *s == k)
        .map(|(_, id)| id);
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
    .summaries((r.summaries_of(k)).map(|s| (s.items(), r.summary_reach(k))))
    .to_counts(src.to_counts)
    .selected(selected)
    .lit(state.panel.lit)
    .timebase(tb)
    .kept(state.kept.entry(lane.id).or_default())
    .under(seek_x);
    let (t, drawn) = state.tracks.add(ui, motion, (i, id), track);
    // The tracks are the plot's, as in the web view: a click there gives it the keys.
    if t.clicked() {
        response.request_focus();
    }
    let held = |id: ItemId| {
        let summaries = r.summaries_of(k).map(|s| s.items());
        [Some(src.items), summaries]
            .into_iter()
            .flatten()
            .find_map(|items| Some((items, items.get(&id)?)))
    };
    if let Some(id) = Track::clicked(&t) {
        state.panel.pick((k, id));
        state.picked |= !t.secondary_clicked();
        state.menu = (t.interact_pointer_pos().filter(|_| t.secondary_clicked()))
            .zip(held(id))
            .and_then(|(at, (items, item))| {
                let label = present::label(&lane.schema, &lane.labels, items, item);
                let item = told(r, (k, id), label, item.start, item.recorded_end())?;
                Some(ItemMenu { at, item })
            });
    }
    // A double click zooms to the item it selected, as Zoom to it does.
    if let Some((_, item)) = Track::double_clicked(&t).and_then(held) {
        let end = item.end.unwrap_or(item.start);
        state.framing = Some(lane.map.axis_saturating(item.start)..lane.map.axis_saturating(end));
        ui.ctx()
            .request_discard("a double click zoomed to a decoded item");
    }
    let under = Track::found(&t);
    if let Some(at) = Track::zoomed(&t) {
        state.zoom = Some(Zoom {
            lane: k,
            at,
            left: ZOOM_ROUNDS,
            shown: Some(shown.window.clone()),
        });
    }
    if named {
        let siblings = siblings(r, stack, k);
        let name = Named {
            lane: k,
            id,
            label: &lane.name,
            rect: drawn,
            row_name: track::first_row_name(ui, palette, &lane.schema, drawn, shown.plot.start),
            place: siblings.iter().position(|&j| j == k),
            count: siblings.len(),
            dots: grips,
        };
        name_controls(ui, palette, &name, &mut state.dialog);
    }
    under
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
                state.panel.pick(found);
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

/// `track` added to `ui`, drawn `offset` points down at `alpha` of `ui`'s opacity. Only its drawing
/// shifts: the pointer finds it where it is laid out. It goes in `ui` itself, not a child, so its
/// widgets' ids are the same shifted or not. A shift copies each text and mesh it moves, so none is
/// made at a zero offset.
fn shifted(ui: &mut Ui, track: Track<'_>, offset: f32, alpha: f32) -> Response {
    let layer = ui.layer_id();
    let next = |ui: &Ui| {
        let list = |g: &GraphicLayers| g.get(layer).map_or(ShapeIdx(0), |l| l.next_idx());
        ui.ctx().graphics(list)
    };
    let from = (offset != 0.0).then(|| next(ui));
    let opacity = ui.opacity();
    ui.multiply_opacity(alpha);
    let t = ui.add(track);
    ui.set_opacity(opacity);
    if let Some(from) = from {
        let (to, shift) = (next(ui), TSTransform::from_translation(vec2(0.0, offset)));
        (ui.ctx()).graphics_mut(|g| g.entry(layer).transform_range(from, to, shift));
    }
    t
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

/// The marks on the graph the panel's List can list the span of: the graph's selection, and the
/// host's cursors, from A to B. And how long the recording the graph draws is.
#[derive(Clone, Debug, Default)]
struct Marks {
    selection: Option<Range<i64>>,
    cursors: Option<Range<i64>>,
    length: i64,
}

impl Marks {
    fn with_graph_cursors(mut self, shown: Option<&Shown>) -> Self {
        self.cursors = self.cursors.or_else(|| shown?.cursor_span.clone());
        self
    }
}

/// Where what `r` decodes ends, of a recording that is `length` long by now: None where that is all
/// of it. One that grows does so while its analyses are decoded (`Decode::again`).
fn read_to(r: &Running, length: i64) -> Option<i64> {
    Some(r.recording.length()).filter(|&to| to < length)
}

/// The side panel over what the tracks drew, in its `seat`, Escape in it giving the focus to the
/// plot, `back`; then what a control in it asked for.
fn panel(
    ui: &mut Ui,
    decode: &Decode,
    state: &mut DecodeState,
    palette: &Palette,
    seat: Seat,
    marks: Marks,
    back: Id,
) {
    let mut g = decode.lock();
    let Phase::Running(r) = &mut g.phase else {
        return;
    };
    let Some((window, plot)) = (state.shown.as_ref()).map(|s| (s.window.clone(), s.plot.clone()))
    else {
        return;
    };
    let analyses: Vec<_> = (0..r.lanes.len())
        .map(|k| {
            let lane = &r.lanes[k];
            PanelAnalysis {
                id: r.host.name(lane.id),
                name: &lane.name,
                schema: &lane.schema,
                labels: &lane.labels,
                store: r.source(k, &window).store,
                reads: lane.reads,
                map: lane.map,
            }
        })
        .collect();
    // The selected item's span, where it is a summary with a length, as the List's dropdown offers
    // it: a session, say.
    let item = state.panel.selected.and_then(|(k, id)| {
        let lane = r.lanes.get(k)?;
        let kind = lane.schema.kind(id.kind).filter(|k| k.summary)?;
        let item = selected_item(r, &state.panel, &window, (k, id))?;
        let (start, end) = (item.start, item.recorded_end()?);
        let span = lane.map.axis_saturating(start)..lane.map.axis_saturating(end);
        (span.end > span.start).then(|| (kind.name.to_string(), span))
    });
    let (mut ask, mut find) = (None, None);
    let mut step = None;
    let beyond = (state.panel.selected)
        .and_then(|at| {
            let item = selected_item(r, &state.panel, &window, at)?;
            Some(beyond(r, state, at, item.start))
        })
        .unwrap_or_default();
    let counted: Vec<bool> = (0..r.lanes.len())
        .map(|k| r.source(k, &window).counted(&window, plot.end - plot.start))
        .collect();
    let spans = Spans {
        window: window.clone(),
        held: (state.panel.selected)
            .filter(|(k, _)| *k < r.lanes.len())
            .and_then(|(k, id)| r.item_in(k, &window, &id)),
        selection: marks.selection,
        cursors: marks.cursors,
        item,
        tab: r.list_tab(),
        listing: r.listed(),
        store: r.list_lane().and_then(|k| r.listed_store(k)),
        at_most: r.list_at_most(),
        counted: &counted,
        behind: read_to(r, marks.length).is_some_and(|to| to < window.end),
        stopped: (0..r.lanes.len())
            .map(|k| r.stopped_before(k, &window))
            .collect(),
        span_stopped: (state.panel.span.as_ref())
            .and_then(|s| r.stopped_before(s.lane, r.list_axis()?)),
        finding: r.finding(),
        find_line: &|rows| r.find_line(rows),
        find_short: r.find_short(),
        find: &mut find,
        ask: &mut ask,
        beyond,
        selected_provisional: state
            .panel
            .selected
            .is_some_and(|(k, _)| r.lanes.get(k).is_some() && r.source(k, &window).provisional),
        step: &mut step,
        back,
    };
    let timebase = r.recording.timebase();
    let p = Panel::new(palette, &mut state.panel, &analyses, 0.0, timebase)
        .seat(seat)
        .length(r.recording.length())
        .spans(spans);
    if seat == Seat::Unseen {
        p.take_in(ui.ctx());
        return;
    }
    let response = ui.add(p);
    // An item a panel control chose, where the window does not show it whole: the window that
    // brings it into view, set before the graph draws again. The panel draws after the graph, so
    // this frame is drawn once more, which sends the new window's queries a frame sooner; a host
    // that allows egui one pass gets it next frame. A row of the List's span may lie outside the
    // window's items, as one of its Find box may, and an item that a link names may be in none of
    // them: its id says where it is.
    if let Some((at, (label, start, end))) = state.panel.menu.take() {
        state.menu = (state.panel.selected)
            .and_then(|on| told(r, on, label, start, end))
            .map(|item| ItemMenu { at, item });
    }
    let went = Panel::went(&response);
    let chosen = went.and_then(|(k, id)| {
        let item = (analyses.get(k)?.store.items().get(&id))
            .or_else(|| r.listed_store(k)?.items().get(&id))
            .map(|i| (i.start, i.end));
        let found = || {
            let f = r.finding().filter(|f| f.lane() == k)?;
            let m = f.found().iter().find(|m| m.id == id)?;
            Some((m.start, m.end))
        };
        let (start, end) = item.or_else(found).unwrap_or((id.anchor, None));
        let map = r.lanes[k].map;
        Some(map.axis_saturating(start)..map.axis_saturating(end.unwrap_or(start)))
    });
    // A row the List took from elsewhere than a window that only counts its items: the window
    // zooms to it, for panned there it would hold no item to show.
    let uncounted = went.is_some_and(|(k, id)| {
        state.panel.from_list && counted[k] && r.item_in(k, &window, &id).is_none()
    });
    // Zoomed to the selected item, as the graph frames it (`Graph::frame`).
    let framed = std::mem::take(&mut state.panel.frame)
        .then_some(state.panel.selected)
        .flatten()
        .and_then(|at @ (k, _)| {
            let item = selected_item(r, &state.panel, &window, at)?;
            let map = r.lanes[k].map;
            let end = item.end.unwrap_or(item.start);
            Some(map.axis_saturating(item.start)..map.axis_saturating(end))
        });
    if let Some(item) = framed.or(chosen.clone().filter(|_| uncounted)) {
        state.framing = Some(item);
    } else if let Some(to) = chosen.and_then(|item| bring(&window, item)) {
        state.jump = Some(to);
    }
    if let Some(step) = step {
        step_with(r, state, step);
        ui.ctx().request_repaint();
    }
    if state.framing.is_some() || state.jump.is_some() {
        ui.ctx().request_discard("a panel control moved the window");
        ui.ctx().request_repaint();
    }
    if let Some(sought) = find {
        match sought {
            Some(Sought { query, lane, axis }) => {
                let labels = r.lanes[lane].labels.clone();
                state.panel.unsought = r.find_matches(lane, axis, query, labels).err();
            }
            None => r.drop_find(),
        }
        decode.wake();
        // Drawn again, for this frame's List is still the last find's.
        ui.ctx()
            .request_discard("the Find box asked for another find");
        ui.ctx().request_repaint();
    }
    // A tab's span, decoded on the worker; one the decode refuses the List puts it back on the
    // window.
    if let Some(asked) = ask {
        match asked {
            Some((tab, k, axis)) => {
                if r.list_span(tab, k, axis).is_err() {
                    r.drop_list();
                    match (tab, &mut state.panel.windowed) {
                        (SpanFor::List, _) => state.panel.span = None,
                        (SpanFor::Text, windowed) => {
                            windowed.iter_mut().for_each(|t| t.refused = true);
                        }
                    }
                }
            }
            None => r.drop_list(),
        }
        decode.wake();
        ui.ctx().request_repaint();
    }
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
    // The recording's tables in place of the reader's analyses, or the reader's back.
    if let Some(on) = state.dialog.switch.take() {
        let to = match on {
            true => Some(recorded.clone()),
            false => mine.clone(),
        };
        if let Some(to) = to {
            let theirs = recipe.clone();
            let carried = carry(r, &state.panel);
            let afresh = r.take_recipe(recipe, &to, refused, registry);
            let made = refused.is_none() && afresh.is_none() && *recipe != theirs;
            if refused.is_none() {
                match on {
                    true => {
                        mine.get_or_insert(theirs);
                    }
                    false => *mine = None,
                }
            }
            drop(g);
            if let Some(to) = afresh {
                state.panel.forget();
                state.reselect = carried;
                decode.rebuild(to);
            } else {
                if made {
                    state.hold_selection();
                }
                decode.wake();
            }
            ui.ctx().request_repaint();
            return;
        }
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
    let carried = carry(r, &state.panel);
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
    match rebound {
        Some(without) => {
            state.panel.forget();
            state.reselect = carried;
            decode.rebuild(without);
        }
        None => {
            if made {
                state.hold_selection();
            }
            decode.wake();
        }
    }
    ui.ctx().request_repaint();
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

    /// The side panel in room of the host's own, which it fills: after the graph drew with
    /// `Place::Host`, in the same frame. It has no control to put it away, which is the host's.
    /// An item chosen in it comes into view as one in a panel the graph places does.
    pub fn panel(&self, ui: &mut Ui, state: &mut DecodeState, palette: &Palette) {
        let (marks, back) = (state.marks.clone(), state.back.unwrap_or(ui.scope_id()));
        panel(ui, self, state, palette, Seat::Filling, marks, back);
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

/// The analyses `order` lists that read what analysis `k` reads, its own place among them: those
/// reading the same analysis, or the wire analyses.
fn siblings(r: &Running, order: &[usize], k: usize) -> Vec<usize> {
    let reads = r.lanes[k].reads;
    (order.iter().copied())
        .filter(|&j| r.lanes[j].reads == reads)
        .collect()
}

/// A track's name, as its controls take it: its lane, its analysis's id and the name; where the
/// track is drawn, and its first row's label; its place among its siblings, where known, how many
/// they are, and whether its grip's dots are drawn.
struct Named<'a> {
    lane: usize,
    id: &'a str,
    label: &'a str,
    rect: Rect,
    row_name: Option<Rect>,
    place: Option<usize>,
    count: usize,
    dots: bool,
}

/// A track's ⋯ over its name's row, in points wide.
const MORE: f32 = 24.0;

/// The id of the controls over the name of the track of analysis `id`, under which its grip's and
/// its ⋯'s are.
fn name_id(ui: &Ui, id: &str) -> Id {
    ui.make_persistent_id(("tickwave track name", id))
}

fn grip_id(ui: &Ui, id: &str) -> Id {
    name_id(ui, id).with("grip")
}

/// A track's controls over its name, which ask their changes of `dialog`: the name, a button that
/// opens its dialog; where it has siblings, a grip at the name's left, which a drag up or down
/// moves among them (`Tracks::order`), as do the up and down arrows while it has the focus; and a ⋯
/// after the name with Move up and Move down, each disabled at its end of the siblings, and Remove.
/// The ⋯ shows over the name's row's label while the pointer is over the row, or a control of the
/// three has the focus, so the name stays whole; that label is covered whole where the ⋯ reaches
/// it, rather than a piece of it left showing past it.
fn name_controls(ui: &mut Ui, palette: &Palette, named: &Named<'_>, dialog: &mut DialogState) {
    let Named {
        lane,
        id,
        label,
        rect,
        row_name,
        place,
        count,
        dots,
    } = *named;
    let name = track::name_rect(ui, palette, rect, label);
    let more_left = name.right() + 2.0;
    let row = Rect::from_min_max(
        pos2(rect.left(), name.center().y - track::ROW / 2.0),
        pos2(more_left + MORE, name.center().y + track::ROW / 2.0),
    );
    let base = name_id(ui, id);
    let (grip_id, more_id) = (base.with("grip"), base.with("more"));
    let ctx = ui.ctx().clone();
    let shown = ui.rect_contains_pointer(row)
        || ui.memory(|m| [base, grip_id, more_id].iter().any(|&i| m.has_focus(i)))
        || Popup::is_id_open(&ctx, more_id.with("popup"))
        || ctx.is_being_dragged(grip_id);
    let n = ui.interact(name.expand2(vec2(2.0, 1.0)), base, Sense::click());
    n.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    // Hue-free: the ink's wash under the pointer, an ink ring for the focus.
    if n.hovered() {
        ui.painter().rect_filled(n.rect, 4.0, palette.wash);
    }
    let ring = Stroke::new(1.5, palette.ink);
    if n.has_focus() {
        ui.painter()
            .rect_stroke(n.rect, 4.0, ring, StrokeKind::Outside);
    }
    let n = n.on_hover_text(format!("{label}: its ports and settings"));
    if n.clicked() {
        dialog.edit(id, base);
    }
    let inset = |r: Rect| r.shrink2(vec2(0.0, 2.0));
    if count > 1 {
        let grip_rect = inset(Rect::from_min_max(
            row.min,
            pos2(n.rect.left(), row.bottom()),
        ));
        let g = ui.interact(grip_rect, grip_id, Sense::click_and_drag());
        g.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Move {label}")));
        if dots {
            let at = pos2(rect.left() + grip::DOTS / 2.0, row.center().y);
            let lit = g.hovered() || g.dragged() || g.has_focus();
            grip::dots(palette, ui.painter(), at, lit);
        }
        if g.has_focus() {
            ui.painter()
                .rect_stroke(grip_rect, 4.0, ring, StrokeKind::Inside);
            // The arrows move the track, not the focus.
            let filter = EventFilter {
                vertical_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(grip_id, filter));
            let [up, down] =
                [Key::ArrowUp, Key::ArrowDown].map(|key| KEYS.take(ui.ctx(), keys::TRACK, key));
            if let Some(k) = place {
                if up && k > 0 {
                    dialog.change = Some(Change::Move(lane, k - 1));
                }
                if down && k + 1 < count {
                    dialog.change = Some(Change::Move(lane, k + 1));
                }
            }
        }
        if g.dragged() {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        } else if g.hovered() {
            ctx.set_cursor_icon(CursorIcon::Grab);
        }
        g.on_hover_ui(|ui| {
            // As `on_hover_text` lays a tooltip out, in the font its words take.
            ui.set_max_width(ui.spacing().tooltip_width);
            let font = egui::FontSelection::Default.resolve(ui.style());
            let keys = match keyboard::draws_arrows(ui, &font) {
                true => "\u{2191} or \u{2193}",
                false => "the up or down arrow",
            };
            ui.label(format!("Move {label}: drag it up or down, or press {keys}"));
        });
    }
    if !shown {
        return;
    }
    if let Some(r) = row_name.filter(|r| r.left() < more_left + MORE) {
        // The names stand on the host's own ground.
        let ground = ui.visuals().panel_fill;
        ui.painter()
            .rect_filled(r.expand2(vec2(0.0, 1.0)), 0.0, ground);
    }
    let more_rect = inset(Rect::from_min_max(
        pos2(more_left, row.top()),
        row.right_bottom(),
    ));
    let m = ui.interact(more_rect, more_id, Sense::click());
    m.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("More for {label}")));
    // Filled, so the label under it doesn't show through; its sign drawn, not set in the host's
    // font.
    let p = ui.painter();
    p.rect_filled(more_rect, 4.0, palette.raised);
    let edge = Stroke::new(1.0, palette.hair);
    p.rect_stroke(more_rect, 4.0, edge, StrokeKind::Inside);
    for x in [-4.0, 0.0, 4.0] {
        p.circle_filled(more_rect.center() + vec2(x, 0.0), 1.0, palette.ink);
    }
    if m.has_focus() {
        ui.painter()
            .rect_stroke(more_rect, 4.0, ring, StrokeKind::Outside);
    }
    Popup::menu(&m).show(|ui| {
        let up = place.and_then(|k| k.checked_sub(1));
        let down = place.map(|k| k + 1).filter(|&k| k < count);
        for (to, says) in [(up, "Move up"), (down, "Move down")] {
            if menu_item(ui, to.is_some(), Button::new(says)) {
                dialog.change = to.map(|to| Change::Move(lane, to));
            }
        }
        let remove = ui.button("Remove");
        if remove
            .on_hover_text(format!("Remove {label}, and every decoder that reads it"))
            .clicked()
        {
            dialog.change = Some(Change::Remove(lane));
            ui.close();
        }
    });
    m.on_hover_text(format!("More for {label}"));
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
