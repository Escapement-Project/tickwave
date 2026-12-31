//! The line at the foot of a view: an entry for each list there is to open, a mark, how many and a
//! name.

use egui::{
    Align, Align2, Button, Color32, FontId, Galley, Id, Label, Layout, Rect, Response, Role,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_decode::{grouped, recipe::Recipe};
use escapement_tickwave_present::decoding::{Count, Entry, Opens, Running, SearchFor};
use escapement_tickwave_present::find::FOUND_AT_MOST;
use escapement_tickwave_words::{Marked, of, tr, tr_mark, tr_n};
use std::sync::Arc;

use super::act::Act;
use super::icons::{self, Mark};
use super::{Did, List, SIDE, ShelfState, within};
use crate::cells::cut_name;
use crate::decode::wires;
use crate::draw::hatched;
use crate::layout::Name;
use crate::modal::{button_height, button_width};
use crate::palette::Palette;
use crate::viewer::Facts;

/// How tall an entry is, and the room between two, at its sides and between its parts.
const TALL: f32 = 28.0;
const BETWEEN: f32 = 4.0;
const PAD: f32 = 10.0;
const GAP: f32 = 7.0;
/// The key that opens the find, as its entry draws it.
const KEY: f32 = 18.0;
/// How wide the bar is that says how much is read.
const BAR: f32 = 100.0;
/// How wide the wire after a decoder's name may be.
const WIRE: f32 = 132.0;
/// What the time between two wires is called, where there is room for the names and where not.
const PAIRS: [Marked; 2] = [tr_mark!("time between two wires"), tr_mark!("timing")];

/// What each of `entries` opens.
pub(super) fn ids(entries: &[Entry], r: Option<&Running>) -> Vec<List> {
    let id = |k: usize| r.map_or(String::new(), |r| r.host.name(r.lanes[k].id).to_owned());
    (entries.iter())
        .map(|e| match e.opens {
            Opens::Find => List::Find,
            Opens::Errors => List::Errors,
            Opens::Decoder(k) => List::Decoder(id(k)),
            Opens::Notes => List::Notes,
        })
        .collect()
}

/// What tells each of `entries` from the others of its name, where a decoder has any: the first wire it
/// reads, or what it reads does, by the name the rows show that under.
pub(super) fn first_wires<'n>(
    entries: &[Entry],
    held: Option<(&Running, &Recipe)>,
    (facts, names): (&'n Facts, &[(usize, &'n str)]),
) -> Vec<Option<Name<'n>>> {
    let wire = |e: &Entry| {
        let ((r, recipe), Opens::Decoder(k)) = (held?, e.opens) else {
            return None;
        };
        let decoders = (entries.iter()).filter(|o| matches!(o.opens, Opens::Decoder(_)));
        let alike = decoders.filter(|o| o.name == e.name).count();
        let first = *wires(r, recipe, facts, r.lanes[k].root).first()?;
        (alike > 1).then(|| Name::of(names, facts, first))
    };
    entries.iter().map(wire).collect()
}

/// The marks of the `count` analyses that `entries` list.
pub(super) fn marks(entries: &[Entry], count: usize) -> Vec<Mark> {
    let mut marks = vec![Mark::Decoder; count];
    for e in entries {
        if let Opens::Decoder(k) = e.opens
            && let Some(m) = marks.get_mut(k)
        {
            *m = mark(e.opens, e.text);
        }
    }
    marks
}

/// The mark of what `opens`, whose items are lines where `text`.
fn mark(opens: Opens, text: bool) -> Mark {
    match opens {
        Opens::Find => Mark::Find,
        Opens::Errors => Mark::Error,
        Opens::Decoder(_) if text => Mark::Text,
        Opens::Decoder(_) => Mark::Decoder,
        Opens::Notes => Mark::Note,
    }
}

/// How many `e` says it has. A list of lines says none, since what is counted is the bytes they are
/// of, but a 0 once there turn out to be none.
fn counted(e: &Entry) -> Option<&Count> {
    (e.count.as_ref()).filter(|c| !e.text || (c.says == "0" && !c.grows))
}

/// An entry's words as laid out: its count, in the room of the widest it may come to say, and its
/// name, in the room of the one that more of them have.
struct Laid {
    count: Option<(Arc<Galley>, f32)>,
    name: (Arc<Galley>, f32),
    /// The wire after its name, and whether that was cut or shortened.
    wire: Option<(Arc<Galley>, bool)>,
}

impl Laid {
    fn of(ui: &Ui, p: &Palette, (e, wire): (&Entry, Option<Name>), unsearched: bool) -> Self {
        let lay = |s: &str, font: &FontId| {
            (ui.painter()).layout_no_wrap(s.to_owned(), font.clone(), Color32::PLACEHOLDER)
        };
        let most = (unsearched && e.opens == Opens::Errors)
            .then(|| grouped(FOUND_AT_MOST as u64) + "+")
            .map_or(0.0, |most| lay(&most, &p.figures).size().x);
        let room = |c: &Count| lay(&c.widest, &p.figures).size().x.max(most);
        Self {
            count: match counted(e) {
                Some(c) => Some((lay(&c.says, &p.figures), room(c))),
                None if most > 0.0 => Some((lay("", &p.figures), most)),
                None => None,
            },
            name: (lay(e.named(), &p.labels), {
                let words = e.forms.iter().copied().chain([e.name.as_str()]);
                words.fold(0.0, |wide: f32, word| {
                    wide.max(lay(word, &p.labels).size().x)
                })
            }),
            wire: wire.map(|wire| {
                let ink = Color32::PLACEHOLDER;
                let (words, cut) = cut_name(ui.painter(), wire.shown, &p.small(), ink, WIRE);
                (words, cut || wire.is_short())
            }),
        }
    }

    /// Whether it says its name where there is no room for all of them: one with no count does.
    fn named(&self, names: bool) -> bool {
        names || self.count.is_none()
    }

    fn wide(&self, opens: Opens, names: bool) -> f32 {
        let count = self.count.as_ref().map_or(0.0, |(_, wide)| wide + GAP);
        let wire = self.wire.as_ref().map_or(0.0, |(w, _)| w.size().x + GAP);
        let name = if self.named(names) {
            self.name.1 + GAP + wire
        } else {
            0.0
        };
        let key = if opens == Opens::Find { KEY + GAP } else { 0.0 };
        2.0 * PAD + icons::ROOM + count + name + key
    }

    /// The room kept for wider words than those it says.
    fn slack(&self, names: bool) -> f32 {
        let count = self.count.as_ref();
        let name = self
            .named(names)
            .then(|| self.name.1 - self.name.0.size().x);
        count.map_or(0.0, |(count, wide)| wide - count.size().x) + name.unwrap_or(0.0)
    }
}

/// Draws the foot in `at`. Where the entries don't fit, the names go before the figures do, and then
/// it scrolls sideways.
pub(super) fn show(
    ui: &mut Ui,
    p: &Palette,
    at: Rect,
    (entries, firsts): (&[Entry], &[Option<Name>]),
    (lists, r): (&[List], Option<&Running>),
    (state, wires, lays): (&ShelfState, bool, Option<&LaysEntry>),
    did: &mut Did,
) {
    let painter = ui.painter();
    painter.rect_filled(at, 0.0, ui.visuals().panel_fill);
    painter.hline(at.x_range(), at.top() + 0.5, Stroke::new(1.0, p.hair));
    let unsearched = state.unsearched;
    let laid: Vec<Laid> = (entries.iter().zip(firsts))
        .map(|(e, wire)| Laid::of(ui, p, (e, *wire), unsearched))
        .collect();
    let all: f32 = (entries.iter().zip(&laid))
        .map(|(e, l)| l.wide(e.opens, true) + BETWEEN)
        .sum();
    let all =
        all + if wires {
            bare(ui, p, of(PAIRS[0])).0.x
        } else {
            0.0
        } + lays.map_or(0.0, |l| l.laid(ui, p, true).1 + BETWEEN);
    let names = all <= at.width() - 2.0 * SIDE;
    let ui = &mut within(ui, at.shrink2(vec2(SIDE - PAD, 0.0)), "foot");
    ui.style_mut().always_scroll_the_only_direction = true;
    ScrollArea::horizontal()
        .auto_shrink(false)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = BETWEEN;
                let mut laid_over = false;
                let mut laying = |ui: &mut Ui| {
                    let Some(response) = lays.map(|l| l.show(ui, p, names)) else {
                        return;
                    };
                    if response.gained_focus() {
                        response.scroll_to_me(None);
                    }
                    laid_over |= response.clicked();
                };
                let words = firsts.iter().copied().zip(&laid);
                for ((e, (wire, laid)), list) in entries.iter().zip(words).zip(lists) {
                    let on = state.open.as_ref() == Some(list) && !state.aside;
                    let response = entry(ui, p, (e, wire, laid), (names, on), r);
                    if response.gained_focus() {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        did.acts.push(Act::Toggle(list.clone()));
                    }
                    if *list == List::Find {
                        laying(ui);
                    }
                }
                if !lists.contains(&List::Find) {
                    laying(ui);
                }
                if wires {
                    let on = state.open == Some(List::Pairs) && !state.aside;
                    let response = timing(ui, p, names, on);
                    if response.gained_focus() {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        did.acts.push(Act::Toggle(List::Pairs));
                    }
                }
                if laid_over {
                    did.acts.push(Act::Lay);
                }
            });
        });
}

/// How large an entry is that has a mark and a `name`, and that laid out.
fn bare(ui: &Ui, p: &Palette, name: &str) -> (egui::Vec2, Arc<Galley>) {
    let (name, font) = (name.to_owned(), p.labels.clone());
    let name = (ui.painter()).layout_no_wrap(name, font, Color32::PLACEHOLDER);
    let wide = 2.0 * PAD + icons::ROOM + GAP + name.size().x;
    (vec2(wide, TALL), name)
}

/// The entry of the time between two wires, which counts nothing until it is asked for.
fn timing(ui: &mut Ui, p: &Palette, names: bool, on: bool) -> Response {
    let (size, name) = bare(ui, p, of(PAIRS[usize::from(!names)]));
    let (response, painter, [ink, _]) = plain(ui, p, "foot timing", size.x, on);
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, of(PAIRS[0])));
    let mark = response.rect.left_center() + vec2(PAD + icons::ROOM / 2.0, 0.0);
    icons::draw(&painter, Mark::Stopwatch, mark, ink);
    let words = mark + vec2(icons::ROOM / 2.0 + GAP, -name.size().y / 2.0);
    painter.galley(words, name, ink);
    match names {
        true => response,
        false => response.on_hover_text(of(PAIRS[0])),
    }
}

/// An entry's button, `wide` across, its ground drawn: what it draws on, and the inks of its name
/// and of its figure.
fn plain(ui: &mut Ui, p: &Palette, salt: &str, wide: f32, on: bool) -> Pressed {
    let (_, rect) = ui.allocate_space(vec2(wide, TALL));
    let response = ui.interact(rect, ui.scope_id().with(salt), Sense::click());
    let painter = ui.painter_at(rect);
    let mut inks = [p.ink_2, p.ink];
    if on {
        painter.rect_filled(rect, 4.0, p.ink);
        inks = [ui.visuals().panel_fill; 2];
    } else if response.hovered() || response.is_pointer_button_down_on() {
        painter.rect_filled(rect, 4.0, p.wash);
    }
    (response, painter, inks)
}

type Pressed = (Response, egui::Painter, [Color32; 2]);

/// The entry of the persistence views: what the one a press goes to is of and how many it took, or
/// while there is none, what they are called.
pub(super) struct LaysEntry {
    pub named: Option<(String, Option<u64>)>,
    /// That name with its wire's whole one.
    pub whole: Option<String>,
    /// What a press does, in words.
    pub does: String,
    pub on: bool,
}

/// What it is called while there is no view.
const LAYS: Marked = tr_mark!("persistence");

impl LaysEntry {
    fn name(&self) -> &str {
        self.named.as_ref().map_or(of(LAYS), |(name, _)| name)
    }

    fn count(&self) -> Option<String> {
        self.named.as_ref()?.1.map(grouped)
    }

    /// Its words laid out, and how wide it is. One with no figure keeps its name.
    fn laid(&self, ui: &Ui, p: &Palette, names: bool) -> (Vec<(Arc<Galley>, bool)>, f32) {
        let lay = |s: &str, font: &egui::FontId| {
            (ui.painter()).layout_no_wrap(s.to_owned(), font.clone(), Color32::PLACEHOLDER)
        };
        let count = self.count().map(|n| (lay(&n, &p.figures), true));
        let name = (names || count.is_none()).then(|| (lay(self.name(), &p.labels), false));
        let words: Vec<_> = count.into_iter().chain(name).collect();
        let wide: f32 = words.iter().map(|(w, _)| w.size().x + GAP).sum();
        (words, 2.0 * PAD + icons::ROOM + wide)
    }

    fn show(&self, ui: &mut Ui, p: &Palette, names: bool) -> Response {
        let (words, wide) = self.laid(ui, p, names);
        let (response, painter, [ink, figure]) = plain(ui, p, "foot persistence", wide, self.on);
        let name = self.whole.as_deref().unwrap_or(of(LAYS));
        let says = match self.count() {
            Some(n) => format!("{n} {name}"),
            None => name.to_owned(),
        };
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, self.on, &says));
        let mut at = response.rect.left_center() + vec2(PAD + icons::ROOM / 2.0, 0.0);
        icons::draw(&painter, Mark::Laid, at, ink);
        at.x += icons::ROOM / 2.0 + GAP;
        for (galley, counts) in words {
            let wide = galley.size();
            painter.galley(
                at - vec2(0.0, wide.y / 2.0),
                galley,
                if counts { figure } else { ink },
            );
            at.x += wide.x + GAP;
        }
        response.on_hover_text(&self.does)
    }
}

/// The id an entry's button has, for what opens beside it.
fn id(ui: &Ui, opens: Opens) -> Id {
    ui.scope_id().with(("foot", opens_salt(opens)))
}

fn opens_salt(opens: Opens) -> usize {
    match opens {
        Opens::Find => 0,
        Opens::Errors => 1,
        Opens::Notes => 2,
        Opens::Decoder(k) => 3 + k,
    }
}

fn entry(
    ui: &mut Ui,
    p: &Palette,
    (e, wire, laid): (&Entry, Option<Name>, &Laid),
    (names, on): (bool, bool),
    r: Option<&Running>,
) -> Response {
    let size = vec2(laid.wide(e.opens, names), TALL);
    let (_, rect) = ui.allocate_space(size);
    let response = ui.interact(rect, id(ui, e.opens), Sense::click());
    let stopped = match e.opens {
        Opens::Decoder(k) => r.and_then(|r| r.stopped_before(k, &(0..r.recording.length()))),
        _ => None,
    };
    let (said, more) = says((e, wire), r);
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &said));
    let painter = ui.painter_at(rect);
    let ground = ui.visuals().panel_fill;
    let fault = e.opens == Opens::Errors && e.count.as_ref().is_some_and(|c| c.says != "0");
    // The mark stays by the words: what room those have to grow into is before them all.
    let slack = laid.slack(names);
    let filled = rect.with_min_x(rect.left() + slack);
    if on {
        painter.rect_filled(filled, 4.0, p.ink);
    } else if response.hovered() || response.is_pointer_button_down_on() {
        painter.rect_filled(filled, 4.0, p.wash);
    }
    let (words, quiet) = match (on, fault) {
        (true, _) => (ground, ground),
        (_, true) => (p.fault_ink, p.ink_2),
        _ => (p.ink, p.ink_2),
    };
    let y = rect.center().y;
    let mut x = rect.left() + PAD;
    let (mark, ink) = match (&stopped, fault) {
        (Some(_), _) => (Mark::Stop, if on { ground } else { p.attention_ink }),
        (None, true) => (Mark::Error, words),
        (None, false) => (mark(e.opens, e.text), quiet),
    };
    icons::draw(&painter, mark, pos2(x + slack + icons::ROOM / 2.0, y), ink);
    let left = x;
    x += slack + icons::ROOM + GAP;
    if e.count.as_ref().is_some_and(|c| c.grows) {
        let (top, bottom) = (rect.bottom() - 4.0, rect.bottom() - 1.0);
        let room = Rect::from_min_max(pos2(left + slack, top), pos2(rect.right() - PAD, bottom));
        growing(&painter, room, share(e.opens, r), p, words);
    }
    if let Some((count, _)) = &laid.count {
        let top = y - count.size().y / 2.0;
        painter.galley(pos2(x, top), count.clone(), words);
        x += count.size().x + GAP;
    }
    if laid.named(names) {
        let name = &laid.name.0;
        let top = y - name.size().y / 2.0;
        painter.galley(pos2(x, top), name.clone(), quiet);
        x += name.size().x + GAP;
        if let Some((wire, _)) = &laid.wire {
            let top = top + name.size().y - wire.size().y;
            painter.galley(pos2(x, top), wire.clone(), quiet);
        }
    }
    if e.opens == Opens::Find {
        let key = Rect::from_center_size(pos2(x + KEY / 2.0, y), vec2(KEY, KEY));
        painter.rect_stroke(key, 3.0, Stroke::new(1.0, p.hair), StrokeKind::Inside);
        painter.text(
            key.center(),
            Align2::CENTER_CENTER,
            "/",
            p.figures.clone(),
            quiet,
        );
    }
    let whole = laid.named(names) && !laid.wire.as_ref().is_some_and(|(_, cut)| *cut);
    let tip = stopped.or_else(|| (!whole).then_some(said).or(more));
    match tip {
        Some(tip) => response.on_hover_text(tip),
        None => response,
    }
}

/// What the entry says in words, and the part of it that its figure leaves out: how many errors
/// more the reader expects.
fn says((e, wire): (&Entry, Option<Name>), r: Option<&Running>) -> (String, Option<String>) {
    let mut said = match counted(e) {
        Some(c) => format!("{} {}", c.says, e.named()),
        None => e.name.clone(),
    };
    if let Some(wire) = wire {
        said = format!("{said} {}", wire.whole);
    }
    let expected = match e.opens {
        Opens::Errors => (r.and_then(|r| r.search(SearchFor::Errors))).map_or(0, |s| s.expected()),
        _ => 0,
    };
    if expected == 0 {
        return (said, None);
    }
    let more = tr_n!(
        expected,
        "{n} more that you expect",
        n = grouped(expected as u64)
    );
    (format!("{said}, {more}"), Some(more))
}

/// The share of the recording that the count of what `opens` is of so far.
fn share(opens: Opens, r: Option<&Running>) -> f32 {
    let share = r.and_then(|r| match opens {
        Opens::Decoder(k) => r.done(k),
        Opens::Errors => {
            let through = r.search(SearchFor::Errors)?.through();
            Some(through as f64 / r.recording.length().max(1) as f64)
        }
        _ => None,
    });
    share.unwrap_or(1.0).clamp(0.0, 1.0) as f32
}

/// How much is read of what takes long, a `share`, and what stops that or has it go on: whether that
/// was pressed. It is as wide whatever it says, its bar only where there is room.
pub(super) fn meter(ui: &mut Ui, p: &Palette, (share, stopped): (f32, bool)) -> bool {
    let words = [tr!("Read on"), tr!("Stop")];
    let button = words
        .map(|w| button_width(ui, w))
        .into_iter()
        .fold(0.0, f32::max);
    let figure = |share: f32| {
        let says = format!("{:.0} %", (share * 100.0).floor());
        (ui.painter()).layout_no_wrap(says, p.figures.clone(), p.ink_2)
    };
    let (says, room) = (figure(share), figure(1.0).size().x);
    let gap = ui.spacing().item_spacing.x;
    let all = BAR + room + button + 2.0 * gap;
    let bar = all <= ui.available_width();
    let wide = if bar { all } else { all - BAR - gap };
    let row = Layout::left_to_right(Align::Center);
    let size = vec2(wide, button_height(ui));
    ui.allocate_ui_with_layout(size, row, |ui| {
        if bar {
            let (_, at) = ui.allocate_space(vec2(BAR, 6.0));
            growing(ui.painter(), at, share, p, p.ink);
        }
        ui.allocate_ui_with_layout(vec2(room, size.y), row, |ui| {
            ui.set_min_width(room);
            ui.add(Label::new(says).extend());
        });
        let button = Button::new(words[usize::from(!stopped)]).min_size(vec2(button, 0.0));
        ui.add(button).clicked()
    })
    .inner
}

/// How far something has come, in `room`: ink as far as it has, and hatched past there.
pub(super) fn growing(painter: &egui::Painter, room: Rect, share: f32, p: &Palette, ink: Color32) {
    let x = room.left() + room.width() * share;
    let mut rest = Vec::new();
    hatched(room, x, room.right(), p, &mut rest);
    painter.extend(rest);
    painter.rect_filled(room.with_max_x(x), 0.0, ink);
}
