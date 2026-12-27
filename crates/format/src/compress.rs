//! Compression as tickwave's writers do it: one zstd frame with a content checksum and its size,
//! compressed 8 or 32 KiB of decoded bytes at a time, each slice ending a zstd block. So a frame's
//! bytes depend on its data and its level, never on how the calls that compress it fall, and a
//! frame compressed a slice a call on the writer's thread is the one a thread of its own makes.

use std::cell::RefCell;
#[cfg(feature = "encode")]
use std::collections::BTreeMap;
use std::io;
#[cfg(feature = "encode")]
use std::sync::{Arc, OnceLock};

use zstd::zstd_safe::{
    self, CCtx, CParameter, InBuffer, OutBuffer, ParamSwitch, ResetDirective, Strategy,
};

#[cfg(feature = "encode")]
use crate::error::{DecodeError, corrupt};
#[cfg(feature = "encode")]
use crate::record::MAX_BUNDLE;

/// The decoded bytes a slice compresses, and the unit a writer's calls count their work in.
pub const SLICE: usize = 8 << 10;
/// The slice of a long block of edges.
const LONG_SLICE: usize = 32 << 10;
/// A block of edges longer than this is a long one.
const SHORT: usize = 128 << 10;
/// From this level on, a long slice would make too long a call, so a block in long slices is
/// searched as levels 16 and 17 do, for a quarter to four fifths of the work.
const SLOW: i32 = 18;
const BTOPT: CParameter = CParameter::Strategy(Strategy::ZSTD_btopt);
/// Matches of 20 bytes and up alone, the other bytes coded by how often each comes. A data line's
/// intervals are often as random as they look, and the short matches that a level finds in them cost
/// more than the bytes they replace.
const LONG_MATCHES: [CParameter; 9] = [
    CParameter::EnableLongDistanceMatching(true),
    CParameter::LdmMinMatch(20),
    CParameter::LdmHashRateLog(2),
    CParameter::WindowLog(20),
    // The search for short matches, which can't be turned off: skips this far after each look.
    CParameter::Strategy(Strategy::ZSTD_fast),
    CParameter::TargetLength(1 << 17),
    CParameter::HashLog(6),
    CParameter::ChainLog(6),
    CParameter::LiteralCompressionMode(ParamSwitch::Enable),
];

fn zstd_error(code: usize) -> io::Error {
    io::Error::other(zstd_safe::get_error_name(code))
}

/// Compresses frames at one level, a slice at a time.
pub struct Slicer {
    level: i32,
    cctx: CCtx<'static>,
}

/// What a frame holds, which says how to look for its matches.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    Edges,
    Samples,
    Other,
}

/// A frame on its way, which `Slicer::step` takes further. A block's edges are made into two, one
/// with long matches alone and one as the level makes it, and the shorter is kept.
pub struct Making {
    /// The bytes that end a zstd block.
    slice: usize,
    /// What the level's own frame changes of the level.
    tuned: Option<CParameter>,
    /// Whether this is the frame with long matches alone, and that frame once it's whole.
    long: bool,
    made: Option<Vec<u8>>,
    /// The bytes compressed so far, and what they came to.
    at: usize,
    out: Vec<u8>,
}

/// The frame's next slice, the whole of `input`, its output after `out`'s bytes. `last` ends the
/// frame; any other slice ends a zstd block.
fn slice(cctx: &mut CCtx, input: &[u8], last: bool, out: &mut Vec<u8>) -> io::Result<()> {
    use zstd_safe::zstd_sys::ZSTD_EndDirective;
    let directive = if last {
        ZSTD_EndDirective::ZSTD_e_end
    } else {
        ZSTD_EndDirective::ZSTD_e_flush
    };
    let mut input = InBuffer::around(input);
    loop {
        out.reserve(zstd_safe::compress_bound(input.src.len() - input.pos()) + 32);
        let at = out.len();
        let mut output = OutBuffer::around_pos(out, at);
        let left = cctx
            .compress_stream2(&mut output, &mut input, directive)
            .map_err(zstd_error)?;
        if left == 0 && input.pos() == input.src.len() {
            return Ok(());
        }
    }
}

impl Slicer {
    pub fn new(level: i32) -> io::Result<Self> {
        let cctx = CCtx::try_create().ok_or_else(|| io::Error::other("no zstd context"))?;
        Ok(Self { level, cctx })
    }

    pub fn level(&self) -> i32 {
        self.level
    }

    /// Starts a frame of `raw`.
    pub fn begin(&mut self, raw: &[u8], holds: Holds) -> io::Result<Making> {
        let mut making = Making {
            slice: SLICE,
            tuned: None,
            long: holds == Holds::Edges,
            made: None,
            at: 0,
            out: Vec::new(),
        };
        if holds == Holds::Edges && raw.len() > SHORT {
            making.slice = LONG_SLICE;
            making.tuned = (self.level >= SLOW).then_some(BTOPT);
        } else if holds == Holds::Samples && self.level == 19 {
            // Looking on until a match is 256 bytes long makes no shorter frames of samples.
            making.tuned = Some(CParameter::TargetLength(128));
        }
        self.begin_frame(raw, &mut making)?;
        Ok(making)
    }

    fn begin_frame(&mut self, raw: &[u8], making: &mut Making) -> io::Result<()> {
        let level = [CParameter::CompressionLevel(self.level)];
        let (parameters, tuned) = if making.long {
            (&LONG_MATCHES[..], None)
        } else {
            (&level[..], making.tuned)
        };
        self.cctx
            .reset(ResetDirective::SessionAndParameters)
            .map_err(zstd_error)?;
        let all = parameters.iter().copied().chain(tuned);
        for p in all.chain([CParameter::ChecksumFlag(true)]) {
            self.cctx.set_parameter(p).map_err(zstd_error)?;
        }
        self.cctx
            .set_pledged_src_size(Some(raw.len() as u64))
            .map_err(zstd_error)?;
        making.at = 0;
        Ok(())
    }

    /// Compresses the next slice of `raw`. The frame that is kept, once it's whole.
    pub fn step(&mut self, raw: &[u8], making: &mut Making) -> io::Result<Option<Vec<u8>>> {
        // Long matches alone cost less, so a call finds them in as much as a long slice.
        let slices = if making.long {
            LONG_SLICE / making.slice
        } else {
            1
        };
        for _ in 0..slices {
            let end = (making.at + making.slice).min(raw.len());
            let last = end == raw.len();
            slice(&mut self.cctx, &raw[making.at..end], last, &mut making.out)?;
            making.at = end;
            if !last {
                continue;
            }
            let made = std::mem::take(&mut making.out);
            if making.long {
                (making.long, making.made) = (false, Some(made));
                self.begin_frame(raw, making)?;
                return Ok(None);
            }
            let long = making.made.take().filter(|long| long.len() < made.len());
            return Ok(Some(long.unwrap_or(made)));
        }
        Ok(None)
    }

    /// A whole frame of `raw`, step after step.
    pub fn frame(&mut self, raw: &[u8], holds: Holds) -> io::Result<Vec<u8>> {
        let mut making = self.begin(raw, holds)?;
        loop {
            if let Some(frame) = self.step(raw, &mut making)? {
                return Ok(frame);
            }
        }
    }
}

thread_local! {
    static SLICERS: RefCell<Vec<Slicer>> = const { RefCell::new(Vec::new()) };
}

/// `raw` as one frame at `level`, the bytes a writer gives what isn't a block, on this thread's
/// context for the level.
pub fn compress(raw: &[u8], level: i32) -> io::Result<Vec<u8>> {
    compress_as(raw, level, Holds::Other)
}

/// The frame a writer gives `raw`, which `holds` a block's edges or samples, or something else.
fn compress_as(raw: &[u8], level: i32, holds: Holds) -> io::Result<Vec<u8>> {
    SLICERS.with(|s| {
        let mut slicers = s.borrow_mut();
        let i = match slicers.iter().position(|x| x.level() == level) {
            Some(i) => i,
            None => {
                slicers.push(Slicer::new(level)?);
                slicers.len() - 1
            }
        };
        slicers[i].frame(raw, holds)
    })
}

/// The annotation bundle record's payload for `files`: their decoded length, then one zstd frame
/// of their JSON, at `level`. Files past what a reader decodes are refused.
#[cfg(feature = "encode")]
pub fn bundle_payload(
    files: &BTreeMap<String, String>,
    level: i32,
) -> Result<Vec<u8>, DecodeError> {
    let json = serde_json::to_vec(files).expect("a map of strings serialises");
    if json.len() > MAX_BUNDLE {
        return Err(corrupt(format!(
            "the sidecar's files take {} bytes, more than the {MAX_BUNDLE} an annotation bundle holds",
            json.len()
        )));
    }
    let frame = compress(&json, level).map_err(|e| DecodeError::Zstd(e.to_string()))?;
    let mut out = Vec::with_capacity(4 + frame.len());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&frame);
    Ok(out)
}

/// A frame another thread makes: the writer waits on it in file order.
#[cfg(feature = "encode")]
#[derive(Default)]
pub(crate) struct Slot {
    raw: OnceLock<Arc<Vec<u8>>>,
    frame: OnceLock<io::Result<Vec<u8>>>,
}

#[cfg(feature = "encode")]
impl Slot {
    /// Compresses what `raw` gives at `level`, both on rayon's threads.
    pub fn spawn(
        level: i32,
        holds: Holds,
        raw: impl FnOnce() -> Arc<Vec<u8>> + Send + 'static,
    ) -> Arc<Self> {
        let slot = Arc::new(Self::default());
        let filled = Arc::clone(&slot);
        rayon::spawn(move || {
            let frame = compress_as(filled.raw.get_or_init(raw), level, holds);
            let _ = filled.frame.set(frame);
        });
        slot
    }

    pub fn is_done(&self) -> bool {
        self.frame.get().is_some()
    }

    /// The decoded bytes, once they are made.
    pub fn raw(&self) -> &Arc<Vec<u8>> {
        self.raw.wait()
    }

    /// The frame, once it is done.
    pub fn frame(&self) -> io::Result<&[u8]> {
        match self.frame.wait() {
            Ok(frame) => Ok(frame),
            Err(e) => Err(io::Error::other(e.to_string())),
        }
    }
}

#[cfg(all(test, feature = "encode"))]
mod tests {
    use super::*;

    /// A frame another thread makes isn't done before its bytes are, and then holds them.
    #[test]
    fn a_frame_made_elsewhere_is_done_once_its_bytes_are_made_and_compressed() {
        let raw: Arc<Vec<u8>> = Arc::new((0..100_000u32).flat_map(u32::to_le_bytes).collect());
        let (go, wait) = std::sync::mpsc::channel();
        let made = Arc::clone(&raw);
        let slot = Slot::spawn(3, Holds::Other, move || {
            wait.recv().unwrap();
            made
        });
        assert!(!slot.is_done());
        go.send(()).unwrap();
        assert_eq!(slot.raw(), &raw);
        assert_eq!(slot.frame().unwrap(), compress(&raw, 3).unwrap());
        assert!(slot.is_done());
    }

    /// Random intervals take less room with long matches alone. Short transactions in any order take
    /// less as the level makes them. A block of edges is the shorter of the two.
    #[test]
    fn a_block_of_edges_is_the_shorter_of_its_two_frames() {
        let mut x = 88_172_645_463_325_252u64;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x >> 20
        };
        let mut intervals = |n: usize| -> Vec<u8> {
            (0..n)
                .map(|_| 4 + 4 * next().trailing_ones() as u8)
                .collect()
        };
        let random = intervals(300_000);
        let some = intervals(24_000);
        let again = (0..25_000).flat_map(|i| some.chunks(12).nth(i * i * 7 % 2_000).unwrap());
        let again: Vec<u8> = again.copied().collect();
        for level in [3, 19] {
            for (raw, long_is_shorter) in [(&random, true), (&again, false)] {
                let block = compress_as(raw, level, Holds::Edges).unwrap();
                assert_eq!(crate::inflate::inflate(&block, raw.len()).unwrap(), *raw);
                let mut s = Slicer::new(level).unwrap();
                let mut making = s.begin(raw, Holds::Edges).unwrap();
                while making.long {
                    s.step(raw, &mut making).unwrap();
                }
                let long = making.made.take().unwrap();
                assert_eq!(block == long, long_is_shorter, "level {level}");
                assert!(block.len() <= long.len());
            }
        }
    }

    #[test]
    fn a_frame_is_the_same_in_slices_however_the_calls_fall_and_decodes_whole() {
        let raw: Vec<u8> = (0..200_000u32)
            .flat_map(|i| (i / 7).to_le_bytes())
            .collect();
        let whole = compress(&raw, 3).unwrap();
        // A slice a call, with other frames between, on one context.
        let mut s = Slicer::new(3).unwrap();
        let mut other = Slicer::new(3).unwrap();
        let mut making = s.begin(&raw, Holds::Other).unwrap();
        let mut n = 0;
        let out = loop {
            n += 1;
            other.frame(&raw[..1000 + n], Holds::Other).unwrap();
            if let Some(frame) = s.step(&raw, &mut making).unwrap() {
                break frame;
            }
        };
        assert_eq!(n, raw.len().div_ceil(SLICE));
        assert_eq!(out, whole);
        assert_eq!(crate::inflate::inflate(&whole, raw.len()).unwrap(), raw);
        // On another thread.
        let made = Arc::new(raw.clone());
        assert_eq!(
            Slot::spawn(3, Holds::Other, || made).frame().unwrap(),
            whole
        );
        // Nothing at all is a frame too.
        let empty = compress(&[], 19).unwrap();
        assert_eq!(
            crate::inflate::inflate(&empty, 0).unwrap(),
            Vec::<u8>::new()
        );
    }
}
