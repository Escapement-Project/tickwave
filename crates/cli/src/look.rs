//! `tickwave look`: what a recording holds, on a screen. `escapement-tickwave-look` works out what is so,
//! `reads` which protocols its lines carry, and `answer` holds both for `--json` and for `text`.

mod answer;
mod reads;
mod text;
mod words;

use std::io::{self, Write};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_view::{Bytes, Cache, Recording};
use indicatif::ProgressStyle;
use tracing::{Span, info_span};
use tracing_indicatif::span_ext::IndicatifSpanExt;

use crate::input::Data;
use crate::{Exit, LookArgs};
use answer::{Answer, Asked, NotLooked, Recorded, Teller};

/// What the decoded blocks may hold, in bytes. The rules read each block once, a pass, and leave it out.
const CACHE: usize = 16 << 20;
/// The exit status where a channel asked for isn't there.
const NO_SUCH_CHANNEL: u8 = 5;
/// The most channels an error lists.
const LISTED: usize = 40;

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

/// Runs `tickwave look`.
pub fn run(asked: &LookArgs) -> Result<()> {
    let path = &asked.recording;
    let (data, len, footer) = crate::input::open(path)?;
    let h = &footer.header;
    let window = (asked.window.as_ref())
        .map(|w| crate::render::window_of(w, h))
        .transpose()?;
    let bar = info_span!("look");
    bar.pb_set_style(
        &ProgressStyle::with_template("{span_name} {wide_bar} {percent}% {eta}")
            .expect("a fixed template"),
    );
    // The rules read each block twice.
    bar.pb_set_length(2 * len);
    let entered = bar.clone().entered();
    let data = Watched { data, bar };
    let reading = || format!("reading {}", path.display());
    let rec = Recording::open(Arc::new(data), Cache::new(CACHE)).with_context(reading)?;
    let mut channels = Vec::new();
    for name in &asked.channels {
        match rec.channel(name) {
            Some(c) if channels.contains(&c) => {}
            Some(c) => channels.push(c),
            None => {
                let has: Vec<&str> = rec.channels().iter().map(|c| &*c.name).collect();
                let more = match has.len().saturating_sub(LISTED) {
                    0 => String::new(),
                    more => format!(" and {more} more"),
                };
                let has = &has[..has.len().min(LISTED)];
                let file = path.display();
                eprintln!("Error: {file}: no channel {name:?}; the recording has {has:?}{more}");
                return Err(Exit(NO_SUCH_CHANNEL).into());
            }
        }
    }
    let length = rec.length();
    let span = window.map_or(0..length, |w| w.start.max(0)..w.end.min(length));
    let name = path.file_name().unwrap_or(path.as_os_str());
    let name = name.to_string_lossy().into_owned();
    let answer = look(&Arc::new(rec), h, name, &channels, span).with_context(reading)?;
    drop(entered);
    let mut out = io::stdout().lock();
    if asked.json {
        writeln!(out, "{}", json(&answer)?)?;
    } else {
        let file = path.to_string_lossy();
        // A file named as an option is would be read as one.
        let file = match file.starts_with('-') {
            true => format!("./{file}"),
            false => file.into_owned(),
        };
        out.write_all(text::say(&answer, &file, !channels.is_empty()).as_bytes())?;
    }
    Ok(())
}

/// The answer as one object. A name's characters that would act on a terminal are escaped.
fn json(answer: &Answer) -> Result<String> {
    let mut out = String::new();
    for c in serde_json::to_string(answer)?.chars() {
        match words::acts(c) {
            true => out += &format!("\\u{:04x}", u32::from(c)),
            false => out.push(c),
        }
    }
    Ok(out)
}

/// What there is to say of `rec` over `span`: of `channels`, or of all where there are none.
fn look(
    rec: &Arc<Recording>,
    header: &Header,
    name: String,
    channels: &[usize],
    span: Range<i64>,
) -> Result<Answer> {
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
    let timebase = rec.timebase();
    let names = |of: &[usize]| of.iter().map(|&c| teller.name(c)).collect();
    Ok(Answer {
        format: "tickwave-answer/1",
        tickwave: env!("CARGO_PKG_VERSION"),
        command: "look",
        recording: Recorded {
            name,
            content_id: rec.content_id().map(|id| id.to_string()),
            ticks_per_second: [timebase.num(), timebase.den()],
            length: rec.length(),
        },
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
