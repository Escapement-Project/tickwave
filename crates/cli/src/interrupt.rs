//! Ctrl-C, and a system's other ways to end a program: the command ends as it would have, and leaves
//! no unfinished file.

use escapement_tickwave_files::remove_unfinished;

/// Has Ctrl-C, a request to terminate and a closed terminal each remove the files still being
/// written before it ends the process. The status is the one the system gives a program that does
/// nothing about them. One that the program that started this had it ignore, as `nohup` does, stays
/// ignored.
#[cfg(unix)]
pub fn watch() {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    use signal_hook::iterator::Signals;
    use signal_hook::low_level::emulate_default_handler;

    let heeded = [SIGINT, SIGTERM, SIGHUP]
        .into_iter()
        .filter(|&signal| !ignored(signal));
    // Without them the process ends as ever, and leaves the file.
    let Ok(mut signals) = Signals::new(heeded) else {
        return;
    };
    std::thread::spawn(move || {
        for signal in signals.forever() {
            remove_unfinished();
            let _ = emulate_default_handler(signal);
        }
    });
}

/// Whether this process ignores `signal`.
#[cfg(unix)]
fn ignored(signal: libc::c_int) -> bool {
    let mut now = std::mem::MaybeUninit::<libc::sigaction>::uninit();
    // SAFETY: with no new action this only writes the one in force to `now`, which is read only
    // where the call says it did.
    unsafe {
        libc::sigaction(signal, std::ptr::null(), now.as_mut_ptr()) == 0
            && now.assume_init().sa_sigaction == libc::SIG_IGN
    }
}

/// Has Ctrl-C, Ctrl-Break and a closed console each remove the files still being written before it
/// ends the process, with the status the system gives a program that does nothing about them.
#[cfg(windows)]
pub fn watch() {
    /// `STATUS_CONTROL_C_EXIT`.
    const ENDED: u32 = 0xC000_013A;
    // Where it can't be set, the process ends as ever, and leaves the file.
    let _ = ctrlc::set_handler(|| {
        remove_unfinished();
        std::process::exit(ENDED.cast_signed());
    });
}

#[cfg(not(any(unix, windows)))]
pub fn watch() {}
