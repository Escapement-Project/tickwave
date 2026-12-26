//! Decoders given on the command line: `-d`, which makes the recipe a file would, and
//! `tickwave decoders`, which says what each decoder reads and takes.

use std::io::Write;

use anyhow::{Error, Result};
use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_decode::{Definition, InputDecl, LinesDecl};
use escapement_tickwave_format::header::{ChannelKind, Header};
use escapement_tickwave_present::decoding::given::{self, decoder, givers};
use escapement_tickwave_present::decoding::settings::{default_of, named, said, takes};
use tracing::info;

use crate::TARGET;
use crate::words::quoted;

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
    let (channels, edges) = digital(header);
    let edges = |c: &str| channels.iter().position(|n| n == c).map(|k| edges[k]);
    let (recipe, chose) = given::recipe(registry, &channels, edges, given).map_err(Error::msg)?;
    for line in chose {
        info!(target: TARGET, "{line}");
    }
    Ok(recipe)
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

/// `tickwave decoders`: a line for each decoder, saying what it reads; or of the one `name` names,
/// what it takes.
pub fn list(registry: &Registry, name: Option<&str>, out: &mut dyn Write) -> Result<()> {
    if let Some(name) = name {
        let def = decoder(registry, name).map_err(Error::msg)?;
        return describe(registry, def, out);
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

/// What `def` reads and takes, and a `-d` line to copy.
fn describe(registry: &Registry, def: &Definition, out: &mut dyn Write) -> Result<()> {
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
        let about = s.about.as_deref().unwrap_or_default();
        writeln!(out, "      {}. {about} {}", named(s), takes(s))?;
    }
    writeln!(out, "\ntickwave decode capture.sr{}", line(registry, def))?;
    Ok(())
}

/// The `-d`s that run `def`: on the first decoder it can read, where it reads no channel, and on
/// channels D0, D1 and so on, with the fewest lines of a bus that comes in several widths and its
/// first setting at its default.
fn line(registry: &Registry, def: &Definition) -> String {
    let mut before = String::new();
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
        before = line(registry, up);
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
    format!("{before} -d {}", quoted(&format!("{}{keys}", def.name)))
}
