//! What opening a decode record holds at once, counted by an allocator that tracks the bytes live:
//! a density overview read in place, refused at its first broken rule with nothing collected after
//! it, and a head's summaries built once each and never past `MAX_SUMMARIES`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use escapement_tickwave_format::decode_record::{
    Expect, Item, MAX_SUMMARIES, Opened, PREFIX, VERSION, compress_frame, record,
};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grew(by: usize) {
    PEAK.fetch_max(LIVE.fetch_add(by, Relaxed) + by, Relaxed);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) };
        LIVE.fetch_sub(layout.size(), Relaxed);
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, layout, size) };
        if !q.is_null() {
            if size > layout.size() {
                grew(size - layout.size());
            } else {
                LIVE.fetch_sub(layout.size() - size, Relaxed);
            }
        }
        q
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// Taken by every test here: the count is the whole process's, so they run one at a time.
static ONE: Mutex<()> = Mutex::new(());

fn one() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// What `f` gives, and the most it held at once past what was held before.
fn peak<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = LIVE.load(Relaxed);
    PEAK.store(before, Relaxed);
    let out = f();
    (out, PEAK.load(Relaxed).saturating_sub(before))
}

const EXPECT: Expect = Expect {
    content_id: [7; 32],
    length: 100,
};

fn varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// A record whose head decodes to `head` and whose density overview decodes to `density`, with no
/// checkpoint frame.
fn crafted(head: &[u8], density: &[u8]) -> Vec<u8> {
    let (hf, df) = (
        compress_frame(head).unwrap(),
        compress_frame(density).unwrap(),
    );
    let mut out = VERSION.to_le_bytes().to_vec();
    for n in [0, head.len(), hf.len(), density.len(), df.len()] {
        out.extend_from_slice(&(n as u32).to_le_bytes());
    }
    assert_eq!(out.len(), PREFIX);
    out.extend_from_slice(&hf);
    out.extend_from_slice(&df);
    record(&out)
}

/// A head of one SWD analysis with `n` summary items as small as they are written, each a tick
/// after the one before: 10 bytes each.
fn head_of(n: u64) -> Vec<u8> {
    let mut h = vec![7u8; 32];
    // The host version, one analysis: its id, decoder, versions, no inputs and no settings.
    h.extend_from_slice(&[1, 1, 1, b'a', 3, b's', b'w', b'd', 1, 0, 0, 0, 0]);
    varint(&mut h, n);
    for _ in 0..n {
        // Its start +1 as a zigzag, kind 0, anchor 0, discriminator 0, no parent, closed at its
        // start with no cause, no fields and no links.
        h.extend_from_slice(&[2, 0, 0, 0, 0, 1, 0, 0, 0, 0]);
    }
    // No frames.
    h.push(0);
    h
}

/// A density overview of one analysis whose `rows` rows each have no count, numbered 0 to 255 and
/// again: out of order at the 257th, which leaves the analysis without one. 3 bytes a row.
#[test]
fn a_density_overview_that_breaks_a_rule_holds_no_more_than_its_bytes() {
    let _one = one();
    let rows = 2_000_000u64;
    let mut density = vec![1];
    varint(&mut density, rows);
    for k in 0..rows {
        density.extend_from_slice(&[k as u8, 0, 0]);
    }
    let rec = crafted(&head_of(0), &density);
    let (opened, held) = peak(|| Opened::open_whole(&rec, &EXPECT).unwrap());
    let d = opened.density(0).unwrap().map(|_| ());
    assert_eq!(
        d.map_err(|e| e.0.as_str()),
        Err("density rows out of order, or one twice")
    );
    // The overview's decoded bytes, once, and nothing it held for its rows.
    assert!(
        held < density.len() + (1 << 20),
        "held {held} for a density of {} bytes",
        density.len()
    );
}

/// A head that lists past `MAX_SUMMARIES` summary items is refused once it reaches them, having
/// built no more than that many, each once.
#[test]
fn a_head_past_the_summaries_it_may_hold_is_refused_before_it_builds_them() {
    let _one = one();
    let raw = head_of(3 * MAX_SUMMARIES as u64);
    let rec = crafted(&raw, &[1, 0]);
    let (opened, held) = peak(|| Opened::open_whole(&rec, &EXPECT).map(|_| ()));
    assert_eq!(
        opened.map_err(|e| e.0),
        Err("summaries of more than 2^20 items, fields and links in all".into())
    );
    let most = raw.len() + MAX_SUMMARIES * size_of::<Item>();
    assert!(
        held < most + (1 << 20),
        "held {held} against {most}: the head's bytes and a list of the summaries it may hold"
    );
}

/// The most summaries a head may hold open: built once each, the head held in a small multiple of
/// its decoded bytes. Each item takes 128 bytes held against its 10 written, so read in one pass
/// it holds about 14 times its bytes, and built twice, once as written and once as read, about 27.
#[test]
fn the_most_summaries_a_head_holds_open_in_a_small_multiple_of_its_bytes() {
    let _one = one();
    let raw = head_of(MAX_SUMMARIES as u64);
    let rec = crafted(&raw, &[1, 0]);
    let (opened, held) = peak(|| Opened::open_whole(&rec, &EXPECT).unwrap());
    assert_eq!(opened.head.analyses[0].summaries.len(), MAX_SUMMARIES);
    assert!(
        held < 16 * raw.len(),
        "held {held}, {:.1} times the head's {} bytes",
        held as f64 / raw.len() as f64,
        raw.len()
    );
}
