//! What a capture that isn't saved says at its rows (testdata/view/capture-rows.json holds both
//! viewers to the same words): how many edges a channel has, how many channels are kept, and how far
//! one is moved; and a move or an end of what is kept as a field for it writes them.

use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::{format_count, format_interval};
use escapement_tickwave_view::time::{parse_time, to_ticks};
use escapement_tickwave_words::{tr, tr_in, tr_n};

/// The first count of edges that a row shortens.
const SHORTENED: u64 = 1_000_000;

/// What stands before how far a channel is moved.
const MOVED: char = '\u{2194}';

/// A digital channel's edges at its row: exact below a million, above it in millions to a tenth and
/// never more than there are.
pub fn edges_said(count: u64) -> String {
    match count {
        0 => tr_in!("a channel with no edges", "still").into(),
        n => tr_n!(n, "{n} edge", "{n} edges", n = figure(n)),
    }
}

/// The figure of `edges_said`.
fn figure(count: u64) -> String {
    match count {
        n if n < SHORTENED => format_count(n as i64),
        n => format!("{}.{}M", n / SHORTENED, n % SHORTENED / 100_000),
    }
}

/// How many of a capture's channels are kept, over its rows.
pub fn kept_said(taken: usize, of: usize) -> String {
    let [taken, of] = [taken, of].map(|n| format_count(n as i64));
    tr!("{taken} of {of} kept", taken, of)
}

/// How far a channel is moved, `ticks` later, at its row: four figures, which it has room for. Its
/// sheet has the move to the tick.
pub fn moved_said(ticks: i64, timebase: Ratio) -> String {
    let sign = if ticks < 0 { '\u{2212}' } else { '+' };
    let far = ticks.saturating_abs();
    let step = Ratio::new(far.unsigned_abs().max(1000), 1000).expect("neither is 0");
    let far = format_interval(far, timebase, step);
    format!("{MOVED} {sign}{far}")
}

/// `edges_said` of `count`, then in less room the figure alone, where it counts more than one.
pub fn edges_in_less_room(count: u64) -> Vec<String> {
    let mut all = vec![edges_said(count)];
    if count > 1 {
        all.push(figure(count));
    }
    all
}

/// `words` as `moved_said` gives them, then the same in ever less room: without the sign for a
/// move, and that sign alone.
pub fn moved_in_less_room(words: String) -> Vec<String> {
    let mut all = Vec::new();
    if let Some(far) = words.strip_prefix(MOVED) {
        all.extend([far.trim_start().to_owned(), MOVED.into()]);
    }
    all.insert(0, words);
    all
}

/// A move or a kept span's end as its field writes it: a time that reads back as the same tick, or
/// ticks.
pub fn time_of(ticks: i64, timebase: Ratio) -> String {
    let sign = if ticks < 0 { "-" } else { "" };
    let Ok(whole) = i64::try_from(ticks.unsigned_abs()) else {
        return ticks.to_string();
    };
    match exact_time(whole, timebase) {
        Some(text) => format!("{sign}{text}"),
        None => format!("{sign}{whole}"),
    }
}

/// `tick` as a time with its unit, in characters a field takes, its no-break space a space, where
/// that reads back as the same tick.
pub fn exact_time(tick: i64, timebase: Ratio) -> Option<String> {
    let text = format_interval(tick, timebase, Ratio::ONE).replace('\u{a0}', " ");
    let back = parse_time(&text).and_then(|spec| to_ticks(&spec, timebase));
    (back == Some(tick)).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// The words of testdata/view/capture-rows.json; egui's graph holds its moves and ends.
    #[test]
    fn a_captures_rows_say_what_the_shared_table_says() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/capture-rows.json"
        );
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let (mut wrong, mut read) = (Vec::new(), 0);
        for row in (table["tests"].as_array().unwrap().iter())
            .flat_map(|group| group["rows"].as_array().unwrap())
        {
            let a = &row["args"];
            let n = |key: &str| a[key].as_u64().unwrap();
            let said = match row["fn"].as_str().unwrap() {
                "edges_said" => edges_said(n("count")),
                "kept_said" => kept_said(n("taken") as usize, n("of") as usize),
                "moved_said" => {
                    let tb = |key: &str| a["timebase"][key].as_u64().unwrap();
                    let timebase = Ratio::new(tb("num"), tb("den")).unwrap();
                    moved_said(a["ticks"].as_i64().unwrap(), timebase)
                }
                _ => continue,
            };
            read += 1;
            if said != row["expect"] {
                wrong.push(format!("{a}: {said:?}"));
            }
        }
        assert_eq!(read, 14, "the table's words");
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn less_room_has_whole_figures() {
        assert_eq!(edges_in_less_room(15_286), ["15,286 edges", "15,286"]);
        assert_eq!(edges_in_less_room(0), ["still"]);
        let moved = "\u{2194} +2.857 ms";
        assert_eq!(
            moved_in_less_room(moved.into()),
            [moved, "+2.857 ms", "\u{2194}"]
        );
    }
}
