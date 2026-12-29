//! A repaired copy of a recording cut off before its footer, written to a file: the bytes the
//! format's own repair gives in memory, or a re-cut where a record before the cut can't stay,
//! the file repaired left as it was, and nothing left behind by a run that stops. A re-cut on
//! its own, of a finished file and of one cut off.

use std::io::Cursor;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use escapement_tickwave_format::decode::{Footer, from_memory};
use escapement_tickwave_format::header::{
    AnalogCoding, ChannelKind, Declaration, DeclaredChannel, DeclaredKind, Derived, IntCoding,
    PREAMBLE_LEN, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::reader::{Ending, Reader};
use escapement_tickwave_format::record::{self, Kind};
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_import::input::in_order;
use escapement_tickwave_import::repair::{Copied, Error, Made, mend, recut_file, repair_file};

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

/// A cut-off recording read as the Open page's worker reads one, and written in memory: the bytes
/// `repair_file` writes from the file, whether its records are kept or written again. The
/// sidecar in it is named after the copy.
#[test]
fn a_repair_in_memory_writes_what_one_of_files_does() {
    let dir = folder("memory");
    let whole = fixture("energy.tickwave");
    let data = Footer::parse_file(&whole).unwrap().trailer.footer_offset as usize;
    for (name, cut, kept) in [
        ("kept", &whole[..data], true),
        ("recut", &whole[..data / 2], false),
    ] {
        let input = dir.join("cut.tickwave");
        std::fs::write(&input, cut).unwrap();
        let output = dir.join(format!("{name}.tickwave"));
        let go = &mut |_| ControlFlow::Continue(());
        repair_file(&input, &output, 3, go).unwrap();

        let options = WriteOptions::default().with_level(3);
        let memory = || Ok(Cursor::new(Vec::new()));
        let mended = mend(&mut in_order(&cut), name, options, memory, go).unwrap();
        let copy = match mended.copy {
            Copied::Kept { keep, tail } if kept => [&cut[..keep as usize], &tail].concat(),
            Copied::Recut { out, .. } if !kept => out.into_inner(),
            other => panic!("{name}: {other:?}"),
        };
        assert!(std::fs::read(&output).unwrap() == copy, "{name}");
        let footer = Footer::parse_file(&copy).unwrap();
        let sidecar = footer.read_sidecar(from_memory(&copy)).unwrap().unwrap();
        let named = ["annotations.toml", "verge.jsonl"].map(|end| format!("{name}.{end}"));
        assert!(
            sidecar.files.keys().eq(&named),
            "{:?}",
            sidecar.files.keys()
        );
    }
}

fn declaration(channels: Vec<(&str, DeclaredKind)>, shift: u8) -> Declaration {
    let timebase = Ratio::integer(1_000_000).unwrap();
    Declaration::new(
        timebase,
        (channels.into_iter())
            .map(|(name, kind)| DeclaredChannel::new(name.into(), kind))
            .collect(),
        vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
    )
    .with_overview_shift(shift)
}

/// Where each record of `file` starts, and its kind, the end of the last one after them.
fn starts(file: &[u8]) -> Vec<(usize, u8)> {
    let mut out = vec![(PREAMBLE_LEN, 0)];
    while let Some(&(at, _)) = out.last()
        && let record::Next::Record { kind, len, .. } = record::next(&file[at..], usize::MAX)
    {
        out.last_mut().unwrap().1 = kind;
        out.push((at + len, 0));
    }
    out
}

/// A finish that left no known-through record, cut off after its overview blocks, with a mark past
/// the length it closed at: repair's copy is longer, and those blocks are another recording's.
fn marked_past_its_finish() -> Vec<u8> {
    let d = declaration(vec![("D", DeclaredKind::digital(false))], 0);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    for t in [100, 850, 2900] {
        w.edge(0, t).unwrap();
    }
    let mark = serde_json::json!({"id": "stopped", "start": 3005});
    let serde_json::Value::Object(mark) = mark else {
        unreachable!()
    };
    w.annotation("rec", mark).unwrap();
    let mut file = w.take_output();
    file.extend(w.finish(3000, &[3000], Finish::default()).unwrap().tail);
    let at = starts(&file);
    let last = at.iter().rposition(|r| r.1 == Kind::OverviewBlock as u8);
    file.truncate(at[last.unwrap() + 1].0);
    file
}

/// A live file cut off after its fifth flush, whose first overview block comes before the block
/// that ends its run.
fn overview_too_soon() -> Vec<u8> {
    let d = declaration(vec![("D", DeclaredKind::digital(false))], 0);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    for k in 0..5 {
        w.edge(0, 4096 * k + 7 * (k + 1)).unwrap();
        w.flush(4096 * (k + 1)).unwrap();
    }
    let file = w.take_output();
    let at = starts(&file);
    let o = (at.iter().position(|r| r.1 == Kind::OverviewBlock as u8)).unwrap();
    let (block, overview, end) = (at[o - 1].0, at[o].0, at[o + 1].0);
    assert_eq!(at[o - 1].1, Kind::Block as u8);
    [
        &file[..block],
        &file[overview..end],
        &file[block..overview],
        &file[end..],
    ]
    .concat()
}

/// V's blocks of 100 samples and I's of 75, never as many at once but before the first, with no
/// known-through record; P is their product.
fn operands_apart() -> Vec<u8> {
    let analog = || {
        let period = Ratio::integer(10).unwrap();
        DeclaredKind::analog(
            String::new(),
            period,
            AnalogCoding::Int(IntCoding::new(8, false)),
        )
    };
    let d = declaration(vec![("V", analog()), ("I", analog())], 4);
    // The writer closes a derived channel's operands together, so it is told of none.
    let options = WriteOptions::default().with_block_bytes(1);
    let mut w = Writer::new(d.clone(), options.clone()).unwrap();
    w.run(0, 0, 0).unwrap();
    w.run(1, 0, 0).unwrap();
    for i in 1..=290i64 {
        for c in 0..2 {
            w.sample(c, i as u64 % 200).unwrap();
        }
        for (c, n) in [(0, 100), (1, 75)] {
            if i % n == 0 {
                w.promise_channel(c, i * 10).unwrap();
            }
        }
    }
    let file = w.take_output();
    let derived = d.with_derived(vec![Derived::multiply("P", "W", "V", "I")]);
    let mut out = Writer::new(derived, options).unwrap().take_output();
    out.extend(&file[starts(&file)[1].0..]);
    out
}

/// Five annotation records of 1 MiB with no part, which a finished file couldn't cover.
fn records_past_a_part() -> Vec<u8> {
    let d = declaration(vec![("D", DeclaredKind::digital(false))], 4);
    let mut file = (Writer::new(d, WriteOptions::default()).unwrap()).take_output();
    for i in 0..5 {
        let label = "x".repeat(1 << 20);
        let a = record::Annotation {
            source: "rec".into(),
            line: format!(r#"{{"id":"m/{i}","start":{i},"label":"{label}"}}"#),
        };
        record::write(&mut file, Kind::Annotation, &[&a.to_payload()]);
    }
    file
}

/// Where repair can't finish the bytes before its cut as they lie, the copy is a re-cut, which says
/// why, reads whole in order, and says what it left out.
#[test]
fn a_file_that_cant_be_finished_in_place_is_re_cut() {
    let dir = folder("recuts");
    let overview = "an overview block in the file isn't the one its content gives there";
    let cases = [
        ("marked", marked_past_its_finish(), overview, 3006, vec![]),
        ("too-soon", overview_too_soon(), overview, 5 * 4096, vec![]),
        (
            "apart",
            operands_apart(),
            "every derived channel's operands hold as many samples",
            2000,
            vec!["channel I: 25 samples left out, past the last that channel V holds"],
        ),
        (
            "records",
            records_past_a_part(),
            r#"generator "rec" has more annotation records since its last part than a part can cover"#,
            5,
            vec![],
        ),
    ];
    for (name, cut, says, length, trimmed) in cases {
        let refused = escapement_tickwave_format::repair::repair(&cut, 3);
        assert!(refused.err().is_some_and(|e| e.recuts()), "{name}");
        let input = dir.join(format!("{name}-cut.tickwave"));
        std::fs::write(&input, &cut).unwrap();
        let output = dir.join(format!("{name}.tickwave"));
        let go = &mut |_| ControlFlow::Continue(());
        let repaired = repair_file(&input, &output, 3, go).unwrap();
        let Made::Recut { why } = &repaired.made else {
            panic!("{name}: {:?}", repaired.made);
        };
        assert!(why.contains(says), "{name}: {why}");
        assert_eq!(repaired.header.length, length, "{name}");
        assert_eq!(repaired.rewritten.trimmed, trimmed, "{name}");
        let mut r = Reader::default();
        r.feed(&std::fs::read(&output).unwrap());
        while r.next_event().unwrap().is_some() {}
        assert_eq!(r.end().unwrap(), Ending::Complete, "{name}");
        if name == "apart" {
            for c in &repaired.header.channels {
                assert!(matches!(c.data, ChannelKind::Analog { count: 200, .. }));
            }
        }
    }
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
