//! A decode's reads of its recording, each to make on its own: for a host that shares the decode,
//! as egui's worker shares it with the frames, and waits for no read while it has it. The decode
//! host's own come out of it as it gives them (`Host::next_read`). What a derive reads before that,
//! the index pages that say how many bytes a window takes and the record's checkpoint, is asked for
//! here: the call that needs it starts nothing until it runs again with the read made.

use std::cell::RefCell;
use std::io::ErrorKind;
use std::ops::{ControlFlow, Range};
use std::sync::Arc;

use super::{Asked, Running, WINDOW_BYTES, WindowBudget};
use escapement_tickwave_decode::{RunId, SourceError, WireRead};
use escapement_tickwave_view::{Error, Recording};

/// A read the decode goes on with once it's made (`Running::next_read`).
pub struct Read(Made);

enum Made {
    Wire(WireRead),
    Own {
        own: Own,
        recording: Arc<Recording>,
        made: Option<Result<Got, Error>>,
    },
}

impl Read {
    /// Makes it: all that waits for the recording.
    pub fn read(&mut self) {
        match &mut self.0 {
            Made::Wire(read) => read.read(),
            Made::Own {
                own,
                recording,
                made,
            } => *made = Some(own.read(recording)),
        }
    }

    pub fn of(&self) -> ReadOf {
        match &self.0 {
            Made::Wire(read) => ReadOf::Run(read.run()),
            Made::Own { own, .. } => ReadOf::Own(own.clone()),
        }
    }
}

/// What a read is of: the input of one of the decode host's runs, or something else.
#[derive(Clone, Debug, PartialEq)]
pub enum ReadOf {
    Run(RunId),
    Own(Own),
}

/// Why a read failed.
pub struct Unread {
    pub why: String,
    /// The recording's error.
    pub error: SourceError,
}

/// What a read is of that isn't the decode host's.
#[derive(Clone, Debug, PartialEq)]
pub struct Own(Arc<Needs>);

#[derive(Clone, Debug, PartialEq)]
enum Needs {
    Blocks(Blocks),
    Frame(u64, u32),
}

impl Own {
    fn read(&self, recording: &Recording) -> Result<Got, Error> {
        match &*self.0 {
            Needs::Blocks(b) => b.fit(recording, None).map(Got::Fits),
            &Needs::Frame(at, len) => {
                let bytes = recording.stored(at, len as usize)?;
                Ok(Got::Frame(bytes.into()))
            }
        }
    }
}

#[derive(Clone)]
enum Got {
    Fits(bool),
    Frame(Arc<[u8]>),
}

/// Why something a call would start isn't.
pub(super) enum NotYet {
    /// It needs a read first.
    Unread,
    Failed(String),
}

impl From<String> for NotYet {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

/// The decode's reads where its host makes them (`Running::read_apart`).
#[derive(Default)]
pub(super) struct Apart {
    /// What it needs, noted since `next_read`, the most urgent first.
    needs: Vec<Own>,
    /// What was read, and whether it's been used since `next_read`: one that isn't is needed no
    /// longer, as every call that waits runs again after each read.
    got: Vec<(Own, Got, bool)>,
    looking: Option<Look>,
}

/// A window looked for (`Running::apart_window`), and once it's known, the window.
struct Look {
    lane: usize,
    at: i64,
    asked: Asked,
    found: Option<Range<i64>>,
}

impl Apart {
    fn need(&mut self, needs: Needs) -> Option<Got> {
        if let Some((_, got, used)) = self.got.iter_mut().find(|(own, ..)| *own.0 == needs) {
            *used = true;
            return Some(got.clone());
        }
        if !self.needs.iter().any(|own| *own.0 == needs) {
            self.needs.push(Own(Arc::new(needs)));
        }
        None
    }

    /// Holds the frame at `at` on where it's read.
    fn keep(&mut self, at: Option<(u64, u32)>) {
        for (own, _, used) in &mut self.got {
            *used |= matches!(*own.0, Needs::Frame(offset, len) if Some((offset, len)) == at);
        }
    }
}

/// What a derive reads before its first step: its checkpoint's frame, and its wire channels' blocks
/// over a span on the axis.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Blocks {
    pub frame: Option<(u64, u32)>,
    pub channels: Vec<usize>,
    pub span: Range<i64>,
    /// The window it's for, which derives only where that takes few enough bytes. The List and the
    /// citations have none, and always derive.
    pub visible: Option<Range<i64>>,
}

impl Blocks {
    /// Whether they are few enough to derive, by the index pages that list them, and where `out` is
    /// given, each one's place in it.
    pub fn fit(
        &self,
        recording: &Recording,
        mut out: Option<&mut Vec<(u64, u32)>>,
    ) -> Result<bool, Error> {
        let mut budget = WindowBudget::default();
        let mut frame = |offset: u64, len: u32, edges: u32| {
            if let Some(out) = &mut out {
                out.push((offset, len));
            }
            match self.visible.is_some() && !budget.admit(offset, len, edges) {
                true => ControlFlow::Break(()),
                false => ControlFlow::Continue(()),
            }
        };
        if let Some((offset, len)) = self.frame {
            let _ = frame(offset, len, 0);
        }
        // Collect misses across channels so the worker can fetch their index pages together.
        let mut failed = None;
        for &c in &self.channels {
            let visit = recording.visit_frames(c, self.span.clone(), |f| {
                frame(f.row.offset, f.row.length, f.row.items(true))
            });
            failed = failed.or(visit.err());
        }
        if let Some(why) = failed {
            return Err(why);
        }
        if let Some(window) = &self.visible
            && budget.cost > WINDOW_BYTES
        {
            // A narrower view cannot reduce a single visible block per channel. Always let
            // the reader reach items, even with a long lead-in before that block.
            for &c in &self.channels {
                let mut n = 0;
                recording.visit_frames(c, window.clone(), |_| {
                    n += 1;
                    match n > 1 {
                        true => ControlFlow::Break(()),
                        false => ControlFlow::Continue(()),
                    }
                })?;
                if n > 1 {
                    return Ok(false);
                }
            }
            if out.is_some() {
                let whole = Self {
                    visible: None,
                    ..self.clone()
                };
                whole.fit(recording, out)?;
            }
        }
        Ok(true)
    }
}

impl Running {
    /// Leaves every read from here on to its host. It asks for each with `next_read`, makes it and
    /// hands it back with `take_read`, then calls `take_in` again for a window that isn't in yet,
    /// and `after_step`: each of those asks again for what it still needs.
    pub fn read_apart(&mut self) {
        self.apart.get_or_insert_default();
    }

    /// The next read the decode needs, its own before the decode host's; None where it needs none
    /// that the caller `may` make now. That is asked of each of its own it still needs, and where
    /// it may make none of those, of each run with input to read.
    pub fn next_read(&mut self, mut may: impl FnMut(&ReadOf) -> bool) -> Option<Read> {
        let mut next = None;
        if let Some(apart) = &mut self.apart {
            let apart = apart.get_mut();
            (apart.got).retain_mut(|(_, _, used)| std::mem::take(used));
            for own in std::mem::take(&mut apart.needs) {
                let of = ReadOf::Own(own);
                if may(&of) && next.is_none() {
                    next = Some(of);
                }
            }
        }
        if let Some(ReadOf::Own(own)) = next {
            let recording = Arc::clone(&self.recording);
            return Some(Read(Made::Own {
                own,
                recording,
                made: None,
            }));
        }
        let read = self.host.next_read(|run| may(&ReadOf::Run(run)))?;
        Some(Read(Made::Wire(read)))
    }

    /// Takes back a read made. Whether the decode has it: not one for a run that is gone
    /// (`Host::take`).
    pub fn take_read(&mut self, read: Read) -> Result<bool, Unread> {
        let (own, made) = match read.0 {
            Made::Wire(read) => {
                return (self.host.take(read)).map_err(|e| Unread {
                    why: self.unread_says(&e),
                    error: e.why,
                });
            }
            Made::Own { own, made, .. } => (own, made),
        };
        match (made, &mut self.apart) {
            (Some(Ok(got)), Some(apart)) => {
                apart.get_mut().got.push((own, got, true));
                Ok(true)
            }
            (Some(Err(why)), _) => Err(Unread {
                why: why.to_string(),
                error: SourceError::new(why),
            }),
            _ => Ok(false),
        }
    }

    /// Whether a derive may read `blocks`, by `Blocks::fit`.
    pub(super) fn few_enough(&self, blocks: Blocks) -> Result<bool, NotYet> {
        let Some(apart) = &self.apart else {
            return (blocks.fit(&self.recording, None)).map_err(|e| NotYet::Failed(e.to_string()));
        };
        let mut apart = apart.borrow_mut();
        let frame = blocks.frame;
        match apart.need(Needs::Blocks(blocks)) {
            Some(Got::Fits(fits)) => Ok(fits),
            // Another window may well derive from the checkpoint read for the last.
            _ => {
                apart.keep(frame);
                Err(NotYet::Unread)
            }
        }
    }

    /// The record's frame of `len` bytes from `at` in the recording.
    pub(super) fn frame(&self, at: u64, len: u32) -> Result<Arc<[u8]>, NotYet> {
        let Some(apart) = &self.apart else {
            return match self.recording.stored(at, len as usize) {
                Ok(bytes) => Ok(bytes.into()),
                // The host reads ahead what it can't read now, as the web's worker does.
                Err(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => Err(NotYet::Unread),
                Err(e) => Err(NotYet::Failed(e.to_string())),
            };
        };
        match apart.borrow_mut().need(Needs::Frame(at, len)) {
            Some(Got::Frame(bytes)) => Ok(bytes),
            _ => Err(NotYet::Unread),
        }
    }

    /// `window_apart` for a host that makes the reads: None until those it takes are made, for the
    /// host to wake whatever makes them and to ask again.
    pub fn apart_window(&self, k: usize, at: i64, asked: &Asked) -> Option<Range<i64>> {
        let look = |l: &Look| l.lane == k && l.at == at && l.asked == *asked;
        if let Some(apart) = &self.apart
            && let Some(l) = apart.borrow_mut().looking.take_if(|l| look(l))
            && l.found.is_some()
        {
            return l.found;
        }
        let found = self.window_halved(k, at, asked, true);
        if let (None, Some(apart)) = (&found, &self.apart) {
            apart.borrow_mut().looking = Some(Look {
                lane: k,
                at,
                asked: asked.clone(),
                found: None,
            });
        }
        found
    }

    /// After a step: looks on for the window of `apart_window`. Whether it's found now.
    pub(super) fn look_on(&mut self) -> bool {
        let apart = self.apart.as_mut().map(RefCell::get_mut);
        let Some(mut l) = apart.and_then(|a| a.looking.take()) else {
            return false;
        };
        let looks = l.found.is_none();
        if looks {
            l.found = self.window_halved(l.lane, l.at, &l.asked, true);
        }
        let found = looks && l.found.is_some();
        if let Some(apart) = &mut self.apart {
            apart.get_mut().looking = Some(l);
        }
        found
    }

    /// Lets a window looked for go where `asked` shows another than it narrows.
    pub(super) fn look_for(&mut self, asked: &Asked) {
        if let Some(apart) = &mut self.apart {
            let looking = &mut apart.get_mut().looking;
            looking.take_if(|l| l.asked.window != asked.window);
        }
    }
}
