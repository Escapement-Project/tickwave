//! `tickwave trim`: a stretch of a recording as a recording of its own, with its notes and decoders.

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result};
use escapement_tickwave_import::input::map;
use escapement_tickwave_import::merge::{self, trim::trim};
use tracing::info;

use crate::TARGET;
use crate::convert::report_notes;
use crate::input::Data;
use crate::output::write_atomically;
use crate::progress::Bars;
use crate::recording::read_footer;
use crate::sidecar::{found, note, read_sidecar, say_later, sidecar_beside};
use crate::window::{Window, within};
use crate::words::{annotations, channels_of, say_details, seconds, size};

#[derive(clap::Args)]
#[command(group(clap::ArgGroup::new("stretch").args(["window", "at"]).required(true)))]
pub struct TrimArgs {
    /// The recording. It stays as it is.
    recording: PathBuf,
    /// The recording of the stretch to write.
    #[arg(short, long)]
    output: PathBuf,
    #[command(flatten)]
    window: Window,
    /// The sidecar whose notes and decoders to take along, by its hand-written TOML file. Without it,
    /// the one beside the recording, or else the one the recording bundles.
    #[arg(long, value_name = "FILE")]
    sidecar: Option<PathBuf>,
}

pub fn run(args: TrimArgs) -> Result<()> {
    let TrimArgs {
        recording,
        output,
        window,
        sidecar,
    } = args;
    let started = Instant::now();
    let (file, _, footer) = read_footer(&recording)?;
    let beside = sidecar_beside(&recording);
    let reads = [&recording, &beside].into_iter().chain(&sidecar);
    crate::output::check(&output, reads.map(PathBuf::as_path))?;
    let sidecar = sidecar.or_else(|| found(&recording));
    let files = sidecar.as_deref().map(read_sidecar).transpose()?;
    let given = sidecar.as_deref().zip(files.as_ref());
    if let Some((sidecar, files)) = given {
        say_later(sidecar, files);
    }
    let stretch = window.of(&footer.header, |id| {
        note(&recording, &mut Data::File(file), &footer, given, id)
    })?;
    let stretch = within(stretch, footer.header.length);
    let named = |path: &PathBuf| -> String {
        (path.file_stem()).map_or_else(String::new, |s| s.to_string_lossy().into_owned())
    };
    let open = || {
        let bytes = map(&recording);
        let bytes = bytes.map_err(|e| merge::Error::Io(recording.display().to_string(), e))?;
        let mut input = merge::Input::read(bytes, named(&recording))?;
        if let Some(files) = &files {
            input.bundled = Some(files.iter().cloned().collect());
        }
        Ok(input)
    };
    let name = output.file_name().context("no file named to write to")?;
    let name = name.to_string_lossy().into_owned();
    let trimmed = write_atomically(&output, |file| {
        Ok(trim(&open, stretch, &name, &Bars::default(), file)?)
    })?;
    report_notes(&trimmed.notes);
    let (h, was) = (&trimmed.header, &footer.header);
    let along = match (trimmed.kept, trimmed.outside) {
        (0, 0) => String::new(),
        (kept, 0) => format!(", with {}", annotations(kept as u64)),
        (kept, outside) => format!(
            ", with {}, {outside} outside it left out",
            annotations(kept as u64)
        ),
    };
    info!(
        target: TARGET,
        "{}: {}, {} of {}, {}{along}",
        output.display(),
        channels_of(h),
        seconds(h.length, h),
        seconds(was.length, was),
        size(fs::metadata(&output)?.len())
    );
    say_details(&output, h, started);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::tests::cli;
    use crate::verify::verify_file;

    /// Copies of testdata/charts/clock's recording and sidecar in `dir`, the recording's path.
    fn clock(dir: &Path) -> PathBuf {
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/charts");
        for name in ["clock.tickwave", "clock.annotations.toml"] {
            fs::copy(from.join(name), dir.join(name)).unwrap();
        }
        dir.join("clock.tickwave")
    }

    fn trims(args: &[&std::ffi::OsStr]) -> Result<(), String> {
        let args: Vec<_> = ["trim".as_ref()].iter().chain(args).copied().collect();
        cli(&args).map_err(|e| format!("{e:#}"))
    }

    /// `@ID` is a note's stretch, found in the sidecar beside the recording, which comes along; the
    /// recording and that sidecar stay as they were.
    #[test]
    fn a_notes_stretch_is_cut_out_with_the_sidecar_beside_the_recording() {
        let dir = tempfile::tempdir().unwrap();
        let clock = clock(dir.path());
        let was = fs::read(&clock).unwrap();
        let part = dir.path().join("part.tickwave");
        let args = [clock.as_ref(), "--window".as_ref(), "@by-hand".as_ref()];
        trims(&[&args[..], &["-o".as_ref(), part.as_ref()]].concat()).unwrap();
        assert!(fs::read(&clock).unwrap() == was);

        let (_, _, whole) = read_footer(&clock).unwrap();
        let (mut file, _, footer) = read_footer(&part).unwrap();
        assert!(footer.header.length < whole.header.length);
        let (_, files) = crate::record::bundled(&part, &mut file, &footer)
            .unwrap()
            .expect("the sidecar in it");
        let hand = &files[0].1;
        // It starts at 4.001 ms, where the session it lies in does.
        assert!(
            hand.contains("id = \"by-hand\"\nstart = \"0 s\"\n"),
            "{hand}"
        );
        let held = |id: &str| hand.contains(&format!("id = \"{id}\""));
        assert!(held("clocks") && held("session-25") && !held("asked-50"));
        verify_file(&part, std::slice::from_ref(&clock), 64 << 20).unwrap();
    }

    /// It says what stretch it wants, won't write over what it reads, and sends a capture to
    /// `convert`.
    #[test]
    fn what_cant_be_trimmed_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let clock = clock(dir.path());
        let part = dir.path().join("part.tickwave");
        let to: [&std::ffi::OsStr; 2] = ["-o".as_ref(), part.as_ref()];
        let window: [&std::ffi::OsStr; 2] = ["--window".as_ref(), "0..100".as_ref()];
        let no_window = trims(&[&[clock.as_ref()], &to[..]].concat()).unwrap_err();
        assert!(no_window.contains("--window"), "{no_window}");
        let itself = [
            &[clock.as_ref()],
            &window[..],
            &["-o".as_ref(), clock.as_ref()],
        ]
        .concat();
        let itself = trims(&itself).unwrap_err();
        assert!(itself.contains("this command reads that file"), "{itself}");
        let sr = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import/demo-logic.sr");
        let capture = trims(&[&[sr.as_ref()], &window[..], &to[..]].concat()).unwrap_err();
        assert!(capture.contains("Convert it first"), "{capture}");
        assert!(!part.exists());
    }
}
