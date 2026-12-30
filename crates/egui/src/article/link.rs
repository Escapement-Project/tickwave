//! A phrase of the app's text that links into an article's recording, and the figure it drops beside
//! itself, as the page's `<tickwave-ref>` has both.

use std::ops::Deref;
use std::sync::Arc;

use egui::text_selection::LabelSelectionState;
use egui::{
    Area, Context, CursorIcon, Event, EventFilter, Galley, Id, Key, Label, Modifiers, Order, Pos2,
    Rect, Response, Role, Sense, Shadow, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
    WidgetText, pos2, vec2,
};

use super::Article;
use super::reads::Says;
use super::stands::Going;
use crate::Palette;

/// How long, in seconds, a mouse that leaves the words or their figure has to reach the other.
const GRACE: f64 = 0.3;
/// The widest the figure's card is, how far from the words, and the least from the window's edges.
const WIDE: f32 = 440.0;
const OFF: f32 = 6.0;
const EDGE: f32 = 8.0;
/// The room round the figure in it, its line and its corners.
const ROOM: Vec2 = vec2(7.0, 9.0);
const UNDER: f32 = 5.0;
const ROUND: f32 = 10.0;
/// How thick the line under the words is, and how far under their baseline, by their size.
const LINE: f32 = 1.5;
const DROP: f32 = 0.22;

/// A link or a figure as it lies in the app's page, and whether the app has something to do for it.
#[derive(Clone, Debug)]
pub struct Linked {
    pub response: Response,
    /// It was pressed and the view is nowhere on the app's page: the article goes there once `show`
    /// draws it, which is for the app to see to.
    pub away: bool,
}

impl Deref for Linked {
    type Target = Response;

    fn deref(&self) -> &Response {
        &self.response
    }
}

/// The one link that has its figure out, and one whose figure the reader put away.
#[derive(Default)]
pub(super) struct Links {
    open: Option<Open>,
    /// Until the mouse leaves its words.
    shut: Option<Id>,
}

struct Open {
    link: Id,
    by: By,
    /// Since when the mouse has been on neither the words nor the figure.
    left: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
enum By {
    Mouse,
    /// The focus, which holds it until it goes on.
    Focus,
    Finger,
}

impl Article {
    /// `words` in the app's own text, underlined, that link to the note or the decoded item that
    /// `citation` names. Pointed at, or focused by Tab, they drop a figure of it beside them, which
    /// Escape puts away. A press goes to it in the view, as `go_to` does, and scrolls the page to that.
    pub fn link(
        &mut self,
        ui: &mut Ui,
        words: impl Into<WidgetText>,
        citation: impl AsRef<str>,
    ) -> Linked {
        let citation = citation.as_ref();
        let p = self.face(ui);
        let label = Label::new(words).selectable(false).sense(Sense::hover());
        let (pos, galley, laid) = label.layout_in_ui(ui);
        let line = |row: &egui::epaint::text::PlacedRow| {
            row.rect_without_leading_space().translate(pos.to_vec2())
        };
        let lines: Vec<Rect> = galley.rows.iter().map(line).collect();
        // One stop for Tab, over however many lines.
        let id = laid.id.with("tickwave link");
        let mut response = ui.interact(lines[0], id, Sense::click());
        for (n, line) in lines.iter().enumerate().skip(1) {
            response |= ui.interact(*line, id.with(n), Sense::CLICK);
        }
        response.widget_info(|| WidgetInfo::labeled(Role::Link, ui.is_enabled(), galley.text()));
        if ui.is_rect_visible(response.rect) {
            self.described(ui.ctx(), id, citation);
            self.links.leads(ui, &response);
            let on = self.links.has(id) || response.hovered();
            underline(ui, &p, (pos, &galley, &lines), on, response.has_focus());
            let ink = ui.visuals().text_color();
            if ui.style().interaction.selectable_labels {
                LabelSelectionState::label_text_selection(
                    ui,
                    &response,
                    pos,
                    galley,
                    ink,
                    Stroke::NONE,
                );
            } else {
                ui.painter().galley(pos, galley, ink);
            }
        }
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        let mut went = self.links.pressed(ui, &response);
        if self.links.has(id) {
            let figure = self.beside(ui, (id, citation), &lines, &p);
            went |= figure.as_ref().is_some_and(Response::clicked);
            self.links.holds(ui, &response, figure.as_ref());
        }
        if went {
            self.links.shut(id);
        }
        self.goes(response, went, citation)
    }

    /// Goes to `citation` where what is at `response` was pressed for that.
    pub(super) fn goes(&mut self, response: Response, went: bool, citation: &str) -> Linked {
        let ctx = &response.ctx;
        if went {
            self.going = Some(Going::there(citation.to_owned()));
            ctx.request_repaint();
        }
        let pass = ctx.cumulative_pass_nr();
        let stands = self.shown.is_some_and(|shown| pass <= shown + 1);
        Linked {
            away: went && !stands,
            response,
        }
    }

    /// Has a screen reader say what the figure of `citation` has in words, of the link `id` to it.
    fn described(&mut self, ctx: &Context, id: Id, citation: &str) {
        let decode = self.decoded.as_ref().map(|(decode, _)| decode);
        let says = self.reads.cite(ctx, (&self.viewer, decode), citation, None);
        ctx.accesskit_node_builder(id, |node| {
            let note = match &says {
                Says::Is(figure) | Says::Waits(Some(figure), _) => figure.note,
                Says::Waits(None, _) => return,
                Says::No(_, why) => return node.set_description(*why),
            };
            let words = [note.label.as_deref(), note.text.as_deref()].into_iter();
            let words = words.flatten().map(str::trim).filter(|w| !w.is_empty());
            node.set_description(words.collect::<Vec<_>>().join(". "));
        });
    }

    /// Draws the figure of the link `id` to `citation` beside its `lines`, once it is known what it
    /// has.
    fn beside(
        &mut self,
        ui: &Ui,
        (id, citation): (Id, &str),
        lines: &[Rect],
        p: &Arc<Palette>,
    ) -> Option<Response> {
        let screen = ui.ctx().content_rect();
        let width = WIDE.min(screen.width() - 2.0 * EDGE);
        let of = (id.with("figure"), citation);
        let sized = self.figured(ui, of, width - 2.0 * ROOM.x, p)?;
        let size = vec2(width, ROOM.y + sized.size.y + UNDER);
        let area = Area::new(of.0)
            .order(Order::Foreground)
            .fixed_pos(place(lines, size, screen))
            .fade_in(false);
        let shown = area.show(ui.ctx(), |ui| {
            let (at, figure) = ui.allocate_exact_size(size, Sense::CLICK);
            let shadow = Shadow {
                offset: [0, 2],
                blur: 10,
                spread: 0,
                color: egui::Color32::from_black_alpha(36),
            };
            let painter = ui.painter();
            painter.add(shadow.as_shape(at, ROUND));
            let hair = Stroke::new(1.0, p.hair);
            let ground = ui.visuals().panel_fill;
            painter.rect(at, ROUND, ground, hair, StrokeKind::Inside);
            self.draw_figure(ui, of, at.min + ROOM, (&sized, p));
            figure.on_hover_cursor(CursorIcon::PointingHand)
        });
        Some(shown.inner)
    }
}

impl Links {
    fn has(&self, id: Id) -> bool {
        self.open.as_ref().is_some_and(|open| open.link == id)
    }

    fn open(&mut self, link: Id, by: By) {
        let left = None;
        self.open = Some(Open { link, by, left });
    }

    /// Puts the figure of the link `id` away, until its words are pointed at anew.
    fn shut(&mut self, id: Id) {
        (self.open, self.shut) = (None, Some(id));
    }

    /// Has the figure out of the link that `words` are, where the reader came to them, and away at
    /// Escape.
    fn leads(&mut self, ui: &Ui, words: &Response) {
        let id = words.id;
        if !words.hovered() && self.shut == Some(id) {
            self.shut = None;
        }
        // Words that a page scrolled under a mouse that rests aren't pointed at.
        let (moved, finger) = ui.input(|i| {
            let moved = |e: &Event| matches!(e, Event::PointerMoved(_));
            (i.events.iter().any(moved), finger(i))
        });
        if words.gained_focus() {
            self.open(id, By::Focus);
        } else if words.hovered() && moved && !finger && !self.has(id) && self.shut != Some(id) {
            self.open(id, By::Mouse);
        }
        // Escape puts the figure away, and only then takes the focus.
        let escape = EventFilter {
            escape: self.has(id),
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, escape));
        if self.has(id) && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.shut(id);
        }
    }

    /// Whether `words` were pressed to go there: a finger, which can't point, has the figure out
    /// first and then away, and goes there by a press on that.
    fn pressed(&mut self, ui: &Ui, words: &Response) -> bool {
        if !words.clicked() {
            return false;
        }
        if !ui.input(finger) {
            return true;
        }
        match self.has(words.id) {
            true => self.shut(words.id),
            false => self.open(words.id, By::Finger),
        }
        ui.ctx().request_repaint();
        false
    }

    /// Puts the figure away where nothing holds it any more: neither the mouse on it or its `words`,
    /// nor the focus or a finger that had it out.
    fn holds(&mut self, ui: &Ui, words: &Response, figure: Option<&Response>) {
        let Some(open) = &mut self.open else {
            return;
        };
        // Nothing is `hovered` in the frame of a press.
        let on = words.contains_pointer() || figure.is_some_and(Response::contains_pointer);
        let (now, pressed) = ui.input(|i| (i.time, i.pointer.any_pressed()));
        let holds = match open.by {
            By::Focus => words.has_focus(),
            By::Finger => on || !pressed || words.clicked(),
            By::Mouse if on => {
                open.left = None;
                true
            }
            By::Mouse => {
                let left = GRACE - (now - *open.left.get_or_insert(now));
                let wait = std::time::Duration::from_secs_f64(left.max(0.0));
                ui.ctx().request_repaint_after(wait);
                left > 0.0
            }
        };
        if !holds {
            self.open = None;
            ui.ctx().request_repaint();
        }
    }
}

/// Whether a finger did what this pass has of the pointer.
fn finger(i: &egui::InputState) -> bool {
    i.any_touches() || i.events.iter().any(|e| matches!(e, Event::Touch { .. }))
}

/// Where the card of a figure lies: under the last of `lines`, from its left, or over the first where
/// more of it stands on the `screen` there.
fn place(lines: &[Rect], size: Vec2, screen: Rect) -> Pos2 {
    let (first, last) = (lines[0], lines[lines.len() - 1]);
    let room = screen.shrink(EDGE);
    let (under, over) = (last.bottom() + OFF, first.top() - OFF - size.y);
    let spills = under + size.y - room.bottom();
    let (x, y) = match spills <= 0.0 || spills <= room.top() - over {
        true => (last.left(), under),
        false => (first.left(), over),
    };
    pos2(x.min(room.right() - size.x).max(room.left()), y)
}

/// The line under the words of `galley` at `pos`, dotted until they are `on`, and the ring round each of
/// their `lines` that has the keyboard's `focus`.
fn underline(
    ui: &Ui,
    p: &Palette,
    (pos, galley, lines): (Pos2, &Galley, &[Rect]),
    on: bool,
    focus: bool,
) {
    let painter = ui.painter();
    let size = galley.job.sections.first();
    let size = size.map_or(0.0, |section| section.format.font_id.size);
    for (row, line) in galley.rows.iter().zip(lines) {
        let Some(glyph) = row.glyphs.first() else {
            continue;
        };
        let y = pos.y + row.pos.y + glyph.pos.y + size * DROP + LINE / 2.0;
        let ends = [pos2(line.left(), y), pos2(line.right(), y)];
        if on {
            painter.line_segment(ends, Stroke::new(LINE, p.ink));
        } else {
            painter.extend(Shape::dotted_line(&ends, p.ink_2, 2.0 * LINE, LINE / 2.0));
        }
        if focus {
            let ring = Stroke::new(2.0, p.ink);
            painter.rect_stroke(line.expand(3.0), 2.0, ring, StrokeKind::Outside);
        }
    }
}
