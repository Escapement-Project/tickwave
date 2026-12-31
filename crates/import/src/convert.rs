//! A conversion's passes, which the CLI and the browser share, so both write the same bytes from
//! the same source: exact analog codes, then the encoding. `tickwave verify` checks a recording
//! against its source.

use std::collections::BTreeMap;
use std::io::{Seek, SeekFrom, Write};
use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use escapement_tickwave_format::encode::{EncodeError, Options, encode_to};
use escapement_tickwave_format::header::{AnalogCoding, Header};
use escapement_tickwave_format::model::{Channel, ChannelData, Recording, Samples, Wrap};
use escapement_tickwave_format::record::MAX_CHANNELS;

use crate::derive::{self, Derive};
use crate::shape::{self, Plan};
use crate::thresholds::Crossed;
use crate::{codes, csv, saleae, sigrok, vcd};

pub use crate::shape::{Keep, KeepAll};

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error(transparent)]
    Saleae(#[from] saleae::Error),
    #[error(transparent)]
    Sigrok(#[from] sigrok::Error),
    #[error(transparent)]
    Vcd(#[from] vcd::Error),
    #[error(transparent)]
    Csv(#[from] csv::Error),
    #[error("no channel {name:?}; the source has {has:?}")]
    NoChannel { name: String, has: Vec<String> },
    #[error("the source has no channel to convert")]
    NoChannels,
    #[error("{0} channels, and a recording holds at most {MAX_CHANNELS}: name the ones to convert")]
    TooManyChannels(usize),
    #[error("a unit for {0:?}: no channel by that name")]
    UnitNoChannel(String),
    #[error("a unit for {0}: it is digital")]
    UnitOnDigital(String),
    #[error("encoding: {0}")]
    Encode(#[from] EncodeError),
    #[error(transparent)]
    Shape(#[from] shape::Error),
    #[error(transparent)]
    Derive(#[from] derive::Error),
    /// The progress's stop flag was set (`Progress::stop`).
    #[error("the conversion was stopped")]
    Stopped,
}

impl Error {
    /// Whether a channel that was asked for isn't in the source.
    pub fn no_channel(&self) -> bool {
        match self {
            Self::NoChannel { .. }
            | Self::UnitNoChannel(_)
            | Self::Shape(shape::Error::NoChannel { .. }) => true,
            Self::Derive(e) => e.no_channel,
            _ => false,
        }
    }
}

/// What a conversion is asked for, beyond the source and its channels.
#[derive(Clone, Debug)]
pub struct Settings {
    pub title: Option<String>,
    /// Free metadata, such as `firmware = verge`.
    pub meta: BTreeMap<String, String>,
    /// The zstd level.
    pub level: i32,
    /// The decoded size each block aims for, in KiB.
    pub block_kib: u32,
    /// Analog channels' units, by channel name, where the source does not state one.
    pub units: Vec<(String, String)>,
    /// Channels to move, by name, each by a time in the source's time (ANNOTATIONS.md, "Times"):
    /// a whole tick count, or a decimal with a unit. Positive moves the channel later.
    pub offsets: Vec<(String, String)>,
    /// Channels to keep only part of, by name.
    pub keeps: Vec<Keep>,
    /// The part to keep of every channel `keeps` leaves out.
    pub keep_all: KeepAll,
    /// The source's own time the keeps' times count from, in seconds: the `begin_s` of another
    /// conversion of the capture, on whose axis they were chosen. None counts them from this
    /// conversion's tick 0, which lies later in a Saleae export where a channel left out began
    /// first.
    pub keeps_begin_s: Option<f64>,
    /// Channels to add, worked out from the capture's.
    pub derived: Vec<Derive>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            title: None,
            meta: BTreeMap::new(),
            level: 19,
            block_kib: 1024,
            units: Vec::new(),
            offsets: Vec::new(),
            keeps: Vec::new(),
            keep_all: KeepAll::default(),
            keeps_begin_s: None,
            derived: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Pass<'a> {
    /// Reading a Saleae export's edges to check them, once, before the passes below.
    Check,
    /// Looking for one analog channel's exact codes.
    Codes(&'a str),
    Encode,
    /// Putting its sidecar in a recording written, which can't say how far it is: over 0 items.
    Bundle,
    /// Checking a recording against its source, as `tickwave verify` does. A conversion and a
    /// merge don't check what they write.
    Verify,
}

/// Called with each run of items a pass has taken.
pub type Step = Arc<dyn Fn(u64) + Send + Sync>;

/// Where a conversion reports how far it has got.
pub trait Progress {
    /// A pass starts over `total` items.
    fn start(&self, pass: Pass<'_>, total: u64) -> Step;
    /// The pass has taken its last item.
    fn end(&self, pass: Pass<'_>) {
        let _ = pass;
    }
    /// A flag that stops the conversion once set: each pass, the check of a Saleae export's
    /// edges and the count of a digital channel's edges end at their next run of items, and
    /// `convert` and `check_saleae` return `Error::Stopped`, and `merge::merge` its own. None,
    /// the default, never stops.
    fn stop(&self) -> Option<Arc<AtomicBool>> {
        None
    }
}

pub(crate) fn stopped(stop: &Option<Arc<AtomicBool>>) -> bool {
    stop.as_ref().is_some_and(|s| s.load(Ordering::Relaxed))
}

/// `Error::Stopped` once `stop` is set.
fn halt(stop: &Option<Arc<AtomicBool>>) -> Result<(), Error> {
    if stopped(stop) {
        Err(Error::Stopped)
    } else {
        Ok(())
    }
}

/// Each analog channel's name, and the bits of its exact codes where it has some. One the source
/// gives 64-bit floats for isn't in it.
pub type Found = Vec<(String, Option<u8>)>;

pub struct Converted {
    /// The recording's header, as the writer finished it.
    pub header: Header,
    pub codes: Found,
}

/// Keeps the channels named in `wanted`, in its order, renamed; all of them when it is empty.
pub fn select(recording: Recording, wanted: &[(String, String)]) -> Result<Recording, Error> {
    if wanted.is_empty() {
        return Ok(recording);
    }
    let mut channels: Vec<Option<Channel>> = recording.channels.into_iter().map(Some).collect();
    let mut out = Vec::with_capacity(wanted.len());
    for (from, to) in wanted {
        let found = channels
            .iter_mut()
            .find(|c| c.as_ref().is_some_and(|c| c.name == *from))
            .and_then(Option::take);
        let Some(mut channel) = found else {
            return Err(Error::NoChannel {
                name: from.clone(),
                has: channels.iter().flatten().map(|c| c.name.clone()).collect(),
            });
        };
        channel.name = to.clone();
        out.push(channel);
    }
    Ok(Recording {
        channels: out,
        ..recording
    })
}

/// Sets analog channels' units, by channel name.
pub fn set_units(mut recording: Recording, units: &[(String, String)]) -> Result<Recording, Error> {
    for (name, unit) in units {
        let channel = recording
            .channels
            .iter_mut()
            .find(|c| c.name == *name)
            .ok_or_else(|| Error::UnitNoChannel(name.clone()))?;
        let ChannelData::Analog(a) = &mut channel.data else {
            return Err(Error::UnitOnDigital(name.clone()));
        };
        a.unit = unit.clone();
    }
    Ok(recording)
}

/// Items taken between two reports.
const STEP: u64 = 1 << 16;

/// Items reported to `step` a run of `STEP` at a time; once `stop` is set, they end with the run.
struct Counted<I> {
    items: I,
    taken: u64,
    step: Step,
    stop: Option<Arc<AtomicBool>>,
    ended: bool,
}

impl<I> Counted<I> {
    fn new(items: I, step: Step, stop: Option<Arc<AtomicBool>>) -> Self {
        Self {
            items,
            taken: 0,
            step,
            stop,
            ended: false,
        }
    }
}

impl<I: Iterator> Iterator for Counted<I> {
    type Item = I::Item;

    fn next(&mut self) -> Option<I::Item> {
        if self.ended {
            return None;
        }
        let item = self.items.next()?;
        self.taken += 1;
        if self.taken.is_multiple_of(STEP) {
            (self.step)(STEP);
            self.ended = stopped(&self.stop);
        }
        Some(item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let (least, most) = self.items.size_hint();
        match self.stop {
            None => (least, most),
            Some(_) => (0, most),
        }
    }
}

/// `recording` with each channel's items ending at the end of a run once `stop` is set, for a read
/// that reports no progress.
pub(crate) fn stoppable(recording: Recording, stop: &Option<Arc<AtomicBool>>) -> Recording {
    match stop {
        None => recording,
        Some(_) => counted_by(recording, Arc::new(|_| {}), stop.clone()),
    }
}

/// Wraps every channel's iterator so `progress` hears of the items taken, after starting `pass`
/// with their total. Where `progress` gives a stop flag, each iterator ends with its run of items
/// once the flag is set.
pub fn counted(recording: Recording, progress: &dyn Progress, pass: Pass<'_>) -> Recording {
    let step = progress.start(pass, total(&recording));
    counted_by(recording, step, progress.stop())
}

/// The items `counted` reports a pass over.
pub(crate) fn total(recording: &Recording) -> u64 {
    recording
        .channels
        .iter()
        .map(|c| match &c.data {
            // The count the encoder holds the channel to: a channel's edges, read from a recording,
            // may give no size hint.
            ChannelData::Digital(d) => d.count,
            ChannelData::Analog(a) => a.count,
        })
        .sum()
}

/// `counted`, its pass started: `step` hears of the items taken, and `stop` ends them.
pub(crate) fn counted_by(
    recording: Recording,
    step: Step,
    stop: Option<Arc<AtomicBool>>,
) -> Recording {
    /// Counts each sample as it is taken.
    struct Count(Step, Option<Arc<AtomicBool>>);
    impl Wrap for Count {
        fn wrap<T: Send + 'static>(
            self,
            samples: Box<dyn Iterator<Item = T> + Send>,
        ) -> Box<dyn Iterator<Item = T> + Send> {
            Box::new(Counted::new(samples, self.0, self.1))
        }
    }
    let channels = recording
        .channels
        .into_iter()
        .map(|mut c| {
            c.data = match c.data {
                ChannelData::Digital(mut d) => {
                    let (step, stop) = (Arc::clone(&step), stop.clone());
                    d.edges = Box::new(Counted::new(d.edges, step, stop));
                    ChannelData::Digital(d)
                }
                ChannelData::Analog(mut a) => {
                    a.samples = a.samples.map(Count(Arc::clone(&step), stop.clone()));
                    ChannelData::Analog(a)
                }
            };
            c
        })
        .collect();
    Recording {
        channels,
        ..recording
    }
}

/// Checks a Saleae export's edges, reporting them to `progress` as `Pass::Check`, so that every
/// pass of a conversion can then take a recording from it without checking again.
pub fn check_saleae(
    headers: saleae::Headers,
    progress: &dyn Progress,
) -> Result<saleae::Export, Error> {
    let stop = progress.stop();
    let step = progress.start(Pass::Check, headers.edges());
    let checked = headers.check_until(&mut |n| {
        step(n);
        if stopped(&stop) {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })?;
    halt(&stop)?;
    let Some(export) = checked else {
        return Err(Error::Stopped);
    };
    progress.end(Pass::Check);
    Ok(export)
}

/// Finds exact integer codes for each analog channel of the whole capture, so a cut's step is still
/// the instrument's: None for a digital one, or where the values have none.
fn recover_codes(
    recording: Recording,
    progress: &dyn Progress,
) -> (Vec<Option<AnalogCoding>>, Found) {
    let mut found = Vec::new();
    let codings = recording
        .channels
        .into_iter()
        .map(|c| match c.data {
            ChannelData::Digital(_) => None,
            ChannelData::Analog(a) => {
                let name = c.name.clone();
                // Codes store f32 values only. A source that gives codes already has its own, and
                // 64-bit floats are stored as they are.
                if !matches!(a.samples, Samples::F32(_)) {
                    if let Some(coding) = a.samples.int_coding() {
                        found.push((name, Some(coding.bits)));
                    }
                    return None;
                }
                let one = Recording {
                    timebase: recording.timebase,
                    length: recording.length,
                    channels: vec![Channel {
                        data: ChannelData::Analog(a),
                        ..c
                    }],
                    derived: Vec::new(),
                    sources: recording.sources.clone(),
                };
                let pass = Pass::Codes(&name);
                let ChannelData::Analog(a) = counted(one, progress, pass).channels.remove(0).data
                else {
                    unreachable!("the channel was built analog")
                };
                let Samples::F32(samples) = a.samples else {
                    unreachable!("only f32 samples look for codes")
                };
                let codes = codes::recover_codes(samples);
                progress.end(pass);
                found.push((name.clone(), codes.as_ref().map(|k| k.bits)));
                codes.map(|k| k.coding())
            }
        })
        .collect();
    (codings, found)
}

/// Converts what `open` reads into `out`, from its start, moved and cut as `settings` asks.
/// `open` is called once for each pass, to find analog codes and to encode, and once more before
/// them where a cut digital channel's edges need counting. Each digital channel worked out from an
/// analog one takes a call to count its edges, and one more in each of those. Once `progress`'s
/// stop flag is set it returns `Error::Stopped`, and `out` then holds nothing to keep.
pub fn convert<F: Write + Seek>(
    open: &dyn Fn() -> Result<Recording, Error>,
    settings: &Settings,
    progress: &dyn Progress,
    out: &mut F,
) -> Result<Converted, Error> {
    let stop = progress.stop();
    let open = || set_units(open()?, &settings.units);
    let again = || Ok::<_, Error>(stoppable(open()?, &stop));
    let digital = Crossed::of(&again, &settings.derived)?;
    halt(&stop)?;
    let open = || {
        let mut recording = open()?;
        for d in &digital {
            recording.channels.push(d.channel(again()?));
        }
        Ok::<_, Error>(recording)
    };
    // One goes with its channel, unless it's given a move of its own.
    let mut offsets = settings.offsets.clone();
    for d in &digital {
        let of = |channel: &str| offsets.iter().find(|(name, _)| name == channel);
        if let (None, Some((_, by))) = (of(&d.name), of(&d.from)) {
            offsets.push((d.name.clone(), by.clone()));
        }
    }
    // The first pass's recording resolves the moves and cuts, before any pass reads an item.
    let whole = open()?;
    match whole.channels.len() {
        0 => return Err(Error::NoChannels),
        n if n > MAX_CHANNELS => return Err(Error::TooManyChannels(n)),
        _ => {}
    }
    let mut plan = Plan::new(
        &whole,
        &offsets,
        &settings.keeps,
        &settings.keep_all,
        settings.keeps_begin_s,
    )?;
    // A cut digital channel's edges kept are counted before any pass writes its declaration.
    if plan.cuts_edges() {
        plan.count(stoppable(open()?, &stop));
        halt(&stop)?;
    }
    // Over the channels as moved and cut, before a pass that would fail partway.
    let derived = match settings.derived.as_slice() {
        [] => Vec::new(),
        asked => derive::of_recording(&plan.apply(stoppable(open()?, &stop)), asked)?,
    };
    halt(&stop)?;
    let (analog, codes) = recover_codes(whole, progress);
    halt(&stop)?;
    let options = {
        let mut o = Options::default();
        o.level = settings.level;
        o.block_bytes = settings.block_kib as usize * 1024;
        o.title = settings.title.clone();
        o.meta = settings.meta.clone();
        o.converter = Some(format!(
            "tickwave {} (zstd {}, blocks of {} KiB)",
            env!("CARGO_PKG_VERSION"),
            settings.level,
            settings.block_kib
        ));
        o.analog = analog;
        o
    };
    out.seek(SeekFrom::Start(0)).map_err(EncodeError::Io)?;
    let mut shaped = plan.apply(open()?);
    shaped.derived.extend(derived);
    let finished = encode_to(
        counted(shaped, progress, Pass::Encode),
        &options,
        std::io::BufWriter::with_capacity(1 << 20, &mut *out),
    );
    // Items a stop ended short make the encoder's error: the stop is the cause.
    halt(&stop)?;
    let finished = finished?;
    progress.end(Pass::Encode);
    Ok(Converted {
        header: finished.header,
        codes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Items a stop can end short promise none at least: a consumer that reserves by the least
    /// would hold room for items that never come.
    #[test]
    fn items_a_stop_can_end_promise_none_at_least() {
        let quiet: Step = Arc::new(|_| {});
        let whole = Counted::new(0..10, Arc::clone(&quiet), None);
        assert_eq!(whole.size_hint(), (10, Some(10)));
        let stoppable = Counted::new(0..10, quiet, Some(Arc::new(AtomicBool::new(false))));
        assert_eq!(stoppable.size_hint(), (0, Some(10)));
    }
}
