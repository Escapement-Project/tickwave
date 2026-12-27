//! The ends on Unix: a socket for each viewer, in a folder only its user can enter.

use std::fs::{self, DirBuilder, File, Permissions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nix::errno::Errno;
use nix::fcntl::{Flock, FlockArg};
use nix::sys::signal::kill;
use nix::sys::socket::{AddressFamily, SockFlag, SockType, UnixAddr, connect, socket};
use nix::unistd::{Pid, Uid, User};

use crate::ask::CantLook;
use crate::listen::CantListen;
use crate::places::{Places, Way};

/// How long a viewer waits for another that is starting.
const STARTING_WITHIN: Duration = Duration::from_secs(1);

pub(crate) fn places() -> Vec<PathBuf> {
    let me = Uid::effective();
    let home = User::from_uid(me).ok().flatten().map(|user| user.dir);
    let mut places = Vec::new();
    if cfg!(target_os = "macos") {
        places.extend(home.map(|home| home.join("Library/Application Support/tickwave/viewing")));
    } else {
        // The user's own, gone as they log out. A system without it has the home's.
        places.push(PathBuf::from(format!("/run/user/{me}/tickwave/viewing")));
        places.extend(home.map(|home| home.join(".local/state/tickwave/viewing")));
    }
    places
}

/// How the names of the sockets for `way` end.
fn end(way: Way) -> &'static str {
    match way {
        Way::Viewing => ".sock",
        Way::Open => ".open",
    }
}

/// The socket a viewer listens on.
pub(crate) struct Door {
    socket: UnixListener,
    path: PathBuf,
}

impl Door {
    pub fn open(places: &Places, way: Way) -> Result<Self, CantListen> {
        let mut why = Vec::new();
        for folder in &places.0 {
            match Self::open_in(folder, way) {
                Ok(door) => return Ok(door),
                Err(e) => why.push(format!("{}: {e}", folder.display())),
            }
        }
        if why.is_empty() {
            why.push("the system has no home folder for this user".into());
        }
        Err(CantListen(why.join("; ")))
    }

    fn open_in(folder: &Path, way: Way) -> io::Result<Self> {
        make_own(folder)?;
        // Held until the socket listens: between its name's coming and its listening it looks dead.
        let lock = lock(folder)?;
        if lock.is_some() {
            sweep(folder, way)?;
        }
        let mut random = [0; 4];
        getrandom::fill(&mut random).map_err(io::Error::other)?;
        let name = format!(
            "{}-{:08x}{}",
            std::process::id(),
            u32::from_ne_bytes(random),
            end(way)
        );
        let path = folder.join(name);
        let socket = UnixListener::bind(&path)?;
        let door = Self { socket, path };
        fs::set_permissions(&door.path, Permissions::from_mode(0o600)).inspect_err(|_| {
            door.close();
        })?;
        Ok(door)
    }

    /// The next asker; None where it isn't this user.
    pub fn accept(&self) -> io::Result<Option<Stream>> {
        let (stream, _) = self.socket.accept()?;
        Ok(own_peer(&stream)?.then_some(Stream(stream)))
    }

    /// An asker that asks nothing, for a thread waiting in `accept`.
    pub fn knock(&self) {
        let _ = connect_to(&self.path);
    }

    pub fn close(&self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Makes `folder` this user's own, with no other let in. The folder two up from it must be there and
/// be theirs already where it's the system's to make, as `/run/user/<uid>` is.
fn make_own(folder: &Path) -> io::Result<()> {
    let me = Uid::effective().as_raw();
    let mine = |path: &Path| -> io::Result<()> {
        let meta = fs::symlink_metadata(path)?;
        match meta.is_dir() && meta.uid() == me {
            true => Ok(()),
            false => Err(io::Error::other("it isn't a folder of this user's own")),
        }
    };
    if let Some(base) = folder.ancestors().nth(2)
        && folder.starts_with("/run/user")
    {
        mine(base)?;
    }
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    mine(folder)?;
    fs::set_permissions(folder, Permissions::from_mode(0o700))
}

/// The lock on `folder` that a viewer starting holds. None where another held it all along: then
/// nothing is swept.
fn lock(folder: &Path) -> io::Result<Option<Flock<File>>> {
    let until = Instant::now() + STARTING_WITHIN;
    let mut file = File::open(folder)?;
    loop {
        match Flock::lock(file, FlockArg::LockExclusiveNonblock) {
            Ok(lock) => return Ok(Some(lock)),
            Err((_, Errno::EWOULDBLOCK)) if Instant::now() >= until => return Ok(None),
            Err((back, Errno::EWOULDBLOCK | Errno::EINTR)) => file = back,
            // A network's file system may lock no folder.
            Err(_) => return Ok(None),
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Removes the sockets for `way` in `folder` of viewers that died: nobody listens on one, and its
/// process is gone. Either alone isn't enough, as a viewer in a container has a process this one
/// can't see.
fn sweep(folder: &Path, way: Way) -> io::Result<()> {
    for found in sockets(folder, way)? {
        let gone = (found.pid)
            .and_then(|pid| i32::try_from(pid).ok())
            .is_some_and(|pid| kill(Pid::from_raw(pid), None) == Err(Errno::ESRCH));
        if gone && matches!(connect_to(&found.path), Err(Errno::ECONNREFUSED)) {
            let _ = fs::remove_file(&found.path);
        }
    }
    Ok(())
}

/// A socket found, and the process its name gives.
pub(crate) struct Knocker {
    pub pid: Option<u32>,
    path: PathBuf,
}

/// What came of connecting.
pub(crate) enum Connected {
    To(Stream),
    /// Nobody listens: the viewer died, or closed since.
    Nobody,
}

impl Knocker {
    pub fn name(&self) -> String {
        self.path.display().to_string()
    }

    pub fn connect(&self, until: Instant) -> io::Result<Connected> {
        loop {
            match connect_to(&self.path) {
                Ok(stream) => {
                    if !own_peer(&stream)? {
                        return Err(io::Error::other("another user listens there"));
                    }
                    stream.set_nonblocking(false)?;
                    return Ok(Connected::To(Stream(stream)));
                }
                Err(Errno::ECONNREFUSED | Errno::ENOENT) => return Ok(Connected::Nobody),
                // As many wait already as it lets wait.
                Err(Errno::EAGAIN) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(Errno::EAGAIN) => return Err(io::ErrorKind::TimedOut.into()),
                Err(e) => return Err(e.into()),
            }
        }
    }
}

/// The sockets for `way` in `folder`, by their names.
fn sockets(folder: &Path, way: Way) -> io::Result<Vec<Knocker>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let pid = name
            .to_str()
            .and_then(|name| name.strip_suffix(end(way))?.split_once('-'))
            .and_then(|(pid, _)| pid.parse().ok())
            .filter(|&pid| pid != 0);
        if pid.is_some() && entry.file_type().is_ok_and(|t| t.is_socket()) {
            let path = entry.path();
            found.push(Knocker { pid, path });
        }
    }
    Ok(found)
}

/// Whether this program may make a socket: a sandbox that keeps programs off local sockets refuses
/// one here, and may show the folder as it is.
pub(crate) fn may_ask() -> Result<(), CantLook> {
    match local_socket() {
        Ok(_) => Ok(()),
        Err(e) => Err(CantLook::new("making a local socket", &e.into())),
    }
}

/// Every socket for `way` in `places`. A place that isn't there has none.
pub(crate) fn doors(places: &Places, way: Way) -> Result<Vec<Knocker>, CantLook> {
    let mut found = Vec::new();
    for folder in &places.0 {
        match sockets(folder, way) {
            Ok(more) => found.extend(more),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                let doing = format!("looking in {}", folder.display());
                return Err(CantLook::new(&doing, &e));
            }
        }
    }
    Ok(found)
}

fn local_socket() -> Result<OwnedFd, Errno> {
    socket(
        AddressFamily::Unix,
        SockType::Stream,
        SockFlag::empty(),
        None,
    )
}

fn errno(e: &io::Error) -> Errno {
    Errno::from_raw(e.raw_os_error().unwrap_or(0))
}

/// Connects to the socket at `path` without waiting.
fn connect_to(path: &Path) -> Result<UnixStream, Errno> {
    let stream = UnixStream::from(local_socket()?);
    stream.set_nonblocking(true).map_err(|e| errno(&e))?;
    connect(stream.as_raw_fd(), &UnixAddr::new(path)?)?;
    Ok(stream)
}

/// Whether this user is at the other end. The folder keeps others out already, but not root.
fn own_peer(stream: &UnixStream) -> io::Result<bool> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let uid = {
        use nix::sys::socket::{getsockopt, sockopt::PeerCredentials};
        getsockopt(stream, PeerCredentials)?.uid()
    };
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let uid = nix::unistd::getpeereid(stream)?.0.as_raw();
    Ok(uid == Uid::effective().as_raw())
}

/// A connection, whose reads and writes wait until `wait_until` says.
pub(crate) struct Stream(UnixStream);

impl Stream {
    /// The next read or write waits no later than `until`; an error where that has passed.
    pub fn wait_until(&self, until: Instant) -> io::Result<()> {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let set = (self.0.set_read_timeout(Some(left)))
            .and_then(|()| self.0.set_write_timeout(Some(left)));
        match set {
            // macOS sets nothing on a socket whose other end has closed. Neither a read nor a write
            // waits there, and what was written before is still to be read.
            Err(e) if cfg!(target_vendor = "apple") && errno(&e) == Errno::EINVAL => Ok(()),
            set => set,
        }
    }

    /// What was written stays for the asker to read once this end is closed.
    pub fn taken(&mut self, _until: Instant) {}
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_end_wrote_before_it_closed_is_still_read() {
        let (mut viewer, asker) = UnixStream::pair().unwrap();
        viewer.write_all(b"an answer").unwrap();
        drop(viewer);
        let mut asker = Stream(asker);
        let mut read = Vec::new();
        for _ in 0..2 {
            (asker.wait_until(Instant::now() + Duration::from_secs(5))).unwrap();
            let mut part = [0; 32];
            let n = asker.read(&mut part).unwrap();
            read.extend_from_slice(&part[..n]);
        }
        assert_eq!(read, b"an answer");
    }
}
