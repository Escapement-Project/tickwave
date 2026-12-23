//! How tickwave's programs write a file whole.
//!
//! [`Staged`] holds the new contents in a file of its own beside the destination and moves it there
//! once they are all written. So the destination holds its old bytes or the new ones, whole, at
//! every moment and after a power cut. No other file is changed, and of two writers at once the
//! last to finish wins.

use std::fs::{self, File, Metadata};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;

/// Writes `contents` to `path`, over the file there if there is one. On an error `path` is as it
/// was.
pub fn write(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut staged = Staged::replacing(path)?;
    staged.file().write_all(contents)?;
    staged.place()
}

/// A destination's new contents, in a file of their own beside it until [`place`](Self::place)
/// moves them there. Dropped before that, the file goes and the destination is as it was. A process
/// killed meanwhile leaves it, named `tickwave-<random>.partial`.
#[derive(Debug)]
pub struct Staged {
    file: NamedTempFile,
    to: PathBuf,
    /// The file `to` replaces, as it was when this began.
    old: Option<Metadata>,
    /// Whether a file at `to` refuses this one.
    new: bool,
}

impl Staged {
    /// For `path`, whether or not there is a file. A link there stays one, and the file it leads to
    /// is replaced. A file replaced keeps its permissions, and its owner and group where the system
    /// lets this user give them; its access control list, extended attributes and other hard links
    /// aren't kept. A new file gets the permissions the umask leaves.
    pub fn replacing(path: &Path) -> io::Result<Self> {
        let to = followed(path)?;
        let old = match fs::metadata(&to) {
            Ok(old) if old.is_file() => Some(old),
            Ok(_) => return Err(io::Error::other("something other than a file is there")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Self::beside(to, old, false)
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

    fn beside(to: PathBuf, old: Option<Metadata>, new: bool) -> io::Result<Self> {
        let folder = folder_of(&to);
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
            Ok(file) => Ok(Self { file, to, old, new }),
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

    /// Puts the contents at the destination. On an error the destination is as it was. On Windows,
    /// some filesystems can't replace a file that a program has open, and that is an error too.
    pub fn place(self) -> io::Result<()> {
        let Self { file, to, old, new } = self;
        if let Some(old) = old {
            keep_access(file.as_file(), &old)?;
        }
        file.as_file().sync_all()?;
        let mut file = file.into_temp_path();
        if new {
            file.persist_noclobber(&to).map_err(|e| e.error)?;
        } else {
            // Not `persist`, which on Windows never tries the rename that replaces an open file.
            fs::rename(&file, &to)?;
            file.disable_cleanup(true);
        }
        sync_folder(folder_of(&to));
        Ok(())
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

/// Gives `file` the permissions of `old`, and its owner and group where the system lets this user.
fn keep_access(file: &File, old: &Metadata) -> io::Result<()> {
    // The group on its own, as a user may give a file to a group of theirs and to no other user.
    // Before the permissions, some of which a change of owner clears.
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, fchown};
        let _ = fchown(file, None, Some(old.gid()));
        let _ = fchown(file, Some(old.uid()), None);
    }
    file.set_permissions(old.permissions())
}

/// The file `path` leads to through any links, whether or not it is there.
fn followed(path: &Path) -> io::Result<PathBuf> {
    let mut path = path.to_owned();
    for _ in 0..40 {
        match fs::symlink_metadata(&path) {
            Ok(m) if m.file_type().is_symlink() => {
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

/// Makes a move within `folder` last through a power cut. Some network mounts can't. The file is in
/// place by then, and a power cut leaves it or the old one, whole, so that is no error.
fn sync_folder(folder: &Path) {
    #[cfg(unix)]
    let _ = File::open(folder).and_then(|folder| folder.sync_all());
    #[cfg(not(unix))]
    let _ = folder;
}
