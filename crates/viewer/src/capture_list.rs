//! A capture converted as it opened, while it is shaped: the list under the view that describes
//! it, as the Open page's form does, and the bar under the toolbar that says what the conversion
//! found. The list and the view edit one shape: a channel's move and trim in its Time fields, its
//! name as typed, whether it is taken, and its row's place. The list's fields are what Save
//! converts the capture with. A merge being made has the same list, its rows under a head row a
//! recording, which gives the recording's alignment in time and Remove; Save merges the
//! recordings with its fields.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use eframe::egui;
use escapement_tickwave_desktop::{Pending, Stopped};
use escapement_tickwave_egui::view::ChannelInfo;
use escapement_tickwave_egui::view::ChannelKind;
use escapement_tickwave_egui::view::format::mapping::{Mapping, axis_ratio};
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::shape::{ChannelShape, held_keep};
use escapement_tickwave_egui::{Palette, ShapeChange, ShapeState};
use escapement_tickwave_format::annotations::Analysis;
use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::capture::Described;
use escapement_tickwave_import::convert::{Found, Settings};
use escapement_tickwave_import::derive::{self, Derive};
use escapement_tickwave_import::merge;

use crate::capture::Capture;
use crate::capture_words::{
    SELECT_FIRST, Trimmed, Unreadable, align_label, bad_time, capture_facts, channel_about,
    left_out, merging_facts, merging_heading, meta_of, not_merged, recording_about, remove_label,
    setting_time, skipped_in, stored, taken_problem, ticks_of, time_of, took, trimmed,
};
use crate::carry::Kept;
use crate::convert::{Converting, Progress};
use crate::derive_form;
use crate::files::Kind;
use crate::lines::live;
use crate::merge::Merging;
use crate::merge_settings::{Landing, MergingInput, MergingRow, merge_settings};
use crate::save::{Carry, Chosen, MergePlan, Origin, Written};
use crate::setup::{self, Setup};
use crate::source::filename;

/// The list's height until the reader drags it, and the least it takes.
const LIST_HEIGHT: f32 = 260.0;
const LIST_LEAST: f32 = 120.0;

/// The list as last drawn. One for the window, as egui keeps the height the reader drags it to: a
/// capture opened over another finds the list as that one left it.
#[derive(Clone, Copy)]
pub struct Drawn {
    pub height: f32,
    /// How much of its height it gives the Measurements panel.
    lent: f32,
}

impl Drawn {
    fn id() -> egui::Id {
        egui::Id::unique("capture list drawn")
    }

    pub fn load(ctx: &egui::Context) -> Self {
        let first = Self {
            height: LIST_HEIGHT,
            lent: 0.0,
        };
        ctx.data(|d| d.get_temp(Self::id())).unwrap_or(first)
    }
}
/// The widths of a row's Name and Unit fields, and of a Time field.
const NAME_WIDTH: f32 = 160.0;
const UNIT_WIDTH: f32 = 64.0;
const TIME_WIDTH: f32 = 120.0;
/// Between the list's columns.
const GAP: f32 = 16.0;
/// The most a block aims for, in KiB, as the command line's `--block-kib` takes, and the zstd
/// levels it takes.
const MOST_BLOCK_KIB: u32 = 2048;
const LEVELS: std::ops::RangeInclusive<i32> = 1..=22;
/// A row's Time fields: what each shows, and what it is named for a screen reader before and
/// after the channel's name.
const TIMES: [(&str, &str, &str); 3] = [
    ("Moved by", "Move", "by"),
    ("Keep from", "Keep", "from"),
    ("Keep to", "Keep", "to"),
];
/// Under a merge's rows: the Open page's merge note.
const MERGE_NOTE: &str = "Each recording heads its own rows. Drag its grip, by its name, sideways \
                          to move the whole recording in time and line it up with the others: an \
                          edge of it lands on another's edge when they come within a few pixels, \
                          and anywhere with Alt held. Its Aligned by field takes the time too. A \
                          channel's own grip moves only that channel, and keeps it among its \
                          recording's rows. Times here are each recording's own, such as -40 ns. \
                          A recording's generated annotations come with it; annotations written \
                          by hand don't, as their times are the recording's own.";

/// A channel the capture offers, and what the list says to do with it.
struct Row {
    /// The capture's own name for it; a merge's, its name in the merge.
    source: String,
    /// Its place among the recording's channels.
    channel: usize,
    /// In a merge, the recording it came from, and its name there.
    input: Option<usize>,
    own: String,
    analog: bool,
    /// Its place in the capture: "digital, 15,286 edges"; in its recording: "analog, V".
    about: String,
    take: bool,
    name: String,
    unit: String,
    /// The unit the capture gives it, where it gives one.
    own_unit: String,
    /// Its Time fields are open under it.
    times_open: bool,
    /// Moved by, Keep from and Keep to as typed, and as the shape last wrote them: a field left
    /// with other text takes it.
    times: [String; 3],
    written: [String; 3],
    /// Which of them read as no time.
    unreadable: [bool; 3],
    /// For a channel worked out from others, how, each by its row's `source`. `source` is then its
    /// name in the conversion that has it.
    derived: Option<Derive>,
}

/// What the view takes of a recording's setup the list took.
pub struct TakenSetup {
    /// The list's channels, in their new order, and whether each shows.
    pub rows: Vec<(usize, bool)>,
    pub decoders: Vec<Analysis>,
}

/// A capture while it is shaped: what it offered, the list's fields, the shape it and the view
/// edit, and what its conversion found.
pub struct Shaping {
    /// The capture as the list's heading names it.
    name: String,
    /// What it is and offers, and which analog channels have no unit.
    facts: String,
    /// What it took of a recording's setup, in words; empty where it took none.
    taken: String,
    /// The setup being read, of the recording chosen last.
    setup: Option<Pending<Result<Setup, String>>>,
    rows: Vec<Row>,
    /// What the reader left out, and why; empty where it left nothing.
    left_out: String,
    /// A Saleae export of version 0 records no sample rate: the list offers a field for it.
    rate_missing: bool,
    rate: String,
    title: String,
    level: i32,
    block_kib: u32,
    meta: String,
    /// The recording's size and the seconds its conversion took, and how each analog channel is
    /// stored.
    took: String,
    stored: String,
    /// Each channel's move and kept span, which the view draws and the Time fields show.
    pub shape: ShapeState,
    /// Where each of the recording's channels' data lies, in its own ticks: what a trim keeps
    /// within. None for one this version can't read.
    spans: Vec<Option<Range<i64>>>,
    /// Where Save lands each merged channel's trim, by channel. None for a capture's, whose ticks
    /// are its source's.
    landings: Vec<Option<Landing>>,
    /// A merge's channels `Merging::added` says otherwise of than their own names, by channel. They
    /// have no rows.
    added: Vec<(usize, Option<String>)>,
    timebase: Ratio,
    /// The source's own time at a capture's tick 0, in seconds, where it states one.
    begin_s: Option<f64>,
    /// What shaping last couldn't do, in the Open page's words, until it next does something.
    pub problem: Option<String>,
    /// The recording's name, `<stem>.tickwave`, which Save offers.
    pub recording: String,
    of: Of,
    /// Where the last Save wrote, which the next offers.
    pub last: Option<PathBuf>,
    saving: Option<Saving>,
    /// The form for a channel worked out from the capture's.
    deriving: derive_form::Form,
    /// The channel whose Name takes the focus as the list is next drawn.
    naming: Option<usize>,
}

/// What was pressed in the list.
#[derive(Default)]
pub struct Listed {
    /// Each channel whose Take changed, and whether it is taken now; a channel worked out from
    /// others whose Remove was pressed isn't.
    pub taken: Vec<(usize, bool)>,
    /// The merge's recording whose Remove was pressed, by its place.
    pub removed: Option<usize>,
    /// The form added a channel: the capture is to be converted again with these.
    pub add: Option<Adding>,
}

/// What a capture is converted again with for its list to have a channel worked out from its own:
/// every such channel, and the units typed, by the channels' names in the capture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Adding {
    pub units: Vec<(String, String)>,
    pub derived: Vec<Derive>,
}

/// What the list shapes.
enum Of {
    /// A capture: what its first conversion gave, or the one that added a channel, with its reader
    /// and files, which Save converts again; and what that conversion took, which Save with the
    /// list as it left it writes again.
    Capture { from: Box<First>, first: Chosen },
    /// Recordings being merged, a head row each.
    Merge { heads: Vec<Head> },
}

/// A merge's recording, at the head of its rows: its name, and its alignment as typed and as the
/// shape last wrote it, which a field left with other text takes, and whether that reads as no
/// time.
struct Head {
    name: String,
    align: String,
    written: String,
    unreadable: bool,
}

/// The list's fields, kept across a merge's previews: each row's, by its name in the capture or
/// the merge, and each head's alignment, by its recording's name, times as times with a unit,
/// since a tick count would be another time on another merge's time axis; and the title,
/// encoding and metadata.
pub struct TableFields {
    rows: Vec<RowFields>,
    aligns: Vec<(String, String)>,
    title: String,
    level: i32,
    block_kib: u32,
    meta: String,
}

impl TableFields {
    /// A merge's fields with those of the channels worked out on a capture of it, which have no
    /// rows in it: `added` as `Shaping::added_as` gave them.
    pub fn add(&mut self, added: &[(String, Option<String>)]) {
        for (own, to) in added {
            self.rows.retain(|r| r.source != *own);
            self.rows.push(RowFields {
                source: own.clone(),
                take: to.is_some(),
                name: to.clone().unwrap_or_else(|| own.clone()),
                unit: String::new(),
                times: Default::default(),
            });
        }
    }
}

/// A row's fields, kept by its name in the capture or the merge: Take, Name, Unit and its Time
/// fields.
struct RowFields {
    source: String,
    take: bool,
    name: String,
    unit: String,
    times: [String; 3],
}

/// What a capture's first conversion gives its list.
#[derive(Clone)]
pub struct First {
    pub kind: Kind,
    /// The capture as the list's heading names it.
    pub name: String,
    /// The recording's name, `<stem>.tickwave`.
    pub recording: String,
    pub described: Described,
    /// Each analog channel's codes, the recording's size and the seconds the conversion took.
    pub found: (Found, u64, f64),
    pub origin: Arc<Origin>,
    /// The recording's header.
    pub header: Arc<Header>,
    /// The channels it worked out from the capture's, with the units typed for those.
    pub added: Adding,
}

/// A Save under way: how far its conversion has got, and what it gives.
struct Saving {
    /// Stops the conversion when Cancel drops it.
    converting: Converting,
    /// Save copies the first conversion's recording, which has no passes to count.
    copying: bool,
    destination: PathBuf,
    result: Pending<Result<Written, String>>,
}

/// What was pressed on the capture bar: Save asks where; Shape again puts the saved recording away
/// for the capture. The bar acts on the rest itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Save,
    Cancel,
    Trim,
    ShapeAgain,
}

/// What Save's place on the capture bar holds.
enum Place<'a> {
    /// Save, with the recording's name.
    Save(&'a str),
    Cancel,
    ShapeAgain,
}

/// What the capture bar says after its controls.
enum Line<'a> {
    /// What the conversion found: its size and time, and how the analog channels are stored;
    /// after a Save, what it says of the notes and decoders it carried.
    Facts(&'a str, &'a str, Option<&'a str>),
    /// How far a Save has got.
    Saving(String),
}

/// How long the window's close waits for a cancelled Save's worker to stop.
pub(crate) const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// A recording Save wrote from a capture or a merge, while what it came from waits to be shaped
/// again, and what its conversion or merge found.
pub struct Saved {
    pub again: Box<Capture>,
    pub took: String,
    pub stored: String,
    /// What Save says of the notes and decoders it carried, where it carried any.
    pub carried: Option<String>,
}

impl Shaping {
    /// What `first` described as the list shows it, every channel taken under its own name with
    /// the converter's defaults, as the first conversion took them, with what that conversion
    /// found. `channels` are the recording's, `spans` where each one's data lies, `timebase` its
    /// ticks a second, and `begin_s` its source's own time at its tick 0. A channel the conversion
    /// worked out from others stands under the first of them.
    pub fn new(
        first: First,
        channels: &[ChannelInfo],
        spans: Vec<Option<Range<i64>>>,
        timebase: Ratio,
        begin_s: Option<f64>,
    ) -> Self {
        let described = &first.described;
        // A unit the capture gives empty, as a sigrok session's analog channels' are, is none.
        let unitless: Vec<&str> = (described.channels.iter())
            .filter(|c| c.analog && c.unit.as_deref().is_none_or(str::is_empty))
            .map(|c| c.name.as_str())
            .collect();
        let facts = capture_facts(first.kind, described.channels.len(), &unitless);
        let skipped = skipped(described);
        let defaults = Settings::default();
        let (codes, size, seconds) = &first.found;
        // The first conversion takes every channel under its own name, in the capture's order.
        let mut rows: Vec<Row> = (described.channels.iter().enumerate())
            .map(|(i, c)| Row {
                source: c.name.clone(),
                channel: (channels.iter().position(|n| n.name == c.name)).unwrap_or(i),
                input: None,
                own: c.name.clone(),
                analog: c.analog,
                about: channel_about(c.analog, c.count),
                take: true,
                name: c.name.clone(),
                unit: c.unit.clone().unwrap_or_default(),
                own_unit: c.unit.clone().unwrap_or_default(),
                times_open: false,
                times: Default::default(),
                written: Default::default(),
                unreadable: [false; 3],
                derived: None,
            })
            .collect();
        for d in &first.added.derived {
            let Some(channel) = channels.iter().position(|c| c.name == d.name) else {
                continue;
            };
            let under = (rows.iter()).position(|r| Some(&r.source) == d.operands().first());
            let row = Row {
                source: d.name.clone(),
                channel,
                input: None,
                own: d.name.clone(),
                analog: true,
                about: String::new(),
                take: true,
                name: d.name.clone(),
                unit: channels[channel].unit.clone(),
                own_unit: channels[channel].unit.clone(),
                times_open: false,
                times: Default::default(),
                written: Default::default(),
                unreadable: [false; 3],
                derived: Some(d.clone()),
            };
            rows.insert(under.map_or(rows.len(), |i| i + 1), row);
        }
        Self {
            name: first.name.clone(),
            facts,
            taken: String::new(),
            setup: None,
            rows,
            left_out: left_out(&skipped),
            rate_missing: described.rate_missing,
            rate: String::new(),
            title: String::new(),
            level: defaults.level,
            block_kib: defaults.block_kib,
            meta: String::new(),
            took: took(*size, *seconds, false),
            stored: stored(codes),
            shape: ShapeState::default(),
            spans,
            landings: Vec::new(),
            added: Vec::new(),
            timebase,
            begin_s,
            problem: None,
            recording: first.recording.clone(),
            of: Of::Capture {
                first: Chosen {
                    units: first.added.units.clone(),
                    derived: first.added.derived.clone(),
                    ..Chosen::plain(described)
                },
                from: Box::new(first),
            },
            last: None,
            saving: None,
            deriving: Default::default(),
            naming: None,
        }
    }

    /// The list of what `merging` merged into the recording `recording`, a head row a recording
    /// with its channels' rows under it, every channel taken under its name in the merge with the
    /// converter's defaults. A derived channel has no row: it shows while its operands are
    /// taken. `channels` are the recording's channels, `spans` where each one's data lies,
    /// `mappings` where each one's source's ticks lie, and `timebase` its ticks a second.
    pub fn merging(
        merging: &Merging,
        recording: String,
        channels: &[ChannelInfo],
        spans: Vec<Option<Range<i64>>>,
        mappings: &[Option<Mapping>],
        timebase: Ratio,
    ) -> Self {
        let inputs = &merging.inputs;
        let landing = |(info, merged): (&ChannelInfo, &Option<Mapping>)| {
            let c = merging.channels.iter().find(|c| c.name == info.name)?;
            let q = axis_ratio(Ratio::ONE, timebase, inputs.get(c.input)?.timebase)?;
            Some(Landing {
                q,
                own: c.mapping?,
                merged: (*merged)?,
            })
        };
        let landings = channels.iter().zip(mappings).map(landing).collect();
        let added = (merging.channels.iter())
            .filter_map(|c| {
                let channel = channels.iter().position(|i| i.name == c.name)?;
                Some((channel, merging.added(c)?.clone()))
            })
            .collect();
        let facts: Vec<(&str, Ratio, Ratio)> = (inputs.iter())
            .map(|i| (i.name.as_str(), i.timebase, i.step))
            .collect();
        let rows = (merging.channels.iter())
            .filter(|c| !c.derived)
            .filter_map(|c| {
                let channel = channels.iter().position(|i| i.name == c.name)?;
                let info = &channels[channel];
                let analog = !matches!(info.kind, ChannelKind::Digital);
                Some(Row {
                    source: c.name.clone(),
                    channel,
                    input: Some(c.input),
                    own: c.own.clone(),
                    analog,
                    about: recording_about(analog, &info.unit),
                    take: true,
                    name: c.name.clone(),
                    unit: info.unit.clone(),
                    own_unit: info.unit.clone(),
                    times_open: false,
                    times: Default::default(),
                    written: Default::default(),
                    unreadable: [false; 3],
                    derived: None,
                })
            })
            .collect();
        let heads = (inputs.iter())
            .map(|i| Head {
                name: i.name.clone(),
                align: String::new(),
                written: String::new(),
                unreadable: false,
            })
            .collect();
        let skipped: Vec<(String, String)> = (inputs.iter())
            .filter_map(|i| Some((i, i.capture.as_ref()?)))
            .flat_map(|(i, first)| skipped_in(&skipped(&first.described), &i.name))
            .collect();
        let defaults = Settings::default();
        Self {
            name: merging_heading(inputs.len()),
            facts: merging_facts(&facts),
            taken: String::new(),
            setup: None,
            rows,
            left_out: left_out(&skipped),
            rate_missing: false,
            rate: String::new(),
            title: String::new(),
            level: defaults.level,
            block_kib: defaults.block_kib,
            meta: String::new(),
            took: String::new(),
            stored: String::new(),
            shape: ShapeState::default(),
            spans,
            landings,
            added,
            timebase,
            begin_s: None,
            problem: None,
            recording,
            of: Of::Merge { heads },
            last: None,
            saving: None,
            deriving: Default::default(),
            naming: None,
        }
    }

    /// What the capture's first conversion gave, where the list shapes a capture.
    pub fn first(&self) -> Option<&First> {
        match &self.of {
            Of::Capture { from, .. } => Some(from),
            Of::Merge { .. } => None,
        }
    }

    /// What Save converts the capture with, or what is wrong with the list, as the Open page's
    /// Save checks it: the channels taken in the list's order under their names as typed, a unit
    /// typed where it isn't the capture's, the rate, the title and metadata, the encoding, and
    /// each taken channel's move and trim as Save's settings write them, in the recording's order.
    pub fn chosen(&self) -> Result<Chosen, String> {
        let (added, taken): (Vec<&Row>, Vec<&Row>) =
            (self.rows.iter().filter(|r| r.take)).partition(|r| r.derived.is_some());
        let named = |r: &&Row| (r.source.clone(), r.name.trim().to_owned());
        let channels: Vec<(String, String)> = taken.iter().map(named).collect();
        // A channel worked out from others is of no use alone.
        let mut every = channels.clone();
        if !every.is_empty() {
            every.extend(added.iter().map(named));
        }
        if let Some(problem) = taken_problem(&every) {
            return Err(problem);
        }
        let derived = (added.iter())
            .filter_map(|r| Some((r.derived.as_ref()?).renamed(r.name.trim(), |c| self.named(c))))
            .collect();
        let meta = meta_of(&self.meta)?;
        let units = (taken.iter().zip(&channels))
            .filter(|(r, _)| r.analog)
            .filter_map(|(r, (_, to))| {
                let u = r.unit.trim();
                (!u.is_empty() && u != r.own_unit).then(|| (to.clone(), u.to_owned()))
            })
            .collect();
        let (mut offsets, mut keeps) = (Vec::new(), Vec::new());
        let tb = self.timebase;
        for c in 0..self.spans.len() {
            let Some(i) = taken.iter().position(|r| r.channel == c) else {
                continue;
            };
            let name = &channels[i].1;
            let d = self.shape.offset(c);
            if d != 0 {
                offsets.push((name.clone(), setting_time(d, tb)));
            }
            if let Some(k) = self.shape.keep(c) {
                keeps.push((
                    name.clone(),
                    Some(setting_time(k.start, tb)),
                    Some(setting_time(k.end, tb)),
                ));
            }
        }
        let text = |t: &str| Some(t.trim().to_owned()).filter(|t| !t.is_empty());
        Ok(Chosen {
            channels,
            rate: self.rate_missing.then(|| text(&self.rate)).flatten(),
            title: text(&self.title),
            meta,
            level: self.level,
            block_kib: self.block_kib,
            units,
            offsets,
            keeps_begin_s: self.begin_s.filter(|_| !keeps.is_empty()),
            keeps,
            derived,
        })
    }

    /// The name typed for the row of `source`, or its own where none is.
    fn named(&self, source: &str) -> String {
        let typed = (self.rows.iter().find(|r| r.source == source)).map(|r| r.name.trim());
        typed.filter(|n| !n.is_empty()).unwrap_or(source).to_owned()
    }

    /// The conversion that adds `asked`, a channel worked out from the rows it names by their
    /// `source`, or why it can't be.
    fn adding(&self, asked: Derive) -> Result<Adding, String> {
        let added = |r: &&Row| r.derived.is_some();
        let channels: Vec<(String, Option<&str>)> = (self.rows.iter().filter(|r| !added(r)))
            .map(|r| (self.named(&r.source), r.analog.then(|| r.unit.trim())))
            .collect();
        let offered: Vec<_> = channels.iter().map(|(n, u)| (n.as_str(), *u)).collect();
        let mut named: Vec<Derive> = (self.rows.iter().filter_map(|r| r.derived.as_ref()))
            .map(|d| d.renamed(&self.named(&d.name), |c| self.named(c)))
            .collect();
        named.push(asked.renamed(&asked.name, |c| self.named(c)));
        derive::resolve(&offered, &named).map_err(|e| e.to_string())?;
        // Its name in the conversion, which no other channel has there.
        let mut key = asked.name.clone();
        let mut n = 2;
        while self.rows.iter().any(|r| r.source == key) {
            key = format!("{} ({n})", asked.name);
            n += 1;
        }
        // In the rows' order, where its own stands under the first channel it's from.
        let asked = Derive { name: key, ..asked };
        let from = asked.operands().first().cloned();
        let mut derived = Vec::with_capacity(named.len());
        for row in &self.rows {
            derived.extend(row.derived.clone());
            if Some(&row.source) == from.as_ref() {
                derived.push(asked.clone());
            }
        }
        let units = (self.rows.iter())
            .filter(|r| r.derived.is_none() && r.analog)
            .filter(|r| !r.unit.trim().is_empty() && r.unit.trim() != r.own_unit)
            .map(|r| (r.source.clone(), r.unit.trim().to_owned()))
            .collect();
        Ok(Adding { units, derived })
    }

    /// This list as `shown`'s stands, which it was converted again from to add a channel: each
    /// row's fields, its place, move and trim, and the rest of the list. The channels in the
    /// rows' order, and whether each is taken.
    pub fn take_over(&mut self, shown: &Self) -> Vec<(usize, bool)> {
        self.restore_fields(&shown.table_fields());
        let place = |r: &Row| shown.rows.iter().position(|s| s.source == r.source);
        for row in self.rows.iter().filter(|r| r.derived.is_none()) {
            self.shape
                .set_offset(row.channel, shown.shape.offset(row.channel));
            self.shape
                .set_keep(row.channel, shown.shape.keep(row.channel));
        }
        let (mut rows, new): (Vec<Row>, Vec<Row>) = std::mem::take(&mut self.rows)
            .into_iter()
            .partition(|r| place(r).is_some());
        rows.sort_by_key(|r| place(r));
        for row in new {
            let from = row.derived.as_ref().and_then(|d| d.operands().first());
            let under = rows.iter().position(|r| Some(&r.source) == from);
            rows.insert(under.map_or(rows.len(), |i| i + 1), row);
        }
        self.rows = rows;
        self.write_times();
        self.rate.clone_from(&shown.rate);
        self.last.clone_from(&shown.last);
        self.rows.iter().map(|r| (r.channel, r.take)).collect()
    }

    /// Each channel moved or trimmed, as the recording Save writes has it: the shape, a merge's
    /// trims landed where Save lands them.
    pub fn as_saved(&self) -> Vec<ChannelShape> {
        let mut shape = self.shape.shaped();
        for s in &mut shape {
            if let Some(Some(landing)) = self.landings.get(s.channel)
                && let Some(keep) = &mut s.keep
            {
                *keep = landing.at(keep.start)..landing.at(keep.end);
            }
        }
        shape
    }

    /// The list or the view differs from the capture as it is, or can't be saved as it stands: what
    /// a Save would write isn't the capture as first converted. Never so of a merge, whose
    /// preview is left without asking.
    pub fn changed(&self) -> bool {
        match &self.of {
            Of::Capture { from, .. } => {
                self.chosen().as_ref() != Ok(&Chosen::plain(&from.described))
            }
            Of::Merge { .. } => false,
        }
    }

    /// What Save merges `merging`'s recordings with, the merged file named `stem`, or what is wrong
    /// with the list, as the Open page's Save checks a merge: each recording's alignment and
    /// channels and the channels' units, moves and kept spans by `merge_settings`, in the list's
    /// order, then the metadata, title and encoding.
    pub fn merge_settings(
        &self,
        merging: &Merging,
        stem: String,
    ) -> Result<merge::Settings, String> {
        let tb = self.timebase;
        let inputs = (merging.inputs.iter().enumerate())
            .map(|(g, i)| {
                let q = axis_ratio(Ratio::ONE, tb, i.timebase).ok_or_else(|| {
                    let (a, b) = (tb, i.timebase);
                    not_merged(&format!(
                        "{}/{} over {}/{} has a term past 2^53",
                        a.num(),
                        a.den(),
                        b.num(),
                        b.den()
                    ))
                })?;
                Ok(MergingInput {
                    name: &i.name,
                    timebase: i.timebase,
                    q,
                    align: self.shape.align(g),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let source = |name: &str| (merging.channels.iter().find(|c| c.name == name))?.source;
        let rows: Vec<MergingRow> = (0..inputs.len())
            .flat_map(|g| self.rows.iter().filter(move |r| r.input == Some(g)))
            .map(|r| MergingRow {
                key: &r.source,
                input: r.input.unwrap_or_default(),
                own: &r.own,
                unit: r.analog.then_some(r.own_unit.as_str()),
                source: source(&r.source),
                take: r.take,
                name: &r.name,
                typed_unit: &r.unit,
                offset: self.shape.offset(r.channel),
                keep: self.shape.keep(r.channel).map(|k| (k.start, k.end)),
            })
            .collect();
        let chosen = merge_settings(&inputs, tb, &rows)?;
        let meta = meta_of(&self.meta)?;
        let title = Some(self.title.trim().to_owned()).filter(|t| !t.is_empty());
        let mut settings = chosen.settings();
        for (s, input) in settings.inputs.iter_mut().zip(&merging.inputs) {
            s.derived.clone_from(&input.added);
        }
        Ok(merge::Settings {
            title,
            meta: meta.into_iter().collect(),
            level: self.level,
            block_kib: self.block_kib,
            stem,
            ..settings
        })
    }

    /// Each channel `chosen` takes as Save keeps it, by its name in the capture: its new name,
    /// its move, and the part of its data kept, all in the capture's ticks. A channel worked out
    /// from others lies where the first of them does.
    pub fn kept(&self, chosen: &Chosen) -> Vec<(String, Kept)> {
        let mut kept: Vec<(String, Kept)> = (chosen.channels.iter())
            .filter_map(|(source, name)| {
                let c = self.rows.iter().find(|r| r.source == *source)?.channel;
                let span = self.spans.get(c).cloned().flatten().unwrap_or(0..0);
                let keep = self.shape.keep(c);
                Some((
                    source.clone(),
                    Kept {
                        name: name.clone(),
                        moved: self.shape.offset(c),
                        from: keep.as_ref().map_or(span.start, |k| k.start),
                        to: keep.map_or(span.end, |k| k.end),
                    },
                ))
            })
            .collect();
        for row in self.rows.iter().filter(|r| r.take && r.derived.is_some()) {
            let mut on = row;
            while let Some(d) = &on.derived {
                let from = d.operands().first();
                let Some(next) = self.rows.iter().find(|r| Some(&r.source) == from) else {
                    break;
                };
                on = next;
            }
            if let Some((_, k)) = kept.iter().find(|(source, _)| *source == on.source) {
                let name = row.name.trim().to_owned();
                kept.push((row.source.clone(), Kept { name, ..k.clone() }));
            }
        }
        kept
    }

    /// Starts a Save of `chosen` to `destination` on a worker, counting its passes with
    /// `progress`, with what `carry` carries: a copy of the first conversion's recording, read from
    /// `first`, where `chosen` is what that conversion took.
    pub fn save(
        &mut self,
        ctx: &egui::Context,
        chosen: Chosen,
        carry: Carry,
        first: Option<std::fs::File>,
        destination: PathBuf,
        progress: Arc<Progress>,
    ) {
        let Of::Capture { from, first: took } = &self.of else {
            return;
        };
        let first = (first.filter(|_| chosen == *took))
            .map(|f| (f, self.took.clone(), self.stored.clone()));
        let copying = first.is_some();
        let plan = crate::save::Plan {
            origin: Arc::clone(&from.origin),
            chosen,
            first,
            carry,
            destination: destination.clone(),
        };
        self.start(
            ctx,
            copying,
            destination,
            progress,
            move |ctx, progress, cancelled| crate::save::save(ctx, plan, progress, cancelled),
        );
    }

    /// Starts a merge's Save, `plan`, on a worker, counting its passes with `progress`.
    pub fn save_merge(&mut self, ctx: &egui::Context, plan: MergePlan, progress: Arc<Progress>) {
        let destination = plan.destination.clone();
        self.start(
            ctx,
            false,
            destination,
            progress,
            move |ctx, progress, cancelled| crate::save::save_merge(ctx, plan, progress, cancelled),
        );
    }

    /// Starts `job`, a Save to `destination` that copies a recording where `copying`, on a worker,
    /// counting its passes with `progress`.
    fn start(
        &mut self,
        ctx: &egui::Context,
        copying: bool,
        destination: PathBuf,
        progress: Arc<Progress>,
        job: impl FnOnce(&egui::Context, &Progress, &AtomicBool) -> Result<Written, String>
        + Send
        + 'static,
    ) {
        let (worker, worker_ctx) = (Arc::clone(&progress), ctx.clone());
        let started = Pending::cancellable(ctx, "tickwave save", move |cancelled| {
            job(&worker_ctx, &worker, cancelled)
        });
        match started {
            Ok(result) => {
                self.problem = None;
                self.saving = Some(Saving {
                    converting: Converting(progress),
                    copying,
                    destination,
                    result,
                });
            }
            Err(why) => self.problem = Some(format!("Could not start the save: {why}")),
        }
    }

    /// What the Save under way gave, once it has: the recording it wrote, opened, or why not.
    /// Where it wrote is where the next Save offers.
    pub fn poll_save(&mut self) -> Option<Result<Written, String>> {
        let done = self.saving.as_ref()?.result.poll()?;
        let saving = self.saving.take()?;
        match done {
            Ok(Ok(written)) => {
                self.last = Some(saving.destination);
                Some(Ok(written))
            }
            Ok(Err(why)) => Some(Err(why)),
            Err(Stopped) => Some(Err(format!(
                "Could not save {}: the save stopped",
                filename(&saving.destination)
            ))),
        }
    }

    /// Each channel under the name typed for it, where one is typed, as the view shows it.
    pub fn names(&self) -> Vec<(usize, String)> {
        let added = (self.added.iter()).filter_map(|(c, to)| Some((*c, to.clone()?)));
        (self.rows.iter())
            .filter(|r| !r.name.trim().is_empty())
            .map(|r| (r.channel, r.name.trim().to_owned()))
            .chain(added)
            .collect()
    }

    /// The rows' channels, in the list's order.
    pub fn order(&self) -> Vec<usize> {
        self.rows.iter().map(|r| r.channel).collect()
    }

    /// The channels worked out here that a merge doesn't take under their own names: each by its
    /// own name with the one typed, None where it isn't taken.
    pub fn added_as(&self) -> Vec<(String, Option<String>)> {
        (self.rows.iter())
            .filter(|r| r.derived.is_some())
            .map(|r| (r.source.clone(), r.take.then(|| self.named(&r.source))))
            .filter(|(own, to)| to.as_ref() != Some(own))
            .collect()
    }

    /// Where the last channel's data ends, none moved.
    pub fn end(&self) -> i64 {
        let ends = self.spans.iter().flatten().map(|s| s.end);
        ends.max().unwrap_or(0)
    }

    /// Reads the setup of the recording at `path` on a worker, in place of one being read.
    pub fn read_setup(&mut self, ctx: &egui::Context, path: PathBuf) {
        match Pending::spawn(ctx, "read a setup", || Setup::read(path)) {
            Ok(reading) => (self.setup, self.problem) = (Some(reading), None),
            Err(why) => self.problem = Some(format!("Could not start reading it: {why}")),
        }
    }

    #[cfg(test)]
    pub fn reading_setup(&self) -> bool {
        self.setup.is_some()
    }

    /// A setup read, once it is, taken by the list, and what the view takes of it. A Save under way
    /// keeps the list as it was when pressed, so the setup waits for it.
    pub fn poll_setup(&mut self) -> Option<TakenSetup> {
        if self.saving.is_some() {
            return None;
        }
        let read = self.setup.as_ref()?.poll()?;
        self.setup = None;
        let channels: Vec<setup::Channel> = (self.rows.iter())
            .map(|r| setup::Channel {
                source: r.source.clone(),
                name: r.name.trim().to_owned(),
                analog: r.analog,
            })
            .collect();
        let read = read.unwrap_or_else(|stopped| Err(stopped.to_string()));
        let taken = match read.and_then(|setup| setup.on(&channels)) {
            Ok(taken) => taken,
            Err(why) => {
                self.problem = Some(why);
                return None;
            }
        };
        (self.taken, self.problem) = (taken.said, None);
        let place = |r: &Row| taken.rows.iter().position(|t| t.source == r.source);
        self.rows.sort_by_key(place);
        let rows = (self.rows.iter_mut().zip(taken.rows))
            .map(|(row, new)| {
                let hidden = new.given.as_ref().is_some_and(|g| g.hidden);
                if let Some(given) = new.given {
                    row.name = given.name;
                    if let Some(unit) = given.unit.filter(|u| !u.is_empty()) {
                        row.unit = unit;
                    }
                }
                (row.channel, row.take && !hidden)
            })
            .collect();
        Some(TakenSetup {
            rows,
            decoders: taken.decoders,
        })
    }

    /// What the view changed of the shape: the Time fields show it, and the rows follow `order`,
    /// the recording's channels as the view orders them.
    pub fn follow(&mut self, change: ShapeChange, order: &[usize]) {
        if let ShapeChange::Reordered { .. } = change {
            let mut rest = std::mem::take(&mut self.rows);
            for &c in order {
                if let Some(at) = rest.iter().position(|r| r.channel == c) {
                    self.rows.push(rest.remove(at));
                }
            }
            self.rows.append(&mut rest);
        }
        self.write_times();
        self.write_aligns();
    }

    /// Every head's Aligned by as the shape has it: no alignment empty.
    fn write_aligns(&mut self) {
        let Of::Merge { heads } = &mut self.of else {
            return;
        };
        for (g, head) in heads.iter_mut().enumerate() {
            let ticks = self.shape.align(g);
            head.written = match ticks {
                0 => String::new(),
                ticks => time_of(ticks, self.timebase),
            };
            head.align = head.written.clone();
            head.unreadable = false;
        }
    }

    /// Head `g`'s Aligned by into the shape: its recording moves by it, an empty field by none.
    /// Where it reads as no time, the shape stays and the list says so.
    fn take_align(&mut self, g: usize) {
        if self.read_align(g) {
            self.write_aligns();
        }
    }

    /// `take_align`, the field left as typed: whether it read.
    fn read_align(&mut self, g: usize) -> bool {
        let Of::Merge { heads } = &mut self.of else {
            return false;
        };
        let Some(head) = heads.get_mut(g) else {
            return false;
        };
        match ticks_of(&head.align, self.timebase) {
            Ok(ticks) => {
                head.unreadable = false;
                self.problem = None;
                self.shape.set_align(g, ticks.unwrap_or(0));
                true
            }
            Err(Unreadable) => {
                head.unreadable = true;
                self.problem = Some(bad_time(&head.name));
                false
            }
        }
    }

    /// Every row's Time fields as the shape has it: a move of none and a kept span of all of it
    /// empty.
    fn write_times(&mut self) {
        let tb = self.timebase;
        for row in &mut self.rows {
            let d = self.shape.offset(row.channel);
            let keep = self.shape.keep(row.channel);
            row.written = [
                if d == 0 {
                    String::new()
                } else {
                    time_of(d, tb)
                },
                keep.as_ref()
                    .map_or_else(String::new, |k| time_of(k.start, tb)),
                keep.as_ref()
                    .map_or_else(String::new, |k| time_of(k.end, tb)),
            ];
            row.times = row.written.clone();
            row.unreadable = [false; 3];
        }
    }

    /// Row `r`'s Time fields into the shape: its move, and its kept span held inside its data and
    /// a tick long at least, an empty end its data's own. Where one reads as no time, the shape
    /// stays and the list says so.
    fn take_times(&mut self, r: usize) {
        if self.read_times(r) {
            self.write_times();
        }
    }

    /// `take_times`, the fields left as typed: whether they read.
    fn read_times(&mut self, r: usize) -> bool {
        let row = &mut self.rows[r];
        let read = row.times.each_ref().map(|t| ticks_of(t, self.timebase));
        row.unreadable = read.map(|t| t == Err(Unreadable));
        let [Ok(offset), Ok(from), Ok(to)] = read else {
            self.problem = Some(bad_time(&row.source));
            return false;
        };
        self.problem = None;
        let c = row.channel;
        self.shape.set_offset(c, offset.unwrap_or(0));
        if let Some(span) = self.spans.get(c).cloned().flatten() {
            let keep = (from.is_some() || to.is_some())
                .then(|| from.unwrap_or(i64::MIN)..to.unwrap_or(i64::MAX));
            self.shape
                .set_keep(c, keep.and_then(|k| held_keep(k, span)));
        }
        true
    }

    /// The list's fields, to keep across a merge's previews, as the Open page's keeps them.
    pub fn table_fields(&self) -> TableFields {
        let tb = self.timebase;
        let time = |text: &str| match ticks_of(text, tb) {
            Ok(Some(ticks)) => time_of(ticks, tb),
            Ok(None) => String::new(),
            Err(Unreadable) => text.to_owned(),
        };
        let heads = match &self.of {
            Of::Merge { heads } => heads.as_slice(),
            Of::Capture { .. } => &[],
        };
        TableFields {
            rows: (self.rows.iter())
                .map(|r| RowFields {
                    source: r.source.clone(),
                    take: r.take,
                    name: r.name.clone(),
                    unit: r.unit.clone(),
                    times: r.times.each_ref().map(|t| time(t)),
                })
                .collect(),
            aligns: (heads.iter())
                .map(|h| (h.name.clone(), time(&h.align)))
                .collect(),
            title: self.title.clone(),
            level: self.level,
            block_kib: self.block_kib,
            meta: self.meta.clone(),
        }
    }

    /// `fields` on this list, each row's and head's by its name, into the shape, as the Open
    /// page restores them, then each row's and head's shape taken. Each row's channel, and
    /// whether it is taken.
    pub fn restore_fields(&mut self, fields: &TableFields) -> Vec<(usize, bool)> {
        for row in &mut self.rows {
            if let Some(kept) = fields.rows.iter().find(|k| k.source == row.source) {
                row.take = kept.take;
                row.name.clone_from(&kept.name);
                // One worked out from others has neither to type.
                if row.derived.is_none() {
                    row.unit.clone_from(&kept.unit);
                    row.times.clone_from(&kept.times);
                }
            }
        }
        if let Of::Merge { heads } = &mut self.of {
            for head in heads.iter_mut() {
                let kept = fields.aligns.iter().find(|(name, _)| *name == head.name);
                head.align = kept.map(|(_, a)| a.clone()).unwrap_or_default();
            }
        }
        self.title.clone_from(&fields.title);
        self.level = fields.level;
        self.block_kib = fields.block_kib;
        self.meta.clone_from(&fields.meta);
        // Every one read, whether or not one before it didn't.
        let mut read = true;
        for r in 0..self.rows.len() {
            read &= self.read_times(r);
        }
        let heads = match &self.of {
            Of::Merge { heads } => heads.len(),
            Of::Capture { .. } => 0,
        };
        let mut aligned = true;
        for g in 0..heads {
            aligned &= self.read_align(g);
        }
        // Fields that read are written as the shape has them; one that doesn't stays as kept.
        if read {
            self.write_times();
        }
        if aligned {
            self.write_aligns();
        }
        self.rows.iter().map(|r| (r.channel, r.take)).collect()
    }

    /// Whether the recording's channel `channel` is taken; None where the list doesn't say.
    pub fn taken(&self, channel: usize) -> Option<bool> {
        let row = self.rows.iter().find(|r| r.channel == channel);
        let added = || self.added.iter().find(|(c, _)| *c == channel);
        (row.map(|r| r.take)).or_else(|| added().map(|(_, to)| to.is_some()))
    }

    /// Trim to the selection: every channel keeps the span `selection` covers where the view draws
    /// it, held inside its data.
    pub fn trim_to(&mut self, selection: Option<Range<i64>>) {
        let Some(selection) = selection else {
            self.problem = Some(SELECT_FIRST.into());
            return;
        };
        self.problem = None;
        for (c, span) in self.spans.iter().enumerate() {
            let Some(span) = span.clone() else { continue };
            let d = self.shape.offset(c);
            let keep = selection.start.saturating_sub(d)..selection.end.saturating_sub(d);
            self.shape.set_keep(c, held_keep(keep, span));
        }
        self.write_times();
    }

    /// How much of the capture Save writes, where a channel taken is trimmed.
    fn trimmed(&self) -> Option<String> {
        let shapes = self.shape.shaped();
        let channels: Vec<Trimmed> = (self.rows.iter().filter(|r| r.take))
            .filter_map(|r| {
                let shape = shapes.iter().find(|s| s.channel == r.channel);
                Some(Trimmed {
                    data: self.spans.get(r.channel)?.clone()?,
                    moved: shape.map_or(0, |s| s.by),
                    keep: self.shape.keep(r.channel),
                })
            })
            .collect();
        trimmed(&channels, self.timebase)
    }

    /// The bar under the toolbar: Save, Cancel in its place while it runs; Trim to the selection,
    /// which trims to the view's `selection`; then what the conversion found, the recording's size
    /// and how long it took, or how much of it Save writes once a channel is trimmed, and how each
    /// analog channel is stored, or while Save runs, how far it has got. What was pressed.
    pub fn bar(&mut self, ui: &mut egui::Ui, selection: Option<Range<i64>>) -> Option<Pressed> {
        let idle = self.saving.is_none();
        let place = match idle {
            true => Place::Save(&self.recording),
            false => Place::Cancel,
        };
        let trimmed = self.trimmed();
        let line = match &self.saving {
            None => Line::Facts(trimmed.as_ref().unwrap_or(&self.took), &self.stored, None),
            Some(saving) if saving.copying => {
                Line::Saving(format!("Saving {}", filename(&saving.destination)))
            }
            Some(saving) => Line::Saving(saving.converting.0.line()),
        };
        let pressed = bar(ui, &self.recording, place, idle, line);
        match pressed {
            Some(Pressed::Cancel) => self.saving = None,
            Some(Pressed::Trim) => self.trim_to(selection),
            _ => {}
        }
        pressed
    }

    /// The capture as the list's heading names it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// A Save is under way.
    pub fn saving(&self) -> bool {
        self.saving.is_some()
    }

    /// Cancels a Save under way and waits, a few seconds at most, for its worker to stop, so
    /// its partial file goes before the process does.
    pub fn stop_save(&mut self) {
        let Some(saving) = self.saving.take() else {
            return;
        };
        saving.result.cancel();
        saving.converting.0.cancel();
        let waited = std::time::Instant::now();
        while saving.result.poll().is_none() && waited.elapsed() < STOP_WAIT {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// The list under the view: the capture's name, what it offers and what the reader left out,
    /// Take none or Take all, a row a channel (Take, In the capture, Name, an analog channel's
    /// Unit, and Time, which opens the channel's move and trim under it), the rate where the capture
    /// records none, Title, and Encoding's level, block size and metadata. A merge's has its own
    /// heading and facts, its rows under a head row a recording, which gives its name, Aligned by
    /// and Remove, In its recording for In the capture, and the merge note after its rows. A
    /// capture's has the form for a channel worked out from its own. It takes nothing while
    /// `converting`, as the capture is converted again. It gives up `lend` of its height, as far as
    /// the least it takes, and has it back once `lend` is less: the Measurements panel opens in
    /// that room, and the view's rows stay where they are.
    pub fn list(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        lend: f32,
        converting: bool,
    ) -> Listed {
        let mut listed = Listed::default();
        let idle = self.saving.is_none() && !converting;
        let drawn = Drawn::load(ui.ctx());
        let whole = drawn.height + drawn.lent;
        let lent = lend.min(whole - LIST_LEAST).max(0.0);
        let panel = egui::Panel::bottom("capture list").resizable(true);
        // The height given for the frame it changes in is the one egui keeps from then on.
        let panel = if lent == drawn.lent {
            panel
                .default_size(LIST_HEIGHT)
                .size_range(LIST_LEAST..=(ui.available_height() - 120.0).max(LIST_LEAST))
        } else {
            panel.exact_size(whole - lent)
        };
        let shown = panel.show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("capture list")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // While Save runs it converts what the list said when it was pressed.
                    ui.add_enabled_ui(idle, |ui| listed = self.draw(ui, palette));
                });
        });
        let height = shown.response.rect.height();
        ui.data_mut(|d| d.insert_temp(Drawn::id(), Drawn { height, lent }));
        listed
    }

    fn draw(&mut self, ui: &mut egui::Ui, palette: &Palette) -> Listed {
        ui.label(egui::RichText::new(&self.name).strong());
        let facts = ui.add(egui::Label::new(&self.facts).wrap());
        live(ui, facts.id);
        if !self.left_out.is_empty() {
            let left = ui.add(egui::Label::new(egui::RichText::new(&self.left_out).weak()).wrap());
            live(ui, left.id);
        }
        if !self.taken.is_empty() {
            let taken = ui.add(egui::Label::new(&self.taken).wrap());
            live(ui, taken.id);
        }
        let mut taken = self.take_all(ui);
        let widths = self.widths(ui, palette);
        // Every cell of a row as tall as a button, so each control sits on the row's middle and
        // a field fills its cell.
        let body = ui.text_style_height(&egui::TextStyle::Body);
        let height = (ui.spacing().interact_size.y).max(
            ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y,
        );
        let from = match self.of {
            Of::Capture { .. } => "In the capture",
            Of::Merge { .. } => "In its recording",
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for (column, width) in ["Take", from, "Name", "Unit", "Time"]
                .into_iter()
                .zip(widths)
            {
                cell(ui, width, body, |ui| {
                    ui.label(egui::RichText::new(column).weak());
                });
            }
        });
        // What each channel worked out from others says it's from, by the names typed.
        let about: Vec<Option<String>> = (self.rows.iter())
            .map(|r| Some((r.derived.as_ref()?).renamed("", |c| self.named(c)).about()))
            .collect();
        for (row, about) in self.rows.iter_mut().zip(about) {
            if let Some(about) = about {
                row.about = about;
            }
        }
        // A capture's rows, under no head; a merge's, each recording's under its head, in the
        // list's order.
        let rows = &mut self.rows;
        let naming = self.naming.take().filter(|_| ui.is_enabled());
        let (mut take_times, mut take_align, mut remove) = (None, None, None);
        let (mut take_away, mut add) = (None, None);
        match &mut self.of {
            Of::Capture { .. } => {
                for (r, row) in rows.iter_mut().enumerate() {
                    match row_ui(ui, row, widths, height, palette, naming, &mut taken) {
                        Some(InRow::Times) => take_times = Some(r),
                        Some(InRow::Remove) => take_away = Some(r),
                        None => {}
                    }
                }
            }
            Of::Merge { heads } => {
                let body = egui::TextStyle::Body.resolve(ui.style());
                let width = (heads.iter())
                    .map(|h| text_width(ui, &h.name, &body))
                    .fold(0.0, f32::max);
                // As wide as the widest alignment under a second this merge's tick writes.
                let tb = self.timebase;
                let second = i64::try_from(tb.num() / tb.den()).unwrap_or(i64::MAX);
                let longest = time_of(1 - second.max(2), tb);
                let field = text_width(ui, &longest, &palette.figures)
                    + 2.0 * ui.spacing().button_padding.x;
                let field = field.max(TIME_WIDTH);
                for (g, head) in heads.iter_mut().enumerate() {
                    let (aligned, removed) = head_ui(ui, head, [width, field], height, palette);
                    take_align = take_align.or(aligned.then_some(g));
                    remove = remove.or(removed.then_some(g));
                    for (r, row) in rows.iter_mut().enumerate() {
                        if row.input == Some(g)
                            && row_ui(ui, row, widths, height, palette, naming, &mut taken)
                                .is_some()
                        {
                            take_times = Some(r);
                        }
                    }
                }
                ui.add_space(8.0);
                ui.add(egui::Label::new(egui::RichText::new(MERGE_NOTE).weak()).wrap());
            }
        }
        if let Some(r) = take_times {
            self.take_times(r);
        }
        if let Some(g) = take_align {
            self.take_align(g);
        }
        if let Some(r) = take_away {
            taken.extend(self.take_away(r).map(|c| (c, false)));
        }
        let choices = self.choices();
        if !choices.is_empty() {
            ui.add_space(8.0);
            if let Some(asked) = self.deriving.show(ui, &choices, height) {
                match self.adding(asked) {
                    Ok(adding) => {
                        self.deriving = Default::default();
                        add = Some(adding);
                    }
                    Err(why) => self.deriving.problem = Some(why),
                }
            }
        }
        if self.rate_missing {
            ui.add_space(8.0);
            ui.label("Sample rate");
            let rate = ui.add(
                egui::TextEdit::singleline(&mut self.rate)
                    .hint_text("from the edges")
                    .desired_width(NAME_WIDTH),
            );
            named(ui, &rate, "Sample rate");
            ui.label(
                egui::RichText::new(
                    "This export doesn't record its digital channels' sample rate. Leave it \
                     empty to infer it from the edges, or give the rate the capture ran at, \
                     such as 50M.",
                )
                .weak(),
            );
        }
        ui.add_space(8.0);
        ui.label("Title");
        let title = ui.add(egui::TextEdit::singleline(&mut self.title).desired_width(320.0));
        named(ui, &title, "Title");
        egui::CollapsingHeader::new("Encoding")
            .id_salt("capture encoding")
            .show(ui, |ui| {
                ui.label("zstd level");
                let level = ui.add(egui::DragValue::new(&mut self.level).range(LEVELS));
                named(ui, &level, "zstd level");
                ui.label("Block size, in KiB");
                let block =
                    ui.add(egui::DragValue::new(&mut self.block_kib).range(1..=MOST_BLOCK_KIB));
                named(ui, &block, "Block size, in KiB");
                ui.label("Metadata, one key = value a line");
                let meta = ui.add(
                    egui::TextEdit::multiline(&mut self.meta)
                        .hint_text("firmware = verge")
                        .desired_rows(3)
                        .desired_width(320.0),
                );
                named(ui, &meta, "Metadata, one key = value a line");
            });
        Listed {
            taken,
            removed: remove,
            add,
        }
    }

    /// Whether the list has a row for `channel`.
    pub fn lists(&self, channel: usize) -> bool {
        self.rows.iter().any(|r| r.channel == channel)
    }

    /// Puts the reader in `channel`'s Name, as the list is next drawn.
    pub fn rename(&mut self, channel: usize) {
        self.naming = Some(channel);
    }

    /// Whether the form can work a sensor's reading out from `channel`.
    pub fn reads(&self, channel: usize) -> bool {
        self.reading_key(channel).is_some()
    }

    /// Opens the form for a sensor's reading from `channel`.
    pub fn add_reading(&mut self, channel: usize) {
        if let Some(key) = self.reading_key(channel) {
            self.deriving.sensor(key);
        }
    }

    fn reading_key(&self, channel: usize) -> Option<String> {
        let row = self.rows.iter().find(|r| r.channel == channel)?;
        let offered = self.choices();
        let choice = (offered.into_iter()).find(|c| c.key == row.source && !c.added)?;
        Some(choice.key)
    }

    /// The channels the form works from: the capture's analog ones, and the readings added, which
    /// a power takes. None for a merge's list, or a capture with no analog channel.
    fn choices(&self) -> Vec<derive_form::Choice> {
        let from = |r: &&Row| r.input.is_none() && r.analog;
        let reading = |d: &Derive| matches!(d.rule, derive::Rule::Sensor { .. });
        (self.rows.iter().filter(from))
            .filter(|r| r.derived.as_ref().is_none_or(reading))
            .map(|r| derive_form::Choice {
                key: r.source.clone(),
                name: self.named(&r.source),
                added: r.derived.is_some(),
            })
            .collect()
    }

    /// Takes row `r`, a channel worked out from others, off the list, unless another is worked out
    /// from it. The channel it was.
    fn take_away(&mut self, r: usize) -> Option<usize> {
        let source = self.rows[r].source.clone();
        let user = (self.rows.iter())
            .find(|u| (u.derived.as_ref()).is_some_and(|d| d.operands().contains(&source)));
        if let Some(user) = user {
            let (user, its) = (self.named(&user.source), self.named(&source));
            self.problem = Some(format!("{user} is worked out from {its}: remove it first."));
            return None;
        }
        self.problem = None;
        Some(self.rows.remove(r).channel)
    }

    /// The columns' widths: Take's, In the capture's or In its recording's widest, Name's and
    /// Unit's fields', and Time's button as wide as its wider words.
    fn widths(&self, ui: &egui::Ui, palette: &Palette) -> [f32; 5] {
        let width = |job: egui::text::LayoutJob| ui.fonts_mut(|f| f.layout_job(job).size().x);
        let body = egui::TextStyle::Body.resolve(ui.style());
        let button = egui::TextStyle::Button.resolve(ui.style());
        let color = ui.visuals().text_color();
        // A row's own name in one line, any newline in it included.
        let own = |r: &Row| {
            width(egui::text::LayoutJob::simple_singleline(
                r.own.clone(),
                body.clone(),
                color,
            ))
        };
        let take = text_width(ui, "Take", &body).max(ui.spacing().icon_width);
        let from = match self.of {
            Of::Capture { .. } => "In the capture",
            Of::Merge { .. } => "In its recording",
        };
        let capture = (self.rows.iter())
            .map(|r| own(r) + 6.0 + width(figured(&r.about, ui, palette)))
            .fold(text_width(ui, from, &body), f32::max);
        let mut words = vec!["Time ▸", "Time ▾"];
        if self.rows.iter().any(|r| r.derived.is_some()) {
            words.push("Remove");
        }
        let time = widest(ui, &words, &button) + 2.0 * ui.spacing().button_padding.x;
        [take, capture, NAME_WIDTH, UNIT_WIDTH, time]
    }

    /// Take none while every channel is taken, else Take all: one button whose words swap, as
    /// wide as the wider of them so it keeps its place. The channels whose Take it changed.
    fn take_all(&mut self, ui: &mut egui::Ui) -> Vec<(usize, bool)> {
        let every = self.rows.iter().all(|r| r.take);
        let words = if every { "Take none" } else { "Take all" };
        let font = egui::TextStyle::Button.resolve(ui.style());
        let room =
            widest(ui, &["Take none", "Take all"], &font) + 2.0 * ui.spacing().button_padding.x;
        let mut changed = Vec::new();
        if ui
            .add(egui::Button::new(words).min_size(egui::vec2(room, 0.0)))
            .clicked()
        {
            for row in &mut self.rows {
                if row.take == every {
                    row.take = !every;
                    changed.push((row.channel, row.take));
                }
            }
        }
        changed
    }
}

/// The list set as a test asks, as a reader's typing and ticking would set it.
#[cfg(test)]
impl Shaping {
    /// Each `[name in the capture, name]` of `channels` taken under its name, in that order; the
    /// rest not taken, after them.
    pub fn take_as(&mut self, channels: &[(String, String)]) {
        let place = |r: &Row| channels.iter().position(|(c, _)| *c == r.source);
        self.rows.sort_by_key(|r| place(r).unwrap_or(usize::MAX));
        for row in &mut self.rows {
            row.take = place(row).is_some();
            if let Some(i) = place(row) {
                row.name = channels[i].1.clone();
            }
        }
    }

    /// The unit typed for the channel named `name`.
    pub fn unit_as(&mut self, name: &str, unit: &str) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.name == name) {
            row.unit = unit.into();
        }
    }

    /// The rate, the title, the metadata field's text and the encoding, as typed.
    pub fn fields_as(&mut self, rate: &str, title: &str, meta: &str, level: i32, block_kib: u32) {
        self.rate = rate.into();
        self.title = title.into();
        self.meta = meta.into();
        self.level = level;
        self.block_kib = block_kib;
    }

    /// The recording's channel the row named `name` stands for, and where its data lies.
    pub fn channel_named(&self, name: &str) -> Option<(usize, Range<i64>)> {
        let row = self.rows.iter().find(|r| r.name == name)?;
        Some((row.channel, self.spans.get(row.channel)?.clone()?))
    }
}

impl Saved {
    /// The bar under the toolbar once Save has written the recording, laid out as the shaped
    /// capture's: Shape again in Save's place, Trim to the selection held there disabled, then what
    /// the Save's conversion found. Whether Shape again was pressed.
    pub fn bar(&self, ui: &mut egui::Ui) -> Option<Pressed> {
        let recording = (self.again.stage.shaping()).map_or("", |s| s.recording.as_str());
        let line = Line::Facts(&self.took, &self.stored, self.carried.as_deref());
        bar(ui, recording, Place::ShapeAgain, false, line)
    }
}

/// What the capture's reader left out, each with why, in the form its words take it.
fn skipped(described: &Described) -> Vec<(String, String)> {
    (described.skipped.iter())
        .map(|s| (s.name.clone(), s.reason.clone()))
        .collect()
}

/// The capture bar under the toolbar, as wide a place for Save as its widest words, Save
/// `recording`, Cancel and Shape again need, so each stands where the others did; and Trim to the
/// selection where `trim`.
fn bar(
    ui: &mut egui::Ui,
    recording: &str,
    place: Place,
    trim: bool,
    line: Line,
) -> Option<Pressed> {
    let mut pressed = None;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let save = format!("Save {recording}");
    let width =
        widest(ui, &[&save, "Cancel", "Shape again"], &font) + 2.0 * ui.spacing().button_padding.x;
    egui::Panel::top("capture bar")
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(ui.visuals().panel_fill)
                .inner_margin(egui::Margin::symmetric(16, 6)),
        )
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let (words, says) = match place {
                    Place::Save(name) => (format!("Save {name}"), Pressed::Save),
                    Place::Cancel => ("Cancel".into(), Pressed::Cancel),
                    Place::ShapeAgain => ("Shape again".into(), Pressed::ShapeAgain),
                };
                let button = egui::Button::new(words).min_size(egui::vec2(width, 0.0));
                if ui.add(button).clicked() {
                    pressed = Some(says);
                }
                let button = egui::Button::new("Trim to the selection");
                if ui.add_enabled(trim, button).clicked() {
                    pressed = Some(Pressed::Trim);
                }
                match line {
                    Line::Facts(took, stored, carried) => {
                        for said in [took, stored, carried.unwrap_or_default()] {
                            if !said.is_empty() {
                                let line = ui.label(said);
                                live(ui, line.id);
                            }
                        }
                    }
                    Line::Saving(said) => {
                        let line = ui.label(said);
                        live(ui, line.id);
                    }
                }
            });
        });
    pressed
}

/// What was done in a row of the list.
enum InRow {
    /// A Time field was left with other text than the shape wrote, which the shape then takes.
    Times,
    /// Remove was pressed.
    Remove,
}

/// A channel's row, `widths` its columns' and `height` tall, and its Time fields under it while
/// open: a change of Take goes in `taken`, and its Name takes the focus where it is `naming`. One worked out from others says its unit and has Remove
/// for Time: it lies where they do.
fn row_ui(
    ui: &mut egui::Ui,
    row: &mut Row,
    widths: [f32; 5],
    height: f32,
    palette: &Palette,
    naming: Option<usize>,
    taken: &mut Vec<(usize, bool)>,
) -> Option<InRow> {
    let mut removed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        cell(ui, widths[0], height, |ui| {
            let take = ui.checkbox(&mut row.take, "");
            let label = format!("Take {}", row.source);
            take.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, true, row.take, &label)
            });
            if take.changed() {
                taken.push((row.channel, row.take));
            }
        });
        cell(ui, widths[1], height, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(&row.own);
            ui.label(figured(&row.about, ui, palette));
        });
        cell(ui, widths[2], height, |ui| {
            let label = format!("Name for {}", row.source);
            let name = field(ui, &mut row.name, egui::vec2(widths[2], height), &label);
            if naming == Some(row.channel) {
                take_whole(&name, &row.name);
                name.scroll_to_me(None);
            }
        });
        cell(ui, widths[3], height, |ui| {
            if row.derived.is_some() {
                ui.label(&row.unit);
            } else if row.analog {
                let label = format!("Unit for {}", row.source);
                field(ui, &mut row.unit, egui::vec2(widths[3], height), &label);
            }
        });
        cell(ui, widths[4], height, |ui| {
            let size = egui::vec2(widths[4], height);
            if row.derived.is_some() {
                let remove = ui.add(egui::Button::new("Remove").min_size(size));
                named(ui, &remove, &format!("Remove {}", row.source));
                removed = remove.clicked();
                return;
            }
            let words = if row.times_open {
                "Time ▾"
            } else {
                "Time ▸"
            };
            let button = egui::Button::new(words).min_size(size);
            let time = ui.add(button);
            let label = format!("Time of {}", row.source);
            let open = row.times_open;
            ui.ctx().accesskit_node_builder(time.id, |node| {
                node.set_label(label);
                node.set_expanded(open);
            });
            if time.clicked() {
                row.times_open = !row.times_open;
            }
        });
    });
    let mut left = false;
    if row.times_open {
        // In a line of its own under the row, so the columns keep their widths, as tall as a row
        // so each label sits beside its field's middle.
        let line = egui::vec2(ui.available_width(), height);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(line, layout, |ui| {
            ui.add_space(widths[0] + GAP);
            for (k, (shown, before, after)) in TIMES.into_iter().enumerate() {
                ui.label(shown);
                let size = egui::vec2(TIME_WIDTH, height);
                let edit = ui.add_sized(size, egui::TextEdit::singleline(&mut row.times[k]));
                let (label, unreadable) = (
                    format!("{before} {} {after}", row.source),
                    row.unreadable[k],
                );
                ui.ctx().accesskit_node_builder(edit.id, |node| {
                    node.set_label(label);
                    if unreadable {
                        node.set_invalid(egui::accesskit::Invalid::True);
                    }
                });
                left |= edit.lost_focus() && row.times != row.written;
                ui.add_space(GAP - ui.spacing().item_spacing.x);
            }
        });
    }
    match removed {
        true => Some(InRow::Remove),
        false => left.then_some(InRow::Times),
    }
}

/// A merge's recording's head row, its name in a column `widths[0]` wide so each head's controls
/// stand under the others', then Aligned by, its field `widths[1]` wide and its figures tabular,
/// and Remove. Whether the field was left with other text than the shape wrote, which the shape
/// then takes, and whether Remove was pressed.
fn head_ui(
    ui: &mut egui::Ui,
    head: &mut Head,
    [width, field]: [f32; 2],
    height: f32,
    palette: &Palette,
) -> (bool, bool) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        cell(ui, width, height, |ui| {
            ui.label(egui::RichText::new(&head.name).strong());
        });
        let aligned = ui
            .scope(|ui| {
                ui.label("Aligned by");
                let size = egui::vec2(field, height);
                let text =
                    egui::TextEdit::singleline(&mut head.align).font(palette.figures.clone());
                let edit = ui.add_sized(size, text);
                let (label, unreadable) = (align_label(&head.name), head.unreadable);
                ui.ctx().accesskit_node_builder(edit.id, |node| {
                    node.set_label(label);
                    if unreadable {
                        node.set_invalid(egui::accesskit::Invalid::True);
                    }
                });
                edit.lost_focus() && head.align != head.written
            })
            .inner;
        let remove = ui.button("Remove");
        let label = remove_label(&head.name);
        ui.ctx()
            .accesskit_node_builder(remove.id, |node| node.set_label(label));
        (aligned, remove.clicked())
    })
    .inner
}

/// `text`'s width in `font`.
pub(crate) fn text_width(ui: &egui::Ui, text: &str, font: &egui::FontId) -> f32 {
    let color = ui.visuals().text_color();
    ui.fonts_mut(|f| f.layout_no_wrap(text.into(), font.clone(), color).size().x)
}

/// The widest of `texts` in `font`: the width a control takes so it keeps its place as its words
/// change.
fn widest(ui: &egui::Ui, texts: &[&str], font: &egui::FontId) -> f32 {
    (texts.iter())
        .map(|t| text_width(ui, t, font))
        .fold(0.0, f32::max)
}

/// A cell of the list's table, `width` wide whatever it holds.
fn cell(ui: &mut egui::Ui, width: f32, height: f32, add: impl FnOnce(&mut egui::Ui)) {
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(egui::vec2(width, height), layout, |ui| {
        ui.set_min_size(egui::vec2(width, height));
        add(ui);
    });
}

/// A text field `size` large, named `label` for a screen reader.
fn field(ui: &mut egui::Ui, text: &mut String, size: egui::Vec2, label: &str) -> egui::Response {
    let edit = ui.add_sized(size, egui::TextEdit::singleline(text));
    named(ui, &edit, label);
    edit
}

/// Puts the reader in `edit` with all of its `text` selected.
pub(crate) fn take_whole(edit: &egui::Response, text: &str) {
    let all = egui::text::CCursorRange::two(
        egui::text::CCursor::new(0),
        egui::text::CCursor::new(text.chars().count()),
    );
    let mut state = egui::text_edit::TextEditState::load(&edit.ctx, edit.id).unwrap_or_default();
    state.cursor.set_char_range(Some(all));
    state.store(&edit.ctx, edit.id);
    edit.request_focus();
}

/// `response`'s widget named `label` for a screen reader: the words of the label beside it, or
/// over its column.
pub(crate) fn named(ui: &egui::Ui, response: &egui::Response, label: &str) {
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
}

/// `text` quiet, its figures in the figures font, so a column of counts lines up. Each part sits
/// on the line's middle: the figures font stands taller than the words', and at the line's foot
/// its figures would sit below them.
pub(crate) fn figured(text: &str, ui: &egui::Ui, palette: &Palette) -> egui::text::LayoutJob {
    let body = egui::TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().weak_text_color();
    let mut job = egui::text::LayoutJob::default();
    let mut rest = text;
    while !rest.is_empty() {
        let figure = |c: char| c.is_ascii_digit() || c == ',';
        let first_figure = rest.chars().next().is_some_and(|c| c.is_ascii_digit());
        let end = match first_figure {
            true => rest.find(|c: char| !figure(c)).unwrap_or(rest.len()),
            false => rest
                .find(|c: char| c.is_ascii_digit())
                .unwrap_or(rest.len()),
        };
        let font = if first_figure {
            palette.figures.clone()
        } else {
            body.clone()
        };
        let format = egui::TextFormat {
            valign: egui::Align::Center,
            ..egui::TextFormat::simple(font, color)
        };
        job.append(&rest[..end], 0.0, format);
        rest = &rest[end..];
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A channel's place in the capture: its figures stand on the line its words stand on, in the
    /// desktop face's fonts.
    #[test]
    fn the_figures_stand_on_the_words_line() {
        let ctx = egui::Context::default();
        escapement_tickwave_desktop::install(&ctx);
        let palette = Palette::from(&escapement_tickwave_desktop::DAY);
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let job = figured("digital, 15,286 edges", ui, &palette);
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let glyphs = galley.rows[0]
                .glyphs
                .iter()
                .filter(|g| g.chr.is_alphanumeric());
            let (figures, words): (Vec<&egui::epaint::text::Glyph>, Vec<_>) =
                glyphs.partition(|g| g.chr.is_ascii_digit());
            assert_eq!((figures.len(), words.len()), (5, 12));
            let line = words[0].pos.y;
            for g in figures.iter().chain(&words) {
                assert!(
                    (g.pos.y - line).abs() <= 0.5,
                    "{:?} at {} on {line}",
                    g.chr,
                    g.pos.y
                );
            }
        });
        out.drop_without_applying_deltas();
    }
}
