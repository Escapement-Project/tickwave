//! How recordings store their digital edges, block by block. For each digital channel and for the
//! file: blocks, edges, the blocks' compressed bytes and bits an edge; the share of blocks and of
//! edges in blocks whose every interval is under 128 steps, one LEB128 byte each, at step 1 and at
//! a larger step; and the commonest steps. A decode path taken only at step 1 with one byte an
//! interval reaches the first of those shares and no more.
//!
//! A block that holds one edge has no interval, so it counts as one byte an interval. A block that
//! holds none has no section, so it counts in neither share. The file's bits an edge count every
//! byte of it, header, index and overview included.
//!
//! `cargo run --release -p escapement-tickwave-bench --example edge_blocks -- REC...`

use std::collections::BTreeMap;
use std::process::ExitCode;

use escapement_tickwave_format::codec::get_uleb;
use escapement_tickwave_format::decode::{Index, inflate};
use escapement_tickwave_format::header::ChannelKind;

type Error = Box<dyn std::error::Error>;

/// How many of the commonest steps a row names.
const STEPS: usize = 3;

#[derive(Default)]
struct Tally {
    blocks: u64,
    /// Blocks holding no edge.
    empty: u64,
    edges: u64,
    /// The blocks' frames.
    bytes: u64,
    /// Blocks, and their edges, whose every interval takes one byte: at step 1, and at a larger
    /// step.
    one_byte: [(u64, u64); 2],
    /// Blocks and edges at each step.
    steps: BTreeMap<u64, (u64, u64)>,
    /// Blocks where an interval under 128 steps takes more than one byte.
    padded: u64,
}

impl Tally {
    fn add(&mut self, other: &Tally) {
        self.blocks += other.blocks;
        self.empty += other.empty;
        self.edges += other.edges;
        self.bytes += other.bytes;
        for (a, b) in self.one_byte.iter_mut().zip(other.one_byte) {
            *a = (a.0 + b.0, a.1 + b.1);
        }
        for (&step, &(blocks, edges)) in &other.steps {
            let s = self.steps.entry(step).or_default();
            *s = (s.0 + blocks, s.1 + edges);
        }
        self.padded += other.padded;
    }

    fn row(&self, name: &str) -> String {
        let of = |part: u64, whole: u64| match whole {
            0 => "-".to_string(),
            _ => format!("{:.1}%", 100.0 * part as f64 / whole as f64),
        };
        let held = self.blocks - self.empty;
        let mut steps: Vec<_> = self.steps.iter().collect();
        steps.sort_by_key(|(step, (_, edges))| (std::cmp::Reverse(*edges), **step));
        let steps: Vec<String> = (steps.iter().take(STEPS))
            .map(|(step, (_, edges))| format!("{step} {}", of(*edges, self.edges)))
            .collect();
        let bits = match self.edges {
            0 => "-".to_string(),
            n => format!("{:.3}", self.bytes as f64 * 8.0 / n as f64),
        };
        let [one, more] = self.one_byte;
        format!(
            "  {name:<20} {:>7} {:>6} {:>11} {:>11} {bits:>9} {:>9} {:>9} {:>9} {:>9}   {}",
            self.blocks,
            self.empty,
            self.edges,
            self.bytes,
            of(one.0, held),
            of(one.1, self.edges),
            of(more.0, held),
            of(more.1, self.edges),
            steps.join(", "),
        )
    }
}

/// A digital block's decoded section of `count` edges: its step, whether each interval takes one
/// byte, and whether each is under 128 steps.
fn section(payload: &[u8], count: u64) -> Result<(u64, bool, bool), Error> {
    let mut at = 0;
    let step = get_uleb(payload, &mut at).ok_or("a step cut short")?;
    get_uleb(payload, &mut at).ok_or("a first edge cut short")?;
    let one_byte = (payload.len() - at) as u64 == count - 1;
    let mut longest = 0;
    for _ in 1..count {
        longest = longest.max(get_uleb(payload, &mut at).ok_or("an interval cut short")?);
    }
    if at != payload.len() {
        return Err("bytes after the last edge".into());
    }
    Ok((step, one_byte, longest < 128))
}

fn report(path: &str) -> Result<(), Error> {
    let file = std::fs::read(path)?;
    let index = Index::of_file(&file)?;
    let header = index.header();
    let mut whole = Tally::default();
    let mut rows = vec![];
    for (c, ch) in header.channels.iter().enumerate() {
        if !matches!(ch.data, ChannelKind::Digital { .. }) {
            continue;
        }
        if let Some(codec) = &ch.codec {
            rows.push(format!("  {}: codec {codec}, not read", ch.name));
            continue;
        }
        if !index.footer.available(c) {
            rows.push(format!("  {}: unavailable to this version", ch.name));
            continue;
        }
        let mut t = Tally::default();
        for b in &index.blocks[c] {
            let count = u64::from(b.row.items(true));
            t.blocks += 1;
            t.edges += count;
            t.bytes += u64::from(b.row.length);
            if count == 0 {
                t.empty += 1;
                continue;
            }
            let at = b.row.offset as usize;
            let frame = file
                .get(at..at + b.row.length as usize)
                .ok_or("a block past the file's end")?;
            let payload = inflate(frame, b.row.decoded_length as usize)?;
            let (step, one_byte, under) = section(&payload, count)
                .map_err(|e| format!("{}'s block at tick {}: {e}", ch.name, b.start))?;
            if one_byte {
                let k = usize::from(step > 1);
                t.one_byte[k] = (t.one_byte[k].0 + 1, t.one_byte[k].1 + count);
            }
            t.padded += u64::from(one_byte != under);
            let s = t.steps.entry(step).or_default();
            *s = (s.0 + 1, s.1 + count);
        }
        rows.push(t.row(&ch.name));
        whole.add(&t);
    }
    println!(
        "{path}: {} bytes, {} edges, {} bits an edge",
        file.len(),
        whole.edges,
        match whole.edges {
            0 => "-".to_string(),
            n => format!("{:.3}", file.len() as f64 * 8.0 / n as f64),
        }
    );
    println!(
        "  one byte an interval: the share of blocks holding an edge, and of edges, at step 1 \
         (@1) and at a larger step (@>1)"
    );
    println!(
        "  {:<20} {:>7} {:>6} {:>11} {:>11} {:>9} {:>9} {:>9} {:>9} {:>9}   commonest steps, \
         share of edges",
        "channel",
        "blocks",
        "empty",
        "edges",
        "bytes",
        "bits/edge",
        "blocks@1",
        "edges@1",
        "blocks@>1",
        "edges@>1"
    );
    for row in rows {
        println!("{row}");
    }
    println!("{}", whole.row("all digital"));
    if whole.padded > 0 {
        println!(
            "  {} blocks hold an interval under 128 steps in more than one byte",
            whole.padded
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    if paths.is_empty() {
        eprintln!("usage: edge_blocks REC...");
        return ExitCode::FAILURE;
    }
    let mut code = ExitCode::SUCCESS;
    for path in &paths {
        if let Err(e) = report(path) {
            eprintln!("{path}: {e}");
            code = ExitCode::FAILURE;
        }
    }
    code
}
