//! A capture's sidecar: the one its viewer reads, what is wrong with it, the document of it that the
//! reader changes, and the note the shelf shows.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui;
use escapement_tickwave_egui::shelf::NoteCard;
use escapement_tickwave_egui::view::format::annotations::{self, MeasureKind};
use escapement_tickwave_egui::view::readouts::{Measure, format_count};
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind};

use super::measures::{Ask, Measures};
use super::writing::{About, Question, Writing};
use crate::annotation_edit::Editing;
use crate::lines::NONE;
use crate::navigation::Selected;
use crate::sidecar::Sidecar;

/// The web's lead over a sidecar's problems.
pub(super) const PROBLEMS_LEAD: &str =
    "The sidecar has problems, so the recording shows without what breaks a rule:";
/// The lead where the whole sidecar is refused and the recording has annotations bundled, which
/// show in its place.
pub(super) const OWN_LEAD: &str =
    "The sidecar has problems, so the recording shows the annotations it holds:";
/// The lead over the problems of a sidecar opened over the capture shown, which keeps its own.
pub(super) const REFUSED_LEAD: &str = "The sidecar has problems, so it wasn't opened:";
/// The most the problems' list takes of the window's height; past it, it scrolls.
const PROBLEMS_HEIGHT: f32 = 96.0;
/// A sidecar with problems: where it is, a line a problem, the lead over them, and whether
/// its box is shown.
pub(super) struct SidecarProblems {
    pub(super) path: PathBuf,
    pub(super) lines: Vec<String>,
    pub(super) lead: &'static str,
    pub(super) shown: bool,
}

/// The sidecar the viewer reads now, shared with the decode's opener.
pub(super) type Viewed = Arc<Mutex<Option<Arc<Sidecar>>>>;

/// The capture's annotations: the sidecar they are read from, and the document of it.
pub(super) struct Annotating {
    pub(super) sidecar: Option<Arc<Sidecar>>,
    /// The sidecar is a file on disk, or would be beside a local recording. Otherwise the first
    /// Save asks where.
    pub(super) placed: bool,
    /// The address a sidecar was read at as the capture opened, and what it had there.
    pub(super) address: Option<(String, Option<Arc<Sidecar>>)>,
    /// The sidecar's problems: the capture is shown with the rest of it, or where none of it is this
    /// recording's to show, without it (`sidecar` is then None).
    pub(super) problems: Option<SidecarProblems>,
    pub(super) measures: Measures,
    /// The notes on an item's card, by their places in the list of this generation: what they
    /// measure is read.
    pub(super) on_item: (u64, Vec<usize>),
    /// The sidecar document, from the first change to a note or the decoders on.
    pub(super) editing: Editing,
    /// The note being written, on the card.
    pub(super) writing: Option<Writing>,
    /// What to write once the document is read and has nothing under way.
    pub(super) wants: Option<About>,
    pub(super) asking: Option<Question>,
    /// The sidecar the viewer reads now, which the decode's opener reads each time it opens the
    /// recording: a decode bound again in place takes the document's text as it is then.
    pub(super) viewed: Viewed,
}

impl Annotating {
    /// The capture as it opens with `sidecar`, which Save writes where it stands where `placed`, or
    /// without the one `problems` tells of.
    pub(super) fn new(
        sidecar: Option<Arc<Sidecar>>,
        placed: bool,
        problems: Option<SidecarProblems>,
    ) -> Self {
        Self {
            sidecar: sidecar.clone(),
            placed,
            address: None,
            problems,
            measures: Measures::default(),
            on_item: Default::default(),
            editing: Editing::Idle,
            writing: None,
            wants: None,
            asking: None,
            viewed: Arc::new(Mutex::new(sidecar)),
        }
    }

    /// The recording has grown: a measure is read again.
    pub(super) fn grew(&mut self) {
        self.measures.grew();
    }

    /// The sidecar as saved, where it is a file of its own rather than in the recording, and
    /// whether that is on disk at its path.
    pub(super) fn own_sidecar(&self) -> Option<(&Sidecar, bool)> {
        match self.editing.document() {
            Some(document) => document.own_sidecar(),
            None => self.sidecar.as_deref().map(|s| (s, self.placed)),
        }
    }

    /// The sidecar the decode's opener reads.
    pub(super) fn viewed(&self) -> std::sync::MutexGuard<'_, Option<Arc<Sidecar>>> {
        self.viewed.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The sidecar the viewer reads: the document's text where it has changes, else the
    /// capture's own sidecar, or None for the recording's bundled one.
    pub(super) fn read_sidecar(&self) -> Option<Arc<Sidecar>> {
        (self.editing.document())
            .filter(|d| d.changed())
            .map(|d| d.previewed())
            .or_else(|| self.sidecar.clone())
    }

    /// A sidecar opened over this capture, `opened` read with it: where none of it shows, this
    /// capture keeps its own annotations and its box lists the other's problems, and it says so.
    /// Where the sidecar opened, false, and `opened` takes this capture's place.
    pub(super) fn refuse(&mut self, opened: &mut Annotating) -> bool {
        if opened.sidecar.is_some() {
            return false;
        }
        let Some(problems) = opened.problems.take() else {
            return false;
        };
        self.problems = Some(SidecarProblems {
            lead: REFUSED_LEAD,
            shown: true,
            ..problems
        });
        true
    }

    /// The sidecar's problems under the toolbar, from the capture's first frame until closed: the
    /// lead, then a line a problem, scrolling past a few.
    pub(super) fn show_problems(&mut self, ui: &mut egui::Ui) {
        let Some(problems) = self.problems.as_mut().filter(|p| p.shown) else {
            return;
        };
        egui::Panel::top("sidecar problems")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let lead =
                        egui::RichText::new(problems.lead).color(ui.visuals().error_fg_color);
                    ui.label(lead)
                        .on_hover_text(problems.path.display().to_string());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            problems.shown = false;
                        }
                    });
                });
                // At least its bound where the lines fill it: the panel is as tall as its first
                // frame's content, which a scroll area otherwise sizes to the room it is offered.
                egui::ScrollArea::vertical()
                    .id_salt("sidecar problems")
                    .max_height(PROBLEMS_HEIGHT)
                    .min_scrolled_height(PROBLEMS_HEIGHT)
                    .show(ui, |ui| {
                        for line in &problems.lines {
                            ui.label(line);
                        }
                    });
            });
    }

    /// What the card of `shown` says, and why the reader can't write now where they can't. What it
    /// measures is read on a worker.
    pub(super) fn card(
        &mut self,
        shown: &Selected,
        channels: &[ChannelInfo],
        off: Option<&'static str>,
    ) -> NoteCard {
        let place = (self.editing.document()).and_then(|d| d.place(shown.id));
        let place = place.map(|(at, of)| {
            let [at, of] = [at + 1, of].map(|n| format_count(n as i64));
            format!("{at} of {of}")
        });
        let id = (shown.id != shown.title).then(|| shown.id.to_owned());
        let on = Some(shown.channels.join(", ")).filter(|on| !on.is_empty());
        let about = (shown.about.iter()).map(|(what, of)| (*what, Some(of.clone())));
        let figures = [("id", id), ("kind", shown.kind.map(str::to_owned))]
            .into_iter()
            .chain([("channels", on)])
            .chain(about)
            .chain([("in the file", place)]);
        let place = |name: &String| channels.iter().position(|c| c.name == *name);
        NoteCard {
            heading: shown.title.to_owned(),
            when: shown.when.clone(),
            reads: (shown.measure.clone()).map(|of| self.reading((shown.id, of), channels)),
            text: (shown.text.map(str::trim))
                .filter(|text| !text.is_empty())
                .map(str::to_owned),
            figures: figures
                .filter_map(|(what, says)| Some((what.to_owned(), says?)))
                .collect(),
            channels: shown.channels.iter().filter_map(place).collect(),
            generated: shown.generated(),
            off,
        }
    }

    /// What annotation `id` measures, in words, as a reference's preview states it: empty while that
    /// is read.
    pub(super) fn reading(
        &mut self,
        (id, (measure, span)): (&str, (&annotations::Measure, Range<i64>)),
        channels: &[ChannelInfo],
    ) -> String {
        let name = &measure.channel;
        let digital = |c: &ChannelInfo| c.name == *name && c.kind == ChannelKind::Digital;
        let Some(channel) = channels.iter().position(digital) else {
            // The web view's words.
            return format!("annotation {id} measures {name}, which is not a digital channel");
        };
        let what = match measure.what {
            MeasureKind::Rate => Measure::Rate,
            MeasureKind::Period => Measure::Period,
            MeasureKind::Duration => Measure::Duration,
        };
        let ask = Ask {
            channel,
            span,
            what,
            moves: false,
        };
        match self.measures.of(ask) {
            Some(Ok(Some(r))) => format!("{name} {} {}", r.value, r.note),
            Some(Ok(None)) => format!("{name} {NONE}"),
            Some(Err(why)) => why,
            None => String::new(),
        }
    }
}
