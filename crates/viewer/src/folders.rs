//! The user's folders, where each system keeps them, and what a file in one is called.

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
