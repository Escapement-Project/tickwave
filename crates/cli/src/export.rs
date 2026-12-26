//! `tickwave export`: a recording, or a window of it, written in another tool's format, which the
//! import crate writes.

use std::io::{IsTerminal, Write};
use std::ops::{ControlFlow, Range};
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use escapement_tickwave_import::export_sr;
use escapement_tickwave_import::export_vcd::{self, Error, Wrote};
use escapement_tickwave_import::input::Input;
use indicatif::ProgressStyle;
use tracing::{info, info_span};
use tracing_indicatif::span_ext::IndicatifSpanExt;

use crate::convert::report_skipped;
use crate::question::{ALL_IT_HAS, past};
use crate::window::within;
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
    let window = asked.window.of(path, &file, &footer)?;
    let input = (file.input(path)).with_context(|| format!("reading {}", path.display()))?;
    let has = within(window.clone(), h.length);
    if past(window.clone(), &has).is_some() {
        info!(
            target: TARGET,
            "from {} to {}, {ALL_IT_HAS}",
            seconds(has.start, h),
            seconds(has.end, h)
        );
    }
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
        e => match e.too_large("--rate").filter(|_| asked.rate.is_none()) {
            Some((why, _)) => anyhow!("{}: {why}", asked.recording.display()),
            None => anyhow!(e).context(asked.recording.display().to_string()),
        },
    })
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
}
