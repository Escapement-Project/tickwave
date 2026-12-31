//! A persistence view's fold (ANNOTATIONS.md, "Persistence"): a jittered clock's exact column
//! counts; digital and analog traces folded together, their scale shared and own, through a
//! line and through columns; an occurrence counted once in a pixel however often its trace
//! crosses it; an empty view; what a host owes and gives, with the key's waiting words; a window
//! too dense to read exactly, read from the overview; channels this version can't read; what a
//! step reads and examines at most, and an edge anchor's total counted across steps; the grids a
//! fold refuses; and an analog trace's values over the window, as an overlaid row's fit takes
//! them.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_bench::{
    analog_file, digital_declaration, digital_file, digital_file_with,
};
use escapement_tickwave_format::annotations::OverlayScale;
use escapement_tickwave_format::decode::{Footer, Index};
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::{Gap, Ratio};
use escapement_tickwave_format::record;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::persistence::{
    self, Budget, Fold, Given, Grid, Needs, PaintFrom, PaintSpan, Persistence, Progress, RowGrid,
    annotation_given, key_words, waiting_words,
};
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::{
    Bytes, Cache, ChannelKind, Drawn, Error, Query, Recording, overlay,
};

mod common;

use common::Counted;

const GHZ: u64 = 1_000_000_000;

/// A channel's data: a digital one's edges, each a toggle from low at tick 0; or an analog one's
/// sample every so many ticks from tick 0, and its value at each.
enum Data<'a> {
    Edges(&'a [i64]),
    Volts(i64, &'a dyn Fn(i64) -> f32),
}

/// A recording of `channels` at 1 GHz, `length` long, its overview's finest buckets 64 ticks.
fn written(channels: &[(&str, Data)], length: i64) -> Vec<u8> {
    let timebase = Ratio::integer(GHZ).unwrap();
    let declared = (channels.iter())
        .map(|(name, data)| {
            let kind = match data {
                Data::Edges(_) => DeclaredKind::digital(false),
                Data::Volts(every, _) => {
                    let every = Ratio::integer(*every as u64).unwrap();
                    DeclaredKind::analog("V".into(), every, AnalogCoding::F32)
                }
            };
            DeclaredChannel::new((*name).into(), kind).with_source_name(name.to_lowercase())
        })
        .collect();
    let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
    let d = Declaration::new(timebase, declared, vec![source]).with_overview_shift(6);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    for (c, (_, data)) in channels.iter().enumerate() {
        if let Data::Volts(..) = data {
            w.run(c, 0, 0).unwrap();
        }
    }
    let mut next = vec![0; channels.len()];
    for t in 0..length {
        for (c, (_, data)) in channels.iter().enumerate() {
            match data {
                Data::Edges(edges) => {
                    while edges.get(next[c]) == Some(&t) {
                        w.edge(c, t).unwrap();
                        next[c] += 1;
                    }
                }
                Data::Volts(every, v) => {
                    if t % every == 0 {
                        w.sample(c, v(t)).unwrap();
                    }
                }
            }
        }
    }
    let ends: Vec<i64> = (channels.iter())
        .filter(|(_, data)| matches!(data, Data::Edges(_)))
        .map(|_| length)
        .collect();
    let mut file = w.take_output();
    file.extend(w.finish(length, &ends, Finish::default()).unwrap().tail);
    file
}

/// `file` opened with a sidecar of version 1.3 holding `body`, naming the recording.
fn opened(file: Vec<u8>, body: &str) -> Recording {
    let id = Footer::parse_file(&file).unwrap().header.content_id;
    let hand = format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n{body}");
    let bytes: Arc<dyn Bytes> = Arc::new(file);
    Recording::open(bytes, Cache::new(1 << 24))
        .unwrap()
        .with_sidecar(&hand, &[])
        .unwrap()
}

fn table(rec: &Recording, id: &str) -> Persistence {
    let tables = rec.persistences().unwrap();
    tables.into_iter().find(|p| p.id() == id).expect(id)
}

/// Steps `fold` until it completes.
fn to_end(fold: &mut Fold, rec: &Recording) {
    let cancel = AtomicBool::new(false);
    for _ in 0..100_000 {
        if fold
            .step(rec, Budget::occurrences(1 << 16), &cancel)
            .unwrap()
            == Progress::Complete
        {
            return;
        }
    }
    panic!("the fold never completed");
}

/// Trace `trace`'s counts, a list a pixel row.
fn counts(fold: &Fold, trace: usize, columns: usize) -> Vec<Vec<u32>> {
    (fold.counts(trace).chunks(columns))
        .map(<[u32]>::to_vec)
        .collect()
}

fn range(lo: f64, hi: f64) -> Option<ValueRange> {
    Some(ValueRange { lo, hi })
}

/// `n` copies of `x`, then `m` of `y`.
fn runs(x: u32, n: usize, y: u32, m: usize) -> Vec<u32> {
    [vec![x; n], vec![y; m]].concat()
}

/// J rises 0 to 4 ticks after each of R's rises, each as often, and falls 40 ticks after it,
/// so each pixel column of J around R's rises holds a count the jitter gives: at a tick before
/// an occurrence's rise J is low, at it rising, after it high to the fall. 5,000 occurrences,
/// more than a batch holds.
#[test]
fn a_jittered_clock_counts_each_column_exactly() {
    const N: i64 = 5000;
    let (mut r, mut j) = (Vec::new(), Vec::new());
    for k in 0..N {
        let t = 100 * k + 50;
        r.extend([t, t + 60]);
        j.extend([t + (k * 7) % 5, t + 40]);
    }
    let file = digital_file(
        digital_declaration(&["R", "J"], GHZ, "test", 6),
        &[r, j],
        100 * N + 100,
    );
    let rec = opened(
        file,
        "[[persistence]]\nid = \"eye\"\nanchor = \"R:rise\"\naround = \"-10ns..50ns\"\n\
         traces = [{ channel = \"J\" }]\n",
    );
    let grid = Grid::new(-10..50, 60, vec![RowGrid::new(0, 3, vec![])]);
    let mut fold = Fold::new(&table(&rec, "eye"), grid).unwrap();
    let cancel = AtomicBool::new(false);
    assert_eq!(
        fold.step(&rec, Budget::occurrences(1), &cancel).unwrap(),
        Progress::Folded(1)
    );
    assert_eq!(
        fold.total(0),
        Some(N as u64),
        "an edge anchor's total, from the start"
    );
    assert!(!fold.complete());
    to_end(&mut fold, &rec);
    assert_eq!((fold.folded(0), fold.complete()), (N as u64, true));

    // Each jitter, 0 to 4 ticks, is N / 5 occurrences'. Rows: high rail, between, low rail.
    let each = (N / 5) as u32;
    let mut want = vec![vec![0; 60]; 3];
    for d in 0..5 {
        for x in -10..50i64 {
            let rows = match x {
                x if x < d || x > 40 => 2..3,
                x if x == d || x == 40 => 0..3,
                _ => 0..1,
            };
            for y in rows {
                want[y][(x + 10) as usize] += each;
            }
        }
    }
    assert_eq!(counts(&fold, 0, 60), want);
}

/// D rises at 50, 150, 250 and 350 and falls 30 ticks after each; A is 1 V while D is high and B
/// 2 V, both 0 V else, a sample a tick. Folded together around D's rises, D in a row of its own
/// and A and B in one: on a shared scale both on 0 to 2 V, on their own A on 0 to 1 V.
fn together(scale: &str) -> (Recording, Persistence) {
    let d: Vec<i64> = (0..4).flat_map(|k| [100 * k + 50, 100 * k + 80]).collect();
    let high = |t: i64| t >= 50 && (t - 50) % 100 < 30;
    let a = |t: i64| if high(t) { 1.0 } else { 0.0 };
    let b = |t: i64| if high(t) { 2.0 } else { 0.0 };
    let file = written(
        &[
            ("D", Data::Edges(&d)),
            ("A", Data::Volts(1, &a)),
            ("B", Data::Volts(1, &b)),
        ],
        450,
    );
    let rec = opened(
        file,
        &format!(
            "[[persistence]]\nid = \"both\"\nanchor = \"D:rise\"\naround = \"-8ns..8ns\"\n\
             scale = \"{scale}\"\ntraces = [{{ channel = \"D\" }}, {{ channel = \"A\" }}, \
             {{ channel = \"B\" }}]\n"
        ),
    );
    let p = table(&rec, "both");
    (rec, p)
}

/// The grid of `together`'s table on `columns` columns over its window: D's row 3 pixels high,
/// then A's and B's 4, each trace on the range the table's scale gives it from its whole range.
fn together_grid(p: &Persistence, columns: u32) -> Grid {
    let scale = p.scale().unwrap();
    let ranges = overlay::ranges(scale, &[range(0.0, 1.0), range(0.0, 2.0)]);
    Grid::new(
        -8..8,
        columns,
        vec![RowGrid::new(0, 3, vec![]), RowGrid::new(3, 4, ranges)],
    )
}

/// Four columns of 4 ticks, so 4 samples a column: each column's least to greatest value, joined
/// to the column before. A's column 2 runs from 0 V, joined, to 1 V.
#[test]
fn digital_and_analog_traces_fold_together_through_columns() {
    let (rec, p) = together("shared");
    assert_eq!(
        persistence::rows(&p, |c| c == 0, |_| false),
        [
            persistence::Row::Digital { trace: 0 },
            persistence::Row::Analog { traces: vec![1, 2] }
        ]
    );
    let mut fold = Fold::new(&p, together_grid(&p, 4)).unwrap();
    to_end(&mut fold, &rec);
    assert_eq!(fold.folded(0), 4);
    let d = vec![vec![0, 0, 4, 4], vec![0, 0, 4, 0], vec![4, 4, 4, 0]];
    assert_eq!(counts(&fold, 0, 4), d);
    // Shared, 0 to 2 V over 4 pixel rows: 0 V the bottom row, 1 V the third, 2 V the top.
    let b = vec![
        vec![0, 0, 4, 4],
        vec![0, 0, 4, 0],
        vec![0, 0, 4, 0],
        vec![4, 4, 4, 0],
    ];
    let a_shared = vec![
        vec![0, 0, 0, 0],
        vec![0, 0, 0, 0],
        vec![0, 0, 4, 4],
        vec![4, 4, 4, 0],
    ];
    assert_eq!(counts(&fold, 1, 4), a_shared);
    assert_eq!(counts(&fold, 2, 4), b);
    // D's row is pixel rows 0 to 2, the analog row 3 to 6.
    assert_eq!(fold.at(2, 0), [(0, 4)]);
    assert_eq!(fold.at(2, 3), [(1, 0), (2, 4)]);
    assert_eq!(fold.at(4, 0), []);
    assert_eq!(fold.at(0, 7), []);

    // Own: A on 0 to 1 V draws as B does on 0 to 2 V.
    let (rec, p) = together("own");
    let mut fold = Fold::new(&p, together_grid(&p, 4)).unwrap();
    to_end(&mut fold, &rec);
    assert_eq!(counts(&fold, 0, 4), d);
    assert_eq!(counts(&fold, 1, 4), b);
    assert_eq!(counts(&fold, 2, 4), b);
}

/// 32 columns of half a tick, more than the window's 16 samples: a line through them, each
/// column taking the part of each segment over it. The step from 0 V at −1 to 1 V at 0 crosses
/// columns 14 ([−1, −0.5)) and 15 ([−0.5, 0)).
#[test]
fn an_analog_trace_with_fewer_samples_than_columns_folds_as_a_line() {
    let (rec, p) = together("shared");
    let mut fold = Fold::new(&p, together_grid(&p, 32)).unwrap();
    to_end(&mut fold, &rec);
    let d = vec![
        runs(0, 16, 4, 16),
        [vec![0; 16], vec![4], vec![0; 15]].concat(),
        runs(4, 17, 0, 15),
    ];
    assert_eq!(counts(&fold, 0, 32), d);
    // Shared, 0 to 2 V: column 14 runs from 0 to 0.5 V, y 3 to 4, the bottom row; column 15 from
    // 0.5 to 1 V, y 2 to 3, the third row and the bottom one.
    let a_shared = vec![
        vec![0; 32],
        vec![0; 32],
        runs(0, 15, 4, 17),
        runs(4, 16, 0, 16),
    ];
    assert_eq!(counts(&fold, 1, 32), a_shared);

    // Own, 0 to 1 V: column 14 is y 2 to 4, the bottom two rows; column 15 y 0 to 2, the top
    // three.
    let (rec, p) = together("own");
    let mut fold = Fold::new(&p, together_grid(&p, 32)).unwrap();
    to_end(&mut fold, &rec);
    let a_own = vec![
        runs(0, 15, 4, 17),
        [vec![0; 15], vec![4], vec![0; 16]].concat(),
        [vec![0; 14], vec![4, 4], vec![0; 16]].concat(),
        runs(4, 15, 0, 17),
    ];
    assert_eq!(counts(&fold, 1, 32), a_own);
}

/// V is sampled every 2 ticks, and R rises at odd ticks, so each window from −4 to 4 starts and
/// ends between samples, 1 tick from the last outside it: the line reaches the window's edges
/// from those. V is 0 V before each rise, NaN 1 tick before it, and 1 V from 1 tick after it. The
/// NaN breaks the line, so the columns from −2.5 to 1, between the last 0 V sample's and the
/// first 1 V sample's, hold nothing.
#[test]
fn a_nan_sample_breaks_the_line_and_the_line_reaches_the_windows_edges() {
    let r: Vec<i64> = (0..3).flat_map(|k| [100 * k + 51, 100 * k + 81]).collect();
    let v = |t: i64| match t - (t - 1).div_euclid(100) * 100 - 51 {
        -1 => f32::NAN,
        1..30 => 1.0,
        _ => 0.0,
    };
    let file = written(&[("R", Data::Edges(&r)), ("V", Data::Volts(2, &v))], 350);
    let rec = opened(
        file,
        "[[persistence]]\nid = \"gap\"\nanchor = \"R:rise\"\naround = \"-4ns..4ns\"\n\
         traces = [{ channel = \"V\" }]\n",
    );
    let p = table(&rec, "gap");
    let grid = Grid::new(-4..4, 16, vec![RowGrid::new(0, 4, vec![range(0.0, 1.0)])]);
    let mut fold = Fold::new(&p, grid).unwrap();
    to_end(&mut fold, &rec);
    assert_eq!(fold.folded(0), 3);
    let want = vec![
        runs(0, 10, 3, 6),
        vec![0; 16],
        vec![0; 16],
        runs(3, 3, 0, 13),
    ];
    assert_eq!(counts(&fold, 0, 16), want);
}

/// V rings between 0 and 1 V every tick, so its trace crosses every pixel of a column more than
/// once in each occurrence, through a line and through columns alike. Each occurrence still adds
/// one: three occurrences, 3 in every pixel.
#[test]
fn an_occurrence_counts_once_in_a_pixel_however_often_its_trace_crosses_it() {
    let r: Vec<i64> = (0..3).flat_map(|k| [100 * k + 50, 100 * k + 60]).collect();
    let v = |t: i64| (t % 2) as f32;
    let file = written(&[("R", Data::Edges(&r)), ("V", Data::Volts(1, &v))], 350);
    let rec = opened(
        file,
        "[[persistence]]\nid = \"ring\"\nanchor = \"R:rise\"\naround = \"-4ns..4ns\"\n\
         traces = [{ channel = \"V\" }]\n",
    );
    let p = table(&rec, "ring");
    for columns in [8, 2] {
        let grid = Grid::new(
            -4..4,
            columns,
            vec![RowGrid::new(0, 4, vec![range(0.0, 1.0)])],
        );
        let mut fold = Fold::new(&p, grid).unwrap();
        to_end(&mut fold, &rec);
        let columns = columns as usize;
        assert_eq!(
            counts(&fold, 0, columns),
            vec![vec![3; columns]; 4],
            "{columns} columns"
        );
    }
}

/// A table whose span holds no occurrence, and one over a recording whose anchor never rises:
/// complete at once, nothing counted, and the key's words for each.
#[test]
fn an_empty_view_completes_at_once_and_says_so() {
    let file = written(
        &[("D", Data::Edges(&[100, 200])), ("Q", Data::Edges(&[]))],
        300,
    );
    let rec = opened(
        file,
        "[[persistence]]\nid = \"spanned\"\nanchor = \"D:rise\"\naround = \"-4ns..4ns\"\n\
         span = \"150ns..250ns\"\ntraces = [{ channel = \"D\" }]\n\n\
         [[persistence]]\nid = \"quiet\"\nanchor = \"Q:rise\"\naround = \"-4ns..4ns\"\n\
         traces = [{ channel = \"D\" }]\n",
    );
    for (id, spanned, words) in [
        ("spanned", true, "no occurrence in its span"),
        ("quiet", false, "no occurrence in the recording"),
    ] {
        let p = table(&rec, id);
        let grid = Grid::new(-4..4, 4, vec![RowGrid::new(0, 3, vec![])]);
        let mut fold = Fold::new(&p, grid).unwrap();
        let step = fold
            .step(&rec, Budget::occurrences(1), &AtomicBool::new(false))
            .unwrap();
        assert_eq!(step, Progress::Complete, "{id}");
        let seen = (fold.folded(0), fold.total(0), fold.complete());
        assert_eq!(seen, (0, Some(0), true), "{id}");
        assert!(fold.counts(0).iter().all(|&n| n == 0), "{id}");
        let key = key_words(fold.folded(0), fold.total(0), fold.complete(), spanned);
        assert_eq!(key, words);
    }
}

/// D rises every 100 ticks from 50 and falls 30 after; C carries paint. Annotations of kind
/// `mark` at 250, 450 and 950, and `s`'s span from 200 to 700; `probe` paints C from 0 to 600 and
/// `other`, later in sidecar order, from 350 to 450, and D from 500 to 600.
fn hosted() -> Recording {
    let d: Vec<i64> = (0..10).flat_map(|k| [100 * k + 50, 100 * k + 80]).collect();
    let file = written(&[("D", Data::Edges(&d)), ("C", Data::Edges(&[]))], 1100);
    opened(
        file,
        "[[role]]\nname = \"probe\"\n\n[[role]]\nname = \"other\"\n\n\
         [[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
         inputs = { SWCLK = \"D\", SWDIO = \"C\" }\n\n\
         [[annotation]]\nid = \"s\"\nstart = 200\nend = 700\n\n\
         [[annotation]]\nid = \"m1\"\nstart = 250\nkind = \"mark\"\n\n\
         [[annotation]]\nid = \"m2\"\nstart = 450\nkind = \"mark\"\n\n\
         [[annotation]]\nid = \"m3\"\nstart = 950\nkind = \"mark\"\n\n\
         [[annotation]]\nid = \"p1\"\nstart = 0\nend = 600\nchannels = [\"C\"]\n\
         paint = \"probe\"\n\n\
         [[annotation]]\nid = \"p2\"\nstart = 350\nend = 450\nchannels = [\"C\"]\n\
         paint = \"other\"\n\n\
         [[annotation]]\nid = \"p3\"\nstart = 500\nend = 600\nchannels = [\"D\"]\n\
         paint = \"other\"\n\n\
         [[persistence]]\nid = \"marks\"\nanchor = \"#mark\"\naround = \"-4ns..4ns\"\n\
         span = \"@s\"\ntraces = [{ channel = \"D\" }]\n\n\
         [[persistence]]\nid = \"painted\"\nanchor = \"D:rise\"\naround = \"-4ns..4ns\"\n\
         paint = { channel = \"C\", role = \"probe\" }\ntraces = [{ channel = \"D\" }]\n\n\
         [[persistence]]\nid = \"transfers\"\nanchor = \"wire/transfer\"\naround = \"-4ns..4ns\"\n\
         traces = [{ channel = \"D\" }]\n",
    )
}

fn small(p: &Persistence) -> Fold {
    Fold::new(p, Grid::new(-4..4, 4, vec![RowGrid::new(0, 3, vec![])])).unwrap()
}

/// A kind's anchor over an annotation's span waits for its host, which reads the annotations:
/// the span and the marks in it, the one past the span left out.
#[test]
fn a_kinds_anchor_waits_for_the_annotations_its_host_reads() {
    let rec = hosted();
    let p = table(&rec, "marks");
    let mut fold = small(&p);
    let mut owed = Needs::default();
    owed.span = Some("s".into());
    owed.anchors = vec![0];
    assert_eq!(fold.needs(), owed);
    assert_eq!(
        waiting_words(&fold.needs(), None).as_deref(),
        Some("reading the annotations")
    );
    let cancel = AtomicBool::new(false);
    assert_eq!(
        fold.step(&rec, Budget::occurrences(64), &cancel).unwrap(),
        Progress::Waiting
    );

    let given = annotation_given(&rec, &p, 200..700).unwrap();
    assert_eq!(given.span, Some(200..700));
    assert_eq!(given.occurrences, [(0, vec![250, 450])]);
    assert!(given.done);
    fold.give(given);
    assert_eq!(fold.needs(), Needs::default());
    assert_eq!(waiting_words(&fold.needs(), Some("pass 1")), None);
    to_end(&mut fold, &rec);
    assert_eq!((fold.folded(0), fold.total(0)), (2, Some(2)));
    // Both marks sit on D's rises.
    let want = vec![vec![0, 0, 2, 2], vec![0, 0, 2, 0], vec![2, 2, 2, 0]];
    assert_eq!(counts(&fold, 0, 4), want);
}

/// Occurrences a host gives come in ascending ticks from the latest it gave, across gives: 300
/// and 400, before 450, are dropped, though in the span, and so is 950, outside it.
#[test]
fn a_host_given_tick_before_the_latest_or_outside_the_span_is_dropped() {
    let rec = hosted();
    let p = table(&rec, "marks");
    let mut fold = small(&p);
    let mut first = Given::default();
    first.span = Some(200..700);
    first.occurrences = vec![(0, vec![250, 450, 300])];
    fold.give(first);
    let mut then = Given::default();
    then.occurrences = vec![(0, vec![400, 600, 950])];
    then.done = true;
    fold.give(then);
    to_end(&mut fold, &rec);
    assert_eq!(fold.folded(0), 3);
}

/// G rises at 50 and falls at 60, then its level isn't known from 104 to 110, after which it is
/// high; it falls at 120, rises at 140 and falls at 160. Its rises are 50 and 140 alone: past the
/// gap its edges alternate from high, and its total says so from the start. Around each rise, on
/// columns of 4 ticks to 64, the columns in the gap mark nothing and the one after it is high.
#[test]
fn a_gap_marks_nothing_and_its_end_sets_the_level() {
    let mut w = Writer::new(
        digital_declaration(&["G"], GHZ, "test", 6),
        WriteOptions::default(),
    )
    .unwrap();
    let mut file = w.take_output();
    for t in [50, 60] {
        w.edge(0, t).unwrap();
    }
    w.gap(0, Gap::from((104, 110, true))).unwrap();
    for t in [120, 140, 160] {
        w.edge(0, t).unwrap();
    }
    file.extend(w.take_output());
    file.extend(w.finish(220, &[220], Finish::default()).unwrap().tail);
    let rec = opened(
        file,
        "[[persistence]]\nid = \"g\"\nanchor = \"G:rise\"\naround = \"-8ns..64ns\"\n\
         traces = [{ channel = \"G\" }]\n",
    );
    let p = table(&rec, "g");
    let grid = Grid::new(-8..64, 18, vec![RowGrid::new(0, 3, vec![])]);
    let mut fold = Fold::new(&p, grid).unwrap();
    assert_eq!(
        fold.step(&rec, Budget::occurrences(1), &AtomicBool::new(false))
            .unwrap(),
        Progress::Folded(1)
    );
    assert_eq!(fold.total(0), Some(2));
    to_end(&mut fold, &rec);
    assert_eq!(fold.folded(0), 2);
    let want = vec![
        [vec![0, 0, 2, 2, 2, 1, 1, 1], vec![0; 9], vec![1]].concat(),
        [vec![0, 0, 2, 0, 1, 0, 0, 1], vec![0; 10]].concat(),
        [vec![2, 2, 2, 0, 1, 1, 1], vec![2; 9], vec![1, 1]].concat(),
    ];
    assert_eq!(counts(&fold, 0, 18), want);
}

/// `file` with its footer's header's JSON edited, as tests/unavailable.rs edits one.
fn with_header(file: &[u8], edit: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let t = file.len() - 24;
    let at = u64::from_le_bytes(file[t..t + 8].try_into().unwrap()) as usize;
    let len = u32::from_le_bytes(file[t + 8..t + 12].try_into().unwrap()) as usize;
    let payload = &file[at + 5..at + len - 8];
    let header_len = u32::from_le_bytes(payload[..4].try_into().unwrap()) as usize;
    let mut header: serde_json::Value =
        serde_json::from_slice(&payload[8..8 + header_len]).unwrap();
    edit(&mut header);
    let json = serde_json::to_vec(&header).unwrap();
    let mut new = (json.len() as u32).to_le_bytes().to_vec();
    new.extend_from_slice(&payload[4..8]);
    new.extend_from_slice(&json);
    new.extend_from_slice(&payload[8 + header_len..]);
    let mut out = file[..at].to_vec();
    record::write_footer(
        &mut out,
        0,
        &new,
        escapement_tickwave_format::header::Preamble::stating(&[], &[]),
    );
    out
}

/// D rises every 100 ticks from 50, and U as well; V and W are 1 V while D is high. U and W
/// require a feature this version doesn't know, so they are unavailable, and so is Q, W × V.
/// A trace on any of them folds nothing and an anchor on U has no occurrence, while D's
/// occurrences fold the rest.
fn unavailable() -> Recording {
    let timebase = Ratio::integer(GHZ).unwrap();
    let analog = || DeclaredKind::analog("V".into(), Ratio::integer(1).unwrap(), AnalogCoding::F32);
    let named = |name: &str, kind| {
        DeclaredChannel::new(name.into(), kind).with_source_name(name.to_lowercase())
    };
    let d = Declaration::new(
        timebase,
        vec![
            named("D", DeclaredKind::digital(false)),
            named("U", DeclaredKind::digital(false)),
            named("V", analog()),
            named("W", analog()),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("test".into()),
            timebase,
        )],
    )
    .with_derived(vec![Derived::multiply("Q", "W", "W", "V")])
    .with_overview_shift(6);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    for c in [2, 3] {
        w.run(c, 0, 0).unwrap();
    }
    let high = |t: i64| t >= 50 && (t - 50) % 100 < 30;
    for t in 0..450 {
        if t >= 50 && (t - 50) % 100 == 0 || t >= 80 && (t - 80) % 100 == 0 {
            w.edge(0, t).unwrap();
            w.edge(1, t).unwrap();
        }
        let v = if high(t) { 1.0f32 } else { 0.0 };
        w.sample(2, v).unwrap();
        w.sample(3, v).unwrap();
    }
    let mut file = w.take_output();
    file.extend(w.finish(450, &[450, 450], Finish::default()).unwrap().tail);
    let file = with_header(&file, |h| {
        for c in [1, 3] {
            h["channels"][c]["requires"] = serde_json::json!(["a-later-feature"]);
        }
    });
    let rec = opened(
        file,
        "[[persistence]]\nid = \"traces\"\nanchor = \"D:rise\"\naround = \"-8ns..8ns\"\n\
         scale = \"own\"\ntraces = [{ channel = \"D\" }, { channel = \"U\" }, \
         { channel = \"V\" }, { channel = \"W\" }, { channel = \"Q\" }]\n\n\
         [[persistence]]\nid = \"anchors\"\nanchor = \"D:rise\"\naround = \"-8ns..8ns\"\n\
         traces = [{ channel = \"D\" }, { channel = \"D\", anchor = \"U:rise\" }]\n",
    );
    let kinds: Vec<ChannelKind> = rec.channels().iter().map(|c| c.kind).collect();
    assert_eq!(
        kinds[1..],
        [
            ChannelKind::Unavailable,
            ChannelKind::Analog,
            ChannelKind::Unavailable,
            ChannelKind::Unavailable
        ]
    );
    rec
}

/// Traces on unavailable channels take no row and fold nothing, and the available ones fold as
/// ever.
#[test]
fn a_trace_on_an_unavailable_channel_folds_nothing() {
    let rec = unavailable();
    let p = table(&rec, "traces");
    let unread = |c: usize| rec.channels()[c].kind == ChannelKind::Unavailable;
    let rows = persistence::rows(&p, |c| c == 0, unread);
    assert_eq!(
        rows,
        [
            persistence::Row::Digital { trace: 0 },
            persistence::Row::Analog { traces: vec![2] }
        ]
    );
    let grid = Grid::new(
        -8..8,
        4,
        vec![
            RowGrid::new(0, 3, vec![]),
            RowGrid::new(3, 4, vec![range(0.0, 1.0)]),
        ],
    );
    let mut fold = Fold::new(&p, grid).unwrap();
    to_end(&mut fold, &rec);
    assert_eq!((fold.folded(0), fold.complete()), (4, true));
    let d = vec![vec![0, 0, 4, 4], vec![0, 0, 4, 0], vec![4, 4, 4, 0]];
    assert_eq!(counts(&fold, 0, 4), d);
    for unavailable in [1, 3, 4] {
        assert!(
            fold.counts(unavailable).iter().all(|&n| n == 0),
            "trace {unavailable}"
        );
    }
    assert!(fold.counts(2).iter().any(|&n| n > 0));
}

/// V and W sampled every tick in 70 runs of 10, 2 samples lost before each but the first, so V's
/// breaks are in pages, not the header; W requires a feature this version doesn't know, so Q,
/// V × W, is unavailable though its first operand's list is in pages, which a view reads when
/// first asked. A trace on Q folds nothing, D's rises every 20 ticks folding in batches beside it.
#[test]
fn a_trace_on_a_derived_channel_of_an_unavailable_operand_folds_nothing() {
    let timebase = Ratio::integer(GHZ).unwrap();
    let analog = || DeclaredKind::analog("V".into(), Ratio::integer(1).unwrap(), AnalogCoding::F32);
    let named = |name: &str, kind| {
        DeclaredChannel::new(name.into(), kind).with_source_name(name.to_lowercase())
    };
    let d = Declaration::new(
        timebase,
        vec![
            named("D", DeclaredKind::digital(false)),
            named("V", analog()),
            named("W", analog()),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("test".into()),
            timebase,
        )],
    )
    .with_derived(vec![Derived::multiply("Q", "W", "V", "W")])
    .with_overview_shift(6);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    for t in 0..840 {
        if t % 20 == 10 || t % 20 == 15 {
            w.edge(0, t).unwrap();
        }
        for c in [1, 2] {
            if t % 12 == 0 {
                w.run(c, t, if t == 0 { 0 } else { 2 }).unwrap();
            }
            if t % 12 < 10 {
                w.sample(c, 1.0f32).unwrap();
            }
        }
    }
    let mut file = w.take_output();
    file.extend(w.finish(840, &[840], Finish::default()).unwrap().tail);
    let file = with_header(&file, |h| {
        h["channels"][2]["requires"] = serde_json::json!(["a-later-feature"]);
    });
    let rec = opened(
        file,
        "[[persistence]]\nid = \"q\"\nanchor = \"D:rise\"\naround = \"-8ns..8ns\"\n\
         traces = [{ channel = \"D\" }, { channel = \"Q\" }]\n",
    );
    assert_eq!(rec.channels()[3].kind, ChannelKind::Unavailable);
    let p = table(&rec, "q");
    // Q takes no row.
    let grid = Grid::new(-8..8, 4, vec![RowGrid::new(0, 3, vec![])]);
    let mut fold = Fold::new(&p, grid).unwrap();
    to_end(&mut fold, &rec);
    assert_eq!((fold.folded(0), fold.complete()), (42, true));
    assert!(fold.counts(1).iter().all(|&n| n == 0));
    assert!(fold.counts(0).iter().any(|&n| n > 0));
}

/// An anchor on an unavailable channel has no occurrence; the table's other anchor folds.
#[test]
fn an_anchor_on_an_unavailable_channel_has_no_occurrence() {
    let rec = unavailable();
    let p = table(&rec, "anchors");
    let grid = Grid::new(
        -8..8,
        4,
        vec![RowGrid::new(0, 3, vec![]), RowGrid::new(3, 3, vec![])],
    );
    let mut fold = Fold::new(&p, grid).unwrap();
    to_end(&mut fold, &rec);
    assert_eq!((fold.folded(0), fold.total(0)), (4, Some(4)));
    assert_eq!(
        (fold.folded(1), fold.total(1), fold.complete()),
        (0, Some(0), true)
    );
    assert!(fold.counts(1).iter().all(|&n| n == 0));
}

/// V is 0 V to tick 103, then loses two samples, and is 1 V from 106: one column, from 100 to
/// 108, holds the end of the first run and the start of the second, and takes both runs' values.
/// A kind's anchor its host gives at 100, at 1 MHz.
#[test]
fn a_column_across_a_break_holds_both_runs() {
    let (zero, one) = (vec![0; 104], vec![1; 94]);
    let file = analog_file(&[("V", 1)], &[(0, 0, &[&zero]), (106, 2, &[&one])]);
    let rec = opened(
        file,
        "[[persistence]]\nid = \"mark\"\nanchor = \"#mark\"\naround = \"-8us..8us\"\n\
         traces = [{ channel = \"V\" }]\n",
    );
    let p = table(&rec, "mark");
    let grid = Grid::new(-8..8, 2, vec![RowGrid::new(0, 2, vec![range(0.0, 1.0)])]);
    let mut fold = Fold::new(&p, grid).unwrap();
    let mut given = Given::default();
    given.occurrences = vec![(0, vec![100])];
    given.done = true;
    fold.give(given);
    to_end(&mut fold, &rec);
    assert_eq!(counts(&fold, 0, 2), [[0, 1], [1, 1]]);
}

/// A paint filter keeps D's rises where C is painted `probe`: 50 to 550 but 350, where `other`,
/// later in sidecar order, wins. 450 lies at `other`'s end, outside it, and `other` on D doesn't
/// paint C. Decoded paint beside it: an analysis's `other` under `probe`'s annotation, which
/// wins; `probe` from 600 to 700, so 650 counts; and from 700 to 800 the first analysis's
/// `other`, but at 750 the second's `probe`, which wins. Until the paint is given the fold waits,
/// its total unknown; it folds the rises before what the host has given whole, then the rest
/// once it is done.
#[test]
fn a_paint_filter_keeps_the_occurrences_painted_its_role() {
    let rec = hosted();
    let p = table(&rec, "painted");
    let mut fold = small(&p);
    let mut owed = Needs::default();
    owed.paint = true;
    assert_eq!(fold.needs(), owed);
    assert_eq!(
        waiting_words(&owed, Some("pass 1 of 2")).as_deref(),
        Some("waiting for the decode: pass 1 of 2")
    );
    let cancel = AtomicBool::new(false);
    assert_eq!(
        fold.step(&rec, Budget::occurrences(64), &cancel).unwrap(),
        Progress::Waiting
    );
    assert_eq!(fold.total(0), None);

    let mut given = annotation_given(&rec, &p, 0..1100).unwrap();
    assert_eq!(given.paint.len(), 2);
    let decoded = |span: Range<i64>, role: &str, analysis| PaintSpan {
        span,
        role: role.into(),
        from: PaintFrom::Decoded { analysis },
    };
    given.paint.extend([
        decoded(0..200, "other", 0),
        decoded(600..700, "probe", 0),
        decoded(700..800, "other", 0),
        decoded(740..760, "probe", 1),
    ]);
    given.through = 300;
    given.done = false;
    fold.give(given);
    assert_eq!(
        fold.step(&rec, Budget::occurrences(64), &cancel).unwrap(),
        Progress::Folded(3)
    );
    assert_eq!(
        fold.step(&rec, Budget::occurrences(64), &cancel).unwrap(),
        Progress::Waiting
    );
    let mut rest = Given::default();
    rest.through = 1100;
    rest.done = true;
    fold.give(rest);
    assert_eq!(
        fold.step(&rec, Budget::occurrences(64), &cancel).unwrap(),
        Progress::Folded(4)
    );
    assert_eq!(
        fold.step(&rec, Budget::occurrences(64), &cancel).unwrap(),
        Progress::Complete
    );
    assert_eq!((fold.folded(0), fold.total(0)), (7, Some(7)));
}

/// D rises every 20 ticks, 100,000 times, in blocks of 4 KiB decoded, and a paint filter keeps
/// only its last 10 rises, which the host's paint covers. A step reads at most a few of D's
/// blocks, so `step(_, 1, _)` goes on without folding after a small share of the reads the whole
/// fold makes, a read for each block not yet cached, and later steps reach the 10.
#[test]
fn a_step_reads_a_few_blocks_where_a_paint_filter_leaves_most_out() {
    const RISES: i64 = 100_000;
    let d: Vec<i64> = (0..RISES)
        .flat_map(|k| [20 * k + 10, 20 * k + 20])
        .collect();
    let end = 20 * RISES + 40;
    let declaration = digital_declaration(&["D"], GHZ, "test", 6);
    let options = WriteOptions::default().with_block_bytes(4 << 10);
    let file = digital_file_with(declaration, &[d], end, options);
    let id = Footer::parse_file(&file).unwrap().header.content_id;
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
         [[role]]\nname = \"probe\"\n\n\
         [[persistence]]\nid = \"late\"\nanchor = \"D:rise\"\naround = \"-4ns..4ns\"\n\
         paint = {{ channel = \"D\", role = \"probe\" }}\ntraces = [{{ channel = \"D\" }}]\n"
    );
    let bytes = Counted::new(file);
    let rec = Recording::open(bytes.clone(), Cache::new(64 << 20))
        .unwrap()
        .with_sidecar(&hand, &[])
        .unwrap();
    let p = table(&rec, "late");
    let mut fold = small(&p);
    let mut given = Given::default();
    given.paint = vec![PaintSpan {
        span: 20 * (RISES - 10) + 10..end,
        role: "probe".into(),
        from: PaintFrom::Decoded { analysis: 0 },
    }];
    given.through = end;
    given.done = true;
    fold.give(given);
    bytes.take();
    let cancel = AtomicBool::new(false);
    assert_eq!(
        fold.step(&rec, Budget::occurrences(1), &cancel).unwrap(),
        Progress::Folded(0)
    );
    let first = bytes.take().len();
    let mut steps = 1;
    while fold.step(&rec, Budget::occurrences(1), &cancel).unwrap() != Progress::Complete {
        steps += 1;
        assert!(steps < 1000);
    }
    let all = first + bytes.take().len();
    assert_eq!((fold.folded(0), fold.total(0)), (10, Some(10)));
    assert!(
        first * 4 < all && steps > 8,
        "the first step made {first} of the {all} reads the fold made, in {steps} steps"
    );
}

/// A host gives 200,201 occurrences of a kind's anchor, all but the last before the span. A step
/// examines at most 65,536, so the first three steps go on without folding, the fourth folds
/// the last, and the fifth finds nothing more.
#[test]
fn a_step_examines_a_bounded_number_of_given_occurrences() {
    let rec = hosted();
    let p = table(&rec, "marks");
    let mut fold = small(&p);
    let mut given = Given::default();
    given.span = Some(200..700);
    given.occurrences = vec![(0, (-200_000..200).chain([250]).collect())];
    given.done = true;
    fold.give(given);
    let cancel = AtomicBool::new(false);
    let steps: Vec<Progress> = (0..5)
        .map(|_| fold.step(&rec, Budget::occurrences(1), &cancel).unwrap())
        .collect();
    use Progress::{Complete, Folded};
    assert_eq!(
        steps,
        [Folded(0), Folded(0), Folded(0), Folded(1), Complete]
    );
}

/// D in `n` known spans 100 ticks apart and longer: in each, `edges` edges 10 ticks apart from
/// low, an odd number ending it high, then 20 ticks on; each but the last followed by a gap of
/// 50 ticks, low after it. The last ends the recording.
fn known_spans_of(n: i64, edges: i64, options: WriteOptions) -> Vec<u8> {
    let mut w = Writer::new(digital_declaration(&["D"], GHZ, "test", 6), options).unwrap();
    let mut file = w.take_output();
    let long = 10 * edges + 20;
    let mut base = 0;
    for k in 0..n {
        for j in 1..=edges {
            w.promise(base + 10 * j).unwrap();
            w.edge(0, base + 10 * j).unwrap();
        }
        if k + 1 < n {
            w.gap(0, Gap::from((base + long, base + long + 50, false)))
                .unwrap();
        }
        file.extend(w.take_output());
        base += long + 50;
    }
    let length = base - 50;
    file.extend(w.finish(length, &[length], Finish::default()).unwrap().tail);
    file
}

const RISES_OF_D: &str = "[[persistence]]\nid = \"d\"\nanchor = \"D:rise\"\n\
                          around = \"-4ns..4ns\"\ntraces = [{ channel = \"D\" }]\n";

/// Each of D's 10 known spans holds 10,001 rises over about 5 of its 4 KiB blocks. A step
/// counts the total a known span at a time within its reads, so the first step reads no more
/// of D's blocks than a step reads at most, 8, and the total comes a few steps on, before the
/// fold completes.
#[test]
fn a_total_over_ten_known_spans_comes_before_the_fold_completes() {
    let file = known_spans_of(
        10,
        20_001,
        WriteOptions::default().with_block_bytes(4 << 10),
    );
    let index = Index::of_file(&file).unwrap();
    let blocks: HashSet<u64> = index.blocks[0].iter().map(|b| b.row.offset).collect();
    let id = Footer::parse_file(&file).unwrap().header.content_id;
    let hand =
        format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n{RISES_OF_D}");
    let bytes = Counted::new(file);
    let rec = Recording::open(bytes.clone(), Cache::new(64 << 20))
        .unwrap()
        .with_sidecar(&hand, &[])
        .unwrap();
    let mut fold = small(&table(&rec, "d"));
    let read =
        |reads: Vec<Range<u64>>| (reads.iter()).filter(|r| blocks.contains(&r.start)).count();
    bytes.take();
    let cancel = AtomicBool::new(false);
    assert_eq!(
        fold.step(&rec, Budget::occurrences(1), &cancel).unwrap(),
        Progress::Folded(1)
    );
    let first = read(bytes.take());
    let mut steps = 1;
    while fold.total(0).is_none() {
        assert_eq!(
            fold.step(&rec, Budget::occurrences(1), &cancel).unwrap(),
            Progress::Folded(1)
        );
        steps += 1;
        assert!(steps <= 10, "no total after {steps} steps");
    }
    assert!(!fold.complete());
    assert_eq!(fold.total(0), Some(100_010));
    assert!(
        first <= 8 && blocks.len() > 40,
        "the first step read {first} of D's {} blocks; the total came at step {steps}",
        blocks.len()
    );
    to_end(&mut fold, &rec);
    assert_eq!(fold.folded(0), 100_010);
}

/// Steps a fold of D's rises over `spans` known spans, two rises each, one occurrence a step:
/// the step whose total came first, and whether the fold was complete then.
fn total_comes(spans: i64) -> (u32, bool) {
    let rec = opened(
        known_spans_of(spans, 3, WriteOptions::default()),
        RISES_OF_D,
    );
    let mut fold = small(&table(&rec, "d"));
    let cancel = AtomicBool::new(false);
    let mut came = None;
    for step in 1.. {
        let progress = fold.step(&rec, Budget::occurrences(1), &cancel).unwrap();
        if came.is_none() && fold.total(0).is_some() {
            came = Some((step, fold.complete()));
        }
        if progress == Progress::Complete {
            break;
        }
    }
    assert_eq!(fold.total(0), Some(2 * spans as u64));
    came.unwrap()
}

/// Up to 1,024 known spans in the span, a step counts two, and the total comes at step 512 of
/// a fold of 2,048; past that it waits for the fold to complete.
#[test]
fn past_1024_known_spans_a_total_waits_for_the_fold_to_complete() {
    assert_eq!(total_comes(1024), (512, false));
    let (step, complete) = total_comes(1025);
    assert!(
        complete,
        "past 1,024 known spans the total came at step {step}"
    );
}

/// D's 4,199 gaps fill a page of 4,096 and part of another. A span from inside known span 4,000
/// to inside 4,199 crosses from one page to the next, and its total counts each known span's
/// rises from its own level: one in the first, two in each of 198, one in the last.
#[test]
fn a_total_counts_each_known_span_across_a_page_of_gaps() {
    let rec = opened(
        known_spans_of(4200, 3, WriteOptions::default()),
        &format!("{RISES_OF_D}span = \"400015ns..419925ns\"\n"),
    );
    let mut fold = small(&table(&rec, "d"));
    let cancel = AtomicBool::new(false);
    while fold.total(0).is_none() {
        assert_eq!(
            fold.step(&rec, Budget::occurrences(1), &cancel).unwrap(),
            Progress::Folded(1)
        );
    }
    assert!(!fold.complete());
    assert_eq!(fold.total(0), Some(398));
    to_end(&mut fold, &rec);
    assert_eq!(fold.folded(0), 398);
}

/// E's 600 known spans hold no edge, so its anchor, counted first, completes in the first step
/// and stops counting there. D's anchor, of one known span, has its total in the second step,
/// long before its 101 rises are folded one a step.
#[test]
fn an_anchor_that_completes_stops_counting_its_total() {
    let mut w = Writer::new(
        digital_declaration(&["D", "E"], GHZ, "test", 6),
        WriteOptions::default(),
    )
    .unwrap();
    let mut file = w.take_output();
    for t in 1..=201 {
        w.edge(0, 10 * t).unwrap();
    }
    for k in 0..599 {
        w.gap(1, Gap::from((100 * k + 20, 100 * k + 100, false)))
            .unwrap();
    }
    file.extend(w.take_output());
    let length = 100 * 599 + 20;
    file.extend(
        w.finish(length, &[length, length], Finish::default())
            .unwrap()
            .tail,
    );
    let rec = opened(
        file,
        "[[persistence]]\nid = \"t\"\nanchor = \"E:rise\"\naround = \"-4ns..4ns\"\n\
         traces = [{ channel = \"E\" }, { channel = \"D\", anchor = \"D:rise\" }]\n",
    );
    let p = table(&rec, "t");
    let grid = Grid::new(-4..4, 4, vec![RowGrid::new(0, 3, vec![]); 2]);
    let mut fold = Fold::new(&p, grid).unwrap();
    let cancel = AtomicBool::new(false);
    for _ in 0..2 {
        assert_eq!(
            fold.step(&rec, Budget::occurrences(1), &cancel).unwrap(),
            Progress::Folded(1)
        );
    }
    assert_eq!((fold.total(0), fold.total(1)), (Some(0), Some(101)));
    assert!(!fold.complete());
}

/// A decoded item's anchor owes the decode, in the waiting words before the host has the
/// decode's own.
#[test]
fn a_decoded_anchor_waits_for_the_decode() {
    let rec = hosted();
    let p = table(&rec, "transfers");
    let mut fold = small(&p);
    let mut owed = Needs::default();
    owed.anchors = vec![0];
    owed.decoded = true;
    assert_eq!(fold.needs(), owed);
    assert_eq!(
        waiting_words(&fold.needs(), None).as_deref(),
        Some("waiting for the decode")
    );
    let mut given = Given::default();
    given.occurrences = vec![(0, vec![250])];
    given.done = true;
    fold.give(given);
    to_end(&mut fold, &rec);
    assert_eq!(fold.folded(0), 1);
}

/// D toggles every 2 ticks to 9998, where it rises and stays high; V is 0 V but 5 V at 9999; A
/// rises at 11,000. Around it, from −2 µs to 2 µs, D holds 500 edges and V 4000 samples. On 4
/// columns D passes 64 edges a column and reads the overview, whose buckets don't move with the
/// occurrence: the 64-tick bucket from 9984 holds edges, so the column from 10,000 is busy, where
/// D's edges leave it high. On 8 columns it reads its edges. V passes 64 samples a column on 4
/// columns and reads the overview's ranges, which take the 5 V into the column from 10,000; on 64
/// columns it reads its samples, and the column from 10,000 holds 0 V alone.
#[test]
fn a_window_too_dense_to_read_exactly_reads_the_overview() {
    let d: Vec<i64> = (1..=4999).map(|i| 2 * i).collect();
    let v = |t: i64| if t == 9999 { 5.0 } else { 0.0 };
    let file = written(
        &[
            ("D", Data::Edges(&d)),
            ("A", Data::Edges(&[11_000])),
            ("V", Data::Volts(1, &v)),
        ],
        14_000,
    );
    let rec = opened(
        file,
        "[[persistence]]\nid = \"dense\"\nanchor = \"A:rise\"\naround = \"-2us..2us\"\n\
         traces = [{ channel = \"D\" }, { channel = \"V\" }]\n",
    );
    let p = table(&rec, "dense");
    let folded = |columns: u32| {
        let rows = vec![
            RowGrid::new(0, 3, vec![]),
            RowGrid::new(3, 5, vec![range(0.0, 5.0)]),
        ];
        let mut fold = Fold::new(&p, Grid::new(-2000..2000, columns, rows)).unwrap();
        to_end(&mut fold, &rec);
        assert_eq!(fold.folded(0), 1);
        fold
    };
    let four = folded(4);
    let d4 = vec![vec![1, 1, 1, 1], vec![1, 1, 0, 0], vec![1, 1, 0, 0]];
    assert_eq!(counts(&four, 0, 4), d4);
    let v4 = [vec![vec![1, 1, 0, 0]; 4], vec![vec![1, 1, 1, 1]]].concat();
    assert_eq!(counts(&four, 1, 4), v4);

    let eight = folded(8);
    let d8 = vec![vec![1; 8], runs(1, 2, 0, 6), runs(1, 2, 0, 6)];
    assert_eq!(counts(&eight, 0, 8), d8);

    // Column 15 is [9937.5, 10,000), holding 5 V; column 16 from 10,000 holds 0 V.
    let wide = folded(64);
    let v64 = counts(&wide, 1, 64);
    assert_eq!((v64[0][15], v64[0][16], v64[4][16]), (1, 0, 1));
}

/// The grids a fold refuses, each in words.
#[test]
fn a_fold_refuses_a_grid_it_cant_count_into() {
    let (_, p) = together("shared");
    let refused = |grid: Grid| match Fold::new(&p, grid) {
        Err(Error::Grid(why)) => why,
        Err(other) => panic!("{other}"),
        Ok(_) => panic!("taken"),
    };
    let two = |values| vec![RowGrid::new(0, 3, vec![]), RowGrid::new(3, 4, values)];
    let ranges = vec![range(0.0, 1.0), range(0.0, 2.0)];
    assert_eq!(
        refused(Grid::new(-8..8, 0, two(ranges.clone()))),
        "it has no column"
    );
    assert_eq!(
        refused(Grid::new(8..8, 4, two(ranges.clone()))),
        "its window 8..8 holds no tick"
    );
    assert_eq!(
        refused(Grid::new(-8..8, 4, vec![RowGrid::new(0, 3, vec![])])),
        "the table's rows are 2, the grid's 1"
    );
    assert_eq!(
        refused(Grid::new(-8..8, 4, two(vec![range(0.0, 1.0)]))),
        "row 1's traces are 2, its value ranges 1"
    );
    // A's and B's counts each cover the analog row: 4,096 columns, D's row 3 pixel rows and the
    // analog row 2,046, take 4,096 × 4,095 pixels; a row more, 4,096 × 4,097, passes 2^24.
    let tall = |h: u32| {
        let rows = vec![
            RowGrid::new(0, 3, vec![]),
            RowGrid::new(3, h, ranges.clone()),
        ];
        Grid::new(-8..8, 4096, rows)
    };
    assert!(Fold::new(&p, tall(2046)).is_ok());
    assert_eq!(
        refused(tall(2047)),
        "16,781,312 pixels over its traces, past 16,777,216"
    );
    // One trace's 4,096 by 4,096 is 2^24 exactly, the most a fold takes.
    let rec = hosted();
    let one = table(&rec, "marks");
    let square = |h: u32| Grid::new(-4..4, 4096, vec![RowGrid::new(0, h, vec![])]);
    assert!(Fold::new(&one, square(4096)).is_ok());
    assert!(matches!(Fold::new(&one, square(4097)), Err(Error::Grid(_))));
    assert_eq!(persistence::PIXELS_AT_MOST, 1 << 24);
}

/// A fold whose cancel flag is raised stops at its next step.
#[test]
fn a_cancelled_fold_stops() {
    let (rec, p) = together("own");
    let mut fold = Fold::new(&p, together_grid(&p, 4)).unwrap();
    let cancel = AtomicBool::new(true);
    assert!(matches!(
        fold.step(&rec, Budget::occurrences(64), &cancel),
        Err(Error::Cancelled)
    ));
    assert_eq!(fold.folded(0), 0);
}

/// R rises once, at 1,001, and V takes `v`, sampled every `every` ticks; the table folds V about
/// the rise over `around`, ticks either side as "-Nns..Mns".
fn once(every: i64, v: &dyn Fn(i64) -> f32, around: Range<i64>) -> (Recording, Persistence) {
    let file = written(
        &[("R", Data::Edges(&[1001])), ("V", Data::Volts(every, v))],
        3000,
    );
    let rec = opened(
        file,
        &format!(
            "[[persistence]]\nid = \"v\"\nanchor = \"R:rise\"\naround = \"{}ns..{}ns\"\n\
             traces = [{{ channel = \"V\" }}]\n",
            around.start, around.end
        ),
    );
    let p = table(&rec, "v");
    (rec, p)
}

/// V's values over the window about R's rise, on `columns` columns, `given` its row's range:
/// the fold's, and the overlaid row's fit over the same ticks, V alone in it.
fn fitted_both(
    rec: &Recording,
    p: &Persistence,
    around: Range<i64>,
    columns: u32,
    given: Option<ValueRange>,
) -> (Option<ValueRange>, Option<ValueRange>) {
    let grid = Grid::new(
        around.clone(),
        columns,
        vec![RowGrid::new(0, 4, vec![given])],
    );
    let mut fold = Fold::new(p, grid).unwrap();
    to_end(&mut fold, rec);
    assert_eq!(fold.folded(0), 1);
    let mut q = Query::new(1001 + around.start..1001 + around.end, columns);
    q.channels = vec![1];
    let a = rec.query(&q, &AtomicBool::new(false)).unwrap();
    let Drawn::Analog { fit, .. } = &a.channels[0] else {
        panic!("V isn't analog")
    };
    let fit = fit.map(|(lo, hi)| ValueRange { lo, hi });
    let row = overlay::ranges(OverlayScale::Own, &[fit]);
    (fold.values(0), row[0])
}

/// The values a trace takes over the window, from every occurrence and past its row's range,
/// fit it where an overlaid row's fit would: V climbs 1 V each occurrence, from 1 V to 3.5 V, its
/// row given 0 to 0.5 V.
#[test]
fn an_analog_traces_values_come_from_every_occurrence_past_its_rows_range() {
    let r = [101, 131, 1101, 1131, 2101, 2131];
    let v = |t: i64| 1.0 + (t / 1000) as f32 + 0.5 * f32::from(t % 1000 >= 101 && t % 1000 < 131);
    let file = written(&[("R", Data::Edges(&r)), ("V", Data::Volts(1, &v))], 3000);
    let rec = opened(
        file,
        "[[persistence]]\nid = \"v\"\nanchor = \"R:rise\"\naround = \"-8ns..8ns\"\n\
         traces = [{ channel = \"R\" }, { channel = \"V\" }]\n",
    );
    let p = table(&rec, "v");
    let rows = vec![
        RowGrid::new(0, 3, vec![]),
        RowGrid::new(3, 4, vec![range(0.0, 0.5)]),
    ];
    let mut fold = Fold::new(&p, Grid::new(-8..8, 16, rows)).unwrap();
    assert_eq!(fold.values(1), None);
    to_end(&mut fold, &rec);
    assert_eq!(fold.folded(0), 3);
    // 1 V before the first rise to 3.5 V after the last; none of it on the row's range.
    assert_eq!(fold.values(1), range(1.0, 3.5));
    assert!(fold.counts(1).iter().all(|&n| n == 0));
    // A digital trace and no trace have none.
    assert_eq!((fold.values(0), fold.values(2)), (None, None));
}

/// A flat signal, which a host's range can't be laid out on, and a host that gives no range yet,
/// still give the values to fit: nothing counted, the values taken. A signal of NaN alone gives
/// none.
#[test]
fn a_trace_on_a_range_it_cant_be_drawn_on_still_gives_its_values() {
    let (rec, p) = once(1, &|_| 1.5, -8..8);
    for given in [range(1.5, 1.5), range(2.0, 1.0), range(f64::NAN, 1.0), None] {
        let grid = Grid::new(-8..8, 16, vec![RowGrid::new(0, 4, vec![given])]);
        let mut fold = Fold::new(&p, grid).unwrap();
        to_end(&mut fold, &rec);
        assert_eq!(fold.values(0), range(1.5, 1.5), "{given:?}");
        assert!(fold.counts(0).iter().all(|&n| n == 0), "{given:?}");
    }
    let (rec, p) = once(1, &|_| f32::NAN, -8..8);
    let grid = Grid::new(-8..8, 16, vec![RowGrid::new(0, 4, vec![range(0.0, 1.0)])]);
    let mut fold = Fold::new(&p, grid).unwrap();
    to_end(&mut fold, &rec);
    assert_eq!(fold.folded(0), 1);
    assert_eq!(fold.values(0), None);
}

/// The fold's values and the overlaid row's fit agree over the same window: through a line,
/// where V's samples every 2 ticks fall either side of the window's ends, the line crossing each,
/// and a NaN among them; through columns from samples, more than the window has columns; and
/// through the overview, a window too dense to read exactly.
#[test]
fn a_traces_values_are_the_overlaid_rows_fit_over_the_same_window() {
    // The window from −10 to 8 ns about 1,001, 991 to 1,009, holds the samples 992 to 1,008: 1.5 V
    // at 992 up 0.25 V a sample but 9 V at 994, and NaN at 1,000, which breaks the line. It crosses
    // 991 halfway from −3 V at 990 to 1.5 V, at −0.75 V, and 1,009 halfway from 5.5 V at 1,008 to
    // 20 V at 1,010, at 12.75 V. 988's −10 V is drawn only before the window.
    let v = |t: i64| match t {
        988 => -10.0,
        990 => -3.0,
        994 => 9.0,
        1000 => f32::NAN,
        1010 => 20.0,
        _ => 1.0 + 0.25 * (t - 990) as f32,
    };
    let (rec, p) = once(2, &v, -10..8);
    let (values, fit) = fitted_both(&rec, &p, -10..8, 64, range(0.0, 2.0));
    assert_eq!(values, fit);
    assert_eq!(values, range(-0.75, 12.75));
    // From 992 to 1,010, the line meets the window's ends at samples: 1.5 V and 20 V.
    let (rec, p) = once(2, &v, -9..9);
    let (values, fit) = fitted_both(&rec, &p, -9..9, 64, range(0.0, 2.0));
    assert_eq!(values, fit);
    assert_eq!(values, range(1.5, 20.0));

    // Through columns: 400 samples on 16 columns.
    let wave = |t: i64| ((t as f32) / 17.0).sin() * (1.0 + (t % 7) as f32);
    let (rec, p) = once(1, &wave, -200..200);
    let (values, fit) = fitted_both(&rec, &p, -200..200, 16, range(-1.0, 1.0));
    assert!(values.is_some());
    assert_eq!(values, fit);

    // Through the overview: a window of 2,000 samples on 4 columns, past what a column reads
    // exactly.
    let spike = |t: i64| {
        if t == 1500 {
            5.0
        } else if t == 600 {
            -2.0
        } else {
            0.0
        }
    };
    let (rec, p) = once(1, &spike, -2000..2000);
    let (values, fit) = fitted_both(&rec, &p, -1000..1000, 4, range(0.0, 1.0));
    assert_eq!(values, fit);
    assert_eq!(values, range(-2.0, 5.0));
}

/// D rises every 10 ticks, 400 times, and A rings around it, a sample a tick, so the windows of
/// neighbouring rises overlap and a batch holds many. Table "line" folds D and A around D's
/// rises through a line, 16 samples on 64 columns; "columns" folds A through columns, 32 on 8.
fn budgeted() -> Recording {
    let d: Vec<i64> = (0..800).map(|k| 10 + 5 * k).collect();
    let a = |t: i64| ((t as f32) / 3.0).sin() * (1.0 + (t % 13) as f32 / 8.0);
    let file = written(&[("D", Data::Edges(&d)), ("A", Data::Volts(1, &a))], 4020);
    opened(
        file,
        "[[persistence]]\nid = \"line\"\nanchor = \"D:rise\"\naround = \"-8ns..8ns\"\n\
         traces = [{ channel = \"D\" }, { channel = \"A\" }]\n\n\
         [[persistence]]\nid = \"columns\"\nanchor = \"D:rise\"\naround = \"-16ns..16ns\"\n\
         traces = [{ channel = \"A\" }]\n",
    )
}

/// `id`'s grid: "line" D's row 3 pixels high and A's 16, on 64 columns; "columns" A's row 16
/// high, on 8.
fn budgeted_grid(id: &str) -> Grid {
    match id {
        "line" => Grid::new(
            -8..8,
            64,
            vec![
                RowGrid::new(0, 3, vec![]),
                RowGrid::new(3, 16, vec![range(-2.5, 2.5)]),
            ],
        ),
        _ => Grid::new(
            -16..16,
            8,
            vec![RowGrid::new(0, 16, vec![range(-2.5, 2.5)])],
        ),
    }
}

/// Table `id` folded to its end under `budget`, each step's progress.
fn folded_under(rec: &Recording, id: &str, budget: Budget) -> (Fold, Vec<Progress>) {
    let mut fold = Fold::new(&table(rec, id), budgeted_grid(id)).unwrap();
    let cancel = AtomicBool::new(false);
    let mut steps = Vec::new();
    while steps.last() != Some(&Progress::Complete) {
        assert!(steps.len() < 10_000, "the fold never completed");
        steps.push(fold.step(rec, budget, &cancel).unwrap());
    }
    (fold, steps)
}

/// The same occurrences fold into the same counts and values whatever the budget: a digital row
/// and an analog line, and analog columns, folded with no bound and with one pixel a step, which
/// stops each step after its first batch of one occurrence.
#[test]
fn a_fold_counts_the_same_whatever_its_budget() {
    let rec = budgeted();
    for (id, traces) in [("line", 2), ("columns", 1)] {
        let (whole, wide) = folded_under(&rec, id, Budget::occurrences(u64::MAX));
        let narrow = Budget::occurrences(u64::MAX).pixels(1);
        let (bit, steps) = folded_under(&rec, id, narrow);
        assert_eq!(whole.folded(0), 400, "{id}");
        assert_eq!(bit.folded(0), 400, "{id}");
        assert!(wide.len() < 10, "{id}: {} steps", wide.len());
        assert!(steps.len() > 400, "{id}: {} steps", steps.len());
        for k in 0..traces {
            assert!(whole.counts(k).iter().any(|&n| n > 0), "{id} {k}");
            assert_eq!(whole.counts(k), bit.counts(k), "{id} trace {k}'s counts");
            assert_eq!(whole.values(k), bit.values(k), "{id} trace {k}'s values");
        }
    }
}

/// A budget of 0 occurrences, or of 0 pixels, still folds one occurrence a step: every step folds
/// at least one until the fold completes.
#[test]
fn a_zero_budget_still_folds_an_occurrence_a_step() {
    let rec = budgeted();
    let cancel = AtomicBool::new(false);
    for budget in [
        Budget::occurrences(0),
        Budget::occurrences(u64::MAX).pixels(0),
    ] {
        let mut fold = Fold::new(&table(&rec, "line"), budgeted_grid("line")).unwrap();
        for _ in 0..400 {
            let step = fold.step(&rec, budget, &cancel).unwrap();
            assert!(
                matches!(step, Progress::Folded(n) if n >= 1),
                "{budget:?} folded none: {step:?} at {}",
                fold.folded(0)
            );
        }
        let last = fold.step(&rec, budget, &cancel).unwrap();
        assert_eq!(
            (last, fold.folded(0)),
            (Progress::Complete, 400),
            "{budget:?}"
        );
    }
}

/// R rises every 100 ticks from 1,000, ten times, and V, a sample a tick, is 1 V but 9 V four
/// ticks outside each window of −32 to 32. Each window holds 64 samples, `ITEMS_A_COLUMN` on one
/// column: no more than a column reads exactly, two short of it with a sample either side. Folded
/// alone or in batches, each occurrence is drawn from its samples, so the counts and values agree;
/// from the overview, whose buckets reach the 9 V samples, they wouldn't.
#[test]
fn an_occurrence_at_the_overviews_threshold_folds_alike_alone_and_in_a_batch() {
    let r: Vec<i64> = (0..10)
        .flat_map(|k| [1000 + 100 * k, 1050 + 100 * k])
        .collect();
    let v = |t: i64| match (t - 1000).rem_euclid(100) {
        36 | 64 => 9.0,
        _ => 1.0,
    };
    let file = written(&[("R", Data::Edges(&r)), ("V", Data::Volts(1, &v))], 3000);
    let rec = opened(
        file,
        "[[persistence]]\nid = \"v\"\nanchor = \"R:rise\"\naround = \"-32ns..32ns\"\n\
         traces = [{ channel = \"V\" }]\n",
    );
    let p = table(&rec, "v");
    let grid = || {
        Grid::new(
            -32..32,
            1,
            vec![RowGrid::new(0, 16, vec![range(0.0, 10.0)])],
        )
    };
    let cancel = AtomicBool::new(false);
    let fold_under = |budget: Budget| {
        let mut fold = Fold::new(&p, grid()).unwrap();
        while fold.step(&rec, budget, &cancel).unwrap() != Progress::Complete {}
        assert_eq!(fold.folded(0), 10);
        fold
    };
    let alone = fold_under(Budget::occurrences(1));
    let batched = fold_under(Budget::occurrences(u64::MAX));
    assert_eq!(batched.values(0), range(1.0, 1.0), "from the samples");
    assert_eq!(alone.values(0), batched.values(0));
    assert_eq!(alone.counts(0), batched.counts(0));
}
