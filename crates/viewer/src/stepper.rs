//! The toolbar's stepper, as the web view's: a kind, ‹, the count, ›. It steps through the
//! annotations of one kind (`steps`), or, on a selected decoded item's kind, through that kind's
//! items by the decode (`Decode::step`), or through the pairs of edges a figure of theirs was
//! pressed for (`EveryPair::step`). Nothing in it moves: the kind dropdown is a fixed width,
//! its kind whole on hover, and the count is as wide as its widest form over every kind.
//!
//! What it steps through is read on a worker, again each time the catalog changes: a frame only
//! looks up what the last reading gave.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_egui::panel::end;
use escapement_tickwave_egui::view::readouts::format_count;
use escapement_tickwave_egui::{Palette, SelectedItem, Step};

use crate::lines::{Line, NONE, Part};
use crate::look;
use crate::navigation::{Marks, Navigation};
use crate::pairs::PairSteps;
use crate::steps::{self, Mark};

/// The kind dropdown's width, in points: a longer kind is cut short, whole on hover.
const KIND_WIDTH: f32 = 140.0;
/// The count's least room: what it needs up to 999 of a kind, before the catalog says more.
const LEAST: &str = "999 of 999";

/// What ‹ or › asks of the capture.
#[derive(Debug, PartialEq)]
pub enum Go {
    /// The annotation `id`, over `span`: the window brought round it, its note focused.
    Annotation { id: String, span: Range<i64> },
    /// The selected decoded item's previous or next of its kind (`Decode::step`).
    Item(Step),
    /// The pair before or after in the list walked.
    Pair(Step),
}

/// Where an annotation of the list is: a marker's index or an alias's.
#[derive(Clone, Copy)]
enum Slot {
    Marker(usize),
    Alias(usize),
}

/// One reading of the catalog's list (`Navigation::marks`), made on a worker: the list with the
/// aliases spliced in, its kinds, each kind's places in step order, and the count's widest form.
struct Read {
    generation: u64,
    markers: Arc<[Mark]>,
    aliases: Vec<Mark>,
    slots: Vec<Slot>,
    kinds: Vec<String>,
    orders: HashMap<String, Vec<usize>>,
    /// The list's places sorted by id, ties in list order: where `find` looks.
    by_id: Vec<usize>,
    /// "N of N", N the most annotations a kind steps through.
    widest: String,
}

impl Read {
    fn new(generation: u64, marks: Marks) -> Self {
        let Marks {
            markers,
            mut aliases,
        } = marks;
        aliases.sort_by_key(|(place, _)| *place);
        let mut slots: Vec<Slot> = (0..markers.len()).map(Slot::Marker).collect();
        for (k, (place, _)) in aliases.iter().enumerate() {
            slots.insert((*place).min(slots.len()), Slot::Alias(k));
        }
        let aliases: Vec<Mark> = aliases.into_iter().map(|(_, m)| m).collect();
        let mut read = Self {
            generation,
            markers,
            aliases,
            slots,
            kinds: vec![],
            orders: HashMap::new(),
            by_id: vec![],
            widest: String::new(),
        };
        let list = read.list();
        let kinds = steps::kinds(&list, None);
        let orders: HashMap<String, Vec<usize>> = (kinds.iter())
            .map(|k| (k.clone(), steps::of_kind(&list, k)))
            .collect();
        let most = orders.values().map(Vec::len).max().unwrap_or(0);
        read.widest = steps::count(most.checked_sub(1), most);
        read.kinds = kinds;
        read.orders = orders;
        let mut by_id: Vec<usize> = (0..read.slots.len()).collect();
        by_id.sort_by(|&a, &b| read.mark(a).id.cmp(&read.mark(b).id));
        read.by_id = by_id;
        read
    }

    fn mark(&self, i: usize) -> &Mark {
        match self.slots[i] {
            Slot::Marker(m) => &self.markers[m],
            Slot::Alias(a) => &self.aliases[a],
        }
    }

    /// The list as the rules that read it whole take it, on the worker.
    fn list(&self) -> Vec<&Mark> {
        (0..self.slots.len()).map(|i| self.mark(i)).collect()
    }

    fn order(&self, kind: Option<&str>) -> &[usize] {
        kind.and_then(|k| self.orders.get(k))
            .map_or(&[], Vec::as_slice)
    }

    /// Where the annotation `id` is in the list: the first place, where ids tie.
    fn find(&self, id: &str) -> Option<usize> {
        let at = self
            .by_id
            .partition_point(|&i| self.mark(i).id.as_str() < id);
        (self.by_id.get(at).copied()).filter(|&i| self.mark(i).id == id)
    }

    /// Where list place `i` is in `order`, a kind's order from `steps::of_kind`: by start, the
    /// longer first, ties in list order.
    fn place_in(&self, order: &[usize], i: usize) -> Option<usize> {
        let key = |j: usize| {
            let m = self.mark(j);
            (m.start, Reverse(m.end.unwrap_or(m.start)))
        };
        let from = order.partition_point(|&j| key(j) < key(i));
        let mut ties = order[from..].iter().take_while(|&&j| key(j) == key(i));
        ties.position(|&j| j == i).map(|p| from + p)
    }
}

/// What a frame's stepper reads of the decode.
pub struct Decoded {
    /// The selected item where the window's decode holds it (`Decode::selected`).
    pub selected: Option<SelectedItem>,
    /// An item is selected, held or not (`PanelState::selected`): one the window has moved off
    /// stays the stepper's.
    pub any: bool,
    /// Whether the decode can step from it each way (`Decode::can_step`).
    pub can: [bool; 2],
}

/// What the dropdown was moved to.
enum Choice {
    Kind(String),
    Item,
    Pairs,
}

#[derive(Default)]
pub struct Stepper {
    /// The annotation kind it shows: the reader's choice, an annotation shown's, else the first.
    kind: Option<String>,
    /// On the selected decoded item's kind, which ‹ › step through by the decode.
    on_item: bool,
    /// On the pairs of edges, while there is a list of them to walk.
    on_pairs: bool,
    /// The annotation it stands at, by id, and its place in step order; none from no place.
    at: Option<String>,
    place: Option<usize>,
    /// An annotation shown before a reading has it, shown once one does: an alias the catalog
    /// has and the last reading had not.
    early: Option<String>,
    /// The selected item as last held.
    item: Option<SelectedItem>,
    read: Option<Read>,
    reading: Option<Pending<Read>>,
    /// The count's room: the widest form seen, which only grows, so the count never moves.
    room: String,
    /// Which of ‹ › had the focus last frame: egui drops a disabled widget's as it draws it.
    focused: [bool; 2],
}

impl Stepper {
    /// An annotation shown (`Capture::show_annotation`): its kind and its place, as the web
    /// view's `show` sets them. One without a kind leaves the kind, from no place.
    pub fn show(&mut self, navigation: &Navigation, id: &str) {
        let current = (self.read.as_ref()).is_some_and(|r| r.generation == navigation.generation());
        let found = (self.read.as_ref()).and_then(|r| Some(r.mark(r.find(id)?).kind.clone()));
        let Some(kind) = found else {
            // Not in the last reading: perhaps in the next, unless the last was of the catalog
            // as it stands.
            if !current {
                self.early = Some(id.to_owned());
            }
            return;
        };
        if let Some(kind) = kind {
            self.kind = Some(kind);
            (self.on_item, self.on_pairs) = (false, false);
        }
        self.at = Some(id.to_owned());
        self.settle();
    }

    /// Steps through the pairs of edges from now on.
    pub fn show_pairs(&mut self) {
        self.on_pairs = true;
    }

    /// The last reading is of the catalog as it stands.
    #[cfg(test)]
    pub fn ready(&self, navigation: &Navigation) -> bool {
        (self.read.as_ref()).is_some_and(|r| r.generation == navigation.generation())
    }

    /// The annotation kind, and whether the dropdown is on the selected decoded item's kind.
    #[cfg(test)]
    pub fn kind(&self) -> (Option<&str>, bool) {
        (self.kind.as_deref(), self.on_item)
    }

    /// The place of `at` in the kind's order.
    fn settle(&mut self) {
        let Some(read) = &self.read else {
            self.place = None;
            return;
        };
        let order = read.order(self.kind.as_deref());
        // A catalog's ids are its own: an id names one place, which `find` gives.
        self.place = (self.at.as_deref()).and_then(|at| read.place_in(order, read.find(at)?));
    }

    /// Takes in a reading that landed, and asks for another where the catalog has changed since
    /// the last.
    fn refresh(&mut self, ctx: &egui::Context, navigation: &Navigation) {
        if let Some(pending) = &self.reading
            && let Some(answer) = pending.poll()
        {
            self.reading = None;
            if let Ok(read) = answer {
                self.land(read, navigation);
            }
        }
        let generation = navigation.generation();
        if self.reading.is_some()
            || self
                .read
                .as_ref()
                .is_some_and(|r| r.generation == generation)
        {
            return;
        }
        let Some(marks) = navigation.marks() else {
            return;
        };
        let job = move || Read::new(generation, marks);
        match Pending::spawn(ctx, "tickwave steps", job) {
            Ok(pending) => self.reading = Some(pending),
            // No thread to read it on: read it here rather than not at all.
            Err(_) => {
                if let Some(marks) = navigation.marks() {
                    self.land(Read::new(generation, marks), navigation);
                }
            }
        }
    }

    fn land(&mut self, read: Read, navigation: &Navigation) {
        if self.kind.as_ref().is_none_or(|k| !read.kinds.contains(k)) {
            self.kind = read.kinds.first().cloned();
        }
        if read.widest.chars().count() > self.room.chars().count() {
            self.room.clone_from(&read.widest);
        }
        self.read = Some(read);
        self.settle();
        if let Some(id) = self.early.take() {
            self.show(navigation, &id);
        }
    }

    /// The decode's selection this frame, as the web view's `picked` and `renderKinds` take it.
    /// Another item selected: where an annotation of the kind names it, the place moves there;
    /// else the dropdown goes to the item's kind, and stays there for the items after. None
    /// selected, the dropdown leaves the item's kind for the annotation kind, from no place.
    fn selected(&mut self, decoded: &Decoded) {
        if !decoded.any {
            if self.item.take().is_some() && std::mem::take(&mut self.on_item) {
                self.at = None;
                self.settle();
            }
            return;
        }
        let Some(item) = &decoded.selected else {
            return;
        };
        let new = (self.item.as_ref())
            .is_none_or(|was| was.citation != item.citation || was.end != item.end);
        self.item = Some(item.clone());
        if !new {
            return;
        }
        let pairs = std::mem::take(&mut self.on_pairs);
        if self.on_item {
            return;
        }
        let named = self.read.as_ref().filter(|_| !pairs).and_then(|read| {
            let order = read.order(self.kind.as_deref());
            let p = steps::named(
                |i| read.mark(i),
                order,
                &item.citation,
                item.start,
                item.end,
            )?;
            Some(read.mark(order[p]).id.clone())
        });
        match named {
            Some(id) => {
                self.at = Some(id);
                self.settle();
            }
            None => self.on_item = true,
        }
    }

    /// Draws the stepper in `ui`'s row; what a press asked.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        navigation: &Navigation,
        (decoded, pairs): (&Decoded, Option<&PairSteps>),
        window: &Range<i64>,
    ) -> Option<Go> {
        self.refresh(ui.ctx(), navigation);
        self.selected(decoded);
        let item_kind = self.item.as_ref().map(|s| s.kind.clone());
        // Off until the catalog is read, and where nothing has a kind: it keeps its room rather
        // than going as the web view's does, so nothing after it moves.
        let kinds = self.read.as_ref().map_or(&[][..], |r| &r.kinds[..]);
        let live =
            !kinds.is_empty() || (self.read.is_some() && item_kind.is_some()) || pairs.is_some();
        self.on_pairs &= pairs.is_some();
        let on_pairs = pairs.filter(|_| self.on_pairs);
        let on_item = self.on_item && item_kind.is_some() && on_pairs.is_none();
        // A dash before the catalog is read, and where nothing has a kind.
        let shown = match (on_pairs, on_item) {
            (Some(pairs), _) => Some(pairs.words.as_str()),
            (None, true) => item_kind.as_deref(),
            (None, false) => self.kind.as_deref(),
        };
        let shown = shown.unwrap_or(NONE).to_owned();
        let mut choice = None;
        let mut go = None;
        ui.add_enabled_ui(live, |ui| {
            let kinds = self.read.as_ref().map_or(&[][..], |r| &r.kinds[..]);
            // `width` is the dropdown's least width; it truncates at the room it is given.
            let dropdown = ui.scope(|ui| {
                ui.set_max_width(KIND_WIDTH);
                egui::ComboBox::from_id_salt("stepper kind")
                    .width(KIND_WIDTH)
                    .truncate()
                    .selected_text(&shown)
                    .show_ui(ui, |ui| {
                        for k in kinds {
                            let on =
                                !on_item && on_pairs.is_none() && self.kind.as_ref() == Some(k);
                            if ui.selectable_label(on, k).clicked() {
                                choice = Some(Choice::Kind(k.clone()));
                            }
                        }
                        if let Some(k) = &item_kind
                            && ui.selectable_label(on_item, k).clicked()
                        {
                            choice = Some(Choice::Item);
                        }
                        if let Some(p) = pairs
                            && ui.selectable_label(on_pairs.is_some(), &p.words).clicked()
                        {
                            choice = Some(Choice::Pairs);
                        }
                    })
                    .response
            });
            let dropdown = dropdown.inner.on_hover_text(&shown);
            dropdown.widget_info(|| {
                let mut info = egui::WidgetInfo::labeled(
                    egui::accesskit::Role::ComboBox,
                    ui.is_enabled(),
                    "Step through",
                );
                info.current_text_value = Some(shown.clone());
                info
            });
            match choice.take() {
                // Another kind starts from no place, as the web view's does.
                Some(Choice::Kind(k))
                    if on_item || on_pairs.is_some() || self.kind.as_ref() != Some(&k) =>
                {
                    self.kind = Some(k);
                    (self.on_item, self.on_pairs) = (false, false);
                    self.at = None;
                    self.settle();
                }
                Some(Choice::Item) => (self.on_item, self.on_pairs) = (true, false),
                Some(Choice::Pairs) => self.on_pairs = true,
                _ => {}
            }
            let on_pairs = pairs.filter(|_| self.on_pairs);
            let on_item = self.on_item && item_kind.is_some() && on_pairs.is_none();
            let total = (self.read.as_ref()).map_or(0, |r| r.order(self.kind.as_deref()).len());
            // Where it stands, of how many, of which it can go to so many.
            let (place, total, listed) = match on_pairs {
                Some(p) => (p.at, p.count, p.listed),
                None => (self.place, total, total),
            };
            let can = match on_item {
                true => decoded.can,
                false => [
                    listed > 0 && place != Some(0),
                    listed > 0 && place != listed.checked_sub(1),
                ],
            };
            let step = |ui: &egui::Ui, words| {
                egui::Button::new(words).corner_radius(end(ui, words == "‹"))
            };
            let ground = ui.painter().add(egui::Shape::Noop);
            let button = step(ui, "‹");
            let previous = ui.add_enabled(can[0], button).on_hover_text("Previous");
            let widest = [self.room.as_str(), LEAST]
                .into_iter()
                .max_by_key(|w| w.chars().count())
                .unwrap_or(LEAST);
            // The answer beside them says how many pairs there are: where the count has no room for
            // that, it is the place alone, as more room would send the toolbar's end to a new row.
            let last = steps::count(listed.checked_sub(1), total);
            let bare = on_pairs.is_some() && last.chars().count() > widest.chars().count();
            let text = match (on_item, place) {
                (true, _) => NONE.to_owned(),
                (_, Some(place)) if bare => format_count(place as i64 + 1),
                _ if bare => NONE.to_owned(),
                _ => steps::count(place, total),
            };
            let held = Part::Held {
                text,
                widest: widest.to_owned(),
            };
            Line(vec![held]).show(ui, palette);
            let button = step(ui, "›");
            let next = ui.add_enabled(can[1], button).on_hover_text("Next");
            let between = look::between(ui, palette, previous.rect, next.rect);
            ui.painter().set(ground, between);
            // A step button the step turned off hands its focus to the dropdown, as the web
            // view's does, rather than dropping it.
            if (0..2).any(|i| self.focused[i] && !can[i]) {
                dropdown.request_focus();
            }
            self.focused = [previous.has_focus(), next.has_focus()];
            let pressed = match (previous.clicked(), next.clicked()) {
                (true, _) => Some(Step::Previous),
                (_, true) => Some(Step::Next),
                _ => None,
            };
            go = pressed.and_then(|step| match (on_pairs, on_item) {
                (Some(_), _) => Some(Go::Pair(step)),
                (None, true) => Some(Go::Item(step)),
                (None, false) => self.step(window, step),
            });
        });
        go
    }

    /// ‹ or › among the annotations of the kind.
    fn step(&mut self, window: &Range<i64>, step: Step) -> Option<Go> {
        let read = self.read.as_ref()?;
        let order = read.order(self.kind.as_deref());
        let p = steps::step(|i| read.mark(i), order, self.place, window, step)?;
        let m = read.mark(order[p]);
        let go = Go::Annotation {
            id: m.id.clone(),
            span: m.start..m.end.unwrap_or(m.start),
        };
        self.at = Some(m.id.clone());
        self.place = Some(p);
        Some(go)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(id: &str, start: i64, end: Option<i64>) -> Mark {
        Mark {
            id: id.to_owned(),
            kind: Some("k".to_owned()),
            target: None,
            start,
            end,
        }
    }

    /// A stepper on kind "k" of a list whose step order is not its order: a point at 50 first,
    /// then three spans from 10, one an alias spliced in at place 2, and two spans alike from 30.
    fn on_a_list() -> Stepper {
        let markers: Arc<[Mark]> = vec![
            mark("e", 50, None),
            mark("b", 10, Some(20)),
            mark("a", 10, Some(40)),
            mark("d", 30, Some(35)),
            mark("c", 30, Some(35)),
        ]
        .into();
        let aliases = vec![(2, mark("f", 10, Some(30)))];
        Stepper {
            kind: Some("k".to_owned()),
            read: Some(Read::new(0, Marks { markers, aliases })),
            ..Stepper::default()
        }
    }

    /// The annotation the stepper stands at has its place in step order, not in the list: from
    /// one start the longer first, alike spans in list order, an alias among the markers.
    #[test]
    fn the_stepper_stands_at_an_annotations_place_in_step_order() {
        let mut stepper = on_a_list();
        let read = stepper.read.as_ref().unwrap();
        let order: Vec<&str> = (read.order(Some("k")).iter())
            .map(|&i| read.mark(i).id.as_str())
            .collect();
        assert_eq!(order, ["a", "f", "b", "d", "c", "e"]);
        for (id, place) in [
            ("a", Some(0)),
            ("f", Some(1)),
            ("b", Some(2)),
            ("d", Some(3)),
            ("c", Some(4)),
            ("e", Some(5)),
            ("z", None),
        ] {
            stepper.at = Some(id.to_owned());
            stepper.settle();
            assert_eq!(stepper.place, place, "{id}");
        }
    }

    /// From no place, › goes to the first in step order that starts in the window or after it,
    /// and ‹ to the last that starts before the window's end: from 45, the point at 50; to 45,
    /// the second of the spans alike from 30.
    #[test]
    fn a_step_from_no_place_goes_by_the_starts_in_step_order() {
        let mut stepper = on_a_list();
        let go = stepper.step(&(45..60), Step::Next);
        let e = Go::Annotation {
            id: "e".to_owned(),
            span: 50..50,
        };
        assert_eq!((go, stepper.place), (Some(e), Some(5)));
        let mut stepper = on_a_list();
        let go = stepper.step(&(0..45), Step::Previous);
        let c = Go::Annotation {
            id: "c".to_owned(),
            span: 30..35,
        };
        assert_eq!((go, stepper.place), (Some(c), Some(4)));
    }
}
