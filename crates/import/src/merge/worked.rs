//! A recording written again with channels worked out from its own added, or some of those taken
//! out. What it stores, its axis and its sidecar stay as they are, but for a digital channel worked
//! out, which it stores after the others. Its content id covers the channels worked out, so it's a
//! new one, which the sidecar then names.

use std::collections::HashSet;

use escapement_tickwave_format::annotations::{self, Included};
use escapement_tickwave_format::encode::Options;
use escapement_tickwave_format::header::{ChannelHeader, Derived, Header};
use escapement_tickwave_format::model::Recording;

use super::trim::{Output, Sidecar, bundle};
use super::{Error, Input, InputMap, copying, encoded, halt};
use crate::convert::{Progress, stoppable};
use crate::derive::{self, Derive};
use crate::thresholds::Crossed;

/// What to change of the channels worked out from a recording's own.
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub add: Vec<Derive>,
    /// Those to take out, by name: of those the recording stores, only a digital one that says what
    /// it was worked out from.
    pub remove: Vec<String>,
    /// Only the channels that those added are worked out from come along, and no sidecar: a small
    /// recording, for a picture of what they come to.
    pub alone: bool,
}

/// Writes the recording `input` holds into `out`, which is empty, with `change` made. `name` is what
/// the file is to be called. It's refused before anything is written where a channel can't be worked
/// out, or the sidecar names one taken out. As in `merge`, `progress` may stop it, and `out` then
/// holds nothing to keep.
pub fn worked<F: Output>(
    mut input: Input,
    change: &Change,
    name: &str,
    progress: &dyn Progress,
    out: &mut F,
) -> Result<Header, Error> {
    let out_of = taken_out(&mut input, change)?;
    let stop = progress.stop();
    // The recording once more, without what is taken out.
    let again = || {
        let mut recording = input.check.recording()?;
        let stays = |name: &String| !change.remove.contains(name);
        recording.channels.retain(|c| stays(&c.name));
        recording.derived.retain(|d| stays(&d.name));
        Ok::<_, Error>(stoppable(recording, &stop))
    };
    let digital = Crossed::of(&again, &change.add)?;
    let added = derive::of_recording(&again()?, &change.add)?;
    if change.alone {
        input.bundled = None;
        input.recording.derived.clear();
    }
    let taken: Vec<usize> = match change.alone {
        true => operands(&input.header, &added, &digital),
        false => (0..input.recording.channels.len())
            .filter(|c| !out_of.contains(c))
            .collect(),
    };
    let mut copied = Vec::new();
    for (to, &c) in taken.iter().enumerate() {
        // A damaged block is refused as itself, before anything is written.
        input.check.channel_until(c, || halt(&stop))?;
        let channel = &input.recording.channels[c];
        let copy = copying(
            &input,
            c,
            InputMap::SAME,
            &channel.shaping,
            input.recording.length,
        );
        copied.extend(copy.map(|copy| (to, copy)));
    }
    let stem = name.strip_suffix(".tickwave").unwrap_or(name);
    let mut options = Options::default();
    let level = options.level;
    options.title = input.header.title.clone();
    options.meta = input.header.meta.clone();
    options.analog = taken.iter().map(|&c| input.codings[c]).collect();
    let sidecar = Sidecar::whole(&input)?;
    let mut recording = input.recording;
    // A source read for a merge has the recording's title and meta, which stay the recording's here.
    for (source, own) in recording.sources.iter_mut().zip(input.header.sources) {
        (source.title, source.meta) = (own.title, own.meta);
    }
    let mut at = 0..;
    (recording.channels).retain(|_| at.next().is_some_and(|c| taken.contains(&c)));
    recording.derived.extend(added);
    for c in &mut recording.channels {
        // One added under the same name isn't what it was worked out from.
        (c.shaping.levels).take_if(|levels| change.remove.contains(&levels.of));
    }
    for d in &digital {
        recording.channels.push(d.channel(again()?));
    }
    without_lost(&mut recording);
    let header = encoded(recording, copied, options, progress, out)?;
    if let Some(sidecar) = sidecar {
        let files = sidecar.files(name, stem, header.content_id);
        bundle(out, files, level, progress)?;
    }
    Ok(header)
}

/// Leaves out what a digital channel of `recording` says it was worked out from where that isn't in
/// it.
fn without_lost(recording: &mut Recording) {
    let names = (recording.channels.iter().map(|c| &c.name))
        .chain(recording.derived.iter().map(|d| &d.name));
    let has: HashSet<String> = names.cloned().collect();
    for c in &mut recording.channels {
        c.shaping.levels.take_if(|levels| !has.contains(&levels.of));
    }
}

/// The channels that `added` and `digital` are worked out from, with the least of the others that a
/// recording on the same axis holds: one of each source, and one that starts where it does.
fn operands(header: &Header, added: &[Derived], digital: &[Crossed]) -> Vec<usize> {
    let needed = |name: &String| {
        added.iter().any(|d| d.operands.contains(name)) || digital.iter().any(|d| d.reads(name))
    };
    let all = 0..header.channels.len();
    let mut taken = Vec::from_iter(all.clone().filter(|&c| needed(&header.channels[c].name)));
    let mut with = |of: &dyn Fn(usize) -> bool| {
        if !taken.iter().any(|&c| of(c)) {
            let its = all.clone().filter(|&c| of(c));
            taken.extend(its.min_by_key(|&c| header.channels[c].blocks));
        }
    };
    for source in 0..header.sources.len() {
        with(&|c| header.channels[c].source as usize == source);
    }
    with(&|c| {
        let start = header.mapping(c).zip(header.start(c));
        start.and_then(|(map, start)| map.axis(start)) == Some(0)
    });
    taken.sort_unstable();
    taken
}

/// Takes the channels that `change` removes out of those worked out from `input`'s own. Gives those of
/// them that it stores, which are left out as it's written.
fn taken_out(input: &mut Input, change: &Change) -> Result<Vec<usize>, Error> {
    let names = &change.remove;
    let mut stored = Vec::new();
    if names.is_empty() {
        return Ok(stored);
    }
    let before = problems(input, &input.header);
    let mut header = input.header.clone();
    for name in names {
        let worked = |c: &ChannelHeader| c.name == *name && c.shaping.levels.is_some();
        if let Some(c) = input.header.channels.iter().position(worked) {
            stored.push(c);
            // The sidecar may go on naming one that is made again.
            let again = |d: &Derive| d.is_digital() && d.name == *name;
            if !change.add.iter().any(again) {
                header.channels.retain(|c| c.name != *name);
            }
            continue;
        }
        let derived = &mut input.recording.derived;
        let Some(at) = derived.iter().position(|d| d.name == *name) else {
            return Err(Error::NotWorkedOut(name.clone()));
        };
        derived.remove(at);
        header.derived.retain(|d| d.name != *name);
    }
    let mut new = problems(input, &header);
    input.header.derived = header.derived;
    new.retain(|why| !before.contains(why));
    match new.is_empty() {
        true => Ok(stored),
        false => Err(Error::StillNamed {
            names: names.join(" and "),
            why: new.join("; "),
        }),
    }
}

/// What is wrong with `input`'s sidecar beside a recording of `header`.
fn problems(input: &Input, header: &Header) -> Vec<String> {
    let Some(files) = &input.bundled else {
        return Vec::new();
    };
    let Ok(named) = annotations::hand_written(files.keys().map(String::as_str)) else {
        return Vec::new();
    };
    let included: Vec<Included<'_>> = (files.iter())
        .filter(|(name, _)| *name != named)
        .map(|(name, text)| Included { name, text })
        .collect();
    annotations::resolve(&files[named], &included, header, None)
        .err()
        .unwrap_or_default()
}
