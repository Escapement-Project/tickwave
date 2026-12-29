//! What stands on the band over each recording's rows while recordings are merged: its name, which
//! puts its rows away, what takes it out, and how far it is moved, which the band's own drag sets
//! too.

use eframe::egui::{
    self, Align2, Color32, Frame, Id, Key, Margin, Rangef, Rect, Role, Sense, TextEdit,
    TextWrapMode, Ui, UiBuilder, Vec2, WidgetInfo, WidgetText, pos2, vec2,
};
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_egui::icons::{self, Mark, SQUARE};
use escapement_tickwave_egui::{HeadRoom, Palette, Rooms};

use super::{Asked, Head, Shaping, say_unreadable, take_whole};
use crate::capture_words::{align_label, remove_label};
use crate::keys::{APP, FIELDS};
use crate::lines::{named, text_width};
use crate::look;

/// The button that folds a recording's rows: its height, and the room round what is in it.
const TALL: f32 = 26.0;
const ARROW: f32 = 16.0;
const PAD: f32 = 4.0;
const NAMED: f32 = 13.0;
/// What says how far the recording is moved: its height, the size of its figures, the least of them
/// it has room for, so that it holds its place as the band is dragged, and the most.
const PILL: f32 = 24.0;
const FIGURES: f32 = 12.5;
const LEAST: usize = 14;
const MOST: usize = 24;

/// What a head's parts had done to them.
#[derive(Default)]
struct Did {
    removes: bool,
    aligns: bool,
}

impl Shaping {
    /// The channels whose rows are put away under their recordings' names.
    pub fn folded(&self) -> Vec<usize> {
        let groups = self.shape.groups().iter().zip(&self.heads);
        let folded = groups.filter(|(_, head)| head.folded);
        folded
            .flat_map(|((_, channels), _)| channels.clone())
            .collect()
    }

    /// Lays out what stands on the bands of the graph's `rooms`, whose names end at `names`.
    pub(super) fn on_heads(&mut self, ui: &mut Ui, p: &Palette, rooms: &Rooms, names: f32) {
        for room in &rooms.heads {
            let g = room.group;
            let Some(head) = self.heads.get_mut(g) else {
                continue;
            };
            let id = Id::unique(("a recording's head", g));
            let inside = UiBuilder::new().scope_id(id).max_rect(room.rect);
            let mut ui = ui.new_child(inside);
            ui.shrink_clip_rect(rooms.shows);
            let mut did = Did::default();
            who(&mut ui, p, head, room.rect.with_max_x(names), &mut did);
            by(&mut ui, p, head, (room, names), &mut did);
            if did.aligns {
                self.take_align(g);
            }
            if did.removes {
                self.asked = Some(Asked::Remove(g));
            }
        }
    }
}

/// The recording's name, which folds its rows, and what takes it out, in `at`.
fn who(ui: &mut Ui, p: &Palette, head: &mut Head, at: Rect, did: &mut Did) {
    let middle = at.center().y;
    let shut = pos2(at.right() - PAD - SQUARE / 2.0, middle);
    let shut = Rect::from_center_size(shut, Vec2::splat(SQUARE));
    let remove = ui.scope_builder(UiBuilder::new().max_rect(shut), |ui| {
        icons::plain(ui, p, Mark::Shut, &remove_label(&head.name))
    });
    did.removes = remove.inner.clicked();
    let from = at.left() + 2.0;
    let wide = shut.left() - PAD - from - ARROW - 2.0 - PAD - 2.0;
    let font = egui::FontId::new(NAMED, desktop::Role::Instruction.font().family);
    let words = WidgetText::from(egui::RichText::new(&head.name).font(font.clone()));
    let words = words.into_galley(ui, Some(TextWrapMode::Truncate), wide, font);
    let size = vec2(ARROW + 2.0 + words.size().x + PAD + 2.0, TALL);
    let fold = Rect::from_min_size(pos2(from, middle - TALL / 2.0), size);
    let r = ui.interact(fold, ui.scope_id().with("fold"), Sense::click());
    let label = format!("{}: its rows", head.name);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), &label));
    ui.ctx()
        .accesskit_node_builder(r.id, |n| n.set_expanded(!head.folded));
    if ui.is_enabled() && r.hovered() {
        ui.painter().rect_filled(fold, 6.0, p.wash);
    }
    let mark = if head.folded { Mark::After } else { Mark::Down };
    let arrow = pos2(fold.left() + ARROW / 2.0, middle);
    icons::sized(ui.painter(), (mark, ARROW), arrow, p.ink);
    let at = pos2(fold.left() + ARROW + 2.0, middle - words.size().y / 2.0);
    ui.painter().galley(at, words, p.ink);
    if r.clicked() {
        head.folded = !head.folded;
    }
    r.on_hover_text(&head.name);
}

/// How far the recording is moved, amid the band right of `names`: the words let the band under them
/// be dragged, and are a field once they are pressed.
fn by(ui: &mut Ui, p: &Palette, head: &mut Head, (room, names): (&HeadRoom, f32), did: &mut Did) {
    let id = ui.scope_id().with("align");
    let font = egui::FontId::new(FIGURES, p.figures.family.clone());
    let page = look::face(ui.style()).page;
    let shown = match head.align.is_empty() {
        true => "0".to_owned(),
        false => head.align.clone(),
    };
    let one = text_width(ui, "0", &font);
    let wide = one * shown.chars().count().clamp(LEAST, MOST) as f32;
    let size = vec2(10.0 + ARROW + 6.0 + wide.ceil() + 10.0, PILL);
    let middle = pos2(
        f32::midpoint(names, room.rect.right()),
        room.rect.center().y,
    );
    let pill = Rect::from_center_size(middle, size);
    let fill = if head.unreadable { p.fault_ink } else { p.ink };
    let text = Rect::from_x_y_ranges(
        Rangef::new(pill.left() + 10.0 + ARROW + 6.0, pill.right() - 10.0),
        pill.y_range(),
    );
    let was = std::mem::replace(&mut head.typing, ui.memory(|m| m.has_focus(id)));
    if was && !head.typing {
        // Before this frame: by Escape, or to what another part of the window put it on.
        if ui.memory(|m| m.focused().is_none()) {
            head.align.clone_from(&head.written);
            ui.memory_mut(|m| m.request_focus(room.grip));
        }
        did.aligns = head.align != head.written;
    }
    let mark = pos2(pill.left() + 10.0 + ARROW / 2.0, middle.y);
    let drawn = |ui: &Ui| {
        ui.painter().rect_filled(pill, PILL / 2.0, fill);
        icons::sized(ui.painter(), (Mark::Move, ARROW), mark, page);
    };
    let r = if head.typing {
        drawn(ui);
        let edit = TextEdit::singleline(&mut head.align)
            .id(id)
            .font(font.clone())
            .text_color(page)
            .background_color(Color32::TRANSPARENT)
            .frame(Frame::NONE)
            .margin(Margin::ZERO)
            .hint_text(egui::RichText::new("0").font(font).color(page))
            .align(Align2::CENTER_CENTER);
        let edit = ui.put(text, edit);
        if edit.lost_focus() {
            head.typing = false;
            did.aligns |= head.align != head.written;
            if APP.pressed(ui.ctx(), FIELDS, Key::Enter) {
                ui.memory_mut(|m| m.request_focus(room.grip));
            }
        }
        edit
    } else {
        let r = ui.interact(pill, id, Sense::click());
        r.widget_info(|| WidgetInfo::text_edit(ui.is_enabled(), &shown, &shown, "0"));
        drawn(ui);
        (ui.painter()).text(text.center(), Align2::CENTER_CENTER, shown, font, page);
        if r.clicked() || r.gained_focus() {
            take_whole(ui.ctx(), id, &head.align);
            ui.ctx().request_repaint();
        }
        r
    };
    named(ui, &r, &align_label(&head.name));
    say_unreadable(ui, &r, head.unreadable);
    r.on_hover_text("Drag the band, or type how far to move it");
}
