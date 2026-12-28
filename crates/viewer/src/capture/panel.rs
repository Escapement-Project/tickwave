//! The capture as the window lays it out: the plot, the panel beside it with what each of its tabs
//! holds, the strip of tabs, and under them the shelf and the foot.

use eframe::egui::{self, Id, Key, Popup, Rect, Response, Ui, UiBuilder};
use escapement_tickwave_egui::Palette;

use super::{Capture, Drawn};
use crate::capture_list::Listed;
use crate::keys::{self, APP};
use crate::look;
use crate::side::{MARGIN, Room, Seat, Size, Tab};

/// The details' label for the same.
pub const READ_BY: &str = "Read by programs";
/// The details' rows whose values are figures alone, set in the figures font.
const FIGURES: [&str; 4] = ["Length", "One tick", "Size", "Content id"];

/// What `Capture::body` laid out.
pub struct Body {
    /// Left under all of it, for the window's own row.
    pub foot: Rect,
    /// The graph, where it draws the timeline or a persistence view.
    pub plot: Option<Response>,
    pub listed: Listed,
    /// The reader has just set the panel's width or the shelf's height.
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
        self.tab_before = None;
    }

    /// Lays the capture out in `ui`, over a row `foot` tall that it leaves: its own foot and the
    /// shelf over that, and above them the plot, the strip of tabs at the right, and the open tab's
    /// panel between them in the `size` the reader gave it, or under the plot or over it where the
    /// window is too small for both. `read` says when a program read what the viewer shows. What a
    /// tab holds takes nothing while `converting`.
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
        self.stand_note();
        self.shelf.set_height(size.shelf);
        self.tabs.take_press(&ctx);
        let all = ui.available_rect_before_wrap();
        let below = all.with_min_y((all.bottom() - foot).max(all.top()));
        let parts = self.shelf.room(all.with_max_y(below.top()));
        let mut room = |open| size.room(&ctx, parts.above, 0.0, open, self.keeps);
        let (mut at, resized) = room(self.tabs.open.is_some());
        let over = |at: &Room| matches!(at.panel, Some((Seat::Over, ..)));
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
        let Drawn { plot, shown, focus } = ui
            .scope_builder(plot, |ui| self.show(ui, palette, parts.shelf.height()))
            .inner;
        self.follow_ends(&ctx);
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
                Tab::Measure => self.measure_tab(panel, palette),
                Tab::Recording => self.recording_tab(panel, palette, read),
            }
        }
        let dragged = self.shelved(ui, palette, parts, (&shown, focus));
        size.shelf = self.shelf.height();
        self.ask_of_note(&ctx, palette);
        self.leave_panel(ui, plot.as_ref(), within, over(&at), popup);
        self.right_click_menu(&ctx);
        Body {
            foot: below,
            plot,
            listed,
            resized: resized || dragged,
        }
    }

    /// Escape with the focus in the `panel` gives it to `plot`, as the shelf's does, and puts away a
    /// panel that lies `over` that. Not where something `popup` took the key.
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
        let left = focus.is_none() && was_in && !popup;
        if left && APP.take(ui.ctx(), keys::TAB, Key::Escape) {
            if over {
                self.tabs.close();
                self.tab_before = None;
            }
            plot.request_focus();
            ui.request_repaint();
            return;
        }
        self.in_panel = focus.is_some_and(|focus| holds(ui.ctx(), panel, focus));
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
