//! A note of the file as a reader has it in the form on its card (`shelf::NoteForm`), and back:
//! what they left alone the file says as it did.

use std::ops::Range;

use escapement_tickwave_egui::shelf::{Named, Written};
use escapement_tickwave_egui::view::format::annotations::{Colour, Role};
use escapement_tickwave_egui::view::time::{parse_time, to_ticks};
use escapement_tickwave_egui::{Aliased, Look};
use escapement_tickwave_format::annotations::{Annotation, Citation, Time};
use escapement_tickwave_format::edit::{Fields, MeasureField};
use icu_normalizer::DecomposingNormalizerBorrowed;
use serde_json::{Map, Value, json};

use super::Document;
use crate::carry;

/// How long an id made from a note's words gets, and how long a role's name can be.
const LONG: usize = 40;
const NAME: usize = 32;

/// The words of `text` in lower case, of letters and digits that every file and address takes, `by`
/// between them.
fn plain(text: &str, by: char) -> String {
    let text = text.to_lowercase();
    let text = DecomposingNormalizerBorrowed::new_nfkd().normalize(&text);
    let mut plain = String::new();
    for c in text
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
    {
        match c {
            'a'..='z' | '0'..='9' => plain.push(c),
            _ if plain.is_empty() || plain.ends_with(by) => {}
            _ => plain.push(by),
        }
    }
    plain.truncate(plain.trim_end_matches(by).len());
    plain
}

/// The first of `first`, and it as `numbered` from 2 on, that isn't `taken`.
fn free(first: &str, numbered: impl Fn(u32) -> String, taken: impl Fn(&str) -> bool) -> String {
    let mut all = std::iter::once(first.to_owned()).chain((2..).map(numbered));
    all.find(|one| !taken(one)).expect("one of them is free")
}

/// An id made from a note's `words`, unlike every one that is `taken`: the page's rule.
pub fn id_from(words: &str, taken: impl Fn(&str) -> bool) -> String {
    let words = plain(words, '-');
    let id = match cut(&words, LONG, '-') {
        "" => "annotation",
        id => id,
    };
    free(id, |n| format!("{id}-{n}"), taken)
}

/// The name of a role that is called `label`, unlike every one that is `taken`: the page's rule.
pub fn role_name(label: &str, taken: impl Fn(&str) -> bool) -> String {
    let said = plain(label, '_');
    let named = match said.chars().next() {
        Some('a'..='z') => said,
        Some(_) => format!("role_{said}"),
        None => "role".to_owned(),
    };
    let name = cut(&named, NAME, '_');
    let numbered = |n: u32| {
        let n = format!("_{n}");
        format!("{}{n}", cut(name, NAME - n.len(), '_'))
    };
    free(name, numbered, taken)
}

/// The first `long` letters of `plain`, less a `by` they would end in.
fn cut(plain: &str, long: usize, by: char) -> &str {
    plain[..plain.len().min(long)].trim_end_matches(by)
}

/// The fields of the `[[role]]` table that declares `role`.
pub(super) fn declares(role: &Role) -> Map<String, Value> {
    let mut fields = Map::new();
    let mut set = |key: &str, to: Value| fields.insert(key.to_owned(), to);
    set("name", json!(role.name));
    if role.label != role.name {
        set("label", json!(role.label));
    }
    if let Some(Colour { day, night }) = &role.colour {
        set("colour", json!([day, night]));
    }
    if let Some(dash) = &role.dash {
        // As the page writes them.
        let plain = |&d: &f64| match d.fract() == 0.0 {
            true => json!(d as i64),
            false => json!(d),
        };
        set("dash", dash.iter().map(plain).collect());
    }
    fields
}

/// What `own` says, or where it says nothing, what `theirs` does: a field given as "" stays so.
fn taken(own: Option<&String>, theirs: Option<&String>) -> String {
    let own = own.filter(|own| own.is_empty());
    own.or(theirs).cloned().unwrap_or_default()
}

/// `now` as a field, none where it is empty; or as the file has it, `kept`, where that is what the
/// form had first, `was`.
fn said<T, F>(now: T, was: Option<T>, kept: Option<F>, new: fn(T) -> F) -> Option<F>
where
    T: Default + PartialEq,
{
    match was {
        Some(was) if was == now => kept,
        _ if now == T::default() => None,
        _ => Some(new(now)),
    }
}

impl Document {
    /// Annotation `a` of a generator's for a note to name.
    pub fn naming(&self, a: &Annotation) -> Named {
        let moved = self.moved(&a.channels);
        let words = |of: &Option<String>| of.clone().unwrap_or_default();
        Named {
            names: a.id.clone(),
            start: a.start.saturating_add(moved),
            end: a.end.map(|end| end.saturating_add(moved)),
            channels: a.channels.clone(),
            label: words(&a.label),
            kind: words(&a.kind),
            text: words(&a.text),
            measures: false,
        }
    }

    /// Note `f` of the file as the form has it, and what it names: a decoded item as the decode
    /// has the two together, in `item`. One that doesn't say where it lies lies `over`.
    pub fn written(
        &self,
        f: &Fields,
        item: Option<&Aliased>,
        over: Range<i64>,
    ) -> (Written, Option<Named>) {
        let named = f.target.as_deref().map(|of| match self.generated(of) {
            Some(a) => {
                let mut theirs = a.clone();
                if let Some(own) = &f.channels {
                    theirs.channels.clone_from(own);
                }
                Named {
                    label: taken(f.label.as_ref(), a.label.as_ref()),
                    kind: taken(f.kind.as_ref(), a.kind.as_ref()),
                    text: taken(f.text.as_ref(), a.text.as_ref()),
                    ..self.naming(&theirs)
                }
            }
            None => item_named(of, f, item, over.clone()),
        });
        let own = || {
            let on = f.channels.as_deref().unwrap_or_default();
            let tick = |t: &Option<Time>| self.tick(t.as_ref()?, on);
            match tick(&f.start) {
                Some(start) => (start, tick(&f.end)),
                None => (over.start, Some(over.end)),
            }
        };
        let (start, end) = named.as_ref().map_or_else(own, |n| (n.start, n.end));
        let on = named.as_ref().map(|n| n.channels.clone());
        let words = |of: &Option<String>| of.clone().unwrap_or_default();
        let note = Written {
            id: words(&f.id),
            start,
            end,
            channels: on.unwrap_or_else(|| f.channels.clone().unwrap_or_default()),
            label: words(&f.label),
            kind: words(&f.kind),
            text: words(&f.text),
            paint: f.paint.clone().filter(|p| !p.is_empty()),
            measure: (f.measure.clone()).map(|m| (m.channel, m.what)),
            values: f.values.clone().unwrap_or_default(),
            names: f.target.clone(),
            role: None,
        };
        (note, named)
    }

    /// `now` as the file is to have it, under `id`: a new note, or one that the form had as the
    /// first of `was` and the file as the second.
    pub fn filed(&self, now: &Written, id: String, was: Option<(&Written, &Fields)>) -> Fields {
        let (had, of) = was.unzip();
        let of = of.cloned().unwrap_or_default();
        let own = now.names.is_none();
        let alike = had.is_some_and(|had| had.names == now.names);
        let on = had.filter(|_| alike).map(|had| had.channels.clone());
        let time = |tick: i64, was: &Option<Time>| {
            let kept = was
                .clone()
                .filter(|t| self.tick(t, &now.channels) == Some(tick));
            kept.unwrap_or_else(|| {
                let tick = tick.saturating_sub(self.moved(&now.channels));
                carry::time_value(tick, self.header.timebase)
            })
        };
        let had = had.cloned();
        let was = |of: fn(Written) -> String| had.clone().map(of);
        let words = |s: String| s;
        let measure = |m: Option<(String, String)>| {
            let (channel, what) = m.unwrap_or_default();
            MeasureField { channel, what }
        };
        Fields {
            id: Some(id),
            start: own.then(|| time(now.start, &of.start)),
            end: now.end.filter(|_| own).map(|end| time(end, &of.end)),
            channels: said(now.channels.clone(), on, of.channels, |on| on).filter(|_| own || alike),
            label: said(now.label.clone(), was(|w| w.label), of.label, words),
            kind: said(now.kind.clone(), was(|w| w.kind), of.kind, words),
            text: said(now.text.clone(), was(|w| w.text), of.text, words),
            paint: said(
                now.paint.clone(),
                had.clone().map(|w| w.paint),
                of.paint,
                Option::unwrap_or_default,
            ),
            measure: said(
                now.measure.clone(),
                had.clone().map(|w| w.measure),
                of.measure,
                measure,
            ),
            values: said(now.values.clone(), had.map(|w| w.values), of.values, |v| v),
            target: now.names.clone(),
        }
    }

    /// Where a note on the channels `on` that says `time` is drawn.
    fn tick(&self, time: &Time, on: &[String]) -> Option<i64> {
        let tick = match time {
            Time::Ticks(tick) => *tick,
            Time::Text(text) => to_ticks(&parse_time(text)?, self.header.timebase)?,
        };
        Some(tick.saturating_add(self.moved(on)))
    }
}

/// The decoded item `names` for note `f` that names it, the two together in `both` where the
/// decode has found it, else `over`.
fn item_named(names: &str, f: &Fields, both: Option<&Aliased>, over: Range<i64>) -> Named {
    let mut named = Named {
        names: names.to_owned(),
        start: over.start,
        end: Some(over.end),
        measures: true,
        ..Named::default()
    };
    let Some(both) = both else {
        return named;
    };
    let a = &both.annotation;
    (named.start, named.end) = (a.start, a.end);
    named.channels.clone_from(&a.channels);
    let own = f.label.as_deref().filter(|own| !own.is_empty());
    let label = a.label.as_deref().unwrap_or_default();
    // The decode puts a note's own words before the item's.
    let theirs = match own {
        Some(own) => (label.strip_prefix(own)).and_then(|rest| rest.strip_prefix(": ")),
        None => (both.look == Look::Current).then_some(label),
    };
    named.label = theirs.unwrap_or_default().to_owned();
    if f.kind.is_none() {
        let kind = Citation::parse(names).map_or("", |c| c.kind);
        named.kind = kind.to_owned();
    }
    named
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{id_from, role_name};

    #[test]
    fn an_id_comes_from_the_words_as_on_the_page() {
        fn from(words: &str, taken: &[&str]) -> String {
            id_from(words, |id| taken.contains(&id))
        }
        let words = "The 12-cycle period before read data";
        assert_eq!(from(words, &[]), "the-12-cycle-period-before-read-data");
        assert_eq!(from("Café: ACK/NAK", &[]), "cafe-ack-nak");
        assert_eq!(from("misread", &["misread", "misread-2"]), "misread-3");
        assert_eq!(from("  ", &[]), "annotation");
        assert_eq!(from(&"x".repeat(60), &[]).len(), 40);
        // Cut after a word, it doesn't end in the dash.
        let word = "x".repeat(39);
        assert_eq!(from(&format!("{word} y"), &[]), word);
    }

    #[test]
    fn a_roles_name_is_the_shared_tables() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/new-role.json"
        );
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for row in table["names"].as_array().unwrap() {
            let taken = row["taken"].as_array().unwrap();
            let name = role_name(row["label"].as_str().unwrap(), |name| {
                taken.iter().any(|t| t == name)
            });
            assert_eq!(name, row["expect"], "{}", row["label"]);
        }
    }
}
