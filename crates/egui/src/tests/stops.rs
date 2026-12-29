//! A decoder that broke a rule and was stopped, as the view shows it: the track shaded from there
//! on, with a tip that says why, and the same on its form's line and in the List.

use std::time::{Duration, Instant};

use super::record::{View, opening_with, stepped, texts_of_view, view_through};
use super::{more, open_form, palette};
use crate::decode::{Decode, DecodeOptions, Phase};
use egui::{Pos2, Rect, Shape, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use escapement_tickwave_decode::recipe::{Entry, Recipe, Registry};
use escapement_tickwave_decode::{
    Bound, Cut, Definition, Factory, KindDecl, KindId, Out, Refusal, Schema, Stop, Tick, Wire,
    WireDecoder,
};
use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::Bytes;
use std::ops::Range;
use std::sync::Arc;

/// A beat 40 ticks long every 100, and at 60,000 one that ends before its start.
struct Beats;

impl WireDecoder for Beats {
    /// The next beat.
    type State = Tick;
    type Frame<'a> = Tick;

    fn definition() -> Definition {
        Definition::new("beats", 1, Schema::new(vec![KindDecl::new("beat")]))
            .with_versions(1, 1)
            .with_ports(["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, from: Option<Tick>) -> Tick {
        from.unwrap_or(0)
    }

    fn begin(&self, next: &mut Tick, at: Tick, _: &mut Out<'_>) {
        *next = (at.max(*next) as u64).next_multiple_of(100) as Tick;
    }

    fn read(&self, &next: &Tick, wire: &mut Wire<'_>) -> Result<Tick, Stop> {
        wire.level_at(0, next).map(|_| next)
    }

    fn take(&self, next: &mut Tick, t: Tick, out: &mut Out<'_>) {
        *next += 100;
        let end = if t == 60_000 { t - 1 } else { t + 40 };
        out.item(KindId(0), t).close(end);
    }

    fn cut(&self, _: &mut Tick, _: Cut, _: &mut Out<'_>) {}
}

/// Where the frame that breaks the rule begins, and its reason.
const STOP: Tick = 59_901;
const WHEN: &str = "Beats stopped at 59.901\u{a0}ms";
const WHY: &str = "an end before its start (b/beat/60000)";

/// A view of `Beats` over a line that changes every 10 ticks for 200,000, a tick a microsecond, at
/// `window`, `width` points wide, once the pass is over and the window drawn.
fn view(window: Range<i64>, width: f32) -> Harness<'static, View> {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let line = DeclaredChannel::new("line".into(), DeclaredKind::digital(false));
    let source = SourceHeader::new(SourceFormat::Other("t".into()), timebase);
    let d = Declaration::new(timebase, vec![line], vec![source]).with_overview_shift(6);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    let mut file = w.take_output();
    for t in (1..200_000).step_by(10) {
        w.edge(0, t).unwrap();
    }
    file.extend(w.take_output());
    file.extend(
        &w.finish(200_000, &[200_000], Finish::default())
            .unwrap()
            .tail,
    );

    let bytes: Arc<dyn Bytes> = Arc::new(Arc::<[u8]>::from(file));
    let opener = opening_with(Arc::clone(&bytes), None);
    let start = |ctx: &egui::Context| {
        let registry = Registry {
            decoders: vec![Entry::new("Beats", Factory::frames::<Beats>())],
            presets: vec![],
        };
        let recipe = "[[decode]]\nid = \"b\"\ndecoder = \"beats\"\nversion = 1\n\
                      inputs = { line = \"line\" }\n";
        let recipe = Recipe::parse(recipe).unwrap();
        Decode::start(ctx, DecodeOptions::default(), registry, recipe, opener)
    };
    let mut h = view_through(start, bytes, None, &["line"], window.clone(), width);
    stepped(&mut h, "the pass over and the window drawn", |v| {
        let g = v.decode.lock();
        let Phase::Running(r) = &g.phase else {
            return false;
        };
        let chain = |c: &crate::decode::Chain| !c.provisional && c.axis.contains(&window.start);
        r.reached(0).over() && r.chains[0].drawn.as_ref().is_some_and(chain)
    });
    h
}

/// The x of axis tick `t` over `window` in the plot of `h`.
fn x_of(h: &Harness<'_, View>, window: &Range<i64>, t: i64) -> f32 {
    let plot = h.state().plot.unwrap();
    let across = (t - window.start) as f32 / (window.end - window.start) as f32;
    plot.left() + across * plot.width()
}

/// The shapes painted in the decoder's row: the rects in the lost shade, and how many of a hatch's
/// lines.
fn shades(h: &Harness<'_, View>) -> (Vec<Rect>, usize) {
    let p = palette();
    let lost = p.attention_fill.gamma_multiply(p.shade);
    let drawn = super::flat(&h.output().shapes);
    let shapes = || drawn.iter().map(|s| &s.shape);
    let rects = shapes().filter_map(|s| match s {
        Shape::Rect(r) if r.fill == lost => Some(r.rect),
        _ => None,
    });
    let slanted = shapes().filter(|s| match s {
        Shape::LineSegment { points: [a, b], .. } => a.x != b.x && a.y != b.y,
        _ => false,
    });
    (rects.collect(), slanted.count())
}

fn hover(h: &mut Harness<'_, View>, at: Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(60);
}

fn says(h: &Harness<'_, View>, words: &str) -> bool {
    texts_of_view(h).iter().any(|(t, _)| t == words)
}

#[test]
fn a_track_is_shaded_from_where_its_decoder_stopped_and_a_tip_says_why() {
    let window = 59_000..61_000;
    let mut h = view(window.clone(), 1400.0);
    let (lost, hatched) = shades(&h);
    // The decoder's row and its bits, with the wire's between them.
    let [past, bits] = lost[..] else {
        panic!("{lost:?}");
    };
    assert_eq!(past.x_range(), bits.x_range());
    let (stop, right) = (x_of(&h, &window, STOP), h.state().plot.unwrap().right());
    assert!(
        (past.left() - stop).abs() < 1.0,
        "{past:?}, not from {stop}"
    );
    assert!(
        (past.right() - right).abs() < 1.0,
        "{past:?}, not to {right}"
    );
    assert_eq!(hatched, 0, "nothing is still to come");

    let tip = format!("{WHEN}\n{WHY}");
    let y = past.top() + 6.0;
    hover(&mut h, pos2(stop + 200.0, y));
    assert!(says(&h, &tip));
    // Before it, between two beats: decoded, with nothing there.
    let between = pos2(x_of(&h, &window, 59_270), y);
    hover(&mut h, between);
    assert!(!says(&h, &tip));

    // Up to the stop, a window is as any other.
    let (lost, hatched) = shades(&view(20_000..22_000, 1400.0));
    assert_eq!((lost.len(), hatched), (0, 0));
}

#[test]
fn the_list_and_the_line_above_the_plot_say_where_a_decoder_stopped() {
    let mut h = view(100_000..102_000, 1400.0);
    let line = h.state().decode.record_line().unwrap();
    assert_eq!((&*line.said, line.worker), (WHEN, format!("{WHEN}: {WHY}")));

    let list = crate::shelf::List::Decoder("b".to_owned());
    h.state_mut().shelf.open(Some(list));
    let (t, line) = (Instant::now(), format!("{WHEN}: {WHY}"));
    while !says(&h, &line) {
        assert!(t.elapsed() < Duration::from_secs(20), "the list says so");
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!says(&h, "It found nothing."));
}

/// On a phone's width, where the whole of it takes two lines: a line that grew as the decoder
/// stopped would move the form under it.
#[test]
fn a_forms_line_says_where_a_decoder_stopped_on_one_line() {
    let mut h = view(100_000..102_000, 320.0);
    open_form(&mut h, "Beats");
    more(&mut h);
    let said = format!("stopped at 59.901\u{a0}ms, 600 items: {WHY}");
    let line = h.get_by_label(&said);
    let one = h.get_by_label("beats decoder, version 1").rect().height();
    let line = line.rect().height();
    assert!(line < 1.5 * one, "{line} against a line's {one}");
}
