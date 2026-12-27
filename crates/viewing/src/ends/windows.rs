//! The ends on Windows: a named pipe for each viewer and each thing it hears there, which only its
//! user can open. Its name gives the user and a number, the first no other viewer has. The system
//! takes it away with the process, so no dead one stays.

use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED,
    ERROR_SUCCESS, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
    SDDL_REVISION_1, SE_KERNEL_OBJECT,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_NOWAIT, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, SetNamedPipeHandleState, WaitNamedPipeW,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use crate::ask::CantLook;
use crate::listen::{ASKERS, CantListen};
use crate::places::{Places, Way};

/// The numbers a viewer's pipe may have, and so the most viewers that can be asked.
const NUMBERS: u32 = 64;
/// The bytes a pipe holds each way until the other end reads them.
const HELD: u32 = 64 << 10;
/// How often an end that can't go on looks again.
const AGAIN: Duration = Duration::from_millis(1);

/// The start of the pipes' names, as a path whose last part is that.
pub(crate) fn places() -> Vec<PathBuf> {
    let name = my_sid().map(|sid| PathBuf::from(format!("tickwave-viewing-{sid}")));
    name.into_iter().collect()
}

/// The pipe for `way` numbered `number` of the user `place` names.
fn pipe(place: &Path, way: Way, number: u32) -> PathBuf {
    let name = place.file_name().unwrap_or_default().to_string_lossy();
    let way = match way {
        Way::Viewing => "",
        Way::Open => "-open",
    };
    PathBuf::from(format!(r"\\.\pipe\{name}{way}-{number}"))
}

/// The pipe a viewer listens on: an instance of it for each asker answered at once.
pub(crate) struct Door {
    path: PathBuf,
    /// Those no asker is at, each with the thread that takes it until it's done.
    free: Mutex<Vec<File>>,
}

impl Door {
    pub fn open(places: &Places, way: Way) -> Result<Self, CantListen> {
        let place = (places.0.first())
            .ok_or_else(|| CantListen("the system didn't say which user this is".into()))?;
        let mut why = None;
        for number in 0..NUMBERS {
            let path = pipe(place, way, number);
            match Self::open_at(&path) {
                Ok(door) => return Ok(door),
                // Another viewer has it, or another user made one of its name.
                Err(e) => why = Some(format!("{}: {e}", path.display())),
            }
        }
        Err(CantListen(why.unwrap_or_default()))
    }

    fn open_at(path: &Path) -> io::Result<Self> {
        let sid = my_sid()?;
        let instances = (0..ASKERS).map(|i| instance(path.as_os_str(), &sid, i == 0));
        Ok(Self {
            free: Mutex::new(instances.collect::<io::Result<_>>()?),
            path: path.to_owned(),
        })
    }

    /// The next asker. The pipe lets no other user open it.
    pub fn accept(&self) -> io::Result<Option<Stream<'_>>> {
        let pipe = self.lock().pop();
        // One is there for each thread that calls this.
        let pipe = pipe.ok_or_else(|| io::Error::other("no instance of the pipe is free"))?;
        // SAFETY: `pipe` is a pipe's server end, made without overlapped I/O.
        let connected = unsafe { ConnectNamedPipe(pipe.as_raw_handle(), ptr::null_mut()) };
        let stream = Stream {
            pipe: Some(pipe),
            of: Some(self),
        };
        let error = io::Error::last_os_error();
        if connected == 0 && error.raw_os_error() != Some(ERROR_PIPE_CONNECTED as i32) {
            // Among these, an asker that came and went.
            return match error.raw_os_error() == Some(ERROR_NO_DATA as i32) {
                true => Ok(None),
                false => Err(error),
            };
        }
        stream.set_waits(false)?;
        Ok(Some(stream))
    }

    /// An asker that asks nothing, for a thread waiting in `accept`.
    pub fn knock(&self) {
        let _ = connect_to(&self.path);
    }

    /// The pipe goes with its last instance.
    pub fn close(&self) {}

    fn lock(&self) -> MutexGuard<'_, Vec<File>> {
        self.free.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// An instance of the pipe `path`, which `sid` owns and no other may open. The `first` fails where a
/// pipe of that name is there already.
fn instance(path: &OsStr, sid: &str, first: bool) -> io::Result<File> {
    let owned = Descriptor::read(&format!("O:{sid}D:P(A;;GA;;;{sid})"))?;
    let security = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: owned.0,
        bInheritHandle: 0,
    };
    let first = match first {
        true => FILE_FLAG_FIRST_PIPE_INSTANCE,
        false => 0,
    };
    // SAFETY: the name ends in a zero, and the descriptor outlives the call.
    let pipe = unsafe {
        CreateNamedPipeW(
            wide(path).as_ptr(),
            PIPE_ACCESS_DUPLEX | first,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            ASKERS as u32,
            HELD,
            HELD,
            0,
            &security,
        )
    };
    if pipe == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle is new, and nothing else holds it.
    Ok(File::from(unsafe { OwnedHandle::from_raw_handle(pipe) }))
}

/// A pipe found. Its name doesn't give its process.
pub(crate) struct Knocker {
    pub pid: Option<u32>,
    path: PathBuf,
}

/// What came of connecting.
pub(crate) enum Connected {
    To(Stream<'static>),
    /// Nobody listens: the viewer closed since.
    Nobody,
}

impl Knocker {
    pub fn name(&self) -> String {
        self.path.display().to_string()
    }

    pub fn connect(&self, until: Instant) -> io::Result<Connected> {
        loop {
            let error = match connect_to(&self.path) {
                Ok(pipe) => {
                    // Another user can make a pipe of this name, but not one this user owns.
                    if owner(pipe.as_raw_handle())? != my_sid()? {
                        return Err(io::Error::other("another user listens there"));
                    }
                    let pipe = Some(pipe);
                    let stream = Stream { pipe, of: None };
                    stream.set_waits(false)?;
                    return Ok(Connected::To(stream));
                }
                Err(error) => error,
            };
            match error.raw_os_error() {
                _ if error.kind() == io::ErrorKind::NotFound => return Ok(Connected::Nobody),
                // Every instance has an asker.
                Some(code) if code == ERROR_PIPE_BUSY as i32 => {
                    if Instant::now() >= until {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    std::thread::sleep(10 * AGAIN);
                }
                _ => return Err(error),
            }
        }
    }
}

/// Opens the pipe, letting whoever made it learn who this is and nothing more.
fn connect_to(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(path)
}

/// Whether this program may look is what `doors` finds.
pub(crate) fn may_ask() -> Result<(), CantLook> {
    Ok(())
}

/// Every viewer's pipe for `way` of this user's.
pub(crate) fn doors(places: &Places, way: Way) -> Result<Vec<Knocker>, CantLook> {
    let place = (places.0.first()).ok_or_else(|| CantLook {
        what: "asking the system which user this is failed".into(),
        refused: false,
    })?;
    let mut found = Vec::new();
    for number in 0..NUMBERS {
        let path = pipe(place, way, number);
        // SAFETY: the name ends in a zero.
        let free = unsafe { WaitNamedPipeW(wide(path.as_os_str()).as_ptr(), 1) };
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            // One with no instance free is there too: the wait for one ran out.
            _ if free != 0 || error.kind() == io::ErrorKind::TimedOut => {}
            Some(code) if code == ERROR_FILE_NOT_FOUND as i32 => continue,
            _ => {
                let doing = format!("looking for {}", path.display());
                return Err(CantLook::new(&doing, &error));
            }
        }
        found.push(Knocker { pid: None, path });
    }
    Ok(found)
}

/// A connection. Its reads and writes don't wait: one that can't go on waits a moment and fails
/// with `WouldBlock`, for the caller to look at the time.
pub(crate) struct Stream<'a> {
    pipe: Option<File>,
    /// The listener's, where the pipe goes back once this is done.
    of: Option<&'a Door>,
}

impl Stream<'_> {
    fn pipe(&self) -> io::Result<&File> {
        (self.pipe.as_ref()).ok_or_else(|| io::ErrorKind::NotConnected.into())
    }

    fn set_waits(&self, waits: bool) -> io::Result<()> {
        let mode = PIPE_READMODE_BYTE
            | match waits {
                true => PIPE_WAIT,
                false => PIPE_NOWAIT,
            };
        // SAFETY: the handle is a pipe's, and `mode` outlives the call.
        let set = unsafe {
            SetNamedPipeHandleState(
                self.pipe()?.as_raw_handle(),
                &mode,
                ptr::null(),
                ptr::null(),
            )
        };
        match set {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    }

    /// The next read or write waits no later than `until`; an error where that has passed.
    pub fn wait_until(&self, until: Instant) -> io::Result<()> {
        match Instant::now() < until {
            true => Ok(()),
            false => Err(io::ErrorKind::TimedOut.into()),
        }
    }

    /// Waits for the asker to have read what was written and closed its end, as what it hasn't read
    /// goes when this end closes.
    pub fn taken(&mut self, until: Instant) {
        let mut rest = [0; 64];
        while Instant::now() < until {
            match self.read(&mut rest) {
                Ok(0) => return,
                Err(e) if e.kind() != io::ErrorKind::WouldBlock => return,
                _ => {}
            }
        }
    }
}

impl Read for Stream<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut read = 0;
        // `File` reads an empty pipe as one that closed: the two have an error each here.
        // SAFETY: the system writes at most the bytes `buf` has.
        let done = unsafe {
            ReadFile(
                self.pipe()?.as_raw_handle(),
                buf.as_mut_ptr(),
                u32::try_from(buf.len()).unwrap_or(u32::MAX),
                &mut read,
                ptr::null_mut(),
            )
        };
        if done != 0 {
            return Ok(read as usize);
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error().map(|code| code as u32) {
            Some(ERROR_NO_DATA) => {
                std::thread::sleep(AGAIN);
                Err(io::ErrorKind::WouldBlock.into())
            }
            Some(ERROR_BROKEN_PIPE) => Ok(0),
            _ => Err(error),
        }
    }
}

impl Write for Stream<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // A pipe with no room for the whole of a write may take none of it.
        let some = &buf[..buf.len().min(HELD as usize / 4)];
        match self.pipe()?.write(some)? {
            0 => {
                std::thread::sleep(AGAIN);
                Err(io::ErrorKind::WouldBlock.into())
            }
            n => Ok(n),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Stream<'_> {
    fn drop(&mut self) {
        let Some(of) = self.of else { return };
        let _ = self.set_waits(true);
        if let Some(pipe) = self.pipe.take() {
            // SAFETY: `pipe` is a pipe's server end.
            unsafe { DisconnectNamedPipe(pipe.as_raw_handle()) };
            of.lock().push(pipe);
        }
    }
}

/// The user this program runs as.
fn my_sid() -> io::Result<String> {
    let mut token = ptr::null_mut();
    // SAFETY: the process handle is this process's own and needs no closing.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle is new, and nothing else holds it.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    // A `TOKEN_USER` and the SID it points to, 68 bytes at the longest, aligned for the first.
    let mut user = [0u64; 32];
    let mut length = 0;
    // SAFETY: the system writes at most the bytes `user` has.
    let read = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            user.as_mut_ptr().cast(),
            size_of_val(&user) as u32,
            &mut length,
        )
    };
    if read == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call filled `user` with a `TOKEN_USER`, whose SID lies in it.
    unsafe { sid_text((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid) }
}

/// The user that owns the pipe `handle` is open on.
fn owner(handle: RawHandle) -> io::Result<String> {
    let mut sid = ptr::null_mut();
    let mut held = ptr::null_mut();
    // SAFETY: `sid` points into `held`, which `Descriptor` frees after it is read.
    unsafe {
        let error = GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut sid,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut held,
        );
        let _held = Descriptor(held);
        match error {
            ERROR_SUCCESS => sid_text(sid),
            error => Err(io::Error::from_raw_os_error(error as i32)),
        }
    }
}

/// `sid` as text, `S-1-5-21-…`.
///
/// # Safety
///
/// `sid` points to a SID.
unsafe fn sid_text(sid: PSID) -> io::Result<String> {
    let mut text = ptr::null_mut();
    // SAFETY: the caller's; the text is the system's until it's freed here, and ends in a zero.
    unsafe {
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let length = (0..).take_while(|&i| *text.add(i) != 0).count();
        let owned = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(owned)
    }
}

/// A security descriptor the system allocated.
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    fn read(text: &str) -> io::Result<Self> {
        let mut descriptor = ptr::null_mut();
        // SAFETY: the text ends in a zero, and the system allocates what it writes a pointer to.
        let read = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide(OsStr::new(text)).as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                ptr::null_mut(),
            )
        };
        match read {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(Self(descriptor)),
        }
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: the system allocated it, or it's null, which this takes.
        unsafe { LocalFree(self.0) };
    }
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}
