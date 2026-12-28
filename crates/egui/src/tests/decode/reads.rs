//! The reads a decode leaves to its host (`Running::read_apart`), over a recording whose decode
//! record it derives from: none is made but in `Read::read`, and what it decodes is what one that
//! makes its own does, from the same reads.

use super::super::record::{self, JTAG, SPACING, decoded, swd_blocks};
use super::*;
use crate::decode::Listing;
use escapement_tickwave_decode::{Id, Item, citation};
use escapement_tickwave_present::decoding::SpanFor;
use escapement_tickwave_present::decoding::{ReadOf, Search, SearchFor};
use escapement_tickwave_present::find::Query;
use escapement_tickwave_view::Bytes;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// A file that notes each read of it, and each made while its host makes none.
#[derive(Default)]
pub(super) struct Noted {
    bytes: Vec<u8>,
    reads: Mutex<Vec<(u64, usize)>>,
    /// Whether a read may come now; false in the decode's own calls where its host makes them.
    may: Mutex<bool>,
    stray: Mutex<usize>,
    /// The offsets whose reads fail.
    pub(super) fails: Mutex<Vec<Range<u64>>>,
    /// They panic instead.
    pub(super) panics: AtomicBool,
}

impl Bytes for Noted {
    fn size(&self) -> io::Result<u64> {
        Ok(self.bytes.len() as u64)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.reads.lock().unwrap().push((offset, buf.len()));
        *self.stray.lock().unwrap() += usize::from(!*self.may.lock().unwrap());
        if self.fails(offset) {
            assert!(!self.panics.load(Ordering::Relaxed), "a read that panics");
            return Err(io::Error::other("unreadable"));
        }
        self.bytes.read_at(offset, buf)
    }
}

impl Noted {
    pub(super) fn new(bytes: Vec<u8>) -> Arc<Self> {
        Arc::new(Self {
            bytes,
            may: Mutex::new(true),
            ..Self::default()
        })
    }

    pub(super) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    fn fails(&self, offset: u64) -> bool {
        self.fails
            .lock()
            .unwrap()
            .iter()
            .any(|f| f.contains(&offset))
    }

    /// Where a recording of these bytes that keeps nothing reads as it answers `window` of its
    /// first channel.
    pub(super) fn offsets(self: &Arc<Self>, window: Range<i64>) -> BTreeSet<u64> {
        let rec = Recording::open(self.clone(), Cache::new(0)).unwrap();
        self.reads.lock().unwrap().clear();
        let mut query = escapement_tickwave_view::Query::new(window, 256);
        query.channels = vec![0];
        rec.query(&query, &AtomicBool::new(false)).unwrap();
        let reads = std::mem::take(&mut *self.reads.lock().unwrap());
        reads.into_iter().map(|(offset, _)| offset).collect()
    }

    /// How many reads were made of what fails now.
    pub(super) fn failed(&self) -> usize {
        let reads = self.reads.lock().unwrap();
        reads
            .iter()
            .filter(|(offset, _)| self.fails(*offset))
            .count()
    }
}

/// 2,000 transfers in blocks of 200 bits, whose index takes pages, with the record of `SWD`, its
/// checkpoints close enough together to take several frames.
pub(super) fn paged() -> Vec<u8> {
    decoded(&swd_blocks(&swd_bits(2_000), 200).0, SWD, SPACING / 4)
}

/// `recipe` bound over `file`, nothing it reads kept.
fn bound(file: &Arc<Noted>, recipe: &str, options: &DecodeOptions) -> Running {
    let bytes = Arc::clone(file);
    let open = move || -> Result<Arc<Recording>, crate::BindFailure> {
        let bytes: Arc<dyn Bytes> = bytes.clone();
        Ok(Arc::new(Recording::open(bytes, Cache::new(0))?))
    };
    Running::bind(&open, &registry(), &Recipe::parse(recipe).unwrap(), options).unwrap()
}

/// Runs `r` until it needs no more, `asked` its window. With `apart`, each read is made as egui's
/// worker makes it.
fn run(r: &mut Running, asked: &Asked, file: &Noted, apart: bool) {
    if !apart {
        r.ask(asked).unwrap();
        while r.host.step().unwrap() | r.after_step() {}
        return;
    }
    for turn in 0.. {
        assert!(turn < 100_000, "it never ends");
        let taken = r.take_in(asked).unwrap();
        let drawn = r.after_step();
        if let Some(mut read) = r.next_read(|_| true) {
            *file.may.lock().unwrap() = true;
            read.read();
            *file.may.lock().unwrap() = false;
            assert!(r.take_read(read).unwrap_or_else(|e| panic!("{}", e.why)));
        } else if !drawn {
            assert!(taken, "its window waits for a read nothing makes");
            return;
        }
    }
}

/// Each item as it prints, which has no equality of its own.
type Items = BTreeMap<Id, String>;

/// What each lane holds of `window`, the List, a find and a citation.
fn holds(r: &Running, window: &Range<i64>, cited: &str) -> (Vec<Items>, Vec<Items>, usize, String) {
    let lanes = 0..r.lanes.len();
    let print = |items: &BTreeMap<Id, Item>| {
        items
            .iter()
            .map(|(id, i)| (*id, format!("{i:?}")))
            .collect()
    };
    let items = |k| print(r.source(k, window).items);
    let listed = |k| r.listed_store(k).map(|s| print(s.items()));
    (
        lanes.clone().map(items).collect(),
        lanes.filter_map(listed).collect(),
        r.search(SearchFor::Find).map_or(0, Search::count),
        format!("{:?}", r.citation_target(cited)),
    )
}

#[test]
fn a_decode_whose_host_makes_its_reads_makes_none_and_decodes_the_same_from_the_same() {
    let file = paged();
    let all = record::kept(&file, SWD);
    let swd = all.index("swd").unwrap();
    let transfers: Vec<_> = (all.store(swd).items().values())
        .filter(|i| i.id.kind == escapement_tickwave_decoders::swd::TRANSFER)
        .collect();
    let cited = citation("swd", &all.definition(swd).schema, &transfers[1_500].id);
    let span = |from: usize, to: usize| transfers[from].start..transfers[to].start;
    // Pieces of 300 items, so the find derives several.
    let options = DecodeOptions {
        list_at_most: 300,
        ..DecodeOptions::default()
    };
    let decode = |apart: bool| {
        let noted = Noted::new(file.clone());
        let mut r = bound(&noted, SWD, &options);
        let whole = 0..r.recording.length();
        if apart {
            r.read_apart();
            *noted.may.lock().unwrap() = false;
        }
        noted.reads.lock().unwrap().clear();
        let mut seen = vec![];
        let mut asked = Asked {
            window: span(1_000, 1_004),
            width: 1_400.0,
            per_second: 1e9,
        };
        run(&mut r, &asked, &noted, apart);
        r.list_span(SpanFor::List, 0, span(200, 230)).unwrap();
        r.request_citation(&cited).unwrap();
        run(&mut r, &asked, &noted, apart);
        assert_eq!(r.listed(), Some(Listing::Listed));
        let query = Query::parse("read").unwrap();
        r.find_matches(query, Some(0), whole.clone(), vec![]);
        asked.window = span(600, 604);
        run(&mut r, &asked, &noted, apart);
        assert!(r.search(SearchFor::Find).unwrap().over());
        seen.push(holds(&r, &asked.window, &cited));
        // A click that zooms in on a crowded column.
        asked.window = whole;
        run(&mut r, &asked, &noted, apart);
        let at = transfers[900].start;
        let narrow = match apart {
            false => r.window_apart(0, at, &asked),
            true => loop {
                if let Some(w) = r.apart_window(0, at, &asked) {
                    break w;
                }
                run(&mut r, &asked, &noted, apart);
            },
        };
        assert!(narrow.contains(&at) && narrow.end - narrow.start < asked.window.end / 4);
        asked.window = narrow;
        // The reader changes a setting: the chain decodes again, and the citation with it.
        let turnaround = vec![("turnaround".to_owned(), Setting::Int(2))];
        r.rebind(0, &turnaround).unwrap();
        run(&mut r, &asked, &noted, apart);
        seen.push(holds(&r, &asked.window, &cited));
        assert_eq!(*noted.stray.lock().unwrap(), 0);
        let mut reads = std::mem::take(&mut *noted.reads.lock().unwrap());
        reads.sort_unstable();
        (seen, reads)
    };
    let (seen, reads) = decode(false);
    let (again, made) = decode(true);
    assert!(seen[0].0.iter().all(|items| !items.is_empty()));
    assert!(seen[0].1[0].len() > 20 && seen[0].2 > 500);
    assert!(seen[0].3.contains("Some"), "{}", seen[0].3);
    assert_eq!(seen, again);
    assert_eq!(reads.len(), made.len());
    assert_eq!(reads, made);
}

/// A window that moves on before it's in, as one panned while reads are slow, has nothing read
/// again: the checkpoint read for one is there for those after it that derive from it.
#[test]
fn a_checkpoint_is_read_once_while_the_window_moves() {
    let file = paged();
    let all = record::kept(&file, SWD);
    let transfer = (all.store(all.index("swd").unwrap()).items().values())
        .filter(|i| i.id.kind == escapement_tickwave_decoders::swd::TRANSFER)
        .nth(1_000)
        .unwrap();
    let (at, long) = (transfer.start, transfer.end.unwrap() - transfer.start);
    let mut r = bound(&Noted::new(file), SWD, &DecodeOptions::default());
    r.read_apart();
    // Its first index pages and the checkpoint, then three windows' index pages, the last held.
    for (reads, moved) in [0, 0, 1, 2, 3, 3].into_iter().enumerate() {
        let asked = Asked {
            window: at + moved..at + moved + 4 * long,
            width: 1_400.0,
            per_second: 1e9,
        };
        let taken = r.take_in(&asked).unwrap();
        assert_eq!(taken, reads == 5, "after {reads} reads");
        if let Some(mut read) = r.next_read(|of| matches!(of, ReadOf::Own(_))) {
            read.read();
            assert!(r.take_read(read).unwrap_or_else(|e| panic!("{}", e.why)));
        }
    }
}

/// A cited item still open at the end of the window it's first derived over is derived over a
/// longer one, though its checkpoint has to be read for that again.
#[test]
fn a_cited_item_that_runs_on_past_its_window_is_found_by_the_hosts_reads() {
    let file = decoded(&record::fixture("identify-jtag.tickwave"), JTAG, 1 << 9);
    let mut r = bound(&Noted::new(file), JTAG, &DecodeOptions::default());
    r.read_apart();
    let cited = "jtag/ir-scan/468300504";
    r.request_citation(cited).unwrap();
    let mut checkpoints = 0;
    for _ in 0..1_000 {
        r.after_step();
        // A turn that may make no read, as while one that failed waits. What isn't used goes.
        assert!(r.next_read(|_| false).is_none());
        r.after_step();
        if let Some(mut read) = r.next_read(|_| true) {
            checkpoints += usize::from(matches!(read.of(), ReadOf::Own(_)));
            read.read();
            assert!(r.take_read(read).unwrap_or_else(|e| panic!("{}", e.why)));
        }
    }
    let (span, ..) = r.citation_target(cited).unwrap().expect("found");
    assert_eq!(span, 468_300_004..468_613_828);
    assert_eq!(checkpoints, 2, "one for each window");
}

/// `file` with `hand` as its bundled sidecar, beside the file of a generator named "checks".
fn bundling(file: &[u8], hand: &str) -> Vec<u8> {
    use escapement_tickwave_format::recut::Recutter;
    use escapement_tickwave_format::writer::{Bundle, WriteOptions};
    let id = record::open(file.to_vec()).content_id().unwrap();
    let checks = format!(
        "{{\"format\":\"tickwave-annotations/1.1\",\"source\":\"checks\",\"recording_id\":\"{id}\"}}\n"
    );
    let mut rc = Recutter::new(WriteOptions::default());
    rc.bundle(Bundle::Files(BTreeMap::from([
        ("rec.toml".to_owned(), hand.to_owned()),
        ("rec.checks.jsonl".to_owned(), checks),
    ])));
    rc.feed(file).unwrap();
    let mut out = rc.take_output();
    out.extend(rc.finish().unwrap().tail);
    out
}

/// A read that fails says nothing about the record or the sidecar, so a bind goes on without
/// neither: each read it makes, failing, fails it, as a read that may succeed later. Where they
/// are there and don't read, it goes on as before.
#[test]
fn a_bind_fails_for_each_read_that_fails() {
    let (swd, _) = swd_blocks(&swd_bits(200), 200);
    let id = record::open(swd.clone()).content_id().unwrap();
    let hand = format!(
        "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\ninclude = [\"rec.checks.jsonl\"]\n{SWD}\n\
         [[annotation]]\nid = \"first\"\nref = \"swd/transfer/1\"\nlabel = \"A\"\n"
    );
    let file = Noted::new(decoded(&bundling(&swd, &hand), SWD, SPACING));
    let bind = || {
        let bytes = Arc::clone(&file);
        let open = move || -> Result<Arc<Recording>, crate::BindFailure> {
            let bytes: Arc<dyn Bytes> = bytes.clone();
            Ok(Arc::new(Recording::open(bytes, Cache::new(0))?))
        };
        let recipe = Recipe::parse(SWD).unwrap();
        Running::bind(&open, &registry(), &recipe, &DecodeOptions::default())
    };
    let has = |r: &Running| {
        let record = matches!(r.record, crate::decode::Record::Read { .. });
        (record, r.cites.len(), r.generators().to_vec())
    };
    let whole = (true, 1, vec!["checks".to_owned()]);
    assert_eq!(has(&bind().unwrap()), whole);
    let reads = std::mem::take(&mut *file.reads.lock().unwrap());
    assert!(reads.len() > 2, "the footer, the record's head, the bundle");
    for (offset, len) in reads {
        file.fails.lock().unwrap().push(offset..offset + 1);
        let Err(why) = bind() else {
            panic!("the bind went on without {len} bytes from {offset}");
        };
        assert!(crate::decode::unread(&why), "{why}");
        file.fails.lock().unwrap().clear();
        assert_eq!(has(&bind().unwrap()), whole);
    }
}
