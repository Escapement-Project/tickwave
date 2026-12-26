//! `tickwave decode`: a recipe's analyses run over a recording from its start, each item written
//! out as it closes.

use std::collections::BTreeMap;
use std::io::{IsTerminal, Write};
use std::path::Path;
use std::sync::{Arc, atomic::AtomicBool};

use anyhow::{Context, Result, bail};
use escapement_tickwave_decode::recipe::{self, Recipe, Registry, Stop};
use escapement_tickwave_decode::{
    AnalysisId, Host, HostOptions, Id, Item, KindId, LabelPiece, LinkTo, Measure, Ref, Schema,
    Status, Tick, Value, citation,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::times::{Time, ticks};
use escapement_tickwave_present::Lines;
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::readouts::format_count;
use escapement_tickwave_view::{Cache, Recording};
use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use tracing::{info_span, warn};
use tracing_indicatif::span_ext::IndicatifSpanExt;

use crate::input::Data;
use crate::{DecodeArgs, record};

/// What the decoded blocks may hold, in bytes, as a view's cache.
const CACHE: usize = 64 << 20;
/// Host steps between moves of the progress bar.
const STEPS_A_BAR: u64 = 4096;

/// Which items to write out.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    /// Kinds, each `<kind>` of any analysis or `<analysis>/<kind>`; every kind where empty.
    pub kinds: Vec<String>,
    /// Items that meet [from, to), times on the recording's axis: whole ticks, or decimals with a
    /// unit.
    pub from: Option<String>,
    pub to: Option<String>,
    /// One JSON object a line for each item, rather than counts.
    pub json: bool,
    /// A line for each item or line of text, in the order of time, rather than counts.
    pub list: bool,
}

/// Decodes the recording `args` names, or writes or checks its decode record, as its flags say.
pub fn run(args: DecodeArgs) -> Result<()> {
    let DecodeArgs {
        recording,
        decoders,
        recipe,
        sidecar,
        modules,
        kinds,
        from,
        to,
        json,
        list,
        record,
        output,
        check,
        full,
    } = args;
    let mut registry = escapement_tickwave_decoders::recipe::registry();
    for module in &modules {
        load(&mut registry, module)?;
    }
    let tables = match (&recipe, &sidecar) {
        (Some(r), _) => record::Tables::Recipe(r),
        (None, Some(s)) => record::Tables::Sidecar(s),
        (None, None) if !decoders.is_empty() => record::Tables::Given(&registry, &decoders),
        (None, None) => record::Tables::Bundled,
    };
    let options = escapement_tickwave_decode::record::Options::default();
    if record {
        let why = "a decode record is written into a recording";
        crate::input::needs_recording(&recording, why)?;
        return record::write(&registry, &recording, output.as_deref(), tables, options);
    }
    if check {
        let why = "--check checks the decode record a recording holds";
        crate::input::needs_recording(&recording, why)?;
        return record::check(&registry, &recording, tables, full, options);
    }
    let (mut file, _, footer) = crate::input::open(&recording)?;
    let mut given = record::recipe_of(&recording, &mut file, &footer, tables)?;
    let rec = open(&recording, file)?;
    // A recipe or a -d is asked for: one that doesn't bind fails the command.
    if recipe.is_none() && decoders.is_empty() {
        given = binding(&registry, &recording, &rec, &given)?;
    }
    let recipe = given;
    let asked = Asked {
        kinds,
        from,
        to,
        json,
        list,
    };
    // Through the bars' writer only on a terminal, where they share the screen.
    if std::io::stdout().is_terminal()
        && let Some(w) = tracing_indicatif::writer::get_indicatif_stdout_writer()
    {
        let mut out = std::io::BufWriter::with_capacity(1 << 16, w);
        decode(&registry, &recording, rec, recipe, &asked, &mut out)
    } else {
        let mut out = std::io::BufWriter::with_capacity(1 << 16, std::io::stdout().lock());
        decode(&registry, &recording, rec, recipe, &asked, &mut out)
    }
}

/// The sidecar's `recipe` with each analysis that doesn't bind over `rec`, the recording at `path`,
/// left out, and named.
fn binding(
    registry: &Registry,
    path: &Path,
    rec: &Arc<Recording>,
    recipe: &Recipe,
) -> Result<Recipe> {
    let options = HostOptions::default();
    let r = recipe.bind_rest(registry, rec, &[], options);
    for (_, why) in &r.left_out {
        warn!("{}: {why}", path.display());
    }
    if r.recipe.analyses.is_empty() && !recipe.analyses.is_empty() {
        bail!("{}: none of its [[decode]] tables binds", path.display());
    }
    Ok(r.recipe)
}

/// The recording at `path`, open as `file`, for decoding.
fn open(path: &Path, file: Data) -> Result<Arc<Recording>> {
    let rec = Recording::open(Arc::new(file), Cache::new(CACHE));
    rec.map(Arc::new)
        .with_context(|| format!("reading {}", path.display()))
}

/// Adds the decoders of the WASM module at `path` to `registry`.
fn load(registry: &mut Registry, path: &Path) -> Result<()> {
    let bytes = std::fs::read(path).with_context(|| path.display().to_string())?;
    let hear = |decoder: &str, words: &str| warn!("{decoder} failed: {words}");
    escapement_tickwave_external::add(registry, &bytes, Arc::new(hear))
        .with_context(|| format!("{}: no decoders to load", path.display()))
}

/// An analysis as the pass reads it.
struct Run {
    id: AnalysisId,
    name: String,
    schema: Schema,
    map: Mapping,
    /// The analysis it reads, by name, and its schema.
    upstream: Option<(String, Schema)>,
    /// Each kind's measure and the channel it reads, by kind.
    measures: Vec<Option<(Measure, usize, String)>>,
    /// Whether each kind is written out, by kind.
    written: Vec<bool>,
    /// Items written out, by kind.
    counts: Vec<u64>,
    /// The kinds a label reads a field of through a link, and their items once closed.
    targets: Vec<KindId>,
    closed: BTreeMap<Id, Item>,
    /// The channels it reads off the wire, and what its settings are set to.
    channels: Vec<String>,
    settings: String,
    /// The kinds the analysis is run for: those with text where it has any, else all but its
    /// summaries. Whether any item of theirs came, asked for or not.
    sought: Vec<bool>,
    found: bool,
}

impl Run {
    /// Whether `item` is one of those asked for, which it then counts.
    fn takes(&mut self, asking: &Asking<'_>, item: &Item) -> bool {
        let k = usize::from(item.id.kind.0);
        let is = |kinds: &[bool]| kinds.get(k).copied().unwrap_or(false);
        self.found |= is(&self.sought);
        let takes = is(&self.written) && asking.meets(self, item);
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

    /// Whether it read addresses, and none of them was answered.
    fn unanswered(&self) -> bool {
        (self.count("address")).is_some_and(|n| n > 0 && self.count("no-answer") == Some(n))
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
            _ if !self.found && self.unanswered() => return None,
            _ if !self.found => {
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
#[derive(Serialize)]
struct Left {
    analysis: String,
    count: u64,
    /// The first of them, as many as the host names.
    items: Vec<LeftItem>,
    #[serde(skip)]
    first: String,
}

#[derive(Serialize)]
struct LeftItem {
    citation: String,
    at: i64,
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
struct Faults {
    /// Those that broke a rule, so that items asked for are missing.
    stops: Vec<Stop>,
    left: Vec<Left>,
    /// Why an analysis's channels or settings may be wrong. No fault of its decoder.
    doubts: Vec<String>,
}

/// A line of `--json` that is no item's, told by its one key.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum FaultLine<'a> {
    Stopped(&'a Stop),
    LeftOpen(&'a Left),
}

impl Faults {
    fn lines(&self) -> impl Iterator<Item = FaultLine<'_>> {
        let stopped = self.stops.iter().map(FaultLine::Stopped);
        self.left.iter().map(FaultLine::LeftOpen).chain(stopped)
    }

    /// Says each of them of the recording at `path`. Fails where a decoder stopped.
    fn said(&self, path: &Path) -> Result<()> {
        for left in &self.left {
            warn!("{}: {left}", path.display());
        }
        for doubt in &self.doubts {
            warn!("{}: {doubt}", path.display());
        }
        for stop in &self.stops {
            eprintln!("{}: {stop}", path.display());
        }
        match self.stops.len() {
            0 => Ok(()),
            1 => bail!("1 decoder stopped"),
            n => bail!("{n} decoders stopped"),
        }
    }
}

/// The closed items that labels read, by analysis.
type Closed = BTreeMap<String, BTreeMap<Id, Item>>;

/// What a pass does with the items handed over.
enum Pass {
    /// Keeps the closed items of the kinds labels read through links, and writes nothing.
    Linked,
    /// Writes or counts the items asked for, their labels reading the items of `closed`, by
    /// analysis.
    Write(Closed),
}

/// The span, the times asked for and the items asked for, which every pass takes alike.
struct Asking<'a> {
    from: Option<i64>,
    to: Option<i64>,
    json: bool,
    wanted: &'a BTreeMap<String, Vec<String>>,
}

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

/// Runs `recipe`'s analyses over `rec`, the recording at `path`, through `registry`,
/// writing the items `asked` names to `out`. Where a label written out reads a field of an item it
/// links to, a first pass keeps the items labels read, so the second writes every line whole in the
/// order the items close. Where a decoder broke a rule and left some of them out, it writes what
/// there is, then says so and fails.
pub fn decode(
    registry: &Registry,
    path: &Path,
    rec: Arc<Recording>,
    mut recipe: Recipe,
    asked: &Asked,
    out: &mut dyn Write,
) -> Result<()> {
    let axis = |t: &Option<String>| -> Result<Option<i64>> {
        let Some(t) = t else {
            return Ok(None);
        };
        let time = match t.trim().parse::<i64>() {
            Ok(n) => Time::Ticks(n),
            Err(_) => Time::Text(t.clone()),
        };
        Ok(Some(
            ticks(&time, rec.timebase()).map_err(anyhow::Error::msg)?,
        ))
    };
    let (from, to) = (axis(&asked.from)?, axis(&asked.to)?);
    if let (Some(f), Some(t)) = (from, to)
        && f >= t
    {
        bail!("--from {f} is not before --to {t}, in ticks");
    }
    let wanted = wanted_kinds(registry, &recipe, &asked.kinds)?;
    // Only what the asked kinds need: their analyses and those they read, near or far.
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
    let asking = Asking {
        from,
        to,
        json: asked.json,
        wanted: &wanted,
    };
    let closed = if (asked.json || asked.list) && reads_links(registry, &recipe, &wanted) {
        let (runs, _) = pass(registry, &rec, &recipe, &asking, Pass::Linked, out)?;
        runs.into_iter().map(|r| (r.name, r.closed)).collect()
    } else {
        Closed::new()
    };
    if asked.list {
        let (runs, faults) = list::write(registry, &rec, &recipe, &asking, &closed, out)?;
        out.flush()?;
        write_counts(&runs, &mut std::io::stderr().lock())?;
        return faults.said(path);
    }
    let (runs, faults) = pass(registry, &rec, &recipe, &asking, Pass::Write(closed), out)?;
    if asked.json {
        for line in faults.lines() {
            serde_json::to_writer(&mut *out, &line)?;
            out.write_all(b"\n")?;
        }
    } else {
        write_counts(&runs, out)?;
    }
    out.flush()?;
    faults.said(path)
}

/// How many items of each kind asked for `runs` had, a line each.
fn write_counts(runs: &[Run], out: &mut dyn Write) -> std::io::Result<()> {
    for run in runs {
        for (k, kind) in run.schema.kinds.iter().enumerate() {
            if run.written[k] {
                let n = format_count(run.counts[k] as i64);
                writeln!(out, "{}/{}: {n}", run.name, kind.name)?;
            }
        }
    }
    Ok(())
}

/// Whether a label of a kind `wanted` names reads a field of an item it links to.
fn reads_links(
    registry: &Registry,
    recipe: &Recipe,
    wanted: &BTreeMap<String, Vec<String>>,
) -> bool {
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

/// `recipe`'s analyses bound to `rec`, each with what to write of it: its items of the kinds asked
/// for or, to `collect`, of those labels read. The items `closed` holds of an analysis go to it.
fn bind(
    registry: &Registry,
    rec: &Arc<Recording>,
    recipe: &Recipe,
    asking: &Asking<'_>,
    collect: bool,
    closed: &mut Closed,
) -> Result<(recipe::Binding, Vec<Run>)> {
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
        let sought = schema.kinds.iter().enumerate().map(|(k, kind)| {
            let id = KindId(u16::try_from(k).unwrap_or(u16::MAX));
            match lines.is_empty() {
                true => !kind.summary,
                false => lines.iter().any(|l| l.kind() == id),
            }
        });
        let sought = sought.collect();
        let inputs = analysis.map_or(&[][..], |a| &a.inputs[..]);
        let channels = inputs.iter().filter_map(|(_, input)| match input {
            recipe::Input::Channel(c) => Some(c.clone()),
            _ => None,
        });
        // The first pass needs only the items labels read; the second, those it writes.
        let handed = written.contains(&true) && (!collect || !targets.is_empty());
        if handed {
            host.hand_over(b.id);
        }
        runs.push(Run {
            id: b.id,
            counts: vec![0; schema.kinds.len()],
            targets,
            sought,
            found: false,
            channels: channels.collect(),
            settings: analysis.map_or(String::new(), |a| {
                crate::decoders::set(host.definition(b.id), a)
            }),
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

/// One pass of `recipe`'s analyses over `rec`, from its start until every item asked for that
/// starts before `--to` has closed, doing with each item handed over what `mode` says; and what its
/// decoders did that they shouldn't.
fn pass(
    registry: &Registry,
    rec: &Arc<Recording>,
    recipe: &Recipe,
    asking: &Asking<'_>,
    mode: Pass,
    out: &mut dyn Write,
) -> Result<(Vec<Run>, Faults)> {
    let (collect, mut closed) = match mode {
        Pass::Linked => (true, Closed::new()),
        Pass::Write(closed) => (false, closed),
    };
    let (mut bound, mut runs) = bind(registry, rec, recipe, asking, collect, &mut closed)?;
    let host = &mut bound.host;
    let span = bar(if collect { "linked items" } else { "decode" }, rec);
    let length = rec.length().max(1);
    let entered = span.enter();
    let roots: Vec<usize> = (0..runs.len())
        .filter(|&k| host.bound(runs[k].id).is_none())
        .collect();
    let never = AtomicBool::new(false);
    let (mut steps, mut text) = (0u64, vec![]);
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
                if run.takes(asking, &item) && asking.json {
                    write_line(out, &mut text, run, rec, &item, &never)?;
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
        if steps.is_multiple_of(STEPS_A_BAR) {
            let reached = (roots.iter())
                .map(|&k| runs[k].map.axis_saturating(host.consumed(runs[k].id)))
                .min()
                .unwrap_or(0);
            span.pb_set_position(reached.clamp(0, length) as u64);
        }
    }
    drop(entered);
    let faults = faults_of(&bound, &runs, rec, to);
    Ok((runs, faults))
}

/// The bar of a pass over `rec`, which says `what` it does.
fn bar(what: &'static str, rec: &Recording) -> tracing::Span {
    let span = info_span!("pass", what);
    span.pb_set_style(
        &indicatif::ProgressStyle::with_template(&format!(
            "{what} {{wide_bar}} {{percent}}% {{eta}}"
        ))
        .expect("a fixed template"),
    );
    span.pb_set_length(rec.length().max(1) as u64);
    span
}

/// What the decoders of `bound`, whose analyses are `runs`, did that they shouldn't, where items
/// were asked for up to `to`.
fn faults_of(bound: &recipe::Binding, runs: &[Run], rec: &Recording, to: Option<i64>) -> Faults {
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
fn past(host: &Host, r: &Run, to: i64) -> bool {
    let t = r.map.first_at(to);
    host.finished(r.id).is_some()
        || (host.start_frontier(r.id) >= t
            && (host.store(r.id).earliest_open()).is_none_or(|s| s >= t))
}

/// The kinds `kinds` names, by the id of the recipe's analysis that has them: none for every
/// kind of it. Every analysis's every kind where `kinds` is empty.
fn wanted_kinds(
    registry: &Registry,
    recipe: &Recipe,
    kinds: &[String],
) -> Result<BTreeMap<String, Vec<String>>> {
    let mut wanted: BTreeMap<String, Vec<String>> = BTreeMap::new();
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
            bail!("--kinds {asked}: no analysis of the recipe has that kind");
        }
    }
    Ok(wanted)
}

/// Writes `item` as a JSON line, whole, so a closed pipe comes back as the write's own error.
fn write_line(
    out: &mut dyn Write,
    text: &mut Vec<u8>,
    run: &Run,
    rec: &Recording,
    item: &Item,
    never: &AtomicBool,
) -> Result<()> {
    text.clear();
    serde_json::to_writer(&mut *text, &line(run, rec, item, never)?)?;
    text.push(b'\n');
    out.write_all(text)?;
    Ok(())
}

#[derive(Serialize)]
struct Line<'a> {
    citation: String,
    analysis: &'a str,
    kind: &'a str,
    start: i64,
    end: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    cut: Option<&'static str>,
    /// Why it closed incomplete; None when it closed complete.
    incomplete: Option<&'a str>,
    parent: Option<String>,
    label: String,
    fields: Fields<'a>,
    links: Vec<Link<'a>>,
    paint: Vec<Paint<'a>>,
    measure: Option<MeasureLine<'a>>,
}

/// An item's fields as a map by name, in the order they were set.
struct Fields<'a>(Vec<(&'a str, FieldLine<'a>)>);

impl Serialize for Fields<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(self.0.len()))?;
        for (name, f) in &self.0 {
            m.serialize_entry(name, f)?;
        }
        m.end()
    }
}

#[derive(Serialize)]
struct FieldLine<'a> {
    /// As a label writes it; a bool as itself; None for a part with no value or one not known.
    value: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    unknown: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    needs: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    start: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    end: Option<i64>,
}

#[derive(Serialize)]
struct Link<'a> {
    role: &'a str,
    to: String,
}

#[derive(Serialize)]
struct Paint<'a> {
    role: &'a str,
    start: i64,
    end: i64,
}

#[derive(Serialize)]
struct MeasureLine<'a> {
    channel: &'a str,
    what: &'static str,
    value: Option<String>,
    note: Option<String>,
    /// The line an inset's foot shows: the channel, the value and the note; empty where the
    /// span says nothing.
    text: String,
}

/// `item` of analysis `run` as one line of JSON. Times are axis ticks.
fn line<'a>(run: &'a Run, rec: &Recording, item: &Item, cancel: &AtomicBool) -> Result<Line<'a>> {
    let schema = &run.schema;
    let kind = schema.kind(item.id.kind).context("an item of no kind")?;
    let axis = |t: Tick| run.map.axis_saturating(t);
    let named = |list: &'a [escapement_tickwave_decode::Name], k: u16| {
        list.get(usize::from(k)).map_or("?", |n| n.as_ref())
    };
    let mut fields = Vec::with_capacity(item.fields.len());
    let mut paint = vec![];
    for f in &item.fields {
        let decl = kind.fields.get(usize::from(f.field.0));
        let name = decl.map_or("?", |d| d.name.as_ref());
        let (value, unknown, needs) = match &f.value {
            Value::Phase => (serde_json::Value::Null, None, None),
            Value::Bool(b) => (serde_json::Value::Bool(*b), None, None),
            Value::Unknown { reason, needs } => (
                serde_json::Value::Null,
                Some(named(&schema.reasons, reason.0)),
                needs.map(|n| named(&schema.needs, n.0)),
            ),
            v => (
                serde_json::Value::String(schema.value_text(item.id.kind, f.field, v)),
                None,
                None,
            ),
        };
        if let (Some(s), Some(d)) = (f.span, f.driver)
            && s.start < s.end
        {
            paint.push(Paint {
                role: named(&schema.roles, d.0),
                start: axis(s.start),
                end: axis(s.end),
            });
        }
        fields.push((
            name,
            FieldLine {
                value,
                unknown,
                needs,
                start: f.span.map(|s| axis(s.start)),
                end: f.span.map(|s| axis(s.end)),
            },
        ));
    }
    // Who drives the line, a stretch a role, adjacent stretches of one role joined.
    paint.sort_by_key(|p| (p.start, p.end));
    paint.dedup_by(|next, prev| {
        let joined = prev.role == next.role && prev.end == next.start;
        if joined {
            prev.end = next.end;
        }
        joined
    });
    let links = (item.links.iter())
        .map(|(l, to)| {
            let role = kind.links.get(usize::from(l.0)).map_or("?", |d| &d.role);
            let to = match to {
                Ref::Own(id) => citation(&run.name, schema, id),
                Ref::Upstream(id) => match &run.upstream {
                    Some((name, up)) => citation(name, up, id),
                    None => citation("?", schema, id),
                },
                _ => "?".into(),
            };
            Link { role, to }
        })
        .collect();
    let measure = match run.measures.get(usize::from(item.id.kind.0)) {
        Some(Some((what, channel, name))) => {
            let span = escapement_tickwave_decode::Span {
                start: item.start,
                end: item.end.unwrap_or(item.start),
            };
            let r = recipe::reading(rec, *channel, &run.map, span, *what, cancel)?;
            let text = r
                .as_ref()
                .map_or_else(String::new, |r| format!("{name} {} {}", r.value, r.note));
            Some(MeasureLine {
                channel: name,
                what: what.name(),
                value: r.as_ref().map(|r| r.value.clone()),
                note: r.map(|r| r.note),
                text,
            })
        }
        _ => None,
    };
    Ok(Line {
        citation: citation(&run.name, schema, &item.id),
        analysis: &run.name,
        kind: &kind.name,
        start: axis(item.start),
        end: axis(item.end.unwrap_or(item.start)),
        cut: item.cut.map(|c| c.code()),
        incomplete: match item.status {
            Some(Status::Incomplete(c)) => Some(named(&schema.causes, c.0)),
            _ => None,
        },
        parent: item.parent.map(|p| citation(&run.name, schema, &p)),
        label: schema.heading_with(item, &|id| run.closed.get(id)),
        fields: Fields(fields),
        links,
        paint,
        measure,
    })
}

mod fold;
mod list;
#[cfg(test)]
mod stops;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use escapement_tickwave_decode::recipe::Entry;
    use escapement_tickwave_decode::{
        Bound, Cut, Definition, Factory, FieldId, FieldType, Id, KindDecl, KindId, Label, LinkDecl,
        LinkId, LinkTo, Notation, Out, Refusal, State, Stop, Val, Wire, WireDecoder, field, name,
    };
    use escapement_tickwave_format::header::{
        Declaration, DeclaredChannel, DeclaredKind, Kept, Shaping, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_format::model::Ratio;
    use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

    /// The recording at `path`, for `decode`.
    pub(crate) fn opened(path: &Path) -> Arc<Recording> {
        let (file, ..) = crate::input::open(path).unwrap();
        open(path, file).unwrap()
    }

    /// What a test's decoder makes of its line's every hundredth tick, whatever the line does.
    pub(crate) trait Hundreds: Send + Sync + 'static {
        type Keeps: State + Default;
        fn definition() -> Definition;
        fn at(keeps: &mut Self::Keeps, t: Tick, out: &mut Out<'_>);
    }

    /// The decoder of an `H`.
    pub(crate) struct Every<H>(std::marker::PhantomData<H>);

    impl<H: Hundreds> WireDecoder for Every<H> {
        /// The next of them, and what `H` keeps.
        type State = (Tick, H::Keeps);
        type Frame<'a> = ();

        fn definition() -> Definition {
            H::definition()
        }

        fn bind(_: &Bound) -> Result<Self, Refusal> {
            Ok(Self(std::marker::PhantomData))
        }

        fn start(&self, from: Option<Tick>) -> Self::State {
            let next = from.unwrap_or(0).max(0) as u64;
            (next.next_multiple_of(100) as Tick, H::Keeps::default())
        }

        fn begin(&self, (next, _): &mut Self::State, at: Tick, _: &mut Out<'_>) {
            *next = (at.max(*next) as u64).next_multiple_of(100) as Tick;
        }

        fn read(&self, (next, _): &Self::State, wire: &mut Wire<'_>) -> Result<(), Stop> {
            wire.level_at(0, *next).map(drop)
        }

        fn take(&self, (next, keeps): &mut Self::State, (): (), out: &mut Out<'_>) {
            H::at(keeps, *next, out);
            *next += 100;
        }

        fn cut(&self, _: &mut Self::State, _: Cut, _: &mut Out<'_>) {}
    }

    /// `H`'s decoder in a registry, `label` its track's name.
    pub(crate) fn entry<H: Hundreds>(label: &str) -> Entry {
        Entry::new(label, Factory::frames::<Every<H>>())
    }

    /// One item from tick 1010 to 3000: it starts before `--to` and stays open long after what has
    /// been read has passed that.
    struct Late;

    const ITEM: Id = Id::new(KindId(0), 1010);

    impl Hundreds for Late {
        type Keeps = ();

        fn definition() -> Definition {
            let schema = Schema::new(vec![KindDecl::new("span")]);
            Definition::new("late", 1, schema).with_ports(["line"])
        }

        fn at((): &mut (), t: Tick, out: &mut Out<'_>) {
            match t {
                1000 => drop(out.item(ITEM.kind, ITEM.anchor)),
                3000 => drop(out.again(ITEM).close(t)),
                _ => {}
            }
        }
    }

    fn registry() -> Registry {
        Registry {
            decoders: vec![entry::<Late>("Late")],
            presets: vec![],
        }
    }

    /// A recording of a channel `line` with no edges, its source's tick 0 at axis tick `origin`
    /// and its data from the axis's tick 0 or its source's, whichever is later, for 5,000 ticks.
    /// Beside it, a channel of a source that starts at the axis's tick 0.
    pub(crate) fn recording(path: &Path, origin: i64) {
        recording_of(path, origin, []);
    }

    /// `recording`, with `line` changing every other tick from its 201st, or from its data's first:
    /// the host reads some 500 ticks of it a step, to the 713th first.
    pub(crate) fn ticking(path: &Path, origin: i64) {
        recording_of(path, origin, ((-origin).max(200) + 1..5000).step_by(2));
    }

    fn recording_of(path: &Path, origin: i64, edges: impl IntoIterator<Item = i64>) {
        let timebase = Ratio::integer(1_000_000).unwrap();
        let from = (-origin).max(0);
        let length = origin + from + 5000;
        // A recording of several sources states each channel's kept span.
        let channel = |name: &str, source: u32, kept: Kept| {
            DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
                .with_source(source)
                .with_shaping(Shaping::default().with_kept(Some(kept)))
        };
        let source = |origin| {
            let mut s = SourceHeader::new(SourceFormat::Other("t".into()), timebase);
            s.origin = origin;
            s
        };
        let line = Kept {
            from,
            to: from + 5000,
        };
        let other = Kept {
            from: 0,
            to: length,
        };
        let d = Declaration::new(
            timebase,
            vec![channel("line", 1, line), channel("other", 0, other)],
            vec![source(0), source(origin)],
        )
        .with_overview_shift(6);
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        let mut bytes = w.take_output();
        for t in edges {
            w.edge(0, t).unwrap();
        }
        bytes.extend(w.take_output());
        let finished = w.finish(length, &[line.to, length], Finish::default());
        bytes.extend(&finished.unwrap().tail);
        std::fs::write(path, bytes).unwrap();
    }

    fn recipe(text: &str) -> Recipe {
        Recipe::parse(text).unwrap()
    }

    const RECIPE: &str = r#"
[[decode]]
id = "late"
decoder = "late"
version = 1
inputs = { line = "line" }
"#;

    /// The item spans 1010 to 3000 of its timeline: on the axis, `origin` later.
    #[test]
    fn the_pass_runs_on_until_what_started_before_the_span_ends_has_closed() {
        let dir = tempfile::tempdir().unwrap();
        for origin in [0, 1000, -1000] {
            let path = dir.path().join(format!("line{origin}.tickwave"));
            ticking(&path, origin);
            let lines = |from: i64, to: i64| {
                let a = Asked {
                    from: Some(from.to_string()),
                    to: Some(to.to_string()),
                    json: true,
                    ..Asked::default()
                };
                let mut out = vec![];
                let rec = opened(&path);
                decode(&registry(), &path, rec, recipe(RECIPE), &a, &mut out).unwrap();
                String::from_utf8(out).unwrap()
            };
            let (start, end) = (origin + 1010, origin + 3000);
            let got = lines(0, start + 100);
            let item: serde_json::Value = serde_json::from_str(got.trim()).unwrap();
            assert_eq!(
                item["citation"], "late/span/1010",
                "the anchor is the timeline's"
            );
            assert_eq!(
                (&item["start"], &item["end"]),
                (&start.into(), &end.into()),
                "the span is the axis's"
            );
            assert_eq!(lines(0, start + 1), got, "it starts at {start}");
            assert_eq!(lines(0, start), "");
            assert_eq!(lines(end - 1, end + 1000), got);
            assert_eq!(lines(end, end + 1000), "", "it ends at {end}");
        }
    }

    /// A group from 100 to 1000 with its count, and two members of it that close well before it
    /// does, at 300 and 500.
    pub(crate) struct Groups;

    const GROUP: Id = Id::new(KindId(0), 100);

    impl Hundreds for Groups {
        type Keeps = ();

        fn definition() -> Definition {
            let count = FieldId(0);
            let schema = Schema::new(vec![
                KindDecl::new("group")
                    .with_fields(vec![
                        field("count", FieldType::Word { bits: 64 }).in_notation(Notation::Grouped),
                    ])
                    .with_labels(vec![Label::default().field(count).text(" members")]),
                KindDecl::new("member")
                    .with_links(vec![LinkDecl::new(
                        "group",
                        vec![LinkTo::Own(name("group"))],
                    )])
                    .with_labels(vec![
                        Label::default()
                            .text("a member of ")
                            .linked(LinkId(0), count),
                        Label::default().text("a member"),
                    ])
                    .with_measure(Measure::Duration, "line"),
            ])
            .with_open_at_most(2);
            Definition::new("groups", 1, schema).with_ports(["line"])
        }

        fn at((): &mut (), t: Tick, out: &mut Out<'_>) {
            match t {
                100 => drop(out.item(GROUP.kind, t)),
                200 | 400 => {
                    let mut member = out.item(KindId(1), t);
                    member.link(LinkId(0), Ref::Own(GROUP));
                    member.close(t + 100);
                }
                1000 => {
                    let mut group = out.again(GROUP);
                    group.set(FieldId(0), Val::Word(2));
                    group.close(t);
                }
                _ => {}
            }
        }
    }

    pub(crate) fn groups_registry() -> Registry {
        Registry {
            decoders: vec![entry::<Groups>("Groups")],
            presets: vec![],
        }
    }

    pub(crate) const GROUPS: &str = r#"
[[decode]]
id = "groups"
decoder = "groups"
version = 1
inputs = { line = "line" }
"#;

    /// A label that reads a linked item is whole in every line, which come out in the order the
    /// items close.
    #[test]
    fn an_item_whose_label_reads_a_linked_item_is_headed_with_it_in_close_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("line.tickwave");
        recording(&path, 0);
        let lines = |kinds: Option<&str>| {
            let a = Asked {
                json: true,
                kinds: kinds.into_iter().map(str::to_owned).collect(),
                ..Asked::default()
            };
            let mut out = vec![];
            let rec = opened(&path);
            decode(&groups_registry(), &path, rec, recipe(GROUPS), &a, &mut out).unwrap();
            (String::from_utf8(out).unwrap().lines())
                .map(|l| {
                    let v: serde_json::Value = serde_json::from_str(l).unwrap();
                    let text = |k: &str| v[k].as_str().unwrap().to_owned();
                    (text("citation"), text("label"))
                })
                .collect::<Vec<_>>()
        };
        let pair = |c: &str, l: &str| (c.to_owned(), l.to_owned());
        let members = [
            pair("groups/member/200", "a member of 2"),
            pair("groups/member/400", "a member of 2"),
        ];
        let mut all = members.to_vec();
        all.push(pair("groups/group/100", "2 members"));
        assert_eq!(
            lines(None),
            all,
            "the members before the group, which closes last"
        );
        assert_eq!(
            lines(Some("groups/member")),
            members,
            "and for a group not written out"
        );
    }
}
