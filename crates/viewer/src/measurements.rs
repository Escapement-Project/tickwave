use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use egui::{self, RichText};
use escapement_tickwave_egui::view::probe::{self, PulseFigures};
use escapement_tickwave_egui::view::readouts::format_value;
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind, Error, Recording, Resolution};
use escapement_tickwave_egui::{Palette, Viewer};

pub const HEIGHT: f32 = 126.0;

#[derive(Default)]
pub struct Measurements {
    pub open: bool,
    request: Option<Request>,
    job: Option<Job>,
    rows: Vec<Row>,
    problem: Option<String>,
}

#[derive(Clone)]
struct Request {
    a: i64,
    b: Option<i64>,
    channels: Vec<usize>,
}

type Row = Result<Reading, Error>;

enum Reading {
    Analog([String; 3]),
    Digital(Option<PulseFigures>),
}

struct Job {
    receive: Receiver<Vec<Row>>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Measurements {
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        viewer: &Arc<Viewer>,
        [a, b]: [Option<i64>; 2],
        channels: impl Iterator<Item = usize> + Clone,
    ) {
        let a = a.filter(|_| self.open);
        if self.request.as_ref().is_some_and(|request| {
            Some(request.a) != a
                || request.b != b
                || !request.channels.iter().copied().eq(channels.clone())
        }) {
            self.request = None;
            self.rows.clear();
            self.problem = None;
            if let Some(job) = &self.job {
                job.cancel.store(true, Ordering::Relaxed);
            }
        }

        // Wait for cancellation before starting another reader. Rapid clicks and channel
        // changes can only leave one worker reading the file.
        if let Some(job) = &self.job {
            match job.receive.try_recv() {
                Ok(rows) if self.request.is_some() => self.rows = rows,
                Err(TryRecvError::Disconnected) if self.request.is_some() => {
                    self.problem = Some("The measurement reader stopped.".into());
                }
                Err(TryRecvError::Empty) => return,
                _ => {}
            }
            self.job = None;
        }
        let Some(a) = a.filter(|_| self.request.is_none()) else {
            return;
        };
        let request = Request {
            a,
            b,
            channels: channels.collect(),
        };
        match request.start(ctx.clone(), Arc::clone(viewer)) {
            Ok(job) => self.job = Some(job),
            Err(error) => self.problem = Some(error.to_string()),
        }
        self.request = Some(request);
    }

    pub fn show(
        &self,
        ui: &mut egui::Ui,
        palette: &Palette,
        channels: &[ChannelInfo],
        pending: bool,
    ) {
        if let Some(problem) = &self.problem {
            ui.label(problem);
            return;
        }
        let Some(request) = &self.request else {
            ui.label(if pending {
                "Reading cursor…"
            } else {
                "Place cursor A to measure channels."
            });
            return;
        };
        if request.channels.is_empty() {
            ui.label("Choose a channel to display.");
            return;
        }
        let row_height = ui
            .text_style_height(&egui::TextStyle::Body)
            .max(ui.fonts_mut(|fonts| fonts.row_height(&palette.figures)))
            .max(ui.spacing().interact_size.y);
        egui::ScrollArea::both()
            .id_salt("cursor measurements")
            .max_height(HEIGHT)
            .show_rows(ui, row_height, request.channels.len(), |ui, rows| {
                for i in rows {
                    let channel = &channels[request.channels[i]];
                    ui.horizontal(|ui| {
                        cell(ui, channel.name.clone().into(), 124.0);
                        match self.rows.get(i) {
                            Some(Ok(Reading::Analog(values))) => {
                                for text in values {
                                    cell(
                                        ui,
                                        RichText::new(text.clone()).font(palette.figures.clone()),
                                        198.0,
                                    );
                                }
                                if channel.unit.is_empty() {
                                    ui.label("No unit");
                                }
                            }
                            Some(Ok(Reading::Digital(pulse))) => {
                                pulse_cells(ui, palette, pulse.as_ref());
                            }
                            Some(Err(error)) => {
                                ui.add(egui::Label::new(error.to_string()).extend());
                            }
                            None => {
                                ui.label("Reading…");
                            }
                        }
                    });
                }
            });
    }
}

impl Request {
    fn start(&self, ctx: egui::Context, viewer: Arc<Viewer>) -> std::io::Result<Job> {
        let (send, receive) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let running = Arc::clone(&cancel);
        let request = self.clone();
        let worker = std::thread::Builder::new()
            .name("tickwave cursor measurements".into())
            .spawn(move || {
                // A failed reader may disconnect the channel. Wake the UI in that case too.
                let _wake = Repaint(ctx);
                let send = send;
                let rows = viewer.recording(|recording| {
                    request
                        .channels
                        .iter()
                        .take_while(|_| !running.load(Ordering::Relaxed))
                        .map(|&channel| request.read(recording, channel, &running))
                        .collect()
                });
                let _ = send.send(rows);
            })?;
        drop(worker);
        Ok(Job { receive, cancel })
    }

    fn read(&self, recording: &Recording, channel: usize, cancel: &AtomicBool) -> Row {
        let info = &recording.channels()[channel];
        if info.kind == ChannelKind::Digital {
            return Ok(Reading::Digital(probe::pulse_at(
                recording, channel, self.a, cancel,
            )?));
        }
        let a = probe::value_at(recording, channel, self.a, cancel)?;
        let b = self
            .b
            .map(|tick| probe::value_at(recording, channel, tick, cancel))
            .transpose()?
            .flatten();
        let delta = a.zip(b).map(|(a, b)| b - a);
        let values = [("A", a), ("B", b), ("Δ", delta)].map(|(name, value)| {
            let display = value.and_then(|value| {
                format_value(
                    value,
                    info.resolution.map(Resolution::step),
                    &info.unit,
                    info.significant.map(u32::from),
                )
            });
            format!("{name}  {}", display.as_deref().unwrap_or("—"))
        });
        Ok(Reading::Analog(values))
    }
}

struct Repaint(egui::Context);

impl Drop for Repaint {
    fn drop(&mut self) {
        self.0.request_repaint();
    }
}

fn cell(ui: &mut egui::Ui, text: RichText, width: f32) {
    let full = text.text().to_owned();
    ui.allocate_ui_with_layout(
        egui::vec2(width, ui.text_style_height(&egui::TextStyle::Body)),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(width);
            ui.add(egui::Label::new(text).truncate())
                .on_hover_text(full)
        },
    );
}

fn pulse_cells(ui: &mut egui::Ui, palette: &Palette, pulse: Option<&PulseFigures>) {
    let figures = |text| RichText::new(text).font(palette.figures.clone());
    let width = pulse.map_or_else(
        || "A  —".into(),
        |p| format!("A  {:4} {}", p.level, p.width),
    );
    cell(ui, figures(width), 270.0);
    if let Some(p) = pulse {
        for (name, value, width) in [
            ("1/width ", &p.inverse_width, 178.0),
            ("period ", &p.period, 165.0),
            ("", &p.frequency, 142.0),
            ("duty ", &p.duty, 147.0),
        ] {
            let text = value
                .as_ref()
                .map_or_else(String::new, |value| format!("{name}{value}"));
            cell(ui, figures(text), width);
        }
    }
}
