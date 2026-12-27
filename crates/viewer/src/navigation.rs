use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{self, vec2};
use escapement_tickwave_desktop::{Pending, Stopped};
use escapement_tickwave_egui::view::format::annotations::{Citation, Measure};
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::readouts::{format_count, format_interval};
use escapement_tickwave_egui::view::time::{TimeSpec, parse_span, to_ticks};
use escapement_tickwave_egui::{Aliased, Decode, Look, Palette, Viewer};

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
    channels: Vec<String>,
    /// The ticks it is drawn moved by, with its one channel.
    moved: i64,
    /// Where it comes from, or what it names or is named by.
    from: Vec<(&'static str, String)>,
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
        self.title_by(self.decoded())
    }

    /// Its title where `alias` is what the decode says of it.
    fn title_by<'a>(&'a self, alias: Option<&'a Aliased>) -> &'a str {
        alias
            .and_then(|alias| alias.annotation.label.as_deref())
            .filter(|label| !label.is_empty())
            .unwrap_or(&self.title)
    }

    fn kind(&self) -> Option<&str> {
        self.kind_by(self.decoded())
    }

    fn kind_by<'a>(&'a self, alias: Option<&'a Aliased>) -> Option<&'a str> {
        alias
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

    /// Where it is drawn: a point where it has no end. None for an alias whose item isn't there.
    fn drawn(&self) -> Option<Range<i64>> {
        match &self.target {
            EntryTarget::Marker(span) => {
                let to = |t: i64| t.saturating_add(self.moved);
                Some(to(span.start)..to(span.end))
            }
            EntryTarget::Alias { .. } => (self.decoded())
                .filter(|alias| alias.look == Look::Current)
                .map(|alias| {
                    let start = alias.annotation.start;
                    start..alias.annotation.end.unwrap_or(start)
                }),
        }
    }

    fn start(&self) -> Option<i64> {
        self.drawn().map(|span| span.start)
    }

    /// Its times to the last digit of `step`, at timebase `tb`: "a to b", or a point's.
    fn times(&self, (tb, step): Tick) -> String {
        let time = |t| format_interval(t, tb, step);
        match self.drawn() {
            Some(span) if span.is_empty() => time(span.start),
            Some(span) => format!("{} to {}", time(span.start), time(span.end)),
            None => String::new(),
        }
    }

    /// What its row says under its title: its kind and its times.
    fn under(&self, tick: Tick) -> String {
        let times = self.times(tick);
        let says = [self.kind().unwrap_or_default(), &times];
        let says: Vec<&str> = says.into_iter().filter(|s| !s.is_empty()).collect();
        says.join(" · ")
    }

    fn channels(&self) -> &[String] {
        self.decoded()
            .map_or(&self.channels, |alias| &alias.annotation.channels)
    }

    /// What keeps an alias's item from being shown, where something does: `active` where a decoder
    /// runs.
    fn waits(&self, active: bool) -> &'static str {
        match (&self.target, self.decoded().map(|alias| alias.look)) {
            (EntryTarget::Marker(_), _) | (_, Some(Look::Current)) => "",
            (_, Some(Look::Missing)) => "Unavailable",
            (_, None) if !active => "Decoder inactive",
            (_, Some(Look::Pending) | None) => "Resolving",
        }
    }

    fn destination(&self) -> Destination {
        match &self.target {
            EntryTarget::Marker(_) => Destination::Marker(self.drawn().unwrap_or_default()),
            EntryTarget::Alias { citation, .. } => Destination::Citation(citation.clone()),
        }
    }

    fn update_alias(&mut self, update: Option<Aliased>) -> (bool, bool) {
        if self.decoded() == update.as_ref() {
            return (false, false);
        }
        let next = update.as_ref();
        let start = next
            .filter(|alias| alias.look == Look::Current)
            .map(|alias| alias.annotation.start);
        let order_changed = self.start() != start || self.kind() != self.kind_by(next);
        let title_changed = self.title() != self.title_by(next);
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
    /// The entries' ids, where some were left out.
    ids: HashSet<String>,
    aliases: BTreeMap<String, usize>,
    order: Vec<usize>,
    kinds: BTreeSet<String>,
    bound: bool,
    /// `order` and `kinds` hold for the entries as they stand: an alias's change leaves them
    /// until the panel next reads them.
    sorted: bool,
}

/// A catalog being read on a worker.
struct Reading(Pending<Result<Catalog, String>>);

impl Reading {
    /// Starts to read the annotations that the recordings of the viewers `from` have.
    fn start(ctx: &egui::Context, from: Vec<Arc<Viewer>>) -> std::io::Result<Self> {
        Pending::spawn(ctx, "tickwave annotations", move || Catalog::read(&from)).map(Self)
    }

    fn poll(&self) -> Option<Result<Catalog, String>> {
        let stopped = |Stopped| Err("The annotation reader stopped.".into());
        Some(self.0.poll()?.unwrap_or_else(stopped))
    }
}

impl Catalog {
    /// The annotations that the recordings of the viewers `from` have, one's after another's.
    fn read(from: &[Arc<Viewer>]) -> Result<Self, String> {
        let mut catalog = Self::default();
        let mut marks = vec![];
        for viewer in from {
            catalog.take(viewer, &mut marks)?;
        }
        marks.sort_by_key(|(place, _)| *place);
        catalog.marks = marks.into_iter().map(|(_, m)| m).collect();
        if !catalog.left_out.is_empty() {
            catalog.ids = catalog.entries.iter().map(|e| e.id.clone()).collect();
        }
        catalog.reindex();
        Ok(catalog)
    }

    /// Takes in the annotations of `viewer`'s recording after those it has, and each as the stepper
    /// has it, by its place, into `marks`.
    fn take(&mut self, viewer: &Viewer, marks: &mut Vec<(u64, Mark)>) -> Result<(), String> {
        #[cfg(test)]
        crate::testing::gate(viewer, "catalog");
        let before = self.entries.len();
        let first = self.entries.iter().map(|e| e.place + 1).max();
        let first = first.unwrap_or(0);
        viewer.recording(|r| {
            r.load_markers().map_err(|why| why.to_string())?;
            let mut named: HashMap<String, String> = HashMap::new();
            let mut after = None;
            loop {
                let page = r
                    .try_markers(i64::MIN..i64::MAX, after, 256)
                    .map_err(|why| why.to_string())?;
                for marker in page.entries {
                    let place = first + marker.cursor.arrival;
                    marks.push((place, Mark::from(&marker.annotation)));
                    let a = marker.annotation;
                    let title = a
                        .label
                        .filter(|label| !label.is_empty())
                        .unwrap_or_else(|| a.id.clone());
                    if let Some(target) = &a.target {
                        named.entry(target.clone()).or_insert_with(|| a.id.clone());
                    }
                    let from = [("From", a.source), ("Names", a.target)];
                    self.entries.push(Entry {
                        search: format!("{} {title}", a.id).to_lowercase(),
                        title,
                        id: a.id,
                        kind: a.kind,
                        place,
                        target: EntryTarget::Marker(a.start..a.end.unwrap_or(a.start)),
                        channels: a.channels,
                        moved: 0,
                        from: (from.into_iter())
                            .filter_map(|(what, of)| Some((what, of?)))
                            .collect(),
                        text: a.text,
                        measure: a.measure.zip(a.end).map(|(m, end)| (m, a.start..end)),
                    });
                }
                after = page.next;
                if after.is_none() {
                    break;
                }
            }
            for entry in &mut self.entries[before..] {
                if let Some(id) = named.remove(&entry.id) {
                    entry.from.push(("Named", id));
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
                self.aliases.insert(alias.id.clone(), self.entries.len());
                self.entries.push(Entry {
                    search: format!("{} {title} {}", alias.id, alias.citation).to_lowercase(),
                    title,
                    id: alias.id,
                    kind,
                    place: first + place as u64,
                    from: vec![("Names", alias.citation.clone())],
                    target: EntryTarget::Alias {
                        citation: alias.citation,
                        decoded: None,
                    },
                    channels: Vec::new(),
                    moved: 0,
                    text: alias.text,
                    measure: None,
                });
            }
            self.left_out.extend_from_slice(r.markers_left_out());
            Ok(())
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

    /// A note on one channel is drawn moved with it.
    fn take_moves(&mut self, moves: &[(String, i64)]) {
        for entry in &mut self.entries {
            let moved = match entry.channels.as_slice() {
                [one] => (moves.iter()).find_map(|(channel, by)| (channel == one).then_some(*by)),
                _ => None,
            };
            entry.moved = moved.unwrap_or(0);
        }
        self.sorted = false;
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

pub const READING: &str = "Reading annotations…";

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
    Loading(Reading),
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
    next: Option<Reading>,
    /// Counts each change to what `marks` gives: the catalog read, an alias resolved or let go.
    generation: u64,
    text: String,
    kind: Option<String>,
    matching: Vec<usize>,
    selected: Option<usize>,
    /// One selected that the catalog hasn't yet: selected as it lands.
    awaited: Option<String>,
    /// The row to bring into sight once the list is drawn, where it doesn't show it.
    scroll_to: Option<usize>,
    /// How far the list was scrolled as it last drew.
    offset: f32,
    decoder_active: bool,
    /// Each moved channel's move, by its name.
    moves: Vec<(String, i64)>,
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

    /// Reads the annotations that the recordings of the viewers `from` have, on a worker.
    pub fn load(&mut self, ctx: &egui::Context, from: Vec<Arc<Viewer>>) {
        if !matches!(self.list, List::Idle) {
            return;
        }
        self.list = match Reading::start(ctx, from) {
            Ok(reading) => List::Loading(reading),
            Err(error) => List::Failed(error.to_string()),
        };
    }

    pub fn poll(&mut self) {
        if let List::Loading(reading) = &self.list {
            let Some(result) = reading.poll() else { return };
            self.list = match result {
                Ok(catalog) => List::Ready(catalog),
                Err(problem) => List::Failed(problem),
            };
            self.landed();
        }
        let Some(result) = self.next.as_ref().and_then(Reading::poll) else {
            return;
        };
        self.next = None;
        let selected = self.selected_id();
        self.list = match (result, std::mem::take(&mut self.list)) {
            (Ok(mut catalog), List::Ready(old)) => {
                catalog.carry_aliases(&old);
                List::Ready(catalog)
            }
            (Ok(catalog), _) => List::Ready(catalog),
            (Err(problem), _) => List::Failed(problem),
        };
        (self.selected, self.scroll_to) = (None, None);
        self.landed();
        // By id, the list left where the reader has it: it may be turned away from the row.
        if self.selected.is_none()
            && let Some(id) = selected
        {
            self.selected = self.place(&id);
        }
    }

    fn landed(&mut self) {
        self.generation += 1;
        if let List::Ready(catalog) = &mut self.list
            && !self.moves.is_empty()
        {
            catalog.take_moves(&self.moves);
        }
        self.filter();
        if let Some(id) = &self.awaited
            && let Some(place) = self.place(id)
        {
            self.awaited = None;
            (self.selected, self.scroll_to) = (Some(place), Some(place));
        }
    }

    fn place(&self, id: &str) -> Option<usize> {
        self.catalog()?.entries.iter().position(|e| e.id == id)
    }

    /// The capture's shape changed: each moved channel's move, by its name. The list says where the
    /// notes are now drawn, and goes there.
    pub fn shaped(&mut self, moves: &[(String, i64)]) {
        if self.moves == moves {
            return;
        }
        self.moves = moves.to_vec();
        if let List::Ready(catalog) = &mut self.list {
            catalog.take_moves(moves);
            self.unfiltered = true;
        }
    }

    /// Reads the catalog again, as `load` does, the recording's annotations having changed. The
    /// panel and the stepper keep the one they have until it lands; the panel keeps its search,
    /// its kind and its selection, by id.
    pub fn reload(&mut self, ctx: &egui::Context, from: Vec<Arc<Viewer>>) {
        if matches!(self.list, List::Idle | List::Loading(_)) {
            self.list = List::Idle;
            self.load(ctx, from);
            return;
        }
        self.next = Reading::start(ctx, from).ok();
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

    /// Which of `ids` reading the markers left out. One selected as it was written, which the
    /// catalog hasn't yet, isn't.
    pub fn unlisted<'a>(&self, ids: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
        match self.catalog() {
            Some(catalog) if !catalog.left_out.is_empty() => ids
                .filter(|&id| !catalog.ids.contains(id) && self.awaited.as_deref() != Some(id))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The annotation picked in the panel, shown by the stepper or clicked in the lane, its times
    /// as the list has them.
    pub fn selected(&self, tick: Tick) -> Option<Selected<'_>> {
        let entry = self.catalog()?.entries.get(self.selected?)?;
        Some(Selected {
            id: &entry.id,
            title: entry.title(),
            times: match entry.waits(self.decoder_active) {
                "" => entry.times(tick),
                waits => waits.to_owned(),
            },
            channels: entry.channels(),
            kind: entry.kind(),
            from: &entry.from,
            text: entry.text(),
            measure: entry.measure(),
            at: entry.destination(),
        })
    }

    /// Where annotation `id` is, to go to.
    pub fn destination(&self, id: &str) -> Option<Destination> {
        let entry = (self.catalog()?.entries.iter()).find(|e| e.id == id)?;
        Some(entry.destination())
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

    /// Selects the annotation `id` in the panel's list, and brings its row into view. Where the
    /// list has none of that id, none is selected until it does.
    pub fn select_id(&mut self, id: &str) {
        self.selected = self.place(id);
        self.awaited = self.selected.is_none().then(|| id.to_owned());
        self.scroll_to = self.selected;
    }

    /// Whether the list is read, or read again: one selected that it hasn't may come with it.
    pub fn reading(&self) -> bool {
        self.next.is_some() || matches!(self.list, List::Idle | List::Loading(_))
    }

    pub fn unselect(&mut self) {
        (self.selected, self.awaited) = (None, None);
    }

    /// Where the row of annotation `id` is in the list, how far that is scrolled, and what the row
    /// says: its title, and under it.
    #[cfg(test)]
    pub fn row(&self, id: &str, tick: Tick) -> Option<(f32, f32, [String; 2])> {
        let index = self.place(id)?;
        let row = self.matching.iter().position(|&i| i == index)?;
        let entry = &self.catalog()?.entries[index];
        let under = [&entry.under(tick), entry.waits(self.decoder_active)].join(" ");
        let says = [entry.title(), under.trim()].map(|s| s.replace('\u{a0}', " "));
        Some((row as f32 * ROW, self.offset, says))
    }

    /// The left-out list at the head of the panel, its height bounded, and at its right what `add`
    /// lays out.
    pub fn left_out_ui(&self, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
        let left = self.left_out();
        if left.is_empty() {
            return;
        }
        look::band(ui, |ui| {
            let says = format!("{}:", left_out_words(left.len()));
            look::ends(ui, egui::RichText::new(says), None, add);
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
            (self.selected, self.awaited) = (Some(index), None);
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

    pub fn chosen(&self) -> bool {
        self.selected.is_some()
    }

    /// Whether the catalog is read and holds no annotation.
    pub fn is_empty(&self) -> bool {
        self.catalog()
            .is_some_and(|catalog| catalog.entries.is_empty())
    }

    /// The row the list is looked through with: the search box with its Go, and the kinds. The id
    /// Go was pressed for.
    pub fn search(&mut self, ui: &mut egui::Ui) -> Option<String> {
        let (mut go, mut filter) = (false, std::mem::take(&mut self.unfiltered));
        let ready = self.catalog().is_some();
        ui.add_enabled_ui(ready, |ui| {
            look::band(ui, |ui| {
                ui.horizontal(|ui| {
                    let gap = ui.spacing().item_spacing.x;
                    let go_wide = 40.0;
                    let search = egui::TextEdit::singleline(&mut self.text)
                        .hint_text("Search or enter an ID");
                    let room = ui.available_width() - go_wide - KINDS - 2.0 * gap;
                    let search = ui.add_sized([room, look::TALL], search);
                    filter |= search.changed();
                    let given = !self.text.trim().is_empty();
                    let button = egui::Button::new("Go").min_size([go_wide, look::TALL].into());
                    go = (search.lost_focus()
                        && keys::APP.pressed(ui.ctx(), keys::SEARCH, egui::Key::Enter))
                        || ui.add_enabled(given, button).clicked();
                    let shown = self.kind.clone();
                    egui::ComboBox::from_id_salt("annotation kind")
                        .width(KINDS)
                        .truncate()
                        .selected_text(shown.as_deref().unwrap_or("All kinds"))
                        .show_ui(ui, |ui| {
                            let kinds = match &self.list {
                                List::Ready(catalog) => &catalog.kinds,
                                _ => &BTreeSet::new(),
                            };
                            let kinds = (kinds.iter()).map(|kind| (Some(kind), kind.as_str()));
                            for (kind, words) in [(None, "All kinds")].into_iter().chain(kinds) {
                                filter |= ui
                                    .selectable_value(&mut self.kind, kind.cloned(), words)
                                    .changed();
                            }
                        });
                });
            });
        });
        if filter {
            self.filter();
        }
        (go && !self.text.trim().is_empty()).then(|| self.text.trim().to_owned())
    }

    /// The list, in what is left of `ui`: two lines a row, its title, then its kind and its times.
    /// What was asked of it.
    pub fn rows(&mut self, ui: &mut egui::Ui, palette: &Palette, tick: Tick) -> Option<Asked> {
        let says = |ui: &mut egui::Ui, words: &str| {
            look::band(ui, |ui| ui.weak(words));
        };
        let catalog = match &self.list {
            List::Ready(catalog) => catalog,
            List::Failed(why) => {
                let why = egui::RichText::new(why).color(ui.visuals().error_fg_color);
                look::band(ui, |ui| ui.add(egui::Label::new(why).wrap()));
                return None;
            }
            _ => {
                says(ui, READING);
                return None;
            }
        };
        if self.matching.is_empty() {
            let none = catalog.entries.is_empty();
            says(
                ui,
                ["No matching annotations.", "No annotations yet."][usize::from(none)],
            );
            return None;
        }
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("the annotations")
            .auto_shrink([false, false]);
        if let Some(index) = self.scroll_to.take()
            && let Ok(row) = self
                .matching
                .binary_search_by_key(&catalog.key(index), |&i| catalog.key(i))
        {
            let (top, room) = (row as f32 * ROW, ui.available_height());
            if top < self.offset || top + ROW > self.offset + room {
                scroll = scroll.vertical_scroll_offset((top - (room - ROW) / 2.0).max(0.0));
            }
        }
        let mut asked = None;
        let shown = scroll.show_rows(ui, ROW, self.matching.len(), |ui, rows| {
            for &index in &self.matching[rows] {
                let entry = &catalog.entries[index];
                let on = self.selected == Some(index);
                let waits = entry.waits(self.decoder_active);
                let row = row(ui, palette, entry, (waits, tick), on);
                let id = || entry.id.clone();
                if row.clicked() {
                    row.request_focus();
                    asked = Some(Asked::Show(id()));
                }
                let key =
                    |press| row.has_focus() && keys::APP.take(ui.ctx(), keys::ANNOTATIONS, press);
                if row.secondary_clicked()
                    && let Some(at) = row.interact_pointer_pos()
                {
                    asked = Some(Asked::Menu(id(), at));
                } else if keys::ITS_MENU.iter().any(|&press| key(press)) {
                    asked = Some(Asked::Menu(id(), row.rect.left_bottom()));
                }
                for (press, up) in [(keys::UP, true), (keys::DOWN, false)] {
                    if key(press) {
                        asked = Some(Asked::Move { id: id(), up });
                    }
                }
                row.on_hover_ui(|ui| {
                    ui.label(&entry.id);
                    for (what, of) in &entry.from {
                        ui.label(format!("{what} {of}"));
                    }
                    if let Some(alias) = entry.decoded() {
                        ui.label(&alias.state);
                    }
                });
            }
        });
        self.offset = shown.state.clamped_offset().y;
        asked
    }
}

/// A row of the list, filled with ink where it is `on`: `entry`'s title, and at its right what it
/// `waits` for; under them its kind and its times.
fn row(
    ui: &mut egui::Ui,
    palette: &Palette,
    entry: &Entry,
    (waits, tick): (&str, Tick),
    on: bool,
) -> egui::Response {
    let size = vec2(ui.available_width(), ROW);
    let (at, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let under = entry.under(tick);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, entry.title())
    });
    ui.ctx().accesskit_node_builder(response.id, |node| {
        let says = [under.as_str(), waits].join(" ");
        node.set_description(says.trim());
    });
    let painter = ui.painter();
    let ground = ui.visuals().panel_fill;
    let (ink, quiet) = match on {
        true => (ground, ground),
        false => (palette.ink, palette.ink_2),
    };
    if on {
        painter.rect_filled(at, 0.0, palette.ink);
    } else {
        if response.hovered() || response.has_focus() {
            painter.rect_filled(at, 0.0, palette.wash);
        }
        let faint = egui::Stroke::new(1.0, palette.hair.gamma_multiply(0.6));
        painter.hline(at.x_range(), at.bottom() - 0.5, faint);
    }
    let inside = at.shrink2(vec2(f32::from(look::SIDES), 7.0));
    let line = |text: egui::RichText, colour, room: f32| {
        egui::WidgetText::from(text.color(colour)).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            room,
            egui::TextStyle::Body,
        )
    };
    let mut room = inside.width();
    if !waits.is_empty() {
        let waits = line(look::quiet(ui, waits), quiet, room);
        let from = inside.right_top() - vec2(waits.size().x, 0.0);
        room -= waits.size().x + 8.0;
        painter.galley(from, waits, quiet);
    }
    let title = line(egui::RichText::new(entry.title()), ink, room.max(0.0));
    painter.galley(inside.left_top(), title, ink);
    let under = line(look::quiet(ui, under), quiet, inside.width());
    let from = inside.left_bottom() - vec2(0.0, under.size().y);
    painter.galley(from, under, quiet);
    response
}

/// The timebase times are given at, and the finest source's tick, their last digit.
pub type Tick = (Ratio, Ratio);

/// The height of the list's rows.
const ROW: f32 = 50.0;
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
    /// Its times, or what keeps an alias's item from having any.
    pub times: String,
    pub channels: &'a [String],
    pub kind: Option<&'a str>,
    pub from: &'a [(&'static str, String)],
    pub text: Option<&'a str>,
    pub measure: Option<(&'a Measure, Range<i64>)>,
    pub at: Destination,
}

/// What `Navigation::marks` gives.
pub struct Marks {
    pub markers: Arc<[Mark]>,
    /// The aliases, each with its place in the list.
    pub aliases: Vec<(usize, Mark)>,
}

/// What was asked of the list, of the annotation of an id.
pub enum Asked {
    Show(String),
    /// Its menu, the corner of that there.
    Menu(String, egui::Pos2),
    /// Moved before the one above it in the file, or after the one below.
    Move {
        id: String,
        up: bool,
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
                channels: Vec::new(),
                moved: 0,
                from: Vec::new(),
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
            channels: Vec::new(),
            moved: 0,
            from: Vec::new(),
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
                channels: Vec::new(),
                moved: 0,
                from: Vec::new(),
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
