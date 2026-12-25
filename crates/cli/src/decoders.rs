//! Decoders given on the command line: `-d`, which makes the recipe a file would, and
//! `tickwave decoders`, which says what each decoder reads and takes.

use std::io::Write;

use anyhow::{Context, Result, anyhow, bail};
use escapement_tickwave_decode::recipe::{Analysis, Input, Recipe, Registry, called};
use escapement_tickwave_decode::{
    Definition, InputDecl, LinesDecl, Setting, SettingDecl, SettingType,
};
use escapement_tickwave_format::annotations;
use escapement_tickwave_format::header::{ChannelKind, Header};
use escapement_tickwave_present::decoding::on_channels;
use escapement_tickwave_present::decoding::settings::{
    self, Given, as_held, default_of, named, reads, said, takes,
};
use tracing::info;

use crate::TARGET;
use crate::words::quoted;

/// The names of `registry`'s decoders, as a refusal lists them.
fn names(registry: &Registry) -> String {
    let names = registry.decoders.iter().map(|e| e.definition());
    let names: Vec<&str> = names.map(|d| d.name.as_ref()).collect();
    names.join(", ")
}

/// The decoder `name` names, letters' case aside: by its name, or by the start of one alone.
fn decoder<'a>(registry: &'a Registry, name: &str) -> Result<&'a Definition> {
    let all = || registry.decoders.iter().map(|e| e.definition().as_ref());
    let newest =
        |n: &str| (all().filter(|d| d.name.eq_ignore_ascii_case(n))).max_by_key(|d| d.version);
    if let Some(d) = newest(name) {
        return Ok(d);
    }
    let start = name.to_ascii_lowercase();
    let mut begin: Vec<&str> = (all().map(|d| d.name.as_ref()))
        .filter(|n| !start.is_empty() && n.to_ascii_lowercase().starts_with(&start))
        .collect();
    begin.dedup();
    match begin[..] {
        [one] => newest(one).context("a decoder just listed"),
        [] => bail!(
            "tickwave has no decoder {name:?}. It has {}",
            names(registry)
        ),
        _ => bail!(
            "{name:?} could be {}: give its whole name",
            begin.join(" or ")
        ),
    }
}

/// What a key of a `-d` gives.
enum Key<'a> {
    /// A wire port's channel.
    Port(&'a str),
    /// The analysis an input reads.
    Upstream(&'a str),
    Setting(&'a SettingDecl),
}

/// The keys `def` takes, in its order: its ports, its inputs from other decoders, its settings.
fn keys(def: &Definition) -> Vec<(&str, Key<'_>)> {
    let mut keys: Vec<(&str, Key<'_>)> = (def.ports.iter())
        .map(|p| (p.name.as_ref(), Key::Port(&p.name)))
        .collect();
    for i in &def.inputs {
        if let InputDecl::Upstream(u) = i
            && keys.iter().all(|(k, _)| *k != u.port)
        {
            keys.push((&u.port, Key::Upstream(&u.port)));
        }
    }
    keys.extend(
        def.settings
            .iter()
            .map(|s| (s.name.as_ref(), Key::Setting(s))),
    );
    keys
}

/// `text`'s `KEY=VALUE` pairs, a comma parting two only where one of `keys` and `=` follow it: a
/// channel's name can hold one, and a list's value does. The keys as `keys` has them.
fn pairs<'k>(text: &str, keys: &[&'k str]) -> Result<Vec<(&'k str, String)>> {
    let starts = |piece: &str| {
        let (key, value) = piece.split_once('=')?;
        let key = keys.iter().find(|k| k.eq_ignore_ascii_case(key.trim()))?;
        Some((*key, value.to_owned()))
    };
    let mut pairs: Vec<(&str, String)> = vec![];
    for piece in text.split(',') {
        match (starts(piece), pairs.last_mut()) {
            (Some(pair), _) => pairs.push(pair),
            (None, Some((_, value))) => *value = format!("{value},{piece}"),
            (None, None) => return Err(no_key(piece, keys)),
        }
    }
    for (k, (key, _)) in pairs.iter().enumerate() {
        if pairs[..k].iter().any(|(other, _)| other == key) {
            bail!("{key} is given twice");
        }
    }
    Ok(pairs)
}

/// The refusal of `piece`, which starts with none of `keys`.
fn no_key(piece: &str, keys: &[&str]) -> anyhow::Error {
    let keys = keys.join(", ");
    match piece.split_once('=') {
        Some((key, _)) => anyhow!("it takes no {:?}: its keys are {keys}", key.trim()),
        None => anyhow!("{piece:?} is no KEY=VALUE: its keys are {keys}"),
    }
}

/// The refusal of `value`, which `why` says is no value for its key. Where it runs on into what
/// reads as another key, that key is what is wrong.
fn no_value(value: &str, keys: &[&str], why: String) -> anyhow::Error {
    let next = value.split_once([',', ':']).map(|(_, rest)| rest);
    let word = |k: &str| !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || c == '_');
    match next.and_then(|n| Some((n, n.split_once('=')?.0.trim()))) {
        Some((_, key)) if keys.iter().any(|k| k.eq_ignore_ascii_case(key)) => {
            anyhow!("a comma goes between one KEY=VALUE and the next")
        }
        Some((next, key)) if word(key) => no_key(next, keys),
        _ => anyhow!(why),
    }
}

/// `text` as `decl`'s value.
fn setting(decl: &SettingDecl, text: &str) -> Result<Setting, String> {
    let given = match decl.ty {
        SettingType::Flag { .. } => match text.trim().to_ascii_lowercase().as_str() {
            "on" | "true" => Given::Flag(true),
            "off" | "false" => Given::Flag(false),
            _ => Given::Other,
        },
        SettingType::List { .. } if text.trim().is_empty() => Given::List(vec![]),
        SettingType::List { .. } => Given::List(text.split(',').map(Given::Text).collect()),
        _ => Given::Text(text.trim()),
    };
    settings::value(decl, &given)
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

/// What a refusal says of the channels a decoder can read.
fn choose(channels: &[String]) -> String {
    match channels {
        [] => "The recording has no digital channel".to_owned(),
        all => format!("The digital channels are {}", all.join(", ")),
    }
}

/// The recipe the `-d`s `given` make over the recording of `header`, as a file with those tables
/// would. A port left out takes the channel the viewers' forms start it on, and a line says which.
pub fn recipe(registry: &Registry, header: &Header, given: &[String]) -> Result<Recipe> {
    let (channels, edges) = digital(header);
    let mut recipe = Recipe::default();
    for text in given {
        let a = analysis(registry, &channels, &recipe, text)
            .map_err(|e| anyhow!("-d {text}: {e:#}"))?;
        recipe.analyses.push(a);
    }
    let edges_of = |c: &str| channels.iter().position(|n| n == c).map(|k| edges[k]);
    let on = on_channels(&recipe, registry, &channels, |c| c, edges_of);
    for ((a, was), text) in on.analyses.iter().zip(&recipe.analyses).zip(given) {
        let def = decoder(registry, &a.decoder)?;
        let open = |p: &&str| a.channel(p).is_none() && a.upstream().is_none();
        let ports = def.ports.iter().filter(|p| !p.optional);
        let open: Vec<&str> = ports.map(|p| p.name.as_ref()).filter(open).collect();
        if !open.is_empty() {
            let keys: Vec<String> = open.iter().map(|p| format!("{p}=CHANNEL")).collect();
            bail!(
                "-d {text}: {} needs a channel for {}: add {}. {}",
                a.decoder,
                open.join(" and "),
                keys.join(","),
                choose(&channels)
            );
        }
        if a.upstream().is_none()
            && let Some(wrong) = def.wrong_lines(|p| a.channel(&p.name).is_some())
        {
            bail!("-d {text}: {wrong}. {}", choose(&channels));
        }
        let took: Vec<String> = (a.inputs.iter())
            .filter(|(p, _)| was.inputs.iter().all(|(q, _)| q != p))
            .filter_map(|(p, _)| Some(format!("{p}={}", a.channel(p)?)))
            .collect();
        if !took.is_empty() {
            info!(target: TARGET, "{}: reading {}, as none was given", a.id, took.join(","));
        }
    }
    #[derive(serde::Serialize)]
    struct File {
        decode: Vec<annotations::Analysis>,
    }
    let file = toml::to_string(&File {
        decode: on.to_tables(),
    })?;
    Recipe::parse(&file).map_err(|e| anyhow!("-d {}: {e}", given.join(" -d ")))
}

/// The analysis `text`, a `-d`, gives after those of `before`.
fn analysis(
    registry: &Registry,
    channels: &[String],
    before: &Recipe,
    text: &str,
) -> Result<Analysis> {
    let (head, rest) = match text.split_once(':') {
        Some((head, rest)) => (head, Some(rest)),
        None => (text, None),
    };
    let (id, name) = match head.split_once('=') {
        Some((id, name)) => (Some(id), name),
        None => (None, head),
    };
    let def = decoder(registry, name)?;
    let taken = |id: &str| before.analyses.iter().any(|a| a.id == id);
    let id = match id {
        Some(id) if taken(id) => bail!("another -d is named {id}: give this one a name of its own"),
        Some(id) => id.to_owned(),
        None => (1..)
            .map(|n| match n {
                1 => def.name.to_string(),
                n => format!("{}-{n}", def.name),
            })
            .find(|id| !taken(id))
            .context("a free name")?,
    };
    let known = keys(def);
    let words: Vec<&str> = known.iter().map(|(k, _)| *k).collect();
    let given = rest.map_or(Ok(vec![]), |rest| pairs(rest, &words))?;
    let (mut inputs, mut set) = (vec![], vec![]);
    for (key, value) in given {
        match known.iter().find(|(k, _)| *k == key).map(|(_, k)| k) {
            Some(Key::Port(port)) => {
                let exact = channels.iter().find(|c| **c == value);
                let on = exact.or_else(|| called(channels, &|c| c, value.trim()));
                let on = on.ok_or_else(|| {
                    let why = format!("no digital channel {value:?}. {}", choose(channels));
                    no_value(&value, &words, why)
                })?;
                inputs.push((port.to_string(), Input::Channel(on.clone())));
            }
            Some(Key::Upstream(port)) => {
                let value = value.trim();
                if !taken(value) {
                    let ids: Vec<&str> = before.analyses.iter().map(|a| a.id.as_str()).collect();
                    let why = match ids[..] {
                        [] => format!("{port} reads another -d, given before this one"),
                        _ => format!(
                            "no -d before this one is named {value:?}. Those are {}",
                            ids.join(", ")
                        ),
                    };
                    return Err(no_value(value, &words, why));
                }
                inputs.push((port.to_string(), Input::Analysis(value.to_owned())));
            }
            Some(Key::Setting(decl)) => {
                let v = setting(decl, &value).map_err(|takes| {
                    no_value(&value, &words, format!("{key} can't be {value:?}. {takes}"))
                })?;
                set.push((key.to_owned(), v));
            }
            None => {}
        }
    }
    if inputs.is_empty() {
        let read = before.analyses.iter().rev().find_map(|a| {
            let port = reads(def, registry.find(&a.decoder, a.version)?.definition())?;
            Some((port, Input::Analysis(a.id.clone())))
        });
        match read {
            Some(read) => inputs.push(read),
            None if def.wire_input().is_some() => {}
            None => {
                let from = givers(registry, def);
                bail!(
                    "{} reads what {} decodes: give that first, as in `-d {} -d {text}`",
                    def.name,
                    from.join(" or "),
                    from.first().unwrap_or(&"")
                )
            }
        }
    }
    Ok(Analysis {
        id,
        decoder: def.name.to_string(),
        version: def.version,
        label: None,
        inputs,
        settings: set,
    })
}

/// What `a` sets each setting of `def` to, as a `-d` would.
pub fn set(def: &Definition, a: &Analysis) -> String {
    let value = |s: &SettingDecl| {
        let given = a.settings.iter().find(|(k, _)| *k == s.name);
        let value = given.map_or_else(|| default_of(s), |(_, v)| Some(as_held(s, v.clone())));
        value.map_or(String::new(), |v| said(s, &v))
    };
    let each = def
        .settings
        .iter()
        .map(|s| format!("{}={}", s.name, value(s)));
    each.collect::<Vec<_>>().join(", ")
}

/// The decoders of `registry` whose output `def` reads.
fn givers<'a>(registry: &'a Registry, def: &Definition) -> Vec<&'a str> {
    (registry.decoders.iter())
        .map(|e| e.definition())
        .filter(|d| reads(def, d).is_some())
        .map(|d| d.name.as_ref())
        .collect()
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
        return describe(registry, decoder(registry, name)?, out);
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
