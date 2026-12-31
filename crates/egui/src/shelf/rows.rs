//! What the rows of an open list are, whichever list it is: a decoder's items, its lines of text, or
//! what a search or a host's notes give. The one list (`list`) draws them all.

use std::collections::BTreeMap;
use std::ops::Range;

use escapement_tickwave_decode::{Id, Item, Store, Tick};
use escapement_tickwave_present::decoding::Common;
use escapement_tickwave_present::find::Match;
use escapement_tickwave_present::{self as present, Line, Row, Shown};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::{format_interval, plain_interval};
use escapement_tickwave_words::tr;

use super::pairs::Listing;
use super::{Note, Scene, icons::Mark};
use crate::decode::{Fault, Told};

/// What a row stands for, which is what a press on it goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Key {
    /// An item of an analysis, by the analysis's place.
    Item(usize, Id),
    /// A note, by its place among the host's.
    Note(usize),
    /// A channel of the recording.
    Channel(usize),
    /// A tick of the axis.
    Time(i64),
    /// The item whose citation is typed.
    Cited,
    /// Two edges, by their ticks, and one that is in no pair.
    Pair(i64, i64),
    Edge(i64),
}

/// A row of a list that isn't of one analysis's items.
pub(super) enum Found<'s> {
    Time(i64),
    /// An item of the analysis at this place, by its citation, and how going to it stands.
    Cited(usize, &'s str),
    Channel(usize),
    Item(usize, &'s Match),
    Note(usize),
}

/// The rows of a list, in the order it shows them.
pub(super) enum Rows<'s> {
    /// Items of the analysis at place `lane`, held by `store`.
    Items {
        lane: usize,
        shown: Shown<'s>,
        store: &'s Store,
    },
    /// Lines of the text of the analysis at place `lane`, whose items `store` holds.
    Lines {
        lane: usize,
        lines: &'s [Line],
        store: &'s Store,
    },
    Found(Vec<Found<'s>>),
    Pairs(&'s Listing),
}

/// A row as it is drawn.
pub(super) struct Written {
    pub key: Key,
    pub mark: Mark,
    /// What its kind is: for a list of several kinds, or of several decoders'.
    pub row: Row,
    /// What is drawn for its label, where that has a channel's whole name and a shorter one shows.
    pub short: Option<String>,
    /// Where it lies on the axis.
    pub span: Range<i64>,
    /// The end of that isn't known, which has its start instead.
    pub open: bool,
    /// Its item's span on the item's own timeline, which lights on the tracks.
    pub lights: Option<(Tick, Tick)>,
    /// The note waits for a decoder to say where it is.
    pub waits: bool,
    /// What it says is a figure.
    pub figure: bool,
    /// What it is under or over, where it lasts as the reader's limit doesn't allow.
    pub past: Option<String>,
}

impl Written {
    /// What a screen reader has of it, with the `value` drawn at its end.
    pub fn said(&self, value: Option<&str>) -> String {
        let line = self.row.line();
        let mut said = match (value, self.waits) {
            (_, true) => tr!("{line}, not found yet", line = line.trim_start()),
            (Some(value), _) => format!("{line}  {value}"),
            (None, _) => line,
        };
        if let Some(over) = &self.past {
            said += &format!(", {over}");
        }
        said
    }
}

impl Rows<'_> {
    pub fn len(&self) -> usize {
        match self {
            Self::Items { shown, .. } => shown.len(),
            Self::Lines { lines, .. } => lines.len(),
            Self::Found(found) => found.len(),
            Self::Pairs(of) => of.rows.len(),
        }
    }

    pub fn key(&self, k: usize) -> Option<Key> {
        match self {
            Self::Items { lane, shown, .. } => {
                let id = shown.rows(k..k + 1).first().copied()?;
                Some(Key::Item(*lane, id))
            }
            // A line is selected by the item its first character came from.
            Self::Lines { lane, lines, .. } => Some(Key::Item(*lane, lines.get(k)?.at.0)),
            Self::Found(found) => Some(match found.get(k)? {
                Found::Time(at) => Key::Time(*at),
                Found::Cited(..) => Key::Cited,
                Found::Channel(c) => Key::Channel(*c),
                Found::Item(lane, m) => Key::Item(*lane, m.id),
                Found::Note(n) => Key::Note(*n),
            }),
            Self::Pairs(of) => Some(of.rows.get(k)?.key()),
        }
    }

    /// The row that `key` is of.
    pub fn place(&self, key: Key) -> Option<usize> {
        match (self, key) {
            (Self::Items { lane, shown, .. }, Key::Item(l, id)) if l == *lane => shown.row(id),
            (Self::Lines { lane, lines, .. }, Key::Item(l, id)) if l == *lane => {
                // The line that holds the item's text, which may start after another's.
                let past = lines.partition_point(|line| line.at.0 <= id);
                let k = past.checked_sub(1)?;
                (lines[k].at.0 == id || lines[k].from.contains(&id)).then_some(k)
            }
            (Self::Pairs(of), key) => of.place(key),
            (Self::Found(_), key) => (0..self.len()).find(|&k| self.key(k) == Some(key)),
            _ => None,
        }
    }

    /// The first row at or after tick `at` of the axis, or the last where none is.
    pub fn from(&self, at: i64, of: &Scene<'_>) -> usize {
        self.starting(at, of).min(self.len().saturating_sub(1))
    }

    /// The first row at or after tick `at` of the axis where `next`, else the last before it.
    pub fn beside(&self, at: i64, next: bool, of: &Scene<'_>) -> Option<usize> {
        let k = self.starting(at, of);
        match next {
            true => Some(k).filter(|&k| k < self.len()),
            false => k.checked_sub(1),
        }
    }

    /// How many rows start before tick `at` of the axis.
    pub fn starting(&self, at: i64, of: &Scene<'_>) -> usize {
        if let Self::Pairs(Listing { in_time: false, .. }) = self {
            return 0;
        }
        let (mut lo, mut hi) = (0, self.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match self.start(mid, of).is_some_and(|start| start < at) {
                true => lo = mid + 1,
                false => hi = mid,
            }
        }
        lo
    }

    /// Where row `k` starts on the axis. A channel is at no time, and comes before all that are.
    pub fn start(&self, k: usize, of: &Scene<'_>) -> Option<i64> {
        let on = |lane: usize, tick| of.analyses[lane].map.axis_saturating(tick);
        match self {
            Self::Items { lane, shown, store } => {
                let id = *shown.rows(k..k + 1).first()?;
                Some(on(*lane, store.items().get(&id)?.start))
            }
            Self::Lines { lane, lines, .. } => Some(on(*lane, lines.get(k)?.start)),
            Self::Found(found) => match found.get(k)? {
                Found::Time(_) | Found::Cited(..) | Found::Channel(_) => None,
                Found::Item(lane, m) => Some(on(*lane, m.start)),
                Found::Note(n) => Some(of.notes.rows[*n].at.as_ref()?.start),
            },
            Self::Pairs(pairs) => Some(pairs.rows.get(k)?.span().start),
        }
    }

    /// Where rows `range` start on the axis.
    pub fn starts(&self, range: Range<usize>, of: &Scene<'_>) -> Vec<i64> {
        match self {
            // Its ids at once: a row at a time looks each up anew.
            Self::Items { lane, shown, store } => {
                let map = &of.analyses[*lane].map;
                (shown.rows(range).iter())
                    .filter_map(|id| Some(map.axis_saturating(store.items().get(id)?.start)))
                    .collect()
            }
            _ => range.filter_map(|k| self.start(k, of)).collect(),
        }
    }

    /// Where each lies on the axis, one that has no place at its start.
    pub fn spans(&self, of: &Scene<'_>) -> Vec<Range<i64>> {
        match self {
            Self::Items { lane, shown, store } => {
                let (an, items) = (&of.analyses[*lane], store.items());
                (shown.rows(0..shown.len()).iter())
                    .filter_map(|id| Some(items.get(id)?).map(|i| an.on_axis(i.start, i.end)))
                    .collect()
            }
            Self::Lines { lane, lines, store } => (lines.iter())
                .map(|line| of.line_at((*lane, store), line).0)
                .collect(),
            Self::Found(found) => (found.iter())
                .map(|found| match found {
                    Found::Item(lane, m) => of.analyses[*lane].on_axis(m.start, m.end),
                    Found::Note(n) => of.notes.rows[*n].at.clone().unwrap_or_default(),
                    Found::Time(_) | Found::Cited(..) | Found::Channel(_) => 0..0,
                })
                .collect(),
            Self::Pairs(of) => of.rows.iter().map(|one| one.span()).collect(),
        }
    }

    /// How long rows `range` last, None where the end of one isn't known.
    pub fn lengths(&self, range: Range<usize>, of: &Scene<'_>) -> Vec<Option<i64>> {
        (self.written(range, of, false).into_iter())
            .map(|(_, w)| (!w.open).then(|| w.span.end - w.span.start))
            .collect()
    }

    /// Rows `range`, each with its place, with what kind each is where `kinds`.
    pub fn written(
        &self,
        range: Range<usize>,
        of: &Scene<'_>,
        kinds: bool,
    ) -> Vec<(usize, Written)> {
        let range = range.start.min(self.len())..range.end.min(self.len());
        match self {
            Self::Items { lane, shown, store } => {
                let ids = range.clone().zip(shown.rows(range));
                ids.filter_map(|(k, id)| {
                    let item = store.items().get(&id)?;
                    Some((k, of.item_written(*lane, store, item, kinds)))
                })
                .collect()
            }
            Self::Lines { lane, lines, store } => (range.clone().zip(&lines[range]))
                .map(|(k, line)| (k, of.line_written((*lane, store), line)))
                .collect(),
            Self::Found(found) => (range.clone().zip(&found[range]))
                .map(|(k, f)| (k, of.found_written(f, kinds)))
                .collect(),
            Self::Pairs(pairs) => (range.clone().zip(&pairs.rows[range]))
                .map(|(k, one)| (k, pairs.written(one, of)))
                .collect(),
        }
    }

    /// What a menu on row `k` is of.
    pub fn told(&self, k: usize, of: &Scene<'_>) -> Option<Told> {
        match self {
            Self::Items { lane, store, .. } => {
                let (an, items) = (&of.analyses[*lane], store.items());
                let Key::Item(_, id) = self.key(k)? else {
                    return None;
                };
                let i = items.get(&id)?;
                Some(Told {
                    says: present::label(an.schema, an.labels, items, i),
                    start: i.start,
                    end: i.recorded_end(),
                    faults: of.faults(*lane, items, i),
                })
            }
            Self::Lines { lane, lines, .. } => {
                let (line, items) = (lines.get(k)?, of.analyses[*lane].store.items());
                let first = items.get(&line.at.0);
                Some(Told {
                    says: line.text.clone(),
                    start: line.start,
                    end: None,
                    faults: first.map_or_else(Vec::new, |i| of.faults(*lane, items, i)),
                })
            }
            Self::Found(found) => match found.get(k)? {
                Found::Item(lane, m) => Some(Told {
                    says: m.says.clone(),
                    start: m.start,
                    end: m.end,
                    faults: of.found_faults(*lane, m),
                }),
                _ => None,
            },
            Self::Pairs(_) => None,
        }
    }
}

impl Scene<'_> {
    /// What the rows of a group have in common, in words.
    pub fn common(&self, of: &Common) -> String {
        match of {
            Common::Words(words) => words.clone(),
            Common::Notes => tr!("notes").to_owned(),
            Common::Kind(lane, kind) => {
                let an = self.analyses.get(*lane);
                let kind = an.and_then(|an| an.schema.kind(*kind));
                let kind = kind.map_or(String::new(), |k| k.name.to_string());
                format!("{} {kind}", an.map_or("", |an| an.name))
            }
        }
    }

    fn faults(&self, lane: usize, items: &BTreeMap<Id, Item>, item: &Item) -> Vec<Fault> {
        (self.r).map_or_else(Vec::new, |r| Fault::all(r, lane, items, item))
    }

    /// What went wrong with the item that `m` begins with, which the window may not hold.
    fn found_faults(&self, lane: usize, m: &Match) -> Vec<Fault> {
        let an = &self.analyses[lane];
        if let Some(item) = an.store.items().get(&m.id) {
            return self.faults(lane, an.store.items(), item);
        }
        let error = an.schema.kind(m.id.kind).is_some_and(|k| k.error);
        let of = |r| Fault::saying(r, lane, (m.id.kind, m.own().to_owned()));
        self.r.filter(|_| error).map(of).into_iter().collect()
    }

    /// Whether the item that `m` begins with is an error that no reader expects.
    fn found_wrong(&self, lane: usize, m: &Match) -> bool {
        let error = (self.analyses[lane].schema.kind(m.id.kind)).is_some_and(|k| k.error);
        let r = self.r.filter(|r| error && !r.expected().is_empty());
        r.map_or(error, |r| !r.expects_saying(lane, m.id.kind, m.own()).1)
    }

    fn item_written(&self, lane: usize, store: &Store, item: &Item, kinds: bool) -> Written {
        let (an, tb) = (&self.analyses[lane], self.timebase);
        let error = (self.r).is_some_and(|r| r.is_error(lane, store.items(), item));
        Written {
            key: Key::Item(lane, item.id),
            mark: if error { Mark::Error } else { self.marks[lane] },
            row: Row::of(
                an.schema,
                an.labels,
                store.items(),
                item,
                &an.map,
                tb,
                kinds,
            ),
            span: an.on_axis(item.start, item.end),
            open: item.end.is_none(),
            lights: Some((item.start, item.end.unwrap_or(item.start))),
            short: None,
            waits: false,
            figure: false,
            past: None,
        }
    }

    /// Where a line lies on the axis, and on its items' own timeline.
    fn line_at(&self, (lane, store): (usize, &Store), line: &Line) -> (Range<i64>, (Tick, Tick)) {
        let last = line.from.last().map_or(line.start, |id| {
            let end = store.items().get(id).and_then(|item| item.end);
            // Else it started no later than this.
            end.unwrap_or(id.anchor)
        });
        let end = last.max(line.start);
        let span = self.analyses[lane].on_axis(line.start, Some(end));
        (span, (line.start, end))
    }

    fn line_written(&self, (lane, store): (usize, &Store), line: &Line) -> Written {
        let an = &self.analyses[lane];
        let (span, lights) = self.line_at((lane, store), line);
        let at = an.map.axis_saturating(line.start);
        Written {
            key: Key::Item(lane, line.at.0),
            mark: self.marks[lane],
            row: Row {
                label: line.text.clone(),
                marked: !line.doubted.is_empty(),
                ..self.timed(at, an.map.m())
            },
            span,
            open: false,
            lights: Some(lights),
            short: None,
            waits: false,
            figure: false,
            past: None,
        }
    }

    fn found_written(&self, found: &Found<'_>, kinds: bool) -> Written {
        let kind = |words: &str| kinds.then(|| words.to_owned());
        match found {
            Found::Item(lane, m) => {
                let an = &self.analyses[*lane];
                let error = self.found_wrong(*lane, m);
                Written {
                    key: Key::Item(*lane, m.id),
                    mark: if error {
                        Mark::Error
                    } else {
                        self.marks[*lane]
                    },
                    row: Row {
                        kind: kind(an.name),
                        ..m.row(an.schema, &an.map, self.timebase, false)
                    },
                    span: an.on_axis(m.start, m.end),
                    open: m.end.is_none(),
                    lights: Some((m.start, m.end.unwrap_or(m.start))),
                    short: None,
                    waits: false,
                    figure: false,
                    past: None,
                }
            }
            Found::Note(n) => {
                let note = &self.notes.rows[*n];
                self.other(
                    Key::Note(*n),
                    Mark::Note,
                    note.at.clone(),
                    Row {
                        label: note.words.clone(),
                        kind: kind(tr!("note")),
                        ..self.note_timed(note)
                    },
                )
            }
            Found::Channel(c) => {
                let name = self.named(*c);
                let row = Row {
                    label: name.whole.to_owned(),
                    kind: kind(tr!("channel")),
                    ..untimed()
                };
                Written {
                    short: name.is_short().then(|| name.shown.to_owned()),
                    ..self.other(Key::Channel(*c), Mark::Channel, None, row)
                }
            }
            Found::Cited(lane, says) => self.cited_written(*lane, says, kinds),
            Found::Time(at) => {
                let row = Row {
                    label: tr!("Go to this time").to_owned(),
                    kind: kind(tr!("time")),
                    ..self.timed(*at, self.facts.step)
                };
                self.other(Key::Time(*at), Mark::Time, Some(*at..*at), row)
            }
        }
    }

    /// What is typed is a citation: `says` is how going to it stands.
    fn cited_written(&self, lane: usize, says: &str, kinds: bool) -> Written {
        let row = Row {
            label: says.to_owned(),
            kind: kinds.then(|| self.analyses[lane].name.to_owned()),
            ..untimed()
        };
        self.other(Key::Cited, self.marks[lane], None, row)
    }

    fn other(&self, key: Key, mark: Mark, at: Option<Range<i64>>, row: Row) -> Written {
        Written {
            key,
            mark,
            row,
            short: None,
            waits: matches!(key, Key::Note(_)) && at.is_none(),
            figure: false,
            past: None,
            span: at.unwrap_or_default(),
            open: false,
            lights: None,
        }
    }

    fn note_timed(&self, note: &Note) -> Row {
        match &note.at {
            Some(at) => self.timed(at.start, self.facts.step),
            None => untimed(),
        }
    }

    /// A row at tick `at` of the axis, by a source each of whose ticks is `step` of the axis's, that says
    /// nothing yet. A time tied to no channel is by the finest source.
    fn timed(&self, at: i64, step: Ratio) -> Row {
        let tb = self.timebase;
        Row {
            time: format_interval(at, tb, step),
            ms: plain_interval(at, tb, step, "ms").unwrap_or_default(),
            ..untimed()
        }
    }
}

fn untimed() -> Row {
    Row {
        time: String::new(),
        ms: String::new(),
        kind: None,
        label: String::new(),
        marked: false,
    }
}
