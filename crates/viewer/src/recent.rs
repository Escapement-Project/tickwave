//! The recordings, captures and addresses opened last, which the File menu and the empty window open
//! again. The list is in the settings file and nowhere else.

use std::path::{Component, MAIN_SEPARATOR_STR, Path, PathBuf};

use eframe::egui::{Align, Button, Label, Layout, RichText, ScrollArea, TextStyle, Ui, Vec2, vec2};
use escapement_tickwave_desktop::{self as desktop, Role, text};
use serde::{Deserialize, Serialize};

use crate::files::{self, CaptureFiles, Kind, SIDECAR_ALONE, Taken};
use crate::folders::{filename, own_files};
use crate::http::{self, is_address};
use crate::keys;
use crate::settings::settings_problem;
use crate::source::{At, Item};

const MOST: usize = 10;
/// The most the empty window's words and errors take across.
pub const EMPTY_WIDTH: f32 = 560.0;
/// What the empty window says opens: the Open page's words.
pub const HINT: &str = "Choose Open… or drop files here: a .tickwave recording, with its sidecar's \
                    .toml and .jsonl files if it has them. Or convert a capture: a Saleae \
                    export's folder, a sigrok .sr file, or a .vcd or .csv file. A folder or a \
                    .zip of any of these opens too.";
/// What Clear the list does beside.
const CLEARS: &str = "Also forgets where you left off in each recording";

/// The settings file's key.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// Each a path, a folder's among them, or an address, the last opened first.
    recent: Vec<String>,
}

/// The list as this window last read it: another window may have changed it since.
#[derive(Default)]
pub struct Recent {
    /// Without one, the list goes with the window.
    file: Option<PathBuf>,
    places: Vec<String>,
    /// There was a list as the window opened.
    began: bool,
    /// The list couldn't be kept, which the window has said once.
    unkept: bool,
}

/// What was chosen of the list, or in the window with nothing open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chosen {
    /// Open…, beside the list.
    Pick,
    Place(String),
    Clear,
}

impl Recent {
    pub fn load(file: Option<PathBuf>) -> Self {
        let mut recent = Self {
            file,
            ..Self::default()
        };
        recent.read();
        recent.began = !recent.is_empty();
        recent
    }

    /// Reads the list again, for what other windows opened.
    pub fn read(&mut self) {
        if !self.unkept
            && let Some(file) = &self.file
            && let Ok(kept) = desktop::kept::<Kept>(file)
        {
            self.places = kept.recent;
            self.places.truncate(MOST);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    pub fn has(&self, place: &str) -> bool {
        self.places.iter().any(|p| p == place)
    }

    /// Puts `place` first. What is wrong, where the list can't be kept.
    pub fn add(&mut self, place: &str) -> Option<String> {
        self.change(|places| {
            places.retain(|p| p != place);
            places.insert(0, place.to_owned());
            places.truncate(MOST);
        })
    }

    pub fn remove(&mut self, place: &str) -> Option<String> {
        self.change(|places| places.retain(|p| p != place))
    }

    pub fn clear(&mut self) -> Option<String> {
        self.change(Vec::clear)
    }

    /// Changes the file's list and not this window's copy, so what other windows opened stays.
    fn change(&mut self, change: impl Fn(&mut Vec<String>)) -> Option<String> {
        if let Some(file) = &self.file {
            match desktop::change(file, |kept: &mut Kept| change(&mut kept.recent)) {
                Ok(kept) => {
                    self.places = kept.recent;
                    return None;
                }
                Err(why) => {
                    change(&mut self.places);
                    let told = std::mem::replace(&mut self.unkept, true);
                    return (!told).then(|| settings_problem("keep", file, &why));
                }
            }
        }
        change(&mut self.places);
        None
    }

    /// What each is called: its name, and where others have the same, as much of its folder as
    /// tells it from them.
    fn words(&self) -> Vec<String> {
        let parts: Vec<_> = self.places.iter().map(|p| parts(p)).collect();
        let words = parts.iter().enumerate().map(|(k, (name, folders))| {
            let same: Vec<_> = (parts.iter().enumerate())
                .filter(|(j, (other, _))| *j != k && other == name)
                .map(|(_, (_, folders))| folders)
                .collect();
            if same.is_empty() {
                return name.clone();
            }
            let last = |of: &[String], n: usize| of[of.len().saturating_sub(n)..].to_vec();
            let enough = (1..folders.len())
                .find(|&n| same.iter().all(|of| last(of, n) != last(folders, n)))
                .unwrap_or(folders.len());
            let between = match is_address(&self.places[k]) {
                true => "/",
                false => MAIN_SEPARATOR_STR,
            };
            format!("{name} in {}", last(folders, enough).join(between))
        });
        words.collect()
    }

    /// An entry for each and one that clears the list, each drawn by `entry` from its words and what
    /// they don't say: the whole place. What was chosen.
    pub fn entries(
        &self,
        ui: &mut Ui,
        mut entry: impl FnMut(&mut Ui, &str, &str) -> bool,
    ) -> Option<Chosen> {
        let mut chosen = None;
        for (words, place) in self.words().iter().zip(&self.places) {
            if entry(ui, words, place) {
                chosen = Some(Chosen::Place(place.clone()));
            }
        }
        ui.separator();
        if entry(ui, "Clear the list", CLEARS) {
            chosen = Some(Chosen::Clear);
        }
        chosen
    }

    /// The window with nothing open: what opens, Open…, the list, and `error` in full. What was
    /// chosen, which nothing is unless `idle`.
    pub fn empty(&self, ui: &mut Ui, error: Option<&str>, idle: bool) -> Option<Chosen> {
        const AROUND: Vec2 = vec2(8.0, 5.0);
        const APART: f32 = 2.0;
        const BEFORE: f32 = 12.0;
        // The words stand where a full list leaves them: they hold still as it gets shorter.
        let row = ui.text_style_height(&TextStyle::Body) + 2.0 * AROUND.y + APART;
        let list = match self.began {
            true => (MOST + 2) as f32 * row,
            false => 0.0,
        };
        let open = row + BEFORE;
        let above = (ui.available_height() - 50.0 - open - list).max(0.0) / 2.0;
        let width = EMPTY_WIDTH.min(ui.available_width());
        let mut chosen = None;
        let shown = |ui: &mut Ui| {
            ui.add_space(above);
            ui.label(text(Role::Title, "Open a capture"));
            let middle = Layout::top_down(Align::Center);
            ui.allocate_ui_with_layout(vec2(width, 0.0), middle, |ui| {
                ui.add(Label::new(HINT).wrap())
            });
            ui.add_space(BEFORE);
            let pick = ui.add_enabled(idle, Button::new("Open…"));
            if pick.on_hover_text(keys::OPEN.text(ui.ctx())).clicked() {
                chosen = Some(Chosen::Pick);
            }
            if !self.is_empty() {
                ui.add_space(16.0);
                let rows = Layout::top_down_justified(Align::Min);
                ui.allocate_ui_with_layout(vec2(width, 0.0), rows, |ui| {
                    ui.spacing_mut().button_padding = AROUND;
                    ui.spacing_mut().item_spacing.y = APART;
                    ui.horizontal(|ui| {
                        ui.add_space(AROUND.x);
                        ui.label(text(Role::Label, "Open recent"));
                    });
                    let entry = self.entries(ui, |ui, words, says| {
                        let button = Button::new(words).frame_when_inactive(false).truncate();
                        let button = ui.add_enabled(idle, button);
                        button.on_hover_text(says).clicked()
                    });
                    chosen = chosen.take().or(entry);
                });
            }
            // The toolbar's line is the one read out.
            if let Some(error) = error {
                ui.add_space(12.0);
                let error = RichText::new(error).color(ui.visuals().error_fg_color);
                ui.allocate_ui_with_layout(vec2(width, 0.0), middle, |ui| {
                    ui.add(Label::new(error).wrap())
                });
            }
        };
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.with_layout(Layout::top_down(Align::Center), shown);
        });
        chosen
    }
}

/// A place's name, and the folders it is in, the outermost first: an address's server is one.
fn parts(place: &str) -> (String, Vec<String>) {
    if let Some((_, rest)) = place.split_once("://").filter(|_| is_address(place)) {
        let mut folders: Vec<String> = rest.split('/').map(Into::into).collect();
        folders.pop();
        return (http::name_of_address(place), folders);
    }
    let path = Path::new(place);
    let folders = path.parent().into_iter().flat_map(Path::components);
    let folders = folders
        .filter(|c| !matches!(c, Component::RootDir))
        .map(|c| c.as_os_str().to_string_lossy().into_owned());
    (filename(path), folders.collect())
}

/// `path` as the list has it, whole; none where it isn't text, as a settings file is.
pub fn file(path: &Path) -> Option<String> {
    let whole = std::path::absolute(path).ok()?;
    whole.to_str().map(Into::into)
}

/// `url` as the list has it. An address may hold a secret in its query (`?token=…`), its fragment or
/// before its server's name (`user:password@`), and the settings file is no place for one: such an
/// address is kept out of the list.
pub fn address(url: &str) -> Option<String> {
    let server = url.split('/').nth(2).unwrap_or_default();
    let secret = url.contains(['?', '#']) || server.contains('@');
    (!secret).then(|| url.to_owned())
}

/// What opens the capture `chosen` of `items` again: its file, the zip it is in, or the folder a
/// Saleae export's files are. None for some of a folder's files, as the folder opens as more.
pub fn capture(chosen: &CaptureFiles, items: &[Item]) -> Option<String> {
    let of: Vec<&Item> = chosen.files.iter().map(|&i| &items[i]).collect();
    let first = of.first()?.read_from()?;
    if chosen.kind == Kind::Saleae
        && let Some(folder) = first.parent()
        && of
            .iter()
            .all(|i| matches!(&i.at, At::Path(p) if p.parent() == Some(folder)))
        && let Ok(own) = own_files(folder)
    {
        let names: Vec<String> = own.iter().map(|p| filename(p)).collect();
        let all = matches!(files::taken(&names, Err(SIDECAR_ALONE)), Taken::Convert)
            && files::capture(&names, None).is_ok_and(|c| c.files.len() == of.len());
        if all {
            return file(folder);
        }
    }
    (of.iter().all(|i| i.read_from() == Some(first))).then(|| file(first))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(places: &[&str]) -> Recent {
        Recent {
            places: places.iter().map(|&p| p.to_owned()).collect(),
            ..Recent::default()
        }
    }

    /// The last opened first, once each, ten of them; kept in the settings file with its other
    /// keys, where another window reads them.
    #[test]
    fn the_last_ten_are_kept_each_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tickwave").join("tickwave-viewer.json");
        let mut recent = Recent::load(Some(file.clone()));
        assert!(recent.is_empty());
        for k in 0..12 {
            assert_eq!(recent.add(&format!("/a/{k}.tickwave")), None);
        }
        recent.add("/a/5.tickwave");
        let ten = [5, 11, 10, 9, 8, 7, 6, 4, 3, 2].map(|k| format!("/a/{k}.tickwave"));
        assert_eq!(recent.places, ten);
        let on = crate::settings::Settings {
            keep_values_fitted: true,
            ..Default::default()
        };
        desktop::keep(&file, &on).unwrap();
        assert_eq!(Recent::load(Some(file.clone())).places, ten);
        recent.remove("/a/5.tickwave");
        assert_eq!(Recent::load(Some(file.clone())).places, ten[1..]);
        recent.clear();
        assert!(Recent::load(Some(file.clone())).is_empty());
        assert_eq!(
            desktop::kept::<crate::settings::Settings>(&file).unwrap(),
            on
        );
    }

    /// Windows that open files at once, as another keeps a setting, keep each other's.
    #[test]
    fn windows_keep_each_others() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tickwave-viewer.json");
        for round in 0..20 {
            let window = |k| {
                let mut recent = Recent::load(Some(file.clone()));
                move || recent.add(&format!("/{round}/{k}.tickwave"))
            };
            let windows: Vec<_> = (0..MOST).map(window).collect();
            std::thread::scope(|s| {
                for mut window in windows {
                    s.spawn(move || assert_eq!(window(), None));
                }
                s.spawn(|| desktop::keep(&file, &crate::settings::Settings::default()).unwrap());
            });
            let mut kept = Recent::load(Some(file.clone())).places;
            kept.sort();
            let all: Vec<_> = (0..MOST)
                .map(|k| format!("/{round}/{k}.tickwave"))
                .collect();
            assert_eq!(kept, all);
        }
    }

    /// A list that can't be kept lasts as long as the window, which says so once.
    #[test]
    fn a_list_that_cant_be_kept_says_so_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tickwave-viewer.json");
        std::fs::write(&file, "[]").unwrap();
        let mut recent = Recent::load(Some(file));
        assert!(
            recent
                .add("/a.tickwave")
                .unwrap()
                .contains("Could not keep")
        );
        assert_eq!(recent.add("/b.tickwave"), None);
        recent.read();
        assert_eq!(recent.places, ["/b.tickwave", "/a.tickwave"]);
    }

    /// Those with one name say as much of their folder as tells them apart.
    #[cfg(unix)]
    #[test]
    fn those_with_one_name_show_their_folder() {
        let recent = listed(&[
            "/home/me/a/x/run.tickwave",
            "/home/me/b/x/run.tickwave",
            "/home/me/c/run.tickwave",
            "https://example.org/files/run.tickwave",
            "/home/me/once.tickwave",
            "https://example.org/a%20b.tickwave",
        ]);
        let words = [
            "run.tickwave in a/x",
            "run.tickwave in b/x",
            "run.tickwave in c",
            "run.tickwave in files",
            "once.tickwave",
            "a b.tickwave",
        ];
        assert_eq!(recent.words(), words);
    }

    /// An address that may hold a secret isn't one the list has.
    #[test]
    fn an_address_with_a_secret_is_kept_out() {
        let plain = "https://example.org/@me/r.tickwave";
        assert_eq!(address(plain).as_deref(), Some(plain));
        for secret in [
            "https://example.org/r.tickwave?token=abc",
            "https://example.org/r.tickwave#abc",
            "https://me:abc@example.org/r.tickwave",
        ] {
            assert_eq!(address(secret), None, "{secret}");
        }
    }
}
