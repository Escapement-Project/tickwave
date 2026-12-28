//! CSV files with a column of times: Saleae Logic 2's digital and analog exports, and any other
//! table laid out as they are, such as most oscilloscopes and simulators write.
//!
//! The table is the first line that starts with a number and holds another, or a level, and every
//! line after it. Text beside them, and empty cells before them, are fine. Commas, semicolons or
//! tabs part its cells; with the last two, a number may have a decimal comma. The line before it
//! names the columns, and a line of units may come between. Its times are in the column headed
//! "time", or the first. Other lines before the table say nothing of the capture that is read here,
//! and go into the recording's source as they are.
//!
//! An error names a cell by its row and column from 1, the row being the line of the file, as a
//! spreadsheet counts them.
//!
//! One tick is one unit of the last decimal place any time is written to, 1 ps at the finest, and
//! tick 0 is the first row. A row says what each channel holds from its time on, so the recording
//! ends a tick after the last one, or where the last analog sample does.
//!
//! - A column that holds only 0, 1, x and z is digital, unless its header gives a unit such as V,
//!   whether a row comes at every sample or only where a level changes. An x or a z is a gap, and
//!   the level holds at an empty cell. A column with one between two filled cells gives its changes
//!   alone, so its last level holds to the end of the table. In any other, empty cells after the
//!   last filled one say that the column ended there: nothing is known after it, and
//!   [`Sheet::ended`] names it.
//! - One that holds other numbers is analog. Its samples are the rows it has a number in, which
//!   have to lie evenly in time: the period is the one between them where that is a whole number
//!   of ticks throughout, or the simplest that puts every sample within a tick of its row's time,
//!   as times written rounded need. The values are kept exactly as written: as whole numbers of
//!   the largest step that gives them all, or as 64-bit floats where they have too many digits.
//! - One that holds text is left out.
//!
//! The file is read twice: for what each column is, and for its values, which are held in memory.

use std::collections::{BTreeMap, HashSet};
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;

use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Exact, Grid, IntCoding, Ratio, Recording, Samples, Source,
    SourceFormat,
};
use escapement_tickwave_format::record::MAX_CHANNELS;

use crate::capture::Offered;
use crate::input::{self, Input, in_order};
use crate::levels::{Bit, Known, Level};
use crate::text::Text;

pub use crate::sigrok::{Import, Skipped};

/// The format's name in a recording's source.
pub const FORMAT: &str = "csv";

/// The most decimal places of a second a tick is taken to: 1 ps. A time computed in floating point
/// is written to more, which are its rounding and no instrument's.
const FINEST: i32 = 12;

/// Every tick lies below this (FORMAT.md, "Times").
const TICKS: i128 = 1 << 53;

/// The most of the lines before the table that the recording's source keeps, in bytes.
const PREAMBLE: usize = 1 << 12;

/// The most columns of a table that is read: four times the channels a recording holds.
const WIDEST: usize = 4 * MAX_CHANNELS;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("row {row}, column {column}: {message}")]
    Cell {
        row: u64,
        column: usize,
        message: String,
    },
    #[error("no row starts with a time, as a number, and holds a value after it")]
    NoTable,
}

/// What is wrong with the cell in `row`, from 1, at place `at`, from 0.
fn wrong(row: u64, at: usize, message: impl Into<String>) -> Error {
    Error::Cell {
        row,
        column: at + 1,
        message: message.into(),
    }
}

/// `cell`, which is where a time belongs, in the words an error says it in.
fn no_time(cell: &[u8]) -> String {
    if cell.is_empty() {
        return "no time in a row that needs one".to_owned();
    }
    let shown = shown(cell);
    format!("{shown:?} is no time, which is a number, such as 0.0015")
}

/// As much of a cell as an error shows.
fn shown(cell: &[u8]) -> String {
    decoded(&cell[..cell.len().min(32)])
}

/// A CSV file read through: its channels, with the values of those taken.
pub struct Sheet {
    file_name: String,
    timebase: Ratio,
    length: i64,
    begin_s: f64,
    extra: BTreeMap<String, String>,
    channels: Vec<Taken>,
    skipped: Vec<Skipped>,
}

struct Taken {
    name: String,
    data: Data,
}

enum Data {
    /// With the tick of its last cell, where a level ends there and the table goes on.
    Digital(Known, Option<i64>),
    Analog(Even),
}

/// An analog column whose samples lie evenly in time.
struct Even {
    unit: String,
    first: i64,
    period: Ratio,
    count: u64,
    /// Empty where only the count is wanted.
    values: Arc<[f64]>,
    /// The step the values are whole numbers of, where they are kept as those.
    step: Option<(IntCoding, f64)>,
}

/// Reads a CSV file.
pub fn read(path: &Path) -> Result<Import, Error> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let sheet = Sheet::read(&*input::map(path)?, &name, None)?;
    Ok(Import {
        recording: sheet.recording(),
        skipped: sheet.skipped,
    })
}

impl Sheet {
    /// Reads a file: every channel of it, or those `wanted`. `file_name` goes into the recording's
    /// source.
    pub fn read(
        input: &dyn Input,
        file_name: &str,
        wanted: Option<&HashSet<&str>>,
    ) -> Result<Self, Error> {
        let mut text = Text::new(in_order(input));
        let layout = Layout::find(&mut text)?;
        let survey = Survey::of(&mut text, &layout)?;
        let places = survey.places();
        let mut columns: Vec<Column> = (layout.columns.iter().zip(&survey.kinds))
            .map(|(c, kind)| match kind {
                Kind::Digital if wanted.is_none_or(|w| w.contains(c.name.as_str())) => {
                    Column::Digital(Levels::default())
                }
                Kind::Analog { .. } if wanted.is_none_or(|w| w.contains(c.name.as_str())) => {
                    Column::Analog(Fit::default(), Vec::new())
                }
                _ => Column::Left,
            })
            .collect();

        let mut text = Text::new(in_order(input));
        Layout::find(&mut text)?;
        let mut first = None;
        let mut now = 0;
        let mut levels = 0;
        rows(&mut text, &layout, &mut |row, time, cells| {
            let at = time.ticks(places);
            let first = *first.get_or_insert(at);
            let tick = at - first;
            if !(0..TICKS).contains(&tick) {
                let message = "a time further from the first than 2^53 ticks";
                return Err(wrong(row, layout.time, message));
            }
            now = tick as i64;
            if let Cells::Levels(..) = cells {
                levels = now;
            }
            take(&mut columns, &layout, now, cells);
            Ok(())
        })?;

        let mut length = now + 1;
        let mut channels = Vec::new();
        let mut skipped = layout.skipped;
        for ((column, kind), about) in columns.into_iter().zip(&survey.kinds).zip(layout.columns) {
            let data = match (column, kind) {
                (Column::Digital(column), _) => {
                    let data = column.finish(now, levels);
                    data.ok_or("never 0 or 1".to_owned())
                }
                (Column::Analog(fit, values), Kind::Analog { most, .. }) => {
                    fit.even().map(|(first, period)| {
                        Data::Analog(Even {
                            unit: about.unit,
                            first,
                            period,
                            count: values.len() as u64,
                            step: step(&values, *most),
                            values: values.into(),
                        })
                    })
                }
                (_, Kind::Unread(row, cell)) => Err(format!(
                    "{cell:?} in row {row}, column {} is no level and no number",
                    about.at + 1
                )),
                // A last column with no name and nothing in it is a line's last comma.
                (_, Kind::Empty) if about.unnamed => continue,
                (_, Kind::Empty) => Err("never given a value".to_owned()),
                (_, Kind::Digital | Kind::Analog { .. }) => continue,
            };
            match data {
                Ok(data) => {
                    if let Data::Analog(a) = &data {
                        let end = a.end().ok_or_else(|| {
                            let message = "its last sample ends past 2^53 ticks";
                            wrong(survey.rows, about.at, message)
                        })?;
                        length = length.max(end);
                    }
                    let name = about.name;
                    channels.push(Taken { name, data });
                }
                Err(reason) => skipped.push(Skipped {
                    name: about.name,
                    reason,
                }),
            }
        }

        let timebase = Ratio::integer(10u64.pow(places as u32)).expect("a power of ten");
        let mut extra = BTreeMap::new();
        extra.insert("time column".to_owned(), layout.time_name);
        if !layout.preamble.is_empty() {
            extra.insert("header".to_owned(), layout.preamble);
        }
        if survey.finest > places {
            let written = format!("to {} decimal places of a second", survey.finest);
            extra.insert("times written".to_owned(), written);
        }
        Ok(Self {
            file_name: file_name.to_owned(),
            timebase,
            length,
            begin_s: first.unwrap_or(0) as f64 / timebase.num() as f64,
            extra,
            channels,
            skipped,
        })
    }

    /// The channels it offers.
    pub fn channels(&self) -> impl Iterator<Item = Offered> {
        self.channels.iter().map(|c| match &c.data {
            Data::Digital(known, _) => Offered {
                name: c.name.clone(),
                analog: false,
                count: Some(known.count),
                unit: None,
            },
            Data::Analog(a) => Offered {
                name: c.name.clone(),
                analog: true,
                count: Some(a.count),
                unit: Some(a.unit.clone()),
            },
        })
    }

    /// What it leaves out, and why.
    pub fn skipped(&self) -> &[Skipped] {
        &self.skipped
    }

    /// The digital channels that end before the table does, each with the time of its last cell in
    /// seconds from the first row.
    pub fn ended(&self) -> impl Iterator<Item = (&str, f64)> {
        let per_s = self.timebase.num() as f64;
        self.channels.iter().filter_map(move |c| match c.data {
            Data::Digital(_, Some(at)) => Some((&*c.name, at as f64 / per_s)),
            _ => None,
        })
    }

    /// The channels taken. Every recording it gives shares the values it holds.
    pub fn recording(&self) -> Recording {
        let channel = |c: &Taken| Channel {
            name: c.name.clone(),
            source_name: c.name.clone(),
            source: 0,
            data: match &c.data {
                Data::Digital(known, _) => ChannelData::Digital(known.digital()),
                Data::Analog(a) => ChannelData::Analog(a.analog()),
            },
            shaping: Default::default(),
        };
        Recording {
            timebase: self.timebase,
            length: self.length,
            channels: self.channels.iter().map(channel).collect(),
            derived: Vec::new(),
            sources: vec![Source {
                files: vec![self.file_name.clone()],
                begin_s: Some(self.begin_s),
                extra: self.extra.clone(),
                ..Source::new(SourceFormat::Other(FORMAT.to_owned()), self.timebase)
            }],
        }
    }
}

impl Even {
    /// The tick its last sample's period ends by, or None past what a recording holds.
    fn end(&self) -> Option<i64> {
        let grid = Grid::new(self.period, None).expect("`Fit::even` gives a period with a grid");
        let end = -grid.floor(
            -(grid.start(grid.first_run(self.first, 0))
                + grid.step() as i128 * i128::from(self.count)),
        );
        (i128::from(end) < TICKS).then_some(end)
    }

    fn analog(&self) -> Analog {
        let values = Values {
            values: Arc::clone(&self.values),
            at: 0,
        };
        Analog {
            unit: self.unit.clone(),
            first: self.first,
            phase: None,
            period: self.period,
            count: self.count,
            breaks: Vec::new(),
            lost_before: 0,
            lost_after: 0,
            significant: None,
            samples: match self.step {
                Some((coding, per)) => Samples::I64(
                    coding,
                    Box::new(values.map(move |v| (v * per).round() as i64)),
                ),
                None => Samples::F64(Box::new(values)),
            },
        }
    }
}

/// Values held for every pass over them.
struct Values {
    values: Arc<[f64]>,
    at: usize,
}

impl Iterator for Values {
    type Item = f64;

    fn next(&mut self) -> Option<f64> {
        let v = *self.values.get(self.at)?;
        self.at += 1;
        Some(v)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.values.len() - self.at;
        (left, Some(left))
    }
}

/// The decimal places values are kept to as whole numbers, at most.
const MOST_PLACES: i32 = 9;

/// The largest step that every one of `values`, written to `places` decimal places, is a whole
/// number of, as a coding of those numbers and how many steps make 1. None where they need more
/// than 32 bits at their last decimal place, or have more places than `MOST_PLACES`: a float then
/// holds what was written as well.
fn step(values: &[f64], places: i32) -> Option<(IntCoding, f64)> {
    if places > MOST_PLACES {
        return None;
    }
    // Below 2^31 of its last place, a decimal comes back from its float exactly.
    let per = 10f64.powi(places);
    let mut common = 0u64;
    let mut most = 0u64;
    for v in values {
        let code = (v * per).round().abs();
        if code >= 2f64.powi(31) {
            return None;
        }
        let code = code as u64;
        most = most.max(code);
        common = gcd(code, common);
    }
    let common = common.max(1);
    let den = 10u64.pow(places as u32);
    let by = gcd(common, den);
    let scale = Exact::new((common / by) as i64, (den / by) as i64).expect("a positive term");
    let bits = 65 - (most / common).leading_zeros() as u8;
    let coding = IntCoding::new(bits, true).with_scale((scale != Exact::ONE).then_some(scale));
    Some((coding, per / common as f64))
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// A column's values as they are read.
enum Column {
    Digital(Levels),
    Analog(Fit, Vec<f64>),
    /// Not taken.
    Left,
}

impl Column {
    fn push(&mut self, tick: i64, cell: &[u8], comma: bool) {
        match self {
            Self::Digital(levels) => levels.push(tick, cell),
            Self::Analog(fit, values) => {
                if let Some(n) = Number::parse(cell, comma) {
                    fit.push(tick);
                    values.push(n.value());
                }
            }
            Self::Left => {}
        }
    }
}

/// Gives each of `columns` its cell of the row at `tick`, but a digital one no level it has already.
fn take(columns: &mut [Column], layout: &Layout, tick: i64, cells: Cells<'_>) {
    let columns = columns.iter_mut().zip(&layout.columns);
    match cells {
        Cells::All(cells) => {
            for (column, about) in columns {
                column.push(tick, cells[about.at], layout.comma());
            }
        }
        Cells::Levels(before, cells) => {
            for (column, about) in columns {
                let (was, is) = (before[about.at - 1], &cells[about.at - 1]);
                if was != *is || !matches!(column, Column::Digital(_)) {
                    column.push(tick, &is[1..], layout.comma());
                }
            }
        }
    }
}

/// A digital column's levels, and what its empty cells say of where it ends.
#[derive(Default)]
struct Levels {
    bit: Bit,
    /// The tick of the last cell filled.
    given: Option<i64>,
    /// An empty cell has come after a filled one.
    paused: bool,
    /// A filled cell has come after such an empty one: the column gives its changes alone.
    changes: bool,
}

impl Levels {
    fn push(&mut self, tick: i64, cell: &[u8]) {
        // Rows at one time come to the last of them.
        if let Some(given) = self.given
            && self.bit.touched
            && tick > given
        {
            self.bit.commit(given, true);
        }
        if cell.is_empty() {
            self.paused = self.given.is_some();
            return;
        }
        self.changes |= self.paused;
        self.bit.pending = level(cell).flatten();
        self.bit.touched = true;
        self.given = Some(tick);
    }

    /// The channel, in a table whose last row is at tick `last`, and the last that `Cells::Levels`
    /// gave at `levels`; None where its level is never known.
    fn finish(mut self, last: i64, levels: i64) -> Option<Data> {
        let given = self.given.unwrap_or(0);
        if self.bit.touched {
            self.bit.commit(given, true);
        }
        let given = given.max(levels);
        let end = if self.changes { last } else { given };
        let ended = (end < last && self.bit.level.is_some()).then_some(end);
        let known = self.bit.finish(end + 1)?;
        Some(Data::Digital(known, ended))
    }
}

/// The level a cell gives, or None where it is no level.
fn level(cell: &[u8]) -> Option<Level> {
    match cell {
        b"0" => Some(Some(false)),
        b"1" => Some(Some(true)),
        b"" | b"x" | b"X" | b"z" | b"Z" => Some(None),
        _ => None,
    }
}

/// A decimal number as written: `digits / 10^places`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Number {
    negative: bool,
    digits: u64,
    places: i32,
}

impl Number {
    /// `cell` as a number, with a decimal point, or where `comma` says so a comma. Digits past the
    /// 18th significant one are dropped.
    fn parse(cell: &[u8], comma: bool) -> Option<Self> {
        let (negative, rest) = match cell {
            [b'-', rest @ ..] => (true, rest),
            [b'+', rest @ ..] => (false, rest),
            rest => (false, rest),
        };
        let mut digits = 0u64;
        let mut places = 0i32;
        let mut any = false;
        let mut pointed = false;
        let mut at = 0;
        while let Some(&b) = rest.get(at) {
            match b {
                b'0'..=b'9' => {
                    any = true;
                    if digits < 10u64.pow(17) {
                        digits = digits * 10 + u64::from(b - b'0');
                        places += i32::from(pointed);
                    } else {
                        places -= i32::from(!pointed);
                    }
                }
                b'.' if !pointed => pointed = true,
                b',' if comma && !pointed => pointed = true,
                b'e' | b'E' if any => {
                    let exponent = std::str::from_utf8(&rest[at + 1..]).ok()?;
                    let exponent: i16 = exponent.parse().ok()?;
                    places -= i32::from(exponent);
                    break;
                }
                _ => return None,
            }
            at += 1;
        }
        any.then_some(Self {
            negative,
            digits,
            places,
        })
    }

    /// The float nearest to it.
    fn value(self) -> f64 {
        // Both terms are exact, so the one rounding is the quotient's.
        let v = if self.digits < 1 << 53 && (0..=22).contains(&self.places) {
            self.digits as f64 / 10f64.powi(self.places)
        } else {
            let written = format!("{}e{}", self.digits, -self.places);
            written.parse().expect("a number written as Rust reads one")
        };
        if self.negative { -v } else { v }
    }

    /// Itself in units of `10^-places`, the nearest whole number of them. Past what a tick can
    /// hold, some number that is past it too.
    fn ticks(self, places: i32) -> i128 {
        let digits = i128::from(self.digits);
        let n = match places - self.places {
            0 => digits,
            up @ 1..=20 => digits * 10i128.pow(up as u32),
            down @ -20..=-1 => {
                let by = 10i128.pow(-down as u32);
                (digits + by / 2) / by
            }
            21.. if digits != 0 => i128::MAX / 4,
            _ => 0,
        };
        if self.negative { -n } else { n }
    }
}

/// The even spacing of a column's samples, found as their times come.
#[derive(Default)]
struct Fit {
    count: u64,
    first: i64,
    last: i64,
    /// The time between the first two, and whether every two since lie as far apart.
    step: i64,
    exact: bool,
    /// The least and most a period can be for every sample to lie within half a tick of its time,
    /// counted from the first's, and within a tick.
    half: Bounds,
    whole: Bounds,
}

struct Bounds {
    least: f64,
    most: f64,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            least: 1.0,
            most: f64::INFINITY,
        }
    }
}

impl Fit {
    fn push(&mut self, tick: i64) {
        match self.count {
            0 => self.first = tick,
            1 => {
                self.step = tick - self.last;
                self.exact = true;
            }
            _ => self.exact &= tick - self.last == self.step,
        }
        if self.count > 0 {
            let (n, k) = ((tick - self.first) as f64, self.count as f64);
            for (bounds, off) in [(&mut self.half, 0.5), (&mut self.whole, 1.0)] {
                bounds.least = bounds.least.max((n - off) / k);
                bounds.most = bounds.most.min((n + off) / k);
            }
        }
        self.last = tick;
        self.count += 1;
    }

    /// The first sample's tick and the period, or why there is none.
    fn even(&self) -> Result<(i64, Ratio), String> {
        if self.count <= 1 {
            return Ok((self.first, Ratio::ONE));
        }
        if self.exact
            && let Ok(step) = u64::try_from(self.step)
            && let Some(period) = Ratio::integer(step)
        {
            return Ok((self.first, period));
        }
        for bounds in [&self.half, &self.whole] {
            if let Some(period) = simplest(bounds.least, bounds.most)
                && Grid::new(period, None).is_some()
            {
                return Ok((self.first, period));
            }
        }
        Err(if self.last - self.first < self.count as i64 - 1 {
            "its samples come closer together than its times are written to".to_owned()
        } else {
            "its samples do not lie evenly in time, and an analog channel's have to".to_owned()
        })
    }
}

/// The ratio of least terms from `least` to `most`, both 1 or more; None for none, or one whose
/// terms pass what they can be.
fn simplest(mut least: f64, mut most: f64) -> Option<Ratio> {
    if least > most || !most.is_finite() {
        return None;
    }
    // Down their continued fractions while they agree, then back up.
    let mut wholes = Vec::new();
    loop {
        let whole = least.floor();
        if whole >= 2f64.powi(53) || wholes.len() > 64 {
            return None;
        }
        if whole == least || whole + 1.0 <= most {
            wholes.push(least.ceil() as u64);
            break;
        }
        wholes.push(whole as u64);
        (least, most) = (1.0 / (most - whole), 1.0 / (least - whole));
    }
    let (mut num, mut den) = (wholes.pop()?, 1u64);
    while let Some(whole) = wholes.pop() {
        (num, den) = (whole.checked_mul(num)?.checked_add(den)?, num);
    }
    Ratio::new(num, den)
}

/// What the lines before the table say of it.
struct Layout {
    delimiter: u8,
    /// The cells in a row.
    cells: usize,
    /// The times' column, its header and the power of ten its unit is of a second.
    time: usize,
    time_name: String,
    unit: i32,
    /// The columns of values.
    columns: Vec<About>,
    /// Columns that are left out whatever they hold.
    skipped: Vec<Skipped>,
    preamble: String,
    /// The table's first line.
    start: Vec<u8>,
}

struct About {
    name: String,
    unit: String,
    /// Its place in a row.
    at: usize,
    /// Whether it is the row's last cell, under no header.
    unnamed: bool,
    /// Whether its unit is an analog one, so that a 0 or 1 in it is a number.
    analog: bool,
}

impl About {
    fn new(name: String, unit: &str, at: usize, unnamed: bool) -> Self {
        Self {
            name,
            unit: unit.to_owned(),
            at,
            unnamed,
            analog: is_unit(unit),
        }
    }
}

impl Layout {
    /// Whether a number may have a decimal comma.
    fn comma(&self) -> bool {
        self.delimiter != b','
    }

    /// A time's cell, in seconds.
    fn seconds(&self, cell: &[u8]) -> Option<Number> {
        let time = Number::parse(cell, self.comma())?;
        Some(Number {
            places: time.places - self.unit,
            ..time
        })
    }

    /// Reads to the table's first line, and takes that.
    fn find<R: Read>(text: &mut Text<R>) -> Result<Self, Error> {
        // The lines before it that aren't blank: the last two, and as many from the first as are
        // kept.
        let mut last: [Vec<u8>; 2] = Default::default();
        let mut rows = [0; 2];
        let mut preamble = String::new();
        // The line that comes nearest to a row of the table, for the error where none is one.
        let mut nearly: Option<Nearly> = None;
        let (delimiter, start) = loop {
            let row = text.line();
            let Some((line, _)) = text.line_of_text()? else {
                return Err(nearly.map_or(Error::NoTable, |n| wrong(n.row, n.at, n.message)));
            };
            let line = line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line);
            if line.trim_ascii().is_empty() {
                continue;
            }
            // A line of nothing but numbers and levels first: another reading of its delimiters
            // could take part of it for text.
            let table = [false, true].into_iter().find_map(|text| {
                let mut delimiters = b";\t,".iter().copied();
                delimiters.find(|&delimiter| is_row(line, delimiter, text))
            });
            if let Some(delimiter) = table {
                break (delimiter, line.to_vec());
            }
            if !last[0].is_empty() {
                keep(&mut preamble, &decoded(&last[0]));
            }
            for delimiter in *b";\t," {
                let near = Nearly::of(row, line, delimiter);
                if near.numbers > nearly.as_ref().map_or(0, |n| n.numbers) {
                    nearly = Some(near);
                }
            }
            last.swap(0, 1);
            last[1] = line.to_vec();
            rows = [rows[1], row];
        };
        let table = text.line() - 1;
        let cells = cells(&start, delimiter).count();
        if cells > WIDEST {
            let message = format!("{cells} columns, more than the {WIDEST} that are read");
            return Err(wrong(table, WIDEST, message));
        }
        let [before, nearest] = last.each_ref().map(|l| headings(l, delimiter));
        let fits = |line: &[String]| line.len() + 1 >= cells && line.len() <= cells + 1;
        let (names, units, headed) = if fits(&nearest)
            && fits(&before)
            && time_unit(&nearest[0]).is_some()
            // A unit alone: a name with one in brackets heads the table itself.
            && !is_time(&nearest[0])
            && bracketed(&nearest[0]).is_none_or(|(name, _)| name.is_empty())
            && is_name(&before[0])
        {
            (before, nearest, rows[0])
        } else {
            let headed = !last[1].is_empty() && fits(&nearest);
            for line in &last[..if headed { 1 } else { 2 }] {
                if !line.is_empty() {
                    keep(&mut preamble, &decoded(line));
                }
            }
            if headed {
                (nearest, Vec::new(), rows[1])
            } else {
                (Vec::new(), Vec::new(), table)
            }
        };
        let heading = |at: usize| {
            let name = names.get(at).map_or("", String::as_str);
            let unit = units.get(at).map_or("", String::as_str);
            (name, unit)
        };
        let time = (0..cells).find(|&i| is_time(heading(i).0)).unwrap_or(0);
        let (time_name, own) = heading(time);
        let unit = time_unit(own)
            .or_else(|| time_unit(time_name))
            // A header that says "time" and no unit is in seconds, as Tektronix's `TIME` is.
            .or_else(|| is_time(time_name).then_some(0))
            .ok_or_else(|| {
                let headed_by = match time_name {
                    "" => "the times' column has no header to give their unit".to_owned(),
                    name => format!("the times' column is headed {name:?}, which gives no unit"),
                };
                let message = format!("{headed_by}: a header such as \"Time [s]\" does");
                wrong(headed, time, message)
            })?;
        let mut columns = Vec::new();
        let mut skipped = Vec::new();
        let mut names_taken = HashSet::new();
        for at in (0..cells).filter(|&i| i != time) {
            let (name, own) = heading(at);
            if time_unit(own).or_else(|| time_unit(name)).is_some() {
                skipped.push(Skipped {
                    name: name.to_owned(),
                    reason: "a second column of times".to_owned(),
                });
                continue;
            }
            let unnamed = name.is_empty() && at + 1 == cells;
            let (name, unit) = match bracketed(name) {
                _ if name.is_empty() => (format!("column {}", at + 1), own),
                Some((base, unit)) if own.is_empty() && is_unit(unit) => (base.to_owned(), unit),
                _ => (name.to_owned(), own),
            };
            // Tables name every column for its kind, as `logic`: the place tells them apart.
            let name = if names_taken.insert(name.clone()) {
                name
            } else {
                let mut numbered = format!("{name} (column {})", at + 1);
                while !names_taken.insert(numbered.clone()) {
                    numbered.push('\'');
                }
                numbered
            };
            columns.push(About::new(name, inner(unit), at, unnamed));
        }
        Ok(Self {
            delimiter,
            cells,
            time,
            time_name: match own {
                "" => time_name.to_owned(),
                own => format!("{time_name} {own}"),
            },
            unit,
            columns,
            skipped,
            preamble,
            start,
        })
    }
}

/// A line that is no row of the table, though it holds numbers.
struct Nearly {
    row: u64,
    /// How many cells hold a number.
    numbers: usize,
    /// The place of the cell that is wrong, and what is.
    at: usize,
    message: String,
}

impl Nearly {
    fn of(row: u64, line: &[u8], delimiter: u8) -> Self {
        let number = |cell: &[u8]| Number::parse(cell, delimiter != b',').is_some();
        let numbers = cells(line, delimiter).filter(|cell| number(cell)).count();
        let mut first = cells(line, delimiter).enumerate();
        let given = first.find(|(_, cell)| !cell.is_empty());
        let (at, cell) = given.unwrap_or((0, b""));
        let (at, message) = if number(cell) {
            (at + 1, "no value after the row's time".to_owned())
        } else {
            (at, no_time(cell))
        };
        Self {
            row,
            numbers,
            at,
            message,
        }
    }
}

/// Adds a line to what is kept of the lines before the table, as far as there is room.
fn keep(preamble: &mut String, line: &str) {
    if preamble.len() < PREAMBLE {
        if !preamble.is_empty() {
            preamble.push('\n');
        }
        preamble.push_str(line.trim_end());
        preamble.truncate(preamble.floor_char_boundary(PREAMBLE));
    }
}

/// A line of text, in UTF-8 or, where it isn't, Latin-1, as an instrument writes a µ.
fn decoded(line: &[u8]) -> String {
    match std::str::from_utf8(line) {
        Ok(line) => line.to_owned(),
        Err(_) => line.iter().map(|&b| char::from(b)).collect(),
    }
}

/// A line's cells, without the blanks and quotes around them. One in quotes may hold the
/// delimiter, and a quote written twice.
fn cells(line: &[u8], delimiter: u8) -> impl Iterator<Item = &[u8]> {
    let mut rest = Some(line);
    // Once no quote ends a cell in what is left of the line, none does further on.
    let mut quotes = true;
    std::iter::from_fn(move || {
        let line = rest?;
        let mut from = 0;
        // A tab is a blank too, but where it's the delimiter the cell ends there.
        let first = (line.iter()).position(|&b| b == delimiter || !b.is_ascii_whitespace());
        if let Some(quote) = first.filter(|&at| quotes && line[at] == b'"') {
            // Past the quote that ends it: the first after which the delimiter or the line's end
            // comes. A quote that nothing ends is part of the cell.
            let mut ends = (quote + 1..line.len()).filter(|&i| line[i] == b'"');
            let end = ends.find(|&i| {
                let after = line[i + 1..].iter().find(|b| !matches!(b, b' ' | b'\r'));
                after.is_none_or(|&b| b == delimiter)
            });
            quotes = end.is_some();
            from = end.map_or(0, |i| i + 1);
        }
        let end = line[from..].iter().position(|&b| b == delimiter);
        let cell = match end {
            Some(n) => {
                rest = Some(&line[from + n + 1..]);
                &line[..from + n]
            }
            None => {
                rest = None;
                line
            }
        };
        Some(match cell.trim_ascii() {
            [b'"', within @ .., b'"'] => within.trim_ascii(),
            cell => cell,
        })
    })
}

/// A header line's cells.
fn headings(line: &[u8], delimiter: u8) -> Vec<String> {
    cells(line, delimiter).map(decoded).collect()
}

/// Whether a line is a row of the table: a number, then numbers, levels and empty cells, one of
/// them given, and with `text`, any others too. Empty cells may come before the number.
fn is_row(line: &[u8], delimiter: u8, text: bool) -> bool {
    let mut given = 0;
    for cell in cells(line, delimiter).filter(|cell| !cell.is_empty()) {
        if Number::parse(cell, delimiter != b',').is_some() || (given > 0 && level(cell).is_some())
        {
            given += 1;
        } else if given == 0 || !text {
            return false;
        }
    }
    given >= 2
}

/// The inside of a unit written in brackets.
fn inner(unit: &str) -> &str {
    let bare = |open, close| unit.strip_prefix(open)?.strip_suffix(close);
    bare('(', ')')
        .or_else(|| bare('[', ']'))
        .unwrap_or(unit)
        .trim()
}

/// A header's name and the unit in brackets after it.
fn bracketed(name: &str) -> Option<(&str, &str)> {
    let open = name.rfind(['(', '['])?;
    let unit = &name[open..];
    (inner(unit) != unit).then(|| (name[..open].trim(), inner(unit)))
}

/// Whether what a header has in brackets is an analog unit, and not part of a channel's name.
fn is_unit(unit: &str) -> bool {
    let base = unit.strip_prefix(['m', 'u', 'µ', 'μ', 'k', 'n']);
    [Some(unit), base].into_iter().flatten().any(|u| {
        "V A W Ohm Ω dB dBV dBm °C Hz %".split(' ').any(|w| w == u)
            || is_one(u, "volt volts amp amps ampere watt")
    })
}

/// Whether `word` is one of `words`, parted by spaces, in any case.
fn is_one(word: &str, words: &str) -> bool {
    words.split(' ').any(|w| word.eq_ignore_ascii_case(w))
}

fn is_name(heading: &str) -> bool {
    !heading.is_empty() && Number::parse(heading.as_bytes(), false).is_none()
}

/// A header's words, such as `time` and `ns` in `time_ns`. Any character past ASCII counts as a
/// letter, as the µ of `µs` is.
fn words(heading: &str) -> impl DoubleEndedIterator<Item = &str> {
    let parts = |c: char| c.is_ascii() && !c.is_ascii_alphabetic();
    heading.split(parts).filter(|w| !w.is_empty())
}

fn is_time(heading: &str) -> bool {
    let word = words(heading).next();
    word.is_some_and(|w| is_one(w, "time times timestamp"))
}

/// The power of ten a unit of time is of a second, from the unit, or a header that ends with one:
/// in brackets, or after the word for time.
fn time_unit(heading: &str) -> Option<i32> {
    let unit = match bracketed(heading) {
        Some((_, unit)) => unit,
        None if is_time(heading) => words(heading).next_back()?,
        None => heading,
    };
    // `ms` and `Ms` are told apart by no one who writes a header.
    (TIME_UNITS.iter())
        .find(|(_, names)| is_one(unit, names))
        .map(|&(places, _)| places)
}

/// Units of time by the names headers give them, each with the power of ten it is of a second.
const TIME_UNITS: [(i32, &str); 5] = [
    (0, "s sec secs second seconds"),
    (-3, "ms msec millisecond milliseconds"),
    (-6, "us µs μs usec microsecond microseconds"),
    (-9, "ns nsec nanosecond nanoseconds"),
    (-12, "ps psec picosecond picoseconds"),
];

/// What `rows` gives each row to: its number, its time in seconds, and its cells.
type Row<'a> = dyn FnMut(u64, Number, Cells<'_>) -> Result<(), Error> + 'a;

enum Cells<'a> {
    /// Every cell.
    All(&'a [&'a [u8]]),
    /// Those after the time, in a row where they are all a bare 0 or 1, as they were in the row
    /// before it: that row's, then its own, each with the delimiter before it.
    Levels(&'a [[u8; 2]], &'a [[u8; 2]]),
}

/// Gives `row` each row of the table from the one `layout` holds.
fn rows<R: Read>(text: &mut Text<R>, layout: &Layout, row: &mut Row<'_>) -> Result<(), Error> {
    let mut previous: Option<Number> = None;
    // The last row's levels, where it held nothing else after its time.
    let mut before: Vec<[u8; 2]> = Vec::new();
    let mut take = |line: u64, bytes: &[u8], ended: bool| {
        let levels = levels(bytes, layout);
        if let Some((time, now)) = levels
            && now.len() == before.len()
            && previous.is_some_and(|p| !time.before(p))
        {
            previous = Some(time);
            row(line, time, Cells::Levels(&before, now))?;
            before.copy_from_slice(now);
            return Ok(());
        }
        before.clear();
        if let Some((_, now)) = levels {
            before.extend_from_slice(now);
        }
        // Room for the row's cells, kept nowhere past it: they borrow the line.
        let mut held = [&b""[..]; 64];
        let mut more = Vec::new();
        let all: &mut [&[u8]] = if layout.cells <= held.len() {
            &mut held[..layout.cells]
        } else {
            more.resize(layout.cells, &b""[..]);
            &mut more
        };
        let mut n = 0;
        for cell in cells(bytes, layout.delimiter) {
            match all.get_mut(n) {
                Some(place) => *place = cell,
                None if cell.is_empty() => {}
                None => {
                    let shown = shown(cell);
                    let message = format!("{shown:?} is past the table's {} columns", layout.cells);
                    return Err(wrong(line, n, message));
                }
            }
            n += 1;
        }
        if !ended && n < layout.cells {
            let message = "the file ends inside a row, so it may be cut off";
            return Err(wrong(line, n - 1, message));
        }
        let cell = all[layout.time];
        let time = (layout.seconds(cell)).ok_or_else(|| wrong(line, layout.time, no_time(cell)))?;
        if let Some(p) = previous
            && time.before(p)
        {
            let message = "a time before the one in the row above";
            return Err(wrong(line, layout.time, message));
        }
        previous = Some(time);
        row(line, time, Cells::All(all))
    };
    take(text.line() - 1, &layout.start, true)?;
    loop {
        let line = text.line();
        let Some((bytes, ended)) = text.line_of_text()? else {
            return Ok(());
        };
        if !bytes.trim_ascii().is_empty() {
            take(line, bytes, ended)?;
        }
    }
}

/// The time and the levels of a row that holds nothing else, as most rows of a digital table do.
/// None for any other, and for one that needs a closer look.
fn levels<'a>(line: &'a [u8], layout: &Layout) -> Option<(Number, &'a [[u8; 2]])> {
    let at = line.len().checked_sub(2 * (layout.cells - 1))?;
    let (time, levels) = line.split_at(at);
    let (levels, _) = levels.as_chunks();
    // All of them in one go, which takes fewer steps than stopping at the first that isn't.
    let zero = u16::from_le_bytes([layout.delimiter, b'0']);
    let plain = |&pair: &[u8; 2]| u16::from_le_bytes(pair) & !0x100 == zero;
    if layout.time != 0 || !levels.iter().fold(true, |all, pair| all & plain(pair)) {
        return None;
    }
    Some((layout.seconds(time)?, levels))
}

impl Number {
    /// Whether it is less than `other`.
    fn before(self, other: Self) -> bool {
        let places = self.places.max(other.places);
        if places - self.places.min(other.places) <= 20 {
            self.ticks(places) < other.ticks(places)
        } else {
            self.value() < other.value()
        }
    }
}

/// What a column holds.
enum Kind {
    /// No value.
    Empty,
    Digital,
    /// The most decimal places a value is written to.
    Analog {
        most: i32,
    },
    /// A cell that is no value, and its row.
    Unread(u64, String),
}

/// What the first read of the table finds.
struct Survey {
    kinds: Vec<Kind>,
    /// The most decimal places of a second a time is written to.
    finest: i32,
    first: Option<Number>,
    last: Option<Number>,
    /// The table's last row.
    rows: u64,
}

impl Survey {
    fn of<R: Read>(text: &mut Text<R>, layout: &Layout) -> Result<Self, Error> {
        let mut survey = Self {
            kinds: layout.columns.iter().map(|_| Kind::Empty).collect(),
            finest: 0,
            first: None,
            last: None,
            rows: 0,
        };
        rows(text, layout, &mut |row, time, cells| {
            survey.finest = survey.finest.max(time.places);
            survey.first.get_or_insert(time);
            survey.last = Some(time);
            survey.rows = row;
            // A column that took a 0 or a 1 in the row before takes another as it did.
            let Cells::All(cells) = cells else {
                return Ok(());
            };
            for (kind, about) in survey.kinds.iter_mut().zip(&layout.columns) {
                let cell = cells[about.at];
                match kind {
                    Kind::Unread(..) => {}
                    Kind::Empty | Kind::Digital if !about.analog && level(cell).is_some() => {
                        if !cell.is_empty() {
                            *kind = Kind::Digital;
                        }
                    }
                    _ if cell.is_empty() => {}
                    _ => {
                        let before = match kind {
                            Kind::Analog { most } => *most,
                            _ => 0,
                        };
                        *kind = match Number::parse(cell, layout.comma()) {
                            Some(n) => Kind::Analog {
                                most: before.max(n.places),
                            },
                            None => Kind::Unread(row, shown(cell)),
                        };
                    }
                }
            }
            Ok(())
        })?;
        Ok(survey)
    }

    /// The decimal places of a second a tick is taken to: as many as the times are written to, up
    /// to `FINEST`, and as few fewer as let a tick hold them all.
    fn places(&self) -> i32 {
        let mut places = self.finest.min(FINEST);
        if let (Some(first), Some(last)) = (self.first, self.last) {
            while places > 0 && last.ticks(places) - first.ticks(places) >= TICKS {
                places -= 1;
            }
        }
        places
    }
}
