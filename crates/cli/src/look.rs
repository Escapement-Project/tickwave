//! `tickwave look`: what a recording holds, on a screen. `escapement-tickwave-look` works out what is so,
//! `reads` which protocols its lines carry, and `answer` holds both for `--json` and for `text`.

mod against;
mod against_text;
pub mod answer;
mod differ;
mod reads;
mod text;
mod timed;
pub mod words;

use std::io::{self, Write};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_view::{Bytes, Cache, Recording};
use indicatif::ProgressStyle;
use serde::Serialize;
use tracing::{Span, info_span};
use tracing_indicatif::span_ext::IndicatifSpanExt;

use crate::input::Data;
use crate::window::{NotedWindow, within};
use crate::{Exit, LookArgs, NOT_THERE};
use against::{Against, Axis, NotCompared, Pair};
use answer::{Answer, Asked, Channel, NotLooked, Recorded, Teller};
use differ::Sides;

/// What the decoded blocks may hold, in bytes. The rules read each block once, a pass, and leave it out.
const CACHE: usize = 16 << 20;
pub const FORMAT: &str = "tickwave-answer/1";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A recording's bytes, with a bar that moves as they are read.
struct Watched {
    data: Data,
    bar: Span,
}

impl Bytes for Watched {
    fn size(&self) -> io::Result<u64> {
        self.data.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.bar.pb_inc(buf.len() as u64);
        self.data.read_at(offset, buf)
    }
}

/// A recording to look at.
pub struct Opened<'a> {
    pub path: &'a Path,
    data: Data,
    footer: Footer,
    pub rec: Arc<Recording>,
    pub bar: Span,
}

impl<'a> Opened<'a> {
    /// The recording or capture at `path`, whose `bar` is full once each block was read `passes` times.
    pub fn open(path: &'a Path, bar: Span, passes: u64) -> Result<Self> {
        let (data, len, footer) = crate::input::open(path)?;
        bar.pb_set_style(
            &ProgressStyle::with_template("{span_name} {wide_bar} {percent}% {eta}")
                .expect("a fixed template"),
        );
        bar.pb_set_length(passes * len);
        let watched = Watched {
            data: data.try_clone()?,
            bar: bar.clone(),
        };
        let rec = Recording::open(Arc::new(watched), Cache::new(CACHE))
            .with_context(|| format!("reading {}", path.display()))?;
        Ok(Self {
            path,
            data,
            footer,
            rec: Arc::new(rec),
            bar,
        })
    }

    fn all(&self) -> Range<i64> {
        0..self.rec.length()
    }

    pub fn window(&self, asked: &NotedWindow) -> Result<Option<Range<i64>>> {
        asked.of(self.path, &self.data, &self.footer)
    }

    /// The recording, by its file's name.
    pub fn recorded(&self) -> Recorded {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        self.recorded_as(name.to_string_lossy().into_owned())
    }

    fn recorded_as(&self, name: String) -> Recorded {
        let timebase = self.rec.timebase();
        Recorded {
            name,
            content_id: self.rec.content_id().map(|id| id.to_string()),
            ticks_per_second: [timebase.num(), timebase.den()],
            length: self.rec.length(),
        }
    }

    /// Each channel over the whole recording, by itself.
    fn channels(&self) -> Result<Vec<Channel>> {
        let _reading = self.bar.enter();
        let told = escapement_tickwave_look::look(&self.rec, &self.all(), &AtomicBool::new(false))
            .with_context(|| format!("reading {}", self.path.display()))?;
        let teller = Teller {
            rec: &self.rec,
            header: &self.footer.header,
            told: &told,
        };
        let channels = 0..self.rec.channels().len();
        Ok(channels.map(|c| teller.channel(c, &self.all())).collect())
    }

    fn look(&self, channels: &[usize], span: Range<i64>) -> Result<Answer> {
        let _reading = self.bar.enter();
        look(self, channels, span).with_context(|| format!("reading {}", self.path.display()))
    }

    pub fn channel(&self, name: &str) -> Result<usize> {
        let found = self.rec.channel(name);
        found.ok_or_else(|| self.no_channel(name, false))
    }

    /// The error for a channel that isn't there, which says what is. Where the command `could_compare`,
    /// a file's name there was meant for that.
    fn no_channel(&self, name: &str, could_compare: bool) -> anyhow::Error {
        let has: Vec<&str> = self.rec.channels().iter().map(|c| &*c.name).collect();
        let has = crate::words::there_are(&has);
        // A second file is easily taken for what comes after the first.
        let hint = match could_compare && Path::new(name).exists() {
            true => format!(". To compare it with the file {name:?}, put --against before that"),
            false => String::new(),
        };
        let file = self.path.display();
        eprintln!("Error: {file}: no channel {name:?}; the recording has {has}{hint}");
        Exit(NOT_THERE).into()
    }
}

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
            match one.rec.channel(name) {
                Some(c) if channels.contains(&c) => {}
                Some(c) => channels.push(c),
                None => return Err(one.no_channel(name, true)),
            }
        }
        let span = within(window, one.rec.length());
        one.look(&channels, span)?
    };
    let detail = !asked.channels.is_empty();
    print(&match asked.json {
        true => json(&answer)?,
        false => text::say(&answer, &as_argument(path), detail),
    })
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
    let has = |o: &Opened, name: &str| o.rec.channel(name).is_some();
    if let Some(name) = (asked.channels.iter()).find(|n| !of.any(|o| has(o, n))) {
        return Err(of.recording.no_channel(name, false));
    }
    let wanted = |name: &String| asked.channels.is_empty() || asked.channels.contains(name);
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

    let timebase = of.map(|o| o.rec.timebase());
    let length = of.map(|o| o.rec.length());
    let axis = Axis::new(timebase, length);
    let asked_for = within(window.clone(), length.recording);
    let mut answer = Against {
        format: FORMAT,
        tickwave: VERSION,
        command: "look",
        recording: of.recording.recorded_as(names.recording),
        against: of.against.recorded_as(names.against),
        asked: Asked {
            channels: asked.channels.clone(),
            span: [asked_for.start, asked_for.end],
        },
        channels,
        lined_up: None,
        compared: length.map(|length| [0, length]),
        differ: Vec::new(),
        alike: Vec::new(),
        not_compared: Vec::new(),
    };
    if !only.as_ref().all(Vec::is_empty) {
        (answer.not_compared).push(NotCompared::OnlyInOne { channels: only });
    }
    if answer.channels.is_empty() {
        return Ok(answer);
    }
    let whole = Pair::new(of.recording.channels()?, of.against.channels()?);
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
    let looked = of.zip(stretch).map(|(o, [from, to])| {
        let channels = answer.channels.iter().filter_map(|n| o.rec.channel(n));
        o.look(&channels.collect::<Vec<_>>(), from..to)
    });
    let looked = Pair::new(looked.recording?, looked.against?);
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

/// A path as a command takes it: one named as an option is would be read as that.
pub fn as_argument(path: &Path) -> String {
    let file = path.to_string_lossy();
    match file.starts_with('-') {
        true => format!("./{file}"),
        false => file.into_owned(),
    }
}

fn print(answer: &str) -> Result<()> {
    Ok(io::stdout().lock().write_all(answer.as_bytes())?)
}

/// The answer as one object on a line. A name's characters that would act on a terminal are escaped.
pub fn json(answer: &impl Serialize) -> Result<String> {
    let mut text = serde_json::to_string(answer)?;
    // serde_json escapes the ones below a space, and the rest are from 0x7f on.
    if text.bytes().all(|b| b < 0x7f) {
        text.push('\n');
        return Ok(text);
    }
    let mut out = String::new();
    for c in text.chars() {
        match words::acts(c) {
            true => out += &format!("\\u{:04x}", u32::from(c)),
            false => out.push(c),
        }
    }
    out.push('\n');
    Ok(out)
}

/// What there is to say of a recording over `span`: of `channels`, or of all where there are none.
fn look(of: &Opened, channels: &[usize], span: Range<i64>) -> Result<Answer> {
    let (rec, header) = (&of.rec, &of.footer.header);
    // Ctrl-C ends the process: nothing is written until all of it is known.
    let cancel = AtomicBool::new(false);
    let told = escapement_tickwave_look::look(rec, &span, &cancel)?;
    let teller = Teller {
        rec,
        header,
        told: &told,
    };
    let all: Vec<usize> = (0..rec.channels().len()).collect();
    let shown = if channels.is_empty() { &all } else { channels };
    let is_shown = |name: &String| shown.iter().any(|&c| rec.channels()[c].name == *name);
    let mut unlike = teller.unlike(&span, &cancel)?;
    let (mut reads_as, tried) = reads::read(rec, &teller, channels, &span, &cancel)?;
    // CAN FD changes its rate inside a bit, so a pulse there lasts no whole number of the shorter ones.
    let two_rates = |r: &answer::Reading, name: &String| {
        r.channels[0].channel == *name && r.recipe.contains(",data_bitrate=")
    };
    unlike.retain(|u| {
        let odd = matches!(u.what, answer::Odd::Pulses { .. });
        is_shown(&u.channel) && !(odd && reads_as.iter().any(|r| two_rates(r, &u.channel)))
    });
    reads_as.retain(|r| r.channels.iter().any(|p| is_shown(&p.channel)));
    let mut not_looked_at: Vec<NotLooked> =
        shown.iter().filter_map(|&c| teller.untold(c)).collect();
    let mut steady = teller.steady_clocks(&span);
    steady.retain_mut(|n| match n {
        NotLooked::ClockNeverPauses {
            clock, channels, ..
        } => {
            // A decoder that reads both has told.
            let read = |c: &String| {
                let has = |r: &answer::Reading, name: &String| {
                    r.channels.iter().any(|p| p.channel == *name)
                };
                reads_as.iter().any(|r| has(r, c) && has(r, clock))
            };
            channels.retain(|c| !read(c) && (is_shown(clock) || is_shown(c)));
            !channels.is_empty()
        }
        _ => true,
    });
    not_looked_at.extend(steady);
    not_looked_at.extend(tried);
    let follows = (told.follows.iter())
        .filter(|f| shown.contains(&f.channel) || shown.contains(&f.leader))
        .map(|f| teller.follows(f));
    let names = |of: &[usize]| of.iter().map(|&c| teller.name(c)).collect();
    Ok(Answer {
        format: FORMAT,
        tickwave: VERSION,
        command: "look",
        recording: of.recorded(),
        asked: Asked {
            channels: names(channels),
            span: [span.start, span.end],
        },
        channels: shown.iter().map(|&c| teller.channel(c, &span)).collect(),
        follows: follows.collect(),
        unlike,
        reads_as,
        not_looked_at,
    })
}
