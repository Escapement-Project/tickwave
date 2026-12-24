//! A repaired copy of a recording cut off before its footer, written to a file: the bytes the
//! format's own repair gives in memory, or a re-cut where a record before the cut can't stay,
//! the file repaired left as it was, and nothing left behind by a run that stops. A re-cut on
//! its own, of a finished file and of one cut off.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::writer::WriteOptions;
use escapement_tickwave_import::repair::{Error, Made, recut_file, repair_file};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../web/fixtures")
            .join(name),
    )
    .unwrap()
}

/// A folder of its own for test `name`, empty.
fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("repair-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = (std::fs::read_dir(dir).unwrap())
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// The two analog fixtures, each cut off part way, repair to the bytes the format's repair gives
/// in memory: the file's first bytes as they were, then its footer. The file repaired keeps its
/// bytes, and `progress` saw each pass's bytes read climb to the file's length.
#[test]
fn a_cut_off_recording_repairs_to_the_formats_own_copy() {
    let dir = folder("kept");
    for (name, at) in [
        ("swd50-cut.tickwave", 60_000),
        ("session50-cut.tickwave", 62_000),
    ] {
        let cut = fixture(name)[..at].to_vec();
        let input = dir.join(format!("cut-{name}"));
        std::fs::write(&input, &cut).unwrap();
        let output = dir.join(format!("repaired-{name}"));
        let mut seen = Vec::new();
        let repaired = repair_file(&input, &output, 3, &mut |n| {
            seen.push(n);
            ControlFlow::Continue(())
        })
        .unwrap();
        let expected = escapement_tickwave_format::repair::repair(&cut, 3).unwrap();
        assert_eq!(
            repaired.made,
            Made::Kept {
                bytes: expected.keep
            },
            "{name}"
        );
        let mut copy = cut[..expected.keep as usize].to_vec();
        copy.extend(&expected.tail);
        assert_eq!(std::fs::read(&output).unwrap(), copy, "{name}");
        assert_eq!(
            repaired.header.content_id, expected.header.content_id,
            "{name}"
        );
        assert_eq!(
            std::fs::read(&input).unwrap(),
            cut,
            "{name}: the file repaired is read only"
        );
        assert_eq!(seen.last().copied(), Some(at as u64), "{name}: {seen:?}");
        assert!(seen.windows(2).all(|w| w[0] < w[1]), "{name}: {seen:?}");
    }
    let written = [
        "cut-session50-cut.tickwave",
        "cut-swd50-cut.tickwave",
        "repaired-session50-cut.tickwave",
        "repaired-swd50-cut.tickwave",
    ];
    assert_eq!(names(&dir), written);
}

/// The energy fixture cut halfway: DIO0's loss record lies before the cut, and an annotation
/// after it takes the length past the loss's end, so repair can't keep the record and re-cuts,
/// saying why. The copy reads, the generator's file goes beside it, and the file is untouched.
#[test]
fn a_record_that_cant_stay_is_written_again() {
    let dir = folder("recut");
    let energy = fixture("energy.tickwave");
    let at = Footer::parse_file(&energy).unwrap().trailer.footer_offset as usize / 2;
    let input = dir.join("cut.tickwave");
    std::fs::write(&input, &energy[..at]).unwrap();
    let output = dir.join("rec.tickwave");
    let repaired = repair_file(&input, &output, 3, &mut |_| ControlFlow::Continue(())).unwrap();
    let Made::Recut { why } = &repaired.made else {
        panic!("{:?}", repaired.made);
    };
    assert!(why.contains("gap from"), "{why}");
    let copy = std::fs::read(&output).unwrap();
    assert_eq!(
        Footer::parse_file(&copy).unwrap().header.content_id,
        repaired.header.content_id
    );
    let generated: Vec<_> = (repaired.generated.iter())
        .map(|g| {
            (
                g.path.file_name().unwrap().to_string_lossy().into_owned(),
                g.lines > 0,
            )
        })
        .collect();
    assert_eq!(generated, [("rec.verge.jsonl".to_owned(), true)]);
    assert!(dir.join("rec.verge.jsonl").is_file());
    assert_eq!(std::fs::read(&input).unwrap(), &energy[..at]);
}

/// A finished file whose records stop part way, a block's bytes overwritten, is damaged, not cut
/// off: refused, and since its footer and index still read, said to read at random. Nothing is
/// written.
#[test]
fn a_damaged_file_is_refused_and_said_to_read_at_random() {
    let dir = folder("damaged");
    let mut file = fixture("identify-swd.tickwave");
    // Inside the first block record (527 to 2254), after its head.
    file[700..720].fill(0xff);
    let input = dir.join("damaged.tickwave");
    std::fs::write(&input, &file).unwrap();
    let got = repair_file(&input, &dir.join("rec.tickwave"), 3, &mut |_| {
        ControlFlow::Continue(())
    });
    let Err(
        e @ Error::Damaged {
            reads_at_random: true,
            ..
        },
    ) = got
    else {
        panic!("{got:?}");
    };
    assert!(
        e.to_string()
            .ends_with("It reads at random, as `tickwave info` and the viewer read it"),
        "{e}"
    );
    assert_eq!(names(&dir), ["damaged.tickwave"]);
}

/// Where a generator file can't be written, a folder standing at its name, the run fails and leaves
/// the output as it was, a file there before included, whether the copy kept the file's bytes or
/// was written again.
#[test]
fn a_copy_whose_generator_file_fails_leaves_the_output_as_it_was() {
    use escapement_tickwave_format::record::{self, Kind};
    let energy = fixture("energy.tickwave");
    let at = Footer::parse_file(&energy).unwrap().trailer.footer_offset as usize / 2;
    let recut = energy[..at].to_vec();
    // swd50-cut cut off before its footer, then a generator's line: kept, in rec.x.jsonl.
    let swd = fixture("swd50-cut.tickwave");
    let footer = Footer::parse_file(&swd).unwrap().trailer.footer_offset as usize;
    let mut kept = swd[..footer].to_vec();
    let line = record::Annotation {
        source: "x".into(),
        line: r#"{"id":"m","start":1}"#.into(),
    };
    record::write(&mut kept, Kind::Annotation, &[&line.to_payload()]);
    for (case, cut, source, made) in [
        ("recut", recut, "verge", "Recut"),
        ("kept", kept, "x", "Kept"),
    ] {
        let dir = folder(&format!("generator-{case}"));
        let input = dir.join("cut.tickwave");
        std::fs::write(&input, &cut).unwrap();
        let output = dir.join("rec.tickwave");
        // How the copy is made, where nothing stands in the way.
        let whole = repair_file(&input, &output, 3, &mut |_| ControlFlow::Continue(())).unwrap();
        assert!(
            format!("{:?}", whole.made).starts_with(made),
            "{case}: {:?}",
            whole.made
        );
        let generated = dir.join(format!("rec.{source}.jsonl"));
        assert!(generated.is_file(), "{case}");
        std::fs::write(&output, "old").unwrap();
        std::fs::remove_file(&generated).unwrap();
        std::fs::create_dir(&generated).unwrap();
        let got = repair_file(&input, &output, 3, &mut |_| ControlFlow::Continue(()));
        let Err(Error::Io(e)) = &got else {
            panic!("{case}: {got:?}");
        };
        assert!(
            e.to_string().contains(&format!("rec.{source}.jsonl")),
            "{case}: {e}"
        );
        assert_eq!(
            names(&dir),
            [
                "cut.tickwave".to_owned(),
                "rec.tickwave".to_owned(),
                format!("rec.{source}.jsonl")
            ],
            "{case}"
        );
        assert!(
            std::fs::read(&output).unwrap() == b"old",
            "{case}: replaced"
        );
        assert_eq!(std::fs::read(&input).unwrap(), cut, "{case}");
    }
}

/// A run `progress` stops leaves nothing.
#[test]
fn a_stopped_run_leaves_nothing() {
    let dir = folder("stopped");
    let cut = &fixture("swd50-cut.tickwave")[..60_000];
    let input = dir.join("cut.tickwave");
    std::fs::write(&input, cut).unwrap();
    let output = dir.join("rec.tickwave");
    let got = repair_file(&input, &output, 3, &mut |_| ControlFlow::Break(()));
    assert!(matches!(got, Err(Error::Stopped)), "{got:?}");
    assert_eq!(names(&dir), ["cut.tickwave"]);
}

/// A finished file re-cuts to a copy with its content, and a cut-off one to a copy that reads; a
/// stopped re-cut leaves nothing.
#[test]
fn a_recut_keeps_a_finished_files_content_and_a_stopped_one_leaves_nothing() {
    let dir = folder("recut-file");
    let swd = fixture("identify-swd.tickwave");
    let input = dir.join("swd.tickwave");
    std::fs::write(&input, &swd).unwrap();
    let output = dir.join("rec.tickwave");
    let go = &mut |_| ControlFlow::Continue(());
    let recut = recut_file(&input, &output, WriteOptions::default(), go).unwrap();
    let id = |bytes: &[u8]| Footer::parse_file(bytes).unwrap().header.content_id;
    assert_eq!(recut.header.content_id, id(&swd));
    assert_eq!(id(&std::fs::read(&output).unwrap()), id(&swd));

    let cut = dir.join("cut.tickwave");
    std::fs::write(&cut, &fixture("swd50-cut.tickwave")[..60_000]).unwrap();
    let copy = dir.join("cut-rec.tickwave");
    let recut = recut_file(&cut, &copy, WriteOptions::default(), go).unwrap();
    assert_eq!(id(&std::fs::read(&copy).unwrap()), recut.header.content_id);

    let stopped = dir.join("stopped.tickwave");
    let before = names(&dir);
    let got = recut_file(&cut, &stopped, WriteOptions::default(), &mut |_| {
        ControlFlow::Break(())
    });
    assert!(matches!(got, Err(Error::Stopped)), "{got:?}");
    assert_eq!(names(&dir), before);
}
