//! Why a recording didn't open, in the Open page's words by case (site/explain.ts), both held to
//! testdata/view/explain.json.

use escapement_tickwave_egui::view::Error;

/// A failed open, as far as its words need it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Its end and start don't read as a recording's, a damaged one's included.
    NotRecording { name: String },
    /// A recording's start with no trailer: cut off, or still being written.
    Unfinished { name: String },
    /// Anything else, in its own words.
    Other { message: String },
}

impl Failure {
    /// The case of an open's `error`, `name` the file's, as the Open page tells its reader's
    /// errors apart: a recording that doesn't decode isn't one to it.
    pub fn of_open(error: &Error, name: &str) -> Self {
        let name = name.to_owned();
        match error {
            Error::Decode(_) => Self::NotRecording { name },
            Error::Unfinished => Self::Unfinished { name },
            other => Self::Other {
                message: format!("Could not open {name}: {other}"),
            },
        }
    }

    /// In plain words.
    pub fn words(&self) -> String {
        match self {
            Self::NotRecording { name } => format!(
                "{name} isn't a tickwave recording. The viewer reads .tickwave files, and \
                 converts a capture into one first."
            ),
            Self::Unfinished { name } => format!(
                "{name} is a tickwave recording cut off before its end, or still being written. \
                 The command tickwave repair finishes it."
            ),
            Self::Other { message } => message.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::Value;

    use super::*;
    use crate::capture::Capture;

    /// The cases the table holds that the native viewer doesn't meet yet: a recording by its
    /// address brings them.
    const ADDRESSES: [&str; 2] = ["network", "http"];

    /// Every row of testdata/view/explain.json that the native viewer meets, in the same words as
    /// site/explain.ts gives.
    #[test]
    fn the_words_are_the_open_pages() {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/view/explain.json");
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let (mut checked, mut failures) = (0, Vec::new());
        for group in table["tests"].as_array().unwrap() {
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                assert_eq!(row["fn"], "explain", "[{i}]");
                let a = &row["args"];
                let case = a["case"].as_str().unwrap();
                let name = || a["name"].as_str().unwrap().to_owned();
                let failure = match case {
                    _ if row["only"] == "web" => continue,
                    "not-recording" => Failure::NotRecording { name: name() },
                    "unfinished" => Failure::Unfinished { name: name() },
                    "other" => Failure::Other {
                        message: a["message"].as_str().unwrap().to_owned(),
                    },
                    _ if ADDRESSES.contains(&case) => continue,
                    other => panic!("[{i}]: explain.json has a case {other} this viewer doesn't"),
                };
                if failure.words() != row["expect"] {
                    failures.push(format!("[{i}] {case}: {:?}", failure.words()));
                }
                checked += 1;
            }
        }
        assert!(checked >= 3, "{checked} rows");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// What opening a file says, as the Open page's e2e has it say for the same bytes: a
    /// recording cut off is one, a file as long that isn't one isn't, and one that isn't there
    /// says so in its own words.
    #[test]
    fn an_open_says_why_it_failed() {
        let dir = tempfile::tempdir().unwrap();
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures");
        let cut = std::fs::read(fixtures.join("swd50-cut.tickwave")).unwrap();
        let ctx = egui::Context::default();
        let open = |name: &str, bytes: Option<&[u8]>| {
            let path = dir.path().join(name);
            if let Some(bytes) = bytes {
                std::fs::write(&path, bytes).unwrap();
            }
            Capture::open(&ctx, path, None)
                .err()
                .expect("a failed open")
                .words()
        };
        assert_eq!(
            open("cut.tickwave", Some(&cut[..60_000])),
            "cut.tickwave is a tickwave recording cut off before its end, or still being written. \
             The command tickwave repair finishes it."
        );
        assert_eq!(
            open(
                "notes.tickwave",
                Some("not a recording\n".repeat(4000).as_bytes())
            ),
            "notes.tickwave isn't a tickwave recording. The viewer reads .tickwave files, and \
             converts a capture into one first."
        );
        let missing = open("nothing.tickwave", None);
        assert!(
            missing.starts_with("Could not open nothing.tickwave: "),
            "{missing}"
        );
    }
}
