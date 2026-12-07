//! Which face the window wears: the desktop's, or one the user picks and keeps across launches.

use std::path::{Path, PathBuf};

use egui::{Context, Id, Theme, ThemePreference};
use serde::{Deserialize, Serialize};

/// Which face the window wears: the desktop's, or one the user keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FaceChoice {
    #[default]
    Desktop,
    Day,
    Night,
}

impl FaceChoice {
    /// Each choice and its words, in the order a control shows them.
    pub const ALL: [(FaceChoice, &'static str); 3] = [
        (FaceChoice::Desktop, "Desktop"),
        (FaceChoice::Day, "Day"),
        (FaceChoice::Night, "Night"),
    ];

    /// The theme that wears this choice. `desktop` is the desktop's face where the window reads it
    /// itself; elsewhere egui follows the system's.
    #[must_use]
    pub fn preference(self, desktop: Option<Theme>) -> ThemePreference {
        match (self, desktop) {
            (FaceChoice::Day, _) => ThemePreference::Light,
            (FaceChoice::Night, _) => ThemePreference::Dark,
            (FaceChoice::Desktop, Some(theme)) => theme.into(),
            (FaceChoice::Desktop, None) => ThemePreference::System,
        }
    }
}

fn desktop_face_id() -> Id {
    Id::unique("escapement-desktop-face")
}

/// Records the desktop's face, read where winit reports none. `None` where the desktop says
/// nothing.
pub fn set_desktop_face(ctx: &Context, theme: Option<Theme>) {
    ctx.data_mut(|d| d.insert_temp(desktop_face_id(), theme));
}

/// The desktop's face as [`set_desktop_face`] last recorded it.
#[must_use]
pub fn desktop_face(ctx: &Context) -> Option<Theme> {
    ctx.data(|d| d.get_temp::<Option<Theme>>(desktop_face_id()))
        .flatten()
}

/// Day or night as the desktop sets it, for [`FaceChoice::Desktop`]. winit reports no system theme
/// on Linux, so egui would stay on night there: this reads the XDG portal's colour-scheme setting
/// at start, then follows its changes for as long as the app runs. Without a portal (no session
/// bus, or no answer) Desktop wears night. Elsewhere it does nothing, and egui follows the theme
/// winit reports.
pub fn follow_desktop_face(ctx: &Context) {
    #[cfg(target_os = "linux")]
    linux::follow(ctx);
    #[cfg(not(target_os = "linux"))]
    let _ = ctx;
}

#[cfg(target_os = "linux")]
mod linux {
    use egui::{Context, Theme};

    pub fn follow(ctx: &Context) {
        fn apply(ctx: &Context, mode: dark_light::Mode) {
            let theme = match mode {
                dark_light::Mode::Dark => Some(Theme::Dark),
                dark_light::Mode::Light => Some(Theme::Light),
                dark_light::Mode::Unspecified => None,
            };
            super::set_desktop_face(ctx, theme);
        }
        match dark_light::detect() {
            Ok(mode) => apply(ctx, mode),
            Err(error) => {
                tracing::debug!("no desktop face: {error}");
                return;
            }
        }
        let watcher = match dark_light::subscribe() {
            Ok(watcher) => watcher,
            Err(error) => {
                tracing::debug!("no desktop face changes: {error}");
                return;
            }
        };
        let ctx = ctx.clone();
        let thread = std::thread::Builder::new()
            .name("desktop face".into())
            .spawn(move || {
                for mode in watcher.iter() {
                    apply(&ctx, mode);
                    ctx.request_repaint();
                }
            });
        if let Err(error) = thread {
            tracing::debug!("not following the desktop face: {error}");
        }
    }
}

/// The face the window wears: the user's choice, kept as the `face` key of a JSON file the app
/// names, whose other keys it leaves alone, and the desktop's face for [`FaceChoice::Desktop`].
#[derive(Debug)]
pub struct KeptFace {
    path: Option<PathBuf>,
    kept: Kept,
    /// The choice and the desktop's face the window last wore.
    worn: (FaceChoice, Option<Theme>),
}

/// The file's contents. A field the file lacks takes its default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    face: FaceChoice,
}

impl KeptFace {
    /// The choice kept at `path`, or [`FaceChoice::Desktop`] where there is none or it cannot be
    /// read. Without a path, a choice lasts until the window closes.
    #[must_use]
    pub fn load(path: Option<PathBuf>) -> KeptFace {
        let kept = path.as_deref().map(Kept::load).unwrap_or_default();
        KeptFace {
            path,
            kept,
            // egui starts on the system's theme, which is what Desktop wears until the desktop's
            // face is known.
            worn: (FaceChoice::Desktop, None),
        }
    }

    #[must_use]
    pub fn choice(&self) -> FaceChoice {
        self.kept.face
    }

    /// Wears `choice` from the next [`wear`](Self::wear), and keeps it at the path.
    pub fn choose(&mut self, choice: FaceChoice) {
        self.kept.face = choice;
        if let Some(path) = &self.path
            && let Err(error) = self.kept.save(path)
        {
            tracing::warn!(
                "cannot keep the face in {}: {error}. It lasts until the window closes.",
                path.display()
            );
        }
    }

    /// Wears the face the choice and the desktop's face ask for. Call it once a frame. The theme is
    /// set only when either changes, so one set from outside the choice holds.
    pub fn wear(&mut self, ctx: &Context) {
        let asked = (self.kept.face, desktop_face(ctx));
        if asked != self.worn {
            ctx.set_theme(asked.0.preference(asked.1));
            self.worn = asked;
        }
    }
}

impl Default for KeptFace {
    fn default() -> Self {
        KeptFace::load(None)
    }
}

impl Kept {
    fn load(path: &Path) -> Kept {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Kept::default();
            }
            Err(error) => {
                tracing::warn!(
                    "cannot read {}: {error}. Using the defaults.",
                    path.display()
                );
                return Kept::default();
            }
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            tracing::warn!(
                "cannot read {}: {error}. Using the defaults.",
                path.display()
            );
            Kept::default()
        })
    }

    /// Sets these keys in the file and keeps every other key, so the file can hold the app's other
    /// settings too. A file that isn't a JSON object is left as it is.
    fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut settings = match std::fs::read(path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(serde_json::Value::Object(settings)) => settings,
                _ => {
                    return Err(std::io::Error::other(
                        "it holds something other than a JSON object, which is left as it is",
                    ));
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => serde_json::Map::new(),
            Err(error) => return Err(error),
        };
        if let serde_json::Value::Object(kept) = serde_json::to_value(self)? {
            settings.extend(kept);
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(&settings)?)
    }
}
