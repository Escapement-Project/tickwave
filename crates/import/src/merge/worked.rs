//! A recording written again with channels worked out from its own added, or some of those taken
//! out. What it stores, its axis and its sidecar stay as they are. Its content id covers the
//! channels worked out, so it's a new one, which the sidecar then names.

use escapement_tickwave_format::annotations::{self, Included};
use escapement_tickwave_format::encode::Options;
use escapement_tickwave_format::header::{Derived, Header};

use super::trim::{Output, Sidecar, bundle};
use super::{Error, Input, InputMap, copying, encoded, halt};
use crate::convert::Progress;
use crate::derive::{self, Derive};

/// What to change of the channels worked out from a recording's own.
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub add: Vec<Derive>,
    /// Those to take out, by name.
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
    taken_out(&mut input, &change.remove)?;
    let added = derive::of_recording(&input.recording, &change.add)?;
    if change.alone {
        input.bundled = None;
        input.recording.derived.clear();
    }
    let taken: Vec<usize> = match change.alone {
        true => operands(&input.header, &added),
        false => (0..input.recording.channels.len()).collect(),
    };
    let stop = progress.stop();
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
    let header = encoded(recording, copied, options, progress, out)?;
    if let Some(sidecar) = sidecar {
        let files = sidecar.files(name, stem, header.content_id);
        bundle(out, files, level)?;
    }
    Ok(header)
}

/// The channels that `added` are worked out from, with the least of the others that a recording on
/// the same axis holds: one of each source, and one that starts where it does.
fn operands(header: &Header, added: &[Derived]) -> Vec<usize> {
    let needed = |name: &String| added.iter().any(|d| d.operands.contains(name));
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

/// Takes the channels `names` out of those worked out from `input`'s own.
fn taken_out(input: &mut Input, names: &[String]) -> Result<(), Error> {
    if names.is_empty() {
        return Ok(());
    }
    let before = problems(input);
    for name in names {
        let derived = &mut input.recording.derived;
        let Some(at) = derived.iter().position(|d| d.name == *name) else {
            return Err(Error::NotWorkedOut(name.clone()));
        };
        derived.remove(at);
        input.header.derived.retain(|d| d.name != *name);
    }
    let mut new = problems(input);
    new.retain(|why| !before.contains(why));
    match new.is_empty() {
        true => Ok(()),
        false => Err(Error::StillNamed {
            names: names.join(" and "),
            why: new.join("; "),
        }),
    }
}

/// What is wrong with `input`'s sidecar.
fn problems(input: &Input) -> Vec<String> {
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
    annotations::resolve(&files[named], &included, &input.header, None)
        .err()
        .unwrap_or_default()
}
