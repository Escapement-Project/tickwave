//! A decode view's analyses as a recipe binds them over a recording: the host's forward pass,
//! what each analysis draws, the window chains a view derives, the recording's decode record where
//! it is current, the sidecar's aliases of decoded items, a persistence view's walk over a span
//! (`walk_span`), which `persist::Feed` hands to its fold, and what a reader finds in the whole
//! capture (`find_matches`), its errors among it (`find_errors`). A host runs it where it chooses, as
//! egui's `Decode` runs it on a worker thread: it steps the host and calls `after_step`, hands it
//! the window its view shows with `ask`, and reads what each analysis draws with `source`. A host
//! whose frames read what it holds makes the reads itself, apart from it (`read_apart`).
//!
//! The forward pass keeps no items. Each analysis's tally of what it decoded, counted as items
//! close, draws zoomed out; zoomed in, the window the view shows and a width either side of it
//! is derived again in a window chain from the nearest checkpoint before it, whose items the
//! tracks and the panel read. The chain a new one replaces stays drawn until the new one is.
//!
//! A recording's decode record (DECODE-RECORD.md) stands in for the pass where it is
//! current, as "Using a record" says: read head first, an analysis's density overview draws
//! zoomed out and its summaries at once, a chain's windows derive from the record's checkpoints,
//! fetched as a window needs one, and a chain the record gives whole is held at its start, so no
//! forward pass runs over it. A chain it doesn't give whole runs the pass, and a reader's change
//! reads the record again for the analyses as changed.

mod aside;
pub mod cite;
mod foot;
pub mod given;
mod kept;
mod laid;
mod offers;
mod part;
pub mod persist;
mod reads;
mod search;
pub mod settings;
#[cfg(test)]
mod stops;
mod walk;
mod wrongs;

pub use foot::{Count, Entry, Opens, foot};
pub use offers::{Adds, Offer};
pub use part::{Had, Keeps, rows_in};
pub use reads::{Own, Read, ReadOf, Unread};
pub use search::{Common, Group, Hit, Search, SearchFor, SearchPlan};
pub use walk::Walked;
pub use wrongs::Wrongs;

use crate::find::RowsOf;
use crate::text::label_targets;
use crate::{Density, Labels, Reach, condition, driver_paint, time};
use escapement_tickwave_decode::recipe::{self, Analysis as Planned, Recipe, Registry};
use escapement_tickwave_decode::record::{HOST_VERSION, Reading};
use escapement_tickwave_decode::{
    AnalysisId, Bound, Decimal, Definition, Derived, FieldType, Host, HostOptions, Id, Item,
    Keeping, KindId, Notation, PortDecl, ReadError, RunId, RunView, Schema, Setting, SettingDecl,
    SettingId, SettingType, Span, StopReason, StoppedAt, Store, Tick, Time, WindowId, grouped,
};
use escapement_tickwave_view::format::annotations::Pending;
use escapement_tickwave_view::format::annotations::analyses::generator_named;
use escapement_tickwave_view::format::decode_record::{self as rec, Expect};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::{ChannelKind, Error, Recording};
use escapement_tickwave_words::{tr, tr_in, tr_n};
use reads::{Apart, Blocks, NotYet};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

/// Why opening the recording failed, or binding a recipe over it: a read that failed is the view
/// crate's `Error::Io`.
pub type BindFailure = Box<dyn std::error::Error + Send + Sync>;

/// A recording of an SWD bus, for tests elsewhere in the crate.
#[cfg(test)]
pub(crate) fn a_wire() -> Vec<u8> {
    walk::tests::swd(5)
}

/// Opens the recording a decode binds its recipe over, each time it binds.
pub type Open = dyn Fn() -> Result<Arc<Recording>, BindFailure> + Send + Sync;

/// The most items a window may hold, by the tally's count, for a chain to derive it; a window
/// with more draws as the tally's density.
pub const WINDOW_ITEMS_AT_MOST: u64 = 50_000;

/// The longest window a chain derives ahead of the forward pass, from a local start: the tally
/// cannot say how many items a window it has not reached holds, so a longer one waits for it.
pub const AHEAD_AT_MOST: Duration = Duration::from_millis(10);

/// The most items a span decoded for a list may hold: every analysis of its chain
/// counted together, or of a longer one, the rows it shows (`Running::list_rows`).
/// About 95 MB of a decode worker's memory, at the 650 bytes an item held that the
/// 30 MHz session measured.
pub const LIST_ITEMS_AT_MOST: u64 = 150_000;

/// Where a span decoded for a list stands (`Running::list_span`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Listing {
    /// The counts don't reach the span's end yet, so nothing says how many items it holds: its
    /// derive waits for the pass.
    Waiting,
    /// About this many items, more than `DecodeOptions::list_at_most`: it decodes none.
    TooMany(u64),
    /// Being decoded, this share of the span done.
    Decoding(f64),
    /// Decoded: `Running::listed_store` holds its items.
    Listed,
}

/// A pass that nothing stopped as `Running::pass_says` has it, `done` the share settled while it
/// runs.
fn pass_says(count: u64, done: Option<f64>) -> String {
    let items = grouped(count);
    match done {
        None => tr_n!(count, "decoded: {items} items", items),
        Some(done) => tr_n!(
            count,
            "decoding, {percent} %: {items} items so far",
            percent = percent(done),
            items
        ),
    }
}

/// The share `done` of a pass in whole percent.
fn percent(done: f64) -> String {
    format!("{:.0}", (done * 100.0).floor())
}

/// A span the List decodes for itself, over lane `lane`'s chain: exactly `axis`, which is `span`
/// on the chain's timeline.
struct ListChain {
    lane: usize,
    /// What it is to show.
    rows: RowsOf,
    /// Where it is a part of a list, all of that: it has its rows alone, however few the chain
    /// holds, and reaches on while they are few.
    part_of: Option<Range<i64>>,
    /// The span it was asked for, and has the rows of.
    asked: Range<i64>,
    axis: Range<i64>,
    span: Span,
    /// The window chain deriving it, once one does. Nothing draws it.
    chain: Option<WindowId>,
    /// Its chain holds more than are decoded at once: what takes the kinds it shows out of that.
    sift: Option<Search>,
    /// Where the chain is of summaries alone, which derives no window: its items that meet the
    /// span.
    summaries: Option<Store>,
    state: Listing,
}

/// The window a view shows, on the axis, over a plot `width` points wide, its ticks
/// `per_second` a second.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub window: Range<i64>,
    pub width: f32,
    pub per_second: f64,
}

impl Asked {
    /// A window that reaches over `around` too, its items as crowded as in this one: for what a
    /// card says of an item that is shown (`moment::reach`), where that `derives`.
    pub fn reaching(&self, around: &Range<i64>) -> Self {
        let long = |w: &Range<i64>| w.end.saturating_sub(w.start).max(1) as f64;
        let window = self.window.start.min(around.start)..self.window.end.max(around.end);
        let width = f64::from(self.width) * long(&window) / long(&self.window);
        Self {
            window,
            width: width as f32,
            ..self.clone()
        }
    }
}

/// How a decode runs. `Default`: a 64 MiB checkpoint budget, a repaint at most every 100 ms while
/// the pass runs, and `LIST_ITEMS_AT_MOST` items in a span the List decodes.
#[derive(Clone, Debug)]
pub struct DecodeOptions {
    /// What the checkpoints may hold, in bytes.
    pub checkpoint_budget: usize,
    /// The least time between repaints while the pass runs.
    pub repaint_every: Duration,
    /// Whether the bind starts deriving each alias's item at once. A host that fetches what those
    /// derives read first (`Running::plan_cites`) leaves it false, and its first step starts them.
    pub cite_on_bind: bool,
    /// Whether the record's density overviews are built as ladders, a level for each scale a
    /// view draws them at. A view that shows a few items, as an inset of one does, leaves it
    /// false: each overview is its finest level alone, which counts a window's items as the ladder
    /// does, without the coarser levels' memory or the building of them.
    pub ladders: bool,
    /// The most items, parts of others included, a span decoded for a list may hold
    /// (`Running::list_span`), and a piece of a walk (`Running::walk_span`).
    pub list_at_most: u64,
    /// The span on the axis each forward pass's tally counts, where a host draws no window outside
    /// it, as a render draws one: the tally's finest buckets are a window chain's, over this span
    /// alone. None counts the whole recording.
    pub tally_within: Option<Range<i64>>,
    /// Whether the host fetches the recording's bytes ahead of what reads them: a search reads a
    /// piece only once the host has fetched its bytes (`Running::plan_search`) and says so
    /// (`Running::search_on`).
    pub fetches: bool,
    /// How long an analysis whose decoder changes goes on drawing what it drew, at most, while it
    /// has yet to decode the window: its host lets go of it then (`Running::let_go_of_kept`). None
    /// where the host keeps what it drew itself.
    pub keeps_drawn: Option<Duration>,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        Self {
            checkpoint_budget: 64 << 20,
            repaint_every: Duration::from_millis(100),
            cite_on_bind: true,
            ladders: true,
            list_at_most: LIST_ITEMS_AT_MOST,
            tally_within: None,
            fetches: false,
            keeps_drawn: None,
        }
    }
}

/// How far an analysis's forward pass has gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reached {
    /// Nothing before it on its timeline will change.
    pub settled: Tick,
    /// Where it finished, once it has.
    pub finished: Option<Tick>,
    /// Where its decoder broke a rule and was stopped, or one it's stacked on was. It gives nothing
    /// more, and never finishes.
    pub stopped: Option<Tick>,
}

impl Reached {
    /// Whether it gives nothing more: it has finished, or was stopped.
    pub fn over(&self) -> bool {
        self.finished.is_some() || self.stopped.is_some()
    }
}

/// Where an analysis's result comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The decode record, which gives its chain whole.
    Record,
    /// The forward pass, and why the record doesn't give it.
    Pass(String),
}

/// What an analysis takes from the decode record (`Running::recorded`).
enum RecordUse {
    None,
    Ignored(String),
    InUse,
    /// Its overview and summaries, its items from the pass, and why.
    Overview(Short),
    /// Its chain's checkpoints, its counts from the pass, and why.
    Checkpoints(Short),
    /// Nothing, and why.
    NotUsed(Short),
}

/// Why the decode record doesn't give an analysis whole.
enum Short {
    /// It was made with something else: what, as a clause, and what the reading says of it.
    Stale(&'static str, String),
    /// A part of it doesn't read.
    Broken(String),
    /// It doesn't give this other analysis of the chain.
    Apart(String),
    /// The chain's pass had run when it was taken.
    Ran,
}

/// Why the decode record doesn't give an analysis whole, as a clause.
fn plainly(why: &Short) -> String {
    match why {
        Short::Stale(made, _) => (*made).into(),
        Short::Broken(_) => tr!("part of the decode record doesn't read").into(),
        Short::Apart(other) => tr!(
            "the decode record doesn't give {other}, of the same chain",
            other
        ),
        Short::Ran => tr!("the decode record isn't taken once the pass has run").into(),
    }
}

/// Why an analysis comes from the pass, as a clause.
fn use_plainly(u: &RecordUse) -> String {
    match u {
        RecordUse::None => tr!("the recording has no decode record").into(),
        RecordUse::Ignored(_) => tr!("its decode record doesn't read").into(),
        RecordUse::InUse => tr!("the decode record gives it").into(),
        RecordUse::Overview(why) | RecordUse::Checkpoints(why) | RecordUse::NotUsed(why) => {
            plainly(why)
        }
    }
}

/// A recipe's analyses bound over a recording, as a view decodes and draws them.
pub struct Running {
    pub host: Host,
    pub lanes: Vec<Lane>,
    /// Each wire analysis's window chains, by the lane of its wire analysis.
    pub chains: Vec<Chains>,
    pub recording: Arc<Recording>,
    /// Its reads, where its host makes them; None where each is made as it's needed.
    apart: Option<RefCell<Apart>>,
    /// The recording's digital channels, by name: what a wire port can read.
    pub channels: Vec<String>,
    budget: usize,
    /// How the lanes' schemas have the values that a decoder leaves to the view (`write_values`).
    values: Notation,
    /// Whether the record's overviews are built as ladders (`DecodeOptions::ladders`).
    ladders: bool,
    /// The most items a span the List decodes may hold (`DecodeOptions::list_at_most`).
    list_at_most: u64,
    /// The span each pass's tally counts (`DecodeOptions::tally_within`).
    tally_within: Option<Range<i64>>,
    /// What the panel reads where no chain meets the window, as the tracks draw nothing there.
    empty: Store,
    pub record: Record,
    /// The chains a checkpoint of the record broke for, by their wire analysis's id, and why:
    /// they take none of its checkpoints again.
    broken: BTreeMap<String, String>,
    /// The last window asked for, by lane, where it left the lane's chain underived: for timing
    /// tests to tell a window drawn as counts from one still to come.
    pub skipped: Vec<Option<Range<i64>>>,
    /// The sidecar's aliases of decoded items, each as the decode resolves it into a marker.
    pub cites: Vec<cite::Cite>,
    /// The span decoded for a list, where one is.
    listing: Option<ListChain>,
    /// The span that was listed before that one (`list_rows`).
    behind: Option<ListChain>,
    /// The rows read for a file of them, and their lane (`read_rows`).
    through: Option<(usize, Search)>,
    /// The span a fold walks, where one does (`walk_span`).
    walk: Option<walk::Walk>,
    /// The stretches decoded aside from the window shown (`read_aside`).
    asides: Vec<aside::Aside>,
    /// What a reader typed finds (`find_matches`) and the capture's errors (`find_errors`), by `SearchFor`,
    /// where its host asked for them.
    searches: [Option<Search>; 2],
    /// How many searches there have been.
    searched: u64,
    /// The errors a reader expects (`expect`): each group in the order it was named.
    expected: Vec<Common>,
    /// Whether its host fetches the recording's bytes ahead (`DecodeOptions::fetches`).
    fetches: bool,
    /// What lanes draw from before their decoder changed.
    kept: kept::Kept,
    /// The analyses as bound, and the registry they bind through: what an alias's channels and
    /// measure come from.
    recipe: Recipe,
    registry: Registry,
    /// The analyses `Recipe::bind_rest` left out, and why. The host's recipe keeps them, so its
    /// tables written back lose none.
    left_out: Vec<(Planned, String)>,
    /// The names of the sidecar's generators, which the sidecar's tables may not take: an analysis
    /// the decoder dialog adds is renamed apart from them (`tab_added`), and a recipe that takes
    /// one is refused (`recipe_changes`).
    generators: Vec<String>,
}

/// The names of `recording`'s digital channels.
fn digital(recording: &Recording) -> Vec<String> {
    (recording.channels().iter())
        .filter(|c| matches!(c.kind, ChannelKind::Digital))
        .map(|c| c.name.clone())
        .collect()
}

/// The recording's decode record, as a view reads it.
pub enum Record {
    /// It places none.
    None,
    /// It places one a reader ignores, and why.
    Ignored(String),
    /// Where it lies, its head's bytes, and what the analyses as bound take of it. The reading
    /// lets the density overviews go once the lanes have drawn theirs, so a reading again opens
    /// the head again.
    Read {
        place: rec::Place,
        head: Vec<u8>,
        reading: Box<Reading>,
    },
}

impl Record {
    /// The decode record `recording` places, its head fetched, and opened, or why a reader ignores
    /// it: none where it places none. Err where the head's read failed, which says nothing of the
    /// record.
    fn head(recording: &Recording) -> Result<Option<Result<Head, String>>, Error> {
        let (place, id) = match (recording.decode_place(), recording.content_id()) {
            (None, _) => return Ok(None),
            (Some(Err(why)), _) => return Ok(Some(Err(why))),
            (_, None) => {
                let why = "the recording states no content id to hold it against";
                return Ok(Some(Err(why.into())));
            }
            (Some(Ok(place)), Some(id)) => (place, id),
        };
        if place.head > rec::HEAD_AT_MOST as u64 {
            return Ok(Some(Err(format!(
                "a head of {} bytes, longer than a record's can be",
                place.head
            ))));
        }
        let head = recording.stored(place.offset, place.head as usize)?;
        let expect = Expect::new(*id.as_bytes(), recording.length());
        let opened = rec::Opened::open(&head, place, &expect).map_err(|e| e.0);
        Ok(Some(opened.map(|o| (place, head, o))))
    }
}

/// Where a decode record lies, its head's bytes, and the head opened.
type Head = (rec::Place, Vec<u8>, rec::Opened);

/// What a read of the sidecar gave, or none of it where the sidecar doesn't read, as the viewer
/// says. Err where the read itself failed.
fn sidecars<T: Default>(read: Result<T, Error>) -> Result<T, Error> {
    match read {
        Err(e @ Error::Io(_)) => Err(e),
        read => Ok(read.unwrap_or_default()),
    }
}

/// An analysis as the view draws it.
pub struct Lane {
    pub id: AnalysisId,
    pub name: String,
    pub map: Mapping,
    /// Its decoder's, with values written as a reader has them (`Running::write_values`).
    pub schema: Schema,
    pub labels: Labels,
    /// What the forward pass decoded, tallied as items closed: what draws zoomed out.
    pub tally: Density,
    /// The forward run the tally counts; a run that replaces it counts afresh.
    run: RunId,
    /// What the last finished run before a setting changed counted, while the new one has not
    /// finished: where items lie, for deciding which windows to derive ahead of the pass.
    pub estimate: Option<Density>,
    /// The channel whose source's timeline its items are on.
    timeline: usize,
    /// The lane of the analysis it is stacked on, always an earlier one, and of the wire analysis
    /// under it all.
    pub reads: Option<usize>,
    pub root: usize,
    /// The decode record's density overview, its summaries counted, where the record gives the
    /// analysis: what draws zoomed out, in place of the tally.
    pub overview: Option<Density>,
    /// The record's summaries, where it gives them: what the lane draws and the panel reads where
    /// no chain meets the window.
    pub summaries: Option<Store>,
    /// The items of its summary kinds its forward run hands over as they close, which the lane
    /// draws where the record gives none.
    pub passed: Store,
    /// The reach of every summary item `summaries` and `passed` have taken in (`Reach::take`).
    reach: Reach,
}

impl Lane {
    /// The record's overview, else what its pass counted, or, where the pass has not `counted`
    /// what is asked about, what the pass before a setting changed counted, while that is kept.
    fn counting(&self, counted: bool) -> &Density {
        if let Some(o) = &self.overview {
            return o;
        }
        match (counted, &self.estimate) {
            (false, Some(e)) => e,
            _ => &self.tally,
        }
    }
}

/// The `schema` of a decoder with values written as `Running::write_values` says of `how`.
fn written(schema: &Schema, how: Notation) -> Schema {
    let mut out = schema.clone();
    let error = |id: KindId| schema.kind(id).is_some_and(|kind| kind.error);
    let named = label_targets(schema, error);
    for (n, kind) in out.kinds.iter_mut().enumerate() {
        let id = KindId(n as u16);
        if error(id) || named.contains(&id) {
            continue;
        }
        for field in &mut kind.fields {
            let takes = match field.ty {
                FieldType::Word { .. } => true,
                FieldType::Bits { .. } => how == Notation::Binary,
                _ => false,
            };
            if takes && matches!(field.notation, None | Some(Notation::Hex)) {
                field.notation = Some(how);
            }
        }
    }
    out
}

/// A wire analysis's window chains: the one drawn, and the one being derived to replace it. Each
/// lane takes the one being derived once its own run is ready, before the lanes stacked on it are:
/// it draws the newest chain it took (`Chains::of`), and the drawn one where it took none since.
#[derive(Default)]
pub struct Chains {
    pub drawn: Option<Chain>,
    pub pending: Option<Chain>,
    /// The window last asked for is left underived where the lanes' counts, the record's overview
    /// or the pass's tally, have counted it: they draw it, whatever chain covers it (`source`).
    pub to_counts: bool,
    /// Chains some lanes took before a newer one replaced them as pending, oldest first, each kept
    /// while a lane draws it.
    held: Vec<Chain>,
    /// Whether the pass has handed a lane of the chain summaries that `close_passed` hasn't seen.
    handed: bool,
}

impl Chains {
    /// The chain lane `k` draws: the newest it took, else the drawn one.
    pub fn of(&self, k: usize) -> Option<&Chain> {
        (self.pending.iter().chain(self.held.iter().rev()))
            .find(|c| c.taken(k))
            .or(self.drawn.as_ref())
    }
}

pub struct Chain {
    pub id: WindowId,
    /// What it derives, on its wire analysis's timeline, and the same on the axis.
    span: Span,
    pub axis: Range<i64>,
    pub provisional: bool,
    /// Each lane's density over the chain's store, by lane; None for a lane not in the chain.
    pub densities: Vec<Option<Density>>,
    /// The lanes that took it, by lane, each once its own run was ready.
    taken: Vec<bool>,
}

impl Chain {
    /// Whether lane `k` took it, to draw it before the drawn chain.
    pub fn taken(&self, k: usize) -> bool {
        self.taken.get(k).copied().unwrap_or(false)
    }
}

impl Running {
    /// Opens the recording, reads its decode record's head, and binds `recipe` over it, but for the
    /// analyses that don't bind (`left_out`), with the sidecar's aliases of decoded items and its
    /// generators' names as the recording has them. A record or a sidecar that doesn't read is gone
    /// without; a read that fails fails the bind, for its host to make again.
    pub fn bind(
        open: &Open,
        registry: &Registry,
        recipe: &Recipe,
        options: &DecodeOptions,
    ) -> Result<Self, BindFailure> {
        Self::bound(open, registry, recipe, options, None, None)
    }

    /// `bind`, with the sidecar's aliases of decoded items, each with its place in sidecar order,
    /// given where the host has resolved the sidecar already, rather than read from the
    /// recording, and the names of its `generators`.
    pub fn bind_aliased(
        open: &Open,
        registry: &Registry,
        recipe: &Recipe,
        options: &DecodeOptions,
        aliases: Option<Vec<(usize, Pending)>>,
        generators: Vec<String>,
    ) -> Result<Self, String> {
        Self::bound(open, registry, recipe, options, aliases, Some(generators))
            .map_err(|e| e.to_string())
    }

    /// `bind`, with the sidecar's aliases and its generators' names where they are given.
    fn bound(
        open: &Open,
        registry: &Registry,
        recipe: &Recipe,
        options: &DecodeOptions,
        aliases: Option<Vec<(usize, Pending)>>,
        generators: Option<Vec<String>>,
    ) -> Result<Self, BindFailure> {
        let recording = open()?;
        let head = Record::head(&recording)?;
        let aliases = aliases.map_or_else(|| sidecars(recording.decoded_aliases()), Ok)?;
        let generators = generators.map_or_else(|| sidecars(recording.generators()), Ok)?;
        // A window from the record's checkpoints takes every step until it settles, rather than
        // sharing them with the forward pass of a chain the record doesn't give. Set wherever the
        // head reads, the record current or not: it changes how soon a window draws, nothing
        // that draws.
        let mut host = HostOptions::default();
        if let Some(Ok(_)) = &head {
            host.window_steps = usize::MAX;
        }
        let recipe::Rest {
            binding: b,
            recipe,
            left_out,
        } = recipe.bind_rest(registry, &recording, &[], host);
        let mut r = Self {
            host: b.host,
            lanes: Vec::with_capacity(b.analyses.len()),
            chains: vec![],
            channels: digital(&recording),
            recording,
            apart: None,
            budget: options.checkpoint_budget,
            values: Notation::Hex,
            ladders: options.ladders,
            list_at_most: options.list_at_most,
            tally_within: options.tally_within.clone(),
            empty: Store::default(),
            record: Record::None,
            broken: BTreeMap::new(),
            skipped: vec![],
            cites: vec![],
            listing: None,
            behind: None,
            through: None,
            walk: None,
            asides: vec![],
            searches: [None, None],
            searched: 0,
            expected: vec![],
            fetches: options.fetches,
            kept: kept::Kept::new(options.keeps_drawn.is_some()),
            recipe: recipe.clone(),
            registry: registry.clone(),
            left_out,
            generators,
        };
        for a in b.analyses {
            r.lane(a)?;
        }
        r.record = match head {
            None => Record::None,
            Some(Err(why)) => Record::Ignored(why),
            Some(Ok((place, head, opened))) => Record::Read {
                place,
                head,
                reading: Box::new(Reading::new(opened, &r.host, &r.recipe)),
            },
        };
        let roots: Vec<usize> = (0..r.lanes.len())
            .filter(|&k| r.lanes[k].reads.is_none())
            .collect();
        r.take(&roots);
        r.take_aliases(aliases);
        if options.cite_on_bind {
            r.cite();
        }
        Ok(r)
    }

    /// Reads the record again for the analyses `recipe` gives, as the host binds them, after a
    /// reader's change.
    pub fn reread(&mut self, recipe: &Recipe, fresh: &[usize]) {
        let recipe = &self.without_left_out(recipe);
        self.record = match std::mem::replace(&mut self.record, Record::None) {
            Record::Read {
                place,
                head,
                reading,
            } => {
                drop(reading);
                let expect = (self.recording.content_id())
                    .map(|id| Expect::new(*id.as_bytes(), self.recording.length()));
                // The same bytes opened before, so this opens again.
                match expect.map(|e| rec::Opened::open(&head, place, &e)) {
                    Some(Ok(opened)) => Record::Read {
                        place,
                        head,
                        reading: Box::new(Reading::new(opened, &self.host, recipe)),
                    },
                    Some(Err(e)) => Record::Ignored(e.0),
                    None => Record::Ignored("the recording states no content id".into()),
                }
            }
            other => other,
        };
        self.recipe = recipe.clone();
        self.take(fresh);
        self.link_cites();
        self.reset_cites(fresh);
        self.cite();
    }

    /// Takes what the record gives the chains of wire analysis lanes `fresh`, whose forward runs
    /// are at their start: each analysis's overview and summaries, and a chain given whole is
    /// held there. A chain it no longer gives whole goes on with its pass, and a lane that loses
    /// its overview keeps it as its estimate until it has one again.
    fn take(&mut self, fresh: &[usize]) {
        let Record::Read { reading, .. } = &mut self.record else {
            return;
        };
        let ladders = self.ladders;
        for l in self.lanes.iter_mut().filter(|l| fresh.contains(&l.root)) {
            let summaries = reading.summary_store(l.id).ok();
            let overview = match (reading.density(l.id), &summaries) {
                (Ok(d), Some(s)) if ladders => {
                    Some(Density::overview(&l.schema, &d, s.items(), &l.map))
                }
                (Ok(d), Some(s)) => {
                    Some(Density::overview_finest(&l.schema, &d, s.items(), &l.map))
                }
                _ => None,
            };
            match &overview {
                Some(_) => l.estimate = None,
                None => {
                    if let Some(old) = l.overview.take() {
                        l.estimate.get_or_insert(old);
                    }
                }
            }
            if let Some(s) = &summaries {
                s.items().values().for_each(|i| l.reach.take(i));
            }
            (l.overview, l.summaries) = (overview, summaries);
        }
        // The ladders hold what the lanes draw of them; a reading again opens the head again.
        reading.forget_densities();
        for root in 0..self.lanes.len() {
            if self.lanes[root].reads.is_some() {
                continue;
            }
            let id = self.lanes[root].id;
            let (whole, held) = (self.whole(root), self.host.held(id));
            // A chain held is at its start; one whose pass has run can't be held there.
            let on = whole && (held || fresh.contains(&root));
            if on != held {
                let _ = self.host.hold(id, on);
            }
        }
    }

    /// The record's reading, where the chain of wire analysis lane `root` takes its checkpoints.
    fn checkpoints(&self, root: usize) -> Option<&Reading> {
        let Record::Read { reading, .. } = &self.record else {
            return None;
        };
        let id = self.lanes[root].id;
        let broke = self.broken.contains_key(self.host.name(id));
        (!broke && reading.checkpoints(id).is_ok()).then_some(&**reading)
    }

    /// Whether the record gives wire analysis lane `root`'s chain whole: each analysis's overview
    /// and summaries, and the chain's checkpoints.
    fn whole(&self, root: usize) -> bool {
        self.checkpoints(root).is_some()
            && (self.lanes.iter())
                .filter(|l| l.root == root)
                .all(|l| l.overview.is_some())
    }

    /// The settings lane `k` takes from a `[[decode]]` table's `given` ones: each it takes, the
    /// table's where it gives it, else its default.
    pub fn settings_of(&self, k: usize, given: &[(String, Setting)]) -> Vec<(String, Setting)> {
        let id = self.lanes[k].id;
        let (def, bound) = (self.host.definition(id), self.host.settings(id));
        (def.settings.iter())
            .filter(|d| d.applies_to(bound.input()))
            .filter_map(|d| {
                let table = given.iter().find(|(n, _)| d.name == n.as_str());
                let value = table
                    .map(|(_, v)| settings::as_held(d, v.clone()))
                    .or_else(|| settings::default_of(d))?;
                Some((d.name.to_string(), value))
            })
            .collect()
    }

    /// The settings lane `k` takes from the table of its id in `bound`, as `settings_of` gives
    /// them: what the recording's tables set, which the decoder dialog marks a setting against.
    /// None where `bound` holds no analysis of its id, as for one the reader added.
    pub fn settings_in_bound(&self, k: usize, bound: &Recipe) -> Option<Vec<(String, Setting)>> {
        let id = self.host.name(self.lanes[k].id);
        let table = bound.analyses.iter().find(|a| a.id == id)?;
        let def = self.host.definition(self.lanes[k].id);
        // A time the tables give as text, as the binding reads it: "20000 us" is 20 ms.
        let read = |name: &str, v: Setting| match (def.settings.iter().find(|d| d.name == name), &v)
        {
            (Some(d), Setting::Name(t)) => {
                settings::value(d, &settings::Given::Text(t)).unwrap_or(v)
            }
            _ => v,
        };
        Some(
            (self.settings_of(k, &table.settings).into_iter())
                .map(|(n, v)| {
                    let v = read(&n, v);
                    (n, v)
                })
                .collect(),
        )
    }

    /// Lane `k`'s settings as recipe `r` gives them, its defaults left out, by name: None where
    /// `r` holds no analysis of its id.
    fn settings_in(&self, k: usize, r: &Recipe) -> Option<Vec<(String, Setting)>> {
        let id = self.lanes[k].id;
        let a = (r.analyses.iter()).find(|a| a.id == self.host.name(id))?;
        let def = self.host.definition(id);
        let tick = self.host.settings(id).tick();
        let mut settings = not_default(def, self.settings_of(k, &a.settings), tick);
        settings.sort_by(|a, b| a.0.cmp(&b.0));
        Some(settings)
    }

    /// Lane `k` and the lanes it reads, down to its wire analysis's: what its items are decoded
    /// from. An analysis stacked on `k` changes none of them.
    pub fn decoded_from(&self, k: usize) -> Vec<usize> {
        std::iter::successors(Some(k), |&j| self.lanes[j].reads).collect()
    }

    /// Whether lane `k`'s items are decoded with other settings in recipe `to` than in recipe
    /// `from`: its own, or those of an analysis it reads (`decoded_from`).
    pub fn differs(&self, k: usize, from: &Recipe, to: &Recipe) -> bool {
        (self.decoded_from(k).into_iter())
            .any(|j| self.settings_in(j, from) != self.settings_in(j, to))
    }

    /// Why each analysis of the recipe that isn't bound was left out, as a check names it.
    pub fn left_out(&self) -> impl Iterator<Item = &str> {
        self.left_out_each().map(|(_, why)| why)
    }

    /// As `left_out`, each with its analysis's id.
    pub fn left_out_each(&self) -> impl Iterator<Item = (&str, &str)> {
        self.left_out
            .iter()
            .map(|(a, why)| (a.id.as_str(), why.as_str()))
    }

    /// Has the analyses that join from now on, or bind otherwise, bound through `registry`.
    /// Whether it has a decoder that `recipe` names otherwise than the registry before did, or has
    /// it where that one didn't: the analyses as bound don't show it then, and are to be bound
    /// afresh.
    pub fn take_registry(&mut self, registry: &Registry, recipe: &Recipe) -> bool {
        let find = |r: &Registry, a: &Planned| {
            (r.find(&a.decoder, a.version)).map(|e| Arc::as_ptr(e.definition()))
        };
        let other = |a: &Planned| find(&self.registry, a) != find(registry, a);
        let afresh = recipe.analyses.iter().any(other);
        self.registry = registry.clone();
        afresh
    }

    /// Whether table `a` was left out as it is.
    fn is_left_out(&self, a: &Planned) -> bool {
        self.left_out.iter().any(|(b, _)| a == b)
    }

    /// `recipe` without the tables that were left out as they are in it.
    fn without_left_out(&self, recipe: &Recipe) -> Recipe {
        Recipe {
            analyses: (recipe.analyses.iter())
                .filter(|a| !self.is_left_out(a))
                .cloned()
                .collect(),
        }
    }

    /// The names of the sidecar's generators, which an analysis the decoder dialog adds doesn't
    /// take (`tab_added`).
    pub fn generators(&self) -> &[String] {
        &self.generators
    }

    /// Whether the analyses under recipe `to` differ from those under recipe `from`: one added or
    /// left out, one bound otherwise or called otherwise, the tables in another order, as a move
    /// leaves them, or settings that decode differently (`differs`).
    pub fn recipe_differs(&self, from: &Recipe, to: &Recipe) -> bool {
        // The same analyses, in the same order: ports in a table in whatever order.
        let same = |a: &Planned, b: &Planned| {
            (a.id == b.id && a.decoder == b.decoder && a.version == b.version)
                && a.label == b.label
                && a.inputs.len() == b.inputs.len()
                && a.inputs.iter().all(|i| b.inputs.contains(i))
        };
        let (now, then) = (&to.analyses, &from.analyses);
        let shaped = now.len() == then.len() && now.iter().zip(then).all(|(a, b)| same(a, b));
        !shaped || (0..self.lanes.len()).any(|k| self.differs(k, from, to))
    }

    /// Why recipe `to` doesn't bind over this recording, if it doesn't: every table bound as the
    /// decode binds one (its decoder and version in the registry, each port's channel in the
    /// recording, the analysis it reads and the kinds it reads of it, its settings), in a host
    /// of its own that decodes nothing. A table left out as the recipe bound stays left out, and
    /// refuses nothing. The decode as it runs is left as it is. Else the ids in an order each comes
    /// after the one it reads.
    pub fn check(&self, to: &Recipe) -> Result<Vec<String>, String> {
        let b = (self.without_left_out(to).bind(
            &self.registry,
            &self.recording,
            &[],
            HostOptions::default(),
        ))
        .map_err(|e| e.to_string())?;
        Ok((b.analyses.iter())
            .map(|a| b.host.name(a.id).to_owned())
            .collect())
    }

    /// What takes the analyses bound under recipe `now` to recipe `to`, every table in `to`
    /// checked first (`check`), so nothing is made where any is refused. A table whose id a
    /// generator of the sidecar has is refused too, as the sidecar's tables may not take it.
    /// Tables only in another order are moves, which decode nothing again.
    pub fn recipe_changes(&self, now: &Recipe, to: &Recipe) -> Result<Taking, String> {
        if let Some(a) = (to.analyses.iter()).find(|a| self.generators.contains(&a.id)) {
            return Err(generator_named(&a.id));
        }
        let order = self.check(to)?;
        let same = |a: &Planned, b: &Planned| {
            (a.decoder.as_str(), a.version, &a.inputs) == (b.decoder.as_str(), b.version, &b.inputs)
        };
        let kept = |b: &Planned| to.analyses.iter().any(|a| a.id == b.id && same(a, b));
        if !now.analyses.iter().all(kept) {
            return Ok(Taking::Afresh);
        }
        let mut changes = vec![];
        for k in 0..self.lanes.len() {
            let name = self.host.name(self.lanes[k].id);
            let Some(a) = to.analyses.iter().find(|a| a.id == name) else {
                continue;
            };
            if self.settings_in(k, now) != self.settings_in(k, to) {
                changes.push(Change::Settings(k, self.settings_of(k, &a.settings)));
            }
            let was = now.analyses.iter().find(|b| b.id == a.id);
            if was.is_some_and(|b| b.label != a.label) {
                changes.push(Change::Name(k, a.label.clone()));
            }
        }
        // Each group of siblings in `to`'s order: a move each, made in turn, puts each in place.
        // The roots' group first, then those stacked on each lane in turn; in a group, a lane a
        // recipe lacks comes first.
        let in_order = |r: &Recipe, group: &[usize]| {
            by_key(group.iter().copied(), |k| {
                self.place(r, k).map_or(0, |p| p + 1)
            })
        };
        for parent in std::iter::once(None).chain((0..self.lanes.len()).map(Some)) {
            let group: Vec<usize> = (0..self.lanes.len())
                .filter(|&k| self.lanes[k].reads == parent)
                .collect();
            let (now_order, to_order) = (in_order(now, &group), in_order(to, &group));
            if to_order != now_order {
                for (at, &k) in to_order.iter().enumerate() {
                    changes.push(Change::Move(k, at));
                }
            }
        }
        // `Change::Add` binds them in its order: each after the one it reads, as the check did.
        let added: Vec<Planned> = (order.iter())
            .filter(|id| !now.analyses.iter().any(|b| &b.id == *id))
            .filter_map(|id| to.analyses.iter().find(|a| &a.id == id).cloned())
            .collect();
        if !added.is_empty() {
            changes.push(Change::Add(Recipe { analyses: added }));
        }
        Ok(Taking::Changes(changes))
    }

    /// The items lane `k` counts: the closed ones its pass has tallied that are no part of
    /// another, or the decode record's count of them where it gives the analysis whole.
    pub fn items(&self, k: usize) -> u64 {
        let l = &self.lanes[k];
        match (self.held(k), &l.overview) {
            (true, Some(o)) => o.top(),
            _ => l.tally.top(),
        }
    }

    /// Where lane `k`'s result comes from: the record, where it gives the lane's chain whole, else
    /// the forward pass, with what it takes from the record as why.
    pub fn origin(&self, k: usize) -> Origin {
        match self.held(k) {
            true => Origin::Record,
            false => Origin::Pass(self.recorded(k)),
        }
    }

    /// The share of the recording lane `k`'s pass has settled, until it's over.
    pub fn done(&self, k: usize) -> Option<f64> {
        let reached = self.reached(k);
        let length = self.recording.length().max(1);
        (!reached.over()).then(|| {
            let at = (self.lanes[k].map.axis_saturating(reached.settled)).clamp(0, length);
            at as f64 / length as f64
        })
    }

    /// Lane `k`'s pass as the decoder dialog says it: decoded, or how far, or where its decoder
    /// stopped and why, with the items it has counted.
    pub fn pass_says(&self, k: usize) -> String {
        let items = self.items(k);
        let Some(stop) = self.host.stopped(self.lanes[k].id) else {
            return pass_says(items, self.done(k));
        };
        let (when, count) = (self.stopped_when(k, stop), items);
        let items = grouped(count);
        match self.stopped_why(k, stop) {
            Ok(why) => tr_n!(
                count,
                "stopped at {when}, {items} items: {why}",
                when,
                items,
                why
            ),
            Err(up) => tr_n!(
                count,
                "stopped at {when}, {items} items, with {up}, which it reads",
                when,
                items,
                up
            ),
        }
    }

    /// What a reader is told where lane `k`'s decoder stopped at `stop`: when, and why.
    pub fn stop_says(&self, k: usize, stop: &StoppedAt) -> String {
        self.stop_said(k, stop, false)
    }

    /// The same as a tip has it, its reason on a line of its own.
    pub fn stop_tip(&self, k: usize, stop: &StoppedAt) -> String {
        self.stop_said(k, stop, true)
    }

    fn stop_said(&self, k: usize, stop: &StoppedAt, tip: bool) -> String {
        let (name, when) = (&self.lanes[k].name, self.stopped_when(k, stop));
        match self.stopped_why(k, stop) {
            Ok(why) if tip => {
                let stopped = tr!("{name} stopped at {when}", name, when);
                format!("{stopped}\n{why}")
            }
            Ok(why) => tr!("{name} stopped at {when}: {why}", name, when, why),
            Err(up) => tr!(
                "{name} stopped at {when} with {up}, which it reads",
                name,
                when,
                up
            ),
        }
    }

    /// What a reader is told where a decoder's input doesn't read.
    pub fn unread_says(&self, e: &ReadError) -> String {
        match self.lanes.iter().find(|l| l.id == e.run.analysis) {
            Some(lane) => tr!(
                "{name}'s input doesn't read: {why}",
                name = lane.name,
                why = e.why.inner()
            ),
            None => e.to_string(),
        }
    }

    fn stopped_when(&self, k: usize, stop: &StoppedAt) -> String {
        time(&self.lanes[k].map, self.recording.timebase(), stop.at)
    }

    /// Why lane `k` stopped, or the name of the analysis it reads, where it stopped because that
    /// one did.
    fn stopped_why(&self, k: usize, stop: &StoppedAt) -> Result<String, &str> {
        let lane = &self.lanes[k];
        if let Some(up) = lane.reads.filter(|_| stop.why == StopReason::Upstream) {
            return Err(&self.lanes[up].name);
        }
        let why = stop.why.says(&lane.schema);
        Ok(match stop.why.item() {
            Some(id) => format!("{why} ({})", self.host.id_text(lane.id, id)),
            None => why,
        })
    }

    /// The span asked for for a list, where one is.
    pub fn list_axis(&self) -> Option<&Range<i64>> {
        Some(&self.listing.as_ref()?.asked)
    }

    /// The span it has the rows of, or comes to: more than was asked for where those were few.
    pub fn list_reaches(&self) -> Option<&Range<i64>> {
        Some(&self.listing.as_ref()?.axis)
    }

    /// The lane it is decoded for, by its place.
    pub fn list_lane(&self) -> Option<usize> {
        Some(self.listing.as_ref()?.lane)
    }

    /// What a list says over `window`, on the axis, where it has nothing of lane `k`
    /// to show and the lane's decoder stopped before the window's end.
    pub fn stopped_before(&self, k: usize, window: &Range<i64>) -> Option<String> {
        let stop = self.source(k, window).stopped?;
        let at = self.lanes[k].map.axis_saturating(stop.at);
        (at < window.end).then(|| self.stop_says(k, stop))
    }

    /// A view's line on the decode record, where it doesn't give every analysis's chain whole:
    /// why, as the first such lane takes it, named where the record is read, and how far the
    /// passes have come, the least of them, until every one is over. Where a decoder broke a rule,
    /// it says first where that stopped, and why, and then the same of the passes still under way.
    pub fn record_line(&self) -> Option<String> {
        self.with_stops(Self::stop_says, |passed, _| self.passes(passed))
    }

    /// What `stopped` says of each lane whose decoder broke a rule, before what `passes` says of
    /// the lanes a pass decodes: those still under way, where any has stopped. `passes` is told too
    /// whether that starts the line.
    fn with_stops(
        &self,
        stopped: impl Fn(&Self, usize, &StoppedAt) -> String,
        passes: impl Fn(&[usize], bool) -> Option<String>,
    ) -> Option<String> {
        let mut passed: Vec<usize> = (0..self.lanes.len()).filter(|&k| !self.held(k)).collect();
        let mut said: Vec<String> = (passed.iter())
            .filter_map(|&k| Some((k, self.host.stopped(self.lanes[k].id)?)))
            .filter(|(_, stop)| stop.why != StopReason::Upstream)
            .map(|(k, stop)| stopped(self, k, stop))
            .collect();
        if !said.is_empty() {
            passed.retain(|&k| !self.host.over(self.lanes[k].id));
        }
        said.extend(passes(&passed, said.is_empty()));
        (!said.is_empty()).then(|| said.join("; "))
    }

    /// `record_line` of the lanes `passed`, none of which has stopped.
    fn passes(&self, passed: &[usize]) -> Option<String> {
        let &first = passed.first()?;
        let why = match &self.record {
            Record::Read { .. } => format!("{}: {}", self.lanes[first].name, self.recorded(first)),
            _ => self.recorded(first),
        };
        let done = (passed.iter())
            .filter_map(|&k| self.done(k))
            .reduce(f64::min);
        Some(match done {
            Some(d) => tr!("{why}; decoding, {percent} %", why, percent = percent(d)),
            None => tr!("{why}; decoded", why),
        })
    }

    /// `record_line` in plain words: which analysis the pass decodes, how far it has come, and why
    /// the decode record doesn't give it; and where a decoder stopped.
    pub fn record_line_plainly(&self) -> Option<String> {
        let stopped = |r: &Self, k: usize, stop: &StoppedAt| {
            let (name, when) = (&r.lanes[k].name, r.stopped_when(k, stop));
            tr!("{name} stopped at {when}", name, when)
        };
        self.with_stops(stopped, |passed, starts| {
            self.passes_plainly(passed, starts)
        })
    }

    fn passes_plainly(&self, passed: &[usize], starts: bool) -> Option<String> {
        let &first = passed.first()?;
        let why = use_plainly(&self.record_use(first));
        let done = (passed.iter())
            .filter_map(|&k| self.done(k))
            .reduce(f64::min);
        let named = matches!(self.record, Record::Read { .. });
        let doing = match (done.map(percent), starts && !named) {
            (Some(percent), true) => tr!("Decoding from the start, {percent} %", percent),
            (Some(percent), false) => tr!("decoding from the start, {percent} %", percent),
            (None, true) => tr!("Decoded from the start").into(),
            (None, false) => tr!("decoded from the start").into(),
        };
        Some(match named {
            true => tr!(
                "{name}: {doing}, as {why}",
                name = self.lanes[first].name,
                doing,
                why
            ),
            false => tr!("{doing}, as {why}", doing, why),
        })
    }

    /// What the decode record was made with, as a clause, where it isn't taken for `lanes`, or their
    /// `checkpoints` aren't. A module's decoder is in it by its build too, which tells more than its
    /// versions: nothing holds a module to those.
    fn made<'a>(
        &self,
        head: &rec::Head,
        lanes: impl Iterator<Item = &'a Lane>,
        checkpoints: bool,
    ) -> &'static str {
        let mut other_version = checkpoints && head.host_version != HOST_VERSION;
        for l in lanes {
            let (id, now) = (self.host.name(l.id), self.host.definition(l.id));
            let same = |a: &&rec::Analysis| {
                a.id == id
                    && a.decoder.split('@').next() == Some(&*now.name)
                    && a.major == now.version
            };
            let Some(then) = head.analyses.iter().find(same) else {
                continue;
            };
            if then.decoder != now.recorded() {
                return tr!("the decode record was made with another build of a decoder");
            }
            other_version |= then.output != now.output || checkpoints && then.state != now.state;
        }
        match other_version {
            true => tr!("the decode record was made by another version of tickwave"),
            false => tr!("the decode record was made for other settings"),
        }
    }

    /// What lane `k` takes from the decode record, and why not all of it.
    fn record_use(&self, k: usize) -> RecordUse {
        let reading = match &self.record {
            Record::None => return RecordUse::None,
            Record::Ignored(why) => return RecordUse::Ignored(why.clone()),
            Record::Read { reading, .. } => reading,
        };
        if self.held(k) {
            return RecordUse::InUse;
        }
        let (l, root) = (&self.lanes[k], self.lanes[self.lanes[k].root].id);
        let head = &reading.opened.head;
        let why = (reading.analysis(l.id).err().map(|w| {
            let reads = std::iter::successors(Some(l), |l| Some(&self.lanes[l.reads?]));
            Short::Stale(self.made(head, reads, false), w.to_string())
        }))
        .or_else(|| {
            (reading.density_read(l.id).err())
                .map(|w| Short::Broken(tr!("its density overview: {why}", why = w)))
        })
        .or_else(|| {
            (reading.summaries(l.id).err())
                .map(|w| Short::Broken(tr!("its summaries: {why}", why = w)))
        })
        .or_else(|| {
            (self.broken.get(self.host.name(root)))
                .map(|w| Short::Broken(tr!("a checkpoint of its chain: {why}", why = w)))
        })
        .or_else(|| {
            (reading.checkpoints(root).err()).map(|w| {
                let chain = self.lanes.iter().filter(|o| o.root == l.root);
                let made = self.made(head, chain, true);
                Short::Stale(made, tr!("its chain's checkpoints: {why}", why = w))
            })
        })
        .or_else(|| {
            let other = (self.lanes.iter()).find(|o| o.root == l.root && o.overview.is_none())?;
            Some(Short::Apart(self.host.name(other.id).to_owned()))
        })
        .unwrap_or(Short::Ran);
        // The chain's checkpoints restore under settings the record wasn't made for where those
        // change only the analysis's output.
        let restores = (self.checkpoints(l.root)).is_some_and(|r| r.analysis(l.id).is_err());
        match (&l.overview, restores) {
            (Some(_), _) => RecordUse::Overview(why),
            (None, true) => RecordUse::Checkpoints(why),
            (None, false) => RecordUse::NotUsed(why),
        }
    }

    /// What lane `k` takes from the decode record, as the decoder dialog says it to the curious:
    /// `recorded_plainly` says it to the rest.
    pub fn recorded(&self, k: usize) -> String {
        tr!("decode record: {state}", state = self.record_state(k))
    }

    /// `recorded` without what it is about.
    fn record_state(&self, k: usize) -> String {
        let short = |why: &Short| match why {
            Short::Stale(_, why) => tr!("stale, {why}", why),
            Short::Broken(why) => tr!("broken, {why}", why),
            Short::Apart(other) => {
                tr!("another analysis of its chain isn't taken: {other}", other)
            }
            Short::Ran => tr!("its chain's pass had run").into(),
        };
        match self.record_use(k) {
            RecordUse::None => tr_in!("the decode record's state", "none").into(),
            RecordUse::Ignored(why) => tr!("ignored, {why}", why),
            RecordUse::InUse => tr_in!("the decode record's state", "in use").into(),
            RecordUse::Overview(why) => tr!("overview only, {why}", why = short(&why)),
            RecordUse::Checkpoints(why) => tr!("checkpoints only, {why}", why = short(&why)),
            RecordUse::NotUsed(why) => tr!("not used, {why}", why = short(&why)),
        }
    }

    /// How many edges channel `name` has in all, from the recording's header; None while live,
    /// and for a channel the header counts none for.
    pub fn edges_of(&self, name: &str) -> Option<u64> {
        self.recording.edge_total(self.recording.channel(name)?)
    }

    /// `recorded` in plain words.
    pub fn recorded_plainly(&self, k: usize) -> String {
        match self.record_use(k) {
            RecordUse::InUse => tr!("From the recording's decode record.").into(),
            RecordUse::Overview(why) => tr!(
                "Its counts from the decode record, its items from the pass, as {why}.",
                why = plainly(&why)
            ),
            RecordUse::Checkpoints(why) => tr!(
                "Its items from the decode record, its counts from the pass, as {why}.",
                why = plainly(&why)
            ),
            other => tr!("From the pass, as {why}.", why = use_plainly(&other)),
        }
    }

    /// The channels the decode paints by who drives them, each with the lane whose items paint it,
    /// as `crate::painted` finds them.
    pub fn painted(&self) -> Vec<(String, usize)> {
        let tables = |id: AnalysisId| {
            let name = self.host.name(id);
            (self.recipe.analyses.iter())
                .find(|t| t.id == name)
                .map_or(&[][..], |t| &t.inputs[..])
        };
        crate::painted((self.lanes.iter()).map(|l| (self.host.definition(l.id), tables(l.id))))
    }

    /// The channel that lane `k` paints (`painted`), and who drove it over `span` of the axis,
    /// stretch after stretch, by their roles' names. None where it paints none, or the items that
    /// `window` holds don't say.
    pub fn drivers(
        &self,
        k: usize,
        window: &Range<i64>,
        span: &Range<i64>,
    ) -> Option<(String, Vec<&str>)> {
        let (channel, _) = self.painted().into_iter().find(|&(_, lane)| lane == k)?;
        let (lane, drawn) = (&self.lanes[k], self.source(k, window));
        let (items, counts, schema) = (drawn.items, drawn.density, &lane.schema);
        let mut by = driver_paint(schema, items, counts, &lane.map, span, f32::INFINITY);
        by.sort_by_key(|d| d.span.start);
        let names = by.iter().map(|d| &*schema.roles[usize::from(d.role)]);
        (!by.is_empty()).then(|| (channel, names.collect()))
    }

    /// Whether lane `k`'s chain is held, the record giving it whole.
    pub fn held(&self, k: usize) -> bool {
        self.host.held(self.lanes[self.lanes[k].root].id)
    }

    /// Draws analysis `a`, as the recipe bound it, in a lane of its own after the others: its
    /// forward pass keeps no items and tallies them, and a wire analysis keeps checkpoints.
    fn lane(&mut self, a: recipe::Bound) -> Result<(), String> {
        let reads = match self.host.bound(a.id) {
            Some(up) => Some(
                (self.lanes.iter().position(|l| l.id == up.analysis))
                    .ok_or("an analysis reads one the view does not draw")?,
            ),
            None => None,
        };
        let mut root = self.lanes.len();
        if let Some(up) = reads {
            root = self.lanes[up].root;
        }
        self.host.set_keep(a.id, vec![]);
        self.host.tally(a.id);
        let schema = written(&self.host.definition(a.id).schema, self.values);
        // Its summaries, which a lane draws at every zoom, where the record gives none.
        if has_summaries(&schema) {
            self.host.hand_over_summaries(a.id);
        }
        // A chain of summaries alone derives no window, so it keeps no checkpoints; one stacked
        // on it that isn't makes it a chain that does.
        if (reads.is_none() || self.summary_chain(root)) && !summaries_only(&schema) {
            let keeping = Keeping::new(Tick::MAX, self.budget).with_edges(100_000);
            let id = self.lanes.get(root).map_or(a.id, |l| l.id);
            (self.host.keep_checkpoints(id, keeping)).map_err(|e| e.to_string())?;
        }
        self.lanes.push(Lane {
            id: a.id,
            name: a.label,
            map: a.map,
            tally: tally(&schema, self.tally_within.as_ref()),
            schema,
            labels: Labels::default(),
            run: self.host.run_id(a.id),
            estimate: None,
            timeline: a.timeline,
            reads,
            root,
            overview: None,
            summaries: None,
            passed: Store::default(),
            reach: Reach::default(),
        });
        self.chains.push(Chains::default());
        self.skipped.push(None);
        Ok(())
    }

    /// Whether `change` changes nothing: settings, given with no port, that the analysis is bound
    /// with already, each it takes as the table would give it, or the name it has. `apply` makes no
    /// such change, and a host keeps what "Use the recording's settings" kept, as no change of the
    /// reader's.
    pub fn unchanged(&self, change: &Change) -> bool {
        let (k, settings) = match change {
            Change::Settings(k, s) => (*k, s),
            Change::Edit(k, ports, s) if ports.is_empty() => (*k, s),
            Change::Name(k, label) => {
                let table = self.place(&self.recipe, *k);
                return table.is_some_and(|t| self.recipe.analyses[t].label == *label);
            }
            _ => return false,
        };
        let Some(id) = self.lanes.get(k).map(|l| l.id) else {
            return false;
        };
        self.settings_of(k, settings) == held(self.host.definition(id), self.host.settings(id))
    }

    /// Binds the analysis in lane `k` with `settings`: the host decodes its chain again.
    pub fn rebind(&mut self, k: usize, settings: &[(String, Setting)]) -> Result<(), String> {
        let given: Vec<(&str, Setting)> = (settings.iter())
            .map(|(n, v)| (n.as_str(), v.clone()))
            .collect();
        let lane = self.lanes.get(k).ok_or(NO_SUCH_ANALYSIS)?;
        let (id, root) = (lane.id, lane.root);
        let whole = self.host.finished(self.lanes[root].id).is_some();
        // The host retires its chains as it binds it.
        let drawn = self.drawn(|l| l.root == root);
        (self.host.rebind(id, &given)).map_err(|e| e.to_string())?;
        self.restarted(root, whole);
        self.go_on_drawing(drawn);
        Ok(())
    }

    /// Adds `planned`, as the recipe would bind it, in a lane after the others. Stacked on a
    /// chain that has run, the host decodes the chain again.
    fn add(&mut self, registry: &Registry, planned: &Planned) -> Result<(), String> {
        let bound: Vec<recipe::Bound> = (self.lanes.iter())
            .map(|l| recipe::Bound {
                id: l.id,
                label: l.name.clone(),
                timeline: l.timeline,
                map: l.map,
            })
            .collect();
        let runs: Vec<RunId> = self.lanes.iter().map(|l| self.host.run_id(l.id)).collect();
        let whole: Vec<bool> = (self.lanes.iter())
            .map(|l| self.host.finished(l.id).is_some())
            .collect();
        let read = |l: &&Lane| {
            let id = self.host.name(l.id);
            let is = |i: &recipe::Input| matches!(i, recipe::Input::Analysis(up) if up == id);
            planned.inputs.iter().any(|(_, i)| is(i))
        };
        let chain = self.lanes.iter().find(read).map(|l| l.root);
        // The host retires its chains where it decodes it again.
        let drawn = self.drawn(|l| Some(l.root) == chain);
        let a = (planned.add(&mut self.host, registry, &self.recording, &bound, &[]))
            .map_err(|e| e.to_string())?;
        self.lane(a)?;
        let k = self.lanes.len() - 1;
        let root = self.lanes[k].root;
        if let Some(up) = self.lanes[k].reads
            && self.host.run_id(self.lanes[up].id) != runs[up]
        {
            self.restarted(root, whole[root]);
            self.go_on_drawing(drawn);
        } else {
            self.searches_restarted(root);
        }
        Ok(())
    }

    /// After the host decoded wire analysis lane `root`'s chain again: its lanes count afresh, and
    /// its window chains, which the host retired, are gone. Where the pass before had finished,
    /// `whole`, what it counted is the estimate; a pass cut short counts nothing past where it
    /// reached, so an estimate from an earlier finished pass stays.
    fn restarted(&mut self, root: usize, whole: bool) {
        for l in self.lanes.iter_mut().filter(|l| l.root == root) {
            // A fresh tally knows the schema's rows: one that doesn't counts items but draws none.
            let fresh = tally(&l.schema, self.tally_within.as_ref());
            let counted = std::mem::replace(&mut l.tally, fresh);
            if whole {
                l.estimate = Some(counted);
            }
            l.passed = Store::default();
            l.run = self.host.run_id(l.id);
        }
        self.chains[root] = Chains::default();
        // The host retired the List's chain with the others: its span waits to decode again.
        if let Some(l) = self.listing.as_mut()
            && self.lanes[l.lane].root == root
        {
            (l.chain, l.summaries, l.state) = (None, None, Listing::Waiting);
            if let Some(s) = l.sift.take() {
                self.retire_search(&s);
            }
        }
        if (self.behind.as_ref()).is_some_and(|l| self.lanes[l.lane].root == root) {
            self.drop_behind();
        }
        if (self.through.as_ref()).is_some_and(|(lane, _)| self.lanes[*lane].root == root) {
            self.drop_rows();
        }
        self.walk_restarted(root);
        self.searches_restarted(root);
    }

    /// How values are written that a decoder says no notation of.
    pub fn values(&self) -> Notation {
        self.values
    }

    /// Has the values that a decoder says no notation of, or hex, written as `how` in all that a view
    /// shows of its items: a word, and in binary a string of bits. An error says what its decoder has
    /// it say, by which a reader expects it, and an alias of the sidecar what it was written with. A
    /// find looks among the words shown, so the one there was is let go.
    pub fn write_values(&mut self, how: Notation) {
        if self.values == how {
            return;
        }
        self.values = how;
        for lane in &mut self.lanes {
            lane.schema = written(&self.host.definition(lane.id).schema, how);
        }
        self.drop_search(SearchFor::Find);
    }

    /// Has lane `k`'s chain decode `axis` for a list, every item of it (`list_rows`).
    pub fn list_span(&mut self, k: usize, axis: Range<i64>) -> Result<Listing, String> {
        let lane = self.lanes.get(k).ok_or(NO_SUCH_ANALYSIS)?;
        let rows = RowsOf::every(k, lane.schema.kinds.len());
        self.list_rows((rows, None), axis)
    }

    /// Has the chain of the lane that `rows` are of decode exactly `axis` for a list, in a window
    /// chain of its own that nothing draws, in place of the span decoded before. It waits for the
    /// pass where the counts don't reach the span's end yet. Where they count more than
    /// `DecodeOptions::list_at_most` items in it, every analysis of the chain together and parts
    /// included, or where it is a part of a list, of all the rows in `part_of`, it keeps `rows`, and
    /// what their labels name; and where those are more too, it decodes nothing. A part with few of
    /// them reaches on before it is listed (`list_reaches`), as far as it takes. A span that was
    /// listed stays (`behind_store`), for a view to show until this one is, and lets it go
    /// (`drop_behind`).
    pub fn list_rows(
        &mut self,
        (rows, part_of): (RowsOf, Option<Range<i64>>),
        axis: Range<i64>,
    ) -> Result<Listing, String> {
        if self.listed() == Some(Listing::Listed) {
            self.drop_behind();
            self.behind = self.listing.take();
        }
        self.drop_listing();
        let root = self.lanes.get(rows.lane).ok_or(NO_SUCH_ANALYSIS)?.root;
        let map = self.lanes[root].map;
        let span = Span {
            start: map.first_at(axis.start),
            end: map.first_at(axis.end),
        };
        self.listing = Some(ListChain {
            lane: rows.lane,
            rows,
            part_of,
            asked: axis.clone(),
            axis,
            span,
            chain: None,
            sift: None,
            summaries: None,
            state: Listing::Waiting,
        });
        self.list_on()?;
        Ok(self.listed().unwrap_or(Listing::Waiting))
    }

    /// The most items a span of `list_span` may hold (`DecodeOptions::list_at_most`).
    pub fn list_at_most(&self) -> u64 {
        self.list_at_most
    }

    /// Has a span of `list_span` hold this many items at most from now on. One that may hold too many
    /// then is let go.
    pub fn set_list_at_most(&mut self, items: u64) {
        if items < self.list_at_most {
            self.drop_list();
        }
        self.list_at_most = items;
    }

    /// The most items a piece of a walk or a search derives: more would make it no faster.
    fn piece_at_most(&self) -> u64 {
        self.list_at_most.min(LIST_ITEMS_AT_MOST)
    }

    /// Whether the List's span has the rows alone that it was asked for, each without its elements.
    pub fn list_sifts(&self) -> bool {
        self.listing.as_ref().is_some_and(|l| l.sift.is_some())
    }

    /// Lets the span of `list_span` go, its chain retired, and the one before it.
    pub fn drop_list(&mut self) {
        self.drop_listing();
        self.drop_behind();
    }

    fn drop_listing(&mut self) {
        let gone = self.listing.take();
        gone.iter().for_each(|l| self.retire_list(l));
    }

    /// Lets go of the span that was listed before.
    pub fn drop_behind(&mut self) {
        let gone = self.behind.take();
        gone.iter().for_each(|l| self.retire_list(l));
    }

    fn retire_list(&mut self, l: &ListChain) {
        l.sift.iter().for_each(|s| self.retire_search(s));
        l.chain.into_iter().for_each(|id| self.host.retire(id));
    }

    /// Where the span of `list_span` stands; none where there is none.
    pub fn listed(&self) -> Option<Listing> {
        let l = self.listing.as_ref()?;
        if let Some(s) = &l.sift {
            return Some(match s.over() {
                true => Listing::Listed,
                false => Listing::Decoding(s.share()),
            });
        }
        let (Listing::Decoding(_), Some(id)) = (l.state, l.chain) else {
            return Some(l.state);
        };
        let root = self.lanes[l.lane].root;
        let at = (self.host.window_run(id, self.lanes[root].id)).map_or(l.span.start, |r| match r
            .over()
        {
            true => l.span.end,
            false => r.start_frontier(),
        });
        let done = at.saturating_sub(l.span.start) as f64;
        let all = l.span.end.saturating_sub(l.span.start).max(1) as f64;
        Some(Listing::Decoding((done / all).clamp(0.0, 1.0)))
    }

    /// Lane `k`'s items over the List's span, once it is decoded: none before, or for a lane of
    /// another chain. Those of the kinds it shows alone (`list_sifts`) are there as they come, in
    /// order of time, and for its own lane, each without its elements.
    pub fn listed_store(&self, k: usize) -> Option<&Store> {
        self.store_listed(self.listing.as_ref()?, k)
    }

    /// `listed_store`, where it has every item of its span, each whole.
    fn listed_whole(&self, k: usize) -> Option<&Store> {
        let sifts = self.listing.as_ref()?.sift.is_some();
        self.listed_store(k).filter(|_| !sifts)
    }

    /// `listed_store`, of the span that was listed before.
    pub fn behind_store(&self, k: usize) -> Option<&Store> {
        self.store_listed(self.behind.as_ref()?, k)
    }

    fn store_listed<'a>(&'a self, l: &'a ListChain, k: usize) -> Option<&'a Store> {
        if let Some(s) = &l.sift {
            return s.kept(k);
        }
        if l.state != Listing::Listed {
            return None;
        }
        if let Some(s) = &l.summaries {
            return (l.lane == k).then_some(s);
        }
        let lane = self.lanes.get(k)?;
        if lane.root != self.lanes[l.lane].root {
            return None;
        }
        Some(self.host.window_run(l.chain?, lane.id)?.store())
    }

    /// The bytes decoding the span `axis` of lane `k`'s chain for the List reads, as `plan` gives
    /// a window's: none where it would wait for the pass or hold too many items.
    pub fn plan_list(&self, k: usize, axis: &Range<i64>) -> Result<Vec<(u64, u32)>, String> {
        let root = self.lanes.get(k).ok_or(NO_SUCH_ANALYSIS)?.root;
        let map = self.lanes[root].map;
        let span = Span {
            start: map.first_at(axis.start),
            end: map.first_at(axis.end),
        };
        let mut out = vec![];
        let mut failed = None;
        let few = |n: u64| n <= self.list_at_most;
        if !self.summary_chain(root) && self.list_items(root, axis, span).is_some_and(few) {
            let recorded = self.checkpoints(root).is_some();
            self.plan_derive(root, span, recorded, &mut out, &mut failed);
        }
        planned(out, failed)
    }

    /// How many items wire analysis lane `root`'s chain holds over `axis`, parts included, by its
    /// counts: none while they don't reach `span`'s end.
    fn list_items(&self, root: usize, axis: &Range<i64>, span: Span) -> Option<u64> {
        let id = self.lanes[root].id;
        let counted = self.host.over(id)
            || self.host.consumed(id) >= span.end
            || self.lanes[root].overview.is_some();
        counted.then(|| {
            (self.lanes.iter().filter(|l| l.root == root))
                .map(|l| l.counting(true).every(axis.start, axis.end))
                .sum()
        })
    }

    /// Starts the List's span where it waits and the counts reach it now: it derives, or holds
    /// too many items. A chain of summaries alone lists its summaries in the span once they are
    /// whole.
    fn list_on(&mut self) -> Result<(), String> {
        let Some(l) = &self.listing else {
            return Ok(());
        };
        // One Decoding with no chain yet waits for a read.
        let begun = l.chain.is_some() || l.sift.is_some();
        if begun || !matches!(l.state, Listing::Waiting | Listing::Decoding(_)) {
            return Ok(());
        }
        let (k, axis, span) = (l.lane, l.axis.clone(), l.span);
        let root = self.lanes[k].root;
        if self.summary_chain(root) {
            let lane = &self.lanes[k];
            if lane.summaries.is_none() && !self.host.over(lane.id) {
                return Ok(());
            }
            let mut meeting = Store::default();
            for item in self
                .summaries_of(k)
                .map(|s| s.items().values())
                .into_iter()
                .flatten()
            {
                let start = lane.map.axis_saturating(item.start);
                let end = item.end.map_or(i64::MAX, |e| lane.map.axis_saturating(e));
                if start < axis.end && axis.start < end.max(start.saturating_add(1)) {
                    meeting.put_closed(item.clone());
                }
            }
            let l = self.listing.as_mut().expect("the List's span");
            (l.summaries, l.state) = (Some(meeting), Listing::Listed);
            return Ok(());
        }
        let Some(items) = self.list_items(root, &axis, span) else {
            return Ok(());
        };
        if l.part_of.is_some() || items > self.list_at_most {
            let rows = l.rows.clone();
            let shown = self.rows_held(&rows, &axis);
            let mut sift = (shown <= self.list_at_most).then(|| self.sift(&rows, axis));
            // Begun at once, for its host may have no other step to take.
            (sift.iter_mut()).for_each(|s| self.go_on(s, Self::derives_window));
            let l = self.listing.as_mut().expect("the List's span");
            match sift {
                Some(_) => l.sift = sift,
                None => l.state = Listing::TooMany(shown),
            }
            return Ok(());
        }
        let derived = match self.derive_chain(root, span) {
            Ok(derived) => Some(derived.window),
            Err(NotYet::Unread) => None,
            Err(NotYet::Failed(why)) => return Err(why),
        };
        let l = self.listing.as_mut().expect("the List's span");
        (l.chain, l.state) = (derived, Listing::Decoding(0.0));
        Ok(())
    }

    /// After a step: the List's span starts where it waited and the counts reach it now, and one
    /// decoding is listed once no analysis of its chain will emit an item starting before its
    /// end, its summaries closed as a drawn chain's are.
    fn list_step(&mut self) -> Result<(), String> {
        self.list_on()?;
        let Some(l) = &self.listing else {
            return Ok(());
        };
        let (Listing::Decoding(_), Some(id)) = (l.state, l.chain) else {
            return Ok(());
        };
        let root = self.lanes[l.lane].root;
        let end = l.span.end;
        let done = (self.lanes.iter().filter(|x| x.root == root)).all(|x| {
            (self.host.window_run(id, x.id)).is_some_and(|r| r.over() || r.start_frontier() >= end)
        });
        if !done {
            return Ok(());
        }
        self.close_summaries(id);
        self.listing.as_mut().expect("the List's span").state = Listing::Listed;
        Ok(())
    }

    /// The List's rows go on, where it keeps those alone.
    fn sift_step(&mut self) {
        if let Some(mut s) = self.listing.as_mut().and_then(|l| l.sift.take()) {
            if !s.over() {
                self.go_on(&mut s, Self::derives_window);
            }
            let reaches = s.over().then(|| self.reaches_on(&s)).flatten();
            let l = self.listing.as_mut().expect("the List's span");
            let Some(axis) = reaches else {
                l.sift = Some(s);
                return;
            };
            l.axis = axis.clone();
            let rows = l.rows.clone();
            self.retire_search(&s);
            let mut s = self.sift(&rows, axis);
            self.go_on(&mut s, Self::derives_window);
            self.listing.as_mut().expect("the List's span").sift = Some(s);
        }
    }

    /// The span a part of a list has to be of instead, where `s`, which is over, found too few rows
    /// in the one it has.
    fn reaches_on(&self, s: &Search) -> Option<Range<i64>> {
        let l = self.listing.as_ref()?;
        let of = l.part_of.as_ref()?;
        let kept = s.kept(l.lane)?.items().keys();
        let found = kept.filter(|id| l.rows.kinds.contains(&id.kind));
        self.rows_further(&l.rows, (&l.axis, of), found)
    }

    /// Closes each item that chain `id` holds open where its lane's record, or else its pass, gives
    /// it closed.
    fn close_summaries(&mut self, id: WindowId) {
        if let Record::Read { reading, .. } = &self.record {
            reading.close_summaries(&mut self.host, id);
        }
        let lanes = &self.lanes;
        self.host.close_open(id, |a, item| {
            let lane = lanes.iter().find(|l| l.id == a)?;
            lane.passed.items().get(&item).cloned()
        });
    }

    /// Takes in the window the view shows: each wire analysis whose items there are few enough
    /// derives it and a width either side in a chain, unless its chains cover it already. Ahead
    /// of the forward pass, where the tally has not counted them, only a short one, unless a pass
    /// before a setting changed counted them. A chain that takes the record's checkpoints derives
    /// from the latest before the widened window. The overview draws a crowded window or one
    /// whose wire blocks cost too much to fetch. The overview knows no item's
    /// length, so a window with few enough items to draw apart is derived, for its chain's items
    /// to say whether they are. A chain of summaries alone derives none: the record gives its
    /// summaries, or its pass hands them over as they close.
    pub fn ask(&mut self, asked: &Asked) -> Result<(), String> {
        self.take_in(asked).map(drop)
    }

    /// `ask`, and whether the window is in: not while it needs a read its host makes
    /// (`read_apart`).
    pub fn take_in(&mut self, asked: &Asked) -> Result<bool, String> {
        self.look_for(asked);
        match self.derive_window(asked) {
            Ok(()) => {
                self.kept.asked(&asked.window);
                Ok(true)
            }
            Err(NotYet::Unread) => Ok(false),
            Err(NotYet::Failed(why)) => Err(why),
        }
    }

    /// Whether `take_in` would leave none of the analyses to its counts over `asked`.
    pub fn derives(&self, asked: &Asked) -> bool {
        match self.wanted(asked, None) {
            Ok(wants) => wants.iter().all(|w| w.skipped.is_none()),
            Err(NotYet::Unread) => true,
            Err(NotYet::Failed(_)) => false,
        }
    }

    fn derive_window(&mut self, asked: &Asked) -> Result<(), NotYet> {
        let wide = widened(&asked.window);
        for want in self.wanted(asked, None)? {
            let root = want.root;
            self.chains[root].to_counts = want.skipped.is_some() && want.counted;
            self.skipped[root] = want.skipped;
            let Some(span) = want.derive else {
                continue;
            };
            let derived = self.derive_chain(root, span)?;
            let densities = (self.lanes.iter())
                .map(|l| (l.root == root).then(|| Density::within(&l.schema, &wide)))
                .collect();
            let chain = Chain {
                id: derived.window,
                span,
                axis: wide.clone(),
                provisional: derived.provisional,
                densities,
                taken: vec![false; self.lanes.len()],
            };
            if let Some(old) = self.chains[root].pending.replace(chain) {
                self.chains[root].held.push(old);
                self.let_go(root);
            }
        }
        Ok(())
    }

    /// Where the pass of wire analysis lane `root` must settle, on the axis, before another `ask`
    /// for the window it last left underived ahead of that pass counts it: none where it derived
    /// that window, or left it to counts that had counted it.
    pub fn waits_for(&self, root: usize) -> Option<i64> {
        let left = self.skipped.get(root)?.as_ref()?;
        (!self.chains[root].to_counts).then(|| widened(left).end)
    }

    /// Retires each of wire analysis lane `root`'s held chains that no lane draws any more.
    fn let_go(&mut self, root: usize) {
        let Chains { pending, held, .. } = &mut self.chains[root];
        let mut i = 0;
        while i < held.len() {
            let newer = |k: usize| pending.iter().chain(&held[i + 1..]).any(|c| c.taken(k));
            if (0..self.lanes.len()).any(|k| held[i].taken(k) && !newer(k)) {
                i += 1;
            } else {
                self.host.retire(held.remove(i).id);
            }
        }
    }

    /// The window a view shows for lane `k`'s item at axis tick `at` to be decoded: `asked`'s
    /// window centred there, halved while `ask` would neither derive it nor find `k`'s chain
    /// covering it, as where its items crowd, and never narrower than `asked`'s width in ticks.
    /// Inside the recording where it fits.
    pub fn window_for(&self, k: usize, at: i64, asked: &Asked) -> Range<i64> {
        self.window_halved(k, at, asked, false)
            .unwrap_or_else(|| asked.window.clone())
    }

    /// The window in which lane `k` draws its items about axis tick `at` apart, as boxes, for a
    /// click on a column its track counts: `window_for`'s, halved also while the density the lane
    /// would draw it from (`source`: its drawn chain's, which knows how long its items are, else
    /// the record's overview or its pass's counts) says its items crowd it.
    pub fn window_apart(&self, k: usize, at: i64, asked: &Asked) -> Range<i64> {
        self.window_halved(k, at, asked, true)
            .unwrap_or_else(|| asked.window.clone())
    }

    /// None where saying takes a read its host has yet to make.
    fn window_halved(&self, k: usize, at: i64, asked: &Asked, apart: bool) -> Option<Range<i64>> {
        let root = self.lanes[k].root;
        let least = (asked.width.ceil() as i64).max(1);
        let length = self.recording.length().max(1);
        let mut span = (asked.window.end - asked.window.start).max(least);
        loop {
            let start = at.saturating_sub(span / 2);
            let start = match span <= length {
                true => start.clamp(0, length - span),
                false => start,
            };
            let window = start..start.saturating_add(span);
            let tried = Asked {
                window: window.clone(),
                ..asked.clone()
            };
            let left = match self.wanted(&tried, None) {
                Ok(wants) => (wants.into_iter()).any(|w| w.root == root && w.skipped.is_some()),
                Err(NotYet::Unread) => return None,
                Err(NotYet::Failed(_)) => false,
            };
            let crowded = apart
                && self
                    .source(k, &window)
                    .density
                    .crowded(&window, asked.width);
            if !(left || crowded) || span / 2 < least {
                return Some(window);
            }
            span /= 2;
        }
    }

    /// What `ask` does with `asked` for each wire analysis lane, decided before it derives any:
    /// the window it leaves underived, and the span it derives.
    fn wanted(
        &self,
        asked: &Asked,
        mut ranges: Option<&mut Vec<(u64, u32)>>,
    ) -> Result<Vec<Want>, NotYet> {
        let mut failed = None;
        let (window, width) = (&asked.window, asked.width);
        let wide = widened(window);
        let mut out = vec![];
        for root in 0..self.lanes.len() {
            if self.lanes[root].reads.is_some() {
                continue;
            }
            let covers = |c: &Option<Chain>| {
                c.as_ref()
                    .is_some_and(|c| c.axis.start <= window.start && window.end <= c.axis.end)
            };
            let mut want = Want {
                root,
                skipped: None,
                counted: false,
                derive: None,
            };
            if self.summary_chain(root) {
                out.push(want);
                continue;
            }
            let lanes = || self.lanes.iter().filter(|l| l.root == root);
            let map = self.lanes[root].map;
            let span = Span {
                start: map.first_at(wide.start),
                end: map.first_at(wide.end),
            };
            let counted = self.host.over(self.lanes[root].id)
                || self.host.consumed(self.lanes[root].id) >= span.end
                || self.lanes[root].overview.is_some();
            want.counted = counted;
            let estimated = self.lanes[root].estimate.is_some();
            let reading = self.checkpoints(root);
            let recorded = reading.is_some();
            // A chain that takes the record's checkpoints but not every analysis of it, as after
            // an output-only setting changed, is counted as one without the record.
            let taken = reading.is_some_and(|r| lanes().all(|l| r.analysis(l.id).is_ok()));
            // Too full to derive: more items than a window may hold for a chain to derive it, or
            // any where they crowd it. Counted whole, or by each bucket's share of the window,
            // from the counting `counted` picks (`Lane::counting`).
            let full = |items: f64, crowded: bool| {
                items > WINDOW_ITEMS_AT_MOST as f64 || (crowded && items > 0.0)
            };
            let whole = |counted| {
                (lanes().map(|l| l.counting(counted).count(wide.start, wide.end, 0.0).0))
                    .sum::<u64>() as f64
            };
            let share = |counted| {
                (lanes().map(|l| l.counting(counted).share(wide.start, wide.end))).sum::<f64>()
            };
            let own = |counted| self.lanes[root].counting(counted);
            let skip = if taken {
                full(whole(true), own(true).draws(window, width))
            } else if counted && self.lanes[root].overview.is_some() {
                // The record's overview without its checkpoints, as where the record holds the
                // chain with other analyses: its buckets can be far wider than a window zoomed in,
                // so each counts its share of the window, as an estimate's do (A5).
                full(share(true), own(true).crowded_by_share(window, width))
            } else if counted {
                full(whole(true), own(true).crowded(window, width))
            } else if estimated {
                // An estimate, such as the overview a record gave before a change: its buckets can
                // be far wider than a window zoomed in, so each counts its share of the window,
                // and the window on screen derives at once, ahead of the pass (A5).
                full(share(false), own(false).crowded_by_share(window, width))
            } else {
                let seconds = wide.end.saturating_sub(wide.start) as f64 / asked.per_second;
                seconds > AHEAD_AT_MOST.as_secs_f64()
            };
            // Decided as for a window opened afresh: a chain derived for a narrower window that
            // covers this one doesn't draw it where the counts would.
            let covered = covers(&self.chains[root].drawn) || covers(&self.chains[root].pending);
            // The record counts no item starting before the window's end: none lies in it or
            // reaches into it. A derive would read from the chain's last checkpoint before the
            // window to find nothing, so the record's overview answers it, as for the counts.
            let empty = recorded
                && counted
                && lanes().all(|l| l.counting(true).count(i64::MIN, wide.end, 0.0).0 == 0);
            want.skipped = skip.then(|| window.clone());
            if !skip && !covered && !empty {
                let mark = ranges.as_ref().map_or(0, |r| r.len());
                match self.derive_frames(root, span, recorded, Some(window), ranges.as_deref_mut())
                {
                    Ok(true) => want.derive = Some(span),
                    Ok(false) => {
                        if let Some(ranges) = &mut ranges {
                            ranges.truncate(mark);
                        }
                        want.skipped = Some(window.clone());
                    }
                    Err(why) => {
                        failed.get_or_insert(why);
                    }
                }
            }
            out.push(want);
        }
        failed.map_or(Ok(out), Err)
    }

    /// The bytes `ask` would read to derive `asked`, for a host that fetches them ahead: each
    /// chain's checkpoint frame from the record, and the blocks of its wire channels from where
    /// the derive starts to two host windows past the span it derives. Reads the index pages
    /// that list the blocks. A chain left to counts contributes no frames.
    pub fn plan(&self, asked: &Asked) -> Result<Vec<(u64, u32)>, String> {
        let mut out = vec![];
        let failed = match self.wanted(asked, Some(&mut out)) {
            Err(NotYet::Failed(why)) => Some(why),
            _ => None,
        };
        planned(out, failed)
    }

    /// The bytes a derive of `span` of wire analysis lane `root`'s chain reads, into `out`: its
    /// checkpoint frame where it derives from the record's checkpoints (`recorded`), and the
    /// blocks of its wire channels from where it starts to two host windows past `span`. A channel
    /// whose index pages don't read gives `failed` why, and the rest are still planned.
    fn plan_derive(
        &self,
        root: usize,
        span: Span,
        recorded: bool,
        out: &mut Vec<(u64, u32)>,
        failed: &mut Option<String>,
    ) {
        if let Err(NotYet::Failed(why)) = self.derive_frames(root, span, recorded, None, Some(out))
        {
            failed.get_or_insert(why);
        }
    }

    /// Where a derive of wire analysis lane `root`'s chain from `start` begins to read: at the
    /// latest checkpoint by then, of the record where the chain takes those and else of the pass,
    /// or at the chain's start before the first.
    fn derives_from(&self, root: usize, start: Tick) -> Tick {
        let id = self.lanes[root].id;
        match self.checkpoints(root) {
            Some(reading) => (reading.latest_at(id, start)).map_or(Tick::MIN, |c| c.entry.consumed),
            None => self.host.derive_start(id, start),
        }
    }

    /// Whether a derive of `span` of wire analysis lane `root`'s chain may read what it takes
    /// (`Blocks::fit`), for the window `visible` where it's for one. With `out`, the ranges, read
    /// at once.
    fn derive_frames(
        &self,
        root: usize,
        span: Span,
        recorded: bool,
        visible: Option<&Range<i64>>,
        out: Option<&mut Vec<(u64, u32)>>,
    ) -> Result<bool, NotYet> {
        let lane = &self.lanes[root];
        let from = self.derives_from(root, span.start);
        let mut frame = None;
        if recorded
            && let Record::Read { place, reading, .. } = &self.record
            && let Some(at) = reading.latest_at(lane.id, span.start)
        {
            frame = (reading.opened.frame_at(at.frame))
                .map(|(offset, len)| (place.offset.saturating_add(offset), len));
        }
        // Twice as far past the span as the host reads at first: its frontier passes the span's end
        // there, or it reads as far again.
        let map = lane.map;
        let past = self.host.reads_past(lane.id);
        let until = span.end.saturating_add(past.saturating_mul(2));
        let name = self.host.name(lane.id);
        let table = self.recipe.analyses.iter().find(|t| t.id == name);
        let channels = (table.into_iter().flat_map(|t| &t.inputs))
            .filter_map(|(_, input)| match input {
                recipe::Input::Channel(c) => self.recording.channel(c),
                _ => None,
            })
            .collect();
        let blocks = Blocks {
            frame,
            channels,
            span: map.axis_saturating(from)..map.axis_saturating(until),
            visible: visible.cloned(),
        };
        match out {
            None => self.few_enough(blocks),
            out => (blocks.fit(&self.recording, out)).map_err(|e| NotYet::Failed(e.to_string())),
        }
    }

    /// Derives `span` of wire analysis lane `root`'s chain: from the record's checkpoints where the
    /// chain takes them, else from the pass's.
    fn derive_chain(&mut self, root: usize, span: Span) -> Result<Derived, NotYet> {
        if self.checkpoints(root).is_some() {
            return self.derive_recorded(root, span);
        }
        (self.host.derive(self.lanes[root].id, span)).map_err(|e| e.to_string().into())
    }

    /// Derives `span` of wire analysis lane `root`'s chain from the record's latest checkpoint
    /// before it, or from the chain's start where it lies before the first, which a chain held
    /// holds. A checkpoint that doesn't restore leaves the chain without the record's checkpoints
    /// from then on: its pass goes on from its start, and this window derives as without them.
    fn derive_recorded(&mut self, root: usize, span: Span) -> Result<Derived, NotYet> {
        let id = self.lanes[root].id;
        match self.derive_kept(root, span) {
            Ok(Some(d)) => return Ok(d),
            Err(NotYet::Unread) => return Err(NotYet::Unread),
            Ok(None) | Err(NotYet::Failed(_)) => {}
        }
        (self.host.derive(id, span)).map_err(|e| e.to_string().into())
    }

    /// Derives `span` of wire analysis lane `root`'s chain from the record's latest checkpoint
    /// before its start, or from the chain's start where it is held there; None where neither gives
    /// it. A checkpoint that doesn't restore leaves the chain without the record's, its pass going
    /// on from its start. A read that fails says nothing of the record: the pass goes on too, for
    /// what is derived meanwhile, and the next derive reads the checkpoint again.
    fn derive_kept(&mut self, root: usize, span: Span) -> Result<Option<Derived>, NotYet> {
        let id = self.lanes[root].id;
        let Record::Read { place, reading, .. } = &self.record else {
            return Ok(None);
        };
        let derived = match reading.latest_at(id, span.start) {
            Some(at) => match reading.opened.frame_at(at.frame) {
                Some((offset, len)) => {
                    let frame = match self.frame(place.offset.saturating_add(offset), len) {
                        Ok(frame) => frame,
                        Err(NotYet::Unread) => return Err(NotYet::Unread),
                        Err(NotYet::Failed(why)) => {
                            let _ = self.host.hold(id, false);
                            return Err(NotYet::Failed(why));
                        }
                    };
                    (reading.derive(&mut self.host, id, span, at, &frame))
                        .map_err(|e| e.to_string())
                }
                None => Err("its head lists a frame the record lacks".to_owned()),
            },
            None if self.host.held(id) => (self.host.checkpoint(id))
                .and_then(|start| self.host.derive_from(id, span, &start))
                .map_err(|e| e.to_string()),
            None => return Ok(None),
        };
        derived.map(Some).map_err(|why| {
            self.broken
                .insert(self.host.name(id).to_owned(), why.clone());
            let _ = self.host.hold(id, false);
            self.end_cited_derives(root);
            NotYet::Failed(why)
        })
    }

    /// After a step: the tally of what each forward run closed, and each chain's density; a
    /// pending chain whose window is drawn replaces the drawn one; and each cited item as far as
    /// it resolves. Whether a chain or a cited marker changed.
    pub fn after_step(&mut self) -> bool {
        self.tally_lanes();
        let mut swapped = false;
        for root in 0..self.chains.len() {
            self.redo_provisional(root);
            let (ready, took) = self.take_pending(root);
            swapped |= ready || took;
            // The pass's summaries close what the drawn chain holds open, as the record's do: when
            // the chain is drawn, and when the pass hands more over, which can be later.
            let handed = std::mem::take(&mut self.chains[root].handed);
            if (ready || handed) && self.close_passed(root) {
                swapped = true;
            }
            self.grow_densities(root);
        }
        let cited = self.cite();
        // A span that fails to derive is let go, and the List lists the window again.
        if self.list_step().is_err() {
            self.drop_list();
        }
        if let Err(why) = self.walk_step() {
            self.walk_failed(why);
        }
        self.searches_step();
        let answered = self.answered();
        self.look_on() || swapped || cited || answered
    }

    /// Tallies what each lane's forward run closed since the last step, afresh where the run is a
    /// new one, and keeps what the pass handed over; drops each lane's estimate once its root's run
    /// is over, and shrinks the tally of a run that is.
    fn tally_lanes(&mut self) {
        for l in &mut self.lanes {
            let run = self.host.run_id(l.id);
            if run != l.run {
                (l.tally, l.run) = (tally(&l.schema, self.tally_within.as_ref()), run);
                l.passed = Store::default();
            }
            let closed = self.host.closed(l.id);
            l.tally.tally(&closed, &l.map);
            for item in self.host.handed(l.id) {
                l.reach.take(&item);
                l.passed.put_closed(item);
                self.chains[l.root].handed = true;
            }
        }
        for k in 0..self.lanes.len() {
            if self.host.over(self.lanes[self.lanes[k].root].id) {
                self.lanes[k].estimate = None;
            }
            if self.host.over(self.lanes[k].id) {
                self.lanes[k].tally.shrink();
            }
        }
    }

    /// Derives root `root`'s drawn chain again from a checkpoint where it is a window derived ahead
    /// of the forward pass, without context, once the pass is past it or is over short of its end,
    /// as a window reaching past the recording's end, or past where a decoder stopped, leaves it.
    /// It stays drawn until the new one is.
    fn redo_provisional(&mut self, root: usize) {
        let id = self.lanes[root].id;
        let redo = (self.chains[root].drawn.as_ref())
            .filter(|c| c.provisional && self.chains[root].pending.is_none())
            .filter(|c| self.host.over(id) || self.host.consumed(id) >= c.span.end)
            .map(|c| (c.span, c.axis.clone()));
        if let Some((span, axis)) = redo
            && let Ok(d) = self.host.derive(self.lanes[root].id, span)
        {
            let densities = (self.lanes.iter())
                .map(|l| (l.root == root).then(|| Density::within(&l.schema, &axis)))
                .collect();
            self.chains[root].pending = Some(Chain {
                id: d.window,
                span,
                axis,
                provisional: d.provisional,
                densities,
                taken: vec![false; self.lanes.len()],
            });
        }
    }

    /// Each of root `root`'s lanes takes the chain being derived once its run will emit no item
    /// starting before the window's end, before the lanes stacked on it do: a decoder can hold what
    /// it has read past, as SWD's recogniser holds rises ahead. Once every lane has, it is the one
    /// drawn, and the chains it replaces are retired; until then, a lane taking it lets go of the
    /// held chains no lane draws (`let_go`). Whether it is drawn now, and whether a lane took it.
    fn take_pending(&mut self, root: usize) -> (bool, bool) {
        let mut took = false;
        if let Some(p) = self.chains[root].pending.as_mut() {
            for (k, l) in self.lanes.iter().enumerate() {
                let ready = || {
                    (self.host.window_run(p.id, l.id))
                        .is_some_and(|r| r.over() || r.start_frontier() >= p.span.end)
                };
                if l.root == root && !p.taken[k] && ready() {
                    p.taken[k] = true;
                    took = true;
                }
            }
        }
        let ready = (self.chains[root].pending.as_ref()).is_some_and(|p| {
            (self.lanes.iter().enumerate()).all(|(k, l)| l.root != root || p.taken[k])
        });
        if ready {
            let new = self.chains[root].pending.take();
            if let (Some(c), Record::Read { reading, .. }) = (&new, &self.record) {
                reading.close_summaries(&mut self.host, c.id);
            }
            if let Some(old) = std::mem::replace(&mut self.chains[root].drawn, new) {
                self.host.retire(old.id);
            }
            for old in std::mem::take(&mut self.chains[root].held) {
                self.host.retire(old.id);
            }
        } else if took {
            self.let_go(root);
        }
        (ready, took)
    }

    /// Grows each of root `root`'s chains' densities, lane by lane, by what the lane's run in it
    /// has emitted up to its start frontier.
    fn grow_densities(&mut self, root: usize) {
        let Chains {
            drawn,
            pending,
            held,
            ..
        } = &mut self.chains[root];
        for c in (drawn.iter_mut())
            .chain(pending.iter_mut())
            .chain(held.iter_mut())
        {
            for (k, d) in c.densities.iter_mut().enumerate() {
                let (Some(d), Some(run)) = (d, self.host.window_run(c.id, self.lanes[k].id)) else {
                    continue;
                };
                // Over, a run has emitted every item, past its last frontier too.
                let frontier = match run.over() {
                    true => Tick::MAX,
                    false => run.start_frontier(),
                };
                let items = run.store().items();
                let map = &self.lanes[k].map;
                d.grow(items, map, condition, frontier);
                if c.taken[k] && !c.provisional {
                    d.note_open(items, map, frontier);
                }
            }
        }
    }

    /// Puts each item root's drawn chain holds open, where its lane's pass has handed the same
    /// item over closed, in its place: an SWD session or group open across the window's end, as
    /// the record's summaries close it (`Reading::close_summaries`). Whether it put any.
    fn close_passed(&mut self, root: usize) -> bool {
        let Some(w) = self.chains[root].drawn.as_ref().map(|c| c.id) else {
            return false;
        };
        let lanes = &self.lanes;
        let put = self.host.close_open(w, |a, id| {
            let lane = lanes.iter().find(|l| l.id == a)?;
            lane.passed.items().get(&id).cloned()
        });
        put > 0
    }
}

/// A plan's ranges, in file order and each once, or why a channel's index pages didn't read.
fn planned(mut out: Vec<(u64, u32)>, failed: Option<String>) -> Result<Vec<(u64, u32)>, String> {
    if let Some(why) = failed {
        return Err(why);
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

// At 10 Mbit/s, 768 KiB takes 629 ms. A slot in six parallel requests with a 40 ms
// round trip costs about 8 KiB. Highly compressed clocks still take time to decode.
const WINDOW_BYTES: u64 = 768 << 10;

#[derive(Default)]
struct WindowBudget {
    seen: std::collections::BTreeSet<u64>,
    cost: u64,
}

impl WindowBudget {
    fn admit(&mut self, offset: u64, len: u32, edges: u32) -> bool {
        if self.cost <= WINDOW_BYTES && self.seen.insert(offset) {
            self.cost += u64::from(len.max(8 << 10).max(edges.div_ceil(4)));
        }
        self.cost <= WINDOW_BYTES
    }
}

/// What `ask` does for one wire analysis lane: the window it leaves underived, whether the lanes'
/// counts have counted it, and the span it derives, from the record's checkpoints or not.
struct Want {
    root: usize,
    skipped: Option<Range<i64>>,
    counted: bool,
    derive: Option<Span>,
}

/// `window` and its width either side: what a chain derives for it.
fn widened(window: &Range<i64>) -> Range<i64> {
    let w = window.end.saturating_sub(window.start).max(1);
    window.start.saturating_sub(w)..window.end.saturating_add(w)
}

/// Whether every kind of `schema` is a summary kind: the record's summaries are all its items.
pub fn summaries_only(schema: &Schema) -> bool {
    schema.kinds.iter().all(|k| k.summary)
}

/// Item `id` as a view shows it, from `items`, the store the window draws, and `summaries`, its
/// lane's summary items, which a crowded window draws: the summary closed there where the window's
/// store holds it open, or holds none.
fn shown_item<'a>(
    items: &'a BTreeMap<Id, Item>,
    summaries: Option<&'a BTreeMap<Id, Item>>,
    id: &Id,
) -> Option<&'a Item> {
    let held = items.get(id);
    let summary = summaries
        .and_then(|s| s.get(id))
        .filter(|s| s.end.is_some());
    match held {
        Some(i) if i.end.is_some() => Some(i),
        _ => summary.or(held),
    }
}

/// An empty tally of an analysis of `schema`, of the whole recording or only of `within`.
fn tally(schema: &Schema, within: Option<&Range<i64>>) -> Density {
    match within {
        Some(w) => Density::within(schema, w),
        None => Density::new(schema),
    }
}

/// Whether any kind of `schema` is a summary kind.
fn has_summaries(schema: &Schema) -> bool {
    schema.kinds.iter().any(|k| k.summary)
}

/// The window that brings an item spanning `item` (axis ticks) into view from `window`: none
/// where the window shows it whole. Else the window keeps its span and centres the item, and an
/// item longer than the window fills it with a quarter of its length either side.
pub fn bring(window: &Range<i64>, item: Range<i64>) -> Option<Range<i64>> {
    if window.start <= item.start && item.end <= window.end {
        return None;
    }
    let span = window.end.saturating_sub(window.start);
    let length = item.end.saturating_sub(item.start);
    if length <= span {
        let start = (item.start.saturating_add(length / 2)).saturating_sub(span / 2);
        return Some(start..start.saturating_add(span));
    }
    let pad = length / 4;
    Some(item.start.saturating_sub(pad)..item.end.saturating_add(pad))
}

/// Why an analysis bound to `inputs` may decode nothing, by `edges`, a channel's edges in all
/// where they are known: two of its ports on one channel, or a port on a channel without an edge.
/// None where neither holds.
pub fn why_none(
    inputs: &[(String, recipe::Input)],
    edges: impl Fn(&str) -> Option<u64>,
) -> Option<String> {
    why_none_named(inputs, edges, |c| c)
}

/// `why_none`, its channels under the names `shown` gives `channels`, by their recorded names;
/// where two channels would read alike, each under its own. Held to testdata/view/why-none.json.
pub fn why_none_shown<'a>(
    inputs: &'a [(String, recipe::Input)],
    channels: &'a [String],
    shown: impl Fn(&'a str) -> &'a str,
    edges: impl Fn(&str) -> Option<u64>,
) -> Option<String> {
    let says = why_none_named(inputs, &edges, &shown)?;
    let mut names = HashSet::new();
    match channels.iter().all(|c| names.insert(shown(c))) {
        true => Some(says),
        false => why_none(inputs, edges),
    }
}

/// `why_none`, each channel in the words under `named`'s name for it.
fn why_none_named<'a>(
    inputs: &'a [(String, recipe::Input)],
    edges: impl Fn(&str) -> Option<u64>,
    named: impl Fn(&'a str) -> &'a str,
) -> Option<String> {
    let wired: Vec<(&str, &str)> = (inputs.iter())
        .filter_map(|(p, i)| match i {
            recipe::Input::Channel(c) => Some((p.as_str(), c.as_str())),
            recipe::Input::Analysis(_) => None,
        })
        .collect();
    for (k, &(p, c)) in wired.iter().enumerate() {
        if let Some((q, _)) = wired[..k].iter().find(|(_, d)| *d == c) {
            let c = named(c);
            return Some(tr!(
                "{first} and {second} are on the same channel, {channel}.",
                first = q,
                second = p,
                channel = c
            ));
        }
    }
    let silent: Vec<String> = (wired.iter())
        .filter(|(_, c)| edges(c) == Some(0))
        .map(|&(p, c)| {
            let channel = named(c);
            tr!(
                "{port}'s channel, {channel}, has no edges.",
                port = p,
                channel
            )
        })
        .collect();
    (!silent.is_empty()).then(|| silent.join(" "))
}

/// The port a wire decoder reads its clock on, by its name, as the decoders name theirs: SWD's
/// SWCLK, JTAG's TCK, cJTAG's TCKC, I2C's SCL, SPI's SCK, the clock
/// decoder's clock.
pub fn clock_port(def: &Definition) -> Option<&str> {
    def.wire_input()?;
    (def.ports.iter())
        .map(|p| p.name.as_ref())
        .find(|n: &&str| {
            let n = n.to_ascii_uppercase();
            n.contains("CLK") || n.contains("TCK") || matches!(&*n, "SCL" | "SCK" | "CLOCK")
        })
}

/// The channel with clearly the most edges, by `edges`: twice as many as any other at least.
pub fn busiest(channels: &[String], edges: impl Fn(&str) -> Option<u64>) -> Option<&str> {
    // The most edges and its channel, and the most of any other.
    let (mut most, mut next): (Option<(u64, &str)>, u64) = (None, 0);
    for c in channels {
        let Some(n) = edges(c) else {
            continue;
        };
        match most {
            Some((m, _)) if n <= m => next = next.max(n),
            _ => {
                next = most.map_or(next, |(m, _)| next.max(m));
                most = Some((n, c));
            }
        }
    }
    most.filter(|&(m, _)| m > 0 && m >= next.saturating_mul(2))
        .map(|(_, c)| c)
}

/// What an add list says beside a preset's name: a stack where one of its analyses reads another,
/// else how many decoders it adds side by side.
pub fn preset_says(preset: &Recipe) -> String {
    let reads = |i: &recipe::Input| matches!(i, recipe::Input::Analysis(_));
    let mut inputs = preset.analyses.iter().flat_map(|a| &a.inputs);
    match (inputs.any(|(_, i)| reads(i)), preset.analyses.len()) {
        (true, _) => tr!("a stack").to_owned(),
        (false, n) => tr_n!(n, "{n} decoder", "{n} decoders", n),
    }
}

/// `recipe` on `channels`, each shown as `shown` gives it, as `Recipe::on_channels` starts a form,
/// with two guesses for a port that no channel is named for: a wire decoder's clock takes the
/// channel with clearly the most edges (`busiest`), where no other port of its table is on it, and
/// the one port of a table still in need of a channel takes the one channel no port is on.
pub fn on_channels<'a>(
    recipe: &Recipe,
    registry: &Registry,
    channels: &'a [String],
    shown: impl Fn(&'a str) -> &'a str,
    edges: impl Fn(&str) -> Option<u64>,
) -> Recipe {
    let mut on = recipe.on_channels(registry, channels, shown);
    if let Some(busy) = busiest(channels, edges) {
        clocks_on(&mut on, registry, busy);
    }
    for k in 0..on.analyses.len() {
        let a = &on.analyses[k];
        let Some(def) = (registry.find(&a.decoder, a.version))
            .map(|e| e.definition())
            .filter(|d| d.wire_input().is_some())
        else {
            continue;
        };
        if a.inputs
            .iter()
            .any(|(_, i)| matches!(i, recipe::Input::Analysis(_)))
        {
            continue;
        }
        let open =
            |p: &&PortDecl| !p.optional && a.inputs.iter().all(|(n, _)| p.name != n.as_str());
        let taken = |c: &String| {
            (on.analyses.iter().flat_map(|a| &a.inputs))
                .any(|(_, i)| matches!(i, recipe::Input::Channel(x) if x == c))
        };
        let port = only(def.ports.iter().filter(open)).map(|p| p.name.to_string());
        let left = only(channels.iter().filter(|c| !taken(c)));
        if let Some((port, c)) = port.zip(left) {
            give(&mut on.analyses[k], def, &port, c);
        }
    }
    on
}

/// The one item of `of`, where it has one alone.
fn only<T>(mut of: impl Iterator<Item = T>) -> Option<T> {
    of.next().filter(|_| of.next().is_none())
}

/// Port `port` of `a`, which has no channel, on channel `c`, in the decoder's order of ports, as
/// `Recipe::on_channels` gives them.
fn give(a: &mut recipe::Analysis, def: &Definition, port: &str, c: &str) {
    let place = |p: &str| def.ports.iter().position(|d| d.name.as_ref() == p);
    let at = (a.inputs.iter())
        .take_while(|(p, _)| place(p) < place(port))
        .count();
    let input = (port.to_owned(), recipe::Input::Channel(c.to_owned()));
    a.inputs.insert(at, input);
}

/// Each wire decoder's clock port of `on` that has no channel on `busy`, where no other port of
/// its table is on it. A table that reads another's items has no use for one.
fn clocks_on(on: &mut Recipe, registry: &Registry, busy: &str) {
    let on_wires = |a: &&mut recipe::Analysis| {
        !(a.inputs.iter()).any(|(_, i)| matches!(i, recipe::Input::Analysis(_)))
    };
    for a in on.analyses.iter_mut().filter(on_wires) {
        let Some(def) = registry.find(&a.decoder, a.version).map(|e| e.definition()) else {
            continue;
        };
        let Some(port) = clock_port(def) else {
            continue;
        };
        let taken = |c: &str| {
            (a.inputs.iter()).any(|(_, i)| matches!(i, recipe::Input::Channel(x) if x == c))
        };
        if a.inputs.iter().all(|(p, _)| p != port) && !taken(busy) {
            give(a, def, port, busy);
        }
    }
}

static NOTHING: BTreeMap<Id, Item> = BTreeMap::new();

/// What a lane draws this frame: the drawn chain's items where it meets the window, else the
/// record's summaries or none, over the record's overview or the tally's density. The window last
/// asked for, where it was left to the counts, draws from them, as it does opened afresh, whatever
/// chain covers it. While the counts draw the window last asked for, another draws from the chain
/// only where the chain covers it, as a frame of an ease does before its window is asked for: a
/// chain that only meets it holds another window's items.
pub struct Source<'a> {
    pub items: &'a BTreeMap<Id, Item>,
    pub store: &'a Store,
    pub density: &'a Density,
    pub settled: Tick,
    pub lost: &'a [Span],
    /// Where the lane's decoder stopped, and why: from there on nothing comes, and `settled` is no
    /// further. None of a provisional window, which began without what the pass knows: the pass may
    /// not stop where it does.
    pub stopped: Option<&'a StoppedAt>,
    pub provisional: bool,
    /// No chain draws the window, as it is left underived, or none is ready yet: the lane draws its
    /// rows' counts, as where it is crowded, but for its rows of summary kinds (`summary_rows`).
    /// False of an analysis of summaries alone, whose items are all here.
    pub to_counts: bool,
}

impl Source<'_> {
    /// Whether a view draws the analysis's rows as counts over `window`, `width` points wide: no
    /// chain draws it, or it is crowded there.
    pub fn counted(&self, window: &Range<i64>, width: f32) -> bool {
        self.to_counts || self.density.crowded(window, width)
    }
}

impl Running {
    /// Whether the chain of wire analysis lane `root` is of summaries alone: it derives no window.
    pub fn summary_chain(&self, root: usize) -> bool {
        (self.lanes.iter())
            .filter(|l| l.root == root)
            .all(|l| summaries_only(&l.schema))
    }

    /// Lane `k`'s summary items: the record's, else those its pass handed over as they closed;
    /// none where its schema has no summary kind. What it draws where no chain meets the window,
    /// and in the rows of summary kinds of a crowded window (`summary_rows`).
    pub fn summaries_of(&self, k: usize) -> Option<&Store> {
        let lane = &self.lanes[k];
        (lane.summaries.as_ref()).or_else(|| has_summaries(&lane.schema).then_some(&lane.passed))
    }

    /// The reach of lane `k`'s summary items, for `summary_rows`.
    pub fn summary_reach(&self, k: usize) -> Reach {
        self.lanes[k].reach
    }

    /// The summary items lane `k` draws in the rows of summary kinds of a crowded window, with
    /// their reach: `summaries_of`, or those from before its decoder changed, as `source`.
    pub fn summaries_drawn(&self, k: usize) -> Option<(&Store, Reach)> {
        match self.kept.of(k) {
            Some(held) => held.summaries.as_ref().map(|(s, reach)| (s, *reach)),
            None => Some((self.summaries_of(k)?, self.summary_reach(k))),
        }
    }

    /// Lane `k`'s item `id` as the window `window` shows it (`shown_item`), else as the span decoded
    /// for a list holds it: one chosen there may be among the window's counts.
    pub fn item_in(&self, k: usize, window: &Range<i64>, id: &Id) -> Option<&Item> {
        let summaries = self.summaries_of(k).map(Store::items);
        shown_item(self.source(k, window).items, summaries, id)
            .or_else(|| self.listed_whole(k)?.items().get(id))
    }

    /// Whether lane `k` still waits on a chain deriving a span that holds `window`: its root's
    /// chain being derived covers the window, and the lane hasn't taken it.
    pub fn deriving(&self, k: usize, window: &Range<i64>) -> bool {
        (self.chains[self.lanes[k].root].pending.as_ref()).is_some_and(|c| {
            !c.taken(k) && c.axis.start <= window.start && window.end <= c.axis.end
        })
    }

    /// The stretch of the axis, about `window`, that the items `source` gives of lane `k` were
    /// derived over: none where it draws its summaries and its counts.
    pub fn derived_over(&self, k: usize, window: &Range<i64>) -> Option<&Range<i64>> {
        self.chain_over(k, window).map(|c| &c.axis)
    }

    /// The part of `reach`, around an item of lane `k` or a note, which is of none, over which the
    /// items about `window` of every lane on other wires were derived: empty where one draws its
    /// counts, and all of it where there is none.
    pub fn derived_beside(
        &self,
        k: impl Into<Option<usize>>,
        reach: &Range<i64>,
        window: &Range<i64>,
    ) -> Range<i64> {
        let own = k.into().map(|k| self.lanes[k].root);
        let mut others = (0..self.lanes.len()).filter(|&k| Some(self.lanes[k].root) != own);
        let all = others.try_fold(reach.clone(), |held, k| {
            match self.derived_over(k, window) {
                Some(at) => Some(held.start.max(at.start)..held.end.min(at.end)),
                None => (!self.source(k, window).to_counts).then_some(held),
            }
        });
        all.filter(|held| !held.is_empty())
            .unwrap_or(reach.start..reach.start)
    }

    fn chain_over(&self, k: usize, window: &Range<i64>) -> Option<&Chain> {
        let root = self.lanes[k].root;
        let chains = &self.chains[root];
        let left = chains.to_counts && self.skipped[root].as_ref() == Some(window);
        (chains.of(k))
            .filter(|c| c.axis.start < window.end && window.start < c.axis.end)
            .filter(|c| {
                !chains.to_counts || (c.axis.start <= window.start && window.end <= c.axis.end)
            })
            .filter(|_| !left)
    }

    /// What lane `k` draws over `window`: the chain it draws (`Chains::of`) where that meets the
    /// window, else its summaries and its counts; what it drew before its decoder changed, until
    /// it has decoded the window (`DecodeOptions::keeps_drawn`).
    pub fn source(&self, k: usize, window: &Range<i64>) -> Source<'_> {
        if let Some(held) = self.kept.of(k) {
            return held.source();
        }
        let lane = &self.lanes[k];
        let chain = self.chain_over(k, window).and_then(|c| {
            Some((
                c,
                self.host.window_run(c.id, lane.id)?,
                c.densities.get(k)?.as_ref()?,
            ))
        });
        match chain {
            Some((c, run, density)) => self.source_run(k, run, density, c.provisional),
            None => self.source_counts(k),
        }
    }

    /// What lane `k` draws from its `run` of a window chain, with that run's `density`.
    fn source_run<'a>(
        &'a self,
        k: usize,
        run: RunView<'a>,
        density: &'a Density,
        provisional: bool,
    ) -> Source<'a> {
        // The chain can come to where its decoder stops before the pass does.
        let stopped = self.host.stopped(self.lanes[k].id).or(run.stopped());
        let stopped = stopped.filter(|_| !provisional);
        Source {
            items: run.store().items(),
            store: run.store(),
            density,
            // The chain has emitted every item starting before its frontier; one still open
            // there draws as open, not as input not decoded yet. Finished, it has decoded
            // everything, whatever its last frontier, and stopped, everything to there.
            settled: match (run.finished(), stopped) {
                (Some(_), _) => Tick::MAX,
                (None, Some(stop)) if run.over() => stop.at,
                _ => run.start_frontier(),
            },
            lost: run.lost(),
            stopped,
            provisional,
            to_counts: false,
        }
    }

    /// What lane `k` draws with no window chain: its summaries and its counts.
    fn source_counts(&self, k: usize) -> Source<'_> {
        let lane = &self.lanes[k];
        let stopped = self.host.stopped(lane.id);
        Source {
            items: self.summaries_of(k).map_or(&NOTHING, |s| s.items()),
            store: self.summaries_of(k).unwrap_or(&self.empty),
            density: lane.overview.as_ref().unwrap_or(&lane.tally),
            // Nothing is left to decode where the record's overview draws, or once the
            // pass is over, whatever its last frontier.
            settled: match (lane.overview.is_some(), stopped) {
                (false, Some(stop)) => stop.at,
                (false, None) if !self.host.over(lane.id) => self.host.settled(lane.id),
                _ => Tick::MAX,
            },
            lost: self.host.lost(lane.id),
            stopped,
            provisional: false,
            // Its items here are its summaries alone. Drawn as items, its other rows would be
            // empty until a chain comes.
            to_counts: !summaries_only(&lane.schema),
        }
    }

    /// Whether lane `k` may hold an item of `kind`'s row starting before `start`, and one starting
    /// after it (`start` an item's start, in its ticks), by its record's overview or its pass's
    /// tally of the whole recording: where neither says none, as ahead of the pass, it may. A row
    /// holds kinds besides `kind`, so a may is no more than that.
    pub fn row_beyond(&self, k: usize, kind: KindId, start: Tick) -> (bool, bool) {
        let lane = &self.lanes[k];
        let density = lane.overview.as_ref().unwrap_or(&lane.tally);
        let Some(n) = lane.schema.kind(kind).map(|d| d.row) else {
            return (true, true);
        };
        let Some(r) = density.rows().iter().position(|&x| x == n) else {
            return (true, true);
        };
        let Some(at) = lane.map.axis(start) else {
            return (true, true);
        };
        let scale = density.row_scale(r, 0.0);
        let before = density.row_count(r, scale, i64::MIN, at).0 > 0;
        let after = density
            .row_count(r, scale, at.saturating_add(1), i64::MAX)
            .0
            > 0;
        let whole = lane.overview.is_some() || self.host.over(lane.id);
        let reached = whole || self.host.settled(lane.id) > start;
        (before || !reached, after || !whole)
    }

    /// The nearest stretch of axis ticks past `at`, or before it where not `next`, where lane
    /// `k`'s row of `kind` counts items, by its record's overview or its pass's tally
    /// (`Density::row_nearest`). And whether those counts cover that way whole, as a record's do,
    /// and those of a pass that is over, rather than stopping where the pass has come to.
    pub fn row_stretch(
        &self,
        k: usize,
        kind: KindId,
        at: i64,
        next: bool,
    ) -> (Option<Range<i64>>, bool) {
        let Some(lane) = self.lanes.get(k) else {
            return (None, true);
        };
        let density = lane.overview.as_ref().unwrap_or(&lane.tally);
        let whole = lane.overview.is_some() || self.host.over(lane.id);
        let settled = lane.map.axis_saturating(self.host.settled(lane.id));
        let row = (lane.schema.kind(kind).map(|d| d.row))
            .and_then(|n| density.rows().iter().position(|&x| x == n));
        let stretch = row.and_then(|r| density.row_nearest(r, at, next));
        (stretch, whole || (!next && settled >= at))
    }

    /// How far lane `k`'s pass has gone: where the record gives its chain whole, to the
    /// recording's end.
    pub fn reached(&self, k: usize) -> Reached {
        let id = self.lanes[k].id;
        match self.held(k) {
            true => Reached {
                settled: Tick::MAX,
                finished: Some(self.lanes[k].map.first_at(self.recording.length())),
                stopped: None,
            },
            false => Reached {
                settled: self.host.settled(id),
                finished: self.host.finished(id),
                stopped: self.host.stopped(id).map(|s| s.at),
            },
        }
    }
}

/// Of `settings`, those not at their default, as a recipe keeps them: a time as long as its
/// default in ticks `tick` long is at it.
fn not_default(
    def: &escapement_tickwave_decode::Definition,
    settings: Vec<(String, Setting)>,
    tick: Option<escapement_tickwave_decode::TickLength>,
) -> Vec<(String, Setting)> {
    (settings.into_iter())
        .filter(|(n, v)| {
            let Some(d) = def.settings.iter().find(|d| d.name == n.as_str()) else {
                return true;
            };
            if let (SettingType::Time { default }, Setting::Time(t)) = (&d.ty, v) {
                let ticks = |x: escapement_tickwave_decode::Time| tick.and_then(|k| d.ticks(x, k));
                return t != default && (ticks(*t).is_none() || ticks(*t) != ticks(*default));
            }
            settings::default_of(d).is_none_or(|default| *v != default)
        })
        .collect()
}

/// Time setting `id` as `bound` holds it: its ticks, as a time, or its `default` where that is as
/// many, which it's then at (`not_default`).
pub fn setting_time(
    bound: &Bound,
    id: SettingId,
    decl: &SettingDecl,
    default: Time,
) -> Option<Time> {
    let ticks = bound.time(id).ok()?;
    if bound.tick().and_then(|t| decl.ticks(default, t)) == Some(ticks) {
        return Some(default);
    }
    match ticks {
        0 => Some(Time::ZERO),
        t => decl.time_of(t, bound.tick()?),
    }
}

/// Every setting an analysis takes, at the value it is bound with.
pub fn held(def: &Definition, bound: &Bound) -> Vec<(String, Setting)> {
    (def.settings.iter().enumerate())
        .filter(|(_, d)| d.applies_to(bound.input()))
        .filter_map(|(s, d)| {
            let id = SettingId(u16::try_from(s).ok()?);
            let value = match &d.ty {
                SettingType::Flag { .. } => Setting::Flag(bound.flag(id).ok()?),
                SettingType::Int { .. } => Setting::Int(bound.int(id).ok()?),
                SettingType::Choice { names, .. } => {
                    Setting::Name(names.get(bound.choice(id).ok()?)?.clone())
                }
                SettingType::List { .. } => Setting::List(bound.list(id).ok()?.to_vec()),
                &SettingType::Time { default } => {
                    Setting::Time(setting_time(bound, id, d, default)?)
                }
                &SettingType::Decimal { places, .. } => {
                    Setting::Decimal(Decimal::new(bound.decimal(id).ok()?, places)?)
                }
                _ => return None,
            };
            Some((d.name.to_string(), value))
        })
        .collect()
}

/// What takes the analyses as bound under one recipe to another (`Running::recipe_changes`).
#[derive(Clone, Debug, PartialEq)]
pub enum Taking {
    /// The settings that differ, then the analyses added, each after the one it reads: made one
    /// at a time on the decode as it runs, its other chains going on as they were.
    Changes(Vec<Change>),
    /// An analysis left out, or one whose id stays with another decoder, version or inputs: the
    /// recipe is bound afresh, as a removal binds what is left.
    Afresh,
}

/// A change the reader asked for: in the decoder dialog, or from a track's name.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// The analysis at this place bound with these settings, every one it takes.
    Settings(usize, Vec<(String, Setting)>),
    /// These analyses added; their ids may need renaming beside those there.
    Add(Recipe),
    /// The analysis at this place, and every one that reads it, removed.
    Remove(usize),
    /// The analysis at this place with its wire port of this name on this channel, or on none:
    /// every analysis bound afresh.
    Input(usize, String, Option<String>),
    /// The analysis at this place with each wire port named on its channel, or on none, and these
    /// settings, every one it takes, made at once: every analysis bound afresh, or its chain
    /// decoded again where no port moves, as `Settings` does.
    Edit(usize, Vec<(String, Option<String>)>, Vec<(String, Setting)>),
    /// The analysis at this place moved to this place among its siblings (those reading the
    /// analysis it reads, or the wire analyses), with everything stacked on it: its table and
    /// theirs go together before or after the sibling's. Nothing decodes again.
    Move(usize, usize),
    /// The analysis at this place called this, or by its decoder's name: what is typed read by
    /// `named`. Nothing decodes again.
    Name(usize, Option<String>),
}

/// Why a change of an analysis the decode doesn't hold is refused.
pub const NO_SUCH_ANALYSIS: &str = "no such analysis";

impl Change {
    /// The place of the analysis it changes, None for analyses added.
    pub fn analysis(&self) -> Option<usize> {
        match self {
            Self::Settings(k, _)
            | Self::Remove(k)
            | Self::Input(k, ..)
            | Self::Edit(k, ..)
            | Self::Move(k, _)
            | Self::Name(k, _) => Some(*k),
            Self::Add(_) => None,
        }
    }
}

/// The label `typed` gives a decoder whose own name is `own`, without the spaces around it: none
/// where nothing is left, or its own name. The cases are in testdata/view/decoder-name.json.
pub fn named(typed: &str, own: &str) -> Option<String> {
    let typed = typed.trim();
    (!typed.is_empty() && typed != own).then(|| typed.to_owned())
}

/// `added` without each analysis that one in `now` stands for already: the same decoder, of the
/// same version, on the same inputs, once an input from another of `added` is taken from the
/// analysis that stands for that one. `added`'s ids are apart from `now`'s already
/// (`Recipe::fresh`). Where it leaves none, why not, with the decoders' names in `registry`.
pub fn not_bound(now: &Recipe, added: &Recipe, registry: &Registry) -> Result<Recipe, String> {
    let mut taken: Vec<(&str, &str)> = vec![];
    let mut rest = vec![];
    for a in &added.analyses {
        let inputs: Vec<(String, recipe::Input)> = (a.inputs.iter())
            .map(|(port, i)| {
                let i = match i {
                    recipe::Input::Analysis(up) => recipe::Input::Analysis(
                        (taken.iter().find(|(from, _)| from == up))
                            .map_or_else(|| up.clone(), |(_, to)| (*to).to_owned()),
                    ),
                    c => c.clone(),
                };
                (port.clone(), i)
            })
            .collect();
        let same = (now.analyses.iter()).find(|b| {
            (b.decoder == a.decoder && b.version == a.version)
                && b.inputs.len() == inputs.len()
                && inputs.iter().all(|i| b.inputs.contains(i))
        });
        match same {
            Some(b) => taken.push((&a.id, &b.id)),
            None => rest.push(Planned {
                inputs,
                ..a.clone()
            }),
        }
    }
    if !rest.is_empty() {
        return Ok(Recipe { analyses: rest });
    }
    let [one] = &added.analyses[..] else {
        return Err(tr!("each decoder of it is here already").into());
    };
    let label =
        (registry.find(&one.decoder, one.version)).map_or(one.decoder.as_str(), |e| &e.label);
    let on: Vec<String> = (one.inputs.iter())
        .map(|(_, i)| match i {
            recipe::Input::Channel(c) => c.clone(),
            recipe::Input::Analysis(up) => {
                let id =
                    (taken.iter().find(|(from, _)| from == up)).map_or(up.as_str(), |(_, to)| to);
                (now.analyses.iter().find(|b| b.id == id))
                    .and_then(|b| {
                        b.label
                            .clone()
                            .or_else(|| Some(registry.find(&b.decoder, b.version)?.label.clone()))
                    })
                    .unwrap_or_else(|| id.to_owned())
            }
        })
        .collect();
    let on = (on.into_iter())
        .reduce(|first, second| tr!("{first} and {second}", first, second))
        .unwrap_or_default();
    Err(tr!(
        "{label} on {channels} is here already",
        label,
        channels = on
    ))
}

/// The table a form starts decoder `d` from, reading `inputs`. Its id is the decoder's name, without
/// whose it is for one from a module: a citation's parts end at a slash.
pub fn table_of(d: &Definition, inputs: Vec<(String, recipe::Input)>) -> Planned {
    Planned {
        id: given::own_name(d).to_owned(),
        decoder: d.name.to_string(),
        version: d.version,
        label: None,
        inputs,
        settings: vec![],
    }
}

/// What the decoder dialog adds of `added`, beside `recipe`, the analyses as the reader has them:
/// `added` renamed apart from them and from the sidecar's `generators` (`Recipe::fresh`), without
/// each analysis one bound stands for already (`not_bound`); why not, where that leaves none. A
/// recipe a page sets adds every table it gives.
pub fn tab_added(
    recipe: &Recipe,
    generators: &[String],
    added: &Recipe,
    registry: &Registry,
) -> Result<Recipe, String> {
    let added = added.fresh(|id| {
        recipe.analyses.iter().any(|a| a.id == id) || generators.iter().any(|g| g == id)
    });
    not_bound(recipe, &added, registry)
}

/// Lanes `ks` by `key`. The lane breaks a tie, so the order is total, and every such order here
/// is one sort of `(usize, usize)`.
fn by_key(ks: impl Iterator<Item = usize>, key: impl Fn(usize) -> usize) -> Vec<usize> {
    let mut by: Vec<(usize, usize)> = ks.map(|k| (key(k), k)).collect();
    by.sort_unstable();
    by.into_iter().map(|(_, k)| k).collect()
}

impl Running {
    /// The lanes in the order their tracks show: each wire analysis's, then each analysis stacked
    /// on it right under the one it reads, those on one in their tables' order.
    pub fn stack_order(&self) -> Vec<usize> {
        fn under(lanes: &[Lane], by: &[usize], k: usize, out: &mut Vec<usize>) {
            out.push(k);
            for &j in by {
                if lanes[j].reads == Some(k) {
                    under(lanes, by, j, out);
                }
            }
        }
        let by = self.in_table_order();
        let mut out = vec![];
        for &k in &by {
            if self.lanes[k].reads.is_none() {
                under(&self.lanes, &by, k, &mut out);
            }
        }
        out
    }

    /// The lanes in their tables' order in the recipe as bound; one the recipe lacks last.
    fn in_table_order(&self) -> Vec<usize> {
        by_key(0..self.lanes.len(), |k| {
            self.place(&self.recipe, k).unwrap_or(usize::MAX)
        })
    }

    /// Where lane `k`'s table is in `r`.
    fn place(&self, r: &Recipe, k: usize) -> Option<usize> {
        let name = self.host.name(self.lanes[k].id);
        r.analyses.iter().position(|a| a.id == name)
    }

    /// Lane `k` and every lane stacked on it, near or far.
    fn stacked_on(&self, k: usize) -> Vec<usize> {
        (0..self.lanes.len())
            .filter(|&j| self.decoded_from(j).contains(&k))
            .collect()
    }

    /// Moves lane `k` to place `at` among its siblings in `recipe`, with everything stacked on it
    /// (`Change::Move`): its block of tables goes before the block of the sibling it passes going
    /// up, or after it going down. The lanes keep their items, and their passes go on.
    fn move_lane(&mut self, k: usize, at: usize, recipe: &mut Recipe) -> Result<(), String> {
        let lane = self.lanes.get(k).ok_or(NO_SUCH_ANALYSIS)?;
        let parent = lane.reads;
        let siblings: Vec<usize> = (self.in_table_order().into_iter())
            .filter(|&j| self.lanes[j].reads == parent)
            .collect();
        let from = siblings
            .iter()
            .position(|&j| j == k)
            .expect("among its siblings");
        let at = at.min(siblings.len() - 1);
        if at == from {
            return Ok(());
        }
        let names = |lanes: Vec<usize>| -> Vec<String> {
            (lanes.into_iter())
                .map(|j| self.host.name(self.lanes[j].id).to_owned())
                .collect()
        };
        let block = names(self.stacked_on(k));
        let theirs = names(self.stacked_on(siblings[at]));
        let (moving, mut rest): (Vec<Planned>, Vec<Planned>) =
            (recipe.analyses.drain(..)).partition(|a| block.contains(&a.id));
        let places = (rest.iter().enumerate())
            .filter(|(_, a)| theirs.contains(&a.id))
            .map(|(i, _)| i);
        let to = match at < from {
            true => places.min(),
            false => places.max().map(|i| i + 1),
        }
        .unwrap_or(rest.len());
        rest.splice(to..to, moving);
        recipe.analyses = rest;
        self.recipe = recipe.clone();
        Ok(())
    }

    /// Each decoder in `registry` that can read an analysis here and doesn't already, under
    /// `recipe`, the analyses as the reader has them: the analysis's lane, the decoder's place in
    /// the registry, and the port it reads by, in lane order.
    pub fn fits(&self, registry: &Registry, recipe: &Recipe) -> Vec<(usize, usize, String)> {
        let mut out = vec![];
        for (k, lane) in self.lanes.iter().enumerate() {
            let read = self.host.definition(lane.id);
            for (e, entry) in registry.decoders.iter().enumerate() {
                let Some(port) = settings::reads(entry.definition(), read) else {
                    continue;
                };
                let d = entry.definition();
                let one = Planned {
                    id: d.name.to_string(),
                    decoder: d.name.to_string(),
                    version: d.version,
                    label: None,
                    inputs: vec![(
                        port.clone(),
                        recipe::Input::Analysis(self.host.name(lane.id).to_owned()),
                    )],
                    settings: vec![],
                };
                let one = Recipe {
                    analyses: vec![one],
                };
                if not_bound(recipe, &one, registry).is_ok() {
                    out.push((k, e, port));
                }
            }
        }
        out
    }

    /// Makes `change` to the analyses as bound and to `recipe`, the analyses as the reader has
    /// them, binding through `registry`: a setting changed decodes its chain again, an analysis
    /// added joins the host, and each reads the record again. Why it was refused goes in
    /// `refused`, and nothing there where it was made. A removal makes nothing here: the recipe
    /// without the analysis and every one that reads it comes back, for the host to bind afresh.
    pub fn apply(
        &mut self,
        change: Change,
        recipe: &mut Recipe,
        refused: &mut Option<String>,
        registry: &Registry,
    ) -> Option<Recipe> {
        if change.analysis().is_some_and(|k| k >= self.lanes.len()) {
            *refused = Some(NO_SUCH_ANALYSIS.into());
            return None;
        }
        if self.unchanged(&change) {
            *refused = None;
            return None;
        }
        match change {
            Change::Settings(k, settings) => match self.rebind(k, &settings) {
                Ok(()) => {
                    *refused = None;
                    let id = self.host.name(self.lanes[k].id);
                    let def = self.host.definition(self.lanes[k].id);
                    let tick = self.host.settings(self.lanes[k].id).tick();
                    if let Some(a) = recipe.analyses.iter_mut().find(|a| a.id == id) {
                        a.settings = not_default(def, settings, tick);
                    }
                    self.reread(recipe, &[self.lanes[k].root]);
                }
                Err(why) => *refused = Some(why),
            },
            Change::Add(added) => {
                let added = added.fresh(|id| recipe.analyses.iter().any(|a| a.id == id));
                *refused = None;
                for a in added.analyses {
                    match self.add(registry, &a) {
                        Ok(()) => {
                            recipe.analyses.push(a);
                            // Added, its chain is at its start: decoded again, or not run yet.
                            let root = self.lanes[self.lanes.len() - 1].root;
                            self.reread(recipe, &[root]);
                        }
                        Err(why) => {
                            *refused = Some(why);
                            break;
                        }
                    }
                }
            }
            Change::Remove(k) => {
                let rest = recipe.without(self.host.name(self.lanes[k].id));
                // One left out that reads it has no track, so the reader isn't shown it go: it
                // stays, and the sidecar's check refuses the tables, naming it.
                let stays = |a: &&Planned| rest.analyses.contains(a) || self.is_left_out(a);
                let analyses = recipe.analyses.iter().filter(stays).cloned().collect();
                return Some(Recipe { analyses });
            }
            Change::Input(k, port, channel) => {
                return self.apply(
                    Change::Edit(k, vec![(port, channel)], vec![]),
                    recipe,
                    refused,
                    registry,
                );
            }
            Change::Edit(k, inputs, settings) if inputs.is_empty() => {
                return self.apply(Change::Settings(k, settings), recipe, refused, registry);
            }
            Change::Move(k, at) => match self.move_lane(k, at, recipe) {
                Ok(()) => *refused = None,
                Err(why) => *refused = Some(why.to_owned()),
            },
            Change::Name(k, label) => {
                *refused = None;
                let at = self.place(recipe, k)?;
                let a = &mut recipe.analyses[at];
                a.label = label;
                let own = registry.find(&a.decoder, a.version);
                self.lanes[k].name = (a.label.clone())
                    .or_else(|| Some(own?.label.clone()))
                    .unwrap_or_else(|| a.decoder.clone());
                self.recipe = recipe.clone();
            }
            Change::Edit(k, inputs, settings) => match self.rewired(k, inputs, settings, recipe) {
                Ok(to) => {
                    *refused = None;
                    return Some(to);
                }
                Err(why) => *refused = Some(why),
            },
        }
        None
    }

    /// `recipe` with analysis `k`'s ports on `inputs` and with `settings`, for the host to bind
    /// afresh, or why it can't be.
    fn rewired(
        &self,
        k: usize,
        inputs: Vec<(String, Option<String>)>,
        settings: Vec<(String, Setting)>,
        recipe: &Recipe,
    ) -> Result<Recipe, String> {
        let def = self.host.definition(self.lanes[k].id);
        for (port, channel) in &inputs {
            let decl = (def.ports.iter().find(|p| p.name == port.as_str()))
                .ok_or_else(|| tr!("{name} has no port {port}", name = def.name, port))?;
            match channel {
                Some(c) if !self.channels.contains(c) => {
                    return Err(tr!("the recording has no channel {channel}", channel = c));
                }
                None if !decl.optional => return Err(tr!("{port} needs a channel", port)),
                _ => {}
            }
        }
        // Every port as the change leaves it, as lines go from one count to another together.
        let id = self.host.name(self.lanes[k].id);
        let was = recipe.analyses.iter().find(|a| a.id == id);
        let wrong = def.wrong_lines(|p| {
            let moved = inputs.iter().rev().find(|(n, _)| p.name == n.as_str());
            match moved {
                Some((_, channel)) => channel.is_some(),
                None => was.is_some_and(|a| a.channel(&p.name).is_some()),
            }
        });
        if let Some(wrong) = wrong {
            return Err(wrong.to_string());
        }
        let tick = self.host.settings(self.lanes[k].id).tick();
        let mut to = recipe.clone();
        if let Some(a) = to.analyses.iter_mut().find(|a| a.id == id) {
            for (port, channel) in inputs {
                let at = a.inputs.iter().position(|(n, _)| *n == port);
                match (at, channel) {
                    (Some(at), Some(c)) => a.inputs[at].1 = recipe::Input::Channel(c),
                    (Some(at), None) => drop(a.inputs.remove(at)),
                    (None, Some(c)) => a.inputs.push((port, recipe::Input::Channel(c))),
                    (None, None) => {}
                }
            }
            // Only where the form gave them: a port alone keeps the settings as they are.
            if !settings.is_empty() {
                a.settings = not_default(def, settings, tick);
            }
        }
        Ok(to)
    }

    /// Takes recipe `to` in place of `recipe`, the analyses as the reader has them, every table in
    /// `to` checked first (`recipe_changes`), so a refused one leaves the decode as it was: the
    /// settings that differ and the analyses added a change at a time (`apply`), or where `to`
    /// leaves one out or binds one otherwise, `to` back, for the host to bind afresh. Why it was
    /// refused goes in `refused`.
    pub fn take_recipe(
        &mut self,
        recipe: &mut Recipe,
        to: &Recipe,
        refused: &mut Option<String>,
        registry: &Registry,
    ) -> Option<Recipe> {
        *refused = None;
        let changes = match self.recipe_changes(recipe, to) {
            Ok(Taking::Changes(changes)) => changes,
            Ok(Taking::Afresh) => return Some(to.clone()),
            Err(why) => {
                *refused = Some(why);
                return None;
            }
        };
        for change in changes {
            if let Some(afresh) = self.apply(change, recipe, refused, registry) {
                return Some(afresh);
            }
            if refused.is_some() {
                return None;
            }
        }
        // The same tables now, in `to`'s order where the moves leave another one, as an analysis
        // added last leaves it. `to`'s ids are unique, as the check bound it, so as many tables
        // holding each of them are the same tables.
        if recipe.analyses.len() == to.analyses.len() {
            let ordered: Option<Vec<Planned>> = (to.analyses.iter())
                .map(|b| recipe.analyses.iter().find(|a| a.id == b.id).cloned())
                .collect();
            if let Some(analyses) = ordered {
                recipe.analyses = analyses;
                self.recipe = recipe.clone();
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_decode::{
        Binding, Definition, InputSpec, Source, SourceError, TickLength, Time, Window,
    };

    #[test]
    fn a_window_charges_each_frame_once_and_admits_the_limit() {
        let mut budget = WindowBudget::default();
        assert!(budget.admit(0, 1, 1));
        assert!(budget.admit(0, 1, 1));
        assert!(budget.admit(1, 16 << 10, 1));
        assert!(budget.admit(16385, 1, 4 * (744 << 10)));
        assert_eq!(budget.cost, WINDOW_BYTES);
        assert!(!budget.admit(16386, 1, 1));

        let mut compressed = WindowBudget::default();
        assert!(!compressed.admit(0, 1, 4 * (768 << 10) + 1));
    }

    #[test]
    fn a_preset_is_a_stack_only_where_one_analysis_reads_another() {
        let presets = escapement_tickwave_decoders::recipe::registry().presets;
        let says =
            |name: &str| preset_says(&presets.iter().find(|p| p.name == name).unwrap().recipe);
        assert_eq!(says("SWD, ADIv5, MEM-AP"), "a stack");
        assert_eq!(says("UART, both directions"), "2 decoders");
        let mut one = presets[0].recipe.clone();
        one.analyses.truncate(1);
        assert_eq!(preset_says(&one), "1 decoder");
    }

    /// SWD bound over tickwave's own capture, as a view binds it.
    fn swd() -> (Running, Recipe) {
        swd_with(&DecodeOptions::default())
    }

    pub(super) const WIRE: &str = r#"[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#;

    /// `swd`, decoding as `options` say.
    fn swd_with(options: &DecodeOptions) -> (Running, Recipe) {
        let recipe = Recipe::parse(WIRE).unwrap();
        let registry = escapement_tickwave_decoders::recipe::registry();
        let r = Running::bind(&swd_open, &registry, &recipe, options).unwrap();
        (r, recipe)
    }

    pub(super) fn swd_open() -> Result<Arc<Recording>, BindFailure> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fixtures/identify-swd.tickwave"
        );
        let bytes: Arc<dyn escapement_tickwave_view::Bytes> =
            Arc::new(std::fs::read(path).unwrap());
        let cache = escapement_tickwave_view::Cache::new(1 << 20);
        Ok(Arc::new(Recording::open(bytes, cache)?))
    }

    /// SWD and ADIv5 bound over a recording whose decode record's head `change` has changed, and
    /// what each says it takes from it.
    fn said_of_a_record(change: impl Fn(&mut rec::Head), recipe: &str) -> Vec<(String, String)> {
        use escapement_tickwave_decode::record;
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/decoders/swd-wait-runs.tickwave"
        );
        let file = std::fs::read(path).unwrap();
        let open = |file: &[u8]| {
            let cache = escapement_tickwave_view::Cache::new(1 << 20);
            Arc::new(Recording::open(Arc::new(file.to_vec()), cache).unwrap())
        };
        let registry = escapement_tickwave_decoders::recipe::registry();
        let made_for = Recipe::parse(&format!("{WIRE}{ADIV5}")).unwrap();
        let mut o = record::Options::default();
        o.spacing = 256;
        let mut w = record::write_with(&open(&file), &made_for, &registry, o).unwrap();
        change(&mut w.head);
        let (payload, _) = rec::payload(&w.head, &w.density, &w.chains).unwrap();
        let file = walk::tests::placed(file, &rec::record(&payload));
        let options = DecodeOptions::default();
        let recipe = Recipe::parse(recipe).unwrap();
        let recording = open(&file);
        let open = move || Ok(Arc::clone(&recording));
        let r = Running::bind(&open, &registry, &recipe, &options).unwrap();
        (0..r.lanes.len())
            .map(|k| (r.recorded_plainly(k), r.recorded(k)))
            .collect()
    }

    const ADIV5: &str = r#"[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "wire" } }
"#;

    /// Settings are what a reader can change back; a decoder's build, and tickwave's version, are
    /// not, and the words say which it is.
    #[test]
    fn a_record_not_taken_says_what_it_was_made_with() {
        let both = &format!("{WIRE}{ADIV5}");
        let said = |change: &dyn Fn(&mut rec::Head)| said_of_a_record(change, both);
        let whole = "From the recording's decode record.";
        assert!(said(&|_| ()).iter().all(|(plain, _)| plain == whole));

        let build = "as the decode record was made with another build of a decoder.";
        let version = "as the decode record was made by another version of tickwave.";
        let settings = "as the decode record was made for other settings.";
        // Of the decoder at the root, so that neither is taken.
        let wire = said(&|h| h.analyses[0].decoder += "@0123456789abcdef");
        for (plain, _) in &wire {
            assert_eq!(*plain, format!("From the pass, {build}"));
        }
        assert!(wire[0].1.starts_with("decode record: not used, stale, "));
        // Of the one that reads it: the other's own part is taken, and not the chain's checkpoints.
        let stacked = said(&|h| h.analyses[1].decoder += "@0123456789abcdef");
        assert_eq!(
            stacked[0].0,
            format!("Its counts from the decode record, its items from the pass, {build}")
        );
        assert_eq!(stacked[1].0, format!("From the pass, {build}"));

        assert_eq!(
            said(&|h| h.analyses[0].output += 1)[0].0,
            format!("From the pass, {version}")
        );
        let other: [&dyn Fn(&mut rec::Head); 2] =
            [&|h| h.host_version += 1, &|h| h.analyses[1].state += 1];
        for change in other {
            for (plain, _) in said(change) {
                assert_eq!(
                    plain,
                    format!(
                        "Its counts from the decode record, its items from the pass, {version}"
                    )
                );
            }
        }

        let turned = format!("{}settings = {{ turnaround = 2 }}\n{ADIV5}", WIRE);
        for (plain, _) in said_of_a_record(|_| (), &turned) {
            assert_eq!(plain, format!("From the pass, {settings}"));
        }
        // An output that differs says nothing where another decoder altogether is named.
        let other = said(&|h| {
            h.analyses[0].decoder = "jtag".into();
            h.analyses[0].output += 1;
        });
        assert_eq!(other[0].0, format!("From the pass, {settings}"));
    }

    /// A tally kept to a span counts the items that start in it alone, as many as one of the
    /// whole recording counts there, in less memory; and so does the tally of a pass a change of
    /// settings starts again.
    #[test]
    fn a_tally_kept_to_a_span_counts_the_items_starting_in_it_alone() {
        let span = 380_000_000..400_000_000;
        // Its count over the whole recording and over the span, and its bytes, decoded with the
        // settings as given and then, where `changed`, again with a turnaround of 2.
        let tallied = |within: Option<Range<i64>>, changed: bool| {
            let options = DecodeOptions {
                tally_within: within,
                ..DecodeOptions::default()
            };
            let (mut r, mut recipe) = swd_with(&options);
            while r.host.step().unwrap() | r.after_step() {}
            if changed {
                let registry = escapement_tickwave_decoders::recipe::registry();
                let turnaround = vec![("turnaround".to_owned(), Setting::Int(2))];
                let change = Change::Settings(0, turnaround);
                r.apply(change, &mut recipe, &mut None, &registry);
                while r.host.step().unwrap() | r.after_step() {}
            }
            let t = &r.lanes[0].tally;
            let all = t.count(0, r.recording.length(), 0.0).0;
            (all, t.count(span.start, span.end, 0.0).0, t.heap().0)
        };
        for changed in [false, true] {
            let (whole, kept) = (tallied(None, changed), tallied(Some(span.clone()), changed));
            assert_eq!((whole.0, whole.1), (191, 155), "changed: {changed}");
            assert_eq!((kept.0, kept.1), (155, 155), "changed: {changed}");
            assert!(
                kept.2 < whole.2,
                "{} bytes, the whole's {}",
                kept.2,
                whole.2
            );
        }
    }

    /// The List's limit counts every item a span decodes, the parts of others too: one item under
    /// what the span's decode holds, it is refused and its figure is what that decode holds.
    #[test]
    fn the_lists_limit_counts_the_parts_of_items() {
        let listed = |most: u64| {
            let (mut r, _) = swd_with(&DecodeOptions {
                list_at_most: most,
                ..DecodeOptions::default()
            });
            while r.host.step().unwrap() | r.after_step() {}
            let all = 0..r.recording.length();
            r.list_span(0, all).unwrap();
            while r.host.step().unwrap() | r.after_step() {}
            r
        };
        let whole = listed(u64::MAX);
        let items = whole.listed_store(0).unwrap().items();
        let parts = items.values().filter(|i| i.parent.is_some()).count();
        assert!(parts > 0, "a transfer has parts");
        let held = items.len() as u64;
        assert_eq!(listed(held).listed(), Some(Listing::Listed));
        assert_eq!(listed(held - 1).listed(), Some(Listing::TooMany(held)));
    }

    /// Where a span's chain holds more than the List decodes, it has the kinds it shows alone, taken
    /// a piece at a time: each item as a decode of it all gives it, saying what it says there, and
    /// there as soon as its piece is, but without its elements. Those too are no more than the limit.
    #[test]
    fn the_list_keeps_the_kinds_it_shows_of_a_chain_too_long() {
        let stacked = format!(
            "{WIRE}\n[[decode]]\nid = \"adi\"\ndecoder = \"adiv5\"\nversion = 1\n\
             inputs = {{ transfers = {{ analysis = \"wire\" }} }}\n"
        );
        let bound = |most: u64| {
            let recipe = Recipe::parse(&stacked).unwrap();
            let registry = escapement_tickwave_decoders::recipe::registry();
            let options = DecodeOptions {
                list_at_most: most,
                ..DecodeOptions::default()
            };
            Running::bind(&swd_open, &registry, &recipe, &options).unwrap()
        };
        let settle = |r: &mut Running| while r.host.step().unwrap() | r.after_step() {};
        let says = |r: &Running, k: usize, rows: &RowsOf| -> Vec<String> {
            let (lane, items) = (&r.lanes[k], r.listed_store(k).unwrap().items());
            let of = items.values().filter(|i| rows.kinds.contains(&i.id.kind));
            of.map(|i| {
                let words = crate::heading(&lane.schema, &lane.labels, items, i);
                let mut item = i.clone();
                item.seqs = vec![];
                format!("{words} {item:?}")
            })
            .collect()
        };
        let mut whole = bound(u64::MAX);
        let all = 0..whole.recording.length();
        whole.list_span(0, all.clone()).unwrap();
        settle(&mut whole);
        for k in 0..2 {
            let schema = whole.lanes[k].schema.clone();
            let of = |row: usize| {
                let kinds = (0..schema.kinds.len()).map(|n| KindId(n as u16));
                kinds
                    .filter(|id| schema.kind(*id).unwrap().row == row)
                    .collect::<Vec<_>>()
            };
            let rows = RowsOf {
                lane: k,
                kinds: of(schema.lead),
                marked: false,
            };
            let want = says(&whole, k, &rows);
            let held = whole.rows_held(&rows, &all);
            assert_eq!(held, want.len() as u64);

            let mut r = bound(held);
            settle(&mut r);
            r.list_rows((rows.clone(), None), all.clone()).unwrap();
            assert!(r.list_sifts());
            let mut grew = 0;
            while r.host.step().unwrap() | r.after_step() {
                let now = r.listed_store(k).map_or(0, |s| s.items().len());
                grew += usize::from(now > 0 && r.listed() != Some(Listing::Listed));
            }
            assert_eq!(r.listed(), Some(Listing::Listed));
            assert!(grew > 0, "some are there before all are");
            assert_eq!(says(&r, k, &rows), want);
            let kept = r.listed_store(k).unwrap().items().len();
            // Its bits and phases are none of a transfer list's rows.
            assert!(k > 0 || kept < whole.listed_store(k).unwrap().items().len());
            assert!(r.listed_store(1 - k).is_none());

            // Decoded again, it takes them again.
            r.rebind(0, &[]).unwrap();
            assert_eq!(r.listed(), Some(Listing::Waiting));
            settle(&mut r);
            assert_eq!(says(&r, k, &rows), want);
            r.drop_list();
            assert!(r.listed_store(k).is_none() && r.behind_store(k).is_none());

            let mut r = bound(held - 1);
            settle(&mut r);
            r.list_rows((rows.clone(), None), all.clone()).unwrap();
            assert_eq!(r.listed(), Some(Listing::TooMany(held)));
        }
    }

    /// While they are still being counted, a list asks for no rows past where the count has come.
    #[test]
    fn rows_are_asked_for_no_further_than_they_are_counted() {
        let (mut r, _) = swd();
        let all = 0..r.recording.length();
        let rows = RowsOf::every(0, r.lanes[0].schema.kinds.len());
        let mut under_way = 0;
        loop {
            let lane = &r.lanes[0];
            let come = lane.map.axis_saturating(r.host.consumed(lane.id));
            if r.done(0).is_some() && come > 0 {
                let span = r.rows_span(&rows, &all, 0..u64::MAX);
                assert!(span.end <= come.max(1), "{span:?} past {come}");
                under_way += 1;
            }
            if !(r.host.step().unwrap() | r.after_step()) {
                break;
            }
        }
        assert!(under_way > 0, "counted in one step");
        assert_eq!(r.rows_span(&rows, &all, 0..u64::MAX).end, all.end);
    }

    /// A span's rows, alone or marked alone, are those that a decode of it all has there, but for
    /// what is open where the span ends; and read through for a file, they are all of them once.
    #[test]
    fn rows_taken_a_span_at_a_time_are_those_of_the_whole() {
        let bound = || {
            let (mut r, _) = swd();
            while r.host.step().unwrap() | r.after_step() {}
            r
        };
        let mut whole = bound();
        let all = 0..whole.recording.length();
        whole.list_span(0, all.clone()).unwrap();
        while whole.host.step().unwrap() | whole.after_step() {}
        let map = whole.lanes[0].map;
        let bare = |item: &Item| {
            let mut item = item.clone();
            item.seqs = vec![];
            format!("{item:?}")
        };
        for (lead, marked) in [(true, false), (false, false), (false, true)] {
            let schema = &whole.lanes[0].schema;
            let mut rows = RowsOf::every(0, schema.kinds.len());
            let leads = |id: &KindId| schema.kind(*id).unwrap().row == schema.lead;
            rows.kinds.retain(|id| !lead || leads(id));
            rows.marked = marked;
            let of =
                |i: &&Item| rows.kinds.contains(&i.id.kind) && (!marked || crate::condition(i));
            let items = whole.listed_store(0).unwrap().items();
            let every: Vec<&Item> = items.values().filter(of).collect();
            assert_eq!(whole.rows_held(&rows, &all), every.len() as u64);
            assert!(!every.is_empty() || marked, "{rows:?}");

            let mut r = bound();
            // A host that fetches the bytes reads nothing it hasn't fetched.
            r.fetches = !lead;
            let step = |r: &mut Running| {
                let more = r.host.step().unwrap() | r.after_step();
                let plan = r.plan_search(1 << 10, |_, _| false).unwrap();
                assert!(plan.is_none() || r.fetches);
                more | plan.is_some_and(|p| {
                    r.search_on(p.search, p.root, p.to);
                    true
                })
            };
            for numbers in [0..20, 40..70, 100..140, 160..175] {
                let span = r.rows_span(&rows, &all, numbers);
                (r.list_rows((rows.clone(), Some(span.clone())), span.clone())).unwrap();
                while step(&mut r) {}
                assert_eq!(r.listed(), Some(Listing::Listed));
                let has = |i: &&Item| span.contains(&map.axis_saturating(i.start));
                let whole = |i: &&&Item| has(i) && map.axis_saturating(i.end.unwrap()) < span.end;
                let want: Vec<String> = every.iter().filter(whole).map(|i| bare(i)).collect();
                let got = r.listed_store(0).unwrap().items().values().filter(has);
                let got: Vec<String> = got.filter(|i| i.status.is_some()).map(bare).collect();
                for item in &want {
                    assert!(got.contains(item), "{span:?}: {item}");
                }
                assert!(
                    got.len() <= want.len() + 2,
                    "{} for {}",
                    got.len(),
                    want.len()
                );
            }

            r.read_rows(&rows, all.clone());
            let (mut read, mut takes) = (vec![], 0);
            loop {
                let (some, share) = r.take_rows().unwrap();
                takes += usize::from(!some.items().is_empty());
                read.extend(some.items().values().map(bare));
                if share == 1.0 {
                    break;
                }
                assert!(step(&mut r));
            }
            assert!(r.take_rows().is_none());
            let want: Vec<String> = every.iter().map(|i| bare(i)).collect();
            assert!(
                read == want,
                "{takes} takes: {} for {}",
                read.len(),
                want.len()
            );
        }
    }

    /// A kind that is counted with others may have none where the counts say many. A part of its list
    /// then reaches on: it comes with some of its rows, or having looked through all there is.
    #[test]
    fn a_part_with_few_rows_reaches_on_until_it_has_some() {
        let options = DecodeOptions {
            list_at_most: 160,
            ..DecodeOptions::default()
        };
        let (mut r, _) = swd_with(&options);
        while r.host.step().unwrap() | r.after_step() {}
        let (mut whole, _) = swd();
        let all = 0..r.recording.length();
        while whole.host.step().unwrap() | whole.after_step() {}
        whole.list_span(0, all.clone()).unwrap();
        while whole.host.step().unwrap() | whole.after_step() {}
        let every = whole.listed_store(0).unwrap().items();
        let (map, few) = (r.lanes[0].map, 5);
        let mut reached = 0;
        for k in 0..r.lanes[0].schema.kinds.len() {
            let rows = RowsOf {
                lane: 0,
                kinds: vec![KindId(k as u16)],
                marked: false,
            };
            let there = |at: &Range<i64>| {
                let has = |i: &&Item| {
                    i.id.kind == rows.kinds[0] && at.contains(&map.axis_saturating(i.start))
                };
                every.values().filter(has).count()
            };
            for sight in [0..3, 100..103, 1000..1003] {
                let asked = r.rows_around(&rows, &all, &sight, false);
                (r.list_rows((rows.clone(), Some(all.clone())), asked.clone())).unwrap();
                while r.host.step().unwrap() | r.after_step() {}
                assert_eq!(r.listed(), Some(Listing::Listed));
                assert_eq!(r.list_axis(), Some(&asked));
                let at = r.list_reaches().unwrap().clone();
                assert!(at.start <= asked.start && asked.end <= at.end);
                let some = there(&at);
                assert!(some >= few || at == all, "kind {k}: {some} rows in {at:?}");
                let kept = r.listed_store(0).unwrap().items().values();
                let has = |i: &&Item| at.contains(&map.axis_saturating(i.start));
                let of = |i: &&Item| i.id.kind == rows.kinds[0];
                assert_eq!(kept.filter(of).filter(has).count(), some, "kind {k}");
                reached += usize::from(at != asked && there(&asked) < some);
            }
        }
        assert!(reached > 0, "none had to");
    }

    /// Whether a part has enough rows is asked after each step, of a million of them too.
    #[test]
    fn a_part_with_many_rows_has_no_more_of_them_counted_than_do() {
        let (r, _) = swd();
        let rows = RowsOf::every(0, r.lanes[0].schema.kinds.len());
        let mut counted = 0;
        let found = (0..1_000_000).inspect(|_| counted += 1);
        let further = r.rows_further(&rows, (&(0..1), &(0..r.recording.length())), found);
        assert_eq!(further, None);
        assert!(counted < 10_000, "{counted} of them");
    }

    /// A long list has the rows around the sight first, and once they are there as many more as may be
    /// held. It goes on with those until the sight nears their end; where it leaves the rows there are
    /// before they come, those around it come first again.
    #[test]
    fn a_long_list_reaches_on_around_what_is_in_sight() {
        let most = 60;
        let (mut r, _) = swd_with(&DecodeOptions {
            list_at_most: most,
            ..DecodeOptions::default()
        });
        while r.host.step().unwrap() | r.after_step() {}
        let all = 0..r.recording.length();
        let of = |names: &[&str]| {
            let id = |name: &&str| r.lanes[0].schema.kind_id(name).unwrap();
            RowsOf {
                kinds: names.iter().map(id).collect(),
                ..RowsOf::every(0, 0)
            }
        };
        let next = |rows: &RowsOf, sight: &Range<u64>, had: Option<(&Range<i64>, bool, bool)>| {
            let had = had.map(|(at, ready, away)| Had { at, ready, away });
            r.rows_next(rows, &all, (sight, false), had)
        };
        let rows = of(&["transfer"]);
        let around = |sight: &Range<u64>| r.rows_around(&rows, &all, sight, false);
        let total = r.rows_held(&rows, &all);
        let sight = total / 2..total / 2 + 3;
        let near = next(&rows, &sight, None).unwrap();
        assert_eq!(near, around(&sight));
        assert_eq!(next(&rows, &sight, Some((&near, false, true))), None);
        assert_eq!(next(&rows, &sight, Some((&near, true, true))), None);
        let far = next(&rows, &sight, Some((&near, true, false))).unwrap();
        assert!(far.start < near.start && near.end < far.end);
        let held = r.rows_held(&rows, &far);
        assert!(held <= most && held > r.rows_held(&rows, &near), "{held}");
        assert_eq!(next(&rows, &sight, Some((&far, true, false))), None);
        // Of a list of less, rows of its own alone.
        let window = near.start..near.end + 1;
        let had = Had {
            at: &far,
            ready: true,
            away: false,
        };
        let first = r.rows_before(&rows, &window, r.row_place(&rows, &all, sight.start).start);
        let there = first..first + 3;
        let within = r.rows_next(&rows, &window, (&there, false), Some(had));
        assert_eq!(within, Some(r.rows_around(&rows, &window, &there, false)));
        let moved = sight.start + 4..sight.end + 4;
        assert_eq!(next(&rows, &moved, Some((&far, true, false))), None);
        let first = r.rows_before(&rows, &all, far.start);
        let nears = first + held - 8..first + held - 5;
        let on = next(&rows, &nears, Some((&far, true, false))).unwrap();
        assert!(
            on.start > far.start && on.end > far.end,
            "{on:?} of {far:?}"
        );
        let past = first + held + 20..first + held + 23;
        let there = next(&rows, &past, Some((&far, true, false)));
        assert_eq!(there, Some(around(&past)));

        let few = of(&["wait-run"]);
        // With more to hold, more of them, wherever the sight is among those.
        r.set_list_at_most(120);
        let had = Some(Had {
            at: &far,
            ready: true,
            away: false,
        });
        let more = r.rows_next(&rows, &all, (&sight, false), had).unwrap();
        assert!(r.rows_held(&rows, &more) > held && more.start < far.start);

        // Of a bus's rows with many items between one and the next, no more than are soon read.
        r.set_list_at_most(12);
        let sight = 8..9;
        let near = r.rows_around(&few, &all, &sight, false);
        assert!(r.rows_held(&few, &near) < r.rows_held(&few, &all) / 2);
        let had = Some(Had {
            at: &near,
            ready: true,
            away: false,
        });
        assert_eq!(r.rows_next(&few, &all, (&sight, false), had), None);
    }

    /// Rows that take their time to come are waited for only where the ones there are in sight.
    #[test]
    fn a_sight_that_leaves_a_long_list_before_more_comes_has_its_own_rows_first() {
        let (mut r, _) = swd_with(&DecodeOptions {
            list_at_most: 24,
            ..DecodeOptions::default()
        });
        while r.host.step().unwrap() | r.after_step() {}
        let all = 0..r.recording.length();
        let rows = RowsOf {
            kinds: vec![r.lanes[0].schema.kind_id("transfer").unwrap()],
            ..RowsOf::every(0, 0)
        };
        let far = r.rows_span(&rows, &all, 60..78);
        assert!(r.rows_held(&rows, &far) > 4 * 3);
        for (sight, away) in [(70..73, false), (62..65, true)] {
            let had = Had {
                at: &far,
                ready: false,
                away,
            };
            let near = away.then(|| r.rows_around(&rows, &all, &sight, false));
            assert_eq!(r.rows_next(&rows, &all, (&sight, false), Some(had)), near);
        }
    }

    /// What stays decoded of a list goes by what may be held: all of it, or a stretch around the window,
    /// the shorter the less that is.
    #[test]
    fn what_stays_decoded_of_a_list_goes_by_what_it_may_hold() {
        let (mut r, _) = swd();
        while r.host.step().unwrap() | r.after_step() {}
        let long = r.recording.length();
        // Among the transfers.
        let window = 384_000_000..384_500_000;
        let whole = r.list_keeps(0, &window, 50);
        assert_eq!((whole.at, whole.rows), (0..long, whole.all));
        assert_eq!(whole.columns.iter().sum::<u64>(), whole.all);
        let mut was = whole.all;
        for most in [100, 40] {
            r.set_list_at_most(most);
            let some = r.list_keeps(0, &window, 50);
            assert!(some.rows < was && some.rows <= most, "{some:?}");
            assert!(some.at.start <= window.start && window.start < some.at.end);
            was = some.rows;
        }
    }

    /// Fewer to hold lets a list go that may have too many, and more leaves it.
    #[test]
    fn a_list_keeps_to_what_it_may_hold_from_now_on() {
        let (mut r, _) = swd();
        while r.host.step().unwrap() | r.after_step() {}
        let all = 0..r.recording.length();
        r.list_span(0, all.clone()).unwrap();
        while r.host.step().unwrap() | r.after_step() {}
        r.set_list_at_most(2 * LIST_ITEMS_AT_MOST);
        assert_eq!(r.listed(), Some(Listing::Listed));
        assert_eq!(r.piece_at_most(), LIST_ITEMS_AT_MOST);
        r.set_list_at_most(80);
        assert_eq!((r.listed(), r.piece_at_most()), (None, 80));
        assert_eq!(r.list_span(0, all), Ok(Listing::TooMany(r.chain_items(0))));
    }

    /// By the counts alone, each row's number is how many start before it, and its place is where
    /// it lies; and a span of so many rows has those.
    #[test]
    fn the_counts_say_where_every_row_of_a_list_lies() {
        let (mut r, _) = swd();
        while r.host.step().unwrap() | r.after_step() {}
        let all = 0..r.recording.length();
        r.list_span(0, all.clone()).unwrap();
        while r.host.step().unwrap() | r.after_step() {}
        let schema = r.lanes[0].schema.clone();
        let of = |rows: &[usize]| -> RowsOf {
            let every = (0..schema.kinds.len()).map(|n| KindId(n as u16));
            RowsOf {
                lane: 0,
                kinds: every
                    .filter(|id| rows.contains(&schema.kind(*id).unwrap().row))
                    .collect(),
                marked: false,
            }
        };
        let every: Vec<usize> = (0..schema.rows.len()).collect();
        for rows in [of(&[schema.lead]), of(&every)] {
            let items = r.listed_store(0).unwrap().items().values();
            let mut starts: Vec<i64> = items
                .filter(|i| rows.kinds.contains(&i.id.kind))
                .map(|i| r.lanes[0].map.axis_saturating(i.start))
                .collect();
            starts.sort_unstable();
            assert!(r.rows_exact(&rows));
            assert_eq!(r.rows_held(&rows, &all), starts.len() as u64);
            for (n, &at) in starts.iter().enumerate() {
                let bucket = r.bucket(0, at);
                let before = starts.partition_point(|&t| t < bucket.start);
                assert_eq!(r.rows_before(&rows, &all, at), before as u64);
                assert_eq!(r.row_place(&rows, &all, n as u64), bucket, "{n}");
            }
            for part in [0..20, 30..60, starts.len() - 5..starts.len()] {
                let span = r.rows_span(&rows, &all, part.start as u64..part.end as u64);
                assert!(part.clone().all(|n| span.contains(&starts[n])), "{part:?}");
                let has = starts.iter().filter(|t| span.contains(t)).count();
                assert_eq!(has as u64, r.rows_held(&rows, &span));
                assert!(has < 150, "{part:?}: {has}");
            }
        }
        // A kind that shares its row with others isn't counted apart.
        let shared = schema.kinds.iter().position(|kind| {
            schema
                .kinds
                .iter()
                .filter(|other| other.row == kind.row)
                .count()
                > 1
        });
        let alone = RowsOf {
            kinds: vec![KindId(shared.unwrap() as u16)],
            ..of(&[])
        };
        assert!(!r.rows_exact(&alone));
    }

    /// What a decoder is called by what is typed, as testdata/view/decoder-name.json gives it.
    #[test]
    fn a_decoder_is_named_as_the_shared_table_says() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/decoder-name.json"
        );
        let table: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let tests = table["tests"].as_array().unwrap();
        for row in tests.iter().flat_map(|t| t["rows"].as_array().unwrap()) {
            assert_eq!(row["fn"], "named");
            let args = ["typed", "own"].map(|a| row["args"][a].as_str().unwrap());
            assert_eq!(named(args[0], args[1]).as_deref(), row["expect"].as_str());
        }
    }

    /// Named anew, a decoder's lane is called that and its table says so, and its items stay as
    /// they were decoded. A name taken away leaves it its decoder's own. Another recipe that only
    /// names it otherwise is taken as that change.
    #[test]
    fn a_decoder_named_anew_decodes_nothing_again() {
        let (mut r, mut recipe) = swd();
        let registry = escapement_tickwave_decoders::recipe::registry();
        while r.host.step().unwrap() | r.after_step() {}
        let run = r.host.run_id(r.lanes[0].id);
        let (table, items) = (recipe.clone(), r.items(0));
        assert!(items > 0);
        let mut refused = Some("a change before".to_owned());
        let name = |s: &str| Change::Name(0, Some(s.into()));
        assert_eq!(
            r.apply(name("Port"), &mut recipe, &mut refused, &registry),
            None
        );
        assert_eq!((&refused, r.lanes[0].name.as_str()), (&None, "Port"));
        assert_eq!(recipe.analyses[0].label.as_deref(), Some("Port"));
        assert!(r.unchanged(&name("Port")) && !r.unchanged(&name("Bus")));
        let to = r.recipe_changes(&recipe, &table);
        assert_eq!(to, Ok(Taking::Changes(vec![Change::Name(0, None)])));
        assert_eq!(
            r.take_recipe(&mut recipe, &table, &mut refused, &registry),
            None
        );
        assert_eq!((&refused, r.lanes[0].name.as_str()), (&None, "SWD"));
        assert_eq!(recipe, table);
        assert_eq!((r.host.run_id(r.lanes[0].id), r.items(0)), (run, items));
    }

    /// A reader's notation is of the values the decoder leaves to the view, in every word shown of an
    /// item. What the decoder writes in a notation of its own stays, and so does what an error says,
    /// a field of another item that it names too.
    #[test]
    fn values_are_written_as_the_reader_has_them() {
        use escapement_tickwave_decode::{FieldDecl, FieldId, KindDecl, Label, LinkDecl, LinkId};
        use escapement_tickwave_decode::{LinkTo, Name};
        let word = |name: &'static str| FieldDecl::new(name, FieldType::Word { bits: 8 });
        let fields = || {
            vec![
                word("plain"),
                word("hex").in_notation(Notation::Hex),
                word("count").in_notation(Notation::Decimal),
                FieldDecl::new("bits", FieldType::Bits { max: 8 }),
            ]
        };
        let names = Label::default().linked(LinkId(0), FieldId(0));
        let own = |kind: &'static str| LinkTo::Own(Name::from(kind));
        let schema = Schema::new(vec![
            KindDecl::new("write").with_fields(fields()),
            KindDecl::new("named").with_fields(fields()),
            KindDecl::error("nack")
                .with_fields(fields())
                .with_links(vec![LinkDecl::new("of", vec![own("named")])])
                .with_labels(vec![names]),
        ]);
        let has = |how| {
            let schema = written(&schema, how);
            let of = |k: usize| -> Vec<_> {
                let fields = schema.kinds[k].fields.iter();
                fields.map(|f| f.notation).collect()
            };
            [of(0), of(1), of(2)]
        };
        let (hex, decimal) = (Some(Notation::Hex), Some(Notation::Decimal));
        let binary = Some(Notation::Binary);
        let declared = vec![None, hex, decimal, None];
        let still = || [declared.clone(), declared.clone()];
        let [write, rest @ ..] = has(Notation::Decimal);
        assert_eq!(write, [decimal, decimal, decimal, None]);
        assert_eq!(rest, still());
        let [write, rest @ ..] = has(Notation::Binary);
        assert_eq!(write, [binary, binary, decimal, binary]);
        assert_eq!(rest, still());
    }

    /// The words shown follow a change of the notation, there and back, in a decoder bound again
    /// too, and a find that went by the ones before is let go.
    #[test]
    fn a_change_of_notation_reaches_every_word_shown() {
        let (mut r, mut recipe) = swd();
        while r.host.step().unwrap() | r.after_step() {}
        r.list_span(0, 0..r.recording.length()).unwrap();
        while r.host.step().unwrap() | r.after_step() {}
        let first = |r: &Running| {
            let (lane, items) = (&r.lanes[0], r.listed_store(0).unwrap().items());
            let transfer = lane.schema.kind_id("transfer").unwrap();
            let item = items.values().find(|i| i.id.kind == transfer).unwrap();
            crate::heading(&lane.schema, &lane.labels, items, item)
        };
        let hex = first(&r);
        assert!(hex.contains("0x"), "{hex}");
        let all = 0..r.recording.length();
        r.find_matches(crate::find::Query::parse("0x").unwrap(), None, all, vec![]);
        r.write_values(Notation::Hex);
        assert!(r.search(SearchFor::Find).is_some(), "nothing changed");
        r.write_values(Notation::Decimal);
        assert!(r.search(SearchFor::Find).is_none());
        let decimal = first(&r);
        assert!(!decimal.contains("0x") && decimal != hex, "{decimal}");
        r.write_values(Notation::Binary);
        assert!(first(&r).contains("0b"), "{}", first(&r));
        let registry = escapement_tickwave_decoders::recipe::registry();
        let added = Recipe::parse(&WIRE.replace("\"wire\"", "\"other\"")).unwrap();
        let mut refused = None;
        r.apply(Change::Add(added), &mut recipe, &mut refused, &registry);
        assert_eq!((r.lanes.len(), refused), (2, None));
        let notations = |r: &Running, k: usize| -> Vec<_> {
            let kinds = r.lanes[k].schema.kinds.iter();
            kinds
                .flat_map(|k| k.fields.iter().map(|f| f.notation))
                .collect()
        };
        assert_eq!(notations(&r, 1), notations(&r, 0), "a decoder added since");
        r.write_values(Notation::Hex);
        assert_eq!(first(&r), hex);
    }

    /// A change of an analysis the decode doesn't hold is refused, whatever it changes, and
    /// changes nothing: the host's analyses and the recipe stay as they were.
    #[test]
    fn a_change_of_an_analysis_not_held_is_refused() {
        let (mut r, mut recipe) = swd();
        let registry = escapement_tickwave_decoders::recipe::registry();
        let turnaround = vec![("turnaround".to_owned(), Setting::Int(2))];
        let port = || vec![("SWCLK".to_owned(), Some("SWDIO".to_owned()))];
        for change in [
            Change::Settings(5, turnaround.clone()),
            Change::Edit(5, port(), vec![]),
            Change::Edit(5, vec![], vec![]),
            Change::Edit(5, port(), turnaround.clone()),
            Change::Input(5, "SWCLK".into(), None),
            Change::Remove(5),
            Change::Move(5, 0),
            Change::Name(5, Some("Port".into())),
        ] {
            let mut refused = None;
            let afresh = r.apply(change.clone(), &mut recipe, &mut refused, &registry);
            assert_eq!(afresh, None, "{change:?}");
            assert_eq!(refused.as_deref(), Some(NO_SUCH_ANALYSIS), "{change:?}");
            assert_eq!(r.lanes.len(), 1);
        }
        assert_eq!(r.rebind(5, &turnaround), Err(NO_SUCH_ANALYSIS.into()));
        assert!(recipe.analyses[0].settings.is_empty());
        r.rebind(0, &turnaround).unwrap();
    }

    /// Lines go from one count to another in one change. A change that leaves no count of theirs is
    /// refused, saying what it lacks, and changes nothing.
    #[test]
    fn a_run_of_lines_changes_its_count_in_one_change() {
        use escapement_tickwave_decode::{
            Cut, Edge, EdgeDecoder, Factory, KindDecl, LinesDecl, Out, Tick,
            recipe::{Entry, Registry},
        };
        struct Bus;
        impl EdgeDecoder for Bus {
            type State = ();
            fn definition() -> Definition {
                Definition::new("bus", 1, Schema::new(vec![KindDecl::new("k")]))
                    .with_lines(LinesDecl::numbered("D", [1, 2, 4]))
            }
            fn bind(
                _: &escapement_tickwave_decode::Bound,
            ) -> Result<Self, escapement_tickwave_decode::Refusal> {
                Ok(Self)
            }
            fn start(&self, _: Option<Tick>) {}
            fn edge(&self, (): &mut (), _: &Edge, _: &mut Out<'_>) {}
            fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) -> Option<Tick> {
                None
            }
            fn holds(&self, (): &()) -> Option<Tick> {
                None
            }
        }
        let registry = Registry {
            decoders: vec![Entry::new("Bus", Factory::edges::<Bus>())],
            presets: vec![],
        };
        let mut recipe = Recipe::parse(
            "[[decode]]\nid = \"bus\"\ndecoder = \"bus\"\nversion = 1\ninputs = { D0 = \"SWCLK\" }\n",
        )
        .unwrap();
        let options = DecodeOptions::default();
        let mut r = Running::bind(&swd_open, &registry, &recipe, &options).unwrap();
        let mut edit = |lines: &[&str]| {
            let on = |n: &&str| ((*n).to_owned(), Some("SWDIO".to_owned()));
            let change = Change::Edit(0, lines.iter().map(on).collect(), vec![]);
            let mut refused = None;
            let to = r.apply(change, &mut recipe, &mut refused, &registry);
            (to.map(|to| to.analyses[0].inputs.len()), refused)
        };
        assert_eq!(edit(&["D1"]), (Some(2), None));
        assert_eq!(edit(&["D1", "D2", "D3"]), (Some(4), None));
        let why = "D takes 1, 2 or 4 lines: for 4, D2 needs a channel";
        assert_eq!(edit(&["D1", "D3"]), (None, Some(why.to_owned())));
    }

    /// The settings as bound, as a host's form sends them saved with nothing changed, decode
    /// nothing again: the chain's run stays the one it was. Another value runs it afresh.
    #[test]
    fn a_settings_change_to_the_settings_as_bound_decodes_nothing_again() {
        let (mut r, mut recipe) = swd();
        let registry = escapement_tickwave_decoders::recipe::registry();
        let id = r.lanes[0].id;
        let run = r.host.run_id(id);
        let as_bound = held(r.host.definition(id), r.host.settings(id));
        assert!(
            as_bound.iter().any(|(n, _)| n == "turnaround"),
            "{as_bound:?}"
        );
        let mut refused = Some("an earlier refusal".to_owned());
        let change = Change::Settings(0, as_bound.clone());
        assert!(r.unchanged(&change));
        assert!(r.unchanged(&Change::Edit(0, vec![], as_bound)));
        assert_eq!(r.apply(change, &mut recipe, &mut refused, &registry), None);
        assert_eq!((r.host.run_id(id), &refused), (run, &None), "the same run");
        let turnaround = vec![("turnaround".to_owned(), Setting::Int(2))];
        assert!(!r.unchanged(&Change::Settings(0, turnaround.clone())));
        r.apply(
            Change::Settings(0, turnaround),
            &mut recipe,
            &mut refused,
            &registry,
        );
        assert_ne!(r.host.run_id(id), run, "decoded again");
    }

    /// A panel's choice moves the window only where it does not show the item whole: keeping its
    /// span with the item in the middle, or fitting a longer item with a quarter of it either side.
    #[test]
    fn an_item_out_of_view_is_brought_into_it() {
        let window = 1000..2000;
        assert_eq!(bring(&window, 1200..1300), None, "in view: nothing moves");
        assert_eq!(bring(&window, 1000..2000), None, "exactly in view");
        assert_eq!(
            bring(&window, 2500..2600),
            Some(2050..3050),
            "past it: centred"
        );
        assert_eq!(
            bring(&window, 100..200),
            Some(-350..650),
            "before it: centred"
        );
        assert_eq!(
            bring(&window, 1900..2100),
            Some(1500..2500),
            "half out: centred"
        );
        assert_eq!(
            bring(&window, 5000..5000),
            Some(4500..5500),
            "an open item, at its start"
        );
        assert_eq!(
            bring(&window, 3000..4000),
            Some(3000..4000),
            "as long as the window: centred, so it fills it"
        );
        assert_eq!(
            bring(&window, 3000..7000),
            Some(2000..8000),
            "longer than the window: a quarter either side"
        );
        assert_eq!(
            bring(&window, 500..2500),
            Some(0..3000),
            "longer, across it"
        );
    }

    /// An analysis says why it may decode nothing where its inputs and the channels' edges tell:
    /// two ports on one channel first, else each port on a channel without an edge. A channel
    /// whose edges aren't known, and an analysis's input, say nothing.
    #[test]
    fn why_an_analysis_may_decode_nothing() {
        let on = |pairs: &[(&str, &str)]| -> Vec<(String, recipe::Input)> {
            (pairs.iter())
                .map(|(p, c)| (p.to_string(), recipe::Input::Channel(c.to_string())))
                .collect()
        };
        let edges = |c: &str| match c {
            "D0" => Some(100),
            "D2" | "D3" => Some(0),
            _ => None,
        };
        let why = |pairs: &[(&str, &str)]| why_none(&on(pairs), edges);
        assert_eq!(why(&[("SWCLK", "D0"), ("SWDIO", "D1")]), None);
        assert_eq!(
            why(&[("SWCLK", "D0"), ("SWDIO", "D2")]).as_deref(),
            Some("SWDIO's channel, D2, has no edges.")
        );
        assert_eq!(
            why(&[("SWCLK", "D2"), ("SWDIO", "D2")]).as_deref(),
            Some("SWCLK and SWDIO are on the same channel, D2."),
            "the same channel, though it has no edges"
        );
        assert_eq!(
            why(&[("TCK", "D2"), ("TMS", "D0"), ("TDI", "D3")]).as_deref(),
            Some("TCK's channel, D2, has no edges. TDI's channel, D3, has no edges.")
        );
        let read = [(
            "transfers".to_owned(),
            recipe::Input::Analysis("D2".to_owned()),
        )];
        assert_eq!(why_none(&read, edges), None);
    }

    /// The words under the names a view shows are testdata/view/why-none.json's, which the web's
    /// decoder dialog is held to too.
    #[test]
    fn why_an_analysis_may_decode_nothing_by_its_shown_names_is_the_shared_table() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/view/why-none.json");
        let table: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let strings = |v: &serde_json::Value| -> Vec<String> {
            (v.as_array().unwrap().iter())
                .map(|s| s.as_str().unwrap().to_owned())
                .collect()
        };
        let mut checked = 0;
        for group in table["tests"].as_array().unwrap() {
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                assert_eq!(row["fn"], "why_none_shown", "[{i}]");
                let args = &row["args"];
                let inputs: Vec<(String, recipe::Input)> = (args["inputs"].as_array().unwrap())
                    .iter()
                    .map(|pair| {
                        let port = pair[0].as_str().unwrap().to_owned();
                        let input = match pair[1].as_str() {
                            Some(c) => recipe::Input::Channel(c.to_owned()),
                            None => recipe::Input::Analysis(
                                pair[1]["analysis"].as_str().unwrap().to_owned(),
                            ),
                        };
                        (port, input)
                    })
                    .collect();
                let channels = strings(&args["channels"]);
                let pairs = args["shown"].as_array().unwrap();
                fn shown<'a>(pairs: &'a [serde_json::Value], c: &'a str) -> &'a str {
                    let pair = pairs.iter().find(|p| p[0] == *c);
                    pair.map_or(c, |p| p[1].as_str().unwrap())
                }
                let edges = |c: &str| {
                    let k = channels.iter().position(|x| x == c)?;
                    args["edges"][k].as_u64()
                };
                let words = why_none_shown(&inputs, &channels, |c| shown(pairs, c), edges);
                assert_eq!(words.as_deref(), row["expect"].as_str(), "[{i}]");
                checked += 1;
            }
        }
        assert_eq!(checked, 10);
    }

    /// What a form's run of lines shows and lacks is testdata/view/lines.json's, which the web's
    /// decoder dialog is held to too.
    #[test]
    fn what_a_forms_lines_lack_is_the_shared_table() {
        use escapement_tickwave_decode::{LinesDecl, PortDecl};
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/view/lines.json");
        let table: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut checked = 0;
        for row in table["tests"][0]["rows"].as_array().unwrap() {
            let args = &row["args"];
            let name = |v: &serde_json::Value| v["name"].as_str().unwrap().to_owned();
            let counts = args["run"]["counts"].as_array().unwrap();
            let counts = counts.iter().map(|n| n.as_u64().unwrap() as u8);
            let ports: Vec<PortDecl> = (args["ports"].as_array().unwrap().iter())
                .map(|p| {
                    let port = PortDecl::new(name(p));
                    match p["optional"].as_bool().unwrap() {
                        true => port.optional(),
                        false => port,
                    }
                })
                .collect();
            let given = args["given"].as_array().unwrap();
            let has = |k: usize| given.iter().any(|g| ports[k].name == g.as_str().unwrap());
            let run = LinesDecl::new(name(&args["run"]), counts, ports.clone());
            let said: serde_json::Value = match row["fn"].as_str().unwrap() {
                "covering" => run.covering(has).into(),
                _ => {
                    let count = args["count"].as_u64().unwrap() as u8;
                    let lacks = run.check(count, has).err();
                    lacks.map(|wrong| wrong.to_string()).into()
                }
            };
            assert_eq!(said, row["expect"], "{}", row["note"]);
            checked += 1;
        }
        assert_eq!(checked, 16);
    }

    /// The busiest channel has twice the edges of any other at least: none where two are close, or
    /// none has an edge. A channel whose edges aren't known takes no part.
    #[test]
    fn the_busiest_channel_has_twice_the_edges_of_any_other() {
        let on = |names: &[&str]| -> Vec<String> { names.iter().map(|n| n.to_string()).collect() };
        let edges = |c: &str| match c {
            "a" => Some(15_286),
            "b" => Some(1_874),
            "c" => Some(0),
            "d" => Some(9_000),
            _ => None,
        };
        assert_eq!(busiest(&on(&["a", "b", "c"]), edges), Some("a"));
        assert_eq!(busiest(&on(&["c", "b", "a"]), edges), Some("a"));
        assert_eq!(busiest(&on(&["a", "d"]), edges), None, "under twice");
        assert_eq!(busiest(&on(&["d", "a"]), edges), None, "the most last");
        assert_eq!(busiest(&on(&["b", "x"]), edges), Some("b"));
        assert_eq!(busiest(&on(&["c", "x"]), edges), None, "no edges");
        assert_eq!(busiest(&on(&[]), edges), None);
    }

    /// A wire decoder's clock port is the one its name names a clock: SWCLK, TCK, TCKC or clock.
    /// A decoder that reads an analysis has none.
    #[test]
    fn a_clock_port_is_found_by_its_name() {
        use escapement_tickwave_decode::{InputDecl, Mode, PortDecl, UpstreamDecl};
        let wire = |ports: &[&str]| {
            Definition::new("d", 1, Schema::new(vec![]))
                .with_ports(ports.iter().map(|p| PortDecl::new(p.to_string())))
                .with_inputs([InputDecl::Wire])
        };
        for (ports, clock) in [
            (&["SWCLK", "SWDIO"][..], Some("SWCLK")),
            (&["TMS", "TCK", "TDI"][..], Some("TCK")),
            (&["TCKC", "TMSC"][..], Some("TCKC")),
            (&["SCL", "SDA"][..], Some("SCL")),
            (&["SCK", "CS", "MOSI"][..], Some("SCK")),
            (&["clock"][..], Some("clock")),
            (&["SWDIO"][..], None),
        ] {
            assert_eq!(clock_port(&wire(ports)), clock, "{ports:?}");
        }
        let upstream = UpstreamDecl::new("TCK", Mode::Whole);
        let reads = Definition::new("r", 1, Schema::new(vec![]))
            .with_ports([PortDecl::new("TCK")])
            .with_inputs([InputDecl::Upstream(upstream)]);
        assert_eq!(clock_port(&reads), None, "reads no wire");
    }

    /// A form starts a clock on the busiest channel, and then the one port of a table still open on
    /// the one channel no port is on, whichever table holds it. More of either are left to choose.
    #[test]
    fn a_ports_channel_is_guessed_where_only_one_is_left() {
        use escapement_tickwave_decoders::recipe::registry;
        let reg = registry();
        let preset = |name: &str| {
            let of = |p: &&recipe::Preset| p.name == name;
            reg.presets.iter().find(of).expect(name).recipe.clone()
        };
        let started = |recipe: &Recipe, channels: &[(&str, u64)]| -> Vec<String> {
            let names: Vec<String> = channels.iter().map(|c| c.0.to_owned()).collect();
            let edges = |c: &str| channels.iter().find(|x| x.0 == c).map(|x| x.1);
            let on = on_channels(recipe, &reg, &names, |c| c, edges);
            let input = |(p, i): &(String, recipe::Input)| match i {
                recipe::Input::Channel(c) => Some(format!("{p}={c}")),
                recipe::Input::Analysis(_) => None,
            };
            (on.analyses.iter())
                .flat_map(|a| a.inputs.iter().filter_map(input))
                .collect()
        };
        let swd = preset("SWD, ADIv5, MEM-AP");
        let on = |channels: &[(&str, u64)]| started(&swd, channels);
        assert_eq!(on(&[("D0", 9), ("D1", 90)]), ["SWCLK=D1", "SWDIO=D0"]);
        assert_eq!(
            on(&[("top.SWCLK", 9), ("x", 9)]),
            ["SWCLK=top.SWCLK", "SWDIO=x"]
        );
        assert_eq!(on(&[("D0", 9), ("D1", 90), ("D2", 9)]), ["SWCLK=D1"]);
        assert_eq!(on(&[("D0", 9), ("D1", 9)]), [""; 0], "two ports are open");
        let uart = preset("UART, both directions");
        let on = |channels: &[(&str, u64)]| started(&uart, channels);
        assert_eq!(on(&[("top.TX", 9), ("D1", 9)]), ["line=top.TX", "line=D1"]);
        assert_eq!(on(&[("D0", 9)]), ["line=D0"], "not both on one channel");
        // JTAG has a clock port of its own, which stays empty where it reads cJTAG.
        let cjtag = preset("cJTAG, JTAG, JTAG-DP, ADIv5, MEM-AP");
        let on = |channels: &[(&str, u64)]| started(&cjtag, channels);
        assert_eq!(on(&[("D0", 9), ("D1", 90)]), ["TCKC=D1", "TMSC=D0"]);
    }

    /// Two silent lines on a timeline of these ticks.
    struct Silent(TickLength);

    impl Source for Silent {
        fn window(
            &mut self,
            _: Tick,
            upto: Tick,
            _: usize,
            w: &mut Window,
        ) -> Result<(), SourceError> {
            w.begin(upto, []);
            Ok(())
        }
        fn binding(&self) -> Binding {
            Binding::new([])
        }
        fn ports(&self) -> Vec<bool> {
            vec![true; 2]
        }
        fn tick(&self) -> Option<TickLength> {
            Some(self.0)
        }
    }

    /// A form shows a time as bound, which is so many ticks, but one at its default by its default:
    /// at 96 MHz, I2C's 50 ns is 5 ticks, not 52.083 ns.
    #[test]
    fn a_time_bound_at_its_default_shows_as_the_default() {
        let shown = |mhz: u64, given: &[(&str, Setting)]| -> Vec<String> {
            let mut host = Host::default();
            let source = Silent(TickLength {
                num: 1,
                den: mhz * 1_000_000,
            });
            let input = InputSpec::Wire {
                source: Box::new(source),
                local: None,
            };
            let factory = escapement_tickwave_decoders::i2c::factory();
            let a = (host.add("i2c".into(), factory, input, given, vec![])).unwrap();
            let def = host.definition(a);
            (held(def, host.settings(a)).iter())
                .map(|(n, v)| {
                    let decl = def.settings.iter().find(|d| d.name == n.as_str()).unwrap();
                    settings::said(decl, v)
                })
                .collect()
        };
        for mhz in [24, 96, 150, 1_000] {
            assert_eq!(shown(mhz, &[]), ["50 ns", "50 us"], "{mhz} MHz");
        }
        let given = |t| [("pulse", Setting::Time(t))];
        assert_eq!(shown(100, &given(Time::ns(100))), ["100 ns", "50 us"]);
        // What it shows binds to as many ticks: 40 ns takes one at 24 MHz, and 41,667 ps two.
        for t in [Time::ns(40), Time::ps(41_666)] {
            assert_eq!(shown(24, &given(t)), ["41666 ps", "50 us"]);
        }
    }

    /// A recipe keeps the settings changed from their defaults: a time at its default in ticks is
    /// at it, though it was typed otherwise, and without a tick only the same time is.
    #[test]
    fn a_setting_at_its_default_is_left_out_of_the_recipe() {
        let def = Definition::new("d", 1, Schema::new(vec![])).with_settings(vec![
            SettingDecl::time("gap", Time::ps(1_000)),
            SettingDecl::int("n", 0..=9, 3),
        ]);
        let ns = Some(TickLength {
            num: 1,
            den: 1_000_000_000,
        });
        let set = |gap: u64, n: i64| {
            vec![
                ("gap".to_owned(), Setting::Time(Time::ps(gap))),
                ("n".to_owned(), Setting::Int(n)),
            ]
        };
        assert_eq!(
            not_default(&def, set(1_200, 3), ns),
            [],
            "1.2 ns is 1 ns in ticks"
        );
        let changed = not_default(&def, set(1_600, 4), ns);
        assert_eq!(changed, set(1_600, 4), "2 ticks, and another number");
        let gap = not_default(&def, set(1_200, 3), None);
        assert_eq!(gap, set(1_200, 3)[..1], "with no tick, 1.2 ns is not 1 ns");
    }
}
