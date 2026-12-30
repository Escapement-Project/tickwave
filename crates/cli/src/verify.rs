//! `tickwave verify`: a recording held to what it was made from, or on its own to itself.

use std::io::{BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use escapement_tickwave_format::header::{ChannelHeader, ChannelKind, Header};
use escapement_tickwave_format::model::{Recording, Shaping, SourceFormat};
use escapement_tickwave_format::verify::verify_limited;
use escapement_tickwave_import::capture::Capture;
use escapement_tickwave_import::convert::{Pass, Progress, counted, set_units};
use escapement_tickwave_import::input::map;
use escapement_tickwave_import::saleae::{self, SampleRate};
use escapement_tickwave_import::shape::Plan;
use escapement_tickwave_import::{csv, drift, merge};
use tracing::info;

use crate::TARGET;
use crate::convert::{about, capture_file};
use crate::input::read_footer;
use crate::progress::Bars;
use crate::recording::is_recording;
use crate::words::{Origin, describe_drift, number_of, origins};

/// The recording at `path`.
fn recording(path: &Path) -> Result<Recording> {
    let reading = || format!("reading {}", path.display());
    let input = map(path).with_context(reading)?;
    let (_, recording) =
        escapement_tickwave_import::recording::read(input).with_context(reading)?;
    Ok(recording)
}

/// The capture at `against` imported as the source `source` of the recording `h` of `file` says it
/// was: its channels of that source by their source names, under the recording's names and units, and
/// the recording's derived channels over them. A digital channel worked out from another isn't in the
/// capture, so it's `file`'s own.
fn capture(h: &Header, file: &Path, source: usize, against: &Path) -> Result<Recording> {
    let of_source = |c: &ChannelHeader| c.source as usize == source;
    let wanted: Vec<(String, String)> = h
        .channels
        .iter()
        .filter(|c| of_source(c) && c.shaping.levels.is_none())
        .map(|c| (c.source_name.clone(), c.name.clone()))
        .collect();
    let stated = &h.sources[source];
    let (capture, rate) = match &stated.format {
        SourceFormat::SaleaeBinary1 => (Capture::Saleae(saleae::export_files(against)?), None),
        // A version 0 export's digital files don't record the rate the recording was made at.
        SourceFormat::SaleaeBinary0 => (
            Capture::Saleae(saleae::export_files(against)?),
            Some(
                SampleRate::of_timebase(stated.timebase)
                    .context("the source's timebase is not a whole number of hertz")?,
            ),
        ),
        SourceFormat::SigrokSr => {
            let (name, input) = capture_file(against)?;
            (Capture::Sigrok { name, input }, None)
        }
        SourceFormat::Vcd => {
            let (name, input) = capture_file(against)?;
            (Capture::Vcd { name, input }, None)
        }
        SourceFormat::Other(name) if name == csv::FORMAT => {
            let (name, input) = capture_file(against)?;
            (Capture::Csv { name, input }, None)
        }
        SourceFormat::Other(name) => bail!(
            "{}: verifying against {name} sources is not supported; give its .tickwave",
            against.display()
        ),
    };
    let recording = (capture.read(&wanted, rate, &Bars::default())).map_err(about(against))?;
    let units: Vec<(String, String)> = h
        .channels
        .iter()
        .filter(|c| of_source(c))
        .filter_map(|c| match &c.data {
            ChannelKind::Analog { unit, .. } => Some((c.name.clone(), unit.clone())),
            ChannelKind::Digital { .. } | ChannelKind::Other { .. } => None,
        })
        .collect();
    let mut recording = set_units(recording, &units)?;
    recording.derived = (h.derived.iter())
        .filter(|d| (d.operands.iter()).all(|o| wanted.iter().any(|(_, name)| name == o)))
        .map(|d| d.declared())
        .collect();
    if worked_out(h, source).next().is_some() {
        let own = self::recording(file)?.channels;
        let of_source = (h.channels.iter().zip(own)).filter(|(c, _)| of_source(c));
        for (at, (c, mut channel)) in of_source.enumerate() {
            if let Some(levels) = &c.shaping.levels {
                channel.source = 0;
                channel.shaping = Shaping::default().with_levels(Some(levels.clone()));
                recording.channels.insert(at, channel);
            }
        }
    }
    Ok(recording)
}

/// The digital channels of the source `source` that say what they were worked out from, and that.
fn worked_out(h: &Header, source: usize) -> impl Iterator<Item = (&str, &str)> {
    (h.channels.iter())
        .filter(move |c| c.source as usize == source)
        .filter_map(|c| Some((&*c.name, &*c.shaping.levels.as_ref()?.of)))
}

pub fn verify_file(file: &Path, against: &[PathBuf], max: usize) -> Result<()> {
    let (mut opened, _, head) = read_footer(file)?;
    let h = &head.header;
    let one_capture = h.sources.len() == 1 && against.len() == 1 && !is_recording(&against[0]);
    let mut came_from = origins(h);
    // The channels that no capture holds.
    let mut apart = Vec::new();
    let source = if against.is_empty() {
        // The recording as its index places its blocks, against its records read in order.
        recording(file)?
    } else if one_capture {
        // A conversion: its moves and cuts from the header, its origin among them.
        let source = capture(h, file, 0, &against[0])?;
        apart.extend(worked_out(h, 0));
        let mut plan = Plan::of_header(&source, h)
            .context("the recording's moves and cuts do not fit its source")?;
        if plan.cuts_edges() {
            plan.count(capture(h, file, 0, &against[0])?);
        }
        plan.apply(source)
    } else {
        let mut recordings = Vec::with_capacity(against.len());
        let mut at = 0;
        for path in against {
            let recording = if is_recording(path) {
                self::recording(path)?
            } else {
                if at >= h.sources.len() {
                    bail!(
                        "{}: the recording has {}, and the recordings before cover them",
                        path.display(),
                        number_of(h.sources.len() as u64, "source", "sources")
                    );
                }
                apart.extend(worked_out(h, at));
                capture(h, file, at, path)?
            };
            let from = at;
            at += recording.sources.len();
            recordings.push(recording);
            // The check below holds each recording to the sources it's given for.
            for origin in came_from.iter_mut().take(at).skip(from) {
                *origin = Origin {
                    name: path.display().to_string(),
                    input: Some(recordings.len()),
                };
            }
        }
        merge::expected(h, recordings).context("the recording does not follow from its inputs")?
    };
    let bars = Bars::default();
    opened.seek(SeekFrom::Start(0))?;
    verify_limited(
        BufReader::with_capacity(1 << 20, opened),
        counted(source, &bars, Pass::Verify),
        max,
    )
    .context("the recording does not match its source")?;
    bars.end(Pass::Verify);
    if against.is_empty() {
        info!(
            target: TARGET,
            "{}: checks on its own: its records, blocks, overview and content id",
            file.display()
        );
    } else {
        let names: Vec<String> = against.iter().map(|p| p.display().to_string()).collect();
        info!(target: TARGET, "{}: matches {}", file.display(), names.join(", "));
        for (name, of) in apart {
            info!(target: TARGET, "{name} is worked out from {of}: it wasn't held to the capture");
        }
    }
    let (h, drifts) = drift::of_file(map(file)?)?;
    for d in &drifts {
        info!(target: TARGET, "{}", describe_drift(&h, d, &came_from));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use clap::Parser;

    use super::*;
    use crate::{Cli, execute};

    /// A Saleae export whose files record two rates, 25 MS/s analog beside 1 GHz digital, as
    /// version 1 and as version 0, where the digital edges, 8 ns apart, put the inferred rate at
    /// 125 MHz. The analog file begins 16 ns after the digital one, or 10.0005 ns before it,
    /// which moves tick 0 back. Each verifies against its export: a version 0 one at the rate it
    /// was made at.
    #[test]
    fn an_export_of_two_rates_verifies_against_its_export() {
        let root = tempfile::tempdir().unwrap();
        // Each with the time of its tick 0: 11 ticks of 1 ns, or 2 of 8 ns, back.
        for (version, analog_begin, timebase, begin) in [
            (1i32, 16e-9f64, 1_000_000_000, 0.0),
            (0, 16e-9, 125_000_000, 0.0),
            (1, -10.0005e-9, 1_000_000_000, -11e-9),
            (0, -10.0005e-9, 125_000_000, -16e-9),
        ] {
            let case = format!("v{version} from {analog_begin:e} s");
            let dir = root.path().join(&case);
            fs::create_dir(&dir).unwrap();
            let preamble = |kind: i32| {
                let mut b = b"<SALEAE>".to_vec();
                b.extend(version.to_le_bytes());
                b.extend(kind.to_le_bytes());
                if version == 1 {
                    b.extend(1i64.to_le_bytes());
                }
                b
            };
            let mut digital = preamble(0);
            digital.extend(0u32.to_le_bytes());
            if version == 1 {
                digital.extend(1e9f64.to_le_bytes());
            }
            let edges = [8u32, 16, 24, 56, 4_000];
            // Its begin, its end and its count.
            digital.extend(0f64.to_le_bytes());
            digital.extend(10e-6f64.to_le_bytes());
            digital.extend((edges.len() as u64).to_le_bytes());
            for k in edges {
                digital.extend((f64::from(k) * 1e-9).to_le_bytes());
            }
            fs::write(dir.join("digital_0.bin"), digital).unwrap();
            let mut analog = preamble(1);
            analog.extend(analog_begin.to_le_bytes());
            if version == 1 {
                analog.extend(0f64.to_le_bytes());
                analog.extend(25e6f64.to_le_bytes());
            } else {
                analog.extend(25_000_000u64.to_le_bytes());
            }
            analog.extend(1u64.to_le_bytes());
            analog.extend(300u64.to_le_bytes());
            for i in 0..300u16 {
                analog.extend((f32::from(i) * 0.5).to_le_bytes());
            }
            fs::write(dir.join("analog_0.bin"), analog).unwrap();
            let output = root.path().join(format!("{case}.tickwave"));
            let cli = Cli::try_parse_from([
                "tickwave".as_ref(),
                "convert".as_ref(),
                "saleae".as_ref(),
                dir.as_os_str(),
                "-o".as_ref(),
                output.as_os_str(),
                "--channel".as_ref(),
                "digital_0=D".as_ref(),
                "--channel".as_ref(),
                "analog_0=A".as_ref(),
            ])
            .unwrap();
            execute(cli.command, 64 << 20).unwrap();
            let (_, _, head) = read_footer(&output).unwrap();
            assert_eq!(head.header.timebase.num(), timebase, "{case}");
            assert_eq!(head.header.sources[0].begin_s, Some(begin), "{case}");
            verify_file(&output, std::slice::from_ref(&dir), 64 << 20)
                .unwrap_or_else(|e| panic!("{case}: {e:#}"));
        }
    }
}
