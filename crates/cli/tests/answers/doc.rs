//! ANSWERS.md as the test reads it: its tables of keys, and what of them the answers had. "How to read
//! the tables" there says what a type means.
//!
//! Where a heading has several tables, the first has the keys that every such object has. Each of the
//! rest begins with a key of one value, and has the keys of the objects with that value.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

/// What a type says a value is.
#[derive(Debug)]
enum Kind {
    String,
    Boolean,
    /// An integer or a tick.
    Whole,
    Number,
    Length,
    Span,
    /// A level or a value.
    Reading,
    /// Its keys are in the same table, after its own and a dot.
    Object,
    /// Its keys are in the tables under the heading with this id.
    Of(String),
    OneOf(Vec<Value>),
    /// With so many entries, where the type says.
    List(Option<usize>, Box<Type>),
    Pair(Box<Type>),
}

#[derive(Debug)]
struct Type {
    kind: Kind,
    null: bool,
    missing: bool,
}

#[derive(Debug)]
struct Row {
    /// As it's written, such as `bursts.kinds[].count`.
    key: String,
    line: usize,
    of: Type,
}

type Table = Vec<Row>;

/// What the answers had where a type is. `Type`s in a row are counted from the outermost.
#[derive(Debug, Default)]
struct Seen {
    any: bool,
    null: bool,
    missing: bool,
    fraction: bool,
    values: Vec<Value>,
}

pub struct Doc {
    /// The tables under each heading, by the heading's id.
    tables: BTreeMap<String, Vec<Table>>,
}

/// What `Doc` and the answers disagree on, and what of `Doc` they had.
pub struct Held<'a> {
    doc: &'a Doc,
    /// By a row's line, and which of its types.
    seen: HashMap<(usize, usize), Seen>,
    /// Each with the first command that shows it.
    wrong: BTreeMap<(usize, String), String>,
}

/// A heading's id, as GitHub and the site make it.
fn id(heading: &str) -> String {
    let kept = |c: &char| c.is_alphanumeric() || matches!(c, ' ' | '-');
    let kept: String = heading.to_lowercase().chars().filter(kept).collect();
    kept.replace(' ', "-")
}

impl Type {
    fn read(text: &str) -> Option<Self> {
        for (end, null, missing) in [
            (", null or missing", true, true),
            (", or missing", false, true),
            (" or missing", false, true),
            (", or null", true, false),
            (" or null", true, false),
        ] {
            if let Some(kind) = text.strip_suffix(end) {
                let kind = Self::read(kind)?.kind;
                return Some(Self {
                    kind,
                    null,
                    missing,
                });
            }
        }
        if let Some(within) = text.strip_prefix('(') {
            return Self::read(within.strip_suffix(')')?);
        }
        Some(Self {
            kind: Kind::read(text)?,
            null: false,
            missing: false,
        })
    }

    /// The types within it, from itself on.
    fn all(&self) -> impl Iterator<Item = &Self> {
        std::iter::successors(Some(self), |t| match &t.kind {
            Kind::List(_, of) | Kind::Pair(of) => Some(of),
            _ => None,
        })
    }
}

impl Kind {
    fn read(text: &str) -> Option<Self> {
        let of = |text| Some(Box::new(Type::read(text)?));
        if let Some(entry) = text.strip_prefix("list of 2 ") {
            return Some(Self::List(Some(2), of(entry)?));
        }
        if let Some(entry) = text.strip_prefix("list of ") {
            return Some(Self::List(None, of(entry)?));
        }
        if let Some(each) = text.strip_prefix("pair of ") {
            return Some(Self::Pair(of(each)?));
        }
        if let Some((_, heading)) = text.split_once("](#") {
            return Some(Self::Of(heading.strip_suffix(')')?.into()));
        }
        if text.starts_with('`') {
            let values = text.split('`').skip(1).step_by(2);
            let values = values.map(|v| serde_json::from_str(v).ok());
            return Some(Self::OneOf(values.collect::<Option<_>>()?));
        }
        Some(match text.strip_suffix('s').unwrap_or(text) {
            "string" => Self::String,
            "boolean" => Self::Boolean,
            "integer" | "tick" => Self::Whole,
            "number" => Self::Number,
            "length" => Self::Length,
            "span" => Self::Span,
            "reading" => Self::Reading,
            "object" => Self::Object,
            _ => return None,
        })
    }
}

impl Row {
    fn read(line: usize, text: &str) -> Option<Self> {
        let text = text.strip_prefix("| ")?.strip_suffix(" |")?;
        let [key, of, says] = text.split(" | ").collect::<Vec<_>>()[..] else {
            return None;
        };
        let key = key.strip_prefix('`')?.strip_suffix('`')?.to_owned();
        let of = Type::read(of).filter(|_| !says.is_empty())?;
        Some(Self { key, line, of })
    }

    /// Its key in the object whose keys follow `within`, where it's a key of that.
    fn key_in(&self, within: &str) -> Option<&str> {
        let key = self.key.strip_prefix(within)?;
        (!key.contains(['.', '['])).then_some(key)
    }
}

impl Doc {
    pub fn read(text: &str) -> Self {
        let mut tables: BTreeMap<String, Vec<Table>> = BTreeMap::new();
        let mut heading = String::new();
        let mut lines = (1..).zip(text.lines());
        while let Some((_, line)) = lines.next() {
            if line.starts_with('#') {
                heading = id(line.trim_start_matches('#').trim());
            }
            if line != "| Key | Type | What it says |" {
                continue;
            }
            let rows = lines.by_ref().skip(1).take_while(|l| !l.1.is_empty());
            let read = |(n, l): (usize, &str)| {
                Row::read(n, l).unwrap_or_else(|| panic!("ANSWERS.md:{n}: can't be read: {l}"))
            };
            (tables.entry(heading.clone()).or_default()).push(rows.map(read).collect());
        }
        Self { tables }
    }

    /// Table `n` under the heading `id`.
    fn table(&self, id: &str, n: usize) -> &Table {
        let table = self.tables.get(id).and_then(|t| t.get(n));
        table.unwrap_or_else(|| panic!("ANSWERS.md has no table {n} under #{id}"))
    }

    /// The tables that have the keys of `value`, which is what the heading `id` is about.
    fn tables_of(&self, id: &str, value: &Value) -> Vec<&Table> {
        let which = |t: &&Table| match &t[0].of.kind {
            Kind::OneOf(values) => values.len() == 1 && values[0] == value[&t[0].key],
            _ => false,
        };
        let rest = self.tables.get(id).into_iter().flatten().skip(1);
        let rest = rest.filter(which);
        std::iter::once(self.table(id, 0)).chain(rest).collect()
    }

    pub fn held(&self) -> Held<'_> {
        Held {
            doc: self,
            seen: HashMap::new(),
            wrong: BTreeMap::new(),
        }
    }
}

impl<'a> Held<'a> {
    fn is_wrong(&mut self, row: &Row, what: &str, asked: &str) {
        let what = format!("`{}` {what}", row.key);
        (self.wrong.entry((row.line, what))).or_insert_with(|| asked.into());
    }

    /// Holds `value`, which `asked` gave, to tables of the document, each by its heading and its number.
    pub fn answer(&mut self, tables: &[(&str, usize)], value: &Value, asked: &str) {
        let tables: Vec<&Table> = tables.iter().map(|t| self.doc.table(t.0, t.1)).collect();
        self.object(&tables, "", value, asked);
    }

    /// Holds the keys of `value` to those that `tables` have after `within`.
    fn object(&mut self, tables: &[&'a Table], within: &str, value: &Value, asked: &str) {
        let rows = |key: &str| -> Vec<&'a Row> {
            let rows = tables.iter().flat_map(|t| t.iter());
            let is = |r: &&Row| r.key_in(within).is_some_and(|k| k == key || k == "<name>");
            rows.filter(is).collect()
        };
        let object = value
            .as_object()
            .unwrap_or_else(|| panic!("{asked}: {value}"));
        for (key, value) in object {
            let found = rows(key);
            if found.is_empty() {
                let (first, what) = (tables[tables.len() - 1][0].line, format!("{within}{key}"));
                let what = format!("a key that isn't in the table here: `{what}`");
                (self.wrong.entry((first, what))).or_insert_with(|| asked.into());
            }
            for row in found {
                self.value(row, 0, &row.of, value, asked);
                // What's in an object is in the table with it.
                let entries = match (row.of.all().last().map(|t| &t.kind), value) {
                    (Some(Kind::Object), Value::Array(of)) => {
                        of.iter().map(|v| ("[].", v)).collect()
                    }
                    (Some(Kind::Object), Value::Object(_)) => vec![(".", value)],
                    _ => Vec::new(),
                };
                for (dot, value) in entries {
                    self.object(tables, &format!("{}{dot}", row.key), value, asked);
                }
            }
        }
        for row in tables.iter().flat_map(|t| t.iter()) {
            let Some(key) = row.key_in(within).filter(|k| *k != "<name>") else {
                continue;
            };
            if !object.contains_key(key) {
                self.seen.entry((row.line, 0)).or_default().missing = true;
                if !row.of.missing {
                    self.is_wrong(row, "is missing", asked);
                }
            }
        }
    }

    /// Holds `value` to `of`, type `n` of `row`.
    fn value(&mut self, row: &'a Row, n: usize, of: &'a Type, value: &Value, asked: &str) {
        let seen = self.seen.entry((row.line, n)).or_default();
        if value.is_null() {
            seen.null = true;
            if !of.null {
                self.is_wrong(row, "is null", asked);
            }
            return;
        }
        seen.any = true;
        let entries = |count: Option<usize>| {
            let list = value.as_array();
            list.filter(|l| count.is_none_or(|n| l.len() == n))
        };
        let fits = match &of.kind {
            Kind::String => value.is_string(),
            Kind::Boolean => value.is_boolean(),
            Kind::Whole => value.is_i64(),
            Kind::Number => value.is_f64(),
            Kind::Length => {
                seen.fraction |= value.is_f64();
                value.is_number()
            }
            Kind::Span => entries(Some(2)).is_some_and(|l| l.iter().all(Value::is_i64)),
            Kind::Reading => {
                // One of each, whichever they are.
                let one = Value::from(value.is_boolean());
                if !seen.values.contains(&one) {
                    seen.values.push(one);
                }
                value.is_boolean() || value.is_f64()
            }
            Kind::Object => value.is_object(),
            Kind::OneOf(values) => {
                if !seen.values.contains(value) {
                    seen.values.push(value.clone());
                }
                values.contains(value)
            }
            Kind::Of(id) => {
                let is = value.is_object();
                if is {
                    self.object(&self.doc.tables_of(id, value), "", value, asked);
                }
                is
            }
            Kind::List(count, of) => {
                let list = entries(*count);
                for entry in list.into_iter().flatten() {
                    self.value(row, n + 1, of, entry, asked);
                }
                list.is_some()
            }
            Kind::Pair(of) => {
                let both = ["recording", "against"].map(|k| value.get(k));
                for each in both.into_iter().flatten() {
                    self.value(row, n + 1, of, each, asked);
                }
                value.as_object().is_some_and(|o| o.len() == 2) && both.iter().all(Option::is_some)
            }
        };
        if !fits {
            let short: String = value.to_string().chars().take(60).collect();
            self.is_wrong(row, &format!("isn't what its type says: {short}"), asked);
        }
    }

    /// What is wrong, a line each, now that all the answers are held: what they have that the document
    /// doesn't say, and what it says that none of them has.
    pub fn wrong(mut self) -> Vec<String> {
        for row in self.doc.tables.values().flatten().flatten() {
            for (n, of) in row.of.all().enumerate() {
                let seen = self.seen.remove(&(row.line, n)).unwrap_or_default();
                if !seen.any {
                    let what = if n == 0 {
                        "is in no answer"
                    } else {
                        "is always empty"
                    };
                    self.is_wrong(row, what, "any command");
                    break;
                }
                let mut never = Vec::new();
                if of.null && !seen.null {
                    never.push("null".to_owned());
                }
                if of.missing && !seen.missing {
                    never.push("missing".to_owned());
                }
                if matches!(of.kind, Kind::Length) && !seen.fraction {
                    never.push("a fraction".to_owned());
                }
                if matches!(of.kind, Kind::Reading) && seen.values.len() < 2 {
                    never.push("both a level and a value".to_owned());
                }
                if let Kind::OneOf(values) = &of.kind {
                    let values = values.iter().filter(|v| !seen.values.contains(v));
                    never.extend(values.map(Value::to_string));
                }
                for never in never {
                    self.is_wrong(row, &format!("is never {never}"), "any command");
                }
            }
        }
        let wrong = self.wrong.into_iter();
        wrong
            .map(|((line, what), asked)| format!("ANSWERS.md:{line}: {what} ({asked})"))
            .collect()
    }
}
