//! What an article's figures show of the recording: the sidecar's note that each names, the channels
//! it is on over a stretch of its own, and its measure. The query thread reads them together, once
//! nothing the graph asked for waits.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

use escapement_tickwave_view::format::annotations::{Annotation, MeasureKind};
use escapement_tickwave_view::notes::{Pad, inset_window};
use escapement_tickwave_view::readouts::{Measure, Reading, measure_reading};
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::{Answer, ChannelKind, Error, Query, Recording};

use super::Slot;
use super::aside::{self, Aside, Tries, Unread};

/// How many notes are read at once, and an ask let go of between.
const PAGE: usize = 4096;

/// What a figure is of.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Of {
    /// The sidecar's note of this id.
    Named(String),
    Note(Box<Annotation>),
}

/// Each with how many columns its channels are drawn in: none for the note alone.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ask(pub Vec<(Of, Option<u32>)>);

#[derive(Clone, Debug)]
pub(crate) struct Read {
    pub note: Annotation,
    /// None where they weren't asked for, or are to be asked for again.
    pub channels: Option<Channels>,
}

/// Why a note doesn't read.
#[derive(Clone, Debug)]
pub(crate) struct Failed {
    pub why: String,
    /// It is to be asked for again.
    pub unread: bool,
}

/// The channels that a note is on, over its stretch.
#[derive(Clone, Debug)]
pub(crate) struct Channels {
    pub stretch: Range<i64>,
    pub columns: u32,
    /// By their places in the recording.
    pub channels: Vec<usize>,
    /// Theirs, in that order; None where they didn't read.
    pub answer: Option<Answer>,
    /// The least and greatest value of each analog one over the recording.
    pub wholes: Vec<(usize, Option<ValueRange>)>,
    /// What its `measure` says, and of which channel.
    pub measure: Option<(String, Reading)>,
}

/// The ticks that the figure of `note` shows, of a recording of `length`.
pub(crate) fn stretch_of(note: &Annotation, length: i64) -> Range<i64> {
    inset_window(note.start, note.end, length, Pad::default())
}

impl aside::Ask for Ask {
    /// Each asked for, in order: none where the sidecar has no such note, or why it doesn't read.
    type Read = Vec<Result<Option<Read>, Failed>>;

    fn read(&self, recording: &Recording, tries: &Tries<'_>) -> Option<Self::Read> {
        let mut named: HashMap<&str, Option<Annotation>> = HashMap::new();
        named.extend(self.0.iter().filter_map(|(of, _)| match of {
            Of::Named(id) => Some((id.as_str(), None)),
            Of::Note(_) => None,
        }));
        let found = match find(recording, &mut named, tries.cancel) {
            Err(Error::Cancelled) => return None,
            found => found.map_err(|why| Failed {
                why: why.to_string(),
                unread: tries.passes(&why),
            }),
        };
        let mut read = Vec::with_capacity(self.0.len());
        for (of, columns) in &self.0 {
            let note = match of {
                Of::Note(note) => Some((**note).clone()),
                Of::Named(id) => match (&found, named.get(id.as_str()).cloned().flatten()) {
                    (Err(why), None) => {
                        read.push(Err(why.clone()));
                        continue;
                    }
                    (_, note) => note,
                },
            };
            let Some(note) = note else {
                read.push(Ok(None));
                continue;
            };
            let channels = match columns {
                Some(columns) => Channels::read(recording, &note, *columns, tries)?.ok(),
                None => None,
            };
            read.push(Ok(Some(Read { note, channels })));
        }
        Some(read)
    }

    fn aside(slot: &mut Slot) -> &mut Aside<Self> {
        &mut slot.figures
    }
}

/// Reads the notes `named` by their ids.
fn find(
    of: &Recording,
    named: &mut HashMap<&str, Option<Annotation>>,
    cancel: &AtomicBool,
) -> Result<(), Error> {
    let (mut missing, mut after) = (named.len(), None);
    if missing > 0 {
        // A bundled sidecar gives an alias of another note only once it is read whole.
        of.load_markers()?;
    }
    while missing > 0 {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let page = of.try_markers(i64::MIN..i64::MAX, after, PAGE)?;
        for marker in page.entries {
            if let Some(note @ None) = named.get_mut(marker.annotation.id.as_str()) {
                *note = Some(marker.annotation);
                missing -= 1;
            }
        }
        match page.next {
            Some(next) => after = Some(next),
            None => break,
        }
    }
    Ok(())
}

impl Channels {
    /// None once it is cancelled.
    fn read(
        of: &Recording,
        note: &Annotation,
        columns: u32,
        tries: &Tries<'_>,
    ) -> Option<Result<Self, Unread>> {
        let all = of.channels();
        let channels = shown(of, note);
        let analog = |c: &usize| !matches!(all[*c].kind, ChannelKind::Digital);
        let analog: Vec<usize> = channels.iter().copied().filter(analog).collect();
        let stretch = stretch_of(note, of.length());
        let mut query = Query::new(stretch.clone(), columns);
        query.channels.clone_from(&channels);
        query.fallbacks = analog.iter().map(|&c| (c, columns)).collect();
        // The sidecar's paint alone, and no note.
        (query.markers.paints, query.markers.limit) = (true, 0);
        let (answer, measure) = (
            tries.part(|| of.query(&query, tries.cancel))?,
            measured(of, note, tries)?,
        );
        let (Ok(answer), Ok(measure)) = (answer, measure) else {
            return Some(Err(Unread));
        };
        let whole = |(n, c)| {
            let over = answer.as_ref().and_then(|a| a.fallbacks.get(n));
            (c, over.and_then(super::extremes))
        };
        Some(Ok(Self {
            wholes: analog.into_iter().enumerate().map(whole).collect(),
            measure,
            stretch,
            columns,
            channels,
            answer,
        }))
    }
}

/// The channels that `note` is on, those of the stored view first and in its order: all of that view's
/// where it names none.
pub(crate) fn shown(of: &Recording, note: &Annotation) -> Vec<usize> {
    let stored = of.stored_view().ok().flatten().and_then(|v| v.channels);
    let every = || of.channels().iter().map(|c| c.name.clone()).collect();
    let mut names: Vec<String> = stored.unwrap_or_else(every);
    if !note.channels.is_empty() {
        names.retain(|name| note.channels.contains(name));
        let more = note.channels.iter().filter(|name| !names.contains(name));
        names.extend(more.cloned().collect::<Vec<_>>());
    }
    let read = |c: &usize| of.channels()[*c].unavailable.is_none();
    (names.iter().filter_map(|name| of.channel(name)))
        .filter(read)
        .collect()
}

/// What `note`'s measure says over its span; None in it where it has none, or it doesn't read.
fn measured(
    of: &Recording,
    note: &Annotation,
    tries: &Tries<'_>,
) -> Option<Result<Option<(String, Reading)>, Unread>> {
    let (Some(measure), Some(end)) = (&note.measure, note.end) else {
        return Some(Ok(None));
    };
    let Some(c) = of.channel(&measure.channel) else {
        return Some(Ok(None));
    };
    let edges = match tries.part(|| of.source_edges(c, note.start..end, tries.cancel))? {
        Ok(edges) => edges,
        Err(unread) => return Some(Err(unread)),
    };
    let what = match measure.what {
        MeasureKind::Rate => Measure::Rate,
        MeasureKind::Period => Measure::Period,
        MeasureKind::Duration => Measure::Duration,
    };
    let reading = edges.and_then(|edges| measure_reading(what, &edges, of.timebase()));
    Some(Ok(reading.map(|reading| (measure.channel.clone(), reading))))
}
