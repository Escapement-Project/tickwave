//! A recording that another program is still writing, followed: a thread looks at how long its file
//! is, and copies what comes into a file of the viewer's own, whose writer's snapshots a live view
//! reads. What is there is only read, whoever writes it.

mod copying;

use std::fs::File;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use eframe::egui::Context;
use escapement_tickwave_egui::view::Bytes;
use escapement_tickwave_format::decode::DecodeError;
use escapement_tickwave_format::header::{Declaration, DeclaredChannel, DeclaredKind};
use escapement_tickwave_format::record::{self, Kind, Next};
use escapement_tickwave_format::repair::{RepairError, Repairer};
use escapement_tickwave_format::snapshot::Snapshot;
use escapement_tickwave_format::writer::Finish;
use same_file::Handle;
use tempfile::NamedTempFile;

use crate::annotation_bundle::footer;
use crate::spool;
use copying::{Annotation, Copier, Error};

/// How often the file is looked at, and the most often a view is given what came.
const LOOK: Duration = Duration::from_millis(100);
/// How long without a new byte before that is said.
#[cfg(not(test))]
const QUIET: Duration = Duration::from_secs(10);
#[cfg(test)]
const QUIET: Duration = Duration::from_millis(700);
/// The most read of the file at a time.
const CHUNK: usize = 1 << 20;
/// The longest record waited for whose kind this version doesn't know.
const MOST_UNKNOWN: u64 = 64 << 20;

/// How long the stand-in is, in ticks: longer than any recording gets, with room left for a source
/// whose ticks are finer.
const STAND_IN: i64 = 1 << 50;

/// How the file stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
    /// Something came in the last while, `QUIET`.
    Growing,
    Quiet,
    /// The recording at the path is whole, and can be opened.
    Finished,
    /// It isn't followed any more, and why. What came before can still be repaired where the file is
    /// `damaged`.
    Stopped {
        why: String,
        damaged: bool,
    },
}

/// What came since it was last taken, and how the file stands.
#[derive(Clone)]
pub struct News {
    /// The newest snapshot, once: its bytes are in the copy.
    pub snapshot: Option<Snapshot>,
    /// How long the recording is, and how many annotations it has.
    pub length: i64,
    pub annotations: usize,
    /// How much of the file is copied.
    pub read: u64,
    pub stands: Stands,
}

struct Shared {
    news: Mutex<News>,
    annotations: Mutex<Vec<Annotation>>,
    /// Nobody follows it any more.
    stop: AtomicBool,
    wake: Condvar,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(|e| e.into_inner())
}

/// A file being followed, until this is dropped.
pub struct Following {
    shared: Arc<Shared>,
    copy: Arc<Copied>,
    declaration: Declaration,
}

/// What came of starting to follow a file.
pub enum Started {
    Following(Following, Box<Snapshot>),
    /// It has been finished since it was looked at.
    Finished,
    /// There's nothing to show of it: it isn't a recording's start, or not one this version reads.
    Nothing,
}

impl Following {
    /// Follows the file at `path`, its copy in `spools`. The first snapshot has at least what the
    /// recording says of itself; what more there is comes as it's copied.
    pub fn start(ctx: &Context, path: &Path, spools: &Path) -> io::Result<Started> {
        let file = Handle::from_path(path)?;
        let copy = spool::create(spools)?;
        let mut watched = Watched {
            path: path.to_owned(),
            file,
            copier: Copier::default(),
            read: 0,
            seen: 0,
            out: copy.reopen()?,
        };
        // What is wrong after its start is said as it's followed.
        let first = loop {
            match watched.look() {
                Ok(Look::Finished) => return Ok(Started::Finished),
                look if watched.copier.started() => break look,
                Ok(Look::More) => {}
                Ok(Look::Nothing | Look::Damaged(_)) | Err(_) => return Ok(Started::Nothing),
            }
        };
        let started = (watched.copier.snapshot()).zip(watched.copier.declaration().cloned());
        let Some((snapshot, declaration)) = started else {
            return Ok(Started::Nothing);
        };
        let shared = Arc::new(Shared {
            news: Mutex::new(News {
                snapshot: None,
                length: 0,
                annotations: 0,
                read: 0,
                stands: Stands::Growing,
            }),
            annotations: Mutex::default(),
            stop: AtomicBool::new(false),
            wake: Condvar::new(),
        });
        let following = Self {
            shared: Arc::clone(&shared),
            copy: Arc::new(Copied {
                spool: copy,
                shared: Arc::clone(&shared),
            }),
            declaration,
        };
        let (ctx, kept) = (ctx.clone(), Arc::clone(&following.copy));
        std::thread::Builder::new()
            .name("tickwave follow".into())
            .spawn(move || {
                let _kept = kept;
                watched.follow(&ctx, &shared, first);
            })?;
        Ok(Started::Following(following, Box::new(snapshot)))
    }

    /// What came, the snapshot taken out of it.
    pub fn take(&self) -> News {
        let mut news = lock(&self.shared.news);
        let snapshot = news.snapshot.take();
        News {
            snapshot,
            ..news.clone()
        }
    }

    pub fn copy(&self) -> &Arc<Copied> {
        &self.copy
    }

    /// A finished recording beside the copy, of the same channels with nothing on them, and the
    /// annotations so far: a sidecar is edited over a finished one, and shown over the live view
    /// from it.
    pub fn stand_in(&self) -> Result<NamedTempFile, Error> {
        let folder = self.copy.path().parent().unwrap_or(Path::new(""));
        let mut file = spool::create(folder)?;
        let mut writer = copying::writer(self.declaration.clone())?;
        for (source, line) in lock(&self.shared.annotations).iter() {
            writer.carried_annotation(source, serde_json::from_str(line)?)?;
        }
        let digital = |c: &DeclaredChannel| matches!(c.data, DeclaredKind::Digital { .. });
        let maps = self.declaration.mappings().unwrap_or_default();
        let ends: Vec<i64> = (self.declaration.channels.iter().zip(maps))
            .filter(|(c, _)| digital(c))
            .map(|(_, map)| map.first_at(STAND_IN))
            .collect();
        while writer.pending() {
            file.write_all(&writer.take_output())?;
        }
        file.write_all(&writer.take_output())?;
        file.write_all(&writer.finish(STAND_IN, &ends, Finish::default())?.tail)?;
        Ok(file)
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        // Under the lock, so that the thread is either before its look at `stop` or waiting.
        drop(lock(&self.shared.news));
        self.shared.wake.notify_all();
    }
}

/// What a look at the file found.
enum Look {
    /// More of it, copied.
    More,
    Nothing,
    Finished,
    /// It doesn't read from this byte on.
    Damaged(u64),
}

/// The file, read as far as `read`.
struct Watched {
    path: PathBuf,
    file: Handle,
    copier: Copier,
    read: u64,
    /// How long it was when it was last looked at for a recording's end.
    seen: u64,
    out: File,
}

impl Watched {
    /// Copies what comes after the look `first` until it is finished, can't be followed, or nobody
    /// follows it.
    fn follow(&mut self, ctx: &Context, shared: &Shared, first: Result<Look, String>) {
        let mut first = Some(first);
        let mut grew = Instant::now();
        let (mut given, mut more) = (Instant::now(), false);
        loop {
            let look = first.take().unwrap_or_else(|| self.look());
            // What is damaged can have more before that.
            more |= !matches!(look, Ok(Look::Nothing));
            if matches!(look, Ok(Look::More)) {
                grew = Instant::now();
                if given.elapsed() < LOOK && !shared.stop.load(Ordering::Relaxed) {
                    continue;
                }
            }
            let stopped = |why: &str, damaged| Stands::Stopped {
                why: format!("Stopped: {why}."),
                damaged,
            };
            let stands = match &look {
                Ok(Look::Finished) => Stands::Finished,
                Ok(Look::Damaged(at)) => stopped(&format!("it's damaged from byte {at}"), true),
                Err(why) => stopped(why, false),
                Ok(_) if grew.elapsed() >= QUIET => Stands::Quiet,
                Ok(_) => Stands::Growing,
            };
            let over = matches!(stands, Stands::Finished | Stands::Stopped { .. });
            let annotations = {
                let mut all = lock(&shared.annotations);
                all.extend(self.copier.take_annotations());
                all.len()
            };
            let mut news = lock(&shared.news);
            if more || news.stands != stands {
                // Where nothing came, the view has the newest, or is about to.
                let snapshot = match more {
                    true => self.copier.snapshot(),
                    false => news.snapshot.take(),
                };
                *news = News {
                    snapshot,
                    length: self.copier.length(),
                    annotations,
                    read: self.read,
                    stands,
                };
                (given, more) = (Instant::now(), false);
                ctx.request_repaint();
            }
            if over || shared.stop.load(Ordering::Relaxed) {
                return;
            }
            if matches!(look, Ok(Look::Nothing)) {
                let waited = shared.wake.wait_timeout(news, LOOK);
                drop(waited.unwrap_or_else(|e| e.into_inner()));
                if shared.stop.load(Ordering::Relaxed) {
                    return;
                }
            }
        }
    }

    /// Copies what more there is of the file, `CHUNK` at most; or why it can't be followed, in
    /// words that follow "Stopped: ".
    fn look(&mut self) -> Result<Look, String> {
        let unread = |e: io::Error| format!("it couldn't be read: {e}");
        let file = self.file.as_file();
        let size = file.metadata().map_err(unread)?.len();
        if size < self.read {
            return Err("it was cut short".into());
        }
        if size == self.read {
            return self.there();
        }
        // Finished, it opens as it is, however much of it is still to be copied.
        if size != self.seen && footer(file).is_ok() {
            return Ok(Look::Finished);
        }
        self.seen = size;
        let mut chunk = vec![0; (size - self.read).min(CHUNK as u64) as usize];
        Bytes::read_at(file, self.read, &mut chunk).map_err(unread)?;
        self.read += chunk.len() as u64;
        let fed = self.copier.feed(&chunk, file);
        // A snapshot has what came before the damage too.
        (self.copier.write(&mut self.out))
            .map_err(|e| format!("its copy couldn't be written: {e}"))?;
        let damaged = match fed {
            Ok(()) => (self.stuck().map_err(unread)?).then(|| self.copier.at()),
            Err(e) if e.is::<DecodeError>() => Some(self.copier.last_at()),
            Err(e) => return Err(e.to_string()),
        };
        Ok(match damaged {
            Some(at) => Look::Damaged(at),
            None if self.copier.finished() => Look::Finished,
            None => Look::More,
        })
    }

    /// Whether the record under way is all there and still isn't read, or no record starts so: the
    /// reader waits for ever at one that doesn't check.
    fn stuck(&self) -> io::Result<bool> {
        let at = self.copier.at();
        let mut head = vec![0; (self.read - at).min(5) as usize];
        Bytes::read_at(self.file.as_file(), at, &mut head)?;
        // A kind this version doesn't know says any length, up to 4 GiB, and what a crash leaves
        // reads as one.
        let unknown = head.first().is_some_and(|&k| Kind::from_byte(k).is_none());
        Ok(match record::next_checked(&head, usize::MAX) {
            Next::Need(len) if head.len() == 5 => {
                self.read - at >= len || unknown && len > MOST_UNKNOWN
            }
            Next::Need(_) => false,
            _ => true,
        })
    }

    /// Whether the path still leads to the file, once all of it is read: a finished recording in its
    /// place is one its writer made of it.
    fn there(&self) -> Result<Look, String> {
        match Handle::from_path(&self.path) {
            Ok(at) if at != self.file => match footer(at.as_file()) {
                Ok(_) => Ok(Look::Finished),
                Err(_) => Err("another file took its place".into()),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Err("it isn't there any more".into()),
            _ => Ok(Look::Nothing),
        }
    }
}

/// The copy of a followed recording, which goes with the last that holds this.
pub struct Copied {
    spool: NamedTempFile,
    shared: Arc<Shared>,
}

impl Copied {
    pub fn path(&self) -> &Path {
        self.spool.path()
    }

    /// The copy as it is now, finished: what a decoder reads, which can't read one that grows. The
    /// file holds it up to where it was cut off, and the rest, as `tickwave repair` would write
    /// it, is in memory. It reads all of the copy.
    pub fn finished(&self) -> io::Result<Arc<dyn Bytes>> {
        let file = self.spool.reopen()?;
        let mut repairer = Repairer::new(1);
        let mut chunk = vec![0; CHUNK];
        let mut read = 0;
        loop {
            if self.shared.stop.load(Ordering::Relaxed) {
                return Err(io::Error::other("it isn't followed any more"));
            }
            let there = file.metadata()?.len();
            let n = (there - read).min(CHUNK as u64) as usize;
            if n == 0 {
                break;
            }
            Bytes::read_at(&file, read, &mut chunk[..n])?;
            read += n as u64;
            repairer.feed(&chunk[..n]).map_err(undecodable)?;
        }
        let done = repairer.finish().map_err(undecodable)?;
        Ok(Arc::new(Tailed {
            file,
            keep: done.keep,
            tail: done.tail,
        }))
    }
}

fn undecodable(why: RepairError) -> io::Error {
    io::Error::other(format!("not while the recording is written: {why}"))
}

/// The first `keep` bytes of `file`, and `tail` after them.
struct Tailed {
    file: File,
    keep: u64,
    tail: Vec<u8>,
}

impl Bytes for Tailed {
    fn size(&self) -> io::Result<u64> {
        Ok(self.keep + self.tail.len() as u64)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let of_file = self.keep.saturating_sub(offset).min(buf.len() as u64) as usize;
        let (head, rest) = buf.split_at_mut(of_file);
        if !head.is_empty() {
            Bytes::read_at(&self.file, offset, head)?;
        }
        let from = (offset + of_file as u64).saturating_sub(self.keep) as usize;
        let tail = (self.tail.get(from..))
            .and_then(|tail| tail.get(..rest.len()))
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        rest.copy_from_slice(tail);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
