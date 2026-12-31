//! What the commands that ask something of a recording's channels have in common, `look`, `edges` and
//! `measure` first of all: the recording opened, the channels and edges that arguments name, why one
//! can't be answered, and the parts their answers share.

use std::collections::HashSet;
use std::io;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::model::{Channel, Ratio};
use escapement_tickwave_look as rules;
use escapement_tickwave_view::pairs::EdgeKind;
use escapement_tickwave_view::spans::ChannelPlace;
use escapement_tickwave_view::{Bytes, Cache, ChannelKind, Error, Recording};
use indicatif::ProgressStyle;
use serde::{Serialize, Serializer};
use tracing_indicatif::span_ext::IndicatifSpanExt;

use crate::input::{self, Data, Needs};
use crate::window::NotedWindow;
use crate::words::{Clock, all_of, as_argument, count, pastes, quoted, shown, there_are};
use crate::{Exit, NOT_THERE, NOT_TOLD, REFUSED};

/// What an answer's keys are, and what a script may rely on under this name, is in ANSWERS.md.
pub const FORMAT: &str = "tickwave-answer/1";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// What an error in writing the answer is said to be.
pub const WRITING: &str = "writing the answer";
/// The most names a line lists, and the most places.
pub const NAMED: usize = 8;
/// What the decoded blocks may hold, in bytes. A command's passes leave theirs out, and `look` tries
/// protocol after protocol on the same few blocks of many channels.
const CACHE: usize = 64 << 20;

/// A recording to ask something of.
pub struct Opened<'a> {
    pub path: &'a Path,
    data: Data,
    pub footer: Footer,
    /// Whether it lacks channels that its capture has.
    partial: bool,
    pub rec: Arc<Recording>,
    pub bar: tracing::Span,
}

/// A recording's bytes, with a bar that moves as they are read.
struct Watched {
    data: Data,
    bar: tracing::Span,
}

impl Bytes for Watched {
    fn size(&self) -> io::Result<u64> {
        self.data.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.bar.pb_inc(buf.len() as u64);
        self.data.read_at(offset, buf)
    }
}

impl<'a> Opened<'a> {
    /// The recording or capture at `path`, whose `bar` is full once each block was read `passes` times.
    pub fn open(path: &'a Path, bar: tracing::Span, passes: u64) -> Result<Self> {
        Self::open_some(path, bar, passes, &mut |_| Ok(None))
    }

    /// `open`, for a question of the channels that `asked` names, and a `window` of it: of a capture, no
    /// others are converted. One it hasn't is refused before any is.
    pub fn of_channels(
        path: &'a Path,
        bar: tracing::Span,
        asked: &[Named],
        window: &NotedWindow,
    ) -> Result<Self> {
        Self::open_some(path, bar, 1, &mut |channels| {
            let needed = needed(path, channels, asked)?;
            // A sidecar is held against the whole recording.
            Ok((!window.names_a_note()).then_some(needed))
        })
    }

    fn open_some(
        path: &'a Path,
        bar: tracing::Span,
        passes: u64,
        needs: &mut Needs,
    ) -> Result<Self> {
        let (data, len, footer, partial) = input::open_some(path, needs)?;
        bar.pb_set_style(
            &ProgressStyle::with_template("{span_name} {wide_bar} {percent}% {eta}")
                .expect("a fixed template"),
        );
        bar.pb_set_length(passes * len);
        let watched = Watched {
            data: data.try_clone()?,
            bar: bar.clone(),
        };
        let rec = Recording::open(Arc::new(watched), Cache::new(CACHE))
            .with_context(|| format!("reading {}", path.display()))?;
        Ok(Self {
            path,
            data,
            footer,
            partial,
            rec: Arc::new(rec),
            bar,
        })
    }

    pub fn window(&self, asked: &NotedWindow) -> Result<Option<Range<i64>>> {
        asked.of(self.path, &self.data, &self.footer)
    }

    /// The recording, by its file's name.
    pub fn recorded(&self) -> Recorded {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        let timebase = self.rec.timebase();
        Recorded {
            name: name.to_string_lossy().into_owned(),
            content_id: (self.rec.content_id().filter(|_| !self.partial)).map(|id| id.to_string()),
            ticks_per_second: [timebase.num(), timebase.den()],
            length: self.rec.length(),
        }
    }

    pub fn channel(&self, name: &str) -> Result<usize> {
        called(&self.rec, name).ok_or_else(|| self.no_channel(name, ""))
    }

    /// The error for a channel that isn't there, which says what is, with a `hint` after it.
    pub fn no_channel(&self, name: &str, hint: &str) -> anyhow::Error {
        no_channel(self.path, &self.rec, name, hint)
    }
}

/// The channel of `rec` that a reader calls `name`.
pub fn called(rec: &Recording, name: &str) -> Option<usize> {
    called_of(&names(rec), name)
}

fn names(rec: &Recording) -> Vec<&str> {
    rec.channels().iter().map(|c| &*c.name).collect()
}

/// Which of the channels `has` a reader calls `name`: the one of that name, else the only one with that
/// after its last `.` or `/`, as a value change dump's scopes and a merge's files go before a name.
fn called_of(has: &[&str], name: &str) -> Option<usize> {
    has.iter().position(|c| *c == name).or_else(|| {
        let mut own = (has.iter().enumerate()).filter(|(_, c)| own(c) == name);
        own.next().filter(|_| own.next().is_none()).map(|(c, _)| c)
    })
}

fn own(channel: &str) -> &str {
    channel.rsplit(['.', '/']).next().unwrap_or(channel)
}

/// A channel as an argument names it.
#[derive(Clone, Copy)]
pub enum Named<'a> {
    Channel(&'a str),
    /// It may say which of the channel's edges, as `picked` takes it.
    Edges(&'a str),
}

/// The names of those of a capture's `channels` that a question of `asked` needs. It's every one that
/// could be meant, so a name means among them what it means among all.
pub fn needed(path: &Path, channels: &[Channel], asked: &[Named]) -> Result<HashSet<String>> {
    let has: Vec<&str> = channels.iter().map(|c| &*c.name).collect();
    let mut needed = HashSet::new();
    for one in asked {
        let (text, name) = match *one {
            Named::Channel(name) => (name, name),
            Named::Edges(text) => (text, which_of(text).map_or(text, |(name, _)| name)),
        };
        if called_of(&has, text).or(called_of(&has, name)).is_none() {
            return Err(not_there(path, &has, name, ""));
        }
        let meant = |c: &&&str| [text, name].iter().any(|n| *c == n || own(c) == *n);
        needed.extend(has.iter().filter(meant).map(|&c| c.to_owned()));
    }
    Ok(needed)
}

/// `Opened::no_channel` for the recording `rec` at `path`.
pub fn no_channel(path: &Path, rec: &Recording, name: &str, hint: &str) -> anyhow::Error {
    not_there(path, &names(rec), name, hint)
}

fn not_there(path: &Path, has: &[&str], name: &str, hint: &str) -> anyhow::Error {
    let (file, has) = (path.display(), there_are(has));
    let why = format!("{file}: no channel {name:?}; the recording has {has}{hint}");
    Exit::saying(NOT_THERE, why)
}

/// Which of a channel's edges a name picks: `SCL:rise` is its rises.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Which {
    Rise,
    Fall,
    Edge,
}

impl Which {
    /// What `text` picks with a colon before it.
    fn named(text: &str) -> Option<Self> {
        let all = [Self::Rise, Self::Fall, Self::Edge];
        all.into_iter().find(|w| w.word() == text)
    }

    pub fn word(self) -> &'static str {
        EdgeKind::from(self).word()
    }

    pub fn has(self, rises: bool) -> bool {
        match self {
            Self::Rise => rises,
            Self::Fall => !rises,
            Self::Edge => true,
        }
    }
}

impl From<Which> for EdgeKind {
    fn from(which: Which) -> Self {
        match which {
            Which::Rise => Self::Rise,
            Which::Fall => Self::Fall,
            Which::Edge => Self::Edge,
        }
    }
}

/// `SCL:rise` as the channel's name and which of its edges.
fn which_of(text: &str) -> Option<(&str, Which)> {
    let (name, which) = text.rsplit_once(':')?;
    Some((name, Which::named(which)?))
}

/// The digital channel that `text` names, and which of its edges, or None where it doesn't say. `usual`
/// is what a name alone stands for.
pub fn picked(of: &Opened, text: &str, usual: Which) -> Result<(usize, Option<Which>)> {
    let Some((name, which)) = which_of(text) else {
        return Ok((digital(of.path, &of.rec, of.channel(text)?)?, None));
    };
    if called(&of.rec, text).is_some() {
        let word = usual.word();
        return Err(refused(
            of,
            &format!(
                "{text:?} can be read in two ways: the channel of that name, or some edges of a channel \
                 {name:?}. The channel's {word}s are \"{}:{word}\"",
                shown(text)
            ),
        ));
    }
    Ok((digital(of.path, &of.rec, of.channel(name)?)?, Some(which)))
}

/// `name` as `picked` takes it for the channel of that name, whose `which` edges are the usual ones: a
/// name that reads as some edges of another is followed by which.
pub fn as_picked(name: &str, which: Which) -> String {
    match which_of(name) {
        Some(_) => format!("{name}:{}", which.word()),
        None => name.into(),
    }
}

/// Says why an argument can't be taken.
pub fn refused(of: &Opened, why: &str) -> anyhow::Error {
    Exit::saying(REFUSED, format!("{}: {why}", of.path.display()))
}

/// Says why the recording at `path` can't tell what was asked.
pub fn not_told(path: &Path, why: &str) -> anyhow::Error {
    Exit::saying(NOT_TOLD, format!("{}: {why}", path.display()))
}

/// Channel `c` of `rec`, which is at `path`, where it has edges.
pub fn digital(path: &Path, rec: &Recording, c: usize) -> Result<usize> {
    let info = &rec.channels()[c];
    let name = &info.name;
    let why = match info.kind {
        ChannelKind::Digital if info.unavailable.is_none() => return Ok(c),
        ChannelKind::Analog if info.unavailable.is_none() => format!(
            "channel {name:?} is analog: it has samples, and no edges. `tickwave measure` times it from \
             one value to another, with --between{}",
            to_look(path, name)
        ),
        _ => without(rec, c, "edges"),
    };
    Err(not_told(path, &why))
}

/// Why channel `c`, which is worked out from others or can't be read, has none of `what`.
pub fn without(rec: &Recording, c: usize, what: &str) -> String {
    let info = &rec.channels()[c];
    match (&info.kind, &info.unavailable) {
        (_, Some(why)) => shown(why),
        (ChannelKind::Derived { operands: (a, b) }, _) => {
            let name = |c: usize| shown(&rec.channels()[c].name);
            let mut from = vec![name(*a), name(*b)];
            from.dedup();
            let from = all_of(&from, 2);
            format!(
                "channel {:?} is worked out from {from}, and has no {what}",
                info.name
            )
        }
        _ => format!("this version can't read channel {:?}", info.name),
    }
}

/// The command that says what an analog channel does, where a terminal can show it.
fn to_look(path: &Path, name: &str) -> String {
    let file = as_argument(path);
    match pastes(&file) && pastes(name) {
        true => format!(". To see its levels: {}", look_at(&quoted(&file), name)),
        false => String::new(),
    }
}

/// The command that says all there is of a channel. `file` is as a shell takes it.
pub fn look_at(file: &str, name: &str) -> String {
    let dashes = if name.starts_with('-') { "-- " } else { "" };
    format!("tickwave look {dashes}{file} {}", quoted(name))
}

/// How many bytes hold `span` of `channels`, each counted once, for the bar.
pub fn bytes(rec: &Recording, mut channels: Vec<usize>, span: &Range<i64>) -> Result<u64, Error> {
    channels.sort_unstable();
    channels.dedup();
    let mut all = 0;
    for c in channels {
        let blocks = rec.block_ranges(c, span.start, span.end)?;
        all += blocks.iter().map(|b| u64::from(b.1)).sum::<u64>();
    }
    Ok(all)
}

/// What was asked, and of what. It's the first line of an answer that has several.
#[derive(Debug, Serialize)]
pub struct Question<A> {
    format: &'static str,
    /// The version that wrote it. What `look` finds, and the names it has for that, may change with it.
    tickwave: &'static str,
    command: &'static str,
    pub recording: Recorded,
    pub asked: A,
}

impl<A> Question<A> {
    pub fn new(of: &Opened, command: &'static str, asked: A) -> Self {
        Self {
            format: FORMAT,
            tickwave: VERSION,
            command,
            recording: of.recorded(),
            asked,
        }
    }

    /// The recording, as the text's first line has it.
    pub fn heading(&self, clock: &Clock) -> String {
        let r = &self.recording;
        let (length, tick) = (clock.at(r.length, Ratio::ONE), clock.tick());
        let id = (r.content_id.as_ref()).map_or(String::new(), |id| format!(", {id}"));
        format!("# {}: {length}, ticks of {tick}{id}", shown(&r.name))
    }
}

/// The last line, which only a whole answer has.
#[derive(Serialize)]
pub struct Last<'a, C> {
    pub closing: &'a C,
}

#[derive(Debug, Serialize)]
pub struct Recorded {
    pub name: String,
    /// None where only some of a capture's channels were converted: it's not known then what
    /// `tickwave convert` would give.
    pub content_id: Option<String>,
    pub ticks_per_second: [u64; 2],
    pub length: i64,
}

impl Recorded {
    pub fn timebase(&self) -> Ratio {
        let [num, den] = self.ticks_per_second;
        Ratio::new(num, den).unwrap_or(Ratio::ONE)
    }

    pub fn clock(&self) -> Clock {
        Clock::new(self.timebase(), self.length)
    }

    /// Its content id, as the text has it.
    pub fn id(&self) -> &str {
        self.content_id.as_deref().unwrap_or("not finished")
    }
}

/// A number of the recording's ticks, written as a whole number where it is one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ticks(pub f64);

impl Serialize for Ticks {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            t if t.fract() == 0.0 && t.abs() < 2f64.powi(53) => s.serialize_i64(t as i64),
            t => s.serialize_f64(t),
        }
    }
}

/// How many of the recording's ticks a `step` of a source's is.
pub fn factor(step: Ratio) -> f64 {
    step.num() as f64 / step.den() as f64
}

/// From one tick to another.
pub type Span = [i64; 2];

pub fn span(r: &Range<i64>) -> Span {
    [r.start, r.end]
}

/// `span` as the text says it: from one time to another.
pub fn from_to(clock: &Clock, [from, to]: Span) -> String {
    let at = |tick| clock.at(tick, Ratio::ONE);
    format!("{} to {}", at(from), at(to))
}

/// What a line says after a span that a window going past the recording was cut to.
pub const ALL_IT_HAS: &str = "which is all the recording has of the window";

/// Where the text says an answer is from. `window` is the one that was given, where it goes `past`.
pub fn over(clock: &Clock, span: Span, window: Option<Span>) -> String {
    let cut = match window {
        Some(_) => format!(", {ALL_IT_HAS}"),
        None => String::new(),
    };
    format!("from {}{cut}", from_to(clock, span))
}

/// The window that was given, where it goes past the recording: `within` is what that has of it.
pub fn past(window: Option<Range<i64>>, within: &Range<i64>) -> Option<Span> {
    window.filter(|w| w != within).as_ref().map(span)
}

/// From where to where a channel was recorded, of `within`. None where that has none of it.
pub fn known(place: &ChannelPlace, within: &Range<i64>) -> Option<Span> {
    let known = [place.start().max(within.start), place.end().min(within.end)];
    (known[0] < known[1]).then_some(known)
}

/// Where a channel isn't known, in the span asked for: samples lost, and before it begins or after it ends.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Unknown {
    /// How many such stretches there are.
    pub count: u64,
    /// How long they are together.
    pub ticks: i64,
    /// How many samples the capture says were lost. It may not say.
    pub samples: u64,
    /// The first twelve.
    pub first: Vec<Span>,
}

impl From<&rules::Unseen> for Unknown {
    fn from(u: &rules::Unseen) -> Self {
        Self {
            count: u.count,
            ticks: u.ticks,
            samples: u.samples,
            first: u.first.iter().map(span).collect(),
        }
    }
}

/// Where a channel wasn't recorded, as the text says it.
pub fn unrecorded(clock: &Clock, u: &Unknown) -> String {
    if u.count == 0 {
        return "no gap recorded".into();
    }
    let first = u.first.iter().take(NAMED);
    let first: Vec<String> = first.map(|&s| from_to(clock, s)).collect();
    let more = match u.count - first.len() as u64 {
        0 => String::new(),
        more => format!(" and {} more", count(more)),
    };
    format!(
        "not recorded for {}: {}{more}",
        clock.long(u.ticks as f64, Ratio::ONE),
        first.join(", ")
    )
}

/// Lengths that count as one.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Class {
    pub count: u64,
    pub least: Ticks,
    pub most: Ticks,
    /// One of the lengths, within 1/64 where more than 65,536 differ.
    pub median: Ticks,
    /// How long they last together.
    pub total: Ticks,
    /// Where the first one begins.
    pub first: i64,
}

/// `c`, each of whose ticks is `m` of the recording's.
pub fn class(c: &rules::Class, m: f64) -> Class {
    Class {
        count: c.count,
        least: Ticks(c.least as f64 * m),
        most: Ticks(c.most as f64 * m),
        median: Ticks(c.median.round() * m),
        total: Ticks(c.total as f64 * m),
        first: c.first,
    }
}
