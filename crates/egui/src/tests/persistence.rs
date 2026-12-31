//! A graph showing a persistence view (`Graph::persistence`) of `OVERLAID`, whose EN rises at
//! 10 ms and falls at 25 ms: what the rows draw before a table comes and after it goes, the
//! graph's height, the fold's image and when it draws, the grid's pixel limit, and the key's words.

use std::time::{Duration, Instant};

use egui::epaint::{ClippedShape, Shape};
use egui_kittest::Harness;
use escapement_tickwave_view::persistence::{NO_DECODE, SHAPED};

use super::{EN, Host, OVERLAID, drawn, harness_sized, viewer};
use crate::{Folded, TraceState, ViewState, Viewer, ViewerOptions};

/// The tables of `OVERLAID`, in a sidecar of version 1.3: EN's own edges; the three rails on one
/// scale; the load's current and power each on its own; EN and V3 together; and two that fold
/// nothing, one over a span EN doesn't rise in and one on a kind no annotation has.
pub const TABLES: &str = "[[persistence]]\nid = \"en\"\nanchor = \"EN:edge\"\n\
     around = \"-2ms..4ms\"\ntraces = [{ channel = \"EN\" }]\n\n\
     [[persistence]]\nid = \"rails\"\nlabel = \"Rails\"\nanchor = \"EN:edge\"\n\
     around = \"-2ms..4ms\"\nscale = \"shared\"\n\
     traces = [{ channel = \"V5\" }, { channel = \"V3\" }, { channel = \"V1\" }]\n\n\
     [[persistence]]\nid = \"load\"\nanchor = \"EN:rise\"\naround = \"-1ms..3ms\"\n\
     scale = \"own\"\ntraces = [{ channel = \"I\", series = \"verge\" }, { channel = \"P\" }]\n\n\
     [[persistence]]\nid = \"mixed\"\nanchor = \"EN:rise\"\naround = \"-1ms..3ms\"\n\
     traces = [{ channel = \"EN\" }, { channel = \"V3\" }]\n\n\
     [[persistence]]\nid = \"spanned\"\nanchor = \"EN:rise\"\naround = \"-1ms..3ms\"\n\
     span = \"30ms..35ms\"\ntraces = [{ channel = \"EN\" }]\n\n\
     [[persistence]]\nid = \"kinds\"\nanchor = \"#nothing\"\naround = \"-1ms..3ms\"\n\
     traces = [{ channel = \"EN\" }]\n";

/// The sidecar holding `TABLES`, then `more`.
pub fn sidecar(more: &str) -> String {
    let id = escapement_tickwave_format::decode::Footer::parse_file(OVERLAID)
        .unwrap()
        .header
        .content_id;
    format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n{TABLES}\n{more}")
}

/// A harness `size` points at `ppp` device pixels a point showing `OVERLAID`'s V3 and EN, with
/// `TABLES`, its answer landed.
pub fn tabled(size: egui::Vec2, ppp: f32) -> Harness<'static, Host> {
    tabled_with(size, ppp, "")
}

/// `tabled`, with `more` after `TABLES` in the sidecar.
pub fn tabled_with(size: egui::Vec2, ppp: f32, more: &str) -> Harness<'static, Host> {
    let mut h = harness_sized(ViewState::default(), size, ppp, false);
    let bytes: std::sync::Arc<[u8]> = std::sync::Arc::from(OVERLAID);
    let open = move || Ok(std::sync::Arc::new(std::sync::Arc::clone(&bytes)) as _);
    let sidecar = sidecar(more);
    let options = ViewerOptions::default();
    let v = Viewer::open_bytes(&h.ctx, open, options, Some((&sidecar, &[]))).unwrap();
    let host = h.state_mut();
    host.viewer = Some(v);
    (host.trace, host.flags, host.include_zero) = (None, vec![], false);
    (host.lanes, host.traces) = (vec![EN], vec![TraceState::new(1)]);
    super::wait(&mut h);
    h
}

/// Steps until the host's table's fold is complete, or ends otherwise: refused, failed, or with
/// nothing to fold.
pub fn folded(h: &mut Harness<'_, Host>) -> Folded {
    until(h, |f| {
        f.complete || (f.anchors.iter()).any(|a| a.total.is_none() && !a.key.starts_with("share"))
    })
}

/// Steps until what the host's table's view drew holds to `done`, the viewer idle, and a frame
/// more.
pub fn until(h: &mut Harness<'_, Host>, done: impl Fn(&Folded) -> bool) -> Folded {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        h.step();
        let table = h.state().persistence;
        let f = drawn(h)
            .persistence
            .filter(|f| Some(f.id.as_str()) == table);
        if f.as_ref().is_some_and(&done) && viewer(h).idle() {
            h.step();
            return drawn(h).persistence.expect("a persistence view");
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("never: {:?}", drawn(h).persistence);
}

/// Steps until the viewer has answered what the graph asks and a frame more has drawn it.
pub fn settled(h: &mut Harness<'_, Host>) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        h.step();
        if !viewer(h).busy() {
            h.step();
            if !viewer(h).busy() {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the viewer never settled");
}

/// The ids of the textures the last frame's shapes draw with, the font's aside.
pub fn textures(h: &Harness<'_, Host>) -> Vec<egui::TextureId> {
    pictures(h)
}

/// `textures`, of any host's.
pub fn pictures<H>(h: &Harness<'_, H>) -> Vec<egui::TextureId> {
    let mut out = vec![];
    for ClippedShape { shape, .. } in &h.output().shapes {
        if let Shape::Mesh(mesh) = shape
            && mesh.texture_id != egui::TextureId::default()
        {
            out.push(mesh.texture_id);
        }
    }
    out
}

/// The last frame's shapes, the graph's state and what it said it drew, as text.
fn frame(h: &Harness<'_, Host>) -> (String, String, String) {
    let host = h.state();
    (
        format!("{:?}", h.output().shapes),
        format!("{:?} {:?} {:?}", host.state, host.traces, host.rect),
        format!("{:?}", drawn(h)),
    )
}

/// The rows draw the same frame before a table comes and after it goes: the same shapes, the
/// same state, and the same `Shown`. Meanwhile the graph keeps the rows' rect.
#[test]
fn the_rows_draw_as_before_once_a_table_goes() {
    let mut h = tabled(egui::vec2(900.0, 360.0), 1.0);
    settled(&mut h);
    let before = frame(&h);
    let rect = h.state().rect;
    for table in ["rails", "en"] {
        h.state_mut().persistence = Some(table);
        let f = folded(&mut h);
        assert!(f.complete, "{f:?}");
        assert_eq!(h.state().rect, rect, "the graph keeps its rect for {table}");
        let shown = drawn(&h);
        assert_eq!(shown.window, 0..40_000, "the rows' window");
    }
    h.state_mut().persistence = None;
    settled(&mut h);
    assert_eq!(frame(&h), before);
    let folding = viewer(&h).folding();
    assert!(
        folding.table.is_none() && folding.image.is_none(),
        "the fold dropped"
    );
}

/// While a table shows, a wheel, a drag, a click and the keys in the plot leave the host's state
/// as it was: the window, the traces' values, the cursors and the shape, nor does the graph say
/// it changed anything. With the table gone the rows draw as before it came.
#[test]
fn a_tables_gestures_leave_the_hosts_state_alone() {
    let mut h = tabled(egui::vec2(900.0, 360.0), 1.0);
    let host = h.state_mut();
    (host.cursors, host.shape) = (
        Some(crate::Cursors::default()),
        Some(crate::ShapeState::default()),
    );
    settled(&mut h);
    let state = |h: &Harness<'_, Host>| {
        let host = h.state();
        format!(
            "{:?} {:?} {:?} {:?}",
            host.state,
            host.traces,
            host.cursors.as_ref().map(|c| c.ticks()),
            host.shape
        )
    };
    let (before, held) = (frame(&h), state(&h));
    h.state_mut().changed = false;
    h.state_mut().persistence = Some("rails");
    folded(&mut h);
    let rect = h.state().rect;
    let at = rect.center();
    super::wheel(&mut h, at, egui::vec2(0.0, 120.0), egui::Modifiers::COMMAND);
    super::wheel(&mut h, at, egui::vec2(80.0, 0.0), egui::Modifiers::NONE);
    super::drag(&mut h, at, egui::vec2(120.0, 10.0), 6);
    super::button(&mut h, at, true);
    super::button(&mut h, at, false);
    for key in [
        egui::Key::ArrowLeft,
        egui::Key::ArrowRight,
        egui::Key::Home,
        egui::Key::Minus,
    ] {
        h.key_press(key);
        h.step();
    }
    assert_eq!(state(&h), held);
    assert!(!h.state().changed);
    h.event(egui::Event::PointerGone);
    h.state_mut().persistence = None;
    settled(&mut h);
    assert_eq!(frame(&h), before);
}

/// A graph of EN's lane alone takes the least height the lane needs; a table needing more grows
/// it, and `least_height` says so; with the table gone it takes the lane's height again.
#[test]
fn a_table_needing_more_than_the_rows_take_grows_the_graph() {
    let mut h = tabled(egui::vec2(900.0, 600.0), 1.0);
    h.state_mut().traces = vec![];
    h.step();
    h.step();
    let rows = h.state().rect.height();
    h.state_mut().persistence = Some("load");
    folded(&mut h);
    let grown = h.state().rect.height();
    assert!(grown > rows, "{grown} over {rows}");
    assert_eq!(h.state().least, grown);
    h.state_mut().persistence = None;
    h.step();
    h.step();
    assert_eq!(h.state().rect.height(), rows);
}

/// EN's two edges folded around each: around the rise EN is low before and high after, around the
/// fall high before and low after. So each rail holds one of the two occurrences either side of
/// the edge, shaded at the floor, 1 of 2: 255 / 3 = 85; the edge's column holds both, every
/// pixel row of it at 255; and the rows between the rails are empty elsewhere.
#[test]
fn a_digital_tables_image_holds_its_occurrences_shades() {
    let mut h = tabled(egui::vec2(900.0, 360.0), 1.0);
    h.state_mut().persistence = Some("en");
    folded(&mut h);
    let image = viewer(&h).folding().image.expect("an image");
    let (w, rows) = (
        image.grid.columns as usize,
        image.grid.rows[0].height as usize,
    );
    let alpha = &image.alphas[0];
    let at = |x: usize, y: usize| alpha[y * w + x];
    assert_eq!((at(0, 0), at(0, rows - 1), at(0, rows / 2)), (85, 85, 0));
    assert_eq!((at(w - 1, 0), at(w - 1, rows - 1)), (85, 85));
    let edges: Vec<usize> = (0..w).filter(|&x| at(x, rows / 2) == 255).collect();
    assert_eq!(edges.len(), 1, "{edges:?}");
    // The edge at the anchor: a third of the way along -2 ms to 4 ms.
    let third = (w as f64 / 3.0).floor() as usize;
    assert!(edges[0].abs_diff(third) <= 1, "{edges:?} for {third}");
    assert_eq!(
        textures(&h),
        image
            .textures
            .iter()
            .flatten()
            .map(|t| t.id())
            .collect::<Vec<_>>()
    );
}

/// The rails folded on one scale: V5 solid, first in its row, and V3 and V1 after it, so dashed.
/// Each pixel V5's counts pass through shades as its count of the 2 occurrences. V3's and V1's do
/// too, except in the columns their dash leaves out, where pixels the occurrences passed through
/// stay clear. There are such pixels: the dash the frame asked reaches the image.
#[test]
fn an_analog_tables_image_holds_its_counts_but_where_dashed() {
    use escapement_tickwave_view::persistence::shade;
    let mut h = tabled(egui::vec2(900.0, 360.0), 1.0);
    h.state_mut().persistence = Some("rails");
    let f = folded(&mut h);
    assert_eq!(f.anchors[0].folded, 2);
    let image = viewer(&h).folding().image.expect("an image");
    let (w, row) = (image.grid.columns, &image.grid.rows[0]);
    let (mut solid, mut dashed, mut left_out) = (0, 0, 0);
    for y in row.top..row.top + row.height {
        for x in 0..w {
            let ask = viewer(&h).fold_at(x, &[y]);
            let at = viewer(&h)
                .folded_at(ask)
                .expect("counts at once once folded");
            for (k, count) in at.counts {
                let alpha = image.alphas[k][((y - row.top) * w + x) as usize];
                match (k, count) {
                    (_, 0) => assert_eq!(alpha, 0, "trace {k} at ({x}, {y})"),
                    (0, n) => {
                        assert_eq!(alpha, shade(n, 2), "V5 at ({x}, {y})");
                        solid += 1;
                    }
                    (_, _) if alpha == 0 => left_out += usize::from(k == 1),
                    (_, n) => {
                        assert_eq!(alpha, shade(n, 2), "trace {k} at ({x}, {y})");
                        dashed += usize::from(k == 1);
                    }
                }
            }
        }
    }
    assert!(solid > 0 && dashed > 0, "{solid} {dashed}");
    assert!(
        left_out > 0,
        "V3's dash leaves out no pixel its counts pass through"
    );
}

/// Read moved, the fold refuses in the web's words and the graph draws no image; folding again
/// once nothing is moved, it draws it again. A fold that stops on a fault draws none either.
#[test]
fn no_image_draws_under_a_refusal_or_a_fault() {
    let mut h = tabled(egui::vec2(900.0, 360.0), 1.0);
    h.state_mut().persistence = Some("en");
    folded(&mut h);
    assert_eq!(textures(&h).len(), 1);
    viewer(&h).shape(vec![(EN, 5)]);
    let f = until(&mut h, |f| f.anchors[0].total.is_none());
    assert_eq!(f.anchors[0].key, SHAPED.english());
    assert_eq!(f.anchors[0].total, None);
    assert!(textures(&h).is_empty(), "no texture under the refusal");
    viewer(&h).shape(vec![]);
    let f = until(&mut h, |f| f.anchors[0].total.is_some());
    assert!(f.complete);
    assert_eq!(textures(&h).len(), 1);

    viewer(&h).panic_fold_slices();
    h.state_mut().persistence = Some("rails");
    let f = folded(&mut h);
    assert_eq!(f.anchors[0].key, "the fold stopped on a fault");
    assert!(textures(&h).is_empty(), "no texture after a fault");
}

/// The key's words in each of a fold's states.
#[test]
fn the_key_says_where_each_fold_stands() {
    use crate::viewer::FoldState;
    let state = |folded: u64, total: Option<u64>, complete: bool| FoldState {
        folded: vec![folded],
        total: vec![total],
        complete,
        ..FoldState::default()
    };
    let words = |refused: Option<&str>, s: &FoldState, spanned: bool| {
        crate::graph::line_words(refused, s, None, 0, spanned)
    };
    assert_eq!(
        words(None, &state(2, Some(2), true), false),
        "share of 2 occurrences"
    );
    assert_eq!(
        words(None, &state(1, Some(4), false), false),
        "share of 1 so far, of 4"
    );
    assert_eq!(
        words(None, &state(1_234, None, false), false),
        "share of 1,234 so far"
    );
    assert_eq!(
        words(None, &state(0, Some(0), true), true),
        "no occurrence in its span"
    );
    assert_eq!(
        words(None, &state(0, Some(0), true), false),
        "no occurrence in the recording"
    );
    let mut waiting = state(0, None, false);
    waiting.waiting = Some("reading the annotations".into());
    assert_eq!(words(None, &waiting, false), "reading the annotations");
    assert_eq!(
        words(Some(SHAPED.english()), &state(3, Some(3), true), false),
        SHAPED.english()
    );
    let mut fault = state(3, None, false);
    fault.error = Some("the fold stopped on a fault".into());
    assert_eq!(words(None, &fault, false), "the fold stopped on a fault");
    // The decode's walk failed: the fold went on with what it had, and the key says why, as the
    // web's does.
    let mut failed = state(3, Some(3), true);
    failed.failed = Some("a chain it walked was decoded again".into());
    let said = "the decode failed: a chain it walked was decoded again";
    assert_eq!(words(None, &failed, false), said);
    assert_eq!(
        words(Some(SHAPED.english()), &failed, false),
        SHAPED.english()
    );
    assert_eq!(
        crate::graph::line_words(None, &state(0, None, true), Some("EN"), 0, false),
        "no occurrence: EN is unavailable to this version"
    );

    // And as drawn, for tables that fold nothing and ones that can't fold.
    let mut h = tabled(egui::vec2(900.0, 360.0), 1.0);
    for (table, said) in [
        ("spanned", "no occurrence in its span"),
        ("kinds", "no occurrence in the recording"),
        (
            "nothing",
            "the sidecar has no [[persistence]] table \"nothing\"",
        ),
    ] {
        h.state_mut().persistence = Some(table);
        let f = folded(&mut h);
        assert_eq!(
            f.anchors.first().map(|a| a.key.as_str()).unwrap_or(""),
            said,
            "{table}"
        );
    }
    let decoded = "[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
                   inputs = { SWCLK = \"EN\", SWDIO = \"EN\" }\n\n\
                   [[persistence]]\nid = \"decoded\"\nanchor = \"wire/transfer\"\n\
                   around = \"-1ms..3ms\"\ntraces = [{ channel = \"EN\" }]\n";
    let mut h = tabled_with(egui::vec2(900.0, 360.0), 1.0, decoded);
    h.state_mut().persistence = Some("decoded");
    let f = folded(&mut h);
    assert_eq!(f.anchors[0].key, NO_DECODE.english());
    assert!(textures(&h).is_empty());
}

/// A grid takes the device's pixel ratio where a texture holds it, the largest ratio under the
/// most a texture's side holds where it doesn't, and is refused in words where a texture can't
/// hold it even at 1.
#[test]
fn a_grid_past_a_textures_side_takes_a_lower_ratio_or_is_refused() {
    let mut h = tabled(egui::vec2(1400.0, 360.0), 2.0);
    // Past the 2,048 a side egui's input says by default, as a GPU's 8,192 or 16,384 would be.
    h.input_mut().max_texture_side = Some(8192);
    h.state_mut().persistence = Some("en");
    folded(&mut h);
    let plot = drawn(&h).plot;
    let width = f64::from(plot.end - plot.start);
    let columns = || viewer(&h).folding().image.map(|i| i.grid.columns);
    assert_eq!(columns(), Some((width * 2.0).round() as u32));
    // Under twice the plot's width: the ratio that gives the side's columns.
    let side = (width * 1.5) as usize;
    h.input_mut().max_texture_side = Some(side);
    h.step();
    folded(&mut h);
    assert_eq!(
        viewer(&h).folding().image.map(|i| i.grid.columns),
        Some(side as u32)
    );
    // Under the plot's width, at least the 1,024 egui's font atlas needs: refused, and no image.
    let side = (width * 0.85) as usize;
    assert!(side >= 1024, "{side}");
    h.input_mut().max_texture_side = Some(side);
    // The frame that refuses still holds the last grid's image, which it doesn't draw.
    h.step();
    assert!(
        textures(&h).is_empty(),
        "the last grid's image drawn under the refusal"
    );
    h.step();
    let f = drawn(&h).persistence.expect("a persistence view");
    let said = format!("its grid, {} by", width.round());
    assert!(f.anchors[0].key.starts_with(&said), "{f:?}");
    assert!(
        f.anchors[0]
            .key
            .ends_with(&format!("is past the {side} a side a texture holds")),
        "{f:?}"
    );
    assert!(textures(&h).is_empty());
}

/// The key's counts are tabular: every digit is as wide as every other in the figures' font they
/// take, in the test palette's fonts and in the faces'.
#[test]
fn the_keys_digits_are_all_as_wide() {
    let h = tabled(egui::vec2(900.0, 360.0), 1.0);
    let widths = |ctx: &egui::Context, font: &egui::FontId| -> Vec<f32> {
        ('0'..='9')
            .map(|d| ctx.fonts_mut(|f| f.glyph_width(font, d)))
            .collect()
    };
    let font = h.state().palette.figures.clone();
    let w = widths(&h.ctx, &font);
    assert!(w.iter().all(|&x| x == w[0]), "{w:?}");
    #[cfg(feature = "face")]
    {
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        let p = crate::Palette::from(&escapement_tickwave_desktop::tokens::DAY);
        let w = widths(&ctx, &p.figures);
        assert!(w.iter().all(|&x| x == w[0]), "{w:?}");
    }
}

/// A key line's counts, grouped or not, take the figures' font, and its words and a comma after a
/// count the labels'.
#[test]
fn the_keys_counts_take_the_figures_font() {
    let mut p = super::palette();
    p.figures = egui::FontId::proportional(13.0);
    let job = p.counted("share of 1,234 so far, of 4, 5", p.ink_2);
    let runs: Vec<(&str, bool)> = (job.sections.iter())
        .map(|s| {
            (
                &job.text[s.byte_range.start.0..s.byte_range.end.0],
                s.format.font_id == p.figures,
            )
        })
        .collect();
    let expected = [
        ("share of ", false),
        ("1,234", true),
        (" so far, of ", false),
        ("4", true),
        (", ", false),
        ("5", true),
    ];
    assert_eq!(runs, expected);
}

/// Under scales of their own ("load"), each trace's marks follow its swatch, in its colour, as
/// the timeline's overlaid rows draw theirs: a line ending before each mark, across its text's
/// middle; under one shared scale ("rails"), the marks stand alone.
#[test]
fn own_scale_marks_follow_their_traces_swatch() {
    let lines = |h: &Harness<'_, Host>| -> Vec<(egui::Pos2, egui::Pos2, egui::Color32)> {
        (super::shapes(h).into_iter())
            .filter_map(|c| match c.shape {
                Shape::Path(p) if p.points.len() == 2 && p.points[0].y == p.points[1].y => {
                    match p.stroke.color {
                        egui::epaint::ColorMode::Solid(c) => Some((p.points[0], p.points[1], c)),
                        _ => None,
                    }
                }
                _ => None,
            })
            .collect()
    };
    let before = |h: &Harness<'_, Host>, mark: &egui::Rect| {
        (lines(h).into_iter())
            .filter(|(a, b, _)| {
                (mark.top()..mark.bottom()).contains(&a.y)
                    && b.x <= mark.left()
                    && b.x >= mark.left() - 40.0
                    && a.x > h.state().rect.left() + 7.0
            })
            .map(|(_, _, colour)| colour)
            .collect::<Vec<_>>()
    };
    let marks_of = |h: &Harness<'_, Host>, units: &[&str]| {
        (super::texts(h).into_iter())
            .filter(|(t, _)| units.iter().any(|u| t.ends_with(u)))
            .collect::<Vec<_>>()
    };
    let mut h = tabled(egui::vec2(900.0, 360.0), 1.0);
    h.state_mut().persistence = Some("load");
    folded(&mut h);
    let marks = marks_of(&h, &["\u{a0}mA", "\u{a0}mW"]);
    assert_eq!(marks.len(), 4, "{marks:?}");
    let mut inks = Vec::new();
    for (text, rect) in &marks {
        let swatch = before(&h, rect);
        assert!(!swatch.is_empty(), "no swatch before {text}");
        assert!(
            swatch.windows(2).all(|w| w[0] == w[1]),
            "{text}: {swatch:?}"
        );
        inks.push((text.ends_with("mA"), swatch[0]));
    }
    let ink = |current: bool| {
        (inks.iter())
            .filter(move |(c, _)| *c == current)
            .map(|(_, i)| *i)
    };
    assert!(ink(true).all(|i| Some(i) == ink(true).next()));
    assert!(ink(false).all(|i| Some(i) == ink(false).next()));
    assert_ne!(
        ink(true).next(),
        ink(false).next(),
        "each trace's own colour"
    );

    h.state_mut().persistence = Some("rails");
    folded(&mut h);
    let marks = marks_of(&h, &["\u{a0}V"]);
    assert_eq!(marks.len(), 2, "{marks:?}");
    for (text, rect) in &marks {
        assert!(before(&h, rect).is_empty(), "a swatch before {text}");
    }
}

/// The anchor's rule runs down the view's rows in the palette's `rule`, at the anchor's tick:
/// "en" puts it a third of the way across its window of −2 ms to 4 ms.
#[test]
fn the_anchor_rule_draws_in_the_rule_colour() {
    let mut h = tabled(egui::vec2(900.0, 360.0), 1.0);
    h.state_mut().persistence = Some("en");
    folded(&mut h);
    let rule = super::palette().rule;
    let plot = drawn(&h).plot;
    let rules: Vec<f32> = (super::shapes(&h).into_iter())
        .filter_map(|c| match c.shape {
            Shape::LineSegment { points, stroke }
                if stroke.color == rule && points[0].x == points[1].x =>
            {
                Some(points[0].x)
            }
            _ => None,
        })
        .collect();
    assert_eq!(rules.len(), 1, "{rules:?}");
    let third = plot.start + (plot.end - plot.start) / 3.0;
    assert!((rules[0] - third).abs() <= 1.0, "{rules:?} against {third}");
}

/// The key in the names column draws each trace's swatch at least one whole period of its dash
/// long, as the web's does (`overlay::swatch_length`), and puts its name after it: V3's dash of 16
/// and 8 line widths, at a line weight of 1, takes 24 points, past `KEY_SWATCH`'s 18, which V5's
/// solid line takes.
#[test]
fn the_keys_swatch_shows_a_whole_period_of_its_dash() {
    let table = "[[persistence]]\nid = \"dashed\"\nanchor = \"EN:edge\"\naround = \"-2ms..4ms\"\n\
                 scale = \"shared\"\n\
                 traces = [{ channel = \"V5\" }, { channel = \"V3\", dash = [16, 8] }]\n";
    let mut h = tabled_with(egui::vec2(900.0, 360.0), 1.0, table);
    h.state_mut().persistence = Some("dashed");
    folded(&mut h);
    let left = |name: &str| {
        (super::texts(&h).into_iter())
            .find(|(t, _)| t == name)
            .map(|(_, r)| r.left())
            .unwrap_or_else(|| panic!("no {name}"))
    };
    // From the names column's left, 14: the swatch, then a gap of 4.
    assert_eq!(
        (left("V5"), left("V3")),
        (14.0 + 18.0 + 4.0, 14.0 + 24.0 + 4.0)
    );
}

/// A trace on a channel this version can't read takes no row. web/fixtures/unavailable.tickwave's
/// table "d" traces D, V and I, and V can't be read: D's row and an analog row of I alone, named
/// "I", where V's would make it "V / I"; the key still says V is unavailable.
#[test]
fn a_trace_this_version_cant_read_takes_no_row() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let file = std::fs::read(dir.join("../../web/fixtures/unavailable.tickwave")).unwrap();
    let sidecar = std::fs::read_to_string(
        dir.join("../render/tests/sidecars/unavailable-persistence.annotations.toml"),
    )
    .unwrap();
    let mut h = harness_sized(ViewState::default(), egui::vec2(900.0, 360.0), 1.0, false);
    let bytes: std::sync::Arc<[u8]> = std::sync::Arc::from(file);
    let open = move || Ok(std::sync::Arc::new(std::sync::Arc::clone(&bytes)) as _);
    let options = ViewerOptions::default();
    let v = Viewer::open_bytes(&h.ctx, open, options, Some((&sidecar, &[]))).unwrap();
    let host = h.state_mut();
    host.viewer = Some(v);
    (host.trace, host.flags, host.include_zero) = (None, vec![], false);
    host.persistence = Some("d");
    folded(&mut h);
    let texts: Vec<String> = (h.output().shapes.iter())
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    let has = |t: &str| texts.iter().any(|s| s == t);
    assert!(has("D") && has("I"), "{texts:?}");
    assert!(!has("V / I") && !has("V"), "{texts:?}");
    assert!(has("V unavailable to this version"), "{texts:?}");
    let image = viewer(&h).folding().image.expect("an image");
    assert_eq!(image.grid.rows.len(), 2);
}
