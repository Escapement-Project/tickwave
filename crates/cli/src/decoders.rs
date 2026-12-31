//! Decoders given on the command line: `-d`, which makes the recipe a file would, and
//! `tickwave decoders`, which says what each decoder reads, takes and finds; and those of a WASM module.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use escapement_tickwave_decode::recipe::{Input, Recipe, Registry};
use escapement_tickwave_decode::{Definition, InputDecl, LinesDecl, Setting};
use escapement_tickwave_format::header::{ChannelKind, Header};
use escapement_tickwave_format::model::{Channel, ChannelData};
use escapement_tickwave_present::decoding::given::{self, decoder, givers};
use escapement_tickwave_present::decoding::settings::{default_of, named, said, takes};
use tracing::{info, warn};

use crate::TARGET;
use crate::words::quoted;

/// The decoders a command knows: those built in, and those of the modules it's given.
#[derive(clap::Args)]
pub struct Modules {
    /// A WASM module of decoders that may be named beside those built in, each as
    /// `<whose>/<decoder>`. Give it again for more modules. Its code reaches nothing but the lines
    /// and items it decodes.
    #[arg(long = "module", value_name = "FILE")]
    modules: Vec<PathBuf>,
}

impl Modules {
    /// The flags that name them again.
    pub fn flags(&self) -> String {
        let flag = |m: &PathBuf| format!(" --module {}", quoted(&m.display().to_string()));
        self.modules.iter().map(flag).collect()
    }

    /// Whether each can be loaded. A viewer takes the later of two that have a decoder of one name.
    pub fn check(&self) -> Result<()> {
        (self.modules.iter()).try_for_each(|module| load(&mut Registry::default(), module))
    }

    /// Their files, as given.
    pub fn files(self) -> Vec<PathBuf> {
        self.modules
    }

    pub fn registry(&self) -> Result<Registry> {
        let mut registry = escapement_tickwave_decoders::recipe::registry();
        for module in &self.modules {
            load(&mut registry, module)?;
        }
        Ok(registry)
    }
}

/// Adds the decoders of the WASM module at `path` to `registry`.
fn load(registry: &mut Registry, path: &Path) -> Result<()> {
    let bytes = std::fs::read(path).with_context(|| path.display().to_string())?;
    let hear = |decoder: &str, words: &str| warn!("{decoder} failed: {words}");
    escapement_tickwave_external::add(registry, &bytes, Arc::new(hear))
        .with_context(|| format!("{}: no decoders to load", path.display()))
}

/// The recording's digital channels, each with its edges.
fn digital(header: &Header) -> (Vec<String>, Vec<u64>) {
    (header.channels.iter())
        .filter_map(|c| match c.data {
            ChannelKind::Digital { edges, .. } => Some((c.name.clone(), edges)),
            _ => None,
        })
        .unzip()
}

/// The recipe the `-d`s `given` make over the recording of `header` (`given::recipe`), a line said
/// for each that takes a channel it wasn't given.
pub fn recipe(registry: &Registry, header: &Header, given: &[String]) -> Result<Recipe> {
    Ok(Made::of(registry, digital(header), given)?.said())
}

/// What `recipe` gives, and the lines it says.
pub struct Made {
    recipe: Recipe,
    chose: Vec<String>,
}

impl Made {
    fn of(
        registry: &Registry,
        (channels, edges): (Vec<String>, Vec<u64>),
        given: &[String],
    ) -> Result<Self> {
        let edges = |c: &str| channels.iter().position(|n| n == c).map(|k| edges[k]);
        let (recipe, chose) = given::recipe(registry, &channels, edges, given)?;
        Ok(Self { recipe, chose })
    }

    /// Over all of a capture's `channels`: which one a decoder takes unasked depends on the others.
    pub fn over(registry: &Registry, channels: &[Channel], given: &[String]) -> Result<Self> {
        let digital = channels.iter().filter_map(|c| match &c.data {
            ChannelData::Digital(d) => Some((c.name.clone(), d.count)),
            ChannelData::Analog(_) => None,
        });
        Self::of(registry, digital.unzip(), given)
    }

    pub fn reads(&self) -> HashSet<String> {
        reads(&self.recipe)
    }

    pub fn said(self) -> Recipe {
        for line in self.chose {
            info!(target: TARGET, "{line}");
        }
        self.recipe
    }
}

/// The channels that `recipe` reads.
pub fn reads(recipe: &Recipe) -> HashSet<String> {
    let inputs = recipe.analyses.iter().flat_map(|a| &a.inputs);
    let channels = inputs.filter_map(|(_, from)| match from {
        Input::Channel(c) => Some(c.clone()),
        Input::Analysis(_) => None,
    });
    channels.collect()
}

/// The run of lines that `def`'s port at `place` is one of, and its own place in it.
fn run_of(def: &Definition, place: usize) -> Option<(&LinesDecl, usize)> {
    let run = def.lines.iter().find(|l| l.places().contains(&place))?;
    Some((run, place - run.places().start))
}

/// Those of `run`'s counts that are more than `least`, as `4 or 8`.
fn counts(run: &LinesDecl, least: usize) -> String {
    let counts = run.counts.iter().filter(|&&n| usize::from(n) > least);
    let counts: Vec<String> = counts.map(u8::to_string).collect();
    match &counts[..] {
        [rest @ .., last] if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => counts.concat(),
    }
}

/// `tickwave decoders`: a line for each decoder, those of `modules` too, saying what it reads; or of
/// the one `name` names, what it takes.
pub fn list(modules: &Modules, name: Option<&str>, out: &mut dyn Write) -> Result<()> {
    let registry = &modules.registry()?;
    if let Some(name) = name {
        let def = decoder(registry, name).map_err(anyhow::Error::msg)?;
        return describe(registry, def, &modules.flags(), out);
    }
    let wide = (registry.decoders.iter()).map(|e| e.definition().name.len());
    let wide = wide.max().unwrap_or(0);
    for e in &registry.decoders {
        let def = e.definition();
        let mut what = vec![];
        if def.wire_input().is_some() {
            let ports = def.ports.iter().enumerate();
            let ports = ports.filter_map(|(k, p)| match run_of(def, k) {
                Some((run, 0)) => {
                    let last = &run.ports.last()?.name;
                    let (name, counts) = (run.name.to_lowercase(), counts(run, 0));
                    Some(format!("{} to {last} ({name}: {counts})", p.name))
                }
                Some(_) => None,
                None if p.optional => Some(format!("{} if there is one", p.name)),
                None => Some(p.name.to_string()),
            });
            let ports: Vec<String> = ports.collect();
            let s = if ports.len() == 1 { "" } else { "s" };
            what.push(format!("channel{s} {}", ports.join(", ")));
        }
        let from = givers(registry, def);
        if !from.is_empty() {
            what.push(format!("what {} decodes", from.join(" or ")));
        }
        writeln!(out, "{:wide$}  reads {}", def.name, what.join(", or "))?;
    }
    writeln!(out, "\n`tickwave decoders <NAME>` gives what one takes.")?;
    Ok(())
}

/// What `def` reads, takes and finds, and a sidecar's table and a `-d` line to copy, with the `flags`
/// that `registry` took.
fn describe(registry: &Registry, def: &Definition, flags: &str, out: &mut dyn Write) -> Result<()> {
    let label = (registry.find(&def.name, def.version)).map_or("", |e| e.label.as_str());
    writeln!(out, "{}: {label}, version {}", def.name, def.version)?;
    if !def.ports.is_empty() {
        writeln!(out, "\nChannels it reads:")?;
    }
    for (k, p) in def.ports.iter().enumerate() {
        let optional = match run_of(def, k) {
            Some((run, k)) if run.counts.first().is_some_and(|&n| k >= n.into()) => {
                format!(" (with {} {})", counts(run, k), run.name.to_lowercase())
            }
            _ if p.optional => " (optional)".to_owned(),
            _ => String::new(),
        };
        writeln!(out, "  {}{optional}", p.name)?;
        if let Some(about) = &p.about {
            writeln!(out, "      {about}")?;
        }
    }
    let ups = (def.inputs.iter()).filter_map(|i| match i {
        InputDecl::Upstream(u) => Some(u),
        _ => None,
    });
    for (n, u) in ups.enumerate() {
        if n == 0 {
            let or = if def.ports.is_empty() {
                "What"
            } else {
                "Or what"
            };
            writeln!(out, "\n{or} another decoder gives:")?;
        }
        let from: Vec<&str> = u.from.iter().map(|n| n.as_ref()).collect();
        writeln!(out, "  {}, from {}", u.port, from.join(" or "))?;
        if let Some(about) = &u.about {
            writeln!(out, "      {about}")?;
        }
    }
    if !def.settings.is_empty() {
        writeln!(out, "\nSettings, each with its default:")?;
    }
    for s in &def.settings {
        let default = default_of(s).map_or(String::new(), |v| said(s, &v));
        writeln!(out, "  {}={default}", s.name)?;
        write!(out, "      {}. ", named(s))?;
        if let Some(about) = &s.about {
            write!(out, "{}. ", about.trim_end_matches('.'))?;
        }
        writeln!(out, "{}", takes(s))?;
    }
    let kinds = |error: bool| -> Vec<&str> {
        let kinds = def.schema.kinds.iter().filter(|k| k.error == error);
        kinds.map(|k| k.name.as_ref()).collect()
    };
    writeln!(out, "\nWhat it finds, as --kinds takes it:")?;
    writeln!(out, "  {}", kinds(false).join(", "))?;
    if let errors = kinds(true)
        && !errors.is_empty()
    {
        writeln!(out, "  errors: {}", errors.join(", "))?;
    }
    let given = given(registry, def);
    // As many as `given` names at most, of a decoder it stands on too.
    let ports = registry.decoders.iter().map(|e| e.definition().ports.len());
    let channels: Vec<String> = (0..ports.max().unwrap_or(0))
        .map(|k| format!("D{k}"))
        .collect();
    let (recipe, _) = given::recipe(registry, &channels, |_| None, &given)?;
    write!(
        out,
        "\nIn a sidecar, tickwave-annotations/1.1 or later, for both viewers:\n\n{}",
        tables(&recipe)
    )?;
    let line: String = given.iter().map(|d| format!(" -d {}", quoted(d))).collect();
    writeln!(out, "tickwave decode capture.sr{flags}{line}")?;
    Ok(())
}

/// `recipe` as a sidecar's `[[decode]]` tables, an empty line after each.
fn tables(recipe: &Recipe) -> String {
    let text = |s: &str| toml::Value::from(s).to_string();
    let inline = |name: &str, pairs: Vec<String>| match pairs.is_empty() {
        true => String::new(),
        false => format!("{name} = {{ {} }}\n", pairs.join(", ")),
    };
    let mut out = String::new();
    for a in &recipe.analyses {
        let inputs = a.inputs.iter().map(|(port, from)| match from {
            Input::Channel(c) => format!("{port} = {}", text(c)),
            Input::Analysis(id) => format!("{port} = {{ analysis = {} }}", text(id)),
        });
        let settings = a.settings.iter().filter_map(|(name, value)| {
            let value = match value {
                Setting::Flag(on) => on.to_string(),
                Setting::Int(n) => n.to_string(),
                Setting::List(list) => format!("{list:?}"),
                Setting::Name(name) => text(name),
                Setting::Time(time) => text(&time.to_string()),
                Setting::Decimal(d) => d.to_string(),
                _ => return None,
            };
            Some(format!("{name} = {value}"))
        });
        out += &format!(
            "[[decode]]\nid = {}\ndecoder = {}\nversion = {}\n{}{}\n",
            text(&a.id),
            text(&a.decoder),
            a.version,
            inline("inputs", inputs.collect()),
            inline("settings", settings.collect()),
        );
    }
    out
}

/// The `-d`s that run `def`: on the first decoder it can read, where it reads no channel, and on
/// channels D0, D1 and so on, with the fewest lines of a bus that comes in several widths and its
/// first setting at its default.
fn given(registry: &Registry, def: &Definition) -> Vec<String> {
    let mut given = Vec::new();
    let mut keys: Vec<String> = vec![];
    if def.wire_input().is_some() {
        let few = |run: &LinesDecl| run.counts.iter().find(|&&n| n > 0).copied().unwrap_or(0);
        let ports = def.ports.iter().enumerate();
        let ports = ports.filter(|&(k, _)| run_of(def, k).is_none_or(|(r, k)| k < few(r).into()));
        let ports = ports.enumerate();
        keys.extend(ports.map(|(k, (_, p))| format!("{}=D{k}", p.name)));
    } else if let Some(up) = givers(registry, def).first()
        && let Ok(up) = decoder(registry, up)
    {
        given = self::given(registry, up);
    }
    if let Some(s) = def.settings.first()
        && let Some(v) = default_of(s).map(|v| said(s, &v)).filter(|v| !v.is_empty())
    {
        keys.push(format!("{}={v}", s.name));
    }
    let keys = match keys.is_empty() {
        true => String::new(),
        false => format!(":{}", keys.join(",")),
    };
    given.push(format!("{}{keys}", def.name));
    given
}
