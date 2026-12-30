//! What the errors of a decoder happened to. An error is an item of its own, often in a row that a
//! view folds away, so the items a view does show have to say it: an I2C transfer that nobody
//! answered, for its `no-answer`.

use std::collections::BTreeMap;

use escapement_tickwave_decode::{Id, Item, Schema};

/// The errors among some items, as a view that shows one row of their decoder marks them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wrong {
    /// Each item on that row that an error happened to, by the first of its errors: its parent.
    pub items: BTreeMap<Id, Id>,
    /// The errors that aren't on that row and happened to nothing on it: a view draws them there
    /// themselves. In the order of their ids.
    pub apart: Vec<Id>,
}

/// The errors among `items`, an analysis's by `schema`, for a view that shows its row `row`: those
/// `is_error` says (`Running::is_error`).
pub fn wrong(
    schema: &Schema,
    items: &BTreeMap<Id, Item>,
    row: usize,
    is_error: impl Fn(&Item) -> bool,
) -> Wrong {
    let mut wrong = Wrong::default();
    let on_row = |id: &Id| schema.kind(id.kind).is_some_and(|k| k.row == row);
    for error in items.values().filter(|i| is_error(i)) {
        match error
            .parent
            .filter(|id| on_row(id) && items.contains_key(id))
        {
            Some(id) => _ = wrong.items.entry(id).or_insert(error.id),
            None if on_row(&error.id) => {}
            None => wrong.apart.push(error.id),
        }
    }
    wrong
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Labels;
    use crate::cells::tests::{analysis, decoded};

    /// A fixture, a recipe over it, which of its decoders, and what `read` finds.
    type Case = (
        &'static str,
        String,
        usize,
        &'static [&'static str],
        &'static [&'static str],
    );

    /// On row `row` of decoder `a` of `recipe` over fixture `name`, or the row that stands for it:
    /// each item an error marks, with the error's own words, and each error that has to be drawn
    /// there itself.
    fn read(name: &str, recipe: &str, a: usize, row: Option<usize>) -> (Vec<String>, Vec<String>) {
        let bound = decoded(name, recipe);
        let a = bound.analyses[a].id;
        let schema = &bound.host.definition(a).schema;
        let items = bound.host.store(a).items();
        let says = |id: &Id| crate::heading(schema, &Labels::default(), items, &items[id]);
        let row = row.unwrap_or(schema.lead);
        let is_error = |i: &Item| schema.kind(i.id.kind).is_some_and(|k| k.error);
        let wrong = wrong(schema, items, row, is_error);
        (
            (wrong.items.iter())
                .map(|(id, by)| format!("{}: {}", says(id), says(by)))
                .collect(),
            wrong.apart.iter().map(says).collect(),
        )
    }

    /// The row that stands for a bus says what went wrong in its others, on what it happened to: the
    /// transfer whose address or byte was refused, the byte whose frame was wrong. A clock held low
    /// is in no message, so it is drawn by itself.
    #[test]
    fn an_error_marks_what_it_happened_to_on_the_row_that_shows() {
        let bus = analysis("bus", "i2c", "SCL = \"SCL\", SDA = \"SDA\"");
        let messages = analysis("s", "smbus", "transfers = { analysis = \"bus\" }");
        let swd = analysis("w", "swd", "SWCLK = \"SWCLK\", SWDIO = \"SWDIO\"");
        let uart = analysis("rx", "uart", "line = \"TX\"");
        let cases: [Case; 4] = [
            (
                "i2c",
                bus.clone(),
                0,
                &[
                    "Write 0x2C, 0 bytes: No answer from 0x2C",
                    "Write 0x50, 2 bytes: 0x10 0xEE: Byte refused",
                ],
                &[],
            ),
            (
                "smbus",
                bus + &messages,
                1,
                &["Read Word 0x0B, command 0x0D: 0x005F: Wrong PEC"],
                &["Clock low past the time-out"],
            ),
            (
                "swd-wait-runs",
                swd,
                0,
                &["Write AP 0x04: FAULT: FAULT to a write AP 0x04"],
                &[],
            ),
            ("uart", uart, 0, &["0x81: Framing error"], &[]),
        ];
        for (name, recipe, a, marked, apart) in cases {
            let found = read(name, &recipe, a, None);
            assert_eq!(found, (words(marked), words(apart)), "{name}");
        }
    }

    /// Where the row shown has neither the error nor what it happened to, as a UART's rate has
    /// neither, the error is drawn there; on its own row it marks nothing and is there already.
    #[test]
    fn an_error_whose_item_is_on_another_row_stands_by_itself() {
        let uart = analysis("rx", "uart", "line = \"TX\"");
        let on = |row| read("uart", &uart, 0, Some(row));
        assert_eq!(on(0), (vec![], words(&["Framing error"])));
        assert_eq!(on(2), (vec![], vec![]));
    }

    fn words(of: &[&str]) -> Vec<String> {
        of.iter().map(|w| w.to_string()).collect()
    }
}
