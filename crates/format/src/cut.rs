//! A recorder's packed samples in, each channel's edges out, as `Writer::edges_all` takes them.
//!
//! A sample is one or more bytes, bit `b` of it bit `b % 8` of its byte `b / 8`: a little-endian
//! number of 8, 16 or 32 channels, or any whole number of bytes. `Cutter::cut` is where to start
//! reading.

use std::sync::{Arc, Mutex};

use crate::writer::{Compression, EDGES_A_THREAD};

/// Each bit's edges in one slice of the samples.
type Slice = Vec<Vec<i64>>;

/// Cuts samples into edges, batch after batch: with `Compression::Offload`, several slices of a
/// busy batch at once on rayon's threads, where they wait behind what else those are doing.
pub struct Cutter {
    /// The last sample cut.
    last: Vec<u8>,
    /// The bytes of a sample still to come whole.
    short: Vec<u8>,
    tick: i64,
    threads: Compression,
    /// The edges in the last batch, from which the next one's slices are chosen.
    edges: usize,
    /// The lists of batches dropped, for the next ones to fill.
    spare: Arc<Mutex<Vec<Vec<Slice>>>>,
}

/// One batch's edges. Its lists go back to its cutter when it is dropped, from any thread.
pub struct Cut {
    slices: Vec<Slice>,
    end: i64,
    spare: Arc<Mutex<Vec<Vec<Slice>>>>,
}

impl Cutter {
    /// The next sample lies at `tick`, and the levels before it are those of the sample `before`,
    /// whose length is every sample's. After a loss, a new cutter goes on past it.
    pub fn new(before: &[u8], tick: i64, threads: Compression) -> Self {
        assert!(!before.is_empty(), "a sample has at least a byte");
        Self {
            last: before.to_vec(),
            short: Vec::new(),
            tick,
            threads,
            edges: 0,
            spare: Arc::default(),
        }
    }

    /// The edges of `samples`, each a tick after the one before it. One cut short at the end waits
    /// for the rest of it.
    pub fn cut(&mut self, samples: &[u8]) -> Cut {
        let unit = self.last.len();
        let joined;
        let mut samples = samples;
        if !self.short.is_empty() || !samples.len().is_multiple_of(unit) {
            let mut all = std::mem::take(&mut self.short);
            all.extend_from_slice(samples);
            self.short = all.split_off(all.len() / unit * unit);
            joined = all;
            samples = &joined;
        }
        let spare = self.spare.lock().unwrap_or_else(|e| e.into_inner()).pop();
        let mut slices = spare.unwrap_or_default();
        let count = match self.threads {
            Compression::Offload => {
                (self.edges / EDGES_A_THREAD).clamp(1, rayon::current_num_threads())
            }
            Compression::Spread => 1,
        };
        slices.resize_with(count, || vec![Vec::new(); unit * 8]);
        let len = (samples.len() / unit).div_ceil(count).max(1) * unit;
        // Each slice's first sample is held against the one before it.
        let before = |at: usize| match at {
            0 => &self.last[..],
            _ => &samples[at - unit..at],
        };
        let cut = |i: usize, slice: &mut Slice| {
            slice.iter_mut().for_each(Vec::clear);
            let at = (i * len).min(samples.len());
            let some = &samples[at..samples.len().min(at + len)];
            cut_slice(before(at), some, self.tick + (at / unit) as i64, slice);
        };
        let (here, others) = slices.split_first_mut().expect("one slice at least");
        if others.is_empty() {
            cut(0, here);
        } else {
            rayon::in_place_scope(|scope| {
                for (i, slice) in others.iter_mut().enumerate() {
                    let cut = &cut;
                    scope.spawn(move |_| cut(i + 1, slice));
                }
                cut(0, here);
            });
        }
        if let Some(last) = samples.rchunks_exact(unit).next() {
            self.last.copy_from_slice(last);
        }
        self.tick += (samples.len() / unit) as i64;
        self.edges = slices.iter().flatten().map(Vec::len).sum();
        Cut {
            slices,
            end: self.tick,
            spare: Arc::clone(&self.spare),
        }
    }
}

impl Cut {
    /// Each bit's edges, a bit once for each slice, its slices in order.
    pub fn edges(&self) -> impl Iterator<Item = (usize, &[i64])> {
        (self.slices.iter()).flat_map(|slice| slice.iter().map(Vec::as_slice).enumerate())
    }

    /// The tick after its last sample, to promise once its edges are in.
    pub fn end(&self) -> i64 {
        self.end
    }
}

impl Drop for Cut {
    fn drop(&mut self) {
        let slices = std::mem::take(&mut self.slices);
        (self.spare.lock().unwrap_or_else(|e| e.into_inner())).push(slices);
    }
}

/// Adds the edges of `samples`, the first at `tick`, to each bit's list in `out`.
fn cut_slice(before: &[u8], samples: &[u8], tick: i64, out: &mut Slice) {
    // The usual widths each get a loop of their own, their divisions shifts.
    match before.len() {
        1 => cut_unit(1, before, samples, tick, out),
        2 => cut_unit(2, before, samples, tick, out),
        4 => cut_unit(4, before, samples, tick, out),
        unit => cut_unit(unit, before, samples, tick, out),
    }
}

/// `cut_slice` for samples of `unit` bytes.
#[inline(always)]
fn cut_unit(unit: usize, before: &[u8], samples: &[u8], tick: i64, out: &mut Slice) {
    let bits = 8 * unit;
    let out = &mut out[..bits];
    // `changed` holds which bits of up to 8 bytes, the first at `at`, differ from the sample before.
    let mut put = |at: usize, mut changed: u64| {
        while changed != 0 {
            let bit = at * 8 + changed.trailing_zeros() as usize;
            out[bit % bits].push(tick + (bit / bits) as i64);
            changed &= changed - 1;
        }
    };
    let Some((first, now)) = samples.split_at_checked(unit) else {
        return;
    };
    for (at, (a, b)) in first.iter().zip(before).enumerate() {
        put(at, u64::from(a ^ b));
    }
    // Eight bytes at once against those a sample before them, then the few left.
    let words = |bytes| <[u8]>::chunks_exact(bytes, 8);
    let word = |bytes: &[u8]| u64::from_le_bytes(bytes.try_into().expect("8 bytes"));
    for (i, (a, b)) in words(now).zip(words(samples)).enumerate() {
        put(unit + 8 * i, word(a) ^ word(b));
    }
    for (at, (a, b)) in now.iter().zip(samples).enumerate().skip(now.len() / 8 * 8) {
        put(unit + at, u64::from(a ^ b));
    }
}
