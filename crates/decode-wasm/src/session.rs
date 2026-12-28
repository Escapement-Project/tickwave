//! A decode session: a recording's analyses, as its sidecar's `[[decode]]` tables give them, bound
//! over the recording's bytes as the worker holds them (`present`'s `decoding::Running`), and what
//! a view and its side panel ask of them. Every answer is data a page draws as it is: which items
//! meet a window and on which lane, their labels fullest first, their parts and paint, or how many
//! start in each column; the panel's item in full, its rows and its lines of text. The page fits
//! text to its widths and paints; nothing of decoding is left to it.

use crate::bytes::Held;
use escapement_tickwave_decode::recipe::{self, Recipe, Registry};
use escapement_tickwave_decode::{
    AnalysisId, Decimal, ElementType, Id, Item, KindDecl, KindId, ReadError, Revision, Schema,
    SeqId, Setting, SettingDecl, SettingType, Store, Tick,
};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_present::decoding::settings::Typed;
use escapement_tickwave_present::decoding::{
    Asked, BindFailure, Change, Common, DecodeOptions, Hit, LIST_ITEMS_AT_MOST, Lane, Listing,
    NO_SUCH_ANALYSIS, Opens, Origin, Record, Running, Search, SearchFor, SpanFor, cite, foot, held,
    list_empty, not_bound, on_channels, preset_says, settings, tab_added, table_of, text_empty,
};
use escapement_tickwave_present::find::Query;
use escapement_tickwave_present::selected::{self, Panelled, part_elements};
use escapement_tickwave_present::stretch::Stretch;
use escapement_tickwave_present::wrong::{Wrong, wrong};
use escapement_tickwave_present::{
    Density, END_UNKNOWN, Found, Index, Kept, Lanes, Line, READ_AT_MOST, Row, Shown, candidates,
    driver_paint, every_cell, heading, hover, label, named_texts, part_texts, summary_rows,
    unknown_end, wrapped,
};
use escapement_tickwave_view::format::annotations::{self, Analysis as Table, Pending};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::{Bytes, Cache, Error, Recording};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::ops::Range;
use std::sync::Arc;

/// What the view crate's cache of decoded blocks and index pages holds for a file's sessions.
pub const CACHE: usize = 64 << 20;

/// A sequence's elements are given once every cell is this many points wide, where the page doesn't
/// say (`Window::bit`).
const BIT: f64 = 9.0;

/// The most bytes a piece of a find or of the errors fetches (`BindWith::find_bytes`).
const FIND_BYTES: u64 = 1 << 20;

/// What a shaped capture's view does to one channel, as the page gives it.
#[derive(Clone, Debug, Deserialize)]
pub struct Shaped {
    /// The channel, by its name in the recording.
    pub channel: String,
    /// Its move, in whole axis ticks.
    pub by: i64,
    /// The span it keeps, from and to, in whole axis ticks before the move; None keeps all of it.
    pub keep: Option<(i64, i64)>,
}

/// What a session binds with besides its tables and aliases.
#[derive(Clone)]
pub struct BindWith {
    /// The cache of decoded blocks and index pages it reads through. The sessions of one file
    /// share one, so a block one of them decoded is there for the others.
    pub cache: Cache,
    /// Whether the record's density overviews are built as ladders (`DecodeOptions::ladders`):
    /// an inset's session, which shows a few items, builds their finest levels alone.
    pub ladders: bool,
    /// The most items a span the List decodes for itself may hold (`DecodeOptions::list_at_most`).
    pub list_at_most: u64,
    /// The most bytes a find or the errors fetch for a piece, where it can read as little: the
    /// first of them then come soon, and a window's fetch shares the line with little of it.
    pub find_bytes: u64,
    /// The names of the sidecar's generators, beside its aliases: an analysis a reader adds takes
    /// none of them as its id (`tab_added`).
    pub generators: Vec<String>,
    /// Each channel moved or trimmed: the recording is read shaped (`Recording::shaped`), as Save
    /// would write the capture the view shapes.
    pub shape: Vec<Shaped>,
    /// The decoders its tables may name.
    pub registry: Registry,
}

impl Default for BindWith {
    fn default() -> Self {
        Self {
            cache: Cache::new(CACHE),
            ladders: true,
            list_at_most: LIST_ITEMS_AT_MOST,
            find_bytes: FIND_BYTES,
            generators: vec![],
            shape: vec![],
            registry: registry(),
        }
    }
}

pub struct Session {
    held: Arc<Held>,
    with: BindWith,
    /// The analyses as the reader has them: the tables bound, as the reader changed them.
    recipe: Recipe,
    /// The analyses as the sidecar's tables bound them, and the reader's, kept while a chain
    /// takes the recording's settings again (`use_recording`).
    bound_recipe: Recipe,
    mine: Option<Recipe>,
    aliases: Vec<(usize, Pending)>,
    /// Why the last change asked for was refused, and where a value a form gave for a setting
    /// was, which: the table's place among those the change gave, and the setting's name.
    refused: Option<String>,
    refused_setting: Option<(usize, String)>,
    running: Running,
    /// Each analysis's store as the panel reads it, by the analysis's place.
    indexes: Vec<Index>,
    /// The window last asked for, and the columns to count it in.
    asked: Option<(Asked, Columns)>,
    /// The window last asked for is still to be asked of the analyses, by the next step: they
    /// changed since, or a read for it failed.
    owed: bool,
    /// A step drew something before it failed, which the next one's `changed` tells.
    changed: bool,
    /// The least width a sequence's cell takes for its value to show, in points (`Window::bit`).
    bit: f64,
    /// The List's reading of the span it decodes for itself: its analysis's place, and its store
    /// as the panel reads it.
    listed: Option<(usize, Index)>,
    /// What the find looks for, where a reader typed there.
    looking: Option<Looking>,
    /// How many times the find has begun, and the errors, by `SearchFor`, whether asked for or for
    /// a change of the decode, so that the page tells one from the next.
    begun: [u64; 2],
    /// The lanes each analysis's items took in the last answer the view drew, by the analysis's id.
    kept: BTreeMap<AnalysisId, Kept>,
    /// What each analysis's errors happened to, by its id, as its store last changed.
    wrongs: BTreeMap<AnalysisId, (Revision, Wrong)>,
    /// Whether the view draws the answer for the window last asked for (`Window::drawn`).
    drawn: bool,
    /// The name the page shows each channel under, by its recorded name, where it shows another.
    names: BTreeMap<String, String>,
}

/// What the find looks for, and where: in one analysis, by its id, which a change of the others
/// leaves it, or in every one; and in a span of the axis, or the whole capture. `notes` is where
/// each note starts whose words match.
struct Looking {
    analysis: Option<String>,
    span: Option<Range<i64>>,
    query: Query,
    notes: Vec<i64>,
}

/// How many rows settle the stretch that the small traces of a list share (`Stretch::of`).
const STRETCH_ROWS: usize = 100;

/// What narrows the rows of a search (`Session::found`).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Narrowed {
    /// The kinds left out, of a find in one analysis.
    pub hidden: Vec<u16>,
    /// Only those marked.
    pub conditions: bool,
    pub group: Option<GroupKey>,
}

/// What the rows of a search's group have in common (`Common`), as the page takes it and gives it
/// back.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupKey {
    Words(String),
    Kind { analysis: usize, kind: u16 },
    Notes,
}

impl From<&Common> for GroupKey {
    fn from(of: &Common) -> Self {
        match of {
            Common::Words(says) => Self::Words(says.clone()),
            &Common::Kind(analysis, KindId(kind)) => Self::Kind { analysis, kind },
            Common::Notes => Self::Notes,
        }
    }
}

impl From<GroupKey> for Common {
    fn from(of: GroupKey) -> Self {
        match of {
            GroupKey::Words(says) => Self::Words(says),
            GroupKey::Kind { analysis, kind } => Self::Kind(analysis, KindId(kind)),
            GroupKey::Notes => Self::Notes,
        }
    }
}

/// Columns over a window, in axis ticks: `count` of them, `per` wide, from `x0`.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct Columns {
    pub x0: f64,
    pub per: f64,
    pub count: usize,
}

/// A window a view shows: axis ticks `start..end` over a plot `width` points wide, counted, where
/// it draws density, in `columns` (a point each from `start` where none are given). `bit` is the
/// least width, in points, a sequence's cell takes for its value to show: the page's widest digit's
/// ink and a point, `BIT` where it gives none.
#[derive(Clone, Debug, Deserialize)]
pub struct Window {
    pub start: i64,
    pub end: i64,
    pub width: f32,
    #[serde(default)]
    pub columns: Option<Columns>,
    #[serde(default)]
    pub bit: Option<f64>,
    /// Whether the view draws its answer. One it won't, asked only to find an item, is laid
    /// without the lanes the last drawn answer took, and leaves them as they were (`Kept`).
    #[serde(default = "drawn")]
    pub drawn: bool,
}

/// A window the page doesn't say of is drawn.
fn drawn() -> bool {
    true
}

/// An item, by its id, as the page names it back.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct Key {
    pub anchor: i64,
    pub kind: u16,
    pub disc: u32,
}

/// An item of the analysis at that place; of whichever has it, where the page gives none.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Placed {
    pub analysis: Option<usize>,
    #[serde(flatten)]
    pub key: Key,
}

impl From<Id> for Key {
    fn from(id: Id) -> Self {
        Self {
            anchor: id.anchor,
            kind: id.kind.0,
            disc: id.disc,
        }
    }
}

impl Key {
    fn id(self) -> Id {
        let mut id = Id::new(KindId(self.kind), self.anchor);
        id.disc = self.disc;
        id
    }
}

/// A tick on the axis as a page's number: none for one past every tick.
fn tick(t: i64) -> Option<f64> {
    (t != i64::MAX).then_some(t as f64)
}

impl Session {
    /// Binds `tables`, a sidecar's `[[decode]]` tables, over the recording `held` holds, with the
    /// sidecar's aliases of decoded items, each with its place in sidecar order.
    pub fn bind(
        held: Arc<Held>,
        tables: &[Table],
        aliases: Vec<(usize, Pending)>,
    ) -> Result<Self, String> {
        Self::bind_with(held, tables, aliases, BindWith::default())
    }

    /// As `bind`, with `with`: a cache the file's other sessions share, say, or no ladders.
    pub fn bind_with(
        held: Arc<Held>,
        tables: &[Table],
        aliases: Vec<(usize, Pending)>,
        with: BindWith,
    ) -> Result<Self, String> {
        let recipe = Recipe::from_tables(tables).map_err(|e| e.to_string())?;
        // The aliases' derives start at the first step, once the worker has fetched `plan_cites`.
        let running = bound(&held, &with, &with.registry, &recipe, &aliases, false)?;
        let mut s = Self {
            held,
            with,
            bound_recipe: recipe.clone(),
            mine: None,
            recipe,
            aliases,
            refused: None,
            refused_setting: None,
            running,
            indexes: vec![],
            asked: None,
            owed: false,
            changed: false,
            bit: BIT,
            listed: None,
            looking: None,
            begun: [0; 2],
            kept: BTreeMap::new(),
            wrongs: BTreeMap::new(),
            drawn: true,
            names: BTreeMap::new(),
        };
        s.keep_record();
        // The bind's answer gives every alias (`aliases`).
        s.running.take_changed();
        Ok(s)
    }

    /// Keeps the decode record's bytes, its head and the frames read from it, whatever else the
    /// held bytes let go.
    fn keep_record(&self) {
        if let Record::Read { place, .. } = &self.running.record {
            let end = place.offset.saturating_add(place.length);
            self.held.keep(place.offset..end);
        }
    }

    pub fn running(&self) -> &Running {
        &self.running
    }

    /// The analyses bound, for a persistence view's fold to walk (`persist::Persist::feed`).
    pub fn running_mut(&mut self) -> &mut Running {
        &mut self.running
    }

    /// The analyses as bound, for the page to lay out its tracks and its decoder dialog.
    pub fn analyses(&self) -> Json {
        let r = &self.running;
        let analyses: Vec<Json> = (0..r.lanes.len()).map(|k| self.analysis(k)).collect();
        let decoders: Vec<Json> = (self.with.registry.decoders.iter())
            .map(|e| {
                let d = e.definition();
                let ports: Vec<Json> = (d.ports.iter())
                    .map(|p| json!({"name": p.name.as_ref(), "called": p.called(), "optional": p.optional, "about": p.about.as_deref()}))
                    .collect();
                let lines: Vec<Json> = (d.lines.iter())
                    .map(|l| json!({"name": l.name, "counts": l.counts, "first": l.places().start}))
                    .collect();
                json!({"name": d.name.as_ref(), "version": d.version, "label": e.label, "wire": d.wire_input().is_some(), "ports": ports, "lines": lines})
            })
            .collect();
        let presets: Vec<&str> = (self.with.registry.presets.iter())
            .map(|p| p.name.as_str())
            .collect();
        // A form starts a wire decoder's clock on the channel with clearly the most edges.
        let started = |recipe: &Recipe| self.started(recipe);
        // What the decoder dialog can add: a wire decoder or a preset, each its tables on the
        // recording's channels as a form starts them, and each decoder that reads an analysis
        // here, at once.
        let wire: Vec<Json> = (self.with.registry.decoders.iter().enumerate())
            .filter(|(_, e)| e.definition().wire_input().is_some())
            .map(|(k, e)| {
                let d = e.definition();
                let tables = started(&Recipe {
                    analyses: vec![table_of(d, vec![])],
                });
                json!({
                    "decoder": k,
                    "label": e.label,
                    "tables": tables.analyses.iter().map(table_json).collect::<Vec<_>>(),
                    "settings": self.forms(&tables.analyses),
                })
            })
            .collect();
        // A preset while it holds a decoder not here already, on the channels a form starts it on.
        let addable: Vec<Json> = (self.with.registry.presets.iter())
            .filter(|p| not_bound(&self.recipe, &started(&p.recipe), &self.with.registry).is_ok())
            .map(|p| {
                let tables = started(&p.recipe);
                json!({
                    "name": p.name,
                    "hint": preset_says(&p.recipe),
                    "tables": tables.analyses.iter().map(table_json).collect::<Vec<_>>(),
                    "settings": self.forms(&tables.analyses),
                })
            })
            .collect();
        let fits: Vec<Json> = (r.fits(&self.with.registry, &self.recipe).into_iter())
            .map(|(k, e, port)| {
                let on = recipe::Input::Analysis(r.host.name(r.lanes[k].id).to_owned());
                let one = table_of(
                    self.with.registry.decoders[e].definition(),
                    vec![(port, on)],
                );
                let settings = self.forms(std::slice::from_ref(&one)).pop();
                json!({"analysis": k, "decoder": e, "table": table_json(&one), "settings": settings})
            })
            .collect();
        let record = match &r.record {
            Record::None => Json::Null,
            Record::Ignored(why) => json!({"ignored": why}),
            Record::Read { .. } => json!("read"),
        };
        json!({
            "analyses": analyses,
            "recipe": self.recipe_text(),
            "painted": r.painted(),
            "record": record,
            "refused": self.refused,
            "refusedSetting": (self.refused.as_ref())
                .and(self.refused_setting.as_ref())
                .map(|(table, name)| json!({"table": table, "name": name})),
            "differs": self.differs(),
            "leftOut": r.left_out().collect::<Vec<_>>(),
            "leftOutIds": r.left_out_each().map(|(id, _)| id).collect::<Vec<_>>(),
            "recordingTables": !self.bound_recipe.analyses.is_empty(),
            "mine": self.mine.is_some(),
            "channels": r.channels,
            "edges": r.channels.iter().map(|c| r.edges_of(c)).collect::<Vec<_>>(),
            "decoders": decoders,
            "presets": presets,
            "add": {"wire": wire, "presets": addable, "fits": fits},
            "order": r.stack_order(),
            "tables": self.tables(),
        })
    }

    /// `recipe` on the recording's channels as a form starts it, by the names the page shows.
    fn started(&self, recipe: &Recipe) -> Recipe {
        let r = &self.running;
        let shown = |c| self.names.get(c).map_or(c, String::as_str);
        on_channels(recipe, &self.with.registry, &r.channels, shown, |c| {
            r.edges_of(c)
        })
    }

    /// The settings of each of `tables`, as its form in the decoder dialog starts them: every
    /// setting its decoder takes on the input it reads, at the value the table gives, else at
    /// its default. A table's input is the wire, or the analysis it reads, among `tables` or those
    /// bound; none for a decoder the registry lacks.
    fn forms(&self, tables: &[recipe::Analysis]) -> Vec<Json> {
        let decoder_of = |id: &str| {
            (tables.iter().chain(&self.recipe.analyses))
                .find(|t| t.id == id)
                .map(|t| t.decoder.as_str())
        };
        (tables.iter())
            .map(|t| {
                let Some(e) = self.with.registry.find(&t.decoder, t.version) else {
                    return json!([]);
                };
                let def = e.definition();
                let read = (t.inputs.iter()).find_map(|(_, i)| match i {
                    recipe::Input::Analysis(x) => Some(x.as_str()),
                    recipe::Input::Channel(_) => None,
                });
                let input = match read {
                    Some(x) => decoder_of(x)
                        .and_then(|d| def.upstream_input(d))
                        .map(|(i, _)| i),
                    None => def.wire_input(),
                };
                let settings: Vec<Json> = (def.settings.iter())
                    .filter(|d| input.is_none_or(|i| d.applies_to(i)))
                    .map(|d| {
                        let given = t.settings.iter().find(|(n, _)| *n == d.name.as_ref());
                        let value = given
                            .map(|(_, v)| v.clone())
                            .or_else(|| settings::default_of(d));
                        setting_info(d, value.as_ref(), None, None)
                    })
                    .collect();
                json!(settings)
            })
            .collect()
    }

    /// The analyses as the reader has them, as `[[decode]]` tables: what a page writes into the
    /// sidecar's text.
    pub fn tables(&self) -> Vec<Json> {
        self.recipe.analyses.iter().map(table_json).collect()
    }

    /// Whether the analyses as the reader has them differ from those the sidecar's tables bound:
    /// one added or left out, one bound otherwise, or settings that decode differently.
    fn differs(&self) -> bool {
        (self.running).recipe_differs(&self.bound_recipe, &self.recipe)
    }

    fn analysis(&self, k: usize) -> Json {
        let r = &self.running;
        let lane = &r.lanes[k];
        let def = r.host.definition(lane.id);
        let bound = r.host.settings(lane.id);
        let (lanes, rows) = lane.schema.layout();
        // Each row that draws its items' parts and bits, by its name and the first lane of each row
        // whose items' it draws.
        let wire = lane.reads.is_none();
        let bits: Vec<(&str, Vec<usize>)> = (lane.schema.bits_rows().enumerate())
            .filter(|_| wire)
            .map(|(n, name)| {
                let of = |kind: &KindDecl| lane.schema.bits_row(kind.row) == Some(n);
                let mut drawn: Vec<usize> = (lane.schema.kinds.iter().zip(&rows))
                    .filter_map(|(kind, l)| of(kind).then_some(l.start))
                    .collect();
                drawn.sort_unstable();
                drawn.dedup();
                (name, drawn)
            })
            .collect();
        let values: BTreeMap<String, Setting> = held(def, bound).into_iter().collect();
        // The recording's tables' settings; none where they hold no analysis of this one's id.
        let tabled = r.settings_in_bound(k, &self.bound_recipe);
        let in_tables = tabled.is_some();
        let recorded: BTreeMap<String, Setting> = tabled.unwrap_or_default().into_iter().collect();
        let settings: Vec<Json> = (def.settings.iter())
            .filter(|d| d.applies_to(bound.input()))
            .map(|d| {
                let held = values.get(d.name.as_ref());
                // The recording's value in words, where this differs from it.
                let differs = |w: &String| held.map(|v| settings::said(d, v)).as_ref() != Some(w);
                let was = (recorded.get(d.name.as_ref()))
                    .map(|v| settings::said(d, v))
                    .filter(differs);
                // Where the tables don't name this analysis, its decoder's default, in words.
                let by_default = (!in_tables)
                    .then(|| settings::default_of(d))
                    .flatten()
                    .map(|v| settings::said(d, &v))
                    .filter(differs);
                setting_info(d, held, was, by_default)
            })
            .collect();
        let name = r.host.name(lane.id);
        let inputs = (self.recipe.analyses.iter())
            .find(|a| a.id == name)
            .map_or_else(Vec::new, |a| {
                (a.inputs.iter())
                    .map(|(p, i)| match i {
                        recipe::Input::Channel(c) => json!([p, c]),
                        recipe::Input::Analysis(x) => json!([p, {"analysis": x}]),
                    })
                    .collect()
            });
        let kinds: Vec<&str> = lane.schema.kinds.iter().map(|k| k.name.as_ref()).collect();
        let texts: Vec<Json> = (named_texts(&lane.name, &lane.schema).into_iter())
            .map(|(kind, name)| json!([kind.0, name]))
            .collect();
        let roles: Vec<&str> = lane.schema.roles.iter().map(|r| r.as_ref()).collect();
        let (listed, lead) = listed(&lane.schema, wire);
        let (from, why) = match r.origin(k) {
            Origin::Record => ("record", None),
            Origin::Pass(why) => ("pass", Some(why)),
        };
        json!({
            "id": name,
            "label": lane.name,
            "decoder": def.name.as_ref(),
            "version": def.version,
            "reads": lane.reads,
            "lanes": lanes,
            "bits": bits,
            "listed": listed,
            "lead": lead,
            "kinds": kinds,
            "kindLanes": rows.iter().map(|l| l.start).collect::<Vec<_>>(),
            "roles": roles,
            "texts": texts,
            "inputs": inputs,
            "settings": settings,
            "record": r.recorded(k),
            "recordSaid": r.recorded_plainly(k),
            "held": r.held(k),
            "from": from,
            "why": why,
        })
    }

    /// How far each analysis's pass has gone, on the axis: `settled` where nothing before it will
    /// change (none for everywhere), where it `finished`, once it has, and whether it's `over`,
    /// finished or stopped short.
    pub fn progress(&self) -> Json {
        let r = &self.running;
        let reached: Vec<Json> = (0..r.lanes.len())
            .map(|k| {
                let (map, at) = (r.lanes[k].map, r.reached(k));
                let (done, items) = (r.done(k), r.items(k));
                json!({
                    "settled": tick(at.settled).map(|_| map.axis_saturating(at.settled) as f64),
                    "finished": at.finished.map(|f| map.axis_saturating(f) as f64),
                    "over": at.over(),
                    "done": done,
                    "items": items,
                    "pass": r.pass_says(k),
                })
            })
            .collect();
        json!(reached)
    }

    /// The view's line on the decode record, where it doesn't give every analysis whole, with the
    /// passes' progress; null where it does.
    pub fn record_line(&self) -> Json {
        json!(self.running.record_line())
    }

    /// `record_line` in plain words, with the worker's words beside them: `{said, worker}`.
    pub fn record_line_said(&self) -> Json {
        let r = &self.running;
        match (r.record_line_plainly(), r.record_line()) {
            (Some(said), Some(worker)) => json!({"said": said, "worker": worker}),
            _ => Json::Null,
        }
    }

    /// The analyses as the reader has them, as a sidecar's `[[decode]]` tables in TOML: a view's
    /// `recipe`.
    pub fn recipe_text(&self) -> String {
        let tables = serde_json::from_value::<Vec<Table>>(Json::Array(self.tables()));
        (tables.ok())
            .and_then(|t| annotations::recipe_text(&t).ok())
            .unwrap_or_default()
    }

    /// Takes the analyses `text`'s `[[decode]]` tables give: each analysis's settings, the ones
    /// they add, and the ones they leave out or give another decoder, version or inputs under
    /// the same id. Or why not, where the tables don't read or any of them doesn't bind, which
    /// leaves the decode as it was. The reader's settings a "use the recording's settings"
    /// control kept go.
    pub fn set_recipe(&mut self, text: &str) -> Result<(), String> {
        let tables = escapement_tickwave_view::format::annotations::recipe(text)
            .map_err(|problems| problems.join("; "))?;
        let to = Recipe::from_tables(&tables).map_err(|e| e.to_string())?;
        self.refused_setting = None;
        self.take(&to)?;
        self.mine = None;
        Ok(())
    }

    /// Takes recipe `to`, every table checked before anything is made
    /// (`Running::recipe_changes`), so a refused one leaves the decode as it was: the settings
    /// that differ and the analyses added a change at a time, as the decoder dialog makes them, or
    /// where `to` leaves one out, `to` bound afresh.
    fn take(&mut self, to: &Recipe) -> Result<(), String> {
        let afresh = (self.running).take_recipe(
            &mut self.recipe,
            to,
            &mut self.refused,
            &self.with.registry,
        );
        if let Some(why) = &self.refused {
            return Err(why.clone());
        }
        match afresh {
            Some(to) => self.afresh(to),
            None => {
                self.ask_again();
                Ok(())
            }
        }
    }

    /// The analyses `recipe` gives, bound afresh in place of those running, as a removal binds
    /// what is left: every chain's pass starts again, or the record gives it. The citations
    /// `watch` was given are watched again.
    fn afresh(&mut self, recipe: Recipe) -> Result<(), String> {
        let watched = self.running.watched();
        let errors = self.running.search(SearchFor::Errors).is_some();
        self.running = bound(
            &self.held,
            &self.with,
            &self.with.registry,
            &recipe,
            &self.aliases,
            true,
        )?;
        for citation in &watched {
            self.running.watch(citation);
        }
        self.recipe = recipe;
        self.refused = None;
        self.indexes.clear();
        // The List's span went with the analyses it was decoded for.
        self.listed = None;
        self.kept.clear();
        self.look();
        if errors {
            self.running.find_errors();
        }
        self.ask_again();
        Ok(())
    }

    /// Reads the recording with each of `shape`'s channels moved and trimmed, in place of the shape
    /// it had: the analyses as the reader has them are bound afresh over it. What the tables bound,
    /// the reader's analyses kept aside and the citations watched stay. Or why not, where a name
    /// is none of the recording's or the shape doesn't bind, which leaves the decode as it was.
    pub fn set_shape(&mut self, shape: Vec<Shaped>) -> Result<(), String> {
        let was = std::mem::replace(&mut self.with.shape, shape);
        let recipe = self.recipe.clone();
        self.afresh(recipe).inspect_err(|_| self.with.shape = was)
    }

    /// Has the tables name the decoders of `registry` in place of those they could: where it changes
    /// what the analyses bind, such as one left out for want of its decoder, they are bound afresh
    /// as the reader has them. Or why they don't bind, which leaves the decode as it was.
    pub fn set_registry(&mut self, registry: Registry) -> Result<(), String> {
        let was = std::mem::replace(&mut self.with.registry, registry);
        if !(self.running).take_registry(&self.with.registry, &self.recipe) {
            return Ok(());
        }
        let recipe = self.recipe.clone();
        self.afresh(recipe).inspect_err(|_| {
            self.running.take_registry(&was, &self.recipe);
            self.with.registry = was;
        })
    }

    /// The page shows each channel `names` holds under the name it gives there, by which a form
    /// starts its ports.
    pub fn set_names(&mut self, names: BTreeMap<String, String>) {
        self.names = names;
    }

    /// With `on`, every analysis takes the recording's settings again, and the analyses the
    /// sidecar's tables give come back as they bound them, those added gone; the reader's kept.
    /// Without, the reader's back. The toolbar's control, beside a reference's: they keep
    /// the reader's as one.
    pub fn use_recording_all(&mut self, on: bool) -> Result<(), String> {
        let to = match on {
            true => self.bound_recipe.clone(),
            false => match &self.mine {
                Some(mine) => mine.clone(),
                None => return Ok(()),
            },
        };
        self.switch(on, &to)
    }

    /// Takes `to` for a "use the recording's settings" control: with `on`, the reader's recipe
    /// kept where nothing has kept it yet; without, the kept one let go once taken.
    fn switch(&mut self, on: bool, to: &Recipe) -> Result<(), String> {
        self.refused_setting = None;
        let mine = self.recipe.clone();
        self.take(to)?;
        match on {
            true => {
                self.mine.get_or_insert(mine);
            }
            false => self.mine = None,
        }
        Ok(())
    }

    /// With `on`, the analysis alias `id` cites, and those it reads down to the wire
    /// (`Running::decoded_from`), take the recording's settings again, the reader's kept; without,
    /// the reader's back. An analysis stacked on the cited one keeps the reader's.
    pub fn use_recording(&mut self, id: &str, on: bool) -> Result<(), String> {
        let (_, _, k) = (self.running.alias_state(id)).ok_or_else(|| format!("no alias {id}"))?;
        let k = k.ok_or_else(|| format!("{id} cites no analysis bound"))?;
        let to = match on {
            true => {
                let chain: Vec<&str> = (self.running.decoded_from(k).into_iter())
                    .map(|j| self.running.host.name(self.running.lanes[j].id))
                    .collect();
                let mut to = self.recipe.clone();
                for a in to
                    .analyses
                    .iter_mut()
                    .filter(|a| chain.contains(&a.id.as_str()))
                {
                    if let Some(b) = self.bound_recipe.analyses.iter().find(|b| b.id == a.id) {
                        a.settings = b.settings.clone();
                    }
                }
                to
            }
            false => match &self.mine {
                Some(mine) => mine.clone(),
                None => return Ok(()),
            },
        };
        self.switch(on, &to)
    }

    /// Where alias `id` stands in this view, as a reference's line says it, its label while
    /// current, and whether the analysis it cites, or one it reads, takes other settings than the
    /// recording's; null for no alias of that id. A citation `watch` was given is one.
    pub fn alias_state(&self, id: &str) -> Json {
        let Some((look, line, k)) = self.running.alias_state(id) else {
            return Json::Null;
        };
        let differs = k.is_some_and(|k| self.running.differs(k, &self.bound_recipe, &self.recipe));
        let label = self.running.alias_label(id);
        json!({"look": look_name(look), "line": line, "label": label, "differs": differs, "mine": self.mine.is_some()})
    }

    /// Resolves the decoded item `citation` names as an alias with no fields of its own, for a
    /// page that cites it directly (`Running::watch`): `alias_state` and `use_recording` then take
    /// the citation. Its derives start at the next step. Whether it was new.
    pub fn watch(&mut self, citation: &str) -> bool {
        self.running.watch(citation)
    }

    /// The sidecar's aliases of decoded items as markers, and each one's state as a line.
    pub fn aliases(&self) -> Json {
        let markers: Vec<Json> = (self.running.cited_markers().into_iter())
            .map(marker_json)
            .collect();
        let annotations: Vec<Json> = (self.running.aliased().into_iter())
            .map(aliased_json)
            .collect();
        json!({"markers": markers, "lines": self.running.cited_lines(), "annotations": annotations})
    }

    /// The aliases that may have changed since the bind or since this last answered
    /// (`Running::take_changed`), by their place in the arrays `aliases` gives (`at`), each its
    /// `marker`, `line` and `annotation` as `aliases` gives them: what takes a copy of the bind's
    /// `aliases`, and of every answer since, to the aliases as they now are.
    pub fn aliases_changed(&mut self) -> Json {
        let changed = self.running.take_changed();
        Json::Array(
            (changed.into_iter())
                .filter_map(|i| {
                    let (marker, line, aliased) = self.running.alias_at(i)?;
                    Some(json!({"at": i, "marker": marker_json(marker), "line": line, "annotation": aliased_json(aliased)}))
                })
                .collect(),
        )
    }

    /// `w` as the decode asks for a window.
    fn asked_of(&self, w: &Window) -> Asked {
        let tb = self.running.recording.timebase();
        Asked {
            window: w.start..w.end.max(w.start.saturating_add(1)),
            width: w.width.max(1.0),
            per_second: tb.num() as f64 / tb.den() as f64,
        }
    }

    /// Takes in the window a view shows: each chain derives it where it should, as egui's
    /// worker has a chain derive the window its graph shows.
    pub fn window(&mut self, w: &Window) -> Result<(), String> {
        let asked = self.asked_of(w);
        let columns = w.columns.unwrap_or_else(|| {
            let span = (asked.window.end - asked.window.start) as f64;
            Columns {
                x0: asked.window.start as f64,
                per: span / f64::from(asked.width),
                count: asked.width.ceil() as usize,
            }
        });
        self.owed = !self.running.take_in(&asked)?;
        self.asked = Some((asked, columns));
        self.drawn = w.drawn;
        self.bit = w.bit.filter(|b| b.is_finite() && *b > 0.0).unwrap_or(BIT);
        Ok(())
    }

    /// The bytes the window `w` derives from that are not held yet, for the worker to fetch
    /// ahead: [offset, length] pairs. Where a plan needs an index page it doesn't hold, the
    /// pages it needs instead, `ready` false, for the worker to fetch before it plans again.
    pub fn plan(&self, w: &Window) -> Result<Json, String> {
        let asked = self.asked_of(w);
        self.to_fetch(|| self.running.plan(&asked))
    }

    /// What `plan` reads that isn't held yet, or the index pages it needs first, as `Session::plan`
    /// gives them.
    fn to_fetch(
        &self,
        plan: impl FnOnce() -> Result<Vec<(u64, u32)>, String>,
    ) -> Result<Json, String> {
        self.held.planning();
        let planned = plan();
        let missed = self.held.planned();
        match planned {
            Ok(ranges) => Ok(json!({"ready": true, "ranges": self.joined(ranges)})),
            Err(_) if !missed.is_empty() => {
                Ok(json!({"ready": false, "ranges": self.joined(missed)}))
            }
            Err(why) => Err(why),
        }
    }

    /// The bytes the aliases' derives from the record's checkpoints read that the file doesn't
    /// hold yet, for the worker to fetch before its first step starts them, as `plan` gives a
    /// window's: `ready` false while it needs index pages first.
    pub fn plan_cites(&self) -> Result<Json, String> {
        self.to_fetch(|| self.running.plan_cites())
    }

    /// `ranges` not held yet, in file order, those that touch or overlap as one.
    fn joined(&self, mut ranges: Vec<(u64, u32)>) -> Vec<[u64; 2]> {
        ranges.sort_unstable();
        let mut out: Vec<[u64; 2]> = vec![];
        for (o, l) in ranges {
            let l = u64::from(l);
            if self.held.holds(o, l) {
                continue;
            }
            match out.last_mut() {
                Some([a, n]) if *a + *n >= o => *n = (*n).max(o + l - *a),
                _ => out.push([o, l]),
            }
        }
        out
    }

    /// Steps the host while `more` says to and it has work, taking in what each step closed; then
    /// the panel's indexes read on. `ran` while the host had work; `changed` where a window chain
    /// was drawn in place of another or a cited marker changed. One that fails on a read can be
    /// called again, and goes on from there. One whose reads aren't here yet (`Fetch`) doesn't fail:
    /// it has done what needs none of them.
    pub fn step(&mut self, more: &mut dyn FnMut() -> bool) -> Result<Json, String> {
        self.ask_owed()?;
        let mut ran = false;
        let (mut idle, mut failed) = (false, false);
        loop {
            let did = match self.running.host.step() {
                Ok(did) => did,
                // A pass's read, which the window's chains don't wait for: they have the next turns,
                // and where theirs fail too, or none is left, nothing goes on without it.
                Err(e) => {
                    if std::mem::replace(&mut failed, true) || !self.deriving() {
                        if not_here(&e) {
                            break;
                        }
                        return Err(e.to_string());
                    }
                    continue;
                }
            };
            failed = false;
            let moved = self.running.after_step();
            self.changed |= moved;
            ran |= did;
            // A step with no work may have started some: the aliases' derives, which the bind
            // leaves to the first step, or a find's next piece, which waited for a window's.
            let rested = std::mem::replace(&mut idle, !(did || moved));
            if rested && idle || !more() {
                break;
            }
        }
        self.read_indexes();
        // The List's span once it is decoded: one refused has nothing to read.
        let listing = self.running.listed() == Some(Listing::Listed)
            && self.listed.as_ref().is_some_and(|(_, i)| !i.current());
        let reading = self.indexes.iter().any(|i| !i.current()) || listing;
        let changed = std::mem::take(&mut self.changed);
        Ok(json!({"ran": ran, "changed": changed, "reading": reading}))
    }

    /// The panel's reading of each analysis's store where the window last asked for lies, at
    /// most `READ_AT_MOST` ids between them, as egui's panel reads in a frame.
    fn read_indexes(&mut self) {
        let window = self.asked.as_ref().map_or(0..1, |(a, _)| a.window.clone());
        let r = &self.running;
        let n = r.lanes.len();
        self.indexes.resize_with(n, Index::default);
        let mut left = READ_AT_MOST;
        let share = (left / n.max(1)).max(1);
        for (k, index) in self.indexes.iter_mut().enumerate() {
            let (lane, src) = (&r.lanes[k], r.source(k, &window));
            left -= index.step(
                src.store,
                &lane.schema,
                lane.reads.is_some(),
                share.min(left),
            );
        }
        for (k, index) in self.indexes.iter_mut().enumerate() {
            if left == 0 {
                break;
            }
            if !index.current() {
                let (lane, src) = (&r.lanes[k], r.source(k, &window));
                left -= index.step(src.store, &lane.schema, lane.reads.is_some(), left);
            }
        }
        // The List's span, once decoded, with what the window's left over.
        if let Some((k, index)) = &mut self.listed
            && let (Some(lane), Some(store)) = (r.lanes.get(*k), r.listed_store(*k))
        {
            index.step(store, &lane.schema, lane.reads.is_some(), left.max(1));
        }
    }

    /// The bytes decoding `span` of analysis `a`'s chain for the List reads that the file doesn't
    /// hold yet, as `plan` gives a window's.
    pub fn list_plan(&self, a: usize, span: Range<i64>) -> Result<Json, String> {
        self.to_fetch(|| self.running.plan_list(a, &span))
    }

    /// Has analysis `a`'s chain decode exactly `span` for the panel's tab `tab`
    /// (`Running::list_span`), or with none lets the span decoded go.
    pub fn list_span(
        &mut self,
        tab: SpanFor,
        a: usize,
        span: Option<Range<i64>>,
    ) -> Result<(), String> {
        self.listed = None;
        match span {
            None => self.running.drop_list(),
            Some(span) => {
                self.running.list_span(tab, a, span)?;
                self.listed = Some((a, Index::default()));
            }
        }
        Ok(())
    }

    /// Where the span decoded for the List or the Text stands: `{tab, state, done, items, says}`,
    /// the share done while it decodes, about how many items where it holds too many, and what the
    /// tab says in place of its rows until it shows them; null where there is none. Listed once its
    /// items are read too.
    pub fn listing(&self) -> Json {
        let Some(state) = self.running.listed() else {
            return Json::Null;
        };
        let read = self.listed.as_ref().is_some_and(|(_, i)| i.read());
        let says = self.running.span_line(read);
        let (state, done, items) = match state {
            Listing::Waiting => ("waiting", None, None),
            Listing::TooMany(n) => ("too many", None, Some(n)),
            Listing::Decoding(d) => ("decoding", Some(d), None),
            Listing::Listed if !read => ("decoding", Some(1.0), None),
            Listing::Listed => ("listed", None, None),
        };
        let at_most = self.running.list_at_most();
        let tab = match self.running.list_tab() {
            Some(SpanFor::Text) => "text",
            _ => "list",
        };
        json!({"tab": tab, "state": state, "done": done, "items": items, "atMost": at_most, "says": says})
    }

    /// Finds what `typed` spells among the items of the analysis `id`, or of every one, over `span`
    /// or the whole capture, in place of what it looked for before; or nothing where it spells no
    /// word, or the decode no longer holds the analysis. `notes` is where each note starts on the
    /// axis whose words `typed` matches (`Query::matches`), for its rows to hold them too. Whether
    /// it looks for anything. It reads what the worker has fetched for it (`search_plan`,
    /// `search_on`), a piece at a time, and starts over with any change of a decode it reads.
    pub fn find(
        &mut self,
        id: Option<&str>,
        span: Option<Range<i64>>,
        typed: &str,
        notes: Vec<i64>,
    ) -> bool {
        self.looking = Query::parse(typed).map(|query| Looking {
            analysis: id.map(str::to_owned),
            span,
            query,
            notes,
        });
        self.begun[SearchFor::Find as usize] += 1;
        self.look();
        self.looking.is_some()
    }

    /// Begins the find `looking` asks for over the analyses as bound; none where they no longer hold
    /// its own.
    fn look(&mut self) {
        self.running.drop_search(SearchFor::Find);
        let Some(l) = &self.looking else {
            return;
        };
        let k = l.analysis.as_ref().map(|id| self.place(id));
        if k == Some(None) {
            self.looking = None;
            return;
        }
        let axis = (l.span.clone()).unwrap_or(0..self.running.recording.length());
        let (query, notes) = (l.query.clone(), l.notes.clone());
        self.running.find_matches(query, k.flatten(), axis, notes);
    }

    /// Finds every error of the capture (`Running::find_errors`), behind the window, the List and
    /// the find. It reads what the worker has fetched for it, as a find does, and goes on over any
    /// change of the decode.
    pub fn find_errors(&mut self) {
        self.begun[SearchFor::Errors as usize] += 1;
        self.running.find_errors();
    }

    /// Whether the search `which` waits for the bytes its next piece reads. The errors don't while
    /// the window, the List or the find reads, which the worker fetches for first.
    pub fn search_waits(&self, which: SearchFor) -> bool {
        self.running.search_waits(which)
    }

    /// The bytes the next piece of the search `which` reads that the file doesn't hold yet, as
    /// `plan` gives a window's; and where that piece ends, `to`, and `analysis`, the place of the
    /// one whose chain it is of, for `search_on`: null where the search waits for nothing.
    pub fn search_plan(&self, which: SearchFor) -> Result<Json, String> {
        let held = |o, l| self.held.holds(o, u64::from(l));
        let (mut to, mut analysis) = (None, None);
        let mut plan = self.to_fetch(|| {
            let piece = (self.running).plan_search(which, self.with.find_bytes, held)?;
            Ok(piece.map_or(vec![], |p| {
                (to, analysis) = (Some(p.to), Some(p.root));
                p.ranges
            }))
        })?;
        plan["to"] = json!(to);
        plan["analysis"] = json!(analysis);
        Ok(plan)
    }

    /// The worker has fetched the piece of the search `which` that is of analysis `a`'s chain and
    /// ends at `to`: it reads that.
    pub fn search_on(&mut self, which: SearchFor, a: usize, to: i64) {
        self.running.search_on(which, a, to);
    }

    /// Where the search `which` stands, for the worker to tell the page as it changes: `{n, found,
    /// full, at, over, says}`. `n` tells one search from the next, `full` says that it stopped at
    /// the most it holds, `at` is how far on the axis everything is found, and `says` is why some
    /// may be missing once it is `over`. Null where there is none.
    pub fn search(&self, which: SearchFor) -> Json {
        let Some(s) = self.running.search(which) else {
            return Json::Null;
        };
        json!({
            "n": self.begun[which as usize],
            "found": s.count(),
            "full": s.full(),
            "at": s.through() as f64,
            "over": s.over(),
            "says": self.running.search_short(which),
        })
    }

    /// Where each error of analysis `a` starts on the axis, in order of time: what a view marks.
    pub fn error_ticks(&self, a: usize) -> Vec<f64> {
        let r = &self.running;
        let found = r.search(SearchFor::Errors).into_iter();
        (found.flat_map(|s| s.rows(None)))
            .filter_map(|hit| match hit {
                Hit::Item(k, m) if k == a => Some(r.lanes[k].map.axis_saturating(m.start) as f64),
                _ => None,
            })
            .collect()
    }

    /// Rows `rows` of the search `which`, in order of time: each an item as `list` gives one, with
    /// the place of its `analysis`, or a `note` by its place among those the find was given. Those
    /// that `narrowed` leaves, `total` in all, and which `row` the item `at` is. `groups` are what a
    /// view may narrow them to, each with its count of all there are (`Search::groups`), and
    /// `stretch` what the rows' small traces cover, `[before, length]` (`Search::stretch`). `line`
    /// is what stands over a find's rows. Null where there is no such search.
    pub fn found(
        &self,
        which: SearchFor,
        narrowed: Narrowed,
        rows: Range<usize>,
        at: Option<Placed>,
    ) -> Json {
        let r = &self.running;
        let Some(s) = r.search(which) else {
            return Json::Null;
        };
        let group = narrowed.group.clone().map(Common::from);
        let shown = hits(s, group.as_ref(), &narrowed);
        let kinds = s.lane().is_none_or(|k| {
            let all = r.lanes[k].schema.kinds.len();
            all.saturating_sub(narrowed.hidden.len()) > 1
        });
        let tb = r.recording.timebase();
        let of = |hit: &Hit<'_>| match *hit {
            Hit::Item(k, m) => {
                let lane = &r.lanes[k];
                let row = m.row(&lane.schema, &lane.map, tb, kinds);
                let row = row_json(m.id, &row, &lane.map, m.start, m.end);
                joined(row, [("analysis", json!(k))])
            }
            Hit::Note(n) => json!({"note": n}),
        };
        let out = (shown.iter().skip(rows.start).take(rows.len())).map(of);
        let out: Vec<Json> = out.collect();
        let row = at.and_then(|at| {
            let id = at.key.id();
            shown.iter().position(|hit| match hit {
                Hit::Item(k, m) => m.id == id && at.analysis.is_none_or(|a| a == *k),
                Hit::Note(_) => false,
            })
        });
        let groups = s.groups().iter();
        let groups: Vec<Json> = groups
            .map(|g| json!({"of": GroupKey::from(&g.of), "count": g.count}))
            .collect();
        let line = (which == SearchFor::Find).then(|| r.find_line(shown.len()));
        let page = json!({
            "reading": false,
            "total": shown.len(),
            "row": row,
            "header": Row::header(kinds),
            "line": line.flatten(),
            "over": s.over(),
            "says": r.search_short(which),
            "groups": groups,
            "stretch": s.stretch().map(|s| [s.before, s.length]),
        });
        joined(page, [("rows", Json::Array(out))])
    }

    /// Where each row that `found` gives of the search `which` starts on the axis, in their order,
    /// and then where each ends: where it starts, for a note or an item whose end isn't known.
    pub fn found_spans(&self, which: SearchFor, narrowed: &Narrowed) -> Vec<f64> {
        let r = &self.running;
        let Some(s) = r.search(which) else {
            return vec![];
        };
        let notes = self.looking.as_ref().map_or(&[][..], |l| &l.notes);
        let at = |hit: Hit<'_>| match hit {
            Hit::Item(k, m) => {
                let axis = |t| r.lanes[k].map.axis_saturating(t);
                Some((axis(m.start), axis(m.end.unwrap_or(m.start))))
            }
            Hit::Note(n) => notes.get(n).map(|&t| (t, t)),
        };
        let group = narrowed.group.clone().map(Common::from);
        spans(hits(s, group.as_ref(), narrowed).into_iter().filter_map(at))
    }

    /// The entries of the view's foot, in their order (`foot`), beside `notes` notes that a reader
    /// may add to where they `may_write`: what each `opens`, a decoder's with its `analysis`' place,
    /// its `name`, whether its list is of `text`, and its `count`, null where nobody counts it, else
    /// what it `says`, the `widest` it may come to say, and whether it still `grows`.
    pub fn foot(&mut self, notes: usize, may_write: bool) -> Json {
        let entries = foot(Some(&mut self.running), notes, may_write);
        let entries = entries.into_iter().map(|e| {
            let (opens, analysis) = match e.opens {
                Opens::Find => ("find", None),
                Opens::Errors => ("errors", None),
                Opens::Decoder(k) => ("decoder", Some(k)),
                Opens::Notes => ("notes", None),
            };
            let count = e.count.map(
                |c| json!({"says": c.says, "widest": c.widest, "grows": c.grows}),
            );
            json!({"opens": opens, "analysis": analysis, "name": e.name, "count": count, "text": e.text})
        });
        Json::Array(entries.collect())
    }

    /// What each analysis draws over the window last asked for: how many of each row's items
    /// start in each column where they would crowd, else each item that meets it, on its lane,
    /// with the labels it tries, its parts, and the paint of who drives the wire. An analysis
    /// crowded there, or whose chain leaves the window to the counts, draws its rows of summary
    /// kinds as items beside the other rows' counts, from its summaries, where few enough meet the
    /// window (`summary_rows`). An item on a row of more than one lane keeps the lane it took in
    /// the last answer the view drew while it stays in the window (`Kept`, `Window::drawn`).
    pub fn answer(&mut self) -> Json {
        let every: Vec<usize> = (0..self.running.lanes.len()).collect();
        self.answer_of(&every)
    }

    /// What `answer` gives for the analyses at places `only` alone, in place order.
    pub fn answer_of(&mut self, only: &[usize]) -> Json {
        let Some((asked, columns)) = &self.asked else {
            return json!([]);
        };
        let w = &asked.window;
        let deriving: Vec<bool> = (0..self.running.lanes.len())
            .map(|k| self.deriving_lane(k, w))
            .collect();
        let r = &self.running;
        // What the last answer laid, of the analyses still bound.
        let bound = |id: &AnalysisId| r.lanes.iter().any(|l| l.id == *id);
        self.kept.retain(|id, _| bound(id));
        self.wrongs.retain(|id, _| bound(id));
        let (kept, wrongs, drawn) = (&mut self.kept, &mut self.wrongs, self.drawn);
        let tb = r.recording.timebase();
        let per = (w.end - w.start) as f64 / f64::from(asked.width);
        let lanes: Vec<Json> = (0..r.lanes.len())
            .filter(|k| only.contains(k))
            .map(|k| {
                let lane = &r.lanes[k];
                let src = r.source(k, w);
                let map = lane.map;
                let axis = |t: Tick| map.axis_saturating(t);
                let lost: Vec<[f64; 2]> = (src.lost.iter())
                    .map(|l| [axis(l.start) as f64, axis(l.end) as f64])
                    .collect();
                let stopped = src
                    .stopped
                    .map(|s| json!({"at": axis(s.at) as f64, "said": r.stop_tip(k, s)}));
                let mut out = json!({
                    "analysis": k,
                    "settled": tick(src.settled).map(|_| axis(src.settled) as f64),
                    "lost": lost,
                    "stopped": stopped,
                    "provisional": src.provisional,
                    "deriving": deriving[k],
                    "skipped": r.skipped.get(lane.root).is_some_and(Option::is_some),
                    "waits": r.waits_for(k),
                });
                let o = out.as_object_mut().expect("an object");
                let (n_lanes, rows) = lane.schema.layout();
                let mut laid = Lanes::new(n_lanes, &rows);
                // An answer the view won't draw keeps nothing, and is laid as though nothing were
                // kept.
                let mut unkept = Kept::default();
                let kept = match drawn {
                    true => kept.entry(lane.id).or_default(),
                    false => &mut unkept,
                };
                let ticks = |item: &Item| {
                    let end = item.end.unwrap_or(src.settled);
                    (item.id, axis(item.start) as f64, axis(end) as f64)
                };
                let drawing = Drawing {
                    lane,
                    items: src.items,
                    wrong: wrongs_of(wrongs, lane, src.store),
                    settled: src.settled,
                    provisional: src.provisional,
                    tb,
                    per,
                    bit: self.bit,
                };
                if src.counted(w, asked.width) {
                    let summaries = r.summaries_of(k).map(|s| s.items());
                    let drawn = summaries.map(|s| {
                        let reach = r.summary_reach(k);
                        summary_rows(&lane.schema, s, &reach, &map, w, asked.width, src.settled)
                    });
                    let drawn = drawn.unwrap_or_default();
                    let d = src.density;
                    let mut answered = vec![];
                    for (r, &n) in d.rows().iter().enumerate() {
                        if drawn.rows.contains(&n) {
                            continue;
                        }
                        let scale = d.row_scale(r, columns.per);
                        let Some((_, lanes)) =
                            (lane.schema.kinds.iter().zip(&rows)).find(|(k, _)| k.row == n)
                        else {
                            continue;
                        };
                        let (mut counts, mut marked) = (vec![], vec![]);
                        for c in 0..columns.count {
                            let x0 = columns.x0 + c as f64 * columns.per;
                            let a = x0.floor() as i64;
                            let b = ((x0 + columns.per).floor() as i64).max(a + 1);
                            let (n, m) = d.row_count(r, scale, a, b);
                            counts.push(n);
                            marked.push(m);
                        }
                        // A row with nothing in the window is left out.
                        if counts.iter().chain(&marked).any(|&n| n > 0) {
                            answered.push(json!({
                                "lane": lanes.start,
                                "lanes": lanes.len(),
                                "counts": counts,
                                "marked": marked,
                            }));
                        }
                    }
                    let density = joined(json!({}), [("rows", Json::Array(answered))]);
                    o.insert("density".into(), density);
                    if let (false, Some(store)) = (drawn.rows.is_empty(), summaries) {
                        let ticked: Vec<_> = drawn.items.iter().map(|&i| ticks(i)).collect();
                        let at = kept.lay(&mut laid, &ticked, src.provisional);
                        let items: Vec<Json> = (drawn.items.iter().zip(at))
                            .map(|(i, &at)| drawing.item(i, store, at, laid.row(i.id.kind)))
                            .collect();
                        o.insert("items".into(), Json::Array(items));
                    } else {
                        kept.lay(&mut laid, &[], src.provisional);
                    }
                    return out;
                }
                let meeting: Vec<&Item> =
                    (src.density.meeting(src.items, &map, w, src.settled)).collect();
                let ticked: Vec<_> = meeting.iter().map(|&i| ticks(i)).collect();
                let at = kept.lay(&mut laid, &ticked, src.provisional);
                let items: Vec<Json> = (meeting.iter().zip(at))
                    .map(|(&i, &at)| drawing.item(i, src.items, at, laid.row(i.id.kind)))
                    .collect();
                o.insert("items".into(), Json::Array(items));
                let paint: Vec<[f64; 3]> =
                    driver_paint(&lane.schema, src.items, src.density, &map, w, asked.width)
                        .into_iter()
                        .map(|d| [f64::from(d.role), d.span.start as f64, d.span.end as f64])
                        .collect();
                o.insert("paint".into(), json!(paint));
                out
            })
            .collect();
        Json::Array(lanes)
    }

    /// Whether a chain is still deriving the window last asked for, for any analysis.
    pub fn deriving(&self) -> bool {
        let Some((asked, _)) = &self.asked else {
            return false;
        };
        (0..self.running.lanes.len()).any(|k| self.deriving_lane(k, &asked.window))
    }

    /// The analyses, by place, that no longer derive the window last asked for: those whose own
    /// run is ready, ahead of the analyses stacked on them.
    pub fn taken(&self) -> Json {
        let Some((asked, _)) = &self.asked else {
            return json!([]);
        };
        let w = &asked.window;
        json!(
            (0..self.running.lanes.len())
                .filter(|&k| !self.deriving_lane(k, w))
                .collect::<Vec<_>>()
        )
    }

    /// Whether analysis `k` still waits on a chain deriving a span that holds `w`.
    fn deriving_lane(&self, k: usize, w: &Range<i64>) -> bool {
        self.owed || self.running.deriving(k, w)
    }

    /// Item `key` of analysis `a` in full, as the Selected tab shows it; null where the store
    /// the window last asked for meets holds no such item.
    pub fn select(&self, a: usize, key: Key) -> Json {
        let r = &self.running;
        let window = self.window_asked();
        let Some(lane) = r.lanes.get(a) else {
            return Json::Null;
        };
        let id = key.id();
        let Some(item) = r.item_in(a, &window, &id) else {
            return Json::Null;
        };
        let analyses: Vec<Panelled<'_>> = (0..r.lanes.len())
            .map(|k| {
                let l = &r.lanes[k];
                Panelled {
                    id: r.host.name(l.id),
                    name: &l.name,
                    schema: &l.schema,
                    labels: &l.labels,
                    items: r.source(k, &window).items,
                    reads: l.reads,
                    map: l.map,
                }
            })
            .collect();
        let found = match self.indexes.len() == r.lanes.len() {
            true => Found::of(&self.indexes, r.lanes.iter().map(|l| l.reads), (a, id)),
            false => Found::reading(),
        };
        let tb = r.recording.timebase();
        let mut sel = selected::selected(&analyses, &found, a, item, tb);
        let src = r.source(a, &window);
        if unknown_end(item, src.provisional) {
            sel.status = END_UNKNOWN.to_owned();
        }
        // An item from the summaries alone isn't among the window's: others may lie between it and
        // the nearest of those.
        if !src.items.contains_key(&id) {
            (sel.previous, sel.next) = (None, None);
        }
        let spanned = item.fields.iter().filter(|f| f.span.is_some());
        let parts: Vec<Json> = (spanned.zip(&sel.parts))
            .map(|(f, p)| {
                let (elements, more) = part_elements(&lane.schema, &lane.map, tb, item, f);
                let elements: Vec<Json> = (elements.into_iter())
                    .map(|(n, v, at)| json!([n, v, at]))
                    .collect();
                json!({
                    "title": p.title,
                    "when": p.when,
                    "driver": p.driver,
                    "elements": elements,
                    "more": more,
                })
            })
            .collect();
        let at = |b: usize, id: Id| {
            let (start, end, frame_end) = self.position(b, id, &window);
            json!({"analysis": b, "key": Key::from(id), "start": start, "end": end, "frameEnd": frame_end})
        };
        let links: Vec<Json> = (sel.links.iter())
            .map(|l| json!({"role": l.role, "citation": l.citation, "name": l.name, "target": l.target.map(|(b, id)| at(b, id))}))
            .collect();
        let readers: Vec<Json> = (sel.readers.iter())
            .map(|rd| json!({"at": at(rd.analysis, rd.id), "title": rd.title, "fields": rd.fields}))
            .collect();
        let (start, end, frame_end) = self.position(a, id, &window);
        // Whether previous and next may find one past the window's items.
        let (earlier, later) = r.row_beyond(a, item.id.kind, item.start);
        json!({
            "analysis": a,
            "key": key,
            "start": start,
            "end": end,
            "frameEnd": frame_end,
            "cut": item.cut.map(|c| c.code()),
            "kind": sel.kind,
            "summary": lane.schema.kind(item.id.kind).is_some_and(|k| k.summary),
            "heading": sel.heading,
            "when": sel.when,
            "status": sel.status,
            "marked": sel.marked,
            "citation": sel.citation,
            "fields": sel.fields,
            "parts": parts,
            "unknowns": sel.unknowns,
            "links": links,
            "readers": readers,
            "moreReaders": sel.more_readers,
            "previous": sel.previous.map(|id| at(a, id)),
            "next": sel.next.map(|id| at(a, id)),
            "beyond": {"previous": earlier, "next": later},
            "reading": sel.reading,
            "provisional": src.provisional,
            "text": sel.as_text(),
        })
    }

    fn position(
        &self,
        k: usize,
        id: Id,
        window: &Range<i64>,
    ) -> (Option<f64>, Option<f64>, Option<f64>) {
        let r = &self.running;
        let Some(item) = r.item_in(k, window, &id) else {
            return (None, None, None);
        };
        let axis = |t| r.lanes[k].map.axis_saturating(t) as f64;
        let frame_end = item
            .end
            .unwrap_or_else(|| r.source(k, window).settled.max(item.start));
        (
            Some(axis(item.start)),
            item.recorded_end().map(axis),
            Some(axis(frame_end)),
        )
    }

    /// The item `citation` names, for a view setting its selection: the analysis's place, the
    /// item's key and its anchor on the axis, and the item in full where the store the window last
    /// asked for holds it. Where it doesn't, why not, and the window to show for the decode to
    /// hold it there (`Running::window_for`), narrowed from `shown`, the window and width the view
    /// shows, where it gives them, else from the window last asked for, else from the whole
    /// recording at 1000 points; where it names none of the analyses bound, why.
    pub fn cite(&self, citation: &str, shown: Option<&Window>) -> Json {
        let r = &self.running;
        let (k, id) = match r.find(citation) {
            Ok(at) => at,
            Err(why) => return json!({"why": format!("{citation}: {why}")}),
        };
        let anchor = r.lanes[k].map.axis_saturating(id.anchor);
        let selected = self.select(k, Key::from(id));
        let (why, window) = match selected.is_null() {
            false => (None, None),
            true => {
                let asked = match (shown, &self.asked) {
                    (Some(w), _) => self.asked_of(w),
                    (None, Some((asked, _))) => asked.clone(),
                    (None, None) => {
                        let tb = r.recording.timebase();
                        Asked {
                            window: 0..r.recording.length().max(1),
                            width: 1000.0,
                            per_second: tb.num() as f64 / tb.den() as f64,
                        }
                    }
                };
                let w = r.window_for(k, anchor, &asked);
                let why =
                    format!("{citation}: missing, the decode holds no such item at its anchor");
                (Some(why), Some([w.start as f64, w.end as f64]))
            }
        };
        json!({
            "analysis": k,
            "key": Key::from(id),
            "anchor": anchor as f64,
            "selected": selected,
            "why": why,
            "window": window,
        })
    }

    /// The window in which analysis `a` draws its items about axis tick `at` apart, as boxes
    /// (`Running::window_apart`), narrowed from `shown`, the window and width the view shows:
    /// `[start, end]`, or null where it has no such analysis.
    pub fn apart(&self, a: usize, at: i64, shown: &Window) -> Json {
        if a >= self.running.lanes.len() {
            return Json::Null;
        }
        let w = self.running.window_apart(a, at, &self.asked_of(shown));
        json!([w.start as f64, w.end as f64])
    }

    /// The nearest stretch of axis ticks past `at`, or before it where not `next`, where
    /// analysis `a`'s row of kind `kind` counts items (`Running::row_stretch`):
    /// `{stretch: [start, end] | null, whole}`, `whole` where those counts cover that way to the
    /// recording's end, rather than as far as the pass has come.
    pub fn stretch(&self, a: usize, kind: u16, at: i64, next: bool) -> Json {
        let (stretch, whole) = self.running.row_stretch(a, KindId(kind), at, next);
        json!({
            "stretch": stretch.map(|r| [r.start as f64, r.end as f64]),
            "whole": whole,
        })
    }

    fn window_asked(&self) -> Range<i64> {
        self.asked.as_ref().map_or(0..1, |(a, _)| a.window.clone())
    }

    /// The reading of the span decoded for `tab` over analysis `a`, where there is one.
    fn spanned(&self, tab: SpanFor, a: usize) -> Option<&Index> {
        (self.listed.as_ref())
            .filter(|(k, _)| *k == a && self.running.list_tab() == Some(tab))
            .map(|(_, i)| i)
    }

    /// Whether the window last asked for, zoomed out, counts analysis `a`'s items rather than
    /// holding them.
    fn counted(&self, a: usize) -> bool {
        self.asked.as_ref().is_some_and(|(asked, _)| {
            let w = &asked.window;
            self.running.source(a, w).counted(w, asked.width)
        })
    }

    /// Rows `from..to` of analysis `a`'s List, its kinds `hidden` left out, or only the items
    /// holding a condition, the row of `item` where it lists it, and why it shows none where it
    /// shows none (`says`): none while its store is still being read. An analysis no longer held
    /// has none, and isn't being read: the page asks again while one is.
    /// With `span`, the rows of the span decoded for the List (`list_span`), while it is listed.
    pub fn list(
        &self,
        a: usize,
        hidden: &[u16],
        conditions: bool,
        rows: Range<usize>,
        item: Option<Key>,
        span: bool,
    ) -> Json {
        let r = &self.running;
        let none = |reading: bool| {
            json!({
                "reading": reading, "total": 0, "rows": [], "row": null, "header": null,
                "stretch": null, "says": list_empty(!reading, 0, span, false),
            })
        };
        let Some(lane) = r.lanes.get(a) else {
            return none(false);
        };
        let hidden: Vec<KindId> = hidden.iter().map(|&k| KindId(k)).collect();
        let Some((shown, items)) = self.shown(a, &hidden, conditions, span) else {
            return none(true);
        };
        let kinds = lane.schema.kinds.len().saturating_sub(hidden.len()) > 1;
        let tb = r.recording.timebase();
        let out: Vec<Json> = (shown.rows(rows).into_iter())
            .filter_map(|id| {
                let item = items.get(&id)?;
                let row = Row::of(
                    &lane.schema,
                    &lane.labels,
                    items,
                    item,
                    &lane.map,
                    tb,
                    kinds,
                );
                Some(row_json(id, &row, &lane.map, item.start, item.end))
            })
            .collect();
        let row = item.and_then(|k| shown.row(k.id()));
        let counted = !span && self.counted(a);
        let listed = (r.list_axis().filter(|_| span).cloned()).unwrap_or(self.window_asked());
        let says = list_empty(true, shown.len(), span, counted)
            .map(|none| r.stopped_before(a, &listed).unwrap_or(none.into()));
        let page = json!({
            "reading": false,
            "total": shown.len(),
            "row": row,
            "header": Row::header(kinds),
            "says": says,
            "stretch": self.stretch_of(lane, shown.rows(0..STRETCH_ROWS).iter().map(|id| {
                let item = items.get(id)?;
                Some((item.start, item.end?))
            })),
        });
        joined(page, [("rows", Json::Array(out))])
    }

    /// The rows `list` gives and the items they are of; none while their store is being read.
    fn shown<'a>(
        &'a self,
        a: usize,
        hidden: &'a [KindId],
        conditions: bool,
        span: bool,
    ) -> Option<(Shown<'a>, &'a BTreeMap<Id, Item>)> {
        let r = &self.running;
        let window = self.window_asked();
        if span {
            let index = self.spanned(SpanFor::List, a).filter(|i| i.read())?;
            return Some((index.shown(hidden, conditions), r.listed_store(a)?.items()));
        }
        let index = self.indexes.get(a).filter(|i| i.read())?;
        let source = r.source(a, &window);
        let met = index.meeting(source.store, &r.lanes.get(a)?.map, &window);
        Some((index.shown(hidden, conditions).within(met), source.items))
    }

    /// Where each row that `list` gives starts on the axis and where each ends, as `found_spans`
    /// gives them; none while their store is being read.
    pub fn list_spans(&self, a: usize, hidden: &[u16], conditions: bool, span: bool) -> Vec<f64> {
        let hidden: Vec<KindId> = hidden.iter().map(|&k| KindId(k)).collect();
        let Some((shown, items)) = self.shown(a, &hidden, conditions, span) else {
            return vec![];
        };
        let axis = |t| self.running.lanes[a].map.axis_saturating(t);
        spans((shown.rows(0..shown.len()).iter()).filter_map(|id| {
            let item = items.get(id)?;
            Some((axis(item.start), axis(item.end.unwrap_or(item.start))))
        }))
    }

    /// The stretch the small traces of a list share (`Stretch::of`) whose first rows are `rows`,
    /// each its start and end on `lane`'s timeline, none where the end isn't known.
    fn stretch_of(
        &self,
        lane: &Lane,
        rows: impl Iterator<Item = Option<(Tick, Tick)>>,
    ) -> [i64; 2] {
        let axis = |t| lane.map.axis_saturating(t);
        let lengths = rows.map(|r| r.map(|(start, end)| axis(end).saturating_sub(axis(start))));
        let s = Stretch::of(lengths, self.running.recording.length());
        [s.before, s.length]
    }

    /// What a list of analysis `a` too long to hold is drawn from (`Listing::TooMany`): how many
    /// `items` its whole chain counts, parts included, as `list_span` counts them, and in each of
    /// `columns` equal spans of the recording; and what each of its own `rows` counts, by the kinds
    /// it draws and whether they are `errors`.
    pub fn tally(&self, a: usize, columns: usize) -> Json {
        let r = &self.running;
        let Some(lane) = r.lanes.get(a) else {
            return Json::Null;
        };
        fn counts(l: &Lane) -> &Density {
            l.overview.as_ref().unwrap_or(&l.tally)
        }
        let every = |d: &Density, from: i64, to: i64| -> u64 {
            (0..d.rows().len())
                .map(|k| d.row_count(k, d.row_scale(k, 0.0), from, to).0)
                .sum()
        };
        let chain = |from: i64, to: i64| -> u64 {
            let lanes = r.lanes.iter().filter(|l| l.root == lane.root);
            lanes.map(|l| every(counts(l), from, to)).sum()
        };
        let (whole, n) = (i128::from(r.recording.length()), columns.max(1) as i128);
        let edge = |k: i128| (whole * k / n) as i64;
        let held: Vec<u64> = (0..n).map(|k| chain(edge(k), edge(k + 1))).collect();
        let own = counts(lane);
        let rows: Vec<Json> = (own.rows().iter().enumerate())
            .map(|(k, &row)| {
                let scale = own.row_scale(k, f64::INFINITY);
                let kinds = lane
                    .schema
                    .kinds
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| d.row == row);
                let (kinds, errors): (Vec<usize>, Vec<bool>) =
                    kinds.map(|(k, d)| (k, d.error)).unzip();
                json!({
                    "kinds": kinds,
                    "errors": errors.iter().all(|&e| e),
                    "count": own.row_count(k, scale, i64::MIN, i64::MAX).0,
                })
            })
            .collect();
        json!({"items": chain(0, r.recording.length()), "columns": held, "rows": rows})
    }

    /// Lines `from..to` of the text of analysis `a`'s items of kind `kind`, each with its start on
    /// the axis and as a time, and the item each character came from, and why it shows none where
    /// it shows none (`says`): none while its store is still being read, and an analysis no longer
    /// held is answered as `list` answers it. The lines are those of the span decoded for the Text
    /// (`list_span`) where one is, else the window's. `counted` where a span is, or where the
    /// window counts its items and needs one: until that is read, `says` how far it has come, none
    /// where it wasn't asked for. `stretch` is as `list` gives it, a line's own items its item.
    pub fn text(&self, a: usize, kind: u16, lines: Range<usize>, columns: usize) -> Json {
        let r = &self.running;
        let Some(lane) = r.lanes.get(a) else {
            return json!({
                "reading": false, "counted": false, "total": 0, "lines": [], "stretch": null,
                "says": text_empty(true, 0),
            });
        };
        let (index, counted) = self.texted(a);
        let Some(read) = index.filter(|i| i.read()) else {
            let (refused, says) = match (counted, index) {
                (false, _) => (false, text_empty(false, 0).map(str::to_owned)),
                (true, None) => (false, None),
                // A window with too many items is never read.
                (true, Some(_)) => (
                    matches!(r.listed(), Some(Listing::TooMany(_))),
                    r.span_line(false),
                ),
            };
            return json!({
                "reading": !refused, "counted": counted, "total": 0, "lines": [], "says": says,
                "stretch": null,
            });
        };
        let all = read.lines(KindId(kind));
        let columns = if columns == 0 { usize::MAX } else { columns };
        let rows = wrapped(all, columns);
        let tb = r.recording.timebase();
        // Asked past the end, or backwards, it answers no lines, as `list` answers no rows.
        let from = lines.start.min(rows.len());
        let range = from..lines.end.clamp(from, rows.len());
        let window = self.window_asked();
        let out: Vec<Json> = (rows[range].iter())
            .map(|&(k, at)| {
                let l = &all[k];
                let (items, from) = l.items();
                let text: String = l.text.chars().skip(at).take(columns).collect();
                let from = &from[at.min(from.len())..(at.saturating_add(columns)).min(from.len())];
                let items: Vec<Json> = (items.into_iter())
                    .map(|id| {
                        let (start, end, frame_end) = self.position(a, id, &window);
                        json!({
                            "key": Key::from(id),
                            "start": start,
                            "end": end,
                            "frameEnd": frame_end,
                            "doubted": l.doubted.contains(&id),
                        })
                    })
                    .collect();
                // A line's later rows carry no time: they go on from the row above.
                let time = match at {
                    0 => escapement_tickwave_present::time(&lane.map, tb, l.start),
                    _ => String::new(),
                };
                let row = json!({
                    "start": lane.map.axis_saturating(l.start) as f64,
                    "from": from,
                });
                let moved = [
                    ("time", Json::String(time)),
                    ("text", Json::String(text)),
                    ("items", Json::Array(items)),
                ];
                joined(row, moved)
            })
            .collect();
        let says = text_empty(true, rows.len())
            .map(|none| r.stopped_before(a, &window).unwrap_or(none.into()));
        let stretch = self.stretch_of(
            lane,
            (all.iter()).map(|l| Some((l.start, self.line_end(a, l, &window)?))),
        );
        let page = json!({
            "reading": false, "counted": counted, "total": rows.len(), "says": says, "stretch": stretch,
        });
        joined(page, [("lines", Json::Array(out))])
    }

    /// What analysis `a`'s text is read from, none where it needs a span decoded, and whether that
    /// is one (`text`).
    fn texted(&self, a: usize) -> (Option<&Index>, bool) {
        match self.spanned(SpanFor::Text, a) {
            Some(span) => (Some(span), true),
            None if self.counted(a) => (None, true),
            None => (self.indexes.get(a), false),
        }
    }

    /// Where the last item of line `l` of analysis `a`'s text ends, on its timeline.
    fn line_end(&self, a: usize, l: &Line, window: &Range<i64>) -> Option<Tick> {
        let item = (self.running).item_in(a, window, l.from.last()?)?;
        item.end
    }

    /// Where the line of each row that `text` gives starts on the axis and where it ends, as
    /// `found_spans` gives them; none while the text is being read.
    pub fn text_spans(&self, a: usize, kind: u16, columns: usize) -> Vec<f64> {
        let Some(lane) = self.running.lanes.get(a) else {
            return vec![];
        };
        let Some(read) = self.texted(a).0.filter(|i| i.read()) else {
            return vec![];
        };
        let lines = read.lines(KindId(kind));
        let columns = if columns == 0 { usize::MAX } else { columns };
        let window = self.window_asked();
        let axis = |t| lane.map.axis_saturating(t);
        spans(wrapped(lines, columns).into_iter().map(|(k, _)| {
            let l = &lines[k];
            let end = self.line_end(a, l, &window).unwrap_or(l.start);
            (axis(l.start), axis(end))
        }))
    }

    /// Analysis `k`'s settings as bound, each of `values` in place of its own: a value the reader
    /// gave, typed or not. Where one isn't a value its setting takes, that setting, and why, with
    /// what it takes.
    fn given_settings(
        &self,
        k: usize,
        values: &serde_json::Map<String, Json>,
    ) -> Result<Result<Vec<(String, Setting)>, Refused>, String> {
        let r = &self.running;
        let lane = r.lanes.get(k).ok_or(NO_SUCH_ANALYSIS)?;
        let def = r.host.definition(lane.id);
        let mut settings = held(def, r.host.settings(lane.id));
        for (name, v) in values {
            let decl = (def.settings.iter())
                .find(|d| d.name.as_ref() == name.as_str())
                .ok_or_else(|| format!("{} takes no setting {name:?}", def.name))?;
            let value = match settings::value(decl, &given(v)) {
                Ok(value) => value,
                Err(takes) => return Ok(Err(Refused::setting(0, decl, takes))),
            };
            match settings.iter_mut().find(|(n, _)| n == name) {
                Some(slot) => slot.1 = value,
                None => settings.push((name.clone(), value)),
            }
        }
        Ok(Ok(settings))
    }

    /// `tables` with each setting a page gave, typed or not, as a table writes it, held to its
    /// decoder's setting: where one isn't a value its setting takes, that setting of that table,
    /// and why, with what it takes.
    fn given_tables(&self, tables: Vec<Table>) -> Result<Vec<Table>, Refused> {
        (tables.into_iter().enumerate())
            .map(|(k, mut t)| {
                let Some(e) = self.with.registry.find(&t.decoder, t.version) else {
                    return Ok(t);
                };
                for (name, v) in t.settings.iter_mut() {
                    let Some(decl) = e
                        .definition()
                        .settings
                        .iter()
                        .find(|d| d.name.as_ref() == name)
                    else {
                        continue;
                    };
                    let value = settings::value(decl, &given(v))
                        .map_err(|takes| Refused::setting(k, decl, takes))?;
                    *v = setting_json(&value);
                }
                Ok(t)
            })
            .collect()
    }

    /// Makes a change the reader asked for, of an analysis by its id: `{"settings": {"analysis",
    /// "values"}}`, `{"edit": {"analysis", "inputs", "values"}}`, `{"add": tables}`, `{"remove":
    /// analysis}`, `{"move": {"analysis", "to"}}`, its place among its siblings, or `{"preset":
    /// name}`. A removal, or an edit that moves a port, binds the analyses afresh; a move decodes
    /// nothing. Why a change was refused shows in `analyses`.
    ///
    /// False where the decode no longer holds the analysis, as where Remove is pressed twice before
    /// the page has heard of the first: nothing changes.
    pub fn change(&mut self, change: &Json) -> Result<bool, String> {
        let of = (["settings", "edit", "move", "input"].into_iter())
            .find_map(|op| Some(&change.get(op)?["analysis"]))
            .or_else(|| change.get("remove"));
        let k = match of {
            None => None,
            Some(id) => {
                let k = self.place(id.as_str().ok_or("no analysis")?);
                if k.is_none() {
                    return Ok(false);
                }
                k
            }
        };
        self.refused_setting = None;
        let Some(change) = self.asked(change, k)? else {
            return Ok(true);
        };
        // Analyses added are checked whole before any binds, so a preset refused at its second
        // leaves nothing of its first.
        let change = match change {
            Change::Add(added) => {
                let added = match tab_added(
                    &self.recipe,
                    self.running.generators(),
                    &added,
                    &self.with.registry,
                ) {
                    Ok(rest) => rest,
                    Err(why) => {
                        self.refused = Some(why);
                        return Ok(true);
                    }
                };
                let mut with = self.recipe.clone();
                with.analyses.extend(added.analyses.iter().cloned());
                if let Err(why) = self.running.check(&with) {
                    self.refused = Some(why);
                    return Ok(true);
                }
                Change::Add(added)
            }
            other => other,
        };
        // No change of the reader's: what "Use the recording's settings" kept stays.
        let unchanged = self.running.unchanged(&change);
        self.change_to(change)?;
        if self.refused.is_none() && !unchanged {
            self.mine = None;
        }
        Ok(true)
    }

    /// The place of the analysis `id`, where the decode holds it.
    fn place(&self, id: &str) -> Option<usize> {
        let r = &self.running;
        r.lanes.iter().position(|l| r.host.name(l.id) == id)
    }

    /// The change `change` asks for of the analysis at `k`, read from its JSON: none where it is
    /// refused, with why in `refused`, as a setting's value its setting doesn't take or tables that
    /// don't check are.
    fn asked(&mut self, change: &Json, k: Option<usize>) -> Result<Option<Change>, String> {
        let k = k.ok_or("no analysis");
        let change = if let Some(s) = change.get("settings") {
            let k = k?;
            let values = (s.get("values").and_then(Json::as_object)).ok_or("no values")?;
            // A value the reader gave, typed or not: one its setting doesn't take is refused with
            // what it takes.
            match self.given_settings(k, values)? {
                Ok(settings) => Change::Settings(k, settings),
                Err(r) => {
                    self.refuse(r);
                    return Ok(None);
                }
            }
        } else if let Some(e) = change.get("edit") {
            let k = k?;
            let none = serde_json::Map::new();
            let values = e.get("values").and_then(Json::as_object).unwrap_or(&none);
            let inputs: Vec<(String, Option<String>)> = (e.get("inputs").and_then(Json::as_object))
                .unwrap_or(&none)
                .iter()
                .map(|(port, c)| (port.clone(), c.as_str().map(str::to_owned)))
                .collect();
            let settings = match values.is_empty() {
                true => vec![],
                false => match self.given_settings(k, values)? {
                    Ok(settings) => settings,
                    Err(r) => {
                        self.refuse(r);
                        return Ok(None);
                    }
                },
            };
            Change::Edit(k, inputs, settings)
        } else if let Some(t) = change.get("add") {
            let tables: Vec<Table> =
                serde_json::from_value(t.clone()).map_err(|e| format!("the tables: {e}"))?;
            let tables = match self.given_tables(tables) {
                Ok(tables) => tables,
                Err(r) => {
                    self.refuse(r);
                    return Ok(None);
                }
            };
            Change::Add(Recipe::from_tables(&tables).map_err(|e| e.to_string())?)
        } else if change.get("remove").is_some() {
            Change::Remove(k?)
        } else if let Some(m) = change.get("move") {
            let to = (m.get("to").and_then(Json::as_u64)).ok_or("no place to move it to")?;
            Change::Move(k?, usize::try_from(to).unwrap_or(usize::MAX))
        } else if let Some(i) = change.get("input") {
            let port = (i.get("port").and_then(Json::as_str)).ok_or("no port")?;
            let channel = i.get("channel").and_then(Json::as_str).map(str::to_owned);
            Change::Input(k?, port.to_owned(), channel)
        } else if let Some(p) = change.get("preset").and_then(Json::as_str) {
            let preset = (self.with.registry.presets.iter())
                .find(|x| x.name == p)
                .ok_or_else(|| format!("no preset {p:?}"))?;
            Change::Add(self.started(&preset.recipe))
        } else {
            return Err(format!("not a change: {change}"));
        };
        Ok(Some(change))
    }

    /// Refused, and the setting where a form's value for one was.
    fn refuse(&mut self, r: Refused) {
        self.refused = Some(r.why);
        self.refused_setting = r.setting;
    }

    /// Makes `change`: why not where the running analyses refuse it. The window asked last is
    /// asked again, so `answer` gives it as the change leaves it.
    fn change_to(&mut self, change: Change) -> Result<(), String> {
        let removed = (self.running).apply(
            change,
            &mut self.recipe,
            &mut self.refused,
            &self.with.registry,
        );
        if let Some(without) = removed {
            return self.afresh(without);
        }
        self.ask_again();
        Ok(())
    }

    /// Asks again for the window asked last, so `answer` gives it as a change leaves it, at the
    /// next step where that fails; and keeps the record's bytes the decode now reads. A search
    /// starts over with the decode it reads.
    fn ask_again(&mut self) {
        self.begun = self.begun.map(|n| n + 1);
        self.owed = true;
        let _ = self.ask_owed();
        self.keep_record();
    }

    fn ask_owed(&mut self) -> Result<(), String> {
        if let (true, Some((asked, _))) = (self.owed, &self.asked) {
            self.owed = !self.running.take_in(asked)?;
        }
        Ok(())
    }
}

/// Whether a read failed for bytes that aren't here yet, which the host reads ahead (`Fetch`).
fn not_here(e: &ReadError) -> bool {
    let why = e.why.inner().downcast_ref();
    matches!(why, Some(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock)
}

/// Why a change was refused, and where a value a form gave a setting was: the table's place among
/// those the change gave, and the setting's name.
struct Refused {
    why: String,
    setting: Option<(usize, String)>,
}

impl Refused {
    /// Setting `decl` of table `table` refused: named by its label, as its form names it.
    fn setting(table: usize, decl: &SettingDecl, takes: impl std::fmt::Display) -> Self {
        Self {
            why: format!("{}: {takes}", settings::named(decl)),
            setting: Some((table, decl.name.to_string())),
        }
    }
}

/// The most bytes of the bound channels' block index pages an open fetches.
const PAGES_AT_MOST: u64 = 64 << 10;

/// The ranges to fetch before a session binds over the file `held` holds: the rest of its footer
/// where the tail held isn't all of it, else its decode record's head where it places one, and
/// the top index pages of `channels`' block tables, in order up to `PAGES_AT_MOST`. A window's
/// plan, or an alias's, reads those pages first: fetched with the head, they take no round of
/// their own. Empty once it holds them all.
pub fn open_ranges(held: &Arc<Held>, channels: &[String]) -> Result<Vec<(u64, u32)>, String> {
    held.planning();
    let bytes: Arc<dyn Bytes> = Arc::clone(held) as Arc<dyn Bytes>;
    let opened = Recording::open(bytes, Cache::new(1 << 20));
    let missed = held.planned();
    let rec = match opened {
        Ok(rec) => rec,
        Err(_) if !missed.is_empty() => return Ok(missed),
        Err(e) => return Err(e.to_string()),
    };
    let mut out = vec![];
    if let Some(Ok(p)) = rec.decode_place()
        && !held.holds(p.offset, p.head)
    {
        out.push((p.offset, u32::try_from(p.head).unwrap_or(u32::MAX)));
    }
    let pages = (channels.iter())
        .filter_map(|name| rec.block_pages(rec.channel(name)?))
        .flatten()
        .filter(|&(o, l)| !held.holds(o, u64::from(l)));
    let mut taken = 0;
    for (o, l) in pages {
        taken += u64::from(l);
        if taken > PAGES_AT_MOST {
            break;
        }
        out.push((o, l));
    }
    Ok(out)
}

/// `recipe` bound over the recording `held` holds, opened afresh through `with`'s cache, with
/// `aliases`, their derives started at once where `cite_on_bind`.
fn bound(
    held: &Arc<Held>,
    with: &BindWith,
    registry: &Registry,
    recipe: &Recipe,
    aliases: &[(usize, Pending)],
    cite_on_bind: bool,
) -> Result<Running, String> {
    let bytes = Arc::clone(held);
    let cache = with.cache.clone();
    let shape = with.shape.clone();
    let open = move || -> Result<Arc<Recording>, BindFailure> {
        let b: Arc<dyn Bytes> = bytes.clone();
        let recording = Recording::open(b, cache.clone())?;
        if shape.is_empty() {
            return Ok(Arc::new(recording));
        }
        let mut channels = Vec::with_capacity(shape.len());
        for s in &shape {
            let name = &s.channel;
            let channel = (recording.channel(name))
                .ok_or_else(|| format!("the recording has no channel {name} to shape"))?;
            channels.push(ChannelShape {
                channel,
                by: s.by,
                keep: s.keep.map(|(from, to)| from..to),
            });
        }
        Ok(Arc::new(recording.shaped(&channels)?))
    };
    Running::bind_aliased(
        &open,
        registry,
        recipe,
        &DecodeOptions {
            cite_on_bind,
            ladders: with.ladders,
            list_at_most: with.list_at_most,
            fetches: true,
            ..DecodeOptions::default()
        },
        Some(aliases.to_vec()),
        with.generators.clone(),
    )
}

/// What `lane`'s errors in `store` happened to on the row that stands for it, read again only once
/// the store changed.
fn wrongs_of<'w>(
    all: &'w mut BTreeMap<AnalysisId, (Revision, Wrong)>,
    lane: &Lane,
    store: &Store,
) -> &'w Wrong {
    let now = store.revision();
    let read = || match lane.schema.kinds.iter().any(|k| k.error) {
        true => wrong(&lane.schema, store.items(), lane.schema.lead),
        false => Wrong::default(),
    };
    let (seen, wrong) = all.entry(lane.id).or_insert_with(|| (now, read()));
    if *seen != now {
        (*seen, *wrong) = (now, read());
    }
    wrong
}

/// What an answer writes one analysis's items with.
struct Drawing<'a> {
    lane: &'a Lane,
    items: &'a BTreeMap<Id, Item>,
    wrong: &'a Wrong,
    settled: Tick,
    provisional: bool,
    tb: Ratio,
    /// Ticks a point.
    per: f64,
    bit: f64,
}

impl Drawing<'_> {
    /// `item` on its lane `at` of `row`, as the track draws it: its labels, linked fields read from
    /// `store`, its parts, and what went wrong with it.
    fn item(
        &self,
        item: &Item,
        store: &BTreeMap<Id, Item>,
        at: Option<usize>,
        row: Range<usize>,
    ) -> Json {
        let Lane {
            schema,
            labels,
            map,
            ..
        } = self.lane;
        let axis = |t: Tick| map.axis_saturating(t) as f64;
        let texts: Vec<String> = candidates(schema, labels, store, item).collect();
        let first = label(schema, labels, store, item);
        let hover = hover(first, map, Some(self.tb), item, self.provisional);
        let parts = match self.lane.reads {
            None => parts_of(schema, map, item, self.per, self.bit),
            Some(_) => vec![],
        };
        let scalars = json!({
            "key": Key::from(item.id),
            "start": axis(item.start),
            "end": axis(item.end.unwrap_or(self.settled)),
            "open": item.end.is_none(),
            "cut": item.cut.map(|c| c.code()),
            "lane": at,
            "row": row.start,
            "condition": escapement_tickwave_present::condition(item),
        });
        let moved = [
            ("labels", Json::from(texts)),
            ("hover", Json::String(hover)),
            ("parts", Json::Array(parts)),
        ];
        let mut out = joined(scalars, moved);
        if let Some(wrong) = self.wrong_with(item, store) {
            out["wrong"] = wrong;
        }
        out
    }

    /// What went wrong with `item`: the error that happened to it, or that it is one. None where
    /// nothing did.
    fn wrong_with(&self, item: &Item, store: &BTreeMap<Id, Item>) -> Option<Json> {
        let Lane { schema, labels, .. } = self.lane;
        let error = (self.wrong.items.get(&item.id)).and_then(|id| self.items.get(id));
        let Some(error) = error else {
            let is_error = schema.kind(item.id.kind).is_some_and(|k| k.error);
            // `wrong` reads a store in the order of its ids, and so gives them.
            let apart = || self.wrong.apart.binary_search(&item.id).is_ok();
            return is_error.then(|| json!({"both": null, "error": [], "apart": apart()}));
        };
        let of = |items, item| heading(schema, labels, items, item);
        let both = format!("{}: {}", of(store, item), of(self.items, error));
        let error: Vec<String> = candidates(schema, labels, self.items, error).collect();
        Some(json!({"both": both, "error": error, "apart": false}))
    }
}

/// Each row of `schema` as a view lists it: its first lane, its lanes, its name and the bits row
/// that draws its items', on a `wire` analysis; and the place of the one that stands for it.
fn listed(schema: &Schema, wire: bool) -> (Vec<Json>, usize) {
    let (_, lanes) = schema.layout();
    let mut rows: Vec<(usize, usize, usize)> = (schema.kinds.iter().zip(&lanes))
        .map(|(kind, l)| (kind.row, l.start, l.len()))
        .collect();
    rows.sort_unstable();
    rows.dedup();
    let lead = rows.iter().position(|(row, ..)| *row == schema.lead);
    let row = |&(row, start, lanes): &(usize, usize, usize)| {
        let bits = schema.bits_row(row).filter(|_| wire);
        json!([start, lanes, schema.rows.get(row), bits])
    };
    (rows.iter().map(row).collect(), lead.unwrap_or(0))
}

/// The rows of `s` that `narrowed` leaves, `group` its own.
fn hits<'a>(s: &'a Search, group: Option<&'a Common>, narrowed: &Narrowed) -> Vec<Hit<'a>> {
    let shown = |hit: &Hit<'_>| match *hit {
        Hit::Item(_, m) => {
            !narrowed.hidden.contains(&m.id.kind.0) && (m.marked || !narrowed.conditions)
        }
        Hit::Note(_) => !narrowed.conditions,
    };
    s.rows(group).filter(shown).collect()
}

/// Every start, then every end: the page takes them as one array.
fn spans(rows: impl Iterator<Item = (i64, i64)>) -> Vec<f64> {
    let (mut starts, ends): (Vec<f64>, Vec<f64>) =
        rows.map(|(start, end)| (start as f64, end as f64)).unzip();
    starts.extend(ends);
    starts
}

/// Row `row` of a List as the page takes one: the item it selects, and where that starts and ends
/// on the axis.
fn row_json(id: Id, row: &Row, map: &Mapping, start: Tick, end: Option<Tick>) -> Json {
    let axis = |t| map.axis_saturating(t) as f64;
    json!({
        "key": Key::from(id),
        "time": row.time,
        "tabbed": row.tabbed(),
        "kind": row.kind,
        "label": row.label,
        "condition": row.marked,
        "line": row.line(),
        "start": axis(start),
        "end": end.map(axis),
        "frameEnd": axis(end.unwrap_or(start)),
    })
}

/// An alias's marker as `Session::aliases` gives it.
fn marker_json(m: cite::Marker) -> Json {
    let look = match m.look {
        cite::Look::Current => "current",
        cite::Look::Pending => "pending",
        cite::Look::Missing => "missing",
    };
    json!({"tick": m.tick, "place": m.arrival, "text": m.text, "look": look, "hover": m.hover})
}

/// An alias as an annotation lane draws it, as `Session::aliases` gives it.
fn aliased_json(a: cite::Aliased) -> Json {
    json!({
        "place": a.place,
        "analysis": a.analysis,
        "anchor": a.anchor as f64,
        "look": look_name(a.look),
        "state": a.state,
        "deriving": a.deriving,
        "annotation": a.annotation,
    })
}

/// A setting as a recipe's table writes it (`recipe::Analysis::to_table`).
fn setting_json(v: &Setting) -> Json {
    let one = recipe::Analysis {
        id: String::new(),
        decoder: String::new(),
        version: 0,
        label: None,
        inputs: vec![],
        settings: vec![(String::new(), v.clone())],
    };
    one.to_table().settings.remove("").unwrap_or_default()
}

/// Setting `d` as the decoder dialog shows it: its label, its type's bounds, its default, the value
/// `held`, and, where it differs from them, the recording's value in words (`recorded`) or, where
/// the recording names no analysis of its id, its decoder's default (`by_default`).
fn setting_info(
    d: &SettingDecl,
    held: Option<&Setting>,
    recorded: Option<String>,
    by_default: Option<String>,
) -> Json {
    // A whole number's least and greatest in its notation: what its value is set as wide as.
    let bounds = |min: i64, max: i64| {
        json!([
            settings::number(min, d.notation, max),
            settings::number(max, d.notation, max)
        ])
    };
    let mut s = json!({
        "name": d.name.as_ref(),
        "label": d.label.as_deref(),
        "about": d.about.as_deref(),
        "notation": d.notation.map(|n| format!("{n:?}").to_lowercase()),
        "entries": d.entries.as_deref(),
        "value": held.map(setting_json),
        "text": held.map(|v| setting_text(d, v)),
        "defaultText": settings::default_of(d).map(|v| setting_text(d, &v)),
        "recorded": recorded,
        "byDefault": by_default,
        "takes": settings::takes(d),
    });
    let o = s.as_object_mut().expect("an object");
    match &d.ty {
        SettingType::Flag { default } => {
            o.insert("type".into(), json!("flag"));
            o.insert("default".into(), json!(default));
        }
        SettingType::Int { min, max, default } => {
            o.insert("type".into(), json!("int"));
            o.insert("default".into(), json!(default));
            o.insert("min".into(), json!(min));
            o.insert("max".into(), json!(max));
            o.insert("bounds".into(), bounds(*min, *max));
        }
        SettingType::Choice { names, default } => {
            let names: Vec<&str> = names.iter().map(|n| n.as_ref()).collect();
            o.insert("type".into(), json!("choice"));
            o.insert("default".into(), json!(names.get(*default)));
            o.insert("names".into(), json!(names));
        }
        SettingType::List {
            min,
            max,
            at_most,
            default,
        } => {
            o.insert("type".into(), json!("list"));
            o.insert("default".into(), json!(default));
            o.insert("min".into(), json!(min));
            o.insert("max".into(), json!(max));
            o.insert("bounds".into(), bounds(*min, *max));
            o.insert("atMost".into(), json!(at_most));
        }
        SettingType::Time { default } => {
            o.insert("type".into(), json!("time"));
            o.insert("default".into(), json!(default.to_string()));
        }
        &SettingType::Decimal {
            places,
            min,
            max,
            default,
        } => {
            let said = |x| Decimal::new(x, places).map(|d| d.to_string());
            o.insert("type".into(), json!("decimal"));
            o.insert("places".into(), json!(places));
            o.insert("default".into(), json!(said(default)));
            o.insert("bounds".into(), json!([said(min), said(max)]));
        }
        _ => {
            o.insert("type".into(), json!("other"));
        }
    }
    s
}

/// A `[[decode]]` table as a page reads it.
fn table_json(a: &recipe::Analysis) -> Json {
    serde_json::to_value(a.to_table()).unwrap_or_default()
}

/// A setting's value as a decoder dialog's form holds it (`settings::typed`).
fn setting_text(decl: &SettingDecl, v: &Setting) -> Json {
    match settings::typed(decl, v) {
        Some(Typed::Flag(b)) => json!(b),
        Some(Typed::Text(t)) => json!(t),
        Some(Typed::Rows(rows)) => json!(rows),
        None => Json::Null,
    }
}

/// A value a page gave for a setting, as `settings::value` holds it to the setting's type.
fn given(v: &Json) -> settings::Given<'_> {
    use settings::Given;
    match v {
        &Json::Bool(b) => Given::Flag(b),
        Json::Number(n) => match n.as_i64() {
            Some(i) => Given::Int(i),
            // A number with a fraction, in its shortest decimal form, as a TOML float reads.
            None => (n.as_f64())
                .and_then(|f| escapement_tickwave_decode::Decimal::parse(&f.to_string()))
                .map_or(Given::Other, Given::Decimal),
        },
        Json::String(s) => Given::Text(s),
        Json::Array(rows) => Given::List(rows.iter().map(given).collect()),
        _ => Given::Other,
    }
}

/// An item's spanned fields in a track's bits row: each one's stretch on the axis, the role
/// that drives it by its place among the schema's, what its stretch tries to show, fullest
/// first, and, where every cell of its sequence is at least `bit` points wide at `per` axis ticks
/// a point, its elements.
fn parts_of(schema: &Schema, map: &Mapping, item: &Item, per: f64, bit: f64) -> Vec<Json> {
    let axis = |t: Tick| map.axis_saturating(t) as f64;
    let kind = schema.kind(item.id.kind);
    (item.fields.iter())
        .filter_map(|f| {
            let span = f.span?;
            let role = (f.driver)
                .map(|d| d.0)
                .filter(|&d| usize::from(d) < schema.roles.len());
            let name = kind.and_then(|k| k.fields.get(usize::from(f.field.0)).map(|d| &d.name));
            let seq = kind.and_then(|k| {
                (k.sequences.iter().enumerate())
                    .find(|(_, q)| Some(&q.name) == name)
                    .map(|(i, q)| (SeqId(i as u16), &q.element))
            });
            let elements = seq.map_or(&[][..], |(q, _)| item.seq(q));
            let of = seq.map_or(&ElementType::Bit, |(_, of)| of);
            let cell = bit * f64::from(of.digits(elements));
            let shown: Option<Vec<Json>> =
                every_cell(elements, map, |w| w / per >= cell).then(|| {
                    (elements.iter())
                        .map(|e| json!([axis(e.cell.start), axis(e.cell.end), of.figure(e.value)]))
                        .collect()
                });
            let part = json!({
                "start": axis(span.start),
                "end": axis(span.end),
                "role": role,
                "texts": part_texts(schema, item, f),
            });
            Some(joined(
                part,
                [("elements", shown.map_or(Json::Null, Json::Array))],
            ))
        })
        .collect()
}

/// Object `object` with each of `moved` put in. `json!` serializes each value it is given, which
/// copies all a `Json` holds, so what a page builds of many values goes in here instead.
fn joined<const N: usize>(mut object: Json, moved: [(&str, Json); N]) -> Json {
    let o = object.as_object_mut().expect("an object");
    for (key, value) in moved {
        o.insert(key.to_owned(), value);
    }
    object
}

/// A look's name, as the page takes it.
fn look_name(look: cite::Look) -> &'static str {
    match look {
        cite::Look::Current => "current",
        cite::Look::Pending => "pending",
        cite::Look::Missing => "missing",
    }
}

#[cfg(test)]
mod stops;

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_decode::{
        Element, ElementType, Field, FieldDecl, FieldId, FieldType, KindDecl, SeqDecl, SeqId, Span,
        Value,
    };

    /// A write's data part, its sequence's first cell 80 ticks, as after a turnaround held, and
    /// its other 31 cells 20 ticks each.
    fn write() -> (Schema, Item) {
        let schema = Schema::new(vec![
            KindDecl::new("transfer")
                .with_fields(vec![FieldDecl::new("data", FieldType::Word { bits: 32 })])
                .with_sequences(vec![SeqDecl::new("data", ElementType::Bit)]),
        ]);
        let mut item = Item::new(Id::new(KindId(0), 0), 0);
        item.end = Some(700);
        let mut f = Field::new(
            FieldId(0),
            Value::Word {
                value: 0x0008_0027,
                bits: 32,
            },
        );
        f.span = Some(Span { start: 0, end: 700 });
        item.fields = vec![f];
        let cell = |start, end| Element {
            at: start,
            cell: Span { start, end },
            value: 1,
        };
        let cells =
            std::iter::once(cell(0, 80)).chain((0..31).map(|i| cell(80 + i * 20, 100 + i * 20)));
        item.seqs = vec![(SeqId(0), cells.collect())];
        (schema, item)
    }

    /// A part's bits are given only where its narrowest cell is `bit` points wide: at 5 ticks a
    /// point its first cell is 16 points, its others 4, and its digits would overlap; at 2 ticks
    /// a point every cell holds one. A cell of 8 points, narrower than a 9-point digit's advance,
    /// holds one whose ink and a point take 7.5.
    #[test]
    fn a_parts_bits_are_given_once_its_narrowest_cell_holds_a_digit() {
        let (schema, item) = write();
        let elements = |per: f64, bit: f64| {
            parts_of(&schema, &Mapping::IDENTITY, &item, per, bit)[0]["elements"].clone()
        };
        assert_eq!(
            elements(5.0, BIT),
            Json::Null,
            "its first cell wide enough, the others not"
        );
        assert_eq!(elements(2.0, BIT).as_array().map(Vec::len), Some(32));
        assert_eq!(elements(2.5, BIT), Json::Null, "8 points against 9");
        assert_eq!(
            elements(2.5, 7.5).as_array().map(Vec::len),
            Some(32),
            "8 points against 7.5"
        );
        assert_eq!(elements(2.5, 8.5), Json::Null);
    }

    /// Several lines at a clock are a hex digit for four of them, and take the room of two past that.
    #[test]
    fn a_part_on_several_lines_gives_each_clock_in_hex() {
        let (_, mut item) = write();
        let schema = Schema::new(vec![
            KindDecl::new("transfer")
                .with_fields(vec![FieldDecl::new("data", FieldType::Word { bits: 32 })])
                .with_sequences(vec![SeqDecl::new("data", ElementType::Lines(8))]),
        ]);
        let first = |item: &Item, per: f64| {
            parts_of(&schema, &Mapping::IDENTITY, item, per, 9.0)[0]["elements"][0][2].clone()
        };
        item.seqs[0].1[0].value = 0xC;
        assert_eq!(first(&item, 2.0), "C");
        item.seqs[0].1[0].value = 0xA5;
        assert_eq!(first(&item, 2.0), Json::Null, "10 points for two digits");
        assert_eq!(first(&item, 1.0), "A5");
    }

    /// A schema's second row holds no kind, so its third is the second listed.
    #[test]
    fn a_schemas_rows_are_listed_in_order_with_the_one_that_stands_for_it() {
        let schema = Schema::new(vec![
            KindDecl::new("byte").with_row(2).with_lanes(3),
            KindDecl::new("rate"),
        ])
        .with_rows(["rate", "unused", "bytes"])
        .with_lead(2);
        let rows = vec![json!([0, 1, "rate", 0]), json!([1, 3, "bytes", 0])];
        assert_eq!(listed(&schema, true), (rows, 1));
        let (stacked, _) = listed(&schema, false);
        assert_eq!(stacked[1], json!([1, 3, "bytes", null]));
    }
}
