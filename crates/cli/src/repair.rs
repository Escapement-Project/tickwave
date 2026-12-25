//! `tickwave repair`: a recording cut off before its footer, finished in a copy.

use std::fs;
use std::ops::ControlFlow;
use std::path::Path;

use anyhow::{Context, Result, bail};
use escapement_tickwave_import::repair;
use tracing::info;

use crate::TARGET;
use crate::input::{READS_RECORDINGS, needs_recording};
use crate::output::say_replaced;
use crate::words::{Rewritten, annotations, blocks, seconds};

pub fn repair_file(file: &Path, output: &Path, level: i32) -> Result<()> {
    let len = fs::metadata(file)
        .with_context(|| format!("reading {}", file.display()))?
        .len();
    needs_recording(file, READS_RECORDINGS)?;
    crate::output::check(output, [file])?;
    let repaired =
        match repair::repair_file(file, output, level, &mut |_| ControlFlow::Continue(())) {
            Ok(repaired) => repaired,
            Err(e @ (repair::Error::Shaped | repair::Error::Damaged { .. })) => {
                bail!("{} {e}", file.display())
            }
            Err(repair::Error::Repair(e)) => {
                return Err(e).with_context(|| format!("repairing {}", file.display()));
            }
            Err(repair::Error::Recut(e)) => {
                return Err(e).with_context(|| format!("re-cutting {}", file.display()));
            }
            Err(e) => return Err(e.into()),
        };
    for g in &repaired.generated {
        if g.replaced {
            say_replaced(&g.path);
        }
        info!(target: TARGET, "{}: {}", g.path.display(), annotations(g.lines));
    }
    Rewritten {
        left_out: repaired.left_out,
        carried: repaired.carried,
        trimmed: repaired.trimmed,
        hand_written: repaired.hand_written,
    }
    .report();
    if repaired.replaced {
        say_replaced(output);
    }
    let h = &repaired.header;
    match repaired.made {
        repair::Made::Kept { bytes } => info!(
            target: TARGET,
            "{}: {bytes} of {len} bytes kept, {} blocks to {}, {}",
            output.display(),
            blocks(h),
            seconds(h.length, h),
            h.content_id
        ),
        repair::Made::Recut { why } => info!(
            target: TARGET,
            "{}: re-cut, as {why}; {} blocks to {}, {}",
            output.display(),
            blocks(h),
            seconds(h.length, h),
            h.content_id
        ),
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use escapement_tickwave_format::header::ChannelKind;
    use escapement_tickwave_format::repair::RepairError;
    use escapement_tickwave_format::writer::WriteOptions;

    use super::*;
    use crate::convert::convert;
    use crate::convert::tests::{common, sigrok_at};
    use crate::recording::read_footer;
    use crate::recut::recut_file;

    /// The names in `dir`, in order.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_moved_or_trimmed_recording_cut_off_is_refused_and_a_whole_one_repairs() {
        let dir = tempfile::tempdir().unwrap();
        let source =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import/demo-mixed.sr");
        let session = sigrok_at(&source);
        let converted = |name: &str, flags: &[&str]| {
            let path = dir.path().join(name);
            // Small blocks, so a file cut off part way still holds whole ones.
            let common = common(
                &[
                    &["sigrok", "x.sr", "-o", "x.tickwave", "--block-kib", "1"],
                    flags,
                ]
                .concat(),
            );
            convert(&session, &[], None, &path, &common).unwrap();
            fs::read(path).unwrap()
        };
        let shaped = converted(
            "shaped.tickwave",
            &["--offset", "D0=-5", "--keep", "A0=100.."],
        );
        let whole = converted("whole.tickwave", &[]);
        for percent in [40, 70, 99] {
            let cut = |file: &[u8], name: &str| {
                let path = dir.path().join(format!("{name}-{percent}.tickwave"));
                fs::write(&path, &file[..file.len() * percent / 100]).unwrap();
                path
            };
            let input = cut(&shaped, "shaped");
            let output = dir
                .path()
                .join(format!("shaped-{percent}-repaired.tickwave"));
            let before = names(dir.path());
            let err = repair_file(&input, &output, 3).expect_err("refused");
            assert_eq!(
                err.to_string(),
                format!(
                    "{} states the spans its channels keep, as a moved, trimmed or merged \
                     recording does, so it isn't repaired: make it again from its sources",
                    input.display()
                )
            );
            assert_eq!(names(dir.path()), before);

            let input = cut(&whole, "whole");
            let output = dir
                .path()
                .join(format!("whole-{percent}-repaired.tickwave"));
            repair_file(&input, &output, 3).unwrap();
            let (_, _, head) = read_footer(&output).unwrap();
            assert!(head.header.channels.iter().all(|c| c.shaping.is_whole()));
            // The converter closes a sparse channel's one block at the finish. D0 and D7, high
            // at their start, have none before the 40 % cut: never known there, their declared
            // level kept.
            if percent == 40 {
                for name in ["D0", "D7"] {
                    let c = head
                        .header
                        .channels
                        .iter()
                        .find(|c| c.name == name)
                        .unwrap();
                    let ChannelKind::Digital { initial, end, .. } = c.data else {
                        panic!("{name} is digital")
                    };
                    assert!(initial, "{name}");
                    assert_eq!(Some(end), head.header.start(0), "{name}");
                }
            }
        }
    }

    /// The energy fixture cut halfway: DIO0's loss record lies before the cut, and an annotation
    /// after it takes the length past the loss's end, so repair can't keep the record. `repair`
    /// re-cuts the file instead, to the content `recut` gives, and the copy reads in order.
    #[test]
    fn repair_re_cuts_a_file_whose_gap_record_before_the_cut_cant_stay() {
        use escapement_tickwave_format::decode::Footer;
        use escapement_tickwave_format::reader::{Ending, Reader};
        let dir = tempfile::tempdir().unwrap();
        let energy = fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/energy.tickwave"),
        )
        .unwrap();
        let at = Footer::parse_file(&energy).unwrap().trailer.footer_offset as usize / 2;
        assert!(matches!(
            escapement_tickwave_format::repair::repair(&energy[..at], 3),
            Err(RepairError::GapRecordKept { .. })
        ));
        let input = dir.path().join("cut.tickwave");
        fs::write(&input, &energy[..at]).unwrap();
        let output = dir.path().join("rec.tickwave");
        repair_file(&input, &output, 3).unwrap();
        let recut = dir.path().join("recut.tickwave");
        recut_file(&input, &recut, WriteOptions::default()).unwrap();
        let id = |p: &Path| read_footer(p).unwrap().2.header.content_id;
        assert_eq!(id(&output), id(&recut));
        let mut r = Reader::default();
        r.feed(&fs::read(&output).unwrap());
        while r.next_event().unwrap().is_some() {}
        assert_eq!(r.end().unwrap(), Ending::Complete);
        assert!(dir.path().join("rec.verge.jsonl").is_file());
    }

    /// A cut-off file whose annotation record names the generator `x/../../escaped`, beside a
    /// folder `rec.x`: its file, `rec.x/../../escaped.jsonl`, would lie outside the output's
    /// folder. Repair refuses it and writes nothing; a plain name repairs.
    #[test]
    fn a_generator_name_from_the_file_names_nothing_outside_the_output_s_folder() {
        use escapement_tickwave_format::decode::Footer;
        use escapement_tickwave_format::record::{self, Kind};
        let dir = tempfile::tempdir().unwrap();
        let source =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import/demo-mixed.sr");
        let session = sigrok_at(&source);
        let whole = dir.path().join("whole.tickwave");
        let common = common(&["sigrok", "x.sr", "-o", "x.tickwave"]);
        convert(&session, &[], None, &whole, &common).unwrap();
        let mut file = fs::read(&whole).unwrap();
        let footer = Footer::parse_file(&file).unwrap();
        file.truncate(footer.trailer.footer_offset as usize);
        let out = dir.path().join("a").join("b");
        fs::create_dir_all(out.join("rec.x")).unwrap();
        let escaped = dir.path().join("a").join("escaped.jsonl");
        let output = out.join("rec.tickwave");
        for source in ["x", "x/../../escaped"] {
            let mut cut = file.clone();
            let a = record::Annotation {
                source: source.into(),
                line: r#"{"id":"m","start":1}"#.into(),
            };
            record::write(&mut cut, Kind::Annotation, &[&a.to_payload()]);
            let input = dir.path().join("cut.tickwave");
            fs::write(&input, &cut).unwrap();
            let got = repair_file(&input, &output, 3);
            assert!(!escaped.exists(), "{source}: wrote {}", escaped.display());
            if source == "x" {
                got.unwrap();
                assert!(out.join("rec.x.jsonl").exists());
                fs::remove_file(&output).unwrap();
            } else {
                let err = format!("{:#}", got.expect_err("refused"));
                assert!(err.contains("generator name"), "{err}");
                assert!(!output.exists());
            }
        }
    }

    /// The generator file repair writes beside the copy: the head with the copy's content id,
    /// then each line in the order it came, one whose span ends past the length ending there.
    #[test]
    fn repair_writes_each_generator_s_file_from_the_copy_held_to_its_length() {
        use escapement_tickwave_format::decode::Footer;
        use escapement_tickwave_format::record::{self, Kind};
        let dir = tempfile::tempdir().unwrap();
        let source =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import/demo-mixed.sr");
        let session = sigrok_at(&source);
        let whole = dir.path().join("whole.tickwave");
        let common = common(&["sigrok", "x.sr", "-o", "x.tickwave"]);
        convert(&session, &[], None, &whole, &common).unwrap();
        let mut cut = fs::read(&whole).unwrap();
        let footer = Footer::parse_file(&cut).unwrap();
        cut.truncate(footer.trailer.footer_offset as usize);
        let lines = [
            r#"{"id":"c","start":3}"#,
            r#"{"id":"a","start":1,"end":4000000000000}"#,
            r#"{"id":"b","start":2}"#,
        ];
        for line in lines {
            let a = record::Annotation {
                source: "x".into(),
                line: line.into(),
            };
            record::write(&mut cut, Kind::Annotation, &[&a.to_payload()]);
        }
        let input = dir.path().join("cut.tickwave");
        fs::write(&input, &cut).unwrap();
        let output = dir.path().join("rec.tickwave");
        repair_file(&input, &output, 3).unwrap();
        let (_, _, head) = read_footer(&output).unwrap();
        let length = head.header.length;
        assert!(length < 4_000_000_000_000, "{length}");
        let want = format!(
            "{{\"format\":\"tickwave-annotations/1\",\"source\":\"x\",\"recording_id\":\"{}\"}}\n\
             {}\n{{\"end\":{length},\"id\":\"a\",\"start\":1}}\n{}\n",
            head.header.content_id, lines[0], lines[2]
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("rec.x.jsonl")).unwrap(),
            want
        );
        assert_eq!(
            names(dir.path()),
            [
                "cut.tickwave",
                "rec.tickwave",
                "rec.x.jsonl",
                "whole.tickwave"
            ]
        );
    }

    /// Generators x, y and z, and a folder where y's file goes: nothing is written, not the copy
    /// nor x's or z's file, and a copy there before stays.
    #[test]
    fn a_generator_file_that_cant_be_written_leaves_every_file_as_it_was() {
        use escapement_tickwave_format::decode::Footer;
        use escapement_tickwave_format::record::{self, Kind};
        let dir = tempfile::tempdir().unwrap();
        let source =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import/demo-mixed.sr");
        let session = sigrok_at(&source);
        let whole = dir.path().join("whole.tickwave");
        let common = common(&["sigrok", "x.sr", "-o", "x.tickwave"]);
        convert(&session, &[], None, &whole, &common).unwrap();
        let mut cut = fs::read(&whole).unwrap();
        let footer = Footer::parse_file(&cut).unwrap();
        cut.truncate(footer.trailer.footer_offset as usize);
        for source in ["x", "y", "z"] {
            let a = record::Annotation {
                source: source.into(),
                line: r#"{"id":"m","start":1}"#.into(),
            };
            record::write(&mut cut, Kind::Annotation, &[&a.to_payload()]);
        }
        let input = dir.path().join("cut.tickwave");
        fs::write(&input, &cut).unwrap();
        fs::create_dir(dir.path().join("rec.y.jsonl")).unwrap();
        let output = dir.path().join("rec.tickwave");
        fs::write(&output, "old").unwrap();
        let before = names(dir.path());
        let err = repair_file(&input, &output, 3).expect_err("refused");
        assert!(format!("{err:#}").contains("rec.y.jsonl"), "{err:#}");
        assert_eq!(names(dir.path()), before);
        assert!(fs::read(&output).unwrap() == b"old", "replaced");
    }
}
