//! `tickwave convert`: a capture written as a recording, moved, cut and named as its flags say.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context as _, Result, anyhow};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_format::model::RateOrigin;
use escapement_tickwave_import::capture::Capture;
use escapement_tickwave_import::convert::{self, Converted, Settings};
use escapement_tickwave_import::input::{Input, map};
use escapement_tickwave_import::merge::Note;
use escapement_tickwave_import::saleae::{self, SampleRate};
use escapement_tickwave_import::sigrok::Skipped;
use tracing::{debug, info, warn};

use crate::output::{check, write_atomically};
use crate::progress::Bars;
use crate::words::{channels_of, say_details, seconds, size};
use crate::{Common, Source, TARGET};

/// Converts the capture `from` names, and opens the recording where it says to.
pub fn run(from: Source) -> Result<()> {
    match from {
        Source::Saleae {
            dir,
            output,
            channels,
            rate,
            common,
            and_open,
        } => {
            let viewer = and_open.viewer()?;
            let files = saleae::export_files(&dir)?;
            check(&output, files.iter().map(|(path, _)| path.as_path()))?;
            let capture = Capture::Saleae(files);
            convert(&capture, &channels, rate, &output, &common)?;
            report_notes(&capture.notes(&capture.describe()?, &channels));
            and_open.serve(viewer, &output)
        }
        Source::Sigrok {
            file,
            output,
            channels,
            common,
            and_open,
        } => {
            let viewer = and_open.viewer()?;
            check(&output, [file.as_path()])?;
            let (name, input) = capture_file(&file)?;
            let capture = Capture::Sigrok { name, input };
            let opened = (capture.open(channels.is_empty())).map_err(about(&file))?;
            report_skipped(&opened.described.skipped);
            convert_by(&output, &common, |settings, bars, out| {
                opened.convert(&channels, None, settings, bars, out)
            })?;
            and_open.serve(viewer, &output)
        }
        Source::Vcd {
            file,
            output,
            channels,
            common,
            and_open,
        } => {
            let viewer = and_open.viewer()?;
            check(&output, [file.as_path()])?;
            let (name, input) = capture_file(&file)?;
            let capture = Capture::Vcd { name, input };
            let opened = (capture.open(channels.is_empty())).map_err(about(&file))?;
            report_skipped(&opened.described.skipped);
            convert_by(&output, &common, |settings, bars, out| {
                opened.convert(&channels, None, settings, bars, out)
            })?;
            and_open.serve(viewer, &output)
        }
        Source::Csv {
            file,
            output,
            channels,
            common,
            and_open,
        } => {
            let viewer = and_open.viewer()?;
            check(&output, [file.as_path()])?;
            let (name, input) = capture_file(&file)?;
            let capture = Capture::Csv { name, input };
            let opened = (capture.open(channels.is_empty())).map_err(about(&file))?;
            report_skipped(&opened.described.skipped);
            convert_by(&output, &common, |settings, bars, out| {
                opened.convert(&channels, None, settings, bars, out)
            })?;
            report_notes(&capture.notes(&opened.described, &channels));
            and_open.serve(viewer, &output)
        }
    }
}

pub fn report_skipped(skipped: &[Skipped]) {
    for s in skipped {
        warn!(target: TARGET, "{s}");
    }
}

pub fn report_notes(notes: &[Note]) {
    for note in notes {
        if note.warns() {
            warn!(target: TARGET, "{note}");
        } else {
            info!(target: TARGET, "{note}");
        }
    }
}

/// Says the sample rate a conversion inferred, where the source records none.
pub fn report_rate(header: &Header) {
    if header.sources[0].rate == Some(RateOrigin::Inferred) {
        info!(
            target: TARGET,
            "sample rate {} Hz, inferred from the edges",
            header.timebase.num()
        );
    }
}

impl Common {
    fn settings(&self) -> Result<Settings> {
        let (keeps, keep_all) = crate::keeps(&self.keeps)?;
        Ok(Settings {
            title: self.title.clone(),
            meta: self.meta.iter().cloned().collect(),
            level: self.level,
            block_kib: self.block_kib,
            units: self.units.clone(),
            offsets: self.offsets.clone(),
            keeps,
            keep_all,
            keeps_begin_s: None,
            derived: [
                &self.sensors,
                &self.powers,
                &self.differences,
                &self.digitals,
            ]
            .into_iter()
            .flatten()
            .cloned()
            .collect(),
        })
    }
}

/// The sigrok session, VCD or CSV file at `path`: its name, which goes into the recording's source,
/// and its bytes.
pub fn capture_file(path: &Path) -> Result<(String, Arc<dyn Input>)> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let input = map(path).with_context(|| format!("reading {}", path.display()))?;
    Ok((name, input))
}

/// Puts the name of `file` before what is wrong in it, where it's a sigrok session, a VCD file or a
/// CSV table, whose readers aren't told its path.
pub fn about(file: &Path) -> impl Fn(convert::Error) -> anyhow::Error {
    move |e| match e {
        convert::Error::Sigrok(_) | convert::Error::Vcd(_) | convert::Error::Csv(_) => {
            anyhow!("{}: {e}", file.display())
        }
        e => e.into(),
    }
}

/// Converts `channels` of `capture` and writes them to `output`. `rate` is a Saleae export's, as
/// given.
pub fn convert(
    capture: &Capture,
    channels: &[(String, String)],
    rate: Option<SampleRate>,
    output: &Path,
    common: &Common,
) -> Result<()> {
    convert_by(output, common, |settings, bars, out| {
        capture.convert(channels, rate, settings, bars, out)
    })
}

/// Writes what `converted` converts, with the settings `common` gives, to `output`.
fn convert_by(
    output: &Path,
    common: &Common,
    convert: impl FnOnce(&Settings, &Bars, &mut fs::File) -> Result<Converted, convert::Error>,
) -> Result<()> {
    let started = Instant::now();
    let settings = common.settings()?;
    let converted = write_atomically(output, |file| {
        let converted = convert(&settings, &Bars::default(), file);
        converted.map_err(|e| match e {
            convert::Error::Saleae(saleae::Error::NoRate(_)) => anyhow!("{e}, with --rate"),
            e => e.into(),
        })
    })?;
    report_rate(&converted.header);
    for (name, bits) in &converted.codes {
        match bits {
            Some(bits) => debug!(target: TARGET, "{name}: {bits}-bit codes"),
            None => debug!(target: TARGET, "{name}: no exact codes, stored as f32"),
        }
    }
    let h = &converted.header;
    info!(
        target: TARGET,
        "{}: {}, {}, {}",
        output.display(),
        channels_of(h),
        seconds(h.length, h),
        size(fs::metadata(output)?.len())
    );
    say_details(output, h, started);
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;

    use clap::Parser;

    use super::*;
    use crate::input::read_footer;
    use crate::tests::rewritten;
    use crate::verify::verify_file;
    use crate::{Cli, Command};

    /// The sigrok session at `path`, as `tickwave convert sigrok` takes it.
    pub(crate) fn sigrok_at(path: &Path) -> Capture {
        let (name, input) = capture_file(path).unwrap();
        Capture::Sigrok { name, input }
    }

    /// The VCD file at `path`, as `tickwave convert vcd` takes it.
    pub(crate) fn vcd_at(path: &Path) -> Capture {
        let (name, input) = capture_file(path).unwrap();
        Capture::Vcd { name, input }
    }

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from([&["tickwave", "convert"], args].concat())
    }

    pub(crate) fn common(args: &[&str]) -> Common {
        match parse(args)
            .unwrap_or_else(|e| panic!("{args:?}: {e}"))
            .command
        {
            Command::Convert {
                from:
                    Source::Saleae { common, .. }
                    | Source::Sigrok { common, .. }
                    | Source::Vcd { common, .. }
                    | Source::Csv { common, .. },
            } => common,
            _ => unreachable!("a convert command"),
        }
    }

    const SHAPING: [&str; 12] = [
        "--offset",
        "CLK=-40ns",
        "--offset",
        "D=12",
        "--keep",
        "CLK=1.2ms..",
        "--keep",
        "D=..2ms",
        "--keep",
        "E=1 us..3us",
        "--keep",
        "..5ms",
    ];

    #[test]
    fn every_convert_source_takes_offsets_and_keeps_into_its_settings() {
        for source in [
            &["saleae", "dir", "-o", "x.tickwave", "--channel", "a=CLK"][..],
            &["sigrok", "x.sr", "-o", "x.tickwave"],
            &["vcd", "x.vcd", "-o", "x.tickwave", "--open"],
            &["csv", "x.csv", "-o", "x.tickwave"],
        ] {
            let settings = common(&[source, &SHAPING].concat()).settings().unwrap();
            let owned = |s: &str| s.to_owned();
            assert_eq!(
                settings.offsets,
                [("CLK", "-40ns"), ("D", "12")].map(|(n, t)| (owned(n), owned(t)))
            );
            assert_eq!(
                settings.keeps,
                [
                    (owned("CLK"), Some(owned("1.2ms")), None),
                    (owned("D"), None, Some(owned("2ms"))),
                    (owned("E"), Some(owned("1 us")), Some(owned("3us"))),
                ]
            );
            assert_eq!(settings.keep_all, (None, Some(owned("5ms"))));
        }
        let settings = common(&["vcd", "x.vcd", "-o", "x.tickwave"])
            .settings()
            .unwrap();
        assert!(settings.offsets.is_empty() && settings.keeps.is_empty());
    }

    #[test]
    fn an_offset_or_a_keep_that_does_not_read_is_refused() {
        for (flag, why) in [
            ("--offset=CLK", "expected <name>=<time>"),
            ("--offset==40ns", "expected <name>=<time>"),
            ("--offset=CLK=", "expected <name>=<time>"),
            (
                "--offset=CLK=40 parsecs",
                r#""40 parsecs": unknown unit "parsecs""#,
            ),
            ("--offset=CLK=1.5", r#""1.5": no unit"#),
            ("--keep=CLK=1ms", "expected <from>..<to>, or <name>="),
            ("--keep==1ms..", "expected <from>..<to>, or <name>="),
            ("--keep=CLK", "expected <from>..<to>, or <name>="),
            (
                "--keep=CLK=1ms..2 fortnights",
                r#"unknown unit "fortnights""#,
            ),
        ] {
            let err = parse(&["vcd", "x.vcd", "-o", "x.tickwave", flag])
                .err()
                .unwrap_or_else(|| panic!("{flag} parsed"))
                .to_string();
            assert!(err.contains(why), "{flag}: {err}");
        }
    }

    #[test]
    fn a_conversion_moves_and_cuts_what_its_flags_say_and_refuses_what_it_cannot() {
        let dir = tempfile::tempdir().unwrap();
        let source =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import/demo-logic.sr");
        let output = dir.path().join("out.tickwave");
        let session = sigrok_at(&source);
        let run = |flags: &[&str]| {
            let common = common(&[&["sigrok", "x.sr", "-o", "x.tickwave"], flags].concat());
            convert(&session, &[], None, &output, &common)
        };
        let err = run(&["--offset", "D0=5", "--offset", "D0=6"]).expect_err("refused");
        assert_eq!(err.to_string(), r#""D0" is given an offset twice"#);
        assert!(!output.exists());

        run(&[
            "--offset",
            "D0=-5",
            "--offset",
            "D2=3",
            "--keep",
            "D1=10..100",
        ])
        .unwrap();
        let (_, _, head) = read_footer(&output).unwrap();
        let shaping: Vec<_> = head.header.channels[..3]
            .iter()
            .map(|c| (c.shaping.offset.as_ref().map(|o| o.ticks), c.shaping.kept))
            .collect();
        use escapement_tickwave_format::header::Kept;
        // D0, moved 5 earlier, starts the recording and is kept whole: its 5,000 samples. The
        // source's tick 0 is then the recording's tick 5. Every span is in the source's ticks.
        assert_eq!(
            shaping,
            [
                (Some(-5), Some(Kept { from: 0, to: 5000 })),
                (None, Some(Kept { from: 10, to: 100 })),
                (Some(3), Some(Kept { from: 0, to: 5000 })),
            ]
        );
        assert_eq!(head.header.sources[0].origin, 5);
        // Checked through the origin, the offsets and the kept spans.
        verify_file(&output, std::slice::from_ref(&source), 64 << 20).unwrap();

        // The same file stating D2 moved one tick less, in its declaration and its footer. Its
        // moves and cuts then end the recording a tick sooner than the file does. One tick more
        // would put its end past the length, which the reader refuses.
        let doctored = dir.path().join("doctored.tickwave");
        fs::write(
            &doctored,
            rewritten(
                &fs::read(&output).unwrap(),
                r#""offset":3,"#,
                r#""offset":2,"#,
            ),
        )
        .unwrap();
        read_footer(&doctored).unwrap();
        let err =
            verify_file(&doctored, std::slice::from_ref(&source), 64 << 20).expect_err("refused");
        assert_eq!(
            format!("{err:#}"),
            "the recording does not match its source: channel D0: a block ends at tick 5008, past \
             the source's length, 5007"
        );
        // Or its source's tick 0 one tick later than the moves and cuts put it: no channel then
        // starts the recording, which the reader refuses.
        fs::write(
            &doctored,
            rewritten(
                &fs::read(&output).unwrap(),
                r#""origin":5"#,
                r#""origin":6"#,
            ),
        )
        .unwrap();
        let err =
            verify_file(&doctored, std::slice::from_ref(&source), 64 << 20).expect_err("refused");
        assert!(
            format!("{err:#}").ends_with(
                "no channel's kept span starts at the axis's tick 0, where the recording starts"
            ),
            "{err:#}"
        );
    }
}
