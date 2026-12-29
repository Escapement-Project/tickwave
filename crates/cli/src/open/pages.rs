//! The pages open on what `tickwave open` serves, and what each says it shows when a program asks
//! (`tickwave viewing`).
//!
//! A page keeps a WebSocket open under this run's token. The server only ever sends a question over
//! it, its number, and takes an answer of at most `MAX_REPORT` bytes that starts with the number:
//! anything else a page sends is dropped unread. A page's words stay a page's: the server gives the
//! recording's path, which no page is told, and writes the times.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::ws::{Message, WebSocket};
use escapement_tickwave_format::annotations::{ANALYSES_AT_MOST, Analysis};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_viewing::{
    ANSWERED_WITHIN, ASKERS, Asked, Channel, Decoding, Item, Persistence, Reply, Shown, Times,
    Viewer, Viewing, decoding, stamp,
};
use serde::Deserialize;
use tokio::sync::mpsc;

#[cfg(test)]
mod tests;

/// The most pages that can be asked at once.
pub const PAGES: usize = 16;
/// The most bytes a page's answer takes.
pub const MAX_REPORT: usize = 512 << 10;

/// Where a page's answer goes, with when it came.
type Tell = SyncSender<(SystemTime, String)>;

/// The pages open.
pub struct Pages {
    recording: PathBuf,
    name: String,
    open: Mutex<Vec<(u64, mpsc::Sender<Tell>)>>,
}

/// A page's place among those open, until it's dropped.
pub struct Page {
    pages: Arc<Pages>,
    id: u64,
    asks: mpsc::Receiver<Tell>,
}

impl Drop for Page {
    fn drop(&mut self) {
        self.pages.lock().retain(|(id, _)| *id != self.id);
    }
}

impl Pages {
    /// Those on `recording`, served by `name`.
    pub fn new(recording: &Path, name: &str) -> Self {
        Self {
            recording: std::path::absolute(recording).unwrap_or_else(|_| recording.to_owned()),
            name: name.to_owned(),
            open: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<(u64, mpsc::Sender<Tell>)>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A place for one more page; None where `PAGES` have one.
    pub fn join(self: &Arc<Self>) -> Option<Page> {
        let mut open = self.lock();
        if open.len() >= PAGES {
            return None;
        }
        let id = open.last().map_or(0, |(id, _)| id + 1);
        let (ask, asks) = mpsc::channel(ASKERS);
        open.push((id, ask));
        Some(Page {
            pages: Arc::clone(self),
            id,
            asks,
        })
    }

    /// Asks each page what it shows, on the listener's thread.
    pub fn show(&self) -> Reply {
        let until = Instant::now() + ANSWERED_WITHIN;
        let pages: Vec<_> = self.lock().iter().map(|(_, ask)| ask.clone()).collect();
        let told: Vec<_> = (pages.iter())
            .map(|page| {
                let (tell, told) = sync_channel(1);
                // One with as many questions waiting as this leaves it doesn't answer.
                (page.try_send(tell).is_ok(), told)
            })
            .collect();
        let (mut viewing, mut nothing) = (Vec::new(), Vec::new());
        for (asked, told) in told {
            let left = until.saturating_duration_since(Instant::now());
            let said = match told.recv_timeout(left) {
                Ok((at, said)) => self.read(at, &said),
                // It closed meanwhile.
                Err(RecvTimeoutError::Disconnected) if asked => continue,
                Err(_) => Err("Its page gave no answer within 1.5 seconds".into()),
            };
            match said {
                Ok(shows) => viewing.push(shows),
                Err(why) => nothing.push(self.asked(why)),
            }
        }
        if viewing.is_empty() && nothing.is_empty() {
            nothing.push(self.asked("No page has it open".into()));
        }
        Reply::of(viewing, nothing)
    }

    fn asked(&self, why: String) -> Asked {
        Asked {
            why,
            recording: Some(self.shown(None)),
            empty: false,
        }
    }

    fn shown(&self, id: Option<String>) -> Shown {
        Shown {
            name: self.name.clone(),
            path: Some(self.recording.display().to_string()),
            from: None,
            id,
            saved: true,
            made_of: Vec::new(),
        }
    }

    /// What a page said at `at`, else why it shows nothing.
    fn read(&self, at: SystemTime, said: &str) -> Result<Viewing, String> {
        let shows = match serde_json::from_str(said) {
            Ok(Told::Shows(shows)) => shows,
            Ok(Told::Nothing(why)) => return Err(why),
            Err(e) => return Err(format!("Its page's answer can't be read: {e}")),
        };
        if shows.tables.len().max(shows.saved.len()) > ANALYSES_AT_MOST {
            let why = format!("Its page's answer has more than {ANALYSES_AT_MOST} decoders");
            return Err(why);
        }
        let times = Times {
            timebase: shows.timebase,
            step: shows.step,
        };
        let span = |[start, end]: [i64; 2]| times.span(start, end);
        let Decoding { decoders, recipe } = decoding(&shows.tables, &shows.saved, &shows.stopped);
        Ok(Viewing {
            viewer: Viewer::Page,
            behind: false,
            at: stamp(at),
            last_used: (shows.used)
                .and_then(|ms| UNIX_EPOCH.checked_add(Duration::from_millis(ms)))
                .map(|used| stamp(used.min(at))),
            recording: self.shown(shows.id),
            window: span(shows.window),
            selection: shows.selection.map(span),
            item: shows.item.map(|item| Item {
                citation: Some(item.citation),
                label: Some(item.label),
                start: Some(times.at(item.start)),
                end: item.end.map(|end| times.at(end)),
            }),
            cursors: times.cursors(shows.cursors),
            channels: (shows.channels.into_iter())
                .map(|name| Channel {
                    name,
                    shown_as: None,
                    moved: None,
                    kept: None,
                })
                .collect(),
            decoders,
            recipe,
            persistence: shows.persistence.map(|p| Persistence {
                id: p.id,
                label: p.label,
                window: Some(span(p.window)),
                selection: p.selection.map(span),
                cursors: times.cursors(p.cursors),
            }),
            unsaved_notes: shows.unsaved_notes,
            removed_notes: shows.removed_notes,
        })
    }
}

/// What a page says (site/viewing.ts, `Told`).
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Told {
    Shows(Box<Shows>),
    Nothing(String),
}

#[derive(Deserialize)]
struct Shows {
    id: Option<String>,
    timebase: Ratio,
    step: Ratio,
    window: [i64; 2],
    selection: Option<[i64; 2]>,
    item: Option<ShownItem>,
    cursors: [Option<i64>; 2],
    channels: Vec<String>,
    tables: Vec<Analysis>,
    saved: Vec<Analysis>,
    stopped: BTreeMap<String, String>,
    persistence: Option<ShownPersistence>,
    unsaved_notes: usize,
    removed_notes: usize,
    /// When its reader last did something in it, in milliseconds since 1970.
    used: Option<u64>,
}

#[derive(Deserialize)]
struct ShownItem {
    citation: String,
    label: String,
    start: i64,
    end: Option<i64>,
}

#[derive(Deserialize)]
struct ShownPersistence {
    id: String,
    label: Option<String>,
    window: [i64; 2],
    selection: Option<[i64; 2]>,
    cursors: [Option<i64>; 2],
}

impl Page {
    /// Asks over `socket` as programs do, until the page closes it.
    pub async fn talk(mut self, mut socket: WebSocket) {
        // The questions it hasn't answered. An asker that gave up isn't there to hear it.
        let mut asked: VecDeque<(u64, Tell)> = VecDeque::new();
        let mut number = 0;
        loop {
            tokio::select! {
                ask = self.asks.recv() => {
                    let Some(tell) = ask else { return };
                    number += 1;
                    if asked.len() == ASKERS {
                        asked.pop_front();
                    }
                    asked.push_back((number, tell));
                    let sent = socket.send(Message::text(number.to_string()));
                    let sent = tokio::time::timeout(ANSWERED_WITHIN, sent).await;
                    if !matches!(sent, Ok(Ok(()))) {
                        return;
                    }
                }
                said = socket.recv() => match said {
                    Some(Ok(Message::Text(said))) => {
                        let at = SystemTime::now();
                        let Some((number, said)) = said.split_once(' ') else { continue };
                        let place = asked.iter().position(|(n, _)| n.to_string() == number);
                        if let Some((_, tell)) = place.and_then(|k| asked.remove(k)) {
                            let _ = tell.try_send((at, said.to_owned()));
                        }
                    }
                    Some(Ok(Message::Binary(_) | Message::Ping(_) | Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                },
            }
        }
    }
}
