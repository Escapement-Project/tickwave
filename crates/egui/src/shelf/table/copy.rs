//! The table as text, a tab between its columns and the units in its heads: first the cursors and
//! what is between them, then a block of the analog channels of each unit, one of the rises and
//! falls timed in it, and one of the wires.

use escapement_tickwave_view::readouts::{
    MINUS, NBSP, RATE_UNITS, TIME_UNITS, Unit, prefixed_units,
};
use escapement_tickwave_view::{ChannelInfo, total_name};

use super::cells::{Cell, NONE, PULSE_HEADS, analog_heads, digital_heads, is_wire};

/// A row of the table to copy.
pub(super) struct Row<'t> {
    pub name: &'t str,
    pub channel: &'t ChannelInfo,
    pub cells: &'t [Cell],
    /// What else is said of its figures.
    pub note: String,
    /// How many samples or periods they are of.
    pub of: Option<u64>,
}

/// How an analog channel goes between two levels, a row each way.
pub(super) const SWING_HEADS: [&str; 8] = [
    "goes",
    "low",
    "high",
    "count",
    "shortest",
    "median",
    "longest",
    "turned back",
];

/// The cursors as they are shown, and what is between them.
pub(super) struct Ends {
    pub a: String,
    pub b: Option<String>,
    pub length: Option<String>,
    pub rate: Option<String>,
}

/// A column of a block: its head, and for figures with a unit, the units they may be shown in and
/// the one all of them are given in.
struct Column<'u> {
    head: String,
    units: Option<(&'u [Unit], &'u Unit)>,
}

/// The table of `rows`, the periods of its wires from fall to fall where `falls`, and of `swings`,
/// the rises and falls that are timed.
pub(super) fn table(ends: &Ends, (rows, falls): (&[Row<'_>], bool), swings: &[Row<'_>]) -> String {
    let both = ends.b.is_some();
    let ms = (TIME_UNITS, named(TIME_UNITS, "ms"));
    let hz = (RATE_UNITS, named(RATE_UNITS, "Hz"));
    let times = [
        ("A", Some(&ends.a), ms),
        ("B", ends.b.as_ref(), ms),
        ("length", ends.length.as_ref(), ms),
        ("rate", ends.rate.as_ref(), hz),
    ];
    let there = times.iter().filter_map(|(head, says, units)| {
        let head = format!("{head} ({})", units.1.name);
        Some((head, plain((*says)?, Some(*units)).0))
    });
    let (heads, figures): (Vec<String>, Vec<String>) = there.unzip();
    let mut blocks = vec![vec![heads.join("\t"), figures.join("\t")]];

    let mut units: Vec<&str> = Vec::new();
    for row in rows.iter().filter(|r| !is_wire(r.channel)) {
        if !units.contains(&row.channel.unit.as_str()) {
            units.push(&row.channel.unit);
        }
    }
    for unit in units {
        let is = |r: &&Row<'_>| !is_wire(r.channel) && r.channel.unit == unit;
        let of: Vec<&Row<'_>> = rows.iter().filter(is).collect();
        let total = total_name(unit).filter(|_| both).map(|(_, unit)| unit);
        let totals = prefixed_units(total.as_deref().unwrap_or(""));
        let values = prefixed_units(unit);
        let value = (&values[..], largest(&values, &of, 0..5));
        let heads = analog_heads([of[0].channel], both);
        let mut columns: Vec<Column<'_>> = (heads.into_iter().enumerate())
            .map(|(n, head)| Column {
                head: head.english().to_owned(),
                units: Some(match n {
                    5 => (&totals[..], largest(&totals, &of, 5..6)),
                    _ => value,
                }),
            })
            .collect();
        if total.is_none() {
            columns.truncate(5);
        }
        blocks.push(block(&columns, both.then_some("samples"), &of));
        let of: Vec<&Row<'_>> = swings.iter().filter(is).collect();
        if !of.is_empty() {
            let value = Some((&values[..], largest(&values, &of, 1..3)));
            let units = [None, value, value, None, Some(ms), Some(ms), Some(ms), None];
            let columns = SWING_HEADS.into_iter().zip(units);
            let columns = columns.map(|(head, units)| Column {
                head: head.into(),
                units,
            });
            blocks.push(block(&columns.collect::<Vec<_>>(), None, &of));
        }
    }

    let wires: Vec<&Row<'_>> = rows.iter().filter(|r| is_wire(r.channel)).collect();
    if !wires.is_empty() {
        let (heads, units) = match both {
            true => (
                digital_heads(falls),
                [None, None, Some(ms), Some(ms), Some(ms), Some(hz)],
            ),
            false => (
                PULSE_HEADS,
                [None, Some(ms), Some(hz), Some(ms), Some(hz), None],
            ),
        };
        let columns: Vec<Column<'_>> = (heads.into_iter().zip(units))
            .map(|(head, units)| Column {
                head: match head.english() {
                    "duty" => "duty (%)".into(),
                    head => head.into(),
                },
                units,
            })
            .collect();
        blocks.push(block(&columns, both.then_some("periods"), &wires));
    }
    let blocks: Vec<String> = blocks.iter().map(|b| b.join("\n") + "\n").collect();
    blocks.join("\n")
}

fn named<'u>(units: &'u [Unit], name: &str) -> &'u Unit {
    (units.iter().find(|u| u.name == name)).expect("one of its units")
}

/// The largest of `units` that columns `of` of `rows` show, for all their figures.
fn largest<'u>(units: &'u [Unit], rows: &[&Row<'_>], of: std::ops::Range<usize>) -> &'u Unit {
    let cells = rows.iter().flat_map(|row| row.cells.iter().enumerate());
    let there = cells.filter(|(n, cell)| of.contains(n) && cell.wide == 1);
    largest_in(units, there.map(|(_, cell)| cell.says.english()))
}

/// The largest of `units` among `figures`.
fn largest_in<'u, 's>(units: &'u [Unit], figures: impl Iterator<Item = &'s str>) -> &'u Unit {
    // Without a unit a figure stands alone.
    let unit = |says: &'s str| match says.split_once(NBSP) {
        Some((_, unit)) => Some(unit),
        None => figure(says).then_some(""),
    };
    let shown: std::collections::BTreeSet<&str> = figures.filter_map(unit).collect();
    let whole = |u: &&Unit| u.exp <= 0;
    (units.iter().find(|u| shown.contains(&*u.name)))
        .or_else(|| units.iter().find(whole))
        .unwrap_or(&units[0])
}

fn figure(says: &str) -> bool {
    says.contains(|c: char| c.is_ascii_digit()) && !says.contains(|c: char| c.is_ascii_lowercase())
}

/// What a cell says as a plain figure of its column's `units`, and the words beside it: "at least
/// 1.2 ms" is 1.2, at least.
fn plain(says: &str, units: Option<(&[Unit], &Unit)>) -> (String, String) {
    let (words, last) = says.rsplit_once(' ').unwrap_or(("", says));
    let words = words.strip_suffix(',').unwrap_or(words);
    match (last.split_once(NBSP), units) {
        (Some((digits, unit)), Some(units)) => (moved(digits, unit, units), words.to_owned()),
        (Some((digits, _)), None) => (digits.to_owned(), words.to_owned()),
        (None, Some(units)) if figure(says) => (moved(says, "", units), String::new()),
        (None, None) if figure(says) => (says.replace(',', ""), String::new()),
        _ if says == NONE => Default::default(),
        _ => (String::new(), says.to_owned()),
    }
}

/// `text`, whose first line heads those of its rows, with a column after its last: `figures` of values
/// in `unit`, one of each row, all in the largest unit among them, which the heading names after `head`.
pub(in crate::shelf) fn with_column(
    text: &str,
    (head, unit): (&str, &str),
    figures: &[String],
) -> String {
    let units = prefixed_units(unit);
    let to = largest_in(&units, figures.iter().map(String::as_str));
    let head = headed(head, to);
    let words: Vec<&str> = head.split_whitespace().collect();
    let cells = figures.iter().map(|says| plain(says, Some((&units, to))).0);
    let cells = std::iter::once(words.join(" ")).chain(cells);
    let lines = text.lines().zip(cells);
    lines
        .map(|(line, cell)| format!("{line}\t{cell}\n"))
        .collect()
}

fn headed(head: &str, unit: &Unit) -> String {
    match &*unit.name {
        "" => head.to_owned(),
        unit => format!("{head} ({unit})"),
    }
}

/// The time `says` as a plain number of milliseconds, to its last digit.
pub(in crate::shelf) fn plain_ms(says: &str) -> String {
    plain(says, Some((TIME_UNITS, named(TIME_UNITS, "ms")))).0
}

/// The figure `digits` of the unit named `from`, as a plain number of the unit `to`: the digits
/// shown, their point moved.
fn moved(digits: &str, from: &str, (units, to): (&[Unit], &Unit)) -> String {
    let exp = (units.iter().find(|u| u.name == from)).map_or(to.exp, |u| u.exp);
    let (sign, digits) = match digits.strip_prefix([MINUS, '-']) {
        Some(digits) => ("-", digits),
        None => ("", digits),
    };
    let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
    let places = part.len() as i32 - (exp - to.exp);
    let mut all = format!("{}{part}", whole.replace(',', ""));
    all.extend(std::iter::repeat_n('0', (-places).max(0) as usize));
    let places = places.max(0) as usize;
    let all = format!("{all:0>width$}", width = places + 1);
    let (whole, part) = all.split_at(all.len() - places);
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    let point = if places > 0 { "." } else { "" };
    format!("{sign}{whole}{point}{part}")
}

fn block(columns: &[Column<'_>], last: Option<&str>, rows: &[&Row<'_>]) -> Vec<String> {
    let head = |c: &Column<'_>| match c.units {
        Some((_, to)) => headed(&c.head, to),
        None => c.head.clone(),
    };
    let mut heads = vec!["channel".to_owned()];
    heads.extend(columns.iter().map(head));
    heads.extend(last.map(Into::into));
    heads.push("note".into());
    let mut lines = vec![heads.join("\t")];
    for row in rows {
        let mut figures: Vec<String> = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        for cell in row.cells {
            let Some(column) = columns.get(figures.len()) else {
                break;
            };
            let (figure, words) = match (&column.head[..], cell.wide) {
                // A level is a word in a column of its own, and so is which way one goes.
                ("level" | "goes", 1) => (cell.says.english().to_owned(), String::new()),
                // "at least 1.2 ms" is the one figure that has the room of others.
                ("width", _) | (_, 1) => plain(cell.says.english(), column.units),
                _ => (String::new(), cell.says.english().to_owned()),
            };
            figures.push(figure);
            figures.resize(figures.len() + cell.wide - 1, String::new());
            notes.push(words);
        }
        figures.resize(columns.len(), String::new());
        notes.push(row.note.clone());
        notes.retain(|note| !note.is_empty());
        let name: Vec<&str> = row.name.split_whitespace().collect();
        let mut line = vec![name.join(" ")];
        line.append(&mut figures);
        if last.is_some() {
            line.push(row.of.map(|n| n.to_string()).unwrap_or_default());
        }
        line.push(notes.join("; "));
        lines.push(line.join("\t"));
    }
    lines
}
