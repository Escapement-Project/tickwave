//! A synthetic recorder for the demo's `--live`: a capture with V and I samples, a range flag,
//! `under_range` and DIO lanes, as verge's energy captures have when they record DIO pins (the
//! bench crate's layout, which view's `synth` example writes too), written in real time to a
//! temporary file on a thread of its own, as verge-probe's Recorder writes one: a batch of samples
//! every 10 ms, as the instrument's messages arrive, and a snapshot for the viewer at most once a
//! 16 ms frame.

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use escapement_tickwave_bench::{CLOCK_HZ, NOISE, codes, edges, marker};
use escapement_tickwave_egui::Viewer;
use escapement_tickwave_format::header::Declaration;
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Bundle, Finish, WriteOptions, Writer};
use tracing::{error, info, warn};

/// How often a batch of samples arrives, as the instrument's messages do.
const BATCH: Duration = Duration::from_millis(10);
const BATCHES_A_SECOND: u64 = 100;
/// The least time between two snapshots: one a 60 Hz frame.
const FRAME: Duration = Duration::from_millis(16);
/// How far the host's now runs ahead of the data, at most.
const AHEAD: Duration = Duration::from_millis(50);

/// The bench crate's layout, a sample every `period` ticks.
fn declaration(period: u64) -> Declaration {
    let mut d = escapement_tickwave_bench::declaration(Ratio::integer(period).unwrap());
    d.title = Some("A synthetic energy capture, live".into());
    d
}

/// The recorder's state between batches.
struct Synth {
    writer: Writer,
    file: File,
    rate: u64,
    period: u64,
    /// Samples written.
    pairs: u64,
    /// The xorshift noise's state.
    noise: u64,
    /// This second's edges not yet written.
    due: Vec<(i64, usize)>,
}

impl Synth {
    /// Where the data ends: the end of the last sample's time.
    fn end(&self) -> i64 {
        (self.pairs * self.period) as i64
    }

    /// The edges left in the second under way, after its last sample.
    fn rest(&mut self) -> Result<(), String> {
        while let Some((t, c)) = self.due.pop() {
            self.writer.edge(c, t).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Writes samples up to `to` with their edges, flushing at each whole second, and the bytes to
    /// the file.
    fn write(&mut self, to: u64) -> Result<(), String> {
        let e = |e: &dyn std::fmt::Display| e.to_string();
        while self.pairs < to {
            let i = self.pairs;
            let (s, k) = (i / self.rate, i % self.rate);
            if k == 0 {
                if s > 0 {
                    self.rest()?;
                    let _span = tracing::debug_span!("flush").entered();
                    self.writer
                        .flush((s * CLOCK_HZ) as i64)
                        .map_err(|x| e(&x))?;
                }
                self.due = edges(s);
                self.due.reverse();
                if s % 60 == 30 {
                    let marker = marker(s / 60 + 1, (s * CLOCK_HZ) as i64);
                    self.writer.annotation("verge", marker).map_err(|x| e(&x))?;
                }
            }
            let tick = (i * self.period) as i64;
            while let Some(&(t, c)) = self.due.last()
                && t <= tick
            {
                self.writer.edge(c, t).map_err(|x| e(&x))?;
                self.due.pop();
            }
            let (mv, na) = codes(s, &mut self.noise);
            self.writer.sample(0, mv).map_err(|x| e(&x))?;
            self.writer.sample(1, na).map_err(|x| e(&x))?;
            self.pairs += 1;
        }
        self.file
            .write_all(&self.writer.take_output())
            .map_err(|x| e(&x))?;
        self.file.flush().map_err(|x| e(&x))
    }
}

/// The newest snapshot's data end, in ticks, and when the viewer took it; None once the
/// recording is finished.
type Published = Arc<Mutex<Option<(i64, Instant)>>>;

/// A live recording under way, and the thread that writes it.
pub struct Live {
    /// Holds the file until the demo ends.
    _dir: tempfile::TempDir,
    stop: Arc<AtomicBool>,
    published: Published,
    thread: Option<JoinHandle<()>>,
}

impl Live {
    /// The host's now as verge-gui works it out: the newest snapshot's data end, and the time
    /// since it was handed over, at most `AHEAD` past the data. None once finished.
    pub fn now(&self) -> Option<i64> {
        let (end, at) = (*self.published.lock().unwrap_or_else(|e| e.into_inner()))?;
        let since = at.elapsed().min(AHEAD);
        Some(end + (since.as_secs_f64() * CLOCK_HZ as f64) as i64)
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Starts recording `rate` samples a second, for `seconds` if given, then finished and reopened.
/// The first `from` seconds are written as fast as they can be, and the viewer is made from the
/// snapshot of the batch after them.
pub fn start(
    ctx: &egui::Context,
    rate: u64,
    seconds: Option<u64>,
    from: u64,
) -> Result<(Arc<Viewer>, Live), String> {
    if rate == 0 || !CLOCK_HZ.is_multiple_of(rate) {
        return Err(format!(
            "{rate} samples a second: 96 MHz must be a multiple of the rate"
        ));
    }
    let period = CLOCK_HZ / rate;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path: PathBuf = dir.path().join("live.tickwave");
    let mut writer = Writer::new(
        declaration(period),
        WriteOptions {
            level: 16,
            block_bytes: 1 << 20,
            promise_with_items: true,
            ..WriteOptions::default()
        },
    )
    .map_err(|e| e.to_string())?;
    let mut file = File::create(&path).map_err(|e| e.to_string())?;
    file.write_all(&writer.take_output())
        .map_err(|e| e.to_string())?;
    writer.run(0, 0, 0).map_err(|e| e.to_string())?;
    writer.run(1, 0, 0).map_err(|e| e.to_string())?;
    let mut synth = Synth {
        writer,
        file,
        rate,
        period,
        pairs: 0,
        noise: NOISE,
        due: Vec::new(),
    };
    for s in 0..from {
        synth.write((s + 1) * rate)?;
    }
    let first = from * BATCHES_A_SECOND + 1;
    synth.write(due(first, rate))?;
    let viewer =
        Arc::new(Viewer::live(ctx, &path, synth.writer.snapshot()).map_err(|e| e.to_string())?);
    let published = Arc::new(Mutex::new(Some((synth.end(), Instant::now()))));
    info!(rate, path = %path.display(), "recording live");
    let stop = Arc::new(AtomicBool::new(false));
    let thread = {
        let (viewer, stop, published) = (
            Arc::clone(&viewer),
            Arc::clone(&stop),
            Arc::clone(&published),
        );
        std::thread::Builder::new()
            .name("synthetic recorder".into())
            .spawn(move || record(synth, &viewer, &stop, &published, seconds, first))
            .map_err(|e| e.to_string())?
    };
    Ok((
        viewer,
        Live {
            _dir: dir,
            stop,
            published,
            thread: Some(thread),
        },
    ))
}

/// The samples written by the end of batch `n`: a rate that 100 doesn't divide puts one more in
/// some batches than in others, and below 100 samples a second some batches hold none.
fn due(n: u64, rate: u64) -> u64 {
    (u128::from(n) * u128::from(rate) / u128::from(BATCHES_A_SECOND)) as u64
}

/// Writes a batch every `BATCH`, in step with the clock, from the batch after `first`, and hands
/// the viewer a snapshot at most once a `FRAME`, after the bytes it covers are in the file.
fn record(
    mut synth: Synth,
    viewer: &Viewer,
    stop: &AtomicBool,
    published: &Mutex<Option<(i64, Instant)>>,
    seconds: Option<u64>,
    first: u64,
) {
    let publish = |end: Option<i64>| {
        *published.lock().unwrap_or_else(|e| e.into_inner()) = end.map(|e| (e, Instant::now()));
    };
    let started = Instant::now();
    let end = seconds.map(|s| s * synth.rate);
    let mut behind = false;
    let mut last = Instant::now();
    let mut n = first;
    while !stop.load(Ordering::Relaxed) {
        n += 1;
        let at = started + BATCH * (n - first) as u32;
        match at.checked_duration_since(Instant::now()) {
            Some(wait) => std::thread::sleep(wait),
            None if !behind => {
                behind = true;
                warn!("the recorder fell behind the clock");
            }
            None => {}
        }
        let to = due(n, synth.rate).min(end.unwrap_or(u64::MAX));
        let written = {
            let _span = tracing::debug_span!("batch").entered();
            synth.write(to)
        };
        if let Err(e) = written {
            error!("the recorder stopped: {e}");
            return;
        }
        let last_batch = Some(synth.pairs) == end;
        if last.elapsed() >= FRAME || last_batch {
            last = Instant::now();
            let _span = tracing::debug_span!("publish").entered();
            viewer.update(synth.writer.snapshot());
            publish(Some(synth.end()));
        }
        if last_batch {
            if let Err(e) = synth.rest() {
                error!("the recorder stopped: {e}");
                return;
            }
            let length = synth.end();
            let finish = Finish {
                bundle: Some(Bundle::Generated {
                    stem: "live".into(),
                }),
                ..Finish::default()
            };
            let finished = synth
                .writer
                .finish(length, &[length; 6], finish)
                .map_err(|e| e.to_string())
                .and_then(|f| {
                    synth.file.write_all(&f.tail).map_err(|e| e.to_string())?;
                    synth.file.sync_all().map_err(|e| e.to_string())
                });
            match finished.and_then(|()| viewer.reopen().map_err(|e| e.to_string())) {
                Ok(()) => info!(seconds = ?seconds, "finished, and reopened"),
                Err(e) => error!("finishing: {e}"),
            }
            publish(None);
            return;
        }
    }
}
