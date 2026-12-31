//! The viewer's own settings, kept in the file its face is kept in (`KeptFace`), beside its key,
//! through desktop's `kept` and `keep`.

use std::io;
use std::path::{Path, PathBuf};

use escapement_tickwave_decode::Notation;
use escapement_tickwave_words::tr;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::folders;

/// What the settings offer of `decoded_mb`, and of `text_percent`.
pub const MEMORY: [u32; 8] = [25, 50, 100, 200, 400, 800, 1600, 3200];
pub const SIZES: [u32; 5] = [85, 100, 115, 130, 150];
/// An item takes about 650 bytes.
const ITEMS_A_MB: u64 = 1500;
/// The least and the most the text's size may be, by a key too.
const TEXT: [u32; 2] = [50, 300];

/// How the values are written that a decoder leaves to the viewer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Values {
    #[default]
    Hex,
    Decimal,
    Binary,
}

/// The file's keys the viewer keeps. A key the file lacks takes its default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The wheel over the plot scrolls the rows, in place of zooming.
    pub wheel_scrolls: bool,
    pub values: Values,
    /// Every trace fits the values in view, and its scale takes no gesture.
    pub keep_values_fitted: bool,
    /// About how much memory the decoded items of a list may take, in megabytes.
    pub decoded_mb: u32,
    /// How large text and controls are, in percent of the desktop's own size.
    pub text_percent: u32,
    /// A recording opens as the reader left it, rather than as it was saved.
    pub open_as_left: bool,
    /// The height of the shelf over the foot, in points, where the reader set one.
    pub shelf_height: Option<u32>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            wheel_scrolls: false,
            values: Values::Hex,
            keep_values_fitted: false,
            decoded_mb: 100,
            text_percent: 100,
            open_as_left: true,
            shelf_height: None,
        }
    }
}

impl Settings {
    /// How many decoded items `decoded_mb` comes to.
    pub fn items(&self) -> u64 {
        let mb = self.decoded_mb.clamp(MEMORY[0], MEMORY[MEMORY.len() - 1]);
        u64::from(mb) * ITEMS_A_MB
    }

    /// How large text and controls are, by the desktop's own size.
    pub fn text(&self) -> f32 {
        self.text_percent.clamp(TEXT[0], TEXT[1]) as f32 / 100.0
    }

    pub fn notation(&self) -> Notation {
        match self.values {
            Values::Hex => Notation::Hex,
            Values::Decimal => Notation::Decimal,
            Values::Binary => Notation::Binary,
        }
    }

    /// The keys of these that `was` had otherwise: what to write of them, for another window may have
    /// written the rest since.
    pub fn changed(&self, was: &Self) -> Map<String, Value> {
        let keys = |settings: &Self| match serde_json::to_value(settings) {
            Ok(Value::Object(keys)) => keys,
            _ => Map::new(),
        };
        let was = keys(was);
        let now = keys(self).into_iter();
        now.filter(|(key, value)| was.get(key) != Some(value))
            .collect()
    }
}

/// The viewer's settings, in the user's config directory: `~/.config/tickwave` on Linux.
pub fn settings_path() -> Option<PathBuf> {
    folders::config().map(|dir| dir.join("tickwave").join("tickwave-viewer.json"))
}

/// Why the settings in `path` could not be read.
pub fn unread_settings(path: &Path, error: &io::Error) -> String {
    let file = path.display();
    tr!(
        "Could not read the settings in {file}: {why}",
        file,
        why = error
    )
}

/// Why the settings in `path` could not be kept.
pub fn unkept_settings(path: &Path, error: &io::Error) -> String {
    let file = path.display();
    tr!(
        "Could not keep the settings in {file}: {why}",
        file,
        why = error
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_desktop::{FaceChoice, KeptFace, keep, kept};

    /// The settings go into the file the face is kept in and come back from it, each keeping
    /// the other's key as it saves; no file reads as the defaults.
    #[test]
    fn the_settings_survive_a_round_trip_beside_the_face() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tickwave").join("tickwave-viewer.json");
        assert_eq!(kept::<Settings>(&path).unwrap(), Settings::default());
        KeptFace::load(Some(path.clone())).choose(FaceChoice::Night);
        let on = Settings {
            keep_values_fitted: true,
            values: Values::Binary,
            shelf_height: Some(200),
            ..Settings::default()
        };
        keep(&path, &on).unwrap();
        assert_eq!(kept::<Settings>(&path).unwrap(), on);
        assert_eq!(
            KeptFace::load(Some(path.clone())).choice(),
            FaceChoice::Night
        );
        KeptFace::load(Some(path.clone())).choose(FaceChoice::Day);
        assert_eq!(kept::<Settings>(&path).unwrap(), on);
        keep(&path, &Settings::default()).unwrap();
        assert_eq!(kept::<Settings>(&path).unwrap(), Settings::default());
        assert_eq!(KeptFace::load(Some(path.clone())).choice(), FaceChoice::Day);
    }

    /// Of the settings, those that changed are written and no others.
    #[test]
    fn what_changed_is_what_is_written() {
        let was = Settings::default();
        assert!(was.changed(&was).is_empty());
        let now = Settings {
            wheel_scrolls: true,
            shelf_height: Some(200),
            ..was.clone()
        };
        let keys: Vec<String> = now.changed(&was).into_iter().map(|(key, _)| key).collect();
        assert_eq!(keys, ["shelf_height", "wheel_scrolls"]);
        assert_eq!(was.changed(&now)["shelf_height"], Value::Null);
    }
}
