//! A frame of an article of egui's, as instructions and estimated cycles under Callgrind: the bench's
//! swd-long capture in a page 1,920 points wide, with its SWD decoder's rows, over 380 reads, the one in the
//! middle selected with its card under the rows. At rest (`rest`) and in a pan, a point further than the
//! frame before (`pan`). The same rows and card as a host with a graph and a shelf of its own has
//! them (`own`). And the article at rest under a line of text that links to that read and a figure of
//! it (`text`). Apart from `egui.rs`, since a tree from before there were articles can't build it.
use std::hint::black_box;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use egui::{Pos2, RawInput, Rect, vec2};
use escapement_tickwave_bench::{Capture, SWD_BEFORE, SWD_PERIOD};
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_egui::shelf::ShelfState;
use escapement_tickwave_egui::{
    Article, Decode, DecodeOptions, DecodeState, Graph, Palette, ViewState, Viewer, Window,
};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_view::{Cache, Recording};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const DIR: &str = env!("CARGO_TARGET_TMPDIR");
const SWD: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#;
/// Ticks a read, the read in the middle, and how many are in the window.
const READ: i64 = 48 * SWD_PERIOD;
const MIDDLE: i64 = 2000;
const READS: i64 = 380;

struct Page<T> {
    ctx: egui::Context,
    time: f64,
    window: Range<i64>,
    holds: T,
}

/// What a page has the recording in.
trait Holds {
    /// The middle read, `of`, selected with its card, once it is there to select.
    fn select(&mut self, of: &str);
    fn draw(&mut self, ui: &mut egui::Ui, window: &Range<i64>);
    fn busy(&self) -> bool;
}

struct Reading {
    article: Article,
    /// The citation that a link and a figure over it are of.
    text: Option<String>,
}

struct Own {
    viewer: Viewer,
    decode: Decode,
    view: ViewState,
    state: DecodeState,
    shelf: ShelfState,
    palette: Palette,
}

impl Holds for Reading {
    fn select(&mut self, of: &str) {
        self.article.go_to(of);
    }

    fn draw(&mut self, ui: &mut egui::Ui, window: &Range<i64>) {
        self.article.set_window(window.clone());
        if let Some(of) = &self.text {
            ui.horizontal_wrapped(|ui| {
                ui.label("In the middle of it the probe reads");
                self.article.link(ui, "one word more", of);
            });
            self.article.figure(ui, of);
        }
        self.article.show(ui);
    }

    fn busy(&self) -> bool {
        self.article.viewer().busy()
    }
}

impl Holds for Own {
    fn select(&mut self, of: &str) {
        let selects = self.decode.select_citation(&mut self.state, of);
        selects.expect("the middle read is an item");
        self.shelf.show_item();
    }

    fn draw(&mut self, ui: &mut egui::Ui, window: &Range<i64>) {
        self.view.window = Window::At(window.clone());
        let graph = Graph::lanes_only(&self.viewer, &mut self.view, &self.palette)
            .lanes(&[0, 1])
            .decoded(&self.decode, &mut self.state)
            .shelf(&mut self.shelf);
        ui.add(graph);
    }

    fn busy(&self) -> bool {
        self.viewer.busy() || self.decode.busy()
    }
}

fn frame<T: Holds>(page: &mut Page<T>) -> egui::FullOutput {
    page.time += 1.0 / 60.0;
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 900.0))),
        time: Some(page.time),
        ..RawInput::default()
    };
    let (holds, window) = (&mut page.holds, &page.window);
    page.ctx.run_ui(input, |ui| holds.draw(ui, window))
}

/// `holds` in a page, drawn until all it says of the middle read is there and nothing more is read.
fn settled<T: Holds>(ctx: egui::Context, holds: T) -> Page<T> {
    let clocked = 10 + (SWD_BEFORE + MIDDLE * 48) * SWD_PERIOD + SWD_PERIOD / 2;
    let start = 10 + (SWD_BEFORE + MIDDLE * 48) * SWD_PERIOD - READS / 2 * READ;
    let mut page = Page {
        ctx,
        time: 0.0,
        window: start..start + READS * READ,
        holds,
    };
    let says = |out: &egui::FullOutput| {
        (out.shapes.iter()).any(|c| match &c.shape {
            egui::Shape::Text(t) => t.galley.text() == "parity",
            _ => false,
        })
    };
    let mut quiet = 0;
    for _ in 0..20_000 {
        let out = frame(&mut page);
        let there = says(&out);
        if !there {
            page.holds.select(&format!("swd/transfer/{clocked}"));
        }
        quiet = if there && !page.holds.busy() {
            quiet + 1
        } else {
            0
        };
        if quiet == 60 {
            return page;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("the middle read's card never settled");
}

fn article(text: bool) -> Page<Reading> {
    let ctx = egui::Context::default();
    let bytes = std::fs::read(Capture::SwdLong.path(DIR)).unwrap();
    let id = Footer::parse_file(&bytes).unwrap().header.content_id;
    let sidecar = format!("format = \"tickwave-annotations/1.4\"\nrecording_id = \"{id}\"\n{SWD}");
    let mut article = Article::of_bytes(&ctx, "swd-long", bytes, Some(&sidecar)).unwrap();
    article.palette(Palette::from_visuals(&egui::Visuals::dark()));
    let clocked = 10 + (SWD_BEFORE + MIDDLE * 48) * SWD_PERIOD + SWD_PERIOD / 2;
    let text = text.then(|| format!("swd/transfer/{clocked}"));
    settled(ctx, Reading { article, text })
}

fn own(_: ()) -> Page<Own> {
    let ctx = egui::Context::default();
    let path = Capture::SwdLong.path(DIR);
    let viewer = Viewer::open(&ctx, &path).unwrap();
    let again = move || {
        let file = Arc::new(std::fs::File::open(&path)?);
        Ok(Arc::new(Recording::open(file, Cache::new(64 << 20))?))
    };
    let recipe = Recipe::parse(SWD).unwrap();
    let mut state = DecodeState::default();
    state.open(Some(vec!["swd".to_owned()]));
    let decode = Decode::start(&ctx, DecodeOptions::default(), registry(), recipe, again);
    let own = Own {
        viewer,
        decode,
        view: ViewState::default(),
        state,
        shelf: ShelfState::default(),
        palette: Palette::from_visuals(&egui::Visuals::dark()),
    };
    settled(ctx, own)
}

fn article_panned(text: bool) -> Page<Reading> {
    panned(article(text))
}

fn own_panned(_: ()) -> Page<Own> {
    panned(own(()))
}

/// `page` a few frames into a pan, a point to a frame, the next one still to draw.
fn panned<T: Holds>(mut page: Page<T>) -> Page<T> {
    for _ in 0..6 {
        moves(&mut page);
        frame(&mut page);
    }
    moves(&mut page);
    page
}

fn moves<T>(page: &mut Page<T>) {
    let by = (page.window.end - page.window.start) / 2000;
    page.window = page.window.start + by..page.window.end + by;
}

// The page is returned, so dropping it, and its threads with it, isn't counted.
#[library_benchmark]
#[bench::rest(args = (false,), setup = article)]
#[bench::text(args = (true,), setup = article)]
#[bench::pan(args = (false,), setup = article_panned)]
fn article_frame(mut page: Page<Reading>) -> Page<Reading> {
    black_box(frame(&mut page));
    page
}

#[library_benchmark]
#[bench::rest(args = ((),), setup = own)]
#[bench::pan(args = ((),), setup = own_panned)]
fn own_frame(mut page: Page<Own>) -> Page<Own> {
    black_box(frame(&mut page));
    page
}

library_benchmark_group!(name = egui_article, benchmarks = [article_frame, own_frame]);

main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = egui_article
);
