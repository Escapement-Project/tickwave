//! Which face the window wears: the desktop's, or one the user picks and keeps across launches.

use std::path::{Path, PathBuf};

use egui::{Color32, Context, Id, Response, Role, Sense, Theme, ThemePreference, Ui, WidgetInfo};
use escapement_tickwave_words::{Marked, tr, tr_mark};
use serde::{Deserialize, Serialize};

use crate::turn::{Turn, turn, turning};
use crate::{motion, style, switch};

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
    pub const ALL: [(FaceChoice, Marked); 3] = [
        (FaceChoice::Desktop, tr_mark!("Desktop")),
        (FaceChoice::Day, tr_mark!("Day")),
        (FaceChoice::Night, tr_mark!("Night")),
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
    /// Whether the window is up, in a face the user has seen: one chosen from then on is turned to.
    up: bool,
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
            up: false,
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
            && let Err(error) = crate::keep(path, &self.kept)
        {
            tracing::warn!(
                "cannot keep the face in {}: {error}. It lasts until the window closes.",
                path.display()
            );
        }
    }

    /// Wears the face the choice and the desktop's face ask for. Call it once a frame. The theme is
    /// set only when either changes, so one set from outside the choice holds.
    ///
    /// The window turns to a face the user chooses as the project's pages do, dipping to the new
    /// one's page colour and back over a quarter of a second, unless it holds still ([`motion`]).
    /// It opens in its face, and takes the desktop's change, at once.
    pub fn wear(&mut self, ctx: &Context) {
        let up = std::mem::replace(&mut self.up, true);
        let asked = (self.kept.face, desktop_face(ctx));
        if asked == self.worn || turning(ctx) {
            return;
        }
        let chosen = up && asked.0 != self.worn.0;
        self.worn = asked;
        let preference = asked.0.preference(asked.1);
        let theme = match preference {
            ThemePreference::Light => Theme::Light,
            ThemePreference::Dark => Theme::Dark,
            ThemePreference::System => ctx.system_theme().unwrap_or(ctx.theme()),
        };
        let turns = chosen && theme != ctx.theme() && motion(ctx);
        if !(turns && turn(ctx, preference, theme)) {
            ctx.set_theme(preference);
        }
    }

    /// The day and night switch of the project's pages, on a bar of the colour `ground`. Pressed,
    /// it turns the window to the other face. Where the desktop wears that one, the window follows
    /// the desktop from then on, and a small screen beside the switch shows that it does. The
    /// other is the user's own choice. Its tooltip says which.
    pub fn switch(&mut self, ui: &mut Ui, ground: Color32) -> Response {
        let (rect, response) = ui.allocate_exact_size(switch::SIZE, Sense::click());
        let ctx = ui.ctx();
        let desktop = desktop_face(ctx).or_else(|| ctx.system_theme());
        let now = ctx.input(|i| i.time);
        let turned = (ctx.with_plugin(|turn: &mut Turn| turn.turned(now))).flatten();
        if response.clicked() && turned.is_none() {
            self.choose(other(ctx.theme(), desktop));
            ctx.request_repaint();
        }
        let choice = self.choice();
        let night = match choice {
            FaceChoice::Day => false,
            FaceChoice::Night => true,
            FaceChoice::Desktop => desktop.unwrap_or(ctx.theme()) == Theme::Dark,
        };
        let follows = choice == FaceChoice::Desktop && desktop.is_some();
        let screen = match motion(ctx) {
            true => ctx.animate_bool_with_time(response.id, follows, 0.2),
            false => f32::from(u8::from(follows)),
        };
        let face = style::face(ctx);
        let inside = match response.hovered() {
            true => face.washed(ground),
            false => ground,
        };
        let at = turned.unwrap_or(f32::from(u8::from(ctx.theme() == Theme::Dark)));
        switch::draw(ui.painter(), rect, (face, inside), (at, screen));
        let shown = switch::Shown {
            rect,
            ground,
            screen,
            ringed: response.has_focus() && style::rings(ctx),
        };
        ctx.with_plugin(|turn: &mut Turn| turn.switch = Some(shown));
        response.widget_info(|| WidgetInfo::selected(Role::Switch, true, night, tr!("Night")));
        response.on_hover_text(says(night, choice, desktop))
    }
}

/// What a press chooses in a window that wears `now`: the other face, as the desktop's where that
/// is what it wears.
fn other(now: Theme, desktop: Option<Theme>) -> FaceChoice {
    match now {
        Theme::Light if desktop == Some(Theme::Dark) => FaceChoice::Desktop,
        Theme::Dark if desktop == Some(Theme::Light) => FaceChoice::Desktop,
        Theme::Light => FaceChoice::Night,
        Theme::Dark => FaceChoice::Day,
    }
}

fn says(night: bool, choice: FaceChoice, desktop: Option<Theme>) -> String {
    let other = desktop.is_some_and(|theme| (theme == Theme::Dark) != night);
    let says = match choice {
        FaceChoice::Desktop if desktop.is_some() => match night {
            true => tr!("Night, as the desktop has it"),
            false => tr!("Day, as the desktop has it"),
        },
        FaceChoice::Desktop => match night {
            true => tr!("Night"),
            false => tr!("Day"),
        },
        _ if other => match night {
            true => tr!("Night, your own choice. Press for day, as the desktop has it"),
            false => tr!("Day, your own choice. Press for night, as the desktop has it"),
        },
        _ => match night {
            true => tr!("Night, your own choice"),
            false => tr!("Day, your own choice"),
        },
    };
    says.to_owned()
}

impl Default for KeptFace {
    fn default() -> Self {
        KeptFace::load(None)
    }
}

impl Kept {
    fn load(path: &Path) -> Kept {
        crate::kept(path).unwrap_or_else(|error| {
            tracing::warn!(
                "cannot read {}: {error}. Using the defaults.",
                path.display()
            );
            Kept::default()
        })
    }
}
