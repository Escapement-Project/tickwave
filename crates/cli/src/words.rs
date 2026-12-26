//! What several commands say of a recording, in the same words.

use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use escapement_tickwave_format::header::{Header, SourceHeader};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_import::drift;
use escapement_tickwave_view::ChannelInfo;
use escapement_tickwave_view::readouts::{
    MINUS, NBSP, TIME_UNITS, Unit, finest_step, format_count, format_scaled, format_value,
    rational, round_at, tick_place,
};
use escapement_tickwave_view::time::{parse_time, to_ticks};
use serde::Serialize;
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

/// A path as a command takes it: one named as an option is would be read as that.
pub fn as_argument(path: &Path) -> String {
    let file = path.to_string_lossy();
    match file.starts_with('-') {
        true => format!("./{file}"),
        false => file.into_owned(),
    }
}

/// Whether a terminal takes `c` for more than a character to show: a control character, or one that
/// changes the order of what's beside it.
fn acts(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Whether a line to copy can hold `text`: a name that `acts` on a terminal has no place in one.
pub fn pastes(text: &str) -> bool {
    !text.chars().any(acts)
}

/// `text` with every character that `acts` written as an escape.
pub fn shown(text: &str) -> String {
    text.chars()
        .map(|c| match acts(c) {
            true => format!("\\u{{{:x}}}", u32::from(c)),
            false => c.into(),
        })
        .collect()
}

/// `what` as one object on a line. A name's characters that would act on a terminal are escaped.
pub fn json(what: &impl Serialize) -> Result<String> {
    let mut text = serde_json::to_string(what)?;
    // serde_json escapes the ones below a space, and the rest are from 0x7f on.
    if text.bytes().all(|b| b < 0x7f) {
        text.push('\n');
        return Ok(text);
    }
    let mut out = String::new();
    for c in text.chars() {
        match acts(c) {
            true => out += &format!("\\u{:04x}", u32::from(c)),
            false => out.push(c),
        }
    }
    out.push('\n');
    Ok(out)
}

/// How the times of a recording read. A place is in one unit throughout, so two of them compare at a
/// glance, and a length is in the unit that suits it.
#[derive(Clone, Debug)]
pub struct Clock {
    timebase: Ratio,
    unit: &'static Unit,
}

impl Clock {
    /// For a recording `length` ticks long: its places are in the largest unit it holds ten of.
    pub fn new(timebase: Ratio, length: i64) -> Self {
        let seconds = length as f64 * timebase.den() as f64 / timebase.num() as f64;
        let holds_ten = |u: &&Unit| seconds >= 10.0 * 10f64.powi(u.exp);
        let unit = TIME_UNITS.iter().find(holds_ten);
        let unit = unit.or(TIME_UNITS.last().filter(|_| length > 0));
        Self {
            timebase,
            unit: unit.unwrap_or(&TIME_UNITS[0]),
        }
    }

    /// `ticks` in seconds, to the digit at `place`, a 0 there too.
    fn write(&self, ticks: f64, place: i32, unit: Option<&Unit>) -> String {
        let scaled = rational(ticks).and_then(|(n, d)| {
            let n = n.checked_mul(self.timebase.den().into())?;
            round_at(n, d.checked_mul(self.timebase.num().into())?, place)
        });
        match scaled {
            Some(scaled) => typed(&format_scaled(scaled, place, TIME_UNITS, unit)),
            None => format!("{ticks} ticks"),
        }
    }

    /// A place, to the digit of one tick of its source, `step` of the recording's, or to the first one
    /// after it that reads back as `tick`: `--window` and `--at` take it as it is.
    pub fn at(&self, tick: i64, step: Ratio) -> String {
        let to = |place| trimmed(&self.write(tick as f64, place, Some(self.unit)));
        let reads_back = |text: &String| {
            parse_time(text).and_then(|t| to_ticks(&t, self.timebase)) == Some(tick)
        };
        let finest = tick_place(self.timebase, Ratio::ONE);
        let places = (finest..=tick_place(self.timebase, step)).rev();
        (places.map(to).find(reads_back)).unwrap_or_else(|| to(finest))
    }

    /// `at`, to as many digits as every other place, for a column.
    pub fn column(&self, tick: i64) -> String {
        let place = tick_place(self.timebase, Ratio::ONE);
        self.write(tick as f64, place, Some(self.unit))
    }

    /// A window as `--window` takes it, with nothing a shell would part.
    pub fn window(&self, from: i64, to: i64) -> String {
        let at = |tick| self.at(tick, Ratio::ONE).replace(' ', "");
        format!("{}..{}", at(from), at(to))
    }

    /// How long something lasts, to four figures and no finer than one tick of its source.
    pub fn long(&self, ticks: f64, step: Ratio) -> String {
        let place = self.four_figures(ticks);
        trimmed(&self.write(ticks, place.max(tick_place(self.timebase, step)), None))
    }

    /// How long one of the recording's ticks is, to four figures.
    pub fn tick(&self) -> String {
        trimmed(&self.write(1.0, self.four_figures(1.0), None))
    }

    /// The place of the fourth figure of `ticks` in seconds.
    fn four_figures(&self, ticks: f64) -> i32 {
        let seconds = ticks * self.timebase.den() as f64 / self.timebase.num() as f64;
        match seconds == 0.0 {
            true => i32::MIN,
            false => seconds.abs().log10().floor() as i32 - 3,
        }
    }

    /// From one length to another, or the one where they read the same.
    pub fn between(&self, least: f64, most: f64, step: Ratio) -> String {
        let (a, b) = (self.long(least, step), self.long(most, step));
        match a == b {
            true => a,
            false => format!("{a} to {b}"),
        }
    }
}

/// The tick from `least` to `most` that reads the shortest: a multiple of the largest power of ten there.
pub fn roundest(least: i64, most: i64) -> i64 {
    let powers = (0..=18).rev().map(|p| 10i64.pow(p));
    let above = powers.filter_map(|p| match least.rem_euclid(p) {
        0 => Some(least),
        past => least.checked_add(p - past),
    });
    let mut above = above.filter(|t| (least..=most).contains(t));
    above.next().unwrap_or(least)
}

/// `x` to `n` figures.
pub fn figures(x: f64, n: i32) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let by = 10f64.powi(n - 1 - x.abs().log10().floor() as i32);
    (x * by).round() / by
}

/// A readout as text to paste: spaces and signs a keyboard has, and no zeros that say nothing.
fn plain(readout: &str) -> String {
    trimmed(&typed(readout))
}

/// A readout with the spaces and signs a keyboard has.
fn typed(readout: &str) -> String {
    readout
        .replace(NBSP, " ")
        .replace(MINUS, "-")
        .replace(['µ', 'μ'], "u")
}

/// A number and its unit with no zeros that say nothing.
fn trimmed(text: &str) -> String {
    let (number, unit) = text.split_once(' ').unwrap_or((text, ""));
    let number = match number.contains('.') {
        true => number.trim_end_matches('0').trim_end_matches('.'),
        false => number,
    };
    match unit {
        "" => number.to_owned(),
        unit => format!("{number} {unit}"),
    }
}

/// A channel's values: the unit, the step from one to the next, and the figures it states.
#[derive(Clone, Debug, Default)]
pub struct Values {
    pub unit: String,
    pub step: Option<f64>,
    pub significant: Option<u32>,
}

impl Values {
    pub fn of(channel: &ChannelInfo) -> Self {
        Self {
            unit: channel.unit.clone(),
            step: channel.resolution.map(|r| r.step()),
            significant: channel.significant.map(u32::from),
        }
    }

    pub fn say(&self, value: f64) -> String {
        if self.unit.is_empty() {
            return format!("{}", figures(value, 4));
        }
        let said = format_value(value, self.step, &self.unit, self.significant);
        said.map_or("no number".into(), |v| shown(&plain(&v)))
    }
}

pub fn count(n: u64) -> String {
    format_count(i64::try_from(n).unwrap_or(i64::MAX))
}

/// `n` of `what`, which takes an s where there are more: "1 edge", "2 edges".
pub fn many(n: u64, what: &str) -> String {
    match n {
        1 => format!("1 {what}"),
        n => format!("{} {what}s", count(n)),
    }
}

/// A share of 1, to three figures. Only all of it reads as 100 %, and only none as 0 %.
pub fn percent(share: f64) -> String {
    let percent = 100.0 * share;
    if percent > 0.0 && percent < 0.01 {
        return "under 0.01 %".into();
    }
    if (99.995..100.0).contains(&percent) {
        return "over 99.99 %".into();
    }
    let near_all = percent > 99.0 && percent < 100.0;
    format!("{} %", figures(percent, if near_all { 4 } else { 3 }))
}

/// Names as a line lists them: "A", "A and B", "A, B and C", at most `most` of them.
pub fn all_of(names: &[String], most: usize) -> String {
    let left = names.len().saturating_sub(most);
    let (last, rest) = match (&names[..names.len() - left], left) {
        ([], _) => return String::new(),
        (shown, 0) => shown
            .split_last()
            .map(|(l, r)| (l.clone(), r.to_vec()))
            .unwrap(),
        (shown, left) => (format!("{left} more"), shown.to_vec()),
    };
    match rest.is_empty() {
        true => last,
        false => format!("{} and {last}", rest.join(", ")),
    }
}

/// Every channel's blocks.
pub fn blocks(h: &Header) -> u64 {
    h.channels.iter().map(|c| c.blocks).sum()
}

/// `n` of what one of is `one`, as a line says it: "1 channel", "2 channels".
pub fn number_of(n: u64, one: &str, many: &str) -> String {
    match n {
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

/// `n` annotations, as a line says them.
pub fn annotations(n: u64) -> String {
    number_of(n, "annotation", "annotations")
}

/// Writes a line to standard error, or nothing where nobody reads it any more: `eprintln!` panics then,
/// and the exit status would no longer say how it went.
pub fn complain(line: impl std::fmt::Display) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "{line}");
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

/// `seconds` of a recording that ticks at `timebase` and has these `sources`.
pub fn seconds_at(ticks: i64, timebase: Ratio, sources: &[SourceHeader]) -> String {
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
    let n = h.channels.len() + h.derived.len();
    number_of(n as u64, "channel", "channels")
}

/// Says, with --verbose, what `tickwave info` would of the recording written at `path`, and the
/// time that took since `started`.
pub fn say_details(path: &Path, h: &Header, started: Instant) {
    debug!(
        target: TARGET,
        "{}: {}, {} in {:.1} s",
        path.display(),
        number_of(blocks(h), "block", "blocks"),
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

    fn hz(n: u64, d: u64) -> Ratio {
        Ratio::new(n, d).unwrap()
    }

    /// A slower source's place too, whose own digit isn't always enough in a faster recording.
    #[test]
    fn a_slower_sources_place_reads_back_as_its_tick() {
        for (timebase, step) in [
            (hz(12_000_000_000, 1), hz(125, 1)),
            (hz(3_000_000_000, 1), hz(125, 1)),
            (hz(7_000_000_000, 1), hz(1_000_000, 1)),
            (hz(1_000_000_000, 1), hz(1000, 1)),
            (hz(1_000_000_000, 1), hz(1_000_050, 1_000_000)),
        ] {
            let clock = Clock::new(timebase, 90_000_000_000);
            for k in (0..500).map(|k| k * 7919) {
                let tick = (k as f64 * step.num() as f64 / step.den() as f64).round() as i64;
                let at = clock.at(tick, step);
                let read = to_ticks(&parse_time(&at).unwrap(), timebase);
                assert_eq!(read, Some(tick), "{at} at {timebase:?}");
            }
        }
        // Where the source's own digit is enough, there's no other.
        let clock = Clock::new(hz(1_000_000_000, 1), 90_000_000);
        assert_eq!(clock.at(12_345_000, hz(1000, 1)), "12.345 ms");
    }

    /// Whatever the timebase, a place reads back as the tick it was written from.
    #[test]
    fn a_place_reads_back_as_its_tick() {
        for timebase in [
            hz(1_000_000_000, 1),
            hz(24_000_000, 1),
            hz(3_000_000, 7),
            hz(1, 1),
        ] {
            for length in [20, 9_999, 10_000_000, 3_000_000_000_000] {
                let clock = Clock::new(timebase, length);
                for tick in [0, 1, 7, length / 3, length - 1, length] {
                    let at = clock.at(tick, Ratio::ONE);
                    let back = to_ticks(&parse_time(&at).unwrap(), timebase);
                    assert_eq!(back, Some(tick), "{at} at {timebase:?}");
                }
            }
        }
    }

    #[test]
    fn a_time_has_the_digits_of_its_source_and_no_more() {
        let clock = Clock::new(hz(1_000_000_000, 1), 8_000_000_000);
        assert_eq!(clock.at(1_039_388_373, Ratio::ONE), "1039.388373 ms");
        assert_eq!(clock.at(1_039_388_370, hz(10, 1)), "1039.38837 ms");
        assert_eq!(clock.at(1_039_388_300, hz(10, 1)), "1039.3883 ms");
        assert_eq!(clock.at(30_000_000, Ratio::ONE), "30 ms");
        assert_eq!(clock.column(30_000_000), "30.000000 ms");
        assert_eq!(clock.long(8_586.3, Ratio::ONE), "8.586 us");
        assert_eq!(clock.long(8_586.3, hz(10, 1)), "8.59 us");
        assert_eq!(clock.long(1_844_874.0, Ratio::ONE), "1.845 ms");
        assert_eq!(clock.long(0.0, Ratio::ONE), "0 ns");
        assert_eq!(clock.tick(), "1 ns");
        assert_eq!(Clock::new(hz(96_000_000, 1), 1000).tick(), "10.42 ns");
        assert_eq!(clock.between(123.8, 124.2, Ratio::ONE), "124 ns");
        assert_eq!(clock.window(30_000_000, 30_000_500), "30ms..30.0005ms");
    }

    #[test]
    fn a_window_chosen_here_starts_and_ends_at_round_times() {
        assert_eq!(roundest(29_178_259, 29_612_345), 29_200_000);
        assert_eq!(roundest(0, 123), 0);
        assert_eq!(roundest(1_039_217_348, 1_039_217_348), 1_039_217_348);
        assert_eq!(roundest(7, 9), 7);
    }

    #[test]
    fn a_share_reads_as_all_or_none_only_where_it_is() {
        for (share, said) in [
            (0.0, "0 %"),
            (0.00001, "under 0.01 %"),
            (0.0775, "7.75 %"),
            (0.8912, "89.1 %"),
            (0.99934, "99.93 %"),
            (0.99999, "over 99.99 %"),
            (1.0, "100 %"),
        ] {
            assert_eq!(percent(share), said);
        }
    }

    #[test]
    fn a_name_cannot_act_on_the_terminal() {
        assert_eq!(
            shown("A\u{1b}[2J\u{9b}B\u{202e}\n"),
            "A\\u{1b}[2J\\u{9b}B\\u{202e}\\u{a}"
        );
        assert_eq!(shown("Größe µ 温度"), "Größe µ 温度");
    }

    #[test]
    fn names_are_listed_as_a_sentence_has_them() {
        let names = ["A", "B", "C", "D"].map(String::from);
        assert_eq!(all_of(&names[..1], 3), "A");
        assert_eq!(all_of(&names[..2], 3), "A and B");
        assert_eq!(all_of(&names[..3], 3), "A, B and C");
        assert_eq!(all_of(&names, 3), "A, B, C and 1 more");
    }
}
