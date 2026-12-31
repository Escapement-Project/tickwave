//! The card at the shelf's right, of the item selected or of the note chosen (`note`), laid out as
//! `sheet` has it. At its left stands what it is, when, its place among its like with the way to
//! the next, and what can be done with it; beside that what an item holds as cells (`cells`),
//! joined to the stretch of the plot they were read from (`beam`), its figures, the notes on it,
//! what it links to, and what else happened while it lasted (`moment`). With less room, or with
//! another card beside it, all of that stands in one column.
//!
//! What it says of an item is read of the decode in `decode::about`, and none of it is made up
//! here.

mod beam;
mod cells;
mod form;
mod moment;
mod note;
mod pair;
mod sheet;

use std::ops::Range;

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Button, FontId, Id, Label, Rect, RichText, Role as Is, Sense, Ui, UiBuilder, WidgetInfo, pos2,
    vec2,
};
use escapement_tickwave_decode::{Id as ItemId, grouped};
use escapement_tickwave_present as present;
use escapement_tickwave_present::selected::span_of;
use escapement_tickwave_words::{Marked, of, tr, tr_mark, tr_n};

pub(super) use beam::Beam;
pub(super) use form::FormOn;
pub(super) use note::NoteOn;
pub(super) use pair::PairOn;

use super::act::Act;
use super::icons::{self, Mark};
use super::rows::Key as RowKey;
use super::{Did, EDGE, Scene, Writes, within};
use crate::decode::Told;
use crate::decode::{Expected, Fault, KeptItem};
use crate::graph::Shown;
use sheet::{APART, BEAM, Inks, LEFT, Parts, Sheet, link, underlined};

/// How large a heading is set, by the figures.
const HEADING: f32 = 1.25;
/// What a press on when it starts does.
const ZOOM: Marked = tr_mark!("Zoom to it");
/// The room between the heading and what stands beside it.
const CLEAR: f32 = 8.0;
/// As many notes on an item are named, and then how many more there are.
const NOTES: usize = 3;

/// What the shelf says where a change of the decoders, or of the moves the recording is read with,
/// leaves no item where the one selected was.
const GONE: Marked = tr_mark!("The change leaves no such item here.");
const NOT_HERE: Marked = tr_mark!("The item selected is not decoded here.");
const READING: Marked = tr_mark!("Reading the notes\u{2026}");

/// How a card was last drawn.
#[derive(Default)]
pub(super) struct View {
    /// The item it is of, as it was drawn last.
    pub of: Option<(usize, ItemId)>,
    cells: cells::View,
    pub moment: moment::View,
    /// The heading last told to a reader that doesn't see it.
    told: String,
}

/// How a card stands in the shelf.
#[derive(Clone, Copy)]
pub(super) struct How {
    /// It is the one kept beside the next, which stands still.
    pub kept: bool,
    /// It stands alone, read and not worked on: no way to the next one, and nothing to do with it.
    pub alone: bool,
    /// What shuts the shelf's right side stands in its corner.
    pub shuts: bool,
    /// It has the place of a list, which it says the way back to.
    pub back: bool,
    /// The item is the one kept, and whether one can be.
    pub pinned: bool,
    pub pins: bool,
    /// The host has cursors to put on its ends.
    pub measures: bool,
    /// Its place in the open list, and of how many; and whether that is what it says of it, rather
    /// than its place in its row.
    pub listed: Option<(usize, usize)>,
    pub counted: bool,
    /// It had a place there until the reader expected it.
    pub left: bool,
    /// The arrows to the one before and the next.
    pub steps: [Id; 2],
    /// What on it takes the focus.
    pub focus: Option<Focus>,
}

/// What on a card takes the focus once it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Focus {
    Heading,
    /// What does away with a note.
    Bin,
}

/// What the card of a selected `item` that isn't there says, or of a note that isn't there yet; how
/// tall that is.
pub(super) fn empty(ui: &mut Ui, at: Rect, scene: &Scene<'_>, item: bool) -> f32 {
    let says = match item {
        true if scene.chosen.gone => of(GONE),
        true => of(NOT_HERE),
        false => of(READING),
    };
    let ui = &mut within(ui, at, "item");
    ui.add_space(BEAM - EDGE + 4.0);
    ui.horizontal(|ui| {
        ui.add_space(LEFT);
        ui.label(RichText::new(says).color(scene.p.ink_2));
    });
    60.0
}

/// The card of the item `kept`.
pub(super) struct Card<'s> {
    pub scene: &'s Scene<'s>,
    pub shown: &'s Shown,
    pub kept: &'s KeptItem,
    pub how: How,
}

impl Card<'_> {
    /// Draws it in `at`. How tall what it holds is, and what joins it to the plot.
    pub fn show(
        &self,
        ui: &mut Ui,
        at: Rect,
        view: &mut View,
        did: &mut Did,
    ) -> (f32, Option<Beam>) {
        view.of = Some(self.kept.at);
        let mut heading = self.kept.sel.heading.clone();
        if self.kept.about.expects() {
            heading += ", expected";
        }
        let mut one = One {
            sheet: &Sheet::new(ui, self.scene, self.shown, (self.how, at.width())),
            kept: self.kept,
        };
        one.sheet.show(ui, (at, &heading), &mut one, view, did)
    }
}

/// The button that writes a note about what the card is of, which says `tip`, or why it can't now.
fn note_on(ui: &mut Ui, may: Result<(), &str>, tip: &str, what: Writes, did: &mut Did) {
    let note = ui.add_enabled(may.is_ok(), Button::new(tr!("Note")));
    if note.clicked() {
        did.acts.push(Act::Write(what));
    }
    match may {
        Ok(()) => note.on_hover_text(tip),
        Err(why) => note.on_disabled_hover_text(why),
    };
}

/// An item's card as a frame draws it.
struct One<'s> {
    sheet: &'s Sheet<'s>,
    kept: &'s KeptItem,
}

impl Parts for One<'_> {
    /// What it is part of stands under what can be done with it.
    fn who(&mut self, ui: &mut Ui, room: Rect, did: &mut Did) {
        let s = self.sheet;
        s.row(ui, room, &mut |ui| self.heading(ui, did));
        s.row(ui, room, &mut |ui| self.when(ui, did));
        if !s.how.kept && !s.how.alone {
            s.row(ui, room, &mut |ui| self.steps(ui));
        }
        if !s.how.alone {
            s.row(ui, room, &mut |ui| self.acts(ui, did));
        }
        if self.kept.about.parent.is_some() {
            s.row(ui, room, &mut |ui| self.parent(ui, did));
        }
    }

    fn what(
        &mut self,
        ui: &mut Ui,
        (room, foot): (Rect, f32),
        view: &mut View,
        did: &mut Did,
    ) -> (f32, Option<Beam>) {
        let (kept, about) = (self.kept, &self.kept.about);
        let from = room.top();
        let wide = room.width();
        let mut lit = None;
        let mut cells = None;
        let mut opened = 0.0;
        // A cell that says only what the heading does gives way to the figures.
        if !(about.says_itself(&kept.sel.kind) && !about.figures.is_empty()) {
            let at = pos2(room.left(), ui.cursor().top());
            let of = cells::Cells {
                inks: self.inks(),
                held: cells::Held::of(about),
                of: RowKey::Item(kept.at.0, kept.at.1),
            };
            let drawn = of.show(ui, (at, wide), &mut view.cells, did);
            let rect = Rect::from_min_size(at, vec2(wide, drawn.tall));
            ui.advance_cursor_after_rect(rect);
            ui.add_space(APART);
            lit = (drawn.lit).and_then(|k| drawn.edges.into_iter().find(|e| e.cell == k));
            cells = Some(rect);
            opened = drawn.opened;
        }
        let part = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| self.sheet.part(ui, room, add);
        if !about.figures.is_empty() {
            part(ui, &mut |ui| self.sheet.figures(ui, &about.figures));
        }
        let notes = self.notes();
        if !notes.is_empty() {
            part(ui, &mut |ui| self.notes_on(ui, &notes, did));
        }
        if self.says().next().is_some() {
            let say = |ui: &mut Ui, words| _ = ui.add(Label::new(words).wrap());
            part(ui, &mut |ui| self.says().for_each(|words| say(ui, words)));
        }
        let sel = &kept.sel;
        if !sel.links.is_empty() || !sel.readers.is_empty() {
            part(ui, &mut |ui| self.links(ui, did));
        }
        // The shelf doesn't grow for what a cell opens to: the press that shuts it again would be
        // elsewhere.
        let needs = ui.cursor().top() - from - opened;
        let zoom = || self.zoom();
        let of = (about.moment.as_ref(), &zoom as &dyn Fn() -> Act);
        let needs = needs + self.sheet.moment(ui, (room, foot), of, view, did);
        let beam = Beam {
            item: about.at.clone(),
            read: about.read_from(),
            cells,
            lit,
        };
        (needs, Some(beam))
    }

    fn still(&self, ui: &mut Ui, room: Rect) {
        if self.kept.sel.reading {
            let at = room.with_min_y(ui.cursor().top());
            let says = tr!("Still reading the decode: its neighbours and readers may be missing.");
            let says = self
                .sheet
                .text(says, &self.inks().p.labels, self.inks().p.ink_2);
            ui.scope_builder(UiBuilder::new().max_rect(at), |ui| {
                ui.set_max_width(room.width());
                ui.add(Label::new(says).wrap());
            });
        }
    }
}

impl One<'_> {
    fn scene(&self) -> &Scene<'_> {
        self.sheet.scene
    }

    fn inks(&self) -> &Inks<'_> {
        &self.sheet.inks
    }

    /// Its mark and its heading, whole under the pointer. Its menu is its box's on the plot.
    fn heading(&self, ui: &mut Ui, did: &mut Did) {
        let (s, p, scene, kept) = (self.sheet, self.inks().p, self.scene(), self.kept);
        let mark = match kept.about.wrong() {
            true => (Mark::Error, p.fault_ink),
            false => (scene.marks[kept.at.0], p.ink_2),
        };
        let font = FontId::new(p.figures.size * HEADING, p.figures.family.clone());
        let (r, words) = s.heading(ui, mark, &font, did);
        let expects = kept
            .about
            .expects()
            .then(|| self.expected(ui, (words, &font), r.id, did));
        let short = expects.map_or(words.width(), |pill| pill.left() - CLEAR - words.left());
        let menu = s.headed(ui, (&r, &kept.sel.heading), (words, short), &font);
        if r.hovered() {
            did.lit = Some(span_of(&kept.item));
        }
        if let Some(at) = menu {
            let i = &kept.item;
            let told = Told {
                says: kept.sel.heading.clone(),
                start: i.start,
                end: i.recorded_end(),
                faults: kept.about.faults.clone(),
            };
            let key = RowKey::Item(kept.at.0, kept.at.1);
            did.acts.push(Act::Menu(at, key, Some(told)));
        }
        let name = scene.analyses[kept.at.0].name;
        r.on_hover_text(format!(
            "{}\n{name}\n{}",
            kept.sel.heading, kept.sel.citation
        ));
    }

    /// At the right of `words`, the heading's room, what says that the reader expects what went
    /// wrong, and takes it back where it's pressed: without its mark where only so the heading's
    /// first word has room beside it. The focus it had is `heading`'s then. Where it lies.
    fn expected(
        &self,
        ui: &mut Ui,
        (words, font): (Rect, &FontId),
        heading: Id,
        did: &mut Did,
    ) -> Rect {
        let (p, kept) = (self.inks().p, self.kept);
        let ground = ui.visuals().panel_fill;
        let galley =
            (ui.painter()).layout_no_wrap(tr!("expected").to_owned(), p.labels.clone(), ground);
        let first = kept.sel.heading.split(' ').next().unwrap_or_default();
        let first = (ui.painter()).layout_no_wrap(first.to_owned(), font.clone(), p.ink);
        let room = words.width() - first.size().x - CLEAR - galley.size().x - 8.0;
        let marked = room >= 5.0 + 13.0 + 4.0;
        let before = if marked { 5.0 + 13.0 + 4.0 } else { 8.0 };
        let size = vec2(before + galley.size().x + 8.0, 22.0);
        let at = Rect::from_min_size(words.right_top() - vec2(size.x, 1.0), size);
        let r = ui.interact(at, heading.with("expected"), Sense::click());
        let painter = ui.painter();
        painter.rect_filled(at, 11.0, p.ink);
        if marked {
            let mark = pos2(at.left() + 5.0 + 13.0 / 2.0, at.center().y);
            icons::sized(painter, (Mark::Expected, 13.0), mark, ground);
        }
        let left = pos2(at.left() + before, at.center().y - galley.size().y / 2.0);
        painter.galley(left, galley, ground);
        r.widget_info(|| WidgetInfo::selected(Is::Button, true, true, tr!("expected")));
        self.inks().focused(ui, &r);
        let of = (self.scene().r).and_then(|r| {
            let of = Fault::common(r, kept.at.0, &kept.about.faults)?;
            Some((Expected::named(r, &of)?.says().to_owned(), of))
        });
        if let Some((says, of)) = of {
            if r.clicked() {
                did.acts.push(Act::Expect(of, false));
                if r.has_focus() {
                    ui.memory_mut(|m| m.request_focus(heading));
                }
            }
            r.on_hover_text(tr!(
                "You expect these: {what}. Press to count them as errors again.",
                what = says
            ));
        }
        at
    }

    /// Zooms to the item, or goes to one that was kept.
    fn zoom(&self) -> Act {
        let kept = self.kept;
        match self.sheet.how.kept {
            true => Act::Go(RowKey::Item(kept.at.0, kept.at.1), kept.about.at.clone()),
            false => Act::Frame,
        }
    }

    /// When it starts, a press on which zooms to it, and how long it is.
    fn when(&self, ui: &mut Ui, did: &mut Did) {
        let (start, long) = &self.kept.sel.when;
        let when = (start.as_str(), long.as_deref().unwrap_or(""));
        let tip = if self.sheet.how.kept {
            tr!("Go to it")
        } else {
            of(ZOOM)
        };
        if self.sheet.when(ui, when, tip) {
            did.acts.push(self.zoom());
        }
    }

    fn steps(&self, ui: &mut Ui) {
        let (how, scene) = (&self.sheet.how, self.scene());
        let listed = how.listed.filter(|_| how.counted);
        let place = listed.map(|(k, n)| (k as u64 + 1, n as u64));
        let place = place.or(self.kept.about.nth);
        let steps = (place, scene.steps, &*scene.called);
        self.sheet.steps(ui, steps);
    }

    /// A note about it, the cursors on its ends, and keeping it beside the next one.
    fn acts(&self, ui: &mut Ui, did: &mut Did) {
        let (p, how) = (self.inks().p, &self.sheet.how);
        ui.horizontal(|ui| {
            if let Some(may) = self.scene().notes.may_write.filter(|_| !how.kept) {
                note_on(
                    ui,
                    may,
                    tr!("Write a note about it"),
                    Writes::AboutItem,
                    did,
                );
            }
            if self.kept.item.recorded_end().is_some() {
                self.sheet.measure(ui, &self.kept.about.at, did);
            }
            if how.pins || how.pinned {
                let tip = match how.pinned {
                    true => tr!("Let it go"),
                    false => tr!("Keep it beside the next one"),
                };
                if icons::pressed(ui, p, Mark::Pin, tip, how.pinned).clicked() {
                    did.acts.push(Act::Pin(!how.pinned));
                }
            }
        });
    }

    fn parent(&self, ui: &mut Ui, did: &mut Did) {
        let (p, kept) = (self.inks().p, self.kept);
        let Some((id, says)) = &kept.about.parent else {
            return;
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (_, at) = ui.allocate_space(vec2(icons::ROOM, crate::modal::button_height(ui)));
            icons::draw(ui.painter(), Mark::Up, at.center(), p.ink_2);
            let room = ui.available_width();
            let (up, _) = self.sheet.pressed_words(ui, (says, &p.figures), room);
            if up
                .on_hover_text(tr!("Part of {name}", name = says))
                .clicked()
            {
                did.acts.push(Act::Link(kept.at.0, *id));
            }
        });
    }

    /// The host's notes that lie within the item, by their places: first those that name it.
    fn notes(&self) -> Vec<usize> {
        let (at, rows) = (&self.kept.about.at, self.scene().notes.rows);
        let within = |n: &Range<i64>| n.start >= at.start && n.end <= at.end;
        let mut notes: Vec<usize> = (rows.iter().enumerate())
            .filter(|(_, note)| note.at.as_ref().is_some_and(within))
            .map(|(n, _)| n)
            .collect();
        notes.sort_by_key(|&n| rows[n].names.as_ref() != Some(&self.kept.sel.citation));
        notes
    }

    fn notes_on(&self, ui: &mut Ui, notes: &[usize], did: &mut Did) {
        let (p, all) = (self.inks().p, self.scene().notes);
        let line = |ui: &mut Ui, words: &str, reads: Option<&str>| {
            let mut under = None;
            let row = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let tall = ui.fonts_mut(|f| f.row_height(&p.labels)).ceil() + 2.0;
                let (_, at) = ui.allocate_space(vec2(icons::ROOM, tall));
                icons::draw(ui.painter(), Mark::Note, at.center(), p.ink_2);
                let room = ui.available_width();
                let (r, short) = self.sheet.pressed_words(ui, (words, &p.labels), room);
                if let Some(reads) = reads {
                    let font = p.figures.clone();
                    let says = (ui.painter()).layout_no_wrap(reads.to_owned(), font, p.ink);
                    match says.size().x <= ui.available_width() {
                        true => _ = ui.label(says),
                        false => under = Some(self.sheet.text(reads, &p.figures, p.ink)),
                    }
                }
                if short { r.on_hover_text(words) } else { r }
            });
            if let Some(reads) = under {
                ui.horizontal(|ui| {
                    ui.add_space(icons::ROOM + 5.0);
                    ui.add(Label::new(reads).wrap());
                });
            }
            row.inner
        };
        for &n in notes.iter().take(NOTES) {
            let note = &all.rows[n];
            let reads = all.figures.iter().find(|(of, _)| *of == n);
            did.reads.push(n);
            if line(ui, &note.words, reads.map(|(_, says)| &**says)).clicked() {
                let at = note.at.clone().unwrap_or_default();
                did.acts.push(Act::Go(RowKey::Note(n), at));
            }
        }
        let more = notes.len().saturating_sub(NOTES);
        if more > 0
            && line(
                ui,
                &tr_n!(more, "and {n} more", n = grouped(more as u64)),
                None,
            )
            .clicked()
        {
            did.acts.push(Act::Open(super::List::Notes));
        }
    }

    /// What isn't as it should be with it, a line each: what cut it short, why its row marks it,
    /// and what it doesn't know.
    fn says(&self) -> impl Iterator<Item = RichText> {
        let (p, kept) = (self.inks().p, self.kept);
        let (sel, quiet) = (&kept.sel, p.ink_2);
        let cut = match kept.item.cut {
            Some(cut) => Some(present::cut_label(cut).to_owned()),
            None => sel.status.clone(),
        };
        let lines = (cut.into_iter().map(move |t| (t, quiet)))
            .chain((sel.marked.clone().into_iter()).map(|t| (t, p.attention_ink)))
            .chain((sel.unknowns.iter().cloned()).map(move |t| (t, quiet)));
        lines.map(|(t, ink)| RichText::new(t).color(ink))
    }

    /// What it links to, each after how, and what reads it.
    fn links(&self, ui: &mut Ui, did: &mut Did) {
        let (p, sel) = (self.inks().p, &self.kept.sel);
        let held = |(b, id)| {
            let items = self.scene().analyses.get::<usize>(b)?.store.items();
            items.get(&id).map(span_of)
        };
        let format = |ink| TextFormat::simple(p.labels.clone(), ink);
        let room = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            for l in &sel.links {
                let says = l.name.as_ref().unwrap_or(&l.citation);
                let mut job = LayoutJob::default();
                job.append(&l.role, 0.0, format(p.ink_2));
                let Some((b, id)) = l.target else {
                    job.append(says, 5.0, format(p.ink));
                    ui.add(Label::new(job).truncate());
                    continue;
                };
                job.append(says, 5.0, underlined(&p.labels, p.ink));
                let name = format!("{} {says}", l.role);
                let (link, short) = self.sheet.pressed_job(ui, (job, room), &name);
                if link.hovered() {
                    did.lit = held((b, id)).or(did.lit);
                }
                let whole = if short {
                    format!("{says}\n")
                } else {
                    String::new()
                };
                if (link.on_hover_text(whole + &l.citation)).clicked() {
                    did.acts.push(Act::Link(b, id));
                }
            }
            for r in &sel.readers {
                let fields = r.fields.iter().map(|(n, v)| format!("{n}: {v}"));
                let fields: Vec<String> = fields.collect();
                let mut job = LayoutJob::default();
                job.append(&r.title, 0.0, underlined(&p.labels, p.ink));
                let (link, short) = self.sheet.pressed_job(ui, (job, room), &r.title);
                if link.hovered() {
                    did.lit = Some(r.span);
                }
                let whole = if short {
                    format!("{}\n", r.title)
                } else {
                    String::new()
                };
                if (link.on_hover_text(whole + &fields.join("\n"))).clicked() {
                    did.acts.push(Act::Link(r.analysis, r.id));
                }
            }
            if let Some(more) = &sel.more_readers {
                ui.label(self.sheet.text(more, &p.labels, p.ink_2));
            }
        });
    }
}
