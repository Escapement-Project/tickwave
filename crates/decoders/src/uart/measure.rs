//! A UART's bit, measured from its line's edges where nobody gives the rate.
//!
//! A low is a whole number of bits long: the start bit alone, or it and up to every bit a frame
//! holds. So each low over each of those numbers may be the bit. The edges are framed by each, on
//! from a frame that holds or else at the next fall. A frame holds where its start, parity and stop
//! bits read as they should and each edge in it lies at a border between bits. The falls inside the
//! frames that hold then give the bit again, over many bits in place of one low, and the edges are
//! framed by that. The bit is the line's where the latest frames all hold, enough of them and half of
//! those tried, and where no other bit's do.
//!
//! A line of a few values may be another at another rate: 0x55 is a square wave, and so is 0x38 three
//! times as fast. Both bits fit then, and neither is taken.

use super::{Bit, Falls, Format, NO_FIT, Plan, SHORT};
use escapement_tickwave_decode::{Reason, Tick};

/// A try reads the latest `EDGES` edges, and the next comes `MORE` edges later.
pub(super) const EDGES: usize = 192;
pub(super) const MORE: usize = 96;
/// The tries it takes before it gives up.
pub(super) const TRIES: u8 = 16;
/// The most edges held between tries.
pub(super) const HELD_AT_MOST: usize = EDGES + MORE * (TRIES as usize - 1);
/// The frames in a row a bit holds for, and how many of them have a fall inside: one that has none,
/// as 0x00 and 0xFF have none, says little of the bit.
const FRAMES: u32 = 8;
const FALLS: u32 = 5;
/// The fewest edges that hold as many frames.
pub(super) const FEWEST: usize = 2 * FRAMES as usize;
/// The frames a longer bit holds for, in a row or not, that leave a shorter one in doubt.
const DOUBT: u32 = 3;
/// The fewest ticks in a bit measured: in fewer, an edge anywhere lies near a border.
pub(super) const TICKS: u64 = 4;

/// The falls that give the bit of a line whose edges are `edges`, the first a fall, and which
/// keeps the last one's level until `upto`; or why no bit is measured.
pub(super) fn measure(edges: &[Tick], upto: Tick, f: &Format) -> Result<Falls, Reason> {
    let long = fits(edges, upto, f, TICKS);
    match &long[..] {
        [fit] if fit.falls.bit().under(TICKS) => Err(SHORT),
        [fit] if 2 * fit.latest >= fit.tried && !doubted(fit, edges, upto, f) => Ok(fit.falls),
        [] if !fits(edges, upto, f, 1).is_empty() => Err(SHORT),
        _ => Err(NO_FIT),
    }
}

/// Whether a bit a whole number of times `fit`'s frames most of the edges as well. The latest frames
/// alone don't show it: a longer bit's take more edges, and an idle near the last of them leaves
/// too few.
fn doubted(fit: &Fit, edges: &[Tick], upto: Tick, f: &Format) -> bool {
    let bit = fit.falls.bit();
    (2..=1 + f.held() as u128).any(|n| {
        let ticks = n * bit.ticks;
        let longer = framed(edges, upto, Bit { ticks, ..bit }, f);
        longer.held >= DOUBT && 2 * longer.held >= longer.tried
    })
}

/// How a bit frames the edges.
#[derive(Clone, Copy, Debug, Default)]
struct Fit {
    /// The frames it tried, those that hold, and those since the last that doesn't.
    tried: u32,
    held: u32,
    latest: u32,
    /// The falls inside the latest.
    falls: Falls,
    /// The edges inside them, and how far from borders they lie together, in 256ths of a bit.
    edges: u64,
    off: u64,
}

impl Fit {
    /// Whether it frames the edges better than `other`: more in a row, or as many, with their edges
    /// nearer the borders.
    fn beats(&self, other: &Self) -> bool {
        self.latest > other.latest
            || self.latest == other.latest && self.off * other.edges < other.off * self.edges
    }
}

/// Each bit of `least` ticks or more that frames the edges, once: one within a sixteenth of another
/// is the same, and the better of them stands.
fn fits(edges: &[Tick], upto: Tick, f: &Format, least: u64) -> Vec<Fit> {
    let mut lows: Vec<Tick> = (edges.as_chunks().0.iter()).map(|[a, b]| b - a).collect();
    lows.sort_unstable();
    // One of those a 64th apart is enough: the falls it frames give the bit more nearly than that.
    lows.dedup_by(|low, kept| *low - *kept <= *kept / 64);
    let most = 1 + f.held() as u64;
    let mut found: Vec<Fit> = vec![];
    for low in lows {
        for bits in 1..=most {
            let mut bit = Bit {
                ticks: low as u128,
                bits: bits.into(),
            };
            if bit.under(least) {
                break;
            }
            let mut fit = framed(edges, upto, bit, f);
            for _ in 0..3 {
                if fit.latest < 2 || fit.falls.count == 0 {
                    break;
                }
                bit = fit.falls.bit();
                fit = framed(edges, upto, bit, f);
            }
            if fit.latest < FRAMES || fit.falls.count < FALLS {
                continue;
            }
            match (found.iter_mut()).find(|was| was.falls.bit().near(fit.falls.bit())) {
                Some(was) if fit.beats(was) => *was = fit,
                Some(_) => {}
                None => found.push(fit),
            }
        }
    }
    found
}

fn framed(edges: &[Tick], upto: Tick, bit: Bit, f: &Format) -> Fit {
    let plan = Plan::new(bit, f);
    let (mut fit, mut tried, mut held) = (Fit::default(), 0, 0);
    let mut rest = edges;
    while let Some(&start) = rest.first()
        && start + plan.last_sample() < upto
    {
        tried += 1;
        let next = match frame(rest, bit, &plan, f) {
            Some(frame) => {
                held += 1;
                fit.latest += 1;
                fit.edges += frame.edges as u64;
                fit.off += frame.off;
                if let Some((after, bits)) = frame.fall {
                    fit.falls.add(after, bits);
                }
                frame.edges
            }
            None => {
                fit = Fit::default();
                2
            }
        };
        rest = rest.get(next..).unwrap_or_default();
    }
    Fit { tried, held, ..fit }
}

/// A frame that holds.
struct Holds {
    /// Its edges, the start bit's fall among them, and how far from borders they lie together, in
    /// 256ths of a bit.
    edges: usize,
    off: u64,
    /// Its last fall after its start: how far after, and the bit that begins there.
    fall: Option<(Tick, u8)>,
}

/// The frame that begins at the first of `edges`, a fall, where it holds.
fn frame(edges: &[Tick], bit: Bit, plan: &Plan, f: &Format) -> Option<Holds> {
    let (start, mut n) = (edges[0], 1);
    let (mut bits, mut off, mut fall) = (0, 0, None);
    for (k, &at) in plan.samples.iter().enumerate() {
        while let Some(edge) = edges.get(n).map(|e| e - start)
            && edge <= at
        {
            off += bit.off_border(edge, k as u64)?;
            // One before the start bit's sample begins no bit.
            if n % 2 == 0 && k > 0 {
                fall = Some((edge, k as u8));
            }
            n += 1;
        }
        // The first edge is a fall, and each after it turns the line.
        bits |= u16::from(n % 2 == 0) << k;
    }
    f.holds(bits).then_some(Holds {
        edges: n,
        off,
        fall,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const N81: Format = Format {
        data: 8,
        parity: None,
        stop: 0,
        msb_first: false,
        inverted: false,
    };

    /// The edges of `sent` in 8N1 at `bit` ticks a bit, each byte after an idle of `idle` bits, as an
    /// instrument samples them.
    fn line(sent: &[u8], bit: f64, start: f64, mut idle: impl FnMut() -> f64) -> Vec<Tick> {
        let (mut at, mut high, mut edges) = (start, true, vec![]);
        for &byte in sent {
            let bits = (0..8).map(|k| byte >> k & 1 == 1);
            for level in [false].into_iter().chain(bits).chain([true]) {
                if level != high {
                    edges.push(at.ceil() as Tick);
                    high = level;
                }
                at += bit;
            }
            at += idle() * bit;
        }
        edges
    }

    /// What one try measures of the `EDGES` edges from the `from`th, over the bit they were sent at.
    fn tried(edges: &[Tick], from: usize, bit: f64) -> Result<f64, Reason> {
        let held = &edges[from.next_multiple_of(2)..edges.len().min(from + EDGES)];
        let falls = measure(held, held[held.len() - 1], &N81)?;
        Ok(falls.ticks as f64 / falls.bits as f64 / bit)
    }

    /// How many of the lines `make` gives by their seed measure right, and at a bit over 3% off.
    fn count(seeds: u64, make: impl Fn(&mut fastrand::Rng) -> (Vec<Tick>, f64)) -> (u32, u32) {
        let (mut right, mut wrong) = (0, 0);
        for seed in 0..seeds {
            let mut r = fastrand::Rng::with_seed(seed);
            let (edges, bit) = make(&mut r);
            let from = r.usize(..4);
            if let Ok(over) = tried(&edges, from, bit) {
                let off = f64::abs(over - 1.0) > 0.03;
                *(if off { &mut wrong } else { &mut right }) += 1;
            }
        }
        (right, wrong)
    }

    /// The edges of `sent`, a quarter of its bytes before an idle of up to 6 bits.
    fn spaced(r: &mut fastrand::Rng, bit: f64, sent: &[u8]) -> Vec<Tick> {
        let start = 100.0 + r.f64();
        line(sent, bit, start, || match r.u8(..) {
            0..60 => r.f64() * 6.0,
            _ => 0.0,
        })
    }

    const BITS: [f64; 5] = [4.34, 8.68, 26.04, 86.8, 1041.7];
    const WORDS: [&str; 11] = [
        "boot",
        "ok",
        "error:",
        "adc=1234",
        "temp 23.5",
        "\r\n",
        "AT+CGMI",
        "[INFO]",
        " ",
        "0x00FF",
        ", ",
    ];

    /// 60 bytes of a console's words.
    fn text(r: &mut fastrand::Rng) -> Vec<u8> {
        let mut text = vec![];
        while text.len() < 60 {
            text.extend(WORDS[r.usize(..WORDS.len())].bytes());
            text.push(b' ');
        }
        text.truncate(60);
        text
    }

    #[test]
    fn text_and_random_bytes_measure_right_or_now_and_then_not_at_all() {
        let (mut words, mut random) = (0, 0);
        for bit in BITS {
            let (right, wrong) = count(200, |r| {
                let sent = text(r);
                (spaced(r, bit, &sent), bit)
            });
            assert_eq!(wrong, 0, "text at {bit} ticks a bit");
            words += right;
            let (right, wrong) = count(200, |r| {
                let sent: Vec<u8> = (0..60).map(|_| r.u8(..)).collect();
                (spaced(r, bit, &sent), bit)
            });
            assert_eq!(wrong, 0, "random bytes at {bit} ticks a bit");
            random += right;
        }
        assert!(words >= 996 && random >= 986, "{words}, {random} of 1,000");
    }

    /// Each has no fall inside a frame, and any bit that holds a low of its length frames it.
    #[test]
    fn bytes_of_zeros_or_ones_alone_dont_measure() {
        for bit in BITS {
            for byte in [0x00, 0xFF] {
                let counted = count(200, |r| (spaced(r, bit, &[byte; 60]), bit));
                assert_eq!(counted, (0, 0), "{byte:#x} at {bit} ticks a bit");
            }
        }
    }

    /// Of what's left in doubt, a line of one or two values measures wrong now and then, most often
    /// at few ticks a bit: at most as often as this.
    #[test]
    fn a_line_of_a_few_values_over_and_over_may_measure_wrong() {
        for (values, wrong_at_most) in [(1, 12), (2, 0), (3, 0), (4, 0), (5, 0), (6, 0)] {
            let mut wrong = 0;
            for idles in [false, true] {
                wrong += count(300, |r| {
                    let bit = [4.34, 8.68, 26.04, 86.8][r.usize(..4)];
                    let set: Vec<u8> = (0..values).map(|_| r.u8(..)).collect();
                    let sent: Vec<u8> = set.iter().copied().cycle().take(120).collect();
                    let start = 100.0 + r.f64();
                    let edges = line(&sent, bit, start, || match idles && r.u8(..) < 80 {
                        true => r.f64() * 9.0,
                        false => 0.0,
                    });
                    (edges, bit)
                })
                .1;
            }
            assert!(wrong <= wrong_at_most, "{values} values: {wrong} of 600");
        }
    }

    /// The latest frames alone aren't enough where most of what's tried is at another rate.
    #[test]
    fn a_rate_only_a_lines_last_bytes_have_isnt_measured() {
        let mut r = fastrand::Rng::with_seed(1);
        for (before, measured) in [(0, true), (2, true), (25, false)] {
            let mut edges = line(&text(&mut r)[..before], 26.04, 100.0, || 0.0);
            let start = edges.last().map_or(100.0, |&e| e as f64 + 500.0);
            edges.extend(line(&text(&mut r)[..12], 60.0, start, || 0.0));
            let end = edges[edges.len() - 1];
            assert_eq!(measure(&edges, end, &N81).is_ok(), measured, "{before}");
        }
    }

    /// A second fall before the start bit's sample begins no bit, so it gives none.
    #[test]
    fn a_fall_before_the_start_bits_sample_measures_nothing() {
        let edges: Vec<Tick> = (0..40)
            .flat_map(|k| [0, 1, 2, 9].map(|t| 200 * k + t))
            .collect();
        assert!(measure(&edges, 8000, &N81).is_err());
    }

    #[test]
    fn a_line_of_0x55_over_and_over_measures_right_or_not_at_all() {
        let counted = BITS.map(|bit| count(200, |r| (spaced(r, bit, &[0x55; 60]), bit)));
        assert!(counted.iter().all(|&(_, wrong)| wrong == 0), "{counted:?}");
        // At 8.68 ticks a bit, the square wave's other bit is under 4 ticks.
        assert!(counted[1].0 > 190, "{counted:?}");
    }

    /// One edge in forty goes missing, with the one after it: a glitch, or a pulse too short to see.
    #[test]
    fn a_damaged_line_measures_right_or_not_at_all() {
        for bit in BITS {
            let (right, wrong) = count(200, |r| {
                let sent = text(r);
                let mut edges = spaced(r, bit, &sent);
                for _ in 0..edges.len() / 40 {
                    let k = r.usize(..edges.len() - 2);
                    edges.drain(k..k + 2);
                }
                (edges, bit)
            });
            assert_eq!(wrong, 0, "at {bit} ticks a bit");
            assert!(right > 40, "{right} of 200 at {bit} ticks a bit");
        }
    }

    #[test]
    fn edges_off_their_borders_by_a_twentieth_of_a_bit_measure_right() {
        for bit in BITS {
            let (right, wrong) = count(200, |r| {
                let sent = text(r);
                let mut edges = spaced(r, bit, &sent);
                for e in &mut edges {
                    *e += ((r.f64() - 0.5) * 0.1 * bit).round() as Tick;
                }
                (edges, bit)
            });
            assert!(right >= 196 && wrong == 0, "{right}, {wrong} at {bit}");
        }
    }

    /// A line of under 4 ticks a bit is too short to measure whatever it holds, but for one of few
    /// values: 0xFF at 10/3 ticks also reads as another byte at 4.2.
    #[test]
    fn a_line_of_fewer_than_4_ticks_a_bit_says_so() {
        for bit in [2.5, 10.0 / 3.0, 3.8] {
            let mut short = 0;
            for seed in 0..200 {
                let mut r = fastrand::Rng::with_seed(seed);
                let sent = text(&mut r);
                let edges = spaced(&mut r, bit, &sent);
                let why = tried(&edges, 0, bit).expect_err("measured");
                short += u32::from(why == SHORT);
            }
            assert!(short >= 195, "{short} of 200 at {bit} ticks a bit");
        }
    }
}
