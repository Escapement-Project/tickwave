//! The row of tabs over the window, and what it and the keys do with them.

use std::sync::atomic::{AtomicU64, Ordering};

use eframe::egui::{
    self, FontId, Id, Key, PointerButton, Pos2, Rect, Response, Role, Sense, Stroke, TextWrapMode,
    Ui, WidgetInfo, WidgetText, pos2, vec2,
};
use escapement_tickwave_desktop::{self as desktop, Face};
use escapement_tickwave_words::tr;

use crate::keys::{self, APP};
use crate::look;

/// The row's height, and a tab's in it.
const ROW: f32 = 38.0;
const TALL: f32 = 32.0;
const ROUND: u8 = 7;
/// The room before the first tab, and between two.
const START: f32 = 8.0;
const GAP: f32 = 2.0;
/// The room before a tab's name, and on both sides of the cross.
const BEFORE: f32 = 12.0;
const END: f32 = 4.0;
/// A cross, or the plus.
const SQUARE: f32 = 24.0;
/// The dot of one that isn't saved, and the room before it. Kept where there's none, so that no tab
/// moves as it comes and goes.
const DOT: f32 = 8.0;
const DOT_ROOM: f32 = 6.0;
/// What a tab is at the most, and what it is cut to before the row scrolls.
const MOST: f32 = 280.0;
const LEAST: f32 = 104.0;

/// Tells a tab from the others for as long as the window is open, wherever it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TabId(u64);

impl Default for TabId {
    /// One that no other tab has.
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// What the row, or a key, does with the tabs. Each by its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    New,
    Show(usize),
    Shut(usize),
    /// To the place of another, which makes room.
    Move(usize, usize),
}

/// What the row shows of a tab.
pub struct Shown {
    pub id: TabId,
    pub name: String,
    /// The whole path, or where it's from.
    pub place: Option<String>,
    pub unsaved: bool,
}

/// What the window's keys do with `count` tabs, the one at `at` in front.
pub fn keyed(ctx: &egui::Context, at: usize, count: usize) -> Vec<Do> {
    let pressed = |press| APP.take_once(ctx, keys::ANYWHERE, press);
    let mut does = Vec::new();
    if pressed(keys::NEW_TAB) {
        does.push(Do::New);
    }
    if pressed(keys::SHUT) {
        does.push(Do::Shut(at));
    }
    if pressed(keys::NEXT_TAB) {
        does.push(Do::Show((at + 1) % count));
    }
    if pressed(keys::LAST_TAB) {
        does.push(Do::Show((at + count - 1) % count));
    }
    let picked = (keys::PICK_TAB.into_iter().enumerate()).find(|&(_, press)| pressed(press));
    if let Some((k, _)) = picked.filter(|&(k, _)| k < count) {
        does.push(Do::Show(k));
    }
    does
}

/// The row of `tabs`, the one at `at` in front. Where `off` says why, it takes nothing.
pub fn row(ui: &mut Ui, tabs: &[Shown], at: usize, off: Option<&'static str>) -> Vec<Do> {
    let face = look::face(ui.style());
    let frame = egui::Frame::new().fill(face.sunken);
    let row = egui::Panel::top("tabs")
        .frame(frame)
        .exact_size(ROW)
        .show_separator_line(false)
        .show(ui, |ui| {
            let all = ui.max_rect();
            let line = Stroke::new(1.0, face.hair);
            (ui.painter()).hline(all.x_range(), all.bottom() - 0.5, line);
            draw(ui, face, tabs, (at, off))
        });
    row.inner
}

fn font(front: bool) -> FontId {
    let weight = match front {
        true => desktop::Role::Instruction,
        false => desktop::Role::Label,
    };
    FontId::new(13.0, weight.font().family)
}

/// The width each tab has in `room`: what its name needs, to `MOST`. Where that is too much the
/// widest are cut to one width, `LEAST` at the least, which may be more than `room` takes.
fn widths(needs: &[f32], room: f32) -> Vec<f32> {
    let gaps = GAP * needs.len() as f32;
    let fits = |most: f32| needs.iter().map(|w| w.min(most)).sum::<f32>() + gaps <= room;
    let mut most = MOST;
    while most > LEAST && !fits(most) {
        most -= 1.0;
    }
    needs.iter().map(|w| w.min(most)).collect()
}

fn draw(
    ui: &mut Ui,
    face: &Face,
    tabs: &[Shown],
    (at, off): (usize, Option<&'static str>),
) -> Vec<Do> {
    let mut does = Vec::new();
    let all = ui.max_rect();
    let room = all.width() - START - 2.0 * END - SQUARE;
    // As wide as in front, so that none changes its width as it comes there.
    let needs: Vec<f32> = (tabs.iter())
        .map(|tab| {
            let name = crate::lines::text_width(ui, &tab.name, &font(true)).ceil();
            BEFORE + name + DOT_ROOM + DOT + END + SQUARE + END
        })
        .collect();
    let widths = widths(&needs, room);
    let long: f32 = widths.iter().map(|w| w + GAP).sum();
    let shown = Rect::from_min_size(
        pos2(all.left() + START, all.bottom() - TALL),
        vec2(long.min(room), TALL),
    );
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(shown));
    egui::ScrollArea::horizontal()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut inside, |ui| {
            let (row, _) = ui.allocate_exact_size(vec2(long, TALL), Sense::hover());
            let mut left = row.left();
            let mut middles = Vec::new();
            for width in &widths {
                middles.push(left + width / 2.0);
                left += width + GAP;
            }
            let mut focus = None;
            for (k, (tab, width)) in tabs.iter().zip(&widths).enumerate() {
                let slot =
                    Rect::from_center_size(pos2(middles[k], row.center().y), vec2(*width, TALL));
                let (tab, cross) = one(ui, face, (tab, slot), (k == at, off));
                if cross.clicked() || tab.middle_clicked() {
                    does.push(Do::Shut(k));
                } else if tab.clicked() || tab.drag_started_by(PointerButton::Primary) {
                    does.push(Do::Show(k));
                }
                if tab.dragged_by(PointerButton::Primary)
                    && let Some(to) = tab
                        .interact_pointer_pos()
                        .and_then(|p| over(&middles, k, p))
                {
                    does.push(Do::Move(k, to));
                }
                if tab.has_focus() && off.is_none() {
                    let count = tabs.len();
                    let steps = [(Key::ArrowLeft, count - 1), (Key::ArrowRight, 1)];
                    for (_, by) in
                        (steps.into_iter()).filter(|&(key, _)| APP.take(ui.ctx(), keys::TABS, key))
                    {
                        let to = (k + by) % count;
                        does.push(Do::Show(to));
                        focus = Some(id(tabs[to].id));
                    }
                }
            }
            // Once all are drawn: one that isn't a Tab stop yet gives up the focus as it's drawn.
            if let Some(focus) = focus {
                ui.memory_mut(|m| m.request_focus(focus));
            }
        });
    let plus = Rect::from_center_size(
        pos2(shown.right() + END + SQUARE / 2.0, shown.center().y),
        vec2(SQUARE, SQUARE),
    );
    let new = square(ui, face, (plus, Id::unique("a new tab")), off.is_none());
    new.widget_info(|| WidgetInfo::labeled(Role::Button, off.is_none(), tr!("New tab")));
    stroke(ui, face, plus.center(), [vec2(5.0, 0.0), vec2(0.0, 5.0)]);
    if new.clicked() {
        does.push(Do::New);
    }
    new.on_hover_text(tr!("New tab ({key})", key = keys::NEW_TAB.text(ui.ctx())));
    does
}

/// The place that the tab at `from`, dragged with the pointer at `p`, takes: that of the furthest
/// one whose middle the pointer has gone past.
fn over(middles: &[f32], from: usize, p: Pos2) -> Option<usize> {
    let after = middles.iter().rposition(|&x| p.x > x).filter(|&k| k > from);
    let before = middles.iter().position(|&x| p.x < x).filter(|&k| k < from);
    after.or(before)
}

fn id(tab: TabId) -> Id {
    Id::unique(("a tab", tab))
}

/// One tab in `slot`, and its cross.
fn one(
    ui: &mut Ui,
    face: &Face,
    (tab, slot): (&Shown, Rect),
    (front, off): (bool, Option<&'static str>),
) -> (Response, Response) {
    let id = id(tab.id);
    let sense = match (off, front) {
        (Some(_), _) => Sense::hover(),
        // The row's one Tab stop.
        (None, true) => Sense::click_and_drag(),
        (None, false) => Sense::CLICK | Sense::DRAG,
    };
    let response = ui.interact(slot, id, sense);
    if front {
        // Into sight as it comes to the front; the wheel may then take it out.
        let last = Id::unique("the tab in front");
        if ui.data(|d| d.get_temp::<TabId>(last)) != Some(tab.id) {
            ui.data_mut(|d| d.insert_temp(last, tab.id));
            ui.scroll_to_rect(slot, None);
        }
    }
    let fill = match (front, response.hovered()) {
        (true, _) => Some(face.page),
        (false, true) => Some(face.washed(face.sunken)),
        (false, false) => None,
    };
    let corners = egui::CornerRadius {
        nw: ROUND,
        ne: ROUND,
        sw: 0,
        se: 0,
    };
    if let Some(fill) = fill {
        // Over the row's own line, where it's in front.
        ui.painter().rect_filled(slot, corners, fill);
    }
    let cross = Rect::from_center_size(
        pos2(slot.right() - END - SQUARE / 2.0, slot.center().y),
        vec2(SQUARE, SQUARE),
    );
    let dot = pos2(cross.left() - END - DOT / 2.0, slot.center().y);
    if tab.unsaved {
        (ui.painter()).circle_filled(dot, DOT / 2.0, face.attention_fill);
    }
    let left = slot.left() + BEFORE;
    let room = dot.x - DOT / 2.0 - DOT_ROOM - left;
    let ink = if front { face.ink } else { face.ink_2 };
    let text = WidgetText::from(tab.name.as_str()).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        room,
        font(front),
    );
    let top = slot.center().y - text.size().y / 2.0;
    ui.painter().galley(pos2(left, top), text, ink);
    let named = match tab.unsaved {
        true => tr!("{name}, not saved", name = tab.name),
        false => tab.name.clone(),
    };
    response.widget_info(|| WidgetInfo::selected(Role::Tab, off.is_none(), front, &named));
    let shut = square(ui, face, (cross, id.with("shut")), off.is_none());
    shut.widget_info(|| {
        WidgetInfo::labeled(
            Role::Button,
            off.is_none(),
            tr!("Close {name}", name = tab.name),
        )
    });
    let diagonal = 4.0;
    let cross = [vec2(diagonal, diagonal), vec2(diagonal, -diagonal)];
    stroke(ui, face, shut.rect.center(), cross);
    let response = match &tab.place {
        Some(place) => response.on_hover_text(place),
        None => response,
    };
    (response, shut.on_hover_text(tr!("Close the tab")))
}

/// A square that is pressed, washed under the pointer. The keys have their own way to what it does.
fn square(ui: &Ui, face: &Face, (at, id): (Rect, Id), on: bool) -> Response {
    let sense = if on { Sense::CLICK } else { Sense::hover() };
    let response = ui.interact(at, id, sense);
    if on && response.hovered() {
        ui.painter()
            .rect_filled(at, 6.0, face.ink.gamma_multiply(desktop::WASH));
    }
    response
}

/// Two lines through `middle`, each as far as `half` to both its sides.
fn stroke(ui: &Ui, face: &Face, middle: Pos2, halves: [egui::Vec2; 2]) {
    for half in halves {
        let line = Stroke::new(1.5, face.ink);
        ui.painter()
            .line_segment([middle - half, middle + half], line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each as wide as its name needs, the widest cut to one width where the room is short, and none
    /// under the least.
    #[test]
    fn the_widest_give_way() {
        assert_eq!(widths(&[120.0, 400.0], 900.0), [120.0, MOST]);
        assert_eq!(widths(&[120.0, 260.0, 280.0], 526.0), [120.0, 200.0, 200.0]);
        assert_eq!(widths(&[90.0, 300.0, 300.0], 100.0), [90.0, LEAST, LEAST]);
    }

    /// Dragged past another's middle it takes that one's place, past two the further one's, and
    /// between its neighbours' it keeps its own.
    #[test]
    fn a_dragged_tab_takes_the_place_it_is_over() {
        let middles = [50.0, 150.0, 250.0];
        let at = |from, x| over(&middles, from, pos2(x, 10.0));
        assert_eq!(
            [at(0, 90.0), at(0, 151.0), at(0, 300.0)],
            [None, Some(1), Some(2)]
        );
        assert_eq!(
            [at(1, 60.0), at(1, 49.0), at(1, 251.0)],
            [None, Some(0), Some(2)]
        );
        assert_eq!(
            [at(2, 149.0), at(2, 10.0), at(2, 400.0)],
            [Some(1), Some(0), None]
        );
    }
}
