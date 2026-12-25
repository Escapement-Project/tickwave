//! Decoders that call at random. Each call and each answer goes into what they give, so what they
//! give is the same whatever reads the input comes in only where every answer is.
//!
//! `FROM` and `TO` give the seeds to run, for a longer run than the suite's.

use super::kit::*;
use crate::{
    contract::*,
    host::Bound,
    output::{Element, Id, Span, Status, Tick},
    schema::Definition,
};
use serde::{Deserialize, Serialize};
use std::cell::Cell;

thread_local! {
    /// What the next decoder made calls by.
    static SEED: Cell<u64> = const { Cell::new(0) };
}

const LINES: u8 = 3;

fn mix(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29)
}

/// How often a decoder starts an item where it may not, or has another habit that stops it: never
/// for most seeds, so that they read to the end.
fn rarely(seed: u64, r: &mut fastrand::Rng) -> bool {
    seed.is_multiple_of(4) && r.u32(..200) == 0
}

struct Frames {
    seed: u64,
}

#[derive(Serialize, Deserialize)]
struct State {
    hash: Raw,
    open: Option<Id>,
}

#[derive(Default)]
struct Frame {
    hash: u64,
    /// Where what it gives starts: at its first edge, or at the edge that ended the last frame.
    start: Option<Tick>,
    /// The last tick it knows of.
    last: Option<Tick>,
}

impl Frames {
    /// Makes a few calls on the wire. `Err` is what one of them gave.
    fn calls(r: &mut fastrand::Rng, wire: &mut Wire<'_>, f: &mut Frame) -> Result<(), Stop> {
        let (mut waited, mut before, mut kept) = (false, None, None);
        for _ in 0..r.usize(1..=6) {
            let line = r.u8(..LINES);
            let call = r.u8(..15);
            if !waited && (4..=6).contains(&call) {
                before = None;
            }
            let said = match call {
                0 => wire.high(line).into(),
                1 | 2 => {
                    let t = wire.since(line);
                    let last = (0..LINES).map(|l| wire.since(l)).max();
                    f.last = f.last.max(last);
                    if !waited && last == Some(t) {
                        before = last;
                    }
                    t as u64
                }
                3 => wire.held_from(line) as u64,
                4..=6 => {
                    let e = match r.u8(..3) {
                        0 => wire.turn(line, r.bool())?,
                        1 => wire.find(|e| e.changed(line) || e.after(2) && e.changed(0))?,
                        _ => wire.rise(line)?,
                    };
                    e.at as u64 ^ u64::from(e.before(0)) << 62
                }
                7 | 8 => wire.next()?.at as u64,
                9 => wire.peek()?.at as u64,
                10 => {
                    let Some(last) = f.last else { continue };
                    // Behind the cursor too, as far as the frame goes.
                    let first = wire.passed().first().map_or(last, |e| e.at);
                    let t = match r.bool() {
                        true => last + r.i64(0..30),
                        false => r.i64(first..=last),
                    };
                    wire.level_at(line, t)?.into()
                }
                11 => {
                    let Some(last) = f.last else { continue };
                    let t = last + r.i64(0..60);
                    wire.change_before(line, t)?.map_or(t, |e| e.at) as u64
                }
                12 => (wire.passed().iter()).fold(0, |h, e| mix(h, e.at as u64)),
                13 => {
                    kept = Some(wire.clone());
                    1
                }
                // Looks ahead, and may take how far that came for an answer.
                _ => {
                    let mut ahead = kept.clone().unwrap_or_else(|| wire.clone());
                    let mut h = 0;
                    for _ in 0..r.usize(1..=9) {
                        match ahead.next() {
                            Ok(e) => h = mix(h, e.at as u64),
                            Err(stop) if r.bool() => return Err(stop),
                            Err(_) => break,
                        }
                    }
                    h
                }
            };
            waited |= call >= 4 && call != 12;
            f.hash = mix(f.hash, said);
            f.last = f.last.max(wire.passed().last().map(|e| e.at));
            f.start = before.or(wire.passed().first().map(|e| e.at));
        }
        Ok(())
    }
}

impl WireDecoder for Frames {
    type State = State;
    type Frame<'a> = Frame;

    fn definition() -> Definition {
        blank()
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self { seed: SEED.get() })
    }

    fn start(&self, _: Option<Tick>) -> State {
        State {
            hash: Raw(1),
            open: None,
        }
    }

    fn read(&self, state: &State, wire: &mut Wire<'_>) -> Result<Frame, Stop> {
        let mut r = fastrand::Rng::with_seed(mix(self.seed, state.hash.0));
        let mut f = Frame::default();
        match Self::calls(&mut r, wire, &mut f) {
            Err(stop) if r.bool() => return Err(stop),
            // Makes a frame of what it has all the same, as `while let Ok(e) = wire.next()` does.
            Err(_) => f.hash = mix(f.hash, 7),
            Ok(()) => {}
        }
        // Passes an edge, nearly always.
        if wire.passed().is_empty() && r.u8(..8) > 0 {
            let e = wire.next()?;
            f.last = f.last.max(Some(e.at));
            f.start = f.start.or(Some(e.at));
        }
        if rarely(self.seed, &mut r) {
            f.start = f.start.map(|t| t - r.i64(1..20));
        }
        Ok(f)
    }

    fn take(&self, state: &mut State, f: Frame, out: &mut Out<'_>) {
        state.hash = Raw(mix(state.hash.0, f.hash));
        let mut r = fastrand::Rng::with_seed(state.hash.0);
        let Some(start) = f.start else { return };
        let end = f.last.map_or(start, |t| t.max(start));
        for _ in 0..r.usize(..3) {
            let mut item = out.item(PART_KIND, start);
            item.set(A, Val::Word(f.hash));
            item.child(PART_KIND, start).close(end);
            item.close(end);
        }
        match state.open.take() {
            None if r.bool() => state.open = Some(out.item(WHOLE_KIND, start).id()),
            None => {}
            Some(id) => {
                let mut item = out.again(id);
                item.part(A, Val::Word(f.hash), Span { start, end });
                item.elements(BITS, [element(start, end)]);
                match r.bool() {
                    true => drop(item.close(end)),
                    false => state.open = Some(id),
                }
            }
        }
    }

    fn begin(&self, state: &mut State, at: Tick, out: &mut Out<'_>) {
        state.hash = Raw(mix(state.hash.0, at as u64));
        out.item(PART_KIND, at).close(at);
    }

    fn cut(&self, state: &mut State, cut: Cut, out: &mut Out<'_>) {
        state.hash = Raw(mix(state.hash.0, cut.at as u64 ^ (cut.by as u64) << 60));
        if let Some(id) = state.open.take() {
            out.again(id).cut(cut.at, Status::Complete, cut.by);
        }
    }
}

fn element(start: Tick, end: Tick) -> Element {
    Element {
        at: start,
        cell: Span { start, end },
        value: 1,
    }
}

/// Holds back a few edges, for as long as it likes, and gives an item from any of them.
struct Edges {
    seed: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Held {
    hash: Raw,
    edges: Vec<Tick>,
}

impl EdgeDecoder for Edges {
    type State = Held;

    fn definition() -> Definition {
        blank()
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self { seed: SEED.get() })
    }

    fn start(&self, _: Option<Tick>) -> Held {
        Held::default()
    }

    fn edge(&self, s: &mut Held, e: &Edge, out: &mut Out<'_>) {
        let levels = (0..LINES).fold(0, |v, l| {
            v << 2 | u64::from(e.before(l)) << 1 | u64::from(e.after(l))
        });
        s.hash = Raw(mix(mix(self.seed, s.hash.0), e.at as u64 ^ levels << 50));
        s.edges.push(e.at);
        let mut r = fastrand::Rng::with_seed(s.hash.0);
        if r.u8(..3) == 0 {
            let taken = r.usize(1..=s.edges.len());
            for &t in &s.edges[..taken] {
                if r.bool() {
                    let mut item = out.item(PART_KIND, t);
                    item.set(A, Val::Word(s.hash.0));
                    item.close(e.at);
                }
            }
            s.edges.drain(..taken);
        }
        if rarely(self.seed, &mut r) {
            if r.bool() {
                out.item(PART_KIND, e.at - 200).close(e.at);
            } else {
                s.edges.insert(0, e.at - 200);
            }
        }
    }

    fn cut(&self, s: &mut Held, _: Cut, out: &mut Out<'_>) -> Option<Tick> {
        let edges = std::mem::take(&mut s.edges);
        if let Some(&t) = edges.first() {
            out.item(PART_KIND, t).close(t);
        }
        edges.get(1).copied()
    }

    fn holds(&self, s: &Held) -> Option<Tick> {
        s.edges.first().copied()
    }
}

/// Lines on a coarse grid, so that they share ticks and one may change twice at a tick, in several
/// stretches.
fn random_lines(r: &mut fastrand::Rng) -> Lines {
    let grid = r.i64(1..=5);
    let (mut stretches, mut at) = (vec![], r.i64(0..3) * 7);
    for _ in 0..r.usize(1..=4) {
        let (start, levels) = (at, r.u64(..1 << LINES));
        let (mut now, mut changes) = (levels, vec![]);
        let mut t = start + r.i64(0..=3) * grid;
        for _ in 0..r.usize(0..=120) {
            t += [0, 1, 1, 2, 3, 40][r.usize(..6)] * grid;
            changes.push((t, r.u8(..LINES)));
        }
        changes.sort_by_key(|&c| c);
        let changes = (changes.into_iter())
            .map(|(t, line)| {
                now ^= 1 << line;
                (t, line, now >> line & 1 == 1)
            })
            .collect();
        let end = t + r.i64(1..=50);
        stretches.push(Stretch {
            start,
            end,
            levels,
            changes,
        });
        at = end + r.i64(1..=20);
    }
    let end = stretches.last().map_or(0, |s| s.end) + [0, 25][r.usize(..2)];
    Lines {
        lines: LINES.into(),
        stretches,
        end,
    }
}

/// Runs `cases` seeds of `make`'s decoder every way. Gives how many broke a rule.
fn at_random(make: Make<'_>, cases: u64) -> usize {
    let of = |name: &str| std::env::var(name).ok().and_then(|v| v.parse().ok());
    let seeds = of("FROM").unwrap_or(0)..of("TO").unwrap_or(cases);
    let (mut items, mut broke) = (0, 0);
    for seed in seeds {
        let mut r = fastrand::Rng::with_seed(seed);
        SEED.set(seed);
        let lines = random_lines(&mut r);
        let holds = [5, 12, 40, 1 << 16][r.usize(..4)];
        let mut ways = vec![];
        for (fill, restored) in [
            (1, false),
            (r.usize(2..9), false),
            (256, false),
            (1, true),
            (r.usize(2..40), true),
        ] {
            for creep in [None, Some(r.i64(1..20)), Some(r.i64(20..200))] {
                ways.push(Ways {
                    fill,
                    creep,
                    room: [1, 3, 1 << 14][r.usize(..3)],
                    restored,
                    holds,
                });
            }
        }
        let whole = run(make, &lines, Ways { holds, ..WHOLE });
        for how in ways {
            let ran = run(make, &lines, how);
            assert!(
                ran == whole,
                "seed {seed}, {how:?}: {}",
                differ(&ran, &whole)
            );
        }
        let mut ids: Vec<Id> = whole.items().filter(|i| i.opens).map(|i| i.id).collect();
        ids.sort_unstable();
        // One that starts an item where it may not may go back to an anchor it had.
        assert!(
            seed.is_multiple_of(4) || ids.windows(2).all(|w| w[0] != w[1]),
            "seed {seed}: an id twice"
        );
        items += whole.items().count();
        broke += usize::from(whole.broke.is_some());
    }
    println!("{items} items, and {broke} broke a rule");
    broke
}

#[test]
fn a_reader_of_frames_gives_the_same_whatever_the_reads() {
    let broke = at_random(&frames::<Frames>, 200);
    assert!(broke > 0);
}

#[test]
fn a_reader_of_edges_gives_the_same_whatever_the_reads() {
    let broke = at_random(&edges::<Edges>, 200);
    assert!(broke > 0);
}
