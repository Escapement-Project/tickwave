//! A decode view's analyses on a worker thread, and the widget that draws them. `Decode` binds a
//! recipe over a recording, as `present`'s `decoding::Running` holds it, and steps its host on a
//! thread of its own. `Graph::decoded` draws the analyses under a graph, and its side panel's
//! Decoders tab changes them: a setting changed decodes the analysis's chain again, a decoder
//! added joins the host, and one removed binds the recipe again without it. A span the panel's
//! List asks for is decoded on the same worker, in a chain of its own (`Running::list_span`).

use crate::graph::{CitedLook, CitedMarker, DecodedPaint, Graph, Shown};
use crate::palette::Palette;
use crate::panel::{Analysis as PanelAnalysis, Configured, Panel, PanelState, Spans, Stack, Tab};
use crate::state::Window;
use crate::track::{self, Track, decoder_roles, driver_paints, track_height};
use egui::{Response, Ui, Widget};
use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_present::decoding::Open;
use escapement_tickwave_present::decoding::cite::{Look, Marker};
use escapement_tickwave_view::Recording;
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{JoinHandle, Thread};
use std::time::Instant;

pub use escapement_tickwave_present::decoding::{
    AHEAD_AT_MOST, BindFailure, DecodeOptions, Reached, WINDOW_ITEMS_AT_MOST,
};
pub(crate) use escapement_tickwave_present::decoding::{
    Asked, Change, Running, Taking, bring, tab_added,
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
    /// Why binding or a turn was refused.
    Refused(String),
    /// Released, until `reopen`.
    Released,
}

/// A recording's analyses, as a recipe names them, decoded on a worker thread. Send and Sync: a
/// host keeps it beside its `Viewer`, and may call `release` and `reopen` from another thread.
pub struct Decode {
    shared: Arc<Shared>,
    open: Arc<Open>,
    registry: Arc<Registry>,
    ctx: egui::Context,
    options: DecodeOptions,
    worker: Mutex<Option<(JoinHandle<()>, Thread)>>,
}

struct Shared {
    inner: Mutex<Inner>,
    /// The UI waits for `inner`: the worker leaves it be between steps.
    wants: AtomicBool,
    stop: AtomicBool,
    /// The window the view shows, each frame.
    asked: Mutex<Option<Asked>>,
}

pub(crate) struct Inner {
    pub(crate) phase: Phase,
    /// The window last asked for, kept across a reopen.
    shown: Option<Asked>,
    /// The analyses as the reader has them, which a reopen binds.
    recipe: Recipe,
    /// The analyses as the decode was started with them, the recording's tables: what the Decoders
    /// tab marks a setting against, and what its "Use the recording's settings" takes.
    started: Recipe,
    /// The reader's analyses, kept while "Use the recording's settings" has the recording's in their
    /// place, for "Use my settings" to put back. Any other change lets them go.
    mine: Option<Recipe>,
    /// Why the last change the Decoders tab asked for was refused.
    refused: Option<String>,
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
        let d = Self {
            shared: Arc::new(Shared {
                inner: Mutex::new(Inner {
                    phase: Phase::Binding,
                    shown: None,
                    started: recipe.clone(),
                    recipe,
                    mine: None,
                    refused: None,
                }),
                wants: AtomicBool::new(false),
                stop: AtomicBool::new(false),
                asked: Mutex::new(None),
            }),
            open: Arc::new(open),
            registry: Arc::new(registry),
            ctx: ctx.clone(),
            options,
            worker: Mutex::new(None),
        };
        d.spawn(None);
        d
    }

    /// Runs a worker; with a host bound already, from it, else binding first.
    fn spawn(&self, bound: Option<Running>) {
        let shared = Arc::clone(&self.shared);
        let (open, registry) = (Arc::clone(&self.open), Arc::clone(&self.registry));
        let (ctx, options) = (self.ctx.clone(), self.options.clone());
        shared.stop.store(false, Ordering::Release);
        let handle = std::thread::Builder::new()
            .name("tickwave decode".into())
            .spawn(move || {
                let bind = || {
                    let recipe = lock(&shared).recipe.clone();
                    Running::bind(&*open, &registry, &recipe, &options)
                };
                work(&shared, bound.map_or_else(bind, Ok), &ctx, &options);
            })
            .expect("the decode worker starts");
        let thread = handle.thread().clone();
        *self.lock_worker() = Some((handle, thread));
    }

    fn lock_worker(&self) -> MutexGuard<'_, Option<(JoinHandle<()>, Thread)>> {
        self.worker.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Stops the worker after the step under way and waits for it.
    fn stop(&self) {
        self.shared.stop.store(true, Ordering::Release);
        let worker = self.lock_worker().take();
        if let Some((handle, thread)) = worker {
            thread.unpark();
            let _ = handle.join();
        }
    }

    /// Lets go of the file, as `Viewer::release` does: stops the worker after the step under way
    /// and drops the host, its checkpoints with it. The tracks draw nothing until `reopen`.
    pub fn release(&self) {
        self.stop();
        self.lock().phase = Phase::Released;
    }

    /// Opens the recording and binds the recipe again, on the calling thread, and starts the
    /// pass from the beginning.
    pub fn reopen(&self) -> Result<(), BindFailure> {
        self.stop();
        let recipe = self.lock().recipe.clone();
        match Running::bind(&*self.open, &self.registry, &recipe, &self.options) {
            Ok(bound) => {
                self.lock().phase = Phase::Binding;
                self.spawn(Some(bound));
                Ok(())
            }
            Err(why) => {
                self.lock().phase = Phase::Refused(why.clone());
                Err(why.into())
            }
        }
    }

    /// The recipe as the reader has it: the one started with, as the Decoders tab changed it.
    pub fn recipe(&self) -> Recipe {
        self.lock().recipe.clone()
    }

    /// Binds `recipe` in place of the one bound, on the worker, from the beginning.
    fn rebuild(&self, recipe: Recipe) {
        self.stop();
        let mut g = self.lock();
        (g.phase, g.recipe, g.refused) = (Phase::Binding, recipe, None);
        drop(g);
        self.spawn(None);
    }

    /// Wakes the worker, parked where it had nothing to run.
    pub(crate) fn wake(&self) {
        if let Some((_, thread)) = self.lock_worker().as_ref() {
            thread.unpark();
        }
    }

    /// Where decoding stands. An analysis whose chain the recording's decode record gives whole
    /// runs no pass, and has finished at the recording's end.
    pub fn progress(&self) -> Progress {
        let g = self.lock();
        match &g.phase {
            Phase::Binding => Progress::Binding,
            Phase::Refused(why) => Progress::Refused(why.clone()),
            Phase::Released => Progress::Released,
            Phase::Running(r) => {
                Progress::Running((0..r.lanes.len()).map(|k| r.reached(k)).collect())
            }
        }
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

    /// Hands the worker the window the view shows, on the axis, over a plot `width` points wide,
    /// the axis's ticks `per_second` a second.
    pub(crate) fn show(&self, window: Range<i64>, width: f32, per_second: f64) {
        let mut asked = self.shared.asked.lock().unwrap_or_else(|e| e.into_inner());
        *asked = Some(Asked {
            window,
            width,
            per_second,
        });
        drop(asked);
        self.wake();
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
        self.stop();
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

/// The worker: runs the host `bound` gave, or shows why there is none, stepping it until stopped,
/// taking in the window the view asks for and what the forward pass tallied after each step. It
/// parks while nothing runs.
fn work(
    shared: &Shared,
    bound: Result<Running, String>,
    ctx: &egui::Context,
    options: &DecodeOptions,
) {
    let running = match bound {
        Ok(r) => r,
        Err(why) => {
            lock(shared).phase = Phase::Refused(why);
            ctx.request_repaint();
            return;
        }
    };
    let mut g = lock(shared);
    g.phase = Phase::Running(Box::new(running));
    let shown = g.shown.clone();
    drop(g);
    if let Some(s) = shown {
        let mut asked = shared.asked.lock().unwrap_or_else(|e| e.into_inner());
        asked.get_or_insert(s);
    }
    ctx.request_repaint();
    let mut repainted = Instant::now();
    loop {
        while shared.wants.load(Ordering::Acquire) {
            std::thread::yield_now();
        }
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        let asked = (shared.asked.lock().unwrap_or_else(|e| e.into_inner())).take();
        let mut g = lock(shared);
        if let Some(a) = &asked {
            g.shown = Some(a.clone());
        }
        let Phase::Running(r) = &mut g.phase else {
            return;
        };
        if let Some(a) = asked
            && let Err(why) = r.ask(&a)
        {
            g.phase = Phase::Refused(why);
            ctx.request_repaint();
            return;
        }
        let ran = match r.host.step() {
            Ok(ran) => ran,
            Err(why) => {
                g.phase = Phase::Refused(why.to_string());
                ctx.request_repaint();
                return;
            }
        };
        let drawn = r.after_step();
        drop(g);
        if drawn {
            ctx.request_repaint();
        } else if repainted.elapsed() >= options.repaint_every {
            ctx.request_repaint();
            repainted = Instant::now();
        }
        if !ran {
            ctx.request_repaint();
            std::thread::park();
        }
    }
}

fn lock(shared: &Shared) -> MutexGuard<'_, Inner> {
    shared.inner.lock().unwrap_or_else(|e| e.into_inner())
}

/// A decode view's state, which its host owns, as it owns a graph's `ViewState`.
#[derive(Clone, Debug, Default)]
pub struct DecodeState {
    pub panel: PanelState,
    /// What the graph drew last frame, where this frame's decoded paint comes from.
    shown: Option<Shown>,
    /// The window a panel control asked for, to bring its item into view: set on the graph's view
    /// state before the graph draws again.
    jump: Option<Range<i64>>,
    /// A column a click on a crowded track asked to zoom in on, while it does.
    zoom: Option<Zoom>,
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

impl DecodeState {
    /// Whether a panel control's window waits to be set.
    #[cfg(test)]
    pub(crate) fn jumping(&self) -> bool {
        self.jump.is_some()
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
/// without easing. A click on a track selects what the plot already shows, and moves nothing.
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
    /// The decoded tracks' height as `state` leaves them, item spacing included: for a host that
    /// lays out before it draws.
    pub fn tracks_height(&self, _state: &DecodeState) -> f32 {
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
        if let Some(window) = state.jump.take() {
            graph.state_mut().window = Window::At(window);
        }
        // What the panel's List can list besides the window, as the graph had them last frame.
        let marks = Marks {
            selection: graph.state_mut().selection.clone(),
            cursors,
        };
        let (viewer, palette) = graph.borrows();
        let timebase = viewer.recording(|r| r.timebase());
        let place = match place {
            Place::Beside(w) if !Panel::fits_beside(ui.available_width(), w) => Place::Under(UNDER),
            p => p,
        };
        match place {
            Place::Beside(w) => {
                ui.horizontal_top(|ui| {
                    let reserved = Panel::reserved(&state.panel, w);
                    let gap = ui.spacing().item_spacing.x;
                    let response = (ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - reserved - gap);
                        tracked(ui, graph, decode, state, painted)
                    }))
                    .inner;
                    panel(ui, decode, state, palette, timebase, w, None, marks);
                    response
                })
                .inner
            }
            Place::Under(h) => {
                let response = tracked(ui, graph, decode, state, painted);
                panel(
                    ui,
                    decode,
                    state,
                    palette,
                    timebase,
                    ui.available_width(),
                    Some(h),
                    marks,
                );
                response
            }
            Place::Nowhere => tracked(ui, graph, decode, state, painted),
        }
    }
}

/// The graph, then a track for each analysis on its time axis.
fn tracked(
    ui: &mut Ui,
    graph: Graph<'_>,
    decode: &Decode,
    state: &mut DecodeState,
    painted: Option<&[String]>,
) -> Response {
    let (viewer, palette) = graph.borrows();
    let (mut gutter, mut cited, mut sets) = (0.0f32, vec![], vec![]);
    let g = decode.lock();
    if let Phase::Running(r) = &g.phase {
        for lane in &r.lanes {
            gutter = gutter.max(track::gutter(ui, palette, &lane.name, &lane.schema));
        }
        cited = (r.cited_markers().into_iter()).map(cited_marker).collect();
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
        if let Some(s) = &state.shown {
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
    let paints: Vec<DecodedPaint<'_>> = (sets.iter())
        .map(|(paints, channels, roles, provisional)| DecodedPaint {
            paints,
            channels,
            roles,
            provisional: *provisional,
        })
        .collect();
    let graph = graph.decoded_paint(&paints).cited(&cited).gutter(gutter);
    let response = ui.add(graph);
    let Some(shown) = Graph::shown(&response) else {
        return response;
    };
    let tb = viewer.recording(|r| r.timebase());
    let per_second = tb.num() as f64 / tb.den() as f64;
    decode.show(
        shown.window.clone(),
        shown.plot.end - shown.plot.start,
        per_second,
    );
    let g = decode.lock();
    if let Phase::Running(r) = &g.phase {
        for k in r.stack_order() {
            let lane = &r.lanes[k];
            let src = r.source(k, &shown.window);
            let selected = (state.panel.selected)
                .filter(|(s, _)| *s == k)
                .map(|(_, id)| id);
            let track = Track::new(
                &shown,
                &lane.name,
                &lane.schema,
                src.items,
                src.density,
                &lane.labels,
                palette,
                lane.map,
            )
            .settled(src.settled)
            .lost(src.lost)
            .parts(lane.reads.is_none())
            .provisional(src.provisional)
            .summaries(r.summaries_of(k).map(|s| s.items()))
            .to_counts(src.to_counts)
            .selected(selected)
            .lit(state.panel.lit)
            .timebase(tb);
            let r = ui.add(track);
            if let Some(id) = Track::clicked(&r) {
                state.panel.selected = Some((k, id));
                // The Decoders tab shows nothing of an item; the List and the Text follow the
                // selection where they show.
                if state.panel.tab == Tab::Decoders {
                    state.panel.tab = Tab::Selected;
                }
            }
            if let Some(at) = Track::zoomed(&r) {
                state.zoom = Some(Zoom {
                    lane: k,
                    at,
                    left: ZOOM_ROUNDS,
                    shown: Some(shown.window.clone()),
                });
            }
        }
        if let Some(z) = state.zoom.take() {
            let width = shown.plot.end - shown.plot.start;
            state.zoom = zoomed(r, z, &shown.window, width, per_second, &mut state.jump);
            if state.jump.is_some() {
                ui.ctx().request_discard("a click zoomed in on a column");
                ui.ctx().request_repaint();
            }
        }
    }
    drop(g);
    state.shown = Some(shown);
    response
}

/// A step of `z` over the window the graph shows, `width` points wide: once lane `z.lane`'s chain
/// has drawn it, the next window where its track still counts its items there, set in `jump`;
/// what is left of `z`, none once it is done or the reader has moved on.
fn zoomed(
    r: &Running,
    mut z: Zoom,
    window: &Range<i64>,
    width: f32,
    per_second: f64,
    jump: &mut Option<Range<i64>>,
) -> Option<Zoom> {
    match &z.shown {
        None => z.shown = Some(window.clone()),
        Some(w) if w != window => return None,
        Some(_) => {}
    }
    let root = r.lanes[z.lane].root;
    let deriving = (r.chains[root].pending.as_ref())
        .is_some_and(|c| c.axis.start <= window.start && window.end <= c.axis.end);
    if deriving {
        return Some(z);
    }
    let src = r.source(z.lane, window);
    if !(src.to_counts || src.density.crowded(window, width)) || z.left == 0 {
        return None;
    }
    let asked = Asked {
        window: window.clone(),
        width,
        per_second,
    };
    let to = r.window_apart(z.lane, z.at, &asked);
    if to == *window {
        return None;
    }
    *jump = Some(to);
    z.left -= 1;
    z.shown = None;
    Some(z)
}

/// The marks on the graph the panel's List can list the span of: the graph's selection, and the
/// host's cursors, from A to B.
struct Marks {
    selection: Option<Range<i64>>,
    cursors: Option<Range<i64>>,
}

/// The side panel over what the tracks drew, `width` wide, beside the plot or `under` it; then
/// what a control in it asked for.
#[expect(clippy::too_many_arguments, reason = "each is the panel's own")]
fn panel(
    ui: &mut Ui,
    decode: &Decode,
    state: &mut DecodeState,
    palette: &Palette,
    timebase: Ratio,
    width: f32,
    under: Option<f32>,
    marks: Marks,
) {
    let mut g = decode.lock();
    let Inner {
        phase,
        recipe,
        started,
        mine,
        refused,
        ..
    } = &mut *g;
    let Phase::Running(r) = phase else {
        return;
    };
    let Some(window) = state.shown.as_ref().map(|s| s.window.clone()) else {
        return;
    };
    // With nothing decoded, the only tab with anything to show.
    if r.lanes.is_empty() {
        state.panel.tab = Tab::Decoders;
    }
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
            }
        })
        .collect();
    let configured = (r.lanes.iter().enumerate())
        .map(|(k, l)| {
            let id = r.host.name(l.id);
            let inputs =
                (recipe.analyses.iter().find(|a| a.id == id)).map_or(&[][..], |a| &a.inputs);
            let done = r.done(k);
            let items = r.items(k);
            Configured {
                id,
                inputs,
                label: &l.name,
                definition: r.host.definition(l.id),
                bound: r.host.settings(l.id),
                reads: l.reads,
                done,
                items,
                record: r.recorded(k),
                record_said: r.recorded_plainly(k),
                why_none: r.why_none(k),
                recorded: r.settings_in_bound(k, started).unwrap_or_default(),
            }
        })
        .collect();
    let mut change = None;
    let mut switch = None;
    let registry = &decode.registry;
    let stack = Stack {
        analyses: configured,
        registry,
        channels: &r.channels,
        refused: refused.as_deref(),
        change: &mut change,
        cited: r.cited_lines(),
        running: r,
        recipe,
        mine: mine.is_some(),
        tables: !started.analyses.is_empty(),
        differs: r.recipe_differs(started, recipe),
        switch: &mut switch,
    };
    // The selected item's span, where it is a summary with a length, as the List's dropdown offers
    // it: a session, say.
    let item = state.panel.selected.and_then(|(k, id)| {
        let lane = r.lanes.get(k)?;
        let kind = lane.schema.kind(id.kind).filter(|k| k.summary)?;
        let item = analyses[k].store.items().get(&id)?;
        let (start, end) = (item.start, item.end?);
        let span = lane.map.axis_saturating(start)..lane.map.axis_saturating(end);
        (span.end > span.start).then(|| (kind.name.to_string(), span))
    });
    let mut ask = None;
    let spans = Spans {
        selection: marks.selection,
        cursors: marks.cursors,
        item,
        listing: r.listed(),
        store: (state.panel.span.as_ref()).and_then(|s| r.listed_store(s.lane)),
        at_most: r.list_at_most(),
        ask: &mut ask,
    };
    let map = r.lanes.first().map_or(Mapping::IDENTITY, |l| l.map);
    let p = Panel::new(palette, &mut state.panel, &analyses, width, timebase, map)
        .stack(stack)
        .spans(spans);
    let response = ui.add(match under {
        Some(h) => p.under(h),
        None => p,
    });
    // An item a panel control chose, where the window does not show it whole: the window that
    // brings it into view, set before the graph draws again. The panel draws after the graph, so
    // this frame is drawn once more, which sends the new window's queries a frame sooner; a host
    // that allows egui one pass gets it next frame. A row of the List's span may lie outside the
    // window's items.
    let chosen = Panel::went(&response).and_then(|(k, id)| {
        let item = (analyses.get(k)?.store.items().get(&id))
            .or_else(|| r.listed_store(k)?.items().get(&id))?;
        let map = r.lanes[k].map;
        let end = item.end.unwrap_or(item.start);
        Some(map.axis_saturating(item.start)..map.axis_saturating(end))
    });
    // Zoomed to the selected item: its span with a quarter of its length either side; an item
    // with no length keeps the window's span about its start.
    let framed = std::mem::take(&mut state.panel.frame)
        .then_some(state.panel.selected)
        .flatten()
        .and_then(|(k, id)| {
            let item = analyses.get(k)?.store.items().get(&id)?;
            let map = r.lanes[k].map;
            let end = item.end.unwrap_or(item.start);
            let (start, end) = (map.axis_saturating(item.start), map.axis_saturating(end));
            let length = end - start;
            let span = if length > 0 {
                length + length / 2
            } else {
                window.end - window.start
            };
            let at = start + length / 2 - span / 2;
            Some(at..at + span)
        });
    if let Some(to) = framed.or_else(|| chosen.and_then(|item| bring(&window, item))) {
        state.jump = Some(to);
        ui.ctx().request_discard("a panel control moved the window");
        ui.ctx().request_repaint();
    }
    // The List's span, decoded on the worker; one the decode refuses puts the List back on the
    // window.
    if let Some(asked) = ask {
        let listing = asked.is_some_and(|(k, axis)| r.list_span(k, axis).is_ok());
        if !listing {
            r.drop_list();
            state.panel.span = None;
        }
        decode.wake();
        ui.ctx().request_repaint();
    }
    // The recording's tables in place of the reader's analyses, or the reader's back.
    if let Some(on) = switch {
        let to = match on {
            true => Some(started.clone()),
            false => mine.clone(),
        };
        if let Some(to) = to {
            let theirs = recipe.clone();
            let afresh = take(r, recipe, &to, refused, registry);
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
                decode.rebuild(to);
            } else {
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
        Change::Add(added) => match tab_added(recipe, &added, registry) {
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
    let rebound = r.apply(change, recipe, refused, &decode.registry);
    // A change of the reader's own lets go of what "Use the recording's settings" kept.
    if refused.is_none() {
        *mine = None;
    }
    drop(g);
    match rebound {
        Some(without) => {
            state.panel.forget();
            decode.rebuild(without);
        }
        None => decode.wake(),
    }
    ui.ctx().request_repaint();
}

/// Takes recipe `to` in place of `recipe`, the analyses as the reader has them, as the Decoders
/// tab's "Use the recording's settings" does, every table checked first
/// (`Running::recipe_changes`): the settings that differ and the analyses added a change at a time,
/// or where `to` leaves one out or binds one otherwise, `to` back, for the host to bind afresh. Why
/// it was refused goes in `refused`.
fn take(
    r: &mut Running,
    recipe: &mut Recipe,
    to: &Recipe,
    refused: &mut Option<String>,
    registry: &Registry,
) -> Option<Recipe> {
    *refused = None;
    let changes = match r.recipe_changes(recipe, to) {
        Ok(Taking::Changes(changes)) => changes,
        Ok(Taking::Afresh) => return Some(to.clone()),
        Err(why) => {
            *refused = Some(why);
            return None;
        }
    };
    for change in changes {
        if let Some(afresh) = r.apply(change, recipe, refused, registry) {
            return Some(afresh);
        }
        if refused.is_some() {
            break;
        }
    }
    None
}

/// An alias's marker as the graph draws it.
fn cited_marker(m: Marker) -> CitedMarker {
    CitedMarker {
        tick: m.tick,
        arrival: m.arrival,
        text: m.text,
        look: match m.look {
            Look::Current => CitedLook::Current,
            Look::Pending => CitedLook::Pending,
            Look::Missing => CitedLook::Missing,
        },
        hover: m.hover,
    }
}
