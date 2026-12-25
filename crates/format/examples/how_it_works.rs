//! Writes what the "How it works" page's drawing and fetching figures show of a recording: its
//! digital channels' overview levels, their edges over a few short spots, and where everything in the
//! file lies. `web/scripts/how-it-works.ts` runs it and compresses what it writes; run it from
//! the repository:
//!
//!     cargo run --release -p escapement-tickwave-format --example how_it_works -- \
//!         gcc-oscan1-probe-rs.tickwave TCKC OUT 652ms 14950ms ...
//!
//! OUT holds a `u32` length, that many bytes of JSON, then the arrays the JSON places by offset: each
//! level's density a byte a bucket, then its duty two buckets a byte, and each channel's edges in each
//! spot as the steps between them in LEB128, the first from the spot's start. CHANNEL is the one the
//! drawing figure shows.

use std::path::Path;

use escapement_tickwave_format::decode::{Index, from_memory};
use escapement_tickwave_format::header::{ChannelKind, LEVEL_BIT};
use escapement_tickwave_format::overview::{ChannelOverview, Level};
use serde_json::{Value, json};

/// How long a spot is, in ticks of a nanosecond.
const SPOT: i64 = 16_000_000;

type Failure = Box<dyn std::error::Error>;

fn leb128(out: &mut Vec<u8>, mut n: u64) {
    while n > 127 {
        out.push((n & 127) as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

/// Each record of the file as `[kind, start, end]`, neighbours of one kind joined.
fn records(file: &[u8]) -> Result<Vec<[usize; 3]>, Failure> {
    let mut out: Vec<[usize; 3]> = vec![];
    // The magic and the version come before the first record, the trailer after the last.
    let (mut at, end) = (12, file.len() - 24);
    while at < end {
        let n = u32::from_le_bytes(file[at + 1..at + 5].try_into()?) as usize;
        let next = at + 13 + n;
        let kind = usize::from(file[at]);
        match out.last_mut() {
            Some(r) if r[0] == kind => r[2] = next,
            _ => out.push([kind, at, next]),
        }
        at = next;
    }
    Ok(out)
}

/// Puts a level's densities, then its duties, on the end of `data`: where, and how many buckets.
fn buckets(data: &mut Vec<u8>, level: &Level) -> Result<(usize, usize), Failure> {
    let ChannelOverview::Digital { density, duty } = &level.data else {
        return Err("a digital channel's level".into());
    };
    let at = data.len();
    data.extend(density);
    data.extend(duty);
    Ok((at, density.len()))
}

/// One channel: its blocks and its levels, finest first and the strip last, each with its overview
/// blocks' places, its index pages', and its buckets, which go on the end of `data`.
fn channel(file: &[u8], ix: &Index, c: usize, data: &mut Vec<u8>) -> Result<Value, Failure> {
    let ch = &ix.header().channels[c];
    let ChannelKind::Digital { edges, .. } = ch.data else {
        return Err(format!("{} isn't digital", ch.name).into());
    };
    let at = &ix.footer.channels[c];
    let pages = |t: &escapement_tickwave_format::index::TableIndex| -> Result<Value, Failure> {
        let mut fetch = from_memory(file);
        let pages = t.pages::<escapement_tickwave_format::decode::DecodeError>(0, &mut fetch)?;
        Ok(pages.iter().map(|p| json!([p.offset, p.length])).collect())
    };
    let blocks: Vec<Value> = (ix.blocks[c].iter())
        .map(|b| json!([b.start, b.row.offset, b.row.length, b.row.word & !LEVEL_BIT]))
        .collect();
    let mut levels = vec![];
    for (li, (level, table)) in at.levels.iter().enumerate() {
        let rows: Vec<Value> = (ix.levels[c][li].iter())
            .map(|r| json!([r.k, r.row.n, r.row.offset, r.row.length]))
            .collect();
        let (at, count) = buckets(data, &ix.level_in(file, c, li)?)?;
        levels.push(json!({ "shift": level.shift, "count": count, "at": at, "pages": pages(table)?, "rows": rows }));
    }
    let strip = ix.footer.strip(c)?;
    let (from, count) = buckets(data, &strip)?;
    levels
        .push(json!({ "shift": strip.shift, "count": count, "at": from, "pages": [], "rows": [] }));
    Ok(json!({
        "name": ch.name, "edges": edges, "levels": levels, "blocks": blocks,
        "pages": pages(at.blocks.as_ref().ok_or("no blocks")?)?,
    }))
}

/// Channel `c`'s edges from `from` to `to`, which go on the end of `data`, and its level at `from`.
fn edges(
    file: &[u8],
    ix: &Index,
    c: usize,
    [from, to]: [i64; 2],
    data: &mut Vec<u8>,
) -> Result<Value, Failure> {
    let mut edges: Vec<i64> = vec![];
    // The level at the spot's start: its first block's, turned by each edge before the spot.
    let mut high = None;
    for (k, b) in ix.blocks[c].iter().enumerate() {
        if b.end <= from || b.start >= to {
            continue;
        }
        let block = ix.block_in(file, c, k)?;
        let ticks = block.data.source_ticks().ok_or("a digital block")?;
        let before = ticks.partition_point(|&t| t < from);
        high.get_or_insert((b.row.word & LEVEL_BIT != 0) ^ (before % 2 == 1));
        edges.extend(ticks[before..].iter().take_while(|&&t| t < to));
    }
    let mut last = from;
    let at = data.len();
    for &t in &edges {
        leb128(data, u64::try_from(t - last)?);
        last = t;
    }
    let high = high.ok_or("a spot outside the recording")?;
    Ok(json!({ "high": high, "count": edges.len(), "at": at }))
}

fn main() -> Result<(), Failure> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, spotted, out, spots @ ..] = &args[..] else {
        return Err("how_it_works RECORDING CHANNEL OUT SPOT…".into());
    };
    let file = std::fs::read(input)?;
    let ix = Index::of_file(&file)?;
    let header = ix.header();
    let c = (header.channels.iter().position(|c| c.name == *spotted)).ok_or("no such channel")?;
    let mut data: Vec<u8> = vec![];

    let channels: Vec<Value> = (0..header.channels.len())
        .map(|c| channel(&file, &ix, c, &mut data))
        .collect::<Result<_, _>>()?;

    let mut held = vec![];
    for spot in spots {
        let ms: i64 = spot.strip_suffix("ms").ok_or("a spot is in ms")?.parse()?;
        let (from, to) = (ms * 1_000_000, ms * 1_000_000 + SPOT);
        let wires: Vec<Value> = (0..header.channels.len())
            .map(|c| edges(&file, &ix, c, [from, to], &mut data))
            .collect::<Result<_, _>>()?;
        held.push(json!({ "from": from, "to": to, "wires": wires }));
    }

    let name = Path::new(input).file_name().and_then(|n| n.to_str());
    let json = serde_json::to_vec(&json!({
        "file": name, "bytes": file.len(), "length": header.length, "spotted": c, "spots": held,
        "footer": ix.footer.trailer.footer_offset,
        "records": records(&file)?, "channels": channels,
    }))?;
    let mut bytes = u32::try_from(json.len())?.to_le_bytes().to_vec();
    bytes.extend(json);
    bytes.extend(data);
    std::fs::write(out, bytes)?;
    Ok(())
}
