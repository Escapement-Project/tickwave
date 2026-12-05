use std::path::{Path, PathBuf};

use eframe::egui;
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind};
use escapement_tickwave_egui::{Graph, Palette, Strip, ViewState, Viewer, Window, Y};

const STRIP_HEIGHT: f32 = 64.0;

pub struct Capture {
    pub path: PathBuf,
    viewer: Viewer,
    state: ViewState,
    channels: Vec<ChannelInfo>,
    trace: Option<usize>,
    lane_order: Vec<usize>,
    lanes: Vec<usize>,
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
    pub fn open(ctx: &egui::Context, path: PathBuf) -> Result<Self, String> {
        let metadata = path.metadata().map_err(|error| error.to_string())?;
        if !metadata.is_file() {
            return Err("Choose a capture file".into());
        }
        let viewer = Viewer::open(ctx, &path).map_err(|error| error.to_string())?;
        let (state, channels, trace, lane_order, lanes) = viewer.recording(|recording| {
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
            let trace = visible
                .iter()
                .copied()
                .find(|&index| analog(channels[index].kind));
            let lanes: Vec<_> = visible
                .into_iter()
                .filter(|&index| channels[index].kind == ChannelKind::Digital)
                .collect();
            let mut lane_order = lanes.clone();
            lane_order.extend(listed.into_iter().filter(|&index| {
                channels[index].kind == ChannelKind::Digital && !lanes.contains(&index)
            }));

            let mut state = ViewState::default();
            if let Some(view) = stored.filter(|view| view.start.is_some() || view.end.is_some()) {
                state.window =
                    Window::At(view.start.unwrap_or(0)..view.end.unwrap_or(recording.length()));
            }
            (state, channels, trace, lane_order, lanes)
        });

        Ok(Self {
            path,
            viewer,
            state,
            channels,
            trace,
            lane_order,
            lanes,
        })
    }

    pub fn controls(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Channels", |ui| {
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    ui.label("Analog trace");
                    let previous = self.trace;
                    ui.radio_value(&mut self.trace, None, "None");
                    for (index, channel) in self
                        .channels
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| analog(c.kind))
                    {
                        ui.radio_value(&mut self.trace, Some(index), &channel.name);
                    }
                    if previous != self.trace {
                        self.state.y = Y::Fit;
                    }
                    if !self.lane_order.is_empty() {
                        ui.separator();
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
        let select =
            egui::Button::selectable(self.state.select_mode, "Select").frame_when_inactive(true);
        if ui.add(select).clicked() {
            self.state.select_mode = !self.state.select_mode;
        }
        let fit = ui.button("Fit capture").on_hover_text("Home");
        if fit.clicked()
            || ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Home))
        {
            self.state.window = ViewState::default().window;
            self.state.y = Y::Fit;
        }
    }

    pub fn failure(&self) -> Option<String> {
        self.viewer.failure()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        if self.trace.is_none() && self.lanes.is_empty() {
            ui.centered_and_justified(|ui| ui.label("Choose a channel to display."));
            return;
        }
        let has_trace = self.trace.is_some();
        let strip_space = if has_trace {
            STRIP_HEIGHT + ui.spacing().item_spacing.y
        } else {
            0.0
        };
        let height = ui.available_height() - strip_space;
        // The graph uses the wheel for time zoom. Its scrollbar reaches lanes below the window.
        egui::ScrollArea::both()
            .id_salt(&self.path)
            .max_height(height)
            .scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR)
            .show(ui, |ui| {
                let graph = match self.trace {
                    Some(trace) => {
                        Graph::new(&self.viewer, &mut self.state, palette, trace).height(height)
                    }
                    None => Graph::lanes_only(&self.viewer, &mut self.state, palette),
                };
                ui.add(graph.lanes(&self.lanes));
            });
        if has_trace {
            ui.add(Strip::new(&self.viewer, &mut self.state, palette).height(STRIP_HEIGHT));
        }
    }
}
