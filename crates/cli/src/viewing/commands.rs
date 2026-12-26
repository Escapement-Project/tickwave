//! The commands that go on from what a view shows: those that decode it with its settings as they are,
//! and those that ask more of the channels in it. Each is a line to run as it's written.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use escapement_tickwave_view::{ChannelInfo, ChannelKind, Recording};
use escapement_tickwave_viewing::{Span, Viewing};

use super::plain;
use crate::look::Opened;
use crate::question::{Which, as_picked};
use crate::recording::is_recording;
use crate::words::quoted;

/// The most channels to list the edges of: a row says one edge, so more of them say little.
const EDGES_OF: usize = 8;

/// The commands for the item or the span selected, else the window. None for a recording that no command
/// can open.
pub fn commands(v: &Viewing) -> String {
    let Some(path) = v.recording.path.as_deref().filter(|_| v.recording.saved) else {
        return String::new();
    };
    // A name that isn't text, or that a terminal would act on, has no command that names it.
    if plain(path) != path || path.contains('\u{fffd}') {
        return String::new();
    }
    let ends = ends(v);
    let decode = v.recipe.as_ref().map(|_| decode(path, ends));
    let ask = (v.persistence.is_none()).then(|| ask(v, path, ends));
    [decode, ask.flatten()].into_iter().flatten().collect()
}

type Ends = (Option<i64>, Option<i64>);

/// From where to where they go. None at an end that the recording's own stands for, and at both for a
/// persistence view, whose times are no recording's.
fn ends(v: &Viewing) -> Ends {
    let item = (v.item.as_ref()).and_then(|i| Some((i.start.as_ref()?.tick, i.end.as_ref())));
    let span = |s: &Span| (s.start.tick, Some(s.end.tick));
    match (&v.selection, item) {
        _ if v.persistence.is_some() => (None, None),
        (Some(selection), _) => some_from(span(selection)),
        (None, Some((start, end))) => some_from((start, end.map(|end| end.tick))),
        (None, None) => some_from(span(&v.window)),
    }
}

/// `--from` and `--to` for the items on `start` to `end`: a command takes those that end after
/// one and start before the other, so a point's reach a tick either side of it.
fn some_from((start, end): (i64, Option<i64>)) -> Ends {
    match end {
        Some(end) if end == start => (Some(start.saturating_sub(1)), end.checked_add(1)),
        end => (Some(start), end),
    }
}

fn decode(path: &str, (from, to): Ends) -> String {
    let path = quoted(path);
    let mut decode = String::from("tickwave decode --json --recipe shown.toml");
    if let Some(from) = from {
        let _ = write!(decode, " --from={from}");
    }
    if let Some(to) = to {
        let _ = write!(decode, " --to={to}");
    }
    format!(
        "\n  To decode what it shows:\n    tickwave viewing --recipe {path} > shown.toml\n    \
         {decode} {path}\n"
    )
}

/// What each of the channels shown does there, their edges, the first one's periods, and a drawing: those
/// that have an answer. None where the file isn't what the view shows any more, or none of it is there.
fn ask(v: &Viewing, path: &str, (from, to): Ends) -> Option<String> {
    let rec = as_shown(v, Path::new(path))?;
    let (from, to) = (from.unwrap_or(0), to.unwrap_or(rec.length()));
    if from >= to || to <= 0 || from >= rec.length() {
        return None;
    }
    let shown = answering(v, &rec);
    if shown.is_empty() {
        return None;
    }
    let digital = shown.iter().filter(|c| c.kind == ChannelKind::Digital);
    let edges: Vec<String> = digital
        .clone()
        .take(EDGES_OF)
        .map(|c| as_picked(&c.name, Which::Edge))
        .collect();
    let periods = digital.take(1).map(|c| as_picked(&c.name, Which::Rise));
    let names: Vec<String> = shown.iter().map(|c| c.name.clone()).collect();
    let drawn: Vec<String> = names.iter().map(|n| format!("--channel={n}")).collect();
    // With no name, `look` has them all.
    let looked = match names.len() == rec.channels().len() {
        true => vec![],
        false => names,
    };

    let mut said = format!("\n  To ask more of ticks {from} to {to}:\n");
    let mut line = |command: &str, options: &[String], names: &[String]| {
        let dashes = match names.iter().any(|n| n.starts_with('-')) {
            true => " --",
            false => "",
        };
        let options = words(options);
        let names = words(names);
        let _ = writeln!(
            said,
            "    tickwave {command} --window {from}..{to}{options}{dashes} {}{names}",
            quoted(path)
        );
    };
    line("look", &[], &looked);
    if !edges.is_empty() {
        line("edges", &[], &edges);
        line("measure", &[], &periods.collect::<Vec<_>>());
    }
    let out = ["-o".into(), "shown.svg".into()];
    line("render", &[&drawn[..], &out].concat(), &[]);
    Some(said)
}

/// The recording at `path`, where it's still the one that the view shows.
fn as_shown(v: &Viewing, path: &Path) -> Option<Arc<Recording>> {
    let of = is_recording(path).then(|| Opened::open(path, tracing::Span::none(), 1));
    let rec = of?.ok()?.rec;
    (rec.content_id().map(|id| id.to_string()) == v.recording.id).then_some(rec)
}

/// The channels shown that a command can answer about.
fn answering<'a>(v: &Viewing, rec: &'a Recording) -> Vec<&'a ChannelInfo> {
    v.channels
        .iter()
        // Moved or trimmed and not saved, a channel is elsewhere in the file than in the view.
        .filter(|c| c.moved.is_none() && c.kept.is_none())
        .filter(|c| plain(&c.name) == c.name)
        .filter_map(|c| Some(&rec.channels()[rec.channel(&c.name)?]))
        .filter(|c| c.unavailable.is_none())
        .collect()
}

/// `each` after a space, as a shell takes it whole.
fn words(each: &[String]) -> String {
    each.iter()
        .map(|word| format!(" {}", quoted(word)))
        .collect()
}
