//! Edits of a sidecar's hand-written TOML file, one `[[annotation]]` table at a time, for the
//! annotation editor. Every byte outside the table an edit touches is copied from the old text,
//! so comments, blank lines, key order and spacing elsewhere survive.
//!
//! A table's text runs from the comments and blank lines above its header to the next table's,
//! so those lines go with it when it moves or is removed. Tables under it, such as
//! `[annotation.values]`, go with it too. Comments after the last table stay at the file's end.
//!
//! An edit checks no meaning: channels, times and ids are the resolver's to check. The one that
//! puts a recipe's `[[decode]]` tables in holds them to ANNOTATIONS.md's rules for tables first.
//! One sets how a view of the recording starts, in the `[view]` table, others write one
//! `[[overlay]]` or `[[role]]` table, and one adds a generator's file to `include`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use serde::Deserialize;
use serde_json::Map;
use toml_edit::{
    Array, ArrayOfTables, Document, DocumentMut, InlineTable, Item, Key, Table, TableLike, Value,
};

use crate::annotations::view::KEYS;
use crate::annotations::{Analysis, FORMAT, Input, Time, minor, overlays, persistence, roles};

/// The fields the editor manages, in the order a new table writes them: ANNOTATIONS.md's, where
/// `ref` follows `id`.
const MANAGED: [&str; 11] = [
    "id", "ref", "start", "end", "channels", "label", "kind", "text", "paint", "measure", "values",
];

/// One edit, as the page sends it in JSON. An index is a position in the file's
/// `[[annotation]]` array.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Op {
    /// A new file, from empty text.
    Start {
        recording: String,
        recording_id: String,
    },
    /// A new table, before the one at `index`, or after the last when `index` is their count.
    Insert {
        index: usize,
        fields: Fields,
    },
    /// Sets the managed fields given and removes those not given. Other keys stay.
    Replace {
        index: usize,
        fields: Fields,
    },
    /// Sets the managed fields given and removes those `remove` names. Every other key stays as
    /// the file has it, a managed one too, whatever it holds.
    Change {
        index: usize,
        fields: Fields,
        remove: Vec<String>,
    },
    Remove {
        index: usize,
    },
    /// The table at `from` goes to `to`, its index afterwards.
    Move {
        from: usize,
        to: usize,
    },
    /// The file's `[[decode]]` tables become `recipe`'s, the `[[decode]]` tables of a recipe's
    /// TOML (a view's `recipe`), in its order; or `tables`, each an `Analysis` as JSON, held to
    /// the same rules. One of the two. A table whose fields don't change keeps its text; one whose
    /// id the file has keeps the comments above it and how each field that doesn't change is
    /// written. They stand where the file's first one stood, else before its first annotation. A
    /// file of format 1.0 given a table names 1.1; one left with none keeps its format.
    Decode {
        #[serde(default)]
        recipe: Option<String>,
        #[serde(default)]
        tables: Option<Vec<serde_json::Value>>,
    },
    /// The file's `[[persistence]]` tables become `tables`, in their order and written as `Decode`
    /// writes its own, each its `id` and the fields to set as JSON: a null takes a field out, and
    /// one not given stays as the file has it. A file of an earlier format given one names 1.3.
    Persistence {
        tables: Vec<Map<String, serde_json::Value>>,
    },
    /// The file's `[view]` table shows `start` to `end`, each the recording's own where it isn't
    /// given, and `channels` in their order: every channel where none are listed, and those the
    /// file shows where `channels` isn't given. `expected`, `expected_kinds` and `hidden_decoders`
    /// are set where they are given, and a file given one names 1.4. Its `colour` stays, and a table
    /// left with nothing goes. A new one stands before the file's first table.
    View {
        #[serde(default)]
        channels: Option<Vec<String>>,
        #[serde(default)]
        start: Option<Time>,
        #[serde(default)]
        end: Option<Time>,
        #[serde(default)]
        expected: Option<Vec<String>>,
        #[serde(default)]
        expected_kinds: Option<Vec<String>>,
        #[serde(default)]
        hidden_decoders: Option<Vec<String>>,
    },
    /// Sets the fields given of the `[[overlay]]` table whose traces are on the channels `of`, in
    /// that order, or of a new one after the file's last where `of` isn't given. `fields` are as
    /// `Persistence` takes them. A table left with fewer than two traces goes, as it is no overlay
    /// then. A file of an earlier format given one names 1.2.
    Overlay {
        #[serde(default)]
        of: Option<Vec<String>>,
        fields: Map<String, serde_json::Value>,
    },
    /// Sets the fields given of the `[[role]]` table of their `name`, or of a new one after the
    /// file's last where none has it. `fields` are as `Persistence` takes them.
    Role {
        fields: Map<String, serde_json::Value>,
    },
    /// `file` goes last in the file's `include`, or in a new `include` on a line of its own below
    /// `recording_id`. Every other byte stays, and one that's listed already changes nothing.
    Include {
        file: String,
    },
}

/// A `[[decode]]` table's fields, in the order a new table writes them: ANNOTATIONS.md's.
const DECODE_KEYS: [&str; 6] = ["id", "decoder", "version", "label", "inputs", "settings"];

/// An annotation's managed fields. A null is the same as an absent field.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fields {
    pub id: Option<String>,
    pub start: Option<Time>,
    pub end: Option<Time>,
    pub channels: Option<Vec<String>>,
    pub label: Option<String>,
    pub kind: Option<String>,
    pub text: Option<String>,
    pub paint: Option<String>,
    pub measure: Option<MeasureField>,
    /// Figures by name, unchecked: the resolver says whether each is one.
    pub values: Option<BTreeMap<String, String>>,
    #[serde(rename = "ref")]
    pub target: Option<String>,
}

/// `measure`, unchecked: the resolver says whether `what` is a measure.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasureField {
    pub channel: String,
    pub what: String,
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct Error(String);

/// Read the managed fields of each annotation in file order. Of a `measure`, what a later version
/// adds to it is left out, and a `channel` it doesn't give is "".
pub fn fields(text: &str) -> Result<Vec<Fields>, Error> {
    let text = &crate::annotations::lines(text);
    let doc = Document::parse(text).map_err(|why| Error(why.to_string()))?;
    if let Some(item) = doc.as_table().get("annotation") {
        annotation_tables(item)?;
    }
    let doc: toml::Table = toml::from_str(text).map_err(|why| Error(why.to_string()))?;
    let Some(annotations) = doc.get("annotation") else {
        return Ok(Vec::new());
    };
    let tables = annotations
        .as_array()
        .ok_or_else(|| Error("annotation must be a list".into()))?;
    tables
        .iter()
        .map(|entry| {
            let mut table = entry
                .as_table()
                .cloned()
                .ok_or_else(|| Error("each annotation must be a table".into()))?;
            table.retain(|name, _| MANAGED.contains(&name));
            if let Some(toml::Value::Table(measure)) = table.get_mut("measure") {
                measure.retain(|name, _| matches!(name, "channel" | "what"));
                measure.entry("channel").or_insert_with(|| "".into());
            }
            toml::Value::Table(table)
                .try_into()
                .map_err(|why: toml::de::Error| Error(why.to_string()))
        })
        .collect()
}

fn annotation_tables(item: &Item) -> Result<&ArrayOfTables, Error> {
    match item {
        Item::ArrayOfTables(array) => Ok(array),
        Item::Value(Value::Array(_)) => Err(Error(
            "`annotation` is an inline array, `annotation = [...]`; the editor edits `[[annotation]]` tables only".into(),
        )),
        _ => Err(Error(
            "`annotation` is not an array of `[[annotation]]` tables, which is what the editor edits".into(),
        )),
    }
}

fn names(texts: &[String]) -> Value {
    Value::Array(texts.iter().map(String::as_str).collect::<Array>())
}

fn time(t: &Time) -> Value {
    match t {
        Time::Ticks(n) => Value::from(*n),
        Time::Text(s) => Value::from(s.as_str()),
    }
}

impl Fields {
    /// What takes the annotation of fields `was` to these, as `Op::Change` has it: the fields to
    /// set, and the names of those to remove. A form shows a text left out and an empty one alike,
    /// no figures and none given too, and channels in no order, so none is a change from the other.
    pub fn changes_from(&self, was: &Fields) -> (Fields, Vec<String>) {
        fn take<T: Clone>(
            name: &str,
            now: &Option<T>,
            same: bool,
            remove: &mut Vec<String>,
        ) -> Option<T> {
            if !same && now.is_none() {
                remove.push(name.to_owned());
            }
            now.clone().filter(|_| !same)
        }
        let mut remove = Vec::new();
        let r = &mut remove;
        let mut text = |name: &str, now: &Option<String>, was: &Option<String>| {
            let same = now.as_deref().unwrap_or("") == was.as_deref().unwrap_or("");
            take(name, now, same, r)
        };
        let mut set = Fields {
            id: text("id", &self.id, &was.id),
            target: text("ref", &self.target, &was.target),
            label: text("label", &self.label, &was.label),
            kind: text("kind", &self.kind, &was.kind),
            text: text("text", &self.text, &was.text),
            paint: text("paint", &self.paint, &was.paint),
            ..Fields::default()
        };
        let on = |c: &Option<Vec<String>>| c.iter().flatten().cloned().collect::<BTreeSet<_>>();
        let same = on(&self.channels) == on(&was.channels);
        set.channels = take("channels", &self.channels, same, r);
        set.start = take("start", &self.start, self.start == was.start, r);
        set.end = take("end", &self.end, self.end == was.end, r);
        set.measure = take("measure", &self.measure, self.measure == was.measure, r);
        let same = self.values.iter().flatten().eq(was.values.iter().flatten());
        set.values = take("values", &self.values, same, r);
        (set, remove)
    }

    /// The fields given, in `MANAGED` order. Each value is named here beside its key, so the order
    /// lives in `MANAGED` alone.
    fn values(&self) -> Vec<(&'static str, Value)> {
        let string = |s: &Option<String>| s.as_deref().map(Value::from);
        let mut given = [
            ("id", string(&self.id)),
            ("ref", string(&self.target)),
            ("start", self.start.as_ref().map(time)),
            ("end", self.end.as_ref().map(time)),
            ("channels", self.channels.as_ref().map(|c| names(c))),
            ("label", string(&self.label)),
            ("kind", string(&self.kind)),
            ("text", string(&self.text)),
            ("paint", string(&self.paint)),
            (
                "measure",
                self.measure.as_ref().map(|m| {
                    let mut t = InlineTable::new();
                    t.insert("channel", m.channel.as_str().into());
                    t.insert("what", m.what.as_str().into());
                    Value::InlineTable(t)
                }),
            ),
            (
                "values",
                (self.values.as_ref()).map(|v| Value::InlineTable(v.iter().collect())),
            ),
        ];
        MANAGED
            .into_iter()
            .filter_map(|k| {
                let (_, v) = given.iter_mut().find(|(g, _)| *g == k)?;
                Some((k, v.take()?))
            })
            .collect()
    }
}

/// Applies `op`, given as JSON, to the hand-written file's `text`.
pub fn edit_json(text: &str, op: &str) -> Result<String, Error> {
    let op: Op = serde_json::from_str(op).map_err(|e| Error(format!("the edit: {e}")))?;
    edit(text, &op)
}

/// `text` with each line ending in LF, where all of them end in CRLF.
fn crlf_lines(text: &str) -> Option<String> {
    let ends = text.matches("\r\n").count();
    (ends > 0 && text.matches('\n').count() == ends).then(|| text.replace("\r\n", "\n"))
}

/// Applies `op` to the hand-written file's `text`. A file whose lines all end in CRLF keeps those
/// line ends.
pub fn edit(text: &str, op: &Op) -> Result<String, Error> {
    if let Some(lines) = crlf_lines(text) {
        return Ok(edit(&lines, op)?.replace('\n', "\r\n"));
    }
    if let Op::Start {
        recording,
        recording_id,
    } = op
    {
        return start(text, recording, recording_id);
    }
    let parsed = Document::parse(text).map_err(|e| Error(e.to_string()))?;
    // Before the layout, which a file whose annotations aren't `[[annotation]]` tables has none of.
    if let Op::Include { file } = op {
        return include(text, &parsed, file);
    }
    let layout = Layout::of(&parsed, text)?;
    let n = layout.groups.len();
    let has = match n {
        1 => "the file has 1 annotation".to_owned(),
        n => format!("the file has {n} annotations"),
    };
    let in_range = |index: usize| {
        if index < n {
            Ok(())
        } else {
            Err(Error(format!("index {index} is out of range: {has}")))
        }
    };
    let splice = Splice {
        text,
        layout: &layout,
    };
    match op {
        Op::Start { .. } | Op::Include { .. } => unreachable!("handled above"),
        Op::Insert { index, fields } => {
            if *index > n {
                return Err(Error(format!(
                    "index {index} is out of range: {has}, so an insert takes 0 to {n}"
                )));
            }
            let at = match index {
                i if *i < n => Anchor::Before(*i),
                0 => Anchor::End,
                _ => Anchor::After(n - 1),
            };
            let before = splice.before(at);
            let new = new_table(fields, !text[..before].trim().is_empty());
            Ok(splice.apply(None, Some((at, new))))
        }
        Op::Replace { index, fields } | Op::Change { index, fields, .. } => {
            in_range(*index)?;
            let remove = match op {
                Op::Change { remove, .. } => Some(remove.as_slice()),
                _ => None,
            };
            if let Some(k) = (remove.into_iter().flatten()).find(|k| !MANAGED.contains(&k.as_str()))
            {
                return Err(Error(format!("the editor doesn't manage `{k}`")));
            }
            let group = &layout.groups[*index];
            let mut doc = parsed.into_mut();
            let key = doc
                .as_table()
                .key("annotation")
                .expect("the layout found the annotations")
                .clone();
            let table = doc["annotation"]
                .as_array_of_tables_mut()
                .and_then(|a| a.get_mut(*index))
                .expect("the layout found the annotation");
            set(table, &MANAGED, &fields.values(), |key| {
                remove.is_none_or(|r| r.iter().any(|k| k == key))
            });
            let mut array = ArrayOfTables::new();
            array.push(table.clone());
            let item = Item::ArrayOfTables(array);
            let start = group.ranges[0].start;
            let region = rendered(text, start, group.header.end, &key, item);
            Ok(splice.apply(Some(*index), Some((Anchor::Before(*index), region))))
        }
        Op::Remove { index } => {
            in_range(*index)?;
            Ok(splice.apply(Some(*index), None))
        }
        Op::Move { from, to } => {
            in_range(*from)?;
            in_range(*to)?;
            Ok(moved(&splice, *from, *to))
        }
        Op::Decode { recipe, tables } => decode(text, &parsed, &layout, (recipe, tables)),
        Op::Persistence { tables } => persistence(text, &parsed, &layout, tables),
        Op::View { .. } => opens(text, parsed, &layout, op),
        Op::Overlay { of, fields } => overlay(text, &parsed, &layout, of.as_deref(), fields),
        Op::Role { fields } => role(text, &parsed, &layout, fields),
    }
}

/// `Op::Move`, both in range.
fn moved(splice: &Splice, from: usize, to: usize) -> String {
    let text = splice.text;
    if from == to {
        return text.to_owned();
    }
    let ranges = splice.layout.groups[from].ranges.iter();
    let mut moved: String = ranges.map(|r| &text[r.clone()]).collect();
    if !moved.ends_with('\n') {
        moved.push('\n');
    }
    // The tables between `from` and `to` shift by one, so `to` names a table that stays.
    let at = if to < from {
        Anchor::Before(to)
    } else {
        Anchor::After(to)
    };
    splice.apply(Some(from), Some((at, moved)))
}

/// The text of a table from `start`, where its lines begin, with `item`, one table or a list of
/// one, in its place: up to its header's line, which `header_end` lies on, as the file has it, and
/// what follows rendered again.
fn rendered(text: &str, start: usize, header_end: usize, key: &Key, mut item: Item) -> String {
    let table = match &mut item {
        Item::ArrayOfTables(array) => array.get_mut(0),
        item => item.as_table_mut(),
    };
    table.expect("a table to render").decor_mut().clear();
    let mut one = DocumentMut::new();
    one.as_table_mut().insert_formatted(key, item);
    let whole = one.to_string();
    let body = whole.split_once('\n').map_or("", |(_, body)| body);
    let line_end = (text[header_end..].find('\n')).map_or(text.len(), |n| header_end + n + 1);
    let mut region = text[start..line_end].to_owned();
    if !body.is_empty() && !region.ends_with('\n') {
        region.push('\n');
    }
    region + body
}

/// `Op::Start`: a new file, where `text` is none yet.
fn start(text: &str, recording: &str, recording_id: &str) -> Result<String, Error> {
    if !text.trim().is_empty() {
        return Err(Error(
            "start makes a new file, and this one is not empty".into(),
        ));
    }
    let mut doc = DocumentMut::new();
    doc.insert("format", FORMAT.into());
    doc.insert("recording", recording.into());
    doc.insert("recording_id", recording_id.into());
    Ok(doc.to_string())
}

/// `Op::Include`: one insertion into `text`, whose TOML is `parsed`.
fn include(text: &str, parsed: &Document<&str>, file: &str) -> Result<String, Error> {
    let span = |item: Option<Range<usize>>| item.expect("a parsed value has a span");
    let root = parsed.as_table();
    let name = Value::from(file);
    let (at, new) = if let Some(item) = root.get("include") {
        let list = (item.as_array()).ok_or_else(|| Error("`include` is not a list".into()))?;
        if list.iter().any(|v| v.as_str() == Some(file)) {
            return Ok(text.to_owned());
        }
        match list.iter().last() {
            Some(last) => (span(last.span()).end, format!(", {name}")),
            None => (span(list.span()).start + 1, name.to_string()),
        }
    } else {
        let Some(id) = root.get("recording_id").and_then(Item::as_value) else {
            return Err(Error(
                "the file has no `recording_id` for `include` to follow".into(),
            ));
        };
        let id_end = span(id.span()).end;
        let line = format!("include = [{name}]");
        match text[id_end..].find('\n') {
            Some(n) => (id_end + n + 1, line + "\n"),
            None => (text.len(), "\n".to_owned() + &line),
        }
    };
    Ok(text[..at].to_owned() + &new + &text[at..])
}

/// `Op::View`, which `op` is.
fn opens(text: &str, parsed: Document<&str>, layout: &Layout, op: &Op) -> Result<String, Error> {
    let Op::View {
        channels,
        start,
        end,
        expected,
        expected_kinds,
        hidden_decoders,
    } = op
    else {
        unreachable!("the caller has matched it")
    };
    let some = |list: &Option<Vec<String>>| (list.as_deref()).filter(|l| !l.is_empty()).map(names);
    let given: Vec<(&str, Value)> = [
        ("channels", some(channels)),
        ("start", start.as_ref().map(time)),
        ("end", end.as_ref().map(time)),
        ("expected", some(expected)),
        ("expected_kinds", some(expected_kinds)),
        ("hidden_decoders", some(hidden_decoders)),
    ]
    .into_iter()
    .filter_map(|(k, v)| Some((k, v?)))
    .collect();
    let later = |key: &str| key.starts_with("expected") || key == "hidden_decoders";
    let later = given.iter().any(|(key, _)| later(key));
    let out = view(text, parsed, layout, &given, |key| match key {
        "channels" => channels.is_some(),
        "expected" => expected.is_some(),
        "expected_kinds" => expected_kinds.is_some(),
        "hidden_decoders" => hidden_decoders.is_some(),
        key => key != "colour",
    })?;
    if later {
        at_least(&out, 4, "errors expected and decoders hidden")
    } else {
        Ok(out)
    }
}

/// `parsed`, the file `text`, with its `[view]` table's keys `given`, and without the others of them
/// that `goes` names.
fn view(
    text: &str,
    parsed: Document<&str>,
    layout: &Layout,
    given: &[(&str, Value)],
    goes: impl Fn(&str) -> bool,
) -> Result<String, Error> {
    let starts = |from: usize| {
        (layout.tables.iter().map(|&(s, _)| s))
            .find(|&s| s >= from)
            .unwrap_or(layout.end)
    };
    let (was, key) = (parsed.as_table().get("view"), "view");
    // Where the file has only tables under it, it has none of its own yet.
    let under = |t: &Table| t.is_implicit() && !t.is_dotted();
    let was = was.filter(|v| !v.as_table().is_some_and(under));
    if was.is_none() {
        if given.is_empty() {
            return Ok(text.to_owned());
        }
        let at = starts(0);
        let mut out = text[..at].to_owned();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        let mut table = Table::new();
        set(&mut table, &KEYS, given, goes);
        let blank = if out.trim().is_empty() { "" } else { "\n" };
        table.decor_mut().set_prefix(blank);
        let mut one = DocumentMut::new();
        one.insert(key, Item::Table(table));
        return Ok(out + &one.to_string() + &text[at..]);
    }
    let header =
        (was.and_then(Item::as_table)).and_then(|t| Some((header_start(t, text)?, t.span()?.end)));
    let inline = was.and_then(Item::as_value).and_then(Value::span);
    let mut doc = parsed.into_mut();
    let Some((start, header_end)) = header else {
        // Written as dotted keys, it becomes a table of its own.
        let table = doc.remove(key).expect("found above").into_table();
        let mut table = table.map_err(|_| Error("`view` is not a table".into()))?;
        table.set_dotted(false);
        table.set_implicit(false);
        set(&mut table, &KEYS, given, goes);
        if let Some(at) = inline {
            let table = Value::InlineTable(table.into_inline_table());
            return Ok(text[..at.start].to_owned() + &table.to_string() + &text[at.end..]);
        }
        if !table.is_empty() {
            table.decor_mut().set_prefix("\n");
            doc.insert(key, Item::Table(table));
        }
        return Ok(doc.to_string());
    };
    let key = doc.as_table().key(key).expect("found above").clone();
    let table = doc["view"].as_table_mut().expect("found above");
    set(table, &KEYS, given, goes);
    // A table under it stays where it stands in the file.
    table.retain(|_, item| match item {
        Item::Table(under) => under.is_dotted(),
        item => !item.is_array_of_tables(),
    });
    let region = match table.is_empty() {
        true => String::new(),
        false => rendered(text, start, header_end, &key, Item::Table(table.clone())),
    };
    Ok(text[..start].to_owned() + &region + &text[starts(start + 1)..])
}

/// `Op::Decode`: the file's `[[decode]]` tables replaced by a recipe's, or by those given.
fn decode(
    text: &str,
    parsed: &Document<&str>,
    layout: &Layout,
    given: (&Option<String>, &Option<Vec<serde_json::Value>>),
) -> Result<String, Error> {
    let tables = match given {
        (Some(r), None) => crate::annotations::recipe_edited(r),
        (None, Some(t)) => crate::annotations::recipe_json(t.clone()),
        _ => return Err(Error("decode takes a recipe or tables, one of them".into())),
    };
    let tables = tables.map_err(|p| Error(p.join("; ")))?;
    let tables = (tables.iter())
        .map(|a| (a.id.as_str(), |t: &mut Table| set_decode(t, a)))
        .collect::<Vec<_>>();
    let out = replaced(text, parsed, layout, "decode", &tables)?;
    match tables.is_empty() {
        true => Ok(out),
        false => at_least(&out, 1, "[[decode]] tables"),
    }
}

/// `Op::Persistence`: the file's `[[persistence]]` tables replaced by `tables`.
fn persistence(
    text: &str,
    parsed: &Document<&str>,
    layout: &Layout,
    tables: &[Map<String, serde_json::Value>],
) -> Result<String, Error> {
    let tables = (tables.iter())
        .map(|fields| {
            let id = fields.get("id").and_then(serde_json::Value::as_str);
            let fill = move |t: &mut Table| set_json(t, &persistence::KEYS, fields);
            Ok((id.ok_or("a persistence view has an id")?, fill))
        })
        .collect::<Result<Vec<_>, &str>>()
        .map_err(|e| Error(e.into()))?;
    let out = replaced(text, parsed, layout, "persistence", &tables)?;
    match tables.is_empty() {
        true => Ok(out),
        false => at_least(&out, 3, "[[persistence]] tables"),
    }
}

/// `Op::Overlay`: the table whose traces are on `of`, or a new one, with its `fields` set.
fn overlay(
    text: &str,
    parsed: &Document<&str>,
    layout: &Layout,
    of: Option<&[String]>,
    fields: &Map<String, serde_json::Value>,
) -> Result<String, Error> {
    let file = Tables::of(text, parsed, layout, "overlay")?;
    let was = match of {
        None => None,
        Some(of) => {
            let was = file.old.iter().position(|t| traces(t) == of);
            let none = || Error(format!("no `[[overlay]]` table has traces on {of:?}"));
            Some(was.ok_or_else(none)?)
        }
    };
    let mut table = file.table(was);
    set_json(&mut table, &overlays::KEYS, fields);
    if traces(&table).len() < 2 {
        return Ok(file.with(was.as_slice(), ""));
    }
    let out = file.with(was.as_slice(), &file.written(was, table));
    at_least(&out, 2, "[[overlay]] tables")
}

/// The channel of each trace of an `[[overlay]]` table, "" where it names none.
fn traces(table: &Table) -> Vec<&str> {
    match table.get("traces") {
        Some(Item::ArrayOfTables(a)) => (a.iter())
            .map(|t| t.get("channel").and_then(Item::as_str).unwrap_or(""))
            .collect(),
        Some(Item::Value(Value::Array(a))) => (a.iter())
            .filter_map(Value::as_inline_table)
            .map(|t| t.get("channel").and_then(Value::as_str).unwrap_or(""))
            .collect(),
        _ => Vec::new(),
    }
}

/// `Op::Role`: the table of the name `fields` give, or a new one, with its `fields` set.
fn role(
    text: &str,
    parsed: &Document<&str>,
    layout: &Layout,
    fields: &Map<String, serde_json::Value>,
) -> Result<String, Error> {
    let name = fields.get("name").and_then(serde_json::Value::as_str);
    let name = name.ok_or_else(|| Error("a role has a name".into()))?;
    let file = Tables::of(text, parsed, layout, "role")?;
    let was = file.whose("name", name);
    let mut table = file.table(was);
    set_json(&mut table, &roles::KEYS, fields);
    Ok(file.with(was.as_slice(), &file.written(was, table)))
}

/// Sets those of `keys` that `fields` give: a null takes a key out, and one not given stays.
fn set_json(table: &mut Table, keys: &[&str], fields: &Map<String, serde_json::Value>) {
    let given = |&k: &_| Some((k, toml_value(fields.get(k)?)?));
    let given: Vec<(&str, Value)> = keys.iter().filter_map(given).collect();
    set(table, keys, &given, |k| fields.contains_key(k));
}

/// The file's tables of the array `name` replaced by `tables`, each by its id and what sets its
/// fields.
fn replaced(
    text: &str,
    parsed: &Document<&str>,
    layout: &Layout,
    name: &str,
    tables: &[(&str, impl Fn(&mut Table))],
) -> Result<String, Error> {
    let file = Tables::of(text, parsed, layout, name)?;
    let mut block = String::new();
    for (id, set) in tables {
        let was = file.whose("id", id);
        let mut table = file.table(was);
        set(&mut table);
        block += &file.written(was, table);
    }
    let all: Vec<usize> = (0..file.old.len()).collect();
    Ok(file.with(&all, &block))
}

/// The file's `[[name]]` tables, by their place among them.
struct Tables<'a> {
    text: &'a str,
    layout: &'a Layout,
    name: &'a str,
    /// Each as the file has it, with where its text lies.
    old: Vec<&'a Table>,
    /// The same, to be edited.
    doc: DocumentMut,
}

impl<'a> Tables<'a> {
    fn of(
        text: &'a str,
        parsed: &'a Document<&str>,
        layout: &'a Layout,
        name: &'a str,
    ) -> Result<Self, Error> {
        let old = match parsed.as_table().get(name) {
            None => Vec::new(),
            Some(Item::ArrayOfTables(a)) => a.iter().collect(),
            Some(Item::Value(Value::Array(_))) => {
                return Err(Error(format!(
                    "`{name}` is an inline array, `{name} = [...]`; the editor edits `[[{name}]]` \
                     tables only"
                )));
            }
            Some(_) => {
                return Err(Error(format!(
                    "`{name}` is not an array of `[[{name}]]` tables, which is what the editor edits"
                )));
            }
        };
        let doc = parsed.clone().into_mut();
        Ok(Self {
            text,
            layout,
            name,
            old,
            doc,
        })
    }

    /// The first whose `key` is `value`.
    fn whose(&self, key: &str, value: &str) -> Option<usize> {
        let is = |t: &&Table| t.get(key).and_then(Item::as_str) == Some(value);
        self.old.iter().position(is)
    }

    /// Table `was` to edit, or a new one.
    fn table(&self, was: Option<usize>) -> Table {
        let Some(i) = was else {
            return Table::new();
        };
        let tables = self.doc[self.name].as_array_of_tables();
        let table = tables.and_then(|t| t.get(i));
        table.expect("`old` has as many").clone()
    }

    /// The text of `table`, which was the file's `was` before it was edited. That one is rendered
    /// again, which keeps the text of each field that doesn't change, so one that doesn't change at
    /// all reads as it did.
    fn written(&self, was: Option<usize>, mut table: Table) -> String {
        let mut array = ArrayOfTables::new();
        let Some(i) = was else {
            table.decor_mut().set_prefix("\n");
            table.decor_mut().set_suffix("");
            array.push(table);
            let mut one = DocumentMut::new();
            one.insert(self.name, Item::ArrayOfTables(array));
            return one.to_string();
        };
        array.push(table);
        let header = self.old[i].span().expect("a parsed table has a span");
        let start = texts(self.old[i], self.text, self.layout)[0].start;
        let key = self.doc.as_table().key(self.name).expect("it has tables");
        rendered(
            self.text,
            start,
            header.end,
            key,
            Item::ArrayOfTables(array),
        )
    }

    /// The file without the tables `gone`, and with `block`: where the first of them stood, else
    /// after the last table of the name, else before the first annotation.
    fn with(&self, gone: &[usize], block: &str) -> String {
        let Self { text, layout, .. } = *self;
        let lies = |t: &Table| texts(t, text, layout);
        let gone: Vec<usize> = (gone.iter())
            .flat_map(|&i| lies(self.old[i]))
            .map(|r| r.start)
            .collect();
        let after = |end: usize| (layout.tables.iter().map(|t| t.0)).find(|&s| s >= end);
        let last = self
            .old
            .last()
            .map(|t| lies(t).last().expect("its own").end);
        let at = match (gone.first(), last) {
            (Some(&first), _) => Some(first),
            (None, Some(end)) => after(end),
            (None, None) => layout.groups.first().map(|g| g.ranges[0].start),
        };
        let place = |out: &mut String| {
            if !block.is_empty() && !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(block);
        };
        let first = layout.tables.first().map_or(layout.end, |&(s, _)| s);
        let mut out = text[..first].to_owned();
        for (k, &(start, _)) in layout.tables.iter().enumerate() {
            let stop = layout.tables.get(k + 1).map_or(layout.end, |&(n, _)| n);
            if at == Some(start) {
                place(&mut out);
            }
            if !gone.contains(&start) {
                out.push_str(&text[start..stop]);
            }
        }
        if at.is_none() {
            place(&mut out);
        }
        out.push_str(&text[layout.end..]);
        out
    }
}

/// The text of table `t`: from where its header's starts, and each of its sub-tables', to where the
/// next table's starts.
fn texts(t: &Table, text: &str, layout: &Layout) -> Vec<Range<usize>> {
    let next = |start: usize| {
        (layout.tables.iter())
            .map(|&(s, _)| s)
            .find(|&s| s > start)
            .unwrap_or(layout.end)
    };
    let mut starts: Vec<usize> = header_start(t, text).into_iter().collect();
    let mut under = Vec::new();
    for (_, item) in t.iter() {
        tables_under(item, None, text, &mut under);
    }
    starts.extend(under.into_iter().map(|(s, _)| s));
    starts.into_iter().map(|s| s..next(s)).collect()
}

/// The file `text`, naming minor version `least` where it named an earlier one, as `what` needs.
fn at_least(text: &str, least: u32, what: &str) -> Result<String, Error> {
    let parsed = Document::parse(text).map_err(|e| Error(e.to_string()))?;
    let format = parsed.as_table().get("format").and_then(Item::as_value);
    let Some(Value::String(f)) = format else {
        return Err(Error(format!(
            "the file names no format, and {what} need \"{FORMAT}.{least}\""
        )));
    };
    let mut out = text.to_owned();
    match minor(f.value()) {
        Some(m) if m < least => {
            let span = f.span().expect("a parsed value has a span");
            out.replace_range(span, &format!("\"{FORMAT}.{least}\""));
        }
        Some(_) => {}
        None => {
            return Err(Error(format!(
                "the file's format is {:?}, not {FORMAT}",
                f.value()
            )));
        }
    }
    Ok(out)
}

/// A setting's value as TOML: None for a null, which TOML can't hold.
fn toml_value(v: &serde_json::Value) -> Option<Value> {
    use serde_json::Value as J;
    Some(match v {
        J::Null => return None,
        J::Bool(b) => Value::from(*b),
        J::Number(n) => match n.as_i64() {
            Some(i) => Value::from(i),
            None => Value::from(n.as_f64()?),
        },
        J::String(s) => Value::from(s.as_str()),
        J::Array(a) => Value::Array(a.iter().map(toml_value).collect::<Option<Array>>()?),
        J::Object(o) => {
            let mut t = InlineTable::new();
            for (k, v) in o {
                t.insert(k, toml_value(v)?);
            }
            Value::InlineTable(t)
        }
    })
}

/// Sets `table`'s fields to analysis `a`'s, keeping how each that doesn't change is written, each
/// entry of `inputs` and `settings` too, and removing a `label` or `settings` it doesn't give. A
/// new field goes after the fields before it in `DECODE_KEYS`.
fn set_decode(table: &mut Table, a: &Analysis) {
    let inputs: Vec<(String, Value)> = (a.inputs.iter())
        .map(|(port, i)| {
            let v = match i {
                Input::Channel(c) => Value::from(c.as_str()),
                Input::Analysis { analysis } => {
                    let mut t = InlineTable::new();
                    t.insert("analysis", analysis.as_str().into());
                    Value::InlineTable(t)
                }
            };
            (port.clone(), v)
        })
        .collect();
    let settings: Vec<(String, Value)> = (a.settings.iter())
        .filter_map(|(k, v)| Some((k.clone(), toml_value(v)?)))
        .collect();
    let rank = |k: &str| DECODE_KEYS.iter().position(|m| *m == k);
    for (mine, key) in DECODE_KEYS.into_iter().enumerate() {
        let entries = match key {
            "inputs" => Some(&inputs),
            "settings" => Some(&settings),
            _ => None,
        };
        let value: Option<Value> = match key {
            "id" => Some(a.id.as_str().into()),
            "decoder" => Some(a.decoder.as_str().into()),
            "version" => Some(i64::from(a.version).into()),
            "label" => a.label.as_deref().map(Value::from),
            _ => (entries.filter(|e| !e.is_empty() || key == "inputs")).map(|e| {
                let mut t = InlineTable::new();
                for (k, v) in e {
                    t.insert(k, v.clone());
                }
                Value::InlineTable(t)
            }),
        };
        let Some(value) = value else {
            table.remove(key);
            continue;
        };
        if let Some(item) = table.get_mut(key) {
            // A table of entries keeps the entries that don't change as written.
            if let (Some(entries), Some(like)) = (entries, item.as_table_like_mut()) {
                let given: Vec<&str> = entries.iter().map(|(k, _)| k.as_str()).collect();
                let others: Vec<String> = (like.iter())
                    .map(|(k, _)| k.to_owned())
                    .filter(|k| !given.contains(&k.as_str()))
                    .collect();
                for k in others {
                    like.remove(&k);
                }
                for (k, v) in entries {
                    match like.get_mut(k) {
                        Some(old) if same(old, v) => {}
                        Some(old) => {
                            let mut v = v.clone();
                            if let Some(was) = old.as_value() {
                                *v.decor_mut() = was.decor().clone();
                            }
                            *old = Item::Value(v);
                        }
                        None => {
                            like.insert(k, Item::Value(v.clone()));
                        }
                    }
                }
                continue;
            }
            if same(item, &value) {
                continue;
            }
            let mut value = value;
            if let Some(old) = item.as_value() {
                *value.decor_mut() = old.decor().clone();
            }
            *item = Item::Value(value);
            continue;
        }
        let at = (table.iter().enumerate())
            .filter(|(_, (k, _))| rank(k).is_some_and(|r| r < mine))
            .map(|(i, _)| i + 1)
            .last()
            .unwrap_or(0);
        let later: Vec<String> = table.iter().skip(at).map(|(k, _)| k.to_owned()).collect();
        let moved: Vec<_> = later.iter().filter_map(|k| table.remove_entry(k)).collect();
        table.insert(key, Item::Value(value));
        for (k, item) in moved {
            table.insert_formatted(&k, item);
        }
    }
}

/// Where the tables' text lies.
struct Layout {
    /// Each table with a header, by where its text starts, with the annotation it belongs to.
    tables: Vec<(usize, Option<usize>)>,
    /// Each annotation's text, in document order: its own table first.
    groups: Vec<Group>,
    /// Where the tables' text ends: the comments and blank lines after it close the file.
    end: usize,
}

struct Group {
    ranges: Vec<Range<usize>>,
    /// The `[[annotation]]` header's own span.
    header: Range<usize>,
}

impl Layout {
    fn of(doc: &Document<&str>, text: &str) -> Result<Self, Error> {
        let root = doc.as_table();
        let mut tables = Vec::new();
        let mut headers = Vec::new();
        for (key, item) in root.iter() {
            if key != "annotation" {
                tables_under(item, None, text, &mut tables);
                continue;
            }
            let array = annotation_tables(item)?;
            for (i, table) in array.iter().enumerate() {
                let start =
                    header_start(table, text).expect("an array of tables' table has a header");
                tables.push((start, Some(i)));
                headers.push(table.span().expect("a parsed table has a span"));
                for (_, item) in table.iter() {
                    tables_under(item, Some(i), text, &mut tables);
                }
            }
        }
        tables.sort_by_key(|&(start, _)| start);
        let end = doc.trailing().span().map_or(text.len(), |s| s.start);
        let mut groups: Vec<Group> = headers
            .into_iter()
            .map(|header| Group {
                ranges: Vec::new(),
                header,
            })
            .collect();
        for (k, &(start, group)) in tables.iter().enumerate() {
            let stop = tables.get(k + 1).map_or(end, |&(next, _)| next);
            if let Some(g) = group {
                groups[g].ranges.push(start..stop);
            }
        }
        Ok(Self {
            tables,
            groups,
            end,
        })
    }
}

/// Where a table's text starts, if it has a header: at the comments and blank lines above it.
fn header_start(table: &Table, text: &str) -> Option<usize> {
    let span = table.span()?;
    if table.is_dotted() || span.is_empty() || !text[span.start..].starts_with('[') {
        return None;
    }
    Some(
        table
            .decor()
            .prefix()
            .and_then(|p| p.span())
            .map_or(span.start, |p| p.start),
    )
}

fn tables_under(
    item: &Item,
    group: Option<usize>,
    text: &str,
    out: &mut Vec<(usize, Option<usize>)>,
) {
    let tables: Vec<&Table> = match item {
        Item::Table(t) => vec![t],
        Item::ArrayOfTables(a) => a.iter().collect(),
        _ => return,
    };
    for table in tables {
        if let Some(start) = header_start(table, text) {
            out.push((start, group));
        }
        for (_, item) in table.iter() {
            tables_under(item, group, text, out);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Anchor {
    Before(usize),
    After(usize),
    /// After every table, before the comments that close the file.
    End,
}

struct Splice<'a> {
    text: &'a str,
    layout: &'a Layout,
}

impl Splice<'_> {
    /// Where `at` lies in the old text.
    fn before(&self, at: Anchor) -> usize {
        let groups = &self.layout.groups;
        match at {
            Anchor::Before(g) => groups[g].ranges[0].start,
            Anchor::After(g) => groups[g].ranges.last().expect("a table").end,
            Anchor::End => self.layout.end,
        }
    }

    /// The old text without annotation `skip`, with `put` placed at its anchor.
    fn apply(&self, skip: Option<usize>, put: Option<(Anchor, String)>) -> String {
        let text = self.text;
        let tables = &self.layout.tables;
        let mut out = String::with_capacity(text.len() + 256);
        let place = |out: &mut String, at: Anchor| {
            if let Some((anchor, new)) = &put
                && *anchor == at
            {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(new);
            }
        };
        let end = self.layout.end;
        out.push_str(&text[..tables.first().map_or(end, |&(start, _)| start)]);
        for (k, &(start, group)) in tables.iter().enumerate() {
            let stop = tables.get(k + 1).map_or(end, |&(next, _)| next);
            let ranges = group.map(|g| &self.layout.groups[g].ranges);
            if let (Some(g), Some(r)) = (group, ranges)
                && r[0].start == start
            {
                place(&mut out, Anchor::Before(g));
            }
            if group.is_none() || group != skip {
                out.push_str(&text[start..stop]);
            }
            if let (Some(g), Some(r)) = (group, ranges)
                && r.last().is_some_and(|r| r.end == stop)
            {
                place(&mut out, Anchor::After(g));
            }
        }
        place(&mut out, Anchor::End);
        out.push_str(&text[end..]);
        out
    }
}

/// A new table holding `fields`, laid out as ANNOTATIONS.md's example, after a blank line if
/// `blank`.
fn new_table(fields: &Fields, blank: bool) -> String {
    let mut table = Table::new();
    for (key, value) in fields.values() {
        table.insert(key, Item::Value(value));
    }
    table.decor_mut().set_prefix(if blank { "\n" } else { "" });
    table.decor_mut().set_suffix("");
    let mut array = ArrayOfTables::new();
    array.push(table);
    let mut doc = DocumentMut::new();
    doc.insert("annotation", Item::ArrayOfTables(array));
    doc.to_string()
}

/// Sets the keys `given` in `table`, and removes those of the others of `keys` that `goes` names. A
/// value that doesn't change keeps how it is written; one that changes keeps the spacing and
/// comment around it. A new key goes after those that come before it in `keys`.
fn set(table: &mut Table, keys: &[&str], given: &[(&str, Value)], goes: impl Fn(&str) -> bool) {
    let rank = |k: &str| keys.iter().position(|m| *m == k);
    for (mine, &key) in keys.iter().enumerate() {
        let Some((_, value)) = given.iter().find(|(k, _)| *k == key) else {
            if goes(key) {
                table.remove(key);
            }
            continue;
        };
        if let Some(item) = table.get_mut(key) {
            if same(item, value) {
                continue;
            }
            let mut value = match (item.as_table_like(), value) {
                (Some(old), Value::InlineTable(new)) => Value::InlineTable(in_order(new, old)),
                (_, Value::Array(new)) if key == "traces" => Value::Array(traces_over(item, new)),
                _ => value.clone(),
            };
            // Only keys that this build doesn't know set them apart.
            if same(item, &value) {
                continue;
            }
            let was_value = match item.as_value() {
                Some(old) => {
                    *value.decor_mut() = old.decor().clone();
                    true
                }
                None => false,
            };
            *item = Item::Value(value);
            // A sub-table or dotted keys become one line: the key's spacing was the header's.
            if !was_value {
                table.key_mut(key).expect("just set").fmt();
            }
            continue;
        }
        let at = table
            .iter()
            .enumerate()
            .filter(|(_, (k, _))| rank(k).is_some_and(|r| r < mine))
            .map(|(i, _)| i + 1)
            .last()
            .unwrap_or(0);
        let later: Vec<String> = table.iter().skip(at).map(|(k, _)| k.to_owned()).collect();
        let moved: Vec<_> = later.iter().filter_map(|k| table.remove_entry(k)).collect();
        table.insert(key, Item::Value(value.clone()));
        for (k, item) in moved {
            table.insert_formatted(&k, item);
        }
    }
}

/// The traces `new` over those a table has: one that stays, by its channel and series, is written as
/// it was but for what of it changes, its comment and the keys this build doesn't know with it.
fn traces_over(old: &Item, new: &Array) -> Array {
    let (mut out, mut were) = match old {
        Item::Value(Value::Array(a)) => (a.clone(), a.iter().cloned().collect()),
        Item::ArrayOfTables(a) => {
            let inline = |t: &Table| Value::InlineTable(t.clone().into_inline_table());
            (Array::new(), a.iter().map(inline).collect::<Vec<_>>())
        }
        _ => return new.clone(),
    };
    out.clear();
    let text = |s: Option<&toml_edit::RawString>| s.and_then(|s| s.as_str()).map(str::to_owned);
    let last = were.last().map(|v| v.decor().clone()).unwrap_or_default();
    let (before, after) = (text(last.prefix()), text(last.suffix()));
    let after = after.filter(|s| !s.contains('#'));
    // One that is new goes on a line of its own where those before it have one.
    let before = before.map(|s| s[s.rfind('\n').unwrap_or(0)..].to_owned());
    let before = before.filter(|s| !s.is_empty() && !s.contains('#'));
    let on = |v: &Value| {
        let named = |k| v.as_inline_table()?.get(k)?.as_str().map(str::to_owned);
        ["channel", "series"].map(named)
    };
    for value in new {
        let was = were.iter().position(|w| on(w) == on(value));
        let mut trace = match was {
            Some(k) => were.remove(k),
            None => {
                let mut trace = value.clone();
                if let Some(before) = before.as_ref().filter(|_| !out.is_empty()) {
                    trace.decor_mut().set_prefix(before);
                }
                trace
            }
        };
        if let (Some(trace), Some(value)) = (trace.as_inline_table_mut(), value.as_inline_table()) {
            for key in persistence::TRACE_KEYS {
                match (trace.get(key), value.get(key)) {
                    (None, None) => continue,
                    (Some(was), Some(now)) if same_value(was, now) => continue,
                    (_, Some(now)) => drop(trace.insert(key, now.clone())),
                    (_, None) => drop(trace.remove(key)),
                }
                trace.fmt();
            }
        }
        if after.is_some() {
            trace.decor_mut().set_suffix("");
        }
        out.push_formatted(trace);
    }
    if let (Some(after), Some(end)) = (after, out.len().checked_sub(1)) {
        let end = out.get_mut(end).expect("the last");
        end.decor_mut().set_suffix(after);
    }
    out
}

/// `new` with the keys that `old` has too first, in its order.
fn in_order(new: &InlineTable, old: &dyn TableLike) -> InlineTable {
    let mut keys: Vec<&str> = new.iter().map(|(k, _)| k).collect();
    // Keys that `old` lacks stay in the order given, after those it has.
    keys.sort_by_key(|k| old.iter().position(|(o, _)| o == *k).unwrap_or(usize::MAX));
    keys.into_iter().map(|k| (k, new[k].clone())).collect()
}

/// Whether `old` holds the value `new`, however it is written.
fn same(old: &Item, new: &Value) -> bool {
    match (old.as_value(), new) {
        (Some(old), new) => same_value(old, new),
        // `[[persistence.traces]]`, say.
        (None, Value::Array(new)) => old.as_array_of_tables().is_some_and(|a| {
            a.len() == new.len()
                && (a.iter().zip(new.iter())).all(|(t, new)| same(&Item::Table(t.clone()), new))
        }),
        (None, Value::InlineTable(new)) => old.as_table_like().is_some_and(|t| {
            t.len() == new.len()
                && new
                    .iter()
                    .all(|(k, v)| t.get(k).is_some_and(|o| same(o, v)))
        }),
        _ => false,
    }
}

fn same_value(old: &Value, new: &Value) -> bool {
    match (old, new) {
        (Value::String(a), Value::String(b)) => a.value() == b.value(),
        (Value::Integer(a), Value::Integer(b)) => a.value() == b.value(),
        (Value::Float(a), Value::Float(b)) => a.value() == b.value(),
        // A decimal with no places comes back as a whole number.
        (Value::Float(a), Value::Integer(b)) => *a.value() == *b.value() as f64,
        (Value::Boolean(a), Value::Boolean(b)) => a.value() == b.value(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| same_value(a, b))
        }
        (Value::InlineTable(a), Value::InlineTable(b)) => {
            a.len() == b.len()
                && b.iter()
                    .all(|(k, v)| a.get(k).is_some_and(|a| same_value(a, v)))
        }
        _ => false,
    }
}
