//! A recipe's decode record over a recording (FORMAT.md, "Decode record"): the forward pass that
//! writes one, and what a reader takes of one where it matches what the reader runs: each
//! analysis's summaries and density overview, and windows derived from a chain's checkpoints.

use crate::recipe::{self, Binding, Recipe, RecipeError, Registry};
use crate::{
    AnalysisId, Checkpoint, CheckpointError, Closed, Derived, Host, HostOptions, Item, Refusal,
    SettingId, SettingType, Span, Status, Store, Tick, WindowId,
};
use escapement_tickwave_view::Recording;
use escapement_tickwave_view::format::decode_record as rec;
use escapement_tickwave_view::format::mapping::Mapping;
use foldhash::HashMap;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The version of a checkpoint's host part and of where this writer takes checkpoints: the
/// window size, the spacing, the frames' size, and how it picks the density overview's finest
/// shifts.
pub const HOST_VERSION: u32 = 3;
/// The work, in units, between a chain's checkpoints: an observation its wire analysis took, or
/// an operation the host admitted from one of its analyses.
pub const SPACING: u64 = 1 << 18;
/// A density overview's finest level spans the axis in at most 2^24 buckets, and a row's counts
/// take at most 2^21 buckets that aren't 0; 1,024 buckets in a row at the chain's shift take no
/// more than `SPACING` units.
const BUCKETS_LOG: u32 = 24;
const NONZERO_AT_MOST: usize = 1 << 21;
const IN_A_ROW: usize = 1024;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WriteError {
    #[error("{0}")]
    Recipe(#[from] RecipeError),
    #[error("a decoder's turn was refused: {0}")]
    Refused(#[from] Refusal),
    /// A decoder on `contract` broke a rule, so a record would hold only what it gave before.
    #[error("analysis {analysis} stopped {stopped}")]
    Stopped {
        analysis: String,
        stopped: crate::StoppedAt,
    },
    #[error("{0}")]
    Record(#[from] rec::RecordError),
    #[error("{0}")]
    Checkpoint(#[from] CheckpointError),
    #[error("the recording is still being written")]
    Live,
}

/// What a pass that wrote a record did, for a report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PassStats {
    pub steps: u64,
    pub checkpoints: usize,
    /// Quiet points due a checkpoint where a decoder wrote no state.
    pub declined: u64,
    /// Checkpoints left out: past 4 MiB, or holding a tick outside the record's range.
    pub left_out: usize,
}

/// A record written: its bytes, framing included, and what they hold.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Written {
    pub record: Vec<u8>,
    pub head: rec::Head,
    pub density: Vec<rec::Density>,
    pub chains: Vec<rec::Chain>,
    pub stats: PassStats,
}

/// The `[[decode]]` table `table` of analysis `a`, as `host` bound it, for a record's head: its
/// inputs by name, an analysis among them by `index_of` its id, and its settings as bound. No
/// summaries.
fn entry(
    host: &Host,
    a: AnalysisId,
    table: &recipe::Analysis,
    index_of: impl Fn(&str) -> Option<u32>,
) -> Option<rec::Analysis> {
    let def = host.definition(a);
    let mut inputs: Vec<(String, rec::Input)> = vec![];
    for (name, i) in &table.inputs {
        let i = match i {
            recipe::Input::Channel(c) => rec::Input::Channel(c.clone()),
            recipe::Input::Analysis(up) => rec::Input::Analysis(index_of(up)?),
        };
        inputs.push((name.clone(), i));
    }
    inputs.sort_by(|x, y| x.0.as_bytes().cmp(y.0.as_bytes()));
    let b = host.settings(a);
    let mut settings = vec![];
    for (k, d) in def.settings.iter().enumerate() {
        let s = SettingId(k as u16);
        let v = match &d.ty {
            SettingType::Flag { .. } => rec::Setting::Flag(b.flag(s)?),
            SettingType::Int { .. } => rec::Setting::Int(b.int(s)?),
            SettingType::Choice { names, .. } => {
                rec::Setting::Choice(names.get(b.choice(s)?)?.to_string())
            }
            SettingType::List { .. } => rec::Setting::List(b.list(s)?.to_vec()),
            SettingType::Time { .. } => rec::Setting::Time(b.time(s)?),
            &SettingType::Decimal { places, .. } => rec::Setting::Decimal {
                places,
                value: b.decimal(s)?,
            },
        };
        settings.push((d.name.to_string(), v));
    }
    Some(rec::Analysis {
        id: table.id.clone(),
        decoder: def.name.to_string(),
        major: def.version,
        output: def.output,
        state: def.state,
        inputs,
        settings,
        summaries: vec![],
    })
}

/// The finest shift at which `length` axis ticks take at most 2^24 buckets.
fn base_shift(length: i64) -> u8 {
    let n = length.max(1) as u64;
    (0..=rec::MAX_SHIFT)
        .find(|&s| n.div_ceil(1u64 << s) <= 1 << BUCKETS_LOG)
        .unwrap_or(rec::MAX_SHIFT)
}

/// Buckets of a level of shift `s`, each its index and its sum, merged into those of shift `s + 1`.
fn coarser(buckets: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(buckets.len());
    for &(b, n) in buckets {
        match out.last_mut() {
            Some((c, m)) if *c == b >> 1 => *m = m.saturating_add(n),
            _ => out.push((b >> 1, n)),
        }
    }
    out
}

/// Row `r` a shift coarser: each count's buckets merged in twos, as a counter coarsens.
fn coarsen(r: &mut rec::RowDensity) {
    r.shift += 1;
    for c in &mut r.counts {
        c.buckets = coarser(&c.buckets);
    }
}

/// The most any `IN_A_ROW` buckets in a row hold, `buckets` in order of index.
fn most_in_a_row(buckets: &[(u64, u64)]) -> u64 {
    let (mut most, mut sum, mut from) = (0u64, 0u64, 0usize);
    for &(b, n) in buckets {
        sum += n;
        while buckets[from].0 + (IN_A_ROW as u64) <= b {
            sum -= buckets[from].1;
            from += 1;
        }
        most = most.max(sum);
    }
    most
}

/// A chain's shift: the coarsest from `base` at which no 1,024 buckets in a row take more than
/// `spacing` units of `work`, its units by bucket of shift `base`, in order; `base` where none.
fn work_shift(work: &[(u64, u64)], base: u8, spacing: u64) -> u8 {
    let mut level = work.to_vec();
    if most_in_a_row(&level) > spacing {
        return base;
    }
    let mut s = base;
    while s < rec::MAX_SHIFT {
        let next = coarser(&level);
        if most_in_a_row(&next) > spacing {
            break;
        }
        (level, s) = (next, s + 1);
    }
    s
}

/// A row's counts as its analysis's items close: at the finest shift at which they take at most
/// 2^21 buckets that aren't 0, so far.
#[cfg_attr(test, derive(Clone))]
struct RowCounter {
    row: u8,
    shift: u8,
    series: BTreeMap<rec::CountOf, HashMap<u64, u64>>,
    nonzero: usize,
}

impl RowCounter {
    fn coarsen(&mut self) {
        self.shift += 1;
        self.nonzero = 0;
        for s in self.series.values_mut() {
            let mut next: HashMap<u64, u64> = HashMap::default();
            for (&b, &n) in s.iter() {
                *next.entry(b >> 1).or_insert(0) += n;
            }
            self.nonzero += next.len();
            *s = next;
        }
    }
}

/// An analysis's counts as its items close, each row's apart, at a shift of its own.
#[cfg_attr(test, derive(Clone))]
struct Counter {
    summary: Vec<bool>,
    /// Each kind's row, by its place in `rows`.
    row_of: Vec<usize>,
    map: Mapping,
    /// The rows of the kinds that aren't summary kinds, in order of row.
    rows: Vec<RowCounter>,
    /// The most buckets that aren't 0 a row holds: `NONZERO_AT_MOST`.
    cap: usize,
}

impl Counter {
    /// The counter of an analysis of `schema`, from `shift`.
    fn new(schema: &crate::Schema, map: Mapping, shift: u8, cap: usize) -> Self {
        let summary: Vec<bool> = schema.kinds.iter().map(|k| k.summary).collect();
        let mut rows: Vec<u8> = (schema.kinds.iter())
            .filter(|k| !k.summary)
            .map(|k| k.row as u8)
            .collect();
        rows.sort_unstable();
        rows.dedup();
        let row_of = (schema.kinds.iter())
            .map(|k| {
                rows.iter()
                    .position(|&r| usize::from(r) == k.row)
                    .unwrap_or(0)
            })
            .collect();
        let rows = (rows.into_iter())
            .map(|row| RowCounter {
                row,
                shift,
                series: BTreeMap::new(),
                nonzero: 0,
            })
            .collect();
        Self {
            summary,
            row_of,
            map,
            rows,
            cap,
        }
    }

    fn count(&mut self, c: &Closed, length: i64) {
        let kind = usize::from(c.id.kind.0);
        if length <= 0 || self.summary.get(kind).copied().unwrap_or(true) {
            return;
        }
        let Some(r) = (self.row_of.get(kind)).and_then(|&r| self.rows.get_mut(r)) else {
            return;
        };
        let axis = self.map.axis_saturating(c.start).clamp(0, length - 1) as u64;
        let bucket = axis >> r.shift;
        let starts = match c.parent {
            None => rec::CountOf::Tops,
            Some(_) => rec::CountOf::Children,
        };
        let conditions = c.unknown || matches!(c.status, Status::Incomplete(_));
        for (of, counts) in [(starts, true), (rec::CountOf::Conditions, conditions)] {
            if !counts {
                continue;
            }
            let n = r.series.entry(of).or_default().entry(bucket).or_insert(0);
            if *n == 0 {
                r.nonzero += 1;
            }
            *n += 1;
        }
        while r.nonzero > self.cap && r.shift < rec::MAX_SHIFT {
            r.coarsen();
        }
    }

    /// Its counts at each row's shift, each series sorted by bucket, the counter given up for
    /// them, so that it and they are never held together. A row with none is left out.
    fn into_density(self) -> rec::Density {
        let rows = (self.rows.into_iter())
            .filter(|r| !r.series.is_empty())
            .map(|r| {
                let counts = (r.series.into_iter())
                    .map(|(of, s)| {
                        let mut buckets: Vec<(u64, u64)> = s.into_iter().collect();
                        buckets.sort_unstable();
                        rec::Count { of, buckets }
                    })
                    .collect();
                rec::RowDensity {
                    row: r.row,
                    shift: r.shift,
                    counts,
                }
            })
            .collect();
        rec::Density { rows }
    }

    #[cfg(test)]
    fn density(&self) -> rec::Density {
        self.clone().into_density()
    }
}

/// A chain as the pass follows it: its wire analysis, its analyses, its work by bucket and its
/// checkpoints.
struct Followed {
    root: AnalysisId,
    members: Vec<AnalysisId>,
    eligible: bool,
    units: u64,
    next: u64,
    /// Where the wire analysis had taken its input to at the last checkpoint. Before the first,
    /// `Tick::MIN`, which it has taken its input to until it takes some.
    last: Tick,
    work: Vec<(u64, u64)>,
    checkpoints: Vec<(i64, u64, Vec<u8>)>,
}

/// How a pass writes a record. The default is FORMAT.md's, which `HOST_VERSION` names; another
/// spacing still writes a record any reader restores, with its checkpoints elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    pub spacing: u64,
}

impl Default for Options {
    fn default() -> Self {
        Self { spacing: SPACING }
    }
}

/// Writes the decode record of `recipe` over `recording`, through `registry`'s decoders: one
/// forward pass from the start, keeping no items, with the host's default bounds and each wire
/// decoder that takes turns reading windows of about 100 µs (`recipe::window`), as FORMAT.md's
/// "Writing the record" says.
pub fn write(
    recording: &Arc<Recording>,
    recipe: &Recipe,
    registry: &Registry,
) -> Result<Written, WriteError> {
    write_with(recording, recipe, registry, Options::default())
}

/// `write`, as `options` say.
pub fn write_with(
    recording: &Arc<Recording>,
    recipe: &Recipe,
    registry: &Registry,
    options: Options,
) -> Result<Written, WriteError> {
    write_reporting(recording, recipe, registry, options, &mut |_| {})
}

/// Host steps between calls of a pass's `report`.
const STEPS_A_REPORT: u64 = 4096;

/// `write_with`, calling `report` now and then with the axis tick every wire analysis has taken
/// its input to, for a progress bar.
pub fn write_reporting(
    recording: &Arc<Recording>,
    recipe: &Recipe,
    registry: &Registry,
    options: Options,
    report: &mut dyn FnMut(Tick),
) -> Result<Written, WriteError> {
    let content_id = *recording.content_id().ok_or(WriteError::Live)?.as_bytes();
    let window = recipe::window(recording);
    let Binding {
        host: mut h,
        analyses: bound,
    } = recipe.bind(registry, recording, window, &[], HostOptions::default())?;
    let length = recording.length();
    let base = base_shift(length);
    // The record's order: the recipe's, each analysis after everything it reads, as `bind` adds
    // them.
    let ids: Vec<AnalysisId> = bound.iter().map(|b| b.id).collect();
    let recipe = &Recipe {
        analyses: (ids.iter())
            .filter_map(|&a| recipe.analyses.iter().find(|t| t.id == h.name(a)).cloned())
            .collect(),
    };
    let index_of = |id: &str| (recipe.analyses.iter()).position(|a| a.id == id);
    let root_of = |mut k: usize| {
        while let Some(up) = recipe.analyses[k].upstream().and_then(index_of) {
            k = up;
        }
        k
    };
    let mut counters: Vec<Counter> = vec![];
    let mut summaries: Vec<Vec<rec::Item>> = vec![];
    for (k, &a) in ids.iter().enumerate() {
        h.tally(a);
        let schema = &h.definition(a).schema;
        let counter = Counter::new(schema, bound[k].map, base, NONZERO_AT_MOST);
        if schema.kinds.iter().any(|k| k.summary) {
            h.hand_over_summaries(a);
        }
        counters.push(counter);
        summaries.push(vec![]);
    }
    let mut chains: Vec<Followed> = vec![];
    for k in 0..ids.len() {
        if root_of(k) != k {
            continue;
        }
        let members: Vec<usize> = (0..ids.len()).filter(|&m| root_of(m) == k).collect();
        let eligible = members.iter().all(|&m| {
            let a = &recipe.analyses[m];
            let entry = registry.find(&a.decoder, a.version);
            h.definition(ids[m]).state != 0 && entry.is_some_and(|e| e.restorer(1).is_some())
        }) && members
            .iter()
            .any(|&m| (h.definition(ids[m]).schema.kinds.iter()).any(|kind| !kind.summary));
        chains.push(Followed {
            root: ids[k],
            members: members.iter().map(|&m| ids[m]).collect(),
            eligible,
            units: 0,
            next: options.spacing,
            last: Tick::MIN,
            work: vec![],
            checkpoints: vec![],
        });
    }
    let mut stats = PassStats::default();
    let root_maps: Vec<Mapping> = (chains.iter())
        .map(|c| bound[ids.iter().position(|&a| a == c.root).expect("bound")].map)
        .collect();
    loop {
        let more = h.step()?;
        stats.steps += 1;
        if stats.steps.is_multiple_of(STEPS_A_REPORT) {
            let reached = (chains.iter().zip(&root_maps))
                .map(|(c, map)| map.axis_saturating(h.consumed(c.root)))
                .min();
            report(reached.unwrap_or(0));
        }
        for (k, &a) in ids.iter().enumerate() {
            for c in h.closed(a) {
                counters[k].count(&c, length);
            }
            let handed = h.handed(a);
            let schema = &h.definition(a).schema;
            for item in handed {
                let seqs = schema.kind(item.id.kind).map_or(0, |k| k.sequences.len());
                summaries[k].push(crate::host::item_data(&item, None, seqs)?);
            }
        }
        for (c, map) in chains.iter_mut().zip(&root_maps) {
            let ops: u64 = c.members.iter().map(|&m| h.store(m).counts.ops).sum();
            let units = h.observed(c.root) + ops;
            if units > c.units && length > 0 {
                let axis = map.axis_saturating(h.consumed(c.root)).clamp(0, length - 1);
                let b = (axis as u64) >> base;
                match c.work.last_mut() {
                    Some((at, n)) if *at == b => *n += units - c.units,
                    _ => c.work.push((b, units - c.units)),
                }
                c.units = units;
            }
            // A checkpoint's ticks are written against the input taken, so none comes before the
            // wire analysis has taken any, however many operations its chain admitted first.
            let consumed = h.consumed(c.root);
            let due = c.eligible
                && units >= c.next
                && h.finished(c.root).is_none()
                && consumed > c.last
                && h.quiet_below(c.root);
            if !due {
                continue;
            }
            match h.checkpoint_data(c.root) {
                Ok((consumed, observed, data)) => {
                    c.next = units.saturating_add(options.spacing);
                    // One the record can't hold is left out, the rest of the record kept.
                    match rec::encode_checkpoint(&data, consumed) {
                        Ok(bytes) if bytes.len() <= rec::MAX_CHECKPOINT => {
                            c.checkpoints.push((consumed, observed, bytes));
                            c.last = consumed;
                            stats.checkpoints += 1;
                        }
                        _ => stats.left_out += 1,
                    }
                }
                Err(CheckpointError::Unsupported(_) | CheckpointError::NotQuiet(_)) => {
                    stats.declined += 1;
                }
                Err(e) => return Err(e.into()),
            }
        }
        for &a in &ids {
            if let Some(stopped) = h.stopped(a) {
                return Err(WriteError::Stopped {
                    analysis: h.name(a).to_owned(),
                    stopped: stopped.clone(),
                });
            }
        }
        if !more {
            break;
        }
    }
    // Each row's finest shift: the coarser of its chain's and its counts' own.
    let shifts: Vec<u8> = (chains.iter())
        .map(|c| work_shift(&c.work, base, options.spacing))
        .collect();
    let mut density: Vec<rec::Density> = vec![];
    for (k, counter) in counters.into_iter().enumerate() {
        let chain = (chains.iter()).position(|c| c.members.contains(&ids[k]));
        let want = chain.map_or(base, |c| shifts[c]);
        let mut d = counter.into_density();
        for r in &mut d.rows {
            while r.shift < want {
                coarsen(r);
            }
        }
        density.push(d);
    }
    // Past its limit, the finest rows coarsen first, until the overview fits.
    while rec::encode_density(&density)?.len() > rec::MAX_DENSITY {
        let finest = (density.iter().enumerate())
            .flat_map(|(k, d)| (d.rows.iter().enumerate()).map(move |(r, row)| (row.shift, k, r)))
            .filter(|&(shift, ..)| shift < rec::MAX_SHIFT)
            .min();
        let Some((_, k, r)) = finest else {
            break;
        };
        coarsen(&mut density[k].rows[r]);
    }
    let mut analyses = vec![];
    for (k, &a) in ids.iter().enumerate() {
        let index = |id: &str| index_of(id).map(|i| i as u32);
        let mut e = entry(&h, a, &recipe.analyses[k], index).ok_or_else(|| {
            let why = format!(
                "analysis {}'s inputs aren't the record's",
                recipe.analyses[k].id
            );
            WriteError::Record(rec::RecordError(why))
        })?;
        let mut items = std::mem::take(&mut summaries[k]);
        items.sort_by_key(|i| i.id);
        e.summaries = items;
        analyses.push(e);
    }
    let head = rec::Head {
        content_id,
        host_version: HOST_VERSION,
        analyses,
        frames: vec![],
    };
    let wires: Vec<rec::Chain> = (chains.into_iter())
        .map(|c| rec::Chain {
            wire: ids.iter().position(|&a| a == c.root).expect("bound") as u32,
            checkpoints: c.checkpoints,
        })
        .collect();
    let (payload, head) = rec::payload(&head, &density, &wires)?;
    Ok(Written {
        record: rec::record(&payload),
        head,
        density,
        chains: wires,
        stats,
    })
}

/// Why a record is not current for a recipe: the analysis, why the reader doesn't take it, and
/// which of the two that is.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("analysis {analysis:?}: {why}")]
pub struct Stale {
    pub analysis: String,
    pub why: String,
    pub fault: Fault,
}

/// Whether a record not current is stale or broken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Its stamps differ from what the recipe binds: decoding again with these tables gives
    /// another record.
    Stale,
    /// Its stamps match, and a part of it doesn't read: only a fault in tickwave writes such a
    /// record.
    Broken,
}

/// A record's checkpoint a chain can restore: where it lies, and what the head says of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub frame: usize,
    pub index: usize,
    pub entry: rec::Entry,
}

/// What a reader takes of a decode record, by the rules of FORMAT.md's "Using a record": for
/// each analysis it runs, the record's summaries and density overview where the record holds the
/// analysis and each one it reads as the reader runs them; for each chain, the checkpoints where
/// the record holds every analysis of the chain so, with its decoders' state versions and the
/// host version. Each part it doesn't take says why.
#[derive(Debug)]
pub struct Reading {
    pub opened: rec::Opened,
    /// For each analysis of the recipe, in its order: the host's analysis, the record's one it
    /// matches, its summaries and its density overview.
    hosts: Vec<Option<AnalysisId>>,
    matched: Vec<Result<usize, String>>,
    summaries: Vec<Result<Vec<Item>, String>>,
    /// Where `opened` holds each one's density overview as its schema counts it, or why not.
    density: Vec<Result<usize, String>>,
    /// Each chain by its wire analysis, and that analysis's id.
    chains: Vec<(AnalysisId, String, Result<Taken, String>)>,
    /// The chains a checkpoint broke as it was restored, and why: from then on the reader takes
    /// none of their checkpoints.
    broken: std::sync::Mutex<Vec<(AnalysisId, String)>>,
}

/// A chain's checkpoints a reader takes, and the host's analysis of each of a checkpoint's
/// entries, in the record's order.
#[derive(Debug)]
struct Taken {
    at: Vec<At>,
    order: Vec<AnalysisId>,
}

impl Reading {
    /// The parts of `opened` that `host`, bound from `recipe`, takes.
    pub fn new(opened: rec::Opened, host: &Host, recipe: &Recipe) -> Self {
        let head = &opened.head;
        let n = recipe.analyses.len();
        let host_id = |id: &str| host.index(id);
        // Each host analysis's own entry, its inputs' analyses by the record's index for them.
        let record_index = |id: &str| {
            head.analyses
                .iter()
                .position(|a| a.id == id)
                .map(|i| i as u32)
        };
        let own: Vec<Option<rec::Analysis>> = (recipe.analyses.iter())
            .map(|t| entry(host, host_id(&t.id)?, t, record_index))
            .collect();
        let mut matched: Vec<Result<usize, String>> = vec![];
        for (k, t) in recipe.analyses.iter().enumerate() {
            let r = (|| {
                let mine = own[k].as_ref().ok_or("its inputs aren't the record's")?;
                let at = record_index(&t.id).ok_or("the record doesn't hold it")? as usize;
                let theirs = &head.analyses[at];
                let alike = theirs.id == mine.id
                    && theirs.decoder == mine.decoder
                    && theirs.major == mine.major
                    && theirs.inputs == mine.inputs
                    && theirs.settings == mine.settings;
                if !alike {
                    return Err("the record holds it with another decoder, inputs or settings");
                }
                if theirs.output != mine.output {
                    return Err("the record's output version isn't its decoder's");
                }
                Ok(at)
            })();
            matched.push(r.map_err(str::to_owned));
        }
        let restorable = restorable(head, host, recipe, &own, record_index);
        // An analysis is taken where each one it reads, near or far, is too.
        for k in 0..n {
            let mut up = recipe.analyses[k].upstream();
            while let Some(u) = up {
                let Some(j) = recipe.analyses.iter().position(|a| a.id == u) else {
                    break;
                };
                if matched[j].is_err() && matched[k].is_ok() {
                    matched[k] = Err(format!("the analysis it reads, {u}, isn't taken"));
                }
                up = recipe.analyses[j].upstream();
            }
        }
        let mut summaries = vec![];
        let mut density = vec![];
        for (k, t) in recipe.analyses.iter().enumerate() {
            let (s, d) = match (&matched[k], host_id(&t.id)) {
                (Ok(at), Some(a)) => {
                    let s = host
                        .summaries_from_data(a, &head.analyses[*at].summaries)
                        .map_err(|e| e.to_string());
                    let d = match opened.density(*at) {
                        None => Err("the record holds no density overview for it".into()),
                        Some(Err(e)) => Err(e.0.clone()),
                        Some(Ok(d)) => {
                            use rec::DensityWalk;
                            let schema = &host.definition(a).schema;
                            let counts = |row: u8| {
                                (schema.kinds.iter())
                                    .any(|k| !k.summary && k.row == usize::from(row))
                            };
                            if d.rows().iter().all(|r| counts(r.row)) {
                                Ok(*at)
                            } else {
                                Err("a density row its schema doesn't count".into())
                            }
                        }
                    };
                    (s, d)
                }
                (Err(why), _) => (Err(why.clone()), Err(why.clone())),
                (_, None) => (Err("not bound".into()), Err("not bound".into())),
            };
            summaries.push(s);
            density.push(d);
        }
        let mut chains = vec![];
        for (k, t) in recipe.analyses.iter().enumerate() {
            if t.upstream().is_some() {
                continue;
            }
            let Some(root) = host_id(&t.id) else {
                continue;
            };
            let mine: Vec<usize> = (0..n).filter(|&m| chain_root(recipe, m) == k).collect();
            let r = (|| {
                if head.host_version != HOST_VERSION {
                    return Err("the record's host version isn't this host's".to_owned());
                }
                let wire = restorable[k].clone()?;
                let theirs: Vec<usize> = (0..head.analyses.len())
                    .filter(|&m| record_root(&head.analyses, m) == wire)
                    .collect();
                // The same analyses, by id, whatever order the tables come in.
                let mut order: Vec<(usize, AnalysisId)> = vec![];
                for &m in &mine {
                    let (Ok(r), Some(a)) = (&restorable[m], host_id(&recipe.analyses[m].id)) else {
                        break;
                    };
                    if theirs.contains(r) && host.definition(a).state == head.analyses[*r].state {
                        order.push((*r, a));
                    }
                }
                if order.len() != mine.len() || theirs.len() != mine.len() {
                    return Err(
                        "the record holds the chain with other analyses or state versions".into(),
                    );
                }
                order.sort_unstable();
                let mut at = vec![];
                for (f, frame) in head.frames.iter().enumerate() {
                    if frame.wire as usize != wire {
                        continue;
                    }
                    for (index, &entry) in frame.checkpoints.iter().enumerate() {
                        at.push(At {
                            frame: f,
                            index,
                            entry,
                        });
                    }
                }
                let order = order.into_iter().map(|(_, a)| a).collect();
                Ok(Taken { at, order })
            })();
            chains.push((root, t.id.clone(), r));
        }
        let hosts = recipe.analyses.iter().map(|t| host_id(&t.id)).collect();
        Self {
            opened,
            hosts,
            matched,
            summaries,
            density,
            chains,
            broken: std::sync::Mutex::default(),
        }
    }

    /// The record's index of the analysis `host` holds at `a`, or why the reader doesn't take it.
    pub fn analysis(&self, a: AnalysisId) -> Result<usize, &str> {
        self.at(a, &self.matched).copied()
    }

    fn at<'s, T>(&'s self, a: AnalysisId, of: &'s [Result<T, String>]) -> Result<&'s T, &'s str> {
        let k = self.hosts.iter().position(|&h| h == Some(a));
        match k.and_then(|k| of.get(k)) {
            Some(Ok(v)) => Ok(v),
            Some(Err(why)) => Err(why),
            None => Err("not an analysis of the recipe"),
        }
    }

    /// Analysis `a`'s summaries, as items of its own.
    pub fn summaries(&self, a: AnalysisId) -> Result<&[Item], &str> {
        self.at(a, &self.summaries).map(|v| &v[..])
    }

    /// Analysis `a`'s density overview, read from the record's bytes as it is walked, until
    /// `forget_densities`.
    pub fn density(&self, a: AnalysisId) -> Result<rec::DensityRead<'_>, &str> {
        let at = *self.at(a, &self.density)?;
        match self.opened.density(at) {
            Some(d) => d.map_err(|e| e.0.as_str()),
            None => Err("the reading has let its density overviews go"),
        }
    }

    /// Whether analysis `a`'s density overview read and fits its schema, as `density` gave it
    /// and after `forget_densities` too.
    pub fn density_read(&self, a: AnalysisId) -> Result<(), &str> {
        self.at(a, &self.density).map(|_| ())
    }

    /// Lets go of the density overviews the record held, once a view has drawn its own from
    /// them: what they say of the record stays, in `density_read` and `stale`.
    pub fn forget_densities(&mut self) {
        self.opened.forget_densities();
    }

    /// Analysis `a`'s summaries in a store of their own, each closed: what a view reads of the
    /// analysis where it has derived no window.
    pub fn summary_store(&self, a: AnalysisId) -> Result<Store, &str> {
        let items = self.summaries(a)?;
        Ok(Store::restored(
            items.iter().map(|i| (i.clone(), None)).collect(),
            vec![],
        ))
    }

    /// Puts each summary item the reading takes in place of the same item open in window chain
    /// `w`'s stores, once the chain takes no more turns: an SWD session or group open across the
    /// window's end, which the forward pass closes only past it. Returns how many it put: none
    /// while the chain runs.
    pub fn close_summaries(&self, host: &mut Host, w: WindowId) -> usize {
        host.close_open(w, |a, id| {
            let summaries = self.summaries(a).ok()?;
            summaries.iter().find(|s| s.id == id).cloned()
        })
    }

    /// Why the record is not current for `recipe`, the recipe this reading was made for (FORMAT.md,
    /// "Using a record"); None where a reader takes all of it. Stale before broken: first an
    /// analysis whose stamps differ from what the recipe binds (one the reader doesn't take by its
    /// head, one it reads not taken, one the record holds and the recipe lacks, or a chain's
    /// analyses, state versions or host version), then one whose stamps match and whose part
    /// doesn't read (its summaries, its density overview, or a checkpoint of its chain that broke).
    pub fn stale(&self, recipe: &Recipe) -> Option<Stale> {
        let of = |analysis: &str, why: String, fault| Stale {
            analysis: analysis.to_owned(),
            why,
            fault,
        };
        let named = |k: usize| recipe.analyses[k].id.as_str();
        for (k, matched) in self.matched.iter().enumerate() {
            if let Err(why) = matched {
                return Some(of(named(k), why.clone(), Fault::Stale));
            }
        }
        if let Some(a) = (self.opened.head.analyses.iter())
            .find(|a| !recipe.analyses.iter().any(|t| t.id == a.id))
        {
            let why = "the record holds it, and the recipe doesn't".into();
            return Some(of(&a.id, why, Fault::Stale));
        }
        for (_, name, taken) in &self.chains {
            if let Err(why) = taken {
                let why = format!("its chain's checkpoints: {why}");
                return Some(of(name, why, Fault::Stale));
            }
        }
        for (k, (summaries, density)) in self.summaries.iter().zip(&self.density).enumerate() {
            if let Err(why) = summaries {
                let why = format!("its summaries: {why}");
                return Some(of(named(k), why, Fault::Broken));
            }
            if let Err(why) = density {
                let why = format!("its density overview: {why}");
                return Some(of(named(k), why, Fault::Broken));
            }
        }
        let broken = self.broken.lock().unwrap_or_else(|e| e.into_inner());
        let (root, why) = broken.first()?;
        // A chain breaks only through `checkpoint`, which takes one of the reading's.
        let name = (self.chains.iter())
            .find(|(r, _, _)| r == root)
            .map_or_else(|| format!("{root:?}"), |(_, n, _)| n.clone());
        let why = format!("a checkpoint of its chain broke: {why}");
        Some(of(&name, why, Fault::Broken))
    }

    /// The checkpoints of wire analysis `root`'s chain the reader takes: none once one of them
    /// has failed to restore.
    pub fn checkpoints(&self, root: AnalysisId) -> Result<&[At], String> {
        let broken = self.broken.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, why)) = broken.iter().find(|(r, _)| *r == root) {
            return Err(format!("a checkpoint broke: {why}"));
        }
        match self.chains.iter().find(|(r, _, _)| *r == root) {
            Some((_, _, Ok(t))) => Ok(&t.at),
            Some((_, _, Err(why))) => Err(why.clone()),
            None => Err("not a chain of the recipe".into()),
        }
    }

    /// The latest checkpoint of `root`'s chain that had taken its input no further than `t`.
    pub fn latest_at(&self, root: AnalysisId, t: Tick) -> Option<At> {
        let at = self.checkpoints(root).ok()?;
        let k = at.partition_point(|c| c.entry.consumed <= t);
        k.checked_sub(1).map(|k| at[k])
    }

    /// Derives `window` of `root`'s chain on `host` from checkpoint `at`, frame `frame` holding
    /// its bytes: decoded, held to the host's rules and restored as a window chain beside the
    /// forward pass, wherever that stands.
    pub fn derive(
        &self,
        host: &mut Host,
        root: AnalysisId,
        window: Span,
        at: At,
        frame: &[u8],
    ) -> Result<Derived, CheckpointError> {
        let cut = self.checkpoint(host, root, at, frame)?;
        host.derive_from(root, window, &cut)
    }

    /// Checkpoint `at` of `root`'s chain, restored on `host` from `frame`, its frame's bytes.
    /// One that breaks a rule leaves the chain without checkpoints from then on.
    pub fn checkpoint(
        &self,
        host: &Host,
        root: AnalysisId,
        at: At,
        frame: &[u8],
    ) -> Result<Checkpoint, CheckpointError> {
        self.restore_frame(host, root, &[at], frame)
            .pop()
            .expect("one checkpoint asked for")
    }

    /// Checkpoints `ats` of `root`'s chain, all of one frame, restored on `host` from `frame`,
    /// its bytes, as `checkpoint` restores each: the frame decoded once. Each one's result, in
    /// order, to the first that breaks a rule, after which the chain has no checkpoints.
    pub fn restore_frame(
        &self,
        host: &Host,
        root: AnalysisId,
        ats: &[At],
        frame: &[u8],
    ) -> Vec<Result<Checkpoint, CheckpointError>> {
        let broke = |why: String| vec![Err(CheckpointError::Broken(why))];
        if let Err(why) = self.checkpoints(root) {
            return broke(why);
        }
        let order = match self.chains.iter().find(|(r, _, _)| *r == root) {
            Some((_, _, Ok(t))) => &t.order,
            _ => return broke("not a chain the reader takes".into()),
        };
        let mut cps: Vec<Option<rec::Checkpoint>> = match ats.first() {
            None => return vec![],
            Some(first) => match self.opened.checkpoints(first.frame, frame) {
                Ok(cps) => cps.into_iter().map(Some).collect(),
                Err(e) => return self.broke(root, broke(e.0)),
            },
        };
        debug_assert!(ats.iter().all(|a| a.frame == ats[0].frame), "one frame's");
        let mut out = Vec::with_capacity(ats.len());
        for at in ats {
            let restored = (cps.get_mut(at.index).and_then(Option::take))
                .ok_or_else(|| CheckpointError::Broken("no such checkpoint".into()))
                .and_then(|mut data| {
                    if data.analyses.len() != order.len() {
                        return Err(CheckpointError::Broken(
                            "a checkpoint of another number of analyses than the chain".into(),
                        ));
                    }
                    // In the host's order of the analyses, which its tables' order can change.
                    let mut by: Vec<(AnalysisId, rec::State)> =
                        order.iter().copied().zip(data.analyses).collect();
                    by.sort_by_key(|(a, _)| *a);
                    data.analyses = by.into_iter().map(|(_, s)| s).collect();
                    host.checkpoint_from_data(root, at.entry.consumed, at.entry.observed, &data)
                });
            let broken = matches!(restored, Err(CheckpointError::Broken(_)));
            out.push(restored);
            if broken {
                return self.broke(root, out);
            }
        }
        out
    }

    /// `results`, a chain's restores, its last one's rule broken recorded against `root`.
    fn broke(
        &self,
        root: AnalysisId,
        results: Vec<Result<Checkpoint, CheckpointError>>,
    ) -> Vec<Result<Checkpoint, CheckpointError>> {
        if let Some(Err(CheckpointError::Broken(why))) = results.last() {
            let mut broken = self.broken.lock().unwrap_or_else(|e| e.into_inner());
            broken.push((root, why.clone()));
        }
        results
    }
}

/// An analysis's index in the record, and the fields its settings that differ from the record's
/// change, where any do.
type Differing = (usize, Option<Vec<String>>);

/// For each analysis of `recipe`, the record's analysis whose state a checkpoint of its chain
/// restores onto it, or why none: `own[k]`, its entry as `host` binds it, held by the record with
/// the same decoder, major and output versions and inputs, and the same settings but those its
/// definition marks output-only (`SettingDecl::output_only`). Where those differ, each analysis
/// that reads it, near or far, receives no drivers (contract 1.2), and none that reads it directly
/// reads a field they change: so what each saved is what it would have saved under these
/// settings. State versions are the chain's to check.
fn restorable(
    head: &rec::Head,
    host: &Host,
    recipe: &Recipe,
    own: &[Option<rec::Analysis>],
    record_index: impl Fn(&str) -> Option<u32>,
) -> Vec<Result<usize, String>> {
    let n = recipe.analyses.len();
    let mut changes: Vec<Result<Differing, String>> = vec![];
    for (k, t) in recipe.analyses.iter().enumerate() {
        changes.push((|| {
            let mine = own[k].as_ref().ok_or("its inputs aren't the record's")?;
            let at = record_index(&t.id).ok_or("the record doesn't hold it")? as usize;
            let theirs = &head.analyses[at];
            let alike = theirs.decoder == mine.decoder
                && theirs.major == mine.major
                && theirs.inputs == mine.inputs
                && theirs.output == mine.output
                && theirs.settings.len() == mine.settings.len();
            if !alike {
                return Err("the record holds it with another decoder or inputs".to_owned());
            }
            let def = host.definition(host.index(&t.id).ok_or("not bound")?);
            let mut fields: Option<Vec<String>> = None;
            for ((name, x), (other, y)) in theirs.settings.iter().zip(&mine.settings) {
                if name != other {
                    return Err("the record holds it with other settings".to_owned());
                }
                if x == y {
                    continue;
                }
                let marked = (def.settings.iter())
                    .find(|s| s.name == name.as_str())
                    .and_then(|s| s.output_only.as_ref());
                let Some(marked) = marked else {
                    return Err(format!(
                        "the record holds it with another {name}, which reaches its state"
                    ));
                };
                (fields.get_or_insert_default()).extend(marked.iter().map(|f| f.to_string()));
            }
            Ok((at, fields))
        })());
    }
    let id_of = |k: usize| host.index(&recipe.analyses[k].id);
    let position = |id: &str| recipe.analyses.iter().position(|a| a.id == id);
    let mut out: Vec<Result<usize, String>> = (changes.iter())
        .map(|c| c.as_ref().map(|(at, _)| *at).map_err(Clone::clone))
        .collect();
    for (k, c) in changes.iter().enumerate() {
        let Ok((_, Some(fields))) = c else {
            continue;
        };
        let Some(up) = id_of(k) else {
            continue;
        };
        let changed = &recipe.analyses[k].id;
        let up_def = host.definition(up);
        for d in 0..n {
            // Whether `d` reads `k`, near or far, and whether directly.
            let (mut up_of, mut direct, mut reads) = (d, true, false);
            for _ in 0..n {
                let Some(u) = recipe.analyses[up_of].upstream().and_then(position) else {
                    break;
                };
                if u == k {
                    reads = true;
                    break;
                }
                (up_of, direct) = (u, false);
            }
            if !reads {
                continue;
            }
            let Some(down) = id_of(d) else {
                continue;
            };
            let def = host.definition(down);
            let why = if def.takes_drivers() {
                Some(format!(
                    "{}, which reads {changed}, targets contract {}, which takes who drives",
                    recipe.analyses[d].id, def.contract
                ))
            } else if direct {
                let read = match def.upstream_input(&up_def.name) {
                    None => Some("its output".to_owned()),
                    Some((_, input)) => (input.kinds.iter()).find_map(|kind| {
                        let decl = up_def.schema.kind(up_def.schema.kind_id(kind)?)?;
                        (fields.iter())
                            .filter(|f| decl.fields.iter().any(|d| d.name == f.as_str()))
                            .find(|f| input.reads(kind, f))
                            .map(|f| format!("{kind}'s {f}"))
                    }),
                };
                read.map(|read| {
                    format!(
                        "{} reads {read}, which a setting of {changed} changes",
                        recipe.analyses[d].id
                    )
                })
            } else {
                None
            };
            if let Some(why) = why {
                out[k] = Err(why);
            }
        }
    }
    out
}

/// The index of the wire analysis under analysis `k` of `recipe`.
fn chain_root(recipe: &Recipe, mut k: usize) -> usize {
    for _ in 0..recipe.analyses.len() {
        match (recipe.analyses[k].upstream())
            .and_then(|u| recipe.analyses.iter().position(|a| a.id == u))
        {
            Some(up) => k = up,
            None => break,
        }
    }
    k
}

/// The index of the wire analysis under analysis `k` of a record's `analyses`.
fn record_root(analyses: &[rec::Analysis], mut k: usize) -> usize {
    for _ in 0..analyses.len() {
        let up = analyses[k].inputs.iter().find_map(|(_, i)| match i {
            &rec::Input::Analysis(u) => Some(u as usize),
            rec::Input::Channel(_) => None,
        });
        match up {
            Some(u) if u < analyses.len() => k = u,
            _ => break,
        }
    }
    k
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Id, KindId};

    /// A chain's shift is the coarsest at which 1,024 buckets in a row hold at most the spacing,
    /// and its base where even that holds more.
    #[test]
    fn a_chains_shift_is_the_coarsest_whose_runs_of_buckets_hold_the_spacing() {
        // 512 units a bucket: 1,024 in a row hold 2^19 at the base, 2^20 one shift up, 2^21 two.
        let even: Vec<(u64, u64)> = (0..8192).map(|b| (b, 512)).collect();
        assert_eq!(work_shift(&even, 10, 1 << 20), 11);
        // One bucket of 2^19 more: one shift up, its 1,024 hold more than 2^20.
        let mut dense = even.clone();
        dense[100].1 += 1 << 19;
        assert_eq!(work_shift(&dense, 10, 1 << 20), 10);
        // More than the spacing in a row at the base: the base.
        assert_eq!(work_shift(&[(0, (1 << 20) + 1)], 10, 1 << 20), 10);
        // Little work: as coarse as a shift goes.
        assert_eq!(work_shift(&[(0, 5), (900, 5)], 4, 1 << 20), rec::MAX_SHIFT);
        assert_eq!(work_shift(&[], 4, 1 << 20), rec::MAX_SHIFT);
        assert_eq!(base_shift(1 << 24), 0);
        assert_eq!(base_shift((1 << 24) + 1), 1);
        assert_eq!(base_shift(1_100_000_000), 7);
    }

    fn closed(kind: u16, start: Tick, parent: bool, incomplete: bool) -> Closed {
        Closed {
            id: Id::new(KindId(kind), start),
            start,
            end: start + 1,
            cut: None,
            status: if incomplete {
                Status::Incomplete(crate::Cause(0))
            } else {
                Status::Complete
            },
            unknown: false,
            parent: parent.then(|| Id::new(KindId(kind), start)),
        }
    }

    /// Items count in their kind's row where they start, those with no parent apart from those
    /// with one, and those cut short as conditions too; summary kinds not at all. A row past the
    /// buckets it holds counts a level coarser, and the other rows stay as they were.
    #[test]
    fn a_counter_counts_each_rows_starts_and_conditions_and_coarsens_a_row_alone() {
        use crate::schema::{KindDecl, Schema};
        let schema = Schema::new(vec![
            KindDecl::new("a"),
            KindDecl::new("b").with_row(2).with_parents(["a"]),
            KindDecl::new("s").with_row(1).as_summary(),
            KindDecl::new("c").with_row(2),
        ]);
        let mut c = Counter::new(&schema, Mapping::IDENTITY, 0, 4);
        let length = 100;
        c.count(&closed(0, 2, false, false), length);
        c.count(&closed(0, 3, false, false), length);
        c.count(&closed(1, 3, true, true), length);
        c.count(&closed(2, 3, false, false), length);
        c.count(&closed(0, 6, false, false), length);
        c.count(&closed(3, 9, false, false), length);
        type Rows = Vec<(u8, u8, Vec<(rec::CountOf, Vec<(u64, u64)>)>)>;
        let rows = |d: rec::Density| -> Rows {
            (d.rows.into_iter())
                .map(|r| {
                    let counts = r.counts.into_iter().map(|c| (c.of, c.buckets)).collect();
                    (r.row, r.shift, counts)
                })
                .collect()
        };
        use rec::CountOf::{Children, Conditions, Tops};
        assert_eq!(
            rows(c.density()),
            [
                (0, 0, vec![(Tops, vec![(2, 1), (3, 1), (6, 1)])]),
                (
                    2,
                    0,
                    vec![
                        (Tops, vec![(9, 1)]),
                        (Children, vec![(3, 1)]),
                        (Conditions, vec![(3, 1)])
                    ]
                ),
            ]
        );
        // A fifth bucket that isn't 0 in row 0: two buckets a bucket there from then on, row 2's
        // three buckets as they were.
        c.count(&closed(0, 7, false, false), length);
        c.count(&closed(0, 8, false, false), length);
        let d = rows(c.density());
        assert_eq!(d[0], (0, 1, vec![(Tops, vec![(1, 2), (3, 2), (4, 1)])]));
        assert_eq!((d[1].0, d[1].1), (2, 0), "row 2 at its own shift");
        // An item past the axis counts in its last bucket.
        c.count(&closed(0, 500, false, false), length);
        assert_eq!(
            rows(c.density())[0].2,
            [(Tops, vec![(1, 2), (3, 2), (4, 1), (49, 1)])]
        );
    }
}
