//! The egui renderer's demo: a recording in a `Graph` with a `Strip` under it.
//!
//!     cargo run --release -p escapement-tickwave-egui --features decode,face --example demo -- web/fixtures/energy.tickwave
//!     cargo run --release -p escapement-tickwave-egui --features decode,face --example demo -- --live 100000
//!
//! With `--live N` it records a synthetic capture at N samples a second, with V and I samples, a
//! range flag, `under_range` and DIO lanes, as verge's energy captures have when they record DIO
//! pins, and shows it as it is written; with `--seconds S` as well, the recorder finishes after S
//! seconds and the demo reopens the recording finished; with `--from S` it starts S seconds in,
//! written as fast as they can be. A recording's stored view (ANNOTATIONS.md, "The stored view")
//! gives the channels drawn, the window it opens at and the trace's colour, as a page's view takes
//! them; a recording that stores no colour draws its trace in ink. The other colours and the fonts
//! are the project's desktop face, from escapement-tickwave-desktop. The graph's probe reads the
//! row under the pointer, and a sample its `under_range` flag is high at reads "under range".
//! `--replay FILE` writes a finished recording again at its own pace, as its instrument wrote it,
//! and shows it as it is written, as `--live` does. `--figures LOG` writes each frame's timing to
//! LOG, and with `--replay` each batch's to LOG.batches, for the followed window's figures in
//! crates/viewer/figures; `--pace` holds frames to 60 a second. `--trace FILE` writes every span as
//! a Chrome trace, for Perfetto or chrome://tracing, and `--quit-after S` closes the window after S
//! seconds. For measuring, `--window FROM..TO` opens at a window, in seconds, `--cursors FROM..TO`
//! with cursor A and B there, and `--repaint` draws every frame though nothing changes. As it
//! exits, the demo logs its peak resident set, as Linux gives it.
//!
//! `--recipe FILE` decodes the recording as the file's `[[decode]]` tables say, through the
//! reference decoders, and draws the decoded tracks under the graph with the side panel beside it.
//! A track's name opens its decoder's settings; in the top bar, `+ Row` adds a decoder, and beside it
//! the recording's settings are put back. `--decode` starts with nothing decoded, to add decoders:
//!
//!     cargo run --release -p escapement-tickwave-egui --features decode,face --example demo -- \
//!         web/fixtures/identify-swd.tickwave --recipe crates/decoders/recipes/swd.toml
//!
//! A recording with no analog channel then draws its digital ones as lanes alone.

mod live;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Parser;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_desktop::{DAY, NIGHT};
use escapement_tickwave_egui::shelf::{FOOT, ShelfState};
use escapement_tickwave_egui::view::{Cache, ChannelKind, Recording};
use escapement_tickwave_egui::{
    BindFailure, Cursors, Decode, DecodeOptions, DecodeState, Flag, Graph, Palette, Strip,
    ViewState, Viewer, Window, Y,
};
use tracing::{error, info};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[derive(Parser)]
struct Args {
    /// A finished recording to open.
    #[arg(required_unless_present_any = ["live", "replay"])]
    recording: Option<PathBuf>,
    /// Write this finished recording again at its own pace and show it as it is written.
    #[arg(long, conflicts_with_all = ["recording", "live"])]
    replay: Option<PathBuf>,
    /// Write each frame's timing here: when its `ui` began and ended, in microseconds from the
    /// start, the frame before's CPU time as eframe measured it, less any `--pace` wait, in
    /// microseconds, and the end of the extent of the answer the graph drew.
    #[arg(long)]
    figures: Option<PathBuf>,
    /// Begin frames no sooner than a 60th of a second apart, as a display's refresh would.
    #[arg(long)]
    pace: bool,
    /// Record a synthetic capture at this many samples a second and show it as it is written.
    #[arg(long, conflicts_with = "recording")]
    live: Option<u64>,
    /// With `--live`, finish the recording after this many seconds and reopen it finished.
    #[arg(long, requires = "live")]
    seconds: Option<u64>,
    /// With `--live`, write this many seconds as fast as they can be before showing it, to
    /// follow a recording that has run that long.
    #[arg(long, requires = "live", default_value_t = 0)]
    from: u64,
    /// Close the window this many seconds after its first frame.
    #[arg(long)]
    quit_after: Option<f64>,
    /// Write every span, at debug level, as a Chrome trace to this file.
    #[arg(long)]
    trace: Option<PathBuf>,
    /// Open at this window, `FROM..TO` in seconds, rather than following.
    #[arg(long, value_parser = seconds)]
    window: Option<(f64, f64)>,
    /// Open with cursors A and B here, `FROM..TO` in seconds.
    #[arg(long, value_parser = seconds)]
    cursors: Option<(f64, f64)>,
    /// Draw every frame, though nothing changes, to measure a frame's cost.
    #[arg(long)]
    repaint: bool,
    /// Decode the recording as this file's `[[decode]]` tables say.
    #[arg(long, requires = "recording")]
    recipe: Option<PathBuf>,
    /// Decode the recording, starting with nothing decoded: add decoders with `+ Row`.
    #[arg(long, requires = "recording", conflicts_with = "recipe")]
    decode: bool,
}

/// `FROM..TO`, in seconds.
fn seconds(s: &str) -> Result<(f64, f64), String> {
    let (a, b) = s.split_once("..").ok_or("FROM..TO")?;
    let n = |x: &str| x.trim().parse::<f64>().map_err(|e| format!("{x}: {e}"));
    Ok((n(a)?, n(b)?))
}

/// The window a live recording follows, in seconds, as verge's bench opens.
const LIVE_SPAN: i64 = 10;
/// The strip's height, and the room between it and the graph, in points.
const STRIP: f32 = 64.0;
const SPACE: f32 = 8.0;

/// Opens the recording at `path`, as `Decode` asks of its host.
fn opening(path: PathBuf) -> impl Fn() -> Result<Arc<Recording>, BindFailure> + Send + Sync {
    move || {
        let file = std::fs::File::open(&path)?;
        Ok(Arc::new(Recording::open(
            Arc::new(file),
            Cache::new(64 << 20),
        )?))
    }
}

struct Demo {
    viewer: Arc<Viewer>,
    state: ViewState,
    cursors: Cursors,
    /// The day's palette and the night's.
    palettes: [Palette; 2],
    night: bool,
    /// None draws the lanes alone.
    trace: Option<usize>,
    flags: Vec<Flag<'static>>,
    lanes: Vec<usize>,
    decode: Option<(Decode, DecodeState)>,
    shelf: ShelfState,
    /// The window to follow when Follow is pressed.
    follow: Window,
    /// The fixed range Fit Y replaced, for Fit Y pressed again.
    unfit: Option<Y>,
    quit_after: Option<f64>,
    /// egui's time at the first frame, which `quit_after` counts from.
    first: Option<f64>,
    repaint: bool,
    live: Option<live::Live>,
    figures: Option<std::io::BufWriter<std::fs::File>>,
    /// When the demo started, which the figures count from, and how long `--pace` held the frame
    /// before this one and this one, which eframe counts in its time.
    epoch: Instant,
    pace: bool,
    held: [Duration; 2],
    last: Option<Instant>,
}

impl Demo {
    fn new(cc: &eframe::CreationContext<'_>, args: &Args) -> Result<Self, String> {
        let ctx = &cc.egui_ctx;
        escapement_tickwave_desktop::install(ctx);
        let night = ctx.theme() == egui::Theme::Dark;
        let epoch = Instant::now();
        let (viewer, live, follow) = match (&args.recording, args.live) {
            _ if args.replay.is_some() => {
                let path = args.replay.as_ref().expect("a replay");
                let batches = (args.figures.as_ref()).map(|f| f.with_extension("batches"));
                let (viewer, live) = live::replay(ctx, path, epoch, batches)?;
                let timebase = viewer.recording(|r| r.timebase());
                let span = LIVE_SPAN * (timebase.num() / timebase.den()) as i64;
                (viewer, Some(live), Window::Follow { span })
            }
            (_, Some(rate)) => {
                let (viewer, live) = live::start(ctx, rate, args.seconds, args.from)?;
                let timebase = viewer.recording(|r| r.timebase());
                let span = LIVE_SPAN * (timebase.num() / timebase.den()) as i64;
                (viewer, Some(live), Window::Follow { span })
            }
            (Some(path), None) => {
                let viewer =
                    Viewer::open(ctx, path).map_err(|e| format!("{}: {e}", path.display()))?;
                info!(path = %path.display(), "opened");
                (Arc::new(viewer), None, ViewState::default().window)
            }
            (None, None) => return Err("a recording or --live".into()),
        };
        // The view the recording stores, where it stores one that reads.
        let stored = viewer.recording(|r| r.stored_view()).ok().flatten();
        let (trace, flag, lanes) = viewer.recording(|r| {
            let channels = r.channels();
            let analog = |c: &&escapement_tickwave_egui::view::ChannelInfo| {
                !matches!(c.kind, ChannelKind::Digital)
            };
            // Its channels, in its order: the first analog one the trace, the digital ones lanes.
            let named: Option<Vec<usize>> = (stored.as_ref())
                .and_then(|v| v.channels.as_ref())
                .map(|names| names.iter().filter_map(|n| r.channel(n)).collect());
            let trace = match &named {
                Some(named) => named.iter().copied().find(|&i| analog(&&channels[i])),
                None => r.channel("I").filter(|&i| analog(&&channels[i])),
            }
            .or_else(|| channels.iter().position(|c| analog(&c)));
            let digital = |c: &escapement_tickwave_egui::view::ChannelInfo| {
                matches!(c.kind, ChannelKind::Digital)
            };
            let lanes: Vec<usize> = match &named {
                Some(named) => (named.iter().copied())
                    .filter(|&i| digital(&channels[i]))
                    .collect(),
                None => (channels.iter().enumerate())
                    .filter(|(_, c)| digital(c) && c.name.starts_with("DIO"))
                    .map(|(i, _)| i)
                    .collect(),
            };
            // A protocol capture names no DIO lanes: its digital channels, in order.
            let lanes = match lanes.is_empty() && named.is_none() {
                true => (channels.iter().enumerate())
                    .filter(|(_, c)| digital(c))
                    .map(|(i, _)| i)
                    .collect(),
                false => lanes,
            };
            (trace, r.channel("under_range"), lanes)
        });
        let recipe = match (&args.recipe, args.decode) {
            (Some(file), _) => {
                let text = std::fs::read_to_string(file)
                    .map_err(|e| format!("{}: {e}", file.display()))?;
                Some(Recipe::parse(&text).map_err(|e| format!("{}: {e}", file.display()))?)
            }
            (None, true) => Some(Recipe::default()),
            (None, false) => None,
        };
        let decode = match (recipe, &args.recording) {
            (Some(recipe), Some(path)) => {
                let open = opening(path.clone());
                let d = Decode::start(ctx, DecodeOptions::default(), registry(), recipe, open);
                Some((d, DecodeState::default()))
            }
            _ => None,
        };
        if trace.is_none() && decode.is_none() {
            return Err("the recording has no analog channel to draw".into());
        }
        info!(trace, ?flag, ?lanes, "drawing");
        let stored_span = (stored.as_ref())
            .filter(|v| v.start.is_some() || v.end.is_some())
            .map(|v| {
                let length = viewer.recording(|r| r.length());
                Window::At(v.start.unwrap_or(0)..v.end.unwrap_or(length))
            });
        let timebase = viewer.recording(|r| r.timebase());
        let tick = |s: f64| (s * timebase.num() as f64 / timebase.den() as f64) as i64;
        let window = match (args.window, stored_span) {
            (Some((a, b)), _) => Window::At(tick(a)..tick(b)),
            (None, Some(span)) => span,
            (None, None) => follow.clone(),
        };
        Ok(Self {
            viewer,
            state: {
                let mut state = ViewState::default();
                state.window = window;
                state
            },
            cursors: {
                let mut cursors = Cursors::default();
                if let Some((a, b)) = args.cursors {
                    cursors.place_a_at(tick(a));
                    cursors.place_b_at(tick(b));
                }
                cursors
            },
            palettes: [Palette::from(&DAY), Palette::from(&NIGHT)],
            night,
            trace,
            flags: (trace.zip(flag).into_iter())
                .map(|(trace, channel)| Flag {
                    trace,
                    channel,
                    word: Some("under range"),
                })
                .collect(),
            lanes,
            decode,
            shelf: ShelfState::default(),
            follow,
            unfit: None,
            quit_after: args.quit_after,
            first: None,
            repaint: args.repaint,
            live,
            figures: match &args.figures {
                Some(p) => Some(std::io::BufWriter::new(
                    std::fs::File::create(p).map_err(|e| format!("{}: {e}", p.display()))?,
                )),
                None => None,
            },
            epoch,
            pace: args.pace,
            held: [Duration::ZERO; 2],
            last: None,
        })
    }

    /// The host's now while the recording is being written.
    fn now(&self) -> Option<i64> {
        self.live.as_ref().and_then(live::Live::now)
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.toggle_value(&mut self.night, "Night").clicked() {
                ui.ctx().set_theme(if self.night {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                });
            }
            let mut fit = matches!(self.state.y, Y::Fit);
            if ui.toggle_value(&mut fit, "Fit Y").clicked() {
                if fit {
                    self.unfit = Some(self.state.y);
                    self.state.y = Y::Fit;
                } else {
                    // Pressed again: the range it replaced, where there was one.
                    self.state.y = self.unfit.take().unwrap_or(Y::Fit);
                }
            }
            let mut following = matches!(self.state.window, Window::Follow { .. });
            if ui.toggle_value(&mut following, "Follow").clicked() {
                self.state.window = if following {
                    self.follow.clone()
                } else {
                    let extent = self.viewer.answer().and_then(|a| a.extent.clone());
                    Window::At(self.state.window.resolve(extent.as_ref(), self.now()))
                };
            }
            if let Some((decode, state)) = &mut self.decode {
                let row = ui.button("+ Row").on_hover_text("Add a decoder");
                if row.clicked() {
                    state.add_row(&row);
                }
                if let Some(settings) = decode.settings()
                    && settings.can_switch
                    && ui.button(settings.switch).clicked()
                {
                    decode.switch_settings(state);
                }
            }
            if let Some(failure) = self.viewer.failure() {
                ui.colored_label(
                    self.palettes[usize::from(self.night)].attention_ink,
                    failure,
                );
            }
        });
    }
}

impl eframe::App for Demo {
    fn logic(&mut self, _: &egui::Context, _: &mut eframe::Frame) {
        let frame = Duration::from_secs_f64(1.0 / 60.0);
        let held = match (self.pace, self.last) {
            (true, Some(last)) => frame.saturating_sub(last.elapsed()),
            _ => Duration::ZERO,
        };
        std::thread::sleep(held);
        self.held = [self.held[1], held];
        self.last = Some(Instant::now());
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let began = self.epoch.elapsed();
        // The answer the graph is about to draw, read before it: one landing between is counted
        // a frame late.
        let extent = (self.viewer.answer()).and_then(|a| a.extent.clone());
        if self.repaint {
            ui.ctx().request_repaint();
        }
        if let Some(after) = self.quit_after {
            let now = ui.input(|i| i.time);
            let after = after + *self.first.get_or_insert(now);
            if now >= after {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                // A frame at the deadline, though nothing else asks for one.
                ui.ctx().request_repaint_after_secs((after - now) as f32);
            }
        }
        egui::Panel::top("controls").show(ui, |ui| self.controls(ui));
        let now = self.now();
        let palette = &self.palettes[usize::from(self.night)];
        egui::CentralPanel::default().show(ui, |ui| {
            let height = ui.available_height() - STRIP - SPACE;
            let graph = match self.trace {
                Some(trace) => Graph::new(&self.viewer, &mut self.state, palette, trace),
                None => Graph::lanes_only(&self.viewer, &mut self.state, palette),
            }
            .flags(&self.flags)
            .lanes(&self.lanes)
            .cursors(&mut self.cursors)
            .include_zero(true)
            .now(now)
            .height(height);
            match &mut self.decode {
                Some((decode, state)) => {
                    let graph = graph.height(height - FOOT);
                    ui.add(graph.decoded(decode, state).shelf(&mut self.shelf));
                }
                None => {
                    ui.add(graph);
                }
            }
            ui.add_space(SPACE);
            ui.add(
                Strip::new(&self.viewer, &mut self.state, palette)
                    .include_zero(true)
                    .now(now)
                    .height(STRIP),
            );
        });
        if let Some(out) = &mut self.figures {
            use std::io::Write as _;
            let cpu = (frame.info().cpu_usage).map_or(-1, |s| {
                (f64::from(s) * 1e6) as i64 - self.held[0].as_micros() as i64
            });
            let end = extent.map_or(-1, |e| e.end);
            let ended = self.epoch.elapsed();
            let (began, ended) = (began.as_micros(), ended.as_micros());
            let _ = writeln!(out, "{began} {ended} {cpu} {end}").and_then(|()| out.flush());
        }
    }
}

/// The process's peak resident set, `VmHWM` in /proc/self/status, where the system gives one.
fn peak_rss() -> Option<String> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    Some(line.trim().to_owned())
}

fn main() -> std::process::ExitCode {
    let args = Args::parse();
    let (chrome, _flush) = match &args.trace {
        Some(path) => {
            let (layer, guard) = tracing_chrome::ChromeLayerBuilder::new()
                .file(path)
                .include_args(true)
                .build();
            let debug = tracing_subscriber::filter::LevelFilter::DEBUG;
            (Some(layer.with_filter(debug)), Some(guard))
        }
        None => (None, None),
    };
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        ))
        .with(chrome)
        .init();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("tickwave")
            .with_inner_size([1280.0, 760.0]),
        ..Default::default()
    };
    let result = eframe::run_native(
        "tickwave demo",
        options,
        Box::new(move |cc| Ok(Box::new(Demo::new(cc, &args)?))),
    );
    if let Some(peak) = peak_rss() {
        info!(peak, "peak resident set");
    }
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            error!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
