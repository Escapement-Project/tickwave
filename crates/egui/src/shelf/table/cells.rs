//! What a row says, column by column, from what was read of its channel, and the widest each column
//! gets. Each figure is worked out here and nowhere else: a copy moves the point of the one shown
//! (`copy`).

use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::probe::{PulseFigures, format_duty};
use escapement_tickwave_view::readouts::{
    MINUS, NBSP, clock_note, format_clock_rate, format_count, format_difference,
    format_source_interval, format_value,
};
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::{
    ChannelInfo, ChannelKind, ChannelStatistics, statistics_names, total_name,
};
use escapement_tickwave_words::{Marked, of, tr, tr_mark, tr_n};

use super::cycles::Between;
use super::slopes::Which;
use crate::shelf::trace::step;

/// What of a row has a place on the plot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Goes {
    Least,
    Greatest,
    Shortest,
    Longest,
    /// An analog channel's rise, or its fall, from one level to the other.
    Swing {
        falls: bool,
        which: Which,
    },
}

impl Goes {
    pub fn what(self) -> Marked {
        match self {
            Self::Least => tr_mark!("least value"),
            Self::Greatest => tr_mark!("greatest value"),
            Self::Shortest => tr_mark!("shortest period"),
            Self::Longest => tr_mark!("longest period"),
            Self::Swing { falls, which } => {
                let either = |rise, fall| if falls { fall } else { rise };
                match which {
                    Which::Shortest => either(tr_mark!("shortest rise"), tr_mark!("shortest fall")),
                    Which::Median => either(tr_mark!("median rise"), tr_mark!("median fall")),
                    Which::Longest => either(tr_mark!("longest rise"), tr_mark!("longest fall")),
                    Which::Turned => either(
                        tr_mark!("rise that turned back the farthest"),
                        tr_mark!("fall that turned back the farthest"),
                    ),
                }
            }
        }
    }

    /// What a press on its figure does.
    pub fn shows(self) -> &'static str {
        match self {
            Self::Least => tr!("Show the least value"),
            Self::Greatest => tr!("Show the greatest value"),
            Self::Shortest => tr!("Show the shortest period"),
            Self::Longest => tr!("Show the longest period"),
            Self::Swing { falls, which } => match (which, falls) {
                (Which::Shortest, false) => tr!("Show the shortest rise"),
                (Which::Shortest, true) => tr!("Show the shortest fall"),
                (Which::Median, false) => tr!("Show the median rise"),
                (Which::Median, true) => tr!("Show the median fall"),
                (Which::Longest, false) => tr!("Show the longest rise"),
                (Which::Longest, true) => tr!("Show the longest fall"),
                (Which::Turned, false) => tr!("Show the rise that turned back the farthest"),
                (Which::Turned, true) => tr!("Show the fall that turned back the farthest"),
            },
        }
    }
}

/// What a cell or a head says, in English: a figure, or words still to be said. A copy takes it as it
/// stands, and the screen says it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Unsaid(String);

impl Unsaid {
    /// For the screen.
    pub fn said(&self) -> &str {
        of(self.0.as_str())
    }

    pub fn english(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<Marked> for Unsaid {
    fn from(marked: Marked) -> Self {
        Self(marked.english().to_owned())
    }
}

impl From<String> for Unsaid {
    fn from(english: String) -> Self {
        Self(english)
    }
}

impl From<&str> for Unsaid {
    fn from(english: &str) -> Self {
        Self(english.to_owned())
    }
}

impl From<&String> for Unsaid {
    fn from(english: &String) -> Self {
        Self(english.clone())
    }
}

impl PartialEq<str> for Unsaid {
    fn eq(&self, english: &str) -> bool {
        self.0 == english
    }
}

impl PartialEq<&str> for Unsaid {
    fn eq(&self, english: &&str) -> bool {
        self.0 == *english
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Cell {
    pub says: Unsaid,
    /// How many columns it takes: more than one where words stand in the place of figures.
    pub wide: usize,
    pub title: Option<String>,
    /// What a press on it goes to.
    pub goes: Option<Goes>,
}

/// How many columns a row has beside its name and its trace.
pub(super) const COLUMNS: usize = 6;

/// A figure still to come, and one there is none of.
pub(in crate::shelf) const WAITS: &str = "\u{2026}";
pub(in crate::shelf) const NONE: &str = "\u{2013}";

pub(super) const PULSE_HEADS: [Marked; COLUMNS] = [
    tr_mark!("level"),
    tr_mark!("width"),
    tr_mark!("1/width"),
    tr_mark!("period"),
    tr_mark!("frequency"),
    tr_mark!("duty"),
];

/// An analog channel's figures over a stretch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Totals {
    pub samples: u64,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub mean: Option<f64>,
    pub integral: Option<f64>,
}

impl Totals {
    pub fn of(s: &ChannelStatistics, timebase: Ratio) -> Self {
        Self {
            samples: s.samples,
            min: s.min,
            max: s.max,
            mean: s.mean(),
            integral: (s.measured.units > 0).then(|| s.integral(timebase)),
        }
    }

    pub fn end(&self, goes: Goes) -> Option<f64> {
        match goes {
            Goes::Least => self.min,
            Goes::Greatest => self.max,
            _ => None,
        }
    }
}

/// What was read of a channel at the cursors, or between them.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Read {
    /// An analog channel's value at A, and at B where that is placed.
    Values(Vec<Option<f64>>),
    /// None where a wire has nothing there.
    Between(Option<Between>),
    /// The pulse of a wire that A lies in; None where nothing is recorded.
    Pulse(Option<Box<PulseFigures>>),
    Failed(String),
}

pub(super) fn cell(says: impl Into<Unsaid>) -> Cell {
    Cell {
        says: says.into(),
        wide: 1,
        title: None,
        goes: None,
    }
}

fn wide(says: impl Into<Unsaid>, wide: usize) -> Cell {
    Cell { wide, ..cell(says) }
}

pub(in crate::shelf) fn is_wire(c: &ChannelInfo) -> bool {
    matches!(c.kind, ChannelKind::Digital)
}

/// The heads over the analog channels `of`, from A to B or at A alone.
pub(super) fn analog_heads<'c>(
    of: impl IntoIterator<Item = &'c ChannelInfo>,
    both: bool,
) -> Vec<Unsaid> {
    if !both {
        return vec![tr_mark!("at A").into()];
    }
    let mut totals: Vec<&str> = Vec::new();
    for (name, _) in of.into_iter().filter_map(|c| total_name(&c.unit)) {
        if !totals.contains(&name) {
            totals.push(name);
        }
    }
    let heads = [
        tr_mark!("at A"),
        tr_mark!("at B"),
        tr_mark!("least"),
        tr_mark!("greatest"),
        tr_mark!("mean"),
    ];
    let mut heads: Vec<Unsaid> = heads.map(Into::into).into();
    heads.push(totals.join(", ").into());
    heads
}

pub(super) fn digital_heads(falls: bool) -> [Marked; COLUMNS] {
    let turns = if falls {
        tr_mark!("falls")
    } else {
        tr_mark!("rises")
    };
    [
        tr_mark!("edges"),
        turns,
        tr_mark!("shortest"),
        tr_mark!("median"),
        tr_mark!("longest"),
        tr_mark!("clock"),
    ]
}

/// The cells of channel `c`, from A to B where `both`, the periods of a wire from fall to fall
/// where `falls`. What wasn't read has its place.
pub(super) fn cells(
    c: &ChannelInfo,
    (read, totals): (Option<&Read>, Option<&Result<Totals, String>>),
    (both, falls): (bool, bool),
    timebase: Ratio,
) -> Vec<Cell> {
    match read {
        Some(Read::Failed(why)) => vec![wide(why, COLUMNS)],
        Some(Read::Between(None)) => vec![cell(NONE); COLUMNS],
        Some(Read::Between(Some(read))) => between_cells(read, falls, timebase),
        Some(Read::Pulse(read)) => pulse_cells(read.as_deref()),
        Some(Read::Values(at)) => analog_cells(c, Some(at), totals, both),
        None if is_wire(c) => vec![cell(WAITS); COLUMNS],
        None => analog_cells(c, None, totals, both),
    }
}

/// `v`, a value of analog channel `c`.
pub(in crate::shelf) fn shown(c: &ChannelInfo, v: Option<f64>) -> String {
    says(c, v, step(c), &c.unit)
}

/// `v`, what analog channel `c` comes to over time. A code step is no resolution of that: it has the
/// channel's significant figures alone.
pub(in crate::shelf) fn shown_total(c: &ChannelInfo, v: Option<f64>) -> String {
    says(c, v, None, &statistics_names(&c.unit).1)
}

fn says(c: &ChannelInfo, v: Option<f64>, step: Option<f64>, unit: &str) -> String {
    // A recording stores NaN samples as the source had them; no figure says that better than "–".
    let says = v.and_then(|v| format_value(v, step, unit, c.significant.map(u32::from)));
    // Without a unit nothing stands after the figure, a space least of all: it ends its column.
    says.as_deref().map_or(NONE, str::trim_end).to_owned()
}

fn analog_cells(
    c: &ChannelInfo,
    at: Option<&Vec<Option<f64>>>,
    totals: Option<&Result<Totals, String>>,
    both: bool,
) -> Vec<Cell> {
    let digits = c.significant.map(u32::from);
    let value = |v: Option<f64>| cell(shown(c, v));
    let ends = if both { 2 } else { 1 };
    let mut cells: Vec<Cell> = match at {
        Some(at) => at.iter().map(|v| value(*v)).collect(),
        None => vec![cell(WAITS); ends],
    };
    if !both {
        return cells;
    }
    if let Some(&[Some(a), Some(b)]) = at.map(Vec::as_slice) {
        let by = format_difference(a, b, step(c), &c.unit, digits);
        cells[1].title =
            by.map(|by| tr!("\u{394} {difference} from A", difference = by.trim_end()));
    }
    let totalled = total_name(&c.unit);
    match totals {
        None => {
            cells.extend(vec![cell(WAITS); 3]);
            cells.push(cell(if totalled.is_some() { WAITS } else { "" }));
        }
        Some(Err(why)) => cells.push(wide(why, 4)),
        Some(Ok(s)) => {
            let placed = |v: Option<f64>, goes| {
                let cell = value(v);
                let goes = (cell.says != NONE).then_some(goes);
                Cell { goes, ..cell }
            };
            cells.extend([placed(s.min, Goes::Least), placed(s.max, Goes::Greatest)]);
            let of = tr_n!(
                s.samples,
                "of {n} sample",
                "of {n} samples",
                n = format_count(s.samples as i64)
            );
            cells.push(Cell {
                title: Some(of),
                ..value(s.mean)
            });
            cells.push(cell(match totalled {
                Some(_) => shown_total(c, s.integral),
                None => String::new(),
            }));
        }
    }
    cells
}

fn between_cells(read: &Between, falls: bool, timebase: Ratio) -> Vec<Cell> {
    if let Some(high) = read.stays {
        let stays = if high {
            tr_mark!("stays high")
        } else {
            tr_mark!("stays low")
        };
        return vec![wide(stays, COLUMNS)];
    }
    let mut cells = vec![
        cell(format_count(read.edges as i64)),
        cell(format_count(read.starts as i64)),
    ];
    let Some(periods) = &read.periods else {
        let few = if falls {
            tr_mark!("fewer than two falling edges")
        } else {
            tr_mark!("fewer than two rising edges")
        };
        cells.push(wide(few, 4));
        return cells;
    };
    let interval = |ticks| cell(format_source_interval(ticks, timebase, read.m));
    let note = clock_note(periods);
    let median = match periods.source_median {
        Some(median) => interval(median),
        None => Cell {
            title: Some(note.clone()),
            ..cell(NONE)
        },
    };
    let clock = format_clock_rate(periods, timebase, read.m);
    cells.extend([
        Cell {
            goes: Some(Goes::Shortest),
            ..interval(periods.source_min)
        },
        median,
        Cell {
            goes: Some(Goes::Longest),
            ..interval(periods.source_max)
        },
        Cell {
            title: Some(note),
            ..cell(clock.as_deref().unwrap_or(NONE))
        },
    ]);
    cells
}

fn pulse_cells(p: Option<&PulseFigures>) -> Vec<Cell> {
    let Some(p) = p else {
        return vec![wide(tr_mark!("not recorded here"), COLUMNS)];
    };
    let mut cells = vec![cell(p.level)];
    let Some(inverse) = &p.inverse_width else {
        cells.push(wide(p.width_said().into_owned(), COLUMNS - 1));
        return cells;
    };
    cells.extend([cell(p.width_said().into_owned()), cell(inverse.clone())]);
    let some = |figure: &Option<String>| cell(figure.as_deref().unwrap_or(NONE));
    match &p.period {
        Some(period) => cells.extend([cell(period.clone()), some(&p.frequency), some(&p.duty)]),
        None => cells.extend(vec![cell(""); 3]),
    }
    cells
}

/// What stands under a row's name: that its unit isn't known, or how many of its gaps the stretch
/// meets, so that neither its edges nor its periods read as whole.
pub(super) fn note(c: &ChannelInfo, read: Option<&Read>) -> String {
    match read {
        Some(Read::Between(Some(Between { gaps, .. }))) if *gaps > 0 => {
            let n = *gaps as u64;
            tr_n!(
                n,
                "{n} gap in span",
                "{n} gaps in span",
                n = format_count(n as i64)
            )
        }
        _ if !is_wire(c) && c.unit.is_empty() => tr!("no unit").into(),
        _ => String::new(),
    }
}

/// The row of channel `c` in words, each figure after its column's head and before what it says on
/// hover: a name on its own tells who can't see the heads nothing.
pub(super) fn said(
    (name, c): (&str, &ChannelInfo),
    (cells, note): (&[Cell], &str),
    (both, falls): (bool, bool),
) -> String {
    let heads: Vec<Unsaid> = match (is_wire(c), both) {
        (false, both) => analog_heads([c], both),
        (true, true) => digital_heads(falls).map(Into::into).into(),
        (true, false) => PULSE_HEADS.map(Into::into).into(),
    };
    let mut parts = vec![name.to_owned()];
    let mut column = 0;
    for cell in cells.iter() {
        let head = heads.get(column).filter(|_| cell.wide == 1);
        column += cell.wide;
        if cell.says.is_empty() {
            continue;
        }
        parts.push(match head {
            Some(head) => format!("{} {}", head.said(), cell.says.said()),
            None => cell.says.said().to_owned(),
        });
        parts.extend(cell.title.clone());
    }
    if !note.is_empty() {
        parts.push(note.to_owned());
    }
    parts.join(", ")
}

/// How many samples or periods a row's figures are of, and what else there is to say of its clock.
pub(super) fn counted(
    read: Option<&Read>,
    totals: Option<&Result<Totals, String>>,
) -> (Option<u64>, Option<String>) {
    match (read, totals) {
        (Some(Read::Between(Some(Between { periods, .. }))), _) => {
            let note = periods.filter(|p| p.used != p.count);
            (periods.map(|p| p.count), note.map(|p| clock_note(&p)))
        }
        (_, Some(Ok(totals))) => (Some(totals.samples), None),
        _ => (None, None),
    }
}

/// The widest a figure of so many digits gets, with the widest prefix of its unit, whichever of its
/// digits the point stands after.
fn widest(digits: usize, unit: &str) -> String {
    format!("{}.{NBSP}{unit}", "8".repeat(digits.max(3)))
}

fn digits(figure: &str) -> usize {
    figure.chars().filter(char::is_ascii_digit).count()
}

/// The widest a figure of analog channel `c` gets, whose values lie in `range`: the digits of the
/// value furthest from 0, or its significant figures before the range is in, and a prefix.
fn widest_value(
    c: &ChannelInfo,
    range: Option<ValueRange>,
    step: Option<f64>,
    unit: &str,
) -> String {
    let own = c.significant.map(u32::from);
    let furthest = range.map(|r| r.lo.abs().max(r.hi.abs()));
    let figure = furthest.and_then(|v| format_value(v, step, "", own));
    let digits = figure.map_or(own.unwrap_or(4) as usize, |f| digits(&f));
    let sign = match range {
        Some(r) if r.lo >= 0.0 => String::new(),
        _ => MINUS.into(),
    };
    format!("{sign}{}", widest(digits, &format!("m{unit}")))
}

/// The widest that what analog channel `c` comes to over time gets, of values that are never below 0
/// or may be.
pub(in crate::shelf) fn widest_total(c: &ChannelInfo, below: bool) -> String {
    let widest = widest_value(c, None, None, &statistics_names(&c.unit).1);
    match widest.strip_prefix(MINUS) {
        Some(widest) if !below => widest.to_owned(),
        _ => widest,
    }
}

/// The widest each column of an analog channel gets, from A to B or at A alone.
pub(super) fn widest_analog(c: &ChannelInfo, range: Option<ValueRange>, both: bool) -> Vec<String> {
    let value = widest_value(c, range, step(c), &c.unit);
    if !both {
        return vec![value];
    }
    let total = total_name(&c.unit).map(|(_, unit)| widest_value(c, None, None, &unit));
    let mut all = vec![value; 5];
    all.push(total.unwrap_or_default());
    all
}

/// The widest each column of a wire gets over at most `long` ticks, `m` of which one of its
/// source's lasts: from A to B but for counts past a million, or of the pulse a cursor lies in.
pub(super) fn widest_wire(long: i64, timebase: Ratio, m: Ratio, both: bool) -> Vec<String> {
    let own = i128::from(long) * i128::from(m.den()) / i128::from(m.num());
    let own = i64::try_from(own).unwrap_or(i64::MAX).max(1);
    let period = widest(digits(&format_source_interval(own, timebase, m)), "ms");
    // Its last digit is sure to a tick of those it is worked out over: it may have one more than
    // their number has.
    let rate = widest(own.to_string().len() + 1, "MHz");
    let count = || "888,888".to_owned();
    if both {
        return vec![
            count(),
            count(),
            period.clone(),
            period.clone(),
            period,
            rate,
        ];
    }
    let duty = format_duty((own - 1).max(1), own.max(2));
    vec![
        tr!("high").into(),
        period.clone(),
        rate.clone(),
        period,
        rate,
        duty,
    ]
}
