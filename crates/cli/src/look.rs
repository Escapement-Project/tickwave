//! `tickwave look`: what a recording holds, on a screen. `escapement-tickwave-look` works out what is so,
//! `reads` which protocols its lines carry, and `answer` holds both for `--json` and for `text`.

mod against;
mod against_text;
mod answer;
mod differ;
mod reads;
mod text;
mod timed;

use std::io::{self, Write};
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};
use tracing::info_span;

use crate::LookArgs;
use crate::question::{self, FORMAT, Opened, Question, Recorded, VERSION, called, past};
use crate::window::within;
use crate::words::{as_argument, json};
use against::{Against, Axis, NotCompared, Pair};
use answer::{Answer, Asked, Channel, NotLooked, Teller};
use differ::Sides;

/// Runs `tickwave look`.
pub fn run(asked: &LookArgs) -> Result<()> {
    if let Some(other) = &asked.against {
        return compare(asked, other);
    }
    let path = &asked.recording;
    let answer = {
        // The rules read each block twice.
        let one = Opened::open(path, info_span!("look"), 2)?;
        let window = one.window(&asked.window)?;
        let mut channels = Vec::new();
        for name in &asked.channels {
            match called(&one.rec, name) {
                Some(c) if channels.contains(&c) => {}
                Some(c) => channels.push(c),
                None => return Err(one.no_channel(name, &meant_as_against(name))),
            }
        }
        let span = within(window.clone(), one.rec.length());
        let mut answer = look(&one, None, &channels, &span)?;
        answer.question.asked.window = past(window, &span);
        answer
    };
    let detail = !asked.channels.is_empty();
    print(&match asked.json {
        true => json(&answer)?,
        false => text::say(&answer, &as_argument(path), detail),
    })
}

/// What to add where no channel has the name `name`, and a file does: a second file is easily taken for what
/// comes after the first.
fn meant_as_against(name: &str) -> String {
    match Path::new(name).exists() {
        true => format!(". To compare it with the file {name:?}, put --against before that"),
        false => String::new(),
    }
}

/// Runs `tickwave look FILE --against OTHER`. The recordings are read one after the other, and each of them
/// twice: once whole, for the edge that lines them up, and then the stretch both have.
fn compare(asked: &LookArgs, other: &Path) -> Result<()> {
    let paths = Pair::new(asked.recording.as_path(), other);
    let against = {
        let of = Pair::new(
            Opened::open(paths.recording, info_span!("look"), 4)?,
            Opened::open(paths.against, info_span!("look"), 4)?,
        );
        against(asked, of.as_ref(), labels(paths))?
    };
    let files = paths.map(as_argument);
    let files = files.as_ref().map(String::as_str);
    let detail = !asked.channels.is_empty();
    print(&match asked.json {
        true => json(&against)?,
        false => against_text::say(&against, files, detail),
    })
}

fn against(asked: &LookArgs, of: Pair<&Opened>, names: Pair<String>) -> Result<Against> {
    let window = of.recording.window(&asked.window)?;
    let (channels, only) = in_common(&asked.channels, of)?;
    let recorded = |o: &Opened, name| Recorded {
        name,
        ..o.recorded()
    };
    let timebase = of.map(|o| o.rec.timebase());
    let length = of.map(|o| o.rec.length());
    let axis = Axis::new(timebase, length);
    let asked_for = within(window.clone(), length.recording);
    let mut answer = Against {
        format: FORMAT,
        tickwave: VERSION,
        command: "look",
        recording: recorded(of.recording, names.recording),
        against: recorded(of.against, names.against),
        asked: Asked {
            channels: asked.channels.clone(),
            span: question::span(&asked_for),
            window: past(window.clone(), &asked_for),
        },
        in_both: channels,
        lined_up: None,
        compared: length.map(|length| [0, length]),
        differ: Vec::new(),
        alike: Vec::new(),
        not_compared: Vec::new(),
    };
    if !only.as_ref().all(Vec::is_empty) {
        (answer.not_compared).push(NotCompared::OnlyInOne { channels: only });
    }
    if answer.in_both.is_empty() {
        return Ok(answer);
    }
    let tellers = Pair::new(by_itself(of.recording)?, by_itself(of.against)?);
    let whole = tellers.as_ref().map(each);
    let whole = whole.as_ref().map(|c| &c[..]);
    answer.lined_up = against::line_up(whole, length);
    let axis = axis.lined_up(answer.lined_up.as_ref());
    let Some(stretch) = axis.stretch(window.as_ref()) else {
        bail!(
            "--window: once the two are lined up, {} has none of it",
            of.against.path.display()
        );
    };
    answer.compared = stretch;
    let looked = in_both(of, tellers, &answer.in_both, stretch)?;
    let found = Sides {
        whole,
        answer: looked.as_ref(),
        axis,
        stretch,
        asked: &answer.asked,
        window: window.is_some(),
    }
    .compare();
    answer.differ = found.differ;
    answer.alike = found.alike;
    answer.not_compared.extend(found.not_compared);
    Ok(answer)
}

/// The channels both recordings have, by name, and those that only one has: of `asked`, or of all where that
/// names none. An asked one that neither has is refused.
fn in_common(asked: &[String], of: Pair<&Opened>) -> Result<(Vec<String>, Pair<Vec<String>>)> {
    let mut asked_for = Vec::new();
    for name in asked {
        let is = |o: &Opened| Some(o.rec.channels()[called(&o.rec, name)?].name.clone());
        let is = [is(of.recording), is(of.against)];
        if is == [None, None] {
            return Err(of.recording.no_channel(name, ""));
        }
        asked_for.extend(is.into_iter().flatten());
    }
    let wanted = |name: &String| asked_for.is_empty() || asked_for.contains(name);
    let has = of.map(|o| o.rec.channels().iter().map(|c| c.name.clone()));
    let has = has.map(|names| names.filter(wanted).collect::<Vec<_>>());
    let alone = |of: &[String], other: &[String]| -> Vec<String> {
        let of = of.iter().filter(|n| !other.contains(n));
        of.cloned().collect()
    };
    let only = Pair::new(
        alone(&has.recording, &has.against),
        alone(&has.against, &has.recording),
    );
    let mut channels = has.recording;
    channels.retain(|name| has.against.contains(name));
    Ok((channels, only))
}

/// The recordings' names: their files', with as many folders as tell them apart.
fn labels(paths: Pair<&Path>) -> Pair<String> {
    let parts = paths.map(|p| {
        let parts = p
            .components()
            .rev()
            .map(|c| c.as_os_str().to_string_lossy().into_owned());
        parts.collect::<Vec<_>>()
    });
    let most = parts.recording.len().max(parts.against.len());
    let named = |parts: &[String], n: usize| {
        let parts: Vec<&str> = parts.iter().take(n).rev().map(String::as_str).collect();
        parts.join("/")
    };
    let mut names = (1..=most).map(|n| parts.as_ref().map(|p| named(p, n)));
    let apart = names.find(|n| n.recording != n.against);
    apart.unwrap_or_else(|| {
        let name = named(&parts.recording, 1);
        Pair::new(name.clone(), format!("{name} (the second)"))
    })
}

fn print(answer: &str) -> Result<()> {
    Ok(io::stdout().lock().write_all(answer.as_bytes())?)
}

/// What there is to say of the channels named `names` in each of two recordings, over its `stretch`.
/// `whole` has what the rules say of all of each.
fn in_both(
    of: Pair<&Opened>,
    whole: Pair<Teller>,
    names: &[String],
    stretch: Pair<[i64; 2]>,
) -> Result<Pair<Answer>> {
    let looked = of.zip(whole).zip(stretch).map(|((o, whole), [from, to])| {
        let channels: Vec<_> = names.iter().filter_map(|n| o.rec.channel(n)).collect();
        look(o, Some(whole), &channels, &(from..to))
    });
    Ok(Pair::new(looked.recording?, looked.against?))
}

/// What the rules say of the whole recording.
fn by_itself<'a>(of: &'a Opened) -> Result<Teller<'a>> {
    let _reading = of.bar.enter();
    let all = 0..of.rec.length();
    Teller::of(of, &[], &all, &AtomicBool::new(false))
        .with_context(|| format!("reading {}", of.path.display()))
}

/// Each channel, by itself.
fn each(whole: &Teller) -> Vec<Channel> {
    let all = 0..whole.rec.length();
    let channels = 0..whole.rec.channels().len();
    channels.map(|c| whole.channel(c, &all)).collect()
}

/// What there is to say of a recording over `span`: of `channels`, or of all where there are none.
/// `whole` has what the rules say of all of it, where they have been asked.
fn look(
    of: &Opened,
    whole: Option<Teller>,
    channels: &[usize],
    span: &Range<i64>,
) -> Result<Answer> {
    let _reading = of.bar.enter();
    answer(of, whole, channels, span).with_context(|| format!("reading {}", of.path.display()))
}

fn answer(
    of: &Opened,
    whole: Option<Teller>,
    channels: &[usize],
    span: &Range<i64>,
) -> Result<Answer> {
    let rec = &of.rec;
    // Ctrl-C ends the process: nothing is written until all of it is known.
    let cancel = AtomicBool::new(false);
    let teller = match whole {
        Some(whole) if *span == (0..rec.length()) => whole,
        _ => Teller::of(of, channels, span, &cancel)?,
    };
    let all: Vec<usize> = (0..rec.channels().len()).collect();
    let shown = if channels.is_empty() { &all } else { channels };
    let is_shown = |name: &String| shown.iter().any(|&c| rec.channels()[c].name == *name);
    let mut unlike = teller.unlike(shown, span, &cancel)?;
    let (mut reads_as, tried) = reads::read(rec, &teller, channels, span, &cancel)?;
    // CAN FD changes its rate inside a bit, so a pulse there lasts no whole number of the shorter ones.
    let two_rates = |r: &answer::Reading, name: &String| {
        r.channels[0].channel == *name && r.recipe.contains(",data_bitrate=")
    };
    unlike.retain(|u| {
        let odd = matches!(u.what, answer::Odd::Pulses { .. });
        !(odd && reads_as.iter().any(|r| two_rates(r, &u.channel)))
    });
    reads_as.retain(|r| r.channels.iter().any(|p| is_shown(&p.channel)));
    let mut not_looked_at: Vec<NotLooked> =
        shown.iter().filter_map(|&c| teller.untold(c)).collect();
    let mut steady = teller.steady_clocks(span);
    steady.retain_mut(|s| {
        // A decoder that reads both has told.
        let read = |c: &String| {
            let has =
                |r: &answer::Reading, name: &String| r.channels.iter().any(|p| p.channel == *name);
            reads_as.iter().any(|r| has(r, c) && has(r, &s.clock))
        };
        (s.channels).retain(|c| !read(c) && (is_shown(&s.clock) || is_shown(c)));
        !s.channels.is_empty()
    });
    not_looked_at.extend(steady.into_iter().map(NotLooked::ClockNeverPauses));
    not_looked_at.extend(tried);
    let follows = (teller.told.follows.iter())
        .filter(|f| shown.contains(&f.channel) || shown.contains(&f.leader))
        .map(|f| teller.follows(f));
    let asked = Asked {
        channels: channels.iter().map(|&c| teller.name(c)).collect(),
        span: question::span(span),
        window: None,
    };
    Ok(Answer {
        question: Question::new(of, "look", asked),
        channels: shown.iter().map(|&c| teller.channel(c, span)).collect(),
        follows: follows.collect(),
        unlike,
        reads_as,
        not_looked_at,
    })
}
