use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_desktop::{Pending, Stopped};
use escapement_tickwave_egui::view::format::annotations::{Citation, Measure};
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::readouts::format_count;
use escapement_tickwave_egui::view::time::{TimeSpec, parse_span, to_ticks};
use escapement_tickwave_egui::{Aliased, Decode, Look, Viewer};

use crate::keys;
use crate::look;
use crate::steps::Mark;

#[derive(Default)]
pub struct OpenAt {
    pub id: Option<String>,
    pub window: Option<Range<TimeSpec>>,
    /// The persistence view to show, by its table's id (`--persistence`).
    pub persistence: Option<String>,
}

pub fn parse_window(text: &str) -> Result<Range<TimeSpec>, String> {
    parse_span(text).ok_or_else(|| {
        "expected START..END, both in ticks or both with a unit, such as 0ms..5ms".into()
    })
}

pub fn window_ticks(window: Range<TimeSpec>, rate: Ratio) -> Result<Range<i64>, String> {
    let start = to_ticks(&window.start, rate);
    let end = to_ticks(&window.end, rate);
    match (start, end) {
        (Some(start), Some(end))
            if start.unsigned_abs() < (1 << 53)
                && end.unsigned_abs() < (1 << 53)
                && end > start =>
        {
            Ok(start..end)
        }
        _ => Err("The requested window must increase and stay within the tick range.".into()),
    }
}

pub fn around(span: Range<i64>, length: i64) -> Range<i64> {
    let width = span.end.saturating_sub(span.start);
    let pad = if width > 0 {
        (width / 4).max(1)
    } else {
        (length / 2000).max(10)
    };
    span.start.saturating_sub(pad)..span.end.saturating_add(pad)
}

struct Entry {
    id: String,
    title: String,
    search: String,
    kind: Option<String>,
    place: u64,
    target: EntryTarget,
    text: Option<String>,
    /// A span's measure, and the span: an alias's comes with its item.
    measure: Option<(Measure, Range<i64>)>,
}

enum EntryTarget {
    Marker(Range<i64>),
    Alias {
        citation: String,
        decoded: Option<Box<Aliased>>,
    },
}

impl Entry {
    fn decoded(&self) -> Option<&Aliased> {
        match &self.target {
            EntryTarget::Alias { decoded, .. } => decoded.as_deref(),
            EntryTarget::Marker(_) => None,
        }
    }

    fn citation(&self) -> Option<&str> {
        match &self.target {
            EntryTarget::Alias { citation, .. } => Some(citation),
            EntryTarget::Marker(_) => None,
        }
    }

    fn title(&self) -> &str {
        self.decoded()
            .and_then(|alias| alias.annotation.label.as_deref())
            .filter(|label| !label.is_empty())
            .unwrap_or(&self.title)
    }

    fn kind(&self) -> Option<&str> {
        self.decoded()
            .and_then(|alias| alias.annotation.kind.as_deref())
            .or(self.kind.as_deref())
    }

    fn text(&self) -> Option<&str> {
        (self.decoded())
            .and_then(|alias| alias.annotation.text.as_deref())
            .or(self.text.as_deref())
    }

    fn measure(&self) -> Option<(&Measure, Range<i64>)> {
        match self.decoded() {
            Some(alias) if alias.look == Look::Current => {
                let a = &alias.annotation;
                Some((a.measure.as_ref()?, a.start..a.end?))
            }
            Some(_) => None,
            None => (self.measure.as_ref()).map(|(m, span)| (m, span.clone())),
        }
    }

    fn start(&self) -> Option<i64> {
        match &self.target {
            EntryTarget::Marker(span) => Some(span.start),
            EntryTarget::Alias { .. } => self
                .decoded()
                .filter(|alias| alias.look == Look::Current)
                .map(|alias| alias.annotation.start),
        }
    }

    fn destination(&self) -> Destination {
        match &self.target {
            EntryTarget::Marker(span) => Destination::Marker(span.clone()),
            EntryTarget::Alias { citation, .. } => Destination::Citation(citation.clone()),
        }
    }

    fn update_alias(&mut self, update: Option<Aliased>) -> (bool, bool) {
        if self.decoded() == update.as_ref() {
            return (false, false);
        }
        let next = update.as_ref().map(|alias| &alias.annotation);
        let title = next
            .and_then(|a| a.label.as_deref())
            .filter(|label| !label.is_empty())
            .unwrap_or(&self.title);
        let kind = next
            .and_then(|a| a.kind.as_deref())
            .or(self.kind.as_deref());
        let start = update
            .as_ref()
            .filter(|alias| alias.look == Look::Current)
            .map(|alias| alias.annotation.start);
        let order_changed = self.start() != start || self.kind() != kind;
        let title_changed = self.title() != title;
        if let EntryTarget::Alias { decoded, .. } = &mut self.target {
            *decoded = update.map(Box::new);
        }
        (order_changed, title_changed)
    }
}

#[derive(Default)]
struct Catalog {
    entries: Vec<Entry>,
    /// The markers in sidecar order, as the stepper reads them, before the aliases a decode
    /// resolves join them.
    marks: Arc<[Mark]>,
    /// The annotations reading the markers left out, each with why (`markers_left_out`).
    left_out: Vec<String>,
    aliases: BTreeMap<String, usize>,
    order: Vec<usize>,
    kinds: BTreeSet<String>,
    bound: bool,
    /// `order` and `kinds` hold for the entries as they stand: an alias's change leaves them
    /// until the panel next reads them.
    sorted: bool,
}

impl Catalog {
    fn read(viewer: &Viewer) -> Result<Self, String> {
        #[cfg(test)]
        crate::annotation_edit::tests::gate(viewer, "catalog");
        viewer.recording(|r| {
            r.load_markers().map_err(|why| why.to_string())?;
            let mut catalog = Self::default();
            let mut marks = vec![];
            let mut after = None;
            loop {
                let page = r
                    .try_markers(i64::MIN..i64::MAX, after, 256)
                    .map_err(|why| why.to_string())?;
                for marker in page.entries {
                    marks.push((marker.cursor.arrival, Mark::from(&marker.annotation)));
                    let a = marker.annotation;
                    let title = a
                        .label
                        .filter(|label| !label.is_empty())
                        .unwrap_or_else(|| a.id.clone());
                    catalog.entries.push(Entry {
                        search: format!("{} {title}", a.id).to_lowercase(),
                        title,
                        id: a.id,
                        kind: a.kind,
                        place: marker.cursor.arrival,
                        target: EntryTarget::Marker(a.start..a.end.unwrap_or(a.start)),
                        text: a.text,
                        measure: a.measure.zip(a.end).map(|(m, end)| (m, a.start..end)),
                    });
                }
                after = page.next;
                if after.is_none() {
                    break;
                }
            }
            marks.sort_by_key(|(arrival, _)| *arrival);
            catalog.marks = marks.into_iter().map(|(_, m)| m).collect();
            for (place, alias) in r.decoded_aliases().map_err(|why| why.to_string())? {
                let kind = alias.kind.or_else(|| {
                    Citation::parse(&alias.citation)
                        .ok()
                        .map(|citation| citation.kind.to_owned())
                });
                let title = alias
                    .label
                    .filter(|label| !label.is_empty())
                    .unwrap_or_else(|| alias.id.clone());
                catalog
                    .aliases
                    .insert(alias.id.clone(), catalog.entries.len());
                catalog.entries.push(Entry {
                    search: format!("{} {title} {}", alias.id, alias.citation).to_lowercase(),
                    title,
                    id: alias.id,
                    kind,
                    place: place as u64,
                    target: EntryTarget::Alias {
                        citation: alias.citation,
                        decoded: None,
                    },
                    text: alias.text,
                    measure: None,
                });
            }
            catalog.left_out = r.markers_left_out().to_vec();
            catalog.reindex();
            Ok(catalog)
        })
    }

    fn key(&self, index: usize) -> (i64, u64, usize) {
        let entry = &self.entries[index];
        (entry.start().unwrap_or(i64::MAX), entry.place, index)
    }

    fn reindex(&mut self) {
        let mut order: Vec<_> = (0..self.entries.len()).collect();
        order.sort_unstable_by_key(|&index| self.key(index));
        self.order = order;
        self.kinds.clear();
        for kind in self.entries.iter().filter_map(Entry::kind) {
            if !self.kinds.contains(kind) {
                self.kinds.insert(kind.to_owned());
            }
        }
        self.sorted = true;
    }

    fn sort(&mut self) {
        if !self.sorted {
            self.reindex();
        }
    }

    /// What the decode said of each alias the old catalog shares with this one, by id and
    /// citation: the decode told the old one, which took its changes while this was read. An
    /// alias whose citation changed waits for a decode to say where the new one is.
    fn carry_aliases(&mut self, old: &Catalog) {
        self.bound = old.bound;
        for (id, &index) in &self.aliases {
            if let Some(&was) = old.aliases.get(id)
                && old.entries[was].citation() == self.entries[index].citation()
            {
                let decoded = old.entries[was].decoded().cloned();
                if self.entries[index].update_alias(decoded).0 {
                    self.sorted = false;
                }
            }
        }
    }

    fn alias_changes(&mut self, changes: Option<Vec<Aliased>>) -> bool {
        let (mut order_changed, mut title_changed) = (false, false);
        if let Some(changes) = changes {
            self.bound = true;
            for alias in changes {
                let Some(&index) = self.aliases.get(&alias.annotation.id) else {
                    continue;
                };
                let (order, title) = self.entries[index].update_alias(Some(alias));
                order_changed |= order;
                title_changed |= title;
            }
        } else if std::mem::take(&mut self.bound) {
            for &index in self.aliases.values() {
                let (order, title) = self.entries[index].update_alias(None);
                order_changed |= order;
                title_changed |= title;
            }
        }
        if order_changed {
            self.sorted = false;
        }
        order_changed || title_changed
    }
}

/// Where an annotation shows: its span, or the decoded item an alias cites, which the decode
/// finds.
#[derive(Clone, Debug, PartialEq)]
pub enum Destination {
    Marker(Range<i64>),
    Citation(String),
}

#[derive(Default)]
enum List {
    #[default]
    Idle,
    Loading(Pending<Result<Catalog, String>>),
    Ready(Catalog),
    Failed(String),
}

#[derive(Default)]
pub struct Navigation {
    list: List,
    /// An alias's change since the panel last filtered the list.
    unfiltered: bool,
    /// The catalog read again after the recording's annotations changed: the list shows the one
    /// it has until this lands.
    next: Option<Pending<Result<Catalog, String>>>,
    /// Counts each change to what `marks` gives: the catalog read, an alias resolved or let go.
    generation: u64,
    text: String,
    kind: Option<String>,
    matching: Vec<usize>,
    selected: Option<usize>,
    scroll_to: Option<usize>,
    decoder_active: bool,
}

impl Navigation {
    /// The catalog once it is read; none while it loads or where the read failed.
    fn catalog(&self) -> Option<&Catalog> {
        match &self.list {
            List::Ready(catalog) => Some(catalog),
            _ => None,
        }
    }

    pub fn selected_id(&self) -> Option<String> {
        let catalog = self.catalog()?;
        Some(catalog.entries.get(self.selected?)?.id.clone())
    }

    /// What the list calls annotation `id`.
    pub fn title(&self, id: &str) -> Option<&str> {
        let entry = (self.catalog()?.entries.iter()).find(|e| e.id == id)?;
        Some(entry.title())
    }

    pub fn load(&mut self, ctx: &egui::Context, viewer: Arc<Viewer>) {
        if !matches!(self.list, List::Idle) {
            return;
        }
        self.list =
            match Pending::spawn(ctx, "tickwave annotations", move || Catalog::read(&viewer)) {
                Ok(pending) => List::Loading(pending),
                Err(error) => List::Failed(error.to_string()),
            };
    }

    pub fn poll(&mut self) {
        if let List::Loading(pending) = &self.list {
            let result = match pending.poll() {
                Some(Ok(result)) => result,
                None => return,
                Some(Err(Stopped)) => Err("The annotation reader stopped.".into()),
            };
            self.list = match result {
                Ok(catalog) => List::Ready(catalog),
                Err(problem) => List::Failed(problem),
            };
            self.generation += 1;
            self.filter();
        }
        let Some(answer) = self.next.as_ref().and_then(Pending::poll) else {
            return;
        };
        self.next = None;
        let selected = self.selected_id();
        let result = answer.unwrap_or_else(|Stopped| Err("The annotation reader stopped.".into()));
        self.list = match (result, std::mem::take(&mut self.list)) {
            (Ok(mut catalog), List::Ready(old)) => {
                catalog.carry_aliases(&old);
                List::Ready(catalog)
            }
            (Ok(catalog), _) => List::Ready(catalog),
            (Err(problem), _) => List::Failed(problem),
        };
        self.selected = None;
        self.generation += 1;
        self.filter();
        // By id, the list left where the reader has it: it may be turned away from the row.
        if let (Some(id), List::Ready(catalog)) = (selected, &self.list) {
            self.selected = catalog.entries.iter().position(|e| e.id == id);
        }
    }

    /// Reads the catalog again on a worker, the recording's annotations having changed. The
    /// panel and the stepper keep the one they have until it lands; the panel keeps its search,
    /// its kind and its selection, by id.
    pub fn reload(&mut self, ctx: &egui::Context, viewer: Arc<Viewer>) {
        if matches!(self.list, List::Idle | List::Loading(_)) {
            self.list = List::Idle;
            self.load(ctx, viewer);
            return;
        }
        self.next =
            Pending::spawn(ctx, "tickwave annotations", move || Catalog::read(&viewer)).ok();
    }

    /// What changes when `marks` gives another list.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The stepper's list (`steps`) as it stands, to read on a worker: the markers in sidecar
    /// order, and each alias a decode resolves with its place, as the decode gives it, a pending
    /// one as a point at its anchor. None until the catalog is read.
    pub fn marks(&self) -> Option<Marks> {
        let catalog = self.catalog()?;
        let aliases = (catalog.aliases.values())
            .filter_map(|&i| catalog.entries[i].decoded())
            .map(|a| (a.place, Mark::from(&a.annotation)))
            .collect();
        Some(Marks {
            markers: Arc::clone(&catalog.marks),
            aliases,
        })
    }

    /// The catalog read holds an annotation, on any channel, its aliases of decoded items among
    /// them: what `Notes::Annotated` counts. False until it is read.
    pub fn annotated(&self) -> bool {
        self.catalog()
            .is_some_and(|catalog| !catalog.entries.is_empty())
    }

    /// The annotations reading the markers left out, each with why; none until the catalog is
    /// read.
    pub fn left_out(&self) -> &[String] {
        self.catalog().map_or(&[], |catalog| &catalog.left_out)
    }

    /// The annotation picked in the panel, shown by the stepper or clicked in the lane.
    pub fn selected(&self) -> Option<Selected<'_>> {
        let entry = self.catalog()?.entries.get(self.selected?)?;
        Some(Selected {
            id: &entry.id,
            title: entry.title(),
            text: entry.text(),
            measure: entry.measure(),
        })
    }

    /// What alias `id` cites in the catalog as it stands, and what the decode last said of it:
    /// how it looks and where.
    #[cfg(test)]
    pub fn alias(&self, id: &str) -> Option<(&str, Option<(Look, i64)>)> {
        let catalog = self.catalog()?;
        let entry = &catalog.entries[*catalog.aliases.get(id)?];
        let EntryTarget::Alias { citation, decoded } = &entry.target else {
            return None;
        };
        Some((
            citation,
            decoded.as_ref().map(|a| (a.look, a.annotation.start)),
        ))
    }

    /// Selects the annotation `id` in the panel's list, and brings its row into view.
    pub fn select_id(&mut self, id: &str) {
        let found = self
            .catalog()
            .and_then(|c| c.entries.iter().position(|e| e.id == id));
        if let Some(index) = found {
            self.select(index);
            self.scroll_to = Some(index);
        }
    }

    /// The left-out list at the head of the panel, its height bounded.
    pub fn left_out_ui(&self, ui: &mut egui::Ui) {
        let left = self.left_out();
        if left.is_empty() {
            return;
        }
        look::band(ui, |ui| {
            ui.label(format!("{}:", left_out_words(left.len())));
            egui::ScrollArea::vertical()
                .id_salt("left out")
                .max_height(LEFT_OUT_HEIGHT)
                .min_scrolled_height(LEFT_OUT_HEIGHT)
                .show(ui, |ui| {
                    for line in left {
                        ui.label(line);
                    }
                });
        });
    }

    pub fn locate(&mut self, id: &str) -> Option<Result<Destination, String>> {
        let catalog = match &self.list {
            List::Ready(catalog) => catalog,
            List::Failed(problem) => return Some(Err(problem.clone())),
            _ => return None,
        };
        if let Some((index, entry)) = catalog.entries.iter().enumerate().find(|(_, m)| m.id == id) {
            let destination = entry.destination();
            self.select(index);
            self.text.clear();
            self.filter();
            self.scroll_to = Some(index);
            return Some(Ok(destination));
        }
        Some(if Citation::parse(id).is_ok() {
            Ok(Destination::Citation(id.to_owned()))
        } else {
            Err(format!("No annotation named {id:?}."))
        })
    }

    fn filter(&mut self) {
        if let List::Ready(catalog) = &mut self.list {
            catalog.sort();
            let needle = self.text.trim().to_lowercase();
            if needle.is_empty() && self.kind.is_none() {
                self.matching.clone_from(&catalog.order);
                return;
            }
            self.matching = catalog
                .order
                .iter()
                .copied()
                .filter(|&index| {
                    let entry = &catalog.entries[index];
                    self.kind
                        .as_deref()
                        .is_none_or(|kind| entry.kind() == Some(kind))
                        && (entry.search.contains(&needle)
                            || entry
                                .decoded()
                                .is_some_and(|_| entry.title().to_lowercase().contains(&needle)))
                })
                .collect();
        }
    }

    pub fn sync_aliases(&mut self, decoder: Option<&Decode>) {
        let List::Ready(catalog) = &mut self.list else {
            return;
        };
        if catalog.aliases.is_empty() {
            return;
        }
        self.decoder_active = decoder.is_some_and(|decoder| decoder.failure().is_none());
        if catalog.alias_changes(decoder.and_then(Decode::take_alias_changes)) {
            self.generation += 1;
            self.unfiltered = true;
        }
    }

    fn select(&mut self, index: usize) {
        self.selected = Some(index);
    }

    pub fn panel(&mut self, ui: &mut egui::Ui) -> Option<DestinationRequest> {
        if std::mem::take(&mut self.unfiltered) {
            self.filter();
        }
        let catalog = match &self.list {
            List::Ready(catalog) => catalog,
            List::Failed(why) => {
                let why = egui::RichText::new(why).color(ui.visuals().error_fg_color);
                look::band(ui, |ui| ui.add(egui::Label::new(why).wrap()));
                return None;
            }
            _ => {
                look::band(ui, |ui| ui.label("Reading annotations…"));
                return None;
            }
        };
        let mut go = false;
        let mut filter = false;
        let kind = self.kind.clone();
        let kind = kind.as_deref().unwrap_or("All kinds");
        look::band(ui, |ui| {
            ui.horizontal(|ui| {
                let gap = ui.spacing().item_spacing.x;
                let go_wide = 40.0;
                let search =
                    egui::TextEdit::singleline(&mut self.text).hint_text("Search or enter an ID");
                let room = ui.available_width() - go_wide - KINDS - 2.0 * gap;
                let search = ui.add_sized([room, look::TALL], search);
                filter |= search.changed();
                let given = !self.text.trim().is_empty();
                let button = egui::Button::new("Go").min_size([go_wide, look::TALL].into());
                go = (search.lost_focus()
                    && keys::APP.pressed(ui.ctx(), keys::SEARCH, egui::Key::Enter))
                    || ui.add_enabled(given, button).clicked();
                egui::ComboBox::from_id_salt("annotation kind")
                    .width(KINDS)
                    .truncate()
                    .selected_text(kind)
                    .show_ui(ui, |ui| {
                        filter |= ui
                            .selectable_value(&mut self.kind, None, "All kinds")
                            .changed();
                        for kind in &catalog.kinds {
                            filter |= ui
                                .selectable_value(&mut self.kind, Some(kind.to_owned()), kind)
                                .changed();
                        }
                    });
            });
        });
        if go && !self.text.trim().is_empty() {
            return Some(DestinationRequest::Id(self.text.trim().to_owned()));
        }
        if filter {
            self.filter();
        }
        let List::Ready(catalog) = &self.list else {
            return None;
        };
        let (mut pick, mut menu) = (None, None);
        if self.matching.is_empty() {
            look::band(ui, |ui| ui.label("No matching annotations."));
        }
        let height = look::TALL;
        let mut scroll = egui::ScrollArea::vertical();
        if let Some(index) = self.scroll_to.take()
            && let Ok(row) = self
                .matching
                .binary_search_by_key(&catalog.key(index), |&i| catalog.key(i))
        {
            scroll = scroll.vertical_scroll_offset(row as f32 * height);
        }
        let shown = look::rows(ui, |ui| {
            scroll.show_rows(ui, height, self.matching.len(), |ui, rows| {
                for row in rows.clone() {
                    let index = self.matching[row];
                    let entry = &catalog.entries[index];
                    let mut button = egui::Button::selectable(
                        self.selected == Some(index),
                        egui::Atoms::default(),
                    )
                    .left_text(entry.title())
                    .truncate();
                    let mut hover = entry.id.clone();
                    if matches!(entry.target, EntryTarget::Alias { .. }) {
                        if let Some(alias) = entry.decoded() {
                            match alias.look {
                                Look::Current => {}
                                Look::Pending => button = button.right_text("Resolving"),
                                Look::Missing => button = button.right_text("Unavailable"),
                            }
                            hover.push('\n');
                            hover.push_str(&alias.state);
                        } else if self.decoder_active {
                            button = button.right_text("Resolving");
                        } else {
                            button = button.right_text("Decoder inactive");
                        }
                    }
                    let row = ui
                        .add_sized([ui.available_width(), height], button)
                        .on_hover_text(hover);
                    if row.clicked() {
                        pick = Some(index);
                    }
                    let at = match row.secondary_clicked() {
                        true => row.interact_pointer_pos(),
                        false => (row.has_focus()
                            && !keys::APP.taken(ui.ctx(), keys::ANNOTATIONS).is_empty())
                        .then(|| row.rect.left_bottom()),
                    };
                    if let Some(at) = at {
                        let id = entry.id.clone();
                        menu = Some(DestinationRequest::Menu { id, at });
                    }
                }
                rows
            })
        });
        let Some(index) = pick else {
            return menu;
        };
        let destination = catalog.entries[index].destination();
        let row = self
            .matching
            .binary_search_by_key(&catalog.key(index), |&i| catalog.key(i));
        self.select(index);
        if let Ok(row) = row
            && !shown.inner.contains(&row)
        {
            self.scroll_to = Some(index);
            ui.ctx().request_repaint();
        }
        Some(DestinationRequest::Destination(destination))
    }
}

/// The width of the dropdown of the kinds.
const KINDS: f32 = 116.0;
/// The most of the panel's height the left-out list takes; past it, it scrolls.
const LEFT_OUT_HEIGHT: f32 = 64.0;

/// "3 left out of the annotations", the count thousands separated: one form for one and for
/// many, as the list holds later versions' notes as well as annotations.
pub fn left_out_words(n: usize) -> String {
    format!("{} left out of the annotations", format_count(n as i64))
}

/// What `Navigation::selected` gives.
pub struct Selected<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub text: Option<&'a str>,
    pub measure: Option<(&'a Measure, Range<i64>)>,
}

/// What `Navigation::marks` gives.
pub struct Marks {
    pub markers: Arc<[Mark]>,
    /// The aliases, each with its place in the list.
    pub aliases: Vec<(usize, Mark)>,
}

pub enum DestinationRequest {
    Id(String),
    Destination(Destination),
    /// A menu on the annotation `id`, its corner at `at`.
    Menu {
        id: String,
        at: egui::Pos2,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolved_alias_joins_the_time_order_and_leaves_it_when_decoder_rebinds() {
        use escapement_tickwave_egui::view::format::annotations::Annotation;

        let mut catalog = Catalog::default();
        for (index, tick) in [10, 30].into_iter().enumerate() {
            catalog.entries.push(Entry {
                id: index.to_string(),
                title: index.to_string(),
                search: index.to_string(),
                kind: Some("transfer".into()),
                place: index as u64,
                target: EntryTarget::Marker(tick..tick),
                text: None,
                measure: None,
            });
        }
        let citation = "wire/transfer/100";
        catalog.aliases.insert("read".into(), 2);
        catalog.entries.push(Entry {
            id: "read".into(),
            title: "Read".into(),
            search: "read".into(),
            kind: Some("transfer".into()),
            place: 2,
            target: EntryTarget::Alias {
                citation: citation.into(),
                decoded: None,
            },
            text: None,
            measure: None,
        });
        catalog.reindex();
        assert_eq!(catalog.order, [0, 1, 2]);
        let resolved = Aliased {
            place: 2,
            analysis: Some(0),
            anchor: 20,
            look: Look::Current,
            state: "current".into(),
            deriving: false,
            annotation: Annotation {
                id: "read".into(),
                target: Some(citation.into()),
                source: None,
                start: 20,
                end: Some(25),
                channels: vec![],
                kind: Some("transfer".into()),
                label: Some("Read DP".into()),
                text: None,
                paint: None,
                measure: None,
                values: None,
            },
        };
        assert!(catalog.alias_changes(Some(vec![resolved])));
        catalog.sort();
        assert_eq!(catalog.order, [0, 2, 1]);
        assert_eq!(catalog.entries[2].title(), "Read DP");
        assert!(
            matches!(catalog.entries[2].destination(), Destination::Citation(id) if id == citation)
        );
        assert!(catalog.alias_changes(None));
        assert_eq!(catalog.entries[2].title(), "Read");
        catalog.sort();
        assert_eq!(catalog.order, [0, 1, 2]);
    }

    /// A catalog of aliases, each `(id, citation)`, none resolved.
    fn aliases(cited: &[(&str, &str)]) -> Catalog {
        let mut catalog = Catalog::default();
        for (place, &(id, citation)) in cited.iter().enumerate() {
            catalog.aliases.insert(id.into(), place);
            catalog.entries.push(Entry {
                id: id.into(),
                title: id.into(),
                search: id.into(),
                kind: Some("transfer".into()),
                place: place as u64,
                target: EntryTarget::Alias {
                    citation: citation.into(),
                    decoded: None,
                },
                text: None,
                measure: None,
            });
        }
        catalog.reindex();
        catalog
    }

    /// What a decode says of alias `id` citing `citation`, resolved at `start`.
    fn current(id: &str, citation: &str, place: usize, start: i64) -> Aliased {
        use escapement_tickwave_egui::view::format::annotations::Annotation;
        Aliased {
            place,
            analysis: Some(0),
            anchor: start,
            look: Look::Current,
            state: "current".into(),
            deriving: false,
            annotation: Annotation {
                id: id.into(),
                target: Some(citation.into()),
                source: None,
                start,
                end: Some(start + 5),
                channels: vec![],
                kind: Some("transfer".into()),
                label: None,
                text: None,
                paint: None,
                measure: None,
                values: None,
            },
        }
    }

    /// The catalog read again after an edit takes what the decode said of an alias only where
    /// the alias cites what it cited: one whose reference changed, here to an item no decode
    /// holds, waits for the decode bound again rather than keeping the old item's place.
    #[test]
    fn an_alias_whose_reference_changed_is_pending_in_the_catalog_read_again() {
        let mut old = aliases(&[
            ("kept", "wire/transfer/100"),
            ("moved", "wire/transfer/200"),
        ]);
        assert!(old.alias_changes(Some(vec![
            current("kept", "wire/transfer/100", 0, 100),
            current("moved", "wire/transfer/200", 1, 200),
        ])));
        let mut new = aliases(&[
            ("kept", "wire/transfer/100"),
            ("moved", "wire/transfer/999"),
        ]);
        new.carry_aliases(&old);
        let start = |catalog: &Catalog, id: &str| {
            catalog.entries[catalog.aliases[id]]
                .decoded()
                .map(|alias| alias.annotation.start)
        };
        assert_eq!(start(&new, "kept"), Some(100));
        assert_eq!(start(&new, "moved"), None, "pending, not at the old item");
        let marks = new
            .aliases
            .values()
            .filter_map(|&i| new.entries[i].decoded());
        assert_eq!(marks.count(), 1);
        new.sort();
        assert_eq!(new.order, [0, 1], "kept at 100, moved last");
    }
}
