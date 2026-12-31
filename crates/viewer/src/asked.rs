//! A program asking what the viewer shows (`tickwave viewing`): the listener that hears it, the
//! answer the window's own thread gathers, and how the reader is told that one has read it.

use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

use eframe::egui;
use escapement_tickwave_viewing::{ANSWERED_WITHIN, Listener, Places, Reply, now};
use escapement_tickwave_words::{Marked, in_english, of, tr, tr_mark};

use crate::behind::Behind;
use crate::capture::Showing;
use crate::tab::Tab;

/// What the eye by the recording's name says, before the time.
pub const READ: Marked = tr_mark!("A program on this computer has read what this viewer shows");

/// What the reader is told of the programs that read what the window shows.
#[derive(Default)]
pub struct Read {
    /// The details' line on it.
    pub line: String,
    /// What the eye by the recording's name says, once one has.
    pub said: Option<String>,
}

type Waiting = Mutex<Vec<SyncSender<Shown>>>;

/// What the window's tabs show, from the first in the row.
struct Shown {
    tabs: Vec<Showing>,
    /// The one in front has no recording open.
    empty: bool,
}

/// The listener and what it has heard.
#[derive(Default)]
pub struct Asking {
    listening: Arc<Mutex<Listening>>,
    /// Those a program waits at, until the window's thread answers.
    waiting: Arc<Waiting>,
    /// When a program last read what the viewer shows, as the time of day.
    last: Option<String>,
    /// When the reader last did something in the window.
    used: Option<SystemTime>,
}

#[derive(Default)]
enum Listening {
    /// Not yet, or never, as in a test that asks for none.
    #[default]
    Not,
    On(#[allow(dead_code)] Listener),
    /// Why it can't.
    Cant(String),
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Asking {
    /// Listens in `places`, off the window's thread: another viewer starting can hold it up.
    pub fn start(&self, ctx: &egui::Context, places: Places) -> std::io::Result<()> {
        let (listening, waiting) = (Arc::clone(&self.listening), Arc::clone(&self.waiting));
        let ctx = ctx.clone();
        let start = move || {
            let answer = move || answer(&ctx, &waiting);
            *lock(&listening) = match Listener::start(&places, answer) {
                Ok(listener) => Listening::On(listener),
                Err(why) => Listening::Cant(why.to_string()),
            };
        };
        let named = std::thread::Builder::new().name("tickwave asked".into());
        named.spawn(start).map(drop)
    }

    #[cfg(test)]
    pub fn listens(&self) -> bool {
        matches!(*lock(&self.listening), Listening::On(_))
    }

    /// Answers each program waiting with how the tabs are as their last frames left them. Called
    /// before each frame, and while the window is hidden.
    pub fn answer(&mut self, behind: &Behind, front: &Tab) {
        let waiting = std::mem::take(&mut *lock(&self.waiting));
        if waiting.is_empty() {
            return;
        }
        let at = SystemTime::now();
        for told in waiting {
            // A program that stopped waiting has gone, and read nothing.
            let shows = |tab: &Tab| {
                let capture = tab.capture.as_ref()?;
                Some(capture.showing(at, tab.used, tab.id != front.id))
            };
            // It is for a program.
            let shown = in_english(|| Shown {
                tabs: behind.row(front).filter_map(shows).collect(),
                empty: front.capture.is_none(),
            });
            if told.send(shown).is_ok() {
                self.last = Some(now());
            }
        }
    }

    /// Takes note of what the reader does in `front`, as an answer gives when they last did
    /// something: which of two viewers they mean.
    pub fn hear(&mut self, ctx: &egui::Context, front: &mut Tab) {
        let acts = |event: &egui::Event| {
            matches!(
                event,
                egui::Event::Key { .. }
                    | egui::Event::Text(_)
                    | egui::Event::PointerButton { .. }
                    | egui::Event::MouseWheel { .. }
                    | egui::Event::Zoom(_)
                    | egui::Event::Touch { .. }
                    | egui::Event::WindowFocused(true)
            )
        };
        if ctx.input(|i| i.events.iter().any(acts)) {
            self.used = Some(SystemTime::now());
            front.used = self.used;
        }
    }

    /// When the reader last did something in the window.
    pub fn used(&self) -> Option<SystemTime> {
        self.used
    }

    /// What the reader is told of it.
    pub fn read(&self) -> Read {
        let line = match (&self.last, &*lock(&self.listening)) {
            (Some(last), _) => tr!("Last at {time}, by `tickwave viewing`", time = last),
            (None, Listening::Cant(why)) => tr!("They can't read it: {why}", why),
            (None, _) => tr!("Not since the viewer opened").into(),
        };
        let said = (self.last.as_ref()).map(|last| {
            tr!(
                "{read}. Last at {time}, by `tickwave viewing`.",
                read = of(READ),
                time = last
            )
        });
        Read { line, said }
    }
}

/// Waits for the window's thread to say how things are, on the listener's.
fn answer(ctx: &egui::Context, waiting: &Waiting) -> Reply {
    let (tell, told) = sync_channel(1);
    lock(waiting).push(tell);
    ctx.request_repaint();
    match told.recv_timeout(ANSWERED_WITHIN) {
        Ok(Shown { tabs, empty }) => {
            let nothing = if empty {
                Reply::empty().nothing
            } else {
                vec![]
            };
            Reply::of(tabs.into_iter().map(Showing::viewing).collect(), nothing)
        }
        Err(_) => Reply::nothing("Its window gave no answer within 1.5 seconds"),
    }
}
