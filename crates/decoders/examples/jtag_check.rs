//! JTAG over a recording's TCK, TMS, TDI and TDO, checked against what IEEE 1149.1 guarantees where
//! TDO is recorded: every IR scan captures a value whose two lowest bits are 01, and a DR scan
//! after Test-Logic-Reset, before any IR scan, shifts out IDCODE (bit 0 high) or BYPASS (one low
//! bit). The checker reads JTAG's items as they close, keeping each IR scan's capture to the end,
//! and a decoder stacked on JTAG reads its paths' states for zero-bit scans: the IR scans of the
//! switch from cJTAG to JTAG at a connect are counted apart, since no TAP captured them. `--rows`
//! keeps each item's span, to check that the items fit the rows and lanes JTAG's schema declares.
//!
//! `cargo run --release -p escapement-tickwave-decoders --example jtag_check -- REC [--tdo-at-rise | --tdo-at-fall] [--rows] [--chain 4,6]`
//!
//! `--chain` gives each TAP's IR length, nearest TDO first, and counts each TAP's parts of the
//! scans and the scans not cut, by why.
//!
//! TDO is read where the IR captures read unless a flag fixes the edge.

#[path = "check/mod.rs"]
mod check;

use check::Seen;
use clap::Parser;
use escapement_tickwave_decode::{Host, InputSpec, name, wire::WireSource};
use escapement_tickwave_decoders::jtag;
use escapement_tickwave_view::{Cache, Recording};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Parser)]
struct Args {
    rec: PathBuf,
    /// Read TDO at TCK's rise.
    #[arg(long, conflicts_with = "tdo_at_fall")]
    tdo_at_rise: bool,
    /// Read TDO at TCK's fall.
    #[arg(long)]
    tdo_at_fall: bool,
    /// Keep each item's span, to check it against JTAG's rows and lanes.
    #[arg(long)]
    rows: bool,
    #[command(flatten)]
    taps: check::Taps,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let (rows, chain, dp_tap) = (args.rows, args.taps.chain, args.taps.dp);
    let edge = match (args.tdo_at_rise, args.tdo_at_fall) {
        (true, _) => jtag::TdoEdge::Rise,
        (_, true) => jtag::TdoEdge::Fall,
        _ => jtag::TdoEdge::IrCapture,
    };
    let file = std::fs::File::open(&args.rec)?;
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(64 << 20))?);
    let mut lines = vec![];
    for n in ["TCK", "TMS", "TDI"] {
        lines.push(Some(rec.channel(n).ok_or(format!("no {n}"))?));
    }
    let tdo = rec.channel("TDO");
    lines.push(tdo);
    let source = WireSource::with_ports(rec.clone(), lines)?;
    let mut h = Host::default();
    let j = h.add(
        name("jtag"),
        jtag::definition(),
        InputSpec::Wire {
            source: Box::new(source),
            local: None,
        },
        jtag::makes().factory,
        &[jtag::tdo_edge(edge), jtag::chain(&chain)],
        vec![],
    )?;
    let seen = RefCell::new(Seen {
        spans: rows.then(Vec::new),
        ..Seen::default()
    });
    let read: check::Reader<'_> = Box::new(|i| check::check(&mut seen.borrow_mut(), i));
    let mut readers = vec![(j, read), check::watch_switch(&mut h, j, &seen)?];
    // `--dp TAP`: JTAG-DP on that TAP of the chain, ADIv5 on it, each tallied.
    let tallies = match dp_tap {
        Some(tap) => check::stack_dp(&mut h, j, tap, &mut readers)?,
        None => vec![],
    };
    let start = std::time::Instant::now();
    check::run(&mut h, readers)?;
    let seconds = start.elapsed().as_secs_f64();
    let label = format!(
        "TDO {}{}",
        tdo.is_some(),
        match edge {
            jtag::TdoEdge::Rise => " at TCK's rise",
            jtag::TdoEdge::Fall => " at TCK's fall",
            _ => " where the IR captures read",
        }
    );
    let tck = rec.channel("TCK");
    check::report(&h, j, &mut seen.borrow_mut(), &rec, tck, &label, seconds);
    for (what, t) in &tallies {
        println!("{what}: {}", check::tally_lines(t, 20).join(", "));
    }
    Ok(())
}
