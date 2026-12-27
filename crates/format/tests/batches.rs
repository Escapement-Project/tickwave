//! `Writer::edges_all` writes the file that `edges`, called for each channel in turn, writes,
//! whatever the threads and however the edges are sliced.

use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Compression, Finish, WriteError, WriteOptions, Writer};

const CHANNELS: usize = 24;
const THREADS: [Compression; 2] = [Compression::Spread, Compression::Offload];

fn declaration() -> Declaration {
    let rate = Ratio::integer(1_000_000).unwrap();
    let digital = |c| DeclaredChannel::new(format!("D{c}"), DeclaredKind::digital(false));
    let source = SourceHeader::new(SourceFormat::Other("test".into()), rate);
    let channels = (0..CHANNELS).map(digital).collect();
    Declaration::new(rate, channels, vec![source]).with_overview_shift(6)
}

fn options(block_bytes: usize, compression: Compression) -> WriteOptions {
    WriteOptions::default()
        .with_level(1)
        .with_block_bytes(block_bytes)
        .with_compression(compression)
}

fn writer(block_bytes: usize, compression: Compression) -> Writer {
    Writer::new(declaration(), options(block_bytes, compression)).unwrap()
}

fn finish(mut writer: Writer, length: i64) -> Vec<u8> {
    let mut file = writer.take_output();
    let done = writer.finish(length, &[length; CHANNELS], Finish::default());
    file.extend(done.unwrap().tail);
    file
}

/// Each channel's ticks in `slices`, a slice after another and its channels from the last to the
/// first.
fn sliced(ticks: &[Vec<i64>], slices: usize) -> impl Iterator<Item = (usize, &[i64])> {
    (0..slices).flat_map(move |i| {
        ticks.iter().enumerate().rev().map(move |(c, ticks)| {
            let at = |i| ticks.len() * i / slices;
            (c, &ticks[at(i)..at(i + 1)])
        })
    })
}

#[test]
fn all_channels_at_once_write_the_file_of_each_in_turn() {
    for block_bytes in [600, 20_000, 1 << 20] {
        let mut draw = fastrand::Rng::with_seed(7);
        let mut turn = writer(block_bytes, Compression::Spread);
        let mut all = [1, 3, 8].map(|n| THREADS.map(|t| (n, writer(block_bytes, t))));
        let (mut from, span) = (0, 1 << 16);
        for _ in 0..12 {
            // Some channels far busier than others, and some ahead of the promise.
            let ticks: Vec<Vec<i64>> = (0..CHANNELS)
                .map(|c| {
                    let (step, past) = (1 << draw.u32(0..12), (c as i64 % 3) * 40);
                    let jitter = draw.i64(1..4);
                    let mut t = from + past;
                    std::iter::from_fn(|| {
                        t += step * draw.i64(0..=jitter);
                        (t < from + span).then_some(t + past)
                    })
                    .take(200_000)
                    .collect()
                })
                .collect();
            for (c, ticks) in ticks.iter().enumerate() {
                turn.edges(c, ticks).unwrap();
            }
            for (slices, writer) in all.iter_mut().flatten() {
                writer.edges_all(sliced(&ticks, *slices)).unwrap();
            }
            from += span;
            turn.promise(from).unwrap();
            for (_, writer) in all.iter_mut().flatten() {
                writer.promise(from).unwrap();
            }
            from += 80;
        }
        let turn = finish(turn, from);
        for (slices, writer) in all.into_iter().flatten() {
            assert!(finish(writer, from) == turn, "{slices} slices differ");
        }
    }
}

#[test]
fn a_block_closes_at_the_last_promise_where_a_batch_needs_the_room() {
    // 2 bytes an edge: 0.9 MB before the promise, then 3.6 MB, more than one block holds.
    let ticks = |from: i64, n: i64| (0..n).map(|k| from + 200 * k + k % 2).collect::<Vec<_>>();
    let mut files = Vec::new();
    for (threads, together) in [(THREADS[0], false), (THREADS[0], true), (THREADS[1], true)] {
        let mut writer = writer(1 << 20, threads);
        writer.edges(0, &ticks(0, 450_000)).unwrap();
        writer.promise(90_000_000).unwrap();
        let more = [ticks(90_000_000, 1_800_000), ticks(90_000_000, 60_000)];
        if together {
            let more = more.iter().map(Vec::as_slice);
            writer.edges_all(more.enumerate()).unwrap();
        } else {
            (0..2).for_each(|c| writer.edges(c, &more[c]).unwrap());
        }
        writer.promise(500_000_000).unwrap();
        files.push(finish(writer, 500_000_000));
    }
    assert!(files[0] == files[1] && files[1] == files[2]);
}

#[test]
fn a_refused_edge_is_said_as_edges_says_it_and_leaves_one_state_at_any_thread_count() {
    let mut files = Vec::new();
    for threads in THREADS {
        let mut ticks: Vec<Vec<i64>> = (0..CHANNELS)
            .map(|c| (0..40_000).map(|k| k * (c as i64 + 1)).collect())
            .collect();
        ticks[9][30_000] = 5;
        ticks[4][20_000] = 6;
        let (mut all, mut turn) = (writer(1 << 20, threads), writer(1 << 20, threads));
        let said = all.edges_all(sliced(&ticks, 3)).unwrap_err().to_string();
        assert_eq!(said, turn.edges(4, &ticks[4]).unwrap_err().to_string());
        files.push(finish(all, 1_000_000));
    }
    assert!(files[0] == files[1]);
}

#[test]
fn a_writer_that_promises_with_each_item_takes_the_edges_in_turn() {
    let ticks = |from: i64| (0..5_000).map(|k| from + 3 * k).collect::<Vec<_>>();
    // Each channel starts where the one before it ended, as its last edge is a promise for all.
    let batch: Vec<Vec<i64>> = (0..3).map(|c| ticks(c * 15_000)).collect();
    let new = |threads| {
        let options = options(600, threads).with_promise_with_items(true);
        Writer::new(declaration(), options).unwrap()
    };
    let mut turn = new(THREADS[0]);
    for (c, ticks) in batch.iter().enumerate() {
        turn.edges(c, ticks).unwrap();
    }
    let turn = finish(turn, 45_000);
    for threads in THREADS {
        let mut all = new(threads);
        all.edges_all(sliced(&batch, 1)).unwrap();
        assert!(finish(all, 45_000) == turn);
    }
}

#[test]
fn a_batch_with_a_channel_that_isnt_there_is_refused_whole() {
    let (mut all, untouched) = (writer(600, THREADS[0]), writer(600, THREADS[0]));
    let said = all.edges_all([(0, &[1, 2][..]), (CHANNELS, &[3])]);
    assert!(matches!(said, Err(WriteError::NoChannel(CHANNELS))));
    assert!(finish(all, 10) == finish(untouched, 10));
}
