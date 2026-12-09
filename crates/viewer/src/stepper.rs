//! The toolbar's stepper, as the web view's: a kind, ‹, the count, ›. It steps through the
//! annotations of one kind (`steps`), or, on a selected decoded item's kind, through that kind's
//! items by the decode (`Decode::step`). Nothing in it moves: the kind dropdown is a fixed width,
//! its kind whole on hover, and the count is as wide as its widest form over every kind.
//!
//! What it steps through is read on a worker, again each time the catalog changes: a frame only
//! looks up what the last reading gave.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_egui::{Palette, SelectedItem, Step};

use crate::lines::{Line, NONE, Part};
use crate::navigation::{Marks, Navigation};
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
        read
    }

    fn mark(&self, i: usize) -> &Mark {
        match self.slots[i] {
            Slot::Marker(m) => &self.markers[m],
            Slot::Alias(a) => &self.aliases[a],
        }
    }

    /// The list as the rules take it.
    fn list(&self) -> Vec<&Mark> {
        (0..self.slots.len()).map(|i| self.mark(i)).collect()
    }

    fn order(&self, kind: Option<&str>) -> &[usize] {
        kind.and_then(|k| self.orders.get(k))
            .map_or(&[], Vec::as_slice)
    }

    /// Where the annotation `id` is in the list.
    fn find(&self, id: &str) -> Option<usize> {
        (0..self.slots.len()).find(|&i| self.mark(i).id == id)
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

#[derive(Default)]
pub struct Stepper {
    /// The annotation kind it shows: the reader's choice, an annotation shown's, else the first.
    kind: Option<String>,
    /// On the selected decoded item's kind, which ‹ › step through by the decode.
    on_item: bool,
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
    /// The stepper a capture reopened over an edited sidecar starts from: `previous`'s kind and
    /// place, by id, as the web view's keeps them over its annotations read again.
    pub fn carried(previous: &Self) -> Self {
        Self {
            kind: previous.kind.clone(),
            at: previous.at.clone(),
            room: previous.room.clone(),
            ..Self::default()
        }
    }

    /// An annotation shown, by a note's click, a pick in the Annotations panel or `--at`: its kind
    /// and its place, as the web view's `show` sets them. One without a kind leaves the kind, from
    /// no place.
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
            self.on_item = false;
        }
        self.at = Some(id.to_owned());
        self.settle();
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
        self.place =
            (self.at.as_deref()).and_then(|at| order.iter().position(|&i| read.mark(i).id == at));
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
        let new = (self.item.as_ref()).is_none_or(|was| was.citation != item.citation);
        self.item = Some(item.clone());
        if !new || self.on_item {
            return;
        }
        let named = self.read.as_ref().and_then(|read| {
            let order = read.order(self.kind.as_deref());
            let p = steps::named(&read.list(), order, &item.citation, &item.span)?;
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
        decoded: &Decoded,
        window: &Range<i64>,
    ) -> Option<Go> {
        self.refresh(ui.ctx(), navigation);
        self.selected(decoded);
        let item_kind = self.item.as_ref().map(|s| s.kind.clone());
        // Off until the catalog is read, and where nothing has a kind: it keeps its room rather
        // than going as the web view's does, so nothing after it moves.
        let kinds = self.read.as_ref().map_or(&[][..], |r| &r.kinds[..]);
        let live = !kinds.is_empty() || (self.read.is_some() && item_kind.is_some());
        let on_item = self.on_item && item_kind.is_some();
        // A dash before the catalog is read, and where nothing has a kind.
        let shown = match on_item {
            true => item_kind.as_deref(),
            false => self.kind.as_deref(),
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
                            let on = !on_item && self.kind.as_ref() == Some(k);
                            if ui.selectable_label(on, k).clicked() {
                                choice = Some(Some(k.clone()));
                            }
                        }
                        if let Some(k) = &item_kind
                            && ui.selectable_label(on_item, k).clicked()
                        {
                            choice = Some(None);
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
                Some(Some(k)) if on_item || self.kind.as_ref() != Some(&k) => {
                    self.kind = Some(k);
                    self.on_item = false;
                    self.at = None;
                    self.settle();
                }
                Some(None) => self.on_item = true,
                _ => {}
            }
            let on_item = self.on_item && item_kind.is_some();
            let total = (self.read.as_ref()).map_or(0, |r| r.order(self.kind.as_deref()).len());
            let can = match on_item {
                true => decoded.can,
                false => [
                    total > 0 && self.place != Some(0),
                    total > 0 && self.place != total.checked_sub(1),
                ],
            };
            let previous = ui.add_enabled(can[0], egui::Button::new("‹"));
            let previous = previous.on_hover_text("Previous");
            let text = match on_item {
                true => NONE.to_owned(),
                false => steps::count(self.place, total),
            };
            let widest = [self.room.as_str(), LEAST]
                .into_iter()
                .max_by_key(|w| w.chars().count())
                .unwrap_or(LEAST);
            let held = Part::Held {
                text,
                widest: widest.to_owned(),
            };
            Line(vec![held]).show(ui, palette);
            let next = ui.add_enabled(can[1], egui::Button::new("›"));
            let next = next.on_hover_text("Next");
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
            go = pressed.and_then(|step| match on_item {
                true => Some(Go::Item(step)),
                false => self.step(window, step),
            });
        });
        go
    }

    /// ‹ or › among the annotations of the kind.
    fn step(&mut self, window: &Range<i64>, step: Step) -> Option<Go> {
        let read = self.read.as_ref()?;
        let order = read.order(self.kind.as_deref());
        let p = steps::step(&read.list(), order, self.place, window, step)?;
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
