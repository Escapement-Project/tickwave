//! The annotation editor beside the plot, and the sidecar document it edits. The capture keeps the
//! document while the editor is closed. Each change applied shows in the plot at once: the
//! document checks it and the viewer reads the new text (`Viewer::annotate`) on a worker. Save
//! writes the file and the capture stays as it is.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_desktop::rfd::AsyncFileDialog;
use escapement_tickwave_desktop::{Pending, Role, Stopped, picker, text};
use escapement_tickwave_egui::Viewer;
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind};
use escapement_tickwave_format::annotations::{self, Included, Time};
use escapement_tickwave_format::edit::{self, Fields, MeasureField, Op};
use escapement_tickwave_format::record::MAX_BUNDLE;

use crate::capture::filename;
use crate::lines::live;
use crate::sidecar::Sidecar;

/// The editor's width: the form's fields never change it, so the plot beside it doesn't move.
pub const EDITOR_WIDTH: f32 = 400.0;

/// What New annotation says where there is no span to take: the web's words.
pub const NO_SPAN: &str =
    "Select a span first, by dragging along the time axis, or place cursor A with a click.";

/// The sidecar document, from the first time the editor opens.
#[derive(Default)]
pub enum Editing {
    #[default]
    Idle,
    Loading(Pending<Result<Document, String>>),
    Ready(Box<Document>),
    Failed(String),
}

/// What the capture takes in when a change to the document lands.
pub enum Landed {
    /// The viewer reads the document's text, or the baseline's again; `aliases` where the
    /// decoded items' aliases changed with it, which a decode binds only as it starts.
    Shown { aliases: bool },
    /// The sidecar saved, which the capture reads from now on.
    Saved(Arc<Sidecar>),
}

/// Where a new annotation can lie, as the plot has it when New annotation or Use plot span is
/// pressed, and the panel's annotation.
pub struct Plot {
    pub selection: Option<Range<i64>>,
    pub a: Option<i64>,
    pub selected_id: Option<String>,
}

pub struct Document {
    capture: PathBuf,
    viewer: Arc<Viewer>,
    /// The sidecar as last saved, or as the capture read it: what discarding puts back.
    baseline: Arc<Sidecar>,
    /// The baseline is a file of its own, not the recording's bundle or a new sidecar.
    external: bool,
    /// A sidecar started here, saved nowhere yet.
    fresh: bool,
    hand: String,
    entries: Vec<Fields>,
    draft: Option<Draft>,
    channels: Vec<ChannelInfo>,
    roles: Vec<String>,
    problem: Option<String>,
    /// What the last save said, until the next change.
    done: Option<String>,
    /// Where Save a copy wrote.
    notice: Option<String>,
    pending: Option<Pending<Result<Outcome, String>>>,
    /// A Save a copy dialog that is open, and what to write where it says.
    dialog: Option<(Pending<Option<PathBuf>>, Output)>,
    confirm_discard: bool,
    confirm_remove: bool,
}

enum Output {
    Save,
    Export,
    Bundle,
}

enum Outcome {
    Applied {
        hand: String,
        entries: Vec<Fields>,
        selected: Option<usize>,
        aliases: bool,
    },
    Discarded {
        aliases: bool,
    },
    Saved(Sidecar),
    Copied(PathBuf),
}

impl Editing {
    /// Reads the sidecar to edit on a worker: `sidecar` where the capture has one of its own, else
    /// the one the recording bundles, else a new one beside the capture.
    pub fn open(
        ctx: &egui::Context,
        capture: PathBuf,
        viewer: Arc<Viewer>,
        sidecar: Option<Arc<Sidecar>>,
        channels: Vec<ChannelInfo>,
        selected_id: Option<String>,
    ) -> Self {
        match Pending::spawn(ctx, "load annotations", move || {
            Document::open(capture, viewer, sidecar, channels, selected_id)
        }) {
            Ok(pending) => Self::Loading(pending),
            Err(error) => Self::Failed(error.to_string()),
        }
    }

    /// Takes in the document once read, and a change once it lands.
    pub fn poll(&mut self) -> Option<Landed> {
        if let Self::Loading(pending) = self {
            match pending.poll()? {
                Ok(Ok(doc)) => *self = Self::Ready(Box::new(doc)),
                Ok(Err(error)) => *self = Self::Failed(error),
                Err(Stopped) => *self = Self::Failed("The annotation reader stopped.".into()),
            }
        }
        match self {
            Self::Ready(doc) => doc.poll(),
            _ => None,
        }
    }

    pub fn document(&self) -> Option<&Document> {
        match self {
            Self::Ready(doc) => Some(doc),
            _ => None,
        }
    }

    /// The editor's panel: its head and its save state, then the document's controls, list and
    /// form.
    pub fn show(&mut self, ui: &mut egui::Ui, frame: Option<&eframe::Frame>, plot: &Plot) {
        ui.label(text(Role::Title, "Edit annotations"));
        match self {
            Self::Idle | Self::Loading(_) => {
                ui.label("Reading the sidecar…");
            }
            Self::Failed(error) => {
                ui.colored_label(ui.visuals().error_fg_color, error.as_str());
            }
            Self::Ready(doc) => doc.show(ui, frame, plot),
        }
    }
}

impl Document {
    fn open(
        capture: PathBuf,
        viewer: Arc<Viewer>,
        sidecar: Option<Arc<Sidecar>>,
        channels: Vec<ChannelInfo>,
        selected_id: Option<String>,
    ) -> Result<Self, String> {
        let external = sidecar.is_some();
        let mut fresh = false;
        let baseline = match sidecar {
            Some(sidecar) => sidecar,
            None => Arc::new(viewer.recording(|r| {
                let path = Sidecar::adjacent(&capture);
                if let Some(bundled) = r.bundled_sidecar(MAX_BUNDLE).map_err(message)? {
                    return Sidecar::from_bundle(path, bundled.files);
                }
                fresh = true;
                let hand = edit::edit(
                    "",
                    &Op::Start {
                        recording: filename(&capture),
                        recording_id: r
                            .content_id()
                            .ok_or("Finish the capture before editing annotations.")?
                            .to_string(),
                    },
                )
                .map_err(message)?;
                Ok(Sidecar {
                    path,
                    hand,
                    files: Vec::new(),
                })
            })?),
        };
        let hand = baseline.hand.clone();
        let entries = edit::fields(&hand).map_err(message)?;
        let (roles, _) = annotations::roles(&hand, &baseline.included());
        let draft = selected_id
            .as_ref()
            .and_then(|id| {
                entries
                    .iter()
                    .position(|fields| fields.id.as_ref() == Some(id))
            })
            .map(|i| Draft::new(Some(i), entries[i].clone()));
        Ok(Self {
            capture,
            viewer,
            baseline,
            external,
            fresh,
            hand,
            entries,
            draft,
            channels,
            roles: roles.into_iter().map(|role| role.name).collect(),
            problem: None,
            done: None,
            notice: None,
            pending: None,
            dialog: None,
            confirm_discard: false,
            confirm_remove: false,
        })
    }

    /// The text differs from the baseline's: changes not saved.
    pub fn changed(&self) -> bool {
        self.hand != self.baseline.hand
    }

    /// The save state, in the web's words (`showState`): a sidecar started here reads as one not
    /// saved yet until its first save, not as one with changes.
    pub fn state(&self) -> String {
        if self.fresh {
            "New sidecar, not saved yet".into()
        } else if self.changed() {
            "Changes not saved".into()
        } else {
            self.done.clone().unwrap_or_default()
        }
    }

    /// What the last change said went wrong.
    #[cfg(test)]
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// The form's start and end, as typed.
    #[cfg(test)]
    pub fn draft_times(&self) -> Option<(&str, &str)> {
        (self.draft.as_ref()).map(|d| (d.start.as_str(), d.end.as_str()))
    }

    /// The sidecar as the viewer reads it now: the document's text, with the baseline's place
    /// and includes.
    pub fn previewed(&self) -> Arc<Sidecar> {
        Arc::new(Sidecar {
            path: self.baseline.path.clone(),
            hand: self.hand.clone(),
            files: self.baseline.files.clone(),
        })
    }

    fn show(&mut self, ui: &mut egui::Ui, frame: Option<&eframe::Frame>, plot: &Plot) {
        self.poll_dialog(ui.ctx());
        ui.add(egui::Label::new(self.baseline.path.display().to_string()).truncate());
        let state = ui.add(egui::Label::new(self.state()).truncate());
        live(ui, state.id);
        // Under the head the body scrolls: in a short window the form runs past the panel's foot.
        egui::ScrollArea::vertical()
            .id_salt("editor body")
            .auto_shrink([false, false])
            .show(ui, |ui| self.body(ui, frame, plot));
    }

    /// The editor under its head: the controls, the list, the form, and what the last change said.
    fn body(&mut self, ui: &mut egui::Ui, frame: Option<&eframe::Frame>, plot: &Plot) {
        let dirty = self.draft.as_ref().is_some_and(Draft::changed);
        let idle = self.pending.is_none() && self.dialog.is_none();
        ui.add_enabled_ui(idle, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!dirty, egui::Button::new("New annotation"))
                    .clicked()
                {
                    self.new_draft(None, plot);
                }
                if let Some(id) = plot.selected_id.as_ref().filter(|id| id.contains('/'))
                    && ui
                        .add_enabled(!dirty, egui::Button::new("Name selected marker"))
                        .clicked()
                {
                    self.new_draft(Some(id.clone()), plot);
                }
                if ui
                    .add_enabled(
                        !dirty && (!self.external || self.changed()),
                        egui::Button::new("Save sidecar"),
                    )
                    .clicked()
                {
                    self.write(ui.ctx(), self.baseline.path.clone(), Output::Save);
                }
                ui.add_enabled_ui(!dirty, |ui| self.save_a_copy(ui, frame));
                if ui
                    .add_enabled(self.changed(), egui::Button::new("Discard changes…"))
                    .clicked()
                {
                    self.confirm_discard = true;
                }
            });
            if self.confirm_discard {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Discard changes to this sidecar?");
                    if ui.button("Discard changes").clicked() {
                        self.discard(ui.ctx());
                    }
                    if ui.button("Keep editing").clicked() {
                        self.confirm_discard = false;
                    }
                });
            }
            ui.separator();
            let row = ui.spacing().interact_size.y;
            egui::ScrollArea::vertical()
                .id_salt("hand-written annotations")
                .max_height(2.5 * row)
                .show_rows(ui, row, self.entries.len(), |ui, rows| {
                    for index in rows {
                        let entry = &self.entries[index];
                        let id = entry.id.as_deref().unwrap_or_default();
                        let selected = self.draft.as_ref().and_then(|draft| draft.index);
                        let title = match entry.label.as_deref() {
                            Some(label) if label != id => format!("{label} · {id}"),
                            _ => id.to_owned(),
                        };
                        if ui
                            .add_enabled(
                                !dirty,
                                egui::Button::selectable(selected == Some(index), title).truncate(),
                            )
                            .clicked()
                        {
                            self.draft = Some(Draft::new(Some(index), entry.clone()));
                            self.confirm_remove = false;
                            self.problem = None;
                        }
                    }
                });
            if self.draft.is_some() {
                ui.separator();
                self.form(ui, plot);
            } else if self.entries.is_empty() {
                ui.label("No hand-written annotations.");
            }
        });
        if self.pending.is_some() {
            ui.label("Working…");
        } else if let Some(problem) = &self.problem {
            egui::ScrollArea::vertical()
                .id_salt("annotation error")
                .max_height(54.0)
                .show(ui, |ui| {
                    ui.colored_label(ui.visuals().error_fg_color, problem)
                });
        } else if let Some(notice) = &self.notice {
            ui.add(egui::Label::new(notice).truncate())
                .on_hover_text(notice);
        }
    }

    /// The Save a copy menu: the sidecar and its includes, or the capture with the sidecar in it,
    /// each where a file dialog says.
    fn save_a_copy(&mut self, ui: &mut egui::Ui, frame: Option<&eframe::Frame>) {
        ui.menu_button("Save a copy", |ui| {
            for (label, output, source, extension) in [
                (
                    "Sidecar and includes…",
                    Output::Export,
                    self.baseline.path.clone(),
                    "toml",
                ),
                (
                    "Capture with sidecar…",
                    Output::Bundle,
                    self.capture.clone(),
                    "tickwave",
                ),
            ] {
                if ui.button(label).clicked() {
                    ui.close();
                    let mut dialog = AsyncFileDialog::new()
                        .set_title(label.trim_end_matches('…'))
                        .set_file_name(match output {
                            Output::Bundle => format!(
                                "{}-annotated.tickwave",
                                source.file_stem().unwrap_or_default().to_string_lossy()
                            ),
                            _ => filename(&source),
                        })
                        .add_filter(label.trim_end_matches('…'), &[extension]);
                    if let Some(frame) = frame {
                        dialog = dialog.set_parent(frame);
                    }
                    if let Some(parent) = source.parent() {
                        dialog = dialog.set_directory(parent);
                    }
                    match picker::save_file(ui.ctx(), dialog) {
                        Ok(picked) => self.dialog = Some((picked, output)),
                        Err(error) => {
                            self.problem = Some(format!("Could not show the file dialog: {error}"))
                        }
                    }
                    break;
                }
            }
        });
    }

    fn poll_dialog(&mut self, ctx: &egui::Context) {
        let Some(picked) = self.dialog.as_ref().and_then(|(picked, _)| picked.poll()) else {
            return;
        };
        let Some((_, output)) = self.dialog.take() else {
            return;
        };
        match picked {
            Ok(Some(path)) => self.write(ctx, path, output),
            Ok(None) => {}
            Err(Stopped) => self.problem = Some("The file dialog stopped.".into()),
        }
    }

    /// A new annotation, or a name for the generated one `target`, on the plot's selection or
    /// cursor A; with neither, the web's words, and no form.
    fn new_draft(&mut self, target: Option<String>, plot: &Plot) {
        let named = target.is_some();
        let mut draft = Draft::new(
            None,
            Fields {
                target,
                ..Fields::default()
            },
        );
        self.confirm_remove = false;
        self.problem = None;
        if !named && !draft.take_span(plot) {
            self.draft = None;
            self.problem = Some(NO_SPAN.into());
            return;
        }
        draft.suggest_id(&self.entries);
        self.draft = Some(draft);
    }

    fn form(&mut self, ui: &mut egui::Ui, plot: &Plot) {
        let draft = self.draft.as_mut().unwrap();
        let index = draft.index;
        let mut submit = None;
        let mut cancel = false;
        let mut untaken = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if index.is_some() { "Apply" } else { "Add" })
                .clicked()
            {
                let fields = draft.fields();
                submit = Some(match index {
                    Some(index) => Op::Replace { index, fields },
                    None => Op::Insert {
                        index: self.entries.len(),
                        fields,
                    },
                });
            }
            if draft.is_timed() && ui.button("Use plot span").clicked() {
                untaken = !draft.take_span(plot);
            }
            cancel = ui.button("Cancel edit").clicked();
            if let Some(index) = index {
                if ui.button("Delete…").clicked() {
                    self.confirm_remove = true;
                }
                if ui
                    .add_enabled(index > 0, egui::Button::new("Move up"))
                    .clicked()
                {
                    submit = Some(Op::Move {
                        from: index,
                        to: index - 1,
                    });
                }
                if ui
                    .add_enabled(
                        index + 1 < self.entries.len(),
                        egui::Button::new("Move down"),
                    )
                    .clicked()
                {
                    submit = Some(Op::Move {
                        from: index,
                        to: index + 1,
                    });
                }
            }
        });
        if untaken {
            self.problem = Some(NO_SPAN.into());
        }
        if cancel {
            self.draft = None;
            self.problem = None;
            self.confirm_remove = false;
            return;
        }
        if let Some(index) = index.filter(|_| self.confirm_remove) {
            ui.horizontal_wrapped(|ui| {
                ui.label("Delete this annotation?");
                if ui.button("Delete annotation").clicked() {
                    submit = Some(Op::Remove { index });
                }
                if ui.button("Keep annotation").clicked() {
                    self.confirm_remove = false;
                }
            });
        }
        if let Some(op) = submit {
            if matches!(op, Op::Move { .. }) && self.draft.as_ref().is_some_and(Draft::changed) {
                self.problem =
                    Some("Apply or cancel the edit before moving the annotation.".into());
                return;
            }
            self.apply(ui.ctx(), op);
        }
        if let Some(draft) = &mut self.draft {
            draft.show(ui, &self.channels, &self.roles, &self.entries);
        }
    }

    /// Applies `op` on a worker: the edit, the sidecar's check, then the viewer reads the new
    /// text, so the plot shows it without a save.
    fn apply(&mut self, ctx: &egui::Context, op: Op) {
        let baseline = Arc::clone(&self.baseline);
        let viewer = Arc::clone(&self.viewer);
        let hand = self.hand.clone();
        self.problem = None;
        self.notice = None;
        match Pending::spawn(ctx, "apply annotations", move || {
            let hand = edit::edit(&hand, &op).map_err(message)?;
            baseline.check_size(&hand)?;
            let included = baseline.included();
            viewer
                .recording(|r| r.check_sidecar(&hand, &included))
                .map_err(message)?;
            let entries = edit::fields(&hand).map_err(message)?;
            let aliases = preview(&viewer, Some((hand.as_str(), included.as_slice())))?;
            let selected = match op {
                Op::Insert { index, .. } | Op::Replace { index, .. } => Some(index),
                Op::Move { to, .. } => Some(to),
                _ => None,
            };
            Ok(Outcome::Applied {
                hand,
                entries,
                selected,
                aliases,
            })
        }) {
            Ok(pending) => self.pending = Some(pending),
            Err(error) => self.problem = Some(error.to_string()),
        }
    }

    /// Puts the baseline back, in the document and, on a worker, in the viewer: a sidecar of
    /// its own as it was saved, else the recording's bundled annotations.
    fn discard(&mut self, ctx: &egui::Context) {
        let baseline = Arc::clone(&self.baseline);
        let viewer = Arc::clone(&self.viewer);
        let external = self.external;
        self.problem = None;
        self.notice = None;
        self.confirm_discard = false;
        self.draft = None;
        match Pending::spawn(ctx, "discard annotations", move || {
            let sidecar = external.then(|| (baseline.hand.as_str(), baseline.included()));
            let aliases = preview(
                &viewer,
                sidecar
                    .as_ref()
                    .map(|(hand, included)| (*hand, &included[..])),
            )?;
            Ok(Outcome::Discarded { aliases })
        }) {
            Ok(pending) => self.pending = Some(pending),
            Err(error) => self.problem = Some(error.to_string()),
        }
    }

    fn write(&mut self, ctx: &egui::Context, path: PathBuf, output: Output) {
        let baseline = Arc::clone(&self.baseline);
        let capture = self.capture.clone();
        let viewer = Arc::clone(&self.viewer);
        let hand = self.hand.clone();
        let external = self.external;
        self.problem = None;
        self.notice = None;
        match Pending::spawn(ctx, "write annotations", move || {
            baseline.check_size(&hand)?;
            viewer
                .recording(|r| r.check_sidecar(&hand, &baseline.included()))
                .map_err(message)?;
            match output {
                Output::Save => {
                    let mut source = std::fs::File::open(&capture).map_err(message)?;
                    let id = crate::annotation_bundle::footer(&mut source)
                        .map_err(message)?
                        .header
                        .content_id;
                    if viewer.recording(|r| r.content_id()) != Some(id) {
                        return Err("The capture changed on disk. Reopen it before saving.".into());
                    }
                    if external {
                        baseline.replace(&hand)?;
                    } else {
                        baseline.copy_to(&path, &hand)?;
                    }
                    // Read back as the next save reads the disk to check it: its includes in the
                    // file's order, which a bundle's need not be.
                    let saved = Sidecar::load(path.clone(), true)?
                        .ok_or_else(|| format!("{} isn't there after the save", path.display()))?;
                    Ok(Outcome::Saved(saved))
                }
                Output::Export => {
                    baseline.copy_to(&path, &hand)?;
                    Ok(Outcome::Copied(path))
                }
                Output::Bundle => {
                    let expected = viewer
                        .recording(|r| r.content_id())
                        .ok_or("Recording has no content ID.")?;
                    crate::annotation_bundle::write(
                        &capture,
                        &path,
                        expected,
                        baseline.bundle_files(hand),
                    )
                    .map_err(message)?;
                    Ok(Outcome::Copied(path))
                }
            }
        }) {
            Ok(pending) => self.pending = Some(pending),
            Err(error) => self.problem = Some(error.to_string()),
        }
    }

    fn poll(&mut self) -> Option<Landed> {
        let outcome = self.pending.as_ref()?.poll()?;
        self.pending = None;
        match outcome {
            Ok(Ok(Outcome::Saved(sidecar))) => {
                let sidecar = Arc::new(sidecar);
                self.done = Some(format!("Saved {}", filename(&sidecar.path)));
                self.baseline = Arc::clone(&sidecar);
                self.external = true;
                self.fresh = false;
                return Some(Landed::Saved(sidecar));
            }
            Ok(Ok(Outcome::Copied(path))) => {
                self.notice = Some(format!("Saved {}", path.display()))
            }
            Ok(Ok(Outcome::Applied {
                hand,
                entries,
                selected,
                aliases,
            })) => {
                self.draft = selected.map(|i| Draft::new(Some(i), entries[i].clone()));
                self.hand = hand;
                self.entries = entries;
                self.done = None;
                self.confirm_remove = false;
                return Some(Landed::Shown { aliases });
            }
            Ok(Ok(Outcome::Discarded { aliases })) => {
                self.hand = self.baseline.hand.clone();
                self.entries = edit::fields(&self.hand).unwrap_or_default();
                return Some(Landed::Shown { aliases });
            }
            Ok(Err(problem)) => self.problem = Some(problem),
            Err(Stopped) => self.problem = Some("The annotation writer stopped.".into()),
        }
        None
    }
}

/// The viewer reads `sidecar`, or the recording's bundled annotations with None. It waits for the
/// viewer's query thread, so it runs on a worker, never on the frame's thread. Whether the decoded
/// items' aliases changed with it.
fn preview(viewer: &Viewer, sidecar: Option<(&str, &[Included<'_>])>) -> Result<bool, String> {
    #[cfg(test)]
    tests::gate(viewer, "preview");
    let aliases = || viewer.recording(|r| r.decoded_aliases().ok());
    let before = aliases();
    viewer.annotate(sidecar).map_err(message)?;
    Ok(aliases() != before)
}

struct Draft {
    index: Option<usize>,
    original: Fields,
    edited: Fields,
    start: String,
    end: String,
    id_typed: bool,
}

impl Draft {
    fn new(index: Option<usize>, original: Fields) -> Self {
        Self {
            index,
            start: time_text(original.start.as_ref()),
            end: time_text(original.end.as_ref()),
            edited: original.clone(),
            original,
            id_typed: index.is_some(),
        }
    }

    fn set_span(&mut self, span: &Range<i64>) {
        self.start = span.start.to_string();
        self.end = if span.is_empty() {
            String::new()
        } else {
            span.end.to_string()
        };
    }

    /// The plot's selection, else a point at cursor A, into the time fields; false with neither.
    fn take_span(&mut self, plot: &Plot) -> bool {
        match (&plot.selection, plot.a) {
            (Some(span), _) => self.set_span(span),
            (None, Some(a)) => self.set_span(&(a..a)),
            (None, None) => return false,
        }
        true
    }

    fn changed(&self) -> bool {
        self.index.is_none()
            || self.edited != self.original
            || self.start != time_text(self.original.start.as_ref())
            || self.end != time_text(self.original.end.as_ref())
    }

    fn is_timed(&self) -> bool {
        self.edited.target.is_none()
    }

    fn fields(&self) -> Fields {
        let mut fields = self.edited.clone();
        if self.is_timed() {
            fields.start = time_value(&self.start, self.original.start.as_ref());
            fields.end = time_value(&self.end, self.original.end.as_ref());
        } else {
            fields.start = None;
            fields.end = None;
        }
        fields
    }

    fn suggest_id(&mut self, entries: &[Fields]) {
        let label = self.edited.label.as_deref().unwrap_or_default();
        let base = label
            .split(|c: char| !c.is_alphanumeric())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-")
            .to_lowercase();
        let base: String = base.chars().take(40).collect();
        let base = base.trim_end_matches('-');
        let base = if base.is_empty() { "annotation" } else { base };
        let taken = |id: &str| entries.iter().any(|entry| entry.id.as_deref() == Some(id));
        self.edited.id = std::iter::once(base.to_owned())
            .chain((2..).map(|n| format!("{base}-{n}")))
            .find(|id| !taken(id));
    }

    fn show(
        &mut self,
        ui: &mut egui::Ui,
        channels: &[ChannelInfo],
        roles: &[String],
        entries: &[Fields],
    ) {
        egui::Grid::new("annotation fields")
            .num_columns(2)
            .show(ui, |ui| {
                if optional_text(ui, "Label", &mut self.edited.label, "") && !self.id_typed {
                    self.suggest_id(entries);
                }
                self.id_typed |= optional_text(ui, "ID", &mut self.edited.id, "stable name");
                optional_text(
                    ui,
                    "Reference",
                    &mut self.edited.target,
                    "generated ID or decoded citation",
                );
                if self.is_timed() {
                    ui.label("Start");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.start)
                            .hint_text("ticks or time with units"),
                    );
                    ui.end_row();
                    ui.label("End");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.end)
                            .hint_text("leave blank for a point"),
                    );
                    ui.end_row();
                }
                ui.label("Channels");
                let title = self
                    .edited
                    .channels
                    .as_ref()
                    .filter(|ch| !ch.is_empty())
                    .map_or("All channels".to_owned(), |ch| {
                        format!("{} selected", ch.len())
                    });
                ui.menu_button(title, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(180.0)
                        .show(ui, |ui| {
                            for channel in channels {
                                let mut checked = self
                                    .edited
                                    .channels
                                    .as_ref()
                                    .is_some_and(|c| c.contains(&channel.name));
                                if ui.checkbox(&mut checked, &channel.name).changed() {
                                    let names = self.edited.channels.get_or_insert_with(Vec::new);
                                    if checked {
                                        names.push(channel.name.clone());
                                    } else {
                                        names.retain(|name| *name != channel.name);
                                        if names.is_empty() {
                                            self.edited.channels = None;
                                        }
                                    }
                                }
                            }
                        });
                });
                ui.end_row();
                optional_text(ui, "Kind", &mut self.edited.kind, "");
                ui.label("Paint");
                egui::ComboBox::from_id_salt("annotation paint")
                    .selected_text(self.edited.paint.as_deref().unwrap_or("None"))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.edited.paint, None, "None");
                        for role in roles {
                            ui.selectable_value(&mut self.edited.paint, Some(role.clone()), role);
                        }
                    });
                ui.end_row();
                ui.label("Measure");
                let title = self.edited.measure.as_ref().map_or_else(
                    || "None".to_owned(),
                    |m| format!("{} {}", m.channel, m.what),
                );
                egui::ComboBox::from_id_salt("annotation measure")
                    .selected_text(title)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.edited.measure, None, "None");
                        for c in channels.iter().filter(|c| c.kind == ChannelKind::Digital) {
                            for what in ["rate", "period", "duration"] {
                                let measure = MeasureField {
                                    channel: c.name.clone(),
                                    what: what.into(),
                                };
                                ui.selectable_value(
                                    &mut self.edited.measure,
                                    Some(measure),
                                    format!("{} {what}", c.name),
                                );
                            }
                        }
                    });
                ui.end_row();
                ui.label("Text");
                let mut text = self.edited.text.clone().unwrap_or_default();
                if ui
                    .add(egui::TextEdit::multiline(&mut text).desired_rows(3))
                    .changed()
                {
                    self.edited.text = (!text.is_empty()).then_some(text);
                }
                ui.end_row();
            });
    }
}

fn optional_text(ui: &mut egui::Ui, label: &str, value: &mut Option<String>, hint: &str) -> bool {
    ui.label(label);
    let mut text = value.clone().unwrap_or_default();
    let changed = ui
        .add(egui::TextEdit::singleline(&mut text).hint_text(hint))
        .changed();
    if changed {
        *value = (!text.is_empty()).then_some(text);
    }
    ui.end_row();
    changed
}

fn time_text(time: Option<&Time>) -> String {
    match time {
        Some(Time::Ticks(tick)) => tick.to_string(),
        Some(Time::Text(text)) => text.clone(),
        None => String::new(),
    }
}

fn time_value(text: &str, original: Option<&Time>) -> Option<Time> {
    if text == time_text(original) {
        return original.cloned();
    }
    let text = text.trim();
    (!text.is_empty()).then(|| match text.parse() {
        Ok(tick) => Time::Ticks(tick),
        Err(_) => Time::Text(text.to_owned()),
    })
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;
    use std::sync::{Condvar, Mutex};
    use std::thread::ThreadId;
    use std::time::{Duration, Instant};

    /// What waits, by the viewer's address and the gate's name ("preview", "catalog"), each with
    /// the thread that holds it: the frame's.
    static HELD: Mutex<Vec<(usize, &'static str, ThreadId)>> = Mutex::new(Vec::new());
    static TURN: Condvar = Condvar::new();

    /// Holds `viewer`'s previews on their workers until the guard drops; one reached on the
    /// calling thread, the frame's, panics.
    pub(crate) fn hold(viewer: &Viewer) -> Held {
        hold_at(viewer, "preview")
    }

    /// Holds `viewer`'s catalog reads the same way.
    pub(crate) fn hold_catalog(viewer: &Viewer) -> Held {
        hold_at(viewer, "catalog")
    }

    fn hold_at(viewer: &Viewer, what: &'static str) -> Held {
        let at = viewer as *const Viewer as usize;
        held().push((at, what, std::thread::current().id()));
        Held(at, what)
    }

    /// The held viewers, whatever a test that panicked holding them left.
    fn held() -> std::sync::MutexGuard<'static, Vec<(usize, &'static str, ThreadId)>> {
        HELD.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) struct Held(usize, &'static str);

    impl Drop for Held {
        fn drop(&mut self) {
            held().retain(|(at, what, _)| (*at, *what) != (self.0, self.1));
            TURN.notify_all();
        }
    }

    pub(crate) fn gate(viewer: &Viewer, what: &'static str) {
        let at = viewer as *const Viewer as usize;
        let me = std::thread::current().id();
        let mut guard = held();
        while let Some(&(_, _, frame)) = guard.iter().find(|(a, w, _)| (*a, *w) == (at, what)) {
            // Let go first: the hold's guard drops as the panic unwinds, and takes the lock.
            if frame == me {
                drop(guard);
                panic!("the frame's thread reached the held {what}");
            }
            guard = TURN.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// An alias of a generated annotation changed, previewed with no save, saved, and bundled
    /// into a copy: Save writes the file and opens nothing, and the next save checks against what
    /// it wrote.
    #[test]
    fn edit_a_generated_alias_save_and_bundle_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("capture.tickwave");
        let before = include_bytes!("../../../web/fixtures/identify-swd.tickwave");
        fs::write(&capture, before).unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let id = viewer.recording(|r| r.content_id()).unwrap();
        let path = Sidecar::adjacent(&capture);
        let hand = format!(
            r#"format = "tickwave-annotations/1"
recording_id = "{id}"
include = ["events.jsonl"]

# Keep this note.
[[annotation]]
id = "on-page"
ref = "events/ready"
label = "Ready"
values = {{ evidence = "17" }}
"#
        );
        let generated = format!(
            "{{\"format\":\"tickwave-annotations/1\",\"source\":\"events\",\"recording_id\":\"{id}\"}}\n\
             {{\"id\":\"ready\",\"start\":377100000}}\n"
        );
        fs::write(&path, &hand).unwrap();
        fs::write(dir.path().join("events.jsonl"), &generated).unwrap();
        let sidecar = Sidecar::load(path.clone(), true).unwrap().map(Arc::new);
        let mut document = Document::open(
            capture.clone(),
            Arc::clone(&viewer),
            sidecar,
            Vec::new(),
            Some("on-page".into()),
        )
        .unwrap();
        assert_eq!(document.state(), "");
        let label = |viewer: &Viewer| {
            viewer.recording(|r| {
                let page = r.markers(i64::MIN..i64::MAX, None, 100);
                (page.entries.iter())
                    .find(|m| m.annotation.id == "on-page")
                    .and_then(|m| m.annotation.label.clone())
            })
        };
        let mut alias = document.draft.as_ref().unwrap().fields();
        alias.label = Some("Ready to read".into());
        document.apply(
            &ctx,
            Op::Replace {
                index: 0,
                fields: alias,
            },
        );
        assert!(matches!(
            finish(&mut document),
            Some(Landed::Shown { aliases: false })
        ));
        let updated = hand.replace("label = \"Ready\"", "label = \"Ready to read\"");
        assert_eq!(document.hand, updated);
        assert_eq!(document.state(), "Changes not saved");
        assert_eq!(
            label(&viewer).as_deref(),
            Some("Ready to read"),
            "previewed"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), hand, "not saved yet");
        let dest = dir.path().join("share.tickwave");
        document.write(&ctx, dest.clone(), Output::Bundle);
        assert!(finish(&mut document).is_none());
        assert_eq!(fs::read(&capture).unwrap(), before);
        let bundled = Viewer::open(&ctx, &dest).unwrap();
        bundled.recording(|r| {
            assert_eq!(r.content_id(), Some(id));
            let files = r.bundled_sidecar(MAX_BUNDLE).unwrap().unwrap().files;
            assert_eq!(files["annotations.toml"], updated);
            assert_eq!(files["events.jsonl"], generated);
        });
        document.write(&ctx, path.clone(), Output::Save);
        let Some(Landed::Saved(saved)) = finish(&mut document) else {
            panic!("saved");
        };
        assert_eq!(saved.hand, updated);
        assert_eq!(document.state(), "Saved capture.annotations.toml");
        assert_eq!(fs::read_to_string(&path).unwrap(), updated);
        assert_eq!(
            fs::read_to_string(dir.path().join("events.jsonl")).unwrap(),
            generated
        );
        // The next save checks against the file it wrote.
        let mut alias = document.draft.as_ref().unwrap().fields();
        alias.label = Some("Ready again".into());
        document.apply(
            &ctx,
            Op::Replace {
                index: 0,
                fields: alias,
            },
        );
        finish(&mut document);
        assert_eq!(document.state(), "Changes not saved");
        document.write(&ctx, path.clone(), Output::Save);
        assert!(matches!(finish(&mut document), Some(Landed::Saved(_))));
        assert!(fs::read_to_string(&path).unwrap().contains("Ready again"));
    }

    /// A sidecar the recording bundles, saved beside it, then changed and saved again: the
    /// second save checks the file against what the first wrote, read back. The bundle holds its
    /// includes in name order and the file names them in another, which the check must not take
    /// for a change on disk.
    #[test]
    fn a_bundled_sidecar_saved_beside_the_capture_saves_again() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("plain.tickwave");
        fs::write(
            &plain,
            include_bytes!("../../../web/fixtures/identify-swd.tickwave"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let id = Viewer::open(&ctx, &plain)
            .unwrap()
            .recording(|r| r.content_id())
            .unwrap();
        let generator = |source: &str, at: i64| {
            format!(
                "{{\"format\":\"tickwave-annotations/1\",\"source\":\"{source}\",\"recording_id\":\"{id}\"}}\n\
                 {{\"id\":\"{source}1\",\"start\":{at}}}\n"
            )
        };
        let hand = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\
             include = [\"zz.jsonl\", \"aa.jsonl\"]\n"
        );
        let files = std::collections::BTreeMap::from([
            ("annotations.toml".to_owned(), hand),
            ("zz.jsonl".to_owned(), generator("zz", 377_100_000)),
            ("aa.jsonl".to_owned(), generator("aa", 377_200_000)),
        ]);
        let folder = dir.path().join("bundled");
        fs::create_dir(&folder).unwrap();
        let capture = folder.join("capture.tickwave");
        crate::annotation_bundle::write(&plain, &capture, id, files).unwrap();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let mut document =
            Document::open(capture.clone(), Arc::clone(&viewer), None, Vec::new(), None).unwrap();
        let add = |document: &mut Document, name: &str| {
            let fields = Fields {
                id: Some(name.into()),
                start: Some(Time::Ticks(377_150_000)),
                ..Fields::default()
            };
            document.apply(&ctx, Op::Insert { index: 0, fields });
            finish(document);
            let path = document.baseline.path.clone();
            document.write(&ctx, path, Output::Save);
            assert!(matches!(finish(document), Some(Landed::Saved(_))), "{name}");
        };
        add(&mut document, "first");
        add(&mut document, "second");
        let saved = fs::read_to_string(Sidecar::adjacent(&capture)).unwrap();
        assert!(saved.contains("\"second\""), "{saved}");
    }

    /// Discarding puts the baseline back in the document and in the viewer.
    #[test]
    fn discarding_puts_the_baseline_back_in_the_viewer() {
        let dir = tempfile::tempdir().unwrap();
        let capture = dir.path().join("capture.tickwave");
        fs::write(
            &capture,
            include_bytes!("../../../web/fixtures/identify-swd.tickwave"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
        let mut document =
            Document::open(capture.clone(), Arc::clone(&viewer), None, Vec::new(), None).unwrap();
        assert_eq!(document.state(), "New sidecar, not saved yet");
        let ids = |viewer: &Viewer| {
            viewer.recording(|r| {
                let page = r.markers(i64::MIN..i64::MAX, None, 100);
                (page.entries.iter())
                    .map(|m| m.annotation.id.clone())
                    .collect::<Vec<_>>()
            })
        };
        let baseline = ids(&viewer);
        let fields = Fields {
            id: Some("here".into()),
            start: Some(Time::Ticks(377_100_000)),
            ..Fields::default()
        };
        document.apply(&ctx, Op::Insert { index: 0, fields });
        finish(&mut document);
        assert!(ids(&viewer).contains(&"here".to_owned()));
        assert_eq!(document.state(), "New sidecar, not saved yet");
        assert!(document.changed());
        document.discard(&ctx);
        assert!(matches!(finish(&mut document), Some(Landed::Shown { .. })));
        assert!(!document.changed());
        assert_eq!(ids(&viewer), baseline);
    }

    pub(crate) fn finish(document: &mut Document) -> Option<Landed> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let landed = document.poll();
            assert!(document.problem.is_none(), "{:?}", document.problem);
            if document.pending.is_none() {
                return landed;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
