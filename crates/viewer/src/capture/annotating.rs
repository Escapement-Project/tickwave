//! A capture's sidecar: the one its viewer reads, what is wrong with it, the document the editor
//! edits, and the annotation the Annotations tab shows.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use eframe::egui;
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_egui::view::format::annotations::MeasureKind;
use escapement_tickwave_egui::view::readouts::{Measure, Reading, format_count, measure_reading};
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind, Error, Recording};
use escapement_tickwave_egui::{Palette, Viewer};

use super::notes_tab::Together;
use crate::annotation_edit::{EVERY, Editing};
use crate::lines::{Line, NONE, WAITING, figures, words};
use crate::look;
use crate::measurements;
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
/// The size of the title of the annotation the tab shows, and the height of a row about it.
const TITLE: f32 = 14.0;
const ROW: f32 = 18.0;

/// A sidecar with problems: where it is, a line a problem, the lead over them, and whether
/// its box is shown.
pub(super) struct SidecarProblems {
    pub(super) path: PathBuf,
    pub(super) lines: Vec<String>,
    pub(super) lead: &'static str,
    pub(super) shown: bool,
}

/// A measure to read: a digital channel's edges over a span.
#[derive(Clone, PartialEq)]
pub(super) struct MeasureAsk {
    channel: usize,
    span: Range<i64>,
    what: Measure,
}

/// A measure's reading, as the web's insets read it: the span's edges and gaps, to the digit of
/// the channel's source's tick.
fn read_measure(
    r: &Recording,
    ask: &MeasureAsk,
    cancel: &AtomicBool,
) -> Result<Option<Reading>, Error> {
    let MeasureAsk {
        channel,
        span,
        what,
    } = ask;
    let edges = r.source_edges(*channel, span.clone(), cancel)?;
    Ok(measure_reading(*what, &edges, r.timebase()))
}

/// A measure's name in the panel's line: "rate of SWCLK".
fn measure_word(what: Measure) -> &'static str {
    match what {
        Measure::Rate => "rate",
        Measure::Period => "period",
        Measure::Duration => "duration",
    }
}

/// The sidecar the viewer reads now, shared with the decode's opener.
pub(super) type Viewed = Arc<Mutex<Option<Arc<Sidecar>>>>;

/// The capture's annotations: the sidecar they are read from, and the editor's document of it.
pub(super) struct Annotating {
    pub(super) sidecar: Option<Arc<Sidecar>>,
    /// The sidecar is a file on disk, or would be beside a local recording. Otherwise the editor's
    /// first Save asks where.
    pub(super) placed: bool,
    /// The address a sidecar was read at as the capture opened, and what it had there.
    pub(super) address: Option<(String, Option<Arc<Sidecar>>)>,
    /// The sidecar's problems: the capture is shown with the rest of it, or where none of it is this
    /// recording's to show, without it (`sidecar` is then None).
    pub(super) problems: Option<SidecarProblems>,
    /// The measure reading of the annotation the Annotations tab shows.
    pub(super) measure: measurements::Read<MeasureAsk, Result<Option<Reading>, Error>>,
    /// The form is open in the Annotations tab, under the list.
    pub(super) editor_open: bool,
    /// The sidecar document the form edits, kept while it is closed.
    pub(super) editing: Editing,
    /// Where the list and the form last stood together, while the tab shows both.
    pub(super) together: Option<Together>,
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
            measure: Default::default(),
            editor_open: false,
            editing: Editing::Idle,
            together: None,
            viewed: Arc::new(Mutex::new(sidecar)),
        }
    }

    /// The recording has grown: a measure is read again.
    pub(super) fn grew(&mut self) {
        self.measure.grew();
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

    /// The annotation the panel shows: its title, times and text, its measure, and what it is on
    /// and from.
    pub(super) fn details(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        shown: &Selected,
        channels: &[ChannelInfo],
        viewer: &Arc<Viewer>,
    ) {
        let title = desktop::text(desktop::Role::Instruction, shown.title).size(TITLE);
        ui.add(egui::Label::new(title).wrap());
        let mono = |text: &str| egui::RichText::new(text).font(palette.figures.clone());
        ui.label(mono(&shown.times).color(palette.ink_2));
        if let Some(text) = shown.text {
            ui.add(egui::Label::new(text).wrap());
        }
        self.reading(ui, palette, shown, channels, viewer);
        let on = match shown.channels {
            [] => EVERY.to_owned(),
            on => on.join(", "),
        };
        let place = (self.editing.document()).and_then(|d| d.place(shown.id));
        let place = place.map(|(at, of)| {
            let [at, of] = [at + 1, of].map(|n| format_count(n as i64));
            format!("{at} of {of} in the file")
        });
        let kind = shown.kind.map(str::to_owned);
        let rows = [("Channels", Some(on)), ("Kind", kind)]
            .into_iter()
            .chain([("ID", Some(shown.id.to_owned()))])
            .chain((shown.from.iter()).map(|(what, of)| (*what, Some(of.clone()))))
            .chain([("Place", place)]);
        egui::Grid::new("the annotation chosen")
            .num_columns(2)
            .spacing([14.0, 4.0])
            .min_row_height(ROW)
            .show(ui, |ui| {
                for (what, says) in rows {
                    let Some(says) = says else { continue };
                    ui.label(look::quiet(ui, what));
                    ui.add(egui::Label::new(mono(&says)).wrap());
                    ui.end_row();
                }
            });
    }

    /// The measure of the annotation the panel shows, with its reading, which a worker reads.
    fn reading(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        shown: &Selected,
        channels: &[ChannelInfo],
        viewer: &Arc<Viewer>,
    ) {
        let mut ask = None;
        if let Some((measure, span)) = shown.measure.clone() {
            let channel = (channels.iter())
                .position(|c| c.name == measure.channel && c.kind == ChannelKind::Digital);
            match channel {
                Some(channel) => {
                    let what = match measure.what {
                        MeasureKind::Rate => Measure::Rate,
                        MeasureKind::Period => Measure::Period,
                        MeasureKind::Duration => Measure::Duration,
                    };
                    let name = format!("{} of {}:", measure_word(what), measure.channel);
                    ask = Some((
                        MeasureAsk {
                            channel,
                            span,
                            what,
                        },
                        name,
                    ));
                }
                // The web view's words.
                None => {
                    let problem = format!(
                        "annotation {} measures {}, which is not a digital channel",
                        shown.id, measure.channel
                    );
                    Line(vec![words(problem)]).show(ui, palette);
                }
            }
        }
        let (ask, name) = ask.unzip();
        let ctx = ui.ctx().clone();
        (self.measure).ask(&ctx, viewer, (ask, false), "tickwave measure", read_measure);
        let Some(name) = name else {
            return;
        };
        let reading = match (&self.measure.answer, &self.measure.problem) {
            (Some(Ok(Some(r))), _) => vec![figures(r.value.clone()), words(r.note.clone())],
            (Some(Ok(None)), _) => vec![figures(NONE)],
            (Some(Err(error)), _) => vec![words(error.to_string())],
            (None, Some(problem)) => vec![words(problem.clone())],
            (None, None) => vec![figures(WAITING)],
        };
        let mut parts = vec![words(name)];
        parts.extend(reading);
        Line(parts).show(ui, palette);
    }
}
