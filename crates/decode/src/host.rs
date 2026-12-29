//! The host: analyses added in order, each with one current run; reads made for a wire decoder and
//! what it gives handed to those stacked on it; frontiers, lost input, replacement, checkpoints and
//! windows.

use crate::{
    contract,
    output::{FieldId, Id, SeqId, Span, Tick},
    schema::{
        CONTRACT, Decimal, Definition, InputId, LinesId, Name, PULSE_AT_LEAST, PortDecl, Resolved,
        SchemaError, Setting, SettingDecl, SettingId, SettingType, TickLength, Time, UpstreamDecl,
        WrongLines,
    },
    store::{Closed, Item, Seen, Store},
};
use contract::{Breach, LineSet, Refusal, run::Reads};
use std::sync::Arc;

mod carried;
#[cfg(feature = "record")]
mod data;
#[cfg(feature = "external")]
mod flat;
mod lines;
mod steady;
mod window;

use carried::Hand;
#[cfg(feature = "external")]
pub(crate) use carried::Made;
#[cfg(feature = "record")]
pub(crate) use data::item_data;

pub use carried::{Factory, LeftOpen, StopReason, StoppedAt, WireRead};
pub use window::Window;

/// An analysis of a host, as `Host::add` or `Host::index` gives it. A host's methods panic on one
/// another host gave that it does not hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AnalysisId(u16);

impl AnalysisId {
    fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// One execution of an analysis: its forward run, or its run in a window chain. Each run of a host
/// takes a generation no other run has had; nothing from a run replaced or retired is admitted
/// afterwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RunId {
    pub analysis: AnalysisId,
    pub generation: u64,
}

/// Where a wire analysis's input comes from.
pub trait Source: Send {
    /// Tells `w`, which the host lends it empty, what its ports do in `from..upto`, or up to where a
    /// live recording is settled: [`Window::begin`] first, then what comes after. That is over at
    /// most `most` ticks at which a port changes, is found or is lost. Past that, the window ends at
    /// the next such tick, and holds at least one.
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError>;

    /// What the source reads, its recording and channels, which checkpoints are keyed by: a
    /// checkpoint restores only onto a source whose binding is equal to its own.
    fn binding(&self) -> Binding;

    /// Which of the decoder's ports it has a channel for, one entry for each port the definition
    /// declares. The decoder sees nothing of what a window tells of any other.
    fn ports(&self) -> Vec<bool>;

    /// A second source over the same input, reading on its own, for a window re-derived beside
    /// the forward pass, which forks again as this one does. None where it cannot be had.
    fn fork(&self) -> Option<Box<dyn Source>> {
        None
    }

    /// How long one of its ticks is, where it knows: what converts a time-valued setting to
    /// ticks, for this analysis and every one stacked on it.
    fn tick(&self) -> Option<TickLength> {
        None
    }
}

/// Why a source could not read a window: the recording's error, kept whole, which `source()`
/// gives.
#[derive(Clone, Debug, thiserror::Error)]
#[error("a source could not read its window")]
pub struct SourceError(#[source] Arc<dyn std::error::Error + Send + Sync>);

impl SourceError {
    pub fn new(e: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self(Arc::new(e))
    }

    /// The error the source met.
    pub fn inner(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
        &*self.0
    }
}

/// What a source reads, as words, which a checkpoint's key holds and compares whole. Two sources
/// reading different input must give different words, so a part whose length varies needs its
/// length or a separator before what follows it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Binding(Arc<[u64]>);

impl Binding {
    pub fn new(words: impl IntoIterator<Item = u64>) -> Self {
        Self(words.into_iter().collect())
    }

    pub fn words(&self) -> &[u64] {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "external", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Mode {
    /// Each item a part at a time, as each frame upstream adds to it.
    Parts,
    /// Each item once it closes, without its elements.
    Whole,
}

/// An item's semantic id as text, as a citation names it: its analysis, its kind's name as
/// `schema` declares it and its anchor, and its discriminator after a dot where it has one.
pub fn citation(analysis: &str, schema: &crate::Schema, id: &Id) -> String {
    let kind = schema.kind(id.kind).map_or("?", |k| &k.name);
    match id.disc {
        0 => format!("{analysis}/{kind}/{}", id.anchor),
        d => format!("{analysis}/{kind}/{}.{d}", id.anchor),
    }
}

/// What an analysis was bound with: each setting's value, checked against its definition, and
/// which of its ports have a channel. Reading a setting by its index fails where it's of another type
/// than asked for, or isn't declared: a mistake of the decoder's, which `?` in its `bind` hands to
/// the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bound {
    settings: Vec<Held>,
    ports: Vec<bool>,
    /// Each run of lines the definition declares, as many as have a channel.
    lines: Vec<LineSet>,
    input: InputId,
    tick: Option<TickLength>,
    pulse_at_least: Tick,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Held {
    Flag(bool),
    Int(i64),
    Choice(usize),
    List(Vec<i64>),
    /// A time, in ticks.
    Ticks(i64),
    /// A decimal, in 10^-places units of its declaration.
    Decimal(i64),
}

impl Bound {
    /// Binds `given` to `def`'s settings by name, each one left out at its default; a time in
    /// ticks `tick` long.
    pub(crate) fn new(
        def: &Definition,
        given: &[(&str, Setting)],
        ports: Vec<bool>,
        input: InputId,
        tick: Option<TickLength>,
    ) -> Result<Self, BindError> {
        for (k, (n, _)) in given.iter().enumerate() {
            let Some(d) = def.settings.iter().find(|d| d.name == *n) else {
                return Err(BindError::UnknownSetting(Name::Owned((*n).to_owned())));
            };
            if !d.applies_to(input) {
                return Err(BindError::NotForInput(d.name.clone()));
            }
            if given[..k].iter().any(|(m, _)| m == n) {
                return Err(BindError::SettingTwice(Name::Owned((*n).to_owned())));
            }
        }
        let mut lines = Vec::with_capacity(def.lines.len());
        for l in &def.lines {
            // A stacked analysis has no ports, and so none of the lines.
            if ports.is_empty() {
                lines.push(LineSet::new(0, 0, 0));
                continue;
            }
            let ours = ports.get(l.places()).unwrap_or_default();
            let count = l.count(|k| ours.get(k).copied().unwrap_or(false));
            let count = count.map_err(BindError::Lines)?;
            let first = u8::try_from(l.places().start);
            let first = first.map_err(|_| BindError::TooManyLines(ports.len()))?;
            let given = ours.iter().take(contract::LINES_AT_MOST).rev();
            let given = given.fold(0, |g, &b| g << 1 | u64::from(b));
            lines.push(LineSet::new(first, count, given));
        }
        let mut settings = Vec::with_capacity(def.settings.len());
        for d in &def.settings {
            let value = given.iter().find(|(n, _)| d.name == *n).map(|(_, v)| v);
            let held = match (&d.ty, value) {
                (&SettingType::Flag { default }, None) => Some(Held::Flag(default)),
                (&SettingType::Int { default, .. }, None) => Some(Held::Int(default)),
                (&SettingType::Choice { default, .. }, None) => Some(Held::Choice(default)),
                (SettingType::List { default, .. }, None) => Some(Held::List(default.clone())),
                (&SettingType::Time { default }, None) => Some(ticks(d, default, tick)?),
                (SettingType::Flag { .. }, Some(&Setting::Flag(f))) => Some(Held::Flag(f)),
                (&SettingType::Int { min, max, .. }, Some(&Setting::Int(i))) => {
                    (min..=max).contains(&i).then_some(Held::Int(i))
                }
                (SettingType::Choice { names, .. }, Some(Setting::Name(n))) => {
                    names.iter().position(|c| c == n).map(Held::Choice)
                }
                (
                    &SettingType::List {
                        min, max, at_most, ..
                    },
                    Some(Setting::List(v)),
                ) => (v.len() <= at_most && v.iter().all(|x| (min..=max).contains(x)))
                    .then(|| Held::List(v.clone())),
                (SettingType::Time { .. }, Some(&Setting::Time(t))) => Some(ticks(d, t, tick)?),
                (SettingType::Time { .. }, Some(Setting::Name(n))) => match Time::parse(n) {
                    Some(t) => Some(ticks(d, t, tick)?),
                    None => None,
                },
                (&SettingType::Decimal { default, .. }, None) => Some(Held::Decimal(default)),
                (
                    &SettingType::Decimal {
                        places, min, max, ..
                    },
                    Some(v),
                ) => {
                    let decimal = match *v {
                        Setting::Int(i) => Decimal::new(i, 0),
                        Setting::Decimal(d) => Some(d),
                        _ => None,
                    };
                    let units = match decimal {
                        Some(x) if x.places() > places => {
                            return Err(BindError::SettingPlaces(d.name.clone(), places));
                        }
                        Some(x) => x.at(places),
                        None => None,
                    };
                    units.filter(|u| (min..=max).contains(u)).map(Held::Decimal)
                }
                _ => None,
            };
            settings.push(held.ok_or_else(|| BindError::SettingValue(d.name.clone()))?);
        }
        let of_pulses = (def.settings.iter()).position(|d| d.name == PULSE_AT_LEAST);
        let pulse_at_least = match of_pulses.map(|k| &settings[k]) {
            Some(&Held::Ticks(ticks)) => ticks,
            _ => 0,
        };
        Ok(Self {
            settings,
            ports,
            lines,
            input,
            tick,
            pulse_at_least,
        })
    }

    /// What setting `s` holds, as `of` reads it.
    fn held<'a, T>(
        &'a self,
        s: SettingId,
        of: impl FnOnce(&'a Held) -> Option<T>,
    ) -> Result<T, Refusal> {
        let held = self.settings.get(usize::from(s.0)).and_then(of);
        held.ok_or(Refusal(Breach::Misread(s)))
    }

    /// The input the binding picked.
    pub fn input(&self) -> InputId {
        self.input
    }

    pub fn flag(&self, s: SettingId) -> Result<bool, Refusal> {
        self.held(s, |held| match held {
            &Held::Flag(f) => Some(f),
            _ => None,
        })
    }

    pub fn int(&self, s: SettingId) -> Result<i64, Refusal> {
        self.held(s, |held| match held {
            &Held::Int(i) => Some(i),
            _ => None,
        })
    }

    /// The index of the name setting `s` holds, in its declaration's names.
    pub fn choice(&self, s: SettingId) -> Result<usize, Refusal> {
        self.held(s, |held| match held {
            &Held::Choice(c) => Some(c),
            _ => None,
        })
    }

    /// The whole numbers list setting `s` holds.
    pub fn list(&self, s: SettingId) -> Result<&[i64], Refusal> {
        self.held(s, |held| match held {
            Held::List(l) => Some(l.as_slice()),
            _ => None,
        })
    }

    /// The time setting `s` holds, in whole ticks of the timeline: the nearest number of them, or the
    /// fewest that last at least as long where it's declared so (`SettingDecl::at_least`).
    pub fn time(&self, s: SettingId) -> Result<i64, Refusal> {
        self.held(s, |held| match held {
            &Held::Ticks(t) => Some(t),
            _ => None,
        })
    }

    /// The decimal setting `s` holds, in 10^-places units of its declaration's places: 0.5 with 2
    /// places is 50.
    pub fn decimal(&self, s: SettingId) -> Result<i64, Refusal> {
        self.held(s, |held| match held {
            &Held::Decimal(d) => Some(d),
            _ => None,
        })
    }

    /// How long one tick of the analysis's timeline is, where its wire source says: a stacked
    /// analysis's is its chain's wire analysis's.
    pub fn tick(&self) -> Option<TickLength> {
        self.tick
    }

    /// The fewest ticks a pulse on one of its lines lasts, for the decoder to be given it.
    pub(crate) fn pulse_at_least(&self) -> Tick {
        self.pulse_at_least
    }

    /// Whether port `p` has a channel. A stacked analysis has none.
    pub fn port(&self, p: u8) -> bool {
        self.ports.get(usize::from(p)).copied().unwrap_or(false)
    }

    /// The lines of run `l`, as many as the binding gives: one of the counts it declares, and none on
    /// a stacked analysis. It fails for a run the definition doesn't declare, which stops the decoder,
    /// as reading a setting so does.
    pub fn lines(&self, l: LinesId) -> Result<LineSet, Refusal> {
        let lines = self.lines.get(usize::from(l.0)).copied();
        lines.ok_or(Refusal(Breach::UndeclaredLines(l)))
    }
}

/// A source's read failed. It's made again (`Host::step`). Whoever shows it knows the name its
/// reader has for the analysis.
#[derive(Clone, Debug, thiserror::Error)]
#[error("a decoder's input doesn't read: {}", .why.inner())]
pub struct ReadError {
    pub run: RunId,
    pub why: SourceError,
}

/// Why a checkpoint cannot be taken or restored.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CheckpointError {
    /// A checkpoint kept as data is of a chain that goes on, and one of its decoders was stopped.
    #[error("{0} was stopped")]
    Stopped(Name),
    /// A cut must start at an analysis that reads the wire, so that nothing outside it feeds it.
    #[error("{0} does not read the wire")]
    NotARoot(Name),
    /// The checkpoint was taken of other analyses than this host holds.
    #[error("the checkpoint names an analysis this host does not hold")]
    Foreign,
    /// The analyses it was taken of are not the ones this host now holds there: another decoder,
    /// version or stacking.
    #[error("the checkpoint was taken of other decoders than this host now holds")]
    Incompatible,
    /// A decoder's state wouldn't be read back: it says why, and which field that is.
    #[error("{analysis}: {why}")]
    State { analysis: Name, why: String },
    /// A window chain needs a second source over the wire analysis's input.
    #[error("{0}'s source cannot be forked for a window")]
    CannotFork(Name),
    /// A checkpoint kept as data breaks a rule the host holds it to, or a decoder refuses its
    /// state.
    #[error("the checkpoint doesn't restore: {0}")]
    Broken(String),
}

/// A window chain `derive` made: a run of its wire analysis and of each analysis stacked on it,
/// sharing one run generation. `Host::window_run` reads its runs until `Host::retire`, and none
/// after, so a handle kept past its chain reads nothing rather than another window's items.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId {
    root: AnalysisId,
    generation: u64,
}

impl WindowId {
    /// The wire analysis it was derived from.
    pub fn root(self) -> AnalysisId {
        self.root
    }
}

/// A window chain derived beside the forward pass, and the input consumed at the checkpoint it
/// was restored from, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Derived {
    pub window: WindowId,
    pub restored: Option<Tick>,
    /// Started locally at the window's start, ahead of the forward pass: its decoders begin
    /// without context, which their unknowns say. Derive it again once the pass is past it.
    pub provisional: bool,
}

/// One run's state in a checkpoint.
struct Snapshot {
    analysis: usize,
    taken: RunId,
    /// Its decoder's state as bytes. None of one that was stopped: it runs no more.
    state: Option<Vec<u8>>,
    store: Store,
    local: Option<Tick>,
    frontier: Tick,
    settled: Tick,
    consumed: Tick,
    edges: u64,
    finished: Option<Tick>,
    lost: Vec<Span>,
    lost_total: u64,
    seen: Seen,
    stopped: Option<StoppedAt>,
    left_open: Vec<LeftOpen>,
    left_open_total: u64,
}

/// A checkpoint of a wire analysis and every analysis stacked on it, taken between two steps, where
/// each stacked one has taken all that its upstream gave.
#[non_exhaustive]
pub struct Checkpoint {
    pub runs: Vec<RunId>,
    /// How far the wire analysis had taken its input, and how many edges that was.
    pub consumed: Tick,
    pub edges: u64,
    /// Each analysis in it, upstream first: its name, decoder, decoder version, what it reads and
    /// its decoder's settings. A restore requires the host to hold the same there.
    chain: Vec<Link>,
    snaps: Vec<Snapshot>,
}

impl Checkpoint {
    /// About how many bytes it holds: decoder states and stores. An estimate for a budget, not an
    /// exact figure.
    pub fn bytes(&self) -> usize {
        use std::mem::size_of;
        (self.snaps.iter())
            .map(|s| {
                size_of::<Snapshot>()
                    + s.state.as_ref().map_or(0, Vec::len)
                    + s.store.bytes()
                    + s.seen.len() * size_of::<(Tick, Id)>()
                    + s.lost.capacity() * size_of::<Span>()
            })
            .sum()
    }
}

/// One analysis of a checkpoint's chain, as its key holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Link {
    name: Name,
    decoder: Name,
    version: u32,
    binding: Binding,
    bound: Bound,
}

/// How a host keeps checkpoints of a wire analysis and everything stacked on it as its input
/// advances: one each time it has taken `every` more ticks, or sooner where `edges` is set, each
/// time it has taken that many more edges, at most `budget` bytes of them. Replay costs about the
/// same per edge, so spacing by edges makes every replay about the same work where the input's
/// density varies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Keeping {
    pub every: Tick,
    pub edges: Option<u64>,
    pub budget: usize,
}

impl Keeping {
    pub fn new(every: Tick, budget: usize) -> Self {
        Self {
            every,
            edges: None,
            budget,
        }
    }

    pub fn with_edges(mut self, edges: u64) -> Self {
        self.edges = Some(edges);
        self
    }
}

/// The checkpoints kept for one wire analysis, by input consumed.
struct Keeper {
    root: AnalysisId,
    keeping: Keeping,
    next: Tick,
    next_edges: u64,
    held: Vec<(Checkpoint, usize)>,
    bytes: usize,
}

impl Keeper {
    /// Drops checkpoints until the rest fit the budget. Each time the one dropped is the one
    /// whose loss leaves the shortest stretch between its neighbours to replay, in edges
    /// where `keeping` counts those and in ticks otherwise; the first and the latest stay while
    /// there are others.
    fn fit(&mut self) {
        let stretch = |a: &Checkpoint, b: &Checkpoint| match self.keeping.edges {
            Some(_) => b.edges.saturating_sub(a.edges),
            None => b.consumed.saturating_sub(a.consumed).unsigned_abs(),
        };
        while self.bytes > self.keeping.budget && !self.held.is_empty() {
            let n = self.held.len();
            let at = if n <= 2 {
                0
            } else {
                (1..n - 1)
                    .min_by_key(|&k| stretch(&self.held[k - 1].0, &self.held[k + 1].0))
                    .unwrap_or(0)
            };
            let (_, b) = self.held.remove(at);
            self.bytes -= b;
        }
    }
}

/// What a seek restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Seek {
    /// The checkpoint that had taken its input to here.
    Restored(Tick),
    /// No checkpoint at or before the tick: the chain starts again where its forward run did.
    FromStart,
}

/// The checkpoints a host keeps for one wire analysis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Kept {
    pub count: usize,
    pub bytes: usize,
    /// The input consumed at the first and the latest, and the longest stretch between two
    /// neighbours, in ticks and in edges.
    pub first: Option<Tick>,
    pub latest: Option<Tick>,
    pub widest: Tick,
    pub widest_edges: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BindError {
    #[error("decoder {decoder} is built for contract {built}, not {CONTRACT}")]
    Contract { decoder: Name, built: u32 },
    #[error("{0}")]
    Schema(SchemaError),
    #[error("an analysis named {0} is already added")]
    DuplicateAnalysis(Name),
    #[error("more analyses than a run id numbers")]
    TooManyAnalyses,
    /// More wire ports than a decoder reads ([`LINES_AT_MOST`](crate::LINES_AT_MOST)).
    #[error("{0} wire ports, more than a decoder reads")]
    TooManyLines(usize),
    /// A decoder of the wire was given another analysis to read, or a stacked one the wire.
    #[error("the decoder doesn't read what its definition says it does")]
    WrongInput,
    #[error("no analysis {0:?} to stack on")]
    NoAnalysis(AnalysisId),
    #[error("it takes no wire input")]
    NoWireInput,
    #[error("no input takes {upstream}, an analysis of {definition}")]
    NotAnInput { upstream: Name, definition: Name },
    #[error("{upstream} has no kind {kind}")]
    UnknownKind { upstream: Name, kind: Name },
    #[error("no subscribed kind has a sequence {0}")]
    UnknownSequence(Name),
    #[error("{upstream}'s kind {kind} has no field {field}")]
    UnknownField {
        upstream: Name,
        kind: Name,
        field: Name,
    },
    #[error("the decoder declares no setting {0}")]
    UnknownSetting(Name),
    #[error("setting {0} does not apply to the input bound")]
    NotForInput(Name),
    #[error("setting {0} is given twice")]
    SettingTwice(Name),
    #[error("setting {0} does not take that value")]
    SettingValue(Name),
    #[error("setting {0} takes a number with at most {1} decimal places")]
    SettingPlaces(Name, u8),
    #[error("the source has {given} ports; the decoder declares {declared}")]
    Ports { declared: usize, given: usize },
    #[error("port {0} needs a channel")]
    Unbound(Name),
    #[error("{0}")]
    Lines(WrongLines),
    /// An optional port a kind measures, left out.
    #[error("kind {kind} measures port {port}, which the binding gives no channel")]
    Unmeasured { kind: Name, port: Name },
    /// A time setting other than zero, where the source does not say how long a tick is.
    #[error("setting {0} is a time, and the source does not say how long its ticks are")]
    NoTick(Name),
}

/// Time `t` as setting `decl` holds it, in ticks `tick` long: zero needs no tick length.
fn ticks(decl: &SettingDecl, t: Time, tick: Option<TickLength>) -> Result<Held, BindError> {
    if t == Time::ZERO {
        return Ok(Held::Ticks(0));
    }
    let tick = tick.ok_or_else(|| BindError::NoTick(decl.name.clone()))?;
    decl.ticks(t, tick)
        .map(Held::Ticks)
        .ok_or_else(|| BindError::SettingValue(decl.name.clone()))
}

#[non_exhaustive]
pub enum InputSpec {
    Wire {
        source: Box<dyn Source>,
        local: Option<Tick>,
    },
    /// Another analysis's output, read through the definition's input that takes it
    /// (`Definition::upstream_input`).
    Upstream(AnalysisId),
}

enum Input {
    Wire {
        /// The forward runs'. None while a read has it (`Host::next_read`).
        source: Option<Box<dyn Source>>,
        /// What window chains fork theirs from, wherever that is.
        spare: Option<Box<dyn Source>>,
    },
    /// The analysis it's stacked on, and what it reads of its items.
    Upstream { index: usize, reads: Arc<[Reads]> },
}

/// Holds the port that each kind of `def` measures to one of `ports`, `bound` to a channel.
fn measures(def: &Definition, ports: &[PortDecl], bound: &[bool]) -> Result<(), BindError> {
    let has = |port: &Name| (ports.iter().zip(bound)).any(|(p, &b)| b && p.name == *port);
    for k in &def.schema.kinds {
        if let Some(m) = k.measure.as_ref().filter(|m| !has(&m.port)) {
            return Err(BindError::Unmeasured {
                kind: k.name.clone(),
                port: m.port.clone(),
            });
        }
    }
    Ok(())
}

/// What `decl` reads of the items of `up`, each kind, field and sequence found by its name: a field
/// and a sequence keep their places in `decl`.
fn reads_of(decl: &UpstreamDecl, up: &Slot) -> Result<Arc<[Reads]>, BindError> {
    let schema = &up.def.schema;
    let kind_of = |k: &Name| {
        let unknown = || BindError::UnknownKind {
            upstream: up.name.clone(),
            kind: k.clone(),
        };
        let id = schema.kind_id(k).ok_or_else(unknown)?;
        Ok((id, schema.kind(id).ok_or_else(unknown)?))
    };
    let mut reads = vec![];
    for k in &decl.kinds {
        let (id, kind) = kind_of(k)?;
        let seq = |n: &Name| {
            let k = kind.sequences.iter().position(|q| q.name == *n)?;
            Some(SeqId(k as u16))
        };
        let fields = match decl.fields.iter().find(|(named, _)| named == k) {
            Some((_, names)) => (names.iter())
                .map(|n| {
                    let place = kind.fields.iter().position(|f| f.name == *n);
                    place.ok_or_else(|| BindError::UnknownField {
                        upstream: up.name.clone(),
                        kind: k.clone(),
                        field: n.clone(),
                    })
                })
                .collect::<Result<_, _>>()?,
            None => Vec::from_iter(0..kind.fields.len()),
        };
        reads.push(Reads {
            kind: id,
            fields: fields.iter().map(|&f| FieldId(f as u16)).collect(),
            seqs: decl.sequences.iter().map(seq).collect(),
            follows: decl.mode == Mode::Parts,
        });
    }
    let none_has = |(k, _): &(usize, &Name)| reads.iter().all(|r: &Reads| r.seqs[*k].is_none());
    match decl.sequences.iter().enumerate().find(none_has) {
        Some((_, s)) => Err(BindError::UnknownSequence(s.clone())),
        None => Ok(reads.into()),
    }
}

/// What a stacked analysis reads, `reads` of analysis `up`, as a checkpoint's key holds it. No
/// kind's, field's or sequence's index reaches the words that end a list.
fn reads_binding(up: usize, reads: &[Reads]) -> Binding {
    const NONE: u64 = u64::MAX - 1;
    let of = |r: &Reads| {
        let fields = r.fields.iter().map(|f| u64::from(f.0));
        let seqs = (r.seqs.iter()).map(|s| s.map_or(NONE, |s| u64::from(s.0)));
        let head = [u64::from(r.kind.0), u64::from(r.follows)];
        let words = head.into_iter().chain(fields).chain([u64::MAX]).chain(seqs);
        words.chain([u64::MAX]).collect::<Vec<_>>()
    };
    Binding::new([up as u64].into_iter().chain(reads.iter().flat_map(of)))
}

/// What a host allows and keeps. Each bound refuses rather than grows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct HostOptions {
    /// The most ids a run holds to refuse one given twice, and the most losses it holds unsettled.
    /// Past either, it's stopped.
    pub recent_at_most: usize,
    /// The largest open-item bound a schema may declare.
    pub open_at_most: usize,
    /// The steps window chains take in a row, while the forward chain also has work, before the
    /// forward chain takes one: windows come first, and the forward pass still moves.
    pub window_steps: usize,
}

impl Default for HostOptions {
    fn default() -> Self {
        Self {
            recent_at_most: 1 << 16,
            open_at_most: 1 << 16,
            window_steps: 4,
        }
    }
}

struct Run {
    id: RunId,
    local: Option<Tick>,
    /// Its decoder, but while the host calls it.
    decoder: Option<Hand>,
    store: Store,
    /// The run it's stacked on.
    bound: Option<RunId>,
    /// Whether the host has read anything for it.
    started: bool,
    finished: Option<Tick>,
    /// Where the host stopped it.
    stopped: Option<StoppedAt>,
    /// What its decoder left open where its input ended: the first of them, and how many.
    left_open: Vec<LeftOpen>,
    left_open_total: u64,
    /// Held where it stands (`Host::hold`).
    held: bool,
    consumed: Tick,
    /// How many edges its decoder has taken from the wire.
    edges: u64,
    /// Its start frontier, and the settlement frontier derived from it.
    frontier: Tick,
    settled: Tick,
    /// The ids it gave whose anchors are not yet behind its start frontier. One given twice is
    /// refused here, and every older one would start too late.
    seen: Seen,
    /// The input lost, adjacent stretches joined: those not yet settled or meeting a kept span.
    /// `lost_total` counts every one.
    lost: Vec<Span>,
    lost_total: u64,
}

struct Slot {
    name: Name,
    def: Arc<Definition>,
    resolved: Resolved,
    input: Input,
    factory: Factory,
    downstream: Vec<usize>,
    /// What it reads, and what it was bound with, as checkpoints are keyed by them.
    binding: Binding,
    bound: Bound,
    /// The forward run, and its runs in live window chains.
    run: Run,
    windows: Vec<Run>,
}

/// A live window chain's fork of its wire analysis's source.
struct Chain {
    id: WindowId,
    /// None while a read has it.
    source: Option<Box<dyn Source>>,
    window: Span,
    /// The analyses it runs, by slot.
    slots: Vec<usize>,
}

/// One run of an analysis, as `Host::window_run` finds it.
pub struct RunView<'a> {
    run: &'a Run,
}

impl<'a> RunView<'a> {
    pub fn id(&self) -> RunId {
        self.run.id
    }

    pub fn store(&self) -> &'a Store {
        &self.run.store
    }

    /// How far its decoder has taken its wire input.
    pub fn consumed(&self) -> Tick {
        self.run.consumed
    }

    pub fn finished(&self) -> Option<Tick> {
        self.run.finished
    }

    /// No item it emits from now on starts before this.
    pub fn start_frontier(&self) -> Tick {
        self.run.frontier
    }

    /// Nothing it has emitted before this will change.
    pub fn settled(&self) -> Tick {
        self.run.settled
    }

    /// The stretches it has lost its input over that are not yet settled or meet a kept
    /// span, adjacent ones joined.
    pub fn lost(&self) -> &'a [Span] {
        &self.run.lost
    }

    /// Where the host stopped it, and why (`Host::stopped`).
    pub fn stopped(&self) -> Option<&'a StoppedAt> {
        self.run.stopped.as_ref()
    }

    /// Whether it gives nothing more (`Host::over`).
    pub fn over(&self) -> bool {
        self.run.over()
    }
}

/// Analyses, their runs and the schedule between them. Every method that takes an `AnalysisId`
/// panics where the id is not one of this host's.
pub struct Host {
    options: HostOptions,
    analyses: Vec<Slot>,
    keepers: Vec<Keeper>,
    chains: Vec<Chain>,
    /// Steps window chains took in a row while the forward chain waited.
    window_streak: usize,
    /// The last run generation taken. Every run takes the next, so no two runs share an id, a
    /// forward run and a window run of one analysis included.
    generation: u64,
    /// Batches between uses, for their room.
    batches: Vec<contract::Batch>,
    /// The runs whose reads failed, which `step` passes over, and how many reads it has made since
    /// the last of them did.
    failed: Vec<RunId>,
    read_since: usize,
}

/// How many reads other runs make before a step tries a run whose read failed again: often enough
/// for a window whose bytes read again not to wait for a pass, and seldom enough that a block that
/// never decodes costs the rest little.
const READS_BETWEEN: usize = 64;

impl Default for Host {
    fn default() -> Self {
        Self::new(HostOptions::default())
    }
}

impl Host {
    pub fn new(options: HostOptions) -> Self {
        Self {
            options,
            analyses: vec![],
            keepers: vec![],
            chains: vec![],
            window_streak: 0,
            generation: 0,
            batches: vec![],
            failed: vec![],
            read_since: 0,
        }
    }

    /// A run generation no run has had.
    fn fresh(&mut self) -> u64 {
        self.generation = self.generation.saturating_add(1);
        self.generation
    }

    /// Run `id`, while it is current: its analysis's forward run or one of its window runs.
    fn run_of(&self, id: RunId) -> Option<&Run> {
        let mut runs = self.analyses.get(id.analysis.index())?.runs();
        runs.find(|r| r.id == id)
    }

    fn run_of_mut(&mut self, id: RunId) -> Option<&mut Run> {
        self.analyses.get_mut(id.analysis.index())?.run_mut(id)
    }

    /// How far run `id`'s chain has taken its wire input: its wire analysis's run of the same
    /// chain, forward or window.
    fn chain_consumed(&self, id: RunId) -> Tick {
        let a = id.analysis.index();
        let root = &self.analyses[self.root_of(a)];
        let run = match self.analyses[a].run.id == id {
            true => Some(&root.run),
            false => root.window(id.generation),
        };
        run.map_or(Tick::MIN, |r| r.consumed)
    }

    /// The wire analysis under analysis `a`, by slot.
    fn root_of(&self, mut a: usize) -> usize {
        while let Some(up) = self.analyses[a].upstream() {
            a = up;
        }
        a
    }

    /// Adds analysis `name` after those it reads from, and creates its first run, which starts on
    /// the next step. `settings` gives its decoder's settings by name, each one left out at its
    /// default, and `keep` is where the run's store retains whole items. A decoder built for
    /// another contract than this host's is refused here, as is a setting it does not take or a
    /// required port with no channel. Stacked on a chain that has run, or has checkpoints or window
    /// chains, it decodes the chain again, as `rebind` does: what its upstream gave so far would
    /// not reach it.
    pub fn add(
        &mut self,
        name: Name,
        factory: Factory,
        input: InputSpec,
        settings: &[(&str, Setting)],
        keep: Vec<Span>,
    ) -> Result<AnalysisId, BindError> {
        let def = factory.definition().clone();
        if def.contract != CONTRACT {
            let (decoder, built) = (def.name.clone(), def.contract);
            return Err(BindError::Contract { decoder, built });
        }
        def.check().map_err(BindError::Schema)?;
        if self.analyses.iter().any(|a| a.name == name) {
            return Err(BindError::DuplicateAnalysis(name));
        }
        let index = self.analyses.len();
        let analysis = u16::try_from(index).map_err(|_| BindError::TooManyAnalyses)?;
        let (input, local, bound, resolved, binding, ports, picked, tick) = match input {
            InputSpec::Wire { source, local } => {
                let picked = def.wire_input().ok_or(BindError::NoWireInput)?;
                let r = def
                    .schema
                    .resolve(None, self.options.open_at_most)
                    .map_err(BindError::Schema)?;
                let ports = source.ports();
                if ports.len() != def.ports.len() {
                    return Err(BindError::Ports {
                        declared: def.ports.len(),
                        given: ports.len(),
                    });
                }
                let unbound = (def.ports.iter().zip(&ports)).find(|&(p, &b)| !b && !p.optional);
                if let Some((p, _)) = unbound {
                    return Err(BindError::Unbound(p.name.clone()));
                }
                measures(&def, &def.ports, &ports)?;
                let binding = source.binding();
                let tick = source.tick();
                let input = Input::Wire {
                    spare: source.fork(),
                    source: Some(source),
                };
                (input, local, None, r, binding, ports, picked, tick)
            }
            InputSpec::Upstream(upstream) => {
                let up = upstream.index();
                let ua = (self.analyses.get(up)).ok_or(BindError::NoAnalysis(upstream))?;
                let (picked, sub) =
                    def.upstream_input(&ua.def.name)
                        .ok_or_else(|| BindError::NotAnInput {
                            upstream: ua.name.clone(),
                            definition: ua.def.name.clone(),
                        })?;
                let us = &ua.def.schema;
                let r = def
                    .schema
                    .resolve(Some(us), self.options.open_at_most)
                    .map_err(BindError::Schema)?;
                let reads = reads_of(sub, ua)?;
                // A stacked kind measures a port of the wire analysis at its chain's root.
                let root = &self.analyses[self.root_of(up)];
                measures(&def, &root.def.ports, &root.bound.ports)?;
                let (local, bound) = (ua.run.local, Some(ua.run.id));
                let binding = reads_binding(up, &reads);
                let tick = ua.bound.tick();
                (
                    Input::Upstream { index: up, reads },
                    local,
                    bound,
                    r,
                    binding,
                    vec![],
                    picked,
                    tick,
                )
            }
        };
        let with = Bound::new(&def, settings, ports, picked, tick)?;
        let decoder = factory.run(&with, local);
        match (&decoder, &input) {
            (Hand::Wire(_), Input::Wire { .. }) if def.ports.len() > contract::LINES_AT_MOST => {
                return Err(BindError::TooManyLines(def.ports.len()));
            }
            (Hand::Wire(_), Input::Wire { .. }) | (Hand::Items(_), Input::Upstream { .. }) => {}
            _ => return Err(BindError::WrongInput),
        }
        // Only once nothing can refuse it, so that a refused binding leaves its upstream as it was.
        if let Input::Upstream { index: up, .. } = input {
            self.analyses[up].downstream.push(index);
        }
        let id = RunId {
            analysis: AnalysisId(analysis),
            generation: self.fresh(),
        };
        let run = Run::new(id, local, decoder, Store::with_keep(keep), bound);
        self.analyses.push(Slot {
            name,
            def,
            resolved,
            input,
            factory,
            downstream: vec![],
            binding,
            bound: with,
            run,
            windows: vec![],
        });
        // A run stacked on one under way would miss what it emitted already.
        let root = self.root_of(index);
        if root != index {
            let kept = (self.keepers.iter()).any(|k| k.root.index() == root && !k.held.is_empty());
            let windows = self.chains.iter().any(|c| c.id.root.index() == root);
            if self.analyses[root].run.started || kept || windows {
                self.restart(root);
            }
        }
        Ok(AnalysisId(analysis))
    }

    pub fn index(&self, name: &str) -> Option<AnalysisId> {
        let a = self.analyses.iter().position(|a| a.name == name)?;
        Some(AnalysisId(u16::try_from(a).ok()?))
    }

    fn slot(&self, a: AnalysisId) -> &Slot {
        &self.analyses[a.index()]
    }

    pub fn name(&self, a: AnalysisId) -> &str {
        &self.slot(a).name
    }

    pub fn definition(&self, a: AnalysisId) -> &Definition {
        &self.slot(a).def
    }

    /// Item `id` of analysis `a` as a citation names it (`citation`).
    pub fn id_text(&self, a: AnalysisId, id: &Id) -> String {
        let an = self.slot(a);
        citation(&an.name, &an.def.schema, id)
    }

    pub fn run_id(&self, a: AnalysisId) -> RunId {
        self.slot(a).run.id
    }

    pub fn bound(&self, a: AnalysisId) -> Option<RunId> {
        self.slot(a).run.bound
    }

    /// What analysis `a` is bound with: its settings' values, its ports and the input it took.
    pub fn settings(&self, a: AnalysisId) -> &Bound {
        &self.slot(a).bound
    }

    pub fn store(&self, a: AnalysisId) -> &Store {
        &self.slot(a).run.store
    }

    /// How many edges the run's decoder has taken from the wire.
    pub fn edges_taken(&self, a: AnalysisId) -> u64 {
        self.slot(a).run.edges
    }

    /// How far the run's decoder has taken its wire input.
    pub fn consumed(&self, a: AnalysisId) -> Tick {
        self.slot(a).run.consumed
    }

    pub fn finished(&self, a: AnalysisId) -> Option<Tick> {
        self.slot(a).run.finished
    }

    /// Whether analysis `a`'s run gives nothing more: it has finished, or the host stopped it.
    /// Whatever waits for a run to end asks this, as one stopped never finishes.
    pub fn over(&self, a: AnalysisId) -> bool {
        self.slot(a).run.over()
    }

    /// Analysis `a`'s run in window chain `w`: None once the chain is retired, or where `a` is not
    /// in it.
    pub fn window_run(&self, w: WindowId, a: AnalysisId) -> Option<RunView<'_>> {
        let run = self.analyses.get(a.index())?.window(w.generation)?;
        Some(RunView { run })
    }

    /// No item analysis `a`'s run emits from now on starts before this.
    pub fn start_frontier(&self, a: AnalysisId) -> Tick {
        self.slot(a).run.frontier
    }

    /// Nothing analysis `a`'s run has emitted before this will change: the view's decoded
    /// coverage.
    pub fn settled(&self, a: AnalysisId) -> Tick {
        self.slot(a).run.settled
    }

    /// The stretches analysis `a`'s run has lost its input over that are not yet settled
    /// or meet a kept span, adjacent ones joined.
    pub fn lost(&self, a: AnalysisId) -> &[Span] {
        &self.slot(a).run.lost
    }

    /// How many losses analysis `a`'s run has had.
    pub fn lost_total(&self, a: AnalysisId) -> u64 {
        self.slot(a).run.lost_total
    }

    /// One scheduling step: reads on for one wire analysis, and has its decoder and everything
    /// stacked on it take what that gives. Returns whether anything ran. A run whose read fails is
    /// passed over while another can run, and tried again now and then. The error comes back only
    /// where no run could read.
    pub fn step(&mut self) -> Result<bool, ReadError> {
        if !self.failed.is_empty() {
            return self.step_past(None);
        }
        self.read_on(|_| true).or_else(|why| {
            self.failed.push(why.run);
            self.read_since = 0;
            self.step_past(Some(why))
        })
    }

    /// Makes the next read of the runs that `may`, and has its run take it.
    fn read_on(&mut self, may: impl FnMut(RunId) -> bool) -> Result<bool, ReadError> {
        let Some(mut read) = self.next_read(may) else {
            return Ok(false);
        };
        read.read();
        self.take(read)
    }

    /// A step past the runs in `failed`; `why`, where this step has tried one.
    #[cold]
    fn step_past(&mut self, mut why: Option<ReadError>) -> Result<bool, ReadError> {
        let mut failed = std::mem::take(&mut self.failed);
        if self.read_since >= READS_BETWEEN {
            failed.clear();
        }
        let ran = loop {
            match self.read_on(|run| !failed.contains(&run)) {
                // None is left but those.
                Ok(false) if why.is_none() && !failed.is_empty() => failed.clear(),
                Ok(false) => break why.map_or(Ok(false), Err),
                Ok(true) => {
                    self.read_since += 1;
                    break Ok(true);
                }
                Err(e) => {
                    failed.push(e.run);
                    self.read_since = 0;
                    why.get_or_insert(e);
                }
            }
        };
        self.failed = failed;
        ran
    }

    /// The read a step makes next, of the runs that the caller `may` read for now, for a host that
    /// is shared to make while others use it: `take` takes it back. Until then its run takes no
    /// step, and everything else may change. `may` is asked of every run that has input to read
    /// and whose last read is back. None where it allows none.
    pub fn next_read(&mut self, mut may: impl FnMut(RunId) -> bool) -> Option<WireRead> {
        // The newest window chain's before older ones', and of the passes the one that has come
        // least far, so that what needs all of them, such as a search, sees them grow together.
        // A chain whose window has settled is done.
        let (mut window, mut forward) = (None::<RunId>, None::<(Tick, RunId)>);
        for a in &self.analyses {
            for r in a.windows.iter().filter(|r| a.reads_on(r)) {
                let here = self.chain_of(r.id).is_some_and(|c| c.source.is_some());
                let reads = here && !self.window_done(r.id) && may(r.id);
                if reads && window.is_none_or(|w| w.generation < r.id.generation) {
                    window = Some(r.id);
                }
            }
            if a.reads_on(&a.run) && a.has_source() && may(a.run.id) {
                let at = a.run.consumed;
                if forward.is_none_or(|(least, _)| at < least) {
                    forward = Some((at, a.run.id));
                }
            }
        }
        let next = match (window, forward.map(|(_, run)| run)) {
            (Some(w), Some(_)) if self.window_streak < self.options.window_steps => {
                self.window_streak += 1;
                Some(w)
            }
            (Some(w), None) => Some(w),
            (_, Some(f)) => {
                self.window_streak = 0;
                Some(f)
            }
            (None, None) => None,
        };
        self.lend(next?)
    }

    /// Steps until `stop` holds or nothing can run.
    pub fn run_until(&mut self, stop: impl Fn(&Host) -> bool) -> Result<(), ReadError> {
        while !stop(self) {
            if !self.step()? {
                break;
            }
        }
        Ok(())
    }

    /// Replaces wire analysis `a`'s run with a new generation starting at `local` (None: the
    /// beginning), and every run stacked on it with a new generation bound to its replaced
    /// upstream. Their output is dropped. Returns the retired runs. A stacked analysis is refused:
    /// a new run of it would take its upstream's output only from then on.
    pub fn replace(
        &mut self,
        a: AnalysisId,
        local: Option<Tick>,
    ) -> Result<Vec<RunId>, CheckpointError> {
        self.root(a)?;
        Ok(self.replace_chain(a.index(), local))
    }

    /// The wire analysis `a`, or why it is not one.
    fn root(&self, a: AnalysisId) -> Result<usize, CheckpointError> {
        let an = self.slot(a);
        match an.input {
            Input::Wire { .. } => Ok(a.index()),
            Input::Upstream { .. } => Err(CheckpointError::NotARoot(an.name.clone())),
        }
    }

    fn replace_chain(&mut self, a: usize, local: Option<Tick>) -> Vec<RunId> {
        (self.below(a).into_iter())
            .map(|x| {
                self.replace_run(x, |an, id, bound| {
                    let decoder = an.factory.run(&an.bound, local);
                    Run::new(id, local, decoder, Store::default(), bound)
                })
            })
            .collect()
    }

    /// Puts the run that `make` makes in place of analysis `x`'s forward run, whose id it gives:
    /// of the new run's id, and of the run it's stacked on.
    fn replace_run(
        &mut self,
        x: usize,
        make: impl FnOnce(&Slot, RunId, Option<RunId>) -> Run,
    ) -> RunId {
        let up = self.analyses[x].upstream();
        let bound = up.map(|up| self.analyses[up].run.id);
        let generation = self.fresh();
        let an = &mut self.analyses[x];
        let id = RunId {
            generation,
            ..an.run.id
        };
        let run = make(an, id, bound);
        let old = std::mem::replace(&mut an.run, run);
        an.run.store.take_over(old.store);
        old.id
    }

    /// Binds analysis `a` with `settings` in place of those it was bound with, each left out at
    /// its default and checked as `add` checks them, and decodes its chain again: the wire
    /// analysis under it and everything stacked there start new runs where their forward runs
    /// started, as `replace` starts them. A stacked run takes its input from its upstream's
    /// output as it comes, so the upstream starts again too. The chain's checkpoints, keyed on the
    /// old settings, are dropped, and its window chains retired. Refused, nothing changes.
    /// Returns the retired forward runs.
    pub fn rebind(
        &mut self,
        a: AnalysisId,
        settings: &[(&str, Setting)],
    ) -> Result<Vec<RunId>, BindError> {
        let an = self.slot(a);
        let (ports, input, tick) = (an.bound.ports.clone(), an.bound.input, an.bound.tick);
        let with = Bound::new(&an.def, settings, ports, input, tick)?;
        self.analyses[a.index()].bound = with;
        Ok(self.restart(self.root_of(a.index())))
    }

    /// Decodes wire analysis `root`'s chain again from where its forward run started, as a
    /// change to the chain needs: its checkpoints dropped, its window chains retired.
    fn restart(&mut self, root: usize) -> Vec<RunId> {
        for k in &mut self.keepers {
            if k.root.index() == root {
                (k.held, k.bytes) = (vec![], 0);
                (k.next, k.next_edges) = (Tick::MIN, 0);
            }
        }
        let windows: Vec<WindowId> = (self.chains.iter())
            .filter(|c| c.id.root.index() == root)
            .map(|c| c.id)
            .collect();
        for w in windows {
            self.retire(w);
        }
        let local = self.analyses[root].run.local;
        self.replace_chain(root, local)
    }

    /// Analysis `a` and every analysis stacked on it, upstream first.
    fn below(&self, a: usize) -> Vec<usize> {
        let mut order = vec![a];
        let mut k = 0;
        while k < order.len() {
            for &d in &self.analyses[order[k]].downstream {
                if !order.contains(&d) {
                    order.push(d);
                }
            }
            k += 1;
        }
        order
    }

    /// Checkpoints wire analysis `a` and everything stacked on it, between two steps: decoder
    /// states, stores with their open items and sequence counts, and frontiers.
    pub fn checkpoint(&self, a: AnalysisId) -> Result<Checkpoint, CheckpointError> {
        let root = self.root(a)?;
        let mut snaps = vec![];
        for x in self.below(root) {
            let an = &self.analyses[x];
            let r = &an.run;
            let mut store = r.store.clone();
            (store.tally, store.handed) = (None, None);
            snaps.push(Snapshot {
                analysis: x,
                taken: r.id,
                state: r.stopped.is_none().then(|| an.state()).transpose()?,
                store,
                local: r.local,
                frontier: r.frontier,
                settled: r.settled,
                consumed: r.consumed,
                edges: r.edges,
                finished: r.finished,
                lost: r.lost.clone(),
                lost_total: r.lost_total,
                seen: r.seen.clone(),
                stopped: r.stopped.clone(),
                left_open: r.left_open.clone(),
                left_open_total: r.left_open_total,
            });
        }
        let run = &self.analyses[root].run;
        Ok(Checkpoint {
            runs: snaps.iter().map(|s| s.taken).collect(),
            consumed: run.consumed,
            edges: run.edges,
            chain: self.chain(root),
            snaps,
        })
    }

    /// The decoders of checkpoint `cut`'s runs, in its order, each as its state says.
    fn restored(&self, cut: &Checkpoint) -> Result<Vec<Hand>, CheckpointError> {
        (cut.snaps.iter())
            .map(|snap| {
                let an = &self.analyses[snap.analysis];
                let Some(state) = &snap.state else {
                    return Ok(an.factory.run(&an.bound, snap.local));
                };
                let hand = an.factory.restore(&an.bound, state);
                hand.map_err(|why| CheckpointError::State {
                    analysis: an.name.clone(),
                    why,
                })
            })
            .collect()
    }

    /// Analysis `a` and every analysis stacked on it, upstream first, as a checkpoint's key
    /// holds them.
    fn chain(&self, a: usize) -> Vec<Link> {
        (self.below(a).into_iter())
            .map(|x| {
                let an = &self.analyses[x];
                Link {
                    name: an.name.clone(),
                    decoder: an.def.name.clone(),
                    version: an.def.version,
                    binding: an.binding.clone(),
                    bound: an.bound.clone(),
                }
            })
            .collect()
    }

    /// Keeps checkpoints of wire analysis `a` and everything stacked on it as its input
    /// advances, as `keeping` says, replacing any keeping set before. Each is taken between two
    /// steps, once the wire analysis has taken `every` ticks or `edges` edges past the last one
    /// taken, so a replay after a seek takes none.
    pub fn keep_checkpoints(
        &mut self,
        a: AnalysisId,
        keeping: Keeping,
    ) -> Result<(), CheckpointError> {
        self.root(a)?;
        self.keepers.retain(|k| k.root != a);
        self.keepers.push(Keeper {
            root: a,
            keeping,
            next: Tick::MIN,
            next_edges: 0,
            held: vec![],
            bytes: 0,
        });
        Ok(())
    }

    /// Holds wire analysis `a`'s forward run and every run stacked on it where they stand, or with
    /// `on` false lets them go on: held, they take nothing, so the forward pass doesn't run over
    /// the chain, as where a decode record gives a view what the pass would. Window chains run as
    /// they would. A run that replaces them, as `rebind`, `replace`, `restore` and `seek` start,
    /// isn't held.
    pub fn hold(&mut self, a: AnalysisId, on: bool) -> Result<(), CheckpointError> {
        let root = self.root(a)?;
        for x in self.below(root) {
            self.analyses[x].run.held = on;
        }
        Ok(())
    }

    /// Whether analysis `a`'s forward run is held (`hold`).
    pub fn held(&self, a: AnalysisId) -> bool {
        self.slot(a).run.held
    }

    /// Makes analysis `a`'s forward run record each item as it closes, kept or not, for `closed`
    /// to hand over: what a view counts of a pass that keeps no items. Every forward run that
    /// replaces it records too, from its own start, so a count kept of them starts again when
    /// `run_id(a)` changes. Window chains record nothing. What is recorded is held until `closed`
    /// takes it.
    pub fn tally(&mut self, a: AnalysisId) {
        let store = &mut self.analyses[a.index()].run.store;
        store.tally.get_or_insert_default();
    }

    /// The items analysis `a`'s forward run recorded as they closed since the last call, in the
    /// order they closed; none where it does not tally.
    pub fn closed(&mut self, a: AnalysisId) -> Vec<Closed> {
        let tally = &mut self.analyses[a.index()].run.store.tally;
        tally.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// Has analysis `a`'s forward runs hand each item over whole as it closes, for `handed` to
    /// take, whatever they keep: so a pass that keeps no items can still read each one. An item
    /// holds the elements that meet a kept span. A run that starts again, replaced or restored
    /// from a checkpoint, hands over again what it decodes again.
    pub fn hand_over(&mut self, a: AnalysisId) {
        let store = &mut self.analyses[a.index()].run.store;
        store.handed.get_or_insert_default();
    }

    /// Has analysis `a`'s forward runs hand over, as `hand_over` does, only the items of its
    /// schema's summary kinds: what a decode record keeps of a pass that keeps no items.
    pub fn hand_over_summaries(&mut self, a: AnalysisId) {
        self.hand_over(a);
        let an = &mut self.analyses[a.index()];
        let kinds = an.def.schema.kinds.iter().map(|k| k.summary).collect();
        an.run.store.handed_kinds = Some(kinds);
    }

    /// The items analysis `a`'s forward run handed over since the last call, in the order they
    /// closed; none where it does not hand them over.
    pub fn handed(&mut self, a: AnalysisId) -> Vec<Item> {
        let handed = &mut self.analyses[a.index()].run.store.handed;
        handed.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// Sets the spans analysis `a` keeps whole items in, for its run under way from its next
    /// batch, and for every run that replaces it, a restored one included.
    pub fn set_keep(&mut self, a: AnalysisId, keep: Vec<Span>) {
        self.analyses[a.index()].run.store.keep = keep;
    }

    /// The checkpoints kept for wire analysis `a`, if it has a keeping.
    pub fn kept(&self, a: AnalysisId) -> Option<Kept> {
        let k = self.keepers.iter().find(|k| k.root == a)?;
        let held = || k.held.iter().map(|(c, _)| c);
        let pairs = || held().zip(held().skip(1));
        Some(Kept {
            count: k.held.len(),
            bytes: k.bytes,
            first: k.held.first().map(|(c, _)| c.consumed),
            latest: k.held.last().map(|(c, _)| c.consumed),
            widest: (pairs().map(|(a, b)| b.consumed.saturating_sub(a.consumed)))
                .max()
                .unwrap_or(0),
            widest_edges: (pairs().map(|(a, b)| b.edges.saturating_sub(a.edges)))
                .max()
                .unwrap_or(0),
        })
    }

    fn take_due(&mut self) {
        for k in 0..self.keepers.len() {
            let keeper = &self.keepers[k];
            let r = &self.analyses[keeper.root.index()].run;
            let none_yet = r.consumed == r.local.unwrap_or(Tick::MIN);
            // `next` only moves on, so a replay after a seek takes none.
            let due = r.consumed >= keeper.next
                || (keeper.keeping.edges).is_some_and(|_| r.edges >= keeper.next_edges);
            // Once its input has ended, a store lets go of what ends past it. A span starting there
            // is replayed from the checkpoint before, which holds that.
            if none_yet || !due || r.finished.is_some() {
                continue;
            }
            let (consumed, edges) = (r.consumed, r.edges);
            let cut = self.checkpoint(keeper.root);
            let keeper = &mut self.keepers[k];
            keeper.next = consumed.saturating_add(keeper.keeping.every);
            keeper.next_edges = edges.saturating_add(keeper.keeping.edges.unwrap_or(0));
            // Where a state wouldn't be read back, the chain is replayed from the one before.
            if let Ok(mut cut) = cut {
                // Closed items are output, not state: a seek re-derives what it keeps, except
                // those ending past the input taken, which a span starting there meets.
                for s in &mut cut.snaps {
                    s.store.retain(|i| i.end.is_none_or(|e| e > consumed));
                }
                let b = cut.bytes();
                keeper.bytes += b;
                keeper.held.push((cut, b));
                keeper.fit();
            }
        }
    }

    /// Restores the latest checkpoint kept for wire analysis `a` that had taken its input no
    /// further than `t`, or replaces its chain from where its forward run started where there is
    /// none. Running the host then replays from there. A kept checkpoint holds the items still open
    /// at it and those closed that end past the input it had taken, so the stores afterwards hold
    /// those and what the replay keeps. `t` is the start of the span to re-derive: every item that meets it
    /// is open at the checkpoint, ends past its input, or is emitted by the replay, but a later
    /// checkpoint would leave out what closed between `t` and it. The runs replaced include a
    /// forward pass under way: to carry it on, seek again to the latest checkpoint.
    pub fn seek(&mut self, a: AnalysisId, t: Tick) -> Result<Seek, CheckpointError> {
        let root = self.root(a)?;
        let Some((k, at)) = self.kept_at(a, t) else {
            self.replace_chain(root, self.analyses[root].run.local);
            return Ok(Seek::FromStart);
        };
        let held = std::mem::take(&mut self.keepers[k].held);
        let restored = self.restore(&held[at].0);
        let consumed = held[at].0.consumed;
        self.keepers[k].held = held;
        restored.map(|_| Seek::Restored(consumed))
    }

    fn derive_cut(&self, a: AnalysisId, start: Tick) -> (bool, Option<(usize, usize)>) {
        let run = &self.slot(a).run;
        if !run.over() && start > run.consumed {
            return (true, None);
        }
        (false, self.kept_at(a, start))
    }

    /// The latest checkpoint kept of wire analysis `a` that had taken its input no further than
    /// `t`: its keeper, and its place among those that holds.
    fn kept_at(&self, a: AnalysisId, t: Tick) -> Option<(usize, usize)> {
        let k = self.keepers.iter().position(|k| k.root == a)?;
        let at = (self.keepers[k].held).partition_point(|(c, _)| c.consumed <= t);
        Some((k, at.checked_sub(1)?))
    }

    /// Where a wire analysis would start reading for `derive` with the current checkpoints.
    pub fn derive_start(&self, a: AnalysisId, start: Tick) -> Tick {
        match self.derive_cut(a, start) {
            (true, _) => start,
            (false, Some((k, i))) => self.keepers[k].held[i].0.consumed,
            (false, None) => self.slot(a).run.local.unwrap_or(Tick::MIN),
        }
    }

    /// Re-derives `window` of wire analysis `a` and everything stacked on it beside their forward
    /// runs, which carry on as they were: a window chain, a run of each analysis of its own,
    /// restored from the latest kept checkpoint at or before the window's start or from the
    /// beginning, reading a fork of the source and keeping the window. A window the forward pass
    /// has yet to reach starts locally at its start instead, provisional. It steps before the
    /// forward chain does, the newest chain first, until none of its runs will emit an item
    /// starting before the window's end, or each is over; an item still open across the end
    /// stays open in the chain. Their stores are read until `retire`.
    pub fn derive(&mut self, a: AnalysisId, window: Span) -> Result<Derived, CheckpointError> {
        self.root(a)?;
        let (provisional, cut) = self.derive_cut(a, window.start);
        let Some((k, i)) = cut else {
            return self.derive_with(a, window, None, provisional);
        };
        let held = std::mem::take(&mut self.keepers[k].held);
        let derived = self.derive_with(a, window, Some(&held[i].0), false);
        self.keepers[k].held = held;
        derived
    }

    /// Re-derives `window` of wire analysis `a` and everything stacked on it from checkpoint
    /// `cut`, as `derive` does from a kept one, wherever the forward pass stands: a checkpoint kept
    /// as data (`Host::checkpoint_from_data`) holds the context the pass would.
    pub fn derive_from(
        &mut self,
        a: AnalysisId,
        window: Span,
        cut: &Checkpoint,
    ) -> Result<Derived, CheckpointError> {
        self.derive_with(a, window, Some(cut), false)
    }

    fn derive_with(
        &mut self,
        a: AnalysisId,
        window: Span,
        kept: Option<&Checkpoint>,
        provisional: bool,
    ) -> Result<Derived, CheckpointError> {
        let root = a.index();
        let name = self.analyses[root].name.clone();
        let Input::Wire { spare, .. } = &self.analyses[root].input else {
            return Err(CheckpointError::NotARoot(name));
        };
        let source = spare.as_ref().and_then(|s| s.fork());
        let source = Some(source.ok_or(CheckpointError::CannotFork(name))?);
        let order = self.below(root);
        let local = provisional.then_some(window.start);
        if kept.is_some_and(|cut| cut.chain != self.chain(root)) {
            return Err(CheckpointError::Incompatible);
        }
        let generation = self.fresh();
        let decoders = match kept {
            Some(cut) => self.restored(cut)?,
            None => (order.iter())
                .map(|&x| {
                    let an = &self.analyses[x];
                    an.factory.run(&an.bound, local.or(an.run.local))
                })
                .collect(),
        };
        let restored = kept.map(|cut| cut.consumed);
        let id = |x: usize| RunId {
            analysis: AnalysisId(x as u16),
            generation,
        };
        for (k, (&x, decoder)) in order.iter().zip(decoders).enumerate() {
            let an = &mut self.analyses[x];
            let bound = an.upstream().map(id);
            let mut run = match kept {
                Some(cut) => Run::restored(&cut.snaps[k], id(x), decoder, bound),
                None => {
                    let local = local.or(an.run.local);
                    Run::new(id(x), local, decoder, Store::default(), bound)
                }
            };
            run.store.keep = vec![window];
            an.windows.push(run);
        }
        let id = WindowId {
            root: a,
            generation,
        };
        self.chains.push(Chain {
            id,
            source,
            window,
            slots: order,
        });
        Ok(Derived {
            window: id,
            restored,
            provisional,
        })
    }

    /// Whether `run` is in a window chain that reads no more: no run in it will emit an item
    /// starting before the window's end, or it is over. An item open across the end stays
    /// open in the chain, rather than the chain decoding on until it closes, which for a cJTAG scan
    /// stretch is seconds of input.
    fn window_done(&self, run: RunId) -> bool {
        let Some(c) = self.chain_of(run) else {
            return false;
        };
        let mut runs = (c.slots.iter()).filter_map(|&x| self.analyses[x].window(run.generation));
        runs.all(|r| r.over() || r.frontier >= c.window.end)
    }

    /// The window chain `run` is in; None for a forward run, and one of a chain retired.
    fn chain_of(&self, run: RunId) -> Option<&Chain> {
        (self.chains.iter()).find(|c| c.id.generation == run.generation)
    }

    /// Whether window chain `w` reads no more: none of its runs will emit an item starting
    /// before its window's end, or each is over. True of a chain retired.
    pub fn window_settled(&self, w: WindowId) -> bool {
        let id = RunId {
            analysis: w.root,
            generation: w.generation,
        };
        !self.chains.iter().any(|c| c.id == w) || self.window_done(id)
    }

    /// The stores of window chain `w`'s runs, each with its analysis, once the chain reads no more;
    /// None while it does, or once it is retired.
    #[cfg(feature = "record")]
    pub(crate) fn settled_window_stores(
        &mut self,
        w: WindowId,
    ) -> Option<Vec<(AnalysisId, &mut Store)>> {
        let live = self.chains.iter().any(|c| c.id == w);
        if !live || !self.window_settled(w) {
            return None;
        }
        let stores = (self.analyses.iter_mut().enumerate())
            .filter_map(|(x, an)| {
                let run = an
                    .windows
                    .iter_mut()
                    .find(|r| r.id.generation == w.generation)?;
                Some((AnalysisId(x as u16), &mut run.store))
            })
            .collect();
        Some(stores)
    }

    /// Puts each closed item `closed` gives for an item open in window chain `w`'s stores in its
    /// place, once the chain reads no more: a summary item a decode record holds, or the
    /// forward pass has handed over, which the chain holds open across its window's end. One open
    /// from past that end is no item of the window's, and goes. Returns how many it put: none while
    /// the chain runs, or once it is retired.
    #[cfg(feature = "record")]
    pub fn close_open(
        &mut self,
        w: WindowId,
        mut closed: impl FnMut(AnalysisId, Id) -> Option<Item>,
    ) -> usize {
        let end = (self.chains.iter().find(|c| c.id == w)).map_or(Tick::MAX, |c| c.window.end);
        let Some(stores) = self.settled_window_stores(w) else {
            return 0;
        };
        let mut put = 0;
        for (a, store) in stores {
            store.drop_open_from(end);
            for id in store.open_ids() {
                if let Some(item) = closed(a, id) {
                    put += usize::from(store.close_from(item));
                }
            }
        }
        put
    }

    /// Retires window chain `w`: its runs never run again, and their decoders, stores and forked
    /// source are dropped. `window_run` finds none of them afterwards. A chain retired already is
    /// left as it is.
    pub fn retire(&mut self, w: WindowId) {
        let Some(k) = self.chains.iter().position(|c| c.id == w) else {
            return;
        };
        self.chains.swap_remove(k);
        for x in self.below(w.root.index()) {
            (self.analyses[x].windows).retain(|r| r.id.generation != w.generation);
        }
    }

    /// Restores a checkpoint as new generations of its runs, each bound to its restored upstream.
    /// The runs it replaces are retired as by `replace`. A checkpoint can be restored more than
    /// once. Each restored store keeps items where its analysis keeps them now. Returns the retired
    /// runs; refused, nothing changes.
    pub fn restore(&mut self, cut: &Checkpoint) -> Result<Vec<RunId>, CheckpointError> {
        let root = cut.snaps.first().map_or(0, |s| s.analysis);
        if root >= self.analyses.len() {
            return Err(CheckpointError::Foreign);
        }
        if self.chain(root) != cut.chain {
            return Err(CheckpointError::Incompatible);
        }
        let decoders = self.restored(cut)?;
        let retired = (cut.snaps.iter().zip(decoders)).map(|(snap, decoder)| {
            self.replace_run(snap.analysis, |_, id, bound| {
                Run::restored(snap, id, decoder, bound)
            })
        });
        Ok(retired.collect())
    }
}

impl Slot {
    /// The analysis it's stacked on.
    fn upstream(&self) -> Option<usize> {
        match &self.input {
            Input::Upstream { index, .. } => Some(*index),
            Input::Wire { .. } => None,
        }
    }

    /// Its forward run, then those in window chains.
    fn runs(&self) -> impl Iterator<Item = &Run> {
        std::iter::once(&self.run).chain(&self.windows)
    }

    fn run_mut(&mut self, id: RunId) -> Option<&mut Run> {
        let mut runs = std::iter::once(&mut self.run).chain(&mut self.windows);
        runs.find(|r| r.id == id)
    }

    /// Its run in the window chain of `generation`.
    fn window(&self, generation: u64) -> Option<&Run> {
        (self.windows.iter()).find(|r| r.id.generation == generation)
    }

    /// Whether `run`, of this analysis, has input to read on for.
    fn reads_on(&self, run: &Run) -> bool {
        let wire = matches!(self.input, Input::Wire { .. });
        wire && !run.over() && !run.held
    }

    /// Whether its forward run's source is here, rather than out with a read.
    fn has_source(&self) -> bool {
        matches!(
            self.input,
            Input::Wire {
                source: Some(_),
                ..
            }
        )
    }

    /// Its forward run's decoder's state as bytes.
    fn state(&self) -> Result<Vec<u8>, CheckpointError> {
        let hand = self.run.decoder.as_ref();
        let state = hand.map_or(Ok(vec![]), Hand::state);
        state.map_err(|why| CheckpointError::State {
            analysis: self.name.clone(),
            why,
        })
    }
}

impl Run {
    fn over(&self) -> bool {
        self.finished.is_some() || self.stopped.is_some()
    }

    /// Snapshot `snap` as run `id`, bound to `bound`. What it keeps is the caller's to say.
    fn restored(snap: &Snapshot, id: RunId, decoder: Hand, bound: Option<RunId>) -> Self {
        Self {
            started: true,
            finished: snap.finished,
            stopped: snap.stopped.clone(),
            left_open: snap.left_open.clone(),
            left_open_total: snap.left_open_total,
            consumed: snap.consumed,
            edges: snap.edges,
            frontier: snap.frontier,
            settled: snap.settled,
            seen: snap.seen.clone(),
            lost: snap.lost.clone(),
            lost_total: snap.lost_total,
            ..Self::new(id, snap.local, decoder, snap.store.clone(), bound)
        }
    }

    fn new(
        id: RunId,
        local: Option<Tick>,
        decoder: Hand,
        mut store: Store,
        bound: Option<RunId>,
    ) -> Self {
        // Held for checkpoints from the start; each batch passes it as its chain's input moves on.
        store.pass(Tick::MIN);
        Self {
            id,
            local,
            decoder: Some(decoder),
            store,
            bound,
            started: false,
            finished: None,
            stopped: None,
            left_open: vec![],
            left_open_total: 0,
            held: false,
            consumed: local.unwrap_or(Tick::MIN),
            edges: 0,
            frontier: Tick::MIN,
            settled: Tick::MIN,
            seen: Seen::default(),
            lost: vec![],
            lost_total: 0,
        }
    }
}
