//! An article as it lies in the app's page: its name line, the rows under their axis, and under them the
//! card of what is selected.

use egui::{
    CornerRadius, Frame, Label, Margin, Rect, Response, RichText, Role, ScrollArea, Sense, Shape,
    Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_words::{tr, tr_n};

use super::stands::{Going, Stands};
use super::{Article, elsewhere};
use crate::Palette;
use crate::graph::{CursorTools, Goes, Graph, Shown, Wheel};
use crate::icons::{self, Mark};
use crate::shelf::alone::{Asked, Drawn};

/// The corners of the line round it.
const ROUND: u8 = 10;
/// Under the last row, clear of the corners, where no card is.
const UNDER: f32 = 6.0;
/// The most that the card takes of a height given, and the least that is left to the rows.
const CARD: f32 = 0.46;
const LEAST: f32 = 60.0;
/// Up to how wide it has its button on a line of its own, and how far that is from the name else.
const NARROW: f32 = 640.0;
const GAP: f32 = 12.0;
/// From how wide the column of names is the count of errors has its word.
const WORDED: f32 = 200.0;

impl Article {
    /// Shows it in `ui`, as wide as that has room. The wheel scrolls the app's own page until the plot
    /// has been pressed; with Ctrl, or a pinch, it zooms at once.
    pub fn show(&mut self, ui: &mut Ui) -> Response {
        let palette = self.face(ui);
        self.shown = Some(ui.ctx().cumulative_pass_nr());
        let decode = self.decoded.as_ref().map(|(decode, _)| decode);
        self.notes.read(&self.viewer, decode);
        self.lets_go(ui);
        self.arrive(ui.ctx());
        let id = ("tickwave article", self.viewer.id());
        let shown = ui.push_id(id, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.laid(ui, &palette);
        });
        self.show_menu(ui.ctx());
        shown.response
    }

    fn laid(&mut self, ui: &mut Ui, p: &Palette) {
        let from = ui.cursor().min;
        let ground = ui.painter().add(Shape::Noop);
        self.head(ui, p);
        let over = ui.cursor().top();
        let most = self.height.map_or(f32::INFINITY, |h| (h * CARD).floor());
        let response = match self.height {
            None => self.graph(ui, p),
            Some(height) => {
                let card = match self.carded() {
                    true => self.card.tall().min(most),
                    false => UNDER,
                };
                let room = (height - (over - from.y) - card).max(LEAST);
                // The app's page may have less left than that on the screen, and scrolls.
                let rows = ScrollArea::vertical().id_salt("rows").max_height(room);
                let mut rows = rows.min_scrolled_height(room).auto_shrink([false; 2]);
                if let Some(to) = self.rows_to() {
                    rows = rows.vertical_scroll_offset(to);
                }
                let rows = rows.show(ui, |ui| {
                    let response = self.graph(ui, p);
                    self.stay(ui);
                    response
                });
                self.rows_in_sight(ui, &rows);
                rows.inner
            }
        };
        let Some(shown) = Graph::shown(&response) else {
            return;
        };
        self.errors(ui, p, &shown);
        self.took(ui, &shown);
        let across = from.x..=from.x + ui.available_width();
        let rows = Rect::from_x_y_ranges(across, over..=ui.cursor().top());
        let carded = self.carded();
        let mut menu = None;
        match carded {
            true => {
                let drawn = Drawn {
                    palette: p,
                    viewer: &self.viewer,
                    shown: &shown,
                    notes: self.notes.rows(),
                    figures: &self.notes.figures,
                    over: rows,
                    most,
                };
                let decoded = self.decoded.as_mut().map(|(d, state)| (&*d, state));
                let asked = self.card.show(ui, &drawn, decoded, &self.stands.card());
                menu = asked.menu;
                self.does(asked);
            }
            false => ui.add_space(UNDER),
        }
        self.stay(ui);
        self.ask_menu(ui.ctx(), &shown, menu);
        let all = Rect::from_min_max(from, pos2(rows.right(), ui.cursor().top()));
        self.view_in_sight(ui, &shown, all, over);
        let under = if carded { 0 } else { ROUND };
        let round = CornerRadius {
            sw: under,
            se: under,
            ..ROUND.into()
        };
        let rows = all.with_max_y(if carded { rows.bottom() } else { all.bottom() });
        let shape = Shape::rect_filled(rows, round, p.surface);
        ui.painter().set(ground, shape);
        let hair = Stroke::new(1.0, p.hair);
        (ui.painter()).rect_stroke(all, ROUND, hair, StrokeKind::Inside);
    }

    fn stay(&mut self, ui: &Ui) {
        if let Some((_, state)) = &mut self.decoded {
            state.reading.stay(ui);
        }
    }

    /// The line with its name and what it is of, and at its right the way to open it elsewhere: under
    /// them where it is as narrow as a phone.
    fn head(&mut self, ui: &mut Ui, p: &Palette) {
        let opens = self.elsewhere.opens(ui.ctx());
        let button = opens.then(|| elsewhere::size(ui, p));
        let narrow = ui.available_width() <= NARROW;
        let frame = Frame::new().inner_margin(Margin::symmetric(14, 10));
        frame.show(ui, |ui| {
            let across = ui.available_rect_before_wrap().x_range();
            ui.set_width(across.span());
            let beside = button.filter(|_| !narrow);
            let room = beside.map_or(0.0, |button| button.x + GAP);
            let words = ui.scope(|ui| {
                ui.set_max_width(across.span() - room);
                self.words(ui, p);
            });
            let Some(size) = button else {
                return;
            };
            let left = across.max - size.x;
            let words = words.response.rect;
            let from = match narrow {
                true => pos2(left, words.bottom() + 6.0),
                false => pos2(left, (words.center().y - size.y / 2.0).max(words.top())),
            };
            let at = Rect::from_min_size(from, size);
            ui.scope_builder(UiBuilder::new().max_rect(at), |ui| self.open_button(ui, p));
        });
    }

    fn words(&self, ui: &mut Ui, p: &Palette) {
        let [name, file] = &self.name;
        ui.spacing_mut().item_spacing.y = 2.0;
        let name = RichText::new(name).font(p.title.clone()).color(p.ink);
        let name = ui.add(Label::new(name).truncate());
        name.on_hover_text(file);
        let facts = RichText::new(self.facts()).font(p.labels.clone());
        ui.add(Label::new(facts.color(p.ink_2)).wrap());
        if let Some(why) = &self.elsewhere.failed {
            let why = RichText::new(tr!("tickwave didn't start: {why}", why));
            let why = why.font(p.labels.clone()).color(p.attention_ink);
            ui.add(Label::new(why).wrap());
        }
    }

    fn graph(&mut self, ui: &mut Ui, p: &Palette) -> Response {
        let rows = &mut self.rows;
        let mut graph = Graph::traces(&self.viewer, &mut self.state, p, &mut rows.traces)
            .lanes(&rows.lanes)
            .order(&rows.order)
            .cursors(&mut self.cursors)
            .cursor_tools(CursorTools::default())
            .cursor_clicks(false)
            .wheel(Wheel::ZoomsAfterPress)
            .value_gestures(false)
            .window_statistics(false)
            .follow_zoomed(false)
            .for_reading(self.trail.leads());
        if let Some(span) = self.framing.take() {
            graph = graph.frame(span);
        }
        match &mut self.decoded {
            Some((decode, state)) => ui.add(graph.decoded(decode, state)),
            None => ui.add(graph.names_column(true)),
        }
    }

    /// How many errors the decoders found, beside the window's buttons: a press goes to the first.
    fn errors(&mut self, ui: &mut Ui, p: &Palette, shown: &Shown) {
        let Some((decode, state)) = &self.decoded else {
            return;
        };
        let (count, Some(corner)) = (state.errors.all.len(), &shown.corner) else {
            return;
        };
        if count == 0 {
            return;
        }
        let says = match shown.plot.start - shown.picture.left() >= WORDED {
            true => tr_n!(count, "{n} error", "{n} errors", n = count),
            false => count.to_string(),
        };
        let painter = ui.painter().clone();
        let says = painter.layout_job(p.counted(&says, p.fault_ink));
        let wide = icons::ROOM + 4.0 + says.size().x + 12.0;
        let lane = corner.lane;
        let at = Rect::from_center_size(
            pos2(lane.right() - 6.0 - wide / 2.0, lane.center().y),
            vec2(wide, 24.0),
        );
        let id = ui.make_persistent_id("tickwave errors");
        let r = ui.interact(at, id, Sense::click());
        r.widget_info(|| {
            let says = tr_n!(
                count,
                "{n} error: go to the first",
                "{n} errors: go to the first",
                n = count
            );
            WidgetInfo::labeled(Role::Button, true, says)
        });
        if r.hovered() {
            painter.rect_filled(at, 6.0, p.wash);
        }
        crate::cells::ring(ui, p, &r);
        let mark = pos2(at.left() + 6.0 + icons::ROOM / 2.0, at.center().y);
        icons::draw(&painter, Mark::Error, mark, p.fault_ink);
        let text = pos2(
            mark.x + icons::ROOM / 2.0 + 4.0,
            at.center().y - says.size().y / 2.0,
        );
        painter.galley(text, says, p.fault_ink);
        if r.clicked() {
            self.going = decode.first_error().map(Going::there);
            ui.ctx().request_repaint();
        }
        r.on_hover_text(tr!("Go to the first"));
    }

    /// Takes in what the reader did on the graph in this frame.
    fn took(&mut self, ui: &Ui, shown: &Shown) {
        if let Some((decode, state)) = &mut self.decoded
            && state.take_picked()
        {
            (self.stands, self.going, self.state.note) = (Stands::Item, None, None);
            decode.bring_row(state, false);
        }
        if let Some(note) = &shown.clicked_note {
            self.going = Some(Going::to(note.id.clone()));
            ui.ctx().request_repaint();
        }
        // The first window of a recording that isn't read yet is no place.
        if shown.grid.is_some() {
            let now = ui.input(|i| i.time) * 1e3;
            self.trail.shows(shown.target.clone(), now);
        }
        let window = match shown.goes {
            Some(Goes::Back) => self.trail.back(),
            Some(Goes::Forward) => self.trail.forward(),
            None => None,
        };
        if let Some(window) = window {
            self.state.go(window);
            ui.ctx().request_repaint();
        }
    }

    /// Does what was asked on the card.
    fn does(&mut self, asked: Asked) {
        if asked.shut {
            self.unselect();
        }
        if let Some(id) = asked.note.and_then(|n| self.notes.id(n)) {
            self.going = Some(Going::words(id.to_owned()));
        }
        if let Some(window) = asked.window {
            self.state.go(window);
        }
        self.framing = asked.frame.or(self.framing.take());
        self.notes.on_item = asked.reads;
    }
}
