//! The decoded item selected, in full, at the shelf's right: its fullest label, its time and
//! duration, its status and its citation; then its unspanned fields flat, its spanned fields as
//! sections that open to their span and bits, the values it could not know as one sentence for each
//! reason, its links, and among them the items in the analyses stacked on its own that read it.
//! Pointing at a part, the heading, a link or a reader lights its span on the tracks.

use egui::{
    Button, CollapsingHeader, Frame, Grid, Label, Margin, Rect, RichText, ScrollArea, Sense,
    Stroke, Ui, vec2,
};
use escapement_tickwave_decode::{CutBy, Field, Id, Item};
use escapement_tickwave_present::selected::{self, Selected, span_of};
use escapement_tickwave_present::{self as present};

use super::act::Act;
use super::{Did, Export, SHUTS, SIDE, Scene, within};
use crate::controls::{back_to, back_words, end, joined, menu_item, signed, signed_width};
use crate::modal::button_height;

/// The room over and under its controls.
const PAD: f32 = 4.0;
/// The least height of a line of it.
const LINE: f32 = 18.0;

/// What the shelf says where a change of the decoders, or of the moves the recording is read with,
/// leaves no item where the one selected was.
const GONE: &str = "The change leaves no such item here.";
const NOT_HERE: &str = "The item selected is not decoded here.";

/// Draws it in `at`, its previous and next over it beside what shuts it, with the way back to the
/// list where it has the place of that; how tall all of it is.
pub(super) fn show(ui: &mut Ui, at: Rect, back: bool, scene: &Scene<'_>, did: &mut Did) -> f32 {
    let ui = &mut within(ui, at, "item");
    let p = scene.p;
    let row = Rect::from_min_size(at.min, vec2(at.width(), button_height(ui) + 2.0 * PAD));
    let Some(kept) = scene.chosen.shown() else {
        let says = if scene.chosen.gone { GONE } else { NOT_HERE };
        ui.add_space(PAD + 4.0);
        ui.horizontal(|ui| {
            ui.add_space(SIDE);
            ui.label(RichText::new(says).color(p.ink_2));
        });
        return row.height();
    };
    let one = One {
        scene,
        sel: &kept.sel,
        item: &kept.item,
        a: kept.at.0,
    };
    // Fixed over what it steps through, so stepping keeps the pointer on the control.
    let room = row.with_max_x(row.right() - SHUTS + SIDE);
    let mut acts = within(ui, room.shrink2(vec2(SIDE, PAD)), "acts");
    one.acts(&mut acts, back, did);
    ui.painter()
        .hline(at.x_range(), row.bottom() - 0.5, Stroke::new(1.0, p.hair));
    let body = at.with_min_y(row.bottom());
    let out = ScrollArea::vertical()
        .auto_shrink(false)
        .id_salt("selected")
        .show(&mut within(ui, body, "body"), |ui| {
            let room = Frame::new().inner_margin(Margin::symmetric(SIDE as i8, 6));
            room.show(ui, |ui| {
                // Its lines are read, not pressed, and closer together than controls.
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.spacing_mut().interact_size.y = LINE;
                ui.spacing_mut().button_padding.y = 1.0;
                ui.set_width(ui.available_width());
                one.show(ui, did);
            });
        });
    row.height() + out.content_size.y
}

/// The item shown, of analysis `a`.
struct One<'s> {
    scene: &'s Scene<'s>,
    sel: &'s Selected,
    item: &'s Item,
    a: usize,
}

impl One<'_> {
    fn text(&self, t: impl Into<String>) -> RichText {
        let p = self.scene.p;
        RichText::new(t).font(p.labels.clone()).color(p.ink)
    }

    fn quiet(&self, t: impl Into<String>) -> RichText {
        self.text(t).color(self.scene.p.ink_2)
    }

    fn figures(&self, t: impl Into<String>) -> RichText {
        let p = self.scene.p;
        RichText::new(t).font(p.figures.clone()).color(p.ink)
    }

    /// What the shelf says in words, in the host's own font.
    fn words(&self, t: impl Into<String>) -> RichText {
        RichText::new(t).color(self.scene.p.ink_2)
    }

    /// Previous and next, joined, and the ⋯ menu.
    fn acts(&self, ui: &mut Ui, back: bool, did: &mut Did) {
        let kind = &self.sel.kind;
        let beyond = self.scene.beyond;
        let full = [format!("◂ previous {kind}"), format!("next {kind} ▸")];
        let gap = ui.spacing().item_spacing.x;
        let mut wide = full.iter().map(|w| signed_width(ui, w)).sum::<f32>();
        wide += gap + signed_width(ui, "⋯");
        if back {
            wide += signed_width(ui, &back_words("list")) + gap;
        }
        let short = wide > ui.available_width();
        let ways = [
            (self.sel.previous, "◂ previous", "P"),
            (self.sel.next, "next ▸", "N"),
        ];
        ui.horizontal(|ui| {
            if back && back_to(ui, "list").clicked() {
                did.acts.push(Act::Back);
            }
            joined(ui, |ui| {
                for (k, (near, words, key)) in ways.into_iter().enumerate() {
                    let words = if short { words } else { &full[k] };
                    let button = Button::new(signed(ui, words)).corner_radius(end(ui, k == 0));
                    let button = ui.add_enabled(near.is_some() || beyond[k], button);
                    super::icons::named(&button, &full[k]);
                    if button.on_hover_text(key).clicked() {
                        did.acts.push(Act::Step(k == 1));
                    }
                }
            });
            let more = ui.menu_button(signed(ui, "⋯"), |ui| self.menu(ui, did));
            super::icons::named(&more.response, "More for the selected item");
        });
    }

    fn menu(&self, ui: &mut Ui, did: &mut Did) {
        if menu_item(ui, true, Button::new("Copy the citation")) {
            ui.ctx().copy_text(self.sel.citation.clone());
        }
        if menu_item(ui, true, Button::new("Copy as text")) {
            ui.ctx().copy_text(self.sel.as_text());
        }
        if self.scene.exports && menu_item(ui, true, Button::new("Save item as text…")) {
            let id = self.scene.analyses.get(self.a).map_or("", |a| a.id);
            let filename = format!("{id}-item.txt");
            let text = self.sel.as_text();
            did.acts.push(Act::Export(Export { filename, text }));
        }
        if menu_item(ui, true, Button::new("Zoom to it")) {
            did.acts.push(Act::Frame);
        }
    }

    fn show(&self, ui: &mut Ui, did: &mut Did) {
        let (p, sel) = (self.scene.p, self.sel);
        let mut heading = p.labels.clone();
        heading.size *= 1.15;
        let heading = self.text(sel.heading.clone()).font(heading).strong();
        let head = ui.add(Label::new(heading).sense(Sense::hover()));
        if head.hovered() {
            did.lit = Some(span_of(self.item));
        }
        // The status on a line of its own, so an open item closing moves nothing after it.
        ui.label(self.figures(sel.when.clone()).color(p.ink_2));
        ui.label(self.text(sel.status.clone()));
        if let Some(cut) = self.item.cut {
            // As wide as the widest it says, so a change of it moves nothing.
            let widest = present::cut_label(CutBy::RecordingEnd).to_owned();
            let widest = (ui.painter()).layout_no_wrap(widest, p.labels.clone(), p.ink);
            let width = widest.size().x.min(ui.available_width());
            let says = Label::new(self.text(present::cut_label(cut))).wrap();
            ui.add_sized([width, 0.], says);
        }
        // Why the track marks it, in the ink it marks it with.
        if let Some(why) = &sel.marked {
            ui.label(self.text(why.clone()).color(p.attention_ink));
        }
        ui.add(Label::new(self.quiet(sel.citation.clone())).wrap());
        ui.add_space(4.0);
        self.flat(ui);
        let spanned = self.item.fields.iter().filter(|f| f.span.is_some());
        for (f, part) in spanned.zip(&sel.parts) {
            let section = CollapsingHeader::new(self.figures(part.title.clone()))
                .id_salt(("part", self.item.id, f.field.0))
                .show(ui, |ui| self.part(ui, f, part));
            if section.header_response.hovered() {
                did.lit = part.span;
            }
        }
        for sentence in &sel.unknowns {
            ui.label(self.words(sentence.clone()));
        }
        if !sel.links.is_empty() || !sel.readers.is_empty() {
            ui.add_space(6.0);
            let grid = Grid::new(("links", self.item.id)).num_columns(2);
            grid.show(ui, |ui| self.links(ui, did));
        }
        if let Some(more) = &sel.more_readers {
            ui.label(self.words(more.clone()));
        }
        // Last, so it moves nothing when it goes.
        if sel.reading {
            ui.add_space(6.0);
            let says = "Still reading the decode: its neighbours and readers may be missing.";
            ui.label(self.words(says));
        }
    }

    /// What it links to, then each item that reads it, by its title, which names how.
    fn links(&self, ui: &mut Ui, did: &mut Did) {
        let held = |(b, id): (usize, Id)| {
            let items = self.scene.analyses.get(b)?.store.items();
            items.get(&id).map(span_of)
        };
        for l in &self.sel.links {
            ui.label(self.quiet(l.role.clone()));
            // The item by name where the decode holds it, its citation on hover.
            let named = match &l.name {
                Some(name) => self.text(name.clone()),
                None => self.figures(l.citation.clone()),
            };
            let sense = l.target.map_or(Sense::hover(), |_| Sense::click());
            let link = ui.add(Label::new(named).sense(sense).wrap());
            let link = link.on_hover_text(l.citation.clone());
            if link.hovered() {
                did.lit = l.target.and_then(held).or(did.lit);
            }
            if let Some((b, id)) = l.target.filter(|_| link.clicked()) {
                did.acts.push(Act::Link(b, id));
            }
            ui.end_row();
        }
        for r in &self.sel.readers {
            let fields = r.fields.iter().map(|(n, v)| format!("{n}: {v}"));
            let fields: Vec<String> = fields.collect();
            ui.label("");
            let link = Label::new(self.text(r.title.clone())).sense(Sense::click());
            let link = ui.add(link.wrap()).on_hover_text(fields.join("\n"));
            if link.hovered() {
                did.lit = Some(r.span);
            }
            if link.clicked() {
                did.acts.push(Act::Link(r.analysis, r.id));
            }
            ui.end_row();
        }
    }

    /// Fields without a span and with a value, as name and value.
    fn flat(&self, ui: &mut Ui) {
        let grid = Grid::new(("fields", self.item.id)).num_columns(2);
        grid.show(ui, |ui| {
            for (name, value) in &self.sel.fields {
                ui.label(self.quiet(name.clone()));
                // A grid's cells don't wrap of themselves.
                ui.add(Label::new(self.figures(value.clone())).wrap());
                ui.end_row();
            }
        });
    }

    /// A spanned field's section: its span, who drives it, and its sequence's elements where it has
    /// one of its name.
    fn part(&self, ui: &mut Ui, f: &Field, part: &selected::Part) {
        if let Some(when) = &part.when {
            ui.label(self.figures(when.clone()));
        }
        if let Some(role) = &part.driver {
            ui.label(self.quiet(format!("driven by {role}")));
        }
        let Some(an) = self.scene.analyses.get(self.a) else {
            return;
        };
        let tb = self.scene.timebase;
        let (elements, more) = selected::part_elements(an.schema, &an.map, tb, self.item, f);
        if elements.is_empty() && more == 0 {
            return;
        }
        let grid = Grid::new(("elements", self.item.id, f.field.0)).num_columns(3);
        grid.show(ui, |ui| {
            for (n, value, at) in elements {
                ui.label(self.quiet(n.to_string()));
                ui.label(self.figures(value));
                ui.label(self.quiet(at));
                ui.end_row();
            }
        });
        if more > 0 {
            ui.label(self.quiet(format!("and {more} more")));
        }
    }
}
