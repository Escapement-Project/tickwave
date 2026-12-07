//! Each frame's timing, for the wall-clock harness in `figures/`: with `TICKWAVE_FIGURES` naming a
//! file, every frame appends a line to it. The times are CLOCK_MONOTONIC's, in nanoseconds, the
//! clock a driver stamps its inputs with.

use std::fs::File;
use std::io::{BufWriter, Write};

pub struct Figures {
    out: BufWriter<File>,
}

impl Figures {
    /// The log `TICKWAVE_FIGURES` names, made afresh; None where it names none.
    pub fn from_env() -> Option<Self> {
        let path = std::env::var_os("TICKWAVE_FIGURES")?;
        let file = File::create(path).ok()?;
        Some(Self {
            out: BufWriter::new(file),
        })
    }

    /// A frame's line: when its `ui` began and ended; the CPU time eframe measured for the frame
    /// before, in microseconds, from its start to the end of its paint, the wait for vsync left
    /// out; and what the graph drew, from which a driver finds the first frame that shows an
    /// input.
    pub fn frame(&mut self, began: u64, cpu: Option<f32>, drawn: &str) {
        let ended = now();
        let cpu = cpu.map_or(-1, |s| (s * 1e6).round() as i64);
        let _ = writeln!(self.out, "{began} {ended} {cpu} {drawn}");
        let _ = self.out.flush();
    }
}

/// CLOCK_MONOTONIC, in nanoseconds.
pub fn now() -> u64 {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}
