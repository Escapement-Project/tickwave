//! What a recording is opened from: a file; a file in a zip, read in place where the zip stores
//! it and from a spool file where it deflates it; a capture converted into a spool file; or an
//! address. And a zip's files, as a set takes them, and a capture's files as import reads them.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use escapement_tickwave_egui::view::Bytes;
use escapement_tickwave_format::record::MAX_BUNDLE;
use escapement_tickwave_import::input::{self, Input};
use escapement_tickwave_import::sidecar;
use escapement_tickwave_import::zipped::{Data, Limits, Zipped as ZipFile};
use escapement_tickwave_words::tr;
use tempfile::NamedTempFile;

use crate::folders::filename;
use crate::http::Http;
use crate::navigation::OpenAt;
use crate::sidecar::Sidecar;
use crate::spool;

/// What a recording is opened from.
#[derive(Clone, Debug)]
pub enum Source {
    File(PathBuf),
    Zipped(Arc<Zipped>),
    /// One reader for the address, which the view, the decode and the editor share, and with it
    /// the pages it keeps.
    Url(Arc<Http>),
    /// A capture converted as it opened, or recordings merged as one was added.
    Converted(Arc<Converted>),
}

/// A recording a conversion or a merge wrote into a spool file, which goes with the last source
/// holding it.
#[derive(Debug)]
pub struct Converted {
    pub spool: NamedTempFile,
    /// `<stem>.tickwave`, as the Open page names the file it converts or merges.
    pub name: String,
    /// The folder the capture is in, a Saleae export's folder's, a file's or a zip's; or the
    /// first merged recording's.
    pub beside: PathBuf,
}

/// A file in a zip: by its name out of its folders, and where its bytes are.
#[derive(Debug)]
pub struct Zipped {
    zip: PathBuf,
    name: String,
    data: Entry,
}

#[derive(Debug)]
enum Entry {
    /// As the zip stores it, `size` bytes from `start` of the zip file.
    Stored { start: u64, size: u64 },
    /// Deflated, unzipped into a spool file, removed when the last source holding it goes.
    Spooled(NamedTempFile),
}

impl From<PathBuf> for Source {
    fn from(path: PathBuf) -> Self {
        Source::File(path)
    }
}

impl Source {
    /// Its name as the viewer says it: a file's name, or a zip's file's.
    pub fn name(&self) -> String {
        match self {
            Source::File(path) => filename(path),
            Source::Zipped(z) => z.name.clone(),
            Source::Url(http) => http.name().to_owned(),
            Source::Converted(c) => c.name.clone(),
        }
    }

    /// Where it stands among the files: a file's path, a zip's file's name in the zip's folder,
    /// or a converted capture's name beside the capture, where its sidecar goes and its dialogs
    /// start. An address's name alone, which stands nowhere.
    pub fn path(&self) -> PathBuf {
        match self {
            Source::File(path) => path.clone(),
            Source::Zipped(z) => z.zip.with_file_name(&z.name),
            Source::Url(http) => PathBuf::from(http.name()),
            Source::Converted(c) => c.beside.join(&c.name),
        }
    }

    /// Where a sidecar of its own would be on disk, beside it; none for an address, or for a
    /// capture converted as it opened, whose recording isn't on disk yet.
    pub fn beside(&self) -> Option<PathBuf> {
        match self {
            Source::Url(_) | Source::Converted(_) => None,
            _ => Some(sidecar::beside(&self.path())),
        }
    }

    /// The file on disk it is, which a repair can read: a file's own, none for a zip's file, an
    /// address or a converted capture.
    pub fn file(&self) -> Option<&Path> {
        match self {
            Source::File(path) => Some(path),
            Source::Zipped(_) | Source::Url(_) | Source::Converted(_) => None,
        }
    }

    /// The user's file its bytes are read from: its own, or the zip it's in.
    pub fn read_from(&self) -> Option<&Path> {
        match self {
            Source::File(path) => Some(path),
            Source::Zipped(z) => Some(&z.zip),
            Source::Url(_) | Source::Converted(_) => None,
        }
    }

    /// The spool file it keeps, which goes with the last that holds this source.
    pub fn spool(&self) -> Option<&Path> {
        match self {
            Source::File(_) => None,
            Source::Zipped(z) => match &z.data {
                Entry::Stored { .. } => None,
                Entry::Spooled(spool) => Some(spool.path()),
            },
            Source::Url(http) => http.spool(),
            Source::Converted(c) => Some(c.spool.path()),
        }
    }

    /// Its bytes, opened afresh: a file's, or a zip's file's, in place or from its spool.
    pub fn bytes(&self) -> io::Result<Arc<dyn Bytes>> {
        match self {
            Source::File(path) => Ok(Arc::new(File::open(path)?)),
            Source::Zipped(z) => match &z.data {
                Entry::Stored { start, size } => Ok(Arc::new(Slice {
                    file: File::open(&z.zip)?,
                    start: *start,
                    size: *size,
                })),
                Entry::Spooled(spool) => Ok(Arc::new(spool.reopen()?)),
            },
            Source::Url(http) => Ok(Arc::clone(http) as Arc<dyn Bytes>),
            Source::Converted(c) => Ok(Arc::new(c.spool.reopen()?)),
        }
    }

    /// Its bytes as import reads them: a file mapped, a zip's stored file as its part of the zip
    /// mapped, or a spool file mapped. An address's once they are all here (`Http::fetch_whole`).
    pub fn input(&self) -> io::Result<Arc<dyn Input>> {
        match self {
            Source::File(path) => input::map(path),
            Source::Zipped(z) => match &z.data {
                Entry::Stored { start, size } => Ok(Arc::new(Part {
                    input: input::map(&z.zip)?,
                    start: *start,
                    size: *size,
                })),
                Entry::Spooled(spool) => input::map(spool.path()),
            },
            Source::Converted(c) => input::map(c.spool.path()),
            Source::Url(http) => match http.whole() {
                Some(file) => input::map(file),
                None => Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    tr!("{name} is read by its address", name = http.name()),
                )),
            },
        }
    }
}

/// `size` bytes of a file from `start`: a file a zip stores as it is.
struct Slice {
    file: File,
    start: u64,
    size: u64,
}

impl Bytes for Slice {
    fn size(&self) -> io::Result<u64> {
        Ok(self.size)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let end = offset.checked_add(buf.len() as u64);
        if end.is_none_or(|end| end > self.size) {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Bytes::read_at(&self.file, self.start + offset, buf)
    }
}

/// A sidecar's hand-written file: one on disk, its includes beside it, or one read from a zip
/// with its includes.
#[derive(Clone, Debug)]
pub enum Hand {
    Path(PathBuf),
    Read(Arc<Sidecar>),
    /// One that couldn't be read, at `path`, for the reason `why` gives in words: the recording
    /// opens without it, and the problems panel says why.
    Unread {
        path: PathBuf,
        why: String,
    },
}

/// The sidecar a recording opens with, read, and whether Save has a place of its own for it.
pub struct Loaded {
    /// Where the sidecar's problems are said to be.
    pub path: PathBuf,
    pub sidecar: Result<Option<Sidecar>, String>,
    /// A line for each of its includes that's there and doesn't read, which it's without.
    pub unread: Vec<String>,
    /// Save writes the sidecar where it stands: one read from disk, or none read beside a local
    /// recording. Otherwise, as for one read from a zip or by an address, the first Save asks
    /// where.
    pub placed: bool,
}

impl Hand {
    /// The sidecar `hand` gives `source`'s recording; without one, the one on disk beside where
    /// `source` stands, where it stands anywhere.
    pub fn load(hand: Option<Hand>, source: &Source) -> Loaded {
        let read = matches!(hand, Some(Hand::Read(_) | Hand::Unread { .. }));
        let mut unread = Vec::new();
        let mut load = |path: PathBuf| {
            let loaded = Sidecar::load(path.clone()).map(|(sidecar, lines)| {
                unread = lines;
                Some(sidecar)
            });
            (path, loaded)
        };
        let (path, sidecar) = match hand {
            Some(Hand::Read(sidecar)) => (
                sidecar.path.clone(),
                Ok(Some(Arc::unwrap_or_clone(sidecar))),
            ),
            Some(Hand::Path(hand)) => load(hand),
            Some(Hand::Unread { path, why }) => (path, Err(why)),
            None => match source.beside() {
                Some(beside) if beside.is_file() => load(beside),
                Some(beside) => (beside, Ok(None)),
                None => (source.path(), Ok(None)),
            },
        };
        let placed = !read && (matches!(sidecar, Ok(Some(_))) || source.file().is_some());
        Loaded {
            path,
            sidecar,
            unread,
            placed,
        }
    }
}

/// `size` bytes of an input from `start`: a file a zip stores as it is, as import reads it.
struct Part {
    input: Arc<dyn Input>,
    start: u64,
    size: u64,
}

impl Input for Part {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) {
        self.input.read_at(self.start + offset, buf);
    }
}

/// A file of a set: its name, and where it is.
#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub at: At,
}

#[derive(Clone, Debug)]
pub enum At {
    Path(PathBuf),
    /// A zip's file other than a sidecar's: what opens as a recording.
    Zipped(Source),
    /// A zip's sidecar file, read.
    Text(String),
}

/// Files to open, together.
pub struct Files {
    pub items: Vec<Item>,
    /// The name of the folder or the zip they came from.
    pub folder: Option<String>,
    /// Where what they hold opens.
    pub target: OpenAt,
}

impl Files {
    pub fn of(items: Vec<Item>, folder: Option<String>) -> Self {
        Self {
            items,
            folder,
            target: OpenAt::default(),
        }
    }
}

/// The files at `paths`, as a set takes them.
pub fn items(paths: Vec<PathBuf>) -> Vec<Item> {
    paths.into_iter().map(Item::path).collect()
}

impl Item {
    pub fn path(path: PathBuf) -> Self {
        Self {
            name: filename(&path),
            at: At::Path(path),
        }
    }

    /// The user's file it's read from: its own, or the zip it's in.
    pub fn read_from(&self) -> Option<&Path> {
        match &self.at {
            At::Path(path) => Some(path),
            At::Zipped(source) => source.read_from(),
            At::Text(_) => None,
        }
    }

    /// Its bytes as import reads a capture's file: the file mapped, a zip's stored file as its
    /// part of the zip mapped, or a deflated one's spool file mapped. With its name, which the
    /// readers' words name it by, as the Open page's do.
    pub fn input(&self) -> io::Result<(PathBuf, Arc<dyn Input>)> {
        let input = match &self.at {
            At::Path(path) => input::map(path)?,
            At::Zipped(source @ Source::Zipped(_)) => source.input()?,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    tr!("{name} isn't a capture's file", name = self.name),
                ));
            }
        };
        Ok((PathBuf::from(&self.name), input))
    }

    /// The folder of the capture it is a file of: a file's own folder, or the one its Saleae
    /// export's folder is in where `export`; a zip's file's, the zip's folder.
    pub fn beside(&self, export: bool) -> PathBuf {
        let parent = |p: &Path| p.parent().map(Path::to_path_buf).unwrap_or_default();
        match &self.at {
            At::Path(path) if export => parent(&parent(path)),
            At::Path(path) => parent(path),
            At::Zipped(Source::Zipped(z)) => parent(&z.zip),
            _ => PathBuf::new(),
        }
    }

    /// What it opens as a recording from.
    pub fn source(&self) -> Option<Source> {
        match &self.at {
            At::Path(path) => Some(Source::File(path.clone())),
            At::Zipped(source) => Some(source.clone()),
            At::Text(_) => None,
        }
    }
}

/// `hand` and `jsonl`, items of one set, as a sidecar's hand-written file: one on disk, which
/// reads its includes from beside itself, or one a zip held, with the zip's included files.
pub fn hand(hand: &Item, jsonl: &[&Item], beside: &Path) -> Option<Hand> {
    match &hand.at {
        At::Path(path) => Some(Hand::Path(path.clone())),
        At::Text(text) => Some(Hand::Read(Arc::new(Sidecar {
            path: beside.with_file_name(&hand.name),
            hand: text.clone(),
            files: (jsonl.iter())
                .filter_map(|j| match &j.at {
                    At::Text(text) => Some((j.name.clone(), text.clone())),
                    _ => None,
                })
                .collect(),
        }))),
        At::Zipped(_) => None,
    }
}

/// The ends of the names a zip's files are taken by, as the Open page's unzip worker takes them.
const OPENED: [&str; 7] = [
    ".tickwave",
    ".toml",
    ".jsonl",
    ".sr",
    ".vcd",
    ".bin",
    ".csv",
];

/// The files of the zip at `zip` the viewer takes, out of their folders, as the Open page's
/// unzip worker takes them: a stored one read in place, a deflated one unzipped into a spool file
/// in `spools`, a sidecar's read. Refused, in the page's words, where import's zip reader refuses
/// it, past its `Limits` included, or where it holds nothing to take.
pub fn unzip(zip: &Path, spools: &Path) -> Result<Vec<Item>, String> {
    let name = filename(zip);
    let refused =
        |why: &dyn std::fmt::Display| tr!("{file} couldn't be unzipped: {why}.", file = name, why);
    let input = input::map(zip).map_err(|e| refused(&e))?;
    let wanted = |n: &str| {
        let n = n.to_ascii_lowercase();
        OPENED.iter().any(|end| n.ends_with(end))
    };
    let mut zipped =
        ZipFile::open(Arc::clone(&input), &wanted, Limits::default()).map_err(|e| refused(&e))?;
    let entries = zipped.entries().to_vec();
    if entries.is_empty() {
        return Err(tr!(
            "{file} holds nothing to open or convert: no .tickwave recording, and no capture (a \
             Saleae export's .bin files, a sigrok .sr file, or a .vcd or .csv file).",
            file = name
        ));
    }
    let mut out = Vec::with_capacity(entries.len());
    let mut texts = 0u64;
    for e in &entries {
        let sidecar = [".toml", ".jsonl"]
            .iter()
            .any(|end| e.name.to_ascii_lowercase().ends_with(end));
        let at = if sidecar {
            texts = texts.saturating_add(e.size);
            if texts > MAX_BUNDLE as u64 {
                return Err(refused(&tr!(
                    "its sidecar files take more than the {n} MiB a sidecar holds",
                    n = MAX_BUNDLE >> 20
                )));
            }
            let bytes = match e.data {
                Data::Stored { start } => {
                    let mut bytes = vec![0; e.size as usize];
                    input.read_at(start, &mut bytes);
                    bytes
                }
                Data::Deflated => {
                    let mut bytes = Vec::with_capacity(e.size as usize);
                    zipped
                        .inflate(e, &mut |chunk| bytes.extend_from_slice(chunk))
                        .map_err(|why| refused(&why))?;
                    bytes
                }
            };
            let text = String::from_utf8(bytes)
                .map_err(|_| refused(&tr!("{name} isn't UTF-8 text", name = e.name)))?;
            At::Text(text)
        } else {
            let data = match e.data {
                Data::Stored { start } => Entry::Stored {
                    start,
                    size: e.size,
                },
                Data::Deflated => {
                    Entry::Spooled(spool(&mut zipped, e, spools).map_err(|why| refused(&why))?)
                }
            };
            At::Zipped(Source::Zipped(Arc::new(Zipped {
                zip: zip.to_owned(),
                name: e.name.clone(),
                data,
            })))
        };
        out.push(Item {
            name: e.name.clone(),
            at,
        });
    }
    Ok(out)
}

/// A deflated file of a zip unzipped into a spool file of its own in `spools`.
fn spool(
    zipped: &mut ZipFile,
    entry: &escapement_tickwave_import::zipped::Entry,
    spools: &Path,
) -> Result<NamedTempFile, String> {
    let file = spool::create(spools).map_err(|e| e.to_string())?;
    let mut out = BufWriter::new(file.as_file());
    let mut failed = None;
    let mut written = 0u64;
    zipped
        .inflate(entry, &mut |chunk| {
            if failed.is_none() {
                written += chunk.len() as u64;
                failed = out.write_all(chunk).err();
            }
        })
        .map_err(|e| e.to_string())?;
    if let Some(e) = failed {
        return Err(e.to_string());
    }
    out.flush().map_err(|e| e.to_string())?;
    drop(out);
    if written != entry.size {
        return Err(tr!(
            "{name} unzipped to {written} bytes, not the {n} the zip states",
            name = entry.name,
            written,
            n = entry.size
        ));
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;

    use super::*;
    use crate::testing::fixtures;

    fn zip(name: &str) -> PathBuf {
        fixtures().join("zip").join(name)
    }

    fn all(source: &Source) -> Vec<u8> {
        let bytes = source.bytes().unwrap();
        let mut out = vec![0; bytes.size().unwrap() as usize];
        bytes.read_at(0, &mut out).unwrap();
        out
    }

    /// The files in `spools`, by name.
    fn spooled(spools: &Path) -> Vec<String> {
        let Ok(read) = fs::read_dir(spools) else {
            return Vec::new();
        };
        let mut names: Vec<String> = read
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// From every writer's zip, the recording's bytes come out as they went in, read in place
    /// where the zip stores it and from a spool file of the viewer's where it deflates it, which
    /// goes with the last source holding it; the sidecar comes out read. The recording stands
    /// beside the zip.
    #[test]
    fn every_writers_zip_gives_the_recording_and_its_sidecar() {
        let recording = fs::read(fixtures().join("identify-swd.tickwave")).unwrap();
        for (name, spools_while_held) in [
            ("stored.zip", 0),
            ("deflated.zip", 1),
            ("streamed.zip", 0),
            ("macos.zip", 1),
        ] {
            let spools = tempfile::tempdir().unwrap();
            let items = unzip(&zip(name), spools.path()).unwrap();
            let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
            assert_eq!(
                names,
                ["identify-swd.tickwave", "identify-swd.annotations.toml"],
                "{name}"
            );
            let source = items[0].source().unwrap();
            assert!(all(&source) == recording, "{name}: the recording's bytes");
            assert_eq!(source.name(), "identify-swd.tickwave");
            assert_eq!(source.path(), zip("identify-swd.tickwave"), "{name}");
            assert_eq!(source.file(), None, "{name}: nothing to repair");
            let At::Text(sidecar) = &items[1].at else {
                panic!("{name}: {:?}", items[1].at)
            };
            assert!(sidecar.contains("id = \"from-a-zip\""), "{name}: {sidecar}");
            let held = spooled(spools.path());
            assert_eq!(held.len(), spools_while_held, "{name}: {held:?}");
            assert!(
                held.iter().all(|n| n.starts_with(spool::PREFIX)),
                "{held:?}"
            );
            drop(items);
            assert_eq!(
                spooled(spools.path()).len(),
                spools_while_held,
                "held by `source`"
            );
            drop(source);
            assert_eq!(spooled(spools.path()), Vec::<String>::new(), "{name}");
        }
    }

    /// A zip the viewer can't take says why in the Open page's words (e2e/attachments.spec.ts),
    /// leaving no spool file.
    #[test]
    fn a_zip_it_cannot_take_says_why_in_the_pages_words() {
        let spools = tempfile::tempdir().unwrap();
        for (name, says) in [
            (
                "encrypted.zip",
                "encrypted.zip couldn't be unzipped: identify-swd.tickwave is encrypted.",
            ),
            (
                "bzip2.zip",
                "bzip2.zip couldn't be unzipped: demo-logic.vcd is compressed with Bzip2, and \
                 tickwave reads only stored and deflated files.",
            ),
            (
                "duplicate.zip",
                "duplicate.zip couldn't be unzipped: a/identify-swd.tickwave and \
                 b/identify-swd.tickwave share a name, so either could be the one meant.",
            ),
            (
                "nothing.zip",
                "nothing.zip holds nothing to open or convert: no .tickwave recording, and no \
                 capture (a Saleae export's .bin files, a sigrok .sr file, or a .vcd or .csv \
                 file).",
            ),
        ] {
            assert_eq!(
                unzip(&zip(name), spools.path()).err().as_deref(),
                Some(says)
            );
        }
        let notes = spools.path().join("notes.zip");
        fs::write(&notes, "not a zip").unwrap();
        let said = unzip(&notes, spools.path()).unwrap_err();
        assert!(
            said.starts_with(
                "notes.zip couldn't be unzipped: it isn't a zip archive tickwave can read: "
            ),
            "{said}"
        );
        assert_eq!(spooled(spools.path()), ["notes.zip"]);
    }

    /// A zip whose files state more than `Limits` lets unzip, a bomb, is refused before anything
    /// is unzipped: no spool file is made.
    #[test]
    fn a_zip_bomb_is_refused_before_anything_is_unzipped() {
        // The recording's stated size: 4 GiB less 64 KiB, which with the sidecar's 252 bytes is
        // what the zip states it unzips to.
        let (dir, bomb) = stating(0, 0xffff_0000, "bomb.zip");
        let spools = dir.path().join("spools");
        assert_eq!(
            unzip(&bomb, &spools).err().as_deref(),
            Some(
                "bomb.zip couldn't be unzipped: its files would take 4294902012 bytes unzipped, \
                 more than the 1073741824 tickwave unzips."
            )
        );
        assert!(!spools.exists(), "{:?}", spooled(&spools));
    }

    /// `deflated.zip` with the stated size of its file at `index` set to `size`, as `name` in a
    /// folder of its own.
    fn stating(index: usize, size: u32, name: &str) -> (tempfile::TempDir, PathBuf) {
        let mut bytes = fs::read(zip("deflated.zip")).unwrap();
        let central = (0..bytes.len() - 4)
            .filter(|&i| bytes[i..i + 4] == *b"PK\x01\x02")
            .nth(index)
            .unwrap();
        bytes[central + 24..central + 28].copy_from_slice(&size.to_le_bytes());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        (dir, path)
    }

    /// A deflated recording that unzips to less than the zip states is refused, as the Open
    /// page's unzip worker refuses it, and leaves no spool file.
    #[test]
    fn a_recording_that_unzips_short_is_refused() {
        let size = fs::metadata(fixtures().join("identify-swd.tickwave"))
            .unwrap()
            .len() as u32;
        let (dir, path) = stating(0, size + 1000, "short.zip");
        let spools = dir.path().join("spools");
        let said = format!(
            "short.zip couldn't be unzipped: identify-swd.tickwave unzipped to {size} bytes, not \
             the {} the zip states.",
            size + 1000
        );
        assert_eq!(unzip(&path, &spools).err(), Some(said));
        assert_eq!(spooled(&spools), Vec::<String>::new());
    }

    /// A zip's sidecar files are read into memory only up to what a sidecar holds, from the
    /// sizes the zip states, before any is unzipped.
    #[test]
    fn a_zips_sidecar_past_what_a_sidecar_holds_is_refused() {
        let (dir, path) = stating(1, MAX_BUNDLE as u32 + 1, "big.zip");
        assert_eq!(
            unzip(&path, &dir.path().join("spools")).err().as_deref(),
            Some(
                "big.zip couldn't be unzipped: its sidecar files take more than the 64 MiB a sidecar holds."
            )
        );
    }

    /// A stored file's bytes are its own: a read past its end is refused, not taken from the zip's
    /// next file.
    #[test]
    fn a_stored_file_reads_only_its_own_bytes() {
        let spools = tempfile::tempdir().unwrap();
        let items = unzip(&zip("stored.zip"), spools.path()).unwrap();
        let bytes = items[0].source().unwrap().bytes().unwrap();
        let size = bytes.size().unwrap();
        assert_eq!(
            size,
            fs::metadata(fixtures().join("identify-swd.tickwave"))
                .unwrap()
                .len()
        );
        let mut one = [0];
        bytes.read_at(size - 1, &mut one).unwrap();
        let err = bytes.read_at(size, &mut one).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
        let mut two = [0; 2];
        let err = bytes.read_at(size - 1, &mut two).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
    }

    /// Save has a place of its own for a sidecar read from disk and for none read beside a local
    /// recording; not for one read from a zip or by an address, one that couldn't be read, or
    /// none beside a zip's file.
    #[test]
    fn save_has_a_place_for_a_sidecar_on_disk_or_beside_a_local_file() {
        let dir = tempfile::tempdir().unwrap();
        let toml = dir.path().join("r.annotations.toml");
        fs::write(&toml, "format = \"tickwave-annotations/1\"\n").unwrap();
        let local = Source::File(dir.path().join("r.tickwave"));
        let spools = tempfile::tempdir().unwrap();
        let zipped = unzip(&zip("deflated.zip"), spools.path()).unwrap()[0]
            .source()
            .unwrap();
        let read = || {
            Hand::Read(Arc::new(Sidecar {
                path: "r.annotations.toml".into(),
                hand: String::new(),
                files: Vec::new(),
            }))
        };
        let unread = || Hand::Unread {
            path: "https://e.org/r.annotations.toml".into(),
            why: "gone".into(),
        };
        for (hand, source, placed) in [
            (Some(Hand::Path(toml.clone())), &zipped, true),
            (None, &local, true),
            (None, &Source::File(dir.path().join("other.tickwave")), true),
            (Some(read()), &local, false),
            (Some(unread()), &local, false),
            (None, &zipped, false),
        ] {
            let what = format!("{hand:?} for {source:?}");
            assert_eq!(Hand::load(hand, source).placed, placed, "{what}");
        }
    }

    /// A recording bundled with a sidecar from a zip, stored or deflated, is the one bundled from
    /// the file the zip was made from.
    #[test]
    fn a_zipped_recording_bundles_as_its_file_does() {
        let file = Source::File(fixtures().join("identify-swd.tickwave"));
        let id = crate::annotation_bundle::footer(&*file.bytes().unwrap())
            .unwrap()
            .header
            .content_id;
        let files = BTreeMap::from([(
            "annotations.toml".to_owned(),
            format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n"),
        )]);
        let dir = tempfile::tempdir().unwrap();
        let from_file = dir.path().join("file.tickwave");
        crate::annotation_bundle::write(&file, &from_file, id, Some(files.clone().into()), false)
            .unwrap();
        let bundled = fs::read(&from_file).unwrap();
        for name in ["stored.zip", "deflated.zip"] {
            let items = unzip(&zip(name), dir.path()).unwrap();
            let out = dir.path().join(name).with_extension("tickwave");
            let source = items[0].source().unwrap();
            crate::annotation_bundle::write(&source, &out, id, Some(files.clone().into()), false)
                .unwrap();
            assert!(fs::read(&out).unwrap() == bundled, "{name}");
        }
    }
}
