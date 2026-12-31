//! Why a recording didn't open, by case: in the Open page's words (site/explain.ts) where the
//! viewer does what the page does, in its own where it doesn't (it repairs only a file of its
//! own), both held to testdata/view/explain.json.

use escapement_tickwave_egui::view::Error;
use escapement_tickwave_words::tr;

use crate::http::HttpError;

/// A failed open, as far as its words need it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Its end and start don't read as a recording's, a damaged one's included.
    NotRecording { name: String },
    /// A recording's start with no trailer: cut off, or still being written.
    Unfinished { name: String },
    /// The same of a file of which nothing can be shown or repaired: `message` says why.
    Unrepairable { name: String, message: String },
    /// The same of a recording read by its address, which only a copy downloaded repairs.
    UnfinishedAddress { name: String },
    /// The same of a recording in a zip, which only a copy unzipped repairs.
    UnfinishedZipped { name: String },
    /// No answer from the recording's server.
    Network { name: String },
    /// An answer with a status other than the reader's, `status` where the error gives it.
    Http { url: String, status: Option<String> },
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
            Error::Io(io) => match io.get_ref().and_then(|e| e.downcast_ref::<HttpError>()) {
                Some(http) => Self::of_http(http),
                None => Self::Other {
                    message: tr!("Could not open {name}: {why}", name, why = io),
                },
            },
            other => Self::Other {
                message: tr!("Could not open {name}: {why}", name, why = other),
            },
        }
    }

    /// The case of a read over HTTP that failed.
    pub fn of_http(error: &HttpError) -> Self {
        match error {
            HttpError::Network { name, .. } => Self::Network { name: name.clone() },
            HttpError::Status { url, status } => Self::Http {
                url: url.clone(),
                status: Some(status.to_string()),
            },
            other => Self::Other {
                message: other.to_string(),
            },
        }
    }

    /// Whether the server has nothing at the address any more.
    pub fn gone(&self) -> bool {
        matches!(self, Self::Http { status: Some(s), .. } if s == "404" || s == "410")
    }

    /// In plain words.
    pub fn words(&self) -> String {
        match self {
            Self::NotRecording { name } => tr!(
                "{name} isn't a tickwave recording. The viewer reads .tickwave files, and \
                 converts a capture into one first.",
                name
            ),
            Self::Unfinished { name } => tr!(
                "{name} is a tickwave recording cut off before its end, or still being written.",
                name
            ),
            Self::Unrepairable { name, message } => tr!(
                "{name} is a tickwave recording cut off before its end, or still being written. \
                 It can't be repaired: {why}.",
                name,
                why = message
            ),
            Self::UnfinishedZipped { name } => tr!(
                "{name} is a tickwave recording cut off before its end, or still being written. \
                 Unzip it and open the file, and Repair a copy finishes it.",
                name
            ),
            Self::UnfinishedAddress { name } => tr!(
                "{name} is a tickwave recording cut off before its end, or still being written. \
                 Download it and open the file, and Repair a copy finishes it.",
                name
            ),
            Self::Network { name } => {
                tr!("{name} didn't arrive: the server gave no answer.", name)
            }
            Self::Http { url, status } if status.as_deref() == Some("404") => {
                tr!("There's no file at {url}: the server answered 404.", url)
            }
            Self::Http { url, status } => match status {
                Some(status) => tr!("The server answered {status} for {url}.", status, url),
                None => tr!("The server answered with an error for {url}.", url),
            },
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
                    "unrepairable" => Failure::Unrepairable {
                        name: name(),
                        message: a["message"].as_str().unwrap().to_owned(),
                    },
                    "unfinished-address" => Failure::UnfinishedAddress { name: name() },
                    "unfinished-zipped" => Failure::UnfinishedZipped { name: name() },
                    "network" => Failure::Network { name: name() },
                    "http" => Failure::Http {
                        url: a["url"].as_str().unwrap().to_owned(),
                        status: a["status"].as_str().map(str::to_owned),
                    },
                    "other" => Failure::Other {
                        message: a["message"].as_str().unwrap().to_owned(),
                    },
                    other => panic!("[{i}]: explain.json has a case {other} this viewer doesn't"),
                };
                if failure.words() != row["expect"] {
                    failures.push(format!("[{i}] {case}: {:?}", failure.words()));
                }
                checked += 1;
            }
        }
        assert!(checked >= 9, "{checked} rows");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// What opening a file says, as the Open page's e2e has it say for the same bytes: a
    /// recording cut off is one, a file as long that isn't one isn't, and one that isn't there
    /// says so in its own words.
    #[test]
    fn an_open_says_why_it_failed() {
        let dir = tempfile::tempdir().unwrap();
        let fixtures = crate::testing::fixtures();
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
            "cut.tickwave is a tickwave recording cut off before its end, or still being written."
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
