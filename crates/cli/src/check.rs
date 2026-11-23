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
use escapement_tickwave_decode::{
    AnalysisId, HostOptions, Id, Item, KindId, Ref, Schema, Value, citation,
};
use escapement_tickwave_format::annotations::{
    self, Annotation, Checked, Citation, Included, Measure, MeasureKind,
};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::{Cache, Recording};
use serde::Serialize;
use tracing::info_span;
use tracing_indicatif::span_ext::IndicatifSpanExt;

/// What the decoded blocks may hold, in bytes, as a view's cache.
const CACHE: usize = 64 << 20;
/// Host steps between moves of the progress bar.
const STEPS_A_BAR: u64 = 4096;

/// The problem a check reports until a recording carries a decode record (ANNOTATIONS.md,
/// "Checks"): it is the only one where everything else checks.
pub const NO_RECORD: &str = "no decode record: the recording holds none, so the check decoded \
                             it to resolve the decoded items";

/// A check whose one problem is `NO_RECORD`: everything else checks, and `main` exits with
/// `NO_RECORD_EXIT` so a build can tell it from the rest.
#[derive(Debug)]
pub struct OnlyNoRecord;

impl std::fmt::Display for OnlyNoRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(NO_RECORD)
    }
}

impl std::error::Error for OnlyNoRecord {}

/// The exit status of a check whose one problem is `NO_RECORD`.
pub const NO_RECORD_EXIT: u8 = 3;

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
    /// The decoded items the pass held at its end, the most it held at once.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the tests' measure of what a pass holds")
    )]
    pub held: usize,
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

/// The channels analysis `id`'s chain reads, in its wire decoder's port order.
fn chain_channels(recipe: &Recipe, registry: &Registry, id: &str) -> Vec<String> {
    let mut at = recipe.analyses.iter().find(|a| a.id == id);
    for _ in 0..recipe.analyses.len() {
        match at.and_then(|a| a.upstream()) {
            Some(up) => at = recipe.analyses.iter().find(|a| a.id == up),
            None => break,
        }
    }
    let Some(root) = at else { return vec![] };
    let Some(entry) = registry.find(&root.decoder, root.version) else {
        return vec![];
    };
    (entry.definition.ports.iter())
        .filter_map(|p| root.channel(&p.name).map(str::to_owned))
        .collect()
}

/// The item's fields as values, by field name, each as `tickwave decode --json` writes it: a flag
/// as `true` or `false`, and none for a field with no value or one not known.
fn values(schema: &Schema, item: &Item) -> BTreeMap<String, String> {
    let kind = schema.kind(item.id.kind);
    let mut out = BTreeMap::new();
    for f in &item.fields {
        let Some(name) = kind.and_then(|k| k.fields.get(usize::from(f.field.0))) else {
            continue;
        };
        let text = match &f.value {
            Value::Phase | Value::Unknown { .. } => continue,
            Value::Bool(b) => b.to_string(),
            v => schema.value_text(item.id.kind, f.field, v),
        };
        out.insert(name.name.to_string(), text);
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

/// Binds `recipe`, leaving out each analysis that won't bind and each that reads one left out:
/// each a problem.
fn bind(
    recipe: &Recipe,
    registry: &Registry,
    rec: &Arc<Recording>,
    problems: &mut Vec<String>,
) -> (Recipe, Option<recipe::Binding>) {
    let mut recipe = recipe.clone();
    // Each refusal leaves one analysis out, so at most as many tries as analyses.
    for _ in 0..=recipe.analyses.len() {
        if recipe.analyses.is_empty() {
            return (recipe, None);
        }
        match recipe.bind(
            registry,
            rec,
            recipe::window(rec),
            &[],
            HostOptions::default(),
        ) {
            Ok(b) => return (recipe, Some(b)),
            Err(e) => {
                let Some(id) = e.analysis().map(str::to_owned) else {
                    problems.push(format!("decode: {e}"));
                    return (recipe, None);
                };
                problems.push(format!("decode {id:?} does not bind: {e}"));
                let without = recipe.without(&id);
                for gone in recipe
                    .analyses
                    .iter()
                    .filter(|a| !without.analyses.contains(a))
                {
                    if gone.id != id {
                        problems.push(format!(
                            "decode {:?}: reads {id:?}, which is left out",
                            gone.id
                        ));
                    }
                }
                recipe = without;
            }
        }
    }
    (recipe, None)
}

/// Decodes `recording` through the sidecar's analyses, `hand` its hand-written file and
/// `included` the files it includes, to resolve `checked`'s aliases of decoded items and check
/// each of `cite`.
pub fn decode(
    registry: &Registry,
    recording: &Path,
    header: &Header,
    hand: &str,
    included: &[Included<'_>],
    checked: &Checked,
    cite: &[String],
) -> Result<Decoded> {
    let mut problems = Vec::new();
    let (tables, _) = annotations::analyses(hand, included, header);
    let declared: HashSet<&str> = tables.iter().map(|t| t.id.as_str()).collect();
    let mut kept_tables = vec![];
    for t in &tables {
        match recipe::Analysis::from_table(t) {
            Ok(a) => kept_tables.push(a),
            Err(e) => problems.push(format!("decode {:?}: {e}", t.id)),
        }
    }
    let recipe = Recipe {
        analyses: kept_tables,
    };
    // What is named: each alias's item, then each citation.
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
    let file = std::fs::File::open(recording)?;
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(CACHE))?);
    let (recipe, binding) = bind(&recipe, registry, &rec, &mut problems);
    // Every analysis bound is checked; the pass runs only those a named item needs.
    let named_analyses: Vec<&str> = named.iter().map(|n| n.citation.analysis).collect();
    let binding = match binding {
        Some(_) if named.is_empty() => None,
        Some(b) => {
            let pruned = needed_by(&recipe, &named_analyses);
            if pruned.analyses.is_empty() {
                None
            } else if pruned.analyses.len() == recipe.analyses.len() {
                Some(b)
            } else {
                drop(b);
                let window = recipe::window(&rec);
                Some(pruned.bind(registry, &rec, window, &[], HostOptions::default())?)
            }
        }
        None => None,
    };
    let mut found: HashMap<String, Item> = HashMap::new();
    // The kind of the item at each named anchor, where one of another kind is there.
    let mut at_anchor: HashMap<(String, i64, u32), String> = HashMap::new();
    let mut runs: Vec<Run> = vec![];
    if let Some(mut bound) = binding {
        let host = &mut bound.host;
        for b in &bound.analyses {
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
        let wanted: HashSet<&str> = named.iter().map(|n| n.text).collect();
        let disc = |n: &Named<'_>| {
            n.citation
                .discriminator
                .and_then(|d| d.parse::<u32>().ok())
                .unwrap_or(0)
        };
        let places: HashSet<(&str, i64, u32)> = named
            .iter()
            .map(|n| (n.citation.analysis, n.citation.anchor, disc(n)))
            .collect();
        // The targets named items link to, by run, and the targets kept.
        let mut needed: HashSet<(usize, Id)> = HashSet::new();
        let mut kept: Vec<HashMap<Id, Item>> = vec![HashMap::new(); runs.len()];
        let span = info_span!("decode");
        span.pb_set_style(
            &indicatif::ProgressStyle::with_template("{span_name} {wide_bar} {percent}% {eta}")
                .expect("a fixed template"),
        );
        let length = rec.length().max(1);
        span.pb_set_length(length as u64);
        let entered = span.enter();
        let mut steps = 0u64;
        loop {
            let more = host.step()?;
            for (k, run) in runs.iter().enumerate() {
                for item in host.handed(run.id) {
                    // Most items are at no named place: the sorted anchors turn them away before
                    // a citation is written for one.
                    let place = (run.name.as_str(), item.id.anchor, item.id.disc);
                    if run.anchors.binary_search(&item.id.anchor).is_ok() && places.contains(&place)
                    {
                        // A wanted item too: a citation of another kind may name its place.
                        let kind = run
                            .schema
                            .kind(item.id.kind)
                            .map_or("?", |k| k.name.as_ref());
                        at_anchor.insert(
                            (run.name.clone(), item.id.anchor, item.id.disc),
                            kind.to_owned(),
                        );
                        let cit = citation(&run.name, &run.schema, &item.id);
                        if wanted.contains(cit.as_str()) {
                            for (_, to) in &item.links {
                                if let Ref::Own(id) = to {
                                    needed.insert((k, *id));
                                }
                            }
                            found.insert(cit, item);
                            continue;
                        }
                    }
                    if run.targets.contains(&item.id.kind) {
                        let end = item.end.unwrap_or(item.start);
                        let from = run.anchors.partition_point(|&a| a < item.start);
                        let holds = run
                            .anchors
                            .get(from)
                            .is_some_and(|&a| a < end.max(item.start + 1));
                        if holds || needed.contains(&(k, item.id)) {
                            kept[k].insert(item.id, item);
                        }
                    }
                }
            }
            if !more {
                break;
            }
            steps += 1;
            if steps.is_multiple_of(STEPS_A_BAR) {
                let reached = (runs.iter())
                    .filter(|r| host.bound(r.id).is_none())
                    .map(|r| r.map.axis_saturating(host.consumed(r.id)))
                    .min()
                    .unwrap_or(0);
                span.pb_set_position(reached.clamp(0, length) as u64);
            }
        }
        drop(entered);
        // Resolve each named item.
        let run_of = |name: &str| runs.iter().position(|r| r.name == name);
        let item_of = |n: &Named<'_>| -> Result<(usize, &Item), String> {
            let Some(k) = run_of(n.citation.analysis) else {
                return Err(format!(
                    "its analysis {:?} is left out",
                    n.citation.analysis
                ));
            };
            let run = &runs[k];
            if run.schema.kind_id(n.citation.kind).is_none() {
                return Err(format!(
                    "{} has no kind {:?}",
                    n.citation.analysis, n.citation.kind
                ));
            }
            if let Some(item) = found.get(n.text) {
                return Ok((k, item));
            }
            let place = (run.name.clone(), n.citation.anchor, disc(n));
            Err(match at_anchor.get(&place) {
                Some(other) => format!("names a {other}, not a {}", n.citation.kind),
                None => "names no item".to_owned(),
            })
        };
        let mut resolved: Vec<serde_json::Value> = (checked.annotations.iter())
            .map(serde_json::to_value)
            .collect::<serde_json::Result<_>>()?;
        for (at, alias) in &checked.pending {
            let n = named.iter().find(|n| n.text == alias.citation);
            let outcome = match n.map(item_of) {
                Some(Ok((k, item))) => {
                    let run = &runs[k];
                    let closed = |id: &Id| {
                        (kept[k].get(id))
                            .or_else(|| found.get(&citation(&run.name, &run.schema, id)))
                            .filter(|i| i.status.is_some())
                    };
                    let kind = run.schema.kind(item.id.kind);
                    let measure = kind.and_then(|kd| kd.measure.as_ref()).and_then(|m| {
                        let channel = recipe.chain_channel(&run.name, &m.port)?;
                        // By its name, as an annotation's `what` gives it: one the format doesn't
                        // know is none.
                        let name = serde_json::Value::String(m.what.name().to_owned());
                        let what: MeasureKind = serde_json::from_value(name).ok()?;
                        Some(Measure {
                            channel: channel.to_owned(),
                            what,
                        })
                    });
                    let values = values(&run.schema, item);
                    let decoded = annotations::Item {
                        start: run.map.axis_saturating(item.start),
                        end: Some(run.map.axis_saturating(item.end.unwrap_or(item.start))),
                        channels: chain_channels(&recipe, registry, &run.name),
                        label: Some(run.schema.heading_with(item, &closed)),
                        measure,
                        values: (!values.is_empty()).then_some(values),
                    };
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
                    let mut left = serde_json::to_value(alias)?;
                    left["source"] = serde_json::Value::Null;
                    resolved.insert((*at).min(resolved.len()), left);
                }
            }
        }
        let mut cited = vec![];
        for text in cite {
            let Some(n) = named.iter().find(|n| n.text == text.as_str()) else {
                continue;
            };
            match item_of(n) {
                Ok((k, item)) => cited.push(Cited {
                    citation: text.clone(),
                    kind: n.citation.kind.to_owned(),
                    start: runs[k].map.axis_saturating(item.start),
                    end: runs[k].map.axis_saturating(item.end.unwrap_or(item.start)),
                }),
                Err(why) => problems.push(format!("--cite {text}: {why}")),
            }
        }
        if !tables.is_empty() {
            problems.push(NO_RECORD.to_owned());
        }
        return Ok(Decoded {
            annotations: resolved,
            cited,
            problems,
            held: found.len() + kept.iter().map(HashMap::len).sum::<usize>(),
        });
    }
    // Nothing bound: every alias and citation is left unresolved.
    let mut resolved: Vec<serde_json::Value> = (checked.annotations.iter())
        .map(serde_json::to_value)
        .collect::<serde_json::Result<_>>()?;
    for (at, alias) in &checked.pending {
        let why = match Citation::parse(&alias.citation) {
            Ok(c) => format!("its analysis {:?} is left out", c.analysis),
            Err(_) => "not a decoded item's citation".to_owned(),
        };
        problems.push(format!(
            "annotation {:?}: ref {}: {why}",
            alias.id, alias.citation
        ));
        let mut left = serde_json::to_value(alias)?;
        left["source"] = serde_json::Value::Null;
        resolved.insert((*at).min(resolved.len()), left);
    }
    for n in named.iter().filter(|n| cite.iter().any(|c| c == n.text)) {
        problems.push(format!(
            "--cite {}: its analysis {:?} is left out",
            n.text, n.citation.analysis
        ));
    }
    if !tables.is_empty() {
        problems.push(NO_RECORD.to_owned());
    }
    Ok(Decoded {
        annotations: resolved,
        cited: vec![],
        problems,
        held: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::tests::{Groups, recording};
    use escapement_tickwave_decode::recipe::Entry;
    use escapement_tickwave_decode::{
        Decoder, Definition, Exchange, FieldId, FieldType, KindDecl, Label, LinkDecl, LinkId,
        LinkTo, Measure as Of, Notation, Out, Pause, Request, Status, Tick, field, name,
    };
    use serde_json::json;
    use std::path::PathBuf;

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
        let def = Definition::new("rows", 1, schema).with_ports(["line"]);
        let rows = Entry::new(Arc::new(def), "Rows", |_| {
            Box::new(|_, _| Box::new(Rows { at: 0 }))
        });
        Registry {
            decoders: vec![groups, rows],
            presets: vec![],
        }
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
            let (_, _, head) = crate::read_footer(&rec).unwrap();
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
            let (_, _, head) = crate::read_footer(&self.rec).unwrap();
            let (checked, files) =
                crate::load_sidecar(&head.header, &self.rec, &self.sidecar).unwrap();
            let cite: Vec<String> = cite.iter().map(|&c| c.to_owned()).collect();
            decode(
                &registry(),
                &self.rec,
                &head.header,
                &files[0].1,
                &[],
                &checked,
                &cite,
            )
            .unwrap()
        }

        /// What `check --json --decode` prints, and how it ends.
        fn printed(&self, cite: &[&str]) -> (Result<()>, serde_json::Value) {
            let (_, _, head) = crate::read_footer(&self.rec).unwrap();
            let (checked, files) =
                crate::load_sidecar(&head.header, &self.rec, &self.sidecar).unwrap();
            let cite: Vec<String> = cite.iter().map(|&c| c.to_owned()).collect();
            let mut out = vec![];
            let ended = crate::check_decoded(
                &registry(),
                &self.rec,
                &self.sidecar,
                &head.header,
                &files,
                &checked,
                true,
                &cite,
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
                crate::check_annotations(&case.rec, &case.sidecar, true, decode, &[], &mut out)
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
            crate::check_annotations(&case.rec, &case.sidecar, true, decode, &[], &mut vec![])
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
}
