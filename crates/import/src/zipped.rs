//! A zip of files to open, as GitHub takes a capture attached to an issue or a discussion only
//! zipped. Its entries flatten to their file names, as a dropped folder's do. Nothing is written
//! out, so a name has nowhere to escape to.

use std::collections::HashMap;
use std::io;
use std::ops::Range;
use std::sync::Arc;

use rc_zip::error::FormatError;
use rc_zip::fsm::{ArchiveFsm, EntryFsm, FsmResult};
use rc_zip::parse::{Archive, EndOfCentralDirectoryRecord, Method};

use crate::input::Input;

/// How much a zip may hold before it is refused.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Entries in the whole archive, taken or not.
    pub entries: usize,
    /// Bytes the deflated entries taken inflate to, together.
    pub inflated: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            entries: 4096,
            inflated: 1 << 30,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("it isn't a zip archive tickwave can read: {0}")]
    Zip(#[from] rc_zip::error::Error),
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("it holds {0} entries, more than the {1} tickwave reads")]
    Entries(usize, usize),
    #[error("{0} is encrypted")]
    Encrypted(String),
    #[error("{0} is compressed with {1}, and tickwave reads only stored and deflated files")]
    Method(String, String),
    #[error("{0} and {1} share a name, so either could be the one meant")]
    Duplicate(String, String),
    #[error("its files would take {0} bytes unzipped, more than the {1} tickwave unzips")]
    Inflated(u64, u64),
    #[error("{0} is cut short: the zip ends inside it")]
    Short(String),
}

/// Where an entry's bytes are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Data {
    /// As they are, from this offset in the zip.
    Stored { start: u64 },
    /// Deflated: [`Zipped::inflate`] gives them.
    Deflated,
}

/// A file in the zip that a reader takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its file name, out of its folders.
    pub name: String,
    /// Its path in the zip.
    pub path: String,
    /// Its size unzipped.
    pub size: u64,
    pub data: Data,
    index: usize,
}

/// The zip's directory, read from `input`.
pub(crate) fn directory(input: &dyn Input) -> Result<Archive, rc_zip::error::Error> {
    let size = input.size();
    let mut fsm = ArchiveFsm::new(size);
    loop {
        let read = fsm
            .wants_read()
            .map_or(0, |at| fill(input, at, fsm.space()));
        fsm.fill(read);
        fsm = match fsm.process()? {
            FsmResult::Done(archive) => return Ok(archive),
            // It wants bytes past the end.
            FsmResult::Continue(_) if read == 0 => {
                return Err(FormatError::DirectoryOffsetPointsOutsideFile.into());
            }
            FsmResult::Continue(fsm) => fsm,
        };
    }
}

/// Reads `input` from `at` into `space`, as far as either goes. How many bytes it read.
fn fill(input: &dyn Input, at: u64, space: &mut [u8]) -> usize {
    let left = input.size().saturating_sub(at);
    let n = space.len().min(usize::try_from(left).unwrap_or(usize::MAX));
    if n > 0 {
        input.read_at(at, &mut space[..n]);
    }
    n
}

/// An entry's bytes as rc-zip unzips them, a read at a time: checked against the CRC the zip
/// states, and nothing past the size it states, so a limit on what a zip unzips to holds against
/// a file that lies. One that unzips to less than it states just ends, as the zip crate's
/// reader did: each caller counts, and refuses it in its own words. A zip that ends inside the
/// entry reads as `UnexpectedEof`.
pub(crate) struct Unzipping {
    input: Arc<dyn Input>,
    at: u64,
    /// Past the entry's data and the longest data descriptor: nothing after it is read.
    end: u64,
    fsm: Option<EntryFsm>,
    expected: u64,
    left: u64,
}

impl Unzipping {
    pub(crate) fn new(input: Arc<dyn Input>, entry: &rc_zip::parse::Entry) -> Self {
        // Where the local header can't be read, rc-zip says why.
        let end = data_start(&*input, entry)
            .ok()
            .and_then(|start| start.checked_add(entry.compressed_size)?.checked_add(24))
            .unwrap_or(u64::MAX);
        Self {
            input,
            at: entry.header_offset,
            end,
            fsm: Some(EntryFsm::new(Some(entry.clone()), None)),
            expected: entry.uncompressed_size,
            left: entry.uncompressed_size,
        }
    }
}

impl io::Read for Unzipping {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            let Some(mut fsm) = self.fsm.take() else {
                return Ok(0);
            };
            let read = if fsm.wants_read() {
                let space = fsm.space();
                let room = usize::try_from(self.end.saturating_sub(self.at)).unwrap_or(usize::MAX);
                let n = space.len().min(room);
                fill(&*self.input, self.at, &mut space[..n])
            } else {
                0
            };
            fsm.fill(read);
            self.at += read as u64;
            let outcome = match fsm.process(buf) {
                Ok(FsmResult::Continue(going)) => going,
                Ok(FsmResult::Done(_)) => return Ok(0),
                Err(rc_zip::error::Error::Format(FormatError::WrongSize { expected, actual }))
                    if actual < expected =>
                {
                    return Ok(0);
                }
                Err(e) => return Err(e.into()),
            };
            let (fsm, outcome) = outcome;
            let written = outcome.bytes_written as u64;
            if written > self.left {
                let actual = self.expected - self.left + written;
                let wrong = FormatError::WrongSize {
                    expected: self.expected,
                    actual,
                };
                return Err(io::Error::other(rc_zip::error::Error::from(wrong)));
            }
            self.left -= written;
            if written > 0 {
                self.fsm = Some(fsm);
                return Ok(outcome.bytes_written);
            }
            if read == 0 && outcome.bytes_read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.fsm = Some(fsm);
        }
    }
}

/// Where a stored entry's bytes start: past its local header, whose name and extra field the
/// directory doesn't give the lengths of.
pub(crate) fn data_start(
    input: &dyn Input,
    entry: &rc_zip::parse::Entry,
) -> Result<u64, rc_zip::error::Error> {
    let mut header = [0; 30];
    let at = entry.header_offset;
    if at.checked_add(30).is_none_or(|end| end > input.size()) {
        return Err(FormatError::InvalidHeaderOffset.into());
    }
    input.read_at(at, &mut header);
    if header[..4] != *b"PK\x03\x04" {
        return Err(FormatError::InvalidLocalHeader.into());
    }
    let length = |i: usize| u64::from(u16::from_le_bytes([header[i], header[i + 1]]));
    Ok(at + 30 + length(26) + length(28))
}

/// Whether the local header of `entry`, which `data_start` has found, names it as the directory
/// does.
pub(crate) fn named_alike(input: &dyn Input, entry: &rc_zip::parse::Entry) -> bool {
    let (at, name) = (entry.header_offset, entry.name.as_bytes());
    let mut length = [0; 2];
    input.read_at(at + 26, &mut length);
    let mut local = vec![0; usize::from(u16::from_le_bytes(length))];
    local.len() == name.len() && fill(input, at + 30, &mut local) == name.len() && local == name
}

/// Where the directory of the zip in `input` starts: its end record's place less the directory's
/// size, as rc-zip finds it, so data before the zip counts. A zip64 directory, whose size the end
/// record doesn't hold, is taken to start at the end record.
pub(crate) fn directory_start(input: &dyn Input, archive: &Archive) -> u64 {
    let size = archive.size().min(input.size());
    let mut tail = vec![0; size.min(65 * 1024) as usize];
    input.read_at(size - tail.len() as u64, &mut tail);
    let Some(end) = EndOfCentralDirectoryRecord::find_in_block(&tail) else {
        return size;
    };
    let at = size - tail.len() as u64 + end.offset;
    match end.inner.directory_size {
        u32::MAX => at,
        directory => at.saturating_sub(u64::from(directory)),
    }
}

/// Whether the bytes `gap` hold a local file header's signature with room for its fixed part.
pub(crate) fn holds_local_header(input: &dyn Input, gap: Range<u64>) -> bool {
    let mut buf = vec![0; 1 << 16];
    let mut at = gap.start;
    // Past the last signature that has the room.
    let end = gap.end.saturating_sub(26);
    while at + 4 <= end {
        let n = fill(input, at, &mut buf[..(end - at).min(1 << 16) as usize]);
        if buf[..n].windows(4).any(|w| w == b"PK\x03\x04") {
            return true;
        }
        // The next piece takes the last three bytes again, where one may have begun.
        at += (n as u64).max(4) - 3;
    }
    false
}

/// The method's name, as `Error::Method` says it.
pub(crate) fn method_name(method: Method) -> String {
    match method {
        Method::Unrecognized(n) => format!("method {n}"),
        method => format!("{method:?}"),
    }
}

/// A file's name out of its folders. Some Windows tools write `\` between them.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// macOS's Compress keeps a file's resource fork beside it, as `__MACOSX/<path>/._<name>`.
fn resource_fork(path: &str) -> bool {
    path.starts_with("__MACOSX/") || file_name(path).starts_with("._")
}

pub struct Zipped {
    input: Arc<dyn Input>,
    archive: Archive,
    entries: Vec<Entry>,
}

impl Zipped {
    /// The zip in `input`, with the files whose name `wanted` takes. Folders, macOS's resource
    /// forks and other files are passed over. A file taken that tickwave can't unzip, or that
    /// shares its name with another, refuses the whole zip.
    pub fn open(
        input: Arc<dyn Input>,
        wanted: &dyn Fn(&str) -> bool,
        limits: Limits,
    ) -> Result<Self, Error> {
        let size = input.size();
        let archive = directory(&*input)?;
        let count = archive.entries().count();
        if count > limits.entries {
            return Err(Error::Entries(count, limits.entries));
        }
        let mut entries = Vec::new();
        let mut seen: HashMap<String, String> = HashMap::new();
        let mut inflated = 0u64;
        for (index, file) in archive.entries().enumerate() {
            let path = file.name.clone();
            let name = file_name(&path).to_owned();
            if file.kind().is_dir() || resource_fork(&path) || name.is_empty() || !wanted(&name) {
                continue;
            }
            if file.flags & 1 != 0 {
                return Err(Error::Encrypted(path));
            }
            if let Some(first) = seen.insert(name.clone(), path.clone()) {
                return Err(Error::Duplicate(first, path));
            }
            let data = match file.method {
                Method::Store => {
                    let start = data_start(&*input, file)?;
                    if file.compressed_size != file.uncompressed_size {
                        return Err(Error::Zip(rc_zip::error::Error::Format(
                            FormatError::WrongSize {
                                expected: file.uncompressed_size,
                                actual: file.compressed_size,
                            },
                        )));
                    }
                    if start
                        .checked_add(file.uncompressed_size)
                        .is_none_or(|end| end > size)
                    {
                        return Err(Error::Short(path));
                    }
                    Data::Stored { start }
                }
                Method::Deflate => {
                    inflated = inflated.saturating_add(file.uncompressed_size);
                    Data::Deflated
                }
                method => return Err(Error::Method(path, method_name(method))),
            };
            entries.push(Entry {
                name,
                path,
                size: file.uncompressed_size,
                data,
                index,
            });
        }
        if inflated > limits.inflated {
            return Err(Error::Inflated(inflated, limits.inflated));
        }
        Ok(Self {
            input,
            archive,
            entries,
        })
    }

    /// The files taken, in the zip's order.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Unzips a deflated entry, handing its bytes to `emit` a chunk at a time, checked against
    /// the CRC the zip states, and stopping at the size it states.
    pub fn inflate(&mut self, entry: &Entry, emit: &mut dyn FnMut(&[u8])) -> Result<(), Error> {
        let file = (self.archive.entries().nth(entry.index))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not an entry of this zip"))?;
        let mut unzipping = Unzipping::new(Arc::clone(&self.input), file);
        let mut buf = vec![0; 1 << 16];
        loop {
            match io::Read::read(&mut unzipping, &mut buf) {
                Ok(0) => return Ok(()),
                Ok(n) => emit(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
                    return Err(Error::Short(entry.path.clone()));
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A signature anywhere in a gap longer than a piece of it, between two pieces too, as long as
    /// a header's fixed part has room after it.
    #[test]
    fn a_local_header_is_found_wherever_the_gap_holds_it() {
        let gap = 7..150_007_u64;
        let piece = 1 << 16;
        let near = |at: u64| at - 5..at + 5;
        let places = (near(gap.start).chain(near(gap.start + piece)))
            .chain(near(gap.start + 2 * piece))
            .chain(gap.end - 35..gap.end - 3);
        for at in places {
            let mut file = vec![0; 150_100];
            file[at as usize..][..4].copy_from_slice(b"PK\x03\x04");
            let room = gap.start <= at && at + 30 <= gap.end;
            assert_eq!(holds_local_header(&file, gap.clone()), room, "at {at}");
        }
    }
}
