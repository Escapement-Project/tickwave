//! What is said in a language, in one test: `speak` has the whole program speak it.

use escapement_tickwave_words::{
    Language, Part, of, speak, takes, tr, tr_in, tr_mark, tr_n, tr_parts,
};

const LATER: &str = tr_mark!("Close the window");

const RUSSIAN: &str = r#"{
    "language": "ru",
    "texts": {
        "Close the window": "Закрыть окно",
        "a level|Low": "Низкий",
        "{file}: {why}": "{why} ({file})",
        "With {shift} it zooms": "Масштаб с {shift}",
        "{n} edges": {"one": "{n} фронт", "few": "{n} фронта", "many": "{n} фронтов"},
        "{n} rows": {"one": "{n} строка", "other": "{n} строк"}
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
    assert_eq!((of(LATER), low()), (LATER, ("Low", "Low")));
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
    // A form that is missing.
    assert_eq!(tr_n!(3, "{n} row", "{n} rows", n = 3), "3 строк");
    let parts: Vec<Part<'_>> = tr_parts!("With {shift} it zooms").collect();
    assert_eq!(parts, [Part::Text("Масштаб с "), Part::Name("shift")]);

    speak(None);
    assert_eq!((of(LATER), edges(1)), (LATER, "1 edge".into()));
}

#[test]
fn a_file_that_is_no_language_says_why() {
    let read = |text: &str| Language::read(text).err().unwrap();
    let with = |texts: &str| format!(r#"{{"language": "ru", "texts": {{{texts}}}}}"#);
    let extra = read(&with(
        r#""{n} rows": {"one": "{n} строка", "few": "{m} строки"}"#,
    ));
    assert_eq!(extra, r#""{n} rows" has no {m} to say"#);
    let single = read(&with(r#""Save": {"single": "a"}"#));
    assert_eq!(single, "\"Save\" has no form \"single\"");
    let count = read(&with(r#""Save": 3"#));
    assert_eq!(count, "\"Save\" has something else than words");
    assert_eq!(read("[]"), "it has no `language` or no `texts`");
    let unknown = read(r#"{"language": "Russian", "texts": {}}"#);
    assert_eq!(unknown, "\"Russian\" is no language with known plurals");
}

#[test]
fn the_parts_given_are_the_texts() {
    assert!(takes("{a} of {b}, {a}", &["a", "b"]));
    assert!(!takes("{a} of {b}", &["a"]), "one with nothing given");
    assert!(!takes("{a}", &["a", "b"]), "one that is given and not said");
    assert!(!takes("{ab}", &["a"]) && !takes("{a}", &["ab"]));
}
