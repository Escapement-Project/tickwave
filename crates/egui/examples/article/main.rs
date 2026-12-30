//! A page of text with a recording to read in it (`Article`), as an app would have it.
//!
//!     cargo run --release -p escapement-tickwave-egui --features article,face --example article
//!
//! It opens an SWD capture of the web's tests, or the recording it is given with the annotations
//! bundled in that. `--night` takes the desktop face's dark side, `--width` makes the page as narrow as a
//! phone's, and `--height` gives the view a height, in which its rows scroll.

use std::path::PathBuf;

use clap::Parser;
use escapement_tickwave_desktop::{DAY, NIGHT};
use escapement_tickwave_egui::{Article, BindFailure, Palette};

const CAPTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../web/fixtures/identify-swd.tickwave"
);
const NOTES: &str = include_str!("notes.toml");

#[derive(Parser)]
struct Args {
    /// A finished recording to read.
    recording: Option<PathBuf>,
    #[arg(long)]
    night: bool,
    /// How wide the page is, in points.
    #[arg(long, default_value_t = 1000.0)]
    width: f32,
    /// How tall the view is, in points, rather than as tall as what it shows.
    #[arg(long)]
    height: Option<f32>,
    /// The note or decoded item to go to as it opens.
    #[arg(long)]
    cite: Option<String>,
    /// Where the recording is on the web, for its Open in tickwave.
    #[arg(long)]
    address: Option<String>,
}

struct Page {
    article: Article,
    width: f32,
}

impl Page {
    fn open(ctx: &egui::Context, args: &Args) -> Result<Self, BindFailure> {
        let mut article = match &args.recording {
            Some(path) => Article::open(ctx, path)?,
            None => {
                let bytes = std::fs::read(CAPTURE)?;
                Article::of_bytes(ctx, "identify-swd.tickwave", bytes, Some(NOTES))?
            }
        };
        let face = if args.night { NIGHT } else { DAY };
        article.palette(Palette::from(&face));
        article.height(args.height);
        if let Some(address) = &args.address {
            article.address(address, None);
        }
        if let Some(citation) = &args.cite {
            article.go_to(citation);
        }
        Ok(Self {
            article,
            width: args.width,
        })
    }

    fn text(&mut self, ui: &mut egui::Ui) {
        ui.heading("How a probe says hello");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.label("Before anything else a debug probe has to find out what it is wired to. It ");
            self.article
                .link(ui, "holds the data wire high", "reset-clock");
            ui.label(
                " for long enough to reset the chip's debug port, says that it wants to talk SWD, \
                 and then asks the chip who it is. ",
            );
            self.article.link(ui, "All of that", "attach");
            ui.label(" takes less than half a millisecond. This is the question, and its answer:");
        });
        ui.add_space(12.0);
        self.article.figure(ui, "dpidr-read");
        ui.add_space(12.0);
        ui.label("Here is the recording that it is from, to look around in:");
        ui.add_space(12.0);
        self.article.show(ui);
        ui.add_space(12.0);
        ui.label("Everything after that is the same few words, over and over.");
    }
}

impl eframe::App for Page {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.set_width(ui.available_width().min(self.width));
                self.text(ui);
            });
        });
    }
}

fn main() -> eframe::Result {
    let args = Args::parse();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1040.0, 860.0]),
        ..Default::default()
    };
    eframe::run_native(
        "tickwave article",
        options,
        Box::new(move |cc| {
            escapement_tickwave_desktop::install(&cc.egui_ctx);
            cc.egui_ctx.set_theme(match args.night {
                true => egui::Theme::Dark,
                false => egui::Theme::Light,
            });
            Ok(Box::new(Page::open(&cc.egui_ctx, &args)?))
        }),
    )
}
