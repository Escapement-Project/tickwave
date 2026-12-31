//! Open in tickwave: from an article to all there is to do with its recording. The app, tickwave-viewer,
//! opens it; where there is none, tickwave's Open page does, of a recording that has an address.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::thread;

use egui::{
    Align2, Context, CursorIcon, OpenUrl, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
    vec2,
};
use escapement_tickwave_viewing::app::{self, Place};
use escapement_tickwave_viewing::page::{self, At};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use super::Article;
use super::stands::Stands;
use crate::Palette;
use crate::cells::ring;

const WORDS: Marked = tr_mark!("Open in tickwave");
const PAD: Vec2 = vec2(10.0, 6.0);
const ROUND: f32 = 6.0;

/// Where the recording is for others to open.
#[derive(Default)]
pub(super) struct Elsewhere {
    /// Its file, from the root.
    pub file: Option<PathBuf>,
    /// Its address, and its sidecar's.
    pub address: Option<(String, Option<String>)>,
    /// The app has no button for it.
    pub left_out: bool,
    /// The app's program, or that there is none, once it has been looked for.
    program: Option<Arc<OnceLock<Option<PathBuf>>>>,
    /// Why it didn't start.
    pub failed: Option<String>,
}

impl Elsewhere {
    /// Whether there is a way to open it, as far as is known by now. The first to ask has the program
    /// looked for, which goes through PATH, on a thread of its own.
    pub fn opens(&mut self, ctx: &Context) -> bool {
        if self.left_out || (self.file.is_none() && self.address.is_none()) {
            return false;
        }
        if self.program.is_none() {
            let found = Arc::new(OnceLock::new());
            let (to, ctx) = (Arc::clone(&found), ctx.clone());
            let looks = move || {
                let _ = to.set(app::find());
                ctx.request_repaint();
            };
            if (thread::Builder::new().name("tickwave app".into()))
                .spawn(looks)
                .is_err()
            {
                let _ = found.set(None);
            }
            self.program = Some(found);
        }
        let known = self.program.as_ref().and_then(|found| found.get());
        known.is_some_and(|program| program.is_some() || self.page().is_some())
    }

    fn program(&self) -> Option<&Path> {
        self.program.as_ref()?.get()?.as_deref()
    }

    /// The address that the Open page is given, and its sidecar's. Itself read over https, it reads
    /// nothing over http.
    fn page(&self) -> Option<(&str, Option<&str>)> {
        let secure = |address: &&str| address.starts_with("https://");
        let (recording, sidecar) = self.address.as_ref()?;
        let recording = Some(recording.as_str()).filter(secure)?;
        Some((recording, sidecar.as_deref().filter(secure)))
    }

    fn open(&mut self, ctx: &Context, at: &At) {
        let started = self.program().map(|program| {
            let (recording, sidecar) = match (&self.file, &self.address) {
                (Some(file), _) => (file.as_os_str(), None),
                (None, Some((recording, sidecar))) => {
                    (OsStr::new(recording), sidecar.as_ref().map(OsStr::new))
                }
                (None, None) => return Ok(()),
            };
            let place = Place {
                at: at.cited.clone(),
                window: Some(format!("{}..{}", at.window.start, at.window.end)),
                cursors: at.cursors.iter().flatten().map(i64::to_string).collect(),
                persistence: None,
                modules: Vec::new(),
            };
            app::start(program, recording, sidecar, &place, false)
        });
        self.failed = match (started, self.page()) {
            (Some(Ok(())), _) => None,
            (_, Some((recording, sidecar))) => {
                ctx.open_url(OpenUrl::new_tab(page::link(recording, sidecar, at)));
                None
            }
            (started, None) => started.and_then(Result::err).map(|why| why.to_string()),
        };
    }
}

/// How wide the button is, and how tall.
pub(super) fn size(ui: &Ui, p: &Palette) -> Vec2 {
    let words = (ui.painter()).layout_no_wrap(of(WORDS).to_owned(), p.labels.clone(), p.ink);
    (words.size() + 2.0 * PAD).ceil()
}

impl Article {
    /// The button, at the cursor of `ui`.
    pub(super) fn open_button(&mut self, ui: &mut Ui, p: &Palette) {
        let (at, r) = ui.allocate_exact_size(size(ui, p), Sense::click());
        r.widget_info(|| {
            let name = tr!("Open {name} in tickwave", name = self.name[0]);
            WidgetInfo::labeled(Role::Button, true, name)
        });
        let painter = ui.painter();
        if r.hovered() {
            painter.rect_filled(at, ROUND, p.wash);
        }
        let line = Stroke::new(1.0, p.hair);
        painter.rect_stroke(at, ROUND, line, StrokeKind::Inside);
        ring(ui, p, &r);
        let middle = Align2::CENTER_CENTER;
        painter.text(at.center(), middle, of(WORDS), p.labels.clone(), p.ink);
        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            let at = At {
                window: self.window(),
                cited: self.cited(),
                cursors: self.cursors(),
            };
            self.elsewhere.open(ui.ctx(), &at);
            ui.ctx().request_repaint();
        }
    }

    /// Has `program` stand in for what is beside this one and on PATH.
    #[cfg(test)]
    pub(crate) fn finds(&mut self, program: Option<PathBuf>) {
        self.elsewhere.program = Some(Arc::new(OnceLock::from(program)));
    }

    /// The citation of what is selected.
    fn cited(&self) -> Option<String> {
        match (&self.stands, &self.decoded) {
            (Stands::Item, Some((decode, state))) => decode.cited(state),
            (stands, _) => stands.note().map(str::to_owned),
        }
    }
}
