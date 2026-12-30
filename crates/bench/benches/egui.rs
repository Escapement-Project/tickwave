//! A frame of egui's graph, as instructions and estimated cycles under Callgrind: the trace of I
//! and DIO0 to DIO3 in lanes, in a window 2,000 points wide, its answer landed and nothing asked,
//! so the query thread idles and the count is the frame's alone, egui's own work included. Eight
//! frames: the bench crate's layout plain; the same with four painted spans, two of them dashed;
//! `Markers` over a second, 1,000 of its 36,000 markers in the window, and over all 36 s; the plain
//! one over 10 ms, I's samples drawn as a line through them; the plain one moved past what its
//! answer covers, the viewer let go of its file so nothing is asked, its lanes drawn from their
//! columns over the extent; and the plain one with the pointer resting in the trace's row, and on
//! DIO0, where the probe reads, and moved a point in each. And the painted one shaped
//! (`Graph::shaping`): I moved 0.25 s later and DIO1 0.1 s earlier, I and DIO2 each kept to a
//! second of its own and faded past it, its moved answer landed (`shaped`); and the same moves
//! while the answer held was read unmoved, the viewer let go of its file so nothing is asked, each
//! moved row drawn from that answer moved, as frames draw while a grip drags (`shifted`). Both draw
//! each row's grip and its bars. And the plain one shaped with DIO1's grip held and dragged 10
//! points right, a point a frame, the counted frame a point further (`grip_dragged`): the moves
//! wait for the let-go, so nothing is asked, and the frame moves DIO1, looks for an edge of another
//! lane within 6 points of one of its own, and draws it moved from the answer held. And the painted
//! one shaped with its channels in two groups, as two inputs of a merge, I, DIO0 and DIO1 one and
//! DIO2 and DIO3 the other, the second aligned 0.2 s later, its moved answer landed: a head band
//! and its grip above each group's rows (`grouped`); and the plain one so grouped with the second
//! group's grip pressed and dragged 10 points right, a point a frame, the counted frame a point
//! further (`head_dragged`): the frame aligns the group, looks for an edge of the other group's
//! lanes within 6 points of one of its own, says the alignment beside the pointer, and draws its
//! lanes moved from the answer held.
//!
//! And `dense_frame`, the traces V, I and P over a second, 26 samples of noise to a column, in a
//! window 3,840 pixels wide at two a point, with what egui does after: its shapes cut into the
//! triangles a GPU takes. As recorded (`plain`), and with I painted in two roles, the second dashed
//! (`painted`).
//!
//! And `pan_frame`, a frame of a pan of the plain graph with its names in a column, a point further
//! than the frame before, the viewer let go of its file so nothing is asked, with what egui does
//! after: alone (`rows`), and with the whole recording over the rows (`overview`).
//!
//! And `decoded_frame`, a frame of the graph with its decode on the bench's swd-long capture
//! (`Capture::SwdLong`), drawn as egui's `frame_times` test draws a decode: SWCLK and SWDIO in
//! lanes under SWD, ADIv5 and MEM-AP's tracks and the foot, 1,920 points wide, the pass
//! finished, over 380 reads in the middle, about as crowded as the tracks still draw boxes in.
//! Every decoder open, its wires painted by who drives them (the default), with the pointer away or
//! resting on a read's box; and unpainted. And with every decoder shut, as a recording opens.
//!
//! And `decoded_roles`, the painted frame with SWD's three driver roles each in a colour of the
//! host's own, as a host with role tokens draws them, so a row's stretches differ: over the 380
//! reads (`coloured`), where the lanes draw solid, and over 40 of them (`zoomed_40`), where SWDIO
//! draws its lines.
//!
//! And `moved_frame`, a frame of a pan and of a zoom of that graph, its decoders shut and one more
//! reading SWDIO wrongly, whose errors fill a list: with that list shut (`pan`, `zoom`) and open
//! (`pan_errors`, `zoom_errors`).
//!
//! And `card_frame`, a frame of a pan of that graph, its decoders open, with the middle read's
//! card open (`pan`), and with that read selected and no shelf (`pan_shut`); and the frame that a
//! step draws the next read's card in (`step`).
//!
//! And `dragged_frame`, a frame of a drag of cursor B by its line, a point further than the frame
//! before, from the ends of that read: beside the read's card (`card`), and beside the form of a
//! note on it, whose end B is and which the lane draws as it stands (`form`). And with no card, the
//! strip over the axis and the flags in it (`flags`), and beside them what can be done from A to B
//! (`tools`). And with the list A to B under those too, drawn as it stands (`list`), and taking in
//! the figures read since the last frame that did (`list_takes`).
//!
//! And `listed_frame`, the same drag over three traces and four lanes with the list A to B under
//! them: shut (`shut`); open, in a frame that draws it as it stands (`draws`); and in one that
//! takes in the figures read since, and asks for the next (`takes`).
//!
//! And `paired_frame`, a frame of the time between two wires, of half a million periods of a lane:
//! as it stands (`rests`), and with the limit over them dragged a point further (`limits`).
//!
//! And `rows_frame`, the plain frame with AccessKit on, as a screen reader or kittest turns it on,
//! so each row's widgets give their nodes (`accesskit`); and the three traces V, I and P over the
//! four lanes, each trace on its own value scale, with the pointer resting on I's scale
//! (`scales`). Both draw as egui's graph has drawn since before it took rows' heights, so they run
//! on a tree from before it too. And the same three on `Capture::Overlaid`, whose sidecar overlays
//! them in one row, each on its own scale, the pointer resting on the row's scale (`overlaid`) or
//! in the middle of the row, reading each trace (`overlaid_read`); and both with the overlay off,
//! a row a trace, the pointer on I's scale or in I's row (`overlaid_off`, `overlaid_off_read`).
//!
//! And `table_frame`, a frame of the graph showing a persistence view (`Graph::persistence`) in
//! the same 2,000 points by 900, of the `Persist` capture's table around D0's 10,000 rises, D0
//! and the analog A over −10 ns to 40 ns, as persist.rs folds it: the fold complete, its image
//! drawn (`persistence`); and the fold standing part way, its reads held at 60 % of those a
//! complete fold makes until the bench ends, the image of what it folded drawn (`folding`); and
//! the complete one
//! with the pointer resting on D0's high rail after the anchor, the reading of its counts drawn
//! beside it (`persistence_read`).
//!
//! And `table_refold`, the fold of a table anchored on swd-long's 4,003 decoded transfers, its
//! decode's walk feeding it, over the decoded graph's 1,920 points by 600, from the fold complete:
//! ↑ pressed once, which zooms the view in, and frames until the fold of the new grid is complete
//! (`zoomed`); and five frames with nothing pressed (`still`). Besides the frames, on the threads
//! of their own, each slice of the viewer's fold job and each step of the decode worker (its
//! host's step, its `after_step` and its feed) are counted, the fold's and the walk's work in the
//! setup included: `zoomed` less `still` is the refold's.
use std::hint::black_box;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use egui::{Pos2, RawInput, Rect, vec2};
use escapement_tickwave_bench::{CLOCK_HZ, Capture, SWD_BEFORE, SWD_PERIOD};
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_egui::shelf::{List, NoteForm, Notes, Shelf, ShelfState, Writing, Written};
use escapement_tickwave_egui::track::ROW;
use escapement_tickwave_egui::view::format::annotations::Annotation;
use escapement_tickwave_egui::view::format::decode::Footer;
use escapement_tickwave_egui::{
    CursorTools, Cursors, Decode, DecodeOptions, DecodeState, Graph, Overview, Palette, Progress,
    ShapeState, Shown, Step, TraceState, ViewState, Viewer, Window, WrittenNote,
};
use escapement_tickwave_egui::{Folded, ViewerOptions};
use escapement_tickwave_view::{Bytes, Cache, Recording};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const DIR: &str = env!("CARGO_TARGET_TMPDIR");
const SECOND: i64 = CLOCK_HZ as i64;

/// What a host keeps for its graph, the graph's rect from the last frame, and where the pointer
/// rests, if it does.
struct Host {
    ctx: egui::Context,
    /// The window's size in points.
    size: egui::Vec2,
    viewer: Viewer,
    state: ViewState,
    palette: Palette,
    rect: Rect,
    pointer: Option<Pos2>,
    /// The traces V, I and P on scales of their own, where the host draws them, in place of I's
    /// alone.
    traces: Option<Vec<TraceState>>,
    /// The recording's overlays off: each trace in a row of its own.
    off: bool,
    /// The moves and kept spans the rows draw at, where the host shapes them.
    shape: Option<ShapeState>,
    /// The primary button pressed or let go of at the pointer in the next frame.
    button: Option<bool>,
    /// The names in a column, and whether the whole recording lies over the rows.
    column: Option<bool>,
}

fn frame(host: &mut Host) -> egui::FullOutput {
    let Host {
        ctx,
        size,
        viewer,
        state,
        palette,
        rect,
        pointer,
        traces,
        off,
        shape,
        button,
        column,
    } = host;
    let pressed = (pointer.zip(button.take())).map(|(pos, pressed)| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    });
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, *size)),
        events: (pointer.iter())
            .map(|&p| egui::Event::PointerMoved(p))
            .chain(pressed)
            .collect(),
        ..RawInput::default()
    };
    ctx.run_ui(input, |ui| {
        let graph = match traces {
            Some(traces) => Graph::traces(viewer, state, palette, traces),
            None => Graph::new(viewer, state, palette, 1),
        };
        let graph = if *off {
            graph.overlays(Some(&[]))
        } else {
            graph
        };
        let graph = match shape {
            Some(shape) => graph.shaping(shape),
            None => graph,
        };
        let graph = match column {
            Some(true) => graph.overview(Overview::default()),
            Some(false) => graph.names_column(true),
            None => graph,
        };
        *rect = ui.add(graph.lanes(&[4, 5, 6, 7]).motion(false)).rect;
    })
}

/// Frames until the answer for the window has landed and the graph asks nothing more.
fn settle(host: &mut Host) {
    let mut quiet = 0;
    for _ in 0..20_000 {
        frame(host);
        if host.viewer.answer().is_some() && !host.viewer.busy() {
            quiet += 1;
            if quiet == 5 {
                return;
            }
        } else {
            quiet = 0;
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    panic!("no answer settled");
}

/// `capture` over 4 s to 6 s, its answer landed.
fn landed(capture: Capture) -> Host {
    let mut host = opened(capture);
    settle(&mut host);
    host
}

/// The same, nothing drawn yet.
fn opened(capture: Capture) -> Host {
    let ctx = egui::Context::default();
    let viewer = Viewer::open(&ctx, &capture.path(DIR)).unwrap();
    let mut state = ViewState::default();
    state.window = Window::At(4 * SECOND..6 * SECOND);
    Host {
        palette: Palette::from_visuals(&egui::Visuals::default()),
        ctx,
        size: vec2(2000.0, 900.0),
        viewer,
        state,
        rect: Rect::NOTHING,
        pointer: None,
        traces: None,
        off: false,
        shape: None,
        button: None,
        column: None,
    }
}

/// `capture` over 10 s to 11 s, its answer landed: of `Markers`'s 36,000, the 1,000 in that second.
fn crowded(capture: Capture) -> Host {
    let mut host = landed(capture);
    host.state.window = Window::At(10 * SECOND..11 * SECOND);
    settle(&mut host);
    host
}

/// `capture` whole, its answer landed: all of `Markers`'s 36,000 in the window, its lane's page
/// as full as room thinning leaves it.
fn crowded_whole(capture: Capture) -> Host {
    let mut host = landed(capture);
    host.state.window = Window::At(0..36 * SECOND);
    settle(&mut host);
    host
}

/// `capture` over 10 ms from 4 s, its answer landed: I's 1,000 samples there, half as many as the
/// graph's points across, drawn as a line through them.
fn sampled(capture: Capture) -> Host {
    let mut host = landed(capture);
    host.state.window = Window::At(4 * SECOND..4 * SECOND + SECOND / 100);
    settle(&mut host);
    host
}

/// `landed`'s, the pointer resting `(across, up)` of the graph's width from its left, and points
/// up from its foot: in the trace's row, or on a lane, the time axis 24 points and each lane 24.
fn pointed((capture, across, up): (Capture, f32, f32)) -> Host {
    let mut host = landed(capture);
    let r = host.rect;
    host.pointer = Some(Pos2::new(r.left() + across * r.width(), r.bottom() - up));
    for _ in 0..5 {
        frame(&mut host);
    }
    host
}

/// `pointed`'s, the pointer moved a point right in the frame counted.
fn moved(at: (Capture, f32, f32)) -> Host {
    let mut host = pointed(at);
    host.pointer = host.pointer.map(|p| p + vec2(1.0, 0.0));
    host
}

/// `landed`'s, then the whole 10 s shown with the file let go of: the answer's `around`, 2 s to
/// 8 s, drawn from it, and the rest of each row from its columns over the extent.
fn past_around(capture: Capture) -> Host {
    let mut host = landed(capture);
    host.viewer.release();
    host.state.window = Window::At(0..10 * SECOND);
    for _ in 0..5 {
        frame(&mut host);
    }
    host
}

/// I 0.25 s later and DIO1 0.1 s earlier; I and DIO2 each kept from 4.5 s to 5.5 s of its own.
fn shape() -> ShapeState {
    let mut shape = ShapeState::default();
    shape.set_offset(1, SECOND / 4);
    shape.set_offset(5, -SECOND / 10);
    for c in [1, 6] {
        shape.set_keep(c, Some(4 * SECOND + SECOND / 2..5 * SECOND + SECOND / 2));
    }
    shape
}

/// `landed`'s, shaped, its moved answer landed.
fn shaped(capture: Capture) -> Host {
    let mut host = landed(capture);
    host.shape = Some(shape());
    settle(&mut host);
    host
}

/// `landed`'s, its viewer let go of the file, then shaped: the answer held, read unmoved, draws
/// each moved row moved, and nothing is asked.
fn shifted(capture: Capture) -> Host {
    let mut host = landed(capture);
    host.viewer.release();
    host.shape = Some(shape());
    for _ in 0..5 {
        frame(&mut host);
    }
    host
}

/// `shaped`'s with I, DIO0 and DIO1 in one group and DIO2 and DIO3 in another, aligned 0.2 s later,
/// its moved answer landed.
fn grouped(capture: Capture) -> Host {
    let mut host = landed(capture);
    let mut shape = shape();
    shape.set_groups(vec![
        ("first".into(), vec![1, 4, 5]),
        ("second".into(), vec![6, 7]),
    ]);
    shape.set_align(1, SECOND / 5);
    host.shape = Some(shape);
    settle(&mut host);
    host
}

/// `grouped`'s on `capture`, the second group's grip pressed and dragged 10 points right, a point a
/// frame, and the pointer a point further for the frame counted. The grip is at the names
/// column's left, on the head band above DIO2's lane, the second above the time axis: 22 points
/// tall over lanes 24 points tall, as the axis is.
fn head_dragged(capture: Capture) -> Host {
    let mut host = grouped(capture);
    let r = host.rect;
    let at = Pos2::new(r.left() + 7.0, r.bottom() - 83.0);
    host.pointer = Some(at);
    frame(&mut host);
    host.button = Some(true);
    frame(&mut host);
    for x in 1..=10 {
        host.pointer = Some(at + vec2(x as f32, 0.0));
        frame(&mut host);
    }
    let aligned = host.shape.as_ref().map(|s| s.align(1));
    assert_ne!(aligned, Some(SECOND / 5), "the grip took the drag");
    host.pointer = Some(at + vec2(11.0, 0.0));
    host
}

/// `shaped`'s on `capture`, DIO1's grip pressed and dragged 10 points right, a point a frame, and
/// the pointer a point further for the frame counted. The grip is at the names column's left, and
/// DIO1's lane the third above the time axis, which is 24 points tall, as each lane is.
fn grip_dragged(capture: Capture) -> Host {
    let mut host = shaped(capture);
    let r = host.rect;
    let at = Pos2::new(r.left() + 7.0, r.bottom() - 84.0);
    host.pointer = Some(at);
    frame(&mut host);
    host.button = Some(true);
    frame(&mut host);
    for x in 1..=10 {
        host.pointer = Some(at + vec2(x as f32, 0.0));
        frame(&mut host);
    }
    let moved = host.shape.as_ref().map(|s| s.offset(5));
    assert_ne!(moved, Some(-SECOND / 10), "the grip took the drag");
    host.pointer = Some(at + vec2(11.0, 0.0));
    host
}

// The host is returned, so dropping it, and the viewer's thread with it, isn't counted.
#[library_benchmark]
#[bench::plain(args = (Capture::Verge,), setup = landed)]
#[bench::painted(args = (Capture::Painted,), setup = landed)]
#[bench::markers(args = (Capture::Markers,), setup = crowded)]
#[bench::markers_whole(args = (Capture::Markers,), setup = crowded_whole)]
#[bench::past_around(args = (Capture::Verge,), setup = past_around)]
#[bench::sampled(args = (Capture::Verge,), setup = sampled)]
#[bench::pointed_trace(args = ((Capture::Verge, 0.5, 400.0),), setup = pointed)]
#[bench::pointed_lane(args = ((Capture::Verge, 0.5, 108.0),), setup = pointed)]
#[bench::moved_trace(args = ((Capture::Verge, 0.5, 400.0),), setup = moved)]
#[bench::moved_lane(args = ((Capture::Verge, 0.5, 108.0),), setup = moved)]
#[bench::shaped(args = (Capture::Painted,), setup = shaped)]
#[bench::shifted(args = (Capture::Painted,), setup = shifted)]
#[bench::grip_dragged(args = (Capture::Verge,), setup = grip_dragged)]
#[bench::grouped(args = (Capture::Painted,), setup = grouped)]
#[bench::head_dragged(args = (Capture::Verge,), setup = head_dragged)]
fn graph_frame(mut host: Host) -> Host {
    black_box(frame(&mut host));
    host
}

/// V, I and P of `capture` over 4 s to 5 s, a second in which I's level holds, in 3,840 pixels at
/// two a point, their answer landed.
fn dense(capture: Capture) -> Host {
    let mut host = landed(capture);
    host.ctx.set_pixels_per_point(2.0);
    host.size = vec2(1920.0, 1080.0);
    host.traces = Some([0, 1, 8].map(TraceState::new).to_vec());
    host.state.window = Window::At(4 * SECOND..5 * SECOND);
    settle(&mut host);
    host
}

#[library_benchmark]
#[bench::plain(args = (Capture::Verge,), setup = dense)]
#[bench::painted(args = (Capture::Painted,), setup = dense)]
fn dense_frame(mut host: Host) -> Host {
    let out = frame(&mut host);
    black_box(host.ctx.tessellate(out.shapes, out.pixels_per_point));
    host
}

/// `landed`'s with its names in a column, `overview` or not, as its window moves a point a frame.
fn panned((capture, overview): (Capture, bool)) -> Host {
    let mut host = landed(capture);
    host.column = Some(overview);
    settle(&mut host);
    host.viewer.release();
    for k in 1..=6 {
        frame(&mut host);
        let by = k * SECOND / 1000;
        host.state.window = Window::At(4 * SECOND + by..6 * SECOND + by);
    }
    host
}

#[library_benchmark]
#[bench::rows(args = ((Capture::Verge, false),), setup = panned)]
#[bench::overview(args = ((Capture::Verge, true),), setup = panned)]
fn pan_frame(mut host: Host) -> Host {
    let out = frame(&mut host);
    black_box(host.ctx.tessellate(out.shapes, out.pixels_per_point));
    host
}

const SWD: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
inputs = { accesses = { analysis = "adi" } }
"#;

/// Reads of the window, and the read in the window's middle. Over 440 reads, SWD's rows count their
/// items at this layout and draw no boxes.
const WINDOW_READS: i64 = 380;
const MIDDLE_READ: i64 = 2000;
/// Ticks a read.
const READ: i64 = 48 * SWD_PERIOD;

/// What a host keeps for its graph with a decode, and where the pointer rests.
struct Decoded {
    host: Host,
    decode: Decode,
    state: DecodeState,
    shelf: ShelfState,
    /// Where the pointer moves at the next frame: it rests there after, as egui's tooltip waits.
    pointer: Option<Pos2>,
    painted: bool,
    /// The frames' clock, a 60th of a second a frame, so a tooltip's delay passes as it would.
    time: f64,
}

/// The decoded graph's frame, the pointer moved where it rests; with the plot's ends and top,
/// whether a box's hover text shows, and the window it drew.
fn decoded(d: &mut Decoded) -> (egui::FullOutput, (f32, f32, f32), bool, Option<Range<i64>>) {
    let Decoded {
        host,
        decode,
        state,
        shelf,
        pointer,
        painted,
        time,
    } = d;
    *time += 1.0 / 60.0;
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 600.0))),
        events: (pointer.take())
            .map(egui::Event::PointerMoved)
            .into_iter()
            .collect(),
        time: Some(*time),
        ..RawInput::default()
    };
    let mut drawn = (0.0, 0.0, 0.0);
    let mut window = None;
    let out = host.ctx.run_ui(input, |ui| {
        let graph = Graph::lanes_only(&host.viewer, &mut host.state, &host.palette)
            .lanes(&[0, 1])
            .decoded(decode, state)
            .shelf(shelf);
        let r = match painted {
            true => ui.add(graph),
            false => ui.add(graph.painted(&[])),
        };
        if let Some(s) = Graph::shown(&r) {
            drawn = (s.plot.start, s.plot.end, r.rect.top());
            window = Some(s.window);
        }
    });
    let hover = (out.shapes.iter()).any(|c| match &c.shape {
        egui::Shape::Text(t) => t.galley.text().contains(" for "),
        _ => false,
    });
    (out, drawn, hover, window)
}

/// Reads SWDIO as a UART would, whose frames break all the way.
const BROKEN: &str = r#"
[[decode]]
id = "broken"
decoder = "uart"
version = 1
inputs = { line = "SWDIO" }
settings = { baud = 1000000 }
"#;

/// The decoders shut and SWDIO read wrongly by one more, the list of its errors open where `errors`,
/// as the window moves a point a frame, or takes in a hundredth less where it zooms.
fn moving((errors, zooms): (bool, bool)) -> (Decoded, bool) {
    let mut d = swd_with(&(SWD.to_owned() + BROKEN), (true, false), false);
    if errors {
        d.shelf.open(Some(List::Errors));
    }
    // Until no more of them come.
    let (mut held, mut stood) = (0, 0);
    let listed = (0..20_000).any(|_| {
        decoded(&mut d);
        std::thread::sleep(Duration::from_millis(1));
        let now = d.shelf.marks().len();
        stood = if now == held { stood + 1 } else { 0 };
        held = now;
        stood >= 200 && (!errors || now >= 1_000)
    });
    assert!(listed, "the errors never came");
    for _ in 0..6 {
        moves(&mut d, zooms);
        decoded(&mut d);
    }
    (d, zooms)
}

fn moves(d: &mut Decoded, zooms: bool) {
    let Window::At(w) = &d.host.state.window else {
        panic!("it has a window");
    };
    let by = (w.end - w.start) / 200;
    d.host.state.window = Window::At(match zooms {
        true => w.start + by..w.end - by,
        false => w.start + by / 10..w.end + by / 10,
    });
}

#[library_benchmark]
#[bench::pan(args = ((false, false),), setup = moving)]
#[bench::zoom(args = ((false, true),), setup = moving)]
#[bench::pan_errors(args = ((true, false),), setup = moving)]
#[bench::zoom_errors(args = ((true, true),), setup = moving)]
fn moved_frame((mut d, zooms): (Decoded, bool)) -> Decoded {
    moves(&mut d, zooms);
    black_box(decoded(&mut d));
    d
}

/// The reads around the middle one, that one selected, its card open where `open`, once all that
/// says is read; and whether the frame measured steps.
fn selected((open, steps): (bool, bool)) -> (Decoded, bool) {
    let mut d = swd_with(SWD, (true, false), true);
    let clocked = 10 + (SWD_BEFORE + MIDDLE_READ * 48) * SWD_PERIOD + SWD_PERIOD / 2;
    let of = format!("swd/transfer/{clocked}");
    let found = (0..20_000).any(|_| {
        decoded(&mut d);
        std::thread::sleep(Duration::from_millis(1));
        (d.decode.select_citation(&mut d.state, &of))
            .expect("the middle read is an item")
            .is_some()
    });
    assert!(found, "the middle read was never decoded");
    if open {
        d.shelf.show_item();
    }
    rests(&mut d);
    (d, steps)
}

/// Frames until nothing more is read for the item selected.
fn rests(d: &mut Decoded) {
    let mut quiet = 0;
    let rested = (0..20_000).any(|_| {
        decoded(d);
        std::thread::sleep(Duration::from_millis(1));
        let idle = !d.host.viewer.busy() && !d.decode.busy();
        quiet = if idle { quiet + 1 } else { 0 };
        quiet >= 60
    });
    assert!(rested, "it is still read");
}

#[library_benchmark]
#[bench::pan(args = ((true, false),), setup = selected)]
#[bench::pan_shut(args = ((false, false),), setup = selected)]
#[bench::step(args = ((true, true),), setup = selected)]
fn card_frame((mut d, steps): (Decoded, bool)) -> Decoded {
    match steps {
        true => d.decode.step(&mut d.state, Step::Next),
        false => moves(&mut d, false),
    }
    black_box(decoded(&mut d));
    d
}

/// `selected`'s graph with cursors on the read's ends, B's line held; and the form of a note on it.
struct Dragged {
    d: Decoded,
    cursors: Cursors,
    form: Option<NoteForm>,
    /// Whether the strip lies over the axis, and what stands beside the flags in it.
    over: Option<Option<CursorTools>>,
    at: Pos2,
}

/// The graph's frame as a host with notes of its own draws it, with what it shows and its top.
fn dragged(host: &mut Dragged, events: Vec<egui::Event>) -> Option<(Shown, f32)> {
    let Dragged {
        d,
        cursors,
        form,
        over,
        ..
    } = host;
    d.time += 1.0 / 60.0;
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 600.0))),
        events,
        time: Some(d.time),
        ..RawInput::default()
    };
    let ctx = d.host.ctx.clone();
    let mut drawn = None;
    black_box(ctx.run_ui(input, |ui| {
        let written = form.as_ref().map(so_far);
        let room = d.shelf.room(ui.max_rect());
        let graph = Graph::lanes_only(&d.host.viewer, &mut d.host.state, &d.host.palette)
            .lanes(&[0, 1])
            .notes(escapement_tickwave_egui::Notes::Always)
            .cursors(cursors)
            .writing(written.as_ref())
            .height(room.above.height());
        let graph = match over {
            Some(Some(tools)) => graph.overview(Overview::default()).cursor_tools(*tools),
            Some(None) => graph.overview(Overview::default()),
            None => graph,
        };
        let graph = graph.decoded(&d.decode, &mut d.state).shelved();
        let above = egui::UiBuilder::new().max_rect(room.above);
        let r = ui.scope_builder(above, |ui| ui.add(graph)).inner;
        let Some(shown) = Graph::shown(&r) else {
            return;
        };
        if let (Some(form), [Some(a), b]) = (form.as_mut(), cursors.ticks()) {
            form.moved(Some((a, b)));
        }
        let writing = form.as_mut().map(|form| Writing {
            form,
            id: "annotation",
            figures: &[],
        });
        let notes = Notes {
            may_write: Some(Ok(())),
            ..Notes::default()
        };
        black_box(
            Shelf::new(&d.host.palette, &mut d.shelf, &d.host.viewer, &shown, r.id)
                .decoded(&d.decode, &mut d.state)
                .notes(notes)
                .measures(true)
                .writing(writing)
                .show(ui, room),
        );
        drawn = Some((shown, r.rect.top()));
    }));
    drawn
}

fn so_far(form: &NoteForm) -> WrittenNote {
    let note = form.note();
    WrittenNote {
        annotation: note.start.map(|start| Annotation {
            id: String::new(),
            source: None,
            target: None,
            start,
            end: note.end,
            channels: note.channels,
            label: Some("Read".into()),
            kind: None,
            text: None,
            paint: None,
            measure: None,
            values: None,
        }),
        instead: Vec::new(),
        changes: None,
        role: None,
    }
}

fn dragging(writes: bool) -> Dragged {
    dragged_by(writes, None)
}

/// `dragging` with no card, and the strip; with `tools`, what stands beside the flags too.
fn dragging_flags(tools: bool) -> Dragged {
    let given = tools.then(|| {
        let mut given = CursorTools::default();
        (given.measure, given.pairs) = (Some(false), Some(false));
        given.save = Some(Ok(()));
        given
    });
    dragged_by(false, Some(given))
}

/// `dragging_flags` with what stands beside them, and the list A to B under it. Every other frame
/// takes in what was read since the last: the one counted, where `takes`.
fn dragging_list(takes: bool) -> Dragged {
    let mut host = dragging_flags(true);
    host.d.shelf.open(Some(List::Cursors));
    for _ in 0..8 + usize::from(!takes) {
        drags(&mut host);
        // Long enough for the figures to be read under Callgrind.
        std::thread::sleep(Duration::from_millis(200));
    }
    host
}

fn dragged_by(writes: bool, over: Option<Option<CursorTools>>) -> Dragged {
    let (d, _) = selected((over.is_none(), false));
    let item = (d.decode.selected(&d.state)).expect("the middle read is selected");
    let end = item.end.expect("it ends");
    let form = writes.then(|| {
        let channels = d.host.viewer.recording(|r| r.channels().to_vec());
        let note = Written {
            start: Some(item.start),
            end: Some(end),
            channels: vec!["SWCLK".into(), "SWDIO".into()],
            ..Written::default()
        };
        NoteForm::new(note, None, &channels)
    });
    let mut cursors = Cursors::default();
    cursors.place_a_at(item.start);
    cursors.place_b_at(end);
    let mut host = Dragged {
        d,
        cursors,
        form,
        over,
        at: Pos2::ZERO,
    };
    let (shown, top) = (0..10)
        .filter_map(|_| dragged(&mut host, vec![]))
        .last()
        .unwrap();
    let (plot, window) = (shown.plot, shown.window);
    let along = (end - window.start) as f32 / (window.end - window.start) as f32;
    let first = shown.rows[0].1.at.center();
    host.at = Pos2::new(plot.start + along * (plot.end - plot.start), top + first);
    let at = host.at;
    dragged(&mut host, vec![egui::Event::PointerMoved(at)]);
    dragged(&mut host, vec![press(at)]);
    for _ in 0..10 {
        drags(&mut host);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_ne!(host.cursors.ticks()[1], Some(end), "B was never held");
    let shows = host.form.as_ref().map(|form| form.note().end);
    assert!(shows.is_none_or(|end| end == host.cursors.ticks()[1]));
    host
}

fn press(pos: Pos2) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    }
}

fn drags(host: &mut Dragged) {
    host.at.x += 1.0;
    let to = egui::Event::PointerMoved(host.at);
    dragged(host, vec![to]);
}

#[library_benchmark]
#[bench::card(args = (false,), setup = dragging)]
#[bench::form(args = (true,), setup = dragging)]
#[bench::flags(args = (false,), setup = dragging_flags)]
#[bench::tools(args = (true,), setup = dragging_flags)]
#[bench::list(args = (false,), setup = dragging_list)]
#[bench::list_takes(args = (true,), setup = dragging_list)]
fn dragged_frame(mut host: Dragged) -> Dragged {
    drags(&mut host);
    host
}

/// The bench crate's layout, V, I and P in one row and DIO0 to DIO3 in lanes, with the strip and
/// what can be done from A to B, and B's line held; or with no traces a lane alone.
struct Listed {
    host: Host,
    shelf: ShelfState,
    cursors: Cursors,
    time: f64,
    at: Pos2,
}

fn listed(l: &mut Listed, events: Vec<egui::Event>) -> (egui::FullOutput, Option<Shown>) {
    let (host, shelf, cursors) = (&mut l.host, &mut l.shelf, &mut l.cursors);
    l.time += 1.0 / 60.0;
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, host.size)),
        events,
        time: Some(l.time),
        ..RawInput::default()
    };
    let mut shown = None;
    let out = host.ctx.clone().run_ui(input, |ui| {
        let room = shelf.room(ui.max_rect());
        let mut tools = CursorTools::default();
        tools.measure = Some(shelf.opened() == Some(&List::Cursors));
        let (viewer, state, palette) = (&host.viewer, &mut host.state, &host.palette);
        let graph = match &mut host.traces {
            Some(traces) => Graph::traces(viewer, state, palette, traces).lanes(&[4, 5, 6, 7]),
            None => Graph::lanes_only(viewer, state, palette).lanes(&[0]),
        };
        let graph = graph
            .cursors(cursors)
            .overview(Overview::default())
            .cursor_tools(tools)
            .height(room.above.height());
        let above = egui::UiBuilder::new().max_rect(room.above);
        let r = ui.scope_builder(above, |ui| ui.add(graph)).inner;
        shown = Graph::shown(&r);
        if let Some(shown) = &shown {
            let shelf = Shelf::new(&host.palette, shelf, &host.viewer, shown, r.id);
            black_box(shelf.show(ui, room));
        }
    });
    (out, shown)
}

/// What the rows of the list say in a frame of `l`. Its head has the length of A to B, which every
/// frame of a drag changes.
fn says(l: &Listed, out: &egui::FullOutput) -> Vec<String> {
    let all = Rect::from_min_size(Pos2::ZERO, l.host.size);
    let head = l.shelf.room(all).above.bottom() + 40.0;
    let says = out.shapes.iter().filter_map(|c| match &c.shape {
        egui::Shape::Text(t) if t.pos.y > head => Some(t.galley.text().to_owned()),
        _ => None,
    });
    says.collect()
}

/// B dragged with the list shut, or open where `takes` says whether the counted frame is one that
/// takes in the figures read since the last: every other one is.
fn listing(takes: Option<bool>) -> Listed {
    let mut host = landed(Capture::Verge);
    host.traces = Some([0, 1, 8].map(TraceState::new).to_vec());
    host.size = vec2(1920.0, 900.0);
    let mut cursors = Cursors::default();
    cursors.place_a_at(4 * SECOND + SECOND / 2);
    cursors.place_b_at(5 * SECOND);
    let mut l = Listed {
        host,
        shelf: ShelfState::default(),
        cursors,
        time: 0.0,
        at: Pos2::ZERO,
    };
    listed(&mut l, vec![]);
    l.shelf.open(takes.map(|_| List::Cursors));
    let mut quiet = 0;
    let rested = (0..20_000).any(|_| {
        listed(&mut l, vec![]);
        std::thread::sleep(Duration::from_millis(1));
        let waits = l.shelf.waits();
        let read = waits.is_none_or(|(waits, rows)| waits == 0 && rows == 7);
        let idle = read && !l.host.viewer.busy();
        quiet = if idle { quiet + 1 } else { 0 };
        quiet >= 60
    });
    assert!(rested, "the list is still read");
    let shown = listed(&mut l, vec![]).1.expect("the graph");
    let row = shown.rows[0].1.at.center();
    l.at = Pos2::new(f32::midpoint(shown.plot.start, shown.plot.end), row);
    let at = l.at;
    listed(&mut l, vec![egui::Event::PointerMoved(at)]);
    listed(&mut l, vec![press(at)]);
    let mut was = vec![];
    let ready = (0..40).any(|n| {
        // The first is far enough to be a drag.
        l.at.x += if n == 0 { 10.0 } else { 1.0 };
        let to = egui::Event::PointerMoved(l.at);
        let out = listed(&mut l, vec![to]).0;
        // Long enough for the figures to be read under Callgrind.
        std::thread::sleep(Duration::from_millis(200));
        let now = says(&l, &out);
        let took = now != was;
        was = now;
        n >= 4 && takes.is_none_or(|takes| took != takes)
    });
    assert!(ready, "no frame takes in figures, or every one");
    assert_ne!(l.cursors.ticks()[1], Some(5 * SECOND), "B was never held");
    l
}

#[library_benchmark]
#[bench::shut(args = (None,), setup = listing)]
#[bench::draws(args = (Some(false),), setup = listing)]
#[bench::takes(args = (Some(true),), setup = listing)]
fn listed_frame(mut l: Listed) -> Listed {
    l.at.x += 1.0;
    let to = egui::Event::PointerMoved(l.at);
    black_box(listed(&mut l, vec![to]));
    l
}

/// The time between two wires open on half a million periods, all read. A limit over them is in
/// hand where `limits`.
fn paired(limits: bool) -> Listed {
    let mut host = opened(Capture::Irregular);
    host.size = vec2(1920.0, 900.0);
    host.state.window = Window::At(0..1 << 20);
    let mut l = Listed {
        host,
        shelf: ShelfState::default(),
        cursors: Cursors::default(),
        time: 0.0,
        at: Pos2::ZERO,
    };
    listed(&mut l, vec![]);
    l.shelf.open(Some(List::Pairs));
    let (mut was, mut quiet) = (vec![], 0);
    let rested = (0..60_000).any(|_| {
        let out = listed(&mut l, vec![]).0;
        std::thread::sleep(Duration::from_millis(1));
        let now = says(&l, &out);
        let read = now.iter().any(|says| says.contains("499,999"));
        let idle = read && now == was && !l.host.viewer.busy();
        was = now;
        quiet = if idle { quiet + 1 } else { 0 };
        quiet >= 60
    });
    assert!(rested, "the pairs are still read: {was:?}");
    if !limits {
        return l;
    }
    l.host.ctx.enable_accesskit();
    let out = listed(&mut l, vec![]).0;
    let nodes = out
        .platform_output
        .accesskit_update
        .expect("its tree")
        .nodes;
    let field = nodes.iter().find(|(_, node)| node.label() == Some("Limit"));
    let field = field
        .and_then(|(_, node)| node.bounds())
        .expect("the limit's field");
    l.host.ctx.disable_accesskit();
    l.at = Pos2::new(
        f64::midpoint(field.x0, field.x1) as f32,
        f64::midpoint(field.y0, field.y1) as f32,
    );
    let at = l.at;
    listed(&mut l, vec![egui::Event::PointerMoved(at)]);
    listed(&mut l, vec![press(at)]);
    l.at.x -= 400.0;
    for _ in 0..40 {
        l.at.x -= 1.0;
        let to = egui::Event::PointerMoved(l.at);
        let out = listed(&mut l, vec![to]).0;
        was = says(&l, &out);
        std::thread::sleep(Duration::from_millis(5));
    }
    let over = was.iter().any(|says| says.contains(" over "));
    assert!(over, "no limit in hand: {was:?}");
    l
}

#[library_benchmark]
#[bench::rests(args = (false,), setup = paired)]
#[bench::limits(args = (true,), setup = paired)]
fn paired_frame(mut l: Listed) -> Listed {
    l.at.x -= 1.0;
    let to = egui::Event::PointerMoved(l.at);
    black_box(listed(&mut l, vec![to]));
    l
}

fn finished(d: &Decode) -> bool {
    matches!(d.progress(), Progress::Running(r) if r.iter().all(|x| x.finished.is_some()))
}

/// swd-long's decode, its pass finished, its window the reads around the middle one, its decoders
/// open, painted where `painted`; the pointer on that read's box where `pointed`.
fn decoded_landed(how: (bool, bool)) -> Decoded {
    swd_long(how, true)
}

/// `decoded_landed`, painted, its decoders shut.
fn shut(_: ()) -> Decoded {
    swd_long((true, false), false)
}

fn swd_long(how: (bool, bool), open: bool) -> Decoded {
    swd_with(SWD, how, open)
}

fn swd_with(recipe: &str, (painted, pointed): (bool, bool), open: bool) -> Decoded {
    let ctx = egui::Context::default();
    let path = Capture::SwdLong.path(DIR);
    let viewer = Viewer::open(&ctx, &path).unwrap();
    let start = 10 + (SWD_BEFORE + MIDDLE_READ * 48) * SWD_PERIOD - WINDOW_READS / 2 * READ;
    let mut state = ViewState::default();
    state.window = Window::At(start..start + WINDOW_READS * READ);
    let opener = move || {
        let file = std::fs::File::open(&path)?;
        Ok(Arc::new(Recording::open(
            Arc::new(file),
            Cache::new(64 << 20),
        )?))
    };
    let recipe = Recipe::parse(recipe).unwrap();
    let mut opened = DecodeState::default();
    let ids = recipe.analyses.iter().map(|a| a.id.clone());
    opened.open(Some(ids.filter(|_| open).collect()));
    let decode = Decode::start(&ctx, DecodeOptions::default(), registry(), recipe, opener);
    let mut d = Decoded {
        host: Host {
            palette: Palette::from_visuals(&egui::Visuals::dark()),
            ctx,
            size: vec2(1920.0, 600.0),
            viewer,
            state,
            rect: Rect::NOTHING,
            pointer: None,
            traces: None,
            off: false,
            shape: None,
            button: None,
            column: None,
        },
        decode,
        state: opened,
        shelf: ShelfState::default(),
        pointer: None,
        painted,
        time: 0.0,
    };
    let mut quiet = 0;
    let mut drawn = (0.0, 0.0, 0.0);
    for _ in 0..200_000 {
        drawn = decoded(&mut d).1;
        let idle = d.host.viewer.answer().is_some() && !d.host.viewer.busy();
        if idle && finished(&d.decode) {
            quiet += 1;
            if quiet == 5 {
                break;
            }
        } else {
            quiet = 0;
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert!(quiet == 5, "the decode never settled");
    if pointed {
        // The middle read's box: its middle, in the first row down that holds it.
        let (left, right, top) = drawn;
        let w = start..start + WINDOW_READS * READ;
        let middle = 10 + (SWD_BEFORE + MIDDLE_READ * 48) * SWD_PERIOD + READ / 2;
        let per = (w.end - w.start) as f32 / (right - left);
        let x = left + (middle - w.start) as f32 / per;
        // A second of frames at rest: the box's hover text shows once egui's tooltip delay passes.
        let on = (0..40).find(|&row| {
            d.pointer = Some(Pos2::new(x, top + (row as f32 + 0.5) * ROW));
            (0..60).map(|_| decoded(&mut d).2).last().unwrap()
        });
        assert!(on.is_some(), "the pointer rests on no box");
    }
    d
}

// The host is returned, so dropping it, and the decode's and viewer's threads with it, isn't
// counted.
#[library_benchmark]
#[bench::crowded(args = ((true, false),), setup = decoded_landed)]
#[bench::pointed(args = ((true, true),), setup = decoded_landed)]
#[bench::unpainted(args = ((false, false),), setup = decoded_landed)]
#[bench::shut(args = ((),), setup = shut)]
fn decoded_frame(mut d: Decoded) -> Decoded {
    black_box(decoded(&mut d));
    d
}

/// `decoded_landed((true, false))` with SWD's driver roles each in a colour of the host's.
fn coloured(_: ()) -> Decoded {
    let mut d = decoded_landed((true, false));
    for (role, c) in [
        ("probe", egui::Color32::from_rgb(220, 120, 40)),
        ("target", egui::Color32::from_rgb(40, 160, 220)),
        ("neither", egui::Color32::from_rgb(150, 150, 150)),
    ] {
        let h = escapement_tickwave_view::roles::Host {
            colour: Some(c),
            ..Default::default()
        };
        d.host.palette.roles.insert(role.to_owned(), h);
    }
    for _ in 0..3 {
        decoded(&mut d);
    }
    d
}

/// `coloured` zoomed to `reads` reads around the middle one. The pass has finished, and the
/// window lies inside the one `decoded_landed` drew, whose chain holds it final: so it is drawn
/// final once the graph shows it and the viewer has its lanes' answer.
fn zoomed(reads: i64) -> Decoded {
    let mut d = coloured(());
    let start = 10 + (SWD_BEFORE + MIDDLE_READ * 48) * SWD_PERIOD - reads / 2 * READ;
    let window = start..start + reads * READ;
    d.host.state.window = Window::At(window.clone());
    let landed = (0..200_000).any(|_| {
        let shown = decoded(&mut d).3;
        let idle = d.host.viewer.answer().is_some() && !d.host.viewer.busy();
        if idle && finished(&d.decode) && shown.as_ref() == Some(&window) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
        false
    });
    assert!(landed, "the zoomed window never landed");
    d
}

#[library_benchmark]
#[bench::coloured(args = ((),), setup = coloured)]
#[bench::zoomed_40(args = (40,), setup = zoomed)]
fn decoded_roles(mut d: Decoded) -> Decoded {
    black_box(decoded(&mut d));
    d
}

/// `landed`'s, with AccessKit on.
fn accessible(capture: Capture) -> Host {
    let mut host = landed(capture);
    host.ctx.enable_accesskit();
    for _ in 0..5 {
        frame(&mut host);
    }
    host
}

/// The three traces over the four lanes, their answer landed, and the pointer resting on I's
/// scale, in the names column halfway down the traces.
fn scaled(capture: Capture) -> Host {
    let mut host = landed(capture);
    host.traces = Some([0, 1, 8].map(TraceState::new).to_vec());
    settle(&mut host);
    let r = host.rect;
    host.pointer = Some(Pos2::new(
        r.left() + 20.0,
        r.top() + (r.height() - 120.0) / 2.0,
    ));
    for _ in 0..5 {
        frame(&mut host);
    }
    host
}

/// `scaled`'s on `capture`, its overlays off where `off`, the pointer `across` the graph's width:
/// at 0, on the scale in the names column, as `scaled` rests it.
fn overlaid((capture, off, across): (Capture, bool, f32)) -> Host {
    let mut host = landed(capture);
    host.off = off;
    host.traces = Some([0, 1, 8].map(TraceState::new).to_vec());
    settle(&mut host);
    let r = host.rect;
    let x = if across > 0.0 {
        r.left() + across * r.width()
    } else {
        r.left() + 20.0
    };
    host.pointer = Some(Pos2::new(x, r.top() + (r.height() - 120.0) / 2.0));
    for _ in 0..5 {
        frame(&mut host);
    }
    host
}

#[library_benchmark]
#[bench::accesskit(args = (Capture::Verge,), setup = accessible)]
#[bench::scales(args = (Capture::Verge,), setup = scaled)]
#[bench::overlaid(args = ((Capture::Overlaid, false, 0.0),), setup = overlaid)]
#[bench::overlaid_off(args = ((Capture::Overlaid, true, 0.0),), setup = overlaid)]
#[bench::overlaid_read(args = ((Capture::Overlaid, false, 0.5),), setup = overlaid)]
#[bench::overlaid_off_read(args = ((Capture::Overlaid, true, 0.5),), setup = overlaid)]
fn rows_frame(mut host: Host) -> Host {
    black_box(frame(&mut host));
    host
}

/// A graph's host showing the persistence view of `Persist`'s table, and what the view last drew.
struct Tabled {
    ctx: egui::Context,
    viewer: Viewer,
    state: ViewState,
    palette: Palette,
    folded: Option<Folded>,
    held: Arc<Held>,
    /// Where the pointer rests, if it does, and where the last frame drew the plot and the graph.
    pointer: Option<Pos2>,
    plot: Range<f32>,
    rect: Rect,
}

/// The reads a viewer's bytes serve before they wait for the bench to end, and the reads served.
#[derive(Default)]
struct Held {
    serve: Mutex<Option<u64>>,
    turn: Condvar,
    reads: AtomicU64,
}

/// The `Persist` capture, its reads held once `Held::serve` runs out.
struct HeldBytes {
    bytes: Arc<[u8]>,
    held: Arc<Held>,
}

impl Bytes for HeldBytes {
    fn size(&self) -> std::io::Result<u64> {
        self.bytes.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        let mut serve = self.held.serve.lock().unwrap();
        while *serve == Some(0) {
            serve = self.held.turn.wait(serve).unwrap();
        }
        if let Some(n) = serve.as_mut() {
            *n -= 1;
        }
        drop(serve);
        self.held.reads.fetch_add(1, Ordering::Relaxed);
        self.bytes.read_at(offset, buf)
    }
}

const TABLE: &str = "[[persistence]]\nid = \"eye\"\nanchor = \"D0:rise\"\n\
                     around = \"-10ns..40ns\"\ntraces = [{ channel = \"D0\" }, { channel = \"A\" }]\n";

fn table_frame_of(host: &mut Tabled) -> egui::FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(2000.0, 900.0))),
        events: (host.pointer.iter())
            .map(|&p| egui::Event::PointerMoved(p))
            .collect(),
        ..RawInput::default()
    };
    let Tabled {
        ctx,
        viewer,
        state,
        palette,
        folded,
        plot,
        rect,
        ..
    } = host;
    ctx.run_ui(input, |ui| {
        let graph = Graph::new(viewer, state, palette, 1)
            .lanes(&[0])
            .motion(false)
            .persistence(Some("eye"));
        let response = ui.add(graph);
        let shown = Graph::shown(&response);
        *rect = response.rect;
        if let Some(s) = &shown {
            *plot = s.plot.clone();
        }
        *folded = shown.and_then(|s| s.persistence);
    })
}

/// A host of `Persist` with `TABLE`, its reads held after `serve`, no data kept between them.
fn tabled(serve: Option<u64>) -> Tabled {
    let bytes: Arc<[u8]> = std::fs::read(Capture::Persist.path(DIR)).unwrap().into();
    let id = Footer::parse_file(&bytes).unwrap().header.content_id;
    let sidecar =
        format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n{TABLE}");
    let held = Arc::new(Held {
        serve: Mutex::new(serve),
        ..Held::default()
    });
    let open = {
        let held = Arc::clone(&held);
        move || {
            Ok(Arc::new(HeldBytes {
                bytes: Arc::clone(&bytes),
                held: Arc::clone(&held),
            }) as Arc<dyn Bytes>)
        }
    };
    let ctx = egui::Context::default();
    let mut options = ViewerOptions::default();
    options.cache_bytes = 0;
    let viewer = Viewer::open_bytes(&ctx, open, options, Some((&sidecar, &[]))).unwrap();
    Tabled {
        palette: Palette::from_visuals(&egui::Visuals::default()),
        ctx,
        viewer,
        state: ViewState::default(),
        folded: None,
        held,
        pointer: None,
        plot: 0.0..0.0,
        rect: Rect::NOTHING,
    }
}

/// Frames until `done` holds of what the view drew and the viewer is idle, five frames over.
fn table_settle(host: &mut Tabled, done: impl Fn(&Folded) -> bool) {
    let mut quiet = 0;
    for _ in 0..200_000 {
        let mut out = table_frame_of(host);
        out.textures_delta.clear();
        if host.folded.as_ref().is_some_and(&done) {
            quiet += 1;
            if quiet == 5 {
                return;
            }
        } else {
            quiet = 0;
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    panic!("the view never settled: {:?}", host.folded);
}

/// The fold complete.
fn persisted(_: ()) -> Tabled {
    let mut host = tabled(None);
    table_settle(&mut host, |f| f.complete);
    host
}

/// The fold standing part way: the reads a complete fold makes counted first, then held at 60 %
/// of them. Its slice waits on the read past them, so what it folded before stands still.
fn folding(_: ()) -> Tabled {
    let all = persisted(()).held.reads.load(Ordering::Relaxed);
    let mut host = tabled(Some(all * 6 / 10));
    let folded = |h: &Tabled| {
        let f = h.folded.as_ref().and_then(|f| f.anchors.first());
        f.map_or(0, |a| a.folded)
    };
    let (mut last, mut still) = (0, 0);
    for _ in 0..200_000 {
        let mut out = table_frame_of(&mut host);
        out.textures_delta.clear();
        let held = *host.held.serve.lock().unwrap() == Some(0);
        let now = folded(&host);
        still = if held && now > 0 && now == last {
            still + 1
        } else {
            0
        };
        last = now;
        if still == 20 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(still, 20, "the fold never stood still: {:?}", host.folded);
    assert!(!host.folded.as_ref().unwrap().complete);
    host
}

/// The fold complete, the pointer resting on D0's high rail, 70 % of the way across the plot,
/// after the anchor: 10 points down, the rows' 6 and the row's inset 4. Every rise passed there.
fn reading(_: ()) -> Tabled {
    let mut host = persisted(());
    let x = host.plot.start + 0.7 * (host.plot.end - host.plot.start);
    host.pointer = Some(Pos2::new(x, host.rect.top() + 10.5));
    table_settle(&mut host, |f| f.complete && !f.reading.is_empty());
    host
}

fn let_go(host: Tabled) {
    *host.held.serve.lock().unwrap() = None;
    host.held.turn.notify_all();
}

#[library_benchmark]
#[bench::persistence(args = ((),), setup = persisted, teardown = let_go)]
#[bench::folding(args = ((),), setup = folding, teardown = let_go)]
#[bench::persistence_read(args = ((),), setup = reading, teardown = let_go)]
fn table_frame(mut host: Tabled) -> Tabled {
    black_box(table_frame_of(&mut host));
    host
}

/// swd-long's SWD decode, and a table around its transfers: from a microsecond before each to the
/// end of the read it starts.
const REFOLD: &str = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
                      inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
const REFOLD_TABLE: &str = "[[persistence]]\nid = \"t\"\nanchor = \"swd/transfer\"\n\
                            around = \"-1us..13us\"\ntraces = [{ channel = \"SWCLK\" }]\n";

/// A decoded graph's host showing table "t" of `REFOLD_TABLE`, the key it presses next frame, and
/// what the view last drew.
struct Refold {
    ctx: egui::Context,
    viewer: Viewer,
    state: ViewState,
    palette: Palette,
    decode: Decode,
    decoded: DecodeState,
    press: Option<egui::Key>,
    folded: Option<Folded>,
    time: f64,
}

fn refold_frame(r: &mut Refold) {
    r.time += 1.0 / 60.0;
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 600.0))),
        time: Some(r.time),
        ..RawInput::default()
    };
    let Refold {
        ctx,
        viewer,
        state,
        palette,
        decode,
        decoded,
        press,
        folded,
        ..
    } = r;
    let key = press.take();
    let _ = ctx.run_ui(input, |ui| {
        let graph = Graph::lanes_only(viewer, state, palette)
            .lanes(&[0, 1])
            .motion(false)
            .persistence(Some("t"))
            .press(key)
            .decoded(decode, decoded);
        let response = ui.add(graph);
        *folded = Graph::shown(&response).and_then(|s| s.persistence);
    });
}

/// Frames until the view's fold is complete over a window other than `from`, five frames over.
fn refold_settle(r: &mut Refold, from: Option<Range<i64>>) {
    let mut quiet = 0;
    for _ in 0..200_000 {
        refold_frame(r);
        let f = r.folded.as_ref();
        if f.is_some_and(|f| f.complete && Some(&f.window) != from.as_ref()) {
            quiet += 1;
            if quiet == 5 {
                return;
            }
        } else {
            quiet = 0;
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    panic!("the fold never completed: {:?}", r.folded);
}

/// swd-long decoded by `REFOLD`, the fold of table "t" complete; and whether the bench zooms.
fn refolding(zoom: bool) -> (Refold, bool) {
    let ctx = egui::Context::default();
    let path = Capture::SwdLong.path(DIR);
    let bytes: Arc<[u8]> = std::fs::read(&path).unwrap().into();
    let id = Footer::parse_file(&bytes).unwrap().header.content_id;
    let sidecar = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n{REFOLD}\n{REFOLD_TABLE}"
    );
    let open_view = move || Ok(Arc::new(Arc::clone(&bytes)) as Arc<dyn Bytes>);
    let viewer = Viewer::open_bytes(
        &ctx,
        open_view,
        ViewerOptions::default(),
        Some((&sidecar, &[])),
    )
    .unwrap();
    let open = move || {
        let file = std::fs::File::open(&path)?;
        Ok(Arc::new(Recording::open(
            Arc::new(file),
            Cache::new(64 << 20),
        )?))
    };
    let recipe = Recipe::parse(REFOLD).unwrap();
    let decode = Decode::start(&ctx, DecodeOptions::default(), registry(), recipe, open);
    let mut r = Refold {
        palette: Palette::from_visuals(&egui::Visuals::dark()),
        ctx,
        viewer,
        state: ViewState::default(),
        decode,
        decoded: DecodeState::default(),
        press: None,
        folded: None,
        time: 0.0,
    };
    refold_settle(&mut r, None);
    assert!(r.folded.as_ref().unwrap().anchors[0].folded > 4000);
    (r, zoom)
}

#[library_benchmark(
    config = LibraryBenchmarkConfig::default().tool(Callgrind::with_args([
        "--toggle-collect=*viewer::fold::fold_job",
        "--toggle-collect=<escapement_tickwave_present::decoding::Running>::next_read*",
        "--toggle-collect=*decoding::reads::Read>::read",
        "--toggle-collect=*decoding::Running>::take_read",
        "--toggle-collect=*decoding::Running>::after_step",
        "--toggle-collect=*decoding::persist::Feed>::feed",
    ]))
)]
#[bench::still(args = (false,), setup = refolding)]
#[bench::zoomed(args = (true,), setup = refolding)]
fn table_refold((mut r, zoom): (Refold, bool)) -> Refold {
    match zoom {
        true => {
            let from = r.folded.as_ref().map(|f| f.window.clone());
            r.press = Some(egui::Key::ArrowUp);
            refold_settle(&mut r, from);
        }
        false => (0..5).for_each(|_| refold_frame(&mut r)),
    }
    r
}

library_benchmark_group!(
    name = egui_graph,
    benchmarks = [
        graph_frame,
        dense_frame,
        pan_frame,
        moved_frame,
        card_frame,
        dragged_frame,
        listed_frame,
        paired_frame,
        decoded_frame,
        decoded_roles,
        rows_frame,
        table_frame,
        table_refold
    ]
);

main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = egui_graph
);
