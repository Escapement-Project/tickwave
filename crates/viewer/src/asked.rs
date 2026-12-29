//! A program asking what the viewer shows (`tickwave viewing`): the listener that hears it, the
//! answer the window's own thread gathers, and how the reader is told that one has read it.

use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

use eframe::egui;
use escapement_tickwave_viewing::{ANSWERED_WITHIN, Listener, Places, Reply, now};

use crate::behind::Behind;
use crate::capture::Showing;
use crate::tab::Tab;

/// What the toolbar's mark says on hover, before the time.
pub const READ: &str = "A program on this computer has read what this viewer shows";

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
            let shown = Shown {
                tabs: behind.row(front).filter_map(shows).collect(),
                empty: front.capture.is_none(),
            };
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

    /// The details' line on it.
    pub fn line(&self) -> String {
        match (&self.last, &*lock(&self.listening)) {
            (Some(last), _) => format!("Last at {last}, by `tickwave viewing`"),
            (None, Listening::Cant(why)) => format!("They can't read it: {why}"),
            (None, _) => "Not since the viewer opened".into(),
        }
    }

    /// The toolbar's mark that a program has read what's shown: from the first time until the
    /// window closes. It stands in the toolbar's right `margin`, beside its first row, so no
    /// control moves as it comes.
    pub fn mark(&self, ui: &mut egui::Ui, margin: f32) {
        let Some(last) = &self.last else { return };
        let button =
            ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y;
        let rect = egui::Rect::from_min_size(
            ui.max_rect().right_top(),
            egui::vec2(margin, button.max(ui.spacing().interact_size.y)),
        );
        let id = ui.scope_id().with("read mark");
        let response = ui.interact(rect, id, egui::Sense::hover());
        // An eye: two arcs that meet at the corners, and the pupil.
        let stroke = egui::Stroke::new(1.25, ui.visuals().weak_text_color());
        let (c, half) = (rect.center(), egui::vec2(6.5, 4.0));
        let lid = |side: f32| {
            (0..=12)
                .map(|i| {
                    let x = i as f32 / 6.0 - 1.0;
                    c + egui::vec2(x * half.x, side * half.y * (1.0 - x * x))
                })
                .collect()
        };
        ui.painter().line(lid(-1.0), stroke);
        ui.painter().line(lid(1.0), stroke);
        ui.painter().circle_filled(c, 1.75, stroke.color);
        let said = format!("{READ}. Last at {last}.");
        let named = said.clone();
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &named));
        response.on_hover_text(said);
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
