//! Stopping a conversion. A progress that gives a stop flag stops each pass at its next run of
//! 65,536 items once the flag is set, and the conversion returns `Stopped`. Each channel here holds
//! three runs and more, so a pass that runs to its end reports three runs where a stopped one
//! reports one.

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Digital, Ratio, Recording, Samples, Shaping, Source, SourceFormat,
};
use escapement_tickwave_import::convert::{self, Pass, Progress, Settings, Step};
use escapement_tickwave_import::input::Input;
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

    struct Quiet;
    impl Progress for Quiet {
        fn start(&self, _: Pass<'_>, _: u64) -> Step {
            Arc::new(|_| {})
        }
    }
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
