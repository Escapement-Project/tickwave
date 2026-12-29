//! The window over the recording: every key by the place it works in, About tickwave, or the settings.

use std::io;
use std::path::Path;

use eframe::egui::scroll_area::ScrollAreaOutput;
use eframe::egui::{self, Align2, ComboBox, Context, EventFilter, Id, Key, Label, LayerId, Order};
use eframe::egui::{Popup, ScrollArea, Sense, Ui, UiBuilder, WidgetInfo, accesskit};
use escapement_tickwave_desktop::{FONT_LICENCES, Role, text};
use escapement_tickwave_egui::keys::{Keys, Place};

use crate::keys::{self, ANYWHERE, APP, VIEWS};
use crate::preferences;

pub const DOCUMENTATION: &str = "https://escapement-project.github.io/tickwave/docs/";

/// What a release has beside the program: the crates it is built from and their licences, listed as
/// it is packed (release.yml).
const LIST: &str = "THIRD-PARTY-LICENSES.md";
const NO_LIST: &str = "The list of the crates tickwave is built from isn't beside this program. A \
                       release has it in the folder you unpacked, as THIRD-PARTY-LICENSES.md. A \
                       program built from source has none.";

/// How large the window is, a licence's 80 columns across, and what it leaves around it where there
/// isn't the room.
const SIZE: egui::Vec2 = egui::vec2(720.0, 600.0);
const AROUND: f32 = 8.0;
/// Where the settings stand from the window's corner: beside what they change, under the tabs and the
/// toolbar.
const UNDER: egui::Vec2 = egui::vec2(8.0, 92.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Keys,
    About,
    Settings,
}

#[derive(Default)]
pub struct Help {
    open: Option<Page>,
    /// It has yet to take the focus.
    opening: bool,
    /// What had the focus as it opened.
    back: Option<Id>,
    /// How far down what it shows is scrolled, how tall that is, and how much of it shows.
    offset: f32,
    whole: f32,
    shown: f32,
    /// Each licence About has, after what is under it, and the one shown.
    licences: Vec<(&'static str, String)>,
    chosen: usize,
    /// The one shown in lines, and how many characters a line takes.
    lines: Vec<String>,
    columns: usize,
}

impl Help {
    /// What it shows, where it is open.
    pub fn page(&self) -> Option<Page> {
        self.open
    }

    /// Opens the window on `page`, or shuts it where that is open.
    pub fn toggle(&mut self, ctx: &Context, page: Page) {
        if self.open == Some(page) {
            return self.shut(ctx);
        }
        let back = match self.open {
            Some(_) => self.back,
            None => ctx.memory(egui::Memory::focused),
        };
        *self = Self {
            open: Some(page),
            opening: true,
            back,
            ..Self::default()
        };
        if page == Page::About {
            let program = std::env::current_exe().ok();
            let crates = crates(program.as_deref().and_then(Path::parent));
            let fonts = FONT_LICENCES
                .iter()
                .map(|&(font, says)| (font, says.into()));
            self.licences.push(("The crates it's built from", crates));
            self.licences.extend(fonts);
        }
    }

    /// The focus goes back to what had it, unless something outside the window has taken it.
    fn shut(&mut self, ctx: &Context) {
        if let (Some(back), Some(page)) = (self.back, self.open)
            && focus_ours(ctx, page)
        {
            ctx.memory_mut(|m| m.request_focus(back));
        }
        *self = Self::default();
    }

    /// Shown last, so an Escape that is for something under it is taken first. `settings` are what it
    /// has of them.
    pub fn show(&mut self, ctx: &Context, settings: &mut preferences::On<'_>) {
        let Some(page) = self.open else { return };
        let title = match page {
            Page::Keys => "Keys",
            Page::About => "About tickwave",
            Page::Settings => "Settings",
        };
        // A dropdown open in it takes Escape for itself.
        if focus_ours(ctx, page)
            && !Popup::is_any_open(ctx)
            && APP.take(ctx, keys::HELP, Key::Escape)
        {
            return self.shut(ctx);
        }
        let screen = ctx.content_rect().shrink(AROUND);
        let frame = egui::Frame::window(&ctx.global_style()).inner_margin(12.0);
        let mut open = true;
        let (pivot, at) = match page {
            Page::Settings => (Align2::LEFT_TOP, ctx.content_rect().min + UNDER),
            _ => (Align2::CENTER_CENTER, screen.center()),
        };
        egui::Window::new(title)
            .id(window(page))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(pivot)
            .default_pos(at)
            .constrain_to(screen)
            .frame(frame)
            .show(ctx, |ui| {
                let around = frame.total_margin().sum();
                // The title's row, over this.
                let title = ui.text_style_height(&egui::TextStyle::Heading) + around.y;
                let most = screen.size() - around - egui::vec2(0.0, title);
                if page == Page::Settings {
                    let tall = most.y.max(0.0);
                    let area = ScrollArea::vertical()
                        .max_height(tall)
                        .min_scrolled_height(tall);
                    ui.set_width(preferences::WIDTH.min(most.x));
                    let opening = std::mem::replace(&mut self.opening, ui.is_sizing_pass());
                    area.show(ui, |ui| settings.show(ui, opening));
                    return;
                }
                let size = (SIZE - around - egui::vec2(0.0, title)).min(most);
                ui.set_min_size(size);
                ui.set_max_size(size);
                match page {
                    Page::About => self.about(ui),
                    _ => self.scrolled(ui, "Every key", |ui, scroll, _| scroll.show(ui, all_keys)),
                }
            });
        if !open {
            self.shut(ctx);
        }
    }

    /// What `add` shows in the scroll area it is given: one Tab stop, whose keys scroll it.
    fn scrolled(
        &mut self,
        ui: &mut Ui,
        name: &str,
        add: impl FnOnce(&mut Ui, ScrollArea, &mut Self) -> ScrollAreaOutput<()>,
    ) {
        let region = UiBuilder::new()
            .id_salt("help scrolls")
            .sense(Sense::focusable_noninteractive())
            .accessibility_role(accesskit::Role::ScrollView);
        let out = ui.scope_builder(region, |ui| {
            let (ctx, id) = (ui.ctx().clone(), ui.unique_id());
            let mut scroll = ScrollArea::vertical()
                .id_salt((name, self.chosen))
                .auto_shrink(false);
            if self.opening {
                ctx.memory_mut(|m| m.request_focus(id));
                scroll = scroll.vertical_scroll_offset(0.0);
                // A pass that only measures the window draws nothing to take the focus.
                self.opening = ui.is_sizing_pass();
            }
            if ctx.memory(|m| m.has_focus(id)) {
                let filter = EventFilter {
                    vertical_arrows: true,
                    ..EventFilter::default()
                };
                ctx.memory_mut(|m| m.set_focus_lock_filter(id, filter));
                let line = ui.text_style_height(&egui::TextStyle::Body);
                let page = (self.shown - line).max(line);
                let by = [
                    (Key::ArrowUp, -line),
                    (Key::ArrowDown, line),
                    (Key::PageUp, -page),
                    (Key::PageDown, page),
                    (Key::Home, f32::NEG_INFINITY),
                    (Key::End, f32::INFINITY),
                ];
                for (key, by) in by {
                    if APP.take(&ctx, keys::HELP, key) {
                        let most = (self.whole - self.shown).max(0.0);
                        scroll = scroll.vertical_scroll_offset((self.offset + by).clamp(0.0, most));
                    }
                }
            }
            add(ui, scroll, self)
        });
        self.offset = out.inner.state.clamped_offset().y;
        self.whole = out.inner.content_size.y;
        self.shown = out.inner.inner_rect.height();
        (out.response).widget_info(|| WidgetInfo::labeled(accesskit::Role::ScrollView, true, name));
    }

    fn about(&mut self, ui: &mut Ui) {
        ui.label(text(
            Role::Instruction,
            concat!("Version ", env!("CARGO_PKG_VERSION")),
        ));
        let says = "tickwave is under the MIT licence or the Apache License 2.0, whichever suits \
                    you. The fonts and the crates in it have licences of their own.";
        ui.add(Label::new(says).wrap());
        let was = self.chosen;
        ui.horizontal(|ui| {
            let button = ui.text_style_height(&egui::TextStyle::Button);
            ui.set_min_height(button + 2.0 * ui.spacing().button_padding.y);
            let label = ui.label("The licence of");
            let offers = |k: usize| self.licences[k].0;
            ComboBox::from_id_salt("help licence")
                .width(330.0_f32.min(ui.available_width()))
                .show_index(ui, &mut self.chosen, self.licences.len(), offers)
                .labelled_by(label.id);
        });
        self.scrolled(ui, "The licence", |ui, scroll, help| {
            let font = Role::Code.font();
            let (one, row) = ui.fonts_mut(|f| (f.glyph_width(&font, '0'), f.row_height(&font)));
            let room = ui.available_width() - ui.spacing().scroll.allocated_width();
            let columns = (room / one).max(20.0) as usize;
            if (was, help.columns) != (help.chosen, columns) {
                let lines = help.licences[help.chosen].1.lines();
                help.lines = lines
                    .flat_map(|line| textwrap::wrap(line, columns))
                    .map(Into::into)
                    .collect();
                help.columns = columns;
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            scroll.show_rows(ui, row, help.lines.len(), |ui, rows| {
                for line in &help.lines[rows] {
                    ui.add(Label::new(text(Role::Code, line)).extend());
                }
            })
        });
    }
}

fn window(page: Page) -> Id {
    Id::unique(match page {
        Page::Settings => "settings",
        _ => "help",
    })
}

/// Whether nothing has the focus but what is in the window.
fn focus_ours(ctx: &Context, page: Page) -> bool {
    let layer = LayerId::new(Order::Middle, window(page));
    ctx.memory(egui::Memory::focused)
        .is_none_or(|id| ctx.read_response(id).is_some_and(|r| r.layer_id == layer))
}

/// Every line of both tables, those for anywhere first, by place.
fn all_keys(ui: &mut Ui) {
    let anywhere = |k: &&Keys| k.place == ANYWHERE;
    let lines: Vec<&Keys> = (APP.0.iter().filter(anywhere))
        .chain(VIEWS.0)
        .chain(APP.0.iter().filter(|k| !anywhere(k)))
        .collect();
    let mut places: Vec<Place> = Vec::new();
    for line in &lines {
        if !places.contains(&line.place) {
            places.push(line.place);
        }
    }
    let ctx = ui.ctx().clone();
    let keys = 0.36 * ui.available_width();
    let height = |role: Role| ui.text_style_height(&role.style());
    // The keys' words are smaller than what they do: down by that, the two stand level.
    let down = (height(Role::Body) - height(Role::Code)) / 2.0;
    let column = egui::Layout::top_down(egui::Align::Min);
    for place in places {
        ui.add_space(8.0);
        ui.label(text(Role::Action, place.0));
        for line in lines.iter().filter(|k| k.place == place) {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(keys, 0.0), column, |ui| {
                    ui.set_width(keys);
                    ui.add_space(down);
                    ui.add(Label::new(text(Role::Code, line.text(&ctx))).wrap());
                });
                ui.add(Label::new(line.does).wrap());
            });
        }
    }
}

/// The list in `folder`, the program's, or why it isn't there.
fn crates(folder: Option<&Path>) -> String {
    let Some(list) = folder.map(|f| f.join(LIST)) else {
        return NO_LIST.into();
    };
    match std::fs::read_to_string(&list) {
        Ok(list) => list,
        Err(why) if why.kind() == io::ErrorKind::NotFound => NO_LIST.into(),
        Err(why) => format!("Could not read {}: {why}", list.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The crates' list is read from beside the program; without one it says where a release has it.
    #[test]
    fn the_crates_are_listed_from_beside_the_program() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(crates(Some(dir.path())), NO_LIST);
        std::fs::write(dir.path().join(LIST), "- a crate 1.0.0\n").unwrap();
        assert_eq!(crates(Some(dir.path())), "- a crate 1.0.0\n");
        std::fs::write(dir.path().join(LIST), [0xff]).unwrap();
        assert!(crates(Some(dir.path())).starts_with("Could not read "));
    }
}
