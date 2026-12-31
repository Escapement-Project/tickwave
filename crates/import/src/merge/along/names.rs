//! What the merge calls each input's annotations, generators, decoders, persistence views and roles:
//! an earlier input's keeps its name, and a later one's of the same name takes its recording's before
//! it.

use std::collections::{BTreeMap, BTreeSet};

use escapement_tickwave_format::annotations::persistence::{Anchor, TEXT_BYTES};
use escapement_tickwave_format::annotations::roles::{NAME_BYTES, Role};
use serde_json::Value;
use toml_edit::{Item, Table, TableLike};

use super::super::trim::{put, tables, text};
use super::super::{Held, Note};
use super::cut::{named, rows};
use super::{DECODER, Map, Part, VIEW, WRITTEN};

/// The names that are taken.
#[derive(Default)]
pub struct Names {
    /// The generators' and the decoders', which no two of either share.
    sources: BTreeSet<String>,
    annotations: BTreeSet<String>,
    views: BTreeSet<String>,
    pub roles: Vec<Role>,
}

/// New names, by the input's own.
type New = BTreeMap<String, String>;

/// Those of one input's things that another's has already.
#[derive(Default)]
pub struct Renamed {
    sources: New,
    annotations: New,
    views: New,
    roles: New,
}

impl Names {
    /// Gives each of `part`'s things that shares its name with an earlier input's a name of its own,
    /// with all that names it, and says so in `notes`.
    pub fn apart(&mut self, part: &mut Part, notes: &mut Vec<Note>) {
        let stem = Stem(&part.stem);
        let generators: Vec<String> = part.programs.iter().map(|p| p.name.clone()).collect();
        let mut sources = generators.clone();
        sources.extend(ids(&mut part.hand, "decode"));
        let new = Renamed {
            sources: stem.apart(sources, &mut self.sources, usize::MAX),
            annotations: stem.apart(
                ids(&mut part.hand, "annotation"),
                &mut self.annotations,
                usize::MAX,
            ),
            views: stem.apart(
                ids(&mut part.hand, "persistence"),
                &mut self.views,
                TEXT_BYTES,
            ),
            roles: self.roles(&part.roles, &stem),
        };
        let (programs, decoders): (New, New) =
            (new.sources.clone().into_iter()).partition(|(own, _)| generators.contains(own));
        for (what, names) in [
            (Held::Generator, programs),
            (DECODER, decoders),
            (WRITTEN, new.annotations.clone()),
            (VIEW, new.views.clone()),
            (Held::Role, new.roles.clone()),
        ] {
            if !names.is_empty() {
                notes.push(Note::Renamed {
                    input: part.number,
                    what,
                    names: names.into_iter().collect(),
                });
            }
        }
        let painted = part.painted();
        for program in &mut part.programs {
            new.program(&mut program.name, &mut program.head, &mut program.lines);
        }
        new.hand(&mut part.hand, &painted);
    }

    /// The new names of those of `own` that an earlier input declares differently. Two declared alike
    /// are one role.
    fn roles(&mut self, own: &[Role], stem: &Stem<'_>) -> New {
        let mut new = New::new();
        for role in own {
            let Some(there) = self.roles.iter().find(|r| r.name == role.name) else {
                self.roles.push(role.clone());
                continue;
            };
            if there == role {
                continue;
            }
            let taken = |name: &str| self.roles.iter().chain(own).any(|r| r.name == name);
            let name = (1..).map(|n| stem.role(n, &role.name));
            let name = name.into_iter().find(|name| !taken(name));
            let name = name.expect("each number gives another name");
            new.insert(role.name.clone(), name.clone());
            self.roles.push(Role {
                name,
                ..role.clone()
            });
        }
        new
    }
}

impl Renamed {
    /// `text`, a full id, a citation or a kind of a decoder's, as it names the same thing now.
    fn cited(&self, text: &str) -> Option<String> {
        let (source, rest) = text.split_once('/')?;
        let source = self.sources.get(source)?;
        Some(format!("{source}/{rest}"))
    }

    fn program(&self, name: &mut String, head: &mut Map, lines: &mut [Map]) {
        if let Some(new) = self.sources.get(name) {
            name.clone_from(new);
        }
        if self.roles.is_empty() {
            return;
        }
        let new = |of: &Map, key: &str| {
            let own = of.get(key)?.as_str()?;
            Some((own.to_owned(), self.roles.get(own)?.clone()))
        };
        let roles = head.get_mut("role").and_then(Value::as_array_mut);
        for role in (roles.into_iter().flatten()).filter_map(Value::as_object_mut) {
            if let Some((own, name)) = new(role, "name") {
                role.entry("label").or_insert(own.into());
                role.insert("name".into(), name.into());
            }
        }
        for line in lines {
            if let Some((_, name)) = new(line, "paint") {
                line.insert("paint".into(), name.into());
            }
        }
    }

    /// In a hand-written file whose input's annotations paint with the roles `painted`.
    fn hand(&self, file: &mut Table, painted: &BTreeSet<String>) {
        tables(file, "role", |table| {
            let own = text(table, "name").unwrap_or_default().to_owned();
            if self.roles.contains_key(&own) && !table.contains_key("label") {
                put(table, "label", (&*own).into());
            }
            follow(table, "name", |name| self.roles.get(name).cloned());
            true
        });
        tables(file, "decode", |table| {
            follow(table, "id", |id| self.sources.get(id).cloned());
            let inputs = table.get_mut("inputs").and_then(Item::as_table_like_mut);
            for (_, input) in inputs.into_iter().flat_map(|inputs| inputs.iter_mut()) {
                if let Some(input) = input.as_table_like_mut() {
                    follow(input, "analysis", |id| self.sources.get(id).cloned());
                }
            }
            true
        });
        tables(file, "annotation", |table| {
            follow(table, "id", |id| self.annotations.get(id).cloned());
            follow(table, "ref", |named| self.cited(named));
            follow(table, "paint", |role| self.roles.get(role).cloned());
            true
        });
        tables(file, "persistence", |table| {
            follow(table, "id", |id| self.views.get(id).cloned());
            follow(table, "span", |span| {
                let id = span.strip_prefix('@')?;
                let new = self.annotations.get(id).cloned();
                Some(format!("@{}", new.or_else(|| self.cited(id))?))
            });
            follow(table, "anchor", |anchor| self.anchor(anchor));
            rows(table, "traces", |trace| {
                follow(trace, "anchor", |anchor| self.anchor(anchor));
                true
            });
            if let Some(paint) = table.get_mut("paint").and_then(Item::as_table_like_mut) {
                // One that only a decoder paints with keeps the decoder's own name for it.
                let new = |role: &str| self.roles.get(role).filter(|_| painted.contains(role));
                follow(paint, "role", |role| new(role).cloned());
            }
            true
        });
        if let Some(view) = file.get_mut("view").and_then(Item::as_table_like_mut) {
            let mut each = |key: &str, new: &dyn Fn(&str) -> Option<String>| {
                let list = view.get_mut(key).and_then(Item::as_array_mut);
                for entry in list.into_iter().flat_map(|list| list.iter_mut()) {
                    if let Some(new) = entry.as_str().and_then(new) {
                        let decor = entry.decor().clone();
                        *entry = new.into();
                        *entry.decor_mut() = decor;
                    }
                }
            };
            each("hidden_decoders", &|id| self.sources.get(id).cloned());
            each("expected_kinds", &|kind| self.cited(kind));
        }
    }

    fn anchor(&self, anchor: &str) -> Option<String> {
        match Anchor::parse(anchor).ok()? {
            Anchor::Decoded { .. } => self.cited(anchor),
            _ => None,
        }
    }
}

/// Puts what `new` gives for the text `key` of `table`, if anything, in its place.
fn follow(table: &mut dyn TableLike, key: &str, new: impl Fn(&str) -> Option<String>) {
    if let Some(new) = named(table, key).and_then(new) {
        put(table, key, new.into());
    }
}

/// The ids of the tables `key` of `file`.
fn ids(file: &mut Table, key: &str) -> Vec<String> {
    let mut ids = Vec::new();
    tables(file, key, |table| {
        ids.extend(text(table, "id").map(str::to_owned));
        true
    });
    ids
}

/// An input's file's name without its extension, which goes before a name that an earlier input has.
struct Stem<'a>(&'a str);

impl Stem<'_> {
    /// The new names of those of `own` that are `taken`, each of `most` bytes at most: none of them is
    /// taken, or another of `own`. All are taken then.
    fn apart(&self, own: Vec<String>, taken: &mut BTreeSet<String>, most: usize) -> New {
        // What a generator's name or an id can't hold, and what an anchor can't start with.
        let not = |c: char| matches!(c, '/' | '\\' | '#' | '@') || c.is_whitespace();
        let stem = self.0.replace(not, "_");
        let own: BTreeSet<String> = own.into_iter().collect();
        let mut new = New::new();
        for name in &own {
            if taken.contains(name) {
                let names = (1..).map(|n| spelt((&stem, '-'), n, name, most));
                let mut free = names.filter(|n| !taken.contains(n) && !own.contains(n));
                let free = free.next().expect("each number gives another name");
                taken.insert(free.clone());
                new.insert(name.clone(), free);
            }
        }
        taken.extend(own);
        new
    }

    /// The `n`th name to try for the role `name`, which holds small letters, digits and `_`.
    fn role(&self, n: usize, name: &str) -> String {
        let mut stem = String::new();
        for c in self.0.chars() {
            match c.to_ascii_lowercase() {
                c if c.is_ascii_lowercase() || c.is_ascii_digit() => stem.push(c),
                _ if !stem.ends_with('_') => stem.push('_'),
                _ => {}
            }
        }
        if !stem.starts_with(|c: char| c.is_ascii_lowercase()) {
            stem.insert(0, 'r');
        }
        spelt((stem.trim_end_matches('_'), '_'), n, name, NAME_BYTES)
    }
}

/// `<stem>-<name>`, then `<stem>-2-<name>` and so on, of `most` bytes at most: a long stem keeps half
/// of that, and the name's end goes.
fn spelt((stem, mark): (&str, char), n: usize, name: &str, most: usize) -> String {
    let mut out = cut(stem, most / 2).to_owned();
    out.push(mark);
    if n > 1 {
        out += &format!("{n}{mark}");
    }
    out += name;
    cut(&out, most).to_owned()
}

/// `text`'s first `most` bytes, less what would leave part of a character.
fn cut(text: &str, most: usize) -> &str {
    &text[..text.floor_char_boundary(most)]
}
