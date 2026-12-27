//! `Writer::edges`: a batch of a channel's edges writes the file that `edge`, called for each of
//! them, writes, and refuses what that refuses, with the edges before it in.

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

/// The same calls on two writers, one taking batches whole and one an edge at a time.
struct Both {
    whole: Writer,
    each: Writer,
    files: [Vec<u8>; 2],
    spread: bool,
}

impl Both {
    fn new(options: &WriteOptions) -> Self {
        let writer = || Writer::new(declaration(), options.clone()).unwrap();
        Self {
            whole: writer(),
            each: writer(),
            files: [Vec::new(), Vec::new()],
            spread: options.compression == Compression::Spread,
        }
    }

    /// The same of both, which must answer alike.
    fn both(&mut self, call: impl Fn(&mut Writer) -> Result<(), WriteError>) -> bool {
        let said = call(&mut self.whole).map_err(|e| e.to_string());
        assert_eq!(said, call(&mut self.each).map_err(|e| e.to_string()));
        said.is_ok()
    }

    fn edges(&mut self, c: usize, ticks: &[i64]) -> Result<(), String> {
        let whole = self.whole.edges(c, ticks).map_err(|e| e.to_string());
        let each = ticks.iter().try_for_each(|&t| self.each.edge(c, t));
        assert_eq!(whole, each.map_err(|e| e.to_string()));
        whole
    }

    fn take(&mut self) {
        self.files[0].extend(self.whole.take_output());
        self.files[1].extend(self.each.take_output());
        // Or what waits would grow as long as a recorder runs.
        let [whole, each] = &self.files;
        let behind = self.spread && whole.len() < each.len();
        assert!(!behind, "more waits after a batch than after single calls");
    }

    fn finish(mut self) {
        self.take();
        for (writer, file) in [self.whole, self.each].into_iter().zip(&mut self.files) {
            let done = writer.finish(LENGTH, &ENDS, Finish::default()).unwrap();
            file.extend_from_slice(&done.tail);
        }
        let [whole, each] = self.files;
        assert!(whole == each, "the files differ");
    }
}

/// Bursts on every channel, their intervals multiples of a step that changes from one to the
/// next, with gaps, promises and refused edges between them.
fn bursts(seed: u64, options: &WriteOptions) {
    let mut draw = Draw(seed);
    let mut w = Both::new(options);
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
                if w.both(|w| w.gap(c, gap)) {
                    *last = gap.to + draw.below(2) as i64;
                }
            }
        }
        promised = promised
            .max((0..3).map(|c| axis(c, last[c])).min().unwrap())
            .max(promised + draw.below(200_000) as i64);
        w.both(|w| w.promise(promised));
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
    let mut w = Both::new(&options.with_promise_with_items(true));
    let ticks: Vec<i64> = (0..9_000).map(|k| 200 + 3 * k + k % 2).collect();
    w.edges(0, &ticks).unwrap();
    assert!(w.edges(1, &ticks[..10]).unwrap_err().contains("promise"));
    w.finish();
}

#[test]
fn a_block_as_full_as_one_can_be_takes_a_batch_as_far_as_its_edges_go() {
    let options = WriteOptions::default().with_level(1);
    let mut w = Both::new(&options);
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
