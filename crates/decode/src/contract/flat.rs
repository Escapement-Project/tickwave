//! What goes between a host and a decoder in a module of its own, as bytes: a wire run's input, and
//! what a stacked run reads. Every number is little-endian, and every record has one size.
//! [`crate::external`] says what each is for.

use super::run::{Input, Reads};
#[cfg(feature = "guest")]
use super::{
    Edge, Raw,
    wire::{LINES_AT_MOST, Levels, Origin},
};
use crate::output::{CutBy, Tick};
#[cfg(feature = "guest")]
use crate::output::{FieldId, KindId, SeqId};

/// The bytes left to read. A read past them gives None.
pub(crate) struct From<'a>(pub &'a [u8]);

impl<'a> From<'a> {
    #[inline]
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (now, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*now)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }

    pub fn i64(&mut self) -> Option<i64> {
        self.array().map(i64::from_le_bytes)
    }

    /// So many records of `N` bytes, which must be there: a count is held to the bytes.
    #[inline]
    fn records<const N: usize>(&mut self, n: usize) -> Option<&'a [[u8; N]]> {
        let (now, rest) = self.0.split_at_checked(n.checked_mul(N)?)?;
        self.0 = rest;
        Some(now.as_chunks().0)
    }

    #[cfg(feature = "guest")]
    pub fn ticks(&mut self, n: usize) -> Option<Vec<Tick>> {
        let all = self.records::<8>(n)?;
        Some(all.iter().map(|&r| i64::from_le_bytes(r)).collect())
    }
}

/// Room for `n` records of `N` bytes at the end of `out`.
#[inline]
fn room<const N: usize>(out: &mut Vec<u8>, n: usize) -> &mut [[u8; N]] {
    let at = out.len();
    out.resize(at + n * N, 0);
    out[at..].as_chunks_mut().0
}

/// A number's bytes at `at` in a record.
macro_rules! fields {
    ($($put:ident $get:ident $ty:ty;)*) => {$(
        #[inline]
        fn $put<const N: usize>(r: &mut [u8; N], at: usize, v: $ty) {
            r[at..at + size_of::<$ty>()].copy_from_slice(&v.to_le_bytes());
        }

        #[inline]
        fn $get<const N: usize>(r: &[u8; N], at: usize) -> $ty {
            let mut b = [0; size_of::<$ty>()];
            b.copy_from_slice(&r[at..at + size_of::<$ty>()]);
            <$ty>::from_le_bytes(b)
        }
    )*};
}

fields! {
    put16 get16 u16;
    put32 get32 u32;
    put64 get64 u64;
    puts64 gets64 i64;
}

pub(crate) fn put_cut(by: Option<CutBy>) -> u32 {
    match by {
        None => 0,
        Some(CutBy::Gap) => 1,
        Some(CutBy::RecordingEnd) => 2,
        Some(CutBy::TooDense) => 3,
    }
}

/// None where `n` says none of them.
pub(crate) fn get_cut(n: u32) -> Option<Option<CutBy>> {
    Some(match n {
        0 => None,
        1 => Some(CutBy::Gap),
        2 => Some(CutBy::RecordingEnd),
        3 => Some(CutBy::TooDense),
        _ => return None,
    })
}

// ---- A wire run's input -------------------------------------------------------------------------

const EDGE: usize = 24;

pub(crate) fn put_input(input: &Input<'_>, room_for: usize, out: &mut Vec<u8>) {
    let head = &mut room::<48>(out, 1)[0];
    puts64(head, 0, input.at);
    puts64(head, 8, input.known);
    put64(head, 16, input.levels);
    put32(head, 24, put_cut(input.cut));
    put32(head, 28, input.origin.is_some().into());
    put32(head, 32, input.since.len() as u32);
    put32(head, 36, input.edges.len() as u32);
    put32(head, 40, room_for as u32);
    put_ticks(input.since, out);
    if let Some(o) = input.origin {
        out.extend_from_slice(&o.levels.0.to_le_bytes());
        put_ticks(&o.since, out);
    }
    for (r, e) in (room::<EDGE>(out, input.edges.len()).iter_mut()).zip(input.edges) {
        puts64(r, 0, e.at);
        put64(r, 8, e.levels);
        put64(r, 16, e.changed);
    }
}

fn put_ticks(ticks: &[Tick], out: &mut Vec<u8>) {
    for t in ticks {
        out.extend_from_slice(&t.to_le_bytes());
    }
}

/// An input that a module was given: what it reads of it is kept from call to call, for its room.
#[cfg(feature = "guest")]
#[derive(Default)]
pub(crate) struct Taken {
    edges: Vec<Edge>,
    since: Vec<Tick>,
    levels: Levels,
    at: Tick,
    known: Tick,
    cut: Option<CutBy>,
    origin: Option<Origin>,
    pub room: usize,
}

#[cfg(feature = "guest")]
impl Taken {
    /// Reads an input. None where the bytes are none.
    pub fn read(&mut self, bytes: &[u8]) -> Option<()> {
        let mut from = From(bytes);
        let head = &from.records::<48>(1)?[0];
        (self.at, self.known) = (gets64(head, 0), gets64(head, 8));
        self.levels = get64(head, 16);
        self.cut = get_cut(get32(head, 24))?;
        let lines = get32(head, 32) as usize;
        if lines > LINES_AT_MOST {
            return None;
        }
        self.room = get32(head, 40) as usize;
        self.since = from.ticks(lines)?;
        self.origin = match get32(head, 28) {
            0 => None,
            _ => Some(Origin {
                levels: Raw(from.u64()?),
                since: from.ticks(lines)?,
            }),
        };
        let edges = from.records::<EDGE>(get32(head, 36) as usize)?;
        self.edges.clear();
        self.edges.extend(edges.iter().map(|r| Edge {
            at: gets64(r, 0),
            levels: get64(r, 8),
            changed: get64(r, 16),
        }));
        Some(())
    }

    pub fn input(&self) -> Input<'_> {
        Input {
            edges: &self.edges,
            levels: self.levels,
            since: &self.since,
            at: self.at,
            known: self.known,
            cut: self.cut,
            origin: self.origin.as_ref(),
        }
    }
}

// ---- What a stacked run reads --------------------------------------------------------------------

pub(crate) fn put_reads(reads: &[Reads], out: &mut Vec<u8>) {
    let mut n = |v: u32| out.extend_from_slice(&v.to_le_bytes());
    n(reads.len() as u32);
    for r in reads {
        n(r.kind.0.into());
        n(r.follows.into());
        n(r.fields.len() as u32);
        n(r.seqs.len() as u32);
        r.fields.iter().for_each(|f| n(f.0.into()));
        (r.seqs.iter()).for_each(|s| n(s.map_or(u32::MAX, |s| s.0.into())));
    }
}

#[cfg(feature = "guest")]
pub(crate) fn get_reads(from: &mut From<'_>) -> Option<Vec<Reads>> {
    let n = from.u32()?;
    let mut reads = vec![];
    for _ in 0..n {
        let kind = KindId(from.u32()?.try_into().ok()?);
        let follows = from.u32()? != 0;
        let (fields, seqs) = (from.u32()?, from.u32()?);
        let id = |n: u32| u16::try_from(n).ok();
        let fields = (0..fields).map(|_| from.u32().and_then(id).map(FieldId));
        let fields = fields.collect::<Option<_>>()?;
        let seqs = (0..seqs).map(|_| from.u32().map(|n| id(n).map(SeqId)));
        let seqs = seqs.collect::<Option<_>>()?;
        reads.push(Reads {
            kind,
            fields,
            seqs,
            follows,
        });
    }
    Some(reads)
}
