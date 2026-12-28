//! `Decode::again` and `take_over`: a decode of a recording that has grown takes the place of the
//! one drawn once it has caught up.

use super::*;
use escapement_tickwave_decode::Id as ItemId;
use std::sync::Mutex;

const LINE: &str = r#"
[[decode]]
id = "uart"
decoder = "uart"
version = 1
inputs = { line = "TX" }
"#;

/// What is sent by the time the recording is opened, and by the time it has grown, its last bytes
/// past where it ended; and where it ends, both times.
const SENT: (&str, i64) = ("tick", 2_500_000);
const GROWN: (&str, i64) = ("tickwave follows what is sent.", 3_000_000);

/// A recording that grows: the bytes the opener opens, which a test changes.
type Growing = Arc<Mutex<Vec<u8>>>;

/// The recording as it is opened, drawn, `LINE` decoded beside it to its end.
fn showing() -> (Harness<'static, Configuring>, Growing, tempfile::TempDir) {
    showing_to(SENT.1)
}

/// `showing`, of a recording that ends at `end`.
fn showing_to(end: i64) -> (Harness<'static, Configuring>, Growing, tempfile::TempDir) {
    let (mut h, dir) = uart_sending(SENT.0, end);
    let growing: Growing = Arc::new(Mutex::new(uart_lines(SENT.0, end)));
    let now = Arc::clone(&growing);
    let open = move || {
        let bytes = Arc::new(now.lock().unwrap().clone());
        Ok(Arc::new(Recording::open(bytes, Cache::new(1 << 20))?))
    };
    let (ctx, recipe) = (h.ctx.clone(), Recipe::parse(LINE).unwrap());
    let options = DecodeOptions::default();
    h.state_mut().decode = Arc::new(Decode::start(&ctx, options, registry(), recipe, open));
    stepped(&mut h, "decoded", |d| finished(d) && !d.busy());
    h.run_steps(2);
    (h, growing, dir)
}

/// The bytes decoded over the longer recording, in order.
fn sent(d: &Decode) -> Vec<ItemId> {
    let g = d.lock();
    let Phase::Running(r) = &g.phase else {
        panic!("running")
    };
    let named = |id: &ItemId| r.lanes[0].schema.kind(id.kind).map(|d| &*d.name);
    let source = r.source(0, &(0..GROWN.1));
    let mut all: Vec<ItemId> = source.items.keys().copied().collect();
    all.retain(|id| named(id) == Some("byte"));
    all.sort_by_key(|id| id.anchor);
    all
}

fn take_over(h: &mut Harness<'_, Configuring>, later: Decode) -> bool {
    let v = h.state_mut();
    let drawn = Arc::get_mut(&mut v.decode).expect("the one decode");
    drawn.take_over(later, &mut v.decoded)
}

/// The decode drawn stays as it was while the one of the longer recording decodes, and what is
/// selected stays selected once that one takes its place.
#[test]
fn a_decode_made_again_takes_the_place_of_the_one_drawn() {
    let (mut h, growing, _dir) = showing();
    let first = sent(&h.state().decode);
    assert_eq!(first.len(), 4, "{first:?}");
    h.state_mut().decoded.panel.selected = Some((0, first[2]));
    h.run_steps(2);
    *growing.lock().unwrap() = uart_lines(GROWN.0, GROWN.1);
    let later = h.state().decode.again();
    stepped(&mut h, "the later one decoded", |d| {
        assert_eq!(sent(d), first, "drawn meanwhile");
        finished(&later) && !later.busy()
    });
    // It has decoded the window the graph asked this one for, though no graph draws it.
    let window = h.state().decode.shown();
    assert_eq!((later.shown(), window.is_some()), (window, true));
    assert!(take_over(&mut h, later));
    h.run_steps(3);
    let all = sent(&h.state().decode);
    assert_eq!((all.len(), &all[..4]), (GROWN.0.len(), &first[..]));
    let selected = h.state().decoded.panel.selected;
    assert_eq!(selected, Some((0, first[2])), "selected still");
}

/// Where what is selected isn't there in the later one, nothing is, and the panel says so.
#[test]
fn a_selection_a_decode_made_again_lacks_is_let_go() {
    let (mut h, growing, _dir) = showing();
    let last = *sent(&h.state().decode).last().unwrap();
    h.state_mut().decoded.panel.selected = Some((0, last));
    h.run_steps(2);
    *growing.lock().unwrap() = uart_lines("t", SENT.1);
    let later = h.state().decode.again();
    stepped(&mut h, "decoded", |_| finished(&later) && !later.busy());
    assert!(take_over(&mut h, later));
    h.run_steps(5);
    let panel = &h.state().decoded.panel;
    assert_eq!((panel.selected, panel.gone), (None, true));
}

/// Where the reader changed the analyses while the later one decoded, theirs stay.
#[test]
fn a_decode_made_again_is_let_go_where_the_reader_changed_the_analyses() {
    let (mut h, _growing, _dir) = showing();
    let later = h.state().decode.again();
    crate::tests::set_in_form(&mut h, "UART", &[("Data bits", "7")]);
    let theirs = h.state().decode.recipe();
    assert_ne!(theirs, Recipe::parse(LINE).unwrap());
    stepped(&mut h, "decoded", |_| finished(&later));
    assert!(!take_over(&mut h, later));
    assert_eq!(h.state().decode.recipe(), theirs);
}

/// A persistence view's fold fed from the decode is fed again from its start by the one that takes
/// its place: a run by the same number would go on from where the last one was.
#[test]
fn a_decode_that_takes_over_counts_its_run_after_the_one_before() {
    let (mut h, _growing, _dir) = showing();
    let before = h.state().decode.lock().run;
    let later = h.state().decode.again();
    stepped(&mut h, "decoded", |_| finished(&later));
    assert_eq!(later.lock().run, before, "as many runs as the one before");
    assert!(take_over(&mut h, later));
    assert!(h.state().decode.lock().run > before);
}

/// Over a window too long to decode ahead of the pass, the later one has counts alone until it is
/// asked again after its pass: only once it draws the items this one draws is it a match, also
/// where the window has moved since it was made.
#[test]
fn a_decode_made_again_matches_once_it_draws_the_items_the_one_drawn_does() {
    let (mut h, growing, _dir) = showing_to(5_000_000);
    let counted = |d: &Decode, window: &Range<i64>| {
        let g = d.lock();
        let Phase::Running(r) = &g.phase else {
            return true;
        };
        r.source(0, window).counted(window, 400.0)
    };
    let shown = |h: &Harness<'_, Configuring>| h.state().decode.shown().unwrap();
    stepped(&mut h, "drawn", |d| {
        d.shown().is_some_and(|w| !counted(d, &w))
    });
    *growing.lock().unwrap() = uart_lines(GROWN.0, 5_500_000);
    for moved in [false, true] {
        let later = h.state().decode.again();
        stepped(&mut h, "the later one's pass", |_| {
            finished(&later) && !later.busy()
        });
        if moved {
            let window = 500_000..5_000_000;
            h.state_mut().state.window = Window::At(window.clone());
            stepped(&mut h, "moved", |d| d.shown() == Some(window.clone()));
        }
        let window = shown(&h);
        assert!(
            counted(&later, &window),
            "counts to begin with, moved {moved}"
        );
        stepped(&mut h, "matched", |d| d.matched_by(&later));
        assert!(!counted(&later, &window), "moved {moved}");
        assert!(take_over(&mut h, later));
        h.run_steps(1);
        assert!(!counted(&h.state().decode, &window), "moved {moved}");
    }
}

/// What a recording has grown by since the one drawn read it: its track hatches there, as ahead of
/// a pass, and the list says the decode is still read, until the later one takes its place.
#[test]
fn what_a_recording_has_grown_by_is_hatched_until_it_is_decoded() {
    let (mut h, growing, dir) = showing();
    // How far along the plot the track's hatch starts: its strokes alone slant.
    let hatched = |h: &Harness<'_, Configuring>| {
        let slant = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::LineSegment { points: [a, b], .. } if a.x < b.x && a.y > b.y => {
                Some((a.x - s.clip_rect.left()) / s.clip_rect.width())
            }
            _ => None,
        };
        (crate::tests::flat(&h.output().shapes).iter())
            .filter_map(slant)
            .reduce(f32::min)
    };
    let says = |h: &Harness<'_, Configuring>, words: &str| h.query_by_label(words).is_some();
    let past = Window::At(SENT.1 + 100_000..GROWN.1);
    assert_eq!(hatched(&h), None);
    let bytes = uart_lines(GROWN.0, GROWN.1);
    let path = dir.path().join("longer.tickwave");
    std::fs::write(&path, &bytes).unwrap();
    *growing.lock().unwrap() = bytes;
    h.state_mut().viewer = Viewer::open(&h.ctx, &path).unwrap();
    h.state_mut().state.window = Window::At(0..GROWN.1);
    h.run_steps(3);
    let (from, read) = (hatched(&h).unwrap(), SENT.1 as f32 / GROWN.1 as f32);
    assert!(
        (read..read + 0.02).contains(&from),
        "from {from}, read to {read}"
    );
    h.state_mut().state.window = past.clone();
    h.run_steps(3);
    assert!(says(&h, "Still reading the decode."));
    let later = h.state().decode.again();
    stepped(&mut h, "matched", |d| {
        finished(&later) && !later.busy() && d.matched_by(&later)
    });
    assert!(take_over(&mut h, later));
    h.run_steps(5);
    assert_eq!(
        (hatched(&h), says(&h, "Still reading the decode.")),
        (None, false)
    );
}
