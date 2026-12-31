//! A recording written as a VCD (value change dump) file, IEEE 1364-2005 clause 18, which `vcd`
//! reads back. Start at `write`, which merges the channels' changes by time.
//!
//! A level that isn't known is `x`: where samples were lost, and outside the span a channel holds.
//! A real that isn't is `nan`, which is what the standard's `%.16g` prints for one.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::collections::binary_heap::{BinaryHeap, PeekMut};
use std::fmt::LowerExp;
use std::io::{self, BufWriter, Write};
use std::ops::{ControlFlow, Range};

use escapement_tickwave_format::model::{Ratio, Sample};
use escapement_tickwave_words::{tr, tr_n};

use crate::export::{Asked, Blocks, Changes, Value, thousandths};
use crate::input::Input;
use crate::vcd::UNITS;

pub use crate::export::{Error, Wrote};
pub use crate::sigrok::Skipped;

/// What `write` wrote, and what a VCD couldn't hold of it.
#[derive(Debug)]
#[non_exhaustive]
pub struct Written {
    /// The ticks written.
    pub window: Range<i64>,
    pub channels: usize,
    /// The `$timescale`: 1, 10 or 100, and its unit.
    pub timescale: (u64, &'static str),
    /// The furthest a time lies from its tick, in thousandths of the timescale's unit, rounded up:
    /// 0 where every time is exact.
    pub error: u64,
    /// Channels written under another name, each with that name.
    pub renamed: Vec<(String, String)>,
    pub left_out: Vec<Skipped>,
    /// Changes not written, as the same channel changes again at the same time. Both edges of a
    /// pulse without width are.
    pub hidden: u64,
}

impl From<Written> for Wrote {
    fn from(written: Written) -> Self {
        let (n, unit) = written.timescale;
        let mut lost: Vec<String> = (written.renamed.iter())
            .map(|(from, to)| {
                tr!(
                    "{from} is {to} in the VCD, whose names can't hold it",
                    from = format!("{from:?}"),
                    to = format!("{to:?}")
                )
            })
            .collect();
        if written.error > 0 {
            lost.push(tr!(
                "times are rounded to {step}, by {most} at most: no timescale of a VCD holds the \
                 recording's ticks",
                step = format!("{n} {unit}"),
                most = format!("{} {unit}", thousandths(written.error))
            ));
        }
        if written.hidden > 0 {
            lost.push(tr_n!(
                written.hidden,
                "{n} change isn't in the VCD, as the channel changes again at the same time",
                "{n} changes aren't in the VCD, as the channel changes again at the same time",
                n = written.hidden
            ));
        }
        Self {
            left_out: written.left_out,
            lost,
            channels: written.channels,
            window: written.window,
            times: format!("timescale {n} {unit}"),
        }
    }
}

/// The bytes gathered before they're written.
const TEXT: usize = 1 << 16;

/// Changes written between two calls of `progress`, at the most.
const STEP: u64 = 1 << 16;

/// Writes `channels` of the recording `input` holds, in that order, or every one where there are
/// none, over `window`, in ticks and cut to the recording, or all of it. Times are the recording's
/// own. The first gives each channel's value there, and the last is where the window ends.
///
/// `progress` gets how many ticks of how many are written, and stops the run with `Break`.
pub fn write(
    input: &dyn Input,
    channels: &[String],
    window: Option<Range<i64>>,
    out: impl Write,
    progress: &mut dyn FnMut(i64, i64) -> ControlFlow<()>,
) -> Result<Written, Error> {
    let asked = Asked::of(input, channels, window)?;
    let (footer, window) = (&asked.footer, asked.window.clone());
    let mut scale = Scale::new(footer.header.timebase, window.end).ok_or(Error::TooLong)?;
    let given: Vec<&str> = (asked.picked.iter())
        .map(|&c| footer.header.channels[c].name.as_str())
        .collect();
    let names = held(&given);
    let renamed = (given.iter().zip(&names))
        .filter(|(from, to)| from != to)
        .map(|(from, to)| ((*from).to_owned(), to.clone()))
        .collect();
    let mut blocks = Blocks::new(input, footer, window.end - window.start, progress);
    let mut vars = (asked.picked.iter().zip(names).enumerate())
        .map(|(i, (&c, name))| {
            Ok(Var {
                id: id(i),
                name,
                analog: asked.analog(c),
                changes: Changes::new(c, &mut blocks, &window)?,
            })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let mut out = BufWriter::with_capacity(1 << 16, out);
    declare(&mut out, scale.timescale, &vars)?;
    let hidden = dump(&mut out, &mut vars, &mut blocks, &mut scale, &window)?;
    out.flush()?;
    Ok(Written {
        window,
        channels: vars.len(),
        timescale: scale.timescale,
        error: scale.error(),
        renamed,
        left_out: asked.left_out,
        hidden,
    })
}

/// `names` as a VCD can hold them, each still its own. A dot parts a scope from what it holds, and
/// each part is an identifier of printable ASCII, so any other character in one is a `_`.
fn held(names: &[&str]) -> Vec<String> {
    let part = |part: &str| {
        let part: String = (part.chars())
            .map(|c| if c.is_ascii_graphic() { c } else { '_' })
            .collect();
        match part.strip_suffix("$end") {
            _ if part.is_empty() => "_".to_owned(),
            // It would end the command that declares it.
            Some(start) => format!("{start}_end"),
            None => part,
        }
    };
    let held: Vec<String> = (names.iter())
        .map(|name| name.split('.').map(part).collect::<Vec<_>>().join("."))
        .collect();
    let same = names.iter().zip(&held).filter(|(name, held)| name == held);
    let mut taken: HashSet<String> = same.map(|(_, held)| held.clone()).collect();
    (names.iter().zip(held))
        .map(|(name, held)| {
            if *name == held {
                return held;
            }
            let mut own = held.clone();
            for n in 2.. {
                if taken.insert(own.clone()) {
                    break;
                }
                own = format!("{held}_{n}");
            }
            own
        })
        .collect()
}

/// Ticks as a VCD's times: whole numbers of its timescale.
struct Scale {
    timescale: (u64, &'static str),
    /// A tick lasts `num / den` of the timescale.
    num: u128,
    den: u128,
    /// `num / den` where it is whole, as every time is then.
    whole: Option<u64>,
    /// The most a time was rounded by, in `1 / den` of the timescale.
    most: u128,
}

impl Scale {
    /// The coarsest timescale that every tick is a whole number of. Where there is none, the finest
    /// that keeps `end` below 2^53, the most ticks a recording has, so that the VCD converts back.
    /// None where no timescale can count to `end`.
    fn new(timebase: Ratio, end: i64) -> Option<Self> {
        let all = || {
            UNITS.iter().flat_map(|&(unit, a_second)| {
                [100, 10, 1].map(|n| {
                    let num = u128::from(timebase.den()) * u128::from(a_second);
                    let den = u128::from(timebase.num()) * u128::from(n);
                    let whole = (num.is_multiple_of(den)).then(|| u64::try_from(num / den).ok());
                    Self {
                        timescale: (n, unit),
                        num,
                        den,
                        whole: whole.flatten(),
                        most: 0,
                    }
                })
            })
        };
        let counts = |s: &Self, most: u128| {
            (end as u128)
                .checked_mul(s.num)
                .is_some_and(|p| p / s.den < most)
        };
        all()
            .find(|s| s.num.is_multiple_of(s.den) && counts(s, 1 << 63))
            .or_else(|| all().rfind(|s| counts(s, 1 << 53)))
    }

    /// The time of `tick`, which isn't past the end `new` was given, to the nearest.
    fn at(&mut self, tick: i64) -> u64 {
        if let Some(whole) = self.whole {
            return tick as u64 * whole;
        }
        let place = tick as u128 * self.num;
        let (whole, past) = (place / self.den, place % self.den);
        let up = 2 * past >= self.den;
        self.most = self.most.max(if up { self.den - past } else { past });
        whole as u64 + u64::from(up)
    }

    /// `Written::error`.
    fn error(&self) -> u64 {
        (self.most * u128::from(self.timescale.0) * 1000).div_ceil(self.den) as u64
    }
}

/// A channel in the VCD.
struct Var {
    id: String,
    name: String,
    analog: bool,
    changes: Changes,
}

impl Var {
    /// Writes the value shown.
    fn put(&self, out: &mut Vec<u8>) -> io::Result<()> {
        match self.changes.shown {
            Value::Level(level) => out.push(b'0' + u8::from(level)),
            Value::Unknown if self.analog => out.extend_from_slice(b"rnan "),
            Value::Unknown => out.push(b'x'),
            Value::Real(v) => {
                out.push(b'r');
                match v {
                    Sample::U64(v) => {
                        out.extend_from_slice(itoa::Buffer::new().format(v).as_bytes())
                    }
                    Sample::I64(v) => {
                        out.extend_from_slice(itoa::Buffer::new().format(v).as_bytes())
                    }
                    Sample::F32(v) => real(out, v, v.into())?,
                    Sample::F64(v) => real(out, v, v)?,
                }
                out.push(b' ');
            }
        }
        // A byte at a time: a call to copy one or two costs more than all else here.
        self.id.bytes().for_each(|b| out.push(b));
        out.push(b'\n');
        Ok(())
    }
}

/// Writes `v`, `wide` as an f64, in the fewest digits that read back to it in the type it has: with
/// an exponent where they would stand behind or before a row of zeros.
fn real(out: &mut Vec<u8>, v: impl zmij::Float + LowerExp, wide: f64) -> io::Result<()> {
    if wide != 0.0 && !(1e-5..1e16).contains(&wide.abs()) {
        return write!(out, "{v:e}");
    }
    let mut digits = zmij::Buffer::new();
    let text = digits.format(v);
    out.extend_from_slice(text.strip_suffix(".0").unwrap_or(text).as_bytes());
    Ok(())
}

/// The `i`th identifier code: the numbers from 1 in the 94 printable characters.
fn id(i: usize) -> String {
    let mut id = String::new();
    let mut n = i + 1;
    while n > 0 {
        n -= 1;
        id.push(char::from(b'!' + (n % 94) as u8));
        n /= 94;
    }
    id
}

/// Writes the header: the timescale and each variable in its scopes, which open and close as the
/// order of the channels has it.
fn declare(out: &mut impl Write, (n, unit): (u64, &str), vars: &[Var]) -> io::Result<()> {
    writeln!(out, "$version tickwave {} $end", env!("CARGO_PKG_VERSION"))?;
    writeln!(out, "$timescale {n} {unit} $end")?;
    let mut open: Vec<&str> = Vec::new();
    for var in vars {
        let mut scopes: Vec<&str> = var.name.split('.').collect();
        let name = scopes.pop().unwrap_or_default();
        let shared = (open.iter().zip(&scopes))
            .take_while(|(a, b)| a == b)
            .count();
        for _ in shared..open.len() {
            writeln!(out, "$upscope $end")?;
        }
        for scope in &scopes[shared..] {
            writeln!(out, "$scope module {scope} $end")?;
        }
        open = scopes;
        let kind = if var.analog { "real 64" } else { "wire 1" };
        writeln!(out, "$var {kind} {} {name} $end", var.id)?;
    }
    for _ in open {
        writeln!(out, "$upscope $end")?;
    }
    writeln!(out, "$enddefinitions $end")
}

/// Writes every channel's value at the window's start, then its changes to the window's end, merged
/// by time. How many changes another at the same time hides.
fn dump(
    out: &mut impl Write,
    vars: &mut [Var],
    blocks: &mut Blocks<'_>,
    scale: &mut Scale,
    window: &Range<i64>,
) -> Result<u64, Error> {
    let mut now = scale.at(window.start);
    let mut text = Vec::with_capacity(2 * TEXT);
    writeln!(text, "#{now}\n$dumpvars")?;
    let mut queue = BinaryHeap::with_capacity(vars.len());
    for (i, var) in vars.iter().enumerate() {
        var.put(&mut text)?;
        queue.extend(var.changes.next.map(|(tick, _)| Reverse((tick, i))));
    }
    writeln!(text, "$end")?;
    let (mut taken, mut hidden) = (0u64, 0);
    while let Some(mut top) = queue.peek_mut()
        && let Reverse((first, i)) = *top
        && first < window.end
    {
        blocks.written = first - window.start;
        taken += 1;
        if taken.is_multiple_of(STEP) {
            blocks.go_on()?;
        }
        let var = &mut vars[i];
        let time = scale.at(first);
        let before = var.changes.shown;
        let mut changes = 0;
        while let Some((tick, _)) = var.changes.next
            && tick < window.end
            && scale.at(tick) == time
        {
            changes += 1;
            var.changes.take(blocks)?;
        }
        match var.changes.next {
            Some((tick, _)) => *top = Reverse((tick, i)),
            None => _ = PeekMut::pop(top),
        }
        if var.changes.shown == before {
            hidden += changes;
            continue;
        }
        hidden += changes - 1;
        if time != now {
            now = time;
            text.push(b'#');
            text.extend_from_slice(itoa::Buffer::new().format(now).as_bytes());
            text.push(b'\n');
        }
        var.put(&mut text)?;
        if text.len() >= TEXT {
            out.write_all(&text)?;
            text.clear();
        }
    }
    writeln!(text, "#{}", scale.at(window.end))?;
    out.write_all(&text)?;
    Ok(hidden)
}
