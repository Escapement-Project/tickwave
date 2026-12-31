//! A recording opened from outside, as a double click in the file manager opens one: the window
//! that has it open comes to the front, or an empty window takes it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui::{Context, UserAttentionType, ViewportCommand};
use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
use escapement_tickwave_viewing::open::{self, Answer, Ask, Request, Stands};
use escapement_tickwave_viewing::{Listener, Places};

use crate::folders::filename;
use crate::http::{is_address, name_of_address};
use crate::navigation::{OpenAt, parse_cursor, parse_window};
use crate::{App, Args};

/// What to open, as the command line gives it: by another program, or the reader.
pub struct Given {
    pub recording: PathBuf,
    pub sidecar: Option<PathBuf>,
    pub target: OpenAt,
    /// Modules of decoders to load with it.
    pub modules: Vec<PathBuf>,
    /// Where the recording is, None for a file that isn't there; and the sidecar, where it names one.
    pub at: Option<Place>,
    pub sidecar_at: Option<Option<Place>>,
}

/// Where a recording or a sidecar is.
#[derive(Debug, PartialEq, Eq)]
pub enum Place {
    /// A file's path, links followed.
    File(PathBuf),
    Address(String),
}

impl Place {
    pub fn of(given: &str) -> Option<Self> {
        match is_address(given) {
            true => Some(Self::Address(given.into())),
            false => Self::file(Path::new(given)),
        }
    }

    pub fn file(path: &Path) -> Option<Self> {
        path.canonicalize().ok().map(Self::File)
    }
}

impl Given {
    pub fn new(recording: PathBuf, sidecar: Option<PathBuf>, target: OpenAt) -> Self {
        let place = |given: &PathBuf| match given.to_str() {
            Some(given) => Place::of(given),
            None => Place::file(given),
        };
        Self {
            at: place(&recording),
            sidecar_at: sidecar.as_ref().map(place),
            recording,
            sidecar,
            target,
            modules: Vec::new(),
        }
    }

    /// `request`, or None where the command line couldn't give it. A path must be whole: the program
    /// runs in another folder than this one.
    fn read(request: Request) -> Option<Self> {
        let whole = |given: &String| is_address(given) || Path::new(given).is_absolute();
        let Request {
            recording,
            sidecar,
            at,
            window,
            cursors,
            persistence,
            modules,
        } = request;
        let modules: Vec<PathBuf> = modules.into_iter().map(PathBuf::from).collect();
        // No module comes from an address.
        let whole = whole(&recording) && sidecar.iter().all(whole);
        if !whole || !modules.iter().all(|module| module.is_absolute()) {
            return None;
        }
        let target = OpenAt {
            id: at,
            window: window.map(|w| parse_window(&w)).transpose().ok()?,
            cursors: (cursors.iter().map(|c| parse_cursor(c)))
                .collect::<Result<_, _>>()
                .ok()?,
            persistence,
        };
        Some(Self {
            modules,
            ..Self::new(recording.into(), sidecar.map(PathBuf::from), target)
        })
    }

    /// What it opens is called: a file's name, a folder's, or an address's last part.
    pub fn name(&self) -> String {
        match self.recording.to_str().filter(|text| is_address(text)) {
            Some(url) => name_of_address(url),
            None => filename(&self.recording),
        }
    }

    /// Whether it names the recording that `other` does, with its sidecar where `other` names one.
    pub fn is(&self, other: &Self) -> bool {
        let sidecar = || other.sidecar_at.is_none() || other.sidecar_at == self.sidecar_at;
        self.at.is_some() && self.at == other.at && sidecar()
    }
}

/// What `args` give another window to open. None where they ask for a window of their own, or name
/// nothing or what a line of JSON can't hold: a path that isn't text.
pub fn request(args: &Args) -> Option<Request> {
    let capture = args.capture.as_deref().filter(|_| !args.new_window)?;
    let sidecar = match &args.sidecar {
        Some(sidecar) => Some(whole(sidecar)?),
        None => None,
    };
    Some(Request {
        recording: whole(capture)?,
        sidecar,
        at: args.at.clone(),
        window: args.window.clone(),
        cursors: args.cursors.clone(),
        persistence: args.persistence.clone(),
        modules: (args.modules.iter().map(|m| whole(m))).collect::<Option<_>>()?,
    })
}

/// `given` as another folder's program finds it, a link left as it is: a sidecar is beside the link.
fn whole(given: &Path) -> Option<String> {
    let text = given.to_str()?;
    if is_address(text) {
        return Some(text.into());
    }
    std::path::absolute(given)
        .ok()?
        .into_os_string()
        .into_string()
        .ok()
}

/// A program that waits at `tell` for the window's thread to answer.
struct Waiting {
    ask: Ask,
    given: Given,
    tell: SyncSender<Answer>,
}

/// The listener, and who waits.
#[derive(Default)]
pub struct Handed {
    /// None until it listens, or where it can't: each recording then opens a window of its own.
    listening: Arc<OnceLock<Listener>>,
    waiting: Arc<Mutex<Vec<Waiting>>>,
}

impl Handed {
    /// Listens in `places`, off the window's thread: another viewer starting can hold it up.
    pub fn start(&self, ctx: &Context, places: Places) -> std::io::Result<()> {
        let (listening, waiting) = (Arc::clone(&self.listening), Arc::clone(&self.waiting));
        let ctx = ctx.clone();
        let start = move || {
            let answer = move |ask, request| answer(&ctx, &waiting, ask, request);
            if let Ok(listener) = open::listen(&places, answer) {
                let _ = listening.set(listener);
            }
        };
        let named = std::thread::Builder::new().name("tickwave handed".into());
        named.spawn(start).map(drop)
    }

    /// Those who wait, each to be answered once.
    fn take(&self) -> Vec<Waiting> {
        std::mem::take(&mut self.waiting.lock().unwrap_or_else(|e| e.into_inner()))
    }

    #[cfg(test)]
    pub fn listens(&self) -> bool {
        self.listening.get().is_some()
    }

    /// Whether a program waits for the window to answer.
    #[cfg(test)]
    pub fn waits(&self) -> bool {
        !self.waiting.lock().unwrap().is_empty()
    }
}

/// Waits for the window's thread to answer, on the listener's.
fn answer(
    ctx: &Context,
    waiting: &Mutex<Vec<Waiting>>,
    ask: Ask,
    request: Request,
) -> Option<Answer> {
    let given = Given::read(request)?;
    let (tell, told) = sync_channel(1);
    let waits = Waiting { ask, given, tell };
    (waiting.lock().unwrap_or_else(|e| e.into_inner())).push(waits);
    ctx.request_repaint();
    told.recv_timeout(ask.within()).ok()
}

impl App {
    /// Answers the programs that have a recording to open, and opens what this window takes. Called
    /// before each frame, and while the window is hidden.
    pub fn take_handed(&mut self, ctx: &Context, frame: &eframe::Frame) {
        for Waiting {
            ask,
            mut given,
            tell,
        } in self.handed.take()
        {
            let stands = self.stands(ctx, &given);
            let used = self.asking.used();
            // A program that stopped waiting opens it itself.
            let gone = tell.send(Answer { stands, used }).is_err();
            if gone || ask == Ask::Look {
                continue;
            }
            let modules = std::mem::take(&mut given.modules);
            match (stands, self.having(&given)) {
                (Stands::Apart, _) => continue,
                (_, Some(place)) => {
                    self.behind.show(&mut self.tab, place);
                    self.tab.go_to(given);
                }
                (_, None) => {
                    let place = self.room(self.behind.place());
                    self.behind.show(&mut self.tab, place);
                    let Given {
                        recording,
                        sidecar,
                        target,
                        ..
                    } = given;
                    (self.tab).open_given(&mut self.shared, ctx, recording, sidecar, target);
                }
            }
            self.load_given(ctx, modules);
            come_forward(ctx, frame);
        }
    }

    /// Loads the `modules` that came with a recording: one that is opening waits for them.
    pub fn load_given(&mut self, ctx: &Context, modules: Vec<PathBuf>) {
        for module in modules {
            if let Some(problem) = self.shared.load_module(ctx, module, true) {
                self.tab.error = Some(problem);
            }
        }
    }

    fn stands(&self, ctx: &Context, given: &Given) -> Stands {
        // The window's close goes through as this frame is drawn, or once the reader says so.
        if self.shared.closing || ctx.input(|i| i.viewport().close_requested()) {
            return Stands::Apart;
        }
        match self.having(given) {
            // What asks in front asks about that one, or lets the reader answer it later.
            Some(place) if place == self.behind.place() => Stands::HasIt,
            // A dialog is about the tab in front.
            _ if self.tab.asked(&self.shared).is_some() => Stands::Apart,
            Some(_) => Stands::HasIt,
            None if self.behind.row(&self.tab).all(|tab| tab.empty()) => Stands::Empty,
            None => Stands::Takes,
        }
    }
}

/// Brings the window to the front, or where the desktop lets no window do that, asks for the
/// reader's attention.
fn come_forward(ctx: &Context, frame: &eframe::Frame) {
    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(ViewportCommand::Focus);
    // winit takes the activation token a program was started with for a window it makes, and not for
    // one that's there.
    let wayland = (frame.window_handle())
        .is_ok_and(|handle| matches!(handle.as_raw(), RawWindowHandle::Wayland(_)));
    if wayland {
        let ask = ViewportCommand::RequestUserAttention(UserAttentionType::Informational);
        ctx.send_viewport_cmd(ask);
    }
}
