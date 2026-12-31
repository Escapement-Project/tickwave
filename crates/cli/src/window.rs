//! The part of a recording a command works on: `--window`, `--at` and `--around`, and the times they
//! take. Each command that has them has these, so what one of them reads they all do. Start at
//! `Window`.

use std::ops::Range;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::Header;
use escapement_tickwave_view::time::{TimeSpec, parse_time, to_ticks};

use crate::input::Data;
use crate::recording::is_recording;
use crate::sidecar::{self, Note};
use crate::words::{quoted, seconds};

/// The options as they're given, before there is a recording to read them against.
#[derive(Clone, Debug, clap::Args)]
pub struct Window {
    /// Only this part of the recording, as START..END: both in ticks or both with a unit, such as
    /// 8ms..27ms. An end left out is the recording's own. Or @ID: from where a note of the sidecar
    /// starts to where it ends.
    #[arg(
        long,
        value_name = "START..END|@ID",
        value_parser = Span::read,
        allow_hyphen_values = true,
        conflicts_with = "at"
    )]
    window: Option<Span>,
    /// Only the one tick at this time, such as 8.6ms, or where the note @ID starts. --around takes in
    /// what's either side of it.
    #[arg(long, value_name = "TIME|@ID", value_parser = At::read, allow_hyphen_values = true)]
    at: Option<At>,
    /// From how long before --at to how long after it, such as -120ns..120ns.
    #[arg(
        long,
        value_name = "-BEFORE..AFTER",
        value_parser = around,
        allow_hyphen_values = true,
        requires = "at"
    )]
    around: Option<Ends>,
}

/// As `Window`, for a command that reads a sidecar only to find the note that @ID names.
#[derive(Clone, Debug, clap::Args)]
pub struct NotedWindow {
    #[command(flatten)]
    window: Window,
    /// The sidecar to look for @ID in, by its hand-written TOML file. Without it, the one beside the
    /// recording, or else the one the recording bundles.
    #[arg(long, value_name = "FILE")]
    sidecar: Option<PathBuf>,
}

/// Where a note goes: a span, or one place.
#[derive(Clone, Debug, clap::Args)]
pub struct Place {
    /// The part of the recording it's about, as START..END: both in ticks or both with a unit, such
    /// as 8ms..27ms. An end left out is the recording's own. Or @ID: from where another note of the
    /// sidecar starts to where it ends.
    #[arg(
        long,
        value_name = "START..END|@ID",
        value_parser = Span::read,
        allow_hyphen_values = true,
        conflicts_with = "at"
    )]
    window: Option<Span>,
    /// The one time it's about, such as 8.6ms, or where another note, @ID, starts.
    #[arg(long, value_name = "TIME|@ID", value_parser = At::read, allow_hyphen_values = true)]
    at: Option<At>,
}

/// From one time to another. An end left out is the recording's own.
type Ends = (Option<TimeSpec>, Option<TimeSpec>);

/// What `--window` takes.
#[derive(Clone, Debug, PartialEq)]
enum Span {
    Times(Ends),
    Note(String),
}

/// What `--at` takes, and `render --cursor`.
#[derive(Clone, Debug, PartialEq)]
pub enum At {
    Time(TimeSpec),
    Note(String),
}

impl Span {
    fn read(text: &str) -> Result<Self, String> {
        match noted(text)? {
            Some(id) => Ok(Self::Note(id)),
            None => ends(
                text,
                "START..END, both in ticks or both with a unit, such as 0ms..5ms, or a note's @ID",
            )
            .map(Self::Times),
        }
    }
}

impl At {
    /// Its tick in the recording `h` describes, asked for by `option`. `note` finds a note, which is
    /// where it starts.
    pub fn of(
        &self,
        h: &Header,
        option: &str,
        note: impl FnOnce(&str) -> Result<Note>,
    ) -> Result<i64> {
        match self {
            Self::Time(t) => ticks_of(t, h, option),
            Self::Note(id) => Ok(note(id)?.start),
        }
    }

    pub fn read(text: &str) -> Result<Self, String> {
        match noted(text)? {
            Some(id) => Ok(Self::Note(id)),
            None => time(text).map(Self::Time).ok_or_else(|| {
                "expected a time, in ticks or with a unit, such as 8.6ms, or a note's @ID".into()
            }),
        }
    }
}

/// The id of the note that `text` names, where it names one. An id may hold two dots.
fn noted(text: &str) -> Result<Option<String>, String> {
    match text.trim().strip_prefix('@') {
        Some("") => Err("a note is named by its id, as @ID".into()),
        id => Ok(id.map(Into::into)),
    }
}

/// A time: a whole number of ticks, or a decimal with its unit. A sign may come first, and the 0
/// before a point may be left out.
fn time(text: &str) -> Option<TimeSpec> {
    // The sign that the viewers' readouts have.
    let text = text.trim().replace('\u{2212}', "-");
    let (sign, size) = match text.strip_prefix(['+', '-']) {
        Some(size) => (if text.starts_with('-') { "-" } else { "" }, size),
        None => ("", &*text),
    };
    if size.starts_with(['+', '-']) {
        return None;
    }
    if !size.is_empty() && size.bytes().all(|b| b.is_ascii_digit()) {
        return format!("{sign}{size}").parse().ok().map(TimeSpec::Ticks);
    }
    let zero = if size.starts_with('.') { "0" } else { "" };
    parse_time(&format!("{sign}{zero}{size}"))
}

/// Two times with two dots between them. `form` says what is wanted, for one that isn't.
fn ends(text: &str, form: &str) -> Result<Ends, String> {
    // A third dot would read as the point of a time below 1.
    if text.contains("...") {
        return Err("a span has two dots, and a time below 1 takes its 0, as 0..0.5ms".into());
    }
    let expected = || format!("expected {form}");
    let (from, to) = text.split_once("..").ok_or_else(expected)?;
    let end = |text: &str| match text.trim() {
        "" => Ok(None),
        text => time(text).map(Some).ok_or_else(expected),
    };
    let ends = (end(from)?, end(to)?);
    match &ends {
        (Some(TimeSpec::Ticks(n)), Some(TimeSpec::Seconds(_)))
        | (Some(TimeSpec::Seconds(_)), Some(TimeSpec::Ticks(n)))
            if *n != 0 =>
        {
            Err(expected())
        }
        _ => Ok(ends),
    }
}

/// `--around`'s two ends: the first no later than the place itself, the second no sooner.
fn around(text: &str) -> Result<Ends, String> {
    let form = "-BEFORE..AFTER, both in ticks or both with a unit, such as -120ns..120ns";
    let ends = ends(text, form)?;
    let sign = |t: &TimeSpec| match t {
        TimeSpec::Ticks(n) => n.signum(),
        TimeSpec::Seconds(s) if s.mantissa < 0.into() => -1,
        TimeSpec::Seconds(s) => i64::from(s.mantissa > 0.into()),
    };
    match (&ends.0, &ends.1) {
        (Some(from), _) if sign(from) > 0 => Err("it starts after --at: give it a -".into()),
        (_, Some(to)) if sign(to) < 0 => Err("it ends before --at".into()),
        _ => Ok(ends),
    }
}

impl Window {
    /// Whether a note's id is in it.
    fn names_a_note(&self) -> bool {
        matches!(self.window, Some(Span::Note(_))) || matches!(self.at, Some(At::Note(_)))
    }

    /// On the axis of the recording `h` describes, with some of the recording in it, and None where
    /// nothing was given. It may go past the recording's ends: `within` cuts it. `note` finds a note.
    pub fn of(
        &self,
        h: &Header,
        note: impl FnOnce(&str) -> Result<Note>,
    ) -> Result<Option<Range<i64>>> {
        let (option, (from, to)) = match (&self.window, &self.at) {
            (Some(Span::Times(ends)), _) => ("--window", ticks(ends, h, "--window")?),
            (Some(Span::Note(id)), _) => ("--window", length_of(id, note(id)?, h)?),
            (None, Some(at)) => self.about(at.of(h, "--at", note)?, h)?,
            (None, None) => return Ok(None),
        };
        let (start, end) = (from.unwrap_or(i64::MIN), to.unwrap_or(i64::MAX));
        ensure!(
            start != end,
            "{option} {start}..{end}: the window holds no time, both its ends at tick {start}"
        );
        ensure!(
            start < end,
            "{option} {start}..{end}: it ends before it starts, in ticks"
        );
        some_in(option, start..end, h.length, || seconds(h.length, h))?;
        Ok(Some(from.unwrap_or(0)..to.unwrap_or(h.length)))
    }

    /// `--around` of tick `at`, or the tick alone.
    fn about(&self, at: i64, h: &Header) -> Result<(&'static str, Ticks)> {
        let Some(around) = &self.around else {
            return Ok(("--at", (Some(at), Some(at.saturating_add(1)))));
        };
        let (from, to) = ticks(around, h, "--around")?;
        let moved = |by: i64| at.saturating_add(by);
        Ok(("--around", (from.map(moved), to.map(moved))))
    }
}

impl Place {
    pub fn is_given(&self) -> bool {
        self.window.is_some() || self.at.is_some()
    }

    /// As `Window::of`, a time with no end.
    pub fn of(&self, h: &Header, note: impl FnOnce(&str) -> Result<Note>) -> Result<Option<Note>> {
        let window = Window {
            window: self.window.clone(),
            at: self.at.clone(),
            around: None,
        };
        let span = window.of(h, note)?;
        Ok(span.map(|span| Note {
            start: span.start,
            end: self.at.is_none().then_some(span.end),
        }))
    }
}

impl NotedWindow {
    /// Whether it takes a sidecar to say where it is.
    pub fn names_a_note(&self) -> bool {
        self.window.names_a_note()
    }

    /// `Window::of` the recording at `path`, whose bytes are `file` and whose footer is `footer`.
    pub fn of(&self, path: &Path, file: &Data, footer: &Footer) -> Result<Option<Range<i64>>> {
        ensure!(
            self.sidecar.is_none() || self.window.names_a_note(),
            "--sidecar is where @ID is looked for, and neither --window nor --at has one"
        );
        self.window.of(&footer.header, |id| {
            let sidecar = match &self.sidecar {
                None if is_recording(path) => sidecar::found(path),
                given => given.clone(),
            };
            let files = match &sidecar {
                Some(s) => sidecar::read_sidecar(s)?,
                None => Vec::new(),
            };
            let given = sidecar.as_deref().map(|s| (s, &files));
            if let Some((s, files)) = given {
                sidecar::say_later(s, files);
            }
            sidecar::note(path, &mut file.try_clone()?, footer, given, id)
        })
    }
}

/// Refuses a `span` that has none of a recording `length` ticks long, which `is` says as a time.
pub fn some_in(
    option: &str,
    span: Range<i64>,
    length: i64,
    is: impl FnOnce() -> String,
) -> Result<()> {
    ensure!(
        span.end > 0 && span.start < length.max(1),
        "{option}: none of the recording is in it. It runs from 0 to {}",
        is()
    );
    Ok(())
}

/// `window`, or all there is, cut to a recording `length` ticks long.
pub fn within(window: Option<Range<i64>>, length: i64) -> Range<i64> {
    window.map_or(0..length, |w| w.start.max(0)..w.end.min(length))
}

/// `Ends` in a recording's ticks.
type Ticks = (Option<i64>, Option<i64>);

fn ticks((from, to): &Ends, h: &Header, option: &str) -> Result<Ticks> {
    let end = |t: &Option<TimeSpec>| t.as_ref().map(|t| ticks_of(t, h, option)).transpose();
    Ok((end(from)?, end(to)?))
}

fn ticks_of(time: &TimeSpec, h: &Header, option: &str) -> Result<i64> {
    to_ticks(time, h.timebase)
        .with_context(|| format!("{option}: a time too long to count in this recording's ticks"))
}

/// From where note `id` starts to where it ends.
fn length_of(id: &str, note: Note, h: &Header) -> Result<Ticks> {
    match note.end.filter(|&end| end > note.start) {
        Some(end) => Ok((Some(note.start), Some(end))),
        None => bail!(
            "--window: the note {id:?} is one place, at {}, and has no end. To see what's around it: \
             --at {} --around -1000..1000",
            seconds(note.start, h),
            quoted(&format!("@{id}"))
        ),
    }
}

#[cfg(test)]
mod tests {
    use escapement_tickwave_view::time::parse_span;

    use super::*;

    /// What a viewer reads as a span reads here as the same.
    #[test]
    fn a_span_the_viewers_take_is_taken_alike() {
        let parts = [
            "0",
            "7",
            "12.5",
            ".5",
            "5.",
            "-",
            "+",
            "..",
            ".",
            " ",
            "\u{feff}",
            "ms",
            "us",
            "µs",
            "s",
            "x",
            "9007199254740991",
            "9007199254740992",
        ];
        let mut any = 1u64;
        let mut next = |below: usize| {
            any = any.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (any >> 33) as usize % below
        };
        let (mut taken, mut more) = (0, 0);
        for _ in 0..400_000 {
            let mut text = String::new();
            for _ in 0..3 + next(7) {
                text += parts[next(parts.len())];
            }
            match (parse_span(&text), ends(&text, "")) {
                (Some(span), read) => {
                    assert_eq!(read, Ok((Some(span.start), Some(span.end))), "{text:?}");
                    taken += 1;
                }
                (None, Ok(_)) => more += 1,
                (None, Err(_)) => {}
            }
        }
        assert!(taken > 300 && more > 300, "{taken} and {more}");
    }
}
