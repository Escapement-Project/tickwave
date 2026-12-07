//! A frame of egui's graph with its rows interleaved and sized, as instructions and estimated
//! cycles under Callgrind: the traces V, I and P and the lanes DIO0 to DIO3 in the order DIO0, V,
//! DIO1, I, DIO2, P, DIO3, DIO0 and DIO2 set 60 points tall and I 300, in a window 2,000 points
//! wide, its answer landed and nothing asked. AccessKit is on, so each row's height handle gives
//! its node with the least and greatest height it can take (`interleaved`). Apart from
//! `egui.rs`, since a tree from before the graph took rows' order and heights can't build it.
use std::hint::black_box;
use std::time::Duration;

use egui::{Pos2, RawInput, Rect, vec2};
use escapement_tickwave_bench::{CLOCK_HZ, Capture};
use escapement_tickwave_egui::{Graph, Palette, TraceState, ViewState, Viewer, Window};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const DIR: &str = env!("CARGO_TARGET_TMPDIR");
const SECOND: i64 = CLOCK_HZ as i64;
const ORDER: [usize; 7] = [4, 0, 5, 1, 6, 8, 7];

struct Host {
    ctx: egui::Context,
    viewer: Viewer,
    state: ViewState,
    palette: Palette,
    traces: Vec<TraceState>,
}

fn frame(host: &mut Host) -> egui::FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(2000.0, 900.0))),
        ..RawInput::default()
    };
    let Host {
        ctx,
        viewer,
        state,
        palette,
        traces,
    } = host;
    ctx.run_ui(input, |ui| {
        ui.add(
            Graph::traces(viewer, state, palette, traces)
                .lanes(&[4, 5, 6, 7])
                .order(&ORDER)
                .motion(false),
        );
    })
}

/// The interleaved rows over 4 s to 6 s, their answer landed.
fn interleaved(capture: Capture) -> Host {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let viewer = Viewer::open(&ctx, &capture.path(DIR)).unwrap();
    let mut state = ViewState::default();
    state.window = Window::At(4 * SECOND..6 * SECOND);
    state.heights.extend([(4, 60.0), (6, 60.0), (1, 300.0)]);
    let mut host = Host {
        palette: Palette::from_visuals(&egui::Visuals::default()),
        ctx,
        viewer,
        state,
        traces: [0, 1, 8].map(TraceState::new).to_vec(),
    };
    let mut quiet = 0;
    for _ in 0..20_000 {
        frame(&mut host);
        if host.viewer.answer().is_some() && !host.viewer.busy() {
            quiet += 1;
            if quiet == 5 {
                return host;
            }
        } else {
            quiet = 0;
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    panic!("no answer settled");
}

// The host is returned, so dropping it, and the viewer's thread with it, isn't counted.
#[library_benchmark]
#[bench::interleaved(args = (Capture::Verge,), setup = interleaved)]
fn rows_order_frame(mut host: Host) -> Host {
    black_box(frame(&mut host));
    host
}

library_benchmark_group!(name = egui_rows, benchmarks = [rows_order_frame]);

main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = egui_rows
);
