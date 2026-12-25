//! `tickwave verify FILE` with no `--against`: a recording checked on its own, as a recorder's file
//! has no other source.

use std::path::Path;
use std::process::Command;

use escapement_tickwave_format::decode::Index;
use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::model::{
    Channel, ChannelData, Digital, Ratio, Recording, Source, SourceFormat,
};
use escapement_tickwave_format::record::{self, Kind};

fn verify(file: &Path) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
        .args(["verify".as_ref(), file.as_os_str()])
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// A digital channel with an edge every few ticks, at random, and a fine overview: many overview
/// blocks, most of them unlike the others.
fn recording() -> Vec<u8> {
    let mut x = 0x2545_f491_4f6c_dd1du64;
    let mut t = 0i64;
    let edges: Vec<i64> = (0..200_000)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            t += 1 + (x % 7) as i64;
            t
        })
        .collect();
    let end = t + 1;
    let timebase = Ratio::integer(1_000_000).unwrap();
    encode(
        Recording {
            timebase,
            length: end,
            channels: vec![Channel {
                name: "D".into(),
                source_name: "d".into(),
                source: 0,
                data: ChannelData::Digital(Digital {
                    initial: false,
                    end,
                    count: edges.len() as u64,
                    edges: Box::new(edges.into_iter()),
                    gaps: Vec::new(),
                }),
                shaping: Default::default(),
            }],
            derived: Vec::new(),
            sources: vec![Source::new(SourceFormat::Other("probe".into()), timebase)],
        },
        &{
            let mut o = Options::default();
            o.level = 3;
            o.block_bytes = 4 << 10;
            o.overview_shift = Some(2);
            o
        },
    )
    .unwrap()
}

/// `file` with `bytes` written at `at`, inside the `kind` record at `record_at`, and that
/// record's check made again.
fn spliced(file: &[u8], kind: Kind, record_at: usize, at: usize, bytes: &[u8]) -> Vec<u8> {
    let mut out = file.to_vec();
    out[at..at + bytes.len()].copy_from_slice(bytes);
    let n = u32::from_le_bytes(out[record_at + 1..record_at + 5].try_into().unwrap()) as usize;
    let payload = record_at + record::PAYLOAD_AT..record_at + record::PAYLOAD_AT + n;
    let mut h = blake3::Hasher::new();
    h.update(&[kind as u8]);
    h.update(&(n as u32).to_le_bytes());
    h.update(&out[payload.clone()]);
    out[payload.end..payload.end + 8].copy_from_slice(&h.finalize().as_bytes()[..8]);
    out
}

#[test]
fn a_recording_checks_on_its_own_and_one_changed_inside_a_record_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let file = recording();
    let path = dir.path().join("rec.tickwave");
    std::fs::write(&path, &file).unwrap();
    let (ok, err) = verify(&path);
    assert!(ok, "{err}");
    assert!(err.contains("checks on its own"), "{err}");
    assert!(
        !err.contains('\x1b'),
        "no colour codes into a pipe: {err:?}"
    );

    let index = Index::of_file(&file).unwrap();
    // A byte inside one block's frame, its record's check made again.
    let row = index.blocks[0][3].row;
    let at = row.offset as usize + row.length as usize / 2;
    let record_at = row.offset as usize - record::PAYLOAD_AT - record::BlockHead::LEN;
    let changed = spliced(&file, Kind::Block, record_at, at, &[file[at] ^ 0x5a]);
    let tampered = dir.path().join("block.tickwave");
    std::fs::write(&tampered, &changed).unwrap();
    let (ok, err) = verify(&tampered);
    assert!(!ok, "a changed block passed");
    assert!(err.contains("can't be read"), "{err}");

    // An overview block's frame replaced by a later one's of the same length and other bytes, so
    // every place the pages give stays right, its record's check made again.
    let rows = &index.levels[0][0];
    let frame = |r: &escapement_tickwave_format::decode::LevelRef| {
        &file[r.row.offset as usize..][..r.row.length as usize]
    };
    let (r, other) = (0..rows.len())
        .find_map(|k| {
            rows[k + 1..]
                .iter()
                .find(|o| o.row.length == rows[k].row.length && frame(o) != frame(&rows[k]))
                .map(|o| (rows[k], frame(o).to_vec()))
        })
        .expect("two overview blocks' frames of one length");
    let at = r.row.offset as usize;
    let record_at = at - record::PAYLOAD_AT - record::OverviewHead::LEN;
    let changed = spliced(&file, Kind::OverviewBlock, record_at, at, &other);
    let tampered = dir.path().join("overview.tickwave");
    std::fs::write(&tampered, &changed).unwrap();
    let (ok, err) = verify(&tampered);
    assert!(!ok, "a changed overview block passed");
    assert!(
        err.contains(&format!("block {}: differs from the content", r.k)),
        "{err}"
    );
}

/// Verified against the recordings it merged, a merge knows which each source came from: the drift
/// gives the `--stretch` for each, by the number `merge` takes, and merging with it takes that drift
/// away.
#[test]
fn a_merge_verified_against_its_recordings_gives_each_drifts_stretch() {
    let dir = tempfile::tempdir().unwrap();
    let tickwave = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .args(args)
            .current_dir(dir.path())
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "{args:?}: {err}");
        err
    };
    // A 10 ms marker three instruments recorded, the third's clock 1,000 ppm fast.
    for (name, period) in [("x", 10_000), ("y", 10_000), ("z", 10_010)] {
        let mut text = String::from(
            "$timescale 1 us $end\n$var wire 1 ! MARK $end\n$enddefinitions $end\n#0\n0!\n",
        );
        for k in 1..=200 {
            let rise = k * period;
            text += &format!("#{rise}\n1!\n#{}\n0!\n", rise + 2_000);
        }
        let vcd = format!("{name}.vcd");
        std::fs::write(dir.path().join(&vcd), text).unwrap();
        tickwave(&["convert", "vcd", &vcd, "-o", &format!("{name}.tickwave")]);
    }
    let all = ["x.tickwave", "y.tickwave", "z.tickwave"];
    let drifts = |merged: &str| -> Vec<String> {
        let against = all.map(|f| ["--against", f]).concat();
        let err = tickwave(&[&["verify", merged], &against[..]].concat());
        (err.lines())
            .filter_map(|l| Some(l.split_once("drift: ")?.1.split(';').next()?.to_owned()))
            .collect()
    };
    let merge = |to: &str, flags: &[&str]| {
        tickwave(&[&["merge"], &all[..], &["-o", to], flags].concat());
    };
    let would = "the stretch that would make the first tick as the second does";
    let of_y = format!(
        "y/MARK (y.tickwave) against z/MARK (z.tickwave): +1000.0 ± 0.0 ppm, {would}, \
         `--stretch 2=+1000.0ppm` in the merge"
    );
    merge("m.tickwave", &[]);
    let found = drifts("m.tickwave");
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found[1].ends_with("`--stretch 1=+1000.0ppm` in the merge"));
    assert_eq!(found[2], of_y);
    merge("again.tickwave", &["--stretch", "2=+1000.0ppm"]);
    let found = drifts("again.tickwave");
    assert!(found[2].contains("+0.0 ± 0.0 ppm"), "{found:?}");
}

/// A scope's export and a logic analyser's, converted and held to the file each came from, and to
/// one with a value changed.
#[test]
fn a_csv_conversion_verifies_against_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let tickwave = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        (out.status.success(), err)
    };
    let scope = "Time (ms),CH1 (V),CH2 (V)\n0.0,0.04,1\n0.5,-0.12,0\n1.0,0.08,1\n";
    let logic = "Time [s],CLK,D,note\n-0.000000010,0,X,a\n0.000000000,1,0,b\n0.000000005,0,1,c\n";
    for (name, text, take, changed) in [
        ("scope", scope, "CH1=VBUS", ("0.08", "0.12")),
        ("logic", logic, "CLK=SWCLK", ("0.000000005", "0.000000006")),
    ] {
        let (csv, out) = (format!("{name}.csv"), format!("{name}.tickwave"));
        std::fs::write(dir.path().join(&csv), text).unwrap();
        for take in [&[][..], &["--channel", take]] {
            let (ok, err) = tickwave(&[&["convert", "csv", &csv, "-o", &out], take].concat());
            assert!(ok, "{name}: {err}");
            assert_eq!(err.contains("left out note"), name == "logic", "{err}");
            let (ok, err) = tickwave(&["verify", &out, "--against", &csv]);
            assert!(ok, "{name}: {err}");
        }
        std::fs::write(
            dir.path().join("other.csv"),
            text.replace(changed.0, changed.1),
        )
        .unwrap();
        let (ok, err) = tickwave(&["verify", &out, "--against", "other.csv"]);
        assert!(!ok && err.contains("does not match its source"), "{err}");
    }
}
