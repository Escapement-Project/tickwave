//! Present's texts with a language spoken, in one test: `speak` has the whole program speak it.

use std::collections::BTreeMap;

use escapement_tickwave_decode::{Cause, Id, Item, KindDecl, KindId, Schema, Status};
use escapement_tickwave_present::persistence::{Anchor, By, Holds};
use escapement_tickwave_present::selected::{Panelled, selected};
use escapement_tickwave_present::{Found, Labels};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_words::{Language, in_english, speak};
use serde_json::json;

const MARKED: &str = r#"{
    "language": "en",
    "texts": {
        "every rise of {wire}": "⟦every rise of {wire}⟧",
        "At {every}": "⟦At {every}⟧",
        "incomplete: {why}": "⟦incomplete: {why}⟧",
        "Marked on its track: decoding cut it short.": "⟦marked⟧"
    }
}"#;

#[test]
fn a_views_sentence_and_an_items_text_are_spoken_but_in_english_for_a_file() {
    let holds = Holds::default();
    let at = Anchor::parse("SCL:rise").expect("an anchor");
    let table = serde_json::from_value(json!({
        "id": "a",
        "anchor": at,
        "around": [-1, 1],
        "traces": [],
    }));
    let table = table.expect("a persistence table");
    speak(Some(Language::read(MARKED).unwrap()));
    let said = || holds.said(&table, By::Shown);
    assert_eq!(said(), "⟦At ⟦every rise of SCL⟧⟧");
    assert_eq!(in_english(said), "At every rise of SCL");

    let mut schema = Schema::new(vec![KindDecl::new("frame")]);
    schema.causes = vec!["cut short".into()];
    let mut item = Item::new(Id::new(KindId(0), 0), 0);
    (item.end, item.status) = (Some(1), Some(Status::Incomplete(Cause(0))));
    let labels = Labels::default();
    let items = BTreeMap::new();
    let analyses = [Panelled {
        id: "wire",
        name: "SWD",
        schema: &schema,
        labels: &labels,
        items: &items,
        reads: None,
        map: Mapping::IDENTITY,
    }];
    let timebase = Ratio::integer(1_000).unwrap();
    let sel = selected(&analyses, &Found::reading(), 0, &item, timebase);
    assert_eq!(sel.status.as_deref(), Some("⟦incomplete: cut short⟧"));
    assert_eq!(sel.marked.as_deref(), Some("⟦marked⟧"));
    let copied = sel.as_text();
    assert!(copied.contains("\n⟦incomplete: cut short⟧\n"), "{copied}");
    assert!(copied.ends_with("\n⟦marked⟧"), "{copied}");
}
