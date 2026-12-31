use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use eframe::egui;
use escapement_tickwave_desktop::{Pending, Stopped};
use escapement_tickwave_egui::shelf::{By, Note};
use escapement_tickwave_egui::view::format::annotations::{Citation, Measure};
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::notes::text;
use escapement_tickwave_egui::view::readouts::format_interval;
use escapement_tickwave_egui::view::time::{TimeSpec, parse_span, parse_time, to_ticks};
use escapement_tickwave_egui::{Aliased, Decode, Look, NoteMoves, Viewer};
use escapement_tickwave_import::sidecar::is_agents;
use escapement_tickwave_words::{Marked, tr, tr_mark};

#[derive(Clone, Debug, Default)]
pub struct OpenAt {
    pub id: Option<String>,
    pub window: Option<Range<TimeSpec>>,
    /// Cursors A and B, or A alone.
    pub cursors: Vec<TimeSpec>,
    /// The persistence view to show, by its table's id (`--persistence`).
    pub persistence: Option<String>,
}

impl OpenAt {
    /// It says where in the recording to open.
    pub fn aims(&self) -> bool {
        let Self {
            id,
            window,
            cursors,
            persistence,
        } = self;
        id.is_some() || window.is_some() || !cursors.is_empty() || persistence.is_some()
    }
}

pub fn parse_window(text: &str) -> Result<Range<TimeSpec>, String> {
    parse_span(text).ok_or_else(|| {
        "expected START..END, both in ticks or both with a unit, such as 0ms..5ms".into()
    })
}

/// Reads a cursor's time.
pub fn parse_cursor(text: &str) -> Result<TimeSpec, String> {
    parse_time(text).ok_or_else(|| "expected a time, in ticks or with a unit, such as 8.6ms".into())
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
        _ => Err(tr!("The requested window must increase and stay within the tick range.").into()),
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

/// What a card calls the program that wrote an annotation, what it names, and what names it.
const WRITER: Marked = tr_mark!("written by");
const NAMES: Marked = tr_mark!("names");
const NAMED: Marked = tr_mark!("named by");

struct Entry {
    id: String,
    title: String,
    kind: Option<String>,
    place: u64,
    target: EntryTarget,
    channels: Vec<String>,
    /// The ticks it is drawn moved by, with its channels.
    moved: i64,
    /// The program that wrote it, where one did, and what it names or is named by, as its card
    /// says it.
    about: Vec<(Marked, String)>,
    text: Option<String>,
    /// A span's measure, and the span: an alias's comes with its item.
    measure: Option<(Measure, Range<i64>)>,
    /// The figures it states of its own: an alias's item's come with that.
    values: Option<BTreeMap<String, String>>,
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

    fn values(&self) -> Option<&BTreeMap<String, String>> {
        (self.decoded())
            .and_then(|alias| alias.annotation.values.as_ref())
            .or(self.values.as_ref())
    }

    fn measure(&self) -> Option<(&Measure, Range<i64>)> {
        match self.decoded() {
            Some(alias) if alias.look == Look::Current => {
                let a = &alias.annotation;
                Some((a.measure.as_ref()?, a.start..a.end?))
            }
            Some(_) => None,
            None => (self.measure.as_ref()).map(|(m, span)| (m, self.to_drawn(span))),
        }
    }

    /// Where it is drawn: a point where it has no end. None for an alias whose item isn't there.
    fn drawn(&self) -> Option<Range<i64>> {
        match &self.target {
            EntryTarget::Marker(span) => Some(self.to_drawn(span)),
            EntryTarget::Alias { .. } => (self.decoded())
                .filter(|alias| alias.look == Look::Current)
                .map(|alias| {
                    let start = alias.annotation.start;
                    start..alias.annotation.end.unwrap_or(start)
                }),
        }
    }

    /// `span` of the recording as its file has it, moved as this is drawn.
    fn to_drawn(&self, span: &Range<i64>) -> Range<i64> {
        span.start.saturating_add(self.moved)..span.end.saturating_add(self.moved)
    }

    fn start(&self) -> Option<i64> {
        self.drawn().map(|span| span.start)
    }

    /// When it starts and how long it lasts, a point no time, to the last digit of `step` at
    /// timebase `tb`.
    fn when(&self, (tb, step): Tick) -> (String, Option<String>) {
        let time = |t| format_interval(t, tb, step);
        let span = self.drawn().unwrap_or_default();
        let long = span.end.saturating_sub(span.start);
        (time(span.start), (long > 0).then(|| time(long)))
    }

    /// Another annotation names it, and stands for it.
    fn named(&self) -> bool {
        self.about.iter().any(|(what, _)| *what == NAMED)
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
            (_, Some(Look::Missing)) => tr!("Unavailable"),
            (_, None) if !active => tr!("Decoder inactive"),
            (_, Some(Look::Pending) | None) => tr!("Resolving"),
        }
    }

    fn destination(&self) -> Destination {
        match &self.target {
            EntryTarget::Marker(_) => Destination::Marker(self.drawn().unwrap_or_default()),
            EntryTarget::Alias { citation, .. } => Destination::Citation(citation.clone()),
        }
    }

    /// Its row in a list, which a find looks through by its id, its words and what it cites too.
    fn note(&self) -> Note {
        let looks = [
            Some(&*self.id),
            Some(self.title()),
            self.kind(),
            self.text(),
            self.citation(),
        ];
        let looks: Vec<&str> = looks.into_iter().flatten().collect();
        Note {
            id: Some(egui::Id::unique(&self.id)),
            words: self.title().to_owned(),
            searched: looks.join(" "),
            kind: self.kind().map(str::to_owned),
            at: self.drawn(),
            named: self.named(),
            names: self.citation().map(str::to_owned),
        }
    }

    /// Whether its place in time changed, then whether anything a list has of it did.
    fn update_alias(&mut self, update: Option<Aliased>) -> (bool, bool) {
        if self.decoded() == update.as_ref() {
            return (false, false);
        }
        let (start, was) = (self.start(), self.note());
        if let EntryTarget::Alias { decoded, .. } = &mut self.target {
            *decoded = update.map(Box::new);
        }
        (start != self.start(), was != self.note())
    }
}

#[derive(Default)]
struct Catalog {
    entries: Vec<Entry>,
    /// The annotations reading the markers left out, each with why (`markers_left_out`).
    left_out: Vec<String>,
    /// The entries' ids, where some were left out.
    ids: HashSet<String>,
    aliases: BTreeMap<String, usize>,
    /// The entries in order of time, those that wait last.
    order: Vec<usize>,
    bound: bool,
    /// `order` holds for the entries as they stand.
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
        let stopped = |Stopped| Err(tr!("The annotation reader stopped.").into());
        Some(self.0.poll()?.unwrap_or_else(stopped))
    }
}

impl Catalog {
    /// The annotations that the recordings of the viewers `from` have, one's after another's.
    fn read(from: &[Arc<Viewer>]) -> Result<Self, String> {
        let mut catalog = Self::default();
        for viewer in from {
            catalog.take(viewer)?;
        }
        if !catalog.left_out.is_empty() {
            catalog.ids = catalog.entries.iter().map(|e| e.id.clone()).collect();
        }
        catalog.reindex();
        Ok(catalog)
    }

    /// Takes in the annotations of `viewer`'s recording after those it has.
    fn take(&mut self, viewer: &Viewer) -> Result<(), String> {
        #[cfg(test)]
        crate::testing::gate(viewer, "catalog");
        let before = self.entries.len();
        let first = self.entries.iter().map(|e| e.place + 1).max();
        let first = first.unwrap_or(0);
        viewer.recording(|r| {
            // Each where its file has it: `take_moves` moves them, as the shape changes.
            let r = r.moved(&[]).map_err(|why| why.to_string())?;
            r.load_markers().map_err(|why| why.to_string())?;
            let mut named: HashMap<String, String> = HashMap::new();
            let mut after = None;
            loop {
                let page = r
                    .try_markers(i64::MIN..i64::MAX, after, 256)
                    .map_err(|why| why.to_string())?;
                for marker in page.entries {
                    let place = first + marker.cursor.arrival;
                    let a = marker.annotation;
                    let title = Some(text(&a)).filter(|words| !words.is_empty());
                    let title = title.unwrap_or_else(|| a.id.clone());
                    if let Some(target) = &a.target {
                        named.entry(target.clone()).or_insert_with(|| a.id.clone());
                    }
                    let about = [(WRITER, a.source), (NAMES, a.target)];
                    self.entries.push(Entry {
                        title,
                        id: a.id,
                        kind: a.kind,
                        place,
                        target: EntryTarget::Marker(a.start..a.end.unwrap_or(a.start)),
                        channels: a.channels,
                        moved: 0,
                        about: (about.into_iter())
                            .filter_map(|(what, of)| Some((what, of?)))
                            .collect(),
                        text: a.text,
                        measure: a.measure.zip(a.end).map(|(m, end)| (m, a.start..end)),
                        values: a.values,
                    });
                }
                after = page.next;
                if after.is_none() {
                    break;
                }
            }
            for entry in &mut self.entries[before..] {
                if let Some(id) = named.remove(&entry.id) {
                    entry.about.push((NAMED, id));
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
                    title,
                    id: alias.id,
                    kind,
                    place: first + place as u64,
                    about: vec![(NAMES, alias.citation.clone())],
                    target: EntryTarget::Alias {
                        citation: alias.citation,
                        decoded: None,
                    },
                    channels: Vec::new(),
                    moved: 0,
                    text: alias.text,
                    measure: None,
                    values: alias.values,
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
        self.sorted = true;
    }

    fn sort(&mut self) {
        if !self.sorted {
            self.reindex();
        }
    }

    /// A note is drawn moved with its channels.
    fn take_moves(&mut self, moves: &NoteMoves) {
        for entry in &mut self.entries {
            let measured = entry.measure.as_ref().map(|(m, _)| m.channel.as_str());
            entry.moved = moves.of(&entry.channels, measured);
        }
        self.sorted = false;
    }

    /// What the decode said of each alias the old catalog shares with this one, by id and
    /// citation: it says that once, and said it to the old one. An alias whose citation changed
    /// waits for a decode to say where the new one is.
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
        let (mut order_changed, mut note_changed) = (false, false);
        if let Some(changes) = changes {
            self.bound = true;
            for alias in changes {
                let Some(&index) = self.aliases.get(&alias.annotation.id) else {
                    continue;
                };
                let (order, note) = self.entries[index].update_alias(Some(alias));
                order_changed |= order;
                note_changed |= note;
            }
        } else if std::mem::take(&mut self.bound) {
            for &index in self.aliases.values() {
                let (order, note) = self.entries[index].update_alias(None);
                order_changed |= order;
                note_changed |= note;
            }
        }
        if order_changed {
            self.sorted = false;
        }
        order_changed || note_changed
    }
}

pub const READING: Marked = tr_mark!("Reading annotations…");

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
    /// The catalog read again after the recording's annotations changed: the list shows the one
    /// it has until this lands.
    next: Option<Reading>,
    /// Counts each change to `notes`: the catalog read, an alias resolved or let go, a channel
    /// moved.
    generation: u64,
    /// The notes of `generation`, in the catalog's order.
    notes: Vec<Note>,
    selected: Option<usize>,
    /// One selected that the catalog hasn't yet: selected as it lands.
    awaited: Option<String>,
    decoder_active: bool,
    /// Where the capture's shape has them.
    moves: NoteMoves,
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

    /// The kind of the note `id`, where it has one.
    pub fn kind(&self, id: &str) -> Option<&str> {
        (self.catalog()?.entries.iter())
            .find(|e| e.id == id)?
            .kind()
    }

    /// The place among the recording's own of annotation `id` (`MarkerCursor::arrival`), where one
    /// recording is read and it isn't of a decoded item.
    pub fn arrival(&self, id: &str) -> Option<u64> {
        let mut entries = self.catalog()?.entries.iter();
        let entry = entries.find(|e| e.id == id)?;
        matches!(entry.target, EntryTarget::Marker(_)).then_some(entry.place)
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
        self.selected = None;
        self.landed();
        if self.selected.is_none()
            && let Some(id) = selected
        {
            self.selected = self.place(&id);
        }
    }

    fn landed(&mut self) {
        if let List::Ready(catalog) = &mut self.list
            && self.moves != NoteMoves::default()
        {
            catalog.take_moves(&self.moves);
        }
        self.changed();
        if let Some(id) = &self.awaited
            && let Some(place) = self.place(id)
        {
            (self.selected, self.awaited) = (Some(place), None);
        }
    }

    /// Lists the notes as the catalog has them now.
    fn changed(&mut self) {
        self.generation += 1;
        self.notes = match &mut self.list {
            List::Ready(catalog) => {
                catalog.sort();
                let entries = catalog.order.iter().map(|&i| &catalog.entries[i]);
                entries.map(Entry::note).collect()
            }
            _ => Vec::new(),
        };
    }

    /// The notes in order of time, those that wait for a decoder last: none until the catalog is
    /// read.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// Each note's kind, where it has one, the channels it names and where it is drawn, in order
    /// of time.
    pub fn kinds(&self) -> impl Iterator<Item = (&str, &[String], Range<i64>)> {
        let catalog = self.catalog();
        let entries = catalog
            .into_iter()
            .flat_map(|c| c.order.iter().map(|&i| &c.entries[i]));
        entries.filter_map(|e| Some((e.kind()?, e.channels(), e.drawn()?)))
    }

    /// The id of the note at `row` of `notes`.
    pub fn id_at(&self, row: usize) -> Option<&str> {
        let catalog = self.catalog()?;
        Some(&catalog.entries[*catalog.order.get(row)?].id)
    }

    /// Where the annotation selected is in `notes`.
    pub fn selected_row(&self) -> Option<usize> {
        let (catalog, selected) = (self.catalog()?, self.selected?);
        let key = catalog.key(selected);
        (catalog
            .order
            .binary_search_by_key(&key, |&i| catalog.key(i)))
        .ok()
    }

    /// Why the annotations couldn't be read, where they couldn't.
    pub fn failed(&self) -> Option<&str> {
        match &self.list {
            List::Failed(why) => Some(why),
            _ => None,
        }
    }

    fn place(&self, id: &str) -> Option<usize> {
        self.catalog()?.entries.iter().position(|e| e.id == id)
    }

    /// The capture's shape changed: the list says where the notes are now drawn, and goes there.
    pub fn shaped(&mut self, moves: &NoteMoves) {
        if self.moves == *moves {
            return;
        }
        self.moves = moves.clone();
        if let List::Ready(catalog) = &mut self.list {
            catalog.take_moves(moves);
            self.changed();
        }
    }

    /// Reads the catalog again, as `load` does, the recording's annotations having changed. The
    /// list keeps the one it has until it lands, and what is selected, by id.
    pub fn reload(&mut self, ctx: &egui::Context, from: Vec<Arc<Viewer>>) {
        if matches!(self.list, List::Idle | List::Loading(_)) {
            self.list = List::Idle;
            self.load(ctx, from);
            return;
        }
        self.next = Reading::start(ctx, from).ok();
    }

    /// What changes when `notes` gives another list.
    pub fn generation(&self) -> u64 {
        self.generation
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

    /// The annotation selected, in the list, by a step or in the lane.
    pub fn selected(&self, tick: Tick) -> Option<Selected<'_>> {
        let entry = self.catalog()?.entries.get(self.selected?)?;
        Some(Selected {
            id: &entry.id,
            title: entry.title(),
            when: match entry.waits(self.decoder_active) {
                "" => entry.when(tick),
                waits => (waits.to_owned(), None),
            },
            channels: entry.channels(),
            kind: entry.kind(),
            about: &entry.about,
            text: entry.text(),
            measure: entry.measure(),
            values: entry.values(),
        })
    }

    /// The id of the annotation in the list's place `at`, what it measures and where, if it does.
    pub fn measured(&self, at: usize) -> Option<(&str, (&Measure, Range<i64>))> {
        let entry = self.catalog()?.entries.get(at)?;
        Some((&entry.id, entry.measure()?))
    }

    /// Where annotation `id` is, to go to.
    pub fn destination(&self, id: &str) -> Option<Destination> {
        let entry = (self.catalog()?.entries.iter()).find(|e| e.id == id)?;
        Some(entry.destination())
    }

    /// Whether a program wrote annotation `id`.
    pub fn generated(&self, id: &str) -> bool {
        let entry = self
            .place(id)
            .and_then(|at| self.catalog()?.entries.get(at));
        entry.is_some_and(|e| e.about.iter().any(|(what, _)| *what == WRITER))
    }

    /// Alias `id` with the decoded item it names, as the decode has the two together.
    pub fn aliased(&self, id: &str) -> Option<&Aliased> {
        let catalog = self.catalog()?;
        catalog.entries[*catalog.aliases.get(id)?].decoded()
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

    /// Selects the annotation `id`. Where the list has none of that id, none is selected until it
    /// does.
    pub fn select_id(&mut self, id: &str) {
        self.selected = self.place(id);
        self.awaited = self.selected.is_none().then(|| id.to_owned());
    }

    /// Whether the list is read, or read again: one selected that it hasn't may come with it.
    pub fn reading(&self) -> bool {
        self.next.is_some() || matches!(self.list, List::Idle | List::Loading(_))
    }

    pub fn unselect(&mut self) {
        (self.selected, self.awaited) = (None, None);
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
            return Some(Ok(destination));
        }
        Some(if Citation::parse(id).is_ok() {
            Ok(Destination::Citation(id.to_owned()))
        } else {
            Err(tr!("No annotation named {name}.", name = format!("{id:?}")))
        })
    }

    pub fn sync_aliases(&mut self, decoder: Option<&Decode>) {
        // The decode says each change once, and one to an alias this catalog hasn't would be lost.
        if self.next.is_some() {
            return;
        }
        let List::Ready(catalog) = &mut self.list else {
            return;
        };
        if catalog.aliases.is_empty() {
            return;
        }
        self.decoder_active = decoder.is_some_and(|decoder| decoder.failure().is_none());
        if catalog.alias_changes(decoder.and_then(Decode::take_alias_changes)) {
            self.changed();
        }
    }

    /// Whether an annotation is selected, or one is to be once it is read.
    pub fn chosen(&self) -> bool {
        self.selected.is_some() || self.awaited.is_some()
    }
}

/// The timebase times are given at, and the finest source's tick, their last digit.
pub type Tick = (Ratio, Ratio);

/// What `Navigation::selected` gives.
pub struct Selected<'a> {
    pub id: &'a str,
    pub title: &'a str,
    /// When it starts and how long it lasts, or what keeps an alias's item from saying so.
    pub when: (String, Option<String>),
    pub channels: &'a [String],
    pub kind: Option<&'a str>,
    pub about: &'a [(Marked, String)],
    pub text: Option<&'a str>,
    pub measure: Option<(&'a Measure, Range<i64>)>,
    pub values: Option<&'a BTreeMap<String, String>>,
}

impl Selected<'_> {
    /// Who wrote it.
    pub fn by(&self) -> By {
        match self.about.iter().find(|(what, _)| *what == WRITER) {
            Some((_, source)) if is_agents(source) => By::Agent,
            Some(_) => By::Program,
            None => By::Reader,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moved_notes_figure_is_read_where_it_is_drawn() {
        use escapement_tickwave_egui::view::format::annotations::MeasureKind;

        let ctx = egui::Context::default();
        let viewer = crate::testing::fixture("identify-swd.tickwave");
        let viewer = Viewer::open(&ctx, &viewer).unwrap();
        let measure = Measure {
            channel: "SWCLK".into(),
            what: MeasureKind::Rate,
        };
        let mut catalog = Catalog::default();
        catalog.entries.push(Entry {
            id: "rate".into(),
            title: "Rate".into(),
            kind: None,
            place: 0,
            target: EntryTarget::Marker(10..30),
            channels: vec!["SWCLK".into(), "SWDIO".into()],
            moved: 0,
            about: Vec::new(),
            text: None,
            measure: Some((measure, 10..30)),
            values: None,
        });
        catalog.take_moves(&crate::testing::moves(&viewer, &[100, 0]));
        let entry = &catalog.entries[0];
        assert_eq!(
            entry.drawn(),
            Some(110..130),
            "it goes with what it measures"
        );
        assert_eq!(entry.measure().map(|(_, span)| span), entry.drawn());
    }

    #[test]
    fn resolved_alias_joins_the_time_order_and_leaves_it_when_decoder_rebinds() {
        use escapement_tickwave_egui::view::format::annotations::Annotation;

        let mut catalog = Catalog::default();
        for (index, tick) in [10, 30].into_iter().enumerate() {
            catalog.entries.push(Entry {
                id: index.to_string(),
                title: index.to_string(),
                kind: Some("transfer".into()),
                place: index as u64,
                target: EntryTarget::Marker(tick..tick),
                channels: Vec::new(),
                moved: 0,
                about: Vec::new(),
                text: None,
                measure: None,
                values: None,
            });
        }
        let citation = "wire/transfer/100";
        catalog.aliases.insert("read".into(), 2);
        catalog.entries.push(Entry {
            id: "read".into(),
            title: "Read".into(),
            kind: Some("transfer".into()),
            place: 2,
            target: EntryTarget::Alias {
                citation: citation.into(),
                decoded: None,
            },
            channels: Vec::new(),
            moved: 0,
            about: Vec::new(),
            text: None,
            measure: None,
            values: None,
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
                kind: Some("transfer".into()),
                place: place as u64,
                target: EntryTarget::Alias {
                    citation: citation.into(),
                    decoded: None,
                },
                channels: Vec::new(),
                moved: 0,
                about: Vec::new(),
                text: None,
                measure: None,
                values: None,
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
