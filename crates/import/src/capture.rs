//! A capture's files: the channels it offers to convert, and its conversion, as `tickwave convert`
//! and the Open page give them. testdata/import/described.json and converted.json hold this module,
//! the CLI and convert-wasm to the same answers.

use std::collections::HashSet;
use std::io::{Seek, Write};
use std::path::Path;
use std::sync::Arc;

use escapement_tickwave_format::model::{ChannelData, Recording};

use crate::convert::{self, Converted, Progress, Settings, select};
use crate::csv;
use crate::input::{self, Input, Open, in_order};
use crate::merge::Note;
use crate::saleae::{self, SampleRate};
use crate::sigrok::{self, Skipped};
use crate::{vcd, zipped};

/// A capture to convert.
#[non_exhaustive]
pub enum Capture {
    /// A Saleae Logic 2 binary export: its `.bin` files, each with the path its errors show.
    Saleae(Vec<saleae::ExportFile>),
    /// A sigrok session, with its file's name, which goes into the recording's source.
    Sigrok { name: String, input: Arc<dyn Input> },
    /// A VCD file, with its name, which goes into the recording's source.
    Vcd { name: String, input: Arc<dyn Input> },
    /// A CSV file with a column of times, with its name, which goes into the recording's source.
    Csv { name: String, input: Arc<dyn Input> },
}

/// Why what is at a path is no capture to convert, as a sentence that follows its name.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum NotCapture {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("this folder holds no Saleae binary export: none of its files is a channel's .bin")]
    Folder,
    #[error("this is one channel of a Saleae export: give the folder it is in")]
    OneChannel,
    #[error("this zip holds no sigrok session: unzip it, and give what was in it")]
    Zip,
    #[error(
        "this is Logic 2's own file, which only Logic 2 reads. Open it there, click Options at the \
         bottom right, then Export Raw Data, choose the binary format, and give the folder it writes"
    )]
    Logic2,
    #[error(
        "this is a DSView capture, which only DSView reads. Open it there, choose File, then \
         Export, and give the .csv or .vcd file it writes. If someone sent it to you, ask them for \
         that file"
    )]
    DsView,
    #[error(
        "this is no recording, and no capture tickwave converts: those are a sigrok session \
         (.sr), a VCD file, a CSV table (.csv) and the folder of a Saleae Logic 2 binary export"
    )]
    Unknown,
}

/// The most of a file read to tell what it is.
const HEAD: u64 = 4 << 10;

/// What a capture offers to convert.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Described {
    pub channels: Vec<Offered>,
    /// The files and signals the reader left out, and why.
    pub skipped: Vec<Skipped>,
    /// What else to say of every channel. `Capture::notes` gives what to say of some.
    pub notes: Vec<Note>,
    /// A digital file records no sample rate, as a Saleae export's of version 0 don't: `convert`
    /// infers it from the edges where none is given.
    pub rate_missing: bool,
}

/// A channel a capture offers.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Offered {
    /// The source's own name: a Saleae file's stem, a sigrok probe, a VCD scope path.
    pub name: String,
    pub analog: bool,
    /// Edges or samples, where the source states them before it is read.
    pub count: Option<u64>,
    /// The unit the source gives an analog channel.
    pub unit: Option<String>,
}

/// A capture as it is described, for a conversion that comes next.
pub struct Opened<'a> {
    pub described: Described,
    capture: &'a Capture,
    /// None where the conversion reads the file itself.
    every: Option<Box<Every<'static>>>,
}

/// Every channel, afresh each time, as `convert::convert` takes them.
type Every<'a> = dyn Fn() -> Result<Recording, convert::Error> + 'a;

impl Opened<'_> {
    /// Every channel under its own name, as `convert::convert` takes them. With some dropped, the
    /// others stay on the axis of the whole capture: read by themselves, they may start and end
    /// elsewhere.
    pub fn every(&self, progress: &dyn Progress) -> Result<Box<Every<'_>>, convert::Error> {
        match (&self.every, self.capture) {
            (Some(every), _) => Ok(Box::new(every)),
            (None, Capture::Saleae(files)) => {
                export(files, &self.described.as_named(), None, progress)
            }
            (None, capture) => capture.opener(&[], None, progress),
        }
    }

    /// `Capture::convert`.
    pub fn convert<F: Write + Seek>(
        &self,
        channels: &[(String, String)],
        rate: Option<SampleRate>,
        settings: &Settings,
        progress: &dyn Progress,
        out: &mut F,
    ) -> Result<Converted, convert::Error> {
        match &self.every {
            Some(every) if channels.is_empty() => {
                convert::convert(&**every, settings, progress, out)
            }
            _ => (self.capture).convert(channels, rate, settings, progress, out),
        }
    }
}

impl Described {
    fn of_session(session: &sigrok::Session) -> Self {
        Self {
            channels: offered(&session.recording()),
            skipped: session.skipped().to_vec(),
            notes: Vec::new(),
            rate_missing: false,
        }
    }

    fn of_dump(dump: &vcd::Dump) -> Self {
        let channels = (dump.channels())
            .map(|(name, count)| Offered {
                name: name.to_owned(),
                analog: false,
                count: Some(count),
                unit: None,
            })
            .collect();
        Self {
            channels,
            skipped: dump.skipped().to_vec(),
            notes: Vec::new(),
            rate_missing: false,
        }
    }

    fn of_sheet(sheet: &csv::Sheet) -> Self {
        Self {
            channels: offered(&sheet.recording()),
            skipped: sheet.skipped().to_vec(),
            notes: sheet.ended().map(ends_early).collect(),
            rate_missing: false,
        }
    }

    /// Every channel under its own name, as `Capture::convert` takes them.
    pub fn as_named(&self) -> Vec<(String, String)> {
        (self.channels.iter())
            .map(|c| (c.name.clone(), c.name.clone()))
            .collect()
    }
}

impl Capture {
    /// What it is, in words.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Saleae(_) => "a Saleae export",
            Self::Sigrok { .. } => "a sigrok session",
            Self::Vcd { .. } => "a VCD file",
            Self::Csv { .. } => "a CSV table",
        }
    }

    /// The capture at `path`, told by what is there and not by its name: a folder with a Saleae
    /// export's files, a sigrok session or a VCD file. A CSV table alone is known by its name, as its
    /// text could be anything's, and so are DSView's and Logic 2's own, which are refused.
    pub fn at(path: &Path) -> Result<Self, NotCapture> {
        Self::at_by(path, &input::map)
    }

    /// `at`, with each file opened by `open`, for a program that can't have a mapped file cut short
    /// under it.
    pub fn at_by(path: &Path, open: &Open) -> Result<Self, NotCapture> {
        if std::fs::metadata(path)?.is_dir() {
            let files = saleae::export_files_by(path, open).map_err(|e| match e {
                saleae::Error::Io { source, .. } => source,
                e => std::io::Error::other(e),
            })?;
            return match files.iter().any(|(_, f)| saleae::is_export(&**f)) {
                true => Ok(Self::Saleae(files)),
                false => Err(NotCapture::Folder),
            };
        }
        let named = |end| (path.extension()).is_some_and(|e| e.eq_ignore_ascii_case(end));
        if named("dsl") {
            return Err(NotCapture::DsView);
        }
        if named("sal") {
            return Err(NotCapture::Logic2);
        }
        let input = open(path)?;
        let name = (path.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut head = vec![0; input.size().min(HEAD) as usize];
        input.read_at(0, &mut head);
        let text = head.trim_ascii_start();
        if saleae::is_export(&*input) {
            Err(NotCapture::OneChannel)
        } else if head.starts_with(b"PK") {
            match zipped::directory(&*input) {
                Ok(zip) if sigrok::is_session(&zip) => Ok(Self::Sigrok { name, input }),
                _ => Err(NotCapture::Zip),
            }
        } else if text.starts_with(b"$") && text.get(1).is_some_and(u8::is_ascii_alphabetic) {
            Ok(Self::Vcd { name, input })
        } else if named("csv") {
            Ok(Self::Csv { name, input })
        } else {
            Err(NotCapture::Unknown)
        }
    }

    /// The channels it offers. A Saleae export's are its files' stems, numbers in order
    /// (`analog_10` after `analog_9`): a file whose name doesn't end in `.bin` isn't listed, and
    /// one that isn't Saleae's is left out with why. A sigrok, VCD or CSV file's are as its reader
    /// takes them, with what it leaves out.
    pub fn describe(&self) -> Result<Described, convert::Error> {
        Ok(match self {
            Self::Saleae(files) => {
                let mut channels = Vec::new();
                let mut skipped = Vec::new();
                let mut rate_missing = false;
                for (path, input) in files {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let Some(stem) = name.strip_suffix(".bin") else {
                        continue;
                    };
                    match saleae::file_info(path.clone(), Arc::clone(input)) {
                        Ok(info) => {
                            rate_missing |= info.rate.is_none();
                            channels.push(Offered {
                                name: stem.to_owned(),
                                analog: info.analog,
                                count: Some(info.count),
                                unit: info.analog.then(|| "V".to_owned()),
                            });
                        }
                        Err(e) => skipped.push(Skipped {
                            reason: e.to_string(),
                            name,
                        }),
                    }
                }
                channels.sort_by_cached_key(|c| natural(&c.name));
                let mut described = Described {
                    channels,
                    skipped,
                    notes: Vec::new(),
                    rate_missing,
                };
                described.notes = self.notes(&described, &[]);
                described
            }
            Self::Sigrok { name, input } => {
                Described::of_session(&sigrok::Session::read(Arc::clone(input), name)?)
            }
            Self::Vcd { name, input } => {
                let take = vcd::Take::Counts;
                Described::of_dump(&vcd::Dump::read(in_order(&**input), name, take)?)
            }
            Self::Csv { name, input } => {
                Described::of_sheet(&csv::Sheet::read(&**input, name, None)?)
            }
        })
    }

    /// `describe` for a caller that converts it next. Where that takes `all` its channels, the file
    /// isn't read again; where it names some, it is, so that the others are never held.
    pub fn open(&self, all: bool) -> Result<Opened<'_>, convert::Error> {
        let (described, every): (_, Option<Box<Every<'static>>>) = match self {
            _ if !all => (self.describe()?, None),
            Self::Saleae(_) => (self.describe()?, None),
            Self::Sigrok { name, input } => {
                let session = sigrok::Session::read(Arc::clone(input), name)?;
                let described = Described::of_session(&session);
                (described, Some(Box::new(move || Ok(session.recording()))))
            }
            Self::Vcd { name, input } => {
                let dump = vcd::Dump::read(in_order(&**input), name, vcd::Take::Every)?;
                let described = Described::of_dump(&dump);
                (described, Some(Box::new(move || Ok(dump.recording()))))
            }
            Self::Csv { name, input } => {
                let sheet = csv::Sheet::read(&**input, name, None)?;
                let described = Described::of_sheet(&sheet);
                (described, Some(Box::new(move || Ok(sheet.recording()))))
            }
        };
        Ok(Opened {
            described,
            capture: self,
            every,
        })
    }

    /// What a conversion of `channels` should say of them, or of every channel for none: that a
    /// Saleae export's digital files start at different times, or that a CSV file's channel ends
    /// before its table does. `described` is what `describe` gave.
    pub fn notes(&self, described: &Described, channels: &[(String, String)]) -> Vec<Note> {
        let taken =
            |name: &str| channels.is_empty() || channels.iter().any(|(from, _)| from == name);
        let Self::Saleae(files) = self else {
            let of_taken = |note: &&Note| match note {
                Note::EndsEarly { channel, .. } => taken(channel),
                _ => true,
            };
            return described.notes.iter().filter(of_taken).cloned().collect();
        };
        let mut starts: Vec<(String, f64)> = (files.iter())
            .filter_map(|(path, input)| {
                let name = path.file_name()?.to_string_lossy().into_owned();
                let stem = name.strip_suffix(".bin")?;
                if !taken(stem) {
                    return None;
                }
                let info = saleae::file_info(path.clone(), Arc::clone(input)).ok()?;
                (!info.analog).then_some((name, info.begin))
            })
            .collect();
        starts.sort_by_cached_key(|(name, _)| natural(name));
        // Of several at one time, the first by name.
        let first = starts.iter().min_by(|a, b| a.1.total_cmp(&b.1));
        let later = starts.iter().rev().max_by(|a, b| a.1.total_cmp(&b.1));
        match (first, later) {
            (Some((first, from)), Some((later, to))) if to > from => vec![Note::StartsApart {
                first: first.clone(),
                later: later.clone(),
                by: lasting(to - from),
            }],
            _ => Vec::new(),
        }
    }

    /// Converts it into `out` as `tickwave convert` does, with the same defaults and checks, so
    /// the same capture and settings give the same bytes. `channels` are `[source name, name]`,
    /// in the order to store them: a Saleae export needs one at least, and for the others none
    /// takes every channel under its own name. `rate` is a Saleae export's rate as given; a sigrok
    /// or VCD file states its own.
    pub fn convert<F: Write + Seek>(
        &self,
        channels: &[(String, String)],
        rate: Option<SampleRate>,
        settings: &Settings,
        progress: &dyn Progress,
        out: &mut F,
    ) -> Result<Converted, convert::Error> {
        let open = self.opener(channels, rate, progress)?;
        convert::convert(&open, settings, progress, out)
    }

    /// Its channels `channels` as `convert` reads them, a Saleae export's edges checked first and
    /// reported to `progress` as `Pass::Check`. `channels` and `rate` are as `convert` takes them.
    /// `tickwave verify` holds a recording to what this gives.
    pub fn read(
        &self,
        channels: &[(String, String)],
        rate: Option<SampleRate>,
        progress: &dyn Progress,
    ) -> Result<Recording, convert::Error> {
        self.opener(channels, rate, progress)?()
    }

    /// What reads its channels afresh for each of a conversion's passes. A Saleae export's edges
    /// are checked once, before it is returned.
    fn opener<'a>(
        &'a self,
        channels: &'a [(String, String)],
        rate: Option<SampleRate>,
        progress: &dyn Progress,
    ) -> Result<Box<Every<'a>>, convert::Error> {
        Ok(match self {
            Self::Saleae(files) => export(files, channels, rate, progress)?,
            Self::Sigrok { name, input } => {
                let session = sigrok::Session::read(Arc::clone(input), name)?;
                Box::new(move || select(session.recording(), channels))
            }
            Self::Vcd { name, input } => {
                let wanted = channels.iter().map(|(from, _)| from.as_str()).collect();
                let take = match channels {
                    [] => vcd::Take::Every,
                    _ => vcd::Take::Named(&wanted),
                };
                let dump = vcd::Dump::read(in_order(&**input), name, take)?;
                self.has(channels, dump.channels().map(|(name, _)| name))?;
                Box::new(move || select(dump.recording(), channels))
            }
            Self::Csv { name, input } => {
                let wanted = channels.iter().map(|(from, _)| from.as_str()).collect();
                let wanted = (!channels.is_empty()).then_some(&wanted);
                let sheet = csv::Sheet::read(&**input, name, wanted)?;
                self.has(
                    channels,
                    sheet.recording().channels.iter().map(|c| &*c.name),
                )?;
                Box::new(move || select(sheet.recording(), channels))
            }
        })
    }

    /// Refuses the first of `channels` that isn't in `read`, what its reader took of them, and says
    /// what it has: a reader asked for some by name knows of no other.
    fn has<'a>(
        &self,
        channels: &[(String, String)],
        read: impl Iterator<Item = &'a str>,
    ) -> Result<(), convert::Error> {
        let read: HashSet<&str> = read.collect();
        match channels.iter().find(|(name, _)| !read.contains(&**name)) {
            None => Ok(()),
            Some((name, _)) => Err(convert::Error::NoChannel {
                name: name.clone(),
                has: (self.describe()?.channels.into_iter())
                    .map(|c| c.name)
                    .collect(),
            }),
        }
    }
}

/// `Capture::opener` for a Saleae export's `files`.
fn export(
    files: &[saleae::ExportFile],
    channels: &[(String, String)],
    rate: Option<SampleRate>,
    progress: &dyn Progress,
) -> Result<Box<Every<'static>>, convert::Error> {
    let headers = saleae::Headers::read(files.to_vec(), channels, rate)?;
    let export = convert::check_saleae(headers, progress)?;
    Ok(Box::new(move || Ok(export.recording())))
}

/// The note for a channel of `csv::Sheet::ended`.
fn ends_early((channel, at): (&str, f64)) -> Note {
    Note::EndsEarly {
        channel: channel.to_owned(),
        at: lasting(at),
    }
}

/// `seconds`, to a thousandth of the unit it reads best in.
fn lasting(seconds: f64) -> String {
    if seconds == 0.0 {
        return "0 s".to_owned();
    }
    let (scale, unit) = match seconds {
        s if s >= 1.0 => (1.0, "s"),
        s if s >= 1e-3 => (1e3, "ms"),
        s if s >= 1e-6 => (1e6, "µs"),
        _ => (1e9, "ns"),
    };
    format!("{:.3} {unit}", seconds * scale)
}

fn offered(recording: &Recording) -> Vec<Offered> {
    (recording.channels.iter())
        .map(|c| match &c.data {
            ChannelData::Digital(d) => Offered {
                name: c.name.clone(),
                analog: false,
                count: d.edges.size_hint().1.map(|n| n as u64),
                unit: None,
            },
            ChannelData::Analog(a) => Offered {
                name: c.name.clone(),
                analog: true,
                count: Some(a.count),
                unit: Some(a.unit.clone()),
            },
        })
        .collect()
}

/// A name's runs of digits as numbers, so `digital_10` sorts after `digital_9`.
fn natural(name: &str) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut digits = String::new();
    for ch in name.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else {
            if !digits.is_empty() {
                out.push((
                    std::mem::take(&mut text),
                    digits.parse().unwrap_or(u64::MAX),
                ));
                digits.clear();
            }
            text.push(ch);
        }
    }
    out.push((text, digits.parse().unwrap_or(0)));
    out
}
