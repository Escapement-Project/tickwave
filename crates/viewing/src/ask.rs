//! The asker's end: every viewer open asked at once.

use std::fmt;
use std::io;
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use crate::answer::Reply;
use crate::ends::{self, Connected};
use crate::places::{Places, Way};
use crate::wire;

/// The most viewers asked. A user's folder holds a socket for each viewer open, and one for each
/// that died since a viewer last started.
pub(crate) const MOST: usize = 256;

/// What asking found.
#[derive(Debug, Default)]
pub struct Found {
    pub replies: Vec<Reply>,
    /// The viewers that are there and gave no answer.
    pub silent: Vec<Silent>,
}

/// A viewer that gave no answer.
#[derive(Debug)]
pub struct Silent {
    /// Its process, where its socket's name gives it.
    pub pid: Option<u32>,
    /// Why, to follow "it".
    pub why: String,
}

/// This program may not look, so it can't say whether a viewer is open.
#[derive(Debug)]
pub struct CantLook {
    /// What was refused.
    pub what: String,
    /// It was refused leave, as a sandbox refuses it, and didn't fail another way.
    pub refused: bool,
}

impl fmt::Display for CantLook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.what)
    }
}

impl std::error::Error for CantLook {}

impl CantLook {
    pub(crate) fn new(doing: &str, error: &io::Error) -> Self {
        Self {
            what: format!("{doing}: {error}"),
            refused: error.kind() == io::ErrorKind::PermissionDenied,
        }
    }
}

/// Asks every viewer this user has open what it shows.
pub fn ask() -> Result<Found, CantLook> {
    ask_in(&Places::of_user())
}

/// As [`ask`], of the viewers in `places`.
///
/// A socket nobody listens on is a dead viewer's, and is passed over: only a viewer removes one, as
/// it starts.
pub fn ask_in(places: &Places) -> Result<Found, CantLook> {
    ends::may_ask()?;
    let mut doors = ends::doors(places, Way::Viewing)?;
    doors.truncate(MOST);
    let until = Instant::now() + wire::ASKED_WITHIN;
    let (tell, told) = mpsc::channel();
    // The process of each that hasn't answered, None once it has.
    let mut waiting: Vec<_> = doors.iter().map(|door| Some(door.pid)).collect();
    for (place, door) in doors.into_iter().enumerate() {
        let tell = tell.clone();
        let asking = thread::Builder::new().spawn(move || {
            let outcome = door.connect(until).map(|stream| match stream {
                Connected::To(mut stream) => Some(wire::ask(&mut stream, until)),
                Connected::Nobody => None,
            });
            let _ = tell.send((place, door, outcome));
        });
        asking.map_err(|e| CantLook::new("starting a thread to ask on", &e))?;
    }
    drop(tell);
    let mut found = Found::default();
    let mut refused = None;
    // Past `until` a thread is on its way out: a moment more hears it.
    let last = until + std::time::Duration::from_millis(100);
    let left = || last.saturating_duration_since(Instant::now());
    while let Ok((place, door, outcome)) = told.recv_timeout(left()) {
        waiting[place] = None;
        let error = match outcome {
            Ok(None) => continue,
            Ok(Some(Ok(reply))) => {
                found.replies.push(reply);
                continue;
            }
            Ok(Some(Err(error))) => error,
            Err(error) => {
                if error.kind() == io::ErrorKind::PermissionDenied {
                    let what = format!("connecting to {}", door.name());
                    refused.get_or_insert_with(|| CantLook::new(&what, &error));
                }
                error
            }
        };
        let why = match error.kind() {
            io::ErrorKind::TimedOut => NO_ANSWER.into(),
            io::ErrorKind::UnexpectedEof => "closed before it answered".into(),
            _ => format!("couldn't be asked: {error}"),
        };
        found.silent.push(Silent { pid: door.pid, why });
    }
    found
        .silent
        .extend(waiting.into_iter().flatten().map(|pid| Silent {
            pid,
            why: NO_ANSWER.into(),
        }));
    found.replies.sort_by_key(|reply| reply.pid);
    found.silent.sort_by_key(|s| s.pid);
    match refused {
        Some(refused) if found.replies.is_empty() => Err(refused),
        _ => Ok(found),
    }
}

const NO_ANSWER: &str = "gave no answer within 2 seconds";
