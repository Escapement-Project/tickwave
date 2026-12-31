//! The form a note is written in, in the place of a card: at its left what it is, the stretch it
//! lies over and the ways out, and beside that its words, its channels, its kind and, behind More,
//! the rest of what a note says. What it holds is a `NoteForm`'s.

use egui::accesskit::{Live, Role as Node};
use egui::{
    Align2, Color32, FontId, Id, Key, Label, Rect, Response, RichText, Role as Is, Sense, Stroke,
    StrokeKind, TextEdit, TextWrapMode, Ui, UiBuilder, WidgetInfo, WidgetText, pos2, vec2,
};
use escapement_tickwave_view::readouts::format_interval;
use escapement_tickwave_words::{Marked, of, tr, tr_in, tr_mark};

use super::sheet::{APART, Parts, Sheet, UNDER};
use super::{Beam, How, View};
use crate::draw::{Pen, swatch};
use crate::graph::Shown;
use crate::keys::{self, KEYS, Press};
use crate::layout::Name;
use crate::modal;
use crate::pick::{self, Choice, Pick};
use crate::shelf::icons::{self, Mark};
use crate::shelf::writing::{FormAsk, NoteForm, Spot, Writing};
use crate::shelf::{Did, Scene, takes_focus};

mod figures;
mod role;

/// The most its fields are wide, the most what is behind More is, and how much of a card's width
/// that has at least beside them, the gap included.
const FIELDS: f32 = 760.0;
const REST: f32 = 460.0;
const BESIDE: f32 = 334.0;
const GAP: f32 = 34.0;
/// How tall the field of the words is, that of those there are more of, and the smaller ones.
const WORDS: f32 = 38.0;
const TEXT: f32 = 58.0;
const SMALL: f32 = 26.0;
const KIND: f32 = 160.0;
/// How tall a chip is, and the room at its sides.
const CHIP: f32 = 24.0;
const PAD: f32 = 9.0;
/// The least a measure's chip and the room beside it are, for its figure.
const FIGURE: f32 = 178.0;
const BLANK: &str = "\u{2013}";

const HERE: Marked = tr_mark!("What happens here");
const MORE: Marked = tr_mark!("More, if it needs more");
const ENDS: Marked = tr_mark!("Its ends are A and B: drag them, or type a time in their flags");
/// In place of its time while it has no place.
const NOWHERE: Marked = tr_mark!("click where it happens");
const HELD: Marked = tr_mark!("Its id, what it names, who drives a wire, a figure it measures");
const CITED: Marked = tr_mark!("What a page cites it by: no spaces or /");

/// The form of the note being written.
pub(in crate::shelf) struct FormOn<'s> {
    pub scene: &'s Scene<'s>,
    pub shown: &'s Shown,
    pub how: How,
    /// What its fields' ids are made from, wherever it is laid out.
    pub id: Id,
}

impl FormOn<'_> {
    /// Draws it in `at`. How tall what it holds is, and what joins it to the plot.
    pub fn show(
        &self,
        ui: &mut Ui,
        at: Rect,
        writing: &mut Writing<'_>,
        (view, did): (&mut View, &mut Did),
    ) -> (f32, Option<Beam>) {
        view.of = None;
        let sheet = &Sheet::new(ui, self.scene, self.shown, (self.how, at.width()));
        let heading = heading(writing.form);
        let mut one = One {
            sheet,
            form: writing.form,
            follows: writing.id,
            figures: writing.figures,
            id: self.id.with("the note being written"),
        };
        sheet.show(ui, (at, heading), &mut one, view, did)
    }
}

fn heading(form: &NoteForm) -> &'static str {
    match form.fresh() {
        true => tr!("A new note"),
        false => tr!("The note"),
    }
}

struct One<'s, 'f> {
    sheet: &'s Sheet<'s>,
    form: &'f mut NoteForm,
    follows: &'f str,
    figures: &'f [Option<String>],
    id: Id,
}

/// A chip's words, whether it looks pressed, and whether it can be.
struct Chip<'c> {
    says: &'c str,
    /// What follows its words in figures.
    figure: &'c str,
    pen: Option<Pen>,
    /// Before its words, in place of a pen.
    mark: Option<Mark>,
    on: bool,
    can: bool,
    /// It is one of several that can all be on.
    ticks: bool,
}

impl<'c> Chip<'c> {
    fn new(says: &'c str, on: bool) -> Self {
        Self {
            says,
            figure: "",
            pen: None,
            mark: None,
            on,
            can: true,
            ticks: false,
        }
    }
}

impl Parts for One<'_, '_> {
    fn who(&mut self, ui: &mut Ui, room: Rect, did: &mut Did) {
        let s = self.sheet;
        s.row(ui, room, &mut |ui| self.heading(ui));
        s.row(ui, room, &mut |ui| self.ends(ui));
        s.row(ui, room, &mut |ui| self.acts(ui, did));
        let Some(wrong) = self.form.wrong() else {
            return;
        };
        let wrong = s.text(wrong, &s.inks.p.labels, s.inks.p.fault_ink);
        s.row(ui, room, &mut |ui| {
            let said = ui.add(Label::new(wrong.clone()).wrap());
            ui.ctx().accesskit_node_builder(said.id, |n| {
                n.set_role(Node::Alert);
                n.set_live(Live::Assertive);
            });
        });
    }

    fn what(
        &mut self,
        ui: &mut Ui,
        (room, _): (Rect, f32),
        _: &mut View,
        did: &mut Did,
    ) -> (f32, Option<Beam>) {
        let beside = room.width() >= FIELDS - GAP - 12.0;
        let wide = match beside {
            true => (room.width() - BESIDE).min(FIELDS),
            false => room.width(),
        };
        let from = room.top();
        let fields = Rect::from_min_size(room.min, vec2(wide, f32::INFINITY));
        let can = !self.form.busy();
        let part = |ui: &mut Ui, at: Rect, add: &mut dyn FnMut(&mut Ui)| {
            let build = UiBuilder::new().max_rect(at);
            let laid = ui.scope_builder(build, |ui| {
                ui.add_enabled_ui(can, |ui| {
                    ui.set_max_width(at.width());
                    ui.spacing_mut().item_spacing.y = 0.0;
                    add(ui);
                });
            });
            laid.response.rect.bottom()
        };
        let mut foot = part(ui, fields, &mut |ui| self.fields(ui, did));
        let cells = fields.with_max_y(foot);
        if self.form.more {
            let at = match beside {
                true => fields.translate(vec2(wide + GAP, 0.0)),
                false => fields.with_min_y(foot + APART),
            };
            let rest = (room.right() - at.left()).min(REST);
            let at = at.with_max_x(at.left() + rest);
            foot = foot.max(part(ui, at, &mut |ui| self.rest(ui, did)));
        }
        let beam = self.form.ends().map(|(start, end)| {
            let item = start..end.unwrap_or(start);
            Beam {
                read: item.clone(),
                item,
                cells: Some(cells),
                lit: None,
            }
        });
        (foot - from + APART, beam)
    }
}

impl One<'_, '_> {
    fn heading(&self, ui: &mut Ui) {
        let p = self.sheet.inks.p;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            let font = p.labels.clone();
            let tall = ui.fonts_mut(|f| f.row_height(&font)).max(icons::ROOM);
            let (_, at) = ui.allocate_space(vec2(icons::ROOM, tall));
            let mark = match self.form.fresh() {
                true => Mark::Note,
                false => Mark::Pencil,
            };
            icons::draw(ui.painter(), mark, at.center(), p.ink_2);
            let says = self.sheet.text(heading(self.form), &font, p.ink).strong();
            let said = ui.label(says);
            said.widget_info(|| WidgetInfo::labeled(Is::Heading, true, heading(self.form)));
        });
    }

    /// The stretch it lies over, which the host's cursors have, or how to give it one.
    fn ends(&self, ui: &mut Ui) {
        let (p, scene) = (self.sheet.inks.p, self.sheet.scene);
        let line = ui.fonts_mut(|f| f.row_height(&p.figures));
        let time = |t| format_interval(t, scene.timebase, scene.facts.step);
        let between = |start, end| {
            tr!(
                "{first} to {second}",
                first = time(start),
                second = time(end)
            )
        };
        // A place that comes, and a point that becomes a stretch, move nothing under it.
        let longest = self
            .sheet
            .text(between(scene.length, scene.length), &p.figures, p.ink);
        let nowhere = self.sheet.text(of(NOWHERE), &p.labels, p.ink);
        let nowhere = nowhere.line_height(Some(line));
        let tall = [(longest, &p.figures), (nowhere.clone(), &p.labels)].map(|(says, font)| {
            let (wrap, wide) = (Some(TextWrapMode::Wrap), ui.available_width());
            let says = WidgetText::from(says).into_galley(ui, wrap, wide, font.clone());
            says.size().y
        });
        ui.set_min_height(tall[0].max(tall[1]));
        let says = match self.form.ends() {
            Some((start, Some(end))) => between(start, end),
            Some((start, None)) => time(start),
            None => {
                ui.add(Label::new(nowhere).wrap());
                return;
            }
        };
        let says = self.sheet.text(says, &p.figures, p.ink);
        ui.add(Label::new(says).wrap()).on_hover_text(of(ENDS));
    }

    /// Putting it among the others, and letting it go: under each other where the part is narrow.
    fn acts(&mut self, ui: &mut Ui, did: &mut Did) {
        let can = !self.form.busy();
        let words = match self.form.fresh() {
            true => tr!("Add the note"),
            false => tr!("Change the note"),
        };
        ui.horizontal_wrapped(|ui| {
            ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
            ui.spacing_mut().item_spacing.y = UNDER;
            let placed = self.form.ends().is_some();
            if modal::primary(ui, self.sheet.inks.p, can && placed, words).clicked() {
                self.done(did);
            }
            let cancel = ui.add_enabled(can, egui::Button::new(tr!("Cancel")));
            if cancel.on_hover_text("Escape").clicked() {
                did.form = Some(FormAsk::Drop);
            }
        });
    }

    fn done(&mut self, did: &mut Did) {
        if self.form.done() {
            did.form = Some(FormAsk::Put);
        }
    }

    /// Whether Enter in the field `r` of one line, or in any with Ctrl, is the form's.
    fn entered(ui: &Ui, r: &Response) -> bool {
        r.lost_focus() && KEYS.pressed(ui.ctx(), keys::FORM, Key::Enter)
    }

    /// Where `field` had the focus last is where the reader goes on.
    fn held(&mut self, field: &Response) {
        if field.has_focus() {
            self.form.field = Some(field.id);
        }
    }

    /// Its words, more of them, and the row of its channels, its kind and More.
    fn fields(&mut self, ui: &mut Ui, did: &mut Did) {
        let (ids, wide) = (
            ["label", "text", "kind"].map(|f| self.id.with(f)),
            ui.available_width(),
        );
        if self.form.focus && takes_focus(ui) {
            self.form.focus = false;
            let to = match self.form.spot.take() {
                Some(Spot::Figure(at)) => figures::field(at, self.id),
                Some(Spot::Role) => role::field(self.id),
                None => self.form.field.unwrap_or(ids[0]),
            };
            ui.memory_mut(|m| m.request_focus(to));
        }
        let text = self.sheet.inks.p.labels.clone();
        let label = FontId::new(text.size + 2.0, text.family.clone());
        let named = self.form.named().map(|n| (n.label.clone(), n.text.clone()));
        let (its, more) = named.unwrap_or_default();
        let or = |its: String, says: &str| match its.is_empty() {
            true => says.to_owned(),
            false => its,
        };
        let edit = TextEdit::singleline(&mut self.form.label)
            .id(ids[0])
            .hint_text(RichText::new(or(its, of(HERE))).font(label.clone()))
            .font(label)
            .align(Align2::LEFT_CENTER);
        let words = ui.add_sized(vec2(wide, WORDS), edit);
        icons::named(&words, of(HERE));
        ui.add_space(8.0);
        // Before the field reads it as a line's end.
        let put = ui.memory(|m| m.has_focus(ids[1]))
            && KEYS.take(ui.ctx(), keys::FORM, Press::Command(Key::Enter));
        let edit = TextEdit::multiline(&mut self.form.text)
            .id(ids[1])
            .hint_text(RichText::new(or(more, of(MORE))).font(text.clone()))
            .font(text)
            .desired_rows(2);
        let longer = ui.add_sized(vec2(wide, TEXT), edit);
        icons::named(&longer, of(MORE));
        ui.add_space(8.0);
        for field in [&words, &longer] {
            self.held(field);
            if field.changed() {
                self.form.wrote();
            }
        }
        let kind = self.on(ui, ids[2]);
        if put || kind || Self::entered(ui, &words) {
            self.done(did);
        }
    }

    /// Its channels, its kind, whose Enter it says the reader pressed, and More.
    fn on(&mut self, ui: &mut Ui, id: Id) -> bool {
        let (scene, p) = (self.sheet.scene, self.sheet.inks.p);
        let line = ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            let on = self.sheet.text(
                tr_in!("before the channels of a note", "on"),
                &p.labels,
                p.ink_2,
            );
            ui.label(on);
            // Those of what it names are its own.
            let can = self.form.named().is_none();
            let every = Chip {
                can,
                ticks: true,
                ..Chip::new(tr!("all"), self.form.on().next().is_none())
            };
            if self
                .chip(ui, every)
                .on_hover_text(tr!("Every channel"))
                .clicked()
            {
                self.form.press_channel(None);
            }
            for (c, channel) in scene.facts.channels.iter().enumerate() {
                let name = scene.named(c);
                let chip = Chip {
                    can,
                    ticks: true,
                    ..Chip::new(name.shown, self.form.is_on(c))
                };
                let mut r = self.chip(ui, chip);
                icons::named(&r, name.whole);
                if name.shown != channel.name {
                    r = r.on_hover_text(&channel.name);
                }
                if r.clicked() {
                    self.form.press_channel(Some(c));
                }
            }
            let put = self.kind(ui, id);
            self.more(ui);
            put
        });
        line.inner
    }

    /// Its kind, with those in use to choose from. Whether Enter in it is the form's.
    fn kind(&mut self, ui: &mut Ui, id: Id) -> bool {
        let (scene, p) = (self.sheet.scene, self.sheet.inks.p);
        let hint = (self.form.named()).map(|n| n.kind.clone());
        let hint = hint.filter(|k| !k.is_empty());
        let mut text = std::mem::take(&mut self.form.kind);
        let edit = TextEdit::singleline(&mut text)
            .id(id)
            .hint_text(hint.unwrap_or_else(|| tr!("kind, such as fault").into()))
            .align(Align2::LEFT_CENTER);
        let field = ui.add_sized(vec2(KIND, SMALL), edit);
        icons::named(&field, tr!("Kind"));
        let mut kinds: Vec<&str> = Vec::new();
        if field.has_focus() || field.lost_focus() || egui::Popup::is_any_open(ui.ctx()) {
            kinds = (scene.notes.rows.iter())
                .filter_map(|note| note.kind.as_deref())
                .collect();
            kinds.sort_unstable();
            kinds.dedup();
        }
        let took = pick::offers(p, &field, &mut text, &kinds);
        self.form.kind = text;
        self.held(&field);
        if took || field.changed() {
            self.form.wrote();
        }
        !took && Self::entered(ui, &field)
    }

    /// Shows the rest of what a note says, or no longer.
    fn more(&mut self, ui: &mut Ui) {
        let p = self.sheet.inks.p;
        let galley = (ui.painter()).layout_no_wrap(tr!("More").into(), p.labels.clone(), p.ink);
        let size = vec2(4.0 + icons::ROOM + 3.0 + galley.size().x + 8.0, SMALL);
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        if r.hovered() {
            ui.painter().rect_filled(rect, 4.0, p.wash);
        }
        let mark = match self.form.more {
            true => Mark::Down,
            false => Mark::After,
        };
        let at = pos2(rect.left() + 4.0 + icons::ROOM / 2.0, rect.center().y);
        icons::draw(ui.painter(), mark, at, p.ink_2);
        let left = rect.right() - 8.0 - galley.size().x;
        let at = pos2(left, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, p.ink);
        let on = self.form.more;
        r.widget_info(|| WidgetInfo::selected(Is::Button, ui.is_enabled(), on, tr!("More")));
        self.held(&r);
        self.sheet.inks.focused(ui, &r);
        if r.clicked() {
            self.form.more = !on;
        }
        r.on_hover_text(of(HELD));
    }

    /// The fields behind More, each under what it is.
    fn rest(&mut self, ui: &mut Ui, did: &mut Did) {
        let p = self.sheet.inks.p;
        let says = |ui: &mut Ui, says: &str| {
            let says = self.sheet.text(says, &p.labels, p.ink_2);
            let said = ui.add(Label::new(says).wrap());
            ui.add_space(4.0);
            said
        };
        let caption = says(ui, tr!("id, for a link to it"));
        let edit = TextEdit::singleline(&mut self.form.id)
            .id(self.id.with("id"))
            .font(p.figures.clone())
            .hint_text(RichText::new(self.follows).font(p.figures.clone()))
            .align(Align2::LEFT_CENTER);
        let field = ui.add_sized(vec2(ui.available_width(), 30.0), edit);
        let field = field.labelled_by(caption.id).on_hover_text(of(CITED));
        self.held(&field);
        if field.changed() {
            self.form.wrote();
        }
        if Self::entered(ui, &field) {
            self.done(did);
        }
        ui.add_space(APART);
        if let Some(named) = self.form.nameable().cloned() {
            says(ui, tr!("what it names"));
            let on = self.form.named().is_some();
            let tip = if named.measures {
                tr!(
                    "{names}\nIt then takes the span, the channels and the figure of what it names, and any field left empty",
                    names = named.names
                )
            } else {
                tr!(
                    "{names}\nIt then takes the span, the channels of what it names, and any field left empty",
                    names = named.names
                )
            };
            if (self
                .chip(ui, Chip::new(&named.names, on))
                .on_hover_text(tip))
            .clicked()
            {
                self.form.press_name();
                did.form = self.form.named().map(|_| FormAsk::Ends);
            }
            ui.add_space(APART);
        }
        self.drives(ui, did);
        if self.form.measured() {
            says(ui, tr!("a figure it measures"));
            self.measures(ui);
            ui.add_space(APART);
        }
        says(ui, tr!("figures of its own"));
        self.stated(ui, did);
    }

    /// `why` the field of this id isn't as it can be, under it.
    fn says_wrong(&self, ui: &mut Ui, why: &str, of: Id) {
        let p = self.sheet.inks.p;
        // Clear of the ring round the field.
        ui.add_space(5.0);
        let said = ui.add(Label::new(self.sheet.text(why, &p.labels, p.fault_ink)).wrap());
        (ui.ctx()).accesskit_node_builder(of, |n| n.push_described_by(said.id.accesskit_id()));
    }

    /// Who drives its wires, of the roles the recording has.
    fn drives(&mut self, ui: &mut Ui, did: &mut Did) {
        let (scene, inks) = (self.sheet.scene, &self.sheet.inks);
        let mut roles: Vec<(&str, &str)> = (scene.facts.roles.iter())
            .map(|r| {
                (
                    &*r.name,
                    if r.label.is_empty() {
                        &*r.name
                    } else {
                        &*r.label
                    },
                )
            })
            .collect();
        let own = self.form.was().and_then(|was| was.paint.clone());
        if let Some(own) = own
            .as_deref()
            .filter(|own| !roles.iter().any(|r| r.0 == *own))
        {
            roles.push((own, own));
        }
        if roles.is_empty() && self.form.adding.is_none() {
            return;
        }
        let on = (0..scene.facts.channels.len()).filter(|&c| self.form.is_on(c));
        let on: Vec<Name<'_>> = on.map(|c| scene.named(c)).collect();
        let says = |name: fn(&Name<'_>) -> String| match on.is_empty() {
            true => tr!("who drives the wires").to_owned(),
            false => tr!(
                "who drives {wires}",
                wires = on.iter().map(name).collect::<Vec<_>>().join(", ")
            ),
        };
        let whole = says(|name| name.whole.to_owned());
        let says = says(|name| name.shown.to_owned());
        let short = says != whole;
        let label = Label::new(self.sheet.text(says, &inks.p.labels, inks.p.ink_2));
        let label = ui.add(label.wrap());
        if short {
            label.widget_info(|| WidgetInfo::labeled(Is::Label, true, &whole));
            label.on_hover_text(whole);
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            for (role, says) in roles {
                let chip = Chip {
                    pen: inks.pen(role),
                    ..Chip::new(says, self.form.paint() == Some(role))
                };
                if self.chip(ui, chip).clicked() {
                    self.form.press_paint(role);
                }
            }
            self.adds_role(ui);
        });
        self.added(ui, did);
        ui.add_space(APART);
    }

    /// Of which wire, and each measure with its figure over the note as its ends stand.
    fn measures(&mut self, ui: &mut Ui) {
        let (scene, p) = (self.sheet.scene, self.sheet.inks.p);
        let wires: Vec<String> = self.form.wires().map(str::to_owned).collect();
        let place = |name: &String| scene.facts.channels.iter().position(|c| c.name == *name);
        let choice = |name| place(name).map_or(Choice::new(name), |c| scene.choice(c));
        let choices: Vec<Choice<'_>> = wires.iter().map(choice).collect();
        let names: Vec<String> = choices.iter().map(|c| c.label.to_owned()).collect();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            let wide = pick::width(ui, &names);
            let id = self.id.with("wire");
            let now = wires.iter().position(|w| w == self.form.wire());
            let shown = now.map_or(self.form.wire(), |k| choices[k].label);
            let choose = Pick::new(id, shown, tr!("Of which wire"), &choices).width(wide);
            let choose = choose.current(now);
            let (button, taken) = pick::pick(ui, p, &choose);
            button.on_hover_text(tr!("Of which wire"));
            if let Some(k) = taken {
                self.form.choose_wire(wires[k].clone());
            }
            let measures: Vec<String> = self.form.measures().map(str::to_owned).collect();
            let end = self.form.ends().and_then(|(_, end)| end);
            for (k, what) in measures.iter().enumerate() {
                let figure = match (self.figures.get(k), end) {
                    (Some(Some(figure)), Some(_)) => figure,
                    (None, Some(_)) => "",
                    _ => BLANK,
                };
                let on = self.form.measure() == Some(what);
                let chip = Chip {
                    figure,
                    can: on || figure != BLANK,
                    ..Chip::new(of(what.as_str()), on)
                };
                let from = ui.cursor().left();
                let r = self.chip(ui, chip);
                if r.clicked() {
                    self.form.press_measure(what);
                }
                // What a longer figure takes is beside it already.
                let room = FIGURE - (r.rect.right() - from.min(r.rect.left()));
                if room > 0.0 && ui.available_width() >= room {
                    ui.add_space(room);
                }
            }
        });
    }

    /// A chip, as wide as what it says.
    fn chip(&mut self, ui: &mut Ui, chip: Chip<'_>) -> Response {
        const LINE: f32 = 22.0;
        let inks = &self.sheet.inks;
        let p = inks.p;
        let can = chip.can && ui.is_enabled();
        let ground = ui.visuals().panel_fill;
        let fade = |ink: Color32| if can { ink } else { ink.gamma_multiply(0.5) };
        let ink = fade(if chip.on { ground } else { p.ink });
        let lay = |t: &str, font: &FontId| ui.painter().layout_no_wrap(t.into(), font.clone(), ink);
        let (says, figure) = (lay(chip.says, &p.labels), lay(chip.figure, &p.figures));
        let line = match (&chip.pen, chip.mark) {
            (Some(_), _) => LINE + 5.0,
            (None, Some(_)) => icons::ROOM + 3.0,
            (None, None) => 0.0,
        };
        let after = if chip.figure.is_empty() { 0.0 } else { 5.0 };
        let wide = line + says.size().x + after + figure.size().x;
        let size = vec2(wide.min(ui.available_width() - 2.0 * PAD) + 2.0 * PAD, CHIP);
        let sense = if can { Sense::click() } else { Sense::hover() };
        let (rect, r) = ui.allocate_exact_size(size, sense);
        let painter = ui
            .painter()
            .with_clip_rect(rect.expand(1.0).intersect(ui.clip_rect()));
        if chip.on {
            painter.rect_filled(rect, CHIP / 2.0, fade(p.ink));
        } else {
            if can && r.hovered() {
                painter.rect_filled(rect, CHIP / 2.0, p.wash);
            }
            let hair = Stroke::new(1.0, p.hair);
            painter.rect_stroke(rect, CHIP / 2.0, hair, StrokeKind::Inside);
        }
        let mut x = rect.left() + PAD;
        if let Some(pen) = &chip.pen {
            // A role's line is read on the card's ground.
            if chip.on {
                let at = Rect::from_center_size(
                    pos2(x + LINE / 2.0, rect.center().y),
                    vec2(LINE + 6.0, 14.0),
                );
                painter.rect_filled(at, 3.0, ground);
            }
            swatch(&painter, pos2(x, rect.center().y), LINE, pen);
        } else if let Some(mark) = chip.mark {
            let at = pos2(x + icons::ROOM / 2.0, rect.center().y);
            icons::draw(&painter, mark, at, ink);
        }
        x += line;
        for galley in [says, figure] {
            let at = pos2(x, rect.center().y - galley.size().y / 2.0);
            x += galley.size().x + after;
            painter.galley(at, galley, ink);
        }
        let kind = if chip.ticks { Is::CheckBox } else { Is::Button };
        let name = match chip.figure {
            "" => chip.says.to_owned(),
            figure => format!("{} {figure}", chip.says),
        };
        r.widget_info(|| WidgetInfo::selected(kind, can, chip.on, &name));
        self.held(&r);
        inks.focused(ui, &r);
        r
    }
}
