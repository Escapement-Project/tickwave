//! A capture's files: the channels it offers to convert, and its conversion, as `tickwave convert`
//! and the Open page give them. testdata/import/described.json and converted.json hold this module,
//! the CLI and convert-wasm to the same answers.

use std::io::{Seek, Write};
use std::sync::Arc;

use escapement_tickwave_format::model::{ChannelData, Recording};

use crate::convert::{self, Converted, Progress, Settings, select};
use crate::input::{Input, read_all};
use crate::saleae::{self, SampleRate};
use crate::sigrok::{self, Skipped};
use crate::vcd;

/// A capture to convert.
#[non_exhaustive]
pub enum Capture {
    /// A Saleae Logic 2 binary export: its `.bin` files, each with the path its errors show.
    Saleae(Vec<saleae::ExportFile>),
    /// A sigrok session, with its file's name, which goes into the recording's source.
    Sigrok { name: String, input: Arc<dyn Input> },
    /// A VCD file, with its name, which goes into the recording's source.
    Vcd { name: String, input: Arc<dyn Input> },
}

/// What a capture offers to convert.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Described {
    pub channels: Vec<Offered>,
    /// The files and signals the reader left out, and why.
    pub skipped: Vec<Skipped>,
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

impl Capture {
    /// The channels it offers. A Saleae export's are its files' stems, numbers in order
    /// (`analog_10` after `analog_9`): a file whose name doesn't end in `.bin` isn't listed, and
    /// one that isn't Saleae's is left out with why. A sigrok or VCD file's are as its reader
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
                Described {
                    channels,
                    skipped,
                    rate_missing,
                }
            }
            Self::Sigrok { name, input } => {
                let import = sigrok::read_bytes(read_all(&**input), name)?;
                Described {
                    channels: offered(&import.recording),
                    skipped: import.skipped,
                    rate_missing: false,
                }
            }
            Self::Vcd { name, input } => {
                let bytes = read_all(&**input);
                let import = vcd::read_from(&bytes[..], name)?;
                Described {
                    channels: offered(&import.recording),
                    skipped: import.skipped,
                    rate_missing: false,
                }
            }
        })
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
        match self {
            Self::Saleae(files) => {
                let headers = saleae::Headers::read(files.clone(), channels, rate)?;
                let export = convert::check_saleae(headers, progress)?;
                convert::convert(&|| Ok(export.recording()), settings, progress, out)
            }
            Self::Sigrok { name, input } => {
                let bytes: Arc<[u8]> = read_all(&**input).into();
                let open = || {
                    let import = sigrok::read_bytes(Arc::clone(&bytes), name)?;
                    select(import.recording, channels)
                };
                convert::convert(&open, settings, progress, out)
            }
            Self::Vcd { name, input } => {
                let bytes = read_all(&**input);
                let open = || select(vcd::read_from(&bytes[..], name)?.recording, channels);
                convert::convert(&open, settings, progress, out)
            }
        }
    }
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
