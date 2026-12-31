//! What stands on the band over each recording's rows while recordings are merged: its name, which
//! puts its rows away, what takes it out, and how far it is moved, which the band's own drag sets
//! too.

use eframe::egui::{
    self, Align2, Color32, Frame, Id, Key, Margin, Rangef, Rect, Role, Sense, TextEdit,
    TextWrapMode, Ui, UiBuilder, Vec2, WidgetInfo, WidgetText, pos2, vec2,
};
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_egui::icons::{self, Mark, SQUARE};
use escapement_tickwave_egui::two_clocks::drift_text;
use escapement_tickwave_egui::{Clock, Palette, Rooms};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use super::{Asked, Head, Shaping, met, say_unreadable, take_whole};
use crate::capture_words::{align_label, hold_label, remove_label};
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
/// What holds the recording, in the pill's right end: its height, the size of its words, and the room
/// round them. It is as wide as the widest of what it says, or its mark alone on a band narrower than
/// `ROOMY` that has no drift to say.
const HOLD: f32 = 20.0;
const HELD: f32 = 12.5;
const HOLD_PAD: f32 = 8.0;
const HOLD_GAP: f32 = 5.0;
const ROOMY: f32 = 460.0;
const HOLDS: [Marked; 2] = [tr_mark!("Hold it here"), tr_mark!("Held here")];

/// The parts of a head that stand on its band, by their ids in its own (`head_id`).
const ALIGN: &str = "align";
const HOLDER: &str = "hold";

fn head_id(g: usize) -> Id {
    Id::unique(("a recording's head", g))
}

/// What a head's parts had done to them.
#[derive(Default)]
struct Did {
    removes: bool,
    aligns: bool,
    holds: bool,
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

    /// Whether the press under way began on what stands on a band.
    pub(super) fn pressed(&self, ctx: &egui::Context) -> bool {
        let down = |id| (ctx.read_response(id)).is_some_and(|r| r.is_pointer_button_down_on());
        let on = |g| [ALIGN, HOLDER].map(|part| head_id(g).with(part));
        (0..self.heads.len()).flat_map(on).any(down)
    }

    /// Lays out what stands on the bands of the graph's `rooms`, whose names end at `names`.
    pub(super) fn on_heads(&mut self, ui: &mut Ui, p: &Palette, rooms: &Rooms, names: f32) {
        for room in &rooms.heads {
            let g = room.group;
            let met = self.shape.met(g).map(|&met| {
                let called = |c| self.called_of(c).map(str::to_owned);
                (met, [met.moved, met.onto].map(|e| called(e.channel)))
            });
            let line = room.rect.with_max_y(room.rect.top() + met::LINE);
            let Some(head) = self.heads.get_mut(g) else {
                continue;
            };
            let inside = UiBuilder::new().scope_id(head_id(g)).max_rect(room.rect);
            let mut ui = ui.new_child(inside);
            ui.shrink_clip_rect(rooms.shows);
            let mut did = Did::default();
            let clock = self.shape.clock(g);
            who(&mut ui, p, head, line.with_max_x(names), &mut did);
            let line = line.with_min_x(names);
            let pill = by(&mut ui, p, head, (line, room.grip, clock), &mut did);
            if let Some((met, [moved, onto])) = &met {
                let called = [0, 1].map(|by| [&*moved[by], &*onto[by]]);
                let band = room.rect.with_min_x(names);
                met::show(&mut ui, p, (*met, called), (band, pill));
            }
            if did.aligns {
                self.take_align(g);
            }
            if did.removes {
                self.asked = Some(Asked::Remove(g));
            }
            if did.holds {
                self.holds = Some(g);
                ui.ctx().request_repaint();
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
    let label = tr!("{name}: its rows", name = head.name);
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

/// What stands amid a band: how far its recording is moved, after an arrow, and what holds it there.
struct Pill {
    pill: Rect,
    text: Rect,
    hold: Rect,
}

impl Pill {
    /// Amid `band`, its text `wide` and what holds the recording `holds` wide.
    fn in_band(band: Rect, wide: f32, holds: f32) -> Self {
        let size = vec2(10.0 + ARROW + 6.0 + wide + 10.0 + holds + 2.0, PILL);
        let pill = Rect::from_center_size(band.center(), size);
        let text = pill.left() + 10.0 + ARROW + 6.0;
        let hold = pos2(pill.right() - 2.0 - holds / 2.0, pill.center().y);
        Self {
            pill,
            text: Rect::from_x_y_ranges(Rangef::new(text, text + wide), pill.y_range()),
            hold: Rect::from_center_size(hold, vec2(holds, HOLD)),
        }
    }
}

/// How far the recording is moved, amid `band`, whose drag is `grip`'s, and what holds it there: the
/// words let the band under them be dragged, and are a field once they are pressed. Gives the pill's
/// place.
fn by(
    ui: &mut Ui,
    p: &Palette,
    head: &mut Head,
    (band, grip, clock): (Rect, Id, Option<&Clock>),
    did: &mut Did,
) -> Rect {
    let id = ui.scope_id().with(ALIGN);
    let font = egui::FontId::new(FIGURES, p.figures.family.clone());
    let page = look::face(ui.style()).page;
    let shown = match head.align.is_empty() {
        true => "0".to_owned(),
        false => head.align.clone(),
    };
    let one = text_width(ui, "0", &font);
    let wide = one * shown.chars().count().clamp(LEAST, MOST) as f32;
    let drift = clock.map_or_else(String::new, |c| drift_text(c.stretch));
    let holds = hold_width(ui, band.width() >= ROOMY || !drift.is_empty());
    let Pill {
        pill,
        text,
        hold: at,
    } = Pill::in_band(band, wide.ceil(), holds);
    let fill = if head.unreadable { p.fault_ink } else { p.ink };
    let was = std::mem::replace(&mut head.typing, ui.memory(|m| m.has_focus(id)));
    if was && !head.typing {
        // Before this frame: by Escape, or to what another part of the window put it on.
        if ui.memory(|m| m.focused().is_none()) {
            head.align.clone_from(&head.written);
            ui.memory_mut(|m| m.request_focus(grip));
        }
        did.aligns = head.align != head.written;
    }
    let mark = pos2(pill.left() + 10.0 + ARROW / 2.0, pill.center().y);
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
                ui.memory_mut(|m| m.request_focus(grip));
            }
        }
        edit
    } else {
        let r = ui.interact(pill.with_max_x(text.right() + 4.0), id, Sense::click());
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
    r.on_hover_text(tr!("Drag the band, or type how far to move it"));
    did.holds = hold(ui, (page, fill), &head.name, at, clock.map(|_| drift));
    pill
}

fn hold_font() -> egui::FontId {
    egui::FontId::new(HELD, desktop::Role::Instruction.font().family)
}

/// How wide what holds a recording is, with its words or its mark alone.
fn hold_width(ui: &Ui, says: bool) -> f32 {
    let font = hold_font();
    // As wide as the drift that takes the most.
    let drift = tr!("{amount} slow", amount = tr!("under 0.1 ppm"));
    let words = [of(HOLDS[0]), of(HOLDS[1]), &drift];
    let words = words.map(|w| text_width(ui, w, &font)).into_iter();
    let words = words.fold(0.0, f32::max).ceil() + HOLD_GAP;
    2.0 * HOLD_PAD + ARROW + if says { words } else { 0.0 }
}

/// The button at `at`, in `ink` on `under`, that holds the recording `name` where it lies, or lets go of
/// it: `held` is how far its clock is off, None where it isn't held. Whether it was pressed.
fn hold(
    ui: &Ui,
    (ink, under): (Color32, Color32),
    name: &str,
    at: Rect,
    held: Option<String>,
) -> bool {
    let r = ui.interact(at, ui.scope_id().with(HOLDER), Sense::click());
    let drift = held.as_deref().unwrap_or_default();
    r.widget_info(|| {
        let label = hold_label(name, drift);
        WidgetInfo::selected(Role::Button, ui.is_enabled(), held.is_some(), label)
    });
    if held.is_some() || (ui.is_enabled() && r.hovered()) {
        let fill = ink.lerp_to_gamma(under, 0.76);
        ui.painter().rect_filled(at, HOLD / 2.0, fill);
    }
    let mark = pos2(at.left() + HOLD_PAD + ARROW / 2.0, at.center().y);
    icons::sized(ui.painter(), (Mark::Pin, ARROW), mark, ink);
    let words = match (&held, drift) {
        (None, _) => of(HOLDS[0]),
        (Some(_), "") => of(HOLDS[1]),
        (Some(_), drift) => drift,
    };
    let left = mark.x + ARROW / 2.0 + HOLD_GAP;
    if left < at.right() - HOLD_PAD {
        let from = pos2(left, at.center().y);
        (ui.painter()).text(from, Align2::LEFT_CENTER, words, hold_font(), ink);
    }
    let tip = match held {
        None => {
            tr!(
                "Hold it here. Dragged somewhere else after that, it stretches, as a clock that runs \
                 apart needs"
            )
        }
        Some(_) => tr!("Let go: both clocks run alike again"),
    };
    let pressed = r.clicked();
    r.on_hover_text(tip);
    pressed
}
