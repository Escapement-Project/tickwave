//! A recording that has an address, on tickwave's Open page: the link that the page's own Send
//! makes (web/src/link.ts, held to the same testdata/view/link.json).

use std::ops::Range;

pub const OPEN_PAGE: &str = "https://escapement-project.github.io/tickwave/open.html";

/// Where the page opens a recording: over `window`, at the decoded item or the annotation `cited`,
/// with A and B at `cursors`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct At {
    pub window: Range<i64>,
    pub cited: Option<String>,
    pub cursors: [Option<i64>; 2],
}

/// The Open page with the recording at the address `src`, and its sidecar's `annotations`.
pub fn link(src: &str, annotations: Option<&str>, at: &At) -> String {
    let window = format!("{} {}", at.window.start, at.window.end);
    let cursors = at.cursors.iter().flatten().map(i64::to_string);
    let cursors = cursors.collect::<Vec<_>>().join(" ");
    let named = [
        ("src", Some(src)),
        ("annotations", annotations),
        ("annotation", at.cited.as_deref()),
        ("window", Some(&window)),
        ("cursors", Some(&*cursors).filter(|c| !c.is_empty())),
    ];
    let start = format!("{OPEN_PAGE}?");
    let length = start.len();
    form_urlencoded::Serializer::for_suffix(start, length)
        .extend_pairs(
            named
                .iter()
                .filter_map(|(name, value)| Some((name, (*value)?))),
        )
        .finish()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// Every row of testdata/view/link.json, which the page's Send is held to as well.
    #[test]
    fn the_link_is_the_open_pages() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/view/link.json");
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut checked = 0;
        for group in table["tests"].as_array().unwrap() {
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                assert_eq!(row["fn"], "link", "[{i}]");
                let a = &row["args"];
                let end = |k: usize| a["window"][k].as_i64().unwrap();
                let at = At {
                    window: end(0)..end(1),
                    cited: a["annotation"].as_str().map(str::to_owned),
                    cursors: std::array::from_fn(|i| a["cursors"][i].as_i64()),
                };
                let link = link(a["src"].as_str().unwrap(), a["annotations"].as_str(), &at);
                let expect = row["expect"].as_str().unwrap();
                assert_eq!(link.strip_prefix(OPEN_PAGE), Some(expect), "[{i}]");
                checked += 1;
            }
        }
        assert!(checked >= 7, "{checked} rows");
    }
}
