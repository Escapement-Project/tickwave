//! `tickwave edges`: the edges of a few digital channels, each with the level it begins and how long
//! after the one before it comes. `answer` reads them, a batch at a time, and hands each to a `Form`,
//! JSON or text, as it comes: a list of any length takes the same memory.

mod text;

use std::io::{self, BufWriter, IsTerminal, Write};
use std::ops::Range;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_look::Unseen;
use escapement_tickwave_view::cursor::{Budget, DigitalCursor, Groups, Merge, Seen};
use escapement_tickwave_view::probe::find_edge;
use escapement_tickwave_view::spans::ChannelPlace;
use escapement_tickwave_view::{ChannelKind, Error, Recording};
use serde::{Serialize, Serializer};
use tracing::{info, info_span};
use tracing_indicatif::span_ext::IndicatifSpanExt;

use crate::look::answer::{Recorded, Span, Ticks, Unknown, known};
use crate::look::words::{acts, all_of, shown};
use crate::look::{FORMAT, Opened, VERSION, as_argument, json};
use crate::window::within;
use crate::words::quoted;
use crate::{EdgesArgs, Exit, NOT_TOLD, TARGET};

/// How much is read at a time. Its blocks are left out of the cache, as each is read once.
const BATCH: Budget = Budget {
    items: 4096,
    block_bytes: u32::MAX,
    keep: false,
};
/// The rows the text has where `--limit` says nothing.
const ROWS: u64 = 40;
/// What an error in writing the answer is said to be.
const WRITING: &str = "writing the answer";
/// The exit status of an argument that can't be taken, as clap has it.
const REFUSED: u8 = 2;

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

/// Which of a channel's edges.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Which {
    Rise,
    Fall,
    Edge,
}

impl Which {
    /// What `text` picks with a colon before it.
    fn named(text: &str) -> Option<Self> {
        match text {
            "rise" => Some(Self::Rise),
            "fall" => Some(Self::Fall),
            "edge" => Some(Self::Edge),
            _ => None,
        }
    }

    fn has(self, rises: bool) -> bool {
        match self {
            Self::Rise => rises,
            Self::Fall => !rises,
            Self::Edge => true,
        }
    }
}

/// The first line: what was asked, and of what.
#[derive(Serialize)]
struct Question {
    format: &'static str,
    tickwave: &'static str,
    command: &'static str,
    recording: Recorded,
    asked: Asked,
}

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
    /// The levels asked for, just before `tick`.
    #[serde(skip_serializing_if = "Levels::is_empty")]
    level_of: Levels<'a>,
}

fn is_edge(edge: &bool) -> bool {
    *edge
}

/// Each channel's level by its name, in the order asked.
struct Levels<'a>(Vec<(&'a str, Option<bool>)>);

impl Levels<'_> {
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Serialize for Levels<'_> {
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
    /// The level at the start, before an edge that lies there.
    starts: Option<bool>,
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
        #[derive(Serialize)]
        struct Last<'a> {
            closing: &'a Closing,
        }
        self.line(&Last { closing })
    }
}

/// Runs `tickwave edges`.
pub fn run(asked: &EdgesArgs) -> Result<()> {
    let of = Opened::open(&asked.recording, info_span!("edges"), 1)?;
    let window = of.window(&asked.window)?;
    let span = within(window.clone(), of.rec.length());
    let wants = wants(&of, asked)?;
    let level_of = (asked.level_of.iter())
        .map(|name| of.channel(name).and_then(|c| digital(&of, c)))
        .collect::<Result<Vec<_>>>()?;
    let name = |c: usize| of.rec.channels()[c].name.clone();
    let question = Question {
        format: FORMAT,
        tickwave: VERSION,
        command: "edges",
        recording: of.recorded(),
        asked: Asked {
            channels: wants.iter().map(|w| name(w.0)).collect(),
            edges: wants.iter().map(|w| w.1).collect(),
            span: [span.start, span.end],
            window: window
                .map(|w| [w.start, w.end])
                .filter(|w| *w != [span.start, span.end]),
            level_of: level_of.iter().map(|&c| name(c)).collect(),
        },
    };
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
            &mut text::Text::new(&mut out, &question),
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

/// The channels asked for and which of their edges, each channel once.
fn wants(of: &Opened, asked: &EdgesArgs) -> Result<Vec<(usize, Which)>> {
    let mut wants: Vec<(usize, Which)> = Vec::new();
    for text in &asked.channels {
        let picks =
            (text.rsplit_once(':')).and_then(|(name, which)| Some((name, Which::named(which)?)));
        if let Some((name, _)) = picks
            && of.rec.channel(text).is_some()
        {
            eprintln!(
                "Error: {}: {text:?} can be read in two ways: the channel of that name, or some edges \
                 of a channel {name:?}. The channel's edges are \"{}:edge\"",
                of.path.display(),
                shown(text)
            );
            return Err(Exit(REFUSED).into());
        }
        let (name, which) = picks.unwrap_or((text, Which::Edge));
        let c = digital(of, of.channel(name)?)?;
        match wants.iter_mut().find(|w| w.0 == c) {
            Some(w) if w.1 != which => w.1 = Which::Edge,
            Some(_) => {}
            None => wants.push((c, which)),
        }
    }
    Ok(wants)
}

/// Channel `c`, where it has edges.
fn digital(of: &Opened, c: usize) -> Result<usize> {
    let info = &of.rec.channels()[c];
    let why = match (&info.kind, &info.unavailable) {
        (ChannelKind::Digital, None) => return Ok(c),
        (_, Some(why)) => shown(why),
        (ChannelKind::Derived { operands: (a, b) }, _) => {
            let name = |c: usize| shown(&of.rec.channels()[c].name);
            let mut from = vec![name(*a), name(*b)];
            from.dedup();
            let from = all_of(&from, 2);
            format!(
                "channel {:?} is worked out from {from}, and has no edges",
                info.name
            )
        }
        (ChannelKind::Analog, _) => {
            let file = as_argument(of.path);
            let dashes = if info.name.starts_with('-') {
                "-- "
            } else {
                ""
            };
            let see = match file.chars().chain(info.name.chars()).any(acts) {
                true => String::new(),
                false => format!(
                    ". To see its levels: tickwave look {dashes}{} {}",
                    quoted(&file),
                    quoted(&info.name)
                ),
            };
            format!(
                "channel {:?} is analog: it has samples, and no edges{see}",
                info.name
            )
        }
        _ => format!("this version can't read channel {:?}", info.name),
    };
    eprintln!("Error: {}: {why}", of.path.display());
    Err(Exit(NOT_TOLD).into())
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
        of.bar.pb_set_length(bytes(&of.rec, &wanted, &span)?);
    }
    form.question(question)?;
    let mut list = List {
        level_of: (wanted.level_of.iter())
            .filter_map(|c| lines.iter().position(|l| l.channel == *c))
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
        channels: list.lines.iter().map(|l| l.told(&span)).collect(),
    };
    form.closing(&closing)?;
    Ok(closing)
}

/// The rows as they're read.
struct List<'a> {
    lines: Vec<Line<'a>>,
    /// Which of `lines` each row has the levels of.
    level_of: Vec<usize>,
    /// The tick the list starts at.
    start: i64,
    limit: u64,
    /// How many are written.
    rows: u64,
    /// How many are read.
    of: u64,
}

impl List<'_> {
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
            let lines = &self.lines;
            let levels = self
                .level_of
                .iter()
                .map(|&l| (lines[l].name, lines[l].level));
            form.row(&Row {
                channel: lines[*line].name,
                tick: seen.axis(),
                level: level(seen),
                since,
                edge,
                level_of: Levels(levels.collect()),
            })?;
        }
        for (line, seen) in group {
            self.lines[*line].level = level(seen);
        }
        Ok(())
    }
}

/// Each channel once, those asked for first, with a cursor on it from the start of `span`.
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
        if !channels.iter().any(|has| has.0 == c) {
            channels.push((c, None));
        }
    }
    let mut lines = Vec::new();
    let mut cursors = Vec::new();
    for (c, which) in channels {
        let place = rec.known(c)?;
        let cursor = DigitalCursor::seek(rec, c, span.start, &BATCH, cancel)?;
        let mut first = Vec::new();
        cursor.clone().next(
            rec,
            span.start.saturating_add(1),
            &BATCH,
            cancel,
            &mut first,
        )?;
        let starts = match first.first() {
            _ if place.start() >= place.end() => None,
            Some(seen @ (Seen::Known { .. } | Seen::Unknown { .. })) => level(seen),
            _ => cursor.level(),
        };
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
fn level(seen: &Seen) -> Option<bool> {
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
            starts: self.starts,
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

/// How many bytes hold what is read, for the bar.
fn bytes(rec: &Recording, wanted: &Wanted, span: &Range<i64>) -> Result<u64, Error> {
    let mut channels: Vec<usize> = wanted.wants.iter().map(|w| w.0).collect();
    channels.extend(&wanted.level_of);
    channels.sort_unstable();
    channels.dedup();
    let mut all = 0;
    for c in channels {
        let blocks = rec.block_ranges(c, span.start, span.end)?;
        all += blocks.iter().map(|b| u64::from(b.1)).sum::<u64>();
    }
    Ok(all)
}
