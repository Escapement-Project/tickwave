//! What a channel worked out from others comes to, drawn before it is added: from a small recording of
//! it and the channels it takes, which a worker makes once the form's fields rest.

use std::sync::Arc;

use eframe::egui::{
    Align, Context, FontId, Id, Label, Layout, Rect, RichText, TextStyle, Ui, UiBuilder, vec2,
};
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_egui::{Palette, Pictures, Viewer};
use escapement_tickwave_import::derive::Derive;
use escapement_tickwave_words::tr;
use tempfile::NamedTempFile;

use crate::convert::{Converting, Download, Progress};

/// How long the fields stay as they are before they are tried, in seconds.
const REST: f64 = 0.25;
/// How strong the last one's picture is while the next is made.
const STALE: f32 = 0.45;
const FIGURE: f32 = 13.0;
/// How long a recording is downloaded before that is said, in seconds.
const MOMENT: f64 = 0.3;
const INSIDE: f32 = 10.0;

/// Makes the small recording into a spool file, until its progress is told to stop.
pub type Work = Box<dyn FnOnce(&Progress) -> Result<NamedTempFile, String> + Send>;

#[derive(Default)]
pub struct Trial {
    /// What is drawn or about to be, by its rule alone but where it was refused by its name.
    of: Option<Derive>,
    /// When to begin, in input time.
    waits: Option<f64>,
    works: Option<(Pending<Result<Tried, String>>, Converting)>,
    /// When that began, in input time.
    began: f64,
    /// One that was made, whose trace isn't read yet.
    next: Option<Tried>,
    shown: Option<Tried>,
    pub refused: Option<String>,
}

/// A small recording made, and the channel that is of interest in it.
struct Tried {
    viewer: Viewer,
    channel: usize,
    pictures: Pictures,
    /// What `viewer` reads.
    _spool: NamedTempFile,
}

impl Trial {
    /// Has what the fields ask for drawn, once they stay as they are, by the work that `tries` gives
    /// for it or refuses with why; and nothing where they don't say.
    pub fn ask(
        &mut self,
        ctx: &Context,
        asked: Option<&Derive>,
        tries: impl FnOnce(&Derive) -> Result<Work, String>,
    ) {
        let now = ctx.input(|i| i.time);
        if !self.is_of(asked) {
            *self = Self {
                of: asked.cloned(),
                waits: asked.map(|_| now + REST),
                shown: self.shown.take().filter(|_| asked.is_some()),
                ..Self::default()
            };
        }
        if let (Some(at), Some(of)) = (self.waits, &self.of) {
            if now < at {
                return ctx.request_repaint_after_secs((at - now) as f32);
            }
            (self.waits, self.began) = (None, now);
            match tries(of).and_then(|work| start(ctx, work, of.name.clone())) {
                Ok(works) => self.works = Some(works),
                Err(why) => self.refuse(ctx, why),
            }
        }
        let Some(done) = self.works.as_ref().and_then(|(works, _)| works.poll()) else {
            return;
        };
        self.works = None;
        match done.unwrap_or_else(|stopped| Err(stopped.to_string())) {
            Ok(tried) => self.next = Some(tried),
            Err(why) => self.refuse(ctx, why),
        }
    }

    fn is_of(&self, asked: Option<&Derive>) -> bool {
        match (&self.of, asked) {
            (Some(of), Some(d)) => {
                of.rule == d.rule && (self.refused.is_none() || of.name == d.name)
            }
            (of, d) => of.is_none() && d.is_none(),
        }
    }

    /// The sheet says why where it draws this, in its next frame.
    fn refuse(&mut self, ctx: &Context, why: String) {
        (self.shown, self.refused) = (None, Some(why));
        ctx.request_repaint();
    }

    /// Draws it in `at`, and in `beside` its greatest value over its least: paler while they are of the
    /// fields as they were.
    pub fn draw(&mut self, ui: &mut Ui, p: &Palette, (at, beside): (Rect, Rect)) {
        let ui = &mut ui.new_child(UiBuilder::new().max_rect(at.union(beside)));
        if (self.next.as_mut()).is_some_and(|next| next.draw(ui, p, (at, beside))) {
            self.shown = self.next.take();
            return;
        }
        if let Some(shown) = &mut self.shown {
            if self.waits.is_some() || self.works.is_some() || self.next.is_some() {
                ui.multiply_opacity(STALE);
            }
            shown.draw(ui, p, (at, beside));
        } else if let Some(download) = (self.works.as_ref()).and_then(|(_, of)| of.0.downloads()) {
            let still = self.began + MOMENT - ui.input(|i| i.time);
            match still > 0.0 {
                true => ui.ctx().request_repaint_after_secs(still as f32),
                false => downloads(ui, p, at, &download),
            }
        }
    }
}

/// How much is here of the recording it is worked out from, in the room for its picture.
fn downloads(ui: &mut Ui, p: &Palette, at: Rect, download: &Download) {
    let words = tr!("Downloading {name}", name = download.name);
    let count = RichText::new(download.count()).font(p.figures.clone());
    let tall = ui.text_style_height(&TextStyle::Body) + p.figures.size;
    let at = Rect::from_center_size(at.center(), vec2(at.width() - 2.0 * INSIDE, tall));
    let ui = &mut ui.new_child(UiBuilder::new().max_rect(at));
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.add(Label::new(RichText::new(words).color(p.ink_2)).truncate());
    ui.add(Label::new(count.color(p.ink)).extend());
}

impl Tried {
    /// Whether it had something to draw.
    fn draw(&mut self, ui: &mut Ui, p: &Palette, (at, beside): (Rect, Rect)) -> bool {
        let whole = 0..self.viewer.recording(|r| r.length());
        let of = (self.channel, whole);
        let id = Id::unique("what is worked out");
        let Some((least, greatest)) = self.pictures.draw(ui, (id, at), &self.viewer, of, None, p)
        else {
            return false;
        };
        let ends = [(greatest, Align::Min), (least, Align::Max)];
        for (value, end) in ends {
            let layout = Layout::right_to_left(end);
            let mut ui = ui.new_child(UiBuilder::new().max_rect(beside).layout(layout));
            if let Some(value) = self.viewer.valued(self.channel, value) {
                let font = FontId::new(FIGURE, p.figures.family.clone());
                let words = RichText::new(value).font(font).color(p.ink);
                ui.add(Label::new(words).extend());
            }
        }
        true
    }
}

/// Has a worker do `work`, and open what it made to draw the channel `name` of it.
fn start(
    ctx: &Context,
    work: Work,
    name: String,
) -> Result<(Pending<Result<Tried, String>>, Converting), String> {
    let progress = Progress::new(ctx);
    let (works, on) = (Arc::clone(&progress), ctx.clone());
    let pending = Pending::spawn(ctx, "tickwave trial", move || {
        let spool = work(&works)?;
        let viewer = Viewer::open(&on, spool.path()).map_err(|e| e.to_string())?;
        let channel = viewer.recording(|r| r.channels().iter().position(|c| c.name == name));
        Ok(Tried {
            channel: channel.ok_or_else(|| tr!("there is no {name} in it", name))?,
            viewer,
            pictures: Pictures::default(),
            _spool: spool,
        })
    });
    let pending = pending.map_err(|e| e.to_string())?;
    Ok((pending, Converting(progress)))
}
