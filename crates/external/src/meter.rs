//! Checks a module, and rewrites it so that a call of it always ends, whatever its code does and
//! whichever runtime it runs in.
//!
//! A global counts down what a call has left to spend, about an instruction each. A function pays
//! for its own instructions as it's entered, a loop for its own each time round, and a copy or a
//! fill for its length. One that can't pay traps. Every way to run on goes through one of those.
//! A browser gives a page no other way to end a call, and native runs count the same, so a stuck
//! decoder stops at the same place in both.
//!
//! It reads WebAssembly 2.0's binary format (<https://www.w3.org/TR/wasm-core-2/>, chapter 5) as
//! far as it takes to find each instruction, refuses what's later than that, and copies the rest as
//! it is. The runtime that compiles what comes of it checks it all.

use crate::{Error, MODULE_AT_MOST};
use escapement_tickwave_decode::external::ABI;
use std::ops::Range;

/// What a call may spend. Reading a batch comes to under a million, listing nine decoders'
/// definitions to nine million, and a frame as long as the host allows to some 200 million.
pub const FUEL: i64 = 1 << 30;
/// The global a metered module exports, an `i64` that its host sets to [`FUEL`] before each call.
/// It's below 0 after a call that ran out.
pub const FUEL_GLOBAL: &str = "tickwave_fuel";
/// The most memory an instance takes. Its stack is in it.
pub const MEMORY_AT_MOST: usize = 64 << 20;
/// The most entries of a module's tables together.
const TABLE_AT_MOST: u64 = 1 << 16;
/// A function that calls none, has no loop and is no longer than this pays nothing. What called it
/// has paid for the call.
const FREE_AT_MOST: i64 = 32;

const I32: u8 = 0x7F;
const I64: u8 = 0x7E;

/// The sections, by their ids.
mod section {
    pub const CUSTOM: u8 = 0;
    pub const TYPE: u8 = 1;
    pub const IMPORT: u8 = 2;
    pub const FUNCTION: u8 = 3;
    pub const TABLE: u8 = 4;
    pub const MEMORY: u8 = 5;
    pub const GLOBAL: u8 = 6;
    pub const EXPORT: u8 = 7;
    pub const CODE: u8 = 10;
    pub const DATA_COUNT: u8 = 12;
}

/// The module `bytes` hold, metered, once it's found to be one that a decoder may come in.
pub fn meter(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    if bytes.len() > MODULE_AT_MOST {
        return Err(Error::TooLarge);
    }
    let no = |at: usize, what: &str| Error::Compile(format!("{what}, at byte {at}"));
    let mut from = From { of: bytes, at: 0 };
    if from.take(8) != Some(b"\0asm\x01\0\0\0") {
        return Err(no(0, "it doesn't begin as one"));
    }
    let mut m = Meter::default();
    let mut out = b"\0asm\x01\0\0\0".to_vec();
    while from.at < bytes.len() {
        let id = from.byte().expect("not at the end");
        let body = from
            .sized()
            .ok_or_else(|| no(from.at, "a section is cut short"))?;
        if id == section::IMPORT {
            imports(&mut body.clone())?;
        }
        if id == section::CUSTOM {
            // Names and debugging go nowhere.
            continue;
        }
        if id > section::DATA_COUNT {
            return Err(no(from.at, "a section of a later version"));
        }
        if id > section::GLOBAL {
            m.give_global(&mut out);
        }
        let mut body = body;
        let mut rewritten = vec![];
        let read = m.section(id, &mut body, &mut rewritten);
        read.ok_or_else(|| no(body.at, "it doesn't read, or is of a later version"))?;
        put_section(&mut out, id, &rewritten);
    }
    m.exports.check()?;
    Ok(out)
}

/// A module's bytes from `at` on.
#[derive(Clone)]
struct From<'a> {
    of: &'a [u8],
    at: usize,
}

impl<'a> From<'a> {
    fn left(&self) -> usize {
        self.of.len() - self.at
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let got = self.of.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(got)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn u32(&mut self) -> Option<u32> {
        let mut n = 0u64;
        for k in 0..5 {
            let b = self.byte()?;
            n |= u64::from(b & 0x7F) << (7 * k);
            if b & 0x80 == 0 {
                return n.try_into().ok();
            }
        }
        None
    }

    /// Passes a signed number of at most `most` bytes.
    fn pass_signed(&mut self, most: usize) -> Option<()> {
        (0..most).find_map(|_| match self.byte() {
            Some(b) => (b & 0x80 == 0).then_some(Some(())),
            None => Some(None),
        })?
    }

    /// What a length and as many bytes hold, its places as here.
    fn sized(&mut self) -> Option<From<'a>> {
        let n = self.u32()? as usize;
        let at = self.at;
        self.take(n)?;
        Some(From {
            of: &self.of[..at + n],
            at,
        })
    }

    fn name(&mut self) -> Option<&'a str> {
        let n = self.u32()? as usize;
        std::str::from_utf8(self.take(n)?).ok()
    }

    /// A value's type.
    fn value(&mut self) -> Option<u8> {
        self.byte()
            .filter(|b| matches!(b, 0x7B..=I32 | 0x6F | 0x70))
    }

    fn values(&mut self) -> Option<&'a [u8]> {
        let n = self.u32()? as usize;
        let from = self.at;
        for _ in 0..n {
            self.value()?;
        }
        Some(&self.of[from..self.at])
    }

    /// Passes a block's type.
    fn pass_block(&mut self) -> Option<()> {
        match self.of.get(self.at)? {
            // A type's number: 0 or more, so its sign bit is clear.
            b if b & 0xC0 != 0x40 => self.pass_signed(5),
            0x40 => self.byte().map(drop),
            _ => self.value().map(drop),
        }
    }

    /// Passes where a load or a store goes, in the one memory.
    fn pass_place(&mut self) -> Option<()> {
        self.u32().filter(|align| *align < 64)?;
        self.u32().map(drop)
    }
}

fn put_u32(out: &mut Vec<u8>, mut n: u32) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

fn put_i64(out: &mut Vec<u8>, mut n: i64) {
    while !(-0x40..0x40).contains(&n) {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8 & 0x7F);
}

fn put_name(out: &mut Vec<u8>, name: &str) {
    put_u32(out, name.len() as u32);
    out.extend_from_slice(name.as_bytes());
}

fn put_section(out: &mut Vec<u8>, id: u8, body: &[u8]) {
    out.push(id);
    put_u32(out, body.len() as u32);
    out.extend_from_slice(body);
}

/// Refuses a module that imports anything.
fn imports(of: &mut From<'_>) -> Result<(), Error> {
    if of.u32() == Some(0) {
        return Ok(());
    }
    let mut name = || of.name().unwrap_or("?").to_owned();
    let (module, name) = (name(), name());
    Err(Error::Imports { module, name })
}

/// What a decoder's module exports, as far as it's found.
#[derive(Default)]
struct Exports {
    memory: bool,
    room: bool,
    call: bool,
    abi: Option<u32>,
}

impl Exports {
    fn check(&self) -> Result<(), Error> {
        match self.abi {
            None => return Err(Error::Lacks("tickwave_abi_2")),
            Some(ABI) => {}
            Some(built) => return Err(Error::Boundary(built)),
        }
        for (has, what) in [
            (self.memory, "memory"),
            (self.room, "tickwave_room(i32) -> i32"),
            (self.call, "tickwave_call(i32, i32) -> i64"),
        ] {
            if !has {
                return Err(Error::Lacks(what));
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct Meter<'a> {
    /// Each type's parameters and results.
    types: Vec<(&'a [u8], &'a [u8])>,
    /// Each function's type.
    functions: Vec<u32>,
    /// How many globals the module has: the place of the one that's added after them.
    fuel: u32,
    /// The global is written.
    given: bool,
    exports: Exports,
}

impl<'a> Meter<'a> {
    /// Writes what section `id` is once metered. None where it doesn't read.
    fn section(&mut self, id: u8, from: &mut From<'a>, out: &mut Vec<u8>) -> Option<()> {
        let whole = from.at;
        match id {
            section::TYPE => {
                for _ in 0..from.u32()? {
                    // A function's type: no other in this version.
                    from.byte().filter(|b| *b == 0x60)?;
                    self.types.push((from.values()?, from.values()?));
                }
            }
            section::FUNCTION => {
                for _ in 0..from.u32()? {
                    self.functions.push(from.u32()?);
                }
            }
            section::TABLE => {
                let n = from.u32()?;
                put_u32(out, n);
                for _ in 0..n {
                    out.push(from.value()?);
                    limit(from, TABLE_AT_MOST / u64::from(n), out)?;
                }
                return (from.left() == 0).then_some(());
            }
            section::MEMORY => {
                // One at most: more are of a later version, and each would have its own limit.
                let n = from.u32().filter(|n| *n <= 1)?;
                put_u32(out, n);
                for _ in 0..n {
                    limit(from, (MEMORY_AT_MOST >> 16) as u64, out)?;
                }
                return (from.left() == 0).then_some(());
            }
            section::GLOBAL => {
                self.fuel = from.u32()?;
                put_u32(out, self.fuel.checked_add(1)?);
                out.extend_from_slice(&from.of[from.at..]);
                global(out);
                self.given = true;
                return Some(());
            }
            section::EXPORT => {
                let n = from.u32()?;
                put_u32(out, n.checked_add(1)?);
                let all = from.at;
                for _ in 0..n {
                    self.export(from.name()?, from.byte()?, from.u32()?)?;
                }
                out.extend_from_slice(&from.of[all..from.at]);
                put_name(out, FUEL_GLOBAL);
                out.push(3);
                put_u32(out, self.fuel);
                return (from.left() == 0).then_some(());
            }
            section::CODE => {
                let n = from.u32()?;
                put_u32(out, n);
                let mut code = vec![];
                for f in 0..n as usize {
                    code.clear();
                    self.function(f, &mut from.sized()?, &mut code)?;
                    put_u32(out, code.len() as u32);
                    out.extend_from_slice(&code);
                }
                return (from.left() == 0).then_some(());
            }
            _ => {}
        }
        out.extend_from_slice(&from.of[whole..]);
        Some(())
    }

    /// Writes the global before the first section that comes after globals, in a module that has
    /// none of its own.
    fn give_global(&mut self, out: &mut Vec<u8>) {
        if !std::mem::replace(&mut self.given, true) {
            let mut globals = vec![1];
            global(&mut globals);
            put_section(out, section::GLOBAL, &globals);
        }
    }

    fn export(&mut self, name: &str, kind: u8, at: u32) -> Option<()> {
        const FUNCTION: u8 = 0;
        const MEMORY: u8 = 2;
        let of = |params: &[u8], results: &[u8]| {
            let is = self.functions.get(at as usize);
            is.and_then(|&t| self.types.get(t as usize)) == Some(&(params, results))
        };
        match (name, kind) {
            ("memory", MEMORY) => self.exports.memory = true,
            ("tickwave_room", FUNCTION) => self.exports.room = of(&[I32], &[I32]),
            ("tickwave_call", FUNCTION) => self.exports.call = of(&[I32, I32], &[I64]),
            (FUEL_GLOBAL, _) => return None,
            (_, FUNCTION) => {
                let built = name.strip_prefix("tickwave_abi_");
                let built = built.and_then(|n| n.parse().ok());
                self.exports.abi = self.exports.abi.or(built);
            }
            _ => {}
        }
        Some(())
    }

    /// Writes the body of function `n`.
    fn function(&self, n: usize, from: &mut From<'_>, out: &mut Vec<u8>) -> Option<()> {
        let of = *self.functions.get(n)? as usize;
        let mut locals = self.types.get(of)?.0.len() as u32;
        let groups = from.u32()?;
        put_u32(out, groups.checked_add(2)?);
        let all = from.at;
        for _ in 0..groups {
            locals = locals.checked_add(from.u32()?)?;
            from.value()?;
        }
        out.extend_from_slice(&from.of[all..from.at]);
        out.extend_from_slice(&[1, I64, 1, I32]);
        let mut ops = vec![];
        while from.left() > 0 {
            let start = from.at;
            ops.push((op(from)?, start..from.at));
        }
        let mut costs = costs(&ops).into_iter();
        let pay = |out: &mut Vec<u8>, cost: Cost| self.pay(out, locals, cost);
        if let Some(cost) = costs.next().filter(|c| *c > 0) {
            pay(out, Cost::Is(cost));
        }
        for (op, bytes) in ops {
            if op == Op::Bulk {
                pay(out, Cost::Top);
            }
            out.extend_from_slice(&from.of[bytes]);
            if op == Op::Loop {
                pay(out, Cost::Is(costs.next()?));
            }
        }
        Some(())
    }

    /// Writes the code that takes `cost` from the global, and traps where that leaves less than
    /// nothing. `local` is the first of the two locals it has.
    fn pay(&self, out: &mut Vec<u8>, local: u32, cost: Cost) {
        const LOCAL_GET: u8 = 0x20;
        const LOCAL_TEE: u8 = 0x22;
        const GLOBAL_GET: u8 = 0x23;
        const GLOBAL_SET: u8 = 0x24;
        const I64_CONST: u8 = 0x42;
        const I64_LT_S: u8 = 0x53;
        const I64_SUB: u8 = 0x7D;
        const I64_EXTEND_I32_U: u8 = 0xAD;
        let with = |out: &mut Vec<u8>, op: u8, at: u32| {
            out.push(op);
            put_u32(out, at);
        };
        let (left, length) = (local, local + 1);
        if let Cost::Top = cost {
            with(out, LOCAL_TEE, length);
        }
        with(out, GLOBAL_GET, self.fuel);
        match cost {
            Cost::Is(n) => {
                out.push(I64_CONST);
                put_i64(out, n);
            }
            Cost::Top => {
                with(out, LOCAL_GET, length);
                out.push(I64_EXTEND_I32_U);
            }
        }
        out.push(I64_SUB);
        with(out, LOCAL_TEE, left);
        with(out, GLOBAL_SET, self.fuel);
        with(out, LOCAL_GET, left);
        // Less than 0: `if` of no value, `unreachable`, `end`.
        out.extend_from_slice(&[I64_CONST, 0, I64_LT_S, 0x04, 0x40, 0x00, 0x0B]);
    }
}

#[derive(Clone, Copy)]
enum Cost {
    Is(i64),
    /// As much as the number on top of the stack, which stays there.
    Top,
}

/// Writes the global: an `i64` that changes, full.
fn global(out: &mut Vec<u8>) {
    out.extend_from_slice(&[I64, 1, 0x42]);
    put_i64(out, FUEL);
    out.push(0x0B);
}

/// Writes a table's or a memory's limits, its largest size at most `most`.
fn limit(from: &mut From<'_>, most: u64, out: &mut Vec<u8>) -> Option<()> {
    let (has, least) = (from.byte()?, from.u32()?);
    let largest = match has {
        0 => most,
        1 => u64::from(from.u32()?).min(most),
        // One that's shared, or of 64 bits.
        _ => return None,
    };
    out.push(1);
    put_u32(out, least);
    put_u32(out, largest as u32);
    Some(())
}

/// What an instruction is to the meter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Loop,
    /// Any other that opens a block.
    Block,
    End,
    Call,
    /// One that works on as many bytes or entries as the top of the stack says.
    Bulk,
    Other,
}

/// Passes an instruction. None for one that isn't WebAssembly 2.0's.
fn op(from: &mut From<'_>) -> Option<Op> {
    match from.byte()? {
        // unreachable, nop, else, return, drop, select
        0x00 | 0x01 | 0x05 | 0x0F | 0x1A | 0x1B => {}
        kind @ 0x02..=0x04 => {
            from.pass_block()?;
            return Some(if kind == 0x03 { Op::Loop } else { Op::Block });
        }
        0x0B => return Some(Op::End),
        // br, br_if, the locals, the globals, table.get and table.set, ref.func
        0x0C | 0x0D | 0x20..=0x26 | 0xD2 => drop(from.u32()?),
        // br_table
        0x0E => {
            for _ in 0..=from.u32()? {
                from.u32()?;
            }
        }
        0x10 => {
            from.u32()?;
            return Some(Op::Call);
        }
        // call_indirect
        0x11 => {
            from.u32()?;
            from.u32()?;
            return Some(Op::Call);
        }
        // select, of a type given
        0x1C => drop(from.values()?),
        // The loads and the stores.
        0x28..=0x3E => from.pass_place()?,
        // memory.size and memory.grow
        0x3F | 0x40 => drop(from.u32()?),
        0x41 => from.pass_signed(5)?,
        0x42 => from.pass_signed(10)?,
        0x43 => drop(from.take(4)?),
        0x44 => drop(from.take(8)?),
        // Arithmetic, comparisons and conversions, and ref.is_null.
        0x45..=0xC4 | 0xD1 => {}
        // ref.null
        0xD0 => drop(from.value()?),
        0xFC => match from.u32()? {
            // Conversions that saturate.
            0..=7 => {}
            // memory.init, memory.copy, table.init, table.copy
            8 | 10 | 12 | 14 => {
                from.u32()?;
                from.u32()?;
                return Some(Op::Bulk);
            }
            // memory.fill, table.grow, table.fill
            11 | 15 | 17 => {
                from.u32()?;
                return Some(Op::Bulk);
            }
            // data.drop, elem.drop, table.size
            9 | 13 | 16 => drop(from.u32()?),
            _ => return None,
        },
        // The vectors.
        0xFD => match from.u32()? {
            0..=11 | 92 | 93 => from.pass_place()?,
            // v128.const, i8x16.shuffle
            12 | 13 => drop(from.take(16)?),
            // A lane taken out or put in.
            21..=34 => drop(from.byte()?),
            84..=91 => {
                from.pass_place()?;
                from.byte()?;
            }
            // Those past 255 are the relaxed ones, whose results differ between machines.
            14..=20 | 35..=83 | 94..=255 => {}
            _ => return None,
        },
        _ => return None,
    }
    Some(Op::Other)
}

/// What a function's own instructions cost, and then each of its loops' in order, without what a
/// loop in them pays for.
fn costs(ops: &[(Op, Range<usize>)]) -> Vec<i64> {
    let mut costs = vec![0];
    let mut calls = false;
    // What each open block is in, which its end goes back to.
    let (mut open, mut at) = (vec![], 0);
    for (op, _) in ops {
        costs[at] += 1;
        match op {
            Op::Loop => {
                open.push(at);
                at = costs.len();
                costs.push(0);
            }
            Op::Block => open.push(at),
            Op::End => at = open.pop().unwrap_or(0),
            Op::Call => calls = true,
            Op::Bulk | Op::Other => {}
        }
    }
    if !calls && costs.len() == 1 && costs[0] <= FREE_AT_MOST {
        costs[0] = 0;
    }
    costs
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasmparser::{BinaryReader, OperatorsReader, WasmFeatures};

    /// Whether `bytes` begin with an instruction of WebAssembly 2.0, and how long it is, as another
    /// reader has it.
    fn other(bytes: &[u8]) -> Option<usize> {
        let reader = BinaryReader::new_features(bytes, 0, WasmFeatures::WASM2);
        let mut ops = OperatorsReader::new(reader);
        ops.read().ok()?;
        Some(ops.original_position() as usize)
    }

    /// Were an instruction read shorter or longer than a runtime reads it, code could hide from the
    /// meter in what's left. Were one not known, honest modules would be refused.
    #[test]
    fn each_instruction_is_as_long_as_another_reader_finds_it() {
        let mut r = fastrand::Rng::with_seed(7);
        let mut unknown = vec![];
        for first in 0..=255 {
            let prefix = matches!(first, 0xFC | 0xFD);
            for second in 0..if prefix { 600 } else { 1 } {
                let (mut ours, mut theirs) = (0, 0);
                for _ in 0..400 {
                    let mut bytes = vec![first];
                    if prefix {
                        put_u32(&mut bytes, second);
                    }
                    let small = r.bool();
                    bytes.extend((0..40).map(|_| if small { r.u8(..4) } else { r.u8(..) }));
                    let mut from = From { of: &bytes, at: 0 };
                    let read = op(&mut from).map(|_| from.at);
                    let other = other(&bytes);
                    if read.is_some() && other.is_some() {
                        assert_eq!(read, other, "{bytes:x?}");
                    }
                    ours += usize::from(read.is_some());
                    theirs += usize::from(other.is_some());
                }
                // One that only this reads, a runtime refuses.
                if ours == 0 && theirs > 0 {
                    unknown.push((first, second));
                }
            }
        }
        let later = |&(first, second): &(u8, u32)| match first {
            // Exceptions, tail calls, typed function references and garbage collection.
            0x08..=0x0A | 0x12..=0x15 | 0x1F | 0xD3..=0xD6 | 0xE0..=0xE6 | 0xFB => true,
            // Discarded memory and wide arithmetic, relaxed vectors, and threads.
            0xFC => second > 17,
            0xFD => second > 255,
            0xFE => true,
            _ => false,
        };
        unknown.retain(|i| !later(i));
        assert!(unknown.is_empty(), "{unknown:x?}");
    }
}
