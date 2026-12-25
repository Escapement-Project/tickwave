//! `tickwave recut`: a recording written again with blocks of the usual size.

use std::fs;
use std::ops::ControlFlow;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use escapement_tickwave_format::writer::WriteOptions;
use escapement_tickwave_import::repair;
use tracing::info;

use crate::TARGET;
use crate::input::{READS_RECORDINGS, needs_recording};
use crate::output::say_replaced;
use crate::words::{Rewritten, blocks};

pub fn recut_file(input: &Path, output: &Path, options: WriteOptions) -> Result<()> {
    let len = fs::metadata(input)
        .with_context(|| format!("reading {}", input.display()))?
        .len();
    needs_recording(input, READS_RECORDINGS)?;
    crate::output::check(output, [input])?;
    let started = Instant::now();
    let recut = match repair::recut_file(input, output, options, &mut |_| ControlFlow::Continue(()))
    {
        Ok(recut) => recut,
        Err(repair::Error::Shaped) => bail!(
            "{} is cut off, and it states the spans its channels keep, as a moved, trimmed or \
             merged recording does, so it isn't finished: make it again from its sources",
            input.display()
        ),
        Err(repair::Error::Recut(e)) => {
            return Err(e).with_context(|| format!("re-cutting {}", input.display()));
        }
        Err(e) => return Err(e.into()),
    };
    Rewritten {
        left_out: recut.left_out,
        carried: recut.carried,
        trimmed: recut.trimmed,
        hand_written: recut.hand_written,
    }
    .report();
    if recut.replaced {
        say_replaced(output);
    }
    info!(
        target: TARGET,
        "{}: {:.2} MB from {:.2} MB, {} blocks, {} in {:.1} s",
        output.display(),
        fs::metadata(output)?.len() as f64 / 1e6,
        len as f64 / 1e6,
        blocks(&recut.header),
        recut.header.content_id,
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use escapement_tickwave_format::model::{Recording, SourceFormat};
    use escapement_tickwave_format::recut::Recutter;

    use super::*;
    use crate::recording::read_footer;

    /// A recut whose last `consume` leaves bytes in the output: the finish's tail holds them, so
    /// the copy holds them once and reads back.
    #[test]
    fn a_recut_writes_what_its_last_feed_left_waiting_once() {
        use escapement_tickwave_format::model::{Analog, Channel, ChannelData, Ratio, Samples};
        let dir = tempfile::tempdir().unwrap();
        let mut x = 0x2545_f491_4f6c_dd1du64;
        // Blocks of 1,024 samples in and out: each output block one slice, so the one the last
        // input block's promise closes is still to compress when the last feed ends.
        let n = 200 * 1024u64;
        let samples: Vec<f32> = (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x % 4096) as f32
            })
            .collect();
        let tb = escapement_tickwave_format::model::Ratio::integer(1_000_000).unwrap();
        let bytes = escapement_tickwave_format::encode::encode(
            Recording {
                timebase: tb,
                length: n as i64,
                channels: vec![Channel {
                    name: "A".into(),
                    source_name: "a".into(),
                    source: 0,
                    data: ChannelData::Analog(Analog {
                        unit: "V".into(),
                        first: 0,
                        period: Ratio::ONE,
                        count: n,
                        breaks: Vec::new(),
                        significant: None,
                        samples: Samples::F32(Box::new(samples.into_iter())),
                        lost_before: 0,
                        lost_after: 0,
                        phase: None,
                    }),
                    shaping: Default::default(),
                }],
                derived: Vec::new(),
                sources: vec![escapement_tickwave_format::model::Source::new(
                    SourceFormat::Other("probe".into()),
                    tb,
                )],
            },
            &{
                let mut o = escapement_tickwave_format::encode::Options::default();
                o.level = 1;
                o.block_bytes = 4 << 10;
                o
            },
        )
        .unwrap();
        let input = dir.path().join("in.tickwave");
        fs::write(&input, &bytes).unwrap();
        let options = WriteOptions::default()
            .with_level(1)
            .with_block_bytes(4 << 10);
        // The case: recut_file's loop, as its reads come, leaves bytes waiting.
        let mut r = Recutter::new(options.clone());
        for chunk in bytes.chunks(1 << 20) {
            r.feed(chunk).unwrap();
            let n = r.output().len();
            r.consume(n);
        }
        assert!(
            !r.output().is_empty(),
            "nothing waits after the last consume"
        );
        let output = dir.path().join("out.tickwave");
        recut_file(&input, &output, options).unwrap();
        let (_, _, head) = read_footer(&output).unwrap();
        let (_, _, was) = read_footer(&input).unwrap();
        assert_eq!(head.header.content_id, was.header.content_id);
    }
}
