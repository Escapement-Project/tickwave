//! A cursor's time typed at its flag, with `Graph::overview`.

use egui::accesskit::Invalid;
use egui::{Align2, FontSelection, Frame as Around, Margin, TextEdit, UiBuilder, Widget};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::time::{to_ticks, typed_time};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use super::*;
use crate::cursors::FLAG_PAD;

/// What is said of text that isn't a time, as the web view says it.
pub(super) const HOW: Marked = tr_mark!("Write a time as \"12.4 ms\"");
/// The field's least width, in points.
const FIELD: f32 = 120.0;

/// The tick `text` gives, typed in place of the time `shown`, in a recording over `extent`, or why
/// it gives none. `clock` is the recording's timebase and the step its times are written to.
pub fn typed_tick(
    text: &str,
    shown: &str,
    clock: (Ratio, Ratio),
    extent: &Range<i64>,
) -> Result<i64, String> {
    let (timebase, step) = clock;
    let spec = typed_time(text, shown).ok_or(of(HOW))?;
    let at = |t| format_interval(t, timebase, step);
    (to_ticks(&spec, timebase).filter(|t| (extent.start..=extent.end).contains(t))).ok_or_else(
        || {
            tr!(
                "The capture goes from {from} to {to}",
                from = at(extent.start),
                to = at(extent.end)
            )
        },
    )
}

/// The time being typed for a cursor.
#[derive(Clone, Debug)]
pub(super) struct Typing {
    which: usize,
    text: String,
    /// The time it stands in for, which gives a number alone its unit.
    shown: String,
    /// Why the text isn't a time, once Enter has asked for it.
    wrong: Option<String>,
    /// Not drawn yet: it takes the focus as it is.
    fresh: bool,
}

/// Says under the field at `rect` why what is typed there won't do, within `across`.
pub(crate) fn says_wrong(
    painter: &egui::Painter,
    p: &Palette,
    (rect, across): (Rect, egui::Rangef),
    why: &str,
) {
    let words = painter.layout_no_wrap(why.to_owned(), p.labels.clone(), p.surface);
    let size = words.size() + vec2(16.0, 8.0);
    let from = rect.left().min(across.max - size.x).max(across.min);
    let plate = Rect::from_min_size(pos2(from, rect.bottom() + 4.0), size);
    painter.rect_filled(plate, 4.0, p.ink);
    painter.galley(plate.min + vec2(8.0, 4.0), words, p.surface);
}

impl Graph<'_> {
    /// The flags as buttons: a press on one opens the field of its time, or where the cursor is out
    /// of sight brings it into the middle.
    pub(super) fn press_flags(
        &mut self,
        ui: &Ui,
        id: egui::Id,
        frame: &Frame,
        view: &View,
        memory: &mut Memory,
    ) {
        if self.overview.is_none() {
            return;
        }
        let Some(cursors) = &self.cursors else { return };
        let ticks = cursors.ticks();
        let clock = (frame.facts.timebase, frame.facts.step);
        let flags = cursors.flags(ui, view, frame.layout, clock, self.palette);
        for flag in flags.into_iter().flatten() {
            let which = flag.which;
            let Some(tick) = ticks[which] else { continue };
            let time = format_interval(tick, clock.0, clock.1);
            let r = ui.interact(flag.rect, id.with(("flag", which)), Sense::click());
            let name = ["A", "B"][which];
            r.widget_info(|| {
                let said = tr!("Cursor {name}, {time}", name, time);
                WidgetInfo::labeled(egui::Role::Button, true, said)
            });
            if !r.clicked() {
                continue;
            }
            if flag.x.is_none() {
                let time = ui.input(|i| i.time);
                self.reveal(tick, view, frame.extent, memory, time);
            } else {
                memory.typing = Some(Typing {
                    which,
                    text: time.clone(),
                    shown: time,
                    wrong: None,
                    fresh: true,
                });
            }
            ui.ctx().request_repaint();
        }
    }

    /// The field a time is typed in, over the flag of its cursor: Enter puts the cursor there, or
    /// says at the flag why it can't, and Escape leaves it as it was. Whether the cursor has moved.
    pub(super) fn type_time(
        &mut self,
        ui: &mut Ui,
        id: egui::Id,
        frame: &Frame,
        view: &View,
        memory: &mut Memory,
    ) -> bool {
        let Some((mut typing, cursors)) = memory.typing.take().zip(self.cursors.as_deref()) else {
            return false;
        };
        // egui takes the focus from a field that a click didn't find there, so it opens a frame later.
        if typing.fresh && ui.input(|i| i.pointer.any_click()) {
            memory.typing = Some(typing);
            return false;
        }
        let clock = (frame.facts.timebase, frame.facts.step);
        let flags = cursors.flags(ui, view, frame.layout, clock, self.palette);
        let which = typing.which;
        let Some(flag) = flags.into_iter().flatten().find(|f| f.which == which) else {
            return false;
        };
        let field = self.time_field(ui, id, frame.layout, flag.rect, &mut typing);
        if std::mem::take(&mut typing.fresh) || field.has_focus() {
            memory.typing = Some(typing);
            return false;
        }
        let mut moved = false;
        if KEYS.pressed(ui.ctx(), keys::TIME, Key::Enter) && typing.text != typing.shown {
            let extent = frame.extent.cloned().unwrap_or(0..frame.facts.length);
            match typed_tick(&typing.text, &typing.shown, clock, &extent) {
                Ok(tick) => {
                    if let Some(cursors) = &mut self.cursors {
                        cursors.put_at(which, tick);
                        cursors.bring_into_view(tick);
                        moved = true;
                    }
                }
                Err(why) => {
                    typing.wrong = Some(why);
                    field.request_focus();
                    memory.typing = Some(typing);
                    ui.ctx().request_repaint();
                    return false;
                }
            }
        }
        // The keys go back to the plot, unless a press elsewhere took the focus.
        let keyed = [Key::Enter, Key::Escape];
        if keyed
            .into_iter()
            .any(|key| KEYS.take(ui.ctx(), keys::TIME, key))
        {
            frame.response.request_focus();
        }
        ui.ctx().request_repaint();
        moved
    }

    /// `typing`'s field over the flag at `flag`, and under it why its text isn't a time.
    fn time_field(
        &self,
        ui: &mut Ui,
        id: egui::Id,
        layout: &Layout,
        flag: Rect,
        typing: &mut Typing,
    ) -> Response {
        let p = self.palette;
        let name = ["A", "B"][typing.which];
        let width = |text: &str| draw::text_width(ui.painter(), p, text, &p.figures);
        let left = FLAG_PAD + width(&format!("{name} "));
        let text = left + width(&typing.text) + 2.0 * FLAG_PAD;
        let wide = text.max(FIELD).max(flag.width());
        let across = layout.plot.x_range();
        let from = flag.left().min(across.max - wide).max(across.min);
        let rect = Rect::from_min_size(pos2(from, flag.top()), vec2(wide, flag.height()));
        let painter = ui.painter();
        let edge = Stroke::new(1.5, p.ink);
        painter.rect(rect, 2.0, p.surface, edge, StrokeKind::Inside);
        let at = pos2(rect.left() + FLAG_PAD, rect.center().y);
        painter.text(at, Align2::LEFT_CENTER, name, p.figures.clone(), p.ink);
        if let Some(why) = &typing.wrong {
            says_wrong(painter, p, (rect, across), why);
        }
        let place = Rect::from_min_max(pos2(rect.left() + left, rect.top()), rect.max);
        let font = FontSelection::FontId(p.figures.clone());
        let edit = TextEdit::singleline(&mut typing.text)
            .id(id.with(("time", typing.which)))
            .font(font)
            .text_color(p.ink)
            .frame(Around::NONE)
            .margin(Margin::ZERO)
            .align(Align2::LEFT_CENTER);
        let field = put_over(ui, place, edit);
        if typing.fresh {
            field.request_focus();
            select_all(ui, field.id, &typing.text);
            ui.ctx().request_repaint();
        }
        if field.changed() {
            typing.wrong = None;
        }
        let wrong = typing.wrong.clone();
        ui.ctx().accesskit_node_builder(field.id, |node| {
            node.set_label(tr!("Time of cursor {name}", name));
            if let Some(why) = wrong {
                node.set_invalid(Invalid::True);
                node.set_description(why);
            }
        });
        field
    }
}

/// `widget` at `at`, over what is drawn there. `Ui::put` would have what the page lays out next stand
/// under it.
pub(super) fn put_over(ui: &mut Ui, at: Rect, widget: impl Widget) -> Response {
    let fills = egui::Layout::centered_and_justified(egui::Direction::TopDown);
    let build = UiBuilder::new().max_rect(at).layout(fills);
    ui.new_child(build).add(widget)
}

/// Selects all of `text` in the field `id`, so typing takes its place.
pub(crate) fn select_all(ui: &Ui, id: egui::Id, text: &str) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let all = CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()));
    state.cursor.set_char_range(Some(all));
    TextEdit::store_state(ui.ctx(), id, state);
}
