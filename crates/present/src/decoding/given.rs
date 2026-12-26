//! Decoders given as text, each what a `-d` of the commands takes: `uart`, or
//! `serial=uart:line=TX,baud=115200`. `recipe` makes of them the recipe a file would hold.

use escapement_tickwave_decode::recipe::{Analysis, Input, Recipe, Registry, called};
use escapement_tickwave_decode::{Definition, InputDecl, Setting, SettingDecl, SettingType};
use escapement_tickwave_view::format::annotations;

use super::on_channels;
use super::settings::{self, Given, as_held, default_of, reads, said};

/// The names of `registry`'s decoders, as a refusal lists them.
fn names(registry: &Registry) -> String {
    let names = registry.decoders.iter().map(|e| e.definition());
    let names: Vec<&str> = names.map(|d| d.name.as_ref()).collect();
    names.join(", ")
}

/// The decoder `name` names, letters' case aside: by its name, or by the start of one alone.
pub fn decoder<'a>(registry: &'a Registry, name: &str) -> Result<&'a Definition, String> {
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
        [one] => newest(one).ok_or_else(|| "a decoder just listed".to_owned()),
        [] => Err(format!(
            "tickwave has no decoder {name:?}. It has {}",
            names(registry)
        )),
        _ => Err(format!(
            "{name:?} could be {}: give its whole name",
            begin.join(" or ")
        )),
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
fn pairs<'k>(text: &str, keys: &[&'k str]) -> Result<Vec<(&'k str, String)>, String> {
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
            return Err(format!("{key} is given twice"));
        }
    }
    Ok(pairs)
}

/// The refusal of `piece`, which starts with none of `keys`.
fn no_key(piece: &str, keys: &[&str]) -> String {
    let keys = keys.join(", ");
    match piece.split_once('=') {
        Some((key, _)) => format!("it takes no {:?}: its keys are {keys}", key.trim()),
        None => format!("{piece:?} is no KEY=VALUE: its keys are {keys}"),
    }
}

/// The refusal of `value`, which `why` says is no value for its key. Where it runs on into what
/// reads as another key, that key is what is wrong.
fn no_value(value: &str, keys: &[&str], why: String) -> String {
    let next = value.split_once([',', ':']).map(|(_, rest)| rest);
    let word = |k: &str| !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || c == '_');
    match next.and_then(|n| Some((n, n.split_once('=')?.0.trim()))) {
        Some((_, key)) if keys.iter().any(|k| k.eq_ignore_ascii_case(key)) => {
            "a comma goes between one KEY=VALUE and the next".to_owned()
        }
        Some((next, key)) if word(key) => no_key(next, keys),
        _ => why,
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

/// What a refusal says of the channels a decoder can read.
fn choose(channels: &[String]) -> String {
    match channels {
        [] => "The recording has no digital channel".to_owned(),
        all => format!("The digital channels are {}", all.join(", ")),
    }
}

/// Why a `-d` can't be taken.
#[derive(Debug)]
pub enum Refused {
    /// It names a channel that isn't there.
    NoChannel(String),
    Other(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::NoChannel(why) | Self::Other(why)) = self;
        f.write_str(why)
    }
}

impl std::error::Error for Refused {}

impl Refused {
    /// What it says, after `place`, which it is about.
    fn at(self, place: &str) -> Self {
        match self {
            Self::NoChannel(why) => Self::NoChannel(format!("{place}: {why}")),
            Self::Other(why) => Self::Other(format!("{place}: {why}")),
        }
    }
}

impl From<String> for Refused {
    fn from(why: String) -> Self {
        Self::Other(why)
    }
}

/// The recipe the `-d`s `given` make over a recording whose digital channels are `channels`, `edges`
/// how many each has, as a file with those tables would. A port left out takes the channel the
/// viewers' forms start it on, and a line of the second list says which.
pub fn recipe(
    registry: &Registry,
    channels: &[String],
    edges: impl Fn(&str) -> Option<u64>,
    given: &[String],
) -> Result<(Recipe, Vec<String>), Refused> {
    let mut recipe = Recipe::default();
    for text in given {
        let a =
            analysis(registry, channels, &recipe, text).map_err(|e| e.at(&format!("-d {text}")))?;
        recipe.analyses.push(a);
    }
    let mut chose = vec![];
    let on = on_channels(&recipe, registry, channels, |c| c, edges);
    for ((a, was), text) in on.analyses.iter().zip(&recipe.analyses).zip(given) {
        let def = decoder(registry, &a.decoder)?;
        let open = |p: &&str| a.channel(p).is_none() && a.upstream().is_none();
        let ports = def.ports.iter().filter(|p| !p.optional);
        let open: Vec<&str> = ports.map(|p| p.name.as_ref()).filter(open).collect();
        if !open.is_empty() {
            let keys: Vec<String> = open.iter().map(|p| format!("{p}=CHANNEL")).collect();
            return Err(Refused::from(format!(
                "-d {text}: {} needs a channel for {}: add {}. {}",
                a.decoder,
                open.join(" and "),
                keys.join(","),
                choose(channels)
            )));
        }
        if a.upstream().is_none()
            && let Some(wrong) = def.wrong_lines(|p| a.channel(&p.name).is_some())
        {
            return Err(format!("-d {text}: {wrong}. {}", choose(channels)).into());
        }
        let took: Vec<String> = (a.inputs.iter())
            .filter(|(p, _)| was.inputs.iter().all(|(q, _)| q != p))
            .filter_map(|(p, _)| Some(format!("{p}={}", a.channel(p)?)))
            .collect();
        if !took.is_empty() {
            chose.push(format!(
                "{}: reading {}, as none was given",
                a.id,
                took.join(",")
            ));
        }
    }
    let file = annotations::recipe_text(&on.to_tables())?;
    let recipe = Recipe::parse(&file).map_err(|e| format!("-d {}: {e}", given.join(" -d ")))?;
    Ok((recipe, chose))
}

/// The name of `def` without whose it is, which a decoder from a module's says before a slash: an
/// analysis's id holds none.
pub fn own_name(def: &Definition) -> &str {
    def.name.rsplit('/').next().unwrap_or_default()
}

/// The analysis `text`, a `-d`, gives after those of `before`.
fn analysis(
    registry: &Registry,
    channels: &[String],
    before: &Recipe,
    text: &str,
) -> Result<Analysis, Refused> {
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
        Some(id) if taken(id) => {
            return Err(Refused::from(format!(
                "another -d is named {id}: give this one a name of its own"
            )));
        }
        Some(id) => id.to_owned(),
        None => (1..)
            .map(|n| match n {
                1 => own_name(def).to_owned(),
                n => format!("{}-{n}", own_name(def)),
            })
            .find(|id| !taken(id))
            .ok_or_else(|| "a free name".to_owned())?,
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
                    Refused::NoChannel(no_value(&value, &words, why))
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
                    return Err(no_value(value, &words, why).into());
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
                return Err(Refused::from(format!(
                    "{} reads what {} decodes: give that first, as in `-d {} -d {text}`",
                    def.name,
                    from.join(" or "),
                    from.first().unwrap_or(&"")
                )));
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
pub fn givers<'a>(registry: &'a Registry, def: &Definition) -> Vec<&'a str> {
    (registry.decoders.iter())
        .map(|e| e.definition())
        .filter(|d| reads(def, d).is_some())
        .map(|d| d.name.as_ref())
        .collect()
}
