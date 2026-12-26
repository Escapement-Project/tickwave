//! CSV files of tables whose contents are known, so what the reader makes of each can be checked
//! against what was written: every level, and every value as its digits say it.

use std::fmt::Write;

use arbitrary::Arbitrary;
use escapement_tickwave_format::model::{Analog, ChannelData, Digital, Ratio, Samples};
use escapement_tickwave_import::csv::Sheet;

/// A table, and how to write it.
#[derive(Arbitrary, Debug)]
pub struct Table {
    delimiter: u8,
    decimal_comma: bool,
    crlf: bool,
    byte_order_mark: bool,
    /// Lines before the header.
    notes: u8,
    /// The units on a line of their own.
    unit_line: bool,
    /// Whether empty cells at a row's end are left out, past the first row.
    cut_rows: bool,
    last_line_ends: bool,
    /// The times' unit, and the places they are written to in it.
    unit: u8,
    places: u8,
    start: i32,
    /// The time between samples, in ticks, as a fraction: over 1 where the second is even.
    period: (u16, u8),
    columns: Vec<Column>,
    rows: Vec<Row>,
}

#[derive(Arbitrary, Debug)]
enum Column {
    Digital,
    /// A value in every `stride`th sample's row, from the `offset`th.
    Analog {
        stride: u8,
        offset: u8,
        places: i8,
        exponent: bool,
    },
}

#[derive(Arbitrary, Debug)]
struct Row {
    levels: u32,
    /// The digits of its values, with how many of them are dropped.
    digits: i64,
    fewer: u8,
    /// A row between this sample's and the next that holds levels alone, some ticks on.
    between: Option<(u16, u32)>,
}

/// What a cell was written to hold.
#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Empty,
    Level(Option<bool>),
    /// `digits / 10^places`.
    Value(i64, i32),
}

const UNITS: [(&str, i32); 5] = [("s", 0), ("ms", 3), ("us", 6), ("ns", 9), ("ps", 12)];

/// `digits / 10^places` in figures.
fn decimal(digits: i64, places: i32, comma: bool) -> String {
    let sign = if digits < 0 { "-" } else { "" };
    let digits = digits.unsigned_abs();
    if places <= 0 {
        return format!("{sign}{digits}{}", "0".repeat(-places as usize));
    }
    let places = places as usize;
    let all = format!("{digits:0width$}", width = places + 1);
    let (whole, part) = all.split_at(all.len() - places);
    format!("{sign}{whole}{}{part}", if comma { ',' } else { '.' })
}

fn level(bits: u32, column: usize) -> Cell {
    match bits >> (3 * column) & 7 {
        0 | 1 => Cell::Level(Some(false)),
        2 | 3 => Cell::Level(Some(true)),
        4 => Cell::Level(None),
        _ => Cell::Empty,
    }
}

impl Table {
    /// Writes the table, reads it back, and checks what was read.
    pub fn check(&self) {
        let columns = &self.columns[..self.columns.len().min(8)];
        let samples = &self.rows[..self.rows.len().min(256)];
        if columns.is_empty() || samples.is_empty() {
            return;
        }
        let (unit, finer) = UNITS[usize::from(self.unit) % UNITS.len()];
        let places = i32::from(self.places % 10).min(12 - finer);
        let den = i64::from(self.period.1);
        // Whole for half of them.
        let den = if den % 2 == 0 { 1 } else { den };
        let num = i64::from(self.period.0).max(den);
        let time = |k: usize| (k as i64 * num + den / 2) / den;

        // The rows: the time from the first's, in ticks, and the cells.
        let mut rows: Vec<(i64, Vec<Cell>)> = Vec::new();
        for (k, row) in samples.iter().enumerate() {
            let cells = columns.iter().enumerate().map(|(i, column)| match *column {
                Column::Digital => level(row.levels, i),
                Column::Analog {
                    stride,
                    offset,
                    places,
                    ..
                } => {
                    let stride = usize::from(stride % 8) + 1;
                    if k % stride != usize::from(offset) % stride {
                        return Cell::Empty;
                    }
                    let digits = row.digits.rotate_left(7 * i as u32) % 10i64.pow(17);
                    let digits = digits / 10i64.pow(u32::from(row.fewer % 18));
                    Cell::Value(digits, i32::from(places) % 13)
                }
            });
            rows.push((time(k), cells.collect()));
            if let Some((on, levels)) = row.between {
                let cells = columns.iter().enumerate().map(|(i, column)| match column {
                    Column::Digital => level(levels, i),
                    Column::Analog { .. } => Cell::Empty,
                });
                rows.push((time(k + 1).min(time(k) + i64::from(on)), cells.collect()));
            }
        }
        // The table starts at a row that holds something past its time.
        if rows[0].1.iter().all(|&c| c == Cell::Empty) {
            return;
        }

        let text = self.write(columns, &rows, unit, places);
        let sheet = Sheet::read(&text.clone().into_bytes(), "f.csv", None)
            .unwrap_or_else(|e| panic!("{e}, in a table\n{text}"));
        let recording = sheet.recording();
        let per_s = 10u64.pow((places + finer) as u32);
        assert_eq!(recording.timebase, Ratio::integer(per_s).unwrap());
        let mut read = recording.channels.into_iter().peekable();
        let mut length = rows[rows.len() - 1].0 + 1;
        for (i, column) in columns.iter().enumerate() {
            let cells: Vec<(i64, Cell)> = rows.iter().map(|(t, c)| (*t, c[i])).collect();
            let name = format!("C{i}");
            let data = read.next_if(|c| c.name == name).map(|c| c.data);
            match (column, data) {
                (Column::Digital, Some(ChannelData::Digital(d))) => {
                    let last = cells[cells.len() - 1].0;
                    let told = sheet.ended().any(|(ended, _)| ended == name);
                    let ends = digital(d, &cells, last, &text);
                    assert_eq!(told, ends, "{name} is told to end\n{text}");
                }
                (Column::Analog { .. }, Some(ChannelData::Analog(a))) => {
                    let per = i128::from(a.period.den());
                    let end = i128::from(a.first) * per
                        + i128::from(a.count) * i128::from(a.period.num());
                    length = length.max(((end + per - 1) / per) as i64);
                    analog(a, &cells, den == 1, &text);
                }
                (_, None) => {
                    let known = |c: &(i64, Cell)| !matches!(c.1, Cell::Empty | Cell::Level(None));
                    // Levels at one time come to the last of them.
                    let hidden = matches!(column, Column::Digital)
                        && (levels(&cells).iter()).all(|&(_, level)| level.is_none());
                    assert!(
                        hidden || !cells.iter().any(known),
                        "{name} is left out: {:?}\n{text}",
                        sheet
                            .skipped()
                            .iter()
                            .find(|s| s.name == name)
                            .map(|s| &s.reason)
                    );
                }
                _ => panic!("{name} is of the other kind\n{text}"),
            }
        }
        assert!(read.next().is_none(), "a channel no column gives\n{text}");
        assert_eq!(recording.length, length, "{text}");
    }

    fn write(
        &self,
        columns: &[Column],
        rows: &[(i64, Vec<Cell>)],
        unit: &str,
        places: i32,
    ) -> String {
        let delimiter = [',', ';', '\t'][usize::from(self.delimiter % 3)];
        let comma = self.decimal_comma && delimiter != ',';
        let end = if self.crlf { "\r\n" } else { "\n" };
        let mut text = String::from(if self.byte_order_mark { "\u{feff}" } else { "" });
        for n in 0..self.notes % 4 {
            let _ = write!(text, "# note {n}{end}");
        }
        let mut units = format!("({unit})");
        text.push_str("Time");
        if !self.unit_line {
            let _ = write!(text, " [{unit}]");
        }
        for (i, column) in columns.iter().enumerate() {
            let _ = write!(text, "{delimiter}C{i}");
            units.push(delimiter);
            if matches!(column, Column::Analog { .. }) {
                if self.unit_line {
                    units.push_str("(V)");
                } else {
                    text.push_str(" (V)");
                }
            }
        }
        text.push_str(end);
        if self.unit_line {
            text.push_str(&units);
            text.push_str(end);
        }
        for (k, (time, cells)) in rows.iter().enumerate() {
            text.push_str(&decimal(i64::from(self.start) + time, places, comma));
            let last = k + 1 == rows.len();
            let given = cells
                .iter()
                .rposition(|&c| c != Cell::Empty)
                .map_or(0, |n| n + 1);
            let cut = self.cut_rows && k > 0 && (!last || self.last_line_ends);
            for (cell, column) in cells[..if cut { given } else { cells.len() }]
                .iter()
                .zip(columns)
            {
                text.push(delimiter);
                match *cell {
                    Cell::Empty => {}
                    Cell::Level(level) => {
                        text.push(level.map_or('X', |l| if l { '1' } else { '0' }))
                    }
                    Cell::Value(digits, places) => match column {
                        Column::Analog { exponent: true, .. } => {
                            let _ = write!(text, "{digits}e{}", -places);
                        }
                        _ => text.push_str(&decimal(digits, places, comma)),
                    },
                }
            }
            if !last || self.last_line_ends {
                text.push_str(end);
            }
        }
        text
    }
}

/// The level from each time that a row gives one at.
fn levels(cells: &[(i64, Cell)]) -> Vec<(i64, Option<bool>)> {
    let mut levels: Vec<(i64, Option<bool>)> = Vec::new();
    for &(time, cell) in cells {
        if let Cell::Level(level) = cell {
            levels.pop_if(|last| last.0 == time);
            levels.push((time, level));
        }
    }
    levels
}

/// Whether an empty cell lies between two that give a level, as in a column of changes alone.
fn has_changes_alone(cells: &[(i64, Cell)]) -> bool {
    let given = |c: &(i64, Cell)| c.1 != Cell::Empty;
    match (cells.iter().position(given), cells.iter().rposition(given)) {
        (Some(first), Some(last)) => !cells[first..=last].iter().all(given),
        _ => false,
    }
}

/// Checks a channel against its cells, in a table whose last row is at `last`, and answers whether
/// it has a level that ends before that.
fn digital(d: Digital, cells: &[(i64, Cell)], last: i64, text: &str) -> bool {
    // Every change there is, from an unknown level at the start.
    let mut wanted = Vec::new();
    let mut now = None;
    let given = levels(cells);
    for &(time, level) in &given {
        if level != now {
            wanted.push((time, level));
            now = level;
        }
    }
    let end = match has_changes_alone(cells) {
        true => last,
        false => given[given.len() - 1].0,
    };
    if now.is_some() {
        wanted.push((end + 1, None));
    }

    let mut read: Vec<(i64, Option<bool>)> = Vec::new();
    let mut gaps = d.gaps.iter().peekable();
    let mut level = d.initial;
    if gaps.peek().is_none_or(|g| g.from > 0) {
        read.push((0, Some(level)));
    }
    let mut until = |time: i64, level: &mut bool, read: &mut Vec<_>| {
        while let Some(g) = gaps.next_if(|g| g.from <= time) {
            if g.from > 0 {
                read.push((g.from, None));
            }
            *level = g.level;
            read.push((g.to, Some(*level)));
        }
    };
    for edge in d.edges {
        until(edge, &mut level, &mut read);
        level = !level;
        read.push((edge, Some(level)));
    }
    until(d.end, &mut level, &mut read);
    read.push((d.end, None));
    assert_eq!(read, wanted, "{text}");
    now.is_some() && end < last
}

fn analog(a: Analog, cells: &[(i64, Cell)], exact: bool, text: &str) {
    let written: Vec<(i64, i64, i32)> = (cells.iter())
        .filter_map(|&(time, cell)| match cell {
            Cell::Value(digits, places) => Some((time, digits, places)),
            _ => None,
        })
        .collect();
    assert_eq!(a.count, written.len() as u64, "{text}");
    assert_eq!(a.unit, "V", "{text}");
    let (num, den) = (i128::from(a.period.num()), i128::from(a.period.den()));
    for (k, &(time, ..)) in written.iter().enumerate() {
        let off = i128::from(a.first - time) * den + k as i128 * num;
        // Within a tick, and at the tick itself where every time is written whole.
        let within = if exact { 0 } else { den };
        assert!(
            off.abs() <= within,
            "sample {k} is {off}/{den} ticks off\n{text}"
        );
    }
    match a.samples {
        Samples::I64(coding, samples) => {
            let scale = coding.scale();
            for (code, &(_, digits, places)) in samples.zip(&written) {
                // Both sides times the terms below them.
                let ten = |n: i32| 10i128.pow(n.max(0) as u32);
                let code = i128::from(code) * i128::from(scale.num()) * ten(places);
                let digits = i128::from(digits) * i128::from(scale.den()) * ten(-places);
                assert_eq!(code, digits, "{text}");
            }
        }
        Samples::F64(samples) => {
            for (value, &(_, digits, places)) in samples.zip(&written) {
                let nearest: f64 = format!("{digits}e{}", -places).parse().unwrap();
                assert_eq!(value, nearest, "{text}");
            }
        }
        _ => panic!("samples of a type the reader doesn't give\n{text}"),
    }
}
