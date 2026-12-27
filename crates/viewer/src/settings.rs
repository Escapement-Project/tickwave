//! The viewer's own settings, kept in the file its face is kept in (`KeptFace`), beside its key,
//! through desktop's `kept` and `keep`.

use escapement_tickwave_egui::split::Split;
use serde::{Deserialize, Serialize};

use crate::side::WIDTH;

/// The file's keys the viewer keeps. A key the file lacks takes its default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// View → Keep values fitted: every trace fits the values in view, and its scale takes no
    /// gesture.
    pub keep_values_fitted: bool,
    /// The width of the panel beside the capture, in points, one for every tab.
    pub panel_width: u32,
    /// The height, in points, of what is chosen under a tab's list, one for every tab.
    pub panel_split: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            keep_values_fitted: false,
            panel_width: WIDTH as u32,
            panel_split: Split::default().height as u32,
        }
    }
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
            panel_width: 520,
            panel_split: 200,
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
}
