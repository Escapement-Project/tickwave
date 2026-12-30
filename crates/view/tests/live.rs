//! A live recording against the same file finished where the live one ends, after every op of
//! the format crate's live.rs sequence, and against its bytes repaired after a flush.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, Exact, IntCoding,
    SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::{Gap, Ratio};
use escapement_tickwave_format::repair::repair;
use escapement_tickwave_format::snapshot::Snapshot;
use escapement_tickwave_format::writer::{Bundle, Finish, Threads, WriteOptions, Writer};
use escapement_tickwave_view::spans::ChannelPlace;
use escapement_tickwave_view::{Answer, Cache, Drawn, Query, Recording};

/// What a recorder pushes, in order.
#[derive(Clone, Debug)]
enum Op {
    Run(i64, u64),
    Pair(u64, u64),
    Edge(i64),
    Gap(Gap),
    Flush(i64),
    Mark(i64),
}

/// format/tests/live.rs's session: V, I and P as verge has them, at a pair every 10 ticks, and
/// DIO0, with a pulse at tick 0, a gap, a loss and a pause, and flushes.
fn session() -> (Declaration, Vec<Op>) {
    let timebase = Ratio::integer(96_000_000).unwrap();
    let int = |den| AnalogCoding::Int(IntCoding::new(32, false).with_scale(Exact::new(1, den)));
    let analog = |name: &str, coding| {
        DeclaredChannel::new(
            name.into(),
            DeclaredKind::analog("V".into(), Ratio::integer(10).unwrap(), coding)
                .with_significant(Some(4)),
        )
    };
    let d = Declaration::new(
        timebase,
        vec![
            analog("V", int(1000)),
            analog("I", int(1_000_000_000)),
            DeclaredChannel::new("DIO0".into(), DeclaredKind::digital(false))
                .with_source_name("dio0".into()),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("verge-energy".into()),
            timebase,
        )],
    )
    .with_derived(vec![Derived::multiply("P", "W", "I", "V")])
    .with_overview_shift(4);
    let mut ops = vec![Op::Run(0, 0), Op::Edge(0), Op::Edge(0)];
    let mut index = 0u64;
    let mut pairs = |ops: &mut Vec<Op>, n: u64| {
        for _ in 0..n {
            ops.push(Op::Pair(3300 + index % 5, 1_000_000 + index * 37));
            index += 1;
        }
    };
    pairs(&mut ops, 7);
    ops.push(Op::Edge(65));
    ops.push(Op::Mark(66));
    pairs(&mut ops, 5);
    ops.push(Op::Flush(125));
    ops.push(Op::Gap(Gap {
        from: 120,
        to: 160,
        level: true,
    }));
    ops.push(Op::Run(160, 4));
    pairs(&mut ops, 9);
    ops.push(Op::Edge(245));
    ops.push(Op::Edge(245));
    ops.push(Op::Flush(250));
    ops.push(Op::Run(400, 0));
    pairs(&mut ops, 30);
    ops.push(Op::Mark(500));
    ops.push(Op::Edge(695));
    pairs(&mut ops, 2);
    (d, ops)
}

fn apply(w: &mut Writer, op: &Op) {
    match *op {
        Op::Run(t, lost) => {
            w.run(0, t, lost).unwrap();
            w.run(1, t, lost).unwrap();
        }
        Op::Pair(v, i) => {
            w.sample(0, v).unwrap();
            w.sample(1, i).unwrap();
        }
        Op::Edge(t) => w.edge(2, t).unwrap(),
        Op::Gap(g) => w.gap(2, g).unwrap(),
        Op::Flush(t) => w.flush(t).unwrap(),
        Op::Mark(t) => {
            let serde_json::Value::Object(m) =
                serde_json::json!({"id": format!("marker/{t}"), "start": t, "kind": "marker"})
            else {
                unreachable!()
            };
            w.annotation("verge", m).unwrap();
        }
    }
}

fn query(window: std::ops::Range<i64>, columns: u32) -> Query {
    let mut query = Query::new(window, columns);
    query.channels = vec![0, 1, 2, 3];
    query
}

/// Columns of `a` and `b` equal, those that end by `upto` where it is given.
fn same_columns(
    a: &Drawn,
    b: &Drawn,
    grid: &escapement_tickwave_view::columns::Grid,
    upto: Option<i64>,
    at: &str,
) {
    let ends = |k: usize| grid.x0 + (k + 1) as f64 * grid.per;
    let keep = |k: usize| upto.is_none_or(|u| ends(k) <= u as f64);
    match (a, b) {
        (Drawn::Analog { columns: x, .. }, Drawn::Analog { columns: y, .. }) => {
            for k in (0..grid.count).filter(|&k| keep(k)) {
                assert_eq!(
                    (
                        x.min[k].to_bits(),
                        x.max[k].to_bits(),
                        x.joined[k],
                        x.pale[k]
                    ),
                    (
                        y.min[k].to_bits(),
                        y.max[k].to_bits(),
                        y.joined[k],
                        y.pale[k]
                    ),
                    "{at}, column {k}"
                );
            }
        }
        (Drawn::Digital { columns: x, .. }, Drawn::Digital { columns: y, .. }) => {
            for k in (0..grid.count).filter(|&k| keep(k)) {
                assert_eq!(
                    (x.state[k], x.at[k].to_bits()),
                    (y.state[k], y.at[k].to_bits()),
                    "{at}, column {k}"
                );
            }
        }
        _ => panic!("{at}: different kinds"),
    }
}

#[test]
fn a_live_recording_reads_as_the_same_file_finished_where_it_ends() {
    let (d, ops) = session();
    let cancel = AtomicBool::new(false);
    let mut compared = 0;
    for (block_bytes, threads) in [
        (64, Threads::Caller),
        (64, Threads::Pool),
        (1 << 20, Threads::Caller),
    ] {
        let options = WriteOptions::default()
            .with_level(3)
            .with_block_bytes(block_bytes)
            .with_threads(threads)
            .with_promise_with_items(true);
        for n in 0..ops.len() {
            let at = format!("{block_bytes} {threads:?}, after op {n} ({:?})", ops[n]);
            let mut w = Writer::new(d.clone(), options.clone()).unwrap();
            let mut file = w.take_output();
            for op in &ops[..=n] {
                apply(&mut w, op);
            }
            let snapshot = w.snapshot();
            file.extend(w.take_output());
            // Where each channel's finest level's settled buckets end.
            let settled: Vec<i64> = (0..d.channels.len() + d.derived.len())
                .map(|o| {
                    let l = &snapshot.overview(o).unwrap().levels[0];
                    ((l.held.first + l.held.buckets()) as i64) << l.shift
                })
                .collect();
            let live =
                Recording::live(snapshot, Arc::new(file.clone()), Cache::new(1 << 20)).unwrap();
            let length = live.length();
            if length == 0 {
                continue;
            }
            // The same writes, finished at the live recording's length.
            let mut f = Writer::new(d.clone(), options.clone()).unwrap();
            let mut finished_file = f.take_output();
            for op in &ops[..=n] {
                apply(&mut f, op);
            }
            finished_file.extend(f.take_output());
            let finish = Finish::default().with_bundle(Some(Bundle::generated("rec".into())));
            let Ok(ChannelPlace::Digital { end, .. }) = live.known(2) else {
                panic!("DIO0 is digital")
            };
            assert!(
                (length - 1..=length).contains(&end),
                "{at}: {end} of {length}"
            );
            finished_file.extend(f.finish(length, &[end], finish).unwrap().tail);
            let finished = Recording::open(Arc::new(finished_file), Cache::new(1 << 20)).unwrap();
            assert_eq!(finished.length(), length, "{at}");

            // A finished file drops what a recorder marked at or past its length. Its arrivals
            // number its parts' lines, so only their order is the same.
            let all = live.markers(i64::MIN..i64::MAX, None, usize::MAX).entries;
            let kept: Vec<_> = all
                .iter()
                .filter(|m| m.cursor.tick < length)
                .map(|m| &m.annotation)
                .collect();
            assert_eq!(
                finished
                    .markers(i64::MIN..i64::MAX, None, usize::MAX)
                    .entries
                    .iter()
                    .map(|m| &m.annotation)
                    .collect::<Vec<_>>(),
                kept,
                "{at}"
            );
            if kept.len() == all.len() {
                assert_eq!(finished.extent(), widened(&live, &finished), "{at}");
            }
            for (c, (x, y)) in live.channels().iter().zip(finished.channels()).enumerate() {
                assert_eq!(x, y, "{at}, channel {c}");
                assert_eq!(
                    (live.lost(c), live.gaps(c) >= finished.gaps(c)),
                    (finished.lost(c), true),
                    "{at}"
                );
            }

            let mut intervals = vec![(0, length), (-5, length + 5)];
            for a in (0..length).step_by(7) {
                for w in [1, 5, 13, 40, 200] {
                    intervals.push((a, a + w));
                }
            }
            for (a, b) in intervals {
                assert_eq!(
                    live.statistics(a..b, &cancel).unwrap(),
                    finished.statistics(a..b, &cancel).unwrap(),
                    "{at}, statistics {a}..{b}"
                );
            }

            // A tick a column and finer: every sample, the same in both.
            for (window, columns) in [
                (0..length, length as u32),
                (length / 3..2 * length / 3 + 1, 50),
            ] {
                let (x, y) = (
                    live.query(&query(window.clone(), columns), &cancel)
                        .unwrap(),
                    finished
                        .query(&query(window.clone(), columns), &cancel)
                        .unwrap(),
                );
                assert_eq!(x.grid, y.grid);
                for (c, (p, q)) in x.channels.iter().zip(&y.channels).enumerate() {
                    same_columns(
                        p,
                        q,
                        &x.grid,
                        None,
                        &format!("{at}, {window:?}, channel {c}"),
                    );
                    if let (
                        Drawn::Analog {
                            samples: s,
                            lost: l,
                            fit: f,
                            ..
                        },
                        Drawn::Analog {
                            samples: t,
                            lost: m,
                            fit: g,
                            ..
                        },
                    ) = (p, q)
                    {
                        assert_eq!((s, l, f), (t, m, g), "{at}, {window:?}, channel {c}");
                    }
                }
                compared += 1;
            }
            // From the overview, where the live level holds the buckets: past them the live view
            // reads its samples, which a column can show finer than a bucket does.
            for columns in [2, 3, 5] {
                let q = query(0..length, columns);
                let (x, y) = (
                    live.query(&q, &cancel).unwrap(),
                    finished.query(&q, &cancel).unwrap(),
                );
                if x.grid.per < 16.0 {
                    continue;
                }
                for (c, (p, r)) in x.channels.iter().zip(&y.channels).enumerate() {
                    same_columns(
                        p,
                        r,
                        &x.grid,
                        Some(settled[c]),
                        &format!("{at}, {columns} columns, channel {c}"),
                    );
                }
                compared += 1;
            }
        }
    }
    assert!(compared > 150, "{compared}");
}

#[test]
fn a_long_live_recording_reads_the_levels_the_file_finished_there_keeps() {
    // 10,000 pairs over 100,000 ticks, finest level 2^4: a file that long keeps 2^4 and 2^8 (391
    // buckets), and its writer holds 2^12 as well. Zoomed out to 5,000 ticks a column, the live
    // view reads 2^8 as the finished file does, not 2^12, whose buckets reach across columns.
    let (d, _) = session();
    let options = WriteOptions::default()
        .with_level(1)
        .with_block_bytes(1 << 12);
    let write = |w: &mut Writer| {
        w.run(0, 0, 0).unwrap();
        w.run(1, 0, 0).unwrap();
        for i in 0..10_000u64 {
            if i % 1000 == 999 {
                w.flush(i as i64 * 10 - 5).unwrap();
            }
            w.sample(0, 3300 + i % 7).unwrap();
            w.sample(1, 1_000_000 + i * 37).unwrap();
        }
    };
    let mut w = Writer::new(d.clone(), options.clone()).unwrap();
    let mut file = w.take_output();
    write(&mut w);
    let snapshot = w.snapshot();
    file.extend(w.take_output());
    let finest = &snapshot.overview(1).unwrap().levels[0];
    let settled = ((finest.held.first + finest.held.buckets()) as i64) << finest.shift;
    let live = Recording::live(snapshot, Arc::new(file), Cache::new(1 << 20)).unwrap();
    let length = live.length();
    let mut f = Writer::new(d, options).unwrap();
    let mut finished_file = f.take_output();
    write(&mut f);
    finished_file.extend(f.take_output());
    finished_file.extend(f.finish(length, &[length], Finish::default()).unwrap().tail);
    let finished = Recording::open(Arc::new(finished_file), Cache::new(1 << 20)).unwrap();
    let cancel = AtomicBool::new(false);
    let q = query(0..length, 20);
    let (x, y) = (
        live.query(&q, &cancel).unwrap(),
        finished.query(&q, &cancel).unwrap(),
    );
    assert!(
        x.grid.per > 4096.0 && settled > 90_000,
        "{} {settled}",
        x.grid.per
    );
    same_columns(&x.channels[1], &y.channels[1], &x.grid, Some(settled), "I");
}

/// A file a writer still appends to, as a recorder's is on disk: reads see what it holds now.
struct Growing(std::sync::Mutex<Vec<u8>>);

impl escapement_tickwave_view::Bytes for Growing {
    fn size(&self) -> std::io::Result<u64> {
        Ok(self.0.lock().unwrap().len() as u64)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        let file = self.0.lock().unwrap();
        let at = offset as usize;
        buf.copy_from_slice(&file[at..at + buf.len()]);
        Ok(())
    }
}

#[test]
fn one_recording_updated_with_each_snapshot_reads_as_one_made_from_it() {
    let (d, mut ops) = session();
    // A mark that comes after a later one, and one past the data, which widens the extent.
    ops.extend([Op::Mark(30), Op::Mark(5_000)]);
    let cancel = AtomicBool::new(false);
    for (block_bytes, threads) in [
        (64, Threads::Caller),
        (64, Threads::Pool),
        (1 << 20, Threads::Caller),
    ] {
        let options = WriteOptions::default()
            .with_level(3)
            .with_block_bytes(block_bytes)
            .with_threads(threads)
            .with_promise_with_items(true);
        let mut w = Writer::new(d.clone(), options).unwrap();
        let file = Arc::new(Growing(std::sync::Mutex::new(w.take_output())));
        let mut updated: Option<Recording> = None;
        for (n, op) in ops.iter().enumerate() {
            let at = format!("{block_bytes} {threads:?}, after op {n} ({op:?})");
            apply(&mut w, op);
            let snapshot = w.snapshot();
            file.0.lock().unwrap().extend(w.take_output());
            let fresh =
                Recording::live(snapshot.clone(), file.clone(), Cache::new(1 << 20)).unwrap();
            match &mut updated {
                None => {
                    updated =
                        Some(Recording::live(snapshot, file.clone(), Cache::new(1 << 20)).unwrap())
                }
                Some(u) => u.update(snapshot).unwrap(),
            }
            let u = updated.as_ref().unwrap();
            assert_eq!(
                (u.length(), u.extent(), u.channels()),
                (fresh.length(), fresh.extent(), fresh.channels()),
                "{at}"
            );
            for c in 0..u.channels().len() {
                assert_eq!(
                    (u.lost(c), u.gaps(c)),
                    (fresh.lost(c), fresh.gaps(c)),
                    "{at}"
                );
            }
            assert_eq!(
                u.markers(i64::MIN..i64::MAX, None, usize::MAX),
                fresh.markers(i64::MIN..i64::MAX, None, usize::MAX),
                "{at}"
            );
            // Both go through one update, so the marks also against the ops: in order of their
            // ticks, then of their arrival, and inside the extent. One generator's arrivals
            // follow the order its writer took them in.
            let mut marks: Vec<i64> = ops[..=n]
                .iter()
                .filter_map(|op| match op {
                    Op::Mark(t) => Some(*t),
                    _ => None,
                })
                .collect();
            marks.sort_unstable();
            let entries = u.markers(i64::MIN..i64::MAX, None, usize::MAX).entries;
            let got: Vec<i64> = entries.iter().map(|m| m.cursor.tick).collect();
            assert_eq!(got, marks, "{at}");
            assert!(
                entries.windows(2).all(|w| w[0].cursor < w[1].cursor),
                "{at}: cursors in order, each its own"
            );
            if let (Some(extent), Some(&last)) = (u.extent(), marks.iter().max()) {
                assert!(
                    extent.end > last && extent.start <= marks[0],
                    "{at}: {extent:?}"
                );
            }
            let length = u.length();
            if length == 0 {
                continue;
            }
            for window in [0..length, length / 3..length, -5..length + 5] {
                let mut q = query(window.clone(), 16);
                q.statistics = vec![window.clone()];
                // Each names the recording it is from.
                let want = fresh.query(&q, &cancel).unwrap();
                let mut got = u.query(&q, &cancel).unwrap();
                got.revision = want.revision;
                assert_eq!(got, want, "{at}, {window:?}");
            }
        }
    }
}

/// `Growing`, whose reads fail while `fail` is set, as a file on a drive that went away does.
struct Failing {
    file: Growing,
    fail: AtomicBool,
}

impl escapement_tickwave_view::Bytes for Failing {
    fn size(&self) -> std::io::Result<u64> {
        self.file.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        match self.fail.load(Ordering::Relaxed) {
            true => Err(std::io::Error::other("the drive went away")),
            false => self.file.read_at(offset, buf),
        }
    }
}

/// `got` reads as `want`: its length, extent, channels, losses, gaps and markers, and its answers
/// over the whole and part of it.
fn reads_as(got: &Recording, want: &Recording, at: &str) {
    assert_eq!(
        (got.length(), got.extent(), got.channels()),
        (want.length(), want.extent(), want.channels()),
        "{at}"
    );
    for c in 0..got.channels().len() {
        assert_eq!(
            (got.lost(c), got.gaps(c)),
            (want.lost(c), want.gaps(c)),
            "{at}, channel {c}"
        );
    }
    let all = |r: &Recording| r.markers(i64::MIN..i64::MAX, None, usize::MAX);
    assert_eq!(all(got), all(want), "{at}");
    let cancel = AtomicBool::new(false);
    let length = want.length();
    for window in [0..length, length / 3..length, -5..length + 5] {
        let mut q = query(window.clone(), 16);
        q.statistics = vec![window.clone()];
        let w = want.query(&q, &cancel).unwrap();
        let mut g = got.query(&q, &cancel).unwrap();
        g.revision = w.revision;
        assert_eq!(g, w, "{at}, {window:?}");
    }
}

/// A failed update leaves the recording as it was, and the next update reads as a recording
/// made from its snapshot. Each snapshot holds a closed block not yet written, which an update
/// takes from the tables where the snapshot before held it too; the update reads the parts
/// written since, after all else it reads, and fails there.
#[test]
fn an_update_whose_reads_fail_leaves_the_recording_as_it_was() {
    let (d, ops) = session();
    // 12 KiB blocks take two calls each to compress, so a snapshot can hold one closed.
    let options = WriteOptions::default()
        .with_level(3)
        .with_block_bytes(12 << 10)
        .with_promise_with_items(true);
    let mut w = Writer::new(d, options).unwrap();
    let file = Arc::new(Failing {
        file: Growing(std::sync::Mutex::new(w.take_output())),
        fail: AtomicBool::new(false),
    });
    let grow = |w: &mut Writer| file.file.0.lock().unwrap().extend(w.take_output());
    let closed = |s: &Snapshot| (0..2).find(|&c| s.channel(c).unwrap().unwritten.len() > 1);
    // Pairs to the next snapshot holding a closed block not yet written, other than `but`'s.
    let waiting = |w: &mut Writer, but: Option<&Snapshot>| {
        for _ in 0..100_000 {
            apply(w, &Op::Pair(3300, 1_000_000));
            let s = w.snapshot();
            let first = |s: &Snapshot| closed(s).map(|c| s.channel(c).unwrap().unwritten[0].head);
            if closed(&s).is_some() && but.is_none_or(|b| first(b) != first(&s)) {
                return s;
            }
        }
        panic!("no block closed");
    };
    // The session to its second flush, past its gap, runs and a marker.
    let flushes: Vec<usize> = (ops.iter().enumerate())
        .filter(|(_, op)| matches!(op, Op::Flush(_)))
        .map(|(i, _)| i)
        .collect();
    ops[..=flushes[1]].iter().for_each(|op| apply(&mut w, op));
    let before = waiting(&mut w, None);
    grow(&mut w);
    // Markers 4 KB each, so 64 KiB parts of them are written.
    let label = "x".repeat(4000);
    for i in 0..40 {
        let serde_json::Value::Object(m) = serde_json::json!({
            "id": format!("long/{i}"), "start": 600 + i, "kind": "marker", "label": label
        }) else {
            unreachable!()
        };
        w.annotation("verge", m).unwrap();
    }
    let after = waiting(&mut w, Some(&before));
    grow(&mut w);
    assert!(after.part_count() > before.part_count(), "parts written");
    let cache = || Cache::new(1 << 20);
    let mut live = Recording::live(before.clone(), file.clone(), cache()).unwrap();
    file.fail.store(true, Ordering::Relaxed);
    assert!(live.update(after.clone()).is_err(), "a read fails");
    file.fail.store(false, Ordering::Relaxed);
    let was = Recording::live(before, file.clone(), cache()).unwrap();
    reads_as(&live, &was, "after the update that failed");
    live.update(after.clone()).unwrap();
    let now = Recording::live(after, file.clone(), cache()).unwrap();
    assert!(now.length() > was.length());
    reads_as(&live, &now, "after the next");
}

#[test]
fn markers_read_a_snapshot_at_a_time_are_those_read_whole() {
    // Generators a and b, two lines of a to one of b. a's lines are 4 KB, so its part's 64 KiB
    // fills every 16 lines; b's too for its first 33, then about 110. A part cut from b's lines
    // moves a's later lines to a later row, and a's lines coming back before b's move b's; once
    // b's are short, a's new lines take the row b's had and hold more bytes than were read of
    // b's. Spread compression keeps a cut part waiting a few calls. After each call, the markers
    // of the recording updated with every snapshot are those of one made live from it.
    let (d, _) = session();
    let options = WriteOptions::default()
        .with_level(3)
        .with_block_bytes(64)
        .with_promise_with_items(true);
    let mut w = Writer::new(d, options).unwrap();
    let file = Arc::new(Growing(std::sync::Mutex::new(w.take_output())));
    w.run(0, 0, 0).unwrap();
    w.run(1, 0, 0).unwrap();
    let (long, short) = ("x".repeat(4000), "y".repeat(50));
    let mut updated: Option<Recording> = None;
    // Each generator's last part not yet written, as (row, lines), at the snapshot before.
    let mut last: BTreeMap<String, (u64, String)> = BTreeMap::new();
    let (mut grew, mut moved, mut taken, mut queued, mut written) = (0, 0, 0, 0, 0);
    let mut marks = 0;
    for i in 0..160u64 {
        for call in 0..2 {
            if call == 0 {
                let source = if i % 3 == 2 { "b" } else { "a" };
                let label = if source == "b" && i >= 100 {
                    &short
                } else {
                    &long
                };
                let serde_json::Value::Object(m) = serde_json::json!({
                    "id": format!("{source}/{i}"), "start": i * 10, "kind": "marker", "label": label
                }) else {
                    unreachable!()
                };
                w.annotation(source, m).unwrap();
                marks += 1;
            } else {
                w.sample(0, 3300u64).unwrap();
                w.sample(1, 1_000_000u64).unwrap();
            }
            let snapshot = w.snapshot();
            file.0.lock().unwrap().extend(w.take_output());
            let at = format!("annotation {i}, call {call}");

            let unwritten = snapshot.unwritten_parts().unwrap();
            let rows = snapshot.part_count()..;
            written = written.max(snapshot.part_count());
            queued += unwritten
                .iter()
                .filter(|p| p.lines.len() >= escapement_tickwave_format::writer::PART_TARGET)
                .count();
            let mut now = BTreeMap::new();
            for (row, part) in rows.zip(&unwritten) {
                now.insert(part.source.clone(), (row, part.lines.clone()));
            }
            for (source, (row, lines)) in &now {
                if let Some((r, l)) = last.get(source)
                    && lines.starts_with(l.as_str())
                {
                    if r == row {
                        grew += usize::from(lines.len() > l.len());
                    } else {
                        moved += 1;
                    }
                }
                taken += last
                    .iter()
                    .filter(|(s, (r, l))| *s != source && r == row && l.len() <= lines.len())
                    .count();
            }
            last = now;

            let fresh =
                Recording::live(snapshot.clone(), file.clone(), Cache::new(1 << 20)).unwrap();
            match &mut updated {
                None => {
                    updated =
                        Some(Recording::live(snapshot, file.clone(), Cache::new(1 << 20)).unwrap())
                }
                Some(u) => u.update(snapshot).unwrap(),
            }
            let u = updated.as_ref().unwrap();
            let got = u.markers(i64::MIN..i64::MAX, None, usize::MAX);
            assert_eq!(got.entries.len(), marks, "{at}");
            assert_eq!(
                got,
                fresh.markers(i64::MIN..i64::MAX, None, usize::MAX),
                "{at}"
            );
        }
    }
    // The cases the rule is for, each met: a part's lines read on from where the last update
    // left them; a part whose lines keep on but whose row moved; a row another generator's part
    // held, with no fewer bytes; a part waiting to be written; parts in the file.
    assert!(
        grew > 100 && moved > 0 && taken > 0 && queued > 0 && written > 4,
        "grew {grew}, moved {moved}, taken {taken}, queued {queued}, written {written}"
    );
}

#[test]
fn a_long_recording_updated_with_each_snapshot_reads_as_one_made_from_it() {
    // 70,000 pairs, a pair a finest bucket, alike from 20,000 to 60,000, so a level's run of
    // alike overview blocks grows from one snapshot to the next; 64 KiB blocks, which take
    // several calls to compress, so a snapshot taken just after a flush closes one holds it
    // not yet written.
    let (mut d, _) = session();
    for c in &mut d.channels[..2] {
        if let DeclaredKind::Analog { period, .. } = &mut c.data {
            *period = Ratio::integer(16).unwrap();
        }
    }
    let options = WriteOptions::default()
        .with_level(1)
        .with_block_bytes(1 << 16)
        .with_promise_with_items(true);
    let mut w = Writer::new(d, options).unwrap();
    let file = Arc::new(Growing(std::sync::Mutex::new(w.take_output())));
    w.run(0, 0, 0).unwrap();
    w.run(1, 0, 0).unwrap();
    let cancel = AtomicBool::new(false);
    let mut updated: Option<Recording> = None;
    let (mut unwritten, mut runs) = (0, 0);
    for i in 0..70_000u64 {
        if i % 5000 == 0 {
            w.edge(2, i as i64 * 16).unwrap();
        }
        if i % 1000 == 999 {
            w.flush(i as i64 * 16 - 5).unwrap();
        }
        let x = if (20_000..60_000).contains(&i) {
            0
        } else {
            i * 7 % 13
        };
        w.sample(0, 3300 + x).unwrap();
        w.sample(1, 1_000_000 + x * 37).unwrap();
        // Each pair for a while from each flush, where blocks close and wait to be compressed.
        if (i + 1) % 1000 >= 12 {
            continue;
        }
        let snapshot = w.snapshot();
        file.0.lock().unwrap().extend(w.take_output());
        unwritten += (0..2)
            .filter(|&c| snapshot.channel(c).unwrap().unwritten.len() > 1)
            .count();
        runs += snapshot
            .overview(1)
            .unwrap()
            .levels
            .iter()
            .filter(|l| l.in_blocks && l.run.as_ref().is_some_and(|r| r.n > 1))
            .count();
        let fresh = Recording::live(snapshot.clone(), file.clone(), Cache::new(1 << 20)).unwrap();
        match &mut updated {
            None => {
                updated =
                    Some(Recording::live(snapshot, file.clone(), Cache::new(1 << 20)).unwrap())
            }
            Some(u) => u.update(snapshot).unwrap(),
        }
        let u = updated.as_ref().unwrap();
        let length = u.length();
        // The whole of it from the strip, and the end, where the blocks not yet written are,
        // from each level in blocks: 4,000 ticks a column from 2^8, 100 from 2^4.
        for (window, columns) in [
            (0..length, 20),
            (length - 400_000..length, 100),
            (length - 20_000..length, 200),
        ] {
            let q = query(window.clone(), columns);
            let want = fresh.query(&q, &cancel).unwrap();
            let mut got = u.query(&q, &cancel).unwrap();
            got.revision = want.revision;
            assert_eq!(got, want, "after pair {i}, {window:?} in {columns} columns");
        }
    }
    assert!(
        unwritten > 10 && runs > 100,
        "{unwritten} channels held a closed block not yet written, {runs} levels a run"
    );
}

/// `file`, cut off where its writer has got to, repaired as FORMAT.md's "Repairing a cut-off
/// file" has it.
fn repaired(file: &[u8]) -> Recording {
    let r = repair(file, 3).unwrap();
    let whole = [&file[..r.keep as usize], &r.tail].concat();
    Recording::open(Arc::new(whole), Cache::new(1 << 20)).unwrap()
}

/// The extent of `live` widened by what `finished`, the same finished where it ends, knows of its digital
/// channels.
fn widened(live: &Recording, finished: &Recording) -> Option<Range<i64>> {
    let known = (0..live.channels().len()).filter_map(|c| match finished.known(c) {
        Ok(ChannelPlace::Digital { start, end, .. }) => Some(start..end),
        _ => None,
    });
    (live.extent().into_iter().chain(known)).reduce(|a, b| a.start.min(b.start)..a.end.max(b.end))
}

/// `live` and its file repaired: the same length, and the same answer to `q`, over the extent where
/// that is the same too.
fn as_repaired(live: &Recording, file: &[u8], q: &Query, at: &str) {
    let fixed = repaired(file);
    let cancel = AtomicBool::new(false);
    assert_eq!(
        (live.length(), widened(live, &fixed)),
        (fixed.length(), fixed.extent()),
        "{at}"
    );
    let mut want = fixed.query(q, &cancel).unwrap();
    let mut got = live.query(q, &cancel).unwrap();
    got.revision = want.revision;
    if live.extent() != fixed.extent() {
        for a in [&mut got, &mut want] {
            (a.extent, a.strip, a.fallbacks) = (None, None, Vec::new());
        }
    }
    assert_eq!(got, want, "{at}");
}

/// DIO0 to DIO3 alone, each low at first, on a 96 MHz axis: a probe's digital stream.
fn dio() -> Declaration {
    let timebase = Ratio::integer(96_000_000).unwrap();
    let line = |n: usize| {
        DeclaredChannel::new(format!("DIO{n}"), DeclaredKind::digital(false))
            .with_source_name(format!("dio{n}"))
    };
    Declaration::new(
        timebase,
        (0..4).map(line).collect(),
        vec![SourceHeader::new(
            SourceFormat::Other("verge-probe".into()),
            timebase,
        )],
    )
    .with_overview_shift(16)
}

/// What a graph following DIO0 to DIO3 asks: an aligned window 64,000,000 ticks wide in 1,000
/// columns, ending at `end`, and each lane's columns over the extent.
fn lanes(end: i64) -> Query {
    let mut q = Query::new(end - 64_000_000..end, 1000);
    q.channels = vec![0, 1, 2, 3];
    q.fallbacks = (0..4).map(|c| (c, 500)).collect();
    q.aligned = true;
    q
}

/// `got`, extended from `held`, is `want`, a fresh query's answer, but for the fallbacks an extend
/// keeps from the answer it extends (`Recording::extend`; tests/extend.rs holds them to its rule).
fn extended_as(got: &Answer, held: &Answer, want: &Answer, at: &str) {
    let unfallen = |a: &Answer| {
        let mut a = a.clone();
        a.fallbacks.clear();
        a
    };
    assert_eq!(unfallen(got), unfallen(want), "{at}");
    for (i, x) in got.fallbacks.iter().enumerate() {
        let kept = held
            .fallbacks
            .get(i)
            .is_some_and(|h| (&x.extent, &x.grid, &x.channel) == (&h.extent, &h.grid, &h.channel));
        assert!(x == &want.fallbacks[i] || kept, "{at}, fallback {i}");
    }
}

#[test]
fn a_heartbeat_moves_a_digital_recording_on_to_its_promise() {
    // verge-probe's dio_stream (seed 3, every line, a block a message) as verge read it: edges
    // to a flush at 76,032,366; a heartbeat's flush at 90,740,577 with nothing new before it;
    // then a loss on DIO2 reported once it has ended, from before the heartbeat.
    let (edges, beat) = (76_032_366, 90_740_577);
    let lost = Gap {
        from: 88_000_000,
        to: 95_000_000,
        level: false,
    };
    let options = WriteOptions::default().with_level(3).with_block_bytes(64);
    let mut w = Writer::new(dio(), options).unwrap();
    let file = Arc::new(Growing(std::sync::Mutex::new(w.take_output())));
    let take = |w: &mut Writer| {
        let s = w.snapshot();
        file.0.lock().unwrap().extend(w.take_output());
        s
    };
    let bytes = || file.0.lock().unwrap().clone();
    let cancel = AtomicBool::new(false);
    for k in 1..2000 {
        w.edge(k as usize % 4, k * 37_987).unwrap();
    }
    w.flush(edges).unwrap();
    // DIO1 promised on past the others, so its promise doesn't say it changes where the
    // length grows from: the length's growth has to.
    w.promise_channel(1, 100_000_000).unwrap();
    let mut live = Recording::live(take(&mut w), file.clone(), Cache::new(1 << 20)).unwrap();
    assert_eq!(live.extent(), Some(0..edges));
    as_repaired(&live, &bytes(), &lanes(edges), "after the edges");
    let asked = lanes(edges);
    let held = live.query(&asked, &cancel).unwrap();

    w.flush(beat).unwrap();
    live.update(take(&mut w)).unwrap();
    assert_eq!((live.length(), live.extent()), (beat, Some(0..beat)));
    as_repaired(&live, &bytes(), &lanes(beat), "after the heartbeat");
    // The old length falls inside a column, which a column a tick wide would hide.
    let q = lanes(beat);
    assert_ne!(edges % 64_000, 0);
    let extended = live.extend(&held, &asked, &q, &cancel).unwrap();
    let extended = extended.expect("the heartbeat's answer extends the edges'");
    let fresh = live.query(&q, &cancel).unwrap();
    extended_as(&extended, &held, &fresh, "after the heartbeat");
    let held = extended;

    // A late gap changes DIO2 from its start, before the length the heartbeat gave.
    w.gap(2, lost).unwrap();
    live.update(take(&mut w)).unwrap();
    let end = live.extent().unwrap().end;
    assert!(end >= beat, "{end}");
    let (asked, q) = (q, lanes(end));
    let extended = live.extend(&held, &asked, &q, &cancel).unwrap();
    let extended = extended.expect("the loss's answer extends the heartbeat's");
    let fresh = live.query(&q, &cancel).unwrap();
    extended_as(&extended, &held, &fresh, "after the loss");
    let Drawn::Digital { gaps, .. } = &extended.channels[2] else {
        panic!("DIO2 is digital")
    };
    assert_eq!(gaps.first().map(|g| g.start), Some(lost.from));

    // A flush at the loss's end leaves its record to come after the known-through record, so
    // a repair there doesn't hold it; a tick later it is in.
    w.flush(lost.to + 1).unwrap();
    live.update(take(&mut w)).unwrap();
    assert_eq!(live.length(), lost.to + 1);
    as_repaired(
        &live,
        &bytes(),
        &lanes(lost.to + 1),
        "flushed after the loss",
    );
}

/// Each channel's blocks go as far as they go: with no flush, one behind the others is known to its
/// own promise, as its file repaired has it, and not to the length at the level it had last.
#[test]
fn a_channel_behind_the_others_is_known_to_its_own_promise() {
    let options = WriteOptions::default().with_level(3).with_block_bytes(1);
    let mut w = Writer::new(dio(), options).unwrap();
    let file = Arc::new(Growing(std::sync::Mutex::new(w.take_output())));
    let cancel = AtomicBool::new(false);
    let mut at = [0i64; 4];
    let mut live: Option<Recording> = None;
    let mut held: Option<(Query, Answer)> = None;
    // In buckets of the finest level: inside one, the live view reads the edges and a finished file
    // the bucket. DIO3 has nothing yet, then no edge.
    let bucket = 1 << 16;
    for (c, to) in [
        (0, 610 * bucket),
        (1, 229 * bucket),
        (2, 595 * bucket),
        (1, 427 * bucket),
        (0, 1068 * bucket),
        (1, 1068 * bucket),
        (3, 763 * bucket),
    ] {
        let step = format!("DIO{c} to {to}");
        // An odd count, so that the level held past them would be high.
        for k in 1..=299 {
            let edge = at[c] + (to - at[c]) * k / 300;
            if c != 3 {
                w.edge(c, edge).unwrap();
            }
        }
        w.promise_channel(c, to).unwrap();
        at[c] = to;
        let snapshot = w.snapshot();
        file.0.lock().unwrap().extend(w.take_output());
        let live = match &mut live {
            Some(live) => {
                live.update(snapshot).unwrap();
                live
            }
            none => {
                none.insert(Recording::live(snapshot, file.clone(), Cache::new(1 << 20)).unwrap())
            }
        };
        let bytes = file.0.lock().unwrap().clone();
        let q = lanes(1068 * bucket);
        if c != 3 {
            as_repaired(live, &bytes, &q, &step);
        }
        let ends = [0, 1, 2, 3].map(|c| match live.known(c) {
            Ok(ChannelPlace::Digital { end, .. }) => end,
            _ => panic!("DIO{c} is digital"),
        });
        assert_eq!(ends, at, "{step}");
        let fresh = live.query(&q, &cancel).unwrap();
        if let Some((asked, held)) = &held {
            let extended = live.extend(held, asked, &q, &cancel).unwrap();
            let extended = extended.expect("the window hasn't moved");
            extended_as(&extended, held, &fresh, &step);
        }
        held = Some((q, fresh));
    }
}

#[test]
fn a_promise_past_an_analog_channels_last_sample_ends_its_extent_where_that_samples_time_does() {
    // Pairs every 10 ticks, the last at 490, whose time ends at 500.
    let (d, _) = session();
    let options = WriteOptions::default()
        .with_level(3)
        .with_block_bytes(64)
        .with_promise_with_items(true);
    let mut w = Writer::new(d, options).unwrap();
    let mut file = w.take_output();
    w.run(0, 0, 0).unwrap();
    w.run(1, 0, 0).unwrap();
    for k in 0..50u64 {
        w.sample(0, 3300 + k % 5).unwrap();
        w.sample(1, 1_000_000 + k * 37).unwrap();
    }
    let mut q = query(0..600, 600);
    q.strip = Some((1, 100));
    q.fallbacks = vec![(2, 100)];
    // A promise alone: the length moves on, the extent only as far as the last pair's time.
    w.promise(537).unwrap();
    let live = Recording::live(w.snapshot(), Arc::new(file.clone()), Cache::new(1 << 20));
    let live = live.unwrap();
    assert_eq!((live.length(), live.extent()), (537, Some(0..500)));
    // A flush there, then a heartbeat's with nothing new before it: the same as repaired.
    w.flush(537).unwrap();
    w.flush(600).unwrap();
    let s = w.snapshot();
    file.extend(w.take_output());
    let live = Recording::live(s, Arc::new(file.clone()), Cache::new(1 << 20)).unwrap();
    assert_eq!((live.length(), live.extent()), (600, Some(0..500)));
    as_repaired(&live, &file, &q, "after the heartbeat");
}

#[test]
fn a_live_recordings_columns_over_the_extent_follow_its_data_where_the_extent_stays() {
    // Pairs to 490, and nothing promised: DIO0 can take an edge behind them, which leaves the
    // extent as it was.
    let (d, _) = session();
    let options = WriteOptions::default().with_level(3);
    let mut w = Writer::new(d, options).unwrap();
    let file = Arc::new(Growing(std::sync::Mutex::new(w.take_output())));
    let take = |w: &mut Writer| {
        let s = w.snapshot();
        file.0.lock().unwrap().extend(w.take_output());
        s
    };
    w.run(0, 0, 0).unwrap();
    w.run(1, 0, 0).unwrap();
    for k in 0..50u64 {
        w.sample(0, 3300 + k % 5).unwrap();
        w.sample(1, 1_000_000 + k * 37).unwrap();
    }
    let mut q = Query::new(0..500, 50);
    q.channels = vec![2];
    q.strip = Some((2, 20));
    q.fallbacks = vec![(2, 20)];
    let cancel = AtomicBool::new(false);
    let mut live = Recording::live(take(&mut w), file.clone(), Cache::new(1 << 20)).unwrap();
    let before = live.query(&q, &cancel).unwrap();
    w.edge(2, 300).unwrap();
    let s = take(&mut w);
    live.update(s.clone()).unwrap();
    assert_eq!(live.extent(), before.extent);
    let want = Recording::live(s, file.clone(), Cache::new(1 << 20)).unwrap();
    let want = want.query(&q, &cancel).unwrap();
    let mut got = live.query(&q, &cancel).unwrap();
    assert_ne!(got.fallbacks, before.fallbacks, "the edge is in them");
    got.revision = want.revision;
    assert_eq!(got, want);
}
