//! What a viewer says of itself.

use std::collections::BTreeMap;
use std::time::SystemTime;

use chrono::{DateTime, Local, SecondsFormat};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_view::readouts::format_interval;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The answer's format.
pub const FORMAT: &str = "tickwave-viewing/1";

/// One program's answer. `tickwave open` serves a recording to any number of pages, and gives a
/// [`Viewing`] for each.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub format: String,
    /// The process that answers.
    pub pid: u32,
    /// What each of its views shows.
    pub viewing: Vec<Viewing>,
    /// What it has nothing to say of, and why.
    #[serde(default)]
    pub nothing: Vec<Asked>,
}

/// A view with nothing to say: no recording is open in it, or it didn't answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Asked {
    pub why: String,
    /// The recording it's for, where that is known.
    pub recording: Option<Shown>,
    /// It has no recording open. Otherwise it may have one, `recording` or one it didn't name.
    #[serde(default)]
    pub empty: bool,
}

impl Reply {
    pub fn of(viewing: Vec<Viewing>, nothing: Vec<Asked>) -> Self {
        Self {
            format: FORMAT.into(),
            pid: std::process::id(),
            viewing,
            nothing,
        }
    }

    /// The answer of a program that can't say what it shows, and `why`.
    pub fn nothing(why: impl Into<String>) -> Self {
        let asked = Asked {
            why: why.into(),
            recording: None,
            empty: false,
        };
        Self::of(Vec::new(), vec![asked])
    }

    /// The answer of a viewer with no recording open.
    pub fn empty() -> Self {
        let mut reply = Self::nothing("No recording is open in it");
        reply.nothing[0].empty = true;
        reply
    }
}

/// What one view shows at a moment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Viewing {
    pub viewer: Viewer,
    /// It's in a tab with another in front, so its reader doesn't see it now.
    #[serde(default)]
    pub behind: bool,
    /// When this was so, as RFC 3339 gives it, in the computer's own time zone.
    pub at: String,
    /// When its reader last did something in it; None before they have.
    pub last_used: Option<String>,
    pub recording: Shown,
    /// The part of the timeline shown.
    pub window: Span,
    /// The span selected on the timeline.
    pub selection: Option<Span>,
    /// The decoded item selected.
    pub item: Option<Item>,
    pub cursors: Cursors,
    /// The channels with a row, from the top.
    pub channels: Vec<Channel>,
    pub decoders: Vec<Decoder>,
    /// The decoders with the settings they run with, as `[[decode]]` tables: a file a command's
    /// `--recipe` takes. None without decoders.
    pub recipe: Option<String>,
    /// The persistence view shown in the timeline's place, if one is.
    pub persistence: Option<Persistence>,
    /// How many notes the sidecar as last saved doesn't hold as they are: added or changed since.
    pub unsaved_notes: usize,
    /// How many notes it holds that have been removed since.
    pub removed_notes: usize,
}

impl Viewing {
    /// Whether the reader has selected something in what they see: while a persistence view shows,
    /// that is a span of its own, as the timeline and its selection are out of sight.
    pub fn selected(&self) -> bool {
        match &self.persistence {
            Some(persistence) => persistence.selection.is_some(),
            None => self.selection.is_some() || self.item.is_some(),
        }
    }

    /// When its reader last did something in it, for the order of several; None before they have,
    /// and for a time that doesn't read.
    pub fn used(&self) -> Option<SystemTime> {
        let used = DateTime::parse_from_rfc3339(self.last_used.as_deref()?).ok()?;
        Some(used.into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Viewer {
    /// The native viewer.
    #[serde(rename = "tickwave-viewer")]
    Native,
    /// A page `tickwave open` serves.
    #[serde(rename = "tickwave open")]
    Page,
}

impl Viewer {
    pub fn name(self) -> &'static str {
        match self {
            Self::Native => "tickwave-viewer",
            Self::Page => "tickwave open",
        }
    }
}

/// The recording shown.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    /// Its file's name, or a capture's before Save.
    pub name: String,
    /// The file a command can open; None for one that isn't a file on this computer, or that its
    /// viewer can't find the path of.
    pub path: Option<String>,
    /// Where it was read from, where that isn't `path`: an address, or a file in a zip.
    #[serde(default)]
    pub from: Option<String>,
    /// Its content id; None before a recording has one.
    pub id: Option<String>,
    /// What's shown is a recording on disk. False for a capture or a merge not saved yet.
    pub saved: bool,
    /// The files a capture or a merge not saved yet is made of.
    #[serde(default)]
    pub made_of: Vec<String>,
}

/// A time on an axis.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct At {
    /// In the recording's ticks, as a command's `--from` takes it.
    pub tick: i64,
    /// As the viewer writes it, with a plain space before its unit.
    pub time: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start: At,
    pub end: At,
    pub length: At,
}

/// A decoded item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// As `tickwave decode --json` and a sidecar's `ref` name it; None for the moment its decoder
    /// is starting again.
    pub citation: Option<String>,
    /// The words it shows; None while its part of the recording isn't decoded.
    pub label: Option<String>,
    /// Where it starts; None as for `label`.
    pub start: Option<At>,
    /// Where it ends; None as for `label`, and for one still open or cut short by the recording.
    pub end: Option<At>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursors {
    pub a: Option<At>,
    pub b: Option<At>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    /// Its name in the recording.
    pub name: String,
    /// The name its row shows, where the reader has typed another.
    pub shown_as: Option<String>,
    /// How far the reader moved it, not saved yet.
    #[serde(default)]
    pub moved: Option<At>,
    /// The part of it the reader's trim keeps, not saved yet.
    #[serde(default)]
    pub kept: Option<Span>,
}

/// A decoder on the recording. The whole of its settings are in [`Viewing::recipe`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Decoder {
    /// Its name, which citations of its items start with.
    pub id: String,
    pub decoder: String,
    /// The sidecar as last saved has it the same.
    pub saved: bool,
    /// What the sidecar has otherwise, by its key in the `[[decode]]` table. Empty where `saved`,
    /// and for a decoder the sidecar doesn't have.
    pub changed: BTreeMap<String, Seen>,
    /// Why it doesn't run, where it doesn't.
    #[serde(default)]
    pub stopped: Option<String>,
}

/// A setting as it's shown and as it was saved; None where a table leaves it to the decoder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    pub shown: Option<Value>,
    pub saved: Option<Value>,
}

/// A persistence view. Its times count from the anchor, which is each occurrence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Persistence {
    pub id: String,
    pub label: Option<String>,
    pub window: Option<Span>,
    pub selection: Option<Span>,
    pub cursors: Cursors,
}

/// Writes ticks of one recording as times.
#[derive(Clone, Copy, Debug)]
pub struct Times {
    pub timebase: Ratio,
    /// The ticks one tick of the finest source spans, which the last digit stands at.
    pub step: Ratio,
}

impl Times {
    pub fn at(&self, tick: i64) -> At {
        At {
            tick,
            time: format_interval(tick, self.timebase, self.step).replace('\u{a0}', " "),
        }
    }

    pub fn span(&self, start: i64, end: i64) -> Span {
        Span {
            start: self.at(start),
            end: self.at(end),
            length: self.at(end.saturating_sub(start)),
        }
    }

    pub fn cursors(&self, [a, b]: [Option<i64>; 2]) -> Cursors {
        Cursors {
            a: a.map(|t| self.at(t)),
            b: b.map(|t| self.at(t)),
        }
    }
}

/// `time` as an answer gives one: RFC 3339, to the millisecond, in the computer's time zone.
pub fn stamp(time: SystemTime) -> String {
    DateTime::<Local>::from(time).to_rfc3339_opts(SecondsFormat::Millis, false)
}

/// The time of day, as a viewer's own line says when it was asked: `14:03:22`.
pub fn now() -> String {
    Local::now().format("%H:%M:%S").to_string()
}
