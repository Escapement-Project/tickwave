use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_desktop::rfd::AsyncFileDialog;
use escapement_tickwave_desktop::{Pending, Role, Stopped, picker, text};
use escapement_tickwave_egui::Viewer;
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind};
use escapement_tickwave_format::annotations::{self, Time};
use escapement_tickwave_format::edit::{self, Fields, MeasureField, Op};
use escapement_tickwave_format::record::MAX_BUNDLE;

use crate::capture::{Capture, filename};
use crate::sidecar::Sidecar;

pub enum Editor {
    Loading(Pending<Result<Document, String>>),
    Ready(Box<Document>),
    Failed(String),
}

pub struct Document {
    capture: PathBuf,
    viewer: Arc<Viewer>,
    baseline: Arc<Sidecar>,
    external: bool,
    hand: String,
    changed: bool,
    entries: Vec<Fields>,
    draft: Option<Draft>,
    span: Range<i64>,
    channels: Vec<ChannelInfo>,
    roles: Vec<String>,
    selected_id: Option<String>,
    problem: Option<String>,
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
    },
    Saved(Box<Capture>),
    Copied(PathBuf),
}

impl Editor {
    pub fn open(
        ctx: &egui::Context,
        capture: PathBuf,
        viewer: Arc<Viewer>,
        sidecar: Option<Arc<Sidecar>>,
        span: Range<i64>,
        channels: Vec<ChannelInfo>,
        selected_id: Option<String>,
    ) -> Self {
        match Pending::spawn(ctx, "load annotations", move || {
            Document::open(capture, viewer, sidecar, span, channels, selected_id)
        }) {
            Ok(pending) => Self::Loading(pending),
            Err(error) => Self::Failed(error.to_string()),
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        frame: &eframe::Frame,
        close: &mut bool,
    ) -> Option<Capture> {
        if let Self::Loading(pending) = self {
            match pending.poll() {
                Some(Ok(Ok(doc))) => *self = Self::Ready(Box::new(doc)),
                Some(Ok(Err(error))) => *self = Self::Failed(error),
                Some(Err(Stopped)) => {
                    *self = Self::Failed("The annotation reader stopped.".into());
                }
                None => {}
            }
        }
        let mut reloaded = None;
        let viewport = ctx.content_rect();
        let size = egui::vec2(
            (viewport.width() - 48.0).clamp(240.0, 620.0),
            (viewport.height() - 40.0).clamp(230.0, 590.0),
        );
        let id = egui::Id::unique("annotation editor");
        egui::Modal::new(id)
            .area(egui::Modal::default_area(id).default_size(size))
            .show(ctx, |ui| {
                ui.set_width(size.x);
                ui.set_height(size.y);
                ui.label(text(Role::Title, "Edit annotations"));
                match self {
                    Self::Loading(_) => {
                        ui.label("Reading the sidecar…");
                        *close = ui.button("Cancel").clicked();
                    }
                    Self::Failed(error) => {
                        ui.colored_label(ui.visuals().error_fg_color, error.as_str());
                        *close = ui.button("Close").clicked();
                    }
                    Self::Ready(doc) => {
                        reloaded = doc.poll();
                        if reloaded.is_some() {
                            *close = true;
                            return;
                        }
                        doc.show(ui, frame, close);
                    }
                }
            });
        reloaded
    }
}

impl Document {
    fn open(
        capture: PathBuf,
        viewer: Arc<Viewer>,
        sidecar: Option<Arc<Sidecar>>,
        span: Range<i64>,
        channels: Vec<ChannelInfo>,
        selected_id: Option<String>,
    ) -> Result<Self, String> {
        let external = sidecar.is_some();
        let baseline = match sidecar {
            Some(sidecar) => sidecar,
            None => Arc::new(viewer.recording(|r| {
                let path = Sidecar::adjacent(&capture);
                if let Some(bundled) = r.bundled_sidecar(MAX_BUNDLE).map_err(message)? {
                    return Sidecar::from_bundle(path, bundled.files);
                }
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
            hand,
            changed: false,
            entries,
            draft,
            span,
            channels,
            roles: roles.into_iter().map(|role| role.name).collect(),
            selected_id,
            problem: None,
            notice: None,
            pending: None,
            dialog: None,
            confirm_discard: false,
            confirm_remove: false,
        })
    }

    fn show(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame, close: &mut bool) {
        self.poll_dialog(ui.ctx());
        ui.add(egui::Label::new(self.baseline.path.display().to_string()).truncate());
        let dirty = self.draft.as_ref().is_some_and(Draft::changed);
        let idle = self.pending.is_none() && self.dialog.is_none();
        ui.add_enabled_ui(idle, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!dirty, egui::Button::new("New annotation"))
                    .clicked()
                {
                    self.new_draft(None);
                }
                if let Some(id) = self.selected_id.as_ref().filter(|id| id.contains('/'))
                    && ui
                        .add_enabled(!dirty, egui::Button::new("Name selected marker"))
                        .clicked()
                {
                    self.new_draft(Some(id.clone()));
                }
                if ui
                    .add_enabled(
                        !dirty && (!self.external || self.changed),
                        egui::Button::new("Save sidecar"),
                    )
                    .clicked()
                {
                    self.write(ui.ctx(), self.baseline.path.clone(), Output::Save);
                }
                ui.add_enabled_ui(!dirty, |ui| {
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
                                    .set_parent(frame)
                                    .set_title(label.trim_end_matches('…'))
                                    .set_file_name(match output {
                                        Output::Bundle => format!(
                                            "{}-annotated.tickwave",
                                            source
                                                .file_stem()
                                                .unwrap_or_default()
                                                .to_string_lossy()
                                        ),
                                        _ => filename(&source),
                                    })
                                    .add_filter(label.trim_end_matches('…'), &[extension]);
                                if let Some(parent) = source.parent() {
                                    dialog = dialog.set_directory(parent);
                                }
                                match picker::save_file(ui.ctx(), dialog) {
                                    Ok(picked) => self.dialog = Some((picked, output)),
                                    Err(error) => {
                                        self.problem =
                                            Some(format!("Could not show the file dialog: {error}"))
                                    }
                                }
                                break;
                            }
                        }
                    });
                });
                if ui.button("Close").clicked() {
                    self.confirm_discard = dirty || self.changed;
                    *close = !self.confirm_discard;
                }
            });
            if self.confirm_discard {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Discard changes to this sidecar?");
                    if ui.button("Discard changes").clicked() {
                        *close = true;
                    }
                    if ui.button("Keep editing").clicked() {
                        self.confirm_discard = false;
                    }
                });
            }
            ui.separator();
            let row = ui.spacing().interact_size.y;
            let list_height = if ui.available_height() < 200.0 {
                row
            } else {
                2.5 * row
            };
            egui::ScrollArea::vertical()
                .id_salt("hand-written annotations")
                .max_height(list_height)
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
                self.form(ui);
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

    fn new_draft(&mut self, target: Option<String>) {
        let mut draft = Draft::new(
            None,
            Fields {
                target,
                ..Fields::default()
            },
        );
        draft.set_span(&self.span);
        draft.suggest_id(&self.entries);
        self.draft = Some(draft);
        self.confirm_remove = false;
        self.problem = None;
    }

    fn form(&mut self, ui: &mut egui::Ui) {
        let draft = self.draft.as_mut().unwrap();
        let index = draft.index;
        let mut submit = None;
        let mut cancel = false;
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
                draft.set_span(&self.span);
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
        let height = (ui.available_height() - 58.0).max(32.0);
        egui::ScrollArea::vertical()
            .id_salt("annotation fields")
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(draft) = &mut self.draft {
                    draft.show(ui, &self.channels, &self.roles, &self.entries);
                }
            });
    }

    fn apply(&mut self, ctx: &egui::Context, op: Op) {
        let baseline = Arc::clone(&self.baseline);
        let viewer = Arc::clone(&self.viewer);
        let hand = self.hand.clone();
        self.problem = None;
        self.notice = None;
        match Pending::spawn(ctx, "validate annotations", move || {
            let hand = edit::edit(&hand, &op).map_err(message)?;
            baseline.check_size(&hand)?;
            viewer
                .recording(|r| r.check_sidecar(&hand, &baseline.included()))
                .map_err(message)?;
            let entries = edit::fields(&hand).map_err(message)?;
            let selected = match op {
                Op::Insert { index, .. } | Op::Replace { index, .. } => Some(index),
                Op::Move { to, .. } => Some(to),
                _ => None,
            };
            Ok(Outcome::Applied {
                hand,
                entries,
                selected,
            })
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
        let worker_ctx = ctx.clone();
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
                    let opened = Capture::open(&worker_ctx, capture, Some(path))?;
                    if let Some(error) = opened.annotation_failure() {
                        return Err(error);
                    }
                    Ok(Outcome::Saved(Box::new(opened)))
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

    fn poll(&mut self) -> Option<Capture> {
        let outcome = self.pending.as_ref()?.poll()?;
        self.pending = None;
        match outcome {
            Ok(Ok(Outcome::Saved(capture))) => return Some(*capture),
            Ok(Ok(Outcome::Copied(path))) => {
                self.notice = Some(format!("Saved {}", path.display()))
            }
            Ok(Ok(Outcome::Applied {
                hand,
                entries,
                selected,
            })) => {
                self.draft = selected.map(|i| Draft::new(Some(i), entries[i].clone()));
                self.changed = hand != self.baseline.hand;
                self.hand = hand;
                self.entries = entries;
                self.confirm_remove = false;
            }
            Ok(Err(problem)) => self.problem = Some(problem),
            Err(Stopped) => self.problem = Some("The annotation writer stopped.".into()),
        }
        None
    }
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
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, Instant};

    #[test]
    fn edit_a_generated_alias_save_reload_and_bundle_a_copy() {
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
            viewer,
            sidecar,
            377100000..377100000,
            Vec::new(),
            Some("on-page".into()),
        )
        .unwrap();
        let mut alias = document.draft.as_ref().unwrap().fields();
        alias.label = Some("Ready to read".into());
        document.apply(
            &ctx,
            Op::Replace {
                index: 0,
                fields: alias,
            },
        );
        finish(&mut document);
        let updated = hand.replace("label = \"Ready\"", "label = \"Ready to read\"");
        assert_eq!(document.hand, updated);
        let dest = dir.path().join("share.tickwave");
        document.write(&ctx, dest.clone(), Output::Bundle);
        finish(&mut document);
        assert_eq!(fs::read(&capture).unwrap(), before);
        let bundled = Viewer::open(&ctx, &dest).unwrap();
        bundled.recording(|r| {
            assert_eq!(r.content_id(), Some(id));
            let files = r.bundled_sidecar(MAX_BUNDLE).unwrap().unwrap().files;
            assert_eq!(files["annotations.toml"], updated);
            assert_eq!(files["events.jsonl"], generated);
        });
        document.write(&ctx, path.clone(), Output::Save);
        let reopened = finish(&mut document).unwrap();
        assert!(reopened.failure().is_none());
        assert_eq!(fs::read_to_string(&path).unwrap(), updated);
        assert_eq!(
            fs::read_to_string(dir.path().join("events.jsonl")).unwrap(),
            generated
        );
    }

    fn finish(document: &mut Document) -> Option<Capture> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let capture = document.poll();
            assert!(document.problem.is_none(), "{:?}", document.problem);
            if document.pending.is_none() || capture.is_some() {
                return capture;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
