//! An app's settings in one JSON object file, each part of the app reading and writing its own keys.

use std::fs::File;
use std::io;
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// The keys `T` names in the JSON object at `path`, `T::default()` where there is no file. `T`
/// takes `#[serde(default)]`, so a key the file lacks takes its default. An unreadable file, or
/// one that isn't JSON, is an error.
pub fn kept<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error),
    }
}

/// Sets the keys `keys` serialises to in the JSON object at `path` and keeps every other key,
/// making the file and its folder where there are none. A file that isn't a JSON object is left
/// as it is, and is an error. The new file is written whole before it takes the old one's place, so
/// a crash or a full disk meanwhile leaves the old one as it was. A link is followed: the file it
/// leads to takes the keys, and the link stays.
pub fn keep<T: Serialize>(path: &Path, keys: &T) -> io::Result<()> {
    let _alone = alone(path);
    set(path, keys, false)
}

/// `kept`, changed by `change`, then `keep`, with no other program's change between them.
pub fn change<T>(path: &Path, change: impl FnOnce(&mut T)) -> io::Result<T>
where
    T: Serialize + DeserializeOwned + Default,
{
    let _alone = alone(path);
    let mut keys = kept(path)?;
    change(&mut keys);
    set(path, &keys, false)?;
    Ok(keys)
}

/// `change`, for a file the program can do without: one that isn't a JSON object is begun again, so
/// `T` has to read any that is. `change` says whether there is anything to write, or why it leaves
/// the file as it is.
pub fn change_spare<T>(
    path: &Path,
    change: impl FnOnce(&mut T) -> io::Result<bool>,
) -> io::Result<()>
where
    T: Serialize + DeserializeOwned + Default,
{
    let _alone = alone(path);
    let mut keys = match kept(path) {
        Err(error) if error.get_ref().is_some_and(|e| e.is::<serde_json::Error>()) => T::default(),
        kept => kept?,
    };
    if change(&mut keys)? {
        set(path, &keys, true)?;
    }
    Ok(())
}

/// Held from reading the file at `path` to writing it, so that two programs at once don't undo each
/// other's changes. The lock is on a file beside it, as each write puts a new file in its place.
/// Where a lock can't be had, as on some network folders, it goes without.
fn alone(path: &Path) -> Option<File> {
    std::fs::create_dir_all(path.parent()?).ok()?;
    let file = File::create(path.with_extension("lock")).ok()?;
    file.lock().ok()?;
    Some(file)
}

/// Begins a file that isn't a JSON object again where `spare`.
fn set<T: Serialize>(path: &Path, keys: &T, spare: bool) -> io::Result<()> {
    let mut settings = match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(serde_json::Value::Object(settings)) => settings,
            _ if spare => serde_json::Map::new(),
            _ => {
                return Err(io::Error::other(
                    "it holds something other than a JSON object, which is left as it is",
                ));
            }
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => serde_json::Map::new(),
        Err(error) => return Err(error),
    };
    let serde_json::Value::Object(keys) = serde_json::to_value(keys)? else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the keys to keep serialise to something other than a JSON object",
        ));
    };
    settings.extend(keys);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    escapement_tickwave_files::write(path, &serde_json::to_vec_pretty(&settings)?)
}
