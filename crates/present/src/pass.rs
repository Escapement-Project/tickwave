//! A recipe's analyses run over a recording from its start to its end, each item handed on as it
//! closes. `tickwave decode` and the Python package read a recording's items by it. A view decodes
//! otherwise: it keeps counts, and derives the items its window shows (`decoding`).
//!
//! Start from `run`. What's asked for is an `Asking`: `wanted_kinds` finds the analyses that have the
//! kinds asked for, and `needed` leaves out the others. Where a label reads a field of an item it
//! links to (`reads_links`), a first run keeps the items that labels read (`Pass::Linked`), so the
//! second hands each item on with all its label needs.

use std::collections::BTreeMap;
use std::sync::Arc;

use escapement_tickwave_decode::recipe::{self, Recipe, RecipeError, Registry, Stop};
use escapement_tickwave_decode::{
    AnalysisId, Host, HostOptions, Id, Item, KindId, LabelPiece, LinkTo, Measure, ReadError, Schema,
};
use escapement_tickwave_view::Recording;
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_count;

use crate::Lines;
use crate::decoding::given;

/// Host steps between two calls of `reached`.
const STEPS_A_REPORT: u64 = 256;

/// An analysis as the pass reads it.
pub struct Run {
    pub id: AnalysisId,
    pub name: String,
    pub schema: Schema,
    pub map: Mapping,
    /// The analysis it reads, by name, and its schema.
    pub upstream: Option<(String, Schema)>,
    /// Each kind's measure and the channel it reads, by kind.
    pub measures: Vec<Option<(Measure, usize, String)>>,
    /// Whether each kind is handed on, by kind.
    pub written: Vec<bool>,
    /// Items handed on, by kind.
    pub counts: Vec<u64>,
    /// The kinds a label reads a field of through a link, and their items once closed.
    targets: Vec<KindId>,
    pub closed: BTreeMap<Id, Item>,
    /// The channels it reads off the wire, and what its settings are set to.
    channels: Vec<String>,
    settings: String,
    /// The kinds the analysis is run for: those with text where it has any, else all but its
    /// summaries, which are all it's run for where it has no others.
    sought: Vec<bool>,
    /// The items that came, asked for or not, by kind.
    came: Vec<u64>,
}

impl Run {
    /// Whether `item` is one of those asked for, which it then counts.
    pub fn takes(&mut self, asking: &Asking<'_>, item: &Item) -> bool {
        let k = usize::from(item.id.kind.0);
        if let Some(came) = self.came.get_mut(k) {
            *came += 1;
        }
        let takes = self.written.get(k) == Some(&true) && asking.meets(self, item);
        if takes {
            self.counts[k] += 1;
        }
        takes
    }

    /// How many items of the kind `name` it counted.
    fn count(&self, name: &str) -> Option<u64> {
        let k = usize::from(self.schema.kind_id(name)?.0);
        self.written[k].then_some(self.counts[k])
    }

    /// Whether any item came of the kinds it's run for.
    fn found(&self) -> bool {
        (self.sought.iter().zip(&self.came)).any(|(&sought, &came)| sought && came > 0)
    }

    /// Whether it read addresses, and none of them was answered.
    fn unanswered(&self) -> bool {
        let came = |name| Some(self.came[usize::from(self.schema.kind_id(name)?.0)]);
        came("address").is_some_and(|n| n > 0 && came("no-answer") == Some(n))
    }

    /// Why its channels or settings may be wrong: it found nothing it was run for where there are
    /// edges, or many of the bytes it counted have framing errors. An I2C bus on which nobody answers
    /// was read as it should be.
    fn doubt(&self, host: &Host) -> Option<String> {
        let edges = host.edges_taken(self.id);
        let found = match (self.count("byte"), self.count("framing")) {
            _ if !self.written.contains(&true) || self.channels.is_empty() || edges == 0 => {
                return None;
            }
            _ if !self.found() && self.unanswered() => return None,
            _ if !self.found() => {
                let s = if edges == 1 { "" } else { "s" };
                let edges = format_count(edges as i64);
                let on = self.channels.join(" and ");
                let text = Lines::of(&self.schema);
                let text = text.iter().filter_map(|l| self.schema.kind(l.kind()));
                let what = match &text.map(|k| k.name.as_ref()).collect::<Vec<&str>>()[..] {
                    [] => "nothing".into(),
                    kinds => format!("no {}", kinds.join(" or ")),
                };
                format!("found {what} in the {edges} edge{s} it read of {on}")
            }
            (Some(bytes), Some(wrong)) if wrong > 0 && wrong >= bytes.div_ceil(MISFRAMED) => {
                let [bytes, wrong] = [bytes, wrong].map(|n| format_count(n as i64));
                format!("{wrong} of the {bytes} bytes it found have a framing error")
            }
            _ => return None,
        };
        let s = if self.channels.len() == 1 { "" } else { "s" };
        Some(format!(
            "{}: {found}. Check the channel{s} and the settings: {}",
            self.name, self.settings
        ))
    }
}

/// One byte in this many with a framing error says the settings may be wrong. It isn't half of them,
/// since a line read at another rate than its own still gives many bytes that frame by chance.
const MISFRAMED: u64 = 4;

/// The kinds `schema`'s labels read a field of through a link.
fn label_targets(schema: &Schema) -> Vec<KindId> {
    let mut out = vec![];
    for k in &schema.kinds {
        for l in &k.labels {
            for p in &l.0 {
                let LabelPiece::Linked { link, .. } = p else {
                    continue;
                };
                let to = k.links.get(usize::from(link.0)).map(|l| &l.to[..]);
                if let Some([LinkTo::Own(n)]) = to
                    && let Some(t) = schema.kind_id(n)
                    && !out.contains(&t)
                {
                    out.push(t);
                }
            }
        }
    }
    out
}

/// The items a decoder left open where its input ended, which the host closed there.
pub struct Left {
    pub analysis: String,
    pub count: u64,
    /// The first of them, as many as the host names.
    pub items: Vec<LeftItem>,
    first: String,
}

pub struct LeftItem {
    pub citation: String,
    pub at: i64,
}

impl Left {
    fn of(host: &Host, run: &Run, timebase: Ratio) -> Option<Self> {
        let (named, count) = host.left_open(run.id);
        let first = named.first()?;
        let items = named.iter().map(|l| LeftItem {
            citation: host.id_text(run.id, &l.id),
            at: run.map.axis_saturating(l.at),
        });
        Some(Self {
            analysis: run.name.clone(),
            count,
            items: items.collect(),
            first: recipe::place(first.at, &run.map, timebase),
        })
    }
}

impl std::fmt::Display for Left {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (what, was) = match self.count {
            1 => ("1 item".to_owned(), "it was closed there:"),
            n => (
                format!("{} items", format_count(n as i64)),
                "they were closed there: the first is",
            ),
        };
        let citation = self.items.first().map_or("?", |i| &i.citation);
        write!(
            f,
            "{} left {what} open where its input ended, so {was} {citation}, at {}",
            self.analysis, self.first
        )
    }
}

/// What a decoder did that it shouldn't, over a pass.
#[derive(Default)]
pub struct Faults {
    /// Those that broke a rule, so that items asked for are missing.
    pub stops: Vec<Stop>,
    pub left: Vec<Left>,
    /// Why an analysis's channels or settings may be wrong. No fault of its decoder.
    pub doubts: Vec<String>,
}

/// The closed items that labels read, by analysis.
pub type Closed = BTreeMap<String, BTreeMap<Id, Item>>;

/// What a pass does with the items handed over.
pub enum Pass {
    /// Keeps the closed items of the kinds labels read through links, and hands on nothing.
    Linked,
    /// Hands on the items asked for, their labels reading the items held here, by analysis.
    Write(Closed),
}

/// The items asked for: of the kinds of `wanted`, those that meet the axis ticks [from, to).
pub struct Asking<'a> {
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub wanted: &'a Wanted,
}

/// The kinds asked for of each analysis, by its id: every kind of one that names none.
pub type Wanted = BTreeMap<String, Vec<String>>;

impl Asking<'_> {
    /// Whether `item` of `run` meets the span asked for.
    fn meets(&self, run: &Run, item: &Item) -> bool {
        let start = run.map.axis_saturating(item.start);
        let end = run.map.axis_saturating(item.end.unwrap_or(item.start));
        self.to.is_none_or(|t| start < t)
            && self
                .from
                .is_none_or(|f| f < end.max(start.saturating_add(1)))
    }
}

/// `recipe` with only what the kinds `wanted` need: their analyses and those they read, near or far.
pub fn needed(recipe: &Recipe, wanted: &Wanted) -> Recipe {
    let mut recipe = recipe.clone();
    let mut needed: Vec<&str> = wanted.keys().map(String::as_str).collect();
    let mut k = 0;
    while k < needed.len() {
        let a = recipe.analyses.iter().find(|a| a.id == needed[k]);
        for (_, input) in a.map_or(&[][..], |a| &a.inputs[..]) {
            if let recipe::Input::Analysis(up) = input
                && !needed.contains(&up.as_str())
            {
                needed.push(up);
            }
        }
        k += 1;
    }
    let unneeded: Vec<String> = (recipe.analyses.iter())
        .filter(|a| !needed.contains(&a.id.as_str()))
        .map(|a| a.id.clone())
        .collect();
    for id in unneeded {
        recipe = recipe.without(&id);
    }
    recipe
}

/// Whether a label of a kind `wanted` names reads a field of an item it links to.
pub fn reads_links(registry: &Registry, recipe: &Recipe, wanted: &Wanted) -> bool {
    (recipe.analyses.iter()).any(|a| {
        let (Some(kinds), Some(e)) = (wanted.get(&a.id), registry.find(&a.decoder, a.version))
        else {
            return false;
        };
        let schema = &e.definition().schema;
        (schema.kinds.iter().enumerate()).any(|(k, kind)| {
            let id = KindId(u16::try_from(k).unwrap_or(u16::MAX));
            (kinds.is_empty() || kinds.iter().any(|n| *n == kind.name)) && schema.reads_links(id)
        })
    })
}

/// `recipe`'s analyses bound to `rec`, each with what to hand on of it: its items of the kinds asked
/// for or, to `collect`, of those labels read. The items `closed` holds of an analysis go to it.
pub fn bind(
    registry: &Registry,
    rec: &Arc<Recording>,
    recipe: &Recipe,
    asking: &Asking<'_>,
    collect: bool,
    closed: &mut Closed,
) -> Result<(recipe::Binding, Vec<Run>), RecipeError> {
    let mut bound = recipe.bind(registry, rec, &[], HostOptions::default())?;
    let host = &mut bound.host;
    let mut runs: Vec<Run> = vec![];
    for b in &bound.analyses {
        let name = host.name(b.id).to_owned();
        let schema = host.definition(b.id).schema.clone();
        let upstream = host.bound(b.id).map(|up| {
            let up = up.analysis;
            (host.name(up).to_owned(), host.definition(up).schema.clone())
        });
        let analysis = recipe.analyses.iter().find(|a| a.id == name);
        // A stacked analysis's measure reads its chain's wire.
        let measures = (schema.kinds.iter())
            .map(|kind| {
                let m = kind.measure.as_ref()?;
                let c = recipe.chain_channel(&analysis?.id, &m.port)?;
                Some((m.what, rec.channel(c)?, c.to_owned()))
            })
            .collect();
        let wants = asking.wanted.get(&name);
        let written: Vec<bool> = (schema.kinds.iter())
            .map(|k| wants.is_some_and(|w| w.is_empty() || w.iter().any(|n| *n == k.name)))
            .collect();
        let targets = label_targets(&schema);
        let lines = Lines::of(&schema);
        let summaries = schema.kinds.iter().all(|kind| kind.summary);
        let sought = schema.kinds.iter().enumerate().map(|(k, kind)| {
            let id = KindId(u16::try_from(k).unwrap_or(u16::MAX));
            match lines.is_empty() {
                true => summaries || !kind.summary,
                false => lines.iter().any(|l| l.kind() == id),
            }
        });
        let sought = sought.collect();
        let inputs = analysis.map_or(&[][..], |a| &a.inputs[..]);
        let channels = inputs.iter().filter_map(|(_, input)| match input {
            recipe::Input::Channel(c) => Some(c.clone()),
            _ => None,
        });
        // The first pass needs only the items labels read; the second, those it hands on.
        let handed = written.contains(&true) && (!collect || !targets.is_empty());
        if handed {
            host.hand_over(b.id);
        }
        runs.push(Run {
            id: b.id,
            counts: vec![0; schema.kinds.len()],
            targets,
            sought,
            came: vec![0; schema.kinds.len()],
            channels: channels.collect(),
            settings: analysis.map_or(String::new(), |a| given::set(host.definition(b.id), a)),
            closed: closed.remove(&name).unwrap_or_default(),
            name,
            schema,
            map: b.map,
            upstream,
            measures,
            written,
        });
    }
    Ok((bound, runs))
}

/// One pass of `recipe`'s analyses over `rec`, from its start until every item asked for that starts
/// before the span's end has closed. `each` is given the items `mode` hands on, in the order they
/// close, and `reached`, now and then, the axis tick that every analysis has read to. Gives the
/// analyses as they ended, and what their decoders did that they shouldn't.
pub fn run<E: From<RecipeError> + From<ReadError>>(
    registry: &Registry,
    rec: &Arc<Recording>,
    recipe: &Recipe,
    asking: &Asking<'_>,
    mode: Pass,
    each: &mut dyn FnMut(&Run, &Item) -> Result<(), E>,
    reached: &mut dyn FnMut(i64) -> Result<(), E>,
) -> Result<(Vec<Run>, Faults), E> {
    let (collect, mut closed) = match mode {
        Pass::Linked => (true, Closed::new()),
        Pass::Write(closed) => (false, closed),
    };
    let (mut bound, mut runs) = bind(registry, rec, recipe, asking, collect, &mut closed)?;
    let host = &mut bound.host;
    let roots: Vec<usize> = (0..runs.len())
        .filter(|&k| host.bound(runs[k].id).is_none())
        .collect();
    let mut steps = 0u64;
    let to = asking.to;
    loop {
        let more = host.step()?;
        for run in &mut runs {
            for item in host.handed(run.id) {
                if collect {
                    if run.targets.contains(&item.id.kind) {
                        run.closed.insert(item.id, item);
                    }
                    continue;
                }
                if run.takes(asking, &item) {
                    each(run, &item)?;
                }
            }
        }
        if !more {
            break;
        }
        let writing = || runs.iter().filter(|r| r.written.contains(&true));
        if let Some(t) = to
            && writing().all(|r| past(host, r, t) || host.over(r.id))
        {
            break;
        }
        steps += 1;
        if steps.is_multiple_of(STEPS_A_REPORT) {
            let read = (roots.iter())
                .map(|&k| runs[k].map.axis_saturating(host.consumed(runs[k].id)))
                .min()
                .unwrap_or(0);
            reached(read)?;
        }
    }
    let faults = faults_of(&bound, &runs, rec, to);
    Ok((runs, faults))
}

/// What the decoders of `bound`, whose analyses are `runs`, did that they shouldn't, where items
/// were asked for up to `to`.
pub fn faults_of(
    bound: &recipe::Binding,
    runs: &[Run],
    rec: &Recording,
    to: Option<i64>,
) -> Faults {
    // A stop is no matter to an analysis that had given every item asked of it by then.
    let short = |a| {
        let run = runs.iter().find(|r| r.id == a);
        run.is_some_and(|r| {
            r.written.contains(&true) && to.is_none_or(|t| !past(&bound.host, r, t))
        })
    };
    let host = &bound.host;
    let stops = bound.stops(rec.timebase(), short);
    let stopped = |r: &Run| stops.iter().any(|s| s.analysis == r.name);
    Faults {
        doubts: (runs.iter())
            .filter(|r| !stopped(r))
            .filter_map(|r| r.doubt(host))
            .collect(),
        left: (runs.iter())
            .filter_map(|r| Left::of(host, r, rec.timebase()))
            .collect(),
        stops,
    }
}

/// Whether analysis `r` has handed over every item that starts before axis tick `to`: it has
/// finished, or promised to start nothing more before it and holds nothing open from before it.
pub fn past(host: &Host, r: &Run, to: i64) -> bool {
    let t = r.map.first_at(to);
    host.finished(r.id).is_some()
        || (host.start_frontier(r.id) >= t
            && (host.store(r.id).earliest_open()).is_none_or(|s| s >= t))
}

/// The kinds `kinds` names, by the id of the recipe's analysis that has them: none for every
/// kind of it. Every analysis's every kind where `kinds` is empty. Fails with a name of `kinds` that
/// no analysis has.
pub fn wanted_kinds(
    registry: &Registry,
    recipe: &Recipe,
    kinds: &[String],
) -> Result<Wanted, String> {
    let mut wanted = BTreeMap::new();
    if kinds.is_empty() {
        for a in &recipe.analyses {
            wanted.insert(a.id.clone(), vec![]);
        }
        return Ok(wanted);
    }
    for asked in kinds {
        let (analysis, kind) = match asked.split_once('/') {
            Some((a, k)) => (Some(a), k),
            None => (None, asked.as_str()),
        };
        let mut found = false;
        for a in &recipe.analyses {
            if analysis.is_some_and(|n| n != a.id) {
                continue;
            }
            let has = (registry.find(&a.decoder, a.version))
                .is_some_and(|e| e.definition().schema.kind_id(kind).is_some());
            if has {
                found = true;
                wanted
                    .entry(a.id.clone())
                    .or_default()
                    .push(kind.to_owned());
            }
        }
        if !found {
            return Err(asked.clone());
        }
    }
    Ok(wanted)
}
