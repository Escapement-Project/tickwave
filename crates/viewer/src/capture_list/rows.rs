//! What stands at each row of the view while a capture is shaped: the tick that takes the channel,
//! its own name, which drops its sheet down, the name it gets and its unit; and over the rows, how
//! many of them are taken.

use eframe::egui::{
    self, Align2, Checkbox, Id, Key, Rangef, Rect, Role, Sense, TextEdit, TextWrapMode, Ui,
    UiBuilder, WidgetInfo, WidgetText, pos2, vec2,
};
use escapement_tickwave_egui::controls::cut_name;
use escapement_tickwave_egui::view::readouts::format_count;
use escapement_tickwave_egui::{Palette, Rooms, RowSays, Taking};
use escapement_tickwave_present::taking::{
    edges_in_less_room, kept_said, moved_in_less_room, moved_said,
};
use escapement_tickwave_words::{tr, tr_n};

use super::sheet::InView;
use super::{AtRows, Row, Shaping, met, take_whole};
use crate::keys::{APP, FIELDS};
use crate::lines::{named, text_width};

const TICK: f32 = 16.0;
/// From the tick to the channel's own name, and from that to the name it gets.
const BEFORE: f32 = 8.0;
const AFTER: f32 = 4.0;
/// The least and the most room for the channels' own names.
const OWN: Rangef = Rangef {
    min: 28.0,
    max: 120.0,
};
const NAME: f32 = 76.0;
const UNIT: f32 = 52.0;
/// The least room for the name it gets.
const LEAST: f32 = 40.0;

/// The field for the name `channel` gets.
fn name_field(channel: usize) -> Id {
    at(channel).with("name")
}

/// What stands at `channel`'s row.
fn at(channel: usize) -> Id {
    Id::unique(("at a capture's row", channel))
}

/// Where a row's parts stand, and how what isn't its own does.
struct Place<'a> {
    room: Rect,
    own: f32,
    /// Its own name, as it is drawn.
    shown: &'a str,
    /// Its sheet is open.
    open: bool,
}

/// What a row's fields had done to them.
#[derive(Default)]
struct Did {
    /// Its own name, and whether that was pressed.
    own: Option<egui::Response>,
    opens: bool,
    menu: Option<egui::Pos2>,
    /// Enter was pressed in one.
    next: bool,
    left: bool,
    /// The focus is in them.
    held: bool,
}

impl Shaping {
    /// How much wider than its least the names' column is, for the channels' own names.
    pub fn wider(&self, ui: &Ui, p: &Palette) -> f32 {
        self.own_width(ui, p) - OWN.min
    }

    fn own_width(&self, ui: &Ui, p: &Palette) -> f32 {
        let wide = |r: &Row| {
            let own = self.names.of(r.channel);
            let own = if own.whole == r.own {
                own.shown
            } else {
                &r.own
            };
            text_width(ui, own, &p.labels).ceil()
        };
        OWN.clamp(self.rows.iter().map(wide).fold(0.0, f32::max))
    }

    /// What the graph's rows are to be the table of, `channels` those taken and `says` what
    /// `Shaping::says` gave, in a plot `wide`.
    pub fn taking<'a>(
        &mut self,
        ui: &Ui,
        p: &Palette,
        (channels, says): (&'a [usize], &'a [RowSays]),
        wide: f32,
    ) -> Taking<'a> {
        let mut taking = Taking::default();
        (taking.channels, taking.says) = (channels, says);
        taking.fields = TICK + BEFORE + self.own_width(ui, p) + AFTER + NAME;
        taking.cut = self.cut();
        taking.hold = self.holds.take();
        taking.band = met::band(wide);
        taking.pressed = self.pressed(ui.ctx());
        taking
    }

    /// What each row says: how far its channel is moved, else how many edges it has.
    pub fn says(&self) -> Vec<RowSays> {
        let says = |row: &Row| {
            let moved = self.shape.offset(row.channel);
            let edges = self.edges.get(row.channel).copied().flatten();
            if moved == 0 && edges.is_none() {
                return None;
            }
            Some(RowSays {
                channel: row.channel,
                words: match moved {
                    0 => edges_in_less_room(edges?),
                    _ => moved_in_less_room(moved_said(moved, self.timebase)),
                },
                more: edges.map_or(String::new(), |n| {
                    tr_n!(n, "{n} edge", "{n} edges", n = format_count(n as i64))
                }),
                made: moved != 0,
            })
        };
        self.rows.iter().filter_map(says).collect()
    }

    /// Lays the fields out in the `rooms` of the graph drawn in `all`, whose names end at `names`: what
    /// can be seen of them, and the one with the focus.
    pub(super) fn fields(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        (rooms, all, names): (&Rooms, Rect, f32),
        asked: &mut AtRows,
    ) {
        let held = self.held.take();
        let own = self.own_width(ui, p);
        let beyond = rooms.beyond_sight();
        let naming = self.naming.take().filter(|_| ui.is_enabled());
        let open = self.opened.as_ref().map(|o| o.channel);
        let (mut goes, mut next) = (naming, None);
        for (i, &(channel, room)) in rooms.rows.iter().enumerate() {
            let there = [held, goes].contains(&Some(channel));
            if !(rooms.shows.intersects(room) || beyond.contains(&i) || there) {
                continue;
            }
            // Beneath what stands in it.
            let whole = ui.interact(room.intersect(rooms.shows), at(channel), Sense::CLICK);
            if whole.secondary_clicked() {
                asked.menu = whole.interact_pointer_pos().map(|at| (channel, at));
            }
            let Some(at_row) = self.rows.iter().position(|r| r.channel == channel) else {
                self.derived_name(ui, p, (&whole, channel, room), rooms);
                continue;
            };
            let shown = self.shown_own(&self.rows[at_row]).to_owned();
            let row = &mut self.rows[at_row];
            if goes == Some(channel) {
                goes = None;
                take_whole(ui.ctx(), name_field(channel), &row.name);
                reveal(ui, rooms, room);
            }
            let place = Place {
                room,
                own,
                shown: &shown,
                open: open == Some(channel),
            };
            let mut inside = UiBuilder::new().scope_id(at(channel)).max_rect(room);
            inside = inside.layout(egui::Layout::left_to_right(egui::Align::Center));
            let mut inside = ui.new_child(inside);
            inside.shrink_clip_rect(rooms.shows);
            let did = row_ui(&mut inside, p, row, &place);
            if let Some(by) = did.own.filter(|_| did.opens || place.open) {
                let view = InView::new(all, rooms, names);
                self.sheet_at(channel, (by, room, view), did.opens);
            }
            asked.menu = asked.menu.or(did.menu.map(|at| (channel, at)));
            asked.left |= did.left;
            self.held = self.held.or(did.held.then_some(channel));
            if did.next {
                next = (rooms.rows[i + 1..].iter())
                    .map(|&(c, _)| c)
                    .find(|&c| self.lists(c));
            }
        }
        // One that isn't drawn yet; or the next one, which would be left at the same Enter now.
        self.naming = next.or(goes);
        if self.naming.is_some() {
            ui.ctx().request_repaint();
        }
        self.take_all(ui, rooms.over);
    }

    /// The name of a channel that its recording works out, which has nothing to type.
    fn derived_name(
        &self,
        ui: &Ui,
        p: &Palette,
        (whole, channel, room): (&egui::Response, usize, Rect),
        rooms: &Rooms,
    ) {
        let Some(derived) = self.derived_in.iter().find(|d| d.channel == channel) else {
            return;
        };
        let own = &derived.own;
        whole.widget_info(|| WidgetInfo::labeled(Role::Label, ui.is_enabled(), own));
        let words = WidgetText::from(egui::RichText::new(own).font(p.labels.clone()));
        let left = room.left() + TICK + BEFORE;
        let wide = room.right() - left;
        let words = words.into_galley(ui, Some(TextWrapMode::Truncate), wide, p.labels.clone());
        let at = pos2(left, room.center().y - words.size().y / 2.0);
        let taken = (derived.operands.iter()).all(|&c| self.taken(c) != Some(false));
        let ink = if taken { p.ink } else { p.ink_2 };
        ui.painter()
            .with_clip_rect(rooms.shows.intersect(ui.clip_rect()))
            .galley(at, words, ink);
    }

    /// The tick for every channel, over the rows, and how many are taken.
    fn take_all(&mut self, ui: &mut Ui, at: Rect) {
        let (taken, of) = (self.rows.iter().filter(|r| r.take).count(), self.rows.len());
        let mut all = taken == of && of > 0;
        let every = Checkbox::new(&mut all, kept_said(taken, of));
        let every = every.indeterminate(taken > 0 && taken < of);
        let from_left = egui::Layout::left_to_right(egui::Align::Center);
        let inside = UiBuilder::new()
            .scope_id(Id::unique("take every channel"))
            .max_rect(at);
        let every = ui.new_child(inside.layout(from_left)).add(every);
        if every.on_hover_text(tr!("Take all, or none")).changed() {
            for row in &mut self.rows {
                row.take = taken < of;
            }
        }
    }
}

/// A row's fields in `ui`, which is as large as its room.
fn row_ui(ui: &mut Ui, p: &Palette, row: &mut Row, place: &Place<'_>) -> Did {
    let mut did = Did::default();
    let room = place.room;
    let part = |left: f32, wide: f32| {
        Rect::from_min_size(pos2(left, room.top()), vec2(wide, room.height()))
    };
    let tick = Rect::from_center_size(part(room.left(), TICK).center(), vec2(TICK, TICK));
    let every = std::mem::replace(&mut ui.spacing_mut().interact_size, tick.size());
    let tick = ui.put(tick, Checkbox::without_text(&mut row.take));
    ui.spacing_mut().interact_size = every;
    named(ui, &tick, &tr!("Take {name}", name = row.source));
    let left = room.left() + TICK + BEFORE;
    let own = own_name(ui, p, row, (part(left, place.own), place));
    did.opens = own.clicked();
    if own.secondary_clicked() {
        did.menu = own.interact_pointer_pos().or(Some(own.rect.left_bottom()));
    }
    let hint = match row.source == row.own {
        true => tr!("name"),
        false => &row.source,
    };
    let edit = field(&mut row.name, hint).id(name_field(row.channel));
    // Flags at the row's scale take of the room: the name's field gives way, and the unit goes.
    let at = left + place.own + AFTER;
    let name = part(at, NAME.min((room.right() - at).max(LEAST)));
    let unit = part(room.right() - UNIT, UNIT);
    let fits = unit.left() >= name.right();
    let name = ui.put(name, edit);
    named(ui, &name, &tr!("Name for {name}", name = row.source));
    // Naming a channel takes it.
    row.take |= name.changed() && !row.name.trim().is_empty();
    did.own = Some(own.clone());
    let mut all = vec![tick, own, name.clone()];
    let mut fields = vec![name];
    if fits && row.derived.is_some() {
        let font = egui::TextStyle::Body.resolve(ui.style());
        let at = unit.right_center();
        ui.painter()
            .text(at, Align2::RIGHT_CENTER, &row.unit, font, p.ink);
    } else if fits && row.analog {
        let edit = field(&mut row.unit, tr!("unit"));
        let unit = ui.put(unit, edit);
        named(ui, &unit, &tr!("Unit for {name}", name = row.source));
        all.push(unit.clone());
        fields.push(unit);
    }
    for field in fields.iter().filter(|f| f.lost_focus()) {
        did.next |= APP.pressed(&field.ctx, FIELDS, Key::Enter);
        did.left |= APP.pressed(&field.ctx, FIELDS, Key::Escape);
    }
    did.held = all.iter().any(egui::Response::has_focus);
    did
}

fn field<'t>(text: &'t mut String, hint: &str) -> TextEdit<'t> {
    let edit = TextEdit::singleline(text).hint_text(hint);
    edit.align(Align2::LEFT_CENTER)
}

/// The channel's own name: the button that drops its sheet down.
fn own_name(ui: &Ui, p: &Palette, row: &Row, (at, place): (Rect, &Place<'_>)) -> egui::Response {
    let (ink, open) = (if row.take { p.ink } else { p.ink_2 }, place.open);
    let (words, _) = cut_name(ui.painter(), place.shown, &p.labels, ink, at.width());
    let middle = at.center().y;
    let tall = Rangef::point(middle).expand(words.size().y / 2.0 + 3.0);
    let at = Rect::from_x_y_ranges(at.x_range(), tall);
    let r = ui.interact(at, ui.scope_id().with("its own name"), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), &row.own));
    ui.ctx()
        .accesskit_node_builder(r.id, |n| n.set_expanded(open));
    if open || (ui.is_enabled() && r.hovered()) {
        ui.painter().rect_filled(at, 4.0, p.wash);
    }
    let words_at = pos2(at.left(), middle - words.size().y / 2.0);
    ui.painter().galley(words_at, words, ink);
    let own = &row.own;
    r.on_hover_text(match row.derived {
        Some(_) => tr!("{name}: what it's worked out from", name = own),
        None => tr!("{name}: move it, or keep part of it", name = own),
    })
}

/// Scrolls so that `room` is in sight under what stands over the rows.
fn reveal(ui: &Ui, rooms: &Rooms, room: Rect) {
    let covered = rooms.shows.top() - ui.clip_rect().top();
    let whole = room.with_min_y(room.top() - covered.max(0.0));
    ui.scroll_to_rect(whole.expand2(vec2(0.0, AFTER)), None);
}
