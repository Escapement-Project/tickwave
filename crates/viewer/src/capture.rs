use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_egui::panel::{Export, Panel};
use escapement_tickwave_egui::view::format::{mapping::axis_ratio, model::Ratio};
use escapement_tickwave_egui::view::readouts::format_interval;
use escapement_tickwave_egui::view::{Cache, ChannelInfo, ChannelKind, Error, Recording};
use escapement_tickwave_egui::{
    Cursors, Decode, DecodeOptions, DecodeState, Graph, Palette, Place, Strip, TraceState, UNDER,
    ViewState, Viewer, Window, Y,
};

use crate::annotation_edit::Editor;
use crate::measurements::{self, Measurements};
use crate::navigation::{self, Destination, DestinationRequest, Navigation, OpenAt};
use crate::sidecar::Sidecar;

const STRIP_HEIGHT: f32 = 64.0;
const DECODE_PANEL_WIDTH: f32 = 360.0;
const DECODE_CACHE_BYTES: usize = 64 << 20;

pub struct Capture {
    pub path: PathBuf,
    viewer: Arc<Viewer>,
    state: ViewState,
    cursors: Cursors,
    measurements: Measurements,
    timebase: Ratio,
    cursor_step: Ratio,
    channels: Vec<ChannelInfo>,
    traces: Vec<TraceState>,
    trace_order: Vec<usize>,
    lane_order: Vec<usize>,
    lanes: Vec<usize>,
    sidecar: Option<Arc<Sidecar>>,
    annotation_problem: Option<String>,
    decode_problem: Option<String>,
    decode: Option<(Decode, DecodeState)>,
    navigation: Navigation,
    target: Option<DestinationRequest>,
    citation: Option<String>,
    keep_window: bool,
    navigation_problem: Option<String>,
    length: i64,
}

fn analog(kind: ChannelKind) -> bool {
    matches!(kind, ChannelKind::Analog | ChannelKind::Derived { .. })
}

pub fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

impl Capture {
    pub fn open(
        ctx: &egui::Context,
        path: PathBuf,
        annotations: Option<PathBuf>,
    ) -> Result<Self, String> {
        let metadata = path.metadata().map_err(|error| error.to_string())?;
        if !metadata.is_file() {
            return Err("Choose a capture file".into());
        }
        let required = annotations.is_some();
        let sidecar = annotations.unwrap_or_else(|| Sidecar::adjacent(&path));
        let (viewer, sidecar, annotation_problem) = match Sidecar::load(sidecar, required) {
            Ok(Some(sidecar)) => {
                match Viewer::open_annotated(ctx, &path, &sidecar.hand, &sidecar.included()) {
                    Ok(viewer) => (Ok(viewer), Some(Arc::new(sidecar)), None),
                    Err(Error::Annotations(problem)) => (
                        Viewer::open(ctx, &path),
                        None,
                        Some(format!("{}: {problem}", sidecar.path.display())),
                    ),
                    Err(error) => (Err(error), None, None),
                }
            }
            Ok(None) => (Viewer::open(ctx, &path), None, None),
            Err(error) => (Viewer::open(ctx, &path), None, Some(error)),
        };
        let viewer = viewer.map_err(|error| error.to_string())?;
        let (state, channels, traces, trace_order, lane_order, lanes) =
            viewer.recording(|recording| {
                let channels = recording.channels().to_vec();
                let stored = recording.stored_view().ok().flatten();
                let listed: Vec<_> = (0..channels.len()).collect();
                let visible = stored
                    .as_ref()
                    .and_then(|view| view.channels.as_ref())
                    .map_or_else(
                        || listed.clone(),
                        |names| {
                            names
                                .iter()
                                .filter_map(|name| recording.channel(name))
                                .collect()
                        },
                    );
                let mut trace_order = Vec::new();
                for index in visible.iter().copied().chain(0..channels.len()) {
                    if analog(channels[index].kind) && !trace_order.contains(&index) {
                        trace_order.push(index);
                    }
                }
                let traces = trace_order
                    .iter()
                    .copied()
                    .filter(|index| visible.contains(index))
                    .map(TraceState::new)
                    .collect();
                let lanes: Vec<_> = visible
                    .into_iter()
                    .filter(|&index| channels[index].kind == ChannelKind::Digital)
                    .collect();
                let mut lane_order = lanes.clone();
                lane_order.extend(listed.into_iter().filter(|&index| {
                    channels[index].kind == ChannelKind::Digital && !lanes.contains(&index)
                }));

                let mut state = ViewState::default();
                if let Some(view) = stored.filter(|view| view.start.is_some() || view.end.is_some())
                {
                    state.window =
                        Window::At(view.start.unwrap_or(0)..view.end.unwrap_or(recording.length()));
                }
                (state, channels, traces, trace_order, lane_order, lanes)
            });

        let (recipe, decode_problem) = viewer.recording(|r| match r.analyses() {
            Ok((tables, mut problems)) => {
                let recipe = Recipe::from_tables(&tables).unwrap_or_else(|error| {
                    problems.push(error.to_string());
                    Recipe::default()
                });
                (recipe, (!problems.is_empty()).then(|| problems.join("; ")))
            }
            Err(error) => (Recipe::default(), Some(error.to_string())),
        });
        let (length, timebase, cursor_step) = viewer.recording(|r| {
            let timebase = r.timebase();
            let step = r
                .sources()
                .iter()
                .filter_map(|s| axis_ratio(s.stretch.unwrap_or(Ratio::ONE), timebase, s.timebase))
                .min_by(|a, b| {
                    let cross = |a: Ratio, b: Ratio| u128::from(a.num()) * u128::from(b.den());
                    cross(*a, *b).cmp(&cross(*b, *a))
                })
                .unwrap_or(Ratio::ONE);
            (r.length(), timebase, step)
        });
        let mut capture = Self {
            path,
            viewer: Arc::new(viewer),
            state,
            cursors: Cursors::default(),
            measurements: Measurements::default(),
            timebase,
            cursor_step,
            channels,
            traces,
            trace_order,
            lane_order,
            lanes,
            sidecar,
            annotation_problem,
            decode_problem,
            decode: None,
            navigation: Navigation::default(),
            target: None,
            citation: None,
            keep_window: false,
            navigation_problem: None,
            length,
        };
        if !recipe.analyses.is_empty() {
            capture.start_decode(ctx, recipe);
        }
        Ok(capture)
    }

    pub fn open_at(&mut self, ctx: &egui::Context, target: OpenAt) {
        if let Some(window) = target.window {
            match navigation::window_ticks(window, self.viewer.recording(|r| r.timebase())) {
                Ok(window) => {
                    self.state.window = Window::At(window);
                    self.keep_window = true;
                }
                Err(problem) => self.navigation_problem = Some(problem),
            }
        }
        if let Some(id) = target.id {
            self.navigation.load(ctx, Arc::clone(&self.viewer));
            self.target = Some(DestinationRequest::Id(id));
        }
    }

    fn focus_span(&mut self, span: std::ops::Range<i64>) {
        if !self.keep_window {
            self.state.window = Window::At(navigation::around(span, self.length));
        }
        self.keep_window = false;
    }

    pub fn poll_navigation(&mut self) {
        self.navigation.poll();
        if let Some(target) = self.target.take() {
            match target {
                DestinationRequest::Destination(Destination::Marker(span)) => self.focus_span(span),
                DestinationRequest::Destination(Destination::Citation(citation)) => {
                    self.citation = Some(citation)
                }
                DestinationRequest::Id(id) => match self.navigation.locate(&id) {
                    Some(Ok(Destination::Marker(span))) => self.focus_span(span),
                    Some(Ok(Destination::Citation(citation))) => self.citation = Some(citation),
                    Some(Err(problem)) => {
                        self.navigation_problem = Some(problem);
                        self.keep_window = false;
                    }
                    None => self.target = Some(DestinationRequest::Id(id)),
                },
            }
        }
        let Some(citation) = &self.citation else {
            return;
        };
        let result = match &mut self.decode {
            Some((decoder, state)) => decoder.select_citation(state, citation),
            None => Err("The capture has no active decoder for this citation.".into()),
        };
        match result {
            Ok(Some(span)) => {
                self.citation = None;
                self.focus_span(span);
            }
            Err(error) => {
                self.navigation_problem = Some(format!("Could not find {citation:?}: {error}"));
                self.citation = None;
                self.keep_window = false;
            }
            Ok(None) => {}
        }
    }

    pub fn edit_annotations(&self, ctx: &egui::Context) -> Editor {
        let span = self.state.selection.clone().unwrap_or_else(|| {
            let window = self.state.window.resolve(Some(&(0..self.length)), None);
            let tick = window
                .start
                .midpoint(window.end)
                .clamp(0, (self.length - 1).max(0));
            tick..tick
        });
        Editor::open(
            ctx,
            self.path.clone(),
            Arc::clone(&self.viewer),
            self.sidecar.clone(),
            span,
            self.channels.clone(),
            self.navigation.selected_id(),
        )
    }

    pub fn restore_view(&mut self, ctx: &egui::Context, previous: &mut Self) {
        self.state = previous.state.clone();
        self.cursors = std::mem::take(&mut previous.cursors);
        self.measurements.open = previous.measurements.open;
        self.traces.clone_from(&previous.traces);
        self.trace_order.clone_from(&previous.trace_order);
        self.lanes.clone_from(&previous.lanes);
        self.lane_order.clone_from(&previous.lane_order);
        if let Some((decoder, _)) = &previous.decode {
            let recipe = decoder.recipe();
            if self
                .decode
                .as_ref()
                .is_none_or(|(new, _)| new.recipe() != recipe)
            {
                self.start_decode(ctx, recipe);
            }
        }
        self.navigation.open = previous.navigation.open;
        if self.navigation.open {
            self.navigation.load(ctx, Arc::clone(&self.viewer));
        }
    }

    pub fn annotation_panel(&mut self, ui: &mut egui::Ui, edit_enabled: bool) -> bool {
        if !self.navigation.open {
            return false;
        }
        self.navigation
            .sync_aliases(self.decode.as_ref().map(|(decode, _)| decode));
        let visible = self.state.window.resolve(Some(&(0..self.length)), None);
        let mut edit = false;
        egui::Panel::bottom("annotation navigation")
            .default_size(190.0)
            .resizable(true)
            .size_range(132.0..=(ui.available_height() - 120.0).max(132.0))
            .show(ui, |ui| {
                edit = ui
                    .add_enabled(edit_enabled, egui::Button::new("Edit annotations…"))
                    .clicked();
                if let Some(target) = self.navigation.panel(ui, &visible) {
                    self.citation = None;
                    self.navigation_problem = None;
                    self.keep_window = false;
                    self.target = Some(target);
                    self.poll_navigation();
                }
            });
        edit
    }

    fn start_decode(&mut self, ctx: &egui::Context, recipe: Recipe) {
        let path = self.path.clone();
        let sidecar = self.sidecar.clone();
        let decode = Decode::start(
            ctx,
            DecodeOptions::default(),
            registry(),
            recipe,
            move || {
                let file = File::open(&path)?;
                let recording = Recording::open(Arc::new(file), Cache::new(DECODE_CACHE_BYTES))?;
                let recording = match &sidecar {
                    Some(sidecar) => recording.with_sidecar(&sidecar.hand, &sidecar.included())?,
                    None => recording,
                };
                Ok(Arc::new(recording))
            },
        );
        self.decode = Some((decode, DecodeState::default()));
    }

    pub fn controls(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Channels", |ui| {
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    if !self.trace_order.is_empty() {
                        ui.label("Analog and derived traces");
                        self.traces = self
                            .trace_order
                            .iter()
                            .filter_map(|&index| {
                                let shown = self.traces.iter().find(|row| row.channel == index);
                                let mut visible = shown.is_some();
                                ui.checkbox(&mut visible, &self.channels[index].name);
                                visible.then(|| {
                                    shown.copied().unwrap_or_else(|| TraceState::new(index))
                                })
                            })
                            .collect();
                    }
                    if !self.lane_order.is_empty() {
                        if !self.trace_order.is_empty() {
                            ui.separator();
                        }
                        ui.label("Digital lanes");
                        self.lanes = self
                            .lane_order
                            .iter()
                            .copied()
                            .filter(|&index| {
                                let mut visible = self.lanes.contains(&index);
                                ui.checkbox(&mut visible, &self.channels[index].name);
                                visible
                            })
                            .collect();
                    }
                });
        });
        ui.menu_button("Decoders", |ui| {
            let start = match &mut self.decode {
                Some((decode, _)) if decode.failure().is_some() => {
                    ui.button("Start with no decoders").clicked()
                }
                Some((decode, state)) => {
                    decode.menu(ui, state);
                    false
                }
                None => ui.button("Enable decoding").clicked(),
            };
            if start {
                self.decode_problem = None;
                self.start_decode(ui.ctx(), Recipe::default());
            }
        });
        if ui
            .toggle_value(&mut self.navigation.open, "Annotations")
            .clicked()
            && self.navigation.open
        {
            self.navigation.load(ui.ctx(), Arc::clone(&self.viewer));
        }
        let select =
            egui::Button::selectable(self.state.select_mode, "Select").frame_when_inactive(true);
        if ui.add(select).clicked() {
            self.state.select_mode = !self.state.select_mode;
        }
        let fit = ui.button("Fit capture").on_hover_text("Home");
        // A text field with the focus keeps Home for its caret.
        if fit.clicked()
            || (ui.is_enabled()
                && !ui.ctx().text_edit_focused()
                && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Home)))
        {
            self.state.window = ViewState::default().window;
            for trace in &mut self.traces {
                trace.y = Y::Fit;
            }
        }
    }

    pub fn failure(&self) -> Option<String> {
        self.viewer
            .failure()
            .or_else(|| self.annotation_failure())
            .or_else(|| self.navigation_problem.clone())
            .or_else(|| {
                self.decode_problem
                    .as_ref()
                    .map(|p| format!("Decoders: {p}"))
            })
            .or_else(|| {
                let (decode, _) = self.decode.as_ref()?;
                decode
                    .failure()
                    .map(|problem| format!("Decoders: {problem}"))
            })
    }

    pub fn annotation_failure(&self) -> Option<String> {
        self.annotation_problem
            .as_ref()
            .map(|problem| format!("Could not load annotations from {problem}"))
    }

    pub fn sidecar_path(&self) -> Option<&Path> {
        self.sidecar.as_ref().map(|sidecar| sidecar.path.as_path())
    }

    pub fn navigation_status(&self) -> Option<String> {
        if let Some(citation) = &self.citation {
            return Some(format!("Finding {citation}…"));
        }
        self.target.as_ref().map(|_| "Reading annotations…".into())
    }

    pub fn enable_export(&mut self, enabled: bool) {
        if let Some((_, state)) = &mut self.decode {
            state.panel.enable_export(enabled);
        }
    }

    pub fn take_export(&mut self) -> Option<Export> {
        self.decode.as_mut()?.1.panel.take_export()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let readout_height = ui.spacing().interact_size.y.max(
            ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y,
        );
        let measurements_space = if self.measurements.open {
            measurements::HEIGHT + ui.spacing().item_spacing.y
        } else {
            0.0
        };
        let readout_space = readout_height + ui.spacing().item_spacing.y + measurements_space;
        if self.traces.is_empty() && self.lanes.is_empty() {
            self.cursors.poll();
            ui.allocate_ui_with_layout(
                egui::vec2(
                    ui.available_width(),
                    (ui.available_height() - readout_space).max(0.0),
                ),
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| ui.label("Choose a channel to display."),
            );
            self.cursor_readout(ui, palette, readout_height);
            return;
        }
        let has_trace = !self.traces.is_empty();
        let strip_space = if has_trace {
            STRIP_HEIGHT + ui.spacing().item_spacing.y
        } else {
            0.0
        };
        let height = (ui.available_height() - strip_space - readout_space).max(0.0);
        // The graph uses the wheel for time zoom. Its scrollbar reaches lanes below the window.
        egui::ScrollArea::both()
            .id_salt(&self.path)
            .max_height(height)
            .auto_shrink([true, false])
            .scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR)
            .show(ui, |ui| {
                let tracks = self.decode.as_ref().map_or(0.0, |(d, _)| d.tracks_height());
                let place = if tracks > 0.0 {
                    Place::Beside(DECODE_PANEL_WIDTH)
                } else {
                    Place::Nowhere
                };
                let under = match &self.decode {
                    Some((_, state))
                        if tracks > 0.0
                            && !Panel::fits_beside(ui.available_width(), DECODE_PANEL_WIDTH) =>
                    {
                        Panel::reserved_height(&state.panel, UNDER) + ui.spacing().item_spacing.y
                    }
                    _ => 0.0,
                };
                let mut graph =
                    Graph::traces(&self.viewer, &mut self.state, palette, &mut self.traces)
                        .lanes(&self.lanes)
                        .cursors(&mut self.cursors)
                        .motion(escapement_tickwave_desktop::motion(ui.ctx()));
                if has_trace {
                    graph = graph.height(height - tracks - under);
                }
                if let Some((decode, state)) = &mut self.decode {
                    ui.add(graph.decoded(decode, state).panel(place));
                } else {
                    ui.add(graph);
                }
            });
        if has_trace {
            ui.add(Strip::new(&self.viewer, &mut self.state, palette).height(STRIP_HEIGHT));
        }
        self.cursor_readout(ui, palette, readout_height);
    }

    fn cursor_readout(&mut self, ui: &mut egui::Ui, palette: &Palette, height: f32) {
        let [a, b] = self.cursors.ticks();
        let delta = a.zip(b).and_then(|(a, b)| b.checked_sub(a));
        let open = self.measurements.open;
        let panel = open.then(|| {
            let (_, rect) =
                ui.allocate_space(egui::vec2(ui.available_width(), measurements::HEIGHT));
            rect
        });
        ui.horizontal(|ui| {
            let clear_width = 56.0;
            let toggle_width = 110.0;
            let width = ((ui.available_width()
                - clear_width
                - toggle_width
                - 4.0 * ui.spacing().item_spacing.x)
                / 3.0)
                .clamp(0.0, 164.0);
            for (name, ticks) in [("A", a), ("B", b), ("Δt", delta)] {
                let time = ticks.map_or_else(
                    || "—".into(),
                    |ticks| format_interval(ticks, self.timebase, self.cursor_step),
                );
                let text =
                    egui::RichText::new(format!("{name}  {time}")).font(palette.figures.clone());
                let label = ui
                    .allocate_ui_with_layout(
                        egui::vec2(width, height),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(width);
                            ui.add(egui::Label::new(text).truncate())
                        },
                    )
                    .inner;
                if a.is_none() {
                    label.on_hover_text("Click the plot to place A, then B");
                }
            }
            if ui
                .add_enabled(
                    a.is_some() || self.state.selection.is_some(),
                    egui::Button::new("Clear").min_size(egui::vec2(clear_width, height)),
                )
                .on_hover_text("Clear cursors and selection")
                .clicked()
            {
                self.cursors.clear();
                self.state.selection = None;
                ui.request_repaint();
            }
            if ui
                .add(
                    egui::Button::selectable(open, "Measurements")
                        .min_size(egui::vec2(toggle_width, height)),
                )
                .clicked()
            {
                self.measurements.open = !open;
            }
        });
        let ticks = self.cursors.resolved_ticks();
        let channels = self
            .traces
            .iter()
            .map(|trace| trace.channel)
            .chain(self.lanes.iter().copied());
        self.measurements
            .update(ui.ctx(), &self.viewer, ticks, channels);
        if let Some(rect) = panel.filter(|_| self.measurements.open) {
            let mut panel = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("measurements")
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            panel.shrink_clip_rect(rect);
            self.measurements.show(
                &mut panel,
                palette,
                &self.channels,
                self.cursors.ticks()[0].is_some(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_egui::Progress;
    use std::fs;
    use std::time::{Duration, Instant};

    const CONTENT: &str = "blake3:63773d56fb3420735c864932f8d2441acd6f31a51b557e073bf27755a0534697";

    #[test]
    fn stored_view_can_list_derived_traces_before_analog_traces() {
        let recording = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fixtures/energy.tickwave"
        ));
        let dir = tempfile::tempdir().unwrap();
        let sidecar = dir.path().join("view.toml");
        fs::write(
            &sidecar,
            r#"format = "tickwave-annotations/1"
recording_id = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326"

[view]
channels = ["P", "I", "DIO0"]
start = 480000
end = 1920000
"#,
        )
        .unwrap();
        let capture = Capture::open(&egui::Context::default(), recording, Some(sidecar)).unwrap();
        assert_eq!(capture.annotation_failure(), None);
        assert_eq!(capture.state.window, Window::At(480000..1920000));
        assert_eq!(
            capture
                .traces
                .iter()
                .map(|t| capture.channels[t.channel].name.as_str())
                .collect::<Vec<_>>(),
            ["P", "I"]
        );
        assert_eq!(
            capture
                .lanes
                .iter()
                .map(|&c| capture.channels[c].name.as_str())
                .collect::<Vec<_>>(),
            ["DIO0"]
        );
    }

    #[test]
    fn home_fits_the_capture_unless_a_text_field_has_the_focus() {
        let recording = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fixtures/energy.tickwave"
        ));
        let ctx = egui::Context::default();
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        let shown = Window::At(480000..1920000);
        capture.state.window = shown.clone();
        let mut text = String::from("ready");
        let mut frame = |capture: &mut Capture, home: bool, focus: bool| {
            let mut input = egui::RawInput::default();
            if home {
                input.events.push(egui::Event::Key {
                    key: egui::Key::Home,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            ctx.run_ui(input, |ui| {
                capture.controls(ui);
                let edit = ui.add(egui::TextEdit::singleline(&mut text).id_salt("search"));
                if focus {
                    edit.request_focus();
                } else {
                    edit.surrender_focus();
                }
            })
            .drop_without_applying_deltas();
        };
        frame(&mut capture, false, true);
        frame(&mut capture, true, true);
        assert_eq!(capture.state.window, shown, "Home in a text field");
        frame(&mut capture, false, false);
        frame(&mut capture, true, false);
        assert_eq!(capture.state.window, ViewState::default().window);
    }

    #[test]
    fn adjacent_sidecar_loads_generated_markers_view_and_decoders() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("capture.tickwave");
        fs::copy(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../web/fixtures/identify-swd.tickwave"
            ),
            &recording,
        )
        .unwrap();
        fs::write(
            Sidecar::adjacent(&recording),
            format!(
                r#"format = "tickwave-annotations/1.1"
recording_id = "{CONTENT}"
include = ["events.jsonl"]

[view]
channels = ["SWDIO", "SWCLK"]
start = 377090000
end = 377250000

[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = {{ SWCLK = "SWCLK", SWDIO = "SWDIO" }}

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = {{ transfers = {{ analysis = "wire" }} }}

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
inputs = {{ accesses = {{ analysis = "adi" }} }}

[[annotation]]
id = "first-read"
ref = "wire/transfer/377095057"
label = "First read"
"#
            ),
        )
        .unwrap();
        let events = dir.path().join("events.jsonl");
        fs::write(
            &events,
            format!(
                "{{\"format\":\"tickwave-annotations/1\",\"source\":\"events\",\"recording_id\":\"{CONTENT}\"}}\n\
                 {{\"id\":\"ready\",\"start\":377100000,\"label\":\"Ready\"}}\n"
            ),
        )
        .unwrap();

        let ctx = egui::Context::default();
        let mut capture = Capture::open(&ctx, recording.clone(), None).unwrap();
        assert_eq!(capture.failure(), None);
        assert_eq!(capture.state.window, Window::At(377090000..377250000));
        capture.viewer.recording(|r| {
            let page = r.try_markers(377090000..377250000, None, 10).unwrap();
            assert_eq!(page.entries[0].annotation.id, "events/ready");
            assert_eq!(r.decoded_aliases().unwrap().len(), 1);
        });
        let (decode, _) = capture.decode.as_ref().unwrap();
        assert_eq!(decode.recipe().analyses[0].id, "wire");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match decode.progress() {
                Progress::Running(analyses)
                    if analyses.len() == 3
                        && analyses.iter().all(|analysis| analysis.finished.is_some()) =>
                {
                    break;
                }
                Progress::Refused(problem) => panic!("{problem}"),
                _ => assert!(Instant::now() < deadline, "decoder did not bind"),
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        jump(&mut capture, &ctx, "events/ready", None);
        assert_eq!(
            capture.state.window,
            Window::At(navigation::around(377100000..377100000, capture.length))
        );
        jump(&mut capture, &ctx, "first-read", None);
        assert_eq!(capture.navigation_problem, None);
        let framed = capture.state.window.clone();
        assert_ne!(framed, Window::At(377090000..377250000));
        assert!(capture.decode.as_ref().unwrap().1.panel.selected.is_some());

        jump(
            &mut capture,
            &ctx,
            "wire/request/377095057",
            Some("377.09ms..377.25ms"),
        );
        assert_eq!(capture.navigation_problem, None);
        assert_eq!(capture.state.window, Window::At(377090000..377250000));

        jump(&mut capture, &ctx, "not-an-annotation", None);
        assert_eq!(capture.state.window, Window::At(377090000..377250000));
        assert!(
            capture
                .navigation_problem
                .as_deref()
                .unwrap()
                .contains("No annotation")
        );
        capture.navigation_problem = None;
        jump(&mut capture, &ctx, "mem/mem-read/380577389", None);
        assert_eq!(capture.navigation_problem, None);
        assert_eq!(
            capture.state.window,
            Window::At(navigation::around(380576889..380670081, capture.length))
        );

        let explicit = dir.path().join("explicit.toml");
        fs::write(
            &explicit,
            format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{CONTENT}\"\n"),
        )
        .unwrap();
        let capture = Capture::open(&ctx, recording.clone(), Some(explicit)).unwrap();
        assert_eq!(capture.failure(), None);
        assert_eq!(capture.viewer.recording(|r| r.marker_count()), 0);
        assert!(capture.decode.is_none());

        fs::remove_file(events).unwrap();
        let capture = Capture::open(&ctx, recording, None).unwrap();
        assert!(
            capture
                .annotation_failure()
                .unwrap()
                .contains("events.jsonl")
        );
        assert!(!capture.lanes.is_empty());
    }

    fn jump(capture: &mut Capture, ctx: &egui::Context, id: &str, window: Option<&str>) {
        capture.open_at(
            ctx,
            OpenAt {
                id: Some(id.to_owned()),
                window: window.map(|span| navigation::parse_window(span).unwrap()),
            },
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            capture.poll_navigation();
            if capture.navigation_status().is_none() {
                return;
            }
            assert!(Instant::now() < deadline, "still finding {id}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
