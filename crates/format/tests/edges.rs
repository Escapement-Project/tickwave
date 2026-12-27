//! `Writer::edges` and the channels `Writer::channels` lends: a batch of a channel's edges writes the
//! file that `edge`, called for each of them, writes, and refuses what that refuses, with the edges
//! before it in.

use escapement_tickwave_format::compress::compress;
use escapement_tickwave_format::decode::{Index, inflate_limited};
use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::{Gap, Kept, Offset, Ratio, Shaping};
use escapement_tickwave_format::writer::{Compression, Finish, WriteError, WriteOptions, Writer};

const LENGTH: i64 = 40_000_000;
/// Where each channel's kept span starts and ends, in its source's ticks.
const STARTS: [i64; 3] = [0, 100, 0];
const ENDS: [i64; 3] = [LENGTH, LENGTH - 1000, LENGTH / 7 * 3];

/// Splitmix64, the same draws every run.
struct Draw(u64);

impl Draw {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

/// Three channels: one in the axis's ticks, one moved and with a kept span, and one of a source
/// ticking at 3/7 of the axis's rate, whose edges can share an axis tick with the next one's.
fn declaration() -> Declaration {
    let rate = |n| Ratio::integer(n).unwrap();
    let source = |name: &str, r| SourceHeader::new(SourceFormat::Other(name.into()), r);
    let kept = |c: usize| Shaping::default().with_kept(Some(Kept::from((STARTS[c], ENDS[c]))));
    let moved = kept(1).with_offset(Some(Offset::new(-40, Offset::DELAY.into())));
    let digital = |initial| DeclaredKind::digital(initial);
    Declaration::new(
        rate(7_000_000),
        vec![
            DeclaredChannel::new("A".into(), digital(false)).with_shaping(kept(0)),
            DeclaredChannel::new("B".into(), digital(true)).with_shaping(moved),
            DeclaredChannel::new("C".into(), digital(false))
                .with_source(1)
                .with_shaping(kept(2)),
        ],
        vec![source("a", rate(7_000_000)), source("b", rate(3_000_000))],
    )
    .with_overview_shift(6)
}

/// The same calls on three writers: one takes an edge at a time, one batches, and one batches
/// through the channels it lends.
struct Three {
    each: Writer,
    whole: Writer,
    lent: Writer,
    files: [Vec<u8>; 3],
    spread: bool,
}

impl Three {
    fn new(options: &WriteOptions) -> Self {
        let writer = || Writer::new(declaration(), options.clone()).unwrap();
        Self {
            each: writer(),
            whole: writer(),
            lent: writer(),
            files: Default::default(),
            spread: options.compression == Compression::Spread,
        }
    }

    /// The same of all, which must answer alike.
    fn all(&mut self, call: impl Fn(&mut Writer) -> Result<(), WriteError>) -> bool {
        let say = |w| call(w).map_err(|e| e.to_string());
        let said = say(&mut self.each);
        assert_eq!(said, say(&mut self.whole));
        assert_eq!(said, say(&mut self.lent));
        said.is_ok()
    }

    fn edges(&mut self, c: usize, ticks: &[i64]) -> Result<(), String> {
        let each = ticks.iter().try_for_each(|&t| self.each.edge(c, t));
        let said = each.map_err(|e| e.to_string());
        let whole = self.whole.edges(c, ticks);
        assert_eq!(said, whole.map_err(|e| e.to_string()));
        let mut lent = self.lent.channels().unwrap();
        assert_eq!(lent[c].index(), c);
        assert_eq!(said, lent[c].edges(ticks).map_err(|e| e.to_string()));
        said
    }

    fn take(&mut self) {
        let writers = [&mut self.each, &mut self.whole, &mut self.lent];
        for (writer, file) in writers.into_iter().zip(&mut self.files) {
            file.extend(writer.take_output());
        }
        // Or what waits would grow as long as a recorder runs.
        let [each, whole, lent] = self.files.each_ref().map(Vec::len);
        let behind = self.spread && whole.min(lent) < each;
        assert!(!behind, "more waits after a batch than after single calls");
    }

    fn finish(mut self) {
        self.take();
        let writers = [self.each, self.whole, self.lent];
        for (writer, file) in writers.into_iter().zip(&mut self.files) {
            let done = writer.finish(LENGTH, &ENDS, Finish::default()).unwrap();
            file.extend_from_slice(&done.tail);
        }
        let [each, whole, lent] = self.files;
        assert!(whole == each, "a batch's file differs");
        assert!(lent == each, "the lent channels' file differs");
    }
}

/// Bursts on every channel, their intervals multiples of a step that changes from one to the
/// next, with gaps, promises, flushes and refused edges between them.
fn bursts(seed: u64, options: &WriteOptions) {
    let mut draw = Draw(seed);
    let mut w = Three::new(options);
    let (mut last, mut promised) = (STARTS, 0);
    let axis = |c: usize, k: i64| [k, k - 40, k * 7 / 3][c];
    while promised < LENGTH - 1_200_000 {
        for (c, last) in last.iter_mut().enumerate() {
            let step = [1, 1, 2, 10, 12, 4096, 6_700][draw.below(7) as usize];
            let spread = [1, 2, 5, 300, 40_000][draw.below(5) as usize];
            let n = [0, 1, 2, 3, 40, 700, 5_000][draw.below(7) as usize];
            let mut ticks = Vec::new();
            let mut t = *last;
            for _ in 0..n {
                t += step * draw.below(spread) as i64;
                if axis(c, t) > promised + 1_000_000 {
                    break;
                }
                ticks.push(t);
            }
            // Now and then one that goes back, or the first on the gap before it.
            if draw.below(9) == 0 && ticks.len() > 2 {
                let at = draw.below(ticks.len() as u64) as usize;
                ticks[at] -= 1 + draw.below(5_000) as i64;
            }
            let before = *last;
            if w.edges(c, &ticks).is_ok() {
                *last = ticks.last().copied().unwrap_or(before);
            } else {
                // The edges before the one refused are in: at most as far as the greatest.
                *last = ticks.iter().copied().fold(before, i64::max);
            }
            if draw.below(5) == 0 {
                let from = *last + draw.below(50) as i64;
                let gap = Gap {
                    from,
                    to: from + 1 + draw.below(3_000) as i64,
                    level: draw.below(2) == 1,
                };
                if w.all(|w| w.gap(c, gap)) {
                    *last = gap.to + draw.below(2) as i64;
                }
            }
        }
        promised = promised
            .max((0..3).map(|c| axis(c, last[c])).min().unwrap())
            .max(promised + draw.below(200_000) as i64);
        // A channel's own promise can lie past a flush, which then closes part of what it covers.
        let c = draw.below(9) as usize;
        if c < 3 {
            w.all(|w| w.promise_channel(c, axis(c, last[c])));
        }
        if draw.below(4) == 0 {
            w.all(|w| w.flush(promised));
        }
        w.all(|w| w.promise(promised));
        for (c, last) in last.iter_mut().enumerate() {
            while axis(c, *last) < promised {
                *last += 1 + (promised - axis(c, *last)) / 3;
            }
        }
        if draw.below(3) == 0 {
            w.take();
        }
    }
    w.finish();
}

#[test]
fn a_batch_writes_the_file_its_edges_write_one_at_a_time() {
    let options = WriteOptions::default().with_level(1);
    for seed in 0..4 {
        for block_bytes in [600, 20_000, 1 << 20] {
            for compression in [Compression::Spread, Compression::Offload] {
                let options = options.clone().with_block_bytes(block_bytes);
                bursts(seed, &options.with_compression(compression));
            }
        }
    }
}

#[test]
fn a_batch_promises_with_its_edges_where_the_writer_does() {
    let options = WriteOptions::default().with_level(1).with_block_bytes(600);
    let options = options.with_promise_with_items(true);
    let writer = || Writer::new(declaration(), options.clone()).unwrap();
    let (mut each, mut whole) = (writer(), writer());
    let ticks: Vec<i64> = (0..9_000).map(|k| 200 + 3 * k + k % 2).collect();
    ticks.iter().for_each(|&t| each.edge(0, t).unwrap());
    whole.edges(0, &ticks).unwrap();
    assert_eq!(whole.promised(), ticks[8_999]);
    let late = whole.edges(1, &ticks[..10]).unwrap_err().to_string();
    assert_eq!(late, each.edge(1, ticks[0]).unwrap_err().to_string());
    assert!(whole.take_output() == each.take_output());
}

#[test]
fn a_block_as_full_as_one_can_be_takes_a_batch_as_far_as_its_edges_go() {
    let options = WriteOptions::default().with_level(1);
    let mut w = Three::new(&options);
    // 2 bytes an edge, which no promise lets the block close under.
    let mut t = 0;
    let mut said = Ok(());
    while said.is_ok() {
        let ticks: Vec<i64> = (1..=60_000).map(|k| t + 130 * k + k % 2).collect();
        t += 130 * 60_000;
        said = w.edges(0, &ticks);
        assert!(t < 130 * 60_000 * 50, "6 MB of edges in one block");
    }
    assert!(said.unwrap_err().contains("block"));
}

#[test]
fn channels_filled_on_threads_write_the_file_of_one_thread() {
    for compression in [Compression::Spread, Compression::Offload] {
        let options = WriteOptions::default()
            .with_level(1)
            .with_block_bytes(3_000);
        let options = options.with_compression(compression);
        let writer = || Writer::new(declaration(), options.clone()).unwrap();
        let (mut one, mut threads) = (writer(), writer());
        let mut files = [Vec::new(), Vec::new()];
        for round in 0..60i64 {
            // Of the axis's ticks 200,000 a round, in each channel's own.
            let of = [(1, 0), (1, 40), (3, 0)].map(|(third, late)| {
                let k = |t: i64| if third == 3 { t * 3 / 7 + 1 } else { t + late };
                let step = 7 + 5 * round;
                let (from, to) = (k(200 + round * 200_000), k((round + 1) * 200_000));
                (from..to).step_by(step as usize).collect::<Vec<i64>>()
            });
            for (c, ticks) in of.iter().enumerate() {
                one.edges(c, ticks).unwrap();
            }
            std::thread::scope(|scope| {
                for mut channel in threads.channels().unwrap() {
                    let ticks = &of[channel.index()];
                    scope.spawn(move || channel.edges(ticks).unwrap());
                }
            });
            for (writer, file) in [&mut one, &mut threads].into_iter().zip(&mut files) {
                writer.promise((round + 1) * 200_000).unwrap();
                file.extend(writer.take_output());
            }
        }
        for (writer, file) in [one, threads].into_iter().zip(&mut files) {
            file.extend(
                writer
                    .finish(LENGTH, &ENDS, Finish::default())
                    .unwrap()
                    .tail,
            );
        }
        assert!(files[0] == files[1], "the files differ");
        assert!(files[0].len() > 50_000, "{}", files[0].len());
    }
}

#[test]
fn an_edge_before_its_channels_start_is_refused_for_that() {
    let mut w = Three::new(&WriteOptions::default());
    assert!(w.edges(1, &[99, 100]).is_err());
    let refused = w.each.edge(1, 99);
    assert!(matches!(
        refused,
        Err(WriteError::BeforeStart { start: 100, .. })
    ));
    w.edges(1, &[100]).unwrap();
}

/// Random intervals take less room with long matches alone, whatever compresses them. A call
/// finds those in 32 KiB, and compresses 8 KiB of a block this short at its level.
#[test]
fn a_block_of_edges_is_written_as_the_shorter_of_two_frames() {
    let mut draw = Draw(7);
    let one = Ratio::integer(1).unwrap();
    let source = SourceHeader::new(SourceFormat::Other("a".into()), one);
    let channel = DeclaredChannel::new("A".into(), DeclaredKind::digital(false));
    let declaration = Declaration::new(one, vec![channel], vec![source]).with_overview_shift(8);
    let mut t = 0;
    let ticks: Vec<i64> = (0..100_000)
        .map(|_| {
            t += 1 + draw.below(u64::MAX).trailing_ones() as i64;
            t
        })
        .collect();
    for compression in [Compression::Spread, Compression::Offload] {
        let options = WriteOptions::default().with_level(3);
        let mut w =
            Writer::new(declaration.clone(), options.with_compression(compression)).unwrap();
        w.edges(0, &ticks).unwrap();
        w.flush(t + 1).unwrap();
        let mut file = w.take_output();
        let mut calls = 1;
        while compression == Compression::Spread && file.len() < 10_000 && calls < 100 {
            file.extend(w.take_output());
            calls += 1;
        }
        file.extend(w.finish(t + 1, &[t + 1], Finish::default()).unwrap().tail);
        let row = Index::of_file(&file).unwrap().blocks[0][0].row;
        let (frame, long) = (
            &file[row.offset as usize..][..row.length as usize],
            row.decoded_length as usize,
        );
        assert!((64 << 10..128 << 10).contains(&long), "{long}");
        let raw = inflate_limited(frame, long, long).unwrap();
        let at_its_level = compress(&raw, 3).unwrap().len();
        assert!(
            frame.len() * 10 < at_its_level * 9,
            "{} against {at_its_level}",
            frame.len()
        );
        let most = long.div_ceil(8 << 10) + long.div_ceil(32 << 10);
        assert!(calls <= most, "{calls} calls, {most} at most");
    }
}
