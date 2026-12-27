use std::fs::OpenOptions;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_egui::view::{Cache, Query, Recording};
use escapement_tickwave_format::header::*;
use escapement_tickwave_format::model::{Gap, Ratio};
use escapement_tickwave_format::recut::Recutter;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

use super::*;
use crate::testing::{HANGS, Recorder};

/// What of a growing file is written.
struct Growing(Mutex<Vec<u8>>);

impl Bytes for Growing {
    fn size(&self) -> io::Result<u64> {
        Ok(self.0.lock().unwrap().len() as u64)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let file = self.0.lock().unwrap();
        let there = file.get(offset as usize..).and_then(|b| b.get(..buf.len()));
        buf.copy_from_slice(there.ok_or(io::ErrorKind::UnexpectedEof)?);
        Ok(())
    }
}

fn growing() -> Arc<Growing> {
    Arc::new(Growing(Mutex::new(vec![])))
}

/// D0 and D1's edges and gaps, V's and X's samples and runs, and annotations, as `r` has them.
struct Session {
    writer: Writer,
    /// Each channel's end.
    at: [i64; 4],
    /// Where V's and X's run under way began, and its samples.
    run: [(i64, i64); 2],
}

impl Session {
    fn new(r: &mut fastrand::Rng) -> Self {
        let timebase = Ratio::integer(96_000_000).unwrap();
        let digital =
            |name: &str, high| DeclaredChannel::new(name.into(), DeclaredKind::digital(high));
        let analog = |name: &str, num, den| {
            let coding = AnalogCoding::Int(IntCoding::new(16, false).with_scale(Exact::new(1, 9)));
            let every = Ratio::new(num, den).unwrap();
            DeclaredChannel::new(name.into(), DeclaredKind::analog("V".into(), every, coding))
        };
        let channels = vec![
            digital("D0", false),
            digital("D1", true),
            analog("V", 10, 1),
            analog("X", 7, 3),
        ];
        let source = SourceHeader::new(SourceFormat::Other("made".into()), timebase);
        let declared =
            Declaration::new(timebase, channels, vec![source]).with_overview_shift(r.u8(0..6));
        let block = *r.choice(&[1, 24, 200, 4000, 1 << 20]).unwrap();
        let options = WriteOptions::default()
            .with_level(1)
            .with_block_bytes(block);
        let mut writer = Writer::new(declared, options).unwrap();
        writer.run(2, 0, 0).unwrap();
        writer.run(3, 0, 0).unwrap();
        Self {
            writer,
            at: [0; 4],
            run: [(0, 0); 2],
        }
    }

    /// Writes everything as known to a tick past it all, where V's and X's next runs begin.
    fn flush_all(&mut self) {
        let known = self.at.iter().max().unwrap() + 100;
        self.writer.flush(known).unwrap();
        self.at = [known; 4];
    }

    fn begin_runs(&mut self) {
        for a in [2, 3] {
            self.writer.run(a, self.at[a], 0).unwrap();
            self.run[a - 2] = (self.at[a], 0);
        }
    }

    /// One thing a recorder does.
    fn step(&mut self, r: &mut fastrand::Rng, id: usize) {
        let (w, at) = (&mut self.writer, &mut self.at);
        let (d, a) = (r.usize(0..2), r.usize(2..4));
        match r.u32(0..100) {
            0..45 => {
                for _ in 0..r.usize(1..12) {
                    let tick = at[d] + r.i64(0..30);
                    if w.edge(d, tick).is_ok() {
                        at[d] = tick;
                    }
                }
            }
            45..57 => {
                let from = at[d] + r.i64(1..40);
                let to = from + r.i64(1..90);
                let level = r.bool();
                if w.gap(d, Gap { from, to, level }).is_ok() {
                    at[d] = to;
                }
            }
            57..77 => {
                let n = r.i64(1..90);
                for _ in 0..n {
                    w.sample(a, r.u64(0..60_000)).unwrap();
                }
                let (from, samples) = &mut self.run[a - 2];
                *samples += n;
                at[a] = *from + [10 * *samples, 7 * *samples / 3][a - 2];
            }
            77..85 => {
                let tick = at[a] + r.i64(30..90);
                if w.run(a, tick, r.u64(0..2)).is_ok() {
                    at[a] = tick;
                    self.run[a - 2] = (tick, 0);
                }
            }
            85..90 => {
                let line = serde_json::json!({"id": format!("m/{id}"), "start": r.i64(0..5000)});
                let serde_json::Value::Object(line) = line else {
                    unreachable!()
                };
                w.annotation(["a", "b"][r.usize(0..2)], line).unwrap();
            }
            90..95 => drop(w.promise(at.iter().min().unwrap() - r.i64(0..20))),
            _ => drop(w.flush(at.iter().min().unwrap() - r.i64(0..60))),
        }
    }
}

/// The recording `want` and `got` read alike, over all of it and part of it.
fn alike(got: &Recording, want: &Recording, at: &str) {
    let cancel = AtomicBool::new(false);
    let length = want.length();
    for c in 0..4 {
        assert_eq!(got.gaps(c), want.gaps(c), "{at}, channel {c}");
        assert_eq!(got.lost(c), want.lost(c), "{at}, channel {c}");
    }
    let all = |r: &Recording| r.markers(i64::MIN..i64::MAX, None, usize::MAX);
    assert_eq!(all(got), all(want), "{at}");
    for window in [0..length.max(1), length / 3..length.max(1)] {
        let mut query = Query::new(window, 64);
        query.channels = (0..4).collect();
        let want = want.query(&query, &cancel).unwrap();
        let mut got = got.query(&query, &cancel).unwrap();
        got.revision = want.revision;
        assert_eq!(got, want, "{at}");
    }
}

/// Whatever a recorder does, in whatever pieces its file is read, the copy holds what the recording
/// holds: it finishes with the same content id, and before that it reads as the recorder's own.
#[test]
fn a_copy_has_what_the_recording_has() {
    let mut compared = 0;
    for seed in 0..150 {
        let mut r = fastrand::Rng::with_seed(seed);
        let mut session = Session::new(&mut r);
        let (file, copied) = (growing(), growing());
        let mut copier = Copier::default();
        let mut live: Option<Recording> = None;
        let mut read = 0;
        for id in 0..r.usize(20..400) {
            session.step(&mut r, id);
            // Now and then all of it is written and read, more often a part.
            let all = r.u32(0..30) == 0;
            if all {
                session.flush_all();
                while session.writer.pending() {
                    file.0.lock().unwrap().extend(session.writer.take_output());
                }
            }
            let own = session.writer.snapshot();
            file.0.lock().unwrap().extend(session.writer.take_output());
            let there = file.0.lock().unwrap().len();
            while read < there && (all || r.bool()) {
                let n = r.usize(1..4000).min(there - read);
                let piece = file.0.lock().unwrap()[read..read + n].to_vec();
                (copier.feed(&piece, &*file)).unwrap_or_else(|e| panic!("session {seed}: {e}"));
                read += n;
            }
            copier.write(&mut *copied.0.lock().unwrap()).unwrap();
            let Some(snapshot) = copier.snapshot() else {
                continue;
            };
            let cache = || Cache::new(1 << 20);
            match &mut live {
                Some(live) => live.update(snapshot).unwrap(),
                None => {
                    live = Some(Recording::live(snapshot, copied.clone(), cache()).unwrap());
                }
            }
            if all {
                let own = Recording::live(own, file.clone(), cache()).unwrap();
                alike(
                    live.as_ref().unwrap(),
                    &own,
                    &format!("session {seed}, step {id}"),
                );
                session.begin_runs();
                compared += 1;
            }
        }
        let length = session.at.iter().max().unwrap() + 200;
        let ends = [length - 4; 2];
        let own = (session.writer).finish(length, &ends, Finish::default());
        let own = own.unwrap();
        file.0.lock().unwrap().extend(&own.tail);
        let rest = file.0.lock().unwrap()[read..].to_vec();
        copier.feed(&rest, &*file).unwrap();
        assert!(copier.finished(), "session {seed}");
        let copy = copier
            .into_writer()
            .finish(length, &ends, Finish::default());
        let ids = [own.header.content_id, copy.unwrap().header.content_id];
        assert_eq!(ids[0], ids[1], "session {seed}");
    }
    assert!(compared > 300, "{compared}");
}

/// Follows the recording at `recorder`'s path, its copy beside it.
fn follow(path: &Path) -> (Following, Recording) {
    let ctx = Context::default();
    match Following::start(&ctx, path, path.parent().unwrap()).unwrap() {
        Started::Following(following, first) => {
            let copy = Arc::new(File::open(following.copy().path()).unwrap());
            let live = Recording::live(*first, copy, Cache::new(1 << 20)).unwrap();
            (following, live)
        }
        Started::Finished => panic!("finished"),
        Started::Nothing => panic!("nothing to follow"),
    }
}

/// Takes what comes until `done`, and gives the last.
#[track_caller]
fn until(at: &mut (Following, Recording), done: impl Fn(&News) -> bool) -> News {
    let start = Instant::now();
    loop {
        let news = at.0.take();
        if let Some(snapshot) = news.snapshot.clone() {
            at.1.update(snapshot).unwrap();
        }
        if done(&news) {
            return news;
        }
        assert!(start.elapsed() < HANGS, "it stands {:?}", news.stands);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn edges(recording: &Recording) -> usize {
    let cancel = AtomicBool::new(false);
    let (_, edges) = recording.edges(0, 0, recording.length(), &cancel).unwrap();
    edges.len()
}

#[test]
fn a_recording_is_followed_until_it_is_finished() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::new(dir.path().join("run.tickwave"));
    recorder.write(500);
    let mut at = follow(&recorder.path);
    until(&mut at, |n| n.length == 500_000);
    assert_eq!(edges(&at.1), 500);

    recorder.mark("sync", 7_000);
    recorder.write(300);
    let news = until(&mut at, |n| n.length == 800_000);
    assert_eq!((edges(&at.1), news.annotations), (800, 1));
    assert_eq!(news.stands, Stands::Growing);

    // Nothing comes: it's said, until something does.
    until(&mut at, |n| n.stands == Stands::Quiet);
    recorder.write(100);
    until(&mut at, |n| {
        n.stands == Stands::Growing && n.length == 900_000
    });

    recorder.finish();
    until(&mut at, |n| n.stands == Stands::Finished);
    let copy = at.0.copy().path().to_owned();
    assert!(copy.exists());
    drop(at);
    let start = Instant::now();
    while copy.exists() {
        assert!(start.elapsed() < HANGS, "the copy stays");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A recording cut off in the middle of a record waits for the rest of it, however few bytes come
/// at a time.
#[test]
fn a_record_written_in_pieces_waits_for_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::new(dir.path().join("whole.tickwave"));
    recorder.write(20_000);
    let whole = std::fs::read(&recorder.path).unwrap();
    let path = dir.path().join("pieces.tickwave");
    let mut file = File::create(&path).unwrap();
    let (head, rest) = whole.split_at(whole.len() - 3);
    file.write_all(head).unwrap();
    let mut at = follow(&path);
    until(&mut at, |n| n.read == head.len() as u64);
    assert_eq!(at.0.take().stands, Stands::Growing);
    let short = edges(&at.1);
    for (k, byte) in (1..).zip(rest) {
        file.write_all(&[*byte]).unwrap();
        until(&mut at, |n| n.read == head.len() as u64 + k);
    }
    until(&mut at, |n| n.length == 20_000_000);
    assert!(short <= edges(&at.1));
    assert_eq!(edges(&at.1), 20_000);
}

#[track_caller]
fn stopped(at: &mut (Following, Recording)) -> (String, bool) {
    match until(at, |n| matches!(n.stands, Stands::Stopped { .. })).stands {
        Stands::Stopped { why, damaged } => (why, damaged),
        _ => unreachable!(),
    }
}

/// A file that's cut short, damaged, replaced or gone is said, and what was read stays.
#[test]
fn a_file_that_cant_be_followed_any_more_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let started = |name: &str| {
        let mut recorder = Recorder::new(dir.path().join(name));
        recorder.write(500);
        let mut at = follow(&recorder.path);
        until(&mut at, |n| n.length == 500_000);
        (recorder, at)
    };
    let append = |recorder: &Recorder| {
        OpenOptions::new()
            .append(true)
            .open(&recorder.path)
            .unwrap()
    };

    let (cut, mut at) = started("cut.tickwave");
    append(&cut).set_len(100).unwrap();
    let why = "Stopped: it was cut short.";
    assert_eq!(stopped(&mut at), (why.into(), false));
    assert_eq!(edges(&at.1), 500);

    // Neither a record's kind nor its length: the reader says nothing of it.
    let (bad, mut at) = started("bad.tickwave");
    let len = std::fs::metadata(&bad.path).unwrap().len();
    append(&bad).write_all(&[0xff; 64]).unwrap();
    let why = format!("Stopped: it's damaged from byte {len}.");
    assert_eq!(stopped(&mut at), (why, true));
    assert_eq!(edges(&at.1), 500);

    // A whole record whose checksum is another's.
    let (mut flipped, mut at) = started("flipped.tickwave");
    let len = std::fs::metadata(&flipped.path).unwrap().len();
    let other = dir.path().join("other.tickwave");
    std::fs::copy(&flipped.path, &other).unwrap();
    let own = std::mem::replace(&mut flipped.path, other.clone());
    flipped.write(500);
    let mut record = std::fs::read(&own).unwrap().split_off(len as usize);
    // The recorder wrote it to `own`, which is followed: that one is sound.
    until(&mut at, |n| n.length == 1_000_000);
    let last = record.len() - 1;
    record[last] ^= 1;
    let mut at = follow(&other);
    until(&mut at, |n| n.length == 500_000);
    append(&flipped).write_all(&record).unwrap();
    let (why, damaged) = stopped(&mut at);
    assert!(why.contains("it's damaged from byte"), "{why}");
    assert!(damaged);

    // One whose checksum is right and whose contents aren't.
    let (odd, mut at) = started("odd.tickwave");
    let len = std::fs::metadata(&odd.path).unwrap().len();
    let mut record = Vec::new();
    let gap = Gap {
        from: 1,
        to: 2,
        level: false,
    };
    record::write(&mut record, Kind::Gap, &[&record::gap_bytes(99, gap)]);
    append(&odd).write_all(&record).unwrap();
    let why = format!("Stopped: it's damaged from byte {len}.");
    assert_eq!(stopped(&mut at), (why, true));

    // What comes in one go with the damage, before it, shows.
    let mut twin = Recorder::new(dir.path().join("twin.tickwave"));
    twin.write(500);
    let (late, mut at) = started("late.tickwave");
    let len = std::fs::metadata(&late.path).unwrap().len();
    twin.write(500);
    let mut more = std::fs::read(&twin.path).unwrap().split_off(len as usize);
    more.extend([0; 64]);
    append(&late).write_all(&more).unwrap();
    let (why, damaged) = stopped(&mut at);
    assert!(why.contains("it's damaged from byte") && damaged, "{why}");
    assert_eq!(edges(&at.1), 1_000);

    // Damaged before anybody looked, all of it read at once: what came before that shows.
    let mut torn = Recorder::new(dir.path().join("torn.tickwave"));
    torn.write(500);
    append(&torn).write_all(&[0; 64]).unwrap();
    let mut at = follow(&torn.path);
    let (why, damaged) = stopped(&mut at);
    assert!(why.contains("it's damaged from byte") && damaged, "{why}");
    assert_eq!(edges(&at.1), 500);

    let (gone, mut at) = started("gone.tickwave");
    std::fs::remove_file(&gone.path).unwrap();
    let why = "Stopped: it isn't there any more.";
    assert_eq!(stopped(&mut at), (why.into(), false));

    let (moved, mut at) = started("moved.tickwave");
    std::fs::rename(&cut.path, &moved.path).unwrap();
    let why = "Stopped: another file took its place.";
    assert_eq!(stopped(&mut at), (why.into(), false));
    assert_eq!(edges(&at.1), 500);

    // A finished one in its place is what its writer made of it.
    let (compacted, mut at) = started("compacted.tickwave");
    let mut done = Recorder::new(dir.path().join("done.tickwave"));
    done.write(600);
    std::fs::rename(done.finish(), &compacted.path).unwrap();
    until(&mut at, |n| n.stands == Stands::Finished);
}

/// A copy that `tickwave recut` writes holds its annotations in parts, and no record of them.
#[test]
fn the_annotations_of_a_recut_copy_being_written_are_copied() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::new(dir.path().join("whole.tickwave"));
    recorder.write(500);
    recorder.mark("sync", 7_000);
    recorder.mark("late", 9_000);
    let mut recut = Recutter::new(WriteOptions::default());
    recut
        .feed(&std::fs::read(recorder.finish()).unwrap())
        .unwrap();
    let mut whole = recut.take_output();
    whole.extend(recut.finish().unwrap().tail);
    // Up to the bundle, which comes last, before the footer.
    let mut at = PREAMBLE_LEN;
    while let Next::Record { kind, len, .. } = record::next(&whole[at..], usize::MAX)
        && kind != Kind::Bundle as u8
    {
        at += len;
    }
    let path = dir.path().join("recut.tickwave");
    std::fs::write(&path, &whole[..at]).unwrap();
    let mut at = follow(&path);
    until(&mut at, |n| n.annotations == 2);
    let marks = at.1.markers(0..i64::MAX, None, 9);
    let ids: Vec<&str> = marks
        .entries
        .iter()
        .map(|m| m.annotation.id.as_str())
        .collect();
    assert_eq!(ids, ["recorder/sync", "recorder/late"]);
}

#[test]
fn what_isnt_a_recordings_start_isnt_followed() {
    let dir = tempfile::tempdir().unwrap();
    let start = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        Following::start(&Context::default(), &path, dir.path()).unwrap()
    };
    let mut recorder = Recorder::new(dir.path().join("run.tickwave"));
    recorder.write(500);
    let part = std::fs::read(&recorder.path).unwrap();
    assert!(matches!(
        start("few.tickwave", &part[..20]),
        Started::Nothing
    ));
    assert!(matches!(
        start("text.tickwave", b"not a recording"),
        Started::Nothing
    ));
    let whole = std::fs::read(recorder.finish()).unwrap();
    assert!(matches!(start("whole.tickwave", &whole), Started::Finished));
}

/// The copy so far, finished: what a decoder reads of a recording that still grows.
#[test]
fn a_copy_reads_as_a_finished_recording_at_any_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::new(dir.path().join("run.tickwave"));
    recorder.write(500);
    let mut at = follow(&recorder.path);
    for k in 1..4 {
        until(&mut at, |n| n.length == k * 500_000);
        let bytes = at.0.copy().finished().unwrap();
        let read = Recording::open(bytes, Cache::new(1 << 20)).unwrap();
        assert_eq!(
            (read.length(), edges(&read)),
            (k * 500_000, 500 * k as usize)
        );
        recorder.write(500);
    }
}

/// What the notes are edited over has the recording's channels and its own annotations, and takes a
/// note anywhere.
#[test]
fn the_stand_in_has_the_channels_and_the_annotations() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = Recorder::new(dir.path().join("run.tickwave"));
    recorder.write(500);
    recorder.mark("sync", 7_000);
    recorder.mark("late", 9_000);
    let mut at = follow(&recorder.path);
    until(&mut at, |n| n.annotations == 2);
    let file = at.0.stand_in().unwrap();
    let size = file.as_file().metadata().unwrap().len();
    assert!(size < 100_000, "{size}");
    let bytes = Arc::new(File::open(file.path()).unwrap());
    let read = Recording::open(bytes, Cache::new(1 << 20)).unwrap();
    assert_eq!(read.channels(), at.1.channels());
    let marks = read.markers(0..i64::MAX, None, 9);
    let ids: Vec<&str> = marks
        .entries
        .iter()
        .map(|m| m.annotation.id.as_str())
        .collect();
    assert_eq!(ids, ["recorder/sync", "recorder/late"]);
    let id = read.content_id().unwrap();
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording = \"run.tickwave\"\nrecording_id = \"{id}\"\n\n\
         [[annotation]]\nid = \"far\"\nstart = 900000000000\n"
    );
    read.check_sidecar(&hand, &[]).unwrap();
}
