//! The capture as the window lays it out: the plot, the channels' panel beside it, and under them the
//! shelf with its foot.

use eframe::egui::{self, Id, Key, Popup, Rect, Response, Ui, UiBuilder, vec2};
use escapement_tickwave_egui::Palette;

use super::{Capture, Drawn};
use crate::capture_list::Asked;
use crate::keys::{self, APP};
use crate::side::{MARGIN, Room, Seat, Size};

/// What `Capture::body` laid out.
pub struct Body {
    /// What the reader asked of a capture that is shaped that makes it anew.
    pub asked: Option<Asked>,
    /// The reader has just set the panel's width or the shelf's height.
    pub resized: bool,
}

impl Capture {
    /// Lays the capture out in `ui`: its foot and the shelf over that, and above them the plot, and
    /// where it is open the channels' panel beside that in the `size` the reader gave it, or under the
    /// plot or over it where the window is too small for both. What a capture is shaped with takes
    /// nothing while `converting`.
    pub fn body(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        size: &mut Size,
        converting: bool,
    ) -> Body {
        let ctx = ui.ctx().clone();
        // One that is open takes this frame's Escape.
        let popup = Popup::is_any_open(&ctx) || ctx.memory(|m| m.top_modal_layer().is_some());
        self.follow_document(&ctx);
        self.stand_note();
        self.folding.take_notes(&self.navigating.navigation);
        self.shelf.set_height(size.shelf);
        let all = ui.available_rect_before_wrap();
        let parts = self.shelf.room(all);
        let mut room = |open| size.room(&ctx, parts.above, open, self.keeps);
        let (mut at, resized) = room(self.channels_open);
        // Over the plot, it leaves the recording's corner in sight.
        if let (Some((Seat::Over, panel, _)), Some(corner)) = (&mut at.panel, self.beside()) {
            panel.min.y = corner.lane.bottom() + MARGIN;
        }
        let over = |at: &Room| matches!(at.panel, Some((Seat::Over, ..)));
        // A picture is of the plot, which the panel would lie over.
        if over(&at) && self.picture.next() {
            at = room(false).0;
        }
        // The corner and the strip leave room of their own over them.
        let inside = Rect {
            min: at.capture.min + vec2(MARGIN, 0.0),
            max: at.capture.max - vec2(MARGIN, MARGIN),
        };
        let mut plot = UiBuilder::new()
            .id_salt("plot")
            .max_rect(inside)
            .layout(egui::Layout::top_down(egui::Align::Min));
        if over(&at) {
            plot = plot.invisible();
        }
        // Save writes what the list said when it was pressed, and a capture converted again takes the
        // list as it stands once it's done.
        let idle = !self.saving() && !converting;
        let Drawn { plot, shown, focus } = ui
            .scope_builder(plot, |ui| {
                self.show(ui, palette, parts.shelf.height(), idle)
            })
            .inner;
        self.follow_ends(&ctx);
        let mut shut = false;
        let mut within = None;
        if let Some(placed) = at.panel {
            size.ground(ui, palette, placed);
            let (_, at, _) = placed;
            let builder = UiBuilder::new()
                .id_salt("channels")
                .max_rect(at)
                .layout(egui::Layout::top_down(egui::Align::Min));
            let panel = &mut ui.new_child(builder);
            panel.shrink_clip_rect(at);
            within = Some(panel.unique_id());
            panel.spacing_mut().item_spacing.y = 0.0;
            shut = self.channels_panel(panel, palette);
        }
        if shut {
            self.channels_open = false;
            if let Some(plot) = &plot {
                plot.request_focus();
            }
        }
        let dragged = self.shelved(ui, palette, parts, (&shown, focus));
        size.shelf = self.shelf.height();
        self.ask_of_note(&ctx, palette);
        self.leave_panel(ui, plot.as_ref(), within, over(&at), popup);
        self.right_click_menu(&ctx);
        self.folding.say(&ctx, palette, parts.foot);
        Body {
            asked: self.take_asked(),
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
        if left && APP.take(ui.ctx(), keys::CHANNELS, Key::Escape) {
            if over {
                self.channels_open = false;
            }
            plot.request_focus();
            ui.request_repaint();
            return;
        }
        self.in_panel = focus.is_some_and(|focus| holds(ui.ctx(), panel, focus));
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
