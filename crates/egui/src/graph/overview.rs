//! The whole recording small over a graph's time axis (`Graph::overview`): how much happens on its
//! digital channels, its first trace over that, and what is marked in it. The window is a raised
//! piece of it, the lens, and two curves run from the lens's ends down to the plot's.

use std::sync::Arc;

use egui::epaint::CubicBezierShape;
use egui::{Color32, EventFilter, Mesh, Rangef, Shape};
use escapement_tickwave_view::{Answer, Drawn, StripAnswer};

use super::*;
use crate::palette::mix;

/// The room over the strip, the strip's height, and that of the lane under it, which the curves run
/// down and the cursors' flags stand in, in points.
pub(super) const OVER: f32 = 8.0;
pub(super) const STRIP: f32 = 40.0;
pub(super) const LANE: f32 = 30.0;

/// How far the digital columns' foot is over the strip's, and the trace's top under the strip's.
const PAD: f32 = 7.0;
/// How far apart the digital columns are, how wide each is and how opaque, and how tall the tallest is
/// of the strip, under a trace and alone.
const EVERY: f32 = 2.0;
const WIDE: f32 = 1.4;
const FAINT: f32 = 0.34;
const TALLEST: [f32; 2] = [0.42, 0.62];
/// The trace's height of the strip's, and its line's weight.
const TRACED: f32 = 0.46;
const LINE: f32 = 1.2;

/// The lens is never narrower.
const LEAST: f32 = 10.0;
/// The lens's edge and its corners.
const EDGE: f32 = 1.5;
const ROUND: f32 = 4.0;
/// How opaque the page is over the rest of the strip.
const OUTSIDE: f32 = 0.58;
/// How near an end of the lens the pointer takes hold of it, and a finger; at the whole recording,
/// where the lens can't move, how near.
const HOLD: f32 = 7.0;
const FINGER: f32 = 16.0;
const HOLD_WHOLE: f32 = 20.0;
/// A press this far outside the lens still takes hold of it.
const BESIDE: f32 = 5.0;
/// The least width of a lens that shows its grips.
const GRIPPED: f32 = 40.0;

/// An error's mark, a listed row's, what is selected's, and the hatch over what isn't searched yet.
const ERROR: Vec2 = vec2(3.0, 6.0);
const LISTED: Vec2 = vec2(1.5, 6.0);
const SELECTED: Vec2 = vec2(3.0, 13.0);
const UNSEARCHED: f32 = 8.0;

/// The room a recording still being written has at the strip's end, at most and of the strip's
/// width; and how much of the rest it fills as it is drawn smaller to go on.
const ROOM: (f32, f32) = (172.0, 0.3);
const FILLS: f64 = 0.86;

/// A button left of the strip.
const BUTTON: Vec2 = vec2(28.0, 26.0);
/// The names of those buttons, and their keys.
const BACK: &str = "Back to what was shown before";
const FORWARD: &str = "Forward again";
const WHOLE: &str = "The whole capture";
const SHOW_WHOLE: &str = "Show the whole capture";

/// Where the `k`th of them starts, or for 3, where the room past them does.
pub(super) fn button_left(layout: &Layout, k: usize) -> f32 {
    layout.gutter.left() + 7.0 + k as f32 * (BUTTON.x + 2.0)
}

/// What `Graph::overview` shows besides the recording. A host builds one with `default` and sets its
/// fields.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Overview<'a> {
    /// Whether the host has a window to go back to, and one to go forward to (`Shown::goes`).
    pub leads: [bool; 2],
    /// Where each error of the recording is, in axis ticks, in order. A graph with a decode
    /// (`Graph::decoded`) marks what that finds instead, and so `searched`.
    pub errors: &'a [i64],
    /// How far the search for them has come; None where there is none, or it is done.
    pub searched: Option<i64>,
    /// Where the rows of a list the host has open start, in axis ticks, in order.
    pub listed: &'a [i64],
    /// What the strip's end says of a recording still being written, and whether nothing comes.
    pub says: Option<(&'a str, bool)>,
    /// How much of `Corner::lane` the host draws in, in points from its right end: the graph puts
    /// nothing there.
    pub keeps: f32,
}

/// The names' column beside the strip and beside the lane under it (`Shown::corner`), where a host
/// can stand what it says of the recording and does with it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Corner {
    /// Left of the strip, as tall, and with `Graph::taking` clear of the bar at its start.
    pub name: Rect,
    /// Left of the lane, as tall, past back, forward and the whole recording.
    pub lane: Rect,
}

impl Corner {
    /// Of a graph that lies as `layout` has it, where that has the strip, `clear` of what stands left
    /// of that.
    pub(super) fn of(layout: &Layout, clear: f32) -> Option<Self> {
        let (strip, lane) = (layout.overview?, layout.strip?);
        let to = strip.left();
        Some(Self {
            name: Rect::from_x_y_ranges(layout.gutter.left()..=to - clear, strip.y_range()),
            lane: Rect::from_x_y_ranges(button_left(layout, 3)..=to, lane.y_range()),
        })
    }
}

/// Where the reader asks to go by the buttons left of the strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goes {
    Back,
    Forward,
}

/// The strip as it lies this frame.
#[derive(Clone, Debug)]
pub(super) struct Lies {
    pub rect: Rect,
    pub extent: Range<i64>,
    /// Its ticks across it, but for the room at its end.
    pub view: View,
    /// The least that an end of the lens may leave in it, where that isn't what the plot can draw:
    /// such a lens is held by its ends however narrow, from beside it too.
    pub least: Option<i64>,
}

/// What a press took hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    /// An end of the lens: its start, or its end.
    End {
        start: bool,
    },
    Middle,
    /// Outside the lens, which comes there.
    Elsewhere,
    /// At the whole recording, between its ends.
    Nothing,
}

/// The lens held: what by, the window as the press found it, and where the press was across.
#[derive(Clone, Debug)]
struct Holding {
    part: Part,
    from: Range<i64>,
    press: f32,
    moved: bool,
}

/// What the strip keeps from frame to frame.
#[derive(Clone, Debug, Default)]
pub(super) struct Kept {
    holding: Option<Holding>,
    /// The ticks the strip has room for, while the recording grows.
    spans: i64,
    picture: Option<Picture>,
    marks: Option<Marked>,
}

#[cfg(feature = "decode")]
impl Kept {
    /// Whether the lens is held.
    pub(super) fn held(&self) -> bool {
        self.holding.is_some()
    }
}

/// What both of the strip's kept drawings are drawn by: where, its ticks, and its colours.
#[derive(Clone, Debug, PartialEq)]
struct Drawing {
    rect: Rect,
    ticks: Range<i64>,
    width: f32,
    pixels_per_point: f32,
    inks: [Color32; 7],
}

/// The recording in the strip, kept until what it draws is another.
#[derive(Clone, Debug)]
struct Picture {
    by: Drawing,
    /// What its columns were read from last.
    answer: Arc<Answer>,
    counts: Arc<[f64]>,
    shapes: Arc<[Shape]>,
}

/// The errors' marks and the hatch, kept as `Picture` is.
#[derive(Clone, Debug)]
struct Marked {
    by: Drawing,
    errors: Arc<[i64]>,
    listed: Arc<[i64]>,
    searched: Option<i64>,
    mesh: Arc<Mesh>,
}

impl Lies {
    /// Tick `t`'s place across, inside the recording.
    pub(super) fn x(&self, t: i64) -> f32 {
        (self.view).x(t.clamp(self.extent.start, self.extent.end) as f64)
    }

    /// The lens over `window`.
    fn lens(&self, window: &Range<i64>) -> Rangef {
        let (a, b) = (self.x(window.start), self.x(window.end));
        let short = (LEAST - (b - a)).max(0.0) / 2.0;
        let end = self.x(self.extent.end).max(self.rect.left() + LEAST);
        let a = (a - short).min(end - LEAST).max(self.rect.left());
        Rangef::new(a, (b + short).max(a + LEAST).min(end))
    }

    /// Whether `window` is the whole recording.
    pub(super) fn whole(&self, window: &Range<i64>) -> bool {
        window.start <= self.extent.start && window.end >= self.extent.end
    }

    /// What a press at `x` across takes hold of, by a finger or not.
    fn part(&self, window: &Range<i64>, x: f32, finger: bool) -> Part {
        let lens = self.lens(window);
        let near = |reach: f32| match (x - lens.min, lens.max - x) {
            (a, b) if a.min(b) > reach => None,
            (a, b) => Some(Part::End { start: a < b }),
        };
        if self.whole(window) {
            return near(HOLD_WHOLE).unwrap_or(Part::Nothing);
        }
        let reach = if finger { FINGER } else { HOLD };
        let beside = lens.min - reach..=lens.max + reach;
        if self.least.is_some() && !lens.contains(x) && beside.contains(&x) {
            return Part::End {
                start: x < lens.min,
            };
        }
        if x < lens.min - BESIDE || x > lens.max + BESIDE {
            return Part::Elsewhere;
        }
        (near(reach).filter(|_| lens.span() > 3.0 * reach)).unwrap_or(Part::Middle)
    }
}

impl<'a> Graph<'a> {
    /// Draws the whole recording over the time axis, as wide as the plot, and the window in it as a
    /// lens whose ends two curves join to the plot's. A drag on the lens moves the window, on an end
    /// of it changes it, and a press elsewhere brings it there; the wheel zooms about the pointer.
    /// It is one Tab stop, with keys of its own (`keys::STRIP`). It draws how much happens on the
    /// digital channels shown and the first trace, from the recording's overviews, and what
    /// `overview` marks. Back, forward and the whole recording stand left of it: the host keeps where
    /// the reader has been and goes there as `Shown::goes` says. The cursors' flags carry their
    /// times, which a press lets the reader type over.
    ///
    /// The graph is arranged as `names_column` has it.
    pub fn overview(mut self, overview: Overview<'a>) -> Self {
        self.column.get_or_insert_default();
        self.overview = Some(overview);
        self
    }

    #[cfg(feature = "decode")]
    pub(crate) fn has_overview(&self) -> bool {
        self.overview.is_some()
    }

    /// The errors a decode has found, `searched` how far, in place of the host's.
    #[cfg(feature = "decode")]
    pub(crate) fn erring(mut self, errors: &'a [i64], searched: Option<i64>) -> Self {
        if let Some(o) = &mut self.overview {
            (o.errors, o.searched) = (errors, searched);
        }
        self
    }

    /// The channels whose columns over the whole recording the strip counts that the lanes leave
    /// out: the wires folded into their decoder's row.
    pub(super) fn counted(&self) -> &'a [usize] {
        match (&self.overview, self.listing()) {
            (Some(_), Some(listing)) => &listing.folded,
            _ => &[],
        }
    }

    /// The room at the strip's end that says how a recording still being written stands.
    pub(super) fn end_room(&self, layout: &Layout) -> Option<Rect> {
        let strip = layout.overview?;
        let room = ROOM.0.min(strip.width() * ROOM.1);
        Some(strip.with_min_x(strip.right() - room))
    }

    /// The strip over `extent`, the recording's; None before that is known. One still being written
    /// has room left to grow in, and is drawn smaller only once it has filled that.
    pub(super) fn lies(
        &self,
        layout: &Layout,
        extent: Option<&Range<i64>>,
        live: bool,
        kept: &mut Kept,
    ) -> Option<Lies> {
        let rect = layout.overview?;
        let extent = extent.filter(|e| e.end > e.start)?.clone();
        let length = extent.end - extent.start;
        let (mut across, mut spans) = (rect, length);
        if live {
            across.max.x -= self.end_room(layout)?.width();
            if length > kept.spans || length < kept.spans / 2 {
                kept.spans = (length as f64 / FILLS) as i64;
            }
            spans = kept.spans;
        }
        let ticks = extent.start..extent.start.saturating_add(spans.max(1));
        Some(Lies {
            view: View::new(ticks, across),
            rect,
            extent,
            least: None,
        })
    }

    /// The strip's gestures and keys, before the plot's, those of the ends of what is kept, and those
    /// of the buttons left of it: where they ask the host to go.
    pub(super) fn overview_input(
        &mut self,
        ui: &Ui,
        id: egui::Id,
        frame: &Frame,
        lies: Option<&Lies>,
        memory: &mut Memory,
    ) -> Option<Goes> {
        if let Some(lies) = lies {
            self.strip_input(ui, id, frame, lies, memory);
        }
        let window = self.state.window.resolve(frame.extent, self.now);
        let per = View::new(window.clone(), frame.layout.plot).per;
        self.ends_input(ui, id, frame, (lies, per), memory);
        let whole = lies.is_none_or(|l| l.whole(&window));
        self.overview_buttons(ui, id, frame, whole)
    }

    /// `overview_input`'s, of the strip over `lies`: `frame.response` takes the focus as a press on
    /// the plot gives it.
    pub(super) fn strip_input(
        &mut self,
        ui: &Ui,
        id: egui::Id,
        frame: &Frame,
        lies: &Lies,
        memory: &mut Memory,
    ) {
        let r = ui.interact(lies.rect, id.with("overview"), Sense::click_and_drag());
        let window = self.state.window.resolve(frame.extent, self.now);
        self.say_overview(&r, frame, lies, &window);
        self.hold_lens(ui, &r, frame, lies, memory);
        let (pointer, finger) = ui.input(|i| (i.pointer.hover_pos(), i.any_touches()));
        if let Some(p) = pointer.filter(|_| r.contains_pointer() || r.dragged()) {
            let held = memory.overview.holding.as_ref().map(|h| h.part);
            let icon = match held.unwrap_or_else(|| lies.part(&window, p.x, finger)) {
                Part::End { .. } => CursorIcon::ResizeHorizontal,
                Part::Middle if held.is_some() => CursorIcon::Grabbing,
                Part::Middle => CursorIcon::Grab,
                Part::Elsewhere | Part::Nothing => CursorIcon::Default,
            };
            ui.ctx().set_cursor_icon(icon);
            if r.contains_pointer() && !self.waits(memory.armed) {
                self.wheel_overview(ui, p, frame, lies, memory);
            }
        }
        if r.has_focus() {
            // The arrows are the strip's, not egui's move of the focus.
            let filter = EventFilter {
                horizontal_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
            for (key, shift) in KEYS.taken(ui.ctx(), keys::STRIP) {
                self.overview_key(key, shift, frame);
            }
        }
    }

    /// The lens as a press on `r` holds it, and the window where the pointer has taken it.
    fn hold_lens(
        &mut self,
        ui: &Ui,
        r: &Response,
        frame: &Frame,
        lies: &Lies,
        memory: &mut Memory,
    ) {
        let input = |i: &egui::InputState| (i.pointer.primary_down(), i.pointer.press_origin());
        let ((down, origin), finger) = ui.input(|i| (input(i), i.any_touches()));
        let down = down && r.is_pointer_button_down_on();
        let kept = &mut memory.overview.holding;
        let pressed = down || r.clicked_by(PointerButton::Primary);
        if kept.is_none()
            && pressed
            && let Some(at) = origin.or(r.interact_pointer_pos())
        {
            frame.response.request_focus();
            let mut from = self.state.window.resolve(frame.extent, self.now);
            let mut part = lies.part(&from, at.x, finger);
            // The end a followed window ends at isn't the reader's to drag.
            let follows = matches!(self.state.window, Window::Follow { .. });
            if frame.facts.live && follows && part == (Part::End { start: false }) {
                part = Part::Middle;
            }
            if part == Part::Elsewhere {
                let span = from.end - from.start;
                let start = (lies.view.tick(at.x) - span as f64 / 2.0).round() as i64;
                from = inside(start..start.saturating_add(span), Some(&lies.extent));
                self.moved(from.clone());
                self.glide = true;
                part = Part::Middle;
            }
            *kept = Some(Holding {
                part,
                from,
                press: at.x,
                moved: false,
            });
        }
        // Where it was let go too: its last move may come in the same frame.
        if let Some(h) = kept
            && (down || r.drag_stopped())
            && let Some(at) = r.interact_pointer_pos()
            && (h.moved || at.x != h.press)
        {
            h.moved = true;
            let by = (f64::from(at.x - h.press) * lies.view.per).round() as i64;
            let least = f64::from(frame.layout.plot.width()) / MAX_POINTS_PER_TICK;
            let own = |least: i64| least.min(h.from.end - h.from.start);
            let least = lies.least.map_or(least.ceil() as i64, own).max(1);
            if let Some(to) = held_to(h, by, &lies.extent, least) {
                self.moved(to);
            }
        }
        if !down {
            *kept = None;
        }
    }

    /// The wheel or a pinch at `p` on the strip: turned up or down it zooms about the pointer's tick,
    /// or the end of the window nearest it, and sideways it moves the window.
    fn wheel_overview(
        &mut self,
        ui: &Ui,
        p: Pos2,
        frame: &Frame,
        lies: &Lies,
        memory: &mut Memory,
    ) {
        let (plot, live) = (frame.layout.plot, frame.facts.live);
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta_2d().x));
        let turned = scroll.y != 0.0 && scroll.y.abs() >= scroll.x.abs();
        let factors = [
            (pinch != 1.0).then_some(pinch),
            turned.then(|| wheel_factor(ui, scroll.y)),
        ];
        for factor in factors.into_iter().flatten() {
            let target = View::new(self.state.window.resolve(frame.extent, self.now), plot);
            let at = target.x(lies.view.tick(p.x));
            let at = at.clamp(plot.left(), plot.right());
            self.zoom(&target, at, factor, live, frame.extent);
        }
        if !turned && scroll.x != 0.0 {
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            let target = View::new(self.state.window.resolve(frame.extent, self.now), plot);
            self.pan(&target, scroll.x, frame.extent, memory);
        }
    }

    /// What `key`, one of the strip's, does.
    fn overview_key(&mut self, key: Key, shift: bool, frame: &Frame) {
        let held = self.recorded(frame.extent);
        let w = self.state.window.resolve(frame.extent, self.now);
        let (span, live) = (w.end - w.start, frame.facts.live);
        let start = match key {
            Key::ArrowLeft | Key::ArrowRight => {
                let by = if shift { span } else { (span / 10).max(1) };
                w.start + if key == Key::ArrowLeft { -by } else { by }
            }
            Key::Home => held.as_ref().map_or(w.start, |e| e.start),
            Key::End if live => {
                self.state.window = self.followed(&w, frame.extent);
                return;
            }
            Key::End => held.as_ref().map_or(w.start, |e| e.end - span),
            _ => {
                let target = View::new(w, frame.layout.plot);
                let factor = if key == Key::Minus {
                    1.0 / STEP_ZOOM
                } else {
                    STEP_ZOOM
                };
                let middle = frame.layout.plot.center().x;
                return self.zoom(&target, middle, factor, live, frame.extent);
            }
        };
        self.moved(inside(start..start.saturating_add(span), held.as_ref()));
        self.glide = true;
    }

    /// The window that follows the recording as wide as `w` is, or all of it where `w` is.
    pub(super) fn followed(&self, w: &Range<i64>, extent: Option<&Range<i64>>) -> Window {
        let whole = extent.is_some_and(|e| w.start <= e.start && w.end >= e.end);
        let span = match whole && self.overview.is_some() {
            true => i64::MAX,
            false => w.end - w.start,
        };
        Window::Follow { span }
    }

    /// The strip's accessible name, and the window it shows as its value.
    fn say_overview(&self, r: &Response, frame: &Frame, lies: &Lies, window: &Range<i64>) {
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Group, true, WHOLE));
        (r.ctx).accesskit_node_builder(r.id, |node| {
            let at = |t| format_interval(t, frame.facts.timebase, frame.facts.step);
            let (from, to) = (at(window.start), at(window.end));
            node.set_value(format!("{from} to {to} of {}", at(lies.extent.end)));
            node.set_role_description("overview");
        });
    }

    /// Back, forward and the whole recording, which shows already where `whole`, left of the strip:
    /// what a press of the first two asks.
    pub(super) fn overview_buttons(
        &mut self,
        ui: &Ui,
        id: egui::Id,
        frame: &Frame,
        whole: bool,
    ) -> Option<Goes> {
        let (leads, layout) = (self.overview.as_ref()?.leads, frame.layout);
        let lane = layout.strip?;
        let p = self.palette;
        let keyboard = keyboard::keyboard_last(ui.ctx());
        let each = [
            (BACK, leads[0], &icon_back(false)[..]),
            (FORWARD, leads[1], &icon_back(true)[..]),
            (SHOW_WHOLE, !whole, &icon_whole()[..]),
        ];
        let mut pressed = None;
        for (k, (name, on, icon)) in each.into_iter().enumerate() {
            let left = button_left(layout, k);
            let at = pos2(left, lane.center().y - BUTTON.y / 2.0);
            let rect = Rect::from_min_size(at, BUTTON);
            let sense = if on { Sense::click() } else { Sense::hover() };
            let r = ui.interact(rect, id.with(("overview", k)), sense);
            r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, on, name));
            if r.clicked() {
                pressed = Some(k);
            }
            if !self.grips {
                continue;
            }
            let painter = ui.painter();
            if on && (r.hovered() || r.is_pointer_button_down_on()) {
                painter.rect_filled(rect, ROUND, p.wash);
            }
            if r.has_focus() && keyboard {
                painter.rect_stroke(rect, ROUND, Stroke::new(1.5, p.ink), StrokeKind::Inside);
            }
            paint_icon(
                painter,
                rect.center(),
                icon,
                if on { p.ink } else { p.rule },
            );
            r.on_hover_text(name);
        }
        match pressed? {
            0 => Some(Goes::Back),
            1 => Some(Goes::Forward),
            _ => {
                self.press = Some(Key::Home);
                ui.ctx().request_repaint();
                None
            }
        }
    }

    /// The strip with the lens over `view`'s window, the curves under it, and `ticks`, the cursors'.
    pub(super) fn paint_overview(
        &self,
        ui: &Ui,
        id: egui::Id,
        frame: &Frame,
        lies: Option<&Lies>,
        (view, ticks): (&View, [Option<i64>; 2]),
        memory: &mut Memory,
    ) {
        let kept = &mut memory.overview;
        let layout = frame.layout;
        let (Some(strip), Some(lane)) = (layout.overview, layout.strip) else {
            return;
        };
        let _span = tracing::debug_span!("overview").entered();
        let p = self.palette;
        let painter = ui.painter();
        let Some(lies) = lies else {
            painter.extend(ground(strip, p));
            return;
        };
        let by = Drawing {
            rect: strip,
            ticks: lies.view.window.clone(),
            width: lies.view.width,
            pixels_per_point: ui.pixels_per_point(),
            inks: [
                p.surface,
                p.hair,
                p.ink,
                p.ink_2,
                p.fault_fill,
                p.attention_fill,
                p.rule,
            ],
        };
        if let Some(held) = frame.held {
            self.draw_picture(ui, lies, held, &by, &mut kept.picture);
            self.draw_marks(ui, lies, by, &mut kept.marks);
        }
        let inside = painter.with_clip_rect(strip.intersect(painter.clip_rect()));
        inside.extend((kept.picture.iter()).flat_map(|drawn| drawn.shapes.iter().cloned()));
        if let Some(m) = kept.marks.as_ref().filter(|m| !m.mesh.is_empty()) {
            inside.add(Shape::Mesh(Arc::clone(&m.mesh)));
        }
        let lens = lies.lens(&view.window);
        let whole = lies.whole(&view.window);
        let page = ui.visuals().panel_fill;
        for side in [
            Rangef::new(strip.left(), lens.min),
            Rangef::new(lens.max, strip.right()),
        ] {
            if side.span() > 0.0 {
                let veiled = Rect::from_x_y_ranges(side, strip.y_range());
                inside.rect_filled(veiled, 0.0, page.gamma_multiply(OUTSIDE));
            }
        }
        self.paint_moving(&inside, lies, strip, ticks);
        self.pins_on_strip(&inside, strip.top(), |t| lies.x(t));
        let grown = mix(p.surface, page, 0.82);
        if self.grips {
            painter.extend(curves(lens, lane, layout.plot.x_range(), (grown, p.rule)));
        }
        let edge = Stroke::new(EDGE, if whole { p.rule } else { p.ink });
        let raised = Rect::from_x_y_ranges(lens, strip.y_range());
        painter.rect_stroke(raised, ROUND, edge, StrokeKind::Inside);
        self.paint_lens_grips(ui, id, painter, raised, kept);
    }

    /// What moves in the strip without the recording's drawing: what is selected, and `ticks`.
    fn paint_moving(
        &self,
        painter: &egui::Painter,
        lies: &Lies,
        strip: Rect,
        ticks: [Option<i64>; 2],
    ) {
        let p = self.palette;
        let selected = (self.column.as_ref()).and_then(|c| c.at.as_ref()?.span.as_ref());
        if let Some(s) = selected {
            let x = lies.x(s.start + (s.end - s.start) / 2);
            let x = x.clamp(
                strip.left() + SELECTED.x / 2.0,
                strip.right() - SELECTED.x / 2.0,
            );
            let at = pos2(x, strip.top() + SELECTED.y / 2.0);
            painter.rect_filled(Rect::from_center_size(at, SELECTED), 0.0, p.ink);
        }
        for t in ticks.into_iter().flatten() {
            let x = lies.x(t);
            let line = [pos2(x, strip.top()), pos2(x, strip.bottom())];
            let ink = Stroke::new(1.0, p.ink);
            painter.extend(Shape::dashed_line(&line, ink, 3.0, 2.0));
        }
    }

    /// The bars on the lens's ends, those a drag can take, and the ring of the strip's focus.
    fn paint_lens_grips(
        &self,
        ui: &Ui,
        id: egui::Id,
        painter: &egui::Painter,
        lens: Rect,
        kept: &Kept,
    ) {
        let p = self.palette;
        let id = id.with("overview");
        if ui.memory(|m| m.has_focus(id)) && keyboard::keyboard_last(ui.ctx()) {
            let ring = Stroke::new(2.0, p.ink);
            painter.rect_stroke(lens.expand(2.5), ROUND + 2.0, ring, StrokeKind::Outside);
        }
        if lens.width() < GRIPPED || !self.grips {
            return;
        }
        let follows = matches!(self.state.window, Window::Follow { .. });
        let ends = [(true, lens.left() + 6.0), (false, lens.right() - 6.0)];
        for (start, x) in ends {
            if !start && follows && self.overview.as_ref().is_some_and(|o| o.says.is_some()) {
                continue;
            }
            let held = (kept.holding.as_ref()).is_some_and(|h| h.part == Part::End { start });
            let at = pos2(x, lens.center().y);
            grip::bar(p, painter, grip::END, at, true, lens.height() - 8.0, held);
        }
    }

    /// The recording in the strip as `kept` has it, drawn again where `held` or `by` changed it.
    fn draw_picture(
        &self,
        ui: &Ui,
        lies: &Lies,
        held: &Held,
        by: &Drawing,
        kept: &mut Option<Picture>,
    ) {
        if let Some(k) = kept
            && k.by == *by
            && Arc::ptr_eq(&k.answer, &held.answer)
        {
            return;
        }
        let counts = counts(held, lies);
        if let Some(k) = kept
            && k.by == *by
            && *k.counts == counts[..]
            && same_trace(k.answer.strip.as_ref(), held.answer.strip.as_ref())
        {
            k.answer = Arc::clone(&held.answer);
            return;
        }
        let _span = tracing::debug_span!("overview drawn").entered();
        let p = self.palette;
        let strip = lies.rect;
        let trace = held.answer.strip.as_ref();
        let traced = trace.is_some_and(|t| matches!(t.channel, Drawn::Analog { .. }));
        let mut shapes = ground(strip, p);
        shapes.push(Shape::mesh(columns(&counts, strip, traced, by, p)));
        if let Some(trace) = trace {
            let room = strip.height() * TRACED;
            let at = Rect::from_x_y_ranges(
                strip.x_range(),
                strip.top() + PAD..=strip.top() + PAD + room,
            );
            let pen = draw::Pen::plain(p.ink_2, LINE);
            shapes.extend(draw::strip_trace(ui, at, trace, &lies.view, false, &pen, p));
        }
        *kept = Some(Picture {
            by: by.clone(),
            answer: Arc::clone(&held.answer),
            counts: counts.into(),
            shapes: shapes.into(),
        });
    }

    /// The errors along the strip's foot and the rows listed along its top, two in one of its columns
    /// as one, and what isn't searched for errors yet hatched, as `kept` has them or drawn again.
    fn draw_marks(&self, ui: &Ui, lies: &Lies, by: Drawing, kept: &mut Option<Marked>) {
        let Some(o) = &self.overview else { return };
        if let Some(k) = kept
            && k.by == by
            && k.searched == o.searched
            && *k.errors == *o.errors
            && *k.listed == *o.listed
        {
            return;
        }
        let (p, strip) = (self.palette, lies.rect);
        let mut mesh = Mesh::default();
        if let Some(to) = o.searched.filter(|&t| t < lies.extent.end) {
            let foot = strip.with_min_y(strip.bottom() - UNSEARCHED);
            let (from, end) = (lies.x(to), lies.x(lies.extent.end));
            let mut shapes = Vec::new();
            draw::hatched(foot, from, end, p, &mut shapes);
            shapes.push(Shape::vline(from, foot.y_range(), Stroke::new(1.5, p.ink)));
            draw::tessellated(ui, shapes, &mut mesh);
        }
        let along = |ticks: &[i64], size: Vec2, y: f32, ink: Color32, mesh: &mut Mesh| {
            let mut last = None;
            for &t in ticks {
                let column = ((lies.x(t) - strip.left()) / EVERY) as i64;
                if last.replace(column) == Some(column) {
                    continue;
                }
                let x = strip.left() + column as f32 * EVERY + EVERY / 2.0;
                let x = x.clamp(strip.left() + size.x / 2.0, strip.right() - size.x / 2.0);
                mesh.add_colored_rect(Rect::from_center_size(pos2(x, y), size), ink);
            }
        };
        let foot = strip.bottom() - ERROR.y / 2.0;
        along(o.errors, ERROR, foot, p.fault_fill, &mut mesh);
        let top = strip.top() + LISTED.y / 2.0;
        along(o.listed, LISTED, top, p.ink, &mut mesh);
        *kept = Some(Marked {
            by,
            errors: o.errors.into(),
            listed: o.listed.into(),
            searched: o.searched,
            mesh: mesh.into(),
        });
    }

    /// What the strip's end says of a recording still being written, in `room`: that something comes,
    /// by a dot, or that nothing does, by a ring, and under that whether the view follows it.
    pub(super) fn paint_end(&self, ui: &Ui, id: egui::Id, room: Rect) {
        let p = self.palette;
        let painter = ui.painter().with_clip_rect(room.intersect(ui.clip_rect()));
        let says = self.overview.as_ref().and_then(|o| o.says);
        let line = room.shrink2(vec2(9.0, 0.0));
        let dot = pos2(line.left() + 4.0, room.top() + 11.0);
        if let Some((says, still)) = says {
            match still {
                true => painter.circle_stroke(dot, 3.5, Stroke::new(1.5, p.ink_2)),
                false => painter.circle_filled(dot, 4.0, p.ink),
            };
            let words = pos2(dot.x + 9.0, dot.y);
            painter.text(
                words,
                egui::Align2::LEFT_CENTER,
                says,
                p.labels.clone(),
                p.ink,
            );
        }
        let following = matches!(self.state.window, Window::Follow { .. });
        let (fill, ink) = match following {
            true => (p.ink, p.surface),
            false => (p.surface, p.ink),
        };
        let word = painter.layout_no_wrap(LIVE.into(), p.labels.clone(), ink);
        let size = word.size() + vec2(27.0, 2.0);
        let at = pos2(line.left() - 2.0, room.bottom() - size.y - 3.0);
        let button = Rect::from_min_size(at, size);
        painter.rect(
            button,
            3.0,
            fill,
            Stroke::new(1.0, p.ink),
            StrokeKind::Inside,
        );
        paint_icon(
            &painter,
            pos2(at.x + 11.0, button.center().y),
            &icon_end(),
            ink,
        );
        painter.galley(pos2(at.x + 21.0, at.y + 1.0), word, ink);
        if ui.memory(|m| m.has_focus(id)) {
            let ring = Stroke::new(2.0, p.ink);
            painter.rect_stroke(button.expand(2.0), 4.0, ring, StrokeKind::Outside);
        }
    }
}

/// The window `h` holds, taken `by` ticks along inside `extent`, `least` ticks at the least: None
/// where it doesn't move.
fn held_to(h: &Holding, by: i64, extent: &Range<i64>, least: i64) -> Option<Range<i64>> {
    let from = &h.from;
    match h.part {
        Part::Middle => {
            let to = from.start.saturating_add(by)..from.end.saturating_add(by);
            Some(inside(to, Some(extent)))
        }
        Part::End { start: true } => {
            let last = from.end.saturating_sub(least);
            let start = from.start.max(extent.start).saturating_add(by);
            Some(start.max(extent.start).min(last)..from.end)
        }
        Part::End { start: false } => {
            let first = from.start.saturating_add(least);
            let end = from.end.min(extent.end).saturating_add(by);
            Some(from.start..end.min(extent.end).max(first))
        }
        Part::Elsewhere | Part::Nothing => None,
    }
}

/// How many edges the digital channels asked over the whole recording have, together, in each of the
/// strip's columns.
fn counts(held: &Held, lies: &Lies) -> Vec<f64> {
    let mut counts = vec![0.0; (lies.rect.width() / EVERY).ceil() as usize];
    for over in &held.answer.fallbacks {
        let Drawn::Digital { columns, .. } = &over.channel else {
            continue;
        };
        let first = lies.view.x(over.grid.x0 + over.grid.per / 2.0) - lies.rect.left();
        let step = (over.grid.per / lies.view.per) as f32;
        for (k, n) in columns.edges.iter().enumerate().filter(|(_, n)| **n > 0.0) {
            let at = ((first + k as f32 * step) / EVERY) as usize;
            if let Some(count) = counts.get_mut(at) {
                *count += n;
            }
        }
    }
    counts
}

/// The strip's upright lines from its foot, by how much happens in each column.
fn columns(counts: &[f64], strip: Rect, traced: bool, by: &Drawing, p: &Palette) -> Mesh {
    let most = counts.iter().copied().fold(0.0, f64::max);
    let tallest = strip.height() * TALLEST[usize::from(!traced)];
    // A whole number of pixels wide, as dark as `WIDE` is.
    let ppp = by.pixels_per_point;
    let wide = (WIDE * ppp).round().max(1.0) / ppp;
    let ink = p.ink_2.gamma_multiply(FAINT * WIDE / wide);
    let foot = strip.bottom() - PAD;
    let mut mesh = Mesh::default();
    for (k, &n) in counts.iter().enumerate().filter(|(_, n)| **n > 0.0) {
        let tall = ((1.0 + n).log2() / (1.0 + most).log2()) as f32 * tallest;
        let x = ((strip.left() + k as f32 * EVERY) * ppp).round() / ppp;
        let line = Rect::from_x_y_ranges(x..=x + wide, foot - tall..=foot);
        mesh.add_colored_rect(line, ink);
    }
    mesh
}

/// Whether two answers have the same columns of the strip's trace.
fn same_trace(a: Option<&StripAnswer>, b: Option<&StripAnswer>) -> bool {
    let drawn = |s: &StripAnswer| (s.extent.clone(), s.grid);
    match (a, b) {
        (Some(a), Some(b)) => {
            let same = match (&a.channel, &b.channel) {
                (
                    Drawn::Analog {
                        columns: a,
                        lost: c,
                        ..
                    },
                    Drawn::Analog {
                        columns: b,
                        lost: d,
                        ..
                    },
                ) => a == b && c == d,
                (Drawn::Analog { .. }, _) | (_, Drawn::Analog { .. }) => false,
                _ => true,
            };
            same && drawn(a) == drawn(b)
        }
        (None, None) => true,
        _ => false,
    }
}

/// What the strip is drawn on.
fn ground(strip: Rect, p: &Palette) -> Vec<Shape> {
    let edge = Stroke::new(1.0, p.hair);
    vec![
        Shape::rect_filled(strip, 3.0, p.surface),
        Shape::rect_stroke(strip, 3.0, edge, StrokeKind::Inside),
    ]
}

/// From the ends of the lens, `lens`, down `lane` to the ends of `plot`: the ground between two
/// curves, and the curves in `rule`.
pub(crate) fn curves(
    lens: Rangef,
    lane: Rect,
    plot: Rangef,
    (fill, rule): (Color32, Color32),
) -> Vec<Shape> {
    let (top, h) = (lane.top(), lane.height());
    let curve = |from: f32, to: f32| CubicBezierShape {
        points: [
            pos2(from, top),
            pos2(from, top + 0.6 * h),
            pos2(to, top + 0.4 * h),
            pos2(to, top + h),
        ],
        closed: false,
        fill: Color32::TRANSPARENT,
        stroke: Stroke::new(1.0, rule).into(),
    };
    let ends = [curve(lens.min, plot.min), curve(lens.max, plot.max)];
    const STEPS: u32 = 24;
    let mut mesh = Mesh::default();
    for k in 0..=STEPS {
        let t = k as f32 / STEPS as f32;
        for end in &ends {
            mesh.colored_vertex(end.sample(t), fill);
        }
        if k > 0 {
            let i = 2 * k;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    // At the whole recording there is nothing to join.
    let apart = |c: &CubicBezierShape| (c.points[0].x - c.points[3].x).abs() > 0.5;
    (std::iter::once(Shape::mesh(mesh)))
        .chain((ends.into_iter()).filter(apart).map(Shape::CubicBezier))
        .collect()
}

/// An icon's lines, in a box of 16 by 16.
type Icon = Vec<Vec<Pos2>>;

/// Back's arrow, or `forward`'s, its mirror.
fn icon_back(forward: bool) -> Icon {
    let turn = (0..=10).map(|k| {
        let (sin, cos) = (std::f32::consts::PI * (k as f32 / 10.0 - 0.5)).sin_cos();
        pos2(9.2 + 3.6 * cos, 10.1 + 3.6 * sin)
    });
    let shaft = ([pos2(3.0, 6.5)].into_iter().chain(turn)).chain([pos2(7.0, 13.7)]);
    let head = vec![pos2(6.5, 3.0), pos2(3.0, 6.5), pos2(6.5, 10.0)];
    let side = |at: Pos2| pos2(if forward { 16.0 - at.x } else { at.x }, at.y);
    [head, shaft.collect()]
        .map(|l| l.into_iter().map(side).collect())
        .into()
}

/// The whole recording's: an arrow each way between two ends.
fn icon_whole() -> Icon {
    let line = |points: &[(f32, f32)]| points.iter().map(|&(x, y)| pos2(x, y)).collect();
    vec![
        line(&[(2.0, 3.0), (2.0, 13.0)]),
        line(&[(14.0, 3.0), (14.0, 13.0)]),
        line(&[(4.5, 8.0), (11.5, 8.0)]),
        line(&[(6.7, 5.7), (4.4, 8.0), (6.7, 10.3)]),
        line(&[(9.3, 5.7), (11.6, 8.0), (9.3, 10.3)]),
    ]
}

/// The end's: an arrow to it.
fn icon_end() -> Icon {
    let line = |points: &[(f32, f32)]| points.iter().map(|&(x, y)| pos2(x, y)).collect();
    vec![
        line(&[(12.5, 3.5), (12.5, 12.5)]),
        line(&[(3.0, 8.0), (10.0, 8.0)]),
        line(&[(7.0, 5.0), (10.0, 8.0), (7.0, 11.0)]),
    ]
}

fn paint_icon(painter: &egui::Painter, at: Pos2, icon: &[Vec<Pos2>], ink: Color32) {
    let from = at.to_vec2() - vec2(8.0, 8.0);
    painter.extend(icon.iter().map(|line| {
        let line = line.iter().map(|&p| p + from).collect();
        Shape::line(line, Stroke::new(1.5, ink))
    }));
}
