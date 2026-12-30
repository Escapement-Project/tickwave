//! Where an analog channel's data ends in a recording that states kept spans (FORMAT.md, "Gaps"):
//! its last sample's time, and the samples lost after it, reach the kept `to` at most, live and
//! finished, for everything drawn from them. And where the samples lost before its first start:
//! at the kept `from` at the earliest.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, IntCoding, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::{Kept, Offset, Ratio, Shaping};
use escapement_tickwave_format::writer::{WriteOptions, Writer};
use escapement_tickwave_view::cursor::{AnalogCursor, Budget, Seen};
use escapement_tickwave_view::persistence::{self, Fold, Grid, Progress, RowGrid};
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::{Cache, Drawn, Query, Recording, probe};

mod common;
use common::{kept_file, open};

static NEVER: AtomicBool = AtomicBool::new(false);

/// Each analog channel, and where its data ends.
const ENDS: [(&str, i64); 8] = [
    ("V", 30_003),
    ("I", 30_003),
    ("F", 23_432),
    ("H", 19_988),
    ("L", 3_000),
    ("E", 2_995),
    ("B", 9_045),
    ("P", 30_003),
];

/// Each loss a cursor gave: its ticks on the axis, and the samples lost.
fn losses(seen: &[Seen]) -> Vec<(i64, i64, u64)> {
    (seen.iter())
        .filter_map(|s| match s {
            Seen::Lost {
                axis,
                to_axis,
                count,
                ..
            } => Some((*axis, *to_axis, *count)),
            _ => None,
        })
        .collect()
}

#[test]
fn an_analog_channels_data_ends_at_its_kept_spans_end() {
    let rec = open(&kept_file());
    for (name, end) in ENDS {
        let c = rec.channel(name).unwrap();
        assert_eq!(rec.known(c).unwrap().end(), end, "{name}");
        // A window with fewer samples than columns, which draws each one.
        let mut q = Query::new(end - 20..end + 20, 200);
        q.channels = vec![c];
        let a = rec.query(&q, &NEVER).unwrap();
        let Drawn::Analog { samples, .. } = &a.channels[0] else {
            panic!("{name} is analog")
        };
        assert_eq!(samples.as_ref().unwrap().last().unwrap().end, end, "{name}");
        assert!(
            probe::value_at(&rec, c, end - 1, &NEVER).unwrap().is_some(),
            "{name}"
        );
        assert_eq!(
            probe::value_at(&rec, c, end, &NEVER).unwrap(),
            None,
            "{name}"
        );
    }
    assert_eq!(rec.extent(), Some(0..40_000));
}

/// A merge of a short analog capture and a longer digital one shows both to their ends.
#[test]
fn a_digital_channel_with_a_kept_span_reaches_past_the_last_sample() {
    let mut w = lost_before(10, None);
    w.edge(1, 900).unwrap();
    let mut file = w.take_output();
    file.extend(w.finish(1_000, &[1_000], Default::default()).unwrap().tail);
    // V runs from 106 to 906.
    assert_eq!(open(&file).extent(), Some(0..1_000));
}

/// Logic 2's export of a capture whose analog buffer filled first, say: V has 400 ticks of samples and D
/// goes on to 1,000. A view that follows it while it's written stays at the last sample.
#[test]
fn a_finished_recording_reaches_past_the_last_sample_to_its_digital_channels_end() {
    let hz = Ratio::integer(1_000_000_000).unwrap();
    let int = AnalogCoding::Int(IntCoding::new(8, false));
    let v = DeclaredKind::analog("V".into(), Ratio::integer(10).unwrap(), int);
    let d = Declaration::new(
        hz,
        vec![
            DeclaredChannel::new("V".into(), v),
            DeclaredChannel::new("D".into(), DeclaredKind::digital(false)),
        ],
        vec![SourceHeader::new(SourceFormat::Other("synth".into()), hz)],
    );
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    w.run(0, 0, 0).unwrap();
    for i in 0..40u64 {
        w.sample(0, i).unwrap();
    }
    w.edge(1, 900).unwrap();
    w.flush(1_000).unwrap();
    let (snapshot, mut file) = (w.snapshot(), w.take_output());
    let live = Recording::live(snapshot, Arc::new(file.clone()), Cache::new(1 << 20)).unwrap();
    assert_eq!(live.extent(), Some(0..400));
    file.extend(w.finish(1_000, &[1_000], Default::default()).unwrap().tail);
    assert_eq!(open(&file).extent(), Some(0..1_000));
}

/// L's four lost, 3,000 to 3,040, are lost up to 3,015; E's one, from 3,000, lies past its 2,995.
#[test]
fn samples_lost_after_the_last_are_lost_to_the_kept_spans_end() {
    let rec = open(&kept_file());
    for (name, drawn, seen) in [
        ("L", Some(3_000..3_015), Some((3_000, 3_015, 4))),
        ("E", None, None),
    ] {
        let c = rec.channel(name).unwrap();
        let mut q = Query::new(2_900..3_100, 200);
        q.channels = vec![c];
        let a = rec.query(&q, &NEVER).unwrap();
        let Drawn::Analog { lost, .. } = &a.channels[0] else {
            panic!("{name} is analog")
        };
        assert_eq!(*lost, Vec::from_iter(drawn), "{name}");

        let mut cur = AnalogCursor::seek(&rec, c, 2_980, &NEVER).unwrap();
        let mut out = Vec::new();
        cur.next(&rec, 40_000, &Budget::LARGE, &NEVER, &mut out)
            .unwrap();
        assert_eq!(losses(&out), Vec::from_iter(seen), "{name}");
    }
}

/// V, u8 codes every 10 ticks of a source each of whose ticks is 2 of the axis's, moved 3 of them
/// later: 40 samples from `phase` past tick 50, three lost before them, kept `from` to 450. With
/// D, digital, over the axis's 1,000 ticks.
fn lost_before(from: i64, phase: Option<Ratio>) -> Writer {
    let shaping = |from, to| Shaping::default().with_kept(Some(Kept { from, to }));
    let source = |hz| {
        let hz = Ratio::integer(hz).unwrap();
        SourceHeader::new(SourceFormat::Other("synth".into()), hz)
    };
    let int = AnalogCoding::Int(IntCoding::new(8, false));
    let kind = DeclaredKind::analog("V".into(), Ratio::integer(10).unwrap(), int);
    let moved = shaping(from, 450).with_offset(Some(Offset::new(3, Offset::DELAY.into())));
    let mut v = DeclaredChannel::new("V".into(), kind.with_phase(phase)).with_shaping(moved);
    v.source = 1;
    let d = DeclaredChannel::new("D".into(), DeclaredKind::digital(false));
    let d = Declaration::new(
        Ratio::integer(1_000_000_000).unwrap(),
        vec![v, d.with_shaping(shaping(0, 1_000))],
        vec![source(1_000_000_000), source(500_000_000)],
    );
    let mut w = Writer::new(d.with_overview_shift(4), WriteOptions::default()).unwrap();
    w.run(0, 50, 3).unwrap();
    for i in 0..40u64 {
        w.sample(0, i).unwrap();
    }
    w
}

/// Source tick `s` of V lies at 2 (s + 3) on the axis: its first sample at 106, and the three lost
/// before it from 46, or from half a source tick later, 47, at a phase of a half.
#[test]
fn samples_lost_before_the_first_are_lost_from_the_kept_spans_start() {
    let half = Ratio::new(1, 2);
    for (from, phase, lost) in [
        (10, None, Some(46..106)),
        (35, None, Some(76..106)),
        // Wholly before the kept span, which starts at the first sample.
        (50, None, None),
        (10, half, Some(47..107)),
        // The half tick before the first sample is all that is kept of them.
        (50, half, Some(106..107)),
    ] {
        let what = format!("kept from {from}, phase {phase:?}");
        let mut w = lost_before(from, phase);
        #[cfg(feature = "live")]
        let live = {
            w.flush(1_000).unwrap();
            Some((w.snapshot(), w.take_output()))
        };
        #[cfg(not(feature = "live"))]
        let live: Option<((), Vec<u8>)> = None;
        let mut file = live.as_ref().map(|l| l.1.clone()).unwrap_or_default();
        file.extend(w.take_output());
        file.extend(w.finish(1_000, &[1_000], Default::default()).unwrap().tail);
        let mut recs = vec![open(&file)];
        #[cfg(feature = "live")]
        recs.extend(live.map(|(snapshot, written)| {
            Recording::live(snapshot, Arc::new(written), Cache::new(1 << 20)).unwrap()
        }));

        let first = if phase.is_some() { 107 } else { 106 };
        for rec in &recs {
            // A column a tick.
            let mut q = Query::new(0..200, 200);
            q.channels = vec![0];
            let a = rec.query(&q, &NEVER).unwrap();
            let Drawn::Analog {
                lost: drawn,
                columns,
                ..
            } = &a.channels[0]
            else {
                panic!("V is analog")
            };
            assert_eq!(*drawn, Vec::from_iter(lost.clone()), "{what}");
            let pale: Vec<i64> = (0..a.grid.count)
                .filter(|&k| columns.pale[k])
                .map(|k| (a.grid.x0 + k as f64 * a.grid.per) as i64)
                .collect();
            let want: Vec<i64> = lost.clone().into_iter().flatten().collect();
            assert_eq!(pale, want, "{what}");
        }

        // A cursor started at or before the loss gives it, and one started past its start doesn't.
        let start = lost.as_ref().map_or(first, |l| l.start);
        for (at, given) in [(0, true), (start, true), (start + 1, false)] {
            let mut cur = AnalogCursor::seek(&recs[0], 0, at, &NEVER).unwrap();
            let mut out = Vec::new();
            cur.next(&recs[0], 1_000, &Budget::LARGE, &NEVER, &mut out)
                .unwrap();
            let want = lost.clone().filter(|_| given).map(|l| (l.start, l.end, 3));
            assert_eq!(losses(&out), Vec::from_iter(want), "{what}, from {at}");
        }
    }
}

/// While it is written, a recording ends its channels where the finished file does; the samples
/// lost after a last one are stated when it finishes.
#[cfg(feature = "live")]
#[test]
fn a_live_recordings_channels_end_at_their_kept_spans_ends() {
    let mut w = common::kept_cases();
    w.flush(40_000).unwrap();
    let snapshot = w.snapshot();
    let live = Recording::live(snapshot, Arc::new(w.take_output()), Cache::new(1 << 20)).unwrap();
    for (name, end) in ENDS {
        let c = live.channel(name).unwrap();
        assert_eq!(live.known(c).unwrap().end(), end, "{name}");
    }
}

/// D rises at 30,005, two ticks past V's kept span and inside what would be its last sample's
/// time. Around it, two of four columns of 1,500 ticks hold V, read from its overview: the two
/// from the rise on hold none of it.
#[test]
fn a_persistence_fold_marks_no_column_past_the_kept_spans_end() {
    let file = kept_file();
    let id = Footer::parse_file(&file).unwrap().header.content_id;
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n[[persistence]]\n\
         id = \"v\"\nanchor = \"D:rise\"\naround = \"-3us..3us\"\n\
         traces = [{{ channel = \"V\" }}]\n"
    );
    let rec = Recording::open(Arc::new(file), Cache::new(1 << 24))
        .unwrap()
        .with_sidecar(&hand, &[])
        .unwrap();
    let table = rec.persistences().unwrap().remove(0);
    let row = RowGrid::new(
        0,
        1,
        vec![Some(ValueRange {
            lo: 0.0,
            hi: 1_000.0,
        })],
    );
    let mut fold = Fold::new(&table, Grid::new(-3_000..3_000, 4, vec![row])).unwrap();
    let budget = persistence::Budget::occurrences(16);
    while fold.step(&rec, budget, &NEVER).unwrap() != Progress::Complete {}
    assert_eq!(fold.counts(0), [1, 1, 0, 0]);
}
