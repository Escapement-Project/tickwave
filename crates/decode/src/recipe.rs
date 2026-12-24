//! Recipes: the analyses to run over a recording, as `[[decode]]` tables name them, bound through
//! a registry of decoders.
//!
//! ```toml
//! [[decode]]
//! id = "swd"
//! decoder = "swd"
//! version = 1
//! inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
//!
//! [[decode]]
//! id = "adi"
//! decoder = "adiv5"
//! version = 1
//! inputs = { transfers = { analysis = "swd" } }
//! ```
//!
//! Each table is one analysis: `id` names it, as citations do; `decoder` and `version` (the major)
//! name its definition; `label`, if given, names its track. `inputs` gives each port it binds by
//! the definition's name for it: a channel by its name for a wire port, which an optional port may
//! leave out, or `{ analysis = "<id>" }` for another analysis's output. `settings`, if given, holds
//! the definition's settings by name, a choice by its name and a time with its unit; one left out
//! takes its default. The host checks the settings against the definition when it binds them.
//!
//! A recipe file's tables and a sidecar's are read alike, by the format crate
//! (`annotations::recipe` and `annotations::analyses`), which holds each to the rules of
//! ANNOTATIONS.md's "Decoding"; `Recipe::from_tables` takes the tables it keeps.

use crate::wire::{BindWire, WireSource};
use crate::{
    AnalysisId, BindError, Decimal, Definition, Factory, Find, Host, HostOptions, InputDecl,
    InputSpec, Item, Measure, Name, Restorer, Schema, Setting, Span, Tick, Value,
};
use escapement_tickwave_view::cursor::timeline_map;
use escapement_tickwave_view::format::annotations;
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::readouts::{self, Reading};
use escapement_tickwave_view::{Error, Recording};
use std::collections::BTreeMap;
use std::sync::{Arc, atomic::AtomicBool};

/// The item's fields as values, by field name, each as `tickwave decode --json` writes it: a flag
/// as `true` or `false`, and none for a field with no value or one not known.
pub fn values(schema: &Schema, item: &Item) -> BTreeMap<String, String> {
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

/// The most analyses a recipe holds.
pub const ANALYSES_AT_MOST: usize = annotations::analyses::ANALYSES_AT_MOST;

/// The decoders a host binds recipes through, and the recipes it offers whole.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    pub decoders: Vec<Entry>,
    pub presets: Vec<Preset>,
}

impl Registry {
    /// The decoder of this name and major version.
    pub fn find(&self, name: &str, version: u32) -> Option<&Entry> {
        (self.decoders.iter())
            .find(|e| e.definition.name == name && e.definition.version == version)
    }
}

/// A decoder a registry holds: its definition, the name its track takes where a recipe gives none,
/// the factory of its runs, and where its definition gives a state version, what makes one from
/// its state's bytes.
#[derive(Clone)]
pub struct Entry {
    pub definition: Arc<Definition>,
    pub label: String,
    factory: Arc<dyn Fn(Tick) -> Factory + Send + Sync>,
    restorer: Option<Arc<dyn Fn(Tick) -> Restorer + Send + Sync>>,
}

impl Entry {
    /// `factory` makes the factory of a run; a wire decoder's reads windows of the ticks it is
    /// given.
    pub fn new(
        definition: Arc<Definition>,
        label: impl Into<String>,
        factory: impl Fn(Tick) -> Factory + Send + Sync + 'static,
    ) -> Self {
        Self {
            definition,
            label: label.into(),
            factory: Arc::new(factory),
            restorer: None,
        }
    }

    /// `restorer` makes what makes a run from a state's bytes; a wire decoder's reads windows of
    /// the ticks it is given, as its factory's do.
    pub fn with_restorer(
        mut self,
        restorer: impl Fn(Tick) -> Restorer + Send + Sync + 'static,
    ) -> Self {
        self.restorer = Some(Arc::new(restorer));
        self
    }

    /// The factory of its runs; a wire decoder's reads windows of `window` ticks of input.
    pub fn factory(&self, window: Tick) -> Factory {
        (self.factory)(window)
    }

    /// What makes a run from its state's bytes, reading windows of `window` ticks; None where it
    /// writes no state.
    pub fn restorer(&self, window: Tick) -> Option<Restorer> {
        self.restorer.as_ref().map(|r| r(window))
    }
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (f.debug_struct("Entry"))
            .field("decoder", &self.definition.name)
            .field("version", &self.definition.version)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

/// A recipe a registry offers whole, by its name: "SWD, ADIv5, MEM-AP".
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub recipe: Recipe,
}

/// About 100 µs of `recording`'s input, in its axis's ticks: a wire decoder's window that keeps
/// one step of a host well under a millisecond. A decoder reads as many of its own source's ticks
/// as span the same time.
pub fn window(recording: &Recording) -> Tick {
    let tb = recording.timebase();
    let per_s = tb.num() as f64 / tb.den() as f64;
    ((per_s * 1e-4) as Tick).max(1)
}

/// `window` axis ticks as ticks of the timeline `map` places on the axis, at least one.
fn on_timeline(window: Tick, map: &Mapping) -> Tick {
    let from = map.first_at(map.origin());
    (map.first_at(map.origin().saturating_add(window)) - from).max(1)
}

/// The analyses to run over a recording, each a `[[decode]]` table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recipe {
    pub analyses: Vec<Analysis>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    pub id: String,
    pub decoder: String,
    pub version: u32,
    /// The track's name; the registry's label for the decoder where none is given.
    pub label: Option<String>,
    /// Each port it binds, by the definition's name for it.
    pub inputs: Vec<(String, Input)>,
    pub settings: Vec<(String, Setting)>,
}

/// A recipe bound over a recording: the host, and what a view draws of each analysis.
pub struct Binding {
    pub host: Host,
    /// Each analysis, in the order the host holds them.
    pub analyses: Vec<Bound>,
}

/// What `Recipe::bind_rest` binds, and what it leaves out.
pub struct Rest {
    pub binding: Binding,
    /// The analyses bound.
    pub recipe: Recipe,
    /// Each analysis left out, and why, as a check names it.
    pub left_out: Vec<(Analysis, String)>,
}

/// An analysis as a recipe bound it. The host knows it by its recipe id (`Host::name`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bound {
    pub id: AnalysisId,
    /// Its track's name: the recipe's label, else the registry's.
    pub label: String,
    /// The channel whose source's timeline its items are on: its wire analysis's first port given
    /// a channel; and that timeline on the recording's axis.
    pub timeline: usize,
    pub map: Mapping,
}

/// What a port reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// A channel of the recording, by its name.
    Channel(String),
    /// Another analysis's output, by its id.
    Analysis(String),
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RecipeError {
    #[error("{0}")]
    Table(String),
    #[error("{analysis}: no decoder {decoder} of major version {version}; {}", majors(.has))]
    UnknownDecoder {
        analysis: String,
        decoder: String,
        version: u32,
        /// The majors of a decoder of that name the registry has.
        has: Vec<u32>,
    },
    #[error("{analysis}: no analysis {upstream} to read")]
    UnknownAnalysis { analysis: String, upstream: String },
    #[error("the analyses read each other in a cycle")]
    Cycle,
    #[error("{analysis}: {decoder} has no port {port}")]
    UnknownPort {
        analysis: String,
        decoder: String,
        port: String,
    },
    #[error("{analysis}: port {port} needs a channel")]
    MissingPort { analysis: String, port: String },
    #[error("{analysis}: the recording has no channel {channel}")]
    NoChannel { analysis: String, channel: String },
    #[error("{analysis}: reads one analysis, through one port")]
    OneUpstream { analysis: String },
    #[error("{analysis}: {source}")]
    Wire {
        analysis: String,
        #[source]
        source: BindWire,
    },
    #[error("{analysis}: {source}")]
    Bind {
        analysis: String,
        #[source]
        source: BindError,
    },
}

/// What a registry has of a decoder's name, as `UnknownDecoder` says it.
fn majors(has: &[u32]) -> String {
    match has {
        [] => "this tickwave has no decoder of that name".into(),
        [one] => format!("this tickwave has major {one}"),
        [rest @ .., last] => {
            let rest: Vec<String> = rest.iter().map(u32::to_string).collect();
            format!("this tickwave has majors {} and {last}", rest.join(", "))
        }
    }
}

impl RecipeError {
    /// The analysis it is about, where it is about one.
    pub fn analysis(&self) -> Option<&str> {
        match self {
            Self::UnknownDecoder { analysis, .. }
            | Self::UnknownAnalysis { analysis, .. }
            | Self::UnknownPort { analysis, .. }
            | Self::MissingPort { analysis, .. }
            | Self::NoChannel { analysis, .. }
            | Self::OneUpstream { analysis }
            | Self::Wire { analysis, .. }
            | Self::Bind { analysis, .. } => Some(analysis),
            Self::Table(_) | Self::Cycle => None,
        }
    }
}

impl Recipe {
    /// The channel the wire analysis at analysis `id`'s chain's root binds port `port` to: what a
    /// stacked analysis's measure reads.
    pub fn chain_channel(&self, id: &str, port: &str) -> Option<&str> {
        let mut a = self.analyses.iter().find(|a| a.id == id)?;
        // At most as many steps as analyses: a cycle the recipe refuses can't loop here.
        for _ in 0..self.analyses.len() {
            match a.upstream() {
                Some(up) => a = self.analyses.iter().find(|x| x.id == up)?,
                None => return a.channel(port),
            }
        }
        None
    }

    /// The channels analysis `id`'s chain reads, in its wire decoder's port order, as `registry`
    /// declares its ports.
    pub fn chain_channels(&self, registry: &Registry, id: &str) -> Vec<String> {
        let mut at = self.analyses.iter().find(|a| a.id == id);
        for _ in 0..self.analyses.len() {
            match at.and_then(|a| a.upstream()) {
                Some(up) => at = self.analyses.iter().find(|a| a.id == up),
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

    /// Decoded `item` of analysis `id`, whose schema is `schema` and timeline `map`, as an alias of
    /// it takes it (ANNOTATIONS.md, "Decoded items"): its span on the axis, the channels its chain
    /// reads, the label its kind heads it with, a linked item's field read through `closed`, the
    /// measure its kind declares on the channel its port is bound to, and its fields as values.
    pub fn alias_item(
        &self,
        registry: &Registry,
        id: &str,
        schema: &Schema,
        map: &Mapping,
        item: &Item,
        closed: &Find<'_>,
    ) -> annotations::Item {
        let kind = schema.kind(item.id.kind);
        let measure = kind.and_then(|k| k.measure.as_ref()).and_then(|m| {
            let channel = self.chain_channel(id, &m.port)?;
            let what = match m.what {
                Measure::Rate => annotations::MeasureKind::Rate,
                Measure::Period => annotations::MeasureKind::Period,
                Measure::Duration => annotations::MeasureKind::Duration,
            };
            Some(annotations::Measure {
                channel: channel.to_owned(),
                what,
            })
        });
        let values = values(schema, item);
        annotations::Item {
            start: map.axis_saturating(item.start),
            end: Some(map.axis_saturating(item.end.unwrap_or(item.start))),
            channels: self.chain_channels(registry, id),
            label: Some(schema.heading_with(item, closed)),
            measure,
            values: (!values.is_empty()).then_some(values),
        }
    }

    /// Reads a recipe: a file of `[[decode]]` tables and nothing else, each read as a sidecar's are
    /// (`annotations::recipe`), with its settings as the file gives them.
    pub fn parse(text: &str) -> Result<Self, RecipeError> {
        let tables = annotations::recipe(text).map_err(|p| RecipeError::Table(p.join("; ")))?;
        Self::from_tables(&tables)
    }

    /// The recipe of `tables`, as a sidecar's `[[decode]]` tables or a recipe file give them.
    pub fn from_tables(tables: &[annotations::Analysis]) -> Result<Self, RecipeError> {
        let analyses = (tables.iter())
            .map(Analysis::from_table)
            .collect::<Result<_, _>>()?;
        Ok(Self { analyses })
    }

    /// Its analyses as `[[decode]]` tables, in its order (`Analysis::to_table`).
    pub fn to_tables(&self) -> Vec<annotations::Analysis> {
        self.analyses.iter().map(Analysis::to_table).collect()
    }

    /// Binds its analyses over `recording`, each after those it reads, through `registry`; each
    /// wire decoder reads windows of `window` ticks, and each analysis keeps whole items in
    /// `keep`.
    pub fn bind(
        &self,
        registry: &Registry,
        recording: &Arc<Recording>,
        window: Tick,
        keep: &[Span],
        options: HostOptions,
    ) -> Result<Binding, RecipeError> {
        let mut h = Host::new(options);
        let mut analyses: Vec<Bound> = Vec::with_capacity(self.analyses.len());
        let mut left: Vec<&Analysis> = self.analyses.iter().collect();
        while !left.is_empty() {
            let ready = left.iter().position(|a| {
                (a.inputs.iter()).all(|(_, i)| match i {
                    Input::Analysis(up) => analyses.iter().any(|b| h.name(b.id) == up),
                    Input::Channel(_) => true,
                })
            });
            let Some(k) = ready else {
                let unknown = left.iter().find_map(|a| {
                    (a.inputs.iter()).find_map(|(_, i)| match i {
                        Input::Analysis(up) if !self.analyses.iter().any(|b| b.id == *up) => {
                            Some((a.id.clone(), up.clone()))
                        }
                        _ => None,
                    })
                });
                return Err(match unknown {
                    Some((analysis, upstream)) => {
                        RecipeError::UnknownAnalysis { analysis, upstream }
                    }
                    None => RecipeError::Cycle,
                });
            };
            let a = left.remove(k);
            let b = a.add(&mut h, registry, recording, &analyses, window, keep)?;
            analyses.push(b);
        }
        Ok(Binding { host: h, analyses })
    }

    /// As `bind`, leaving out each analysis that doesn't bind and every one that reads it, near or
    /// far, so the rest run (ANNOTATIONS.md, "Decoding").
    pub fn bind_rest(
        &self,
        registry: &Registry,
        recording: &Arc<Recording>,
        window: Tick,
        keep: &[Span],
        options: HostOptions,
    ) -> Rest {
        let mut recipe = self.clone();
        let mut left_out = vec![];
        loop {
            let e = match recipe.bind(registry, recording, window, keep, options) {
                Ok(binding) => {
                    return Rest {
                        binding,
                        recipe,
                        left_out,
                    };
                }
                Err(e) => e,
            };
            // Each refusal leaves out the one it names at least; one that names none, every one.
            // So does one that names none of these, or this would never end.
            let rest = (e.analysis().map(|id| recipe.without(id)))
                .filter(|rest| rest.analyses.len() < recipe.analyses.len())
                .unwrap_or_default();
            let named = |a: &Analysis| e.analysis().is_none_or(|id| id == a.id);
            let (at_fault, readers): (Vec<_>, Vec<_>) = (recipe.analyses.into_iter())
                .filter(|a| !rest.analyses.contains(a))
                .partition(named);
            left_out.extend(at_fault.into_iter().map(|a| {
                let why = format!("decode {:?} does not bind: {e}", a.id);
                (a, why)
            }));
            left_out.extend(readers.into_iter().map(|a| {
                let up = e.analysis().unwrap_or_default();
                let why = format!("decode {:?}: reads {up:?}, which is left out", a.id);
                (a, why)
            }));
            recipe = rest;
        }
    }

    /// The recipe with each wire port given one of `channels`: the channel it names where that is
    /// one of them, else the one named as the port is, letters' case aside, else none, as an
    /// optional port may be left. A form that binds it starts from this.
    pub fn on_channels(&self, registry: &Registry, channels: &[String]) -> Recipe {
        let mut recipe = self.clone();
        for a in &mut recipe.analyses {
            let Some(entry) = registry.find(&a.decoder, a.version) else {
                continue;
            };
            if a.inputs
                .iter()
                .any(|(_, i)| matches!(i, Input::Analysis(_)))
            {
                continue;
            }
            let mut inputs = vec![];
            for p in &entry.definition.ports {
                let named = (a.inputs.iter())
                    .find(|(n, _)| p.name == n.as_str())
                    .and_then(|(_, i)| match i {
                        Input::Channel(c) if channels.contains(c) => Some(c.clone()),
                        _ => None,
                    });
                let by_port = || {
                    (channels.iter())
                        .find(|c| c.eq_ignore_ascii_case(&p.name))
                        .cloned()
                };
                if let Some(c) = named.or_else(by_port) {
                    inputs.push((p.name.to_string(), Input::Channel(c)));
                }
            }
            a.inputs = inputs;
        }
        recipe
    }

    /// The recipe without analysis `id` and every analysis that reads it, near or far.
    pub fn without(&self, id: &str) -> Recipe {
        let mut gone = vec![id];
        let reads = |a: &Analysis, gone: &[&str]| {
            (a.inputs.iter())
                .any(|(_, i)| matches!(i, Input::Analysis(up) if gone.contains(&up.as_str())))
        };
        while let Some(a) =
            (self.analyses.iter()).find(|a| !gone.contains(&a.id.as_str()) && reads(a, &gone))
        {
            gone.push(&a.id);
        }
        let analyses = (self.analyses.iter())
            .filter(|a| !gone.contains(&a.id.as_str()))
            .cloned()
            .collect();
        Recipe { analyses }
    }

    /// The recipe with each id `taken` says is taken renamed, and what reads it: `swd` to `swd-2`,
    /// or the first number past that is free. For adding it beside analyses already bound.
    pub fn fresh(&self, taken: impl Fn(&str) -> bool) -> Recipe {
        let mut names: Vec<(String, String)> = vec![];
        for a in &self.analyses {
            let free = |n: &str, names: &[(String, String)]| {
                !taken(n)
                    && !names.iter().any(|(_, to)| to == n)
                    && !(self.analyses.iter()).any(|b| b.id == n && b.id != a.id)
            };
            let mut id = a.id.clone();
            let mut k = 2;
            while !free(&id, &names) {
                id = format!("{}-{k}", a.id);
                k += 1;
            }
            names.push((a.id.clone(), id));
        }
        let renamed = |id: &str| {
            (names.iter())
                .find(|(from, _)| from == id)
                .map_or_else(|| id.to_owned(), |(_, to)| to.clone())
        };
        let analyses = (self.analyses.iter())
            .map(|a| Analysis {
                id: renamed(&a.id),
                inputs: (a.inputs.iter())
                    .map(|(port, i)| {
                        let i = match i {
                            Input::Analysis(up) => Input::Analysis(renamed(up)),
                            c => c.clone(),
                        };
                        (port.clone(), i)
                    })
                    .collect(),
                ..a.clone()
            })
            .collect();
        Recipe { analyses }
    }
}

impl Analysis {
    /// A `[[decode]]` table as the format crate reads it: each setting a flag, a whole number, a
    /// decimal (a TOML float, held as its shortest decimal form: 0.5 is 5 tenths), a name (a
    /// choice, or a time with its unit), a list of whole numbers, or `Setting::Other`.
    pub fn from_table(t: &annotations::Analysis) -> Result<Self, RecipeError> {
        let inputs = (t.inputs.iter())
            .map(|(port, i)| {
                let i = match i {
                    annotations::Input::Channel(c) => Input::Channel(c.clone()),
                    annotations::Input::Analysis { analysis } => Input::Analysis(analysis.clone()),
                };
                (port.clone(), i)
            })
            .collect();
        let mut settings = vec![];
        for (name, v) in &t.settings {
            let setting = if let Some(b) = v.as_bool() {
                Setting::Flag(b)
            } else if let Some(i) = v.as_i64() {
                Setting::Int(i)
            } else if let Some(d) = v.as_f64().and_then(|f| Decimal::parse(&f.to_string())) {
                Setting::Decimal(d)
            } else if let Some(s) = v.as_str() {
                Setting::Name(Name::Owned(s.to_owned()))
            } else if let Some(list) = v
                .as_array()
                .and_then(|a| a.iter().map(|x| x.as_i64()).collect())
            {
                Setting::List(list)
            } else {
                Setting::Other(v.to_string())
            };
            settings.push((name.clone(), setting));
        }
        Ok(Self {
            id: t.id.clone(),
            decoder: t.decoder.clone(),
            version: t.version,
            label: t.label.clone(),
            inputs,
            settings,
        })
    }

    /// Its `[[decode]]` table, as a page and a sidecar write it: each setting a flag, a whole
    /// number, a name, a list of whole numbers, a time as its text with its unit, or a decimal, as
    /// a whole number where it has no places, else as the float its text reads as, which a TOML
    /// float writes back in as few places. `from_table` reads it back as this analysis, except a
    /// whole-number decimal, which it reads as a whole number, and a time, which it reads as a name.
    pub fn to_table(&self) -> annotations::Analysis {
        // Built by `insert`: `collect` would sort the pairs first, a sort tickwave-decode.wasm
        // would carry for this map alone.
        let mut inputs = BTreeMap::new();
        for (port, i) in &self.inputs {
            let i = match i {
                Input::Channel(c) => annotations::Input::Channel(c.clone()),
                Input::Analysis(a) => annotations::Input::Analysis {
                    analysis: a.clone(),
                },
            };
            inputs.insert(port.clone(), i);
        }
        let settings = (self.settings.iter())
            .map(|(name, v)| {
                let v = match v {
                    Setting::Flag(b) => (*b).into(),
                    Setting::Int(i) => (*i).into(),
                    Setting::Name(n) => n.to_string().into(),
                    Setting::List(l) => l.clone().into(),
                    Setting::Time(t) => t.to_string().into(),
                    Setting::Other(json) => json.parse().unwrap_or_default(),
                    Setting::Decimal(d) if d.places() == 0 => d.units().into(),
                    Setting::Decimal(d) => (d.to_string().parse::<f64>())
                        .map_or_else(|_| Default::default(), Into::into),
                };
                (name.clone(), v)
            })
            .collect();
        annotations::Analysis {
            id: self.id.clone(),
            decoder: self.decoder.clone(),
            version: self.version,
            label: self.label.clone(),
            inputs,
            settings,
        }
    }

    /// The channel it binds wire port `port` to, by the channel's name: None for a port it leaves
    /// out, and for every port of an analysis that reads another's output.
    pub fn channel(&self, port: &str) -> Option<&str> {
        (self.inputs.iter()).find_map(|(p, i)| match i {
            Input::Channel(c) if p == port => Some(c.as_str()),
            _ => None,
        })
    }

    /// The analysis it reads the output of, by its id; None for a wire analysis.
    pub fn upstream(&self) -> Option<&str> {
        (self.inputs.iter()).find_map(|(_, i)| match i {
            Input::Analysis(a) => Some(a.as_str()),
            Input::Channel(_) => None,
        })
    }

    /// Adds it to `h` through `registry`, reading the analyses `bound` holds by their ids; a wire
    /// decoder reads windows of `window` ticks, and the analysis keeps whole items in `keep`.
    /// Stacked on an analysis whose chain has run, it decodes the chain again (`Host::add`).
    pub fn add(
        &self,
        h: &mut Host,
        registry: &Registry,
        recording: &Arc<Recording>,
        bound: &[Bound],
        window: Tick,
        keep: &[Span],
    ) -> Result<Bound, RecipeError> {
        let analysis = || self.id.clone();
        let entry = (registry.find(&self.decoder, self.version)).ok_or_else(|| {
            let mut has: Vec<u32> = (registry.decoders.iter())
                .filter(|e| e.definition.name == self.decoder)
                .map(|e| e.definition.version)
                .collect();
            has.sort_unstable();
            has.dedup();
            RecipeError::UnknownDecoder {
                analysis: analysis(),
                decoder: self.decoder.clone(),
                version: self.version,
                has,
            }
        })?;
        let def = entry.definition.clone();
        let unknown_port = |port: &str| RecipeError::UnknownPort {
            analysis: analysis(),
            decoder: self.decoder.clone(),
            port: port.to_owned(),
        };
        let upstreams: Vec<_> = (self.inputs.iter())
            .filter_map(|(port, i)| match i {
                Input::Analysis(up) => Some((port, up)),
                Input::Channel(_) => None,
            })
            .collect();
        let (input, timeline, map) = match upstreams[..] {
            [] => {
                for (port, _) in &self.inputs {
                    if !def.ports.iter().any(|p| p.name == port.as_str()) {
                        return Err(unknown_port(port));
                    }
                }
                let mut ports = Vec::with_capacity(def.ports.len());
                for p in &def.ports {
                    let given = (self.inputs.iter()).find(|(port, _)| p.name == port.as_str());
                    ports.push(match given {
                        Some((_, Input::Channel(c))) => {
                            Some(recording.channel(c).ok_or_else(|| RecipeError::NoChannel {
                                analysis: analysis(),
                                channel: c.clone(),
                            })?)
                        }
                        _ if p.optional => None,
                        _ => {
                            return Err(RecipeError::MissingPort {
                                analysis: analysis(),
                                port: p.name.to_string(),
                            });
                        }
                    });
                }
                // A wire source refuses a binding of no channel at all.
                let timeline = ports.iter().flatten().copied().next().unwrap_or(0);
                let source =
                    WireSource::with_ports(recording.clone(), ports).map_err(|source| {
                        RecipeError::Wire {
                            analysis: analysis(),
                            source,
                        }
                    })?;
                let map = timeline_map(recording, timeline).map_err(|e| RecipeError::Wire {
                    analysis: analysis(),
                    source: BindWire::Read(e),
                })?;
                let wire = InputSpec::Wire {
                    source: Box::new(source),
                    local: None,
                };
                (wire, timeline, map)
            }
            [(port, up)] if self.inputs.len() == 1 => {
                let declared = (def.inputs.iter())
                    .any(|i| matches!(i, InputDecl::Upstream(u) if u.port == port.as_str()));
                if !declared {
                    return Err(unknown_port(port));
                }
                let up = (bound.iter().find(|b| h.name(b.id) == up.as_str())).ok_or_else(|| {
                    RecipeError::UnknownAnalysis {
                        analysis: analysis(),
                        upstream: up.clone(),
                    }
                })?;
                (InputSpec::Upstream(up.id), up.timeline, up.map)
            }
            _ => {
                return Err(RecipeError::OneUpstream {
                    analysis: analysis(),
                });
            }
        };
        let settings: Vec<(&str, Setting)> = (self.settings.iter())
            .map(|(n, s)| (n.as_str(), s.clone()))
            .collect();
        let label = (self.label.clone()).unwrap_or_else(|| entry.label.clone());
        let window = on_timeline(window, &map);
        let id = h
            .add(
                Name::Owned(self.id.clone()),
                def,
                input,
                entry.factory(window),
                &settings,
                keep.to_vec(),
            )
            .map_err(|source| RecipeError::Bind {
                analysis: analysis(),
                source,
            })?;
        if let Some(r) = entry.restorer(window) {
            h.set_restorer(id, r);
        }
        Ok(Bound {
            id,
            label,
            timeline,
            map,
        })
    }
}

/// What a kind's measure reads over an item's span on `channel`, as an inset reads an
/// annotation's `measure` (ANNOTATIONS.md, "Measures"): the channel's edges in the span, its
/// level before them and its gaps' ends there, the figure to the digit of the channel's source's
/// tick. `map` places the
/// item's timeline on the recording's axis, as its analysis's `Bound::map`. None where the span
/// has too few edges to say anything.
pub fn reading(
    recording: &Recording,
    channel: usize,
    map: &Mapping,
    span: Span,
    what: Measure,
    cancel: &AtomicBool,
) -> Result<Option<Reading>, Error> {
    let (from, to) = (
        map.axis_saturating(span.start),
        map.axis_saturating(span.end),
    );
    let (level, ticks) = recording.edges(channel, from, to, cancel)?;
    let gap_ends = recording.gap_ends(channel, from..to, cancel)?;
    let step = recording.mapping(channel)?.m();
    let what = match what {
        Measure::Rate => readouts::Measure::Rate,
        Measure::Period => readouts::Measure::Period,
        Measure::Duration => readouts::Measure::Duration,
    };
    Ok(readouts::measure_reading(
        what,
        level,
        &ticks,
        &gap_ends,
        recording.timebase(),
        step,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KindDecl, Mode, PortDecl, Schema, UpstreamDecl};

    const STACK: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "D1" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
inputs = { accesses = { analysis = "adi" } }

[[decode]]
id = "jtag"
decoder = "jtag"
version = 1
inputs = { TCK = "TCK" }
"#;

    fn ids(r: &Recipe) -> Vec<&str> {
        r.analyses.iter().map(|a| a.id.as_str()).collect()
    }

    /// A table of `settings`, or why it is refused.
    fn settings(settings: &str) -> Result<Vec<(String, Setting)>, String> {
        let text = format!(
            "[[decode]]\nid = \"a\"\ndecoder = \"d\"\nversion = 1\ninputs = {{ x = \"x\" }}\n\
             settings = {{ {settings} }}\n"
        );
        let r = Recipe::parse(&text).map_err(|e| e.to_string())?;
        Ok(r.analyses[0].settings.clone())
    }

    #[test]
    fn settings_are_read_as_the_file_gives_them() {
        let name = |n: &str| Setting::Name(Name::Owned(n.into()));
        assert_eq!(
            settings(r#"on = true, count = -3, period = "20 ms", mode = "fast", lanes = [1, 2]"#),
            Ok(vec![
                ("count".into(), Setting::Int(-3)),
                ("lanes".into(), Setting::List(vec![1, 2])),
                ("mode".into(), name("fast")),
                ("on".into(), Setting::Flag(true)),
                ("period".into(), name("20 ms")),
            ]),
            "a time with its unit is a name until it binds"
        );
        // A float is a decimal, in its shortest decimal form, until it binds.
        let decimal = |t: &str| Setting::Decimal(crate::Decimal::parse(t).unwrap());
        assert_eq!(
            settings("a = 0.5, b = 0.25, c = 2.0, d = -1.75"),
            Ok(vec![
                ("a".into(), decimal("0.5")),
                ("b".into(), decimal("0.25")),
                ("c".into(), decimal("2")),
                ("d".into(), decimal("-1.75")),
            ])
        );
        // A value of a type no setting takes is kept as it is, for its table alone not to bind.
        for (text, json) in [
            ("x = [1, \"a\"]", r#"[1,"a"]"#),
            ("x = { y = 1 }", r#"{"y":1}"#),
            ("x = 1e300", "1e+300"),
        ] {
            let other = Setting::Other(json.into());
            assert_eq!(settings(text), Ok(vec![("x".into(), other)]), "{text}");
        }
        for wrong in ["x = nan", "x = [1, -inf]"] {
            let refused = "decode \"a\": setting \"x\" holds a number that isn't finite";
            assert_eq!(settings(wrong), Err(refused.into()), "{wrong}");
        }
    }

    #[test]
    fn leaving_an_analysis_out_leaves_out_what_reads_it() {
        let r = Recipe::parse(STACK).unwrap();
        assert_eq!(ids(&r.without("adi")), ["swd", "jtag"]);
        assert_eq!(ids(&r.without("swd")), ["jtag"]);
        assert_eq!(ids(&r.without("mem")), ["swd", "adi", "jtag"]);
        assert_eq!(r.without("none"), r);
    }

    #[test]
    fn fresh_ids_rename_what_is_taken_and_what_reads_it() {
        let r = Recipe::parse(STACK).unwrap();
        let taken = ["swd", "swd-2", "mem"];
        let f = r.fresh(|id| taken.contains(&id));
        assert_eq!(ids(&f), ["swd-3", "adi", "mem-2", "jtag"]);
        let reads = |a: &Analysis| a.inputs[0].1.clone();
        assert_eq!(reads(&f.analyses[1]), Input::Analysis("swd-3".into()));
        assert_eq!(reads(&f.analyses[2]), Input::Analysis("adi".into()));
        assert_eq!(r.fresh(|_| false), r, "nothing taken, nothing renamed");
    }

    #[test]
    fn ports_take_the_channel_named_else_one_named_as_the_port() {
        let wire = |name: &'static str, ports: Vec<PortDecl>| {
            let def =
                Definition::new(name, 1, Schema::new(vec![KindDecl::new("k")])).with_ports(ports);
            Entry::new(Arc::new(def), name, |_| Box::new(|_, _| unreachable!()))
        };
        let mut tdo = PortDecl::new("TDO");
        tdo.optional = true;
        let adi = Definition::new("adiv5", 1, Schema::new(vec![KindDecl::new("k")]))
            .with_inputs([UpstreamDecl::new("transfers", Mode::Pieces)]);
        let registry = Registry {
            decoders: vec![
                wire("swd", vec!["SWCLK".into(), "SWDIO".into()]),
                wire("jtag", vec!["TCK".into(), "TMS".into(), tdo]),
                Entry::new(Arc::new(adi), "ADIv5", |_| Box::new(|_, _| unreachable!())),
            ],
            presets: vec![],
        };
        let channels = ["swclk", "D1", "TMS", "SWDIO"].map(String::from);
        let r = Recipe::parse(STACK)
            .unwrap()
            .on_channels(&registry, &channels);
        let channel = |a: &Analysis| -> Vec<(String, String)> {
            (a.inputs.iter())
                .map(|(p, i)| match i {
                    Input::Channel(c) => (p.clone(), c.clone()),
                    Input::Analysis(up) => (p.clone(), format!("<{up}>")),
                })
                .collect()
        };
        let pairs = |v: &[(&str, &str)]| -> Vec<(String, String)> {
            v.iter().map(|&(a, b)| (a.into(), b.into())).collect()
        };
        assert_eq!(
            channel(&r.analyses[0]),
            pairs(&[("SWCLK", "swclk"), ("SWDIO", "D1")]),
            "SWCLK is not a channel, so the port's name finds swclk; D1 is"
        );
        assert_eq!(channel(&r.analyses[1]), pairs(&[("transfers", "<swd>")]));
        assert_eq!(
            channel(&r.analyses[3]),
            pairs(&[("TMS", "TMS")]),
            "TCK and TDO left without a channel the recording has"
        );
    }

    /// A source that ticks once every five of the axis's reads a fifth as many ticks for the same
    /// time, wherever it is aligned.
    #[test]
    fn a_window_spans_the_same_time_on_a_slower_source() {
        use escapement_tickwave_view::format::model::Ratio;
        let m = |n| Ratio::integer(n).unwrap();
        assert_eq!(on_timeline(1000, &Mapping::new(0, 0, m(1))), 1000);
        assert_eq!(on_timeline(1000, &Mapping::new(0, 0, m(5))), 200);
        assert_eq!(on_timeline(1000, &Mapping::new(700, -30, m(3))), 334);
        assert_eq!(on_timeline(1, &Mapping::new(0, 0, m(5))), 1);
    }
}
