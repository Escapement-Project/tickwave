//! The viewers' texts, in the reader's language.
//!
//! A text stands in the code in English, in [`tr!`], and that English is what a [`Language`] has its
//! words under. One that the language lacks shows in English, and so does everything until a program
//! calls [`speak`]. The page's `web/src/tr.ts` is the same over the same files.
//!
//! ```
//! use escapement_tickwave_words::{Language, speak, tr, tr_n};
//!
//! let russian = r#"{
//!     "language": "ru",
//!     "texts": {
//!         "Read {file}": "Прочитан {file}",
//!         "{n} notes": {"one": "{n} заметка", "few": "{n} заметки", "many": "{n} заметок"}
//!     }
//! }"#;
//! speak(Some(Language::read(russian)?));
//! assert_eq!(tr!("Read {file}", file = "a.tickwave"), "Прочитан a.tickwave");
//! assert_eq!(tr_n!(3, "{n} note", "{n} notes", n = 3), "3 заметки");
//! assert_eq!(tr!("Save"), "Save");
//! # Ok::<(), String>(())
//! ```

use std::collections::HashMap;
use std::fmt::{Display, Write};
use std::sync::{PoisonError, RwLock};

use intl_pluralrules::{PluralCategory, PluralRuleType, PluralRules};
use serde::Deserialize;
use unic_langid::LanguageIdentifier;

/// A language's words for the viewers' texts, each under its English.
pub struct Language {
    texts: HashMap<String, Words>,
    plurals: PluralRules,
}

/// What a language says for a text: the same whatever it counts, or by the form its count takes.
#[derive(Deserialize)]
#[serde(untagged)]
enum Words {
    Always(String),
    ByCount(Forms),
}

/// The forms that Unicode's CLDR names, those that the language has.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Forms {
    zero: Option<String>,
    one: Option<String>,
    two: Option<String>,
    few: Option<String>,
    many: Option<String>,
    other: Option<String>,
}

impl Forms {
    fn all(&self) -> [Option<&String>; 6] {
        let Self {
            zero,
            one,
            two,
            few,
            many,
            other,
        } = self;
        [zero, one, two, few, many, other].map(Option::as_ref)
    }

    fn of(&self, category: PluralCategory) -> Option<&String> {
        let [zero, one, two, few, many, other] = self.all();
        match category {
            PluralCategory::ZERO => zero,
            PluralCategory::ONE => one,
            PluralCategory::TWO => two,
            PluralCategory::FEW => few,
            PluralCategory::MANY => many,
            PluralCategory::OTHER => other,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    language: String,
    texts: HashMap<String, Words>,
}

impl Language {
    /// Reads a language's file: JSON, with its tag as `language` and its words for each text in
    /// `texts`, by the text's English. A text that counts has an object of them, by CLDR's names of the
    /// forms. Says what is wrong with a file that isn't one, or whose words take a part that their
    /// English doesn't have.
    pub fn read(json: &str) -> Result<Self, String> {
        let File { language, texts } = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let tag = language.parse::<LanguageIdentifier>().ok();
        let plurals = tag
            .and_then(|tag| PluralRules::create(tag, PluralRuleType::CARDINAL).ok())
            .ok_or_else(|| format!("{language:?} is no language with known plurals"))?;
        for (english, words) in &texts {
            let says = match words {
                Words::Always(says) => vec![says],
                Words::ByCount(forms) => forms.all().into_iter().flatten().collect(),
            };
            for name in says.into_iter().flat_map(|says| names(says)) {
                if !names(english).any(|has| has == name) {
                    return Err(format!("{english:?} has no {{{name}}} to say"));
                }
            }
        }
        Ok(Self { texts, plurals })
    }

    fn of(&self, english: &str) -> Option<&str> {
        match self.texts.get(english)? {
            Words::Always(says) => Some(says),
            Words::ByCount(forms) => forms.other.as_deref(),
        }
    }

    fn of_count(&self, n: u64, english: &str) -> Option<&str> {
        match self.texts.get(english)? {
            Words::Always(says) => Some(says),
            Words::ByCount(forms) => {
                let form = self.plurals.select(n).ok().and_then(|c| forms.of(c));
                form.or(forms.other.as_ref()).map(String::as_str)
            }
        }
    }
}

static SPOKEN: RwLock<Option<&'static Language>> = RwLock::new(None);

/// Says every text from now on in `language`, or in English. A language is kept for as long as the
/// program runs, since what is said in it is borrowed from it.
pub fn speak(language: Option<Language>) {
    let language = language.map(|l| &*Box::leak(Box::new(l)));
    *SPOKEN.write().unwrap_or_else(PoisonError::into_inner) = language;
}

fn spoken() -> Option<&'static Language> {
    *SPOKEN.read().unwrap_or_else(PoisonError::into_inner)
}

/// The words for a text whose English is only known as the program runs, such as one that another
/// crate states or that [`tr_mark!`] marked.
pub fn of(english: &str) -> &str {
    spoken().and_then(|l| l.of(english)).unwrap_or(english)
}

/// As `of`, where one English word is used in two senses that another language tells apart, `sense`
/// says which. A language has it under both, as `sense|english`.
pub fn in_sense<'a>(sense: &str, english: &'a str) -> &'a str {
    let of = |l: &'static Language| l.of(&format!("{sense}|{english}"));
    spoken().and_then(of).unwrap_or(english)
}

/// The words for `n` of something: `one` in English where that is 1, and `other` where not, which is
/// also what a language has them under.
pub fn of_count(n: u64, one: &'static str, other: &'static str) -> &'static str {
    let said = spoken().and_then(|l| l.of_count(n, other));
    said.unwrap_or(if n == 1 { one } else { other })
}

/// What a text is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    /// Words, as they are.
    Text(&'a str),
    /// The name of a part that the program puts in, `{so}`.
    Name(&'a str),
}

/// The parts of `text` in order, for one whose names stand for more than words: a key that is drawn, or
/// a link.
pub fn parts(text: &str) -> impl Iterator<Item = Part<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let named = rest.strip_prefix('{').and_then(|r| r.split_once('}'));
        if let Some((name, after)) = named {
            rest = after;
            return Some(Part::Name(name));
        }
        // A brace that nothing closes is only a brace.
        let end = rest.char_indices().skip(1).find(|&(_, c)| c == '{');
        let (text, after) = rest.split_at(end.map_or(rest.len(), |(at, _)| at));
        rest = after;
        (!text.is_empty()).then_some(Part::Text(text))
    })
}

fn names(text: &str) -> impl Iterator<Item = &str> {
    parts(text).filter_map(|part| match part {
        Part::Name(name) => Some(name),
        Part::Text(_) => None,
    })
}

/// `text` with each of its names in braces replaced by what `with` has for it.
pub fn filled(text: &str, with: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(text.len() + 16 * with.len());
    for part in parts(text) {
        match part {
            Part::Text(text) => out.push_str(text),
            Part::Name(name) => {
                if let Some((_, value)) = with.iter().find(|(has, _)| *has == name) {
                    _ = write!(out, "{value}");
                }
            }
        }
    }
    out
}

/// Whether the names in `text` are `names`, each at least once: checked as the program is compiled.
pub const fn takes(text: &str, names: &[&str]) -> bool {
    let text = text.as_bytes();
    let (mut at, mut found) = (0, 0u64);
    while at < text.len() {
        if text[at] != b'{' {
            at += 1;
            continue;
        }
        let from = at + 1;
        while at < text.len() && text[at] != b'}' {
            at += 1;
        }
        let mut n = 0;
        while n < names.len() && !same(text, from, at, names[n].as_bytes()) {
            n += 1;
        }
        if n == names.len() {
            return false;
        }
        found |= 1 << n;
    }
    found.count_ones() as usize == names.len()
}

/// Whether `text` from `from` to `to` is `name`.
const fn same(text: &[u8], from: usize, to: usize, name: &[u8]) -> bool {
    if to - from != name.len() {
        return false;
    }
    let mut n = 0;
    while n < name.len() {
        if text[from + n] != name[n] {
            return false;
        }
        n += 1;
    }
    true
}

/// A text for the reader, by its English: `tr!("Save")`, a `&'static str`. With parts that the program
/// puts in, a `String`: `tr!("Couldn't read {file}: {why}", file = name(&path), why)`. Those are each
/// anything that `Display`s, so a figure is formatted before it goes in.
///
/// A whole sentence at a time: another language orders it otherwise.
#[macro_export]
macro_rules! tr {
    ($english:literal) => {{
        const { ::core::assert!($crate::takes($english, &[]), "a part that nothing is given for") };
        $crate::of($english)
    }};
    ($english:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => {{
        const { $crate::check!($english, $($name)+) };
        $crate::filled($crate::of($english), &[$($crate::part!($name $(= $value)?)),+])
    }};
}

/// As `tr!`, for a word or two used in more than one sense: `tr_in!("a level", "Low")`.
#[macro_export]
macro_rules! tr_in {
    ($sense:literal, $english:literal) => {{
        const {
            ::core::assert!(
                $crate::takes($english, &[]),
                "a part that nothing is given for"
            )
        };
        $crate::in_sense($sense, $english)
    }};
}

/// As `tr!`, for a text that counts, with its English for one and for any other number:
/// `tr_n!(notes, "{n} note", "{n} notes", n = grouped(notes))`.
#[macro_export]
macro_rules! tr_n {
    ($n:expr, $one:literal, $other:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => {{
        const { $crate::check!($other, $($name)+) };
        $crate::filled(
            $crate::of_count($n as u64, $one, $other),
            &[$($crate::part!($name $(= $value)?)),+],
        )
    }};
}

/// Marks English that is said later, by `of`, as a constant's or a table's: it is as it stands.
#[macro_export]
macro_rules! tr_mark {
    ($english:literal) => {
        $english
    };
}

/// The parts of a text whose names stand for more than words (`parts`).
#[macro_export]
macro_rules! tr_parts {
    ($english:literal) => {
        $crate::parts($crate::of($english))
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! check {
    ($english:literal, $($name:ident)+) => {
        ::core::assert!(
            $crate::takes($english, &[$(::core::stringify!($name)),+]),
            "the parts given aren't the text's"
        )
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! part {
    ($name:ident) => {
        (
            ::core::stringify!($name),
            &$name as &dyn ::core::fmt::Display,
        )
    };
    ($name:ident = $value:expr) => {
        (
            ::core::stringify!($name),
            &$value as &dyn ::core::fmt::Display,
        )
    };
}
