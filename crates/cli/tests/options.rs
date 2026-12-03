//! The bounds the CLI holds its options to, at their edges.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

fn tickwave(args: &[OsString]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `--block-kib` takes up to 2048, the most the writer aims a block at, in each command that writes
/// blocks; 2049 is refused as the command line is read, before anything is written.
#[test]
fn block_kib_takes_up_to_2048() {
    let dir = tempfile::tempdir().unwrap();
    let export = repo().join("testdata/saleae/identify-swd");
    let swd = repo().join("web/fixtures/identify-swd.tickwave");
    let energy = repo().join("web/fixtures/energy.tickwave");
    for kib in ["2048", "2049"] {
        let out = dir.path().join(format!("{kib}.tickwave"));
        let runs: [Vec<OsString>; 3] = [
            vec![
                "convert".into(),
                "saleae".into(),
                export.clone().into(),
                "--channel".into(),
                "digital_3_0=SWCLK".into(),
            ],
            vec!["merge".into(), swd.clone().into(), energy.clone().into()],
            vec!["recut".into(), energy.clone().into()],
        ];
        for mut args in runs {
            let what = args[0].to_string_lossy().into_owned();
            args.extend([
                "--block-kib".into(),
                kib.into(),
                "-o".into(),
                out.clone().into(),
            ]);
            let (code, err) = tickwave(&args);
            if kib == "2048" {
                assert_eq!(code, 0, "{what} --block-kib {kib}: {err}");
                std::fs::remove_file(&out).unwrap();
            } else {
                assert_eq!(code, 2, "{what} --block-kib {kib}: {err}");
                assert!(err.contains("2049 is not in 1..=2048"), "{what}: {err}");
                assert!(!out.exists(), "{what} wrote {}", out.display());
            }
        }
    }
}
