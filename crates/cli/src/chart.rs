//! `tickwave chart`: the `tickwave-chart/1` files a recipe, `tickwave-chart-recipe/1`, describes,
//! each point a sidecar annotation of a recording the recipe names (CHARTS.md, "Charts from
//! recordings").

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, anyhow, bail};
use escapement_tickwave_decode::recipe::{self, Registry};
use escapement_tickwave_decode::{Decimal, Measure, Span};
use escapement_tickwave_format::annotations::{Annotation, Citation, MeasureKind};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::readouts::{MINUS, NBSP, prefixed_units};
use escapement_tickwave_view::{Cache, ChannelKind, Recording};
use percent_encoding::utf8_percent_encode;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::words::complain;
use crate::{Exit, check, record};

mod refused;

const FORMAT: &str = "tickwave-chart-recipe/1";
const CHART_FORMAT: &str = "tickwave-chart/1";

/// tickwave-chart/1's series keys, in the order a chart file writes them. A test holds
/// web/src/chart/data.ts's `SERIES_KEYS` to this list through testdata/charts/keys.json.
const SERIES_KEYS: [&str; 10] = [
    "id", "name", "short", "colour", "pattern", "marker", "capture", "hidden", "fails", "points",
];
/// The series keys that name it, on their own line in a chart file, before those of its look.
const NAMING: usize = 3;
/// What the decoded blocks may hold, in bytes, as check's.
const CACHE: usize = 64 << 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    format: String,
    source: Option<String>,
    reference: Option<String>,
    x: XAxis,
    pick: Pick,
    #[serde(default)]
    chart: Vec<Chart>,
    /// Read key by key, against `SERIES_KEYS`.
    #[serde(default)]
    series: Vec<toml::Table>,
    #[serde(default)]
    limits: Vec<Limit>,
}

/// tickwave-chart/1's x keys but `values`, which the series' figures give, and the figure.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct XAxis {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<String>,
    #[serde(skip_deserializing)]
    values: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<String>,
    #[serde(skip_serializing)]
    key: Option<String>,
    #[serde(default, skip_serializing)]
    measure: bool,
}

/// tickwave-chart/1's y keys, and the figure.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct YAxis {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<String>,
    #[serde(skip_serializing)]
    key: Option<String>,
    #[serde(default, skip_serializing)]
    measure: bool,
}

/// Which annotations are points: the aliases of `analysis`'s items of `kind`, or without
/// `analysis`, the hand-written annotations of that kind.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pick {
    analysis: Option<String>,
    kind: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chart {
    file: String,
    y: YAxis,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Limit {
    x: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    series: Option<String>,
    label: String,
}

/// What the recipe says of a point, which a recording can't.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Judgement {
    #[serde(default)]
    failed: bool,
    partial: Option<Partial>,
    verdict: Option<String>,
    note: Option<String>,
    #[serde(default)]
    ring: bool,
    range: Option<[String; 2]>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Partial {
    failed: u64,
    of: u64,
    value: String,
}

/// A `[[series]]` table, read.
struct Series {
    id: String,
    /// The tickwave-chart/1 keys it gives but `points`, in `SERIES_KEYS` order.
    keys: Vec<(&'static str, serde_json::Value)>,
    /// Relative to the recipe, as written.
    recording: String,
    annotations: String,
    /// Each judgement, with its key as written and the number it writes.
    points: Vec<(String, Decimal, Judgement)>,
}

/// Where an axis' figure comes from.
#[derive(Clone, Copy)]
enum Of<'a> {
    Key(&'a str),
    Measure,
}

impl Of<'_> {
    fn given<'a>(key: &'a Option<String>, measure: bool) -> Option<Of<'a>> {
        match (key, measure) {
            (Some(k), false) => Some(Of::Key(k)),
            (None, true) => Some(Of::Measure),
            _ => None,
        }
    }
}

/// A figure in its axis' unit: its decimal as written, and the number that is.
struct Figure {
    text: String,
    number: Decimal,
}

/// A series' recording, and the annotations it picks.
struct Picked {
    recording_url: String,
    sidecar_url: String,
    /// Where an axis reads a measure.
    view: Option<Recording>,
    annotations: Vec<Annotation>,
    /// The broken decode records found, each printed.
    broken: usize,
}

/// Writes the chart files `recipe` describes, beside it; or with `check`, writes nothing and
/// compares each with what it would write, failing with `record::STALE_EXIT` where any is stale or
/// missing.
pub fn run(registry: &Registry, recipe: &Path, check: bool) -> Result<()> {
    let charts = charts(registry, recipe)?;
    if !check {
        for (path, text) in &charts {
            crate::output::check(path, [recipe])?;
            crate::output::write_atomically(path, |f| {
                f.write_all(text.as_bytes())
                    .with_context(|| format!("writing {}", path.display()))
            })?;
            info!("wrote {}", path.display());
        }
        return Ok(());
    }
    let mut stale = 0;
    for (path, text) in &charts {
        match fs::read(path) {
            Ok(bytes) if bytes == text.as_bytes() => {}
            Ok(_) => {
                complain(format_args!("{}: stale", path.display()));
                stale += 1;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                complain(format_args!("{}: missing", path.display()));
                stale += 1;
            }
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }
    if stale == 0 {
        info!("{}: every chart file is current", recipe.display());
        return Ok(());
    }
    complain(format_args!(
        "{stale} of {} chart files stale or missing: `tickwave chart {}` writes them",
        charts.len(),
        recipe.display()
    ));
    Err(Exit(record::STALE_EXIT).into())
}

/// Each chart file `recipe_path` describes, and its text, none of which a page refuses.
fn charts(registry: &Registry, recipe_path: &Path) -> Result<Vec<(PathBuf, String)>> {
    let (recipe, series) = read(recipe_path)?;
    let dir = recipe_path.parent().unwrap_or(Path::new(""));
    let measures = recipe.x.measure || recipe.chart.iter().any(|c| c.y.measure);
    let picked = (series.iter())
        .map(|s| pick(registry, dir, s, &recipe.pick, measures))
        .collect::<Result<Vec<_>>>()?;
    let mut problems = vec![];
    for (s, p) in series.iter().zip(&picked) {
        if p.annotations.is_empty() {
            problems.push(format!(
                "series {:?}: {} has no annotation {}",
                s.id,
                s.annotations,
                match &recipe.pick.analysis {
                    Some(a) => format!("whose ref names an item {a}/{}", recipe.pick.kind),
                    None => format!("of kind {:?}", recipe.pick.kind),
                }
            ));
        }
    }
    let (at, values) = placed(&recipe.x, &series, &picked, &mut problems);
    let limits: Vec<Limit> = (recipe.limits.iter().enumerate())
        .filter_map(|(n, l)| {
            let number = Decimal::parse(&l.x)?;
            let Some((_, x)) = values.iter().find(|(v, _)| *v == number) else {
                problems.push(format!(
                    "limits[{n}].x: {:?} is not one of the x values",
                    l.x
                ));
                return None;
            };
            Some(Limit {
                x: x.clone(),
                series: l.series.clone(),
                label: l.label.clone(),
            })
        })
        .collect();
    let x = XAxis {
        values: values.iter().map(|(_, x)| x.clone()).collect(),
        ..recipe.x
    };
    let mut out = vec![];
    for c in &recipe.chart {
        let mut texts = vec![];
        for ((s, p), mine) in series.iter().zip(&picked).zip(&at) {
            let mut points = vec![];
            for (number, _) in &values {
                points.push(match mine.get(number) {
                    Some(&k) => Some(point(c, s, p, k, *number, &mut problems)?),
                    None => None,
                });
            }
            texts.push(series_text(&s.keys, &points));
        }
        let head = Head {
            source: recipe.source.as_deref(),
            x: &x,
            y: &c.y,
            reference: recipe.reference.as_deref(),
        };
        out.push((dir.join(&c.file), chart_text(&head, &texts, &limits)?));
    }
    if problems.is_empty() {
        let refused = (out.iter())
            .map(|(_, text)| Ok(refused::refused(&serde_json::from_str(text)?)))
            .collect::<Result<Vec<_>>>()?;
        // What every chart has wrong is the recipe's, said once; the rest names its chart.
        for (n, mine) in refused.iter().enumerate() {
            for problem in mine {
                if !refused.iter().all(|r| r.contains(problem)) {
                    problems.push(format!("chart[{n}]: {problem}"));
                } else if n == 0 {
                    problems.push(problem.clone());
                }
            }
        }
    }
    reported(recipe_path, problems, picked.iter().map(|p| p.broken).sum())?;
    Ok(out)
}

/// The recipe at `path`, and its series read; or a failure, with every problem printed.
fn read(path: &Path) -> Result<(Recipe, Vec<Series>)> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut recipe: Recipe =
        toml::from_str(&text).map_err(|e| anyhow!("{}: {e}", path.display()))?;
    let mut problems = vec![];
    if recipe.format != FORMAT {
        problems.push(format!("format {:?}, not {FORMAT:?}", recipe.format));
    }
    if Of::given(&recipe.x.key, recipe.x.measure).is_none() {
        problems.push("x: give key or measure = true, exactly one".into());
    }
    if recipe.chart.is_empty() {
        problems.push("no [[chart]]: each writes a chart file".into());
    }
    let mut files = HashSet::new();
    for (n, c) in recipe.chart.iter().enumerate() {
        if Of::given(&c.y.key, c.y.measure).is_none() {
            problems.push(format!(
                "chart[{n}].y: give key or measure = true, exactly one"
            ));
        }
        if c.file.contains(['/', '\\']) || !c.file.ends_with(".chart.json") {
            problems.push(format!(
                "chart[{n}].file: {:?} is not a file name ending in .chart.json, beside the recipe",
                c.file
            ));
        } else if !files.insert(&c.file) {
            problems.push(format!("chart[{n}].file: {:?} is written twice", c.file));
        }
    }
    if recipe.series.is_empty() {
        problems.push("no [[series]]".into());
    }
    // From the tables, so a series with a problem of its own still has its id.
    let mut ids = HashSet::new();
    for id in (recipe.series.iter()).filter_map(|t| t.get("id")?.as_str()) {
        if !ids.insert(id.to_owned()) {
            problems.push(format!("series {id:?}: the id is used twice"));
        }
    }
    let series: Vec<Series> = (std::mem::take(&mut recipe.series).into_iter().enumerate())
        .filter_map(|(n, table)| read_series(n, table, &mut problems))
        .collect();
    for (n, l) in recipe.limits.iter().enumerate() {
        if let Some(s) = &l.series
            && !ids.contains(s.as_str())
        {
            problems.push(format!("limits[{n}].series: no series {s:?}"));
        }
        if Decimal::parse(&l.x).is_none() {
            problems.push(format!("limits[{n}].x: {:?} is not a decimal", l.x));
        }
    }
    reported(path, problems, 0)?;
    Ok((recipe, series))
}

/// A series' points, by the number their x figure writes: each its annotation's index in
/// `Picked::annotations`.
type Placed = HashMap<Decimal, usize>;

/// Each series' points placed, and every x by its number and as written, ascending. Each problem
/// goes to `problems`: a picked annotation without the x figure, two at one x in a series, one
/// number written two ways, and a `points` key at no x of its series.
fn placed(
    x: &XAxis,
    series: &[Series],
    picked: &[Picked],
    problems: &mut Vec<String>,
) -> (Vec<Placed>, Vec<(Decimal, String)>) {
    let of = Of::given(&x.key, x.measure).expect("read checks it");
    let mut at = vec![];
    // Each x by its number: as the first series to give it wrote it, and that series.
    let mut xs: BTreeMap<Decimal, (String, &str)> = BTreeMap::new();
    for (s, p) in series.iter().zip(picked) {
        let mut mine: HashMap<Decimal, (String, usize)> = HashMap::new();
        for (k, a) in p.annotations.iter().enumerate() {
            let figure = figure_in(of, a, p.view.as_ref(), x.unit.as_deref())
                .and_then(|f| f.ok_or_else(|| format!("no {}", what(of))));
            let figure = match figure {
                Ok(figure) => figure,
                Err(why) => {
                    problems.push(format!(
                        "series {:?}: {}: annotation {:?}: x: {why}",
                        s.id, s.recording, a.id
                    ));
                    continue;
                }
            };
            if let Some((other, j)) = mine.get(&figure.number) {
                problems.push(format!(
                    "series {:?}: {}: annotations {:?} and {:?} are both at x {}",
                    s.id,
                    s.recording,
                    p.annotations[*j].id,
                    a.id,
                    spellings(other, &figure.text)
                ));
                continue;
            }
            match xs.get(&figure.number) {
                Some((text, by)) if *text != figure.text => problems.push(format!(
                    "series {by:?} and {:?} write x {}: one number written two ways",
                    s.id,
                    spellings(text, &figure.text)
                )),
                Some(_) => {}
                None => {
                    xs.insert(figure.number, (figure.text.clone(), &s.id));
                }
            }
            mine.insert(figure.number, (figure.text, k));
        }
        let mut keys: HashMap<Decimal, &str> = HashMap::new();
        for (key, number, _) in &s.points {
            if let Some(other) = keys.insert(*number, key) {
                problems.push(format!(
                    "series {:?}: points.{other:?} and points.{key:?} are one number",
                    s.id
                ));
            }
            if !mine.contains_key(number) {
                problems.push(format!(
                    "series {:?}: points.{key:?}: no annotation it picks of {} is at x {key}",
                    s.id, s.recording
                ));
            }
        }
        at.push(mine.into_iter().map(|(n, (_, k))| (n, k)).collect());
    }
    let values = xs.into_iter().map(|(n, (x, _))| (n, x)).collect();
    (at, values)
}

/// Series `s`'s point at the x `number` in chart `c`, as `spaced` writes it: its annotation,
/// `p.annotations[k]`, as evidence, its y figure, and the recipe's judgement there. A y figure
/// that doesn't read in the axis' unit goes to `problems`.
fn point(
    c: &Chart,
    s: &Series,
    p: &Picked,
    k: usize,
    number: Decimal,
    problems: &mut Vec<String>,
) -> Result<String> {
    let a = &p.annotations[k];
    let judged = (s.points.iter())
        .find(|(_, n, _)| *n == number)
        .map(|(_, _, j)| j);
    let value = match judged {
        Some(j) if j.failed || j.partial.is_some() => None,
        _ => {
            let of = Of::given(&c.y.key, c.y.measure).expect("read checks it");
            figure_in(of, a, p.view.as_ref(), c.y.unit.as_deref()).unwrap_or_else(|why| {
                problems.push(format!(
                    "series {:?}: {}: annotation {:?}: y of {}: {why}",
                    s.id, s.recording, a.id, c.file
                ));
                None
            })
        }
    };
    spaced(&Point {
        value: value.as_ref().map(|f| f.text.as_str()),
        verdict: judged.and_then(|j| j.verdict.as_deref()),
        failed: judged.is_some_and(|j| j.failed),
        partial: judged.and_then(|j| j.partial.as_ref()),
        range: judged.and_then(|j| j.range.as_ref()),
        ring: judged.is_some_and(|j| j.ring),
        note: judged.and_then(|j| j.note.as_deref()),
        evidence: Evidence {
            recording: &p.recording_url,
            annotations: &p.sidecar_url,
            annotation: &a.id,
        },
    })
}

/// Fails with each of `problems` printed, where there is any, or where there are `broken` decode
/// records, printed already: with the status `annotations check` gives a broken record where
/// they're the only problems.
fn reported(recipe: &Path, problems: Vec<String>, broken: usize) -> Result<()> {
    for problem in &problems {
        complain(format_args!("{}: {problem}", recipe.display()));
    }
    match (problems.len(), broken) {
        (0, 0) => Ok(()),
        (0, _) => Err(Exit(check::BROKEN_RECORD_EXIT).into()),
        (n, b) if n + b == 1 => bail!("1 problem"),
        (n, b) => bail!("{} problems", n + b),
    }
}

/// `table`, the recipe's `[[series]]` table `n`, read; or None, each problem added to `problems`.
fn read_series(n: usize, table: toml::Table, problems: &mut Vec<String>) -> Option<Series> {
    let before = problems.len();
    let has_recording = table.contains_key("recording");
    let (mut recording, mut annotations, mut points) = (None, None, vec![]);
    // Each of `SERIES_KEYS` given, in its place there.
    let mut given: [Option<serde_json::Value>; SERIES_KEYS.len()] = Default::default();
    for (key, value) in table {
        let at = format!("series[{n}].{key}");
        let mut path = |value: toml::Value| match value.as_str() {
            Some(p) if relative(p) => Some(p.to_owned()),
            _ => {
                problems.push(format!("{at}: not a path relative to the recipe"));
                None
            }
        };
        match key.as_str() {
            "recording" => recording = path(value),
            "annotations" => annotations = path(value),
            "points" => {
                let toml::Value::Table(judged) = value else {
                    problems.push(format!("{at}: not a table of points by x"));
                    continue;
                };
                for (x, j) in judged {
                    let judgement = j.try_into::<Judgement>();
                    match (Decimal::parse(&x), judgement) {
                        (Some(number), Ok(j)) => points.push((x, number, j)),
                        (None, _) => problems.push(format!("{at}.{x:?}: not a decimal")),
                        (_, Err(e)) => problems.push(format!("{at}.{x:?}: {}", e.message())),
                    }
                }
            }
            _ => match SERIES_KEYS.iter().position(|k| *k == key) {
                Some(k) if !value.is_datetime() => match serde_json::to_value(&value) {
                    Ok(v) => given[k] = Some(v),
                    Err(e) => problems.push(format!("{at}: {e}")),
                },
                Some(_) => problems.push(format!("{at}: a date, which no chart key takes")),
                None => problems.push(format!("series[{n}]: unknown key {key:?}")),
            },
        }
    }
    let keys: Vec<_> = (SERIES_KEYS.into_iter().zip(given))
        .filter_map(|(k, v)| Some((k, v?)))
        .collect();
    let id = keys
        .iter()
        .find(|(k, _)| *k == "id")
        .map(|(_, v)| v.as_str());
    let id = match id {
        Some(Some(id)) => Some(id.to_owned()),
        Some(None) => {
            problems.push(format!("series[{n}].id: not a string"));
            None
        }
        None => {
            problems.push(format!("series[{n}]: no id"));
            None
        }
    };
    if recording.is_none() && !has_recording {
        problems.push(format!("series[{n}]: no recording"));
    }
    if problems.len() > before {
        return None;
    }
    let recording = recording?;
    Some(Series {
        id: id?,
        keys,
        annotations: annotations.unwrap_or_else(|| usual_sidecar(&recording)),
        recording,
        points,
    })
}

/// Whether `path` is relative: a recipe and what it names move together.
fn relative(path: &str) -> bool {
    !path.is_empty()
        && !Path::new(path)
            .components()
            .any(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
}

/// The sidecar beside `recording` by the usual name, `<stem>.annotations.toml`, as `tickwave open`
/// takes it.
fn usual_sidecar(recording: &str) -> String {
    let (dir, name) = match recording.rsplit_once('/') {
        Some((dir, name)) => (format!("{dir}/"), name),
        None => (String::new(), recording),
    };
    let stem = Path::new(name)
        .file_stem()
        .map_or_else(|| name.into(), |s| s.to_string_lossy());
    format!("{dir}{stem}.annotations.toml")
}

/// `path`, relative to the recipe, as a URL relative to a chart file beside it.
fn url(path: &str) -> String {
    (path.split('/'))
        .map(|segment| utf8_percent_encode(segment, crate::open::SEGMENT).to_string())
        .collect::<Vec<_>>()
        .join("/")
}

/// The annotations `s`'s recording's sidecar resolves, as `annotations check --decode` resolves
/// them, that `pick` picks; and with `measures`, the recording opened to read them.
fn pick(
    registry: &Registry,
    dir: &Path,
    s: &Series,
    pick: &Pick,
    measures: bool,
) -> Result<Picked> {
    let recording = dir.join(&s.recording);
    let sidecar = dir.join(&s.annotations);
    let (_, _, footer) = crate::recording::read_footer(&recording)?;
    let (checked, files) = crate::sidecar::load_sidecar(&footer.header, &recording, &sidecar)?;
    let (resolved, broken) =
        check::resolved(registry, &recording, &footer, &sidecar, &files, &checked)?;
    let aliases: HashSet<&str> = (checked.pending.iter())
        .map(|(_, alias)| alias.id.as_str())
        .collect();
    let mut annotations = vec![];
    for a in resolved {
        let a: Annotation = serde_json::from_value(a)?;
        let picked = match &pick.analysis {
            Some(analysis) => {
                aliases.contains(a.id.as_str())
                    && (a.target.as_deref())
                        .and_then(|t| Citation::parse(t).ok())
                        .is_some_and(|c| c.analysis == analysis && c.kind == pick.kind)
            }
            None => a.target.is_none() && a.source.is_none() && a.kind.as_ref() == Some(&pick.kind),
        };
        if picked {
            annotations.push(a);
        }
    }
    let view = match measures {
        true => {
            let file = fs::File::open(&recording)
                .with_context(|| format!("reading {}", recording.display()))?;
            Some(Recording::open(Arc::new(file), Cache::new(CACHE))?)
        }
        false => None,
    };
    Ok(Picked {
        recording_url: url(&s.recording),
        sidecar_url: url(&s.annotations),
        view,
        annotations,
        broken,
    })
}

/// What `of` reads, in words.
fn what(of: Of<'_>) -> String {
    match of {
        Of::Key(k) => format!("value {k}"),
        Of::Measure => "measure that reads a figure".into(),
    }
}

/// The figure `of` reads of `a`, in `unit`: None where `a` has none.
fn figure_in(
    of: Of<'_>,
    a: &Annotation,
    view: Option<&Recording>,
    unit: Option<&str>,
) -> Result<Option<Figure>, String> {
    figure(of, a, view)?.map(|f| in_unit(&f, unit)).transpose()
}

/// The figure `of` reads of `a`, as written, or None where it has none: its `values` entry, or its
/// measure as an inset reads it, from `view`.
fn figure(of: Of<'_>, a: &Annotation, view: Option<&Recording>) -> Result<Option<String>, String> {
    if let Of::Key(key) = of {
        return Ok(a.values.as_ref().and_then(|v| v.get(key)).cloned());
    }
    let (Some(m), Some(end), Some(view)) = (&a.measure, a.end, view) else {
        return Ok(None);
    };
    let channel = (view.channel(&m.channel))
        .filter(|&c| view.channels()[c].kind == ChannelKind::Digital)
        .ok_or_else(|| format!("it measures {}, which is not a digital channel", m.channel))?;
    let what = match m.what {
        MeasureKind::Rate => Measure::Rate,
        MeasureKind::Period => Measure::Period,
        MeasureKind::Duration => Measure::Duration,
    };
    let span = Span {
        start: a.start,
        end,
    };
    let cancel = AtomicBool::new(false);
    let reading = recipe::reading(view, channel, &Mapping::IDENTITY, span, what, &cancel)
        .map_err(|e| format!("its measure: {e}"))?;
    // The inset's figure, "37.5 MHz", with a no-break space and a minus sign.
    Ok(reading.and_then(|r| {
        let value = r.value.replace(MINUS, "-");
        let (number, unit) = value.split_once(NBSP)?;
        Decimal::parse(number).map(|_| format!("{number} {unit}"))
    }))
}

/// `written`, a figure as an annotation gives it, in `unit`: as written where its unit is
/// `unit`, or with its point moved where it's another SI prefix of the same unit.
fn in_unit(written: &str, unit: Option<&str>) -> Result<Figure, String> {
    let (number, its) = match written.split_once(' ') {
        Some((number, its)) => (number, Some(its)),
        None => (written, None),
    };
    if Decimal::parse(number).is_none() {
        return Err(format!(
            "{written:?} is not a decimal, with one space and a unit where it has one"
        ));
    }
    let text = match (its, unit) {
        (None, None) => number.to_owned(),
        (Some(its), Some(unit)) if its == unit => number.to_owned(),
        (Some(its), Some(unit)) => {
            let places = prefix_shift(its, unit)
                .ok_or_else(|| format!("{written:?} is not in {unit} or another prefix of it"))?;
            shifted(number, places)
                .ok_or_else(|| format!("{written:?} in {unit} needs digits it doesn't have"))?
        }
        (None, Some(unit)) => {
            return Err(format!(
                "{written:?} has no unit, and the axis is in {unit}"
            ));
        }
        (Some(its), None) => {
            return Err(format!("{written:?} is in {its}, and the axis has no unit"));
        }
    };
    let number = Decimal::parse(&text)
        .ok_or_else(|| format!("{written:?} in this unit is {text}, too many places"))?;
    Ok(Figure { text, number })
}

/// The places a figure's point moves right to go from `from` to `to`, where the two are prefixes
/// the readouts write (`prefixed_units`) of one unit; None where they aren't.
fn prefix_shift(from: &str, to: &str) -> Option<i32> {
    let mut shifts = (prefixed_units("").into_iter())
        .filter_map(|prefix| {
            to.strip_prefix(&*prefix.name)
                .filter(|base| !base.is_empty())
        })
        .filter_map(|base| {
            let units = prefixed_units(base);
            let exp = |name: &str| units.iter().find(|u| u.name == name).map(|u| u.exp);
            Some(exp(from)? - exp(to)?)
        });
    let shift = shifts.next()?;
    // Two readings of the units that move the point differently say nothing.
    shifts.all(|s| s == shift).then_some(shift)
}

/// `number`, a decimal as written, times 10^`places`: its point moved, its digits kept. None where
/// a move right needs more digits after the point than it has.
fn shifted(number: &str, places: i32) -> Option<String> {
    let (sign, digits) = match number.strip_prefix('-') {
        Some(digits) => ("-", digits),
        None => ("", number),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if places > 0 && fraction.len() < places.unsigned_abs() as usize {
        return None;
    }
    let all = format!("{whole}{fraction}");
    let point = whole.len() as i64 + i64::from(places);
    let (whole, fraction) = match usize::try_from(point) {
        Ok(point) if point > 0 => {
            let (whole, fraction) = all.split_at(point);
            (whole.trim_start_matches('0'), fraction.to_owned())
        }
        _ => (
            "",
            format!("{}{all}", "0".repeat(point.unsigned_abs() as usize)),
        ),
    };
    let whole = if whole.is_empty() { "0" } else { whole };
    Some(match fraction.as_str() {
        "" => format!("{sign}{whole}"),
        _ => format!("{sign}{whole}.{fraction}"),
    })
}

/// An x written once or two ways: "20", or "20 and 20.0".
fn spellings(a: &str, b: &str) -> String {
    match a == b {
        true => a.to_owned(),
        false => format!("{a} and {b}"),
    }
}

#[derive(Serialize)]
struct Point<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    verdict: Option<&'a str>,
    #[serde(skip_serializing_if = "is_false")]
    failed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    partial: Option<&'a Partial>,
    #[serde(skip_serializing_if = "Option::is_none")]
    range: Option<&'a [String; 2]>,
    #[serde(skip_serializing_if = "is_false")]
    ring: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<&'a str>,
    evidence: Evidence<'a>,
}

fn is_false(b: &bool) -> bool {
    !b
}

#[derive(Serialize)]
struct Evidence<'a> {
    recording: &'a str,
    annotations: &'a str,
    annotation: &'a str,
}

/// JSON on one line, a space inside each object's braces and after each comma, as a chart file
/// writes an axis, a point or a limit: `{ "value": "10.0", "note": "the read failed partway" }`.
#[derive(Default)]
struct Spaced;

impl serde_json::ser::Formatter for Spaced {
    fn begin_array_value<W: ?Sized + std::io::Write>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> std::io::Result<()> {
        if first { Ok(()) } else { w.write_all(b", ") }
    }

    fn begin_object_key<W: ?Sized + std::io::Write>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> std::io::Result<()> {
        w.write_all(if first { b" " } else { b", " })
    }

    fn begin_object_value<W: ?Sized + std::io::Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        w.write_all(b": ")
    }

    /// An empty object, such as a y axis the recipe names nothing of, reads `{ }`.
    fn end_object<W: ?Sized + std::io::Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        w.write_all(b" }")
    }
}

/// `value` as `Spaced` writes it.
fn spaced(value: &impl Serialize) -> Result<String> {
    let mut s = serde_json::Serializer::with_formatter(Vec::new(), Spaced);
    value.serialize(&mut s)?;
    Ok(String::from_utf8(s.into_inner())?)
}

/// A series as a chart file writes it, indented in its list: the keys that name it on one line,
/// those of its look on the next, then a point a line, each `points` gives as `spaced` writes it,
/// or None for `null`.
fn series_text(keys: &[(&str, serde_json::Value)], points: &[Option<String>]) -> String {
    let line = |keys: &[(&str, serde_json::Value)]| {
        (keys.iter())
            .map(|(k, v)| format!("{}: {v}", serde_json::Value::from(*k)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let naming = keys.partition_point(|(k, _)| SERIES_KEYS[..NAMING].contains(k));
    let mut lines: Vec<String> = [line(&keys[..naming]), line(&keys[naming..])]
        .into_iter()
        .filter(|l| !l.is_empty())
        .map(|l| format!("      {l}"))
        .collect();
    let points = (points.iter())
        .map(|p| format!("        {}", p.as_deref().unwrap_or("null")))
        .collect::<Vec<_>>()
        .join(",\n");
    lines.push(format!("      \"points\": [\n{points}\n      ]"));
    format!("    {{\n{}\n    }}", lines.join(",\n"))
}

/// What a chart file says before its series.
struct Head<'a> {
    source: Option<&'a str>,
    x: &'a XAxis,
    y: &'a YAxis,
    reference: Option<&'a str>,
}

/// A chart file's text, as the checked-in charts lay one out: `series` each as `series_text`
/// writes it.
fn chart_text(head: &Head<'_>, series: &[String], limits: &[Limit]) -> Result<String> {
    let mut fields = vec![format!("\"format\": {}", spaced(&CHART_FORMAT)?)];
    if let Some(source) = head.source {
        fields.push(format!("\"source\": {}", spaced(&source)?));
    }
    fields.push(format!("\"x\": {}", spaced(head.x)?));
    fields.push(format!("\"y\": {}", spaced(head.y)?));
    if let Some(reference) = head.reference {
        fields.push(format!("\"reference\": {}", spaced(&reference)?));
    }
    fields.push(format!("\"series\": [\n{}\n  ]", series.join(",\n")));
    if !limits.is_empty() {
        let limits = (limits.iter())
            .map(|l| Ok(format!("    {}", spaced(l)?)))
            .collect::<Result<Vec<_>>>()?;
        fields.push(format!("\"limits\": [\n{}\n  ]", limits.join(",\n")));
    }
    Ok(format!("{{\n  {}\n}}\n", fields.join(",\n  ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_figure_in_another_prefix_moves_its_point_and_keeps_its_digits() {
        let x = |written: &str, unit: &str| in_unit(written, Some(unit)).map(|f| f.text);
        assert_eq!(x("4000 kHz", "MHz").unwrap(), "4.000");
        assert_eq!(x("45 kHz", "MHz").unwrap(), "0.045");
        assert_eq!(x("4.500 MHz", "kHz").unwrap(), "4500");
        assert_eq!(x("0.0045 MHz", "kHz").unwrap(), "4.5");
        assert_eq!(x("-250 ns", "µs").unwrap(), "-0.250");
        assert_eq!(
            x("10.0 MHz", "MHz").unwrap(),
            "10.0",
            "as written in the axis' unit"
        );
        assert_eq!(
            x("2.500 m", "mm").unwrap(),
            "2500",
            "a unit whose name is a prefix's letter"
        );
        assert_eq!(x("2500 mm", "m").unwrap(), "2.500");
    }

    #[test]
    fn a_conversion_that_would_add_a_digit_is_refused() {
        assert_eq!(
            in_unit("4.5 MHz", Some("kHz")).map(|f| f.text),
            Err("\"4.5 MHz\" in kHz needs digits it doesn't have".into())
        );
        assert_eq!(
            in_unit("4.500 MHz", Some("kHz")).map(|f| f.text),
            Ok("4500".into()),
            "the digits it has are enough"
        );
        assert_eq!(
            in_unit("250 kPa", Some("Pa")).map(|f| f.text),
            Err("\"250 kPa\" in Pa needs digits it doesn't have".into())
        );
    }

    #[test]
    fn a_figure_in_another_unit_or_without_one_is_refused() {
        let x = |written: &str, unit: Option<&str>| in_unit(written, unit).map(|f| f.text);
        assert_eq!(
            x("10 MHz", Some("KiB/s")),
            Err("\"10 MHz\" is not in KiB/s or another prefix of it".into())
        );
        assert_eq!(
            x("10 KiB/s", Some("MiB/s")),
            Err("\"10 KiB/s\" is not in MiB/s or another prefix of it".into()),
            "binary prefixes aren't SI prefixes"
        );
        assert_eq!(
            x("10", Some("MHz")),
            Err("\"10\" has no unit, and the axis is in MHz".into())
        );
        assert_eq!(
            x("10 MHz", None),
            Err("\"10 MHz\" is in MHz, and the axis has no unit".into())
        );
        assert_eq!(x("17", None), Ok("17".into()), "a count");
        assert_eq!(
            x("16,910", None),
            Err("\"16,910\" is not a decimal, with one space and a unit where it has one".into())
        );
    }

    /// A record whose stamps match the sidecars' tables and one of whose summaries its schema
    /// refuses, as check's tests break one: a problem, with the status `annotations check --decode`
    /// gives it, and nothing written.
    #[test]
    fn a_broken_record_is_a_problem_with_checks_status() {
        use escapement_tickwave_format::decode_record as rec;

        let dir = tempfile::tempdir().unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/charts");
        for name in [
            "clock.tickwave",
            "clock.annotations.toml",
            "clock-b.annotations.toml",
            "clock.chart.toml",
        ] {
            fs::copy(fixtures.join(name), dir.path().join(name)).unwrap();
        }
        let recording = dir.path().join("clock.tickwave");
        let sidecar = record::Tables::Sidecar(&dir.path().join("clock.annotations.toml"));
        let registry = escapement_tickwave_decoders::recipe::registry();
        let (mut file, _, footer) = crate::recording::read_footer(&recording).unwrap();
        let recipe = record::recipe_of(&recording, &mut file, &footer, sidecar).unwrap();
        let open = Recording::open(Arc::new(file), Cache::new(CACHE)).unwrap();
        let options = record::tests::options();
        let w = escapement_tickwave_decode::record::write_with(
            &Arc::new(open),
            &recipe,
            &registry,
            options,
        )
        .unwrap();
        let mut head = w.head.clone();
        let clocks = head.analyses.iter().position(|a| a.id == "clocks").unwrap();
        head.analyses[clocks].summaries[0].fields.push(rec::Field {
            field: 63,
            value: rec::Value::Flag(true),
            span: None,
            driver: None,
        });
        let (payload, _) = rec::payload(&head, &w.density, &w.chains).unwrap();
        record::tests::with_record(&recording, Some(&rec::record(&payload)));
        let ended = run(&registry, &dir.path().join("clock.chart.toml"), false).unwrap_err();
        assert_eq!(
            ended.downcast_ref::<Exit>().map(|e| e.0),
            Some(check::BROKEN_RECORD_EXIT),
            "{ended:?}"
        );
        assert!(!dir.path().join("clock-rate.chart.json").exists());
    }

    /// web/src/chart/data.ts's list is held to the same file.
    #[test]
    fn the_series_keys_are_those_keys_json_holds() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/charts/keys.json"
        );
        let keys: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(keys["series"], serde_json::json!(SERIES_KEYS));
    }

    #[test]
    fn a_sidecar_by_the_usual_name_and_paths_as_urls() {
        assert_eq!(usual_sidecar("a.tickwave"), "a.annotations.toml");
        assert_eq!(
            usual_sidecar("2026/x.y.tickwave"),
            "2026/x.y.annotations.toml"
        );
        assert_eq!(url("../a b/c#1.tickwave"), "../a%20b/c%231.tickwave");
        assert!(!relative("/abs.tickwave") && !relative("") && relative("../up.tickwave"));
    }
}
