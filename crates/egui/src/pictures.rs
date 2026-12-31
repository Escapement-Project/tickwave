//! Small traces of an open recording, as beside the fields of a form: each of one channel, over a stretch.

use std::collections::HashMap;
use std::ops::Range;

use egui::{Id, Rect, Ui};
use escapement_tickwave_view::Drawn;

use crate::draw::fitted;
use crate::palette::Palette;
use crate::small::{Look, Read};
use crate::viewer::{Pending, PictureAsk, PictureOf, PictureRead, ReadAs, Viewer};

/// The traces of one form, which its host keeps while the form is open. The viewer's own thread
/// reads them, all of a frame's in one go: one that isn't read yet has its room, and one whose
/// stretch changed goes on drawing the one before.
#[derive(Default)]
pub struct Pictures {
    /// Those of each viewer, by its id.
    of: HashMap<u64, Traces>,
    pass: u64,
}

#[derive(Default)]
struct Traces {
    of: Option<ReadAs>,
    held: HashMap<Id, Picture>,
    pending: Option<Pending<Vec<PictureRead>>>,
    pass: u64,
}

impl std::fmt::Debug for Pictures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pictures").finish_non_exhaustive()
    }
}

struct Picture {
    wants: PictureOf,
    read: Option<Drawable>,
    pass: u64,
}

struct Drawable {
    of: PictureOf,
    read: Read,
    look: Option<Look>,
    /// The least and greatest value over the stretch.
    reach: Option<(f64, f64)>,
}

impl Pictures {
    /// Draws what `channel` of `viewer` did over `stretch` in `rect`, as the trace `id` of the form.
    /// An analog one is on `scale`, from the value at the rect's foot to the one at its top, and cut
    /// off past them; with none, on its own least and greatest value there, which are returned
    /// either way.
    pub fn draw(
        &mut self,
        ui: &Ui,
        (id, rect): (Id, Rect),
        viewer: &Viewer,
        (channel, stretch): (usize, Range<i64>),
        scale: Option<(f64, f64)>,
        p: &Palette,
    ) -> Option<(f64, f64)> {
        let pass = ui.ctx().cumulative_pass_nr();
        if self.pass != pass {
            let last = std::mem::replace(&mut self.pass, pass);
            self.of.retain(|_, traces| traces.pass == last);
        }
        let traces = self.of.entry(viewer.id()).or_default();
        traces.begin(pass, viewer);
        let columns = (rect.width() * ui.ctx().pixels_per_point()).round();
        let wants = PictureOf {
            channel,
            stretch,
            columns: columns.max(1.0) as u32,
        };
        let held = traces.held.entry(id).or_insert_with(|| Picture {
            wants: wants.clone(),
            read: None,
            pass,
        });
        held.pass = pass;
        held.read.take_if(|r| r.of.channel != channel);
        if held.wants != wants {
            held.wants = wants;
        }
        if held.missing() && traces.pending.is_none() {
            ui.ctx().request_repaint();
        }
        // No value has a place on a scale of no height, or without an end.
        let scale = match scale {
            Some((lo, hi)) if !(hi - lo).is_finite() => None,
            Some(level) if level.0 == level.1 => Some(fitted(level, false)),
            scale => scale,
        };
        let drawn = held.read.as_mut()?;
        if Look::takes(&mut drawn.look, ui, rect, (scale, p)) {
            drawn.read.drawn = None;
        }
        if let Some(look) = &drawn.look {
            let clip = ui.clip_rect().intersect(rect);
            let shapes = drawn
                .read
                .shapes(ui, rect, look, viewer.recording(|r| r.timebase()));
            ui.painter().with_clip_rect(clip).extend(shapes);
        }
        drawn.reach
    }
}

impl Traces {
    /// The first of a pass takes in what was read, and asks for what the pass before lacked.
    fn begin(&mut self, pass: u64, viewer: &Viewer) {
        if self.pass == pass {
            return;
        }
        let last = std::mem::replace(&mut self.pass, pass);
        self.held.retain(|_, held| held.pass == last);
        let of = viewer.read_as();
        if self.of.as_ref() != Some(&of) {
            (self.of, self.pending) = (Some(of), None);
            self.held.values_mut().for_each(|held| held.read = None);
        }
        if let Some(read) = self.pending.as_ref().and_then(Pending::poll) {
            self.pending = None;
            for (id, of, answer) in read.into_iter().flatten() {
                let held = self.held.get_mut(&id);
                let Some(held) = held.filter(|h| h.wants.channel == of.channel) else {
                    continue;
                };
                let reach = match answer.as_ref().and_then(|a| a.channels.first()) {
                    Some(Drawn::Analog { fit, .. }) => *fit,
                    _ => None,
                };
                held.read = Some(Drawable {
                    of,
                    read: Read::of(answer),
                    look: None,
                    reach,
                });
            }
        }
        let missing = self.held.iter().filter(|(_, held)| held.missing());
        let wants: Vec<_> = missing
            .map(|(id, held)| (*id, held.wants.clone()))
            .collect();
        if !wants.is_empty() && self.pending.is_none() {
            self.pending = Some(viewer.aside(PictureAsk(wants)));
        }
    }
}

impl Picture {
    fn missing(&self) -> bool {
        self.read.as_ref().is_none_or(|r| r.of != self.wants)
    }
}
