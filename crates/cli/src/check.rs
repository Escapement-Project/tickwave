//! `tickwave annotations check --decode` and `--cite`: a sidecar's analyses bound and run over the
//! whole recording, each alias of a decoded item resolved with its item, and each citation a page
//! makes checked (ANNOTATIONS.md, "Resolved annotations" and "Checks").
//!
//! One pass holds only the items a `ref` or a citation names, and of the kinds those items' labels
//! read through links, the closed items they link to or whose span holds a named anchor: a few,
//! however long the recording. A linked item that closes before the named one, its span away from
//! the named anchor, is gone when the link is seen, and a label that reads it is passed over as
//! `heading_with` passes over one whose linked item it can't find.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use escapement_tickwave_decode::recipe::{self, Recipe, Registry};
use escapement_tickwave_decode::record::{Fault, Reading};
use escapement_tickwave_decode::{
    AnalysisId, Host, HostOptions, Id, Item, KindId, Ref, Schema, citation,
};
use escapement_tickwave_format::annotations::{self, Annotation, Checked, Citation, Included};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::decode_record as rec;
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::persistence::{undeclared_kind_words, undeclared_role_words};
use escapement_tickwave_view::{Cache, Recording};
use serde::Serialize;
use tracing::{info_span, warn};
use tracing_indicatif::span_ext::IndicatifSpanExt;

/// What the decoded blocks may hold, in bytes, as a view's cache.
const CACHE: usize = 64 << 20;
/// Host steps between moves of the progress bar.
const STEPS_A_BAR: u64 = 4096;

/// The problem a check reports where the recording carries no decode record (ANNOTATIONS.md,
/// "Checks").
pub const NO_RECORD: &str = "no decode record: the recording holds none, so the check decoded \
                             it to resolve the decoded items";

/// A check whose one problem is the decode record's, missing or stale: everything else checks,
/// and `main` exits with `NO_RECORD_EXIT` so a build can tell it from the rest.
#[derive(Debug)]
pub struct OnlyNoRecord;

impl std::fmt::Display for OnlyNoRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(NO_RECORD)
    }
}

impl std::error::Error for OnlyNoRecord {}

/// The exit status of a check whose one problem is the decode record, missing or stale.
pub const NO_RECORD_EXIT: u8 = 3;
/// The exit status of a check whose one problem is the decode record, broken.
pub const BROKEN_RECORD_EXIT: u8 = 4;

/// A citation a page makes directly, checked: its kind and span on the recording's axis.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Cited {
    pub citation: String,
    pub kind: String,
    pub start: i64,
    pub end: i64,
}

/// What the decode gives: the annotations with each alias of a decoded item resolved where its
/// item was found, in sidecar order, the citations checked, and every problem.
#[derive(Debug, Default)]
pub struct Decoded {
    /// Each a resolved annotation, or an alias left as `check` prints one without `--decode`.
    pub annotations: Vec<serde_json::Value>,
    pub cited: Vec<Cited>,
    pub problems: Vec<String>,
    /// Those of `problems` that say an analysis doesn't bind, or reads one that doesn't.
    pub unbound_lines: Vec<String>,
    /// The decoded items the pass held at its end, the most it held at once.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the tests' measure of what a pass holds")
    )]
    pub held: usize,
    /// The host steps the pass took.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the tests' measure of how far a pass decoded")
    )]
    pub steps: u64,
    /// Whether the decode record was current, so the summaries came from it and the pass from
    /// its checkpoints.
    pub from_record: bool,
    /// Each named item found, by its citation, whole, where `How::parts` asked for it.
    pub items: BTreeMap<String, Whole>,
    /// Each analysis's schema, by its id, for naming a field that differs.
    pub schemas: BTreeMap<String, Schema>,
}

/// How a check decodes: from the decode record where it is current, else, or with `record`
/// false, by a pass from the start; and with `parts`, keeping each named item whole with its
/// parts, for `--full` to compare.
#[derive(Clone, Copy, Debug)]
pub struct How {
    pub record: bool,
    pub parts: bool,
}

/// A named item as `--full` compares it: the item, and its parts, the items whose parent it is,
/// by id. Not their parts in turn: a citation rests on its item's own span and fields and its
/// direct parts. Not its elements either: the decode record holds none, and the check keeps none.
#[derive(Clone, Debug)]
pub struct Whole {
    pub analysis: String,
    pub item: Item,
    pub parts: BTreeMap<Id, Item>,
}

/// The problem `--full` reports of a citation whose item the record's decode and the pass from
/// the start give differently.
pub const DIFFERS: &str = "--full: ";

/// Each citation `from_record` and `by_pass`, a check's two decodes of one sidecar, give
/// differently: an item one gives and the other doesn't, or the first part of it that differs,
/// its span, parent, status, a field, a link or a part, each the problem `--full` reports.
pub fn compared(from_record: &Decoded, by_pass: &Decoded) -> Vec<String> {
    let mut out = vec![];
    let citations: BTreeSet<&String> = (from_record.items.keys())
        .chain(by_pass.items.keys())
        .collect();
    for c in citations {
        let why = match (from_record.items.get(c), by_pass.items.get(c)) {
            (Some(_), None) => Some("the record's decode gives an item, the pass doesn't".into()),
            (None, Some(_)) => Some("the pass gives an item, the record's decode doesn't".into()),
            (Some(a), Some(b)) => {
                let schema = by_pass.schemas.get(&b.analysis);
                schema.and_then(|s| whole_differs(s, &b.analysis, a, b))
            }
            (None, None) => None,
        };
        if let Some(why) = why {
            out.push(format!("{DIFFERS}{c}: {why}"));
        }
    }
    out
}

/// The first way `a`, from the record, and `b`, from the pass, differ, of analysis `name`.
fn whole_differs(schema: &Schema, name: &str, a: &Whole, b: &Whole) -> Option<String> {
    if let Some(why) = item_differs(schema, name, &a.item, &b.item) {
        return Some(why);
    }
    for id in a.parts.keys().chain(b.parts.keys()) {
        let part = citation(name, schema, id);
        match (a.parts.get(id), b.parts.get(id)) {
            (Some(_), None) => return Some(format!("its part {part} only from the record")),
            (None, Some(_)) => return Some(format!("its part {part} only from the pass")),
            (Some(x), Some(y)) => {
                if let Some(why) = item_differs(schema, name, x, y) {
                    return Some(format!("its part {part}: {why}"));
                }
            }
            (None, None) => {}
        }
    }
    None
}

/// The first of `a`'s span, parent, status, fields and links that differs from `b`'s, of analysis
/// `name`, written as `<what>: <a's> from the record, <b's> from the pass`.
///
/// A field is compared by its value, span and driver, not by its text, which distinct values can
/// share (every unknown value prints `?`); where the texts match, the message gives the fields
/// themselves.
fn item_differs(schema: &Schema, name: &str, a: &Item, b: &Item) -> Option<String> {
    let both = |what: &str, x: String, y: String| {
        (x != y).then(|| format!("{what}: {x} from the record, {y} from the pass"))
    };
    let tick = |t: Option<i64>| t.map_or_else(|| "open".to_owned(), |t| t.to_string());
    let parent =
        |p: Option<Id>| p.map_or_else(|| "none".to_owned(), |p| citation(name, schema, &p));
    if let Some(why) = both("start", a.start.to_string(), b.start.to_string())
        .or_else(|| both("end", tick(a.end), tick(b.end)))
        .or_else(|| both("cut", format!("{:?}", a.cut), format!("{:?}", b.cut)))
        .or_else(|| both("parent", parent(a.parent), parent(b.parent)))
        .or_else(|| {
            both(
                "status",
                format!("{:?}", a.status),
                format!("{:?}", b.status),
            )
        })
    {
        return Some(why);
    }
    let kind = schema.kind(a.id.kind);
    let named = |f: escapement_tickwave_decode::FieldId| {
        (kind.and_then(|k| k.fields.get(usize::from(f.0))))
            .map_or_else(|| format!("{}", f.0), |d| d.name.to_string())
    };
    let text = |i: &Item, f: escapement_tickwave_decode::FieldId| {
        (i.field(f)).map_or_else(
            || "none".to_owned(),
            |x| {
                let value = schema.value_text(i.id.kind, f, &x.value);
                match x.span {
                    Some(s) => format!("{value} over {}..{}", s.start, s.end),
                    None => value,
                }
            },
        )
    };
    let ids: BTreeSet<_> = (a.fields.iter().chain(&b.fields))
        .map(|f| f.field)
        .collect();
    for f in ids {
        let same = match (a.field(f), b.field(f)) {
            (Some(x), Some(y)) => x.value == y.value && x.span == y.span && x.driver == y.driver,
            (x, y) => x.is_none() && y.is_none(),
        };
        if same {
            continue;
        }
        let (mut x, mut y) = (text(a, f), text(b, f));
        if x == y {
            (x, y) = (format!("{:?}", a.field(f)), format!("{:?}", b.field(f)));
        }
        return Some(format!(
            "field {}: {x} from the record, {y} from the pass",
            named(f)
        ));
    }
    both("links", format!("{:?}", a.links), format!("{:?}", b.links))
}

/// An analysis as the pass reads it.
struct Run {
    id: AnalysisId,
    name: String,
    schema: Schema,
    map: Mapping,
    /// Its kinds the named items' labels read a field of through a link.
    targets: Vec<KindId>,
    /// The anchors its named items are at, to keep a target whose span holds one.
    anchors: Vec<i64>,
}

/// One named item, as a `ref` or a citation names it.
struct Named<'a> {
    text: &'a str,
    citation: Citation<'a>,
}

/// `schema`'s kinds whose labels the kinds `of` name read through a link.
fn targets(schema: &Schema, of: &BTreeSet<&str>) -> Vec<KindId> {
    let mut out = vec![];
    for k in schema.kinds.iter().filter(|k| of.contains(k.name.as_ref())) {
        for l in &k.labels {
            for p in &l.0 {
                let escapement_tickwave_decode::LabelPiece::Linked { link, .. } = p else {
                    continue;
                };
                let to = k.links.get(usize::from(link.0)).map(|l| &l.to[..]);
                if let Some([escapement_tickwave_decode::LinkTo::Own(n)]) = to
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

/// `recipe` with only the analyses `names` and those they read, near or far.
fn needed_by(recipe: &Recipe, names: &[&str]) -> Recipe {
    let mut needed: Vec<&str> = names.to_vec();
    let mut k = 0;
    while k < needed.len() {
        if let Some(up) = (recipe.analyses.iter())
            .find(|a| a.id == needed[k])
            .and_then(|a| a.upstream())
            && !needed.contains(&up)
        {
            needed.push(up);
        }
        k += 1;
    }
    Recipe {
        analyses: (recipe.analyses.iter())
            .filter(|a| needed.contains(&a.id.as_str()))
            .cloned()
            .collect(),
    }
}

/// Binds `recipe`, each analysis left out a problem; None where none is left.
fn bind(
    recipe: &Recipe,
    registry: &Registry,
    rec: &Arc<Recording>,
    problems: &mut Vec<String>,
) -> (Recipe, Option<recipe::Binding>) {
    let options = HostOptions::default();
    let r = recipe.bind_rest(registry, rec, recipe::window(rec), &[], options);
    problems.extend(r.left_out.into_iter().map(|(_, why)| why));
    let bound = (!r.recipe.analyses.is_empty()).then_some(r.binding);
    (r.recipe, bound)
}

/// Each `[[persistence]]` table of the sidecar `hand` with `included` held to the decoders its
/// analyses bind, as a view holds it once they do: a decoded anchor's kind its decoder doesn't
/// declare, and a `paint` role neither the sidecar nor a bound decoder declares (ANNOTATIONS.md,
/// "Checks"). An analysis that doesn't bind is the decode's problem, so nothing is held to it.
pub fn persistence_bound(
    registry: &Registry,
    rec: &Arc<Recording>,
    header: &escapement_tickwave_format::header::Header,
    hand: &str,
    included: &[Included<'_>],
) -> Vec<String> {
    let (tables, _) = annotations::persistences(hand, included, header);
    if tables.is_empty() {
        return vec![];
    }
    let (analyses, _) = annotations::analyses(hand, included, header);
    let mut ignored = vec![];
    let (recipe, _) = recipe_and_named(&analyses, &Checked::default(), &[], &mut ignored);
    let (_, binding) = bind(&recipe, registry, rec, &mut ignored);
    let schemas: Vec<(&str, &Schema)> = match &binding {
        Some(b) => (b.analyses.iter())
            .map(|a| (b.host.name(a.id), &b.host.definition(a.id).schema))
            .collect(),
        None => vec![],
    };
    let decoder = |analysis: &str| {
        let b = binding.as_ref()?;
        let a = b.host.index(analysis)?;
        Some(b.host.definition(a).name.to_string())
    };
    let (roles, _) = annotations::roles(hand, included);
    let mut problems = vec![];
    for (k, t) in tables.iter().enumerate() {
        let which = format!("persistence {} ({:?})", k + 1, t.id);
        let anchors =
            std::iter::once(&t.anchor).chain(t.traces.iter().filter_map(|x| x.anchor.as_ref()));
        let mut seen = HashSet::new();
        for anchor in anchors {
            let annotations::persistence::Anchor::Decoded { analysis, kind } = anchor else {
                continue;
            };
            let Some((_, schema)) = schemas.iter().find(|(name, _)| name == analysis) else {
                continue;
            };
            if schema.kind_id(kind).is_none() && seen.insert((analysis, kind)) {
                let decoder = decoder(analysis).unwrap_or_default();
                problems.push(format!(
                    "{which}: {}",
                    undeclared_kind_words(analysis, kind, &decoder)
                ));
            }
        }
        if let Some(paint) = &t.paint
            && binding.is_some()
            && !roles.iter().any(|r| r.name == paint.role)
            && !(schemas.iter()).any(|(_, s)| s.roles.iter().any(|n| n.as_ref() == paint.role))
        {
            problems.push(format!("{which}: {}", undeclared_role_words(&paint.role)));
        }
    }
    problems
}

/// The problem a check reports where the recording's decode record is stale (ANNOTATIONS.md,
/// "Checks"), with why.
pub fn stale_record(why: &str) -> String {
    format!(
        "stale decode record: {why}; the check decoded the recording to resolve the decoded items"
    )
}

/// The problem a check reports where the recording's decode record is broken: its stamps match
/// the tables, and a part of it doesn't read.
pub fn broken_record(why: &str) -> String {
    format!(
        "broken decode record: {why}; the check decoded the recording to resolve the decoded items"
    )
}

/// The exit status of a check whose only problem is `problem`, where that is the decode record's:
/// 3 for one missing or stale, 4 for one broken.
pub fn record_exit(problem: &str) -> Option<u8> {
    if problem == NO_RECORD || problem.starts_with("stale decode record: ") {
        Some(NO_RECORD_EXIT)
    } else if problem.starts_with("broken decode record: ") {
        Some(BROKEN_RECORD_EXIT)
    } else {
        None
    }
}

/// A decode record current for the sidecar's tables: its bytes, and those opened.
struct Held {
    bytes: Vec<u8>,
    /// Until a reading takes it.
    opened: Option<rec::Opened>,
}

/// The recording's decode record where it is current for `recipe`, which `host` bound, or the
/// problem a check reports of it.
fn held(
    recording: &Path,
    footer: &Footer,
    host: &Host,
    recipe: &Recipe,
) -> Result<Result<Held, String>> {
    let mut file = std::fs::File::open(recording)?;
    Ok(match crate::record::placed(&mut file, footer)? {
        None => Err(NO_RECORD.to_owned()),
        Some(Err(why)) => Err(stale_record(&format!("it is ignored: {why}"))),
        Some(Ok((_, bytes, opened))) => {
            let reading = Reading::new(opened, host, recipe);
            match reading.stale(recipe) {
                Some(s) if s.fault == Fault::Stale => Err(stale_record(&s.to_string())),
                Some(s) => Err(broken_record(&s.to_string())),
                None => Ok(Held {
                    bytes,
                    opened: Some(reading.opened),
                }),
            }
        }
    })
}

/// `recipe` with only the chains that hold one of the analyses `names`: each whole, as a
/// record's checkpoints restore it.
fn chains_of(recipe: &Recipe, names: &[&str]) -> Recipe {
    let root = |id: &str| {
        let mut at = id;
        for _ in 0..recipe.analyses.len() {
            match (recipe.analyses.iter().find(|a| a.id == at)).and_then(|a| a.upstream()) {
                Some(up) => at = up,
                None => break,
            }
        }
        at.to_owned()
    };
    let roots: HashSet<String> = names.iter().map(|n| root(n)).collect();
    Recipe {
        analyses: (recipe.analyses.iter())
            .filter(|a| roots.contains(&root(&a.id)))
            .cloned()
            .collect(),
    }
}

/// Whether analysis `a` will hand over no more items anchored before tick `t` of its timeline:
/// it has finished, or promised to start nothing more before it and holds nothing open from
/// before it.
fn past(host: &Host, a: AnalysisId, t: i64) -> bool {
    host.finished(a).is_some()
        || (host.start_frontier(a) >= t && host.store(a).earliest_open().is_none_or(|s| s >= t))
}

/// The wire analysis of `a`'s chain.
fn root_of(host: &Host, mut a: AnalysisId) -> AnalysisId {
    while let Some(up) = host.bound(a) {
        a = up.analysis;
    }
    a
}

/// The recipe the sidecar's `tables` give, and the items named: each alias's, then each of `cite`
/// whose analysis a table declares. A table that won't read, and a citation that won't or names
/// no table, is a problem.
fn recipe_and_named<'a>(
    tables: &[annotations::Analysis],
    checked: &'a Checked,
    cite: &'a [String],
    problems: &mut Vec<String>,
) -> (Recipe, Vec<Named<'a>>) {
    let declared: HashSet<&str> = tables.iter().map(|t| t.id.as_str()).collect();
    let mut kept_tables = vec![];
    for t in tables {
        match recipe::Analysis::from_table(t) {
            Ok(a) => kept_tables.push(a),
            Err(e) => problems.push(format!("decode {:?}: {e}", t.id)),
        }
    }
    let recipe = Recipe {
        analyses: kept_tables,
    };
    let mut named: Vec<Named<'_>> = vec![];
    for (_, alias) in &checked.pending {
        if let Ok(c) = Citation::parse(&alias.citation) {
            named.push(Named {
                text: &alias.citation,
                citation: c,
            });
        }
    }
    for text in cite {
        match Citation::parse(text) {
            Ok(c) if declared.contains(c.analysis) => named.push(Named { text, citation: c }),
            Ok(c) => problems.push(format!(
                "--cite {text}: no [[decode]] table in the sidecar is {:?}",
                c.analysis
            )),
            Err(why) => problems.push(format!("--cite {text}: {why}")),
        }
    }
    (recipe, named)
}

/// The recording's decode record where it is current for every analysis of `recipe`, which
/// `binding` bound, or the problem a check reports of it.
fn record_of(
    recording: &Path,
    footer: &Footer,
    binding: Option<&recipe::Binding>,
    recipe: &Recipe,
) -> Result<Result<Held, String>> {
    if let Some(b) = binding {
        return held(recording, footer, &b.host, recipe);
    }
    let mut file = std::fs::File::open(recording)?;
    Ok(Err(match crate::record::placed(&mut file, footer)? {
        None => NO_RECORD.to_owned(),
        Some(_) => stale_record("none of the sidecar's [[decode]] tables binds"),
    }))
}

/// What the pass runs of `recipe`, which `binding` bound: the analyses a named item needs, and
/// with `whole` their whole chains, as a record's checkpoints restore them; bound again where
/// that leaves some out. No binding where nothing is named or needed.
fn pruned(
    registry: &Registry,
    rec: &Arc<Recording>,
    recipe: &Recipe,
    binding: Option<recipe::Binding>,
    named: &[Named<'_>],
    whole: bool,
) -> Result<(Recipe, Option<recipe::Binding>)> {
    let names: Vec<&str> = named.iter().map(|n| n.citation.analysis).collect();
    let pruned = match whole {
        true => chains_of(recipe, &names),
        false => needed_by(recipe, &names),
    };
    let binding = match binding {
        Some(_) if named.is_empty() => None,
        Some(b) => {
            if pruned.analyses.is_empty() {
                None
            } else if pruned.analyses.len() == recipe.analyses.len() {
                Some(b)
            } else {
                drop(b);
                let window = recipe::window(rec);
                Some(pruned.bind(registry, rec, window, &[], HostOptions::default())?)
            }
        }
        None => None,
    };
    Ok((pruned, binding))
}

/// A run of each analysis `analyses` holds that an item of `named` names, its items handed over.
fn runs(host: &mut Host, analyses: &[recipe::Bound], named: &[Named<'_>]) -> Vec<Run> {
    let mut runs = vec![];
    for b in analyses {
        let name = host.name(b.id).to_owned();
        let mine: Vec<&Named<'_>> = named
            .iter()
            .filter(|n| n.citation.analysis == name)
            .collect();
        if mine.is_empty() {
            continue;
        }
        let schema = host.definition(b.id).schema.clone();
        let kinds: BTreeSet<&str> = mine.iter().map(|n| n.citation.kind).collect();
        let mut anchors: Vec<i64> = mine.iter().map(|n| n.citation.anchor).collect();
        anchors.sort_unstable();
        host.hand_over(b.id);
        runs.push(Run {
            id: b.id,
            targets: targets(&schema, &kinds),
            name,
            schema,
            map: b.map,
            anchors,
        });
    }
    runs
}

/// The pass over `runs`: what it has of the named items, from the record's summaries and the
/// items the runs hand over, and what it still waits for.
struct Pass<'a> {
    named: &'a [Named<'a>],
    runs: Vec<Run>,
    /// `How::parts`: each named item's parts are kept, and the pass waits for each found to be
    /// whole.
    whole: bool,
    /// The named items' citations, and their places.
    wanted: HashSet<&'a str>,
    places: HashSet<(&'a str, i64, u32)>,
    /// Each named item's id and its run, for keeping its parts.
    named_ids: HashSet<(usize, Id)>,
    /// Each run's summaries, from the record: what a label reads through a link, and the named
    /// summary items, which no pass needs to find.
    summaries: Vec<HashMap<Id, Item>>,
    found: HashMap<String, Item>,
    /// The kind of the item at each named anchor, where one of another kind is there.
    at_anchor: HashMap<(String, i64, u32), String>,
    /// Each named item's parts, by run and the item's id.
    parts: Vec<HashMap<Id, BTreeMap<Id, Item>>>,
    /// The targets named items link to, of the kinds their labels read, by run, and the targets
    /// kept.
    needed: HashSet<(usize, Id)>,
    kept: Vec<HashMap<Id, Item>>,
    /// With a record: each named item not found yet, and its run.
    unresolved: Vec<(usize, usize)>,
}

impl<'a> Pass<'a> {
    /// The pass over `runs` for `named`, holding what `reading`'s summaries give of them.
    fn new(named: &'a [Named<'a>], runs: Vec<Run>, whole: bool, reading: Option<&Reading>) -> Self {
        let named_ids = match whole {
            false => HashSet::new(),
            true => (named.iter())
                .filter_map(|n| {
                    let k = runs.iter().position(|r| r.name == n.citation.analysis)?;
                    let kind = runs[k].schema.kind_id(n.citation.kind)?;
                    let mut id = Id::new(kind, n.citation.anchor);
                    id.disc = n.citation.disc().ok()?;
                    Some((k, id))
                })
                .collect(),
        };
        let summaries = (runs.iter())
            .map(|r| {
                let held = reading.and_then(|g| g.summaries(r.id).ok());
                (held.into_iter().flatten())
                    .map(|i| (i.id, i.clone()))
                    .collect()
            })
            .collect();
        let mut pass = Self {
            named,
            whole,
            wanted: named.iter().map(|n| n.text).collect(),
            places: (named.iter())
                .filter_map(|n| {
                    Some((
                        n.citation.analysis,
                        n.citation.anchor,
                        n.citation.disc().ok()?,
                    ))
                })
                .collect(),
            named_ids,
            summaries,
            found: HashMap::new(),
            at_anchor: HashMap::new(),
            parts: vec![HashMap::new(); runs.len()],
            needed: HashSet::new(),
            kept: vec![HashMap::new(); runs.len()],
            unresolved: vec![],
            runs,
        };
        pass.summarised();
        if reading.is_some() {
            for (i, n) in pass.named.iter().enumerate() {
                if pass.found.contains_key(n.text) {
                    continue;
                }
                if let Some(k) = pass.run_of(n.citation.analysis) {
                    pass.unresolved.push((i, k));
                }
            }
        }
        pass
    }

    /// Takes the named items that are summaries, and the summaries that are a named item's parts.
    fn summarised(&mut self) {
        for (k, run) in self.runs.iter().enumerate() {
            for item in self.summaries[k].values() {
                let place = (run.name.as_str(), item.id.anchor, item.id.disc);
                if !self.places.contains(&place) {
                    continue;
                }
                let kind = (run.schema.kind(item.id.kind)).map_or("?", |k| k.name.as_ref());
                self.at_anchor.insert(
                    (run.name.clone(), item.id.anchor, item.id.disc),
                    kind.to_owned(),
                );
                let cit = citation(&run.name, &run.schema, &item.id);
                if self.wanted.contains(cit.as_str()) {
                    self.found.insert(cit, item.clone());
                }
            }
        }
        // The rest of a named item's parts come from the pass, which a named item found holds
        // from the checkpoint before its start to past its end.
        for (k, held) in self.summaries.iter().enumerate() {
            for item in held.values() {
                if let Some(p) = item.parent.filter(|p| self.named_ids.contains(&(k, *p))) {
                    self.parts[k]
                        .entry(p)
                        .or_default()
                        .insert(item.id, item.clone());
                }
            }
        }
    }

    /// Takes `item`, which run `k` handed over: as a named item's part, as a named item, and as
    /// a target that a named item's label reads or whose span holds a named anchor.
    fn take(&mut self, k: usize, item: Item) {
        let run = &self.runs[k];
        if let Some(p) = item.parent.filter(|p| self.named_ids.contains(&(k, *p)))
            && !self.summaries[k].contains_key(&item.id)
        {
            self.parts[k]
                .entry(p)
                .or_default()
                .insert(item.id, item.clone());
        }
        // Most items are at no named place: the sorted anchors turn them away before a citation
        // is written for one.
        let place = (run.name.as_str(), item.id.anchor, item.id.disc);
        if run.anchors.binary_search(&item.id.anchor).is_ok() && self.places.contains(&place) {
            // A wanted item too: a citation of another kind may name its place.
            let kind = run
                .schema
                .kind(item.id.kind)
                .map_or("?", |k| k.name.as_ref());
            self.at_anchor.insert(
                (run.name.clone(), item.id.anchor, item.id.disc),
                kind.to_owned(),
            );
            let cit = citation(&run.name, &run.schema, &item.id);
            if self.wanted.contains(cit.as_str()) {
                for (_, to) in &item.links {
                    if let Ref::Own(id) = to
                        && run.targets.contains(&id.kind)
                        && !self.summaries[k].contains_key(id)
                    {
                        self.needed.insert((k, *id));
                    }
                }
                self.found.entry(cit).or_insert(item);
                return;
            }
        }
        if run.targets.contains(&item.id.kind) {
            let end = item.end.unwrap_or(item.start);
            let from = run.anchors.partition_point(|&a| a < item.start);
            let holds = run
                .anchors
                .get(from)
                .is_some_and(|&a| a < end.max(item.start + 1));
            if holds || self.needed.contains(&(k, item.id)) {
                self.kept[k].insert(item.id, item);
            }
        }
    }

    /// Whether the pass holds all it waits for, as far as `host` has decoded: each named item
    /// found or past coming, each target a found one links to kept or past coming, and with
    /// `whole` each found item whole. Those found or past coming leave `unresolved`.
    fn done(&mut self, host: &Host) -> bool {
        let named = self.named;
        self.unresolved.retain(|&(i, k)| {
            let n = &named[i];
            !self.found.contains_key(n.text)
                && !past(host, self.runs[k].id, n.citation.anchor.saturating_add(1))
        });
        let linked = (self.needed.iter()).all(|&(k, id)| {
            self.kept[k].contains_key(&id)
                || past(host, self.runs[k].id, id.anchor.saturating_add(1))
        });
        self.unresolved.is_empty() && linked && self.open_wholes(host).is_empty()
    }

    /// With `whole`, each named item found whose analysis isn't past its end: its run and start.
    fn open_wholes(&self, host: &Host) -> Vec<(usize, i64)> {
        (self.named.iter())
            .filter(|_| self.whole)
            .filter_map(|n| {
                let k = self.run_of(n.citation.analysis)?;
                let item = self.found.get(n.text)?;
                let end = item.end.unwrap_or(i64::MAX).saturating_add(1);
                (!past(host, self.runs[k].id, end)).then_some((k, item.start))
            })
            .collect()
    }

    /// Each chain to `reading`'s latest checkpoint before the first item it still waits for,
    /// named or a target a label of a named item reads, where the pass is behind it. A chain whose
    /// checkpoint doesn't restore joins `failed` and decodes on from where it is; the first is the
    /// record's `problem`.
    fn restore(
        &self,
        host: &mut Host,
        (reading, held): (&Reading, &Held),
        failed: &mut HashSet<AnalysisId>,
        problem: &mut Option<String>,
    ) {
        let mut first: BTreeMap<AnalysisId, i64> = BTreeMap::new();
        // A target its analysis is past without the pass keeping it can't come any more, so it
        // holds no restore back.
        let waits = (self.unresolved.iter())
            .map(|&(i, k)| (k, self.named[i].citation.anchor))
            .chain(self.open_wholes(host))
            .chain(
                (self.needed.iter())
                    .filter(|&&(k, id)| {
                        !self.kept[k].contains_key(&id)
                            && !past(host, self.runs[k].id, id.anchor.saturating_add(1))
                    })
                    .map(|&(k, id)| (k, id.anchor)),
            );
        for (k, anchor) in waits {
            let root = root_of(host, self.runs[k].id);
            let at = first.entry(root).or_insert(anchor);
            *at = (*at).min(anchor);
        }
        for (root, anchor) in first {
            if failed.contains(&root) {
                continue;
            }
            let Some(at) = reading.latest_at(root, anchor.saturating_sub(1)) else {
                continue;
            };
            if at.entry.consumed <= host.consumed(root) {
                continue;
            }
            let frame = (reading.opened.frame_at(at.frame))
                .and_then(|(offset, len)| {
                    held.bytes
                        .get(offset as usize..(offset + u64::from(len)) as usize)
                })
                .ok_or_else(|| format!("its head lists frame {}, which it lacks", at.frame));
            let restored = frame.and_then(|frame| {
                (reading.checkpoint(host, root, at, frame))
                    .and_then(|cut| host.restore(&cut))
                    .map_err(|e| e.to_string())
            });
            if let Err(e) = restored {
                failed.insert(root);
                problem.get_or_insert_with(|| {
                    broken_record(&format!(
                        "its checkpoint at {} of {:?} doesn't restore: {e}",
                        at.entry.consumed,
                        host.name(root)
                    ))
                });
            }
        }
    }

    /// Steps `host` over `rec`, taking what each run hands over, to its end; or, with a record,
    /// once the pass is `done`, restoring chains from the record's checkpoints as it goes. The
    /// steps taken.
    fn run(
        &mut self,
        host: &mut Host,
        rec: &Recording,
        record: Option<(&Reading, &Held)>,
        problem: &mut Option<String>,
    ) -> Result<u64> {
        let mut failed = HashSet::new();
        let span = info_span!("decode");
        span.pb_set_style(
            &indicatif::ProgressStyle::with_template("{span_name} {wide_bar} {percent}% {eta}")
                .expect("a fixed template"),
        );
        let length = rec.length().max(1);
        span.pb_set_length(length as u64);
        let _entered = span.enter();
        let mut steps = 0u64;
        loop {
            if let Some(record) = record {
                self.restore(host, record, &mut failed, problem);
            }
            let more = host.step()?;
            for k in 0..self.runs.len() {
                for item in host.handed(self.runs[k].id) {
                    self.take(k, item);
                }
            }
            steps += 1;
            if !more {
                break;
            }
            if record.is_some() && self.done(host) {
                break;
            }
            if steps.is_multiple_of(STEPS_A_BAR) {
                let reached = (self.runs.iter())
                    .filter(|r| host.bound(r.id).is_none())
                    .map(|r| r.map.axis_saturating(host.consumed(r.id)))
                    .min()
                    .unwrap_or(0);
                span.pb_set_position(reached.clamp(0, length) as u64);
            }
        }
        Ok(steps)
    }

    fn run_of(&self, name: &str) -> Option<usize> {
        self.runs.iter().position(|r| r.name == name)
    }

    /// The item `n` names, and its run; or why there is none.
    fn item_of(&self, n: &Named<'_>) -> Result<(usize, &Item), String> {
        let Some(k) = self.run_of(n.citation.analysis) else {
            return Err(left_out_words(n.citation.analysis));
        };
        let run = &self.runs[k];
        if run.schema.kind_id(n.citation.kind).is_none() {
            return Err(format!(
                "{} has no kind {:?}",
                n.citation.analysis, n.citation.kind
            ));
        }
        let disc = n.citation.disc()?;
        if let Some(item) = self.found.get(n.text) {
            return match item.holds_anchor() {
                true => Ok((k, item)),
                false => Err(item.off_anchor()),
            };
        }
        let place = (run.name.clone(), n.citation.anchor, disc);
        Err(match self.at_anchor.get(&place) {
            Some(other) => format!("names a {other}, not a {}", n.citation.kind),
            None => "names no item".to_owned(),
        })
    }

    /// Each alias of `checked` resolved with its item, in its place among the annotations, and
    /// each of `cite` checked; each that doesn't resolve a problem.
    fn resolve(
        &self,
        registry: &Registry,
        recipe: &Recipe,
        checked: &Checked,
        cite: &[String],
        problems: &mut Vec<String>,
    ) -> Result<(Vec<serde_json::Value>, Vec<Cited>)> {
        let mut resolved: Vec<serde_json::Value> = (checked.annotations.iter())
            .map(serde_json::to_value)
            .collect::<serde_json::Result<_>>()?;
        for (at, alias) in &checked.pending {
            let n = self.named.iter().find(|n| n.text == alias.citation);
            let outcome = match n.map(|n| self.item_of(n)) {
                Some(Ok((k, item))) => {
                    let run = &self.runs[k];
                    let closed = |id: &Id| {
                        (self.kept[k].get(id))
                            .or_else(|| self.found.get(&citation(&run.name, &run.schema, id)))
                            .or_else(|| self.summaries[k].get(id))
                            .filter(|i| i.status.is_some())
                    };
                    let decoded = recipe.alias_item(
                        registry,
                        &run.name,
                        &run.schema,
                        &run.map,
                        item,
                        &closed,
                    );
                    alias.resolve(decoded).map_err(|p| p.join("; "))
                }
                Some(Err(why)) => Err(format!("ref {}: {why}", alias.citation)),
                None => Err(format!(
                    "ref {}: not a decoded item's citation",
                    alias.citation
                )),
            };
            match outcome {
                Ok(a) => resolved.insert(
                    (*at).min(resolved.len()),
                    serde_json::to_value::<Annotation>(a)?,
                ),
                Err(why) => {
                    problems.push(format!("annotation {:?}: {why}", alias.id));
                    left_out(alias, *at, &mut resolved)?;
                }
            }
        }
        let mut cited = vec![];
        for text in cite {
            let Some(n) = self.named.iter().find(|n| n.text == text.as_str()) else {
                continue;
            };
            match self.item_of(n) {
                Ok((k, item)) => cited.push(Cited {
                    citation: text.clone(),
                    kind: n.citation.kind.to_owned(),
                    start: self.runs[k].map.axis_saturating(item.start),
                    end: self.runs[k]
                        .map
                        .axis_saturating(item.end.unwrap_or(item.start)),
                }),
                Err(why) => problems.push(format!("--cite {text}: {why}")),
            }
        }
        Ok((resolved, cited))
    }

    /// With `whole`, each named item found with its parts, by its citation.
    fn wholes(&self) -> BTreeMap<String, Whole> {
        let mut items = BTreeMap::new();
        if !self.whole {
            return items;
        }
        for n in self.named {
            let (Some(k), Some(item)) = (self.run_of(n.citation.analysis), self.found.get(n.text))
            else {
                continue;
            };
            let whole = Whole {
                analysis: self.runs[k].name.clone(),
                item: item.clone(),
                parts: self.parts[k].get(&item.id).cloned().unwrap_or_default(),
            };
            items.insert(n.text.to_owned(), whole);
        }
        items
    }
}

/// The problem of alias `id`, whose `citation` doesn't resolve.
fn alias_problem(id: &str, citation: &str, why: &str) -> String {
    format!("annotation {id:?}: ref {citation}: {why}")
}

/// Why no item of `analysis`, which didn't bind, resolves.
fn left_out_words(analysis: &str) -> String {
    format!("its analysis {analysis:?} is left out")
}

/// `alias` put back among the annotations `resolved` unresolved, at `at`, with no source.
fn left_out(
    alias: &annotations::Pending,
    at: usize,
    resolved: &mut Vec<serde_json::Value>,
) -> Result<()> {
    let mut left = serde_json::to_value(alias)?;
    left["source"] = serde_json::Value::Null;
    resolved.insert(at.min(resolved.len()), left);
    Ok(())
}

/// The check where nothing is bound to run: every alias and citation left unresolved, after
/// `problems`, then the record's `problem`.
fn unbound(
    checked: &Checked,
    cite: &[String],
    named: &[Named<'_>],
    mut problems: Vec<String>,
    problem: Option<String>,
    from_record: bool,
) -> Result<Decoded> {
    let mut resolved: Vec<serde_json::Value> = (checked.annotations.iter())
        .map(serde_json::to_value)
        .collect::<serde_json::Result<_>>()?;
    for (at, alias) in &checked.pending {
        let why = match Citation::parse(&alias.citation) {
            Ok(c) => left_out_words(c.analysis),
            Err(_) => "not a decoded item's citation".to_owned(),
        };
        problems.push(alias_problem(&alias.id, &alias.citation, &why));
        left_out(alias, *at, &mut resolved)?;
    }
    for n in named.iter().filter(|n| cite.iter().any(|c| c == n.text)) {
        problems.push(format!(
            "--cite {}: {}",
            n.text,
            left_out_words(n.citation.analysis)
        ));
    }
    problems.extend(problem);
    Ok(Decoded {
        annotations: resolved,
        cited: vec![],
        problems,
        unbound_lines: vec![],
        held: 0,
        steps: 0,
        from_record,
        items: BTreeMap::new(),
        schemas: BTreeMap::new(),
    })
}

/// Decodes `recording`, whose footer is `footer`, through the sidecar's analyses, `hand` its
/// hand-written file and `included` the files it includes, to resolve `checked`'s aliases of
/// decoded items and check each of `cite`. Where the recording's decode record is current for the
/// tables, a summary comes from it, and the pass decodes each other named item from the record's
/// latest checkpoint before it, stopping once every one is found or known to be missing; and with
/// `how.parts`, once each found is whole. With `how.record` false, or without a current record,
/// it decodes the recording from the start.
#[expect(clippy::too_many_arguments, reason = "each is the check's own")]
pub fn decode(
    registry: &Registry,
    recording: &Path,
    footer: &Footer,
    hand: &str,
    included: &[Included<'_>],
    checked: &Checked,
    cite: &[String],
    how: How,
) -> Result<Decoded> {
    let mut problems = Vec::new();
    let (tables, _) = annotations::analyses(hand, included, &footer.header);
    let (recipe, named) = recipe_and_named(&tables, checked, cite, &mut problems);
    let file = std::fs::File::open(recording)?;
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(CACHE))?);
    let given = problems.len();
    let (recipe, binding) = bind(&recipe, registry, &rec, &mut problems);
    let unbound_lines = problems[given..].to_vec();
    // The record, current for every analysis bound, or the problem it is.
    let (mut record, mut problem) = (None, None);
    if !tables.is_empty() && how.record {
        match record_of(recording, footer, binding.as_ref(), &recipe)? {
            Ok(h) => record = Some(h),
            Err(p) => problem = Some(p),
        }
    }
    // Every analysis bound is checked; the pass runs only those a named item needs.
    let (pruned, binding) = pruned(registry, &rec, &recipe, binding, &named, record.is_some())?;
    let Some(mut bound) = binding else {
        let d = unbound(checked, cite, &named, problems, problem, record.is_some())?;
        return Ok(Decoded { unbound_lines, ..d });
    };
    let host = &mut bound.host;
    let reading = (record.as_mut()).and_then(|h| h.opened.take()).map(|o| {
        // Its checkpoints are all the pass takes of it.
        let mut r = Reading::new(o, host, &pruned);
        r.forget_densities();
        r
    });
    let runs = runs(host, &bound.analyses, &named);
    let mut pass = Pass::new(&named, runs, how.parts, reading.as_ref());
    let restoring = reading.as_ref().zip(record.as_ref());
    let steps = pass.run(host, &rec, restoring, &mut problem)?;
    let (annotations, cited) = pass.resolve(registry, &recipe, checked, cite, &mut problems)?;
    problems.extend(problem);
    Ok(Decoded {
        annotations,
        cited,
        problems,
        unbound_lines,
        held: pass.found.len() + pass.kept.iter().map(HashMap::len).sum::<usize>(),
        steps,
        from_record: record.is_some(),
        items: pass.wholes(),
        schemas: (pass.runs.iter())
            .map(|r| (r.name.clone(), r.schema.clone()))
            .collect(),
    })
}

/// The annotations a sidecar's `files` resolve, as `annotations check --decode` resolves them, for
/// a command that reads them, `sidecar` naming them: a missing or stale decode record is decoded
/// around, with one line, and so is an analysis that doesn't bind, whose aliases are left out. Any
/// other problem is printed and fails. A broken record is printed and counted, for the caller to
/// fail on.
pub fn resolved(
    registry: &Registry,
    recording: &Path,
    footer: &Footer,
    sidecar: &Path,
    files: &[(String, String)],
    checked: &Checked,
) -> Result<(Vec<serde_json::Value>, usize)> {
    let how = How {
        record: true,
        parts: false,
    };
    let included = crate::sidecar::included(files);
    let d = decode(
        registry,
        recording,
        footer,
        &files[0].1,
        &included,
        checked,
        &[],
        how,
    )?;
    let mut broken = 0;
    // An alias left unresolved has no start.
    let (annotations, unresolved): (Vec<_>, Vec<_>) =
        (d.annotations.into_iter()).partition(|a| !a["start"].is_null());
    let of_unbound: HashSet<String> = (unresolved.iter())
        .filter_map(|a| {
            let (id, citation) = (a["id"].as_str()?, a["ref"].as_str()?);
            let why = left_out_words(Citation::parse(citation).ok()?.analysis);
            Some(alias_problem(id, citation, &why))
        })
        .collect();
    let costs_only = |p: &String| {
        record_exit(p) == Some(NO_RECORD_EXIT)
            || d.unbound_lines.contains(p)
            || of_unbound.contains(p)
    };
    if d.problems
        .iter()
        .any(|p| record_exit(p).is_none() && !costs_only(p))
    {
        crate::sidecar::reported(sidecar, Err(d.problems))?;
    } else {
        for problem in &d.problems {
            // A missing or stale record only costs the decode, and an analysis that doesn't bind
            // its own items. A broken record is a problem, as it is for `annotations check
            // --decode`.
            if costs_only(problem) {
                warn!("{}: {problem}", sidecar.display());
            } else {
                eprintln!("{}: {problem}", sidecar.display());
                broken += 1;
            }
        }
    }
    Ok((annotations, broken))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::tests::{Groups, recording};
    use escapement_tickwave_decode::recipe::Entry;
    use escapement_tickwave_decode::{
        Decoder, Definition, Exchange, FieldId, FieldType, KindDecl, Label, LinkDecl, LinkId,
        LinkTo, Measure as Of, Notation, Out, Pause, Request, Status, Tick, Value, field, name,
    };
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;

    /// How `annotations check --decode` decodes.
    const CHECK: How = How {
        record: true,
        parts: false,
    };
    /// How `--full` decodes: from the record, then by a pass from the start.
    const FROM_RECORD: How = How {
        record: true,
        parts: true,
    };
    const BY_PASS: How = How {
        record: false,
        parts: true,
    };

    /// Reads the wire 100 ticks a turn. A group opens at each thousandth tick below 5,000 and
    /// closes 950 ticks later with a count of 9. Its nine members open at each hundredth tick
    /// after it and close 50 ticks later. Two more link to a group they don't fall inside the
    /// whole of: one at 940 closes after its group has, at 1020, and one at 960 to 970 links to
    /// the next group, which opens after it. 60 items in all.
    struct Rows {
        at: Tick,
    }

    impl Decoder for Rows {
        fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
            if let Some(w) = ex.reply() {
                let member = |out: &mut Out, m: Tick, end: Tick, group: Tick| {
                    let m = Id::new(KindId(1), m);
                    out.open(m, None, m.anchor);
                    out.link(m, LinkId(0), Ref::Own(Id::new(KindId(0), group)));
                    out.close(m, end, Status::Complete);
                };
                for t in (w.from..w.upto.min(5000)).filter(|t| t % 100 == 0) {
                    let g = t - t % 1000;
                    match t % 1000 {
                        0 => ex.out.open(Id::new(KindId(0), g), None, t),
                        900 => {
                            member(&mut ex.out, t, t + 50, g);
                            let count = Value::Word { value: 9, bits: 64 };
                            ex.out.set(Id::new(KindId(0), g), FieldId(0), count);
                            ex.out
                                .close(Id::new(KindId(0), g), t + 50, Status::Complete);
                            member(&mut ex.out, g + 940, g + 1020, g);
                            member(&mut ex.out, g + 960, g + 970, g + 1000);
                        }
                        _ => member(&mut ex.out, t, t + 50, g),
                    }
                }
                self.at = w.upto;
                ex.frontier(w.upto);
                if let Some(end) = w.end {
                    ex.finish(end);
                    return Pause::Finished;
                }
            }
            ex.request(Request::Window {
                from: self.at,
                upto: self.at + 100,
            });
            Pause::Input
        }
    }

    /// `Groups`, and `Rows` by the same schema: a group with a count and its members, each
    /// labelled with the group's count and measured for its duration on `line`.
    fn registry() -> Registry {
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
                .with_measure(Of::Duration, "line"),
        ])
        .with_open_at_most(2);
        let def = Definition::new("groups", 1, schema.clone()).with_ports(["line"]);
        let groups = Entry::new(Arc::new(def), "Groups", |_| {
            Box::new(|_, _| Box::new(Groups { at: 0 }))
        });
        let def = Definition::new("rows", 1, schema.clone()).with_ports(["line"]);
        let rows = Entry::new(Arc::new(def), "Rows", |_| {
            Box::new(|_, _| Box::new(Rows { at: 0 }))
        });
        let mut kinds = schema.kinds;
        kinds.push(KindDecl::new("mark"));
        let schema = Schema::new(kinds).with_open_at_most(3);
        let def = Definition::new("linked", 1, schema)
            .with_versions(1, 1)
            .with_ports(["line"]);
        let linked = Entry::new(Arc::new(def), "Linked", |_| {
            Box::new(|_, local| {
                Box::new(Linked {
                    at: local.unwrap_or(0),
                })
            })
        })
        .with_restorer(|_| {
            Box::new(|_, bytes: &[u8]| match <[u8; 8]>::try_from(bytes) {
                Ok(b) => Ok(Box::new(Linked {
                    at: Tick::from_le_bytes(b),
                }) as Box<dyn Decoder>),
                Err(_) => Err(escapement_tickwave_decode::StateError::new(
                    "not a linked state",
                )),
            })
        });
        let count = || field("count", FieldType::Word { bits: 64 }).in_notation(Notation::Grouped);
        let schema = Schema::new(vec![
            KindDecl::new("beat")
                .with_fields(vec![count()])
                .with_labels(vec![Label::default().text("beat ").field(FieldId(0))]),
            KindDecl::new("half")
                .with_parents(["beat"])
                .with_fields(vec![count()]),
            KindDecl::new("mark").as_summary(),
        ])
        .with_open_at_most(2);
        let def = Definition::new("counted", 1, schema)
            .with_versions(1, 1)
            .with_ports(["line"]);
        let counted = Entry::new(Arc::new(def), "Counted", |_| {
            Box::new(|_, local| {
                Box::new(Counted {
                    at: local.unwrap_or(0),
                    ..Counted::default()
                })
            })
        })
        .with_restorer(|_| {
            Box::new(|_, bytes: &[u8]| {
                let (words, rest) = bytes.as_chunks::<8>();
                let words: Vec<u64> = words.iter().map(|b| u64::from_le_bytes(*b)).collect();
                match (rest.len(), &words[..]) {
                    (0, &[at, beats, halves, early, long, orphan]) => Ok(Box::new(Counted {
                        at: at as Tick,
                        beats,
                        halves,
                        early: early as Tick,
                        long: long as Tick,
                        orphan,
                    })
                        as Box<dyn Decoder>),
                    _ => Err(escapement_tickwave_decode::StateError::new(
                        "not a counted state",
                    )),
                }
            })
        });
        Registry {
            decoders: vec![groups, rows, linked, counted],
            presets: vec![],
        }
    }

    /// Reads the wire 100 ticks a turn and writes its state: where it is, two counts, two
    /// offsets and a flag, the last three nought as it keeps them. A beat is anchored 10 past each
    /// thousandth tick, opens `early` before that, and closes 850 past the thousand, `long` more,
    /// with the number of beats before it. Its one part, a half, opens 100 past the thousand,
    /// with no parent where `orphan` is set, and closes 400 later with the number of halves
    /// before it. A mark, a summary, is anchored 900 past the thousand and lies from 600 to 700:
    /// it doesn't hold its anchor.
    #[derive(Default)]
    struct Counted {
        at: Tick,
        beats: u64,
        halves: u64,
        early: Tick,
        long: Tick,
        orphan: u64,
    }

    impl Decoder for Counted {
        fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
            if let Some(w) = ex.reply() {
                let upto = w.end.map_or(w.upto, |e| e.min(w.upto));
                let word = |value| Value::Word { value, bits: 64 };
                for t in (w.from..upto).filter(|t| t % 100 == 0) {
                    let beat = Id::new(KindId(0), t - t % 1000 + 10);
                    let half = Id::new(KindId(1), t - t % 1000 + 100);
                    let mark = Id::new(KindId(2), t - t % 1000 + 900);
                    match t % 1000 {
                        0 => ex.out.open(beat, None, beat.anchor - self.early),
                        100 => ex.out.open(half, (self.orphan == 0).then_some(beat), t),
                        500 => {
                            ex.out.set(half, FieldId(0), word(self.halves));
                            ex.out.close(half, t, Status::Complete);
                            self.halves += 1;
                        }
                        600 => ex.out.open(mark, None, t),
                        700 => ex.out.close(mark, t, Status::Complete),
                        800 => {
                            ex.out.set(beat, FieldId(0), word(self.beats));
                            ex.out.close(beat, t + 50 + self.long, Status::Complete);
                            self.beats += 1;
                        }
                        _ => {}
                    }
                }
                self.at = w.upto;
                ex.frontier(w.upto);
                if let Some(end) = w.end {
                    ex.finish(end);
                    return Pause::Finished;
                }
            }
            ex.request(Request::Window {
                from: self.at,
                upto: self.at + 100,
            });
            Pause::Input
        }

        fn save(&self) -> Option<Box<dyn Decoder>> {
            Some(Box::new(Counted { ..*self }))
        }

        fn write_state(&self, out: &mut Vec<u8>) -> bool {
            out.extend(self.at.to_le_bytes());
            out.extend(self.beats.to_le_bytes());
            out.extend(self.halves.to_le_bytes());
            out.extend(self.early.to_le_bytes());
            out.extend(self.long.to_le_bytes());
            out.extend(self.orphan.to_le_bytes());
            true
        }
    }

    /// Reads the wire 100 ticks a turn and writes its state, so a record holds checkpoints of it.
    /// A group opens at each thousandth tick and closes 850 later with its count, its thousand
    /// plus three. A member 100 past it links to it and closes at once, 50 later, while the group
    /// is still open. A mark is a point at each turn's end 500 past a thousand, closed in that turn.
    struct Linked {
        at: Tick,
    }

    impl Decoder for Linked {
        fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
            if let Some(w) = ex.reply() {
                // Nothing opens at or past the wire's end, which closes nothing.
                let upto = w.end.map_or(w.upto, |e| e.min(w.upto));
                for t in (w.from..upto).filter(|t| t % 100 == 0) {
                    let g = Id::new(KindId(0), t - t % 1000);
                    match t % 1000 {
                        0 => ex.out.open(g, None, t),
                        100 => {
                            let m = Id::new(KindId(1), t);
                            ex.out.open(m, None, t);
                            ex.out.link(m, LinkId(0), Ref::Own(g));
                            ex.out.close(m, t + 50, Status::Complete);
                        }
                        800 => {
                            let count = Value::Word {
                                value: (g.anchor / 1000 + 3) as u64,
                                bits: 64,
                            };
                            ex.out.set(g, FieldId(0), count);
                            ex.out.close(g, t + 50, Status::Complete);
                        }
                        _ => {}
                    }
                }
                if w.upto % 1000 == 500 && w.end.is_none() {
                    let m = Id::new(KindId(2), w.upto);
                    ex.out.open(m, None, w.upto);
                    ex.out.close(m, w.upto, Status::Complete);
                }
                self.at = w.upto;
                ex.frontier(w.upto);
                if let Some(end) = w.end {
                    ex.finish(end);
                    return Pause::Finished;
                }
            }
            ex.request(Request::Window {
                from: self.at,
                upto: self.at + 100,
            });
            Pause::Input
        }

        fn save(&self) -> Option<Box<dyn Decoder>> {
            Some(Box::new(Linked { at: self.at }))
        }

        fn write_state(&self, out: &mut Vec<u8>) -> bool {
            out.extend(self.at.to_le_bytes());
            true
        }
    }

    /// A member named, whose label reads a group still open when the member closes, and a member
    /// later, past a checkpoint after the group closes: the pass waits for the group before it
    /// restores past it. A mark named at a checkpoint's tick, closed in the turn before it, comes
    /// from the checkpoint before. What the record path gives is what a whole decode does.
    #[test]
    fn the_pass_restores_past_no_item_it_still_waits_for() {
        let tables = "[[decode]]\nid = \"linked\"\ndecoder = \"linked\"\nversion = 1\ninputs = { line = \"line\" }\n";
        let alias = "[[annotation]]\nid = \"a\"\nref = \"linked/member/1100\"\n";
        let case = Case::new("tickwave-annotations/1.1", &format!("{tables}{alias}"));
        let mut options = crate::record::tests::options();
        options.spacing = 4;
        let by = crate::record::Tables::Sidecar(&case.sidecar);
        let decoded = case.rec.with_file_name("d.tickwave");
        crate::record::write(&registry(), &case.rec, Some(&decoded), by, options).unwrap();
        let (mut file, _, footer) = crate::recording::read_footer(&decoded).unwrap();
        let (_, _, opened) = crate::record::placed(&mut file, &footer)
            .unwrap()
            .unwrap()
            .unwrap();
        let consumed: Vec<i64> = (opened.head.frames.iter())
            .flat_map(|f| f.checkpoints.iter().map(|e| e.consumed))
            .collect();
        assert!(
            consumed.iter().any(|c| (1900..3100).contains(c)),
            "{consumed:?}"
        );
        let mark = *consumed
            .iter()
            .find(|&&c| c > 2000 && c % 1000 == 500)
            .unwrap();
        let mark = format!("linked/mark/{mark}");
        let cite = ["linked/member/3100", &mark];
        let whole = case.decoded(&cite);
        assert_eq!(resolved(&whole, "a")["label"], "a member of 4");
        assert_eq!(whole.cited.len(), 2);
        let held = Case {
            rec: decoded,
            ..case
        }
        .decoded(&cite);
        assert!(held.from_record);
        assert_eq!(held.problems, whole.problems[..whole.problems.len() - 1]);
        assert_eq!(held.annotations, whole.annotations);
        assert_eq!(held.cited, whole.cited);
    }

    /// A member named alone, whose label reads a group still open when the member closes: from
    /// the record, the pass keeps on past the member until the group closes, and the label reads
    /// the group as a whole decode's does.
    #[test]
    fn the_pass_waits_for_the_group_a_member_found_links_to() {
        let tables = "[[decode]]\nid = \"linked\"\ndecoder = \"linked\"\nversion = 1\ninputs = { line = \"line\" }\n";
        let alias = "[[annotation]]\nid = \"a\"\nref = \"linked/member/1100\"\n";
        let case = Case::new("tickwave-annotations/1.1", &format!("{tables}{alias}"));
        let by = crate::record::Tables::Sidecar(&case.sidecar);
        let decoded = case.rec.with_file_name("d.tickwave");
        let options = crate::record::tests::options();
        crate::record::write(&registry(), &case.rec, Some(&decoded), by, options).unwrap();
        let whole = case.decoded(&[]);
        assert_eq!(resolved(&whole, "a")["label"], "a member of 4");
        let held = Case {
            rec: decoded,
            ..case
        }
        .decoded(&[]);
        assert!(held.from_record);
        assert_eq!(held.annotations, whole.annotations);
    }

    /// Two analyses by `Groups`: `groups` on `line`, whose source starts 1000 ticks into the
    /// axis, and `others` on `other`, whose source starts at its tick 0.
    const TABLES: &str = r#"
[[decode]]
id = "groups"
decoder = "groups"
version = 1
inputs = { line = "line" }

[[decode]]
id = "others"
decoder = "groups"
version = 1
inputs = { line = "other" }
"#;

    /// A recording and its sidecar, `body` after the sidecar's format and recording id.
    struct Case {
        _dir: tempfile::TempDir,
        rec: PathBuf,
        sidecar: PathBuf,
    }

    impl Case {
        fn new(format: &str, body: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let rec = dir.path().join("g.tickwave");
            recording(&rec, 1000);
            let (_, _, head) = crate::recording::read_footer(&rec).unwrap();
            let sidecar = dir.path().join("g.annotations.toml");
            let id = head.header.content_id;
            let text = format!("format = \"{format}\"\nrecording_id = \"{id}\"\n{body}");
            std::fs::write(&sidecar, text).unwrap();
            Case {
                _dir: dir,
                rec,
                sidecar,
            }
        }

        fn decoded(&self, cite: &[&str]) -> Decoded {
            let (_, _, head) = crate::recording::read_footer(&self.rec).unwrap();
            let (checked, files) =
                crate::sidecar::load_sidecar(&head.header, &self.rec, &self.sidecar).unwrap();
            let cite: Vec<String> = cite.iter().map(|&c| c.to_owned()).collect();
            decode(
                &registry(),
                &self.rec,
                &head,
                &files[0].1,
                &[],
                &checked,
                &cite,
                CHECK,
            )
            .unwrap()
        }

        /// What `check --json --decode` prints, and how it ends.
        fn printed(&self, cite: &[&str]) -> (Result<()>, serde_json::Value) {
            let (_, _, head) = crate::recording::read_footer(&self.rec).unwrap();
            let (checked, files) =
                crate::sidecar::load_sidecar(&head.header, &self.rec, &self.sidecar).unwrap();
            let cite: Vec<String> = cite.iter().map(|&c| c.to_owned()).collect();
            let mut out = vec![];
            let ended = crate::annotations::check_decoded(
                &registry(),
                &self.rec,
                &self.sidecar,
                &head,
                &files,
                &checked,
                true,
                false,
                &crate::annotations::Asked {
                    items: true,
                    cite: &cite,
                    persistence: &[],
                    decoded: &[],
                },
                &mut out,
            );
            (ended, serde_json::from_slice(&out).unwrap())
        }
    }

    fn resolved<'a>(d: &'a Decoded, id: &str) -> &'a serde_json::Value {
        (d.annotations.iter())
            .find(|a| a["id"] == id)
            .unwrap_or_else(|| panic!("no annotation {id}"))
    }

    #[test]
    fn an_alias_takes_its_items_span_channels_label_measure_and_values() {
        let case = Case::new(
            "tickwave-annotations/1.1",
            &format!(
                r#"{TABLES}
[[annotation]]
id = "two"
ref = "groups/group/100"
label = "two of them"
values = {{ asked = "2" }}

[[annotation]]
id = "by-hand"
start = 10
end = 20

[[annotation]]
id = "first"
ref = "others/member/200"
kind = "mine"
"#
            ),
        );
        let d = case.decoded(&[]);
        assert_eq!(d.problems, [NO_RECORD]);
        let ids: Vec<_> = d.annotations.iter().map(|a| a["id"].clone()).collect();
        assert_eq!(ids, ["two", "by-hand", "first"], "in sidecar order");
        assert_eq!(
            resolved(&d, "two"),
            &json!({
                "id": "two", "source": null, "ref": "groups/group/100",
                "start": 1100, "end": 2000, "channels": ["line"],
                "label": "two of them: 2 members", "kind": "group", "text": null, "paint": null,
                "measure": null, "values": { "asked": "2", "count": "2" },
            }),
            "the span on the axis, 1000 ticks after the timeline's"
        );
        assert_eq!(
            resolved(&d, "first"),
            &json!({
                "id": "first", "source": null, "ref": "others/member/200",
                "start": 200, "end": 300, "channels": ["other"],
                "label": "a member of 2", "kind": "mine", "text": null, "paint": null,
                "measure": { "channel": "other", "what": "duration" }, "values": null,
            }),
            "the label read through the group, the measure on the channel its port binds"
        );
    }

    #[test]
    fn an_alias_that_restates_a_value_of_its_item_is_a_problem() {
        let case = Case::new(
            "tickwave-annotations/1.1",
            &format!(
                r#"{TABLES}
[[annotation]]
id = "two"
ref = "groups/group/100"
values = {{ count = "2", asked = "2" }}
"#
            ),
        );
        let d = case.decoded(&[]);
        assert_eq!(
            d.problems,
            [
                "annotation \"two\": values: count is the item's own; an alias of a decoded \
                 item adds values, and restates none",
                NO_RECORD
            ]
        );
        assert_eq!(resolved(&d, "two")["start"], json!(null), "left unresolved");
    }

    #[test]
    fn a_ref_to_no_item_or_to_one_of_another_kind_is_a_problem() {
        let alias = |id: &str, to: &str| format!("[[annotation]]\nid = \"{id}\"\nref = \"{to}\"\n");
        let body = [
            alias("other-kind", "groups/group/200"),
            alias("none-there", "groups/member/250"),
            alias("no-such-kind", "groups/team/100"),
            alias("discriminated", "groups/member/200.1"),
            alias("fine", "groups/member/400"),
        ]
        .concat();
        let case = Case::new("tickwave-annotations/1.1", &format!("{TABLES}{body}"));
        let d = case.decoded(&[]);
        assert_eq!(
            d.problems,
            [
                "annotation \"other-kind\": ref groups/group/200: names a member, not a group",
                "annotation \"none-there\": ref groups/member/250: names no item",
                "annotation \"no-such-kind\": ref groups/team/100: groups has no kind \"team\"",
                "annotation \"discriminated\": ref groups/member/200.1: names no item",
                NO_RECORD,
            ]
        );
        assert_eq!(resolved(&d, "fine")["start"], 1400);
    }

    /// An alias that doesn't resolve stays among the annotations in its sidecar place, with a
    /// null source as a resolved one has: one naming no item of an analysis that binds, and one
    /// of an analysis that doesn't, where nothing binds.
    #[test]
    fn an_alias_that_does_not_resolve_keeps_its_place_with_a_null_source() {
        let nope = "[[decode]]\nid = \"gone\"\ndecoder = \"nope\"\nversion = 1\ninputs = { line = \"line\" }\n";
        for (tables, to) in [(TABLES, "groups/member/250"), (nope, "gone/group/100")] {
            let body = format!(
                "{tables}[[annotation]]\nid = \"a\"\nref = \"{to}\"\n\n\
                 [[annotation]]\nid = \"by-hand\"\nstart = 10\nend = 20\n"
            );
            let d = Case::new("tickwave-annotations/1.1", &body).decoded(&[]);
            let ids: Vec<_> = d.annotations.iter().map(|a| a["id"].clone()).collect();
            assert_eq!(ids, ["a", "by-hand"], "{to}: in sidecar order");
            assert_eq!(
                resolved(&d, "a"),
                &json!({
                    "id": "a", "source": null, "ref": to, "label": null, "kind": null,
                    "text": null, "paint": null, "values": null,
                }),
                "{to}"
            );
        }
    }

    #[test]
    fn an_analysis_that_does_not_bind_is_left_out_with_what_reads_it() {
        let case = Case::new(
            "tickwave-annotations/1.1",
            r#"
[[decode]]
id = "gone"
decoder = "nope"
version = 1
inputs = { line = "line" }

[[decode]]
id = "after"
decoder = "groups"
version = 1
inputs = { line = { analysis = "gone" } }

[[decode]]
id = "fast"
decoder = "groups"
version = 1
inputs = { line = "line" }
settings = { speed = 3 }

[[decode]]
id = "groups"
decoder = "groups"
version = 1
inputs = { line = "line" }

[[annotation]]
id = "lost"
ref = "gone/group/100"

[[annotation]]
id = "kept"
ref = "groups/group/100"
"#,
        );
        let d = case.decoded(&[]);
        assert_eq!(
            d.problems,
            [
                "decode \"gone\" does not bind: gone: no decoder nope of major version 1; this \
                 tickwave has no decoder of that name",
                "decode \"after\": reads \"gone\", which is left out",
                "decode \"fast\" does not bind: fast: the decoder declares no setting speed",
                "annotation \"lost\": ref gone/group/100: its analysis \"gone\" is left out",
                NO_RECORD,
            ]
        );
        assert_eq!(resolved(&d, "kept")["end"], 2000, "the rest still resolves");
    }

    #[test]
    fn a_citation_names_an_item_of_its_kind_with_or_without_aliases() {
        let cite = [
            "groups/group/100",
            "others/member/400",
            "groups/member/100",
            "groups/group/101",
            "jtag/scan/1",
            "groups/group",
            "groups/group/100.4294967296",
        ];
        for body in [
            "",
            "[[annotation]]\nid = \"a\"\nref = \"others/group/100\"\n",
        ] {
            let case = Case::new("tickwave-annotations/1.1", &format!("{TABLES}{body}"));
            let d = case.decoded(&cite);
            let cited = |c: &str, kind: &str, start, end| Cited {
                citation: c.into(),
                kind: kind.into(),
                start,
                end,
            };
            assert_eq!(
                d.cited,
                [
                    cited("groups/group/100", "group", 1100, 2000),
                    cited("others/member/400", "member", 400, 500),
                ]
            );
            let bad = Citation::parse("groups/group").unwrap_err();
            assert_eq!(
                d.problems,
                [
                    "--cite jtag/scan/1: no [[decode]] table in the sidecar is \"jtag\"".into(),
                    format!("--cite groups/group: {bad}"),
                    "--cite groups/member/100: names a group, not a member".into(),
                    "--cite groups/group/101: names no item".into(),
                    "--cite groups/group/100.4294967296: its discriminator isn't one groups gives"
                        .into(),
                    NO_RECORD.into(),
                ],
                "with {body:?}"
            );
        }
    }

    #[test]
    fn json_prints_the_annotations_resolved_and_with_cite_what_is_cited() {
        let body = "[[annotation]]\nid = \"a\"\nref = \"others/group/100\"\nlabel = \"x\"\n";
        let case = Case::new("tickwave-annotations/1.1", &format!("{TABLES}{body}"));
        let annotation = json!({
            "id": "a", "source": null, "ref": "others/group/100",
            "start": 100, "end": 1000, "channels": ["other"],
            "label": "x: 2 members", "kind": "group", "text": null, "paint": null,
            "measure": null, "values": { "count": "2" },
        });
        let (ended, printed) = case.printed(&[]);
        assert_eq!(
            printed,
            json!([annotation]),
            "an array, as without --decode"
        );
        assert!(ended.unwrap_err().is::<OnlyNoRecord>());
        let (ended, printed) = case.printed(&["groups/member/200", "groups/member/300"]);
        assert_eq!(
            printed,
            json!({
                "annotations": [annotation],
                "cited": [{
                    "citation": "groups/member/200", "kind": "member", "start": 1200, "end": 1300,
                }],
            })
        );
        let ended = ended.unwrap_err();
        assert!(!ended.is::<OnlyNoRecord>());
        assert_eq!(ended.to_string(), "2 problems");
    }

    #[test]
    fn a_file_with_no_decode_table_checks_with_decode_as_without() {
        let body = "[[annotation]]\nid = \"a\"\nstart = 10\nend = 20\nlabel = \"by hand\"\n";
        for format in ["tickwave-annotations/1", "tickwave-annotations/1.1"] {
            let case = Case::new(format, body);
            let check = |decode| {
                let mut out = vec![];
                crate::annotations::check_annotations(
                    &case.rec,
                    &case.sidecar,
                    true,
                    decode,
                    false,
                    &[],
                    &[],
                    &mut out,
                )
                .map(|()| String::from_utf8(out).unwrap())
            };
            let without = check(false).unwrap();
            assert_eq!(check(true).unwrap(), without, "{format}");
            assert!(without.contains("by hand"));
            assert!(case.decoded(&[]).problems.is_empty(), "{format}");
        }
        // With a table, through the decoders `check` runs: --decode decodes, and finds no record.
        let swd = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
                   inputs = { SWCLK = \"other\", SWDIO = \"other\" }\n";
        let case = Case::new("tickwave-annotations/1.1", &format!("{swd}{body}"));
        let check = |decode| {
            crate::annotations::check_annotations(
                &case.rec,
                &case.sidecar,
                true,
                decode,
                false,
                &[],
                &[],
                &mut vec![],
            )
        };
        check(false).unwrap();
        assert!(check(true).unwrap_err().is::<OnlyNoRecord>());
    }

    /// Of 60 items, 5 of them groups, the pass holds the three named and the groups they link
    /// to: 2000 holds 2300 and links from it, 1000 only holds 1940, and 4000 only links from 3960.
    #[test]
    fn the_pass_holds_the_items_named_and_the_closed_items_their_labels_read() {
        let rows = "[[decode]]\nid = \"rows\"\ndecoder = \"rows\"\nversion = 1\n\
                    inputs = { line = \"other\" }\n";
        let alias = |c: &str| format!("{rows}[[annotation]]\nid = \"c\"\nref = \"{c}\"\n");
        let case = Case::new("tickwave-annotations/1.1", &alias("rows/member/2300"));
        let d = case.decoded(&["rows/member/1940", "rows/member/3960"]);
        assert_eq!(d.problems, [NO_RECORD]);
        assert_eq!(resolved(&d, "c")["label"], "a member of 9");
        let ends: Vec<_> = d.cited.iter().map(|c| c.end).collect();
        assert_eq!(ends, [2020, 3970]);
        assert_eq!(d.held, 6, "three members and their three groups");
        // The labels of what is cited, as an alias of each reads them.
        for c in ["rows/member/1940", "rows/member/3960"] {
            let case = Case::new("tickwave-annotations/1.1", &alias(c));
            assert_eq!(
                resolved(&case.decoded(&[]), "c")["label"],
                "a member of 9",
                "{c}"
            );
        }
    }

    /// The citations of the items of `kinds` a whole decode of `rec` with `tables` gives.
    fn citations(rec: &Path, tables: &str, kinds: &str) -> Vec<String> {
        items(rec, tables, kinds)
            .into_iter()
            .map(|(c, _)| c)
            .collect()
    }

    /// `citations`, each with the item's end.
    fn items(rec: &Path, tables: &str, kinds: &str) -> Vec<(String, i64)> {
        let asked = crate::decode::Asked {
            kinds: kinds.split(',').map(str::to_owned).collect(),
            json: true,
            ..Default::default()
        };
        let mut out = vec![];
        let recipe = Recipe::parse(tables).unwrap();
        crate::decode::decode(&swd_registry(), rec, recipe, &asked, &mut out).unwrap();
        (String::from_utf8(out).unwrap().lines())
            .map(|l| {
                let v: serde_json::Value = serde_json::from_str(l).unwrap();
                let citation = v["citation"].as_str().unwrap().to_owned();
                (citation, v["end"].as_i64().unwrap())
            })
            .collect()
    }

    fn swd_registry() -> Registry {
        escapement_tickwave_decoders::recipe::registry()
    }

    /// Three SWD sessions, a sidecar of their tables beside them, and the check of its
    /// aliases and `cite` with `body` after the tables.
    fn swd_case(body: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let rec = dir.path().join("s.tickwave");
        crate::record::tests::swd(&rec, &[60, 90, 40]);
        let tables = crate::record::tests::TABLES;
        let sidecar = crate::record::tests::sidecar(&rec, &format!("{tables}{body}"));
        (dir, rec, sidecar)
    }

    fn swd_decoded(rec: &Path, sidecar: &Path, cite: &[String]) -> Decoded {
        let (_, _, head) = crate::recording::read_footer(rec).unwrap();
        let (checked, files) = crate::sidecar::load_sidecar(&head.header, rec, sidecar).unwrap();
        decode(
            &swd_registry(),
            rec,
            &head,
            &files[0].1,
            &[],
            &checked,
            cite,
            CHECK,
        )
        .unwrap()
    }

    /// The anchor a citation names.
    fn anchor(citation: &str) -> i64 {
        citation.rsplit('/').next().unwrap().parse().unwrap()
    }

    /// With a current record, a session comes from it and the other items from its checkpoints,
    /// as a whole decode gives them. Every item named is in the last session, so the pass jumps
    /// past the first two, and stops once it has them.
    #[test]
    fn a_current_record_resolves_what_a_whole_decode_does_and_decodes_less() {
        let dir = tempfile::tempdir().unwrap();
        let rec = dir.path().join("s.tickwave");
        crate::record::tests::swd(&rec, &[60, 90, 150]);
        let tables = crate::record::tests::TABLES;
        let sessions = citations(&rec, tables, "sessions/session");
        assert_eq!(sessions.len(), 3);
        let last = |kinds: &str| -> Vec<String> {
            let all = citations(&rec, tables, kinds);
            all.into_iter()
                .filter(|c| anchor(c) >= anchor(&sessions[2]))
                .collect()
        };
        let (reads, transfers, grouped) = (
            last("adi/dp-read"),
            last("swd/transfer"),
            last("sessions/transfer"),
        );
        // The record, written into a copy, and the transfer just before one of its checkpoints.
        let decoded = dir.path().join("d.tickwave");
        let recipe = dir.path().join("r.toml");
        fs::write(&recipe, tables).unwrap();
        let options = crate::record::tests::options();
        let by = crate::record::Tables::Recipe(&recipe);
        crate::record::write(&swd_registry(), &rec, Some(&decoded), by, options).unwrap();
        let (mut file, _, footer) = crate::recording::read_footer(&decoded).unwrap();
        let (_, _, opened) = crate::record::placed(&mut file, &footer)
            .unwrap()
            .unwrap()
            .unwrap();
        let consumed: Vec<i64> = (opened.head.frames.iter())
            .flat_map(|f| f.checkpoints.iter().map(|e| e.consumed))
            .collect();
        // Inside the session: its last transfer closes only at the next clock.
        let inside = anchor(&transfers[10])..anchor(&transfers[transfers.len() - 5]);
        let at = *consumed.iter().find(|c| inside.contains(c)).unwrap();
        let edge = (transfers.iter()).rfind(|t| anchor(t) < at).unwrap();
        // A part that closes just before that checkpoint, so only one before it holds it.
        let acks = items(&rec, tables, "swd/ack");
        let (ack, _) = (acks.iter())
            .filter(|(_, end)| *end <= at)
            .max_by_key(|(c, _)| anchor(c))
            .unwrap();
        assert!(
            at - anchor(ack) < 1000,
            "within a transfer of the checkpoint"
        );
        let alias = |id: &str, to: &str| format!("[[annotation]]\nid = \"{id}\"\nref = \"{to}\"\n");
        let body = [
            alias("second", &sessions[1]),
            alias("read", &reads[0]),
            alias("late", &transfers[transfers.len() * 3 / 5]),
            alias("grouped", &grouped[grouped.len() / 2]),
            alias("edge", edge),
            alias("ack", ack),
        ]
        .concat();
        let sidecar = crate::record::tests::sidecar(&rec, &format!("{tables}{body}"));
        let none = format!("swd/transfer/{}", anchor(&transfers[2]) + 1);
        let wrong = transfers[3].replace("transfer", "data");
        let cite = [transfers[1].clone(), none, wrong];
        let whole = swd_decoded(&rec, &sidecar, &cite);
        assert_eq!(whole.problems.last().map(String::as_str), Some(NO_RECORD));
        assert!(!whole.from_record);
        let held = swd_decoded(&decoded, &sidecar, &cite);
        assert!(held.from_record);
        assert_eq!(held.problems, whole.problems[..whole.problems.len() - 1]);
        assert_eq!(held.annotations, whole.annotations);
        assert_eq!(held.cited, whole.cited);
        assert!(
            held.steps * 2 < whole.steps,
            "{} steps from the record, {} whole",
            held.steps,
            whole.steps
        );
        // Citing SWD's items alone, the pass still restores whole chains from the record. The
        // first cited is the acknowledge, so the pass starts from the checkpoint before it.
        let plain = crate::record::tests::sidecar(&rec, tables);
        let cite = [ack.clone(), transfers[transfers.len() / 2].clone()];
        let whole = swd_decoded(&rec, &plain, &cite);
        let held = swd_decoded(&decoded, &plain, &cite);
        assert_eq!(held.cited, whole.cited);
        assert_eq!(held.cited.len(), 2);
        assert!(
            held.steps * 2 < whole.steps,
            "{} and {}",
            held.steps,
            whole.steps
        );
    }

    /// A record of analyses with no checkpoints, nor summaries: the pass runs from the start, and
    /// stops only once each named item has closed or can't come, as a whole decode finds them.
    #[test]
    fn with_a_record_and_no_checkpoints_the_pass_finds_what_a_whole_decode_does() {
        let body = format!(
            "{TABLES}\n[[annotation]]\nid = \"two\"\nref = \"groups/group/100\"\n\
             \n[[annotation]]\nid = \"first\"\nref = \"others/member/200\"\n"
        );
        let case = Case::new("tickwave-annotations/1.1", &body);
        let cite = ["groups/group/100", "others/member/400", "groups/group/101"];
        let whole = case.decoded(&cite);
        let options = crate::record::tests::options();
        let tables = crate::record::Tables::Sidecar(&case.sidecar);
        crate::record::write(&registry(), &case.rec, None, tables, options).unwrap();
        let held = case.decoded(&cite);
        assert!(held.from_record);
        assert_eq!(held.problems, whole.problems[..whole.problems.len() - 1]);
        assert_eq!(held.annotations, whole.annotations);
        assert_eq!(held.cited, whole.cited);
        assert_eq!(held.cited.len(), 2);
    }

    /// A record whose stamps match and one of whose summaries its schema refuses: broken, its own
    /// problem, exiting 4 where it is the only one, and the check decodes the whole recording.
    #[test]
    fn a_broken_record_is_its_own_problem_and_the_check_decodes_the_whole_recording() {
        let (_d, rec, sidecar) = swd_case("");
        let tables = crate::record::tests::TABLES;
        let recipe = Recipe::parse(tables).unwrap();
        let options = crate::record::tests::options();
        let open = Recording::open(Arc::new(fs::File::open(&rec).unwrap()), Cache::new(CACHE));
        let open = Arc::new(open.unwrap());
        let w = escapement_tickwave_decode::record::write_with(
            &open,
            &recipe,
            &swd_registry(),
            options,
        )
        .unwrap();
        let mut head = w.head.clone();
        let sessions = head
            .analyses
            .iter()
            .position(|a| a.id == "sessions")
            .unwrap();
        head.analyses[sessions].summaries[0]
            .fields
            .push(rec::Field {
                field: 63,
                value: rec::Value::Flag(true),
                span: None,
                driver: None,
            });
        let (payload, _) = rec::payload(&head, &w.density, &w.chains).unwrap();
        crate::record::tests::with_record(&rec, Some(&rec::record(&payload)));
        let cite = vec![citations(&rec, tables, "swd/transfer")[5].clone()];
        let d = swd_decoded(&rec, &sidecar, &cite);
        assert!(!d.from_record);
        let [only] = &d.problems[..] else {
            panic!("{:?}", d.problems)
        };
        assert!(
            only.starts_with("broken decode record: analysis \"sessions\""),
            "{only}"
        );
        assert_eq!(record_exit(only), Some(BROKEN_RECORD_EXIT));
        assert_eq!(d.cited.len(), 1);
        let (_, _, head) = crate::recording::read_footer(&rec).unwrap();
        let (checked, files) = crate::sidecar::load_sidecar(&head.header, &rec, &sidecar).unwrap();
        let ended = crate::annotations::check_decoded(
            &swd_registry(),
            &rec,
            &sidecar,
            &head,
            &files,
            &checked,
            false,
            false,
            &crate::annotations::Asked {
                items: true,
                cite: &cite,
                persistence: &[],
                decoded: &[],
            },
            &mut vec![],
        );
        let ended = ended.unwrap_err();
        assert_eq!(ended.downcast_ref::<crate::Exit>().map(|e| e.0), Some(4));
    }

    /// A record current by its stamps, a checkpoint of which doesn't restore: the pass decodes on
    /// from where it is, the record broken its one problem, and finds what a whole decode does.
    #[test]
    fn a_checkpoint_that_does_not_restore_in_the_pass_leaves_it_decoding_on() {
        let (_d, rec, sidecar) = swd_case("");
        let tables = crate::record::tests::TABLES;
        let recipe = Recipe::parse(tables).unwrap();
        let options = crate::record::tests::options();
        let open = Recording::open(Arc::new(fs::File::open(&rec).unwrap()), Cache::new(CACHE));
        let open = Arc::new(open.unwrap());
        let mut w = escapement_tickwave_decode::record::write_with(
            &open,
            &recipe,
            &swd_registry(),
            options,
        )
        .unwrap();
        let consumed: Vec<i64> = (w.chains[0].checkpoints.iter()).map(|c| c.0).collect();
        let k = consumed.len() / 2;
        let (at, _, bytes) = &mut w.chains[0].checkpoints[k];
        let mut cut = rec::decode_checkpoint(bytes, *at).unwrap();
        cut.analyses[0].decoder.truncate(1);
        *bytes = rec::encode_checkpoint(&cut, *at).unwrap();
        let (payload, _) = rec::payload(&w.head, &w.density, &w.chains).unwrap();
        let whole = {
            let transfers = citations(&rec, tables, "swd/transfer");
            let past = (transfers.iter())
                .find(|t| {
                    anchor(t) > consumed[k] && consumed.get(k + 1).is_none_or(|n| anchor(t) < *n)
                })
                .unwrap()
                .clone();
            let cite = vec![past];
            (swd_decoded(&rec, &sidecar, &cite), cite)
        };
        crate::record::tests::with_record(&rec, Some(&rec::record(&payload)));
        let (whole, cite) = whole;
        let held = swd_decoded(&rec, &sidecar, &cite);
        assert!(held.from_record);
        let [only] = &held.problems[..] else {
            panic!("{:?}", held.problems)
        };
        assert!(
            only.starts_with("broken decode record: its checkpoint at"),
            "{only}"
        );
        assert_eq!(held.cited, whole.cited);
        assert_eq!(held.cited.len(), 1);
    }

    #[test]
    fn a_stale_record_is_the_problem_and_the_check_decodes_the_whole_recording() {
        let (_d, rec, sidecar) = swd_case("");
        let tables = crate::record::Tables::Sidecar(&sidecar);
        let options = crate::record::tests::options();
        crate::record::write(&swd_registry(), &rec, None, tables, options).unwrap();
        let text = fs::read_to_string(&sidecar).unwrap();
        fs::write(&sidecar, text + "settings = { pause = \"30 ms\" }\n").unwrap();
        let cite = vec![citations(&rec, crate::record::tests::TABLES, "swd/transfer")[5].clone()];
        let d = swd_decoded(&rec, &sidecar, &cite);
        assert!(!d.from_record);
        let [only] = &d.problems[..] else {
            panic!("{:?}", d.problems)
        };
        assert!(
            record_exit(only) == Some(NO_RECORD_EXIT) && only.contains("\"sessions\""),
            "{only}"
        );
        assert_eq!(d.cited.len(), 1);
    }

    #[test]
    fn no_decode_record_is_its_own_problem_where_everything_else_checks() {
        let case = Case::new("tickwave-annotations/1.1", TABLES);
        let d = case.decoded(&[]);
        assert_eq!(
            d.problems,
            [NO_RECORD],
            "with nothing named, the tables bind"
        );
        let (ended, _) = case.printed(&["groups/group/100"]);
        let ended = ended.unwrap_err();
        assert!(ended.is::<OnlyNoRecord>(), "{ended}");
        assert_eq!(ended.to_string(), NO_RECORD);
    }

    /// `decode`, as `how` says, of `rec` and `sidecar` with `registry`.
    fn decoded_as(
        registry: &Registry,
        rec: &Path,
        sidecar: &Path,
        cite: &[String],
        how: How,
    ) -> Decoded {
        let (_, _, head) = crate::recording::read_footer(rec).unwrap();
        let (checked, files) = crate::sidecar::load_sidecar(&head.header, rec, sidecar).unwrap();
        let hand = &files[0].1;
        decode(registry, rec, &head, hand, &[], &checked, cite, how).unwrap()
    }

    /// The exit status `annotations check --decode --full` ends with: 0, 3 or 4, or 1 for any
    /// other problem.
    fn full_exit(registry: &Registry, rec: &Path, sidecar: &Path, cite: &[String]) -> u8 {
        full_check(registry, rec, sidecar, cite, false).0
    }

    /// `full_exit`, and what the check prints, with `--json` where `json`.
    fn full_check(
        registry: &Registry,
        rec: &Path,
        sidecar: &Path,
        cite: &[String],
        json: bool,
    ) -> (u8, Vec<u8>) {
        let (_, _, head) = crate::recording::read_footer(rec).unwrap();
        let (checked, files) = crate::sidecar::load_sidecar(&head.header, rec, sidecar).unwrap();
        let mut out = vec![];
        let ended = crate::annotations::check_decoded(
            registry,
            rec,
            sidecar,
            &head,
            &files,
            &checked,
            json,
            true,
            &crate::annotations::Asked {
                items: true,
                cite,
                persistence: &[],
                decoded: &[],
            },
            &mut out,
        );
        let status = match ended {
            Ok(()) => 0,
            Err(e) if e.is::<OnlyNoRecord>() => NO_RECORD_EXIT,
            Err(e) => e.downcast_ref::<crate::Exit>().map_or(1, |e| e.0),
        };
        (status, out)
    }

    /// The tables of one analysis by `Counted`.
    const COUNTED: &str = "[[decode]]\nid = \"counted\"\ndecoder = \"counted\"\nversion = 1\ninputs = { line = \"line\" }\n";

    /// Writes into `case`'s recording a record of `COUNTED`, a checkpoint every 4 units, whose
    /// latest checkpoint before each anchor of `edits` is changed: a word of its state raised by
    /// one, or, for none, its state cut to one byte, which doesn't restore.
    fn sabotaged(case: &Case, edits: &[(i64, Option<usize>)]) {
        let recipe = Recipe::parse(COUNTED).unwrap();
        let mut options = crate::record::tests::options();
        options.spacing = 4;
        let file = fs::File::open(&case.rec).unwrap();
        let open = Arc::new(Recording::open(Arc::new(file), Cache::new(CACHE)).unwrap());
        let mut w =
            escapement_tickwave_decode::record::write_with(&open, &recipe, &registry(), options)
                .unwrap();
        for &(anchor, word) in edits {
            let (at, _, bytes) = (w.chains[0].checkpoints.iter_mut())
                .rfind(|c| c.0 < anchor)
                .unwrap();
            assert!(*at > anchor - 1000, "after the thousand before, at {at}");
            let mut cut = rec::decode_checkpoint(bytes, *at).unwrap();
            let state = &mut cut.analyses[0].decoder;
            match word {
                Some(k) => {
                    let n = u64::from_le_bytes(state[k * 8..k * 8 + 8].try_into().unwrap());
                    state[k * 8..k * 8 + 8].copy_from_slice(&(n + 1).to_le_bytes());
                }
                None => state.truncate(1),
            }
            *bytes = rec::encode_checkpoint(&cut, *at).unwrap();
        }
        let (payload, _) = rec::payload(&w.head, &w.density, &w.chains).unwrap();
        crate::record::tests::with_record(&case.rec, Some(&rec::record(&payload)));
    }

    /// `--full` with a current record: the last session and one of its groups, each a summary
    /// with its parts, and a transfer and a group's member past several checkpoints, as the record
    /// gives them and as a pass from the start does, the same whole. The check passes.
    #[test]
    fn full_finds_the_record_and_a_pass_from_the_start_give_each_item_whole_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let rec = dir.path().join("s.tickwave");
        crate::record::tests::swd(&rec, &[60, 90, 150]);
        let tables = crate::record::tests::TABLES;
        let sessions = citations(&rec, tables, "sessions/session");
        let last = |kinds: &str| -> Vec<String> {
            (citations(&rec, tables, kinds).into_iter())
                .filter(|c| anchor(c) >= anchor(&sessions[2]))
                .collect()
        };
        let (groups, transfers, members) = (
            last("sessions/group"),
            last("swd/transfer"),
            last("sessions/transfer"),
        );
        let alias = |id: &str, to: &str| format!("[[annotation]]\nid = \"{id}\"\nref = \"{to}\"\n");
        let body = [
            alias("session", &sessions[2]),
            alias("group", &groups[0]),
            alias("member", &members[members.len() / 2]),
        ]
        .concat();
        let sidecar = crate::record::tests::sidecar(&rec, &format!("{tables}{body}"));
        let by = crate::record::Tables::Sidecar(&sidecar);
        let options = crate::record::tests::options();
        crate::record::write(&swd_registry(), &rec, None, by, options).unwrap();
        let (mut file, _, footer) = crate::recording::read_footer(&rec).unwrap();
        let (_, _, opened) = crate::record::placed(&mut file, &footer)
            .unwrap()
            .unwrap()
            .unwrap();
        let late = &transfers[transfers.len() * 4 / 5];
        let before = (opened.head.frames.iter())
            .flat_map(|f| f.checkpoints.iter())
            .filter(|e| e.consumed < anchor(late))
            .count();
        assert!(before >= 3, "{late} past {before} checkpoints");
        let cite = vec![late.clone()];
        let a = decoded_as(&swd_registry(), &rec, &sidecar, &cite, FROM_RECORD);
        let b = decoded_as(&swd_registry(), &rec, &sidecar, &cite, BY_PASS);
        assert!(a.from_record && !b.from_record);
        assert_eq!(a.problems, Vec::<String>::new());
        assert_eq!(compared(&a, &b), Vec::<String>::new());
        assert_eq!(a.items.len(), 4);
        let parts = |d: &Decoded, c: &str| d.items[c].parts.len();
        for d in [&a, &b] {
            assert!(parts(d, &sessions[2]) >= 1, "the session's groups");
            assert!(parts(d, &groups[0]) > 10, "the group's transfers");
        }
        // The first two sessions, near half the transfers, aren't decoded again.
        assert!(
            a.steps * 4 < b.steps * 3,
            "{} steps from the record, {} by the pass",
            a.steps,
            b.steps
        );
        let (status, out) = full_check(&swd_registry(), &rec, &sidecar, &cite, true);
        assert_eq!(status, 0, "with --json");
        let printed: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(printed["annotations"].as_array().map(Vec::len), Some(3));
    }

    /// A record one of whose checkpoints restores with a count off by one: `annotations check
    /// --decode` takes the beat after it from the record as it is, and `--full` finds the pass from
    /// the start gives it another count, and exits 4 naming the beat and its field. With only the
    /// halves' count off, it names the beat's part and its field; with an offset off, the beat's
    /// start or end; with the flag set, the half's parent. With another problem besides, it exits
    /// 1.
    #[test]
    fn full_catches_a_checkpoint_that_restores_to_another_result() {
        let (beat, half) = ("counted/beat/3010", "counted/half/3100");
        for (word, cited, why) in [
            (1, beat, "field count: 4 from the record, 3 from the pass"),
            (
                2,
                beat,
                "its part counted/half/3100: field count: 4 from the record, 3 from the pass",
            ),
            (3, beat, "start: 3009 from the record, 3010 from the pass"),
            (4, beat, "end: 3851 from the record, 3850 from the pass"),
            (
                5,
                half,
                "parent: none from the record, counted/beat/3010 from the pass",
            ),
        ] {
            let case = Case::new("tickwave-annotations/1.1", COUNTED);
            sabotaged(&case, &[(anchor(cited), Some(word))]);
            let cite = vec![cited.to_owned()];
            let held = case.decoded(&[cited]);
            assert!(held.from_record);
            assert_eq!(held.problems, Vec::<String>::new(), "the record as it is");
            let a = decoded_as(&registry(), &case.rec, &case.sidecar, &cite, FROM_RECORD);
            let b = decoded_as(&registry(), &case.rec, &case.sidecar, &cite, BY_PASS);
            assert_eq!(compared(&a, &b), [format!("{DIFFERS}{cited}: {why}")]);
            assert_eq!(full_exit(&registry(), &case.rec, &case.sidecar, &cite), 4);
            let none = vec![cited.to_owned(), "counted/beat/3500".to_owned()];
            assert_eq!(full_exit(&registry(), &case.rec, &case.sidecar, &none), 1);
        }
    }

    /// A difference and a broken record are tickwave's faults both, so `--full` exits 4 where they
    /// are the only problems: a checkpoint restores with a count off by one, and a later one
    /// doesn't restore. With `--json` it exits as without, and prints the annotations and the
    /// citations as JSON.
    #[test]
    fn full_exits_4_on_a_difference_with_a_broken_record_and_with_json() {
        let case = Case::new("tickwave-annotations/1.1", COUNTED);
        sabotaged(&case, &[(3010, Some(1)), (4010, None)]);
        let cite = vec![
            "counted/beat/3010".to_owned(),
            "counted/beat/4010".to_owned(),
        ];
        let a = decoded_as(&registry(), &case.rec, &case.sidecar, &cite, FROM_RECORD);
        let [broken] = &a.problems[..] else {
            panic!("{:?}", a.problems)
        };
        assert_eq!(record_exit(broken), Some(BROKEN_RECORD_EXIT), "{broken}");
        let b = decoded_as(&registry(), &case.rec, &case.sidecar, &cite, BY_PASS);
        assert!(!compared(&a, &b).is_empty());
        for json in [false, true] {
            let (status, out) = full_check(&registry(), &case.rec, &case.sidecar, &cite, json);
            assert_eq!(status, 4, "with --json: {json}");
            if json {
                let printed: serde_json::Value = serde_json::from_slice(&out).unwrap();
                assert_eq!(
                    printed["cited"].as_array().map(Vec::len),
                    Some(2),
                    "{printed}"
                );
                assert!(printed["annotations"].is_array(), "{printed}");
            }
        }
    }

    /// A mark lies before its anchor, which the host allows: an alias of it and a citation of
    /// one are each missing, saying the item doesn't hold its anchor, from a pass and from the
    /// record, which holds the mark as a summary.
    #[test]
    fn an_item_that_does_not_hold_its_anchor_resolves_to_nothing() {
        let alias = "[[annotation]]\nid = \"m\"\nref = \"counted/mark/3900\"\n";
        let case = Case::new("tickwave-annotations/1.1", &format!("{COUNTED}{alias}"));
        let why = |s: i64| {
            format!(
                "the item there doesn't hold its anchor: it lies over {s}..{} of its timeline",
                s + 100
            )
        };
        let wanted = [
            format!("annotation \"m\": ref counted/mark/3900: {}", why(3600)),
            format!("--cite counted/mark/2900: {}", why(2600)),
        ];
        let passed = case.decoded(&["counted/mark/2900"]);
        assert!(!passed.from_record);
        assert_eq!(
            passed.problems,
            [&wanted[..], &[NO_RECORD.to_owned()]].concat()
        );
        sabotaged(&case, &[]);
        let held = case.decoded(&["counted/mark/2900"]);
        assert!(held.from_record);
        assert_eq!(held.problems, wanted);
    }

    /// A record whose summary of a group holds another count than the decoders give: `--full`
    /// names the group, cited, and the session it is a part of, each from the record as it is.
    #[test]
    fn full_catches_a_summary_the_record_holds_otherwise() {
        let (_d, rec, sidecar) = swd_case("");
        let tables = crate::record::tests::TABLES;
        let (sessions, groups) = (
            citations(&rec, tables, "sessions/session"),
            citations(&rec, tables, "sessions/group"),
        );
        let registry = swd_registry();
        let schema = &registry.find("swd-sessions", 1).unwrap().definition.schema;
        let group = schema.kind_id("group").unwrap();
        let count = (schema.kind(group).unwrap().fields.iter())
            .position(|f| f.name.as_ref() == "count")
            .unwrap() as u16;
        let recipe = Recipe::parse(tables).unwrap();
        let file = fs::File::open(&rec).unwrap();
        let open = Arc::new(Recording::open(Arc::new(file), Cache::new(CACHE)).unwrap());
        let options = crate::record::tests::options();
        let mut w =
            escapement_tickwave_decode::record::write_with(&open, &recipe, &registry, options)
                .unwrap();
        let k = (w.head.analyses.iter())
            .position(|a| a.id == "sessions")
            .unwrap();
        let item = (w.head.analyses[k].summaries.iter_mut())
            .find(|i| i.id.kind == group.0 && i.id.anchor == anchor(&groups[0]))
            .unwrap();
        let field = item.fields.iter_mut().find(|f| f.field == count).unwrap();
        let rec::Value::Word { value, .. } = &mut field.value else {
            panic!("{:?}", field.value)
        };
        let n = *value;
        *value += 1;
        let (payload, _) = rec::payload(&w.head, &w.density, &w.chains).unwrap();
        crate::record::tests::with_record(&rec, Some(&rec::record(&payload)));
        let cite = vec![sessions[0].clone(), groups[0].clone()];
        let a = decoded_as(&registry, &rec, &sidecar, &cite, FROM_RECORD);
        let b = decoded_as(&registry, &rec, &sidecar, &cite, BY_PASS);
        assert!(a.from_record);
        assert_eq!(a.problems, Vec::<String>::new(), "the record as it is");
        let why = format!("field count: {} from the record, {n} from the pass", n + 1);
        assert_eq!(
            compared(&a, &b),
            [
                format!("{DIFFERS}{}: {why}", groups[0]),
                format!("{DIFFERS}{}: its part {}: {why}", sessions[0], groups[0]),
            ]
        );
        assert_eq!(full_exit(&registry, &rec, &sidecar, &cite), 4);
    }

    /// Two items whose fields hold distinct values that print alike: unknown for two reasons, a
    /// word of two widths in grouped notation, bits of two lengths over the same bytes, two names
    /// past the field's list, and one driven where the other isn't. `--full` names each field,
    /// giving the fields themselves where their texts match, and the text where it differs.
    #[test]
    fn full_compares_values_not_the_text_they_print() {
        use escapement_tickwave_decode::{Field, Reason, Role};
        let schema = Schema::new(vec![KindDecl::new("thing").with_fields(vec![
            field("why", FieldType::Word { bits: 8 }),
            field("count", FieldType::Word { bits: 32 }).in_notation(Notation::Grouped),
            field("raw", FieldType::Bits { max: 16 }),
            field("which", FieldType::Name(vec![name("a")])),
            field("plain", FieldType::Word { bits: 8 }).in_notation(Notation::Decimal),
        ])]);
        let id = Id::new(KindId(0), 100);
        let decoded = |fields: Vec<Field>| {
            let mut item = Item::new(id, 100);
            item.end = Some(200);
            item.status = Some(Status::Complete);
            item.fields = fields;
            let whole = Whole {
                analysis: "t".into(),
                item,
                parts: BTreeMap::new(),
            };
            Decoded {
                items: BTreeMap::from([("t/thing/100".to_owned(), whole)]),
                schemas: BTreeMap::from([("t".to_owned(), schema.clone())]),
                ..Decoded::default()
            }
        };
        let one = |f: u16, value: Value| vec![Field::new(FieldId(f), value)];
        let unknown = |r: u16| Value::Unknown {
            reason: Reason(r),
            needs: None,
        };
        let bits = |n: u32| Value::Bits {
            bytes: vec![0xA5, 0x01].into(),
            bits: n,
        };
        let driven = {
            let mut f = Field::new(FieldId(4), Value::Word { value: 7, bits: 8 });
            f.driver = Some(Role(0));
            vec![f]
        };
        let debug = |x: &[Field]| format!("{:?}", x.first());
        let rows: Vec<(Vec<Field>, Vec<Field>, &str, bool)> = vec![
            (one(0, unknown(0)), one(0, unknown(1)), "why", true),
            (
                one(1, Value::Word { value: 5, bits: 16 }),
                one(1, Value::Word { value: 5, bits: 32 }),
                "count",
                true,
            ),
            (one(2, bits(9)), one(2, bits(10)), "raw", true),
            (
                one(3, Value::Name(5)),
                one(3, Value::Name(6)),
                "which",
                true,
            ),
            (
                driven.clone(),
                one(4, Value::Word { value: 7, bits: 8 }),
                "plain",
                true,
            ),
            (
                one(4, Value::Word { value: 1, bits: 8 }),
                one(4, Value::Word { value: 2, bits: 8 }),
                "plain",
                false,
            ),
        ];
        for (a, b, which, alike) in rows {
            let (x, y) = match alike {
                true => (debug(&a), debug(&b)),
                false => ("1".to_owned(), "2".to_owned()),
            };
            let why = format!("field {which}: {x} from the record, {y} from the pass");
            assert_eq!(
                compared(&decoded(a), &decoded(b)),
                [format!("{DIFFERS}t/thing/100: {why}")]
            );
        }
    }

    /// Without a record, `--full` has nothing to compare: the check decodes once, from the start,
    /// and exits 3 as `--decode` does.
    #[test]
    fn full_without_a_record_exits_as_decode_does() {
        let case = Case::new("tickwave-annotations/1.1", COUNTED);
        let cite = vec!["counted/beat/3010".to_owned()];
        let a = decoded_as(&registry(), &case.rec, &case.sidecar, &cite, FROM_RECORD);
        assert!(!a.from_record);
        assert_eq!(a.problems, [NO_RECORD]);
        assert_eq!(full_exit(&registry(), &case.rec, &case.sidecar, &cite), 3);
    }
}
