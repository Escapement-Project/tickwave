//! The user's folders, where each system keeps them, and what a file in one is called.

use std::io;
use std::path::{Path, PathBuf};

use etcetera::BaseStrategy;

/// A file's name as the viewer says it: the last part of its path, lossily.
pub fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Where the viewer's settings go, in a folder of its own: `~/.config` on Linux.
pub fn config() -> Option<PathBuf> {
    let native = etcetera::base_strategy::choose_native_strategy().ok()?;
    // macOS keeps Library/Preferences, etcetera's choice, for its own property lists.
    if cfg!(target_os = "macos") {
        return Some(native.data_dir());
    }
    Some(native.config_dir())
}

/// Where files go that can be made again: `~/.cache` on Linux.
pub fn cache() -> Option<PathBuf> {
    let native = etcetera::base_strategy::choose_native_strategy().ok()?;
    Some(native.cache_dir())
}

/// The Downloads folder: on Linux the one the desktop names, which may be in the user's language.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn downloads() -> Option<PathBuf> {
    xdg_user::downloads().ok()?
}

/// The Downloads folder.
#[cfg(not(all(unix, not(target_os = "macos"))))]
pub fn downloads() -> Option<PathBuf> {
    let folder = etcetera::home_dir().ok()?.join("Downloads");
    folder.is_dir().then_some(folder)
}

/// The files a dropped or picked folder holds itself, by name: not those in folders inside it,
/// as the Open page takes a folder.
pub fn own_files(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            out.push(entry.path());
        }
    }
    out.sort();
    Ok(out)
}

/// A folder's name, as a Saleae export in it is named after it.
pub fn folder_name(folder: &Path) -> Option<String> {
    Some(folder.file_name()?.to_string_lossy().into_owned())
}

/// The files dropped, as a set to take, with the name of the folder they are the files of: a
/// folder dropped alone stands for its own files, as the Open page takes one; with other things,
/// a folder is left out.
pub fn dropped_set(dropped: Vec<PathBuf>) -> io::Result<(Vec<PathBuf>, Option<String>)> {
    match dropped.as_slice() {
        [one] if one.is_dir() => Ok((own_files(one)?, folder_name(one))),
        _ => Ok((dropped.into_iter().filter(|p| !p.is_dir()).collect(), None)),
    }
}
