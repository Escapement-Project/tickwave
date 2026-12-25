//! SPI as a newcomer may write it. None of these habits shows how the host cut its input, and what
//! the cursor answers is what the lines did.

use super::kit::*;
use crate::{
    contract::*,
    output::{Id, Tick},
};

const CS: u8 = 0;
const SCK: u8 = 1;
const MOSI: u8 = 2;

/// None of these.
const PLAIN: u8 = 0;
/// Asks for a level before it looks for the select, rather than after.
const LEVEL_FIRST: u8 = 1;
/// Takes a word's bits for as long as there are edges: `while let Ok(e) = wire.next()`.
const SWALLOWS: u8 = 2;
/// As that, and goes on to use the cursor once a wait of a clone of it ran out.
const GOES_ON: u8 = 3;
/// Looks for the clock's rises alone, and so passes a deselect.
const SKIPS: u8 = 4;
/// Asks `before` where it means `since`.
const BEFORE: u8 = 5;
/// Clones the cursor before it looks for the select, and reads on with the clone after.
const CLONES: u8 = 6;
/// Gives a frame where the input ends in its find.
const ENDS: u8 = 7;

struct Spi<const HABIT: u8>;

enum Part {
    /// The select, and something it noted there.
    Select(Tick, u64),
    /// Bits up to a byte of them: where the first and last were sampled, and how many.
    Byte(Tick, Tick, u64, u32),
    Deselect(Tick, Tick),
}

impl<const HABIT: u8> WireDecoder for Spi<HABIT> {
    type State = Option<Id>;
    type Frame<'a> = Part;

    plain!();

    fn start(&self, _: Option<Tick>) -> Self::State {
        None
    }

    fn read(&self, open: &Self::State, wire: &mut Wire<'_>) -> Result<Part, Stop> {
        if open.is_none() {
            let ahead = (HABIT == CLONES).then(|| wire.clone());
            let level = HABIT == LEVEL_FIRST && wire.high(MOSI);
            let at = match wire.fall(CS) {
                Err(stop) if HABIT == ENDS => stop.cut().ok_or(stop)?.at,
                e => e?.at,
            };
            let noted = match ahead {
                Some(mut ahead) => ahead.next()?.at as u64,
                None => level.into(),
            };
            return Ok(Part::Select(at, noted));
        }
        if HABIT == SKIPS && wire.high(CS) {
            let at = wire.since(CS);
            return Ok(Part::Deselect(at, at));
        }
        let (mut first, mut last, mut byte, mut n) = (None, 0, 0, 0);
        if HABIT == GOES_ON {
            let mut ahead = wire.clone();
            let ended = loop {
                match ahead.next() {
                    Ok(e) if e.rose(CS) => break true,
                    Ok(_) => {}
                    Err(_) => break false,
                }
            };
            // Never so in a transaction, but as far as the host has read it.
            if !ended {
                let t = wire.next()?.at;
                wire.level_at(MOSI, t - 10_000)?;
            }
        }
        while n < 8 {
            let e = match HABIT {
                SKIPS => wire.rise(SCK)?,
                SWALLOWS if n > 0 => match wire.next() {
                    Ok(e) => e,
                    Err(_) => break,
                },
                _ => wire.next()?,
            };
            if e.rose(CS) {
                let clock = match HABIT {
                    BEFORE => wire.held_from(SCK),
                    _ => wire.since(SCK),
                };
                return Ok(Part::Deselect(e.at, clock));
            }
            if e.rose(SCK) {
                first.get_or_insert(e.at);
                (byte, n, last) = (byte << 1 | u64::from(e.before(MOSI)), n + 1, e.at);
            }
        }
        Ok(Part::Byte(first.unwrap_or(last), last, byte, n as u32))
    }

    fn take(&self, open: &mut Self::State, part: Part, out: &mut Out<'_>) {
        match part {
            Part::Select(at, noted) => {
                let mut item = out.item(WHOLE_KIND, at);
                item.set(B, Val::Word(noted));
                *open = Some(item.id());
            }
            Part::Byte(first, last, byte, bits) => {
                let mut item = out.item(PART_KIND, first);
                item.set(A, Val::Word(byte)).set(B, Val::Word(bits.into()));
                item.close(last + 1);
            }
            Part::Deselect(at, clock) => {
                if let Some(id) = open.take() {
                    let mut item = out.again(id);
                    item.set(B, Val::Word(clock as u64));
                    item.close(at);
                }
            }
        }
    }

    fn cut(&self, open: &mut Self::State, cut: Cut, out: &mut Out<'_>) {
        if let Some(id) = open.take() {
            out.again(id).close(cut.at);
        }
    }
}

fn never_shows<const HABIT: u8>() {
    for seed in 0..6 {
        for shared in [false, true] {
            let lines = spi(seed, 30, 6, shared);
            let ran = alike(&frames::<Spi<HABIT>>, &lines, &ways());
            assert_eq!(ran.why(), None);
            assert!(ran.items().count() > 60);
        }
    }
}

#[test]
fn a_level_asked_before_a_find_is_the_same_whatever_the_reads() {
    never_shows::<LEVEL_FIRST>();
}

#[test]
fn a_frame_made_after_a_wait_ran_out_is_read_again() {
    never_shows::<SWALLOWS>();
}

#[test]
fn nothing_a_read_does_once_a_wait_ran_out_counts() {
    never_shows::<GOES_ON>();
}

#[test]
fn a_find_that_passes_another_lines_edge_is_the_same_whatever_the_reads() {
    never_shows::<SKIPS>();
}

#[test]
fn before_a_line_the_edge_did_not_change_is_the_same_whatever_the_reads() {
    never_shows::<BEFORE>();
}

#[test]
fn a_clone_reads_on_from_where_it_was_made() {
    never_shows::<CLONES>();
}

#[test]
fn a_find_that_comes_to_the_inputs_end_makes_no_frame() {
    let lines = spi(1, 30, 6, false);
    let ran = alike(&frames::<Spi<ENDS>>, &lines, &ways());
    let selects = |ran: &Ran| {
        ran.items()
            .filter(|i| i.id.kind == WHOLE_KIND && i.opens)
            .count()
    };
    assert_eq!((selects(&ran), ran.why()), (30, None));
}

/// The bytes that `MOSI` holds at the clock's rises between a select and its deselect, read off the
/// changes themselves.
fn sent(lines: &Lines) -> Vec<u64> {
    let (mut bits, mut bytes) = (vec![], vec![]);
    let mut now = [true, false, false];
    for tick in lines.stretches[0].changes.chunk_by(|a, b| a.0 == b.0) {
        let was = now;
        for &(_, line, level) in tick {
            now[usize::from(line)] = level;
        }
        if !was[1] && now[1] && !now[0] {
            bits.push(was[2]);
        }
        if bits.len() == 8 {
            bytes.push(bits.drain(..).fold(0, |v, b| v << 1 | u64::from(b)));
        }
    }
    bytes
}

#[test]
fn bytes_read_as_they_were_sent() {
    for shared in [false, true] {
        let lines = spi(3, 40, 6, shared);
        let ran = alike(&frames::<Spi<PLAIN>>, &lines, &ways());
        let bytes = (ran.items()).filter(|i| i.id.kind == PART_KIND && i.fields[1].1 == "8");
        let read: Vec<u64> = bytes.map(|i| i.fields[0].1.parse().unwrap()).collect();
        assert_eq!(read, sent(&lines));
        assert!(read.len() > 40);
    }
}

/// Asks about line 0 at each rise of line 1, behind the cursor and ahead of it.
struct Asks;

/// Ticks from the rise at which it asks for line 0's level.
const AT: [Tick; 6] = [-1, 0, 4, 9, 2, -1];

struct Asked {
    at: Tick,
    levels: [bool; AT.len()],
    since: Tick,
    before: Tick,
    change: Option<Tick>,
}

impl WireDecoder for Asks {
    type State = ();
    type Frame<'a> = Asked;

    plain!();

    fn start(&self, _: Option<Tick>) {}

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<Asked, Stop> {
        let at = wire.rise(1)?.at;
        let before = wire.held_from(0);
        let mut levels = [false; AT.len()];
        // The level before the rise is its frame's only where the line hasn't changed twice there.
        for (level, dt) in levels.iter_mut().zip(AT) {
            *level = wire.level_at(0, (at + dt).max(before))?;
        }
        let since = wire.since(0);
        let change = wire.change_before(0, at + 25)?.map(|e| e.at);
        Ok(Asked {
            at,
            levels,
            since,
            before,
            change,
        })
    }

    fn take(&self, (): &mut (), a: Asked, out: &mut Out<'_>) {
        let mut item = out.item(WHOLE_KIND, a.at);
        let levels = a.levels.iter().fold(0, |v, &l| v << 1 | u64::from(l));
        for v in [
            levels,
            a.since as u64,
            a.before as u64,
            a.change.unwrap_or(0) as u64,
        ] {
            item.set(A, Val::Word(v));
        }
        item.close(a.at);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) {}
}

#[test]
fn the_cursor_answers_as_the_lines_were() {
    let mut r = fastrand::Rng::with_seed(5);
    let (mut now, mut t, mut changes) = (0u64, 10, vec![]);
    for _ in 0..4000 {
        t += r.i64(0..6);
        let line = r.u8(..2);
        // One change a line at a tick, so that `before` is of the tick before.
        if changes
            .last()
            .is_none_or(|&(at, last, _)| at < t || last < line)
        {
            now ^= 1 << line;
            changes.push((t, line, now >> line & 1 == 1));
        }
    }
    let ran = alike(
        &frames::<Asks>,
        &wire(2, 0, t + 100, changes.clone()),
        &ways(),
    );
    let of = |line: u8| changes.iter().filter(move |c| c.1 == line);
    let level = |t: Tick| of(0).rfind(|c| c.0 <= t).is_some_and(|c| c.2);
    let last = |upto: Tick| of(0).rfind(|c| c.0 <= upto).map_or(0, |c| c.0);
    let mut asked = 0;
    for i in ran.items() {
        let got: Vec<i64> = i.fields.iter().map(|f| f.1.parse().unwrap()).collect();
        let before = last(i.start - 1);
        let levels = AT.map(|dt| level((i.start + dt).max(before)));
        let levels = levels.iter().fold(0, |v, &l| v << 1 | i64::from(l));
        // The cursor is as far on as it asked.
        let to = i.start + 9;
        let next = of(0).find(|c| c.0 > to && c.0 < i.start + 25);
        let want = [levels, last(to), before, next.map_or(0, |c| c.0)];
        assert_eq!(got, want, "at {}", i.start);
        asked += 1;
    }
    assert!(asked > 200);
}

#[test]
fn a_level_is_found_between_two_edges_of_one_tick() {
    use crate::contract::{run::Input, wire::Waits};
    let edge = |at, levels| Edge {
        at,
        levels,
        changed: 1,
    };
    let input = Input {
        edges: &[
            edge(10, 1),
            edge(20, 0),
            edge(20, 1),
            edge(20, 0),
            edge(30, 1),
        ],
        levels: 0,
        since: &[],
        at: 0,
        known: 40,
        cut: None,
        origin: None,
    };
    let (waits, since) = (Waits::default(), [std::cell::Cell::new(0)]);
    let mut wire = Wire::new(&input, &since, &waits);
    for _ in 0..2 {
        wire.next().unwrap();
    }
    // Passed as far as the line's first change at 20, of three.
    assert_eq!((wire.high(0), wire.since(0)), (false, 20));
    assert_eq!(wire.level_at(0, 19), Ok(true));
    assert_eq!(wire.level_at(0, 9), Ok(false));
    assert_eq!(wire.level_at(0, 20), Ok(false));
    assert_eq!(wire.change_before(0, 30), Ok(None));
    assert!(wire.level_at(0, 40).is_err_and(|stop| stop.cut().is_none()));
}
