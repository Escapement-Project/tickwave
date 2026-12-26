//! The panel beside the capture, the strip of tabs at the window's right edge that opens it, and
//! where these lie with the capture and the row at the foot.

use eframe::egui::accesskit::{Action, ActionData};
use eframe::egui::{
    self, Context, CursorIcon, EventFilter, Id, Key, Pos2, Rect, Role, Sense, Shape, Stroke, Ui,
    WidgetInfo, pos2, vec2,
};
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_egui::panel::Panel;
use escapement_tickwave_egui::{Palette, grip};
use serde::{Deserialize, Serialize};

use crate::keys::{self, APP};

/// The strip's width.
pub const STRIP: f32 = 84.0;
/// A tab's height, where the strip has the room for all of them.
const TAB: f32 = 58.0;
/// What a tab's drawing is drawn in.
const DRAWING: egui::Vec2 = vec2(22.0, 18.0);
/// The width of the panel's edge, which the pointer drags.
pub const EDGE: f32 = 9.0;
/// The panel's width beside the capture: at first, and at least.
pub const WIDTH: f32 = 468.0;
const NARROWEST: f32 = 360.0;
/// Its height under the capture: at first, and at least.
const HEIGHT: f32 = 280.0;
const LOWEST: f32 = 240.0;
/// What assistive technology moves the edge by at a time.
const STEP: f32 = 24.0;
/// The room between the capture and what is round it.
pub const MARGIN: f32 = 12.0;

/// What the panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tab {
    #[default]
    Channels,
    Decoders,
    Annotations,
    Measure,
    Recording,
}

impl Tab {
    pub const ALL: [Tab; 5] = [
        Tab::Channels,
        Tab::Decoders,
        Tab::Annotations,
        Tab::Measure,
        Tab::Recording,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Tab::Channels => "Channels",
            Tab::Decoders => "Decoders",
            Tab::Annotations => "Annotations",
            Tab::Measure => "Measure",
            Tab::Recording => "Recording",
        }
    }

    /// The strokes of its drawing, in `DRAWING`.
    fn drawing(self) -> &'static [&'static [[f32; 2]]] {
        match self {
            Tab::Channels => &[&[
                [1.0, 5.0],
                [6.0, 5.0],
                [6.0, 13.0],
                [14.0, 13.0],
                [14.0, 5.0],
                [21.0, 5.0],
            ]],
            Tab::Decoders => &[
                &[
                    [1.0, 5.0],
                    [13.0, 5.0],
                    [13.0, 14.0],
                    [1.0, 14.0],
                    [1.0, 5.0],
                ],
                &[[16.0, 5.0], [21.0, 5.0], [21.0, 14.0], [16.0, 14.0]],
                &[[4.0, 9.5], [10.0, 9.5]],
            ],
            Tab::Annotations => &[
                &[[1.0, 7.0], [1.0, 3.0], [21.0, 3.0], [21.0, 7.0]],
                &[[6.0, 12.0], [16.0, 12.0]],
            ],
            Tab::Measure => &[
                &[[3.0, 1.0], [3.0, 17.0]],
                &[[19.0, 1.0], [19.0, 17.0]],
                &[[6.0, 9.0], [16.0, 9.0]],
                &[[8.5, 6.5], [6.0, 9.0], [8.5, 11.5]],
                &[[13.5, 6.5], [16.0, 9.0], [13.5, 11.5]],
            ],
            Tab::Recording => &[
                &[
                    [1.0, 2.0],
                    [21.0, 2.0],
                    [21.0, 16.0],
                    [1.0, 16.0],
                    [1.0, 2.0],
                ],
                &[[5.0, 7.0], [17.0, 7.0]],
                &[[5.0, 11.0], [13.0, 11.0]],
            ],
        }
    }

    fn id(self) -> Id {
        Id::unique(("a tab at the right", self as usize))
    }
}

/// Which tab a capture has open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tabs {
    pub open: Option<Tab>,
    /// As the recording came, not as the reader has it.
    pub unasked: bool,
    /// The strip's one Tab stop: the tab last opened, or gone to by the keys.
    stop: Tab,
}

impl Tabs {
    /// With `open` as a recording has it.
    pub fn new(open: Option<Tab>) -> Self {
        Self {
            open,
            unasked: true,
            stop: open.unwrap_or_default(),
        }
    }

    pub fn show(&mut self, tab: Tab) {
        *self = Self {
            open: Some(tab),
            unasked: false,
            stop: tab,
        };
    }

    pub fn close(&mut self) {
        self.open = None;
        self.unasked = false;
    }

    /// Opens `tab`, or closes the panel where it is the one open.
    pub fn press(&mut self, tab: Tab) {
        let open = self.open != Some(tab);
        self.show(tab);
        if !open {
            self.close();
        }
    }

    /// Takes a press on the strip, which last frame drew: before anything is laid out, so that the
    /// capture has its new size as the panel comes and goes.
    pub fn take_press(&mut self, ctx: &Context) {
        let pressed = |tab: &Tab| ctx.read_response(tab.id()).is_some_and(|r| r.clicked());
        if let Some(tab) = Tab::ALL.into_iter().find(pressed) {
            self.press(tab);
        }
    }

    /// Draws the strip at `at`. Where `off` says why, it takes nothing.
    pub fn strip(&mut self, ui: &Ui, palette: &Palette, at: Rect, off: Option<&str>) {
        let painter = ui.painter();
        painter.rect_filled(at, 0.0, ui.visuals().panel_fill);
        let hair = Stroke::new(1.0, palette.hair);
        painter.vline(at.left() + 0.5, at.y_range(), hair);
        let height = ((at.height() - 6.0) / Tab::ALL.len() as f32).min(TAB);
        let focused = Tab::ALL.into_iter().find(|t| {
            // As the frame found it: a key that moves the focus moves it for the next.
            off.is_none() && ui.memory(|m| m.has_focus(t.id()))
        });
        for (k, tab) in Tab::ALL.into_iter().enumerate() {
            let top = at.top() + 6.0 + k as f32 * height;
            let rect =
                Rect::from_min_max(pos2(at.left() + 1.0, top), pos2(at.right(), top + height));
            let sense = match (off, tab == self.stop) {
                (Some(_), _) => Sense::hover(),
                (None, true) => Sense::click(),
                (None, false) => Sense::CLICK,
            };
            let response = ui.interact(rect, tab.id(), sense);
            let (open, words) = (self.open == Some(tab), tab.words());
            response.widget_info(|| WidgetInfo::labeled(Role::Tab, off.is_none(), words));
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_selected(open));
            let lit = open || (off.is_none() && response.hovered()) || focused == Some(tab);
            if open {
                painter.rect_filled(rect, 0.0, palette.raised);
                let mark = rect.with_max_x(rect.left() + 2.0);
                painter.rect_filled(mark, 0.0, palette.ink);
            } else if off.is_none() && response.hovered() {
                painter.rect_filled(rect, 0.0, palette.wash);
            }
            let ink = match (off, lit) {
                (Some(_), _) => palette.ink_2.gamma_multiply(0.5),
                (None, true) => palette.ink,
                (None, false) => palette.ink_2,
            };
            let font = desktop::Role::Label.font();
            let word = painter.layout_no_wrap(words.into(), font, ink);
            let gap = ((height - DRAWING.y - word.size().y) / 3.0).min(7.0);
            // In the least window there is room for the word alone.
            let drawn = if gap < 3.0 { 0.0 } else { DRAWING.y + gap };
            let top = (rect.center().y - (drawn + word.size().y) / 2.0).round();
            let corner = pos2((rect.center().x - DRAWING.x / 2.0).round(), top);
            for stroke in tab.drawing().iter().filter(|_| drawn > 0.0) {
                let points: Vec<Pos2> = (stroke.iter()).map(|&at| corner + at.into()).collect();
                painter.add(Shape::line(points, Stroke::new(1.6, ink)));
            }
            let under = pos2(rect.center().x - word.size().x / 2.0, top + drawn);
            painter.galley(under, word, ink);
            if let Some(why) = off {
                response.on_hover_text(why);
            }
        }
        if let Some(tab) = focused {
            self.follow_keys(ui, tab);
        }
    }

    /// ↑ ↓ go to the tab above and below the focused `tab`, round the ends, and Home and End to the
    /// first and the last. Enter is its press.
    fn follow_keys(&mut self, ui: &Ui, tab: Tab) {
        let filter = EventFilter {
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(tab.id(), filter));
        let n = Tab::ALL.len();
        let at = tab as usize;
        let to = match APP.taken(ui.ctx(), keys::SIDE).first() {
            Some((Key::ArrowDown, _)) => (at + 1) % n,
            Some((Key::ArrowUp, _)) => (at + n - 1) % n,
            Some((Key::Home, _)) => 0,
            Some((Key::End, _)) => n - 1,
            _ => return,
        };
        self.stop = Tab::ALL[to];
        ui.memory_mut(|m| m.request_focus(self.stop.id()));
        ui.request_repaint();
    }
}

/// Where the panel is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat {
    Beside,
    /// Across the capture's foot, where the window is too narrow for both.
    Under,
    /// In the capture's place, where the window is too low for that too.
    Over,
}

/// Where what is under the toolbar lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub capture: Rect,
    pub strip: Rect,
    pub foot: Rect,
    /// The panel, its seat, and its edge where it meets the capture.
    pub panel: Option<(Seat, Rect, Rect)>,
}

/// The panel's size as the reader set it, one for every tab and every capture.
#[derive(Clone, Copy, Debug)]
pub struct Size {
    pub width: f32,
    height: f32,
    /// The most the window leaves the panel, where it was last laid out.
    most: f32,
    /// How far from the edge's middle the pointer took hold of it.
    held: f32,
}

impl Default for Size {
    fn default() -> Self {
        Self::new(WIDTH)
    }
}

impl Size {
    pub fn new(width: f32) -> Self {
        Self {
            width,
            height: HEIGHT,
            most: f32::INFINITY,
            held: 0.0,
        }
    }

    pub fn edge() -> Id {
        Id::unique("the edge of the panel")
    }

    /// Lays out `all`: the strip at its right, over a row `foot` tall across it, and the rest
    /// between the capture and the panel, where one is `open`. Under the capture, the panel leaves
    /// it `keeps`. Follows the panel's edge first; whether the reader has just let go of it.
    pub fn room(
        &mut self,
        ctx: &Context,
        all: Rect,
        foot: f32,
        open: bool,
        keeps: f32,
    ) -> (Room, bool) {
        let foot = all.with_min_y((all.bottom() - foot).max(all.top()));
        let above = all.with_max_y(foot.top());
        let strip = above.with_min_x((above.right() - STRIP).max(above.left()));
        let left = above.with_max_x(strip.left());
        let mut room = Room {
            capture: left,
            strip,
            foot,
            panel: None,
        };
        if !open {
            return (room, false);
        }
        let widest = left.width() - EDGE - Panel::PLOT_AT_LEAST - 2.0 * MARGIN;
        let tallest = left.height() - EDGE - keeps;
        let seat = match (widest >= NARROWEST, tallest >= LOWEST) {
            (true, _) => Seat::Beside,
            (_, true) => Seat::Under,
            _ => Seat::Over,
        };
        let mut resized = false;
        if seat != Seat::Over {
            let (size, least, most) = match seat {
                Seat::Beside => (&mut self.width, NARROWEST, widest),
                _ => (&mut self.height, LOWEST, tallest),
            };
            self.most = most;
            let now = size.clamp(least, most);
            let mut to = asked(ctx, now);
            resized = to.is_some();
            if let Some(edge) = ctx.read_response(Self::edge()) {
                resized |= edge.drag_stopped();
                if let Some(at) = edge.interact_pointer_pos() {
                    let at = match seat {
                        Seat::Beside => left.right() - at.x,
                        _ => left.bottom() - at.y,
                    };
                    if edge.drag_started() {
                        self.held = at - now;
                    }
                    if edge.dragged() {
                        to = Some(at - self.held);
                    }
                }
            }
            if let Some(to) = to {
                *size = to.clamp(least, most).round();
            }
        }
        let (capture, edge_at, panel) = match seat {
            Seat::Beside => {
                let x = left.right() - self.width.clamp(NARROWEST, widest).floor();
                let edge = left.with_max_x(x).with_min_x(x - EDGE);
                (left.with_max_x(x - EDGE), edge, left.with_min_x(x))
            }
            Seat::Under => {
                let y = left.bottom() - self.height.clamp(LOWEST, tallest).floor();
                let edge = left.with_max_y(y).with_min_y(y - EDGE);
                (left.with_max_y(y - EDGE), edge, left.with_min_y(y))
            }
            Seat::Over => (left, left.with_max_y(left.top()), left),
        };
        room.capture = capture;
        room.panel = Some((seat, panel, edge_at));
        (room, resized)
    }

    /// Draws the panel's ground and its edge, which the pointer drags.
    pub fn ground(&self, ui: &Ui, palette: &Palette, (seat, panel, edge): (Seat, Rect, Rect)) {
        let painter = ui.painter();
        painter.rect_filled(panel, 0.0, palette.raised);
        if seat == Seat::Over {
            return;
        }
        let down = seat == Seat::Beside;
        let response = ui.interact(edge, Self::edge(), Sense::DRAG);
        let (name, now, least) = match down {
            true => ("Width of the panel", panel.width(), NARROWEST),
            false => ("Height of the panel", panel.height(), LOWEST),
        };
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Splitter, true, name);
            info.value = Some(now.into());
            info
        });
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_min_numeric_value(least.into());
            node.set_max_numeric_value(self.most.floor().into());
            node.set_numeric_value_step(STEP.into());
            for action in [Action::Increment, Action::Decrement, Action::SetValue] {
                node.add_action(action);
            }
        });
        let lit = response.hovered() || response.dragged();
        if lit {
            ui.set_cursor_icon(match down {
                true => CursorIcon::ResizeHorizontal,
                false => CursorIcon::ResizeVertical,
            });
        }
        painter.rect_filled(edge, 0.0, ui.visuals().panel_fill);
        let hair = Stroke::new(1.0, palette.hair);
        if down {
            painter.vline(edge.left() + 0.5, edge.y_range(), hair);
            painter.vline(edge.right() - 0.5, edge.y_range(), hair);
        } else {
            painter.hline(edge.x_range(), edge.top() + 0.5, hair);
            painter.hline(edge.x_range(), edge.bottom() - 0.5, hair);
        }
        let room = if down { edge.height() } else { edge.width() };
        grip::bar(palette, painter, grip::EDGE, edge.center(), down, room, lit);
    }
}

/// The size assistive technology asks for the panel, now `now`.
fn asked(ctx: &Context, now: f32) -> Option<f32> {
    let edge = Size::edge();
    ctx.input(|i| {
        let times = |action| i.num_accesskit_action_requests(edge, action) as f32;
        let steps = times(Action::Increment) - times(Action::Decrement);
        let set = i.accesskit_action_requests(edge, Action::SetValue).last();
        match set.and_then(|r| r.data.as_ref()) {
            Some(ActionData::NumericValue(to)) => Some(*to as f32),
            _ => (steps != 0.0).then_some(now + steps * STEP),
        }
    })
}
