//! What a step changed, in words, and what of it to bring into sight. The words are those of
//! `testdata/view/undo.json`, which the Open page has too.

use std::collections::HashSet;

use escapement_tickwave_decode::recipe::Registry;
use escapement_tickwave_format::annotations::{Analysis, View as Opens};
use escapement_tickwave_format::edit::Fields;
use escapement_tickwave_present::persistence::View;
use escapement_tickwave_words::{tr, tr_mark, tr_n};

use super::{Said, Sight};
use crate::setup_stand::{RowStand, SetupStand};
use crate::sidecar::Agents;

/// What can be done, as Undo names it; and what is said of that where it took something away or put rows
/// together.
#[derive(Clone, Copy, Debug)]
pub struct What {
    says: &'static str,
    away: Option<Away>,
}

type Away = fn(&[&str]) -> String;

const fn quiet(says: &'static str) -> What {
    What { says, away: None }
}

const fn aloud(says: &'static str, away: Away) -> What {
    What {
        says,
        away: Some(away),
    }
}

const NOTE_ADDED: What = quiet(tr_mark!("note added"));
const NOTE_TAKEN_OUT: What = aloud(tr_mark!("note taken out"), |n| {
    tr!("Taken out: {names}", names = n[0])
});
const NOTE_CHANGED: What = quiet(tr_mark!("note changed"));
const NOTE_MOVED: What = quiet(tr_mark!("note moved"));
const DECODER_ADDED: What = quiet(tr_mark!("decoder added"));
const DECODER_TAKEN_OFF: What = aloud(tr_mark!("decoder taken off"), |n| {
    tr!("Taken off: {names}", names = n[0])
});
const DECODER_CHANGED: What = quiet(tr_mark!("decoder changed"));
const EXPECTED_CHANGED: What = quiet(tr_mark!("expected errors changed"));
const ROWS_JOINED: What = aloud(tr_mark!("rows joined"), |n| {
    tr!(
        "{channel} is in one row with {onto}",
        channel = n[0],
        onto = n[1]
    )
});
const ROWS_TAKEN_APART: What = aloud(tr_mark!("rows taken apart"), |n| {
    tr!("{channel} has a row of its own", channel = n[0])
});
const VIEW_TAKEN_AWAY: What = aloud(tr_mark!("persistence view taken away"), |n| {
    tr!("{name}: taken away", name = n[0])
});
const VIEW_CHANGED: What = quiet(tr_mark!("persistence view changed"));
pub const CHANGES_DISCARDED: What = quiet(tr_mark!("changes discarded"));
const ROW_HIDDEN: What = aloud(tr_mark!("row hidden"), |n| {
    tr!("Hidden: {names}", names = n[0])
});
const ROW_BROUGHT_BACK: What = quiet(tr_mark!("row brought back"));
const ROW_KEPT: What = quiet(tr_mark!("row kept at the top"));
const ROW_LET_SCROLL: What = quiet(tr_mark!("row let scroll"));
const ROW_MOVED: What = quiet(tr_mark!("row moved"));
const ROWS_CHANGED: What = quiet(tr_mark!("rows changed"));
pub const SETUP_TAKEN: What = quiet(tr_mark!("names and decoders taken"));
const CHANNEL_RENAMED: What = quiet(tr_mark!("channel renamed"));
const UNIT_CHANGED: What = quiet(tr_mark!("unit changed"));
const CHANNEL_TRIMMED: What = aloud(tr_mark!("channel trimmed"), |n| {
    tr!("Trimmed: {channel}", channel = n[0])
});
const CHANNELS_TRIMMED: What = aloud(tr_mark!("channels trimmed"), |n| {
    let count = n[0].parse().unwrap_or(0);
    tr_n!(
        count,
        "Trimmed: {n} channel",
        "Trimmed: {n} channels",
        n = n[0]
    )
});
const CHANNEL_MOVED: What = quiet(tr_mark!("channel moved"));
const CHANNEL_TAKEN: What = quiet(tr_mark!("channel taken"));
const CHANNEL_LEFT_OUT: What = quiet(tr_mark!("channel left out"));
const CHANNEL_REMOVED: What = aloud(tr_mark!("channel removed"), |n| {
    tr!("Removed: {channel}", channel = n[0])
});
const RECORDING_MOVED: What = quiet(tr_mark!("recording moved"));
const RECORDING_HELD: What = quiet(tr_mark!("recording held"));
const RECORDING_LET_GO: What = quiet(tr_mark!("recording let go"));
const RECORDING_STRETCHED: What = quiet(tr_mark!("recording stretched"));
const RECORDING_RENAMED: What = quiet(tr_mark!("recording renamed"));
const TITLE_CHANGED: What = quiet(tr_mark!("title changed"));
const METADATA_CHANGED: What = quiet(tr_mark!("metadata changed"));
const STORED_OTHERWISE: What = quiet(tr_mark!("way it's stored changed"));
const FILE_CHANGED: What = quiet(tr_mark!("file changed"));

impl What {
    pub fn said(self) -> Said {
        Said {
            says: self.says,
            away: None,
            back: None,
            forth: None,
        }
    }

    /// It was done to what goes by `names`.
    fn to(self, names: &[&str]) -> Said {
        Said {
            away: self.away.map(|words| words(names)),
            ..self.said()
        }
    }

    /// `to`, whichever way it's turned what it was done to is at `sight`.
    fn at(self, sight: Sight) -> Said {
        self.said().at(sight)
    }
}

impl Said {
    fn at(self, sight: Sight) -> Self {
        Self {
            forth: Some(sight.clone()),
            ..self.back_at(sight)
        }
    }

    /// Made again, there is nothing left to see.
    fn back_at(self, sight: Sight) -> Self {
        Self {
            back: Some(sight),
            ..self
        }
    }
}

/// What a list went through, each of it by its `id`, `at` that in sight and as `called`: all that went,
/// or the first that came or is another, or that their order is. None where it is as it was.
fn list_said<'a, T: PartialEq>(
    (was, is): (&'a [T], &'a [T]),
    (id, at): (impl Fn(&T) -> &str, fn(String) -> Sight),
    called: impl Fn(&T) -> String,
    [added, taken, changed, moved]: [What; 4],
) -> Option<Said> {
    let other = was.iter().zip(is).find(|(a, b)| a != b);
    if other.is_none() && was.len() == is.len() {
        return None;
    }
    let ids = |of: &'a [T]| -> HashSet<&'a str> { of.iter().map(&id).collect() };
    let (had, has) = (ids(was), ids(is));
    let at = |of: &T| at(id(of).to_owned());
    let changes = |(a, b): (&T, &T)| Said {
        back: Some(at(a)),
        ..changed.at(at(b))
    };
    let went: Vec<_> = (was.iter().enumerate())
        .filter(|(_, t)| !has.contains(id(t)))
        .collect();
    let mut came = (is.iter().enumerate()).filter(|(_, t)| !had.contains(id(t)));
    let (first, more) = (came.next(), came.next());
    // One that goes by another id now is the one it was.
    if let ([(i, a)], Some((k, b)), None) = (&went[..], first, more)
        && *i == k
    {
        return Some(changes((a, b)));
    }
    if let Some((_, first)) = went.first() {
        let names: Vec<String> = went.iter().map(|(_, t)| called(t)).collect();
        return Some(taken.to(&[&names.join(", ")]).back_at(at(first)));
    }
    if let Some((_, came)) = first {
        return Some(added.at(at(came)));
    }
    match was.iter().zip(is).find(|(a, b)| id(a) != id(b)) {
        Some((a, _)) => Some(moved.at(at(a))),
        None => other.map(changes),
    }
}

/// What the notes written by hand went through; None where they are as they were.
pub fn notes_said(was: &[Fields], is: &[Fields]) -> Option<Said> {
    fn id(note: &Fields) -> &str {
        note.id.as_deref().unwrap_or_default()
    }
    let label = |note: &Fields| note.label.clone().filter(|label| !label.is_empty());
    let called = |note: &Fields| label(note).unwrap_or_else(|| id(note).to_owned());
    let whats = [NOTE_ADDED, NOTE_TAKEN_OUT, NOTE_CHANGED, NOTE_MOVED];
    list_said((was, is), (id, Sight::Note), called, whats)
}

/// The notes of agents that `agents` takes out, each as `called`; None where there is none.
pub fn agents_said(agents: &Agents, called: impl Fn(&str) -> String) -> Option<Said> {
    let out: Vec<&str> = agents.out().collect();
    let names: Vec<String> = out.iter().map(|id| called(id)).collect();
    let first = Sight::Note((*out.first()?).to_owned());
    Some(NOTE_TAKEN_OUT.to(&[&names.join(", ")]).back_at(first))
}

/// What the decoder of `table` goes by: its own label, or its kind's in `registry`.
pub fn decoder_called(table: &Analysis, registry: &Registry) -> String {
    let kind = || registry.find(&table.decoder, table.version);
    let own = table.label.clone().or_else(|| Some(kind()?.label.clone()));
    own.unwrap_or_else(|| table.decoder.clone())
}

/// What the decoders went through, each as `called`; None where they are as they were.
pub fn decoders_said(
    was: &[Analysis],
    is: &[Analysis],
    called: impl Fn(&Analysis) -> String,
) -> Option<Said> {
    let changed = DECODER_CHANGED;
    let whats = [DECODER_ADDED, DECODER_TAKEN_OFF, changed, changed];
    list_said((was, is), (|t| &t.id, Sight::Decoder), called, whats)
}

/// What else of the sidecar's text is another, by how it says the recording opens.
pub fn opens_said(was: &Opens, is: &Opens) -> Said {
    match (&was.expected, &was.expected_kinds) == (&is.expected, &is.expected_kinds) {
        true => FILE_CHANGED.said(),
        false => EXPECTED_CHANGED.said(),
    }
}

/// The channel `from`, whose name is `name`, was put in the row of the one named `onto`, or without one
/// was given a row of its own.
pub fn shared((from, name): (usize, &str), onto: Option<&str>) -> Said {
    let said = match onto {
        Some(onto) => ROWS_JOINED.to(&[name, onto]),
        None => ROWS_TAKEN_APART.to(&[name]),
    };
    said.at(Sight::Channel(from))
}

/// The rows as a step has them, each channel by its place in the recording.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowsStand {
    /// Every channel, in order.
    pub order: Vec<usize>,
    pub hidden: Vec<usize>,
    /// Those that stay at the top.
    pub kept: Vec<usize>,
    /// The decoders hidden, by their ids.
    pub decoders: Vec<String>,
}

/// The one of `is` that alone is in another place than in `was`, or the first that is.
fn moved(
    was: impl IntoIterator<Item = usize>,
    is: impl IntoIterator<Item = usize>,
) -> Option<usize> {
    let [was, is]: [Vec<usize>; 2] = [was.into_iter().collect(), is.into_iter().collect()];
    let both = |of: &[usize], other: &[usize]| -> Vec<usize> {
        of.iter().copied().filter(|c| other.contains(c)).collect()
    };
    let (a, b) = (both(&was, &is), both(&is, &was));
    let without =
        |of: &[usize], x: usize| -> Vec<usize> { of.iter().copied().filter(|c| *c != x).collect() };
    let first = b.iter().zip(&a).find(|(now, then)| now != then)?.0;
    let alone = b.iter().find(|&&x| without(&a, x) == without(&b, x));
    Some(*alone.unwrap_or(first))
}

/// What the rows went through, a channel and a decoder as they are `called`; None where they are as they
/// were.
pub fn rows_said(
    was: &RowsStand,
    is: &RowsStand,
    (channel, decoder): (impl Fn(usize) -> String, impl Fn(&str) -> String),
) -> Option<Said> {
    let shown = |of: &RowsStand| -> Vec<usize> {
        let shows = |c: &usize| !of.hidden.contains(c);
        of.order.iter().copied().filter(shows).collect()
    };
    let named = |(channels, decoders): (Vec<&usize>, Vec<&String>)| -> Vec<(String, Sight)> {
        let channels = channels.iter().map(|&&c| (channel(c), Sight::Channel(c)));
        let decoders = decoders.iter();
        let decoders = decoders.map(|&id| (decoder(id), Sight::Decoder(id.clone())));
        channels.chain(decoders).collect()
    };
    let hid = |was: &RowsStand, is: &RowsStand| {
        named((
            less(&is.hidden, &was.hidden),
            less(&is.decoders, &was.decoders),
        ))
    };
    let kept = |was: &RowsStand, is: &RowsStand| named((less(&is.kept, &was.kept), vec![]));
    let place = moved(shown(was), shown(is));
    let ways = [
        (ROW_HIDDEN, hid(was, is)),
        (ROW_BROUGHT_BACK, hid(is, was)),
        (ROW_KEPT, kept(was, is)),
        (ROW_LET_SCROLL, kept(is, was)),
        (ROW_MOVED, named((place.iter().collect(), vec![]))),
    ];
    let mut changed = ways.into_iter().filter(|(_, of)| !of.is_empty());
    let (what, of) = changed.next()?;
    if changed.next().is_some() {
        return Some(ROWS_CHANGED.said());
    }
    let (names, mut at): (Vec<String>, Vec<Sight>) = of.into_iter().unzip();
    let (said, at) = (what.to(&[&names.join(", ")]), at.swap_remove(0));
    Some(match said.away.is_some() {
        true => said.back_at(at),
        false => said.at(at),
    })
}

/// What of `a` isn't in `b`.
fn less<'a, T: PartialEq>(a: &'a [T], b: &[T]) -> Vec<&'a T> {
    a.iter().filter(|x| !b.contains(x)).collect()
}

/// What the persistence views went through, each as it's `called`, and whether it's `changed` from how it
/// opened; None where the reader only opened one, or nothing.
pub fn laid_said(
    was: &[View],
    is: &[View],
    (called, changed): (impl Fn(&View) -> String, impl Fn(&View) -> bool),
) -> Option<Said> {
    let of = |views: &'_ [View], view: &View| {
        (views.iter().find(|v| v.table.id == view.table.id)).map(|v| v.table.clone())
    };
    if let Some(gone) = was.iter().find(|view| of(is, view).is_none()) {
        return Some(VIEW_TAKEN_AWAY.to(&[&called(gone)]));
    }
    let another = was.iter().any(|v| of(is, v).as_ref() != Some(&v.table));
    let new = is.iter().any(|v| of(was, v).is_none() && changed(v));
    (another || new).then(|| VIEW_CHANGED.said())
}

/// What a capture's setup went through; None where it is as it was. `called` is what a channel shows
/// as, and `on_axis` places a tick of its own on the axis.
pub fn setup_said(
    was: &SetupStand,
    is: &SetupStand,
    (called, on_axis): (impl Fn(usize) -> String, impl Fn(usize, i64) -> i64),
) -> Option<Said> {
    let pairs: Vec<(&RowStand, &RowStand)> = (is.rows.iter())
        .filter_map(|now| Some((was.rows.iter().find(|r| r.channel == now.channel)?, now)))
        .collect();
    let other = |alike: fn(&RowStand, &RowStand) -> bool| {
        let mut others = pairs.iter().copied().filter(move |(a, b)| !alike(a, b));
        others.next().map(|first| (first, others.count() + 1))
    };
    let at = |row: &RowStand| Sight::Channel(row.channel);
    let stays = |row: &RowStand| pairs.iter().any(|(was, _)| was.channel == row.channel);
    if let Some(gone) = was.rows.iter().find(|row| !stays(row)) {
        // The list has no name typed for it any more.
        let name = match gone.name.trim() {
            "" => called(gone.channel),
            typed => typed.to_owned(),
        };
        return Some(CHANNEL_REMOVED.to(&[&name]).back_at(at(gone)));
    }
    if let Some(((_, now), _)) = other(|a, b| a.name == b.name) {
        return Some(CHANNEL_RENAMED.at(at(now)));
    }
    if let Some(((_, now), _)) = other(|a, b| a.unit == b.unit) {
        return Some(UNIT_CHANGED.at(at(now)));
    }
    if let Some(((before, now), count)) = other(|a, b| a.keep == b.keep) {
        let what = if count > 1 {
            CHANNELS_TRIMMED
        } else {
            CHANNEL_TRIMMED
        };
        let Some(end) = trimmed_at(before, now) else {
            return Some(what.at(at(now)));
        };
        let names = if count > 1 {
            count.to_string()
        } else {
            called(now.channel)
        };
        let end = on_axis(now.channel, end);
        return Some(what.to(&[&names]).at(Sight::Tick(now.channel, end)));
    }
    if let Some(((_, now), _)) = other(|a, b| a.offset == b.offset) {
        return Some(CHANNEL_MOVED.at(at(now)));
    }
    if let Some(((_, now), _)) = other(|a, b| a.take == b.take) {
        let what = if now.take {
            CHANNEL_TAKEN
        } else {
            CHANNEL_LEFT_OUT
        };
        return Some(what.at(at(now)));
    }
    let order = |of: &SetupStand| of.rows.iter().map(|r| r.channel).collect::<Vec<_>>();
    if let Some(channel) = moved(order(was), order(is)) {
        return Some(ROW_MOVED.at(Sight::Channel(channel)));
    }
    recording_said(was, is)
}

/// The end of a channel that keeps less than it did; None where neither does.
fn trimmed_at(was: &RowStand, is: &RowStand) -> Option<i64> {
    let keep = is.keep.as_ref()?;
    let (from, to) = (was.keep.as_ref()).map_or((i64::MIN, i64::MAX), |k| (k.start, k.end));
    let start = (keep.start > from).then_some(keep.start);
    start.or((keep.end < to).then_some(keep.end))
}

/// What the recording that Save makes went through as a whole.
fn recording_said(was: &SetupStand, is: &SetupStand) -> Option<Said> {
    let heads = || was.heads.iter().zip(&is.heads);
    let what = if let Some((a, b)) = heads().find(|(a, b)| a.clock != b.clock) {
        match (&a.clock, &b.clock) {
            (None, _) => RECORDING_HELD,
            (_, None) => RECORDING_LET_GO,
            _ => RECORDING_STRETCHED,
        }
    } else if heads().any(|(a, b)| a.align != b.align) {
        RECORDING_MOVED
    } else if was.save_as != is.save_as {
        RECORDING_RENAMED
    } else if was.rest.title != is.rest.title {
        TITLE_CHANGED
    } else if was.rest.meta != is.rest.meta {
        METADATA_CHANGED
    } else if (&was.rest, &was.rate, &was.taken) != (&is.rest, &is.rate, &is.taken) {
        STORED_OTHERWISE
    } else {
        return None;
    };
    Some(what.said())
}

#[cfg(test)]
mod tests;
