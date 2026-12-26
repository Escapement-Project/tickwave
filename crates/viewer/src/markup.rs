//! The markup that shows a recording's annotation in a page of the reader's, as "The elements" in
//! web/README.md writes it. Held to testdata/view/markup.json, whose rows a browser test draws.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

/// What stays as it is in an address of one file: `#`, `?`, `%` and `:` are characters of a name
/// like any other.
const NAME: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// A recording's file by its name, and its sidecar's where that is a file of its own: a page has
/// both beside it.
pub struct Files {
    pub recording: String,
    pub sidecar: Option<String>,
}

impl Files {
    /// The phrase `words`, which shows the annotation of id `cited` or the decoded item it cites.
    pub fn reference(&self, cited: &str, words: &str) -> String {
        let address = |name: &str| utf8_percent_encode(name, NAME).to_string();
        let sidecar = (self.sidecar.as_deref())
            .map(|name| format!(" annotations=\"{}\"", address(name)))
            .unwrap_or_default();
        format!(
            "<tickwave-ref src=\"{}\"{sidecar} annotation=\"{}\">{}</tickwave-ref>",
            address(&self.recording),
            escaped(cited),
            escaped(words)
        )
    }
}

/// `text` as HTML has it in an element or an attribute between double quotes.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// Every row of testdata/view/markup.json.
    #[test]
    fn the_markup_is_what_the_browser_test_draws() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/markup.json"
        );
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut checked = 0;
        for group in table["tests"].as_array().unwrap() {
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                assert_eq!(row["fn"], "reference", "[{i}]");
                let arg = |name: &str| row["args"][name].as_str().map(str::to_owned);
                let files = Files {
                    recording: arg("recording").unwrap(),
                    sidecar: arg("sidecar"),
                };
                let markup = files.reference(&arg("cited").unwrap(), &arg("words").unwrap());
                assert_eq!(markup, row["expect"], "[{i}]");
                checked += 1;
            }
        }
        assert!(checked >= 4, "{checked} rows");
    }
}
