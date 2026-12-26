//! `tickwave export`: a recording, or a window of it, written in another tool's format, which the
//! import crate writes.

use std::io::{IsTerminal, Write};
use std::ops::{ControlFlow, Range};
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use escapement_tickwave_import::export_sr;
use escapement_tickwave_import::export_vcd::{self, Error};
use escapement_tickwave_import::input::Input;
use escapement_tickwave_import::saleae::SampleRate;
use escapement_tickwave_import::sigrok::Skipped;
use indicatif::ProgressStyle;
use tracing::{info, info_span};
use tracing_indicatif::span_ext::IndicatifSpanExt;

use crate::convert::report_skipped;
use crate::words::{seconds, size};
use crate::{ExportArgs, TARGET};

/// What an export writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Format {
    Vcd,
    /// A sigrok session file.
    Sr,
}

/// The format to write: as asked, else `output`'s extension, else VCD.
fn format_of(asked: Option<Format>, output: Option<&Path>) -> Result<Format> {
    if let Some(f) = asked {
        return Ok(f);
    }
    let ext = output
        .and_then(|o| o.extension())
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext.as_deref() {
        None | Some("vcd") => Ok(Format::Vcd),
        Some("sr") => Ok(Format::Sr),
        Some(other) => bail!("-o ends in .{other}: give --format, or name the file .vcd or .sr"),
    }
}

/// What was written, in a format's own words.
struct Wrote {
    left_out: Vec<Skipped>,
    /// What the format couldn't hold, a line each.
    lost: Vec<String>,
    channels: usize,
    window: Range<i64>,
    /// How it counts time.
    times: String,
}

/// Runs `tickwave export`.
pub fn run(mut asked: ExportArgs) -> Result<()> {
    asked.output.take_if(|o| crate::output::is_standard(o));
    let format = format_of(asked.format, asked.output.as_deref())?;
    if asked.rate.is_some() && format == Format::Vcd {
        bail!("--rate is a session file's: a VCD keeps the recording's own times");
    }
    if asked.output.is_none() && format == Format::Sr && std::io::stdout().is_terminal() {
        bail!(
            "standard output is a terminal, and a session file isn't text. Give -o a file's name"
        );
    }
    let path = &asked.recording;
    if let Some(output) = &asked.output {
        crate::output::check_or_standard(output, [path.as_path()])?;
    }
    let (file, _, footer) = crate::input::open(path)?;
    let h = &footer.header;
    let window = (asked.window.as_ref())
        .map(|w| crate::render::window_of(w, h))
        .transpose()?;
    let input = (file.input(path)).with_context(|| format!("reading {}", path.display()))?;
    let write = |out: &mut dyn Write| export(&asked, format, &*input, window.clone(), out);
    let wrote = match &asked.output {
        Some(o) => crate::output::write_atomically(o, |f| write(f))?,
        None => write(&mut std::io::stdout().lock())?,
    };
    report_skipped(&wrote.left_out);
    for line in &wrote.lost {
        info!(target: TARGET, "{line}");
    }
    if let Some(o) = &asked.output {
        info!(
            target: TARGET,
            "{}: {}, {}, {}, {}",
            o.display(),
            match wrote.channels {
                1 => "1 channel".into(),
                n => format!("{n} channels"),
            },
            seconds(wrote.window.end - wrote.window.start, h),
            wrote.times,
            size(std::fs::metadata(o)?.len())
        );
    }
    Ok(())
}

fn export(
    asked: &ExportArgs,
    format: Format,
    input: &dyn Input,
    window: Option<Range<i64>>,
    out: &mut dyn Write,
) -> Result<Wrote> {
    let span = info_span!("export");
    span.pb_set_style(
        &ProgressStyle::with_template("{span_name} {wide_bar} {percent}% {eta}")
            .expect("a fixed template"),
    );
    let span = span.entered();
    let mut progress = |done: i64, total: i64| {
        span.pb_set_length(total as u64);
        span.pb_set_position(done as u64);
        ControlFlow::Continue(())
    };
    let channels = &asked.channels;
    let wrote = match format {
        Format::Vcd => {
            export_vcd::write(input, channels, window, out, &mut progress).map(Wrote::from)
        }
        Format::Sr => export_sr::write(input, channels, window, asked.rate, out, &mut progress)
            .map(Wrote::from),
    };
    wrote.map_err(|e| match e {
        Error::Io(e) => anyhow!(e).context(match &asked.output {
            Some(o) => format!("writing {}", o.display()),
            None => "writing to standard output".into(),
        }),
        Error::TooLarge { rate, bytes, fits } if asked.rate.is_none() => {
            let ((n, prefix), (fits, k)) = (scaled(rate), scaled(fits));
            anyhow!(
                "{}: it takes {n} {prefix}Hz to have a sample at every edge, and that is {} of \
                 samples. Give a lower --rate, such as {fits}{k}",
                asked.recording.display(),
                size(u64::try_from(bytes).unwrap_or(u64::MAX))
            )
        }
        e => anyhow!(e).context(asked.recording.display().to_string()),
    })
}

impl From<export_vcd::Written> for Wrote {
    fn from(written: export_vcd::Written) -> Self {
        let (n, unit) = written.timescale;
        let mut lost: Vec<String> = (written.renamed.iter())
            .map(|(from, to)| format!("{from:?} is {to:?} in the VCD, whose names can't hold it"))
            .collect();
        if written.error > 0 {
            lost.push(format!(
                "times are rounded to {n} {unit}, by {} {unit} at most: no timescale of a VCD \
                 holds the recording's ticks",
                thousandths(written.error)
            ));
        }
        if written.hidden > 0 {
            lost.push(format!(
                "{} in the VCD, as the channel changes again at the same time",
                match written.hidden {
                    1 => "1 change isn't".into(),
                    n => format!("{n} changes aren't"),
                }
            ));
        }
        Self {
            left_out: written.left_out,
            lost,
            channels: written.channels,
            window: written.window,
            times: format!("timescale {n} {unit}"),
        }
    }
}

impl From<export_sr::Written> for Wrote {
    fn from(written: export_sr::Written) -> Self {
        let mut lost = Vec::new();
        if written.unknown > 0 {
            lost.push(format!(
                "samples were lost or not recorded in {}: a digital channel holds the level \
                 before, or else the one after, and an analog one is NaN",
                counted(written.unknown, "place")
            ));
        }
        if written.late {
            lost.push(format!(
                "a change between two samples shows at the later one, up to {} late",
                period(written.rate)
            ));
        }
        for (n, what) in [(written.pulses, "pulse"), (written.values, "analog value")] {
            if n > 0 {
                let n = counted(n, what);
                lost.push(format!("between two samples, and so left out: {n}"));
            }
        }
        if written.rounded > 0 {
            let n = counted(written.rounded, "analog value");
            lost.push(format!("rounded to a session file's 32-bit floats: {n}"));
        }
        let (n, prefix) = scaled(written.rate);
        Self {
            left_out: written.left_out,
            lost,
            channels: written.channels,
            window: written.window,
            times: format!("{} at {n} {prefix}Hz", counted(written.samples, "sample")),
        }
    }
}

fn counted(n: u64, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// `n` thousandths as a decimal.
fn thousandths(n: u64) -> String {
    let decimal = format!("{}.{:03}", n / 1000, n % 1000);
    decimal.trim_end_matches('0').trim_end_matches('.').into()
}

/// A rate as `--rate` takes it, in two parts: `12.5` and `M`.
fn scaled(rate: SampleRate) -> (String, &'static str) {
    let hz = rate.hz();
    let (places, prefix) = match hz {
        1_000_000_000.. => (9, "G"),
        1_000_000.. => (6, "M"),
        1_000.. => (3, "k"),
        _ => return (hz.to_string(), ""),
    };
    let unit = 10u64.pow(places as u32);
    let decimal = format!("{}.{:0places$}", hz / unit, hz % unit);
    let decimal = decimal.trim_end_matches('0').trim_end_matches('.');
    (decimal.into(), prefix)
}

/// The time between two samples, to a thousandth of its unit and no less than it is.
fn period(rate: SampleRate) -> String {
    let units = [
        ("s", 1),
        ("ms", 1_000),
        ("us", 1_000_000),
        ("ns", 1_000_000_000),
    ];
    let ps = ("ps", 1_000_000_000_000);
    let (unit, a_second) = (units.into_iter())
        .find(|(_, n)| *n >= rate.hz())
        .unwrap_or(ps);
    format!(
        "{} {unit}",
        thousandths((a_second * 1000).div_ceil(rate.hz()))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_format_is_asked_else_the_outputs_extension_else_vcd() {
        let of = |asked, output: Option<&str>| format_of(asked, output.map(Path::new)).ok();
        assert_eq!(of(None, None), Some(Format::Vcd));
        assert_eq!(of(None, Some("a.VCD")), Some(Format::Vcd));
        assert_eq!(of(None, Some("a")), Some(Format::Vcd));
        assert_eq!(of(None, Some("a.sr")), Some(Format::Sr));
        assert_eq!(of(None, Some("a.csv")), None);
        assert_eq!(of(Some(Format::Vcd), Some("a.sr")), Some(Format::Vcd));
    }

    #[test]
    fn a_rate_and_its_period_are_said_in_their_own_units() {
        for (hz, rate, unit, every) in [
            (1, "1", "", "1 s"),
            (999, "999", "", "1.002 ms"),
            (31_500, "31.5", "k", "31.747 us"),
            (50_000_000, "50", "M", "20 ns"),
            (96_000_000, "96", "M", "10.417 ns"),
            (1_000_000_007, "1.000000007", "G", "1000 ps"),
            (2_000_000_000, "2", "G", "500 ps"),
        ] {
            let of = SampleRate::new(hz).unwrap();
            assert_eq!(scaled(of), (rate.to_owned(), unit));
            assert_eq!(format!("{rate}{unit}").parse(), Ok(of));
            assert_eq!(period(of), every);
        }
    }
}
