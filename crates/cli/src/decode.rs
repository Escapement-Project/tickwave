//! `tickwave decode`: a recipe's analyses run over a recording from its start, each item written
//! out as it closes.

use std::io::{IsTerminal, Write};
use std::path::Path;
use std::sync::{Arc, atomic::AtomicBool};

use anyhow::{Context, Result, anyhow, bail};
use escapement_tickwave_decode::recipe::{self, Recipe, Registry, Stop};
use escapement_tickwave_decode::{HostOptions, Item, Ref, Status, Tick, Value, citation};
use escapement_tickwave_format::times::{Time, ticks};
use escapement_tickwave_present::pass::{self, Asking, Closed, Faults, Left, Pass, Run, Wanted};
use escapement_tickwave_view::readouts::format_count;
use escapement_tickwave_view::{Cache, Recording};
use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use tracing::{info_span, warn};
use tracing_indicatif::span_ext::IndicatifSpanExt;

use crate::decoders::{Made, reads};
use crate::input::Data;
use crate::record::Tables;
use crate::recording::is_recording;
use crate::sidecar::found;
use crate::window::some_in;
use crate::words::{complain, seconds_at, there_are};
use crate::{DecodeArgs, record};

/// What the decoded blocks may hold, in bytes, as a view's cache.
const CACHE: usize = 64 << 20;
/// Host steps between moves of the progress bar.
const STEPS_A_BAR: u64 = 4096;

/// Which items to write out.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    /// Kinds, each `<kind>` of any analysis, `<analysis>/<kind>`, `<analysis>/*` or `*`; every kind
    /// where empty.
    pub kinds: Vec<String>,
    /// Items that meet [from, to), times on the recording's axis: whole ticks, or decimals with a
    /// unit.
    pub from: Option<String>,
    pub to: Option<String>,
    /// One JSON object a line for each item, rather than counts.
    pub json: bool,
    /// A line for each item or line of text, in the order of time, rather than counts.
    pub list: bool,
    /// How long after all before it had ended each of those lines starts.
    pub gaps: bool,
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
        gaps,
        record,
        output,
        check,
        full,
    } = args;
    let registry = modules.registry()?;
    let asked_for = recipe.is_some() || !decoders.is_empty();
    // Of a raw capture, one beside it is of the recording made from it.
    let own = || {
        is_recording(&recording)
            .then(|| found(&recording))
            .flatten()
    };
    let sidecar = sidecar.or_else(|| if asked_for { None } else { own() });
    let tables = match (&recipe, &sidecar) {
        (Some(r), _) => Tables::Recipe(r),
        (None, Some(s)) => Tables::Sidecar(s),
        (None, None) if !decoders.is_empty() => Tables::Given(&registry, &decoders),
        (None, None) => Tables::Bundled,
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
    let (file, mut given) = opened(&recording, tables)?;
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
        gaps,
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

/// The recording at `path`, and the recipe `tables` gives for it. Of a capture, only the channels that a
/// recipe or a -d reads are converted.
fn opened(path: &Path, tables: Tables<'_>) -> Result<(Data, Recipe)> {
    let mut made = None;
    let (mut file, _, footer, _) = crate::input::open_some(path, &mut |channels| {
        Ok(match tables {
            Tables::Recipe(r) => Some(reads(&record::recipe_at(r)?)),
            Tables::Given(registry, given) => {
                let made = made.insert(Made::over(registry, channels, given)?);
                Some(made.reads())
            }
            Tables::Sidecar(_) | Tables::Bundled => None,
        })
    })?;
    let recipe = match made {
        Some(made) => made.said(),
        None => record::recipe_of(path, &mut file, &footer, tables)?,
    };
    Ok((file, recipe))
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

/// A line of `--json` that is no item's, told by its one key.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum FaultLine<'a> {
    Stopped(&'a Stop),
    LeftOpen {
        analysis: &'a str,
        count: u64,
        items: Vec<LeftLine<'a>>,
    },
}

#[derive(Serialize)]
struct LeftLine<'a> {
    citation: &'a str,
    at: i64,
}

impl<'a> FaultLine<'a> {
    fn left(left: &'a Left) -> Self {
        let items = left.items.iter().map(|i| LeftLine {
            citation: &i.citation,
            at: i.at,
        });
        Self::LeftOpen {
            analysis: &left.analysis,
            count: left.count,
            items: items.collect(),
        }
    }
}

/// Says each of `faults`, of the recording at `path`. Fails where a decoder stopped.
fn say(faults: &Faults, path: &Path) -> Result<()> {
    for left in &faults.left {
        warn!("{}: {left}", path.display());
    }
    for doubt in &faults.doubts {
        warn!("{}: {doubt}", path.display());
    }
    for stop in &faults.stops {
        complain(format_args!("{}: {stop}", path.display()));
    }
    match faults.stops.len() {
        0 => Ok(()),
        1 => bail!("1 decoder stopped"),
        n => bail!("{n} decoders stopped"),
    }
}

/// `pass::run` under a bar that says `what` it does.
fn run_pass(
    what: &'static str,
    registry: &Registry,
    rec: &Arc<Recording>,
    recipe: &Recipe,
    asking: &Asking<'_>,
    mode: Pass,
    each: &mut dyn FnMut(&Run, &Item) -> Result<()>,
) -> Result<(Vec<Run>, Faults)> {
    let bar = bar(what, rec);
    let _entered = bar.enter();
    let length = rec.length().max(1);
    let mut reached = |at: i64| {
        bar.pb_set_position(at.clamp(0, length) as u64);
        Ok(())
    };
    pass::run(registry, rec, recipe, asking, mode, each, &mut reached)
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
    recipe: Recipe,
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
    let option = match (from, to) {
        (Some(_), Some(_)) => "--from and --to",
        (None, _) => "--to",
        _ => "--from",
    };
    let (span, length) = (from.unwrap_or(0)..to.unwrap_or(i64::MAX), rec.length());
    some_in(option, span, length, || {
        seconds_at(length, rec.timebase(), rec.sources())
    })?;
    let wanted = wanted(registry, &recipe, &asked.kinds)?;
    let recipe = pass::needed(&recipe, &wanted);
    let asking = Asking {
        from,
        to,
        wanted: &wanted,
    };
    let closed = if (asked.json || asked.list) && pass::reads_links(registry, &recipe, &wanted) {
        let (what, mode) = ("linked items", Pass::Linked);
        let each = &mut |_: &Run, _: &Item| Ok(());
        let (runs, _) = run_pass(what, registry, &rec, &recipe, &asking, mode, each)?;
        runs.into_iter().map(|r| (r.name, r.closed)).collect()
    } else {
        Closed::new()
    };
    if asked.list {
        let (runs, faults) =
            list::write(registry, &rec, &recipe, &asking, &closed, asked.gaps, out)?;
        out.flush()?;
        write_counts(&runs, &mut std::io::stderr().lock())?;
        return say(&faults, path);
    }
    let never = AtomicBool::new(false);
    let mut text = vec![];
    let mut each = |run: &Run, item: &Item| match asked.json {
        true => write_line(out, &mut text, run, &rec, item, &never),
        false => Ok(()),
    };
    let (what, mode) = ("decode", Pass::Write(closed));
    let (runs, faults) = run_pass(what, registry, &rec, &recipe, &asking, mode, &mut each)?;
    if asked.json {
        let left = faults.left.iter().map(FaultLine::left);
        for line in left.chain(faults.stops.iter().map(FaultLine::Stopped)) {
            serde_json::to_writer(&mut *out, &line)?;
            out.write_all(b"\n")?;
        }
    } else {
        write_counts(&runs, out)?;
    }
    out.flush()?;
    say(&faults, path)
}

/// The kinds that `--kinds` names: `<analysis>/*` is every kind of one, and `*` what no `--kinds` is.
fn wanted(registry: &Registry, recipe: &Recipe, kinds: &[String]) -> Result<Wanted> {
    let mut there: Vec<String> = vec![];
    for a in &recipe.analyses {
        let schema = registry.find(&a.decoder, a.version);
        let kinds = schema.iter().flat_map(|e| &e.definition().schema.kinds);
        there.extend(kinds.map(|k| format!("{}/{}", a.id, k.name)));
    }
    let mut asked = vec![];
    for kind in kinds.iter().filter(|k| *k != "*") {
        let of = kind.strip_suffix('*').filter(|of| of.ends_with('/'));
        let every = there
            .iter()
            .filter(|k| of.is_some_and(|of| k.starts_with(of)));
        let before = asked.len();
        asked.extend(every.cloned());
        if asked.len() == before {
            asked.push(kind.clone());
        }
    }
    let wanted = pass::wanted_kinds(registry, recipe, &asked);
    let mut wanted = wanted.map_err(|kind| no_kind(&kind, &there))?;
    if kinds.iter().any(|k| k == "*") {
        wanted = (recipe.analyses.iter())
            .map(|a| (a.id.clone(), vec![]))
            .collect();
    }
    Ok(wanted)
}

/// Why `kind` is refused, where the kinds are those of `there`.
fn no_kind(kind: &str, there: &[String]) -> anyhow::Error {
    // A name without its analysis is held against the kinds' own.
    let alike = |of: &str| match (kind.contains('/'), of.split_once('/')) {
        (false, Some((_, own))) => strsim::jaro_winkler(kind, own),
        _ => strsim::jaro_winkler(kind, of),
    };
    let mut near: Vec<&str> = there.iter().map(String::as_str).collect();
    near.sort_by(|a, b| alike(b).total_cmp(&alike(a)));
    let near = there_are(&near);
    anyhow!(
        "--kinds {kind}: no analysis of the recipe has that kind. Those there are, the nearest \
         first: {near}"
    )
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
        LinkId, LinkTo, Measure, Notation, Out, Refusal, Schema, State, Stop, Val, Wire,
        WireDecoder, field, name,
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
