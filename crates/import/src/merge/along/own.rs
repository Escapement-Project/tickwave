//! An input's sidecar as its own readers have it, and what its generators wrote, each annotation where
//! the merge has it.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use escapement_tickwave_format::annotations::{self, Annotation, Carried, Included, LinesOf};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_format::model::ChannelData;
use escapement_tickwave_format::parts::line_span;
use escapement_tickwave_words::{Marked, tr};
use serde_json::Value;

use super::super::{Error, Held, Input, Layout, Note, Places};
use super::{BARE, GENERATED, Left, Map, NO_CHANNEL};

/// A generator's annotations of one input.
pub struct Program {
    pub name: String,
    /// Its file's first line's keys.
    pub head: Map,
    pub lines: Vec<Map>,
    /// What they hold that this version doesn't know.
    unknown: Carried,
}

impl Program {
    /// That it carries what this version doesn't know, where it does.
    pub fn says(&self, input: usize, stem: &str) -> Option<Note> {
        (!self.unknown.is_empty()).then(|| Note::KeysCarried {
            input,
            stem: stem.to_owned(),
            generator: self.name.clone(),
            keys: self.unknown.iter().cloned().collect(),
        })
    }

    /// Its name, its first line's keys and its other lines, as `Sidecar` has them.
    pub fn written(self) -> (String, Map, String) {
        let mut text = String::new();
        for line in &self.lines {
            text += &serde_json::to_string(line).expect("a map serialises");
            text.push('\n');
        }
        (self.name, self.head, text)
    }
}

/// An input and its sidecar, where that was made for it.
pub struct Own<'a> {
    pub input: &'a Input,
    /// As a note says which input: from 1.
    pub number: usize,
    /// Its hand-written file's text, or of one that holds nothing where it has none that reads.
    pub hand: Cow<'a, str>,
    /// Its generators' files, in sidecar order.
    files: Vec<Included<'a>>,
    /// What reading them out of a bundle left out.
    left_out: &'a [String],
    pub places: Places,
    /// Its channels that the merge takes, each by its own name and the merge's, in the merge's order.
    channels: Vec<(&'a str, &'a str)>,
    pub names: BTreeMap<&'a str, &'a str>,
    /// The units of those that have one, by the merge's names.
    pub units: BTreeMap<&'a str, &'a str>,
    /// The generated annotations that the hand-written file names, each with whether it comes along.
    pub named: BTreeMap<String, (Annotation, bool)>,
}

impl<'a> Own<'a> {
    /// Of `input`, the `j`th. None where it has no sidecar, or one made for another recording, which
    /// `notes` then says.
    pub fn of(
        (j, input): (usize, &'a Input),
        layout: &'a Layout,
        derived: &'a [(usize, String, String)],
        notes: &mut Vec<Note>,
    ) -> Result<Option<Self>, Error> {
        let number = j + 1;
        let beside = (&input.beside, &[][..]);
        let mut sidecars = [beside, (&input.bundled, &input.left_out)]
            .into_iter()
            .filter_map(|(files, left_out)| Some((files.as_ref()?, left_out)))
            .peekable();
        let (files, left_out, named, read) = loop {
            let Some((files, left_out)) = sidecars.next() else {
                return Ok(None);
            };
            let named = annotations::hand_written(files.keys().map(String::as_str)).ok();
            let refused = named.and_then(|file| {
                let hand = &files[file];
                let keys = annotations::hand_keys(hand).unwrap_or_default();
                elsewhere((number, input), (file, true), &keys).or_else(|| {
                    let read = annotations::resolve_lenient(hand, &[], &input.header, None);
                    (read.refused).then(|| unread((number, input), file))
                })
            });
            let Some(why) = refused else {
                break (files, left_out, named, named);
            };
            // What generators wrote doesn't hang on a hand-written file that doesn't read.
            let alone = matches!(why, Note::Unread { .. }) && sidecars.peek().is_none();
            notes.push(why);
            if alone {
                break (files, left_out, named, None);
            }
        };
        let bare = || format!("{BARE}recording_id = \"{}\"\n", input.header.content_id);
        let hand = read.map_or_else(|| bare().into(), |file| Cow::from(&files[file]));
        let others = files
            .iter()
            .filter(|(name, _)| Some(name.as_str()) != named);
        let others: Vec<Included<'a>> =
            others.map(|(name, text)| Included { name, text }).collect();
        let include = annotations::include_order(&hand).unwrap_or_default();
        let mut generators = Vec::new();
        for &Included { name, text } in annotations::in_include_order(&include, &others) {
            let file = Included { name, text };
            let note = match annotations::generator_head_keys(file.text) {
                Some(keys) => elsewhere((number, input), (file.name, false), &keys),
                None => Some(unread((number, input), file.name)),
            };
            match note {
                Some(note) => notes.push(note),
                None => generators.push(file),
            }
        }
        let (channels, units) = channels((j, input), layout, derived);
        Ok(Some(Self {
            input,
            number,
            hand,
            files: generators,
            left_out,
            places: Places::of((j, input), layout, derived)?,
            names: channels.iter().copied().collect(),
            channels,
            units,
            named: BTreeMap::new(),
        }))
    }

    /// Each generator's file's first line alone, which is all that a hand-written file is held to.
    pub fn heads(&self) -> Vec<Included<'a>> {
        let head = |f: &Included<'a>| Included {
            name: f.name,
            text: f.text.split_inclusive('\n').next().unwrap_or_default(),
        };
        self.files.iter().map(head).collect()
    }

    /// What its generators wrote, each annotation where the merge has it, a program for each file
    /// though none of its lines comes along. `left` counts those, and `notes` says which lines the
    /// input's own readers leave out.
    pub fn generated(&mut self, left: &mut Left, notes: &mut Vec<Note>) -> Vec<Program> {
        let asked = ids_named(&self.hand);
        let mut broken = self.left_out.to_vec();
        let every: Vec<Value> = self.channels.iter().map(|&(_, name)| name.into()).collect();
        let on = LinesOf::new(&self.input.header);
        let (mut programs, mut named) = (Vec::new(), BTreeMap::new());
        for file in &self.files {
            let (Some(name), Some(head)) = (
                annotations::generator_source(file.text),
                annotations::generator_head_keys(file.text),
            ) else {
                continue;
            };
            let later = annotations::later_generator(file.text);
            let mut program = Program {
                name,
                head,
                lines: Vec::new(),
                unknown: Carried::new(),
            };
            let mut ids = HashSet::new();
            let lines = file.text.lines().filter(|l| !l.trim().is_empty());
            for line in lines.skip(1) {
                let read = held(
                    &program.name,
                    line,
                    (&on, &self.input.header),
                    later,
                    &mut ids,
                );
                let (mut line, a, unknown) = match read {
                    Ok(read) => read,
                    Err(why) => {
                        broken.push(why);
                        continue;
                    }
                };
                let placed = self.placed(&mut line, &a, &every);
                if asked.contains(&a.id) {
                    named.insert(a.id.clone(), (a, placed.is_ok()));
                }
                match placed {
                    Ok(()) => {
                        program.unknown.extend(unknown);
                        program.lines.push(line);
                    }
                    Err(why) => left.add(GENERATED, why),
                }
            }
            programs.push(program);
        }
        self.named = named;
        notes.extend(self.broken(GENERATED, broken.len(), broken));
        programs
    }

    /// `line`, which reads as `a`, as the merge has it, on `every` channel where it names none; or why
    /// it stays behind.
    fn placed(&self, line: &mut Map, a: &Annotation, every: &[Value]) -> Result<(), Marked> {
        let measure = line.get("measure").and_then(|m| m["channel"].as_str());
        let on = a.channels.iter().map(String::as_str);
        let (start, end) = self.places.at(on, measure, (a.start, a.end)).there()?;
        let named = |channel: &String| self.names.get(channel.as_str());
        let channels: Vec<Value> = match a.channels.is_empty() {
            true => every.to_vec(),
            false => (a.channels.iter().filter_map(named))
                .map(|&name| name.into())
                .collect(),
        };
        if channels.is_empty() {
            return Err(NO_CHANNEL);
        }
        line.insert("channels".into(), channels.into());
        line.insert("start".into(), start.into());
        if let Some(end) = end {
            line.insert("end".into(), end.into());
        }
        if let Some(Value::Object(measure)) = line.get_mut("measure") {
            let channel = measure.get("channel").and_then(Value::as_str);
            match channel.and_then(|c| self.names.get(c)) {
                Some(&name) => _ = measure.insert("channel".into(), name.into()),
                None => _ = line.remove("measure"),
            }
        }
        Ok(())
    }

    /// `count` of `what` that break a rule in the input itself, and `why`.
    pub fn broken(&self, what: Held, count: usize, why: Vec<String>) -> Option<Note> {
        (count > 0).then(|| Note::LinesLeftOut {
            input: self.number,
            stem: self.input.stem.clone(),
            what,
            count,
            why,
        })
    }
}

/// The names `input`, the `j`th, and the merge have for each channel the merge takes of it, and the
/// units of those that have one, by the merge's names.
fn channels<'a>(
    (j, input): (usize, &'a Input),
    layout: &'a Layout,
    derived: &'a [(usize, String, String)],
) -> (Vec<(&'a str, &'a str)>, BTreeMap<&'a str, &'a str>) {
    let (mut channels, mut units) = (Vec::new(), BTreeMap::new());
    for c in layout.channels.iter().filter(|c| c.input == j) {
        let own = &input.recording.channels[c.channel];
        channels.push((&*own.name, &*c.name));
        if let ChannelData::Analog(a) = &own.data {
            units.insert(&*c.name, c.unit.as_deref().unwrap_or(&a.unit));
        }
    }
    for (_, own, name) in derived.iter().filter(|(i, ..)| *i == j) {
        channels.push((own, name));
        let of = input.recording.derived.iter().find(|d| d.name == *own);
        units.extend(of.map(|d| (&**name, &*d.unit)));
    }
    (channels, units)
}

/// That `file` of `input`'s sidecar, or the `whole` of it, was made for another recording, where
/// `keys` say so: its times aren't this one's.
fn elsewhere(
    (number, input): (usize, &Input),
    (file, whole): (&str, bool),
    keys: &Map,
) -> Option<Note> {
    let made_for = keys.get("recording_id")?.as_str()?;
    let recording = input.header.content_id.to_string();
    (made_for != recording).then(|| Note::OtherRecording {
        input: number,
        stem: input.stem.clone(),
        file: file.to_owned(),
        whole,
        made_for: made_for.to_owned(),
        recording,
    })
}

fn unread((number, input): (usize, &Input), file: &str) -> Note {
    Note::Unread {
        input: number,
        stem: input.stem.clone(),
        file: file.to_owned(),
    }
}

/// The ids that the hand-written file `hand` names annotations by.
fn ids_named(hand: &str) -> BTreeSet<String> {
    let keys = annotations::hand_keys(hand).unwrap_or_default();
    let each = |key: &str, name: &'static str| {
        let list = keys.get(key).and_then(Value::as_array);
        list.into_iter()
            .flatten()
            .filter_map(move |t| t[name].as_str())
    };
    let spans = each("persistence", "span").filter_map(|span| span.strip_prefix('@'));
    let refs = each("annotation", "ref").chain(spans);
    refs.map(str::to_owned).collect()
}

/// A line of generator `source`'s file as its recording's readers take it: its fields, and the
/// annotation, with what a later minor version's line holds that this one doesn't know. Or why
/// they leave it out: it doesn't read, it breaks a rule there, or it gives an id again, `ids`
/// holding those its generator gave, borrowed from their lines: a `String` for each, once freed,
/// leaves holes in the heap that slow the encoding after.
fn held<'l>(
    source: &str,
    line: &'l str,
    (lines, header): (&LinesOf<'_>, &Header),
    later: bool,
    ids: &mut HashSet<Cow<'l, str>>,
) -> Result<(Map, Annotation, Carried), String> {
    // Not an `Option`, in which serde borrows no `Cow`.
    #[derive(serde::Deserialize)]
    struct Id<'l> {
        #[serde(borrow)]
        id: Cow<'l, str>,
    }
    let id = serde_json::from_str(line).ok().map(|Id { id }| id);
    let named = |why: &str| {
        let id = id.as_deref().unwrap_or_else(|| tr!("(no id)"));
        format!("{source}/{id}: {why}")
    };
    // A line past the recording's end gives no id, as in a bundle's reading.
    let past = || line_span(line, header.timebase).is_ok_and(|(start, _)| start >= header.length);
    let read = lines.resolve(source, line, later);
    if let Some(id) = &id
        && (read.is_ok() || !past())
        && !ids.insert(id.clone())
    {
        return Err(named(tr!("an id its generator has given already")));
    }
    let (a, unknown) = read.map_err(|problems| named(&problems.join("; ")))?;
    let fields = serde_json::from_str(line).map_err(|e| named(&e.to_string()))?;
    Ok((fields, a, unknown))
}
