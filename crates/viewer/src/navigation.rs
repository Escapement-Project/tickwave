use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui;
use escapement_tickwave_egui::view::format::{annotations::Citation, model::Ratio};
use escapement_tickwave_egui::view::time::{TimeSpec, parse_time, to_ticks};
use escapement_tickwave_egui::{Aliased, Decode, Look, Viewer};

#[derive(Default)]
pub struct OpenAt {
    pub id: Option<String>,
    pub window: Option<Range<TimeSpec>>,
}

pub fn parse_window(text: &str) -> Result<Range<TimeSpec>, String> {
    text.split_once("..")
        .and_then(|(start, end)| Some(parse_time(start)?..parse_time(end)?))
        .ok_or_else(|| "expected START..END in ticks or with time units, such as 0ms..5ms".into())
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
    aliases: BTreeMap<String, usize>,
    order: Vec<usize>,
    kinds: BTreeMap<Option<String>, Vec<usize>>,
    bound: bool,
}

impl Catalog {
    fn read(viewer: &Viewer) -> Result<Self, String> {
        viewer.recording(|r| {
            r.load_markers().map_err(|why| why.to_string())?;
            let mut catalog = Self::default();
            let mut after = None;
            loop {
                let page = r
                    .try_markers(i64::MIN..i64::MAX, after, 256)
                    .map_err(|why| why.to_string())?;
                for marker in page.entries {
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
                    });
                }
                after = page.next;
                if after.is_none() {
                    break;
                }
            }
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
                });
            }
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
        for &index in &self.order {
            let entry = &self.entries[index];
            let same_kind = self
                .kinds
                .entry(entry.kind().map(str::to_owned))
                .or_default();
            if entry.start().is_some() {
                same_kind.push(index);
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
            self.reindex();
        }
        order_changed || title_changed
    }
}

pub enum Destination {
    Marker(Range<i64>),
    Citation(String),
}

#[derive(Default)]
enum List {
    #[default]
    Idle,
    Loading(Receiver<Result<Catalog, String>>),
    Ready(Catalog),
    Failed(String),
}

#[derive(Default)]
pub struct Navigation {
    pub open: bool,
    list: List,
    text: String,
    kind: Option<String>,
    matching: Vec<usize>,
    selected: Option<usize>,
    scroll_to: Option<usize>,
    decoder_active: bool,
}

impl Navigation {
    pub fn selected_id(&self) -> Option<String> {
        let List::Ready(catalog) = &self.list else {
            return None;
        };
        Some(catalog.entries.get(self.selected?)?.id.clone())
    }
    pub fn load(&mut self, ctx: &egui::Context, viewer: Arc<Viewer>) {
        if !matches!(self.list, List::Idle) {
            return;
        }
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        self.list = match std::thread::Builder::new()
            .name("tickwave annotations".into())
            .spawn(move || {
                let _ = send.send(Catalog::read(&viewer));
                ctx.request_repaint();
            }) {
            Ok(_) => List::Loading(receive),
            Err(error) => List::Failed(error.to_string()),
        };
    }

    pub fn poll(&mut self) {
        let List::Loading(receive) = &self.list else {
            return;
        };
        let result = match receive.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The annotation reader stopped.".into()),
        };
        self.list = match result {
            Ok(catalog) => List::Ready(catalog),
            Err(problem) => List::Failed(problem),
        };
        self.filter();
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
        if let List::Ready(catalog) = &self.list {
            let needle = self.text.trim().to_lowercase();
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
            self.filter();
        }
    }

    fn select(&mut self, index: usize) {
        self.selected = Some(index);
    }

    pub fn panel(&mut self, ui: &mut egui::Ui, visible: &Range<i64>) -> Option<DestinationRequest> {
        let catalog = match &self.list {
            List::Ready(catalog) => catalog,
            List::Failed(why) => {
                ui.colored_label(ui.visuals().error_fg_color, why);
                return None;
            }
            _ => {
                ui.label("Reading annotations…");
                return None;
            }
        };
        let mut go = false;
        let mut filter = false;
        ui.horizontal(|ui| {
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.text)
                    .desired_width(200.0)
                    .hint_text("Search or enter an ID"),
            );
            filter |= search.changed();
            go = (search.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)))
                || ui
                    .add_enabled(!self.text.trim().is_empty(), egui::Button::new("Go"))
                    .clicked();
            egui::ComboBox::from_id_salt("annotation kind")
                .width(100.0)
                .selected_text(self.kind.as_deref().unwrap_or("All kinds"))
                .show_ui(ui, |ui| {
                    filter |= ui
                        .selectable_value(&mut self.kind, None, "All kinds")
                        .changed();
                    for kind in catalog.kinds.keys().flatten() {
                        filter |= ui
                            .selectable_value(&mut self.kind, Some(kind.to_owned()), kind)
                            .changed();
                    }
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
        let current = self.selected.filter(|&index| {
            self.kind
                .as_deref()
                .is_none_or(|kind| catalog.entries[index].kind() == Some(kind))
        });
        let (previous, next) = neighbors(catalog, &self.matching, current, visible);
        let mut pick = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(previous.is_some(), egui::Button::new("Previous"))
                .clicked()
            {
                pick = previous;
            }
            if ui
                .add_enabled(next.is_some(), egui::Button::new("Next"))
                .clicked()
            {
                pick = next;
            }
        });
        if self.matching.is_empty() {
            ui.label("No matching annotations.");
        }
        let height = ui.spacing().interact_size.y;
        let mut scroll = egui::ScrollArea::vertical();
        if let Some(index) = self.scroll_to.take()
            && let Ok(row) = self
                .matching
                .binary_search_by_key(&catalog.key(index), |&i| catalog.key(i))
        {
            scroll =
                scroll.vertical_scroll_offset(row as f32 * (height + ui.spacing().item_spacing.y));
        }
        let shown = scroll.show_rows(ui, height, self.matching.len(), |ui, rows| {
            for row in rows.clone() {
                let index = self.matching[row];
                let entry = &catalog.entries[index];
                let mut button =
                    egui::Button::selectable(self.selected == Some(index), egui::Atoms::default())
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
                if ui
                    .add_sized([ui.available_width(), height], button)
                    .on_hover_text(hover)
                    .clicked()
                {
                    pick = Some(index);
                }
            }
            rows
        });
        let index = pick?;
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

pub enum DestinationRequest {
    Id(String),
    Destination(Destination),
}

fn neighbors(
    catalog: &Catalog,
    matching: &[usize],
    current: Option<usize>,
    visible: &Range<i64>,
) -> (Option<usize>, Option<usize>) {
    if let Some(current) = current.filter(|&index| catalog.entries[index].start().is_some()) {
        let kind = catalog.entries[current].kind().map(str::to_owned);
        let same_kind = &catalog.kinds[&kind];
        let split = same_kind.partition_point(|&index| catalog.key(index) < catalog.key(current));
        return (
            split.checked_sub(1).map(|p| same_kind[p]),
            same_kind.get(split + 1).copied(),
        );
    }
    let matching = &matching[..matching.partition_point(|&i| catalog.entries[i].start().is_some())];
    let at = |&index: &usize| catalog.key(index).0;
    let previous = matching.partition_point(|i| at(i) < visible.end);
    let next = matching.partition_point(|i| at(i) < visible.start);
    (
        previous
            .checked_sub(1)
            .map(|p| matching[p])
            .or_else(|| matching.first().copied()),
        matching
            .get(next)
            .copied()
            .or_else(|| matching.last().copied()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_through_the_selected_kind_and_keeps_equal_ticks_in_order() {
        let mut catalog = Catalog::default();
        for (i, (kind, tick)) in [("read", 20), ("write", 20), ("read", 20), ("read", 90)]
            .into_iter()
            .enumerate()
        {
            let kind = Some(kind.to_owned());
            catalog.entries.push(Entry {
                id: i.to_string(),
                title: i.to_string(),
                search: i.to_string(),
                kind,
                place: i as u64,
                target: EntryTarget::Marker(tick..tick),
            });
        }
        catalog.reindex();
        let all = [0, 1, 2, 3];
        assert_eq!(
            neighbors(&catalog, &all, None, &(30..45)),
            (Some(2), Some(3))
        );
        assert_eq!(
            neighbors(&catalog, &all, Some(0), &(0..100)),
            (None, Some(2))
        );
        assert_eq!(
            neighbors(&catalog, &[2], Some(2), &(0..100)),
            (Some(0), Some(3))
        );
        assert_eq!(
            neighbors(&catalog, &all, Some(3), &(0..100)),
            (Some(2), None)
        );
    }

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
        });
        catalog.reindex();
        assert_eq!(catalog.order, [0, 1, 2]);
        assert_eq!(
            neighbors(&catalog, &catalog.order, Some(0), &(0..50)),
            (None, Some(1))
        );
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
        assert_eq!(catalog.order, [0, 2, 1]);
        assert_eq!(catalog.entries[2].title(), "Read DP");
        assert_eq!(
            neighbors(&catalog, &catalog.order, Some(0), &(0..50)),
            (None, Some(2))
        );
        assert_eq!(
            neighbors(&catalog, &catalog.order, Some(2), &(0..50)),
            (Some(0), Some(1))
        );
        assert!(
            matches!(catalog.entries[2].destination(), Destination::Citation(id) if id == citation)
        );
        assert!(catalog.alias_changes(None));
        assert_eq!(catalog.entries[2].title(), "Read");
        assert_eq!(catalog.order, [0, 1, 2]);
    }
}
