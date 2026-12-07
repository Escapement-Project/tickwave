use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_egui::panel::{Export, Panel};
use escapement_tickwave_egui::view::format::{mapping::axis_ratio, model::Ratio};
use escapement_tickwave_egui::view::readouts::{format_interval, format_rate};
use escapement_tickwave_egui::view::{Cache, ChannelInfo, ChannelKind, Error, Recording};
use escapement_tickwave_egui::{
    Cursors, Decode, DecodeOptions, DecodeState, Graph, Palette, Place, Shown, Strip, TraceState,
    UNDER, ViewState, Viewer, Window,
};

use crate::annotation_edit::Editor;
use crate::measurements::{self, Measurements};
use crate::navigation::{self, Destination, DestinationRequest, Navigation, OpenAt};
use crate::sidecar::Sidecar;

const STRIP_HEIGHT: f32 = 64.0;
const DECODE_PANEL_WIDTH: f32 = 360.0;
const DECODE_CACHE_BYTES: usize = 64 << 20;
/// The View menu's items: each with the key it presses for the plot, and how the menu shows it.
const VIEW: [(&str, egui::Key, &str); 3] = [
    ("Fit the whole capture", egui::Key::Home, "Home"),
    ("Zoom in", egui::Key::ArrowUp, "↑"),
    ("Zoom out", egui::Key::ArrowDown, "↓"),
];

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
    /// Every channel, in the stored view's order and then the recording's: the graph's rows keep
    /// it, analog and digital interleaved.
    order: Vec<usize>,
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
    /// A key the View menu or Home pressed for the plot, which the graph takes as it next draws.
    press: Option<egui::Key>,
    /// What the graph drew last, for the timing log: the window, each trace's value range, and
    /// where the plot lies.
    #[cfg(feature = "figures")]
    pub drawn: String,
}

fn analog(kind: ChannelKind) -> bool {
    matches!(kind, ChannelKind::Analog | ChannelKind::Derived { .. })
}

/// A channel the graph draws as a lane: a digital one, or one this version can't read, whose row
/// holds its place and says so.
fn lane(kind: ChannelKind) -> bool {
    matches!(kind, ChannelKind::Digital | ChannelKind::Unavailable)
}

/// The wheel over the names column, left of the plot, scrolls the rows of the scroll area `ui` is
/// in, the value scales aside: called after the graph, which leaves the wheel there and zooms a
/// scale's values with it.
fn scroll_names(ui: &egui::Ui, shown: &Shown) {
    let clip = ui.clip_rect();
    let left = shown.plot.start;
    let names = egui::Rect::from_min_max(clip.left_top(), egui::pos2(left, clip.bottom()));
    let on_scale = shown.scales.iter().any(|&s| ui.rect_contains_pointer(s));
    if on_scale || !ui.rect_contains_pointer(names) {
        return;
    }
    let dy = ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta.y));
    if dy != 0.0 {
        ui.scroll_with_delta_animation(egui::vec2(0.0, dy), egui::style::ScrollAnimation::none());
    }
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
        let (state, channels, traces, trace_order, lane_order, lanes, order) =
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
                let mut order = visible.clone();
                order.extend(listed.iter().filter(|index| !visible.contains(index)));
                let lanes: Vec<_> = visible
                    .into_iter()
                    .filter(|&index| lane(channels[index].kind))
                    .collect();
                let mut lane_order = lanes.clone();
                lane_order.extend(
                    listed
                        .into_iter()
                        .filter(|&index| lane(channels[index].kind) && !lanes.contains(&index)),
                );

                let mut state = ViewState::default();
                if let Some(view) = stored.filter(|view| view.start.is_some() || view.end.is_some())
                {
                    state.window =
                        Window::At(view.start.unwrap_or(0)..view.end.unwrap_or(recording.length()));
                }
                (
                    state,
                    channels,
                    traces,
                    trace_order,
                    lane_order,
                    lanes,
                    order,
                )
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
            order,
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
            press: None,
            #[cfg(feature = "figures")]
            drawn: String::new(),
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
        self.order.clone_from(&previous.order);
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
                    let mut shown: Vec<bool> = (self.lane_order.iter())
                        .map(|index| self.lanes.contains(index))
                        .collect();
                    let mut listed = !self.trace_order.is_empty();
                    for (title, kind) in [
                        ("Digital lanes", ChannelKind::Digital),
                        ("Unavailable to this version", ChannelKind::Unavailable),
                    ] {
                        let mut kept = (self.lane_order.iter().zip(&mut shown))
                            .filter(|(index, _)| self.channels[**index].kind == kind)
                            .peekable();
                        if kept.peek().is_none() {
                            continue;
                        }
                        if listed {
                            ui.separator();
                        }
                        listed = true;
                        ui.label(title);
                        for (&index, visible) in kept {
                            ui.checkbox(visible, &self.channels[index].name);
                        }
                    }
                    self.lanes = (self.lane_order.iter().zip(shown))
                        .filter_map(|(&index, visible)| visible.then_some(index))
                        .collect();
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
        ui.menu_button("View", |ui| {
            // Each does what its key does on the focused plot, which the graph takes as it draws.
            for (words, key, shows) in VIEW {
                if ui
                    .add(egui::Button::new(words).shortcut_text(shows))
                    .clicked()
                {
                    self.press = Some(key);
                }
            }
        });
    }

    /// Home fits the capture and each trace's whole range where nothing drawn before took it:
    /// called after the capture is drawn, so a focused value scale or plot takes it first, and the
    /// graph takes it for the next frame. A text field with the focus keeps it for its caret.
    pub fn home(&mut self, ctx: &egui::Context) {
        if !ctx.text_edit_focused()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Home))
        {
            self.press = Some(egui::Key::Home);
            ctx.request_repaint();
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
        // With no channel shown there is no graph to take it.
        let press = self.press.take();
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
        // The graph takes the wheel over its plot for time; over the names column the wheel
        // scrolls the rows (`scroll_names`), and so does the scrollbar.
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
                        .order(&self.order)
                        .cursors(&mut self.cursors)
                        .press(press)
                        .motion(escapement_tickwave_desktop::motion(ui.ctx()));
                if has_trace {
                    graph = graph.height(height - tracks - under);
                }
                let response = if let Some((decode, state)) = &mut self.decode {
                    ui.add(graph.decoded(decode, state).panel(place))
                } else {
                    ui.add(graph)
                };
                if let Some(shown) = Graph::shown(&response) {
                    scroll_names(ui, &shown);
                    #[cfg(feature = "figures")]
                    {
                        use std::fmt::Write as _;
                        let w = &shown.window;
                        self.drawn = format!("{}..{}", w.start, w.end);
                        for (_, (lo, hi)) in &shown.traces {
                            let _ = write!(self.drawn, " {lo}..{hi}");
                        }
                        // Where a driver points: the plot's span across, and the graph's top
                        // and foot.
                        let r = response.rect;
                        let (p, top, foot) = (&shown.plot, r.top(), r.bottom());
                        let _ = write!(self.drawn, " ; {} {} {top} {foot}", p.start, p.end);
                    }
                }
            });
        if has_trace {
            ui.add(Strip::new(&self.viewer, &mut self.state, palette).height(STRIP_HEIGHT));
        }
        self.cursor_readout(ui, palette, readout_height);
    }

    /// Δt as the cursor line gives it: the time, and the rate a period that long makes.
    fn delta(&self, ticks: i64) -> String {
        let time = format_interval(ticks, self.timebase, self.cursor_step);
        let rate = (ticks.checked_abs())
            .and_then(|span| format_rate(1, span, self.timebase, 1, self.cursor_step));
        match rate {
            Some(rate) => format!("{time} ({rate})"),
            None => time,
        }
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
            // Δt takes twice as much as A or B, for its rate.
            let width = ((ui.available_width()
                - clear_width
                - toggle_width
                - 4.0 * ui.spacing().item_spacing.x)
                / 4.0)
                .clamp(0.0, 164.0);
            for (name, ticks, width) in
                [("A", a, width), ("B", b, width), ("Δt", delta, 2.0 * width)]
            {
                let time = ticks.map_or_else(
                    || "—".into(),
                    |ticks| match name {
                        "Δt" => self.delta(ticks),
                        _ => format_interval(ticks, self.timebase, self.cursor_step),
                    },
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
                // As the web view's readout: a screen reader reads it out as it changes.
                ui.ctx().accesskit_node_builder(label.id, |node| {
                    node.set_live(egui::accesskit::Live::Polite);
                });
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
    use escapement_tickwave_egui::Y;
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

    /// The stored view's order holds in the graph: DIO0's row, then I's, then range's, each
    /// row's height handle on its lower edge and I's scale between them.
    #[test]
    fn a_stored_order_interleaves_the_rows() {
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
channels = ["DIO0", "I", "range"]
"#,
        )
        .unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = Capture::open(&ctx, recording, Some(sidecar)).unwrap();
        assert_eq!(capture.annotation_failure(), None);
        drawn(&mut capture, &ctx, size, vec![]);
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
        let at = |label: &str| {
            (nodes.iter())
                .find(|(l, _)| l.starts_with(label))
                .map(|(_, r)| *r)
                .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
        };
        let (dio0, scale, i) = (at("Height of DIO0"), at("Scale of I"), at("Height of I"));
        assert!(
            (dio0.center().y - scale.top()).abs() < 0.5,
            "{dio0:?} over {scale:?}"
        );
        assert!(
            (i.center().y - scale.bottom()).abs() < 0.5,
            "{i:?} under {scale:?}"
        );
        assert!(
            at("Height of range").center().y > i.center().y,
            "a last lane's handle"
        );
    }

    /// Channels this version can't read are lanes, shown with the rest, and the Channels menu
    /// lists them apart.
    #[test]
    fn unavailable_channels_are_lanes_the_channels_menu_lists() {
        let recording = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fixtures/unavailable.tickwave"
        ));
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = Capture::open(&ctx, recording, None).unwrap();
        let names = |capture: &Capture, of: &[usize]| -> Vec<String> {
            of.iter()
                .map(|&c| capture.channels[c].name.clone())
                .collect()
        };
        assert_eq!(names(&capture, &capture.lanes), ["V", "D", "E", "P", "Q"]);
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
        let (_, menu) = (nodes.iter())
            .find(|(l, _)| l == "Channels")
            .expect("the Channels menu");
        for events in click(menu.center()) {
            drawn(&mut capture, &ctx, size, events);
        }
        let nodes = drawn(&mut capture, &ctx, size, vec![]);
        let top = |label: &str| {
            (nodes.iter())
                .find(|(l, _)| l == label)
                .map(|(_, r)| r.top())
                .unwrap_or_else(|| panic!("{label} in {nodes:?}"))
        };
        let from_top = [
            "Digital lanes",
            "D",
            "Unavailable to this version",
            "V",
            "E",
            "P",
            "Q",
        ];
        let tops: Vec<f32> = from_top.iter().map(|l| top(l)).collect();
        assert!(tops.is_sorted(), "{from_top:?} at {tops:?}");
    }

    /// Home, with nothing in the graph focused, shows the whole capture and each trace's whole
    /// range, as on the focused plot; a text field with the focus keeps it.
    #[test]
    fn home_fits_the_capture_unless_a_text_field_has_the_focus() {
        let ctx = egui::Context::default();
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = energy(&ctx, size);
        let shown = capture.state.window.clone();
        let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
        let mut text = String::from("ready");
        let mut frame = |capture: &mut Capture, pressed: bool, focus: bool| {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            if pressed {
                input.events.push(home());
            }
            ctx.run_ui(input, |ui| {
                capture.controls(ui);
                let edit = ui.add(egui::TextEdit::singleline(&mut text).id_salt("search"));
                if focus {
                    edit.request_focus();
                } else {
                    edit.surrender_focus();
                }
                capture.show(ui, &palette);
                capture.home(ui.ctx());
            })
            .drop_without_applying_deltas();
        };
        frame(&mut capture, false, true);
        frame(&mut capture, true, true);
        frame(&mut capture, false, true);
        assert_eq!(capture.state.window, shown, "Home in a text field");
        assert!(capture.traces.iter().all(|t| t.y == Y::Fit));
        frame(&mut capture, false, false);
        frame(&mut capture, true, false);
        frame(&mut capture, false, false);
        assert_eq!(capture.state.window, ViewState::default().window);
        let ys: Vec<Y> = capture.traces.iter().map(|t| t.y).collect();
        assert!(
            ys.iter().all(|y| matches!(y, Y::Fixed { .. })),
            "each trace's whole range: {ys:?}"
        );
    }

    /// A frame as the app draws one, on a screen `size` points: the toolbar, the capture, then
    /// Home. Returns the AccessKit nodes it gave with labels, and their bounds.
    fn drawn(
        capture: &mut Capture,
        ctx: &egui::Context,
        size: egui::Vec2,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Rect)> {
        let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| {
            ui.horizontal_wrapped(|ui| capture.controls(ui));
            capture.show(ui, &palette);
            capture.home(ui.ctx());
        });
        let nodes = output.platform_output.accesskit_update.as_ref();
        let labelled = nodes.map_or(vec![], |update| {
            (update.nodes.iter())
                .filter_map(|(_, node)| {
                    let text = (node.role() == egui::accesskit::Role::Label)
                        .then(|| node.value())
                        .flatten();
                    let label = node.label().or(text)?;
                    let b = node.bounds()?;
                    let rect = egui::Rect::from_min_max(
                        egui::pos2(b.x0 as f32, b.y0 as f32),
                        egui::pos2(b.x1 as f32, b.y1 as f32),
                    );
                    Some((label.to_owned(), rect))
                })
                .collect()
        });
        output.drop_without_applying_deltas();
        labelled
    }

    /// The View menu's items do what their keys do on the plot: Zoom in zooms the window by 1.6
    /// about its middle, and Fit the whole capture shows it whole, each trace at its whole range.
    #[test]
    fn the_view_menus_items_do_what_their_keys_do() {
        let ctx = egui::Context::default();
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = energy(&ctx, size);
        let take = |capture: &mut Capture, item: &str| {
            for label in ["View", item] {
                let nodes = drawn(capture, &ctx, size, vec![]);
                let (_, at) = (nodes.iter())
                    .find(|(l, _)| l.starts_with(label))
                    .unwrap_or_else(|| panic!("{label} in {nodes:?}"));
                for events in click(at.center()) {
                    drawn(capture, &ctx, size, events);
                }
            }
            drawn(capture, &ctx, size, vec![]);
        };
        take(&mut capture, "Zoom in");
        let Window::At(w) = capture.state.window.clone() else {
            panic!("zoomed in: {:?}", capture.state.window);
        };
        let by = (1920000 - 480000) as f64 / (w.end - w.start) as f64;
        assert!((by / 1.6 - 1.0).abs() < 1e-6, "in by {by}");
        assert!(
            (w.start + w.end - 480000 - 1920000).abs() <= 2,
            "about the middle: {w:?}"
        );
        take(&mut capture, "Fit the whole capture");
        assert_eq!(capture.state.window, ViewState::default().window);
        assert!(
            capture
                .traces
                .iter()
                .all(|t| matches!(t.y, Y::Fixed { .. }))
        );
    }

    /// In the desktop face the app wears, the View menu's shortcuts draw their arrows in the font
    /// a button lays them out in; egui's own fonts don't.
    #[test]
    fn the_view_menus_shortcuts_draw_in_the_desktop_face() {
        let drawn = |ctx: &egui::Context| {
            ctx.run_ui(egui::RawInput::default(), |_| {})
                .drop_without_applying_deltas();
            let font = egui::TextStyle::Button.resolve(&ctx.global_style());
            VIEW.iter()
                .all(|(_, _, shows)| ctx.fonts_mut(|f| f.has_glyphs(&font, shows)))
        };
        let ctx = egui::Context::default();
        assert!(!drawn(&ctx), "egui's own fonts draw ↑ and ↓");
        escapement_tickwave_desktop::install(&ctx);
        assert!(drawn(&ctx));
    }

    /// The value scales among the nodes a frame gave.
    fn scales(nodes: Vec<(String, egui::Rect)>) -> Vec<(String, egui::Rect)> {
        let scale = |(label, _): &(String, egui::Rect)| label.starts_with("Scale of");
        nodes.into_iter().filter(scale).collect()
    }

    /// The energy fixture opened over 0.48 s to 1.92 s and drawn until its answer has landed.
    fn energy(ctx: &egui::Context, size: egui::Vec2) -> Capture {
        let recording = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fixtures/energy.tickwave"
        ));
        ctx.enable_accesskit();
        let mut capture = Capture::open(ctx, recording, None).unwrap();
        capture.state.window = Window::At(480000..1920000);
        let deadline = Instant::now() + Duration::from_secs(5);
        while capture.viewer.answer().is_none() || capture.viewer.busy() {
            assert!(Instant::now() < deadline, "no answer");
            drawn(&mut capture, ctx, size, vec![]);
            std::thread::sleep(Duration::from_millis(10));
        }
        capture
    }

    /// In the desktop face the app wears, the focus ring round each row's height handle, which
    /// Tab brings, covers no name or value in the names column: on identify-swd's two lanes, and
    /// on Verge's layout, one trace over three lanes.
    #[test]
    fn a_handles_focus_ring_covers_no_label() {
        let dir = tempfile::tempdir().unwrap();
        let verge = dir.path().join("verge.toml");
        fs::write(
            &verge,
            r#"format = "tickwave-annotations/1"
recording_id = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326"

[view]
channels = ["I", "range", "under_range", "DIO0"]
"#,
        )
        .unwrap();
        let fixture = |name: &str| {
            PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures")).join(name)
        };
        let opened = [
            (fixture("identify-swd.tickwave"), None, 2),
            (fixture("energy.tickwave"), Some(verge), 4),
        ];
        for (recording, sidecar, handles) in opened {
            let ctx = egui::Context::default();
            escapement_tickwave_desktop::install(&ctx);
            ctx.enable_accesskit();
            let palette = Palette::from(&escapement_tickwave_desktop::DAY);
            let size = egui::vec2(1440.0, 800.0);
            let mut capture = Capture::open(&ctx, recording.clone(), sidecar).unwrap();
            let frame = |capture: &mut Capture, events: Vec<egui::Event>| {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                };
                ctx.run_ui(input, |ui| {
                    ui.horizontal_wrapped(|ui| capture.controls(ui));
                    capture.show(ui, &palette);
                    capture.home(ui.ctx());
                    escapement_tickwave_desktop::focus_ring(ui.ctx());
                })
            };
            let deadline = Instant::now() + Duration::from_secs(5);
            while capture.viewer.answer().is_none() || capture.viewer.busy() {
                assert!(Instant::now() < deadline, "no answer");
                frame(&mut capture, vec![]).drop_without_applying_deltas();
                std::thread::sleep(Duration::from_millis(10));
            }
            let mut ringed = vec![];
            for _ in 0..30 {
                frame(&mut capture, vec![tab()]).drop_without_applying_deltas();
                let out = frame(&mut capture, vec![]);
                let update = out.platform_output.accesskit_update.as_ref().unwrap();
                let focused = (update.nodes.iter())
                    .find(|(id, _)| *id == update.focus)
                    .and_then(|(_, n)| n.label().map(str::to_owned));
                if let Some(label) = focused.filter(|l| l.starts_with("Height of")) {
                    let shapes = || out.shapes.iter().map(|s| &s.shape);
                    let rings: Vec<egui::Rect> = (shapes())
                        .filter_map(|s| match s {
                            egui::Shape::Rect(r)
                                if r.stroke.width == escapement_tickwave_desktop::FOCUS_WIDTH =>
                            {
                                Some(r.rect.expand(r.stroke.width))
                            }
                            _ => None,
                        })
                        .collect();
                    assert_eq!(rings.len(), 1, "{label}");
                    for t in shapes().filter_map(|s| match s {
                        egui::Shape::Text(t) => Some(t),
                        _ => None,
                    }) {
                        let text = t.visual_bounding_rect();
                        // Bounds that only touch share no ink.
                        assert!(
                            !rings[0].intersect(text).is_positive(),
                            "{recording:?}: {label}'s ring {:?} over {:?} at {text:?}",
                            rings[0],
                            t.galley.text()
                        );
                    }
                    ringed.push(label);
                }
                out.drop_without_applying_deltas();
            }
            ringed.sort();
            ringed.dedup();
            assert_eq!(ringed.len(), handles, "{recording:?}: {ringed:?}");
        }
    }

    /// The cursor readout's A, B and Δt are polite live regions, as the web view's readout is.
    #[test]
    fn the_cursor_readout_is_a_live_region() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = energy(&ctx, size);
        let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| capture.show(ui, &palette));
        let update = output.platform_output.accesskit_update.as_ref().unwrap();
        let mut live: Vec<String> = (update.nodes.iter())
            .filter(|(_, n)| n.live() == Some(egui::accesskit::Live::Polite))
            .filter_map(|(_, n)| n.value().or(n.label()).map(str::to_owned))
            .collect();
        output.drop_without_applying_deltas();
        live.sort();
        assert_eq!(live, ["A  —", "B  —", "Δt  —"]);
    }

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures")).join(name)
    }

    /// Δt gives the rate one period that long makes, B before A too: 14 ms is 71.428571 Hz.
    #[test]
    fn the_dt_reads_its_rate() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1400.0, 900.0);
        let mut capture = Capture::open(&ctx, fixture("identify-swd.tickwave"), None).unwrap();
        let dt = |capture: &mut Capture| {
            let nodes = drawn(capture, &ctx, size, vec![]);
            let label = nodes.into_iter().map(|(l, _)| l);
            label.filter(|l| l.starts_with("Δt")).collect::<Vec<_>>()
        };
        capture.cursors.place_at(376_000_000);
        capture.cursors.place_at(390_000_000);
        assert_eq!(
            dt(&mut capture),
            ["Δt  14.000000\u{a0}ms (71.428571\u{a0}Hz)"]
        );
        capture.cursors.clear();
        capture.cursors.place_at(390_000_000);
        capture.cursors.place_at(376_000_000);
        assert_eq!(
            dt(&mut capture),
            ["Δt  −14.000000\u{a0}ms (71.428571\u{a0}Hz)"]
        );
    }

    fn tab() -> egui::Event {
        egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn click(at: egui::Pos2) -> Vec<Vec<egui::Event>> {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![
            vec![egui::Event::PointerMoved(at)],
            vec![button(true)],
            vec![button(false)],
        ]
    }

    fn home() -> egui::Event {
        egui::Event::Key {
            key: egui::Key::Home,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// A value scale the reader clicked has the focus, and Home shows its channel's whole range
    /// there: the toolbar's Home, drawn before the capture, leaves it the key.
    #[test]
    fn home_on_a_focused_value_scale_is_the_scales() {
        let ctx = egui::Context::default();
        let size = egui::vec2(1000.0, 700.0);
        let mut capture = energy(&ctx, size);
        let shown = capture.state.window.clone();
        let scales = scales(drawn(&mut capture, &ctx, size, vec![]));
        let (_, first) = (scales.iter())
            .min_by(|a, b| a.1.top().total_cmp(&b.1.top()))
            .expect("a scale's node");
        for events in click(first.center()) {
            drawn(&mut capture, &ctx, size, events);
        }
        drawn(&mut capture, &ctx, size, vec![home()]);
        assert_eq!(capture.state.window, shown);
        assert!(
            matches!(capture.traces[0].y, Y::Fixed { .. }),
            "{:?}",
            capture.traces[0].y
        );
        assert!(capture.traces[1..].iter().all(|t| t.y == Y::Fit));
    }

    /// Rows taller than the window scroll by the wheel over a lane's name. Over a value scale the
    /// wheel zooms its values and moves no row, even turned more sideways than up, which the graph
    /// leaves; over the plot it zooms time and moves no row.
    #[test]
    fn the_wheel_over_a_lanes_name_scrolls_the_rows_and_over_a_scale_or_the_plot_zooms() {
        let ctx = egui::Context::default();
        let size = egui::vec2(1000.0, 260.0);
        let mut capture = energy(&ctx, size);
        // One trace, so the first lane's name is in sight under its scale, the rows still running
        // past the window.
        capture.traces.truncate(1);
        let shown = capture.state.window.clone();
        drawn(&mut capture, &ctx, size, vec![]);
        let scales = scales(drawn(&mut capture, &ctx, size, vec![]));
        let [(label, scale)] = &scales[..] else {
            panic!("one scale: {scales:?}");
        };
        let (label, scale) = (label.clone(), *scale);
        let wheel = |at: egui::Pos2, delta: egui::Vec2| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        let settle = |capture: &mut Capture, events| {
            drawn(capture, &ctx, size, events);
            (0..30)
                .map(|_| drawn(capture, &ctx, size, vec![]))
                .last()
                .unwrap()
        };
        // Its label goes on to the range it shows, which a zoom changes.
        let name = |label: &str| label.split(',').next().unwrap_or_default().to_owned();
        let at = |scales: &[(String, egui::Rect)]| {
            (scales.iter())
                .find(|(l, _)| name(l) == name(&label))
                .map(|(_, r)| *r)
                .expect("the scale's node")
        };
        let on_scale = egui::pos2(scale.center().x, scale.top() + 20.0);
        let after = at(&settle(
            &mut capture,
            wheel(on_scale, egui::vec2(0.0, -30.0)),
        ));
        assert_eq!(after, scale, "the wheel over the scale");
        let zoomed = capture.traces[0].y;
        assert!(matches!(zoomed, Y::Fixed { .. }), "{zoomed:?}");
        // egui hands a swipe over a frame at a time, each axis eased apart, so one twice as far
        // sideways as up has a frame turned more up as its upward part runs out.
        let after = at(&settle(
            &mut capture,
            wheel(on_scale, egui::vec2(200.0, -30.0)),
        ));
        assert_eq!(after, scale, "a swipe more sideways than up over the scale");
        assert_eq!(capture.traces[0].y, zoomed);
        let lane = egui::pos2(scale.center().x, scale.bottom() + 8.0);
        let scrolled = at(&settle(&mut capture, wheel(lane, egui::vec2(0.0, -20.0))));
        assert!(
            (scale.top() - scrolled.top() - 20.0).abs() < 0.5,
            "{scale:?} to {scrolled:?}"
        );
        assert_eq!(capture.state.window, shown);
        let plot = egui::pos2(size.x / 2.0, scrolled.top() + 20.0);
        let still = at(&settle(&mut capture, wheel(plot, egui::vec2(0.0, -20.0))));
        assert_eq!(still, scrolled);
        assert_ne!(capture.state.window, shown);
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
