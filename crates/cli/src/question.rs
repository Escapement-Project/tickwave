//! What `edges` and `measure` have in common: a channel and which of its edges by one name, the first
//! line of an answer, and the words for where a channel wasn't recorded.

use std::ops::Range;
use std::path::Path;

use anyhow::Result;
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_view::pairs::EdgeKind;
use escapement_tickwave_view::{ChannelKind, Error, Recording};
use serde::Serialize;

use crate::look::answer::{Recorded, Span, Unknown};
use crate::look::words::{Clock, acts, all_of, count, shown};
use crate::look::{FORMAT, Opened, VERSION, as_argument};
use crate::words::quoted;
use crate::{Exit, NOT_TOLD};

/// What an error in writing the answer is said to be.
pub const WRITING: &str = "writing the answer";
/// The exit status of an argument that can't be taken, as clap has it.
pub const REFUSED: u8 = 2;
/// The most names a line lists, and the most places.
pub const NAMED: usize = 8;

/// The first line: what was asked, and of what.
#[derive(Serialize)]
pub struct Question<A> {
    format: &'static str,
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

    pub fn clock(&self) -> Clock {
        let [n, d] = self.recording.ticks_per_second;
        let timebase = Ratio::new(n, d).unwrap_or(Ratio::ONE);
        Clock::new(timebase, self.recording.length)
    }

    /// The recording, as the text's first line has it.
    pub fn heading(&self, clock: &Clock) -> String {
        let r = &self.recording;
        let id = r.content_id.as_deref().unwrap_or("not finished");
        let (length, tick) = (clock.at(r.length, Ratio::ONE), clock.tick());
        format!("# {}: {length}, ticks of {tick}, {id}", shown(&r.name))
    }
}

/// The last line, which only a whole answer has.
#[derive(Serialize)]
pub struct Last<'a, C> {
    pub closing: &'a C,
}

/// The window that was given, where it goes past the recording: `span` is what that has of it.
pub fn past(window: Option<Range<i64>>, span: &Range<i64>) -> Option<Span> {
    window.filter(|w| w != span).map(|w| [w.start, w.end])
}

/// `span` as the text says it: from one time to another.
pub fn from_to(clock: &Clock, [from, to]: Span) -> String {
    let at = |tick| clock.at(tick, Ratio::ONE);
    format!("{} to {}", at(from), at(to))
}

/// Which of a channel's edges.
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

/// The digital channel that `text` names, and which of its edges, or None where it doesn't say. `usual`
/// is what a name alone stands for.
pub fn picked(of: &Opened, text: &str, usual: Which) -> Result<(usize, Option<Which>)> {
    let picks =
        (text.rsplit_once(':')).and_then(|(name, which)| Some((name, Which::named(which)?)));
    let Some((name, which)) = picks else {
        return Ok((digital(of.path, &of.rec, of.channel(text)?)?, None));
    };
    if of.rec.channel(text).is_some() {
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

/// `name` as a command takes it for the channel of that name, whose `which` edges are the usual ones: a
/// name that reads as some edges of another is followed by which.
pub fn as_picked(name: &str, which: Which) -> String {
    match name.rsplit_once(':').and_then(|(_, w)| Which::named(w)) {
        Some(_) => format!("{name}:{}", which.word()),
        None => name.into(),
    }
}

/// Says why an argument can't be taken.
pub fn refused(of: &Opened, why: &str) -> anyhow::Error {
    eprintln!("Error: {}: {why}", of.path.display());
    Exit(REFUSED).into()
}

/// Says why the recording at `path` can't tell what was asked.
pub fn not_told(path: &Path, why: &str) -> anyhow::Error {
    eprintln!("Error: {}: {why}", path.display());
    Exit(NOT_TOLD).into()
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
    if file.chars().chain(name.chars()).any(acts) {
        return String::new();
    }
    let dashes = if name.starts_with('-') { "-- " } else { "" };
    let (file, name) = (quoted(&file), quoted(name));
    format!(". To see its levels: tickwave look {dashes}{file} {name}")
}

/// Where a channel wasn't recorded.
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
