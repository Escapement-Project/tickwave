//! The capture as the window lays it out: the plot, the panel beside it with what each of its tabs
//! holds, and the strip of tabs.

use eframe::egui::{self, Id, Key, Popup, Rect, Response, Ui, UiBuilder};
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::panel::menu_item;
use escapement_tickwave_egui::split::Split;

use super::right_click::On;
use super::{Capture, MERGE_UNEDITED};
use crate::annotation_edit::{self, Document};
use crate::asked::READ_BY;
use crate::capture_list::Listed;
use crate::keys::{self, APP};
use crate::look;
use crate::navigation::DestinationRequest;
use crate::side::{MARGIN, Room, Seat, Size, Tab};

/// A decoder's row, and how many of them show at most: past that they scroll. A low panel shows
/// fewer, as many as this share of it holds.
const ROW: f32 = 34.0;
const ROWS: usize = 4;
const SHARE: f32 = 0.35;
/// The share of the panel's height the annotation chosen has under the list, and its least and its
/// most.
const CHOSEN: f32 = 0.3;
const CHOSEN_HEIGHT: std::ops::RangeInclusive<f32> = 84.0..=200.0;
/// The details' rows whose values are figures alone, set in the figures font.
const FIGURES: [&str; 4] = ["Length", "One tick", "Size", "Content id"];

/// What `Capture::body` laid out.
pub struct Body {
    /// Left for the row at the foot.
    pub foot: Rect,
    /// The graph, where it draws the timeline or a persistence view.
    pub plot: Option<Response>,
    pub listed: Listed,
    /// The reader has just set the panel's width.
    pub resized: bool,
}

impl Capture {
    /// The panel's tab, where one is open.
    pub fn tab(&self) -> Option<Tab> {
        self.tabs.open
    }

    /// Opens `tab`, or closes the panel where it is the one open.
    pub fn press_tab(&mut self, tab: Tab) {
        self.tabs.press(tab);
    }

    /// Lays the capture out in `ui`, over a row `foot` tall at its foot: the plot, the strip of
    /// tabs at the right, and the open tab's panel between them in the `size` the reader gave it,
    /// or under the plot or over it where the window is too small for both. `read` says when a
    /// program read what the viewer shows. What a tab holds takes nothing while `converting`.
    pub fn body(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        size: &mut Size,
        foot: f32,
        (read, converting): (&str, bool),
    ) -> Body {
        let ctx = ui.ctx().clone();
        // One that is open takes this frame's Escape.
        let popup = Popup::is_any_open(&ctx) || ctx.memory(|m| m.top_modal_layer().is_some());
        self.follow_document(&ctx);
        if let Some(tab) = self.brings.take() {
            self.tabs.show(tab);
        }
        self.tabs.take_press(&ctx);
        let all = ui.available_rect_before_wrap();
        let mut room = |open| size.room(&ctx, all, foot, open, self.keeps);
        let (mut at, resized) = room(self.tabs.open.is_some());
        let over = |at: &Room| matches!(at.panel, Some((Seat::Over, ..)));
        // A recording opens on its plot.
        if over(&at) && self.tabs.unasked {
            self.tabs.open = None;
            at = room(false).0;
        }
        // A picture is of the plot, which the panel would lie over.
        if over(&at) && self.picture.next() {
            at = room(false).0;
        }
        let tab = self.tabs.open.filter(|_| at.panel.is_some());
        let mut plot = UiBuilder::new()
            .id_salt("plot")
            .max_rect(at.capture.shrink(MARGIN))
            .layout(egui::Layout::top_down(egui::Align::Min));
        if over(&at) {
            plot = plot.invisible();
        }
        let plot = ui
            .scope_builder(plot, |ui| self.show(ui, palette, tab))
            .inner;
        self.measure(&ctx, plot.as_ref(), tab);
        self.tabs.strip(ui, palette, at.strip, None);
        let mut listed = Listed::default();
        let mut within = None;
        if let Some((tab, placed)) = tab.zip(at.panel) {
            size.ground(ui, palette, placed);
            let (_, at, _) = placed;
            // Each tab under an id of its own, which keeps its scroll while another shows.
            let builder = UiBuilder::new()
                .id_salt(("tab", tab as usize))
                .max_rect(at)
                .layout(egui::Layout::top_down(egui::Align::Min));
            let panel = &mut ui.new_child(builder);
            panel.shrink_clip_rect(at);
            within = Some(panel.unique_id());
            panel.spacing_mut().item_spacing.y = 0.0;
            match tab {
                Tab::Channels => listed = self.channels_tab(panel, palette, converting),
                Tab::Decoders => self.decoders_tab(panel, palette, &mut size.split),
                Tab::Annotations => self.annotations_tab(panel, palette),
                Tab::Measure => self.measure_tab(panel, palette),
                Tab::Recording => self.recording_tab(panel, palette, read),
            }
        }
        self.leave_panel(ui, plot.as_ref(), within, over(&at), popup);
        self.right_click_menu(&ctx);
        Body {
            foot: at.foot,
            plot,
            listed,
            resized,
        }
    }

    /// Brings `tab` up in the panel, where one is open: from the next frame, as this one has laid
    /// the panel out. A note's form with changes in it stays.
    pub(super) fn bring(&mut self, ctx: &egui::Context, tab: Tab) {
        let form = self.annotating.editor_open && self.tabs.open == Some(Tab::Annotations);
        let occupied = || (self.annotating.editing.document()).and_then(Document::occupied);
        let stays = form && occupied().is_some();
        if !stays && self.tabs.open.is_some_and(|open| open != tab) {
            self.brings = Some(tab);
            ctx.request_repaint();
        }
    }

    /// Escape with the focus in the `panel` gives it to `plot`, as the decoder panel's does, and
    /// puts away a panel that lies `over` that. Not where something `popup` took the key.
    fn leave_panel(
        &mut self,
        ui: &Ui,
        plot: Option<&Response>,
        panel: Option<Id>,
        over: bool,
        popup: bool,
    ) {
        let focus = ui.memory(|m| m.focused());
        let was_in = std::mem::take(&mut self.in_panel);
        let (Some(panel), Some(plot)) = (panel, plot) else {
            return;
        };
        let left = match focus {
            // The decoder panel has given it already.
            Some(focus) => over && focus == plot.id,
            None => was_in && !popup && APP.take(ui.ctx(), keys::TAB, Key::Escape),
        };
        if left {
            if over {
                self.tabs.close();
            }
            plot.request_focus();
            ui.request_repaint();
            return;
        }
        self.in_panel = focus.is_some_and(|focus| holds(ui.ctx(), panel, focus));
    }

    /// The decoders: Add decoder…, a row an analysis with its Settings…, and under them what the
    /// analyses found: the items, and the one selected under those, `split` between them.
    fn decoders_tab(&mut self, ui: &mut Ui, palette: &Palette, split: &mut Split) {
        let failed = (self.decoding.decode.as_ref()).is_some_and(|(d, _)| d.failure().is_some());
        let settings = (self.decoding.decode.as_ref()).and_then(|(d, _)| d.settings());
        let (mut start, mut switch) = (false, false);
        look::head(ui, "Decoders", None, |ui| {
            if let Some(settings) = settings {
                let more = ui.menu_button("⋯", |ui| {
                    let words = egui::Button::new(settings.switch);
                    switch = menu_item(ui, settings.can_switch, words);
                });
                crate::lines::named(ui, &more.response, "More for the decoders");
            }
            if failed {
                start = ui.button("Start with no decoders").clicked();
                return;
            }
            // One that is still being bound takes none yet.
            let ready = self.decoding.decode.is_none() || settings.is_some();
            let add = ui.add_enabled(ready, egui::Button::new("Add decoder…"));
            if add.clicked() {
                self.add_decoder(ui);
            }
        });
        if start {
            self.decoding.problem = None;
            self.start_decoding(ui.ctx(), Recipe::default());
        }
        let Some((decode, state)) = &mut self.decoding.decode else {
            look::band(ui, |ui| ui.label(look::quiet(ui, "No decoders yet.")));
            return;
        };
        if switch {
            decode.switch_settings(state);
        }
        let analyses = decode.analyses();
        if analyses.is_empty() {
            if !decode.busy() && !failed {
                look::band(ui, |ui| ui.label(look::quiet(ui, "No decoders yet.")));
            }
            return;
        }
        let fit = (ui.available_height() * SHARE / ROW) as usize;
        let shown = analyses.len().min(ROWS).min(fit.max(1)) as f32;
        let most = shown * ROW + (shown - 1.0);
        look::boxed_rows(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("the decoders")
                .max_height(most)
                .min_scrolled_height(most)
                .show(ui, |ui| {
                    for (k, bound) in analyses.iter().enumerate() {
                        if k > 0 {
                            look::rule(ui);
                        }
                        let on = match &bound.on {
                            Some(on) => format!("on {on}"),
                            None => bound.channels.join(", "),
                        };
                        let name = &bound.name;
                        let edit = look::titled_row(ui, palette, ROW, (name, &on), |ui| {
                            let button = ui.button("Settings…");
                            crate::lines::named(ui, &button, &format!("Settings of {name}"));
                            button
                        });
                        if edit.clicked() {
                            state.edit_decoder(&bound.id, &edit);
                        }
                    }
                });
        });
        look::rule(ui);
        // The parts of the decoder panel stand as far apart as in any other window.
        ui.spacing_mut().item_spacing = ui.ctx().global_style().spacing.item_spacing;
        ui.spacing_mut().interact_size.y = look::TALL;
        state.panel.split = *split;
        decode.panel(ui, state, palette);
        *split = state.panel.split;
        if let Some(menu) = state.take_menu() {
            self.right_click.ask(menu.at, On::Item(menu.item));
        }
    }

    /// Opens the decoder dialog on what can be added, over a decode of none where nothing decodes.
    fn add_decoder(&mut self, ui: &mut Ui) {
        if self.decoding.decode.is_none() {
            self.decoding.problem = None;
            self.start_decoding(ui.ctx(), Recipe::default());
        }
        if let Some((_, state)) = &mut self.decoding.decode {
            state.add_decoder(ui);
        }
    }

    fn start_decoding(&mut self, ctx: &egui::Context, recipe: Recipe) {
        (self.decoding).start(ctx, &self.source, &self.annotating.viewed, recipe);
    }

    /// The annotations: the list with its search and its kinds over the one chosen, or with Edit
    /// on, the form in their place.
    fn annotations_tab(&mut self, ui: &mut Ui, palette: &Palette) {
        let editable = self.stage.merging().is_none();
        let mut pressed = false;
        look::head(ui, "Annotations", None, |ui| {
            let edit = egui::Button::selectable(self.annotating.editor_open, "Edit")
                .frame_when_inactive(true);
            pressed = (ui.add_enabled(editable, edit))
                .on_disabled_hover_text(MERGE_UNEDITED)
                .clicked();
        });
        if pressed {
            self.annotating.editor_open ^= true;
            self.toggle_editor(ui.ctx());
        }
        if self.annotating.editor_open {
            let plot = annotation_edit::Plot {
                selection: self.state.selection.clone(),
                cursors: self.cursors.resolved_ticks(),
            };
            look::band(ui, |ui| self.annotating.editing.show(ui, &plot, palette));
            return;
        }
        self.navigating.navigation.left_out_ui(ui);
        // As tall whichever is chosen, so the list stays as it is while the reader goes through it.
        let whole = ui.available_height();
        let chosen = (whole * CHOSEN)
            .clamp(*CHOSEN_HEIGHT.start(), *CHOSEN_HEIGHT.end())
            .round();
        let list = egui::vec2(ui.available_width(), (whole - chosen).max(0.0));
        let layout = egui::Layout::top_down(egui::Align::Min);
        let target = ui
            .allocate_ui_with_layout(list, layout, |ui| {
                let target = self.navigating.navigation.panel(ui);
                ui.set_min_height(list.y);
                target
            })
            .inner;
        egui::ScrollArea::vertical()
            .id_salt("the annotation chosen")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                look::band(ui, |ui| {
                    self.annotating.details(
                        ui,
                        palette,
                        self.navigating.navigation.selected(),
                        &self.channels,
                        &self.viewer,
                    );
                });
            });
        match target {
            Some(DestinationRequest::Destination(to)) => {
                if let Some(id) = self.navigating.navigation.selected_id() {
                    (self.navigating).show(&mut self.state, &id, Some(to), self.length);
                }
            }
            Some(DestinationRequest::Id(id)) => {
                self.navigating.citation = None;
                self.navigating.problem = None;
                self.navigating.target = Some(id);
                self.poll_navigation();
            }
            Some(DestinationRequest::Menu { id, at }) => {
                self.right_click.ask(at, On::Note(id));
            }
            None => {}
        }
    }

    /// The recording's details, a label and a value a row, the last saying when a program `read`
    /// what the viewer shows.
    fn recording_tab(&mut self, ui: &mut Ui, palette: &Palette, read: &str) {
        look::head(ui, &self.source.name(), None, |_| {});
        egui::ScrollArea::vertical()
            .id_salt("recording details")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                look::band(ui, |ui| {
                    egui::Grid::new("recording details")
                        .num_columns(2)
                        .spacing([14.0, 6.0])
                        .show(ui, |ui| {
                            let rows = self.details.iter().map(|(l, v)| (l.as_str(), v.as_str()));
                            for (label, value) in rows.chain([(READ_BY, read)]) {
                                ui.label(egui::RichText::new(label).weak());
                                ui.add(egui::Label::new(detail(label, value, palette)).wrap());
                                ui.end_row();
                            }
                        });
                });
            });
    }
}

/// Whether the widget `id` is in the `panel` drawn this frame, scrolled out of view or not.
fn holds(ctx: &egui::Context, panel: Id, mut id: Id) -> bool {
    ctx.viewport(|v| {
        while id != panel {
            match v.this_pass.widgets.get(id) {
                Some(widget) if widget.parent_id != id => id = widget.parent_id,
                _ => return false,
            }
        }
        true
    })
}

/// A details row's value, in the figures font where it is figures alone.
pub(super) fn detail(label: &str, value: &str, palette: &Palette) -> egui::RichText {
    let text = egui::RichText::new(value);
    match FIGURES.contains(&label) {
        true => text.font(palette.figures.clone()),
        false => text,
    }
}
