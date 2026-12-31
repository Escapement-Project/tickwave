//! A recording opened from outside, handed to a viewer that's open.
//!
//! A program the user started with a recording hands it on ([`hand_over`]) instead of opening a
//! window of its own. A viewer hears of it at a socket of its own ([`listen`]), beside the one it
//! says what it shows at, with the same checks at both ends. It's asked twice, a line of JSON each
//! way: how it stands to the recording ([`Ask::Look`]), which changes nothing, then to take it
//! ([`Ask::Take`]). A request holds what to open, where and with which modules of decoders, and
//! nothing else a viewer could do.
//!
//! All of it takes [`WITHIN`] at the most. After that nobody took it, and the program opens it
//! itself. A viewer that says it takes one may do so to nobody, where its answer comes too late: the
//! recording is then open twice, and never not at all.

use std::cmp::Reverse;
use std::io;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use crate::ask::MOST;
use crate::ends::{self, CantListen, Connected, Knocker, Places, Stream, Way};
use crate::listen::Listener;
use crate::wire::{TAKEN_WITHIN, invalid, read_line, write_all};

/// The format of a request and its answer.
pub const FORMAT: &str = "tickwave-open/1";
/// The most bytes a request takes: two of the longest paths a system has, and more.
pub const MAX_REQUEST: usize = 64 << 10;
/// The most bytes an answer takes.
const MAX_ANSWER: usize = 4 << 10;
/// How long handing a recording over takes at the most.
pub const WITHIN: Duration = Duration::from_secs(1);
/// What's left of it, at the least, for a viewer to take the recording once the others had their
/// time to answer.
const TAKING: Duration = Duration::from_millis(450);

/// What to open, and where.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// A file's or a folder's path from the root, or an address.
    pub recording: String,
    /// Its sidecar's hand-written file, as `recording`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidecar: Option<String>,
    /// An annotation's id, or a decoded citation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// `START..END`, both in ticks or both with a unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    /// Cursors A and B, or A alone, each in ticks or with a unit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cursors: Vec<String>,
    /// A persistence view, by its table's id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persistence: Option<String>,
    /// WASM modules of decoders to load with it: files' paths from the root. One is code, whose
    /// decoders reach nothing but the lines and items they decode.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<String>,
}

/// What a viewer is asked about a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ask {
    /// How it stands to the recording.
    Look,
    /// To take it, unless it stands apart by now.
    Take,
}

impl Ask {
    /// How long a viewer's program has to answer. A window that's covered draws no frame, and can
    /// be a quarter of a second late.
    pub fn within(self) -> Duration {
        Duration::from_millis(match self {
            Ask::Look => 500,
            Ask::Take => 400,
        })
    }
}

/// How a viewer stands to a recording, the one to hand it to last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stands {
    /// It's at something, or closing. It takes nothing.
    Apart,
    /// It has something else open, and room for this beside it.
    Takes,
    /// It has nothing open, and does nothing.
    Empty,
    /// It has the recording open.
    HasIt,
}

/// A viewer's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    /// How it stands, or stood as it took the recording.
    pub stands: Stands,
    /// When the reader last did something in it, which tells two alike apart.
    pub used: Option<SystemTime>,
}

/// The line a viewer is sent.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    format: String,
    ask: Ask,
    open: Request,
}

/// Listens in the first of `places` that takes it. Each request calls `answer`, on a thread of the
/// listener's, which may take [`Ask::within`] over it. None refuses it: the program then hears
/// nothing.
pub fn listen(
    places: &Places,
    answer: impl Fn(Ask, Request) -> Option<Answer> + Send + Sync + 'static,
) -> Result<Listener, CantListen> {
    Listener::at(places, Way::Open, move |stream| serve(stream, &answer))
}

fn serve(stream: &mut Stream, answer: &dyn Fn(Ask, Request) -> Option<Answer>) -> io::Result<()> {
    let line = read_line(stream, MAX_REQUEST, Instant::now() + TAKEN_WITHIN)?;
    let Asked { format, ask, open } = serde_json::from_slice(&line)?;
    if format != FORMAT {
        return Err(invalid(format!("it was asked in {format:?}")));
    }
    let Some(answer) = answer(ask, open) else {
        return Ok(());
    };
    let mut line = serde_json::to_vec(&answer)?;
    line.push(b'\n');
    let until = Instant::now() + TAKEN_WITHIN;
    write_all(stream, &line, until)?;
    stream.taken(until);
    Ok(())
}

/// Hands `request` to a viewer this user has open: one that has the recording open, else an empty
/// one, else one that takes it beside what it has open, and of two alike the one used last. Whether
/// one took it.
pub fn hand_over(request: &Request) -> bool {
    hand_over_in(&Places::of_user(), request)
}

/// As [`hand_over`], to a viewer in `places`.
pub fn hand_over_in(places: &Places, request: &Request) -> bool {
    let until = Instant::now() + WITHIN;
    let line = |ask| {
        let mut line = serde_json::to_vec(&Asked {
            format: FORMAT.into(),
            ask,
            open: request.clone(),
        })
        .ok()?;
        line.push(b'\n');
        Some(line)
    };
    let (Some(look), Some(take)) = (line(Ask::Look), line(Ask::Take)) else {
        return false;
    };
    let Ok(mut doors) = ends::doors(places, Way::Open) else {
        return false;
    };
    doors.truncate(MOST);
    let looked = until - TAKING;
    let (tell, told) = mpsc::channel();
    for door in doors {
        let (tell, look) = (tell.clone(), look.clone());
        // One that can't be asked, for want of a thread as for any other reason, is passed over.
        let _ = thread::Builder::new().spawn(move || {
            if let Ok(Some(answer)) = say(&door, &look, looked) {
                let _ = tell.send((answer, door));
            }
        });
    }
    drop(tell);
    let mut found = Vec::new();
    let left = || looked.saturating_duration_since(Instant::now());
    while let Ok(answered) = told.recv_timeout(left()) {
        found.push(answered);
    }
    found.retain(|(answer, _)| answer.stands != Stands::Apart);
    found.sort_by_key(|(answer, _)| Reverse((answer.stands, answer.used)));
    // One may stand apart by now, as where two programs at once found the same one empty.
    found.iter().any(|(_, door)| {
        say(door, &take, until)
            .ok()
            .flatten()
            .is_some_and(|answer| answer.stands != Stands::Apart)
    })
}

/// Sends `line` to the viewer at `door`, and reads its answer. None where nobody listens there.
fn say(door: &Knocker, line: &[u8], until: Instant) -> io::Result<Option<Answer>> {
    let Connected::To(mut stream) = door.connect(until)? else {
        return Ok(None);
    };
    write_all(&mut stream, line, until)?;
    let line = read_line(&mut stream, MAX_ANSWER, until)?;
    Ok(Some(serde_json::from_slice(&line)?))
}
