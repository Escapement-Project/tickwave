//! `tickwave measure`: how long a clock's periods are, how long after one channel's edges another's come,
//! or how long an analog channel takes from one value to another. `escapement-tickwave-look` counts the
//! lengths. All of the answer is known before any of it is written, as JSON or by `text`.

mod between;
mod level;
mod text;

use std::io::{self, Write};
use std::ops::Range;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_look::{self as rules, Back, Lengths, Unseen};
use escapement_tickwave_view::pairs::{Pair, PairEnd, PairReader, PairUnit};
use escapement_tickwave_view::{ChannelKind, Error};
use serde::Serialize;
use tracing::info_span;
use tracing_indicatif::span_ext::IndicatifSpanExt;

use crate::MeasureArgs;
use crate::question::{
    self, Class, Last, Named, Opened, Span, Ticks, Unknown, WRITING, Which, bytes, class, factor,
    known, not_told, past, picked, refused, without,
};
use crate::window::within;
use crate::words::{Values, json, shown};

pub use between::{Between, parse as parse_between};
use level::Apart;

type Question = question::Question<Asked>;

#[derive(Serialize)]
struct Asked {
    channel: String,
    /// None with `between`, which has both ways.
    edge: Option<Which>,
    after: Option<After>,
    between: Option<Levels>,
    level_of: Option<String>,
    span: Span,
    /// The window that was given, where it goes past the recording.
    #[serde(skip_serializing_if = "Option::is_none")]
    window: Option<Span>,
}

#[derive(Serialize)]
struct After {
    channel: String,
    edge: Which,
}

#[derive(Serialize)]
struct Levels {
    low: f64,
    high: f64,
    unit: String,
}

/// What a set of lengths comes to. Its figures are None where there are none.
#[derive(Serialize)]
struct Row {
    /// Which way an analog channel goes.
    #[serde(skip_serializing_if = "Option::is_none")]
    goes: Option<Goes>,
    /// With `level_of`, what that channel has where each of them begins.
    #[serde(skip_serializing_if = "Option::is_none")]
    level: Option<Option<bool>>,
    count: u64,
    least: Option<Ticks>,
    p5: Option<Ticks>,
    median: Option<Ticks>,
    p95: Option<Ticks>,
    most: Option<Ticks>,
    mean: Option<Ticks>,
    /// Whether no one figure stands for them.
    mixed: bool,
    exact: bool,
    /// Of those that turned back, the value farthest from the one they left.
    #[serde(skip_serializing_if = "Option::is_none")]
    farthest: Option<Farthest>,
    lengths: Vec<Class>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Goes {
    Rise,
    Fall,
    /// Left the low value and came back to it, and never got to the high one.
    LowAndBack,
    HighAndBack,
}

#[derive(Serialize)]
struct Farthest {
    value: f64,
    tick: i64,
}

/// The last line.
#[derive(Serialize)]
struct Closing {
    rows: usize,
    of: usize,
    left_out: LeftOut,
    /// Whether two instruments recorded the channels: a merge lined up their times.
    two_sources: bool,
    channels: Vec<Told>,
}

/// How many have no length.
#[derive(Serialize)]
struct LeftOut {
    /// Edges with none before them to measure from. Of an analog channel, those under way at an end.
    no_partner: u64,
    /// With `after`, its edges that have another before any of the channel's.
    #[serde(skip_serializing_if = "Option::is_none")]
    not_followed: Option<u64>,
    /// Those that lost samples cut off, and with `after`, those that the span's ends did too.
    cut_off: u64,
}

/// A channel over the span asked for.
#[derive(Serialize)]
struct Told {
    name: String,
    #[serde(flatten)]
    has: Has,
    known: Option<Span>,
    unknown: Unknown,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Has {
    /// How many edges it has of those that were measured.
    Edges { edge: Which, edges: u64 },
    /// The level at the start of one that only tells the others apart.
    Level { starts: Option<bool> },
    Samples {
        samples: u64,
        /// How long from one to the next.
        every: Ticks,
        least: Option<f64>,
        most: Option<f64>,
        #[serde(skip)]
        values: Values,
    },
}

/// The answer, and what the text needs to write it.
struct Answer {
    question: Question,
    rows: Vec<Row>,
    closing: Closing,
    /// One tick of the source, in the recording's: no length is known any finer.
    step: Ratio,
}

/// Runs `tickwave measure`.
pub fn run(asked: &MeasureArgs) -> Result<()> {
    let of = Opened::of_channels(
        &asked.recording,
        info_span!("measure"),
        &named(asked),
        &asked.window,
    )?;
    let window = of.window(&asked.window)?;
    let span = within(window.clone(), of.rec.length());
    let what = What::of(&of, asked)?;
    let question = Question::new(&of, "measure", what.asked(&of, &span, past(window, &span)));
    let answer = {
        let _reading = of.bar.enter();
        what.answer(&of, question, &span)
            .with_context(|| format!("reading {}", of.path.display()))?
    };
    let said = match asked.json {
        true => answer.json()?,
        false => text::say(&answer),
    };
    let mut out = io::stdout().lock();
    out.write_all(said.as_bytes())
        .and_then(|()| out.flush())
        .context(WRITING)
}

/// The channels `What::of` looks for, in its order.
fn named(asked: &MeasureArgs) -> Vec<Named<'_>> {
    if asked.between.is_some() {
        return vec![Named::Channel(&asked.channel)];
    }
    let level_of = asked.level_of.iter().map(|c| Named::Channel(c));
    let edges = [&asked.channel].into_iter().chain(&asked.after);
    level_of.chain(edges.map(|c| Named::Edges(c))).collect()
}

/// What to measure, by the channels' indices.
enum What {
    /// From each edge of the first kind to the next of the second. For periods the two are the same.
    /// Told apart by the level of another channel, where there is one.
    Edges([(usize, Which); 2], Option<usize>),
    /// From one value to another, and back.
    Values(usize, [f64; 2]),
}

impl What {
    fn of(of: &Opened, asked: &MeasureArgs) -> Result<Self> {
        if let Some(between) = &asked.between {
            let c = analog(of, of.channel(&asked.channel)?)?;
            let info = &of.rec.channels()[c];
            let values = between.of(&info.unit);
            let why = |why| format!("channel {:?}: {}", info.name, shown(why));
            return match values {
                Ok(values) => Ok(Self::Values(c, values)),
                Err(e) => Err(refused(of, &why(&e))),
            };
        }
        let level_of = asked.level_of.as_deref();
        let level_of = level_of
            .map(|name| digital(of, of.channel(name)?))
            .transpose()?;
        let Some(after) = &asked.after else {
            let (c, which) = picked(of, &asked.channel, Which::Rise)?;
            let ends = [(c, which.unwrap_or(Which::Rise)); 2];
            return Ok(Self::Edges(ends, level_of));
        };
        let (c, which) = picked(of, &asked.channel, Which::Edge)?;
        let first = match picked(of, after, Which::Edge)? {
            (first, Some(which)) => (first, which),
            _ => {
                let name = shown(after);
                let why = format!(
                    "--after takes which of the channel's edges: \"{name}:rise\", \"{name}:fall\" or \
                     \"{name}:edge\" for both"
                );
                return Err(refused(of, &why));
            }
        };
        let ends = [first, (c, which.unwrap_or(Which::Edge))];
        Ok(Self::Edges(ends, level_of))
    }

    fn asked(&self, of: &Opened, span: &Range<i64>, window: Option<Span>) -> Asked {
        let info = |c: usize| &of.rec.channels()[c];
        let name = |c: usize| info(c).name.clone();
        let mut level_of = None;
        let (channel, edge, after, between) = match *self {
            Self::Edges([first, (c, edge)], level) => {
                level_of = level.map(name);
                let after = After {
                    channel: name(first.0),
                    edge: first.1,
                };
                let after = (first != (c, edge)).then_some(after);
                (c, Some(edge), after, None)
            }
            Self::Values(c, [low, high]) => {
                let unit = info(c).unit.clone();
                (c, None, None, Some(Levels { low, high, unit }))
            }
        };
        Asked {
            channel: name(channel),
            edge,
            after,
            between,
            level_of,
            span: question::span(span),
            window,
        }
    }

    fn answer(&self, of: &Opened, question: Question, span: &Range<i64>) -> Result<Answer, Error> {
        // Ctrl-C ends the process, and nothing is written then.
        let cancel = AtomicBool::new(false);
        let channels = match self {
            Self::Edges(ends, level) => ends.iter().map(|e| e.0).chain(*level).collect(),
            Self::Values(c, _) => vec![*c],
        };
        of.bar.pb_set_length(bytes(&of.rec, channels, span)?);
        match self {
            Self::Edges(ends, level) => edges(of, question, (*ends, *level), span, &cancel),
            Self::Values(c, values) => swings(of, question, *c, *values, span, &cancel),
        }
    }
}

/// Channel `c`, where it has a level.
fn digital(of: &Opened, c: usize) -> Result<usize> {
    let info = &of.rec.channels()[c];
    let why = match (&info.kind, &info.unavailable) {
        (ChannelKind::Digital, None) => return Ok(c),
        (_, None) => format!(
            "channel {:?} is analog: --level-of tells them apart by a digital channel's level",
            info.name
        ),
        _ => without(&of.rec, c, "a level"),
    };
    Err(not_told(of.path, &why))
}

/// Channel `c`, where it has values.
fn analog(of: &Opened, c: usize) -> Result<usize> {
    let info = &of.rec.channels()[c];
    let why = match (&info.kind, &info.unavailable) {
        (ChannelKind::Analog, None) => return Ok(c),
        (ChannelKind::Digital, None) => format!(
            "channel {:?} is digital: it has edges, and no values for --between",
            info.name
        ),
        _ => without(&of.rec, c, "samples of its own"),
    };
    Err(not_told(of.path, &why))
}

/// From each edge of the first of `ends` to the next of the second, told apart by the level that the
/// channel after them has just before the first.
fn edges(
    of: &Opened,
    question: Question,
    (ends, level_of): ([(usize, Which); 2], Option<usize>),
    span: &Range<i64>,
    cancel: &AtomicBool,
) -> Result<Answer, Error> {
    let rec = &of.rec;
    let mut apart = Apart::by(rec, level_of, span.start, cancel)?;
    let kinds = ends.map(|(channel, which)| PairEnd {
        channel,
        kind: which.into(),
    });
    let mut reader = PairReader::new(rec, kinds, span.clone(), cancel)?;
    let each = &mut |p: Pair| apart.add(rec, &p, cancel);
    reader.read_each(rec, i64::MAX, cancel, each)?;
    let starts = apart.starts();
    let lengths = apart.lengths()?;
    let found = reader.pairs();
    let periods = ends[0] == ends[1];
    let (m, step, off) = match found.unit {
        PairUnit::Source(m) => (factor(m), m, 1.0),
        // Each of the two is off by up to a tick of its own.
        PairUnit::Axis(step) => {
            let ticks = [rec.mapping(ends[0].0)?.m(), rec.mapping(ends[1].0)?.m()];
            (1.0, step, ticks.map(factor).iter().sum())
        }
    };
    let told = |i: usize| {
        let (c, edge) = ends[i];
        let edges = found.edges[i];
        told(of, c, span, Has::Edges { edge, edges })
    };
    let left_out = match periods {
        // The first in the span has none before it, and any other without has lost samples there.
        true => {
            let alone = found.edges[1] - found.count;
            LeftOut {
                no_partner: alone.min(1),
                not_followed: None,
                cut_off: alone.saturating_sub(1),
            }
        }
        false => LeftOut {
            no_partner: found.alone[1].count,
            not_followed: Some(found.alone[0].count),
            cut_off: found.unsure.count,
        },
    };
    let mut channels = vec![told(1)?];
    if !periods {
        channels.push(told(0)?);
    }
    if let Some((c, starts)) = level_of.zip(starts) {
        channels.push(self::told(of, c, span, Has::Level { starts })?);
    }
    let rows: Vec<Row> = (lengths.iter())
        .map(|(level, lengths)| Row {
            level: *level,
            ..row(None, lengths, m, off, None)
        })
        .collect();
    Ok(Answer {
        question,
        closing: Closing {
            rows: rows.len(),
            of: rows.len(),
            left_out,
            two_sources: matches!(found.unit, PairUnit::Axis(_)),
            channels,
        },
        rows,
        step,
    })
}

/// From one of `values` to the other, each way, and those that turned back.
fn swings(
    of: &Opened,
    question: Question,
    c: usize,
    values: [f64; 2],
    span: &Range<i64>,
    cancel: &AtomicBool,
) -> Result<Answer, Error> {
    let s = rules::swings(&of.rec, c, values, span, cancel)?;
    let step = of.rec.mapping(c)?.m();
    let m = factor(step);
    let way = |goes, lengths| row(Some(goes), lengths, m, s.step, None);
    let back = |goes, b: &Back| row(Some(goes), &b.lengths, m, s.step, b.farthest);
    let rows = vec![
        way(Goes::Rise, &s.rises),
        way(Goes::Fall, &s.falls),
        back(Goes::LowAndBack, &s.low_and_back),
        back(Goes::HighAndBack, &s.high_and_back),
    ];
    let has = Has::Samples {
        samples: s.samples,
        every: Ticks(s.step * m),
        least: s.range.map(|r| r[0]),
        most: s.range.map(|r| r[1]),
        values: Values::of(&of.rec.channels()[c]),
    };
    Ok(Answer {
        question,
        closing: Closing {
            rows: rows.len(),
            of: rows.len(),
            left_out: LeftOut {
                no_partner: s.open,
                not_followed: None,
                cut_off: s.across,
            },
            two_sources: false,
            channels: vec![Told {
                unknown: Unknown::from(&s.unseen),
                ..told(of, c, span, has)?
            }],
        },
        rows,
        step,
    })
}

fn told(of: &Opened, c: usize, span: &Range<i64>, has: Has) -> Result<Told, Error> {
    let place = of.rec.known(c)?;
    Ok(Told {
        name: of.rec.channels()[c].name.clone(),
        has,
        known: known(&place, span),
        unknown: Unknown::from(&Unseen::of(&place, span)),
    })
}

/// `lengths`, each of whose ticks is `m` of the recording's. Sampling alone puts equal ones up to `apart`
/// of their ticks apart.
fn row(
    goes: Option<Goes>,
    lengths: &Lengths,
    m: f64,
    apart: f64,
    farthest: Option<(f64, i64)>,
) -> Row {
    let figures = lengths.figures();
    let figure = |of: &dyn Fn(&rules::Figures) -> f64| figures.as_ref().map(|f| Ticks(of(f) * m));
    Row {
        goes,
        level: None,
        count: figures.as_ref().map_or(0, |f| f.count),
        least: figure(&|f| f.least as f64),
        p5: figure(&|f| f.p5.round()),
        median: figure(&|f| f.median.round()),
        p95: figure(&|f| f.p95.round()),
        most: figure(&|f| f.most as f64),
        mean: figure(&|f| f.mean),
        mixed: lengths.mixed(apart),
        exact: figures.as_ref().is_none_or(|f| f.exact),
        farthest: farthest.map(|(value, tick)| Farthest { value, tick }),
        lengths: lengths.classes().iter().map(|c| class(c, m)).collect(),
    }
}

impl Answer {
    /// An object a line.
    fn json(&self) -> Result<String> {
        let mut out = json(&self.question)?;
        for row in &self.rows {
            out += &json(row)?;
        }
        let closing = &self.closing;
        Ok(out + &json(&Last { closing })?)
    }
}
