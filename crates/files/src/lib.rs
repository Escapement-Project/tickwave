//! How tickwave's programs write a file whole.
//!
//! [`Staged`] holds the new contents in a file of its own beside the destination and moves it there
//! once they are all written. So the destination holds its old bytes or the new ones, whole, at
//! every moment and after a power cut. No other file is changed, and of two writers at once the
//! last to finish wins. A file this user may not write is refused, and so is anything that isn't a
//! file, such as a pipe or `/dev/stdout`.

use std::fs::{self, File, Metadata, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tempfile::NamedTempFile;

/// Writes `contents` to `path`, over the file there if there is one. On an error `path` is as it
/// was.
pub fn write(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut staged = Staged::replacing(path)?;
    staged.file().write_all(contents)?;
    staged.place()
}

/// Whether [`Staged::replacing`] takes `path`: for a command to ask before long work.
pub fn check(path: &Path) -> io::Result<()> {
    Staged::replacing(path).map(drop)
}

/// Whether `a` and `b` are one file, by whatever names. A path with nothing there is none. Neither is
/// opened, which would wait on a pipe.
pub fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    let of = |path: &Path| fs::metadata(path).map(|meta| id(&meta));
    #[cfg(not(unix))]
    let of = |path: &Path| fs::canonicalize(path);
    matches!((of(a), of(b)), (Ok(a), Ok(b)) if a == b)
}

#[cfg(unix)]
fn id(meta: &Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino())
}

/// A file as it was once opened, to tell whether it's still the one there.
#[derive(Debug)]
pub struct Original {
    /// Held open, so that no other file takes its number. Elsewhere that could keep it from being
    /// replaced.
    #[cfg(unix)]
    _file: File,
    was: Metadata,
}

impl Original {
    pub fn of(file: &File) -> io::Result<Self> {
        Ok(Self {
            #[cfg(unix)]
            _file: file.try_clone()?,
            was: file.metadata()?,
        })
    }

    /// Whether `path` still leads to this file, and nothing has been written to it since.
    pub fn still_at(&self, path: &Path) -> io::Result<bool> {
        let now = match fs::metadata(path) {
            Ok(now) => now,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        #[cfg(unix)]
        if id(&now) != id(&self.was) {
            return Ok(false);
        }
        // Elsewhere another file is told by these alone.
        let written = |meta: &Metadata| (meta.len(), meta.modified().ok());
        Ok(written(&now) == written(&self.was))
    }
}

/// A destination's new contents, in a file of their own beside it until [`place`](Self::place)
/// moves them there. Dropped before that, the file goes and the destination is as it was. A process
/// killed meanwhile leaves it, named `tickwave-<random>.partial`, unless it calls
/// [`remove_unfinished`] first.
#[derive(Debug)]
pub struct Staged {
    file: NamedTempFile,
    listed: Listed,
    to: PathBuf,
    /// The file `to` replaces, as it was when this began.
    old: Option<Old>,
    /// Whether a file at `to` refuses this one.
    new: bool,
}

/// Where each `Staged` of this process holds its contents.
static UNFINISHED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn unfinished() -> MutexGuard<'static, Vec<PathBuf>> {
    UNFINISHED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A path in `UNFINISHED`, until this is dropped.
#[derive(Debug)]
struct Listed(PathBuf);

impl Drop for Listed {
    fn drop(&mut self) {
        unfinished().retain(|path| *path != self.0);
    }
}

/// Removes the file of every [`Staged`], each destination left as it was: for a program to call as
/// it is told to end, from a thread of its own, and then to end. From here on, a thread that begins
/// or finishes a `Staged` waits for that end.
pub fn remove_unfinished() {
    let unfinished = unfinished();
    for path in &*unfinished {
        let _ = fs::remove_file(path);
    }
    std::mem::forget(unfinished);
}

/// Who may read and write a file.
#[derive(Debug)]
struct Old {
    meta: Metadata,
    /// Its access control list, as Linux stores one.
    #[cfg(target_os = "linux")]
    list: Option<Vec<u8>>,
}

impl Staged {
    /// For `path`, whether or not there is a file. A link there stays one, and the file it leads to
    /// is replaced. A file replaced keeps its permissions, and its owner, its group and on Linux its
    /// access control list where the system lets this user give them. Where it doesn't, the new file
    /// lets in nobody the old one didn't. Extended attributes and other hard links aren't kept. A
    /// new file gets the permissions the umask leaves.
    ///
    /// A pipe, a terminal or another stream is an `InvalidInput` error, under a name such as
    /// `/dev/stdout` too, whatever that is redirected to.
    pub fn replacing(path: &Path) -> io::Result<Self> {
        let to = followed(path)?;
        let meta = match fs::metadata(&to) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Self::beside(to, None, false),
            Err(e) => return Err(e),
        };
        if meta.is_dir() {
            return Err(io::Error::new(io::ErrorKind::IsADirectory, "it's a folder"));
        }
        if !meta.is_file() {
            return Err(stream());
        }
        if protected(&to, &meta) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "you may not write to it. Make it writable first, or write to another file",
            ));
        }
        let old = Old {
            meta,
            #[cfg(target_os = "linux")]
            list: list_of(&to),
        };
        Self::beside(to, Some(old), false)
    }

    /// For a new file at `path`. Anything there already, now or once this is placed, is an
    /// `AlreadyExists` error and stays.
    pub fn creating(path: &Path) -> io::Result<Self> {
        match fs::symlink_metadata(path) {
            Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                Self::beside(path.to_owned(), None, true)
            }
            Err(e) => Err(e),
        }
    }

    fn beside(to: PathBuf, old: Option<Old>, new: bool) -> io::Result<Self> {
        let folder = folder_of(&to);
        // Held until the file is listed, so that `remove_unfinished` misses none.
        let mut unfinished = unfinished();
        let made = tempfile::Builder::new()
            .prefix("tickwave-")
            .suffix(".partial")
            .make_in(folder, |path| {
                let mut options = File::options();
                options.read(true).write(true).create_new(true);
                // Closed to others until it has the old file's permissions.
                #[cfg(unix)]
                if old.is_some() {
                    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
                }
                options.open(path)
            });
        match made {
            Ok(file) => {
                let path = file.path().to_owned();
                unfinished.push(path.clone());
                Ok(Self {
                    file,
                    listed: Listed(path),
                    to,
                    old,
                    new,
                })
            }
            Err(e) => {
                let folder = folder.display();
                let why = match old {
                    Some(_) => format!(
                        "it can't be replaced: its new contents go in a new file beside it first, \
                         and the folder {folder} takes none"
                    ),
                    None => format!("the folder {folder} takes no new file"),
                };
                Err(io::Error::new(e.kind(), format!("{why}: {e}")))
            }
        }
    }

    /// The new contents, to write and to read back.
    pub fn file(&mut self) -> &mut File {
        self.file.as_file_mut()
    }

    /// Where the new contents are until they are placed.
    pub fn path(&self) -> &Path {
        self.file.path()
    }

    /// Whether the destination held a file when this began, which placing the contents replaces.
    pub fn replaces(&self) -> bool {
        self.old.is_some()
    }

    /// Puts the contents at the destination. On an error the destination is as it was. On Windows,
    /// some filesystems can't replace a file that a program has open, and that is an error too.
    pub fn place(self) -> io::Result<()> {
        self.put(None::<fn() -> io::Result<bool>>).map(drop)
    }

    /// `place`, for contents made from what is there: only if `still` says it's still there. It is
    /// asked once the contents are out on the disk, which can take a while, just before they take
    /// the destination's place, and no other `place_if` in that folder comes between the two. Whether
    /// they did.
    pub fn place_if(self, still: impl FnOnce() -> io::Result<bool>) -> io::Result<bool> {
        self.put(Some(still))
    }

    fn put(self, still: Option<impl FnOnce() -> io::Result<bool>>) -> io::Result<bool> {
        let Self {
            file,
            listed: _listed,
            to,
            old,
            new,
        } = self;
        if let Some(old) = &old {
            keep_access(file.as_file(), old)?;
        }
        file.as_file().sync_all()?;
        let (file, mut path) = file.into_parts();
        let _turn;
        if let Some(still) = still {
            _turn = turn(folder_of(&to), TURN_WITHIN)?;
            if !still()? {
                return Ok(false);
            }
        }
        if new {
            path.persist_noclobber(&to).map_err(|e| e.error)?;
        } else {
            // Not `persist`, which on Windows never tries the rename that replaces an open file.
            fs::rename(&path, &to)?;
            path.disable_cleanup(true);
        }
        // The file is in place, and what follows makes that last through a power cut. Some network
        // mounts can't, and a power cut leaves this file or the old one, whole, so it's no error.
        // The file again first: on FAT, where its bytes lie is written only with its new name.
        let _ = file.sync_all();
        #[cfg(unix)]
        let _ = File::open(folder_of(&to)).and_then(|folder| folder.sync_all());
        Ok(true)
    }
}

/// New contents for a file, made from what was there: they take its place only if that still is.
/// Several can be written out before the first takes its place, so a folder that takes no new file
/// refuses them all.
#[derive(Debug)]
pub struct Update(Staged);

impl Update {
    /// `contents` for `path`, where there `was` a file, or for a new one.
    pub fn new(path: &Path, was: bool, contents: &[u8]) -> io::Result<Self> {
        // A link to a file that isn't there is something there to a new file.
        let mut staged = match was || path.is_symlink() {
            true => Staged::replacing(path)?,
            false => Staged::beside(path.to_owned(), None, true)?,
        };
        staged.file().write_all(contents)?;
        Ok(Self(staged))
    }

    /// As [`Staged::place_if`]. A file that has come where there was none is a no too.
    pub fn place_if(self, still: impl FnOnce() -> io::Result<bool>) -> io::Result<bool> {
        match self.0.place_if(still) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
            placed => placed,
        }
    }
}

/// What the file at `path` holds, or None where there is none.
pub fn held(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Write for Staged {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.file().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file().flush()
    }
}

impl Read for Staged {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.file().read(into)
    }
}

impl Seek for Staged {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file().seek(to)
    }
}

/// How long a `place_if` waits for others in its folder, each of which takes a moment.
const TURN_WITHIN: Duration = Duration::from_secs(10);

/// The lock on `folder` that a `place_if` holds as it looks and replaces: the system frees it where the
/// program is killed. None where the system has no locks there, as on some network drives. Then two
/// programs that replace a file at the same moment can both find it as it was, and the last one wins.
fn turn(folder: &Path, within: Duration) -> io::Result<Option<File>> {
    let until = Instant::now() + within;
    loop {
        match try_lock(folder) {
            Ok(lock) => return Ok(Some(lock)),
            Err(TryLockError::Error(_)) => return Ok(None),
            Err(TryLockError::WouldBlock) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(TryLockError::WouldBlock) => {
                let why = format!(
                    "another program has had the folder {} locked for {} s. Try again once it's done",
                    folder.display(),
                    within.as_secs()
                );
                return Err(io::Error::new(io::ErrorKind::TimedOut, why));
            }
        }
    }
}

/// The folder itself is locked, so that no file is left in it.
#[cfg(not(windows))]
fn try_lock(folder: &Path) -> Result<File, TryLockError> {
    let folder = File::open(folder).map_err(TryLockError::Error)?;
    folder.try_lock()?;
    Ok(folder)
}

/// A folder can't be locked here. A file in it that nobody else may open stands for the lock, and the
/// system removes it as this one is closed.
#[cfg(windows)]
fn try_lock(folder: &Path) -> Result<File, TryLockError> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let opened = File::options()
        .write(true)
        .create(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(folder.join("tickwave.lock"));
    opened.map_err(|e| match e.raw_os_error() {
        // Denied while another's is on its way out: this folder has just taken a new file.
        Some(ERROR_SHARING_VIOLATION | ERROR_ACCESS_DENIED) => TryLockError::WouldBlock,
        _ => TryLockError::Error(e),
    })
}

/// Whether this user may not write to the file at `path`. Replacing it needs only its folder's
/// leave, so nothing else would say.
#[cfg(unix)]
fn protected(path: &Path, _: &Metadata) -> bool {
    use rustix::fs::{Access, access};
    use rustix::io::Errno;
    access(path, Access::WRITE_OK)
        .is_err_and(|e| matches!(e, Errno::ACCESS | Errno::PERM | Errno::ROFS))
}

#[cfg(not(unix))]
fn protected(_: &Path, meta: &Metadata) -> bool {
    meta.permissions().readonly()
}

/// Gives `file` the permissions of `old`, and its access control list, owner and group where the
/// system lets this user. Where it doesn't, `file` lets in nobody `old` didn't.
#[cfg(unix)]
fn keep_access(file: &File, old: &Old) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};
    let of = |meta: &Metadata| meta.mode() & 0o7777;
    // The group on its own, as a user may give a file to a group of theirs and to no other user.
    // Before the permissions, some of which a change of owner clears.
    let _ = fchown(file, None, Some(old.meta.gid()));
    let _ = fchown(file, Some(old.meta.uid()), None);
    let given = file.metadata()?;
    let mut mode = of(&old.meta);
    if given.uid() != old.meta.uid() {
        mode &= !0o4000;
    }
    if given.gid() != old.meta.gid() {
        // The new group's members were anybody to the old file.
        mode &= !0o2070 | (mode & 0o007) << 3;
    }
    #[cfg(target_os = "linux")]
    if !keep_list(file, old.list.as_deref()) {
        mode &= !0o070;
    }
    // Not set where it's so already: a mount can give every file to root, and refuse.
    if of(&file.metadata()?) == mode {
        return Ok(());
    }
    file.set_permissions(fs::Permissions::from_mode(mode))
        .map_err(|e| io::Error::new(e.kind(), format!("its permissions can't be kept: {e}")))
}

#[cfg(not(unix))]
fn keep_access(file: &File, old: &Old) -> io::Result<()> {
    file.set_permissions(old.meta.permissions())
}

/// The attribute Linux keeps a file's access control list in.
#[cfg(target_os = "linux")]
const LIST: &str = "system.posix_acl_access";

/// The access control list of the file at `path`; None where it has none.
#[cfg(target_os = "linux")]
fn list_of(path: &Path) -> Option<Vec<u8>> {
    // The most an attribute holds.
    let mut list = vec![0; 1 << 16];
    let len = rustix::fs::getxattr(path, LIST, &mut list[..]).ok()?;
    list.truncate(len);
    Some(list)
}

/// Gives `file` the access control list `list`, or none, as its folder can give a new file one of
/// its own. Whether that is what it has.
#[cfg(target_os = "linux")]
fn keep_list(file: &File, list: Option<&[u8]>) -> bool {
    use rustix::fs::{XattrFlags, fgetxattr_query, fremovexattr, fsetxattr};
    match list {
        Some(list) => fsetxattr(file, LIST, list, XattrFlags::empty()).is_ok(),
        None => fremovexattr(file, LIST).is_ok() || fgetxattr_query(file, LIST).is_err(),
    }
}

fn stream() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "it's a stream or a device, not a file",
    )
}

/// The file `path` leads to through any links, whether or not it is there.
fn followed(path: &Path) -> io::Result<PathBuf> {
    let mut path = path.to_owned();
    for _ in 0..40 {
        match fs::symlink_metadata(&path) {
            Ok(m) if m.file_type().is_symlink() => {
                // `/dev/stdout` and its like lead through /proc, to a file by a name that may no
                // longer be its own, and what was written there before would go.
                #[cfg(target_os = "linux")]
                if rustix::fs::statfs(folder_of(&path))
                    .is_ok_and(|fs| fs.f_type == rustix::fs::PROC_SUPER_MAGIC)
                {
                    return Err(stream());
                }
                let to = fs::read_link(&path)?;
                path = path.parent().unwrap_or(Path::new("")).join(to);
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => return Ok(path),
        }
    }
    Err(io::Error::other("its links lead round in a circle"))
}

fn folder_of(path: &Path) -> &Path {
    match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    }
}
