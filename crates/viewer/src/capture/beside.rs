//! What the recording's corner reads of it, and has it do (`crate::corner`).

use eframe::egui::{Context, Rect, Vec2, vec2};
use escapement_tickwave_egui::shelf::Writes;
use escapement_tickwave_egui::view::readouts::format_count;
use escapement_tickwave_egui::{RecordLine, Settings, Shown};
use escapement_tickwave_words::{of, tr, tr_n};

use super::writing::{About, Then};
use super::{Capture, Offer};
use crate::facts::Described;

/// What the corner takes where no strip is drawn, over it, and how tall the lane under it is: as the
/// graph has them at first.
const ALONE: Vec2 = vec2(232.0, 40.0);
const OVER: f32 = 8.0;
const LANE: f32 = 30.0;

/// Where the corner lies: its name left of the strip, and under that the lane past back, forward and
/// the whole recording; and at the strip's end, the line under how long nothing has come of one still
/// being written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beside {
    pub name: Rect,
    pub lane: Rect,
    pub quiet: Option<Rect>,
}

impl Beside {
    /// At the top left of `at`, where no strip is drawn.
    pub fn alone(at: Rect) -> Self {
        let name = Rect::from_min_size(at.min + vec2(0.0, OVER), ALONE);
        let lane = Rect::from_min_size(name.left_bottom(), vec2(ALONE.x, LANE));
        Self {
            name,
            lane,
            quiet: None,
        }
    }
}

impl Capture {
    /// Where the corner lies, once the graph has drawn the strip it stands beside.
    pub fn beside(&self) -> Option<Beside> {
        self.corner
    }

    /// Takes where the graph has `shown` it to lie, which the next frame draws it at.
    pub(super) fn lies_beside(&mut self, ctx: &Context, shown: &Shown) {
        let Some(corner) = &shown.corner else {
            return;
        };
        let lies = Some(Beside {
            name: corner.name,
            lane: corner.lane,
            quiet: corner.quiet,
        });
        if self.corner != lies {
            self.corner = lies;
            ctx.request_repaint();
        }
    }

    /// Has the graph leave `wide` points free at the right end of the corner's lane.
    pub fn leaves_lane(&mut self, wide: f32) {
        self.lane_taken = wide;
    }

    /// Whether a note can be written on it, or why not now; None where it takes none.
    pub fn may_note(&self) -> Option<Result<(), &'static str>> {
        let ever = self.off(Offer::Annotate).is_none();
        ever.then(|| self.off(Offer::NewNote).map_or(Ok(()), |why| Err(of(why))))
    }

    /// Whether the reader writes a note, or has asked to while the sidecar is read.
    pub fn writes_note(&self) -> bool {
        let wants = self.annotating.wants.as_ref();
        let writes = wants.is_some_and(|about| !matches!(about, About::Remove(..)));
        writes || self.annotating.writing.is_some()
    }

    /// Has the reader write a note, or lets the one they write go.
    pub fn note(&mut self, ctx: &Context) {
        if !self.writes_note() {
            return self.write(ctx, Writes::New);
        }
        self.annotating.wants = None;
        self.leave_form(Then::Rest);
        ctx.request_repaint();
    }

    pub fn described(&self) -> &Described {
        &self.described
    }

    /// How many notes it has, in words, once they are read.
    pub fn notes_counted(&self) -> String {
        let navigation = &self.navigating.navigation;
        if navigation.failed().is_some() {
            return tr!("could not be read").into();
        }
        if navigation.reading() && navigation.notes().is_empty() {
            return "…".into();
        }
        let count = format_count(navigation.notes().len() as i64);
        match navigation.left_out().len() {
            0 => count,
            n => tr_n!(
                n,
                "{all}, {n} left out",
                all = count,
                n = format_count(n as i64)
            ),
        }
    }

    /// Whose settings its decoders have. None where it has none, and the recording gives it none.
    pub fn decoder_settings(&self) -> Option<Settings> {
        let (decode, _) = self.decoding.decode.as_ref()?;
        let any = !decode.recipe().analyses.is_empty() || !self.decoding.saved.is_empty();
        decode.settings().filter(|_| any)
    }

    /// The recording's settings in place of the reader's, or the reader's back.
    pub fn switch_settings(&mut self) {
        if let Some((decode, state)) = &mut self.decoding.decode {
            decode.switch_settings(state);
        }
    }

    /// Which decoders' items the decode record doesn't give, and why, where any.
    pub fn decoded_from(&self) -> Option<RecordLine> {
        (self.decoding.decode.as_ref()).and_then(|(decode, _)| decode.record_line())
    }
}
