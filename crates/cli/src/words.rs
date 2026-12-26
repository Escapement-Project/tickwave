//! What several commands say of a recording, in the same words.

use std::path::Path;
use std::time::Instant;

use escapement_tickwave_format::header::{Header, SourceHeader};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_import::drift;
use escapement_tickwave_view::readouts::{finest_step, tick_place};
use tracing::{debug, info, warn};

use crate::TARGET;

/// `word` as a line to copy holds it: in quotes where a shell would split or change it.
pub fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "_-./:=,+@%".contains(c);
    match word {
        w if !w.is_empty() && w.chars().all(plain) => w.to_owned(),
        w if cfg!(windows) => format!("\"{}\"", w.replace('"', "\"\"")),
        w => format!("'{}'", w.replace('\'', r"'\''")),
    }
}

/// Every channel's blocks.
pub fn blocks(h: &Header) -> u64 {
    h.channels.iter().map(|c| c.blocks).sum()
}

/// `n` annotations, as a line says them: "1 annotation", "2 annotations".
pub fn annotations(n: u64) -> String {
    match n {
        1 => "1 annotation".into(),
        n => format!("{n} annotations"),
    }
}

/// A tick as seconds, to the decimal place of one tick of the finest source and no further. Ticks
/// where the arithmetic would pass u128.
pub fn seconds(ticks: i64, header: &Header) -> String {
    seconds_at(ticks, header.timebase, &header.sources)
}

/// A tick of a source's own, of `timebase`, as `seconds` says one of the recording's.
pub fn source_seconds(ticks: i64, timebase: Ratio) -> String {
    seconds_at(ticks, timebase, &[])
}

fn seconds_at(ticks: i64, timebase: Ratio, sources: &[SourceHeader]) -> String {
    let (num, den) = (u128::from(timebase.num()), u128::from(timebase.den()));
    let ticks = ticks.max(0) as u128;
    let step = finest_step(timebase, sources);
    let places = (-tick_place(timebase, step)).max(0) as u32;
    let unit = 10u128.pow(places);
    let Some(scaled) = ticks
        .checked_mul(den)
        .and_then(|t| t.checked_mul(unit))
        .and_then(|t| t.checked_mul(2))
        .map(|t| (t + num) / (2 * num))
    else {
        return format!("{ticks} ticks");
    };
    match places {
        0 => format!("{scaled} s"),
        p => format!(
            "{}.{:0width$} s",
            scaled / unit,
            scaled % unit,
            width = p as usize
        ),
    }
}

/// `bytes` as a line says a file's size: "867 bytes", "9 kB", "2.9 MB".
pub fn size(bytes: u64) -> String {
    match bytes as f64 {
        n if n < 1e3 => format!("{bytes} bytes"),
        n if n < 999.5e3 => format!("{:.0} kB", n / 1e3),
        n if n < 999.95e6 => format!("{:.1} MB", n / 1e6),
        n => format!("{:.1} GB", n / 1e9),
    }
}

/// How many channels a recording has, derived ones among them.
pub fn channels_of(h: &Header) -> String {
    match h.channels.len() + h.derived.len() {
        1 => "1 channel".into(),
        n => format!("{n} channels"),
    }
}

/// Says, with --verbose, what `tickwave info` would of the recording written at `path`, and the
/// time that took since `started`.
pub fn say_details(path: &Path, h: &Header, started: Instant) {
    debug!(
        target: TARGET,
        "{}: {} blocks, {} in {:.1} s",
        path.display(),
        blocks(h),
        h.content_id,
        started.elapsed().as_secs_f64()
    );
}

/// The recording each source of a merged one came from: what to call it, and its number as `merge`
/// counts its recordings, from 1, where that is certain.
pub struct Origin {
    pub name: String,
    pub input: Option<usize>,
}

/// Where the sources of the recording `h` describes came from, by its header alone: each by its
/// file, and numbered only where there are two. A merge gives a source to each recording at least,
/// so two came from one each; any more could have come from a merge of merges.
pub fn origins(h: &Header) -> Vec<Origin> {
    (h.sources.iter().enumerate())
        .map(|(i, s)| Origin {
            name: match &s.files[..] {
                [] => s.format.to_string(),
                [only] => only.clone(),
                [first, rest @ ..] => format!("{first} and {} more", rest.len()),
            },
            input: (h.sources.len() == 2).then_some(i + 1),
        })
        .collect()
}

/// A drift as `info` and `verify` state it, `origins` by source: each channel's recording by name,
/// and the `--stretch` that takes the drift away. That is left out where a stretch is stated already,
/// which a merge made again with this one would lose, and where it would say 0.
pub fn describe_drift(h: &Header, d: &drift::Drift, origins: &[Origin]) -> String {
    let of = |p: &drift::Periodic| &origins[p.source as usize];
    let channel = |p: &drift::Periodic| {
        let (name, from) = (&h.channels[p.channel].name, &of(p).name);
        // The source as `info` numbers it, only where the name doesn't tell it from another.
        let alike = origins.iter().filter(|o| o.name == *from).count() > 1;
        let which = if alike || h.sources[p.source as usize].files.is_empty() {
            format!(", source {}", p.source)
        } else {
            String::new()
        };
        format!("{name} ({from}{which})")
    };
    let ppm = format!("{:+.1}", d.ppm);
    let stretched = |p: &drift::Periodic| h.sources[p.source as usize].stretch.is_some();
    let option = match (of(&d.a).input, of(&d.b).input) {
        (Some(a), Some(b))
            if a != b && !stretched(&d.a) && !stretched(&d.b) && ppm[1..] != *"0.0" =>
        {
            format!(", `--stretch {a}={ppm}ppm` in the merge")
        }
        _ => String::new(),
    };
    format!(
        "drift: {} against {}: {ppm} ± {:.1} ppm, the stretch that would make the first tick as the \
         second does{option}; periods {:.6} ms and {:.6} ms over {} and {} rises, {:.1} µs and \
         {:.1} µs rms off a straight line",
        channel(&d.a),
        channel(&d.b),
        d.ppm_se,
        d.a.period * 1e3,
        d.b.period * 1e3,
        d.a.rises,
        d.b.rises,
        d.a.rms * 1e6,
        d.b.rms * 1e6,
    )
}

/// `names` as a line lists them: the first few, and how many more.
pub fn listed(names: &[String]) -> String {
    const SHOWN: usize = 8;
    let shown = names[..names.len().min(SHOWN)].join(", ");
    match names.len().saturating_sub(SHOWN) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// `names` as an error says what there is, for one asked for that isn't there: the first 40, and how
/// many more.
pub fn there_are(names: &[&str]) -> String {
    const SHOWN: usize = 40;
    let shown = &names[..names.len().min(SHOWN)];
    match names.len() - shown.len() {
        0 => format!("{shown:?}"),
        more => format!("{shown:?} and {more} more"),
    }
}

/// What repair or a re-cut says of what it wrote again: each annotation line it left out, as it
/// would not resolve, what it carried that this version doesn't know, by generator, the samples it
/// left out of a derived channel's operand, as the other holds none beside them, and what the
/// hand-written file of a cut-off recording's bundle held, which the copy doesn't.
pub struct Rewritten {
    pub left_out: Vec<String>,
    pub carried: Vec<String>,
    pub trimmed: Vec<String>,
    pub hand_written: Vec<String>,
}

impl Rewritten {
    pub fn report(&self) {
        for why in &self.left_out {
            warn!(target: TARGET, "left out an annotation that would not resolve: {why}");
        }
        for what in &self.carried {
            info!(target: TARGET, "{what}");
        }
        for what in &self.trimmed {
            warn!(target: TARGET, "{what}");
        }
        if !self.hand_written.is_empty() {
            warn!(
                target: TARGET,
                "left out what the bundled hand-written file holds: {}",
                listed(&self.hand_written)
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_list_of_names_is_cut_and_says_so() {
        assert_eq!(there_are(&["A", "B"]), r#"["A", "B"]"#);
        assert!(there_are(&["A"; 40]).ends_with(r#""A"]"#));
        let cut = there_are(&["A"; 42]);
        assert!(cut.ends_with(r#""A"] and 2 more"#), "{cut}");
        assert_eq!(cut.matches("\"A\"").count(), 40);
    }

    #[test]
    fn a_size_takes_the_unit_it_reads_shortest_in() {
        for (bytes, said) in [
            (0, "0 bytes"),
            (999, "999 bytes"),
            (1_000, "1 kB"),
            (18_376, "18 kB"),
            (999_499, "999 kB"),
            (999_500, "1.0 MB"),
            (2_940_000, "2.9 MB"),
            (999_949_999, "999.9 MB"),
            (999_950_000, "1.0 GB"),
        ] {
            assert_eq!(size(bytes), said);
        }
    }
}
