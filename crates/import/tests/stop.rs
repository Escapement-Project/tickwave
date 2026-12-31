//! Stopping a conversion or a merge. A progress that gives a stop flag stops each pass at its next
//! run of 65,536 items once the flag is set, and the conversion returns `Stopped`. A merge stops
//! before the next block it decodes, or with its encoding's next run or copied block, and
//! returns its own `Stopped`. Each channel here holds three runs and more, so a pass that runs to
//! its end reports three runs where a stopped one reports one.

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Digital, Ratio, Recording, Samples, Shaping, Source, SourceFormat,
};
use escapement_tickwave_import::convert::{self, Pass, Progress, Settings, Step};
use escapement_tickwave_import::derive::{Derive, Rule};
use escapement_tickwave_import::input::Input;
use escapement_tickwave_import::merge;
use escapement_tickwave_import::merge::worked::{Change, worked};
use escapement_tickwave_import::saleae::{self, SampleRate};

/// The items a pass reports at a time.
const RUN: u64 = 1 << 16;
/// The items of each channel: three runs, and some.
const ITEMS: u64 = 3 * RUN + 1_000;

/// Each pass started, with the items it reported; and the stop flag, set as pass `at` starts.
struct Stopping {
    at: Option<&'static str>,
    flag: Arc<AtomicBool>,
    taken: Arc<Mutex<Vec<(&'static str, u64)>>>,
}

impl Stopping {
    fn at(at: Option<&'static str>) -> Self {
        Self {
            at,
            flag: Arc::new(AtomicBool::new(false)),
            taken: Arc::default(),
        }
    }

    /// The items pass `name` reported, where it started.
    fn taken(&self, name: &str) -> Option<u64> {
        let taken = self.taken.lock().unwrap();
        taken.iter().find(|(n, _)| *n == name).map(|&(_, n)| n)
    }
}

impl Progress for Stopping {
    fn start(&self, pass: Pass<'_>, _: u64) -> Step {
        let name = match pass {
            Pass::Check => "check",
            Pass::Codes(_) => "codes",
            Pass::Encode => "encode",
            Pass::Bundle => "bundle",
            Pass::Verify => "verify",
        };
        if self.at == Some(name) {
            self.flag.store(true, Ordering::Relaxed);
        }
        let place = {
            let mut taken = self.taken.lock().unwrap();
            taken.push((name, 0));
            taken.len() - 1
        };
        let taken = Arc::clone(&self.taken);
        Arc::new(move |n| taken.lock().unwrap()[place].1 += n)
    }

    fn stop(&self) -> Option<Arc<AtomicBool>> {
        Some(Arc::clone(&self.flag))
    }
}

/// A capture at 1 GS/s: CLK rising or falling every 10 ticks from tick 10, `ITEMS` edges, and V,
/// `ITEMS` samples 10 ticks apart, sample i holding i / 4, so its values have exact codes. Each
/// edge `CLK` gives is counted in `pulled`.
fn capture(pulled: Arc<AtomicU64>) -> Recording {
    let length = 10 * (ITEMS as i64 + 2);
    let edges = (1..=ITEMS as i64).map(|i| 10 * i).inspect(move |_| {
        pulled.fetch_add(1, Ordering::Relaxed);
    });
    Recording {
        timebase: Ratio::integer(1_000_000_000).unwrap(),
        length,
        channels: vec![
            Channel {
                name: "CLK".into(),
                source_name: "clk".into(),
                source: 0,
                data: ChannelData::Digital(Digital {
                    initial: false,
                    end: length,
                    count: ITEMS,
                    edges: Box::new(edges),
                    gaps: Vec::new(),
                }),
                shaping: Shaping::default(),
            },
            Channel {
                name: "V".into(),
                source_name: "v".into(),
                source: 0,
                data: ChannelData::Analog(Analog {
                    significant: None,
                    unit: "V".into(),
                    first: 0,
                    period: Ratio::integer(10).unwrap(),
                    count: ITEMS,
                    breaks: Vec::new(),
                    samples: Samples::F32(Box::new((0..ITEMS).map(|i| (i % 64) as f32 / 4.0))),
                    lost_before: 0,
                    lost_after: 0,
                    phase: None,
                }),
                shaping: Shaping::default(),
            },
        ],
        derived: Vec::new(),
        sources: vec![Source::new(
            SourceFormat::Other("test".into()),
            Ratio::integer(1_000_000_000).unwrap(),
        )],
    }
}

struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

fn settings() -> Settings {
    Settings {
        level: 1,
        ..Settings::default()
    }
}

/// A version 0 Saleae digital file, as Logic 8 writes it: low at first, an edge every 10 ns from
/// 10 ns, `edges` of them. Version 0 records no rate, so a conversion without one infers it.
fn v0_digital(edges: u64) -> Vec<u8> {
    let mut b = b"<SALEAE>".to_vec();
    b.extend(0i32.to_le_bytes());
    b.extend(0i32.to_le_bytes());
    b.extend(0u32.to_le_bytes());
    b.extend(0f64.to_le_bytes());
    b.extend((10e-9 * (edges + 2) as f64).to_le_bytes());
    b.extend(edges.to_le_bytes());
    for i in 1..=edges {
        b.extend((10e-9 * i as f64).to_le_bytes());
    }
    b
}

/// A stop as the check of a Saleae export's edges starts ends it at its next run of edges, both
/// where the rate is given, and the edges are only checked, and where it is inferred from them.
/// An export of fewer edges than a run is checked whole, and the check still says it stopped.
#[test]
fn a_stop_ends_the_check_of_a_saleae_exports_edges() {
    let given = Some(SampleRate::new(1_000_000_000).unwrap());
    for (edges, rate, taken) in [(ITEMS, given, RUN), (ITEMS, None, RUN), (1_000, given, 0)] {
        let file: Arc<dyn Input> = Arc::new(v0_digital(edges));
        let files = vec![(PathBuf::from("digital_0.bin"), file)];
        let channels = [("digital_0".to_owned(), "CLK".to_owned())];
        let headers = saleae::Headers::read(files, &channels, rate).unwrap();
        let progress = Stopping::at(Some("check"));
        let checked = convert::check_saleae(headers, &progress);
        assert!(
            matches!(checked, Err(convert::Error::Stopped)),
            "{edges} edges, rate {rate:?}: {:?}",
            checked.map(|_| ())
        );
        // The first run's report sees the flag: one run of the three.
        let said = progress.taken("check");
        assert_eq!(said, Some(taken), "{edges} edges, rate {rate:?}");
    }
}

/// A stop as the look for an analog channel's codes starts ends that pass at its next run of
/// samples, and nothing is encoded.
#[test]
fn a_stop_ends_the_look_for_codes_and_encodes_nothing() {
    let progress = Stopping::at(Some("codes"));
    let open = || Ok(capture(Arc::default()));
    let mut out = Cursor::new(Vec::new());
    let converted = convert::convert(&open, &settings(), &progress, &mut out);
    assert!(matches!(converted, Err(convert::Error::Stopped)));
    assert_eq!(progress.taken("codes"), Some(RUN));
    assert_eq!(progress.taken("encode"), None);
}

/// A stop as the encoding starts ends each channel at its next run of items. A conversion after
/// it, whose progress gives no flag, converts the whole capture.
#[test]
fn a_stop_ends_the_encoding_and_a_conversion_after_it_is_whole() {
    let progress = Stopping::at(Some("encode"));
    let open = || Ok(capture(Arc::default()));
    let mut out = Cursor::new(Vec::new());
    let converted = convert::convert(&open, &settings(), &progress, &mut out);
    assert!(matches!(converted, Err(convert::Error::Stopped)));
    // A run from each of the two channels: of their six.
    let taken = progress.taken("encode").unwrap();
    assert!(taken <= 2 * RUN, "{taken} items encoded");

    let mut out = Cursor::new(Vec::new());
    let converted = convert::convert(&open, &settings(), &Quiet, &mut out).unwrap();
    let counts: Vec<u64> = (converted.header.channels.iter())
        .map(|c| match &c.data {
            escapement_tickwave_format::header::ChannelKind::Digital { edges, .. } => *edges,
            escapement_tickwave_format::header::ChannelKind::Analog { count, .. } => *count,
            _ => 0,
        })
        .collect();
    assert_eq!(counts, [ITEMS, ITEMS]);
}

/// A stop while a cut channel's edges are counted, before any pass, ends the count at its next
/// run of edges, and no pass starts after it.
#[test]
fn a_stop_ends_the_count_of_a_cut_channels_edges() {
    let progress = Stopping::at(None);
    let flag = Arc::clone(&progress.flag);
    let opened = AtomicUsize::new(0);
    let pulled = Arc::new(AtomicU64::new(0));
    let open = || {
        // The first opening plans the cut; the second is the count's.
        if opened.fetch_add(1, Ordering::Relaxed) == 1 {
            flag.store(true, Ordering::Relaxed);
        }
        Ok(capture(Arc::clone(&pulled)))
    };
    let cut = Settings {
        keeps: vec![("CLK".into(), Some("100".into()), None)],
        ..settings()
    };
    let mut out = Cursor::new(Vec::new());
    let converted = convert::convert(&open, &cut, &progress, &mut out);
    assert!(matches!(converted, Err(convert::Error::Stopped)));
    assert_eq!(opened.load(Ordering::Relaxed), 2);
    let started: Vec<&str> = progress.taken.lock().unwrap().iter().map(|t| t.0).collect();
    assert!(
        started.is_empty(),
        "passes started after the count: {started:?}"
    );
    assert_eq!(pulled.load(Ordering::Relaxed), RUN);
}

/// A recording in memory that counts the bytes read of it.
struct Metered {
    bytes: Arc<[u8]>,
    read: Arc<AtomicU64>,
}

impl Input for Metered {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) {
        self.read.fetch_add(buf.len() as u64, Ordering::Relaxed);
        let at = offset as usize;
        buf.copy_from_slice(&self.bytes[at..at + buf.len()]);
    }
}

/// `capture`, converted.
fn recording() -> Arc<[u8]> {
    let mut out = Cursor::new(Vec::new());
    convert::convert(
        &|| Ok(capture(Arc::default())),
        &settings(),
        &Quiet,
        &mut out,
    )
    .unwrap();
    out.into_inner().into()
}

/// Two copies of `bytes`, a merge's inputs, each read counted in `read`.
fn inputs(bytes: &Arc<[u8]>, read: &Arc<AtomicU64>) -> Result<Vec<merge::Input>, merge::Error> {
    (["a", "b"].into_iter())
        .map(|stem| {
            let input = Metered {
                bytes: Arc::clone(bytes),
                read: Arc::clone(read),
            };
            merge::Input::read(Arc::new(input), stem)
        })
        .collect()
}

fn merge_settings() -> merge::Settings {
    merge::Settings {
        level: 1,
        ..merge::Settings::default()
    }
}

/// The passes `progress` saw start, by name.
fn started(progress: &Stopping) -> Vec<&'static str> {
    progress.taken.lock().unwrap().iter().map(|t| t.0).collect()
}

/// A stop before the merge's first pass ends it before it decodes a channel: no block is read
/// after the inputs open, no pass starts, and nothing is written.
#[test]
fn a_stop_before_a_merges_passes_ends_it_before_it_decodes() {
    let bytes = recording();
    let read = Arc::new(AtomicU64::new(0));
    let opened = AtomicU64::new(0);
    let progress = Stopping::at(None);
    let open = || {
        let got = inputs(&bytes, &read);
        opened.store(read.load(Ordering::Relaxed), Ordering::Relaxed);
        progress.flag.store(true, Ordering::Relaxed);
        got
    };
    let mut out = Cursor::new(Vec::new());
    let merged = merge::merge(&open, &merge_settings(), &progress, &mut out);
    assert!(
        matches!(merged, Err(merge::Error::Stopped)),
        "{:?}",
        merged.map(|_| ())
    );
    let after = read.load(Ordering::Relaxed) - opened.load(Ordering::Relaxed);
    assert_eq!(after, 0, "bytes read after the inputs opened");
    assert!(started(&progress).is_empty(), "{:?}", started(&progress));
    assert!(
        out.get_ref().is_empty(),
        "{} bytes written",
        out.get_ref().len()
    );
}

/// A stop as the merge opens its inputs again to count a cut channel's edges ends it before the
/// count decodes a block, and no pass starts.
#[test]
fn a_stop_ends_a_merge_before_it_counts_a_cut_channels_edges() {
    let bytes = recording();
    let read = Arc::new(AtomicU64::new(0));
    let opened = AtomicUsize::new(0);
    let counted_from = AtomicU64::new(0);
    let progress = Stopping::at(None);
    let open = || {
        let got = inputs(&bytes, &read);
        // The first opening plans the merge; the second is the count's.
        if opened.fetch_add(1, Ordering::Relaxed) == 1 {
            counted_from.store(read.load(Ordering::Relaxed), Ordering::Relaxed);
            progress.flag.store(true, Ordering::Relaxed);
        }
        got
    };
    let cut = merge::Settings {
        keeps: vec![("CLK".into(), Some("100".into()), None)],
        ..merge_settings()
    };
    let mut out = Cursor::new(Vec::new());
    let merged = merge::merge(&open, &cut, &progress, &mut out);
    assert!(
        matches!(merged, Err(merge::Error::Stopped)),
        "{:?}",
        merged.map(|_| ())
    );
    assert_eq!(opened.load(Ordering::Relaxed), 2);
    let after = read.load(Ordering::Relaxed) - counted_from.load(Ordering::Relaxed);
    assert_eq!(after, 0, "bytes read after the count's opening");
    assert!(started(&progress).is_empty(), "{:?}", started(&progress));
    assert!(
        out.get_ref().is_empty(),
        "{} bytes written",
        out.get_ref().len()
    );
}

/// A stop as a digital channel worked out from V is added to a finished recording ends the count of
/// its edges at V's next run of samples, so the rest of V isn't read.
#[test]
fn a_stop_ends_the_count_of_an_added_channels_edges() {
    // Samples with no pattern, enough of them for several blocks.
    let noisy = || {
        let mut r = capture(Arc::default());
        if let ChannelData::Analog(a) = &mut r.channels[1].data {
            let mut rng = fastrand::Rng::with_seed(1);
            (a.period, a.count) = (Ratio::ONE, 6 * ITEMS);
            a.samples = Samples::F32(Box::new((0..6 * ITEMS).map(move |_| rng.f32())));
        }
        Ok(r)
    };
    let mut out = Cursor::new(Vec::new());
    convert::convert(&noisy, &settings(), &Quiet, &mut out).unwrap();
    let bytes: Arc<[u8]> = out.into_inner().into();
    let read = Arc::new(AtomicU64::new(0));
    let rx = Derive {
        name: "RX".into(),
        rule: Rule::Levels {
            from: "V".into(),
            low: "0.2".into(),
            high: "0.8".into(),
        },
    };
    let change = Change {
        add: vec![rx],
        ..Change::default()
    };
    let progress = Stopping::at(None);
    progress.flag.store(true, Ordering::Relaxed);
    let input = inputs(&bytes, &read).unwrap().remove(0);
    read.store(0, Ordering::Relaxed);
    let mut out = Cursor::new(Vec::new());
    let made = worked(input, &change, "new.tickwave", &progress, &mut out);
    assert!(matches!(made, Err(merge::Error::Stopped)));
    let read = read.load(Ordering::Relaxed);
    assert!(read < bytes.len() as u64 / 2, "{read} of {}", bytes.len());
}

/// A stop as the merge's encoding starts ends each channel at its next run of items, and the merge
/// says it stopped rather than that the encoding failed.
#[test]
fn a_stop_ends_a_merges_encoding() {
    let bytes = recording();
    let read = Arc::new(AtomicU64::new(0));
    let open = || inputs(&bytes, &read);
    let progress = Stopping::at(Some("encode"));
    let mut out = Cursor::new(Vec::new());
    let merged = merge::merge(&open, &merge_settings(), &progress, &mut out);
    assert!(
        matches!(merged, Err(merge::Error::Stopped)),
        "{:?}",
        merged.map(|_| ())
    );
    // A run from each of the four channels: of their twelve.
    let taken = progress.taken("encode").unwrap();
    assert!(taken <= 4 * RUN, "{taken} items encoded");
}

/// A stop as the inputs' notes go in the merge ends it too.
#[test]
fn a_stop_ends_a_merges_bundling() {
    let bytes = recording();
    let open = || {
        let mut inputs = inputs(&bytes, &Arc::default())?;
        let hand = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{}\"\n\
             [[annotation]]\nid = \"a\"\nstart = 5\n",
            inputs[0].content_id()
        );
        inputs[0].beside = Some([("a.annotations.toml".into(), hand)].into());
        Ok(inputs)
    };
    for (at, stops) in [(None, false), (Some("bundle"), true)] {
        let progress = Stopping::at(at);
        let mut out = Cursor::new(Vec::new());
        let merged = merge::merge(&open, &merge_settings(), &progress, &mut out);
        assert!(progress.taken("bundle").is_some());
        assert_eq!(matches!(merged, Err(merge::Error::Stopped)), stops);
    }
}

/// Sets the stop flag once the encoding pass has heard of an item, keeping how many bytes of the
/// inputs had been read then.
struct StopAtFirstBlock {
    flag: Arc<AtomicBool>,
    read: Arc<AtomicU64>,
    read_at_stop: Arc<AtomicU64>,
    encoded: Arc<AtomicU64>,
}

impl Progress for StopAtFirstBlock {
    fn start(&self, pass: Pass<'_>, _: u64) -> Step {
        if !matches!(pass, Pass::Encode) {
            return Arc::new(|_| {});
        }
        let (flag, read, at) = (
            Arc::clone(&self.flag),
            Arc::clone(&self.read),
            Arc::clone(&self.read_at_stop),
        );
        let encoded = Arc::clone(&self.encoded);
        Arc::new(move |n| {
            encoded.fetch_add(n, Ordering::Relaxed);
            if !flag.swap(true, Ordering::Relaxed) {
                at.store(read.load(Ordering::Relaxed), Ordering::Relaxed);
            }
        })
    }

    fn stop(&self) -> Option<Arc<AtomicBool>> {
        Some(Arc::clone(&self.flag))
    }
}

/// A merge that copies its inputs' blocks stops between them: once the stop is set, no block is
/// read, and the merge says it stopped.
#[test]
fn a_stop_ends_a_copying_merge_between_its_blocks() {
    let mut out = Cursor::new(Vec::new());
    let small = Settings {
        block_kib: 16,
        ..settings()
    };
    convert::convert(&|| Ok(capture(Arc::default())), &small, &Quiet, &mut out).unwrap();
    let bytes: Arc<[u8]> = out.into_inner().into();
    let read = Arc::new(AtomicU64::new(0));
    let progress = StopAtFirstBlock {
        flag: Arc::default(),
        read: Arc::clone(&read),
        read_at_stop: Arc::default(),
        encoded: Arc::default(),
    };
    let open = || inputs(&bytes, &read);
    let mut out = Cursor::new(Vec::new());
    let merged = merge::merge(&open, &merge_settings(), &progress, &mut out);
    assert!(
        matches!(merged, Err(merge::Error::Stopped)),
        "{:?}",
        merged.map(|_| ())
    );
    let after = read.load(Ordering::Relaxed) - progress.read_at_stop.load(Ordering::Relaxed);
    assert_eq!(after, 0, "bytes read after the stop");
    // The one block it copied, of each input's two channels' blocks of 16 KiB.
    let encoded = progress.encoded.load(Ordering::Relaxed);
    assert!(encoded > 0 && encoded < ITEMS, "{encoded} items encoded");
}

/// A recording in memory that sets `flag` at its first read once `armed`, and counts the reads
/// from then.
struct Tripping {
    bytes: Arc<[u8]>,
    armed: Arc<AtomicBool>,
    flag: Arc<AtomicBool>,
    reads: Arc<AtomicUsize>,
}

impl Input for Tripping {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) {
        if self.armed.load(Ordering::Relaxed) {
            self.reads.fetch_add(1, Ordering::Relaxed);
            self.flag.store(true, Ordering::Relaxed);
        }
        let at = offset as usize;
        buf.copy_from_slice(&self.bytes[at..at + buf.len()]);
    }
}

/// A stop set as the merge's decode check reads a channel's first block ends the merge before
/// that channel's next block: the check of a channel of many blocks doesn't run whole once begun.
#[test]
fn a_stop_ends_a_merges_check_between_a_channels_blocks() {
    let mut out = Cursor::new(Vec::new());
    let small = Settings {
        block_kib: 1,
        ..settings()
    };
    convert::convert(&|| Ok(capture(Arc::default())), &small, &Quiet, &mut out).unwrap();
    let bytes: Arc<[u8]> = out.into_inner().into();
    let index = escapement_tickwave_format::decode::Index::of_file(&bytes).unwrap();
    assert!(
        index.blocks[0].len() > 2,
        "{} blocks",
        index.blocks[0].len()
    );
    let progress = Stopping::at(None);
    let (armed, reads) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicUsize::new(0)),
    );
    let open = || {
        let got = (["a", "b"].into_iter())
            .map(|stem| {
                let input = Tripping {
                    bytes: Arc::clone(&bytes),
                    armed: Arc::clone(&armed),
                    flag: Arc::clone(&progress.flag),
                    reads: Arc::clone(&reads),
                };
                merge::Input::read(Arc::new(input), stem)
            })
            .collect();
        armed.store(true, Ordering::Relaxed);
        got
    };
    let mut out = Cursor::new(Vec::new());
    let merged = merge::merge(&open, &merge_settings(), &progress, &mut out);
    assert!(
        matches!(merged, Err(merge::Error::Stopped)),
        "{:?}",
        merged.map(|_| ())
    );
    assert_eq!(
        reads.load(Ordering::Relaxed),
        1,
        "blocks read once the inputs opened"
    );
}
