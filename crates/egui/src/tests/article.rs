//! What an article's links and figures read (`article::Reads`): notes and decoded items by their
//! citations, each over a stretch of its own while the view's window is elsewhere.

mod elsewhere;
mod figure;
mod link;
mod view;

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use escapement_tickwave_decode::{Id, Tick};
use escapement_tickwave_format::annotations::Annotation;
use escapement_tickwave_format::bundle::bundle;
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_view::Bytes;

use super::record::{SPACING, decoded, fixture, open, opening_with};
use super::{Capture, DIO3};
use crate::article::reads::{Reads, Says};
use crate::decode::aside::Row;
use crate::decode::{DecodeOptions, Phase};
use crate::viewer::FigureChannels;
use crate::{Decode, DecodeState, Viewer};
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decoders::recipe::registry;

const TABLES: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#;

/// A note on one channel that measures it, one on every channel, and an alias.
const NOTES: &str = r#"
[[annotation]]
id = "clocked"
start = 377094557
end = 377140560
channels = ["SWCLK"]
label = "The read's clock"
measure = { channel = "SWCLK", what = "rate" }

[[annotation]]
id = "attach"
start = 376719436
end = 377140560
label = "Attaching"

[[annotation]]
id = "dpidr-read"
ref = "swd/transfer/377095057"
label = "Reading the ID register"
"#;

/// The fixture's DPIDR read, its span from the web's own tests of it. It is anchored on a clock after
/// its start.
const READ: &str = "swd/transfer/377095057";
const READ_AT: std::ops::Range<i64> = 377_094_557..377_140_560;

/// What a pass was told of one citation.
#[derive(Clone, Debug)]
enum Said {
    Waits,
    No(String),
    Is(Box<Shown>),
}

#[derive(Clone, Debug)]
struct Shown {
    note: Annotation,
    item: Option<(usize, Id)>,
    channels: Option<FigureChannels>,
    row: Option<Result<Row, String>>,
}

struct Text {
    viewer: Viewer,
    decode: Option<Decode>,
    reads: Reads,
    /// Each citation the app's text has, with how many columns its figure is drawn in.
    cites: Vec<(String, Option<u32>)>,
    said: Vec<Said>,
}

impl Text {
    fn shown(&self, n: usize) -> &Shown {
        match &self.said[n] {
            Said::Is(shown) => shown,
            other => panic!("{:?}: {other:?}", self.cites[n]),
        }
    }

    fn row(&self, n: usize) -> &Row {
        match &self.shown(n).row {
            Some(Ok(row)) => row,
            other => panic!("{:?}: {other:?}", self.cites[n]),
        }
    }
}

fn hand(file: &[u8], notes: &str) -> String {
    let id = open(file.to_vec()).content_id().unwrap();
    format!("format = \"tickwave-annotations/1.4\"\nrecording_id = \"{id}\"\n{notes}")
}

/// `NOTES` with the analysis that its alias cites an item of.
fn decodes() -> String {
    format!("{TABLES}{NOTES}")
}

/// A text over `file`, with `notes` beside it where there are any and else its own, that cites `cites`; decoded by `recipe` where given.
fn text(
    file: Vec<u8>,
    notes: &str,
    recipe: Option<&str>,
    cites: &[(&str, Option<u32>)],
) -> Harness<'static, Text> {
    let hand = (!notes.is_empty()).then(|| hand(&file, notes));
    let bytes: Arc<dyn Bytes> = Arc::new(Arc::<[u8]>::from(file));
    let ctx = egui::Context::default();
    let of = Arc::clone(&bytes);
    let of = Box::new(move || Ok(Arc::clone(&of)));
    let viewer = match &hand {
        Some(hand) => Viewer::annotated_with_opener(&ctx, of, 64 << 20, hand),
        None => Viewer::with_opener(&ctx, of, 64 << 20),
    }
    .unwrap();
    let decode = recipe.map(|recipe| {
        let open = opening_with(Arc::clone(&bytes), hand.clone());
        let recipe = Recipe::parse(recipe).unwrap();
        Decode::start(&ctx, DecodeOptions::default(), registry(), recipe, open)
    });
    Harness::builder().build_ui_state(
        |ui, t: &mut Text| {
            let of = (&t.viewer, t.decode.as_ref());
            t.said.clear();
            for (name, columns) in &t.cites {
                t.said
                    .push(match t.reads.cite(ui.ctx(), of, name, *columns) {
                        Says::Waits(..) => Said::Waits,
                        Says::No(_, why) => Said::No(why.to_owned()),
                        Says::Is(figure) => Said::Is(Box::new(Shown {
                            note: figure.note.clone(),
                            item: figure.item,
                            channels: figure.channels.cloned(),
                            row: figure.row.map(|r| r.cloned().map_err(str::to_owned)),
                        })),
                    });
            }
        },
        Text {
            viewer,
            decode,
            reads: Reads::default(),
            cites: (cites.iter())
                .map(|(name, columns)| ((*name).to_owned(), *columns))
                .collect(),
            said: vec![],
        },
    )
}

fn until(h: &mut Harness<'_, Text>, what: &str, mut done: impl FnMut(&Text) -> bool) {
    let t = Instant::now();
    while !done(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "{what}: {:?}",
            h.state().said
        );
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Each citation is known, with what its figure draws where it has one: a row too where it is a
/// decoded item.
fn whole(t: &Text) -> bool {
    let whole = |(said, (_, columns)): (&Said, &(String, Option<u32>))| match said {
        Said::Waits => false,
        Said::No(_) => true,
        Said::Is(s) => {
            let row = s.item.is_none() || s.row.is_some();
            columns.is_none() || (row && s.channels.as_ref().map(|c| c.columns) == *columns)
        }
    };
    !t.said.is_empty() && t.said.iter().zip(&t.cites).all(whole)
}

fn swd() -> Vec<u8> {
    fixture("identify-swd.tickwave")
}

/// The stretches the decode still holds a chain for.
fn chains(t: &Text) -> usize {
    let g = t.decode.as_ref().unwrap().lock();
    let Phase::Running(r) = &g.phase else {
        panic!("bound");
    };
    let stretch = crate::viewer::stretch_of(&t.shown(0).note, t.viewer.facts().length);
    (0..r.lanes.len())
        .filter(|&k| !matches!(r.aside(k, &stretch), Ok(None)))
        .count()
}

/// A note's figure is of its own channels over its own span with 6 % either side, wherever the
/// view stands, and says the measure as the page does of the same span.
#[test]
fn a_note_is_read_over_its_own_stretch_with_its_channels_and_measure() {
    let mut h = text(
        swd(),
        NOTES,
        None,
        &[("clocked", Some(300)), ("attach", Some(300))],
    );
    until(&mut h, "the notes", whole);
    let t = h.state();
    let clocked = t.shown(0);
    assert_eq!(clocked.note.label.as_deref(), Some("The read's clock"));
    assert!(clocked.item.is_none() && clocked.row.is_none());
    let read = clocked.channels.as_ref().unwrap();
    let names = |c: &FigureChannels| -> Vec<String> {
        let all = &t.viewer.facts().channels;
        c.channels.iter().map(|&c| all[c].name.clone()).collect()
    };
    assert_eq!(names(read), ["SWCLK"]);
    // 6 % of 46.003 µs either side.
    let pad = 2_760;
    assert!(
        (read.stretch.start - (READ_AT.start - pad)).abs() <= 1
            && (read.stretch.end - (READ_AT.end + pad)).abs() <= 1,
        "{:?}",
        read.stretch
    );
    let answer = read.answer.as_ref().unwrap();
    assert_eq!(answer.window, read.stretch);
    assert_eq!(answer.channels.len(), 1);
    let (channel, reading) = read.measure.as_ref().unwrap();
    // As the page's inset of the same read says it (web/e2e/site.spec.ts).
    assert_eq!(
        (&**channel, &*reading.value, &*reading.note),
        ("SWCLK", "999.93\u{a0}kHz", "mean of 45 periods")
    );
    let every = t.shown(1).channels.as_ref().unwrap();
    assert_eq!(names(every), ["SWCLK", "SWDIO"], "a note that names none");
    assert!(every.measure.is_none());
}

/// Of a recording that carries its notes, a generated one is cited by its source and id, and an alias
/// of it by its own, with its own words and measure. The span ends inside the running clock, 100 Hz:
/// the measure is of that span, not of the stretch that shows.
#[test]
fn a_recordings_own_notes_are_cited_by_their_ids() {
    // DIO3 goes high at each tenth pair of a thousand a second, for five.
    let mut capture = Capture::new(1_000, 1_000, |i| if i / 5 % 2 == 0 { 2_000_000 } else { 0 });
    capture.dio = true;
    let (from, to) = (capture.tick(100), capture.tick(149));
    let plain = capture.write();
    let footer = Footer::parse_file(&plain).unwrap();
    let id = footer.header.content_id;
    let hand = format!(
        r#"format = "tickwave-annotations/1"
recording_id = "{id}"
include = ["burst.jsonl"]

[[annotation]]
id = "mine"
ref = "burst/run/1"
label = "The clock while it runs"
measure = {{ channel = "DIO3", what = "rate" }}
"#
    );
    let made = format!(
        r#"{{"format":"tickwave-annotations/1","source":"burst","recording_id":"{id}","role":[{{"name":"probe","label":"probe drives"}}]}}
{{"id":"run/1","start":{from},"end":{to},"channels":["DIO3"],"label":"a run","paint":"probe"}}
"#
    );
    let files = [("c.annotations.toml", hand), ("burst.jsonl", made)];
    let files = files.map(|(name, text)| (name.to_owned(), text)).into();
    let file = bundle(&plain, &footer, files, 3).unwrap();
    let cites = [("burst/run/1", Some(300)), ("mine", Some(300))];
    let mut h = text(file, "", None, &cites);
    until(&mut h, "the notes", whole);
    let t = h.state();
    for (n, label) in ["a run", "The clock while it runs"].into_iter().enumerate() {
        let s = t.shown(n);
        assert_eq!((s.note.start, s.note.end), (from, Some(to)), "{label}");
        assert_eq!(s.note.label.as_deref(), Some(label));
        let read = s.channels.as_ref().unwrap();
        assert_eq!(read.channels, [DIO3]);
        let paints = &read.answer.as_ref().unwrap().markers.paints;
        assert!(!paints.is_empty(), "who drives, from the sidecar");
    }
    let measure = |n: usize| t.shown(n).channels.as_ref().unwrap().measure.clone();
    assert!(measure(0).is_none());
    let (channel, reading) = measure(1).unwrap();
    // It rises at 100, 110, 120, 130 and 140, and next at 150, which only the stretch reaches.
    assert_eq!(
        (&*channel, &*reading.note),
        ("DIO3", "mean of 4 periods"),
        "{reading:?}"
    );
    assert!(reading.value.starts_with("100.0") && reading.value.ends_with("\u{a0}Hz"));
}

/// An analog channel comes with the least and greatest value of the whole recording, which its
/// stretch alone doesn't reach.
#[test]
fn an_analog_channel_is_drawn_on_the_range_of_the_whole_recording() {
    let notes = r#"
[[annotation]]
id = "short"
start = 100000
end = 100200
channels = ["V"]
label = "A few samples"
"#;
    let mut h = text(
        fixture("energy.tickwave"),
        notes,
        None,
        &[("short", Some(200))],
    );
    until(&mut h, "the note", whole);
    let read = h.state().shown(0).channels.clone().unwrap();
    let [(c, Some(range))] = read.wholes.as_slice() else {
        panic!("{:?}", read.wholes);
    };
    assert_eq!(*c, read.channels[0]);
    let rec = open(fixture("energy.tickwave"));
    let mut all = escapement_tickwave_view::Query::new(0..rec.length(), 4096);
    all.channels = vec![*c];
    let all = rec.query(&all, &Default::default()).unwrap();
    let over = |a: &escapement_tickwave_view::Answer| {
        let escapement_tickwave_view::Drawn::Analog { columns, .. } = &a.channels[0] else {
            panic!("analog");
        };
        let finite = |v: &&f64| v.is_finite();
        let lo = columns.min.iter().filter(finite).copied();
        let hi = columns.max.iter().filter(finite).copied();
        (
            lo.fold(f64::INFINITY, f64::min),
            hi.fold(f64::NEG_INFINITY, f64::max),
        )
    };
    let (lo, hi) = over(&all);
    let (near, far) = over(read.answer.as_ref().unwrap());
    assert!(near > lo || far < hi, "the stretch alone reaches less");
    assert!(
        (range.lo - lo).abs() < 1e-6 && (range.hi - hi).abs() < 1e-6,
        "{range:?}, of {lo} to {hi}"
    );
}

/// A decoded item cited, and an alias of it, have the item's span, its analysis's row and who drives
/// each wire: from a record with no pass, as from the pass. The view's window is never moved.
#[test]
fn an_item_and_an_alias_have_their_row_from_the_record_as_from_the_pass() {
    let mut rows = vec![];
    for (from, file) in [
        ("the record", decoded(&swd(), TABLES, SPACING)),
        ("the pass", swd()),
    ] {
        let cites = [(READ, Some(300)), ("dpidr-read", Some(300))];
        let mut h = text(file, &decodes(), Some(TABLES), &cites);
        until(&mut h, from, whole);
        let t = h.state();
        let (item, alias) = (t.shown(0), t.shown(1));
        for s in [item, alias] {
            let span = (s.note.start, s.note.end);
            assert_eq!(span, (READ_AT.start, Some(READ_AT.end)), "{from}");
        }
        assert_eq!(item.item, alias.item, "{from}");
        // Each by its own words, though one item is behind both.
        let words = |s: &Shown| s.note.label.clone().unwrap();
        assert_eq!(words(alias), "Reading the ID register", "{from}");
        assert_eq!(words(item), "Read DP 0x00: OK, 0x6BA02477", "{from}");
        let (_, id) = item.item.unwrap();
        let held = t.row(0).held.as_ref().unwrap();
        assert!(held.items.contains_key(&id), "{from}: the item in its row");
        let paints = &t.row(0).paints;
        // SWCLK is the probe's all along; SWDIO turns over to the target and back.
        let of = |name: &str| {
            let c = t
                .viewer
                .facts()
                .channels
                .iter()
                .position(|c| c.name == name);
            let paint = paints.iter().find(|p| Some(p.0) == c);
            paint.unwrap_or_else(|| panic!("{from}: {name} in {paints:?}"))
        };
        assert!(of("SWDIO").2.len() > 2, "{from}: {:?}", of("SWDIO"));
        let g = t.decode.as_ref().unwrap().lock();
        let Phase::Running(r) = &g.phase else {
            panic!("bound");
        };
        let passed = r.host.consumed(r.lanes[0].id) != Tick::MIN;
        assert_eq!(passed, from == "the pass", "{from}");
        assert!(
            r.chains
                .iter()
                .all(|c| c.drawn.is_none() && c.pending.is_none())
        );
        drop(g);
        rows.push((format!("{:?}", held.items), paints.clone()));
    }
    assert_eq!(rows[0].0, rows[1].0);
    assert_eq!(rows[0].1, rows[1].1);
}

/// A link reads its note's words and nothing that a figure would draw, and the figure of the same
/// citation then reads what it lacks, its words staying.
#[test]
fn a_link_reads_the_words_alone_until_its_figure_is_shown() {
    let mut h = text(
        swd(),
        &decodes(),
        Some(TABLES),
        &[(READ, None), ("clocked", None)],
    );
    until(&mut h, "the words", whole);
    h.run_steps(20);
    for n in 0..2 {
        let s = h.state().shown(n);
        assert!(s.channels.is_none() && s.row.is_none(), "{s:?}");
    }
    assert_eq!(chains(h.state()), 0, "no stretch was asked for");
    let words = h.state().shown(0).note.clone();
    for cite in &mut h.state_mut().cites {
        cite.1 = Some(200);
    }
    h.step();
    let now = h.state();
    assert_eq!(now.shown(0).note, words, "said while the figure is read");
    until(&mut h, "the figures", whole);
}

/// One recording's figure at two widths at once keeps both.
#[test]
fn a_figure_shown_at_two_widths_is_read_for_each() {
    let cites = [("clocked", Some(120)), ("clocked", Some(700))];
    let mut h = text(swd(), NOTES, None, &cites);
    until(&mut h, "both widths", whole);
    h.run_steps(10);
    assert!(whole(h.state()), "neither puts the other out");
}

/// A figure that is made wider goes on drawing what it had until the new width is read.
#[test]
fn a_figure_made_wider_keeps_what_it_draws_until_the_new_width_is_read() {
    let mut h = text(swd(), NOTES, None, &[("clocked", Some(120))]);
    until(&mut h, "the figure", whole);
    h.state_mut().cites[0].1 = Some(700);
    let t = Instant::now();
    loop {
        h.step();
        let read = h.state().shown(0).channels.as_ref().expect("one or other");
        if read.columns == 700 {
            break;
        }
        assert_eq!(read.columns, 120);
        assert!(t.elapsed() < Duration::from_secs(20), "the new width");
    }
}

/// A citation of nothing is said as the page says it, and one of an analysis that isn't decoded too.
#[test]
fn a_citation_that_names_nothing_is_said_and_the_rest_are_read() {
    let cites = [
        ("nothing", Some(200)),
        ("swd/transfer/1", Some(200)),
        ("", None),
        ("a/b/c/d", None),
        ("clocked", Some(200)),
    ];
    let mut h = text(swd(), &decodes(), Some(TABLES), &cites);
    until(&mut h, "each", whole);
    let no = |n: usize| match &h.state().said[n] {
        Said::No(why) => why.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(no(0), "no annotation nothing");
    assert!(
        !no(1).is_empty() && !no(1).starts_with("no annotation"),
        "{}",
        no(1)
    );
    assert_eq!(no(2), "no annotation ");
    assert_eq!(no(3), "no annotation a/b/c/d");
    assert!(h.state().shown(4).channels.is_some());

    let mut h = text(swd(), NOTES, None, &[(READ, Some(200))]);
    until(&mut h, "undecoded", whole);
    assert!(
        matches!(&h.state().said[0], Said::No(why) if *why == format!("no annotation {READ}")),
        "{:?}",
        h.state().said
    );
}

/// What is read is kept: nothing more is asked for, frame after frame, and the decode lets go of the
/// stretches whose rows were copied.
#[test]
fn what_was_read_is_kept_and_asked_for_once() {
    let cites = [(READ, Some(300)), ("clocked", Some(300))];
    let mut h = text(swd(), &decodes(), Some(TABLES), &cites);
    until(&mut h, "the figures", whole);
    h.run_steps(5);
    assert_eq!(chains(h.state()), 0, "the row is copied");
    assert!(h.state().reads.idle());
    let ctx = h.ctx.clone();
    until(&mut h, "the pass to end", |t| {
        let g = t.decode.as_ref().unwrap().lock();
        matches!(&g.phase, Phase::Running(r) if r.reached(0).finished.is_some())
    });
    h.run_steps(5);
    assert!(!ctx.has_requested_repaint(), "at rest");
}

/// A decode started again gives its items and rows again, and what was read of it before goes.
#[test]
fn a_decode_started_again_is_read_anew() {
    let mut h = text(swd(), &decodes(), Some(TABLES), &[(READ, Some(300))]);
    until(&mut h, "the figure", whole);
    let t = h.state_mut();
    let run = |t: &Text| t.decode.as_ref().unwrap().lock().run;
    let before = run(t);
    t.decode
        .as_ref()
        .unwrap()
        .restart(&mut DecodeState::default());
    until(&mut h, "the new run", |t| run(t) != before);
    let mut waited = false;
    until(&mut h, "the figure again", |t| {
        waited |= matches!(t.said[0], Said::Waits);
        waited && whole(t)
    });
}

/// Let go of, the file is read no more, and nothing asks for frames meanwhile.
#[test]
fn a_released_viewer_is_asked_for_nothing_more() {
    let mut h = text(swd(), NOTES, None, &[("clocked", Some(120))]);
    until(&mut h, "the figure", whole);
    h.state().viewer.release();
    h.state_mut().cites[0].1 = Some(700);
    h.run_steps(5);
    std::thread::sleep(Duration::from_millis(20));
    assert!(!h.ctx.has_requested_repaint(), "at rest");
    let read = h.state().shown(0).channels.as_ref();
    assert_eq!(read.map(|c| c.columns), Some(120), "still drawn");
}

/// What the viewer read of a recording is let go of with it: another put in its place is read anew.
#[test]
fn another_sidecar_in_its_place_is_read_anew() {
    let mut h = text(swd(), NOTES, None, &[("clocked", Some(200))]);
    until(&mut h, "the figure", whole);
    let other = hand(&swd(), &NOTES.replace("The read's clock", "Said otherwise"));
    h.state().viewer.annotate(Some((&other, &[]))).unwrap();
    until(
        &mut h,
        "the new words",
        |t| matches!(&t.said[0], Said::Is(s) if s.note.label.as_deref() == Some("Said otherwise")),
    );
}
