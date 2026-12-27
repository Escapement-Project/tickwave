//! What a set of chosen or dropped files opens as, told apart by their names, and which capture a
//! set converts, as the Open page takes them (site/files.ts), both held to
//! testdata/view/files.json; and the list of a set's recordings to choose from.

use std::borrow::Cow;
use std::cmp::Ordering;

use crate::capture::MERGE_UNEDITED;
use crate::source::{self, Hand, Item, Source};

pub const NOTHING_HERE: &str = "There's nothing here to open or convert. Open a .tickwave \
                                recording, or convert a capture: a Saleae export's folder, a \
                                sigrok .sr file, or a .vcd or .csv file.";
/// What Logic 2's own capture, which it alone reads, is refused with.
pub const LOGIC2_OWN: &str = "tickwave doesn't read Logic 2's own .sal files. In Logic 2, click \
                              Options at the bottom right, then Export Raw Data, choose the \
                              binary format, and open the folder it writes.";
/// What DSView's own capture `name`, which it alone reads, is refused with.
fn dsview_own(name: &str) -> String {
    format!(
        "tickwave doesn't read DSView's own .dsl files. In DSView, open {name}, choose File, then \
         Export, and open the .csv or .vcd file it writes. If someone sent you {name}, ask them \
         for that file."
    )
}
pub const SIDECAR_ALONE: &str =
    "Choose a .tickwave recording too: the sidecar's files alone have nothing to draw.";
/// Why a shaped capture takes no sidecar: Open annotations…'s words while it is off, and a sidecar
/// dropped over the capture's.
pub const CAPTURE_SIDECAR: &str = "A capture takes no sidecar: notes on it go in the editor, and \
                                   Save carries them into the recording.";

/// Why a recording that another program is still writing takes none, for the same two.
pub const UNFINISHED_SIDECAR: &str =
    "The recording isn't finished: open its annotations once it is.";

/// What is shown as a set is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Nothing,
    Recording,
    /// One that another program is still writing, which takes no sidecar.
    Unfinished,
    /// A capture shaped, which takes no sidecar.
    Capture,
    /// A merge being made, which has no annotations to edit.
    Merge,
}

/// What a set takes, its files by their places in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    /// Unzip `zips` first, then take their files with `rest`.
    Unzip {
        zips: Vec<usize>,
        rest: Vec<usize>,
    },
    /// Open one recording, with its sidecar's files where it has a hand-written one: the hand
    /// first.
    Open {
        recording: usize,
        sidecar: Vec<usize>,
    },
    /// Choose one of several recordings, in this order; each opens with its hand and `jsonl`.
    Pick {
        members: Vec<(usize, Option<usize>)>,
        jsonl: Vec<usize>,
    },
    Convert,
    /// Read the hand-written file `hand` over the recording shown, as Open annotations… does: a
    /// sidecar dropped alone while one is shown, but for a shaped capture or a merge being made.
    /// The Open page has no recording shown to read it over, and refuses it.
    Annotate {
        hand: usize,
    },
    Refuse(Cow<'static, str>),
}

fn ends(name: &str, ends: &[&str]) -> bool {
    let name = name.to_ascii_lowercase();
    ends.iter().any(|end| name.ends_with(end))
}

fn recording(name: &str) -> bool {
    ends(name, &[".tickwave"])
}

pub fn sidecar(name: &str) -> bool {
    ends(name, &[".toml", ".jsonl"])
}

fn toml(name: &str) -> bool {
    ends(name, &[".toml"])
}

fn csv(name: &str) -> bool {
    ends(name, &[".csv"])
}

/// Where another program's own capture is among `names`, what to do about it.
pub fn unread_own(names: &[String]) -> Option<Cow<'static, str>> {
    if names.iter().any(|n| ends(n, &[".sal"])) {
        return Some(LOGIC2_OWN.into());
    }
    let dsview = names.iter().find(|n| ends(n, &[".dsl"]))?;
    Some(dsview_own(dsview).into())
}

/// `unread_own`, or `nothing`.
fn refused(names: &[String], nothing: &'static str) -> Cow<'static, str> {
    unread_own(names).unwrap_or(nothing.into())
}

const ZIP: &[&str] = &[".zip"];
const CAPTURE: &[&str] = &[".sr", ".vcd", ".bin", ".csv"];

/// The places in `names` of the names `test` passes.
fn places(names: &[String], test: &dyn Fn(&str) -> bool) -> Vec<usize> {
    (0..names.len()).filter(|&i| test(&names[i])).collect()
}

/// The zips among `names` and the rest, where it holds any zip.
fn zipped(names: &[String]) -> Option<(Vec<usize>, Vec<usize>)> {
    let zips = places(names, &|n| ends(n, ZIP));
    (!zips.is_empty()).then(|| (zips, places(names, &|n| !ends(n, ZIP))))
}

/// What the files named `names` open as, with `shown` shown already.
pub fn taken(names: &[String], shown: Shown) -> Taken {
    if let Some((zips, rest)) = zipped(names) {
        return Taken::Unzip { zips, rest };
    }
    let sidecars = places(names, &sidecar);
    let alone = !names.is_empty() && sidecars.len() == names.len();
    if !(names.iter().any(|n| recording(n)) || alone) {
        if names.iter().any(|n| ends(n, CAPTURE)) {
            return Taken::Convert;
        }
        return Taken::Refuse(refused(names, NOTHING_HERE));
    }
    let recordings = places(names, &|n| !sidecar(n) && !csv(n));
    let tomls: Vec<usize> = (sidecars.iter().copied())
        .filter(|&i| toml(&names[i]))
        .collect();
    if recordings.is_empty() {
        return match (shown, tomls.as_slice()) {
            (Shown::Capture, _) => Taken::Refuse(CAPTURE_SIDECAR.into()),
            (Shown::Merge, _) => Taken::Refuse(MERGE_UNEDITED.into()),
            (Shown::Unfinished, _) => Taken::Refuse(UNFINISHED_SIDECAR.into()),
            (Shown::Recording, &[hand]) => Taken::Annotate { hand },
            _ => Taken::Refuse(SIDECAR_ALONE.into()),
        };
    }
    let jsonl: Vec<usize> = (sidecars.iter().copied())
        .filter(|i| !tomls.contains(i))
        .collect();
    let hand_of = |r: usize| hand_written(names, r, &recordings, &tomls);
    if let &[r] = recordings.as_slice() {
        let sidecar = match hand_of(r) {
            Some(hand) => [vec![hand], jsonl].concat(),
            None => Vec::new(),
        };
        return Taken::Open {
            recording: r,
            sidecar,
        };
    }
    let mut ordered = recordings.clone();
    ordered.sort_by(|&a, &b| order(&names[a], &names[b]));
    Taken::Pick {
        members: ordered.into_iter().map(|r| (r, hand_of(r))).collect(),
        jsonl,
    }
}

/// Recording `r`'s hand-written sidecar, of the `.toml` files `tomls` among the files named
/// `names`: the one named after it, in any case; or the only one, beside the only recording of
/// `recordings`.
fn hand_written(
    names: &[String],
    r: usize,
    recordings: &[usize],
    tomls: &[usize],
) -> Option<usize> {
    let own = own_sidecar(&names[r]);
    (tomls.iter().copied())
        .find(|&t| names[t].to_lowercase() == own)
        .or((recordings.len() == 1 && tomls.len() == 1).then(|| tomls[0]))
}

/// `<stem>.annotations.toml` for a recording named `name`, in lower case: the web's
/// `name.replace(/\.tickwave$/i, ".annotations.toml")`, which leaves a name that doesn't end in
/// .tickwave as it is.
fn own_sidecar(name: &str) -> String {
    let lower = name.to_lowercase();
    match lower.strip_suffix(".tickwave") {
        Some(stem) => format!("{stem}.annotations.toml"),
        None => lower,
    }
}

/// A name's runs: digits as their value, anything else as its characters.
fn runs(name: &str) -> Vec<Result<String, Vec<char>>> {
    let mut out: Vec<Result<String, Vec<char>>> = Vec::new();
    for c in name.chars() {
        match (out.last_mut(), c.is_ascii_digit()) {
            (Some(Ok(digits)), true) => digits.push(c),
            (Some(Err(chars)), false) => chars.push(c),
            (_, true) => out.push(Ok(c.to_string())),
            (_, false) => out.push(Err(vec![c])),
        }
    }
    out
}

/// A run of digits by its value, leading zeros aside.
fn value(digits: &str) -> &str {
    let trimmed = digits.trim_start_matches('0');
    if trimmed.is_empty() { "0" } else { trimmed }
}

/// The first of `orderings` that isn't Equal.
fn unequal(mut orderings: impl Iterator<Item = Ordering>) -> Ordering {
    orderings.find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
}

/// Two names in the order JavaScript's `localeCompare(…, { numeric: true })` gives them, as far as
/// testdata/view/files.json pins it: numbers by their value, letters alike in either case, and
/// where only case differs, lower case first. Full locale collation (punctuation, accents) isn't
/// followed.
pub fn order(a: &str, b: &str) -> Ordering {
    let (ra, rb) = (runs(a), runs(b));
    let primary = |x: &Result<String, Vec<char>>, y: &Result<String, Vec<char>>| match (x, y) {
        (Ok(p), Ok(q)) => {
            let (p, q) = (value(p), value(q));
            p.len().cmp(&q.len()).then_with(|| p.cmp(q))
        }
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(p), Err(q)) => {
            let lower = |cs: &[char]| cs.iter().flat_map(|c| c.to_lowercase()).collect::<String>();
            lower(p).cmp(&lower(q))
        }
    };
    let first = unequal(ra.iter().zip(&rb).map(|(x, y)| primary(x, y)));
    let case = |x: &Result<String, Vec<char>>, y: &Result<String, Vec<char>>| match (x, y) {
        (Err(p), Err(q)) => {
            let upper = |cs: &[char]| cs.iter().map(|c| c.is_uppercase()).collect::<Vec<_>>();
            upper(p).cmp(&upper(q))
        }
        _ => Ordering::Equal,
    };
    first
        .then_with(|| ra.len().cmp(&rb.len()))
        .then_with(|| unequal(ra.iter().zip(&rb).map(|(x, y)| case(x, y))))
}

pub const ONE_CAPTURE: &str =
    "Choose one capture at a time: a Saleae export's folder, or one .sr, .vcd or .csv file.";

/// A capture's kind, as the converter names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Saleae,
    Sigrok,
    Vcd,
    Csv,
}

/// A capture to convert: its kind, its files by their places in the set, and the name its
/// recording takes, without .tickwave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureFiles {
    pub kind: Kind,
    pub files: Vec<usize>,
    pub stem: String,
}

/// The capture the files named `names` hold, `folder` the folder or zip they came from: one .sr,
/// .vcd or .csv file, named after itself, or a Saleae export's .bin files, named after their
/// folder; or why the set isn't one capture. A .csv file beside any other capture is none of it.
pub fn capture(names: &[String], folder: Option<&str>) -> Result<CaptureFiles, &'static str> {
    capture_of(names, folder, ONE_CAPTURE)
}

/// Of the files named `names` that a capture came with, those it leaves out, each with why, as its
/// list says of a channel it can't take: a sidecar's, and a .csv file beside a capture of another
/// kind.
pub fn beside_capture(names: &[String]) -> Vec<(String, String)> {
    let others = names.iter().any(|n| ends(n, CAPTURE) && !csv(n));
    let why = |n: &str| match n {
        n if sidecar(n) => Some("a sidecar opens only with the recording it names"),
        n if others && csv(n) => Some("a .csv file converts on its own, so open it alone"),
        _ => None,
    };
    (names.iter())
        .filter_map(|n| Some((n.clone(), why(n)?.to_owned())))
        .collect()
}

/// `capture`, saying `refuse` where the files hold more than one.
fn capture_of(
    names: &[String],
    folder: Option<&str>,
    refuse: &'static str,
) -> Result<CaptureFiles, &'static str> {
    let at = |end: &str| places(names, &|n| ends(n, &[end]));
    let (sr, vcd, bin) = (at(".sr"), at(".vcd"), at(".bin"));
    let csv = match sr.len() + vcd.len() + bin.len() {
        0 => at(".csv"),
        _ => Vec::new(),
    };
    let singles = [sr.as_slice(), vcd.as_slice(), csv.as_slice()].concat();
    if singles.len() > 1 || (singles.len() == 1 && !bin.is_empty()) {
        return Err(refuse);
    }
    if let &[one] = singles.as_slice() {
        let name = &names[one];
        // The extension is ASCII, so its length in bytes is its length in the name.
        let stem = &name[..name.len() - if sr.is_empty() { 4 } else { 3 }];
        let kind = match (sr.is_empty(), vcd.is_empty()) {
            (false, _) => Kind::Sigrok,
            (true, false) => Kind::Vcd,
            (true, true) => Kind::Csv,
        };
        return Ok(CaptureFiles {
            kind,
            files: vec![one],
            stem: stem.to_owned(),
        });
    }
    Ok(CaptureFiles {
        kind: Kind::Saleae,
        files: bin,
        stem: folder.unwrap_or("capture").to_owned(),
    })
}

pub const NOTHING_TO_ADD: &str = "There's nothing here to add. Add a .tickwave recording, or a \
                                  capture: a Saleae export's folder, a sigrok .sr file, or a \
                                  .vcd or .csv file.";
pub const ONE_CAPTURE_TO_ADD: &str =
    "Add one capture at a time: a Saleae export's folder, or one .sr, .vcd or .csv file.";

/// What a set added to a merge brings, its files by their places in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Added {
    /// Unzip `zips` first, then add their files with `rest`.
    Unzip {
        zips: Vec<usize>,
        rest: Vec<usize>,
    },
    /// The recordings join in the set's order, each with its sidecar's files: its hand-written
    /// one, then every `.jsonl` of the set; none where it has no hand-written one. Then the
    /// capture converts whole and joins, where there is one.
    Join {
        recordings: Vec<(usize, Vec<usize>)>,
        capture: Option<Result<CaptureFiles, &'static str>>,
    },
    Refuse(Cow<'static, str>),
}

/// What the files named `names`, `folder` the folder or zip they came from, add to a merge.
pub fn added(names: &[String], folder: Option<&str>) -> Added {
    if let Some((zips, rest)) = zipped(names) {
        return Added::Unzip { zips, rest };
    }
    let recordings = places(names, &recording);
    let captures = places(names, &|n| ends(n, CAPTURE));
    if recordings.is_empty() && captures.is_empty() {
        return Added::Refuse(refused(names, NOTHING_TO_ADD));
    }
    let tomls = places(names, &toml);
    let jsonl = places(names, &|n| ends(n, &[".jsonl"]));
    Added::Join {
        recordings: (recordings.iter())
            .map(|&r| match hand_written(names, r, &recordings, &tomls) {
                Some(hand) => (r, [vec![hand], jsonl.clone()].concat()),
                None => (r, Vec::new()),
            })
            .collect(),
        capture: (!captures.is_empty()).then(|| capture_of(names, folder, ONE_CAPTURE_TO_ADD)),
    }
}

/// A recording of a set, to open with its sidecar's hand-written file.
#[derive(Clone, Debug)]
pub struct Member {
    pub source: Source,
    pub hand: Option<Hand>,
}

/// The recordings of a set to choose from, in the list's order: what the pick list shows, and
/// which one it opened last.
#[derive(Clone, Debug)]
pub struct Set {
    pub members: Vec<Member>,
    pub chosen: Option<usize>,
}

impl Set {
    /// The set's list from `taken`'s members and the included files beside them, `items` the
    /// set's files by place.
    pub fn of(members: &[(usize, Option<usize>)], jsonl: &[usize], items: &[Item]) -> Self {
        let jsonl: Vec<&Item> = jsonl.iter().map(|&j| &items[j]).collect();
        Self {
            members: (members.iter())
                .filter_map(|&(r, h)| {
                    let source = items[r].source()?;
                    let hand = h.and_then(|h| source::hand(&items[h], &jsonl, &source.path()));
                    Some(Member { source, hand })
                })
                .collect(),
            chosen: None,
        }
    }

    /// The list's lead: the web's `pickTitle`.
    pub fn title(&self) -> String {
        format!(
            "There are {} recordings here. Choose one to open:",
            self.members.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// `t` with each place given as the name there, as files.json names them.
    fn named(t: &Taken, names: &[String]) -> Value {
        let n = |i: usize| json!(names[i]);
        let all = |is: &[usize]| Value::Array(is.iter().map(|&i| n(i)).collect());
        match t {
            Taken::Unzip { zips, rest } => {
                json!({"take": "unzip", "zips": all(zips), "rest": all(rest)})
            }
            Taken::Open { recording, sidecar } => {
                json!({"take": "open", "recording": n(*recording), "sidecar": all(sidecar)})
            }
            Taken::Pick { members, jsonl } => json!({
                "take": "pick",
                "members": members.iter().map(|&(r, h)| json!({"recording": n(r), "hand": h.map(n)})).collect::<Vec<_>>(),
                "jsonl": all(jsonl),
            }),
            Taken::Convert => json!({"take": "convert"}),
            Taken::Annotate { hand } => json!({"take": "annotate", "hand": n(*hand)}),
            Taken::Refuse(say) => json!({"take": "refuse", "say": say}),
        }
    }

    /// A capture's files as files.json names them, or its refusal.
    fn captured(c: Result<CaptureFiles, &str>, names: &[String]) -> Value {
        match c {
            Ok(c) => json!({
                "kind": format!("{:?}", c.kind).to_lowercase(),
                "files": c.files.iter().map(|&i| json!(names[i])).collect::<Vec<_>>(),
                "stem": c.stem,
            }),
            Err(say) => json!({"refuse": say}),
        }
    }

    /// Every row of testdata/view/files.json, which site/files.ts is held to too, those the web
    /// alone meets aside.
    #[test]
    fn a_set_opens_as_the_open_page_takes_it() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/view/files.json");
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let (mut checked, mut failures) = (0, Vec::new());
        for group in table["tests"].as_array().unwrap() {
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                if row["only"] == "web" {
                    continue;
                }
                let a = &row["args"];
                let names: Vec<String> = (a["names"].as_array().unwrap().iter())
                    .map(|n| n.as_str().unwrap().to_owned())
                    .collect();
                let shown = match (a["shaped"].as_str(), a["shown"].as_bool()) {
                    (Some("capture"), _) => Shown::Capture,
                    (Some("merge"), _) => Shown::Merge,
                    (_, Some(true)) => Shown::Recording,
                    _ => Shown::Nothing,
                };
                let t = taken(&names, shown);
                let all =
                    |is: &[usize]| Value::Array(is.iter().map(|&i| json!(names[i])).collect());
                let got = match row["fn"].as_str().unwrap() {
                    "taken" => named(&t, &names),
                    "beside" => json!(beside_capture(&names)),
                    "capture" => captured(capture(&names, a["folder"].as_str()), &names),
                    "added" => match added(&names, a["folder"].as_str()) {
                        Added::Unzip { zips, rest } => {
                            json!({"add": "unzip", "zips": all(&zips), "rest": all(&rest)})
                        }
                        Added::Join {
                            recordings,
                            capture,
                        } => json!({
                            "add": "join",
                            "recordings": (recordings.iter())
                                .map(|(r, sidecar)| json!({"recording": names[*r], "sidecar": all(sidecar)}))
                                .collect::<Vec<_>>(),
                            "capture": capture.map(|c| captured(c, &names)),
                        }),
                        Added::Refuse(say) => json!({"add": "refuse", "say": say}),
                    },
                    "order" => match &t {
                        Taken::Pick { members, .. } => {
                            Value::Array(members.iter().map(|&(r, _)| json!(names[r])).collect())
                        }
                        other => panic!("{names:?} make no list: {other:?}"),
                    },
                    other => panic!("files.json has no {other}"),
                };
                if got != row["expect"] {
                    failures.push(format!("{} [{i}]: {got}", group["name"]));
                }
                checked += 1;
            }
        }
        assert!(checked >= 52, "{checked} rows");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
