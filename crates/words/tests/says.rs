//! What is said in a language, in one test: `speak` has the whole program speak it.

use escapement_tickwave_words::{
    Language, Marked, Part, count_forms, either_side, in_english, of, speak, takes, tr, tr_in,
    tr_mark, tr_n, tr_parts,
};

const LATER: Marked = tr_mark!("Close the window");

const RUSSIAN: &str = r#"{
    "language": "ru",
    "texts": {
        "Close the window": "Закрыть окно",
        "a level|Low": "Низкий",
        "{file}: {why}": "{why} ({file})",
        "With {shift} it zooms": "Масштаб с {shift}",
        "the first {n} of {all}": "из {all} первые {n}",
        "{n} edges": {"one": "{n} фронт", "few": "{n} фронта", "many": "{n} фронтов"},
        "{n} rows": {"one": "{n} строка", "other": "{n} строк"},
        "{n} hidden": {"one": "скрыта {n}", "few": "скрыто {n}", "many": "скрыто {n}"},
        "edges": {"one": "фронт", "few": "фронта", "many": "фронтов"}
    }
}"#;

fn edges(n: u32) -> String {
    tr_n!(n, "{n} edge", "{n} edges", n)
}

#[test]
fn a_text_is_said_in_the_language_or_in_english_where_that_has_none() {
    let why = "no such file";
    let read = || tr!("{file}: {why}", file = "a.tickwave", why);
    let low = || (tr!("Low"), tr_in!("a level", "Low"));
    assert_eq!((of(LATER), low()), (LATER.english(), ("Low", "Low")));
    assert_eq!(read(), "a.tickwave: no such file");
    assert_eq!(
        [0, 1, 2, 21].map(edges),
        ["0 edges", "1 edge", "2 edges", "21 edges"]
    );

    speak(Some(Language::read(RUSSIAN).unwrap()));
    assert_eq!((of(LATER), low()), ("Закрыть окно", ("Low", "Низкий")));
    assert_eq!(read(), "no such file (a.tickwave)");
    assert_eq!(
        [0, 1, 2, 21].map(edges),
        ["0 фронтов", "1 фронт", "2 фронта", "21 фронт"]
    );
    // All that a count's word may become, for the room it is kept.
    let mut forms = count_forms("edge", "edges");
    forms.sort_unstable();
    assert_eq!(forms, ["фронт", "фронта", "фронтов"]);
    assert_eq!(count_forms("row", "rows"), ["row", "rows"]);
    // A noun whose figure stands apart, and a text that is the same in English for any count.
    let nouns = [1, 2, 5].map(|n| tr_n!(n, "edge", "edges"));
    assert_eq!(nouns, ["фронт", "фронта", "фронтов"]);
    let hidden = |n: u32| tr_n!(n, "{n} hidden", n);
    assert_eq!([1, 2].map(hidden), ["скрыта 1", "скрыто 2"]);
    // What goes into a file, and after it the screen again.
    let filed = in_english(|| (of(LATER), edges(2), in_english(|| of(LATER))));
    assert_eq!(filed, (LATER.english(), "2 edges".into(), LATER.english()));
    assert_eq!(of(LATER), "Закрыть окно");
    // A form that is missing.
    assert_eq!(tr_n!(3, "{n} row", "{n} rows", n = 3), "3 строк");
    let parts: Vec<Part<'_>> = tr_parts!("With {shift} it zooms").collect();
    assert_eq!(parts, [Part::Text("Масштаб с "), Part::Name("shift")]);
    let sides = either_side(tr_parts!("the first {n} of {all}"), "n", &[("all", &12)]);
    assert_eq!(sides, ("из 12 первые ".into(), String::new()));

    speak(None);
    assert_eq!((of(LATER), edges(1)), (LATER.english(), "1 edge".into()));
}

#[test]
fn a_file_that_is_no_language_says_why() {
    let read = |text: &str| Language::read(text).err().unwrap();
    let with = |texts: &str| format!(r#"{{"language": "ru", "texts": {{{texts}}}}}"#);
    let extra = read(&with(
        r#""{n} rows": {"one": "{n} строка", "few": "{m} строки"}"#,
    ));
    assert_eq!(extra, r#""{n} rows" has no {m} to say"#);
    let lacks = read(&with(r#""{n} of {all}": "{n}""#));
    assert_eq!(lacks, r#""{n} of {all}" is said without its {all}"#);
    let single = read(&with(r#""Save": {"single": "a"}"#));
    assert_eq!(single, "\"Save\" has no form \"single\"");
    let count = read(&with(r#""Save": 3"#));
    assert_eq!(count, "\"Save\" has something else than words");
    assert_eq!(read("[]"), "it has no `language` or no `texts`");
    let unknown = read(r#"{"language": "Russian", "texts": {}}"#);
    assert_eq!(unknown, "\"Russian\" is no language with known plurals");
    // As `words.py list` writes one, with nothing filled in yet.
    let blank = with(r#""Save": "", "{n} rows": {"one": "", "few": "{n} строки"}"#);
    let blank = Language::read(&blank);
    assert!(blank.is_ok(), "{:?}", blank.err());
}

#[test]
fn the_parts_given_are_the_texts() {
    assert!(takes("{a} of {b}, {a}", &["a", "b"]));
    assert!(!takes("{a} of {b}", &["a"]), "one with nothing given");
    assert!(!takes("{a}", &["a", "b"]), "one that is given and not said");
    assert!(!takes("{ab}", &["a"]) && !takes("{a}", &["ab"]));
}
