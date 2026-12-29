//! `tickwave annotations add`, `change` and `remove`: a program, usually a coding agent, writes what
//! it found in a recording into the sidecar beside it. Its notes go in a generator's file of their
//! own, which the hand-written file includes. All three go through `update`.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use escapement_tickwave_files::{Original, Update, held};
use escapement_tickwave_format::annotations::{Checked, generator_source, line_id};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::edit::{self, Fields, Op};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_format::writer::{generator_file, generator_file_name};
use escapement_tickwave_import::sidecar::is_beside;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use crate::input::needs_recording;
use crate::recording::read_footer;
use crate::sidecar::{
    AGENT, Note, SidecarFiles, is_agents, no_note, note_in, read_sidecar, reported,
    resolve_bundled, resolve_files, sidecar_beside,
};
use crate::window::Place;
use crate::words::{annotations, as_argument, json, quoted, shown, there_are};
use crate::{AddArgs, ChangeArgs, Exit, NOT_THERE, NoteArgs, REFUSED, RemoveArgs, record};

/// How long a command starts over for where others write to the same sidecar. It takes milliseconds
/// where one or two do.
const WITHIN: Duration = Duration::from_secs(10);
/// A note's keys in the order ANNOTATIONS.md gives them.
const KEYS: [&str; 10] = [
    "id", "start", "end", "channels", "label", "kind", "text", "paint", "measure", "values",
];

/// A `--source`, which is part of a file's name and of each of its notes' ids.
pub fn agent_name(text: &str) -> Result<String, String> {
    match is_agents(text) && is_word(text) && !text.ends_with('-') {
        true => Ok(text.into()),
        false => Err(format!(
            "an agent's notes go by {AGENT:?}, or by a name of letters and digits after that and a \
             dash, such as {AGENT}-uart"
        )),
    }
}

/// A `--kind`, which is part of the note's id.
pub fn kind(text: &str) -> Result<String, String> {
    match text.is_empty() || is_word(text) {
        true => Ok(text.into()),
        false => Err("a kind is one word of letters, digits, '-', '_' and '.'".into()),
    }
}

fn is_word(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_alphanumeric() || "-_.".contains(c))
}

/// A `--label`.
pub fn label(text: &str) -> Result<String, String> {
    match text.trim() {
        "" => Err("a note has a label".into()),
        _ => Ok(text.into()),
    }
}

/// A `--value`: a figure's name, and the figure, or "" for none.
pub fn value(text: &str) -> Result<(String, String), String> {
    let (name, figure) = text
        .split_once('=')
        .ok_or("expected NAME=FIGURE, such as low=\"6 ns\"")?;
    // As the help and the sidecar write one: a shell that keeps the quotes gives them too.
    let figure = figure.trim();
    let bare = figure.strip_prefix('"').and_then(|f| f.strip_suffix('"'));
    Ok((name.trim().into(), bare.unwrap_or(figure).trim().into()))
}

/// The sidecar a command changes: its files as they are to be, and what each held.
struct Sidecar<'a> {
    recording: &'a Path,
    header: &'a Header,
    /// Its hand-written file.
    path: PathBuf,
    /// The hand-written file, then each it includes.
    files: SidecarFiles,
    /// What was on disk by each file's name. One that isn't here wasn't there.
    was: BTreeMap<String, String>,
    /// The recording as it was read, where the files come from its bundle.
    bundled: Option<Original>,
}

/// Where a note is that a command may change.
enum Whose {
    /// In an agent's file, one of `Sidecar::files`, on a line counted from 0.
    Agents { file: usize, line: usize },
    /// In the hand-written file, by its place among the annotations.
    Persons { index: usize },
}

/// What a command did to a note, for its answer.
struct Did {
    what: &'static str,
    id: String,
    /// The file the note is in.
    file: String,
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// `path` as a line says it.
fn said(path: &Path) -> String {
    shown(&path.display().to_string())
}

fn text_at(path: &Path) -> Result<Option<String>> {
    let reading = || format!("reading {}", said(path));
    let bytes = held(path).with_context(reading)?;
    bytes
        .map(String::from_utf8)
        .transpose()
        .with_context(reading)
}

impl<'a> Sidecar<'a> {
    /// The sidecar at `path` of the recording at `recording`. Where there is none, and it isn't one
    /// that was `given`, the one the recording bundles, or else a new one, neither on disk yet.
    fn read(
        recording: &'a Path,
        file: &mut fs::File,
        footer: &'a Footer,
        path: PathBuf,
        given: bool,
    ) -> Result<Self> {
        let mut sidecar = Self {
            recording,
            header: &footer.header,
            path,
            files: Vec::new(),
            was: BTreeMap::new(),
            bundled: None,
        };
        if given || sidecar.path.exists() {
            sidecar.files = read_sidecar(&sidecar.path)?;
            sidecar.was = sidecar.files.iter().cloned().collect();
            return Ok(sidecar);
        }
        let hand = name_of(&sidecar.path);
        let Some((_, mut files)) = record::bundled(recording, file, footer)? else {
            let start = Op::Start {
                recording: name_of(recording),
                recording_id: footer.header.content_id.to_string(),
            };
            sidecar.files = vec![(hand, edit::edit("", &start)?)];
            return Ok(sidecar);
        };
        files[0].0 = hand;
        sidecar.bundled = Some(Original::of(file)?);
        for (name, text) in &files[1..] {
            if !is_beside(name) {
                bail!(
                    "{}: it bundles a file named {name:?}, which can't go beside it",
                    said(recording)
                );
            }
            match text_at(&sidecar.path.with_file_name(name))? {
                None => {}
                Some(there) if there == *text => {
                    sidecar.was.insert(name.clone(), there);
                }
                Some(_) => bail!(
                    "{}: it bundles a sidecar, whose files go beside it with this note, and another \
                     {} is there. Move that away, or name the sidecar with --sidecar <FILE>",
                    said(recording),
                    shown(name)
                ),
            }
        }
        sidecar.files = files;
        Ok(sidecar)
    }

    /// The sidecar resolved, and whether its hand-written file names another recording, as it does
    /// where the recording was renamed.
    fn check(&self) -> Result<(Checked, bool)> {
        let why = match resolve_files(self.header, self.recording, &self.files) {
            Ok(checked) => return Ok((checked, false)),
            Err(why) => why,
        };
        match resolve_bundled(self.header, &self.files) {
            Ok(checked) => Ok((checked, true)),
            Err(_) => Err(reported(&self.path, Err(why)).unwrap_err()),
        }
    }

    /// Where a note goes, by what of the sidecar `@ID` names.
    fn place(&self, place: &Place) -> Result<Option<Note>> {
        place.of(self.header, |id| note_in(&self.path, &self.check()?.0, id))
    }

    /// The note `id`, to `doing`, "change" or "remove": an agent's, or where `hand_written` a
    /// person's. Nobody else's, as the program that wrote it writes its file whole on its next run.
    fn find(&self, id: &str, hand_written: bool, doing: &str) -> Result<Whose> {
        let path = said(&self.path);
        let hand = edit::fields(&self.files[0].1).with_context(|| path.clone())?;
        if let Some(index) = hand.iter().position(|f| f.id.as_deref() == Some(id)) {
            return match hand_written {
                true => Ok(Whose::Persons { index }),
                false => bail!(
                    "{path}: a person wrote {id:?}. To {doing} it all the same, give --hand-written"
                ),
            };
        }
        if let Some((source, own)) = id.split_once('/')
            && let Some(file) = self.file_of(source)
            && let Some((line, _)) = line_of(&self.files[file].1, own)
        {
            return match is_agents(source) {
                true => Ok(Whose::Agents { file, line }),
                false => bail!(
                    "{path}: {id:?} is from {source}, which writes its notes again each time it runs, \
                     so that can't be {doing}d. To say more of it, add a note of your own at @{id}"
                ),
            };
        }
        let (checked, _) = self.check()?;
        Err(match checked.annotations.iter().any(|a| a.id == id) {
            true => anyhow!("{path}: {id:?} is on no line of its own"),
            false => no_note(&self.path, &checked, id),
        })
    }

    fn edit(&mut self, op: &Op) -> Result<()> {
        let hand = &mut self.files[0].1;
        *hand = edit::edit(hand, op).with_context(|| said(&self.path))?;
        Ok(())
    }

    fn did(&self, what: &'static str, id: &str, file: usize) -> Did {
        Did {
            what,
            id: id.into(),
            file: self.files[file].0.clone(),
        }
    }

    /// The included file of generator `source`, by its place.
    fn file_of(&self, source: &str) -> Option<usize> {
        let of = |(_, text): &(String, String)| generator_source(text).as_deref() == Some(source);
        self.files[1..].iter().position(of).map(|k| k + 1)
    }

    /// As `file_of`, a file started where the sidecar includes none.
    fn file_for(&mut self, source: &str) -> Result<usize> {
        if let Some(k) = self.file_of(source) {
            return Ok(k);
        }
        let hand = &self.files[0].0;
        let stem = (hand.strip_suffix(".annotations.toml"))
            .or_else(|| hand.strip_suffix(".toml"))
            .unwrap_or(hand);
        let name = generator_file_name(stem, source);
        let text = match text_at(&self.path.with_file_name(&name))? {
            None => generator_file(source, None, self.header.content_id, &[]),
            // Left by a command that was stopped before the hand-written file included it.
            Some(there) if generator_source(&there).as_deref() == Some(source) => {
                self.was.insert(name.clone(), there.clone());
                there
            }
            Some(_) => bail!(
                "{}: {source:?} notes would go in this file, and it holds something else. Give \
                 another --source, or move it away",
                said(&self.path.with_file_name(&name))
            ),
        };
        self.edit(&Op::Include { file: name.clone() })?;
        self.files.push((name, text));
        Ok(self.files.len() - 1)
    }

    /// Writes each file that changes, its name put in `wrote`: the hand-written one last, so that a
    /// command stopped before the end leaves a sidecar that is whole. False, and the rest unwritten,
    /// once any file of the sidecar isn't as it was read, as it was checked with those.
    fn write(&self, wrote: &mut Vec<String>) -> Result<bool> {
        let mut there = self.was.clone();
        let (hand, included) = self.files.split_first().expect("the hand-written file");
        // Each is written out before the first takes its place.
        let updates = (included.iter().chain([hand]))
            .filter(|(name, text)| self.was.get(name) != Some(text))
            .map(|(name, text)| {
                let path = self.path.with_file_name(name);
                let update = Update::new(&path, self.was.contains_key(name), text.as_bytes());
                Ok((update.with_context(|| writing(&path))?, path, name, text))
            })
            .collect::<Result<Vec<_>>>()?;
        for (update, path, name, text) in updates {
            let as_read = || {
                for (name, _) in &self.files {
                    let now = held(&self.path.with_file_name(name))?;
                    if now.as_deref() != there.get(name).map(|text| text.as_bytes()) {
                        return Ok(false);
                    }
                }
                (self.bundled.as_ref()).map_or(Ok(true), |was| was.still_at(self.recording))
            };
            if !update.place_if(as_read).with_context(|| writing(&path))? {
                return Ok(false);
            }
            there.insert(name.clone(), text.clone());
            wrote.push(name.clone());
        }
        Ok(true)
    }
}

fn writing(path: &Path) -> String {
    format!("writing {}", said(path))
}

/// Has `change` change the sidecar of the recording at `recording`: the one `given`, or the one
/// beside it. Checks what comes of it, writes that, and prints what it did. It starts over where
/// another program wrote to the sidecar meanwhile.
fn update(
    recording: &Path,
    given: Option<&Path>,
    change: impl Fn(&mut Sidecar) -> Result<Did>,
) -> Result<()> {
    needs_recording(recording, "a sidecar goes with a recording")?;
    let path = given.map_or_else(|| sidecar_beside(recording), Path::to_owned);
    if let Some(file) = [recording, &path].iter().find(|p| p.to_str().is_none()) {
        bail!(
            "{}: its name isn't UTF-8, as the files a sidecar names have to be. Rename it first",
            said(file)
        );
    }
    // What a try that was overtaken wrote before it was.
    let mut wrote = Vec::new();
    let until = Instant::now() + WITHIN;
    loop {
        let (mut file, _, footer) = read_footer(recording)?;
        let mut sidecar =
            Sidecar::read(recording, &mut file, &footer, path.clone(), given.is_some())?;
        let did = change(&mut sidecar)?;
        let (checked, renamed) = sidecar.check()?;
        if sidecar.write(&mut wrote)? {
            let mut answer = answer(&sidecar, &did, &checked, &wrote);
            if renamed {
                answer += &format!(
                    "# {} is another recording's by its `recording` line, which `tickwave annotations \
                     check` refuses. Mend that line: recording = {:?}\n",
                    said(&path),
                    name_of(recording)
                );
            }
            let bundle = record::bundled(recording, &mut file, &footer)?;
            if bundle.is_some_and(|(_, bundle)| !crate::bundle::alike(&bundle, &sidecar.files)) {
                let file = quoted(&shown(&as_argument(recording)));
                answer += &format!(
                    "# The recording bundles a sidecar too, and it isn't this one any more. To put \
                     this one in it: tickwave bundle {file} -o {file}\n"
                );
            }
            return Ok(io::stdout().lock().write_all(answer.as_bytes())?);
        }
        if Instant::now() > until {
            bail!(
                "{}: other programs kept writing to it for {} s. Run this again",
                said(&path),
                WITHIN.as_secs()
            );
        }
    }
}

/// What a command says it did.
fn answer(sidecar: &Sidecar, did: &Did, checked: &Checked, wrote: &[String]) -> String {
    let (hand, file) = (&sidecar.files[0].0, &did.file);
    let new = |name: &String| wrote.contains(name) && !sidecar.was.contains_key(name);
    let what = if wrote.is_empty() {
        "unchanged"
    } else {
        did.what
    };
    let mut text = format!("{what} {}", shown(&did.id));
    if let Some(note) = checked.annotations.iter().find(|a| a.id == did.id) {
        text += &match note.end {
            Some(end) => format!("  {}..{end}", note.start),
            None => format!("  {}", note.start),
        };
        let channels: Vec<String> = note.channels.iter().map(|c| shown(c)).collect();
        if !channels.is_empty() {
            text += &format!("  {}", channels.join(", "));
        }
    }
    text += &match wrote.is_empty() {
        true => format!(
            "\n# {} had it so already: nothing was written.",
            shown(file)
        ),
        false if new(file) => format!("\n# In {}, which is new.", shown(file)),
        false => format!("\n# In {}.", shown(file)),
    };
    if file != hand && wrote.contains(hand) {
        text += &match (new(hand), &sidecar.bundled) {
            (true, Some(_)) => format!(
                " {} is new too, with the notes and decoders that the recording bundles.",
                shown(hand)
            ),
            (true, None) => format!(" {} is new too, and includes it.", shown(hand)),
            (false, _) => format!(
                " {} now includes it, and nothing else in it changed.",
                shown(hand)
            ),
        };
    }
    let all = checked.annotations.len() + checked.pending.len();
    let generated = (checked.annotations.iter()).filter(|a| a.source.is_some());
    let generated = generated.count();
    text + &format!(
        "\n# The sidecar checks: {}, {} hand-written and {generated} generated.\n",
        annotations(all as u64),
        all - generated
    )
}

/// A note's line, its keys in ANNOTATIONS.md's order.
struct Line<'a>(&'a Map<String, Value>);

impl Serialize for Line<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let known = (KEYS.iter()).filter_map(|&key| self.0.get_key_value(key));
        let others = (self.0.iter()).filter(|(key, _)| !KEYS.contains(&key.as_str()));
        s.collect_map(known.chain(others))
    }
}

/// `text` with its line `at`, counted from 0, in the place of the one there: "" takes that out.
fn with_line(text: &str, at: usize, line: &str) -> String {
    (text.split_inclusive('\n').enumerate())
        .map(|(k, old)| if k == at { line } else { old })
        .collect()
}

/// The line of a generator's file `text` that has the note `id`, its first line not among them, by its
/// place and as it reads.
fn line_of<'t>(text: &'t str, id: &str) -> Option<(usize, &'t str)> {
    (text.split_inclusive('\n').enumerate())
        .filter(|(_, line)| !line.trim().is_empty())
        .skip(1)
        .find(|(_, line)| line_id(line).as_deref() == Some(id))
}

/// A note's keys to set, or with None to take out. Not its `values`, which are set one by one.
type Edits = Vec<(&'static str, Option<Value>)>;

fn edits(at: Option<Note>, label: Option<&str>, more: &NoteArgs, h: &Header) -> Result<Edits> {
    let mut edits = Edits::new();
    if let Some(Note { start, end }) = at {
        edits.extend([("start", Some(start.into())), ("end", end.map(Into::into))]);
    }
    if let Some(channels) = channels(&more.channel, h)? {
        let some = (!channels.is_empty()).then(|| channels.into());
        edits.push(("channels", some));
    }
    for (key, text) in [
        ("label", label),
        ("kind", more.kind.as_deref()),
        ("text", more.text.as_deref()),
    ] {
        if let Some(text) = text {
            edits.push((key, (!text.is_empty()).then(|| text.into())));
        }
    }
    Ok(edits)
}

/// The channels `named`, each once and in the recording's order. None where none were, and none of
/// them for "", which stands for every channel.
fn channels(named: &[String], h: &Header) -> Result<Option<Vec<String>>> {
    match named {
        [] => return Ok(None),
        [all] if all.is_empty() => return Ok(Some(Vec::new())),
        _ => {}
    }
    let stored = h.channels.iter().map(|c| &*c.name);
    let has: Vec<&str> = stored.chain(h.derived.iter().map(|d| &*d.name)).collect();
    if let Some(name) = named.iter().find(|name| !has.contains(&name.as_str())) {
        let has = there_are(&has);
        let why = format!("no channel {name:?}; the recording has {has}");
        return Err(Exit::saying(NOT_THERE, why));
    }
    let of = |has: &&str| named.iter().any(|name| name == has);
    Ok(Some(has.into_iter().filter(of).map(Into::into).collect()))
}

/// Refuses two figures by one name: only one can be kept.
fn once(values: &[(String, String)]) -> Result<()> {
    let twice =
        |(k, (name, _)): &(usize, &(String, String))| values[..*k].iter().any(|v| v.0 == *name);
    match values.iter().enumerate().find(twice) {
        Some((_, (name, _))) => {
            let why = format!("--value {} is given twice", shown(name));
            Err(Exit::saying(REFUSED, why))
        }
        None => Ok(()),
    }
}

/// Puts `edits` and `values` in `note`. A figure given as "" goes.
fn put(note: &mut Map<String, Value>, edits: Edits, values: &[(String, String)]) {
    for (key, value) in edits {
        match value {
            Some(value) => note.insert(key.into(), value),
            None => note.remove(key),
        };
    }
    let mut all = match note.remove("values") {
        Some(Value::Object(all)) => all,
        _ => Map::new(),
    };
    for (name, figure) in values {
        match figure.is_empty() {
            true => all.remove(name),
            false => all.insert(name.clone(), figure.clone().into()),
        };
    }
    if !all.is_empty() {
        note.insert("values".into(), all.into());
    }
}

/// Runs `tickwave annotations add`.
pub fn add(asked: &AddArgs) -> Result<()> {
    if !asked.place.is_given() {
        return Err(Exit::saying(
            REFUSED,
            "a note says where: give --window START..END, or --at TIME for one place",
        ));
    }
    once(&asked.note.value)?;
    update(&asked.recording, asked.sidecar.as_deref(), |sidecar| {
        let at = sidecar.place(&asked.place)?;
        let start = at.map_or(0, |at| at.start);
        let kind = asked.note.kind.as_deref().filter(|kind| !kind.is_empty());
        let own = format!("{}/{start}", kind.unwrap_or("note"));
        let mut note = Map::from_iter([("id".to_owned(), own.clone().into())]);
        let edits = edits(at, Some(&asked.label), &asked.note, sidecar.header)?;
        put(&mut note, edits, &asked.note.value);
        let k = sidecar.file_for(&asked.source)?;
        let (file, text) = &mut sidecar.files[k];
        let did = Did {
            what: "added",
            id: format!("{}/{own}", asked.source),
            file: file.clone(),
        };
        let Some((_, there)) = line_of(text, &own) else {
            if !text.ends_with('\n') {
                text.push('\n');
            }
            // Its characters that would act on a terminal are escaped, for whoever prints the file.
            text.push_str(&json(&Line(&note))?);
            return Ok(did);
        };
        let there: Map<String, Value> = serde_json::from_str(there)?;
        if there == note {
            return Ok(did);
        }
        let label = there
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or_default();
        bail!(
            "{}: {:?} is another note there already, {label:?}. Change that one with `tickwave \
             annotations change`, or give this one another --kind, which its id starts with",
            shown(file),
            did.id
        )
    })
}

/// Runs `tickwave annotations change`.
pub fn change(asked: &ChangeArgs) -> Result<()> {
    let NoteArgs {
        channel,
        kind,
        text,
        value,
    } = &asked.note;
    let given = [
        asked.place.is_given(),
        asked.label.is_some(),
        !channel.is_empty(),
        kind.is_some(),
        text.is_some(),
        !value.is_empty(),
    ];
    if !given.contains(&true) {
        return Err(Exit::saying(
            REFUSED,
            "nothing to change: give what's to be different, such as --label",
        ));
    }
    once(value)?;
    update(&asked.recording, asked.sidecar.as_deref(), |sidecar| {
        let at = sidecar.place(&asked.place)?;
        let edits = edits(at, asked.label.as_deref(), &asked.note, sidecar.header)?;
        let found = sidecar.find(&asked.id, asked.hand_written, "change")?;
        match found {
            Whose::Agents { file, line } => {
                let text = &mut sidecar.files[file].1;
                let old = text.split_inclusive('\n').nth(line).unwrap_or_default();
                let was: Map<String, Value> = serde_json::from_str(old)?;
                let mut note = was.clone();
                put(&mut note, edits, value);
                if note != was {
                    *text = with_line(text, line, &json(&Line(&note))?);
                }
                Ok(sidecar.did("changed", &asked.id, file))
            }
            Whose::Persons { index } => {
                if !value.is_empty() {
                    bail!(
                        "{}: a figure in a note that a person wrote is changed in the file itself, \
                         under {:?}",
                        said(&sidecar.path),
                        asked.id
                    );
                }
                let gone = (edits.iter()).filter(|(_, value)| value.is_none());
                let remove = gone.map(|(key, _)| key.to_string()).collect();
                let set = edits
                    .iter()
                    .filter_map(|(key, value)| Some((key.to_string(), value.clone()?)));
                let fields: Fields = serde_json::from_value(Map::from_iter(set).into())?;
                sidecar.edit(&Op::Change {
                    index,
                    fields,
                    remove,
                })?;
                Ok(sidecar.did("changed", &asked.id, 0))
            }
        }
    })
}

/// Runs `tickwave annotations remove`.
pub fn remove(asked: &RemoveArgs) -> Result<()> {
    update(&asked.recording, asked.sidecar.as_deref(), |sidecar| {
        let file = match sidecar.find(&asked.id, asked.hand_written, "remove")? {
            Whose::Agents { file, line } => {
                let text = &mut sidecar.files[file].1;
                *text = with_line(text, line, "");
                file
            }
            Whose::Persons { index } => {
                sidecar.edit(&Op::Remove { index })?;
                0
            }
        };
        Ok(sidecar.did("removed", &asked.id, file))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::bundle_file;

    /// A viewer saves notes in a recording that has no sidecar beside it, after this has read those
    /// that were there: they'd be hidden by a sidecar made of the old ones.
    #[test]
    fn notes_put_in_the_recording_meanwhile_are_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec.tickwave");
        let recorded = include_bytes!("../../../web/fixtures/identify-swd.tickwave");
        fs::write(&recording, recorded).unwrap();
        let beside = sidecar_beside(&recording);
        let (_, _, footer) = read_footer(&recording).unwrap();
        let id = footer.header.content_id;
        let save = |note: &str| {
            let hand = format!(
                "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n[[annotation]]\n\
                 id = \"{note}\"\nstart = 1\n"
            );
            fs::write(&beside, hand).unwrap();
            bundle_file(&recording, &beside, &recording, false).unwrap();
            fs::remove_file(&beside).unwrap();
        };
        let written = |meanwhile: &dyn Fn()| {
            let (mut file, _, footer) = read_footer(&recording).unwrap();
            let mut sidecar =
                Sidecar::read(&recording, &mut file, &footer, beside.clone(), false).unwrap();
            sidecar.file_for(AGENT).unwrap();
            meanwhile();
            sidecar.write(&mut Vec::new()).unwrap()
        };
        save("first");
        assert!(!written(&|| save("second")));
        assert!(!beside.exists());
        assert!(written(&|| ()));
        assert!(fs::read_to_string(&beside).unwrap().contains("second"));
    }
}
