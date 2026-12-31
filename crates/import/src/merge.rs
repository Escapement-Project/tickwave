//! Merging recordings onto one time axis (plan/merge-2026-11-12.md; FORMAT.md "Times",
//! "Sources", "Moved and trimmed channels"). The merged recording ticks at the least common
//! multiple of its sources' rates, or at the fastest of them where the multiple puts a term past
//! 2^53. Every channel keeps its source's ticks; a merge restates each source's placement. Input
//! j's axis tick `x` lies at merged tick `A_j − base + floor(x × s_j × R / R_j)`: its alignment,
//! the merged recording's start, and its stretch. The header states all of it, so `expected`
//! rebuilds the merge from the header and its inputs alone.

use std::borrow::{Borrow, Cow};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{self, Seek, SeekFrom, Write};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::annotations::overlays::{
    LABEL_BYTES, OVERLAYS_AT_MOST, UNDASHED_AT_MOST,
};
use escapement_tickwave_format::annotations::persistence::{Edge, edge_anchor};
use escapement_tickwave_format::annotations::roles::DASH_AT_MOST;
use escapement_tickwave_format::annotations::{
    self, Analysis, Annotation, Carried, Citation, ExactTicks, Included, LinesOf,
};
use escapement_tickwave_format::decode::{BlockRef, DecodeError};
use escapement_tickwave_format::encode::{
    Bundle, CopiedBlock, CopiedBlocks, EncodeError, Options, encode_to,
};
use escapement_tickwave_format::header::{
    AnalogCoding, ChannelKind, ContentId, Derived, Header, JSON_SAFE,
};
use escapement_tickwave_format::mapping::{Mapping, axis_ratio};
use escapement_tickwave_format::model::{
    Channel, ChannelData, Grid, Kept, Levels, Offset, Ratio, Recording, Shaping, Source,
};
use escapement_tickwave_format::parts::line_span;
use escapement_tickwave_format::writer::{bundled_head, generator_file_name};
use serde_json::Value;

use crate::convert::{Pass, Progress, Step, counted_by, stopped, total};
use crate::derive;
use crate::recording::{Check, Opened};
use crate::shape::{
    self, AnalogCut, Keep, KeepAll, Span, bare_ticks, check_time, exact, input_mapping, off_grid,
    own_span, rounded,
};

pub mod trim;
pub mod worked;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("a merge takes at least two recordings; {0} given")]
    TooFew(usize),
    #[error("none of the {0} recordings holds a channel")]
    NoSource(usize),
    #[error("settings for input {given}, but {inputs} inputs")]
    Settings { given: usize, inputs: usize },
    #[error(transparent)]
    Read(#[from] crate::recording::Error),
    #[error("{stem}: {why}")]
    Rewrite {
        stem: String,
        why: escapement_tickwave_format::record::Rewrite,
    },
    #[error("reading {0}: {1}")]
    Io(String, std::io::Error),
    #[error("the inputs tick {rates}: their least common multiple is past 2^53")]
    Timebase { rates: String },
    #[error(
        "input {input}{stretch}: a tick of it, or of a source of it, would be a ratio of merged \
         ticks with a term past 2^53"
    )]
    Stretch {
        input: usize,
        /// The stretch, as ", stretched a/b", where there is one.
        stretch: String,
    },
    #[error("input {input} is given a stretch and two marks, which give one each")]
    TwoStretches { input: usize },
    #[error("input {input} ({stem}) is given an anchor and an alignment, which each place it")]
    AnchorAndAlign { input: usize, stem: String },
    #[error(
        "input {input} ({stem}) is given an anchor, and input 1 none: an anchored input moves so \
         its anchor lands on input 1's"
    )]
    FirstUnanchored { input: usize, stem: String },
    #[error("input {input} ({stem}): its anchor {anchor}: {why}")]
    NoAnchor {
        input: usize,
        stem: String,
        anchor: String,
        why: String,
    },
    #[error(
        "input {input} ({stem}): its anchor {anchor}: it has no channel {name:?}; it has {has:?}"
    )]
    AnchorNoChannel {
        input: usize,
        stem: String,
        anchor: String,
        name: String,
        has: Vec<String>,
    },
    /// The inputs' generators declare one paint role differently, or a declaration breaks a rule
    /// (ANNOTATIONS.md, "Roles"): every problem, joined.
    #[error("the inputs' paint roles: {0}")]
    Roles(String),
    #[error("input {input} ({stem}) has no channel {name:?}; it has {has:?}")]
    NoChannel {
        input: usize,
        stem: String,
        name: String,
        has: Vec<String>,
    },
    #[error("input {input} ({stem}): channel {name:?} is taken twice")]
    TakenTwice {
        input: usize,
        stem: String,
        name: String,
    },
    #[error("input {input} ({stem}): {name:?} is the name of another channel of the merge")]
    Clash {
        input: usize,
        stem: String,
        name: String,
    },
    #[error(
        "input {input} ({stem}): its source {index} ({format}) keeps no channel; take at least one \
         of its channels"
    )]
    SourceLeftOut {
        input: usize,
        stem: String,
        index: usize,
        format: String,
    },
    #[error("{what} for {name:?}: the merge has no channel by that name; it has {has:?}")]
    NoOutput {
        what: &'static str,
        name: String,
        has: Vec<String>,
    },
    #[error("{name:?} is given {what} twice")]
    Twice { what: &'static str, name: String },
    #[error("a unit for {0}: it is digital")]
    UnitOnDigital(String),
    #[error("{name}: {problem}")]
    Time { name: String, problem: String },
    #[error(
        "{name}: {time:?} is {ticks:.3} {grid} ticks, more than 0.01 of a {grid} tick off the grid"
    )]
    OffGrid {
        name: String,
        time: String,
        ticks: f64,
        /// Whose ticks: "merged" or "source".
        grid: &'static str,
    },
    #[error("{name}: {ticks} ticks is past 2^53")]
    Range { name: String, ticks: i128 },
    #[error("{name}: kept {span}: its from must come before its to")]
    Backwards { name: String, span: Span },
    #[error(
        "{name}: kept {span}, which leaves nothing of the ticks its input holds, {from} to {to}"
    )]
    Outside {
        name: String,
        span: Span,
        from: i64,
        to: i64,
    },
    #[error("the recording knows nothing of {name} in that stretch, so none of it can be kept")]
    NothingThere { name: String },
    #[error(
        "{name}: kept {span}; its first kept sample's phase gives a coarser grid than a later \
         run's phase needs, which a channel can't state"
    )]
    GridChanges { name: String, span: Span },
    #[error(
        "{name}: its input states a {kind:?} offset, which the merge's own offset can't add to"
    )]
    OffsetKind { name: String, kind: String },
    #[error("the merged recording would run to tick {0}, past 2^53")]
    Length(i128),
    #[error("the recordings given hold {given} sources, and the merged recording {stated}")]
    SourceCount { given: usize, stated: usize },
    #[error(
        "input {input}'s source {index} is {given}, but the merged recording's source {at} is \
         {stated}: the recordings are given in another order than the merge's, or another \
         recording"
    )]
    Order {
        input: usize,
        index: usize,
        at: usize,
        given: String,
        stated: String,
    },
    #[error(
        "the merged recording ticks {stated}, neither {lcm}, the least common multiple of the \
         recordings' rates, nor {fastest}, the fastest of them"
    )]
    NotLcm {
        stated: String,
        lcm: String,
        fastest: String,
    },
    #[error(
        "input {input}: its sources' origins or aligns state different moves, {0:?} and {1:?}",
        .moves.0, .moves.1
    )]
    Disagree {
        input: usize,
        moves: ((i128, i128), (i128, i128)),
    },
    #[error("channel {name} is of kind {kind}, which this version doesn't know")]
    UnknownKind { name: String, kind: String },
    #[error("channel {name}: input {input} has no channel {source_name:?} of its source {index}")]
    NoInputChannel {
        name: String,
        input: usize,
        index: usize,
        source_name: String,
    },
    #[error(
        "channel {name}: input {input} has more than one channel {source_name:?} of its source \
         {index}"
    )]
    Ambiguous {
        name: String,
        input: usize,
        index: usize,
        source_name: String,
    },
    #[error("channel {name} states no kept span, which a merged recording states on every channel")]
    NoKept { name: String },
    #[error(
        "derived channel {name}: its input states no product of its channels {a} and {b} in {unit:?}"
    )]
    NoDerived {
        name: String,
        a: String,
        b: String,
        unit: String,
    },
    #[error("derived channel {name}: its operands {a} and {b} are moved or cut apart")]
    DerivedApart { name: String, a: String, b: String },
    #[error("{0:?} isn't a channel worked out from others")]
    NotWorkedOut(String),
    #[error(transparent)]
    Derive(#[from] derive::Error),
    #[error("the recording's notes still name {names}: {why}")]
    StillNamed { names: String, why: String },
    #[error("the sidecar: {0}")]
    Sidecar(String),
    #[error("encoding: {0}")]
    Encode(#[from] EncodeError),
    /// The progress's stop flag was set (`Progress::stop`).
    #[error("the merge was stopped")]
    Stopped,
}

impl From<DecodeError> for Error {
    fn from(e: DecodeError) -> Self {
        Self::Read(e.into())
    }
}

impl Error {
    /// Whether a channel that was asked for isn't in an input, or in the merge.
    pub fn no_channel(&self) -> bool {
        matches!(
            self,
            Self::NoChannel { .. } | Self::AnchorNoChannel { .. } | Self::NoOutput { .. }
        )
    }
}

/// A recording to merge, as `recording::open` gives it, with what the model does not hold.
pub struct Input {
    pub recording: Recording,
    /// Its file's name without the extension: it names a clashing channel or generator apart.
    pub stem: String,
    /// The sidecar it carries, file name to text: its header's bundle, or the sidecar beside it.
    pub bundled: Option<BTreeMap<String, String>>,
    /// Each channel's coding, by index, so the merge stores the samples as the input does: None
    /// for a digital channel.
    pub codings: Vec<Option<AnalogCoding>>,
    check: Check,
    /// What its sidecar is held to.
    header: Header,
    /// What reading its bundle left out: an annotation past the recording's end, or a second of
    /// one id.
    left_out: Vec<String>,
}

impl Input {
    /// The recording `input` holds, with no block decoded: the merge decodes the channels it
    /// takes before it writes. The sidecar is its bundle; the caller may give it one found
    /// beside the file instead.
    pub fn read(
        input: Arc<dyn crate::input::Input>,
        stem: impl Into<String>,
    ) -> Result<Self, Error> {
        let stem = stem.into();
        if let Some(why) = crate::recording::rewrite_check(&*input, "merging")? {
            return Err(Error::Rewrite { stem, why });
        }
        let Opened {
            header,
            bundled,
            left_out,
            mut recording,
            check,
        } = crate::recording::open(input)?;
        // Its title and meta go with its source, which the merged recording's own don't keep. A
        // recording of several sources is a merge, whose title and meta are none of theirs: each has
        // its own recording's, where that had any.
        if let [only] = &mut recording.sources[..]
            && only.title.is_none()
            && only.meta.is_empty()
        {
            only.title.clone_from(&header.title);
            only.meta.clone_from(&header.meta);
        }
        Ok(Self {
            recording,
            stem,
            bundled,
            codings: header.channels.iter().map(|c| c.coding()).collect(),
            check,
            header,
            left_out,
        })
    }

    /// The recording's, as its file says.
    pub fn content_id(&self) -> ContentId {
        self.header.content_id
    }

    /// Where channel `channel`'s source's ticks lie on the recording's own axis; None for one past
    /// the last, or a source whose ticks the axis can't place.
    pub fn mapping(&self, channel: usize) -> Option<Mapping> {
        input_mapping(&self.recording, self.recording.channels.get(channel)?)
    }
}

#[derive(Clone, Debug, Default)]
pub struct InputSettings {
    /// A move: a time at the merged rate, positive later, a whole number of merged ticks or a
    /// decimal with a unit, within 0.01 of a merged tick, or taken to the nearest where one is
    /// under 1/100 of the fastest source's (`fine`). Or two marks, `x@y,x@y`: each an event's
    /// time in the input's own time and the merged time it takes, each with a unit or 0, which
    /// give a move and a stretch.
    pub align: Option<String>,
    /// A stretch of the input's ticks: a ratio `a/b`, or a change such as `+20ppm`.
    pub stretch: Option<String>,
    /// The channels to take, by the input's names, in order, each renamed where a name is given.
    /// None given takes every channel under its own name.
    pub channels: Vec<(String, Option<String>)>,
    /// Its derived channels that don't come along under their own names, by those names: each with
    /// its new name, or None to leave it out.
    pub derived: Vec<(String, Option<String>)>,
    /// An anchor, which places the input as an alignment does: it moves so its anchor lands where
    /// input 1's lies. Input 1 takes one where any input does.
    pub anchor: Option<Anchor>,
}

/// Where an input's anchor lies, in the input's own time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// An annotation's start, a tick of the input's axis, with its channels and the one it
    /// measures, by the input's own names for them.
    Annotation {
        start: i64,
        channels: Vec<String>,
        measure: Option<String>,
    },
    /// The first edge of a digital channel, by the input's own name for it, that rises, or falls,
    /// at or after a time in the input's own time, or from its start.
    Edge {
        channel: String,
        rise: bool,
        from: Option<String>,
    },
}

impl Anchor {
    /// An edge as `--anchor` gives one: `<channel>:rise` or `<channel>:fall`, then `@<time>` where
    /// it has one, split as a persistence anchor's edge is (`edge_anchor`).
    pub fn edge(text: &str) -> Result<Self, String> {
        let (channel, rise, from) = match edge_anchor(text) {
            Ok((channel, Edge::Rise, from)) => (channel, true, from),
            Ok((channel, Edge::Fall, from)) => (channel, false, from),
            _ => {
                return Err(format!(
                    "{text:?}: an edge is <channel>:rise or <channel>:fall, then @<time> where it \
                     has one"
                ));
            }
        };
        from.map(check_time).transpose()?;
        Ok(Self::Edge {
            channel: channel.to_owned(),
            rise,
            from: from.map(str::to_owned),
        })
    }
}

impl std::fmt::Display for Anchor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Anchor::Annotation { start, .. } => write!(f, "tick {start}"),
            Anchor::Edge {
                channel,
                rise,
                from,
            } => {
                write!(f, "{channel}:{}", if *rise { "rise" } else { "fall" })?;
                match from {
                    Some(t) => write!(f, "@{t}"),
                    None => Ok(()),
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    /// By input, in order; an input past the end takes the defaults.
    pub inputs: Vec<InputSettings>,
    /// Output channels to move, by name, each by a time in its source's own time, on its source's
    /// grid.
    pub offsets: Vec<(String, String)>,
    /// Output channels to keep part of, by name, each end in the channel's own input time.
    pub keeps: Vec<Keep>,
    /// The part to keep of every channel `keeps` leaves out, each end in its own input's time.
    pub keep_all: KeepAll,
    /// Analog output channels' units, by name.
    pub units: Vec<(String, String)>,
    pub title: Option<String>,
    pub meta: BTreeMap<String, String>,
    pub level: i32,
    pub block_kib: u32,
    /// The merged file's name without its extension, which names the generator files it bundles.
    pub stem: String,
    /// Overlay the channels the inputs share: for each name two or more inputs give an analog or
    /// derived channel, an `[[overlay]]` table of each input's (ANNOTATIONS.md, "Overlays"). The
    /// merged recording then bundles nothing, and `Merged::sidecar` holds its whole sidecar,
    /// tables and carried generator files, to go beside it.
    pub overlay: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            inputs: Vec::new(),
            offsets: Vec::new(),
            keeps: Vec::new(),
            keep_all: KeepAll::default(),
            units: Vec::new(),
            title: None,
            meta: BTreeMap::new(),
            level: 19,
            block_kib: 1024,
            stem: "merged".into(),
            overlay: false,
        }
    }
}

/// Something the merge did that its settings didn't say, or that a capture's files do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    /// A derived channel not carried: an operand is not taken, or its operands are moved or cut
    /// apart, which would leave them no longer sharing their samples.
    DerivedLeftOut {
        input: usize,
        stem: String,
        name: String,
        why: String,
    },
    /// A generator renamed, since an earlier input's took its name.
    GeneratorRenamed {
        input: usize,
        from: String,
        to: String,
    },
    /// Hand-written annotations not carried: their times are the input's.
    HandWrittenLeftOut {
        input: usize,
        stem: String,
        count: usize,
    },
    /// What else a hand-written file holds, which is the input's too: how many of each, by what
    /// they're called.
    TablesLeftOut {
        input: usize,
        stem: String,
        counts: Vec<(usize, &'static str)>,
    },
    /// A sidecar file that doesn't read, left out.
    Unread {
        input: usize,
        stem: String,
        file: String,
    },
    /// Generated annotations carried into the merged recording's sidecar.
    AnnotationsCarried {
        input: usize,
        stem: String,
        count: usize,
    },
    /// Generated annotations left out: on no channel the merge takes, or before the merged
    /// recording's start or past its end.
    AnnotationsLeftOut {
        input: usize,
        stem: String,
        count: usize,
        why: &'static str,
    },
    /// Lines of generators' files left out, since the input's own readers leave them out: they
    /// don't read, or break a rule against its recording. `named` gives the first few, each by its
    /// full id with why.
    LinesLeftOut {
        input: usize,
        stem: String,
        count: usize,
        named: Vec<String>,
    },
    /// A sidecar, or one of its generators' files, left out since it was made for another
    /// recording than the input: `whole` where the hand-written file says so.
    OtherRecording {
        input: usize,
        stem: String,
        file: String,
        whole: bool,
        made_for: String,
        recording: String,
    },
    /// Generated annotations carried with keys or `measure`s this version doesn't know, which a
    /// later minor version of their generator's file may add, each named as
    /// `annotations::Lines::carrying` names it.
    KeysCarried {
        input: usize,
        stem: String,
        generator: String,
        keys: Vec<String>,
    },
    /// No overlay to write, as no two inputs give an analog or derived channel one name: the
    /// merged recording bundles its sidecar as it would without `Settings::overlay`.
    NoOverlays,
    /// More names shared than a sidecar holds overlays: the first `OVERLAYS_AT_MOST` overlaid.
    OverlaysLeftOut { shared: usize },
    /// A Saleae export's digital files start at different times, `later` the latest and `by` how
    /// long after `first`, the earliest. They may be of two captures.
    StartsApart {
        first: String,
        later: String,
        by: String,
    },
    /// A CSV file's digital channel ends at its last cell, `at` from the first row's time, and the
    /// table goes on without it.
    EndsEarly { channel: String, at: String },
}

impl Note {
    /// Whether it loses something a reader may miss.
    pub fn warns(&self) -> bool {
        !matches!(
            self,
            Note::GeneratorRenamed { .. }
                | Note::AnnotationsCarried { .. }
                | Note::KeysCarried { .. }
                | Note::NoOverlays
        )
    }
}

impl std::fmt::Display for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Note::DerivedLeftOut {
                input,
                stem,
                name,
                why,
            } => write!(
                f,
                "input {input} ({stem}): derived channel {name} left out: {why}"
            ),
            Note::GeneratorRenamed { input, from, to } => write!(
                f,
                "input {input}: generator {from} renamed {to}, since an earlier input's has its name"
            ),
            Note::HandWrittenLeftOut { input, stem, count } => write!(
                f,
                "input {input} ({stem}): {count} hand-written annotation{} left out, since their \
                 times are the input's",
                if *count == 1 { "" } else { "s" }
            ),
            Note::TablesLeftOut {
                input,
                stem,
                counts,
            } => {
                let each: Vec<String> = (counts.iter())
                    .map(|&(n, what)| format!("{n} {what}{}", if n == 1 { "" } else { "s" }))
                    .collect();
                write!(
                    f,
                    "input {input} ({stem}): {} left out: add what you need to the merge again",
                    each.join(", ")
                )
            }
            Note::Unread { input, stem, file } => write!(
                f,
                "input {input} ({stem}): its sidecar's {file} does not read, and is left out"
            ),
            Note::AnnotationsCarried { input, stem, count } => write!(
                f,
                "input {input} ({stem}): {count} generated annotation{} carried",
                if *count == 1 { "" } else { "s" }
            ),
            Note::AnnotationsLeftOut {
                input,
                stem,
                count,
                why,
            } => write!(
                f,
                "input {input} ({stem}): {count} generated annotation{} left out: {why}",
                if *count == 1 { "" } else { "s" }
            ),
            Note::LinesLeftOut {
                input,
                stem,
                count,
                named,
            } => {
                let more = match count.saturating_sub(named.len()) {
                    0 => String::new(),
                    more => format!("; and {more} more"),
                };
                write!(
                    f,
                    "input {input} ({stem}): {count} generated annotation{} left out for breaking \
                     ANNOTATIONS.md's rules: {}{more}",
                    if *count == 1 { "" } else { "s" },
                    named.join("; ")
                )
            }
            Note::OtherRecording {
                input,
                stem,
                file,
                whole,
                made_for,
                recording,
            } => {
                let left_out = match whole {
                    true => format!("its sidecar is left out: {file}"),
                    false => format!("its sidecar's {file} is left out: it"),
                };
                write!(
                    f,
                    "input {input} ({stem}): {left_out} was made for {made_for}, but the \
                     recording is {recording}"
                )
            }
            Note::KeysCarried {
                input,
                stem,
                generator,
                keys,
            } => write!(
                f,
                "input {input} ({stem}): generator {generator}'s annotations carried what this \
                 version doesn't know, {}",
                keys.join(", ")
            ),
            Note::NoOverlays => write!(
                f,
                "no two inputs give an analog or derived channel one name, so no overlay is \
                 written, and the sidecar is bundled"
            ),
            Note::OverlaysLeftOut { shared } => write!(
                f,
                "the inputs share {shared} names, and a sidecar holds {OVERLAYS_AT_MOST} overlays \
                 at most: the first {OVERLAYS_AT_MOST} are written"
            ),
            Note::StartsApart { first, later, by } => write!(
                f,
                "the files start at different times: {later} {by} after {first}. A Logic MSO's two \
                 ports do that, but files of two captures don't belong in one folder"
            ),
            // Not the name first: the viewers write a note's first letter as a capital.
            Note::EndsEarly { channel, at } => write!(
                f,
                "channel {channel} ends at {at}: nothing is known of it after that"
            ),
        }
    }
}

pub struct Merged {
    pub header: Header,
    pub notes: Vec<Note>,
    /// The merged recording's whole sidecar where it bundles none, to go beside it: each file's
    /// name and text, the hand-written file first. Only `Settings::overlay` gives one.
    pub sidecar: Option<Vec<(String, String)>>,
    /// Where what lies on each input's axis went; None for one whose sources the axis can't place.
    pub places: Vec<Option<Places>>,
}

pub(crate) fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn reduced(r: Ratio) -> (u128, u128) {
    let (n, d) = (u128::from(r.num()), u128::from(r.den()));
    let g = gcd(n, d);
    (n / g, d / g)
}

fn rate(r: Ratio) -> String {
    format!("{}/{}", r.num(), r.den())
}

/// A stretch as a refusal names it: nothing for none.
fn stretched(s: Ratio) -> String {
    if s.num() == s.den() {
        String::new()
    } else {
        format!(", stretched {}", rate(s))
    }
}

/// A ratio of two u128 terms in lowest terms, as a `Ratio` where both fit below 2^53.
fn ratio_of(num: u128, den: u128) -> Option<Ratio> {
    let g = gcd(num, den).max(1);
    let (num, den) = (num / g, den / g);
    let safe = |v: u128| v < u128::from(JSON_SAFE);
    (safe(num) && safe(den))
        .then(|| Ratio::new(num as u64, den as u64))
        .flatten()
}

/// The least common multiple of `rates`, one rate at least: their reduced numerators' lcm over
/// their reduced denominators' gcd, the slowest rate at which each one's tick is a whole number
/// of ticks.
pub fn merged_timebase(rates: &[Ratio]) -> Result<Ratio, Error> {
    let too_big = || Error::Timebase {
        rates: rates
            .iter()
            .map(|&r| rate(r))
            .collect::<Vec<_>>()
            .join(", "),
    };
    let (mut num, mut den) = reduced(rates[0]);
    for &r in &rates[1..] {
        let (n, d) = reduced(r);
        num = num.checked_mul(n / gcd(num, n)).ok_or_else(too_big)?;
        den = gcd(den, d);
    }
    if num >= u128::from(JSON_SAFE) {
        return Err(too_big());
    }
    Ok(Ratio::new(num as u64, den as u64).expect("positive terms"))
}

/// The fastest of `rates`, one rate at least.
pub fn fastest_rate(rates: &[Ratio]) -> Ratio {
    rates
        .iter()
        .copied()
        .reduce(|a, b| if a.less_than(b) { b } else { a })
        .expect("at least one rate")
}

/// The rate of each source of `inputs`.
fn rates(inputs: &[Input]) -> Vec<Ratio> {
    (inputs.iter())
        .flat_map(|i| i.recording.sources.iter().map(|s| s.timebase))
        .collect()
}

/// Whether a tick at `timebase` is under 1/100 of the fastest of `rates`: the nearest one is then
/// closer to any time than an instrument there could tell.
fn fine(timebase: Ratio, rates: &[Ratio]) -> bool {
    let fastest = fastest_rate(rates);
    let product = |a: u64, b: u64| u128::from(a) * u128::from(b);
    product(timebase.num(), fastest.den()) > 100 * product(fastest.num(), timebase.den())
}

/// A time at `timebase` in whole ticks, within 0.01 of one; `grid` names whose ticks they are.
fn on_grid(name: &str, text: &str, timebase: Ratio, grid: &'static str) -> Result<i64, Error> {
    let (ticks, off) = nearest(name, text, timebase, grid)?;
    off.map_or(Ok(ticks), Err)
}

/// A time at `timebase` to the nearest whole tick, and the refusal of one more than 0.01 of a tick
/// from it.
fn nearest(
    name: &str,
    text: &str,
    timebase: Ratio,
    grid: &'static str,
) -> Result<(i64, Option<Error>), Error> {
    let time = |problem| Error::Time {
        name: name.to_owned(),
        problem,
    };
    let e = exact(text, timebase).map_err(time)?;
    let ticks = rounded(text, &e).map_err(time)?;
    if ticks.unsigned_abs() >= JSON_SAFE {
        return Err(Error::Range {
            name: name.to_owned(),
            ticks: i128::from(ticks),
        });
    }
    let off = off_grid(&e, ticks).then(|| {
        let t = e.numerator as f64 / e.denominator as f64;
        Error::OffGrid {
            name: name.to_owned(),
            time: text.to_owned(),
            ticks: if e.negative { -t } else { t },
            grid,
        }
    });
    Ok((ticks, off))
}

/// A stretch as `--stretch` takes it: a ratio `a/b`, or a change in parts per million, signed:
/// `+20ppm` is 1,000,020 / 1,000,000. Above 1 lengthens the input's ticks.
pub fn parse_stretch(text: &str) -> Result<Ratio, String> {
    let text = text.trim();
    let bad = || format!("{text:?}: a stretch is a ratio a/b, or a change such as +20ppm");
    if let Some((a, b)) = text.split_once('/') {
        let (a, b) = (a.trim().parse::<u64>(), b.trim().parse::<u64>());
        let (Ok(a), Ok(b)) = (a, b) else {
            return Err(bad());
        };
        return ratio_of(u128::from(a), u128::from(b))
            .filter(|_| a > 0 && b > 0)
            .ok_or_else(bad);
    }
    let number = text.strip_suffix("ppm").ok_or_else(bad)?.trim();
    let (negative, digits) = match number.as_bytes().first() {
        Some(b'-') => (true, &number[1..]),
        Some(b'+') => (false, &number[1..]),
        _ => (false, number),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() && fraction.is_empty()
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
        || fraction.len() > 12
    {
        return Err(bad());
    }
    let scale = 10u128.pow(fraction.len() as u32);
    let ppm = format!("{whole}{fraction}")
        .parse::<u128>()
        .map_err(|_| bad())?;
    let one = 1_000_000 * scale;
    let num = if negative {
        one.checked_sub(ppm).filter(|&n| n > 0).ok_or_else(bad)?
    } else {
        one.checked_add(ppm).ok_or_else(bad)?
    };
    ratio_of(num, one).ok_or_else(bad)
}

/// An input's alignment as `--align` gives it: a move at the merged rate, or two marks, each a
/// time in the input's own time and the time it takes on the merged axis, which give a move and a
/// stretch.
enum Alignment {
    Move(String),
    /// Each mark's input time and merged time, in exact seconds.
    Marks([(ExactTicks, ExactTicks); 2]),
}

/// An exact time in seconds as a signed ratio of its numerator and its positive denominator.
fn signed(t: &ExactTicks) -> (i128, i128) {
    (
        if t.negative {
            -t.numerator
        } else {
            t.numerator
        },
        t.denominator,
    )
}

/// A mark, `x@y`, in exact seconds. A bare number, ticks in every other time, is refused but for 0:
/// ticks of which axis, a mark doesn't say.
fn mark(text: &str) -> Result<(ExactTicks, ExactTicks), String> {
    let (x, y) = text.split_once('@').ok_or_else(|| {
        format!("{text:?}: a mark is the input's time and the merged time, as 1.5ms@2.25ms")
    })?;
    let seconds = |t: &str| match bare_ticks(t) {
        Some(n) if n != 0 => Err(format!(
            "{t:?}: a mark's time takes a unit, as 1.5ms@2.25ms"
        )),
        _ => exact(t, Ratio::ONE),
    };
    Ok((seconds(x)?, seconds(y)?))
}

/// Checks a mark's syntax, `x@y`: each a decimal with a unit, or 0.
pub fn check_mark(text: &str) -> Result<(), String> {
    mark(text).map(drop)
}

impl Alignment {
    fn parse(name: &str, text: &str) -> Result<Self, Error> {
        let time = |problem| Error::Time {
            name: name.to_owned(),
            problem,
        };
        let Some((a, b)) = text.split_once(',') else {
            return Ok(Self::Move(text.to_owned()));
        };
        Ok(Self::Marks([
            mark(a).map_err(time)?,
            mark(b).map_err(time)?,
        ]))
    }
}

/// Where input j's axis lies on the merged axis: its tick `x` at merged tick
/// `moved + floor(x × q)`, `q = stretch × R / R_j`, with `moved = align − base`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct InputMap {
    q: Ratio,
    stretch: Ratio,
    align: i64,
    moved: i64,
}

impl InputMap {
    /// The merged axis is the input's own.
    const SAME: Self = Self {
        q: Ratio::ONE,
        stretch: Ratio::ONE,
        align: 0,
        moved: 0,
    };
}

/// A source of an input as the input's axis has it and as the merged one does: an annotation's
/// times go by its ticks, so the annotation keeps the edges it marks (ANNOTATIONS.md, "Merging").
#[derive(Clone, Copy)]
struct Landing {
    own: Mapping,
    merged: Mapping,
    q: Ratio,
}

impl Landing {
    /// `source` of an input at `own_rate`, placed by `map` on an axis at `timebase`. None where a
    /// tick of it can't be placed there. A channel's offset in the input moves its ticks alike on
    /// both axes, so it's left out.
    fn new(source: &Source, own_rate: Ratio, map: InputMap, timebase: Ratio) -> Option<Self> {
        let own = source.stretch.unwrap_or(Ratio::ONE);
        let m = compose(source.stretch, map.stretch)
            .and_then(|st| axis_ratio(st, timebase, source.timebase))?;
        let origin = i64::try_from(source_ticks(source, map).0).ok()?;
        Some(Self {
            own: Mapping::new(
                source.origin,
                0,
                axis_ratio(own, own_rate, source.timebase)?,
            ),
            merged: Mapping::new(origin, 0, m),
            q: map.q,
        })
    }

    /// For a channel the merge moves by `ticks` of its source's.
    fn moved(self, ticks: i64) -> Self {
        Self {
            merged: Mapping::new(self.merged.origin(), ticks, self.merged.m()),
            ..self
        }
    }

    fn at(&self, k: i64) -> i128 {
        i128::from(self.merged.axis_saturating(k))
    }

    /// Input tick `x` on the merged axis: where the source tick at `x` lies. Between two source
    /// ticks, as far past the earlier one as `x` is in the input, and never on it or past the
    /// later one.
    fn tick(&self, x: i64) -> i128 {
        let next = self.own.first_at(x);
        if self.own.axis(next) == Some(x) {
            return self.at(next);
        }
        let last = next.saturating_sub(1);
        let past = scaled(x.saturating_sub(self.own.axis_saturating(last)), self.q);
        (self.at(last) + past.max(1)).min(self.at(next))
    }

    /// The end of a span from `start` to `end` on the input's axis: past every source tick the span
    /// holds, where a merged tick can hold two.
    fn end(&self, start: i64, end: i64) -> i128 {
        let next = self.own.first_at(end);
        let tick = self.tick(end);
        if self.own.first_at(start) < next {
            tick.max(self.at(next.saturating_sub(1)) + 1)
        } else {
            tick
        }
    }
}

/// What an annotation on `channels` that measures `measure` goes by, each a source of its input and
/// the ticks the merge moves it by, from the channels `taken`: the channel it measures, as the merge
/// moves it, else its channels' source, moved where the merge moves them all alike. Else each of
/// their sources, unmoved, since no span is right for two channels moved apart. No channel named is
/// every one taken. Empty where the merge takes none of them.
fn carriers<'a, Name: Borrow<str> + Ord>(
    taken: &BTreeMap<Name, (usize, i64)>,
    channels: impl Iterator<Item = &'a str>,
    measure: Option<&str>,
) -> Vec<(usize, i64)> {
    if let Some(&measured) = measure.and_then(|m| taken.get(m)) {
        return vec![measured];
    }
    let named: BTreeSet<&str> = channels.collect();
    let mut by: Vec<(usize, i64)> = if named.is_empty() {
        taken.values().copied().collect()
    } else {
        named.iter().filter_map(|n| taken.get(n)).copied().collect()
    };
    by.sort_unstable();
    by.dedup();
    if by.len() > 1 {
        by.iter_mut().for_each(|(_, moved)| *moved = 0);
        by.dedup();
    }
    by
}

/// `floor(x × q)`.
fn scaled(x: i64, q: Ratio) -> i128 {
    (i128::from(x) * i128::from(q.num())).div_euclid(i128::from(q.den()))
}

/// One merged channel: where its data comes from, how it is cut and moved, in its source's ticks,
/// and what the header states of it.
#[derive(Clone, Debug)]
struct ChannelMap {
    input: usize,
    channel: usize,
    name: String,
    source: u32,
    /// The source-tick cut `from..to`, and whether it cuts the channel's own span, and its end.
    from: i64,
    to: i64,
    cut: bool,
    end_cut: bool,
    /// An analog channel's samples skipped, then kept.
    samples: Option<(u64, u64)>,
    /// A cut digital channel's edges kept, once counted.
    edges: Option<u64>,
    shaping: Shaping,
    unit: Option<String>,
}

struct Layout {
    timebase: Ratio,
    length: i64,
    inputs: Vec<InputMap>,
    channels: Vec<ChannelMap>,
    derived: Vec<Derived>,
}

/// `ticks` as an i64 within 2^53 either side of 0, as FORMAT.md holds every tick.
fn within(name: impl FnOnce() -> String, ticks: i128) -> Result<i64, Error> {
    if ticks.unsigned_abs() < u128::from(JSON_SAFE) {
        Ok(ticks as i64)
    } else {
        Err(Error::Range {
            name: name(),
            ticks,
        })
    }
}

/// `stretch × more`, in lowest terms, where both terms stay below 2^53.
fn compose(stretch: Option<Ratio>, more: Ratio) -> Option<Ratio> {
    let s = stretch.unwrap_or(Ratio::ONE);
    ratio_of(
        u128::from(s.num()) * u128::from(more.num()),
        u128::from(s.den()) * u128::from(more.den()),
    )
}

/// The name in the merge of input `number`'s channel `own`: `new` where one is given, which none
/// of `taken` may be, else its own, told apart from them.
fn name_in(
    new: Option<&str>,
    own: &str,
    number: usize,
    input: &Input,
    taken: &BTreeSet<String>,
) -> Result<String, Error> {
    match new {
        Some(new) if taken.contains(new) => Err(Error::Clash {
            input: number,
            stem: input.stem.clone(),
            name: new.to_owned(),
        }),
        Some(new) => Ok(new.to_owned()),
        None => Ok(unique(own, &input.stem, taken)),
    }
}

/// `name` made unique against `taken`: `<stem>/<name>`, then `<stem>-2/<name>`, and so on, as
/// web/src/merged-source.ts names them.
fn unique(name: &str, stem: &str, taken: &BTreeSet<String>) -> String {
    let mut out = name.to_owned();
    let mut n = 1;
    while taken.contains(&out) {
        out = if n == 1 {
            format!("{stem}/{name}")
        } else {
            format!("{stem}-{n}/{name}")
        };
        n += 1;
    }
    out
}

/// A generator's name made unique against `taken`: `<stem>-<name>`, then `<stem>-2-<name>`, what
/// a generator's name can't hold written `_` in the stem (ANNOTATIONS.md, "Merging").
fn unique_generator(name: &str, stem: &str, taken: &BTreeSet<String>) -> String {
    let stem: String = stem
        .chars()
        .map(|c| match c {
            '/' | '\\' => '_',
            c if c.is_whitespace() => '_',
            c => c,
        })
        .collect();
    let mut out = name.to_owned();
    let mut n = 1;
    while taken.contains(&out) {
        out = if n == 1 {
            format!("{stem}-{name}")
        } else {
            format!("{stem}-{n}-{name}")
        };
        n += 1;
    }
    out
}

/// The most lines `Note::LinesLeftOut` names.
const LINES_NAMED: usize = 8;

/// What a merge takes of its inputs, before it places them on an axis: the channels, renamed,
/// the derived channels, and each setting resolved to its channel.
struct Chosen {
    /// Each output channel: input, input channel, name.
    channels: Vec<(usize, usize, String)>,
    /// Each derived channel carried: its input, the output's, and the input's own.
    derived: Vec<(usize, Derived, Derived)>,
    /// Each output channel's own move, in its source's ticks.
    offsets: Vec<Option<i64>>,
    /// Each output channel's kept span, in its input's ticks.
    keeps: Vec<Option<Span>>,
    units: Vec<Option<String>>,
    /// Each input's stretch as given, its alignment, and its anchor, found.
    stretches: Vec<Option<Ratio>>,
    aligns: Vec<Option<Alignment>>,
    anchors: Vec<Option<Anchored>>,
}

/// An input's anchor, found.
#[derive(Clone, Debug)]
enum Anchored {
    /// A tick of the input's axis where an annotation starts, and the input's sources it goes by;
    /// none where the input has none of its channels.
    Annotation { start: i64, sources: Vec<usize> },
    /// A tick of the input's source `source`, its channel's own offset added: where an edge lies.
    Source { source: usize, tick: i64 },
}

/// Where input `number`'s `anchor` lies: an edge is looked for through its channel's index, and an
/// annotation goes by the channels `taken`, or its own where the merge takes none of them.
fn anchored(
    number: usize,
    input: &Input,
    anchor: &Anchor,
    taken: impl Fn(usize) -> bool,
) -> Result<Anchored, Error> {
    let (channel, rise, from) = match anchor {
        Anchor::Annotation {
            start,
            channels,
            measure,
        } => {
            // An anchor lies in its input, before any move of the merge's.
            let by = |taken: &dyn Fn(usize) -> bool| {
                let own = (input.recording.channels.iter().enumerate())
                    .filter(|&(c, _)| taken(c))
                    .map(|(_, c)| (c.name.as_str(), (c.source as usize, 0)))
                    .collect();
                carriers(
                    &own,
                    channels.iter().map(String::as_str),
                    measure.as_deref(),
                )
            };
            let mut found = by(&taken);
            if found.is_empty() {
                found = by(&|_| true);
            }
            return Ok(Anchored::Annotation {
                start: *start,
                sources: found.into_iter().map(|(source, _)| source).collect(),
            });
        }
        Anchor::Edge {
            channel,
            rise,
            from,
        } => (channel, *rise, from),
    };
    let refused = |why: String| Error::NoAnchor {
        input: number,
        stem: input.stem.clone(),
        anchor: anchor.to_string(),
        why,
    };
    let r = &input.recording;
    let Some(c) = r.channels.iter().position(|c| c.name == *channel) else {
        if r.derived.iter().any(|d| d.name == *channel) {
            return Err(refused(format!(
                "{channel:?} is a derived channel, and an edge is a digital channel's"
            )));
        }
        return Err(Error::AnchorNoChannel {
            input: number,
            stem: input.stem.clone(),
            anchor: anchor.to_string(),
            name: channel.clone(),
            has: r.channels.iter().map(|c| c.name.clone()).collect(),
        });
    };
    let ch = &r.channels[c];
    if !matches!(ch.data, ChannelData::Digital(_)) {
        return Err(refused(format!(
            "{channel:?} is analog, and an edge is a digital channel's"
        )));
    }
    // The first tick at or after the time: an edge lies on a tick.
    let at = match from {
        Some(t) => {
            let (n, d) = signed(&exact(t, r.timebase).map_err(refused)?);
            (-(-n).div_euclid(d)).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
        }
        None => i64::MIN,
    };
    let edge = if rise { "rising" } else { "falling" };
    let k = input.check.first_edge(c, at, rise)?.ok_or_else(|| {
        refused(match from {
            Some(t) => format!("{channel:?} has no {edge} edge at or after {t}"),
            None => format!("{channel:?} has no {edge} edge"),
        })
    })?;
    Ok(Anchored::Source {
        source: ch.source as usize,
        tick: k + ch.shaping.offset.as_ref().map_or(0, |o| o.ticks),
    })
}

/// The merge's plan from its settings.
struct Plan {
    layout: Layout,
    /// Each derived channel of the layout's: its input, its name there, and its name in the merge.
    derived: Vec<(usize, String, String)>,
    notes: Vec<Note>,
    /// The tables `Settings::overlay` writes.
    overlays: Vec<Shared>,
}

fn plan(inputs: &[Input], settings: &Settings) -> Result<Plan, Error> {
    if settings.inputs.len() > inputs.len() {
        return Err(Error::Settings {
            given: settings.inputs.len(),
            inputs: inputs.len(),
        });
    }
    let (chosen, mut notes) = choose(inputs, settings)?;
    // FORMAT.md, "Times": the least common multiple of the sources' rates, where every term it
    // puts on the axis stays below 2^53; otherwise the fastest of them.
    let rates = rates(inputs);
    // Recordings that hold no channel hold no source: nothing to tick at.
    if rates.is_empty() {
        return Err(Error::NoSource(inputs.len()));
    }
    let fastest = fastest_rate(&rates);
    // Only a tick, a ratio or the length past 2^53 moves the merge to the fastest rate; any other
    // refusal stands.
    let past_2_53 = |e: &Error| {
        matches!(
            e,
            Error::Stretch { .. } | Error::Length(_) | Error::Range { .. }
        )
    };
    let mut layout = match merged_timebase(&rates) {
        Ok(lcm) => match place(inputs, &chosen, lcm) {
            Err(e) if past_2_53(&e) && reduced(lcm) != reduced(fastest) => {
                place(inputs, &chosen, fastest)
            }
            placed => placed,
        },
        Err(_) => place(inputs, &chosen, fastest),
    }?;
    notes.extend(derived_notes(inputs, &chosen, &layout));
    let overlays = if settings.overlay {
        overlays(inputs, &chosen, &layout, &mut notes)
    } else {
        Vec::new()
    };
    let derived: Vec<_> = (chosen.derived.iter())
        .filter(|(_, d, _)| layout.derived.iter().any(|e| e.name == d.name))
        .map(|(j, d, own)| (*j, own.name.clone(), d.name.clone()))
        .collect();
    name_levels(inputs, &mut layout, &derived);
    Ok(Plan {
        layout,
        derived,
        notes,
        overlays,
    })
}

/// Gives each digital channel worked out from another its input's levels of that channel, by its name
/// in the merge: none where the merge leaves it out. `derived` is as `Plan` has it.
fn name_levels(inputs: &[Input], layout: &mut Layout, derived: &[(usize, String, String)]) {
    let own = |c: &ChannelMap| &inputs[c.input].recording.channels[c.channel];
    let stored = |c: &ChannelMap| (c.input, own(c).name.clone(), c.name.clone());
    let mut named: Vec<_> = layout.channels.iter().map(stored).collect();
    named.extend_from_slice(derived);
    for c in &mut layout.channels {
        c.shaping.levels = own(c).shaping.levels.as_ref().and_then(|levels| {
            let (.., of) = (named.iter()).find(|(j, of, _)| (*j, of) == (c.input, &levels.of))?;
            Some(Levels {
                of: of.clone(),
                ..levels.clone()
            })
        });
    }
}

/// The channels a merge takes and the settings resolved to them.
fn choose(inputs: &[Input], settings: &Settings) -> Result<(Chosen, Vec<Note>), Error> {
    let defaults = InputSettings::default();
    let input_settings = |j: usize| settings.inputs.get(j).unwrap_or(&defaults);
    let mut notes = Vec::new();
    for (j, input) in inputs.iter().enumerate() {
        let s = input_settings(j);
        if s.anchor.is_some() && s.align.is_some() {
            return Err(Error::AnchorAndAlign {
                input: j + 1,
                stem: input.stem.clone(),
            });
        }
        if s.anchor.is_some() && input_settings(0).anchor.is_none() {
            return Err(Error::FirstUnanchored {
                input: j + 1,
                stem: input.stem.clone(),
            });
        }
    }

    // Each output channel: (input, input channel, name), named in order, an input's derived
    // channels after its stored ones.
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut chosen: Vec<(usize, usize, String)> = Vec::new();
    let mut derived = Vec::new();
    let mut stretches = Vec::with_capacity(inputs.len());
    let mut aligns = Vec::with_capacity(inputs.len());
    let mut anchors = Vec::with_capacity(inputs.len());
    for (j, input) in inputs.iter().enumerate() {
        let number = j + 1;
        let r = &input.recording;
        let s = input_settings(j);
        let name = format!("input {number}'s alignment");
        let align = s
            .align
            .as_deref()
            .map(|a| Alignment::parse(&name, a))
            .transpose()?;
        let stretch = s
            .stretch
            .as_deref()
            .map(|t| {
                parse_stretch(t).map_err(|problem| Error::Time {
                    name: format!("input {number}'s stretch"),
                    problem,
                })
            })
            .transpose()?;
        if stretch.is_some() && matches!(align, Some(Alignment::Marks(_))) {
            return Err(Error::TwoStretches { input: number });
        }
        stretches.push(stretch);
        aligns.push(align);
        let wanted: Vec<(usize, Option<&str>)> = if s.channels.is_empty() {
            (0..r.channels.len()).map(|c| (c, None)).collect()
        } else {
            let mut seen = BTreeSet::new();
            let mut wanted = Vec::with_capacity(s.channels.len());
            for (name, new) in &s.channels {
                let c = r
                    .channels
                    .iter()
                    .position(|c| c.name == *name)
                    .ok_or_else(|| Error::NoChannel {
                        input: number,
                        stem: input.stem.clone(),
                        name: name.clone(),
                        has: r.channels.iter().map(|c| c.name.clone()).collect(),
                    })?;
                if !seen.insert(c) {
                    return Err(Error::TakenTwice {
                        input: number,
                        stem: input.stem.clone(),
                        name: name.clone(),
                    });
                }
                wanted.push((c, new.as_deref()));
            }
            wanted
        };
        let taken_here = |c| wanted.iter().any(|&(w, _)| w == c);
        anchors.push(
            (s.anchor.as_ref())
                .map(|a| anchored(number, input, a, taken_here))
                .transpose()?,
        );
        let mut names_in: BTreeMap<&str, String> = BTreeMap::new();
        for (c, new) in wanted {
            let name = name_in(new, &r.channels[c].name, number, input, &taken)?;
            taken.insert(name.clone());
            names_in.insert(&r.channels[c].name, name.clone());
            chosen.push((j, c, name));
        }
        for (s, source) in r.sources.iter().enumerate() {
            if !chosen
                .iter()
                .any(|&(i, c, _)| i == j && r.channels[c].source as usize == s)
            {
                return Err(Error::SourceLeftOut {
                    input: number,
                    stem: input.stem.clone(),
                    index: s,
                    format: source.format.to_string(),
                });
            }
        }
        let mut given: BTreeMap<&str, Option<&str>> = BTreeMap::new();
        for (name, new) in &s.derived {
            if !r.derived.iter().any(|d| d.name == *name) {
                return Err(Error::NoChannel {
                    input: number,
                    stem: input.stem.clone(),
                    name: name.clone(),
                    has: r.derived.iter().map(|d| d.name.clone()).collect(),
                });
            }
            if given.insert(name, new.as_deref()).is_some() {
                return Err(Error::TakenTwice {
                    input: number,
                    stem: input.stem.clone(),
                    name: name.clone(),
                });
            }
        }
        for d in &r.derived {
            let new = given.get(d.name.as_str());
            if new == Some(&None) {
                continue;
            }
            let renamed: Vec<Option<&String>> = d
                .operands
                .iter()
                .map(|o| names_in.get(o.as_str()))
                .collect();
            match renamed.iter().position(Option::is_none) {
                None => {
                    let name = name_in(new.copied().flatten(), &d.name, number, input, &taken)?;
                    taken.insert(name.clone());
                    derived.push((
                        j,
                        {
                            let mut e = d.clone();
                            e.name = name;
                            e.operands = renamed.into_iter().flatten().cloned().collect();
                            e
                        },
                        d.clone(),
                    ));
                }
                Some(i) => notes.push(Note::DerivedLeftOut {
                    input: number,
                    stem: input.stem.clone(),
                    name: d.name.clone(),
                    why: format!("its operand {} is not taken", d.operands[i]),
                }),
            }
        }
    }
    let has = || chosen.iter().map(|(_, _, n)| n.clone()).collect::<Vec<_>>();
    let find = |what: &'static str, name: &str| {
        chosen
            .iter()
            .position(|(_, _, n)| n == name)
            .ok_or_else(|| Error::NoOutput {
                what,
                name: name.to_owned(),
                has: has(),
            })
    };
    // A channel's own move is in its source's ticks: on its source's grid.
    let mut offsets = vec![None; chosen.len()];
    for (name, time) in &settings.offsets {
        let c = find("an offset", name)?;
        if offsets[c].is_some() {
            return Err(Error::Twice {
                what: "an offset",
                name: name.clone(),
            });
        }
        let (j, ic, _) = &chosen[c];
        let r = &inputs[*j].recording;
        let source_rate = r.sources[r.channels[*ic].source as usize].timebase;
        offsets[c] = Some(on_grid(name, time, source_rate, "source")?);
    }
    let mut keeps = vec![None; chosen.len()];
    let span = |c: usize, from: &Option<String>, to: &Option<String>| -> Result<_, Error> {
        let tb = inputs[chosen[c].0].recording.timebase;
        let tick = |time: &Option<String>| {
            time.as_deref()
                .map(|t| exact(t, tb).and_then(|e| rounded(t, &e)))
                .transpose()
                .map_err(|problem| Error::Time {
                    name: chosen[c].2.clone(),
                    problem,
                })
        };
        Ok(Some(Span {
            from: tick(from)?,
            to: tick(to)?,
        }))
    };
    for (name, from, to) in &settings.keeps {
        let c = find("a keep", name)?;
        if keeps[c].is_some() {
            return Err(Error::Twice {
                what: "a keep",
                name: name.clone(),
            });
        }
        keeps[c] = span(c, from, to)?;
    }
    let (from, to) = &settings.keep_all;
    if from.is_some() || to.is_some() {
        for (c, keep) in keeps.iter_mut().enumerate().filter(|(_, k)| k.is_none()) {
            *keep = span(c, from, to)?;
        }
    }
    let mut units = vec![None; chosen.len()];
    for (name, unit) in &settings.units {
        let c = find("a unit", name)?;
        let (j, ic, _) = &chosen[c];
        if !matches!(
            inputs[*j].recording.channels[*ic].data,
            ChannelData::Analog(_)
        ) {
            return Err(Error::UnitOnDigital(name.clone()));
        }
        units[c] = Some(unit.clone());
    }
    Ok((
        Chosen {
            channels: chosen,
            derived,
            offsets,
            keeps,
            units,
            stretches,
            aligns,
            anchors,
        },
        notes,
    ))
}

/// An input's stretch on an axis at `timebase`, and its alignment there in merged ticks: as
/// given, or from its two marks. An alignment off that axis's ticks goes to the nearest, its refusal
/// in `off`: the merge may tick at another rate.
fn input_placement(
    number: usize,
    input: &Recording,
    stretch: Option<Ratio>,
    align: Option<&Alignment>,
    timebase: Ratio,
    off: &mut Option<Error>,
) -> Result<(Ratio, i64), Error> {
    let name = format!("input {number}'s alignment");
    let fits = |s: Ratio| {
        axis_ratio(s, timebase, input.timebase).is_some()
            && input.sources.iter().all(|source| {
                compose(source.stretch, s)
                    .and_then(|st| axis_ratio(st, timebase, source.timebase))
                    .is_some()
            })
    };
    let unplaceable = |s: Ratio| Error::Stretch {
        input: number,
        stretch: stretched(s),
    };
    match align {
        None => {
            let s = stretch.unwrap_or(Ratio::ONE);
            if !fits(s) {
                return Err(unplaceable(s));
            }
            Ok((s, 0))
        }
        Some(Alignment::Move(text)) => {
            let s = stretch.unwrap_or(Ratio::ONE);
            if !fits(s) {
                return Err(unplaceable(s));
            }
            let (ticks, refused) = nearest(&name, text, timebase, "merged")?;
            *off = off.take().or(refused);
            Ok((s, ticks))
        }
        Some(Alignment::Marks([(x1, y1), (x2, y2)])) => {
            let too_far = || Error::Time {
                name: name.clone(),
                problem: "the marks lie too far apart, or too close, to give a stretch".into(),
            };
            let [x1, y1, x2, y2] = [x1, y1, x2, y2].map(Q::of);
            // Δx and Δy, in exact seconds.
            let (dx, dy) = (
                x2.sub(x1).ok_or_else(too_far)?,
                y2.sub(y1).ok_or_else(too_far)?,
            );
            if dx.n == 0 || dy.n == 0 || (dx.n > 0) != (dy.n > 0) {
                return Err(Error::Time {
                    name,
                    problem: "the marks must lie apart, and in the same order, in both times"
                        .into(),
                });
            }
            let (dx, dy) = (dx.abs().ok_or_else(too_far)?, dy.abs().ok_or_else(too_far)?);
            // Each mark's x is good to one of the input's ticks, its coarsest source's for a merged
            // input, and its y to one merged tick. So the stretch is any slope through both marks
            // within those, from (Δy − δy) / (Δx + δx) to (Δy + δy) / (Δx − δx), and takes the
            // simplest ratio there.
            let tick = |rate: Ratio, stretch: Option<Ratio>| {
                let s = stretch.unwrap_or(Ratio::ONE);
                Q::new(
                    i128::from(s.num()).checked_mul(i128::from(rate.den()))?,
                    i128::from(s.den()).checked_mul(i128::from(rate.num()))?,
                )
            };
            let dx_tick = input
                .sources
                .iter()
                .try_fold(tick(input.timebase, None).ok_or_else(too_far)?, |a, s| {
                    a.max(tick(s.timebase, s.stretch)?)
                })
                .ok_or_else(too_far)?;
            let dy_tick = tick(timebase, None).ok_or_else(too_far)?;
            let lo = dy.sub(dy_tick).zip(dx.add(dx_tick));
            let hi = dy.add(dy_tick).zip(dx.sub(dx_tick));
            let (n, d) = lo
                .zip(hi)
                .filter(|&((a, b), (c, d))| [a, b, c, d].iter().all(|q| q.n > 0))
                .and_then(|((a, b), (c, d))| simplest(a.div(b)?, c.div(d)?))
                .ok_or_else(too_far)?;
            let s = ratio_of(n, d)
                .filter(|&s| fits(s))
                .ok_or_else(|| Error::Time {
                    name: name.clone(),
                    problem: "the marks lie so far apart that no stretch within their error has \
                              terms below 2^53"
                        .into(),
                })?;
            // The input's tick 0 lies where its first mark's time, stretched, meets the merged
            // time: (y1 − x1 × s) × R merged ticks, to the nearest.
            let (r, s_q) = (Q::ratio(timebase), Q::ratio(s));
            let at = y1
                .mul(r)
                .zip(x1.mul(r).and_then(|x| x.mul(s_q)))
                .and_then(|(y, x)| y.sub(x))
                .ok_or_else(too_far)?;
            let ticks = ExactTicks {
                negative: at.n < 0,
                numerator: at.n.abs(),
                denominator: at.d,
            }
            .rounded()
            .ok_or_else(too_far)?;
            Ok((s, within(|| name.clone(), i128::from(ticks))?))
        }
    }
}

/// An exact fraction in lowest terms, its denominator positive, for the arithmetic two marks take:
/// each step reduced, so times to the picosecond and a stretch near 2^53 stay inside 128 bits.
#[derive(Clone, Copy, Debug)]
struct Q {
    n: i128,
    d: i128,
}

impl Q {
    fn new(n: i128, d: i128) -> Option<Self> {
        if d == 0 {
            return None;
        }
        let g = gcd(n.unsigned_abs(), d.unsigned_abs()).max(1) as i128;
        let sign = if d < 0 { -1 } else { 1 };
        Some(Self {
            n: sign * (n / g),
            d: sign * (d / g),
        })
    }

    /// An exact time in seconds.
    fn of(t: &ExactTicks) -> Self {
        let (n, d) = signed(t);
        Self::new(n, d).unwrap_or(Self { n: 0, d: 1 })
    }

    fn ratio(r: Ratio) -> Self {
        Self {
            n: i128::from(r.num()),
            d: i128::from(r.den()),
        }
        .reduce()
    }

    fn reduce(self) -> Self {
        Self::new(self.n, self.d).unwrap_or(self)
    }

    fn mul(self, o: Self) -> Option<Self> {
        // Cancelled crosswise first, so neither product holds a factor the result drops.
        let g1 = gcd(self.n.unsigned_abs(), o.d.unsigned_abs()).max(1) as i128;
        let g2 = gcd(o.n.unsigned_abs(), self.d.unsigned_abs()).max(1) as i128;
        Self::new(
            (self.n / g1).checked_mul(o.n / g2)?,
            (self.d / g2).checked_mul(o.d / g1)?,
        )
    }

    fn div(self, o: Self) -> Option<Self> {
        self.mul(Self::new(o.d, o.n)?)
    }

    fn sub(self, o: Self) -> Option<Self> {
        let g = gcd(self.d.unsigned_abs(), o.d.unsigned_abs()).max(1) as i128;
        let (a, b) = (self.d / g, o.d / g);
        Self::new(
            self.n.checked_mul(b)?.checked_sub(o.n.checked_mul(a)?)?,
            self.d.checked_mul(b)?,
        )
    }

    fn add(self, o: Self) -> Option<Self> {
        self.sub(Self::new(o.n.checked_neg()?, o.d)?)
    }

    fn abs(self) -> Option<Self> {
        Self::new(self.n.checked_abs()?, self.d)
    }

    fn max(self, o: Self) -> Option<Self> {
        Some(if self.sub(o)?.n < 0 { o } else { self })
    }
}

/// The ratio of least denominator in `[lo, hi]`, `0 < lo ≤ hi`, by continued fractions: where an
/// integer lies in the interval the least one ends the fraction; otherwise both ends share an
/// integer part `a`, and the ratio is `a + 1 / r`, with `r` the simplest in
/// `[1 / (hi − a), 1 / (lo − a)]`.
fn simplest(mut lo: Q, mut hi: Q) -> Option<(u128, u128)> {
    let (mut h0, mut h1, mut k0, mut k1) = (0u128, 1u128, 1u128, 0u128);
    loop {
        let a = lo.n.div_euclid(lo.d);
        let ceil = if lo.n.rem_euclid(lo.d) == 0 { a } else { a + 1 };
        let ends = ceil.checked_mul(hi.d)? <= hi.n;
        let t = u128::try_from(if ends { ceil } else { a }).ok()?;
        let (h2, k2) = (
            t.checked_mul(h1)?.checked_add(h0)?,
            t.checked_mul(k1)?.checked_add(k0)?,
        );
        if ends {
            return Some((h2, k2));
        }
        (h0, h1, k0, k1) = (h1, h2, k1, k2);
        let whole = Q::new(a, 1)?;
        (lo, hi) = (
            Q::new(1, 1)?.div(hi.sub(whole)?)?,
            Q::new(1, 1)?.div(lo.sub(whole)?)?,
        );
    }
}

/// The merge laid out on an axis at `timebase`: every input placed, every channel cut, the
/// recording's start and length.
fn place(inputs: &[Input], chosen: &Chosen, timebase: Ratio) -> Result<Layout, Error> {
    // Refused once all else fits: a rate that fits not at all is no grid to be off.
    let mut off = None;
    let mut placements = Vec::with_capacity(inputs.len());
    for (j, input) in inputs.iter().enumerate() {
        let (stretch, align) = input_placement(
            j + 1,
            &input.recording,
            chosen.stretches[j],
            chosen.aligns[j].as_ref(),
            timebase,
            &mut off,
        )?;
        let q = axis_ratio(stretch, timebase, input.recording.timebase).ok_or(Error::Stretch {
            input: j + 1,
            stretch: stretched(stretch),
        })?;
        placements.push((stretch, q, align));
    }
    // An anchored input moves so its anchor lands on the tick where input 1's lies.
    if let Some(first) = &chosen.anchors[0] {
        let at = |j: usize, a: &Anchored, (stretch, q, _): (Ratio, Ratio, i64)| {
            anchor_at(&inputs[j].recording, a, stretch, q, timebase).ok_or_else(|| Error::Stretch {
                input: j + 1,
                stretch: stretched(stretch),
            })
        };
        let target = at(0, first, placements[0])?;
        for j in 1..inputs.len() {
            if let Some(a) = &chosen.anchors[j] {
                let moved = target - at(j, a, placements[j])?;
                placements[j].2 = within(|| format!("input {}'s move", j + 1), moved)?;
            }
        }
    }
    let source_offsets = source_offsets(inputs.iter().map(|i| &i.recording));

    // Each channel's cut in its source's ticks, and where its kept span would start were the
    // merged recording to start at merged tick 0.
    struct Cut {
        from: i64,
        to: i64,
        cut: bool,
        end_cut: bool,
        samples: Option<(u64, u64)>,
        offset: i64,
        m: Ratio,
        start: i128,
    }
    let mut cuts = Vec::with_capacity(chosen.channels.len());
    for (c, (j, ic, name)) in chosen.channels.iter().enumerate() {
        let r = &inputs[*j].recording;
        let channel = &r.channels[*ic];
        let source = &r.sources[channel.source as usize];
        let (stretch, q, align) = placements[*j];
        let map = input_mapping(r, channel).ok_or_else(|| Error::Stretch {
            input: j + 1,
            stretch: stretched(stretch),
        })?;
        let (own_from, own_to) = own_span(r, channel, &map);
        let span = chosen.keeps[c].unwrap_or(Span {
            from: None,
            to: None,
        });
        if let Span {
            from: Some(f),
            to: Some(t),
        } = span
            && f >= t
        {
            return Err(Error::Backwards {
                name: name.clone(),
                span,
            });
        }
        // A keep is in the input's ticks: its ends are the first source ticks at or past them.
        let from = span
            .from
            .map_or(own_from, |f| map.first_at(f).max(own_from));
        let to = span.to.map_or(own_to, |t| map.first_at(t).min(own_to));
        if from >= to {
            return Err(Error::Outside {
                name: name.clone(),
                span,
                from: own_from,
                to: own_to,
            });
        }
        let offset_m = chosen.offsets[c].unwrap_or(0);
        if offset_m != 0
            && let Some(o) = &channel.shaping.offset
            && o.kind != Offset::DELAY
        {
            return Err(Error::OffsetKind {
                name: name.clone(),
                kind: o.kind.clone(),
            });
        }
        let offset = within(
            || format!("{name}'s offset"),
            i128::from(map.offset()) + i128::from(offset_m),
        )?;
        let (from, samples) = match &channel.data {
            ChannelData::Digital(_) => (from, None),
            ChannelData::Analog(a) => {
                let cut =
                    AnalogCut::new(a, (from > own_from).then_some(from), to).ok_or_else(|| {
                        Error::GridChanges {
                            name: name.clone(),
                            span,
                        }
                    })?;
                (cut.from.unwrap_or(from), Some((cut.skip, cut.keep)))
            }
        };
        let m = compose(source.stretch, stretch)
            .and_then(|st| axis_ratio(st, timebase, source.timebase))
            .ok_or_else(|| Error::Stretch {
                input: j + 1,
                stretch: stretched(stretch),
            })?;
        let at = |k: i64| i128::from(align) + scaled(source.origin, q) + scaled(k + offset, m);
        cuts.push(Cut {
            from,
            to,
            cut: from > own_from || to < own_to,
            end_cut: to < own_to,
            samples,
            offset,
            m,
            start: at(from),
        });
    }
    // The recording starts at the earliest channel's start, after its move and its alignment.
    let base = cuts
        .iter()
        .map(|c| c.start)
        .min()
        .expect("at least one channel");
    let mut inputs_mapped = Vec::with_capacity(inputs.len());
    for (j, &(stretch, q, align)) in placements.iter().enumerate() {
        let number = j + 1;
        let moved = within(
            || format!("input {number}'s move"),
            i128::from(align) - base,
        )?;
        let map = InputMap {
            q,
            stretch,
            align,
            moved,
        };
        for (s, source) in inputs[j].recording.sources.iter().enumerate() {
            let (origin, align) = source_ticks(source, map);
            within(|| format!("input {number}'s source {s}'s origin"), origin)?;
            within(|| format!("input {number}'s source {s}'s align"), align)?;
        }
        inputs_mapped.push(map);
    }
    let mut channels = Vec::with_capacity(chosen.channels.len());
    let mut length = 1i128;
    for (c, ((j, ic, name), cut)) in chosen.channels.iter().zip(cuts).enumerate() {
        let input_channel = &inputs[*j].recording.channels[*ic];
        let source = &inputs[*j].recording.sources[input_channel.source as usize];
        // Held to 2^53 above.
        let origin = source_ticks(source, inputs_mapped[*j]).0 as i64;
        let map = Mapping::new(origin, cut.offset, cut.m);
        let end = reach(
            &map,
            input_channel,
            (cut.from, cut.to),
            cut.end_cut,
            cut.samples,
        );
        length = length.max(i128::from(end.unwrap_or(i64::MAX)));
        let kind = input_channel
            .shaping
            .offset
            .as_ref()
            .map_or_else(|| Offset::DELAY.to_owned(), |o| o.kind.clone());
        channels.push(ChannelMap {
            input: *j,
            channel: *ic,
            name: name.clone(),
            source: source_offsets[*j] + input_channel.source,
            from: cut.from,
            to: cut.to,
            cut: cut.cut,
            end_cut: cut.end_cut,
            samples: cut.samples,
            edges: None,
            shaping: Shaping::default()
                .with_offset((cut.offset != 0).then_some(Offset::new(cut.offset, kind)))
                .with_kept(Some(Kept {
                    from: cut.from,
                    to: cut.to,
                })),
            unit: chosen.units[c].clone(),
        });
    }
    if length >= i128::from(JSON_SAFE) {
        return Err(Error::Length(length));
    }
    if let Some(refused) = off.filter(|_| !fine(timebase, &rates(inputs))) {
        return Err(refused);
    }
    // A derived channel's operands must still share their samples: cut and moved alike.
    let mut derived = Vec::new();
    for (_, d, _) in &chosen.derived {
        let layout_of = |name: &str| {
            channels.iter().find(|c| c.name == name).map(|c| {
                (
                    c.from,
                    c.to,
                    c.samples,
                    c.shaping.offset.as_ref().map(|o| o.ticks),
                )
            })
        };
        let first = d.operands.first().map(|o| layout_of(o));
        if d.operands.iter().all(|o| Some(layout_of(o)) == first) {
            derived.push(d.clone());
        }
    }
    Ok(Layout {
        timebase,
        length: length as i64,
        inputs: inputs_mapped,
        channels,
        derived,
    })
}

/// The least length that holds a merged channel of the input channel `c`, kept at source ticks
/// `from..to`, `to` cut or its own end (`end_cut`), where `map` places it. The tick `to` maps to, and
/// past what can share it: a digital channel's last tick, or the last of an analog one's `samples`,
/// those skipped and kept. And to the end of the samples it states as lost after that. None past an
/// i64.
fn reach(
    map: &Mapping,
    c: &Channel,
    (from, to): (i64, i64),
    end_cut: bool,
    samples: Option<(u64, u64)>,
) -> Option<i64> {
    let end = map.axis(to)?;
    let past = |tick: i64| tick.checked_add(1);
    match (&c.data, samples) {
        (ChannelData::Analog(a), Some((skip, keep))) if keep > 0 => {
            let grid = Grid::new(a.period, a.phase)?;
            let last = grid.sample_place(a.first, &a.breaks, skip + keep - 1);
            let end = end.max(past(map.axis_place(last, grid.d())?)?);
            match shape::losses_held(a, from, to, end_cut) {
                (_, 0) => Some(end),
                (_, lost) => Some(end.max(map.axis_place(shape::lost_end(a, lost), grid.d())?)),
            }
        }
        (ChannelData::Analog(_), _) => Some(end),
        (ChannelData::Digital(_), _) => Some(end.max(past(map.axis(to - 1)?)?)),
    }
}

/// Where `anchor` lies on an axis at `timebase` for its input `r`, placed by `stretch`, a tick of
/// which is `q` of the axis's, before its alignment and the merged recording's start: where
/// `place` puts an edge, and `carried` an annotation.
fn anchor_at(
    r: &Recording,
    anchor: &Anchored,
    stretch: Ratio,
    q: Ratio,
    timebase: Ratio,
) -> Option<i128> {
    match *anchor {
        Anchored::Annotation { start, ref sources } => {
            let map = InputMap {
                q,
                stretch,
                align: 0,
                moved: 0,
            };
            let ticks = (sources.iter())
                .map(|&s| {
                    let landing = Landing::new(r.sources.get(s)?, r.timebase, map, timebase)?;
                    Some(landing.tick(start))
                })
                .collect::<Option<Vec<_>>>()?;
            Some(ticks.into_iter().min().unwrap_or_else(|| scaled(start, q)))
        }
        Anchored::Source { source, tick } => {
            let s = r.sources.get(source)?;
            let m =
                compose(s.stretch, stretch).and_then(|st| axis_ratio(st, timebase, s.timebase))?;
            Some(scaled(s.origin, q) + scaled(tick, m))
        }
    }
}

/// The derived channels `choose` carried that `place` left out, as notes: their operands are
/// moved or cut apart.
fn derived_notes(inputs: &[Input], chosen: &Chosen, layout: &Layout) -> Vec<Note> {
    chosen
        .derived
        .iter()
        .filter(|(_, d, _)| !layout.derived.iter().any(|e| e.name == d.name))
        .map(|(j, _, input_derived)| Note::DerivedLeftOut {
            input: j + 1,
            stem: inputs[*j].stem.clone(),
            name: input_derived.name.clone(),
            why: format!(
                "its operands {} are moved or cut apart",
                input_derived.operands.join(" and ")
            ),
        })
        .collect()
}

/// A source's origin and align once its input is placed by `map` (FORMAT.md, "Sources"): a value
/// `x` on the input's axis becomes `floor(x × q)`, the origin then moved by the input's alignment
/// and the merged recording's start, the align by the alignment.
fn source_ticks(s: &Source, map: InputMap) -> (i128, i128) {
    (
        i128::from(map.moved) + scaled(s.origin, map.q),
        i128::from(map.align) + scaled(s.align.unwrap_or(0), map.q),
    )
}

/// Each input's first source's index in the merged recording's `sources`.
fn source_offsets<'a>(inputs: impl Iterator<Item = &'a Recording>) -> Vec<u32> {
    let mut at = 0;
    inputs
        .map(|r| {
            let first = at;
            at += r.sources.len() as u32;
            first
        })
        .collect()
}

/// Reads `inputs`, the recordings the layout was made from, for each cut digital channel's edges
/// in its kept span: the count the encoder holds the channel to.
fn count_cut_edges(
    layout: &mut Layout,
    inputs: Vec<Input>,
    stop: &Option<Arc<AtomicBool>>,
) -> Result<(), Error> {
    for c in layout
        .channels
        .iter()
        .filter(|c| c.cut && c.samples.is_none())
    {
        halt(stop)?;
        inputs[c.input]
            .check
            .channel_until(c.channel, || halt(stop))?;
    }
    let mut channels: Vec<Vec<Option<Channel>>> = inputs
        .into_iter()
        .map(|i| i.recording.channels.into_iter().map(Some).collect())
        .collect();
    for c in layout.channels.iter_mut().filter(|c| c.cut) {
        if let Some(Channel {
            data: ChannelData::Digital(d),
            ..
        }) = channels[c.input][c.channel].take()
        {
            let span = c.from..c.to;
            c.edges = Some(d.edges.filter(|t| span.contains(t)).count() as u64);
        }
    }
    Ok(())
}

/// A merged channel whose blocks go into the merged file as its input holds them
/// (`Options::copied`): the blocks, and where each lies on the merged axis.
struct Copying {
    check: Check,
    refs: Vec<BlockRef>,
    spans: Vec<Range<i64>>,
    digital: bool,
}

impl Copying {
    /// The blocks, `step` hearing of each one's items, each refused once `stop` is set.
    fn blocks(self, step: &Step, stop: &Option<Arc<AtomicBool>>) -> CopiedBlocks {
        let (step, stop) = (Arc::clone(step), stop.clone());
        Arc::new(move |b| {
            let r = self.refs.get(b)?;
            if stopped(&stop) {
                return Some(Err(EncodeError::Io(io::ErrorKind::Interrupted.into())));
            }
            let frame = match self.check.frame(r) {
                Ok(frame) => frame,
                Err(e) => return Some(Err(EncodeError::Io(io::Error::other(e.to_string())))),
            };
            step(u64::from(r.row.items(self.digital)));
            let span = self.spans[b].clone();
            Some(Ok(CopiedBlock::new(
                span,
                frame.into(),
                r.row.decoded_length,
            )))
        })
    }
}

/// The merged channels whose blocks can be copied, by channel (`copying`).
fn copies(inputs: &[Input], layout: &Layout) -> Vec<(usize, Copying)> {
    (layout.channels.iter().enumerate())
        .filter(|(_, cm)| !cm.cut)
        .filter_map(|(c, cm)| {
            let (input, map) = (&inputs[cm.input], layout.inputs[cm.input]);
            let copy = copying(input, cm.channel, map, &cm.shaping, layout.length)?;
            Some((c, copy))
        })
        .collect()
}

/// The blocks of `input`'s channel `c`, as a recording of `length` that has the whole channel, as
/// `shaping` says, can copy them: where the input's ticks, which `map` places, are a whole number of
/// its own and aren't stretched, the channel's move is a whole number of its input's ticks, and it
/// holds no gap or break. The blocks keep their bounds on the new axis, but the first starts at 0 and
/// the last ends at the length, as every channel's blocks do.
fn copying(
    input: &Input,
    c: usize,
    map: InputMap,
    shaping: &Shaping,
    length: i64,
) -> Option<Copying> {
    if map.q.den() != 1 || map.stretch.num() != map.stretch.den() {
        return None;
    }
    let channel = &input.recording.channels[c];
    let (digital, listed) = match &channel.data {
        ChannelData::Digital(d) => (true, !d.gaps.is_empty()),
        ChannelData::Analog(a) => (false, !a.breaks.is_empty()),
    };
    let m = input_mapping(&input.recording, channel)?.m();
    // The merge's own move of the channel, in its source's ticks, then in its input's: a
    // whole number of them, or the blocks' bounds don't move with their items.
    let own = |s: &Shaping| s.offset.as_ref().map_or(0, |o| i128::from(o.ticks));
    let moved = (own(shaping) - own(&channel.shaping)) * i128::from(m.num());
    if listed || moved % i128::from(m.den()) != 0 {
        return None;
    }
    let moved = moved / i128::from(m.den());
    let mut refs = input.check.blocks(c).to_vec();
    let at = |x: i64| {
        let t = i128::from(map.moved) + (i128::from(x) + moved) * i128::from(map.q.num());
        i64::try_from(t).ok()
    };
    // Every item lies in the merge, so a block that ends where it starts, or starts where it
    // ends, is empty.
    refs.retain(|r| at(r.end).is_some_and(|t| t > 0) && at(r.start).is_some_and(|t| t < length));
    let last = refs.len().saturating_sub(1);
    let spans: Option<Vec<_>> = (refs.iter().enumerate())
        .map(|(b, r)| {
            let start = if b == 0 { Some(0) } else { at(r.start) }?;
            let end = if b == last { Some(length) } else { at(r.end) }?;
            Some(start..end)
        })
        .collect();
    Some(Copying {
        check: input.check.clone(),
        refs,
        spans: spans?,
        digital,
    })
}

/// Whether a merge encodes every channel from its items, copying none, as it did before it
/// copied blocks: this crate's tests compare the two.
#[cfg(test)]
fn encode_all() -> bool {
    ENCODE_ALL.get()
}

#[cfg(not(test))]
fn encode_all() -> bool {
    false
}

#[cfg(test)]
thread_local! {
    /// Whether the merges made on this thread encode every channel (`encode_all`).
    static ENCODE_ALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `Error::Stopped` once `stop` is set.
fn halt(stop: &Option<Arc<AtomicBool>>) -> Result<(), Error> {
    if stopped(stop) {
        Err(Error::Stopped)
    } else {
        Ok(())
    }
}

/// The merged recording `layout` describes, from its inputs: each channel keeps its source's
/// ticks, cut where its span cuts it.
fn apply(layout: &Layout, inputs: Vec<Recording>) -> Recording {
    let mut sources = Vec::new();
    let mut channels_in: Vec<Vec<Option<Channel>>> = Vec::with_capacity(inputs.len());
    for (r, &map) in inputs.into_iter().zip(&layout.inputs) {
        sources.extend(r.sources.into_iter().map(|s| {
            let (origin, align) = source_ticks(&s, map);
            let stretch = compose(s.stretch, map.stretch).filter(|st| st.num() != st.den());
            Source {
                origin: origin as i64,
                align: Some(align as i64).filter(|&a| a != 0),
                stretch,
                ..s
            }
        }));
        channels_in.push(r.channels.into_iter().map(Some).collect());
    }
    let channels = layout
        .channels
        .iter()
        .map(|c| {
            let channel = channels_in[c.input][c.channel]
                .take()
                .expect("each input channel is taken once");
            let data = match channel.data {
                ChannelData::Digital(d) if c.cut => {
                    let count = c
                        .edges
                        .expect("a merge counts what it cuts before it applies");
                    ChannelData::Digital(shape::digital(d, c.from, c.to, count))
                }
                ChannelData::Analog(a) => {
                    let samples = c.samples.expect("an analog channel's cut");
                    let mut a = if c.cut {
                        shape::analog(a, (c.from, c.to), c.end_cut, samples)
                    } else {
                        // Its input can state a loss that reaches out of its kept span, and the
                        // merged recording can start at that span.
                        shape::hold_losses(a, c.from, c.to, false)
                    };
                    if let Some(unit) = &c.unit {
                        a.unit = unit.clone();
                    }
                    ChannelData::Analog(a)
                }
                data => data,
            };
            Channel {
                name: c.name.clone(),
                source_name: channel.source_name,
                source: c.source,
                data,
                shaping: c.shaping.clone(),
            }
        })
        .collect();
    Recording {
        timebase: layout.timebase,
        length: layout.length,
        channels,
        derived: layout.derived.clone(),
        sources,
    }
}

type Map = serde_json::Map<String, Value>;

/// Generated annotations, each with its generator's name.
type Annotations = Vec<(String, Map)>;

/// The roles the merge carries of each file that declares some, with the file as a problem names
/// it.
type Roles = Vec<(String, Vec<Value>)>;

/// Each carried generator's file's first line's keys, by the generator's name in the merge.
type Heads = Vec<(String, Map)>;

/// A file of an input's sidecar, for `carry_roles`.
struct Declaring {
    /// As a problem names it.
    file: String,
    /// The hand-written file's keys, or a generator's file's first line's.
    keys: Map,
    /// Its first line's place in `Heads`, where the merge carries a line of it.
    head: Option<usize>,
}

/// Carries the roles an input's sidecar declares, `files` in sidecar order: those its carried files
/// declare and those a carried line paints with (`painted`), which another file may declare, such as
/// the hand-written one. Where the carried files' first lines don't give them all in the sidecar's
/// order, which gives a role without a colour its own, the first of them does.
fn carry_roles(
    files: &[Declaring],
    painted: &BTreeSet<String>,
    heads: &mut Heads,
    roles: &mut Roles,
) {
    fn name(role: &Value) -> &str {
        role["name"].as_str().unwrap_or_default()
    }
    fn tables(f: &Declaring) -> impl Iterator<Item = &Value> {
        let tables = f.keys.get("role").and_then(Value::as_array);
        tables.into_iter().flatten()
    }
    let Some(first) = files.iter().find_map(|f| f.head) else {
        return;
    };
    let carried = || files.iter().filter(|f| f.head.is_some());
    let mut along: BTreeSet<&str> = painted.iter().map(String::as_str).collect();
    along.extend(carried().flat_map(tables).map(name));
    roles.extend(files.iter().map(|f| {
        let mut tables = annotations::role_tables(&f.keys);
        tables.retain(|role| along.contains(name(role)));
        (f.file.clone(), tables)
    }));
    // Each name's first declaration, with its file, `along` holding those still to come.
    let mut all = Vec::new();
    for f in files {
        all.extend(
            tables(f)
                .filter(|role| along.remove(name(role)))
                .map(|role| (f, role)),
        );
    }
    let mut seen = BTreeSet::new();
    let given = carried()
        .flat_map(tables)
        .map(name)
        .filter(|n| seen.insert(*n));
    if given.eq(all.iter().map(|(_, role)| name(role))) {
        return;
    }
    let (_, head) = &mut heads[first];
    let own = head.get("role").cloned().unwrap_or_default();
    let own: BTreeMap<&str, &Value> = (own.as_array().into_iter().flatten())
        .map(|role| (name(role), role))
        .collect();
    let mut list = Vec::new();
    for (f, role) in all {
        // A later minor version's role may hold a key that an earlier one's file can't.
        if !own.contains_key(name(role))
            && let Some(format) = annotations::later_of(&f.keys, head)
        {
            head.insert("format".into(), format.into());
        }
        list.push((*own.get(name(role)).unwrap_or(&role)).clone());
    }
    head.insert("role".into(), list.into());
}

/// A line of generator `source`'s file as its recording's readers take it: its fields, and the
/// annotation, with what a later minor version's line holds that this one doesn't know. Or why
/// they leave it out: it doesn't read, it breaks a rule there, or it gives an id again, `ids`
/// holding those its generator gave, borrowed from their lines: a `String` for each, once freed,
/// leaves holes in the heap that slow the encoding after.
fn held<'l>(
    source: &str,
    line: &'l str,
    (lines, header): (&LinesOf<'_>, &Header),
    later: bool,
    ids: &mut HashSet<Cow<'l, str>>,
) -> Result<(Map, Annotation, Carried), String> {
    // Not an `Option`, in which serde borrows no `Cow`.
    #[derive(serde::Deserialize)]
    struct Id<'l> {
        #[serde(borrow)]
        id: Cow<'l, str>,
    }
    let id = serde_json::from_str(line).ok().map(|Id { id }| id);
    let named = |why: &str| format!("{source}/{}: {why}", id.as_deref().unwrap_or("(no id)"));
    // A line past the recording's end gives no id, as in a bundle's reading.
    let past = || line_span(line, header.timebase).is_ok_and(|(start, _)| start >= header.length);
    let read = lines.resolve(source, line, later);
    if let Some(id) = &id
        && (read.is_ok() || !past())
        && !ids.insert(id.clone())
    {
        return Err(named("an id its generator has given already"));
    }
    let (a, unknown) = read.map_err(|problems| named(&problems.join("; ")))?;
    let fields = serde_json::from_str(line).map_err(|e| named(&e.to_string()))?;
    Ok((fields, a, unknown))
}

/// Where a merge puts the annotations of one of its inputs: each by its source's own ticks, so it
/// keeps the edges it marks.
pub struct Places {
    /// The input's channels that the merge takes, derived ones included, by their names in it: each
    /// one's source, and the ticks of that the merge moves it by.
    taken: BTreeMap<String, (usize, i64)>,
    /// What the merge keeps of each stored one, in its source's ticks.
    kept: BTreeMap<String, Range<i64>>,
    /// By source.
    landings: Vec<Landing>,
    length: i64,
}

/// An annotation's place in a merge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// None of its channels is taken.
    NoChannel,
    /// Before the merged recording's start, or past its end.
    Before,
    After,
    /// Its start and end, cut at the merged recording's.
    At(i64, Option<i64>),
}

impl Places {
    /// Of `input`, the `j`th; `derived` as `Plan` has it.
    fn of(
        (j, input): (usize, &Input),
        layout: &Layout,
        derived: &[(usize, String, String)],
    ) -> Result<Self, Error> {
        let map = layout.inputs[j];
        let r = &input.recording;
        let landings = (r.sources.iter())
            .map(|s| Landing::new(s, r.timebase, map, layout.timebase))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| Error::Stretch {
                input: j + 1,
                stretch: stretched(map.stretch),
            })?;
        let (mut taken, mut kept) = (BTreeMap::new(), BTreeMap::new());
        for c in layout.channels.iter().filter(|c| c.input == j) {
            let own = &r.channels[c.channel];
            let ticks = |s: &Shaping| s.offset.as_ref().map_or(0, |o| o.ticks);
            let moved = ticks(&c.shaping) - ticks(&own.shaping);
            taken.insert(own.name.clone(), (own.source as usize, moved));
            kept.insert(own.name.clone(), c.from..c.to);
        }
        // A derived channel's samples lie where its operands' do, which the merge moves alike.
        for (_, own, _) in derived.iter().filter(|(i, ..)| *i == j) {
            let operands = r
                .derived
                .iter()
                .find(|d| d.name == *own)
                .map(|d| &d.operands);
            let of = operands
                .into_iter()
                .flatten()
                .find_map(|o| taken.get(o.as_str()).copied());
            taken.extend(of.map(|of| (own.clone(), of)));
        }
        Ok(Self {
            taken,
            kept,
            landings,
            length: layout.length,
        })
    }

    /// Whether the merge keeps the decoded item that `named` cites, of one of `analyses`, by the tick
    /// it's anchored at: those stay a source's own. None where it cites no item of theirs. `analyses`
    /// read the channels by their names in the input.
    pub fn cites(&self, analyses: &[Analysis], named: &str) -> Option<bool> {
        let cited = Citation::parse(named).ok()?;
        analyses.iter().find(|a| a.id == cited.analysis)?;
        let kept = wire(analyses, cited.analysis).and_then(|wire| self.kept.get(wire));
        Some(kept.is_some_and(|kept| kept.contains(&cited.anchor)))
    }

    /// Of an annotation from `start` to `end` on the input's axis, on `channels`, which measures
    /// `measure`.
    pub fn at<'c>(
        &self,
        channels: impl Iterator<Item = &'c str>,
        measure: Option<&str>,
        (start, end): (i64, Option<i64>),
    ) -> Place {
        let by: Vec<Landing> = carriers(&self.taken, channels, measure)
            .into_iter()
            .map(|(source, moved)| self.landings[source].moved(moved))
            .collect();
        let Some(first) = by.iter().map(|l| l.tick(start)).min() else {
            return Place::NoChannel;
        };
        let last = end.and_then(|e| by.iter().map(|l| l.end(start, e)).max());
        // A span that reaches into the merged recording starts at 0, as one that runs past its end
        // ends there.
        if first < 0 && last.is_none_or(|e| e <= 0) {
            return Place::Before;
        }
        let length = i128::from(self.length);
        if first >= length {
            return Place::After;
        }
        Place::At(first.max(0) as i64, last.map(|e| e.min(length) as i64))
    }
}

/// A channel that analysis `id` of `analyses` reads, by itself or through those it reads.
fn wire<'a>(analyses: &'a [Analysis], id: &str) -> Option<&'a str> {
    let mut at = analyses.iter().find(|a| a.id == id)?;
    // The tables that read hold no cycle.
    loop {
        match at.inputs.values().next()? {
            annotations::Input::Channel(name) => return Some(name),
            annotations::Input::Analysis { analysis } => {
                at = analyses.iter().find(|a| a.id == *analysis)?;
            }
        }
    }
}

/// Each input's generated annotations, carried: times mapped, generators renamed apart, channels
/// renamed and dropped, with their files' first lines and the roles they paint with. Hand-written
/// annotations are counted, not carried, nor the view and the tables their file holds.
fn carried(
    inputs: &[Input],
    layout: &Layout,
    derived: &[(usize, String, String)],
    notes: &mut Vec<Note>,
) -> Result<(Annotations, Roles, Heads), Error> {
    let mut out = Vec::new();
    let mut roles = Vec::new();
    let mut heads = Vec::new();
    let mut generators: BTreeSet<String> = BTreeSet::new();
    for (j, input) in inputs.iter().enumerate() {
        let number = j + 1;
        let stem = || input.stem.clone();
        let Some(files) = &input.bundled else {
            continue;
        };
        let recording = input.header.content_id.to_string();
        // Where a file was made for another recording, its times are not this one's.
        let elsewhere = |file: &str, whole: bool, keys: &Map| {
            let made_for = keys.get("recording_id")?.as_str()?;
            (made_for != recording).then(|| Note::OtherRecording {
                input: number,
                stem: stem(),
                file: file.to_owned(),
                whole,
                made_for: made_for.to_owned(),
                recording: recording.clone(),
            })
        };
        let unread = |file: &str| Note::Unread {
            input: number,
            stem: stem(),
            file: file.to_owned(),
        };
        let named_here = |file: &str| format!("input {number} ({}): {file}", input.stem);
        let hand = annotations::hand_written(files.keys().map(String::as_str)).ok();
        let mut include = Vec::new();
        let mut declaring = Vec::new();
        if let Some(hand) = hand {
            let text = &files[hand];
            match (
                annotations::hand_keys(text),
                annotations::hand_written_count(text),
            ) {
                (Some(keys), Some(count)) => {
                    if let Some(note) = elsewhere(hand, true, &keys) {
                        notes.push(note);
                        continue;
                    }
                    if count > 0 {
                        notes.push(Note::HandWrittenLeftOut {
                            input: number,
                            stem: stem(),
                            count,
                        });
                    }
                    let tables = [
                        ("decode", "decoder"),
                        ("overlay", "overlay"),
                        ("persistence", "persistence view"),
                    ];
                    let counts: Vec<_> = (tables.iter())
                        .filter_map(|&(key, what)| Some((keys.get(key)?.as_array()?.len(), what)))
                        .filter(|&(n, _)| n > 0)
                        .collect();
                    if !counts.is_empty() {
                        notes.push(Note::TablesLeftOut {
                            input: number,
                            stem: stem(),
                            counts,
                        });
                    }
                    include = annotations::include_order(text).unwrap_or_default();
                    declaring.push(Declaring {
                        file: named_here(hand),
                        keys,
                        head: None,
                    });
                }
                _ => notes.push(unread(hand)),
            }
        }
        let its_files: Vec<Included<'_>> = (files.iter())
            .filter(|(name, _)| Some(name.as_str()) != hand)
            .map(|(name, text)| Included { name, text })
            .collect();
        // The input's channels, derived ones included, by their names in it and in the merge.
        let stored = layout
            .channels
            .iter()
            .filter(|c| c.input == j)
            .map(|c| (&*input.recording.channels[c.channel].name, &*c.name));
        let computed = (derived.iter())
            .filter(|(i, ..)| *i == j)
            .map(|(_, own, name)| (&**own, &**name));
        let own_names: Vec<(&str, &str)> = stored.chain(computed).collect();
        let all: Vec<Value> = own_names.iter().map(|&(_, n)| n.into()).collect();
        let names: BTreeMap<&str, &str> = own_names.into_iter().collect();
        let places = Places::of((j, input), layout, derived)?;
        let (mut no_channel, mut before, mut after) = (0, 0, 0);
        let mut broken = input.left_out.len();
        let mut named: Vec<String> = input.left_out.iter().take(LINES_NAMED).cloned().collect();
        let lines = LinesOf::new(&input.header);
        let mut painted = BTreeSet::new();
        let carried_before = out.len();
        for &Included { name: file, text } in annotations::in_include_order(&include, &its_files) {
            let (Some(source), Some(first)) = (
                annotations::generator_source(text),
                annotations::generator_head_keys(text),
            ) else {
                notes.push(unread(file));
                continue;
            };
            if let Some(note) = elsewhere(file, false, &first) {
                notes.push(note);
                continue;
            }
            let name = unique_generator(&source, &input.stem, &generators);
            generators.insert(name.clone());
            let later = annotations::later_generator(text);
            let mut keys = Carried::new();
            if name != source {
                notes.push(Note::GeneratorRenamed {
                    input: number,
                    from: source.clone(),
                    to: name.clone(),
                });
            }
            let mut ids = HashSet::new();
            let its_first = out.len();
            for line in text.lines().filter(|l| !l.trim().is_empty()).skip(1) {
                let (mut a, held, unknown) =
                    match held(&source, line, (&lines, &input.header), later, &mut ids) {
                        Ok(held) => held,
                        Err(why) => {
                            broken += 1;
                            if named.len() < LINES_NAMED {
                                named.push(why);
                            }
                            continue;
                        }
                    };
                let (start, end) = match places.at(
                    held.channels.iter().map(String::as_str),
                    a.get("measure").and_then(|m| m["channel"].as_str()),
                    (held.start, held.end),
                ) {
                    Place::At(start, end) => (start, end),
                    out => {
                        *match out {
                            Place::Before => &mut before,
                            Place::After => &mut after,
                            _ => &mut no_channel,
                        } += 1;
                        continue;
                    }
                };
                let channels: Vec<Value> = match held.channels.is_empty() {
                    true => all.clone(),
                    false => (held.channels.iter())
                        .filter_map(|n| names.get(n.as_str()))
                        .map(|&n| n.into())
                        .collect(),
                };
                if channels.is_empty() {
                    no_channel += 1;
                    continue;
                }
                a.insert("channels".into(), channels.into());
                a.insert("start".into(), start.into());
                if let Some(e) = end {
                    a.insert("end".into(), e.into());
                }
                if let Some(Value::Object(m)) = a.get_mut("measure") {
                    match m
                        .get("channel")
                        .and_then(|c| c.as_str())
                        .and_then(|c| names.get(c))
                    {
                        Some(&n) => {
                            m.insert("channel".into(), n.into());
                        }
                        None => {
                            a.remove("measure");
                        }
                    }
                }
                keys.extend(unknown);
                painted.extend(held.paint);
                out.push((name.clone(), a));
            }
            let carried = out.len() > its_first;
            declaring.push(Declaring {
                file: named_here(file),
                keys: first.clone(),
                head: carried.then_some(heads.len()),
            });
            if carried {
                heads.push((name.clone(), first));
            }
            if !keys.is_empty() {
                notes.push(Note::KeysCarried {
                    input: number,
                    stem: stem(),
                    generator: name,
                    keys: keys.into_iter().collect(),
                });
            }
        }
        carry_roles(&declaring, &painted, &mut heads, &mut roles);
        if out.len() > carried_before {
            notes.push(Note::AnnotationsCarried {
                input: number,
                stem: stem(),
                count: out.len() - carried_before,
            });
        }
        for (count, why) in [
            (no_channel, "none of their channels is taken"),
            (before, "they lie before the merged recording's start"),
            (after, "they lie past the merged recording's end"),
        ] {
            if count > 0 {
                notes.push(Note::AnnotationsLeftOut {
                    input: number,
                    stem: stem(),
                    count,
                    why,
                });
            }
        }
        if broken > 0 {
            notes.push(Note::LinesLeftOut {
                input: number,
                stem: stem(),
                count: broken,
                named,
            });
        }
    }
    Ok((out, roles, heads))
}

/// Merges what `open` gives into `out`, from its start. It decodes only the channels it takes.
/// A channel keeps its input's blocks as they are where they can be copied (`copies`), and the
/// rest are encoded at `settings`' level and block size. `open` is called once, and once more
/// where a cut digital channel's edges need counting first. Once `progress`'s stop flag is set it
/// returns `Error::Stopped` before the next block it decodes, or with the encoding's next run
/// of items or next copied block, and `out` then holds nothing to keep.
/// `tickwave verify` checks a merged recording against its inputs, through `expected`.
pub fn merge<F: Write + Seek>(
    open: &dyn Fn() -> Result<Vec<Input>, Error>,
    settings: &Settings,
    progress: &dyn Progress,
    out: &mut F,
) -> Result<Merged, Error> {
    let inputs = open()?;
    if inputs.len() < 2 {
        return Err(Error::TooFew(inputs.len()));
    }
    let Plan {
        mut layout,
        derived,
        mut notes,
        overlays,
    } = plan(&inputs, settings)?;
    let (annotations, roles, heads) = carried(&inputs, &layout, &derived, &mut notes)?;
    let places = (inputs.iter().enumerate())
        .map(|input| Places::of(input, &layout, &derived).ok())
        .collect();
    // One name declared differently by two inputs' generators would leave the merged sidecar
    // refused by every reader.
    let problems =
        annotations::roles::declared(roles.iter().map(|(file, r)| (file.as_str(), &r[..]))).1;
    if !problems.is_empty() {
        return Err(Error::Roles(problems.join("; ")));
    }
    // With an overlay to write, the whole sidecar goes beside the merged recording, and nothing
    // is bundled, so nothing is stored twice.
    let (bundled, beside) = if overlays.is_empty() {
        ((annotations, heads), None)
    } else {
        ((Vec::new(), Vec::new()), Some((annotations, heads)))
    };
    let mut options = options(settings, "merge");
    options.bundle = (!bundled.0.is_empty()).then(|| Bundle::generated(settings.stem.clone()));
    (options.annotations, options.heads) = bundled;
    options.carried = true;
    let header = written(open, inputs, &mut layout, options, progress, out)?;
    let sidecar = beside.map(|(annotations, heads)| {
        sidecar(
            &settings.stem,
            header.content_id,
            &overlays,
            annotations,
            &heads,
        )
    });
    Ok(Merged {
        header,
        notes,
        sidecar,
        places,
    })
}

/// How `written` encodes with `settings`. `made` is what the file says it was made by.
fn options(settings: &Settings, made: &str) -> Options {
    let mut o = Options::default();
    o.level = settings.level;
    o.block_bytes = settings.block_kib as usize * 1024;
    o.title = settings.title.clone();
    o.meta = settings.meta.clone();
    o.converter = Some(format!(
        "tickwave {} {made} (zstd {}, blocks of {} KiB)",
        env!("CARGO_PKG_VERSION"),
        settings.level,
        settings.block_kib
    ));
    o
}

/// Writes `inputs`, which `open` gives, into `out` as `layout` has them, and gives the header it
/// wrote. `options`' codings and copied blocks are the layout's, set here.
fn written<F: Write + Seek>(
    open: &dyn Fn() -> Result<Vec<Input>, Error>,
    inputs: Vec<Input>,
    layout: &mut Layout,
    mut options: Options,
    progress: &dyn Progress,
    out: &mut F,
) -> Result<Header, Error> {
    let stop = progress.stop();
    // A cut digital channel's edges kept are counted before the declaration is written.
    if layout.channels.iter().any(|c| c.cut && c.samples.is_none()) {
        count_cut_edges(layout, open()?, &stop)?;
    }
    // Each channel taken is decoded first, so a damaged block is refused as itself before
    // anything is written, not later as a channel short of its count.
    for c in &layout.channels {
        halt(&stop)?;
        inputs[c.input]
            .check
            .channel_until(c.channel, || halt(&stop))?;
    }
    options.analog = (layout.channels.iter())
        .map(|c| inputs[c.input].codings.get(c.channel).copied().flatten())
        .collect();
    let copied = if encode_all() {
        Vec::new()
    } else {
        copies(&inputs, layout)
    };
    let recording = apply(layout, inputs.into_iter().map(|i| i.recording).collect());
    encoded(recording, copied, options, progress, out)
}

/// Writes `recording` into `out`, from its start, with the blocks of the channels in `copied`, and
/// gives the header it wrote.
fn encoded<F: Write + Seek>(
    recording: Recording,
    copied: Vec<(usize, Copying)>,
    mut options: Options,
    progress: &dyn Progress,
    out: &mut F,
) -> Result<Header, Error> {
    let stop = progress.stop();
    let step = progress.start(Pass::Encode, total(&recording));
    options.copied = (copied.into_iter())
        .map(|(c, copy)| (c, copy.blocks(&step, &stop)))
        .collect();
    let io = |e| Error::Encode(EncodeError::Io(e));
    out.seek(SeekFrom::Start(0)).map_err(io)?;
    let finished = encode_to(
        counted_by(recording, step, stop.clone()),
        &options,
        std::io::BufWriter::with_capacity(1 << 20, &mut *out),
    );
    // Items a stop ended short make the encoder's error: the stop is the cause.
    halt(&stop)?;
    let finished = finished?;
    progress.end(Pass::Encode);
    Ok(finished.header)
}

/// An `[[overlay]]` table `Settings::overlay` writes: the name the inputs share, whether its
/// channels share a unit, and each input's channel by its name in the merge, in input order.
struct Shared {
    name: String,
    one_unit: bool,
    traces: Vec<String>,
}

/// The tables `Settings::overlay` writes, at most `OVERLAYS_AT_MOST`, each noted where there are
/// none or more: one for each name two or more inputs give an analog or derived channel, in the
/// order of each one's first channel in the merge.
fn overlays(
    inputs: &[Input],
    chosen: &Chosen,
    layout: &Layout,
    notes: &mut Vec<Note>,
) -> Vec<Shared> {
    // Each channel an overlay can hold, in the merge's order: its name in its input, its input,
    // its name in the merge, and its unit.
    let stored = layout.channels.iter().filter_map(|c| {
        let own = &inputs[c.input].recording.channels[c.channel];
        match &own.data {
            ChannelData::Analog(a) => Some((
                &*own.name,
                c.input,
                &*c.name,
                c.unit.as_deref().unwrap_or(&a.unit),
            )),
            ChannelData::Digital(_) => None,
        }
    });
    // `place` keeps derived channels in the order `choose` carried them.
    let derived = (chosen.derived.iter())
        .filter(|(_, d, _)| layout.derived.iter().any(|e| e.name == d.name))
        .map(|(j, d, own)| (&*own.name, *j, &*d.name, &*d.unit));
    let copies: Vec<(&str, usize, &str, &str)> = stored.chain(derived).collect();
    let mut seen = BTreeSet::new();
    let mut shared: Vec<Shared> = (copies.iter())
        .filter(|&&(own, ..)| seen.insert(own))
        .filter_map(|&(own, ..)| {
            let mut mine: Vec<_> = copies.iter().filter(|c| c.0 == own).collect();
            // An input gives a name once, so no two keys are equal.
            mine.sort_unstable_by_key(|c| c.1);
            (mine.len() >= 2).then(|| Shared {
                name: own.to_owned(),
                one_unit: mine.iter().all(|c| c.3 == mine[0].3),
                traces: mine.iter().map(|c| c.2.to_owned()).collect(),
            })
        })
        .collect();
    if shared.is_empty() {
        notes.push(Note::NoOverlays);
    } else if shared.len() > OVERLAYS_AT_MOST {
        notes.push(Note::OverlaysLeftOut {
            shared: shared.len(),
        });
        shared.truncate(OVERLAYS_AT_MOST);
    }
    shared
}

/// The merged recording's whole sidecar, to go beside it in place of a bundle, for the recording
/// `id`: the hand-written file, of version 1.2, the first to hold overlays, with `overlays` and an
/// `include` of each carried generator's file; then those files, in the order of their
/// generators' first annotations, each named after `stem` and its first line given `id`, as the
/// writer bundles them.
fn sidecar(
    stem: &str,
    id: ContentId,
    overlays: &[Shared],
    annotations: Annotations,
    heads: &Heads,
) -> Vec<(String, String)> {
    let mut generators: Vec<String> = Vec::new();
    let mut files: Vec<(String, String)> = Vec::new();
    for (source, a) in annotations {
        let g = match generators.iter().position(|g| *g == source) {
            Some(g) => g,
            None => {
                let carried = heads.iter().find(|(name, _)| *name == source);
                let head = bundled_head(&source, id, carried.map(|(_, keys)| keys), &[]);
                files.push((generator_file_name(stem, &source), head + "\n"));
                generators.push(source);
                files.len() - 1
            }
        };
        files[g].1 += &serde_json::to_string(&a).expect("a map serialises");
        files[g].1.push('\n');
    }
    // A JSON string is a TOML basic string: serde_json escapes nothing TOML lacks.
    let quoted = |s: &str| serde_json::to_string(s).expect("a string serialises");
    let mut hand = format!(
        "format = \"tickwave-annotations/1.2\"\nrecording_id = {}\n",
        quoted(&id.to_string())
    );
    if !files.is_empty() {
        let include: Vec<String> = files.iter().map(|(name, _)| quoted(name)).collect();
        hand += &format!("include = [{}]\n", include.join(", "));
    }
    for t in overlays {
        hand += "\n[[overlay]]\n";
        if t.name.len() <= LABEL_BYTES {
            hand += &format!("label = {}\n", quoted(&t.name));
        }
        let scale = if t.one_unit { "shared" } else { "own" };
        hand += &format!("scale = \"{scale}\"\ntraces = [\n");
        for (place, channel) in t.traces.iter().enumerate() {
            hand += &format!("  {{ channel = {}", quoted(channel));
            // A trace past the fourth gives its own dash: dots, further apart for each later one.
            if place >= UNDASHED_AT_MOST {
                let gap = ((place - 2) as f64).min(DASH_AT_MOST);
                hand += &format!(", dash = [1, {gap}]");
            }
            hand += " },\n";
        }
        hand += "]\n";
    }
    files.insert(0, (format!("{stem}.annotations.toml"), hand));
    files
}

/// A source as the order check names it.
fn describe(s: &Source) -> String {
    format!(
        "{} [{}]{}",
        s.format,
        s.files.join(", "),
        s.begin_s
            .map_or(String::new(), |b| format!(", its tick 0 at {b} s"))
    )
}

/// The recording `header` describes, rebuilt from the recordings it merged from the header's
/// statements alone: each source's stretch over its input's gives the merge's stretch of that
/// input, its origin the input's move, its align the alignment, each by the rule FORMAT.md's
/// "Sources" gives, and each channel's offset and kept span its own. Each of `against` covers as
/// many of the header's sources as it has, in order. A unit is a claim, as a name is: it comes
/// from the header, and so does each digital channel's count, which the check holds the edges to.
pub fn expected(header: &Header, against: Vec<Recording>) -> Result<Recording, Error> {
    let given: usize = against.iter().map(|r| r.sources.len()).sum();
    if given != header.sources.len() {
        return Err(Error::SourceCount {
            given,
            stated: header.sources.len(),
        });
    }
    let offsets = source_offsets(against.iter());
    // Each recording's sources are the header's run for it: a swapped order reads as one.
    for (j, (r, &at)) in against.iter().zip(&offsets).enumerate() {
        for (s, source) in r.sources.iter().enumerate() {
            let stated = &header.sources[at as usize + s];
            if (&source.format, &source.files, source.begin_s)
                != (&stated.format, &stated.files, stated.begin_s)
            {
                let stated = Source {
                    format: stated.format.clone(),
                    files: stated.files.clone(),
                    begin_s: stated.begin_s,
                    ..Source::new(stated.format.clone(), stated.timebase)
                };
                return Err(Error::Order {
                    input: j + 1,
                    index: s,
                    at: at as usize + s,
                    given: describe(source),
                    stated: describe(&stated),
                });
            }
        }
    }
    // The axis a merge of these recordings ticks at: the sources' least common multiple, or the
    // fastest of them where the multiple puts a term past 2^53.
    let rates: Vec<Ratio> = against
        .iter()
        .flat_map(|r| r.sources.iter().map(|s| s.timebase))
        .collect();
    if rates.is_empty() {
        return Err(Error::NoSource(against.len()));
    }
    let timebase = header.timebase;
    let fastest = fastest_rate(&rates);
    let lcm = merged_timebase(&rates).ok();
    if lcm.is_none_or(|l| reduced(l) != reduced(timebase)) && reduced(fastest) != reduced(timebase)
    {
        return Err(Error::NotLcm {
            stated: rate(timebase),
            lcm: lcm.map_or_else(|| "past 2^53".to_owned(), rate),
            fastest: rate(fastest),
        });
    }
    let mut inputs = Vec::with_capacity(against.len());
    for (j, (r, &at)) in against.iter().zip(&offsets).enumerate() {
        let number = j + 1;
        let mut placements = r.sources.iter().enumerate().map(|(s, source)| {
            let stated = &header.sources[at as usize + s];
            // stated = source × stretch: the merge's stretch of the input.
            let (sn, sd) = reduced(stated.stretch.unwrap_or(Ratio::ONE));
            let (on, od) = reduced(source.stretch.unwrap_or(Ratio::ONE));
            let stretch = ratio_of(sn * od, sd * on)?;
            let q = axis_ratio(stretch, timebase, r.timebase)?;
            let moved = i128::from(stated.origin) - scaled(source.origin, q);
            let align =
                i128::from(stated.align.unwrap_or(0)) - scaled(source.align.unwrap_or(0), q);
            Some((stretch, q, moved, align))
        });
        let unplaced = || Error::Stretch {
            input: number,
            stretch: String::new(),
        };
        let first = placements.next().flatten().ok_or_else(unplaced)?;
        for other in placements {
            let other = other.ok_or_else(unplaced)?;
            if other != first {
                return Err(Error::Disagree {
                    input: number,
                    moves: ((first.2, first.3), (other.2, other.3)),
                });
            }
        }
        let (stretch, q, moved, align) = first;
        inputs.push(InputMap {
            q,
            stretch,
            align: within(|| format!("input {number}'s align"), align)?,
            moved: within(|| format!("input {number}'s move"), moved)?,
        });
    }
    let mut channels = Vec::with_capacity(header.channels.len());
    // `short` is where the kept spans' `to` alone put the end: a merge can state that where nothing
    // lies past it, as one written before `reach` does.
    let (mut length, mut short) = (1i64, 1i64);
    // Each input channel goes into the merged recording once: `apply` takes it.
    let mut taken: Vec<Vec<bool>> = against
        .iter()
        .map(|r| vec![false; r.channels.len()])
        .collect();
    for c in &header.channels {
        let j = offsets
            .iter()
            .rposition(|&at| at <= c.source)
            .expect("the first input's sources start at 0");
        let s = (c.source - offsets[j]) as usize;
        let r = &against[j];
        let (unit, edges) = match &c.data {
            ChannelKind::Analog { unit, .. } => (Some(unit.clone()), None),
            ChannelKind::Digital { edges, .. } => (None, Some(*edges)),
            ChannelKind::Other { kind } => {
                return Err(Error::UnknownKind {
                    name: c.name.clone(),
                    kind: kind.clone(),
                });
            }
        };
        // A digital channel worked out can have the source name of an analog one.
        let mut found = r.channels.iter().enumerate().filter(|(_, ic)| {
            ic.source as usize == s
                && ic.source_name == c.source_name
                && matches!(ic.data, ChannelData::Digital(_)) == edges.is_some()
        });
        let (ic, input_channel) = found.next().ok_or_else(|| Error::NoInputChannel {
            name: c.name.clone(),
            input: j + 1,
            index: s,
            source_name: c.source_name.clone(),
        })?;
        if found.next().is_some() {
            return Err(Error::Ambiguous {
                name: c.name.clone(),
                input: j + 1,
                index: s,
                source_name: c.source_name.clone(),
            });
        }
        if std::mem::replace(&mut taken[j][ic], true) {
            return Err(Error::TakenTwice {
                input: j + 1,
                stem: describe(&r.sources[s]),
                name: input_channel.name.clone(),
            });
        }
        let kept = c.shaping.kept.ok_or_else(|| Error::NoKept {
            name: c.name.clone(),
        })?;
        let (from, to) = (kept.from, kept.to);
        let span = Span {
            from: Some(from),
            to: Some(to),
        };
        let own = input_mapping(r, input_channel)
            .map(|map| own_span(r, input_channel, &map))
            .ok_or_else(|| Error::Stretch {
                input: j + 1,
                stretch: String::new(),
            })?;
        let samples = match &input_channel.data {
            ChannelData::Digital(_) => None,
            ChannelData::Analog(a) => {
                let cut =
                    AnalogCut::new(a, (from > own.0).then_some(from), to).ok_or_else(|| {
                        Error::GridChanges {
                            name: c.name.clone(),
                            span,
                        }
                    })?;
                Some((cut.skip, cut.keep))
            }
        };
        let end_cut = to < own.1;
        // The channel's end on the merged axis, by the header's own mapping.
        let map = header.mapping(channels.len());
        let end = |at: Option<i64>| at.unwrap_or(i64::MAX);
        length =
            length.max(end(map.and_then(|m| {
                reach(&m, input_channel, (from, to), end_cut, samples)
            })));
        short = short.max(end(map.and_then(|m| m.axis(to))));
        channels.push(ChannelMap {
            input: j,
            channel: ic,
            name: c.name.clone(),
            source: c.source,
            from,
            to,
            cut: from > own.0 || end_cut,
            end_cut,
            samples,
            edges,
            shaping: c.shaping.clone(),
            unit,
        });
    }
    // Each derived channel is one of its input's, over the channels the header takes from it.
    for d in &header.derived {
        let operand = |name: &str| {
            channels
                .iter()
                .find(|c| c.name == name)
                .map(|c| (c.input, against[c.input].channels[c.channel].name.as_str()))
        };
        let layout_of = |name: &str| {
            channels.iter().find(|c| c.name == name).map(|c| {
                (
                    c.from,
                    c.to,
                    c.samples,
                    c.shaping.offset.as_ref().map(|o| o.ticks),
                )
            })
        };
        let pair = |i: usize| d.operands.get(i).cloned().unwrap_or_default();
        let first = d.operands.first().map(|o| layout_of(o));
        if !d.operands.iter().all(|o| Some(layout_of(o)) == first) {
            return Err(Error::DerivedApart {
                name: d.name.clone(),
                a: pair(0),
                b: pair(1),
            });
        }
        let operands: Option<Vec<(usize, &str)>> = d.operands.iter().map(|o| operand(o)).collect();
        let found = match operands {
            Some(ops) if !ops.is_empty() && ops.iter().all(|(j, _)| *j == ops[0].0) => {
                against[ops[0].0].derived.iter().any(|e| {
                    e.op == d.op
                        && e.params == d.params
                        && e.unit == d.unit
                        && e.operands
                            .iter()
                            .map(String::as_str)
                            .eq(ops.iter().map(|o| o.1))
                })
            }
            _ => false,
        };
        if !found {
            return Err(Error::NoDerived {
                name: d.name.clone(),
                a: pair(0),
                b: pair(1),
                unit: d.unit.clone(),
            });
        }
    }
    if header.length == short {
        length = short;
    }
    if length >= JSON_SAFE as i64 {
        return Err(Error::Length(i128::from(length)));
    }
    let layout = Layout {
        timebase,
        length,
        inputs,
        channels,
        derived: header.derived.iter().map(|d| d.declared()).collect(),
    };
    Ok(apply(&layout, against))
}

#[cfg(test)]
mod copying;
