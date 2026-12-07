//! An app's settings in one JSON object file, each part of the app reading and writing its own keys.

use std::io::{self, Write};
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
/// as it is, and is an error. The new file is written whole beside `path` and renamed over it, so
/// a crash or a full disk while it is written leaves the old one as it was. A link is followed: the
/// file it leads to takes the keys, and the link stays.
pub fn keep<T: Serialize>(path: &Path, keys: &T) -> io::Result<()> {
    let mut settings = match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(serde_json::Value::Object(settings)) => settings,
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
    let path = match std::fs::canonicalize(path) {
        Ok(resolved) => resolved,
        Err(error) if error.kind() == io::ErrorKind::NotFound => path.to_owned(),
        Err(error) => return Err(error),
    };
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty());
    let folder = folder.unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(&serde_json::to_vec_pretty(&settings)?)?;
    file.as_file().sync_all()?;
    file.persist(&path)?;
    Ok(())
}
