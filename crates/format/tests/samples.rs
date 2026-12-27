//! `Writer::samples`: a batch of a channel's samples writes the file that `sample`, called for each
//! of them, writes, and refuses what that refuses, with the samples before it in.

use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, IntCoding, SourceFormat,
    SourceHeader, code_value,
};
use escapement_tickwave_format::model::{Batch, Kept, Offset, Ratio, Shaping};
use escapement_tickwave_format::writer::{Compression, Finish, WriteError, WriteOptions, Writer};

const LENGTH: i64 = 1_000_000;
const CODES: (f64, f64) = (20.0 / 4096.0, -10.0);
/// The channels, those that share a clock first.
const NAMES: [&str; 5] = ["V", "I", "E", "C", "F"];
const TOGETHER: usize = 3;
/// Source ticks from one sample of each to the next.
const PERIODS: [(u64, u64); 5] = [(7, 1), (7, 1), (7, 1), (3, 1), (7, 2)];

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

/// A channel of each type a sample can have. The first three share a clock. The clock of `C`'s source ticks at 3/7 of the axis's rate, and `F`'s samples lie
/// between whole ticks.
fn declaration(derived: Vec<Derived>) -> Declaration {
    let rate = |n, d| Ratio::new(n, d).unwrap();
    let source = |name: &str, r| SourceHeader::new(SourceFormat::Other(name.into()), r);
    let (scale, offset) = CODES;
    let codes = AnalogCoding::Codes {
        bits: 12,
        scale,
        offset,
    };
    let int = |bits, signed| AnalogCoding::Int(IntCoding::new(bits, signed));
    let kept = |to| Shaping::default().with_kept(Some(Kept::from((0, to))));
    let channel = |c: usize, coding| {
        let period = rate(PERIODS[c].0, PERIODS[c].1);
        let kind = DeclaredKind::analog("V".into(), period, coding);
        DeclaredChannel::new(NAMES[c].into(), kind).with_shaping(kept(LENGTH))
    };
    let moved = kept(LENGTH - 40).with_offset(Some(Offset::new(40, Offset::DELAY.into())));
    Declaration::new(
        rate(7_000_000, 1),
        vec![
            channel(0, int(12, false)),
            channel(1, int(24, true)),
            channel(2, AnalogCoding::F64),
            channel(3, codes)
                .with_source(1)
                .with_shaping(kept(LENGTH / 7 * 3)),
            channel(4, AnalogCoding::F32).with_shaping(moved),
        ],
        vec![
            source("a", rate(7_000_000, 1)),
            source("b", rate(3_000_000, 1)),
        ],
    )
    .with_derived(derived)
    .with_overview_shift(6)
}

/// Some of channel `c`'s samples, `n` of them from the `from`th on.
enum Of {
    F32(Vec<f32>),
    F64(Vec<f64>),
    U64(Vec<u64>),
    I64(Vec<i64>),
}

impl Of {
    fn channel(c: usize, from: u64, n: u64) -> Self {
        let at = (from..from + n).map(|i| (i, i.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40));
        match c {
            0 => Self::U64(at.map(|(i, r)| (2_000 + i % 90 + r % 5) % 4096).collect()),
            1 => Self::I64(at.map(|(_, r)| r as i64 - (1 << 23)).collect()),
            2 => Self::F64(
                at.map(|(i, r)| (i as f64).sin() + r as f64 * 1e-9)
                    .collect(),
            ),
            3 => Self::F32(
                at.map(|(i, r)| code_value(((i / 50 + r % 3) % 4096) as u16, CODES.0, CODES.1))
                    .collect(),
            ),
            _ => Self::F32(at.map(|(_, r)| r as f32 * 1e-3 - 4.0).collect()),
        }
    }

    /// Makes sample `at` one the channel can't hold; false where it can hold any of its type.
    fn spoil(&mut self, at: usize, c: usize, draw: &mut Draw) -> bool {
        match (self, c) {
            (Self::U64(v), _) => v[at] = 4096 << draw.below(50),
            (Self::I64(v), _) => {
                v[at] = [1 << 23, -(1 << 23) - 1, i64::MIN][draw.below(3) as usize]
            }
            (Self::F32(v), 3) => {
                let near = (CODES.1 + CODES.0 * 0.5) as f32;
                v[at] = [f32::NAN, 10.0, -10.01, near][draw.below(4) as usize];
            }
            _ => return false,
        }
        true
    }

    fn batch(&self) -> Batch<'_> {
        match self {
            Self::F32(v) => v.as_slice().into(),
            Self::F64(v) => v.as_slice().into(),
            Self::U64(v) => v.as_slice().into(),
            Self::I64(v) => v.as_slice().into(),
        }
    }
}

/// Derived channels over those that share a clock.
fn products() -> Vec<Derived> {
    vec![
        Derived::multiply("P", "W", "V", "I"),
        Derived::subtract("Q", "V", "E", "V"),
        Derived::multiply("R", "V", "I", "I"),
    ]
}

/// The same calls on two writers: one takes a sample at a time, the other batches.
struct Two {
    each: Writer,
    whole: Writer,
    files: [Vec<u8>; 2],
    spread: bool,
}

impl Two {
    fn new(declaration: &Declaration, options: &WriteOptions) -> Self {
        let writer = || Writer::new(declaration.clone(), options.clone()).unwrap();
        Self {
            each: writer(),
            whole: writer(),
            files: Default::default(),
            spread: options.compression == Compression::Spread,
        }
    }

    fn all(&mut self, call: impl Fn(&mut Writer) -> Result<(), WriteError>) {
        call(&mut self.each).unwrap();
        call(&mut self.whole).unwrap();
    }

    fn samples(&mut self, c: usize, some: Batch<'_>) -> Result<(), String> {
        let each = some.iter().try_for_each(|s| self.each.sample(c, s));
        let whole = self.whole.samples(c, some);
        let say = |r: Result<(), WriteError>| r.map_err(|e| e.to_string());
        let (each, whole) = (say(each), say(whole));
        assert_eq!(each, whole);
        whole
    }

    fn take(&mut self) {
        self.files[0].extend(self.each.take_output());
        self.files[1].extend(self.whole.take_output());
        // Or what waits would grow as long as a recorder runs.
        let behind = self.spread && self.files[1].len() < self.files[0].len();
        assert!(!behind, "more waits after a batch than after single calls");
    }

    fn finish(mut self) {
        self.take();
        for (writer, file) in [self.each, self.whole].into_iter().zip(&mut self.files) {
            let done = writer.finish(LENGTH, &[], Finish::default()).unwrap();
            file.extend_from_slice(&done.tail);
        }
        assert!(self.files[1] == self.files[0], "a batch's file differs");
    }
}

/// Batches of any length on every channel, with new runs, promises, flushes and samples that are
/// refused between them.
fn batches(seed: u64, declaration: &Declaration, options: &WriteOptions) {
    let mut draw = Draw(seed);
    let mut w = Two::new(declaration, options);
    // Each channel's samples so far, and where its run started: at which sample, on what tick.
    let mut counts = [0u64; NAMES.len()];
    let mut runs = [(0u64, 0i64); NAMES.len()];
    let source = |c: usize, count: u64, (first, tick): (u64, i64)| {
        tick + ((count - first) * PERIODS[c].0 / PERIODS[c].1) as i64
    };
    let axis = |c: usize, tick: i64| [tick, tick, tick, tick * 7 / 3, tick + 40][c];
    (0..NAMES.len()).for_each(|c| w.all(|w| w.run(c, 0, 0)));
    let level = |w: &mut Two, counts: &mut [u64]| {
        let most = counts[..TOGETHER].iter().copied().max().unwrap();
        for (c, count) in counts[..TOGETHER].iter_mut().enumerate() {
            let rest = Of::channel(c, *count, most - *count);
            w.samples(c, rest.batch()).unwrap();
            *count = most;
        }
        most
    };
    let mut promised = 0;
    while promised < LENGTH - 120_000 {
        for c in 0..NAMES.len() {
            let place = |count| axis(c, source(c, count, runs[c]));
            let mut n = [0, 1, 2, 63, 700, 5_000, 9_000][draw.below(7) as usize];
            while n > 0 && place(counts[c] + n) > promised + 70_000 {
                n /= 2;
            }
            let mut some = Of::channel(c, counts[c], n);
            let at = draw.below(n.max(1));
            let spoilt = n > 0 && draw.below(6) == 0 && some.spoil(at as usize, c, &mut draw);
            let said = w.samples(c, some.batch());
            assert_eq!(said.is_err(), spoilt, "{said:?}");
            counts[c] += if spoilt { at } else { n };
        }
        // Those over the same clock start a run together, once each has as many.
        if draw.below(3) == 0 {
            let most = level(&mut w, &mut counts);
            let (tick, lost) = (
                source(0, most, runs[0]) + 7 + draw.below(90) as i64,
                draw.below(2),
            );
            for (c, run) in runs[..TOGETHER].iter_mut().enumerate() {
                *run = (most, tick);
                w.all(|w| w.run(c, tick, lost));
            }
        }
        let c = TOGETHER + draw.below(4) as usize;
        if c < NAMES.len() {
            let tick = source(c, counts[c], runs[c]) + 4 + draw.below(90) as i64;
            runs[c] = (counts[c], tick);
            w.all(|w| w.run(c, tick, 1));
        }
        promised = (0..NAMES.len())
            .map(|c| axis(c, source(c, counts[c], runs[c])))
            .fold(promised + 40_000, i64::min)
            .max(promised);
        if draw.below(4) == 0 {
            w.all(|w| w.flush(promised));
        }
        w.all(|w| w.promise(promised));
        if draw.below(3) == 0 {
            w.take();
        }
    }
    level(&mut w, &mut counts);
    w.finish();
}

#[test]
fn a_batch_writes_the_file_its_samples_write_one_at_a_time() {
    let options = WriteOptions::default().with_level(1);
    for seed in 0..2 {
        for block_bytes in [600, 20_000, 1 << 20] {
            for compression in [Compression::Spread, Compression::Offload] {
                let options = options.clone().with_block_bytes(block_bytes);
                let options = options.with_compression(compression);
                for derived in [vec![], products()] {
                    batches(seed, &declaration(derived), &options);
                }
            }
        }
    }
}

/// A block holds 4 MiB, and as many bytes of one operand can wait for the other's.
#[test]
fn a_batch_goes_as_far_as_its_block_or_its_partner_lets_it() {
    let one = Ratio::integer(1).unwrap();
    let declaration = |derived| {
        let channel = |name: &str| {
            let kind = DeclaredKind::analog("V".into(), one, AnalogCoding::F64);
            DeclaredChannel::new(name.into(), kind)
        };
        let source = SourceHeader::new(SourceFormat::Other("a".into()), one);
        Declaration::new(one, vec![channel("A"), channel("B")], vec![source])
            .with_derived(derived)
            .with_overview_shift(8)
    };
    let samples = vec![1.5; (4 << 20) / 8 + 100];
    let product = Derived::multiply("P", "W", "A", "B");
    // A block that closes leaves `A`'s samples waiting for `B`'s.
    for (derived, closed, why) in [
        (vec![], 0, "its open block"),
        (vec![product], 200_000, "waiting for B's"),
    ] {
        let mut w = Two::new(
            &declaration(derived),
            &WriteOptions::default().with_level(1),
        );
        w.all(|w| w.run(0, 0, 0));
        w.samples(0, samples[..closed].into()).unwrap();
        w.all(|w| w.promise(closed as i64));
        let said = w.samples(0, samples[closed..].into()).unwrap_err();
        assert!(said.contains(why), "{said}");
        // Closed, the block makes room for more.
        if closed == 0 {
            w.all(|w| w.promise(300_000));
            w.samples(0, samples[..9].into()).unwrap();
        }
        w.take();
        assert!(
            w.files[1] == w.files[0],
            "a batch's file differs after: {said}"
        );
    }
}

#[test]
fn a_batch_is_refused_where_its_samples_would_be() {
    let mut w = Two::new(
        &declaration(products()),
        &WriteOptions::default().with_level(1),
    );
    let give = |w: &mut Two, c, from, n| w.samples(c, Of::channel(c, from, n).batch());
    // On the partner's run as far as that goes, and no further without a run of its own.
    w.all(|w| w.run(0, 0, 0).and(w.run(1, 0, 0)));
    give(&mut w, 0, 0, 1_000).unwrap();
    w.all(|w| w.run(0, 7_500, 1));
    give(&mut w, 0, 1_000, 1_000).unwrap();
    let said = give(&mut w, 1, 0, 1_500).unwrap_err();
    assert!(
        said.contains("I's sample 1000 starts or sits on another run"),
        "{said}"
    );
    w.all(|w| w.run(1, 7_500, 1));
    give(&mut w, 1, 1_000, 900).unwrap();
    // Before a promise.
    w.all(|w| w.promise(15_000));
    let said = give(&mut w, 0, 2_000, 200).unwrap_err();
    assert!(
        said.contains("before which every item was promised"),
        "{said}"
    );
    // At the end, with a partner's still missing.
    let ends = [w.each, w.whole].map(|w| {
        let end = w.finish(LENGTH, &[], Finish::default());
        end.unwrap_err().to_string()
    });
    assert_eq!(ends[0], ends[1]);
    assert!(ends[0].contains("sample 1900"), "{}", ends[0]);
}

#[test]
fn a_batch_promises_with_its_samples_where_the_writer_does() {
    let options = WriteOptions::default().with_level(1).with_block_bytes(600);
    let mut w = Two::new(&declaration(vec![]), &options.with_promise_with_items(true));
    w.all(|w| w.run(4, 0, 0));
    w.samples(4, Of::channel(4, 0, 5_000).batch()).unwrap();
    assert_eq!(w.whole.promised(), w.each.promised());
    assert!(w.whole.promised() > 17_000);
    assert!(w.whole.take_output() == w.each.take_output());
}
