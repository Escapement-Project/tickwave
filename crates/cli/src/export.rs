//! `tickwave export`: a recording, or a window of it, written in another tool's format, which the
//! import crate writes.

use std::io::Write;
use std::ops::ControlFlow;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use escapement_tickwave_import::export_vcd::{self, Error, Written};
use escapement_tickwave_import::input::Input;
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
        Some(other) => bail!("-o ends in .{other}: give --format, or name the file .vcd"),
    }
}

/// Runs `tickwave export`.
pub fn run(mut asked: ExportArgs) -> Result<()> {
    asked.output.take_if(|o| crate::output::is_standard(o));
    let format = format_of(asked.format, asked.output.as_deref())?;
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
    let write = |out: &mut dyn Write| match format {
        Format::Vcd => vcd(&asked, &*input, window.clone(), out),
    };
    let written = match &asked.output {
        Some(o) => crate::output::write_atomically(o, |f| write(f))?,
        None => write(&mut std::io::stdout().lock())?,
    };
    report_skipped(&written.left_out);
    for (from, to) in &written.renamed {
        info!(target: TARGET, "{from:?} is {to:?} in the VCD, whose names can't hold it");
    }
    let (n, unit) = written.timescale;
    if written.error > 0 {
        let (whole, part) = (written.error / 1000, written.error % 1000);
        let error = format!("{whole}.{part:03}");
        info!(
            target: TARGET,
            "times are rounded to {n} {unit}, by {} {unit} at most: no timescale of a VCD holds the \
             recording's ticks",
            error.trim_end_matches('0').trim_end_matches('.')
        );
    }
    if written.hidden > 0 {
        info!(
            target: TARGET,
            "{} in the VCD, as the channel changes again at the same time",
            match written.hidden {
                1 => "1 change isn't".into(),
                n => format!("{n} changes aren't"),
            }
        );
    }
    if let Some(o) = &asked.output {
        info!(
            target: TARGET,
            "{}: {}, {}, timescale {n} {unit}, {}",
            o.display(),
            match written.channels {
                1 => "1 channel".into(),
                n => format!("{n} channels"),
            },
            seconds(written.window.end - written.window.start, h),
            size(std::fs::metadata(o)?.len())
        );
    }
    Ok(())
}

fn vcd(
    asked: &ExportArgs,
    input: &dyn Input,
    window: Option<std::ops::Range<i64>>,
    out: &mut dyn Write,
) -> Result<Written> {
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
    export_vcd::write(input, &asked.channels, window, out, &mut progress).map_err(|e| match e {
        Error::Io(e) => anyhow!(e).context(match &asked.output {
            Some(o) => format!("writing {}", o.display()),
            None => "writing to standard output".into(),
        }),
        e => anyhow!(e).context(asked.recording.display().to_string()),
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
        assert_eq!(of(None, Some("a.sr")), None);
        assert_eq!(of(Some(Format::Vcd), Some("a.sr")), Some(Format::Vcd));
    }
}
