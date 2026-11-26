//! How long one host step takes, which bounds how long a decode view's UI can wait for the host,
//! and the two ways a view could run the forward pass, each against a UI that draws at 60 Hz and
//! holds the host for DRAW_MS of each frame: stepped on the UI thread for SLICE_MS of each frame,
//! or on a worker that the UI locks for its draw.
//!
//! `cargo run --release -p escapement-tickwave-decoders --example step_times -- REC STACK
//! [WINDOW] [KEEP] [SLICE_MS] [DRAW_MS]`

#[path = "times/mod.rs"]
mod times;

use clap::Parser;
use escapement_tickwave_decode::Tick;
use escapement_tickwave_view::{Cache, Recording};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use times::{Error, busy, quantiles, stack};

#[derive(Parser)]
struct Args {
    rec: PathBuf,
    /// `swd` (SWD, ADIv5 and MEM-AP), `jtag` or `cjtag` (cJTAG with JTAG on it).
    #[arg(default_value = "swd")]
    stack: String,
    /// The wire decoder's window, in ticks.
    #[arg(default_value_t = 100_000)]
    window: Tick,
    /// 1 keeps every item, as a view showing all of a recording would; 0 keeps none, as a forward
    /// pass with nothing on screen.
    #[arg(default_value_t = 1)]
    keep: u8,
    /// The UI thread's slice of each frame for stepping, in milliseconds.
    #[arg(default_value_t = 8.0)]
    slice_ms: f64,
    /// How long the UI holds the host each frame, in milliseconds.
    #[arg(default_value_t = 1.0)]
    draw_ms: f64,
}

const QUANTILES: [f64; 4] = [0.5, 0.9, 0.99, 0.999];

const FRAME: Duration = Duration::from_nanos(16_666_667);

/// Sleeps to the next frame after `next`, or starts the next one now when the frame ran over.
fn next_frame(next: &mut Instant) {
    *next += FRAME;
    match next.checked_duration_since(Instant::now()) {
        Some(w) => std::thread::sleep(w),
        None => *next = Instant::now(),
    }
}

fn main() -> Result<(), Error> {
    let args = Args::parse();
    let (kind, window, keep) = (args.stack.as_str(), args.window, args.keep == 1);
    let slice = Duration::from_secs_f64(args.slice_ms / 1e3);
    let draw = Duration::from_secs_f64(args.draw_ms / 1e3);
    let file = std::fs::File::open(&args.rec)?;
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(64 << 20))?);
    println!(
        "{}: {kind}, window {window} ticks, keep {keep}, slice {slice:?}, draw {draw:?}",
        args.rec.display()
    );

    // Each step alone, back to back.
    let (mut h, _) = stack(&rec, kind, window, keep)?;
    let mut steps = vec![];
    let all = Instant::now();
    loop {
        let t = Instant::now();
        let ran = h.step()?;
        steps.push(t.elapsed());
        if !ran {
            break;
        }
    }
    let alone = all.elapsed();
    drop(h);
    let over = |v: &[Duration], ms: u64| v.iter().filter(|d| d.as_millis() >= ms.into()).count();
    println!(
        "steps: {}; whole pass {:.3} s; steps of 4 ms or more {}, of 16 ms or more {}",
        quantiles(&mut steps, &QUANTILES),
        alone.as_secs_f64(),
        over(&steps, 4),
        over(&steps, 16)
    );

    // On the UI thread: each frame steps until its slice is spent, then draws.
    let (mut h, _) = stack(&rec, kind, window, keep)?;
    let (mut work, mut next) = (vec![], Instant::now());
    let all = Instant::now();
    loop {
        let f = Instant::now();
        let mut done = false;
        while f.elapsed() < slice {
            if !h.step()? {
                done = true;
                break;
            }
        }
        busy(draw);
        work.push(f.elapsed());
        if done {
            break;
        }
        next_frame(&mut next);
    }
    let ui = all.elapsed();
    drop(h);
    println!(
        "ui thread: frame work {}; pass {:.3} s ({:.2}x alone)",
        quantiles(&mut work, &QUANTILES),
        ui.as_secs_f64(),
        ui.as_secs_f64() / alone.as_secs_f64()
    );

    // On a worker: the worker steps while the UI does not want the host; each frame the UI
    // locks the host, waits for the step under way, and draws holding it.
    let host = Arc::new(Mutex::new(stack(&rec, kind, window, keep)?.0));
    let wants = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let worker = {
        let (host, wants, done) = (host.clone(), wants.clone(), done.clone());
        std::thread::spawn(move || -> Result<(), Error> {
            loop {
                while wants.load(Ordering::Acquire) {
                    std::thread::yield_now();
                }
                let ran = host.lock().map_err(|_| "poisoned")?.step()?;
                if !ran {
                    done.store(true, Ordering::Release);
                    return Ok(());
                }
            }
        })
    };
    let (mut waits, mut work, mut next) = (vec![], vec![], Instant::now());
    let all = Instant::now();
    while !done.load(Ordering::Acquire) {
        let f = Instant::now();
        wants.store(true, Ordering::Release);
        let held = host.lock().map_err(|_| "poisoned")?;
        waits.push(f.elapsed());
        wants.store(false, Ordering::Release);
        busy(draw);
        drop(held);
        work.push(f.elapsed());
        next_frame(&mut next);
    }
    worker.join().map_err(|_| "the worker panicked")??;
    let worked = all.elapsed();
    println!(
        "worker: the UI's wait {}",
        quantiles(&mut waits, &QUANTILES)
    );
    println!(
        "worker: frame work {}; pass {:.3} s ({:.2}x alone)",
        quantiles(&mut work, &QUANTILES),
        worked.as_secs_f64(),
        worked.as_secs_f64() / alone.as_secs_f64()
    );
    Ok(())
}
