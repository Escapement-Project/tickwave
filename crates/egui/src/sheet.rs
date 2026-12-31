//! A sheet: what drops down from the control that opens it, over the graph, with facts and what can be
//! done. The same control shuts it, as do its cross, Escape, and a press or the focus going
//! elsewhere.

use std::cell::Cell;
use std::sync::Arc;

use egui::{
    Align2, Area, Context, CornerRadius, FontId, Frame, Galley, Id, Key, LayerId, Margin,
    Modifiers, Order, Popup, Pos2, Rect, Response, RichText, Role, ScrollArea, Sense, Stroke,
    StrokeKind, TextStyle, TextWrapMode, Ui, UiBuilder, WidgetInfo, WidgetText, pos2, vec2,
};
use escapement_tickwave_words::tr;

use crate::Palette;
use crate::icons::{self, Mark};
use crate::keys::Press;
use crate::modal::words_font;

/// Between what a sheet holds and its edge, and between it and what it stands by.
const SIDES: f32 = 16.0;
const TOP: f32 = 14.0;
const APART: f32 = 8.0;
/// Between a sheet's parts.
const BETWEEN: f32 = 12.0;
/// The least height it has the room for before it moves up, while how high it is isn't known.
const LEAST: f32 = 320.0;
const ROUND: u8 = 8;
const TITLE: f32 = 15.0;
/// An entry's height, and the room in it.
const TALL: f32 = 32.0;
const INSIDE: f32 = 8.0;
const GAP: f32 = 9.0;
/// How strong an entry is drawn that is off.
const OFF: f32 = 0.45;

/// How far the arrow back is into its button.
const ARROW: f32 = 6.0;

/// Where a sheet stands by what it drops down from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// Under it, from its left edge, or over it where there is more room there.
    Under,
    /// Right of it, from its top, or higher where it goes past the window's end: up as it grows, and
    /// where it is as it shrinks, so that a field typed in stays.
    Beside,
}

/// A sheet that `by`, the control that opens it, has its host show.
pub struct Sheet<'a> {
    id: Id,
    by: &'a Response,
    title: WidgetText,
    at: Rect,
    stands: Stands,
    wide: f32,
    lasts: bool,
    with: Option<Id>,
    keeps: &'a [Rect],
    but: &'a [Rect],
    undoes: bool,
    back: Option<Id>,
    /// What the arrow left of its title is called, and what takes in that it was pressed.
    leads: Option<(&'a str, &'a Cell<bool>)>,
}

/// What is kept of a sheet from its last frame.
#[derive(Clone, Copy)]
struct Last {
    pass: u64,
    /// The focus was in it: egui drops that at Escape before the sheet can read it.
    focus: bool,
    /// Where what it stands by began, and the highest it has been since.
    top: f32,
    tall: f32,
    /// How far down from there it stands, where a press in it moved that (`Entry::stays`).
    down: f32,
}

/// The entry of a sheet that was pressed last and left it open.
#[derive(Clone, Copy)]
struct Pressed(Id);

/// What shuts a sheet, and whether the focus goes back to its control.
enum Shuts {
    Back,
    Away,
}

/// The control given the focus as its sheet was shut, for what shows sheets by several.
#[cfg_attr(
    not(feature = "decode"),
    expect(dead_code, reason = "a decode's sheets do")
)]
#[derive(Debug, Default)]
pub(crate) struct Back(Option<Id>);

#[cfg_attr(
    not(feature = "decode"),
    expect(dead_code, reason = "a decode's sheets do")
)]
impl Back {
    /// The sheet of `by` was shut.
    pub fn shut(&mut self, ctx: &Context, by: &Response) {
        self.0 = ctx.memory(|m| m.has_focus(by.id)).then_some(by.id);
        ctx.request_repaint();
    }

    /// The focus to it in the next frame, where a click took it off: egui does that as it lays the
    /// control out, after the sheet.
    pub fn give(&mut self, ctx: &Context) {
        if let Some(to) = self.0.take() {
            ctx.memory_mut(|m| {
                if m.focused().is_none() {
                    m.request_focus(to);
                }
            });
        }
    }
}

impl<'a> Sheet<'a> {
    /// The sheet `id` titled `title`, 340 points wide, right of `by`.
    pub fn new(id: Id, by: &'a Response, title: impl Into<WidgetText>) -> Self {
        Self {
            id,
            by,
            title: title.into(),
            at: by.rect,
            stands: Stands::Beside,
            wide: 340.0,
            lasts: false,
            with: None,
            keeps: &[],
            but: &[],
            undoes: false,
            back: None,
            leads: None,
        }
    }

    /// Has it stand by `at` instead of its control.
    pub fn stands(mut self, at: Rect, stands: Stands) -> Self {
        (self.at, self.stands) = (at, stands);
        self
    }

    /// Up to `wide` points wide, where the window has the room.
    pub fn wide(mut self, wide: f32) -> Self {
        self.wide = wide;
        self
    }

    /// Keeps it open when the reader presses elsewhere, as for settings tried on what is behind it.
    pub fn lasts(mut self, lasts: bool) -> Self {
        self.lasts = lasts;
        self
    }

    /// A press in the `egui::Area` of this id leaves it open, too.
    pub fn with(mut self, area: Id) -> Self {
        self.with = Some(area);
        self
    }

    /// A press at these places, or the focus going there, leaves it open, too: what it is about, as
    /// the bars on the plot for the times it names. What is all in one of `but` shuts it all the same.
    pub fn keeps(mut self, places: &'a [Rect], but: &'a [Rect]) -> Self {
        (self.keeps, self.but) = (places, but);
        self
    }

    /// Escape is first for what is at the places it `keeps`: always while the pointer drags there, and
    /// where `undoes`, as it has something to put back, unless the focus is in the sheet.
    pub fn undoes(mut self, undoes: bool) -> Self {
        self.undoes = undoes;
        self
    }

    /// What has the focus back as it shuts, where a key opened it from there: not its control.
    pub fn back(mut self, to: Option<Id>) -> Self {
        self.back = to;
        self
    }

    /// Has an arrow left of its title, called `name`, that leads back to what it showed before, and
    /// sets `pressed` in the frame it is.
    #[cfg_attr(
        not(feature = "decode"),
        expect(dead_code, reason = "a decode's sheets do")
    )]
    pub(crate) fn leads(mut self, name: &'a str, pressed: &'a Cell<bool>) -> Self {
        self.leads = Some((name, pressed));
        self
    }

    /// Shows it while `open`, holding what `add` lays out, and clears `open` as the reader shuts it
    /// or `add` calls `Ui::close`. The title takes the focus as it opens, and its control has it back.
    /// Call it in every frame, before what else takes Escape there, with its control laid out already.
    pub fn show<R>(
        mut self,
        ctx: &Context,
        palette: &Palette,
        open: &mut bool,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> Option<R> {
        let pass = ctx.cumulative_pass_nr();
        let last = ctx.data(|d| d.get_temp::<Last>(self.id));
        let last = last.filter(|last| last.pass + 1 >= pass);
        let opens = last.is_none();
        if !*open {
            // The host has shut it, with the focus in it.
            if !opens && self.has_focus(ctx) {
                self.give_back(ctx);
            }
            return None;
        }
        if let Some(shuts) = last.and_then(|last| self.shuts(ctx, last)) {
            *open = false;
            if matches!(shuts, Shuts::Back) {
                self.give_back(ctx);
            }
            ctx.request_repaint();
            return None;
        }
        let (top, down) = (self.at.top(), self.down(ctx, last));
        self.at = self.at.translate(vec2(0.0, down));
        let stood = last.filter(|last| (last.top + last.down - self.at.top()).abs() < 0.5);
        let least = stood.map_or(LEAST, |last| last.tall);
        let (at, corner, room) = self.place(ctx.content_rect(), least);
        let shown = Area::new(self.id)
            .order(Order::Middle)
            .pivot(corner)
            .fixed_pos(at)
            .movable(false)
            .constrain(false)
            .show(ctx, |ui| {
                Frame::popup(ui.style())
                    .fill(palette.raised)
                    .stroke(Stroke::new(1.0, palette.rule))
                    .corner_radius(CornerRadius::same(ROUND))
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        let dialog = UiBuilder::new()
                            .sense(Sense::hover())
                            .accessibility_role(Role::Dialog);
                        let all = ui
                            .scope_builder(dialog, |ui| self.lay(ui, palette, (room, opens), add));
                        let said = || WidgetInfo::labeled(Role::Dialog, true, self.title.text());
                        all.response.widget_info(said);
                        all.inner
                    })
                    .inner
            });
        let (inner, tall) = shown.inner;
        let last = Last {
            pass,
            focus: self.has_focus(ctx),
            top,
            down,
            tall: stood.map_or(tall, |last| last.tall.max(tall)),
        };
        ctx.data_mut(|d| d.insert_temp(self.id, last));
        if self.stands == Stands::Beside && self.place(ctx.content_rect(), last.tall).0 != at {
            ctx.request_discard("a sheet's height");
        }
        if shown.response.should_close() {
            *open = false;
            self.give_back(ctx);
            ctx.request_repaint();
        }
        Some(inner)
    }

    /// How far down from its place it stands now: what its entries do to that leaves it where it is, so
    /// that they can be pressed again.
    fn down(&self, ctx: &Context, last: Option<Last>) -> f32 {
        let Some(last) = last else {
            return 0.0;
        };
        let pressed = ctx.data(|d| d.get_temp::<Pressed>(self.id));
        match pressed.is_some_and(|by| ctx.memory(|m| m.has_focus(by.0))) {
            true => last.down + last.top - self.at.top(),
            false => last.down,
        }
    }

    fn give_back(&self, ctx: &Context) {
        let to = self.back.unwrap_or(self.by.id);
        ctx.memory_mut(|m| m.request_focus(to));
    }

    /// Whether what is at `at` leaves it open.
    fn kept(&self, at: Rect) -> bool {
        // Drawn on whole pixels, it may reach out of its room by less than one.
        let but = |k: &Rect| k.expand(1.0).contains_rect(at);
        self.keeps.iter().any(|k| k.contains(at.center())) && !self.but.iter().any(but)
    }

    fn has_focus(&self, ctx: &Context) -> bool {
        self.focused(ctx).is_some_and(|(on, _)| on.id == self.id)
    }

    /// The layer of what has the focus and where it lies, where that is still laid out.
    fn focused(&self, ctx: &Context) -> Option<(LayerId, Rect)> {
        let id = ctx.memory(egui::Memory::focused)?;
        ctx.viewport(|v| {
            let last = || v.prev_pass.widgets.get(id);
            (v.this_pass.widgets.get(id).or_else(last)).map(|w| (w.layer_id, w.rect))
        })
    }

    /// Its title and its cross over what `add` lays out, which scrolls where `room` is too low; and how
    /// high all of it is.
    fn lay<R>(
        &self,
        ui: &mut Ui,
        p: &Palette,
        (room, opens): (egui::Vec2, bool),
        add: impl FnOnce(&mut Ui) -> R,
    ) -> (R, f32) {
        ui.set_width(room.x);
        // The area gives it what it took last, which what grows in it would be cut to.
        ui.set_max_height(room.y);
        ui.spacing_mut().item_spacing.y = BETWEEN;
        let sides = Margin::symmetric(SIDES as i8, 0);
        let title = Margin {
            top: TOP as i8,
            ..sides
        };
        let title = Frame::new().inner_margin(title).show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some((name, pressed)) = self.leads {
                    // The arrow, not its ground, stands at the edge of what's under it.
                    let at = ui.max_rect().min - vec2(ARROW, 0.0);
                    let at = Rect::from_min_size(at, egui::Vec2::splat(icons::SQUARE));
                    let within = &mut ui.new_child(UiBuilder::new().max_rect(at));
                    pressed.set(icons::plain(within, p, Mark::Back, name).clicked());
                    ui.add_space(icons::SQUARE);
                }
                let wide = ui.available_width() - icons::SQUARE - BETWEEN;
                let font = FontId::new(TITLE, words_font(ui).family);
                let words = self.title.clone();
                let words = words.into_galley(ui, Some(TextWrapMode::Wrap), wide, font);
                let size = vec2(wide, words.size().y.max(icons::SQUARE));
                let (at, r) = ui.allocate_exact_size(size, Sense::focusable_noninteractive());
                r.widget_info(|| WidgetInfo::labeled(Role::Heading, true, self.title.text()));
                let top = at.center().y - words.size().y / 2.0;
                ui.painter().galley(pos2(at.left(), top), words, p.ink);
                if opens {
                    r.request_focus();
                }
                let end = ui.max_rect().right() - icons::SQUARE;
                ui.add_space(end - ui.cursor().left());
                if icons::plain(ui, p, Mark::Shut, tr!("Shut")).clicked() {
                    ui.close();
                }
            })
        });
        let over = title.response.rect.height() + BETWEEN;
        let held = ScrollArea::vertical()
            .id_salt(self.id)
            .max_height(room.y - over)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let inside = Margin {
                    bottom: SIDES as i8,
                    ..sides
                };
                Frame::new()
                    .inner_margin(inside)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let added = add(ui);
                        reached(ui);
                        added
                    })
                    .inner
            });
        (held.inner, over + held.content_size.y)
    }

    /// Where it stands in `window`, by which of its corners, and the size it can have there: moved
    /// to the left where it is too wide for its place, and up where there is less than `tall` under it.
    fn place(&self, window: Rect, tall: f32) -> (Pos2, Align2, egui::Vec2) {
        let window = window.shrink(APART);
        let wide = self.wide.min(window.width());
        let across = |x: f32| x.min(window.right() - wide).max(window.left());
        let (x, y) = match self.stands {
            Stands::Under => (self.at.left(), self.at.bottom() + APART),
            Stands::Beside => (self.at.right() + APART, self.at.top()),
        };
        let (under, over) = (window.bottom() - y, self.at.top() - APART - window.top());
        let least = match self.stands {
            Stands::Under => LEAST,
            Stands::Beside => tall,
        };
        if self.stands == Stands::Under && under < least && over > under {
            let at = pos2(across(x), window.top() + over);
            return (at, Align2::LEFT_BOTTOM, vec2(wide, over));
        }
        let y = y.min(window.bottom() - least).max(window.top());
        let room = vec2(wide, window.bottom() - y);
        (pos2(across(x), y), Align2::LEFT_TOP, room)
    }

    /// What the reader did this frame that shuts it. A list open over it, or a dialog, has the
    /// press and the key for itself.
    fn shuts(&self, ctx: &Context, last: Last) -> Option<Shuts> {
        if ctx.memory(|m| m.top_modal_layer().is_some()) {
            return None;
        }
        let escape = |i: &mut egui::InputState| i.consume_key(Modifiers::NONE, Key::Escape);
        let drags = !self.keeps.is_empty() && ctx.input(|i| i.pointer.any_down());
        let theirs = drags || (self.undoes && !last.focus);
        if !theirs && !Popup::is_any_open(ctx) && ctx.input_mut(escape) {
            return Some(Shuts::Back);
        }
        if self.lasts {
            return None;
        }
        let ours = |layer: LayerId| {
            layer.id == self.id || Some(layer.id) == self.with || layer.order > Order::Middle
        };
        let pressed = ctx.input(|i| (i.pointer.any_pressed()).then(|| i.pointer.interact_pos()));
        if let Some(at) = pressed.flatten()
            && !self.by.rect.contains(at)
            && !self.kept(Rect::from_pos(at))
            && !ctx.layer_id_at(at).is_some_and(ours)
        {
            return Some(Shuts::Away);
        }
        let on_control = ctx.memory(|m| m.has_focus(self.by.id));
        let left = |(on, at): (LayerId, Rect)| !ours(on) && !self.kept(at);
        let left = !on_control && self.focused(ctx).is_some_and(left);
        left.then_some(Shuts::Away)
    }
}

/// A line of a sheet that does something.
#[derive(Clone, Copy)]
pub struct Entry<'a> {
    mark: Mark,
    words: &'a str,
    whole: Option<&'a str>,
    key: Option<Press>,
    says: Option<&'a str>,
    off: Option<&'a str>,
    waits: bool,
    on: Option<bool>,
    stays: bool,
    lit: bool,
}

impl<'a> Entry<'a> {
    pub fn new(mark: Mark, words: &'a str) -> Self {
        Self {
            mark,
            words,
            whole: None,
            key: None,
            says: None,
            off: None,
            waits: false,
            on: None,
            stays: false,
            lit: false,
        }
    }

    /// Its words with a channel's whole name, where they have a shorter one: a screen reader has these.
    pub fn whole(mut self, whole: Option<&'a str>) -> Self {
        self.whole = whole;
        self
    }

    /// Its words, where it can be pressed.
    #[cfg(feature = "decode")]
    pub(crate) fn takes(&self) -> Option<&'a str> {
        (self.off.is_none() && !self.waits).then_some(self.words)
    }

    /// Enter in a field over it presses it: washed as under the pointer.
    #[cfg(feature = "decode")]
    pub(crate) fn lit(mut self, lit: bool) -> Self {
        self.lit = lit;
        self
    }

    /// The key that does the same.
    pub fn key(mut self, key: Option<Press>) -> Self {
        self.key = key;
        self
    }

    /// What it does where its words don't say, on hover.
    pub fn says(mut self, says: Option<&'a str>) -> Self {
        self.says = says;
        self
    }

    /// Why it can't be pressed now, on a line of its own.
    pub fn off(mut self, off: Option<&'a str>) -> Self {
        self.off = off;
        self
    }

    /// It can't be pressed for a moment: a reason under it would move what is below as it went.
    pub fn waits(mut self, waits: bool) -> Self {
        self.waits = waits;
        self
    }

    /// For one that shows what it names or puts it away: whether that shows.
    pub fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }

    /// The sheet stays open as it is pressed, and where it is, though what it stands by moves. The
    /// entry has the focus from then on, whatever it says next: no other in the sheet that stays may
    /// have its mark.
    pub fn stays(mut self) -> Self {
        self.stays = true;
        self
    }

    /// Lays it out, and whether it was pressed, which shuts the sheet unless it `stays`.
    pub fn show(self, ui: &mut Ui, p: &Palette) -> bool {
        let font = words_font(ui);
        let quiet = FontId::new(p.small().size, font.family.clone());
        let wide = ui.available_width();
        let key = self.key.filter(|_| self.off.is_none());
        let key = key.map(|k| laid(ui, &k.text(ui.ctx()), p.figures.clone(), wide));
        let from = icons::ROOM + GAP;
        let keyed = key.as_ref().map_or(0.0, |k| k.size().x + 10.0 + GAP);
        let words = laid(ui, self.words, font, wide - from - keyed);
        let why = self.off.map(|off| laid(ui, off, quiet, wide - from));
        let under = why.as_ref().map_or(0.0, |w| w.size().y);
        let first = (words.size().y + 8.0).max(TALL - under);
        let (rect, _) = ui.allocate_exact_size(vec2(wide, first + under), Sense::hover());
        let row = rect.expand2(vec2(INSIDE, 0.0));
        let id = match self.stays {
            true => ui.make_persistent_id(("entry", self.mark)),
            false => ui.make_persistent_id(("entry", self.words)),
        };
        let r = ui.interact(row, id, Sense::click());
        let enabled = self.off.is_none() && !self.waits && ui.is_enabled();
        let said = self.whole.unwrap_or(self.words);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, said));
        ui.ctx().accesskit_node_builder(id, |n| {
            if let Some(on) = self.on {
                n.set_expanded(on);
            }
            if let Some(off) = self.off {
                n.set_description(off);
            }
        });
        if enabled && (self.lit || r.hovered() || r.is_pointer_button_down_on()) {
            ui.painter().rect_filled(row, 6.0, p.wash);
        }
        let [ink, soft] = [p.ink, p.ink_2].map(|c| if enabled { c } else { c.gamma_multiply(OFF) });
        let middle = rect.top() + first / 2.0;
        let mark = pos2(rect.left() + icons::ROOM / 2.0, middle);
        icons::draw(ui.painter(), self.mark, mark, soft);
        let at = pos2(rect.left() + from, middle - words.size().y / 2.0);
        ui.painter().galley(at, words, ink);
        if let Some(key) = key {
            let size = key.size() + vec2(10.0, 2.0);
            let at = pos2(rect.right() - size.x, middle - size.y / 2.0);
            let edge = Stroke::new(1.0, p.rule);
            let round = Rect::from_min_size(at, size);
            ui.painter()
                .rect_stroke(round, 4.0, edge, StrokeKind::Inside);
            ui.painter().galley(at + vec2(5.0, 1.0), key, p.ink_2);
        }
        if let Some(why) = why {
            let at = pos2(rect.left() + from, rect.top() + first - 4.0);
            ui.painter().galley(at, why, p.ink_2);
        }
        let pressed = enabled && r.clicked();
        if let Some(says) = self.says.or(self.whole) {
            r.on_hover_text(says);
        }
        if pressed {
            match self.stays {
                true => {
                    ui.memory_mut(|m| m.request_focus(id));
                    ui.data_mut(|d| d.insert_temp(ui.layer_id().id, Pressed(id)));
                }
                false => ui.close(),
            }
        }
        pressed
    }
}

/// Brings what the keys went to in this frame into sight.
fn reached(ui: &Ui) {
    let on = ui.memory(|m| m.focused().filter(|&id| !m.had_focus_last_frame(id)));
    let on = on.and_then(|id| ui.ctx().viewport(|v| v.this_pass.widgets.get(id).copied()));
    if let Some(on) = on.filter(|on| on.layer_id == ui.layer_id()) {
        ui.scroll_to_rect(on.rect, None);
    }
}

/// `words` laid out in lines `room` wide.
fn laid(ui: &Ui, words: &str, font: FontId, room: f32) -> Arc<Galley> {
    let words = WidgetText::from(RichText::new(words).font(font));
    words.into_galley(ui, Some(TextWrapMode::Wrap), room, TextStyle::Body)
}

/// Lays out entries that belong together, under a line.
pub fn group<R>(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let across = ui.max_rect().x_range().expand(INSIDE);
        let line = Stroke::new(1.0, p.hair);
        ui.painter().hline(across, ui.cursor().top(), line);
        ui.add_space(6.0);
        add(ui)
    })
    .inner
}
