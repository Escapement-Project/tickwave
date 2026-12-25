//! A recording's bytes as a worker that fetches them holds them: the ranges it has fetched ahead or
//! read, kept up to a bound, the least recently read let go first, and those of the decode record
//! kept whatever the bound. A read none of them holds whole goes to the worker's synchronous fetch,
//! and is kept too. While a plan is made, such a read fails instead and is noted, for the worker
//! to fetch the ranges a plan needs before it plans again, and no range is let go, so a plan
//! finds every range handed in for it.

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::Bytes;

/// Where a read the held ranges don't cover goes: a synchronous range request, or a local file's
/// synchronous read. An error of kind `WouldBlock` says the bytes aren't here yet, as a plan's does:
/// the host reads them ahead, and asks again.
pub trait Fetch: Send + Sync {
    fn fetch(&self, offset: u64, len: usize) -> io::Result<Vec<u8>>;
}

struct Range {
    bytes: Arc<Vec<u8>>,
    /// When it was last read, by the count of reads.
    used: u64,
}

struct Inner {
    ranges: BTreeMap<u64, Range>,
    /// Each range's offset by when it was last read, which no two share.
    by_use: BTreeMap<u64, u64>,
    at_most: usize,
    /// What the ranges outside `kept` hold.
    bytes: usize,
    /// The longest range it has held: none starting further before a read holds it.
    longest: u64,
    reads: u64,
    /// The whole file, where a server sent it whole.
    whole: Option<Arc<Vec<u8>>>,
    /// The decode record's span of the file, whose ranges are never let go.
    kept: std::ops::Range<u64>,
    planning: Option<Plan>,
    /// Reads the synchronous fetch served: how many, and their bytes.
    fetched: (u64, u64),
}

/// A plan being made: the reads none of the ranges holds, and the count of reads it began at.
struct Plan {
    missed: Vec<(u64, u32)>,
    since: u64,
}

impl Inner {
    /// Lets go of the range from `offset`.
    fn remove(&mut self, offset: u64) {
        let Some(r) = self.ranges.remove(&offset) else {
            return;
        };
        self.by_use.remove(&r.used);
        if !self.kept.contains(&offset) {
            self.bytes = self.bytes.saturating_sub(r.bytes.len());
        }
    }
}

/// A recording's bytes: what the worker fetched, and its fetch for the rest.
pub struct Held {
    size: u64,
    inner: Mutex<Inner>,
    fetch: Box<dyn Fetch>,
}

impl Held {
    /// The bytes of a file of `size` bytes, read through `fetch` where none are held.
    pub fn new(size: u64, fetch: Box<dyn Fetch>, at_most: usize) -> Self {
        Self {
            size,
            inner: Mutex::new(Inner {
                ranges: BTreeMap::new(),
                by_use: BTreeMap::new(),
                at_most,
                bytes: 0,
                longest: 0,
                reads: 0,
                whole: None,
                kept: 0..0,
                planning: None,
                fetched: (0, 0),
            }),
            fetch,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Holds `bytes` from `offset`, as a fetch ahead gave them.
    pub fn add(&self, offset: u64, bytes: Vec<u8>) {
        let mut g = self.lock();
        g.reads += 1;
        let used = g.reads;
        let kept = g.kept.contains(&offset);
        if !kept {
            g.bytes = g.bytes.saturating_add(bytes.len());
        }
        g.longest = g.longest.max(bytes.len() as u64);
        let old = g.ranges.insert(
            offset,
            Range {
                bytes: Arc::new(bytes),
                used,
            },
        );
        g.by_use.insert(used, offset);
        if let Some(old) = old {
            g.by_use.remove(&old.used);
            if !kept {
                g.bytes = g.bytes.saturating_sub(old.bytes.len());
            }
        }
        self.let_go(&mut g);
    }

    /// Holds the whole file, as a server that ignores ranges sent it: every read is served from
    /// it from then on.
    pub fn whole(&self, bytes: Vec<u8>) {
        let mut g = self.lock();
        g.whole = Some(Arc::new(bytes));
        g.ranges.clear();
        g.by_use.clear();
        g.bytes = 0;
        g.longest = 0;
    }

    /// Keeps whatever it holds of `span`, the decode record's place in the file, however much the
    /// rest holds. Kept again, as each bind and change keeps it, it counts the rest afresh.
    pub fn keep(&self, span: std::ops::Range<u64>) {
        let mut g = self.lock();
        let bytes = (g.ranges.iter())
            .filter(|(o, _)| !span.contains(o))
            .map(|(_, r)| r.bytes.len())
            .sum();
        (g.bytes, g.kept) = (bytes, span);
        self.let_go(&mut g);
    }

    /// Whether a read of `len` bytes from `offset` is served without a fetch.
    pub fn holds(&self, offset: u64, len: u64) -> bool {
        let g = self.lock();
        g.whole.is_some() || covering(&g, offset, len).is_some()
    }

    /// Keeps `bytes` at most from now on, the decode record's aside.
    pub fn keep_at_most(&self, bytes: usize) {
        let mut g = self.lock();
        g.at_most = bytes;
        self.let_go(&mut g);
    }

    /// Starts a plan, or goes on with the one started: from now until `planned`, a read none of the
    /// ranges holds fails, and none of them is let go.
    pub fn planning(&self) {
        let mut g = self.lock();
        let since = g.reads + 1;
        let missed = vec![];
        g.planning.get_or_insert(Plan { missed, since });
    }

    /// Ends a plan, with the reads it couldn't make.
    pub fn planned(&self) -> Vec<(u64, u32)> {
        let mut g = self.lock();
        let plan = g.planning.take();
        self.let_go(&mut g);
        plan.map_or(vec![], |p| p.missed)
    }

    /// Ends a plan whose reader refused what it read: lets go of every range the plan read or was
    /// handed, so that bytes that came wrong are fetched afresh by the next.
    pub fn refused(&self) {
        let mut g = self.lock();
        if let Some(plan) = g.planning.take() {
            let read: Vec<u64> = g.by_use.range(plan.since..).map(|(_, &o)| o).collect();
            read.into_iter().for_each(|o| g.remove(o));
        }
        self.let_go(&mut g);
    }

    /// How many reads the synchronous fetch served, and their bytes.
    pub fn fetched(&self) -> (u64, u64) {
        self.lock().fetched
    }

    /// Lets go of the least recently read ranges outside the record until the rest fit.
    fn let_go(&self, g: &mut Inner) {
        let mut past = g.bytes.saturating_sub(g.at_most);
        if g.planning.is_some() || past == 0 {
            return;
        }
        let mut oldest = Vec::new();
        for &offset in g.by_use.values().filter(|o| !g.kept.contains(o)) {
            if past == 0 {
                break;
            }
            past = past.saturating_sub(g.ranges.get(&offset).map_or(0, |r| r.bytes.len()));
            oldest.push(offset);
        }
        oldest.into_iter().for_each(|o| g.remove(o));
    }
}

/// A range that holds `len` bytes from `offset` whole, if one does: the latest starting at or
/// before it that reaches its end.
fn covering(g: &Inner, offset: u64, len: u64) -> Option<(u64, Arc<Vec<u8>>)> {
    let end = offset.checked_add(len)?;
    let mut near = g.ranges.range(offset.saturating_sub(g.longest)..=offset);
    let (&from, r) = near.rfind(|(from, r)| from.saturating_add(r.bytes.len() as u64) >= end)?;
    Some((from, Arc::clone(&r.bytes)))
}

impl Bytes for Held {
    fn size(&self) -> io::Result<u64> {
        Ok(self.size)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let len = buf.len() as u64;
        let end = offset.checked_add(len).filter(|&e| e <= self.size);
        let Some(end) = end else {
            return Err(io::ErrorKind::UnexpectedEof.into());
        };
        {
            let mut g = self.lock();
            if let Some(w) = &g.whole {
                let w = Arc::clone(w);
                let (a, b) = (offset as usize, end as usize);
                let slice = w.get(a..b).ok_or(io::ErrorKind::UnexpectedEof)?;
                buf.copy_from_slice(slice);
                return Ok(());
            }
            if let Some((from, bytes)) = covering(&g, offset, len) {
                g.reads += 1;
                let used = g.reads;
                if let Some(r) = g.ranges.get_mut(&from) {
                    let was = std::mem::replace(&mut r.used, used);
                    g.by_use.remove(&was);
                    g.by_use.insert(used, from);
                }
                let a = (offset - from) as usize;
                buf.copy_from_slice(&bytes[a..a + buf.len()]);
                return Ok(());
            }
            if let Some(plan) = &mut g.planning {
                plan.missed
                    .push((offset, u32::try_from(len).unwrap_or(u32::MAX)));
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "planning: these bytes are not here yet",
                ));
            }
        }
        let got = self.fetch.fetch(offset, buf.len())?;
        if got.len() != buf.len() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                format!(
                    "asked for {} bytes from {offset}, got {}",
                    buf.len(),
                    got.len()
                ),
            ));
        }
        buf.copy_from_slice(&got);
        let mut g = self.lock();
        g.fetched = (g.fetched.0 + 1, g.fetched.1 + len);
        drop(g);
        self.add(offset, got);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of `n` bytes, each its offset's low byte, that counts its fetches.
    struct Counted(u64, std::sync::atomic::AtomicU64);

    impl Fetch for Counted {
        fn fetch(&self, offset: u64, len: usize) -> io::Result<Vec<u8>> {
            self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if offset + len as u64 > self.0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            Ok((offset..offset + len as u64).map(|b| b as u8).collect())
        }
    }

    fn read(h: &Held, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        let mut buf = vec![0; len];
        h.read_at(offset, &mut buf).map(|()| buf)
    }

    #[test]
    fn a_read_is_served_from_what_is_held_and_fetched_once_otherwise() {
        let h = Held::new(1000, Box::new(Counted(1000, 0.into())), 1 << 20);
        h.add(100, (100..200u64).map(|b| b as u8).collect());
        assert_eq!(read(&h, 120, 10).unwrap(), (120..130).collect::<Vec<u8>>());
        assert_eq!(h.fetched(), (0, 0), "held");
        assert_eq!(read(&h, 190, 20).unwrap(), (190..210).collect::<Vec<u8>>());
        assert_eq!(h.fetched(), (1, 20), "across the held range's end: fetched");
        read(&h, 190, 20).unwrap();
        assert_eq!(h.fetched(), (1, 20), "then held");
        assert!(read(&h, 995, 10).is_err(), "past the end");
    }

    #[test]
    fn a_plan_notes_what_it_lacks_instead_of_fetching_it() {
        let h = Held::new(1000, Box::new(Counted(1000, 0.into())), 1 << 20);
        h.planning();
        let e = read(&h, 10, 5).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(h.planned(), [(10, 5)]);
        assert_eq!(h.fetched(), (0, 0));
        read(&h, 10, 5).unwrap();
        assert_eq!(h.fetched(), (1, 5), "fetched once the plan is made");
    }

    #[test]
    fn a_plan_keeps_what_is_handed_in_for_it_whatever_the_bound() {
        let h = Held::new(1000, Box::new(Counted(1000, 0.into())), 150);
        h.planning();
        h.add(0, vec![0; 100]);
        h.add(200, vec![0; 100]);
        assert!(h.holds(0, 100) && h.holds(200, 100), "past the bound");
        read(&h, 0, 100).unwrap();
        assert_eq!(h.planned(), []);
        assert!(h.holds(0, 100), "read last");
        assert!(!h.holds(200, 100), "let go once the plan is made");
        h.keep_at_most(0);
        assert!(!h.holds(0, 100), "a smaller bound lets go at once");
        h.keep_at_most(100);
        h.add(400, vec![0; 100]);
        assert!(h.holds(400, 100), "a larger one keeps again");
    }

    #[test]
    fn a_refused_plan_lets_go_of_what_it_read_and_nothing_else() {
        let h = Held::new(1000, Box::new(Counted(1000, 0.into())), 1 << 20);
        for o in [0, 100, 200] {
            h.add(o, vec![0; 100]);
        }
        h.planning();
        h.add(300, vec![0; 100]);
        // Asked again as the next range is handed in: the same plan.
        h.planning();
        h.add(400, vec![0; 100]);
        read(&h, 110, 20).unwrap();
        h.refused();
        let held: Vec<u64> = [0, 100, 200, 300, 400]
            .into_iter()
            .filter(|&o| h.holds(o, 100))
            .collect();
        assert_eq!(held, [0, 200], "what the plan neither read nor was handed");
        // The bound counts what is left: room for 50 bytes past the two.
        h.keep_at_most(250);
        h.add(500, vec![0; 50]);
        assert!(h.holds(0, 100) && h.holds(200, 100) && h.holds(500, 50));
        read(&h, 110, 20).unwrap();
        assert_eq!(h.fetched(), (1, 20), "fetched, the plan over");
    }

    #[test]
    fn the_least_recently_read_goes_first_and_the_records_bytes_stay() {
        let h = Held::new(10_000, Box::new(Counted(10_000, 0.into())), 250);
        h.keep(9_000..10_000);
        h.add(9_000, vec![0; 500]);
        h.add(0, vec![0; 100]);
        h.add(1_000, vec![0; 100]);
        read(&h, 0, 10).unwrap();
        h.add(2_000, vec![0; 100]);
        assert!(h.holds(0, 100) && h.holds(2_000, 100) && h.holds(9_000, 500));
        assert!(!h.holds(1_000, 100), "the least recently read let go");
    }

    /// The record's span kept again, as a session's every change keeps it, counts the rest
    /// afresh: the ranges outside it stay within the bound.
    #[test]
    fn the_bound_holds_however_often_the_records_span_is_kept() {
        let h = Held::new(10_000, Box::new(Counted(10_000, 0.into())), 250);
        h.keep(9_000..10_000);
        h.add(9_000, vec![0; 500]);
        h.add(0, vec![0; 100]);
        h.add(1_000, vec![0; 100]);
        for _ in 0..3 {
            h.keep(9_000..10_000);
        }
        h.add(2_000, vec![0; 100]);
        h.add(3_000, vec![0; 100]);
        let held: Vec<u64> = [0, 1_000, 2_000, 3_000]
            .into_iter()
            .filter(|&o| h.holds(o, 100))
            .collect();
        assert_eq!(held, [2_000, 3_000], "the two read last, 200 bytes of 250");
        assert!(h.holds(9_000, 500), "the record's bytes stay");
    }

    /// A read inside a range that starts before a later, shorter one is served from it.
    #[test]
    fn a_read_inside_an_earlier_longer_range_is_served_from_it() {
        let h = Held::new(1000, Box::new(Counted(1000, 0.into())), 1 << 20);
        h.add(0, (0..600u64).map(|b| b as u8).collect());
        h.add(100, (100..120u64).map(|b| b as u8).collect());
        assert!(h.holds(300, 10));
        assert_eq!(read(&h, 300, 10).unwrap(), (44..54).collect::<Vec<u8>>());
        assert_eq!(read(&h, 110, 5).unwrap(), (110..115).collect::<Vec<u8>>());
        assert_eq!(h.fetched(), (0, 0), "held: nothing fetched");
        assert!(!h.holds(590, 20), "past every range's end");
    }

    #[test]
    fn a_whole_file_serves_every_read() {
        let h = Held::new(100, Box::new(Counted(0, 0.into())), 1 << 20);
        h.whole((0..100u8).collect());
        assert_eq!(read(&h, 90, 10).unwrap(), (90..100).collect::<Vec<u8>>());
        assert_eq!(h.fetched(), (0, 0));
    }
}
