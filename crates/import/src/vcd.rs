//! VCD (value change dump) files: IEEE 1364-2005 clause 18, and what simulators and capture tools
//! write beyond it.
//!
//! One tick is one `$timescale` unit. Tick 0 is the first timestamp, or time 0 when values change
//! before any timestamp; the recording ends at the last timestamp. Each 1-bit net or variable
//! becomes a digital channel named by its scope path, joined with `.`, and a wider one becomes a
//! channel for each of its bits, `bus[7]` for bit 7 of `bus[7:0]`. Everything else is skipped and
//! listed with the reason.
//!
//! A level that is neither 0 nor 1 (x, z, or VHDL's u, w and -) is not known, so it is a gap:
//! that includes the x a simulator dumps before a signal is driven. VHDL's weak l is 0 and its
//! weak h is 1. An x that a 0 or 1 replaces at the same time never takes effect, since changes at
//! one time collapse to the net change. A signal that is never 0 or 1 is skipped.
//!
//! The file is read once, in order, and the edges and gaps of the channels taken are held in
//! memory.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use escapement_tickwave_format::model::{
    Channel, ChannelData, Ratio, Recording, Source, SourceFormat,
};

use crate::levels::{Bit, Known, Level};
use crate::text::{Text, Token, blank};

pub use crate::sigrok::{Import, Skipped};

/// The widest bus read bit by bit.
const WIDEST: u32 = 1024;

/// The most bits of buses offered where none are named: past them, a bus is left out with why.
const MOST_BITS: usize = 1 << 14;

/// The most the signals' full names take together. A name repeats every scope it is in, so a small
/// file can state names without end.
const MOST_NAMES: usize = 1 << 28;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("line {line}: {message}")]
    Invalid { line: u64, message: String },
    #[error("no $timescale, so the time resolution is unknown")]
    NoTimescale,
}

/// Which signals' edges a read holds.
#[derive(Clone, Copy)]
pub enum Take<'a> {
    Every,
    /// Those of these names, whatever buses they are bits of.
    Named(&'a HashSet<&'a str>),
    /// None: it counts them.
    Counts,
}

/// A VCD file, read through once.
pub struct Dump {
    file_name: String,
    timebase: Ratio,
    length: i64,
    begin_s: f64,
    software: Option<String>,
    extra: BTreeMap<String, String>,
    channels: Vec<Taken>,
    signals: Vec<Known>,
    skipped: Vec<Skipped>,
}

/// A channel the dump offers, and its signal: two names can share one.
struct Taken {
    name: String,
    signal: usize,
}

/// Reads a VCD file.
pub fn read(path: &Path) -> Result<Import, Error> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    read_from(File::open(path)?, &name)
}

/// Reads VCD text. `file_name` goes into the recording's source.
pub fn read_from(reader: impl Read, file_name: &str) -> Result<Import, Error> {
    let dump = Dump::read(reader, file_name, Take::Every)?;
    Ok(Import {
        recording: dump.recording(),
        skipped: dump.skipped,
    })
}

impl Dump {
    /// Reads VCD text to its end, holding the edges `take` says. `file_name` goes into the
    /// recording's source.
    pub fn read(reader: impl Read, file_name: &str, take: Take<'_>) -> Result<Self, Error> {
        let mut text = Text::new(reader);
        let header = Header::read(&mut text)?;
        let (quantity, unit) = header.timescale.ok_or(Error::NoTimescale)?;
        let timebase = Ratio::new(UNITS[unit].1, quantity)
            .ok_or_else(|| invalid(&text, "$timescale of 0"))?
            .lowest();
        let Declared {
            nets,
            offered,
            mut skipped,
            bits,
        } = Declared::new(header.vars, take);

        let mut state = State::new(bits, !matches!(take, Take::Counts));
        changes(&mut text, &nets, &mut state)?;
        let (start, length) = state.finish().map_err(|m| invalid(&text, m))?;

        let known: Vec<Option<Known>> = state.bits.into_iter().map(|b| b.finish(length)).collect();
        let mut places = Vec::with_capacity(known.len());
        let mut signals = Vec::new();
        for k in known {
            places.push(match k {
                Some(k) => {
                    signals.push(k);
                    Ok(signals.len() - 1)
                }
                None => Err(()),
            });
        }
        let mut channels = Vec::new();
        for Offer { name, first, names } in offered {
            let why = |slot: usize| {
                if state.given[slot] {
                    "never 0 or 1"
                } else {
                    "never given a value"
                }
            };
            // A bus no bit of which is ever known is one line, not one for each bit.
            if names.len() > 1
                && places[first..first + names.len()]
                    .iter()
                    .all(Result::is_err)
            {
                let reason = why(first).to_owned();
                skipped.push(Skipped { name, reason });
                continue;
            }
            for (slot, name) in (first..).zip(names) {
                match places[slot] {
                    Ok(signal) => channels.push(Taken { name, signal }),
                    Err(()) => skipped.push(Skipped {
                        name,
                        reason: why(slot).to_owned(),
                    }),
                }
            }
        }

        let mut extra = BTreeMap::new();
        if let Some(date) = header.date {
            extra.insert("date".to_owned(), date);
        }
        if !header.comments.is_empty() {
            extra.insert("comment".to_owned(), header.comments.join("\n"));
        }
        extra.insert(
            "timescale".to_owned(),
            format!("{quantity} {}", UNITS[unit].0),
        );
        if start != 0 {
            extra.insert("start time".to_owned(), start.to_string());
        }
        Ok(Self {
            file_name: file_name.to_owned(),
            timebase,
            length,
            begin_s: start as f64 * timebase.den() as f64 / timebase.num() as f64,
            software: header.version,
            extra,
            channels,
            signals,
            skipped,
        })
    }

    /// Its channels' names and edges, in declaration order.
    pub fn channels(&self) -> impl Iterator<Item = (&str, u64)> {
        (self.channels.iter()).map(|c| (c.name.as_str(), self.signals[c.signal].count))
    }

    /// What it leaves out, and why.
    pub fn skipped(&self) -> &[Skipped] {
        &self.skipped
    }

    /// The channels taken. Every recording it gives shares the edges it holds. A dump read for its
    /// counts alone holds none to give.
    pub fn recording(&self) -> Recording {
        let channel = |c: &Taken| Channel {
            name: c.name.clone(),
            source_name: c.name.clone(),
            source: 0,
            data: ChannelData::Digital(self.signals[c.signal].digital()),
            shaping: Default::default(),
        };
        Recording {
            timebase: self.timebase,
            length: self.length,
            channels: self.channels.iter().map(channel).collect(),
            derived: Vec::new(),
            sources: vec![Source {
                files: vec![self.file_name.clone()],
                software: self.software.clone(),
                begin_s: Some(self.begin_s),
                extra: self.extra.clone(),
                ..Source::new(SourceFormat::Vcd, self.timebase)
            }],
        }
    }
}

fn invalid<R: Read>(text: &Text<R>, message: impl Into<String>) -> Error {
    Error::Invalid {
        line: text.line(),
        message: message.into(),
    }
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A token a command needs: the text may not end before it, nor straight after it, where it could
/// be cut short.
fn need<R: Read>(text: &mut Text<R>) -> Result<&[u8], Error> {
    // The borrow of a token given would hold `text` in the other arms too.
    let line = text.line();
    match text.token()? {
        Token::Whole(token) => Ok(token),
        Token::Last | Token::End => Err(Error::Invalid {
            line,
            message: "the file ends inside a command: it may be cut off".to_owned(),
        }),
    }
}

/// What a command holds up to its `$end`, trimmed.
fn body<R: Read>(text: &mut Text<R>) -> Result<String, Error> {
    match text.until(b"$end")? {
        Some(body) => Ok(lossy(body.trim_ascii())),
        None => Err(invalid(text, "the file ends inside a command: no $end")),
    }
}

/// A `$timescale` unit and how many make a second.
pub(crate) const UNITS: [(&str, u64); 6] = [
    ("s", 1),
    ("ms", 1_000),
    ("us", 1_000_000),
    ("ns", 1_000_000_000),
    ("ps", 1_000_000_000_000),
    ("fs", 1_000_000_000_000_000),
];

/// A `$timescale`'s number, and its unit's place in `UNITS`: `1ns` or `1 ns`.
fn timescale(body: &str) -> Option<(u64, usize)> {
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    let unit = body[digits..].trim();
    let unit = UNITS.iter().position(|(name, _)| *name == unit)?;
    Some((body[..digits].parse().ok()?, unit))
}

/// A `$var`: its type and id as written, and its full name.
struct Var {
    kind: String,
    size: u32,
    id: Box<[u8]>,
    name: String,
}

/// What the header declares: its variables in declaration order, and its comments in every scope.
#[derive(Default)]
struct Header {
    timescale: Option<(u64, usize)>,
    date: Option<String>,
    version: Option<String>,
    vars: Vec<Var>,
    comments: Vec<String>,
}

impl Header {
    /// A command the standard doesn't have, such as GTKWave's `$attrbegin`, is passed over: it
    /// ends at its `$end` like any other, and declares no signal.
    fn read<R: Read>(text: &mut Text<R>) -> Result<Self, Error> {
        let mut header = Self::default();
        // The scope path, joined with `.`, and where each scope's own name starts in it.
        let mut path = String::new();
        let mut starts = Vec::new();
        let mut names = 0;
        loop {
            let command = match text.token()? {
                Token::Whole(token) => token,
                Token::Last | Token::End => {
                    return Err(invalid(text, "the file ends before $enddefinitions"));
                }
            };
            match command {
                b"$enddefinitions" => {
                    body(text)?;
                    if !starts.is_empty() {
                        return Err(invalid(text, "$enddefinitions with a $scope open"));
                    }
                    return Ok(header);
                }
                b"$comment" => header.comments.push(body(text)?),
                b"$date" => header.date = Some(body(text)?),
                b"$version" => header.version = Some(body(text)?),
                b"$timescale" => {
                    let body = body(text)?;
                    let read = timescale(&body)
                        .ok_or_else(|| invalid(text, format!("$timescale {body:?}")))?;
                    header.timescale = Some(read);
                }
                b"$scope" => {
                    let body = body(text)?;
                    // Its type, then its name.
                    let name = body
                        .split_once(|c: char| c.is_ascii_whitespace())
                        .map_or("", |(_, name)| name.trim());
                    starts.push(path.len());
                    if !path.is_empty() {
                        path.push('.');
                    }
                    path.push_str(name);
                }
                b"$upscope" => {
                    body(text)?;
                    let at = (starts.pop())
                        .ok_or_else(|| invalid(text, "$upscope with no $scope open"))?;
                    path.truncate(at);
                }
                b"$var" => {
                    let var = Var::read(text, &path)?;
                    names += var.name.len();
                    if names > MOST_NAMES {
                        let most = MOST_NAMES >> 20;
                        let message = format!("the signals' names take more than {most} MiB");
                        return Err(invalid(text, message));
                    }
                    header.vars.push(var);
                }
                other if other.starts_with(b"$") && other != b"$end" => {
                    body(text)?;
                }
                other => {
                    let message = format!("{:?} before $enddefinitions", lossy(other));
                    return Err(invalid(text, message));
                }
            }
        }
    }
}

impl Var {
    /// `$var <type> <size> <id> <name> [<range>] $end`. sigrok writes a channel's name as it is,
    /// blanks and all, so the name is everything after the id. A range joins it.
    fn read<R: Read>(text: &mut Text<R>, path: &str) -> Result<Self, Error> {
        let kind = lossy(need(text)?);
        let size = lossy(need(text)?);
        let size = (size.parse()).map_err(|_| invalid(text, format!("{size:?} bits in a $var")))?;
        let id = need(text)?.into();
        let mut name = path.to_owned();
        let mut words = 0;
        loop {
            let word = need(text)?;
            if word == b"$end" {
                break;
            }
            if words == 0 && !name.is_empty() {
                name.push('.');
            } else if words > 0 && !word.starts_with(b"[") {
                name.push(' ');
            }
            name.push_str(&String::from_utf8_lossy(word));
            words += 1;
        }
        if words == 0 {
            return Err(invalid(text, "a $var with no name"));
        }
        Ok(Self {
            kind,
            size,
            id,
            name,
        })
    }

    /// Why it isn't read, or None where it is.
    fn unread(&self) -> Option<String> {
        match self.kind.as_str() {
            "wire" | "reg" | "logic" | "bit" | "tri" | "triand" | "trior" | "trireg" | "tri0"
            | "tri1" | "wand" | "wor" | "supply0" | "supply1" => match self.size {
                0 => Some("0 bits wide".to_owned()),
                1..=WIDEST => None,
                n => Some(format!(
                    "{n} bits wide: a bus is read up to {WIDEST} bits wide"
                )),
            },
            "real" | "realtime" | "shortreal" => Some(format!(
                "{}: a dump gives it a value at each change, and a recording's analog channel \
                 holds samples at a steady rate",
                self.kind
            )),
            kind => Some(format!("{kind}: only nets, regs and logic are read")),
        }
    }

    /// The name of each of its bits, the leftmost first, which is the order a value gives them in:
    /// numbered by its range where it has one of its size, and down to 0 where not.
    fn bits(&self) -> impl Iterator<Item = String> + '_ {
        let range = || {
            let (base, range) = self.name.strip_suffix(']')?.rsplit_once('[')?;
            let (left, right) = range.split_once(':')?;
            let (left, right) = (left.parse::<i64>().ok()?, right.parse::<i64>().ok()?);
            (left.abs_diff(right) == u64::from(self.size) - 1).then_some((base, left, right))
        };
        let (base, left, right) =
            range().unwrap_or((self.name.as_str(), i64::from(self.size) - 1, 0));
        (0..i64::from(self.size)).map(move |i| {
            if self.size == 1 {
                return self.name.clone();
            }
            let bit = if left < right { left + i } else { left - i };
            format!("{base}[{bit}]")
        })
    }
}

/// What a header's variables come to: the nets values change, and the channels offered.
struct Declared {
    nets: Nets,
    offered: Vec<Offer>,
    skipped: Vec<Skipped>,
    /// Bits with a slot in `State`.
    bits: usize,
}

/// A variable's channels: `names` are its bits taken, in slots from `first`.
struct Offer {
    name: String,
    first: usize,
    names: Vec<String>,
}

impl Declared {
    fn new(vars: Vec<Var>, take: Take<'_>) -> Self {
        let mut ids: HashMap<Box<[u8]>, usize> = HashMap::new();
        let mut nets: Vec<Net> = Vec::new();
        let mut offered = Vec::new();
        let mut skipped = Vec::new();
        let mut bits = 0;
        let mut of_buses = 0;
        let mut names = 0;
        for var in vars {
            let at = *ids.entry(var.id.clone()).or_insert_with(|| {
                nets.push(Net::default());
                nets.len() - 1
            });
            let net = &mut nets[at];
            let mut reason = var.unread();
            if reason.is_none() && net.size != 0 && net.size != var.size {
                reason = Some(format!(
                    "{} bits wide, and its id {} in an earlier $var",
                    var.size, net.size
                ));
            }
            let every = !matches!(take, Take::Named(_));
            if reason.is_none() && every && var.size > 1 {
                names += var.name.len() * var.size as usize;
                if of_buses + var.size as usize > MOST_BITS || names > MOST_NAMES {
                    reason = Some(format!(
                        "past the first {MOST_BITS} bits of buses: name its bits to take them"
                    ));
                } else {
                    of_buses += var.size as usize;
                }
            }
            if let Some(reason) = reason {
                skipped.push(Skipped {
                    name: var.name,
                    reason,
                });
                continue;
            }
            net.size = var.size;
            // Another name of the same net shares its slots where it takes the same bits.
            if every {
                if net.taken.is_empty() {
                    net.taken = (0..var.size).map(|i| (i, bits + i as usize)).collect();
                    bits += var.size as usize;
                }
                offered.push(Offer {
                    first: net.taken[0].1,
                    names: var.bits().collect(),
                    name: var.name,
                });
            } else if let Take::Named(wanted) = take {
                for (i, name) in (0..).zip(var.bits()) {
                    if !wanted.contains(name.as_str()) {
                        continue;
                    }
                    let slot = match net.taken.iter().find(|t| t.0 == i) {
                        Some(&(_, slot)) => slot,
                        None => {
                            net.taken.push((i, bits));
                            bits += 1;
                            bits - 1
                        }
                    };
                    offered.push(Offer {
                        name: name.clone(),
                        first: slot,
                        names: vec![name],
                    });
                }
            }
        }
        Self {
            nets: Nets::new(ids, nets),
            offered,
            skipped,
            bits,
        }
    }
}

/// What an id stands for.
#[derive(Default)]
struct Net {
    /// Its bits, or 0 where no variable of it is read.
    size: u32,
    /// The bits taken, each by its place from the left, and its slot.
    taken: Vec<(u32, usize)>,
}

/// The nets by id.
struct Nets {
    nets: Vec<Net>,
    ids: Ids,
}

enum Ids {
    /// By the number an id's characters make, as simulators count them out: no hashing. `NONE`
    /// where no net has the id.
    Counted(Vec<u32>),
    Named(HashMap<Box<[u8]>, usize>),
}

const NONE: u32 = u32::MAX;

/// The number an id's printable characters make, each id its own.
fn counted(id: &[u8]) -> Option<usize> {
    if id.len() > 8 {
        return None;
    }
    id.iter().rev().try_fold(0usize, |n, &b| {
        matches!(b, b'!'..=b'~').then(|| n * 94 + usize::from(b - b'!') + 1)
    })
}

impl Nets {
    fn new(ids: HashMap<Box<[u8]>, usize>, nets: Vec<Net>) -> Self {
        let most = ids.keys().try_fold(0, |most: usize, id| {
            counted(id).map(|n| most.max(n)).filter(|&n| n < 1 << 28)
        });
        let ids = match most {
            Some(most) if most <= 16 * ids.len() + (1 << 12) => {
                let mut by_number = vec![NONE; most + 1];
                for (id, at) in &ids {
                    let n = counted(id).expect("numbered above");
                    by_number[n] = *at as u32;
                }
                Ids::Counted(by_number)
            }
            _ => Ids::Named(ids),
        };
        Self { nets, ids }
    }

    fn get(&self, id: &[u8]) -> Option<&Net> {
        let at = match &self.ids {
            Ids::Counted(by_number) => *by_number.get(counted(id)?)? as usize,
            Ids::Named(ids) => *ids.get(id)?,
        };
        self.nets.get(at)
    }
}

/// The level a value character stands for; None where it is no value.
fn level(b: u8) -> Option<Level> {
    Some(match b {
        b'0' | b'l' | b'L' => Some(false),
        b'1' | b'h' | b'H' => Some(true),
        b'x' | b'X' | b'z' | b'Z' | b'u' | b'U' | b'w' | b'W' | b'-' => None,
        _ => return None,
    })
}

/// Reads the timestamps and 1-bit changes `held` starts with into `state`, and gives how many bytes
/// they take. It stops after the last one before a token that is anything else, or wrong, or that
/// `held` may end inside of: `changes` reads that one, and counts the lines before it.
fn plain_changes(held: &[u8], nets: &Nets, state: &mut State) -> usize {
    let mut at = 0;
    loop {
        let done = at;
        while held.get(at).is_some_and(|&b| blank(b)) {
            at += 1;
        }
        let from = at;
        let Some(&kind) = held.get(at) else {
            return done;
        };
        at += 1;
        let taken = if kind == b'#' {
            let mut time = 0u64;
            while let Some(digit @ 0..=9) = held.get(at).map(|b| b.wrapping_sub(b'0')) {
                time = time.wrapping_mul(10).wrapping_add(u64::from(digit));
                at += 1;
            }
            // So few digits pass nothing that 64 bits hold.
            (2..=20).contains(&(at - from))
                && held.get(at).is_some_and(|&b| blank(b))
                && state.timestamp(time).is_ok()
        } else {
            while held.get(at).is_some_and(|&b| !blank(b)) {
                at += 1;
            }
            match (level(kind), nets.get(&held[from + 1..at])) {
                (Some(level), Some(net)) if net.size <= 1 && at < held.len() => {
                    state.bit(net, level);
                    true
                }
                _ => false,
            }
        };
        if !taken {
            return done;
        }
    }
}

/// Reads the value changes, to the text's end, into `state`.
fn changes<R: Read>(text: &mut Text<R>, nets: &Nets, state: &mut State) -> Result<(), Error> {
    let undeclared = |id: &[u8]| format!("change to undeclared id `{}`", lossy(id));
    let mut value = Vec::new();
    loop {
        text.skip(plain_changes(text.held(), nets, state));
        let line = text.line();
        let token = match text.token()? {
            Token::Whole(token) => token,
            Token::End => return Ok(()),
            Token::Last => {
                let message = "the file ends inside a line: it may be cut off".to_owned();
                return Err(Error::Invalid { line, message });
            }
        };
        let (kind, rest) = (token[0], &token[1..]);
        match kind {
            b'#' => {
                let time = std::str::from_utf8(rest).ok().and_then(|t| t.parse().ok());
                let moved = match time {
                    Some(t) => state.timestamp(t),
                    None => Err(format!("time {:?}", lossy(rest))),
                };
                moved.map_err(|m| invalid(text, m))?;
            }
            b'$' => match token {
                b"$comment" => {
                    body(text)?;
                }
                b"$dumpvars" | b"$dumpall" | b"$dumpon" | b"$dumpoff" | b"$end" => {}
                other => {
                    let message = format!("{} after $enddefinitions", lossy(other));
                    return Err(invalid(text, message));
                }
            },
            b'b' | b'B' | b'r' | b'R' | b's' | b'S' => {
                value.clear();
                value.extend_from_slice(rest);
                // A string can be empty; a number that isn't here comes after a blank.
                if value.is_empty() && !kind.eq_ignore_ascii_case(&b's') {
                    value.extend_from_slice(need(text)?);
                }
                let id = need(text)?;
                let changed = match nets.get(id) {
                    None => Err(undeclared(id)),
                    Some(net) if net.size == 0 => {
                        state.changing();
                        Ok(())
                    }
                    Some(net) if kind.eq_ignore_ascii_case(&b'b') => state.vector(net, &value, id),
                    Some(net) => Err(format!(
                        "non-binary value for {}-bit id `{}`",
                        net.size,
                        lossy(id)
                    )),
                };
                changed.map_err(|m| invalid(text, m))?;
            }
            _ => {
                let Some(level) = level(kind) else {
                    let message = format!("{:?} is no value change", lossy(token));
                    return Err(invalid(text, message));
                };
                let id = match rest {
                    [] => need(text)?,
                    _ => rest,
                };
                let changed = match nets.get(id) {
                    None => Err(undeclared(id)),
                    Some(net) if net.size <= 1 => {
                        state.bit(net, level);
                        Ok(())
                    }
                    Some(net) => state.vector(net, &[kind], id),
                };
                changed.map_err(|m| invalid(text, m))?;
            }
        }
    }
}

struct State {
    bits: Vec<Bit>,
    /// Whether each was ever given a value, known or not.
    given: Vec<bool>,
    /// Whether edges and gaps are held, or only counted.
    keep: bool,
    touched: Vec<usize>,
    /// Whether any value was set at the current time, of a signal taken or not.
    changing: bool,
    start: Option<u64>,
    now: u64,
}

impl State {
    fn new(bits: usize, keep: bool) -> Self {
        Self {
            bits: std::iter::repeat_with(Bit::default).take(bits).collect(),
            given: vec![false; bits],
            keep,
            touched: Vec::new(),
            changing: false,
            start: None,
            now: 0,
        }
    }

    fn timestamp(&mut self, t: u64) -> Result<(), String> {
        match self.start {
            None => {
                self.start = Some(t);
                self.now = t;
            }
            Some(_) if t < self.now => return Err(format!("time {t} after time {}", self.now)),
            Some(_) if t > self.now => {
                self.commit()?;
                self.changing = false;
                self.now = t;
            }
            Some(_) => {}
        }
        Ok(())
    }

    /// Notes that a value was set now: before any timestamp, that is time 0.
    #[inline]
    fn changing(&mut self) {
        self.start.get_or_insert(0);
        self.changing = true;
    }

    #[inline]
    fn change(&mut self, slot: usize, level: Level) {
        let bit = &mut self.bits[slot];
        bit.pending = level;
        if !bit.touched {
            bit.touched = true;
            self.given[slot] = true;
            self.touched.push(slot);
        }
    }

    /// Sets the one bit of `net`, where it is taken, to `level`.
    #[inline]
    fn bit(&mut self, net: &Net, level: Level) {
        if let [(_, slot)] = net.taken[..] {
            self.change(slot, level);
        }
        self.changing();
    }

    /// Sets the bits taken of `net` to `value`, the leftmost first. A shorter value is extended
    /// from its left end: with 0 where that is 0 or 1, and with itself where not.
    fn vector(&mut self, net: &Net, value: &[u8], id: &[u8]) -> Result<(), String> {
        if value.len() > net.size as usize {
            return Err(format!(
                "{}-bit value for {}-bit id `{}`",
                value.len(),
                net.size,
                lossy(id)
            ));
        }
        if let Some(b) = value.iter().find(|&&b| level(b).is_none()) {
            return Err(format!("{:?} in a value", char::from(*b)));
        }
        let missing = net.size as usize - value.len();
        let extended = match value[0] {
            b'0' | b'1' => Some(false),
            b => level(b).flatten(),
        };
        for &(place, slot) in &net.taken {
            let to = match (place as usize).checked_sub(missing) {
                Some(i) => level(value[i]).flatten(),
                None => extended,
            };
            // A bus is written whole when any of its bits changes.
            let bit = &self.bits[slot];
            if bit.touched || bit.level != to || !self.given[slot] {
                self.change(slot, to);
            }
        }
        self.changing();
        Ok(())
    }

    /// Applies the net change of every bit set at the current time.
    fn commit(&mut self) -> Result<(), String> {
        let ticks = self.now - self.start.unwrap_or(self.now);
        let now = i64::try_from(ticks)
            .map_err(|_| format!("{ticks} ticks and one past them is too long"))?;
        for slot in self.touched.drain(..) {
            self.bits[slot].commit(now, self.keep);
        }
        Ok(())
    }

    /// Commits the last time, and gives the first and the dump's length. A last timestamp with no
    /// change marks where the dump ends, as sigrok-cli writes one. One with changes is inside the
    /// capture, which then runs a tick past it.
    fn finish(&mut self) -> Result<(u64, i64), String> {
        self.commit()?;
        let start = self.start.unwrap_or(0);
        let ticks = self.now - start;
        let length = ticks
            .checked_add(u64::from(self.changing))
            .and_then(|l| i64::try_from(l).ok())
            .ok_or_else(|| format!("{ticks} ticks and one past them is too long"))?;
        Ok((start, length))
    }
}
