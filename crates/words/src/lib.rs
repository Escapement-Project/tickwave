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

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::{Display, Write};
use std::sync::{PoisonError, RwLock};

use intl_pluralrules::{PluralCategory, PluralRuleType, PluralRules};
use serde_json::Value;
use unic_langid::LanguageIdentifier;

/// A language's words for the viewers' texts, each under its English.
pub struct Language {
    texts: HashMap<String, Words>,
    plurals: PluralRules,
}

/// What a language says for a text: the same whatever it counts, or by the form its count takes.
enum Words {
    Always(String),
    ByCount(Vec<(PluralCategory, String)>),
}

impl Words {
    fn of(&self, form: PluralCategory) -> Option<&str> {
        let forms = match self {
            Self::Always(says) => return Some(says),
            Self::ByCount(forms) => forms,
        };
        let has = |form| forms.iter().find(|(is, _)| *is == form);
        let (_, says) = has(form).or_else(|| has(PluralCategory::OTHER))?;
        Some(says)
    }
}

/// The form that CLDR calls `name`.
fn form(name: &str) -> Option<PluralCategory> {
    Some(match name {
        "zero" => PluralCategory::ZERO,
        "one" => PluralCategory::ONE,
        "two" => PluralCategory::TWO,
        "few" => PluralCategory::FEW,
        "many" => PluralCategory::MANY,
        "other" => PluralCategory::OTHER,
        _ => return None,
    })
}

/// The plurals of the language of `tag`, by its first part alone, which tells all apart but Portugal's
/// Portuguese from Brazil's: reading a whole tag takes 25 KB of the page's WASM.
fn plurals(tag: &str) -> Option<PluralRules> {
    let mut language = LanguageIdentifier::default();
    language.language = tag.split('-').next()?.parse().ok()?;
    PluralRules::create(language, PluralRuleType::CARDINAL).ok()
}

impl Language {
    /// Reads a language's file: JSON, with its tag as `language` and its words for each text in
    /// `texts`, by the text's English. A text that counts has an object of them, by CLDR's names of the
    /// forms, which can leave out a part. A blank is a text still to be filled in. Says what is wrong with
    /// a file that isn't one, or whose words have other parts than their English.
    pub fn read(json: &str) -> Result<Self, String> {
        let file: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let (Some(tag), Some(all)) = (file["language"].as_str(), file["texts"].as_object()) else {
            return Err("it has no `language` or no `texts`".into());
        };
        let plurals =
            plurals(tag).ok_or_else(|| format!("{tag:?} is no language with known plurals"))?;
        let mut texts = HashMap::with_capacity(all.len());
        for (english, words) in all {
            let says = |says: &Value| {
                let says = says.as_str();
                let says =
                    says.ok_or_else(|| format!("{english:?} has something else than words"))?;
                match names(says).find(|name| !names(english).any(|has| has == *name)) {
                    Some(name) => Err(format!("{english:?} has no {{{name}}} to say")),
                    None => Ok(says.to_owned()),
                }
            };
            let words = match words.as_object() {
                None if words == "" => continue,
                None => {
                    let words = says(words)?;
                    if let Some(name) = names(english).find(|n| !names(&words).any(|has| has == *n))
                    {
                        return Err(format!("{english:?} is said without its {{{name}}}"));
                    }
                    Words::Always(words)
                }
                Some(forms) => {
                    let forms = forms.iter().filter(|(_, words)| *words != "");
                    let forms = forms.map(|(name, words)| {
                        let form = form(name);
                        let form =
                            form.ok_or_else(|| format!("{english:?} has no form {name:?}"))?;
                        Ok((form, says(words)?))
                    });
                    Words::ByCount(forms.collect::<Result<_, String>>()?)
                }
            };
            texts.insert(english.clone(), words);
        }
        Ok(Self { texts, plurals })
    }

    fn of(&self, english: &str) -> Option<&str> {
        self.texts.get(english)?.of(PluralCategory::OTHER)
    }

    fn of_count(&self, n: u64, english: &str) -> Option<&str> {
        let form = self.plurals.select(n).unwrap_or(PluralCategory::OTHER);
        self.texts.get(english)?.of(form)
    }
}

static SPOKEN: RwLock<Option<&'static Language>> = RwLock::new(None);

/// Says every text from now on in `language`, or in English. A language is kept for as long as the
/// program runs, since what is said in it is borrowed from it.
pub fn speak(language: Option<Language>) {
    let language = language.map(|l| &*Box::leak(Box::new(l)));
    *SPOKEN.write().unwrap_or_else(PoisonError::into_inner) = language;
}

thread_local! {
    static IN_ENGLISH: Cell<bool> = const { Cell::new(false) };
}

/// Has all that `f` says on this thread be in English: for what goes into a file, which others read.
pub fn in_english<T>(f: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            IN_ENGLISH.set(self.0);
        }
    }
    let _back = Back(IN_ENGLISH.replace(true));
    f()
}

fn spoken() -> Option<&'static Language> {
    match IN_ENGLISH.get() {
        true => None,
        false => *SPOKEN.read().unwrap_or_else(PoisonError::into_inner),
    }
}

/// English that [`tr_mark!`] marked and [`of`] has yet to say. It's no text for the screen, so that one
/// that nothing says doesn't build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Marked(&'static str);

impl Marked {
    #[doc(hidden)]
    pub const fn new(english: &'static str) -> Self {
        Self(english)
    }

    /// As it stands in the code, for what isn't said to the reader.
    pub const fn english(self) -> &'static str {
        self.0
    }
}

/// What [`of`] says.
pub trait English<'a> {
    fn english(self) -> &'a str;
}

impl<'a> English<'a> for &'a str {
    fn english(self) -> &'a str {
        self
    }
}

impl English<'static> for Marked {
    fn english(self) -> &'static str {
        self.0
    }
}

/// The words for a text whose English is only known as the program runs, such as one that another
/// crate states or that [`tr_mark!`] marked.
pub fn of<'a>(english: impl English<'a>) -> &'a str {
    let english = english.english();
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

/// Every word `of_count` may give for `one` and `other`, for a view that keeps the widest's room.
pub fn count_forms(one: &'static str, other: &'static str) -> Vec<&'static str> {
    match spoken().and_then(|l| l.texts.get(other)) {
        Some(Words::Always(says)) => vec![says.as_str()],
        Some(Words::ByCount(forms)) => forms.iter().map(|(_, says)| says.as_str()).collect(),
        None => vec![one, other],
    }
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

/// What `parts` say before the part `name` and after it, each other one as `with` has it: for a figure
/// that is drawn in a look of its own.
pub fn either_side<'a>(
    parts: impl Iterator<Item = Part<'a>>,
    name: &str,
    with: &[(&str, &dyn Display)],
) -> (String, String) {
    let (mut before, mut after) = (String::new(), None::<String>);
    for part in parts {
        let to = after.as_mut().unwrap_or(&mut before);
        match part {
            Part::Text(text) => to.push_str(text),
            Part::Name(has) if has == name => {
                after.get_or_insert_default();
            }
            Part::Name(has) => {
                if let Some((_, value)) = with.iter().find(|(name, _)| *name == has) {
                    _ = write!(to, "{value}");
                }
            }
        }
    }
    (before, after.unwrap_or_default())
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
/// `tr_n!(notes, "{n} note", "{n} notes", n = grouped(notes))`. Once where English has it the same for
/// both, `tr_n!(rows, "{n} hidden", n = rows)`. Without parts, a `&'static str`, for a noun whose figure
/// stands apart: `tr_n!(notes, "note", "notes")`.
#[macro_export]
macro_rules! tr_n {
    ($n:expr, $one:literal, $other:literal $(,)?) => {{
        const {
            ::core::assert!(
                $crate::takes($one, &[]) && $crate::takes($other, &[]),
                "a part that nothing is given for"
            )
        };
        $crate::of_count($n as u64, $one, $other)
    }};
    ($n:expr, $both:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => {
        $crate::tr_n!($n, $both, $both, $($name $(= $value)?),+)
    };
    ($n:expr, $one:literal, $other:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => {{
        const { $crate::check!($other, $($name)+) };
        $crate::filled(
            $crate::of_count($n as u64, $one, $other),
            &[$($crate::part!($name $(= $value)?)),+],
        )
    }};
}

/// Marks English that is said later, by `of`, as a constant's or a table's: a [`Marked`].
#[macro_export]
macro_rules! tr_mark {
    ($english:literal) => {
        $crate::Marked::new($english)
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
