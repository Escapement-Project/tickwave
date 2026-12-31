//! What the viewer says of a capture as it converts and shapes it, in the Open page's words
//! (site/capture.ts): what the capture holds and leaves out, each pass under way, what the
//! conversion found, why one didn't happen, and a channel's move and trim as its Time fields write
//! and read them, and as Save's settings write them. Both are held to testdata/view/capture.json.

use std::ops::Range;

use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::readouts::{
    TIME_UNITS, format_bytes, format_count, format_scaled, format_source_interval, round_at,
    tick_place, unit_for,
};
use escapement_tickwave_egui::view::time::{parse_time, to_ticks};
use escapement_tickwave_import::convert::Pass;
pub use escapement_tickwave_present::taking::{exact_time, time_of};

use crate::files::Kind;

/// Names in a sentence: "A", "A and B", "A, B and C".
fn listed<S: AsRef<str>>(names: &[S]) -> String {
    match names {
        [] => String::new(),
        [one] => one.as_ref().to_owned(),
        [rest @ .., last] => {
            let rest: Vec<&str> = rest.iter().map(AsRef::as_ref).collect();
            format!("{} and {}", rest.join(", "), last.as_ref())
        }
    }
}

/// The capture as its heading names it: a Saleae export by its recording's name, a file by its
/// own.
pub fn capture_name(kind: Kind, stem: &str, file: &str) -> String {
    match kind {
        Kind::Saleae => stem.to_owned(),
        Kind::Sigrok | Kind::Vcd | Kind::Csv => file.to_owned(),
    }
}

/// What the capture is and how many channels it offers, and where an analog channel's capture
/// gives no unit, that one can be typed: `unitless` names those channels.
pub fn capture_facts<S: AsRef<str>>(kind: Kind, channels: usize, unitless: &[S]) -> String {
    let what = match kind {
        Kind::Saleae => "a Saleae Logic 2 binary export",
        Kind::Sigrok => "a sigrok session",
        Kind::Vcd => "a value change dump",
        Kind::Csv => "a CSV table",
    };
    let channels = match channels {
        1 => "one channel".to_owned(),
        n => format!("{n} channels"),
    };
    let no_unit = match unitless.len() {
        0 => String::new(),
        1 => format!(
            " {} has no unit in the capture: type one under Unit to give its values one.",
            listed(unitless)
        ),
        _ => format!(
            " {} have no unit in the capture: type one under Unit to give their values one.",
            listed(unitless)
        ),
    };
    format!("{what}, with {channels} tickwave can take.{no_unit}")
}

/// A channel's place in the capture, after its name: "digital, 15,286 edges", or "analog" where
/// the capture states no count.
pub fn channel_about(analog: bool, count: Option<u64>) -> String {
    let (what, item) = match analog {
        true => ("analog", "sample"),
        false => ("digital", "edge"),
    };
    match count {
        Some(1) => format!("{what}, 1 {item}"),
        Some(n) => format!("{what}, {} {item}s", format_count(n as i64)),
        None => what.to_owned(),
    }
}

/// A channel's place in its recording, after its name in a merge's list: "analog, V", "analog"
/// where it states no unit, or "digital".
pub fn recording_about(analog: bool, unit: &str) -> String {
    match (analog, unit) {
        (false, _) => "digital".into(),
        (true, "") => "analog".into(),
        (true, unit) => format!("analog, {unit}"),
    }
}

/// The files and signals the reader left out, each with why; empty where it left none.
pub fn left_out(skipped: &[(String, String)]) -> String {
    if skipped.is_empty() {
        return String::new();
    }
    let each: Vec<String> = (skipped.iter())
        .map(|(name, why)| format!("{name}: {why}"))
        .collect();
    format!("Left out: {}.", each.join("; "))
}

/// `skipped` as a merge says it of the capture `input`, each by its name there.
pub fn skipped_in(skipped: &[(String, String)], input: &str) -> Vec<(String, String)> {
    (skipped.iter())
        .map(|(name, why)| (format!("{name} in {input}"), why.clone()))
        .collect()
}

/// `notes` as a merge says them of the capture `input`.
pub fn notes_in(notes: &[String], input: &str) -> Vec<String> {
    (notes.iter())
        .map(|note| format!("in {input}, {note}"))
        .collect()
}

/// What a list says of its captures under their facts: what the reader left out, then its notes.
pub fn beside_facts(skipped: &[(String, String)], notes: &[String]) -> String {
    let words = [left_out(skipped), merge_report(notes)];
    words.join(" ").trim().to_owned()
}

/// A capture with nothing to take.
pub fn no_channels(name: &str) -> String {
    format!("{name} has no channels tickwave can take.")
}

/// A capture its reader refused: an export, or the one file `file`.
pub fn unread(kind: Kind, file: &str, message: &str) -> String {
    match kind {
        Kind::Saleae => format!("The export couldn't be read: {message}"),
        Kind::Sigrok | Kind::Vcd | Kind::Csv => format!("{file} couldn't be read: {message}"),
    }
}

/// A conversion, or a merge, that failed.
pub fn failed(message: &str, merging: bool) -> String {
    let what = if merging {
        "The merge"
    } else {
        "The conversion"
    };
    format!("{what} failed: {message}")
}

/// A pass under way. Verify is the CLI's alone, and isn't one a conversion runs.
pub fn pass_label(pass: Pass<'_>, merging: bool) -> String {
    match pass {
        Pass::Check => "Checking the export's edges".into(),
        Pass::Codes(channel) => format!("Looking for exact codes in {channel}"),
        Pass::Encode if merging => "Merging".into(),
        Pass::Encode => "Encoding".into(),
        Pass::Bundle => "Putting its notes in".into(),
        Pass::Verify => "Verifying".into(),
    }
}

/// How far a pass has got.
pub fn pass_count(taken: u64, total: u64) -> String {
    format!(
        "{} of {}",
        format_count(taken as i64),
        format_count(total as i64)
    )
}

/// A Time field's text that reads as no time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;

/// A Time field's text in ticks: ticks as written, or a time such as -40 ns. None where it is
/// empty.
pub fn ticks_of(text: &str, timebase: Ratio) -> Result<Option<i64>, Unreadable> {
    let t = js_trim(text);
    if t.is_empty() {
        return Ok(None);
    }
    let digits = t.strip_prefix('-').unwrap_or(t);
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        return t.parse().map(Some).map_err(|_| Unreadable);
    }
    (parse_time(t).and_then(|spec| to_ticks(&spec, timebase)))
        .map(Some)
        .ok_or(Unreadable)
}

/// `text` as JavaScript's `trim` leaves it: Unicode's white space gone from both ends, but U+0085,
/// and U+FEFF too.
fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

/// A move, an alignment or a kept span's end as Save's settings write it for the converter or the
/// merge, which refuse a move or an alignment more than 0.01 of a tick off `timebase`, its grid: as
/// a Time field writes it where it reads back that close, else in the same unit with the fewest
/// more decimals that do. Two more always do, as the field's last digit is a tick's place.
pub fn setting_time(ticks: i64, timebase: Ratio) -> String {
    let field = time_of(ticks, timebase);
    let Ok(whole) = i64::try_from(ticks.unsigned_abs()) else {
        return field;
    };
    let (n, d) = (
        i128::from(whole) * i128::from(timebase.den()),
        i128::from(timebase.num()),
    );
    let first = tick_place(timebase, Ratio::ONE);
    let Some(scaled) = round_at(n, d, first) else {
        return field;
    };
    let unit = unit_for(scaled, first, TIME_UNITS);
    for p in (first - 2..=first).rev() {
        let Some(scaled) = round_at(n, d, p) else {
            break;
        };
        if within(scaled, p, whole, timebase) == Some(true) {
            let sign = if ticks < 0 { "-" } else { "" };
            let text = format_scaled(scaled, p, TIME_UNITS, Some(unit));
            return format!("{sign}{}", text.replace('\u{a0}', " "));
        }
    }
    field
}

/// Whether `scaled` × 10^p seconds lies within 0.01 of tick `whole` at `timebase`, as the
/// converter and the merge check it: 100 × |its ticks − whole| ≤ 1, in whole numbers. None past
/// an i128.
fn within(scaled: i128, p: i32, whole: i64, timebase: Ratio) -> Option<bool> {
    let ten = 10i128.checked_pow(p.unsigned_abs())?;
    let (num, den) = (i128::from(timebase.num()), i128::from(timebase.den()));
    // Its ticks are scaled × 10^p × num / den: both sides times den, and times 10^-p where p < 0.
    let (text, tick, bound) = match p >= 0 {
        true => (
            scaled.checked_mul(ten)?.checked_mul(num)?,
            i128::from(whole) * den,
            den,
        ),
        false => (
            scaled.checked_mul(num)?,
            (i128::from(whole) * den).checked_mul(ten)?,
            den.checked_mul(ten)?,
        ),
    };
    Some(text.checked_sub(tick)?.checked_abs()?.checked_mul(100)? <= bound)
}

/// A Time field that reads as no time, by its channel's name in the capture.
pub fn bad_time(name: &str) -> String {
    format!("{name}: a time is ticks, or a decimal with a unit, such as -40 ns or 1.2 ms.")
}

/// What is wrong with the channels a Save takes, each its name in the capture and its name as
/// typed, in order; None where nothing is.
pub fn taken_problem(taken: &[(String, String)]) -> Option<String> {
    if taken.is_empty() {
        return Some("Take at least one channel.".into());
    }
    if let Some((source, _)) = taken.iter().find(|(_, to)| to.is_empty()) {
        return Some(format!("Give {source} a name."));
    }
    let twice = (taken.iter().enumerate())
        .find(|(i, (_, to))| taken[..*i].iter().any(|(_, before)| before == to));
    twice.map(|(_, (_, to))| format!("Two channels are named {to}: each needs its own name."))
}

/// The metadata field's lines, `key = value` each, empty lines passed over; or what is wrong with
/// one.
pub fn meta_of(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut meta = Vec::new();
    for line in text.split('\n') {
        if js_trim(line).is_empty() {
            continue;
        }
        let (k, v) = line
            .split_once('=')
            .map_or(("", ""), |(k, v)| (js_trim(k), js_trim(v)));
        if k.is_empty() || v.is_empty() {
            let line = js_trim(line);
            return Err(format!(
                "Each metadata line is key = value; this one isn't: {line}"
            ));
        }
        meta.push((k.to_owned(), v.to_owned()));
    }
    Ok(meta)
}

/// The merge's list's heading over `n` recordings.
pub fn merging_heading(n: usize) -> String {
    format!("Merging {n} recordings")
}

/// The merge's list's facts: each recording by its name, with one tick of its own, `timebase` its
/// ticks a second and `step` the ticks of it one tick of its finest source spans.
pub fn merging_facts(inputs: &[(&str, Ratio, Ratio)]) -> String {
    let each: Vec<String> = (inputs.iter())
        .map(|(name, timebase, step)| {
            format!("{name}, {}", format_source_interval(1, *timebase, *step))
        })
        .collect();
    format!(
        "On one time axis, each at its own tick: {}.",
        each.join("; ")
    )
}

/// The screen reader's names of a recording's alignment field and its Remove, on its head row.
pub fn align_label(name: &str) -> String {
    format!("Align {name} by")
}

/// What holds a recording there, its clock `drift` off, empty where it isn't.
pub fn hold_label(name: &str, drift: &str) -> String {
    match drift {
        "" => format!("Hold {name} where it is"),
        drift => format!("Hold {name} where it is, its clock {drift}"),
    }
}

pub fn remove_label(name: &str) -> String {
    format!("Remove {name}")
}

/// A recording's name in a merge: `name`, or `name (2)`, `name (3)` and on, the first that none of
/// the recordings already in it, named `names`, has.
pub fn input_name<S: AsRef<str>>(name: &str, names: &[S]) -> String {
    let taken = |n: &str| names.iter().any(|t| t.as_ref() == n);
    let mut unique = name.to_owned();
    let mut n = 2;
    while taken(&unique) {
        unique = format!("{name} ({n})");
        n += 1;
    }
    unique
}

/// The merged recording's name, without .tickwave: the recordings' stems, joined by +.
pub fn merged_name<S: AsRef<str>>(stems: &[S]) -> String {
    let stems: Vec<&str> = stems.iter().map(AsRef::as_ref).collect();
    stems.join("+")
}

/// Files that couldn't be added, `message` saying why.
pub fn not_added(message: &str) -> String {
    format!("That can't be added: {message}")
}

/// A capture to add, as its name has it, that its reader refused.
pub fn unread_to_add(name: &str, message: &str) -> String {
    format!("{name} couldn't be read: {message}")
}

/// A capture to add whose conversion won't open.
pub fn added_unopened(name: &str, message: &str) -> String {
    format!("{name} was converted, but it won't open: {message}")
}

/// Recordings that can't share a time axis.
pub fn not_merged(message: &str) -> String {
    format!("These recordings can't be merged: {message}")
}

/// A channel Save writes: where its data lies, its move, and the span it keeps where it's trimmed.
pub struct Trimmed {
    pub data: Range<i64>,
    pub moved: i64,
    pub keep: Option<Range<i64>>,
}

/// How much of the capture Save writes, where a channel is trimmed: from the first of what the
/// channels keep to the last of it. None where none is trimmed.
pub fn trimmed(channels: &[Trimmed], timebase: Ratio) -> Option<String> {
    channels.iter().find(|c| c.keep.is_some())?;
    let across = |span: &dyn Fn(&Trimmed) -> Range<i64>| {
        let first = channels.iter().map(|c| span(c).start).min()?;
        let last = channels.iter().map(|c| span(c).end).max()?;
        Some(time_of(last.saturating_sub(first), timebase))
    };
    let kept = across(&|c| {
        let of = c.keep.as_ref().unwrap_or(&c.data);
        of.start.saturating_add(c.moved)..of.end.saturating_add(c.moved)
    })?;
    let whole = across(&|c| c.data.clone())?;
    Some(format!("Save writes {kept} of {whole}"))
}

/// The recording's size, and the seconds its conversion or merge took.
pub fn took(size: u64, seconds: f64, merged: bool) -> String {
    let what = if merged { "merged" } else { "converted" };
    let seconds = match seconds < 10.0 {
        true => tenths(seconds),
        false => format!("{}", seconds.round()),
    };
    format!("{}, {what} in {seconds} s", format_bytes(size))
}

/// Of the notes on what is added.
const OTHERS: &str = "Of a recording you add, the notes a program wrote come along. Those written by hand don't, and \
                      nor do its decoders.";

/// What is said under a merge's rows of what waits for its Save: the notes and the persistence views on
/// the recording it began with, by its name.
pub fn coming_along(on: Option<(&str, usize, usize)>) -> String {
    let Some((name, notes, views)) = on.filter(|(_, notes, views)| notes + views > 0) else {
        return OTHERS.to_owned();
    };
    let of = |(n, one): (usize, &str)| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {one}s")),
    };
    let kinds = [(notes, "note"), (views, "persistence view")];
    let kinds: Vec<String> = kinds.into_iter().filter_map(of).collect();
    let (all, comes) = match (notes, views) {
        (1, 0) => ("note".to_owned(), "comes along, and shows"),
        (0, 1) => ("persistence view".to_owned(), "comes along, and shows"),
        _ => (kinds.join(" and "), "come along, and show"),
    };
    format!("The {all} on {name} {comes} again once you've saved. {OTHERS}")
}

/// What a merge carried, left out or renamed, after Save: its notes, which import writes as
/// clauses, each a sentence.
pub fn merge_report(notes: &[String]) -> String {
    let sentence = |note: &String| {
        let mut chars = note.chars();
        let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
        let text = format!("{}{}", first.unwrap_or_default(), chars.as_str());
        match text.ends_with(['.', '!', '?']) {
            true => text,
            false => format!("{text}."),
        }
    };
    notes.iter().map(sentence).collect::<Vec<_>>().join(" ")
}

/// `x`, not negative, to one decimal as the web's `x.toFixed(1)` writes it: rounded from its exact
/// value, a tie taking the larger of the two.
fn tenths(x: f64) -> String {
    // Its decimal places, to 64: rounding that far down can't carry into the first two.
    let exact = format!("{x:.64}");
    let (whole, places) = exact.split_once('.').unwrap_or((&exact, ""));
    let digit = |i: usize| u64::from(places.as_bytes().get(i).map_or(0, |b| b - b'0'));
    let mut tenths = whole.parse::<u64>().unwrap_or(0) * 10 + digit(0);
    if digit(1) >= 5 {
        tenths += 1;
    }
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// How each analog channel is stored: `codes` names each, with the bits of its exact codes, or
/// None where it is stored as floats. Empty where there are none.
pub fn stored(codes: &[(String, Option<u8>)]) -> String {
    let exact: Vec<String> = (codes.iter())
        .filter_map(|(name, bits)| {
            let bits = (*bits)?;
            let unit = if bits == 1 { "bit" } else { "bits" };
            Some(format!("{name} ({bits} {unit})"))
        })
        .collect();
    let floats: Vec<&str> = (codes.iter())
        .filter(|(_, bits)| bits.is_none())
        .map(|(name, _)| name.as_str())
        .collect();
    let are = |n: usize| if n == 1 { "is" } else { "are" };
    let mut said = Vec::new();
    if !exact.is_empty() {
        said.push(format!(
            "{} {} stored exactly, as whole-number codes.",
            listed(&exact),
            are(exact.len())
        ));
    }
    if !floats.is_empty() {
        said.push(format!(
            "{} {} stored as 32-bit floating point, to about 7 significant digits.",
            listed(&floats),
            are(floats.len())
        ));
    }
    said.join(" ")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::Value;

    use super::*;

    fn kind(v: &Value) -> Kind {
        match v.as_str().unwrap() {
            "saleae" => Kind::Saleae,
            "sigrok" => Kind::Sigrok,
            "vcd" => Kind::Vcd,
            "csv" => Kind::Csv,
            other => panic!("no kind {other}"),
        }
    }

    fn timebase(v: &Value) -> Ratio {
        Ratio::new(v["num"].as_u64().unwrap(), v["den"].as_u64().unwrap()).unwrap()
    }

    fn strings(v: &Value) -> Vec<String> {
        (v.as_array().unwrap().iter())
            .map(|s| s.as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn what_comes_along_is_counted_by_its_kinds() {
        let says = |notes, views| {
            let all = coming_along(Some(("a.tickwave", notes, views)));
            all.strip_suffix(OTHERS).unwrap().trim_end().to_owned()
        };
        assert_eq!(
            says(1, 0),
            "The note on a.tickwave comes along, and shows again once you've saved."
        );
        assert_eq!(
            says(0, 1),
            "The persistence view on a.tickwave comes along, and shows again once you've saved."
        );
        assert_eq!(
            says(1, 2),
            "The 1 note and 2 persistence views on a.tickwave come along, and show again once \
             you've saved."
        );
        assert_eq!(says(0, 0), "");
        assert_eq!(coming_along(None), OTHERS);
    }

    /// Every row of testdata/view/capture.json, which site/capture.ts is held to too, those the
    /// web alone meets aside.
    #[test]
    fn the_words_are_the_open_pages() {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/view/capture.json");
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let (mut checked, mut failures) = (0, Vec::new());
        for group in table["tests"].as_array().unwrap() {
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                if row["only"] == "web" {
                    continue;
                }
                let a = &row["args"];
                let s = |k: &str| a[k].as_str().unwrap();
                let b = |k: &str| a[k].as_bool().unwrap();
                let n = |k: &str| a[k].as_u64().unwrap();
                let pairs = |k: &str| -> Vec<(String, Value)> {
                    (a[k].as_array().unwrap().iter())
                        .map(|p| (p[0].as_str().unwrap().to_owned(), p[1].clone()))
                        .collect()
                };
                let got: Value = match row["fn"].as_str().unwrap() {
                    "capture_name" => capture_name(kind(&a["kind"]), s("stem"), s("file")).into(),
                    "capture_facts" => capture_facts(
                        kind(&a["kind"]),
                        n("channels") as usize,
                        &strings(&a["unitless"]),
                    )
                    .into(),
                    "channel_about" => channel_about(b("analog"), a["count"].as_u64()).into(),
                    "derived_about" => {
                        let d: escapement_tickwave_import::derive::Derive =
                            serde_json::from_value(a["derived"].clone()).unwrap();
                        d.about().into()
                    }
                    "recording_about" => {
                        recording_about(b("analog"), a["unit"].as_str().unwrap_or("")).into()
                    }
                    "left_out" => {
                        let skipped: Vec<(String, String)> = (pairs("skipped").into_iter())
                            .map(|(n, why)| (n, why.as_str().unwrap().to_owned()))
                            .collect();
                        left_out(&skipped).into()
                    }
                    "skipped_in" => {
                        let skipped: Vec<(String, String)> = (pairs("skipped").into_iter())
                            .map(|(n, why)| (n, why.as_str().unwrap().to_owned()))
                            .collect();
                        serde_json::json!(skipped_in(&skipped, s("input")))
                    }
                    "notes_in" => {
                        serde_json::json!(notes_in(&strings(&a["notes"]), s("input")))
                    }
                    "beside_facts" => {
                        let skipped: Vec<(String, String)> = (pairs("skipped").into_iter())
                            .map(|(n, why)| (n, why.as_str().unwrap().to_owned()))
                            .collect();
                        beside_facts(&skipped, &strings(&a["notes"])).into()
                    }
                    "no_channels" => no_channels(s("name")).into(),
                    "unread" => unread(kind(&a["kind"]), s("file"), s("message")).into(),
                    "failed" => failed(s("message"), b("merging")).into(),
                    "pass_label" => {
                        let pass = match s("pass") {
                            "check" => Pass::Check,
                            "codes" => Pass::Codes(s("channel")),
                            "encode" => Pass::Encode,
                            "bundle" => Pass::Bundle,
                            other => panic!("[{i}]: no pass {other}"),
                        };
                        pass_label(pass, b("merging")).into()
                    }
                    "pass_count" => pass_count(n("taken"), n("total")).into(),
                    "took" => took(n("size"), a["seconds"].as_f64().unwrap(), b("merged")).into(),
                    "trimmed" => {
                        let channels: Vec<Trimmed> = (a["channels"].as_array().unwrap().iter())
                            .map(|c| {
                                let t = |v: &Value, k: &str| v[k].as_i64().unwrap();
                                let keep = Some(&c["keep"]).filter(|k| !k.is_null());
                                Trimmed {
                                    data: t(c, "start")..t(c, "end"),
                                    moved: t(c, "moved"),
                                    keep: keep.map(|k| t(k, "from")..t(k, "to")),
                                }
                            })
                            .collect();
                        trimmed(&channels, timebase(&a["timebase"])).into()
                    }
                    "merge_report" => merge_report(&strings(&a["notes"])).into(),
                    "stored" => {
                        let codes: Vec<(String, Option<u8>)> = (pairs("codes").into_iter())
                            .map(|(n, bits)| (n, bits.as_u64().map(|b| b as u8)))
                            .collect();
                        stored(&codes).into()
                    }
                    "ticks_of" => match ticks_of(s("text"), timebase(&a["timebase"])) {
                        Ok(Some(t)) => t.into(),
                        Ok(None) => Value::Null,
                        Err(Unreadable) => "unreadable".into(),
                    },
                    "time_of" => {
                        time_of(a["ticks"].as_i64().unwrap(), timebase(&a["timebase"])).into()
                    }
                    "setting_time" => {
                        setting_time(a["ticks"].as_i64().unwrap(), timebase(&a["timebase"])).into()
                    }
                    "bad_time" => bad_time(s("name")).into(),
                    "taken_problem" => {
                        let taken: Vec<(String, String)> = (a["taken"].as_array().unwrap().iter())
                            .map(|t| (t[0].as_str().unwrap().into(), t[1].as_str().unwrap().into()))
                            .collect();
                        taken_problem(&taken).into()
                    }
                    "meta_of" => match meta_of(s("text")) {
                        Ok(meta) => serde_json::json!(meta),
                        Err(refuse) => serde_json::json!({ "refuse": refuse }),
                    },
                    "merging_heading" => merging_heading(n("n") as usize).into(),
                    "merging_facts" => {
                        let inputs: Vec<(String, Ratio, Ratio)> = (a["inputs"].as_array())
                            .unwrap()
                            .iter()
                            .map(|i| {
                                let name = i["name"].as_str().unwrap().to_owned();
                                (name, timebase(&i["timebase"]), timebase(&i["step"]))
                            })
                            .collect();
                        let inputs: Vec<(&str, Ratio, Ratio)> = (inputs.iter())
                            .map(|(n, t, s)| (n.as_str(), *t, *s))
                            .collect();
                        merging_facts(&inputs).into()
                    }
                    "align_label" => align_label(s("name")).into(),
                    "remove_label" => remove_label(s("name")).into(),
                    "input_name" => input_name(s("name"), &strings(&a["names"])).into(),
                    "merged_name" => merged_name(&strings(&a["stems"])).into(),
                    "not_added" => not_added(s("message")).into(),
                    "unread_to_add" => unread_to_add(s("name"), s("message")).into(),
                    "added_unopened" => added_unopened(s("name"), s("message")).into(),
                    "not_merged" => not_merged(s("message")).into(),
                    other => panic!("[{i}]: capture.json has no {other}"),
                };
                if got != row["expect"] {
                    failures.push(format!("{} [{i}]: {got:?}", group["name"]));
                }
                checked += 1;
            }
        }
        assert!(checked >= 126, "{checked} rows");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// `toFixed(1)` at ties and next to them, each as Node writes it: a tie rounds up, a double
    /// just under one rounds down. Round-half-to-even would give 0.2 for 0.25 and 1.2 for 1.25.
    #[test]
    fn tenths_round_as_to_fixed_does() {
        for (x, want) in [
            (0.0, "0.0"),
            (0.05, "0.1"),
            (0.25, "0.3"),
            (0.35, "0.3"),
            (0.75, "0.8"),
            (1.25, "1.3"),
            (9.95, "9.9"),
            (9.96, "10.0"),
            (2.0, "2.0"),
        ] {
            assert_eq!(tenths(x), want, "{x}");
        }
    }
}
