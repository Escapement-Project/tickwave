//! What the inputs' sidecars hold, as the merged recording has it (ANNOTATIONS.md, "Merging"). Each
//! input's is read as its own readers have it (`own`), then cut down to what can come along
//! (`cut`). What two of them would call alike is told apart, with all that names it (`names`), and
//! the rest is one sidecar. Start reading at `along`.

use std::collections::{BTreeMap, BTreeSet};

use escapement_tickwave_format::annotations::overlays::{
    LABEL_BYTES, OVERLAYS_AT_MOST, UNDASHED_AT_MOST,
};
use escapement_tickwave_format::annotations::persistence::{Anchor, PERSISTENCES_AT_MOST};
use escapement_tickwave_format::annotations::roles::{DASH_AT_MOST, ROLES_AT_MOST, Role};
use escapement_tickwave_format::annotations::{self, Citation};
use escapement_tickwave_format::model::Ratio;
use serde_json::Value;
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, TableLike};

use self::cut::{Cut, list, named, rows};
use self::names::Names;
use self::own::{Own, Program};
use super::trim::{Hand, Sidecar, put, tables, text};
use super::{Error, Input, Layout, Note, Place, Settings, Shared};

mod cut;
mod names;
pub(super) mod own;

pub(super) type Map = serde_json::Map<String, Value>;

/// The most `[[decode]]` tables a file holds, and entries each of `[view]`'s lists.
const AT_MOST: usize = 64;
/// The lists of `[view]` that are of the recording, not of how a view of it starts.
const LISTS: [&str; 3] = ["expected", "expected_kinds", "hidden_decoders"];
/// A hand-written file that holds nothing.
const BARE: &str = "format = \"tickwave-annotations/1\"\n";

/// What a note says one of them is.
pub(super) const GENERATED: &str = "generated annotation";
pub(super) const WRITTEN: &str = "hand-written annotation";
pub(super) const DECODER: &str = "decoder";
pub(super) const OVERLAY: &str = "overlay";
pub(super) const VIEW: &str = "persistence view";

/// Why they stay behind.
const NO_CHANNEL: &str = "none of their channels is taken";
pub(super) const UNNAMED: &str = "what they name doesn't come along";
const FULL: &str = "a sidecar holds 64 at most";

/// What stays behind of one input: how many of each, and why.
#[derive(Default)]
pub(super) struct Left(Vec<(usize, &'static str, &'static str)>);

impl Left {
    fn add(&mut self, what: &'static str, why: &'static str) {
        match self.0.iter_mut().find(|l| (l.1, l.2) == (what, why)) {
            Some((count, ..)) => *count += 1,
            None => self.0.push((1, what, why)),
        }
    }

    /// Whether one of `what` `comes` along.
    fn unless(&mut self, what: &'static str, comes: Result<(), &'static str>) -> bool {
        if let Err(why) = comes {
            self.add(what, why);
        }
        comes.is_ok()
    }

    pub fn count(&self) -> usize {
        self.0.iter().map(|(count, ..)| count).sum()
    }
}

impl Place {
    /// Its start and end, or why it has none.
    pub(super) fn there(self) -> Result<(i64, Option<i64>), &'static str> {
        match self {
            Place::At(start, end) => Ok((start, end)),
            Place::NoChannel => Err(NO_CHANNEL),
            Place::Before => Err("they lie before the merged recording's start"),
            Place::After => Err("they lie past the merged recording's end"),
        }
    }
}

/// What the merged sidecar has room for still.
struct Room {
    decoders: usize,
    overlays: usize,
    views: usize,
    /// The channels that the merge's own overlays hold.
    overlaid: BTreeSet<String>,
}

/// What comes along of one input's sidecar.
struct Part {
    number: usize,
    stem: String,
    programs: Vec<Program>,
    hand: DocumentMut,
    /// What its files declare.
    roles: Vec<Role>,
    left: Left,
    /// What is said of it before what comes along, and after what's left out.
    notes: Vec<Note>,
    broken: Vec<Note>,
}

impl Part {
    /// Of `own`, onto an axis that ticks at `timebase`; without the hand-written file's own but its
    /// roles where `whole` is false.
    fn of(mut own: Own<'_>, timebase: Ratio, whole: bool, room: &mut Room) -> Result<Self, Error> {
        let (mut left, mut notes, mut broken) = (Left::default(), Vec::new(), Vec::new());
        let mut programs = own.generated(&mut left, &mut broken);
        // One that no annotation of comes along may still declare a role that others paint with.
        programs.retain(|p| !p.lines.is_empty() || p.head.contains_key("role"));
        let (input, heads) = (own.input, own.heads());
        let mut text = own.hand.replace("\r\n", "\n");
        let (roles, problems) = annotations::roles(&text, &heads);
        if !problems.is_empty() {
            let (number, stem) = (own.number, &input.stem);
            let problems = problems.join("; ");
            return Err(Error::Roles(format!("input {number} ({stem}): {problems}")));
        }
        let mut hand: DocumentMut = text.parse().unwrap_or_default();
        let gone = hand.iter().map(|(key, _)| key);
        let gone: Vec<String> = gone
            .filter(|k| !KEYS.contains(k))
            .map(str::to_owned)
            .collect();
        let says = annotations::notes(&text, &[]).into_iter();
        notes.extend(says.map(|says| Note::HandWrittenLater {
            input: own.number,
            stem: input.stem.clone(),
            says,
            gone: gone.clone(),
        }));
        if !whole {
            notes.extend(left_to_the_viewer(&own, &mut hand));
            text = hand.to_string();
        }
        let mut cut = Cut {
            hand: Hand::of(&own, &text, timebase),
            own: &own,
        };
        broken.extend(cut.broken(&mut hand, &text));
        cut.decoders(&mut hand, room, &mut left);
        cut.annotations(&mut hand, &mut left);
        cut.overlays(&mut hand, room, &mut left);
        cut.persistences(&mut hand, room, &mut left);
        cut.view(&mut hand);
        Ok(Self {
            number: own.number,
            stem: input.stem.clone(),
            programs,
            hand,
            roles,
            left,
            notes,
            broken,
        })
    }

    /// How many tables `key` its hand-written file holds.
    fn count(&self, key: &str) -> usize {
        let tables = self.hand.get(key).and_then(Item::as_array_of_tables);
        tables.map_or(0, ArrayOfTables::len)
    }

    fn written(&self) -> impl Iterator<Item = &Table> {
        let tables = self.hand.get("annotation");
        tables
            .and_then(Item::as_array_of_tables)
            .into_iter()
            .flatten()
    }

    /// The roles that an annotation paints with, or every one where no decoder does either.
    fn painted(&self) -> BTreeSet<String> {
        if self.count("decode") == 0 {
            return self.roles.iter().map(|role| role.name.clone()).collect();
        }
        let lines = self.programs.iter().flat_map(|p| &p.lines);
        let painted = lines.filter_map(|line| line.get("paint")?.as_str());
        let written = self.written().filter_map(|table| text(table, "paint"));
        painted.chain(written).map(str::to_owned).collect()
    }

    /// Whether an annotation of it is of `kind`: an alias of a decoded item, by the item's where it
    /// gives none.
    fn marks(&self, kind: &str) -> bool {
        let mut lines = self.programs.iter().flat_map(|p| &p.lines);
        lines.any(|line| line.get("kind").and_then(Value::as_str) == Some(kind))
            || self.written().any(|table| {
                let cited = || Some(Citation::parse(text(table, "ref")?).ok()?.kind);
                text(table, "kind").or_else(cited) == Some(kind)
            })
    }

    /// The kinds of annotation that its persistence views are taken around.
    fn anchored(&mut self) -> BTreeSet<String> {
        let mut kinds = BTreeSet::new();
        let mut kind = |table: &dyn TableLike| {
            kinds.extend(kind_of(table));
        };
        tables(&mut self.hand, "persistence", |table| {
            kind(table);
            rows(table, "traces", |trace| {
                kind(trace);
                true
            });
            true
        });
        kinds
    }

    /// The errors it expects, by what they say.
    fn expects(&self) -> BTreeSet<String> {
        let view = self.hand.get("view").and_then(Item::as_table_like);
        let list = view.and_then(|view| view.get("expected")?.as_array());
        let texts = list.into_iter().flatten().filter_map(|text| text.as_str());
        texts.map(str::to_owned).collect()
    }

    /// Leaves behind the views taken around the kinds `foreign`, and the errors that aren't `expected`,
    /// where that says which are.
    fn without(&mut self, foreign: &BTreeSet<String>, expected: Option<&BTreeSet<String>>) {
        let left = &mut self.left;
        tables(&mut self.hand, "persistence", |table| {
            let is = |table: &dyn TableLike| kind_of(table).is_some_and(|k| foreign.contains(&k));
            let mut any = is(table);
            rows(table, "traces", |trace| {
                any |= is(trace);
                true
            });
            let why = "they're taken around a kind of annotation that another input has too";
            left.unless(VIEW, if any { Err(why) } else { Ok(()) })
        });
        if let Some(view) = self.hand.get_mut("view").and_then(Item::as_table_like_mut) {
            for _ in 0..list(view, "expected", |text| {
                expected.is_none_or(|expected| expected.contains(text))
            }) {
                left.add(
                    "expected error",
                    "another input's decoders don't expect them",
                );
            }
            if view.is_empty() {
                self.hand.remove("view");
            }
        }
    }

    /// The ids of its annotations on no channel. A generated one is on every channel by now, and an alias
    /// on its item's.
    fn loose(&self) -> Vec<String> {
        let on_none = |table: &&Table| {
            let on = table.get("channels").and_then(Item::as_array);
            on.is_none_or(Array::is_empty) && !table.contains_key("ref")
        };
        let ids = self
            .written()
            .filter(on_none)
            .filter_map(|table| text(table, "id"));
        ids.map(str::to_owned).collect()
    }

    /// How many of each come along.
    fn carried(&self) -> Vec<(usize, &'static str)> {
        let lines = self.programs.iter().map(|p| p.lines.len()).sum();
        let mut counts = vec![
            (lines, GENERATED),
            (self.count("annotation"), WRITTEN),
            (self.count("decode"), DECODER),
            (self.count("overlay"), OVERLAY),
            (self.count("persistence"), VIEW),
        ];
        counts.retain(|(count, _)| *count > 0);
        counts
    }
}

/// The hand-written file's top-level keys that a merge knows.
const KEYS: [&str; 10] = [
    "format",
    "recording",
    "recording_id",
    "include",
    "view",
    "role",
    "decode",
    "overlay",
    "persistence",
    "annotation",
];

/// The kind of annotation that `table` is taken around.
fn kind_of(table: &dyn TableLike) -> Option<String> {
    match Anchor::parse(named(table, "anchor")?).ok()? {
        Anchor::Kind { kind } => Some(kind),
        _ => None,
    }
}

/// Takes out of `hand`, `own`'s hand-written file, what a viewer puts in the merge itself, and says so.
// Goes, with `Settings::hand_written`, once both viewers leave that to the merge.
fn left_to_the_viewer(own: &Own<'_>, hand: &mut DocumentMut) -> Vec<Note> {
    let mut count = |key: &str| {
        let mut count = 0;
        tables(hand, key, |_| {
            count += 1;
            false
        });
        count
    };
    let written = count("annotation");
    let counts = [
        ("decode", DECODER),
        ("overlay", OVERLAY),
        ("persistence", VIEW),
    ];
    let mut counts = Vec::from(counts.map(|(key, what)| (count(key), what)));
    counts.retain(|(count, _)| *count > 0);
    hand.remove("view");
    let (input, stem) = (own.number, own.input.stem.clone());
    let mut notes = Vec::new();
    if written > 0 {
        notes.push(Note::HandWrittenLeftOut {
            input,
            stem: stem.clone(),
            count: written,
        });
    }
    if !counts.is_empty() {
        notes.push(Note::TablesLeftOut {
            input,
            stem,
            counts,
        });
    }
    notes
}

/// Leaves behind what would be false of `parts` together: a persistence view taken around each
/// annotation of a kind that another of them has too, and an expected error that another's decoders
/// may give as news.
fn leave_false(parts: &mut [Part]) {
    let anchored: Vec<_> = parts.iter_mut().map(Part::anchored).collect();
    let foreign = |(at, mut kinds): (usize, BTreeSet<String>)| {
        kinds.retain(|kind| {
            let mut others = parts.iter().enumerate().filter(|(other, _)| *other != at);
            others.any(|(_, part)| part.marks(kind))
        });
        kinds
    };
    let foreign: Vec<_> = anchored.into_iter().enumerate().map(foreign).collect();
    let decoding = parts.iter().filter(|part| part.count("decode") > 0);
    let expected = decoding.map(Part::expects);
    let expected = expected.reduce(|a, b| &a & &b);
    for (part, foreign) in parts.iter_mut().zip(&foreign) {
        part.without(foreign, expected.as_ref());
    }
}

/// The merged sidecar so far.
struct Whole {
    hand: DocumentMut,
    generators: Vec<(String, Map, String)>,
    names: Names,
    /// By the input's number.
    loose: BTreeMap<usize, Vec<String>>,
}

impl Whole {
    /// With the overlays `shared`, which the merge writes itself.
    fn new(shared: &[Shared]) -> Self {
        let mut text = BARE.to_owned();
        if !shared.is_empty() {
            text = "format = \"tickwave-annotations/1.2\"\n".into();
            text.extend(shared.iter().map(overlay));
        }
        Self {
            hand: text.parse().expect("its own TOML reads"),
            generators: Vec::new(),
            names: Names::default(),
            loose: BTreeMap::new(),
        }
    }

    /// Adds `part`, with what of it another part has the name of renamed.
    fn take(&mut self, mut part: Part, notes: &mut Vec<Note>) {
        let (input, stem) = (part.number, part.stem.clone());
        notes.append(&mut part.notes);
        self.names.apart(&mut part, notes);
        self.loose.insert(input, part.loose());
        notes.extend(part.programs.iter().filter_map(|p| p.says(input, &stem)));
        let counts = part.carried();
        if !counts.is_empty() {
            notes.push(Note::Carried {
                input,
                stem: stem.clone(),
                counts,
            });
        }
        notes.extend(
            (part.left.0.iter()).map(|&(count, what, why)| Note::LeftOut {
                input,
                stem: stem.clone(),
                count,
                what,
                why,
            }),
        );
        notes.append(&mut part.broken);
        self.generators
            .extend(part.programs.into_iter().map(Program::written));
        self.tables(&mut part.hand);
    }

    /// Adds what `hand` holds. Its version is the latest of those added.
    fn tables(&mut self, hand: &mut DocumentMut) {
        let minor = |hand: &Table| {
            let minor = text(hand, "format").and_then(|f| f.rsplit_once('.')?.1.parse().ok());
            minor.unwrap_or(0u32)
        };
        if minor(hand) > minor(&self.hand)
            && let Some(format) = text(hand, "format").map(str::to_owned)
        {
            put(self.hand.as_table_mut(), "format", format.into());
        }
        if let Some(view) = hand.get("view").and_then(Item::as_table_like) {
            self.lists(view);
        }
        for key in ["role", "decode", "overlay", "persistence", "annotation"] {
            let Some(Item::ArrayOfTables(new)) = hand.remove(key) else {
                continue;
            };
            let all = (self.hand.entry(key)).or_insert_with(|| ArrayOfTables::new().into());
            let all = all.as_array_of_tables_mut().expect("a list of tables");
            for mut table in new {
                // A file declares a role once: this one's like it, or it would have another name.
                let declared = key == "role"
                    && (all.iter()).any(|role| text(role, "name") == text(&table, "name"));
                if !declared {
                    unplaced(&mut table);
                    all.push(table);
                }
            }
            if all.is_empty() {
                self.hand.remove(key);
            }
        }
    }

    /// Adds what `view`'s lists hold to the merged one's.
    fn lists(&mut self, view: &dyn TableLike) {
        for key in LISTS {
            let new = view.get(key).and_then(Item::as_array);
            let new = new.into_iter().flatten().filter_map(|entry| entry.as_str());
            for entry in new {
                let all = (self.hand.entry("view")).or_insert_with(|| Table::new().into());
                let all = all.as_table_mut().expect("a table").entry(key);
                let all = all.or_insert_with(|| Array::new().into());
                let all = all.as_array_mut().expect("a list");
                if all.len() < AT_MOST && !all.iter().any(|e| e.as_str() == Some(entry)) {
                    all.push(entry);
                }
            }
        }
    }

    /// None where nothing came along.
    fn sidecar(self) -> Result<Option<Sidecar>, Error> {
        let roles = self.names.roles.len();
        if roles > ROLES_AT_MOST {
            return Err(Error::Roles(format!(
                "they declare {roles} between them, and a sidecar holds {ROLES_AT_MOST} at most"
            )));
        }
        // Its format alone.
        let empty = self.generators.is_empty() && self.hand.len() == 1;
        Ok((!empty).then_some(Sidecar {
            hand: self.hand,
            crlf: false,
            generators: self.generators,
            kept: 0,
            outside: 0,
        }))
    }
}

/// Has `table` and those in it print where they stand in their list, not where they stood in their
/// file.
fn unplaced(table: &mut Table) {
    table.set_position(None);
    for (_, item) in table.iter_mut() {
        match item {
            Item::Table(table) => unplaced(table),
            Item::ArrayOfTables(list) => list.iter_mut().for_each(unplaced),
            _ => {}
        }
    }
}

/// The `[[overlay]]` table of `shared`.
fn overlay(shared: &Shared) -> String {
    // A JSON string is a TOML basic string: serde_json escapes nothing TOML lacks.
    let quoted = |s: &str| serde_json::to_string(s).expect("a string serialises");
    let mut text = "\n[[overlay]]\n".to_owned();
    if shared.name.len() <= LABEL_BYTES {
        text += &format!("label = {}\n", quoted(&shared.name));
    }
    let scale = if shared.one_unit { "shared" } else { "own" };
    text += &format!("scale = \"{scale}\"\ntraces = [\n");
    for (place, channel) in shared.traces.iter().enumerate() {
        text += &format!("  {{ channel = {}", quoted(channel));
        // A trace past the fourth gives its own dash: dots, further apart for each later one.
        if place >= UNDASHED_AT_MOST {
            let gap = ((place - 2) as f64).min(DASH_AT_MOST);
            text += &format!(", dash = [1, {gap}]");
        }
        text += " },\n";
    }
    text + "]\n"
}

/// What comes along of the inputs' sidecars.
pub(super) struct Along {
    /// None where that's nothing.
    pub sidecar: Option<Sidecar>,
    /// `Merged::loose`.
    pub loose: Vec<Vec<String>>,
}

/// What comes along of the sidecars of `inputs`, with the overlays `shared` that the merge writes
/// itself.
pub(super) fn along(
    inputs: &[Input],
    (layout, derived): (&Layout, &[(usize, String, String)]),
    settings: &Settings,
    shared: &[Shared],
    notes: &mut Vec<Note>,
) -> Result<Along, Error> {
    let mut room = Room {
        decoders: AT_MOST,
        overlays: OVERLAYS_AT_MOST - shared.len(),
        views: PERSISTENCES_AT_MOST,
        overlaid: shared.iter().flat_map(|s| s.traces.clone()).collect(),
    };
    let mut parts = Vec::new();
    for input in inputs.iter().enumerate() {
        if let Some(own) = Own::of(input, layout, derived, notes)? {
            parts.push(Part::of(
                own,
                layout.timebase,
                settings.hand_written,
                &mut room,
            )?);
        }
    }
    leave_false(&mut parts);
    let mut whole = Whole::new(shared);
    for part in parts {
        whole.take(part, notes);
    }
    let loose = (1..=inputs.len()).map(|number| whole.loose.remove(&number).unwrap_or_default());
    Ok(Along {
        loose: loose.collect(),
        sidecar: whole.sidecar()?,
    })
}
