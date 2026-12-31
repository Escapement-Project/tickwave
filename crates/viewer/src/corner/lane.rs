//! Under the recording's name, past back, forward and the whole of it: a note to write, and Send.

use eframe::egui::accesskit::Toggled;
use eframe::egui::{
    FontId, Id, Rect, Response, Role, Sense, TextWrapMode, Ui, UiBuilder, WidgetInfo, WidgetText,
    pos2, vec2,
};
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::icons::{self, Mark, ROOM, SQUARE};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use super::{CLEAR, GAP, over};
use crate::capture::Capture;
use crate::lines;

/// How wide Note is with its word at the least, the room at its sides, and between its mark and word.
const WORDED: f32 = 64.0;
const BEFORE: f32 = 6.0;
const APART: f32 = 5.0;
const WORDS: f32 = 13.0;
/// What the graph may need of the lane: where the cursors' flags fill the plot's, it puts one mark
/// here.
const MARK: f32 = 30.0;
const NOTE: Marked = tr_mark!("Write a note");
const HOW: Marked = tr_mark!("Write a note, from A to B where they are set");
pub const SEND: Marked = tr_mark!("Send it");

/// What stands at the lane's right end, by the room there is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stands {
    /// How wide Note is, where there is room for it.
    note: Option<f32>,
    /// How wide all of it is, with what it leaves before the strip.
    pub wide: f32,
}

impl Stands {
    pub fn of(ui: &Ui, lane: Rect) -> Self {
        let sends = SQUARE + CLEAR;
        let word = lines::text_width(ui, tr!("Note"), &font());
        let worded = WORDED.max((BEFORE + ROOM + APART + word + BEFORE).round());
        let note = [(worded, MARK), (SQUARE, 0.0)].into_iter();
        let mut note = note.filter(|(wide, over)| sends + GAP + wide + over <= lane.width());
        let note = note.next().map(|(wide, _)| wide);
        Self {
            note,
            wide: sends + note.map_or(0.0, |wide| wide + GAP),
        }
    }
}

fn font() -> FontId {
    FontId::new(WORDS, desktop::Role::Body.font().family)
}

/// Lays Note and Send out at the right end of `lane`, Send shown `open`. Send, where the recording is
/// one that can be sent.
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    lane: Rect,
    (capture, open): (&mut Capture, bool),
) -> Option<Response> {
    // A picture has nothing to press.
    if capture.picture.next() {
        return None;
    }
    let stands = Stands::of(ui, lane);
    let at = lane.with_min_x(lane.right() - stands.wide);
    over(ui, at, "a note, and sending it", |ui| {
        let end = at.right() - CLEAR;
        if let (Some(wide), Some(may)) = (stands.note, capture.may_note()) {
            let at = square(end - SQUARE - GAP - wide, at, wide);
            note(ui, p, at, may, capture);
        }
        if capture.stage.shaping().is_some() {
            return None;
        }
        let build = UiBuilder::new().max_rect(square(end - SQUARE, at, SQUARE));
        let send = icons::plain(&mut ui.new_child(build), p, Mark::Send, of(SEND));
        ui.ctx()
            .accesskit_node_builder(send.id, |n| n.set_expanded(open));
        if open {
            ui.painter().rect_filled(send.rect, 6.0, p.wash);
        }
        Some(send)
    })
}

/// A button's place `wide` across from `left`, in the middle of `lane`.
fn square(left: f32, lane: Rect, wide: f32) -> Rect {
    let top = lane.center().y - SQUARE / 2.0;
    Rect::from_min_size(pos2(left, top), vec2(wide, SQUARE))
}

/// Note, pressed while the reader writes one: pressed again it lets that go.
fn note(ui: &mut Ui, p: &Palette, at: Rect, may: Result<(), &'static str>, capture: &mut Capture) {
    let on = capture.writes_note();
    let off = may.err().filter(|_| !on);
    let ui = &mut ui.new_child(UiBuilder::new().max_rect(at));
    if off.is_some() {
        ui.disable();
    }
    let r = ui.interact(at, Id::unique("write a note"), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, off.is_none(), of(NOTE)));
    ui.ctx().accesskit_node_builder(r.id, |n| {
        n.set_toggled(if on { Toggled::True } else { Toggled::False });
        if let Some(off) = off {
            n.set_description(of(off));
        }
    });
    if on || r.hovered() || r.is_pointer_button_down_on() {
        ui.painter().rect_filled(at, 6.0, p.wash);
    }
    let middle = at.center();
    if at.width() <= SQUARE {
        icons::draw(ui.painter(), Mark::AddNote, middle, p.ink);
    } else {
        let mark = pos2(at.left() + BEFORE + ROOM / 2.0, middle.y);
        icons::draw(ui.painter(), Mark::AddNote, mark, p.ink);
        let wrap = Some(TextWrapMode::Extend);
        let words = WidgetText::from(tr!("Note")).into_galley(ui, wrap, f32::INFINITY, font());
        let left = at.left() + BEFORE + ROOM + APART;
        let top = middle.y - words.size().y / 2.0;
        ui.painter().galley(pos2(left, top), words, p.ink);
    }
    if r.clicked() {
        capture.note(ui.ctx());
    }
    r.on_hover_text(of(HOW))
        .on_disabled_hover_text(off.unwrap_or_else(|| of(HOW)));
}
