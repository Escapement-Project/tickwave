//! `tickwave edges`: the edges of a few digital channels, each with the level it begins and how long
//! after the one before it comes. `answer` reads them, a batch at a time, and hands each to a `Form`,
//! JSON or text, as it comes: a list of any length takes the same memory.

mod text;

pub use text::says;

use std::io::{self, BufWriter, IsTerminal, Write};
use std::ops::Range;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_look::Unseen;
use escapement_tickwave_view::cursor::{Budget, DigitalCursor, Groups, Merge, Seen};
use escapement_tickwave_view::probe::{find_edge, value_at};
use escapement_tickwave_view::spans::ChannelPlace;
use escapement_tickwave_view::{ChannelInfo, ChannelKind, Error, Recording};
use serde::{Serialize, Serializer};
use tracing::{info, info_span};
use tracing_indicatif::span_ext::IndicatifSpanExt;

use crate::question::{
    self, Last, Named, Opened, Span, Ticks, Unknown, WRITING, Which, bytes, digital, known, past,
    picked, without,
};
use crate::window::within;
use crate::words::{Values, json};
use crate::{EdgesArgs, TARGET};

/// How much is read at a time. Its blocks are left out of the cache, as each is read once.
pub const BATCH: Budget = Budget {
    items: 4096,
    block_bytes: u32::MAX,
    keep: false,
};
/// The rows the text has where `--limit` says nothing.
const ROWS: u64 = 40;

/// The most rows to list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Limit {
    All,
    Rows(u64),
}

pub fn parse_limit(text: &str) -> Result<Limit, String> {
    match text {
        "all" => Ok(Limit::All),
        n => n
            .parse()
            .map(Limit::Rows)
            .map_err(|_| "expected a number of rows, or all".into()),
    }
}

type Question = question::Question<Asked>;

#[derive(Serialize)]
struct Asked {
    channels: Vec<String>,
    /// Which edges, for each of `channels`.
    edges: Vec<Which>,
    span: Span,
    /// The window that was given, where it goes past the recording: `span` is what that has of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    window: Option<Span>,
    level_of: Vec<String>,
}

/// An edge, or a place where a channel stops being known or starts to be again.
#[derive(Serialize)]
struct Row<'a> {
    channel: &'a str,
    tick: i64,
    /// From `tick` on.
    level: Option<bool>,
    /// How long after the channel's edge before it.
    since: Option<Ticks>,
    /// Only said where it isn't one.
    #[serde(skip_serializing_if = "is_edge")]
    edge: bool,
    /// What the channels asked for beside it had just before `tick`.
    #[serde(skip_serializing_if = "Beside::is_empty")]
    level_of: Beside<'a>,
}

fn is_edge(edge: &bool) -> bool {
    *edge
}

/// What a channel has at a place: a digital one its level, an analog one its value; None where it isn't
/// known.
#[derive(Clone, Copy, Serialize)]
#[serde(untagged)]
enum Has {
    Level(Option<bool>),
    Value(Option<f64>),
}

/// What each channel has by its name, in the order asked.
struct Beside<'a>(Vec<(&'a str, Has)>);

impl Beside<'_> {
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Serialize for Beside<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(self.0.iter().copied())
    }
}

/// The last line, which only a whole answer has.
#[derive(Serialize)]
struct Closing {
    rows: u64,
    /// How many there are.
    of: u64,
    channels: Vec<Told>,
}

/// A channel over the span asked for.
#[derive(Serialize)]
struct Told {
    name: String,
    /// The level at the start, before an edge that lies there, or an analog channel's value.
    starts: Has,
    /// How many edges it has of those asked for. A channel that only `--level-of` names has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    edges: Option<u64>,
    known: Option<Span>,
    unknown: Unknown,
}

/// How an answer is written, a part at a time.
trait Form {
    fn question(&mut self, question: &Question) -> Result<()>;
    fn row(&mut self, row: &Row) -> Result<()>;
    fn closing(&mut self, closing: &Closing) -> Result<()>;
}

/// An object a line.
struct Json<W>(W);

impl<W: Write> Json<W> {
    fn line(&mut self, part: &impl Serialize) -> Result<()> {
        (self.0.write_all(json(part)?.as_bytes())).context(WRITING)
    }
}

impl<W: Write> Form for Json<W> {
    fn question(&mut self, question: &Question) -> Result<()> {
        self.line(question)
    }

    fn row(&mut self, row: &Row) -> Result<()> {
        self.line(row)
    }

    fn closing(&mut self, closing: &Closing) -> Result<()> {
        self.line(&Last { closing })
    }
}

/// Runs `tickwave edges`.
pub fn run(asked: &EdgesArgs) -> Result<()> {
    let edges = asked.channels.iter().map(|c| Named::Edges(c));
    let level_of = asked.level_of.iter().map(|c| Named::Channel(c));
    let named: Vec<Named> = edges.chain(level_of).collect();
    let of = Opened::of_channels(&asked.recording, info_span!("edges"), &named, &asked.window)?;
    let window = of.window(&asked.window)?;
    let span = within(window.clone(), of.rec.length());
    let wants = wants(&of, asked)?;
    let mut level_of = Vec::new();
    for name in &asked.level_of {
        let c = readable(&of, of.channel(name)?)?;
        if !level_of.contains(&c) {
            level_of.push(c);
        }
    }
    let name = |c: usize| of.rec.channels()[c].name.clone();
    let asked_for = Asked {
        channels: wants.iter().map(|w| name(w.0)).collect(),
        edges: wants.iter().map(|w| w.1).collect(),
        span: question::span(&span),
        window: past(window, &span),
        level_of: level_of.iter().map(|&c| name(c)).collect(),
    };
    let question = Question::new(&of, "edges", asked_for);
    let limit = match asked.limit {
        Some(Limit::All) => u64::MAX,
        Some(Limit::Rows(n)) => n,
        None if asked.json => u64::MAX,
        None => ROWS,
    };
    let seen = io::stdout().is_terminal();
    // A bar would come between the rows.
    let _reading = (!seen).then(|| of.bar.enter());
    let mut out = BufWriter::with_capacity(1 << 16, io::stdout().lock());
    let values = values_of(&of.rec, &level_of);
    let wanted = Wanted {
        wants,
        level_of,
        limit,
    };
    let closing = match asked.json {
        true => answer(&of, &question, wanted, &mut Json(&mut out)),
        false => answer(
            &of,
            &question,
            wanted,
            &mut text::Text::new(&mut out, &question, values),
        ),
    }
    .map_err(|e| match e.is::<Error>() {
        true => e.context(format!("reading {}", of.path.display())),
        false => e,
    })?;
    out.flush().context(WRITING)?;
    if !seen && limit > 0 && closing.rows < closing.of {
        info!(target: TARGET, "{}", text::cut(&closing));
    }
    Ok(())
}

/// Channel `c`, which has a level or values.
fn readable(of: &Opened, c: usize) -> Result<usize> {
    let info = &of.rec.channels()[c];
    match info.kind {
        ChannelKind::Digital => digital(of.path, &of.rec, c),
        _ if info.unavailable.is_some() => {
            Err(question::not_told(of.path, &without(&of.rec, c, "values")))
        }
        _ => Ok(c),
    }
}

/// How the values of each analog one of `channels` are written.
fn values_of(rec: &Recording, channels: &[usize]) -> Vec<(String, Option<Values>)> {
    let infos = channels.iter().map(|&c| &rec.channels()[c]);
    let analog = |c: &ChannelInfo| !matches!(c.kind, ChannelKind::Digital);
    (infos.map(|c| (c.name.clone(), analog(c).then(|| Values::of(c))))).collect()
}

/// The channels asked for and which of their edges, each channel once.
fn wants(of: &Opened, asked: &EdgesArgs) -> Result<Vec<(usize, Which)>> {
    let mut wants: Vec<(usize, Which)> = Vec::new();
    for text in &asked.channels {
        let (c, which) = picked(of, text, Which::Edge)?;
        let which = which.unwrap_or(Which::Edge);
        match wants.iter_mut().find(|w| w.0 == c) {
            Some(w) if w.1 != which => w.1 = Which::Edge,
            Some(_) => {}
            None => wants.push((c, which)),
        }
    }
    Ok(wants)
}

/// What to list, by the channels' indices.
struct Wanted {
    wants: Vec<(usize, Which)>,
    level_of: Vec<usize>,
    limit: u64,
}

/// A channel as it's read.
struct Line<'a> {
    channel: usize,
    name: &'a str,
    /// None for one only `--level-of` names.
    which: Option<Which>,
    place: ChannelPlace<'a>,
    /// How long one of its source's ticks is, in the recording's.
    step: Ratio,
    starts: Option<bool>,
    /// The level now.
    level: Option<bool>,
    /// The source tick of its last edge, where it was known from there on.
    last: Option<i64>,
    /// How many of its edges were asked for and are read.
    edges: u64,
}

/// Reads what `wanted` has of the recording, and writes the answer.
fn answer(
    of: &Opened,
    question: &Question,
    wanted: Wanted,
    form: &mut impl Form,
) -> Result<Closing> {
    let [start, end] = question.asked.span;
    let span = start..end;
    // Ctrl-C ends the process, and the answer has no closing then.
    let cancel = AtomicBool::new(false);
    let (lines, cursors) = lines(&of.rec, &wanted, &span, &cancel)?;
    // Where the recording's index has the count, what comes after the last row isn't read.
    let ahead = match wanted.limit {
        u64::MAX => None,
        _ => counted(&of.rec, &wanted.wants, &lines, &span, &cancel)?,
    };
    if ahead.is_none() {
        let channels = lines.iter().map(|l| l.channel).collect();
        of.bar.pb_set_length(bytes(&of.rec, channels, &span)?);
    }
    form.question(question)?;
    let mut list = List {
        rec: &of.rec,
        cancel: &cancel,
        beside: (wanted.level_of.iter())
            .map(|&c| match lines.iter().position(|l| l.channel == c) {
                Some(line) => Source::Line(line),
                None => Source::Analog(c),
            })
            .collect(),
        lines,
        start,
        limit: wanted.limit,
        rows: 0,
        of: 0,
    };
    let mut merge = Merge::new(cursors);
    let mut groups = Groups::new();
    while ahead.is_none() || list.rows < list.limit {
        groups.clear();
        let read = merge.next(&of.rec, end, &BATCH, &cancel, &mut groups)?;
        for group in groups.iter() {
            list.take(group.seen, form)?;
        }
        if read.taken == 0 || read.reached >= end {
            break;
        }
    }
    if let Some((of, edges)) = ahead {
        list.of = of;
        (list.lines.iter_mut().zip(edges)).for_each(|(l, n)| l.edges = n);
    }
    let closing = Closing {
        rows: list.rows,
        of: list.of,
        channels: list.told(&span)?,
    };
    form.closing(&closing)?;
    Ok(closing)
}

/// Where a channel asked for beside each row is read.
#[derive(Clone, Copy)]
enum Source {
    /// One of the digital `lines`, which go along with the rows.
    Line(usize),
    /// An analog channel, a sample at a time.
    Analog(usize),
}

/// The rows as they're read.
struct List<'a> {
    rec: &'a Recording,
    cancel: &'a AtomicBool,
    lines: Vec<Line<'a>>,
    /// What each row has beside it.
    beside: Vec<Source>,
    /// The tick the list starts at.
    start: i64,
    limit: u64,
    /// How many are written.
    rows: u64,
    /// How many are read.
    of: u64,
}

impl List<'_> {
    /// What `source` has just before `tick`, and the channel's name.
    fn before(&self, source: Source, tick: i64) -> Result<(&str, Has)> {
        Ok(match source {
            Source::Line(l) => (self.lines[l].name, Has::Level(self.lines[l].level)),
            Source::Analog(c) => {
                let value = value_at(self.rec, c, tick.saturating_sub(1), self.cancel)?;
                (&*self.rec.channels()[c].name, Has::Value(value))
            }
        })
    }

    /// What each channel was over `span`.
    fn told(&self, span: &Range<i64>) -> Result<Vec<Told>> {
        let mut told: Vec<Told> = self.lines.iter().map(|l| l.told(span)).collect();
        for source in &self.beside {
            let Source::Analog(c) = *source else {
                continue;
            };
            let place = self.rec.known(c)?;
            told.push(Told {
                name: self.rec.channels()[c].name.clone(),
                starts: Has::Value(value_at(self.rec, c, span.start, self.cancel)?),
                edges: None,
                known: known(&place, span),
                unknown: Unknown::from(&Unseen::of(&place, span)),
            });
        }
        Ok(told)
    }

    /// Takes what is seen at one time, each with its line's index, in the order of the lines, and
    /// writes its rows. The levels they have are those before any of it.
    fn take(&mut self, group: &[(usize, Seen)], form: &mut impl Form) -> Result<()> {
        for (line, seen) in group {
            let Some((since, edge)) = self.lines[*line].take(seen, self.start) else {
                continue;
            };
            self.of += 1;
            if self.rows == self.limit {
                continue;
            }
            self.rows += 1;
            let beside = (self.beside.iter())
                .map(|&source| self.before(source, seen.axis()))
                .collect::<Result<_>>()?;
            form.row(&Row {
                channel: self.lines[*line].name,
                tick: seen.axis(),
                level: level(seen),
                since,
                edge,
                level_of: Beside(beside),
            })?;
        }
        for (line, seen) in group {
            self.lines[*line].level = level(seen);
        }
        Ok(())
    }
}

/// Each digital channel once, those asked for first, with a cursor on it from the start of `span`.
fn lines<'a>(
    rec: &'a Recording,
    wanted: &Wanted,
    span: &Range<i64>,
    cancel: &AtomicBool,
) -> Result<(Vec<Line<'a>>, Vec<DigitalCursor>), Error> {
    let mut channels: Vec<(usize, Option<Which>)> = wanted
        .wants
        .iter()
        .map(|&(c, which)| (c, Some(which)))
        .collect();
    for &c in &wanted.level_of {
        let digital = matches!(rec.channels()[c].kind, ChannelKind::Digital);
        if digital && !channels.iter().any(|has| has.0 == c) {
            channels.push((c, None));
        }
    }
    let mut lines = Vec::new();
    let mut cursors = Vec::new();
    for (c, which) in channels {
        let place = rec.known(c)?;
        let cursor = DigitalCursor::seek(rec, c, span.start, &BATCH, cancel)?;
        let starts = starts(rec, c, &cursor, span.start, cancel)?;
        lines.push(Line {
            channel: c,
            name: &rec.channels()[c].name,
            which,
            place,
            step: rec.mapping(c)?.m(),
            starts,
            level: cursor.level(),
            last: match which {
                Some(_) => edge_before(rec, c, span.start, cancel)?,
                None => None,
            },
            edges: 0,
        });
        cursors.push(cursor);
    }
    Ok((lines, cursors))
}

/// The level of channel `c` at tick `start`, which `cursor` stands at, before an edge that lies there.
pub fn starts(
    rec: &Recording,
    c: usize,
    cursor: &DigitalCursor,
    start: i64,
    cancel: &AtomicBool,
) -> Result<Option<bool>, Error> {
    let (place, mut first) = (rec.known(c)?, Vec::new());
    let until = start.saturating_add(1);
    (cursor.clone()).next(rec, until, &BATCH, cancel, &mut first)?;
    Ok(match first.first() {
        _ if place.start() >= place.end() => None,
        Some(seen @ (Seen::Known { .. } | Seen::Unknown { .. })) => level(seen),
        _ => cursor.level(),
    })
}

/// The source tick of channel `c`'s last edge before tick `start`, where it's known from there to
/// `start`.
fn edge_before(
    rec: &Recording,
    c: usize,
    start: i64,
    cancel: &AtomicBool,
) -> Result<Option<i64>, Error> {
    let Some(at) = find_edge(rec, c, 0, start, false, cancel)? else {
        return Ok(None);
    };
    let mut cursor = DigitalCursor::seek(rec, c, at, &BATCH, cancel)?;
    let (mut last, mut batch) = (None, Vec::new());
    loop {
        batch.clear();
        let read = cursor.next(rec, start, &BATCH, cancel, &mut batch)?;
        if let Some(seen) = batch.last() {
            last = matches!(seen, Seen::Edge(_)).then(|| seen.source_tick());
        }
        if read.taken == 0 || read.reached >= start {
            return Ok(last);
        }
    }
}

/// The level from an observation on.
pub fn level(seen: &Seen) -> Option<bool> {
    match *seen {
        Seen::Edge(e) => Some(e.level),
        Seen::Known { level, .. } => Some(level),
        _ => None,
    }
}

impl Line<'_> {
    /// Takes the channel's next observation. Where it's a row, how long it comes after the edge
    /// before, and whether it's an edge.
    fn take(&mut self, seen: &Seen, start: i64) -> Option<(Option<Ticks>, bool)> {
        let since = self.last.map(|last| self.ticks(seen.source_tick() - last));
        self.last = matches!(seen, Seen::Edge(_)).then(|| seen.source_tick());
        let which = self.which?;
        match seen {
            Seen::Edge(e) => which.has(e.level).then(|| {
                self.edges += 1;
                (since, true)
            }),
            _ => self
                .breaks(start..i64::MAX, seen.axis())
                .then_some((since, false)),
        }
    }

    /// Whether a place where the channel stops or starts being known is a row in `span`: one at the
    /// start is what the channel starts as.
    fn breaks(&self, span: Range<i64>, at: i64) -> bool {
        self.place.start() < self.place.end() && span.start < at && at < span.end
    }

    /// `long` of its source's ticks in the recording's.
    fn ticks(&self, long: i64) -> Ticks {
        let (n, d) = (
            i128::from(long) * i128::from(self.step.num()),
            i128::from(self.step.den()),
        );
        Ticks(match n % d {
            0 => (n / d) as f64,
            _ => n as f64 / d as f64,
        })
    }

    fn told(&self, span: &Range<i64>) -> Told {
        Told {
            name: self.name.to_owned(),
            starts: Has::Level(self.starts),
            edges: self.which.map(|_| self.edges),
            known: known(&self.place, span),
            unknown: Unknown::from(&Unseen::of(&self.place, span)),
        }
    }
}

/// How many rows there are, and how many edges of each of `lines` that were asked for, from the
/// recording's index and the two blocks that `span` ends in. None where that can't tell: the index has
/// no levels, so how many edges rise is told by the level at the start, and only up to a gap.
fn counted(
    rec: &Recording,
    wants: &[(usize, Which)],
    lines: &[Line],
    span: &Range<i64>,
    cancel: &AtomicBool,
) -> Result<Option<(u64, Vec<u64>)>, Error> {
    let (mut rows, mut each) = (0, Vec::new());
    for (&(c, which), line) in wants.iter().zip(lines) {
        let mut breaks = 0;
        if let ChannelPlace::Digital {
            start, end, gaps, ..
        } = line.place
        {
            let ends = gaps.iter().flat_map(|g| [g.from, g.to]);
            let ends = [start, end].into_iter().chain(ends);
            breaks = ends.filter(|&at| line.breaks(span.clone(), at)).count() as u64;
        }
        let all = rec.edge_count(c, span.start, span.end, cancel)?;
        let edges = match (which, line.starts) {
            (Which::Edge, _) => all,
            (_, Some(high)) if breaks == 0 => {
                let first = all.div_ceil(2);
                if which.has(!high) { first } else { all - first }
            }
            _ => return Ok(None),
        };
        rows += edges + breaks;
        each.push(edges);
    }
    Ok(Some((rows, each)))
}
